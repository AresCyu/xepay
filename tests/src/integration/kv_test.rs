// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The key-value store under the state database and the block index. The same tests run against
//! whichever engine the build uses (`cargo test --features rocksdb` runs them against RocksDB), so
//! both engines are held to the same contract.

use tempfile::tempdir;
use xepay::storage::kv::{KvBatch, KvDb, ENGINE, ENGINE_MARKER, ENGINE_MISMATCH};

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
}

#[test]
fn an_empty_value_is_refused_by_every_write_path_and_nothing_is_written() {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    let refused = db.put(b"empty", b"");
    assert!(
        matches!(&refused, Err(m) if m.contains("empty value")),
        "{:?}",
        refused
    );
    // A batch with one good and one empty write is refused as a whole.
    let mut batch = KvBatch::new();
    batch.put(b"good", b"1");
    batch.put(b"bad", b"");
    let refused = db.write(batch, true);
    assert!(matches!(&refused, Err(m) if m.contains("empty value")), "{:?}", refused);
    assert_eq!(db.get(b"good"), Ok(None));
    assert_eq!(db.get(b"empty"), Ok(None));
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
        xepay::storage::kv::ENGINE == "rusty-leveldb" || xepay::storage::kv::ENGINE == "rocksdb"
    );
}

#[test]
fn a_new_database_records_the_engine_that_made_it() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    drop(KvDb::open(&path).expect("open"));
    let marker = std::fs::read_to_string(path.join(ENGINE_MARKER)).expect("the marker exists");
    assert_eq!(marker.trim(), ENGINE);
}

#[test]
fn a_database_of_another_engine_is_refused_and_left_untouched() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    {
        let mut db = KvDb::open(&path).expect("open");
        db.put(b"k", b"v").expect("put");
        db.flush().expect("flush");
    }
    std::fs::write(path.join(ENGINE_MARKER), "some-other-engine\n").expect("write the marker");
    let refused = KvDb::open(&path);
    assert!(
        matches!(&refused, Err(m) if m.starts_with(ENGINE_MISMATCH) && m.contains("some-other-engine")),
        "{:?}",
        refused.err()
    );
    // The refusal changed nothing: the marker is still the foreign one.
    let marker = std::fs::read_to_string(path.join(ENGINE_MARKER)).expect("marker");
    assert_eq!(marker.trim(), "some-other-engine");
}

#[test]
fn a_database_from_before_the_marker_is_taken_for_the_pure_rust_engine() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    {
        let mut db = KvDb::open(&path).expect("open");
        db.put(b"k", b"v").expect("put");
        db.flush().expect("flush");
    }
    std::fs::remove_file(path.join(ENGINE_MARKER)).expect("remove the marker");
    let reopened = KvDb::open(&path);
    if ENGINE == "rusty-leveldb" {
        let mut db = reopened.expect("the pure-Rust engine accepts a database without a marker");
        assert_eq!(db.get(b"k"), Ok(Some(b"v".to_vec())));
    } else {
        assert!(
            matches!(&reopened, Err(m) if m.starts_with(ENGINE_MISMATCH)),
            "{:?}",
            reopened.err()
        );
    }
}

#[test]
fn a_synced_write_leaves_its_log_and_the_marker_on_disk() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    let mut db = KvDb::open(&path).expect("open");
    let mut batch = KvBatch::new();
    batch.put(b"durable", b"yes");
    db.write(batch, true).expect("synced write");
    let names: Vec<String> = std::fs::read_dir(&path)
        .expect("read_dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(names.iter().any(|n| n.ends_with(".log")), "{:?}", names);
    assert!(names.iter().any(|n| n == "CURRENT"), "{:?}", names);
    assert!(names.iter().any(|n| n == ENGINE_MARKER), "{:?}", names);
}
