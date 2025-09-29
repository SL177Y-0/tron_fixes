#[cfg(test)]
mod tests;

// Include the generated protocol code
pub mod protocol {
	tonic::include_proto!("protocol");
}

pub use crate::protocol::{
	wallet_client::WalletClient, Account, Block, BlockLimit, BytesMessage, EmptyMessage,
	NumberMessage, TriggerSmartContract,
};
use anyhow::{anyhow, Result};
use hex;
use once_cell::sync::OnceCell;
use prost::Message;
use rustls::crypto::ring::default_provider;
use sp_core::{ecdsa, hashing::keccak_256, sha2_256, Pair, H256};
use std::str::FromStr;
use tonic::codegen::InterceptedService;
use tonic::metadata::MetadataValue;
use tonic::transport::{Channel, Endpoint};
use tron_primitives::{decode_tron_address, encode_tron_address};

static TLS_PROVIDER: OnceCell<()> = OnceCell::new();

/// x-token authentication for gRPC
#[derive(Clone)]
struct TokenAuth {
	token: String,
}

impl TokenAuth {
	fn new(token: String) -> Self {
		Self { token }
	}
}

impl tonic::service::Interceptor for TokenAuth {
	fn call(
		&mut self,
		mut request: tonic::Request<()>,
	) -> Result<tonic::Request<()>, tonic::Status> {
		// Convert to ASCII for header value
		let token = match MetadataValue::from_str(&self.token) {
			Ok(t) => t,
			Err(_) => return Err(tonic::Status::internal("Invalid token format")),
		};
		request.metadata_mut().insert("x-token", token);
		Ok(request)
	}
}

/// TRON gRPC client using generated protocol buffers
#[derive(Clone)]
pub struct TronGrpcClient {
	client: WalletClient<InterceptedService<Channel, TokenAuth>>,
	pub verifier_contract: Vec<u8>,
	owner_address: Vec<u8>, // The address that will sign transactions (21 bytes with 0x41 prefix)
	owner_key: ecdsa::Pair, // The keypair used to sign transactions
}

impl TronGrpcClient {
	/// Create a new authenticated gRPC client using x-token authentication.
	///
	/// # Arguments
	///
	/// * `endpoint` - The gRPC endpoint URL base, like "https://grpc.nile.trongrid.io:50051"
	/// * `token` - The authentication token
	/// * `verifier_contract` - The address of the verifier contract in TRON's raw format (21 bytes with 0x41 prefix)
	/// * `private_key` - The private key in hex format (without 0x prefix)
	///
	/// # Returns
	///
	/// A future that resolves to a TronGrpcClient
	pub async fn connect_with_token(
		endpoint: String,
		token: &str,
		verifier_contract: &str,
		private_key: &str,
	) -> Result<Self> {
		let verifier_contract = decode_tron_address(verifier_contract)?;
		// Create keypair from private key
		let private_key_bytes = hex::decode(private_key.trim_start_matches("0x"))
			.map_err(|e| anyhow!("Invalid private key hex: {}", e))?;
		if private_key_bytes.len() != 32 {
			return Err(anyhow!("Private key must be 32 bytes (64 hex chars)"));
		}

		let owner_key = ecdsa::Pair::from_seed_slice(&private_key_bytes)
			.map_err(|_| anyhow!("Failed to create keypair from private key"))?;

		// Calculate owner address from public key
		let public_key = owner_key.public();
		let tron_signer_address =
			tron_primitives::convert_public_key_to_tron_address(&public_key.0);
		// Install the ring‐based CryptoProvider once for the whole process - to make tests work
		TLS_PROVIDER.get_or_init(|| {
			default_provider()
				.install_default()
				.expect("Unable to install CryptoProvider for TLS");
		});

		let tls = tonic::transport::ClientTlsConfig::new().with_native_roots();
		// Create the channel with TLS
		let endpoint_ = Endpoint::from_shared(endpoint)?.tls_config(tls)?;

		println!("endpoint: {:?}", endpoint_.uri());
		let channel = endpoint_.connect().await.map_err(|e| {
			eprintln!("❌ connect error: {:?}", e);
			e
		})?;

		// Create client with token authentication
		let auth = TokenAuth::new(token.to_string());
		let client = WalletClient::with_interceptor(channel, auth);

		println!("Signer raw address: {}", hex::encode(&tron_signer_address));
		println!(
			"Relayer signer address (base58): {}",
			encode_tron_address(&tron_signer_address)
		);

		Ok(Self {
			client,
			verifier_contract,
			owner_address: Vec::from(tron_signer_address),
			owner_key,
		})
	}

