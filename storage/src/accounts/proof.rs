// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Merkle proofs of the state trie (`getaccountproof`, `docs/LIGHT_CLIENT_PROOFS.md`).
//!
//! A proof is the list of the RLP-encoded trie nodes on the path from the root to
//! the key (`StateTrie::prove`). `verify` needs only the state root (taken from a
//! block header), the key and the proof: it hashes every node, checks that it is the
//! one its parent points to, and follows the path of the key. The result is either
//! the value hash of the leaf (the key is in the state) or `None` (the key is
//! proven to be absent). Nothing here reads the chain or the database, so a light
//! client can run the same code.

use rlp::Rlp;
use xepay_crypto::sha3_256;

use super::trie::{empty_root, key_nibbles, Hash32};

/// Decode a hex-prefix path: (is a leaf, nibbles).
fn decode_hex_prefix(bytes: &[u8]) -> Result<(bool, Vec<u8>), String> {
    let first = *bytes.first().ok_or_else(|| "empty path".to_string())?;
    let flag = first >> 4;
    if flag > 3 {
        return Err("bad path flag".to_string());
    }
    let leaf = flag & 2 != 0;
    let odd = flag & 1 != 0;
    let mut nibbles = Vec::with_capacity(bytes.len() * 2);
    if odd {
        nibbles.push(first & 0x0f);
    } else if first & 0x0f != 0 {
        return Err("bad path padding".to_string());
    }
    for b in &bytes[1..] {
        nibbles.push(b >> 4);
        nibbles.push(b & 0x0f);
    }
    Ok((leaf, nibbles))
}

