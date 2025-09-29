use std::fs::File;
use std::io::Write;
use prost::Message;
use scale_codec::Encode;
use tron_client::TronGrpcClient;
use tron_primitives::{encode_tron_address};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tron_client::protocol;
use tron_client::protocol::transaction::contract::ContractType as CType;
use futures::{stream, StreamExt};
use indicatif::{ProgressBar, ProgressStyle};
use num_cpus;
use std::io::{BufReader, BufWriter};

#[tokio::test]
pub async fn generate_fixture() -> anyhow::Result<()> {
    let mut tron_client = TronGrpcClient::connect_with_token(
        "http://localhost:50051".to_string(),
        "",
        "TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    )
        .await?;

    let current_block =tron_client.get_block("").await?;
    println!("Current block: {:?}", current_block.block_header.as_ref().unwrap().raw_data.as_ref().unwrap().number);
    let mut end_block_file = File::create_new("final_block.bin")?;
    let data = current_block.encode_to_vec();
    end_block_file.write(&data)?;
    end_block_file.flush()?;
    println!("Loading Super Representives - witness lists...");
    let sorted_witness_list = tron_client.list_witnesses().await?;
    let mut witness_list_file = File::create_new("final_witness_list.bin")?;
    let data = sorted_witness_list.encode_to_vec();
    witness_list_file.write(&data)?;
    witness_list_file.flush()?;

    let mut witness_accounts = Vec::new();

    for witness in sorted_witness_list.witnesses {
        let witness_address = encode_tron_address(&witness.address);
        let witness_account = tron_client.get_account(&witness_address).await?;
        println!("Witness account: {}: {}", witness_address,witness_account.is_witness);
        witness_accounts.push(witness_account.encode_to_vec());
    }
    let mut end_witness_permission_list_file = File::create_new("final_witness_permission_list.bin")?;
    let data = witness_accounts.encode(); // SCALE encoding
    end_witness_permission_list_file.write(&data)?;
    end_witness_permission_list_file.flush()?;


    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 32)]
pub async fn get_all_accounts() -> anyhow::Result<()> {
    let mut tron_client = TronGrpcClient::connect_with_token(
        "http://localhost:50051".to_string(),
        "",
        "TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    )
        .await?;

    // Discover latest block number
    let current_block = tron_client.get_block("").await?;
    let start_num = 74651346+1;
    let last_num = current_block.block_header.as_ref().unwrap().raw_data.as_ref().unwrap().number;
    println!("Current block: {:?}", last_num);

    // Progress bar setup
    let pb = ProgressBar::new((last_num + 1) as u64);
    pb.set_style(ProgressStyle::with_template("[{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} | found {msg} | {per_sec}, {eta}")
        .unwrap()
        .progress_chars("##-"));

    // Concurrency limit – scale with CPU cores, min 16, max 256
    let computed = num_cpus::get() * 8;
    let max_concurrency: usize = std::cmp::min(256, std::cmp::max(16, computed));

    // Build a concurrent stream of block fetch + parse tasks
    let client = tron_client.clone();
    let mut results_stream = stream::iter(start_num..=last_num)
        .map(move |num| {
            let mut client = client.clone();
            async move {
                let block = client.get_block(num.to_string().as_str()).await?;

                let mut addrs: Vec<Vec<u8>> = Vec::new();
                for tx in block.transactions {
                    let Some(raw) = tx.raw_data.as_ref() else { continue };
                    for contract in &raw.contract {
                        if contract.r#type == CType::AccountCreateContract as i32 {
                            if let Some(parameter) = &contract.parameter {
                                if let Ok(call) = protocol::FreezeBalanceContract::decode(parameter.value.as_slice()) {
                                    let addr = call.owner_address;
                                    let mut success = !tx.ret.is_empty();
                                    if success {
                                        for r in &tx.ret {
                                            if r.r#ret != 0 || r.contract_ret != 1 { success = false; break; }
                                        }
                                    }
                                    if success {  // We only care about Normal and Genesis accounts
                                        addrs.push(addr);
                                    }
                                }
                            }
                        }


                        if contract.r#type == CType::FreezeBalanceV2Contract as i32 {
                            if let Some(parameter) = &contract.parameter {
                                if let Ok(call) = protocol::FreezeBalanceV2Contract::decode(parameter.value.as_slice()) {
                                    let addr = call.owner_address;
                                    let mut success = !tx.ret.is_empty();
                                    if success {
                                        for r in &tx.ret {
                                            if r.r#ret != 0 || r.contract_ret != 1 {
                                                success = false;
                                                break;
                                            }
                                        }
                                    }
                                    if success {  // We only care about Normal and Genesis accounts
                                        addrs.push(addr);
                                    }
                                }
                            }
                        }

                        if contract.r#type == CType::VoteWitnessContract as i32 {
                            if let Some(parameter) = &contract.parameter {
                                if let Ok(call) = protocol::VoteWitnessContract::decode(parameter.value.as_slice()) {
                                    let addr = call.owner_address;
                                    let mut success = !tx.ret.is_empty();
                                    if success {
                                        for r in &tx.ret {
                                            if r.r#ret != 0 || r.contract_ret != 1 { success = false; break; }
                                        }
                                    }
                                    if success {  // We only care about Normal and Genesis accounts
                                        addrs.push(addr);
                                    }
                                }
                            }
                        }
                    }
                }
                anyhow::Ok(addrs)
            }
        })
        .buffer_unordered(max_concurrency);

    // Merge results as they arrive
    let mut created_account_addresses: HashSet<Vec<u8>> = HashSet::new();
    while let Some(res) = results_stream.next().await {
        match res {
            Ok(addrs) => {
                let first = addrs.first().cloned();
                for a in addrs { created_account_addresses.insert(a); }

                if first.is_some() {
                    pb.set_message(format!("{}: {}", created_account_addresses.len(), encode_tron_address(&first.unwrap())));
                }
            }
            Err(e) => {
                pb.finish_and_clear();
                return Err(e);
            }
        }
        pb.inc(1);
    }
    pb.finish_with_message("Scan complete");

    // Print as base58 for readability
    println!("Found {} created accounts", created_account_addresses.len());

    // Persist as raw addresses (Vec<Vec<u8>>)
    save_bin("all_time_voters_74766514_delta_.bin",created_account_addresses)?;
    Ok(())
}


