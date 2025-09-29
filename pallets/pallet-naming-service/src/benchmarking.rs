//! Benchmarking setup for pallet-naming-service

// Worst case scenarios covered
//
// Maximum name lengths (63 characters)
// Maximum operators (4 operators)
// Full storage maps (addresses, text records)
// Reverse map updates during ownership transfers
// Multi-level domain lookups for pricing
//
// Note: Some scenarios like expired domain cleanup and premium auction window
// calculations are not tested in benchmarks due to timing constraints
// (commitment window and renewal window limits). These paths are still
// covered in unit tests.

use super::*;
use crate::constants::*;
use crate::types::*;
use crate::Pallet as NamingService;
use frame_benchmarking::{account, benchmarks};
use frame_support::traits::Currency;
use frame_system::pallet_prelude::BlockNumberFor;
use frame_system::RawOrigin;
use sp_runtime::traits::Hash;
use sp_runtime::{BoundedVec, SaturatedConversion};
use sp_std::vec;
use sp_std::vec::Vec;

const SEED: u32 = 0;

fn create_funded_account<T: Config>(name: &'static str, index: u32) -> T::AccountId {
	let caller: T::AccountId = account(name, index, SEED);
	// Fund the account with a large amount
	T::Currency::make_free_balance_be(&caller, 1_000_000_000_000u128.saturated_into());
	caller
}

fn create_test_name(length: usize) -> Vec<u8> {
	// Create a name of specified length
	let mut name = vec![b'a'; length];
	// Ensure it's valid by making it lowercase ASCII
	for (i, byte) in name.iter_mut().enumerate() {
		*byte = b'a' + ((i % 26) as u8);
	}
	name
}

fn setup_root_domain<T: Config>(name: &[u8]) -> Result<NameHash, &'static str> {
	let expiry = frame_system::Pallet::<T>::block_number() + (BLOCKS_PER_YEAR * 10).into();
	let pricing = PricingModel::Dynamic {
		base_3: 1000,
		base_4: 500,
		base_5_plus: 100,
		start_premium: 10_000,
	};

	NamingService::<T>::register_root_domain(
		RawOrigin::Root.into(),
		name.to_vec(),
		expiry,
		Permission::Everyone,
		pricing,
		vec![],
	)?;

	Ok(namehash::namehash(name))
}

fn setup_subdomain<T: Config>(
	parent: NameHash,
	label: &[u8],
	owner: &T::AccountId,
	expiry_offset: BlockNumberFor<T>,
) -> Result<NameHash, &'static str> {
	// Create a deterministic salt using the hasher
	let salt = T::Hashing::hash_of(&42u64);
	let commitment = T::Hashing::hash_of(&(owner.clone(), label.to_vec(), parent, salt));

	// Commit phase
	NamingService::<T>::register_sub_domain_commit(
		RawOrigin::Signed(owner.clone()).into(),
		commitment,
	)?;

	// Reveal phase
	let expiry = frame_system::Pallet::<T>::block_number() + expiry_offset;
	NamingService::<T>::register_sub_domain_reveal(
		RawOrigin::Signed(owner.clone()).into(),
		label.to_vec(),
		parent,
		expiry,
		Permission::Everyone,
		PricingModel::Fixed { fee: 0 },
		salt,
	)?;

	Ok(Pallet::<T>::child_hash(parent, label))
}

