// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! ASERT difficulty rule (absolutely scheduled exponentially rising targets).
//!
//! STATUS: implemented and tested, NOT ACTIVE. `MAIN_ASERT` and `TEST_ASERT` are
//! `None`, so every network keeps the height-based window rule of
//! `Blockchain::nbits_after_view` and no block, header or hash changes. The rule
//! becomes part of consensus only when a release sets an activation height here
//! (a rule change that every node and miner must install before that height, see
//! docs/ASERT_DIFFICULTY.md and docs/SOFT_FORK_ANNOUNCEMENT.md).
//!
//! The anchor is the block just BEFORE the activation height (`activation - 1`),
//! read from the chain itself, so the release does not have to know a block that
//! does not exist yet and the first ASERT block carries the anchor's own `nbits`.
//! For the block that follows the tip:
//!
//! ```text
//! time_diff   = tip.timestamp - anchor.timestamp        (seconds)
//! height_diff = tip.height    - anchor.height
//! x           = floor((time_diff - spacing * height_diff) * 65536 / half_life)
//! target      = anchor_target * 2^(x / 65536)
//! ```
//!
//! then clamped to `1 ..= pow_limit`. A chain that runs on schedule keeps its
//! target; every `half_life` seconds of delay double it and every `half_life`
//! seconds of surplus halve it, so a sudden loss of hashrate is answered block
//! by block instead of once per 2,400 blocks. The target depends on the anchor
//! and on the timestamp and height of the tip only, so every node, every side
//! branch and every restart computes the same value and rounding never
//! accumulates from block to block.
//!
//! The arithmetic is integer only (no floating point). `2^(x/65536)` uses the
//! fixed-point cubic approximation of `2^f` for the fraction (error below
//! 0.013 %), and the shifts use a 320-bit integer so the product can never
//! overflow. `scripts/src/asert_ref.py` is an independent implementation of the
//! same arithmetic that produces the known-answer vectors of the tests.

use crate::blockchain::{pow_limit_bytes, target_to_nbits, timestamp_secs};
use crate::consensus::spec::Network;
use crate::pow::nbits_to_target;

/// What a release sets to switch ASERT on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsertParams {
    /// First block that follows ASERT. The block before it is the anchor. It
    /// must lie above the Xephash activation height, so the Xephash restart of
    /// the difficulty stays untouched.
    pub activation_height: u64,
    /// Seconds of delay that double the target.
    pub half_life_secs: u64,
}

impl AsertParams {
    /// Height of the anchor block (the parent of the first ASERT block).
    pub fn anchor_height(&self) -> u64 {
        self.activation_height.saturating_sub(1)
    }
}

/// Recommended half-life: one hour (240 blocks at 15 s).
pub const DEFAULT_HALF_LIFE_SECS: u64 = 3_600;

/// Mainnet setting. `None` = ASERT is not active (the window rule applies).
pub const MAIN_ASERT: Option<AsertParams> = None;
/// Testnet setting. `None` = ASERT is not active.
pub const TEST_ASERT: Option<AsertParams> = None;

/// Setting of `network`. Regtest never retargets, so it never has one.
pub fn params_for(network: Network) -> Option<AsertParams> {
    match network {
        Network::Main => MAIN_ASERT,
        Network::Test => TEST_ASERT,
        Network::Regtest => None,
    }
}

/// Setting of the running network.
pub fn params() -> Option<AsertParams> {
    params_for(crate::consensus::spec::current_network())
}

/// True when the block after `tip` follows ASERT (the setting exists and `tip`
/// is the anchor block or above it).
pub fn active_after(tip: u64) -> bool {
    match params() {
        Some(p) => tip >= p.anchor_height(),
        None => false,
    }
}

/// Check the setting of every network (called at node start with the schedule).
pub fn validate_params() -> Result<(), String> {
    for net in [Network::Main, Network::Test] {
        if let Some(p) = params_for(net) {
            validate_one(&p, net)?;
        }
    }
    Ok(())
}

