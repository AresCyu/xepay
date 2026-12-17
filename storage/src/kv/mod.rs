// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The key-value store under the state database and the block index.
//!
//! The node needs very little from its store: get, put, delete, an atomic batch with an optional
//! fsync, a flush, and "every entry". This module is that small surface, so the engine under it can
//! be chosen at build time:
//!
//! - default: `rusty-leveldb` (pure Rust), see `rusty.rs`;
//! - `--features rocksdb`: RocksDB (C++), the copy in `db/src/rocksdb/`, built by `build.rs` with CMake
//!   and linked statically, see `rocksdb.rs`.
//!
//! The contract is the same for both, and `tests/src/integration/kv_test.rs` holds both to it:
//!
//! - a read that fails is an `Err`, never a `None` ("not found");
//! - a value is never empty (an empty value cannot be told from "absent" through every C
//!   allocator), so a write of one is refused;
//! - a write with `sync`, and `flush`, return only when the data is on disk: the engine syncs its
//!   log, and then this module syncs the log, the manifest and the directory itself, so that a
//!   file created since the last sync cannot vanish in a power loss;
//! - a database directory records the engine that created it, in a file NEXT TO the directory
//!   (`index` has `index.engine`), and another engine refuses to open it (see
//!   `docs/NATIVE_ROCKSDB.md`). The record is not inside the directory because `rusty-leveldb`
//!   refuses to open a directory that holds a file whose name it does not know.

use std::path::{Path, PathBuf};

#[cfg(feature = "rocksdb")]
mod rocksdb;
#[cfg(not(feature = "rocksdb"))]
mod rusty;

#[cfg(feature = "rocksdb")]
use rocksdb::Engine;
#[cfg(not(feature = "rocksdb"))]
use rusty::Engine;

/// Which engine this build uses.
#[cfg(feature = "rocksdb")]
pub const ENGINE: &str = "rocksdb";
/// Which engine this build uses.
#[cfg(not(feature = "rocksdb"))]
pub const ENGINE: &str = "rusty-leveldb";

/// The name that the first builds that had a marker gave to a file INSIDE the database
/// directory. `rusty-leveldb` fails with `While parsing "XEPAY_ENGINE": unknown file type` when it
/// finds it, so it is moved out of the directory the next time the directory is opened.
pub const LEGACY_ENGINE_MARKER: &str = "XEPAY_ENGINE";

/// The suffix of the file next to a database directory that names the engine that created it.
pub const ENGINE_MARKER_SUFFIX: &str = ".engine";

/// Set to `1` to let this build open (and re-stamp) a directory that another engine created.
/// Back the directory up first.
pub const SWITCH_ENV: &str = "XEPAY_ALLOW_ENGINE_SWITCH";

/// Prefix of the error that `KvDb::open` returns for a directory of another engine.
pub const ENGINE_MISMATCH: &str = "engine mismatch";

/// One write of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchOp {
    Put(Vec<u8>, Vec<u8>),
    Delete(Vec<u8>),
}

/// Writes that are applied together or not at all.
#[derive(Debug, Default, Clone)]
pub struct KvBatch {
    ops: Vec<BatchOp>,
}

impl KvBatch {
    pub fn new() -> Self {
        KvBatch { ops: Vec::new() }
    }

    pub fn put(&mut self, key: &[u8], value: &[u8]) {
        self.ops.push(BatchOp::Put(key.to_vec(), value.to_vec()));
    }

    pub fn delete(&mut self, key: &[u8]) {
        self.ops.push(BatchOp::Delete(key.to_vec()));
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn ops(&self) -> &[BatchOp] {
        &self.ops
    }

    /// The first write that the store refuses, if any (an empty value).
    fn refusal(&self) -> Option<String> {
        self.ops.iter().find_map(|op| match op {
            BatchOp::Put(key, value) if value.is_empty() => Some(format!(
                "an empty value is not supported (key of {} bytes)",
                key.len()
            )),
            _ => None,
        })
    }
}

/// An open store. Not `Sync`: callers wrap it in a `Mutex`.
pub struct KvDb {
    engine: Engine,
    path: PathBuf,
}

/// True when `dir` already holds a LevelDB (it has a CURRENT file).
fn holds_a_database(dir: &Path) -> bool {
    dir.join("CURRENT").is_file()
}

/// Where the engine marker of the database directory `dir` is: a file next to it, named like the
/// directory with `.engine` added (`blocks/index` has `blocks/index.engine`).
pub fn marker_path(dir: &Path) -> PathBuf {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "db".to_string());
    dir.with_file_name(format!("{}{}", name, ENGINE_MARKER_SUFFIX))
}

