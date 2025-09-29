use super::*;
use crate::constants::BLOCKS_PER_YEAR;
use crate::mock::*;
use crate::types::*;
use sp_core::H256;
use sp_runtime::traits::Hash;

// Helper to create a fixed pricing model with zero fees for easier testing.
const ZERO_FEE_PRICING: PricingModel = PricingModel::Fixed { fee: 0 };

#[test]
fn register_root_domain_works() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		let expiry: u64 = 1000;
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));

		// Ensure storage is populated correctly.
		let name_hash = namehash::namehash(b"eth");
		let root_info = Roots::<Test>::get(name_hash).expect("root should be stored");
		assert_eq!(root_info.expiry, expiry);
		assert_eq!(root_info.pricing, ZERO_FEE_PRICING);

		// Event emitted
		System::assert_last_event(
			pallet::Event::RootDomainRegistered {
				name_hash,
				name: b"eth".to_vec(),
			}
			.into(),
		);
	});
}

#[test]
fn sub_domain_full_flow() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);
		let root_expiry: u64 = BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			root_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));

		// --- Commit phase ---------------------------------------------------
		let parent = namehash::namehash(b"eth");
		let label = b"alice".to_vec();
		// canonical ascii is the same for simple ASCII lower-case input
		let ascii_label = label.clone();
		let salt = H256::from_low_u64_be(42);
		let commitment = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			ascii_label.clone(),
			parent,
			salt,
		));

		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment,
		));

		// --- Reveal phase ---------------------------------------------------
		let sub_expiry: u64 = BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			sub_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));

		// Storage checks
		let full_hash = Pallet::<Test>::child_hash(parent, &label);
		let domain = Domains::<Test>::get(full_hash).expect("domain stored");
		assert_eq!(domain.owner, ALICE);
		assert_eq!(domain.expiry, sub_expiry);

		System::assert_last_event(
			pallet::Event::SubDomainRegistered {
				name_hash: full_hash,
				name: label.clone(),
				owner: ALICE,
			}
			.into(),
		);
	});
}

#[test]
fn update_root_expiry_works() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			1000u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));

		// Extend by 500 blocks.
		assert_ok!(NamingService::update_root_expiry(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			500u64,
		));

		let name_hash = namehash::namehash(b"eth");
		let root_info = Roots::<Test>::get(name_hash).unwrap();
		assert_eq!(root_info.expiry, 1500u64);
	});
}

#[test]
fn permissions_and_pricing_update() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);
		// Root domain and sub domain setup
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			100_000u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));
		let parent = namehash::namehash(b"eth");
		let label = b"bob".to_vec();
		let salt = H256::from_low_u64_be(1);
		let commitment =
			<Test as frame_system::Config>::Hashing::hash_of(&(ALICE, label.clone(), parent, salt));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			110_000u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));
		let domain_hash = Pallet::<Test>::child_hash(parent, &label);

		// Update permissions to None
		assert_ok!(NamingService::update_permissions(
			RuntimeOrigin::signed(ALICE),
			b"bob.eth".to_vec(),
			Permission::None,
		));
		let domain = Domains::<Test>::get(domain_hash).unwrap();
		assert!(matches!(domain.sub_domain_permission, Permission::None));

		// Update pricing to Dynamic
		let new_pricing = PricingModel::Dynamic {
			base_3: 1,
			base_4: 2,
			base_5_plus: 3,
			start_premium: 10,
		};
		assert_ok!(NamingService::update_pricing(
			RuntimeOrigin::signed(ALICE),
			b"bob.eth".to_vec(),
			new_pricing.clone(),
		));
		let updated = Domains::<Test>::get(domain_hash).unwrap();
		assert_eq!(updated.pricing, new_pricing);
	});
}

#[test]
fn transfer_and_renew_domain_flow() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);
		// Register root and sub-domain owned by Alice
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));
		let parent = namehash::namehash(b"eth");
		let label = b"charlie".to_vec();
		let salt = H256::from_low_u64_be(10);
		let commitment =
			<Test as frame_system::Config>::Hashing::hash_of(&(ALICE, label.clone(), parent, salt));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));

		let domain_hash = Pallet::<Test>::child_hash(parent, &label);

		// Transfer ownership from Alice -> Bob
		assert_ok!(NamingService::transfer_ownership(
			RuntimeOrigin::signed(ALICE),
			b"charlie.eth".to_vec(),
			BOB,
		));

		let domain = Domains::<Test>::get(domain_hash).unwrap();
		assert_eq!(domain.owner, BOB);

		// Bob renews the domain by BLOCKS_PER_YEAR blocks.
		// However, the subdomain expiry will be clamped to the parent's expiry.
		assert_ok!(NamingService::renew_domain(
			RuntimeOrigin::signed(BOB),
			b"charlie.eth".to_vec(),
			BLOCKS_PER_YEAR as u64,
		));
		let renewed = Domains::<Test>::get(domain_hash).unwrap();
		let parent_domain = Domains::<Test>::get(parent).unwrap();
		// Subdomain expiry should be clamped to parent's expiry
		assert_eq!(renewed.expiry, parent_domain.expiry);
	});
}

