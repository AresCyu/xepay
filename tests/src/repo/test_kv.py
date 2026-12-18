# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""The key-value store layer (storage/src/kv): one door to the engine, and the RocksDB engine's C API."""
import hashlib
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


class KvLayerTests(unittest.TestCase):
    def test_no_database_crate_is_imported_and_the_pure_rust_engine_is_gone(self):
        self.assertFalse((ROOT / "storage/src/kv/rusty.rs").exists())
        cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        for crate in ("rusty-leveldb", "leveldb", "librocksdb-sys", "rocksdb ="):
            self.assertNotIn(crate, cargo, crate)
        lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
        self.assertNotIn("rusty-leveldb", lock)
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/target/", "benches/target/", "db/src/rocksdb/")):
                continue
            self.assertNotIn("rusty_leveldb", path.read_text(encoding="utf-8"), rel)

    def test_the_state_database_and_the_block_index_use_the_store(self):
        for rel in ("storage/src/accounts/state.rs", "storage/src/blocks/block_index.rs"):
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertIn("crate::storage::kv::", text, rel)

    def test_rocksdb_is_the_only_engine_and_there_is_no_feature_for_it(self):
        cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertNotRegex(cargo, r"(?m)^rocksdb = ")
        self.assertRegex(cargo, r'(?m)^build = "build.rs"$')
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/target/", "benches/target/", "db/src/rocksdb/")):
                continue
            self.assertNotIn('feature = "rocksdb"', path.read_text(encoding="utf-8"), rel)
        kv = (ROOT / "storage/src/kv/mod.rs").read_text(encoding="utf-8")
        self.assertIn('pub const ENGINE: &str = "rocksdb";', kv)

    def test_nothing_of_the_old_leveldb_engine_is_left(self):
        self.assertFalse((ROOT / "leveldb").exists())
        self.assertFalse((ROOT / "storage/src/kv/native.rs").exists())
        self.assertFalse((ROOT / "docs/NATIVE_LEVELDB.md").exists())
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/target/", "benches/target/", "db/src/rocksdb/")):
                continue
            self.assertNotIn("native-leveldb", path.read_text(encoding="utf-8"), rel)

    def test_the_rocksdb_engine_declares_only_functions_of_the_c_api(self):
        text = (ROOT / "storage/src/kv/rocksdb.rs").read_text(encoding="utf-8")
        declared = set(re.findall(r"fn (rocksdb_\w+)\(", text))
        header = (ROOT / "db/src/rocksdb/include/rocksdb/c.h").read_text(encoding="utf-8")
        for name in declared:
            self.assertRegex(header, r"\b%s\(" % name, name)
        self.assertGreaterEqual(len(declared), 30)
        self.assertNotIn("#[link", text)  # build.rs links the library
        self.assertIn("Apache License 2.0", text)

    def test_build_rs_always_builds_rocksdb_and_links_statically(self):
        build = (ROOT / "build.rs").read_text(encoding="utf-8")
        self.assertNotIn("CARGO_FEATURE_ROCKSDB", build)
        self.assertIn("build_rocksdb();", build)
        self.assertIn("cargo:rustc-link-lib=static=rocksdb", build)
        self.assertIn("cargo:rustc-link-lib=static=stdc++", build)
        self.assertIn("-print-file-name=libstdc++.a", build)
        self.assertIn("cross-compiling the node", build)
        self.assertIn("cargo:rerun-if-env-changed=CXX", build)

    def test_the_cmake_options_switch_off_everything_the_node_does_not_use(self):
        build = (ROOT / "build.rs").read_text(encoding="utf-8")
        block = build[build.index("const CMAKE_OPTIONS"):build.index("];")]
        options = set(re.findall(r'"(-D[^"]+)"', block))
        for needed in (
            "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
            "-DROCKSDB_BUILD_SHARED=OFF", "-DPORTABLE=1", "-DWITH_TESTS=OFF", "-DWITH_TOOLS=OFF",
            "-DWITH_GFLAGS=OFF", "-DWITH_LIBURING=OFF", "-DWITH_SNAPPY=OFF", "-DWITH_LZ4=OFF",
            "-DWITH_ZLIB=OFF", "-DWITH_ZSTD=OFF", "-DWITH_JEMALLOC=OFF",
        ):
            self.assertIn(needed, options)
        # every option names a setting that the CMake file of the copy knows
        cmake = (ROOT / "db/src/rocksdb/CMakeLists.txt").read_text(encoding="utf-8")
        for option in options:
            name = option[2:].split("=")[0]
            if name.startswith("CMAKE_"):
                continue
            self.assertIn(name, cmake, name)
        script = (ROOT / "scripts/src/check-rocksdb-build.sh").read_text(encoding="utf-8")
        self.assertIn("const CMAKE_OPTIONS", script)  # the script reads the options from build.rs

    def test_the_copy_keeps_its_licenses_and_the_notice_names_it(self):
        self.assertIn("Apache License", (ROOT / "db/src/rocksdb/LICENSE.Apache").read_text(encoding="utf-8"))
        self.assertTrue((ROOT / "db/src/rocksdb/COPYING").is_file())
        self.assertTrue((ROOT / "db/src/rocksdb/LICENSE.leveldb").is_file())
        self.assertTrue((ROOT / "db/src/rocksdb/AUTHORS").is_file())
        notice = (ROOT / "NOTICE").read_text(encoding="utf-8")
        self.assertIn("db/src/rocksdb/", notice)
        self.assertIn("Apache License 2.0", notice)

    def test_the_copy_is_the_recorded_version_and_has_the_c_api(self):
        version = (ROOT / "db/src/rocksdb/include/rocksdb/version.h").read_text(encoding="utf-8")
        parts = [re.search(r"#define ROCKSDB_%s (\d+)" % k, version).group(1) for k in ("MAJOR", "MINOR", "PATCH")]
        self.assertEqual(".".join(parts), "11.13.2")  # the stable tag v11.13.2, not a branch
        note = (ROOT / "docs/vendor/rocksdb.md").read_text(encoding="utf-8")
        self.assertIn("v11.13.2", note)
        self.assertIn("tag", note)
        self.assertIn("sha256sum -c", note)
        self.assertTrue((ROOT / "db/src/rocksdb/db/c.cc").is_file())

    def test_no_agent_instructions_of_another_project_are_in_the_copy(self):
        for name in ("AGENTS.md", "CLAUDE.md"):
            self.assertFalse((ROOT / "db/src/rocksdb" / name).exists(), name)
        self.assertFalse((ROOT / "db/src/rocksdb/claude_md").exists())

    def test_the_vendored_copy_matches_its_recorded_checksums(self):
        listed = {}
        for line in (ROOT / "docs/vendor/rocksdb.sha256").read_text(encoding="utf-8").splitlines():
            digest, name = line.split("  ", 1)
            listed[name] = digest
        found = {}
        base = ROOT / "db/src/rocksdb"
        for path in sorted(base.rglob("*")):
            if path.is_file():
                found[path.relative_to(base).as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
        self.assertEqual(sorted(found), sorted(listed), "a file of db/src/rocksdb/ was added or removed")
        changed = [n for n in found if found[n] != listed[n]]
        self.assertEqual(changed, [], "files of db/src/rocksdb/ differ from docs/vendor/rocksdb.sha256")

    def test_every_source_of_the_cmake_library_exists_in_the_copy(self):
        # The library is built from the list of src.mk; a file that the list names must be there.
        text = (ROOT / "db/src/rocksdb/src.mk").read_text(encoding="utf-8")
        names = set(re.findall(r"([\w/.\-]+\.cc)", text))
        left_out = ("java/", "examples/", "microbench/", "fuzz/")
        # util/build_version.cc is made by CMake from util/build_version.cc.in
        names = {n for n in names if not n.startswith(left_out) and n != "util/build_version.cc"}
        self.assertGreater(len(names), 500)
        missing = sorted(n for n in names if not (ROOT / "db/src/rocksdb" / n).is_file())
        self.assertEqual(missing, [])

    def test_the_rocksdb_engine_checks_every_allocation_and_reads_with_checksums(self):
        text = (ROOT / "storage/src/kv/rocksdb.rs").read_text(encoding="utf-8")
        for needle in (
            "rocksdb_options_set_paranoid_checks(options, 1)",
            "rocksdb_readoptions_set_verify_checksums(read, 1)",
            "rocksdb_options_set_compression(options, 0)",
            "rocksdb_flush_wal(self.db, 1, &mut err)",
            "out of memory while creating a write batch",
            "out of memory while creating an iterator",
            "out of memory while creating the options",
            "rocksdb_iter_get_error",
        ):
            self.assertIn(needle, text)

    def test_the_smoke_program_uses_the_options_of_the_engine(self):
        engine = (ROOT / "storage/src/kv/rocksdb.rs").read_text(encoding="utf-8")
        smoke = (ROOT / "scripts/src/rocksdb-smoke.c").read_text(encoding="utf-8")
        for call in re.findall(r"(rocksdb_options_set_\w+)\(options, ([^)]*)\)", engine):
            name, value = call
            if name == "rocksdb_options_set_compression":
                continue
            self.assertIn(name + "(o, ", smoke, name)

    def test_the_store_refuses_empty_values_marks_the_engine_and_syncs_the_directory(self):
        text = (ROOT / "storage/src/kv/mod.rs").read_text(encoding="utf-8")
        self.assertIn("an empty value is not supported", text)
        self.assertIn("marker_path", text)
        self.assertIn("LEGACY_ENGINE_MARKER", text)
        self.assertIn("pub fn set_aside", text)
        # the marker is not written inside the database directory
        self.assertNotIn("path.join(ENGINE_MARKER)", text)
        self.assertNotIn("dir.join(ENGINE_MARKER)", text)
        self.assertIn("sync_leveldb_dir", text)
        datadir = (ROOT / "node/src/datadir.rs").read_text(encoding="utf-8")
        body = datadir[datadir.index("pub fn sync_leveldb_dir"):]
        self.assertIn("std::fs::File::open(dir)?.sync_all()?", body[:1200])

    def test_the_state_database_is_wiped_only_for_damage_or_another_engine(self):
        text = (ROOT / "storage/src/mod.rs").read_text(encoding="utf-8")
        start = text.index("fn open_state_db")
        body = text[start:start + 3000]
        self.assertIn("is_corruption_error(&e)", body)
        self.assertIn("ENGINE_MISMATCH", body)
        self.assertIn("It was not touched", body)

    def test_a_failed_read_in_an_accessor_without_an_error_halts_writes(self):
        text = (ROOT / "storage/src/accounts/state.rs").read_text(encoding="utf-8")
        for fn in ("begin_block", "commit_block", "update_account", "register_pubkey", "rollback_block("):
            start = text.index("pub fn " + fn)
            self.assertIn("self.check_fault()?", text[start:start + 700], fn)
        for what in ("tip marker", "public key registry", "account"):
            self.assertIn('self.note_fault("%s"' % what, text)

    def test_the_block_index_handle_is_dropped_and_an_old_index_is_moved_aside(self):
        text = (ROOT / "storage/src/blocks/block_store.rs").read_text(encoding="utf-8")
        self.assertIn("fn retire(old: Arc<BlockIndex>) {\n    drop(old);", text)
        self.assertNotIn("forget", text.replace("was forgotten", ""))
        self.assertIn("crate::storage::kv::set_aside(index_path)", text)
        node = (ROOT / "storage/src/mod.rs").read_text(encoding="utf-8")
        self.assertIn("repair::has_block_records(store.directory())", node)

    def test_the_document_names_the_license_the_requirements_and_the_backup_step(self):
        doc = (ROOT / "docs/NATIVE_ROCKSDB.md").read_text(encoding="utf-8")
        self.assertIn("Apache License 2.0", doc)
        self.assertIn("C++20", doc)
        self.assertIn("CMake 3.13", doc)
        self.assertIn("scripts/src/check-rocksdb-build.sh", doc)
        self.assertIn("cp -a ~/.xepay ~/.xepay.bak", doc)
        self.assertIn("not proven", doc)

    def test_the_copy_is_pruned_of_what_the_node_does_not_build(self):
        base = ROOT / "db/src/rocksdb"
        for left_out in ("java", "docs", "examples", "microbench", "fuzz", ".github", "claude_md"):
            self.assertFalse((base / left_out).exists(), left_out)

    def test_the_lock_errors_of_rocksdb_are_recognised(self):
        text = (ROOT / "storage/src/blocks/block_index.rs").read_text(encoding="utf-8")
        self.assertIn("While lock file", text)
        self.assertIn("lock hold by current process", text)


if __name__ == "__main__":
    unittest.main()
