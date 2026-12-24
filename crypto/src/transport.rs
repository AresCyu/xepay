// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Encrypted record layer for the peer-to-peer transport.
//!
//! Building blocks (all standard, no new algorithm):
//!
//! * X25519 key agreement (RFC 7748), through `curve25519-dalek` (already used by `ed25519-dalek`),
//! * HKDF-SHA256 (RFC 5869) over a small HMAC-SHA256 (RFC 2104) written here on top of `sha2`,
//! * AES-256-GCM (`aes-gcm`, the cipher that already protects the wallet).
//!
//! After both sides have exchanged an ephemeral public key, `derive_keys` gives each direction its
//! own key, a confirmation value and a session id. `Transport` then turns a plain byte stream into
//! records:
//!
//! ```text
//!   record = length (u16, little endian, = size of the sealed part) || sealed part
//!   sealed part = AES-256-GCM(plaintext chunk of at most 16 KiB) || 16 byte tag
//!   nonce = 4 zero bytes || record counter (u64, little endian), one counter per direction
//!   associated data = the two length bytes
//! ```
//!
//! A record that is changed, repeated, dropped, reordered or cut to another length fails the tag
//! check. The first record in each direction carries the confirmation value, so a wrong key (or a
//! man in the middle that did not derive the same keys) is found at once.
//!
//! What this is NOT: it does not prove WHO the peer is. The keys are ephemeral and nobody signs
//! them, so it hides the traffic from a passive observer and detects tampering on the line, but an
//! active attacker who sits between two nodes from the first byte can still talk to both. Peers
//! stay identified only by what they prove in the protocol (see `docs/P2P_ENCRYPTION.md`).

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use curve25519_dalek::montgomery::MontgomeryPoint;
use rand::RngCore;
use sha2::{Digest, Sha256};

/// Largest plaintext chunk of one record.
pub const RECORD_MAX_PLAIN: usize = 16 * 1024;
/// Size of the AES-GCM tag.
pub const TAG_LEN: usize = 16;
/// Size of the length prefix of a record.
pub const LEN_PREFIX: usize = 2;
/// A direction is closed after this many records (the nonce counter must never repeat).
pub const MAX_RECORDS: u64 = 1 << 40;

const SALT: &[u8] = b"xepay-transport-v1";

// ---- HMAC-SHA256 and HKDF-SHA256 ----------------------------------------------------------

