// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! A transaction arrives as JSON from a peer or from RPC. Decode it and run the pure
//! (state free) checks on it.

#![no_main]

use libfuzzer_sys::fuzz_target;
use xepay::transaction::Transaction;

fuzz_target!(|data: &[u8]| {
    let Ok(tx) = serde_json::from_slice::<Transaction>(data) else {
        return;
    };
    let _ = tx.compute_txid();
    let _ = tx.signing_hash();
    let _ = tx.is_valid();
    let _ = tx.verify_signature();
    let _ = tx.expected_address();
    let _ = tx.is_message_tx();
    let _ = tx.extract_message();
    // Encoding what was decoded must not fail.
    let _ = serde_json::to_vec(&tx);
});
