// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Limits and lookups that an unattended peer can reach: the header copy sent
//! in a `headers` reply, and the hash index that answers "do I have this
//! block?" without scanning the chain.

use serial_test::serial;
use std::sync::Mutex;
use xepay::block::Block;
use xepay::blockchain::Blockchain;
use xepay::p2p::message::Message;

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

/// A block that carries one transaction and one uncle (the genesis block is
/// used as raw material; only the shape matters here).
fn block_with_bodies() -> Block {
    let mut b = Block::genesis();
    let mut uncle = Block::genesis();
    uncle.transactions.clear();
    uncle.uncles.clear();
    b.uncles = vec![uncle];
    b.uncles_hash = Block::compute_uncles_hash(&b.uncles);
    assert!(
        !b.transactions.is_empty(),
        "the genesis block has a coinbase"
    );
    b
}

#[test]
fn a_header_copy_carries_neither_transactions_nor_uncles() {
    let b = block_with_bodies();
    let h = b.header_only();
    assert!(h.transactions.is_empty());
    assert!(h.uncles.is_empty());
    // Everything the header commits to is unchanged, so the hash still matches.
    assert_eq!(h.hash, b.hash);
    assert_eq!(h.uncles_hash, b.uncles_hash);
    assert_eq!(h.merkle_root, b.merkle_root);
    assert_eq!(h.state_root, b.state_root);
    // (`calculate_hash` is not compared: below the state-root activation height,
    // and for the genesis block, the hash also covers the body.)
    assert_eq!(h.hash_is_header_only(), b.hash_is_header_only());
    // The block itself is not touched.
    assert!(!b.transactions.is_empty());
    assert_eq!(b.uncles.len(), 1);
}

#[test]
fn a_headers_reply_for_a_block_with_uncles_is_accepted_by_the_decoder() {
    // The reply used to keep the uncles of the block, and the decoder refuses
    // a header that carries any: a new node could not sync past such a block.
    let h = block_with_bodies().header_only();
    let bytes = Message::Headers(vec![h]).serialize();
    match Message::deserialize("headers", &bytes) {
        Ok(Message::Headers(v)) => assert_eq!(v.len(), 1),
        other => panic!("honest headers refused: {:?}", other.err()),
    }
}

#[test]
#[serial]
fn the_hash_index_finds_every_block_and_nothing_else() {
    with_temp_datadir(|| {
        let mut chain = Blockchain::new();
        let genesis = chain.chain[0].clone();
        assert!(chain.has_block_hash(&genesis.hash));
        assert!(!chain.has_block_hash(&"f".repeat(64)));

        // Append one block at a time: the index follows each one.
        for i in 1..=20u64 {
            let mut b = genesis.clone();
            b.index = i;
            b.transactions.clear();
            b.uncles.clear();
            b.hash = format!("{:064x}", i);
            b.previous_hash = chain.chain.last().unwrap().hash.clone();
            chain.chain.push(b);
            let tip = chain.chain.last().unwrap().hash.clone();
            assert!(chain.has_block_hash(&tip));
            assert_eq!(chain.block_by_hash(&tip).unwrap().index, i);
        }
        assert_eq!(
            chain.block_by_hash(&format!("{:064x}", 7)).unwrap().index,
            7
        );
        assert!(!chain.has_block_hash(&format!("{:064x}", 21)));
    });
}

#[test]
#[serial]
fn the_hash_index_follows_a_reorganization() {
    with_temp_datadir(|| {
        let mut chain = Blockchain::new();
        let genesis = chain.chain[0].clone();
        for i in 1..=10u64 {
            let mut b = genesis.clone();
            b.index = i;
            b.transactions.clear();
            b.uncles.clear();
            b.hash = format!("{:064x}", i);
            b.previous_hash = chain.chain.last().unwrap().hash.clone();
            chain.chain.push(b);
        }
        assert!(chain.has_block_hash(&format!("{:064x}", 10)));

        // Replace the last three blocks by a different branch of the same length.
        chain.chain.truncate(8);
        for i in 8..=10u64 {
            let mut b = genesis.clone();
            b.index = i;
            b.transactions.clear();
            b.uncles.clear();
            b.hash = format!("{:064x}", 1_000 + i);
            b.previous_hash = chain.chain.last().unwrap().hash.clone();
            chain.chain.push(b);
        }
        // The old branch is gone, the new one is found, the common part stays.
        assert!(!chain.has_block_hash(&format!("{:064x}", 8)));
        assert!(!chain.has_block_hash(&format!("{:064x}", 10)));
        assert!(chain.has_block_hash(&format!("{:064x}", 1_010)));
        assert!(chain.has_block_hash(&format!("{:064x}", 7)));
        assert_eq!(
            chain
                .block_by_hash(&format!("{:064x}", 1_008))
                .unwrap()
                .index,
            8
        );
    });
}
