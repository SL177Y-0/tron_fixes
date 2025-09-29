use super::ChainClient;
use anyhow::Result;
use evm_client::RPCClient;
use sp_core::H256;

impl ChainClient for RPCClient {
	async fn fetch_current_state(&mut self) -> Result<H256> {
		let last_finalized_hash = self.fetch_current_lightclient_state(None).await?;
		log::debug!(target:"relayer","Received last finalization hash from EVM: {:?}", last_finalized_hash);
		Ok(last_finalized_hash.0.into())
	}

	async fn fetch_last_processed_nonce(&mut self) -> Result<u64> {
		self.read_last_processed_nonce(None).await
	}

	async fn submit_inward_transfer(&mut self, journal: Vec<u8>, seal: Vec<u8>) -> Result<()> {
		self.send_inward_transfer(journal, seal).await
	}
}