/// An earlier build wrote the marker inside the database directory, where `rusty-leveldb` cannot
/// stand it. Move it out: its content becomes the marker next to the directory (unless that one
/// already exists), and the file in the directory is removed.
fn migrate_legacy_marker(dir: &Path) -> Result<(), String> {
    let old = dir.join(LEGACY_ENGINE_MARKER);
    let text = match std::fs::read_to_string(&old) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("cannot read {}: {}", old.display(), e)),
    };
    let new = marker_path(dir);
    if !new.exists() {
        std::fs::write(&new, text.trim().to_string() + "\n")
            .map_err(|e| format!("cannot write {}: {}", new.display(), e))?;
    }
    std::fs::remove_file(&old).map_err(|e| format!("cannot remove {}: {}", old.display(), e))
}

/// Check the engine marker of `dir` before the engine touches it. A directory without a marker
/// that holds a database was made before markers existed, by `rusty-leveldb`. A marker of a
/// directory that holds no database (it was wiped) says nothing: the database there is new.
fn check_marker(dir: &Path) -> Result<(), String> {
    migrate_legacy_marker(dir)?;
    let marker = marker_path(dir);
    if !holds_a_database(dir) {
        return Ok(()); // a new database
    }
    let found = match std::fs::read_to_string(&marker) {
        Ok(text) => text.trim().to_string(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "rusty-leveldb".to_string(),
        Err(e) => return Err(format!("cannot read {}: {}", marker.display(), e)),
    };
    if found == ENGINE {
        return Ok(());
    }
    if std::env::var(SWITCH_ENV).map(|v| v == "1").unwrap_or(false) {
        return Ok(());
    }
    Err(format!(
        "{}: {} was written by {} and this build uses {}. Use the build that wrote it, or back the \
         directory up and set {}=1 (see docs/NATIVE_ROCKSDB.md)",
        ENGINE_MISMATCH,
        dir.display(),
        found,
        ENGINE,
        SWITCH_ENV
    ))
}

impl KvDb {
    /// Open the store in `path`, creating it when it does not exist.
    pub fn open(path: &Path) -> Result<Self, String> {
        check_marker(path)?;
        let engine = Engine::open(path)?;
        let db = KvDb {
            engine,
            path: path.to_path_buf(),
        };
        // Stamped after the engine opened it, so a directory that did not open is left alone.
        let marker = marker_path(path);
        let stamped = std::fs::read_to_string(&marker)
            .map(|t| t.trim() == ENGINE)
            .unwrap_or(false);
        if !stamped {
            std::fs::write(&marker, format!("{}\n", ENGINE))
                .map_err(|e| format!("cannot write {}: {}", marker.display(), e))?;
        }
        Ok(db)
    }

    /// The value of `key`, `None` when it is absent. A read that fails is an `Err`.
    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        self.engine.get(key)
    }

    /// Write one value. Durable after the next `flush` (or any synced `write`).
    pub fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), String> {
        let mut batch = KvBatch::new();
        batch.put(key, value);
        self.write(batch, false)
    }

    /// Remove one key (no error when it is absent).
    pub fn delete(&mut self, key: &[u8]) -> Result<(), String> {
        let mut batch = KvBatch::new();
        batch.delete(key);
        self.write(batch, false)
    }

    /// Apply the batch atomically. With `sync` the data is on disk when this returns.
    pub fn write(&mut self, batch: KvBatch, sync: bool) -> Result<(), String> {
        if let Some(why) = batch.refusal() {
            return Err(why);
        }
        self.engine.write(&batch, sync)?;
        if sync {
            self.sync_files()?;
        }
        Ok(())
    }

    /// Make every earlier write durable.
    pub fn flush(&mut self) -> Result<(), String> {
        self.engine.flush()?;
        self.sync_files()
    }

    /// Every entry, in key order.
    pub fn entries(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        self.engine.entries()
    }

    /// Every key, in key order.
    pub fn keys(&mut self) -> Result<Vec<Vec<u8>>, String> {
        Ok(self.engine.entries()?.into_iter().map(|(k, _)| k).collect())
    }

    fn sync_files(&self) -> Result<(), String> {
        crate::datadir::sync_leveldb_dir(&self.path)
            .map_err(|e| format!("cannot sync {}: {}", self.path.display(), e))
    }
}
