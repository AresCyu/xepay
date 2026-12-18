// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Peers and connections: `getnetworkinfo`, `getpeerinfo`, `addnode`, `getaddednodeinfo`, `disconnectnode`, `getconnectioncount`.

use crate::blockchain;
use crate::p2p::addnode;
use crate::p2p::network::NetworkCommand;
use crate::p2p::network::PeerInfo;
use crate::p2p::network::lock_registry;
use serde_json::Value;
use serde_json::json;
use crate::rpc::{RpcHandler, RpcRequest, RpcResponse};

impl RpcHandler {
    pub(in crate::rpc) fn m_getnetworkinfo(&self) -> RpcResponse {
        let reg = lock_registry(&self.state.peer_registry);
        let connected = reg.iter().filter(|p| p.state == "Connected").count();
        RpcResponse::ok(json!({
            "network": self.state.network.name(),
            "magic": self.state.network.magic_hex(),
            "default_port": self.state.network.default_port(),
            "prune_after_height": blockchain::network::PRUNE_AFTER_HEIGHT,
            "assumed_blockchain_size_mb": blockchain::network::ASSUMED_BLOCKCHAIN_SIZE,
            "assumed_chain_state_size_mb": blockchain::network::ASSUMED_CHAIN_STATE_SIZE,
            "p2p_enabled": true,
            "connection_count": connected,
            "min_relay_fee_per_byte": blockchain::MIN_RELAY_FEE_PER_BYTE,
        }))
    }

    pub(in crate::rpc) fn m_getpeerinfo(&self) -> RpcResponse {
        let reg = lock_registry(&self.state.peer_registry);
        let peers: Vec<Value> = reg
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "addr": p.addr,
                    "outbound": p.outbound,
                    "state": p.state,
                })
            })
            .collect();
        RpcResponse::ok(json!(peers))
    }

    /// `addnode "node" "add|remove|onetry"` (same meaning as in Bitcoin Core).
    pub(in crate::rpc) fn m_addnode(&self, req: &RpcRequest) -> RpcResponse {
        let usage = "usage: addnode \"node\" \"add|remove|onetry\"";
        let node = match req.params.first().and_then(|v| v.as_str()) {
            Some(s) => s,
            None => return RpcResponse::err(usage),
        };
        let command = match req.params.get(1).and_then(|v| v.as_str()) {
            Some(s) => s,
            None => return RpcResponse::err(usage),
        };
        let port = self.state.network.default_port();
        match command {
            "add" => match addnode::add(&self.state.added_nodes, node, port) {
                Ok(_) => RpcResponse::ok(Value::Null),
                Err(e) => RpcResponse::err(&e),
            },
            "remove" => match addnode::remove(&self.state.added_nodes, node, port) {
                Ok(_) => RpcResponse::ok(Value::Null),
                Err(e) => RpcResponse::err(&e),
            },
            "onetry" => match addnode::normalize_node(node, port) {
                Ok(n) => match self
                    .state
                    .network_cmd_tx
                    .blocking_send(NetworkCommand::ConnectOnce(n))
                {
                    Ok(()) => RpcResponse::ok(Value::Null),
                    Err(_) => RpcResponse::err("Error: the network loop is not running"),
                },
                Err(e) => RpcResponse::err(&e),
            },
            _ => RpcResponse::err("addnode command must be one of: add, remove, onetry"),
        }
    }

    /// `getaddednodeinfo ( "node" )`: the added nodes and whether they are connected.
    pub(in crate::rpc) fn m_getaddednodeinfo(&self, req: &RpcRequest) -> RpcResponse {
        let port = self.state.network.default_port();
        let mut list = addnode::snapshot(&self.state.added_nodes);
        if let Some(filter) = req.params.first().and_then(|v| v.as_str()) {
            let n = match addnode::normalize_node(filter, port) {
                Ok(n) => n,
                Err(e) => return RpcResponse::err(&e),
            };
            list.retain(|x| x.eq_ignore_ascii_case(&n));
            if list.is_empty() {
                return RpcResponse::err("Error: Node has not been added.");
            }
        }
        // Copy the registry first: resolving a name below must not hold its lock.
        let peers: Vec<PeerInfo> = lock_registry(&self.state.peer_registry).clone();
        let out: Vec<Value> = list
            .iter()
            .map(|node| {
                let addresses: Vec<Value> = addnode::resolve_blocking(node)
                    .iter()
                    .map(|a| {
                        let text = a.to_string();
                        let link = match peers
                            .iter()
                            .find(|p| p.addr == text && p.state != "Disconnected")
                        {
                            Some(p) if p.outbound => "outbound",
                            Some(_) => "inbound",
                            None => "false",
                        };
                        json!({"address": text, "connected": link})
                    })
                    .collect();
                let connected = addresses.iter().any(|a| a["connected"] != json!("false"));
                json!({"addednode": node, "connected": connected, "addresses": addresses})
            })
            .collect();
        RpcResponse::ok(json!(out))
    }

    /// `disconnectnode "address" | nodeid`: close one connection.
    pub(in crate::rpc) fn m_disconnectnode(&self, req: &RpcRequest) -> RpcResponse {
        let port = self.state.network.default_port();
        let address = req
            .params
            .first()
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        let node_id = req
            .params
            .get(1)
            .and_then(|v| v.as_u64())
            .or_else(|| req.params.first().and_then(|v| v.as_u64()));
        let peers: Vec<PeerInfo> = lock_registry(&self.state.peer_registry).clone();
        let not_found = "Error: Node not found in connected nodes";
        let cmd = match (address, node_id) {
            (Some(_), Some(_)) => {
                return RpcResponse::err("Only one of address and nodeid should be provided.")
            }
            (None, None) => return RpcResponse::err("Either address or nodeid must be provided."),
            (None, Some(id)) => {
                if !peers.iter().any(|p| p.id == id) {
                    return RpcResponse::err(not_found);
                }
                NetworkCommand::DisconnectId(id)
            }
            (Some(a), None) => {
                let n = match addnode::normalize_node(a, port) {
                    Ok(n) => n,
                    Err(e) => return RpcResponse::err(&e),
                };
                let candidates: Vec<String> = match n.parse::<std::net::SocketAddr>() {
                    Ok(sa) => vec![sa.to_string()],
                    Err(_) => addnode::resolve_blocking(&n)
                        .iter()
                        .map(|x| x.to_string())
                        .collect(),
                };
                match peers
                    .iter()
                    .find(|p| candidates.iter().any(|c| c.eq_ignore_ascii_case(&p.addr)))
                {
                    Some(p) => NetworkCommand::DisconnectAddress(p.addr.clone()),
                    None => return RpcResponse::err(not_found),
                }
            }
        };
        match self.state.network_cmd_tx.blocking_send(cmd) {
            Ok(()) => RpcResponse::ok(Value::Null),
            Err(_) => RpcResponse::err("Error: the network loop is not running"),
        }
    }

    /// `getconnectioncount`: number of connections to other nodes.
    pub(in crate::rpc) fn m_getconnectioncount(&self) -> RpcResponse {
        let n = lock_registry(&self.state.peer_registry).len();
        RpcResponse::ok(json!(n))
    }
}
