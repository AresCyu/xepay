# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Guards on the quality of the Rust tests themselves (nothing is compiled here).

A test that passes for the wrong reason is worse than no test. These checks keep the integration
tests strict:

* no ignored tests, no `assert!(true)`, no `#[should_panic]` without `expected = ...`;
* no `assert!` on a value that is known at compile time (clippy refuses it with `-D warnings`;
  write `const _: () = assert!(...);` instead);
* every test file is registered in `tests/src/integration/mod.rs`, and every test asserts something;
* a bare `assert!(x.is_err())` or `assert!(x.is_ok())` is a ratchet: the number of them may only
  go down. Check the error code or the message (`assert_eq!(err.code, "E031")`,
  `assert!(err.contains("..."))`) or compare with `Ok(())`, so that the test fails when the code
  refuses for another reason.
"""

import os
import re
import unittest

from tests.src.repo.common import ROOT

TESTS = ROOT / "tests" / "src" / "integration"

# Upper limits of the ratchet. Lower them when you tighten a test; never raise them.
BARE_IS_ERR_LIMIT = 50
BARE_IS_OK_LIMIT = 53

# Tests that assert nothing on purpose.
NO_ASSERT_ALLOWED = {
    # a destructuring that stops compiling when a field is added to GenesisParams
    "genesis_params_list_has_no_rule_parameter",
    # "must not panic" tests: the call itself is the check
    "malformed_payloads_return_errors_and_never_panic",
}

CONSTANTS_IGNORED = {
    "as", "usize", "u8", "u16", "u32", "u64", "u128", "i64", "true", "false",
    "u8::MAX", "u16::MAX", "u32::MAX", "u64::MAX", "u128::MAX", "usize::MAX",
}


def rust_files(*roots):
    for root in roots:
        for base, dirs, files in os.walk(root):
            dirs[:] = [d for d in dirs if d not in ("target", ".git", "__pycache__")]
            for name in files:
                if name.endswith(".rs"):
                    yield os.path.join(base, name)


def integration_files():
    return [p for p in rust_files(TESTS)]


def test_functions(source):
    """Yield (name, text of the whole function) for every #[test] function."""
    pattern = re.compile(
        r"#\[test\][^\n]*\n(?:\s*#\[[^\n]*\]\n)*\s*fn\s+(\w+)\s*\(\)[^{]*\{"
    )
    for m in pattern.finditer(source):
        depth, i = 1, m.end()
        while depth and i < len(source):
            depth += (source[i] == "{") - (source[i] == "}")
            i += 1
        yield m.group(1), source[m.start():i]


def count_bare(source, which):
    pattern = re.compile(r"assert!\(\s*[^;{}]*?\.is_%s\(\)" % which)
    return len(pattern.findall(source))


class TestFileTests(unittest.TestCase):
    def test_no_test_is_ignored(self):
        for path in rust_files(ROOT / "tests", ROOT / "core", ROOT / "crypto"):
            text = open(path, encoding="utf-8", errors="replace").read()
            self.assertNotIn("#[ignore", text, path)

    def test_no_assert_true_and_no_blind_should_panic(self):
        for path in integration_files():
            text = open(path, encoding="utf-8").read()
            self.assertNotRegex(text, r"assert!\(\s*true\s*[,)]", path)
            self.assertNotRegex(text, r"assert!\(\s*false\s*\)", path)
            self.assertNotRegex(text, r"#\[should_panic\]", path + ": add expected = \"...\"")

    def test_no_assert_on_a_constant(self):
        offenders = []
        for path in rust_files(ROOT / "tests", ROOT / "node", ROOT / "chain", ROOT / "p2p", ROOT / "storage"):
            for number, line in enumerate(open(path, encoding="utf-8", errors="replace"), 1):
                text = line.strip()
                if not text.startswith("assert!("):
                    continue
                body = re.sub(r'"[^"]*"', "", text[len("assert!("):])
                tokens = [t for t in re.findall(r"[A-Za-z_][A-Za-z0-9_:]*", body) if t not in CONSTANTS_IGNORED]
                if tokens and all(re.fullmatch(r"[A-Z][A-Z0-9_]*(::[A-Z][A-Z0-9_]*)?", t) for t in tokens):
                    offenders.append("%s:%d: %s" % (os.path.relpath(path, ROOT), number, text))
        self.assertEqual(
            offenders, [], "assert! on a constant: use `const _: () = assert!(...);` (clippy -D warnings)"
        )

    def test_every_test_file_is_registered(self):
        registered = set(re.findall(r"^mod (\w+);", (TESTS / "mod.rs").read_text(encoding="utf-8"), re.M))
        for path in TESTS.glob("*.rs"):
            if path.name == "mod.rs":
                continue
            self.assertIn(path.stem, registered, "%s is not in tests/src/integration/mod.rs" % path.name)
        for name in registered:
            self.assertTrue(
                (TESTS / (name + ".rs")).is_file() or (TESTS / name / "mod.rs").is_file(),
                "mod %s has no file" % name,
            )

    def test_every_test_asserts_something(self):
        lazy = []
        for path in integration_files():
            source = open(path, encoding="utf-8").read()
            for name, text in test_functions(source):
                if name in NO_ASSERT_ALLOWED:
                    continue
                if not re.search(r"assert|panic!|expect_err|unwrap_err|should_panic", text):
                    lazy.append("%s::%s" % (os.path.basename(path), name))
        self.assertEqual(lazy, [], "tests without any assertion")

    def test_the_names_of_the_allowed_tests_still_exist(self):
        names = set()
        for path in integration_files():
            names.update(n for n, _ in test_functions(open(path, encoding="utf-8").read()))
        for name in NO_ASSERT_ALLOWED:
            self.assertIn(name, names, "remove %s from NO_ASSERT_ALLOWED" % name)

    def test_every_test_file_has_the_license_header(self):
        for path in integration_files():
            head = open(path, encoding="utf-8").read(200)
            self.assertIn("Copyright (c) 2026 Aldianokto", head, path)


class BareAssertRatchetTests(unittest.TestCase):
    def totals(self):
        errs = oks = 0
        for path in integration_files():
            source = open(path, encoding="utf-8").read()
            errs += count_bare(source, "err")
            oks += count_bare(source, "ok")
        return errs, oks

    def test_bare_is_err_does_not_grow(self):
        errs, _ = self.totals()
        self.assertLessEqual(
            errs,
            BARE_IS_ERR_LIMIT,
            "%d bare `assert!(..is_err())`, the limit is %d: check the error code or the message "
            "instead (and lower BARE_IS_ERR_LIMIT when you remove one)" % (errs, BARE_IS_ERR_LIMIT),
        )

    def test_bare_is_ok_does_not_grow(self):
        _, oks = self.totals()
        self.assertLessEqual(
            oks,
            BARE_IS_OK_LIMIT,
            "%d bare `assert!(..is_ok())`, the limit is %d: compare with `Ok(())` or use "
            "`.expect(\"why\")` so a failure shows the error (and lower BARE_IS_OK_LIMIT)"
            % (oks, BARE_IS_OK_LIMIT),
        )


if __name__ == "__main__":
    unittest.main()