fn save_bin<E: bincode::Encode>(path: impl AsRef<Path>, data: E) -> anyhow::Result<()> {
    let mut writer = BufWriter::new(File::create(path)?);
    bincode::encode_into_std_write(data,&mut writer,bincode::config::standard())?;
    Ok(())
}

fn load_bin<E: bincode::Encode + bincode::Decode<()>>(path: impl AsRef<Path>) -> anyhow::Result<E> {
    let reader = BufReader::new(File::open(path)?);
    let data = bincode::decode_from_reader(reader,bincode::config::standard())?;
    Ok(data)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 32)]
pub async fn generate_voter_data() -> anyhow::Result<()> {
    let mut tron_client = TronGrpcClient::connect_with_token(
        "http://localhost:50051".to_string(),
        "",
        "TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    )
        .await?;

    let current_block = tron_client.get_block("").await?;
    let current_blk_num = current_block.block_header.as_ref().unwrap().raw_data.as_ref().unwrap().number;
    assert_eq!(current_blk_num, 74651346, "start block number doesn't match");

    let accounts: HashSet<Vec<u8>> = load_bin("all_time_voters_74651346_.bin")?;
    // let final_accounts: HashSet<Vec<u8>> = load_bin("all_time_voters_74766514_delta_.bin")?;
    // let accounts: HashSet<Vec<u8>> = accounts.union(&final_accounts).cloned().collect();

    let total = accounts.len() as u64;
    let pb = ProgressBar::new(total);
    pb.set_style(ProgressStyle::with_template("[{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} | found {msg} | {per_sec}, {eta}")
        .unwrap()
        .progress_chars("##-"));

    let computed = num_cpus::get() * 8;
    let max_concurrency: usize = std::cmp::min(256, std::cmp::max(16, computed));
    let client = tron_client.clone();
    let accounts_vec: Vec<Vec<u8>> = accounts.into_iter().collect();

    let mut results_stream = stream::iter(accounts_vec.into_iter())
        .map(move |account_bytes| {
            let mut client = client.clone();
            async move {
                let addr = encode_tron_address(account_bytes.as_slice());
                let account = client.get_account(&addr).await?;
                // Fetch both legacy (v1) and new (v2) Tron Power
                let old_tron_power = account.old_tron_power;
                let new_tron_power= account.tron_power.and_then(|x| Some(x.frozen_balance)).unwrap_or(0);

                if account.votes.is_empty() {
                    anyhow::Ok((account_bytes, None, old_tron_power, new_tron_power))
                } else {
                    let votes: Vec<(Vec<u8>, i64)> = account
                        .votes
                        .into_iter()
                        .map(|v| (v.vote_address, v.vote_count))
                        .collect();
                    anyhow::Ok((account_bytes, Some(votes), old_tron_power, new_tron_power))
                }

            }
        })
        .buffer_unordered(max_concurrency);

    let mut voter_votes: HashMap<Vec<u8>, Vec<(Vec<u8>, i64)>> = HashMap::new();
    let mut voter_tp_old: HashMap<Vec<u8>, i64> = HashMap::new();
    let mut voter_tp_new: HashMap<Vec<u8>, i64> = HashMap::new();
    while let Some(res) = results_stream.next().await {
        match res {
            Ok((account_bytes, votes_option, old_tron_power, new_tron_power)) => {

                match votes_option {
                    Some(votes) =>{
                        if voter_votes.insert(account_bytes.clone(), votes).is_some() {
                            panic!("voter already voted; How can this happen???? : {}", encode_tron_address(account_bytes.as_slice()));
                        }
                        if voter_tp_old.insert(account_bytes.clone(), old_tron_power).is_some() {
                            panic!("voter already had tron power limit; How can this happen???? : {}", encode_tron_address(account_bytes.as_slice()));
                        };
                        if voter_tp_new.insert(account_bytes.clone(), new_tron_power).is_some() {
                            panic!("voter already had new tron power; How can this happen???? : {}", encode_tron_address(account_bytes.as_slice()));
                        };
                        pb.set_message(format!("{}: {}", encode_tron_address(account_bytes.as_slice()),voter_votes.len()));
                    }
                    None => {
                        if voter_tp_old.insert(account_bytes.clone(), old_tron_power).is_some() {
                            panic!("voter already had tron power limit; How can this happen???? : {}", encode_tron_address(account_bytes.as_slice()));
                        };
                        if voter_tp_new.insert(account_bytes.clone(), new_tron_power).is_some() {
                            panic!("voter already had new tron power; How can this happen???? : {}", encode_tron_address(account_bytes.as_slice()));
                        };
                        pb.set_message(format!("{}: {}", encode_tron_address(account_bytes.as_slice()),voter_votes.len()));
                    }
                }

            }
            Err(e) => {
                pb.finish_and_clear();
                return Err(e);
            }
        }
        pb.inc(1);
    }
    pb.finish_with_message("Voter scan complete");

    save_bin("current_voter_votes_74651346.bin", voter_votes)?;
    save_bin("current_voter_tp_old_74651346.bin", voter_tp_old)?;
    save_bin("current_voter_tp_new_74651346.bin", voter_tp_new)?;

    Ok(())
}


#[tokio::test(flavor = "multi_thread", worker_threads = 32)]
pub async fn save_blocks() -> anyhow::Result<()> {
    let mut tron_client = TronGrpcClient::connect_with_token(
        "http://localhost:50051".to_string(),
        "",
        "TVoe89YSUg5cK6ht1VBqHBvv154CN9AtjS",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    )
        .await?;

    // Discover latest block number
    let current_block = tron_client.get_block("").await?;
    let start_num = 74651346 + 1;
    let last_num = current_block.block_header.unwrap().raw_data.unwrap().number;
    println!("Current block: {:?}", last_num);

    // Progress bar setup
    let pb = ProgressBar::new((last_num + 1) as u64);
    pb.set_style(ProgressStyle::with_template("[{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} | found {msg} | {per_sec}, {eta}")
        .unwrap()
        .progress_chars("##-"));

    // Concurrency limit – scale with CPU cores, min 16, max 256
    let computed = num_cpus::get() * 8;
    let max_concurrency: usize = std::cmp::min(256, std::cmp::max(16, computed));

    // Build a concurrent stream of block fetch + parse tasks
    let client = tron_client.clone();
    let mut results_stream = stream::iter(start_num..=last_num)
        .map(move |num| {
            let mut client = client.clone();
            async move {
                let block = client.get_block(num.to_string().as_str()).await?;
                anyhow::Ok(block)
            }
        })
        .buffered(max_concurrency);

    // Merge results as they arrive
    let mut created_account_addresses: HashSet<Vec<u8>> = HashSet::new();
    while let Some(res) = results_stream.next().await {
        match res {
            Ok(blk) => {
                let num = blk.block_header.as_ref().unwrap().raw_data.as_ref().unwrap().number;
                save_bin(format!("blocks/block-{}.bin",num),blk.encode_to_vec())?;
            }
            Err(e) => {
                pb.finish_and_clear();
                return Err(e);
            }
        }
        pb.inc(1);
    }
    pb.finish_with_message("Blocks Download complete");

    Ok(())
}
