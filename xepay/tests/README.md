# `tests/`

The tests of the repository, in `src/`.

| Folder | What it holds | How to run it |
|---|---|---|
| `src/integration/` | Rust integration tests of the node crate. `mod.rs` lists them; one file per topic (`<topic>_test.rs`), for example `genesis_immutability_test.rs`, `kv_test.rs`, `difficulty_test.rs` | `cargo test --features skip-pow --release --test integration` |
| `src/repo/` | Python checks of the files around the code: versions, configuration, Docker, packaging, documents, scripts, layout, security regressions. Standard library only, builds nothing | `make repo-check` or `python3 -m unittest discover -s tests/src/repo -t .` |

Unit tests of one module are inside its own file (`#[cfg(test)]`), and are run by `cargo test --features skip-pow --release --lib`. A new behaviour needs a test in one of these places (`AGENTS.md`). A new integration test file must be added to `src/integration/mod.rs`.
