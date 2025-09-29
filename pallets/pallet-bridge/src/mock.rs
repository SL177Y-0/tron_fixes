use crate as pallet_bsc_bridge;
use crate::weights::WeightInfo;
use frame_support::derive_impl;
use frame_support::pallet_prelude::Weight;
use frame_support::traits::EnsureOriginWithArg;
use frame_system::EnsureRoot;
use pallet_assets as assets;
use primitive_types::H160;
use sp_runtime::traits::IdentityLookup;
use sp_runtime::BuildStorage;

type Block = frame_system::mocking::MockBlock<Test>;

// Custom origin type for asset creation
pub struct EnsureCreateOrigin;
impl EnsureOriginWithArg<RuntimeOrigin, u128> for EnsureCreateOrigin {
	type Success = H160;

	fn try_origin(o: RuntimeOrigin, _asset_id: &u128) -> Result<Self::Success, RuntimeOrigin> {
		match o.clone().into() {
			Ok(frame_system::RawOrigin::Root) => Ok(H160::zero()),
			_ => Err(o),
		}
	}

	#[cfg(feature = "runtime-benchmarks")]
	fn try_successful_origin(_: &u128) -> Result<RuntimeOrigin, ()> {
		Ok(RuntimeOrigin::root())
	}
}

// Configure a mock runtime to test the pallet.
frame_support::construct_runtime!(
	pub enum Test
	{
		System: frame_system,
		Balances: pallet_balances,
		BscBridge: pallet_bsc_bridge,
		Assets: assets,
	}
);

#[derive_impl(frame_system::config_preludes::TestDefaultConfig)]
impl frame_system::Config for Test {
	type Block = Block;
	type AccountId = primitive_types::H160;
	type Lookup = IdentityLookup<primitive_types::H160>;
	type AccountData = pallet_balances::AccountData<u64>;
}

#[derive_impl(pallet_balances::config_preludes::TestDefaultConfig)]
impl pallet_balances::Config for Test {
	type AccountStore = System;
}

impl pallet_assets::Config for Test {
	type RuntimeEvent = RuntimeEvent;
	type Balance = u128;
	type RemoveItemsLimit = frame_support::traits::ConstU32<1000>;
	type AssetId = u128;
	type AssetIdParameter = u128;
	type Currency = Balances;
	type CreateOrigin = EnsureCreateOrigin;
	type ForceOrigin = frame_system::EnsureRoot<primitive_types::H160>;
	type AssetDeposit = frame_support::traits::ConstU64<1>;
	type AssetAccountDeposit = frame_support::traits::ConstU64<1>;
	type MetadataDepositBase = frame_support::traits::ConstU64<1>;
	type MetadataDepositPerByte = frame_support::traits::ConstU64<1>;
	type ApprovalDeposit = frame_support::traits::ConstU64<1>;
	type StringLimit = frame_support::traits::ConstU32<50>;
	type Freezer = ();
	type Holder = ();
	type Extra = ();
	type CallbackHandle = ();
	type WeightInfo = ();
	pallet_assets::runtime_benchmarks_enabled! {
		type BenchmarkHelper = ();
	}
}

impl crate::Config for Test {
	type RuntimeEvent = RuntimeEvent;
	type GovernanceOrigin = EnsureRoot<primitive_types::H160>;
	type Currency = Balances;
	type WeightInfo = TestWeightInfo;
}

// Mock implementation of WeightInfo for testing
pub struct TestWeightInfo;
impl WeightInfo for TestWeightInfo {
	fn register_outward_transfer() -> Weight {
		Weight::from_parts(10_000, 0)
	}
	fn initialize_bsc_lightclient() -> Weight {
		Weight::from_parts(10_000, 0)
	}
	fn new_batch_of_bsc_blocks() -> Weight {
		Weight::from_parts(10_000, 0)
	}
	fn initialize_eth_lightclient() -> Weight {
		Weight::from_parts(10_000, 0)
	}
	fn ethereum_lightclient_update() -> Weight {
		Weight::from_parts(10_000, 0)
	}
	fn initialize_tron_lightclient() -> Weight {
		Weight::from_parts(10_000, 0)
	}
	fn tron_lightclient_update() -> Weight {
		Weight::from_parts(10_000, 0)
	}
	fn foreign_asset_management() -> Weight {
		Weight::from_parts(10_000, 0)
	}
}

// Build genesis storage according to the mock runtime.
pub fn new_test_ext() -> sp_io::TestExternalities {
	let mut t = frame_system::GenesisConfig::<Test>::default()
		.build_storage()
		.unwrap()
		.into();

	let beneficiary = H160::from_low_u64_be(10);
	// Setup initial balances
	pallet_balances::GenesisConfig::<Test> {
		balances: vec![
			(beneficiary, 1000), // Account 10 starts with 1000 tokens
		],
		dev_accounts: None,
	}
	.assimilate_storage(&mut t)
	.unwrap();
	t.into()
}
