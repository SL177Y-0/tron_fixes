use super::*;
use crate::protocol::{Block, BlockExtention};
use crate::traits::BlockVerification;
use anyhow::Result;
use bridge_common::InwardRemittance;
use prost::Message;
use sp_core::H160;
use std::fs;
use tron_client::TronGrpcClient;

// Helper function to setup test client
async fn setup_client() -> Result<TronGrpcClient> {
	// 1) Point at Nile's gRPC fullnode
	let endpoint = "http://grpc.nile.trongrid.io:50051/";

	// 2) No token needed on Nile—pass empty
	let token = "";
	// 4) Your testnet account's private key (hex, no "0x")
	let private_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

	// Connect!
	TronGrpcClient::connect_with_token(
		endpoint.to_string(),
		token,
		"TA6rvgYFo7PFWZPfEVBu5xcr1NPqDknS3G",
		private_key,
	)
	.await
}

// Helper function to create a test LightClient instance
async fn setup_lightclient() -> Result<(TronLightClientState, TronGrpcClient)> {
	let mut client = setup_client().await?;

	// Get the list of witnesses (super representatives)
	let witnesses = client.list_witnesses().await?;
	let mut active_srs = Vec::new();
	let super_representatives: Vec<SR> = witnesses
		.witnesses
		.iter()
		.map(|w| {
			if w.is_jobs {
				active_srs.push(w.address.clone().try_into().unwrap());
			}
			w.address.clone().try_into().unwrap()
		})
		.collect();

	// Initialize votes map
	let mut votes: BoundedBTreeMap<SR, i64, MaxExpectedValidators> = BoundedBTreeMap::new();
	for witness in &witnesses.witnesses {
		let mut addr = [0u8; 21];
		addr.copy_from_slice(&witness.address);
		votes.try_insert(addr, witness.vote_count).unwrap();
	}

	// Get maintenance time
	let next_maintenance_time = client.get_next_maintenance_time().await?;
	// Create LightClient instance
	let lightclient = TronLightClientState::new(
		BoundedVec::truncate_from(active_srs),
		BoundedVec::truncate_from(super_representatives),
		BoundedBTreeMap::new(),
		BoundedBTreeMap::new(), // No witness permissions for test
		BoundedBTreeMap::new(),
		BoundedBTreeMap::new(), // voter_tp
		decode_tron_address("TA6rvgYFo7PFWZPfEVBu5xcr1NPqDknS3G")
			.unwrap()
			.try_into()
			.unwrap(),
		next_maintenance_time,
		<protocol::Block as prost::Message>::decode(
			&client.get_block("").await?.encode_to_vec()[..],
		)
		.expect("Failed to decode block"),
	).expect("Expected the tron lightclient to initialize");

	Ok((lightclient, client))
}

// #[tokio::test]
// async fn test_block_verification() -> Result<()> {
//     let start_block: usize = 57723212;
//     let mut blocks: Vec<Block> = Vec::with_capacity(10);
//     for blk_num in (start_block + 1)..start_block+10 {
//         let filename = format!("fixtures/blocks/{}.pb",blk_num);
//         let start_fixture = fs::read(filename)?;
//         let block_ext = BlockExtention::decode(&start_fixture[..])?;
//         println!("block {} is {}", blk_num, hex::encode(&block_ext.blockid));
//         blocks.push(block_ext.try_into().expect("Failed to convert block ext to block"));
//     }
//     assert_ne!(blocks.len(), 0, "Number of blocks cannot be empty");
//
//     // Load the fixture files
//     let start_fixture = fs::read_to_string("fixtures/tron_lightclient_start_round_fixture.json")?;
//     let mut lightclient: TronLightClientState = serde_json::from_str(&start_fixture)?;
//     lightclient.last_confirmed_block = (start_block as i64, hex::decode("000000000370c94c85434ab02be3aaca4eaa1bd14264a81bb978621a037326b8")?.try_into().unwrap());
//     lightclient.vote_deltas.clear();
//
//     // Test block verification
//     for block in blocks {
//         assert!(block.verify_block(
//             &lightclient.super_representatives,
//             &lightclient.witness_permission_addrs
//         ));
//     }
//
//     Ok(())
// }

