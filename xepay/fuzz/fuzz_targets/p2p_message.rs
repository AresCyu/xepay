// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Feeds arbitrary bytes to the P2P message decoder, once for every known command.
//! The decoder must return `Ok` or `Err` and never panic, hang or allocate without bound.

#![no_main]

use libfuzzer_sys::fuzz_target;
use xepay::p2p::message::Message;

const COMMANDS: [&str; 16] = [
    "version",
    "verack",
    "inv",
    "getdata",
    "notfound",
    "getheaders",
    "headers",
    "block",
    "tx",
    "addr",
    "getaddr",
    "ping",
    "pong",
    "reject",
    "sendheaders",
    "unknown-command",
];

fuzz_target!(|data: &[u8]| {
    let Some((first, payload)) = data.split_first() else {
        return;
    };
    // The first byte picks the command, the rest is the payload.
    let command = COMMANDS[*first as usize % COMMANDS.len()];
    if let Ok(message) = Message::deserialize(command, payload) {
        // A message that decodes must also encode again without panicking.
        let _ = message.serialize();
        let _ = message.command();
    }
});
