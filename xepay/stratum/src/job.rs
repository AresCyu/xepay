// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! A mining job and the judgement of a share.
//!
//! A job is one block template for one reward address. Everything in the header is fixed by the
//! node except the nonce, so the miner needs only the seal hash (the header hash without the
//! nonce, `Block::seal_hash`), the height (it selects the Xephash epoch) and the targets.
//!
//! The 64-bit nonce is split between the connections of a server: the top 16 bits are the
//! extranonce of the connection, the miner counts in the low 48 bits. Two connections can
//! therefore never submit the same nonce for the same job, and a replayed share is caught by a
//! plain set of `(job, nonce)` pairs.

use crate::block::Block;
use crate::pow::nbits_to_target;
use crate::stratum::target;
use std::time::Instant;

/// Bits of the nonce that belong to the miner (the rest is the extranonce).
pub const NONCE_BITS: u32 = 48;

/// What a nonce amounts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareKind {
    /// Meets the target of the network: a block.
    Block,
    /// Meets the share target only.
    Share,
    /// Meets neither.
    Low,
}

/// The first nonce of a connection with this extranonce.
pub fn nonce_base(extranonce: u16) -> u64 {
    u64::from(extranonce) << NONCE_BITS
}

/// True when `nonce` lies in the range of the connection with this extranonce.
pub fn nonce_in_range(extranonce: u16, nonce: u64) -> bool {
    (nonce >> NONCE_BITS) == u64::from(extranonce)
}

/// Judge a hash result against the two targets. Pure, so it can be tested with made-up values.
pub fn judge(
    result: &[u8; 32],
    network_target: &[u8; 32],
    share_target: &[u8; 32],
) -> ShareKind {
    if result <= network_target {
        ShareKind::Block
    } else if result <= share_target {
        ShareKind::Share
    } else {
        ShareKind::Low
    }
}

/// One block template for one address.
pub struct Job {
    pub id: String,
    pub height: u64,
    pub previous_hash: String,
    pub nbits: u32,
    pub seal: [u8; 32],
    pub network_target: [u8; 32],
    /// Generation of the chain tip when the template was taken (see `server.rs`).
    pub generation: u64,
    pub created: Instant,
    block: Block,
}

impl Job {
    /// Build a job from a template block (nonce 0). Fails when the block cannot be mined with
    /// Xephash: before the activation height the work is the plain header hash, which Stratum
    /// does not serve, and a zero target can never be met.
    pub fn from_block(id: String, block: Block) -> Result<Job, String> {
        if !crate::consensus::rules::xephash_active(block.index) {
            return Err(format!(
                "height {} is before the Xephash activation; Stratum serves Xephash only",
                block.index
            ));
        }
        let network_target = nbits_to_target(block.nbits);
        if target::is_zero(&network_target) {
            return Err("the template has an impossible difficulty".to_string());
        }
        Ok(Job {
            id,
            height: block.index,
            previous_hash: block.previous_hash.clone(),
            nbits: block.nbits,
            seal: block.seal_hash(),
            network_target,
            generation: 0,
            created: Instant::now(),
            block,
        })
    }

    /// The finished block for a winning nonce.
    pub fn block_with_nonce(&self, nonce: u64) -> Block {
        let mut block = self.block.clone();
        block.nonce = nonce;
        block.hash = block.calculate_hash();
        block
    }

    /// The reward address of the template.
    pub fn address(&self) -> &str {
        &self.block.mined_for
    }

    /// Hash `nonce` (light mode: only the epoch cache, a few milliseconds) and judge the result.
    pub fn evaluate(&self, nonce: u64, share_target: &[u8; 32]) -> Result<ShareKind, String> {
        let engine = crate::pow::xephash_engine()?;
        let out = engine
            .verify(self.height, &self.seal, nonce)
            .map_err(|e| e.to_string())?;
        Ok(judge(&out.result, &self.network_target, share_target))
    }
}
