// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! NAT-PMP (RFC 6886): ask the home router to forward the P2P port, so that a node behind a NAT
//! can accept inbound connections.
//!
//! It is OFF by default, because opening a port on a router is a decision of the owner. Switch it
//! on with the environment variable `XEPAY_NATPMP`:
//!
//! * `XEPAY_NATPMP=auto`: find the default gateway (Linux: `/proc/net/route`) and use it;
//! * `XEPAY_NATPMP=192.168.1.1`: use this gateway (needed on systems where `auto` cannot find it);
//! * unset or `off`: do nothing.
//!
//! The node asks for the external address, asks for a TCP mapping of its P2P port for one hour and
//! renews it every half hour. A router that does not speak NAT-PMP simply does not answer: the node
//! logs it once and keeps running. UPnP is not implemented (it needs an HTTP/SOAP client).
//!
//! Only the gateway is talked to, and only answers that come from the gateway address are read.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use crate::node::log;

/// UDP port of the NAT-PMP service on the gateway.
pub const GATEWAY_PORT: u16 = 5351;
/// Lifetime that is asked for, in seconds.
pub const LIFETIME_SECS: u32 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Off,
    Auto,
    Gateway(Ipv4Addr),
}

/// Read `XEPAY_NATPMP`.
pub fn setting_from_env() -> Result<Setting, String> {
    match std::env::var("XEPAY_NATPMP") {
        Err(_) => Ok(Setting::Off),
        Ok(v) => parse_setting(&v),
    }
}

pub fn parse_setting(text: &str) -> Result<Setting, String> {
    let t = text.trim().to_ascii_lowercase();
    match t.as_str() {
        "" | "off" | "0" | "no" | "false" => Ok(Setting::Off),
        "auto" | "1" | "on" | "yes" | "true" => Ok(Setting::Auto),
        other => other
            .parse::<Ipv4Addr>()
            .map(Setting::Gateway)
            .map_err(|_| {
                format!(
                    "XEPAY_NATPMP={:?} is not off, auto or a gateway IPv4 address",
                    text
                )
            }),
    }
}

// ---- the messages ---------------------------------------------------------------------------

/// Request of the external address (opcode 0).
pub fn external_address_request() -> [u8; 2] {
    [0, 0]
}

fn check_header(buf: &[u8], len: usize, opcode: u8) -> Result<(), String> {
    if buf.len() != len {
        return Err(format!("answer has {} bytes, expected {}", buf.len(), len));
    }
    if buf[0] != 0 {
        return Err(format!("unsupported NAT-PMP version {}", buf[0]));
    }
    if buf[1] != opcode {
        return Err(format!("unexpected opcode {}", buf[1]));
    }
    let code = u16::from_be_bytes([buf[2], buf[3]]);
    if code != 0 {
        return Err(format!("the gateway refused: {}", result_text(code)));
    }
    Ok(())
}

/// The external IPv4 address from the answer of opcode 0.
pub fn parse_external_address_response(buf: &[u8]) -> Result<Ipv4Addr, String> {
    check_header(buf, 12, 128)?;
    Ok(Ipv4Addr::new(buf[8], buf[9], buf[10], buf[11]))
}

/// Request of a TCP mapping (opcode 2).
pub fn map_tcp_request(
    internal_port: u16,
    suggested_external_port: u16,
    lifetime: u32,
) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[1] = 2;
    out[4..6].copy_from_slice(&internal_port.to_be_bytes());
    out[6..8].copy_from_slice(&suggested_external_port.to_be_bytes());
    out[8..12].copy_from_slice(&lifetime.to_be_bytes());
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapping {
    pub internal_port: u16,
    pub external_port: u16,
    pub lifetime: u32,
}

/// The mapping from the answer of opcode 2.
pub fn parse_map_response(buf: &[u8]) -> Result<Mapping, String> {
    check_header(buf, 16, 130)?;
    Ok(Mapping {
        internal_port: u16::from_be_bytes([buf[8], buf[9]]),
        external_port: u16::from_be_bytes([buf[10], buf[11]]),
        lifetime: u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]),
    })
}

pub fn result_text(code: u16) -> &'static str {
    match code {
        0 => "success",
        1 => "unsupported version",
        2 => "not authorized (port mapping is switched off in the router)",
        3 => "network failure",
        4 => "out of resources",
        5 => "unsupported opcode",
        _ => "unknown result code",
    }
}

// ---- the gateway ----------------------------------------------------------------------------

/// The default gateway from the text of `/proc/net/route`.
pub fn parse_proc_net_route(text: &str) -> Option<Ipv4Addr> {
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let destination = u32::from_str_radix(cols[1], 16).ok()?;
        let gateway = u32::from_str_radix(cols[2], 16).ok()?;
        let flags = u32::from_str_radix(cols[3], 16).ok()?;
        // destination 0.0.0.0 = the default route, flag 2 = "via a gateway"
        if destination == 0 && flags & 2 != 0 && gateway != 0 {
            return Some(Ipv4Addr::from(gateway.to_le_bytes()));
        }
    }
    None
}

/// The default gateway of this machine, if it can be found without help.
pub fn default_gateway() -> Option<Ipv4Addr> {
    let text = std::fs::read_to_string("/proc/net/route").ok()?;
    parse_proc_net_route(&text)
}

// ---- talking to the router ------------------------------------------------------------------

