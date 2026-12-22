# Consensus compared with the two reference proof-of-work chains

This is an audit of the block, transaction, difficulty and chain-choice rules of XEPAY against the rules of
the two reference proof-of-work designs it is meant to behave like: a UTXO chain with 10-minute blocks, and an
account chain with uncles and short blocks. "Status" is what the code does today; nothing here changes the
running rules. Sources: `docs/CONSENSUS.md`, `chain/src/validation.rs`, `consensus/src/rules.rs`.

| Area | UTXO reference | Account reference | XEPAY today | Status |
| --- | --- | --- | --- | --- |
| Work is checked before the expensive rules | yes | yes | yes: cheap rules, then roots, then PoW, then signatures | equal |
| Header-first sync, headers checked without their transactions | yes | yes | yes (header hash covers the roots from the state-root activation) | equal |
| Chain choice | most total work | most total work | most total work (`chainwork`), uncles do not add work | equal |
| Difficulty window | 2,016 blocks, factor 4, measured on the first and last timestamp | per block | 2,400 blocks, factor 4, measured on the **median** at both ends (no off-by-one window) | stricter than the UTXO rule |
| Difficulty after a large hashrate drop | emergency rule on testnet only | per-block rule recovers | window rule: slow until a window ends; ASERT written, **not active** (`ASERT_DIFFICULTY.md`) | gap, prepared |
| Timestamp lower bound | above the median of 11 | above the parent | not before the parent; an equivalent median rule is analysed (T-2 of `TIMESTAMP_AUDIT.md`) | equal to the account rule |
| Timestamp upper bound | 2 hours | none fixed | 10 minutes | stricter |
| Signature malleability | low-S rule | none needed | Ed25519 strict verification | equal |
| Replay between chains | sighash with the chain's data | chain id in the signature | chain, algorithm id and domain in the signing hash | equal |
| Transaction ordering / replay inside the chain | inputs are spent once | nonce | exact next nonce | equal |
| Money checks | checked arithmetic, no inflation | checked arithmetic | checked arithmetic, supply cap, exact subsidy per block, balance delta equals subsidy | equal |
| Coinbase maturity | 100 blocks | none | 100 blocks (`COINBASE_MATURITY`) | equal to the UTXO rule |
| Block size limit | weight limit | gas limit | at most 1,000 transactions; every field of a transaction is bounded (note and message length, fixed key and signature sizes), so a block is bounded by count x transaction size | equal in effect, not a byte rule |
| State commitment in the header | no | state, transaction and receipt roots | state, transaction and receipt roots, checked on every block | equal to the account rule |
| Uncles | none | at most 2, up to 6 back | at most 2, 1 to 6 back, each must meet its own work and difficulty | equal |
| Soft-fork signalling | version bits | none | version bits (`count_signals`) | equal |
| Checkpoints | a few, old | none | mechanism complete (`CHECKPOINTS.md`), **mainnet table empty** | **gap** |
| Deep-reorganization protection | checkpoints and the cost of the work | optional local rule on some chains | none beyond checkpoints; limit written, **not active** (`REORG_DEPTH_LIMIT.md`) | **gap, prepared** |
| Block validity depends on local clock | yes (2 h) | yes | yes (10 min); early blocks are kept and retried (policy) | equal |

## The two real gaps

1. **Mainnet checkpoints.** The table is empty although the chain is far past block 190,000. A deep rewrite is
   limited only by the cost of work. Fill it from a synced node that you trust (two independent nodes, blocks with
   hundreds of confirmations): `xepay generatecheckpoints 10000 500`, paste the lines into `MAIN_CHECKPOINTS`,
   release. Every release should add some and remove none. I cannot do this from here: it needs real block hashes
   from your node.
2. **Reorganization depth.** See `REORG_DEPTH_LIMIT.md`. The code is in place and switched off.

## Smaller items (no action, for the record)

* A block is bounded by transaction count, not by bytes. If a later rule era adds a larger field to
  transactions (for example Falcon-512 witnesses, `FALCON_HARDFORK.md`), the count limit or a byte limit must be
  looked at together with it.
* The difficulty rule is the one place where a very large hashrate loss hurts (`DIFFICULTY_AUDIT.md`); ASERT
  is the remedy and needs its own activation.
* A rule that depends on the local clock cannot be made exact; the node keeps early blocks instead of
  punishing the honest peers that relay them.
