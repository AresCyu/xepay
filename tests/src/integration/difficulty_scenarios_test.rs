// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Deterministic difficulty scenarios.
//!
//! Nothing here sleeps or reads the real clock for a difficulty result: every
//! scenario is a VIEW of a chain (`ts_at(height) -> timestamp in ms`) that is
//! given to `Blockchain::nbits_after_view`, the function the active chain, the
//! side branches and the historical check all use. The scenarios describe what
//! the code DOES (the retarget is by block height only, see docs/CONSENSUS.md);
//! they are not a wish list.
//!
//! The retarget never runs on Regtest, so the scenarios return early there, as
//! the other difficulty tests do.

use serial_test::serial;
use std::collections::HashMap;
use std::sync::Mutex;
use xepay::block::Block;
use xepay::blockchain::{compute_retarget, Blockchain};
use xepay::consensus::{rules, spec};
use xepay::pow;
use xepay::validation;

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

fn regtest() -> bool {
    spec::current_network() == spec::Network::Regtest
}

/// An nbits value far below the proof-of-work limit (room to ease 64x).
const START: u32 = 0x1d00ffff;
const SPACING_MS: u128 = 15_000; // the block time of the spec
const BASE_MS: u128 = 1_700_000_000_000;
const HOUR_MS: u128 = 3_600_000;

fn interval() -> u64 {
    spec::RETARGET_INTERVAL_BLOCKS
}

/// First retarget boundary after the Xephash restart.
fn first_boundary() -> u64 {
    rules::xephash_activation_height() + interval()
}

fn target_f64(nbits: u32) -> f64 {
    pow::nbits_to_target(nbits)
        .iter()
        .fold(0f64, |acc, b| acc * 256.0 + *b as f64)
}

fn ratio(old: u32, new: u32) -> f64 {
    target_f64(new) / target_f64(old)
}

/// A chain with one block every `spacing_ms`, plus `pauses`: from height `h` on,
/// every timestamp is `extra_ms` later (the chain stood still for that long
/// before block `h`).
fn view(spacing_ms: u128, pauses: Vec<(u64, u128)>) -> impl Fn(u64) -> Option<u128> {
    move |h: u64| {
        let mut ts = BASE_MS + h as u128 * spacing_ms;
        for (at, extra) in &pauses {
            if h >= *at {
                ts += *extra;
            }
        }
        Some(ts)
    }
}

// ---- normal production ----------------------------------------------------

#[test]
fn blocks_every_fifteen_seconds_keep_the_difficulty_exactly() {
    if regtest() {
        return;
    }
    let tip = first_boundary();
    let ts = view(SPACING_MS, vec![]);
    assert_eq!(Blockchain::nbits_after_view(tip, START, &ts), START);
    // Also at the next windows, and with the difficulty carried over.
    let tip2 = tip + interval();
    assert_eq!(Blockchain::nbits_after_view(tip2, START, &ts), START);
}

#[test]
fn off_a_boundary_the_difficulty_is_the_parents_whatever_the_timestamps() {
    if regtest() {
        return;
    }
    let tip = first_boundary() + 17; // not a boundary
    let crazy = view(1, vec![(tip - 3, 400 * HOUR_MS)]);
    assert_eq!(Blockchain::nbits_after_view(tip, START, &crazy), START);
}

// ---- mining stops (10 hours, 24 hours, several days) -----------------------

/// The pause happens in the middle of the window that ends at the boundary.
fn window_with_pause(pause_ms: u128) -> u32 {
    let tip = first_boundary();
    let ts = view(SPACING_MS, vec![(tip - interval() / 2, pause_ms)]);
    Blockchain::nbits_after_view(tip, START, &ts)
}

#[test]
fn a_ten_hour_stop_eases_the_next_window_by_two() {
    if regtest() {
        return;
    }
    // 10 h of silence + 10 h of blocks = 20 h for a 10 h window: 2x.
    let r = ratio(START, window_with_pause(10 * HOUR_MS));
    assert!((r - 2.0).abs() < 0.01, "got {}", r);
}

#[test]
fn a_twenty_four_hour_stop_eases_the_next_window_by_about_3_4() {
    if regtest() {
        return;
    }
    // (10 h + 24 h) / 10 h = 3.4 (the fixed point ratio floors to 870/256).
    let r = ratio(START, window_with_pause(24 * HOUR_MS));
    assert!((r - 870.0 / 256.0).abs() < 0.001, "got {}", r);
}

