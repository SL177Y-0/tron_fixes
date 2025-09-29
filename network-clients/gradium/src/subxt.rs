use crate::subxt::gradium::bridge::calls::types::initialize_bsc_lightclient::CurrentEpochHeader;
use crate::subxt::gradium::runtime_types::bridge_common::PendingTransactions;
use crate::subxt::gradium::runtime_types::tron_primitives::TronLightClientState;
use crate::subxt_config::GradiumHeader;
use crate::subxt_config::{GradiumBlock, GradiumConfig};
use alloy::hex;
use anyhow::anyhow;
use finality_grandpa::Chain;
use futures_timer::Delay;
use grandpa_primitives::bridge_pallet_outward_transfers_storage_key;
use grandpa_verifier;
use grandpa_verifier_primitives::justification::{find_scheduled_change, AncestryChain};
use grandpa_verifier_primitives::{ConsensusState, FinalityProof};
use scale_codec::Decode;
use serde_derive::{Deserialize, Serialize};
use serde_json::Value;
use sp_consensus_grandpa::{AuthorityList, GrandpaJustification, GRANDPA_ENGINE_ID};
use sp_runtime::traits::Header;
use std::collections::BTreeSet;
use std::time::Duration;
use subxt::backend::legacy::rpc_methods::ReadProof;
use subxt::backend::rpc::RpcClient;
use subxt::storage::StaticAddress;
use subxt::tx::Payload;
use subxt::utils::H256;
use subxt::utils::{Yes, H160};
use subxt::OnlineClient;
use subxt_rpcs::rpc_params;
/// This is the storage key for the grandpa.currentSetId storage item in the runtime. Ideally the
/// grandpa pallet is always referred to as "grandpa" in the construct runtime macro.
pub const GRANDPA_CURRENT_SET_ID: [u8; 32] =
	hex_literal::hex!("5f9cc45b7a00c5899361e1c6099678dc8a2d09463effcc78a22d75b9cb87dffc");
const BLOCK_TIME_IN_SECS: u64 = 6;
/// An encoded justification proving that the given header has been finalized
#[derive(Clone, Serialize, Deserialize)]
pub struct JustificationNotification(pub sp_core::Bytes);

// Gradium Runtime Metadata for Subxt
#[subxt::subxt(
	runtime_metadata_path = "metadata.scale",
	derive_for_type(
		path = "fp_account::EthereumSignature",
		derive = "Clone,  scale_codec::Encode,  scale_codec::Decode"
	),
	derive_for_type(
		path = "bridge_common::PendingTransactions",
		derive = "Clone,  scale_codec::Encode,  scale_codec::Decode",
		recursive
	),
	derive_for_type(
		path = "geth_primitives::CodecHeader",
		derive = "Clone,  scale_codec::Encode,  scale_codec::Decode",
		recursive
	),
	derive_for_type(
		path = "tron_primitives::TronLightClientState",
		derive = "scale_codec::Decode",
		recursive
	)
)]
pub mod gradium {}

pub struct GradiumHost {
	rpc_client: RpcClient,
	pub client: OnlineClient<GradiumConfig>,
}

impl GradiumHost {
	pub async fn new(ws_url: String) -> anyhow::Result<Self> {
		let rpc_client = subxt::backend::rpc::RpcClient::from_insecure_url(&ws_url).await?;
		let client = OnlineClient::from_insecure_url(ws_url).await?;

		Ok(Self { rpc_client, client })
	}

	pub async fn fetch_last_finalized_head(&self) -> anyhow::Result<Option<H256>> {
		Ok(self
			.rpc_client
			.request::<Option<H256>>("chain_getFinalizedHead", rpc_params![])
			.await?)
	}

	pub async fn fetch_current_grandpa_authority_set(
		&self,
		last_finalized_head: H256,
	) -> AuthorityList {
		let bytes = self
			.rpc_client
			.request::<String>(
				"state_call",
				rpc_params!(
					"GrandpaApi_grandpa_authorities",
					"0x",
					Some(format!("{:?}", last_finalized_head))
				),
			)
			.await
			.map(|res| hex::decode(&res[2..]))
			.unwrap()
			.unwrap();

		AuthorityList::decode(&mut &bytes[..]).unwrap()
	}

