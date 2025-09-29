#![cfg_attr(not(feature = "std"), no_std)]

//! # Tron Primitives Rust Library
//!
//! A comprehensive Rust library for TRON blockchain primitives, providing core functionality for TRON light client operations, block verification, and address handling.
//!
//! ## Features
//!
//! - **Block Verification**: Complete TRON block verification including Merkle root validation and witness signature verification
//! - **Address Handling**: Base58 encoding/decoding for TRON addresses with checksum validation
//! - **Light Client State**: Efficient state management for TRON light clients with bounded collections
//! - **Protocol Support**: Full TRON protocol support with generated protobuf bindings
//! - **Substrate Integration**: Designed for use in Substrate-based blockchains
//! - **No-std Support**: Can be compiled without standard library for embedded environments
//!
//! ## Quick Start
//!
//! ```rust
//! use tron_primitives::{TronLightClientState, decode_tron_address, encode_tron_address};
//! use tron_primitives::traits::BlockVerification;
//!
//! // Decode a TRON address
//! let address = "TQn9Y2khEsLJW1ChVWFMSMeRDow5KcbLSE";
//! let raw_address = decode_tron_address(address)?;
//!
//! // Encode a raw address back to base58
//! let encoded = encode_tron_address(&raw_address);
//!
//! // Verify a TRON block
//! let block = /* your block data */;
//! let is_valid = block.verify_block(&is_super_representative, &is_witness_permission);
//! ```

// Include the generated protocol code
pub mod protocol {
	include!(concat!(env!("OUT_DIR"), concat!("/", "protocol", ".rs")));
}

pub mod impls;
pub mod traits;

// #[cfg(test)]
// mod tests;
#[cfg(test)]
mod full_flow_test;

#[cfg(feature = "std")]
use anyhow::anyhow;
use prost::Message;
use scale_codec::{Decode, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
use sp_core::{H256};
#[cfg(feature = "std")]
use sp_core::sha2_256;
use sp_runtime::traits::ConstU32;
use sp_runtime::{BoundedBTreeMap, BoundedVec};
use sp_std::vec::Vec;

// Minimal local shim for bridge_common
pub mod bridge_common {
	use sp_core::H160;
	
	/// Represents an inward remittance event from the bridge contract.
	/// This is a minimal local shim for the bridge_common module.
	#[derive(Clone, Debug, PartialEq, Eq)]
	pub struct InwardRemittance {
		/// The beneficiary address that will receive the tokens
		pub beneficiary: H160,
		/// The token contract address being transferred
		pub token_address: H160,
		/// The amount of tokens being transferred
		pub amount: u128,
		/// The nonce to prevent replay attacks
		pub nonce: u64,
	}
}

/// Maximum number of witness permission keys allowed per SR
pub type MaxWitnessPermissionKeys = ConstU32<5>;

/// Maximum number of expected validators (Super Representatives)
pub type MaxExpectedValidators = ConstU32<1000>;

/// Maximum number of expected voters in the system
pub type MaxExpectedVoters = ConstU32<100000>;

/// Maximum number of deposits per batch
pub type MaxDepositsPerBatch = ConstU32<50>;

/// TRON address type - 21 bytes with 0x41 prefix
pub type SR = [u8; 21];
/// Main state structure for TRON light clients.
///
/// This structure maintains the complete state of a TRON light client, including
/// active witnesses, voting information, and block processing state. It uses
/// bounded collections to prevent unbounded growth and ensure deterministic
/// behavior in blockchain environments.
///
/// # Example
///
/// ```rust
/// use tron_primitives::{TronLightClientState, MaxExpectedValidators, MaxExpectedVoters};
///
/// let mut state = TronLightClientState {
///     active_witnesses: BoundedVec::new(),
///     sr_candidates: BoundedVec::new(),
///     votes: BoundedBTreeMap::new(),
///     voter_votes: BoundedBTreeMap::new(),
///     voter_tp: BoundedBTreeMap::new(),
///     last_confirmed_block: (0, [0u8; 32]),
///     witness_permission_keys: BoundedBTreeMap::new(),
///     vote_deltas: BoundedBTreeMap::new(),
///     next_maintenance_time: 0,
///     verifier_contract: [0u8; 21],
/// };
///
/// let state_hash = state.compute_state_hash();
/// ```
#[derive(
	Clone, Encode, Decode, MaxEncodedLen, TypeInfo, PartialEq, Debug,
)]
pub struct TronLightClientState {
	/// Currently active witnesses (Super Representatives) who can produce blocks
	pub active_witnesses: BoundedVec<SR, MaxExpectedValidators>,
	
	/// All SR candidates (may include inactive ones)
	pub sr_candidates: BoundedVec<SR, MaxExpectedValidators>,
	
	/// Total votes received by each witness address
	pub votes: BoundedBTreeMap<SR, i64, MaxExpectedValidators>,
	
