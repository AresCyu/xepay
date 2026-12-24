// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The `redb` engine (a copy-on-write B-tree written in Rust), for `storage/src/kv/mod.rs`.
//!
//! The database is the one file `data.redb` in the directory, with one table, `main`. A write is
//! one transaction. A commit with `Durability::Immediate` (the default of redb) is on disk when it
//! returns; a write that did not ask for it commits with `Durability::None`, and the next
//! synced write or `flush` (an empty transaction with `Immediate`) makes it durable.

use std::path::Path;

use redb::{Database, Durability, ReadableDatabase, ReadableTable, TableDefinition};

use super::{BatchOp, KvBatch};

const TABLE: TableDefinition<&[u8], &[u8]> = TableDefinition::new("main");
const FILE: &str = "data.redb";

pub struct Engine {
    db: Database,
}

impl Engine {
    pub fn open(path: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(path)
            .map_err(|e| format!("cannot create {}: {}", path.display(), e))?;
        let file = path.join(FILE);
        let db = Database::create(&file)
            .map_err(|e| format!("cannot open {}: {}", file.display(), e))?;
        // The table exists from the first open, so that a read of an empty database is a read.
        let txn = db
            .begin_write()
            .map_err(|e| format!("cannot begin a write: {}", e))?;
        txn.open_table(TABLE)
            .map_err(|e| format!("cannot open the table of {}: {}", file.display(), e))?;
        txn.commit()
            .map_err(|e| format!("cannot commit the table of {}: {}", file.display(), e))?;
        Ok(Engine { db })
    }

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let txn = self
            .db
            .begin_read()
            .map_err(|e| format!("read failed: {}", e))?;
        let table = txn
            .open_table(TABLE)
            .map_err(|e| format!("read failed: {}", e))?;
        let found = table.get(key).map_err(|e| format!("read failed: {}", e))?;
        Ok(found.map(|guard| guard.value().to_vec()))
    }

    pub fn write(&mut self, batch: &KvBatch, sync: bool) -> Result<(), String> {
        if batch.is_empty() {
            return Ok(());
        }
        let mut txn = self
            .db
            .begin_write()
            .map_err(|e| format!("write failed: {}", e))?;
        let durability = if sync {
            Durability::Immediate
        } else {
            Durability::None
        };
        txn.set_durability(durability)
            .map_err(|e| format!("write failed: {}", e))?;
        {
            let mut table = txn
                .open_table(TABLE)
                .map_err(|e| format!("write failed: {}", e))?;
            for op in batch.ops() {
                match op {
                    BatchOp::Put(key, value) => {
                        table
                            .insert(key.as_slice(), value.as_slice())
                            .map_err(|e| format!("write failed: {}", e))?;
                    }
                    BatchOp::Delete(key) => {
                        table
                            .remove(key.as_slice())
                            .map_err(|e| format!("write failed: {}", e))?;
                    }
                }
            }
        }
        txn.commit().map_err(|e| format!("write failed: {}", e))
    }

    /// Every earlier write is on disk when this returns: an empty transaction that commits with
    /// `Immediate` persists the ones before it.
    pub fn flush(&mut self) -> Result<(), String> {
        let mut txn = self
            .db
            .begin_write()
            .map_err(|e| format!("sync failed: {}", e))?;
        txn.set_durability(Durability::Immediate)
            .map_err(|e| format!("sync failed: {}", e))?;
        txn.commit().map_err(|e| format!("sync failed: {}", e))
    }

    pub fn entries(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        let txn = self
            .db
            .begin_read()
            .map_err(|e| format!("read failed: {}", e))?;
        let table = txn
            .open_table(TABLE)
            .map_err(|e| format!("read failed: {}", e))?;
        let mut out = Vec::new();
        for item in table.iter().map_err(|e| format!("read failed: {}", e))? {
            let (key, value) = item.map_err(|e| format!("read failed: {}", e))?;
            out.push((key.value().to_vec(), value.value().to_vec()));
        }
        Ok(out)
    }

    /// Up to `limit` entries whose key starts with `prefix`, in key order, from the first key
    /// that is `>= start`.
    pub fn scan(
        &mut self,
        prefix: &[u8],
        start: &[u8],
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        let txn = self
            .db
            .begin_read()
            .map_err(|e| format!("read failed: {}", e))?;
        let table = txn
            .open_table(TABLE)
            .map_err(|e| format!("read failed: {}", e))?;
        let mut out = Vec::new();
        for item in table
            .range(start..)
            .map_err(|e| format!("read failed: {}", e))?
        {
            if out.len() >= limit {
                break;
            }
            let (key, value) = item.map_err(|e| format!("read failed: {}", e))?;
            if !key.value().starts_with(prefix) {
                break;
            }
            out.push((key.value().to_vec(), value.value().to_vec()));
        }
        Ok(out)
    }
}
