// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! State snapshots: a copy of every account at one block height, in one text file.
//!
//! A snapshot is checked, never trusted:
//!
//! 1. The state root is computed again from the entries (the same trie that the state database
//!    uses) and must equal the root in the file header.
//! 2. From `STATE_ROOT_ACTIVATION` on, the header of the block at that height commits to the same
//!    root, so a snapshot can be compared with a block whose proof of work the node has checked.
//!    A snapshot of a height below the activation cannot be checked this way and is refused.
//!
//! File format (UTF-8, one entry per line, sorted by address, nothing else):
//!
//! ```text
//! XEPAY-SNAPSHOT 1
//! network=main
//! height=120000
//! hash=<block hash>
//! state_root=<hex>
//! accounts=<n>
//! pubkeys=<m>
//! A <address> <hex of the RLP of the account>
//! P <address> <hex of the registered public key>
//! ```
//!
//! What a snapshot is used for: a backup that can be verified, and a start that skips replaying
//! the old blocks (`xepayd -loadsnapshot=<file>`). It does NOT replace the block files: the node
//! still keeps the whole chain (see `docs/SNAPSHOTS.md`).

use std::collections::BTreeMap;

use crate::block::Block;
use crate::blockchain::Blockchain;
use crate::storage::{Account, StateDB, StateTip};

const MAGIC: &str = "XEPAY-SNAPSHOT 1";
/// More entries than this are refused when a file is read.
pub const MAX_ENTRIES: u64 = 100_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub network: String,
    pub height: u64,
    pub hash: String,
    pub state_root: String,
    pub accounts: BTreeMap<String, Account>,
    pub pubkeys: BTreeMap<String, Vec<u8>>,
}

fn field<'a>(lines: &mut std::str::Lines<'a>, name: &str) -> Result<&'a str, String> {
    let line = lines
        .next()
        .ok_or_else(|| format!("snapshot header: {} is missing", name))?;
    line.strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('='))
        .ok_or_else(|| format!("snapshot header: expected {}=..., got \"{}\"", name, line))
}

fn number(text: &str, name: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .map_err(|_| format!("snapshot header: {} is not a number", name))
}