	/// Detailed voting information: voter -> (candidate -> votes)
	/// Tracks how each voter distributes their votes among candidates
	pub voter_votes:
		BoundedBTreeMap<SR, BoundedBTreeMap<SR, i64, MaxExpectedValidators>, MaxExpectedVoters>,
	
	/// Tron Power (TP) for each voter in SUN units
	/// TP determines voting weight and is derived from staked TRX
	pub voter_tp: BoundedBTreeMap<SR, i64, MaxExpectedVoters>,
	
	/// Last confirmed block: (block_number, block_hash)
	pub last_confirmed_block: (i64, [u8; 32]),
	
	/// Mapping of SR owner address to their witness permission keys
	/// Allows SRs to delegate block production to other addresses
	pub witness_permission_keys: BoundedBTreeMap<SR, BoundedVec<SR,MaxWitnessPermissionKeys>, MaxExpectedValidators>,
	
	/// Vote deltas accumulated since the last maintenance window
	/// Applied during maintenance periods to update total votes
	pub vote_deltas: BoundedBTreeMap<SR, i64, MaxExpectedValidators>,
	
	/// Unix timestamp (milliseconds) of the next maintenance boundary
	/// TRON has 6-hour maintenance periods where votes are processed
	pub next_maintenance_time: i64,
	
	/// Address of the verifier contract whose deposits we track
	/// Used for cross-chain bridge operations
	pub verifier_contract: SR,
}

impl TronLightClientState {
	/// Computes a cryptographic hash of the current state.
	///
	/// This hash can be used to verify state integrity and detect changes.
	/// The hash is computed by encoding the state and applying SHA2-256.
	///
	/// # Returns
	///
	/// A 256-bit hash representing the current state.
	///
	/// # Example
	///
	/// ```rust
	/// use tron_primitives::TronLightClientState;
	///
	/// let state = TronLightClientState { /* ... */ };
	/// let hash = state.compute_state_hash();
	/// ```
	pub fn compute_state_hash(&self) -> H256 {
		let encoded = self.encode();
		H256::from(sp_core::hashing::sha2_256(&encoded))
	}

	/// Verifies that the current state matches an expected hash.
	///
	/// This is useful for state integrity checks and consensus verification.
	///
	/// # Parameters
	///
	/// * `expected_hash` - The expected hash to compare against
	///
	/// # Returns
	///
	/// `true` if the computed hash matches the expected hash, `false` otherwise.
	///
	/// # Example
	///
	/// ```rust
	/// use tron_primitives::{TronLightClientState, H256};
	///
	/// let state = TronLightClientState { /* ... */ };
	/// let expected_hash = H256::from([0u8; 32]);
	/// let is_valid = state.verify_state(expected_hash);
	/// ```
	pub fn verify_state(&self, expected_hash: H256) -> bool {
		self.compute_state_hash() == expected_hash
	}
}

impl scale_codec::Encode for protocol::Block {
	fn size_hint(&self) -> usize {
		// encoded_len() + length prefix for Vec<u8>
		self.encoded_len() + 4
	}
	fn encode_to<W: scale_codec::Output + ?Sized>(&self, dest: &mut W) {
		let bytes = self.encode_to_vec();
		bytes.encode_to(dest); // <-- this adds the Compact<u32> length prefix
	}
}

impl scale_codec::Decode for protocol::Block {
	fn decode<I: scale_codec::Input>(input: &mut I) -> Result<Self, scale_codec::Error> {
		// First read the length-prefixed byte blob…
		let bytes: Vec<u8> = scale_codec::Decode::decode(input)?;
		prost::Message::decode(&bytes[..])
			.map_err(|_| scale_codec::Error::from("Failed to decode protobuf Block"))
	}
}

