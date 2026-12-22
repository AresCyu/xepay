#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Check the answer of the node's `getaccountproof` without trusting the node.

A light client takes the `state_root` from a block header whose proof of work it has checked, asks any node for
`getaccountproof <address>` and runs `verify_account_response(answer, state_root)`. Standard library only
(`hashlib.sha3_256` is the same SHA3-256 as the node's `xepay_crypto::sha3_256`).

The state trie (storage/src/accounts/trie.rs): keys are SHA3-256(address), nibble paths, leaf / extension /
branch nodes with hex-prefix paths and RLP, nodes always referenced by their 32-byte hash, the leaf value is
SHA3-256(RLP(account)). A proof is the list of the RLP encodings of the nodes from the root to the key.

This file also holds a small reference trie (`reference_root`, `reference_proof`) that builds the same trie from
a dictionary. It exists to test the verifier and the Rust code against each other (tests/src/repo/test_proof.py).

    python3 xepay_proof.py --demo      builds a trie, proves a key, shows that a changed proof is refused
"""
import hashlib
import sys


class ProofError(Exception):
    """The proof does not belong to the root, or is malformed."""


def sha3(data):
    return hashlib.sha3_256(data).digest()


EMPTY_ROOT = sha3(b"\x80")  # the root of a trie without leaves


# ---------------------------------------------------------------------------------------------
# RLP (just enough: byte strings and lists)
# ---------------------------------------------------------------------------------------------

def _length_prefix(length, short, long_):
    if length < 56:
        return bytes([short + length])
    size = length.to_bytes((length.bit_length() + 7) // 8, "big")
    return bytes([long_ + len(size)]) + size


def rlp_encode(item):
    if isinstance(item, (bytes, bytearray)):
        item = bytes(item)
        if len(item) == 1 and item[0] < 0x80:
            return item
        return _length_prefix(len(item), 0x80, 0xB7) + item
    if isinstance(item, int):
        if item < 0:
            raise ValueError("negative integer")
        return rlp_encode(item.to_bytes((item.bit_length() + 7) // 8, "big"))
    if isinstance(item, (list, tuple)):
        payload = b"".join(rlp_encode(i) for i in item)
        return _length_prefix(len(payload), 0xC0, 0xF7) + payload
    raise TypeError("cannot encode %r" % type(item).__name__)


def _decode_at(data, pos):
    """(item, next position); an item is bytes or a list."""
    if pos >= len(data):
        raise ProofError("rlp: out of data")
    b = data[pos]
    if b < 0x80:
        return data[pos:pos + 1], pos + 1
    if b < 0xB8:
        n = b - 0x80
        start = pos + 1
        end = start + n
        if end > len(data):
            raise ProofError("rlp: string too long")
        if n == 1 and data[start] < 0x80:
            raise ProofError("rlp: not canonical")
        return data[start:end], end
    if b < 0xC0:
        ll = b - 0xB7
        if pos + 1 + ll > len(data):
            raise ProofError("rlp: bad length")
        n = int.from_bytes(data[pos + 1:pos + 1 + ll], "big")
        if n < 56 or data[pos + 1] == 0:
            raise ProofError("rlp: not canonical")
        start = pos + 1 + ll
        end = start + n
        if end > len(data):
            raise ProofError("rlp: string too long")
        return data[start:end], end
    if b < 0xF8:
        n = b - 0xC0
        start = pos + 1
    else:
        ll = b - 0xF7
        if pos + 1 + ll > len(data):
            raise ProofError("rlp: bad length")
        n = int.from_bytes(data[pos + 1:pos + 1 + ll], "big")
        if n < 56 or data[pos + 1] == 0:
            raise ProofError("rlp: not canonical")
        start = pos + 1 + ll
    end = start + n
    if end > len(data):
        raise ProofError("rlp: list too long")
    items = []
    p = start
    while p < end:
        item, p = _decode_at(data, p)
        items.append(item)
    if p != end:
        raise ProofError("rlp: list size mismatch")
    return items, end


def rlp_decode(data):
    item, end = _decode_at(bytes(data), 0)
    if end != len(data):
        raise ProofError("rlp: trailing bytes")
    return item


# ---------------------------------------------------------------------------------------------
# Trie helpers
# ---------------------------------------------------------------------------------------------

def key_nibbles(key):
    out = []
    for b in key:
        out.append(b >> 4)
        out.append(b & 0x0F)
    return out


def hex_prefix(nibbles, leaf):
    flag = 2 if leaf else 0
    out = bytearray()
    i = 0
    if len(nibbles) % 2 == 1:
        out.append(((flag | 1) << 4) | nibbles[0])
        i = 1
    else:
        out.append(flag << 4)
    while i + 1 < len(nibbles):
        out.append((nibbles[i] << 4) | nibbles[i + 1])
        i += 2
    return bytes(out)


def decode_hex_prefix(data):
    if not data:
        raise ProofError("empty path")
    flag = data[0] >> 4
    if flag > 3:
        raise ProofError("bad path flag")
    leaf = bool(flag & 2)
    nibbles = []
    if flag & 1:
        nibbles.append(data[0] & 0x0F)
    elif data[0] & 0x0F:
        raise ProofError("bad path padding")
    for b in data[1:]:
        nibbles.append(b >> 4)
        nibbles.append(b & 0x0F)
    return leaf, nibbles


def account_key(address):
    """The trie key of an account: SHA3-256 of the address text."""
    return sha3(address.encode("utf-8"))


# ---------------------------------------------------------------------------------------------
# The check
# ---------------------------------------------------------------------------------------------

def verify_proof(root, key, proof):
    """`value hash` (bytes) when the key is in the trie of `root`, `None` when it is proven absent.

    `root` and `key` are 32 bytes, `proof` a list of bytes (the RLP of the nodes, root first).
    Raises ProofError when the proof does not belong to the root or is malformed.
    """
    if len(root) != 32 or len(key) != 32:
        raise ProofError("root and key are 32 bytes")
    if not proof:
        if root == EMPTY_ROOT:
            return None
        raise ProofError("an empty proof does not match a non-empty trie")
    nibs = key_nibbles(key)
    expected = bytes(root)
    pos = 0
    for i, node in enumerate(proof):
        last = i == len(proof) - 1
        if sha3(node) != expected:
            raise ProofError("node %d does not hash to the reference of its parent" % i)
        items = rlp_decode(node)
        if not isinstance(items, list):
            raise ProofError("node %d is not a list" % i)
        if len(items) == 2:
            if not all(isinstance(x, bytes) for x in items):
                raise ProofError("node %d is malformed" % i)
            leaf, nibbles = decode_hex_prefix(items[0])
            matches = pos + len(nibbles) <= 64 and nibs[pos:pos + len(nibbles)] == nibbles
            if leaf:
                if not last:
                    raise ProofError("nodes after a leaf")
                if matches and pos + len(nibbles) == 64:
                    if len(items[1]) != 32:
                        raise ProofError("a value hash is 32 bytes")
                    return items[1]
                return None
            if not matches:
                if not last:
                    raise ProofError("nodes after the path left the trie")
                return None
            if last:
                raise ProofError("the proof ends at an extension")
            if len(items[1]) != 32:
                raise ProofError("a node reference is 32 bytes")
            pos += len(nibbles)
            expected = items[1]
        elif len(items) == 17:
            if pos >= 64:
                raise ProofError("the path is longer than a key")
            child = items[nibs[pos]]
            if not isinstance(child, bytes):
                raise ProofError("node %d is malformed" % i)
            if not child:
                if not last:
                    raise ProofError("nodes after an empty slot")
                return None
            if last:
                raise ProofError("the proof ends at a branch")
            if len(child) != 32:
                raise ProofError("a node reference is 32 bytes")
            expected = child
            pos += 1
        else:
            raise ProofError("node %d has %d items" % (i, len(items)))
    raise ProofError("the proof ends before the path does")


def decode_account(account_rlp):
    """The fields of an RLP-encoded account (storage/src/accounts/account.rs)."""
    items = rlp_decode(account_rlp)
    if not isinstance(items, list) or len(items) not in (5, 6):
        raise ProofError("an account has 5 or 6 items")
    nonce, balance, immature, code, storage = items[:5]
    auth = items[5] if len(items) == 6 else b""
    if not isinstance(nonce, bytes) or not isinstance(balance, bytes) or not isinstance(auth, bytes):
        raise ProofError("malformed account")
    return {
        "nonce": int.from_bytes(nonce, "big"),
        "balance": int.from_bytes(balance, "big"),
        "immature": len(immature),
        "code_size": len(code),
        "storage_entries": len(storage),
        "auth_hash": auth,
    }


def verify_account_response(answer, state_root_hex, address_hash20=None):
    """Check the JSON answer of `getaccountproof` against a state root from a block header.

    Returns the account fields as proven (a dict) or None when the account is proven not to exist.
    Raises ProofError when anything does not fit. `state_root_hex` is the root of the header you trust;
    the `state_root` field of the answer is only compared with it. `address_hash20` (20 bytes, the hash
    inside the address) lets the check also confirm `next_key_hash` of an account that never rotated.
    """
    if answer.get("state_root") != state_root_hex:
        raise ProofError("the answer is for another state root")
    root = bytes.fromhex(state_root_hex)
    key = account_key(answer["address"])
    if bytes.fromhex(answer["trie_key"]) != key:
        raise ProofError("the trie key is not the hash of the address")
    nodes = [bytes.fromhex(n) for n in answer["proof"]]
    proved = verify_proof(root, key, nodes)
    if proved is None:
        if answer.get("exists"):
            raise ProofError("the node says the account exists but the proof shows it does not")
        return None
    if not answer.get("exists") or not answer.get("account_rlp"):
        raise ProofError("the proof shows an account but the answer has none")
    raw = bytes.fromhex(answer["account_rlp"])
    if sha3(raw) != proved:
        raise ProofError("the account does not hash to the proven value")
    fields = decode_account(raw)
    shown = answer.get("account") or {}
    if shown.get("nonce") != fields["nonce"] or shown.get("balance_ald") != fields["balance"]:
        raise ProofError("the account fields differ from the proven account")
    if fields["auth_hash"]:
        if answer.get("next_key_hash") != fields["auth_hash"].hex() or not answer.get("key_rotated"):
            raise ProofError("next_key_hash differs from the proven account")
    elif address_hash20 is not None and answer.get("next_key_hash") != bytes(address_hash20).hex():
        raise ProofError("next_key_hash is not the hash inside the address")
    return fields


# ---------------------------------------------------------------------------------------------
# Reference trie (builds the same trie as the node; used by the tests)
# ---------------------------------------------------------------------------------------------

def _build(items, prefix_len, key_nibs, want_path):
    """(hash, path nodes) of the subtree of `items` = [(nibbles, value)] that share `prefix_len` nibbles."""
    if len(items) == 1:
        nibs, value = items[0]
        node = rlp_encode([hex_prefix(nibs[prefix_len:], True), value])
        return sha3(node), ([node] if want_path else [])
    first, last = items[0][0], items[-1][0]
    e = prefix_len
    while e < 64 and first[e] == last[e]:
        e += 1
    children = []
    child_path = []
    for n in range(16):
        sub = [it for it in items if it[0][e] == n]
        if not sub:
            children.append(b"")
            continue
        h, p = _build(sub, e + 1, key_nibs, want_path and key_nibs[e] == n and key_nibs[prefix_len:e] == first[prefix_len:e])
        children.append(h)
        if key_nibs[e] == n:
            child_path = p
    branch = rlp_encode(children + [b""])
    bh = sha3(branch)
    path = []
    if e > prefix_len:
        ext = rlp_encode([hex_prefix(first[prefix_len:e], False), bh])
        h = sha3(ext)
        if want_path:
            path.append(ext)
            if key_nibs[prefix_len:e] != first[prefix_len:e]:
                return h, path
    else:
        h = bh
    if want_path:
        path.append(branch)
        n = key_nibs[e]
        if children[n] != b"":
            path += child_path
    return h, path


def _items(leaves):
    return sorted((key_nibbles(k), v) for k, v in leaves.items())


def reference_root(leaves):
    """Root of the trie of {key(32 bytes): value(32 bytes)}."""
    if not leaves:
        return EMPTY_ROOT
    return _build(_items(leaves), 0, [0] * 64, False)[0]


def reference_proof(leaves, key):
    """The proof nodes for `key` (present or not) in the trie of `leaves`."""
    if not leaves:
        return []
    return _build(_items(leaves), 0, key_nibbles(key), True)[1]


def _demo():
    leaves = {sha3(bytes([i])): sha3(bytes([i, 1])) for i in range(40)}
    root = reference_root(leaves)
    key = sha3(bytes([7]))
    proof = reference_proof(leaves, key)
    print("root        ", root.hex())
    print("proof nodes ", len(proof))
    print("verified    ", verify_proof(root, key, proof).hex())
    absent = sha3(b"absent")
    print("absent key  ", verify_proof(root, absent, reference_proof(leaves, absent)))
    bad = list(proof)
    bad[-1] = bad[-1][:-1] + bytes([bad[-1][-1] ^ 1])
    try:
        verify_proof(root, key, bad)
    except ProofError as e:
        print("tampered    ", "refused:", e)


if __name__ == "__main__":
    if "--demo" in sys.argv[1:]:
        _demo()
        sys.exit(0)
    print(__doc__)
    sys.exit(0)