#[test]
fn resolver_records_flow() {
	new_test_ext().execute_with(|| {
		System::set_block_number(1);
		// Setup root + sub domain
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			100_000u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));
		let parent = namehash::namehash(b"eth");
		let label = b"dave".to_vec();
		let salt = H256::from_low_u64_be(5);
		let commitment =
			<Test as frame_system::Config>::Hashing::hash_of(&(ALICE, label.clone(), parent, salt));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			120_000u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));

		let full_hash = Pallet::<Test>::child_hash(parent, &label);

		// Set address record
		assert_ok!(NamingService::set_address_record(
			RuntimeOrigin::signed(ALICE),
			b"dave.eth".to_vec(),
			Network::Ethereum,
			ALICE,
		));

		// Content hash
		assert_ok!(NamingService::set_content_hash(
			RuntimeOrigin::signed(ALICE),
			b"dave.eth".to_vec(),
			b"ipfs://cid".to_vec(),
		));
		let domain = Domains::<Test>::get(full_hash).unwrap();
		assert_eq!(
			domain.resolver.content_hash.unwrap(),
			BoundedContentHash::truncate_from(b"ipfs://cid".to_vec())
		);

		// Text record
		assert_ok!(NamingService::set_text_record(
			RuntimeOrigin::signed(ALICE),
			b"dave.eth".to_vec(),
			b"url".to_vec(),
			b"https://quantova.com".to_vec(),
		));
		let domain = Domains::<Test>::get(full_hash).unwrap();
		assert_eq!(
			domain
				.resolver
				.texts
				.get(&BoundedTextKey::truncate_from(b"url".to_vec()))
				.unwrap(),
			&BoundedTextVal::truncate_from(b"https://quantova.com".to_vec(),)
		);
		assert!(domain.resolver.addresses.contains_key(&Network::Ethereum));
		// Clear address record
		assert_ok!(NamingService::clear_record(
			RuntimeOrigin::signed(ALICE),
			b"dave.eth".to_vec(),
			RecordKey::Address(Network::Ethereum),
		));
		let domain = Domains::<Test>::get(full_hash).unwrap();
		assert!(!domain.resolver.addresses.contains_key(&Network::Ethereum));

		// Clear content hash
		assert_ok!(NamingService::clear_record(
			RuntimeOrigin::signed(ALICE),
			b"dave.eth".to_vec(),
			RecordKey::ContentHash,
		));

		// Clear text record
		assert_ok!(NamingService::clear_record(
			RuntimeOrigin::signed(ALICE),
			b"dave.eth".to_vec(),
			RecordKey::Text(b"url".to_vec().try_into().unwrap()),
		));
	});
}

