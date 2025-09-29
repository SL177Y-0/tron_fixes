use crate::subxt::gradium::runtime_types::fp_account::EthereumSignature;
use scale_codec::Decode;
use sp_core::H256;
use sp_runtime::traits::Hash;
use subxt::config::substrate::{BlakeTwo256, SubstrateHeader};
use subxt::config::{transaction_extensions, Hasher};
use subxt::ext::codec::Encode;
use subxt::ext::subxt_core::utils::AccountId20;
use subxt::metadata::types::Metadata;
use subxt::Config;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub enum GradiumConfig {}

/// Type of block number.
pub type BlockNumber = u32;

/// The hashing algorithm used by the chain.
// pub type Hashing = Sha3_256;
pub type Hashing = BlakeTwo256;

/// Alias to 512-bit hash when used in the context of a transaction signature on the chain.
pub type Signature = EthereumSignature;

/// Gradium header type
pub type GradiumHeader = sp_runtime::generic::Header<u32, sp_runtime::traits::BlakeTwo256>;
/// Gradium block type
pub type GradiumBlock = sp_runtime::generic::SignedBlock<
	sp_runtime::generic::Block<GradiumHeader, sp_runtime::OpaqueExtrinsic>,
>;

/// A type that can hash values using the sha3_256 algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Encode, Decode)]
pub struct Sha3_256;

impl Hasher for Sha3_256 {
	type Output = H256;

	fn new(_: &Metadata) -> Self {
		Self
	}

	fn hash(&self, s: &[u8]) -> Self::Output {
		sha3_substrate_hashing::Sha3Hashing::hash(s).0.into()
	}
}

impl Config for GradiumConfig {
	type AccountId = AccountId20;
	type Address = Self::AccountId;
	type Signature = Signature;
	type Hasher = Hashing;
	type Header = SubstrateHeader<BlockNumber, Hashing>;
	type ExtrinsicParams = DefaultGradiumExtrinsicParams<Self>;
	type AssetId = u32;
}

/// The default implementation understands common signed extensions
/// and how to apply them to a given chain.
pub type DefaultGradiumExtrinsicParams<T> = transaction_extensions::AnyOf<
	T,
	(
		transaction_extensions::CheckSpecVersion,
		transaction_extensions::CheckTxVersion,
		transaction_extensions::CheckGenesis<T>,
		transaction_extensions::CheckMortality<T>,
		transaction_extensions::CheckNonce,
		transaction_extensions::ChargeTransactionPayment,
		transaction_extensions::CheckMetadataHash,
	),
>;

impl From<subxt_signer::eth::Signature> for EthereumSignature {
	fn from(value: subxt_signer::eth::Signature) -> Self {
		Self(value.0)
	}
}
