use crate as pallet_naming_service;
pub use frame_support::assert_ok;
use frame_support::derive_impl;
use sp_runtime::traits::IdentityLookup;
use sp_runtime::BuildStorage;

type Block = frame_system::mocking::MockBlock<Test>;

frame_support::construct_runtime!(
	pub enum Test
	{
		System: frame_system,
		Balances: pallet_balances,
		NamingService: pallet_naming_service,
	}
);

#[derive_impl(frame_system::config_preludes::TestDefaultConfig)]
impl frame_system::Config for Test {
	type Block = Block;
	// Simplistic AccountId for testing.
	type AccountId = u64;
	type Lookup = IdentityLookup<u64>;
	type AccountData = pallet_balances::AccountData<u64>;
}

#[derive_impl(pallet_balances::config_preludes::TestDefaultConfig)]
impl pallet_balances::Config for Test {
	type AccountStore = System;
}

impl pallet_naming_service::Config for Test {
	type RuntimeEvent = RuntimeEvent;
	type Currency = Balances;
	type WeightInfo = ();
}

// Helper constant accounts used across the tests.
pub const ALICE: u64 = 1;
pub const BOB: u64 = 2;

/// Build genesis storage according to the mock runtime.
pub fn new_test_ext() -> sp_io::TestExternalities {
	let mut t = frame_system::GenesisConfig::<Test>::default()
		.build_storage()
		.unwrap()
		.into();

	// Provide both Alice and Bob with some initial balance for fee withdrawals.
	pallet_balances::GenesisConfig::<Test> {
		balances: vec![(ALICE, 1_000_000_000_000u64), (BOB, 1_000_000_000_000u64)],
	}
	.assimilate_storage(&mut t)
	.unwrap();
	t.into()
}
