# `storage/`

Everything that is written to disk: block files, the block index, the account state and its trie, snapshots, and the key-value engine under them.

`blocks/` (append-only block files, index, undo data, reorganization journal), `accounts/` (the state database, the trie, snapshots), `kv/` (the one door to the key-value engine: `rusty-leveldb` by default, RocksDB with `--features rocksdb`, see `docs/NATIVE_ROCKSDB.md`).

Rules of the store: a failed read is an error, never "not found"; a synced write is on disk when it returns (`storage/src/kv/mod.rs`).

## Files

| File | What it holds |
|---|---|
| `mod.rs` | Storage layer for XEPAY. |
| `accounts/account.rs` | Account structure for the Merkle-trie state trie. |
| `accounts/mod.rs` | The account state |
| `accounts/snapshot.rs` | State snapshots |
| `accounts/state.rs` | Flat key-value state database backed by LevelDB. |
| `accounts/trie.rs` | Hexary Merkle Patricia Trie used for the state root. |
| `blocks/block_index.rs` | Persistent block index backed by LevelDB. |
| `blocks/block_store.rs` | Append-only block storage in flat files, modeled after established designs's `blk*.dat` files. |
| `blocks/mod.rs` | Block files and what belongs to them |
| `blocks/reorg_journal.rs` | Journal of a chain reorganization. |
| `blocks/repair.rs` | Repair of the block index from the block files (`blk*.dat`) when the stored chain has a gap. |
| `blocks/undo.rs` | Undo data for fast chain reorganization. |
| `kv/mod.rs` | The key-value store under the state database and the block index. |
| `kv/rocksdb.rs` | RocksDB (C++) through its C API (`db/src/rocksdb/include/rocksdb/c.h`). |
| `kv/rusty.rs` | The default engine |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
