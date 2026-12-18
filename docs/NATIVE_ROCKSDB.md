# RocksDB engine

The state database (`chainstate/`) and the block index are key-value directories. The node reads and
writes them through one small store, `storage/src/kv/`, and the engine under it is **RocksDB** (C++),
the copy in `db/src/rocksdb/`, which is the stable tag **v11.13.2** of <https://github.com/facebook/rocksdb>.
It is built by `build.rs` with CMake and linked statically. No database crate is imported: the
earlier pure-Rust engine (`rusty-leveldb`) and the `rocksdb` feature are gone, and a plain
`cargo build --release` builds RocksDB.

Nothing above `storage/src/kv/` knows the engine. The consensus rules, the block format and the
state root do not depend on it. The node prints the engine at start (`storage=rocksdb`).

Whether RocksDB removes the crash `thread 'rpc-conn' has overflowed its stack` is **not proven**: the
cause was never found. Run the stress script (`scripts/src/xepay-stress-stop.sh`) on this build and look.

## The contract of the store

`storage/src/kv/mod.rs` and `tests/src/integration/kv_test.rs`:

- A read that fails is an `Err`, never "not found". The accessors of the state database that have
  no error to return (`tip`, `get_pubkey`, `auth_hash_of`) record the failure; from then on no block
  is applied and nothing is written (`StateDB::read_fault`) until the node is restarted.
- A value is never empty (a C allocator may return NULL for 0 bytes, which would read as "absent").
  A write of one is refused.
- A write with `sync`, and `flush`, return when the data is on disk: RocksDB syncs its write-ahead
  log (`rocksdb_flush_wal` with sync for `flush`), and then the store fsyncs the log, the manifest,
  `CURRENT` and the directory itself. A failure of any of these is an error.
- RocksDB opens with `paranoid_checks` and reads with `verify_checksums`, so a damaged table or log
  is an error. Nothing is compressed.
- Listing the entries starts at the first key (a test checks the smallest and the largest key).
- A database directory records its engine in a file next to it (`blocks/index` has
  `blocks/index.engine`), not inside it. A directory that holds a database and has no marker was made
  by the pure-Rust engine of earlier builds (`rusty-leveldb`).

## What happens to a database that does not open

`open_state_db` wipes and rebuilds the state database (derived data, replayed from the blocks) only
when the error says the files are damaged (`is_corruption_error`) or that another engine wrote them.
Every other failure (a lock held by another process, a full disk, too many open files, a permission)
is returned and no file is touched. A lock is recognised by its text
(`IO error: While lock file: <dir>/LOCK: Resource temporarily unavailable` from another process,
`IO error: lock hold by current process ...` from the same one).

## Building

`build.rs` runs CMake on `db/src/rocksdb/` with the options listed in `build.rs` (`CMAKE_OPTIONS`: the
static library only, no tools or tests, no compression libraries, `PORTABLE`), and links the result
statically. No crate is added and no library has to be installed. Where the compiler has a static
`libstdc++.a`, the node carries it too; otherwise the build prints a warning and the node needs
`libstdc++.so` at run time.

What you need on the build machine: **CMake 3.13 or newer** and a **C++20 compiler** (g++ 11 or newer,
or clang++ 14 or newer).

The build is **fast by default**: a *unity* build (CMake puts four source files into one compiler run,
so the many headers of RocksDB are read a quarter as often), at `-O1`, without warnings. Measured with
g++ 13 on two cores, that is **4 minutes** where the plain build (every file alone, `-O3`) takes about
30. The static library has the same C API (1774 exported `rocksdb_*` functions) and passes
`scripts/src/rocksdb-smoke.c`. If the fast build fails for any reason, `build.rs` prints a warning and
makes the plain build instead. About 1 GB of RAM per compiler process.

| Variable | Effect |
|---|---|
| `XEPAY_ROCKSDB_JOBS=N` | compilers that run at once, no cap (`make build` sets it to the CPU count; `JOBS=N` changes it) |
| `XEPAY_ROCKSDB_OPT=0..3 or s` | optimisation level of the fast build (default `1`; `3` is what the plain build uses) |
| `XEPAY_ROCKSDB_FAST=0` | the plain build (`-O3`, one run per file): slow, for a node that is meant to be as quick as it can |
| `XEPAY_NO_CCACHE=1` | do not use `ccache`, which is used when it is installed |

