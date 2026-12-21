// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! One peer connection: the handshake, the peer state, the peer manager, the ban manager and the upgrade to the encrypted transport.

pub mod banman;
pub mod handshake;
pub mod peer;
pub mod peer_manager;
pub mod peer_score;
pub mod upgrade;