	pub async fn fetch_current_grandpa_set_id(&self, last_finalized_head: H256) -> u64 {
		log::trace!(target:"gradium","Fetching grandpa set id at : {last_finalized_head}");
		let raw_id = self
			.client
			.storage()
			.at(last_finalized_head)
			.fetch_raw(&GRANDPA_CURRENT_SET_ID[..])
			.await
			.map_err(|e| println!("Error while fetching grandpa set id: {:?}", e))
			.ok()
			.flatten()
			.expect("Failed to fetch current set id");
		scale_codec::Decode::decode(&mut &*raw_id).unwrap()
	}

	pub async fn fetch_grandpa_state_at(
		&self,
		last_finalized_head: Option<H256>,
	) -> anyhow::Result<ConsensusState> {
		let last_finalized_head = match last_finalized_head {
			None => self
				.fetch_last_finalized_head()
				.await?
				.ok_or(anyhow!("Last finalized header not found"))?,
			Some(x) => x,
		};
		println!("at: {}", last_finalized_head);
		let last_finalized_header: GradiumHeader = self
			.rpc_client
			.request("chain_getHeader", rpc_params!(last_finalized_head))
			.await?;
		println!("last_finalized_header: {:?}", last_finalized_header);
		let current_set_id = self.fetch_current_grandpa_set_id(last_finalized_head).await;
		println!("Current set id: {}", current_set_id);
		let current_authorities = self
			.fetch_current_grandpa_authority_set(last_finalized_head)
			.await;
		println!("Current authorities: {:?}", current_authorities);
		// Ensure there are no duplicates in the authority list
		let mut set = BTreeSet::new();
		for (id, ..) in &current_authorities {
			if !set.insert(id) {
				panic!("Duplicate entries found in current authority set, something has gone completely wrong!")
			}
		}

		let last_finalized_height = *(last_finalized_header.number());
		println!("last_finalized_height: {}", last_finalized_height);
		Ok(ConsensusState {
			current_authorities,
			current_set_id,
			latest_height: last_finalized_height,
			latest_hash: grandpa_verifier_primitives::Hash::from(last_finalized_head.0),
			slot_duration: 6000,
			state_machine: ismp::host::StateMachine::Polkadot(0),
		})
	}

	pub async fn fetch_header(&self, hash: H256) -> anyhow::Result<Option<GradiumHeader>> {
		let header: Option<GradiumHeader> = self
			.rpc_client
			.request("chain_getHeader", rpc_params!(hash))
			.await?;
		Ok(header)
	}

	pub async fn fetch_block_hash(&self, blk_number: u32) -> anyhow::Result<Option<H256>> {
		let hash: Option<H256> = self
			.rpc_client
			.request("chain_getBlockHash", rpc_params!(blk_number))
			.await?;
		Ok(hash)
	}

	pub async fn fetch_block(&self, hash: H256) -> anyhow::Result<GradiumBlock> {
		let block: serde_json::Value = self
			.rpc_client
			.request("chain_getBlock", rpc_params![hash])
			.await?;
		Ok(convert_to_signed_block(block).ok_or(anyhow!("block not found"))?)
	}

