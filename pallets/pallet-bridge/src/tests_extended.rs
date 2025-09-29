//! Extended tests for pallet-bridge
//! This file contains additional tests for extrinsics not covered in tests.rs

use crate::{fixtures, mock::*, Error, Event};
use bridge_common::{
	assets::{AssetId, AssetType},
	ForeignTokenStatus, ManagementAction, Network,
};
use frame_support::{assert_noop, assert_ok, traits::ConstU32, BoundedVec};
use primitive_types::{H160, H256};
use scale_codec::Encode;
use sp_runtime::DispatchError;

// ===== Ethereum Tests =====

#[test]
fn test_initialize_eth_lightclient() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		let (finality_update, current_sync_committee, next_sync_committee, bridge_contract) =
			fixtures::get_eth_initialization_data();

		// Should succeed with root origin
		assert_ok!(BscBridge::initialize_eth_lightclient(
			RuntimeOrigin::root(),
			finality_update,
			current_sync_committee,
			next_sync_committee,
			bridge_contract
		));

		// Verify storage
		assert!(crate::EthereumLightClientState::<Test>::get().is_some());
		assert_eq!(
			crate::EthereumBridgeContract::<Test>::get(),
			Some(bridge_contract)
		);

		// Verify event
		System::assert_has_event(
			Event::EthereumLightClientInitialized {
				finalized_beacon_block_slot: 12205838,
			}
			.into(),
		);
	});
}

#[test]
fn test_ethereum_lightclient_update() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// First initialize the light client
		let (finality_update, current_sync_committee, next_sync_committee, bridge_contract) =
			fixtures::get_eth_initialization_data();

		assert_ok!(BscBridge::initialize_eth_lightclient(
			RuntimeOrigin::root(),
			finality_update,
			current_sync_committee,
			next_sync_committee,
			bridge_contract
		));

		// Now test update

		let (verifier_state_update, pending_txns) = fixtures::get_eth_updates();

		assert_ok!(BscBridge::ethereum_lightclient_update(
			RuntimeOrigin::signed(H160::from_low_u64_be(1)),
			verifier_state_update.encode(),
			pending_txns
		));
	});
}

#[test]
fn test_ethereum_lightclient_update_uninitialized() {
	new_test_ext().execute_with(|| {
		let (verifier_state_update, pending_txns) = fixtures::get_eth_updates();

		assert_noop!(
			BscBridge::ethereum_lightclient_update(
				RuntimeOrigin::signed(H160::from_low_u64_be(1)),
				verifier_state_update.encode(),
				pending_txns
			),
			Error::<Test>::EthereumLightClientNotInitialized
		);
	});
}

// ===== TRON Tests =====

#[test]
fn test_initialize_tron_lightclient() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		let state = fixtures::get_tron_initialization_data();

		// Should succeed with root origin
		assert_ok!(BscBridge::initialize_tron_lightclient(
			RuntimeOrigin::root(),
			state.clone()
		));

		// Verify storage
		let stored = crate::TronCurrentState::<Test>::get().expect("Should store state");
		assert_eq!(stored.last_confirmed_block.0, state.last_confirmed_block.0);
		assert_eq!(stored.verifier_contract, state.verifier_contract);

		// Verify event
		System::assert_has_event(
			Event::TronLightClientInitialized {
				last_confirmed_block_num: state.last_confirmed_block.0,
				last_confirmed_block_hash: H256::from(state.last_confirmed_block.1),
				verifier_contract: state.verifier_contract,
			}
			.into(),
		);
	});
}

#[test]
fn test_initialize_tron_lightclient_non_root() {
	new_test_ext().execute_with(|| {
		let state = fixtures::get_tron_initialization_data();

		assert_noop!(
			BscBridge::initialize_tron_lightclient(
				RuntimeOrigin::signed(H160::from_low_u64_be(1)),
				state
			),
			DispatchError::BadOrigin
		);
	});
}

#[test]
fn test_tron_full_flow() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		let state = fixtures::get_tron_initialization_data();

		// Should succeed with root origin
		assert_ok!(BscBridge::initialize_tron_lightclient(
			RuntimeOrigin::root(),
			state.clone()
		));

		// Verify storage
		let stored = crate::TronCurrentState::<Test>::get().expect("Should store state");
		assert_eq!(stored.last_confirmed_block.0, state.last_confirmed_block.0);
		assert_eq!(stored.verifier_contract, state.verifier_contract);

		let blocks = fixtures::get_tron_updates();

		assert_ok!(BscBridge::tron_lightclient_update(
			RuntimeOrigin::signed(H160::from_low_u64_be(1)),
			blocks.encode()
		));

		let stored = crate::TronCurrentState::<Test>::get().expect("Should store state");
		assert_eq!(stored.last_confirmed_block.0, 59017613);
		assert_eq!(stored.verifier_contract, state.verifier_contract);
	});
}

// ===== Foreign Asset Management Tests =====

#[test]
fn test_foreign_asset_management_register() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		let token_address = H160::from_low_u64_be(42);
		let asset = AssetType::new(Network::Ethereum, token_address);
		let name = b"DAI Stablecoin".to_vec();
		let symbol = b"DAI".to_vec();

		let action = ManagementAction::RegisterForeignToken(
			BoundedVec::<u8, ConstU32<256>>::try_from(name).unwrap(),
			BoundedVec::<u8, ConstU32<256>>::try_from(symbol).unwrap(),
		);

		// Should succeed with root origin
		assert_ok!(BscBridge::foreign_asset_management(
			RuntimeOrigin::root(),
			asset,
			action
		));

		// Verify storage
		assert_eq!(
			crate::ForeignTokenStatusMap::<Test>::get(asset),
			Some(ForeignTokenStatus::Active)
		);

		// Verify event
		System::assert_has_event(
			Event::ForeignAssetRegistered {
				id: asset.to_identifier(),
			}
			.into(),
		);
	});
}

