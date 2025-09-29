//! Benchmarking setup for pallet-template
#![cfg(feature = "runtime-benchmarks")]
use super::*;

#[allow(unused)]
use crate::Pallet as Bridge;
use bsc_primitives::primitives::Testnet;
use frame_benchmarking::v2::*;
use frame_support::pallet_prelude::ConstU32;
use frame_support::{assert_ok, BoundedVec};
use frame_system::RawOrigin;
use sp_runtime::traits::One;
use sp_runtime::Vec;
use sp_std::prelude::*;

#[benchmarks(where
    <T as frame_system::Config>::AccountId: From<H160>,
    <T as pallet_assets::Config>::AssetId: From<u128>,
    <T as pallet_assets::Config>::AssetIdParameter: From<u128>,
    <T as pallet_assets::Config>::Balance: From<<<T as pallet::Config>::Currency as Currency<<T as frame_system::Config>::AccountId>>::Balance>,
    pallet::Call<T>: scale_codec::Decode,
)]
mod benchmarks {
	use super::*;
	use bridge_common::{assets::AssetType, ForeignTokenStatus, ManagementAction, Network};
	use bsc_primitives::primitives::parse_extra;
	use bsc_primitives::primitives::BscClientUpdate;
	use bsc_primitives::{BscLightClientState, CodecHeaderWrapper, Host};
	use frame_support::traits::Currency;
	use geth_primitives::Header;
	use primitive_types::H160;
	use scale_codec::{Decode, Encode};
	use sp_runtime::BoundedBTreeSet;
	use sync_committee_primitives::constants::BlsPublicKey;

	#[benchmark]
	fn new_batch_of_bsc_blocks() {
		let (epoch_header, bridge_contract) = crate::fixtures::get_bsc_initialization_data();

		let current_extra_data = parse_extra::<Host, Testnet>(&epoch_header).unwrap();
		let current_epoch_validators: Vec<BlsPublicKey> = current_extra_data
			.validators
			.into_iter()
			.map(|val| val.bls_public_key.as_slice().try_into())
			.collect::<Result<Vec<_>, _>>()
			.map_err(|_| Error::<T>::InvalidBlsPublicKey)
			.unwrap();

		let current_state = BscLightClientState {
			current_epoch_validators,
			next_epoch_validators: None,
			bridge_contract_address: bridge_contract,
			current_epoch: 1,
		};

		BscLightClientCurrentState::<T>::put(current_state.encode());

		let caller: T::AccountId = whitelisted_caller();
		let (update, pending_blk) = fixtures::get_bsc_updates()
			.into_iter()
			.find(|(_, blk)| {
				blk.nonces.len() <= NUM_OF_TRANSFER_TO_PROCESS_PER_BATCH
					&& blk.account_proofs.is_some()
					&& blk.storage_proofs.is_some()
			})
			.expect("Need a batch with proofs for benchmarking");

		// Insert pending block into storage to trigger the `take` path
		let bsc_update = BscClientUpdate::decode(&mut &update[..]).unwrap();
		let attested_header = Header::from(&bsc_update.attested_header);
		let attested_hash = attested_header.hash::<Host>();
		BscPendingBlocks::<T>::insert(attested_hash, pending_blk.clone());

		#[extrinsic_call]
		new_batch_of_bsc_blocks(RawOrigin::Signed(caller.clone()), pending_blk, update);
	}

	#[benchmark]
	fn initialize_bsc_lightclient() {
		let (epoch_header, bridge_contract) = crate::fixtures::get_bsc_initialization_data();

		#[extrinsic_call]
		initialize_bsc_lightclient(
			RawOrigin::Root,
			CodecHeaderWrapper(epoch_header),
			bridge_contract,
		);

		let state: BscLightClientState =
			BscLightClientState::decode(&mut &BscLightClientCurrentState::<T>::get().unwrap()[..])
				.unwrap();
		assert_eq!(state.bridge_contract_address, bridge_contract);
		assert!(!state.current_epoch_validators.is_empty());
	}

