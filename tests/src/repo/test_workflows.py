# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The GitHub workflows (docs/CI.md): they run what the Makefile runs and ship what the release script packs."""

import re
import unittest

from tests.src.repo.common import BIN_NAMES, RELEASE_ARCHIVES, exists, read

CI = ".github/workflows/ci.yml"
RELEASE = ".github/workflows/release.yml"
SECURITY = ".github/workflows/security.yml"


class WorkflowTests(unittest.TestCase):
    def test_files_exist_and_are_documented(self):
        for path in (CI, RELEASE, SECURITY, ".github/dependabot.yml", "docs/CI.md"):
            self.assertTrue(exists(path), path)
        for path in (CI, RELEASE, SECURITY, ".github/dependabot.yml"):
            self.assertIn("Copyright (c) 2026 Aldianokto", read(path), path)
        for name in ("ci.yml", "release.yml", "security.yml", "dependabot.yml"):
            self.assertIn(name, read("docs/CI.md"))

    def test_no_tabs_and_no_trailing_spaces(self):
        for path in (CI, RELEASE, SECURITY, ".github/dependabot.yml"):
            for number, line in enumerate(read(path).splitlines(), 1):
                self.assertNotIn("\t", line, "%s:%d" % (path, number))
                self.assertEqual(line, line.rstrip(), "%s:%d trailing space" % (path, number))

    def test_the_token_is_read_only_except_for_publishing(self):
        for path in (CI, RELEASE, SECURITY):
            text = read(path)
            self.assertRegex(text, r"(?m)^permissions:\n  contents: read\n", path)
            self.assertNotIn("pull_request_target", text, path)
        self.assertEqual(read(RELEASE).count("contents: write"), 1)
        self.assertNotIn("contents: write", read(CI))

    def test_every_action_has_a_version(self):
        for path in (CI, RELEASE, SECURITY):
            for use in re.findall(r"uses:\s*(\S+)", read(path)):
                self.assertRegex(use, r"^[\w./-]+@[\w.-]+$", "%s: %s has no version" % (path, use))
                self.assertFalse(use.endswith(("@main", "@master")), "%s: %s" % (path, use))

    def test_ci_runs_what_the_makefile_runs(self):
        ci = read(CI)
        for command in (
            "cargo clippy --all-targets",
            "cargo build --release --bins",
            "python3 -m unittest discover -s tests/src/repo -t .",
            "python3 test-vectors/src/generate.py --check",
            "python3 scripts/src/bump-version.py --check",
            "cargo test --features skip-pow --release --lib",
            "cargo test --features skip-pow --release --test integration",
            "cargo test --workspace --doc",
        ):
            self.assertIn(command, ci, command)
        makefile = read("Makefile")
        self.assertIn("clippy --workspace --all-targets --locked -- -D warnings", makefile)
        for path in (CI, RELEASE, SECURITY):
            self.assertNotIn("--locked", read(path), path)

    def test_clippy_and_deny_do_not_block(self):
        ci = read(CI)
        self.assertNotIn("-D warnings", ci)
        self.assertEqual(ci.count("continue-on-error: true"), 1)
        self.assertIn("continue-on-error: true", read(SECURITY))

    def test_formatting_is_left_to_the_maintainer(self):
        # `cargo fmt --all` is run by hand (the maintainer's choice), so no workflow checks it.
        for path in (CI, RELEASE, SECURITY):
            self.assertNotIn("cargo fmt", read(path), path)
            self.assertNotIn("rustfmt", read(path), path)

    def test_skip_pow_is_only_used_by_tests(self):
        for path in (RELEASE,):
            self.assertNotIn("skip-pow", read(path))
        for line in read(CI).splitlines():
            if "skip-pow" in line.split("#")[0]:
                self.assertIn("cargo test", line)

    def test_msrv_job_uses_the_version_of_cargo_toml(self):
        version = re.search(r'(?m)^rust-version = "([\d.]+)"', read("Cargo.toml")).group(1)
        self.assertIn("dtolnay/rust-toolchain@%s.0" % version, read(CI))

    def test_release_builds_and_publishes_every_archive(self):
        text = read(RELEASE)
        for archive in RELEASE_ARCHIVES:
            self.assertIn("dist/" + archive, text)
            self.assertIn("dist/%s.sha256" % archive, text)
            platform = archive[len("xepay-"):].replace(".tar.gz", "").replace(".zip", "")
            self.assertIn("platform: " + platform, text)
        for name in BIN_NAMES:
            self.assertIn("release/%s${{ matrix.ext }}" % name, text)
        self.assertIn("scripts/src/release.sh", text)
        self.assertNotIn("--locked", text)  # Cargo.lock is not required to be complete in CI
        self.assertNotIn("--skip-checks", text)

    def test_release_checks_the_tag_against_the_version(self):
        text = read(RELEASE)
        self.assertIn('"v${{ steps.version.outputs.version }}"', text)
        self.assertIn("docs/release-history/release-v${{ needs.verify.outputs.version }}.md", text)

    def test_release_only_publishes_for_a_tag(self):
        text = read(RELEASE)
        publish = text[text.index("  publish:"):]
        self.assertIn("startsWith(github.ref, 'refs/tags/')", publish.split("steps:")[0])

    def test_dependabot_does_not_touch_the_crates(self):
        text = read(".github/dependabot.yml")
        self.assertIn("github-actions", text)
        self.assertNotIn("cargo", text.replace("Rust crates", "").replace("Cargo.lock", ""))


if __name__ == "__main__":
    unittest.main()
