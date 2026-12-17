// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Checks the node against the test vectors in `test-vectors/`.
//!
//! The vectors are computed by a separate implementation (`test-vectors/src/generate.py`), so a
//! failure here means that the node and the specification disagree, or that a consensus rule
//! was changed on purpose and the vectors have to be regenerated (and the change reviewed).
//!
//! These tests read only constants and pure functions. They never touch the global network
//! setting, the data directory or the wallet, so they can run in parallel with all other tests.

use serde_json::Value;
use xepay::base58;
use xepay::bech32;
use xepay::blockchain::{bech32_hrp_for, legacy_prefix_byte_for};
use xepay::consensus::spec::Network;
use xepay::ed25519::{address, keypair::KeyPair, sign, verify};
use xepay::transaction::{self, Transaction};
use xepay_crypto::{sha3_256, sha3_256_hex};

const SHA3_JSON: &str = include_str!("../../../test-vectors/src/sha3_256.json");
const KEYS_JSON: &str = include_str!("../../../test-vectors/src/keys.json");
const ADDRESSES_JSON: &str = include_str!("../../../test-vectors/src/addresses.json");
const NETWORKS_JSON: &str = include_str!("../../../test-vectors/src/networks.json");
const TRANSACTIONS_JSON: &str = include_str!("../../../test-vectors/src/transactions.json");

fn load(text: &str) -> Value {
    serde_json::from_str(text).expect("a vector file is not valid JSON")
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("missing text field '{}' in {}", key, value))
}

fn number(value: &Value, key: &str) -> u64 {
    text(value, key)
        .parse::<u64>()
        .unwrap_or_else(|_| panic!("field '{}' is not a u64 in {}", key, value))
}

fn list<'a>(value: &'a Value, key: &str) -> &'a Vec<Value> {
    value[key]
        .as_array()
        .unwrap_or_else(|| panic!("missing list '{}'", key))
}

fn bytes(value: &Value, key: &str) -> Vec<u8> {
    hex::decode(text(value, key)).unwrap_or_else(|_| panic!("field '{}' is not hex", key))
}

fn network(name: &str) -> Network {
    Network::from_name(name).unwrap_or_else(|| panic!("unknown network '{}' in the vectors", name))
}

fn legacy(net: Network, hash20: &[u8]) -> String {
    let mut payload = vec![legacy_prefix_byte_for(net)];
    payload.extend_from_slice(hash20);
    base58::encode(&payload)
}

fn segwit(net: Network, hash20: &[u8]) -> String {
    bech32::encode(bech32_hrp_for(net), hash20).expect("bech32 encoding of a 20-byte hash")
}

#[test]
fn sha3_256_matches_the_vectors() {
    let file = load(SHA3_JSON);
    let vectors = list(&file, "vectors");
    assert!(vectors.len() >= 10, "the SHA3-256 vector file is too short");
    for v in vectors {
        let input = bytes(v, "input_hex");
        assert_eq!(
            sha3_256_hex(&input),
            text(v, "digest"),
            "input {}",
            text(v, "input_hex")
        );
        assert_eq!(hex::encode(sha3_256(&input)), text(v, "digest"));
    }
}

#[test]
fn key_derivation_matches_the_vectors() {
    let file = load(KEYS_JSON);
    let wallets = list(&file, "wallets");
    assert!(!wallets.is_empty());
    for wallet in wallets {
        let master = bytes(wallet, "master_seed");
        let kp = KeyPair::from_secret(&master).expect("wallet key");
        for key in list(wallet, "keys") {
            let index = number(key, "index");
            let derived = kp.key_at(index).expect("key_at");
            assert_eq!(
                hex::encode(derived.secret_key.as_slice()),
                text(key, "seed"),
                "seed of key {}",
                index
            );
            assert_eq!(
                hex::encode(derived.public_key.as_slice()),
                text(key, "public_key"),
                "public key {}",
                index
            );
            let hash = address::pubkey_hash20(&derived.public_key).expect("hash20");
            assert_eq!(
                hex::encode(hash),
                text(key, "hash20"),
                "hash20 of key {}",
                index
            );
            if index == 0 {
                // The wallet key itself carries the public key of key number 0.
                assert_eq!(
                    hex::encode(kp.public_key.as_slice()),
                    text(key, "public_key")
                );
            }
        }
    }
}

#[test]
fn addresses_match_the_vectors() {
    let file = load(ADDRESSES_JSON);
    for entry in list(&file, "valid") {
        let hash20 = bytes(entry, "hash20");
        for name in ["main", "test", "regtest"] {
            let net = network(name);
            let expected = &entry["networks"][name];
            assert_eq!(
                legacy(net, &hash20),
                text(expected, "legacy"),
                "legacy address on {}",
                name
            );
            assert_eq!(
                segwit(net, &hash20),
                text(expected, "bech32"),
                "bech32 address on {}",
                name
            );

            // And back: both decoders give the hash again.
            let payload = base58::decode(text(expected, "legacy")).expect("legacy decodes");
            assert_eq!(payload.len(), 21);
            assert_eq!(payload[0], legacy_prefix_byte_for(net));
            assert_eq!(&payload[1..], hash20.as_slice());
            let (hrp, program) = bech32::decode(text(expected, "bech32")).expect("bech32 decodes");
            assert_eq!(hrp, bech32_hrp_for(net));
            assert_eq!(program, hash20);
        }
    }
}

