# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The pinned genesis constants of consensus/src/genesis.rs against contrib/genesis_check.py.

genesis_check.py re-implements the genesis block in Python (it reproduced the constants that were
pinned earlier, byte for byte). These tests recompute the hash of every network from the pinned
nonce, so a changed message, secret, timestamp or parameter that was NOT followed by new constants
fails here, without compiling anything. They do not mine (the nonce is only checked, never searched).
"""

import importlib.util
import re
import unittest

from tests.src.repo.common import ROOT, read

NETWORKS = [("main", ""), ("test", "TESTNET_"), ("regtest", "REGTEST_")]


def load_checker():
    spec = importlib.util.spec_from_file_location("genesis_check", ROOT / "contrib" / "genesis_check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.SPEC = module.SPEC_NEW  # the current layout, as the script does in its main part
    return module


def rust_const(name):
    m = re.search(r'pub const %s: [^=]+=\s*"?([^";\s]+)"?;' % re.escape(name), read("consensus/src/genesis.rs"))
    assert m, name + " not found in genesis.rs"
    return m.group(1)


class GenesisConstants(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.gc = load_checker()

    def test_message_and_secret_are_the_same_in_rust_python_and_docs(self):
        rs = read("consensus/src/genesis.rs")
        message = re.search(r'GENESIS_MESSAGE: &str =\s*"([^"]+)"', rs).group(1)
        secret = re.search(r'GENESIS_SECRET: &str = "([^"]+)"', rs).group(1)
        self.assertEqual(self.gc.MESSAGE, message)
        self.assertEqual(self.gc.SECRET, secret)
        self.assertIn("`%s`" % message, read("docs/SPECIFICATION.md"))
        self.assertIn("`%s`" % message, read("docs/GENESIS_AND_RULES.md"))

    def test_timestamps_and_times_match(self):
        rs = read("consensus/src/genesis.rs")
        for net, prefix in NETWORKS:
            with self.subTest(net=net):
                const = "GENESIS_TIMESTAMP" if net == "main" else prefix + "GENESIS_TIMESTAMP"
                self.assertEqual(self.gc.NETS[net]["ts"], int(rust_const(const)))
                self.assertEqual(self.gc.NETS[net]["ts"], int(rust_const(prefix + "EXPECTED_GENESIS_TIMESTAMP")))
                self.assertIn('"%s"' % self.gc.NETS[net]["mined_at"], rs)

    def test_pinned_hash_is_the_hash_of_the_pinned_nonce(self):
        for net, prefix in NETWORKS:
            with self.subTest(net=net):
                nonce = int(rust_const(prefix + "EXPECTED_GENESIS_NONCE"))
                self.assertGreaterEqual(nonce, 1, "a genesis nonce is never 0")
                got = self.gc.hash_at(net, self.gc.NEW_SIG, self.gc.NEW_SCRIPT, nonce)
                self.assertEqual(got, rust_const(prefix + "EXPECTED_GENESIS_HASH"))

    def test_pinned_hash_meets_the_target(self):
        for net, prefix in NETWORKS:
            with self.subTest(net=net):
                h = bytes.fromhex(rust_const(prefix + "EXPECTED_GENESIS_HASH"))
                self.assertLessEqual(h, self.gc.target(self.gc.NETS[net]["nbits"]))

    def test_pinned_roots_match(self):
        for net, prefix in NETWORKS:
            with self.subTest(net=net):
                roots = self.gc.build(net, self.gc.NEW_SIG, self.gc.NEW_SCRIPT)[3]
                merkle, tx_root, receipt_root, state_root = roots
                self.assertEqual(merkle, rust_const(prefix + "EXPECTED_GENESIS_MERKLE_ROOT"))
                self.assertEqual(tx_root, rust_const("EXPECTED_GENESIS_TRANSACTION_ROOT"))
                self.assertEqual(receipt_root, rust_const("EXPECTED_GENESIS_RECEIPT_ROOT"))
                self.assertEqual(state_root, rust_const("EXPECTED_GENESIS_STATE_ROOT"))

    def test_the_three_networks_have_different_hashes(self):
        hashes = {rust_const(p + "EXPECTED_GENESIS_HASH") for _, p in NETWORKS}
        self.assertEqual(len(hashes), 3)

    def test_documents_show_the_pinned_values(self):
        spec = read("docs/SPECIFICATION.md")
        rules = read("docs/GENESIS_AND_RULES.md")
        for net, prefix in NETWORKS:
            h = rust_const(prefix + "EXPECTED_GENESIS_HASH")
            nonce = rust_const(prefix + "EXPECTED_GENESIS_NONCE")
            for name, text in (("SPECIFICATION.md", spec), ("GENESIS_AND_RULES.md", rules)):
                with self.subTest(net=net, doc=name):
                    # a table row holds the nonce and the hash side by side
                    self.assertRegex(text, r"\| %s \| `%s` \|" % (nonce, h))
        for name in ("EXPECTED_GENESIS_MERKLE_ROOT", "EXPECTED_GENESIS_TRANSACTION_ROOT",
                     "EXPECTED_GENESIS_RECEIPT_ROOT", "EXPECTED_GENESIS_STATE_ROOT"):
            with self.subTest(const=name):
                self.assertIn(rust_const(name), rules)

    def test_a_changed_message_would_be_noticed(self):
        # The pinned hash must NOT survive a one letter change of the message.
        original = self.gc.MESSAGE
        try:
            self.gc.MESSAGE = original.replace("Dec", "Des")
            nonce = int(rust_const("EXPECTED_GENESIS_NONCE"))
            got = self.gc.hash_at("main", self.gc.NEW_SIG, self.gc.NEW_SCRIPT, nonce)
            self.assertNotEqual(got, rust_const("EXPECTED_GENESIS_HASH"))
        finally:
            self.gc.MESSAGE = original


if __name__ == "__main__":
    unittest.main()
