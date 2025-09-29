#![cfg_attr(not(feature = "std"), no_std)]

pub use pallet::*;

pub mod constants;
#[cfg(test)]
mod mock;
mod namehash;
mod pricing;
#[cfg(test)]
mod tests;
pub mod types;
pub mod weights;
pub use weights::WeightInfo;

#[cfg(feature = "runtime-benchmarks")]
mod benchmarking;

#[frame_support::pallet]
pub mod pallet {
	use super::*;
	use crate::constants::*;
	use crate::namehash::namehash;
	use crate::types::*;
	use frame_support::pallet_prelude::*;
	use frame_support::traits::Currency;
	use frame_support::traits::{ExistenceRequirement, WithdrawReasons};
	use frame_support::{dispatch::DispatchResult, PalletId};
	use frame_system::pallet_prelude::*;
	use idna;
	use idna::AsciiDenyList;
	use scale_codec::alloc::string::ToString;
	use sp_core::H256;
	use sp_runtime::traits::{AccountIdConversion, Hash, Saturating};
	use sp_runtime::SaturatedConversion;
	use sp_std::vec::Vec;

	#[pallet::config]
	pub trait Config: frame_system::Config {
		/// Event type.
		type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;
		/// Currency for possible future fee transfers.
		type Currency: Currency<Self::AccountId>;
		/// Weight information for extrinsics in this pallet.
		type WeightInfo: WeightInfo;
	}

	/* ---------------------------------------------------------------------
	 * Storage
	 * ------------------------------------------------------------------*/
	#[pallet::storage]
	#[pallet::getter(fn roots)]
	pub type Roots<T: Config> = StorageMap<_, Blake2_128Concat, NameHash, RootInfo<T>>;

	#[pallet::storage]
	#[pallet::getter(fn domains)]
	pub type Domains<T: Config> = StorageMap<_, Blake2_128Concat, NameHash, RegistryDomain<T>>;

	#[pallet::storage]
	#[pallet::getter(fn reverse_map)]
	pub type ReverseMap<T: Config> = StorageMap<_, Blake2_128Concat, T::AccountId, NameHash>;

	/// Commitments used for commit-reveal sub-domain registration.
	#[pallet::storage]
	pub type Commitments<T: Config> =
		StorageMap<_, Blake2_128Concat, T::Hash, (T::AccountId, BlockNumberFor<T>)>;

	/* ---------------------------------------------------------------------
	 * Events & Errors
	 * ------------------------------------------------------------------*/
	#[pallet::event]
	#[pallet::generate_deposit(pub(super) fn deposit_event)]
	pub enum Event<T: Config> {
		RootDomainRegistered {
			name_hash: NameHash,
			name: Vec<u8>,
		},
		SubDomainCommitSubmitted {
			who: T::AccountId,
			commitment: T::Hash,
		},
		SubDomainRegistered {
			name_hash: NameHash,
			name: Vec<u8>,
			owner: T::AccountId,
		},
		PermissionsUpdated {
			name_hash: NameHash,
		},
		PricingUpdated {
			name_hash: NameHash,
		},
		OwnershipTransferred {
			name_hash: NameHash,
			new_owner: T::AccountId,
		},
		ReverseLookupSet {
			account: T::AccountId,
			name_hash: Option<NameHash>,
		},
		RecordUpdated {
			name_hash: NameHash,
			key: Vec<u8>,
		},
		RecordCleared {
			name_hash: NameHash,
			key: Vec<u8>,
		},
		/// Expiry updated for a domain (root or sub-domain)
		ExpiryUpdated {
			name_hash: NameHash,
			expiry: BlockNumberFor<T>,
		},
	}

	#[pallet::error]
	pub enum Error<T> {
		NameTooShort,
		NameTooLong,
		RootExists,
		DomainExists,
		UnknownParentDomain,
		NotPermitted,
		InvalidCommitment,
		CommitmentTooEarly,
		CommitmentExpired,
		UnknownDomain,
		NotOwner,
		RecordNotFound,
		InvalidUTF8Name,
		RenewalWindowClosed,
	}

