use super::ChainClient;
use anyhow::Result;
use sp_core::H256;
use tron_client::TronGrpcClient;

impl ChainClient for TronGrpcClient {
	async fn fetch_current_state(&mut self) -> Result<H256> {
		self.get_grandpa_last_finalized_hash().await
	}

	async fn fetch_last_processed_nonce(&mut self) -> Result<u64> {
		self.get_last_processed_nonce().await
	}

	async fn submit_inward_transfer(&mut self, journal: Vec<u8>, seal: Vec<u8>) -> Result<()> {
		self.send_inward_transfer(journal, seal).await
	}
}
