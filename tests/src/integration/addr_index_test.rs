// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The address index (`storage/src/index/addr_index.rs`): it follows the active chain through
//! additions and reorganizations, pages newest-first, and survives a restart.

use tempfile::tempdir;
use xepay::block::Block;
use xepay::consensus::spec::Network;
use xepay::storage::index::addr_index::{entries_of, AddrIndex, Role, MAX_PAGE, POS_COINBASE};
use xepay::transaction::Transaction;

fn tx(id: &str, from: &str, to: &str) -> Transaction {
    let mut t = Transaction::new(from, to, 100, 1, 0);
    t.txid = id.to_string();
    t
}

/// A block that carries only what the index reads.
fn block(height: u64, hash: &str, miner: &str, txs: Vec<Transaction>) -> Block {
    let mut b = Block::genesis_unmined_for(Network::Regtest);
    b.index = height;
    b.hash = hash.to_string();
    b.mined_for = miner.to_string();
    b.coinbase_txid = format!("cb{}-{}", height, hash);
    b.transactions = txs;
    b.uncles = Vec::new();
    b
}

fn chain_a() -> Vec<Block> {
    vec![
        block(0, "g", "alice", vec![]),
        block(1, "a1", "miner", vec![tx("t1", "alice", "bob")]),
        block(
            2,
            "a2",
            "miner",
            vec![tx("t2", "bob", "alice"), tx("t3", "alice", "alice")],
        ),
        block(3, "a3", "alice", vec![]),
    ]
}

fn open(dir: &std::path::Path) -> AddrIndex {
    AddrIndex::open(&dir.join("addrindex")).expect("open the index")
}

fn ids(rows: &[xepay::storage::index::addr_index::Entry]) -> Vec<String> {
    rows.iter()
        .map(|e| format!("{}@{}:{}", e.id, e.height, e.role.name()))
        .collect()
}

#[test]
fn a_block_gives_one_entry_per_role_and_a_transaction_lookup() {
    let b = block(7, "h7", "miner", vec![tx("t1", "alice", "bob")]);
    let entries = entries_of(&b);
    // alice sends, bob receives, the miner gets the coinbase; and two lookups (tx and coinbase)
    assert_eq!(entries.len(), 5);
    let miner_key_ends_with_role = entries
        .iter()
        .any(|(k, _)| k.starts_with(b"aminer\0") && k.last() == Some(&b'c'));
    assert!(miner_key_ends_with_role);
}

#[test]
fn an_address_with_a_zero_byte_gets_no_entries() {
    let b = block(1, "h", "mi\0ner", vec![tx("t1", "al\0ice", "")]);
    let entries = entries_of(&b);
    // only the transaction lookup is left
    assert_eq!(entries.len(), 1);
    assert!(entries[0].0.starts_with(b"t|"));
}

#[test]
fn sync_indexes_the_chain_and_lists_an_address_newest_first() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    let chain = chain_a();
    let report = idx.sync(&chain, 100).expect("sync");
    assert_eq!(report.added, 4);
    assert_eq!(report.removed, 0);
    assert_eq!(report.tip, Some(3));
    assert!(!report.behind);
    let rows = idx.txs_of("alice", None, 50).expect("list");
    assert_eq!(
        ids(&rows),
        vec![
            "cb3-a3@3:miner",
            "t2@2:receiver",
            "t3@2:receiver",
            "t3@2:sender",
            "t1@1:sender",
            "cb0-g@0:miner",
        ]
    );
    // in a block: by position; one position: receiver before sender (the role byte); coinbase last
    assert_eq!(rows[0].position, POS_COINBASE);
    assert_eq!(rows[0].role, Role::Miner);
    assert_eq!(idx.tx_location("t3").expect("lookup"), Some((2, 1)));
    assert_eq!(idx.tx_location("nope").expect("lookup"), None);
}

#[test]
fn a_page_ends_where_the_next_one_begins() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    idx.sync(&chain_a(), 100).expect("sync");
    let first = idx.txs_of("alice", None, 2).expect("page 1");
    assert_eq!(first.len(), 2);
    let second = idx
        .txs_of("alice", Some(&first[1].cursor), 2)
        .expect("page 2");
    let third = idx
        .txs_of("alice", Some(&second[1].cursor), 2)
        .expect("page 3");
    let mut all = ids(&first);
    all.extend(ids(&second));
    all.extend(ids(&third));
    assert_eq!(all, ids(&idx.txs_of("alice", None, 50).expect("all")));
    assert_eq!(third.len(), 2);
}

#[test]
fn a_bad_cursor_or_address_is_an_error() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    idx.sync(&chain_a(), 100).expect("sync");
    assert!(idx
        .txs_of("alice", Some("zz"), 5)
        .expect_err("not hex")
        .contains("not hex"));
    assert!(idx
        .txs_of("alice", Some("00ff"), 5)
        .expect_err("short")
        .contains("not one that this index gave"));
    assert_eq!(
        idx.txs_of("", None, 5).expect_err("empty"),
        "invalid address"
    );
    assert_eq!(
        idx.txs_of("a\0b", None, 5).expect_err("zero byte"),
        "invalid address"
    );
}

