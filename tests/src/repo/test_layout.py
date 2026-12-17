# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The layout of the repository root: every module file is declared, nothing is left over."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SRC = ROOT
MOD_RE = re.compile(
    r'^\s*(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:pub(?:\([a-z]+\))?\s+)?mod\s+([a-z_0-9]+)\s*;', re.M)
# The main file of each folder, as lib.rs names it. Most folders keep their sources in `src/`;
# `keys/` has none; `version/` is a single file.
MAIN_FILE = {
    "chain": "chain/src/mod.rs",
    "consensus": "consensus/src/mod.rs",
    "keys": "keys/mod.rs",
    "node": "node/src/mod.rs",
    "p2p": "p2p/src/mod.rs",
    "rpc": "rpc/src/rpc.rs",
    "storage": "storage/src/mod.rs",
    "version": "version/version.rs",
    "wallet": "wallet/src/wallet.rs",
}
GROUPS = {"chain", "consensus", "keys", "node", "p2p", "rpc", "storage", "version", "wallet"}


def declared_files(file: Path, seen: set) -> None:
    """Follow `mod x;` declarations (with or without #[path]) and record every file reached."""
    seen.add(file)
    text = file.read_text(encoding="utf-8")
    is_root = file.name in ("mod.rs", "lib.rs")
    base = file.parent if is_root else file.parent / file.stem
    for path_attr, name in MOD_RE.findall(text):
        if path_attr:
            # a #[path] is relative to the folder of the file that declares it
            candidates = (file.parent / path_attr,)
        else:
            candidates = (base / (name + ".rs"), base / name / "mod.rs")
        for candidate in candidates:
            if candidate.exists():
                declared_files(candidate, seen)
                break
        else:
            raise AssertionError("%s declares mod %s but the file is missing" % (file.relative_to(ROOT), name))


