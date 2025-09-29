#![cfg_attr(not(feature = "std"), no_std)]

use scale_codec::{Decode, Encode};
use scale_info::TypeInfo;
use serde::{Deserialize, Serialize};
use sha3::{Digest, Sha3_256};
use sp_core::H256;
use sp_core::{storage::StateVersion, Hasher, RuntimeDebug};
use sp_runtime::traits::Hash;
use sp_runtime::Vec;
use sp_runtime_interface::runtime_interface;

#[cfg(feature = "std")]
use sp_trie::{LayoutV0, LayoutV1, TrieConfiguration};

/// Sha3 256 bit Hash implementation.
#[derive(PartialEq, Eq, Clone, RuntimeDebug, TypeInfo, Serialize, Deserialize, Decode, Encode)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Sha3Hashing;

impl Hasher for Sha3Hashing {
	type Out = sp_core::H256;
	type StdHasher = hash256_std_hasher::Hash256StdHasher;
	const LENGTH: usize = 32;

	fn hash(s: &[u8]) -> Self::Out {
		let mut hasher = Sha3_256::new();
		hasher.update(s);
		sp_core::H256(hasher.finalize().into())
	}
}

impl Hash for Sha3Hashing {
	type Output = sp_core::H256;

	fn ordered_trie_root(input: Vec<Vec<u8>>, version: StateVersion) -> Self::Output {
		quantum_hashing::sha3_256_ordered_root(input, version)
	}

	fn trie_root(input: Vec<(Vec<u8>, Vec<u8>)>, version: StateVersion) -> Self::Output {
		quantum_hashing::sha3_256_root(input, version)
	}
}

#[runtime_interface]
pub trait QuantumHashing {
	/// A trie root formed from the iterated items.
	fn sha3_256_root(input: Vec<(Vec<u8>, Vec<u8>)>, version: StateVersion) -> H256 {
		match version {
			StateVersion::V0 => LayoutV0::<Sha3Hashing>::trie_root(input),
			StateVersion::V1 => LayoutV1::<Sha3Hashing>::trie_root(input),
		}
	}

	/// A trie root formed from the enumerated items.
	fn sha3_256_ordered_root(input: Vec<Vec<u8>>, version: StateVersion) -> H256 {
		match version {
			StateVersion::V0 => LayoutV0::<Sha3Hashing>::ordered_trie_root(input),
			StateVersion::V1 => LayoutV1::<Sha3Hashing>::ordered_trie_root(input),
		}
	}
}
