# Vendored RocksDB

`db/src/rocksdb/` is a copy of RocksDB, <https://github.com/facebook/rocksdb>, version **11.17.0**
(`db/src/rocksdb/include/rocksdb/version.h`). RocksDB is dual licensed (Apache License 2.0 or GPLv2);
this project uses it under the **Apache License 2.0** (`db/src/rocksdb/LICENSE.Apache`, `NOTICE`).
Some files derive from LevelDB and keep its BSD notice (`db/src/rocksdb/LICENSE.leveldb`). The copy is
built only by the `rocksdb` feature (`build.rs`, `docs/NATIVE_ROCKSDB.md`).

## What is known about the copy

- The version comes from the header; the upstream commit of the snapshot is **not recorded** in this
  repository (the copy was made without its `.git` folder).
- The folders and files below were left out to keep the repository small and the build quiet. The
  library sources (`db/`, `table/`, `util/`, `env/`, `file/`, `memtable/`, `cache/`, `options/`,
  `monitoring/`, `logging/`, `memory/`, `port/`, `trace_replay/`, `utilities/`, `include/`,
  `third-party/`, `cmake/`, `tools/`, `test_util/`, `db_stress_tool/`, `build_tools/`) are untouched:
  `java/`, `docs/`, `wiki/`, `examples/`, `microbench/`, `fuzz/`, `coverage/`, `githooks/`,
  `buckifier/`, `claude_md/`, `.github/`, `BUCK`, `Vagrantfile`, `folly.mk`,
  `ccache_msvc_compiler.bat`, `issue_template.md`, `AGENTS.md`, `CLAUDE.md` and the dot files
  (`.gitignore`, `.clang-format`, `.clang-tidy`, `.lgtm.yml`, `.gitkeep`). The two agent files were
  left out because they are instructions for another project's tools, not part of the library.
- `CMakeLists.txt` of the copy configures with these folders absent (checked with CMake 3.28).

## Integrity

`docs/vendor/rocksdb.sha256` holds the SHA-256 of every file of `db/src/rocksdb/` (paths relative to
that folder). `tests/src/repo/test_kv.py` recomputes them, so a file of the copy cannot change, appear
or disappear without this list changing in the same commit, where a reviewer sees it.

Check by hand: `cd db/src/rocksdb && sha256sum -c ../../../docs/vendor/rocksdb.sha256`.

## To pin the copy to upstream (open item)

With a network connection:

```
git clone https://github.com/facebook/rocksdb /tmp/upstream && cd /tmp/upstream
git checkout v11.17.0               # the tag that the version header names
git rev-parse HEAD                  # note the commit here
diff -r --exclude=.git /tmp/upstream /path/to/xepay/db/src/rocksdb | grep -v '^Only in /tmp/upstream'
```

Every line that remains is a change to the copy. Record the commit here, and follow tags (not the
`main` branch) when the next copy is taken.
