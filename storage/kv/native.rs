// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Google's LevelDB (C++) through its C API (`leveldb/include/leveldb/c.h`).
//! Built only with `--features native-leveldb`: `build.rs` compiles the copy in `leveldb/` and
//! links it statically, so a C++ compiler is needed at build time and nothing at run time.
//! LevelDB is licensed under the BSD 3-clause license (Copyright (c) 2011 The LevelDB Authors,
//! `leveldb/LICENSE`); this file only declares and calls its C API.

use std::ffi::{c_char, c_uchar, c_void, CStr, CString};
use std::path::Path;
use std::ptr;

use super::{BatchOp, KvBatch};

#[repr(C)]
struct LevelDb {
    _private: [u8; 0],
}
#[repr(C)]
struct Options {
    _private: [u8; 0],
}
#[repr(C)]
struct ReadOptions {
    _private: [u8; 0],
}
#[repr(C)]
struct WriteOptions {
    _private: [u8; 0],
}
#[repr(C)]
struct WriteBatch {
    _private: [u8; 0],
}
#[repr(C)]
struct Iterator {
    _private: [u8; 0],
}

// The library itself is built and linked by `build.rs` (static, from `leveldb/`).
extern "C" {
    fn leveldb_open(options: *const Options, name: *const c_char, errptr: *mut *mut c_char) -> *mut LevelDb;
    fn leveldb_close(db: *mut LevelDb);
    fn leveldb_get(
        db: *mut LevelDb,
        options: *const ReadOptions,
        key: *const c_char,
        keylen: usize,
        vallen: *mut usize,
        errptr: *mut *mut c_char,
    ) -> *mut c_char;
    fn leveldb_write(
        db: *mut LevelDb,
        options: *const WriteOptions,
        batch: *mut WriteBatch,
        errptr: *mut *mut c_char,
    );
    fn leveldb_create_iterator(db: *mut LevelDb, options: *const ReadOptions) -> *mut Iterator;
    fn leveldb_iter_destroy(iter: *mut Iterator);
    fn leveldb_iter_valid(iter: *const Iterator) -> c_uchar;
    fn leveldb_iter_seek_to_first(iter: *mut Iterator);
    fn leveldb_iter_next(iter: *mut Iterator);
    fn leveldb_iter_key(iter: *const Iterator, klen: *mut usize) -> *const c_char;
    fn leveldb_iter_value(iter: *const Iterator, vlen: *mut usize) -> *const c_char;
    fn leveldb_iter_get_error(iter: *const Iterator, errptr: *mut *mut c_char);
    fn leveldb_writebatch_create() -> *mut WriteBatch;
    fn leveldb_writebatch_destroy(batch: *mut WriteBatch);
    fn leveldb_writebatch_put(batch: *mut WriteBatch, key: *const c_char, klen: usize, val: *const c_char, vlen: usize);
    fn leveldb_writebatch_delete(batch: *mut WriteBatch, key: *const c_char, klen: usize);
    fn leveldb_options_create() -> *mut Options;
    fn leveldb_options_destroy(options: *mut Options);
    fn leveldb_options_set_create_if_missing(options: *mut Options, value: c_uchar);
    fn leveldb_readoptions_create() -> *mut ReadOptions;
    fn leveldb_readoptions_destroy(options: *mut ReadOptions);
    fn leveldb_writeoptions_create() -> *mut WriteOptions;
    fn leveldb_writeoptions_destroy(options: *mut WriteOptions);
    fn leveldb_writeoptions_set_sync(options: *mut WriteOptions, value: c_uchar);
    fn leveldb_free(ptr: *mut c_void);
}

/// Turn the error string of the C API into a `String` and free it. `err` null means no error.
///
/// SAFETY: `err` is null or a NUL-terminated string allocated by LevelDB.
unsafe fn take_error(err: *mut c_char) -> Option<String> {
    if err.is_null() {
        return None;
    }
    let text = CStr::from_ptr(err).to_string_lossy().to_string();
    leveldb_free(err as *mut c_void);
    Some(text)
}

pub struct Engine {
    db: *mut LevelDb,
    read: *mut ReadOptions,
    write: *mut WriteOptions,
    write_sync: *mut WriteOptions,
}

// SAFETY: LevelDB handles may be used from any thread (its documentation: a DB is safe for
// concurrent use). The node additionally serializes every call behind a `Mutex`.
unsafe impl Send for Engine {}