fn valid_address(address: &str) -> bool {
    !address.is_empty()
        && !address.starts_with('\0')
        && !address.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Snapshot {
    /// Read the whole state of the database. The database must have no open block.
    pub fn capture(
        state: &StateDB,
        network: &str,
        height: u64,
        hash: &str,
    ) -> Result<Snapshot, String> {
        let (accounts, pubkeys) = state.export_all()?;
        let state_root = crate::storage::state::root_of_entries(&accounts, &pubkeys);
        if state_root != state.state_root() {
            return Err(
                "the trie root differs from the stored accounts; run -reindex first".to_string(),
            );
        }
        let snapshot = Snapshot {
            network: network.to_string(),
            height,
            hash: hash.to_string(),
            state_root,
            accounts,
            pubkeys,
        };
        if let Some(bad) = snapshot
            .accounts
            .keys()
            .chain(snapshot.pubkeys.keys())
            .find(|a| !valid_address(a))
        {
            return Err(format!(
                "address \"{}\" cannot be written to a snapshot",
                bad
            ));
        }
        Ok(snapshot)
    }

    /// The state root of the entries (not the one in the header).
    pub fn computed_root(&self) -> String {
        crate::storage::state::root_of_entries(&self.accounts, &self.pubkeys)
    }

    /// The file text.
    pub fn encode(&self) -> String {
        let mut out = String::new();
        out.push_str(MAGIC);
        out.push('\n');
        out.push_str(&format!("network={}\n", self.network));
        out.push_str(&format!("height={}\n", self.height));
        out.push_str(&format!("hash={}\n", self.hash));
        out.push_str(&format!("state_root={}\n", self.state_root));
        out.push_str(&format!("accounts={}\n", self.accounts.len()));
        out.push_str(&format!("pubkeys={}\n", self.pubkeys.len()));
        for (address, account) in &self.accounts {
            out.push_str(&format!(
                "A {} {}\n",
                address,
                hex::encode(rlp::encode(account))
            ));
        }
        for (address, key) in &self.pubkeys {
            out.push_str(&format!("P {} {}\n", address, hex::encode(key)));
        }
        out
    }

    /// Read a snapshot. Every line is checked: a wrong header, a count that does not match, a
    /// duplicate address, an account that is not in its canonical RLP form, or a stray line is an
    /// error. The state root is NOT compared here (see `check_root`).
    pub fn decode(text: &str) -> Result<Snapshot, String> {
        let mut lines = text.lines();
        if lines.next() != Some(MAGIC) {
            return Err("this is not a XEPAY snapshot (version 1)".to_string());
        }
        let network = field(&mut lines, "network")?.to_string();
        let height = number(field(&mut lines, "height")?, "height")?;
        let hash = field(&mut lines, "hash")?.to_string();
        let state_root = field(&mut lines, "state_root")?.to_string();
        let account_count = number(field(&mut lines, "accounts")?, "accounts")?;
        let pubkey_count = number(field(&mut lines, "pubkeys")?, "pubkeys")?;
        if account_count > MAX_ENTRIES || pubkey_count > MAX_ENTRIES {
            return Err("snapshot header: too many entries".to_string());
        }

        let mut accounts = BTreeMap::new();
        let mut pubkeys = BTreeMap::new();
        for line in lines {
            let mut parts = line.split(' ');
            let (kind, address, data) =
                match (parts.next(), parts.next(), parts.next(), parts.next()) {
                    (Some(k), Some(a), Some(d), None) => (k, a, d),
                    _ => {
                        return Err(format!(
                            "snapshot: malformed line \"{}\"",
                            line.chars().take(40).collect::<String>()
                        ))
                    }
                };
            if !valid_address(address) {
                return Err(format!("snapshot: bad address \"{}\"", address));
            }
            let bytes =
                hex::decode(data).map_err(|_| format!("snapshot: bad hex for {}", address))?;
            match kind {
                "A" => {
                    let account: Account = rlp::decode(&bytes)
                        .map_err(|e| format!("snapshot: bad account {}: {}", address, e))?;
                    if rlp::encode(&account).to_vec() != bytes {
                        return Err(format!(
                            "snapshot: account {} is not in canonical form",
                            address
                        ));
                    }
                    if accounts.insert(address.to_string(), account).is_some() {
                        return Err(format!("snapshot: duplicate account {}", address));
                    }
                }
                "P" => {
                    if bytes.is_empty() {
                        return Err(format!("snapshot: empty public key for {}", address));
                    }
                    if pubkeys.insert(address.to_string(), bytes).is_some() {
                        return Err(format!("snapshot: duplicate public key {}", address));
                    }
                }
                other => return Err(format!("snapshot: unknown entry type \"{}\"", other)),
            }
        }
        if accounts.len() as u64 != account_count || pubkeys.len() as u64 != pubkey_count {
            return Err("snapshot: the number of entries does not match the header".to_string());
        }
        Ok(Snapshot {
            network,
            height,
            hash,
            state_root,
            accounts,
            pubkeys,
        })
    }

    /// The root computed from the entries must be the root in the header.
    pub fn check_root(&self) -> Result<(), String> {
        let computed = self.computed_root();
        if computed != self.state_root {
            return Err(format!(
                "state root mismatch: the entries give {}, the header says {}",
                computed, self.state_root
            ));
        }
        Ok(())
    }

    /// Compare with the block at the same height of the node's own chain (whose proof of work the
    /// node has checked): network, hash and, from the activation height, the committed state root.
    pub fn check_against_block(&self, block: &Block, network: &str) -> Result<(), String> {
        if self.network != network {
            return Err(format!(
                "the snapshot is for the {} network, this node runs {}",
                self.network, network
            ));
        }
        if block.index != self.height || block.hash != self.hash {
            return Err(format!(
                "the snapshot does not belong to this chain: block {} has another hash",
                self.height
            ));
        }
        if !crate::consensus::rules::state_root_active(self.height) {
            return Err(format!(
                "height {} is below the state-root activation ({}): the block header does not commit to the state, so the snapshot cannot be verified",
                self.height,
                crate::consensus::rules::state_root_activation_height()
            ));
        }
        if block.state_root != self.state_root {
            return Err(
                "the snapshot state root differs from the one in the block header".to_string(),
            );
        }
        Ok(())
    }
}

/// Folder for snapshot files: `<datadir>/snapshots`.
pub fn snapshots_dir() -> std::path::PathBuf {
    crate::node::datadir::datadir().join("snapshots")
}

/// The path of a snapshot file. Only a plain file name is accepted (letters, digits, `.`, `_`,
/// `-`), so an RPC call or a command line cannot reach any other folder.
pub fn path_for(name: &str) -> Result<std::path::PathBuf, String> {
    let ok = !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-');
    if !ok {
        return Err(
            "the snapshot name must be a plain file name (letters, digits, . _ -)".to_string(),
        );
    }
    Ok(snapshots_dir().join(name))
}

/// Write a snapshot file. An existing file is never overwritten.
pub fn write_file(name: &str, snapshot: &Snapshot) -> Result<std::path::PathBuf, String> {
    let path = path_for(name)?;
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }
    std::fs::create_dir_all(snapshots_dir()).map_err(|e| e.to_string())?;
    crate::node::datadir::write_atomic(&path, snapshot.encode().as_bytes(), false)
        .map_err(|e| e.to_string())?;
    Ok(path)
}

