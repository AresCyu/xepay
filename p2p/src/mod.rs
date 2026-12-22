// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Peer-to-peer networking for XEPAY.
//!
//! The networking layer uses raw TCP with length-prefixed framing,
//! Version/Verack handshaking, headers-first synchronization, and
//! Inv/GetData relay. It does not depend on libp2p.
//!
//! Anti-eclipse mechanisms follow established designs:
//! - Anchors (`anchors.rs`): up to two block-relay-only connections are
//!   persisted across restarts to resist eclipse attacks.
//! - Ban manager (`banman.rs`): persistent manual bans and ephemeral
//!   discouragement of misbehaving peers.

pub mod discovery;
pub mod network;
pub mod relay;
pub mod session;
pub mod wire;

// The module paths that existed before the files were sorted into folders.
pub use discovery::{addnode, addr_book, anchors, dns_seed, natpmp, peers};
pub use relay::{admission, header_tree, inv, sync};
pub use session::{banman, handshake, peer, peer_manager, peer_score, upgrade};
pub use wire::{framing, message};

pub use message::{Message, NetAddr, VersionMessage, PROTOCOL_VERSION, USER_AGENT};
pub use network::{Network, NetworkConfig};
pub use peer::{Peer, PeerState};
pub use peer_manager::{PeerEvent, PeerManager};
pub use peers::DEFAULT_LISTEN_ADDR;
pub use sync::SyncState;

pub const TOPIC_BLOCKS: &str = "xepay/blocks";
pub const TOPIC_TX: &str = "xepay/transactions";
pub const PROTOCOL_VERSION_STR: &str = "/xepay/1.0.0";
pub const SYNC_PROTOCOL: &str = "/xepay/sync/1.0.0";