#[test]
fn a_stop_of_several_days_is_limited_to_4x() {
    if regtest() {
        return;
    }
    for days in [3u128, 5, 30, 365] {
        let r = ratio(START, window_with_pause(days * 24 * HOUR_MS));
        assert!((r - 4.0).abs() < 0.001, "{} days: got {}", days, r);
    }
}

#[test]
fn the_first_block_after_a_pause_is_mined_at_the_old_difficulty() {
    if regtest() {
        return;
    }
    // Not a boundary: the pause itself changes nothing, however long it was.
    let tip = rules::xephash_activation_height() + 500;
    for pause in [10 * HOUR_MS, 24 * HOUR_MS, 10 * 24 * HOUR_MS] {
        let ts = view(SPACING_MS, vec![(tip, pause)]);
        assert_eq!(Blockchain::nbits_after_view(tip, START, &ts), START);
    }
}

#[test]
fn after_a_pause_window_the_next_window_measures_only_its_own_blocks() {
    if regtest() {
        return;
    }
    let t1 = first_boundary();
    let t2 = t1 + interval();
    // The pause is inside window 1 only.
    let ts = view(SPACING_MS, vec![(t1 - interval() / 2, 10 * HOUR_MS)]);
    let n1 = Blockchain::nbits_after_view(t1, START, &ts);
    assert!(ratio(START, n1) > 1.9);
    // Window 2 ran at exactly the intended speed: its difficulty carries over.
    assert_eq!(Blockchain::nbits_after_view(t2, n1, &ts), n1);
}

// ---- clamp, limits ---------------------------------------------------------

#[test]
fn the_change_per_window_is_limited_to_4x_and_to_a_quarter() {
    if regtest() {
        return;
    }
    let tip = first_boundary();
    // 1 s blocks: far faster than intended.
    let fast = Blockchain::nbits_after_view(tip, START, &view(1_000, vec![]));
    assert!((ratio(START, fast) - 0.25).abs() < 0.001);
    // 10 minute blocks: far slower than intended.
    let slow = Blockchain::nbits_after_view(tip, START, &view(600_000, vec![]));
    assert!((ratio(START, slow) - 4.0).abs() < 0.001);
}

#[test]
fn a_long_slow_stretch_eases_by_exactly_4x_per_window_and_never_more() {
    if regtest() {
        return;
    }
    // Hashrate lost for good: blocks every 150 s (10x too slow). Every window
    // eases by the maximum, 4x, and not by the 10x the measurement asks for.
    let ts = view(150_000, vec![]);
    let mut nbits = START;
    for k in 1..=3u64 {
        let tip = rules::xephash_activation_height() + k * interval();
        let next = Blockchain::nbits_after_view(tip, nbits, &ts);
        let r = ratio(nbits, next);
        assert!((r - 4.0).abs() < 0.001, "window {}: got {}", k, r);
        nbits = next;
    }
}

#[test]
fn the_target_never_passes_the_proof_of_work_limit() {
    if regtest() {
        return;
    }
    let limit = hex::decode(xepay::consensus::pow::pow_limit()).unwrap();
    let tip = first_boundary();
    let ts = view(600_000, vec![]);
    let mut nbits = spec::current_network().genesis_nbits();
    for _ in 0..5 {
        nbits = Blockchain::nbits_after_view(tip, nbits, &ts);
        assert!(pow::nbits_to_target(nbits).as_slice() <= limit.as_slice());
    }
}

// ---- timestamps: manipulated, extreme, overflow ----------------------------

#[test]
fn up_to_five_late_blocks_at_the_end_of_a_window_do_not_move_the_difficulty() {
    if regtest() {
        return;
    }
    // The window is measured with the median time past of 11 blocks, so a
    // miner who stamps the last 5 blocks a day late gains nothing.
    let tip = first_boundary();
    let ts = view(SPACING_MS, vec![(tip - 4, 24 * HOUR_MS)]);
    assert_eq!(Blockchain::nbits_after_view(tip, START, &ts), START);
    // One late block is the same.
    let ts1 = view(SPACING_MS, vec![(tip, 24 * HOUR_MS)]);
    assert_eq!(Blockchain::nbits_after_view(tip, START, &ts1), START);
}