#[tokio::test]
async fn test_block_hash_computation() -> Result<()> {
	let start_block: usize = 57723212;
	let mut blocks: Vec<Block> = Vec::with_capacity(10);
	for blk_num in (start_block + 1)..start_block + 10 {
		let filename = format!("fixtures/blocks/{}.pb", blk_num);
		let start_fixture = fs::read(filename)?;
		let block_ext = BlockExtention::decode(&start_fixture[..])?;
		println!("block {} is {}", blk_num, hex::encode(&block_ext.blockid));
		blocks.push(
			block_ext
				.try_into()
				.expect("Failed to convert block ext to block"),
		);
	}
	assert_ne!(blocks.len(), 0, "Number of blocks cannot be empty");

	// Test individual block hash computations
	for block in &blocks {
		// Test block hash computation
		let block_hash = block.compute_block_hash();
		assert!(block_hash.is_some());

		// Test raw hash computation
		let raw_hash = block.compute_raw_hash();
		assert!(raw_hash.is_some());
	}

	// Test block hash chain continuity
	for i in 0..blocks.len() - 1 {
		let current_block = &blocks[i];
		let next_block = &blocks[i + 1];

		let current_hash = current_block
			.compute_block_hash()
			.expect("Block hash computation should not fail");

		// Get parent hash from next block's header
		if let Some(header) = &next_block.block_header {
			if let Some(raw_data) = &header.raw_data {
				assert_eq!(
					current_hash.as_slice(),
					raw_data.parent_hash.as_slice(),
					"Block hash mismatch: block {} hash does not match parent_hash of block {}",
					i,
					i + 1
				);
			}
		}
	}

	Ok(())
}

#[tokio::test]
async fn test_process_deposit_transaction() -> Result<()> {
	let (lightclient, mut client) = setup_lightclient().await?;

	let transactions = vec![
		client
			.get_transaction("853668a71cfd4b44c3f9bfdfb63097cb32b6d8d417099da70921efb7080fc27b")
			.await?,
		client
			.get_transaction("851f3d418d279dbc096d033a641ded2ef3a34c318e18357a4e27131241dccc5b")
			.await?,
		client
			.get_transaction("e67a12b79e40f27ac3da7a0ddbd4fe1527e878afe434a36e56d89e0f67396606")
			.await?,
	];

	let expected_deposits = vec![
		InwardRemittance {
			beneficiary: H160::from_slice(
				&decode_tron_address("TGDvgGGFuZgLmNdavn1x7UrAWjijjdPTi9")?[1..],
			),
			token_address: H160::from_slice(
				&decode_tron_address("TXYZopYRdj2D9XRtbG411XZZ3kM5VkAeBf")?[1..],
			),
			amount: 10000000000000,
			nonce: 0,
		},
		// Native transfer
		InwardRemittance {
			beneficiary: H160::from_slice(
				&decode_tron_address("TGDvgGGFuZgLmNdavn1x7UrAWjijjdPTi9")?[1..],
			),
			token_address: H160::zero(),
			amount: 10, // this is the expected value
			nonce: 0,
		},
		InwardRemittance {
			beneficiary: H160::from_slice(
				&decode_tron_address("TGDvgGGFuZgLmNdavn1x7UrAWjijjdPTi9")?[1..],
			),
			token_address: H160::from_slice(
				&decode_tron_address("TJVEigB86FVGnJP2RvX7Fbu7PoqUTVsMp7")?[1..],
			),
			amount: 10,
			nonce: 0,
		},
	];

	for (tx, expected) in transactions.iter().zip(expected_deposits.iter()) {
		let info = lightclient
			.extract_deposit_info(&protocol::Transaction::decode(&tx.encode_to_vec()[..])?)
			.expect("Failed to extract deposit info");
		assert_eq!(
			info.beneficiary, expected.beneficiary,
			"Beneficiary mismatch"
		);
		assert_eq!(
			info.token_address, expected.token_address,
			"Token address mismatch"
		);
		assert_eq!(info.amount, expected.amount, "Amount mismatch");
		assert_eq!(info.nonce, expected.nonce, "Nonce mismatch");
	}

	Ok(())
}

