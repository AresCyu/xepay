// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Where the Stratum server gets its work and sends its blocks: the node.
//!
//! `NodeApi` is the whole interface, so the server can be tested with a made-up node. `RpcNode`
//! is the real one: it speaks the RPC of the local `xepayd` (`getblocktemplate`, `submitblock`,
//! `getbestblockhash`) with the cookie or the `rpcuser`/`rpcpassword` of the configuration. The
//! RPC port itself is never opened to the miners.

use crate::block::Block;
use crate::config::Config;
use crate::rpc;
use crate::transaction::Transaction;
use serde_json::{json, Value};

/// What the server needs from a node.
pub trait NodeApi: Send + Sync + 'static {
    /// Hash of the best block.
    fn best_hash(&self) -> Result<String, String>;
    /// A block template (nonce 0) paying `address`.
    fn template(&self, address: &str) -> Result<Block, String>;
    /// Hand a finished block to the node. `Ok` carries a short note for the log.
    fn submit(&self, block: &Block) -> Result<String, String>;
}

/// The node behind the RPC of this machine.
pub struct RpcNode {
    cfg: Config,
}

impl RpcNode {
    pub fn new() -> Self {
        RpcNode {
            cfg: Config::load_or_default(),
        }
    }
}

impl Default for RpcNode {
    fn default() -> Self {
        Self::new()
    }
}

fn text_u64(value: &Value, key: &str) -> Result<u64, String> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("template: {} is missing", key))?
        .parse::<u64>()
        .map_err(|_| format!("template: {} is not a number", key))
}

fn text_u128(value: &Value, key: &str) -> Result<u128, String> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("template: {} is missing", key))?
        .parse::<u128>()
        .map_err(|_| format!("template: {} is not a number", key))
}

/// Turn the answer of `getblocktemplate` into the block to mine (nonce 0). The steps are those of
/// `xepay-miner`; a malformed template is an error, never a silently empty block.
pub fn block_from_template(template: &Value, address: &str) -> Result<Block, String> {
    let height = template["height"]
        .as_u64()
        .ok_or_else(|| "template: height is missing".to_string())?;
    let previous_hash = template["previous_hash"]
        .as_str()
        .ok_or_else(|| "template: previous_hash is missing".to_string())?
        .to_string();
    let previous_chainwork = text_u128(template, "previous_chainwork")?;
    let previous_timestamp = text_u128(template, "previous_timestamp").unwrap_or(0);
    let nbits = template["nbits"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| "template: nbits is missing".to_string())?;
    let subsidy = text_u64(template, "subsidy_ald")?;
    let total_fees = text_u64(template, "total_fees_ald")?;
    let reward = text_u64(template, "reward_ald")?;
    let transactions: Vec<Transaction> = serde_json::from_value(template["mempool"].clone())
        .map_err(|e| format!("template: bad transactions: {}", e))?;
    let uncles: Vec<Block> = serde_json::from_value(template["uncles"].clone())
        .map_err(|e| format!("template: bad uncles: {}", e))?;
    let state_root = template["state_root"].as_str().unwrap_or("").to_string();

    let block = Block::new_for(
        height,
        previous_hash,
        subsidy,
        total_fees,
        nbits,
        transactions,
        address.to_string(),
        previous_chainwork,
    )?
    .with_min_timestamp(previous_timestamp)
    .with_uncles(uncles)
    .with_state_root(state_root);
    if block.reward != reward {
        return Err(format!(
            "template: reward mismatch (block {}, template {})",
            block.reward, reward
        ));
    }
    Ok(block)
}

impl NodeApi for RpcNode {
    fn best_hash(&self) -> Result<String, String> {
        let r = rpc::call_at(&self.cfg, "getbestblockhash", vec![]).map_err(|e| e.to_string())?;
        if !r.ok {
            return Err(r.error);
        }
        r.result
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| "getbestblockhash: not a string".to_string())
    }

    fn template(&self, address: &str) -> Result<Block, String> {
        let r = rpc::call_at(&self.cfg, "getblocktemplate", vec![json!(address)])
            .map_err(|e| e.to_string())?;
        if !r.ok {
            return Err(r.error);
        }
        block_from_template(&r.result, address)
    }

    fn submit(&self, block: &Block) -> Result<String, String> {
        let body = serde_json::to_value(block).map_err(|e| e.to_string())?;
        let r = rpc::call_at(&self.cfg, "submitblock", vec![body]).map_err(|e| e.to_string())?;
        if !r.ok {
            return Err(r.error);
        }
        Ok(format!("height {} hash {}", block.index, block.hash))
    }
}
