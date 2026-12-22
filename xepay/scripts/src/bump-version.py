#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Change the version number of XEPAY in every place at once, or check that it is the same everywhere.

    python3 scripts/src/bump-version.py 0.3.0              change the version everywhere
    python3 scripts/src/bump-version.py 0.3.0 --dry-run    show what would change, write nothing
    python3 scripts/src/bump-version.py --check            check that every place has the same version

Places (see RULES below): the three Cargo.toml files, the three XEPAY entries of Cargo.lock, VERSION in
version/version.rs (the single source of the software version), the P2P user agent, docs/SPECIFICATION.md, AGENTS.md, the packaging manifests
(.rpm, Homebrew, Scoop, winget), the manual pages (version and month in the .TH line), the examples in the packaging scripts and the bug report template.
It also adds an entry to the .rpm changelog and creates docs/release-history/release-v<version>.md from
a template when that file does not exist yet.

Safety:
* Nothing is written unless EVERY place was found exactly the expected number of times.
* After writing, the result is checked again; if the check fails, every file is put back as it was.
* The versions of other crates in Cargo.lock (dependencies) are never touched: the rules match only the
  entries named xepay, xepay-core and xepay-crypto.
* A lower or equal version is refused (use --allow-downgrade to go back on purpose).
* The version is plain MAJOR.MINOR.PATCH. No release candidate suffixes: the packaging manifests and
  the tests of the repository (tests/src/repo) expect three numbers.

Python 3.8 or newer, standard library only. It never runs cargo and never touches git.
"""

import argparse
import datetime
import re
import sys
from pathlib import Path

SEMVER = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")

CRATES = ("xepay", "xepay-core", "xepay-crypto")


class Rule:
    """One place with a version. `pattern` has exactly one named group, `v`, around the version."""

    def __init__(self, path, pattern, count=1, flags=0, optional=False):
        self.path = path
        self.pattern = re.compile(pattern, flags)
        self.count = count
        self.optional = optional


MAN_VERSION = r'^\.TH \S+ \d "[^"]+" "xepay (?P<v>[^"]+)"'
MAN_PAGES = ["man/src/xepay.1", "man/src/xepayd.1", "man/src/xepay-miner.1", "man/src/xepay-genesis.1", "man/src/xepay.conf.5"]
MAN_DATE = re.compile(r'^(\.TH \S+ \d ")[A-Z][a-z]+ \d{4}(")', re.M)
FULL_MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September",
               "October", "November", "December"]

PACKAGE_VERSION = r'^\[package\]\n(?:(?!\[).*\n)*?version = "(?P<v>[^"]+)"'

RULES = [
    Rule("Cargo.toml", PACKAGE_VERSION, 1, re.M),
    Rule("crypto/Cargo.toml", PACKAGE_VERSION, 1, re.M),
    Rule("core/Cargo.toml", PACKAGE_VERSION, 1, re.M),
] + [
    Rule("Cargo.lock", r'name = "%s"\nversion = "(?P<v>[^"]+)"' % re.escape(name))
    for name in CRATES
] + [
    Rule("version/version.rs", r'pub const VERSION: &str = "(?P<v>[^"]+)";'),
    Rule("p2p/src/wire/message.rs", r'pub const USER_AGENT: &str = "/xepay:(?P<v>[^/"]+)/";'),
    Rule("docs/SPECIFICATION.md", r"\| Software version \| (?P<v>[0-9]+\.[0-9]+\.[0-9]+) "),
    Rule("AGENTS.md", r"Current version is `(?P<v>[^`]+)`"),
    Rule("packaging/src/rpm/xepay.spec", r"^Version:\s+(?P<v>\S+)", 1, re.M),
    Rule("packaging/src/homebrew/xepay.rb", r'^\s+version "(?P<v>[^"]+)"', 1, re.M),
    Rule("packaging/src/scoop/xepay.json", r'"version": "(?P<v>[^"]+)"'),
    Rule("packaging/src/scoop/xepay.json", r"download/v(?P<v>[0-9][^/]*)/"),
    Rule("packaging/src/winget/XepayProject.Xepay.yaml", r"^PackageVersion: (?P<v>\S+)", 1, re.M),
    Rule("packaging/src/winget/XepayProject.Xepay.locale.en-US.yaml", r"^PackageVersion: (?P<v>\S+)", 1, re.M),
    Rule("packaging/src/winget/XepayProject.Xepay.installer.yaml", r"^PackageVersion: (?P<v>\S+)", 1, re.M),
    Rule("packaging/src/winget/XepayProject.Xepay.installer.yaml", r"download/v(?P<v>[0-9][^/]*)/"),
    Rule("packaging/src/homebrew/xepay.rb", r"download/v(?P<v>[0-9][^/]*)/", 0, optional=True),
    Rule("packaging/src/deb/build-deb.sh", r"build-deb\.sh (?P<v>[0-9]+\.[0-9]+\.[0-9]+) amd64"),
    Rule("packaging/src/update-checksums.sh", r"update-checksums\.sh (?P<v>[0-9]+\.[0-9]+\.[0-9]+)\n"),
    Rule("packaging/src/update-checksums.sh", r"\(for example (?P<v>[0-9]+\.[0-9]+\.[0-9]+)\)"),
    Rule("man/src/xepay.1", MAN_VERSION, 1, re.M),
    Rule("man/src/xepayd.1", MAN_VERSION, 1, re.M),
    Rule("man/src/xepay-miner.1", MAN_VERSION, 1, re.M),
    Rule("man/src/xepay-genesis.1", MAN_VERSION, 1, re.M),
    Rule("man/src/xepay.conf.5", MAN_VERSION, 1, re.M),
    Rule(".github/ISSUE_TEMPLATE/bug_report.yml", r'placeholder: "(?P<v>[0-9]+\.[0-9]+\.[0-9]+) or a commit hash"',
         optional=True),
]

RELEASE_NOTE_TEMPLATE = """# XEPAY CHAIN Release History - v{version}

