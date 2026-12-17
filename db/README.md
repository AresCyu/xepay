# `db/`

Third-party database source that is copied into the repository unchanged.

`src/rocksdb/` is RocksDB 11.17.0, used under the Apache License 2.0. It is compiled only when the node is built with `--features rocksdb` (`build.rs` runs CMake on it). The rest of the node never touches this folder: it reaches the engine through `storage/src/kv/`.

Do not edit files here. `docs/vendor/rocksdb.sha256` holds the SHA-256 of every file and `tests/src/repo/test_kv.py` checks it. What is known about the copy, what was left out, and how to replace it: `docs/vendor/rocksdb.md`. The engine itself: `docs/NATIVE_ROCKSDB.md`.
