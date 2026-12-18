# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Presence, syntax, headers and hygiene of the files in the repository."""

import json
import os
import re
import subprocess
import unittest

from tests.src.repo.common import ROOT, exists, read, rel, tomllib, walk, yaml

REQUIRED_ROOT_FILES = [
    "Cargo.toml", "Cargo.lock", "LICENSE", "NOTICE", "README.md", "SECURITY.md", "AGENTS.md",
    "CONTRIBUTING.md", "CODE_OF_CONDUCT.md", "Makefile", "Dockerfile", "docker-compose.yml",
    ".dockerignore", ".editorconfig", ".typos.toml", "rust-toolchain.toml", "rustfmt.toml",
    "clippy.toml", "deny.toml", "tombi.toml", ".cargo/config.toml", ".cargo/audit.toml",
    ".config/nextest.toml",
]

REQUIRED_DOCS = [
    "ARCHITECTURE", "BACKUP_AND_RECOVERY", "CONSENSUS", "GENESIS_AND_RULES", "GETTING_STARTED",
    "P2P_NETWORK", "RPC_API", "SECURITY", "SECURITY_AUDIT", "SOFT_FORK_ANNOUNCEMENT",
    "SPECIFICATION", "WALLET", "XEPHASH",
]

# Files that must start with the license header (within the first 5 lines).
HEADER_SUFFIXES = {".rs", ".sh", ".py", ".toml", ".yml", ".rb", ".spec"}
HEADER_NAMES = {"Dockerfile", "Dockerfile.alpine", "Makefile", "postinst", "prerm"}
HEADER_EXEMPT = {"Cargo.lock"}


def text_files():
    suffixes = HEADER_SUFFIXES | {".md", ".json", ".yaml", ".example", ".service"}
    names = HEADER_NAMES | {".editorconfig", ".dockerignore", ".gitattributes", ".gitignore"}
    return walk(suffixes=suffixes, names=names)


class RequiredFilesTests(unittest.TestCase):
    def test_root_files_exist(self):
        for path in REQUIRED_ROOT_FILES:
            self.assertTrue(exists(path), "%s is missing" % path)

    def test_documents_exist(self):
        for name in REQUIRED_DOCS:
            self.assertTrue(exists("docs/%s.md" % name), "docs/%s.md is missing" % name)

    def test_changelog_is_not_used(self):
        self.assertFalse(exists("CHANGELOG.md"), "release notes live in docs/release-history/")

    def test_deployment_files_exist(self):
        for path in ("contrib/xepay.conf.example", "contrib/systemd/xepayd.service",
                     "docker/Dockerfile.alpine", "docker/healthcheck.sh",
                     "docker/docker-compose.testnet.yml", "docker/docker-compose.regtest.yml"):
            self.assertTrue(exists(path), "%s is missing" % path)