fn validate_one(p: &AsertParams, net: Network) -> Result<(), String> {
    if p.half_life_secs == 0 {
        return Err("the ASERT half-life must be above zero".to_string());
    }
    let xephash = match net {
        Network::Main => crate::consensus::rules::XEPHASH_ACTIVATION_MAIN,
        Network::Test => crate::consensus::rules::XEPHASH_ACTIVATION_TEST,
        Network::Regtest => crate::consensus::rules::XEPHASH_ACTIVATION_REGTEST,
    };
    // The anchor must be a Xephash block (the restart block itself is fine).
    if p.activation_height <= xephash {
        return Err("the ASERT activation must lie above the Xephash activation".to_string());
    }
    Ok(())
}

/// `nbits` of the block after `tip` for an explicit setting, read from views of
/// the branch that ends at `tip`: `ts_at(i)` is the timestamp of block `i` in
/// milliseconds, `nbits_at(i)` its `nbits`. `None` when `tip` is below the
/// anchor or a block the rule needs (the anchor, the tip) is not in the views.
pub fn nbits_from_view_in(
    p: &AsertParams,
    tip: u64,
    ts_at: &dyn Fn(u64) -> Option<u128>,
    nbits_at: &dyn Fn(u64) -> Option<u32>,
    spacing_secs: u64,
    limit: &[u8; 32],
) -> Option<u32> {
    let anchor = p.anchor_height();
    if tip < anchor {
        return None;
    }
    let anchor_nbits = nbits_at(anchor)?;
    let anchor_ts = timestamp_secs(ts_at(anchor)?);
    let tip_ts = timestamp_secs(ts_at(tip)?);
    if spacing_secs == 0 || p.half_life_secs == 0 {
        return Some(anchor_nbits);
    }
    Some(next_nbits(
        anchor_nbits,
        i128::from(tip_ts) - i128::from(anchor_ts),
        i128::from(tip - anchor),
        i128::from(spacing_secs),
        i128::from(p.half_life_secs),
        limit,
    ))
}

/// `nbits_from_view_in` for the running network. `None` when ASERT is not
/// active for `tip` there, or the views are incomplete.
pub fn nbits_from_view(
    tip: u64,
    ts_at: &dyn Fn(u64) -> Option<u128>,
    nbits_at: &dyn Fn(u64) -> Option<u32>,
    spacing_secs: u64,
) -> Option<u32> {
    let p = params()?;
    nbits_from_view_in(&p, tip, ts_at, nbits_at, spacing_secs, &pow_limit_bytes())
}

/// Header-only check of `nbits` (a header does not carry the anchor). `None`
/// when `prev_index` is below the anchor (ASERT does not apply).
///
/// * The first ASERT block (its parent is the anchor) must carry the anchor's
///   own `nbits`: exact.
/// * Later headers: the target may not be harder than the parent's by more than
///   the schedule allows in two blocks (`2^(-2 * spacing / half_life)`), nor
///   easier than the proof-of-work limit. An easing can be as large as the
///   timestamp gap before the parent, which a header alone does not show. The
///   exact rule is enforced when the block is checked (`E033`, `E902`).
pub fn header_nbits_ok_in(
    p: &AsertParams,
    prev_index: u64,
    prev_nbits: u32,
    nbits: u32,
    spacing_secs: u64,
    limit: &[u8; 32],
) -> Option<bool> {
    let anchor = p.anchor_height();
    if prev_index < anchor {
        return None;
    }
    if prev_index == anchor {
        return Some(nbits == prev_nbits);
    }
    let target = nbits_to_target(nbits);
    if target.iter().all(|b| *b == 0) || target.as_slice() > limit.as_slice() {
        return Some(false);
    }
    let floor = next_target(
        &nbits_to_target(prev_nbits),
        0,
        2,
        i128::from(spacing_secs),
        i128::from(p.half_life_secs),
        limit,
    );
    Some(target.as_slice() >= floor.as_slice())
}