fn sha256(data: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(data);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// HMAC-SHA256 (RFC 2104).
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&sha256(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(BLOCK + data.len());
    inner.extend(block.iter().map(|b| b ^ 0x36));
    inner.extend_from_slice(data);
    let inner_hash = sha256(&inner);
    let mut outer = Vec::with_capacity(BLOCK + 32);
    outer.extend(block.iter().map(|b| b ^ 0x5c));
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

/// HKDF-SHA256 (RFC 5869): extract with `salt`, expand with `info` into `out`.
/// `out` may be at most 255 * 32 bytes.
pub fn hkdf_sha256(salt: &[u8], ikm: &[u8], info: &[u8], out: &mut [u8]) -> Result<(), String> {
    if out.len() > 255 * 32 {
        return Err("hkdf: output too long".to_string());
    }
    let prk = hmac_sha256(salt, ikm);
    let mut previous: Vec<u8> = Vec::new();
    let mut written = 0usize;
    let mut counter: u8 = 1;
    while written < out.len() {
        let mut data = Vec::with_capacity(previous.len() + info.len() + 1);
        data.extend_from_slice(&previous);
        data.extend_from_slice(info);
        data.push(counter);
        let block = hmac_sha256(&prk, &data);
        let take = (out.len() - written).min(32);
        out[written..written + take].copy_from_slice(&block[..take]);
        written += take;
        previous = block.to_vec();
        counter = counter.wrapping_add(1);
    }
    Ok(())
}

/// Compare two byte strings without stopping at the first difference.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// ---- X25519 -------------------------------------------------------------------------------

/// An ephemeral X25519 key pair. Use it for ONE connection.
pub struct EphemeralKey {
    secret: [u8; 32],
    pub public: [u8; 32],
}

impl EphemeralKey {
    pub fn generate() -> Result<EphemeralKey, String> {
        let mut secret = [0u8; 32];
        rand::rngs::OsRng
            .try_fill_bytes(&mut secret)
            .map_err(|e| format!("no random numbers available: {}", e))?;
        Ok(EphemeralKey::from_secret(secret))
    }

    pub fn from_secret(secret: [u8; 32]) -> EphemeralKey {
        let public = MontgomeryPoint::mul_base_clamped(secret).0;
        EphemeralKey { secret, public }
    }

    /// The shared secret with the public key of the peer. A result of all zeros (the peer sent a
    /// point of small order) is refused.
    pub fn shared_secret(&self, peer_public: &[u8; 32]) -> Result<[u8; 32], String> {
        let shared = MontgomeryPoint(*peer_public).mul_clamped(self.secret).0;
        if shared.iter().all(|b| *b == 0) {
            return Err("the peer public key is not acceptable".to_string());
        }
        Ok(shared)
    }
}

impl Drop for EphemeralKey {
    fn drop(&mut self) {
        // best effort: the secret does not stay in this struct after use
        for b in self.secret.iter_mut() {
            *b = 0;
        }
    }
}

// ---- key schedule -------------------------------------------------------------------------

/// What a connection needs after the key exchange.
#[derive(Clone)]
pub struct Keys {
    send_key: [u8; 32],
    recv_key: [u8; 32],
    confirm_send: [u8; 32],
    confirm_expect: [u8; 32],
    /// Both sides get the same value; show it to compare out of band if you wish.
    pub session_id: [u8; 32],
}

/// Derive the keys of a connection from the shared secret and the two public keys.
/// `initiator` is true for the side that started the exchange.
pub fn derive_keys(
    shared: &[u8; 32],
    initiator_public: &[u8; 32],
    responder_public: &[u8; 32],
    initiator: bool,
) -> Result<Keys, String> {
    let mut info = Vec::with_capacity(64);
    info.extend_from_slice(initiator_public);
    info.extend_from_slice(responder_public);
    let mut okm = [0u8; 160];
    hkdf_sha256(SALT, shared, &info, &mut okm)?;
    let part = |i: usize| -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(&okm[i * 32..(i + 1) * 32]);
        out
    };
    let (k_i2r, k_r2i, c_i2r, c_r2i, session_id) = (part(0), part(1), part(2), part(3), part(4));
    Ok(if initiator {
        Keys {
            send_key: k_i2r,
            recv_key: k_r2i,
            confirm_send: c_i2r,
            confirm_expect: c_r2i,
            session_id,
        }
    } else {
        Keys {
            send_key: k_r2i,
            recv_key: k_i2r,
            confirm_send: c_r2i,
            confirm_expect: c_i2r,
            session_id,
        }
    })
}

// ---- records ------------------------------------------------------------------------------

struct Direction {
    cipher: Aes256Gcm,
    counter: u64,
}

impl Direction {
    fn new(key: &[u8; 32]) -> Direction {
        Direction {
            cipher: Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key)),
            counter: 0,
        }
    }

    fn next_nonce(&mut self) -> Result<[u8; 12], String> {
        if self.counter >= MAX_RECORDS {
            return Err("too many records on this connection".to_string());
        }
        let mut nonce = [0u8; 12];
        nonce[4..].copy_from_slice(&self.counter.to_le_bytes());
        self.counter += 1;
        Ok(nonce)
    }
}

/// The encrypted stream of one connection (both directions).
pub struct Transport {
    send: Direction,
    recv: Direction,
    confirm_send: [u8; 32],
    confirm_expect: [u8; 32],
    confirm_sent: bool,
    confirm_received: bool,
    inbuf: Vec<u8>,
}

impl Transport {
    pub fn new(keys: &Keys) -> Transport {
        Transport {
            send: Direction::new(&keys.send_key),
            recv: Direction::new(&keys.recv_key),
            confirm_send: keys.confirm_send,
            confirm_expect: keys.confirm_expect,
            confirm_sent: false,
            confirm_received: false,
            inbuf: Vec::new(),
        }
    }

