# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Release notes of versions that are already out do not change any more.

The notes of v0.2.0 are closed: the next release is 0.3.0-rc1 and its changes go into the note of
that version (`scripts/src/bump-version.py` creates the file). Each closed note is pinned here by its
SHA-256. If one of these tests fails, a closed note was edited: put the text into the note of the
next version instead. Only when the maintainer wants to reopen a note, update its hash below.
"""

import hashlib
import re
import unittest

from tests.src.repo.common import ROOT, read

FROZEN = {
    "release-v0.1.0.md": "f894772da6ce966b45d7d28a53fd0b7fac98cbc8698f5edc0cb7ce96a206d76d",
    "release-v0.1.1.md": "8771c79a1a49324c56e85799183276b9b3fdde16a2867ec98eda1f434cd49a8c",
    "release-v0.2.0.md": "6ca73db3e041bfe04d9d4acdb8f11b5cca79fc5e8a50ceeeb30bb59bd09d9071",
}

NOTES = ROOT / "docs" / "release-history"


class ClosedReleaseNotesTests(unittest.TestCase):
    def test_a_closed_note_is_not_edited(self):
        for name, expected in FROZEN.items():
            path = NOTES / name
            self.assertTrue(path.is_file(), "%s is missing" % name)
            actual = hashlib.sha256(path.read_bytes()).hexdigest()
            self.assertEqual(
                actual,
                expected,
                "%s is closed (its release is out). Put the change into the note of the next "
                "version instead." % name,
            )

    def test_every_hash_is_a_sha256(self):
        for name, value in FROZEN.items():
            self.assertRegex(value, r"^[0-9a-f]{64}$", name)

    def test_every_note_has_the_right_title(self):
        for path in sorted(NOTES.glob("release-v*.md")):
            version = re.fullmatch(r"release-v(.+)\.md", path.name).group(1)
            first = path.read_text(encoding="utf-8").splitlines()[0]
            self.assertEqual(first, "# XEPAY CHAIN Release History - v%s" % version, path.name)

    def test_the_agents_file_names_the_rule(self):
        text = read("AGENTS.md")
        self.assertIn("release-v0.2.0.md", text)
        self.assertIn("closed", text.lower())


if __name__ == "__main__":
    unittest.main()
