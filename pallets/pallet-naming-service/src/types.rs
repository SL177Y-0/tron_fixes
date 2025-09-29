use crate::constants::*;
use crate::Config;
use frame_support::__private::RuntimeDebug;
use frame_support::pallet_prelude::{ConstU32, Decode, Encode, MaxEncodedLen, TypeInfo};
use frame_support::traits::Currency;
use frame_support::{BoundedBTreeMap, BoundedVec};
use frame_system::pallet_prelude::BlockNumberFor;
use scale_codec::DecodeWithMemTracking;
use sp_core::H256;

/// Balance type based on the `Currency` trait.
pub type BalanceOf<T> =
	<<T as Config>::Currency as Currency<<T as frame_system::Config>::AccountId>>::Balance;
/// Name hash type (EIP-137 style).
pub type NameHash = H256;

/// Types used in naming pallet

/* ---------------------------------------------------------------------
 * Helper bounded types
 * ------------------------------------------------------------------*/
pub type BoundedName = BoundedVec<u8, ConstU32<MAX_NAME_LENGTH>>;
pub type BoundedOperatorList<T> =
	BoundedVec<<T as frame_system::Config>::AccountId, ConstU32<MAX_OPERATORS>>;
pub type BoundedContentHash = BoundedVec<u8, ConstU32<MAX_HASH_SIZE>>;
pub type BoundedTextKey = BoundedVec<u8, ConstU32<MAX_TEXT_KEY>>;
pub type BoundedTextVal = BoundedVec<u8, ConstU32<MAX_TEXT_VAL>>;
pub type AddressMap<T> =
	BoundedBTreeMap<Network, <T as frame_system::Config>::AccountId, ConstU32<MAX_NETWORKS>>;
pub type TextMap = BoundedBTreeMap<BoundedTextKey, BoundedTextVal, ConstU32<MAX_TEXT_RECORDS>>;

/* ---------------------------------------------------------------------
 * Core domain permission / pricing structures
 * ------------------------------------------------------------------*/
#[derive(Encode, Decode, Clone, PartialEq, Eq, TypeInfo, MaxEncodedLen, DecodeWithMemTracking)]
#[scale_info(skip_type_params(T))]
pub enum Permission<T: Config> {
	Everyone,
	Permissioned(BoundedOperatorList<T>),
	None,
}

#[derive(
	Encode,
	Decode,
	Copy,
	Clone,
	PartialEq,
	Eq,
	TypeInfo,
	MaxEncodedLen,
	RuntimeDebug,
	DecodeWithMemTracking,
)]
#[scale_info(skip_type_params(T))]
pub enum PricingModel {
	Fixed {
		fee: u128,
	},
	Dynamic {
		base_3: u128,
		base_4: u128,
		base_5_plus: u128,
		start_premium: u128,
	},
}

#[derive(
	Encode,
	Decode,
	Clone,
	PartialEq,
	Eq,
	Ord,
	PartialOrd,
	TypeInfo,
	MaxEncodedLen,
	RuntimeDebug,
	DecodeWithMemTracking,
)]
pub enum Network {
	Ethereum,
	Bitcoin,
	TRON,
	BSC,
}

#[derive(
	Encode,
	Decode,
	Clone,
	PartialEq,
	Eq,
	TypeInfo,
	MaxEncodedLen,
	RuntimeDebug,
	DecodeWithMemTracking,
)]
pub enum RecordKey {
	Address(Network),
	ContentHash,
	Text(BoundedTextKey),
}

/* ---------------------------------------------------------------------
 * Registry state structures
 * ------------------------------------------------------------------*/
#[derive(Encode, Decode, Clone, PartialEq, Eq, TypeInfo, MaxEncodedLen, RuntimeDebug)]
#[scale_info(skip_type_params(T))]
pub struct ResolverInfo<T: Config> {
	pub addresses: AddressMap<T>,
	pub content_hash: Option<BoundedContentHash>,
	pub texts: TextMap,
}

impl<T: Config> Default for ResolverInfo<T> {
	fn default() -> Self {
		Self {
			addresses: AddressMap::<T>::default(),
			content_hash: None,
			texts: TextMap::default(),
		}
	}
}

// Manual Debug implementation for Permission that avoids requiring Debug on generic types.
impl<T: Config> sp_std::fmt::Debug for Permission<T> {
	fn fmt(&self, f: &mut sp_std::fmt::Formatter<'_>) -> sp_std::fmt::Result {
		match self {
			Permission::Everyone => write!(f, "Everyone"),
			Permission::None => write!(f, "None"),
			Permission::Permissioned(_) => write!(f, "Permissioned(..)"),
		}
	}
}

#[derive(Encode, Decode, Clone, PartialEq, Eq, TypeInfo, MaxEncodedLen, RuntimeDebug)]
#[scale_info(skip_type_params(T))]
pub struct RootInfo<T: Config> {
	pub name: BoundedName,
	pub expiry: BlockNumberFor<T>,
	pub sub_domain_permission: Permission<T>,
	pub pricing: PricingModel,
	pub operators: BoundedOperatorList<T>,
}

#[derive(Encode, Decode, Clone, PartialEq, Eq, TypeInfo, MaxEncodedLen, RuntimeDebug)]
#[scale_info(skip_type_params(T))]
pub struct RegistryDomain<T: Config> {
	pub name: BoundedName,
	pub owner: T::AccountId,
	pub resolver: ResolverInfo<T>,
	pub sub_domain_permission: Permission<T>,
	pub pricing: PricingModel,
	pub expiry: BlockNumberFor<T>,
}
