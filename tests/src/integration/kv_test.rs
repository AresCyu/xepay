// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The key-value store under the state database and the block index. The engine is fjall (the default) or
//! redb, chosen when the node is built; the same tests hold either one to the contract of
//! `storage/src/kv/mod.rs`.

use tempfile::tempdir;
use xepay::storage::kv::{
    marker_path, set_aside, KvBatch, KvDb, ENGINE, ENGINE_MISMATCH, LEGACY_ENGINE,
    LEGACY_ENGINE_MARKER,
};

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
        vec![
            b"\x00meta".to_vec(),
            b"a".to_vec(),
            b"b".to_vec(),
            b"c".to_vec()
        ]
    );
    let entries = db.entries().expect("entries");
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[1], (b"a".to_vec(), b"x".to_vec()));
}

#[test]
fn the_smallest_key_is_returned_from_memory_from_the_log_and_from_the_tables() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    // Hash-like keys: the smallest one is at an arbitrary place in the order of writing.
    let keys: Vec<Vec<u8>> = (0..300u32)
        .map(|i| format!("{:08x}", i.wrapping_mul(2_654_435_761)).into_bytes())
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    {
        let mut db = KvDb::open(&path).expect("open");
        for k in &keys {
            db.put(k, b"v").expect("put");
        }
        // Still in the write buffer.
        assert_eq!(db.keys().expect("keys"), sorted);
        db.flush().expect("flush");
    }
    // Read back from the log (and tables) after a reopen.
    let mut db = KvDb::open(&path).expect("reopen");
    let entries = db.entries().expect("entries");
    assert_eq!(entries.len(), keys.len());
    assert_eq!(entries[0].0, sorted[0]);
    assert_eq!(entries[entries.len() - 1].0, sorted[sorted.len() - 1]);
    assert_eq!(db.keys().expect("keys"), sorted);
    // The same keys, one by one.
    for k in &keys {
        assert_eq!(db.get(k), Ok(Some(b"v".to_vec())));
    }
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
    assert!(
        matches!(&refused, Err(m) if m.contains("empty value")),
        "{:?}",
        refused
    );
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
    assert!(entries
        .iter()
        .all(|(_, v)| v.as_slice() == 19u32.to_be_bytes()));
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
    // `ENGINE` is a constant per build, so compare it through a runtime value.
    let name: String = ENGINE.to_string();
    assert!(name == "fjall" || name == "redb", "{}", name);
}

#[test]
fn a_new_database_records_the_engine_that_made_it() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    drop(KvDb::open(&path).expect("open"));
    let marker = std::fs::read_to_string(marker_path(&path)).expect("the marker exists");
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
    std::fs::write(marker_path(&path), "some-other-engine\n").expect("write the marker");
    let refused = KvDb::open(&path);
    assert!(
        matches!(&refused, Err(m) if m.starts_with(ENGINE_MISMATCH) && m.contains("some-other-engine")),
        "{:?}",
        refused.err()
    );
    // The refusal changed nothing: the marker is still the foreign one.
    let marker = std::fs::read_to_string(marker_path(&path)).expect("marker");
    assert_eq!(marker.trim(), "some-other-engine");
}

#[test]
fn a_database_from_before_the_marker_is_taken_for_the_old_engine_and_refused() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    {
        let mut db = KvDb::open(&path).expect("open");
        db.put(b"k", b"v").expect("put");
        db.flush().expect("flush");
    }
    // A LevelDB of the earliest builds: a CURRENT file, and no marker.
    std::fs::remove_file(marker_path(&path)).expect("remove the marker");
    std::fs::write(path.join("CURRENT"), b"MANIFEST-000001\n").expect("CURRENT");
    let reopened = KvDb::open(&path);
    assert!(
        matches!(&reopened, Err(m) if m.starts_with(ENGINE_MISMATCH) && m.contains(LEGACY_ENGINE)),
        "{:?}",
        reopened.err()
    );
}

