//! # Centralied Bridge Relay Pallet
//!
//! A FRAME-based pallet facilitating inward and outward remittance transfers. This pallet is designed to handle governance-controlled operations with configurable thresholds, relayers, and event tracking.
//!
//! ## Overview
//!
//! This pallet provides essential functionality for managing inward and outward remittance transfers while allowing governance to control relayer access and operational parameters. It includes key features:
//!
//! - **Relayer Management**: Add and remove relayers, ensuring only approved accounts can participate in operations.
//! - **Threshold Configuration**: Define how many relayers must approve a transfer before it is finalized.
//! - **Nonce-tracked Transfers**: Maintain `nonce` storage for idempotent inward and outward remittances.
//!
//! ## Pallet Sections
//!
//! ### 1. Configuration Trait
//!
//! The `Config` trait defines types and parameters this pallet relies on:
//! - `RuntimeEvent`: Event type emitted by the pallet.
//! - `GovernanceOrigin`: The origin that is authorized to perform governance actions.
//! - `Currency`: The associated currency utilized for balance and transfers in this pallet.
//! - `WeightInfo`: A definition of the weight costs for dispatchable functions.
//!
//! See: [`Config`].
//!
//! ### 2. Storage
//!
//! The pallet maintains several storage items for managing state:
//! - `BscInwardNonceStore<T>` / `BscOutwardNonceStore<T>`: Stores the latest `nonce` for inward and outward remittances.
//!
//! See: [`Storage`].
//!
//! ### 3. Events
//!
//! The pallet emits events for the following operations:
//! - **Relayer Added/Removed**: Tracks when relayers are added or removed, along with the current relayer count.
//! - **Threshold Updated**: Indicates changes to the required minimum signatures for operation approval.
//! - **Inward/Outward Transfers**: Captures details on inward and outward remittances, including queued and completed transfers.
//!
//! See: [`Event`].
//!
//! ### 4. Errors
//!
//! Errors represent specific conditions where an operation fails, including:
//! - Invalid configuration of the threshold.
//! - Attempting operations with unregistered or unauthorized relayers.
//! - Storage capacity limits.
//! - Nonce mismatches.
//! - Duplicate relayer votes or insufficient transfer amounts.
//!
//! See: [`Error`].
//!
//! ### 5. Dispatchable Functions
//!
//! The following operations are available to interact with the pallet:
//! - `register_relayer`: Governance-controlled function to add a new relayer to the approved list.
//! - `remove_relayer`: Governance-controlled function to remove a relayer.
//! - `set_threshold`: Update the signature threshold required for approving multisig operations.
//!
//! The other core transfer operations are automatically invoked during runtime execution.
//!
//! Dispatchable functions include appropriate weight definitions, enabling fine-tuned benchmarking and performance control.
//!

// We make sure this pallet uses `no_std` for compiling to Wasm.
#![cfg_attr(not(feature = "std"), no_std)]

// Re-export pallet items so that they can be accessed from the crate namespace.
pub use pallet::*;

// FRAME pallets require their own "mock runtimes" to be able to run unit tests. This module
// contains a mock runtime specific for testing this pallet's functionality.
#[cfg(test)]
mod mock;

// This module contains the unit tests for this pallet.
// Learn about pallet unit testing here: https://docs.substrate.io/test/unit-testing/
#[cfg(test)]
mod tests;

// Extended test suite for additional coverage
#[cfg(test)]
mod tests_extended;

// Every callable function or "dispatchable" a pallet exposes must have weight values that correctly
// estimate a dispatchable's execution time. The benchmarking module is used to calculate weights
// for each dispatchable and generates this pallet's weight.rs file. Learn more about benchmarking here: https://docs.substrate.io/test/benchmark/
#[cfg(feature = "runtime-benchmarks")]
mod benchmarking;
#[cfg(any(feature = "runtime-benchmarks", feature = "std"))]
mod fixtures;
mod multi_assets;
pub mod weights;

pub use weights::*;