benchmarks! {
	// Benchmark register_root_domain
	register_root_domain {
		let n in 3 .. MAX_NAME_LENGTH as u32;
		let o in 0 .. MAX_OPERATORS as u32;

		let name = create_test_name(n as usize);
		let name_hash = namehash::namehash(&name);
		let expiry = frame_system::Pallet::<T>::block_number() + (BLOCKS_PER_YEAR * 2).into();

		// Create operators list
		let mut operators = vec![];
		for i in 0..o {
			operators.push(create_funded_account::<T>("operator", i));
		}

		// Worst case: domain exists but is expired
		// First register it with short expiry
		let short_expiry = frame_system::Pallet::<T>::block_number() + 100u32.into();
		let _ = NamingService::<T>::register_root_domain(
			RawOrigin::Root.into(),
			name.clone(),
			short_expiry,
			Permission::Everyone,
			PricingModel::Fixed { fee: 0 },
			vec![],
		);

		// Advance past expiry + grace period
		frame_system::Pallet::<T>::set_block_number(
			short_expiry + (RENEWAL_GRACE_PERIOD + 1).into()
		);

	}: _(RawOrigin::Root, name.clone(), expiry, Permission::Permissioned(BoundedVec::truncate_from(operators.clone())), PricingModel::Dynamic { base_3: 100, base_4: 50, base_5_plus: 10, start_premium: 1000 }, operators)
	verify {
		assert!(Roots::<T>::contains_key(&name_hash));
		let root = Roots::<T>::get(&name_hash).unwrap();
		assert_eq!(root.expiry, expiry);
	}

	// Benchmark register_sub_domain_commit
	register_sub_domain_commit {
		let caller = create_funded_account::<T>("caller", 0);
		let commitment = T::Hashing::hash_of(&(caller.clone(), vec![1, 2, 3]));

	}: _(RawOrigin::Signed(caller.clone()), commitment)
	verify {
		assert!(Commitments::<T>::contains_key(&commitment));
	}

	// Benchmark register_sub_domain_reveal
	register_sub_domain_reveal {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let salt = T::Hashing::hash_of(&42u64);
		let commitment = T::Hashing::hash_of(&(caller.clone(), label.clone(), parent, salt));

		// Setup commitment
		NamingService::<T>::register_sub_domain_commit(
			RawOrigin::Signed(caller.clone()).into(),
			commitment,
		)?;

		// Worst case: test with dynamic pricing which involves more computation
		// We don't need to test expired domain cleanup as that's a separate code path
		// The main computational cost is in the pricing calculation

		let new_expiry = frame_system::Pallet::<T>::block_number() + (BLOCKS_PER_YEAR * 2).into();
		let pricing = PricingModel::Dynamic {
			base_3: 1000,
			base_4: 500,
			base_5_plus: 100,
			start_premium: 10_000,
		};

	}: _(RawOrigin::Signed(caller.clone()), label.clone(), parent, new_expiry, Permission::Everyone, pricing.clone(), salt)
	verify {
		let full_hash = Pallet::<T>::child_hash(parent, &label);
		assert!(Domains::<T>::contains_key(&full_hash));
		let domain = Domains::<T>::get(&full_hash).unwrap();
		assert_eq!(domain.owner, caller);
	}

	// Benchmark update_root_expiry
	update_root_expiry {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let name = create_test_name(n as usize);
		let name_hash = setup_root_domain::<T>(&name)?;

		let additional_blocks = (BLOCKS_PER_YEAR * 2).into();

	}: _(RawOrigin::Root, name, additional_blocks)
	verify {
		let root = Roots::<T>::get(&name_hash).unwrap();
		// Verify expiry was extended
		assert!(root.expiry > frame_system::Pallet::<T>::block_number());
	}

	// Benchmark update_permissions
	update_permissions {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

		let new_permission = Permission::Permissioned(vec![caller.clone()].try_into().unwrap());

	}: _(RawOrigin::Signed(caller), full_name, new_permission.clone())
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert_eq!(domain.sub_domain_permission, new_permission);
	}

	// Benchmark update_pricing
	update_pricing {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

		let new_pricing = PricingModel::Dynamic {
			base_3: 1000,
			base_4: 500,
			base_5_plus: 100,
			start_premium: 10_000,
		};

	}: _(RawOrigin::Signed(caller), full_name, new_pricing.clone())
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert_eq!(domain.pricing, new_pricing);
	}

	// Benchmark transfer_ownership
	transfer_ownership {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let new_owner = create_funded_account::<T>("new_owner", 1);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Ensure reverse map is set for worst case
		ReverseMap::<T>::insert(&caller, &domain_hash);

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

	}: _(RawOrigin::Signed(caller.clone()), full_name, new_owner.clone())
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert_eq!(domain.owner, new_owner);
		assert_eq!(ReverseMap::<T>::get(&new_owner), Some(domain_hash));
		assert_eq!(ReverseMap::<T>::get(&caller), None);
	}

	// Benchmark set_address_record
	set_address_record {
		let n in 3 .. MAX_NAME_LENGTH as u32;
		let a in 0 .. (MAX_NETWORKS - 1) as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Fill address map to near capacity for worst case
		Domains::<T>::try_mutate(&domain_hash, |maybe_domain| -> Result<(), &'static str> {
			let domain = maybe_domain.as_mut().ok_or("Domain not found")?;
			for i in 0..a {
				let network = match i % 4 {
					0 => Network::Ethereum,
					1 => Network::Bitcoin,
					2 => Network::BSC,
					_ => Network::TRON,
				};
				let addr = create_funded_account::<T>("address", i);
				domain.resolver.addresses.try_insert(network, addr).map_err(|_| "Failed to insert")?;
			}
			Ok(())
		})?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

	}: _(RawOrigin::Signed(caller.clone()), full_name, Network::Ethereum, caller.clone())
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert!(domain.resolver.addresses.contains_key(&Network::Ethereum));
	}

	// Benchmark set_content_hash
	set_content_hash {
		let n in 3 .. MAX_NAME_LENGTH as u32;
		let h in 1 .. MAX_HASH_SIZE as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

		let hash = vec![0u8; h as usize];

	}: _(RawOrigin::Signed(caller), full_name, hash.clone())
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert!(domain.resolver.content_hash.is_some());
		assert_eq!(domain.resolver.content_hash.unwrap().len(), h as usize);
	}

	// Benchmark set_text_record
	set_text_record {
		let n in 3 .. MAX_NAME_LENGTH as u32;
		let t in 0 .. (MAX_TEXT_RECORDS - 1) as u32;
		let k in 1 .. MAX_TEXT_KEY as u32;
		let v in 1 .. MAX_TEXT_VAL as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Fill text records to near capacity for worst case
		Domains::<T>::try_mutate(&domain_hash, |maybe_domain| -> Result<(), &'static str> {
			let domain = maybe_domain.as_mut().ok_or("Domain not found")?;
			for i in 0..t {
				let key = vec![b'k'; (i % MAX_TEXT_KEY + 1) as usize];
				let val = vec![b'v'; (i % MAX_TEXT_VAL + 1) as usize];
				domain.resolver.texts.try_insert(
					key.try_into().unwrap(),
					val.try_into().unwrap()
				).map_err(|_| "Failed to insert")?;
			}
			Ok(())
		})?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

		let key = vec![b'x'; k as usize];
		let value = vec![b'y'; v as usize];

	}: _(RawOrigin::Signed(caller), full_name, key.clone(), value.clone())
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert!(domain.resolver.texts.contains_key(&key.clone().try_into().unwrap()));
	}

	// Benchmark clear_record - Address variant
	clear_record_address {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Set an address record first
		Domains::<T>::try_mutate(&domain_hash, |maybe_domain| -> Result<(), &'static str> {
			let domain = maybe_domain.as_mut().ok_or("Domain not found")?;
			domain.resolver.addresses.try_insert(Network::Ethereum, caller.clone()).map_err(|_| "Failed to insert")?;
			Ok(())
		})?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

	}: clear_record(RawOrigin::Signed(caller), full_name, RecordKey::Address(Network::Ethereum))
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert!(!domain.resolver.addresses.contains_key(&Network::Ethereum));
	}

	// Benchmark clear_record - ContentHash variant
	clear_record_content_hash {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		// Set content hash first
		Domains::<T>::try_mutate(&domain_hash, |maybe_domain| -> Result<(), &'static str> {
			let domain = maybe_domain.as_mut().ok_or("Domain not found")?;
			domain.resolver.content_hash = Some(vec![1u8; 32].try_into().unwrap());
			Ok(())
		})?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

	}: clear_record(RawOrigin::Signed(caller), full_name, RecordKey::ContentHash)
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert!(domain.resolver.content_hash.is_none());
	}

	// Benchmark clear_record - Text variant
	clear_record_text {
		let n in 3 .. MAX_NAME_LENGTH as u32;
		let k in 1 .. MAX_TEXT_KEY as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		let parent = setup_root_domain::<T>(&root_name)?;

		let label = create_test_name(n as usize);
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, (BLOCKS_PER_YEAR * 2).into())?;

		let key = vec![b'k'; k as usize];

		// Set text record first
		Domains::<T>::try_mutate(&domain_hash, |maybe_domain| -> Result<(), &'static str> {
			let domain = maybe_domain.as_mut().ok_or("Domain not found")?;
			domain.resolver.texts.try_insert(
				key.clone().try_into().unwrap(),
				vec![b'v'; 10].try_into().unwrap()
			).map_err(|_| "Failed to insert")?;
			Ok(())
		})?;

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

	}: clear_record(RawOrigin::Signed(caller), full_name, RecordKey::Text(key.clone().try_into().unwrap()))
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		assert!(!domain.resolver.texts.contains_key(&key.try_into().unwrap()));
	}

	// Benchmark renew_domain
	renew_domain {
		let n in 3 .. MAX_NAME_LENGTH as u32;

		let caller = create_funded_account::<T>("caller", 0);
		let root_name = b"eth".to_vec();
		// Register root domain with a short expiry to force the clamp path in renew
		let short_root_expiry = (BLOCKS_PER_YEAR / 2).into();
		let dynamic_pricing = PricingModel::Dynamic {
			base_3: 1000,
			base_4: 500,
			base_5_plus: 100,
			start_premium: 10_000,
		};
		NamingService::<T>::register_root_domain(
			RawOrigin::Root.into(),
			root_name.clone(),
			short_root_expiry,
			Permission::Everyone,
			dynamic_pricing.clone(),
			vec![],
		)?;
		let parent = namehash::namehash(&root_name);

		let label = create_test_name(n as usize);

		// Setup subdomain with short expiry to enable renewal
		let short_expiry = (BLOCKS_PER_YEAR / 2).into();
		let domain_hash = setup_subdomain::<T>(parent, &label, &caller, short_expiry)?;

		// Worst case: we're close to expiry but still within renewal window
		// This tests the renewal logic without going outside the allowed window
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		let near_expiry = domain.expiry - 100u32.into();

		// Set block number to just before expiry (still within renewal window)
		frame_system::Pallet::<T>::set_block_number(near_expiry);

		// Create full name for the call
		let mut full_name = label.clone();
		full_name.push(b'.');
		full_name.extend_from_slice(&root_name);

		let additional_blocks = (BLOCKS_PER_YEAR * 2).into();

	}: _(RawOrigin::Signed(caller), full_name, additional_blocks)
	verify {
		let domain = Domains::<T>::get(&domain_hash).unwrap();
		// Verify expiry was extended
		assert!(domain.expiry > near_expiry);
	}

	impl_benchmark_test_suite!(NamingService, crate::mock::new_test_ext(), crate::mock::Test);
}
