use crate::fixtures::{get_bsc_initialization_data, get_bsc_updates};
use crate::{fixtures, mock::*, BscInwardNonceStore, Event};
use bridge_common::assets::AssetType;
use bridge_common::{assets::AssetId, ManagementAction, Network};
use bsc_primitives::CodecHeaderWrapper;
use frame_support::{assert_noop, assert_ok};
use primitive_types::H160;
use sp_runtime::BoundedVec;

#[test]
fn test_initialize_bsc_lightclient() {
	let (epoch_header, bridge_contract) = fixtures::get_bsc_initialization_data();
	new_test_ext().execute_with(|| {
		// Go past genesis block so events get deposited
		System::set_block_number(1);
		assert_ok!(BscBridge::initialize_bsc_lightclient(
			RuntimeOrigin::root(),
			CodecHeaderWrapper(epoch_header),
			bridge_contract
		));
	});
}

#[test]
fn register_outward_transfer() {
	let (epoch_header, bridge_contract) = fixtures::get_bsc_initialization_data();
	new_test_ext().execute_with(|| {
		// Go past genesis block so events get deposited
		System::set_block_number(1);

		assert_ok!(BscBridge::initialize_bsc_lightclient(
			RuntimeOrigin::root(),
			CodecHeaderWrapper(epoch_header),
			bridge_contract
		));

		let beneficiary = H160::from_low_u64_be(10);
		let amount = 100;

		assert_noop!(
			BscBridge::register_outward_transfer(
				RuntimeOrigin::signed(H160::from_low_u64_be(11)),
				Network::BSC,
				amount,
				AssetId::Native
			),
			pallet_balances::Error::<Test>::InsufficientBalance
		);

		assert_ok!(BscBridge::register_outward_transfer(
			RuntimeOrigin::signed(beneficiary),
			Network::BSC,
			amount,
			AssetId::Native
		));
		System::assert_last_event(
			Event::OutwardRemittanceRegistered {
				network: Network::BSC,
				nonce: 1,
				beneficiary,
				amount,
			}
			.into(),
		);
	});
}

#[test]
pub fn test_full_flow_bsc_testnet() {
	let (epoch_header, bridge_contract) = get_bsc_initialization_data();

	new_test_ext().execute_with(|| {
		// Go past genesis block so events get deposited
		System::set_block_number(1);
		assert_ok!(BscBridge::initialize_bsc_lightclient(
			RuntimeOrigin::root(),
			CodecHeaderWrapper(epoch_header),
			bridge_contract
		));

		assert_ok!(BscBridge::foreign_asset_management(
			RuntimeOrigin::root(),
			AssetType::new(
				Network::BSC,
				"0xDcA3a173E042990C845e2E0882b116b8c005ce87"
					.parse()
					.unwrap()
			),
			ManagementAction::RegisterForeignToken(
				BoundedVec::truncate_from(vec![1, 2, 3]),
				BoundedVec::truncate_from(vec![1, 2, 3])
			)
		));

		let updates = get_bsc_updates();
		for (update_encoded, pending_blk) in updates {
			let update_info = (pending_blk.at_hash, pending_blk.nonces.len());
			dbg!(update_info);
			assert_ok!(BscBridge::new_batch_of_bsc_blocks(
				RuntimeOrigin::signed(bridge_contract),
				pending_blk.clone(),
				update_encoded
			));
		}
		let nonce = <BscInwardNonceStore<Test>>::get();
		assert_eq!(nonce, 3);
	});
}
