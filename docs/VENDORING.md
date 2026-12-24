# Vendored sources: building without downloads

The node is built from source that is in the repository. Three parts:

1. **Ed25519** (`ed25519-dalek` 2.2.0, `curve25519-dalek` 4.1.3, `curve25519-dalek-derive` 0.1.1):
   copied by hand from the tags `ed25519-2.2.0` and `curve25519-4.1.3` of the upstream repository
   into `crypto/`, and used as path dependencies (`crypto/README.md`). These are the versions that
   `Cargo.lock` always pinned, so the valid signatures are the same. The `main` branch is another
   major version (ed25519-dalek 3.0.0) and is not used.

2. **Storage engines** (`fjall`, `redb`): copied by hand into `db/src/` and used as path
   dependencies (`db/README.md`, `docs/STORAGE_ENGINES.md`).
3. **Every other dependency** (SHA-2, tokio, rand, AES, ...): copied into `vendor/` by
   `make vendor`, at the exact version in `Cargo.lock`.

With `vendor/` in place a build does not touch crates.io:

```sh
make vendor                          # once, needs the network
cargo build --release --offline
```

## What `make vendor` does

`scripts/src/vendor.sh` runs `cargo vendor --versioned-dirs vendor` and adds this block to
`.cargo/config.toml`:

```toml
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
```

Nothing is updated: the versions are the ones that `Cargo.lock` pins, so the code that is compiled
is the code that has been tested (the ones under `sha2`, `subtle`, `zeroize`, ... of the Ed25519 crates included).
Packages that are path dependencies (`db/src/...`, `crypto/...`) are not copied again. Running it a second time
replaces `vendor/`. `make vendor-check` says whether `vendor/` and the configuration are in place.

## Commit `vendor/`

`vendor/` belongs in the repository: the point is that a clone
builds with no network. Commit it together with `Cargo.lock` and `.cargo/config.toml`. The folder is
marked `linguist-vendored`, is skipped by the repository tests and by `typos`, and `cargo fmt` and
`clippy` do not touch it.

## Updating a dependency

1. Change the version (`cargo update -p <name>` or edit `Cargo.toml`), with the network on and
   with the vendored configuration removed (`make vendor` does that itself).
2. `make vendor`
3. Read the diff of `vendor/` for the crate that changed, run the tests and the test vectors
   (`make vectors-check`), then commit.

A change to a cryptographic crate (`ed25519-dalek`, `curve25519-dalek`, `sha2`, `sha3`) can change
which signatures are valid and so splits the chain: it needs the same care as a consensus change.

## Why not a hand copy of everything

The dependency tree is more than a hundred crates. A hand copy of each one would have to follow
the versions in `Cargo.lock` by eye; `cargo vendor` does it from the lock and cannot pick another
version. The two storage engines are the exception because the node's own code is written against
their source.

## Checking

- `cargo build --release --offline` succeeds with the network off.
- `cargo deny check` still works: the sources are the same crates, only their place changed.
- The licenses of the copied crates are in their folders in `vendor/`; the release archive
  carries `NOTICE` and `LICENSE`.

## Lints on vendored crates

A path dependency is compiled and linted like the project's own code, even when it is in `exclude`. So `cargo clippy --all-targets -- -D warnings` would stop on upstream style of the copied crates. The `lib.rs` of `ed25519-dalek`, `curve25519-dalek`, `curve25519-derive`, `fjall` and `redb` each have one line `#![allow(warnings, missing_docs, clippy::all, clippy::cargo, clippy::pedantic, clippy::nursery)]` marked `XEPAY: lint-only`. It changes no code and no behaviour; the warnings of xepay's own crates are still errors. A newer upstream copy needs the same line again.
