// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! ASERT difficulty rule (`consensus/src/asert.rs`).
//!
//! The rule is implemented but NOT active on any network (`MAIN_ASERT` and
//! `TEST_ASERT` are `None`), so these tests call the pure functions with an
//! explicit anchor and an explicit proof-of-work limit. They do not touch the
//! chain, the clock or the network selection. The known-answer vectors come from
//! `scripts/src/asert_ref.py --print-rust`; `tests/src/repo/test_asert.py` fails
//! when the two differ.

use xepay::consensus::asert::{self, AsertParams};
use xepay::consensus::spec::Network;
use xepay::pow;

const SPACING: i128 = 15;
const HALF_LIFE: i128 = 3_600;

/// `POW_LIMIT_MAIN` (`00000fff` followed by 28 bytes of `ff`).
fn main_limit() -> [u8; 32] {
    let mut l = [0xffu8; 32];
    l[0] = 0;
    l[1] = 0;
    l[2] = 0x0f;
    l
}

fn rule(anchor_nbits: u32, time_diff: i128, height_diff: i128) -> u32 {
    asert::next_nbits(
        anchor_nbits,
        time_diff,
        height_diff,
        SPACING,
        HALF_LIFE,
        &main_limit(),
    )
}

fn target_f64(nbits: u32) -> f64 {
    pow::nbits_to_target(nbits)
        .iter()
        .fold(0.0f64, |acc, b| acc * 256.0 + f64::from(*b))
}

// (name, anchor nbits, time_diff, height_diff, expected nbits)
const VECTORS: &[(&str, u32, i128, i128, u32)] = &[
    ("on_schedule", 0x1d00ffff, 1500, 100, 0x1d00ffff),
    ("one_half_life_late", 0x1d00ffff, 5100, 100, 0x1d01fffe),
    ("one_half_life_early", 0x1d00ffff, -2100, 100, 0x1c7fff80),
    ("two_half_lives_late", 0x1d00ffff, 10800, 240, 0x1d03fffc),
    ("half_of_a_half_life_late", 0x1d00ffff, 2550, 50, 0x1d016a00),
    (
        "quarter_of_a_half_life_early",
        0x1d00ffff,
        -150,
        50,
        0x1d00d747,
    ),
    ("fraction_cubic_term", 0x1c0a1234, 1339, 7, 0x1c0cc587),
    (
        "very_late_hits_the_limit",
        0x1d00ffff,
        1440150,
        10,
        0x1e0fffff,
    ),
    (
        "very_early_hits_the_floor",
        0x1d00ffff,
        0,
        96000,
        0x01010000,
    ),
    (
        "easy_anchor_cannot_pass_the_limit",
        0x1e0fffff,
        3750,
        10,
        0x1e0fffff,
    ),
    ("first_block_after_anchor", 0x1d123456, 0, 0, 0x1d123456),
];

#[test]
fn known_answer_vectors_match_the_reference_model() {
    for (name, anchor, time_diff, height_diff, expected) in VECTORS {
        assert_eq!(
            rule(*anchor, *time_diff, *height_diff),
            *expected,
            "vector {}",
            name
        );
    }
}

#[test]
fn asert_is_not_active_on_any_network() {
    // A release that activates ASERT sets an anchor and changes this test
    // together with docs/ASERT_DIFFICULTY.md and the soft fork announcement.
    for net in [Network::Main, Network::Test, Network::Regtest] {
        assert!(asert::params_for(net).is_none(), "{:?}", net);
    }
    assert!(!asert::active_after(0));
    assert!(!asert::active_after(u64::MAX));
    assert_eq!(
        asert::nbits_from_view(
            1_000_000,
            &|_| Some(1_700_000_000_000),
            &|_| Some(0x1d00ffff),
            15
        ),
        None
    );
    assert_eq!(
        asert::header_nbits_ok(1_000_000, 0x1d00ffff, 0x1d00ffff, 15),
        None
    );
    assert_eq!(asert::validate_params(), Ok(()));
}

#[test]
fn a_chain_on_schedule_keeps_its_target() {
    for height_diff in [0i128, 1, 2, 100, 10_000, 5_000_000] {
        assert_eq!(
            rule(0x1d00ffff, SPACING * height_diff, height_diff),
            0x1d00ffff
        );
    }
}

#[test]
fn one_half_life_of_delay_doubles_the_target_and_of_surplus_halves_it() {
    let base = target_f64(0x1d00ffff);
    let late = target_f64(rule(0x1d00ffff, SPACING * 100 + HALF_LIFE, 100));
    let early = target_f64(rule(0x1d00ffff, SPACING * 100 - HALF_LIFE, 100));
    assert!(
        (late / base - 2.0).abs() < 0.002,
        "late ratio {}",
        late / base
    );
    assert!(
        (early / base - 0.5).abs() < 0.001,
        "early ratio {}",
        early / base
    );
}

