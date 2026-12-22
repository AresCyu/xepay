# Transaction pool

Code: `chain/src/txpool.rs` (queue), `chain/src/blockchain.rs` (mempool, replace-by-fee).
Tests: `tests/src/integration/txpool_test.rs`.

## Two lists

* **Pending** (`Blockchain.mempool`): transactions that can go into the next block. A pending
  transaction has the next expected nonce of its sender (the confirmed nonce plus the pending
  transactions of that sender). Miners only take from this list.
* **Queued** (`Blockchain.queued`): transactions that are valid but arrive too early, because the
  nonce is ahead of the next expected one (a gap). They wait here until the gap is filled.

A transaction with a nonce *behind* the expected one is an old or replaced transaction and is
rejected as before (error E022).

## What happens to a transaction

1. `add_transaction_or_queue` tries the normal pending path first.
2. If the only problem is a nonce gap, `queue_transaction` checks it without state
   (`validation::validate_transaction_stateless`: format, signature, amounts), checks the minimum
   fee, and stores it in the queue.
3. Every time a transaction becomes pending, or a block is connected, `promote_queued` moves the
   queued transactions of that sender whose turn has come into the pending list, in nonce order. The node
   announces the promoted txids to its peers.
4. `refresh_queue` (called after each block) drops queued transactions that are now stale (the
   nonce was confirmed) or older than `QUEUED_TX_LIFETIME_SECS`.

## Limits

| Constant | Value | Meaning |
|---|---|---|
| `MAX_PENDING_TXS_PER_SENDER` | 25 | pending transactions of one address (the per-account quota of the mempool: a 26th is refused) |
| `MEMPOOL_MAX_TXS` | 20 blocks' worth (`MAX_TX_PER_BLOCK * 20`) | pending transactions in total |
| `MAX_MEMPOOL_SIZE_BYTES` | 300 MiB | size of the pending list |
| `MAX_QUEUED_TXS_PER_SENDER` | 16 | queued transactions of one address |
| `MAX_QUEUED_TXS` | 1024 | queued transactions in total |
| `MAX_NONCE_GAP` | 64 | how far ahead of the expected nonce a queued nonce may be |
| `QUEUED_TX_LIFETIME_SECS` | 3 hours | a queued transaction is dropped after this |
| `RBF_MIN_FEE_BUMP_PERCENT` | 10 | a replacement must pay a fee rate at least this much higher |

When the pending list is full, a new transaction gets in only if it pays a higher fee rate than the
cheapest one, which is then evicted (`make_room_for`). So one address cannot fill the pool: it is
held to its quota, and to push others out it has to pay more per byte than they do.

A queued transaction with the same sender and nonce as another queued one replaces it only with a
higher fee rate (the same percentage rule as replace-by-fee in the pending list).

The queue lives in memory only. It is lost at restart, and it is never part of a block or of
consensus. Nothing in this file changes validation of blocks.

## RPC and CLI

* `txpoolstatus`: counts (pending, queued) and the limits (`max_pending`, `max_pending_per_sender`,
  `max_queued`, `max_queued_per_sender`, `max_nonce_gap`).
* `txpoolcontent [address]`: the transactions of both lists, grouped by sender; the optional
  address filters it.

`xepay txpoolstatus`, `xepay txpoolcontent [address]`. See `docs/RPC_API.md`.
