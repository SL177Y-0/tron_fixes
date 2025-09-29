#![cfg_attr(not(feature = "std"), no_std)]

pub mod assets;

extern crate alloc;
extern crate core;

use crate::assets::{AssetId, AssetType};
use alloc::vec::Vec;
#[cfg(feature = "std")]
use clap::ValueEnum;
use ethereum_triedb::EIP1186Layout;
use primitive_types::{H160, H256, U256};
use rlp::{Decodable, Rlp, RlpDecodable};
use scale_codec::{Decode, DecodeWithMemTracking, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
use serde::{Deserialize, Serialize};
use sp_core::{ConstU32, RuntimeDebug};
use sp_runtime::BoundedVec;
use trie_db::{Trie, TrieDBBuilder};

#[cfg_attr(feature = "std", derive(ValueEnum))]
#[derive(
	Copy, Clone, Encode, Decode, MaxEncodedLen, TypeInfo, PartialEq, Debug, DecodeWithMemTracking,
)]
pub enum Network {
	BSC,
	Ethereum,
	TRON,
}

/// The ethereum account stored in the global state trie.
#[derive(RlpDecodable, Debug)]
#[allow(dead_code)]
pub struct Account {
	nonce: u64,
	balance: U256,
	pub storage_hash: H256,
	code_hash: H256,
}

pub fn calculate_outward_transfer_storage_key(nonce: u64) -> U256 {
	// In Ethereum & BSC, for mapping(K => V), the slot for a key K is:
	// keccak256(abi.encode(K, slot))
	// Where 'slot' is the position of the mapping in storage

	// outwardTransfers mapping is at slot 12 in the contract
	// (this can be verified in Remix or by counting state variables)
	// https://testnet.bscscan.com/address/0x5f65f513657Db3B7313FFd446028F3Bed2610728
	// TODO: Update this for the final contract before prod
	let mapping_slot = H256::from_low_u64_be(12);

	// Convert nonce to H256 for key preparation
	let key = H256::from_low_u64_be(nonce);

	// Concatenate key and mapping_slot
	let mut input = [0u8; 64];
	input[0..32].copy_from_slice(key.as_bytes());
	input[32..64].copy_from_slice(mapping_slot.as_bytes());

	// Compute keccak256 hash of the concatenated values
	let hs = sp_core::keccak_256(&input);
	U256::from_big_endian(&hs)
}
#[derive(Clone, Debug)]
pub struct VerifiedTransfer {
	// ABI Encoded form of OutwardRemittance
	//     struct OutwardRemittance {
	//         address beneficiary;
	//         address: token_address,
	//         uint256 amount;
	//         uint64 nonce;
	//     }
	pub encoded_beneficiary: [u8; 20],
	pub encoded_amount: Vec<u8>,
	pub nonce: u64,
	pub token_address: [u8; 20],
}

impl TryFrom<VerifiedTransfer> for InwardRemittance {
	type Error = ();

	fn try_from(value: VerifiedTransfer) -> Result<Self, Self::Error> {
		// Convert alloy Uint to sp_core::U256 manually by converting to bytes first
		let beneficiary = H160::from_slice(&value.encoded_beneficiary);
		let token_address = H160::from_slice(&value.token_address);
		let amount = U256::from_big_endian(
			Rlp::new(value.encoded_amount.as_slice())
				.data()
				.map_err(|_| ())?,
		);
		// Check to prevent panic below during conversion
		if amount > U256::from(u128::MAX) {
			return Err(());
		}

		Ok(InwardRemittance {
			beneficiary,
			amount: amount.as_u128(),
			nonce: value.nonce,
			token_address,
		})
	}
}

pub type Nonce = u64;

#[derive(Clone, Encode, Decode, MaxEncodedLen, TypeInfo, DecodeWithMemTracking)]
pub struct OutwardRemittance<AccountId, Balance> {
	beneficiary: AccountId,
	amount: Balance,
	nonce: Nonce,
	token_address: H160,
}

impl<AccountId, Balance> OutwardRemittance<AccountId, Balance> {
	pub fn new(beneficiary: AccountId, amount: Balance, nonce: Nonce, asset_id: AssetId) -> Self {
		let token_address = match asset_id {
			AssetId::Native => H160::zero(),
			AssetId::Foreign(AssetType {
				network: _,
				identifier,
			}) => identifier,
		};
		Self {
			beneficiary,
			amount,
			nonce,
			token_address,
		}
	}
}