#[tokio::test]
async fn test_vote_processing() -> Result<()> {
	let (lightclient, mut client) = setup_lightclient().await?;
	let transactions = vec![
		client
			.get_transaction("4fdbb5121660d9a744abb40d28d2e7bc627c58df555cece0cbb4332365e3ff52")
			.await?,
		client
			.get_transaction("f23fe4c744f8a45d7fc5cbe8bd481ccc5e6840512aeba881a10190d29f1af65e")
			.await?,
	];

	let expected_votes = vec![
		vec![(
			hex::decode("41f8dddf4de6f575b7fbbf7e7fc5a496554d693c51").unwrap(),
			hex::decode("41351b95e29c2514b7b8183cbc81a8e08c68e8833b").unwrap(),
			2000,
		)],
		vec![
			(
				hex::decode("41daadd0648dff843615f47597191dce30767a4044").unwrap(),
				hex::decode("41351b95e29c2514b7b8183cbc81a8e08c68e8833b").unwrap(),
				904,
			),
			(
				hex::decode("41daadd0648dff843615f47597191dce30767a4044").unwrap(),
				hex::decode("4139e58c94e9877bbe5556ee7acc6d6d428a3929e9").unwrap(),
				902,
			),
			(
				hex::decode("41daadd0648dff843615f47597191dce30767a4044").unwrap(),
				hex::decode("41010f8928947769a5cd54b1f4a5c9b7d3e497994b").unwrap(),
				902,
			),
		],
	];

	for (tx, expected) in transactions.iter().zip(expected_votes.iter()) {
		let votes = lightclient
			.extract_vote_info(&protocol::Transaction::decode(&tx.encode_to_vec()[..])?)
			.expect("Failed to extract vote info");
		assert_eq!(&votes, expected, "Vote info mismatch");
	}

	Ok(())
}
// #[test]
// #[ignore] // Ignored signed we can't accurately get TRON's historical state, this might be wrong.
// fn test_load_lightclient_from_fixtures() -> Result<()> {
//     // Load the fixture files
//     let start_fixture = fs::read_to_string("fixtures/tron_lightclient_start_round_fixture.json")?;
//     let end_fixture = fs::read_to_string("fixtures/tron_lightclient_end_round_fixture.json")?;
//
//     // start block: #57723212
//     // end block: #57737564
//     let start_block: usize = 57723212;
//     let end_block = 57737564 + 18;
//
//     let mut start_lightclient_state: TronLightClientState = serde_json::from_str(&start_fixture)?;
//     start_lightclient_state.latest_confirmed_block = (start_block as i64, hex::decode("000000000370c94c85434ab02be3aaca4eaa1bd14264a81bb978621a037326b8")?.try_into().unwrap());
//     start_lightclient_state.vote_deltas.clear();
//     let expected_final_lightclient_state: TronLightClientState = serde_json::from_str(&end_fixture)?;
//
//     let mut blocks: Vec<Block> = Vec::with_capacity(end_block-start_block);
//     for blk_num in (start_block + 1)..end_block {
//         let filename = format!("fixtures/blocks/{}.pb",blk_num);
//         let start_fixture = fs::read(filename)?;
//         let block_ext = BlockExtention::decode(&start_fixture[..])?;
//         println!("block {} is {}", blk_num, hex::encode(&block_ext.blockid));
//         blocks.push(block_ext.try_into().expect("Failed to convert block ext to block"));
//     }
//
//     start_lightclient_state.verify_and_apply_blocks(blocks)?;
//
//     // Assert each field individually
//     assert_eq!(
//         start_lightclient_state.super_representatives,
//         expected_final_lightclient_state.super_representatives,
//         "Super representatives mismatch"
//     );
//
//     assert_maps_eq(
//         &start_lightclient_state.votes,
//         &expected_final_lightclient_state.votes,
//         "Votes mismatch"
//     );
//
//     assert_maps_eq(
//         &start_lightclient_state.voter_votes,
//         &expected_final_lightclient_state.voter_votes,
//         "Voter votes mismatch"
//     );
//
//     assert_eq!(
//         start_lightclient_state.latest_confirmed_block,
//         expected_final_lightclient_state.latest_confirmed_block,
//         "Latest confirmed block number mismatch"
//     );
//
//     assert_eq!(
//         start_lightclient_state.witness_permission_addrs,
//         expected_final_lightclient_state.witness_permission_addrs,
//         "Witness permission addresses mismatch"
//     );
//
//     assert_eq!(
//         start_lightclient_state.next_maintenance_time,
//         expected_final_lightclient_state.next_maintenance_time,
//         "Next maintenance time mismatch"
//     );
//
//     assert_eq!(
//         start_lightclient_state.verifier_contract,
//         expected_final_lightclient_state.verifier_contract,
//         "Verifier contract mismatch"
//     );
//
//     Ok(())
// }

