// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Address and Base58 / Bech32 decoding of text typed by a user or sent by a peer.

#![no_main]

use libfuzzer_sys::fuzz_target;
use xepay::ed25519::address;
use xepay::{base58, bech32};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = base58::decode_raw(text);
    let _ = base58::decode(text);
    let _ = bech32::decode(text);
    let _ = address::verify_legacy_address(text);
    let _ = address::verify_bech32_address(text);
    let _ = address::address_hash20(text);
});
