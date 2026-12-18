# `man/`

Manual pages, in `src/`.

| File | What it holds |
|---|---|
| `xepay.1` | The command-line client `xepay`: commands and options |
| `xepayd.1` | The node daemon `xepayd` |
| `xepay-miner.1` | The standalone miner |
| `xepay-genesis.1` | The genesis tool |
| `xepay.conf.5` | The configuration file: every key that `node/src/config.rs` reads |

A new command, option or configuration key must be added here (and to `contrib/completions/`). `tests/src/repo/test_man.py` compares the pages with the source. Read a page without installing it: `make man-check PAGE=man/src/xepay.1`.
