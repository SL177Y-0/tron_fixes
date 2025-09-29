#![cfg_attr(not(feature = "std"), no_std)]
extern crate alloc;

use alloc::vec::Vec;
use core::marker::PhantomData;
use fp_evm::LinearCostPrecompile;
use fp_evm::{ExitError, ExitSucceed, PrecompileFailure};
use frame_support::dispatch::RawOrigin;
use frame_support::traits::fungibles::approvals::Mutate;
use frame_support::traits::fungibles::metadata::Inspect;
use pallet_assets;
use sp_core::{H160, U256};
use sp_runtime::traits::StaticLookup;

/// First byte of input decides the action
/// 0 - Get name
/// 1 - Get ticker
/// 2 - Get Balance
/// 3 - Approve
/// 4 - Transfer From
///
/// Next 32 bytes define the asset_id - U256
/// Next 20 bytes define the source - if that's needed
/// Next 20 bytes define the target - if that's needed
/// Next 32 bytes define the amount - if that's needed U256 in little endian bytes
pub struct ForeignAssetsPrecompile<R>(PhantomData<R>);

impl<R: pallet_assets::Config + frame_system::Config> LinearCostPrecompile
	for ForeignAssetsPrecompile<R>
where
	<R as frame_system::Config>::AccountId: From<H160>,
	<R as pallet_assets::Config>::AssetId: From<u128>,
	<R as pallet_assets::Config>::Balance: From<u128> + Into<u128>,
{
	const BASE: u64 = 60; // TODO: Update the gas costs before prod
	const WORD: u64 = 12; // TODO: Update the gas costs before prod

	fn execute(input: &[u8], _cost: u64) -> Result<(ExitSucceed, Vec<u8>), PrecompileFailure> {
		// Get Balance, Transfer, Name, Ticker,
		if input.is_empty() {
			return Err(PrecompileFailure::Error {
				exit_status: ExitError::Other("Input is empty".into()),
			});
		}

		let selector = input[0];
		match selector {
			0 => get_name::<R>(input),
			1 => get_ticker::<R>(input),
			2 => get_balance::<R>(input),
			3 => approve_transfer::<R>(input),
			4 => transfer_from::<R>(input),
			5 => transfer::<R>(input),
			_ => Err(PrecompileFailure::Error {
				exit_status: ExitError::Other("Invalid selector".into()),
			}),
		}
	}
}

fn get_name<R: pallet_assets::Config + frame_system::Config>(
	input: &[u8],
) -> Result<(ExitSucceed, Vec<u8>), PrecompileFailure>
where
	<R as frame_system::Config>::AccountId: From<H160>,
	<R as pallet_assets::Config>::AssetId: From<u128>,
{
	if input.len() - 1 != 33 {
		return Err(PrecompileFailure::Error {
			exit_status: ExitError::Other("Input length must be 33 bytes for get_name".into()),
		});
	}

	let asset_id: <R as pallet_assets::Config>::AssetId =
		u128_from_u256_le_bytes(&input[1..33])?.into();
	let token_name = pallet_assets::Pallet::<R>::name(asset_id);
	// Return data for now
	Ok((ExitSucceed::Returned, token_name))
}

fn get_ticker<R: pallet_assets::Config + frame_system::Config>(
	input: &[u8],
) -> Result<(ExitSucceed, Vec<u8>), PrecompileFailure>
where
	<R as frame_system::Config>::AccountId: From<H160>,
	<R as pallet_assets::Config>::AssetId: From<u128>,
{
	if input.len() - 1 != 33 {
		return Err(PrecompileFailure::Error {
			exit_status: ExitError::Other("Input length must be 33 bytes for get_ticker".into()),
		});
	}

	let asset_id: <R as pallet_assets::Config>::AssetId =
		u128_from_u256_le_bytes(&input[1..33])?.into();
	let token_sym = pallet_assets::Pallet::<R>::symbol(asset_id);

	// Return data for now
	Ok((ExitSucceed::Returned, token_sym))
}

fn get_balance<R: pallet_assets::Config + frame_system::Config>(
	input: &[u8],
) -> Result<(ExitSucceed, Vec<u8>), PrecompileFailure>
where
	<R as frame_system::Config>::AccountId: From<H160>,
	<R as pallet_assets::Config>::AssetId: From<u128>,
	<R as pallet_assets::Config>::Balance: From<u128> + Into<u128>,
{
	if input.len() - 1 != 53 {
		return Err(PrecompileFailure::Error {
			exit_status: ExitError::Other("Input length must be 53 bytes for get_balance".into()),
		});
	}

	let asset_id: <R as pallet_assets::Config>::AssetId =
		u128_from_u256_le_bytes(&input[1..33])?.into();
	let source: <R as frame_system::Config>::AccountId = H160::from_slice(&input[33..53]).into();

	let balance: u128 = pallet_assets::Pallet::<R>::balance(asset_id, source).into();
	let bytes = U256::from(balance).to_little_endian().to_vec();
	Ok((ExitSucceed::Returned, bytes))
}

