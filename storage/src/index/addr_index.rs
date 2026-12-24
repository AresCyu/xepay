// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The address index (`-addrindex`, see `docs/ADDRESS_INDEX.md`).
//!
//! For every address it keeps, newest first, where the address took part in a block: as the
//! sender of a transaction (`s`), as the receiver (`r`), as the miner (`c`, the coinbase) or as
//! the miner of an uncle (`u`). The account model keeps one address through every key rotation,
//! so the history of an address is also the history of its key chain: each `s` entry belongs to
//! a transaction that carries the key it was signed with and the hash of the next key.
//!
//! The index follows the ACTIVE chain and is not a part of it. `sync` compares the index with the
//! chain it is given: blocks that the chain no longer has are removed (a reorganization), blocks
//! that are new are added, one atomic batch per block. So nothing in the consensus code has to
//! call the index, and a crash, a stopped node, or a node run without the flag leaves nothing
//! behind that the next `sync` cannot repair. The data is a second key-value store
//! (`<datadir>/addrindex`, the same engine as the rest); deleting the folder rebuilds it.
//!
//! Keys (all in the one table):
//!
//! - `a` address `0x00` `!height` `position` `role`: one entry of an address. `!height` is the
//!   bitwise inverse of the big-endian height, so that a scan in key order is newest-first. The
//!   position is the index of the transaction in its block, `u32::MAX` for the coinbase and
//!   `u32::MAX - 1 - k` for the k-th uncle. The value is the txid (or the hash of the uncle).
//! - `t` txid: `height` (8 bytes) and `position` (4 bytes), a transaction lookup.
//! - `b` `height`: the hash of the block that was indexed at that height and every key that the
//!   block added, so that the block can be taken out again without the block itself.
//! - `m` `tip`, `m` `genesis`, `m` `version`: where the index stands and which chain it is of.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use crate::block::Block;
use crate::storage::kv::KvDb;

/// The layout version. A different number in the store is an error, not a guess.
const VERSION: &[u8] = b"1";
/// Length of the part of an `a` key after the address and its `0x00`: height, position, role.
/// It is also the cursor of a page (in hex).
const CURSOR_LEN: usize = 8 + 4 + 1;
/// Position of the coinbase in its block.
pub const POS_COINBASE: u32 = u32::MAX;
/// Largest page that `txs_of` gives.
pub const MAX_PAGE: usize = 500;

const KEY_TIP: &[u8] = b"m|tip";
const KEY_GENESIS: &[u8] = b"m|genesis";
const KEY_VERSION: &[u8] = b"m|version";

/// Why an entry is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Sender,
    Receiver,
    Miner,
    UncleMiner,
}

impl Role {
    fn byte(self) -> u8 {
        match self {
            Role::Sender => b's',
            Role::Receiver => b'r',
            Role::Miner => b'c',
            Role::UncleMiner => b'u',
        }
    }

    fn from_byte(b: u8) -> Option<Role> {
        match b {
            b's' => Some(Role::Sender),
            b'r' => Some(Role::Receiver),
            b'c' => Some(Role::Miner),
            b'u' => Some(Role::UncleMiner),
            _ => None,
        }
    }

    /// The word the RPC gives.
    pub fn name(self) -> &'static str {
        match self {
            Role::Sender => "sender",
            Role::Receiver => "receiver",
            Role::Miner => "miner",
            Role::UncleMiner => "uncle_miner",
        }
    }
}

/// One line of the history of an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub height: u64,
    /// Index of the transaction in its block; see the module text for the two special ones.
    pub position: u32,
    pub role: Role,
    /// The txid, or the hash of the uncle for `UncleMiner`.
    pub id: String,
    /// The cursor that continues after this entry (`txs_of`).
    pub cursor: String,
}

/// What a `sync` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncReport {
    /// Blocks that were taken out (a reorganization).
    pub removed: u64,
    /// Blocks that were added.
    pub added: u64,
    /// The height the index stands at afterwards (`None`: empty).
    pub tip: Option<u64>,
    /// True when blocks of the chain are still not indexed (`max_blocks` was reached).
    pub behind: bool,
}