#[test]
fn a_database_of_another_engine_is_moved_aside_and_a_new_one_opens() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    {
        let mut db = KvDb::open(&path).expect("open");
        db.put(b"k", b"v").expect("put");
        db.flush().expect("flush");
    }
    std::fs::write(marker_path(&path), format!("{}\n", LEGACY_ENGINE))
        .expect("marker of the old engine");

    let moved = set_aside(&path)
        .expect("set aside")
        .expect("a folder was moved");
    assert_eq!(moved, dir.path().join(format!("db.{}", LEGACY_ENGINE)));
    assert!(moved.is_dir(), "nothing was deleted");
    assert!(!path.exists());
    assert!(!marker_path(&path).exists());

    // A new database opens at the old place, and is not touched by a second call.
    let mut db = KvDb::open(&path).expect("a new database opens");
    assert_eq!(db.get(b"k"), Ok(None));
    db.put(b"n", b"1").expect("put");
    db.flush().expect("flush");
    drop(db);
    assert_eq!(set_aside(&path), Ok(None));

    // A second old database does not overwrite the first moved folder.
    std::fs::write(marker_path(&path), format!("{}\n", LEGACY_ENGINE)).expect("marker again");
    let again = set_aside(&path).expect("set aside").expect("moved again");
    assert_ne!(again, moved);
    assert!(moved.exists() && again.exists());
}

#[test]
fn a_database_of_this_engine_and_a_missing_folder_are_not_set_aside() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    assert_eq!(set_aside(&path), Ok(None));
    drop(KvDb::open(&path).expect("open"));
    assert_eq!(set_aside(&path), Ok(None));
    assert!(path.is_dir());
}

#[test]
fn a_synced_write_leaves_its_files_the_marker_and_the_lock_on_disk() {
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
    assert!(!names.is_empty(), "the engine wrote its files");
    // The marker and the lock are NOT inside the directory (an engine may refuse a file it does not
    // know); they are next to it.
    assert!(
        !names
            .iter()
            .any(|n| n.contains("XEPAY") || n.ends_with(".engine") || n.ends_with(".lock")),
        "{:?}",
        names
    );
    assert!(marker_path(&path).is_file());
    assert!(xepay::storage::kv::lock_path(&path).is_file());
}

/// One opener at a time, whatever the engine: the lock is the store's own.
#[test]
fn a_database_that_is_open_cannot_be_opened_a_second_time() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    let first = KvDb::open(&path).expect("open");
    let second = KvDb::open(&path);
    assert!(
        matches!(&second, Err(m) if m.contains("temporarily unavailable") && m.contains(".lock")),
        "{:?}",
        second.err()
    );
    assert!(xepay::storage::block_index::is_lock_error(
        &second.err().unwrap()
    ));
    drop(first);
    // Let go, and it opens again.
    drop(KvDb::open(&path).expect("open after the first was dropped"));
}

/// The bug that stopped a node on its second start: the marker used to be written inside the
/// database directory. A directory with such a file opens, and the file is moved out.
#[test]
fn a_marker_that_an_earlier_build_wrote_inside_the_directory_is_moved_out() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    {
        let mut db = KvDb::open(&path).expect("open");
        db.put(b"k", b"v").expect("put");
        db.flush().expect("flush");
    }
    std::fs::remove_file(marker_path(&path)).expect("remove the new marker");
    std::fs::write(path.join(LEGACY_ENGINE_MARKER), format!("{}\n", ENGINE)).expect("old marker");

    let mut db = KvDb::open(&path).expect("a directory with the old marker opens");
    assert_eq!(db.get(b"k"), Ok(Some(b"v".to_vec())));
    assert!(
        !path.join(LEGACY_ENGINE_MARKER).exists(),
        "the old marker is gone from the directory"
    );
    let marker = std::fs::read_to_string(marker_path(&path)).expect("the new marker");
    assert_eq!(marker.trim(), ENGINE);
}

/// A database can be opened again and again (the first version of the marker made the second open
/// fail).
#[test]
fn a_database_opens_again_and_again() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    for round in 0u8..4 {
        let mut db = KvDb::open(&path).expect("open");
        db.put(&[round], b"v").expect("put");
        db.flush().expect("flush");
    }
    let mut db = KvDb::open(&path).expect("open");
    for round in 0u8..4 {
        assert_eq!(db.get(&[round]), Ok(Some(b"v".to_vec())));
    }
}

/// A marker whose directory was wiped does not stop a new database there.
#[test]
fn a_marker_without_its_database_does_not_stop_a_new_one() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("db");
    drop(KvDb::open(&path).expect("open"));
    std::fs::remove_dir_all(&path).expect("wipe the directory");
    std::fs::write(marker_path(&path), "some-other-engine\n").expect("stale marker");
    drop(KvDb::open(&path).expect("a new database opens"));
    let marker = std::fs::read_to_string(marker_path(&path)).expect("marker");
    assert_eq!(marker.trim(), ENGINE);
}
