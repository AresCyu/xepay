# `db/`

Third-party database source that is copied into the repository unchanged.

`src/rocksdb/` is RocksDB, the stable tag v11.13.2, used under the Apache License 2.0. It is the database of the node: every build compiles it (`build.rs` runs CMake on it). The rest of the node never touches this folder: it reaches the engine through `storage/src/kv/`.

Do not edit files here. `docs/vendor/rocksdb.sha256` holds the SHA-256 of every file and `tests/src/repo/test_kv.py` checks it. What is known about the copy, what was left out, and how to replace it: `docs/vendor/rocksdb.md`. The engine itself: `docs/NATIVE_ROCKSDB.md`.