// All pallet logic is defined in its own module and must be annotated by the `pallet` attribute.
#[frame_support::pallet]
pub mod pallet {
	use core::ops::AddAssign;
	// Import various useful types required by all FRAME pallets.
	use super::*;
	use bridge_common::assets::AssetType;
	use bridge_common::*;
	use bsc_primitives::primitives::{
		compute_epoch, parse_extra, BscClientUpdate, Testnet as BSCTestnet,
	};
	use bsc_primitives::verification::verify_bsc_header;
	use bsc_primitives::{BscLightClientState, CodecHeaderWrapper, Host, EPOCH_LENGTH};
	use frame_support::pallet_prelude::*;
	use frame_support::traits::fungibles::Inspect;
	use frame_support::traits::tokens::currency::Currency;
	use frame_system::pallet_prelude::*;
	use geth_primitives::Header;
	use primitive_types::{H160, H256, U256};
	use sp_runtime::traits::{AccountIdConversion, One, StaticLookup};
	use sp_runtime::{SaturatedConversion, Vec};
	use sync_committee_primitives::consensus_types::{BeaconBlockHeader, SyncCommittee};
	use sync_committee_primitives::constants::BlsPublicKey;
	use sync_committee_primitives::types::{VerifierState, VerifierStateUpdate};
	use tron_primitives::TronLightClientState;

	pub type BSCNetwork = BSCTestnet;
	pub const NUM_OF_TRANSFER_TO_PROCESS_PER_BATCH: usize = 5;

	// The `Pallet` struct serves as a placeholder to implement traits, methods and dispatchables
	// (`Call`s) in this pallet.
	#[pallet::pallet]
	#[pallet::without_storage_info]
	pub struct Pallet<T>(_);

	/// Owner of all foreign assets
	pub const PALLET_ID: frame_support::PalletId = frame_support::PalletId(*b"forgasst");

	/// The pallet's configuration trait.
	///
	/// All our types and constants a pallet depends on must be declared here.
	/// These types are defined generically and made concrete when the pallet is declared in the
	/// `runtime/src/lib.rs` file of your chain.
	#[pallet::config]
	pub trait Config: frame_system::Config + pallet_assets::Config {
		/// The overarching runtime event type.
		type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;
		/// Governance Origin
		type GovernanceOrigin: EnsureOrigin<Self::RuntimeOrigin>;
		/// Balances pallet
		type Currency: frame_support::traits::Currency<Self::AccountId>;
		/// A type representing the weights required by the dispatchables of this pallet.
		type WeightInfo: crate::weights::WeightInfo;
	}

	/// Map of all BSC outward transfers
	#[pallet::storage]
	pub type BscOutwardTransfers<T: Config> = StorageMap<
		_,
		Blake2_128Concat,
		Nonce,
		OutwardRemittance<
			<T as frame_system::Config>::AccountId,
			<<T as Config>::Currency as Currency<T::AccountId>>::Balance,
		>,
	>;

	/// BSC Inward Remittance Nonce
	#[pallet::storage]
	pub type BscInwardNonceStore<T> = StorageValue<_, u64, ValueQuery>;

	/// BSC Outward Remittance Nonce
	#[pallet::storage]
	pub type BscOutwardNonceStore<T> = StorageValue<_, u64, ValueQuery>;

	/// BSC light client state
	#[pallet::storage]
	pub type BscLightClientCurrentState<T> = StorageValue<_, Vec<u8>, OptionQuery>;

	/// Pending BSC Blocks
	#[pallet::storage]
	pub type BscPendingBlocks<T: Config> = StorageMap<_, Identity, H256, PendingTransactions>;

	/// BSC Bridge contract
	#[pallet::storage]
	pub type BscBridgeContract<T> = StorageValue<_, H160, OptionQuery>;

	/// Ethereum Bridge related Storages
	/// Etherem Light client state
	#[pallet::storage]
	pub type EthereumLightClientState<T> = StorageValue<_, Vec<u8>, OptionQuery>;

	/// Ethereum Inward Remittance Nonce
	#[pallet::storage]
	pub type EthereumInwardNonceStore<T> = StorageValue<_, u64, ValueQuery>;

	/// Ethereum Outward Remittance Nonce
	#[pallet::storage]
	pub type EthereumOutwardNonceStore<T> = StorageValue<_, u64, ValueQuery>;

	/// Map of Ethereum outward transfers
	#[pallet::storage]
	pub type EthereumOutwardTransfers<T: Config> = StorageMap<
		_,
		Blake2_128Concat,
		Nonce,
		OutwardRemittance<
			<T as frame_system::Config>::AccountId,
			<<T as Config>::Currency as Currency<T::AccountId>>::Balance,
		>,
	>;

	/// Ethereum Bridge contract
	#[pallet::storage]
	pub type EthereumBridgeContract<T> = StorageValue<_, H160, OptionQuery>;

	/// TRON related storages
	#[pallet::storage]
	pub type TronZKMethodId<T> = StorageValue<_, [u32; 8], OptionQuery>;

	/// TRON current State hash
	#[pallet::storage]
	pub type TronCurrentState<T> = StorageValue<_, TronLightClientState, OptionQuery>;

