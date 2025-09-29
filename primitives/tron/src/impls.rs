use crate::{encode_tron_address, protocol, MaxWitnessPermissionKeys};
use crate::protocol::transaction::contract::ContractType as CType;
use crate::protocol::{Transaction};
use crate::traits::BlockVerification;
use crate::{MaxExpectedValidators, MaxExpectedVoters, TronLightClientState, SR};
use anyhow::{anyhow, Result};
use byteorder::{BigEndian, ByteOrder};
use prost::Message;
use sp_runtime::{BoundedBTreeMap, BoundedVec, traits::Get};
use sp_core::H160;
use sp_std::collections::btree_map::BTreeMap;
use sp_std::vec;
use sp_std::vec::Vec;
use crate::bridge_common; // use local shim

/// Metadata for a block to avoid recomputing hashes and encoding
#[derive(Debug)]
struct BlockMeta<'a> {
	hash: [u8; 32],
	parent: [u8; 32],
	witness: SR,
	number: i64,
	block_ref: &'a protocol::Block,
}

impl<'a> BlockMeta<'a> {
	fn new(block: &'a protocol::Block, encoding_buffer: &mut Vec<u8>) -> Result<Self> {
		let header = block
			.block_header
			.as_ref()
			.ok_or_else(|| anyhow!("Block missing header"))?;
		let raw_data = header
			.raw_data
			.as_ref()
			.ok_or_else(|| anyhow!("Block header missing raw data"))?;

		// Reuse buffer for encoding to compute raw_hash
		encoding_buffer.clear();
		raw_data
			.encode(&mut *encoding_buffer)
			.map_err(|e| anyhow!(e))?;
		let raw_hash = sp_core::hashing::sha2_256(&encoding_buffer);

		// Construct TRON block hash: 8 bytes number big-endian + last 24 bytes of raw_hash
		let mut block_id = [0u8; 32];
		BigEndian::write_i64(&mut block_id[0..8], raw_data.number);
		block_id[8..].copy_from_slice(&raw_hash[8..]);

		let mut parent = [0u8; 32];
		parent.copy_from_slice(&raw_data.parent_hash);

		let mut witness = [0u8; 21];
		witness.copy_from_slice(&raw_data.witness_address);

		Ok(Self {
			hash: block_id,
			parent,
			witness,
			number: raw_data.number,
			block_ref: block,
		})
	}
}

const ACTIVE_WITNESS_COUNT: usize = 27; // Number of active super representatives
const SUN_PER_TRX: i64 = 1_000_000; // SUN per TRX
const MAINTENANCE_INTERVAL_MS: i64 = 6 * 60 * 60 * 1000;

impl TronLightClientState {
	/// Checks if a maintenance period has been reached based on block timestamp and applies
	/// maintenance operations if needed. Maintenance occurs every 6 hours (21,600,000 ms)
	/// and updates the active witness list based on accumulated vote deltas.
	///
	/// # Arguments
	/// * `block` - The TRON block to check for maintenance trigger
	///
	/// # Returns
	/// `Result<()>` indicating success or failure of maintenance operations
	pub fn check_maintenance_period(&mut self, block: &protocol::Block) -> Result<()> {
		// -------- Deterministic maintenance boundary based on timestamp --------
		if let Some(header) = &block.block_header {
			if let Some(raw) = &header.raw_data {
				let ts = raw.timestamp;
				if ts >= self.next_maintenance_time {
					println!(
						"[Maintenance] trigger ts={} next_boundary={} (diff={})",
						ts,
						self.next_maintenance_time,
						ts - self.next_maintenance_time
					);
					while ts >= self.next_maintenance_time {
						println!("[Maintenance] applying at boundary {}", self.next_maintenance_time);
						self.apply_maintenance()?;
						self.next_maintenance_time += MAINTENANCE_INTERVAL_MS;
					}
				}
			}
		}

		Ok(())
	}

