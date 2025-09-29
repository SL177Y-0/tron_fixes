mod bootstrap;
mod cli;

#[cfg(test)]
mod fixtures;

use crate::bootstrap::tron_initialization_data;
use crate::cli::Args;
use clap::Parser;
use prost::Message;

use scale_codec::{Decode, Encode};
use std::cmp::{max, min};
use subxt_signer::eth::DerivationPath;
use tokio::time::Duration;
use tron_client::TronGrpcClient;
use tron_primitives::SR;
use tron_primitives::{decode_tron_address, TronLightClientState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
	env_logger::init();
	let mut args: Args = Args::parse();
	println!("Connecting to TRON...");
	let mut tron_client = TronGrpcClient::connect_with_token(
		args.tron_rpc_url,
		args.tron_rpc_token.as_str(),
		args.bridge_contract_address.as_str(),
		args.gradium_signer_private_key.as_str(),
	)
	.await?;
	args.num_of_block_per_batch = max(args.num_of_block_per_batch, 30); // We need minimum 27 blocks to finalize a single block.
	args.polling_interval = min(
		args.polling_interval,
		(args.num_of_block_per_batch * 3) as u64,
	);

	println!("Connecting to Quantova...");
	let mnemonic = subxt_signer::bip39::Mnemonic::parse(args.gradium_signer_mnemonic)?;

	let gradium_signer =
		subxt_signer::eth::Keypair::from_phrase(&mnemonic, None, DerivationPath::eth(0, 0))?;
	let gradium_client =
		gradium_client::subxt::GradiumHost::new(args.gradium_rpc_url.parse()?).await?;

	let current_tron_lightclient_state = gradium_client.fetch_tron_lightclient_state().await?;

	match current_tron_lightclient_state {
		None => {
			println!("Tron light client state not initialized");
			let verifier_contract = SR::try_from(
				decode_tron_address(args.bridge_contract_address.as_str())?.as_slice(),
			)?;
			let lightclient_state =
				tron_initialization_data(&mut tron_client, verifier_contract).await?;
			save_state_fixture(lightclient_state.clone());
			println!("Encoding substrate call...");
			let encoded_call = gradium_client
				.fetch_unsigned_tron_initialization_call(Decode::decode(&mut &lightclient_state.encode()[..]).expect("This should work always"))
				.expect("Expected to create the TRON initialization call");
			println!(
				"Encoded TRON Initialization Call: {}",
				hex::encode(encoded_call)
			);
			Err(anyhow::Error::msg("TRON Lightclient not initialized on-chain, please initialize it using the call above."))
		}
		Some(mut lightclient_state) => {
			// let mut lightclient_state =
			// 	TronLightClientState::decode(&mut lightclient_state.encode().as_slice())?;
			println!(
				"Last processed block number on-chain: {}",
				lightclient_state.last_confirmed_block.0
			);
			println!(
				"Last processed block hash on-chain: {}",
				hex::encode(lightclient_state.last_confirmed_block.1)
			);

			// ------------------------------------------------------------------
			// Block polling loop – fetch new blocks from the network and feed them
			// into the light-client.
			// ------------------------------------------------------------------

			let latest_block_num = tron_client
				.get_block("")
				.await?
				.block_header
				.ok_or(anyhow::Error::msg("Latest Block header not found"))?
				.raw_data
				.ok_or(anyhow::Error::msg("Latest block raw data not found"))?
				.number;

			println!(
				"Starting TRON block synchronization: {} blocks to process",
				latest_block_num - lightclient_state.last_confirmed_block.0
			);
			while latest_block_num - lightclient_state.last_confirmed_block.0
				>= args.num_of_block_per_batch
			{
				lightclient_state = gradium_client
					.fetch_tron_lightclient_state()
					.await?
					.expect("Light client state must be initialized");
				println!(
					"Last processed block (on-chain): {}",
					lightclient_state.last_confirmed_block.0
				);
				let blocks = tron_client
					.get_blocks(
						lightclient_state.last_confirmed_block.0 + 1,
						lightclient_state.last_confirmed_block.0 + args.num_of_block_per_batch,
					)
					.await?;
				let blocks = blocks.block.into_iter().map(|block_ext| {
					assert!(block_ext.block_header.is_some(), "Block header is none");
					assert!(block_ext.block_header.as_ref().unwrap().raw_data.is_some(),"Header raw data is none" );
					tron_primitives::protocol::Block {
						transactions: block_ext.transactions.into_iter().map(|tx_ext| {
							tron_primitives::protocol::Transaction::decode(tx_ext.transaction.expect("Transaction should be present in TransactionExtention").encode_to_vec().as_slice()).expect("Decoding failed")
						}).collect(),
						block_header: Some(tron_primitives::protocol::BlockHeader::decode(block_ext.block_header
							.expect("Expected to find block header")
							.encode_to_vec().as_slice())
							.expect("Expected to be able to decode block header")),
					}
				}).collect::<Vec<_>>();
				save_updates_fixtures(blocks.clone(), lightclient_state.last_confirmed_block.0 + 1);
				gradium_client
					.send_tron_inward_transfer(blocks.encode(), &gradium_signer)
					.await?;
				println!(
					"Sync progress: {} blocks remaining",
					latest_block_num - lightclient_state.last_confirmed_block.0
				);
			}
			println!("Sync complete! Starting event loop...");
			let mut interval = tokio::time::interval(Duration::from_secs(args.polling_interval));
			loop {
				println!(
					"Waiting for {} seconds before polling...",
					args.polling_interval
				);
				interval.tick().await;
				lightclient_state = gradium_client
					.fetch_tron_lightclient_state()
					.await?
					.expect("Light client state to be initialized");

				let blocks = tron_client
					.get_blocks(
						lightclient_state.last_confirmed_block.0 + 1,
						lightclient_state.last_confirmed_block.0 + args.num_of_block_per_batch,
					)
					.await?;

				if !blocks.block.is_empty() {
					let last_block = blocks
						.block
						.last()
						.as_ref()
						.unwrap()
						.block_header
						.as_ref()
						.unwrap()
						.raw_data
						.as_ref()
						.unwrap()
						.number;
					println!(
						"Processing: {} - {} blocks",
						lightclient_state.last_confirmed_block.0, last_block
					);
					let blocks = blocks.block.into_iter().map(|block_ext| {
						assert!(block_ext.block_header.is_some(), "Block header is none");
						assert!(block_ext.block_header.as_ref().unwrap().raw_data.is_some(),"Header raw data is none" );
						tron_primitives::protocol::Block {
							transactions: block_ext.transactions.into_iter().map(|tx_ext| {
								tron_primitives::protocol::Transaction::decode(tx_ext.transaction.expect("Transaction should be present in TransactionExtention").encode_to_vec().as_slice()).expect("Decoding failed")
							}).collect(),
							block_header: Some(tron_primitives::protocol::BlockHeader::decode(block_ext.block_header
								.expect("Expected to find block header")
								.encode_to_vec().as_slice())
								.expect("Expected to be able to decode block header")),
						}
					}).collect::<Vec<_>>();
					save_updates_fixtures(blocks.clone(), lightclient_state.last_confirmed_block.0 + 1);
					gradium_client
						.send_tron_inward_transfer(blocks.encode(), &gradium_signer)
						.await?;
				} else {
					println!(
						"waiting for batch to fill with {} blocks",
						args.num_of_block_per_batch
					);
				}
			}
		}
	}
}

// These are utility fns for generating fixtures
#[allow(dead_code)]
fn save_state_fixture(lightclient_state: TronLightClientState) {
	std::fs::write(
		"pallets/pallet-bridge/fixtures/tron_initialization.scale",
		lightclient_state.encode(),
	)
	.expect("Unable to write tron_initialization.scale");
}
#[allow(dead_code)]
fn save_updates_fixtures(blocks: Vec<tron_primitives::protocol::Block>, last_confirmed_p1: i64) {
	std::fs::write(
		format!(
			"pallets/pallet-bridge/fixtures/tron_update_{}.scale",
			last_confirmed_p1
		),
		blocks.encode(),
	)
	.expect("Unable to write tron_update.scale");
}
