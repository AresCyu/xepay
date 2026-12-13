# Design: encrypted P2P transport and NAT traversal

Status: **design only, not implemented.** Nothing in this file is in the code. It is written so
that the work can be reviewed before any line of it is written.

## Why it was not written together with the rest

* The node has no X25519, ChaCha20-Poly1305 or HKDF code, and `Cargo.toml` has no crate for them
  (`ed25519-dalek` brings `curve25519-dalek` only as a dependency of its own, and it is not part of
  the public API we use). A transport cipher must come from a reviewed crate. Writing one by hand is
  a security risk, and `AGENTS.md` asks for a decision before a crate is added.
* A handshake is protocol code: a mistake is a vulnerability, not a failing test. It needs a review
  and a test run on real sockets, which cannot be done from a static edit.
* Nothing here touches consensus. Blocks, transactions and the rule schedule stay as they are.

## What other node software does

Some clients use an ECIES handshake and then an AES-CTR stream with a MAC (RLPx). Others use the
BIP 324 "v2 transport": an ElligatorSwift key exchange, then ChaCha20-Poly1305 packets. Both hide
the traffic from passive observers and make it harder to tamper with a connection. Neither adds
trust in the peer: the peer is still identified only by what it proves in the protocol.

## Proposal (modelled on BIP 324)

1. **Negotiation.** A node that supports the new transport starts the connection with 64 bytes that
   do not look like a v1 message header (a public key). A v1 node answers with its normal `version`
   message, and the connection falls back to v1. No flag day, no peer is cut off.
2. **Key exchange.** X25519 (a new crate: `x25519-dalek`), a fresh key pair per connection.
3. **Key derivation.** HKDF-SHA256 (`hkdf`) over the shared secret and both public keys, with
   separate keys for each direction and a session id that both sides can compare out of band.
4. **Packets.** Each message is length-prefixed and sealed with ChaCha20-Poly1305
   (`chacha20poly1305`), with a counter nonce and re-keying after a fixed number of packets. The
   existing framing limits (`MAX_PAYLOAD_LEN`, per-message size rules in `p2p/wire/`) apply to the
   decrypted payload, before it is parsed.
5. **Policy.** `-v2transport=auto|on|off`. `auto` (default) tries v2 for outbound connections and
   accepts both on inbound. The ban and misbehavior logic is unchanged.

Files: `p2p/wire/cipher.rs` (packet encryption), `p2p/session/handshake_v2.rs`, a change to the
connection setup in `p2p/network.rs`. Tests: known-answer vectors (RFC 7539 / RFC 5869), a
fuzz target for the packet decoder, a test that a v1 peer still connects, a test that a flipped
bit closes the connection.

## NAT traversal

* **External address.** Use the `addr_recv` that peers send in their `version` message: when
  several peers agree on the address they see, remember it and announce it.
* **Port mapping.** Opt-in `-upnp` / `-natpmp`: ask the router to forward the P2P port, renew the
  lease, remove it on shutdown. Needs a crate (`igd-next` for UPnP) or a small NAT-PMP client.
  Default off, because a router that opens ports without the owner knowing is a policy decision.

## What is needed from the maintainer

1. A decision to add `x25519-dalek`, `hkdf` and `chacha20poly1305` (and `igd-next` for UPnP).
2. Permission for a protocol change (a new negotiation byte pattern). It is not a consensus change.
3. A review of the handshake by someone other than the author before it is enabled by default.
