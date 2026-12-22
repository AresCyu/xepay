// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Regression tests for the dynamic fee market.
//!
//! The minimum relay fee per byte rises with the fullness of the mempool. Fullness is the larger
//! of the byte fill and the count fill; the transactions here are tiny, so the count decides, and
//! the thresholds can be reached with `MEMPOOL_MAX_TXS` small transactions. The steps are:
//!
//! * below 50%: 1x
//! * 50% to 75%: 2x
//! * 75% to 90%: 5x
//! * 90% and above: 10x

use serial_test::serial;
use std::sync::Mutex;
use xepay::blockchain::{Blockchain, MEMPOOL_MAX_TXS, MIN_RELAY_FEE_PER_BYTE};
use xepay::transaction::Transaction;

// The thresholds are exact only when the limit divides by 20 (it is 20 blocks of transactions).
const _: () = assert!(MEMPOOL_MAX_TXS / 20 * 20 == MEMPOOL_MAX_TXS);

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

/// A tiny transaction. It has no entry in `mempool_timestamps`, so it never expires.
fn fake_tx(i: usize) -> Transaction {
    Transaction {
        txid: format!("tx{}", i),
        from: format!("s{}", i),
        to: "dest".to_string(),
        amount: 1,
        fee: 1,
        nonce: 0,
        note: String::new(),
        public_key: Vec::new(),
        signature: Vec::new(),
        next_auth_hash: Vec::new(),
        output_script: String::new(),
    }
}

/// Grow the mempool to exactly `len` transactions.
fn fill_to(chain: &mut Blockchain, len: usize) {
    while chain.mempool.len() < len {
        let i = chain.mempool.len();
        chain.mempool.push(fake_tx(i));
    }
}

/// An empty mempool must return the base minimum relay fee.
#[test]
#[serial]
fn dynamic_fee_starts_at_base() {
    with_temp_datadir(|| {
        let mut chain = Blockchain::new();
        assert_eq!(chain.mempool_size_bytes(), 0);
        assert_eq!(chain.current_min_fee_per_byte(), MIN_RELAY_FEE_PER_BYTE);
    });
}

/// Every step of the schedule, on both sides of every threshold. The mempool only grows here, so
/// one chain walks through all the steps in order.
#[test]
#[serial]
fn dynamic_fee_thresholds_are_correct() {
    with_temp_datadir(|| {
        let mut chain = Blockchain::new();
        let n = MEMPOOL_MAX_TXS;
        let steps: [(usize, u64, &str); 8] = [
            (n / 2 - 1, 1, "just below 50%"),
            (n / 2, 2, "exactly 50%"),
            (n * 3 / 4 - 1, 2, "just below 75%"),
            (n * 3 / 4, 5, "exactly 75%"),
            (n * 9 / 10 - 1, 5, "just below 90%"),
            (n * 9 / 10, 10, "exactly 90%"),
            (n, 10, "a full mempool"),
            (n + 1, 10, "above the limit stays at the top step"),
        ];
        for (len, factor, what) in steps {
            fill_to(&mut chain, len);
            assert_eq!(chain.mempool.len(), len, "{}", what);
            assert_eq!(
                chain.current_min_fee_per_byte(),
                MIN_RELAY_FEE_PER_BYTE * factor,
                "{}: {} transactions",
                what,
                len
            );
        }
    });
}