	/// Tron Outward Remittance Nonce
	#[pallet::storage]
	pub type TronOutwardNonceStore<T> = StorageValue<_, u64, ValueQuery>;

	/// Map of Tron outward transfers
	#[pallet::storage]
	pub type TronOutwardTransfers<T: Config> = StorageMap<
		_,
		Blake2_128Concat,
		Nonce,
		OutwardRemittance<
			<T as frame_system::Config>::AccountId,
			<<T as Config>::Currency as Currency<T::AccountId>>::Balance,
		>,
	>;

	/// Token management
	/// Foreign Token status
	#[pallet::storage]
	pub type ForeignTokenStatusMap<T> =
		StorageMap<_, Blake2_128Concat, AssetType, ForeignTokenStatus, OptionQuery>;

	/// Events that functions in this pallet can emit.
	///
	/// Events are a simple means of indicating to the outside world (such as dApps, chain explorers
	/// or other users) that some notable update in the runtime has occurred. In a FRAME pallet, the
	/// documentation for each event field and its parameters is added to a node's metadata so it
	/// can be used by external interfaces or tools.
	///
	///	The `generate_deposit` macro generates a function on `Pallet` called `deposit_event` which
	/// will convert the event type of your pallet into `RuntimeEvent` (declared in the pallet's
	/// [`Config`] trait) and deposit it using [`frame_system::Pallet::deposit_event`].
	#[pallet::event]
	#[pallet::generate_deposit(pub(super) fn deposit_event)]
	pub enum Event<T: Config> {
		/// BSC Header Finalized
		BSCHeaderFinalized { finalized_hash: H256 },
		/// New BSC Header verified & stored
		BSCHeaderVerified { attested_hash: H256 },
		/// Inward Remittance dropped during to ForeignToken management
		InwardRemittanceRejected {
			nonce: Nonce,
			beneficiary: <T as frame_system::Config>::AccountId,
			token_address: H160,
			amount: <<T as Config>::Currency as Currency<T::AccountId>>::Balance,
			network: Network,
		},
		/// Inward Remittance Completed
		InwardRemittanceCompleted {
			nonce: Nonce,
			beneficiary: <T as frame_system::Config>::AccountId,
			token_address: H160,
			amount: <<T as Config>::Currency as Currency<T::AccountId>>::Balance,
			network: Network,
		},
		/// New outward remittance registered
		OutwardRemittanceRegistered {
			network: Network,
			nonce: Nonce,
			beneficiary: <T as frame_system::Config>::AccountId,
			amount: <<T as Config>::Currency as Currency<T::AccountId>>::Balance,
		},
		/// BSC Lightclient initialized
		BscLightClientInitialized { current_epoch_blk: U256 },
		/// Ethereym Light client initialized
		EthereumLightClientInitialized { finalized_beacon_block_slot: u64 },
		/// New Ethereum Beacon Slot Finalized
		EthereumLightClientUpdated { finalized_epoch: u64 },
		/// Tron Light client initialized
		TronLightClientInitialized {
			last_confirmed_block_num: i64,
			last_confirmed_block_hash: H256,
			verifier_contract: [u8; 21],
		},
		/// Tron Light client updated
		TronLightClientUpdate {
			last_confirmed_block_num: i64,
			last_confirmed_block_hash: H256,
			num_of_deposits: u32,
		},
		/// Foreign asset registered
		ForeignAssetRegistered { id: u128 },
	}