/// Largest snapshot file that is read.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// Read and decode a snapshot file from the snapshot folder.
pub fn read_file(name: &str) -> Result<Snapshot, String> {
    let path = path_for(name)?;
    let size = std::fs::metadata(&path)
        .map_err(|e| format!("{}: {}", path.display(), e))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err("the snapshot file is too large".to_string());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {}", path.display(), e))?;
    Snapshot::decode(&text)
}

/// Replace the state database of `chain` with the snapshot and set its tip marker to the snapshot
/// height. The snapshot is verified first (header root, block header of the node's chain) and the
/// database root is checked again afterwards. The caller then replays the blocks above the
/// snapshot height with the normal start-up recovery, which checks every declared root again.
pub fn load_into(chain: &mut Blockchain, snapshot: &Snapshot) -> Result<(), String> {
    let network = crate::consensus::spec::current_network().name();
    snapshot.check_root()?;
    let block = chain
        .chain
        .get(snapshot.height as usize)
        .ok_or_else(|| {
            format!(
                "the node has no block {} (it has {}): fetch the blocks first",
                snapshot.height,
                chain.chain.len()
            )
        })?
        .clone();
    snapshot.check_against_block(&block, network)?;
    chain
        .state
        .import_all(&snapshot.accounts, &snapshot.pubkeys)?;
    let root = chain.state.state_root();
    if root != snapshot.state_root {
        return Err("internal error: the database root differs after the import".to_string());
    }
    chain.state.set_tip(&StateTip {
        height: snapshot.height,
        hash: snapshot.hash.clone(),
        state_root: snapshot.state_root.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(balance: u64, nonce: u64) -> Account {
        Account {
            nonce,
            balance,
            immature_rewards: BTreeMap::new(),
            code: Vec::new(),
            storage: BTreeMap::new(),
            auth_hash: Vec::new(),
        }
    }

    fn sample() -> Snapshot {
        let mut accounts = BTreeMap::new();
        accounts.insert("GENESIS".to_string(), account(1_000, 0));
        accounts.insert("xepc1qexample".to_string(), account(250, 3));
        let mut pubkeys = BTreeMap::new();
        pubkeys.insert("xepc1qexample".to_string(), vec![7u8; 32]);
        let state_root = crate::storage::state::root_of_entries(&accounts, &pubkeys);
        Snapshot {
            network: "main".to_string(),
            height: 60_000,
            hash: "ab".repeat(32),
            state_root,
            accounts,
            pubkeys,
        }
    }

    #[test]
    fn a_snapshot_survives_writing_and_reading() {
        let s = sample();
        let back = Snapshot::decode(&s.encode()).expect("decode");
        assert_eq!(back, s);
        assert!(back.check_root().is_ok());
    }

    #[test]
    fn the_file_is_deterministic() {
        assert_eq!(sample().encode(), sample().encode());
    }

    #[test]
    fn a_changed_balance_is_found_by_the_root() {
        let mut s = sample();
        if let Some(a) = s.accounts.get_mut("GENESIS") {
            a.balance += 1;
        }
        let text = s.encode();
        let back = Snapshot::decode(&text).expect("still a well-formed file");
        let err = back.check_root().expect_err("the root no longer matches");
        assert!(err.contains("state root mismatch"), "{}", err);
    }

    #[test]
    fn a_removed_account_is_found() {
        let s = sample();
        let text: String = s
            .encode()
            .lines()
            .filter(|l| !l.starts_with("A xepc1qexample"))
            .map(|l| format!("{}\n", l))
            .collect();
        let err = Snapshot::decode(&text).expect_err("count differs");
        assert!(err.contains("does not match the header"), "{}", err);
    }

    #[test]
    fn a_duplicate_or_stray_line_is_refused() {
        let text = sample().encode();
        let first_account = text
            .lines()
            .find(|l| l.starts_with("A "))
            .unwrap()
            .to_string();
        let doubled = format!("{}{}\n", text, first_account);
        assert!(Snapshot::decode(&doubled).is_err());
        let stray = format!("{}hello\n", text);
        assert!(Snapshot::decode(&stray).is_err());
        let unknown = format!("{}X a 00\n", text);
        assert!(Snapshot::decode(&unknown).is_err());
    }

    #[test]
    fn a_wrong_header_is_refused() {
        assert!(Snapshot::decode("").is_err());
        assert!(Snapshot::decode("XEPAY-SNAPSHOT 2\n").is_err());
        let text = sample().encode().replace("height=60000", "height=many");
        assert!(Snapshot::decode(&text).is_err());
    }

    #[test]
    fn an_account_in_a_non_canonical_form_is_refused() {
        let text = sample().encode();
        // a trailing zero byte after the RLP item
        let line = text
            .lines()
            .find(|l| l.starts_with("A GENESIS"))
            .unwrap()
            .to_string();
        let tampered = text.replace(&line, &format!("{}00", line));
        assert!(Snapshot::decode(&tampered).is_err());
    }

    #[test]
    fn only_a_plain_file_name_is_accepted() {
        assert!(path_for("backup-60000.snap").is_ok());
        for bad in ["", "../x", "a/b", "a\\b", ".hidden", "with space", "x\0y"] {
            assert!(path_for(bad).is_err(), "{:?}", bad);
        }
        assert!(path_for(&"a".repeat(129)).is_err());
    }

    #[test]
    fn the_block_header_must_match() {
        let s = sample();
        let mut block = Block::genesis_unchecked();
        block.index = s.height;
        block.hash = s.hash.clone();
        block.state_root = s.state_root.clone();
        // the check of the activation height depends on the network the test runs on; the
        // network name and the hash are checked first and must fail in every case below
        assert!(
            s.check_against_block(&block, "test").is_err(),
            "other network"
        );
        let mut other = block.clone();
        other.hash = "cd".repeat(32);
        assert!(
            s.check_against_block(&other, "main").is_err(),
            "other block"
        );
    }
}
