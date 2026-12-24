// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Checkpoints: `getcheckpoints`, `getcheckpoint`, `generatecheckpoints`.

use crate::blockchain;
use crate::rpc::{RpcHandler, RpcRequest, RpcResponse};
use serde_json::json;
use serde_json::Value;

impl RpcHandler {
    /// Print a whole checkpoint table for the active chain: one entry every
    /// `interval` blocks (default 1000), only blocks buried by at least
    /// `depth` confirmations (default 100). Paste the lines into the list of
    /// the network in `blockchain::checkpoint`.
    pub(in crate::rpc) fn m_generatecheckpoints(&self, req: &RpcRequest) -> RpcResponse {
        let interval = req
            .params
            .first()
            .and_then(|v| v.as_u64())
            .unwrap_or(1000)
            .max(10);
        let depth = req.params.get(1).and_then(|v| v.as_u64()).unwrap_or(100);
        let chain = self.state.chain.blocking_read();
        let tip = chain.height();
        let mut lines: Vec<String> = Vec::new();
        let mut h = interval;
        while h.saturating_add(depth) <= tip {
            if let Some(b) = chain.chain.get(h as usize) {
                lines.push(format!(
                    "Checkpoint {{ height: {}, hash: \"{}\" }},",
                    b.index, b.hash
                ));
            }
            h = match h.checked_add(interval) {
                Some(v) => v,
                None => break,
            };
        }
        RpcResponse::ok(json!({
            "network": crate::consensus::spec::current_network().name(),
            "tip": tip,
            "count": lines.len(),
            "lines": lines,
        }))
    }

    /// Print a checkpoint line for a deep block of the active chain, ready to
    /// paste into `blockchain::checkpoint` (default: 1000 blocks below the tip).
    pub(in crate::rpc) fn m_getcheckpoint(&self, req: &RpcRequest) -> RpcResponse {
        let chain = self.state.chain.blocking_read();
        let tip = chain.height();
        let height = req
            .params
            .first()
            .and_then(|v| v.as_u64())
            .unwrap_or_else(|| tip.saturating_sub(1000));
        if height == 0 || height > tip {
            return RpcResponse::err("height must be between 1 and the chain tip");
        }
        match chain.chain.get(height as usize) {
            Some(b) => RpcResponse::ok(json!({
                "height": b.index,
                "hash": b.hash,
                "rust_line": format!("Checkpoint {{ height: {}, hash: \"{}\" }},", b.index, b.hash),
                "confirmations": tip - b.index,
                "hint": "paste the line into the checkpoint list of this network in chain/src/blockchain.rs",
            })),
            None => RpcResponse::err("block not found"),
        }
    }
}

pub(in crate::rpc) fn m_getcheckpoints() -> RpcResponse {
    // The genesis block is checkpoint 0 and is always enforced.
    let mut items: Vec<Value> = vec![json!({
        "height": 0,
        "hash": blockchain::checkpoint::genesis_hash(),
        "genesis": true,
    })];
    items.extend(
        blockchain::checkpoint::list()
            .iter()
            .map(|c| json!({"height": c.height, "hash": c.hash})),
    );
    RpcResponse::ok(json!(items))
}
