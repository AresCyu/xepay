# `db/`

The two storage engines of the node, copied here unchanged from their own projects and used as
path dependencies of the `xepay` crate (`Cargo.toml`). Which one is compiled in is a Cargo feature;
see `docs/STORAGE_ENGINES.md`.

| Folder | What it is | Version | License |
| --- | --- | --- | --- |
| `src/fjall/` | `fjall`, an LSM-tree key-value store (the default engine). Source of `fjall` 3.1.13 without its examples, tests and CI files. Its own dependencies (`lsm-tree`, `byteview`, `dashmap`, `flume`, `xxhash-rust`, `lz4_flex`, ...) still come from crates.io. | 3.1.13 | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE` in the folder) |
| `src/redb/` | `redb`, a copy-on-write B-tree in one file. Source of `redb` 5.0.1 without its tests, examples, docs and CI files; `crates/` stays because the crate's own `[workspace]` lists it. | 5.0.1 | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE` in the folder) |

Rules for this folder:

- The files are the upstream ones. Do not edit them; take a newer version by replacing the whole
  folder, and update the version column above, the `NOTICE` and `docs/STORAGE_ENGINES.md`.
- The folder is listed in `exclude` of the workspace in `Cargo.toml`, so it is a dependency and not
  a member: `cargo fmt --all`, `cargo clippy` and `cargo test` do not run on it.
- Nothing here is compiled unless its feature is on.
