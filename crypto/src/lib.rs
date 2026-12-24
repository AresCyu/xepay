// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Cryptographic primitives for XEPAY: SHA3, Xephash, wallet encryption, Ed25519
//! keys and signatures, Base58 and Bech32.

// Wallet encryption needs aes-gcm/pbkdf2/sha2, so it is behind the `full` feature.
#[cfg(feature = "full")]
pub mod encryption;
// The hash re-export module only forwards the hex helper, so it is gated too.
#[cfg(feature = "full")]
pub mod hash;
pub mod sha3;
#[cfg(feature = "full")]
pub mod transport;
pub mod xephash;

// Keys, signatures and address encodings. They need `ed25519-dalek` and `rand`
// (and the hex helper), so they are behind the `full` feature too: a build
// with `default-features = false` stays free of external dependencies.
#[cfg(feature = "full")]
pub mod base58;
#[cfg(feature = "full")]
pub mod bech32;
#[cfg(feature = "full")]
pub mod ed25519;

#[cfg(feature = "full")]
pub use encryption::{aes_decrypt, aes_encrypt, derive_key, try_derive_key};
#[cfg(feature = "full")]
pub use hash::sha3_256_hex;
pub use sha3::{sha3_256, Sha3_256, SHA3_256_OUTPUT_SIZE};
