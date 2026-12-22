// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! 256-bit proof-of-work targets as the Stratum code needs them.
//!
//! A target is 32 bytes, big-endian, like everywhere else in the node (`pow::nbits_to_target`).
//! A hash meets a target when it is not above it. A bigger target is an easier one.

/// True when every byte is zero (such a target can never be met).
pub fn is_zero(target: &[u8; 32]) -> bool {
    target.iter().all(|&b| b == 0)
}

/// Number of leading zero bits (256 for the zero target).
pub fn leading_zero_bits(target: &[u8; 32]) -> u32 {
    let mut bits = 0u32;
    for &b in target.iter() {
        if b == 0 {
            bits += 8;
        } else {
            bits += b.leading_zeros();
            break;
        }
    }
    bits
}

/// `target << bits`, but never above `limit` (and `limit` itself when the shift would push a set
/// bit out of the 256 bits). A zero target stays zero.
pub fn shl_capped(target: &[u8; 32], bits: u32, limit: &[u8; 32]) -> [u8; 32] {
    if is_zero(target) {
        return *target;
    }
    if bits == 0 {
        return if target > limit { *limit } else { *target };
    }
    if bits >= 256 || bits > leading_zero_bits(target) {
        return *limit;
    }
    let byte_shift = (bits / 8) as usize;
    let bit_shift = bits % 8;
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let src = i + byte_shift;
        if src >= 32 {
            break;
        }
        let high = target[src] << bit_shift;
        let low = if bit_shift > 0 && src + 1 < 32 {
            target[src + 1] >> (8 - bit_shift)
        } else {
            0
        };
        *slot = high | low;
    }
    if out > *limit {
        *limit
    } else {
        out
    }
}

/// The larger (easier) of two targets.
pub fn easier(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    if a >= b {
        *a
    } else {
        *b
    }
}

/// 64 lowercase hex characters.
pub fn to_hex(target: &[u8; 32]) -> String {
    hex::encode(target)
}

/// The inverse of `to_hex`; `None` unless the text is exactly 64 hex characters.
pub fn from_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let bytes = hex::decode(text).ok()?;
    let mut out = [0u8; 32];
    if bytes.len() != 32 {
        return None;
    }
    out.copy_from_slice(&bytes);
    Some(out)
}
