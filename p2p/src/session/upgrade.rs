// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Upgrade of a plain peer connection to the encrypted transport.
//!
//! The connection starts exactly as before: `version` and `verack` in plain text. A node that can
//! encrypt announces it with the service bit `NODE_ENCRYPTED` in its `version` message. A node
//! that dialed (the INITIATOR) and sees that bit in the answer upgrades the connection in band:
//!
//! ```text
//!   initiator                                responder
//!   encinit(pub_i)           ------------>
//!                            <------------   encack(pub_r)   everything after this is encrypted
//!   encgo                    ------------>                    everything after this is encrypted
//! ```
//!
//! Each direction switches at its own marker message, so there is no byte whose state is unclear:
//! the responder sends encrypted data right after `encack`, the initiator right after `encgo`.
//! Anything before the marker is plain. The keys come from an X25519 exchange (see
//! `xepay_crypto::transport`). A peer that does not know these commands never receives them,
//! because the initiator sends `encinit` only to a peer that announced the bit. The result is the
//! same stream of ordinary protocol messages as before, only wrapped in encrypted records.
//!
//! This hides the traffic from observers and detects changes on the line. It does not prove who
//! the peer is (`docs/P2P_ENCRYPTION.md`).
//!
//! Switch it off with the environment variable `XEPAY_V2TRANSPORT=off`: the node then does not set
//! the bit, does not start an upgrade and ignores `encinit`.

use xepay_crypto::transport::{derive_keys, EphemeralKey, Transport};

pub const ENC_INIT: &str = "encinit";
pub const ENC_ACK: &str = "encack";
pub const ENC_GO: &str = "encgo";

/// Service bit in the `version` message: "I can upgrade to the encrypted transport".
pub const NODE_ENCRYPTED: u64 = 1 << 1;

/// Is the encrypted transport switched on in this node? (default: yes)
pub fn enabled() -> bool {
    match std::env::var("XEPAY_V2TRANSPORT") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        ),
        Err(_) => true,
    }
}

/// The service bits this node announces.
pub fn local_services() -> u64 {
    if enabled() {
        NODE_ENCRYPTED
    } else {
        0
    }
}

/// True for the three commands of the upgrade.
pub fn is_upgrade_command(cmd: &str) -> bool {
    cmd == ENC_INIT || cmd == ENC_ACK || cmd == ENC_GO
}

fn public_key(payload: &[u8]) -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    if payload.len() != key.len() {
        return Err("a public key must be 32 bytes".to_string());
    }
    key.copy_from_slice(payload);
    Ok(key)
}

/// The encryption state of one connection.
pub struct EncState {
    initiator: bool,
    /// The peer announced `NODE_ENCRYPTED`.
    pub peer_supports: bool,
    started: bool,
    pending_key: Option<EphemeralKey>,
    transport: Option<Transport>,
    send_encrypted: bool,
    recv_encrypted: bool,
    awaiting_go: bool,
}

impl EncState {
    /// `initiator` is true for a connection that this node opened.
    pub fn new(initiator: bool) -> EncState {
        EncState {
            initiator,
            peer_supports: false,
            started: false,
            pending_key: None,
            transport: None,
            send_encrypted: false,
            recv_encrypted: false,
            awaiting_go: false,
        }
    }

    /// Should this node send `encinit` now?
    pub fn should_start(&self) -> bool {
        enabled() && self.initiator && self.peer_supports && !self.started
    }

    /// Initiator: make a key and return the payload of `encinit`.
    pub fn start(&mut self) -> Result<[u8; 32], String> {
        if !self.should_start() {
            return Err("the upgrade cannot start now".to_string());
        }
        let key = EphemeralKey::generate()?;
        let public = key.public;
        self.pending_key = Some(key);
        self.started = true;
        Ok(public)
    }

    /// Responder: handle `encinit`; returns the payload of `encack`.
    pub fn on_encinit(&mut self, payload: &[u8]) -> Result<[u8; 32], String> {
        if self.initiator {
            return Err("encinit received on a connection that we opened".to_string());
        }
        if !enabled() {
            return Err("the encrypted transport is switched off".to_string());
        }
        if self.started {
            return Err("encinit received twice".to_string());
        }
        let peer = public_key(payload)?;
        let key = EphemeralKey::generate()?;
        let shared = key.shared_secret(&peer)?;
        let keys = derive_keys(&shared, &peer, &key.public, false)?;
        self.transport = Some(Transport::new(&keys));
        self.started = true;
        self.awaiting_go = true;
        Ok(key.public)
    }

