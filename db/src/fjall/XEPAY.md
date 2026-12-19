# fjall in xepay

This folder is a copy of `fjall` 3.1.13, used by XEPAY (the `xepay` crate) as one of its two storage
engines. It holds the block index and the state database of the node (see
`docs/STORAGE_ENGINES.md` and `db/README.md` in the xepay repository).

The code, the license files (`LICENSE-MIT`, `LICENSE-APACHE`) and the copyright of the
fjall authors are not changed by xepay. The few edits made for xepay are marked with a `XEPAY:`
comment.

## Where xepay names this crate

- `Cargo.toml`: the `description` ends with "(copy used by xepay as a storage engine)".
- `README.md`: a banner on top.
- Every `.rs` file: one first line, `// XEPAY: ...`.
- Not changed: `LICENSE-MIT`, `LICENSE-APACHE`, the `// Copyright ...` lines, `license` and `authors`.

## How xepay uses it

- Chosen by Cargo feature (`fjall`), see `docs/STORAGE_ENGINES.md`.
- Wrapped by `storage/src/kv/fjall_engine.rs`, which offers `open`, `get`, `write`, `flush` and
  `entries` to the rest of the node.
- Holds the block index (`blocks/index`) and the state database (`chainstate/state`).
