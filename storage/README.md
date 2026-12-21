# `storage/`

Everything that is written to disk: block files, the block index, the account state and its trie, snapshots, and the key-value engine under them.

`blocks/` (append-only block files, index, undo data, reorganization journal), `accounts/` (the state database, the trie, snapshots), `index/` (optional indexes, not consensus: the address index), `kv/` (the one door to the key-value engine: fjall or redb, see `docs/STORAGE_ENGINES.md`).

Rules of the store: a failed read is an error, never "not found"; a synced write is on disk when it returns (`storage/src/kv/mod.rs`).

## Files

| File | What it holds |
|---|---|
| `mod.rs` | Storage layer for XEPAY. |
| `accounts/account.rs` | Account structure for the Merkle-trie state trie. |
| `accounts/mod.rs` | The account state |
| `accounts/proof.rs` | Merkle proofs of the state trie: `verify` checks the nodes of `StateTrie::prove` against a state root (`docs/LIGHT_CLIENT_PROOFS.md`). |
| `accounts/snapshot.rs` | State snapshots |
| `accounts/state.rs` | Flat key-value state database. |
| `accounts/trie.rs` | Hexary Merkle Patricia Trie used for the state root. |
| `blocks/block_index.rs` | Persistent block index. |
| `blocks/block_store.rs` | Append-only block storage in flat files, modeled after established designs's `blk*.dat` files. |
| `blocks/mod.rs` | Block files and what belongs to them |
| `blocks/reorg_journal.rs` | Journal of a chain reorganization. |
| `blocks/repair.rs` | Repair of the block index from the block files (`blk*.dat`) when the stored chain has a gap. |
| `blocks/undo.rs` | Undo data for fast chain reorganization. |
| `index/mod.rs` | Optional indexes that the node keeps next to its consensus data. |
| `index/addr_index.rs` | The address index (`-addrindex`): history of an address, newest first, kept in step with the active chain (`docs/ADDRESS_INDEX.md`). |
| `kv/mod.rs` | The key-value store under the state database and the block index. |
| `kv/fjall_engine.rs` | The fjall engine (LSM-tree), the default. |
| `kv/redb_engine.rs` | The redb engine (copy-on-write B-tree), with `--no-default-features --features redb`. |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