	#[pallet::pallet]
	pub struct Pallet<T>(_);

	#[pallet::call]
	impl<T: Config> Pallet<T> {
		/// Register a new root domain. Only root origin allowed (on-chain governance).
		#[pallet::call_index(0)]
		#[pallet::weight(T::WeightInfo::register_root_domain(name.len() as u32, operators.len() as u32))]
		pub fn register_root_domain(
			origin: OriginFor<T>,
			name: Vec<u8>,
			expiry: BlockNumberFor<T>,
			sub_domain_permission: Permission<T>,
			pricing: PricingModel,
			operators: Vec<T::AccountId>,
		) -> DispatchResult {
			ensure_root(origin)?;

			let bounded_name: BoundedName = Self::validate_and_bounded_name(&name)?;
			let name_vec_for_event = bounded_name.clone().into_inner();
			let name_hash = Self::name_hash(&name)?;

			// Handle potential existing root entry
			if let Some(existing) = Roots::<T>::get(&name_hash) {
				// If still within active + grace window, disallow
				ensure!(Self::is_expired(existing.expiry), Error::<T>::RootExists);
			}

			let bounded_ops: BoundedOperatorList<T> = operators
				.clone()
				.try_into()
				.map_err(|_| Error::<T>::NameTooLong)?;

			Roots::<T>::insert(
				name_hash,
				RootInfo::<T> {
					name: bounded_name.clone(),
					expiry,
					sub_domain_permission: sub_domain_permission.clone(),
					pricing,
					operators: bounded_ops,
				},
			);

			Domains::<T>::insert(
				name_hash,
				RegistryDomain::<T> {
					name: bounded_name,
					owner: PalletId(*b"rootdomn").into_account_truncating(),
					resolver: ResolverInfo::<T>::default(),
					expiry,
					sub_domain_permission,
					pricing,
				},
			);

			// Emit canonical ASCII form in the event for consistency
			Self::deposit_event(Event::RootDomainRegistered {
				name_hash,
				name: name_vec_for_event,
			});
			Ok(())
		}

		/// First step of commit-reveal registration for sub domains.
		#[pallet::call_index(1)]
		#[pallet::weight(T::WeightInfo::register_sub_domain_commit())]
		pub fn register_sub_domain_commit(
			origin: OriginFor<T>,
			commitment: T::Hash,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			ensure!(
				!Commitments::<T>::contains_key(&commitment),
				Error::<T>::InvalidCommitment
			);
			let now = <frame_system::Pallet<T>>::block_number();
			Commitments::<T>::insert(&commitment, (who.clone(), now));
			Self::deposit_event(Event::SubDomainCommitSubmitted { who, commitment });
			Ok(())
		}

