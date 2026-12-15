// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! RPC login with rpcuser / rpcpassword.

use xepay::rpc_auth::{base64_encode, basic_header, ct_eq, validate};

#[test]
fn base64_matches_the_rfc_4648_vectors() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
    assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
}

#[test]
fn basic_header_is_the_standard_form() {
    // "Aladdin:open sesame" is the example of RFC 7617.
    assert_eq!(
        basic_header("Aladdin", "open sesame"),
        "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
    );
}

#[test]
fn constant_time_compare_is_correct() {
    assert!(ct_eq(b"abc", b"abc"));
    assert!(ct_eq(b"", b""));
    assert!(!ct_eq(b"abc", b"abd"));
    assert!(!ct_eq(b"abc", b"abcd"));
    assert!(!ct_eq(b"abcd", b"abc"));
    assert!(!ct_eq(b"", b"a"));
}

#[test]
fn login_settings_are_validated() {
    assert_eq!(validate("", ""), Ok(())); // cookie only
    assert_eq!(validate("alice", "s3cret"), Ok(()));
    assert_eq!(
        validate("alice", ""),
        Err("rpcuser is set without rpcpassword".to_string())
    );
    assert_eq!(
        validate("", "s3cret"),
        Err("rpcpassword is set without rpcuser".to_string())
    );
    assert_eq!(
        validate("al:ice", "s3cret"),
        Err("rpcuser must not contain ':'".to_string())
    );
    let err = validate("alice", "se\ncret").expect_err("control character");
    assert!(err.contains("control characters"), "{}", err);
    // A password may contain ':' (only the user name may not).
    assert_eq!(validate("alice", "a:b"), Ok(()));
}
