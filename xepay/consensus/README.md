# `consensus/`

The consensus constants: genesis, proof of work, supply and fees, validation limits.

Only constants and small pure functions. Everything here is frozen once a network runs: a change is a flag-day change with an activation height, never an edit of a value that old blocks depend on.

Guarded by `tests/src/integration/genesis_immutability_test.rs` and `tests/src/repo/test_release_freeze.py`.

## Files

| File | What it holds |
|---|---|
| `sigscheme.rs` | Signature schemes and the switch for a future Falcon-512 migration: preparation only, NOT active (`docs/FALCON_HARDFORK.md`). |
| `asert.rs` | ASERT per-block difficulty rule: implemented, tests prepared, NOT active (`docs/ASERT_DIFFICULTY.md`). |
| `genesis.rs` | Genesis consensus parameters for XEPAY. |
| `mod.rs` | Consensus module for XEPAY. |
| `pow.rs` | Proof-of-work consensus parameters for XEPAY. |
| `rules.rs` | Consensus validation rule constants for XEPAY. |
| `spec.rs` | Economic consensus parameters for XEPAY. |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
