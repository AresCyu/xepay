# `keys/`

The node's view of keys and addresses (the crypto itself is the crate `crypto/`).

`keys/` is the only folder without a `src/` directory.

Known-answer files for addresses and keys: `test-vectors/`.

## Files

| File | What it holds |
|---|---|
| `address.rs` | Addresses of the network this node runs on (see `consensus::spec`). |
| `ed25519.rs` | `xepay::ed25519` |
| `mod.rs` | The node's view of keys and addresses. |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
