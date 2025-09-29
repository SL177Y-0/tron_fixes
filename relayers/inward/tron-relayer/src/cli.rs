use clap::Parser;
/// ZK prover program for proving Substrate finality proofs and state read proofs to BSC
#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
pub(crate) struct Args {
	/// TRON RPC URL ( http or ws )
	#[arg(
		short,
		long,
		default_value = "chaotic-quiet-spring.tron-mainnet.quiknode.pro"
	)]
	pub tron_rpc_url: String,

	/// RPC Auth token (Optional)
	#[arg(
		short,
		long,
		default_value = "2bd2f67e53ffeed2684df9d5c68c2aa7770a9b34"
	)]
	pub tron_rpc_token: String,

	/// EVM Bridge Contract address
	#[arg(short, long)]
	pub bridge_contract_address: String,

	/// Gradium Websocket URL
	#[arg(short, long)]
	pub gradium_rpc_url: String,

	/// Gradium Signer private key mnemonic
	#[arg(short, long)]
	pub gradium_signer_mnemonic: String,

	/// TRON Signer private key
	#[arg(short, long)]
	pub gradium_signer_private_key: String,

	/// Seconds after which a batch of blocks are collected from TRON RPC
	#[arg(short, long, default_value = "90")]
	pub polling_interval: u64,

	/// Number of blocks per batch to process, automatically sets to 50, minimum is 30
	#[arg(short, long, default_value = "50")]
	pub num_of_block_per_batch: i64,
}
