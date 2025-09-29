# BSC Relayer

A Rust program that relays transfers from Binance Smart Chain (BSC) to Gradium along with storage read proofs.

## Overview

This relayer is responsible for:
- Monitoring new blocks on BSC
- Processing transfers from BSC to Gradium
- Providing storage read proofs for verification
- Updating the BSC light client state on Gradium

## Prerequisites

- Rust toolchain
- Access to BSC RPC endpoint
- Access to Gradium WS RPC endpoint
- Gradium relayer account seed phrase

## Configuration

The relayer requires the following command-line arguments:

- `--bsc-bridge-contract`: Address of the BSC bridge contract
- `--bsc-rpc-url`: BSC RPC URL
- `--gradium-rpc-url`: Gradium WebSocket RPC URL
- `--gradium-seed-phrase`: Gradium relayer account seed phrase
- `--max-transfers-per-batch`: Maximum number of transfers to process in a batch (default: 5)

## Usage

```bash
bsc-relayer \
  --bsc-bridge-contract <CONTRACT_ADDRESS> \
  --bsc-rpc-url <BSC_RPC_URL> \
  --gradium-rpc-url <GRADIUM_WS_URL> \
  --gradium-seed-phrase <SEED_PHRASE> \
  [--max-transfers-per-batch <NUMBER>]
```

## Features

- Real-time block monitoring on BSC
- Automatic processing of transfers in batches
- Storage proof generation for verification
- BSC light client state updates
- Configurable batch size for transfer processing

## Architecture

The relayer:
1. Subscribes to new blocks on BSC
2. For each new block:
   - Fetches block headers and extra data
   - Processes pending transfers
   - Generates storage proofs
   - Updates the BSC light client state on Gradium
   - Sends inward transfers with proofs

## Error Handling

The relayer includes comprehensive error handling for:
- RPC connection issues
- Block fetching failures
- Storage proof generation errors
- Transfer processing errors
- Light client state verification

## Logging

The relayer uses the `log` crate for logging. Log levels can be configured using the `RUST_LOG` environment variable.

## Security Considerations

- Keep your seed phrase secure and never share it



