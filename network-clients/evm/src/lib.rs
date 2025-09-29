pub use bridge_common::Network;
use ethers::contract::abigen;
use ethers::prelude::rand::thread_rng;
use ethers::prelude::{
	Address, Block, BlockId, EIP1186ProofResponse, Middleware, MiddlewareBuilder, Provider, Signer,
	SignerMiddleware, TxHash, H256,
};
use ethers::providers::Ws;
use ethers::signers::LocalWallet;
use ethers::types::U64;
use std::sync::Arc;

abigen!(BridgeContract, "../../contracts/abi/bridge_contract.json");

pub struct RPCClient {
	pub bridge_contract_address: Address,
	pub provider: SignerMiddleware<Provider<Ws>, LocalWallet>,
	pub contract: BridgeContract<SignerMiddleware<Provider<Ws>, LocalWallet>>,
}

impl RPCClient {
	pub async fn new(
		rpc_url: &str,
		bridge_contract: Address,
		signer_private_key: Option<String>,
		network: Network,
	) -> anyhow::Result<Self> {
		let provider = Provider::<Ws>::connect(rpc_url).await?;

		let wallet = match signer_private_key {
			None => LocalWallet::new(&mut thread_rng()),
			Some(x) => x.parse::<LocalWallet>()?,
		};
		let wallet = match network {
			Network::BSC => wallet.with_chain_id(97u64),
			Network::Ethereum => wallet.with_chain_id(1u64),
			_ => unimplemented!(),
		};
		log::info!("Initialized EVM client with signer: {}", wallet.address());
		let provider = provider.with_signer(wallet);
		let contract = BridgeContract::new(bridge_contract, Arc::new(provider.clone()));
		Ok(Self {
			bridge_contract_address: bridge_contract,
			provider,
			contract,
		})
	}

	pub async fn get_storage_value_at(
		&self,
		storage_slot: H256,
		at: Option<BlockId>,
	) -> anyhow::Result<H256> {
		Ok(self
			.provider
			.get_storage_at(self.bridge_contract_address, storage_slot, at)
			.await?)
	}

	pub async fn get_block_number(&self) -> anyhow::Result<U64> {
		Ok(self.provider.get_block_number().await?)
	}

	pub async fn get_block(&self, id: BlockId) -> anyhow::Result<Option<Block<TxHash>>> {
		Ok(self.provider.get_block(id).await?)
	}

	pub async fn get_storage_proof(
		&self,
		keys: Vec<H256>,
		at: Option<BlockId>,
	) -> anyhow::Result<EIP1186ProofResponse> {
		Ok(self
			.provider
			.get_proof(self.bridge_contract_address, keys, at)
			.await?)
	}

	pub async fn send_inward_transfer(
		&self,
		journal: Vec<u8>,
		seal: Vec<u8>,
	) -> anyhow::Result<()> {
		let call = self.contract.bridge_with_verification(
			ethers::core::types::Bytes::from(seal),
			ethers::core::types::Bytes::from(journal),
		);
		match call.call().await {
			Ok(_) => {
				let tx = call.send().await?;
				println!("EVM Transaction sent: {:?}", tx.tx_hash());
				let receipt = tx
					.await?
					.ok_or(anyhow::anyhow!("Waiting for block inclusion failed"))?;
				println!("Transaction mined in block: {:?}", receipt.block_number);
			}
			Err(err) => {
				println!("Execution simulation failed: {:?}", err);
			}
		}

		Ok(())
	}

	/// Returns the last processed inward nonce from EVM Bridge contract
	pub async fn read_last_processed_nonce(&self, at: Option<BlockId>) -> anyhow::Result<u64> {
		let call = self.contract.last_inward_nonce();
		Ok(match at {
			Some(block_id) => call.block(block_id).await?,
			None => call.await?,
		})
	}

	/// Returns the last finalized hash from EVM smart contract
	pub async fn fetch_current_lightclient_state(
		&self,
		at: Option<BlockId>,
	) -> anyhow::Result<H256> {
		let call = self.contract.last_finalized_hash();
		Ok(H256::from(match at {
			Some(block_id) => call.block(block_id).await?,
			None => call.await?,
		}))
	}

