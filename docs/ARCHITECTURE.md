# XEPAY CHAIN Architecture

XEPAY CHAIN is a Layer-1 payment network written in Rust: an account-based ledger,
SHA3-256 hashing, Ed25519 signatures with auto key-rotation and Xephash proof of work.

## Source layout

The repository root has one folder per domain:

```
chain/        blockchain (chain state), validation, pow (proof of work check), txpool (queue for nonce gaps)
  types/      block, transaction
consensus/    spec (network constants), rules (rule schedule), genesis, pow
keys/         addresses of the running network (ed25519.rs, address.rs); the primitives are in crypto/
node/         config (config file), datadir, log (leveled logging), metrics (counters), threads (stack sizes), crash (panic log, unclean-shutdown check), utils
version/      the software version (the one place, see docs/VERSIONING.md)
p2p/          peer-to-peer network (network.rs ties it together)
  discovery/  address book, DNS seeds, anchors, addnode, peers, natpmp (opt-in port forwarding)
  session/    handshake, peer, peer manager, ban manager, upgrade (encrypted transport)
  wire/       framing, messages
  relay/      headers-first sync, header tree, inventory
rpc/          JSON-RPC server (rpc.rs), its login (auth.rs) and the commands, one file per topic (handlers/: network, node, mining, chain, transactions, mempool, snapshot, wallet, checkpoints)
storage/      (mod.rs: save and load the chain)
  kv/         the key-value store under the block index and the state (mod.rs), with the engines fjall_engine.rs and redb_engine.rs (docs/STORAGE_ENGINES.md)
  blocks/     block store, block index, undo data, reorganization journal
  accounts/   account, state database, state trie
wallet/       wallet.rs (Wallet), entry.rs (one key), accounts.rs (new address), file.rs (wallet.dat), encrypt.rs
stratum/      Stratum mining server and client (server.rs, client.rs, protocol.rs, job.rs, vardiff.rs; docs/STRATUM.md)
cmd/          xepay (CLI), xepayd (node), xepay-miner, xepay-genesis
lib.rs        module list; re-exports the flat paths (xepay::block, xepay::rpc_auth, ...);
              each folder's mod.rs re-exports its subfolders' modules, so xepay::p2p::sync and
              xepay::storage::state still work
tests/        integration/ (Rust tests, one binary) and repo/ (Python checks of the repository)
crypto/       the crate xepay-crypto: SHA3, Xephash, AES-GCM, PBKDF2, ed25519/ (keys, addresses, signing; xepay code on top of ed25519-dalek), base58, bech32, transport (X25519 + HKDF session keys); src/ed25519-dalek, src/curve25519-dalek, src/curve25519-derive are copies of the upstream crates (crypto/README.md)
db/           the storage engines fjall and redb, copied from upstream (db/README.md)
vendor/       created by `make vendor`: the other crates.io dependencies, for builds without a network (docs/VENDORING.md)
core/         the crate xepay-core
docs/ man/ scripts/ packaging/ docker/ clients/ contrib/ test-vectors/ fuzz/ benches/ assets/
```

`crypto/` holds the primitives and knows nothing about the node: Ed25519 keys, signing and verification,
Base58 / Bech32 and the address derivation, where the legacy prefix byte and the Bech32 prefix are
arguments. `keys/` is the thin node side that fills in the prefixes of the network the node runs on
(`keys/address.rs`), so `xepay::ed25519::address::address_from_public_key(pk)` keeps its signature.

## Components

1. **Consensus (`consensus/`, `chain/src/validation.rs`, `chain/src/blockchain.rs`)**
   Parameters (`spec.rs`), rules and activation heights (`rules.rs`), genesis, proof of work
   and every validation rule (`validation.rs`, error codes `E0xx`). `blockchain.rs` holds the
   chain, the mempool, the fee market, difficulty, block connection and the checkpoints.

2. **Cryptography (`crypto/`, `crypto/src/ed25519/`)**
   - `crypto/src/sha3.rs`: SHA3-256 (streaming and one-shot).
   - `crypto/src/xephash.rs`: the Xephash proof of work (cache, dataset, light and full mode).
   - `crypto/src/encryption.rs`: AES-256-GCM and PBKDF2 for the wallet.
   - `crypto/src/ed25519/`: Ed25519 keys, key chain, signing, strict verification and address / auth-hash derivation (Base58Check and Bech32).

