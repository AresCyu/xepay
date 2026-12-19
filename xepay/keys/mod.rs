// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The node's view of keys and addresses.
//!
//! The primitives (Ed25519 keys, signing, verification, Base58, Bech32 and the
//! address derivation) are in the crate `crypto/` (`xepay_crypto`). What is
//! left here is the part that needs to know which network the node runs on:
//! the address prefixes. The old paths `xepay::ed25519`, `xepay::base58` and
//! `xepay::bech32` are re-exported from `lib.rs`.

pub mod ed25519;
