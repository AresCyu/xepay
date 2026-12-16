# Native LevelDB

The state database (`chainstate/`) and the block index are LevelDB directories. The node reads and
writes them through one small store, `storage/kv/`, so the engine under it can be chosen when the
node is built:

| Build | Engine |
|---|---|
| `cargo build --release` (default) | `rusty-leveldb`, pure Rust |
| `cargo build --release --features native-leveldb` | Google's LevelDB (C++), from the system library |

Nothing above `storage/kv/` knows which engine runs. The consensus rules, the block format and the
state root do not depend on it.

## Building with the native engine

The native engine links the system library `libleveldb` (no crate is added):

```
sudo apt install libleveldb-dev        # Debian, Ubuntu, Termux's Ubuntu
cargo build --release --features native-leveldb
cargo test --features skip-pow --release --test integration kv_test
```

LevelDB is licensed under the BSD 3-clause license (Copyright (c) 2011 The LevelDB Authors, see
https://github.com/google/leveldb). `storage/kv/native.rs` only declares and calls its C API.

## Switching an existing datadir

Both engines use the LevelDB file format, but this has not been proven for every datadir. Before a
datadir is opened with the other engine:

1. Stop the node and copy the whole datadir (`cp -a ~/.xepay ~/.xepay.bak`).
2. Start the node of the other build on the copy first (`xepayd -datadir=...`), check `getinfo`
   and `verifychain`.
3. Only then use it on the real datadir. The state database can always be rebuilt from the blocks,
   so a state that does not open is replayed, not lost.

Do not move a datadir back and forth between the two engines while the node runs on it.
