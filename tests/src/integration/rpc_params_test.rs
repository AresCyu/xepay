// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Whole-number RPC parameters. The command line client sends every argument as text, so a fee
//! or a block height given as `"5000"` must work exactly like `5000`, and a wrong value must be an
//! error, never silently replaced by a default (which used to ignore a custom fee).

use serde_json::{json, Value};
use xepay::rpc::optional_u64_param;

fn parse(value: Value) -> Result<Option<u64>, String> {
    optional_u64_param(Some(&value), "fee")
}

#[test]
fn absent_and_null_mean_not_given() {
    assert_eq!(optional_u64_param(None, "fee"), Ok(None));
    assert_eq!(parse(Value::Null), Ok(None));
}

#[test]
fn numbers_and_numeric_text_give_the_same_value() {
    assert_eq!(parse(json!(5000)), Ok(Some(5000)));
    assert_eq!(parse(json!("5000")), Ok(Some(5000)));
    assert_eq!(parse(json!(0)), Ok(Some(0)));
    assert_eq!(parse(json!("0")), Ok(Some(0)));
    assert_eq!(parse(json!(" 42 ")), Ok(Some(42)));
    assert_eq!(parse(json!("007")), Ok(Some(7)));
}

#[test]
fn the_largest_value_is_accepted_and_one_more_is_not() {
    assert_eq!(parse(json!(u64::MAX)), Ok(Some(u64::MAX)));
    assert_eq!(parse(json!("18446744073709551615")), Ok(Some(u64::MAX)));
    assert!(parse(json!("18446744073709551616")).is_err());
    assert!(parse(json!("99999999999999999999999999")).is_err());
}

#[test]
fn wrong_values_are_errors_not_defaults() {
    for bad in [
        json!(-1),
        json!(1.5),
        json!(5000.0),
        json!(""),
        json!("   "),
        json!("-5"),
        json!("+5"),
        json!("1.5"),
        json!("1e3"),
        json!("0x10"),
        json!("abc"),
        json!("5 000"),
        json!(true),
        json!([5000]),
        json!({"fee": 1}),
    ] {
        assert!(parse(bad.clone()).is_err(), "accepted {}", bad);
    }
}

#[test]
fn the_error_names_the_parameter() {
    let error = optional_u64_param(Some(&json!("abc")), "end height").unwrap_err();
    assert!(error.contains("end height"), "{}", error);
    let error = optional_u64_param(Some(&json!("18446744073709551616")), "fee").unwrap_err();
    assert!(
        error.contains("fee") && error.contains("too large"),
        "{}",
        error
    );
}
