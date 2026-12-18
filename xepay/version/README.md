# `version/`

The version of the software, written in one place.

`version.rs` is a single file, so this folder has no `src/`. Change the version everywhere with `python3 scripts/src/bump-version.py X.Y.Z`, and only when the maintainer asks.

## Files

| File | What it holds |
|---|---|
| `version.rs` | The version of the XEPAY software |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
