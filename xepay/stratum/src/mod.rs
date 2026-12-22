// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Stratum: a mining server and a mining client for XEPAY CHAIN (`docs/STRATUM.md`).
//!
//! The server (`server.rs`) sits between miners and a node. It asks the node for block templates
//! (`source.rs`), hands the work to many miners over a line-based JSON protocol (`protocol.rs`),
//! checks their shares (`job.rs`, `vardiff.rs`) and submits a winning block to the node. The client
//! (`client.rs`) is the matching CPU miner. Nothing here is part of consensus: a block found
//! through Stratum is validated by the node like any other block, and a bug in this folder can at
//! worst waste hash power.

pub mod client;
pub mod job;
pub mod lines;
pub mod protocol;
pub mod server;
pub mod source;
pub mod target;
pub mod vardiff;
