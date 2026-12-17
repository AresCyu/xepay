// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! RocksDB (C++) through its C API (`db/src/rocksdb/include/rocksdb/c.h`).
//! Built only with `--features rocksdb`: `build.rs` builds the copy in `db/src/rocksdb/` with CMake
//! and links it statically, so CMake and a C++20 compiler are needed at build time and nothing at
//! run time. RocksDB is dual licensed (Apache 2.0 or GPLv2); this project uses it under the
//! Apache License 2.0, see `db/src/rocksdb/LICENSE.Apache`. This file only declares and calls its
//! C API.

use std::ffi::{c_char, c_int, c_uchar, c_void, CStr, CString};
use std::path::Path;
use std::ptr;

use super::{BatchOp, KvBatch};

#[repr(C)]
struct RocksDb {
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

// The library itself is built and linked by `build.rs` (static, from `db/src/rocksdb/`).
extern "C" {
    fn rocksdb_open(options: *const Options, name: *const c_char, errptr: *mut *mut c_char) -> *mut RocksDb;
    fn rocksdb_close(db: *mut RocksDb);
    fn rocksdb_get(
        db: *mut RocksDb,
        options: *const ReadOptions,
        key: *const c_char,
        keylen: usize,
        vallen: *mut usize,
        errptr: *mut *mut c_char,
    ) -> *mut c_char;
    fn rocksdb_write(
        db: *mut RocksDb,
        options: *const WriteOptions,
        batch: *mut WriteBatch,
        errptr: *mut *mut c_char,
    );
    fn rocksdb_create_iterator(db: *mut RocksDb, options: *const ReadOptions) -> *mut Iterator;
    fn rocksdb_iter_destroy(iter: *mut Iterator);
    fn rocksdb_iter_valid(iter: *const Iterator) -> c_uchar;
    fn rocksdb_iter_seek_to_first(iter: *mut Iterator);
    fn rocksdb_iter_next(iter: *mut Iterator);
    fn rocksdb_iter_key(iter: *const Iterator, klen: *mut usize) -> *const c_char;
    fn rocksdb_iter_value(iter: *const Iterator, vlen: *mut usize) -> *const c_char;
    fn rocksdb_iter_get_error(iter: *const Iterator, errptr: *mut *mut c_char);
    fn rocksdb_writebatch_create() -> *mut WriteBatch;
    fn rocksdb_writebatch_destroy(batch: *mut WriteBatch);
    fn rocksdb_writebatch_put(batch: *mut WriteBatch, key: *const c_char, klen: usize, val: *const c_char, vlen: usize);
    fn rocksdb_writebatch_delete(batch: *mut WriteBatch, key: *const c_char, klen: usize);
    fn rocksdb_options_create() -> *mut Options;
    fn rocksdb_options_destroy(options: *mut Options);
    fn rocksdb_options_set_create_if_missing(options: *mut Options, value: c_uchar);
    fn rocksdb_options_set_paranoid_checks(options: *mut Options, value: c_uchar);
    fn rocksdb_options_set_compression(options: *mut Options, value: c_int);
    fn rocksdb_readoptions_set_verify_checksums(options: *mut ReadOptions, value: c_uchar);
    fn rocksdb_readoptions_create() -> *mut ReadOptions;
    fn rocksdb_readoptions_destroy(options: *mut ReadOptions);
    fn rocksdb_writeoptions_create() -> *mut WriteOptions;
    fn rocksdb_writeoptions_destroy(options: *mut WriteOptions);
    fn rocksdb_writeoptions_set_sync(options: *mut WriteOptions, value: c_uchar);
    fn rocksdb_options_set_write_buffer_size(options: *mut Options, bytes: usize);
    fn rocksdb_options_set_max_background_jobs(options: *mut Options, jobs: c_int);
    fn rocksdb_options_set_keep_log_file_num(options: *mut Options, count: usize);
    fn rocksdb_options_set_max_log_file_size(options: *mut Options, bytes: usize);
    fn rocksdb_flush_wal(db: *mut RocksDb, sync: c_uchar, errptr: *mut *mut c_char);
    fn rocksdb_free(ptr: *mut c_void);
}

/// Turn the error string of the C API into a `String` and free it. `err` null means no error.
///
/// SAFETY: `err` is null or a NUL-terminated string allocated by RocksDB.
unsafe fn take_error(err: *mut c_char) -> Option<String> {
    if err.is_null() {
        return None;
    }
    let text = CStr::from_ptr(err).to_string_lossy().to_string();
    rocksdb_free(err as *mut c_void);
    Some(text)
}

/// Destroy the option handles that are not null.
///
/// SAFETY: every pointer is null or a live handle that is not used afterwards.
unsafe fn free_options(
    options: *mut Options,
    read: *mut ReadOptions,
    write: *mut WriteOptions,
    write_sync: *mut WriteOptions,
) {
    if !options.is_null() {
        rocksdb_options_destroy(options);
    }
    if !read.is_null() {
        rocksdb_readoptions_destroy(read);
    }
    if !write.is_null() {
        rocksdb_writeoptions_destroy(write);
    }
    if !write_sync.is_null() {
        rocksdb_writeoptions_destroy(write_sync);
    }
}

pub struct Engine {
    db: *mut RocksDb,
    read: *mut ReadOptions,
    write: *mut WriteOptions,
    write_sync: *mut WriteOptions,
}

// SAFETY: RocksDB handles may be used from any thread (its documentation: a DB is safe for
// concurrent use). The node additionally serializes every call behind a `Mutex`.
unsafe impl Send for Engine {}

impl Engine {
    pub fn open(path: &Path) -> Result<Self, String> {
        let name = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| "the database path holds a NUL byte".to_string())?;
        // SAFETY: plain calls of the C API with valid pointers. Every handle that is created is
        // either stored in the `Engine` (freed in `Drop`) or destroyed before this function
        // returns, on every path.
        unsafe {
            let options = rocksdb_options_create();
            let read = rocksdb_readoptions_create();
            let write = rocksdb_writeoptions_create();
            let write_sync = rocksdb_writeoptions_create();
            if options.is_null() || read.is_null() || write.is_null() || write_sync.is_null() {
                free_options(options, read, write, write_sync);
                return Err("rocksdb: out of memory while creating the options".to_string());
            }
            rocksdb_options_set_create_if_missing(options, 1);
            // A damaged table or log is an error, not data to skip; the same for every read.
            rocksdb_options_set_paranoid_checks(options, 1);
            rocksdb_readoptions_set_verify_checksums(read, 1);
            // The library is built without any compression library, and nothing is compressed
            // (`rocksdb_no_compression` is 0 in c.h).
            rocksdb_options_set_compression(options, 0);
            // The node's databases are small. A modest write buffer keeps the memory of a phone
            // low, two background jobs keep the CPU low, and the info log (`LOG`) does not grow
            // without bound.
            rocksdb_options_set_write_buffer_size(options, 16 * 1024 * 1024);
            rocksdb_options_set_max_background_jobs(options, 2);
            rocksdb_options_set_keep_log_file_num(options, 4);
            rocksdb_options_set_max_log_file_size(options, 1024 * 1024);
            rocksdb_writeoptions_set_sync(write_sync, 1);

            let mut err: *mut c_char = ptr::null_mut();
            let db = rocksdb_open(options, name.as_ptr(), &mut err);
            rocksdb_options_destroy(options);
            if let Some(e) = take_error(err) {
                free_options(ptr::null_mut(), read, write, write_sync);
                return Err(e);
            }
            if db.is_null() {
                free_options(ptr::null_mut(), read, write, write_sync);
                return Err("rocksdb_open returned no database and no error".to_string());
            }
            Ok(Engine {
                db,
                read,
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
            let value = rocksdb_get(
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
            rocksdb_free(value as *mut c_void);
            Ok(Some(copy))
        }
    }

    pub fn write(&mut self, batch: &KvBatch, sync: bool) -> Result<(), String> {
        // SAFETY: the batch handle lives only inside this block and is destroyed on every path;
        // the key and value slices are valid while their `put`/`delete` call runs (RocksDB copies them).
        unsafe {
            let native = rocksdb_writebatch_create();
            if native.is_null() {
                return Err("rocksdb: out of memory while creating a write batch".to_string());
            }
            for op in batch.ops() {
                match op {
                    BatchOp::Put(k, v) => rocksdb_writebatch_put(
                        native,
                        k.as_ptr() as *const c_char,
                        k.len(),
                        v.as_ptr() as *const c_char,
                        v.len(),
                    ),
                    BatchOp::Delete(k) => {
                        rocksdb_writebatch_delete(native, k.as_ptr() as *const c_char, k.len())
                    }
                }
            }
            let mut err: *mut c_char = ptr::null_mut();
            let options = if sync { self.write_sync } else { self.write };
            rocksdb_write(self.db, options, native, &mut err);
            rocksdb_writebatch_destroy(native);
            match take_error(err) {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }

    /// Sync the write-ahead log: every earlier write is durable when this returns.
    pub fn flush(&mut self) -> Result<(), String> {
        // SAFETY: `self.db` is a live handle; the error string is freed by `take_error`.
        unsafe {
            let mut err: *mut c_char = ptr::null_mut();
            rocksdb_flush_wal(self.db, 1, &mut err);
            match take_error(err) {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }

    pub fn entries(&mut self) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        // SAFETY: the iterator is destroyed on every path; key and value pointers are valid until
        // the next call on the iterator and are copied at once.
        unsafe {
            let iter = rocksdb_create_iterator(self.db, self.read);
            if iter.is_null() {
                return Err("rocksdb: out of memory while creating an iterator".to_string());
            }
            rocksdb_iter_seek_to_first(iter);
            let mut out = Vec::new();
            while rocksdb_iter_valid(iter) != 0 {
                let mut klen: usize = 0;
                let mut vlen: usize = 0;
                let k = rocksdb_iter_key(iter, &mut klen);
                let v = rocksdb_iter_value(iter, &mut vlen);
                out.push((
                    std::slice::from_raw_parts(k as *const u8, klen).to_vec(),
                    std::slice::from_raw_parts(v as *const u8, vlen).to_vec(),
                ));
                rocksdb_iter_next(iter);
            }
            let mut err: *mut c_char = ptr::null_mut();
            rocksdb_iter_get_error(iter, &mut err);
            rocksdb_iter_destroy(iter);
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
            free_options(ptr::null_mut(), self.read, self.write, self.write_sync);
            rocksdb_close(self.db);
        }
    }
}

