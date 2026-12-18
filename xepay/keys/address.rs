// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Addresses of the network this node runs on (see `consensus::spec`).
//!
//! The same functions as in `xepay_crypto::ed25519::address`, with the legacy
//! prefix byte and the Bech32 prefix of the current network filled in.

use xepay_crypto::ed25519::address as primitives;
use xepay_crypto::ed25519::AUTH_HASH_SIZE;

use crate::blockchain;

pub use primitives::pubkey_hash20;

pub fn address_from_public_key(public_key: &[u8]) -> Result<String, String> {
    primitives::address_from_public_key(public_key, blockchain::legacy_prefix_byte())
}

pub fn verify_legacy_address(address: &str) -> bool {
    primitives::verify_legacy_address(address, blockchain::legacy_prefix_byte())
}

pub fn address_from_public_key_bech32(public_key: &[u8]) -> Result<String, String> {
    primitives::address_from_public_key_bech32(public_key, blockchain::bech32_hrp())
}

pub fn verify_bech32_address(address: &str) -> bool {
    primitives::verify_bech32_address(address, blockchain::bech32_hrp())
}

/// The 20-byte hash that an address (either format) was made from. A brand
/// new account has not rotated yet, so this is also its first auth hash.
pub fn address_hash20(address: &str) -> Option<[u8; AUTH_HASH_SIZE]> {
    primitives::address_hash20(
        address,
        blockchain::legacy_prefix_byte(),
        blockchain::bech32_hrp(),
    )
}
