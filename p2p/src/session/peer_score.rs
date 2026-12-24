// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Peer scoring: what a peer's misbehavior costs, remembered per IP address.
//!
//! Every offence has a number of points (`Network::punish`): 10 for an undecodable message, 20 for
//! breaking a rate limit or an oversized message, 50 for an invalid header or block or a forbidden
//! transaction. The points of one address add up and fade with time (one point per
//! `DECAY_SECS_PER_POINT`), and the address is remembered across connections, so reconnecting does
//! not wipe the slate.
//!
//! * A small offence (below `SERIOUS_POINTS`) is tolerated: the message is dropped, the connection
//!   stays. An honest node that hits a rate limit once is not thrown out.
//! * A serious offence ends the connection, but the address can come back.
//! * At `DISCOURAGE_AT` points the address is discouraged (`BanMan::discourage`): it is not dialed
//!   any more and is the first to go when inbound slots run out. So two serious offences in a short
//!   time, or a stream of small ones, cost the address its place.
//!
//! The scores live in memory only and are bounded (`MAX_TRACKED`). Nothing here touches consensus.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// Points at which an address is discouraged.
pub const DISCOURAGE_AT: u32 = 100;
/// An offence of at least this many points ends the connection at once.
pub const SERIOUS_POINTS: u32 = 50;
/// One point is forgiven per this many seconds (100 points in 50 minutes).
pub const DECAY_SECS_PER_POINT: u64 = 30;
/// Addresses whose score is kept at the same time.
pub const MAX_TRACKED: usize = 10_000;

/// What the node does after an offence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Keep the connection.
    Tolerate,
    /// End the connection, the address may reconnect.
    Disconnect,
    /// End the connection and discourage the address.
    Discourage,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    score: u32,
    at: Instant,
}

/// The scores of the addresses that misbehaved.
#[derive(Debug, Default)]
pub struct PeerScores {
    map: HashMap<IpAddr, Entry>,
}

fn decayed(e: &Entry, now: Instant) -> u32 {
    let secs = now.saturating_duration_since(e.at).as_secs();
    let forgiven = secs / DECAY_SECS_PER_POINT;
    e.score
        .saturating_sub(u32::try_from(forgiven).unwrap_or(u32::MAX))
}

impl PeerScores {
    pub fn new() -> Self {
        PeerScores::default()
    }

    /// The score of `ip` at `now` (0 when it is not tracked).
    pub fn score(&self, ip: &IpAddr, now: Instant) -> u32 {
        self.map.get(ip).map(|e| decayed(e, now)).unwrap_or(0)
    }

    /// Number of addresses that are tracked.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Forget an address (an operator unban, a peer that earned trust).
    pub fn forget(&mut self, ip: &IpAddr) {
        self.map.remove(ip);
    }

    /// Add `points` for `ip` at `now` and say what to do.
    pub fn add(&mut self, ip: IpAddr, points: u32, now: Instant) -> Verdict {
        let current = self.score(&ip, now);
        let total = current.saturating_add(points);
        if !self.map.contains_key(&ip) && self.map.len() >= MAX_TRACKED {
            self.make_room(now);
        }
        self.map.insert(
            ip,
            Entry {
                score: total,
                at: now,
            },
        );
        if total >= DISCOURAGE_AT {
            Verdict::Discourage
        } else if points >= SERIOUS_POINTS {
            Verdict::Disconnect
        } else {
            Verdict::Tolerate
        }
    }

    /// Drop the entries that have faded away; if the table is still full, the lowest score goes.
    fn make_room(&mut self, now: Instant) {
        self.map.retain(|_, e| decayed(e, now) > 0);
        if self.map.len() < MAX_TRACKED {
            return;
        }
        let lowest = self
            .map
            .iter()
            .min_by_key(|(_, e)| decayed(e, now))
            .map(|(ip, _)| *ip);
        if let Some(ip) = lowest {
            self.map.remove(&ip);
        }
    }

    /// Remove the entries that have faded away. The node calls it now and then.
    pub fn prune(&mut self, now: Instant) {
        self.map.retain(|_, e| decayed(e, now) > 0);
    }
}

/// The time after which an untouched score of `points` is gone.
pub fn forgiven_after(points: u32) -> Duration {
    Duration::from_secs(u64::from(points).saturating_mul(DECAY_SECS_PER_POINT))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([10, 0, 0, n])
    }

    #[test]
    fn small_offences_are_tolerated_until_they_add_up() {
        let mut s = PeerScores::new();
        let t = Instant::now();
        for _ in 0..9 {
            assert_eq!(s.add(ip(1), 10, t), Verdict::Tolerate);
        }
        assert_eq!(s.score(&ip(1), t), 90);
        assert_eq!(s.add(ip(1), 10, t), Verdict::Discourage);
    }

    #[test]
    fn a_serious_offence_disconnects_and_a_second_one_discourages() {
        let mut s = PeerScores::new();
        let t = Instant::now();
        assert_eq!(s.add(ip(1), 50, t), Verdict::Disconnect);
        assert_eq!(s.add(ip(1), 50, t), Verdict::Discourage);
    }

    #[test]
    fn the_score_fades_with_time() {
        let mut s = PeerScores::new();
        let t = Instant::now();
        s.add(ip(1), 50, t);
        // half of the time forgives half of the points
        let half = t + forgiven_after(25);
        assert_eq!(s.score(&ip(1), half), 25);
        let later = t + forgiven_after(50);
        assert_eq!(s.score(&ip(1), later), 0);
        // after that a serious offence is a first offence again
        assert_eq!(s.add(ip(1), 50, later), Verdict::Disconnect);
    }

    #[test]
    fn addresses_are_scored_apart() {
        let mut s = PeerScores::new();
        let t = Instant::now();
        s.add(ip(1), 90, t);
        assert_eq!(s.add(ip(2), 20, t), Verdict::Tolerate);
        assert_eq!(s.score(&ip(2), t), 20);
    }

    #[test]
    fn forget_and_prune_clear_entries() {
        let mut s = PeerScores::new();
        let t = Instant::now();
        s.add(ip(1), 10, t);
        s.add(ip(2), 10, t);
        s.forget(&ip(1));
        assert_eq!(s.len(), 1);
        s.prune(t + forgiven_after(10));
        assert!(s.is_empty());
    }

    #[test]
    fn the_table_stays_bounded() {
        let mut s = PeerScores::new();
        let t = Instant::now();
        for i in 0..(MAX_TRACKED as u32 + 50) {
            s.add(IpAddr::from(i.to_be_bytes()), 10, t);
        }
        assert!(s.len() <= MAX_TRACKED);
    }

    #[test]
    fn a_huge_number_of_points_cannot_overflow() {
        let mut s = PeerScores::new();
        let t = Instant::now();
        assert_eq!(s.add(ip(1), u32::MAX, t), Verdict::Discourage);
        assert_eq!(s.add(ip(1), u32::MAX, t), Verdict::Discourage);
        assert_eq!(s.score(&ip(1), t), u32::MAX);
    }
}