	/// Process transactions from a block that has been confirmed
	fn process_block_transactions(
		&mut self,
		block: &protocol::Block,
	) -> Result<Vec<bridge_common::InwardRemittance>> {
		// Process transactions in this block for votes
		println!("Processing block: {}",block.block_header.as_ref().unwrap().raw_data.as_ref().unwrap().number);
		let mut deposit_events = Vec::new();
		let transactions = &block.transactions;

		let mut break_loop = false;
		// Process each transaction for votes
		for transaction in transactions.into_iter() {
			// Compute a simple tx id for logging
			let tx_id = sp_core::hashing::sha2_256(&transaction.encode_to_vec());
			println!("Processing txn: {}",hex::encode(tx_id));
			// ----------------------- V1 UNFREEZE: CLEAR VOTES -----------------
			if let Some(owners) = self.extract_unfreeze_v1_vote_clears(&transaction) {
				for owner in owners.into_iter() {
					// Clear all votes for this owner without changing TP
					self.apply_vote_replacement(owner, BTreeMap::new())?;
				}
				break_loop = true;
			}
			// ----------------------- UN-STAKE/STAKE EVENTS -----------------
			if let Some(stake_events) = self.extract_stake_info(&transaction) {
				for (owner, delta_tp) in stake_events {
					self.adjust_tron_power(owner, delta_tp)?;
				}
				break_loop = true;
			}
			// ----------------------- VOTE EVENTS ---------------------------
			if let Some(votes) = self.extract_vote_info(&transaction) {
				// Group by voter (TRON has single voter per VoteWitnessContract, but be safe)
				let mut grouped: BTreeMap<SR, BTreeMap<SR, i64>> = BTreeMap::new();
				for (voter, candidate, vote_count) in votes {
					let mut voter_arr = [0u8; 21];
					let mut candidate_arr = [0u8; 21];
					voter_arr.copy_from_slice(&voter);
					candidate_arr.copy_from_slice(&candidate);
					let entry = grouped.entry(voter_arr).or_insert_with(BTreeMap::new);
					let acc = entry.entry(candidate_arr).or_insert(0);
					*acc = vote_count; // replacement semantics; last one wins if duplicates
				}
				println!("[Vote] tx={} grouped assignments: {} voters", hex::encode(tx_id), grouped.len());
				for (voter_addr, assignments) in grouped.into_iter() {
					println!(
						"[Vote] applying replacement voter={} assignments={:?}",
						encode_tron_address(&voter_addr),
						assignments
					);
					self.apply_vote_replacement(voter_addr, assignments)?;
				}
				break_loop = true;
			}

			// ----------------------- DEPOSIT EVENTS ------------------------
			if let Some(inward_remittance) = self.extract_deposit_info(&transaction) {
				deposit_events.push(inward_remittance);
			}

			// ----------------------- PERMISSION UPDATE EVENTS ------------------------
			if let Some((owner, witness_key)) = self.extract_permission_update_info(&transaction) {
				self.process_permission_update(owner, witness_key);
			}
			// ----------------------- WITNESS CREATE EVENTS -------------------------
			if let Some(owner_vec) = self.extract_witness_create_info(&transaction) {
				if owner_vec.len() == 21 {
					let mut owner_arr = [0u8; 21];
					owner_arr.copy_from_slice(&owner_vec);
					if !self.votes.contains_key(&owner_arr) {
						self.votes
							.try_insert(owner_arr, 0)
							.expect("Failed to insert vote: More than hardlimt of keys");
					}
					// Also track the new witness in the full SR list if missing
					if !self.sr_candidates.contains(&owner_arr) {
						self
							.sr_candidates
							.try_push(owner_arr)
							.expect("Failed to insert SR: More SRs than MaxExpectedValidators");
					}
				}
			}
			if break_loop {
				// panic!("Interesting transaction detected")
			}
		}
		Ok(deposit_events)
	}

	/// Processes a change in voting from a specific voter to a candidate witness.
	/// Updates the voter's vote assignments and accumulates vote deltas for the next maintenance period.
	///
	/// # Arguments
	/// * `voter_arr` - The 21-byte TRON address of the voter
	/// * `candidate` - The 21-byte TRON address of the candidate witness being voted for
	/// * `new_votes` - The new total number of votes to assign to this candidate
	pub fn process_vote_change(&mut self, voter_arr: SR, candidate: SR, new_votes: i64) {
		// Get previous votes from this voter to this candidate
		let prev_votes = match self.voter_votes.get_mut(&voter_arr) {
			Some(voter_votes) => voter_votes.get(&candidate).copied().unwrap_or(0),
			None => {
				let empty_map: BoundedBTreeMap<SR, i64, MaxExpectedValidators> =
					BoundedBTreeMap::new();
				self.voter_votes
					.try_insert(voter_arr, empty_map)
					.expect("Failed to insert voter map: More voters than hardlimit");
				0
			}
		};
		let voter_votes = self
			.voter_votes
			.get_mut(&voter_arr)
			.expect("This is a bug!");

		// Remove previous votes and add new votes
		let delta = new_votes - prev_votes;
		if delta != 0 {
			println!(
				"[VoteChange] voter={} candidate={} prev={} new={} delta={}",
				hex::encode(voter_arr),
				hex::encode(candidate),
				prev_votes,
				new_votes,
				delta
			);
			// Update voter's votes for this candidate (immediate account state)
			if new_votes == 0 {
				voter_votes.remove(&candidate);
				if voter_votes.is_empty() {
					self.voter_votes.remove(&voter_arr);
				}
			} else {
				voter_votes
					.try_insert(candidate, new_votes)
					.expect("Failed to insert vote: More than hardlimit keys in voter_votes");
			}

			// Accumulate delta for candidate; will be applied during next maintenance
			let mut entry = self.vote_deltas.get(&candidate).copied().unwrap_or(0);
			entry += delta;
			self.vote_deltas
				.try_insert(candidate, entry)
				.expect("More than expected number of vote delta keys");
			println!(
				"[VoteChange] accumulated vote_deltas candidate={} total_delta={}",
				hex::encode(candidate),
				entry
			);
		}
	}

