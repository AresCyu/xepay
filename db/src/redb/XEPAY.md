# redb in xepay

This folder is a copy of `redb` 5.0.1, used by XEPAY (the `xepay` crate) as one of its two storage
engines. It holds the block index and the state database of the node (see
`docs/STORAGE_ENGINES.md` and `db/README.md` in the xepay repository).

The code, the license files (`LICENSE-MIT`, `LICENSE-APACHE`) and the copyright of the
redb authors are not changed by xepay. The few edits made for xepay are marked with a `XEPAY:`
comment.