	#[benchmark]
	fn register_outward_transfer() {
		let mut set: BoundedBTreeSet<T::AccountId, ConstU32<100>> = BoundedBTreeSet::new();
		let caller: T::AccountId = whitelisted_caller();
		set.try_insert(caller.clone()).unwrap();
		assert_eq!(set.len(), 1);

		let _ =
			<<T as pallet::Config>::Currency as Currency<<T as frame_system::Config>::AccountId>>::deposit_creating(
				&caller,
				<<T as pallet::Config>::Currency as Currency<<T as frame_system::Config>::AccountId>>::Balance::one()
					+ <<T as pallet::Config>::Currency as Currency<<T as frame_system::Config>::AccountId>>::Balance::one()
			);

		assert_eq!(BscOutwardNonceStore::<T>::get(), 0);

		let (epoch_header, bridge_contract) = crate::fixtures::get_bsc_initialization_data();

		assert_ok!(Bridge::<T>::initialize_bsc_lightclient(
			RawOrigin::Root.into(),
			CodecHeaderWrapper(epoch_header),
			bridge_contract,
		));

		#[extrinsic_call]
		register_outward_transfer(
			RawOrigin::Signed(caller.clone()),
			Network::BSC,
			<<T as pallet::Config>::Currency as Currency<
				<T as frame_system::Config>::AccountId,
			>>::Balance::one(),
			bridge_common::assets::AssetId::Native,
		);
		assert_eq!(BscOutwardNonceStore::<T>::get(), 1);
	}

	#[benchmark]
	fn initialize_eth_lightclient() {
		let (finality_update, current_sync_committee, next_sync_committee, bridge_contract) =
			fixtures::get_eth_initialization_data();

		#[extrinsic_call]
		initialize_eth_lightclient(
			RawOrigin::Root,
			finality_update,
			current_sync_committee,
			next_sync_committee,
			bridge_contract,
		);

		let eth_bridge_contract = EthereumBridgeContract::<T>::get().unwrap();
		assert_eq!(eth_bridge_contract, bridge_contract);
	}

	#[benchmark]
	fn ethereum_lightclient_update() {
		let caller: T::AccountId = whitelisted_caller();

		let (finality_update, current_sync_committee, next_sync_committee, bridge_contract) =
			fixtures::get_eth_initialization_data();

		assert_ok!(Bridge::<T>::initialize_eth_lightclient(
			RawOrigin::Root.into(),
			finality_update,
			current_sync_committee,
			next_sync_committee,
			bridge_contract
		));

		let (verifier_state_update, pending_txns) = crate::fixtures::get_eth_updates();

		// Call the update
		#[extrinsic_call]
		ethereum_lightclient_update(
			RawOrigin::Signed(caller.clone()),
			verifier_state_update.encode(),
			pending_txns,
		);
	}

	#[benchmark]
	fn foreign_asset_management() {
		let name = b"DAI".to_vec();
		let symbol = b"DAI".to_vec();

		let _caller: T::AccountId = whitelisted_caller();
		let token_address = H160::from_low_u64_be(42);
		let asset = AssetType::new(Network::Ethereum, token_address);

		assert!(
			!ForeignTokenStatusMap::<T>::contains_key(&asset),
			"Token should not be registered"
		);

		let action = ManagementAction::RegisterForeignToken(
			<BoundedVec<u8, ConstU32<256>>>::try_from(name.clone()).unwrap(),
			<BoundedVec<u8, ConstU32<256>>>::try_from(symbol.clone()).unwrap(),
		);

		#[extrinsic_call]
		foreign_asset_management(RawOrigin::Root, asset, action);

		let status = ForeignTokenStatusMap::<T>::get(asset);
		assert_eq!(status, Some(ForeignTokenStatus::Active));
	}

	#[benchmark]
	fn initialize_tron_lightclient() {
		let state = fixtures::get_tron_initialization_data();

		#[extrinsic_call]
		initialize_tron_lightclient(RawOrigin::Root, state.clone());

		// Verify storage updated
		let stored = TronCurrentState::<T>::get().expect("Should store state");
		assert_eq!(stored.last_confirmed_block.0, state.last_confirmed_block.0);
		assert_eq!(stored.verifier_contract, state.verifier_contract);
	}

	#[benchmark]
	fn tron_lightclient_update() {
		let caller: T::AccountId = whitelisted_caller();

		// Initialize TRON light client first
		let state = fixtures::get_tron_initialization_data();
		assert_ok!(Bridge::<T>::initialize_tron_lightclient(
			RawOrigin::Root.into(),
			state.clone()
		));

		// Create TRON blocks with some deposits
		// Note: In production, this would use actual TRON block data
		let blocks: Vec<tron_primitives::protocol::Block> = fixtures::get_tron_updates();
		let encoded_blocks = blocks.encode();

		#[extrinsic_call]
		tron_lightclient_update(RawOrigin::Signed(caller.clone()), encoded_blocks);

		let updated_state = TronCurrentState::<T>::get().expect("Should have state");
		assert_eq!(updated_state.last_confirmed_block.0, 58968805);
		assert_eq!(updated_state.verifier_contract, state.verifier_contract);
	}

	impl_benchmark_test_suite!(Bridge, crate::mock::new_test_ext(), crate::mock::Test);
}