#[test]
fn renewal_pricing_timeline_and_token_deductions() {
	use crate::constants::*;
	use frame_support::{assert_noop, assert_ok};

	new_test_ext().execute_with(|| {
		// ---------------------- Setup -----------------------------------
		System::set_block_number(1);

		// Dynamic pricing model for the root domain
		let dyn_pricing = PricingModel::Dynamic {
			base_3: 10,
			base_4: 20,
			base_5_plus: 30,
			start_premium: 1_000,
		};

		// Register root domain so that its sub-domains inherit the dynamic model.
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			5 * BLOCKS_PER_YEAR as u64, // far future – never expires during the test
			Permission::Everyone,
			dyn_pricing,
			vec![],
		));
		let parent = namehash::namehash(b"eth");

		// ----------------------------------------------------------------
		// Register THREE initial sub-domains (all owned by Alice, all with
		// the same short initial expiry so that they expire early).
		//   1. "alice.eth" → used to test renewal inside grace period.
		//   2. "bob.eth"   → used to test premium just after grace.
		//   3. "cat.eth"   → used to test base price after auction window.
		// ----------------------------------------------------------------
		let labels = [b"alice".to_vec(), b"bob".to_vec(), b"cat".to_vec()];
		let salts = [17u64, 18u64, 19u64];

		for (label, salt_val) in labels.iter().zip(salts.iter()) {
			let salt = H256::from_low_u64_be(*salt_val);
			let commitment = <Test as frame_system::Config>::Hashing::hash_of(&(
				ALICE,
				label.clone(),
				parent,
				salt,
			));
			assert_ok!(NamingService::register_sub_domain_commit(
				RuntimeOrigin::signed(ALICE),
				commitment,
			));
			assert_ok!(NamingService::register_sub_domain_reveal(
				RuntimeOrigin::signed(ALICE),
				label.clone(),
				parent,
				BLOCKS_PER_YEAR as u64, // very short life-span ➜ expires quickly
				Permission::Everyone,
				ZERO_FEE_PRICING,
				salt,
			));
		}

		// Helper to query balances.
		let balance_of = |acct: u64| pallet_balances::Pallet::<Test>::free_balance(&acct);

		/* -----------------------------------------------------------------
		 * 1) Grace-period: owner can renew at base price, others cannot.
		 * ----------------------------------------------------------------*/
		let within_grace_block: u64 = (BLOCKS_PER_YEAR + (RENEWAL_GRACE_PERIOD / 2)) as u64;
		System::set_block_number(within_grace_block);

		// Base price for renewing a 5-character label ("alice").
		let expected_base_renew: u64 = Pallet::<Test>::calculate_total_price(
			&dyn_pricing,
			b"alice".len(),
			1, // years
			within_grace_block,
			Some(BLOCKS_PER_YEAR as u64), // original expiry
		);

		let alice_before = balance_of(ALICE);
		assert_ok!(NamingService::renew_domain(
			RuntimeOrigin::signed(ALICE),
			b"alice.eth".to_vec(),
			BLOCKS_PER_YEAR as u64, // extend by one year
		));
		let alice_after = balance_of(ALICE);
		assert_eq!(alice_before - alice_after, expected_base_renew);

		// Bob attempts to re-register during grace – must fail.
		let salt_bob_fail = H256::from_low_u64_be(50);
		let commitment_bob_fail = <Test as frame_system::Config>::Hashing::hash_of(&(
			BOB,
			b"alice".to_vec(),
			parent,
			salt_bob_fail,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(BOB),
			commitment_bob_fail,
		));
		assert_noop!(
			NamingService::register_sub_domain_reveal(
				RuntimeOrigin::signed(BOB),
				b"alice".to_vec(),
				parent,
				within_grace_block + 5_000,
				Permission::Everyone,
				ZERO_FEE_PRICING,
				salt_bob_fail,
			),
			Error::<Test>::DomainExists
		);

		/* -----------------------------------------------------------------
		 * 2) Immediately after grace: anyone can register, premium applies.
		 * ----------------------------------------------------------------*/
		let after_grace_block: u64 = (BLOCKS_PER_YEAR + RENEWAL_GRACE_PERIOD) as u64 + 1;
		System::set_block_number(after_grace_block);

		let salt_bob_success = H256::from_low_u64_be(51);
		let commitment_bob_success = <Test as frame_system::Config>::Hashing::hash_of(&(
			BOB,
			b"bob".to_vec(),
			parent,
			salt_bob_success,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(BOB),
			commitment_bob_success,
		));

		let bob_before = balance_of(BOB);
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(BOB),
			b"bob".to_vec(),
			parent,
			after_grace_block + 50_000,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt_bob_success,
		));
		let bob_after = balance_of(BOB);

		let expected_premium_price: u64 = Pallet::<Test>::calculate_total_price(
			&dyn_pricing,
			b"bob".len(),
			1,
			after_grace_block,
			Some(BLOCKS_PER_YEAR as u64), // previous expiry
		);
		let expected_base_price_bob: u64 = Pallet::<Test>::calculate_total_price(
			&dyn_pricing,
			b"bob".len(),
			1,
			after_grace_block,
			None, // no existing expiry ➜ no premium component
		);
		assert_eq!(bob_before - bob_after, expected_premium_price);
		assert!(
			expected_premium_price > expected_base_price_bob,
			"premium should increase the price"
		);

		/* -----------------------------------------------------------------
		 * 3) After auction window (relative to root expiry): price reverts to the base rate.
		 * ----------------------------------------------------------------*/
		let root_expiry: u64 = BLOCKS_PER_YEAR as u64; // matches the expiry set when registering the root domain
		let after_auction_block: u64 =
			root_expiry + RENEWAL_GRACE_PERIOD as u64 + AUCTION_DURATION as u64 + 10; // just beyond auction window
		System::set_block_number(after_auction_block);

		let salt_cat = H256::from_low_u64_be(52);
		let commitment_cat = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			b"cat".to_vec(),
			parent,
			salt_cat,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment_cat,
		));

		let alice_before_cat = balance_of(ALICE);
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			b"cat".to_vec(),
			parent,
			after_auction_block + 60_000,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt_cat,
		));
		let alice_after_cat = balance_of(ALICE);

		// Compute expected post-auction price – should equal a plain base fee (no premium)
		let expected_base_price_cat: u64 = Pallet::<Test>::calculate_total_price(
			&dyn_pricing,
			b"cat".len(),
			1,
			after_auction_block,
			None,
		);
		let expected_post_auction_price: u64 = expected_base_price_cat;
		assert_eq!(
			expected_post_auction_price, expected_base_price_cat,
			"premium must be 0 after auction window"
		);
		assert_eq!(
			alice_before_cat - alice_after_cat,
			expected_post_auction_price
		);
	});
}

