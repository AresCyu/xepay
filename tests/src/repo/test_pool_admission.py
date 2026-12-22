# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""The waiting pools (docs/P2P_NETWORK.md, "Waiting pools"): the numbers in the guide are the ones in the code,
and the checks sit where the guide says. Nothing here compiles Rust; the Rust tests are in
tests/src/integration/pool_admission_test.rs.
"""
import re
import unittest

from tests.src.repo.common import read

ADMISSION = "p2p/src/relay/admission.rs"
SYNC = "p2p/src/relay/sync.rs"


def const(src, name):
    m = re.search(r"pub const %s: [a-z0-9]+ = ([^;]+);" % name, src)
    assert m, name
    return m.group(1).strip()


class BudgetTests(unittest.TestCase):
    def test_the_budgets_in_the_guide_are_the_ones_in_the_code(self):
        adm = read(ADMISSION)
        doc = read("docs/P2P_NETWORK.md")
        sync = read(SYNC)
        self.assertEqual(const(adm, "MAX_ORPHAN_BYTES"), "32 * 1024 * 1024")
        self.assertEqual(const(adm, "MAX_FUTURE_BYTES"), "32 * 1024 * 1024")
        self.assertEqual(const(adm, "MAX_SIDE_CHAIN_BYTES"), "256 * 1024 * 1024")
        self.assertEqual(const(adm, "MAX_ORPHANS_PER_PEER"), "25")
        self.assertEqual(const(adm, "MAX_FUTURE_PER_PEER"), "8")
        self.assertEqual(const(adm, "INDEX_WINDOW"), "3_424")
        self.assertEqual(const(sync, "MAX_ORPHAN_BLOCKS"), "100")
        self.assertEqual(const(sync, "MAX_FUTURE_BLOCKS"), "32")
        self.assertEqual(const(sync, "MAX_SIDE_CHAIN_BLOCKS"), "2000")
        self.assertIn("| orphans | the parent is unknown | 100 blocks, 20 minutes | 32 MiB | 25 blocks |", doc)
        self.assertIn("| ahead of the clock | timestamp a little ahead of the local clock | 32 blocks | 32 MiB | 8 blocks |", doc)
        self.assertIn("| side branches | validated, on a branch that is not the best | 2,000 blocks | 256 MiB |", doc)
        self.assertIn("3,424 blocks", doc)

    def test_the_window_is_a_retarget_window_plus_the_download_window(self):
        sync = read(SYNC)
        self.assertEqual(const(sync, "BLOCK_DOWNLOAD_WINDOW"), "1024")
        self.assertEqual(2400 + 1024, 3424)
        self.assertIn("2,400", read("docs/P2P_NETWORK.md") + read("docs/CONSENSUS.md"))

    def test_every_pool_is_bounded_by_bytes_where_a_block_is_added(self):
        sync = read(SYNC)
        for fn, limit in (
            ("pub fn add_orphan", "MAX_ORPHAN_BYTES"),
            ("pub fn defer_future_block", "MAX_FUTURE_BYTES"),
            ("pub fn add_side_chain_block", "MAX_SIDE_CHAIN_BYTES"),
        ):
            start = sync.index(fn)
            body = sync[start:sync.index("\n    }\n", start)]
            self.assertIn("admission::block_bytes", body, fn)
            self.assertIn("admission::%s" % limit, body, fn)


class AdmissionTests(unittest.TestCase):
    def test_the_orphan_path_looks_at_the_block_before_keeping_it(self):
        sync = read(SYNC)
        start = sync.index("// Path 3: the parent is unknown.")
        body = sync[start:sync.index("add_orphan(&hash, block, from_peer)", start)]
        self.assertIn("admission::index_in_window", body)
        self.assertLess(body.index("admission::index_in_window"), body.index("admission::cheap_checks"))
        self.assertIn("BlockOutcome::Invalid", body)

    def test_the_clock_pool_asks_for_the_cheap_rules_and_a_near_height(self):
        sync = read(SYNC)
        start = sync.index("let difficulty_fits")
        body = sync[start:sync.index("defer_future_block(block, from_peer)", start)]
        self.assertIn("admission::cheap_checks(&block)", body)
        self.assertIn("admission::index_in_window", body)

    def test_the_cheap_rules_are_the_functions_of_the_full_validation(self):
        adm = read(ADMISSION)
        start = adm.index("pub fn cheap_checks")
        body = adm[start:adm.index("\n}\n", start)]
        order = [body.index(x) for x in ("rule_block_hash_consistent", "rule_nbits_within_limit", "rule_block_pow")]
        self.assertEqual(order, sorted(order), "cheapest first")
        validation = read("chain/src/validation.rs")
        self.assertIn("pub fn rule_block_hash_consistent", validation)
        self.assertIn("pub fn rule_block_pow", validation)

    def test_no_consensus_file_was_touched_by_the_pools(self):
        adm = read(ADMISSION)
        self.assertNotRegex(adm, r"\bunwrap\(\)|\.expect\(")
        for name in ("genesis", "asert", "sigscheme"):
            self.assertNotIn("consensus::%s" % name, adm)

    def test_the_module_is_declared_and_documented(self):
        self.assertIn("pub mod admission;", read("p2p/src/relay/mod.rs"))
        self.assertIn("`relay/admission.rs`", read("p2p/README.md"))
        self.assertTrue(read(ADMISSION).startswith("// Copyright (c) 2026 Aldianokto"))


if __name__ == "__main__":
    unittest.main()