	/// Get a block by ID or number
	pub async fn get_block(&mut self, id_or_num: &str) -> Result<protocol::Block> {
		if id_or_num.is_empty() {
			// Get the latest block
			let request = tonic::Request::new(EmptyMessage::default());
			let response = self.client.get_now_block(request).await?;
			let block = response.into_inner();
			if block.block_header.is_none() {
				return Err(anyhow!("Latest block not available"));
			}
			Ok(block)
		} else if id_or_num.len() == 64 {
			// Block ID (hash)
			let mut bytes_message = BytesMessage::default();
			bytes_message.value = hex::decode(id_or_num)?;
			let request = tonic::Request::new(bytes_message);
			let response = self.client.get_block_by_id(request).await?;
			let block = response.into_inner();
			if block.block_header.is_none() {
				return Err(anyhow!("Block not found for id {}", id_or_num));
			}
			Ok(block)
		} else {
			// Block number
			let block_num = id_or_num.parse::<i64>()?;
			let mut number_message = NumberMessage::default();
			number_message.num = block_num;
			let request = tonic::Request::new(number_message);
			let response = self.client.get_block_by_num(request).await?;
			let block = response.into_inner();
			if block.block_header.is_none() {
				return Err(anyhow!("Block not found for number {}", block_num));
			}
			Ok(block)
		}
	}

	pub async fn get_latest_block_number(&mut self) -> Result<i64> {
		let block = self.get_block("").await?;
		let num = block
			.block_header
			.ok_or(anyhow::Error::msg("Latest block header missing"))?
			.raw_data
			.ok_or(anyhow::Error::msg("Latest block raw data not found"))?
			.number;
		Ok(num)
	}

	pub async fn get_next_maintenance_time(&mut self) -> Result<i64> {
		let request = tonic::Request::new(EmptyMessage::default());
		let response = self.client.get_next_maintenance_time(request).await?;
		let time = response.into_inner().num;
		Ok(time)
	}

	/// Get transactions from a block by block number
	pub async fn get_block_transactions(
		&mut self,
		block_num: i64,
	) -> Result<Vec<protocol::Transaction>> {
		let mut number_message = NumberMessage::default();
		number_message.num = block_num;
		let request = tonic::Request::new(number_message);
		let response = self.client.get_block_by_num(request).await?;

		let block = response.into_inner();

		// Block has a direct list of transactions
		Ok(block.transactions)
	}

	/// Get account information by address
	///
	/// The address can be either base58 format (starting with T) or hex format.
	pub async fn get_account(&mut self, address: &str) -> Result<protocol::Account> {
		let mut account = Account::default();
		account.address = decode_tron_address(address)?;

		let request = tonic::Request::new(account);
		let response = self.client.get_account(request).await?;
		Ok(response.into_inner())
	}

	/// Get account resource information
	///
	/// The address can be either base58 format (starting with T) or hex format.
	pub async fn get_account_resource(
		&mut self,
		address: &str,
	) -> Result<protocol::AccountResourceMessage> {
		let mut account = Account::default();
		account.address = decode_tron_address(address)?;

		let request = tonic::Request::new(account);
		let response = self.client.get_account_resource(request).await?;
		Ok(response.into_inner())
	}

	/// Broadcast a transaction to the network
	pub async fn broadcast_transaction(
		&mut self,
		transaction: protocol::Transaction,
	) -> Result<protocol::Return> {
		let request = tonic::Request::new(transaction);
		let response = self.client.broadcast_transaction(request).await?;
		Ok(response.into_inner())
	}

	/// Get the list of super representatives (witnesses)
	pub async fn list_witnesses(&mut self) -> Result<protocol::WitnessList> {
		let request = tonic::Request::new(EmptyMessage::default());
		let response = self.client.list_witnesses(request).await?;
		Ok(response.into_inner())
	}

