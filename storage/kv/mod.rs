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
//! - `--features native-leveldb`: Google's LevelDB (C++), linked from the system library
//!   (`libleveldb`, for example `apt install libleveldb-dev`), see `native.rs`.
//!
//! Both read and write the LevelDB file format. Nothing above this module knows which one runs.
//! Back up a datadir before opening it with the other engine, see `docs/NATIVE_LEVELDB.md`.

use std::path::Path;

#[cfg(feature = "native-leveldb")]
mod native;
#[cfg(not(feature = "native-leveldb"))]
mod rusty;

#[cfg(feature = "native-leveldb")]
use native::Engine;
#[cfg(not(feature = "native-leveldb"))]
use rusty::Engine;

/// Which engine this build uses.
#[cfg(feature = "native-leveldb")]
pub const ENGINE: &str = "leveldb (native)";
/// Which engine this build uses.
#[cfg(not(feature = "native-leveldb"))]
pub const ENGINE: &str = "rusty-leveldb";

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
}

/// An open store. Not `Sync`: callers wrap it in a `Mutex`.
pub struct KvDb {
    engine: Engine,
}

impl KvDb {
    /// Open the store in `path`, creating it when it does not exist.
    pub fn open(path: &Path) -> Result<Self, String> {
        Ok(KvDb {
            engine: Engine::open(path)?,
        })
    }

    /// The value of `key`, `None` when it is absent. A read error is an `Err`, never a silent `None`.
    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        self.engine.get(key)
    }

    /// Write one value. Durable after the next `flush` (or any synced `write`).
    pub fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), String> {
        let mut batch = KvBatch::new();
        batch.put(key, value);
        self.engine.write(&batch, false)
    }

    /// Remove one key (no error when it is absent).
    pub fn delete(&mut self, key: &[u8]) -> Result<(), String> {
        let mut batch = KvBatch::new();
        batch.delete(key);
        self.engine.write(&batch, false)
    }

    /// Apply the batch atomically. With `sync` the data is on disk when this returns.
    pub fn write(&mut self, batch: KvBatch, sync: bool) -> Result<(), String> {
        self.engine.write(&batch, sync)
    }

    /// Make every earlier write durable.
    pub fn flush(&mut self) -> Result<(), String> {
        self.engine.flush()
    }

    /// Every entry, in key order.
    pub fn entries(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        self.engine.entries()
    }

    /// Every key, in key order.
    pub fn keys(&mut self) -> Result<Vec<Vec<u8>>, String> {
        Ok(self.engine.entries()?.into_iter().map(|(k, _)| k).collect())
    }
}