pub struct AddrIndex {
    db: KvDb,
}

fn address_ok(address: &str) -> bool {
    !address.is_empty() && !address.as_bytes().contains(&0)
}

fn address_prefix(address: &str) -> Vec<u8> {
    let mut p = Vec::with_capacity(address.len().saturating_add(2));
    p.push(b'a');
    p.extend_from_slice(address.as_bytes());
    p.push(0);
    p
}

fn entry_key(address: &str, height: u64, position: u32, role: Role) -> Vec<u8> {
    let mut k = address_prefix(address);
    k.extend_from_slice(&(!height).to_be_bytes());
    k.extend_from_slice(&position.to_be_bytes());
    k.push(role.byte());
    k
}

fn tx_key(txid: &str) -> Vec<u8> {
    let mut k = Vec::with_capacity(txid.len().saturating_add(2));
    k.extend_from_slice(b"t|");
    k.extend_from_slice(txid.as_bytes());
    k
}

fn block_key(height: u64) -> Vec<u8> {
    let mut k = Vec::with_capacity(10);
    k.extend_from_slice(b"b|");
    k.extend_from_slice(&height.to_be_bytes());
    k
}

/// Every (key, value) that `block` adds to the index.
pub fn entries_of(block: &Block) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let h = block.index;
    for (i, tx) in block.transactions.iter().enumerate() {
        let position = match u32::try_from(i) {
            Ok(p) if p < u32::MAX - 1000 => p,
            _ => break,
        };
        if tx.txid.is_empty() {
            continue;
        }
        if address_ok(&tx.from) {
            out.push((
                entry_key(&tx.from, h, position, Role::Sender),
                tx.txid.as_bytes().to_vec(),
            ));
        }
        if address_ok(&tx.to) {
            out.push((
                entry_key(&tx.to, h, position, Role::Receiver),
                tx.txid.as_bytes().to_vec(),
            ));
        }
        let mut loc = h.to_be_bytes().to_vec();
        loc.extend_from_slice(&position.to_be_bytes());
        out.push((tx_key(&tx.txid), loc));
    }
    if !block.coinbase_txid.is_empty() && address_ok(&block.mined_for) {
        out.push((
            entry_key(&block.mined_for, h, POS_COINBASE, Role::Miner),
            block.coinbase_txid.as_bytes().to_vec(),
        ));
        let mut loc = h.to_be_bytes().to_vec();
        loc.extend_from_slice(&POS_COINBASE.to_be_bytes());
        out.push((tx_key(&block.coinbase_txid), loc));
    }
    for (k, u) in block.uncles.iter().enumerate() {
        let k = match u32::try_from(k) {
            Ok(k) if k < 1000 => k,
            _ => break,
        };
        if u.hash.is_empty() || !address_ok(&u.mined_for) {
            continue;
        }
        let position = u32::MAX - 1 - k;
        out.push((
            entry_key(&u.mined_for, h, position, Role::UncleMiner),
            u.hash.as_bytes().to_vec(),
        ));
    }
    out
}

/// `(key, key, ...)` of a block record: the hash, then each key with a two-byte length.
fn encode_record(hash: &str, keys: &[&Vec<u8>]) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    let hb = hash.as_bytes();
    let hl = u8::try_from(hb.len()).map_err(|_| "block hash too long".to_string())?;
    v.push(hl);
    v.extend_from_slice(hb);
    for k in keys {
        let l = u16::try_from(k.len()).map_err(|_| "index key too long".to_string())?;
        v.extend_from_slice(&l.to_be_bytes());
        v.extend_from_slice(k);
    }
    Ok(v)
}

/// The inverse of `encode_record`: the hash and the keys.
fn decode_record(v: &[u8]) -> Result<(String, Vec<Vec<u8>>), String> {
    let bad = || "the address index has a damaged block record".to_string();
    let hl = usize::from(*v.first().ok_or_else(bad)?);
    let mut at = 1usize;
    let end = at.checked_add(hl).ok_or_else(bad)?;
    let hash = String::from_utf8(v.get(at..end).ok_or_else(bad)?.to_vec()).map_err(|_| bad())?;
    at = end;
    let mut keys = Vec::new();
    while at < v.len() {
        let lb = v
            .get(at..at.checked_add(2).ok_or_else(bad)?)
            .ok_or_else(bad)?;
        let l = usize::from(u16::from_be_bytes([lb[0], lb[1]]));
        at = at.checked_add(2).ok_or_else(bad)?;
        let end = at.checked_add(l).ok_or_else(bad)?;
        keys.push(v.get(at..end).ok_or_else(bad)?.to_vec());
        at = end;
    }
    Ok((hash, keys))
}