	/// Apply a full vote replacement for a voter. Enforces TP clamp and clears omitted candidates.
	fn apply_vote_replacement(&mut self, voter: SR, new_assignments: BTreeMap<SR, i64>) -> anyhow::Result<()> {
		// Compute the voter's available TP (treat missing as 0)
		let voter_tp = self.voter_tp.get(&voter).copied().unwrap_or(0);
		// Sum requested votes (already in SUN units from transaction)
		let mut requested_total: i64 = 0;
		for v in new_assignments.values() { requested_total = requested_total.saturating_add(*v); }
		// Clamp by TP: if requested_total > TP, scale down proportionally using floor per-candidate.
		let scaled_assignments: BTreeMap<SR, i64> = if requested_total > voter_tp && requested_total > 0 && voter_tp > 0 {
			// Scale down proportionally when voter tries to vote more than their TP
			println!("[VoteReplace] Scaling down votes: requested={} > tp={}, scaling proportionally", requested_total, voter_tp);
			let scale_factor = voter_tp as f64 / requested_total as f64;
			let mut scaled = BTreeMap::new();
			for (candidate, votes) in new_assignments {
				let scaled_votes = (votes as f64 * scale_factor).floor() as i64;
				if scaled_votes > 0 {
					scaled.insert(candidate, scaled_votes);
				}
			}
			scaled
		} else if requested_total > 0 && voter_tp == 0 {
			// If voter has 0 TP but is trying to vote, clear all votes instead of failing
			println!("[VoteReplace] Voter {} has 0 TP but trying to vote {} - clearing all votes", hex::encode(voter), requested_total);
			BTreeMap::new()
		} else {
			println!(
				"[VoteReplace] voter={} requested_total={} tp={} assignments={:?}",
				hex::encode(voter),
				requested_total,
				voter_tp,
				new_assignments
			);
			new_assignments
		};

		// Build the set of all candidates previously voted by this voter
		let previously = self
			.voter_votes
			.get(&voter)
			.cloned()
			.unwrap_or_else(|| BoundedBTreeMap::new());

		// Apply new assignments
		for (cand, amt) in scaled_assignments.iter() {
			self.process_vote_change(voter, *cand, *amt);
		}

		// Zero any candidates that were previously voted but are not in the new map
		for (cand, _old) in previously.into_iter() {
			if !scaled_assignments.contains_key(&cand) {
				println!(
					"[VoteReplace] voter={} zeroing candidate={}",
					hex::encode(voter),
					hex::encode(cand)
				);
				self.process_vote_change(voter, cand, 0);
			}
		}
		Ok(())
	}

