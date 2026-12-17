# XEPAY CHAIN P2P Network

The XEPAY CHAIN peer-to-peer network uses raw TCP with a custom framing protocol.

## Message Framing

Each message has a header containing:
- Network Magic (4 bytes)
- Command (12 bytes)
- Payload Length (4 bytes)
- Checksum (4 bytes)

## Handshake

When two nodes connect, they exchange `version` and `verack` messages to establish compatibility and share their current chain height. The protocol version is 2; a peer that announces a lower version is refused.

## Anti-Eclipse Mechanisms

1. **Anchors:** Persists up to 2 block-relay-only connections across restarts (`anchors.dat`).
2. **Banman:** A persistent ban list (`banlist.json`, 24 hours by default) that is managed by hand, and an
   automatic, temporary "discouragement" (kept in memory only) of peers that send invalid data. A discouraged
   peer is disconnected and is not dialed again; it may still connect to us as an inbound peer, but it is
   preferred for eviction. Only a banned address is refused.
3. **ASMap:** Maps IP ranges to Autonomous System Numbers so that outbound peers are spread over different
   networks. The table built into the binary (`p2p/src/asmap.json`) is small; it is not a full ASN database,
   so this protection is limited until a real table is shipped.

## Adding nodes by hand

`addnode`, `getaddednodeinfo` and `disconnectnode` manage the list of manually added
nodes (see `docs/RPC_API.md`). Added nodes are connection type `manual` in `getpeerinfo`: they are
relayed to like any outbound peer and do not use one of the automatic outbound slots. A node that
listens on `0.0.0.0:<port>` refuses only to dial itself (a loopback or unspecified address on its
own port); it connects to remote peers on the same port.

## Synchronization

Nodes sync headers first: `getheaders` / `headers` / `getdata` / `block`. Every received header is
validated (linkage, recomputed hash, difficulty path, proof of work, timestamp, chainwork, checkpoints)
before it is accepted, so a peer cannot inflate the known chain with fake headers. At most 2,000
headers are sent per message and 16 blocks are in flight per peer.

A peer that sent `sendheaders` receives new blocks as a `headers` message (from the state root activation
height, when a header alone proves the block); other peers receive `inv`. A header that does not connect
makes the node ask for the missing headers with `getheaders`.

Reorganizations never go below the highest checkpoint that is already in the chain.

### Stall handling during sync

- A `headers` response is also limited to about 6 MiB; the requester continues from the last header it
  received, so a response can contain fewer than 2,000 headers.
- `getheaders` is not repeated automatically while an answer is still outstanding (minimum 15 seconds
  between automatic retries to the same peer). A repeated answer that adds no new header does not trigger
  another request.
- A peer is "stalling" only when no bytes at all were read from it for the stalling timeout (20 seconds at
  the start, doubled on each stall up to 120 seconds), or when it delivered no block for 60 seconds. The
  timer starts when the request is made.
- A stalling peer is not disconnected. Its in-flight requests are dropped and the same blocks are asked for
  again after a short cooldown (5 seconds). A block that arrives late is still accepted when its hash matches
  a validated header inside the download window.
- These rules only change local behaviour. The wire protocol and the consensus rules are unchanged, so no
  fork is needed and updated nodes stay compatible with nodes that are not yet updated.

## Connections and limits

- At most 115 inbound connections, 8 full-relay and 2 block-relay-only outbound connections. A connection
  has 30 seconds to finish the handshake.
- Maximum payload 32 MiB, 50,000 `inv` items and 1,000 `addr` items per message (the decoder limits), with per-peer rate limits
  (50 transactions, 100 `inv` and 20 `headers` messages per second).
- Before the handshake is complete only `version` and `verack` are read. `getaddr` is answered once per connection. Headers that are already known are not validated again.
- The node acts on at most 1,000 items of one `inv`, `getdata` or `notfound` message; a larger message is punished. An honest node announces one item per `inv`. The remembered block and transaction hashes are bounded (100,000 and 200,000, oldest forgotten first).
- The node serves all connections from one task, so the network code never waits on one peer:
  - Writes are non-blocking. Data for a peer is queued (at most 16 MiB per peer) and sent as far as the
    socket accepts it. A peer that makes no progress at all for 60 seconds while data is queued is
    disconnected, so a peer that connects and never reads cannot freeze the node.
  - An idle connection is polled for 2 ms per pass, so a pass over all connections stays short even
    when many of them are silent.
- A reorganization is written to a journal (`chainstate/reorg.journal`) before the chain is changed. After a
  crash in the middle of a reorganization the node finishes or undoes it at the next start, so it never
  runs on a mix of the old and the new branch.