impl Engine {
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| "the database path holds a NUL byte".to_string())?;
        // SAFETY: plain calls of the C API with valid pointers; every handle created here is
        // either stored in the `Engine` (freed in `Drop`) or destroyed before returning.
        unsafe {
            let options = leveldb_options_create();
            leveldb_options_set_create_if_missing(options, 1);
            let mut err: *mut c_char = ptr::null_mut();
            let db = leveldb_open(options, name.as_ptr(), &mut err);
            leveldb_options_destroy(options);
            if let Some(e) = take_error(err) {
                return Err(e);
            }
            if db.is_null() {
                return Err("leveldb_open returned no database and no error".to_string());
            }
            let write = leveldb_writeoptions_create();
            let write_sync = leveldb_writeoptions_create();
            leveldb_writeoptions_set_sync(write_sync, 1);
            Ok(Engine {
                db,
                read: leveldb_readoptions_create(),
                write,
                write_sync,
            })
        }
    }

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        // SAFETY: `self.db` and `self.read` are live handles; `key` is valid for `key.len()` bytes;
        // the returned buffer (when not null) holds `len` bytes and is freed after the copy.
        unsafe {
            let mut err: *mut c_char = ptr::null_mut();
            let mut len: usize = 0;
            let value = leveldb_get(
                self.db,
                self.read,
                key.as_ptr() as *const c_char,
                key.len(),
                &mut len,
                &mut err,
            );
            if let Some(e) = take_error(err) {
                return Err(e);
            }
            if value.is_null() {
                return Ok(None);
            }
            let copy = std::slice::from_raw_parts(value as *const u8, len).to_vec();
            leveldb_free(value as *mut c_void);
            Ok(Some(copy))
        }
    }

    pub fn write(&mut self, batch: &KvBatch, sync: bool) -> Result<(), String> {
        // SAFETY: the batch handle lives only inside this block and is destroyed on every path;
        // the key and value slices are valid while their `put`/`delete` call runs (LevelDB copies them).
        unsafe {
            let native = leveldb_writebatch_create();
            for op in batch.ops() {
                match op {
                    BatchOp::Put(k, v) => leveldb_writebatch_put(
                        native,
                        k.as_ptr() as *const c_char,
                        k.len(),
                        v.as_ptr() as *const c_char,
                        v.len(),
                    ),
                    BatchOp::Delete(k) => {
                        leveldb_writebatch_delete(native, k.as_ptr() as *const c_char, k.len())
                    }
                }
            }
            let mut err: *mut c_char = ptr::null_mut();
            let options = if sync { self.write_sync } else { self.write };
            leveldb_write(self.db, options, native, &mut err);
            leveldb_writebatch_destroy(native);
            match take_error(err) {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }

    /// A synced write of nothing makes every earlier write durable (they share one log).
    pub fn flush(&mut self) -> Result<(), String> {
        self.write(&KvBatch::new(), true)
    }

    pub fn entries(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        // SAFETY: the iterator is destroyed on every path; key and value pointers are valid until
        // the next call on the iterator and are copied at once.
        unsafe {
            let iter = leveldb_create_iterator(self.db, self.read);
            leveldb_iter_seek_to_first(iter);
            let mut out = Vec::new();
            while leveldb_iter_valid(iter) != 0 {
                let mut klen: usize = 0;
                let mut vlen: usize = 0;
                let k = leveldb_iter_key(iter, &mut klen);
                let v = leveldb_iter_value(iter, &mut vlen);
                out.push((
                    std::slice::from_raw_parts(k as *const u8, klen).to_vec(),
                    std::slice::from_raw_parts(v as *const u8, vlen).to_vec(),
                ));
                leveldb_iter_next(iter);
            }
            let mut err: *mut c_char = ptr::null_mut();
            leveldb_iter_get_error(iter, &mut err);
            leveldb_iter_destroy(iter);
            match take_error(err) {
                Some(e) => Err(e),
                None => Ok(out),
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: every handle was created in `open` and is released exactly once, the database last.
        unsafe {
            leveldb_readoptions_destroy(self.read);
            leveldb_writeoptions_destroy(self.write);
            leveldb_writeoptions_destroy(self.write_sync);
            leveldb_close(self.db);
        }
    }
}

