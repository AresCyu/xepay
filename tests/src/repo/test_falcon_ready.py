# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Falcon-512 migration readiness: the switch exists and is OFF (consensus/src/sigscheme.rs)."""
import re
import unittest

from tests.src.repo.common import read

SRC = read("consensus/src/sigscheme.rs")


class FalconReadyTests(unittest.TestCase):
    def test_every_activation_height_is_none(self):
        found = re.findall(r"pub const FALCON_ACTIVATION_(\w+): Option<u64> = (\w+);", SRC)
        self.assertEqual(sorted(n for n, _ in found), ["MAIN", "REGTEST", "TEST"])
        for name, value in found:
            self.assertEqual(value, "None", "Falcon must not be active: " + name)

    def test_no_verifier_is_claimed(self):
        self.assertRegex(SRC, r"pub const FALCON_VERIFIER_BUILT_IN: bool = false;")
        for rel in ("Cargo.toml", "core/Cargo.toml"):
            self.assertNotRegex(read(rel).lower(), r"(?m)^\s*(pqcrypto|falcon|fn-dsa)", rel)

    def test_sizes_agree_with_the_core_crate_and_the_crypto_crate(self):
        core = read("core/src/scheme.rs")
        for name, rs in (("FALCON_512_PUBLIC_KEY_LEN", "FALCON_512_PUBLIC_KEY_SIZE"),
                         ("FALCON_512_SIGNATURE_LEN", "FALCON_512_SIGNATURE_SIZE")):
            a = re.search(name + r": usize = (\d+);", core).group(1)
            b = re.search(rs + r": usize = (\d+);", SRC).group(1)
            self.assertEqual(a, b, name)
        crypto = read("crypto/src/ed25519/mod.rs")
        self.assertIn("ALGO_FALCON_512: u8 = 0x02", crypto)
        self.assertIn("ALGO_ID_FALCON_512: u8 = 0x02", SRC)
        self.assertIn("ALGO_ID_ED25519: u8 = 0x01", SRC)

    def test_the_interlock_is_checked_by_the_schedule(self):
        self.assertIn("pub mod sigscheme;", read("consensus/src/mod.rs"))
        self.assertIn("sigscheme::validate_params()", read("consensus/src/rules.rs"))
        self.assertIn("no Falcon-512 verifier is built in", SRC)

    def test_validation_does_not_call_it_yet(self):
        for rel in ("chain/src/validation.rs", "chain/src/blockchain.rs", "chain/src/types/transaction.rs",
                    "p2p/src/relay/sync.rs"):
            with self.subTest(rel=rel):
                self.assertNotIn("sigscheme", read(rel))

    def test_the_guide_has_the_node_side_and_says_it_is_not_active(self):
        doc = read("docs/FALCON_HARDFORK.md")
        self.assertIn("## Node side", doc)
        self.assertIn("Falcon-512 is not active", doc)
        self.assertIn("consensus/src/sigscheme.rs", doc)
        self.assertIn("consensus/README.md", "consensus/README.md")
        self.assertIn("sigscheme.rs", read("consensus/README.md"))

    def test_no_unwrap_in_the_module(self):
        text = SRC[: SRC.index("#[cfg(test)]")]
        self.assertNotIn(".unwrap()", text)
        self.assertNotIn(".expect(", text)


if __name__ == "__main__":
    unittest.main()
