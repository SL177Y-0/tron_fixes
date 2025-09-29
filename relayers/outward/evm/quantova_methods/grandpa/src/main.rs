use ethers_core::abi::AbiEncode;
use grandpa::GrandpaLightClient;
use grandpa_primitives::{GrandpaProverInput, GrandpaProverOutput};
use scale_codec::{Decode};
use primitive_types::{H160};
use risc0_zkvm::guest::env;

/// Gradium header type
pub type GradiumHeader = sp_runtime::generic::Header<u32, sp_runtime::traits::BlakeTwo256>;

fn main() {
    // read state of contract and the new batch
    let encoded_input: Vec<u8> = env::read();

    let input: GrandpaProverInput<GradiumHeader> =
        GrandpaProverInput::decode(&mut encoded_input.as_slice()).unwrap();
    let mut grandpa_lightclient = GrandpaLightClient::initialize(input.initial_state.clone(), input.network);
    let verified_nonces = grandpa_lightclient.next_batch(input.batch.clone()).unwrap();

    let mut verified_transfers = Vec::new();
    for (_, encoded_storage_value) in verified_nonces {
        let remittance = bridge_common::OutwardRemittance::<H160,u128>::decode(&mut encoded_storage_value.as_slice()).unwrap();
        verified_transfers.push(remittance.to_tuple());
    }

    // Here we prove the last_finalized_hash from BSC from which the finality is proved until the
    // latest_finalized_hash
    let output = GrandpaProverOutput {
        last_finalized_hash: input.initial_state.latest_hash,
        verified_transfers,
        // BSC contract will store this hash, and lightclient will check from here for the next batch.
        latest_finalized_hash: grandpa_lightclient.consensus_state.latest_hash,
    };

    // write public output to the journal using ABI encoding, we are not using parity encoding here.
    env::commit_slice(&<GrandpaProverOutput as AbiEncode>::encode(output));
}