#[test]
fn six_late_blocks_at_the_end_of_a_window_do_move_it() {
    if regtest() {
        return;
    }
    // The median needs a majority of the 11 timestamps: 6 are enough. This is
    // the measured limit of the protection, written down so a change of the
    // rule cannot go unnoticed.
    let tip = first_boundary();
    let ts = view(SPACING_MS, vec![(tip - 5, 24 * HOUR_MS)]);
    let n = Blockchain::nbits_after_view(tip, START, &ts);
    assert!(ratio(START, n) > 3.0, "got {}", ratio(START, n));
}

#[test]
fn a_chain_whose_timestamps_go_backwards_never_eases_the_difficulty() {
    if regtest() {
        return;
    }
    // Cannot happen on a valid chain (E032); a view that says so must read as
    // "no measurement", not as a huge span.
    let tip = first_boundary();
    let back = |h: u64| -> Option<u128> { Some(BASE_MS + (tip as u128 - h as u128) * SPACING_MS) };
    assert_eq!(Blockchain::nbits_after_view(tip, START, &back), START);
}

#[test]
fn extreme_timestamps_do_not_overflow_or_panic() {
    if regtest() {
        return;
    }
    let tip = first_boundary();
    let window = interval();
    // The end of the window is at the largest possible timestamp.
    let huge_end = move |h: u64| -> Option<u128> {
        if h > tip - window {
            Some(u128::MAX)
        } else {
            Some(BASE_MS)
        }
    };
    let n = Blockchain::nbits_after_view(tip, START, &huge_end);
    assert!((ratio(START, n) - 4.0).abs() < 0.001);
    // Everything at the largest timestamp: span 0, the difficulty stays.
    let all_max = |_h: u64| -> Option<u128> { Some(u128::MAX) };
    assert_eq!(Blockchain::nbits_after_view(tip, START, &all_max), START);
    // Everything at zero.
    let zero = |_h: u64| -> Option<u128> { Some(0) };
    assert_eq!(Blockchain::nbits_after_view(tip, START, &zero), START);
    // The pure rule with the largest and the smallest inputs.
    let up = compute_retarget(START, u64::MAX, 1);
    assert!((ratio(START, up) - 4.0).abs() < 0.001);
    let down = compute_retarget(START, 1, u64::MAX);
    assert!((ratio(START, down) - 0.25).abs() < 0.001);
    assert_eq!(compute_retarget(START, u64::MAX, u64::MAX), START);
    assert_eq!(compute_retarget(START, 0, 0), START);
}

#[test]
fn a_target_at_the_limit_stays_a_valid_target() {
    if regtest() {
        return;
    }
    // The easiest value, eased again: no wrap, no zero target, not harder.
    let limit_nbits = spec::current_network().genesis_nbits();
    let eased = compute_retarget(limit_nbits, 4 * 36_000, 36_000);
    let t = pow::nbits_to_target(eased);
    assert!(
        t.iter().any(|b| *b != 0),
        "a zero target would never be met"
    );
    assert!(target_f64(eased) >= target_f64(limit_nbits) * 0.999);
}

// ---- competing branches, reorg, restart, other nodes -----------------------

#[test]
fn two_branches_with_different_timestamps_get_different_difficulties_and_each_is_stable() {
    if regtest() {
        return;
    }
    let tip = first_boundary();
    let fork = tip - interval() / 2; // inside the window
    let honest = view(SPACING_MS, vec![]);
    let stalled = view(SPACING_MS, vec![(fork + 1, 10 * HOUR_MS)]);
    let a = Blockchain::nbits_after_view(tip, START, &honest);
    let b = Blockchain::nbits_after_view(tip, START, &stalled);
    assert_eq!(a, START);
    assert!(ratio(START, b) > 1.9);
    // After a reorg back and forth the answer is the same every time: it is a
    // function of the branch, not of what the node did before.
    for _ in 0..3 {
        assert_eq!(Blockchain::nbits_after_view(tip, START, &honest), a);
        assert_eq!(Blockchain::nbits_after_view(tip, START, &stalled), b);
    }
}

