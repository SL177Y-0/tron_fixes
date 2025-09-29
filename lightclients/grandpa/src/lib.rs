#![cfg_attr(not(feature = "std"), no_std)]

/// Based on https://github.com/polytope-labs/hyperbridge/tree/main/modules/consensus/grandpa
use anyhow::anyhow;
use bridge_common::Network;
use grandpa_primitives::*;
use grandpa_verifier_primitives::ConsensusState;
use primitive_types::H256;
use sp_core::bytes::to_hex;
use sp_runtime::codec;
use sp_runtime::traits::{Header, One};
use sp_state_machine::read_proof_check;
use std::collections::BTreeMap;

pub struct GrandpaLightClient {
	pub consensus_state: ConsensusState,
	pub network: Network,
}

impl GrandpaLightClient {
	pub fn initialize(consensus_state: ConsensusState, network: Network) -> Self {
		Self {
			consensus_state,
			network,
		}
	}

	pub fn next_batch<H>(
		&mut self,
		batch: OutwardTransferProofsWithFinalityProofs<H>,
	) -> anyhow::Result<BTreeMap<u64, Vec<u8>>>
	where
		H: Header<Hash = H256, Number = u32> + codec::Decode,
		u32: From<<H as Header>::Number>,
		H::Number: finality_grandpa::BlockNumberOps + One,
	{
		let OutwardTransferProofsWithFinalityProofs {
			finality_proof,
			at,
			storage_proof,
		} = batch;
		let (new_state, _, mut finalized_hashes, ancestry_chain) =
			grandpa_verifier::verify_grandpa_finality_proof(
				self.consensus_state.clone(),
				finality_proof,
			)?;
		println!("Verified finality proof");
		self.consensus_state = new_state;

		finalized_hashes.sort();
		let mut verified_outward_transfers = BTreeMap::new();
		let mut storage_keys = BTreeMap::new();
		for outgoing_nonce in storage_proof.nonces {
			let key = bridge_pallet_outward_transfers_storage_key(outgoing_nonce, self.network);
			println!(
				"Fetching storage key: {:?} for nonce: {}",
				to_hex(key.0.as_slice(), false),
				outgoing_nonce
			);
			storage_keys.insert(key.0, outgoing_nonce);
		}
		if storage_keys.is_empty() {
			return Ok(BTreeMap::new());
		}
		let header = ancestry_chain
			.header(&at)
			.expect("Headers have been checked by AncestryChain; qed");
		let proof = sp_trie::StorageProof::new(storage_proof.storage_proof);

		println!("Fetched read proof at: {:?}", header.hash());
		// verify patricia-merkle state proofs
		let mut result = read_proof_check::<sha3_substrate_hashing::Sha3Hashing, _>(
			*header.state_root(),
			proof,
			storage_keys.keys().map(|key| key.as_slice()),
		)
		.map_err(|err| anyhow!("error verifying storage read proofs: {err:?}"))?;

		for (storage_key, outgoing_nonce) in storage_keys {
			let storage_value = result
				.remove(&storage_key)
				.ok_or(anyhow!("Expected {storage_key:?} to be present"))?
				.ok_or(anyhow!(
					"Outward transfers storage value can't be None for key: {outgoing_nonce:?}"
				))?;
			println!("Verified outgoing nonce: {outgoing_nonce} with value: {storage_value:?}");
			verified_outward_transfers.insert(outgoing_nonce, storage_value);
		}
		Ok(verified_outward_transfers)
	}
}

#[cfg(test)]
mod tests {
	use crate::GrandpaLightClient;
	use gradium_client::subxt::gradium::runtime_types::bridge_common::Network;
	use gradium_client::subxt::{GradiumHeader, GradiumHost};
	use gradium_client::subxt_config::GradiumConfig;
	use grandpa_primitives::{
		bridge_pallet_outward_transfers_storage_key, OutwardTransferProofsWithFinalityProofs,
		StorageProofs,
	};
	use grandpa_prover::{GrandpaProver, ProverOptions};
	use grandpa_verifier_primitives::FinalityProof;
	use primitive_types::H256;
	use sp_core::bytes::from_hex;
	use std::str::FromStr;

	#[test]
	pub fn test_storage_key_generation() {
		let expected = from_hex("0xe6991a77b75772082ed70e0f6bfcb472ac2b29d8e83fcacefb4e9b52159a86ff9ea2d098b5f70192f96c06f38d3fbc970100000000000000").unwrap();
		let key = bridge_pallet_outward_transfers_storage_key(1).0;
		assert_eq!(key, expected);
	}

	#[tokio::test]
	pub async fn test_full_flow() {
		env_logger::init();
		let host = GradiumHost::new("ws://localhost:9944".parse().unwrap())
			.await
			.unwrap();
		let previous_finalized_head =
			H256::from_str("0x2a06949fa43d0d2d0af10001ac9e9941ff0bd7f09a4b7f0bb673cca32ca13d94")
				.unwrap();
		let last_finalized_header: GradiumHeader = host
			.fetch_header(previous_finalized_head.0.into())
			.await
			.unwrap();
		let last_finalized_head = host.fetch_last_finalized_head().await.unwrap();
		let initial_state = host
			.fetch_grandpa_state_at(Some(previous_finalized_head.0.into()))
			.await
			.unwrap();
		let at = initial_state.latest_hash;
		let mut grandpa =
			GrandpaLightClient::initialize(initial_state.clone(), Network::BSC.into());
		println!("Initial: {}", grandpa.consensus_state.latest_height);
		let finality_proof = host
			.fetch_gradium_finality_proofs(initial_state.latest_height, 2000)
			.await
			.unwrap();
		let (read_proof, nonces) = host
			.fetch_read_proofs_for_pending_nonces(0, Network::BSC, finality_proof.block.0.into())
			.await
			.unwrap();
		let batch = OutwardTransferProofsWithFinalityProofs {
			finality_proof: finality_proof.clone(),
			at: finality_proof.block.0.into(),
			storage_proof: StorageProofs {
				storage_proof: read_proof,
				nonces,
			},
		};

		// std::fs::write("../../relayers/outward/bsc/bsc-host/initial_state.scale",initial_state.encode()).unwrap();
		// std::fs::write("../../relayers/outward/bsc/bsc-host/batch.scale",batch.encode()).unwrap();

		let verified_nonces = grandpa.next_batch(batch).unwrap();
		println!("Final: {}", grandpa.consensus_state.latest_height);
		println!("Final: {:?}", grandpa.consensus_state.latest_hash);
		assert_eq!(verified_nonces.len(), 1);
	}
}
