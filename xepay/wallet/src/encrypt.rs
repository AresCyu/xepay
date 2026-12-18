// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Encrypting and decrypting the keys of a wallet (AES-256-GCM, PBKDF2 key).

use super::{Wallet, WalletEntry};
use xepay_crypto::encryption;

impl Wallet {
    /// Produce a copy of the wallet whose entries are encrypted with the
    /// given password. If the wallet is already encrypted, the existing
    /// salt and nonce are reused so that re-saving does not change the
    /// on-disk representation of an unchanged wallet.
    pub(super) fn to_encrypted(&self, password: &str) -> Result<Wallet, String> {
        if self.encrypted {
            return Ok(self.clone());
        }

        let salt = if self.salt.is_empty() {
            crate::utils::random_hex(16)
        } else {
            self.salt.clone()
        };
        let nonce = if self.nonce.is_empty() {
            crate::utils::random_hex(12)
        } else {
            self.nonce.clone()
        };

        let key = encryption::try_derive_key(password, &salt)?;

        let mut encrypted_entries = Vec::new();
        for entry in &self.entries {
            // SECURITY FIX: AES-GCM must NEVER see the same (key, nonce) pair twice.
            // Every entry, on every save, gets its own fresh random 96-bit nonce
            // (it is stored with the entry and read back by `decrypt`).
            let entry_nonce = crate::utils::random_hex(12);
            let entry_nonce_bytes = hex::decode(&entry_nonce).map_err(|e| e.to_string())?;
            let plaintext = serde_json::to_string(entry).map_err(|e| e.to_string())?;
            let ciphertext = encryption::aes_encrypt(&key, &entry_nonce_bytes, &plaintext)?;
            let enc_entry = WalletEntry {
                address: entry.address.clone(),
                public_key: entry.public_key.clone(),
                secret: ciphertext,
                label: entry.label.clone(),
                created_at: entry.created_at,
                encryption_nonce: entry_nonce,
            };
            encrypted_entries.push(enc_entry);
        }

        Ok(Wallet {
            entries: encrypted_entries,
            created_at: self.created_at,
            encrypted: true,
            salt,
            nonce,
            cached_password: Some(password.to_string()),
        })
    }

    pub fn encrypt(&mut self, password: &str) -> Result<(), String> {
        if self.encrypted {
            return Err("wallet is already encrypted".into());
        }

        let salt = crate::utils::random_hex(16);
        let key = encryption::try_derive_key(password, &salt)?;
        let nonce = crate::utils::random_hex(12);

        let mut encrypted_entries = Vec::new();
        for entry in &self.entries {
            // SECURITY FIX: AES-GCM must NEVER see the same (key, nonce) pair twice.
            // Every entry, on every save, gets its own fresh random 96-bit nonce
            // (it is stored with the entry and read back by `decrypt`).
            let entry_nonce = crate::utils::random_hex(12);
            let entry_nonce_bytes = hex::decode(&entry_nonce).map_err(|e| e.to_string())?;
            let plaintext = serde_json::to_string(entry).map_err(|e| e.to_string())?;
            let ciphertext = encryption::aes_encrypt(&key, &entry_nonce_bytes, &plaintext)?;
            let enc_entry = WalletEntry {
                address: entry.address.clone(),
                public_key: entry.public_key.clone(),
                secret: ciphertext,
                label: entry.label.clone(),
                created_at: entry.created_at,
                encryption_nonce: entry_nonce,
            };
            encrypted_entries.push(enc_entry);
        }

        self.entries = encrypted_entries;
        self.encrypted = true;
        self.salt = salt;
        self.nonce = nonce;
        self.cached_password = Some(password.to_string());

        Ok(())
    }

    pub fn decrypt(&self, password: &str) -> Result<Wallet, String> {
        if !self.encrypted {
            return Ok(self.clone());
        }

        let key = encryption::try_derive_key(password, &self.salt)?;

        let mut decrypted_entries = Vec::new();
        for entry in &self.entries {
            let nonce_bytes = hex::decode(&entry.encryption_nonce).map_err(|e| e.to_string())?;
            let plaintext = encryption::aes_decrypt(&key, &nonce_bytes, &entry.secret)?;
            let dec_entry: WalletEntry =
                serde_json::from_str(&plaintext).map_err(|e| e.to_string())?;
            decrypted_entries.push(dec_entry);
        }

        let w = Wallet {
            entries: decrypted_entries,
            created_at: self.created_at,
            encrypted: false,
            salt: self.salt.clone(),
            nonce: self.nonce.clone(),
            cached_password: Some(password.to_string()),
        };
        Ok(w)
    }
}