    /// Initiator: handle `encack`.
    pub fn on_encack(&mut self, payload: &[u8]) -> Result<(), String> {
        let key = match (self.initiator, self.pending_key.take()) {
            (true, Some(k)) => k,
            _ => return Err("unexpected encack".to_string()),
        };
        let peer = public_key(payload)?;
        let shared = key.shared_secret(&peer)?;
        let keys = derive_keys(&shared, &key.public, &peer, true)?;
        self.transport = Some(Transport::new(&keys));
        Ok(())
    }

    /// Responder: is `encgo` expected now?
    pub fn expect_go(&self) -> Result<(), String> {
        if self.awaiting_go {
            Ok(())
        } else {
            Err("unexpected encgo".to_string())
        }
    }

    /// From now on our outgoing bytes are encrypted.
    pub fn begin_send(&mut self) -> Result<(), String> {
        if self.transport.is_none() {
            return Err("no keys yet".to_string());
        }
        self.send_encrypted = true;
        Ok(())
    }

    /// From now on incoming bytes are encrypted. `rest` are the bytes that were already received
    /// after the marker; the plain bytes of every complete record in them are returned.
    pub fn begin_recv(&mut self, rest: &[u8]) -> Result<Vec<u8>, String> {
        let transport = self
            .transport
            .as_mut()
            .ok_or_else(|| "no keys yet".to_string())?;
        self.recv_encrypted = true;
        self.awaiting_go = false;
        transport.decrypt(rest)
    }

    pub fn recv_encrypted(&self) -> bool {
        self.recv_encrypted
    }

    pub fn is_active(&self) -> bool {
        self.send_encrypted && self.recv_encrypted
    }

    /// Plain bytes in, wire bytes out. Before the switch the bytes are returned unchanged. The
    /// first encrypted call also emits the confirmation record (call it with `&[]` right after
    /// `begin_send` to send the confirmation at once).
    pub fn encrypt_outgoing(&mut self, plain: &[u8]) -> Result<Vec<u8>, String> {
        if !self.send_encrypted {
            return Ok(plain.to_vec());
        }
        match self.transport.as_mut() {
            Some(t) => t.encrypt(plain),
            None => Err("no keys".to_string()),
        }
    }