/// Send one request and wait for the answer, with the retries of the RFC (250 ms, doubling).
async fn exchange(gateway: Ipv4Addr, request: &[u8]) -> Result<Vec<u8>, String> {
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| e.to_string())?;
    let target = SocketAddr::from((gateway, GATEWAY_PORT));
    let mut wait = Duration::from_millis(250);
    for _ in 0..3 {
        socket
            .send_to(request, target)
            .await
            .map_err(|e| e.to_string())?;
        let mut buf = [0u8; 64];
        match tokio::time::timeout(wait, socket.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                // only the gateway may answer
                if from.ip() == std::net::IpAddr::V4(gateway) {
                    return Ok(buf[..n].to_vec());
                }
            }
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => {}
        }
        wait *= 2;
    }
    Err("no answer from the gateway (does the router support NAT-PMP?)".to_string())
}

/// Keep the P2P `port` forwarded. Runs until the node stops. Failures are logged, never fatal.
pub async fn run(setting: Setting, port: u16) {
    let gateway = match setting {
        Setting::Off => return,
        Setting::Gateway(g) => g,
        Setting::Auto => match default_gateway() {
            Some(g) => g,
            None => {
                log::warn(
                    "natpmp",
                    "cannot find the default gateway; set XEPAY_NATPMP=<gateway ip>",
                    &[],
                );
                return;
            }
        },
    };
    let mut reported_failure = false;
    loop {
        let result = async {
            let answer = exchange(gateway, &external_address_request()).await?;
            let external = parse_external_address_response(&answer)?;
            let answer = exchange(gateway, &map_tcp_request(port, port, LIFETIME_SECS)).await?;
            let mapping = parse_map_response(&answer)?;
            Ok::<_, String>((external, mapping))
        }
        .await;
        match result {
            Ok((external, mapping)) => {
                reported_failure = false;
                log::info(
                    "natpmp",
                    "port forwarded",
                    &[
                        (
                            "external",
                            format!("{}:{}", external, mapping.external_port),
                        ),
                        ("lifetime_s", mapping.lifetime.to_string()),
                    ],
                );
                let renew = (mapping.lifetime / 2).max(60);
                tokio::time::sleep(Duration::from_secs(u64::from(renew))).await;
            }
            Err(e) => {
                if !reported_failure {
                    log::warn(
                        "natpmp",
                        "no port forwarding",
                        &[("gateway", gateway.to_string()), ("reason", e)],
                    );
                    reported_failure = true;
                }
                tokio::time::sleep(Duration::from_secs(300)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_is_read() {
        assert_eq!(parse_setting("off"), Ok(Setting::Off));
        assert_eq!(parse_setting(""), Ok(Setting::Off));
        assert_eq!(parse_setting("AUTO"), Ok(Setting::Auto));
        assert_eq!(
            parse_setting("192.168.1.1"),
            Ok(Setting::Gateway(Ipv4Addr::new(192, 168, 1, 1)))
        );
        assert!(parse_setting("router").is_err());
    }

    #[test]
    fn the_requests_have_the_rfc_layout() {
        assert_eq!(external_address_request(), [0, 0]);
        let r = map_tcp_request(7555, 7555, 3600);
        assert_eq!(r[0], 0, "version");
        assert_eq!(r[1], 2, "opcode: map TCP");
        assert_eq!(&r[2..4], &[0, 0], "reserved");
        assert_eq!(u16::from_be_bytes([r[4], r[5]]), 7555);
        assert_eq!(u16::from_be_bytes([r[6], r[7]]), 7555);
        assert_eq!(u32::from_be_bytes([r[8], r[9], r[10], r[11]]), 3600);
    }

    #[test]
    fn the_external_address_is_read() {
        let answer = [0, 128, 0, 0, 0, 0, 0, 9, 203, 0, 113, 5];
        assert_eq!(
            parse_external_address_response(&answer),
            Ok(Ipv4Addr::new(203, 0, 113, 5))
        );
    }

    #[test]
    fn a_mapping_is_read() {
        let answer = [
            0, 130, 0, 0, 0, 0, 0, 9, 0x1d, 0x83, 0x1d, 0x84, 0, 0, 0x0e, 0x10,
        ];
        assert_eq!(
            parse_map_response(&answer),
            Ok(Mapping {
                internal_port: 7555,
                external_port: 7556,
                lifetime: 3600
            })
        );
    }

    #[test]
    fn a_refusal_and_a_broken_answer_are_errors() {
        let refused = [0, 128, 0, 2, 0, 0, 0, 9, 0, 0, 0, 0];
        let err = parse_external_address_response(&refused).expect_err("refused");
        assert!(err.contains("not authorized"), "{}", err);
        assert!(
            parse_external_address_response(&[0, 128]).is_err(),
            "too short"
        );
        let wrong_version = [1, 128, 0, 0, 0, 0, 0, 9, 1, 2, 3, 4];
        assert!(parse_external_address_response(&wrong_version).is_err());
        let wrong_opcode = [0, 130, 0, 0, 0, 0, 0, 9, 1, 2, 3, 4];
        assert!(parse_external_address_response(&wrong_opcode).is_err());
        assert!(parse_map_response(&[0u8; 12]).is_err());
    }

    #[test]
    fn the_default_gateway_is_found_in_the_route_table() {
        let table =
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                     eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
                     eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(
            parse_proc_net_route(table),
            Some(Ipv4Addr::new(192, 168, 1, 1))
        );
        assert_eq!(parse_proc_net_route("Iface\tDestination\n"), None);
        assert_eq!(parse_proc_net_route(""), None);
    }
}
