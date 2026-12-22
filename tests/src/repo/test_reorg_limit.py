# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Reorganization depth limit: prepared and OFF; the comparison doc stays in step with the code."""
import re
import unittest

from tests.src.repo.common import read

BC = read("chain/src/blockchain.rs")
DOC = read("docs/REORG_DEPTH_LIMIT.md")
CMP = read("docs/CONSENSUS_COMPARISON.md")


class ReorgLimitTests(unittest.TestCase):
    def test_no_network_has_a_limit(self):
        found = re.findall(r"pub const MAX_REORG_DEPTH_(\w+): Option<u64> = (\w+);", BC)
        self.assertEqual(sorted(n for n, _ in found), ["MAIN", "REGTEST", "TEST"])
        for name, value in found:
            self.assertEqual(value, "None", "the limit must not be on: " + name)

    def test_the_minimum_matches_the_doc_and_the_schedule_checks_it(self):
        m = re.search(r"MIN_REORG_DEPTH_LIMIT: u64 = ([\d_]+);", BC)
        self.assertEqual(int(m.group(1).replace("_", "")), 1000)
        self.assertIn("1,000 blocks", DOC)
        self.assertIn("checkpoint::validate_reorg_limits()", read("consensus/src/rules.rs"))

    def test_both_reorg_sites_use_reorg_allowed(self):
        sync = read("p2p/src/relay/sync.rs")
        self.assertEqual(len(re.findall(r"checkpoint::reorg_allowed\(", sync)), 2)
        body = BC[BC.index("pub fn reorg_allowed("):]
        body = body[: body.index("}\n")]
        self.assertIn("reorg_depth_ok_in(max_reorg_depth()", body)

    def test_the_docs_say_it_is_not_active_and_name_no_other_chain(self):
        self.assertIn("NOT active", DOC)
        self.assertIn("**not active**", CMP)
        for text in (DOC, CMP):
            # the names are assembled so that this file does not contain them itself
            names = ["bit" + "coin", "ether" + "eum", "b" + "tc", "e" + "tc", "e" + "th"]
            self.assertNotRegex(text, r"(?i)\b(" + "|".join(names) + r")\b")

    def test_the_comparison_lists_the_two_gaps(self):
        self.assertIn("Mainnet checkpoints", CMP)
        self.assertIn("Reorganization depth", CMP)
        self.assertIn("MAIN_CHECKPOINTS: &[Checkpoint] = &[];", BC)  # still empty: the doc is right


if __name__ == "__main__":
    unittest.main()