    /// Wire bytes in, plain bytes out (only used once `recv_encrypted()`).
    pub fn decrypt_incoming(&mut self, raw: &[u8]) -> Result<Vec<u8>, String> {
        match self.transport.as_mut() {
            Some(t) if self.recv_encrypted => t.decrypt(raw),
            _ => Ok(raw.to_vec()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run the whole exchange between an initiator and a responder, like the node does.
    fn upgraded_pair() -> (EncState, EncState) {
        let mut i = EncState::new(true);
        let mut r = EncState::new(false);
        i.peer_supports = true;
        let init = i.start().expect("encinit payload");
        let ack = r.on_encinit(&init).expect("encack payload");
        // responder: encack goes out plain, then it switches to encrypted sending
        r.begin_send().expect("responder send");
        i.on_encack(&ack).expect("initiator keys");
        // initiator: encgo goes out plain, then it switches to encrypted sending
        i.begin_send().expect("initiator send");
        // each side sends its confirmation record
        let confirm_r = r.encrypt_outgoing(&[]).expect("confirm");
        let confirm_i = i.encrypt_outgoing(&[]).expect("confirm");
        // initiator reads what the responder sent after encack, responder what came after encgo
        assert!(i.begin_recv(&confirm_r).expect("confirm ok").is_empty());
        r.expect_go().expect("encgo expected");
        assert!(r.begin_recv(&confirm_i).expect("confirm ok").is_empty());
        (i, r)
    }

    #[test]
    fn the_exchange_ends_in_an_encrypted_connection() {
        let (mut i, mut r) = upgraded_pair();
        assert!(i.is_active() && r.is_active());
        let wire = i.encrypt_outgoing(b"ping").expect("encrypt");
        assert_ne!(wire, b"ping");
        assert_eq!(r.decrypt_incoming(&wire).expect("decrypt"), b"ping");
        let back = r.encrypt_outgoing(b"pong").expect("encrypt");
        assert_eq!(i.decrypt_incoming(&back).expect("decrypt"), b"pong");
    }

    #[test]
    fn before_the_switch_bytes_pass_unchanged() {
        let mut s = EncState::new(true);
        assert_eq!(s.encrypt_outgoing(b"plain").expect("plain"), b"plain");
        assert_eq!(s.decrypt_incoming(b"plain").expect("plain"), b"plain");
        assert!(!s.is_active());
    }

    #[test]
    fn data_that_follows_the_marker_in_the_same_read_is_decrypted() {
        let mut i = EncState::new(true);
        let mut r = EncState::new(false);
        i.peer_supports = true;
        let init = i.start().expect("start");
        let ack = r.on_encinit(&init).expect("ack");
        r.begin_send().expect("send");
        // the responder writes the confirmation and one more message right behind encack
        let mut behind = r.encrypt_outgoing(&[]).expect("confirm");
        behind.extend(r.encrypt_outgoing(b"hello after encack").expect("data"));
        i.on_encack(&ack).expect("keys");
        let plain = i.begin_recv(&behind).expect("decrypt the rest");
        assert_eq!(plain, b"hello after encack");
    }

    #[test]
    fn only_the_initiator_starts_and_only_with_a_peer_that_announced_the_bit() {
        let mut i = EncState::new(true);
        assert!(!i.should_start(), "the peer did not announce the bit");
        assert!(i.start().is_err());
        i.peer_supports = true;
        assert!(i.should_start());
        let mut r = EncState::new(false);
        r.peer_supports = true;
        assert!(!r.should_start(), "the responder never starts");
    }

    #[test]
    fn a_second_start_is_refused() {
        let mut i = EncState::new(true);
        i.peer_supports = true;
        i.start().expect("first");
        assert!(!i.should_start());
        assert!(i.start().is_err());
    }

    #[test]
    fn unexpected_messages_are_refused() {
        let mut r = EncState::new(false);
        assert!(r.on_encack(&[0u8; 32]).is_err(), "encack on a responder");
        assert!(r.expect_go().is_err(), "encgo before encinit");
        assert!(r.on_encinit(&[0u8; 31]).is_err(), "wrong length");
        assert!(r.on_encinit(&[0u8; 32]).is_err(), "a point of small order");
        let mut i = EncState::new(true);
        assert!(i.on_encinit(&[1u8; 32]).is_err(), "encinit on an initiator");
        assert!(i.on_encack(&[1u8; 32]).is_err(), "encack without encinit");
    }

    #[test]
    fn encinit_twice_is_refused() {
        let mut i = EncState::new(true);
        i.peer_supports = true;
        let init = i.start().expect("start");
        let mut r = EncState::new(false);
        r.on_encinit(&init).expect("first");
        assert!(r.on_encinit(&init).is_err());
    }

    #[test]
    fn a_man_in_the_middle_with_other_keys_fails_the_confirmation() {
        let mut i = EncState::new(true);
        i.peer_supports = true;
        let init = i.start().expect("start");
        // two different responders: the first answers, the second one's confirmation is used
        let mut r1 = EncState::new(false);
        let ack1 = r1.on_encinit(&init).expect("ack");
        let mut r2 = EncState::new(false);
        r2.on_encinit(&init).expect("ack");
        r2.begin_send().expect("send");
        i.on_encack(&ack1).expect("keys");
        let from_r2 = r2.encrypt_outgoing(&[]).expect("confirm of the other key");
        assert!(i.begin_recv(&from_r2).is_err());
    }

    #[test]
    fn the_bit_and_the_switch() {
        assert_eq!(NODE_ENCRYPTED, 2);
        assert!(
            is_upgrade_command("encinit")
                && is_upgrade_command("encack")
                && is_upgrade_command("encgo")
        );
        assert!(!is_upgrade_command("version"));
    }
}
