#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Generate the XEPAY test vectors (the *.json files next to this script).

The vectors are computed by an implementation that is written from the specification and shares
no code with the Rust node: SHA3-256 comes from `hashlib`, Ed25519 is the reference algorithm of
RFC 8032 (pure Python), and Base58Check and Bech32 are written out below. If the node and this
script ever disagree, one of them has a bug; that is the point of the files.

    python3 test-vectors/src/generate.py            write the files
    python3 test-vectors/src/generate.py --check    compare the files with a fresh run (exit 1 on a difference)

Python 3.8 or newer, standard library only. Everything is deterministic: Ed25519 signatures are
deterministic and no random numbers are used, so the output is identical on every run.

What is covered:
  sha3_256.json     digests, including the lengths around the 136 byte block size
  keys.json         key derivation: seed, public key and 20-byte hash of key number i
  addresses.json    Base58Check and Bech32 addresses for every network, and invalid addresses
  networks.json     magic, ports, address prefixes of every network
  transactions.json txid, signing hash, key rotation and signature of transactions, the
                    genesis probe digests and coinbase transaction ids

Every number of 64 bits is written as a decimal STRING, so that a reader in a language with
floating point numbers (JavaScript) cannot lose digits.

The constants below are copies of the node's constants. tests/src/repo/test_vectors.py compares them
with the Rust source, so a change in the node that is not mirrored here is reported.
"""

import hashlib
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent

# ---------------------------------------------------------------------------------------------
# Constants (mirrored from the Rust source; checked by tests/src/repo/test_vectors.py)
# ---------------------------------------------------------------------------------------------

KDF_DOMAIN = b"XEPAY_KDF_V1"  # crypto/src/ed25519/mod.rs
ALGO_ED25519 = 0x01  # crypto/src/ed25519/mod.rs
ADDR_SUFFIX = b"addr"  # crypto/src/ed25519/address.rs
TX_DOMAIN = "XEPAY_TX_V1"  # chain/src/types/transaction.rs
MESSAGE_PREFIX = "[MSG]"  # consensus/src/rules.rs
MIN_MESSAGE_AMOUNT = 1  # consensus/src/rules.rs

NETWORKS = [
    # name, magic bytes, p2p port, rpc port, legacy prefix byte, bech32 hrp
    ("main", bytes([0x58, 0x45, 0x50, 0x41]), 7555, 7554, 0x4B, "xepay"),
    ("test", bytes([0x58, 0x54, 0x45, 0x53]), 12255, 12254, 0x6F, "xtes"),
    ("regtest", bytes([0x58, 0x52, 0x45, 0x47]), 18444, 18443, 0x6F, "xreg"),
]

U64_MAX = 2**64 - 1


# ---------------------------------------------------------------------------------------------
# Hashing
# ---------------------------------------------------------------------------------------------

def sha3(data):
    return hashlib.sha3_256(data).digest()


def sha3_hex(data):
    return hashlib.sha3_256(data).hexdigest()


# ---------------------------------------------------------------------------------------------
# Ed25519 (RFC 8032, section 6 reference implementation)
# ---------------------------------------------------------------------------------------------

_P = 2**255 - 19
_Q = 2**252 + 27742317777372353535851937790883648493


def _inv(x):
    return pow(x, _P - 2, _P)


_D = -121665 * _inv(121666) % _P
_SQRT_M1 = pow(2, (_P - 1) // 4, _P)


def _sha512(data):
    return hashlib.sha512(data).digest()


def _sha512_modq(data):
    return int.from_bytes(_sha512(data), "little") % _Q


def _add(a, b):
    aa = (a[1] - a[0]) * (b[1] - b[0]) % _P
    bb = (a[1] + a[0]) * (b[1] + b[0]) % _P
    cc = 2 * a[3] * b[3] * _D % _P
    dd = 2 * a[2] * b[2] % _P
    e, f, g, h = bb - aa, dd - cc, dd + cc, bb + aa
    return (e * f % _P, g * h % _P, f * g % _P, e * h % _P)


def _mul(scalar, point):
    result = (0, 1, 1, 0)
    while scalar > 0:
        if scalar & 1:
            result = _add(result, point)
        point = _add(point, point)
        scalar >>= 1
    return result


def _equal(a, b):
    if (a[0] * b[2] - b[0] * a[2]) % _P != 0:
        return False
    return (a[1] * b[2] - b[1] * a[2]) % _P == 0


def _recover_x(y, sign):
    if y >= _P:
        return None
    x2 = (y * y - 1) * _inv(_D * y * y + 1)
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (_P + 3) // 8, _P)
    if (x * x - x2) % _P != 0:
        x = x * _SQRT_M1 % _P
    if (x * x - x2) % _P != 0:
        return None
    if (x & 1) != sign:
        x = _P - x
    return x


_GY = 4 * _inv(5) % _P
_GX = _recover_x(_GY, 0)
_G = (_GX, _GY, 1, _GX * _GY % _P)


def _compress(point):
    zinv = _inv(point[2])
    x = point[0] * zinv % _P
    y = point[1] * zinv % _P
    return int.to_bytes(y | ((x & 1) << 255), 32, "little")


def _decompress(data):
    if len(data) != 32:
        return None
    y = int.from_bytes(data, "little")
    sign = y >> 255
    y &= (1 << 255) - 1
    x = _recover_x(y, sign)
    if x is None:
        return None
    return (x, y, 1, x * y % _P)


def _expand(seed):
    h = _sha512(seed)
    a = int.from_bytes(h[:32], "little")
    a &= (1 << 254) - 8
    a |= 1 << 254
    return a, h[32:]


def ed25519_public(seed):
    a, _ = _expand(seed)
    return _compress(_mul(a, _G))


def ed25519_sign(seed, message):
    a, prefix = _expand(seed)
    public = _compress(_mul(a, _G))
    r = _sha512_modq(prefix + message)
    r_point = _compress(_mul(r, _G))
    h = _sha512_modq(r_point + public + message)
    s = (r + h * a) % _Q
    return r_point + int.to_bytes(s, 32, "little")


def ed25519_verify(public, message, signature):
    if len(public) != 32 or len(signature) != 64:
        return False
    a_point = _decompress(public)
    if a_point is None:
        return False
    r_point = _decompress(signature[:32])
    if r_point is None:
        return False
    s = int.from_bytes(signature[32:], "little")
    if s >= _Q:
        return False
    h = _sha512_modq(signature[:32] + public + message)
    return _equal(_mul(s, _G), _add(r_point, _mul(h, a_point)))


# ---------------------------------------------------------------------------------------------
# Base58Check (double SHA3-256 checksum, 4 bytes) and Bech32 (BIP-173, witness version 0)
# ---------------------------------------------------------------------------------------------

_B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def base58_encode_raw(data):
    zeros = len(data) - len(data.lstrip(b"\x00"))
    number = int.from_bytes(data, "big")
    out = ""
    while number > 0:
        number, rem = divmod(number, 58)
        out = _B58[rem] + out
    return "1" * zeros + out


def base58_checksum(payload):
    return sha3(sha3(payload))[:4]


def base58check_encode(payload):
    return base58_encode_raw(payload + base58_checksum(payload))


def base58_decode_raw(text):
    number = 0
    for ch in text:
        number = number * 58 + _B58.index(ch)
    zeros = len(text) - len(text.lstrip("1"))
    body = number.to_bytes((number.bit_length() + 7) // 8, "big") if number else b""
    return b"\x00" * zeros + body


def base58check_decode(text):
    """Payload, or None when the text is not valid Base58Check."""
    try:
        raw = base58_decode_raw(text)
    except ValueError:
        return None
    if len(raw) < 4:
        return None
    payload, check = raw[:-4], raw[-4:]
    return payload if check == base58_checksum(payload) else None


_BECH32_CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"
_BECH32_GEN = [0x3B6A57B2, 0x26508E6D, 0x1EA119FA, 0x3D4233DD, 0x2A1462B3]


def _polymod(values):
    chk = 1
    for v in values:
        top = chk >> 25
        chk = (chk & 0x1FFFFFF) << 5 ^ v
        for i in range(5):
            chk ^= _BECH32_GEN[i] if ((top >> i) & 1) else 0
    return chk


def _hrp_expand(hrp):
    return [ord(c) >> 5 for c in hrp] + [0] + [ord(c) & 31 for c in hrp]


def _convert_bits(data, frm, to, pad):
    acc, bits, out = 0, 0, []
    maxv = (1 << to) - 1
    for value in data:
        acc = (acc << frm) | value
        bits += frm
        while bits >= to:
            bits -= to
            out.append((acc >> bits) & maxv)
    if pad and bits:
        out.append((acc << (to - bits)) & maxv)
    return out


def bech32_encode(hrp, program):
    data = [0] + _convert_bits(program, 8, 5, True)
    values = _hrp_expand(hrp) + data
    polymod = _polymod(values + [0] * 6) ^ 1
    checksum = [(polymod >> 5 * (5 - i)) & 31 for i in range(6)]
    return hrp + "1" + "".join(_BECH32_CHARSET[d] for d in data + checksum)


def bech32_checksum_ok(text):
    """True when the text is lowercase Bech32 with a valid checksum (witness version not checked)."""
    if text != text.lower() or "1" not in text:
        return False
    sep = text.rindex("1")
    hrp, rest = text[:sep], text[sep + 1:]
    if not hrp or len(rest) < 7 or any(c not in _BECH32_CHARSET for c in rest):
        return False
    return _polymod(_hrp_expand(hrp) + [_BECH32_CHARSET.index(c) for c in rest]) == 1


# ---------------------------------------------------------------------------------------------
# XEPAY rules
# ---------------------------------------------------------------------------------------------

def derive_seed(master, index):
    """Seed of key number `index` (crypto/src/ed25519/keypair.rs, derive_seed)."""
    return sha3(KDF_DOMAIN + master + bytes([ALGO_ED25519]) + index.to_bytes(8, "big"))


def key_at(master, index):
    seed = derive_seed(master, index)
    return seed, ed25519_public(seed)


def hash20(public_key):
    """20-byte hash of a public key (crypto/src/ed25519/address.rs, pubkey_hash20)."""
    return sha3(public_key + ADDR_SUFFIX)[:20]


def legacy_address(network, h20):
    return base58check_encode(bytes([network[4]]) + h20)


def bech32_address(network, h20):
    return bech32_encode(network[5], h20)


def u64(value):
    return value.to_bytes(8, "big")


def compute_txid(tx):
    """chain/src/types/transaction.rs, compute_txid."""
    payload = b"".join([
        tx["from"].encode(), b"\x00",
        tx["to"].encode(), b"\x00",
        u64(tx["amount"]), u64(tx["fee"]), u64(tx["nonce"]),
        tx["note"].encode(), b"\x00",
        tx["public_key"], tx["signature"], tx["next_auth_hash"],
        tx["output_script"].encode(),
    ])
    return sha3_hex(payload)


def signing_hash(tx, network):
    """chain/src/types/transaction.rs, signing_hash_for."""
    payload = "|".join([
        TX_DOMAIN,
        network[1].hex(),
        "%02x" % ALGO_ED25519,
        tx["public_key"].hex(),
        tx["from"],
        tx["to"],
        str(tx["amount"]),
        str(tx["fee"]),
        str(tx["nonce"]),
        tx["next_auth_hash"].hex(),
        tx["note"],
    ])
    return sha3_hex(payload.encode())


def new_tx(frm, to, amount, fee, nonce, note=""):
    return {"from": frm, "to": to, "amount": amount, "fee": fee, "nonce": nonce, "note": note,
            "public_key": b"", "signature": b"", "next_auth_hash": b"", "output_script": ""}


def sign_tx(tx, master, network):
    """chain/src/types/transaction.rs, sign_opt: key number == nonce, next_auth_hash from key nonce + 1."""
    seed, public = key_at(master, tx["nonce"])
    _, next_public = key_at(master, tx["nonce"] + 1)
    tx["public_key"] = public
    tx["next_auth_hash"] = hash20(next_public)
    digest = signing_hash(tx, network)
    tx["signature"] = ed25519_sign(seed, bytes.fromhex(digest))
    tx["txid"] = compute_txid(tx)
    return digest


# ---------------------------------------------------------------------------------------------
# Known answers from outside this repository. The generator refuses to write anything if one fails,
# so the pure Python code above is checked against RFC 8032, NIST and BIP-173 on every run.
# ---------------------------------------------------------------------------------------------

def self_check():
    # NIST: SHA3-256 of the empty message and of "abc".
    assert sha3_hex(b"") == "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
    assert sha3_hex(b"abc") == "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
    # RFC 8032, section 7.1, tests 1 and 2.
    seed1 = bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
    pub1 = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
    sig1 = ("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc6"
            "1e39701cf9b46bd25bf5f0595bbe24655141438e7a100b")
    assert ed25519_public(seed1).hex() == pub1
    assert ed25519_sign(seed1, b"").hex() == sig1
    assert ed25519_verify(bytes.fromhex(pub1), b"", bytes.fromhex(sig1))
    seed2 = bytes.fromhex("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb")
    pub2 = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"
    sig2 = ("92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e45"
            "8f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00")
    assert ed25519_public(seed2).hex() == pub2
    assert ed25519_sign(seed2, b"\x72").hex() == sig2
    assert not ed25519_verify(bytes.fromhex(pub2), b"\x73", bytes.fromhex(sig2))
    # BIP-173: the segwit v0 example address.
    program = bytes.fromhex("751e76e8199196d454941c45d1b3a323f1433bd6")
    assert bech32_encode("bc", program) == "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4"
    # Base58 (Bitcoin alphabet): well known raw encodings.
    assert base58_encode_raw(b"\x00\x00\x28\x7f\xb4\xcd") == "11233QC4"
    assert base58_decode_raw("11233QC4") == b"\x00\x00\x28\x7f\xb4\xcd"
    assert base58_encode_raw(b"Hello World!") == "2NEpo7TZRRrLZSi2U"


# ---------------------------------------------------------------------------------------------
# The vector files
# ---------------------------------------------------------------------------------------------

MASTERS = [
    bytes(32),
    bytes(range(32)),
    bytes([0xFF]) * 32,
    sha3(b"xepay test vector master seed"),
]

KEY_INDEXES = [0, 1, 2, 3, 255, 256, 65535, 2**32, 2**63, U64_MAX]


def vectors_sha3():
    inputs = [b"", b"abc", b"a" * 1, b"xepay"]
    for n in (31, 32, 33, 134, 135, 136, 137, 200, 271, 272, 273, 408):
        inputs.append(bytes((i * 7 + 3) % 251 for i in range(n)))
    return {
        "description": "SHA3-256 (FIPS 202). The inputs around 136 bytes are the sponge block boundaries.",
        "vectors": [{"input_hex": data.hex(), "digest": sha3_hex(data)} for data in inputs],
    }


def vectors_keys():
    out = []
    for master in MASTERS:
        keys = []
        for index in KEY_INDEXES:
            seed, public = key_at(master, index)
            keys.append({"index": str(index), "seed": seed.hex(), "public_key": public.hex(),
                         "hash20": hash20(public).hex()})
        out.append({"master_seed": master.hex(), "keys": keys})
    return {
        "description": "Key number i of a wallet: seed = SHA3-256('XEPAY_KDF_V1' || master || 0x01 || "
                       "i as 8 bytes big endian); hash20 = SHA3-256(public_key || 'addr')[0..20]. "
                       "The address of an account is made from the hash20 of key number 0.",
        "kdf_domain": KDF_DOMAIN.decode(),
        "algo_id": ALGO_ED25519,
        "address_suffix": ADDR_SUFFIX.decode(),
        "wallets": out,
    }


def sample_hash20s():
    samples = [bytes(20), bytes([0xFF]) * 20, bytes(range(1, 21))]
    for master in MASTERS:
        samples.append(hash20(key_at(master, 0)[1]))
    return samples


def mutate_char(text, position, alphabet):
    """`text` with the character at `position` replaced by another character of `alphabet`."""
    old = text[position]
    new = next(c for c in alphabet if c != old)
    return text[:position] + new + text[position + 1:]


def vectors_addresses():
    valid = []
    for h in sample_hash20s():
        entry = {"hash20": h.hex(), "networks": {}}
        for net in NETWORKS:
            entry["networks"][net[0]] = {"legacy": legacy_address(net, h), "bech32": bech32_address(net, h)}
        valid.append(entry)

    main = NETWORKS[0]
    h = sample_hash20s()[2]
    legacy = legacy_address(main, h)
    bech = bech32_address(main, h)

    base58_invalid = [
        {"address": mutate_char(legacy, 5, _B58), "reason": "one character changed: the checksum no longer matches"},
        {"address": legacy[:-1], "reason": "last character removed"},
        {"address": legacy + "1", "reason": "character appended"},
        {"address": legacy[:6] + "0" + legacy[7:], "reason": "'0' is not in the Base58 alphabet"},
        {"address": legacy[:6] + "O" + legacy[7:], "reason": "'O' is not in the Base58 alphabet"},
        {"address": legacy[:6] + "I" + legacy[7:], "reason": "'I' is not in the Base58 alphabet"},
        {"address": legacy[:6] + "l" + legacy[7:], "reason": "'l' is not in the Base58 alphabet"},
        {"address": "", "reason": "empty"},
        {"address": "1", "reason": "too short"},
    ]
    for item in base58_invalid:
        assert base58check_decode(item["address"]) is None, item

    # A valid Base58Check string of the right length but with a prefix of ANOTHER network:
    # it decodes, and it is the network check that must refuse it.
    other = legacy_address(NETWORKS[1], h)
    assert base58check_decode(other) is not None and other != legacy
    wrong_length = base58check_encode(bytes([main[4]]) + h[:19])

    bech32_invalid = []

    def add_bech(address, reason):
        bech32_invalid.append({"address": address, "reason": reason})

    add_bech(bech.upper(), "uppercase: only the lowercase form is accepted")
    add_bech(bech[:8] + bech[8].upper() + bech[9:], "mixed case")
    add_bech(mutate_char(bech, len(bech) - 1, _BECH32_CHARSET), "last character changed: bad checksum")
    add_bech(mutate_char(bech, 8, _BECH32_CHARSET), "a data character changed: bad checksum")
    add_bech(bech[:-1], "last character removed")
    add_bech(bech[:6] + "b" + bech[7:], "'b' is not in the Bech32 alphabet")
    add_bech(bech[:6] + "o" + bech[7:], "'o' is not in the Bech32 alphabet")
    add_bech("xepay" + bech[5:].replace("1", "", 1), "no separator '1'")
    add_bech("1" + bech[6:], "empty human readable part")
    add_bech("", "empty")
    add_bech("xepay1", "no data part")
    add_bech(bech + "q" * 60, "longer than 90 characters")
    add_bech(bech[:10] + "\x7f" + bech[11:], "a control character")
    # A correct checksum but witness version 1: the node only uses version 0.
    data = [1] + _convert_bits(h, 8, 5, True)
    chk = _polymod(_hrp_expand("xepay") + data + [0] * 6) ^ 1
    v1 = "xepay1" + "".join(_BECH32_CHARSET[d] for d in data + [(chk >> 5 * (5 - i)) & 31 for i in range(6)])
    assert bech32_checksum_ok(v1)
    add_bech(v1, "witness version 1 (valid checksum, but only version 0 is used)")
    for item in bech32_invalid:
        # The checksum of these strings is either wrong or the string is refused for another
        # stated reason; the ones with a valid checksum are listed explicitly.
        if item["reason"].startswith("witness version"):
            continue
        if item["address"] and item["address"] == item["address"].lower() and item["reason"].startswith(("last", "a data")):
            assert not bech32_checksum_ok(item["address"]), item

    return {
        "description": "Addresses are made from a 20-byte hash. Legacy = Base58Check(prefix || hash20) "
                       "with a 4-byte double SHA3-256 checksum. Bech32 = BIP-173 with witness version 0 "
                       "and the 20-byte hash as program (lowercase only).",
        "valid": valid,
        "base58_invalid": base58_invalid,
        "base58_other_network": {
            "address": other, "decodes_to_prefix": "%02x" % NETWORKS[1][4],
            "refused_on": "main", "reason": "valid Base58Check, but the prefix belongs to the test network",
        },
        "base58_wrong_length": {
            "address": wrong_length, "reason": "valid Base58Check with a 19-byte hash: refused, a hash is 20 bytes",
        },
        "bech32_invalid": bech32_invalid,
        "bech32_other_network": {
            "address": bech32_address(NETWORKS[1], h), "hrp": NETWORKS[1][5], "refused_on": "main",
            "reason": "valid Bech32, but the human readable part belongs to the test network",
        },
    }


def vectors_networks():
    return {
        "description": "Network parameters. The magic is the chain id in the signing hash and the first "
                       "4 bytes of every P2P message.",
        "networks": [
            {"name": n[0], "magic": n[1].hex(), "p2p_port": n[2], "rpc_port": n[3],
             "legacy_prefix": "%02x" % n[4], "bech32_hrp": n[5]}
            for n in NETWORKS
        ],
    }


def tx_record(tx, network, master, digest):
    return {
        "network": network[0],
        "master_seed": master.hex(),
        "from": tx["from"], "to": tx["to"],
        "amount": str(tx["amount"]), "fee": str(tx["fee"]), "nonce": str(tx["nonce"]),
        "note": tx["note"],
        "public_key": tx["public_key"].hex(),
        "next_auth_hash": tx["next_auth_hash"].hex(),
        "signing_hash": digest,
        "signature": tx["signature"].hex(),
        "txid": tx["txid"],
    }


def vectors_transactions():
    net = {n[0]: n for n in NETWORKS}

    def own(master, network, kind):
        h = hash20(key_at(master, 0)[1])
        return legacy_address(network, h) if kind == "legacy" else bech32_address(network, h)

    m0, m1, m2, m3 = MASTERS
    message = MESSAGE_PREFIX + b"hello xepay".hex()
    specs = [
        # (master, network, from kind, to address, amount, fee, nonce, note)
        (m0, "main", "legacy", own(m1, net["main"], "legacy"), 100_000_000, 1_000_000, 0, ""),
        (m1, "test", "bech32", own(m2, net["test"], "bech32"), 1, 1, 1, "hello"),
        (m2, "regtest", "legacy", own(m0, net["regtest"], "bech32"), 5, 7, 7, "café — 你好"),
        (m0, "main", "bech32", own(m3, net["main"], "legacy"), U64_MAX, U64_MAX, 2**32 + 5, "big numbers"),
        (m1, "main", "legacy", own(m1, net["main"], "legacy"), MIN_MESSAGE_AMOUNT, 100_000, 0, message),
        (m3, "main", "bech32", own(m0, net["main"], "bech32"), 250_000_000, 10_000, 12, "a" * 200),
        (m3, "test", "legacy", own(m0, net["test"], "legacy"), 1, 1, 0, "pipe | inside | the | note"),
    ]
    signed = []
    for master, network_name, kind, to, amount, fee, nonce, note in specs:
        network = net[network_name]
        tx = new_tx(own(master, network, kind), to, amount, fee, nonce, note)
        digest = sign_tx(tx, master, network)
        _, public = key_at(master, nonce)
        assert ed25519_verify(public, bytes.fromhex(digest), tx["signature"])
        signed.append(tx_record(tx, network, master, digest))

    probe = new_tx("probe-from", "probe-to", 1, 2, 3, "probe-note")
    probe["public_key"] = b"\x11" * 32
    probe["signature"] = b"\x22" * 64
    probe["next_auth_hash"] = b"\x33" * 20
    probes = [{"network": n[0], "txid": compute_txid(probe), "signing_hash": signing_hash(probe, n)} for n in NETWORKS]

    coinbase = []
    for note in ("", "block 1", "café"):
        cb = new_tx("COINBASE", "MINER", 0, 0, 0, note)
        coinbase.append({"note": note, "txid": compute_txid(cb)})

    return {
        "description": "Transactions. The signing hash is SHA3-256 of 'XEPAY_TX_V1|<chain id>|<algo>|<public "
                       "key hex>|<from>|<to>|<amount>|<fee>|<nonce>|<next auth hash hex>|<note>' and is signed "
                       "as 32 raw bytes. The txid is SHA3-256 of from, 0, to, 0, amount, fee, nonce (8 bytes "
                       "big endian each), note, 0, public key, signature, next auth hash, output script. Key "
                       "number n signs the transaction with nonce n and announces the hash of key n + 1.",
        "signed": signed,
        "format_probe": {
            "description": "Digests of the fixed probe transaction (from 'probe-from', to 'probe-to', amount 1, fee 2, "
                           "nonce 3, note 'probe-note', public key 0x11 x32, signature 0x22 x64, next auth hash "
                           "0x33 x20). They are part of the genesis commitment (chain/src/types/transaction.rs, format_probe).",
            "probes": probes,
        },
        "coinbase": {"description": "Transaction id of COINBASE -> MINER with amount 0 and the given note.",
                     "vectors": coinbase},
    }


FILES = {
    "sha3_256.json": vectors_sha3,
    "keys.json": vectors_keys,
    "addresses.json": vectors_addresses,
    "networks.json": vectors_networks,
    "transactions.json": vectors_transactions,
}


def render(data):
    return json.dumps(data, indent=2, ensure_ascii=True) + "\n"


def generate():
    """Name -> text of every vector file."""
    self_check()
    return {name: render(build()) for name, build in FILES.items()}


def main(argv):
    check = "--check" in argv
    unknown = [a for a in argv if a not in ("--check",)]
    if unknown:
        print("usage: generate.py [--check]", file=sys.stderr)
        return 2
    texts = generate()
    stale = []
    for name, text in texts.items():
        path = HERE / name
        if check:
            if not path.exists() or path.read_text(encoding="utf-8") != text:
                stale.append(name)
        else:
            path.write_text(text, encoding="utf-8", newline="\n")
            print("wrote %s" % path.relative_to(HERE.parent))
    if check:
        if stale:
            print("out of date: %s (run: python3 test-vectors/src/generate.py)" % ", ".join(stale), file=sys.stderr)
            return 1
        print("all %d vector files are up to date" % len(texts))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
