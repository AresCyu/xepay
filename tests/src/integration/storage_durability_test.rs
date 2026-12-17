// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

use std::path::PathBuf;

use xepay::block::Block;
use xepay::datadir;
use xepay::storage::block_index::{is_corruption_error, is_lock_error, BlockStatus};
use xepay::storage::block_store::BlockStore;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("xepay_{}_{}_{}", tag, std::process::id(), nanos));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn write_atomic_replaces_file_and_leaves_no_temp_file() {
    let dir = temp_dir("atomic");
    let path = dir.join("data.json");

    datadir::write_atomic(&path, b"first", false).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"first");

    datadir::write_atomic(&path, b"second, longer than the first", false).unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"second, longer than the first"
    );

    // Shorter content must not leave a tail of the previous version.
    datadir::write_atomic(&path, b"x", false).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"x");

    assert!(!dir.join("data.json.tmp").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn write_atomic_private_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("private");
    let path = dir.join("wallet.dat");

    // Even over an existing world-readable file the result must be 0600.
    std::fs::write(&path, b"old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

    datadir::write_atomic(&path, b"secret", true).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(std::fs::read(&path).unwrap(), b"secret");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_store_roundtrip_and_truncation_is_detected() {
    let dir = temp_dir("blocks");
    let store = BlockStore::open(&dir).unwrap();

    let genesis = Block::genesis();
    store.write_block(&genesis, BlockStatus::Active).unwrap();

    let read = store.read_block(&genesis.hash).unwrap().unwrap();
    assert_eq!(read.hash, genesis.hash);
    assert_eq!(read.index, 0);

    // Cut the block file short: the record now claims more bytes than the
    // file holds, which must be reported as corruption (not panic, not
    // allocate a huge buffer, not return garbage).
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("blk00000.dat"))
        .unwrap();
    file.set_len(10).unwrap();
    drop(file);

    assert!(store.read_block(&genesis.hash).is_err());
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lock_errors_are_recognised_but_corruption_is_not() {
    assert!(is_lock_error(
        "Status { code: LockError, err: \"lock held\" }"
    ));
    assert!(is_lock_error(
        "Resource temporarily unavailable (os error 11)"
    ));
    // The word "block" contains "lock": it must never count as a lock error,
    // otherwise a corrupt database would no longer be rebuilt.
    assert!(!is_lock_error(
        "Status { code: Corruption, err: \"bad block\" }"
    ));
}

#[test]
fn the_rocksdb_lock_messages_are_recognised() {
    // The texts below are the ones RocksDB 11.17 gave in scripts/src/check-rocksdb-build.sh and in a
    // second process on the same directory.
    for msg in [
        "IO error: While lock file: /root/.xepay/chainstate/state/LOCK: Resource temporarily unavailable",
        "IO error: lock hold by current process, acquire time 1797462427 acquiring thread 6991: /root/.xepay/blocks/index/LOCK: No locks available",
    ] {
        assert!(is_lock_error(msg), "{}", msg);
    }
    assert!(!is_lock_error("IO error: `/x/plain' exists but is not a directory"));
}

#[test]
fn the_leveldb_style_lock_messages_are_recognised() {
    for msg in [
        "IO error: lock /root/.xepay/chainstate/state/LOCK: already held by process",
        "IO error: lock /root/.xepay/chainstate/state/LOCK: Resource temporarily unavailable",
        "IO error: lock /root/.xepay/chainstate/state/LOCK: Permission denied",
    ] {
        assert!(is_lock_error(msg), "{}", msg);
    }
    // Not locks: a corrupt table, and a file that merely has "lock" in its name.
    assert!(!is_lock_error("Corruption: bad block contents"));
    assert!(!is_lock_error("IO error: /root/.xepay/blocks/index/000005.ldb: No such file"));
}

#[test]
fn only_real_damage_counts_as_corruption() {
    for msg in [
        "Corruption: truncated block read",
        "Status { code: Corruption, err: \"bad block\" }",
        "Status { code: InvalidData, err: \"checksum\" }",
        "corrupt account record: RLP decode error: RlpIsTooShort",
        "Corruption: block checksum mismatch: stored(context removed) = 3318501288, computed = 1509610921, type = 4  in /x/000009.sst offset 81 size 1190, block_type = Properties  The file /x/MANIFEST-000013 may be corrupted.",
    ] {
        assert!(is_corruption_error(msg), "{}", msg);
    }
    // These must never lead to a database being wiped.
    for msg in [
        "IO error: lock /x/LOCK: already held by process",
        "IO error: While lock file: /x/LOCK: Resource temporarily unavailable",
        "IO error: /x/000007.log: No space left on device",
        "IO error: /x/000007.ldb: Too many open files",
        "IO error: /x/CURRENT: Permission denied",
        "engine mismatch: /x was written by rusty-leveldb",
    ] {
        assert!(!is_corruption_error(msg), "{}", msg);
    }
}
