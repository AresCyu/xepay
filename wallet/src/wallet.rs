// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Wallet management for XEPAY.
//!
//! - `wallet.rs`  (this file) the `Wallet` type
//! - `entry.rs`   one key of the wallet (`WalletEntry`)
//! - `accounts.rs` creating and finding addresses
//! - `file.rs`    reading and writing `wallet.dat`
//! - `encrypt.rs` encrypting and decrypting the keys
//!
//! The paths `xepay::wallet::Wallet` and `xepay::wallet::WalletEntry` are the
//! same as before the file was split.

use serde::{Deserialize, Serialize};

use crate::utils::now_millis;

#[path = "accounts.rs"]
mod accounts;
#[path = "encrypt.rs"]
mod encrypt;
#[path = "entry.rs"]
mod entry;
#[path = "file.rs"]
mod file;

pub use entry::WalletEntry;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Wallet {
    pub entries: Vec<WalletEntry>,
    pub created_at: u128,
    pub encrypted: bool,
    pub salt: String,
    pub nonce: String,
    /// The passphrase, kept in memory only. It is NEVER written to wallet.dat
    /// (`skip`): an older version serialized it, which stored the passphrase in
    /// plaintext next to the ciphertext.
    #[serde(skip)]
    pub cached_password: Option<String>,
}

impl Wallet {
    pub fn new() -> Self {
        Wallet {
            entries: Vec::new(),
            created_at: now_millis(),
            encrypted: false,
            salt: String::new(),
            nonce: String::new(),
            cached_password: None,
        }
    }
}

impl Default for Wallet {
    fn default() -> Self {
        Self::new()
    }
}
