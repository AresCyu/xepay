// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! State snapshots (`storage/src/accounts/snapshot.rs`): capture, file round trip, verification and
//! loading. Whether the block header commits to the state root depends on the network (mainnet:
//! from block 50,000), so the tests that depend on it check which case they are in.

use serial_test::serial;
use std::collections::BTreeMap;
use std::sync::Mutex;
use xepay::blockchain::Blockchain;
use xepay::consensus::{rules, spec};
use xepay::storage::snapshot::{self, Snapshot};
use xepay::storage::Account;

use super::branch_support::{mine_for_pow, miner_address};

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

fn chain_with_blocks(n: usize) -> Blockchain {
    let mut chain = Blockchain::new();
    let miner = miner_address();
    for _ in 0..n {
        let _ = mine_for_pow(&mut chain, &miner);
    }
    chain
}

fn capture(chain: &Blockchain) -> Snapshot {
    let tip = chain.chain.last().expect("tip");
    Snapshot::capture(
        &chain.state,
        spec::current_network().name(),
        tip.index,
        &tip.hash,
    )
    .expect("capture")
}

fn rich_account(balance: u64) -> Account {
    Account {
        nonce: 0,
        balance,
        immature_rewards: BTreeMap::new(),
        code: Vec::new(),
        storage: BTreeMap::new(),
        auth_hash: Vec::new(),
    }
}

#[test]
#[serial]
fn a_captured_snapshot_has_the_root_of_the_state() {
    with_temp_datadir(|| {
        let chain = chain_with_blocks(2);
        let snap = capture(&chain);
        assert_eq!(snap.state_root, chain.state.state_root());
        assert_eq!(snap.height, 2);
        assert!(snap.accounts.contains_key("GENESIS"));
        assert!(snap.check_root().is_ok());
    });
}

#[test]
#[serial]
fn a_snapshot_file_can_be_written_and_read_again() {
    with_temp_datadir(|| {
        let chain = chain_with_blocks(1);
        let snap = capture(&chain);
        let path = snapshot::write_file("backup.snap", &snap).expect("write");
        assert!(path.starts_with(snapshot::snapshots_dir()));
        let back = snapshot::read_file("backup.snap").expect("read");
        assert_eq!(back, snap);
        // never overwritten
        assert!(snapshot::write_file("backup.snap", &snap).is_err());
    });
}

#[test]
#[serial]
fn exporting_and_importing_the_state_keeps_the_root() {
    with_temp_datadir(|| {
        let mut chain = chain_with_blocks(2);
        let root = chain.state.state_root();
        let (accounts, pubkeys) = chain.state.export_all().expect("export");
        chain.state.import_all(&accounts, &pubkeys).expect("import");
        assert_eq!(chain.state.state_root(), root);
    });
}

#[test]
#[serial]
fn loading_restores_the_state_or_says_why_not() {
    with_temp_datadir(|| {
        let mut chain = chain_with_blocks(2);
        let snap = capture(&chain);
        let root = snap.state_root.clone();
        // change the state after the snapshot
        chain
            .state
            .update_account("GENESIS", &rich_account(7))
            .expect("update");
        assert_ne!(chain.state.state_root(), root);

        let tip_height = snap.height;
        let result = snapshot::load_into(&mut chain, &snap);
        if rules::state_root_active(tip_height) {
            result.expect("the snapshot matches the block header");
            assert_eq!(chain.state.state_root(), root);
            let tip = chain.state.tip().expect("tip marker");
            assert_eq!(tip.height, tip_height);
        } else {
            let err = result.expect_err("below the activation height");
            assert!(err.contains("state-root activation"), "{}", err);
            // refused before anything was changed
            assert_ne!(chain.state.state_root(), root);
        }
    });
}

#[test]
#[serial]
fn a_tampered_snapshot_is_refused_and_changes_nothing() {
    with_temp_datadir(|| {
        let mut chain = chain_with_blocks(2);
        let mut snap = capture(&chain);
        if let Some(a) = snap.accounts.get_mut("GENESIS") {
            a.balance += 1;
        }
        let before = chain.state.state_root();
        let err = snapshot::load_into(&mut chain, &snap).expect_err("tampered");
        assert!(err.contains("state root mismatch"), "{}", err);
        assert_eq!(chain.state.state_root(), before);
    });
}

#[test]
#[serial]
fn a_snapshot_of_another_chain_is_refused() {
    with_temp_datadir(|| {
        let mut chain = chain_with_blocks(2);
        let mut snap = capture(&chain);
        snap.hash = "00".repeat(32);
        let before = chain.state.state_root();
        assert!(snapshot::load_into(&mut chain, &snap).is_err());
        assert_eq!(chain.state.state_root(), before);
    });
}

#[test]
#[serial]
fn a_snapshot_ahead_of_the_chain_is_refused() {
    with_temp_datadir(|| {
        let mut chain = chain_with_blocks(1);
        let mut snap = capture(&chain);
        snap.height = 99;
        let err = snapshot::load_into(&mut chain, &snap).expect_err("no such block");
        assert!(
            err.contains("has no block 99") || err.contains("state root"),
            "{}",
            err
        );
    });
}