impl AddrIndex {
    /// Open the index in `path`. A folder of another engine is moved aside first (the index can
    /// always be rebuilt), and a folder of another layout version is an error.
    pub fn open(path: &Path) -> Result<Self, String> {
        crate::storage::kv::set_aside(path)?;
        let mut db = KvDb::open(path)?;
        match db.get(KEY_VERSION)? {
            None => db.put(KEY_VERSION, VERSION)?,
            Some(v) if v == VERSION => {}
            Some(v) => {
                return Err(format!(
                    "the address index has layout version {}, this build uses {}; delete {} to rebuild it",
                    String::from_utf8_lossy(&v),
                    String::from_utf8_lossy(VERSION),
                    path.display()
                ))
            }
        }
        Ok(AddrIndex { db })
    }

    /// The height the index stands at, `None` when it is empty.
    pub fn tip(&mut self) -> Result<Option<u64>, String> {
        match self.db.get(KEY_TIP)? {
            None => Ok(None),
            Some(v) => {
                let b: [u8; 8] = v
                    .as_slice()
                    .try_into()
                    .map_err(|_| "the address index has a damaged tip".to_string())?;
                Ok(Some(u64::from_be_bytes(b)))
            }
        }
    }

    fn block_record(&mut self, height: u64) -> Result<(String, Vec<Vec<u8>>), String> {
        match self.db.get(&block_key(height))? {
            Some(v) => decode_record(&v),
            None => Err(format!(
                "the address index has no record of block {}",
                height
            )),
        }
    }

    /// Take the block at `height` out (it is the tip of the index).
    fn remove_tip(&mut self, height: u64) -> Result<(), String> {
        let (_, keys) = self.block_record(height)?;
        let mut batch = crate::storage::kv::KvBatch::new();
        for k in &keys {
            batch.delete(k);
        }
        batch.delete(&block_key(height));
        match height.checked_sub(1) {
            Some(prev) => batch.put(KEY_TIP, &prev.to_be_bytes()),
            None => batch.delete(KEY_TIP),
        }
        self.db.write(batch, false)
    }

    fn add_block(&mut self, block: &Block) -> Result<(), String> {
        let entries = entries_of(block);
        let keys: Vec<&Vec<u8>> = entries.iter().map(|(k, _)| k).collect();
        let record = encode_record(&block.hash, &keys)?;
        let mut batch = crate::storage::kv::KvBatch::new();
        for (k, v) in &entries {
            batch.put(k, v);
        }
        batch.put(&block_key(block.index), &record);
        batch.put(KEY_TIP, &block.index.to_be_bytes());
        self.db.write(batch, false)
    }

