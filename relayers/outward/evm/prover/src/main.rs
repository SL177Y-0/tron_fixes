mod cli;
mod clients;

#[cfg(test)]
mod tests;

// Compile-time checks to ensure mutually exclusive features
#[cfg(all(feature = "evm", feature = "tron"))]
compile_error!("EVM and TRON features cannot be enabled simultaneously");

#[cfg(not(any(feature = "evm", feature = "tron")))]
compile_error!("Either EVM or TRON feature must be enabled");

use anyhow::anyhow;
use crate::cli::Args;
use crate::clients::ChainClient;
use clap::Parser;
use grandpa_primitives::{
	GrandpaProverInput, OutwardTransferProofsWithFinalityProofs, StorageProofs,
};
use quantova_methods::{GRANDPA_METHOD_ELF, GRANDPA_METHOD_ID};
use risc0_ethereum_contracts::encode_seal;
use risc0_zkvm::sha::{Digest, Digestible};
use risc0_zkvm::{
	default_prover, ExecutorEnv, Groth16ReceiptVerifierParameters, ProverOpts, VerifierContext,
};
use scale_codec::Encode;
use sp_core::H256;

#[cfg(feature = "evm")]
use evm_client::RPCClient;

#[cfg(feature = "tron")]
use tron_client::TronGrpcClient;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
	// Initialize tracing. In order to view logs, run `RUST_LOG=info cargo run`
	// tracing_subscriber::fmt()
	//     .with_env_filter(tracing_subscriber::filter::EnvFilter::from_default_env())
	//     .init();
	let verifier_params = Groth16ReceiptVerifierParameters::default();
	println!("Control root: {:?}", verifier_params.control_root);
	println!("bn254_control_id: {:?}", verifier_params.bn254_control_id);
	println!(
		"Verifying key: {:?}",
		verifier_params.verifying_key.digest()
	);
	println!("Params digest: {:?}", verifier_params.digest());
	println!(
		"IMAGE_ID: {:?}",
		hex::encode(Digest::new(GRANDPA_METHOD_ID).as_bytes())
	);

	let args: Args = Args::parse();

	// Initialize clients based on feature flags
	#[cfg(feature = "evm")]
	let mut client = {
		log::info!(target:"relayer","Connecting to EVM node...");
		RPCClient::new(
			args.evm_rpc_url.as_str(),
			args.bridge_contract_address.parse()?,
			Some(args.signer_private_key),
			args.network,
		)
		.await?
	};

	#[cfg(feature = "tron")]
	let mut client = {
		log::info!(target:"relayer","Connecting to TRON node...");
		TronGrpcClient::connect_with_token(
			args.tron_rpc_url,
			args.tron_api_key.as_str(),
			args.bridge_contract_address.as_str(),
			args.signer_private_key.as_str(),
		)
		.await?
	};

	println!("Connecting to Quantova node...");
	let gradium_client =
		gradium_client::subxt::GradiumHost::new(args.gradium_rpc_url.parse()?).await?;
	let mut finalized_subscription = gradium_client.client.blocks().subscribe_finalized().await?;

	let mut last_finalized_hash = client.fetch_current_state().await?;

	while let Some(Ok(finalized_blk)) = finalized_subscription.next().await {
		println!(
			"New Quantova blk finalized: {}, last finalized in tron: {:?}",
			finalized_blk.number(),
			last_finalized_hash
		);

		// Check light client initialization
		if last_finalized_hash == H256::zero() {
			log::error!(target:"relayer","Light client is not initialized!: Set finalized hash to: {:?}", finalized_blk.hash());
			return Err(anyhow::anyhow!("Light client is not initialized!"));
		}

		// Get the last accepted finalized header from Gradium
		let last_finalized_header = gradium_client
			.fetch_header(last_finalized_hash.0.into())
			.await?.ok_or(anyhow!("Last finalized block hash not found in Quantova"))?;
		println!(
			"Received last finalized header: {}",
			last_finalized_header.hash()
		);

		// Fetch the grandpa state at the last finalized hash
		let grandpa_state = gradium_client
			.fetch_grandpa_state_at(Some(last_finalized_hash.0.into()))
			.await?;

		// Fetch the finality proof from the last accepted hash to latest finalized block in gradium
		let finality_proof = gradium_client
			.fetch_gradium_finality_proofs(last_finalized_header.number, args.max_block_range)
			.await?;

		// Look at the last processed nonce in Destination
		let last_processed_nonce = client.fetch_last_processed_nonce().await?;

		let at = finality_proof.block.0;
		// Look at last outgoing nonce in gradium
		let (read_proof, nonces) = gradium_client
			.fetch_read_proofs_for_pending_nonces(
				last_processed_nonce,
				args.network.into(),
				at.into(),
			)
			.await?;

		let pending_transfers = OutwardTransferProofsWithFinalityProofs {
			finality_proof,
			at: at.into(),
			storage_proof: StorageProofs {
				storage_proof: read_proof,
				nonces,
			},
		};

		let prover_input = GrandpaProverInput {
			initial_state: grandpa_state,
			batch: pending_transfers,
			network: args.network,
		};

		let env = ExecutorEnv::builder()
			.write(&prover_input.encode())?
			.build()?;

		// Obtain the default prover.
		let prover = default_prover();

		// Proof information by proving the specified ELF binary.
		// This struct contains the receipt along with statistics about execution of the guest
		log::info!(target:"relayer","Proving...");
		let start = std::time::Instant::now();
		let prove_info = prover.prove_with_ctx(
			env,
			&VerifierContext::default(),
			GRANDPA_METHOD_ELF,
			&ProverOpts::groth16(),
		)?;
		println!("Proving time: {:?}", start.elapsed());
		let proving_time = start.elapsed();
		log::debug!(target:"relayer","Prover stats: {:?}", prove_info.stats);
		log::info!(target:"relayer","Time taken for proving: {:?}", proving_time);

		// extract the receipt.
		let receipt = prove_info.receipt;
		let journal = receipt.journal.bytes.clone();
		log::trace!(target:"relayer","Journal: {}", hex::encode(&journal));
		let seal = encode_seal(&receipt)?;
		log::trace!(target:"relayer","Seal: {}", hex::encode(&seal));

		log::debug!(target:"relayer","Verifier Params: {:?}", receipt.metadata);
		println!("Verifier params: {:?}", receipt.metadata);
		// Preemptive Checks: Verify the proof
		receipt.verify(GRANDPA_METHOD_ID)?;
		println!("Proof verified, sending it to destination chain...");
		println!("Seal: {}", hex::encode(&seal));
		println!("Journal: {}", hex::encode(&journal));

		// Send it to Destination
		client.submit_inward_transfer(journal, seal).await?;
		last_finalized_hash = at.into();
	}

	Ok(())
}
