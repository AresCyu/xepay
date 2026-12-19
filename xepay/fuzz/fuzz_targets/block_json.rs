// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! A block arrives as JSON from a peer. Decode it and compute its hashes.

#![no_main]

use libfuzzer_sys::fuzz_target;
use xepay::block::Block;

fuzz_target!(|data: &[u8]| {
    let Ok(block) = serde_json::from_slice::<Block>(data) else {
        return;
    };
    let _ = block.calculate_hash();
    let _ = block.seal_hash();
    let _ = serde_json::to_vec(&block);
});
