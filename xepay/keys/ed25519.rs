// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! `xepay::ed25519`: the Ed25519 module of the crate `xepay_crypto`, with the
//! network-aware `address` module of the node next to it.

pub use xepay_crypto::ed25519::{
    keypair, sign, verify, ALGO_ED25519, ALGO_FALCON_512, AUTH_HASH_SIZE, KDF_DOMAIN,
    PUBLIC_KEY_SIZE, SECRET_KEY_SIZE, SIGNATURE_SIZE,
};

#[path = "address.rs"]
pub mod address;