/// `header_nbits_ok_in` for the running network.
pub fn header_nbits_ok(
    prev_index: u64,
    prev_nbits: u32,
    nbits: u32,
    spacing_secs: u64,
) -> Option<bool> {
    let p = params()?;
    header_nbits_ok_in(
        &p,
        prev_index,
        prev_nbits,
        nbits,
        spacing_secs,
        &pow_limit_bytes(),
    )
}

/// The rule on compact values with an explicit proof-of-work limit: the `nbits`
/// that follow an anchor with `anchor_nbits` when the tip is `time_diff` seconds
/// and `height_diff` blocks past the anchor.
pub fn next_nbits(
    anchor_nbits: u32,
    time_diff: i128,
    height_diff: i128,
    spacing: i128,
    half_life: i128,
    limit: &[u8; 32],
) -> u32 {
    let anchor_target = nbits_to_target(anchor_nbits);
    let target = next_target(
        &anchor_target,
        time_diff,
        height_diff,
        spacing,
        half_life,
        limit,
    );
    target_to_nbits(&target)
}

/// The pure rule on 256-bit targets (big-endian). See the module comment.
pub fn next_target(
    anchor_target: &[u8; 32],
    time_diff: i128,
    height_diff: i128,
    spacing: i128,
    half_life: i128,
    limit: &[u8; 32],
) -> [u8; 32] {
    if spacing <= 0 || half_life <= 0 {
        return *anchor_target;
    }
    let delta = time_diff.saturating_sub(spacing.saturating_mul(height_diff));
    // Floor division by a positive number (the remainder is never negative).
    let x = delta.saturating_mul(65_536).div_euclid(half_life);
    let shifts = x >> 16; // floor(x / 65536)
    let frac = (x & 0xffff) as u128; // x - shifts * 65536, in 0 ..= 65535
    let cubic = (195_766_423_245_049u128 * frac
        + 971_821_376u128 * frac * frac
        + 5_127u128 * frac * frac * frac
        + (1u128 << 47))
        >> 48;
    let factor = (65_536u128 + cubic) as u64; // 65536 ..= 131072
    let prod = mul_small(&from_be32(anchor_target), factor);
    let net = shifts.saturating_sub(16).clamp(-1000, 1000) as i32;
    let shifted = if net >= 0 {
        shl(&prod, net as u32)
    } else {
        Some(shr(&prod, net.unsigned_abs()))
    };
    // None = the value does not fit in 320 bits, or in 256: far above any limit.
    let mut out = match shifted.and_then(|v| to_be32(&v)) {
        Some(t) => t,
        None => *limit,
    };
    if out.as_slice() > limit.as_slice() {
        out = *limit;
    }
    if out.iter().all(|b| *b == 0) {
        out[31] = 1; // the hardest target is 1
    }
    out
}

// ----------------------------------------------------------------------
// A small unsigned 320-bit integer (little-endian 64-bit limbs).
// ----------------------------------------------------------------------

type U320 = [u64; 5];

fn from_be32(t: &[u8; 32]) -> U320 {
    let mut out = [0u64; 5];
    for (i, limb) in out.iter_mut().take(4).enumerate() {
        let start = 32 - 8 * (i + 1);
        let mut v = 0u64;
        for b in &t[start..start + 8] {
            v = (v << 8) | u64::from(*b);
        }
        *limb = v;
    }
    out
}

/// `None` when the value does not fit in 256 bits.
fn to_be32(a: &U320) -> Option<[u8; 32]> {
    if a[4] != 0 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, limb) in a.iter().enumerate().take(4) {
        let start = 32 - 8 * (i + 1);
        out[start..start + 8].copy_from_slice(&limb.to_be_bytes());
    }
    Some(out)
}

