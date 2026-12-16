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
        self.assertIn('#[link(name = "leveldb")]', text)
        self.assertIn("BSD 3-clause", text)

    def test_the_document_names_the_license_and_the_backup_step(self):
        doc = (ROOT / "docs/NATIVE_LEVELDB.md").read_text(encoding="utf-8")
        self.assertIn("BSD 3-clause", doc)
        self.assertIn("cp -a ~/.xepay ~/.xepay.bak", doc)


if __name__ == "__main__":
    unittest.main()
