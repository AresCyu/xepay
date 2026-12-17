# RocksDB engine

The state database (`chainstate/`) and the block index are key-value directories. The node reads and
writes them through one small store, `storage/src/kv/`, so the engine under it is chosen when the node is
built:

| Build | Engine (named in the marker file) |
|---|---|
| `cargo build --release` (default) | `rusty-leveldb`, pure Rust |
| `cargo build --release --features rocksdb` | RocksDB (C++), the copy in `db/src/rocksdb/` (`rocksdb`) |

Nothing above `storage/src/kv/` knows which engine runs. The consensus rules, the block format and the
state root do not depend on it. The node prints the engine at start (`storage=...`).

**Status.** `--features rocksdb` is opt-in. The default stays `rusty-leveldb` until the RocksDB
build has run on the machines that matter (a phone included) and its tests pass there; switching
the default is a one-line change of `default = ["rocksdb"]` in `Cargo.toml`. Whether RocksDB removes
the crash `thread 'rpc-conn' has overflowed its stack` is **not proven**: the cause was never
found, so run the stress script (`scripts/src/xepay-stress-stop.sh`) on a RocksDB build and look.

## The contract of the store

Both engines are held to the same contract (`storage/src/kv/mod.rs`, `tests/src/integration/kv_test.rs`):

- A read that fails is an `Err`, never "not found". (`rusty-leveldb`'s own `get` turns every failure
  into `None`; the store uses its `get_at` instead.) The accessors of the state database that have
  no error to return (`tip`, `get_pubkey`, `auth_hash_of`) record the failure; from then on no block
  is applied and nothing is written (`StateDB::read_fault`) until the node is restarted.
- A value is never empty (a C allocator may return NULL for 0 bytes, which would read as "absent").
  A write of one is refused.
- A write with `sync`, and `flush`, return when the data is on disk: RocksDB syncs its write-ahead
  log (`rocksdb_flush_wal` with sync for `flush`), and then the store fsyncs the log, the manifest,
  `CURRENT` and the directory itself. A failure of any of these is an error.
- RocksDB opens with `paranoid_checks` and reads with `verify_checksums`, so a damaged table or log
  is an error. Nothing is compressed.
- A database directory records its engine in a file next to it (`blocks/index` has `blocks/index.engine`), not inside it: `rusty-leveldb` refuses a directory that holds a file whose name it does not know. Another engine refuses to open the directory. The first builds that had a marker wrote it inside the directory as `XEPAY_ENGINE`; it is moved out the next time the directory is opened.

## What happens to a database that does not open

`open_state_db` wipes and rebuilds the state database (derived data, replayed from the blocks) only
when the error says the files are damaged (`is_corruption_error`) or that another engine wrote them.
Every other failure (a lock held by another process, a full disk, too many open files, a permission)
is returned and no file is touched. The block index is never wiped. A lock is recognised by its text
(`IO error: While lock file: <dir>/LOCK: Resource temporarily unavailable` from another process,
`IO error: lock hold by current process ...` from the same one).

## Building

`build.rs` runs CMake on `db/src/rocksdb/` with the options listed in `build.rs` (`CMAKE_OPTIONS`: the
static library only, no tools or tests, no compression libraries, `PORTABLE`), and links the result
statically. No crate is added and no library has to be installed. Where the compiler has a static
`libstdc++.a`, the node carries it too; otherwise the build prints a warning and the node needs
`libstdc++.so` at run time.

What you need on the build machine: **CMake 3.13 or newer** and a **C++20 compiler** (g++ 11 or newer,
or clang++ 14 or newer). The first build compiles about 760 C++ files: expect 20 to 40 minutes on two
cores and about 1 GB of RAM per compiler process. `NUM_JOBS` (cargo sets it, `cargo build -j N`
changes it) is the number of compilers that run at once, capped at 8. On a phone, use `-j 1` or `-j 2`.
The result is cached in `target/`, so the next build only links.

```
cargo build --release --features rocksdb
cargo test --features skip-pow,rocksdb --release --test integration kv_test
```

`CXX`, `CC` and `CMAKE` select another compiler or CMake. Cross builds are refused (build on the
target machine). The feature is not supported on Windows.

`scripts/src/check-rocksdb-build.sh [build-dir]` builds the library the same way without cargo, runs
`scripts/src/rocksdb-smoke.c` against the C API (open, batch, sync, iterate, lock error, plain file),
then damages a table file and checks that the damage is reported.

RocksDB is compiled with C++ exceptions on (its default). It does not throw across its C API, and
an allocation failure inside it ends the process.

## The copy in `db/src/rocksdb/`

See `docs/vendor/rocksdb.md`: what is known about the copy, what was left out, the SHA-256 list that
`tests/src/repo/test_kv.py` checks, and the open item of pinning it to an upstream tag. RocksDB is used
under the Apache License 2.0 (`NOTICE`).

## Switching an existing datadir

The engines do not read each other's directories, and the node does not rely on it:

- A directory that one engine made is refused by the other (`engine mismatch`). A directory made
  before the marker existed counts as made by `rusty-leveldb`.
- The **state database** needs no migration: on a mismatch it is wiped and rebuilt from the blocks
  at the next start (`open_state_db`).
- The **block index** is not wiped. To move a datadir to the other engine, back it up
  (`cp -a ~/.xepay ~/.xepay.bak`), start the node of the other build on a copy with
  `XEPAY_ALLOW_ENGINE_SWITCH=1`, and check `getinfo` and `verifychain` before using the real
  directory. Do not switch back and forth while the node runs on it. A fresh datadir (a new
  `--datadir`) that syncs from the network needs none of this.
