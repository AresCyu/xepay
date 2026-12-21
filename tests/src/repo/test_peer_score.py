# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Peer scoring and DNS seed hardening: the numbers in docs/P2P_NETWORK.md match the code."""
import re
import unittest

from tests.src.repo.common import read

SCORE = read("p2p/src/session/peer_score.rs")
NET = read("p2p/src/network.rs")
DOC = read("docs/P2P_NETWORK.md")


def const(text, name):
    return int(re.search(r"pub const %s: \w+ = ([\d_]+);" % name, text).group(1).replace("_", ""))


class PeerScoreTests(unittest.TestCase):
    def test_the_documented_numbers_match_the_code(self):
        self.assertEqual(const(SCORE, "DISCOURAGE_AT"), 100)
        self.assertEqual(const(SCORE, "SERIOUS_POINTS"), 50)
        self.assertEqual(const(SCORE, "DECAY_SECS_PER_POINT"), 30)
        self.assertEqual(const(SCORE, "MAX_TRACKED"), 10000)
        self.assertEqual(const(read("p2p/src/session/peer.rs"), "MAX_MISBEHAVIOR"), 100)
        self.assertIn("one point fades every 30 seconds", DOC)
        self.assertIn("(10,000 addresses)", DOC)

    def test_every_punish_call_uses_a_documented_amount(self):
        amounts = set(int(n) for n in re.findall(r"self\.punish\(\s*id,\s*(\d+),", NET))
        self.assertEqual(amounts, {10, 20, 50})
        for n in amounts:
            self.assertRegex(DOC, r"\b%d (?:points or more|for)\b" % n)

    def test_punish_uses_the_score_and_every_call_returns_after_it(self):
        body = NET[NET.index("async fn punish("):]
        body = body[: body.index("async fn disconnect(")]
        self.assertNotIn(", _score:", body)
        self.assertIn("peer_scores.add(", body)
        for v in ("Verdict::Tolerate", "Verdict::Disconnect", "Verdict::Discourage"):
            self.assertIn(v, body)
        # a tolerated offence keeps the connection, so the code after punish must not go on
        for m in re.finditer(r"self\.punish\([^;]*\)\s*\.await;\s*(\w+)", NET, re.S):
            self.assertEqual(m.group(1), "return", m.group(0)[:80])

    def test_the_module_is_wired(self):
        self.assertIn("pub mod peer_score;", read("p2p/src/session/mod.rs"))
        self.assertIn("peer_score", read("p2p/src/mod.rs"))
        self.assertIn("peer_score.rs", read("p2p/README.md"))
        self.assertIn("mod peer_scoring_test;", read("tests/src/integration/mod.rs"))

    def test_no_unwrap_on_peer_data(self):
        text = SCORE[: SCORE.index("#[cfg(test)]")]
        self.assertNotIn(".unwrap()", text)
        self.assertNotIn(".expect(", text)


class DnsSeedTests(unittest.TestCase):
    SEED = read("p2p/src/discovery/dns_seed.rs")

    def test_numbers_match_the_doc(self):
        self.assertIn("a seed has 5 seconds", DOC.lower())
        self.assertIn("Duration::from_secs(5)", self.SEED)
        self.assertEqual(const(self.SEED, "MAX_ADDRS_PER_SEED"), 32)
        self.assertIn("at most 32 addresses", DOC)
        self.assertRegex(NET, r"SEED_REQUERY_INTERVAL: Duration = Duration::from_secs\(120\)")
        self.assertIn("every 2 minutes", DOC)

    def test_seeds_go_through_the_filter_and_operator_addresses_do_not(self):
        self.assertIn("filter_seed_answers(&answers", self.SEED)
        # addnode uses resolve_one, which stays unfiltered
        self.assertIn("dns_seed::resolve_one(node)", NET)
        self.assertNotIn("filter_seed_answers", NET)

    def test_requery_skips_bootstrap_and_connected_nodes(self):
        body = NET[NET.index("async fn requery_seeds_if_isolated"):]
        body = body[: body.index("async fn try_connect")]
        self.assertIn("self.config.bootstrap.is_empty()", body)
        self.assertIn("connected_peers().is_empty()", body)
        self.assertIn("next_seed_query_at", body)


if __name__ == "__main__":
    unittest.main()
