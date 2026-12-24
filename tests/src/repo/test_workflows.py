# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The GitHub workflows (docs/CI.md): they run what the Makefile runs and ship what the release script packs."""

import re
import unittest

from tests.src.repo.common import BIN_NAMES, RELEASE_ARCHIVES, exists, read

CI = ".github/workflows/ci.yml"
RELEASE = ".github/workflows/release.yml"


class WorkflowTests(unittest.TestCase):
    def test_files_exist_and_are_documented(self):
        for path in (CI, RELEASE, ".github/dependabot.yml", "docs/CI.md"):
            self.assertTrue(exists(path), path)
        for path in (CI, RELEASE, ".github/dependabot.yml"):
            self.assertIn("Copyright (c) 2026 Aldianokto", read(path), path)
        for name in ("ci.yml", "release.yml", "dependabot.yml"):
            self.assertIn(name, read("docs/CI.md"))

    def test_no_tabs_and_no_trailing_spaces(self):
        for path in (CI, RELEASE, ".github/dependabot.yml"):
            for number, line in enumerate(read(path).splitlines(), 1):
                self.assertNotIn("\t", line, "%s:%d" % (path, number))
                self.assertEqual(line, line.rstrip(), "%s:%d trailing space" % (path, number))

    def test_the_token_is_read_only_except_for_publishing(self):
        for path in (CI, RELEASE):
            text = read(path)
            self.assertRegex(text, r"(?m)^permissions:\n  contents: read\n", path)
            self.assertNotIn("pull_request_target", text, path)
        self.assertEqual(read(RELEASE).count("contents: write"), 1)
        self.assertNotIn("contents: write", read(CI))

    def test_every_action_has_a_version(self):
        for path in (CI, RELEASE):
            for use in re.findall(r"uses:\s*(\S+)", read(path)):
                self.assertRegex(use, r"^[\w./-]+@[\w.-]+$", "%s: %s has no version" % (path, use))
                self.assertFalse(use.endswith(("@main", "@master")), "%s: %s" % (path, use))

    def test_ci_only_builds(self):
        # The maintainer runs fmt, clippy, cargo-deny and the tests by hand; CI only checks that
        # the code builds (docs/CI.md).
        ci = read(CI)
        for command in (
            "--bins ${{ matrix.flags }} --target ${{ matrix.target }}",
            "cargo check --workspace",
            "cargo check --no-default-features --features redb --all-targets",
        ):
            self.assertIn(command, ci, command)
        code = "\n".join(l for l in ci.splitlines() if not l.strip().startswith("#"))
        for left_out in ("cargo clippy", "cargo test", "cargo fmt", "rustfmt", "cargo-deny", "unittest", "-D warnings"):
            self.assertNotIn(left_out, code, left_out)
        for path in (CI, RELEASE):
            self.assertNotIn("--locked", read(path), path)

    def test_ci_and_release_build_the_same_platforms(self):
        def platforms(path):
            return set(re.findall(r"- platform: (\S+)", read(path)))

        self.assertEqual(platforms(CI), platforms(RELEASE))
        self.assertGreaterEqual(len(platforms(CI)), 12)

    def test_formatting_is_left_to_the_maintainer(self):
        for path in (CI, RELEASE):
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
            self.assertIn(archive, text)
            platform = archive[len("xepay-"):].replace(".tar.gz", "").replace(".zip", "")
            self.assertIn("platform: " + platform, text)
        for name in BIN_NAMES:
            self.assertIn("/%s${{ matrix.ext }}" % name, text)
        self.assertIn("scripts/src/release.sh", text)
        self.assertNotIn("--locked", text)  # Cargo.lock is not required to be complete in CI
        self.assertNotIn("--skip-checks", text)

    def test_extra_platforms_are_optional_and_known_to_the_release_script(self):
        text = read(RELEASE)
        script = read("scripts/src/release.sh")
        extra = {
            "linux-armhf": "armv7-unknown-linux-gnueabihf",
            "linux-i686": "i686-unknown-linux-gnu",
            "windows-i686": "i686-pc-windows-msvc",
            "linux-x64-debug": "x86_64-unknown-linux-gnu",
            "linux-x64-experimental": "x86_64-unknown-linux-gnu",
            "linux-arm64-experimental": "aarch64-unknown-linux-gnu",
            "windows-x64-experimental": "x86_64-pc-windows-msvc",
        }
        self.assertIn("continue-on-error: ${{ matrix.optional == true }}", text)
        for platform, target in extra.items():
            block = text[text.index("- platform: " + platform + "\n"):]
            block = block.split("\n          - platform:")[0].split("\n    steps:")[0]
            self.assertIn("optional: true", block, platform)
            self.assertIn("target: " + target, block, platform)
            base = platform.replace("-experimental", "").replace("-debug", "")
            self.assertIn(base, script, platform)
        # the experimental builds use the second storage engine, the debug build is not optimised
        self.assertEqual(text.count("flags: --no-default-features --features redb"), 3)
        self.assertIn("dir: debug", text)
        # the five main archives must exist before anything is published
        publish = text[text.index("  publish:"):]
        for archive in RELEASE_ARCHIVES:
            self.assertIn(archive, publish)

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