	pub async fn fetch_gradium_finality_proofs(
		&self,
		previous_finalized_height: u32,
		max_block_range: u32,
	) -> anyhow::Result<FinalityProof<GradiumHeader>> {
		log::trace!(target:"gradium","Previous Finalized block number: {previous_finalized_height}");
		let consensus_state = self
			.fetch_grandpa_state_at(Some(
				self.fetch_block_hash(previous_finalized_height)
					.await?
					.ok_or(anyhow!("Block hash not found"))?,
			))
			.await?;
		let max_height = previous_finalized_height + max_block_range;
		let finalized_hash = self
			.fetch_last_finalized_head()
			.await?
			.ok_or(anyhow!("Block hash not found"))?;
		let finalized_header = self.fetch_header(finalized_hash).await?.ok_or(anyhow!("Block hash not found"))?;
		let finalized_number = u32::from(*finalized_header.number());
		log::trace!(target:"gradium","Finalized block number: {finalized_number}");

		if max_height > finalized_number {
			let encoded = self
				.rpc_client
				.request::<Option<JustificationNotification>>(
					"grandpa_proveFinality",
					rpc_params![finalized_number],
				)
				.await
				.unwrap()
				.ok_or_else(|| anyhow!("No justification found for block: {:?}", finalized_number))?
				.0;

			let mut finality_proof = FinalityProof::<GradiumHeader>::decode(&mut &encoded[..])?;
			let justification = GrandpaJustification::<GradiumHeader>::decode(
				&mut &finality_proof.justification[..],
			)?;
			finality_proof.block = justification.commit.target_hash;
			finality_proof.unknown_headers = self
				.query_headers(
					previous_finalized_height,
					justification.commit.target_number,
				)
				.await?;

			// Verify the proof - if it's valid, return it
			// If verification fails, fall back to linear search
			if let Ok(_) = grandpa_verifier::verify_grandpa_finality_proof(
				consensus_state.clone(),
				finality_proof.clone(),
			) {
				return Ok(finality_proof);
			}
			log::trace!(target:"gradium","grandpa_proveFinality proof could not be verified, switching to linear search");
		}

		let target_block_number = max_height;
		log::trace!(target:"gradium","Target block number: {target_block_number}");

		let mut target_block_hash = None;

		let mut unknown_headers = vec![];
		for height in previous_finalized_height..=target_block_number {
			let hash = self
				.fetch_block_hash(height.into())
				.await?
				.ok_or(anyhow!("Block hash not found"))?;
			let header = self.fetch_header(hash).await?.ok_or(anyhow!("Block hash not found"))?;
			unknown_headers.push(header.clone());

			if let Some(_) = find_scheduled_change(&header) {
				log::trace!(target:"gradium","Found set rotation at block number {height:?}");
				if height != previous_finalized_height {
					target_block_hash = Some(hash);
					// stop here
					break;
				}
			} else {
				// check block justifications
				let grandpa_justification =
					self.fetch_block(hash)
						.await?
						.justifications
						.and_then(|justifications| {
							justifications
								.into_iter()
								.find_map(|(id, proof)| (id == GRANDPA_ENGINE_ID).then_some(proof))
						});
				if let Some(encoded_justification) = grandpa_justification {
					log::trace!(target:"gradium","Found justification at block number {height:?}");
					let previously_finalized_hash = self
						.fetch_block_hash(previous_finalized_height.into())
						.await?
						.ok_or(anyhow!("Block hash not found"))?;
					let ancestry = AncestryChain::new(&unknown_headers);
					let canonical = ancestry
						.ancestry(previously_finalized_hash.0.into(), hash.0.into())?
						.iter()
						.map(|hash| ancestry.header(hash).cloned())
						.collect::<Option<Vec<_>>>()
						.ok_or_else(|| anyhow!("Invalid ancestry chain"))?;

					// Found valid justification, decode and verify
					let decoded = GrandpaJustification::<GradiumHeader>::decode(
						&mut &encoded_justification[..],
					)?;
					let finality_proof = FinalityProof {
						block: decoded.commit.target_hash,
						justification: encoded_justification,
						unknown_headers: canonical,
					};

					// Only accept justifications that verify correctly
					if grandpa_verifier::verify_grandpa_finality_proof(
						consensus_state.clone(),
						finality_proof.clone(),
					)
					.is_ok()
					{
						if height != previous_finalized_height {
							target_block_hash = Some(hash);
							// stop here
							break;
						}
					} else {
						log::trace!(target:"gradium","Skipping unverifiable grandpa justification at block {height}");
					}
				}
			}
		}

		// If we didn't find any valid target block, return an error
		if target_block_hash.is_none() {
			return Err(anyhow!(
				"Failed to find any valid grandpa justifications in provided max block range"
			));
		}

		let target_block_hash =
			target_block_hash.expect("Already checked that target_block_hash is Some; qed");
		let block = self.fetch_block(target_block_hash).await?;
		// get GRANDPA justification
		let justification = block
			.justifications
			.and_then(|justifications| {
				justifications
					.into_iter()
					.find_map(|(id, proof)| (id == GRANDPA_ENGINE_ID).then_some(proof))
			})
			.expect("Block {target_block_hash:#?} should contain GRANDPA justification; qed");
		let previously_finalized_hash = self
			.fetch_block_hash(previous_finalized_height.into())
			.await?
			.ok_or(anyhow!("Block hash not found"))?;
		let ancestry = AncestryChain::new(&unknown_headers);
		let canonical = ancestry
			.ancestry(
				previously_finalized_hash.0.into(),
				target_block_hash.0.into(),
			)?
			.iter()
			.map(|hash| ancestry.header(hash).cloned())
			.collect::<Option<Vec<_>>>()
			.ok_or_else(|| anyhow!("Invalid ancestry chain"))?;

		// Found valid justification, decode and update finality proof
		let decoded = GrandpaJustification::<GradiumHeader>::decode(&mut &justification[..])?;
		let finality_proof = FinalityProof {
			block: decoded.commit.target_hash,
			justification,
			unknown_headers: canonical,
		};

		Ok(finality_proof)
	}