	/// Adjust a voter's TRON Power by delta, and proportionally reduce votes if TP decreases
	fn adjust_tron_power(&mut self, owner: SR, delta_tp: i64) -> anyhow::Result<()> {
		let current_tp = self.voter_tp.get(&owner).copied().unwrap_or(0);
		let new_tp = current_tp.saturating_add(delta_tp).clamp(0,i64::MAX);
		// Update TP map
		self.voter_tp
			.try_insert(owner, new_tp)
			.expect("Failed to insert voter TP: more voters than expected");
		println!(
			"[TPAdjust] owner={} prev_tp={} delta_tp={} new_tp={}",
			hex::encode(owner),
			current_tp,
			delta_tp,
			new_tp
		);
		// If TP decreased, proportionally reduce existing assignments
		if delta_tp < 0 {
			let assignments = match self.voter_votes.get(&owner) {
				Some(m) => m.clone(),
				None => return Ok(()),
			};
			let mut total: i64 = 0;
			for (_c, v) in assignments.iter() { total = total.saturating_add(*v); }
			if total == 0 {return Ok(()) }
			// Convert TP from SUN to TRX before using it as target for votes
			let target_total_trx = (new_tp / SUN_PER_TRX).max(0);
			if total <= target_total_trx { return Ok(()) }
			// Scale down proportionally to target_total (in TRX) using floor per-candidate
			let tp_target = target_total_trx as i128;
			let total_i = total as i128;
			let mut scaled: BTreeMap<SR, i64> = BTreeMap::new();
			for (cand, amt) in assignments.iter() {
				let share = ((*amt as i128) * tp_target / total_i) as i64; // floor
				scaled.insert(*cand, share.max(0));
			}
			// Apply scaled replacement
			println!(
				"[TPAdjust] owner={} downscale assignments prev_total={} target_total={} scaled={:?}",
				hex::encode(owner),
				total,
				target_total_trx,
				scaled
			);
			self.apply_vote_replacement(owner, scaled)?;
		}

		Ok(())
	}

	/// Calculate the confirmation threshold based on Super Representatives count
	pub(crate) fn get_confirmation_threshold(&self) -> usize {
		// A block is confirmed when it has been approved by 70% of the Super Representatives
		// In TRON, there are typically 27 Super Representatives, so 19 SRs (70%)
		let sr_count = self.active_witnesses.len();
		((sr_count * 7) / 10) as usize // 70%, rounded up
	}

	/// Extracts staking/unstaking information from TRON transactions.
	/// Processes FreezeBalanceV2Contract transactions to track changes in Tron Power (TP).
	///
	/// # Arguments
	/// * `tx` - The TRON transaction to analyze
	///
	/// # Returns
	/// `Some(Vec<(SR, i64)>)` containing tuples of (owner_address, delta_tp) where:
	/// - `delta_tp > 0` for freeze/stake operations (TP increases)
	/// - `delta_tp < 0` for unfreeze/unstake operations (TP decreases)
	/// Returns `None` if the transaction is not successful or contains no relevant contracts.
	pub fn extract_stake_info(&self, tx: &Transaction) -> Option<Vec<(SR, i64)>>{
		// Only process successful transactions
		if !Self::tx_succeeded(tx) { return None; }
		// Check if this transaction has contracts
		let raw_data = tx.raw_data.as_ref()?;

		// Avoid processing empty contracts
		if raw_data.contract.is_empty() {
			return None;
		}

		let mut events: Vec<(SR, i64)> = Vec::new();
		for contract in &raw_data.contract {
			if contract.r#type == CType::FreezeBalanceV2Contract as i32{
				if let Some(parameter) = &contract.parameter {
					if let Ok(params) = protocol::FreezeBalanceV2Contract::decode(&parameter.value[..]) {
						println!("[FreezeBalanceV2Contract]: owner: {}, frozen balance: {}, resource: {} ", hex::encode(&params.owner_address), params.frozen_balance, params.resource);
						let mut owner: SR = [0u8; 21];
						owner.copy_from_slice(&params.owner_address);
						let delta = params.frozen_balance;
						// Increase TP by frozen_balance
						events.push((owner, delta));
					}
				}
			}


			// FreezeBalanceContract is deprecated in TRON.
			// if contract.r#type == CType::FreezeBalanceContract as i32{
			// 	if let Some(parameter) = &contract.parameter {
			// 		if let Ok(params) = protocol::FreezeBalanceContract::decode(&parameter.value[..]) {
			// 			println!("[FreezeBalanceContract]: owner: {}, frozen balance: {}, resource: {}, frozen duration: {}, receiver address: {} ", hex::encode(&params.owner_address), params.frozen_balance, params.resource, params.frozen_duration, hex::encode(&params.receiver_address));
			// 			if params.resource == ResourceCode::TronPower as i32 {
			// 				let mut owner: SR = [0u8; 21];
			// 				owner.copy_from_slice(&params.owner_address);
			// 				let delta = params.frozen_balance;
			// 				// In TRON v1, delegated freeze contributes to the OWNER's Tron Power, not receiver
			// 				events.push((owner, delta));
			// 			}
			// 		}
			// 	}
			// }

			if contract.r#type == CType::UnfreezeBalanceV2Contract as i32 {
				if let Some(parameter) = &contract.parameter {
					if let Ok(params) = protocol::UnfreezeBalanceV2Contract::decode(&parameter.value[..]) {
						println!("[UnfreezeBalanceV2Contract]: owner: {}, unfrozen balance: {}, resource: {} ", encode_tron_address(&params.owner_address), params.unfreeze_balance, params.resource);
						let mut owner: SR = [0u8; 21];
						owner.copy_from_slice(&params.owner_address);
						let delta = params.unfreeze_balance;
						println!("[Delta]: {}",-delta);
						// Decrease TP by unfreeze_balance
						events.push((owner, -delta));
					}
				}
			}

