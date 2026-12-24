// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The list of addresses of a chain (`chain/src/addresses.rs`). It is rebuilt after every
//! reorganization and at start-up; the rebuild used to be quadratic. These tests pin what the list
//! holds and in which order, so the faster version cannot change it.

use xepay::block::Block;
use xepay::chain::addresses::{collect, of_chain, GENESIS_ENTRY};
use xepay::transaction::Transaction;

fn block(miner: &str, txs: &[(&str, &str)]) -> Block {
    let mut b = Block::genesis();
    b.mined_for = miner.to_string();
    b.transactions = txs
        .iter()
        .enumerate()
        .map(|(i, (from, to))| Transaction::new_with_note(from, to, 1, 1, i as u64, String::new()))
        .collect();
    b
}

#[test]
fn an_empty_chain_has_only_the_genesis_entry() {
    assert_eq!(of_chain(&[]), vec![GENESIS_ENTRY.to_string()]);
}

#[test]
fn addresses_come_in_the_order_of_first_appearance_without_repeats() {
    let blocks = vec![
        block("miner1", &[("alice", "bob")]),
        block("miner2", &[("bob", "alice"), ("carol", "miner1")]),
        block("miner1", &[]),
    ];
    let list = of_chain(&blocks);
    assert_eq!(
        list,
        ["GENESIS", "miner1", "alice", "bob", "miner2", "carol"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn coinbase_and_genesis_transactions_and_empty_miners_add_nothing() {
    let blocks = vec![
        block("", &[("COINBASE", "someone"), ("GENESIS", "other")]),
        block("m", &[]),
    ];
    assert_eq!(
        of_chain(&blocks),
        vec!["GENESIS".to_string(), "m".to_string()]
    );
}

#[test]
fn the_seed_is_kept_in_front_and_its_members_are_not_added_twice() {
    let seed = vec![
        "GENESIS".to_string(),
        "snap1".to_string(),
        "alice".to_string(),
    ];
    let blocks = vec![block("alice", &[("snap1", "new")])];
    assert_eq!(
        collect(&blocks, seed),
        ["GENESIS", "snap1", "alice", "new"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_long_chain_is_rebuilt_at_once() {
    // 20,000 blocks and 20,000 distinct addresses: the old rebuild did about 4 * 10^8 string
    // comparisons here, this one does 40,000 set look-ups.
    let blocks: Vec<Block> = (0..20_000u32)
        .map(|i| {
            let (miner, from, to) = (format!("m{}", i), format!("a{}", i), format!("b{}", i));
            block(&miner, &[(from.as_str(), to.as_str())])
        })
        .collect();
    let list = of_chain(&blocks);
    assert_eq!(list.len(), 1 + 3 * 20_000);
    assert_eq!(list.first().map(String::as_str), Some("GENESIS"));
    assert_eq!(list.last().map(String::as_str), Some("b19999"));
}