#[test]
fn test_block_scale_codec() -> anyhow::Result<()> {
	use crate::protocol::{Block, BlockExtention};
	use prost::Message;
	use std::fs;

	// Load a block from fixtures
	let block_num = 57737574;
	let filename = format!("fixtures/blocks/{}.pb", block_num);
	let fixture_bytes = fs::read(filename)?;

	// First decode it from protobuf format as BlockExtention
	let block_ext = BlockExtention::decode(&fixture_bytes[..])?;

	// Convert BlockExtention to Block
	let original_block = Block::try_from(block_ext)
		.map_err(|_| anyhow::anyhow!("Failed to convert BlockExtention to Block"))?;

	// Verify original block has required fields before encoding
	assert!(
		original_block.block_header.is_some(),
		"Original block header is none"
	);
	assert!(
		original_block
			.block_header
			.as_ref()
			.unwrap()
			.raw_data
			.is_some(),
		"Original header raw data is none"
	);
	println!("Original block header: {:?}", original_block.block_header);

	// Encode using scale codec
	let encoded = scale_codec::Encode::encode(&original_block);

	// Decode back using scale codec
	let decoded_block = <protocol::Block as Decode>::decode(&mut &encoded[..])?;

	// Verify decoded block has required fields
	assert!(
		decoded_block.block_header.is_some(),
		"Decoded block header is none"
	);
	assert!(
		decoded_block
			.block_header
			.as_ref()
			.unwrap()
			.raw_data
			.is_some(),
		"Decoded header raw data is none"
	);
	println!("Decoded block header: {:?}", decoded_block.block_header);

	// Compare headers in detail
	let original_header = original_block.block_header.as_ref().unwrap();
	let decoded_header = decoded_block.block_header.as_ref().unwrap();

	// Compare raw data of headers
	let original_raw = original_header.raw_data.as_ref().unwrap();
	let decoded_raw = decoded_header.raw_data.as_ref().unwrap();

	assert_eq!(original_raw.number, decoded_raw.number);
	assert_eq!(original_raw.witness_address, decoded_raw.witness_address);
	assert_eq!(original_raw.parent_hash, decoded_raw.parent_hash);
	assert_eq!(original_raw.timestamp, decoded_raw.timestamp);
	assert_eq!(original_raw.version, decoded_raw.version);
	assert_eq!(original_raw.witness_id, decoded_raw.witness_id);

	// Compare witness signatures
	assert_eq!(
		original_header.witness_signature,
		decoded_header.witness_signature
	);

	// Verify transactions are preserved
	assert_eq!(
		original_block.transactions.len(),
		decoded_block.transactions.len()
	);

	// Test that we can encode and decode the block again (double round trip)
	let reencoded = scale_codec::Encode::encode(&decoded_block);
	let redecoded = <protocol::Block as Decode>::decode(&mut &reencoded[..])?;
	assert!(
		redecoded.block_header.is_some(),
		"Re-decoded block header is none"
	);
	assert!(
		redecoded.block_header.as_ref().unwrap().raw_data.is_some(),
		"Re-decoded header raw data is none"
	);

	Ok(())
}

#[test]
fn test_block_verification() -> anyhow::Result<()> {
	// Load a block from fixtures
	let block_num = 57737574;
	let filename = format!("fixtures/blocks/{}.pb", block_num);
	let fixture_bytes = fs::read(filename)?;

	// First decode it from protobuf format as BlockExtention
	let block_ext = BlockExtention::decode(&fixture_bytes[..])?;

	// Convert BlockExtention to Block
	let block = Block::try_from(block_ext)
		.map_err(|_| anyhow::anyhow!("Failed to convert BlockExtention to Block"))?;

	let witness_address: SR = block
		.block_header
		.as_ref()
		.unwrap()
		.raw_data
		.as_ref()
		.unwrap()
		.witness_address
		.clone()
		.try_into()
		.unwrap();
	let srs = vec![witness_address];

	let list_checker = &|signer: SR| srs.contains(&signer);

	assert!(
		block.verify_block(list_checker, list_checker),
		"Block verification failed"
	);
	Ok(())
}

#[test]
fn test_decode_encode_tron_address_roundtrip() {
    // Round-trip decoding and encoding of a known TRON address
    let addr_str = "TK8bZgHNArJRCvehhZ5dzw13BrKcSVJfJW";
    let raw = decode_tron_address(addr_str).expect("Failed to decode valid TRON address");
    let encoded = encode_tron_address(&raw);
    assert_eq!(encoded, addr_str);
}

#[test]
fn test_compute_and_verify_state_hash() {
    use sp_core::H256;
    use sp_runtime::{BoundedBTreeMap, BoundedVec};
    // Create a minimal light-client state
    let sr: SR = [0x41; 21];
    let super_reps = BoundedVec::truncate_from(vec![sr]);
    let state = TronLightClientState {
		active_witnesses: super_reps.clone(),
        sr_candidates: super_reps,
        votes: BoundedBTreeMap::new(),
        voter_votes: BoundedBTreeMap::new(),
        voter_tp: BoundedBTreeMap::new(),
        witness_permission_keys: BoundedBTreeMap::new(),
        vote_deltas: BoundedBTreeMap::new(),
        next_maintenance_time: 0,
        verifier_contract: sr,
        last_confirmed_block: (0, [0u8; 32]),
    };
    let hash = state.compute_state_hash();
    // verify_state should return true for the correct hash
    assert!(state.verify_state(hash));
    // and false for an incorrect hash
    assert!(!state.verify_state(H256::zero()));
}

