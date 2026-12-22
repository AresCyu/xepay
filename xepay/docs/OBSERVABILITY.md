# Logging and metrics

Two small modules in `node/` let an operator see what the node does. Both only observe: nothing in
consensus, validation or storage reads a counter or depends on a log level.

## Logging (`node/src/log.rs`)

A line has a time (UTC), a level, a target (the part of the node), a message and `key=value` fields.

```text
2026-12-13T10:15:02Z INFO  p2p block accepted height=120 peer=3
2026-12-13T10:15:09Z WARN  p2p block triggered a reorganization height=121 peer=5
```

| Variable | Values | Default |
|---|---|---|
| `XEPAY_LOG` | `error`, `warn`, `info`, `debug`, `trace`, `off` | `info` |
| `XEPAY_LOG_FORMAT` | `text`, `json` | `text` |

With `json` every line is one JSON object (`{"time":..,"level":"info","target":"p2p","msg":"..",..}`),
which log tools read without a parser. A value that is not understood is ignored with a warning, so
a typo cannot stop the node. `error` and `warn` go to stderr, the rest to stdout; with
`xepayd -daemon` both end up in `debug.log`.

Safety: a newline or control character in a message or a field (for example from a peer's user agent)
is replaced by a space in text lines and escaped in JSON, so a remote party cannot forge a log line.
Never put a private key, an RPC password or a wallet passphrase in a field.

The block and peer events in `p2p/src/network.rs` use this logger. The older `println!` lines that
remain are not removed; they move to it step by step.

## Metrics (`node/src/metrics.rs`)

Atomic counters, read with the `getmetrics` RPC (`xepay getmetrics [json|prometheus]`). They start at
zero when the node starts and are not saved.

| Counter | Counts |
|---|---|
| `blocks_connected`, `blocks_side_chain`, `blocks_reorganized`, `blocks_orphan`, `blocks_duplicate`, `blocks_deferred`, `blocks_rejected` | the result of every `process_block` call |
| `txs_accepted`, `txs_rejected` | transactions that came from the network |
| `peers_connected`, `peers_disconnected`, `peers_banned`, `peers_encrypted` | peer connections (the last: upgraded to the encrypted transport) |
| `rpc_calls`, `rpc_errors` | answered RPC calls |

`getmetrics` also returns the height, the number of peers, the mempool size and the uptime, read at
the moment of the call. `getmetrics prometheus` gives the same numbers in the Prometheus text
format (`xepay_blocks_connected_total 120`), ready for a scraper behind a reverse proxy; the RPC
port itself stays local and password protected (see `docs/RPC_API.md`).
