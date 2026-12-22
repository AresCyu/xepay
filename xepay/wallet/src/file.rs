// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Reading and writing `wallet.dat`.

use std::path::Path;

use super::Wallet;
use crate::datadir;

impl Wallet {
    pub fn load_default() -> Result<Self, String> {
        let path = datadir::wallet_path();
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self, String> {
        let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let wallet: Wallet = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        // Warn once per process, not on every RPC call that reloads the wallet.
        static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let legacy = wallet.legacy_entry_count();
        if legacy > 0 && !WARNED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            eprintln!(
                "[wallet] WARNING: {} wallet entr(y/ies) do not hold a 32 byte Ed25519 public key.",
                legacy
            );
            eprintln!("[wallet] They cannot sign transactions. Keep a backup of this file and create new addresses.");
        }
        Ok(wallet)
    }

    /// Number of entries whose public key is not a 32 byte Ed25519 key (64 hex
    /// characters). Such entries are not usable.
    pub fn legacy_entry_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| !e.public_key.is_empty() && e.public_key.len() != 64)
            .count()
    }

    pub fn save_default(&self) -> Result<(), String> {
        let path = datadir::wallet_path();
        self.save_to(&path)
    }

    /// Persist the wallet to disk.
    ///
    /// The wallet is always written in encrypted form when a password is
    /// available, either because the wallet is already encrypted or
    /// because the caller decrypted it and kept the password in
    /// `cached_password`. Writing the decrypted form back to disk would
    /// leak every private key in plaintext, which is exactly the bug this
    /// function used to have. A wallet that was never encrypted and has
    /// no cached password is written as-is so that the normal
    /// unencrypted development workflow keeps working.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let data = if self.encrypted {
            // Already encrypted: write it as it is. The passphrase is not a part of
            // the file (`cached_password` is skipped by serde).
            serde_json::to_string_pretty(self)
        } else if let Some(password) = &self.cached_password {
            let encrypted = self.to_encrypted(password)?;
            serde_json::to_string_pretty(&encrypted)
        } else {
            serde_json::to_string_pretty(self)
        }
        .map_err(|e| e.to_string())?;
        // Atomic + owner-only (0600): a crash while saving must never
        // truncate wallet.dat, and other local users must not read it.
        datadir::write_atomic(path, data.as_bytes(), true).map_err(|e| e.to_string())
    }
}