#[test]
fn a_fork_below_the_window_shares_the_window_start_with_both_branches() {
    if regtest() {
        return;
    }
    let tip = first_boundary();
    let fork = tip - interval() - 20; // below the window start
                                      // Both branches share every block up to `fork`; they differ afterwards.
    let shared = move |h: u64| BASE_MS + h as u128 * SPACING_MS;
    let a = move |h: u64| -> Option<u128> {
        Some(if h <= fork {
            shared(h)
        } else {
            shared(h) + 5 * HOUR_MS
        })
    };
    let b = move |h: u64| -> Option<u128> { Some(shared(h)) };
    // Branch A shifts the window start AND its end by the same amount, so the
    // measured span (and the result) is the same on both branches.
    assert_eq!(
        Blockchain::nbits_after_view(tip, START, &a),
        Blockchain::nbits_after_view(tip, START, &b)
    );
}

#[test]
fn two_nodes_with_the_same_blocks_compute_the_same_difficulty() {
    if regtest() {
        return;
    }
    let tip = first_boundary();
    let f = view(
        SPACING_MS,
        vec![(tip - 700, 7 * HOUR_MS), (tip - 100, HOUR_MS)],
    );
    // Node 1 reads from a function, node 2 from a table filled in another order.
    let mut table: HashMap<u64, u128> = HashMap::new();
    for h in (0..=tip).rev() {
        table.insert(h, f(h).unwrap());
    }
    let g = |h: u64| table.get(&h).copied();
    assert_eq!(
        Blockchain::nbits_after_view(tip, START, &f),
        Blockchain::nbits_after_view(tip, START, &g)
    );
}

/// Header-only chain with the timestamps of `ts`.
fn blocks_from(ts: &dyn Fn(u64) -> Option<u128>, tip: u64) -> Vec<Block> {
    let genesis = Block::genesis();
    let mut blocks = vec![genesis.clone()];
    for i in 1..=tip {
        let mut b = genesis.clone();
        b.index = i;
        b.transactions.clear();
        b.timestamp = ts(i).unwrap();
        blocks.push(b);
    }
    blocks
}

#[test]
#[serial]
fn a_restart_after_a_retarget_gives_the_same_difficulty() {
    if regtest() {
        return;
    }
    with_temp_datadir(|| {
        let tip = first_boundary();
        // Blocks twice as fast as intended: the target halves. (A pause would ease the
        // target, but the restart difficulty is the proof-of-work limit, which cannot ease.)
        let ts = view(SPACING_MS / 2, vec![]);
        let blocks = blocks_from(&ts, tip);
        let start = rules::xephash_start_nbits();

        // Node that has been running: the whole chain, difficulty recomputed.
        // (Dropped before the "restart": two chains cannot hold the state database.)
        let running_nbits = {
            let mut running = Blockchain::new();
            running.chain = blocks.clone();
            for b in running.chain.iter_mut().skip(1) {
                b.nbits = start;
            }
            running.adjust_difficulty();
            running.nbits
        };

        // The same node after a restart: blocks loaded again, same computation.
        let mut restarted = Blockchain::new();
        restarted.chain = blocks;
        for b in restarted.chain.iter_mut().skip(1) {
            b.nbits = start;
        }
        restarted.adjust_difficulty();

        assert_eq!(running_nbits, restarted.nbits);
        assert!(ratio(start, running_nbits) < 0.6, "the window was measured");
        // And the same as the view the side branches use.
        let direct = Blockchain::nbits_after_view(tip, start, &ts);
        assert_eq!(running_nbits, direct);
    });
}

// ---- headers: the range at a boundary is exactly the clamp -----------------

fn header_after(prev: &Block, nbits: u32) -> Block {
    let mut h = prev.clone();
    h.index = prev.index + 1;
    h.nbits = nbits;
    h
}

fn boundary_parent() -> Block {
    let mut prev = Block::genesis();
    prev.index = first_boundary();
    prev.nbits = START;
    prev
}

#[test]
fn a_header_after_a_boundary_may_use_the_whole_clamp_range_and_nothing_else() {
    if regtest() {
        return;
    }
    let prev = boundary_parent();
    let ok = |n: u32| validation::rule_header_nbits_path(&prev, &header_after(&prev, n)).is_ok();
    // Exactly the 0.25x and 4x of the retarget rule, and no change at all.
    assert!(ok(compute_retarget(START, 250, 1000)));
    assert!(ok(compute_retarget(START, 4000, 1000)));
    assert!(ok(START));
    // Every nbits the retarget can produce is accepted.
    for span in [1u64, 20_000, 36_000, 50_000, 100_000, 1_000_000] {
        assert!(ok(compute_retarget(START, span, 36_000)), "span {}", span);
    }
    // A hair above 4x (the old slack allowed up to 4.06x) is refused ...
    assert!(!ok(0x1d040000));
    // ... and so is a target below a quarter (the old slack allowed 0.19x).
    assert!(!ok(0x1d003333));
}

