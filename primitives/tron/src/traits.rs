use crate::protocol::{Block, BlockExtention, Transaction};
use crate::SR;
use byteorder::{BigEndian, ByteOrder};
use prost::Message;
use sp_io::crypto;
use sp_std::vec;
use sp_std::vec::Vec;
pub trait BlockVerification {
	/// Get the computed block hash following TRON protocol:
	/// - First 8 bytes: Block number in big-endian
	/// - Last 24 bytes: Last 24 bytes of the header hash
	fn compute_block_hash(&self) -> Option<[u8; 32]>;

	/// Get the raw hash of the block header (full 32 bytes)
	fn compute_raw_hash(&self) -> Option<[u8; 32]>;

	/// Verify the entire block including hash and witness signature
	/// The super_representatives parameter contains the ordered list of active SRs
	fn verify_block(
		&self,
		super_representatives: &dyn Fn(SR) -> bool,
		wp_list: &dyn Fn(SR) -> bool,
	) -> bool;
}

impl BlockVerification for Block {
	fn compute_block_hash(&self) -> Option<[u8; 32]> {
		if let Some(header) = &self.block_header {
			if let Some(raw_data) = &header.raw_data {
				let mut block_id = [0u8; 32];

				// First 8 bytes: Block number in big-endian
				BigEndian::write_i64(&mut block_id[0..8], raw_data.number);

				// Get the raw hash
				let raw_hash = if raw_data.number == 0 {
					// For genesis block
					sp_core::hashing::sha2_256(b"genesis_block")
				} else {
					// For regular blocks
					let encoded = raw_data.encode_to_vec();
					sp_core::hashing::sha2_256(&encoded)
				};

				// Last 24 bytes: Copy from position 8 of raw hash
				block_id[8..].copy_from_slice(&raw_hash[8..]);

				return Some(block_id);
			}
		}
		None
	}

	fn compute_raw_hash(&self) -> Option<[u8; 32]> {
		if let Some(header) = &self.block_header {
			if let Some(raw_data) = &header.raw_data {
				if raw_data.number == 0 {
					// For genesis block
					return Some(sp_core::hashing::sha2_256(b"genesis_block"));
				}

				// For regular blocks
				let encoded = raw_data.encode_to_vec();
				return Some(sp_core::hashing::sha2_256(&encoded));
			}
		}
		None
	}

