// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The addresses of a wallet: creating a new key, looking one up.

use super::{Wallet, WalletEntry};
use crate::ed25519::address;
use crate::ed25519::keypair::KeyPair;
use crate::utils::now_millis;

impl Wallet {
    /// Create a new key and address and add them to the wallet. An error
    /// (the operating system could not supply random bytes) is returned, never
    /// raised as a panic: this runs inside an RPC call, and a panic there stops
    /// the node.
    pub fn try_add_new_address(&mut self, label: String) -> Result<String, String> {
        let kp = KeyPair::generate()?;
        let addr = address::address_from_public_key(&kp.public_key)?;

        let entry = WalletEntry {
            address: addr.clone(),
            public_key: kp.public_key_hex(),
            secret: kp.secret_key_hex(),
            label,
            created_at: now_millis(),
            encryption_nonce: String::new(),
        };
        self.entries.push(entry);
        Ok(addr)
    }

    /// Same as `try_add_new_address` for tests and tools that cannot continue
    /// without a key anyway. The node itself must use `try_add_new_address`.
    pub fn add_new_address(&mut self, label: String) -> String {
        self.try_add_new_address(label)
            .expect("key generation failed")
    }

    pub fn get_entry(&self, address: &str) -> Option<&WalletEntry> {
        self.entries.iter().find(|e| e.address == address)
    }

    pub fn get_entry_mut(&mut self, address: &str) -> Option<&mut WalletEntry> {
        self.entries.iter_mut().find(|e| e.address == address)
    }

    pub fn default_address(&self) -> Option<&WalletEntry> {
        self.entries.first()
    }
}
