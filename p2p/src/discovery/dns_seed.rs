// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! DNS seed resolution for peer discovery.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::Duration;

use rand::seq::SliceRandom;

use crate::blockchain::dns_seed;
use crate::consensus::spec;
use crate::p2p::addr_book::is_acceptable_peer_addr;

/// How long one seed may take to answer.
pub const SEED_LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

/// At most this many addresses are taken from one seed. A seed (or whoever poisons its answer)
/// cannot fill the address book alone.
pub const MAX_ADDRS_PER_SEED: usize = 32;

/// What of the answer of a DNS seed may enter the address book: no address that can never be a
/// public node (unspecified, loopback, multicast, link-local; private ranges too unless
/// `allow_private`, for test networks on a LAN), no duplicate, at most `cap` addresses, in the
/// order given. DNS is not authenticated, so an answer is a hint to dial, not a fact.
pub fn filter_seed_answers(
    answers: &[SocketAddr],
    allow_private: bool,
    cap: usize,
) -> Vec<SocketAddr> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for a in answers {
        if out.len() >= cap {
            break;
        }
        if is_acceptable_peer_addr(a, allow_private) && seen.insert(*a) {
            out.push(*a);
        }
    }
    out
}

/// Only the main network insists on public addresses (test networks run on a LAN).
fn allow_private_addrs() -> bool {
    !matches!(spec::current_network(), spec::Network::Main)
}

/// Resolve one DNS seed for the address book: with a time limit, in random order, filtered by
/// `filter_seed_answers`. (`resolve_one` is for addresses the operator typed and filters nothing.)
pub async fn resolve_seed(seed: &str) -> Vec<SocketAddr> {
    let port = spec::current_network().default_port();
    let host = if seed.contains(':') {
        seed.to_string()
    } else {
        format!("{}:{}", seed, port)
    };
    let looked_up = tokio::time::timeout(SEED_LOOKUP_TIMEOUT, tokio::net::lookup_host(&host)).await;
    let mut answers: Vec<SocketAddr> = match looked_up {
        Ok(Ok(iter)) => iter.collect(),
        Ok(Err(e)) => {
            eprintln!("[dns_seed] failed to resolve {}: {}", host, e);
            return Vec::new();
        }
        Err(_) => {
            eprintln!(
                "[dns_seed] {} did not answer within {:?}",
                host, SEED_LOOKUP_TIMEOUT
            );
            return Vec::new();
        }
    };
    answers.shuffle(&mut rand::thread_rng());
    filter_seed_answers(&answers, allow_private_addrs(), MAX_ADDRS_PER_SEED)
}

/// Resolve every DNS seed for the current network and return the
/// resulting socket addresses (each seed through `resolve_seed`).
pub async fn resolve_seeds() -> Vec<SocketAddr> {
    let mut out = Vec::new();
    for seed in dns_seed::seeds_for_current_network() {
        for addr in resolve_seed(seed).await {
            if !out.contains(&addr) {
                out.push(addr);
            }
        }
    }
    out
}

/// Resolve a single DNS seed.
pub async fn resolve_one(seed: &str) -> Vec<SocketAddr> {
    let port = spec::current_network().default_port();
    let host = if seed.contains(':') {
        seed.to_string()
    } else {
        format!("{}:{}", seed, port)
    };

    // Bind the result to a local variable to avoid the borrow
    // outliving `host`.
    let lookup_result = tokio::net::lookup_host(&host).await;
    match lookup_result {
        Ok(iter) => iter.collect(),
        Err(e) => {
            eprintln!("[dns_seed] failed to resolve {}: {}", host, e);
            Vec::new()
        }
    }
}
