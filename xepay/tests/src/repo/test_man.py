# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Checks of the manual pages (man/) and the shell completions (contrib/completions/).

The command lists, the options and the configuration keys are compared with the Rust source,
so a new command that is not written down here fails a test. The bash completions are run
in a real bash with simulated COMP_WORDS. zsh and fish are not installed in every
environment: their files are only checked as text (and run through the shell when it exists).
"""

import re
import shutil
import subprocess
import unittest

from tests.src.repo.common import ROOT, read, exists

MAN_PAGES = {
    "man/src/xepay.1": ("XEPAY", "1"),
    "man/src/xepayd.1": ("XEPAYD", "1"),
    "man/src/xepay-miner.1": ("XEPAY-MINER", "1"),
    "man/src/xepay-genesis.1": ("XEPAY-GENESIS", "1"),
    "man/src/xepay.conf.5": ("XEPAY.CONF", "5"),
}

COMPLETIONS = [
    "contrib/completions/bash/xepay",
    "contrib/completions/bash/xepayd",
    "contrib/completions/zsh/_xepay",
    "contrib/completions/zsh/_xepayd",
    "contrib/completions/fish/xepay.fish",
    "contrib/completions/fish/xepayd.fish",
]

# Commands that exist in the match of cmd/src/xepay.rs but are not real yet.
NOT_IMPLEMENTED = {"connect"}


def cli_commands():
    """The command names of the `match args[1]` in cmd/src/xepay.rs."""
    src = read("cmd/src/xepay.rs")
    body = src[src.index("fn main"):]
    body = body[: body.index("fn print_help")] if "fn print_help" in body else body
    names = set()
    for arms in re.findall(r'^        ((?:"[a-z0-9]+"(?: \| )?)+) =>', body, re.M):
        names.update(re.findall(r'"([a-z0-9]+)"', arms))
    return names - NOT_IMPLEMENTED


def config_keys():
    """The keys of `apply_key` in node/src/config.rs."""
    src = read("node/src/config.rs")
    start = src.index("pub fn apply_key")
    end = src.index("_ => {}", start)
    return set(re.findall(r'^            "([a-z]+)" =>', src[start:end], re.M))


def xepayd_options():
    """Option names printed by the help text of xepayd (without the leading dash)."""
    src = read("cmd/src/xepayd.rs")
    help_text = src[src.index('println!("Usage: xepayd'):]
    help_text = help_text[: help_text.index("return;")]
    return set(re.findall(r'println!\(\s*"  -([a-z?]+)', help_text))


def man_text(rel):
    return read(rel)


def bash_complete(path, func, words, cword, cwd=None):
    """Run a bash completion function and return COMPREPLY as a list."""
    script = (
        'source "$1"; shift; fn=$1; shift; cw=$1; shift\n'
        'COMP_WORDS=("$@"); COMP_CWORD=$cw\n'
        '$fn\n'
        'printf "%s\\n" "${COMPREPLY[@]}"\n'
    )
    out = subprocess.run(
        ["bash", "-c", script, "bash", str(ROOT / path), func, str(cword)] + list(words),
        capture_output=True, text=True, timeout=20, cwd=cwd or str(ROOT),
    )
    assert out.returncode == 0, out.stderr
    assert out.stderr == "", out.stderr
    return [line for line in out.stdout.split("\n") if line != ""]


class ManPageFiles(unittest.TestCase):
    def test_all_pages_exist_and_have_a_header(self):
        for rel, (title, section) in MAN_PAGES.items():
            with self.subTest(rel=rel):
                self.assertTrue(exists(rel))
                text = man_text(rel)
                self.assertIn("Distributed under the Apache License", "\n".join(text.splitlines()[:5]))
                m = re.search(r'^\.TH (\S+) (\d) "([A-Z][a-z]+ \d{4})" "xepay (\d+\.\d+\.\d+)" "XEPAY Manual"$',
                              text, re.M)
                self.assertIsNotNone(m, "bad .TH line")
                self.assertEqual((m.group(1), m.group(2)), (title, section))

    def test_version_in_pages_matches_cargo(self):
        cargo = re.search(r'^version = "([^"]+)"', read("Cargo.toml"), re.M).group(1)
        for rel in MAN_PAGES:
            with self.subTest(rel=rel):
                self.assertIn('"xepay %s"' % cargo, man_text(rel))

    def test_required_sections(self):
        for rel in MAN_PAGES:
            text = man_text(rel)
            for section in ("NAME", "DESCRIPTION", "SEE ALSO", "AUTHOR"):
                with self.subTest(rel=rel, section=section):
                    self.assertRegex(text, r"(?m)^\.SH %s$" % section)

    def test_name_line_is_one_line_with_a_dash(self):
        for rel in MAN_PAGES:
            with self.subTest(rel=rel):
                text = man_text(rel)
                after = text.split(".SH NAME\n", 1)[1].split("\n", 1)[0]
                self.assertIn(" \\- ", after)

    def test_roff_is_well_formed(self):
        for rel in MAN_PAGES:
            with self.subTest(rel=rel):
                depth_rs = 0
                nofill = False
                for no, line in enumerate(man_text(rel).splitlines(), 1):
                    where = "%s:%d" % (rel, no)
                    if line.startswith(".RS"):
                        depth_rs += 1
                    elif line.startswith(".RE"):
                        depth_rs -= 1
                        self.assertGreaterEqual(depth_rs, 0, where)
                    elif line == ".nf":
                        self.assertFalse(nofill, where + ": .nf inside .nf")
                        nofill = True
                    elif line == ".fi":
                        self.assertTrue(nofill, where + ": .fi without .nf")
                        nofill = False
                    # text lines must not start with a control character by accident
                    if not line.startswith((".", "\\")) and line.startswith("'"):
                        self.fail(where + ": text line starts with an apostrophe")
                    # a bare hyphen in a command or option name must be written as \-
                    if re.search(r"(?<![\\\w])-(?:testnet|regtest|datadir|conf|pid|rpc|daemon|reindex)", line):
                        self.fail(where + ": option written with a plain hyphen: " + line)
                    self.assertNotIn("\t", line, where)
                    self.assertEqual(line, line.rstrip(), where + ": trailing space")
                    # only the portable macros
                    m = re.match(r"^\.([A-Za-z]+)", line)
                    if m:
                        self.assertIn(m.group(1), {
                            "TH", "SH", "SS", "TP", "IP", "PP", "B", "I", "BR", "BI", "IR", "RS",
                            "RE", "nf", "fi", "br", "RB", "IB", "RI",
                        }, where + ": macro not in the portable set")
                self.assertEqual(depth_rs, 0, rel + ": .RS without .RE")
                self.assertFalse(nofill, rel + ": .nf without .fi")

    def test_font_escapes_are_closed(self):
        for rel in MAN_PAGES:
            with self.subTest(rel=rel):
                for no, line in enumerate(man_text(rel).splitlines(), 1):
                    opens = len(re.findall(r"\\f[BI]", line))
                    closes = len(re.findall(r"\\f[RP]", line))
                    # \fB..\fR pairs; a line may also end with the font still open only
                    # when it is a .B/.I/.BI macro (those reset the font themselves)
                    if not line.startswith("."):
                        self.assertEqual(opens, closes, "%s:%d: %s" % (rel, no, line))

    def test_no_long_lines_in_examples(self):
        for rel in MAN_PAGES:
            text = man_text(rel)
            for block in re.findall(r"\.nf\n(.*?)\n\.fi", text, re.S):
                for line in block.splitlines():
                    self.assertLessEqual(len(line), 70, rel + ": " + line)

    def test_no_other_coin_names(self):
        from tests.src.repo.test_security import FORBIDDEN_WORDS  # the list lives in one place
        for rel in list(MAN_PAGES) + COMPLETIONS:
            with self.subTest(rel=rel):
                for no, line in enumerate(read(rel).splitlines(), 1):
                    self.assertIsNone(FORBIDDEN_WORDS.search(line), "%s:%d" % (rel, no))


@unittest.skipUnless(shutil.which("mandoc"), "mandoc is not installed")
class ManPageLint(unittest.TestCase):
    def test_mandoc_lint(self):
        for rel in MAN_PAGES:
            with self.subTest(rel=rel):
                out = subprocess.run(["mandoc", "-T", "lint", "-W", "base", str(ROOT / rel)],
                                     capture_output=True, text=True)
                self.assertEqual(out.stdout + out.stderr, "", "mandoc found problems")

    def test_mandoc_renders_every_command(self):
        text = subprocess.run(["mandoc", "-T", "utf8", str(ROOT / "man/src/xepay.1")],
                              capture_output=True, text=True).stdout
        for name in cli_commands():
            self.assertIn(name, text)


@unittest.skipUnless(shutil.which("groff"), "groff is not installed")
class ManPageGroff(unittest.TestCase):
    def test_groff_has_no_warnings(self):
        for rel in MAN_PAGES:
            with self.subTest(rel=rel):
                out = subprocess.run(["groff", "-man", "-ww", "-z", str(ROOT / rel)],
                                     capture_output=True, text=True)
                self.assertEqual(out.stderr, "", "groff warnings")


class Packaging(unittest.TestCase):
    def test_deb_script_installs_every_page_and_completion(self):
        deb = read("packaging/src/deb/build-deb.sh")
        for page in ("xepay.1", "xepayd.1", "xepay-miner.1", "xepay-genesis.1", "xepay.conf.5"):
            self.assertIn(page, deb)
        for rel in COMPLETIONS:
            name = rel.rsplit("/", 1)[1]
            base = name.replace(".fish", "").lstrip("_")
            self.assertIn(base, deb)
        for where in ("bash-completion/completions", "zsh/vendor-completions", "fish/vendor_completions.d"):
            self.assertIn(where, deb)

    def test_rpm_spec_sources_and_files_agree(self):
        spec = read("packaging/src/rpm/xepay.spec")
        sources = dict(re.findall(r"^Source(\d+):\s+(\S+)$", spec, re.M))
        numbers = sorted(int(n) for n in sources)
        self.assertEqual(numbers, list(range(0, 15)), "Source numbers must be 0..14 without a gap")
        for n in range(4, 15):
            self.assertIn("%%{SOURCE%d}" % n, spec, "Source%d is never used" % n)
        for page in ("xepay.1", "xepayd.1", "xepay-miner.1", "xepay-genesis.1", "xepay.conf.5"):
            self.assertIn(page, sources.values())
        files = spec[spec.index("%files"):spec.index("%changelog")]
        for name in ("xepay.1", "xepayd.1", "xepay-miner.1", "xepay-genesis.1", "xepay.conf.5",
                     "completions/xepay", "completions/xepayd", "_xepay", "_xepayd",
                     "xepay.fish", "xepayd.fish"):
            self.assertIn(name, files)

    def test_bump_version_covers_every_page(self):
        script = read("scripts/src/bump-version.py")
        for page in MAN_PAGES:
            self.assertIn('"%s"' % page, script)

    def test_dockerignore_leaves_the_build_context_small(self):
        ignore = read(".dockerignore").split()
        for folder in ("man/", "clients/", "scripts/", "test-vectors/"):
            self.assertIn(folder, ignore)


class ManPageContent(unittest.TestCase):
    def test_every_cli_command_is_documented(self):
        text = man_text("man/src/xepay.1")
        documented = set(re.findall(r"^\.B ([a-z0-9]+)$", text, re.M))
        documented |= set(re.findall(r"^\\fB([a-z0-9]+)\\fR", text, re.M))
        commands = cli_commands()
        self.assertGreater(len(commands), 40)
        self.assertEqual(sorted(commands - documented), [], "commands missing in man/src/xepay.1")
        extra = documented - commands - {"xepay", "rpcuser", "rpcpassword", "sendall"}
        self.assertEqual(sorted(extra), [], "unknown names in man/src/xepay.1")

    def test_xepayd_options_are_documented(self):
        text = man_text("man/src/xepayd.1")
        options = xepayd_options()
        self.assertGreater(len(options), 8)
        for opt in sorted(options):
            with self.subTest(option=opt):
                # in the page an option is written \-name
                self.assertIn("\\-" + opt, text)

    def test_config_keys_are_documented(self):
        text = man_text("man/src/xepay.conf.5")
        keys = config_keys()
        self.assertGreaterEqual(len(keys), 12)
        for key in sorted(keys):
            with self.subTest(key=key):
                self.assertRegex(text, r"(?m)\\fB%s\\fR|^\.B %s$" % (key, key), "key not documented")

    def test_config_keys_are_in_the_example_file(self):
        example = read("contrib/xepay.conf.example")
        text = man_text("man/src/xepay.conf.5")
        for key in config_keys() - {"protocolversion"}:
            with self.subTest(key=key):
                self.assertRegex(example, r"(?m)^#?%s=" % key)
        self.assertIn("protocolversion", text)

    def test_default_ports_in_pages_match_the_code(self):
        spec = read("consensus/src/spec.rs")
        ports = set()
        for rel in ("man/src/xepayd.1", "man/src/xepay.conf.5", "man/src/xepay.1"):
            for line in man_text(rel).splitlines():
                if re.search(r"(?i)\bport\b|default", line):
                    ports.update(re.findall(r"\b(\d{4,5})\b", line))
        # numbers on such lines that are not ports
        ports -= {"1000", "1024", "2026", "20000", "86400"}
        self.assertGreaterEqual(len(ports), 6, ports)
        for port in sorted(ports):
            with self.subTest(port=port):
                self.assertIn(port, spec)
        for port in ("7554", "12254", "18443", "7555", "12255", "18444"):
            self.assertIn(port, "".join(man_text(r) for r in MAN_PAGES))

    def test_exit_status_of_the_client_is_honest(self):
        # call_and_print never sets an exit code: the page must say so
        text = man_text("man/src/xepay.1")
        self.assertIn("The exit status is 0 also when the node answers with an error", text)
        rpc = read("rpc/src/rpc.rs")
        body = rpc[rpc.index("pub fn call_and_print"):]
        body = body[: body.index("\n}\n")]
        self.assertNotIn("process::exit", body)

    def test_datadir_paths_match_the_code(self):
        text = man_text("man/src/xepay.1")
        datadir = read("node/src/datadir.rs")
        self.assertIn("Library/Application Support/Xepay", text)
        self.assertIn("Library", datadir)
        self.assertIn("%APPDATA%", text)
        self.assertIn("Xepay", datadir)

    def test_environment_variables_exist_in_the_code(self):
        sources = "".join(read(p) for p in (
            "node/src/datadir.rs", "storage/src/mod.rs", "storage/src/kv/mod.rs", "consensus/src/spec.rs", "cmd/src/xepay-miner.rs"))
        for rel in MAN_PAGES:
            for var in re.findall(r"\\fB(X[A-Z_]+)\\fR|^\.B (X[A-Z_]+)$", man_text(rel), re.M):
                name = var[0] or var[1]
                with self.subTest(rel=rel, var=name):
                    self.assertIn(name, sources)

    def test_miner_page_describes_the_real_behavior(self):
        miner = read("cmd/src/xepay-miner.rs")
        self.assertIn("XEPC_MINE_FOR", miner)
        text = man_text("man/src/xepay-miner.1")
        self.assertIn("XEPC_MINE_FOR", text)
        # the miner reads no command line options, so the page must not promise any
        self.assertNotIn("std::env::args", miner)
        self.assertIn("no command line options", text)

    def test_genesis_options(self):
        src = read("cmd/src/xepay-genesis.rs")
        text = man_text("man/src/xepay-genesis.1")
        for opt in re.findall(r'"-([a-z]+)"', src):
            with self.subTest(option=opt):
                self.assertIn("\\-" + opt, text)


class Completions(unittest.TestCase):
    def test_files_exist_and_are_not_empty(self):
        for rel in COMPLETIONS:
            with self.subTest(rel=rel):
                self.assertTrue(exists(rel))
                self.assertGreater(len(read(rel)), 200)
                self.assertIn("Distributed under the Apache License", read(rel))

    def test_all_command_lists_equal_the_source(self):
        commands = cli_commands()
        bash = read("contrib/completions/bash/xepay")
        words = re.search(r'_xepay_commands="(.*?)"', bash, re.S).group(1).replace("\\\n", " ").split()
        zsh = read("contrib/completions/zsh/_xepay")
        block = zsh[zsh.index("commands=(") : zsh.index("options=(")]
        zsh_words = re.findall(r"^  '([a-z0-9]+):", block, re.M)
        fish = read("contrib/completions/fish/xepay.fish")
        fish_words = re.findall(r"-n __xepay_needs_command -a ([a-z0-9]+) ", fish)
        for name, found in (("bash", words), ("zsh", zsh_words), ("fish", fish_words)):
            with self.subTest(shell=name):
                self.assertEqual(len(found), len(set(found)), "duplicate command")
                self.assertEqual(sorted(commands - set(found)), [], "missing")
                self.assertEqual(sorted(set(found) - commands), [], "unknown")

    def test_option_lists_equal_between_shells(self):
        value_options = {"datadir", "conf", "pid", "rpcport", "rpcbind", "rpcuser", "rpcpassword",
                         "rpcmaxconnections", "port", "bind", "listen", "addnode", "bootstrap",
                         "miningaddress"}
        for rel in ("contrib/completions/bash/xepay", "contrib/completions/bash/xepayd",
                    "contrib/completions/zsh/_xepay", "contrib/completions/zsh/_xepayd",
                    "contrib/completions/fish/xepay.fish", "contrib/completions/fish/xepayd.fish"):
            text = read(rel)
            for opt in sorted(value_options):
                with self.subTest(rel=rel, option=opt):
                    self.assertRegex(text, r"(?:-|-o )%s=" % opt)

    def test_xepayd_options_in_completions_match_help(self):
        options = xepayd_options()
        # the help prints "-help" and "-version"; the short forms are not offered
        flags = options & {"testnet", "regtest", "daemon", "printtoconsole", "reindex", "version", "help"}
        for rel in ("contrib/completions/bash/xepayd", "contrib/completions/zsh/_xepayd",
                    "contrib/completions/fish/xepayd.fish"):
            text = read(rel)
            for flag in sorted(flags):
                with self.subTest(rel=rel, flag=flag):
                    self.assertRegex(text, r"-o %s\b|-%s\b|-%s\[" % (flag, flag, flag))

    def test_options_exist_in_the_code(self):
        cli = read("node/src/config.rs") + read("node/src/datadir.rs") + read("cmd/src/xepayd.rs")
        for rel in COMPLETIONS:
            for opt in set(re.findall(r"-(?:o )?([a-z]+)=", read(rel))):
                with self.subTest(rel=rel, option=opt):
                    self.assertIn('"%s"' % opt, cli)

    @unittest.skipUnless(shutil.which("bash"), "bash is not installed")
    def test_bash_syntax(self):
        for rel in ("contrib/completions/bash/xepay", "contrib/completions/bash/xepayd"):
            with self.subTest(rel=rel):
                out = subprocess.run(["bash", "-n", str(ROOT / rel)], capture_output=True, text=True)
                self.assertEqual(out.returncode, 0, out.stderr)

    @unittest.skipUnless(shutil.which("zsh"), "zsh is not installed")
    def test_zsh_syntax(self):
        for rel in ("contrib/completions/zsh/_xepay", "contrib/completions/zsh/_xepayd"):
            with self.subTest(rel=rel):
                out = subprocess.run(["zsh", "-n", str(ROOT / rel)], capture_output=True, text=True)
                self.assertEqual(out.returncode, 0, out.stderr)

    @unittest.skipUnless(shutil.which("fish"), "fish is not installed")
    def test_fish_syntax(self):
        for rel in ("contrib/completions/fish/xepay.fish", "contrib/completions/fish/xepayd.fish"):
            with self.subTest(rel=rel):
                out = subprocess.run(["fish", "--no-execute", str(ROOT / rel)], capture_output=True, text=True)
                self.assertEqual(out.returncode, 0, out.stderr)

    def test_zsh_has_compdef_header_and_fish_does_not_use_bash(self):
        self.assertTrue(read("contrib/completions/zsh/_xepay").startswith("#compdef xepay\n"))
        self.assertTrue(read("contrib/completions/zsh/_xepayd").startswith("#compdef xepayd\n"))
        for rel in ("contrib/completions/fish/xepay.fish", "contrib/completions/fish/xepayd.fish"):
            self.assertNotIn("COMPREPLY", read(rel))

    def test_zsh_and_fish_quotes_are_balanced(self):
        for rel in COMPLETIONS[2:]:
            with self.subTest(rel=rel):
                for no, line in enumerate(read(rel).splitlines(), 1):
                    if line.lstrip().startswith("#"):
                        continue
                    self.assertEqual(line.count("'") % 2, 0, "%s:%d: %s" % (rel, no, line))


@unittest.skipUnless(shutil.which("bash"), "bash is not installed")
class BashBehavior(unittest.TestCase):
    X = "contrib/completions/bash/xepay"
    D = "contrib/completions/bash/xepayd"

    def cx(self, words, cword):
        return bash_complete(self.X, "_xepay", words, cword)

    def cd(self, words, cword):
        return bash_complete(self.D, "_xepayd", words, cword)

    def test_commands_by_prefix(self):
        self.assertEqual(sorted(self.cx(["xepay", "getblock"], 1)),
                         ["getblock", "getblockchaininfo", "getblockcount", "getblockhash",
                          "getblockheader", "getblocktemplate"])
        self.assertEqual(self.cx(["xepay", "walletl"], 1), ["walletlock"])
        self.assertEqual(self.cx(["xepay", "zzz"], 1), [])

    def test_empty_word_offers_every_command(self):
        self.assertEqual(sorted(self.cx(["xepay", ""], 1)), sorted(cli_commands()))

    def test_connect_is_not_offered(self):
        self.assertNotIn("connect", self.cx(["xepay", "conn"], 1))
        self.assertNotIn("connect", self.cx(["xepay", ""], 1))

    def test_global_option_before_the_command(self):
        got = self.cx(["xepay", "-testnet", "getbal"], 2)
        self.assertEqual(got, ["getbalance"])
        got = self.cx(["xepay", "-regtest", "-testnet", "getbal"], 3)
        self.assertEqual(got, ["getbalance"])

    def test_option_with_value_before_the_command(self):
        # bash splits "-rpcport=7554" into three words
        self.assertEqual(self.cx(["xepay", "-rpcport", "=", "7554", "getbal"], 4), ["getbalance"])
        self.assertEqual(sorted(self.cx(["xepay", "-rpcport", "=", "7554", ""], 4)), sorted(cli_commands()))

    def test_options_by_prefix(self):
        self.assertEqual(self.cx(["xepay", "-te"], 1), ["-testnet"])
        self.assertEqual(sorted(self.cx(["xepay", "-rpcp"], 1)), ["-rpcpassword=", "-rpcport="])
        self.assertEqual(self.cx(["xepay", "-datad"], 1), ["-datadir="])

    def test_option_after_the_command(self):
        self.assertEqual(self.cx(["xepay", "getinfo", "-regt"], 2), ["-regtest"])

    def test_addnode_action(self):
        self.assertEqual(self.cx(["xepay", "addnode", "1.2.3.4", ""], 3), ["add", "remove", "onetry"])
        self.assertEqual(self.cx(["xepay", "addnode", "1.2.3.4", "re"], 3), ["remove"])
        self.assertEqual(self.cx(["xepay", "getaddnode", "1.2.3.4", "o"], 3), ["onetry"])
        # the node itself (first argument) has no suggestion, and neither has a third argument
        self.assertEqual(self.cx(["xepay", "addnode", ""], 2), [])
        self.assertEqual(self.cx(["xepay", "addnode", "1.2.3.4", "add", ""], 4), [])
        self.assertEqual(self.cx(["xepay", "-testnet", "addnode", "1.2.3.4", ""], 4),
                         ["add", "remove", "onetry"])

    def test_sendtoaddress_sendall(self):
        self.assertEqual(self.cx(["xepay", "sendtoaddress", "s"], 2), ["sendall"])
        self.assertEqual(self.cx(["xepay", "sendtoaddress", "1", "s"], 3), [])

    def test_no_suggestions_for_other_commands(self):
        self.assertEqual(self.cx(["xepay", "getbalance", ""], 2), [])
        self.assertEqual(self.cx(["xepay", "help", ""], 2), [])

    def test_directory_and_file_values(self):
        import tempfile, os
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, "datadir_a"))
            open(os.path.join(tmp, "file_a.json"), "w").close()
            got = bash_complete(self.X, "_xepay", ["xepay", "-datadir", "=", "datadir"], 3, cwd=tmp)
            self.assertEqual(got, ["datadir_a"])
            got = bash_complete(self.X, "_xepay", ["xepay", "-datadir", "=", "file"], 3, cwd=tmp)
            self.assertEqual(got, [], "a file must not be offered for -datadir")
            got = bash_complete(self.X, "_xepay", ["xepay", "-conf", "=", "file"], 3, cwd=tmp)
            self.assertEqual(got, ["file_a.json"])
            got = bash_complete(self.X, "_xepay", ["xepay", "submitblock", "file"], 2, cwd=tmp)
            self.assertEqual(got, ["file_a.json"])
            got = bash_complete(self.X, "_xepay", ["xepay", "backupwallet", "file"], 2, cwd=tmp)
            self.assertEqual(got, ["file_a.json"])

    def test_cursor_right_after_equal_sign(self):
        import tempfile, os
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, "only_dir"))
            open(os.path.join(tmp, "only_file"), "w").close()
            got = bash_complete(self.X, "_xepay", ["xepay", "-datadir", "="], 2, cwd=tmp)
            self.assertEqual(got, ["only_dir"])
            self.assertEqual(self.cx(["xepay", "-rpcport", "="], 2), [])

    def test_names_with_spaces_stay_whole(self):
        import tempfile, os
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, "my data"))
            got = bash_complete(self.X, "_xepay", ["xepay", "-datadir", "=", "my"], 3, cwd=tmp)
            self.assertEqual(got, ["my data"])

    def test_xepayd_options(self):
        self.assertEqual(self.cd(["xepayd", "-dae"], 1), ["-daemon"])
        self.assertEqual(sorted(self.cd(["xepayd", "-re"], 1)), ["-regtest", "-reindex"])
        self.assertEqual(self.cd(["xepayd", "-bootst"], 1), ["-bootstrap="])
        self.assertIn("-testnet", self.cd(["xepayd", ""], 1))
        self.assertEqual(self.cd(["xepayd", "-rpcport", "=", "75"], 3), [])
        self.assertEqual(self.cd(["xepayd", "-daemon", "-dat"], 2), ["-datadir="])

    def test_no_output_on_stderr_and_no_global_leaks(self):
        # sourcing must not define other things than the functions and variables of the script
        script = 'before=$(compgen -A function | sort); source "$1"; after=$(compgen -A function | sort); comm -13 <(echo "$before") <(echo "$after")'
        out = subprocess.run(["bash", "-c", script, "bash", str(ROOT / self.X)],
                             capture_output=True, text=True)
        names = set(out.stdout.split())
        self.assertTrue(names <= {"_xepay", "_xepay_complete_files", "_xepay_complete_dirs"}, names)
        self.assertEqual(out.stderr, "")

    def test_works_with_set_u_and_posix_unfriendly_shells_off(self):
        # a user may run "set -u" in the interactive shell
        script = ('set -u; source "$1"; COMP_WORDS=(xepay getb); COMP_CWORD=1; _xepay; '
                  'printf "%s\\n" "${COMPREPLY[@]}"')
        out = subprocess.run(["bash", "-c", script, "bash", str(ROOT / self.X)],
                             capture_output=True, text=True)
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertIn("getbalance", out.stdout.split())


if __name__ == "__main__":
    unittest.main()
