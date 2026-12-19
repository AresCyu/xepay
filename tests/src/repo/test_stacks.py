# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Heavy work must not run on a default 2 MiB stack: an overflow aborts the node at once."""

import re
import unittest

from tests.src.repo.common import ROOT, read


class StackSizeTests(unittest.TestCase):
    def test_rpc_connection_threads_use_the_large_stack(self):
        src = read("rpc/src/rpc.rs")
        self.assertIn('"rpc-conn"', src)
        self.assertIn("node::threads::spawn_heavy", src)
        self.assertIn("RPC_THREAD_STACK", src)
        self.assertNotIn('.name("rpc-conn".to_string())', src)

    def test_the_async_runtime_sets_a_thread_stack(self):
        src = read("cmd/src/xepayd.rs")
        self.assertRegex(src, r"\.thread_stack_size\(\s*xepay::node::threads::RUNTIME_THREAD_STACK\s*\)")

    def test_the_limits_are_at_least_sixteen_mib(self):
        src = read("node/src/threads.rs")
        for name in ("RPC_THREAD_STACK", "RUNTIME_THREAD_STACK"):
            m = re.search(r"pub const %s: usize = (\d+) \* 1024 \* 1024;" % name, src)
            self.assertIsNotNone(m, name)
            self.assertGreaterEqual(int(m.group(1)), 16, name)

    def test_the_module_is_declared(self):
        self.assertIn("pub mod threads;", read("node/src/mod.rs"))

    def test_no_other_thread_in_the_node_does_mining_or_saving(self):
        # Plain std::thread::spawn is only allowed for tiny jobs (the wallet lock timer in rpc/src/handlers/wallet.rs).
        for path in ROOT.rglob("*.rs"):
            rel = path.relative_to(ROOT).as_posix()
            if rel.startswith(("target/", "fuzz/", "benches/", "tests/", "db/src/", "vendor/", "crypto/src/ed25519-dalek/", "crypto/src/curve25519-dalek/", "crypto/src/curve25519-derive/")) or "/tests/" in rel:
                continue
            for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                if "std::thread::spawn(" in line:
                    self.assertIn(rel, ("rpc/src/handlers/wallet.rs",), "new plain thread at %s:%d" % (rel, n))


if __name__ == "__main__":
    unittest.main()