	pub async fn get_blocks(
		&mut self,
		start_block: i64,
		end_block: i64,
	) -> Result<protocol::BlockListExtention> {
		let mut num_message = BlockLimit::default();
		num_message.start_num = start_block;
		num_message.end_num = end_block;
		let request = tonic::Request::new(num_message);
		let response = self.client.get_block_by_limit_next2(request).await?;
		Ok(response.into_inner())
	}

	pub async fn get_transaction(&mut self, id: &str) -> Result<protocol::Transaction> {
		let mut bytes_message = BytesMessage::default();
		bytes_message.value = hex::decode(id)?;
		let request = tonic::Request::new(bytes_message);
		let response = self.client.get_transaction_by_id(request).await?;
		let transaction = response.into_inner();
		if transaction.raw_data.is_none() {
			return Err(anyhow!("Transaction not found for id {}", id));
		}
		Ok(transaction)
	}

	pub async fn get_grandpa_last_finalized_hash(&mut self) -> Result<H256> {
		// Create a TriggerSmartContract call to read the last finalized hash
		let mut trigger = TriggerSmartContract::default();
		trigger.contract_address = self.verifier_contract.clone();

		// Function selector for "lastFinalizedHash()" = keccak256("lastFinalizedHash()")
		let selector = sp_core::hashing::keccak_256(b"lastFinalizedHash()");
		trigger.data = selector[0..4].to_vec();

		// Make the call
		let request = tonic::Request::new(trigger);
		let response = self.client.trigger_constant_contract(request).await?;
		let result = response.into_inner();

		// Extract the result - for bytes32 it should be a 32-byte value
		if result.constant_result.is_empty() {
			return Err(anyhow::anyhow!("Empty response from contract"));
		}

		let response_data = &result.constant_result[0];
		if response_data.len() != 32 {
			return Err(anyhow::anyhow!(
				"Invalid response length from contract: expected 32 bytes, got {}",
				response_data.len()
			));
		}

		// The response is already the 32-byte hash since it's a bytes32 return type
		Ok(H256::from_slice(response_data))
	}

	pub async fn get_last_processed_nonce(&mut self) -> Result<u64> {
		// Create a TriggerSmartContract call to read the lastInwardNonce
		let mut trigger = TriggerSmartContract::default();
		trigger.contract_address = self.verifier_contract.clone();

		// Function selector for "lastInwardNonce()" = keccak256("lastInwardNonce()")
		let selector = sp_core::hashing::keccak_256(b"lastInwardNonce()");
		trigger.data = selector[0..4].to_vec();

		// Make the call
		let request = tonic::Request::new(trigger);
		let response = self.client.trigger_constant_contract(request).await?;
		let result = response.into_inner();

		// Extract the result - for uint64 it should be a 32-byte value (padded)
		if result.constant_result.is_empty() {
			return Err(anyhow::anyhow!("Empty response from contract"));
		}

		let response_data = &result.constant_result[0];
		if response_data.len() != 32 {
			return Err(anyhow::anyhow!(
				"Invalid response length from contract: expected 32 bytes, got {}",
				response_data.len()
			));
		}

		// For uint64, we take the last 8 bytes and convert from big-endian
		let mut bytes = [0u8; 8];
		bytes.copy_from_slice(&response_data[24..32]); // Take last 8 bytes
		Ok(u64::from_be_bytes(bytes))
	}

	/// Sign a transaction using the owner's keypair
	fn sign_transaction(&self, mut tx: protocol::Transaction) -> Result<protocol::Transaction> {
		// 1. Prost-encode raw_data
		let raw_data = tx
			.raw_data
			.as_ref()
			.ok_or_else(|| anyhow!("Transaction has no raw_data"))?;
		let raw_bytes = raw_data.encode_to_vec();

		// 2. Keccak-256 hash
		let msg_hash = sha2_256(&raw_bytes);

		// 3. Sign with sp_core ECDSA
		let sig: ecdsa::Signature = self.owner_key.sign_prehashed(&msg_hash);

		// 4. Convert to Vec<u8> and adjust v
		let mut sig_bytes = sig.0.to_vec(); // .0 is [u8;65]
		if sig_bytes[64] <= 1 {
			sig_bytes[64] = sig_bytes[64].saturating_add(27); // 0→27 or 1→28
		}

		// 5. Attach to the transaction
		tx.signature = vec![sig_bytes];

		Ok(tx)
	}