			// v1 Unfreeze does not change TP here; votes cleared separately
		}

		if events.is_empty() { None } else { Some(events) }
	}

	/// Detect owners whose votes must be cleared due to UnfreezeBalanceContract (v1)
	/// Returns list of owners to clear votes for (no TP change should be applied).
	fn extract_unfreeze_v1_vote_clears(&self, tx: &Transaction) -> Option<Vec<SR>> {
		if !Self::tx_succeeded(tx) { return None; }
		let raw = tx.raw_data.as_ref()?;
		let mut owners: Vec<SR> = Vec::new();
		for c in &raw.contract {
			if c.r#type == CType::UnfreezeBalanceContract as i32 {
				if let Some(param) = &c.parameter {
					if let Ok(uc) = protocol::UnfreezeBalanceContract::decode(&param.value[..]) {
						let mut owner: SR = [0u8; 21];
						owner.copy_from_slice(&uc.owner_address);
						owners.push(owner);
						println!("[UnfreezeBalanceV1Contract]: owner: {} - clearing votes", hex::encode(&uc.owner_address));
					}
				}
			}
		}
		if owners.is_empty() { None } else { Some(owners) }
	}

	/// Extract voting information from a transaction
	pub fn extract_vote_info(&self, tx: &Transaction) -> Option<Vec<(Vec<u8>, Vec<u8>, i64)>> {
		// Only process successful transactions
		if !Self::tx_succeeded(tx) { return None; }
		// Check if this transaction has contracts
		let raw_data = tx.raw_data.as_ref()?;

		// Avoid processing empty contracts
		if raw_data.contract.is_empty() {
			return None;
		}

		for contract in &raw_data.contract {
			// Check if this is a VoteWitnessContract (type = 4)
			if contract.r#type == CType::VoteWitnessContract as i32 {
				// Extract parameter data
				if let Some(parameter) = &contract.parameter {
					// Decode the VoteWitnessContract protobuf message
					match protocol::VoteWitnessContract::decode(&parameter.value[..]) {
						Ok(vote_contract) => {
							let voter = vote_contract.owner_address;
							let mut votes = Vec::new();

							// Process all votes
							for vote in vote_contract.votes {
								votes.push((voter.clone(), vote.vote_address, vote.vote_count));
							}

							if !votes.is_empty() {
								return Some(votes);
							}
						}
						Err(_e) => {
							// debug::info!("Failed to decode VoteWitnessContract: {}", e);
							return None;
						}
					}
				}
			}
		}

		None
	}

	/// Check if a transaction executed successfully (both tx result and contract result)
	pub fn tx_succeeded(tx: &Transaction) -> bool {
		if tx.ret.is_empty() {
			return false;
		}

		for r in &tx.ret {
			// SUCCESS codes: tx.ret == 0, contractRet == 1
			if r.r#ret != 0 || r.contract_ret != 1 {
				return false;
			}
		}
		true
	}

	/// Compute 4-byte selector for "transferOut(address beneficiary, address token_address, uint256 amount)" once
	fn deposit_selector() -> [u8; 4] {
		let result = sp_core::hashing::keccak_256(b"transferOut(address,address,uint256)");
		[result[0], result[1], result[2], result[3]]
	}

	/// Extract deposit information if this tx is a TriggerSmartContract call to the verifier contract.
	/// Returns (beneficiary, amount, token_address)
	pub fn extract_deposit_info(
		&self,
		tx: &Transaction,
	) -> Option<bridge_common::InwardRemittance> {
		// Quick success check first
		if !Self::tx_succeeded(tx) {
			return None;
		}

		let raw_data = tx.raw_data.as_ref()?;
		for contract in &raw_data.contract {
			// TriggerSmartContract type == 31
			if contract.r#type != CType::TriggerSmartContract as i32 {
				continue;
			}

			let param = contract.parameter.as_ref()?;
			// Decode the protobuf body
			let trigger = protocol::TriggerSmartContract::decode(param.value.as_slice()).ok()?;

			// Make sure it's the verifier contract we monitor
			if trigger.contract_address != self.verifier_contract {
				continue;
			}

			// Validate calldata length
			let data = trigger.data;
			if data.len() < 4 + 32 * 3 {
				continue;
			}

			// Match function selector
			if data[0..4] != Self::deposit_selector() {
				continue;
			}

			// Parameters: address, address, uint256
			// Each parameter occupies 32 bytes (ABI). For address we take right-most 20 bytes.
			let args = &data[4..];

			// Beneficiary address (take last 20 bytes of first parameter)
			let mut beneficiary = Vec::with_capacity(21);
			beneficiary.push(0x41); // TRON mainnet prefix
			beneficiary.extend_from_slice(&args[12..32]);

			// Token address (take last 20 bytes of second parameter)
			let mut token = Vec::with_capacity(21);
			token.push(0x41); // TRON mainnet prefix
			token.extend_from_slice(&args[44..64]);

			// Amount (big-endian 32-bytes)
			let amount_be = &args[64..96];
			let amount = {
				// Use last 16 bytes (u128) – sufficient for 1e38.
				let mut tmp = [0u8; 16];
				tmp.copy_from_slice(&amount_be[16..]);
				u128::from_be_bytes(tmp)
			};

			return Some(bridge_common::InwardRemittance {
				beneficiary: H160::from_slice(&beneficiary[1..]),
				token_address: H160::from_slice(&token[1..]),
				amount,
				nonce: 0, // NOTE: I am not able to find a way to bring in nonce from TRON tranaction in a verifiable way, we have to settle for block numbers for now
			});
		}

		None
	}

	/// Extract permission update information from a transaction
	pub(crate) fn extract_permission_update_info(&self, tx: &Transaction) -> Option<(SR, Option<SR>)> {
		let raw = tx.raw_data.as_ref()?;
		for c in &raw.contract {
			if c.r#type == CType::AccountPermissionUpdateContract as i32 {
				// decode the protobuf
				let pc = protocol::AccountPermissionUpdateContract::decode(
					&c.parameter.as_ref()?.value[..],
				)
				.ok()?;

				let owner: SR = pc
					.owner_address
					.clone()
					.try_into()
					.expect("Expected SR owner address to be 21 bytes");

				// Only process permission updates for actual SRs
				if !self.sr_candidates.contains(&owner) {
					continue;
				}

				// Only if the contract _included_ a witness field do we return anything:
				if let Some(wp) = pc.witness {
					// If they supplied an empty key list, they've cleared it:
					if wp.keys.is_empty() {
						return Some((owner, None)); // removal
					}
					// Otherwise, pick the first key as the new one:
					let new_key: SR = wp.keys[0]
						.address
						.clone()
						.try_into()
						.expect("Expected SR witness to be 21 bytes");
					return Some((owner, Some(new_key))); // update
				}
				// If `witness` was None, this transaction didn't touch block-signing,
				// so keep scanning (or eventually return None).
			}
		}
		None
	}

	/// Process a permission update event
	pub fn process_permission_update(&mut self, owner: SR, witness_key: Option<SR>) {
		match witness_key {
			None => {
				// Remove the permission when witness permission was explicitly cleared
				if let Some(_) = self.witness_permission_keys.remove(&owner) {
					// debug::info!(
					//     "Removed witness permission for owner={}",
					//     hex::encode(&owner)
					// );
				}
			}
			Some(key) => {
				if key.len() != 21 {
					// debug::info!("Permission update ignored due to invalid witness key length");
					return;
				}

				if owner == key {
					// Reset to default (owner key) by removing from map
					self.witness_permission_keys.remove(&owner);
					// debug::info!(
					//     "Reset witness permission to owner key for owner={}",
					//     hex::encode(&owner)
					// );
				} else {
					// Set new witness key
					let mut existing_keys = self.witness_permission_keys.get(&owner).cloned().unwrap_or_default();
					if !existing_keys.contains(&key) {
						existing_keys.try_push(key)
							.expect("Failed to insert witness keys: More than 5 Witness keys per owner")
					}

					self.witness_permission_keys
						.try_insert(owner, existing_keys)
						.expect("Failed to insert key: More Witness owner mappings than expected");
					// debug::info!(
					//     "Updated witness permission: owner={}, witness_key={}",
					//     hex::encode(&owner),
					//     hex::encode(&key)
					// );
				}
			}
		}
	}

	/// Extract witness create information from a transaction
	pub(crate) fn extract_witness_create_info(&self, tx: &Transaction) -> Option<Vec<u8>> {
		// Check if this transaction has contracts
		let raw_data = tx.raw_data.as_ref()?;

		for contract in &raw_data.contract {
			// Check if this is a WitnessCreateContract
			if contract.r#type == CType::WitnessCreateContract as i32 {
				// Extract parameter data
				if let Some(parameter) = &contract.parameter {
					// Decode the WitnessCreateContract protobuf message
					return match protocol::WitnessCreateContract::decode(&parameter.value[..]) {
						Ok(witness_contract) => {
							// debug::info!("Parsed witness create: owner={}", hex::encode(&witness_contract.owner_address));
							Some(witness_contract.owner_address)
						}
						Err(_e) => {
							// debug::info!("Failed to decode WitnessCreateContract: {}", e);
							None
						}
					};
				}
			}
		}

		None
	}

	/// Apply maintenance – commit accumulated vote deltas, recompute SR list and emit events
	fn apply_maintenance(&mut self) -> Result<()> {
		// debug::info!(
		//     "[Maintenance] Applying maintenance step at timestamp {}",
		//     self.next_maintenance_time
		// );

		let vote_deltas = self.vote_deltas.clone();
		// 1. Commit vote deltas to total votes
		for (addr, delta) in vote_deltas.into_iter() {
			let mut entry = self.votes.get(&addr).copied().unwrap_or(0);
			entry += delta;
			self.votes
				.try_insert(addr, entry)
				.expect("Failed to insert vote: More keys than limit");
			if delta != 0 {
				println!(
					"[Maintenance] commit candidate={} delta={} new_total={}",
					hex::encode(addr),
					delta,
					entry
				);
			}
		}
		self.vote_deltas.clear();

		// 3. Re-sort by vote count and pick top ACTIVE_WITNESS_COUNT
		let mut all: Vec<([u8; 21], i64)> = self.votes.iter().map(|(a, v)| (*a, *v)).collect();

		all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

		let new_srs = all
			.iter()
			.take(ACTIVE_WITNESS_COUNT)
			.map(|(addr, _)| *addr)
			.collect::<Vec<SR>>();

		let max_validators: u32 = MaxExpectedValidators::get();

		if new_srs.len() as u32 > max_validators {
			return Err(anyhow!("New rounded has more validators than assumed."));
		}
		let new_srs: BoundedVec<SR, MaxExpectedValidators> = BoundedVec::truncate_from(new_srs);

		self.active_witnesses = new_srs;

		Ok(())
	}

	/// Create a new Lightclient instance that operates completely offline.
	///
	/// The caller must supply the current super–representative set, their vote counts
	/// and (optionally) the delegated witness-permission keys that are allowed to
	/// sign blocks on behalf of the SR owners.  All of this information can be
	/// obtained externally (e.g. via a full node gRPC API) before the light-client
	/// is created.
	pub fn new(
		active_witnesses: BoundedVec<SR, MaxExpectedValidators>,
		super_representatives: BoundedVec<SR, MaxExpectedValidators>,
		votes: BoundedBTreeMap<SR, i64, MaxExpectedValidators>,
		// https://tronprotocol.github.io/documentation-en/mechanism-algorithm/multi-signatures/#permission
		// We are not tracking threshold since only one witness key can be added as per the docs, so it doesn't really matter
		witness_permission_addrs: BoundedBTreeMap<SR, BoundedVec<SR,MaxWitnessPermissionKeys>, MaxExpectedValidators>,
		voter_votes: BoundedBTreeMap<
			SR,
			BoundedBTreeMap<SR, i64, MaxExpectedValidators>,
			MaxExpectedVoters,
		>,
		voter_tp: BoundedBTreeMap<SR, i64, MaxExpectedVoters>,
		verifier_contract: SR,
		next_maintenance_time: i64,
		latest_blk: protocol::Block,
	) -> anyhow::Result<Self> {
		// debug::info!("Lastest block: {:?}", latest_blk);
		let latest_blk_num = latest_blk
			.block_header
			.as_ref()
			.unwrap()
			.raw_data
			.as_ref()
			.unwrap()
			.number;
		let latest_block_hash = latest_blk
			.compute_block_hash()
			.expect("Expected to calculate block hash");

		if votes.len() != super_representatives.len() {
			return Err(anyhow!("Mismatch between votes and super_representatives lists"));
		}


		Ok(Self {
			active_witnesses,
			sr_candidates: super_representatives,
			votes,
			voter_votes,
			voter_tp,
			last_confirmed_block: (latest_blk_num, latest_block_hash),
			witness_permission_keys: witness_permission_addrs,
			vote_deltas: BoundedBTreeMap::new(),
			next_maintenance_time,
			verifier_contract,
		})
	}

	/// Apply a finalized block that already contains all transactions.
	pub fn apply_finalized_block(
		&mut self,
		block: protocol::Block,
	) -> Result<Vec<bridge_common::InwardRemittance>> {
		// Extract the block number from the header.
		let block_num = match &block.block_header {
			Some(h) => match &h.raw_data {
				Some(raw) => raw.number,
				None => {
					return Err(anyhow::anyhow!(
						"Block header missing raw data – cannot determine block number"
					));
				}
			},
			None => {
				return Err(anyhow::anyhow!(
					"Block object has no header – cannot determine block number"
				));
			}
		};
		if self.last_confirmed_block.0 + 1 != block_num {
			return Err(anyhow::anyhow!(
				"Applying block number is not the next expected block number"
			));
		}

		// Epoch / maintenance updates should occur before processing transactions in this block
		self.check_maintenance_period(&block)?;
		let deposit_events = self.process_block_transactions(&block)?;

		self.last_confirmed_block = (
			block_num,
			block
				.compute_block_hash()
				.ok_or(anyhow::anyhow!("Unable to compute block hash"))?,
		);
		Ok(deposit_events)
	}

	/// Process and return new deposits
	pub fn verify_and_apply_blocks(
		&mut self,
		blocks: Vec<protocol::Block>,
	) -> Result<Vec<bridge_common::InwardRemittance>> {
		let mut encoding_buffer = Vec::with_capacity(1024); // reusable buffer

		// Build block metadata in a single pass
		let mut block_metas: Vec<BlockMeta> = blocks
			.iter()
			.map(|blk| BlockMeta::new(blk, &mut encoding_buffer))
			.collect::<Result<Vec<_>>>()?;

		// Ensure blocks are in ascending order by number (light-client needs sequential application)
		block_metas.sort_by_key(|m| m.number);

		let list_len = block_metas.len();

		// Map from block hash -> index for O(1) lookups
		let mut hash_to_index: BTreeMap<[u8; 32], usize> = BTreeMap::new();
		for (idx, meta) in block_metas.iter().enumerate() {
			hash_to_index.insert(meta.hash, idx);
		}

		// Build parent -> children mapping using indices
		let mut children_indices: Vec<Vec<usize>> = vec![Vec::new(); list_len];
		for (idx, meta) in block_metas.iter().enumerate() {
			if let Some(&parent_idx) = hash_to_index.get(&meta.parent) {
				children_indices[parent_idx].push(idx);
			}
		}

		// Process each block in ascending order (matches block numbers)
		let mut processed_indices = vec![false; list_len];
		let mut deposit_events = Vec::with_capacity(list_len);

		for (block_idx, meta) in block_metas.iter().enumerate() {
			if processed_indices[block_idx] {
				continue;
			}

			// Verify block integrity
			let wp_list_checker = |signer: SR| self.witness_permission_keys.contains_key(&signer);
			let sr_list_checker = |signer: SR| self.active_witnesses.contains(&signer);

			if !meta
				.block_ref
				.verify_block(&sr_list_checker, &wp_list_checker)
			{
				// debug::info!("Block {} failed verification", hex::encode(&meta.hash));
				return Err(anyhow!("Block verification failed"));
			}

			// Parent existence check (except for genesis)
			if meta.number != 0
				&& !hash_to_index.contains_key(&meta.parent)
				&& self.last_confirmed_block.1 != meta.parent
			{
				// debug::info!("Block {}: Parent block not found", hex::encode(&meta.hash));
				return Err(anyhow!("Parent block not found"));
			}

			// Finalization: traverse descendants and count unique witnesses using bitmask
			let mut witness_mask: u32 = 0;
			let mut to_visit = vec![block_idx];
			let mut visited = vec![false; list_len];

			while let Some(current_idx) = to_visit.pop() {
				if visited[current_idx] {
					continue;
				}
				visited[current_idx] = true;

				for &child_idx in &children_indices[current_idx] {
					if child_idx != block_idx {
						if let Some(sr_idx) = self
							.active_witnesses
							.iter()
							.position(|sr| *sr == block_metas[child_idx].witness)
						{
							witness_mask |= 1 << sr_idx;
						}
					}
					to_visit.push(child_idx);
				}
			}

			if witness_mask.count_ones() as usize >= self.get_confirmation_threshold() {
				let mut deposits = self.apply_finalized_block(meta.block_ref.clone())?;
				deposit_events.append(&mut deposits);
				processed_indices[block_idx] = true;
			}
		}

		Ok(deposit_events)
	}
}
