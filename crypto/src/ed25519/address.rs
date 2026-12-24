// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Address and auth-hash derivation for XEPAY using Ed25519 public keys.
//!
//! The 20-byte hash of a public key is used twice:
//! * the address of an account is the encoding of the hash of key number 0
//!   (the address never changes), and
//! * the auth hash of an account is the hash of the key that may sign its
//!   next transaction (it changes after every transaction).

use crate::base58;
use crate::bech32;
use crate::sha3_256;

use super::{AUTH_HASH_SIZE, PUBLIC_KEY_SIZE};

// The network (legacy prefix byte, Bech32 prefix) is NOT known here: this crate
// does not depend on the node. Every function that needs it takes it as an
// argument; the node wraps them in `keys/address.rs` with the prefixes of the
// network it runs on.

/// The 20-byte hash of a public key (`sha3_256(public_key || "addr")[..20]`).
pub fn pubkey_hash20(public_key: &[u8]) -> Result<[u8; AUTH_HASH_SIZE], String> {
    if public_key.len() != PUBLIC_KEY_SIZE {
        return Err(format!(
            "public key must be {} bytes, got {}",
            PUBLIC_KEY_SIZE,
            public_key.len()
        ));
    }

    // key bytes followed by the domain tag (explicit buffer, no mixed array types)
    let mut payload: Vec<u8> = Vec::with_capacity(public_key.len() + 4);
    payload.extend_from_slice(public_key);
    payload.extend_from_slice(b"addr");
    let digest = sha3_256(&payload);
    digest
        .get(..AUTH_HASH_SIZE)
        .and_then(|h| <[u8; AUTH_HASH_SIZE]>::try_from(h).ok())
        .ok_or_else(|| "hash is shorter than the auth hash size".to_string())
}

/// Legacy (Base58Check) address of a public key, with the given prefix byte.
pub fn address_from_public_key(public_key: &[u8], legacy_prefix: u8) -> Result<String, String> {
    let hash20 = pubkey_hash20(public_key)?;

    let mut body = vec![legacy_prefix];
    body.extend_from_slice(&hash20);

    Ok(base58::encode(&body))
}

pub fn verify_legacy_address(address: &str, legacy_prefix: u8) -> bool {
    let payload = match base58::decode(address) {
        Some(p) => p,
        None => return false,
    };
    if payload.len() != 21 {
        return false;
    }
    payload[0] == legacy_prefix
}

/// Bech32 address of a public key, with the given prefix (human-readable part).
pub fn address_from_public_key_bech32(public_key: &[u8], hrp: &str) -> Result<String, String> {
    let hash20 = pubkey_hash20(public_key)?;
    bech32::encode(hrp, &hash20)
}

pub fn verify_bech32_address(address: &str, hrp: &str) -> bool {
    match bech32::decode(address) {
        // SECURITY FIX: also require the 20-byte hash length, otherwise
        // addresses with arbitrary payload sizes created junk accounts.
        Some((decoded_hrp, data)) => decoded_hrp == hrp && data.len() == 20,
        None => false,
    }
}

/// The 20-byte hash that an address (either format) was made from. A brand
/// new account has not rotated yet, so this is also its first auth hash.
pub fn address_hash20(address: &str, legacy_prefix: u8, hrp: &str) -> Option<[u8; AUTH_HASH_SIZE]> {
    if let Some((decoded_hrp, data)) = bech32::decode(address) {
        if decoded_hrp == hrp && data.len() == AUTH_HASH_SIZE {
            return <[u8; AUTH_HASH_SIZE]>::try_from(data.as_slice()).ok();
        }
    }
    if let Some(payload) = base58::decode(address) {
        if payload.len() == AUTH_HASH_SIZE + 1 && payload.first() == Some(&legacy_prefix) {
            return payload
                .get(1..)
                .and_then(|h| <[u8; AUTH_HASH_SIZE]>::try_from(h).ok());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; PUBLIC_KEY_SIZE] = [7u8; PUBLIC_KEY_SIZE];

    #[test]
    fn a_legacy_address_checks_against_its_own_prefix_only() {
        let addr = address_from_public_key(&KEY, 0x41).unwrap();
        assert!(verify_legacy_address(&addr, 0x41));
        assert!(!verify_legacy_address(&addr, 0x42));
        assert_eq!(
            address_hash20(&addr, 0x41, "xp"),
            Some(pubkey_hash20(&KEY).unwrap())
        );
        assert_eq!(address_hash20(&addr, 0x42, "xp"), None);
    }

    #[test]
    fn a_bech32_address_checks_against_its_own_prefix_only() {
        let addr = address_from_public_key_bech32(&KEY, "xp").unwrap();
        assert!(verify_bech32_address(&addr, "xp"));
        assert!(!verify_bech32_address(&addr, "tx"));
        assert_eq!(
            address_hash20(&addr, 0x41, "xp"),
            Some(pubkey_hash20(&KEY).unwrap())
        );
        assert_eq!(address_hash20(&addr, 0x41, "tx"), None);
    }

    #[test]
    fn a_public_key_of_the_wrong_size_is_an_error() {
        assert!(pubkey_hash20(&[1u8; 31]).is_err());
        assert!(address_from_public_key(&[1u8; 33], 0x41).is_err());
    }
}
