# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""The key-value store layer (storage/src/kv): one door to the engine, and the two engines behind it."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


def read(rel):
    return (ROOT / rel).read_text(encoding="utf-8")


class KvLayerTests(unittest.TestCase):
    def test_the_manifest_has_the_two_engines_as_features_and_no_native_build(self):
        cargo = read("Cargo.toml")
        self.assertRegex(cargo, r'(?m)^fjall\s*=\s*\{[^}]*path = "db/src/fjall"[^}]*optional = true')
        self.assertRegex(cargo, r'(?m)^redb\s*=\s*\{[^}]*path = "db/src/redb"[^}]*optional = true')
        self.assertRegex(cargo, r'(?m)^default\s*=\s*\["fjall"\]')
        self.assertRegex(cargo, r'(?m)^fjall\s*=\s*\["dep:fjall"\]')
        self.assertRegex(cargo, r'(?m)^redb\s*=\s*\["dep:redb"\]')
        self.assertIn('rust-version = "1.90"', cargo)
        for gone in ("rusty-leveldb", "librocksdb-sys", "rocksdb =", "build.rs", "cmake"):
            self.assertNotIn(gone, cargo, gone)
        self.assertFalse((ROOT / "build.rs").exists())
        # the two engines are copied in, and are dependencies, not members, of the workspace
        self.assertRegex(cargo, r'(?m)^exclude\s*=\s*\[[^\]]*"db"')
        for engine, version in (("fjall", "3.1.13"), ("redb", "5.0.1")):
            manifest = read("db/src/%s/Cargo.toml" % engine)
            self.assertRegex(manifest, r'(?m)^version = "%s"' % re.escape(version))
            self.assertIn("MIT OR Apache-2.0", manifest)
            # a [workspace] table inside the folder makes cargo refuse the dependency
            self.assertNotRegex(manifest, r"(?m)^\[workspace")
            code = "\n".join(l for l in manifest.splitlines() if not l.lstrip().startswith("#"))
            self.assertNotIn("workspace = true", code)
            for lic in ("LICENSE-MIT", "LICENSE-APACHE"):
                self.assertTrue((ROOT / "db/src" / engine / lic).is_file(), engine + lic)
            self.assertIn("db/src/%s" % engine, read("NOTICE"))
            self.assertIn(version, read("db/README.md"))

    def test_no_other_engine_is_left_in_the_code(self):
        for rel in ("storage/src/kv/rusty.rs", "storage/src/kv/rocksdb.rs"):
            self.assertFalse((ROOT / rel).exists(), rel)
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/target/", "benches/target/", "vendor/", "db/src/", "crypto/src/ed25519-dalek/", "crypto/src/curve25519-dalek/", "crypto/src/curve25519-derive/")):
                continue
            text = path.read_text(encoding="utf-8")
            for gone in ("rusty_leveldb", "rocksdb_open", "librocksdb"):
                self.assertNotIn(gone, text, rel)

    def test_the_state_database_and_the_block_index_use_the_store(self):
        for rel in ("storage/src/accounts/state.rs", "storage/src/blocks/block_index.rs"):
            self.assertIn("crate::storage::kv::", read(rel), rel)

    def test_the_store_selects_the_engine_by_feature(self):
        text = read("storage/src/kv/mod.rs")
        self.assertIn('#[cfg(feature = "fjall")]\nmod fjall_engine;', text)
        self.assertIn('#[cfg(all(feature = "redb", not(feature = "fjall")))]\nmod redb_engine;', text)
        self.assertIn("compile_error!", text)
        self.assertIn('pub const ENGINE: &str = "fjall";', text)
        self.assertIn('pub const ENGINE: &str = "redb";', text)
        for rel in ("storage/src/kv/fjall_engine.rs", "storage/src/kv/redb_engine.rs"):
            engine = read(rel)
            for fn in ("pub fn open(", "pub fn get(", "pub fn write(", "pub fn flush(", "pub fn entries("):
                self.assertIn(fn, engine, "%s %s" % (rel, fn))

    def test_the_engines_report_errors_and_never_unwrap(self):
        for rel in ("storage/src/kv/fjall_engine.rs", "storage/src/kv/redb_engine.rs"):
            text = read(rel)
            self.assertNotIn(".unwrap()", text, rel)
            self.assertNotIn(".expect(", text, rel)

    def test_the_store_refuses_empty_values_marks_the_engine_and_locks_the_directory(self):
        text = read("storage/src/kv/mod.rs")
        self.assertIn("an empty value is not supported", text)
        self.assertIn("marker_path", text)
        self.assertIn("LEGACY_ENGINE_MARKER", text)
        self.assertIn("pub fn set_aside", text)
        self.assertIn("pub fn lock_path", text)
        self.assertIn("try_lock", text)
        # the marker is not written inside the database directory
        self.assertNotIn("path.join(ENGINE_MARKER)", text)
        self.assertNotIn("dir.join(ENGINE_MARKER)", text)
        self.assertNotIn("sync_leveldb_dir", read("node/src/datadir.rs"))

    def test_the_state_database_is_wiped_only_for_damage_or_another_engine(self):
        text = read("storage/src/mod.rs")
        start = text.index("fn open_state_db")
        body = text[start:start + 4500]
        self.assertIn("is_corruption_error(&e)", body)
        self.assertIn("ENGINE_MISMATCH", body)
        self.assertIn("It was not touched", body)

    def test_a_failed_read_in_an_accessor_without_an_error_halts_writes(self):
        text = read("storage/src/accounts/state.rs")
        for fn in ("begin_block", "commit_block", "update_account", "register_pubkey", "rollback_block("):
            start = text.index("pub fn " + fn)
            self.assertIn("self.check_fault()?", text[start:start + 700], fn)
        for what in ("tip marker", "public key registry", "account"):
            self.assertIn('self.note_fault("%s"' % what, text)

    def test_the_block_index_handle_is_dropped_and_an_old_index_is_moved_aside(self):
        text = read("storage/src/blocks/block_store.rs")
        self.assertIn("fn retire(old: Arc<BlockIndex>) {\n    drop(old);", text)
        self.assertNotIn("forget", text.replace("was forgotten", ""))
        self.assertIn("crate::storage::kv::set_aside(index_path)", text)
        node = read("storage/src/mod.rs")
        self.assertIn("repair::has_block_records(store.directory())", node)

    def test_the_lock_and_corruption_messages_of_the_engines_are_recognised(self):
        text = read("storage/src/blocks/block_index.rs")
        for msg in ("temporarily unavailable", "already held", "already open", "Cannot acquire lock"):
            self.assertIn(msg, text, msg)
        corrupt = text[text.index("pub fn is_corruption_error"):]
        corrupt = corrupt[:corrupt.index("\n}\n")]
        for msg in ("orrupt", "Unrecoverable", "RLP decode error"):
            self.assertIn(msg, corrupt, msg)

    def test_the_makefile_selects_the_engine(self):
        make = read("Makefile")
        self.assertIn("ENGINE ?= fjall", make)
        self.assertIn("--no-default-features --features redb", make)

    def test_the_document_names_the_engines_the_requirements_and_the_lock_step(self):
        doc = read("docs/STORAGE_ENGINES.md")
        for needle in ("fjall", "redb", "Rust 1.90", "MIT OR Apache-2.0", "Cargo.lock",
                       "without", "cp -a ~/.xepay ~/.xepay.bak", "--no-default-features --features redb",
                       "ENGINE=redb make build", "Honest status"):
            self.assertIn(needle, doc, needle)
        for rel in ("README.md", "docs/GETTING_STARTED.md", "storage/README.md"):
            self.assertRegex(read(rel), r"fjall")
        self.assertIn("docs/STORAGE_ENGINES.md", read("storage/README.md"))


if __name__ == "__main__":
    unittest.main()