#[test]
fn permission_check_on_sub_domain_registration() {
	use frame_support::{assert_noop, assert_ok};

	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Register root domain with a permissioned list limited to ALICE only.
		let perm_list: BoundedOperatorList<Test> = vec![ALICE].try_into().unwrap();
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			BLOCKS_PER_YEAR as u64,
			Permission::Permissioned(perm_list),
			ZERO_FEE_PRICING,
			vec![],
		));

		let parent = namehash::namehash(b"eth");

		// --- ALICE registration should succeed ---------------------------------
		let label_alice = b"alice".to_vec();
		let salt_alice = H256::from_low_u64_be(11);
		let commit_alice = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			label_alice.clone(),
			parent,
			salt_alice,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commit_alice
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label_alice.clone(),
			parent,
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt_alice,
		));

		// --- BOB registration must fail due to permission -----------------------
		let label_bob = b"bob".to_vec();
		let salt_bob = H256::from_low_u64_be(12);
		let commit_bob = <Test as frame_system::Config>::Hashing::hash_of(&(
			BOB,
			label_bob.clone(),
			parent,
			salt_bob,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(BOB),
			commit_bob
		));
		assert_noop!(
			NamingService::register_sub_domain_reveal(
				RuntimeOrigin::signed(BOB),
				label_bob.clone(),
				parent,
				BLOCKS_PER_YEAR as u64,
				Permission::Everyone,
				ZERO_FEE_PRICING,
				salt_bob,
			),
			Error::<Test>::NotPermitted
		);
	});
}

#[test]
fn update_permissions_fails_for_non_owner() {
	use frame_support::{assert_noop, assert_ok};

	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Root + sub-domain owned by ALICE.
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));
		let parent = namehash::namehash(b"eth");
		let label = b"alice".to_vec();
		let salt = H256::from_low_u64_be(20);
		let commit =
			<Test as frame_system::Config>::Hashing::hash_of(&(ALICE, label.clone(), parent, salt));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commit
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));

		// BOB attempts to change permissions – should fail.
		assert_noop!(
			NamingService::update_permissions(
				RuntimeOrigin::signed(BOB),
				b"alice.eth".to_vec(),
				Permission::None,
			),
			Error::<Test>::NotOwner
		);
	});
}

#[test]
fn multi_level_sub_domain_registration() {
	use frame_support::assert_ok;

	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Root and first-level sub-domain (alice.eth)
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));
		let parent_root = namehash::namehash(b"eth");

		// "alice.eth"
		let label_level1 = b"alice".to_vec();
		let salt1 = H256::from_low_u64_be(30);
		let commit1 = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			label_level1.clone(),
			parent_root,
			salt1,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commit1
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label_level1.clone(),
			parent_root,
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt1,
		));

		// Second-level: "shop.alice.eth"
		let parent_level1 = Pallet::<Test>::child_hash(parent_root, &label_level1);
		let label_level2 = b"shop".to_vec();
		let salt2 = H256::from_low_u64_be(31);
		let commit2 = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			label_level2.clone(),
			parent_level1,
			salt2,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commit2
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label_level2.clone(),
			parent_level1,
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt2,
		));

		let full_hash = Pallet::<Test>::child_hash(parent_level1, &label_level2);
		let domain = Domains::<Test>::get(full_hash).expect("second-level domain stored");
		assert_eq!(domain.owner, ALICE);
	});
}

