use prost::Message;
use sp_runtime::bounded_vec::BoundedVec;
use sp_runtime::BoundedBTreeMap;
use tron_client::TronGrpcClient;
use tron_primitives::encode_tron_address;
use tron_primitives::traits::BlockVerification;
use tron_primitives::{TronLightClientState, SR};

pub async fn tron_initialization_data(
	client: &mut TronGrpcClient,
	verifier_contract: SR,
) -> anyhow::Result<TronLightClientState> {
	// ---------------------------------------------------------------------
	// Gather initial chain metadata (super reps, votes, witness-permission keys)
	// ---------------------------------------------------------------------

	// 1. Fetch witness list
	println!("Loading Super Representives - witness lists...");
	let witness_list = client.list_witnesses().await?;

	// 2. Sort and pick active super representatives (same logic as Java impl)
	let mut sr_candidates = witness_list.witnesses.clone();
	sr_candidates.sort_by(|a, b| {
		let vote_cmp = b.vote_count.cmp(&a.vote_count);
		if vote_cmp == std::cmp::Ordering::Equal {
			let a_hash: u64 = a
				.address
				.iter()
				.fold(0u64, |acc, b| acc.wrapping_add(*b as u64));
			let b_hash: u64 = b
				.address
				.iter()
				.fold(0u64, |acc, b| acc.wrapping_add(*b as u64));
			b_hash.cmp(&a_hash)
		} else {
			vote_cmp
		}
	});

	let active_witnesses: Vec<tron_primitives::protocol::AccountId> = sr_candidates
		.iter()
		.filter(|w| w.is_jobs)
		.take(27)
		.cloned()
		.map(|w| tron_primitives::protocol::AccountId {
			name: w.url.into_bytes(),
			address: w.address,
		})
		.collect();

	for (index, sr) in active_witnesses.iter().enumerate() {
		println!(
			"Super representative #{}: {} - {}",
			index,
			String::from_utf8(sr.name.clone())?,
			hex::encode(sr.address.as_slice())
		);
	}

	// 3. Build vote map
	println!("Building vote map...");
	let mut votes: std::collections::BTreeMap<SR, i64> = std::collections::BTreeMap::new();
	for w in &witness_list.witnesses {
		let mut addr = [0u8; 21];
		addr.copy_from_slice(&w.address);
		votes.insert(addr, w.vote_count);
	}

	// 4. Fetch witness-permission keys for each SR
	let mut wp_addrs: std::collections::BTreeMap<SR, SR> = std::collections::BTreeMap::new();

	println!("Building witness permission accounts...");
	for sr in &sr_candidates {
		let account = client
			.get_account(&encode_tron_address(&sr.address))
			.await?;
		if let Some(permission) = account.witness_permission {
			if let Some(first_key) = permission.keys.first() { // TODO: There can be multiple witness permission keys here
				if first_key.address != sr.address {
					let mut owner_arr = [0u8; 21];
					owner_arr.copy_from_slice(&sr.address);
					wp_addrs.insert(
						owner_arr,
						SR::try_from(first_key.address.as_slice())
							.expect("Expected Witness permission address to be 21  bytes"),
					);
				}
			}
		}
	}

	// 5. Get latest block
	let next_maintainence_time: i64 = client.get_next_maintenance_time().await?;
	let latest_header = client.get_block("").await?;
	let latest_header: tron_primitives::protocol::Block =
		tron_primitives::protocol::Block::decode(latest_header.encode_to_vec().as_slice())?;

	Ok(TronLightClientState {
		active_witnesses: Default::default(), // TODO: Fix this
		sr_candidates: Default::default(), // TODO: Fix this
		votes: BoundedBTreeMap::try_from(votes).expect("Expected to create vote map"),
		witness_permission_keys: Default::default(), // TODO: Fix this
		vote_deltas: Default::default(),
		voter_votes: Default::default(),
		next_maintenance_time: next_maintainence_time,
		last_confirmed_block: (
			latest_header
				.clone()
				.block_header
				.expect("Expected to have block header")
				.raw_data
				.expect("Expected raw data")
				.number,
			latest_header.compute_block_hash().unwrap(),
		),
		verifier_contract,
		voter_tp: Default::default(), // TODO:
	})
}
