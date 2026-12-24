// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Metrics and the version file.
//!
//! The counters are process-wide and the integration tests run in one process, so every test
//! compares a counter before and after with `>=` (another test may count at the same time) and
//! never expects an exact total.

use serial_test::serial;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use xepay::block::Block;
use xepay::blockchain::Blockchain;
use xepay::consensus::spec;
use xepay::node::metrics::{metrics, render_prometheus};
use xepay::p2p::sync::{rollback_to_height, BlockOutcome, SyncState};
use xepay::version;

use super::branch_support::{mine_for_pow, miner_address};

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

fn node_and_next_block() -> (Blockchain, Block) {
    let mut chain = Blockchain::new();
    let miner = miner_address();
    let _b1 = mine_for_pow(&mut chain, &miner);
    let b2 = mine_for_pow(&mut chain, &miner);
    rollback_to_height(&mut chain, 1).expect("rollback to block 1");
    (chain, b2)
}

fn read(counter: &AtomicU64) -> u64 {
    counter.load(Ordering::Relaxed)
}

#[test]
#[serial]
fn a_connected_block_is_counted() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let before = read(&metrics().blocks_connected);
        let mut sync = SyncState::new();
        let out = SyncState::process_block(&mut chain, b2, Some(1), &mut sync).expect("process");
        assert_eq!(out, BlockOutcome::Connected);
        assert!(read(&metrics().blocks_connected) > before);
    });
}

#[test]
#[serial]
fn a_block_seen_twice_is_counted_as_a_duplicate() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let mut sync = SyncState::new();
        SyncState::process_block(&mut chain, b2.clone(), Some(1), &mut sync).expect("process");
        let before = read(&metrics().blocks_duplicate);
        let out = SyncState::process_block(&mut chain, b2, Some(1), &mut sync).expect("process");
        assert_eq!(out, BlockOutcome::Duplicate);
        assert!(read(&metrics().blocks_duplicate) > before);
    });
}

#[test]
#[serial]
fn a_block_that_fails_validation_is_counted_as_rejected() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let mut bad = b2;
        bad.nonce = bad.nonce.wrapping_add(1); // the hash no longer matches the header
        let before = read(&metrics().blocks_rejected);
        let mut sync = SyncState::new();
        let out = SyncState::process_block(&mut chain, bad, Some(1), &mut sync);
        assert!(
            matches!(out, Ok(BlockOutcome::Invalid { .. }) | Err(_)),
            "{:?}",
            out
        );
        assert!(read(&metrics().blocks_rejected) > before);
        assert_eq!(chain.height(), 1, "counting does not change the result");
    });
}

#[test]
fn every_counter_is_listed_with_a_help_text_and_a_prometheus_line() {
    let rows = metrics().snapshot();
    assert!(rows.len() >= 14);
    let text = render_prometheus(metrics(), &[("xepay_height", "Height", 1)]);
    for (name, help, _) in rows {
        assert!(!help.is_empty(), "{} has no help text", name);
        assert!(text.contains(&format!("xepay_{}_total ", name)), "{}", name);
    }
}

// ---- the version file -------------------------------------------------------------

#[test]
fn the_version_file_is_the_one_source() {
    assert_eq!(spec::VERSION, version::VERSION);
    assert_eq!(spec::version(), version::VERSION);
    assert_eq!(version::user_agent(), xepay::p2p::message::USER_AGENT);
    assert_eq!(
        format!(
            "{}.{}.{}",
            version::major(),
            version::minor(),
            version::patch()
        ),
        version::VERSION
    );
}

#[test]
fn the_protocol_version_is_not_the_software_version() {
    // The software version and the protocol version are different things, kept in different
    // files. The protocol version is announced in the P2P handshake and is pinned here.
    assert_eq!(
        spec::PROTOCOL_VERSION,
        xepay::p2p::message::PROTOCOL_VERSION
    );
    assert_eq!(spec::PROTOCOL_VERSION, 2);
}
