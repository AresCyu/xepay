# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Vendored sources (docs/VENDORING.md, scripts/src/vendor.sh)."""
import os
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


def read(rel):
    return (ROOT / rel).read_text(encoding="utf-8")


class VendorTests(unittest.TestCase):
    def test_the_script_is_executable_and_valid_shell(self):
        script = ROOT / "scripts/src/vendor.sh"
        self.assertTrue(os.access(script, os.X_OK))
        self.assertEqual(subprocess.run(["bash", "-n", str(script)]).returncode, 0)

    def test_the_script_uses_cargo_vendor_with_the_locked_versions_and_marks_its_config(self):
        text = read("scripts/src/vendor.sh")
        self.assertIn("cargo vendor --versioned-dirs vendor", text)
        self.assertNotIn("cargo update", text)
        self.assertIn('replace-with = "vendored-sources"', text)
        self.assertIn('directory = "vendor"', text)
        self.assertIn(">>> vendored sources", text)
        self.assertIn("<<< vendored sources <<<", text)

    def test_the_makefile_and_the_readme_name_it(self):
        make = read("Makefile")
        self.assertIn("vendor:\n\tbash scripts/src/vendor.sh", make)
        self.assertIn("vendor-check:", make)
        self.assertIn("`vendor.sh`", read("scripts/README.md"))

    def test_the_vendored_folder_is_skipped_by_the_tools(self):
        self.assertIn("vendor/**", read(".gitattributes"))
        self.assertIn('"vendor/"', read(".typos.toml"))

    def test_the_document_says_what_is_copied_and_that_nothing_is_updated(self):
        doc = read("docs/VENDORING.md")
        for needle in ("make vendor", "--offline", "Cargo.lock", "db/src/", "ed25519-dalek", "2.2.0",
                       "4.1.3", "Commit `vendor/`"):
            self.assertIn(needle, doc, needle)

    def test_the_cargo_configuration_does_not_point_at_a_missing_folder(self):
        config = read(".cargo/config.toml")
        if ">>> vendored sources" in config:
            self.assertTrue((ROOT / "vendor").is_dir(), "the config replaces crates.io but vendor/ is missing")

    def test_the_dalek_crates_are_the_pinned_versions_copied_into_db(self):
        folders = {"curve25519-dalek-derive": "curve25519-derive"}
        for crate, version in (("ed25519-dalek", "2.2.0"), ("curve25519-dalek", "4.1.3"),
                               ("curve25519-dalek-derive", "0.1.1")):
            folder = folders.get(crate, crate)
            manifest = read("crypto/src/%s/Cargo.toml" % folder)
            self.assertRegex(manifest, r'(?m)^version = "%s"' % version.replace(".", r"\."))
            self.assertNotRegex(manifest, r"(?m)^\[workspace")
            self.assertIn("crypto/src/%s" % folder, read("NOTICE"))
            self.assertIn("`%s/`" % folder, read("crypto/README.md"))
        # The path that curve25519-dalek uses for its macro crate is the folder that is really there.
        dalek = read("crypto/src/curve25519-dalek/Cargo.toml")
        self.assertIn('path = "../curve25519-derive"', dalek)
        self.assertTrue((ROOT / "crypto/src/curve25519-derive/Cargo.toml").is_file())
        # No path dependency points at a folder that is not there (cargo reads the dev-dependencies
        # of a path dependency too).
        for crate in ("ed25519-dalek", "curve25519-dalek", "curve25519-derive"):
            manifest = read("crypto/src/%s/Cargo.toml" % crate)
            for rel in re.findall(r'path\s*=\s*"([^"]+)"', manifest):
                self.assertTrue((ROOT / "crypto/src" / crate / rel / "Cargo.toml").is_file(), crate + " " + rel)
        # They are path dependencies of every crate that used them, at a version the lock had.
        self.assertIn('path = "crypto/src/ed25519-dalek"', read("Cargo.toml"))
        self.assertIn('path = "../crypto/src/ed25519-dalek"', read("core/Cargo.toml"))
        crypto = read("crypto/Cargo.toml")
        self.assertIn('path = "src/ed25519-dalek"', crypto)
        self.assertIn('path = "src/curve25519-dalek"', crypto)
        # The lock has no source for a path package.
        lock = read("Cargo.lock")
        for crate in ("ed25519-dalek", "curve25519-dalek", "curve25519-dalek-derive"):
            block = lock[lock.index('name = "%s"\n' % crate):]
            block = block[:block.index("\n\n")]
            self.assertNotIn("source =", block, crate)

    def test_the_main_branch_of_dalek_is_not_what_runs(self):
        text = read("crypto/src/ed25519-dalek/Cargo.toml") + read("crypto/src/curve25519-dalek/Cargo.toml")
        self.assertNotIn('version = "3.0.0"', text)
        self.assertNotIn('version = "5.', text.split("[dependencies]")[0])


if __name__ == "__main__":
    unittest.main()
