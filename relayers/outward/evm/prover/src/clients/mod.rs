use anyhow::Result;
use sp_core::H256;

/// Common trait for all chain clients
pub trait ChainClient {
	/// Fetch the current state from the chain
	async fn fetch_current_state(&mut self) -> Result<H256>;

	/// Fetch the last processed nonce from the chain
	async fn fetch_last_processed_nonce(&mut self) -> Result<u64>;

	/// Send an inward transfer to the chain
	async fn submit_inward_transfer(&mut self, journal: Vec<u8>, seal: Vec<u8>) -> Result<()>;
}

#[cfg(feature = "evm")]
pub mod evm;

#[cfg(feature = "tron")]
pub mod tron;
