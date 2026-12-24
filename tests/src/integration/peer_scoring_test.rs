// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Peer scoring (`p2p/src/session/peer_score.rs`) and the filter for DNS seed answers
//! (`p2p/src/discovery/dns_seed.rs`).

use std::net::{IpAddr, SocketAddr};
use std::time::Instant;
use xepay::p2p::dns_seed::{filter_seed_answers, MAX_ADDRS_PER_SEED};
use xepay::p2p::peer_score::{forgiven_after, PeerScores, Verdict, DISCOURAGE_AT, SERIOUS_POINTS};

fn sa(s: &str) -> SocketAddr {
    s.parse().expect("socket address")
}

#[test]
fn the_thresholds_are_the_documented_ones() {
    assert_eq!(DISCOURAGE_AT, 100);
    assert_eq!(SERIOUS_POINTS, 50);
    assert_eq!(DISCOURAGE_AT, xepay::p2p::peer::MAX_MISBEHAVIOR);
}

#[test]
fn the_offences_of_the_node_add_up_the_way_the_guide_says() {
    let ip: IpAddr = "203.0.113.7".parse().expect("ip");
    let t = Instant::now();
    let mut s = PeerScores::new();
    // one rate-limit breach (20) and one bad message (10) are tolerated
    assert_eq!(s.add(ip, 20, t), Verdict::Tolerate);
    assert_eq!(s.add(ip, 10, t), Verdict::Tolerate);
    // an invalid block (50) ends the connection; the total is 80
    assert_eq!(s.add(ip, 50, t), Verdict::Disconnect);
    assert_eq!(s.score(&ip, t), 80);
    // a second invalid block inside the window discourages the address
    assert_eq!(s.add(ip, 50, t), Verdict::Discourage);
    // an hour later it has been forgiven
    assert_eq!(s.score(&ip, t + forgiven_after(130)), 0);
}

#[test]
fn a_public_address_passes_the_seed_filter_and_a_bad_one_does_not() {
    let answers = [
        sa("203.0.113.5:7555"),
        sa("127.0.0.1:7555"),
        sa("0.0.0.0:7555"),
        sa("224.0.0.1:7555"),
        sa("169.254.1.1:7555"),
        sa("192.168.1.9:7555"),
        sa("203.0.113.5:7555"),
        sa("198.51.100.8:0"),
        sa("[::1]:7555"),
        sa("[2001:db8::1]:7555"),
    ];
    // the main network: public addresses only, no duplicate
    assert_eq!(
        filter_seed_answers(&answers, false, 100),
        vec![sa("203.0.113.5:7555"), sa("[2001:db8::1]:7555")]
    );
    // a test network on a LAN keeps the private range, and still nothing that cannot be a node
    assert_eq!(
        filter_seed_answers(&answers, true, 100),
        vec![
            sa("203.0.113.5:7555"),
            sa("192.168.1.9:7555"),
            sa("[2001:db8::1]:7555")
        ]
    );
}

#[test]
fn one_seed_cannot_fill_more_than_its_share_of_the_book() {
    let many: Vec<SocketAddr> = (1..=200u8)
        .map(|i| sa(&format!("203.0.113.{}:7555", i)))
        .collect();
    assert_eq!(
        filter_seed_answers(&many, false, MAX_ADDRS_PER_SEED).len(),
        MAX_ADDRS_PER_SEED
    );
    assert_eq!(filter_seed_answers(&many, false, 0).len(), 0);
    assert_eq!(
        filter_seed_answers(&[], false, 10),
        Vec::<SocketAddr>::new()
    );
}
