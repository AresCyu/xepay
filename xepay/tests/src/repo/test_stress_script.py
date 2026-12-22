# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""scripts/src/xepay-stress-stop.sh, run against a fake node (the real node is never started here)."""

import os
import stat
import subprocess
import tempfile
import unittest

from tests.src.repo.common import ROOT, read

SCRIPT = ROOT / "scripts" / "src" / "xepay-stress-stop.sh"

FAKE_NODE = """#!/bin/bash
d="$(cd "$(dirname "$0")" && pwd)"
rm -f "$d/stop"
touch "$d/ready"
while [ ! -f "$d/stop" ]; do sleep 0.1; done
rm -f "$d/ready"
echo "${FAKE_NODE_MESSAGE:-}"
exit "${FAKE_NODE_EXIT:-0}"
"""

FAKE_CLI = """#!/bin/bash
d="$(cd "$(dirname "$0")" && pwd)"
case "$1" in
  # like the real client: the answer goes to stdout, an error to stderr, and the exit code is 0
  getinfo)
    if [ -f "$d/ready" ]; then echo '{ "height": 9966 }'; else echo "error: failed to reach the node: Connection refused (os error 111)" >&2; fi ;;
  stop) touch "$d/stop" ;;
  generatetoaddress)
    if [ "$2" -gt 100 ]; then while [ ! -f "$d/stop" ]; do sleep 0.1; done; fi ;;
esac
exit 0
"""


def make_dir(tmp):
    for name, body in (("xepayd", FAKE_NODE), ("xepay", FAKE_CLI)):
        path = os.path.join(tmp, name)
        with open(path, "w") as f:
            f.write(body)
        os.chmod(path, os.stat(path).st_mode | stat.S_IEXEC)


def run(tmp, *args, **env):
    full = dict(os.environ, XEPAY_STRESS_DIR=tmp, XEPAY_STRESS_LOGS=os.path.join(tmp, "logs"), HOME=tmp)
    full.update(env)
    return subprocess.run(
        ["bash", str(SCRIPT), *args], capture_output=True, text=True, env=full, timeout=120
    )


class StressScriptTests(unittest.TestCase):
    def test_the_script_is_valid_bash_with_the_header(self):
        subprocess.run(["bash", "-n", str(SCRIPT)], check=True)
        self.assertIn("Distributed under the Apache License", read("scripts/src/xepay-stress-stop.sh"))

    def test_bad_arguments_are_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            make_dir(tmp)
            self.assertEqual(run(tmp).returncode, 2)
            self.assertEqual(run(tmp, "0", "ADDR").returncode, 2)
            self.assertEqual(run(tmp, "x", "ADDR").returncode, 2)

    def test_two_clean_rounds_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            make_dir(tmp)
            result = run(tmp, "2", "ADDR")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("round 1 of 2 ok", result.stdout)
            self.assertIn("round 2 of 2 ok", result.stdout)

    def test_an_abort_exit_code_fails_the_round(self):
        with tempfile.TemporaryDirectory() as tmp:
            make_dir(tmp)
            result = run(tmp, "3", "ADDR", FAKE_NODE_EXIT="134")
            self.assertEqual(result.returncode, 1)
            self.assertIn("ROUND 1 FAILED", result.stderr)
            self.assertIn("exit code 134", result.stderr)

    def test_a_crash_message_fails_the_round_even_with_exit_code_zero(self):
        with tempfile.TemporaryDirectory() as tmp:
            make_dir(tmp)
            result = run(tmp, "1", "ADDR", FAKE_NODE_MESSAGE="thread 'rpc-conn' has overflowed its stack")
            self.assertEqual(result.returncode, 1)
            self.assertIn("reports a crash", result.stderr)

    def test_a_node_that_is_already_running_is_not_touched(self):
        with tempfile.TemporaryDirectory() as tmp:
            make_dir(tmp)
            open(os.path.join(tmp, "ready"), "w").close()
            result = run(tmp, "1", "ADDR")
            self.assertEqual(result.returncode, 2)
            self.assertIn("already running", result.stderr)


if __name__ == "__main__":
    unittest.main()
