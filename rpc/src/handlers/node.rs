// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The node itself: `stop`, `getinfo`, `getsupplyinfo`, `getblockchaininfo`, `getmetrics`.

use crate::blockchain;
use crate::blockchain::Blockchain;
use crate::consensus;
use crate::datadir;
use crate::node::metrics;
use crate::p2p::network::lock_registry;
use crate::pow;
use crate::rpc::{to_aldian, to_coin, RpcHandler, RpcRequest, RpcResponse};
use crate::storage;
use serde_json::json;
use std::sync::atomic::Ordering;

impl RpcHandler {
    pub(in crate::rpc) fn m_stop(&mut self) -> RpcResponse {
        println!();
        println!("[node] Stopping the running node. Please wait...");
        println!("[node] Saving blockchain data...");

        self.state.interrupt.store(true, Ordering::SeqCst);
        self.state.shutdown.store(true, Ordering::SeqCst);

        let mut chain = self.state.chain.blocking_write();

        if let Err(e) = chain.state.flush() {
            println!("[node] WARNING: Failed to flush state db: {}", e);
        }

        match storage::save_chain(&mut chain) {
            Ok(_) => {
                println!("[node]   blocks     : {}", chain.chain.len());
                println!(
                    "[node]   chainstate : height={} difficulty/nbits={:#010x}",
                    chain.height(),
                    chain.nbits
                );
                println!("[node]   mempool    : {} transactions", chain.mempool.len());
                println!(
                    "[node]   location   : {}",
                    datadir::as_str(&datadir::datadir())
                );
                println!("[node] Blockchain data saved successfully.");
            }
            Err(e) => {
                println!("[node] FAILED to save blockchain: {}", e);
                return RpcResponse::err(&format!("failed to save chain: {}", e));
            }
        }
        drop(chain);

        println!("[node] Closing P2P and RPC connections...");
        println!("[node] Shutdown successful.");
        println!();

        RpcResponse::ok(json!({
            "stopping": true,
            "message": "Stopping the running node. Please wait...",
            "saved": true,
            "status": "Shutdown successful",
        }))
    }

    pub(in crate::rpc) fn m_getinfo(&self) -> RpcResponse {
        let c = self.state.chain.blocking_read();
        RpcResponse::ok(json!({
            "coin_name": consensus::coin_name(),
            "symbol": consensus::symbol(),
            "unit_name": consensus::UNIT_NAME,
            "unit_symbol": consensus::UNIT_SYMBOL,
            "ald_per_xepc": consensus::ALD_PER_XEPC,
            "version": consensus::version(),
            "protocol_version": consensus::protocol_version(),
            "network": self.state.network.name(),
            "hash_algo": consensus::hash_algo(),
            "signature_algo": consensus::signature_algo(),
            "height": c.height(),
            "chain_len": c.chain.len(),
            "nbits": format!("{:#010x}", c.nbits),
            "difficulty": pow::nbits_to_difficulty(c.nbits),
            "pow_limit": consensus::pow_limit(),
            "circulating_xepc": to_coin(c.circulating_supply()),
            "circulating_ald": to_aldian(c.circulating_supply()),
            "max_supply_xepc": to_coin(consensus::max_supply()),
            "max_supply_ald": to_aldian(consensus::max_supply()),
            "era": c.current_era(),
            "subsidy_halving_interval": consensus::subsidy_halving_interval(),
            "blocks_until_halving": c.blocks_until_halving(),
            "pow_target_spacing_secs": crate::consensus::rules::target_spacing_at(c.height() + 1),
            "pow_target_timespan_secs": crate::consensus::rules::retarget_interval_at(c.height() + 1)
                * crate::consensus::rules::target_spacing_at(c.height() + 1),
            "miner_confirmation_window": consensus::miner_confirmation_window(),
            "difficulty_adjust_interval": crate::consensus::rules::retarget_interval_at(c.height() + 1),
            "mempool_len": c.mempool.len(),
            "mempool_size_bytes": c.mempool_size_bytes(),
            "min_relay_fee_per_byte": blockchain::MIN_RELAY_FEE_PER_BYTE,
            "checkpoints_count": blockchain::checkpoint::list().len(),
            "checkpoints_highest": blockchain::checkpoint::highest(),
            "consensus_fingerprint": self.state.fingerprint(),
            "rules_fingerprint": consensus::rules_fingerprint_for(self.state.network),
            "datadir": datadir::as_str(&datadir::datadir()),
            "total_chainwork": c.total_chainwork().to_string(),
        }))
    }

