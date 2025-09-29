# BSC Bridge Pallet

This Substrate pallet implements a **light client-based bridge** mechanism for the Binance Smart Chain (BSC). It verifies BSC headers and processes inward/outward transfers between BSC and the Substrate chain.

## Overview

- **BSC Light Client**: The pallet maintains a light client state for BSC, tracking validator sets and verifying BSC headers.
- **Inward Transfers**: Events from BSC are verified using state proofs and processed on the Substrate chain.
- **Outward Transfers**: Users can register outward transfers to BSC, which are tracked and can be executed by off-chain relayers.

## BSC Finality Verification Flow

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                                                                             │
│  BSC Chain                                                                  │
│  ┌─────────────┐    ┌─────────────┐    ┌─────────────┐                     │
│  │   Block N   │    │ Block N+1   │    │ Block N+2   │                     │
│  │  (Current)  │    │ (Pending)   │    │ (Future)    │                     │
│  └──────┬──────┘    └──────┬──────┘    └──────┬──────┘                     │
│         │                  │                   │                            │
│         │                  │                   │                            │
│         ▼                  ▼                   ▼                            │
│  ┌─────────────┐    ┌─────────────┐    ┌─────────────┐                     │
│  │  Validator  │    │  Validator  │    │  Validator  │                     │
│  │  Signatures │    │  Signatures │    │  Signatures │                     │
│  └──────┬──────┘    └──────┬──────┘    └──────┬──────┘                     │
│         │                  │                   │                            │
│         │                  │                   │                            │
│         ▼                  ▼                   ▼                            │
│  ┌─────────────────────────────────────────────────────────────────────────┐
│  │                                                                         │
│  │  Off-Chain Relayer                                                     │
│  │  ┌─────────────────────────────────────────────────────────────────┐   │
│  │  │ 1. Collect BSC blocks and validator signatures                   │   │
│  │  │ 2. Wait for sufficient confirmations                             │   │
│  │  │ 3. Submit to Substrate chain via new_batch_of_bsc_blocks()      │   │
│  │  └─────────────────────────────────────────────────────────────────┘   │
│  │                                                                         │
│  └─────────────────────────────────────────────────────────────────────────┘
│                                                                             │
│         │                                                                   │
│         ▼                                                                   │
┌─────────────────────────────────────────────────────────────────────────────┐
│                                                                             │
│  Substrate Chain                                                            │
│  ┌─────────────────────────────────────────────────────────────────────────┐
│  │                                                                         │
│  │  BSC Bridge Pallet                                                     │
│  │  ┌─────────────────────────────────────────────────────────────────┐   │
│  │  │ 1. Verify BSC headers using validator signatures                │   │
│  │  │ 2. Update light client state                                     │   │
│  │  │ 3. Process state proofs for transfers                           │   │
│  │  └─────────────────────────────────────────────────────────────────┘   │
│  │                                                                         │
│  │  Storage:                                                              │
│  │  - BscLightClientCurrentState (validators, contract)                   │
│  │  - PendingBlocks (awaiting verification)                               │
│  │  - InwardTransfers/OutwardTransfers (processed transfers)              │
│  │                                                                         │
│  └─────────────────────────────────────────────────────────────────────────┘
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘

Key Steps:
1. BSC produces blocks with validator signatures
2. Relayer collects blocks and waits for confirmations
3. Relayer submits blocks to pallet via new_batch_of_bsc_blocks()
4. Pallet verifies headers and updates light client state
5. Once verified, transfers in the block are processed
```

## Architecture

The pallet implements a light client-based bridge with the following key components:

1. **BSC Light Client State**
   - Tracks current and next epoch validators
   - Stores bridge contract address
   - Verifies BSC headers using validator signatures

2. **Transfer Processing**
   - Processes inward transfers using state proofs
   - Tracks outward transfers with nonce ordering
   - Emits events for off-chain relayers

## Key Components

1. **Storage:**
   - `BscLightClientCurrentState`: Current light client state including validators
   - `PendingBlocks`: Blocks waiting for verification
   - `InwardTransfers` / `InwardNonceStore`: Tracks inbound messages
   - `OutwardTransfers` / `OutwardNonceStore`: Tracks outbound messages

2. **Events:**
   - `InwardRemittanceCompleted`: Emitted when an inward transfer is processed
   - `OutwardRemittanceRegistered`: Emitted when a new outward transfer is registered
   - `BscLightClientInitialized`: Emitted when the light client is initialized

3. **Errors:**
   - `InvalidNonce`: Nonce validation failure
   - `AmountTooLow`: Transfer amount below minimum
   - `InvalidBlsPublicKey`: Invalid validator public key
   - `LightClientNotInitialized`: Light client not set up
   - `BscHeaderVerificationFailed`: Header verification failure
   - `StateProofVerificationFailed`: State proof verification failure

## Usage

1. **Initialize Light Client**
   ```rust
   initialize_bsc_lightclient(
       origin: OriginFor<T>,
       current_epoch_header: CodecHeaderWrapper,
       bridge_contract_address: H160,
   )
   ```
   - Sets up initial light client state
   - Requires governance origin
   - Configures bridge contract address

2. **Process BSC Blocks**
   ```rust
   new_batch_of_bsc_blocks(
       origin: OriginFor<T>,
       pending_blk: PendingBlockWrapper,
       bsc_client_update: BscClientUpdateWrapper,
   )
   ```
   - Verifies new BSC blocks
   - Updates light client state
   - Processes any transfers in the block

3. **Register Outward Transfer**
   ```rust
   register_outward_transfer(
       origin: OriginFor<T>,
       amount: Balance,
   )
   ```
   - Creates a new outward transfer
   - Emits OutwardRemittanceRegistered event
   - Tracks transfer with nonce

## Security Considerations

1. **Light Client Security**
   - Relies on BSC validator signatures for header verification
   - Maintains validator set state for each epoch
   - Handles validator set updates

2. **Transfer Security**
   - Enforces nonce ordering for transfers
   - Verifies state proofs for inward transfers
   - Requires proper light client initialization

3. **Governance**
   - Light client initialization requires governance origin
   - Bridge contract address can only be set during initialization

## Setting up in a Runtime

Include the pallet in your `Cargo.toml`:

```toml
[dependencies]
pallet-bsc-bridge = { path = "../path/to/this/pallet" }
```

Then in your runtime's `lib.rs`:

```rust
/// Configure the pallet in your runtime
impl pallet_bsc_bridge::Config for Runtime {
    type RuntimeEvent = RuntimeEvent;
    type GovernanceOrigin = EnsureRoot<AccountId>;
    type Currency = Balances;
    type WeightInfo = pallet_bsc_bridge::weights::SubstrateWeight<Runtime>;
}

// Construct the runtime
construct_runtime!(
    pub enum Runtime where
        Block = Block,
        NodeBlock = opaque::Block,
        UncheckedExtrinsic = UncheckedExtrinsic,
    {
        // --snip--
        BscBridge: pallet_bsc_bridge::{Pallet, Call, Storage, Event<T>},
        // --snip--
    }
);
```

## Example Relayer Flow

1. **Initialize Light Client**
   - Submit initial BSC epoch header
   - Set bridge contract address
   - Wait for initialization confirmation

2. **Monitor BSC**
   - Track new BSC blocks
   - Collect state proofs for transfers
   - Submit blocks to pallet

3. **Process Transfers**
   - For inward transfers: Monitor for completion events
   - For outward transfers: Execute corresponding actions on BSC
   - Maintain nonce ordering
