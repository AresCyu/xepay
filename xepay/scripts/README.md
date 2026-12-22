# `scripts/`

Maintenance programs, in `src/`. None of them compiles the node.

| File | What it does |
|---|---|
| `bump-version.py` | Changes the version in every place at once (`--check` only compares them) |
| `release.sh` | Makes the release archive of one platform from a built binary |
| `vendor.sh` | Copies the source of every crates.io dependency into `vendor/` and points cargo at it (`docs/VENDORING.md`) |
| `symbolize-crash.py` | Turns the fault report of `node/src/segv_trace.rs` into function names |
| `xepay-stress-stop.sh` | Starts, mines and stops the node over and over and halts at the first unclean run (`docs/CRASH_RECOVERY.md`) |
| `xepayd-keepalive.sh` | Starts the node, and starts it again when it stops with an error; a clean stop ends the script |
| `asert_ref.py` | Pure Python model of the ASERT difficulty rule (inactive, `docs/ASERT_DIFFICULTY.md`): known-answer vectors for the Rust test (`--print-rust`), loss-of-hashrate table (`--simulate`), `--check` |
| `difficulty_sim.py` | A model of the difficulty retarget after a loss of hashrate (it does not read the chain) |

The scripts find the repository root from their own place (`scripts/src/`). Tests of the Python and shell scripts: `tests/src/repo/`.