		/// Reveal and finalize sub-domain registration.
		#[allow(clippy::too_many_arguments)]
		#[pallet::call_index(2)]
		#[pallet::weight(T::WeightInfo::register_sub_domain_reveal(name.len() as u32))]
		pub fn register_sub_domain_reveal(
			origin: OriginFor<T>,
			name: Vec<u8>,
			parent: NameHash,
			expiry: BlockNumberFor<T>,
			sub_domain_permission: Permission<T>,
			pricing: PricingModel,
			salt: T::Hash,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;

			// Determine parent domain permissions, pricing, and expiry.
			let (parent_perm, parent_pricing, parent_expiry) =
				if let Some(domain) = Domains::<T>::get(&parent) {
					(
						domain.sub_domain_permission,
						domain.pricing.clone(),
						domain.expiry,
					)
				} else if let Some(root) = Roots::<T>::get(&parent) {
					(
						root.sub_domain_permission,
						root.pricing.clone(),
						root.expiry,
					)
				} else {
					return Err(Error::<T>::UnknownParentDomain.into());
				};

			// permission check
			ensure!(
				Self::is_permitted(&who, &parent_perm),
				Error::<T>::NotPermitted
			);

			// Normalise the provided sub-domain name first
			let ascii_name = Self::ascii_name(&name)?;
			// compute commitment hash using the canonical form
			let commitment = T::Hashing::hash_of(&(who.clone(), ascii_name.clone(), parent, salt));

			// fetch commitment entry
			let (committer, committed_at) =
				Commitments::<T>::get(&commitment).ok_or(Error::<T>::InvalidCommitment)?;
			ensure!(committer == who, Error::<T>::InvalidCommitment);

			let now = <frame_system::Pallet<T>>::block_number();
			let window: BlockNumberFor<T> = COMMITMENT_DURATION.into();
			// ensure it hasn't expired.
			if now > committed_at + window {
				Commitments::<T>::take(&commitment);
				return Err(Error::<T>::CommitmentExpired.into());
			}
			Commitments::<T>::take(&commitment); // Remove the used commitment
										// Validate new sub-domain
			let bounded_name: BoundedName = Self::validate_and_bounded_name(&ascii_name)?;

			let full_hash = Self::child_hash(parent, &ascii_name);

			// Capture any previous expiry for premium calculation BEFORE we potentially remove the record.
			let mut previous_expiry: Option<BlockNumberFor<T>> = None;

			// Check existing domain state
			if let Some(existing) = Domains::<T>::get(&full_hash) {
				previous_expiry = Some(existing.expiry);
				if !Self::is_expired(existing.expiry) {
					return Err(Error::<T>::DomainExists.into());
				}
				// Reclaim: remove old record and reverse map of previous owner
				Domains::<T>::remove(&full_hash);
				if ReverseMap::<T>::get(&existing.owner) == Some(full_hash) {
					ReverseMap::<T>::remove(&existing.owner);
				}
			}

			// --- Determine effective expiry and fee deduction --------------------
			// Ensure the registration lasts at least one BLOCKS_PER_YEAR span.
			let min_expiry: BlockNumberFor<T> = now.saturating_add(BLOCKS_PER_YEAR.into());
			let effective_expiry: BlockNumberFor<T> = if expiry > min_expiry {
				expiry
			} else {
				min_expiry
			};

			// Derive number of whole years being purchased (round up).
			let years: u32 = (((effective_expiry - now).saturated_into::<u128>()
				+ BLOCKS_PER_YEAR as u128
				- 1) / BLOCKS_PER_YEAR as u128) as u32;
			let years = years.max(1); // At least 1 year.

			let price: BalanceOf<T> = Self::calculate_total_price(
				&parent_pricing,
				ascii_name.len(),
				years,
				now,
				previous_expiry,
			);
			// Withdraw will fail (and thus revert the extrinsic) if the account
			// cannot pay or would be killed.
			let _ = <T as Config>::Currency::withdraw(
				&who,
				price,
				WithdrawReasons::TRANSFER,
				ExistenceRequirement::KeepAlive,
			)?;

			// Calculate proposed expiry and clamp to parent's expiry if necessary
			let proposed_expiry: BlockNumberFor<T> = (years * BLOCKS_PER_YEAR).into();
			let final_expiry = if proposed_expiry > parent_expiry {
				parent_expiry
			} else {
				proposed_expiry
			};

			// Insert new domain.
			Domains::<T>::insert(
				full_hash,
				RegistryDomain::<T> {
					name: bounded_name,
					owner: who.clone(),
					resolver: ResolverInfo::<T>::default(),
					expiry: final_expiry,
					sub_domain_permission,
					pricing,
				},
			);
			ReverseMap::<T>::insert(&who, full_hash);
			// cleanup commitment
			Commitments::<T>::remove(&commitment);

			Self::deposit_event(Event::SubDomainRegistered {
				name_hash: full_hash,
				name: ascii_name.to_vec(),
				owner: who,
			});
			Ok(())
		}

