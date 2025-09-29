use ethers::utils::hex;
use gradium_client::subxt_config::GradiumHeader;
use grandpa_primitives::{
	ConsensusState, GrandpaProverInput, OutwardTransferProofsWithFinalityProofs,
};
use quantova_methods::{GRANDPA_METHOD_ELF, GRANDPA_METHOD_ID};
use risc0_ethereum_contracts::encode_seal;
use risc0_zkvm::sha::Digest;
use risc0_zkvm::sha::Digestible;
use risc0_zkvm::{
	default_prover, ExecutorEnv, Groth16ReceiptVerifierParameters, ProverOpts, VerifierContext,
};
use scale_codec::{Decode, Encode};
use bridge_common::Network;

#[test]
#[ignore]
fn test_zk_proving() {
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
	let grandpa_state: ConsensusState =
		ConsensusState::decode(&mut &include_bytes!("../initial_state.scale")[..]).unwrap();
	let pending_transfers: OutwardTransferProofsWithFinalityProofs<GradiumHeader> =
		OutwardTransferProofsWithFinalityProofs::decode(&mut &include_bytes!("../batch.scale")[..])
			.unwrap();

	let prover_input = GrandpaProverInput {
		initial_state: grandpa_state,
		batch: pending_transfers,
		network: Network::BSC,
	};

	let env = ExecutorEnv::builder()
		.write(&prover_input.encode())
		.unwrap()
		.build()
		.unwrap();

	// Obtain the default prover.
	let prover = default_prover();

	// Proof information by proving the specified ELF binary.
	// This struct contains the receipt along with statistics about execution of the guest
	println!("Proving...");
	let start = std::time::Instant::now();

	// let prove_info = prover.prove(env, GRANDPA_LIGHTCLIENT_ELF).unwrap(); // - use only in mac.
	let prove_info = prover
		.prove_with_ctx(
			env,
			&VerifierContext::default(),
			GRANDPA_METHOD_ELF,
			&ProverOpts::groth16(),
		)
		.unwrap();

	let proving_time = start.elapsed();
	println!("Time taken for proving: {:?}", proving_time);
	println!("Prover stats: {:?}", prove_info.stats);

	// extract the receipt.
	let receipt = prove_info.receipt;
	let journal = receipt.journal.bytes.clone();
	println!(
		"Journal decoded: {:?}",
		hex::encode(receipt.journal.decode::<Vec<u8>>().unwrap())
	);
	println!("Journal: {:?}", hex::encode(&journal));
	println!(
		"JournalDigest: {:?}",
		hex::encode(sp_core::hashing::sha2_256(&journal))
	);
	let seal = encode_seal(&receipt).unwrap();
	println!("Seal: {}", hex::encode(&seal));

	println!("Verifier Params: {:?}", receipt.metadata);
	// Verify the proof
	receipt.verify(GRANDPA_METHOD_ID).unwrap();
}
