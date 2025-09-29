// Substrate
use crate::service::HostFunctions;
use quantova_runtime::RuntimeApi;

#[cfg(feature = "runtime-benchmarks")]
pub use quantova_runtime::opaque::Block;

#[cfg(not(feature = "runtime-benchmarks"))]
pub use quantova_runtime::Block;

/// A specialized `WasmExecutor` intended to use across substrate node. It provides all required
/// HostFunctions.
pub type RuntimeExecutor = sc_executor::WasmExecutor<HostFunctions>;
/// Full backend.
pub type FullBackend = sc_service::TFullBackend<Block>;
/// Full client.
pub type FullClient = sc_service::TFullClient<Block, RuntimeApi, RuntimeExecutor>;
pub type FullSelectChain = sc_consensus::LongestChain<FullBackend, Block>;
pub type GrandpaLinkHalf = sc_consensus_grandpa::LinkHalf<Block, FullClient, FullSelectChain>;

/// The transaction pool type definition.
pub type TransactionPool = sc_transaction_pool::TransactionPoolHandle<Block, FullClient>;