#[test]
fn invalid_addresses_are_refused() {
    let file = load(ADDRESSES_JSON);

    for item in list(&file, "base58_invalid") {
        assert!(
            base58::decode(text(item, "address")).is_none(),
            "accepted '{}' ({})",
            text(item, "address"),
            text(item, "reason")
        );
    }
    for item in list(&file, "bech32_invalid") {
        assert!(
            bech32::decode(text(item, "address")).is_none(),
            "accepted '{}' ({})",
            text(item, "address"),
            text(item, "reason")
        );
    }

    // Valid encodings that belong to another network or have a wrong length: they decode, and the
    // checks that the node applies on top of the decoding must refuse them.
    let other = &file["base58_other_network"];
    let payload = base58::decode(text(other, "address")).expect("decodes");
    assert_eq!(hex::encode([payload[0]]), text(other, "decodes_to_prefix"));
    assert_ne!(payload[0], legacy_prefix_byte_for(Network::Main));

    let wrong_length = &file["base58_wrong_length"];
    let payload = base58::decode(text(wrong_length, "address")).expect("decodes");
    assert_ne!(payload.len(), 21);

    let other = &file["bech32_other_network"];
    let (hrp, program) = bech32::decode(text(other, "address")).expect("decodes");
    assert_eq!(hrp, text(other, "hrp"));
    assert_ne!(hrp, bech32_hrp_for(Network::Main));
    assert_eq!(program.len(), 20);
}

#[test]
fn network_parameters_match_the_vectors() {
    let file = load(NETWORKS_JSON);
    let networks = list(&file, "networks");
    assert_eq!(networks.len(), 3);
    for entry in networks {
        let net = network(text(entry, "name"));
        assert_eq!(net.magic_hex(), text(entry, "magic"));
        assert_eq!(
            u64::from(net.default_port()),
            entry["p2p_port"].as_u64().unwrap()
        );
        assert_eq!(
            u64::from(net.default_rpc_port()),
            entry["rpc_port"].as_u64().unwrap()
        );
        assert_eq!(
            hex::encode([legacy_prefix_byte_for(net)]),
            text(entry, "legacy_prefix")
        );
        assert_eq!(bech32_hrp_for(net), text(entry, "bech32_hrp"));
    }
}

#[test]
fn signed_transactions_match_the_vectors() {
    let file = load(TRANSACTIONS_JSON);
    let signed = list(&file, "signed");
    assert!(signed.len() >= 5);
    for v in signed {
        let net = network(text(v, "network"));
        let master = bytes(v, "master_seed");
        let wallet = KeyPair::from_secret(&master).expect("wallet key");
        let nonce = number(v, "nonce");

        let mut tx = Transaction::new_with_note(
            text(v, "from"),
            text(v, "to"),
            number(v, "amount"),
            number(v, "fee"),
            nonce,
            text(v, "note").to_string(),
        );

        // The same steps as Transaction::sign_opt, with an explicit network (sign_opt reads the
        // network of the process, which this test must not change).
        let current = wallet.key_at(nonce).expect("current key");
        let next = wallet.key_at(nonce + 1).expect("next key");
        tx.public_key = current.public_key.clone();
        tx.next_auth_hash = address::pubkey_hash20(&next.public_key)
            .expect("next hash")
            .to_vec();
        assert_eq!(hex::encode(tx.public_key.as_slice()), text(v, "public_key"));
        assert_eq!(
            hex::encode(tx.next_auth_hash.as_slice()),
            text(v, "next_auth_hash")
        );

        let digest = tx.signing_hash_for(net);
        assert_eq!(
            digest,
            text(v, "signing_hash"),
            "signing hash of {}",
            text(v, "txid")
        );

        let message = hex::decode(&digest).expect("digest is hex");
        tx.signature = sign::sign(&current.secret_key, &message).expect("sign");
        assert_eq!(hex::encode(tx.signature.as_slice()), text(v, "signature"));
        assert!(verify::verify(&tx.public_key, &message, &tx.signature));

        assert_eq!(tx.compute_txid(), text(v, "txid"));

        // A different network must give a different signing hash (replay protection).
        for other in ["main", "test", "regtest"] {
            if other != text(v, "network") {
                assert_ne!(tx.signing_hash_for(network(other)), digest);
            }
        }
    }
}

#[test]
fn format_probe_and_coinbase_match_the_vectors() {
    let file = load(TRANSACTIONS_JSON);
    for probe in list(&file["format_probe"], "probes") {
        let net = network(text(probe, "network"));
        let (txid, signing_hash) = transaction::format_probe(net);
        assert_eq!(txid, text(probe, "txid"));
        assert_eq!(signing_hash, text(probe, "signing_hash"));
    }
    for v in list(&file["coinbase"], "vectors") {
        let tx = Transaction::coinbase(text(v, "note").to_string());
        assert_eq!(
            tx.txid,
            text(v, "txid"),
            "coinbase note '{}'",
            text(v, "note")
        );
    }
}