3. **Storage (`storage/src/mod.rs`, `storage/`)**
   - `state.rs`: the account state in the key-value store (fjall or redb) with an in-memory block batch, one atomic synced commit per block, undo data for reorgs (last 1,000 blocks) and the state root. The public key registry code is present but disabled.
   - `trie.rs`: the Merkle Patricia Trie with cached subtree hashes.
   - `snapshot.rs`: verifiable state snapshots, loaded with `-loadsnapshot` (`docs/SNAPSHOTS.md`).
   - `kv/`: the key-value store with the two engines (`fjall`, `redb`), its lock files and engine markers.
   - `block_store.rs`, `block_index.rs`: block files (Bincode, 128 MiB each) and the block index.
   - `reorg_journal.rs`: the journal of a reorganization (`chainstate/reorg.journal`), written before the chain is changed and used at the next start to finish or undo an interrupted reorganization.
   - `storage.rs`: loading the chain, crash recovery (`recover_state`), reindex, checkpoint verification.

4. **P2P (`p2p/`)**
   TCP, custom framing, handshake, headers-first sync, side-chain pool and reorganization (`sync.rs`), peer management, anchors, ban manager. One task serves all connections with non-blocking reads and writes (`network.rs`). Connections between upgraded nodes are encrypted (`docs/P2P_ENCRYPTION.md`); the queue of early transactions is in `docs/TXPOOL.md`.

5. **RPC and CLI (`rpc/src/rpc.rs`, `rpc/src/handlers/`, `rpc/src/auth.rs`, `cmd/src/xepay.rs`)**
   JSON over HTTP (`POST /` with `{"method", "params"}`) with cookie or Basic authentication on the loopback interface only, and the `xepay` command line client.

6. **Core crate (`core/`)**: `xepay-core`, a stand-alone Ed25519 account and consensus core prepared for a Falcon-512 upgrade. The node does not depend on it yet (see `core/README.md`); the node's own preparation for Falcon-512 is `consensus/src/sigscheme.rs` (not active, `docs/FALCON_HARDFORK.md`).

7. **Binaries**: `xepayd` (node), `xepay` (client), `xepay-miner`, `xepay-genesis`, `xephash` (crate `xepay-crypto`).

## Other folders of the repository

| Folder | Content |
|---|---|
| `contrib/` | `genesis_check.py` (independent genesis re-implementation), `xepay.conf.example`, `completions/` (bash, zsh, fish), `systemd/` and the files for reproducible builds |
| `man/` | man pages: `xepay(1)`, `xepayd(1)`, `xepay-miner(1)`, `xepay-genesis(1)`, `xepay.conf(5)` |
| `clients/python/` | a small RPC client for scripts, with examples |
| `test-vectors/` | language-independent vectors (SHA3-256, keys, addresses, networks, transactions) and `generate.py` |
| `scripts/` | `bump-version.py` and `release.sh` |
| `packaging/`, `docker/`, `Dockerfile` | `.deb` and `.rpm` packaging, container files |
| `tests/src/repo/` | Python checks of the repository itself (versions, docs, security rules, man pages, genesis) |
| `fuzz/`, `benches/` | separate crates for fuzzing and benchmarks |

## Data flow

![Transaction flow](images/xepay-transaction-flow.png)

1. A wallet signs a transaction with Ed25519 key number `nonce` and announces the hash of key number `nonce + 1` (`next_auth_hash`); the public key is included in every transaction.
2. The transaction enters the mempool after validation (signature, nonce, balance, fee rate; at most 25 pending transactions per sender).
3. A miner asks for a template (`getblocktemplate`): the node picks transactions by fee rate, simulates the block on a throw-away state batch and returns the resulting `state_root`.
4. The miner solves Xephash and submits the block (`submitblock`).
5. The node validates the block, applies it atomically (state root and money conservation are checked before anything is written) and relays it to its peers.
