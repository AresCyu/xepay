// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! `KvDb::scan`: the entries under a prefix, a page at a time. Both engines hold to it.

use tempfile::tempdir;
use xepay::storage::kv::KvDb;

fn filled() -> (tempfile::TempDir, KvDb) {
    let dir = tempdir().expect("tempdir");
    let mut db = KvDb::open(&dir.path().join("db")).expect("open");
    for k in ["a1", "b1", "b2", "b3", "b4", "c1"] {
        db.put(k.as_bytes(), k.as_bytes()).expect("put");
    }
    (dir, db)
}

fn keys(rows: &[(Vec<u8>, Vec<u8>)]) -> Vec<String> {
    rows.iter()
        .map(|(k, _)| String::from_utf8_lossy(k).to_string())
        .collect()
}

#[test]
fn a_scan_returns_only_the_keys_under_the_prefix_in_order() {
    let (_dir, mut db) = filled();
    let rows = db.scan(b"b", b"b", 100).expect("scan");
    assert_eq!(keys(&rows), vec!["b1", "b2", "b3", "b4"]);
    assert_eq!(rows[0].1, b"b1".to_vec());
}

#[test]
fn a_scan_stops_at_the_limit_and_the_next_page_continues_after_the_last_key() {
    let (_dir, mut db) = filled();
    let first = db.scan(b"b", b"b", 3).expect("page 1");
    assert_eq!(keys(&first), vec!["b1", "b2", "b3"]);
    let mut start = first[2].0.clone();
    start.push(0);
    let second = db.scan(b"b", &start, 3).expect("page 2");
    assert_eq!(keys(&second), vec!["b4"]);
}

#[test]
fn a_scan_of_an_absent_prefix_or_with_limit_zero_is_empty() {
    let (_dir, mut db) = filled();
    assert!(db.scan(b"z", b"z", 10).expect("scan").is_empty());
    assert!(db.scan(b"b", b"b", 0).expect("scan").is_empty());
}

#[test]
fn a_start_below_the_prefix_does_not_leak_other_keys_in() {
    let (_dir, mut db) = filled();
    let rows = db.scan(b"b", b"a", 10).expect("scan");
    assert_eq!(keys(&rows), vec!["b1", "b2", "b3", "b4"]);
}

#[test]
fn a_scan_sees_a_delete_and_a_later_write() {
    let (_dir, mut db) = filled();
    db.delete(b"b2").expect("delete");
    db.put(b"b25", b"x").expect("put");
    let rows = db.scan(b"b", b"b", 10).expect("scan");
    assert_eq!(keys(&rows), vec!["b1", "b25", "b3", "b4"]);
}