fn to_hash(bytes: &[u8]) -> Result<Hash32, String> {
    if bytes.len() != 32 {
        return Err("a node reference is not 32 bytes".to_string());
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(bytes);
    Ok(out)
}

/// Check `proof` for `key` against `root`.
///
/// * `Ok(Some(value))`: the key is in the trie with that value hash.
/// * `Ok(None)`: the key is not in the trie (a valid proof of absence).
/// * `Err`: the proof does not belong to this root, or is malformed or has extra nodes.
pub fn verify(root: &Hash32, key: &Hash32, proof: &[Vec<u8>]) -> Result<Option<Hash32>, String> {
    if proof.is_empty() {
        // Only an empty trie has an empty proof.
        return if *root == empty_root() {
            Ok(None)
        } else {
            Err("an empty proof does not match a non-empty trie".to_string())
        };
    }
    let nibs = key_nibbles(key);
    let mut expected = *root;
    let mut pos = 0usize; // nibbles of the key consumed so far
    for (i, node) in proof.iter().enumerate() {
        let last = i + 1 == proof.len();
        if sha3_256(node) != expected {
            return Err(format!(
                "node {} does not hash to the reference of its parent",
                i
            ));
        }
        let rlp = Rlp::new(node);
        let count = rlp.item_count().map_err(|e| format!("node {}: {}", i, e))?;
        match count {
            2 => {
                let path = rlp
                    .at(0)
                    .and_then(|r| r.data().map(|d| d.to_vec()))
                    .map_err(|e| format!("node {}: {}", i, e))?;
                let item = rlp
                    .at(1)
                    .and_then(|r| r.data().map(|d| d.to_vec()))
                    .map_err(|e| format!("node {}: {}", i, e))?;
                let (leaf, nibbles) = decode_hex_prefix(&path)?;
                let matches =
                    pos + nibbles.len() <= 64 && nibs[pos..pos + nibbles.len()] == nibbles[..];
                if leaf {
                    if !last {
                        return Err("nodes after a leaf".to_string());
                    }
                    if matches && pos + nibbles.len() == 64 {
                        return Ok(Some(to_hash(&item)?));
                    }
                    return Ok(None); // the leaf belongs to another key
                }
                if !matches {
                    if !last {
                        return Err("nodes after the path left the trie".to_string());
                    }
                    return Ok(None);
                }
                if last {
                    return Err("the proof ends at an extension".to_string());
                }
                pos += nibbles.len();
                expected = to_hash(&item)?;
            }
            17 => {
                if pos >= 64 {
                    return Err("the path is longer than a key".to_string());
                }
                let child = rlp
                    .at(nibs[pos] as usize)
                    .and_then(|r| r.data().map(|d| d.to_vec()))
                    .map_err(|e| format!("node {}: {}", i, e))?;
                if child.is_empty() {
                    if !last {
                        return Err("nodes after an empty slot".to_string());
                    }
                    return Ok(None);
                }
                if last {
                    return Err("the proof ends at a branch".to_string());
                }
                expected = to_hash(&child)?;
                pos += 1;
            }
            _ => return Err(format!("node {} has {} items", i, count)),
        }
    }
    Err("the proof ends before the path does".to_string())
}

#[cfg(test)]
mod tests {
    use super::super::trie::StateTrie;
    use super::*;

    fn k(i: u64) -> Hash32 {
        sha3_256(&i.to_be_bytes())
    }
    fn v(i: u64) -> Hash32 {
        sha3_256(&(i ^ 0xdead_beef).to_be_bytes())
    }

    fn filled(n: u64) -> StateTrie {
        let mut t = StateTrie::new();
        for i in 0..n {
            t.set(k(i), v(i));
        }
        t
    }

    /// Known answer from `clients/python/xepay_proof.py` (reference trie): 12 leaves,
    /// key(i) = SHA3-256(i as 8 bytes big-endian), value(i) = SHA3-256((i ^ 0xdeadbeef) as 8 bytes).
    const KNOWN_ROOT: &str = "146bcc7a3e504b2f22a2000500e2a7955cf4599c69c185d61d1075694e6073d1";
    const KNOWN_PROOF_3: &[&str] = &[
        "f90111a0e1f0f340900983e400ee8b42eac1fa042d60759d851370aface4cde1c389eeeba0f411382d99ad84a493ebeb69ac8efad9850b590116658e7cefa8cbdd532ca0d18080a001f8b4aa39350a556c14d28da41762fdc6c224f92498d19a30d725e4f659c92280a0d5b2cb4502e855fc8da78c44f8934e19f19f4989eeddcfcf9bc8c9c33fe711b180a04be7fbdf2865d8d8d23f2505e5b822e8016dac36bc802f9e45382aa149a5005c80808080a09c8a5ba2908538ca699fc49c30e0b4f5dafa662976a7c16f17ada9012a6b19e4a0407cf5162a225e0e33582be3cf5b37b5a1db77e5f2208b5105607a6887a9d059a03658a579698806c02a3fee8033429e2e54fb68176fae1b9191bf036036e05b1680",
        "f87180a01c58fcb4e963cadbaabc7f53c65209c93367c9bfe504276c49c75eb4555cc30080808080a0423c32fef54bf4ac250831ba9fb7c1e8da3e8773cc57450214573941d880b1cc8080808080a037a661b290abbce794874bc02c529147d378f51c77f345cbb9b95d632470c70080808080",
        "f842a02068e462f883aceacb1d43ef89160eaa6fda8a421c85f89a8c37fe80be5069daa0f3b8b50da84b7d15bb97dddb31fd17480ae3c8731d04ed678d909e0749e8eee6",
    ];
    const KNOWN_PROOF_1000: &[&str] = &[
        "f90111a0e1f0f340900983e400ee8b42eac1fa042d60759d851370aface4cde1c389eeeba0f411382d99ad84a493ebeb69ac8efad9850b590116658e7cefa8cbdd532ca0d18080a001f8b4aa39350a556c14d28da41762fdc6c224f92498d19a30d725e4f659c92280a0d5b2cb4502e855fc8da78c44f8934e19f19f4989eeddcfcf9bc8c9c33fe711b180a04be7fbdf2865d8d8d23f2505e5b822e8016dac36bc802f9e45382aa149a5005c80808080a09c8a5ba2908538ca699fc49c30e0b4f5dafa662976a7c16f17ada9012a6b19e4a0407cf5162a225e0e33582be3cf5b37b5a1db77e5f2208b5105607a6887a9d059a03658a579698806c02a3fee8033429e2e54fb68176fae1b9191bf036036e05b1680",
    ];

    fn from_hex(text: &str) -> Vec<u8> {
        hex::decode(text).expect("hex in the test vector")
    }

    #[test]
    fn known_answer_of_the_reference_model() {
        let mut t = filled(12);
        assert_eq!(hex::encode(t.root()), KNOWN_ROOT);
        let root = t.root();
        let want3: Vec<Vec<u8>> = KNOWN_PROOF_3.iter().map(|n| from_hex(n)).collect();
        let want_absent: Vec<Vec<u8>> = KNOWN_PROOF_1000.iter().map(|n| from_hex(n)).collect();
        assert_eq!(t.prove(&k(3)), want3);
        assert_eq!(t.prove(&k(1000)), want_absent);
        assert_eq!(verify(&root, &k(3), &want3), Ok(Some(v(3))));
        assert_eq!(verify(&root, &k(1000), &want_absent), Ok(None));
    }

    #[test]
    fn an_empty_trie_proves_absence_with_no_nodes() {
        let mut t = StateTrie::new();
        let root = t.root();
        assert_eq!(t.prove(&k(1)), Vec::<Vec<u8>>::new());
        assert_eq!(verify(&root, &k(1), &[]), Ok(None));
        assert!(verify(&[7u8; 32], &k(1), &[])
            .expect_err("an empty proof needs an empty trie")
            .contains("empty proof"));
    }

    #[test]
    fn a_single_leaf_trie() {
        let mut t = filled(1);
        let root = t.root();
        let proof = t.prove(&k(0));
        assert_eq!(proof.len(), 1);
        assert_eq!(verify(&root, &k(0), &proof), Ok(Some(v(0))));
        // Another key meets the same leaf and is proven absent.
        assert_eq!(verify(&root, &k(1), &t.prove(&k(1))), Ok(None));
    }

    #[test]
    fn every_present_key_verifies_with_its_value() {
        let mut t = filled(300);
        let root = t.root();
        for i in 0..300 {
            let proof = t.prove(&k(i));
            assert_eq!(verify(&root, &k(i), &proof), Ok(Some(v(i))), "key {}", i);
        }
    }

    #[test]
    fn absent_keys_verify_as_absent() {
        let mut t = filled(300);
        let root = t.root();
        for i in 1000..1100 {
            let proof = t.prove(&k(i));
            assert_eq!(verify(&root, &k(i), &proof), Ok(None), "key {}", i);
        }
    }

    #[test]
    fn a_proof_does_not_verify_against_another_root_or_key() {
        let mut t = filled(100);
        let root = t.root();
        let proof = t.prove(&k(5));
        assert!(verify(&[1u8; 32], &k(5), &proof)
            .expect_err("another root")
            .contains("does not hash"));
        // The proof of key 5 cannot prove another present key's value.
        assert_ne!(verify(&root, &k(6), &proof), Ok(Some(v(6))));
    }

    #[test]
    fn a_changed_node_a_cut_proof_and_extra_nodes_are_refused() {
        let mut t = filled(100);
        let root = t.root();
        let proof = t.prove(&k(5));
        assert!(proof.len() >= 2);
        let mut bad = proof.clone();
        let last = bad.len() - 1;
        let n = bad[last].len();
        bad[last][n - 1] ^= 1;
        assert!(verify(&root, &k(5), &bad)
            .expect_err("changed node")
            .contains("does not hash"));
        assert!(verify(&root, &k(5), &proof[..proof.len() - 1])
            .expect_err("cut proof")
            .contains("ends at"));
        let mut extra = proof.clone();
        extra.push(proof[0].clone());
        assert!(verify(&root, &k(5), &extra)
            .expect_err("extra node")
            .contains("nodes after a leaf"));
        assert!(verify(&root, &k(5), &[vec![0xc0]])
            .expect_err("wrong node")
            .contains("does not hash"));
    }

    #[test]
    fn the_proof_follows_updates_and_removals() {
        let mut t = filled(60);
        t.set(k(3), v(777));
        t.remove(&k(4));
        let root = t.root();
        assert_eq!(verify(&root, &k(3), &t.prove(&k(3))), Ok(Some(v(777))));
        assert_eq!(verify(&root, &k(4), &t.prove(&k(4))), Ok(None));
        assert_eq!(verify(&root, &k(5), &t.prove(&k(5))), Ok(Some(v(5))));
    }

    #[test]
    fn hex_prefix_decoding_round_trips_the_known_vectors() {
        assert_eq!(
            decode_hex_prefix(&[0x00, 0x12, 0x34]),
            Ok((false, vec![1, 2, 3, 4]))
        );
        assert_eq!(decode_hex_prefix(&[0x11, 0x23]), Ok((false, vec![1, 2, 3])));
        assert_eq!(
            decode_hex_prefix(&[0x20, 0x12, 0x34]),
            Ok((true, vec![1, 2, 3, 4]))
        );
        assert_eq!(decode_hex_prefix(&[0x31, 0x23]), Ok((true, vec![1, 2, 3])));
        assert_eq!(decode_hex_prefix(&[]), Err("empty path".to_string()));
        assert_eq!(decode_hex_prefix(&[0x41]), Err("bad path flag".to_string()));
        assert_eq!(
            decode_hex_prefix(&[0x05]),
            Err("bad path padding".to_string())
        );
    }
}
