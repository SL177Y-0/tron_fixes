use bridge_common::{Network, PendingTransactions};
use bsc_primitives::primitives::{
	compute_epoch, parse_extra, BscClientUpdate, Testnet as BSCTestnet,
};
use bsc_primitives::verification::verify_bsc_header;
use bsc_primitives::{BscLightClientState, Host, EPOCH_LENGTH};
use clap::Parser;
use ethers::prelude::{BlockId, BlockNumber};
use ethers::providers::Middleware;
use ethers::types::H256;
use ethers::utils::hex;
use futures_util::StreamExt;
use geth_primitives::{CodecHeader, Header};
use gradium_client::subxt::gradium::runtime_types::bsc_primitives::CodecHeaderWrapper;
use scale_codec::{Decode, Encode};
use subxt_signer::bip39::Mnemonic;
use subxt_signer::eth::DerivationPath;

pub type BSCNetwork = BSCTestnet;
/// A rust program that will relay transfers from BSC to Gradium along with storage read proofs
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
	/// Address of BSC bridge contract
	#[arg(short, long)]
	bsc_bridge_contract: String,

	/// BSC RPC URL
	#[arg(short, long)]
	bsc_rpc_url: String,

	/// Gradium WS RPC URL
	#[arg(short, long)]
	gradium_rpc_url: String,

	/// Maximum number of transfers to process in a batch
	#[arg(short, long, default_value = "5")]
	max_transfers_per_batch: usize,

	/// Gradium Relayer account Seed Phrase
	#[arg(short, long)]
	gradium_seed_phrase: String,

	/// Force validator set change
	#[arg(short, long)]
	// If forcing a fetching of validator set, the source header must still be greater than  epoch header number
	// To avoid the issue seen here https://testnet.bscscan.com/block/39713004 where the source header is lesser than the epoch header
	// We will skip such updates.
	fetch_val_set_change: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
	env_logger::init();

	let args = Args::parse();
	let mnemonic = Mnemonic::parse(args.gradium_seed_phrase)?;

	// A BIP44 Ethereum compatible derivation using the path "m/44'/60'/account'/0/address_index".
	let gradium_signer =
		subxt_signer::eth::Keypair::from_phrase(&mnemonic, None, DerivationPath::eth(0, 0))?;
	log::info!(target: "bsc",
		"Initialized Quantova client with signer: {}",
		gradium_signer.public_key().to_account_id()
	);

	let bsc_rpc_client = evm_client::RPCClient::new(
		args.bsc_rpc_url.as_str(),
		args.bsc_bridge_contract.parse()?,
		None,
		Network::BSC,
	)
	.await?;
	let gradium_rpc_client = gradium_client::subxt::GradiumHost::new(args.gradium_rpc_url).await?;

	let _ = match gradium_rpc_client.fetch_bsc_lightclient_state().await? {
		Some(state) => state,
		None => {
			log::warn!(target: "bsc","Light client not initialized");
			let latest_blk_num = bsc_rpc_client.get_block_number().await?.as_u64();
			log::debug!(target: "bsc","Current block num: {}", latest_blk_num);
			let epoch_blk_num = compute_epoch(latest_blk_num, EPOCH_LENGTH) * EPOCH_LENGTH;
			log::debug!(target: "bsc","Epoch block num: {}", epoch_blk_num);
			let epoch_header: CodecHeader = bsc_rpc_client
				.get_block(BlockId::Number(BlockNumber::Number(epoch_blk_num.into())))
				.await?
				.expect(&format!("Epoch header {} not found", epoch_blk_num))
				.into();
			log::debug!(target: "bsc","Epoch header: {:?}", epoch_header);
			let extra_data = parse_extra::<Host, BSCNetwork>(&epoch_header)?;
			log::debug!(target: "bsc","Epoch header extra_data: {:?}", extra_data);
			assert!(
				!extra_data.validators.is_empty(),
				"epoch validator set can't be empty"
			);
			// save_state_fixture((
			//     epoch_header.clone(),
			//     bsc_rpc_client.bridge_contract_address.0.into(),
			// ));

			let encoded_call = gradium_rpc_client.fetch_unsigned_bsc_initialization_call(
				CodecHeaderWrapper(
					Decode::decode(&mut &epoch_header.encode()[..])
						.expect("Expected this enc/dec to pass, same type"),
				),
				bsc_rpc_client.bridge_contract_address.0.into(),
			)?;
			log::info!(target: "bsc",
				"Encoded BSC Initialization Call: {}",
				hex::encode(encoded_call)
			);
			log::error!(target: "bsc","BSC light client not initialized in Gradium");
			return Err(anyhow::Error::msg(
				"BSC light client not initialized in Gradium",
			));
		}
	};

	log::info!(target: "bsc","Subscribing to BSC blocks...");
	let mut stream = bsc_rpc_client.provider.subscribe_blocks().await?;
	let mut last_processed_nonce_in_gradium = gradium_rpc_client
		.read_bsc_last_processed_incoming_nonce()
		.await?;
	while let Some(header) = stream.next().await {
		let blk_num = header
			.number
			.ok_or(anyhow::Error::msg("Unable to get blk num from header"))?;
		log::info!(target: "bsc","Received New BSC header: {:?}", blk_num);

		let header: CodecHeader = bsc_rpc_client
			.get_block(BlockId::from(blk_num))
			.await?
			.ok_or(anyhow::Error::msg("Block not found for given number"))?
			.into();

		let extra_data = parse_extra::<bsc_primitives::Host, BSCNetwork>(&header)?;

		let source_header: CodecHeader = bsc_rpc_client
			.get_block(BlockId::Number(BlockNumber::from(
				extra_data.vote_data.source_number,
			)))
			.await?
			.expect("Block not found for given source number")
			.into();
		let target_header: CodecHeader = bsc_rpc_client
			.get_block(BlockId::Number(BlockNumber::from(
				extra_data.vote_data.target_number,
			)))
			.await?
			.expect("Block not found for given target number")
			.into();

		log::trace!(target: "bsc","Fetching current lightclient state for preemptive checks...");
		let state_encoded = gradium_rpc_client
			.fetch_bsc_lightclient_state()
			.await?
			.expect("Expected light client state to be initialized");
		let current_lightclient_state =
			BscLightClientState::decode(&mut &state_encoded[..]).expect("Should decode");
		log::trace!(target: "bsc","curr count:{},next validators: {}, contract: {}, epoch: {}",
			current_lightclient_state.current_epoch_validators.len(),
			current_lightclient_state.next_epoch_validators.is_some(),
			current_lightclient_state.bridge_contract_address,
			current_lightclient_state.current_epoch
		);

		let mut epoch_header_ancestry = vec![];
		let epoch_header_number = current_lightclient_state.current_epoch * EPOCH_LENGTH;
		// If we are still in authority rotation period get the epoch header ancestry alongside
		// update only if the finalized header is not the epoch block
		let rotation_block = get_rotation_block(
			epoch_header_number,
			current_lightclient_state.current_epoch_validators.len() as u64,
		) - 1;
		if (header.number.low_u64() >= epoch_header_number + 2 &&
            header.number.low_u64() <= rotation_block &&
            source_header.number.low_u64() > epoch_header_number) ||
            // If forcing a fetching of validator set, the source header must still be greater than  epoch header number
            // To avoid the issue seen here https://testnet.bscscan.com/block/39713004 where the source header is lesser than the epoch header
            // We will skip such updates.
            (args.fetch_val_set_change && source_header.number.low_u64() > epoch_header_number)
		{
			let mut header: CodecHeader = bsc_rpc_client
				.get_block(BlockId::Hash(source_header.parent_hash.0.into()))
				.await?
				.expect("Expected to get parent header")
				.into();
			epoch_header_ancestry.insert(0, header.clone());
			while header.number.low_u64() > epoch_header_number {
				header = bsc_rpc_client
					.get_block(BlockId::Hash(header.parent_hash.0.into()))
					.await?
					.expect(&format!(
						"Expected to get parent header: {}",
						header.parent_hash
					))
					.into();
				epoch_header_ancestry.insert(0, header.clone());
			}
		}

		let update = BscClientUpdate {
			source_header,
			target_header,
			attested_header: header.clone(),
			epoch_header_ancestry: Default::default(),
		};

		let last_nonce_in_bsc = bsc_rpc_client
			.read_last_outgoing_nonce(Some(BlockId::Number(BlockNumber::Number(blk_num))))
			.await?;
		let mut nonces = (last_processed_nonce_in_gradium + 1..=last_nonce_in_bsc)
			.take(args.max_transfers_per_batch)
			.collect::<Vec<u64>>();

		if !epoch_header_ancestry.is_empty() {
			// clear to start processing nonces after sync.
			nonces.clear()
		}

		let storage_keys = nonces
			.iter()
			.flat_map(|nonce| bridge_common::compute_storage_keys(*nonce))
			.map(|x| x.0.into())
			.collect::<Vec<H256>>();
		log::trace!(target: "bsc","Fetching storage keys: {:?}", storage_keys);
		let attested_hash = Header::from(&header).hash::<Host>();
		let pending_blk = if storage_keys.is_empty() {
			PendingTransactions {
				at_hash: attested_hash,
				nonces,
				account_proofs: None,
				storage_proofs: None,
			}
		} else {

			let proofs = bsc_rpc_client
				.get_storage_proof(
					storage_keys,
					Some(BlockId::Number(BlockNumber::from(header.number.as_u64()))),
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
			let temp = PendingTransactions {
				at_hash: Header::from(&header).hash::<Host>(),
				nonces,
				account_proofs: Some(account_proofs),
				storage_proofs: Some(storage_proofs),
			};

			let (contract_storge_root, nonces, storage_proofs) =
				bridge_common::verify_contract_account_state(
					bsc_rpc_client.bridge_contract_address.0.into(),
					temp.clone(),
					header.state_root,
				)
				.expect("Preemptive Check failed: For verifying contract account state");
			bridge_common::verify_contract_storage_proofs(
				contract_storge_root,
				nonces,
				storage_proofs,
			)
			.expect("Preemptive Check failed: For verifying storage proofs.");

			temp
		};

		let result = verify_bsc_header::<Host, BSCNetwork>(
			&current_lightclient_state.current_epoch_validators,
			update.clone(),
			EPOCH_LENGTH,
		);

		if result.is_err() {
			log::error!(target: "bsc", "Failed to verify bsc header: {}, skipping header",result.unwrap_err());
			continue;
		}
		let result = result?;

		log::debug!(target:"bsc","Sending header that finalize hash: {}",result.hash);
		log::info!(target: "bsc","Sending new BSC header to Quantova node: {} with {} inward transfers",attested_hash,pending_blk.nonces.len());
		let last_nonce = pending_blk.nonces.last().copied();
		// save_updates_fixtures((update.encode(), pending_blk.clone()), result.hash);
		gradium_rpc_client
			.send_bsc_inward_transfer(
				update.encode(),
				Decode::decode(&mut pending_blk.encode().as_slice()).unwrap(),
				&gradium_signer,
			)
			.await?;
		if let Some(last_nonce) = last_nonce {
			last_processed_nonce_in_gradium = last_nonce;
		}
	}

	Ok(())
}

// Get the maximum block that can be signed by previous validator set before authority set rotation
// occurs Validator set change happens at
// block%EPOCH_LENGTH == validator_size / 2
pub fn get_rotation_block(mut block: u64, validator_size: u64) -> u64 {
	loop {
		if block % EPOCH_LENGTH == (validator_size / 2) {
			break;
		}
		block += 1
	}

	block
}

// These are utility fns for generating fixtures
#[allow(dead_code)]
fn save_state_fixture(state: (CodecHeader, ethers::types::H160)) {
	std::fs::write(
		"pallets/pallet-bridge/fixtures/bsc_initialization.scale",
		state.encode(),
	)
	.expect("Unable to write bsc_initialization.scale");
}
#[allow(dead_code)]
fn save_updates_fixtures(updates: (Vec<u8>, PendingTransactions), hash: H256) {
	std::fs::write(
		format!("pallets/pallet-bridge/fixtures/bsc_update_{:?}.scale", hash),
		updates.encode(),
	)
	.expect("Unable to write bsc_update.scale");
}
