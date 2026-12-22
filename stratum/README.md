# `stratum/`

A Stratum mining server and the matching CPU miner client (`docs/STRATUM.md`). The server sits in front of a node: it takes block templates from the node's RPC, hands the work to many miners over a line-based JSON protocol, checks their shares and submits a winning block back to the node. It is solo mining: the block reward goes to the address a miner logs in with, nothing is pooled or paid out by the server.

Nothing here is consensus. A block found through Stratum is validated by the node like any other block, and a bug in this folder can at worst waste hash power. The server talks to strangers, so every limit is explicit (connections, line length, addresses, lookups per minute, bad messages, idle time).

It is started by `xepay-miner` (`cmd/src/xepay-miner.rs`) through `XEPC_STRATUM_LISTEN` (server) or `XEPC_STRATUM_CONNECT` (client); there is no new executable.

## Files

| File | What it holds |
|---|---|
| `mod.rs` | The module list. |
| `client.rs` | The CPU miner that works for a Stratum server: login, search threads, share submission, reconnect. |
| `job.rs` | A job (one template for one address), the nonce ranges of the connections, the judgement of a share. |
| `lines.rs` | A line reader with a hard length limit, safe to use with timeouts. |
| `protocol.rs` | The messages: parsing, building, error codes, user names, nonces. |
| `server.rs` | The tokio server: connections, jobs per address, share checking, block submission, limits. |
| `source.rs` | `NodeApi` (what the server needs from a node) and `RpcNode`, the version that uses the local RPC. |
| `target.rs` | 256-bit target helpers (shift with a cap, hex). |
| `vardiff.rs` | Share difficulty that follows the speed of each miner. |

Tests: `tests/src/integration/stratum_test.rs` (Rust, run with `cargo test --features skip-pow --release --test integration`) and `tests/src/repo/test_stratum.py` (repository checks).
