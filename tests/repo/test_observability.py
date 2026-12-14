# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The version file, logging and metrics: where they live and what they must not touch."""

import re
import unittest

from tests.repo.common import ROOT, read


class VersionFileTests(unittest.TestCase):
    def test_the_software_version_is_written_in_one_rust_file(self):
        holders = []
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/target/", "benches/target/")):
                continue
            if re.search(r'pub const VERSION: &str = "', path.read_text(encoding="utf-8")):
                holders.append(rel)
        self.assertEqual(holders, ["version/mod.rs"])

    def test_the_spec_re_exports_it(self):
        self.assertIn("pub use crate::version::VERSION;", read("consensus/spec.rs"))

    def test_the_version_has_three_plain_numbers(self):
        self.assertRegex(read("version/mod.rs"), r'pub const VERSION: &str = "\d+\.\d+\.\d+";')

    def test_the_protocol_version_stays_out_of_the_version_file(self):
        self.assertNotIn("PROTOCOL_VERSION: u32", read("version/mod.rs"))
        self.assertRegex(read("consensus/spec.rs"), r"pub const PROTOCOL_VERSION: u32 = 2;")
        self.assertRegex(read("p2p/wire/message.rs"), r"pub const PROTOCOL_VERSION: u32 = 2;")

    def test_the_version_document_names_the_file_and_the_script(self):
        text = read("docs/VERSIONING.md")
        self.assertIn("version/mod.rs", text)
        self.assertIn("scripts/bump-version.py", text)


class ObservationOnlyTests(unittest.TestCase):
    """Logging and metrics observe. Consensus and storage code must not depend on them."""

    def test_consensus_validation_and_storage_do_not_read_the_counters(self):
        for rel in ("consensus", "chain", "storage"):
            for path in (ROOT / rel).rglob("*.rs"):
                text = path.read_text(encoding="utf-8")
                with self.subTest(file=path.relative_to(ROOT).as_posix()):
                    self.assertNotIn("node::metrics", text)
                    self.assertNotIn("metrics()", text)

    def test_every_counter_is_documented(self):
        src = read("node/metrics.rs")
        block = src[src.index("counters! {"): src.index("static GLOBAL")]
        names = re.findall(r"^    ([a-z_]+) =>", block, re.M)
        self.assertGreaterEqual(len(names), 14)
        doc = read("docs/OBSERVABILITY.md")
        for name in names:
            with self.subTest(counter=name):
                self.assertIn("`%s`" % name, doc)

    def test_the_counters_that_the_node_increments_exist(self):
        src = read("node/metrics.rs")
        used = set()
        for rel in ("p2p/network.rs", "p2p/relay/sync.rs", "rpc/rpc.rs"):
            used.update(re.findall(r"metrics(?:::metrics)?\(\)\.([a-z_]+)|\bm\.([a-z_]+)\)", read(rel)))
        names = {a or b for a, b in used}
        self.assertTrue(names, "no counter is incremented")
        for name in names:
            self.assertRegex(src, r"(?m)^    %s =>" % name, name)

    def test_the_log_does_not_let_a_peer_forge_lines(self):
        src = read("node/log.rs")
        self.assertIn("fn one_line", src)
        self.assertIn("is_control", src)

    def test_the_log_levels_and_formats_are_documented(self):
        doc = read("docs/OBSERVABILITY.md")
        for word in ("XEPAY_LOG", "XEPAY_LOG_FORMAT", "json", "trace"):
            self.assertIn(word, doc)

    def test_the_integration_test_is_registered(self):
        self.assertIn("mod observability_test;", read("tests/integration/mod.rs"))


class DesignOnlyDocumentsTests(unittest.TestCase):
    """What is still only a design says so. What is built has its own document."""

    def test_the_pruning_design_says_design_only(self):
        self.assertIn("design only, not implemented", read("docs/DESIGN_PRUNING.md"))

    def test_the_old_design_documents_are_gone(self):
        for rel in ("docs/DESIGN_P2P_ENCRYPTION.md", "docs/DESIGN_PRUNING_SNAPSHOT.md"):
            self.assertFalse((ROOT / rel).exists(), rel)

    def test_the_built_features_have_documents(self):
        for rel in ("docs/TXPOOL.md", "docs/SNAPSHOTS.md", "docs/P2P_ENCRYPTION.md"):
            self.assertTrue((ROOT / rel).exists(), rel)

    def test_only_the_one_transport_crate_was_added(self):
        cargo = read("Cargo.toml") + read("crypto/Cargo.toml")
        for crate in ("x25519", "chacha20poly1305", "hkdf", "igd"):
            self.assertNotIn(crate, cargo,
                             "%s was added: update docs/P2P_ENCRYPTION.md and this test" % crate)
        self.assertIn("curve25519-dalek", read("crypto/Cargo.toml"))


class TransportAndPoolTests(unittest.TestCase):
    """Guards for txpool, snapshot, encrypted transport and NAT-PMP."""

    FILES = {
        "chain/txpool.rs": "pub mod txpool;",
        "storage/accounts/snapshot.rs": "pub mod snapshot;",
        "p2p/session/upgrade.rs": "pub mod upgrade;",
        "p2p/discovery/natpmp.rs": "pub mod natpmp;",
    }

    def test_new_modules_are_declared(self):
        for rel, decl in self.FILES.items():
            parent = rel.rsplit("/", 1)[0] + "/mod.rs"
            with self.subTest(file=rel):
                self.assertIn(decl, read(parent))

    def test_the_integration_tests_are_registered(self):
        mod = read("tests/integration/mod.rs")
        for name in ("txpool_test", "snapshot_test"):
            self.assertIn("mod %s;" % name, mod)

    def test_the_upgrade_commands_have_payload_limits(self):
        src = read("p2p/wire/framing.rs")
        for cmd in ("encinit", "encack", "encgo"):
            self.assertIn('"%s"' % cmd, src)

    def test_the_genesis_hash_is_untouched(self):
        self.assertIn("00000edc753d3dbe1764cc0143ad36fcb4f3046cd24604083a6e23dded8ecf21",
                      read("consensus/genesis.rs"))

    def test_natpmp_is_off_by_default_and_documented(self):
        self.assertIn("XEPAY_NATPMP", read("docs/P2P_ENCRYPTION.md"))
        self.assertIn('Err(_) => Ok(Setting::Off)', read("p2p/discovery/natpmp.rs"))

    def test_the_transport_can_be_switched_off(self):
        self.assertIn("XEPAY_V2TRANSPORT", read("docs/P2P_ENCRYPTION.md"))
        self.assertIn("XEPAY_V2TRANSPORT", read("p2p/session/upgrade.rs"))


if __name__ == "__main__":
    unittest.main()