	pub async fn query_headers(
		&self,
		start: u32,
		end: u32,
	) -> Result<Vec<GradiumHeader>, anyhow::Error> {
		let mut headers = Vec::new();
		for height in start..=end {
			let hash = self
				.fetch_block_hash(height.into())
				.await?
				.ok_or(anyhow!("Block hash not found"))?;
			let header = self.fetch_header(hash).await?.ok_or(anyhow!("Block hash not found"))?;
			headers.push(header);
		}
		Ok(headers)
	}

	pub async fn fetch_state_proof_for_outward_transfers(
		&self,
		at: H256,
		nonces: Vec<u64>,
		network: bridge_common::Network,
	) -> anyhow::Result<Vec<Vec<u8>>> {
		let keys = nonces
			.into_iter()
			.map(|nonce| {
				"0x".to_owned()
					+ &hex::encode(
						bridge_pallet_outward_transfers_storage_key(nonce, network.into()).0,
					)
			})
			.collect::<Vec<String>>();
		println!("keys: {:?}", keys);
		println!("at: {:?}", at);
		let state_proof = self
			.rpc_client
			.request::<ReadProof<H256>>("state_getReadProof", rpc_params![keys, Some(at)])
			.await?
			.proof
			.into_iter()
			.map(|bytes| bytes.0)
			.collect::<Vec<_>>();

		Ok(state_proof)
	}

	pub async fn send_bsc_inward_transfer<Signer: subxt::tx::Signer<GradiumConfig>>(
		&self,
		update: Vec<u8>,
		pending_blk: PendingTransactions,
		signer: &Signer,
	) -> anyhow::Result<()> {
		let call = gradium::tx()
			.bridge()
			.new_batch_of_bsc_blocks(pending_blk, update);

		self.client
			.tx()
			.sign_and_submit_default(&call, signer)
			.await
			.map(|e| {
				println!("waiting for transaction {} to be finalized...", e);
				e
			})?;

		Delay::new(Duration::from_secs(2 * BLOCK_TIME_IN_SECS)).await; // Hack: sign_and_submit_and_watch has a bug internally
		Ok(())
	}

	pub async fn send_ethereum_inward_transfer<Signer: subxt::tx::Signer<GradiumConfig>>(
		&self,
		update: Vec<u8>,
		pending_blk: PendingTransactions,
		signer: &Signer,
	) -> anyhow::Result<()> {
		let call = gradium::tx()
			.bridge()
			.ethereum_lightclient_update(update, pending_blk);

		self.client
			.tx()
			.sign_and_submit_default(&call, signer)
			.await
			.map(|e| {
				println!("waiting for transaction {} to be finalized...", e);
				e
			})?;
		Delay::new(Duration::from_secs(2 * BLOCK_TIME_IN_SECS)).await; // Hack: sign_and_submit_and_watch has a bug internally
		Ok(())
	}

	pub async fn send_tron_inward_transfer<Signer: subxt::tx::Signer<GradiumConfig>>(
		&self,
		tron_blocks: Vec<u8>,
		signer: &Signer,
	) -> anyhow::Result<()> {
		let call = gradium::tx().bridge().tron_lightclient_update(tron_blocks);

		self.client
			.tx()
			.sign_and_submit_default(&call, signer)
			.await
			.map(|e| {
				println!("waiting for transaction {} to be finalized...", e);
				e
			})?;
		Delay::new(Duration::from_secs(2 * BLOCK_TIME_IN_SECS)).await; // Hack: sign_and_submit_and_watch has a bug internally
		Ok(())
	}

