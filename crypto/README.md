# `crypto/`

The crate `xepay-crypto`: SHA3-256 and Xephash, Ed25519 keys, signatures and addresses, wallet encryption
and the encrypted P2P transport, in `src/`; its command line tool in `cmd/`.

## Third-party crates in `src/`

Ed25519 and the key agreement of the P2P transport come from the dalek crates, copied from the tags of
`github.com/dalek-cryptography/curve25519-dalek` at the versions that `Cargo.lock` has pinned all along, so
the signatures and addresses that are valid are exactly the same:

| Folder in `src/` | What it is | Version | Tag | License |
| --- | --- | --- | --- | --- |
| `ed25519-dalek/` | Ed25519 signatures and verification; depends on the two crates below by relative path | 2.2.0 | `ed25519-2.2.0` | BSD-3-Clause |
| `curve25519-dalek/` | the curve arithmetic under it, also used directly by `transport.rs` for X25519 | 4.1.3 | `curve25519-4.1.3` | BSD-3-Clause |
| `curve25519-derive/` (crate `curve25519-dalek-derive`) | procedural macro of `curve25519-dalek` (x86_64 backend) | 0.1.1 | `curve25519-4.1.3` | MIT OR Apache-2.0 |

They are pruned of tests, test vectors and docs that nothing compiles (`docs/` of `curve25519-dalek`
stays: its source includes it). Their own dependencies (`sha2`, `subtle`, `zeroize`, `rand_core`,
`digest`, `cfg-if`, ...) are not here: `make vendor` copies them (`docs/VENDORING.md`). The `main` branch of
that repository is a newer major version (ed25519-dalek 3.0.0, curve25519-dalek 5.x) and is **not** the
code xepay runs.

The folders are listed in `exclude` of the workspace in `Cargo.toml`: they are dependencies, not
members, so `cargo fmt --all`, `cargo clippy` and `cargo test` do not run on them. Their files are
the upstream ones except that tests, test vectors and unused docs were left out, that each `lib.rs` has one `#![allow(warnings, missing_docs, clippy::all, clippy::cargo, ...)]` line marked `XEPAY: lint-only` (a path dependency is linted like our own code, and `cargo clippy -- -D warnings` would otherwise fail on upstream style), and that the
`path` of `curve25519-dalek-derive` in `curve25519-dalek/Cargo.toml` names the folder
`../curve25519-derive` (marked with a `XEPAY:` comment). In `ed25519-dalek/Cargo.toml` the `[dev-dependencies]` and `[[bench]]` are
left out (they name a path dependency on `x25519-dalek` that is not copied, and cargo reads it even for a
dependency). Take a newer
version only with the care of a consensus change: a different `ed25519-dalek` can accept or refuse
a signature that the old one did the other way.
