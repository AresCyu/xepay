// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The `fjall` engine (an LSM-tree written in Rust), for `storage/src/kv/mod.rs`.
//!
//! One keyspace, `main`, holds every entry. Writes go to fjall's journal and its memtable, and are
//! on disk when `persist(SyncAll)` returns; a batch is atomic. Reads see every write that returned.

use std::path::Path;

use fjall::{Database, Keyspace, KeyspaceCreateOptions, PersistMode};

use super::{BatchOp, KvBatch};

const KEYSPACE: &str = "main";

pub struct Engine {
    // The keyspace is dropped before the database, so that nothing is left that holds the files.
    keyspace: Keyspace,
    db: Database,
}

impl Engine {
    pub fn open(path: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(path)
            .map_err(|e| format!("cannot create {}: {}", path.display(), e))?;
        let db = Database::builder(path)
            .open()
            .map_err(|e| format!("cannot open {}: {}", path.display(), e))?;
        let keyspace = db
            .keyspace(KEYSPACE, KeyspaceCreateOptions::default)
            .map_err(|e| format!("cannot open the keyspace of {}: {}", path.display(), e))?;
        Ok(Engine { keyspace, db })
    }

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        match self.keyspace.get(key) {
            Ok(Some(value)) => Ok(Some(value.to_vec())),
            Ok(None) => Ok(None),
            Err(e) => Err(format!("read failed: {}", e)),
        }
    }

    pub fn write(&mut self, batch: &KvBatch, sync: bool) -> Result<(), String> {
        if batch.is_empty() {
            return Ok(());
        }
        let mut write = self.db.batch();
        for op in batch.ops() {
            match op {
                BatchOp::Put(key, value) => {
                    write.insert(&self.keyspace, key.clone(), value.clone())
                }
                BatchOp::Delete(key) => write.remove(&self.keyspace, key.clone()),
            }
        }
        write.commit().map_err(|e| format!("write failed: {}", e))?;
        if sync {
            self.flush()?;
        }
        Ok(())
    }

    /// Every earlier write is on disk when this returns.
    pub fn flush(&mut self) -> Result<(), String> {
        self.db
            .persist(PersistMode::SyncAll)
            .map_err(|e| format!("sync failed: {}", e))
    }

    pub fn entries(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        let mut out = Vec::new();
        for guard in self.keyspace.iter() {
            let (key, value) = guard
                .into_inner()
                .map_err(|e| format!("read failed: {}", e))?;
            out.push((key.to_vec(), value.to_vec()));
        }
        Ok(out)
    }

    /// Up to `limit` entries whose key starts with `prefix`, in key order, from the first key
    /// that is `>= start` (an iterator over the range, so a deep page does not read the ones
    /// before it).
    pub fn scan(
        &mut self,
        prefix: &[u8],
        start: &[u8],
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        let mut out = Vec::new();
        for guard in self.keyspace.range::<Vec<u8>, _>(start.to_vec()..) {
            if out.len() >= limit {
                break;
            }
            let (key, value) = guard
                .into_inner()
                .map_err(|e| format!("read failed: {}", e))?;
            if !key.starts_with(prefix) {
                break;
            }
            out.push((key.to_vec(), value.to_vec()));
        }
        Ok(out)
    }
}
