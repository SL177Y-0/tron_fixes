use super::*;
use crate::{decode_tron_address, encode_tron_address, TronGrpcClient};
use anyhow::anyhow;
use hex;
use sp_core::{H256};
use std::str::FromStr;

async fn setup_client() -> anyhow::Result<TronGrpcClient> {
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
		"TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS",
		private_key,
	)
	.await
}

#[tokio::test]
async fn test_get_grandpa_hash() -> anyhow::Result<()> {
	let mut client = setup_client().await?;
	let last_finalized_hash = client.get_grandpa_last_finalized_hash().await?;
	let expected_hash =
		H256::from_str("0x0101010101010101010101010101010101010101010101010101010101010101")?;
	assert_eq!(last_finalized_hash, expected_hash);
	Ok(())
}

#[tokio::test]
async fn test_get_last_processed_nonce() -> anyhow::Result<()> {
	let mut client = setup_client().await?;
	let last_nonce = client.get_last_processed_nonce().await?;
	assert_eq!(last_nonce, 1);
	Ok(())
}

#[test]
fn test_tron_address_encoding() {
	// Test case with known address
	// This is a real TRON address with correct SHA-256 checksum
	let raw_address = hex::decode("41647fb5b8d65139079f0956176e778e9e9c2b4aba").unwrap();
	let base58_address = encode_tron_address(&raw_address);
	assert_eq!(base58_address, "TK8bZgHNArJRCvehhZ5dzw13BrKcSVJfJW");

	// Test that it starts with 'T'
	assert!(
		base58_address.starts_with('T'),
		"TRON address should start with 'T'"
	);
}

#[test]
fn test_tron_address_decoding() {
	// This is a real TRON address with correct SHA-256 checksum
	let base58_address = "TK8bZgHNArJRCvehhZ5dzw13BrKcSVJfJW";
	let raw_address = decode_tron_address(base58_address).unwrap();

	// Check the decoded address
	assert_eq!(raw_address.len(), 21, "Decoded address should be 21 bytes");
	assert_eq!(raw_address[0], 0x41, "First byte should be 0x41");
	assert_eq!(
		hex::encode(&raw_address),
		"41647fb5b8d65139079f0956176e778e9e9c2b4aba"
	);
}

#[test]
fn test_tron_address_roundtrip() {
	// Test encoding followed by decoding
	let original_raw = hex::decode("4159d544a156397414fc8a70110c5d09878a6dc121").unwrap();
	let encoded = encode_tron_address(&original_raw);
	let decoded = decode_tron_address(&encoded).unwrap();
	assert_eq!(
		original_raw, decoded,
		"Address should remain unchanged after roundtrip"
	);
}

#[test]
fn test_invalid_addresses() {
	// Test invalid length
	assert!(decode_tron_address("TUVdiR").is_err());

	// Test invalid checksum
	let mut address = "THph9K2M2nLvkianrMGswRhz5hjSA9fuH7".to_string();
	address.pop();
	address.push('1');
	assert!(decode_tron_address(&address).is_err());

	// Test invalid prefix (not starting with T)
	assert!(decode_tron_address("AHph9K2M2nLvkianrMGswRhz5hjSA9fuH7").is_err());
}

#[test]
#[should_panic(expected = "TRON address must be 21 bytes")]
fn test_encode_invalid_length() {
	let invalid_raw = vec![0x41; 20]; // Too short
	encode_tron_address(&invalid_raw);
}

#[test]
#[should_panic(expected = "TRON address must start with 0x41")]
fn test_encode_invalid_prefix() {
	let mut invalid_raw = vec![0x41; 21];
	invalid_raw[0] = 0x42; // Wrong prefix
	encode_tron_address(&invalid_raw);
}

#[tokio::test]
async fn test_send_inward_transfer() {
	// These assertions are based on contract: TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS
	let mut client = setup_client().await.unwrap();
	let last_grandpa_state = client.get_grandpa_last_finalized_hash().await.unwrap();
	assert_eq!(last_grandpa_state, H256::from([01; 32]));
	let last_processed_nonce = client.get_last_processed_nonce().await.unwrap();
	assert_eq!(last_processed_nonce, 1);
	let journal = vec![1, 2, 3];
	let seal = vec![4, 5, 6];
	client.send_inward_transfer(journal, seal).await.unwrap()
}

#[tokio::test]
async fn test_signing() {
	// These assertions are based on contract: TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS
	let mut client = setup_client().await.unwrap();
	let mut trigger = TriggerSmartContract::default();
	trigger.contract_address = client.verifier_contract.clone();
	trigger.owner_address = client.owner_address.clone();

	// Make the call to get the transaction
	let request = tonic::Request::new(trigger);
	let response = client.client.trigger_contract(request).await.unwrap();
	let transaction_ext = response.into_inner();
	// Get the transaction and sign it
	let tx = transaction_ext
		.transaction
		.ok_or_else(|| anyhow!("No transaction returned"))
		.unwrap();
	let signature: Vec<u8> = client.sign_transaction(tx.clone()).unwrap().signature[0].clone();

	let mut sig = [0u8; 65];
	sig.copy_from_slice(signature.as_slice());
	// Normalize `v` to 0/1 as required by the recovery primitive.
	if sig[64] >= 27 {
		sig[64] = sig[64].saturating_sub(27);
	}

	// 1. Prost-encode raw_data
	let raw_data = tx
		.raw_data
		.as_ref()
		.ok_or_else(|| anyhow!("Transaction has no raw_data"))
		.unwrap();
	let raw_bytes = raw_data.encode_to_vec();

	// 2. Keccak-256 hash
	let msg_hash = sha2_256(&raw_bytes);

	// Recover the uncompressed 64-byte public key (X || Y) using Substrate's host function.
	let uncompressed_pub = match sp_io::crypto::secp256k1_ecdsa_recover(&sig, &msg_hash) {
		Ok(pk) => pk,
		Err(_) => {
			panic!("Block verification failed: Could not recover public key");
		}
	};

	// In TRON, like Ethereum:
	// 1. Take keccak-256 hash of the uncompressed public key (no 0x04 prefix)
	let keccak_hash = sp_core::hashing::keccak_256(&uncompressed_pub);

	// 2. Take the last 20 bytes of the hash
	let address_bytes = &keccak_hash[keccak_hash.len() - 20..];

	// 3. Add the '41' prefix (TRON network identifier)
	let mut computed_witness_address = vec![0x41];
	computed_witness_address.extend_from_slice(address_bytes);
	println!(
		"Witness address: {:?}",
		encode_tron_address(&computed_witness_address)
	);
	assert_eq!(
		client.owner_address, computed_witness_address,
		"Recovery failed"
	)
}
