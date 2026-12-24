// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The mempool and the transaction queue: `txpoolstatus`, `txpoolcontent`, `getmempoolinfo`, `estimatefee`, `validatemempool`.

use crate::blockchain;
use crate::rpc::{to_aldian, to_coin, RpcHandler, RpcRequest, RpcResponse, DEFAULT_FEE_XEPC};
use crate::transaction::Transaction;
use crate::validation;
use serde_json::json;
use serde_json::Value;

impl RpcHandler {
    /// `txpoolstatus`: how many transactions are pending (in the mempool) and queued (waiting for
    /// an earlier nonce, see `chain/src/txpool.rs`).
    pub(in crate::rpc) fn m_txpoolstatus(&self) -> RpcResponse {
        let chain = self.state.chain.blocking_read();
        let (pending, queued) = chain.txpool_counts();
        RpcResponse::ok(json!({
            "pending": pending,
            "queued": queued,
            "max_pending": crate::blockchain::MEMPOOL_MAX_TXS,
            "max_pending_per_sender": crate::blockchain::MAX_PENDING_TXS_PER_SENDER,
            "max_queued": crate::txpool::MAX_QUEUED_TXS,
            "max_queued_per_sender": crate::txpool::MAX_QUEUED_TXS_PER_SENDER,
            "max_nonce_gap": crate::txpool::MAX_NONCE_GAP,
        }))
    }

    /// `txpoolcontent [address]`: the pending and the queued transactions, grouped by sender and
    /// nonce. With an address only that sender is listed. At most `TXPOOL_CONTENT_LIMIT`
    /// transactions per section are returned (`truncated` says so).
    pub(in crate::rpc) fn m_txpoolcontent(&self, req: &RpcRequest) -> RpcResponse {
        const TXPOOL_CONTENT_LIMIT: usize = 5_000;
        let only = match req.params.first() {
            None => None,
            Some(v) => match v.as_str() {
                Some(a) if !a.is_empty() => Some(a.to_string()),
                _ => return RpcResponse::err("txpoolcontent: the address must be a string"),
            },
        };
        let chain = self.state.chain.blocking_read();
        let wanted = |from: &str| only.as_deref().map(|a| a == from).unwrap_or(true);
        let (pending, pending_truncated) =
            txpool_group(chain.mempool.iter(), &wanted, TXPOOL_CONTENT_LIMIT);
        let (queued, queued_truncated) = txpool_group(
            chain.queued.iter().map(|q| &q.tx),
            &wanted,
            TXPOOL_CONTENT_LIMIT,
        );
        RpcResponse::ok(json!({
            "pending": pending,
            "queued": queued,
            "truncated": pending_truncated || queued_truncated,
        }))
    }

    pub(in crate::rpc) fn m_getmempoolinfo(&self) -> RpcResponse {
        let chain = self.state.chain.blocking_read();
        let txs = &chain.mempool;
        let count = txs.len();
        let mut total_amount: u64 = 0;
        let mut total_fee: u64 = 0;
        for tx in txs {
            total_amount = total_amount.saturating_add(tx.amount);
            total_fee = total_fee.saturating_add(tx.fee);
        }
        let avg_fee = if count > 0 {
            total_fee / count as u64
        } else {
            0
        };
        RpcResponse::ok(json!({
            "size": count,
            "size_bytes": chain.mempool_size_bytes(),
            "max_size_bytes": blockchain::MAX_MEMPOOL_SIZE_BYTES,
            "min_relay_fee_per_byte": blockchain::MIN_RELAY_FEE_PER_BYTE,
            "total_amount_xepc": to_coin(total_amount),
            "total_amount_ald": to_aldian(total_amount),
            "total_fee_xepc": to_coin(total_fee),
            "total_fee_ald": to_aldian(total_fee),
            "avg_fee_xepc": to_coin(avg_fee),
            "avg_fee_ald": to_aldian(avg_fee),
            "default_fee_xepc": to_coin(DEFAULT_FEE_XEPC),
            "default_fee_ald": to_aldian(DEFAULT_FEE_XEPC),
            "max_txs": blockchain::MEMPOOL_MAX_TXS,
            "block_capacity_txs": crate::consensus::rules::max_tx_per_block_at(chain.height() + 1),
            "next_block_fee_rate_ald_per_byte": chain.next_block_fee_rate(),
        }))
    }

    /// Fee estimate (`estimatefee`): the default 0.01 XEPC
    /// while the next block has room, higher when the mempool is congested.
    pub(in crate::rpc) fn m_estimatefee(&self) -> RpcResponse {
        let chain = self.state.chain.blocking_read();
        let rate = chain.next_block_fee_rate();
        let fee = chain.suggested_fee(blockchain::TYPICAL_TX_SIZE_BYTES);
        RpcResponse::ok(json!({
            "default_fee_xepc": to_coin(DEFAULT_FEE_XEPC),
            "default_fee_ald": to_aldian(DEFAULT_FEE_XEPC),
            "next_block_fee_rate_ald_per_byte": rate,
            "suggested_fee_xepc": to_coin(fee),
            "suggested_fee_ald": to_aldian(fee),
            "typical_tx_size_bytes": blockchain::TYPICAL_TX_SIZE_BYTES,
            "mempool_txs": chain.mempool.len(),
            "block_capacity_txs": crate::consensus::rules::max_tx_per_block_at(chain.height() + 1),
            "congested": rate > 0,
        }))
    }

    pub(in crate::rpc) fn m_validatemempool(&self) -> RpcResponse {
        let chain = self.state.chain.blocking_read();
        let errors = validation::validate_mempool(&chain);
        let items: Vec<Value> = errors
            .iter()
            .map(|e| json!({"code": e.code, "message": e.message}))
            .collect();
        RpcResponse::ok(json!({
            "valid": items.is_empty(),
            "mempool_len": chain.mempool.len(),
            "errors": items,
        }))
    }
}

/// Group transactions by sender and nonce for `txpoolcontent`. Returns the JSON object and whether
/// the `limit` cut the list short.
pub(in crate::rpc) fn txpool_group<'a>(
    txs: impl Iterator<Item = &'a Transaction>,
    wanted: &dyn Fn(&str) -> bool,
    limit: usize,
) -> (Value, bool) {
    let mut by_sender: std::collections::BTreeMap<String, std::collections::BTreeMap<u64, Value>> =
        std::collections::BTreeMap::new();
    let mut count = 0usize;
    let mut truncated = false;
    for tx in txs {
        if !wanted(&tx.from) {
            continue;
        }
        if count >= limit {
            truncated = true;
            break;
        }
        count += 1;
        by_sender.entry(tx.from.clone()).or_default().insert(
            tx.nonce,
            json!({
                "txid": tx.txid,
                "to": tx.to,
                "amount_ald": tx.amount,
                "fee_ald": tx.fee,
                "nonce": tx.nonce,
            }),
        );
    }
    let mut senders = serde_json::Map::new();
    for (from, by_nonce) in by_sender {
        let mut nonces = serde_json::Map::new();
        for (nonce, value) in by_nonce {
            nonces.insert(nonce.to_string(), value);
        }
        senders.insert(from, Value::Object(nonces));
    }
    (Value::Object(senders), truncated)
}
