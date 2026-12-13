// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Inventory management for the XEPAY peer-to-peer network.

use std::collections::{HashSet, VecDeque};

use crate::p2p::message::{InvType, Inventory};

/// Most block hashes that are remembered. When the limit is reached the
/// OLDEST hash is forgotten. Without a limit the sets grow with every
/// transaction and every announcement a peer ever sends (a peer can add up to
/// 50,000 new hashes with one `notfound` message), until the node runs out of
/// memory. A forgotten hash is only asked for once more and then refused as a
/// duplicate by the normal checks.
pub const MAX_KNOWN_BLOCKS: usize = 100_000;

/// Most transaction ids that are remembered (see `MAX_KNOWN_BLOCKS`).
pub const MAX_KNOWN_TXS: usize = 200_000;

/// A set of hashes with a size limit and first-in-first-out eviction.
#[derive(Debug, Default)]
struct BoundedSet {
    set: HashSet<String>,
    order: VecDeque<String>,
    limit: usize,
}

impl BoundedSet {
    fn with_limit(limit: usize) -> Self {
        BoundedSet {
            set: HashSet::new(),
            order: VecDeque::new(),
            limit: limit.max(1),
        }
    }

    fn contains(&self, hash: &str) -> bool {
        self.set.contains(hash)
    }

    /// Returns `true` when the hash was not in the set.
    fn insert(&mut self, hash: &str) -> bool {
        if self.set.contains(hash) {
            return false;
        }
        while self.set.len() >= self.limit {
            match self.order.pop_front() {
                Some(old) => {
                    self.set.remove(&old);
                }
                None => break,
            }
        }
        self.set.insert(hash.to_string());
        self.order.push_back(hash.to_string());
        true
    }

    fn len(&self) -> usize {
        self.set.len()
    }
}

/// Tracks block and transaction hashes that have already been seen (bounded).
#[derive(Debug)]
pub struct InventoryManager {
    known_blocks: BoundedSet,
    known_txs: BoundedSet,
}

impl Default for InventoryManager {
    fn default() -> Self {
        Self::new()
    }
}

impl InventoryManager {
    pub fn new() -> Self {
        InventoryManager {
            known_blocks: BoundedSet::with_limit(MAX_KNOWN_BLOCKS),
            known_txs: BoundedSet::with_limit(MAX_KNOWN_TXS),
        }
    }

    pub fn has_block(&self, hash: &str) -> bool {
        self.known_blocks.contains(hash)
    }

    pub fn has_tx(&self, txid: &str) -> bool {
        self.known_txs.contains(txid)
    }

    pub fn add_block(&mut self, hash: &str) -> bool {
        self.known_blocks.insert(hash)
    }

    pub fn add_tx(&mut self, txid: &str) -> bool {
        self.known_txs.insert(txid)
    }

    /// Add an inventory item. Return `true` if the item was not seen before.
    pub fn add(&mut self, inv: &Inventory) -> bool {
        match inv.inv_type {
            InvType::Block => self.add_block(&inv.hash),
            InvType::Transaction => self.add_tx(&inv.hash),
        }
    }

    /// Filter the given items and return only those that have not been seen.
    pub fn filter_new(&self, items: &[Inventory]) -> Vec<Inventory> {
        items
            .iter()
            .filter(|inv| match inv.inv_type {
                InvType::Block => !self.has_block(&inv.hash),
                InvType::Transaction => !self.has_tx(&inv.hash),
            })
            .cloned()
            .collect()
    }

    pub fn block_count(&self) -> usize {
        self.known_blocks.len()
    }

    pub fn tx_count(&self) -> usize {
        self.known_txs.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sets_never_grow_past_their_limit() {
        let mut inv = InventoryManager::new();
        for i in 0..(MAX_KNOWN_BLOCKS + 500) {
            assert!(inv.add_block(&format!("{:064x}", i)));
        }
        assert_eq!(inv.block_count(), MAX_KNOWN_BLOCKS);
        // The oldest hashes were forgotten, the newest are still known.
        assert!(!inv.has_block(&format!("{:064x}", 0)));
        assert!(inv.has_block(&format!("{:064x}", MAX_KNOWN_BLOCKS + 499)));
    }

    #[test]
    fn a_hash_that_is_known_is_not_added_twice() {
        let mut inv = InventoryManager::new();
        assert!(inv.add_tx("aa"));
        assert!(!inv.add_tx("aa"));
        assert_eq!(inv.tx_count(), 1);
    }

    #[test]
    fn the_transaction_set_is_bounded_too() {
        let mut inv = InventoryManager::new();
        for i in 0..(MAX_KNOWN_TXS + 10) {
            inv.add_tx(&format!("{:064x}", i));
        }
        assert_eq!(inv.tx_count(), MAX_KNOWN_TXS);
    }
}
