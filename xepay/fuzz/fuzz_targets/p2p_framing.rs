// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Feeds arbitrary bytes to the P2P frame reader (magic, command, length, checksum, payload).

#![no_main]

use libfuzzer_sys::fuzz_target;
use xepay::p2p::framing::read_message;

fuzz_target!(|data: &[u8]| {
    let mut reader = data;
    // Read frames until the input is used up or a frame is refused.
    while !reader.is_empty() {
        match read_message(&mut reader) {
            Ok(_) => {}
            Err(_) => break,
        }
    }
});
