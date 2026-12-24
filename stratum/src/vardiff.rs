// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Variable share difficulty: aim for about one share every `TARGET_SECS_PER_SHARE` seconds per
//! connection, so a slow miner is not flooded and a fast one does not make the server hash a
//! thousand shares a second.
//!
//! The share target is the network target shifted left by `shift` bits (`target::shl_capped`).
//! Every `WINDOW_SECS` the observed number of shares is compared with the wanted one and the shift
//! moves by the rounded base-2 logarithm of the ratio, at most `MAX_STEP` bits at a time. Nothing
//! here touches consensus: a share is only a proof that the miner is working.

use std::time::{Duration, Instant};

/// Wanted time between two shares of one connection.
pub const TARGET_SECS_PER_SHARE: u64 = 10;
/// Length of the measuring window.
pub const WINDOW_SECS: u64 = 60;
/// First shift of a new connection.
pub const INITIAL_SHIFT: u32 = 10;
/// Smallest shift (a share as hard as a block).
pub const MIN_SHIFT: u32 = 0;
/// Largest shift.
pub const MAX_SHIFT: u32 = 48;
/// Largest change per window, in bits.
pub const MAX_STEP: i64 = 4;

pub struct VarDiff {
    shift: u32,
    shares: u32,
    window_start: Instant,
}

impl VarDiff {
    pub fn new(now: Instant) -> Self {
        VarDiff {
            shift: INITIAL_SHIFT,
            shares: 0,
            window_start: now,
        }
    }

    pub fn shift(&self) -> u32 {
        self.shift
    }

    /// Count one accepted share.
    pub fn record_share(&mut self) {
        self.shares = self.shares.saturating_add(1);
    }

    /// Close the window when it is over. Returns the new shift when it changed.
    pub fn tick(&mut self, now: Instant) -> Option<u32> {
        let elapsed = now.saturating_duration_since(self.window_start);
        if elapsed < Duration::from_secs(WINDOW_SECS) {
            return None;
        }
        let wanted = elapsed.as_secs_f64() / TARGET_SECS_PER_SHARE as f64;
        let got = f64::from(self.shares).max(0.5);
        // More shares than wanted: negative logarithm, a smaller shift, a harder share.
        let step = (wanted / got)
            .log2()
            .round()
            .clamp(-(MAX_STEP as f64), MAX_STEP as f64) as i64;
        self.shares = 0;
        self.window_start = now;
        let next = (i64::from(self.shift) + step).clamp(i64::from(MIN_SHIFT), i64::from(MAX_SHIFT));
        let next = next as u32;
        if next == self.shift {
            None
        } else {
            self.shift = next;
            Some(next)
        }
    }
}
