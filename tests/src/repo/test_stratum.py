# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""The Stratum server (docs/STRATUM.md): wiring, documented limits, and the rules of the code.

The Rust tests are in tests/src/integration/stratum_test.rs; nothing here compiles Rust.
"""
import re
import unittest

from tests.src.repo.common import ROOT, read

FILES = ["client", "job", "lines", "protocol", "server", "source", "target", "vardiff"]


def const(src, name):
    m = re.search(r"(?:pub )?const %s: [A-Za-z0-9_:<>]+ = ([^;]+);" % name, src)
    assert m, name
    return m.group(1).strip()


class WiringTests(unittest.TestCase):
    def test_the_module_is_declared_and_has_every_file(self):
        self.assertIn('#[path = "stratum/src/mod.rs"]\npub mod stratum;', read("lib.rs"))
        mod = read("stratum/src/mod.rs")
        for name in FILES:
            self.assertIn("pub mod %s;" % name, mod)
            self.assertTrue((ROOT / "stratum" / "src" / (name + ".rs")).is_file(), name)
            self.assertIn("`%s.rs`" % name, read("stratum/README.md"))
        self.assertEqual(sorted(p.stem for p in (ROOT / "stratum" / "src").glob("*.rs")), sorted(FILES + ["mod"]))

    def test_no_new_executable_and_no_new_dependency(self):
        manifest = read("Cargo.toml")
        self.assertNotIn("xepay-stratum", manifest)
        for path in (ROOT / "stratum" / "src").glob("*.rs"):
            text = path.read_text(encoding="utf-8")
            for crate in re.findall(r"^use ([a-z_0-9]+)::", text, re.M):
                self.assertIn(crate, {"crate", "std", "tokio", "serde_json", "hex", "xepay_crypto"},
                              "%s uses %s" % (path.name, crate))

    def test_the_miner_chooses_the_mode_by_environment_variables(self):
        miner = read("cmd/src/xepay-miner.rs")
        for var in ("XEPC_STRATUM_LISTEN", "XEPC_STRATUM_CONNECT", "XEPC_WORKER"):
            self.assertIn('"%s"' % var, miner)
            self.assertIn(var, read("man/src/xepay-miner.1"))
            self.assertIn(var, read("docs/STRATUM.md"))
        self.assertNotIn("std::env::args", miner)

    def test_the_license_header_is_on_every_file(self):
        for path in (ROOT / "stratum" / "src").glob("*.rs"):
            self.assertTrue(path.read_text(encoding="utf-8").startswith("// Copyright (c) 2026 Aldianokto"), path.name)


class SafetyTests(unittest.TestCase):
    def test_nothing_that_comes_from_a_miner_is_unwrapped(self):
        for name in FILES:
            src = read("stratum/src/%s.rs" % name)
            for number, line in enumerate(src.splitlines(), 1):
                code = line.split("//")[0]
                self.assertNotRegex(code, r"\.unwrap\(\)|\.expect\(", "%s.rs:%d" % (name, number))
                self.assertNotRegex(code, r"panic!|unreachable!|todo!|unimplemented!", "%s.rs:%d" % (name, number))

    def test_no_consensus_file_is_touched_by_the_server(self):
        for name in FILES:
            src = read("stratum/src/%s.rs" % name)
            self.assertNotRegex(src, r"connect_block|handle_reorg|process_block|storage::save", name)

    def test_the_server_only_talks_to_the_node_through_the_rpc(self):
        source = read("stratum/src/source.rs")
        for method in ("getblocktemplate", "submitblock", "getbestblockhash"):
            self.assertIn('"%s"' % method, source)
        self.assertIn("rpc::call_at", source)

    def test_the_address_is_checked_before_the_node_is_asked(self):
        server = read("stratum/src/server.rs")
        auth = server[server.index("async fn authorize"):server.index("async fn submit")]
        self.assertLess(auth.index("verify_bech32_address"), auth.index("job_for"))

    def test_shares_are_hashed_off_the_async_threads(self):
        server = read("stratum/src/server.rs")
        self.assertIn("spawn_blocking(move || hashed.evaluate", server)
        self.assertIn("spawn_blocking(move || node.submit", server)


class DocumentedLimitsTests(unittest.TestCase):
    def test_the_limits_in_the_guide_are_the_ones_in_the_code(self):
        doc = read("docs/STRATUM.md")
        server = read("stratum/src/server.rs")
        proto = read("stratum/src/protocol.rs")
        self.assertEqual(const(proto, "MAX_LINE"), "4096")
        self.assertIn("4096 bytes", doc)
        self.assertIn("| connections | 256 in total, 16 per IP address", doc)
        self.assertIn("max_connections: 256", server)
        self.assertIn("max_per_ip: 16", server)
        self.assertIn("max_addresses: 64", server)
        self.assertIn("job_refresh_secs: 30", server)
        self.assertEqual(const(server, "AUTH_TIMEOUT"), "Duration::from_secs(30)")
        self.assertIn("| time to authorize | 30 seconds |", doc)
        self.assertEqual(const(server, "IDLE_TIMEOUT"), "Duration::from_secs(1800)")
        self.assertIn("| idle time | 30 minutes", doc)
        self.assertEqual(const(server, "MAX_BAD_PER_MINUTE"), "50")
        self.assertIn("50 per minute and connection", doc)
        self.assertEqual(const(server, "MAX_NEW_ADDRESSES_PER_MINUTE"), "30")
        self.assertIn("| lookups of a new address | 30 per minute", doc)
        self.assertEqual(const(server, "WRITE_TIMEOUT"), "Duration::from_secs(10)")
        self.assertEqual(const(server, "NODE_TIMEOUT"), "Duration::from_secs(20)")
        self.assertEqual(const(server, "TIP_TIMEOUT"), "Duration::from_secs(5)")
        self.assertIn("within 20 seconds (5 seconds for the best-block poll)", doc)
        self.assertEqual(const(server, "MAX_JOBS"), "4")
        self.assertEqual(const(server, "TARGET_GRACE"), "Duration::from_secs(15)")
        self.assertIn("15 seconds after a change", doc)

    def test_every_call_to_the_node_has_a_timeout(self):
        # The RPC client has no timeout of its own: without these a hung node would hold the lock
        # of the job table (all connections) or freeze the tip watcher (stale work for everybody).
        server = " ".join(read("stratum/src/server.rs").split())
        self.assertIn("NODE_TIMEOUT, tokio::task::spawn_blocking(move || node.template(&owned))", server)
        self.assertIn("NODE_TIMEOUT, tokio::task::spawn_blocking(move || node.submit(&block))", server)
        self.assertIn("TIP_TIMEOUT, tokio::task::spawn_blocking(move || node.best_hash())", server)
        # no call to the node outside a timeout
        self.assertEqual(server.count("spawn_blocking(move || node."), 3)

    def test_the_share_difficulty_numbers_match_the_guide(self):
        vd = read("stratum/src/vardiff.rs")
        doc = read("docs/STRATUM.md")
        self.assertEqual(const(vd, "TARGET_SECS_PER_SHARE"), "10")
        self.assertEqual(const(vd, "WINDOW_SECS"), "60")
        self.assertEqual(const(vd, "INITIAL_SHIFT"), "10")
        self.assertEqual(const(vd, "MAX_SHIFT"), "48")
        self.assertEqual(const(vd, "MAX_STEP"), "4")
        self.assertIn("starts at 10 bits", doc)
        self.assertIn("Every 60 seconds", doc)
        self.assertIn("one share every 10 seconds", doc)
        self.assertIn("(0 to 48)", doc)

    def test_every_error_code_is_documented(self):
        proto = read("stratum/src/protocol.rs")
        doc = read("docs/STRATUM.md")
        for name, value in re.findall(r"pub const (ERR_[A-Z_]+): i64 = (\d+);", proto):
            self.assertRegex(doc, r"\| %s \|" % value, name)

    def test_every_method_in_the_guide_is_in_the_server(self):
        server = read("stratum/src/server.rs")
        for method in ("mining.subscribe", "mining.authorize", "mining.submit", "mining.notify", "mining.set_target"):
            self.assertIn('"%s"' % method, server)
            self.assertIn("`%s`" % method, read("docs/STRATUM.md"))

    def test_the_guide_says_it_is_not_consensus_and_has_no_payouts(self):
        doc = read("docs/STRATUM.md")
        self.assertIn("**It is not part of consensus.**", doc)
        self.assertIn("**It is solo mining.**", doc)
        self.assertIn("No encryption (TLS)", doc)


class NonceSplitTests(unittest.TestCase):
    """The split of the 64-bit nonce, as stratum/src/job.rs does it."""

    def test_connections_never_share_a_nonce(self):
        base = lambda extranonce: extranonce << 48
        in_range = lambda extranonce, nonce: nonce >> 48 == extranonce
        self.assertEqual(const(read("stratum/src/job.rs"), "NONCE_BITS"), "48")
        for a in (0, 1, 7, 65535):
            for b in (0, 1, 7, 65535):
                if a != b:
                    self.assertFalse(in_range(a, base(b) | 1))
        self.assertTrue(in_range(65535, 2**64 - 1))


class TargetShiftTests(unittest.TestCase):
    """The shift of a target, as stratum/src/target.rs does it, checked against Python integers."""

    @staticmethod
    def shl_capped(target, bits, limit):
        if target == 0:
            return 0
        if bits == 0:
            return min(target, limit)
        lz = 256 - target.bit_length()
        if bits >= 256 or bits > lz:
            return limit
        return min(target << bits, limit)

    def test_a_shift_is_a_multiplication_that_never_wraps(self):
        limit = 2**240
        self.assertEqual(self.shl_capped(1, 8, limit), 256)
        self.assertEqual(self.shl_capped(0x81, 3, limit), 0x408)
        self.assertEqual(self.shl_capped(1, 3, 5), 5)
        self.assertEqual(self.shl_capped(2**255, 1, 7), 7)
        self.assertEqual(self.shl_capped(0, 9, 7), 0)

    def test_the_rust_code_has_the_same_guard_against_overflow(self):
        src = read("stratum/src/target.rs")
        self.assertIn("bits >= 256 || bits > leading_zero_bits(target)", src)


if __name__ == "__main__":
    unittest.main()