	/// Errors that can be returned by this pallet.
	///
	/// Errors tell users that something went wrong so it's important that their naming is
	/// informative. Similar to events, error documentation is added to a node's metadata so it's
	/// equally important that they have helpful documentation associated with them.
	///
	/// This type of runtime error can be up to 4 bytes in size should you want to return additional
	/// information.
	#[pallet::error]
	pub enum Error<T> {
		/// Invalid Nonce
		InvalidNonce,
		/// Withdrawal amount is too low
		AmountTooLow,
		/// Invalid BLS Public key bytes
		InvalidBlsPublicKey,
		/// Failure in decoding EIP1186Proof
		EIPProofDecodeFailure,
		/// Light client not initialied
		LightClientNotInitialized,
		/// Error while verifying BSC Header
		BscHeaderVerificationFailed,
		/// Error while executing state proofs
		StateProofVerificationFailed,
		/// Number of transfers per batch more than allowed
		TooManyTransfers,
		/// Number of storage proofs and nonces must match
		InvalidNumberofProofsAndNonces,
		/// Error while decoding ABI
		ABIDecodeFailure,
		/// Key  different from expectation
		InvalidStorageKey,
		/// Ethereum Lightclient not initialized
		EthereumLightClientNotInitialized,
		/// Light client update verification failed
		LightClientUpdateVerificationFailed,
		/// Pending transaction proofs not taken at attested block of BSC
		PendingTxnsNotTakenAtAttestedHeader,
		/// Bridge contract is not initialized for the bridge
		BridgeContractNotInitialized,
		/// Scale Decoding failure
		DecodeFailure,
		/// The Source Header must be from the same epoch with
		/// the attested epoch during an authority set rotation
		NotSameEpoch,
		/// BSC Current epoch validators can't be empty
		BSCCurrentEpochValidatorsEmpty,
		/// Token is already registered
		ForeignTokenAlreadyRegistered,
		/// AssetId duplicate conflict.
		AssetIdNotUnique,
		/// Token deposits are disabled
		TokenDepositsDisabled,
		/// Token withdrawals are disabled
		TokenWithdrawalsDisabled,
		/// Token not registered
		TokenNotRegistered,
		/// Failed to decode the ZK prover receipt
		ZkReceiptDecodeFailure,
		/// ZK proof verificaiton failed
		ZKProofFailed,
		/// Tron ZK method Id not initialized
		TRONZkMethodIdNotfound,
		/// Error while decoding Tron ProverOutput to Vec<u8>
		TronJournalDecodeFailed,
		/// Error while decoding Vec<u8> to ProverOutput
		TronProverOutputDecodeFailed,
		/// TRON State is not found
		TronStateNotInitialized,
		/// Initial state hash of update doesn't match with current state hash in storage
		InvalidStateHash,
		/// Tron blocks verification failed
		VerifyAndApplyBlockFailed,
	}

