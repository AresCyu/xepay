# `cmd/`

The executables: `xepayd` (node), `xepay` (command line), `xepay-miner`, `xepay-genesis`.

They are declared in the `[[bin]]` entries of the root `Cargo.toml`. A new `xepay` command or option must also be added to `man/src/` and `contrib/completions/` (`tests/src/repo/test_man.py` compares them with the source).

## Files

| File | What it holds |
|---|---|
| `xepay-genesis.rs` | Prints the genesis block constants. |
| `xepay-miner.rs` | XEPAY standalone miner; with `XEPC_STRATUM_LISTEN` a Stratum server, with `XEPC_STRATUM_CONNECT` a Stratum miner (`stratum/`). |
| `xepay.rs` | Command-line interface for XEPAY. |
| `xepayd.rs` | XEPAY node daemon. |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
