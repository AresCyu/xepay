# Native LevelDB

The state database (`chainstate/`) and the block index are LevelDB directories. The node reads and
writes them through one small store, `storage/kv/`, so the engine under it can be chosen when the
node is built:

| Build | Engine |
|---|---|
| `cargo build --release` (default) | `rusty-leveldb`, pure Rust |
| `cargo build --release --features native-leveldb` | Google's LevelDB (C++), the copy in `leveldb/` |

Nothing above `storage/kv/` knows which engine runs. The consensus rules, the block format and the
state root do not depend on it.

## Building with the native engine

`build.rs` compiles `leveldb/` with the system C++ compiler (C++17: g++ 8+ or clang++ 7+) and links
it statically. No crate is added and no library has to be installed:

```
cargo build --release --features native-leveldb
cargo test --features skip-pow,native-leveldb --release --test integration kv_test
```

`CXX` and `AR` select another compiler or archiver. `scripts/check-leveldb-build.sh` compiles the
library and runs a C smoke test against the C API without cargo. The feature is not supported on
Windows.

## The copy in `leveldb/`

An unmodified copy of Google's LevelDB (BSD 3-clause license, Copyright (c) 2011 The LevelDB
Authors, see `leveldb/LICENSE` and `leveldb/AUTHORS`). Only the files of the library target of
`leveldb/CMakeLists.txt` are compiled (no tests, no benchmarks); `tests/repo/test_kv.py` checks that
the list in `build.rs` matches it. The test and benchmark sources were left in place so the copy
stays a plain copy; replace the whole directory to update it.

## Switching an existing datadir

Both engines use the LevelDB file format, but this has not been proven for every datadir. Before a
datadir is opened with the other engine:

1. Stop the node and copy the whole datadir (`cp -a ~/.xepay ~/.xepay.bak`).
2. Start the node of the other build on the copy first (`xepayd -datadir=...`), check `getinfo`
   and `verifychain`.
3. Only then use it on the real datadir. The state database can always be rebuilt from the blocks,
   so a state that does not open is replayed, not lost.

Do not move a datadir back and forth between the two engines while the node runs on it.