	/// The pallet's dispatchable functions ([`Call`]s).
	///
	/// Dispatchable functions allows users to interact with the pallet and invoke state changes.
	/// These functions materialize as "extrinsics", which are often compared to transactions.
	/// They must always return a `DispatchResult` and be annotated with a weight and call index.
	///
	/// The [`call_index`] macro is used to explicitly
	/// define an index for calls in the [`Call`] enum. This is useful for pallets that may
	/// introduce new dispatchables over time. If the order of a dispatchable changes, its index
	/// will also change which will break backwards compatibility.
	///
	/// The [`weight`] macro is used to assign a weight to each call.
	#[pallet::call]
	impl<T: Config> Pallet<T>
	where
		<T as frame_system::Config>::AccountId: From<H160>,
		<T as pallet_assets::Config>::AssetId: From<u128>,
		<T as pallet_assets::Config>::Balance:
			From<
				<<T as pallet::Config>::Currency as Currency<
					<T as frame_system::Config>::AccountId,
				>>::Balance,
			>,
		<T as pallet_assets::Config>::AssetIdParameter: From<u128>,
	{
		/// Executes a outward transfer of tokens from Gradium Network
		#[pallet::call_index(0)]
		#[frame_support::transactional]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::register_outward_transfer())]
		pub fn register_outward_transfer(
			origin: OriginFor<T>,
			network: Network,
			amount: <<T as Config>::Currency as Currency<T::AccountId>>::Balance,
			asset_id: bridge_common::assets::AssetId,
		) -> DispatchResult {
			let beneficiary = ensure_signed(origin)?;

			Self::withdraw_asset(&beneficiary, amount, asset_id)?;

			let nonce = match network {
				Network::BSC => {
					let _ = <BscBridgeContract<T>>::get()
						.ok_or(Error::<T>::BridgeContractNotInitialized)?;
					let nonce = BscOutwardNonceStore::<T>::mutate(|nonce| {
						*nonce += 1;
						*nonce
					});
					let remittance =
						OutwardRemittance::new(beneficiary.clone(), amount, nonce, asset_id);
					BscOutwardTransfers::<T>::insert(nonce, remittance);
					nonce
				}
				Network::Ethereum => {
					let _ = <EthereumBridgeContract<T>>::get()
						.ok_or(Error::<T>::BridgeContractNotInitialized)?;
					let nonce = EthereumOutwardNonceStore::<T>::mutate(|nonce| {
						*nonce += 1;
						*nonce
					});
					let remittance =
						OutwardRemittance::new(beneficiary.clone(), amount, nonce, asset_id);
					EthereumOutwardTransfers::<T>::insert(nonce, remittance);
					nonce
				}
				Network::TRON => {
					let _ = <TronCurrentState<T>>::get()
						.ok_or(Error::<T>::BridgeContractNotInitialized)?;
					let nonce = TronOutwardNonceStore::<T>::mutate(|nonce| {
						*nonce += 1;
						*nonce
					});
					let remittance =
						OutwardRemittance::new(beneficiary.clone(), amount, nonce, asset_id);
					TronOutwardTransfers::<T>::insert(nonce, remittance);
					nonce
				}
			};

			// Emit an event.
			Self::deposit_event(Event::OutwardRemittanceRegistered {
				network,
				nonce,
				beneficiary,
				amount,
			});
			Ok(())
		}

		/// Initialize BSC lightclient
		#[pallet::call_index(1)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::initialize_bsc_lightclient())]
		pub fn initialize_bsc_lightclient(
			origin: OriginFor<T>,
			current_epoch_header: CodecHeaderWrapper,
			bridge_contract_address: H160,
		) -> DispatchResult {
			T::GovernanceOrigin::ensure_origin_or_root(origin)?;

			let current_extra_data =
				parse_extra::<Host, BSCNetwork>(&current_epoch_header.0).unwrap();

			let current_epoch_validators: Vec<BlsPublicKey> = current_extra_data
				.validators
				.into_iter()
				.map(|val| val.bls_public_key.as_slice().try_into())
				.collect::<Result<Vec<_>, _>>()
				.map_err(|_| Error::<T>::InvalidBlsPublicKey)?;

			ensure!(
				!current_epoch_validators.is_empty(),
				Error::<T>::BSCCurrentEpochValidatorsEmpty
			);
			let epoch = compute_epoch(current_epoch_header.0.number.low_u64(), EPOCH_LENGTH);

			let current_state = BscLightClientState {
				current_epoch_validators,
				next_epoch_validators: None,
				bridge_contract_address,
				current_epoch: epoch,
			};
			BscBridgeContract::<T>::put(bridge_contract_address);
			BscLightClientCurrentState::<T>::put(current_state.encode());

			Self::deposit_event(Event::BscLightClientInitialized {
				current_epoch_blk: current_epoch_header.0.number,
			});
			Ok(())
		}

		/// New batch of transfers or a new block from BSC
		#[pallet::call_index(2)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::new_batch_of_bsc_blocks())]
		#[frame_support::transactional]
		pub fn new_batch_of_bsc_blocks(
			origin: OriginFor<T>,
			pending_txns: PendingTransactions,
			bsc_client_update_encoded: Vec<u8>,
		) -> DispatchResult {
			ensure_signed(origin)?;
			ensure!(
				pending_txns.nonces.len() <= NUM_OF_TRANSFER_TO_PROCESS_PER_BATCH,
				Error::<T>::TooManyTransfers
			);
			if let Some(proofs) = pending_txns.storage_proofs.as_ref() {
				ensure!(
					pending_txns.nonces.len() == (proofs.len() / 3),
					Error::<T>::InvalidNumberofProofsAndNonces
				);
			}

			let update = BscClientUpdate::decode(&mut &bsc_client_update_encoded[..])
				.map_err(|_| Error::<T>::DecodeFailure)?;

			let attested_header = Header::from(&update.attested_header);
			let attested_hash = attested_header.hash::<Host>();

			if BscPendingBlocks::<T>::contains_key(&attested_hash) {
				// Early return - already processed header
				return Ok(());
			}

			let current_lightclient_state_encoded = BscLightClientCurrentState::<T>::get()
				.ok_or(Error::<T>::LightClientNotInitialized)?;
			let mut current_lightclient_state =
				BscLightClientState::decode(&mut &current_lightclient_state_encoded[..])
					.map_err(|_| Error::<T>::DecodeFailure)?;

			// Taken from https://github.com/polytope-labs/hyperbridge/blob/f70bbf9704e3db5017eefdab711f8d0ba5e3dd7f/modules/ismp/clients/bsc/src/lib.rs#L88
			if let Some(next_epoch_validators) =
				current_lightclient_state.next_epoch_validators.take()
			{
				if update.attested_header.number.as_u64() % EPOCH_LENGTH
					>= (current_lightclient_state.current_epoch_validators.len() as u64 / 2)
				{
					// Sanity check
					// During authority set rotation, the source header must be from the same epoch as
					// the attested header
					let epoch =
						compute_epoch(update.attested_header.number.low_u64(), EPOCH_LENGTH);
					let source_header_epoch =
						compute_epoch(update.source_header.number.low_u64(), EPOCH_LENGTH);
					ensure!(source_header_epoch == epoch, Error::<T>::NotSameEpoch);
					current_lightclient_state.current_epoch_validators =
						next_epoch_validators.validators;
					current_lightclient_state.next_epoch_validators = None;
					current_lightclient_state.current_epoch = epoch;
				}
			}

			let attested_header = Header::from(&update.attested_header);
			let attested_hash = attested_header.hash::<Host>();
			ensure!(
				attested_hash == pending_txns.at_hash,
				Error::<T>::PendingTxnsNotTakenAtAttestedHeader
			);
			let mut verification_result = verify_bsc_header::<Host, BSCNetwork>(
				&current_lightclient_state.current_epoch_validators,
				update,
				EPOCH_LENGTH,
			)
			.map_err(|_err| Error::<T>::BscHeaderVerificationFailed)?;

			if current_lightclient_state.next_epoch_validators.is_none() {
				current_lightclient_state.next_epoch_validators =
					verification_result.next_validators.take();
			}

			let finalized_txns = BscPendingBlocks::<T>::take(verification_result.hash);
			if let Some(finalized_txns) = finalized_txns {
				Self::deposit_event(Event::BSCHeaderFinalized {
					finalized_hash: verification_result.hash,
				});
				let mut last_nonce = <BscInwardNonceStore<T>>::get();
				Self::process_finalized_blk(
					finalized_txns,
					verification_result.finalized_header.state_root,
					current_lightclient_state.bridge_contract_address,
					&mut last_nonce,
					Network::BSC,
				)?;
				<BscInwardNonceStore<T>>::put(last_nonce);
			}

			if pending_txns.account_proofs.is_some() {
				BscPendingBlocks::<T>::insert(attested_hash, pending_txns);
			}
			BscLightClientCurrentState::<T>::put(current_lightclient_state.encode());
			Self::deposit_event(Event::BSCHeaderVerified { attested_hash });
			Ok(())
		}

		/// Initialize Eth light client state
		#[pallet::call_index(3)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::initialize_eth_lightclient())]
		pub fn initialize_eth_lightclient(
			origin: OriginFor<T>,
			encoded_finalized_beacon_header: Vec<u8>,
			encoded_current_sync_committee: Vec<u8>,
			encoded_next_sync_committee: Vec<u8>,
			bridge_contract_address: H160,
		) -> DispatchResult {
			ensure_root(origin)?;
			let finalized_beacon_header =
				BeaconBlockHeader::decode(&mut &encoded_finalized_beacon_header[..])
					.map_err(|_| Error::<T>::DecodeFailure)?;
			let current_sync_committee =
				SyncCommittee::decode(&mut &encoded_current_sync_committee[..])
					.map_err(|_| Error::<T>::DecodeFailure)?;
			let next_sync_committee = SyncCommittee::decode(&mut &encoded_next_sync_committee[..])
				.map_err(|_| Error::<T>::DecodeFailure)?;
			let state = VerifierState {
				finalized_header: finalized_beacon_header.clone(),
				latest_finalized_epoch: sync_committee_primitives::util::compute_epoch_at_slot::<
					sync_committee_primitives::constants::mainnet::Mainnet,
				>(finalized_beacon_header.slot),
				current_sync_committee,
				next_sync_committee,
				state_period:
					sync_committee_primitives::util::compute_sync_committee_period_at_slot::<
						sync_committee_primitives::constants::mainnet::Mainnet,
					>(finalized_beacon_header.slot),
			};

			<EthereumLightClientState<T>>::put(state.encode());
			EthereumBridgeContract::<T>::put(bridge_contract_address);
			Self::deposit_event(Event::EthereumLightClientInitialized {
				finalized_beacon_block_slot: finalized_beacon_header.slot,
			});

			Ok(())
		}

		/// Update Ethereum light client and process new withdrawals
		#[pallet::call_index(4)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::ethereum_lightclient_update())]
		#[frame_support::transactional]
		pub fn ethereum_lightclient_update(
			origin: OriginFor<T>,
			encoded_verifier_state_update: Vec<u8>,
			pending_transactions: PendingTransactions,
		) -> DispatchResult {
			ensure_signed(origin)?;

			let verifier_state_update =
				VerifierStateUpdate::decode(&mut &encoded_verifier_state_update[..])
					.map_err(|_| Error::<T>::DecodeFailure)?;
			let state_root = verifier_state_update.execution_payload.state_root;
			let encoeded_light_client = <EthereumLightClientState<T>>::get()
				.ok_or(Error::<T>::EthereumLightClientNotInitialized)?;
			let mut light_client = VerifierState::decode(&mut &encoeded_light_client[..])
				.map_err(|_| Error::<T>::DecodeFailure)?;
			light_client = sync_committee_verifier::verify_sync_committee_attestation::<
				sync_committee_primitives::constants::mainnet::Mainnet,
			>(light_client, verifier_state_update)
			.map_err(|_| Error::<T>::LightClientUpdateVerificationFailed)?;

			Self::deposit_event(Event::<T>::EthereumLightClientUpdated {
				finalized_epoch: light_client.latest_finalized_epoch,
			});

			let bridge_contract = <EthereumBridgeContract<T>>::get()
				.ok_or(Error::<T>::BridgeContractNotInitialized)?;
			let mut last_nonce = <EthereumInwardNonceStore<T>>::get();

			if pending_transactions.account_proofs.is_some() {
				Self::process_finalized_blk(
					pending_transactions,
					state_root,
					bridge_contract,
					&mut last_nonce,
					Network::Ethereum,
				)?;
			}
			<EthereumInwardNonceStore<T>>::put(last_nonce);
			<EthereumLightClientState<T>>::put(light_client.encode());
			Ok(())
		}

		/// Initialize Tron light client state
		#[pallet::call_index(5)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::initialize_tron_lightclient())]
		pub fn initialize_tron_lightclient(
			origin: OriginFor<T>,
			state: TronLightClientState,
		) -> DispatchResult {
			ensure_root(origin)?;

			Self::deposit_event(Event::TronLightClientInitialized {
				last_confirmed_block_num: state.last_confirmed_block.0,
				last_confirmed_block_hash: H256::from(state.last_confirmed_block.1),
				verifier_contract: state.verifier_contract,
			});
			TronCurrentState::<T>::put(state);

			Ok(())
		}

		/// Update TRON light client and process new withdrawals
		#[pallet::call_index(6)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::tron_lightclient_update())]
		#[frame_support::transactional]
		pub fn tron_lightclient_update(
			origin: OriginFor<T>,
			encoded_tron_blocks: Vec<u8>,
		) -> DispatchResult {
			ensure_signed(origin)?;

			let tron_blocks: Vec<tron_primitives::protocol::Block> =
				scale_codec::Decode::decode(&mut &encoded_tron_blocks[..])
					.map_err(|_| Error::<T>::DecodeFailure)?;

			let mut tron_current_state =
				TronCurrentState::<T>::get().ok_or(Error::<T>::TronStateNotInitialized)?;

			let deposits = tron_current_state
				.verify_and_apply_blocks(tron_blocks)
				.map_err(|e| {
					log::error!("Tron verify error: {:?}", e);
					Error::<T>::VerifyAndApplyBlockFailed
				})?;

			let num_of_deposits = deposits.len();
			for deposit in deposits {
				if let Err(err) = Self::deposit_asset(&deposit, Network::TRON) {
					match err {
						DispatchError::Module(m_err) => {
							if m_err.index as usize == <Pallet<T>>::index() {
								if let Ok(decoded) = Error::<T>::decode(&mut &m_err.error[..]) {
									match decoded {
										Error::<T>::TokenNotRegistered => {
											Self::deposit_event(Event::InwardRemittanceRejected {
												// NOTE: We are using the block_num as a placeholder instead of actual nonce,
												// since TRON doesn't support state merkle trie, I haven't found a verifiable way to get nonce.
												nonce: tron_current_state.last_confirmed_block.0
													as Nonce,
												beneficiary: deposit.beneficiary.into(),
												amount: deposit.amount.saturated_into(),
												token_address: deposit.token_address,
												network: Network::TRON,
											});
										}
										_ => {}
									}
								}
							}
						}
						_ => return Err(err),
					}
				}

				Self::deposit_event(Event::InwardRemittanceCompleted {
					// NOTE: We are using the block_num as a placeholder instead of actual nonce,
					// since TRON doesn't support state merkle trie, I haven't found a verifiable way to get nonce.
					nonce: tron_current_state.last_confirmed_block.0 as Nonce,
					beneficiary: deposit.beneficiary.into(),
					amount: deposit.amount.saturated_into(),
					token_address: deposit.token_address,
					network: Network::TRON,
				});
			}
			Self::deposit_event(Event::TronLightClientUpdate {
				last_confirmed_block_num: tron_current_state.last_confirmed_block.0,
				last_confirmed_block_hash: H256::from(tron_current_state.last_confirmed_block.1),
				num_of_deposits: num_of_deposits as u32,
			});
			TronCurrentState::<T>::put(tron_current_state);

			Ok(())
		}

		/// Bridge management for foreign assets
		#[pallet::call_index(7)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::foreign_asset_management())]
		pub fn foreign_asset_management(
			origin: OriginFor<T>,
			asset: AssetType,
			action: ManagementAction,
		) -> DispatchResult {
			ensure_root(origin.clone())?;

			match action {
				ManagementAction::RegisterForeignToken(name, sym) => {
					ensure!(
						!ForeignTokenStatusMap::<T>::contains_key(&asset),
						Error::<T>::ForeignTokenAlreadyRegistered
					);
					let id = asset.to_identifier();
					ensure!(
						!pallet_assets::Pallet::<T>::asset_exists(id.into()),
						Error::<T>::AssetIdNotUnique
					);
					let owner = <<T as frame_system::Config>::Lookup as StaticLookup>::unlookup(
						Self::account_id(),
					);
					pallet_assets::Pallet::<T>::force_create(
						origin.clone(),
						id.into(),
						owner,
						true,
						<T as pallet_assets::Config>::Balance::one(),
					)?;
					pallet_assets::Pallet::<T>::force_set_metadata(
						origin,
						id.into(),
						name.to_vec(),
						sym.to_vec(),
						18,
						false,
					)?;

					ForeignTokenStatusMap::<T>::insert(asset, ForeignTokenStatus::Active);
					Self::deposit_event(Event::<T>::ForeignAssetRegistered { id });
				}
				ManagementAction::FreezeTokenDeposits => {
					ForeignTokenStatusMap::<T>::mutate(&asset, |status| {
						if let Some(s) = status {
							*s = ForeignTokenStatus::DepositsDisabled;
						}
					});
				}
				ManagementAction::UnfreezeTokenDeposits => {
					ForeignTokenStatusMap::<T>::mutate(&asset, |status| {
						if let Some(s) = status {
							if *s == ForeignTokenStatus::DepositsDisabled {
								*s = ForeignTokenStatus::Active;
							} else if *s == ForeignTokenStatus::Frozen {
								*s = ForeignTokenStatus::WithdrawalsDisabled;
							}
						}
					});
				}
				ManagementAction::FreezeTokenWithdrawals => {
					ForeignTokenStatusMap::<T>::mutate(&asset, |status| {
						if let Some(s) = status {
							*s = ForeignTokenStatus::WithdrawalsDisabled;
						}
					});
				}
				ManagementAction::UnfreezeTokenWithdrawals => {
					ForeignTokenStatusMap::<T>::mutate(&asset, |status| {
						if let Some(s) = status {
							if *s == ForeignTokenStatus::WithdrawalsDisabled {
								*s = ForeignTokenStatus::Active;
							} else if *s == ForeignTokenStatus::Frozen {
								*s = ForeignTokenStatus::DepositsDisabled;
							}
						}
					});
				}
				ManagementAction::FreezeToken => {
					ForeignTokenStatusMap::<T>::mutate(&asset, |status| {
						if let Some(s) = status {
							*s = ForeignTokenStatus::Frozen;
						}
					});
				}
				ManagementAction::UnfreezeToken => {
					ForeignTokenStatusMap::<T>::mutate(&asset, |status| {
						if let Some(s) = status {
							*s = ForeignTokenStatus::Active;
						}
					});
				}
			}

			Ok(())
		}
	}