/// `a * m`. The caller keeps `a` below 2^256 and `m` below 2^64, so the result
/// always fits in 320 bits.
fn mul_small(a: &U320, m: u64) -> U320 {
    let mut out = [0u64; 5];
    let mut carry: u128 = 0;
    for (slot, limb) in out.iter_mut().zip(a.iter()) {
        let v = u128::from(*limb) * u128::from(m) + carry;
        *slot = v as u64;
        carry = v >> 64;
    }
    out
}

/// `a << n`, or `None` when a set bit would be shifted out.
fn shl(a: &U320, n: u32) -> Option<U320> {
    if a.iter().all(|l| *l == 0) {
        return Some([0; 5]);
    }
    let limbs = (n / 64) as usize;
    let bits = n % 64;
    let mut out = [0u64; 5];
    for (i, &limb) in a.iter().enumerate() {
        if limb == 0 {
            continue;
        }
        let low = limb << bits;
        let high = if bits == 0 { 0 } else { limb >> (64 - bits) };
        let at = i + limbs;
        if at >= 5 {
            return None;
        }
        out[at] |= low;
        if high != 0 {
            if at + 1 >= 5 {
                return None;
            }
            out[at + 1] |= high;
        }
    }
    Some(out)
}

/// `a >> n` (bits shifted out are dropped).
fn shr(a: &U320, n: u32) -> U320 {
    let limbs = (n / 64) as usize;
    let bits = n % 64;
    let mut out = [0u64; 5];
    for (i, slot) in out.iter_mut().enumerate() {
        let lo = i + limbs;
        if lo >= 5 {
            break;
        }
        let mut v = a[lo] >> bits;
        if bits != 0 && lo + 1 < 5 {
            v |= a[lo + 1] << (64 - bits);
        }
        *slot = v;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(v: u128) -> [u8; 32] {
        let mut out = [0u8; 32];
        out[16..].copy_from_slice(&v.to_be_bytes());
        out
    }

    #[test]
    fn limb_helpers_round_trip() {
        let a = from_be32(&t(0x0123_4567_89ab_cdef_0011_2233_4455_6677));
        assert_eq!(
            to_be32(&a),
            Some(t(0x0123_4567_89ab_cdef_0011_2233_4455_6677))
        );
        let up = shl(&a, 77).unwrap();
        assert_eq!(shr(&up, 77), a);
        assert_eq!(shl(&[0; 5], 4000), Some([0; 5]));
        let top = from_be32(&[0xff; 32]);
        assert!(shl(&top, 65).is_none());
        assert!(shl(&top, 128).is_none());
        assert_eq!(shr(&top, 400), [0; 5]);
        assert!(to_be32(&mul_small(&top, 3)).is_none());
    }

    #[test]
    fn on_schedule_keeps_the_target() {
        let limit = [0xff; 32];
        let a = t(1 << 100);
        assert_eq!(next_target(&a, 1_500, 100, 15, 3_600, &limit), a);
        assert_eq!(next_target(&a, 0, 0, 15, 3_600, &limit), a);
    }

    #[test]
    fn a_zero_spacing_or_half_life_changes_nothing() {
        let limit = [0xff; 32];
        let a = t(1 << 100);
        assert_eq!(next_target(&a, 99_999, 1, 0, 3_600, &limit), a);
        assert_eq!(next_target(&a, 99_999, 1, 15, 0, &limit), a);
    }

    #[test]
    fn extreme_inputs_do_not_panic() {
        let limit = pow_limit_bytes();
        let a = t(1 << 100);
        for (td, hd) in [
            (i128::MAX, 0),
            (i128::MIN, 0),
            (0, i128::MAX),
            (i128::MAX, i128::MAX),
            (i128::MIN, i128::MAX),
        ] {
            let out = next_target(&a, td, hd, 15, 3_600, &limit);
            assert!(out.as_slice() <= limit.as_slice());
            assert!(out.iter().any(|b| *b != 0));
        }
    }
}