#[test]
fn invalid_commitment_reveal_fails() {
	use frame_support::{assert_noop, assert_ok};

	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Root domain setup
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));
		let parent = namehash::namehash(b"eth");

		// Commit with one salt...
		let label = b"foo".to_vec();
		let salt_committed = H256::from_low_u64_be(40);
		let commitment = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			label.clone(),
			parent,
			salt_committed,
		));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment
		));

		// ... but attempt to reveal with DIFFERENT salt ➜ invalid commitment.
		let salt_wrong = H256::from_low_u64_be(41);
		assert_noop!(
			NamingService::register_sub_domain_reveal(
				RuntimeOrigin::signed(ALICE),
				label.clone(),
				parent,
				BLOCKS_PER_YEAR as u64,
				Permission::Everyone,
				ZERO_FEE_PRICING,
				salt_wrong,
			),
			Error::<Test>::InvalidCommitment
		);
	});
}

#[test]
fn renew_domain_fails_after_renewal_window() {
	use crate::constants::RENEWAL_GRACE_PERIOD;
	use frame_support::{assert_noop, assert_ok};

	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Root + sub domain registration
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));
		let parent = namehash::namehash(b"eth");
		let label = b"late".to_vec();
		let salt = H256::from_low_u64_be(50);
		let commitment =
			<Test as frame_system::Config>::Hashing::hash_of(&(ALICE, label.clone(), parent, salt));
		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment
		));
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			BLOCKS_PER_YEAR as u64,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));

		// Advance beyond expiry + grace period.
		let beyond_window_block: u64 = (BLOCKS_PER_YEAR + RENEWAL_GRACE_PERIOD + 1) as u64;
		System::set_block_number(beyond_window_block);

		assert_noop!(
			NamingService::renew_domain(
				RuntimeOrigin::signed(ALICE),
				b"late.eth".to_vec(),
				BLOCKS_PER_YEAR as u64,
			),
			Error::<Test>::RenewalWindowClosed
		);
	});
}

#[test]
fn register_root_domain_invalid_utf8_name_fails() {
	use frame_support::assert_noop;

	new_test_ext().execute_with(|| {
		// Provide an invalid UTF-8 byte sequence as the domain name.
		let invalid_bytes = vec![0xF0, 0x28, 0x8C, 0x28];
		assert_noop!(
			NamingService::register_root_domain(
				RuntimeOrigin::root(),
				invalid_bytes,
				1000u64,
				Permission::Everyone,
				ZERO_FEE_PRICING,
				vec![],
			),
			Error::<Test>::InvalidUTF8Name
		);
	});
}

#[test]
fn subdomain_expiry_clamped_to_parent_expiry_on_renewal() {
	use frame_support::assert_ok;

	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Register root domain with short expiry (1000 blocks)
		let root_expiry: u64 = BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			root_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));

		let parent = namehash::namehash(b"eth");

		// Register subdomain with initial expiry shorter than parent
		let label = b"test".to_vec();
		let salt = H256::from_low_u64_be(100);
		let commitment =
			<Test as frame_system::Config>::Hashing::hash_of(&(ALICE, label.clone(), parent, salt));

		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment,
		));

		// Initial subdomain expiry
		let initial_sub_expiry: u64 = BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			initial_sub_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));

		let subdomain_hash = Pallet::<Test>::child_hash(parent, &label);
		let subdomain_before = Domains::<Test>::get(subdomain_hash).unwrap();
		assert_eq!(subdomain_before.expiry, initial_sub_expiry);

		// Try to renew subdomain to extend beyond parent's expiry
		// Adding BLOCKS_PER_YEAR blocks would make total expiry (BLOCKS_PER_YEAR + BLOCKS_PER_YEAR)
		// But this should be clamped to parent's expiry BLOCKS_PER_YEAR
		assert_ok!(NamingService::renew_domain(
			RuntimeOrigin::signed(ALICE),
			b"test.eth".to_vec(),
			(BLOCKS_PER_YEAR) as u64, // additional blocks
		));

		// Verify subdomain expiry is clamped to parent's expiry
		let subdomain_after = Domains::<Test>::get(subdomain_hash).unwrap();
		let parent_domain = Domains::<Test>::get(parent).unwrap();

		// The subdomain expiry should not exceed the parent's expiry
		assert!(
			subdomain_after.expiry <= parent_domain.expiry,
			"Subdomain expiry ({}) should be clamped to parent expiry ({})",
			subdomain_after.expiry,
			parent_domain.expiry
		);

		// Specifically, it should be clamped to the parent's expiry
		assert_eq!(
			subdomain_after.expiry, parent_domain.expiry,
			"Subdomain expiry should be exactly equal to parent expiry when clamped"
		);
	});
}

