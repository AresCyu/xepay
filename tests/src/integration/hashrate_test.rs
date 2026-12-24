// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The hash rate estimate (`chain/src/hashrate.rs`, RPC `getnetworkhashrate`). The chain is built by
//! hand: block `i` carries `i * 1000` of cumulative work and a timestamp `i * 10` seconds after
//! the first one, so every expected number can be worked out on paper.

use serial_test::serial;
use xepay::blockchain::Blockchain;
use xepay::hashrate::{format_hashrate, network_hashrate, DEFAULT_WINDOW};

const START_MS: u128 = 1_700_000_000_000;

/// A chain of `len` blocks (the genesis block is the first one).
fn synthetic_chain(len: u64, f: impl FnOnce(&mut Blockchain)) {
    let dir = tempfile::tempdir().expect("tempdir");
    std::env::set_var("XEPC_DATADIR", dir.path());
    let mut chain = Blockchain::new();
    let genesis = chain.chain[0].clone();
    chain.chain.truncate(1);
    for i in 0..len {
        let mut block = genesis.clone();
        block.index = i;
        block.chainwork = u128::from(i) * 1000;
        block.timestamp = START_MS + u128::from(i) * 10_000;
        if i == 0 {
            chain.chain[0] = block;
        } else {
            chain.chain.push(block);
        }
    }
    f(&mut chain);
    std::env::remove_var("XEPC_DATADIR");
}

#[test]
#[serial]
fn the_rate_is_work_divided_by_time() {
    synthetic_chain(11, |chain| {
        // 10 blocks: 10,000 work in 100 seconds
        let r = network_hashrate(chain, 10, None).expect("estimate");
        assert_eq!(r.blocks, 10);
        assert_eq!(r.seconds, 100);
        assert_eq!(r.work, 10_000);
        assert_eq!((r.from_height, r.to_height), (0, 10));
        assert!((r.hashes_per_second - 100.0).abs() < 1e-9);
        // a shorter window gives the same rate on a steady chain
        let r = network_hashrate(chain, 5, None).expect("estimate");
        assert_eq!((r.blocks, r.seconds, r.work), (5, 50, 5_000));
        assert!((r.hashes_per_second - 100.0).abs() < 1e-9);
    });
}

#[test]
#[serial]
fn the_window_can_end_below_the_tip() {
    synthetic_chain(11, |chain| {
        let r = network_hashrate(chain, 4, Some(6)).expect("estimate");
        assert_eq!((r.from_height, r.to_height, r.blocks), (2, 6, 4));
        assert_eq!(r.work, 4_000);
        assert!(
            network_hashrate(chain, 4, Some(11)).is_err(),
            "above the tip"
        );
    });
}

#[test]
#[serial]
fn a_window_longer_than_the_chain_is_cut_to_the_chain() {
    synthetic_chain(11, |chain| {
        let r = network_hashrate(chain, DEFAULT_WINDOW, None).expect("estimate");
        assert_eq!(r.blocks, 10);
        assert_eq!(r.from_height, 0);
        let r = network_hashrate(chain, 1_000_000, None).expect("estimate");
        assert_eq!(r.blocks, 10);
    });
}

#[test]
#[serial]
fn zero_means_since_the_last_difficulty_change() {
    synthetic_chain(11, |chain| {
        // far below the first retarget: everything since the genesis block
        let r = network_hashrate(chain, 0, None).expect("estimate");
        assert_eq!(r.blocks, 10);
    });
}

#[test]
#[serial]
fn nothing_to_measure_gives_zero_and_not_an_error() {
    synthetic_chain(1, |chain| {
        let r = network_hashrate(chain, 10, None).expect("the genesis block alone");
        assert_eq!((r.blocks, r.hashes_per_second), (0, 0.0));
    });
    synthetic_chain(5, |chain| {
        for block in chain.chain.iter_mut() {
            block.timestamp = START_MS; // no time passes: no division by zero
        }
        let r = network_hashrate(chain, 4, None).expect("estimate");
        assert_eq!((r.seconds, r.hashes_per_second), (0, 0.0));
    });
}

#[test]
#[serial]
fn a_chainwork_that_goes_down_is_an_error() {
    synthetic_chain(5, |chain| {
        // the window of 3 blocks starts at block 1 (work 1000); the tip now claims less
        chain.chain[4].chainwork = 1;
        let err = network_hashrate(chain, 3, None).expect_err("work cannot go down");
        assert!(err.contains("chainwork"), "{}", err);
    });
}

#[test]
#[serial]
fn blocks_that_came_out_of_order_still_give_a_time_span() {
    synthetic_chain(11, |chain| {
        // the newest block carries an older timestamp: the span is min..max of the window
        chain.chain[10].timestamp = START_MS + 20_000;
        let r = network_hashrate(chain, 10, None).expect("estimate");
        assert_eq!(
            r.seconds, 90,
            "from block 0 to the block with the highest timestamp (9)"
        );
    });
}

#[test]
fn rates_have_units() {
    assert_eq!(format_hashrate(1_500_000.0), "1.50 MH/s");
}
