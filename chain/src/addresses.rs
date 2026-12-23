// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The list of addresses a chain has seen (`Blockchain::addresses`).
//!
//! The list is rebuilt from the blocks at start-up and after a reorganization. It used to be
//! rebuilt with `Vec::contains` for every miner, sender and receiver, which is quadratic: with a
//! few hundred thousand blocks and a few thousand addresses the node spent seconds, and after a
//! reorganization it did so while holding the write lock of the chain. This function keeps the
//! same list in the same order (first appearance) and looks addresses up in a set.

use crate::block::Block;
use crate::validation;
use std::collections::HashSet;

/// The entry every list starts with: the pseudo address of the genesis allocation.
pub const GENESIS_ENTRY: &str = "GENESIS";

fn note(out: &mut Vec<String>, seen: &mut HashSet<String>, address: &str) {
    if address.is_empty() || seen.contains(address) {
        return;
    }
    seen.insert(address.to_string());
    out.push(address.to_string());
}

/// `seed` followed by every address of `blocks` that is not in it yet: the miner of each block,
/// then the sender and the receiver of each ordinary transaction (coinbase and genesis
/// transactions are skipped), in the order of first appearance.
pub fn collect(blocks: &[Block], seed: Vec<String>) -> Vec<String> {
    let mut seen: HashSet<String> = seed.iter().cloned().collect();
    let mut out = seed;
    for block in blocks {
        note(&mut out, &mut seen, &block.mined_for);
        for tx in &block.transactions {
            if validation::is_special_tx(tx) {
                continue;
            }
            note(&mut out, &mut seen, &tx.from);
            note(&mut out, &mut seen, &tx.to);
        }
    }
    out
}

/// The list of a whole chain: `GENESIS_ENTRY` first, then `collect`.
pub fn of_chain(blocks: &[Block]) -> Vec<String> {
    collect(blocks, vec![GENESIS_ENTRY.to_string()])
}