#[test]
fn the_target_is_monotone_in_the_delay() {
    let mut last = 0.0f64;
    for k in -200i128..=200 {
        let t = target_f64(rule(0x1d00ffff, SPACING * 100 + k * 97, 100));
        assert!(t >= last, "not monotone at {}", k);
        last = t;
    }
}

#[test]
fn the_target_never_leaves_one_to_the_limit() {
    let limit = target_f64(asert::next_nbits(
        0x1e0fffff,
        i128::MAX / 2,
        0,
        SPACING,
        HALF_LIFE,
        &main_limit(),
    ));
    assert!(limit <= target_f64(0x1e0fffff) + 1.0);
    let floor = rule(0x1d00ffff, 0, i128::MAX / 1_000_000);
    assert_eq!(pow::nbits_to_target(floor)[31], 1);
    assert!(pow::nbits_to_target(floor)[..31].iter().all(|b| *b == 0));
}

#[test]
fn a_timestamp_pushed_ten_minutes_ahead_moves_the_target_by_about_twelve_percent() {
    // The most a miner can do with one timestamp: the future limit is 600 s.
    let base = target_f64(rule(0x1d00ffff, SPACING * 1000, 1000));
    let pushed = target_f64(rule(0x1d00ffff, SPACING * 1000 + 600, 1000));
    let ratio = pushed / base;
    assert!(ratio > 1.11 && ratio < 1.13, "ratio {}", ratio);
}

fn setting() -> AsertParams {
    AsertParams {
        activation_height: 101, // the anchor is block 100
        half_life_secs: 3_600,
    }
}

const BASE_MS: u128 = 1_700_000_000_000;

/// A branch whose block `i` carries `0x1d00ffff` up to the anchor (100) and is
/// stamped `15 s * i` after the base, plus `extra_secs` from height 200 on.
fn view_from(extra_secs: u128) -> (impl Fn(u64) -> Option<u128>, impl Fn(u64) -> Option<u32>) {
    let ts = move |i: u64| -> Option<u128> {
        if i > 400 {
            return None;
        }
        let extra = if i >= 200 { extra_secs * 1000 } else { 0 };
        Some(BASE_MS + u128::from(i) * 15_000 + extra)
    };
    let nb = |i: u64| -> Option<u32> {
        if i > 400 {
            None
        } else {
            Some(0x1d00ffff)
        }
    };
    (ts, nb)
}

#[test]
fn the_first_asert_block_carries_the_anchor_nbits_and_a_branch_on_schedule_keeps_it() {
    let p = setting();
    let (ts, nb) = view_from(0);
    let limit = main_limit();
    // tip = the anchor (block 100): the next block is the first ASERT block.
    assert_eq!(
        asert::nbits_from_view_in(&p, 100, &ts, &nb, 15, &limit),
        Some(0x1d00ffff)
    );
    // On schedule the target stays.
    assert_eq!(
        asert::nbits_from_view_in(&p, 150, &ts, &nb, 15, &limit),
        Some(0x1d00ffff)
    );
    assert_eq!(
        asert::nbits_from_view_in(&p, 400, &ts, &nb, 15, &limit),
        Some(0x1d00ffff)
    );
}

#[test]
fn a_view_that_is_below_the_anchor_or_incomplete_gives_no_answer() {
    let p = setting();
    let (ts, nb) = view_from(0);
    let limit = main_limit();
    assert_eq!(
        asert::nbits_from_view_in(&p, 99, &ts, &nb, 15, &limit),
        None
    );
    assert_eq!(
        asert::nbits_from_view_in(&p, 401, &ts, &nb, 15, &limit),
        None
    );
    let no_anchor = |i: u64| -> Option<u32> {
        if i == 100 {
            None
        } else {
            Some(0x1d00ffff)
        }
    };
    assert_eq!(
        asert::nbits_from_view_in(&p, 150, &ts, &no_anchor, 15, &limit),
        None
    );
}

#[test]
fn a_late_tip_follows_the_known_answer_of_the_rule() {
    // Block 200 is 3600 s late: the same inputs as the vector
    // "one_half_life_late" (anchor 100, tip 200, time_diff 15 * 100 + 3600).
    let p = setting();
    let (ts, nb) = view_from(3_600);
    assert_eq!(
        asert::nbits_from_view_in(&p, 200, &ts, &nb, 15, &main_limit()),
        Some(0x1d01fffe)
    );
    // Blocks before the delay (tip 199) are still on schedule.
    assert_eq!(
        asert::nbits_from_view_in(&p, 199, &ts, &nb, 15, &main_limit()),
        Some(0x1d00ffff)
    );
}

#[test]
fn a_zero_spacing_returns_the_anchor_nbits() {
    let p = setting();
    let (ts, nb) = view_from(99_999);
    assert_eq!(
        asert::nbits_from_view_in(&p, 300, &ts, &nb, 0, &main_limit()),
        Some(0x1d00ffff)
    );
}