	impl<T: Config> Pallet<T>
	where
		<T as frame_system::Config>::AccountId: From<H160>,
		<T as pallet_assets::Config>::AssetId: From<u128>,
		<T as pallet_assets::Config>::Balance:
			From<
				<<T as pallet::Config>::Currency as Currency<
					<T as frame_system::Config>::AccountId,
				>>::Balance,
			>,
	{
		pub fn process_finalized_blk(
			finalized_txns: PendingTransactions,
			finalized_state_root: H256,
			bridge_contract_address: H160,
			last_nonce: &mut Nonce,
			network: Network,
		) -> DispatchResult {
			let verified_data = finalized_txns
				.verify(finalized_state_root, bridge_contract_address)
				.map_err(|_err| Error::<T>::StateProofVerificationFailed)?;

			for storage in verified_data {
				last_nonce.add_assign(1);
				let transfer: InwardRemittance = storage
					.try_into()
					.map_err(|()| Error::<T>::ABIDecodeFailure)?;
				ensure!(*last_nonce == transfer.nonce, Error::<T>::InvalidNonce);

				Self::deposit_asset(&transfer, network)?;

				Self::deposit_event(Event::InwardRemittanceCompleted {
					nonce: *last_nonce,
					beneficiary: transfer.beneficiary.into(),
					token_address: transfer.token_address,
					amount: transfer.amount.saturated_into(),
					network,
				});
			}
			Ok(())
		}

		#[inline]
		pub fn account_id() -> T::AccountId {
			PALLET_ID.into_account_truncating()
		}
	}
}
