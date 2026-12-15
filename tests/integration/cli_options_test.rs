// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Command line options that override the configuration file. The tests
//! never register an override: that list is process wide state.

use xepay::config::{apply_cli_option, Config};

#[test]
fn rpcport_keeps_the_host_and_port_keeps_the_bind_address() {
    let mut cfg = Config::new();
    cfg.apply_key("rpcbind", "10.0.0.5:7000");
    cfg.apply_key("rpcport", "8000");
    assert_eq!(cfg.rpc_addr, "10.0.0.5:8000");

    cfg.apply_key("listen", "192.0.2.1:7555");
    cfg.apply_key("port", "9000");
    assert_eq!(cfg.listen_addr, "192.0.2.1:9000");
}

#[test]
fn rpcbind_with_a_bare_ip_keeps_the_port() {
    let mut cfg = Config::new();
    cfg.apply_key("rpcport", "8123");
    cfg.apply_key("rpcbind", "0.0.0.0");
    assert_eq!(cfg.rpc_addr, "0.0.0.0:8123");
    cfg.apply_key("rpcbind", "::1");
    assert_eq!(cfg.rpc_addr, "[::1]:8123");
}

#[test]
fn addnode_and_bootstrap_are_added_to_the_lists() {
    let mut cfg = Config::new();
    cfg.apply_key("addnode", "203.0.113.10:7555");
    cfg.apply_key("bootstrap", "198.51.100.1:7555");
    assert_eq!(cfg.addnode, vec!["203.0.113.10:7555".to_string()]);
    assert_eq!(cfg.bootstrap, vec!["198.51.100.1:7555".to_string()]);
}

#[test]
fn bad_options_are_reported_and_other_arguments_are_left_alone() {
    // Not an option of this module: left to the caller.
    assert_eq!(apply_cli_option("getinfo"), Ok(false));
    assert_eq!(apply_cli_option("-testnet"), Ok(false));
    assert_eq!(apply_cli_option("-datadir=/tmp/x"), Ok(false));
    assert_eq!(apply_cli_option("-unknown=1"), Ok(false));
    // Bad values.
    for arg in ["-rpcport=0", "-rpcport=abc", "-port=70000"] {
        let err = apply_cli_option(arg).expect_err(arg);
        assert!(err.contains("is not a valid port"), "{}: {}", arg, err);
    }
    assert_eq!(
        apply_cli_option("--port="),
        Err("option -port needs a value".to_string())
    );
}
