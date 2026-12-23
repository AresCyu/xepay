# `chain/`

The chain: blocks, transactions, validation, the mempool and the proof-of-work primitives.

`blockchain.rs` is the entry point (`Blockchain`: connecting blocks, reorganizations, the mempool). `validation.rs` holds the rules that decide whether a block or a transaction is valid; they follow `consensus/`.

Consensus constants are never written here: they live in `consensus/`. Do not change genesis, historical hashes or consensus rules without the maintainer's approval (`docs/GENESIS_AND_RULES.md`, and `tests/src/integration/genesis_immutability_test.rs`).

## Files

| File | What it holds |
|---|---|
| `addresses.rs` | The list of addresses a chain has seen, rebuilt with a set (it was quadratic). |
| `blockchain.rs` | The chain and its mempool (`Blockchain`). |
| `hashrate.rs` | Estimated hash rate of the whole network, from the work in the last blocks and the time they took. |
| `mod.rs` | The chain itself |
| `pow.rs` | Proof-of-work primitives. |
| `txpool.rs` | The transaction pool beyond the mempool |
| `validation.rs` | Consensus validation rules for XEPAY. |
| `types/block.rs` | Block structure and related operations. |
| `types/mod.rs` | The two chain data types |
| `types/transaction.rs` | Account-based transaction model with per-address nonces. |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
