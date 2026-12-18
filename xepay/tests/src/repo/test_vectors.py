# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""The test vectors in test-vectors/ must be current, well formed and tied to the Rust source.

The vectors are produced by test-vectors/src/generate.py, which shares no code with the node. These
checks make sure that

* the JSON files are exactly what the generator produces now (nobody edited them by hand),
* the constants the generator copied from the node still equal the node's constants,
* the files are complete and well formed, and
* the Rust test that reads them (tests/src/integration/vectors_test.rs) is wired in and reads every file.
"""

import importlib.util
import json
import re
import unittest

from tests.src.repo.common import ROOT, read

VECTOR_DIR = ROOT / "test-vectors" / "src"
JSON_FILES = ["sha3_256.json", "keys.json", "addresses.json", "networks.json", "transactions.json"]


def load_generator():
    spec = importlib.util.spec_from_file_location("xepay_vector_generator", VECTOR_DIR / "generate.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def load_json(name):
    return json.loads((VECTOR_DIR / name).read_text(encoding="utf-8"))


HEX = re.compile(r"^[0-9a-f]*$")
DECIMAL = re.compile(r"^(0|[1-9][0-9]*)$")


def is_hex(value, length=None):
    return isinstance(value, str) and bool(HEX.match(value)) and (length is None or len(value) == length)


class GeneratorTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.gen = load_generator()
        cls.fresh = cls.gen.generate()

    def test_all_files_exist(self):
        for name in JSON_FILES:
            self.assertTrue((VECTOR_DIR / name).is_file(), "%s is missing" % name)

    def test_no_unlisted_vector_files(self):
        found = sorted(p.name for p in VECTOR_DIR.glob("*.json"))
        self.assertEqual(found, sorted(JSON_FILES), "a vector file is not in the list of the generator")
        self.assertEqual(sorted(self.fresh), sorted(JSON_FILES))

    def test_files_are_up_to_date(self):
        for name, text in self.fresh.items():
            on_disk = (VECTOR_DIR / name).read_text(encoding="utf-8")
            self.assertEqual(on_disk, text, "%s is out of date: run python3 test-vectors/src/generate.py" % name)

    def test_generation_is_deterministic(self):
        self.assertEqual(self.gen.generate(), self.fresh)

    def test_files_use_unix_line_ends_and_end_with_newline(self):
        for name in JSON_FILES:
            raw = (VECTOR_DIR / name).read_bytes()
            self.assertNotIn(b"\r", raw, name)
            self.assertTrue(raw.endswith(b"\n"), name)

    def test_generator_refuses_unknown_arguments(self):
        self.assertEqual(self.gen.main(["--nonsense"]), 2)

    def test_check_mode_reports_a_stale_file(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as tmp:
            original = self.gen.HERE
            self.gen.HERE = Path(tmp)
            try:
                self.assertEqual(self.gen.main(["--check"]), 1, "an empty folder is stale")
                self.assertEqual(self.gen.main([]), 0)
                self.assertEqual(self.gen.main(["--check"]), 0)
                (Path(tmp) / "keys.json").write_text("{}\n", encoding="utf-8")
                self.assertEqual(self.gen.main(["--check"]), 1)
            finally:
                self.gen.HERE = original


class ConstantsMatchTheNodeTests(unittest.TestCase):
    """The generator copies constants of the node; they must not drift apart."""

    @classmethod
    def setUpClass(cls):
        cls.gen = load_generator()

    def test_network_parameters(self):
        spec = read("consensus/src/spec.rs")
        chain = read("chain/src/blockchain.rs")
        for name, magic, p2p, rpc, prefix, hrp in self.gen.NETWORKS:
            upper = {"main": "MAIN", "test": "TEST", "regtest": "REGTEST"}[name]
            found = re.search(r"pub const NETWORK_MAGIC_%s: \[u8; 4\] = \[([^\]]+)\];" % upper, spec)
            self.assertIsNotNone(found, "magic of %s" % name)
            self.assertEqual(bytes(int(x, 16) for x in found.group(1).split(",")), magic, name)
            self.assertEqual(int(re.search(r"pub const DEFAULT_PORT_%s: u16 = (\d+);" % upper, spec).group(1)), p2p)
            self.assertEqual(int(re.search(r"pub const DEFAULT_RPC_PORT_%s: u16 = (\d+);" % upper, spec).group(1)), rpc)
            self.assertEqual(int(re.search(r"pub const LEGACY_PREFIX_%s: u8 = (0x[0-9a-fA-F]+);" % upper, chain).group(1), 16), prefix)
            self.assertEqual(re.search(r'pub const BECH32_HRP_%s: &str = "([^"]+)";' % upper, chain).group(1), hrp)

    def test_key_derivation_constants(self):
        mod = read("crypto/src/ed25519/mod.rs")
        self.assertIn('pub const KDF_DOMAIN: &[u8] = b"%s";' % self.gen.KDF_DOMAIN.decode(), mod)
        self.assertIn("pub const ALGO_ED25519: u8 = 0x%02x;" % self.gen.ALGO_ED25519, mod)
        self.assertIn('payload.extend_from_slice(b"%s");' % self.gen.ADDR_SUFFIX.decode(), read("crypto/src/ed25519/address.rs"))

    def test_key_derivation_order_of_fields(self):
        """seed = sha3(KDF_DOMAIN || master || algo || index as 8 bytes big endian)."""
        text = read("crypto/src/ed25519/keypair.rs")
        order = [text.index(s) for s in (
            "extend_from_slice(KDF_DOMAIN)", "extend_from_slice(master)",
            "buf.push(ALGO_ED25519)", "extend_from_slice(&index.to_be_bytes())")]
        self.assertEqual(order, sorted(order))

    def test_transaction_format(self):
        tx = read("chain/src/types/transaction.rs")
        self.assertIn('"%s|{}|{:02x}|{}|{}|{}|{}|{}|{}|{}|{}"' % self.gen.TX_DOMAIN, tx)
        # The order of the fields of the txid payload.
        body = tx[tx.index("pub fn compute_txid"):tx.index("pub fn signing_hash")]
        order = [body.index(s) for s in (
            "self.from.as_bytes()", "self.to.as_bytes()", "self.amount.to_be_bytes()",
            "self.fee.to_be_bytes()", "self.nonce.to_be_bytes()", "self.note.as_bytes()",
            "&self.public_key", "&self.signature", "&self.next_auth_hash", "self.output_script.as_bytes()")]
        self.assertEqual(order, sorted(order))
        # And of the signing payload.
        body = tx[tx.index("pub fn signing_hash_for"):tx.index("pub fn sign(")]
        order = [body.index(s) for s in (
            "chain_id", "ALGO_ED25519", "hex::encode(&self.public_key)", "self.from", "self.to",
            "self.amount", "self.fee", "self.nonce", "hex::encode(&self.next_auth_hash)", "self.note")]
        self.assertEqual(order, sorted(order))

    def test_message_constants(self):
        rules = read("consensus/src/rules.rs")
        self.assertIn('pub const MESSAGE_PREFIX: &str = "%s";' % self.gen.MESSAGE_PREFIX, rules)
        self.assertIn("pub const MIN_MESSAGE_AMOUNT: u64 = %d;" % self.gen.MIN_MESSAGE_AMOUNT, rules)

    def test_probe_matches_format_probe_in_the_node(self):
        tx = read("chain/src/types/transaction.rs")
        probe = tx[tx.index("pub fn format_probe"):tx.index("impl Transaction")]
        for needle in ('from: "probe-from".into()', 'to: "probe-to".into()', "amount: 1,", "fee: 2,",
                       "nonce: 3,", 'note: "probe-note".into()', "vec![0x11;", "vec![0x22;", "vec![0x33;"):
            self.assertIn(needle, probe)


class FileContentTests(unittest.TestCase):
    def test_sha3_file(self):
        data = load_json("sha3_256.json")["vectors"]
        self.assertGreaterEqual(len(data), 10)
        lengths = {len(v["input_hex"]) // 2 for v in data}
        for boundary in (135, 136, 137, 272):
            self.assertIn(boundary, lengths, "no SHA3 vector of %d bytes" % boundary)
        for v in data:
            self.assertTrue(is_hex(v["input_hex"]) and len(v["input_hex"]) % 2 == 0)
            self.assertTrue(is_hex(v["digest"], 64))
        self.assertEqual(len({v["input_hex"] for v in data}), len(data), "duplicate input")

    def test_keys_file(self):
        data = load_json("keys.json")
        self.assertEqual(data["kdf_domain"], "XEPAY_KDF_V1")
        self.assertEqual(data["algo_id"], 1)
        wallets = data["wallets"]
        self.assertGreaterEqual(len(wallets), 3)
        for wallet in wallets:
            self.assertTrue(is_hex(wallet["master_seed"], 64))
            indexes = [k["index"] for k in wallet["keys"]]
            for edge in ("0", "1", "255", "256", str(2**32), str(2**64 - 1)):
                self.assertIn(edge, indexes)
            for key in wallet["keys"]:
                self.assertRegex(key["index"], DECIMAL)
                self.assertLessEqual(int(key["index"]), 2**64 - 1)
                self.assertTrue(is_hex(key["seed"], 64) and is_hex(key["public_key"], 64) and is_hex(key["hash20"], 40))
            seeds = [k["seed"] for k in wallet["keys"]]
            self.assertEqual(len(set(seeds)), len(seeds), "two key numbers gave the same seed")

    def test_addresses_file(self):
        data = load_json("addresses.json")
        self.assertGreaterEqual(len(data["valid"]), 5)
        for entry in data["valid"]:
            self.assertTrue(is_hex(entry["hash20"], 40))
            self.assertEqual(sorted(entry["networks"]), ["main", "regtest", "test"])
            self.assertTrue(entry["networks"]["main"]["legacy"].startswith("X"))
            self.assertTrue(entry["networks"]["main"]["bech32"].startswith("xepay1q"))
            self.assertTrue(entry["networks"]["test"]["bech32"].startswith("xtes1q"))
            self.assertTrue(entry["networks"]["regtest"]["bech32"].startswith("xreg1q"))
        self.assertGreaterEqual(len(data["base58_invalid"]), 8)
        self.assertGreaterEqual(len(data["bech32_invalid"]), 10)
        for item in data["base58_invalid"] + data["bech32_invalid"]:
            self.assertTrue(item["reason"])

    def test_invalid_addresses_really_are_invalid_for_an_independent_decoder(self):
        gen = load_generator()
        data = load_json("addresses.json")
        for item in data["base58_invalid"]:
            self.assertIsNone(gen.base58check_decode(item["address"]), item)
        # Valid ones decode, and decode back to the hash.
        for entry in data["valid"]:
            for net in gen.NETWORKS:
                payload = gen.base58check_decode(entry["networks"][net[0]]["legacy"])
                self.assertEqual(payload, bytes([net[4]]) + bytes.fromhex(entry["hash20"]))
                self.assertTrue(gen.bech32_checksum_ok(entry["networks"][net[0]]["bech32"]))
        other = data["base58_other_network"]
        self.assertIsNotNone(gen.base58check_decode(other["address"]))
        self.assertEqual(len(gen.base58check_decode(data["base58_wrong_length"]["address"])), 20)

    def test_networks_file(self):
        data = load_json("networks.json")["networks"]
        self.assertEqual([n["name"] for n in data], ["main", "test", "regtest"])
        self.assertEqual(len({n["magic"] for n in data}), 3, "every network needs its own magic")
        self.assertEqual(len({n["p2p_port"] for n in data}), 3)
        self.assertEqual(len({n["rpc_port"] for n in data}), 3)
        self.assertEqual(len({n["bech32_hrp"] for n in data}), 3)

    def test_transactions_file(self):
        data = load_json("transactions.json")
        signed = data["signed"]
        self.assertGreaterEqual(len(signed), 5)
        self.assertEqual({v["network"] for v in signed}, {"main", "test", "regtest"})
        for v in signed:
            for field in ("amount", "fee", "nonce"):
                self.assertRegex(v[field], DECIMAL)
                self.assertLessEqual(int(v[field]), 2**64 - 1)
            self.assertTrue(is_hex(v["public_key"], 64) and is_hex(v["next_auth_hash"], 40))
            self.assertTrue(is_hex(v["signature"], 128) and is_hex(v["signing_hash"], 64) and is_hex(v["txid"], 64))
        self.assertEqual(len({v["txid"] for v in signed}), len(signed), "duplicate txid")
        self.assertTrue(any(v["note"] == "" for v in signed), "no vector with an empty note")
        self.assertTrue(any(any(ord(c) > 127 for c in v["note"]) for v in signed), "no vector with a non-ASCII note")
        self.assertTrue(any(v["amount"] == str(2**64 - 1) for v in signed), "no vector with the largest amount")
        self.assertTrue(any(v["from"] == v["to"] and v["note"].startswith("[MSG]") for v in signed), "no message vector")
        self.assertEqual([p["network"] for p in data["format_probe"]["probes"]], ["main", "test", "regtest"])
        digests = {p["signing_hash"] for p in data["format_probe"]["probes"]}
        self.assertEqual(len(digests), 3, "the chain id must change the signing hash")

    def test_signatures_verify_with_an_independent_library(self):
        try:
            from cryptography.exceptions import InvalidSignature
            from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
        except ImportError:
            self.skipTest("the 'cryptography' package is not installed")
        for v in load_json("transactions.json")["signed"]:
            key = Ed25519PublicKey.from_public_bytes(bytes.fromhex(v["public_key"]))
            key.verify(bytes.fromhex(v["signature"]), bytes.fromhex(v["signing_hash"]))
            with self.assertRaises(InvalidSignature):
                key.verify(bytes.fromhex(v["signature"]), bytes(32))


class RustTestWiringTests(unittest.TestCase):
    def test_module_is_registered(self):
        self.assertIn("mod vectors_test;", read("tests/src/integration/mod.rs"))

    def test_every_vector_file_is_read_by_the_rust_test(self):
        text = read("tests/src/integration/vectors_test.rs")
        for name in JSON_FILES:
            self.assertIn('include_str!("../../../test-vectors/src/%s")' % name, text, name)

    def test_rust_test_does_not_use_global_state(self):
        text = read("tests/src/integration/vectors_test.rs")
        for forbidden in ("set_current_network", "set_var", "datadir", "Wallet::", ".sign("):
            self.assertNotIn(forbidden, text, "vectors_test.rs must not touch %s" % forbidden)

    def test_rust_test_has_a_test_for_each_area(self):
        text = read("tests/src/integration/vectors_test.rs")
        for name in ("sha3_256_matches_the_vectors", "key_derivation_matches_the_vectors",
                     "addresses_match_the_vectors", "invalid_addresses_are_refused",
                     "network_parameters_match_the_vectors", "signed_transactions_match_the_vectors",
                     "format_probe_and_coinbase_match_the_vectors"):
            self.assertIn("fn %s()" % name, text)


if __name__ == "__main__":
    unittest.main()
