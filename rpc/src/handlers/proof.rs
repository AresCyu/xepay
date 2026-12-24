// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Light client proofs: `getaccountproof` (`docs/LIGHT_CLIENT_PROOFS.md`).

use crate::rpc::{RpcHandler, RpcRequest, RpcResponse};
use crate::storage::proof;
use crate::storage::state::{account_leaf_key, account_leaf_value};
use crate::validation;
use serde_json::json;

impl RpcHandler {
    /// `getaccountproof <address> [blockhash]`: the account (balance, nonce, hash of the key that
    /// must sign next) with a Merkle proof against the `state_root` of the block header at the
    /// tip. A client that trusts the header needs nothing else: it hashes the proof nodes
    /// (`storage/src/accounts/proof.rs`). An address that is not in the state gets a proof of
    /// absence. The node keeps only the current state, so `blockhash` can only be the tip
    /// (or `latest`, the default); any other block is refused with the tip it could answer for.
    pub(in crate::rpc) fn m_getaccountproof(&self, req: &RpcRequest) -> RpcResponse {
        let address = match req.params.first().and_then(|v| v.as_str()) {
            Some(a) => a.to_string(),
            None => return RpcResponse::err("getaccountproof requires an address"),
        };
        let wanted = req
            .params
            .get(1)
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let chain = self.state.chain.blocking_read();
        if !validation::is_valid_address(&address, &chain) {
            return RpcResponse::err("invalid address format");
        }
        let tip = match chain.chain.last() {
            Some(t) => t,
            None => return RpcResponse::err("the chain is empty"),
        };
        if let Some(hash) = wanted.as_deref() {
            if hash != "latest" && hash != tip.hash {
                return RpcResponse::err(&format!(
                    "the node proves the current state only: the tip is block {} ({})",
                    tip.index, tip.hash
                ));
            }
        }
        if !crate::consensus::rules::state_root_active(tip.index) {
            return RpcResponse::err(
                "the block header at this height does not commit to the state",
            );
        }
        match chain.state.tip() {
            Some(st) if st.height == tip.index && st.hash == tip.hash => {}
            _ => return RpcResponse::err("the state is not at the chain tip right now; try again"),
        }
        if chain.state.state_root() != tip.state_root {
            return RpcResponse::err("the state root differs from the block header; try again");
        }
        let account = match chain.state.get_account(&address) {
            Ok(a) => a,
            Err(e) => return RpcResponse::err(&e),
        };
        let nodes = match chain.state.prove_account(&address) {
            Ok(n) => n,
            Err(e) => return RpcResponse::err(&e),
        };
        // Check our own answer before giving it away.
        let mut root = [0u8; 32];
        match hex::decode(&tip.state_root) {
            Ok(b) if b.len() == 32 => root.copy_from_slice(&b),
            _ => return RpcResponse::err("the state root of the block header is not 32 bytes"),
        }
        let proved = match proof::verify(&root, &account_leaf_key(&address), &nodes) {
            Ok(v) => v,
            Err(e) => {
                return RpcResponse::err(&format!("internal: the proof does not verify: {}", e))
            }
        };
        let expected = account.as_ref().map(account_leaf_value);
        if proved != expected {
            return RpcResponse::err("internal: the proof does not match the account");
        }
        // The key that has to sign the next transaction: the account's own record, or key 0
        // (its hash is part of the address) when the account has never rotated.
        let next_key_hash = chain.state.auth_hash_of(&address).map(hex::encode);
        let rotated = account
            .as_ref()
            .map(|a| !a.auth_hash.is_empty())
            .unwrap_or(false);
        let account_json = account.as_ref().map(|a| {
            json!({
                "balance_ald": a.balance,
                "nonce": a.nonce,
                "immature_rewards": a.immature_rewards.iter()
                    .map(|(h, v)| json!({"height": h, "amount_ald": v}))
                    .collect::<Vec<_>>(),
                "code_size": a.code.len(),
                "storage_entries": a.storage.len(),
            })
        });
        RpcResponse::ok(json!({
            "address": address,
            "block_height": tip.index,
            "block_hash": tip.hash,
            "state_root": tip.state_root,
            "exists": account.is_some(),
            "account": account_json,
            "next_key_hash": next_key_hash,
            "key_rotated": rotated,
            "account_rlp": account.as_ref().map(|a| hex::encode(rlp::encode(a))),
            "trie_key": hex::encode(account_leaf_key(&address)),
            "value_hash": expected.map(hex::encode),
            "proof": nodes.iter().map(hex::encode).collect::<Vec<_>>(),
            "proof_format": "xepay-mpt-v1",
        }))
    }
}
