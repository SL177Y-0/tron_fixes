#![cfg_attr(not(feature = "std"), no_std)]

pub mod primitives;
pub mod verification;

extern crate alloc;

use crate::verification::NextValidators;
use geth_primitives::CodecHeader;
use ismp::messaging::Keccak256;
use primitive_types::H160;
use scale_codec::{Decode, DecodeWithMemTracking, Encode};
use sp_core::RuntimeDebug;
use sp_runtime::Vec;
use sync_committee_primitives::constants::BlsPublicKey;

/// Epoch length for Lorentz Hard fork
pub const EPOCH_LENGTH: u64 = 500;
pub struct Host;
impl Keccak256 for Host {
	fn keccak256(bytes: &[u8]) -> primitive_types::H256
	where
		Self: Sized,
	{
		sp_core::keccak_256(bytes).into()
	}
}

#[derive(Clone, Encode, Decode, RuntimeDebug, scale_info::TypeInfo)]
pub struct CodecHeaderWrapper(pub CodecHeader);

impl Eq for CodecHeaderWrapper {}

impl PartialEq for CodecHeaderWrapper {
	fn eq(&self, other: &Self) -> bool {
		// TODO: We can improve this
		self.0.encode().eq(&other.0.encode())
	}
}
impl DecodeWithMemTracking for CodecHeaderWrapper {}

#[derive(Clone, Encode, Decode)]
pub struct BscLightClientState {
	pub current_epoch_validators: Vec<BlsPublicKey>,
	pub next_epoch_validators: Option<NextValidators>,
	pub bridge_contract_address: H160,
	pub current_epoch: u64,
}

#[cfg(test)]
mod tests {
	use crate::primitives::{compute_epoch, parse_extra, Testnet};
	use crate::{Host, EPOCH_LENGTH};
	use ethers::types::{BlockId, BlockNumber};
	use geth_primitives::CodecHeader;

	#[tokio::test]
	async fn test_parse_extra() {
		let bsc_rpc_client = evm_client::RPCClient::new(
            "wss://cold-tame-bush.bsc-testnet.quiknode.pro/85d4a49aea787722c2f582f006cce2dd1966bbce",
            "0xF05c5BCe0CA36f0AbFd90AEFb4915f38b2f79185".parse().unwrap(),
            None,
            bridge_common::Network::BSC,
        )
            .await.unwrap();
		let latest_blk_num = bsc_rpc_client.get_block_number().await.unwrap().as_u64();
		println!("latest_blk_num: {}", latest_blk_num);
		let epoch_blk_num = compute_epoch(latest_blk_num, EPOCH_LENGTH) * EPOCH_LENGTH;
		println!("epoch blk_num: {}", epoch_blk_num);
		let epoch_header: CodecHeader = bsc_rpc_client
			.get_block(BlockId::Number(BlockNumber::Number(epoch_blk_num.into())))
			.await
			.unwrap()
			.expect(&format!("Epoch header {} not found", epoch_blk_num))
			.into();
		println!("epoch header: {:?}", epoch_header);
		let extra_data = parse_extra::<Host, Testnet>(&epoch_header).unwrap();
		assert!(
			!extra_data.validators.is_empty(),
			"epoch validator set can't be empty"
		);
		println!("extra_data: {:?}", extra_data);
	}
}
