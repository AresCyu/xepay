# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""The address index (docs/ADDRESS_INDEX.md): wiring, key layout, and the rules of the code.

The Rust tests are in tests/src/integration/addr_index_test.rs; nothing here compiles Rust.
"""
import re
import unittest

from tests.src.repo.common import read


def key(address, height, position, role):
    """The `a` key as storage/src/index/addr_index.rs builds it."""
    return (b"a" + address.encode() + b"\0" + (~height & 0xFFFFFFFFFFFFFFFF).to_bytes(8, "big")
            + position.to_bytes(4, "big") + role.encode())


class KeyLayoutTests(unittest.TestCase):
    def test_keys_sort_newest_block_first(self):
        keys = [key("alice", h, 0, "s") for h in (1, 5, 300, 70000, 2)]
        self.assertEqual([~int.from_bytes(k[-13:-5], "big") & 0xFFFFFFFFFFFFFFFF for k in sorted(keys)],
                         [70000, 300, 5, 2, 1])

    def test_one_address_is_never_a_prefix_of_another(self):
        # "alice" and "alicex": the 0x00 after the address keeps their keys apart
        prefix = b"a" + b"alice" + b"\0"
        self.assertFalse(key("alicex", 1, 0, "s").startswith(prefix))
        self.assertTrue(key("alice", 1, 0, "s").startswith(prefix))

    def test_the_cursor_is_the_tail_after_the_prefix(self):
        k = key("alice", 9, 3, "r")
        self.assertEqual(len(k) - len(b"aalice\0"), 13)


class WiringTests(unittest.TestCase):
    def test_the_command_is_wired_everywhere(self):
        self.assertIn('"getaddresstxs" => self.m_getaddresstxs(req)', read("rpc/src/rpc.rs"))
        self.assertIn("fn m_getaddresstxs", read("rpc/src/handlers/addrindex.rs"))
        self.assertIn("mod addrindex;", read("rpc/src/handlers/mod.rs"))
        self.assertIn("pub mod index;", read("storage/src/mod.rs"))
        self.assertIn("pub mod addr_index;", read("storage/src/index/mod.rs"))
        for rel in ("docs/RPC_API.md", "man/src/xepay.1", "clients/python/xepay_rpc.py", "cmd/src/xepay.rs",
                    "contrib/completions/bash/xepay", "contrib/completions/zsh/_xepay",
                    "contrib/completions/fish/xepay.fish"):
            with self.subTest(rel=rel):
                self.assertIn("getaddresstxs", read(rel))
        for rel in ("man/src/xepayd.1", "man/src/xepay.conf.5", "contrib/xepay.conf.example",
                    "contrib/completions/bash/xepayd", "contrib/completions/zsh/_xepayd",
                    "contrib/completions/fish/xepayd.fish", "cmd/src/xepayd.rs", "node/src/config.rs"):
            with self.subTest(rel=rel):
                self.assertIn("addrindex", read(rel))
        tests = read("tests/src/integration/mod.rs")
        self.assertIn("mod addr_index_test;", tests)
        self.assertIn("mod kv_scan_test;", tests)

    def test_the_engines_and_the_facade_have_scan(self):
        for rel in ("storage/src/kv/fjall_engine.rs", "storage/src/kv/redb_engine.rs"):
            with self.subTest(rel=rel):
                self.assertRegex(read(rel), r"pub fn scan\(")
        self.assertRegex(read("storage/src/kv/mod.rs"), r"pub fn scan\(")

    def test_the_index_is_off_by_default_and_not_called_from_consensus_code(self):
        self.assertIn("addrindex: false", read("node/src/config.rs"))
        for rel in ("chain/src/blockchain.rs", "chain/src/validation.rs", "p2p/src/relay/sync.rs"):
            with self.subTest(rel=rel):
                self.assertNotIn("addr_index", read(rel))
        # the node starts it only with the flag
        self.assertRegex(read("cmd/src/xepayd.rs"), r"if config\.addrindex \{\s*start_address_index")

    def test_the_scan_can_hold_the_one_extra_entry_the_rpc_asks_for(self):
        # the RPC asks for limit + 1 to know whether a next page exists; limit may be MAX_PAGE
        self.assertIn("limit.min(MAX_PAGE.saturating_add(1))", read("storage/src/index/addr_index.rs"))
        self.assertIn("limit.saturating_add(1)", read("rpc/src/handlers/addrindex.rs"))

    def test_no_unwrap_or_expect_on_the_data_paths(self):
        for rel in ("storage/src/index/addr_index.rs", "rpc/src/handlers/addrindex.rs"):
            text = read(rel)
            text = text[: text.index("#[cfg(test)]")] if "#[cfg(test)]" in text else text
            with self.subTest(rel=rel):
                self.assertNotIn(".unwrap()", text)
                self.assertNotIn(".expect(", text)

    def test_docs_state_that_it_is_not_consensus(self):
        doc = read("docs/ADDRESS_INDEX.md")
        self.assertIn("not part of consensus", doc)
        self.assertIn("-addrindex", doc)

    def test_txpool_doc_lists_the_pending_quota(self):
        doc = read("docs/TXPOOL.md")
        self.assertIn("MAX_PENDING_TXS_PER_SENDER", doc)
        m = re.search(r"MAX_PENDING_TXS_PER_SENDER: usize = (\d+)", read("chain/src/blockchain.rs"))
        self.assertIsNotNone(m)
        self.assertRegex(doc, r"MAX_PENDING_TXS_PER_SENDER` \| %s \|" % m.group(1))
        self.assertIn("max_pending_per_sender", read("rpc/src/handlers/mempool.rs"))


if __name__ == "__main__":
    unittest.main()