#[test]
fn test_foreign_asset_management_already_registered() {
	new_test_ext().execute_with(|| {
		let token_address = H160::from_low_u64_be(42);
		let asset = AssetType::new(Network::Ethereum, token_address);
		let name = b"DAI".to_vec();
		let symbol = b"DAI".to_vec();

		// Register once
		crate::ForeignTokenStatusMap::<Test>::insert(&asset, ForeignTokenStatus::Active);

		let action = ManagementAction::RegisterForeignToken(
			BoundedVec::<u8, ConstU32<256>>::try_from(name).unwrap(),
			BoundedVec::<u8, ConstU32<256>>::try_from(symbol).unwrap(),
		);

		// Should fail on second registration
		assert_noop!(
			BscBridge::foreign_asset_management(RuntimeOrigin::root(), asset, action),
			Error::<Test>::ForeignTokenAlreadyRegistered
		);
	});
}

#[test]
fn test_foreign_asset_management_freeze_operations() {
	new_test_ext().execute_with(|| {
		let token_address = H160::from_low_u64_be(42);
		let asset = AssetType::new(Network::Ethereum, token_address);

		// First register the token
		crate::ForeignTokenStatusMap::<Test>::insert(&asset, ForeignTokenStatus::Active);

		// Test freeze deposits
		assert_ok!(BscBridge::foreign_asset_management(
			RuntimeOrigin::root(),
			asset,
			ManagementAction::FreezeTokenDeposits
		));
		assert_eq!(
			crate::ForeignTokenStatusMap::<Test>::get(asset),
			Some(ForeignTokenStatus::DepositsDisabled)
		);

		// Test unfreeze deposits
		assert_ok!(BscBridge::foreign_asset_management(
			RuntimeOrigin::root(),
			asset,
			ManagementAction::UnfreezeTokenDeposits
		));
		assert_eq!(
			crate::ForeignTokenStatusMap::<Test>::get(asset),
			Some(ForeignTokenStatus::Active)
		);

		// Test freeze withdrawals
		assert_ok!(BscBridge::foreign_asset_management(
			RuntimeOrigin::root(),
			asset,
			ManagementAction::FreezeTokenWithdrawals
		));
		assert_eq!(
			crate::ForeignTokenStatusMap::<Test>::get(asset),
			Some(ForeignTokenStatus::WithdrawalsDisabled)
		);

		// Test freeze completely
		assert_ok!(BscBridge::foreign_asset_management(
			RuntimeOrigin::root(),
			asset,
			ManagementAction::FreezeToken
		));
		assert_eq!(
			crate::ForeignTokenStatusMap::<Test>::get(asset),
			Some(ForeignTokenStatus::Frozen)
		);
	});
}

#[test]
fn test_foreign_asset_management_non_root() {
	new_test_ext().execute_with(|| {
		let asset = AssetType::new(Network::Ethereum, H160::default());
		let action = ManagementAction::FreezeToken;

		assert_noop!(
			BscBridge::foreign_asset_management(
				RuntimeOrigin::signed(H160::from_low_u64_be(1)),
				asset,
				action
			),
			DispatchError::BadOrigin
		);
	});
}

// ===== Integration Tests =====

#[test]
fn test_multi_network_operations() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Initialize all light clients
		// BSC
		let (bsc_header, bsc_bridge) = fixtures::get_bsc_initialization_data();
		assert_ok!(BscBridge::initialize_bsc_lightclient(
			RuntimeOrigin::root(),
			bsc_primitives::CodecHeaderWrapper(bsc_header),
			bsc_bridge
		));

		// Ethereum
		let (finality_update, current_sync_committee, next_sync_committee, bridge_contract) =
			fixtures::get_eth_initialization_data();
		assert_ok!(BscBridge::initialize_eth_lightclient(
			RuntimeOrigin::root(),
			finality_update,
			current_sync_committee,
			next_sync_committee,
			bridge_contract
		));

		// TRON
		let tron_state = fixtures::get_tron_initialization_data();
		assert_ok!(BscBridge::initialize_tron_lightclient(
			RuntimeOrigin::root(),
			tron_state
		));

		// Register outward transfers to all networks
		let beneficiary = H160::from_low_u64_be(10);

		// BSC transfer
		assert_ok!(BscBridge::register_outward_transfer(
			RuntimeOrigin::signed(beneficiary),
			Network::BSC,
			10,
			AssetId::Native
		));
		assert_eq!(crate::BscOutwardNonceStore::<Test>::get(), 1);

		// Ethereum transfer
		assert_ok!(BscBridge::register_outward_transfer(
			RuntimeOrigin::signed(beneficiary),
			Network::Ethereum,
			20,
			AssetId::Native
		));
		assert_eq!(crate::EthereumOutwardNonceStore::<Test>::get(), 1);

		// TRON transfer
		assert_ok!(BscBridge::register_outward_transfer(
			RuntimeOrigin::signed(beneficiary),
			Network::TRON,
			30,
			AssetId::Native
		));
		assert_eq!(crate::TronOutwardNonceStore::<Test>::get(), 1);

		// Verify nonces are independent
		assert_eq!(crate::BscOutwardNonceStore::<Test>::get(), 1);
		assert_eq!(crate::EthereumOutwardNonceStore::<Test>::get(), 1);
		assert_eq!(crate::TronOutwardNonceStore::<Test>::get(), 1);
	});
}