#[test]
fn sync_adds_a_bounded_number_of_blocks_per_pass() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    let chain = chain_a();
    let r1 = idx.sync(&chain, 3).expect("pass 1");
    assert_eq!((r1.added, r1.tip, r1.behind), (3, Some(2), true));
    let r2 = idx.sync(&chain, 3).expect("pass 2");
    assert_eq!((r2.added, r2.tip, r2.behind), (1, Some(3), false));
    let r3 = idx.sync(&chain, 3).expect("pass 3");
    assert_eq!((r3.added, r3.removed), (0, 0));
}

#[test]
fn a_reorganization_takes_the_old_blocks_out_and_puts_the_new_ones_in() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    idx.sync(&chain_a(), 100).expect("sync");
    // blocks 2 and 3 are replaced by a longer branch from block 1
    let mut chain_b = chain_a()[..2].to_vec();
    chain_b.push(block(2, "b2", "carol", vec![tx("u1", "bob", "dave")]));
    chain_b.push(block(3, "b3", "carol", vec![]));
    chain_b.push(block(4, "b4", "carol", vec![tx("u2", "dave", "alice")]));
    let report = idx
        .sync(&chain_b, 100)
        .expect("sync after the reorganization");
    assert_eq!((report.removed, report.added, report.tip), (2, 3, Some(4)));
    // what only the old branch had is gone
    assert_eq!(idx.tx_location("t2").expect("lookup"), None);
    assert_eq!(idx.tx_location("t3").expect("lookup"), None);
    assert_eq!(idx.tx_location("u1").expect("lookup"), Some((2, 0)));
    assert_eq!(
        ids(&idx.txs_of("alice", None, 50).expect("list")),
        vec!["u2@4:receiver", "t1@1:sender", "cb0-g@0:miner"]
    );
    assert_eq!(
        ids(&idx.txs_of("carol", None, 50).expect("list")),
        vec!["cb4-b4@4:miner", "cb3-b3@3:miner", "cb2-b2@2:miner"]
    );
    assert!(idx
        .txs_of("miner", None, 50)
        .expect("list")
        .iter()
        .all(|e| e.height == 1));
}

#[test]
fn a_chain_that_got_shorter_is_followed_down() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    idx.sync(&chain_a(), 100).expect("sync");
    let report = idx.sync(&chain_a()[..2], 100).expect("sync");
    assert_eq!((report.removed, report.added, report.tip), (2, 0, Some(1)));
    assert_eq!(idx.tip().expect("tip"), Some(1));
}

#[test]
fn the_index_survives_a_restart_and_catches_up() {
    let dir = tempdir().expect("tempdir");
    {
        let mut idx = open(dir.path());
        idx.sync(&chain_a()[..3], 100).expect("sync");
    }
    let mut idx = open(dir.path());
    assert_eq!(idx.tip().expect("tip"), Some(2));
    let report = idx.sync(&chain_a(), 100).expect("sync");
    assert_eq!((report.added, report.removed, report.tip), (1, 0, Some(3)));
}

#[test]
fn an_index_of_another_chain_is_refused() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    idx.sync(&chain_a(), 100).expect("sync");
    let mut other = chain_a();
    other[0].hash = "other-genesis".to_string();
    let err = idx.sync(&other, 100).expect_err("another chain");
    assert!(err.contains("another chain"), "{}", err);
}

#[test]
fn a_chain_out_of_height_order_is_an_error_not_a_guess() {
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    let mut chain = chain_a();
    chain[2].index = 9;
    let err = idx.sync(&chain, 100).expect_err("not in height order");
    assert!(err.contains("not in height order"), "{}", err);
}

#[test]
fn a_page_of_the_largest_size_can_still_show_that_another_page_follows() {
    // The RPC asks for one entry more than the page (`MAX_PAGE`) to know whether there is a next page.
    let dir = tempdir().expect("tempdir");
    let mut idx = open(dir.path());
    let chain: Vec<Block> = (0..(MAX_PAGE as u64 + 20))
        .map(|h| block(h, &format!("h{}", h), "alice", vec![]))
        .collect();
    idx.sync(&chain, 10_000).expect("sync");
    let rows = idx.txs_of("alice", None, MAX_PAGE + 1).expect("list");
    assert_eq!(rows.len(), MAX_PAGE + 1);
    // and no more than that, whatever is asked
    assert_eq!(
        idx.txs_of("alice", None, 100_000).expect("list").len(),
        MAX_PAGE + 1
    );
    let next = idx
        .txs_of("alice", Some(&rows[MAX_PAGE - 1].cursor), MAX_PAGE + 1)
        .expect("next page");
    assert_eq!(next.len(), 20);
}