class SyntaxTests(unittest.TestCase):
    @unittest.skipIf(tomllib is None, "Python 3.11 or newer is needed (tomllib)")
    def test_all_toml_files_parse(self):
        files = walk(suffixes={".toml"})
        self.assertTrue(files)
        for path in files:
            try:
                tomllib.loads(path.read_text(encoding="utf-8"))
            except Exception as error:  # noqa: BLE001
                self.fail("%s: %s" % (rel(path), error))

    def test_all_json_files_parse(self):
        for path in walk(suffixes={".json"}):
            try:
                json.loads(path.read_text(encoding="utf-8"))
            except Exception as error:  # noqa: BLE001
                self.fail("%s: %s" % (rel(path), error))

    @unittest.skipIf(yaml is None, "PyYAML is not installed")
    def test_all_yaml_files_parse(self):
        for path in walk(suffixes={".yml", ".yaml"}):
            try:
                yaml.safe_load(path.read_text(encoding="utf-8"))
            except Exception as error:  # noqa: BLE001
                self.fail("%s: %s" % (rel(path), error))

    def test_shell_scripts_have_valid_syntax(self):
        scripts = [p for p in walk(suffixes={".sh"})] + [
            ROOT / "packaging/src/deb/postinst", ROOT / "packaging/src/deb/prerm"]
        for path in scripts:
            if not path.exists():
                continue
            first = path.read_text(encoding="utf-8").splitlines()[0]
            self.assertTrue(first.startswith("#!"), "%s has no shebang" % rel(path))
            shell = "bash" if "bash" in first else "sh"
            result = subprocess.run([shell, "-n", str(path)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, "%s: %s" % (rel(path), result.stderr))

    @unittest.skipIf(os.name == "nt", "the executable bit does not exist on Windows")
    def test_scripts_are_executable(self):
        for path in walk(suffixes={".sh"}):
            self.assertTrue(os.access(path, os.X_OK), "%s is not executable" % rel(path))


class HygieneTests(unittest.TestCase):
    def test_license_header(self):
        missing = []
        for path in text_files():
            if path.name in HEADER_EXEMPT or path.suffix in {".md", ".json", ".example", ".service"}:
                continue
            # Third-party formats that are read by other tools as they are.
            if rel(path).startswith("contrib/gitian-descriptors/"):
                continue
            if path.suffix == ".yaml" or path.name in {".editorconfig", ".dockerignore",
                                                        ".gitattributes", ".gitignore"}:
                continue
            head = "\n".join(path.read_text(encoding="utf-8").splitlines()[:6])
            if "Aldianokto" not in head:
                missing.append(rel(path))
        self.assertEqual(missing, [], "files without the license header")

    def test_no_carriage_returns(self):
        bad = [rel(p) for p in text_files() if "\r" in p.read_text(encoding="utf-8")]
        self.assertEqual(bad, [], "files with CRLF line endings (the repository uses LF)")

    def test_files_end_with_a_newline(self):
        bad = []
        for path in text_files():
            data = path.read_bytes()
            if data and not data.endswith(b"\n"):
                bad.append(rel(path))
        self.assertEqual(bad, [])

    def test_no_tabs_in_yaml(self):
        bad = [rel(p) for p in walk(suffixes={".yml", ".yaml"}) if "\t" in p.read_text(encoding="utf-8")]
        self.assertEqual(bad, [])

    def test_makefile_recipes_use_tabs(self):
        lines = read("Makefile").splitlines()
        self.assertTrue(any(line.startswith("\t") for line in lines), "no tab-indented recipe line")
        self.assertFalse(any(line.startswith("    ") and not line.strip().startswith("#")
                             and ":" not in line and "=" not in line and "\\" not in line
                             for line in lines), "a recipe line is indented with spaces")

    def test_markdown_links_resolve(self):
        pattern = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")
        broken = []
        for path in walk(suffixes={".md"}):
            for target in pattern.findall(path.read_text(encoding="utf-8")):
                if re.match(r"^[a-z]+:", target) or target.startswith("#"):
                    continue
                file_part = target.split("#")[0]
                if not file_part:
                    continue
                if not (path.parent / file_part).exists():
                    broken.append("%s -> %s" % (rel(path), target))
        self.assertEqual(broken, [], "broken relative links")

    def test_backticked_repository_paths_exist(self):
        """A `docs/...` or `contrib/...` path written in a document must exist."""
        pattern = re.compile(r"`((?:docs|contrib|docker|packaging|fuzz|benches|assets)/[A-Za-z0-9_./-]+)`")
        missing = []
        for name in ["README.md", "AGENTS.md", "CONTRIBUTING.md", "SECURITY.md"] + [
                rel(p) for p in walk(suffixes={".md"}) if rel(p).startswith("docs/")]:
            for target in pattern.findall(read(name)):
                if target.endswith("/") or "*" in target or "<" in target:
                    continue
                if not exists(target):
                    missing.append("%s -> %s" % (name, target))
        self.assertEqual(missing, [], "documents mention files that do not exist")


if __name__ == "__main__":
    unittest.main()