	pub async fn read_bsc_last_processed_incoming_nonce(&self) -> anyhow::Result<u64> {
		let storage_address = gradium::storage().bridge().bsc_inward_nonce_store();
		let nonce = self
			.client
			.storage()
			.at_latest()
			.await?
			.fetch(&storage_address)
			.await?
			.unwrap_or_default();
		Ok(nonce)
	}

	pub async fn read_ethereum_last_processed_incoming_nonce(&self) -> anyhow::Result<u64> {
		let storage_address = gradium::storage().bridge().ethereum_inward_nonce_store();
		let nonce = self
			.client
			.storage()
			.at_latest()
			.await?
			.fetch(&storage_address)
			.await?
			.unwrap_or_default();
		Ok(nonce)
	}

	/// Retrieves the BSC Light client state from Gradium
	pub async fn fetch_bsc_lightclient_state(&self) -> anyhow::Result<Option<Vec<u8>>> {
		let storage_address = gradium::storage().bridge().bsc_light_client_current_state();
		Ok(self
			.client
			.storage()
			.at_latest()
			.await?
			.fetch(&storage_address)
			.await?)
	}

	/// Retrieves the Ethereum Light client state from Gradium
	pub async fn fetch_eth_lightclient_state(&self) -> anyhow::Result<Option<Vec<u8>>> {
		let storage_address: StaticAddress<(), Vec<u8>, Yes, (), ()> =
			gradium::storage().bridge().ethereum_light_client_state();
		Ok(self
			.client
			.storage()
			.at_latest()
			.await?
			.fetch(&storage_address)
			.await?)
	}

	pub async fn fetch_tron_lightclient_state(
		&self,
	) -> anyhow::Result<Option<TronLightClientState>> {
		let storage_address = gradium::storage().bridge().tron_current_state();
		Ok(self
			.client
			.storage()
			.at_latest()
			.await?
			.fetch(&storage_address)
			.await?)
	}

	pub fn fetch_unsigned_bsc_initialization_call(
		&self,
		current_epoch_header: CurrentEpochHeader,
		bridge_contract_address: H160,
	) -> anyhow::Result<Vec<u8>> {
		let bsc_initialize_call =
			gradium::Call::Bridge(gradium::bridge::Call::initialize_bsc_lightclient {
				current_epoch_header,
				bridge_contract_address,
			});
		let call = gradium::tx().sudo().sudo(bsc_initialize_call);
		let mut encoded_call_data = Vec::new();
		call.encode_call_data_to(&self.client.metadata(), &mut encoded_call_data)?;
		Ok(encoded_call_data)
	}

	pub fn fetch_unsigned_eth_initialization_call(
		&self,
		encoded_finalized_beacon_header: Vec<u8>,
		encoded_current_sync_committee: Vec<u8>,
		encoded_next_sync_committee: Vec<u8>,
		bridge_contract_address: H160,
	) -> anyhow::Result<Vec<u8>> {
		let bsc_initialize_call =
			gradium::Call::Bridge(gradium::bridge::Call::initialize_eth_lightclient {
				encoded_finalized_beacon_header,
				encoded_current_sync_committee,
				encoded_next_sync_committee,
				bridge_contract_address,
			});
		let call = gradium::tx().sudo().sudo(bsc_initialize_call);
		let mut encoded_call_data = Vec::new();
		call.encode_call_data_to(&self.client.metadata(), &mut encoded_call_data)?;
		Ok(encoded_call_data)
	}

	pub fn fetch_unsigned_tron_initialization_call(
		&self,
		state: TronLightClientState,
	) -> anyhow::Result<Vec<u8>> {
		let bsc_initialize_call =
			gradium::Call::Bridge(gradium::bridge::Call::initialize_tron_lightclient { state });
		let call = gradium::tx().sudo().sudo(bsc_initialize_call);
		let mut encoded_call_data = Vec::new();
		call.encode_call_data_to(&self.client.metadata(), &mut encoded_call_data)?;
		Ok(encoded_call_data)
	}

