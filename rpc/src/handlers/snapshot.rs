// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! State snapshots: `dumpsnapshot`, `verifysnapshot` (`docs/SNAPSHOTS.md`).

use crate::rpc::{RpcHandler, RpcRequest, RpcResponse};
use crate::storage::snapshot;
use crate::storage::snapshot::Snapshot;
use serde_json::json;

impl RpcHandler {
    /// `dumpsnapshot <name>`: write every account of the current state to
    /// `<datadir>/snapshots/<name>` (`storage/src/accounts/snapshot.rs`). Read-only for the node.
    pub(in crate::rpc) fn m_dumpsnapshot(&self, req: &RpcRequest) -> RpcResponse {
        let name = match req.params.first().and_then(|v| v.as_str()) {
            Some(n) => n.to_string(),
            None => return RpcResponse::err("dumpsnapshot requires a file name"),
        };
        let chain = self.state.chain.blocking_read();
        let tip = match chain.chain.last() {
            Some(t) => t,
            None => return RpcResponse::err("the chain is empty"),
        };
        match chain.state.tip() {
            Some(st) if st.height == tip.index && st.hash == tip.hash => {}
            _ => return RpcResponse::err("the state is not at the chain tip right now; try again"),
        }
        let network = crate::consensus::spec::current_network().name();
        let snapshot = match Snapshot::capture(&chain.state, network, tip.index, &tip.hash) {
            Ok(s) => s,
            Err(e) => return RpcResponse::err(&e),
        };
        match snapshot::write_file(&name, &snapshot) {
            Ok(path) => RpcResponse::ok(json!({
                "path": path.display().to_string(),
                "height": snapshot.height,
                "hash": snapshot.hash,
                "state_root": snapshot.state_root,
                "accounts": snapshot.accounts.len(),
                "pubkeys": snapshot.pubkeys.len(),
                "committed_in_header": crate::consensus::rules::state_root_active(snapshot.height),
            })),
            Err(e) => RpcResponse::err(&e),
        }
    }

    /// `verifysnapshot <name>`: check a snapshot file. The root is computed again from the
    /// entries; if this node has the block at the snapshot height, the block header is compared too.
    pub(in crate::rpc) fn m_verifysnapshot(&self, req: &RpcRequest) -> RpcResponse {
        let name = match req.params.first().and_then(|v| v.as_str()) {
            Some(n) => n.to_string(),
            None => return RpcResponse::err("verifysnapshot requires a file name"),
        };
        let snapshot = match snapshot::read_file(&name) {
            Ok(s) => s,
            Err(e) => return RpcResponse::err(&e),
        };
        if let Err(e) = snapshot.check_root() {
            return RpcResponse::err(&e);
        }
        let chain = self.state.chain.blocking_read();
        let network = crate::consensus::spec::current_network().name();
        let against_chain = match chain.chain.get(snapshot.height as usize) {
            Some(block) => match snapshot.check_against_block(block, network) {
                Ok(()) => json!("match"),
                Err(e) => return RpcResponse::err(&e),
            },
            None => json!("this node does not have that block yet"),
        };
        RpcResponse::ok(json!({
            "valid": true,
            "height": snapshot.height,
            "hash": snapshot.hash,
            "state_root": snapshot.state_root,
            "accounts": snapshot.accounts.len(),
            "pubkeys": snapshot.pubkeys.len(),
            "block_header": against_chain,
        }))
    }
}