impl OutwardRemittance<H160, u128> {
	pub fn to_tuple(&self) -> (H160, H160, U256, U256) {
		(
			self.beneficiary,
			self.token_address,
			U256::from(self.amount),
			U256::from(self.nonce),
		)
	}
}

/// Inward remittance struct
#[derive(
	Clone,
	Encode,
	Decode,
	MaxEncodedLen,
	TypeInfo,
	Debug,
	Deserialize,
	Serialize,
	DecodeWithMemTracking,
)]
pub struct InwardRemittance {
	pub beneficiary: H160,
	// if token address is zero, then the asset being transfered is considered to be native.
	pub token_address: H160,
	pub amount: u128,
	pub nonce: u64,
}

#[derive(
	Clone, Encode, Decode, PartialEq, Eq, RuntimeDebug, scale_info::TypeInfo, DecodeWithMemTracking,
)]
pub struct PendingTransactions {
	// Header/Block hash as at which proof is computed
	pub at_hash: H256,
	pub nonces: Vec<u64>,
	pub account_proofs: Option<Vec<Vec<u8>>>,
	pub storage_proofs: Option<Vec<Vec<Vec<u8>>>>,
}

impl PendingTransactions {
	pub fn verify(
		self,
		finalized_state_root: H256,
		contract_address: H160,
	) -> anyhow::Result<Vec<VerifiedTransfer>> {
		verify_and_execute_state_proofs(contract_address, self, finalized_state_root)
	}
}

/// Verifies the merkle partricia proof of the EVM storage using the given state root
pub fn verify_and_execute_state_proofs(
	bridge_contract: H160,
	txns: PendingTransactions,
	finalized_state_root: H256,
) -> anyhow::Result<Vec<VerifiedTransfer>> {
	let (contract_storge_root, nonces, storage_proofs) =
		verify_contract_account_state(bridge_contract, txns, finalized_state_root)?;
	let verified_data: Vec<VerifiedTransfer> =
		verify_contract_storage_proofs(contract_storge_root, nonces, storage_proofs)?;
	Ok(verified_data)
}

#[allow(clippy::type_complexity)]
pub fn verify_contract_account_state(
	contract_address: H160,
	txns: PendingTransactions,
	state_root: H256,
) -> anyhow::Result<(H256, Vec<u64>, Vec<Vec<Vec<u8>>>)> {
	let proofs = txns
		.account_proofs
		.ok_or(anyhow::anyhow!("No proofs found for block"))?;
	let db = ethereum_triedb::StorageProof::new(proofs)
		.into_memory_db::<sp_runtime::traits::Keccak256>();
	let trie = TrieDBBuilder::<EIP1186Layout<sp_runtime::traits::Keccak256>>::new(&db, &state_root)
		.build();
	let encoded_account_state = trie
		.get(&sp_core::hashing::keccak_256(contract_address.as_bytes()))
		.map_err(|err| anyhow::Error::msg(alloc::format!("{err:?}")))?
		.ok_or(anyhow::anyhow!("Account not found in proof trie DB"))?;
	// the raw account data stored in the state proof:
	let account = Account::decode(&Rlp::new(&encoded_account_state))
		.map_err(|err| anyhow::Error::msg(alloc::format!("{:?}", err)))?;
	Ok((
		account.storage_hash,
		txns.nonces.clone(),
		txns.storage_proofs.ok_or(anyhow::anyhow!(
			"Expected storage proofs if account proofs are given"
		))?,
	))
}

pub fn verify_contract_storage_proofs(
	storage_root: H256,
	nonces: Vec<u64>,
	storage_proofs: Vec<Vec<Vec<u8>>>,
) -> anyhow::Result<Vec<VerifiedTransfer>> {
	let mut verified_data = Vec::with_capacity(nonces.len());

	let converted_storage_proofs = storage_proofs
		.into_iter()
		.map(ethereum_triedb::StorageProof::new);

	let db = ethereum_triedb::StorageProof::merge(converted_storage_proofs)
		.into_memory_db::<sp_runtime::traits::Keccak256>();
	let trie =
		TrieDBBuilder::<EIP1186Layout<sp_runtime::traits::Keccak256>>::new(&db, &storage_root)
			.build();

	for nonce in nonces {
		let storage_keys = compute_storage_keys(nonce);

		let encoded_beneficiary =
			match trie.get(&sp_core::hashing::keccak_256(storage_keys[0].as_bytes())) {
				Ok(Some(value)) => value,
				Ok(None) => return Err(anyhow::anyhow!("Beneficiary not found")),
				Err(e) => return Err(anyhow::anyhow!("Trie error: {:?}", e)),
			};

		let encoded_token_address =
			match trie.get(&sp_core::hashing::keccak_256(storage_keys[1].as_bytes())) {
				Ok(Some(value)) => value,
				Ok(None) => alloc::vec![0;21], // Solidity is returning None even though, the intended value is zero address
				Err(e) => return Err(anyhow::anyhow!("Trie error: {:?}", e)),
			};

		let encoded_amount =
			match trie.get(&sp_core::hashing::keccak_256(storage_keys[2].as_bytes())) {
				Ok(Some(value)) => value,
				Ok(None) => return Err(anyhow::anyhow!("Amount not found")),
				Err(e) => return Err(anyhow::anyhow!("Trie error: {:?}", e)),
			};

		if encoded_amount.len() > 32 {
			return Err(anyhow::anyhow!(
				"Invalid amount storage value: more than 32 bytes"
			));
		}

		verified_data.push(VerifiedTransfer {
			encoded_beneficiary: encoded_beneficiary[1..].try_into()?,
			encoded_amount: encoded_amount.to_vec(),
			nonce,
			token_address: encoded_token_address[1..].try_into()?,
		});
	}

	Ok(verified_data)
}

