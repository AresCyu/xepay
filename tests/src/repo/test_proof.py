# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Merkle proofs of the state trie (docs/LIGHT_CLIENT_PROOFS.md, clients/python/xepay_proof.py)."""
import importlib.util
import re
import unittest

from tests.src.repo.common import ROOT, read

spec = importlib.util.spec_from_file_location("xepay_proof", ROOT / "clients" / "python" / "xepay_proof.py")
xp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(xp)


def k(i):
    return xp.sha3(i.to_bytes(8, "big"))


def v(i):
    return xp.sha3((i ^ 0xDEADBEEF).to_bytes(8, "big"))


class ProofModelTests(unittest.TestCase):
    def test_every_present_key_and_absent_key_verifies(self):
        for n in (1, 2, 3, 12, 80, 300):
            leaves = {k(i): v(i) for i in range(n)}
            root = xp.reference_root(leaves)
            for i in range(0, n, max(1, n // 25)):
                self.assertEqual(xp.verify_proof(root, k(i), xp.reference_proof(leaves, k(i))), v(i), (n, i))
            for i in range(5000, 5030):
                self.assertIsNone(xp.verify_proof(root, k(i), xp.reference_proof(leaves, k(i))), (n, i))

    def test_empty_trie(self):
        self.assertEqual(xp.reference_root({}), xp.EMPTY_ROOT)
        self.assertIsNone(xp.verify_proof(xp.EMPTY_ROOT, k(1), []))
        with self.assertRaises(xp.ProofError):
            xp.verify_proof(b"\x01" * 32, k(1), [])

    def test_tampering_is_refused(self):
        leaves = {k(i): v(i) for i in range(100)}
        root = xp.reference_root(leaves)
        proof = xp.reference_proof(leaves, k(5))
        self.assertGreaterEqual(len(proof), 2)
        bad = list(proof)
        bad[-1] = bad[-1][:-1] + bytes([bad[-1][-1] ^ 1])
        for case in (bad, proof[:-1], proof + [proof[0]], [b"\xc0"], proof[1:]):
            with self.assertRaises(xp.ProofError):
                xp.verify_proof(root, k(5), case)
        with self.assertRaises(xp.ProofError):
            xp.verify_proof(b"\x02" * 32, k(5), proof)

    def test_the_rust_known_answer_is_the_one_of_the_model(self):
        leaves = {k(i): v(i) for i in range(12)}
        root = xp.reference_root(leaves)
        text = read("storage/src/accounts/proof.rs")
        self.assertIn('const KNOWN_ROOT: &str = "%s";' % root.hex(), text)
        for key, name in ((k(3), "KNOWN_PROOF_3"), (k(1000), "KNOWN_PROOF_1000")):
            block = re.search(r"const %s: &\[&str\] = &\[(.*?)\];" % name, text, re.S).group(1)
            nodes = re.findall(r'"([0-9a-f]+)"', block)
            self.assertEqual(nodes, [n.hex() for n in xp.reference_proof(leaves, key)], name)

    def test_rlp_known_values(self):
        self.assertEqual(xp.rlp_encode(b""), b"\x80")
        self.assertEqual(xp.rlp_encode(b"\x7f"), b"\x7f")
        self.assertEqual(xp.rlp_encode(0), b"\x80")
        self.assertEqual(xp.rlp_encode(1024), b"\x82\x04\x00")
        self.assertEqual(xp.rlp_encode([]), b"\xc0")
        self.assertEqual(xp.rlp_encode([b"cat", b"dog"]), b"\xc8\x83cat\x83dog")
        big = b"a" * 60
        self.assertEqual(xp.rlp_encode(big)[:2], b"\xb8\x3c")
        for item in (b"", b"\x05", big, [b"a", [b"b", []], big], [big] * 5):
            self.assertEqual(xp.rlp_decode(xp.rlp_encode(item)), item)
        with self.assertRaises(xp.ProofError):
            xp.rlp_decode(b"\x81\x05")  # not canonical

    def test_hex_prefix_matches_the_rust_vectors(self):
        self.assertEqual(xp.hex_prefix([1, 2, 3, 4], False), bytes([0x00, 0x12, 0x34]))
        self.assertEqual(xp.hex_prefix([1, 2, 3], False), bytes([0x11, 0x23]))
        self.assertEqual(xp.hex_prefix([1, 2, 3, 4], True), bytes([0x20, 0x12, 0x34]))
        self.assertEqual(xp.hex_prefix([1, 2, 3], True), bytes([0x31, 0x23]))
        self.assertEqual(xp.decode_hex_prefix(bytes([0x31, 0x23])), (True, [1, 2, 3]))

    def _answer(self, address, account_items, leaves_extra=40):
        """A `getaccountproof` answer built the way the node builds it."""
        raw = xp.rlp_encode(account_items) if account_items is not None else None
        leaves = {xp.account_key("other%d" % i): v(i) for i in range(leaves_extra)}
        key = xp.account_key(address)
        if raw is not None:
            leaves[key] = xp.sha3(raw)
        root = xp.reference_root(leaves)
        proof = xp.reference_proof(leaves, key)
        answer = {
            "address": address, "state_root": root.hex(), "trie_key": key.hex(),
            "proof": [n.hex() for n in proof], "exists": raw is not None,
            "account": None, "account_rlp": None, "next_key_hash": None, "key_rotated": False,
        }
        if raw is not None:
            fields = xp.decode_account(raw)
            answer["account"] = {"balance_ald": fields["balance"], "nonce": fields["nonce"]}
            answer["account_rlp"] = raw.hex()
            if fields["auth_hash"]:
                answer["next_key_hash"] = fields["auth_hash"].hex()
                answer["key_rotated"] = True
        return answer, root.hex()

    def test_an_account_answer_is_checked_end_to_end(self):
        answer, root = self._answer("xepcALICE", [7, 1234, [], b"", []])
        fields = xp.verify_account_response(answer, root)
        self.assertEqual((fields["nonce"], fields["balance"]), (7, 1234))
        # A lie about the balance, the root, the key or the existence is refused.
        for change in ({"account": {"balance_ald": 9999, "nonce": 7}}, {"state_root": "00" * 32},
                       {"trie_key": "00" * 32}, {"exists": False}):
            lie = dict(answer)
            lie.update(change)
            with self.assertRaises(xp.ProofError, msg=str(change)):
                xp.verify_account_response(lie, root)

    def test_a_rotated_account_shows_its_next_key_hash(self):
        auth = bytes(range(20))
        answer, root = self._answer("xepcBOB", [3, 50, [], b"", [], auth])
        self.assertEqual(xp.verify_account_response(answer, root)["auth_hash"], auth)
        lie = dict(answer, next_key_hash="11" * 20)
        with self.assertRaises(xp.ProofError):
            xp.verify_account_response(lie, root)

    def test_an_unrotated_account_uses_the_hash_inside_the_address(self):
        answer, root = self._answer("xepcCAROL", [0, 5, [], b"", []])
        inside = bytes(range(20, 40))
        answer["next_key_hash"] = inside.hex()
        xp.verify_account_response(answer, root, address_hash20=inside)
        with self.assertRaises(xp.ProofError):
            xp.verify_account_response(answer, root, address_hash20=bytes(20))

    def test_an_absent_account_is_proven_absent(self):
        answer, root = self._answer("xepcNOBODY", None)
        self.assertIsNone(xp.verify_account_response(answer, root))
        lie = dict(answer, exists=True)
        with self.assertRaises(xp.ProofError):
            xp.verify_account_response(lie, root)


class ProofWiringTests(unittest.TestCase):
    def test_the_command_is_wired_everywhere(self):
        self.assertIn('"getaccountproof" => self.m_getaccountproof(req)', read("rpc/src/rpc.rs"))
        self.assertIn("fn m_getaccountproof", read("rpc/src/handlers/proof.rs"))
        self.assertIn("mod proof;", read("rpc/src/handlers/mod.rs"))
        self.assertIn("pub mod proof;", read("storage/src/accounts/mod.rs"))
        self.assertIn("mod account_proof_test;", read("tests/src/integration/mod.rs"))
        self.assertIn("getaccountproof", read("docs/RPC_API.md"))
        self.assertIn("getaccountproof", read("man/src/xepay.1"))
        self.assertIn("getaccountproof", read("clients/python/xepay_rpc.py"))

    def test_the_handler_checks_its_own_answer_and_only_proves_the_tip(self):
        text = read("rpc/src/handlers/proof.rs")
        self.assertIn("proof::verify(", text)
        self.assertIn("hash != tip.hash", text)
        self.assertNotIn(".unwrap()", text)
        self.assertNotIn(".expect(", text)

    def test_the_trie_hashes_are_the_hashes_of_the_encodings(self):
        text = read("storage/src/accounts/trie.rs")
        self.assertIn("sha3_256(&leaf_rlp(rest, value))", text)
        self.assertIn("sha3_256(&ext_rlp(path, child))", text)
        self.assertIn("sha3_256(&branch_rlp(items))", text)


if __name__ == "__main__":
    unittest.main()
