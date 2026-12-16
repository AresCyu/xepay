// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The key-value store under the state database and the block index. The same tests run against
//! whichever engine the build uses (`cargo test --features native-leveldb` runs them against the
//! native one), so both engines are held to the same contract.

use tempfile::tempdir;
use xepay::storage::kv::{KvBatch, KvDb};

#[test]
fn a_missing_key_is_none_and_a_written_key_is_read_back() {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    assert_eq!(db.get(b"absent"), Ok(None));
    db.put(b"k", b"v").expect("put");
    assert_eq!(db.get(b"k"), Ok(Some(b"v".to_vec())));
}

#[test]
fn a_delete_removes_the_key_and_deleting_an_absent_key_is_fine() {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    db.put(b"k", b"v").expect("put");
    db.delete(b"k").expect("delete");
    assert_eq!(db.get(b"k"), Ok(None));
    assert_eq!(db.delete(b"never-there"), Ok(()));
}

#[test]
fn a_batch_applies_every_write_in_order() {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    db.put(b"old", b"1").expect("put");
    let mut batch = KvBatch::new();
    batch.put(b"a", b"1");
    batch.put(b"a", b"2"); // the later write wins
    batch.delete(b"old");
    assert_eq!(batch.len(), 3);
    db.write(batch, true).expect("write");
    assert_eq!(db.get(b"a"), Ok(Some(b"2".to_vec())));
    assert_eq!(db.get(b"old"), Ok(None));
}

#[test]
fn entries_come_back_in_key_order_and_start_at_the_first() {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    for k in [b"c".as_slice(), b"a", b"\x00meta", b"b"] {
        db.put(k, b"x").expect("put");
    }
    let keys = db.keys().expect("keys");
    assert_eq!(
        keys,
        vec![b"\x00meta".to_vec(), b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]
    );
    let entries = db.entries().expect("entries");
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[1], (b"a".to_vec(), b"x".to_vec()));
}

#[test]
fn what_was_flushed_is_there_after_a_reopen() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    {
        let mut db = KvDb::open(&path).expect("open");
        db.put(b"kept", b"yes").expect("put");
        db.flush().expect("flush");
    }
    let mut db = KvDb::open(&path).expect("reopen");
    assert_eq!(db.get(b"kept"), Ok(Some(b"yes".to_vec())));
}

#[test]
fn keys_and_values_may_hold_any_bytes_and_be_large() {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    let key = vec![0u8, 255, 0, 7];
    let value: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    db.put(&key, &value).expect("put");
    assert_eq!(db.get(&key), Ok(Some(value)));
    db.put(b"empty", b"").expect("put an empty value");
    assert_eq!(db.get(b"empty"), Ok(Some(Vec::new())));
}

#[test]
fn many_writes_and_a_full_pass_over_them_stay_consistent() {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    for round in 0..20u32 {
        let mut batch = KvBatch::new();
        for i in 0..500u32 {
            batch.put(format!("key{:05}", i).as_bytes(), &round.to_be_bytes());
        }
        db.write(batch, false).expect("write");
    }
    db.flush().expect("flush");
    let entries = db.entries().expect("entries");
    assert_eq!(entries.len(), 500);
    assert!(entries.iter().all(|(_, v)| v.as_slice() == 19u32.to_be_bytes()));
}

#[test]
fn a_directory_that_cannot_be_a_database_is_an_error() {
    let dir = tempdir().expect("tempdir");
    let file = dir.path().join("plain-file");
    std::fs::write(&file, b"not a database").expect("write");
    let opened = KvDb::open(&file);
    assert!(
        matches!(&opened, Err(message) if !message.is_empty()),
        "a plain file must not open as a database, and the error must say something"
    );
}

#[test]
fn the_engine_has_a_name() {
    assert!(
        xepay::storage::kv::ENGINE == "rusty-leveldb" || xepay::storage::kv::ENGINE == "leveldb (native)"
    );
}