#[test]
fn a_header_inside_a_window_must_repeat_the_parents_nbits() {
    if regtest() {
        return;
    }
    let mut prev = boundary_parent();
    prev.index += 5; // not a boundary
    assert!(validation::rule_header_nbits_path(&prev, &header_after(&prev, START)).is_ok());
    let e =
        validation::rule_header_nbits_path(&prev, &header_after(&prev, 0x1d01ffff)).unwrap_err();
    assert_eq!(e.code, "E063");
}

// ---- block timestamps ------------------------------------------------------

fn parent_with_timestamp(ts: u128) -> Block {
    let mut p = Block::genesis();
    p.index = 10;
    p.timestamp = ts;
    p
}

fn child_with_timestamp(parent: &Block, ts: u128) -> Block {
    let mut c = parent.clone();
    c.index = parent.index + 1;
    c.timestamp = ts;
    c
}

#[test]
fn a_timestamp_before_the_parent_is_refused() {
    let now = xepay::utils::now_millis();
    let parent = parent_with_timestamp(now);
    let err = validation::rule_block_timestamp_monotonic(
        &parent,
        &child_with_timestamp(&parent, now - 1),
    )
    .unwrap_err();
    assert_eq!(err.code, "E032");
    let zero =
        validation::rule_block_timestamp_monotonic(&parent, &child_with_timestamp(&parent, 0))
            .unwrap_err();
    assert_eq!(zero.code, "E032");
    // Equal to the parent is allowed.
    assert!(validation::rule_block_timestamp_monotonic(
        &parent,
        &child_with_timestamp(&parent, now)
    )
    .is_ok());
}

#[test]
fn a_timestamp_far_in_the_future_is_refused_and_a_near_one_is_accepted() {
    let now = xepay::utils::now_millis();
    let parent = parent_with_timestamp(now - 15_000);
    let limit = rules::max_future_block_time_at(11) as u128 * 1000;
    let far = child_with_timestamp(&parent, now + limit + 100_000);
    assert_eq!(
        validation::rule_block_timestamp_monotonic(&parent, &far)
            .unwrap_err()
            .code,
        "E050"
    );
    let near = child_with_timestamp(&parent, now + limit / 2);
    assert!(validation::rule_block_timestamp_monotonic(&parent, &near).is_ok());
}

#[test]
fn a_block_built_on_a_parent_stamped_ahead_of_our_clock_is_still_valid() {
    // The parent is 5 minutes ahead of this clock: allowed (limit is 10 min).
    let now = xepay::utils::now_millis();
    let ahead = now + 300_000;
    let parent = parent_with_timestamp(ahead);

    let raw = Block::new_for(
        parent.index + 1,
        parent.hash.clone(),
        0,
        0,
        START,
        Vec::new(),
        "miner".to_string(),
        0,
    )
    .expect("block");
    // Stamped with the local clock alone, the block is refused by every node.
    assert_eq!(
        validation::rule_block_timestamp_monotonic(&parent, &raw)
            .unwrap_err()
            .code,
        "E032"
    );

    // With the floor the builders apply, it is valid and stays consistent.
    let fixed = raw.with_min_timestamp(parent.timestamp);
    assert_eq!(fixed.timestamp, parent.timestamp);
    assert!(validation::rule_block_timestamp_monotonic(&parent, &fixed).is_ok());
    assert!(validation::rule_block_coinbase_consistent(&fixed).is_ok());
    assert_eq!(fixed.hash, fixed.calculate_hash());
}

#[test]
fn the_timestamp_floor_leaves_a_later_timestamp_alone() {
    let now = xepay::utils::now_millis();
    let raw = Block::new_for(
        11,
        String::new(),
        0,
        0,
        START,
        Vec::new(),
        "miner".to_string(),
        0,
    )
    .expect("block");
    let before = (raw.timestamp, raw.coinbase_txid.clone());
    let same = raw.with_min_timestamp(now.saturating_sub(60_000));
    assert_eq!((same.timestamp, same.coinbase_txid.clone()), before);
}
