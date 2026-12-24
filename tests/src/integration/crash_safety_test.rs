// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Crash safety (`docs/CRASH_RECOVERY.md`): the block index is opened once per folder and never
//! dropped, an unclean shutdown is noticed, and the check of the last blocks works.

use std::time::{Duration, Instant};

use serial_test::serial;

use xepay::block::Block;
use xepay::blockchain::Blockchain;
use xepay::node::crash::{self, PreviousRun};
use xepay::storage::block_store::BlockStore;
use xepay::storage::BlockStatus;

#[test]
fn a_second_open_of_the_same_folder_does_not_wait_for_the_first() {
    let dir = tempfile::tempdir().expect("tempdir");
    let first = BlockStore::open(dir.path()).expect("first open");
    let genesis = Block::genesis();
    first
        .write_block(&genesis, BlockStatus::Active)
        .expect("write");

    // Before the shared index, the second opener waited for the lock of the first and gave up
    // after five seconds.
    let started = Instant::now();
    let second = BlockStore::open(dir.path()).expect("second open while the first is alive");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the second open waited {:?}",
        started.elapsed()
    );
    let read = second
        .read_block(&genesis.hash)
        .expect("read")
        .expect("the block written through the first handle is visible");
    assert_eq!(read.hash, genesis.hash);
}

#[test]
fn opening_and_dropping_the_store_many_times_keeps_the_data() {
    let dir = tempfile::tempdir().expect("tempdir");
    let genesis = Block::genesis();
    BlockStore::open(dir.path())
        .expect("open")
        .write_block(&genesis, BlockStatus::Active)
        .expect("write");
    for _ in 0..300 {
        let store = BlockStore::open(dir.path()).expect("open");
        assert!(store.read_block(&genesis.hash).expect("read").is_some());
    }
}

#[test]
fn a_block_index_that_was_replaced_by_a_file_is_reported_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    BlockStore::open(dir.path()).expect("a first open works");
    let index = dir.path().join("index");
    std::fs::remove_dir_all(&index).expect("remove the index");
    std::fs::write(&index, b"this is not a database").expect("replace it by a file");
    assert!(
        BlockStore::open(dir.path()).is_err(),
        "a broken index must be an error, not a stale handle"
    );
}

/// A chain needs a state database: keep it out of the real data directory.
fn with_temp_datadir<F: FnOnce()>(f: F) {
    let dir = tempfile::tempdir().expect("tempdir");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

#[test]
#[serial]
fn the_tail_check_accepts_a_good_chain_and_counts_the_blocks() {
    with_temp_datadir(|| {
        let chain = Blockchain::new();
        assert_eq!(
            crash::tail_check(&chain, 6),
            Ok(1),
            "only the genesis block exists"
        );
        assert_eq!(
            crash::tail_check(&chain, 0),
            Ok(1),
            "a count of 0 still checks the tip"
        );
    });
}

#[test]
#[serial]
fn the_tail_check_finds_a_block_that_was_changed() {
    with_temp_datadir(|| {
        let mut chain = Blockchain::new();
        chain.chain[0].timestamp = chain.chain[0].timestamp.saturating_add(1);
        let err = crash::tail_check(&chain, 6).expect_err("the hash no longer matches the content");
        assert!(err.contains("E034"), "{}", err);
    });
}

#[test]
fn a_left_over_pid_file_of_a_dead_process_is_an_unclean_shutdown() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("xepayd.pid");
    assert_eq!(crash::previous_run(&file), PreviousRun::Clean);
    if crash::process_alive(std::process::id()).is_some() {
        std::fs::write(&file, "4294000000\n").expect("write");
        assert_eq!(
            crash::previous_run(&file),
            PreviousRun::Unclean(4_294_000_000)
        );
    }
}
