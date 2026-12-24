# Storage engines

The node keeps two small databases: the **block index** (`<datadir>/blocks/index`) and the **state
database** (`<datadir>/chainstate/state_db`). Both go through one door, `storage/src/kv/mod.rs`, and
under that door there is one of two engines, chosen when the node is built. Both are Rust crates:
there is no C or C++ to compile, and no CMake.

| Engine | Cargo feature | Kind | Chosen for |
| --- | --- | --- | --- |
| `fjall` (default) | `fjall` | LSM-tree | many writes: this is what a syncing node does |
| `redb` | `redb` | copy-on-write B-tree, one file, checksums | fast reads, a small and simple file layout |

## Building

```sh
cargo build --release                                           # fjall
cargo build --release --no-default-features --features redb     # redb
make build                                                      # fjall
ENGINE=redb make build                                          # redb
```

Building with both features gives fjall; building with none is a compile error. The name of the
engine in the binary is `xepay::storage::kv::ENGINE`.

## Where the engines come from

The source of both engines is in `db/src/` (see `db/README.md`): `fjall` 3.1.13 and `redb` 5.0.1,
used as path dependencies of the `xepay` crate and listed in `exclude` of the
workspace, so `cargo fmt --all`, `cargo clippy` and `cargo test` do not run on them. The
dependencies of fjall itself (`lsm-tree`, `byteview`, `dashmap`, `flume`, `xxhash-rust`, ...)
still come from crates.io. redb has no required dependency. The edits are the manifest of redb (its own `[workspace]`
table is removed, see `db/README.md`); the code in `src/` is as upstream, except one `#![allow(dead_code)]` line in fjall's `lib.rs` and one `#![allow(warnings, missing_docs, clippy::all, clippy::cargo, ...)]` line in each `lib.rs` (`docs/VENDORING.md`).

## Requirements

- Rust 1.90 or later (fjall 3.1 needs 1.90; redb 4 needs 1.89). The store's own lock file uses
  `std::fs::File::try_lock`, stable since 1.89. The `xepay-core` and `xepay-crypto` crates keep
  their own, lower minimum.
- Licenses: fjall and redb are both MIT OR Apache-2.0, in the allow list of `deny.toml`.

## First build: Cargo.lock

`Cargo.lock` is pinned. The dependencies of fjall (from crates.io) were added without network
access, so they are not in `Cargo.lock` yet. Run once, **without**
`--locked`:

```sh
cargo build --release
git add Cargo.lock && git commit -m "Lock the storage engine dependencies"
```

Cargo adds the missing packages and keeps every version that is already pinned. Do not run
`cargo generate-lockfile`: it would move all pins. After the commit, `--locked` (CI, the
Dockerfiles) works again.

## What the store guarantees

Both engines are held to the same contract by `tests/src/integration/kv_test.rs`:

- a read that fails is an `Err`, never "not found";
- an empty value is refused (the node never writes one);
- a write with `sync = true` is on disk when the call returns, and so is `flush()`;
- `entries()` lists every key exactly once, in key order.

Around the engine the store adds:

- **A lock file** next to the directory (`index.lock`, `state.lock`), taken with `File::try_lock`.
  A second process on the same directory gets "Resource temporarily unavailable (the database is
  open elsewhere)", which the node reports as a lock, not as damage.
- **An engine marker** next to the directory (`index.engine`, `state.engine`) that names the engine
  that made it. Opening a directory with another engine's marker fails with `ENGINE_MISMATCH`.
  The marker is written before the engine is first opened, so a crash in between does not leave a
  database without a name.

Only an error that says the files are damaged ("corrupt", "Unrecoverable", a failed decode of one
of our own records) may lead to the state database being wiped and rebuilt; a full disk, a
permission or a lock never does.

## Data folders from earlier builds

Older builds used a pure-Rust LevelDB, and for a while RocksDB. Their files cannot be read by
fjall or redb, so on start:

- The **block index** of another engine is moved to `blocks/index.<engine>` (for example
  `index.rocksdb`, `index.rusty-leveldb`; a number is added if the name is taken), and a new index
  is made from the block files (`blk*.dat`), as `-repair` does: the tree is built from genesis and
  the tip is the chain with the most work.
- The **state database** of another engine is moved to `chainstate/state_db.<engine>` and a new one is
  built by replaying the active chain. A state database that is damaged (not just made by another
  engine) is deleted and rebuilt.
- Block files, wallet, peers and configuration are not touched. Nothing is deleted: the moved
  index can be removed by hand once the node runs.

What is lost: the list of blocks that an old index had marked `Invalid`. They are checked again if
a peer sends them.

Back up first if the folder matters: `cp -a ~/.xepay ~/.xepay.bak`.

To switch between fjall and redb on a data folder that already has the other one, the same
rule applies (the index is moved aside and rebuilt, the state is rebuilt). Setting
`XEPAY_ALLOW_ENGINE_SWITCH=1` lets `KvDb::open` replace an existing directory of another engine
without the check; the node does this itself only through the steps above.

## Honest status

fjall and redb are younger than RocksDB or LevelDB. The code under `storage/src/kv/` was written
against their source in `db/src/` and has the same tests as any other engine, but it has not been
compiled or run by its author: the first runs on real data are the real test. If a start fails with an engine error, send the log; the block files are
the source of truth, and `-repair` or `-reindex` rebuild everything from them.

## Speed

Which engine is faster depends on the work. During a sync, the time goes mostly to checking
(proof of work, signatures) and to the synced write that makes each block durable. The engine
changes the second part; the first is the same with either. Measure on your hardware with
`ENGINE=redb` and the default, and keep the one that syncs faster for you.
