// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The address index: `getaddresstxs` (`docs/ADDRESS_INDEX.md`). The node must run with
//! `-addrindex`.

use crate::ed25519::address;
use crate::rpc::{to_aldian, to_coin, RpcHandler, RpcRequest, RpcResponse};
use crate::storage::index::addr_index::{self, Entry, Role, MAX_PAGE, POS_COINBASE};
use crate::validation;
use serde_json::{json, Value};

/// Entries in a page when the caller names no limit.
const DEFAULT_PAGE: usize = 50;

impl RpcHandler {
    /// `getaddresstxs <address> [limit] [cursor]`: where `address` sent, received or mined, newest
    /// block first, at most `limit` (default 50, at most 500) entries per call. `next_cursor` is
    /// `null` at the end of the history, else pass it as `cursor` to get the next page. A sender
    /// entry carries the hash of the key that signed and the hash of the next key, so the key
    /// chain of the account can be followed.
    pub(in crate::rpc) fn m_getaddresstxs(&self, req: &RpcRequest) -> RpcResponse {
        let address = match req.params.first().and_then(|v| v.as_str()) {
            Some(a) => a.to_string(),
            None => return RpcResponse::err("getaddresstxs requires an address"),
        };
        let limit = match req.params.get(1) {
            None | Some(Value::Null) => DEFAULT_PAGE,
            Some(v) => match v.as_u64().and_then(|n| usize::try_from(n).ok()) {
                Some(n) if (1..=MAX_PAGE).contains(&n) => n,
                _ => {
                    return RpcResponse::err(&format!(
                        "limit must be a number from 1 to {}",
                        MAX_PAGE
                    ))
                }
            },
        };
        let cursor = match req.params.get(2) {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_str() {
                Some(c) if !c.is_empty() => Some(c.to_string()),
                _ => {
                    return RpcResponse::err("cursor must be the next_cursor of an earlier answer")
                }
            },
        };
        let index = match addr_index::global() {
            Some(i) => i,
            None => {
                return RpcResponse::err(
                    "the address index is off: start the node with -addrindex (or addrindex=1 in the configuration file)",
                )
            }
        };
        // Same order everywhere: the chain first, then the index.
        let chain = self.state.chain.blocking_read();
        if !validation::is_valid_address(&address, &chain) {
            return RpcResponse::err("invalid address format");
        }
        let chain_tip = chain.chain.last().map(|b| b.index);
        let mut idx = index.lock().unwrap_or_else(|e| e.into_inner());
        let index_tip = match idx.tip() {
            Ok(t) => t,
            Err(e) => return RpcResponse::err(&e),
        };
        // One more than asked, to know whether there is a next page.
        let rows = match idx.txs_of(&address, cursor.as_deref(), limit.saturating_add(1)) {
            Ok(r) => r,
            Err(e) => return RpcResponse::err(&e),
        };
        drop(idx);
        let more = rows.len() > limit;
        let page: Vec<&Entry> = rows.iter().take(limit).collect();
        let next_cursor = if more {
            page.last().map(|e| e.cursor.clone())
        } else {
            None
        };
        let mut out: Vec<Value> = Vec::with_capacity(page.len());
        for e in page {
            // An entry whose block the chain no longer has (a reorganization in this very
            // moment) is left out; the index takes it out within seconds.
            if let Some(v) = describe(&chain.chain, e) {
                out.push(v);
            }
        }
        RpcResponse::ok(json!({
            "address": address,
            "chain_tip": chain_tip,
            "index_tip": index_tip,
            "synced": chain_tip == index_tip,
            "count": out.len(),
            "entries": out,
            "next_cursor": next_cursor,
        }))
    }
}

/// The JSON of one entry, `None` when the chain has no such block or transaction.
fn describe(chain: &[crate::block::Block], e: &Entry) -> Option<Value> {
    let block = chain.get(usize::try_from(e.height).ok()?)?;
    if block.index != e.height {
        return None;
    }
    let mut v = json!({
        "role": e.role.name(),
        "height": e.height,
        "position": e.position,
        "block_hash": block.hash,
        "block_mined_at": block.mined_at,
        "timestamp": block.timestamp.to_string(),
    });
    let obj = v.as_object_mut()?;
    match e.role {
        Role::Sender | Role::Receiver => {
            let tx = block.transactions.get(usize::try_from(e.position).ok()?)?;
            if tx.txid != e.id {
                return None;
            }
            obj.insert("txid".into(), json!(tx.txid));
            obj.insert("from".into(), json!(tx.from));
            obj.insert("to".into(), json!(tx.to));
            obj.insert("amount_xepc".into(), json!(to_coin(tx.amount)));
            obj.insert("amount_ald".into(), json!(to_aldian(tx.amount)));
            obj.insert("fee_ald".into(), json!(to_aldian(tx.fee)));
            obj.insert("nonce".into(), json!(tx.nonce));
            obj.insert("is_message".into(), json!(tx.is_message_tx()));
            if e.role == Role::Sender {
                // The key chain: the key that signed, and the one that has to sign the next.
                let signed_with = address::pubkey_hash20(&tx.public_key).map(hex::encode).ok();
                obj.insert("key_hash".into(), json!(signed_with));
                obj.insert(
                    "next_key_hash".into(),
                    json!(hex::encode(&tx.next_auth_hash)),
                );
            }
        }
        Role::Miner => {
            if e.position != POS_COINBASE || block.coinbase_txid != e.id {
                return None;
            }
            obj.insert("txid".into(), json!(block.coinbase_txid));
            obj.insert("reward_ald".into(), json!(to_aldian(block.reward)));
            obj.insert("subsidy_ald".into(), json!(to_aldian(block.subsidy)));
        }
        Role::UncleMiner => {
            let k = usize::try_from(u32::MAX.checked_sub(1)?.checked_sub(e.position)?).ok()?;
            let uncle = block.uncles.get(k)?;
            if uncle.hash != e.id {
                return None;
            }
            obj.insert("uncle_hash".into(), json!(uncle.hash));
            obj.insert("uncle_height".into(), json!(uncle.index));
        }
    }
    Some(v)
}
