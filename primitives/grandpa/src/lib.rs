#![cfg_attr(not(feature = "std"), no_std)]
use bridge_common::Network;
use ethers_core::abi::{ethabi, AbiDecode, AbiEncode, AbiError, ParamType, Token};
pub use grandpa_verifier_primitives::{ConsensusState, FinalityProof};
use primitive_types::{H160, H256, U256};
use scale_codec::{Decode, Encode};
use sp_core::storage::StorageKey;

#[derive(Clone, Encode, Decode)]
pub struct StorageProofs {
	pub storage_proof: Vec<Vec<u8>>,
	// Outward transfer nonces must be in sorted and consecutive
	// order from last processed nonce on BSC
	pub nonces: Vec<u64>,
}

#[derive(Clone, Encode, Decode)]
pub struct OutwardTransferProofsWithFinalityProofs<H: scale_codec::Codec> {
	pub finality_proof: FinalityProof<H>,
	// finalized block hash at with storage proof was computed
	pub at: H256,
	pub storage_proof: StorageProofs,
}

#[derive(Clone, Encode, Decode)]
pub struct GrandpaProverInput<H: scale_codec::Codec> {
	pub initial_state: ConsensusState,
	pub batch: OutwardTransferProofsWithFinalityProofs<H>,
	pub network: Network,
}

#[derive(Clone, PartialEq, Debug)]
pub struct GrandpaProverOutput {
	pub last_finalized_hash: H256,
	// (beneficiary, token_address, amount, nonce)
	pub verified_transfers: Vec<(H160, H160, U256, U256)>,
	pub latest_finalized_hash: H256,
}

impl AbiEncode for GrandpaProverOutput {
	fn encode(self) -> Vec<u8> {
		let tokens = vec![
			Token::Bytes(self.last_finalized_hash.as_bytes().to_vec()),
			Token::Array(
				self.verified_transfers
					.iter()
					.map(|x| {
						Token::Tuple(vec![
							Token::Address(x.0 .0.into()),
							Token::Address(x.1 .0.into()),
							Token::Uint(x.2.as_u128().into()),
							Token::Uint(x.3.as_u128().into()),
						])
					})
					.collect(),
			),
			Token::Bytes(self.latest_finalized_hash.as_bytes().to_vec()),
		];
		ethers_core::abi::encode(&tokens)
	}
}

impl AbiDecode for GrandpaProverOutput {
	fn decode(bytes: impl AsRef<[u8]>) -> Result<Self, AbiError> {
		// We expect exactly 3 top-level tokens, in the exact order used in `encode`.
		let tokens = ethers_core::abi::decode(
			&[
				// 1) last_finalized_hash -> Bytes
				ParamType::Bytes,
				// 2) verified_transfers -> Array of (Address,Address, Uint,, Uint)
				ParamType::Array(Box::new(ParamType::Tuple(vec![
					ParamType::Address,
					ParamType::Address,
					ParamType::Uint(256),
					ParamType::Uint(256),
				]))),
				// 3) latest_finalized_hash -> Bytes
				ParamType::Bytes,
			],
			bytes.as_ref(),
		)?;

		if tokens.len() != 3 {
			return Err(AbiError::DecodingError(ethabi::Error::Other(
				"Invalid Token count after decoding".into(),
			)));
		}

		// 1) Extract last_finalized_hash
		let last_finalized_hash_token = tokens[0].clone();
		let last_finalized_hash = match last_finalized_hash_token {
			Token::Bytes(hash_bytes) => H256::from_slice(&hash_bytes),
			_ => {
				return Err(AbiError::DecodingError(ethabi::Error::Other(
					"Invalid Last Finalized Hash".into(),
				)))
			}
		};

		// 2) Extract verified_transfers
		let verified_transfers_token = tokens[1].clone();
		let verified_transfers_array = match verified_transfers_token {
			Token::Array(inner) => inner,
			_ => {
				return Err(AbiError::DecodingError(ethabi::Error::Other(
					"Invalid Verified transfers array".into(),
				)))
			}
		};

		let mut verified_transfers: Vec<(H160, H160, U256, U256)> =
			Vec::with_capacity(verified_transfers_array.len());
		for transfer_token in verified_transfers_array {
			match transfer_token {
				Token::Tuple(vals) if vals.len() == 4 => {
					// beneficiary
					let beneficiary = match &vals[0] {
						Token::Address(a) => *a,
						_ => {
							return Err(AbiError::DecodingError(ethabi::Error::Other(
								"Invalid Beneficiary Address".into(),
							)))
						}
					};
					// token_address
					let token_address = match &vals[1] {
						Token::Address(a) => *a,
						_ => {
							return Err(AbiError::DecodingError(ethabi::Error::Other(
								"Invalid Token Address".into(),
							)))
						}
					};
					// amount
					let amount = match &vals[2] {
						Token::Uint(u) => *u,
						_ => {
							return Err(AbiError::DecodingError(ethabi::Error::Other(
								"Invalid Amount".into(),
							)))
						}
					};

					// nonce
					let nonce = match &vals[3] {
						Token::Uint(u) => *u,
						_ => {
							return Err(AbiError::DecodingError(ethabi::Error::Other(
								"Invalid Nonce".into(),
							)))
						}
					};

					verified_transfers.push((
						beneficiary.0.into(),
						token_address.0.into(),
						amount.as_u128().into(),
						nonce.as_u128().into(),
					));
				}
				_ => {
					return Err(AbiError::DecodingError(ethabi::Error::Other(
						"Invalid transfer array item".into(),
					)))
				}
			}
		}

		// 3) Extract latest_finalized_hash
		let latest_finalized_hash_token = tokens[2].clone();
		let latest_finalized_hash = match latest_finalized_hash_token {
			Token::Bytes(hash_bytes) => H256::from_slice(&hash_bytes),
			_ => {
				return Err(AbiError::DecodingError(ethabi::Error::Other(
					"Invalid Latest Finalized Hash".into(),
				)))
			}
		};

		Ok(Self {
			last_finalized_hash,
			verified_transfers,
			latest_finalized_hash,
		})
	}
}

