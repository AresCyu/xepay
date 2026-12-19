# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Crash safety: a shared block index, the panic hook, the unclean-shutdown check and the keepalive script."""

import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

from tests.src.repo.common import ROOT, read

SCRIPT = ROOT / "scripts" / "src" / "xepayd-keepalive.sh"


class SharedIndexTests(unittest.TestCase):
    def test_the_block_index_is_opened_once_per_folder_and_never_dropped(self):
        src = read("storage/src/blocks/block_store.rs")
        self.assertIn("static OPEN_INDEXES", src)
        self.assertIn("Arc<BlockIndex>", src)
        self.assertIn("#[derive(Clone)]\npub struct BlockStore", src)
        self.assertNotIn("index: BlockIndex,", src)

    def test_nothing_else_opens_the_block_index_directly(self):
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/", "benches/", "vendor/", "db/src/", "crypto/src/ed25519-dalek/", "crypto/src/curve25519-dalek/", "crypto/src/curve25519-derive/")) or rel.startswith("tests/"):
                continue
            if "BlockIndex::open(" in path.read_text(encoding="utf-8"):
                self.assertEqual(rel, "storage/src/blocks/block_store.rs", rel)

    def test_the_cause_is_documented(self):
        doc = read("docs/CRASH_RECOVERY.md")
        self.assertIn("overflowed its stack", doc)
        self.assertIn("never dropped", doc)


class HooksTests(unittest.TestCase):
    def test_the_node_installs_the_panic_hook_and_checks_after_an_unclean_shutdown(self):
        src = read("cmd/src/xepayd.rs")
        self.assertIn("install_panic_hook()", src)
        self.assertIn("check_after_unclean_shutdown(&chain)", src)
        # the check must run before the new PID file overwrites the old one
        self.assertLess(src.index("check_after_unclean_shutdown(&chain).await"), src.index("    write_pid_file();"))

    def test_the_tail_check_does_not_stop_the_node(self):
        src = read("cmd/src/xepayd.rs")
        body = src[src.index("async fn check_after_unclean_shutdown"): src.index("/// Write the PID of this node")]
        self.assertNotIn("process::exit", body)

    def test_the_crash_module_is_declared_and_tested(self):
        self.assertIn("pub mod crash;", read("node/src/mod.rs"))
        self.assertIn("mod crash_safety_test;", read("tests/src/integration/mod.rs"))


class TraceAndMiningTests(unittest.TestCase):
    def test_the_trace_is_off_by_default_and_documented(self):
        src = read("node/src/trace.rs")
        self.assertIn("XEPAY_TRACE", src)
        self.assertIn("if !enabled(topic)", src)
        self.assertIn("XEPAY_TRACE", read("docs/CRASH_RECOVERY.md"))
        self.assertIn("pub mod trace;", read("node/src/mod.rs"))

    def test_save_chain_and_the_mining_loop_are_traced(self):
        self.assertIn('step("save"', read("storage/src/mod.rs"))
        self.assertIn('step("mine"', read("rpc/src/handlers/mining.rs"))

    def test_mining_does_not_save_the_whole_chain_after_every_block(self):
        src = read("rpc/src/handlers/mining.rs")
        body = src[src.index("fn m_generatetoaddress"):]
        loop_part = body[: body.index("One full save when the run ends")]
        self.assertNotIn("save_chain", loop_part)
        self.assertIn("save_block_only", loop_part)
        self.assertIn("storage::save_chain(&mut chain)", body[body.index("One full save when the run ends"):])


class KeepaliveScriptTests(unittest.TestCase):
    def run_script(self, fake_body, extra_env=None, args=()):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        fake = Path(tmp.name) / "fake.sh"
        fake.write_text("#!/bin/bash\n" + fake_body)
        fake.chmod(0o755)
        env = dict(os.environ, XEPAY_KEEPALIVE_BIN=str(fake), XEPAY_KEEPALIVE_MIN_DELAY="0",
                   XEPAY_KEEPALIVE_MAX_DELAY="0", COUNT=str(Path(tmp.name) / "count"))
        env.update(extra_env or {})
        return subprocess.run(["bash", str(SCRIPT), *args], env=env, capture_output=True, text=True, timeout=60)

    def test_it_is_executable_and_has_a_license_header(self):
        self.assertTrue(SCRIPT.stat().st_mode & stat.S_IXUSR)
        self.assertIn("Distributed under the Apache License", read("scripts/src/xepayd-keepalive.sh"))

    def test_it_restarts_after_a_crash_and_stops_after_a_clean_exit(self):
        body = 'n=$(cat "$COUNT" 2>/dev/null || echo 0); n=$((n+1)); echo $n > "$COUNT"\n[ "$n" -lt 3 ] && exit 134\nexit 0\n'
        result = self.run_script(body)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr.count("stopped with exit code 134"), 2)
        self.assertIn("stopped cleanly", result.stdout)

    def test_it_passes_the_options_on(self):
        result = self.run_script('echo "args: $*"\nexit 0\n', args=("-datadir=/x", "-testnet"))
        self.assertIn("args: -datadir=/x -testnet", result.stdout)

    def test_it_gives_up_after_the_limit_and_keeps_the_exit_code(self):
        result = self.run_script("exit 7\n", {"XEPAY_KEEPALIVE_MAX_RESTARTS": "2"})
        self.assertEqual(result.returncode, 7)
        self.assertIn("giving up", result.stderr)

    def test_it_refuses_daemon_mode(self):
        result = self.run_script("exit 0\n", args=("-daemon",))
        self.assertEqual(result.returncode, 2)
        self.assertIn("foreground", result.stderr)


if __name__ == "__main__":
    unittest.main()
