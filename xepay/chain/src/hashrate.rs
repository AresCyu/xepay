// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Estimated hash rate of the whole network, from the work in the last blocks and the time they
//! took. Used by the RPC `getnetworkhashrate`. It only reads the chain; no consensus rule uses it.
//!
//! The estimate is `work / seconds`: the work is the difference of the cumulative `chainwork` of
//! the first and the last block of the window, the time is the span between the oldest and the
//! newest block timestamp in the window. A short window follows changes quickly but is noisy; a
//! long one is smooth but slow.

use crate::blockchain::Blockchain;
use crate::consensus::spec::difficulty_adjust_interval;

/// Blocks in the window when the caller does not say.
pub const DEFAULT_WINDOW: u64 = 120;

/// The result of an estimate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hashrate {
    /// Hashes per second.
    pub hashes_per_second: f64,
    /// Number of blocks in the window.
    pub blocks: u64,
    /// Time span of the window, in seconds.
    pub seconds: u64,
    /// Work done in the window (sum of the work of its blocks).
    pub work: u128,
    /// Height of the block before the window, and of its last block.
    pub from_height: u64,
    pub to_height: u64,
}

/// Estimate the hash rate.
///
/// * `window`: the number of blocks to look at; `0` means "since the last difficulty change". It
///   is limited to the blocks that exist.
/// * `at_height`: the last block of the window; `None` is the tip.
pub fn network_hashrate(
    chain: &Blockchain,
    window: u64,
    at_height: Option<u64>,
) -> Result<Hashrate, String> {
    let last = chain
        .chain
        .len()
        .checked_sub(1)
        .ok_or_else(|| "the chain is empty".to_string())? as u64;
    let end = match at_height {
        None => last,
        Some(h) if h <= last => h,
        Some(h) => return Err(format!("height {} is above the tip {}", h, last)),
    };

    let wanted = if window == 0 {
        // since the last difficulty change; a block right on the boundary uses the whole period
        let interval = difficulty_adjust_interval().max(1);
        match end % interval {
            0 => interval,
            n => n,
        }
    } else {
        window
    };
    let blocks = wanted.min(end);
    if blocks == 0 {
        // the genesis block alone: there is nothing to measure
        return Ok(Hashrate {
            hashes_per_second: 0.0,
            blocks: 0,
            seconds: 0,
            work: 0,
            from_height: end,
            to_height: end,
        });
    }
    let start = end - blocks;

    let first = &chain.chain[start as usize];
    let newest = &chain.chain[end as usize];
    let work = newest
        .chainwork
        .checked_sub(first.chainwork)
        .ok_or_else(|| "the chainwork goes down inside the window".to_string())?;

    let mut min_time = first.timestamp;
    let mut max_time = first.timestamp;
    for block in &chain.chain[start as usize..=end as usize] {
        min_time = min_time.min(block.timestamp);
        max_time = max_time.max(block.timestamp);
    }
    // timestamps are in milliseconds
    let seconds = u64::try_from((max_time - min_time) / 1000).unwrap_or(u64::MAX);

    let hashes_per_second = if seconds == 0 {
        0.0
    } else {
        work as f64 / seconds as f64
    };
    Ok(Hashrate {
        hashes_per_second,
        blocks,
        seconds,
        work,
        from_height: start,
        to_height: end,
    })
}

/// `1234567.0` -> `"1.23 MH/s"`.
pub fn format_hashrate(hashes_per_second: f64) -> String {
    const UNITS: [&str; 7] = ["H/s", "kH/s", "MH/s", "GH/s", "TH/s", "PH/s", "EH/s"];
    if !hashes_per_second.is_finite() || hashes_per_second < 0.0 {
        return "0 H/s".to_string();
    }
    let mut value = hashes_per_second;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    format!("{:.2} {}", value, UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_get_a_unit() {
        assert_eq!(format_hashrate(0.0), "0.00 H/s");
        assert_eq!(format_hashrate(999.0), "999.00 H/s");
        assert_eq!(format_hashrate(1_000.0), "1.00 kH/s");
        assert_eq!(format_hashrate(1_234_567.0), "1.23 MH/s");
        assert_eq!(format_hashrate(5.0e12), "5.00 TH/s");
        assert_eq!(format_hashrate(2.0e21), "2000.00 EH/s");
        assert_eq!(format_hashrate(f64::NAN), "0 H/s");
        assert_eq!(format_hashrate(-1.0), "0 H/s");
    }
}
