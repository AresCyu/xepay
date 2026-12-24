// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Merkle proofs of accounts (`StateDB::prove_account`, `storage/src/accounts/proof.rs`,
//! `getaccountproof`). The proofs are checked against the state root of the database, which is
//! what a light client takes from a block header.

use std::collections::BTreeMap;
use xepay::storage::proof;
use xepay::storage::state::{account_leaf_key, account_leaf_value};
use xepay::storage::{Account, StateDB};

fn acc(balance: u64, nonce: u64) -> Account {
    Account {
        nonce,
        balance,
        immature_rewards: BTreeMap::new(),
        code: Vec::new(),
        storage: BTreeMap::new(),
        auth_hash: Vec::new(),
    }
}

fn root_bytes(db: &StateDB) -> [u8; 32] {
    let mut root = [0u8; 32];
    root.copy_from_slice(&hex::decode(db.state_root()).expect("hex root"));
    root
}

fn committed(n: u64) -> (tempfile::TempDir, StateDB) {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut db = StateDB::open(&dir.path().join("s")).expect("open");
    db.begin_block().expect("begin");
    for i in 0..n {
        db.update_account(&format!("acct{}", i), &acc(1_000 + i, i))
            .expect("update");
    }
    let pending = db.pending_root().expect("pending root");
    db.commit_block(1, "h1", &pending).expect("commit");
    (dir, db)
}

#[test]
fn every_account_has_a_proof_that_matches_the_state_root() {
    let (_dir, db) = committed(60);
    let root = root_bytes(&db);
    for i in 0..60u64 {
        let address = format!("acct{}", i);
        let account = db.get_account(&address).expect("read").expect("exists");
        let nodes = db.prove_account(&address).expect("prove");
        let proved = proof::verify(&root, &account_leaf_key(&address), &nodes);
        assert_eq!(
            proved,
            Ok(Some(account_leaf_value(&account))),
            "{}",
            address
        );
    }
}

#[test]
fn an_account_that_does_not_exist_gets_a_proof_of_absence() {
    let (_dir, db) = committed(60);
    let root = root_bytes(&db);
    for address in ["nobody", "acct60", "acct999", ""] {
        let nodes = db.prove_account(address).expect("prove");
        assert_eq!(
            proof::verify(&root, &account_leaf_key(address), &nodes),
            Ok(None),
            "{}",
            address
        );
    }
}

#[test]
fn a_proof_of_an_empty_state_is_empty_and_valid() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = StateDB::open(&dir.path().join("s")).expect("open");
    let nodes = db.prove_account("anyone").expect("prove");
    assert!(nodes.is_empty());
    assert_eq!(
        proof::verify(&root_bytes(&db), &account_leaf_key("anyone"), &nodes),
        Ok(None)
    );
}

#[test]
fn a_proof_made_before_a_change_does_not_verify_against_the_new_root() {
    let (_dir, mut db) = committed(30);
    let old_nodes = db.prove_account("acct5").expect("prove");
    db.begin_block().expect("begin");
    db.update_account("acct5", &acc(1, 99)).expect("update");
    let pending = db.pending_root().expect("pending root");
    db.commit_block(2, "h2", &pending).expect("commit");
    let new_root = root_bytes(&db);
    assert!(
        proof::verify(&new_root, &account_leaf_key("acct5"), &old_nodes)
            .expect_err("a proof of the old state")
            .contains("does not hash")
    );
    let new_nodes = db.prove_account("acct5").expect("prove");
    let account = db.get_account("acct5").expect("read").expect("exists");
    assert_eq!(
        proof::verify(&new_root, &account_leaf_key("acct5"), &new_nodes),
        Ok(Some(account_leaf_value(&account)))
    );
}

#[test]
fn a_rotated_account_has_another_leaf_value() {
    let (_dir, mut db) = committed(10);
    let before = db.get_account("acct3").expect("read").expect("exists");
    let mut rotated = before.clone();
    rotated.auth_hash = vec![7u8; 20];
    assert_ne!(account_leaf_value(&before), account_leaf_value(&rotated));
    db.begin_block().expect("begin");
    db.update_account("acct3", &rotated).expect("update");
    let pending = db.pending_root().expect("pending root");
    db.commit_block(2, "h2", &pending).expect("commit");
    let nodes = db.prove_account("acct3").expect("prove");
    assert_eq!(
        proof::verify(&root_bytes(&db), &account_leaf_key("acct3"), &nodes),
        Ok(Some(account_leaf_value(&rotated)))
    );
}

#[test]
fn no_proof_is_given_while_a_block_is_open() {
    let (_dir, mut db) = committed(5);
    db.begin_block().expect("begin");
    assert!(db
        .prove_account("acct1")
        .expect_err("no proof while a block is open")
        .contains("a block is open"));
    db.abort_block();
    db.prove_account("acct1")
        .expect("a proof after the block was aborted");
}
