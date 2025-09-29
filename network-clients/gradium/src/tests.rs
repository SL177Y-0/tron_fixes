use crate::subxt::gradium;
use crate::subxt_config::{GradiumConfig, GradiumHeader};
use scale_codec::Encode;
use subxt::tx::TxStatus;
use subxt::OnlineClient;
use subxt_rpcs::rpc_params;
use subxt_signer::bip39::Mnemonic;
use subxt_signer::eth::DerivationPath;

#[tokio::test]
pub async fn test_qr_hash_txn() {
	let rpc_client = subxt::backend::rpc::RpcClient::from_insecure_url("ws://localhost:9944")
		.await
		.unwrap();
	let client = OnlineClient::<GradiumConfig>::new().await.unwrap();
	let seed_phrase = "bottom drive obey lake curtain smoke basket hold race lonely fit walk";

	let mnemonic = Mnemonic::parse(seed_phrase).unwrap();

	let gradium_signer =
		subxt_signer::eth::Keypair::from_phrase(&mnemonic, None, DerivationPath::eth(0, 0))
			.unwrap();

	let call = gradium::tx().system().remark(vec![0, 1, 2]);
	let mut tx_progress = client
		.tx()
		.sign_and_submit_then_watch_default(&call, &gradium_signer)
		.await
		.unwrap();

	// 4. Wait for it to be included in a block
	while let Some(status) = tx_progress.next().await {
		let status = status.unwrap();
		match &status {
			TxStatus::InBestBlock(in_block) | TxStatus::InFinalizedBlock(in_block) => {
				let block_hash = in_block.block_hash();
				println!("Included in block hash: {:?}", block_hash);

				// 5. Fetch that block’s header to get the number
				let header: GradiumHeader = rpc_client
					.request("chain_getHeader", rpc_params!(block_hash))
					.await
					.unwrap();
				let block_number = header.number;
				println!("Block number: {}", block_number);

				break;
			}
			TxStatus::Dropped { message } | TxStatus::Invalid { message } => {
				eprintln!("Extrinsic failed: {}", message);
				break;
			}
			_ => continue,
		}
	}
}

#[tokio::test]
#[ignore]
pub async fn test_relayer_txns() {
	let rpc_client = subxt::backend::rpc::RpcClient::from_insecure_url("ws://localhost:9944")
		.await
		.unwrap();
	let client = OnlineClient::<GradiumConfig>::new().await.unwrap();
	let seed_phrase = "bottom drive obey lake curtain smoke basket hold race lonely fit walk";
	let mnemonic = Mnemonic::parse(seed_phrase).unwrap();

	let gradium_signer =
		subxt_signer::eth::Keypair::from_phrase(&mnemonic, None, DerivationPath::eth(0, 0))
			.unwrap();

	#[allow(const_item_mutation)]
	pub const TRON_UPDATE_DATA: &[u8] =
		include_bytes!("../../../pallets/pallet-bridge/fixtures/tron_update_59017603.scale");
	#[allow(const_item_mutation)]
	let blocks: Vec<tron_primitives::protocol::Block> =
		scale_codec::Decode::decode(&mut TRON_UPDATE_DATA).unwrap();

	let call = gradium::tx()
		.bridge()
		.tron_lightclient_update(blocks.encode());
	let mut tx_progress = client
		.tx()
		.sign_and_submit_then_watch_default(&call, &gradium_signer)
		.await
		.unwrap();

	// 4. Wait for it to be included in a block
	while let Some(status) = tx_progress.next().await {
		let status = status.unwrap();
		match &status {
			TxStatus::InBestBlock(in_block) | TxStatus::InFinalizedBlock(in_block) => {
				let block_hash = in_block.block_hash();
				println!("Included in block hash: {:?}", block_hash);

				// 5. Fetch that block’s header to get the number
				let header: GradiumHeader = rpc_client
					.request("chain_getHeader", rpc_params!(block_hash))
					.await
					.unwrap();
				let block_number = header.number;
				println!("Block number: {}", block_number);

				break;
			}
			TxStatus::Dropped { message } | TxStatus::Invalid { message } => {
				eprintln!("Extrinsic failed: {}", message);
				break;
			}
			_ => continue,
		}
	}
}
