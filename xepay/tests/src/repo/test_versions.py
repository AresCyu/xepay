# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The version number must be the same everywhere."""

import re
import unittest

from tests.src.repo.common import cargo_version, exists, read, tomllib


@unittest.skipIf(tomllib is None, "Python 3.11 or newer is needed (tomllib)")
class VersionTests(unittest.TestCase):
    def setUp(self):
        self.version = cargo_version()

    def test_version_looks_like_semver(self):
        self.assertRegex(self.version, r"^\d+\.\d+\.\d+$")

    def test_crates_share_the_version(self):
        for path in ("crypto/Cargo.toml", "core/Cargo.toml"):
            data = tomllib.loads(read(path))
            self.assertEqual(data["package"]["version"], self.version, path)

    def test_lock_file_matches(self):
        lock = read("Cargo.lock")
        for name in ("xepay", "xepay-crypto", "xepay-core"):
            match = re.search(r'name = "%s"\nversion = "([^"]+)"' % re.escape(name), lock)
            self.assertIsNotNone(match, "%s is missing in Cargo.lock" % name)
            self.assertEqual(match.group(1), self.version, "Cargo.lock entry of %s" % name)

    def test_software_version_constant(self):
        match = re.search(r'pub const VERSION: &str = "([^"]+)";', read("version/version.rs"))
        self.assertIsNotNone(match)
        self.assertEqual(match.group(1), self.version)

    def test_p2p_user_agent(self):
        needle = "/xepay:%s/" % self.version
        self.assertIn(needle, read("p2p/src/wire/message.rs"))

    def test_release_note_exists_for_this_version(self):
        path = "docs/release-history/release-v%s.md" % self.version
        self.assertTrue(exists(path), "%s is missing" % path)
        first_line = read(path).splitlines()[0]
        self.assertEqual(first_line, "# XEPAY CHAIN Release History - v%s" % self.version)

    def test_specification_mentions_the_version(self):
        self.assertIn("| Software version | %s " % self.version, read("docs/SPECIFICATION.md"))

    def test_packaging_manifests_match(self):
        checks = {
            "packaging/src/rpm/xepay.spec": r"^Version:\s+(\S+)",
            "packaging/src/homebrew/xepay.rb": r'^\s+version "([^"]+)"',
            "packaging/src/scoop/xepay.json": r'"version": "([^"]+)"',
            "packaging/src/winget/XepayProject.Xepay.yaml": r"^PackageVersion: (\S+)",
            "packaging/src/winget/XepayProject.Xepay.installer.yaml": r"^PackageVersion: (\S+)",
            "packaging/src/winget/XepayProject.Xepay.locale.en-US.yaml": r"^PackageVersion: (\S+)",
        }
        for path, pattern in checks.items():
            if not exists(path):
                continue
            match = re.search(pattern, read(path), re.M)
            self.assertIsNotNone(match, "no version found in %s" % path)
            self.assertEqual(match.group(1), self.version, path)

    def test_download_urls_use_this_version(self):
        for path in ("packaging/src/scoop/xepay.json", "packaging/src/winget/XepayProject.Xepay.installer.yaml",
                     "packaging/src/homebrew/xepay.rb"):
            if not exists(path):
                continue
            text = read(path)
            for found in re.findall(r"download/v([0-9][^/]*)/", text):
                self.assertEqual(found, self.version, "%s downloads another version" % path)

    def test_bug_report_template_example(self):
        path = ".github/ISSUE_TEMPLATE/bug_report.yml"
        if exists(path):
            self.assertIn('"%s or a commit hash"' % self.version, read(path))

    def test_agents_file_names_the_current_version(self):
        self.assertIn("`%s`" % self.version, read("AGENTS.md"))


if __name__ == "__main__":
    unittest.main()
