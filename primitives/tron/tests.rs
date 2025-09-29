use super::*;
use crate::protocol::{Block, BlockExtention};
use anyhow::Result;
use bridge_common::InwardRemittance;
use std::collections::HashMap;
use std::str::FromStr;
use tron_client::{TronGrpcClient, address_format::decode_tron_address};
use std::fs;
use serde_json;
use std::hash::Hash;
use std::cmp::Eq;

// Helper function to setup test client
async fn setup_client() -> Result<TronGrpcClient> {
	// 1) Point at Nile's gRPC fullnode
	let endpoint = "http://grpc.nile.trongrid.io:50051/";

	// 2) No token needed on Nile—pass empty
	let token = "";
	let verifier_contract = decode_tron_address("TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS")
		.expect("Correct tron address needed");
	// 4) Your testnet account's private key (hex, no "0x")
	let private_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

	// Connect!
	TronGrpcClient::connect_with_token(endpoint.to_string(), token, verifier_contract, private_key)
		.await
}

// Helper function to create a test LightClient instance
async fn setup_lightclient() -> Result<(Lightclient, TronGrpcClient)> {
	let mut client = setup_client().await?;

	// Get the list of witnesses (super representatives)
	let witnesses = client.list_witnesses().await?;
	let super_representatives: Vec<Vec<u8>> = witnesses
		.witnesses
		.iter()
		.map(|w| w.address.clone())
		.collect();

	// Initialize votes map
	let mut votes = HashMap::new();
	for witness in &witnesses.witnesses {
		let mut addr = [0u8; 21];
		addr.copy_from_slice(&witness.address);
		votes.insert(addr, witness.vote_count);
	}

	// Get maintenance time
	let next_maintenance_time = client.get_next_maintenance_time().await?;

	// Get verifier contract address
	let verifier_contract = decode_tron_address("TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS")
		.expect("Correct tron address needed");

	// Create LightClient instance
	let lightclient = Lightclient::new(
		super_representatives,
		votes,
		HashMap::new(), // No witness permissions for test
		verifier_contract,
		next_maintenance_time,
		Block::decode(&client.get_block("").await?.encode_to_vec()[..])
			.expect("Failed to decode block"),
	);

	Ok((lightclient, client))
}

#[tokio::test]
async fn test_block_verification() -> Result<()> {
	let start_block: usize = 57723212;
	let mut blocks: Vec<Block> = Vec::with_capacity(10);
	for blk_num in (start_block + 1)..start_block+10 {
		let filename = format!("fixtures/blocks/{}.pb",blk_num);
		let start_fixture = fs::read(filename)?;
		let block_ext = BlockExtention::decode(&start_fixture[..])?;
		println!("block {} is {}", blk_num, hex::encode(&block_ext.blockid));
		blocks.push(block_ext.try_into().expect("Failed to convert block ext to block"));
	}
	assert_ne!(blocks.len(), 0, "Number of blocks cannot be empty");

	// Load the fixture files
	let start_fixture = fs::read_to_string("fixtures/tron_lightclient_start_round_fixture.json")?;
	let mut lightclient: Lightclient = serde_json::from_str(&start_fixture)?;
	lightclient.latest_confirmed_block = (start_block as i64, hex::decode("000000000370c94c85434ab02be3aaca4eaa1bd14264a81bb978621a037326b8")?.try_into().unwrap());
	lightclient.vote_deltas.clear();

	// Test block verification
	for block in blocks {
		assert!(block.verify_block(
			&lightclient.super_representatives,
			&lightclient.witness_permission_addrs
		));
	}

	Ok(())
}

#[tokio::test]
async fn test_block_hash_computation() -> Result<()> {
	let start_block: usize = 57723212;
	let mut blocks: Vec<Block> = Vec::with_capacity(10);
	for blk_num in (start_block + 1)..start_block+10 {
		let filename = format!("fixtures/blocks/{}.pb",blk_num);
		let start_fixture = fs::read(filename)?;
		let block_ext = BlockExtention::decode(&start_fixture[..])?;
		println!("block {} is {}", blk_num, hex::encode(&block_ext.blockid));
		blocks.push(block_ext.try_into().expect("Failed to convert block ext to block"));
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
#[ignore]
async fn test_process_deposit_transaction() -> Result<()> {
	let (lightclient, mut client) = setup_lightclient().await?;
	let transactions = vec![
		client
			.get_transaction("61c45db557e3436620b9754c1961d357c5654adb450e3b402beb47ce892b65ea")
			.await?,
		client
			.get_transaction("38d3ced2faf1b84ed7833b507c5512e673230f9a094452235d9450a3d915c3ec")
			.await?,
	];

	let expected_deposits = vec![
		InwardRemittance {
			beneficiary: H160::from_str("44995e14481c71821db3e9be796824b7b3fb532e")?,
			token_address: H160::from_str("0000000000000000000000000000000000000000")?,
			amount: 10,
			nonce: 0,
		},
		InwardRemittance {
			beneficiary: H160::from_str("44995e14481c71821db3e9be796824b7b3fb532e")?,
			token_address: H160::from_str("eca9bc828a3005b9a3b909f2cc5c2a54794de05f")?,
			amount: 10_000_000_000_000_000_000, // this is the expected value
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
