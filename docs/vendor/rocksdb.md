# Vendored RocksDB

`db/src/rocksdb/` is a copy of RocksDB, <https://github.com/facebook/rocksdb>, tag **v11.13.2**
(`db/src/rocksdb/include/rocksdb/version.h`). RocksDB is dual licensed (Apache License 2.0 or GPLv2);
this project uses it under the **Apache License 2.0** (`db/src/rocksdb/LICENSE.Apache`, `NOTICE`).
Some files derive from LevelDB and keep its BSD notice (`db/src/rocksdb/LICENSE.leveldb`). The copy is
built by every build of the node (`build.rs`, `docs/NATIVE_ROCKSDB.md`).

## What is known about the copy

- It is the **stable tag `v11.13.2`** of the upstream repository (not the `main` branch). The version
  header agrees: `ROCKSDB_MAJOR 11`, `ROCKSDB_MINOR 13`, `ROCKSDB_PATCH 2`. The upstream commit of the
  tag is not recorded here; add it (`git rev-parse v11.13.2^{commit}` in a clone) when it is at hand.
- The folders and files below were left out to keep the repository small and the build quiet. The
  library sources (`db/`, `table/`, `util/`, `env/`, `file/`, `memtable/`, `cache/`, `options/`,
  `monitoring/`, `logging/`, `memory/`, `port/`, `trace_replay/`, `utilities/`, `include/`,
  `third-party/`, `cmake/`, `tools/`, `test_util/`, `db_stress_tool/`, `build_tools/`) are untouched:
  `java/`, `docs/`, `wiki/`, `examples/`, `microbench/`, `fuzz/`, `coverage/`, `githooks/`,
  `buckifier/`, `claude_md/`, `.github/`, `BUCK`, `Vagrantfile`, `folly.mk`,
  `ccache_msvc_compiler.bat`, `issue_template.md`, `AGENTS.md`, `CLAUDE.md` and the dot files
  (`.gitignore`, `.clang-format`, `.clang-tidy`, `.lgtm.yml`, `.gitkeep`). The two agent files were
  left out because they are instructions for another project's tools, not part of the library.
- `CMakeLists.txt` of the copy configures and builds with these folders absent.

## Integrity

`docs/vendor/rocksdb.sha256` holds the SHA-256 of every file of `db/src/rocksdb/` (paths relative to
that folder). `tests/src/repo/test_kv.py` recomputes them, so a file of the copy cannot change, appear
or disappear without this list changing in the same commit, where a reviewer sees it.

Check by hand: `cd db/src/rocksdb && sha256sum -c ../../../docs/vendor/rocksdb.sha256`.

## To check the copy against upstream

With a network connection:

```
git clone --branch v11.13.2 --depth 1 https://github.com/facebook/rocksdb /tmp/upstream
cd /tmp/upstream && git rev-parse HEAD     # the commit of the tag
diff -r --exclude=.git /tmp/upstream /path/to/xepay/db/src/rocksdb | grep -v '^Only in /tmp/upstream'
```

Every line that remains is a change to the copy (there should be none). Follow tags, never the
`main` branch, when the next copy is taken, and change this file, `NOTICE`, `db/README.md`,
`docs/vendor/rocksdb.sha256` and the version check in `tests/src/repo/test_kv.py` together.
