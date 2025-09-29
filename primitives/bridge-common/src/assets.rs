use crate::Network;
use primitive_types::H160;
use scale_codec::{Decode, DecodeWithMemTracking, Encode, MaxEncodedLen};
use scale_info::TypeInfo;

#[derive(
	Copy, Clone, Encode, Decode, MaxEncodedLen, TypeInfo, PartialEq, Debug, DecodeWithMemTracking,
)]
pub enum AssetId {
	Native,
	Foreign(AssetType),
}
#[derive(
	Copy, Clone, Encode, Decode, MaxEncodedLen, TypeInfo, PartialEq, Debug, DecodeWithMemTracking,
)]
pub struct AssetType {
	pub(crate) network: Network,
	pub(crate) identifier: H160,
}

impl AssetType {
	pub fn new(network: Network, identifier: H160) -> Self {
		Self {
			network,
			identifier,
		}
	}

	pub fn to_identifier(&self) -> u128 {
		let encoded = Encode::encode(&self);
		let hash = sp_core::blake2_128(&encoded);
		u128::from_le_bytes(hash)
	}
}