    pub(in crate::rpc) fn m_getsupplyinfo(&self) -> RpcResponse {
        let c = self.state.chain.blocking_read();
        let circulating = c.circulating_supply();
        let max_supply = consensus::max_supply();
        let remaining = max_supply.saturating_sub(circulating);

        let percent_mined = if max_supply > 0 {
            (circulating as f64 / max_supply as f64) * 100.0
        } else {
            0.0
        };

        let current_height = c.height();
        // The era and the number of blocks that still pay a subsidy come from
        // the real reward schedule (`reward_reductions_at`, `reward_segment_in`
        // and the rule eras), the same arithmetic as `calculate_reward`.
        let current_era = c.current_era();
        let remaining_blocks = Blockchain::rewarded_blocks_after_in(
            crate::consensus::rules::rule_schedule(),
            current_height,
        );

        RpcResponse::ok(json!({
            "max_supply_xepc": to_coin(max_supply),
            "max_supply_ald": to_aldian(max_supply),
            "circulating_supply_xepc": to_coin(circulating),
            "circulating_supply_ald": to_aldian(circulating),
            "remaining_supply_xepc": to_coin(remaining),
            "remaining_supply_ald": to_aldian(remaining),
            "percent_mined": format!("{:.4}%", percent_mined),
            "current_era": current_era,
            "remaining_blocks_estimate": remaining_blocks,
            "is_max_supply_reached": remaining == 0,
        }))
    }

    pub(in crate::rpc) fn m_getblockchaininfo(&self) -> RpcResponse {
        let c = self.state.chain.blocking_read();
        let tip = c.chain.last().unwrap();
        RpcResponse::ok(json!({
            "chain": self.state.network.name(),
            "blocks": c.height(),
            "headers": c.height(),
            "bestblockhash": tip.hash,
            "nbits": format!("{:#010x}", c.nbits),
            "difficulty": pow::nbits_to_difficulty(c.nbits),
            "pow_limit": consensus::pow_limit(),
            "mediantime": tip.timestamp,
            "verificationprogress": 1.0,
            "initialblockdownload": false,
            "pruned": false,
            "checkpoints_count": blockchain::checkpoint::list().len(),
            "checkpoints_highest": blockchain::checkpoint::highest(),
            "mempool_len": c.mempool.len(),
            "mempool_size_bytes": c.mempool_size_bytes(),
            "min_relay_fee_per_byte": blockchain::MIN_RELAY_FEE_PER_BYTE,
            "circulating_xepc": to_coin(c.circulating_supply()),
            "circulating_ald": to_aldian(c.circulating_supply()),
            "max_supply_xepc": to_coin(consensus::max_supply()),
            "max_supply_ald": to_aldian(consensus::max_supply()),
            "era": c.current_era(),
            "subsidy_halving_interval": consensus::subsidy_halving_interval(),
            "blocks_until_halving": c.blocks_until_halving(),
            // Interval that applies to the next block (2,400 blocks = 10 hours).
            "difficulty_adjust_interval": crate::consensus::rules::retarget_interval_at(c.height() + 1),
            "retarget_timespan_hours": crate::consensus::rules::retarget_interval_at(c.height() + 1)
                * crate::consensus::rules::target_spacing_at(c.height() + 1)
                / 3600,
            "pow_algorithm": if crate::consensus::rules::xephash_active(c.height() + 1) {
                "xephash"
            } else {
                "sha3-256"
            },
            "xephash_activation_height": crate::consensus::rules::xephash_activation_height(),
            "state_root_activation_height": crate::consensus::rules::state_root_activation_height(),
            "consensus_fingerprint": self.state.fingerprint(),
            "datadir": datadir::as_str(&datadir::datadir()),
            "total_chainwork": c.total_chainwork().to_string(),
        }))
    }

    /// `getmetrics [format]`: counters of the node since it started (`node/src/metrics.rs`) and a few
    /// values read now. `format` is `json` (default) or `prometheus`.
    pub(in crate::rpc) fn m_getmetrics(&self, req: &RpcRequest) -> RpcResponse {
        let prometheus = match req.params.first().and_then(|v| v.as_str()) {
            None | Some("json") => false,
            Some("prometheus") => true,
            Some(other) => {
                return RpcResponse::err(&format!(
                    "unknown format \"{}\" (use json or prometheus)",
                    other
                ))
            }
        };
        let (height, mempool_size) = {
            let chain = self.state.chain.blocking_read();
            (chain.height(), chain.mempool.len() as u64)
        };
        let peers = lock_registry(&self.state.peer_registry).len() as u64;
        let uptime = metrics::uptime_secs();
        let m = metrics::metrics();
        if prometheus {
            let gauges = [
                ("xepay_height", "Height of the active chain", height),
                (
                    "xepay_mempool_size",
                    "Transactions in the mempool",
                    mempool_size,
                ),
                ("xepay_peers", "Connected peers", peers),
                (
                    "xepay_uptime_seconds",
                    "Seconds since the node started",
                    uptime,
                ),
            ];
            return RpcResponse::ok(json!({
                "format": "prometheus",
                "text": metrics::render_prometheus(m, &gauges),
            }));
        }
        let mut counters = serde_json::Map::new();
        for (name, _help, value) in m.snapshot() {
            counters.insert(name.to_string(), json!(value));
        }
        RpcResponse::ok(json!({
            "version": crate::version::VERSION,
            "uptime_seconds": uptime,
            "height": height,
            "mempool_size": mempool_size,
            "peers": peers,
            "counters": counters,
        }))
    }
}