    fn seal_record(&mut self, chunk: &[u8]) -> Result<Vec<u8>, String> {
        if chunk.len() > RECORD_MAX_PLAIN {
            return Err("record too large".to_string());
        }
        let sealed_len = chunk.len() + TAG_LEN;
        let prefix = (sealed_len as u16).to_le_bytes();
        let nonce = self.send.next_nonce()?;
        let sealed = self
            .send
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: chunk,
                    aad: &prefix,
                },
            )
            .map_err(|_| "encryption failed".to_string())?;
        let mut out = Vec::with_capacity(LEN_PREFIX + sealed.len());
        out.extend_from_slice(&prefix);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// Turn plain bytes into records. The first call also puts the confirmation record in front
    /// (call it with an empty slice right after the key exchange to send the confirmation at once).
    pub fn encrypt(&mut self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        if !self.confirm_sent {
            let confirm = self.confirm_send;
            out.extend_from_slice(&self.seal_record(&confirm)?);
            self.confirm_sent = true;
        }
        for chunk in plain.chunks(RECORD_MAX_PLAIN) {
            out.extend_from_slice(&self.seal_record(chunk)?);
        }
        Ok(out)
    }

    /// Feed bytes that arrived from the network; returns the plain bytes of every record that is
    /// complete now. An error means the connection must be closed.
    pub fn decrypt(&mut self, raw: &[u8]) -> Result<Vec<u8>, String> {
        self.inbuf.extend_from_slice(raw);
        let mut plain = Vec::new();
        let mut offset = 0usize;
        loop {
            let rest = &self.inbuf[offset..];
            if rest.len() < LEN_PREFIX {
                break;
            }
            let sealed_len = u16::from_le_bytes([rest[0], rest[1]]) as usize;
            if !(TAG_LEN..=RECORD_MAX_PLAIN + TAG_LEN).contains(&sealed_len) {
                return Err("bad record length".to_string());
            }
            if rest.len() < LEN_PREFIX + sealed_len {
                break;
            }
            let prefix = [rest[0], rest[1]];
            let sealed = &rest[LEN_PREFIX..LEN_PREFIX + sealed_len];
            let nonce = self.recv.next_nonce()?;
            let opened = self
                .recv
                .cipher
                .decrypt(
                    Nonce::from_slice(&nonce),
                    Payload {
                        msg: sealed,
                        aad: &prefix,
                    },
                )
                .map_err(|_| "record failed authentication".to_string())?;
            offset += LEN_PREFIX + sealed_len;
            if !self.confirm_received {
                if !ct_eq(&opened, &self.confirm_expect) {
                    return Err("key confirmation failed".to_string());
                }
                self.confirm_received = true;
            } else {
                plain.extend_from_slice(&opened);
            }
        }
        self.inbuf.drain(..offset);
        Ok(plain)
    }

    /// True once the confirmation of the peer has been checked.
    pub fn is_confirmed(&self) -> bool {
        self.confirm_received
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(s: &str) -> Vec<u8> {
        hex::decode(s).expect("hex")
    }

    #[test]
    fn hmac_matches_rfc_4231_case_1() {
        let mac = hmac_sha256(&[0x0b; 20], b"Hi There");
        assert_eq!(
            hex::encode(mac),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn hmac_accepts_a_key_longer_than_the_block() {
        // RFC 4231 case 6: 131 bytes of 0xaa
        let mac = hmac_sha256(
            &[0xaa; 131],
            b"Test Using Larger Than Block-Size Key - Hash Key First",
        );
        assert_eq!(
            hex::encode(mac),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn hkdf_matches_rfc_5869_case_1() {
        let ikm = [0x0b; 22];
        let salt: Vec<u8> = (0u8..=0x0c).collect();
        let info: Vec<u8> = (0xf0u8..=0xf9).collect();
        let mut okm = [0u8; 42];
        hkdf_sha256(&salt, &ikm, &info, &mut okm).expect("hkdf");
        assert_eq!(
            hex::encode(okm),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
        );
    }

    #[test]
    fn hkdf_refuses_an_output_that_is_too_long() {
        let mut out = vec![0u8; 255 * 32 + 1];
        assert!(hkdf_sha256(b"s", b"k", b"i", &mut out).is_err());
    }

    #[test]
    fn x25519_matches_rfc_7748_section_6_1() {
        let alice = EphemeralKey::from_secret(
            h("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
                .try_into()
                .expect("32 bytes"),
        );
        let bob = EphemeralKey::from_secret(
            h("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")
                .try_into()
                .expect("32 bytes"),
        );
        assert_eq!(
            hex::encode(alice.public),
            "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"
        );
        assert_eq!(
            hex::encode(bob.public),
            "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f"
        );
        let expected = "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742";
        assert_eq!(
            hex::encode(alice.shared_secret(&bob.public).expect("ok")),
            expected
        );
        assert_eq!(
            hex::encode(bob.shared_secret(&alice.public).expect("ok")),
            expected
        );
    }

    #[test]
    fn a_point_of_small_order_is_refused() {
        let key = EphemeralKey::generate().expect("key");
        assert!(key.shared_secret(&[0u8; 32]).is_err());
    }

    fn pair() -> (Transport, Transport) {
        let a = EphemeralKey::generate().expect("key");
        let b = EphemeralKey::generate().expect("key");
        let shared_a = a.shared_secret(&b.public).expect("secret");
        let shared_b = b.shared_secret(&a.public).expect("secret");
        let ka = derive_keys(&shared_a, &a.public, &b.public, true).expect("keys");
        let kb = derive_keys(&shared_b, &a.public, &b.public, false).expect("keys");
        assert_eq!(ka.session_id, kb.session_id);
        (Transport::new(&ka), Transport::new(&kb))
    }

    #[test]
    fn both_sides_read_what_the_other_wrote() {
        let (mut a, mut b) = pair();
        let first = a.encrypt(b"hello").expect("encrypt");
        assert_eq!(b.decrypt(&first).expect("decrypt"), b"hello");
        let reply = b.encrypt(b"world").expect("encrypt");
        assert_eq!(a.decrypt(&reply).expect("decrypt"), b"world");
        assert!(a.is_confirmed() && b.is_confirmed());
    }

    #[test]
    fn the_confirmation_can_be_sent_alone() {
        let (mut a, mut b) = pair();
        let confirm = a.encrypt(&[]).expect("confirm record");
        assert_eq!(b.decrypt(&confirm).expect("ok"), Vec::<u8>::new());
        assert!(b.is_confirmed());
        // later data follows without a second confirmation
        let data = a.encrypt(b"x").expect("data");
        assert_eq!(b.decrypt(&data).expect("ok"), b"x");
    }

    #[test]
    fn data_larger_than_a_record_is_split_and_joined() {
        let (mut a, mut b) = pair();
        let data: Vec<u8> = (0..(RECORD_MAX_PLAIN * 3 + 123))
            .map(|i| (i % 251) as u8)
            .collect();
        let wire = a.encrypt(&data).expect("encrypt");
        assert_eq!(b.decrypt(&wire).expect("decrypt"), data);
    }

    #[test]
    fn bytes_may_arrive_one_at_a_time() {
        let (mut a, mut b) = pair();
        let wire = a.encrypt(b"drip by drip").expect("encrypt");
        let mut plain = Vec::new();
        for byte in &wire {
            plain.extend(b.decrypt(&[*byte]).expect("decrypt"));
        }
        assert_eq!(plain, b"drip by drip");
    }

    #[test]
    fn a_changed_byte_closes_the_connection() {
        let (mut a, mut b) = pair();
        let mut wire = a.encrypt(b"important").expect("encrypt");
        let last = wire.len() - 1;
        wire[last] ^= 1;
        assert!(b.decrypt(&wire).is_err());
    }

    #[test]
    fn a_reordered_record_is_refused() {
        let (mut a, mut b) = pair();
        let confirm = a.encrypt(&[]).expect("confirm");
        b.decrypt(&confirm).expect("ok");
        let _first = a.encrypt(b"one").expect("first");
        let second = a.encrypt(b"two").expect("second");
        // the second record arrives before the first one
        assert!(b.decrypt(&second).is_err());
    }

    #[test]
    fn a_repeated_record_is_refused() {
        let (mut a, mut b) = pair();
        let confirm = a.encrypt(&[]).expect("confirm");
        b.decrypt(&confirm).expect("ok");
        let record = a.encrypt(b"one").expect("record");
        b.decrypt(&record).expect("first time");
        assert!(b.decrypt(&record).is_err(), "the same record again");
    }

    #[test]
    fn a_wrong_key_fails_the_confirmation() {
        let (mut a, _b) = pair();
        let (_c, mut d) = pair();
        let wire = a.encrypt(b"x").expect("encrypt");
        assert!(d.decrypt(&wire).is_err());
    }

    #[test]
    fn a_bad_length_is_refused_before_it_is_buffered() {
        let (_a, mut b) = pair();
        // 0xffff is larger than a record can be
        assert!(b.decrypt(&[0xff, 0xff]).is_err());
        let (_a, mut b) = pair();
        // smaller than a tag
        assert!(b.decrypt(&[0x05, 0x00]).is_err());
    }

    #[test]
    fn the_record_size_limit_is_enforced_when_sealing() {
        let (mut a, _b) = pair();
        assert!(a.seal_record(&vec![0u8; RECORD_MAX_PLAIN + 1]).is_err());
    }

    #[test]
    fn the_two_directions_use_different_keys() {
        let (mut a, mut b) = pair();
        let from_a = a.encrypt(b"same").expect("encrypt");
        let from_b = b.encrypt(b"same").expect("encrypt");
        assert_ne!(from_a, from_b);
        // a record meant for b cannot be played back to a
        assert!(a.decrypt(&from_a).is_err());
    }
}