		/// Extend the expiry of an existing root domain. Only callable by root origin.
		#[pallet::call_index(3)]
		#[pallet::weight(T::WeightInfo::update_root_expiry(name.len() as u32))]
		pub fn update_root_expiry(
			origin: OriginFor<T>,
			name: Vec<u8>,
			additional_blocks: BlockNumberFor<T>,
		) -> DispatchResult {
			ensure_root(origin)?;
			let name_hash = Self::name_hash(&name)?;
			let now = <frame_system::Pallet<T>>::block_number();
			let grace: BlockNumberFor<T> = RENEWAL_GRACE_PERIOD.into();
			let new_expiry = Roots::<T>::try_mutate(
				&name_hash,
				|maybe_root| -> Result<BlockNumberFor<T>, Error<T>> {
					let root = maybe_root.as_mut().ok_or(Error::<T>::UnknownDomain)?;
					// Ensure within renewal window
					ensure!(
						now <= root.expiry.saturating_add(grace),
						Error::<T>::RenewalWindowClosed
					);
					root.expiry = root.expiry.saturating_add(additional_blocks);
					Ok(root.expiry)
				},
			)?;

			Domains::<T>::try_mutate(&name_hash, |maybe_root| -> Result<(), Error<T>> {
				let root = maybe_root.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				// Ensure within renewal window
				ensure!(
					now <= root.expiry.saturating_add(grace),
					Error::<T>::RenewalWindowClosed
				);
				root.expiry = root.expiry.saturating_add(additional_blocks);
				Ok(())
			})?;
			Self::deposit_event(Event::ExpiryUpdated {
				name_hash,
				expiry: new_expiry,
			});
			Ok(())
		}

		// ---------------- Registry management ----------------
		#[pallet::call_index(4)]
		#[pallet::weight(T::WeightInfo::update_permissions(name.len() as u32))]
		pub fn update_permissions(
			origin: OriginFor<T>,
			name: Vec<u8>,
			sub_domain_permission: Permission<T>,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let name_hash = Self::name_hash(&name)?;
			Domains::<T>::try_mutate(&name_hash, |maybe_domain| -> DispatchResult {
				let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				ensure!(who == domain.owner, Error::<T>::NotOwner);
				domain.sub_domain_permission = sub_domain_permission;
				Ok(())
			})?;
			Self::deposit_event(Event::PermissionsUpdated { name_hash });
			Ok(())
		}

		#[pallet::call_index(5)]
		#[pallet::weight(T::WeightInfo::update_pricing(name.len() as u32))]
		pub fn update_pricing(
			origin: OriginFor<T>,
			name: Vec<u8>,
			pricing: PricingModel,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let name_hash = Self::name_hash(&name)?;
			Domains::<T>::try_mutate(&name_hash, |maybe_domain| -> DispatchResult {
				let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				ensure!(who == domain.owner, Error::<T>::NotOwner);
				domain.pricing = pricing;
				Ok(())
			})?;
			Self::deposit_event(Event::PricingUpdated { name_hash });
			Ok(())
		}

		#[pallet::call_index(6)]
		#[pallet::weight(T::WeightInfo::transfer_ownership(name.len() as u32))]
		pub fn transfer_ownership(
			origin: OriginFor<T>,
			name: Vec<u8>,
			new_owner: T::AccountId,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let name_hash = Self::name_hash(&name)?;
			Domains::<T>::try_mutate(&name_hash, |maybe_domain| -> DispatchResult {
				let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				ensure!(who == domain.owner, Error::<T>::NotOwner);
				domain.owner = new_owner.clone();
				Ok(())
			})?;
			if let Some(mapped_name_hash) = ReverseMap::<T>::get(&who) {
				if mapped_name_hash == name_hash {
					ReverseMap::<T>::insert(&new_owner, name_hash);
					ReverseMap::<T>::take(who);
				}
			}
			Self::deposit_event(Event::OwnershipTransferred {
				name_hash,
				new_owner,
			});
			Ok(())
		}