TODO: one paragraph that says what this release is.

**There is no consensus change.** The genesis blocks, the rule schedule, the pinned constants and the P2P protocol version are the same as in {previous}. Nodes of both versions stay on the same chain. Existing blocks and chain state are compatible. (TODO: if this release does change consensus, rewrite this paragraph and say who has to upgrade, and when.)

### What changed
- TODO

### Upgrade notes
- Replace the binaries and restart. (TODO: say so if a reindex or a new data directory is needed.)
- The P2P user agent string is now `/xepay:{version}/`; peers do not depend on it.
- `getinfo` reports `"version": "{version}"`.
- Packaging manifests contain placeholders for the SHA-256 values. After the `v{version}` release archives exist, run `packaging/src/update-checksums.sh {version}`.
"""

MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]


class BumpError(Exception):
    pass


def as_tuple(version):
    return tuple(int(part) for part in version.split("."))


def read_text(path):
    return path.read_bytes().decode("utf-8")


def write_text(path, text):
    path.write_bytes(text.encode("utf-8"))


def find_versions(root, texts=None):
    """List of (rule, [versions found]) for every rule. `texts` overrides the files (path -> text)."""
    result = []
    for rule in RULES:
        path = root / rule.path
        if texts is not None and rule.path in texts:
            text = texts[rule.path]
        elif path.exists():
            text = read_text(path)
        else:
            text = None
        if text is None:
            if rule.optional:
                continue
            raise BumpError("%s is missing" % rule.path)
        result.append((rule, [m.group("v") for m in rule.pattern.finditer(text)]))
    return result


def current_version(root):
    found = dict((rule.path, versions) for rule, versions in find_versions(root) if rule.path == "Cargo.toml")
    versions = found.get("Cargo.toml", [])
    if len(versions) != 1:
        raise BumpError("could not read the version from Cargo.toml")
    return versions[0]


def problems(root, expected=None, texts=None):
    """Messages about every place that does not have `expected` (default: the version of Cargo.toml)."""
    if expected is None:
        expected = current_version(root)
    found = []
    for rule, versions in find_versions(root, texts):
        if rule.count and len(versions) != rule.count:
            found.append("%s: expected %d place(s) with a version (%s), found %d"
                         % (rule.path, rule.count, rule.pattern.pattern[:40], len(versions)))
        for v in versions:
            if v != expected:
                found.append("%s has version %s, expected %s" % (rule.path, v, expected))
    return found


def replace_group(rule, text, version):
    """Text with the version of `rule` replaced; also the number of replacements."""
    def sub(match):
        whole = match.group(0)
        start = match.start("v") - match.start(0)
        end = match.end("v") - match.start(0)
        return whole[:start] + version + whole[end:]
    return rule.pattern.subn(sub, text)


def rpm_changelog_entry(text, version, today):
    """The spec text with a changelog entry for `version`, unless there already is one."""
    if re.search(r"^\* .* - %s-[0-9]+\s*$" % re.escape(version), text, re.M):
        return text
    previous = re.search(r"^\* \w{3} \w{3} \d{2} \d{4} (?P<who>.+?) - [0-9][^\s]*\s*$", text, re.M)
    if not previous:
        raise BumpError("packaging/src/rpm/xepay.spec has no changelog entry to copy the maintainer from")
    marker = "%changelog\n"
    if marker not in text:
        raise BumpError("packaging/src/rpm/xepay.spec has no %changelog section")
    line = "* %s %s %02d %d %s - %s-1\n- Package release %s\n\n" % (
        DAYS[today.weekday()], MONTHS[today.month - 1], today.day, today.year,
        previous.group("who"), version, version)
    return text.replace(marker, marker + line, 1)


def previous_release_label(root, version):
    """The previous release in docs/release-history/ ('0.1.1'), for the template."""
    best = None
    for path in (root / "docs" / "release-history").glob("release-v*.md"):
        m = re.match(r"release-v(\d+\.\d+\.\d+)\.md$", path.name)
        if m and as_tuple(m.group(1)) < as_tuple(version):
            if best is None or as_tuple(m.group(1)) > as_tuple(best):
                best = m.group(1)
    return best or "the previous version"


def bump(root, version, dry_run=False, allow_downgrade=False, write_note=True, today=None):
    """Change the version everywhere. Returns a list of report lines."""
    if not SEMVER.match(version):
        raise BumpError("'%s' is not a version of the form MAJOR.MINOR.PATCH" % version)
    today = today or datetime.date.today()
    old = current_version(root)
    if not SEMVER.match(old):
        raise BumpError("the current version '%s' is not of the form MAJOR.MINOR.PATCH" % old)
    if version == old:
        raise BumpError("the version is already %s" % version)
    if as_tuple(version) < as_tuple(old) and not allow_downgrade:
        raise BumpError("%s is lower than the current version %s (use --allow-downgrade to go back)" % (version, old))

    # Everything must be consistent BEFORE: a half changed tree is not made worse.
    before = problems(root, old)
    if before:
        raise BumpError("the version is not the same everywhere right now, fix this first:\n  " + "\n  ".join(before))

    # Compute every new text in memory.
    new_texts = {}
    report = []
    for rule in RULES:
        path = root / rule.path
        if not path.exists():
            if rule.optional:
                continue
            raise BumpError("%s is missing" % rule.path)
        text = new_texts.get(rule.path)
        if text is None:
            text = read_text(path)
        text, changed = replace_group(rule, text, version)
        if rule.count and changed != rule.count:
            raise BumpError("%s: changed %d place(s), expected %d" % (rule.path, changed, rule.count))
        new_texts[rule.path] = text
        if changed:
            report.append("%s: %d place(s) %s -> %s" % (rule.path, changed, old, version))
    spec_path = "packaging/src/rpm/xepay.spec"
    with_entry = rpm_changelog_entry(new_texts[spec_path], version, today)
    if with_entry != new_texts[spec_path]:
        report.append("%s: changelog entry for %s" % (spec_path, version))
    new_texts[spec_path] = with_entry
    # The manual pages carry the month of the release.
    month = "%s %d" % (FULL_MONTHS[today.month - 1], today.year)
    for man in MAN_PAGES:
        dated, n = MAN_DATE.subn(lambda m: m.group(1) + month + m.group(2), new_texts[man])
        if n != 1:
            raise BumpError("%s: the .TH line has no date to update" % man)
        new_texts[man] = dated

    note_path = root / "docs" / "release-history" / ("release-v%s.md" % version)
    note_text = None
    if write_note and not note_path.exists():
        note_text = RELEASE_NOTE_TEMPLATE.format(version=version, previous=previous_release_label(root, version))
        report.append("%s: created from the template (fill in the TODO lines)" % note_path.relative_to(root).as_posix())

    # The new texts must be consistent with the new version before anything is written.
    after = problems(root, version, texts=new_texts)
    if after:
        raise BumpError("internal check failed, nothing was written:\n  " + "\n  ".join(after))

    if dry_run:
        return ["(dry run, nothing written)"] + report

    originals = {}
    try:
        for rel_path, text in new_texts.items():
            path = root / rel_path
            if read_text(path) != text:
                originals[rel_path] = path.read_bytes()
                write_text(path, text)
        if note_text is not None:
            note_path.parent.mkdir(parents=True, exist_ok=True)
            write_text(note_path, note_text)
        final = problems(root, version)
        if final:
            raise BumpError("check after writing failed:\n  " + "\n  ".join(final))
    except Exception:
        for rel_path, data in originals.items():
            (root / rel_path).write_bytes(data)
        if note_text is not None and note_path.exists():
            note_path.unlink()
        raise
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description="Change or check the XEPAY version everywhere.")
    parser.add_argument("version", nargs="?", help="new version, MAJOR.MINOR.PATCH")
    parser.add_argument("--check", action="store_true", help="only check that every place has the same version")
    parser.add_argument("--dry-run", action="store_true", help="show the changes, write nothing")
    parser.add_argument("--allow-downgrade", action="store_true", help="allow a lower version")
    parser.add_argument("--no-release-note", action="store_true", help="do not create docs/release-history/release-v<version>.md")
    parser.add_argument("--root", default=str(Path(__file__).resolve().parent.parent.parent), help="repository root")
    args = parser.parse_args(argv)
    root = Path(args.root)

    try:
        if args.check:
            if args.version:
                parser.error("--check takes no version")
            found = problems(root)
            if found:
                print("The version is not the same everywhere:", file=sys.stderr)
                for line in found:
                    print("  " + line, file=sys.stderr)
                return 1
            print("version %s is the same in all %d places" % (
                current_version(root), sum(len(v) for _, v in find_versions(root))))
            return 0
        if not args.version:
            parser.error("give the new version, or use --check")
        for line in bump(root, args.version, args.dry_run, args.allow_downgrade, not args.no_release_note):
            print(line)
        if not args.dry_run:
            print("version is now %s. Next: fill in docs/release-history/release-v%s.md, review with git diff, "
                  "then commit." % (args.version, args.version))
        return 0
    except BumpError as error:
        print("error: %s" % error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