class LayoutTests(unittest.TestCase):
    def test_every_module_file_is_declared_and_every_declaration_has_a_file(self):
        seen: set = set()
        declared_files(SRC / "lib.rs", seen)
        found = {p for g in GROUPS for p in (SRC / g).rglob("*.rs")}
        self.assertEqual(sorted(str(p.relative_to(ROOT)) for p in found - seen), [])

    def test_there_is_no_src_folder_and_lib_rs_is_at_the_root(self):
        self.assertFalse((ROOT / "src").exists())
        self.assertTrue((ROOT / "lib.rs").is_file())
        # build.rs is the build script of the optional RocksDB engine.
        self.assertEqual(sorted(p.name for p in ROOT.glob("*.rs")), ["build.rs", "lib.rs"])

    def test_the_domain_folders_exist_and_are_all_declared_in_lib_rs(self):
        lib = (ROOT / "lib.rs").read_text(encoding="utf-8")
        self.assertEqual(set(MAIN_FILE), GROUPS)
        for g in GROUPS:
            self.assertRegex(lib, r"(?m)^pub mod %s;" % g)
            main = ROOT / MAIN_FILE[g]
            self.assertTrue(main.is_file(), g)
            if g != "keys":
                self.assertRegex(lib, r'(?m)^#\[path = "%s"\]\npub mod %s;' % (re.escape(MAIN_FILE[g]), g))
        # the wallet folder names its main file wallet.rs and has several files
        self.assertIn('#[path = "wallet/src/wallet.rs"]', lib)
        self.assertIn('#[path = "rpc/src/rpc.rs"]', lib)
        self.assertFalse((ROOT / "rpc" / "src" / "mod.rs").exists())
        self.assertTrue((ROOT / "crypto" / "src" / "ed25519" / "mod.rs").is_file())
        self.assertFalse((ROOT / "keys" / "ed25519").exists())
        self.assertGreaterEqual(len(list((ROOT / "wallet" / "src").glob("*.rs"))), 4)
        self.assertFalse((ROOT / "wallet" / "src" / "mod.rs").exists())

    def test_the_flat_module_paths_are_still_exported(self):
        lib = (SRC / "lib.rs").read_text(encoding="utf-8")
        uses = " ".join(re.findall(r"(?m)^pub use [^;]+;", lib))
        for name in ("block", "blockchain", "pow", "transaction", "validation", "base58", "bech32",
                     "ed25519", "config", "datadir", "utils"):
            self.assertRegex(uses, r"\b%s\b" % name, name)
        self.assertIn("pub use rpc::auth as rpc_auth;", lib)

    def test_the_crypto_crate_does_not_depend_on_the_node(self):
        for path in (ROOT / "crypto" / "src").rglob("*.rs"):
            text = path.read_text(encoding="utf-8")
            for forbidden in ("crate::blockchain", "crate::consensus", "crate::chain", "xepay::", "spec::current_network"):
                self.assertNotIn(forbidden, text, "%s uses %s" % (path.relative_to(ROOT), forbidden))
        manifest = (ROOT / "crypto" / "Cargo.toml").read_text(encoding="utf-8")
        self.assertNotRegex(manifest, r'(?m)^xepay\s*=')
        self.assertIn("optional = true", manifest.split("[features]")[0])
        full = re.search(r"(?m)^full\s*=\s*\[([^\]]*)\]", manifest).group(1)
        for dep in ("ed25519-dalek", "rand"):
            self.assertIn('"dep:%s"' % dep, full)
        lib = (ROOT / "crypto" / "src" / "lib.rs").read_text(encoding="utf-8")
        for mod in ("base58", "bech32", "ed25519"):
            self.assertRegex(lib, r'#\[cfg\(feature = "full"\)\]\s*pub mod %s;' % mod)
        # the core crate must stay free of external dependencies from xepay-crypto
        core = (ROOT / "core" / "Cargo.toml").read_text(encoding="utf-8")
        self.assertRegex(core, r"xepay-crypto\s*=\s*\{[^}]*default-features\s*=\s*false")

    def test_the_node_keeps_the_network_part_of_the_addresses(self):
        addr = (ROOT / "keys" / "address.rs").read_text(encoding="utf-8")
        for fn in ("address_from_public_key", "verify_legacy_address", "address_from_public_key_bech32",
                   "verify_bech32_address", "address_hash20"):
            self.assertIn("pub fn %s(" % fn, addr)
        self.assertIn("legacy_prefix_byte()", addr)
        self.assertIn("bech32_hrp()", addr)
        lib = (ROOT / "lib.rs").read_text(encoding="utf-8")
        self.assertIn("pub use keys::ed25519;", lib)
        self.assertIn("pub use xepay_crypto::{base58, bech32};", lib)

    def test_only_the_real_crates_have_a_manifest(self):
        # A folder with a `src/` is a folder of the node crate, not a crate of its own: a
        # Cargo.toml there (an empty one, or a copy of another crate's) would only mislead cargo.
        found = sorted(
            m.parent.name for m in ROOT.glob("*/Cargo.toml") if m.parent.name != "target")
        self.assertEqual(found, ["benches", "core", "crypto", "fuzz"])

    def test_every_source_folder_has_a_readme_that_names_its_files(self):
        # A folder holds more than its `src/`: a README.md that says what is in it. Every Rust
        # file of the node's folders must be named there, so a new file cannot go undescribed.
        rust_folders = ["chain", "consensus", "keys", "node", "p2p", "rpc", "storage", "version", "wallet", "cmd"]
        other_folders = ["db", "man", "packaging", "scripts", "test-vectors", "tests"]
        for folder in rust_folders + other_folders:
            readme = ROOT / folder / "README.md"
            self.assertTrue(readme.is_file(), "%s has no README.md" % folder)
            text = readme.read_text(encoding="utf-8")
            self.assertTrue(text.startswith("# `%s/`" % folder), folder)
        for folder in rust_folders:
            text = (ROOT / folder / "README.md").read_text(encoding="utf-8")
            base = ROOT / folder / "src" if (ROOT / folder / "src").is_dir() else ROOT / folder
            for path in sorted(base.rglob("*.rs")):
                rel = path.relative_to(base).as_posix()
                self.assertIn("`%s`" % rel, text, "%s/README.md does not name %s" % (folder, rel))
        for folder in ("man", "packaging", "scripts", "test-vectors"):
            text = (ROOT / folder / "README.md").read_text(encoding="utf-8")
            for path in sorted((ROOT / folder / "src").rglob("*")):
                if path.is_file() and "__pycache__" not in path.parts:
                    top = path.relative_to(ROOT / folder / "src").parts[0]
                    self.assertIn("`%s" % top, text, "%s/README.md does not name %s" % (folder, top))

    def test_the_executables_are_in_cmd(self):
        manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        paths = re.findall(r'^path = "(cmd/[^"]+)"', manifest, re.M)
        self.assertEqual(sorted(paths), ["cmd/src/xepay-genesis.rs", "cmd/src/xepay-miner.rs",
                                         "cmd/src/xepay.rs", "cmd/src/xepayd.rs"])
        for p in paths:
            self.assertTrue((ROOT / p).is_file(), p)

    def test_every_path_in_a_manifest_exists(self):
        # `cargo fmt --all` fails on a bin/lib/test whose `path` points nowhere.
        manifests = [ROOT / "Cargo.toml"] + sorted(
            m for m in ROOT.glob("*/Cargo.toml") if m.parent.name != "target")
        seen = 0
        for manifest in manifests:
            text = manifest.read_text(encoding="utf-8")
            for p in re.findall(r'^\s*path\s*=\s*"([^"]+)"', text, re.M):
                if p.startswith(".") or "/" not in p and not p.endswith(".rs"):
                    continue
                if not p.endswith(".rs"):
                    continue
                seen += 1
                self.assertTrue((manifest.parent / p).is_file(),
                                "%s: path %s does not exist" % (manifest.relative_to(ROOT), p))
        self.assertGreater(seen, 5)

    def test_the_crypto_tool_is_in_the_crypto_cmd_folder(self):
        manifest = (ROOT / "crypto" / "Cargo.toml").read_text(encoding="utf-8")
        self.assertIn('path = "cmd/xephash.rs"', manifest)
        self.assertTrue((ROOT / "crypto" / "cmd" / "xephash.rs").is_file())
        self.assertFalse((ROOT / "crypto" / "src" / "bin").exists())

    def test_the_stand_alone_core_stays_out_of_the_node_and_has_no_mainnet_parameters(self):
        # xepay-core has another reward rule (halving by a shift, no supply cap, u128
        # amounts), so it must not be wired into the node by accident.
        node_manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        deps = node_manifest.split("[dependencies]", 1)[1].split("\n[", 1)[0]
        self.assertNotIn("xepay-core", deps)
        self.assertNotIn("xepay_core", deps)
        for folder in ("chain", "consensus", "keys", "node", "p2p", "rpc", "storage", "wallet", "cmd"):
            for f in (ROOT / folder).rglob("*.rs"):
                self.assertNotIn("xepay_core", f.read_text(encoding="utf-8"), str(f))
        self.assertNotIn("xepay_core", (ROOT / "lib.rs").read_text(encoding="utf-8").replace("//!", ""))
        params = (ROOT / "core" / "src" / "params.rs").read_text(encoding="utf-8")
        self.assertIsNone(re.search(r"fn\s+(mainnet|main_net|main)\b", params))
        self.assertIn("NOT of the Mainnet", params)
        readme = (ROOT / "core" / "README.md").read_text(encoding="utf-8")
        self.assertIn("NOT the Mainnet policy", readme)


if __name__ == "__main__":
    unittest.main()
