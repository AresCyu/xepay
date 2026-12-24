// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Protection against blocks with a false or distant timestamp.
//!
//! What the node enforces (consensus, unchanged here): a block is not earlier
//! than its parent (E032) and not more than `max_future_block_time_at` seconds
//! ahead of the local clock (E050).
//!
//! What this file adds (node policy, no consensus change): a block that is only a
//! little ahead of the local clock WAITS for it instead of being rejected, and the
//! peer that relayed it is not punished (`BlockOutcome::Deferred`,
//! `SyncState::take_due_future_blocks`).
//!
//! The clock is never moved: `future_verdict` and `take_due_future_blocks` take
//! the "now" as an argument, and the blocks are built with timestamps relative to
//! the real clock with a margin of minutes. No test sleeps.

use serial_test::serial;
use std::sync::Mutex;
use xepay::block::Block;
use xepay::blockchain::{median_time_past, Blockchain};
use xepay::consensus::rules;
use xepay::p2p::sync::{
    future_verdict, rollback_to_height, BlockOutcome, FutureVerdict, SyncState,
    FUTURE_BLOCK_WAIT_SECS, MAX_FUTURE_BLOCKS,
};
use xepay::pow;
use xepay::utils::now_millis;
use xepay::validation;

use super::branch_support::{mine_for_pow, miner_address};

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

fn limit_secs(height: u64) -> u64 {
    rules::max_future_block_time_at(height)
}

/// The same block with the timestamp `ts_ms` and a valid proof of work for it.
fn remined_at(block: &Block, ts_ms: u128) -> Block {
    assert!(
        ts_ms > block.timestamp,
        "the helper only moves a timestamp forward"
    );
    assert!(
        !rules::xephash_active(block.index),
        "this helper searches the header-hash rule only"
    );
    let mut b = block.clone().with_min_timestamp(ts_ms);
    b.nonce = 0;
    loop {
        b.hash = b.calculate_hash();
        if pow::block_meets_pow(&b) {
            return b;
        }
        b.nonce = b.nonce.checked_add(1).expect("nonce space exhausted");
    }
}

/// A node at height 1 and the valid block 2 that would follow, as a peer sends it.
fn node_and_next_block() -> (Blockchain, Block) {
    let mut chain = Blockchain::new();
    let miner = miner_address();
    let _b1 = mine_for_pow(&mut chain, &miner);
    let b2 = mine_for_pow(&mut chain, &miner);
    rollback_to_height(&mut chain, 1).expect("rollback to block 1");
    assert_eq!(chain.height(), 1);
    (chain, b2)
}

// ---- 1. a normal timestamp is accepted --------------------------------------

#[test]
#[serial]
fn a_block_with_a_normal_timestamp_is_accepted() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let parent = chain.chain[1].clone();
        assert!(validation::rule_block_timestamp_monotonic(&parent, &b2).is_ok());
        let mut sync = SyncState::new();
        let out = SyncState::process_block(&mut chain, b2, Some(1), &mut sync).expect("process");
        assert_eq!(out, BlockOutcome::Connected);
        assert_eq!(chain.height(), 2);
        assert!(sync.future_blocks.is_empty());
    });
}

// ---- 2./3. too far ahead: wait, and check again when the clock allows ----------

#[test]
#[serial]
fn a_block_too_far_ahead_waits_and_is_not_rejected() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let ts = now_millis() + (limit_secs(2) as u128 + 300) * 1000; // 5 minutes past the limit
        let early = remined_at(&b2, ts);
        // The consensus rule does refuse it today ...
        let parent = chain.chain[1].clone();
        assert_eq!(
            validation::rule_block_timestamp_monotonic(&parent, &early)
                .unwrap_err()
                .code,
            "E050"
        );
        // ... but the node only waits: no rejection, nothing stored as invalid.
        let mut sync = SyncState::new();
        let out = SyncState::process_block(&mut chain, early.clone(), Some(7), &mut sync)
            .expect("process");
        assert_eq!(out, BlockOutcome::Deferred);
        assert_eq!(chain.height(), 1, "the chain did not move");
        assert_eq!(sync.future_blocks.len(), 1);
        assert!(sync.side_chain_pool.is_empty());
        assert!(sync.orphan_pool.is_empty());
        // The same block again is not kept twice.
        let again =
            SyncState::process_block(&mut chain, early, Some(8), &mut sync).expect("process");
        assert_eq!(again, BlockOutcome::Deferred);
        assert_eq!(sync.future_blocks.len(), 1);
    });
}