	pub async fn send_inward_transfer(&mut self, journal: Vec<u8>, seal: Vec<u8>) -> Result<()> {
		// Create a TriggerSmartContract call to bridgeWithVerification
		let mut trigger = TriggerSmartContract::default();
		trigger.contract_address = self.verifier_contract.clone();
		trigger.owner_address = self.owner_address.clone(); // Set the owner address that will sign the transaction

		// Function selector for "bridgeWithVerification(bytes,bytes)" = keccak256("bridgeWithVerification(bytes,bytes)")
		let selector = keccak_256(b"bridgeWithVerification(bytes,bytes)");

		// Construct the call data:
		// selector (4 bytes) +
		// offset to seal data (32 bytes) +
		// offset to journal data (32 bytes) +
		// seal length (32 bytes) + seal data (padded to 32 bytes) +
		// journal length (32 bytes) + journal data (padded to 32 bytes)

		let mut data = Vec::with_capacity(4 + 32 * 2 + 32 + seal.len() + 32 + journal.len());

		// Add selector
		data.extend_from_slice(&selector[0..4]);

		// Add offset to first bytes parameter (seal)
		// First dynamic parameter starts at 64 (2 * 32) as we have two offset parameters
		data.extend_from_slice(&(64u32).to_be_bytes());
		data.extend_from_slice(&[0u8; 28]); // Pad to 32 bytes

		// Add offset to second bytes parameter (journal)
		// Second parameter starts after the first parameter's data
		let second_offset = 64 + 32 + ((seal.len() + 31) / 32 * 32);
		data.extend_from_slice(&(second_offset as u32).to_be_bytes());
		data.extend_from_slice(&[0u8; 28]); // Pad to 32 bytes

		// Add seal length and data
		data.extend_from_slice(&(seal.len() as u32).to_be_bytes());
		data.extend_from_slice(&[0u8; 28]); // Pad to 32 bytes
		data.extend_from_slice(&seal);
		if seal.len() % 32 != 0 {
			data.extend_from_slice(&vec![0u8; 32 - (seal.len() % 32)]);
		}

		// Add journal length and data
		data.extend_from_slice(&(journal.len() as u32).to_be_bytes());
		data.extend_from_slice(&[0u8; 28]); // Pad to 32 bytes
		data.extend_from_slice(&journal);
		if journal.len() % 32 != 0 {
			data.extend_from_slice(&vec![0u8; 32 - (journal.len() % 32)]);
		}

		trigger.data = data;

		// Make the call to get the transaction
		let request = tonic::Request::new(trigger);
		let response = self.client.trigger_contract(request).await?;
		let transaction_ext = response.into_inner();

		// Get the transaction and check result
		let result = transaction_ext.result.unwrap_or_default();
		if !result.result {
			return Err(anyhow!(
				"Transaction creation failed: {:?}",
				String::from_utf8_lossy(&result.message)
			));
		}

		// Get the transaction and sign it
		let mut tx = transaction_ext
			.transaction
			.ok_or_else(|| anyhow!("No transaction returned"))?;
		
		// Set fee limit here (e.g. 1_000_000 SUN = 1 TRX)
		if let Some(raw) = tx.raw_data.as_mut() {
			raw.fee_limit = 1_000_000 * 2 ; // Max 2 TRX limit
		}	
		let signed_tx = self.sign_transaction(tx)?;

		// Broadcast the signed transaction
		let request = tonic::Request::new(signed_tx);
		let broadcast_response = self.client.broadcast_transaction(request).await?;
		let broadcast_result = broadcast_response.into_inner();

		if broadcast_result.result {
			println!("Transaction sent successfully");
			Ok(())
		} else {
			Err(anyhow!(
				"Transaction broadcast failed: {:?}",
				String::from_utf8_lossy(&broadcast_result.message)
			))
		}
	}
}