#[cfg(feature = "std")]
/// Parses a TRON address from base58 format into its raw 21-byte form.
///
/// The address must be a valid base58 string with checksum, typically starting with 'T'.
/// This function validates the checksum and ensures the address has the correct format.
///
/// # Parameters
///
/// * `address` - The base58-encoded TRON address string (e.g., "TQn9Y2khEsLJW1ChVWFMSMeRDow5KcbLSE")
///
/// # Returns
///
/// * `Ok(Vec<u8>)` - The raw 21-byte address with 0x41 prefix
/// * `Err(anyhow::Error)` - If the address format is invalid, checksum is wrong, or prefix is incorrect
///
/// # Example
///
/// ```rust
/// use tron_primitives::decode_tron_address;
///
/// let address = "TQn9Y2khEsLJW1ChVWFMSMeRDow5KcbLSE";
/// let raw_address = decode_tron_address(address)?;
/// assert_eq!(raw_address.len(), 21);
/// assert_eq!(raw_address[0], 0x41);
/// ```
pub fn decode_tron_address(address: &str) -> anyhow::Result<Vec<u8>> {
	// Decode base58 string
	let decoded = bs58::decode(address)
		.into_vec()
		.map_err(|e| anyhow!("Failed to decode base58 address: {}", e))?;

	// TRON addresses should be 21 bytes + 4 bytes checksum = 25 bytes
	if decoded.len() != 25 {
		return Err(anyhow!(
			"Invalid TRON address length: expected 25 bytes, got {}",
			decoded.len()
		));
	}

	// Split into address and checksum
	let (raw_address, received_checksum) = decoded.split_at(21);

	// Validate the checksum using double SHA-256
	let hash1 = sha2_256(raw_address);
	let hash2 = sha2_256(&hash1);
	let expected_checksum = &hash2[..4];

	if received_checksum != expected_checksum {
		return Err(anyhow!("Invalid checksum for TRON address"));
	}

	// Validate prefix
	if raw_address[0] != 0x41 {
		return Err(anyhow!(
			"Invalid TRON address prefix: expected 0x41, got {:#x}",
			raw_address[0]
		));
	}

	Ok(raw_address.to_vec())
}

#[cfg(feature = "std")]
/// Encodes a raw TRON address (21 bytes with 0x41 prefix) into base58 format with checksum.
///
/// This is the standard format used in TRON ecosystem, starting with 'T'.
/// The function adds a checksum and encodes the result in base58.
///
/// # Parameters
///
/// * `raw_address` - The raw 21-byte address with 0x41 prefix
///
/// # Returns
///
/// A base58-encoded string with checksum (e.g., "TQn9Y2khEsLJW1ChVWFMSMeRDow5KcbLSE")
///
/// # Panics
///
/// This function will panic in debug mode if:
/// * The address is not exactly 21 bytes long
/// * The address doesn't start with 0x41 prefix
///
/// # Example
///
/// ```rust
/// use tron_primitives::encode_tron_address;
///
/// let raw_address = [0x41u8; 21]; // Example address
/// let base58_address = encode_tron_address(&raw_address);
/// assert!(base58_address.starts_with('T'));
/// ```
pub fn encode_tron_address(raw_address: &[u8]) -> String {
	// Validate input length
	debug_assert_eq!(raw_address.len(), 21, "TRON address must be 21 bytes");
	debug_assert_eq!(raw_address[0], 0x41, "TRON address must start with 0x41");

	// Add checksum (first 4 bytes of double SHA-256)
	let mut address_with_checksum = raw_address.to_vec();
	let hash1 = sha2_256(raw_address);
	let hash2 = sha2_256(&hash1);
	let checksum = &hash2[..4];
	address_with_checksum.extend_from_slice(checksum);

	// Encode to base58
	bs58::encode(address_with_checksum).into_string()
}

#[cfg(feature = "std")]
/// Converts a compressed public key to a TRON address.
///
/// This function follows the TRON address generation algorithm:
/// 1. Parse the compressed public key
/// 2. Get the uncompressed public key (65 bytes)
/// 3. Take keccak-256 hash of the uncompressed key (without 0x04 prefix)
/// 4. Take the last 20 bytes of the hash
/// 5. Add the 0x41 prefix for TRON network
///
/// # Parameters
///
/// * `compressed_pubkey` - A 33-byte compressed public key
///
/// # Returns
///
/// A 21-byte TRON address with 0x41 prefix
///
/// # Panics
///
/// This function will panic if the provided public key is invalid.
///
/// # Example
///
/// ```rust
/// use tron_primitives::convert_public_key_to_tron_address;
///
/// let pubkey = [0x02u8; 33]; // Example compressed public key
/// let tron_address = convert_public_key_to_tron_address(&pubkey);
/// assert_eq!(tron_address.len(), 21);
/// assert_eq!(tron_address[0], 0x41);
/// ```
pub fn convert_public_key_to_tron_address(compressed_pubkey: &[u8; 33]) -> SR {
	let public_key = libsecp256k1::PublicKey::parse_compressed(compressed_pubkey)
		.expect("Invalid public key bytes");
	let uncompressed_pub: [u8; 65] = public_key.serialize();
	// In TRON, like Ethereum:
	// 1. Take keccak-256 hash of the uncompressed public key (no 0x04 prefix)
	let keccak_hash = sp_core::hashing::keccak_256(&uncompressed_pub[1..]);

	// 2. Take the last 20 bytes of the hash
	let address_bytes = &keccak_hash[keccak_hash.len() - 20..];

	// 3. Add the '41' prefix (TRON network identifier)
	let mut computed_witness_address = vec![0x41];
	computed_witness_address.extend_from_slice(address_bytes);
	let computed_witness_address: SR = computed_witness_address
		.try_into()
		.expect("Expected address to be 21 bytes");
	computed_witness_address
}