pub fn bridge_pallet_outward_transfers_storage_key(
	nonce: u64,
	network: bridge_common::Network,
) -> StorageKey {
	let mut storage_key = frame_support::storage::storage_prefix(
		b"Bridge",
		match network {
			bridge_common::Network::BSC => b"BscOutwardTransfers",
			bridge_common::Network::Ethereum => b"EthereumOutwardTransfers",
			Network::TRON => b"TronOutwardTransfers",
		},
	)
	.to_vec();
	let encoded_para_id = Encode::encode(&nonce);
	storage_key.extend_from_slice(sp_io::hashing::blake2_128(&encoded_para_id).as_slice());
	storage_key.extend_from_slice(&encoded_para_id);
	StorageKey(storage_key)
}

#[cfg(test)]
mod tests {
	use crate::GrandpaProverOutput;
	use ethers_core::abi::{AbiDecode, AbiEncode};
	use ethers_core::utils::hex;
	use primitive_types::{H160, H256, U256};

	#[test]
	pub fn test_encoding_decoding() {
		let output = GrandpaProverOutput {
			last_finalized_hash: H256::random(),
			verified_transfers: vec![
				(
					H160::random(),
					H160::random(),
					U256::from(1234567890u128),
					U256::from(1234567890u128),
				),
				(
					H160::random(),
					H160::random(),
					U256::from(1234u128),
					U256::from(12345u128),
				),
			],
			latest_finalized_hash: H256::random(),
		};
		println!("OUTPUT: {:?}", output);
		let encoded = output.clone().encode();
		println!("Encoded: {}", hex::encode(&encoded));
		let decoded_output = GrandpaProverOutput::decode(&encoded).unwrap();
		println!("Decoded OUTPUT: {:?}", decoded_output);
		assert_eq!(output, decoded_output, "It should be same")
	}

	#[test]
	pub fn test_journal_fixture_decode() {
		let data = hex::decode("000000000000000000000000000000000000000000000000000000000000006000000000000000000000000000000000000000000000000000000000000000a000000000000000000000000000000000000000000000000000000000000000c000000000000000000000000000000000000000000000000000000000000000208d59f071c3babf08a35c2d852010cb7f82c5db8670cea5931cdb99c7cbb4028a000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000208d59f071c3babf08a35c2d852010cb7f82c5db8670cea5931cdb99c7cbb4028a").unwrap();
		let output = GrandpaProverOutput::decode(&data).unwrap();
		println!("OUTPUT: {:?}", output);
	}
}