#[test]
fn header_check_first_block_is_exact_and_later_ones_follow_the_bound() {
    let p = setting();
    let limit = main_limit();
    let ok = |prev_index: u64, prev: u32, n: u32| {
        asert::header_nbits_ok_in(&p, prev_index, prev, n, 15, &limit)
    };
    // Below the anchor ASERT does not apply.
    assert_eq!(ok(99, 0x1d00ffff, 0x1d00ffff), None);
    // The parent is the anchor: exactly the anchor's nbits.
    assert_eq!(ok(100, 0x1d00ffff, 0x1d00ffff), Some(true));
    assert_eq!(ok(100, 0x1d00ffff, 0x1d01fffe), Some(false));
    assert_eq!(ok(100, 0x1d00ffff, 0x1c7fff80), Some(false));
    // Later: unchanged, a little harder (within two blocks), or any easier value
    // up to the limit are accepted; a clearly harder one and a zero target are not.
    assert_eq!(ok(150, 0x1d00ffff, 0x1d00ffff), Some(true));
    assert_eq!(ok(150, 0x1d00ffff, 0x1d00fff0), Some(true));
    assert_eq!(ok(150, 0x1d00ffff, 0x1d01fffe), Some(true));
    assert_eq!(ok(150, 0x1d00ffff, 0x1e0fffff), Some(true));
    assert_eq!(ok(150, 0x1d00ffff, 0x1c7fff80), Some(false));
    assert_eq!(ok(150, 0x1d00ffff, 0x1d00d747), Some(false));
    assert_eq!(ok(150, 0x1d00ffff, 0x00000000), Some(false));
    // Above the proof-of-work limit.
    assert_eq!(ok(150, 0x1d00ffff, 0x1f00ffff), Some(false));
}

#[test]
fn the_none_setting_is_valid_and_the_anchor_is_the_parent_of_the_first_asert_block() {
    // `validate_params` looks at the real constants (`None` today). The anchor is
    // the block before the activation height.
    assert_eq!(asert::validate_params(), Ok(()));
    assert_eq!(setting().anchor_height(), 100);
    assert_eq!(
        AsertParams {
            activation_height: 0,
            half_life_secs: 1
        }
        .anchor_height(),
        0
    );
}

/// Deterministic model of a chain: after every block the next one takes
/// `15 * D / share` seconds, where `D` is the target of the anchor divided by
/// the current target (difficulty relative to the anchor) and `share` the part
/// of the hashrate that is left. Returns (block, seconds since the anchor, block
/// time, D) per block.
fn simulate(share: f64, blocks: u64) -> Vec<(u64, i128, i128, f64)> {
    let anchor = 0x1d00ffffu32;
    let anchor_target = target_f64(anchor);
    let mut t: i128 = 0;
    let mut out = Vec::new();
    for k in 0..blocks {
        let n = rule(anchor, t, i128::from(k));
        let d = anchor_target / target_f64(n);
        let dt = ((15.0 * d / share).round() as i128).max(1);
        t += dt;
        out.push((k, t, dt, d));
    }
    out
}

#[test]
fn an_80_percent_loss_of_hashrate_is_answered_within_hours() {
    // The running window rule needs about 50 hours for this loss
    // (docs/DIFFICULTY_AUDIT.md, `scripts/src/difficulty_sim.py`).
    let run = simulate(0.2, 700);
    let back = run
        .iter()
        .find(|(_, _, dt, _)| *dt <= 19)
        .expect("block times must come back to about 15 s");
    assert!(back.0 <= 600, "back at block {}", back.0);
    assert!(back.1 <= 5 * 3_600, "back after {} s", back.1);
    // No overshoot: the difficulty ends near the new equilibrium (about 0.2).
    let last = run.last().unwrap();
    assert!(last.3 > 0.15 && last.3 < 0.30, "final D {}", last.3);
    assert!(last.2 >= 12 && last.2 <= 20, "final block time {}", last.2);
}

#[test]
fn a_five_fold_gain_of_hashrate_is_answered_without_a_long_run_of_fast_blocks() {
    let run = simulate(5.0, 2_500);
    let back = run
        .iter()
        .find(|(_, _, dt, _)| *dt >= 12)
        .expect("block times must come back to about 15 s");
    assert!(back.0 <= 1_200, "back at block {}", back.0);
    let last = run.last().unwrap();
    assert!(last.3 > 4.3 && last.3 < 5.4, "final D {}", last.3);
    assert!(last.2 >= 12 && last.2 <= 18, "final block time {}", last.2);
}

#[test]
fn the_difficulty_stays_put_on_a_chain_that_runs_on_schedule() {
    let run = simulate(1.0, 500);
    for (_, _, dt, d) in run {
        assert_eq!(dt, 15);
        assert!((d - 1.0).abs() < 1e-9, "D {}", d);
    }
}
