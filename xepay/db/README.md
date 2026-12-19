# `db/`

The two storage engines of the node, copied here from their own projects and used as
path dependencies of the `xepay` crate (`Cargo.toml`). Which one is compiled in is a Cargo feature;
see `docs/STORAGE_ENGINES.md`.

| Folder | What it is | Version | License |
| --- | --- | --- | --- |
| `src/fjall/` | `fjall`, an LSM-tree key-value store (the default engine). Source of `fjall` 3.1.13 without its examples, tests and CI files. Its own dependencies (`lsm-tree`, `byteview`, `dashmap`, `flume`, `xxhash-rust`, `lz4_flex`, ...) still come from crates.io. | 3.1.13 | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE` in the folder) |
| `src/redb/` | `redb`, a copy-on-write B-tree in one file. Source of `redb` 5.0.1 without its tests, examples, docs, CI files and `crates/`. Its `Cargo.toml` is changed (see below). | 5.0.1 | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE` in the folder) |

Rules for this folder:

- The files are the upstream ones. There are two changes, each marked with a `XEPAY:` comment.
  The first is one line in `db/src/fjall/src/lib.rs`: `#![allow(dead_code)]`, because a path
  dependency shows the compiler warnings and upstream has two unused items. The second is
  `db/src/redb/Cargo.toml`: upstream it is the root of its own cargo workspace, and cargo refuses that
  inside the workspace of the node ("multiple workspace roots found"), so the `[workspace]` table
  is removed and the inherited fields are written out. `src/` of redb is untouched. Take a newer version
  by replacing the whole folder, repeat that one change, and update the version column above, the
  `NOTICE` and `docs/STORAGE_ENGINES.md`.
- The folder is listed in `exclude` of the workspace in `Cargo.toml`, so it is a dependency and not
  a member: `cargo fmt --all`, `cargo clippy` and `cargo test` do not run on it.
- xepay is named in each storage engine folder, and only in places that are not the copyright: an
  `XEPAY.md`, a banner on top of the `README.md`, the `description` in `Cargo.toml`, and one
  `// XEPAY:` comment line at the top of every `.rs` file. The license files, the copyright lines
  and the authors are not touched.
- Nothing here is compiled unless its feature is on.