		/// Renew a sub-domain by extending its expiry. Only the current owner may call this.
		#[pallet::call_index(11)]
		#[pallet::weight(T::WeightInfo::renew_domain(name.len() as u32))]
		pub fn renew_domain(
			origin: OriginFor<T>,
			name: Vec<u8>,
			additional_blocks: BlockNumberFor<T>,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let name_hash = Self::name_hash(&name)?;
			let now = <frame_system::Pallet<T>>::block_number();
			let grace: BlockNumberFor<T> = RENEWAL_GRACE_PERIOD.into();

			let existing_domain = Domains::<T>::get(&name_hash).ok_or(Error::<T>::UnknownDomain)?;
			let existing_expiry = existing_domain.expiry;

			// ----- Determine parent pricing model -----------------------------------
			// Convert provided name to canonical ASCII and split to get parent part.
			let ascii_full = Self::ascii_name(&name)?;
			let ascii_full_str =
				sp_std::str::from_utf8(&ascii_full).map_err(|_| Error::<T>::InvalidUTF8Name)?;
			let mut labels_iter = ascii_full_str.split('.');
			let label = labels_iter.next().unwrap_or("");
			let parent_ascii: Option<&str> = ascii_full_str.splitn(2, '.').nth(1);

			let (parent_pricing, parent_expiry) = if let Some(parent_name) = parent_ascii {
				let parent_hash = Self::name_hash(parent_name.as_bytes())?;
				if let Some(domain) = Domains::<T>::get(&parent_hash) {
					(domain.pricing.clone(), Some(domain.expiry))
				} else if let Some(root) = Roots::<T>::get(&parent_hash) {
					(root.pricing.clone(), Some(root.expiry))
				} else {
					return Err(Error::<T>::UnknownParentDomain.into());
				}
			} else {
				// No parent implies trying to renew a root via this extrinsic – disallowed.
				return Err(Error::<T>::UnknownParentDomain.into());
			};

			// Derive the number of years being added from the additional block span.
			let years: u32 = ((additional_blocks.saturated_into::<u128>()
				+ BLOCKS_PER_YEAR as u128
				- 1) / BLOCKS_PER_YEAR as u128) as u32;
			let years = years.max(1); // At least 1 year.
			let price: BalanceOf<T> = Self::calculate_total_price(
				&parent_pricing,
				label.len(),
				years,
				now,
				Some(existing_expiry),
			);
			let _ = <T as Config>::Currency::withdraw(
				&who,
				price,
				WithdrawReasons::TRANSFER,
				ExistenceRequirement::KeepAlive,
			)?;

			let new_expiry = Domains::<T>::try_mutate(
				&name_hash,
				|maybe_domain| -> Result<BlockNumberFor<T>, Error<T>> {
					let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
					ensure!(who == domain.owner, Error::<T>::NotOwner);
					// Ensure within renewal window
					ensure!(
						now <= domain.expiry.saturating_add(grace),
						Error::<T>::RenewalWindowClosed
					);

					// Calculate the proposed new expiry
					let proposed_expiry = domain
						.expiry
						.saturating_add((years * BLOCKS_PER_YEAR).into());

					// Clamp subdomain expiry to parent's expiry if it would exceed it
					domain.expiry = if let Some(parent_exp) = parent_expiry {
						if proposed_expiry > parent_exp {
							parent_exp
						} else {
							proposed_expiry
						}
					} else {
						proposed_expiry
					};

					Ok(domain.expiry)
				},
			)?;
			Self::deposit_event(Event::ExpiryUpdated {
				name_hash,
				expiry: new_expiry,
			});
			Ok(())
		}