pub fn convert_u256_to_h256(num: U256) -> H256 {
	// Convert the U256 number to its 32-byte big-endian representation.
	// Create an H256 from the 32-byte array.
	H256::from(num.to_big_endian())
}

/// Computes the storage keys of all required fields for given nonce
///
/// return (beneficiary, amount)
pub fn compute_storage_keys(nonce: u64) -> [H256; 3] {
	// NOTE: The storage keys are computed in verbose: Don't change it.
	let storage_key = calculate_outward_transfer_storage_key(nonce);
	let storage_key_beneficiary = convert_u256_to_h256(storage_key);
	let storage_key_token_address = convert_u256_to_h256(storage_key + U256::one());
	let storage_key_amount = convert_u256_to_h256(storage_key + U256::one() + U256::one());
	[
		storage_key_beneficiary,
		storage_key_token_address,
		storage_key_amount,
	]
}

/// Different managment actions for foreign assets
#[derive(
	Clone, Encode, Decode, MaxEncodedLen, TypeInfo, Debug, PartialEq, Eq, DecodeWithMemTracking,
)]
pub enum ManagementAction {
	/// (name, ticker)
	RegisterForeignToken(BoundedVec<u8, ConstU32<256>>, BoundedVec<u8, ConstU32<256>>), // TODO: Bound it
	FreezeTokenDeposits,
	UnfreezeTokenDeposits,
	FreezeTokenWithdrawals,
	UnfreezeTokenWithdrawals,
	FreezeToken,
	UnfreezeToken,
}

/// Status of foreign token
#[derive(Clone, Encode, Decode, MaxEncodedLen, TypeInfo, Debug, PartialEq, Eq)]
pub enum ForeignTokenStatus {
	Active,
	DepositsDisabled,
	WithdrawalsDisabled,
	Frozen,
}

#[cfg(test)]
mod tests {
	use super::*;
	use ethers::types::Address;
	use evm_client::RPCClient;
	use std::str::FromStr;

	#[tokio::test]
	async fn test_reading_outward_storage_read() {
		let bridge_address =
			Address::from_str("0x297A8AC7bA0af5f500c9292807cfE179daF6425B").unwrap();
		let client = RPCClient::new("wss://ancient-solitary-river.bsc-testnet.quiknode.pro/1a94ac7e6d5a68b8bce3bd91e30439fb2c38f3b5/",bridge_address, None, evm_client::Network::BSC).await.unwrap();
		let nonce = 1;
		let storage_key = compute_storage_keys(nonce);
		let storage_value_beneficiary = client.get_storage_value_at(storage_key[0], None).await;
		let storage_value_token_address = client.get_storage_value_at(storage_key[1], None).await;
		let storage_value_amount = client.get_storage_value_at(storage_key[2], None).await;
		println!("{:?}", storage_value_beneficiary);
		println!("{:?}", storage_value_token_address);
		println!("{:?}", storage_value_amount);
		// assert_eq!(storage_value, storage_key);
	}

	#[test]
	fn test_outward_remittance_encoder() {
		let _remittance = OutwardRemittance::<H160, u128> {
			beneficiary: H160::from_str("0x5B38Da6a701c568545dCfcB03FcB875f56beddC4").unwrap(),
			amount: 2549,
			nonce: 1,
			token_address: H160::from_str("0x0000000000000000000000000000000000000000").unwrap(),
		};

		// TODO: Needs a fixture for it. Will do later.
	}
}
