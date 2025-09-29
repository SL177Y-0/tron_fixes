# Multi-Chain Host Relay with Zero-Knowledge Proofs

This repository contains the implementation that uses zero-knowledge proofs to verify Grandpa finality proofs. The system enables secure cross-chain communication between Gradium and various target chains (EVM and TRON).

## Architecture Overview

```mermaid
graph TD
    A[Gradium Network] -->|Finalized Blocks| B[Host Relay]
    B -->|1. Subscribe to Finalized Blocks| C[Block Subscription]
    C -->|2. Fetch Finality Proofs| D[Finality Proof Collection]
    D -->|3. Generate ZK Proof| E[RISC0 Prover]
    E -->|4. Verify Proof| F[Proof Verification]
    F -->|5. Submit to Target Chain| G[Target Chain]
    
    subgraph "Zero-Knowledge Proof Generation"
        H[Guest Program] -->|Verify Finality| I[Grandpa Light Client]
        I -->|Verify Transfers| J[Transfer Verification]
        J -->|Output| K[Proof Output]
    end
    
    D -->|Input| H
    K -->|Output| F
```

## Components

### 1. Host Relay
- Connects to both Gradium and target chains (EVM/TRON)
- Monitors finalized blocks on Gradium
- Manages the relay process and proof generation

### 2. Grandpa Light Client
- Implements the Grandpa consensus verification logic
- Verifies finality proofs between block ranges
- Maintains the consensus state

### 3. Zero-Knowledge Proof System
- Uses RISC0 for generating zero-knowledge proofs
- Guest program verifies:
  - Finality proofs from Grandpa consensus
  - Outward transfer proofs
  - State transitions

### 4. Target Chain Integration
- Submits verified proofs to target chains (EVM/TRON)
- Updates the light client state
- Processes verified transfers

## Workflow

1. **Block Monitoring**
   - Subscribe to finalized blocks on Gradium
   - Track the latest finalized block

2. **Proof Collection**
   - Fetch finality proofs from last accepted block
   - Collect storage proofs for pending transfers
   - Prepare prover input with consensus state

3. **Zero-Knowledge Proof Generation**
   - Initialize Grandpa light client with current state
   - Verify finality proofs and transfers
   - Generate proof using RISC0

4. **Proof Verification**
   - Verify the generated proof
   - Extract verified transfers and state updates

5. **Target Chain Submission**
   - Submit proof and verified transfers to target chain
   - Update light client state

## Technical Details

### Zero-Knowledge Proof Components
- **Guest Program**: Implements verification logic in RISC-V
- **Prover**: Generates proofs using RISC0
- **Verifier**: Validates proofs on-chain

### State Management
- Maintains last processed nonce
- Tracks pending transfers
- Updates light client state

### Security Considerations
- Zero-knowledge proofs ensure trustless-ness of bridge
- Verifiable on-chain without verifying expensive heavy grandpa finality verification

## Getting Started

### Building with Different Chain Support

The prover supports different target chains through mutually exclusive feature flags. You must choose exactly one chain to target:

1. **EVM Support (default)**
   ```bash
   cargo build --release  # EVM is enabled by default
   # or explicitly:
   cargo build --release --features evm
   ```

2. **TRON Support**
   ```bash
   # Must disable default features to avoid EVM
   cargo build --release --features tron --no-default-features
   ```

3. **With CUDA Support**
   ```bash
   # For EVM with CUDA
   cargo build --release --features "evm cuda"
   
   # For TRON with CUDA
   cargo build --release --features "tron cuda" --no-default-features
   ```

Note: EVM and TRON features are mutually exclusive - you cannot enable both simultaneously.

### Configuration

Configure environment variables based on your chosen target chain:

For EVM:
```bash
export EVM_RPC_URL="your_evm_rpc_url"
export GRADIUM_RPC_URL="your_gradium_rpc_url"
export BRIDGE_CONTRACT_ADDRESS="your_contract_address"
export SIGNER_PRIVATE_KEY="your_private_key"
```

For TRON:
```bash
export TRON_RPC_URL="your_tron_rpc_url"
export GRADIUM_RPC_URL="your_gradium_rpc_url"
export TRON_API_KEY="your_tron_api_key"
export TRON_BRIDGE_CONTRACT_ADDRESS="your_contract_address"
```

### Running the Relay

```bash
# For EVM (default)
cargo run -r

# For TRON
cargo run -r --features tron --no-default-features

# With CUDA support
cargo run -r --features "evm cuda"  # for EVM
cargo run -r --features "tron cuda" --no-default-features  # for TRON
```