`-O1` costs some speed of the database code itself (reads and writes of the state), not of the
Xephash proof of work or the signatures, which are Rust. Use `XEPAY_ROCKSDB_OPT=2` or
`XEPAY_ROCKSDB_FAST=0` for a node where that matters.

`NUM_JOBS` (cargo sets it, `cargo build -j N` changes it) is used, capped at 8, when
`XEPAY_ROCKSDB_JOBS` is not set. On a phone, use `JOBS=2`. The result is cached in `target/`, so the
next build only links. Every cargo profile (`dev` for `cargo clippy`, `release`) has its own cache and
compiles RocksDB once.

```
cargo build --release
cargo test --features skip-pow --release --test integration kv_test
```

`CXX`, `CC` and `CMAKE` select another compiler or CMake. Cross builds are refused (build on the
target machine). Windows is not supported: the POSIX build of RocksDB is used, and the Windows
packaging files do not build until a Windows build of RocksDB is added and tested.

`scripts/src/check-rocksdb-build.sh [build-dir]` builds the library the same way without cargo (the
plain build), runs `scripts/src/rocksdb-smoke.c` against the C API (open, batch, sync, iterate, lock
error, plain file), then damages a table file and checks that the damage is reported.

RocksDB is compiled with C++ exceptions on (its default). It does not throw across its C API, and
an allocation failure inside it ends the process.

`make build` prints the percentage, the time spent and a guess of the time left every few seconds
(`scripts/src/build-progress.sh`). Plain cargo prints nothing while the build script runs. To see the progress, follow the log from another
terminal: `tail -f target/release/rocksdb-build.log` (`target/debug/` for `cargo clippy`); the last line
shows `[ NN%]`, and `ps aux | grep -c cc1plus` shows the compilers at work. If the percentage does not
move for several minutes and `free -m` shows no free memory, lower `JOBS`.


```
cargo build --release
cargo test --features skip-pow --release --test integration kv_test
```

`CXX`, `CC` and `CMAKE` select another compiler or CMake. Cross builds are refused (build on the
target machine). Windows is not supported: the POSIX build of RocksDB is used, and the Windows
packaging files do not build until a Windows build of RocksDB is added and tested.

`scripts/src/check-rocksdb-build.sh [build-dir]` builds the library the same way without cargo, runs
`scripts/src/rocksdb-smoke.c` against the C API (open, batch, sync, iterate, lock error, plain file),
then damages a table file and checks that the damage is reported.

RocksDB is compiled with C++ exceptions on (its default). It does not throw across its C API, and
an allocation failure inside it ends the process.

## The copy in `db/src/rocksdb/`

See `docs/vendor/rocksdb.md`: the tag, what was left out, and the SHA-256 list that
`tests/src/repo/test_kv.py` checks. RocksDB is used under the Apache License 2.0 (`NOTICE`).

## A data folder from before RocksDB

Earlier builds stored the block index and the state with the pure-Rust engine. This build cannot read
those directories, and it does not need to: both are derived from the block files.

- The **block index** (`blocks/index`) is moved to `blocks/index.rusty-leveldb` (nothing is
  deleted), a new index is made, and `load_chain` builds it from the block files (`blk*.dat`,
  `storage/src/blocks/repair.rs`): `[node] the block index is empty but block files exist.
  Building it from the block files...`. The tree of blocks from genesis is rebuilt and the branch with
  the most chainwork becomes the active chain. Side blocks come back as side blocks. Blocks that the
  old index had marked `Invalid` are not remembered (the old index cannot be read); if one of them
  was a valid-looking block on the best branch, the replay of the state refuses it and the node
  stops with the error instead of building on it.
- The **state database** (`chainstate/state`) is wiped and rebuilt by replaying the chain, at the
  first start (`open_state_db`). The replay verifies every declared state root.
- The wallet, the mempool and the configuration are not touched.

Before the first start of this build on real data, back it up: `cp -a ~/.xepay ~/.xepay.bak`.
After a successful start and a few blocks, `~/.xepay/blocks/index.rusty-leveldb` and
`~/.xepay/blocks/index.before-repair` can be deleted to free the space. Do not run this build and an
older build on the same folder.
