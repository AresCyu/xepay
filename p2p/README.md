# `p2p/`

Peer-to-peer networking: wire format, handshake and sessions, peer discovery, header-first synchronization.

`network.rs` is the main loop. The subfolders: `wire/` (bytes on the wire), `session/` (one peer connection, bans), `discovery/` (finding peers), `relay/` (headers, inventory, synchronization).

Everything that arrives from a peer is untrusted: no `unwrap`/`expect` on network data (`AGENTS.md`). Fuzz targets: `fuzz/`.

## Files

| File | What it holds |
|---|---|
| `mod.rs` | Peer-to-peer networking for XEPAY. |
| `network.rs` | Main network loop for the XEPAY peer-to-peer layer. |
| `discovery/addnode.rs` | The list of manually added nodes (`addnode`). |
| `discovery/addr_book.rs` | Address book for the XEPAY peer-to-peer network. |
| `discovery/anchors.rs` | Anchor connections for eclipse attack resistance. |
| `discovery/dns_seed.rs` | DNS seed resolution for peer discovery. |
| `discovery/mod.rs` | Finding peers |
| `discovery/natpmp.rs` | NAT-PMP (RFC 6886): ask the home router to forward the P2P port. |
| `discovery/peers.rs` | Peer bootstrap parameters for XEPAY. |
| `relay/admission.rs` | What a block must show before it is kept while it waits (orphan, ahead of the clock, side branch), and the byte budgets of those pools (`docs/P2P_NETWORK.md`, "Waiting pools"). |
| `relay/header_tree.rs` | Validated headers kept as a TREE, not as one flat list. |
| `relay/inv.rs` | Inventory management for the XEPAY peer-to-peer network. |
| `relay/mod.rs` | Keeping the chain in step with the peers |
| `relay/sync.rs` | Chain synchronization logic for the XEPAY peer-to-peer network. |
| `session/banman.rs` | Ban and discouragement management, modeled after the reference implementation's BanMan. |
| `session/handshake.rs` | Version and Verack handshaking for the XEPAY peer-to-peer network. |
| `session/mod.rs` | One peer connection |
| `session/peer.rs` | Peer state for the XEPAY peer-to-peer network. |
| `session/peer_score.rs` | Peer scoring: points per offence, kept per IP address, fading with time; decides whether a peer is tolerated, disconnected or discouraged (`docs/P2P_NETWORK.md`). |
| `session/peer_manager.rs` | Peer management for the XEPAY peer-to-peer network. |
| `session/upgrade.rs` | Upgrade of a plain peer connection to the encrypted transport. |
| `wire/framing.rs` | Message framing for the XEPAY peer-to-peer protocol. |
| `wire/message.rs` | Peer-to-peer message types for XEPAY, serialized manually. |
| `wire/mod.rs` | The wire format |

Tests: `tests/src/integration/` (Rust, run with `cargo test --features skip-pow --release --test integration`), and the unit tests inside the files.