		// ---------------- Resolver ----------------
		#[pallet::call_index(7)]
		#[pallet::weight(T::WeightInfo::set_address_record(name.len() as u32, 0))]
		pub fn set_address_record(
			origin: OriginFor<T>,
			name: Vec<u8>,
			network: Network,
			address: T::AccountId,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let name_hash = Self::name_hash(&name)?;
			Self::ensure_owner(&who, &name_hash)?;
			Domains::<T>::try_mutate(&name_hash, |maybe_domain| -> DispatchResult {
				let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				domain
					.resolver
					.addresses
					.try_insert(network.clone(), address.clone())
					.map_err(|_| Error::<T>::NameTooLong)?;
				Ok(())
			})?;
			Self::deposit_event(Event::RecordUpdated {
				name_hash,
				key: network.encode(),
			});
			Ok(())
		}

		#[pallet::call_index(8)]
		#[pallet::weight(T::WeightInfo::set_content_hash(name.len() as u32, hash.len() as u32))]
		pub fn set_content_hash(
			origin: OriginFor<T>,
			name: Vec<u8>,
			hash: Vec<u8>,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let bounded_hash: BoundedContentHash = hash
				.clone()
				.try_into()
				.map_err(|_| Error::<T>::NameTooLong)?;
			let name_hash = Self::name_hash(&name)?;
			Self::ensure_owner(&who, &name_hash)?;
			Domains::<T>::try_mutate(&name_hash, |maybe_domain| -> DispatchResult {
				let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				domain.resolver.content_hash = Some(bounded_hash);
				Ok(())
			})?;
			Self::deposit_event(Event::RecordUpdated {
				name_hash,
				key: b"content_hash".to_vec(),
			});
			Ok(())
		}

		#[pallet::call_index(9)]
		#[pallet::weight(T::WeightInfo::set_text_record(name.len() as u32, 0, key.len() as u32, value.len() as u32))]
		pub fn set_text_record(
			origin: OriginFor<T>,
			name: Vec<u8>,
			key: Vec<u8>,
			value: Vec<u8>,
		) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let name_hash = Self::name_hash(&name)?;
			Self::ensure_owner(&who, &name_hash)?;

			let bounded_key: BoundedTextKey = key
				.clone()
				.try_into()
				.map_err(|_| Error::<T>::NameTooLong)?;
			let bounded_val: BoundedTextVal = value
				.clone()
				.try_into()
				.map_err(|_| Error::<T>::NameTooLong)?;

			Domains::<T>::try_mutate(&name_hash, |maybe_domain| -> DispatchResult {
				let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				domain
					.resolver
					.texts
					.try_insert(bounded_key.clone(), bounded_val)
					.map_err(|_| Error::<T>::NameTooLong)?;
				Ok(())
			})?;
			Self::deposit_event(Event::RecordUpdated { name_hash, key });
			Ok(())
		}

