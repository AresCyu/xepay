# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The RPC commands live in rpc/src/handlers/, one file per topic, not in one big file."""

import re
import unittest

from tests.src.repo.common import ROOT, read

HANDLERS = ROOT / "rpc" / "src" / "handlers"
MAX_SERVER_LINES = 1200
MAX_HANDLER_LINES = 800


class RpcLayoutTests(unittest.TestCase):
    def test_the_server_file_holds_no_command(self):
        src = read("rpc/src/rpc.rs")
        self.assertEqual(re.findall(r"(?m)^\s*(?:pub(?:\([^)]*\) )?)?fn (m_\w+)", src), [])
        self.assertIn("fn dispatch(", src)
        self.assertIn('#[path = "handlers/mod.rs"]', src)

    def test_the_files_stay_small(self):
        self.assertLessEqual(len(read("rpc/src/rpc.rs").splitlines()), MAX_SERVER_LINES)
        for path in sorted(HANDLERS.glob("*.rs")):
            self.assertLessEqual(len(path.read_text(encoding="utf-8").splitlines()), MAX_HANDLER_LINES,
                                 "%s is too big: split it by topic" % path.name)

    def test_every_handler_file_is_declared_and_has_a_license_header(self):
        mod = read("rpc/src/handlers/mod.rs")
        files = sorted(p.stem for p in HANDLERS.glob("*.rs") if p.name != "mod.rs")
        self.assertEqual(sorted(re.findall(r"(?m)^pub\(super\) mod (\w+);", mod)), files)
        for stem in files:
            text = read("rpc/src/handlers/%s.rs" % stem)
            self.assertIn("Distributed under the Apache License", text, stem)
            self.assertIn("//! ", text, stem)

    def test_every_dispatched_method_is_defined_exactly_once(self):
        src = read("rpc/src/rpc.rs")
        dispatch = src[src.index("fn dispatch("):]
        called = set(re.findall(r"\b(m_\w+)\(", dispatch[: dispatch.index("unknown method")]))
        defined = []
        for path in HANDLERS.glob("*.rs"):
            defined += re.findall(r"(?m)^\s*pub\(in crate::rpc\) fn (m_\w+)", path.read_text(encoding="utf-8"))
        self.assertEqual(sorted(set(defined)), sorted(called))
        self.assertEqual(len(defined), len(set(defined)), "a command is defined twice")


if __name__ == "__main__":
    unittest.main()
