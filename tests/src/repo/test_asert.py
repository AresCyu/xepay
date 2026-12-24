# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""ASERT difficulty rule: implemented, inactive (docs/ASERT_DIFFICULTY.md)."""
import re
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
REF = ROOT / "scripts" / "src" / "asert_ref.py"


def read(rel):
    return (ROOT / rel).read_text(encoding="utf-8")


def code_part(text):
    """The file without its `#[cfg(test)]` module."""
    return text.split("#[cfg(test)]")[0]


class AsertTests(unittest.TestCase):
    def test_the_reference_model_checks_itself(self):
        out = subprocess.run([sys.executable, "-I", str(REF), "--check"], capture_output=True, text=True)
        self.assertEqual(out.returncode, 0, out.stdout + out.stderr)

    def test_the_rust_vectors_are_the_ones_of_the_reference_model(self):
        out = subprocess.run([sys.executable, "-I", str(REF), "--print-rust"], capture_output=True, text=True)
        self.assertEqual(out.returncode, 0, out.stderr)
        lines = [l for l in out.stdout.splitlines() if l.strip()]
        self.assertGreaterEqual(len(lines), 10)
        text = read("tests/src/integration/asert_test.rs")

        def squeeze(t):
            # `cargo fmt` may break a long tuple over several lines and add a trailing comma;
            # the numbers and their order are what is compared.
            return re.sub(r",\)", ")", re.sub(r"\s+", "", t))

        flat = squeeze(text)
        for line in lines:
            self.assertIn(squeeze(line), flat, "vector missing from asert_test.rs: " + line)

    def test_the_rule_is_registered_and_not_active(self):
        self.assertIn("mod asert_test;", read("tests/src/integration/mod.rs"))
        self.assertIn("pub mod asert;", read("consensus/src/mod.rs"))
        code = read("consensus/src/asert.rs")
        self.assertIn("pub const MAIN_ASERT: Option<AsertParams> = None;", code)
        self.assertIn("pub const TEST_ASERT: Option<AsertParams> = None;", code)

    def test_the_rule_uses_integers_and_no_panics(self):
        code = code_part(read("consensus/src/asert.rs"))
        for banned in ("f32", "f64", ".unwrap()", ".expect("):
            lines = [l for l in code.splitlines() if banned in l and not l.strip().startswith("//")]
            self.assertEqual(lines, [], banned)

    def test_the_hooks_are_in_every_path_that_computes_nbits(self):
        blockchain = read("chain/src/blockchain.rs")
        self.assertIn("asert::active_after(tip)", blockchain)
        self.assertIn("nbits_after_view_anchored", blockchain)
        self.assertIn("asert::header_nbits_ok(", read("chain/src/validation.rs"))
        self.assertIn("asert::active_after(height)", read("consensus/src/rules.rs"))
        self.assertIn("asert::validate_params()", read("consensus/src/rules.rs"))
        # The four callers that read a real chain or branch pass the nbits view.
        self.assertIn("nbits_after_view_anchored", read("p2p/src/relay/sync.rs"))
        self.assertIn("nbits_after_view_anchored", read("chain/src/validation.rs"))

    def test_the_documents_say_it_is_not_active(self):
        doc = read("docs/ASERT_DIFFICULTY.md").lower()
        self.assertIn("not active", doc)
        self.assertIn("activation height", doc)
        self.assertIn("asert", read("docs/CONSENSUS.md").lower())
        self.assertIn("asert", read("docs/GENESIS_AND_RULES.md").lower())


if __name__ == "__main__":
    unittest.main()
