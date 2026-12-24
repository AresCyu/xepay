// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Node metrics: counters that grow while the node runs, read with the `getmetrics` RPC.
//!
//! Every counter is an atomic number, so counting never blocks the node and never fails. The
//! counters only observe; nothing in consensus, validation or storage reads them. They start at
//! zero when the node starts (they are not saved). Values that are not counters (height, number of
//! peers, mempool size) are not kept here: `getmetrics` reads them from the node when it is asked.
//!
//! `snapshot()` gives `(name, help, value)` rows; `render_prometheus()` turns them into the text
//! format that Prometheus and compatible tools scrape.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

macro_rules! counters {
    ($( $field:ident => $help:expr ),+ $(,)?) => {
        /// All counters of the node. Use the global one with `metrics()`.
        pub struct Metrics {
            $( pub $field: AtomicU64, )+
        }

        impl Metrics {
            pub const fn new() -> Metrics {
                Metrics { $( $field: AtomicU64::new(0), )+ }
            }

            /// `(name, help, value)` for every counter, in a fixed order.
            pub fn snapshot(&self) -> Vec<(&'static str, &'static str, u64)> {
                vec![ $( (stringify!($field), $help, self.$field.load(Ordering::Relaxed)), )+ ]
            }
        }

        impl Default for Metrics {
            fn default() -> Self {
                Metrics::new()
            }
        }
    };
}

counters! {
    blocks_connected => "Blocks that extended the active chain",
    blocks_side_chain => "Blocks stored on a side branch",
    blocks_reorganized => "Blocks that caused a chain reorganization",
    blocks_orphan => "Blocks whose parent was not known",
    blocks_duplicate => "Blocks that were already known",
    blocks_deferred => "Blocks kept to wait for the local clock",
    blocks_rejected => "Blocks that failed validation",
    txs_accepted => "Transactions accepted into the mempool from the network",
    txs_rejected => "Transactions from the network that were refused",
    peers_connected => "Peer connections opened since start",
    peers_disconnected => "Peer connections closed since start",
    peers_banned => "Peers banned since start",
    peers_encrypted => "Peer connections upgraded to the encrypted transport",
    rpc_calls => "RPC calls answered",
    rpc_errors => "RPC calls answered with an error",
}

static GLOBAL: Metrics = Metrics::new();

static STARTED: OnceLock<Instant> = OnceLock::new();

/// Remember the start time of the node (call once at start-up; later calls change nothing).
pub fn mark_start() {
    let _ = STARTED.get_or_init(Instant::now);
}

/// Seconds since `mark_start()` (since the first call of either function if it was never marked).
pub fn uptime_secs() -> u64 {
    STARTED.get_or_init(Instant::now).elapsed().as_secs()
}

/// The node-wide counters.
pub fn metrics() -> &'static Metrics {
    &GLOBAL
}

impl Metrics {
    /// Add one to a counter.
    pub fn inc(counter: &AtomicU64) {
        Self::add(counter, 1);
    }

    /// Add `n` to a counter. A counter stops at `u64::MAX` instead of wrapping around.
    pub fn add(counter: &AtomicU64, n: u64) {
        // A compare-exchange loop (`fetch_update` is deprecated in new toolchains and its
        // replacement does not exist in the minimum supported one).
        let mut current = counter.load(Ordering::Relaxed);
        loop {
            let next = current.saturating_add(n);
            match counter.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(seen) => current = seen,
            }
        }
    }
}

/// Prometheus text format. `extra` are gauges that the caller read from the node
/// (`("xepay_height", "Height of the active chain", 120)`).
pub fn render_prometheus(m: &Metrics, extra: &[(&str, &str, u64)]) -> String {
    let mut out = String::new();
    for (name, help, value) in extra {
        out.push_str(&format!(
            "# HELP {} {}\n# TYPE {} gauge\n{} {}\n",
            name, help, name, name, value
        ));
    }
    for (name, help, value) in m.snapshot() {
        let full = format!("xepay_{}_total", name);
        out.push_str(&format!(
            "# HELP {} {}\n# TYPE {} counter\n{} {}\n",
            full, help, full, full, value
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_set_of_counters_is_all_zero() {
        let m = Metrics::new();
        assert!(m.snapshot().iter().all(|(_, _, v)| *v == 0));
        assert!(m.snapshot().len() >= 14);
    }

    #[test]
    fn counters_count_and_stop_at_the_maximum() {
        let m = Metrics::new();
        Metrics::inc(&m.blocks_connected);
        Metrics::add(&m.blocks_connected, 4);
        assert_eq!(m.blocks_connected.load(Ordering::Relaxed), 5);
        m.rpc_calls.store(u64::MAX - 1, Ordering::Relaxed);
        Metrics::add(&m.rpc_calls, 10);
        assert_eq!(m.rpc_calls.load(Ordering::Relaxed), u64::MAX);
    }

    #[test]
    fn counter_names_are_unique() {
        let m = Metrics::new();
        let mut names: Vec<&str> = m.snapshot().iter().map(|(n, _, _)| *n).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), before);
    }

    #[test]
    fn the_prometheus_text_has_help_type_and_value() {
        let m = Metrics::new();
        Metrics::add(&m.blocks_connected, 7);
        let text = render_prometheus(&m, &[("xepay_height", "Height of the active chain", 120)]);
        assert!(text.contains("# TYPE xepay_height gauge\nxepay_height 120\n"));
        assert!(text.contains(
            "# TYPE xepay_blocks_connected_total counter\nxepay_blocks_connected_total 7\n"
        ));
        assert!(text.ends_with('\n'));
    }
}