#[test]
#[serial]
fn a_waiting_block_comes_back_when_the_clock_allows_it() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let limit = limit_secs(2) as u128;
        let ts = now_millis() + (limit + 300) * 1000;
        let early = remined_at(&b2, ts);
        let mut sync = SyncState::new();
        SyncState::process_block(&mut chain, early.clone(), Some(7), &mut sync).expect("process");

        // Now: still ahead of the limit, nothing is returned and nothing is lost.
        assert!(sync.take_due_future_blocks(now_millis()).is_empty());
        assert_eq!(sync.future_blocks.len(), 1);
        // One millisecond before the clock allows it: still waiting.
        let allowed_at = ts - limit * 1000;
        assert!(sync.take_due_future_blocks(allowed_at - 1).is_empty());
        assert_eq!(sync.future_blocks.len(), 1);
        // When the clock reaches `ts - limit`, the block is returned to be
        // validated again (in full, by `process_block`), and the pool is empty.
        let due = sync.take_due_future_blocks(allowed_at);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].block.hash, early.hash);
        assert_eq!(due[0].from_peer, Some(7));
        assert!(sync.future_blocks.is_empty());
        assert_eq!(
            future_verdict(ts, allowed_at, limit as u64),
            FutureVerdict::Current
        );
    });
}

#[test]
#[serial]
fn a_block_far_beyond_the_waiting_horizon_is_still_rejected() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let beyond = (limit_secs(2) + FUTURE_BLOCK_WAIT_SECS + 600) as u128;
        let far = remined_at(&b2, now_millis() + beyond * 1000);
        let mut sync = SyncState::new();
        match SyncState::process_block(&mut chain, far, Some(1), &mut sync).expect("process") {
            BlockOutcome::Invalid { code, .. } => assert_eq!(code, "E050"),
            other => panic!("expected E050, got {:?}", other),
        }
        assert!(sync.future_blocks.is_empty());
        assert_eq!(chain.height(), 1);
    });
}

#[test]
#[serial]
fn junk_in_the_future_does_not_fill_the_waiting_pool() {
    with_temp_datadir(|| {
        let (mut chain, b2) = node_and_next_block();
        let ts = now_millis() + (limit_secs(2) as u128 + 300) * 1000;
        let mut sync = SyncState::new();

        // No proof of work for its claimed difficulty.
        let mut no_work = remined_at(&b2, ts);
        no_work.hash = "f".repeat(64);
        match SyncState::process_block(&mut chain, no_work, Some(1), &mut sync).expect("process") {
            BlockOutcome::Invalid { .. } => {}
            other => panic!("expected a rejection, got {:?}", other),
        }
        // Work for a difficulty other than the one the tip calls for.
        let mut other_bits = b2.clone();
        other_bits.nbits = chain.nbits ^ 1; // a different, still easy, difficulty
        let easy = remined_at(&other_bits, ts);
        match SyncState::process_block(&mut chain, easy, Some(1), &mut sync).expect("process") {
            BlockOutcome::Invalid { .. } => {}
            other => panic!("expected a rejection, got {:?}", other),
        }
        assert!(sync.future_blocks.is_empty());
    });
}

#[test]
fn the_waiting_pool_is_bounded_and_keeps_no_duplicates() {
    let mut sync = SyncState::new();
    for i in 0..(MAX_FUTURE_BLOCKS + 5) {
        let mut b = Block::genesis();
        b.index = 5;
        b.hash = format!("hash{}", i);
        assert!(sync.defer_future_block(b, None));
    }
    assert_eq!(sync.future_blocks.len(), MAX_FUTURE_BLOCKS);
    // The oldest entries made room.
    assert!(sync.future_blocks.iter().all(|f| f.block.hash != "hash0"));
    // A block that already waits is not added again.
    let mut dup = Block::genesis();
    dup.hash = format!("hash{}", MAX_FUTURE_BLOCKS + 4);
    assert!(!sync.defer_future_block(dup, None));
    assert_eq!(sync.future_blocks.len(), MAX_FUTURE_BLOCKS);
}

// ---- 8. clocks that differ between nodes -----------------------------------------

#[test]
fn the_clock_of_a_node_only_decides_how_long_a_block_waits() {
    let limit = 600u64; // the consensus limit in seconds
    let now: u128 = 1_800_000_000_000;
    let ts = now + 900_000; // 15 minutes ahead of this node
                            // A node whose clock is right sees the block as early ...
    assert_eq!(future_verdict(ts, now, limit), FutureVerdict::Wait);
    // ... a node whose clock is 10 minutes ahead accepts it at once ...
    assert_eq!(
        future_verdict(ts, now + 600_000, limit),
        FutureVerdict::Current
    );
    // ... and a node whose clock is an hour BEHIND waits, it does not call it invalid.
    assert_eq!(
        future_verdict(ts, now - 3_600_000, limit),
        FutureVerdict::Wait
    );
    // Only a block further ahead than limit + wait is a rejection.
    let edge = now + (limit + FUTURE_BLOCK_WAIT_SECS) as u128 * 1000;
    assert_eq!(future_verdict(edge, now, limit), FutureVerdict::Wait);
    assert_eq!(future_verdict(edge + 1, now, limit), FutureVerdict::TooFar);
    // The limit itself is still allowed, to the millisecond.
    let at_limit = now + limit as u128 * 1000;
    assert_eq!(future_verdict(at_limit, now, limit), FutureVerdict::Current);
    assert_eq!(
        future_verdict(at_limit + 1, now, limit),
        FutureVerdict::Wait
    );
    // Extreme values do not overflow.
    assert_eq!(
        future_verdict(u128::MAX, u128::MAX, limit),
        FutureVerdict::Current
    );
    assert_eq!(
        future_verdict(0, u128::MAX, u64::MAX),
        FutureVerdict::Current
    );
    assert_eq!(
        future_verdict(u128::MAX, 0, u64::MAX),
        FutureVerdict::TooFar
    );
    assert_eq!(future_verdict(u128::MAX, 0, 600), FutureVerdict::TooFar);
}