	/// Reads the Outgoing nonce from EVM bridge contract
	pub async fn read_last_outgoing_nonce(&self, at: Option<BlockId>) -> anyhow::Result<u64> {
		let call = self.contract.outward_nonce();
		Ok(match at {
			Some(block_id) => call.block(block_id).await?,
			None => call.await?,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::RPCClient;
	use bridge_common::{InwardRemittance, PendingTransactions};
	use ethers::prelude::BlockNumber;
	#[tokio::test]
	pub async fn test_sending_transaction() {
		let client = RPCClient::new(
            "wss://aged-proportionate-theorem.bsc-testnet.quiknode.pro/ae2ed64cefbd4b6bba8bbf14f557ef0b3f127c69",
            "0x1bF78EB2CD6C6112f1aE5f121dC3F610056e3d32".parse().unwrap(),
            Some("0x5fb92d6e98884f76de468fa3f6278f8807c48bebc13595d45af5bdc4da702133".parse().unwrap()),
            Network::BSC,
        ).await.unwrap();
		let latest_blk = client.get_block_number().await.unwrap();
		let block = client
			.get_block(BlockId::Number(BlockNumber::Number(latest_blk)))
			.await
			.unwrap()
			.unwrap();
		let hash = block.hash.unwrap();

		let nonces = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
		for nonce in &nonces {
			let keys = bridge_common::compute_storage_keys(*nonce);
			let amount = client
				.get_storage_value_at(keys[1], Some(BlockId::Hash(hash)))
				.await
				.unwrap();
			let proofs = client
				.get_storage_proof(Vec::from(keys), Some(BlockId::Hash(hash)))
				.await
				.unwrap();
			let account_proofs = proofs
				.account_proof
				.into_iter()
				.map(|proof| proof.to_vec())
				.collect::<Vec<Vec<u8>>>();
			let storage_proofs = proofs
				.storage_proof
				.into_iter()
				.map(|proof| {
					proof
						.proof
						.into_iter()
						.map(|bytes| bytes.to_vec())
						.collect::<Vec<Vec<u8>>>()
				})
				.collect::<Vec<Vec<Vec<u8>>>>();

			let temp = PendingTransactions {
				at_hash: hash,
				nonces: vec![*nonce],
				account_proofs: Some(account_proofs),
				storage_proofs: Some(storage_proofs),
			};

			let (contract_storge_root, nonces, storage_proofs) =
				bridge_common::verify_contract_account_state(
					client.bridge_contract_address.0.into(),
					temp.clone(),
					block.state_root,
				)
				.expect("Preemptive Check failed: For verifying contract account state");
			let verified_transfer = bridge_common::verify_contract_storage_proofs(
				contract_storge_root,
				vec![*nonce],
				storage_proofs,
			)
			.expect("Preemptive Check failed: For verifying storage proofs.");

			let transfer: InwardRemittance = verified_transfer[0].clone().try_into().unwrap();
			assert_eq!(*nonce, transfer.nonce);
			println!("nonce: {}, amount: {}", nonce, transfer.amount)
		}
	}

	#[tokio::test]
	pub async fn test_fetching_storage_keys() {
		let client = RPCClient::new(
			"wss://multi-wiser-panorama.bsc-testnet.quiknode.pro/8d70407f9340243e83372aac83df81bf6eec6209",
			"0x3Af78EBb76E35568205eC8563BEFA6F790Cf19e0".parse().unwrap(),
			Some("0x5fb92d6e98884f76de468fa3f6278f8807c48bebc13595d45af5bdc4da702133".parse().unwrap()),
			Network::BSC,
		).await.unwrap();

		let storage_keys: Vec<H256> = vec![

										  "0x980f427e00e74f6d338adfccc7468518c8c8ea00836d0dce98c5fe154e17bf2b".parse().unwrap(),
			"0x980f427e00e74f6d338adfccc7468518c8c8ea00836d0dce98c5fe154e17bf2c".parse().unwrap(),
			"0x980f427e00e74f6d338adfccc7468518c8c8ea00836d0dce98c5fe154e17bf2d".parse().unwrap()
		];
		let proofs = client.get_storage_proof(storage_keys,None).await.unwrap();
		println!("{:?}", proofs);
	}

}
