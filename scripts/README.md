# `scripts/`

Maintenance programs, in `src/`. None of them compiles the node.

| File | What it does |
|---|---|
| `bump-version.py` | Changes the version in every place at once (`--check` only compares them) |
| `release.sh` | Makes the release archive of one platform from a built binary |
| `symbolize-crash.py` | Turns the fault report of `node/src/segv_trace.rs` into function names |
| `xepay-stress-stop.sh` | Starts, mines and stops the node over and over and halts at the first unclean run (`docs/CRASH_RECOVERY.md`) |
| `xepayd-keepalive.sh` | Starts the node, and starts it again when it stops with an error; a clean stop ends the script |
| `difficulty_sim.py` | A model of the difficulty retarget after a loss of hashrate (it does not read the chain) |
| `build-progress.sh` | Prints the percentage, the time spent and the time left of the RocksDB build while `make build` runs |
| `check-rocksdb-build.sh` | Builds RocksDB with the CMake options of `build.rs` and runs `rocksdb-smoke.c` against it |
| `rocksdb-smoke.c` | A small C program against the RocksDB C API (called by the script above) |

The scripts find the repository root from their own place (`scripts/src/`). Tests of the Python and shell scripts: `tests/src/repo/`.