// ---- timestamps and the median time past: what the code does today ----------------

#[test]
#[serial]
fn a_timestamp_not_earlier_than_the_parent_is_never_below_the_median_time_past() {
    with_temp_datadir(|| {
        // The consensus rule is "not earlier than the PARENT" (E032). On a valid chain
        // the timestamps never go back, so the parent has the largest timestamp of
        // the last 11 blocks and the median of those 11 is never above it. A block
        // that passes E032 therefore also satisfies "not below the median time past".
        let base = now_millis() - 3_600_000;
        let mut chain = Blockchain::new();
        let genesis = chain.chain[0].clone();
        for i in 1..=11u64 {
            let mut b = genesis.clone();
            b.index = i;
            b.transactions.clear();
            b.timestamp = base + i as u128 * 15_000;
            chain.chain.push(b);
        }
        let parent = chain.chain.last().unwrap().clone();
        let mtp_secs = median_time_past(&chain);
        let mut cand = parent.clone();
        cand.index = parent.index + 1;
        for offset in [0u128, 1, 15_000, 120_000] {
            cand.timestamp = parent.timestamp + offset;
            assert!(validation::rule_block_timestamp_monotonic(&parent, &cand).is_ok());
            assert!((cand.timestamp / 1000) as i64 >= mtp_secs);
        }
        // And one earlier than the parent is refused, even when it is above the median.
        cand.timestamp = parent.timestamp - 1;
        assert!(
            (cand.timestamp / 1000) as i64 >= mtp_secs,
            "above the median"
        );
        assert_eq!(
            validation::rule_block_timestamp_monotonic(&parent, &cand)
                .unwrap_err()
                .code,
            "E032"
        );
    });
}

#[test]
#[serial]
fn the_present_rule_accepts_a_timestamp_equal_to_the_median_time_past() {
    with_temp_datadir(|| {
        // The one place where "not earlier than the parent" is weaker than a strict
        // "greater than the median time past": a block whose timestamp equals the
        // parent's while at least 6 of the last 11 blocks carry that same timestamp.
        // This test records today's behaviour; it does not call it right or wrong.
        let t = now_millis() - 600_000;
        let mut chain = Blockchain::new();
        let genesis = chain.chain[0].clone();
        for i in 1..=11u64 {
            let mut b = genesis.clone();
            b.index = i;
            b.transactions.clear();
            b.timestamp = t;
            chain.chain.push(b);
        }
        let parent = chain.chain.last().unwrap().clone();
        let mut cand = parent.clone();
        cand.index = parent.index + 1;
        cand.timestamp = t;
        assert_eq!(median_time_past(&chain), (t / 1000) as i64);
        assert!(validation::rule_block_timestamp_monotonic(&parent, &cand).is_ok());
    });
}

// ---- 9./10. genesis and history ------------------------------------------------------

#[test]
#[serial]
fn genesis_and_block_hashes_are_the_same_before_and_after_a_replay() {
    with_temp_datadir(|| {
        let genesis_fresh = Block::genesis();
        let mut chain = Blockchain::new();
        assert_eq!(chain.chain[0].hash, genesis_fresh.hash);
        assert_eq!(genesis_fresh.hash, genesis_fresh.calculate_hash());

        let miner = miner_address();
        let b1 = mine_for_pow(&mut chain, &miner);
        let b2 = mine_for_pow(&mut chain, &miner);
        let b3 = mine_for_pow(&mut chain, &miner);
        let before: Vec<String> = chain.chain.iter().map(|b| b.hash.clone()).collect();
        for b in &chain.chain {
            assert_eq!(b.hash, b.calculate_hash(), "block {}", b.index);
        }

        // Roll back and bring the same blocks in again through the network path.
        assert_eq!(b1.hash, chain.chain[1].hash);
        rollback_to_height(&mut chain, 1).expect("rollback");
        let mut sync = SyncState::new();
        for b in [b2, b3] {
            let out = SyncState::process_block(&mut chain, b, Some(1), &mut sync).expect("process");
            assert_eq!(out, BlockOutcome::Connected);
        }
        let after: Vec<String> = chain.chain.iter().map(|b| b.hash.clone()).collect();
        assert_eq!(before, after, "no hash changed");
        assert_eq!(
            chain.chain[0].hash, genesis_fresh.hash,
            "genesis is identical"
        );
    });
}