		#[pallet::call_index(10)]
		#[pallet::weight(match &key {
			RecordKey::Address(_) => T::WeightInfo::clear_record_address(name.len() as u32),
			RecordKey::ContentHash => T::WeightInfo::clear_record_content_hash(name.len() as u32),
			RecordKey::Text(k) => T::WeightInfo::clear_record_text(name.len() as u32, k.len() as u32),
		})]
		pub fn clear_record(origin: OriginFor<T>, name: Vec<u8>, key: RecordKey) -> DispatchResult {
			let who = ensure_signed(origin)?;
			let name_hash = Self::name_hash(&name)?;
			Self::ensure_owner(&who, &name_hash)?;

			Domains::<T>::try_mutate(&name_hash, |maybe_domain| -> DispatchResult {
				let domain = maybe_domain.as_mut().ok_or(Error::<T>::UnknownDomain)?;
				match &key {
					RecordKey::Address(network) => {
						let removed = domain.resolver.addresses.remove(network);
						ensure!(removed.is_some(), Error::<T>::RecordNotFound);
					}
					RecordKey::ContentHash => {
						ensure!(
							domain.resolver.content_hash.is_some(),
							Error::<T>::RecordNotFound
						);
						domain.resolver.content_hash = None;
					}
					RecordKey::Text(text_key) => {
						let removed = domain.resolver.texts.remove(text_key);
						ensure!(removed.is_some(), Error::<T>::RecordNotFound);
					}
				}
				Ok(())
			})?;

			Self::deposit_event(Event::RecordCleared {
				name_hash,
				key: key.encode(),
			});
			Ok(())
		}
	}

	/* ---------------------------------------------------------------------
	 * Helper functions (off-chain)
	 * ------------------------------------------------------------------*/
	impl<T: Config> Pallet<T> {
		/// Validate name length and convert into bounded vec.
		fn validate_and_bounded_name(name: &[u8]) -> Result<BoundedName, Error<T>> {
			// Normalise first. This guarantees ASCII/UTS-46 output.
			let ascii = Self::ascii_name(name)?;

			let len = ascii.len() as u32;
			ensure!(len >= 3, Error::<T>::NameTooShort);
			ensure!(len <= MAX_NAME_LENGTH, Error::<T>::NameTooLong);

			Ok(ascii
				.to_vec()
				.try_into()
				.map_err(|_| Error::<T>::NameTooLong)?)
		}

		/// Whether an account is allowed given `Permission`.
		fn is_permitted(who: &T::AccountId, perm: &Permission<T>) -> bool {
			match perm {
				Permission::Everyone => true,
				Permission::None => false,
				Permission::Permissioned(list) => list.contains(who),
			}
		}

		/// Concatenate parent hash with child label and hash again.
		pub fn child_hash(parent: NameHash, label: &[u8]) -> NameHash {
			let label_hash = sp_io::hashing::keccak_256(label);
			let mut combined = [0u8; 64];
			combined[..32].copy_from_slice(&parent.0);
			combined[32..].copy_from_slice(&label_hash);
			H256(sp_io::hashing::keccak_256(&combined))
		}

		fn ensure_owner(who: &T::AccountId, name_hash: &NameHash) -> Result<(), Error<T>> {
			let domain = Domains::<T>::get(name_hash).ok_or(Error::<T>::UnknownDomain)?;
			ensure!(*who == domain.owner, Error::<T>::NotOwner);
			Ok(())
		}

		/// Convert an arbitrary domain name byte slice into its canonical
		/// ASCII representation according to IDNA2008/UTS-46. This protects
		/// against homograph attacks by ensuring that visually-identical
		/// strings (e.g. "ｅth" vs "eth") map to the same bytes. The result
		/// is _lower-case_ and Punycode-encoded where required.
		fn ascii_name(input: &[u8]) -> Result<Vec<u8>, Error<T>> {
			let s = sp_std::str::from_utf8(input).map_err(|_| Error::<T>::InvalidUTF8Name)?;
			// `domain_to_ascii` always returns lowercase ASCII and applies
			// UTS-46 processing, panicking only on OOM. It never fails, so we
			// treat the returned string as canonical.
			let ascii = idna::domain_to_ascii_cow(s.as_ref(), AsciiDenyList::URL)
				.map_err(|_| Error::<T>::NameTooLong)?
				.to_string();
			Ok(ascii.into_bytes())
		}

		/// obtain the `NameHash` for an (un-normalised) name in one go.
		fn name_hash(input: &[u8]) -> Result<NameHash, Error<T>> {
			let ascii = Self::ascii_name(input)?;
			Ok(namehash(&ascii))
		}

		/// Check if a given expiry (with grace) has passed relative to current block.
		fn is_expired(expiry: BlockNumberFor<T>) -> bool {
			let now = <frame_system::Pallet<T>>::block_number();
			let grace: BlockNumberFor<T> = RENEWAL_GRACE_PERIOD.into();
			now > expiry.saturating_add(grace)
		}
	}
}
