use bridge_common::PendingTransactions;
use clap::Parser;
use ethers::contract::abigen;
use ethers::prelude::{BlockId, BlockNumber, Http, Provider, ProviderExt, H160, H256};
use ethers::providers::Middleware;
use futures_util::StreamExt;
use reqwest_eventsource::EventSource;
use scale_codec::{Decode, Encode};
use std::sync::Arc;
use subxt_signer::bip39::Mnemonic;
use subxt_signer::eth::DerivationPath;
use sync_committee_primitives::consensus_types::{BeaconBlockHeader, Checkpoint, SyncCommittee};
use sync_committee_primitives::constants::mainnet::Mainnet as Network;
// use sync_committee_primitives::constants::sepolia::Sepolia as Network;
use sync_committee_primitives::constants::{Root, ETH1_DATA_VOTES_BOUND_ETH};
use sync_committee_primitives::types::{VerifierState, VerifierStateUpdate};
use sync_committee_prover::SyncCommitteeProver;
use sync_committee_verifier::verify_sync_committee_attestation;

abigen!(
	BridgeContract,
	"../../../contracts/abi/bridge_contract.json"
);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct EventResponse {
	pub block: Root,
	pub state: Root,
	pub epoch: String,
	pub execution_optimistic: bool,
}

/// A rust program that will relay transfers from Ethereum to Gradium along with storage read proofs
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
	/// Address of Ethereum bridge contract
	#[arg(short, long)]
	ethereum_bridge_contract: H160,

	/// Ethereum RPC URL
	#[arg(short, long)]
	ethereum_rpc_url: String,

	/// Gradium WS RPC URL
	#[arg(short, long)]
	gradium_rpc_url: String,

	/// Maximum number of transfers to process in a batch
	#[arg(short, long, default_value = "5")]
	max_transfers_per_batch: usize,

	/// Gradium Relayer account Seed Phrase
	#[arg(short, long)]
	gradium_seed_phrase: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
	env_logger::init();

	let args = Args::parse();
	let mnemonic = Mnemonic::parse(args.gradium_seed_phrase)?;

	let gradium_signer =
		subxt_signer::eth::Keypair::from_phrase(&mnemonic, None, DerivationPath::eth(0, 0))?;
	let gradium_rpc_client = gradium_client::subxt::GradiumHost::new(args.gradium_rpc_url).await?;

	let sync_committee_prover =
		SyncCommitteeProver::<Network, ETH1_DATA_VOTES_BOUND_ETH>::new(vec![args
			.ethereum_rpc_url
			.clone()]);

	let provider = Provider::<Http>::connect(&args.ethereum_rpc_url).await;
	let contract = BridgeContract::new(args.ethereum_bridge_contract, Arc::new(provider.clone()));

	let block_header = sync_committee_prover.fetch_header("head").await?;

	log::info!(target:"eth","Latest Ethereum Beacon block slot: {}", block_header.slot);
	let mut light_client_state = match gradium_rpc_client.fetch_eth_lightclient_state().await? {
		Some(state) => VerifierState::decode(&mut &state[..])?,
		None => {
			log::warn!(target:"eth","Ethereum light client not initialized in Gradium; Fetching beacon state (almost 1 GB), please wait... ");
			let state = sync_committee_prover
				.fetch_beacon_state(&block_header.slot.to_string())
				.await?;
			log::info!(target:"eth","Creating encoded initialization call");

			save_state_fixture((
				block_header.clone(),
				state.current_sync_committee.clone(),
				state.next_sync_committee.clone(),
				args.ethereum_bridge_contract.clone(),
			));

			let encoded_call = gradium_rpc_client.fetch_unsigned_eth_initialization_call(
				block_header.encode(),
				state.current_sync_committee.encode(),
				state.next_sync_committee.encode(),
				args.ethereum_bridge_contract.0.into(),
			)?;
			log::info!(target:"eth","Encoded Ethereum Initialization Call: {}",
				hex::encode(encoded_call)
			);

			return Err(anyhow::Error::msg(
				"Ethereum light client not initialized in Gradium",
			));
		}
	};

	let node_url = format!(
		"{}/eth/v1/events?topics=finalized_checkpoint",
		sync_committee_prover.primary_url
	);

	let mut es = EventSource::get(node_url);
	while let Some(event) = es.next().await {
		match event {
			Ok(reqwest_eventsource::Event::Message(msg)) => {
				log::info!(target:"eth","New event: {}", msg.event);
				log::info!(target:"eth","Event data: {}", msg.data);
				log::info!(target:"eth","Last finalized epoch in Quantova: {}",light_client_state.latest_finalized_epoch);
				let message: EventResponse = serde_json::from_str(&msg.data)?;
				let checkpoint = Checkpoint {
					epoch: message.epoch.parse()?,
					root: message.block,
				};

				let light_client_update = if let Some(update) = sync_committee_prover
					.fetch_light_client_update(light_client_state.clone(), checkpoint, None)
					.await?
				{
					update
				} else {
					log::info!(target:"eth","No light client update possible yet");
					continue;
				};

				if light_client_update.sync_committee_update.is_some() {
					log::info!(target:"eth","Sync committee update present");
					dbg!(light_client_update.attested_header.slot);
					dbg!(light_client_update.finalized_header.slot);
					dbg!(light_client_state.finalized_header.slot);
				}

				let block_number = light_client_update.execution_payload.block_number;
				log::info!(target:"eth","Execution Block Number {} finalized", block_number);
				log::info!(target:"eth","Execution Block State root {} finalized", light_client_update.execution_payload.state_root);

				light_client_state = verify_sync_committee_attestation::<Network>(
					light_client_state.clone(),
					light_client_update.clone(),
				)
				.map_err(|err| {
					log::error!(target:"eth",
						"Preemptive light client update verification failed: {:?}",
						err
					);
					anyhow::Error::msg("Preemptive light client update verification failed")
				})?;

				log::info!(target:"eth",
					"Successfully verified Ethereum beacon block at slot {},with execution block: {}",
					light_client_state.finalized_header.slot,block_number
				);
				let last_nonce_in_eth = contract
					.outward_nonce()
					.block(BlockId::Number(BlockNumber::Number(block_number.into())))
					.await?;

				let last_processed_nonce_in_gradium = gradium_rpc_client
					.read_ethereum_last_processed_incoming_nonce()
					.await?;

				let nonces = (last_processed_nonce_in_gradium + 1..=last_nonce_in_eth)
					.take(args.max_transfers_per_batch)
					.collect::<Vec<u64>>();

				log::info!(target:"eth","Fetching nonces: {:?}", nonces);
				let storage_keys = nonces
					.iter()
					.flat_map(|nonce| bridge_common::compute_storage_keys(*nonce))
					.map(|x| x.0.into())
					.collect::<Vec<H256>>();

				let pending_blk = if storage_keys.is_empty() {
					PendingTransactions {
						// Ethereum verification checks the state root from verifier state,
						// so this can be any value
						at_hash: H256::zero().0.into(),
						nonces,
						account_proofs: None,
						storage_proofs: None,
					}
				} else {
					let proofs = provider
						.get_proof(
							args.ethereum_bridge_contract,
							storage_keys,
							Some(BlockId::Number(BlockNumber::from(block_number))),
						)
						.await?;
					let account_proofs = proofs
						.account_proof
						.into_iter()
						.map(|proof| proof.to_vec())
						.collect::<Vec<Vec<u8>>>();

					let storage_proofs = proofs
						.storage_proof
						.into_iter()
						.map(|proof| {
							proof
								.proof
								.into_iter()
								.map(|bytes| bytes.to_vec())
								.collect::<Vec<Vec<u8>>>()
						})
						.collect::<Vec<Vec<Vec<u8>>>>();
					// TODO: Proofs can be merged to reduce size.
					PendingTransactions {
						// Ethereum verification checks the state root from verifier state,
						// so this can be any value
						at_hash: H256::zero().0.into(),
						nonces,
						account_proofs: Some(account_proofs),
						storage_proofs: Some(storage_proofs),
					}
				};
				assert!(
					pending_blk
						.clone()
						.verify(
							light_client_update.execution_payload.state_root,
							args.ethereum_bridge_contract.0.into()
						)
						.is_ok(),
					"Preemptive verification failed"
				);
				log::info!(target:"eth","Sending new ethereum state with finalized execution block num: {} update to Quantova",light_client_update.execution_payload.block_number);
				save_updates_fixtures((light_client_update.clone(), pending_blk.clone()));
				gradium_rpc_client
					.send_ethereum_inward_transfer(
						light_client_update.encode(),
						Decode::decode(&mut &pending_blk.encode()[..]).expect(
							"Expected this enc/decode trick to pass, as they are same types",
						),
						&gradium_signer,
					)
					.await?;
			}
			Err(err) => {
				panic!("Encountered Error and closed stream {err:?}");
			}
			_ => continue,
		}
	}

	Ok(())
}

// These are utility fns for generating fixtures
#[allow(dead_code)]
fn save_state_fixture(
	state: (
		BeaconBlockHeader,
		SyncCommittee<512>,
		SyncCommittee<512>,
		H160,
	),
) {
	std::fs::write(
		"pallets/pallet-bridge/fixtures/eth_initialization.scale",
		state.encode(),
	)
	.expect("Unable to write bsc_initialization.scale");
}
#[allow(dead_code)]
fn save_updates_fixtures(updates: (VerifierStateUpdate, PendingTransactions)) {
	std::fs::write(
		format!(
			"pallets/pallet-bridge/fixtures/eth_update_{}.scale",
			updates.0.execution_payload.block_number
		),
		updates.encode(),
	)
	.expect("Unable to write bsc_update.scale");
}