#[test]
fn test_tx_succeeded_various_scenarios() {
    use crate::protocol::Transaction;
    use crate::protocol::transaction::Result;
    // empty ret vector should be false
    let tx = Transaction::default();
    assert!(!TronLightClientState::tx_succeeded(&tx));

    // successful case: ret=0, contract_ret=1
    let mut tx = Transaction::default();
    tx.ret = vec![Result { r#ret: 0, contract_ret: 1, ..Default::default() }];
    assert!(TronLightClientState::tx_succeeded(&tx));

    // failure case: ret != 0
    let mut tx = Transaction::default();
    tx.ret = vec![Result { r#ret: 2, contract_ret: 1, ..Default::default() }];
    assert!(!TronLightClientState::tx_succeeded(&tx));

    // failure case: contract_ret != 1
    let mut tx = Transaction::default();
    tx.ret = vec![Result { r#ret: 0, contract_ret: 2, ..Default::default() }];
    assert!(!TronLightClientState::tx_succeeded(&tx));
}

#[test]
fn test_permission_update_process_and_extract_none() {
    // Set up a minimal light client state with one super representative
    let sr: SR = [0x41; 21];
    let mut state = TronLightClientState {
		active_witnesses: BoundedVec::truncate_from(vec![sr]),
        sr_candidates: BoundedVec::truncate_from(vec![sr]),
        votes: BoundedBTreeMap::new(),
        voter_votes: BoundedBTreeMap::new(),
        voter_tp: BoundedBTreeMap::new(),
        witness_permission_keys: BoundedBTreeMap::new(),
        vote_deltas: BoundedBTreeMap::new(),
        next_maintenance_time: 0,
        verifier_contract: sr,
        last_confirmed_block: (0, [0u8; 32]),
    };

    // Extract on an empty transaction should return None
    let tx = protocol::Transaction::default();
    assert!(state.extract_permission_update_info(&tx).is_none());

    // Process a removal (None) should ensure no key remains
    state.process_permission_update(sr, None);
    assert!(!state.witness_permission_keys.contains_key(&sr));

    // Process an addition (Some key) should reset to owner
    state.process_permission_update(sr, Some([0x42; 21]));
    assert_eq!(state.witness_permission_keys.get(&sr), Some(BoundedVec::truncate_from(vec![[0x42; 21]])).as_ref());

    // Process a reset by adding owner as key should remove mapping
    state.process_permission_update(sr, Some(sr));
    assert!(!state.witness_permission_keys.contains_key(&sr));
}

// Add tests for confirmation threshold
#[test]
fn test_get_confirmation_threshold_various_counts() {
    let sr: SR = [0x41; 21];

    let srs_10 = BoundedVec::truncate_from(vec![sr; 10]);
    let state_10 = TronLightClientState {
		active_witnesses: srs_10.clone(),
        sr_candidates: srs_10,
        votes: BoundedBTreeMap::new(),
        voter_votes: BoundedBTreeMap::new(),
        voter_tp: BoundedBTreeMap::new(),
        witness_permission_keys: BoundedBTreeMap::new(),
        vote_deltas: BoundedBTreeMap::new(),
        next_maintenance_time: 0,
        verifier_contract: sr,
        last_confirmed_block: (0, [0u8; 32]),
    };
    assert_eq!(state_10.get_confirmation_threshold(), (10 * 7) / 10);

    let srs_27 = BoundedVec::truncate_from(vec![sr; 27]);
    let state_27 = TronLightClientState {
		active_witnesses: srs_27.clone(),
		sr_candidates: srs_27,
        votes: BoundedBTreeMap::new(),
        voter_votes: BoundedBTreeMap::new(),
        voter_tp: BoundedBTreeMap::new(),
        witness_permission_keys: BoundedBTreeMap::new(),
        vote_deltas: BoundedBTreeMap::new(),
        next_maintenance_time: 0,
        verifier_contract: sr,
        last_confirmed_block: (0, [0u8; 32]),
    };
    assert_eq!(state_27.get_confirmation_threshold(), (27 * 7) / 10);
}