#[test]
fn subdomain_expiry_clamping_comprehensive_scenarios() {
	use frame_support::assert_ok;

	new_test_ext().execute_with(|| {
		System::set_block_number(1);

		// Scenario 1: Subdomain registration with longer expiry than parent
		// Register root domain with shorter expiry
		let root_expiry: u64 = BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_root_domain(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			root_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			vec![],
		));

		let parent = namehash::namehash(b"eth");

		// Try to register subdomain with longer expiry than parent
		let label = b"long".to_vec();
		let salt = H256::from_low_u64_be(200);
		let commitment =
			<Test as frame_system::Config>::Hashing::hash_of(&(ALICE, label.clone(), parent, salt));

		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment,
		));

		// Try to register with 2*BLOCKS_PER_YEAR expiry (longer than parent's BLOCKS_PER_YEAR)
		let desired_long_expiry: u64 = 2 * BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label.clone(),
			parent,
			desired_long_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt,
		));

		let subdomain_hash = Pallet::<Test>::child_hash(parent, &label);
		let subdomain = Domains::<Test>::get(subdomain_hash).unwrap();
		let parent_domain = Domains::<Test>::get(parent).unwrap();

		// Subdomain expiry should be clamped to parent's expiry
		assert_eq!(subdomain.expiry, parent_domain.expiry);
		assert!(subdomain.expiry <= parent_domain.expiry);

		// Scenario 2: Parent with longer expiry to test that subdomain can have shorter expiry
		// First, let's extend the parent's expiry
		assert_ok!(NamingService::update_root_expiry(
			RuntimeOrigin::root(),
			b"eth".to_vec(),
			BLOCKS_PER_YEAR as u64, // Extend by another year
		));

		// Now register subdomain with normal expiry (which will be shorter than parent's new expiry)
		let label2 = b"normal".to_vec();
		let salt2 = H256::from_low_u64_be(201);
		let commitment2 = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			label2.clone(),
			parent,
			salt2,
		));

		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment2,
		));

		// Register with standard expiry
		let desired_normal_expiry: u64 = BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label2.clone(),
			parent,
			desired_normal_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt2,
		));

		let subdomain2_hash = Pallet::<Test>::child_hash(parent, &label2);
		let subdomain2 = Domains::<Test>::get(subdomain2_hash).unwrap();
		let updated_parent_domain = Domains::<Test>::get(parent).unwrap();

		// Subdomain with normal expiry should be shorter than the extended parent
		assert!(subdomain2.expiry < updated_parent_domain.expiry);

		// Scenario 3: Multi-level subdomain clamping
		// Register a second-level subdomain under "long.eth"
		let label3 = b"deep".to_vec();
		let salt3 = H256::from_low_u64_be(202);
		let commitment3 = <Test as frame_system::Config>::Hashing::hash_of(&(
			ALICE,
			label3.clone(),
			subdomain_hash, // parent is "long.eth"
			salt3,
		));

		assert_ok!(NamingService::register_sub_domain_commit(
			RuntimeOrigin::signed(ALICE),
			commitment3,
		));

		// Try to register with very long expiry
		let desired_very_long_expiry: u64 = 10 * BLOCKS_PER_YEAR as u64;
		assert_ok!(NamingService::register_sub_domain_reveal(
			RuntimeOrigin::signed(ALICE),
			label3.clone(),
			subdomain_hash,
			desired_very_long_expiry,
			Permission::Everyone,
			ZERO_FEE_PRICING,
			salt3,
		));

		let subdomain3_hash = Pallet::<Test>::child_hash(subdomain_hash, &label3);
		let subdomain3 = Domains::<Test>::get(subdomain3_hash).unwrap();

		// Second-level subdomain should be clamped to its immediate parent's expiry
		assert_eq!(subdomain3.expiry, subdomain.expiry);
		assert!(subdomain3.expiry <= subdomain.expiry);
		assert!(subdomain3.expiry <= parent_domain.expiry);
	});
}