	pub async fn fetch_read_proofs_for_pending_nonces(
		&self,
		last_processed_nonce: u64,
		network: bridge_common::Network,
		at: H256,
	) -> anyhow::Result<(Vec<Vec<u8>>, Vec<u64>)> {
		let outward_nonce_storage_address = match network {
			bridge_common::Network::BSC => gradium::storage().bridge().bsc_outward_nonce_store(),
			bridge_common::Network::Ethereum => {
				gradium::storage().bridge().ethereum_outward_nonce_store()
			}
			bridge_common::Network::TRON => gradium::storage().bridge().tron_outward_nonce_store(),
		};

		let latest_outward_nonce = self
			.client
			.storage()
			.at(at)
			.fetch(&outward_nonce_storage_address)
			.await?
			.unwrap_or_default();
		log::info!(target:"gradium","Latest outward nonce: {}", latest_outward_nonce);

		// Compute the list of nonces waiting to be processed in Gradium
		let nonces = (last_processed_nonce + 1..=latest_outward_nonce)
			.into_iter()
			.collect::<Vec<u64>>();
		log::info!(target:"gradium","Pending nonces: {:?}", nonces);
		log::info!(target:"gradium","Fetching read proof at: {:?}", at);

		// Get read proofs of those nonces
		let read_proof = self
			.fetch_state_proof_for_outward_transfers(at, nonces.clone(), network)
			.await?;
		Ok((read_proof, nonces))
	}
}

fn convert_to_signed_block(block: Value) -> Option<GradiumBlock> {
	// Extract inner block and header
	let inner = block.get("block")?;
	let header_val = inner.get("header")?;
	// Parse header fields
	let parent_hash = {
		let s = header_val.get("parentHash")?.as_str()?;
		let bytes = hex::decode(&s.trim_start_matches("0x")).ok()?;
		let mut arr = [0u8; 32];
		arr.copy_from_slice(&bytes);
		H256(arr)
	};
	let number = {
		let s = header_val.get("number")?.as_str()?;
		u32::from_str_radix(&s.trim_start_matches("0x"), 16).ok()?
	};
	let state_root = {
		let s = header_val.get("stateRoot")?.as_str()?;
		let bytes = hex::decode(&s.trim_start_matches("0x")).ok()?;
		let mut arr = [0u8; 32];
		arr.copy_from_slice(&bytes);
		H256(arr)
	};
	let extrinsics_root = {
		let s = header_val.get("extrinsicsRoot")?.as_str()?;
		let bytes = hex::decode(&s.trim_start_matches("0x")).ok()?;
		let mut arr = [0u8; 32];
		arr.copy_from_slice(&bytes);
		H256(arr)
	};
	// Parse digest logs
	let digest = {
		let logs_val = header_val.get("digest")?.get("logs")?.as_array()?;
		let mut logs = Vec::with_capacity(logs_val.len());
		for log in logs_val {
			let s = log.as_str()?;
			let data = hex::decode(&s.trim_start_matches("0x")).ok()?;
			let item = sp_runtime::generic::DigestItem::decode(&mut &data[..]).ok()?;
			logs.push(item);
		}
		sp_runtime::generic::Digest { logs }
	};
	let header = GradiumHeader::new(number, parent_hash, state_root, extrinsics_root, digest);
	// Parse extrinsics
	let ext_vals = inner.get("extrinsics")?.as_array()?;
	let extrinsics = Vec::with_capacity(ext_vals.len());
	// for ext in ext_vals {
	// 	let bytes_arr = ext.as_array()?;
	// 	let mut bytes = Vec::with_capacity(bytes_arr.len());
	// 	for b in bytes_arr {
	// 		bytes.push(b.as_u64()? as u8);
	// 	}
	// 	let xt = <crate::subxt_config::DefaultGradiumExtrinsicParams<GradiumConfig> as Decode>::decode(&mut &bytes[..]).ok()?;
	// 	extrinsics.push(xt);
	// }
	let block_inner = sp_runtime::generic::Block { header, extrinsics };
	// Parse justifications
	let justifications: Option<sp_runtime::Justifications> =
		serde_json::from_value(block.get("justifications")?.clone()).unwrap();

	Some(sp_runtime::generic::SignedBlock {
		block: block_inner,
		justifications,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[tokio::test]
	async fn test_fetch_finality_proofs() {
		env_logger::init();
		let client = GradiumHost::new("ws://localhost:9944".parse().unwrap())
			.await
			.unwrap();
		let proofs = client
			.fetch_gradium_finality_proofs(100, 400)
			.await
			.unwrap();

		println!("proofs: {:?}", proofs);
	}
}