fn approve_transfer<R: pallet_assets::Config + frame_system::Config>(
	input: &[u8],
) -> Result<(ExitSucceed, Vec<u8>), PrecompileFailure>
where
	<R as frame_system::Config>::AccountId: From<H160>,
	<R as pallet_assets::Config>::AssetId: From<u128>,
	<R as pallet_assets::Config>::Balance: From<u128>,
{
	if input.len() - 1 != 105 {
		return Err(PrecompileFailure::Error {
			exit_status: ExitError::Other("Input length must be 105 bytes for transfer".into()),
		});
	}

	let asset_id: <R as pallet_assets::Config>::AssetId =
		u128_from_u256_le_bytes(&input[1..33])?.into();
	let source: <R as frame_system::Config>::AccountId = H160::from_slice(&input[33..53]).into();
	let delegate: <R as frame_system::Config>::AccountId = H160::from_slice(&input[53..73]).into();
	let amount = u128_from_u256_le_bytes(&input[73..105])?;

	pallet_assets::Pallet::<R>::approve(asset_id, &source, &delegate, amount.into()).unwrap();
	Ok((ExitSucceed::Returned, Vec::new()))
}

fn transfer_from<R: pallet_assets::Config + frame_system::Config>(
	input: &[u8],
) -> Result<(ExitSucceed, Vec<u8>), PrecompileFailure>
where
	<R as frame_system::Config>::AccountId: From<H160>,
	<R as pallet_assets::Config>::AssetId: From<u128>,
	<R as pallet_assets::Config>::Balance: From<u128>,
{
	if input.len() - 1 != 125 {
		return Err(PrecompileFailure::Error {
			exit_status: ExitError::Other("Input length must be 125 bytes for transfer".into()),
		});
	}

	let asset_id: <R as pallet_assets::Config>::AssetId =
		u128_from_u256_le_bytes(&input[1..33])?.into();
	let source: <R as frame_system::Config>::AccountId = H160::from_slice(&input[33..53]).into();
	let delegate: <R as frame_system::Config>::AccountId = H160::from_slice(&input[53..73]).into();
	let target: <R as frame_system::Config>::AccountId = H160::from_slice(&input[73..93]).into();
	let amount: <R as pallet_assets::Config>::Balance =
		u128_from_u256_le_bytes(&input[93..125])?.into();

	pallet_assets::Pallet::<R>::transfer_from(asset_id, &source, &delegate, &target, amount.into())
		.unwrap();
	Ok((ExitSucceed::Returned, Vec::new()))
}

fn transfer<R: pallet_assets::Config + frame_system::Config>(
	input: &[u8],
) -> Result<(ExitSucceed, Vec<u8>), PrecompileFailure>
where
	<R as frame_system::Config>::AccountId: From<H160>,
	<R as pallet_assets::Config>::AssetId: From<u128>,
	<R as pallet_assets::Config>::Balance: From<u128>,
{
	if input.len() - 1 != 105 {
		return Err(PrecompileFailure::Error {
			exit_status: ExitError::Other("Input length must be 105 bytes for transfer".into()),
		});
	}

	let asset_id: <R as pallet_assets::Config>::AssetId =
		u128_from_u256_le_bytes(&input[1..33])?.into();
	let source: <R as frame_system::Config>::AccountId = H160::from_slice(&input[33..53]).into();
	let target: <R as frame_system::Config>::AccountId = H160::from_slice(&input[53..73]).into();
	let amount = u128_from_u256_le_bytes(&input[73..105])?;
	let origin = RawOrigin::Signed(source).into();
	pallet_assets::Pallet::<R>::transfer(
		origin,
		asset_id.into(),
		<R as frame_system::Config>::Lookup::unlookup(target),
		amount.into(),
	)
	.unwrap();
	Ok((ExitSucceed::Returned, Vec::new()))
}

// Helper function to convert asset_id bytes to asset_id
fn u128_from_u256_le_bytes(bytes: &[u8]) -> Result<u128, PrecompileFailure> {
	let id = U256::from_little_endian(bytes);
	if id > U256::from(u128::MAX) {
		return Err(PrecompileFailure::Error {
			exit_status: ExitError::Other("AssetId overflows u128".into()),
		});
	}
	Ok(id.as_u128())
}
