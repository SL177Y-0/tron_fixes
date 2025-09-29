use crate::types::NameHash;
use sp_core::H256;

/// Name hashing utilities (EIP-137 implementation)
pub fn namehash(name: &[u8]) -> NameHash {
	// Start from root node
	let mut node = H256::zero();
	if name.is_empty() {
		return node;
	}

	// iterate labels right-to-left
	let mut i = name.len();
	while i > 0 {
		let mut j = i;
		while j > 0 && name[j - 1] != b'.' {
			j -= 1;
		}
		let label_hash = sp_io::hashing::keccak_256(&name[j..i]);
		let mut combined = [0u8; 64];
		combined[..32].copy_from_slice(&node.0);
		combined[32..].copy_from_slice(&label_hash);
		node = H256(sp_io::hashing::keccak_256(&combined));

		if j == 0 {
			break;
		}
		i = j - 1; // skip dot
	}
	node
}
