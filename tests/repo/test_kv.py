# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""The key-value store layer (storage/kv): one door to the engine, and the native engine's C API."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class KvLayerTests(unittest.TestCase):
    def test_only_the_rusty_engine_file_touches_the_rusty_leveldb_crate(self):
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/target/", "benches/target/")):
                continue
            if rel == "storage/kv/rusty.rs":
                continue
            self.assertNotIn("rusty_leveldb", path.read_text(encoding="utf-8"), rel)

    def test_the_state_database_and_the_block_index_use_the_store(self):
        for rel in ("storage/accounts/state.rs", "storage/blocks/block_index.rs"):
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertIn("crate::storage::kv::", text, rel)

    def test_the_native_feature_exists_and_adds_no_crate(self):
        cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertRegex(cargo, r"(?m)^native-leveldb = \[\]$")
        self.assertNotIn("leveldb-sys", cargo)

    def test_the_native_engine_declares_only_functions_of_the_leveldb_c_api(self):
        text = (ROOT / "storage/kv/native.rs").read_text(encoding="utf-8")
        declared = set(re.findall(r"fn (leveldb_\w+)\(", text))
        known = {
            "leveldb_open", "leveldb_close", "leveldb_get", "leveldb_write",
            "leveldb_create_iterator", "leveldb_iter_destroy", "leveldb_iter_valid",
            "leveldb_iter_seek_to_first", "leveldb_iter_next", "leveldb_iter_key",
            "leveldb_iter_value", "leveldb_iter_get_error", "leveldb_writebatch_create",
            "leveldb_writebatch_destroy", "leveldb_writebatch_put", "leveldb_writebatch_delete",
            "leveldb_options_create", "leveldb_options_destroy", "leveldb_options_set_create_if_missing",
            "leveldb_readoptions_create", "leveldb_readoptions_destroy", "leveldb_writeoptions_create",
            "leveldb_writeoptions_destroy", "leveldb_writeoptions_set_sync", "leveldb_free",
        }
        self.assertEqual(declared - known, set())
        self.assertNotIn("#[link", text)  # build.rs links the library
        self.assertIn("BSD 3-clause", text)

    def test_build_rs_compiles_exactly_the_library_sources_of_the_cmake_file(self):
        build = (ROOT / "build.rs").read_text(encoding="utf-8")
        listed = set(re.findall(r'"([\w/]+\.cc)"', build[build.index("const SOURCES"):build.index("];")]))
        cmake = (ROOT / "leveldb/CMakeLists.txt").read_text(encoding="utf-8")
        block = cmake[cmake.index("add_library(leveldb"):cmake.index("target_include_directories(leveldb")]
        wanted = set(re.findall(r'"([\w/]+\.cc)"', block))
        # CMake lists the Windows environment and the in-memory one as options; the node uses the
        # POSIX environment, which CMake adds in a separate block.
        wanted -= {"util/env_windows.cc", "helpers/memenv/memenv.cc"}
        wanted.add("util/env_posix.cc")
        self.assertEqual(listed, wanted)
        for f in listed:
            self.assertTrue((ROOT / "leveldb" / f).is_file(), f)

    def test_build_rs_builds_only_with_the_feature_and_links_statically(self):
        build = (ROOT / "build.rs").read_text(encoding="utf-8")
        self.assertIn('CARGO_FEATURE_NATIVE_LEVELDB', build)
        self.assertIn("cargo:rustc-link-lib=static=leveldb", build)
        cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        self.assertRegex(cargo, r'(?m)^build = "build.rs"$')

    def test_the_copy_keeps_its_license_and_the_notice_names_it(self):
        self.assertIn("The LevelDB Authors", (ROOT / "leveldb/LICENSE").read_text(encoding="utf-8"))
        self.assertTrue((ROOT / "leveldb/AUTHORS").is_file())
        self.assertIn("leveldb/", (ROOT / "NOTICE").read_text(encoding="utf-8"))

    def test_the_document_names_the_license_and_the_backup_step(self):
        doc = (ROOT / "docs/NATIVE_LEVELDB.md").read_text(encoding="utf-8")
        self.assertIn("BSD 3-clause", doc)
        self.assertIn("scripts/check-leveldb-build.sh", doc)
        self.assertIn("cp -a ~/.xepay ~/.xepay.bak", doc)


if __name__ == "__main__":
    unittest.main()