    /// Bring the index in line with `chain` (the active chain, genesis first, the block at
    /// position `i` has index `i`): take out what the chain no longer has, add at most
    /// `max_blocks` new blocks. Call it again while `behind` is set.
    pub fn sync(&mut self, chain: &[Block], max_blocks: usize) -> Result<SyncReport, String> {
        let mut report = SyncReport::default();
        let genesis = match chain.first() {
            Some(g) => g,
            None => return Ok(report),
        };
        match self.db.get(KEY_GENESIS)? {
            None => self.db.put(KEY_GENESIS, genesis.hash.as_bytes())?,
            Some(g) if g == genesis.hash.as_bytes() => {}
            Some(_) => {
                return Err(
                    "the address index belongs to another chain; delete its folder to rebuild it"
                        .to_string(),
                )
            }
        }
        let mut tip = self.tip()?;
        // Reorganization: the index holds blocks that the chain does not.
        while let Some(h) = tip {
            let on_chain = usize::try_from(h).ok().and_then(|p| chain.get(p));
            let (stored, _) = self.block_record(h)?;
            match on_chain {
                Some(b) if b.index == h && b.hash == stored => break,
                _ => {
                    self.remove_tip(h)?;
                    report.removed = report.removed.saturating_add(1);
                    tip = h.checked_sub(1);
                }
            }
        }
        let mut next = match tip {
            Some(h) => h.checked_add(1).ok_or("height overflow")?,
            None => 0,
        };
        let mut left = max_blocks;
        loop {
            let pos = usize::try_from(next).map_err(|_| "height overflow".to_string())?;
            let block = match chain.get(pos) {
                Some(b) => b,
                None => break,
            };
            if left == 0 {
                report.behind = true;
                break;
            }
            if block.index != next {
                return Err(format!(
                    "the chain is not in height order at position {} (block {})",
                    pos, block.index
                ));
            }
            self.add_block(block)?;
            report.added = report.added.saturating_add(1);
            left = left.saturating_sub(1);
            tip = Some(next);
            next = next.checked_add(1).ok_or("height overflow")?;
        }
        if report.added > 0 || report.removed > 0 {
            self.db.flush()?;
        }
        report.tip = tip;
        Ok(report)
    }

    /// The history of `address`, newest first: at most `limit` entries (`MAX_PAGE + 1` at most: the
    /// RPC asks for one more than a page, to know whether another page follows), after `cursor`
    /// (the `cursor` of the last entry of the page before) when given.
    pub fn txs_of(
        &mut self,
        address: &str,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Entry>, String> {
        if !address_ok(address) {
            return Err("invalid address".to_string());
        }
        let prefix = address_prefix(address);
        let mut start = prefix.clone();
        if let Some(c) = cursor {
            let rest = hex::decode(c).map_err(|_| "the cursor is not hex".to_string())?;
            if rest.len() != CURSOR_LEN {
                return Err("the cursor is not one that this index gave".to_string());
            }
            start.extend_from_slice(&rest);
            start.push(0); // the first key after the cursor's own
        }
        let rows = self
            .db
            .scan(&prefix, &start, limit.min(MAX_PAGE.saturating_add(1)))?;
        let mut out = Vec::with_capacity(rows.len());
        for (key, value) in rows {
            let damaged = || "the address index has a damaged entry".to_string();
            let rest = key
                .get(prefix.len()..)
                .filter(|r| r.len() == CURSOR_LEN)
                .ok_or_else(damaged)?;
            let mut h = [0u8; 8];
            h.copy_from_slice(&rest[0..8]);
            let mut p = [0u8; 4];
            p.copy_from_slice(&rest[8..12]);
            out.push(Entry {
                height: !u64::from_be_bytes(h),
                position: u32::from_be_bytes(p),
                role: Role::from_byte(rest[12]).ok_or_else(damaged)?,
                id: String::from_utf8(value).map_err(|_| damaged())?,
                cursor: hex::encode(rest),
            });
        }
        Ok(out)
    }

    /// Where the transaction `txid` is (height, position), `None` when it is not indexed.
    pub fn tx_location(&mut self, txid: &str) -> Result<Option<(u64, u32)>, String> {
        match self.db.get(&tx_key(txid))? {
            None => Ok(None),
            Some(v) if v.len() == 12 => {
                let mut h = [0u8; 8];
                h.copy_from_slice(&v[0..8]);
                let mut p = [0u8; 4];
                p.copy_from_slice(&v[8..12]);
                Ok(Some((u64::from_be_bytes(h), u32::from_be_bytes(p))))
            }
            Some(_) => Err("the address index has a damaged transaction entry".to_string()),
        }
    }
}

static GLOBAL: OnceLock<Mutex<AddrIndex>> = OnceLock::new();

/// Make `index` the index of this process (the node calls it once, with `-addrindex`). Returns
/// false when one is installed already.
pub fn install(index: AddrIndex) -> bool {
    GLOBAL.set(Mutex::new(index)).is_ok()
}

/// The index of this process, `None` when the node runs without `-addrindex`.
pub fn global() -> Option<&'static Mutex<AddrIndex>> {
    GLOBAL.get()
}