	fn verify_block(
		&self,
		super_representatives: &dyn Fn(SR) -> bool,
		wp_list: &dyn Fn(SR) -> bool,
	) -> bool {
		// let t0 = env::cycle_count();
		// First verify we have all required data
		let header = match self.block_header.as_ref() {
			None => {
				// println!("Block verification failed: No block header");
				return false;
			}
			Some(h) => h,
		};

		let raw_data = match header.raw_data.as_ref() {
			None => {
				// println!("Block verification failed: No raw data in header");
				return false;
			}
			Some(r) => r,
		};

		// Skip verification for genesis block
		if raw_data.number == 0 {
			// println!("Genesis block - skipping verification");
			return true;
		}

		// let t1 = env::cycle_count();
		// ---------------- Merkle-root verification ----------------
		// Compute Merkle root of all transactions in the block and compare with header.
		let computed_root = compute_merkle_root(&self.transactions);

		if raw_data.tx_trie_root.as_slice() != &computed_root[..] {
			// println!(
			//     "Block verification failed: Tx trie root mismatch. expected {}, computed {}",
			//     hex::encode(&raw_data.tx_trie_root),
			//     hex::encode(&computed_root)
			// );
			return false;
		}
		// let t2 = env::cycle_count();
		// ------------------------Witness Signature verification--------------------
		// Prepare the signature for recovery (expected RSV format with v in \{0,1\}).
		let sig_slice = header.witness_signature.as_slice();
		if sig_slice.len() != 65 {
			// println!("Block verification failed: Invalid ECDSA signature length");
			return false;
		}

		let mut sig = [0u8; 65];
		sig.copy_from_slice(sig_slice);
		// Normalize `v` to 0/1 as required by the recovery primitive.
		if sig[64] >= 27 {
			sig[64] = sig[64].saturating_sub(27);
		}

		// Get the raw data hash that was signed
		let raw_hash = self.compute_raw_hash().unwrap();

		// Recover the uncompressed 64-byte public key (X || Y) using Substrate's host function.
		let uncompressed_pub = match crypto::secp256k1_ecdsa_recover(&sig, &raw_hash) {
			Ok(pk) => pk,
			Err(_) => {
				// println!("Block verification failed: Could not recover public key");
				return false;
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
		let computed_witness_address: SR = computed_witness_address
			.try_into()
			.expect("Expected address to be 21 bytes");
		let raw_witness_address: SR = raw_data
			.witness_address
			.clone()
			.try_into()
			.expect("Expected address to be 21 bytes");

		// Accept either the owner address recorded in the header or the account's
		// dedicated witness-permission key as the valid signer.
		if computed_witness_address != raw_witness_address {
			// If the computed address differs from the header, verify that it is in the
			// provided list of authorised signing keys (owner).
			return wp_list(raw_witness_address);
		}

		// Ensure the claimed witness owner address itself is an active SR (authorised block producer)
		if !super_representatives(raw_witness_address) {
			// println!("Block verification failed: Witness owner not authorised");
			// println!(
			//     "Witness owner: {:?}",
			//     hex::encode(raw_witness_address)
			// );
			return false;
		}
		// let t4 = env::cycle_count();
		// let total = t4 as f64;
		// println!("block verification (setup): {} cycles", ((t1-t0)*100) as f64/ total);
		// println!("block verification (merkle root): {} cycles", ((t2-t1)*100) as f64/ total);
		// println!("block verification (witness signature): {} cycles", ((t3-t2)*100) as f64/ total);
		// println!("block verification (public key checks): {} cycles", ((t4-t3)*100) as f64/ total);
		true
	}
}

// https://github.com/tronprotocol/java-tron/issues/6289 - TODO
// Helper: Compute Merkle root of all transaction hashes in a block following TRON's algorithm.
// Each transaction hash is SHA2-256 of the protobuf encoded `raw_data`.
// The Merkle tree is built by concatenating sibling hashes (left || right) and hashing the
// 64-byte blob with SHA2-256, promote hash without re-hashing.
fn compute_merkle_root(transactions: &[Transaction]) -> [u8; 32] {
	// Gather leaf hashes (transaction IDs).
	let mut leaves: Vec<[u8; 32]> = transactions
		.iter()
		.map(|tx| sp_core::hashing::sha2_256(&tx.encode_to_vec()))
		.collect();

	// Empty block ⇒ all-zero root.
	if leaves.is_empty() {
		return [0u8; 32];
	}

	// Build the tree level by level.
	while leaves.len() > 1 {
		let mut next_level: Vec<[u8; 32]> = Vec::with_capacity((leaves.len() + 1) / 2);

		// Step through the current level two items at a time.
		let mut i = 0;
		while i < leaves.len() {
			if i + 1 < leaves.len() {
				// Normal pair: concat and single SHA-256.
				let mut concat = [0u8; 64];
				concat[..32].copy_from_slice(&leaves[i]);
				concat[32..].copy_from_slice(&leaves[i + 1]);
				next_level.push(sp_core::hashing::sha2_256(&concat));
			} else {
				// Odd node: promote hash without re-hashing.
				next_level.push(leaves[i]);
			}
			i += 2;
		}

		leaves = next_level;
	}

	leaves[0]
}

impl TryFrom<BlockExtention> for Block {
	type Error = ();

	fn try_from(value: BlockExtention) -> Result<Self, Self::Error> {
		Ok(Self {
			transactions: value
				.transactions
				.iter()
				.map(|tx| tx.clone().transaction.ok_or(()))
				.collect::<Result<Vec<_>, _>>()?,
			block_header: value.block_header,
		})
	}
}
