#[cfg(any(feature = "runtime-benchmarks", test))]
use bridge_common::PendingTransactions;
#[cfg(any(feature = "runtime-benchmarks", test))]
use geth_primitives::CodecHeader;
#[cfg(any(feature = "runtime-benchmarks", test))]
use primitive_types::H160;
#[cfg(any(feature = "runtime-benchmarks", test))]
use scale_codec::{Decode, Encode};
#[cfg(any(feature = "runtime-benchmarks", test))]
use sp_std::prelude::*;
#[cfg(any(feature = "runtime-benchmarks", test))]
use sync_committee_primitives::consensus_types::{BeaconBlockHeader, SyncCommittee};
#[cfg(any(feature = "runtime-benchmarks", test))]
use sync_committee_primitives::types::VerifierStateUpdate;
#[cfg(any(feature = "runtime-benchmarks", test))]
use tron_primitives::TronLightClientState;

#[cfg(any(feature = "runtime-benchmarks", test))]
#[allow(const_item_mutation)]
pub const ENCODED_BSC_INITIALIZATION: &[u8] =
	include_bytes!("../fixtures/bsc_initialization.scale");

/// Returns the header of BSC Testnet block 49681200
#[cfg(any(feature = "runtime-benchmarks", test))]
pub fn get_bsc_initialization_data() -> (CodecHeader, H160) {
	#[allow(const_item_mutation)]
	Decode::decode(&mut ENCODED_BSC_INITIALIZATION).unwrap()
}

#[cfg(any(feature = "runtime-benchmarks", test))]
#[allow(const_item_mutation)]
pub const ENCODED_UPDATES: [&[u8]; 5] = [
	include_bytes!("../fixtures/bsc_update_0xb076ac598f0d0da9e1380c201b70cbfd7638c6275af8926bc58344c55e849f69.scale"),
	include_bytes!("../fixtures/bsc_update_0xd702d2d9b145e6816e0664b6464835496e80a48a1f1b6a2d1ed31ec90493f9ed.scale"),
	include_bytes!("../fixtures/bsc_update_0xd17f5592c8d38888176a401a125833922f90570b3584abc5e6db0272794e96be.scale"), // This finalizes the transfers
	include_bytes!("../fixtures/bsc_update_0x3a73f9b81f07347da98a0605069fe1380b34899e9e1b0c5e4a0f0312060e99ca.scale"),
	include_bytes!("../fixtures/bsc_update_0x68c1c07476a934fee14dff4bf16510e9b08c3f781e5f82ebd3e54bb768a22112.scale"),
];

#[cfg(any(feature = "runtime-benchmarks", test))]
pub fn get_bsc_updates() -> [(Vec<u8>, PendingTransactions); 4] {
	[
		#[allow(const_item_mutation)]
		scale_codec::Decode::decode(&mut ENCODED_UPDATES[0]).unwrap(),
		#[allow(const_item_mutation)]
		scale_codec::Decode::decode(&mut ENCODED_UPDATES[1]).unwrap(),
		#[allow(const_item_mutation)]
		scale_codec::Decode::decode(&mut ENCODED_UPDATES[2]).unwrap(),
		#[allow(const_item_mutation)]
		scale_codec::Decode::decode(&mut ENCODED_UPDATES[3]).unwrap(),
	]
}
#[cfg(any(feature = "runtime-benchmarks", test))]
#[allow(const_item_mutation)]
pub const ETH_INITIALIZATION_DATA: &[u8] = include_bytes!("../fixtures/eth_initialization.scale");

#[cfg(any(feature = "runtime-benchmarks", test))]
pub fn get_eth_initialization_data() -> (Vec<u8>, Vec<u8>, Vec<u8>, H160) {
	#[allow(const_item_mutation)]
	let state: (
		BeaconBlockHeader,
		SyncCommittee<512>,
		SyncCommittee<512>,
		H160,
	) = scale_codec::Decode::decode(&mut ETH_INITIALIZATION_DATA).unwrap();

	(
		state.0.encode(),
		state.1.encode(),
		state.2.encode(),
		state.3,
	)
}

#[cfg(any(feature = "runtime-benchmarks", test))]
#[allow(const_item_mutation)]
pub const ETH_UPDATE_DATA: &[u8] = include_bytes!("../fixtures/eth_update_22983569.scale");
#[cfg(any(feature = "runtime-benchmarks", test))]
pub fn get_eth_updates() -> (VerifierStateUpdate, PendingTransactions) {
	#[allow(const_item_mutation)]
	let state: (VerifierStateUpdate, PendingTransactions) =
		scale_codec::Decode::decode(&mut ETH_UPDATE_DATA).unwrap();

	state
}

#[cfg(any(feature = "runtime-benchmarks", test))]
#[allow(const_item_mutation)]
pub const ENCODED_TRON_INITIALIZATION: &[u8] =
	include_bytes!("../fixtures/tron_initialization.scale");

#[cfg(any(feature = "runtime-benchmarks", test))]
pub fn get_tron_initialization_data() -> TronLightClientState {
	#[allow(const_item_mutation)]
	scale_codec::Decode::decode(&mut ENCODED_TRON_INITIALIZATION).unwrap()
}

#[cfg(any(feature = "runtime-benchmarks", test))]
#[allow(const_item_mutation)]
pub const TRON_UPDATE_DATA: [&[u8]; 2] = [
	include_bytes!("../fixtures/tron_update_59017592.scale"),
	include_bytes!("../fixtures/tron_update_59017603.scale"),
];
#[cfg(any(feature = "runtime-benchmarks", test))]
pub fn get_tron_updates() -> Vec<tron_primitives::protocol::Block> {
	#[allow(const_item_mutation)]
	let mut update1: Vec<tron_primitives::protocol::Block> =
		scale_codec::Decode::decode(&mut TRON_UPDATE_DATA[0]).unwrap();
	#[allow(const_item_mutation)]
	let mut update2: Vec<tron_primitives::protocol::Block> =
		scale_codec::Decode::decode(&mut TRON_UPDATE_DATA[1]).unwrap();
	update1.append(&mut update2);

	update1
}
