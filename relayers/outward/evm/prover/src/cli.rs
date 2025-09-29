use bridge_common::Network;
use clap::Parser;
/// ZK prover program for proving Substrate finality proofs and state read proofs to target chains
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
pub(crate) struct Args {
	/// Network
	#[arg(short, long)]
	pub network: Network,

	/// Gradium Websocket URL
	#[arg(short, long)]
	pub gradium_rpc_url: String,

	/// Maximum number of blocks to search for Grandpa justifications
	/// Higher range equals higher proving time
	#[arg(short, long, default_value = "1000")]
	pub max_block_range: u32,

	// EVM-specific arguments
	#[cfg(feature = "evm")]
	#[arg(short, long)]
	/// EVM RPC URL ( http or ws )
	pub evm_rpc_url: String,

	#[arg(short, long)]
	/// EVM Bridge Contract address
	pub bridge_contract_address: String,

	#[arg(short, long)]
	/// EVM Signer private key, Format: (0xdeadbeef)
	pub signer_private_key: String,

	// TRON-specific arguments
	#[cfg(feature = "tron")]
	#[arg(short, long)]
	/// TRON gRPC URL
	pub tron_rpc_url: String,

	#[cfg(feature = "tron")]
	#[arg(short, long)]
	/// TRON API key for authentication
	pub tron_api_key: String,
}
