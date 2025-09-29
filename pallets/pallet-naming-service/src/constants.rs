/// Constants of naming service
pub const MAX_NAME_LENGTH: u32 = 63;
pub const MAX_OPERATORS: u32 = 4;
pub const MAX_NETWORKS: u32 = 32;
pub const MAX_HASH_SIZE: u32 = 32;
pub const MAX_TEXT_KEY: u32 = 32;
pub const MAX_TEXT_VAL: u32 = 256;
pub const MAX_TEXT_RECORDS: u32 = 32;
pub const COMMITMENT_DURATION: u32 = 7200; // blocks
/// Grace period after expiry during which a domain can still be renewed.
pub const RENEWAL_GRACE_PERIOD: u32 = 7200; // blocks

/// Additional constants for pricing calculations
/// Number of blocks considered to represent one year for pricing purposes. This
/// assumes a 6-second block time (matching the runtime `MILLISECS_PER_BLOCK`).
/// Adjust in the runtime if block time changes.
pub const BLOCKS_PER_YEAR: u32 = 365 * 24 * 60 * 10; //  blocks
/// Duration of the premium Dutch-auction phase after the grace period (21 days).
pub const AUCTION_DURATION: u32 = 21 * 24 * 60 * 10; // blocks
/// Number of blocks in one day (assuming 6-second blocks)
pub const BLOCKS_PER_DAY: u32 = 24 * 60 * 10; // 14,400 blocks
