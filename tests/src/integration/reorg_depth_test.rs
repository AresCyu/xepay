// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The reorganization depth limit (`checkpoint::reorg_depth_ok_in`): prepared and switched off.

use xepay::blockchain::checkpoint::{
    max_reorg_depth, reorg_allowed, reorg_depth_ok_in, validate_max_reorg_depth,
    validate_reorg_limits, MAX_REORG_DEPTH_MAIN, MAX_REORG_DEPTH_REGTEST, MAX_REORG_DEPTH_TEST,
    MIN_REORG_DEPTH_LIMIT,
};

#[test]
fn no_network_has_a_limit_today() {
    assert_eq!(MAX_REORG_DEPTH_MAIN, None);
    assert_eq!(MAX_REORG_DEPTH_TEST, None);
    assert_eq!(MAX_REORG_DEPTH_REGTEST, None);
    assert_eq!(max_reorg_depth(), None);
    assert_eq!(validate_reorg_limits(), Ok(()));
    // with no limit and no checkpoint every fork point is allowed, as before
    assert!(reorg_allowed(0, u64::MAX));
}

#[test]
fn a_limit_is_checked_to_the_block() {
    let limit = Some(2_400);
    assert!(reorg_depth_ok_in(limit, 7_600, 10_000));
    assert!(!reorg_depth_ok_in(limit, 7_599, 10_000));
    // a fork point above the tip, or equal to it, is depth 0
    assert!(reorg_depth_ok_in(limit, 10_000, 10_000));
    assert!(reorg_depth_ok_in(limit, 20_000, 10_000));
    assert!(reorg_depth_ok_in(None, 0, u64::MAX));
    assert!(!reorg_depth_ok_in(Some(MIN_REORG_DEPTH_LIMIT), 0, u64::MAX));
}

#[test]
fn a_limit_below_the_minimum_is_refused() {
    assert_eq!(validate_max_reorg_depth(None), Ok(()));
    assert_eq!(
        validate_max_reorg_depth(Some(MIN_REORG_DEPTH_LIMIT)),
        Ok(())
    );
    assert!(validate_max_reorg_depth(Some(MIN_REORG_DEPTH_LIMIT - 1))
        .expect_err("too small")
        .contains("below the minimum"));
    assert!(validate_max_reorg_depth(Some(0)).is_err_and(|e| e.contains("below the minimum")));
}
