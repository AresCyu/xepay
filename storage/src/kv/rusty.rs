// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The default engine: `rusty-leveldb`, pure Rust.

use std::path::Path;

use rusty_leveldb::{LdbIterator, Options, WriteBatch, DB};

use super::{BatchOp, KvBatch};

pub struct Engine {
    db: DB,
}

impl Engine {
    pub fn open(path: &Path) -> Result<Self, String> {
        let options = Options {
            create_if_missing: true,
            ..Options::default()
        };
        let db = DB::open(path, options).map_err(|e| format!("{:?}", e))?;
        Ok(Engine { db })
    }

    /// `DB::get` of rusty-leveldb turns every failed read into `None`, which would make a damaged
    /// database look like an empty one. `get_at` reports the error, so it is used instead.
    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let snapshot = self.db.get_snapshot();
        self.db
            .get_at(&snapshot, key)
            .map_err(|e| format!("{:?}", e))
    }

    pub fn write(&mut self, batch: &KvBatch, sync: bool) -> Result<(), String> {
        let mut native = WriteBatch::new();
        for op in batch.ops() {
            match op {
                BatchOp::Put(k, v) => native.put(k, v),
                BatchOp::Delete(k) => native.delete(k),
            }
        }
        self.db
            .write(native, sync)
            .map_err(|e| format!("{:?}", e))?;
        if sync {
            // The engine's own `sync` may leave the data in its write buffer; `flush` hands it to
            // the operating system, and the store then syncs the files (see `KvDb::write`).
            self.flush()?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), String> {
        self.db.flush().map_err(|e| format!("{:?}", e))
    }

    pub fn entries(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        let mut iter = self.db.new_iter().map_err(|e| format!("{:?}", e))?;
        // A new iterator stands *before* the first entry, and `next()` advances first and then
        // reads. Calling `seek_to_first()` here would move onto the first entry and `next()` would
        // step past it: the entry with the smallest key would silently be left out.
        let mut out = Vec::new();
        while let Some((key, value)) = iter.next() {
            out.push((key, value));
        }
        Ok(out)
    }
}
