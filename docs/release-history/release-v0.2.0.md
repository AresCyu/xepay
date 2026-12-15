# XEPAY CHAIN Release History - v0.2.0

A version bump to 0.2.0 on the maintainer's request. It contains everything that is described in `release-v0.1.1.md` (wallet passphrase fix, unlock timeout and `walletlock`, per-system data directories, Windows and macOS build support, removed panics, Docker, systemd, packaging, fuzz and benchmark crates, `tests/repo/` and the project files). Read that file for the details; nothing in it was reverted.

**The genesis blocks changed; the rules did not.** There is no consensus change in the rule schedule, the pinned rule constants or the P2P protocol version (2). But the genesis message is now spelled `ID Today 01/Dec/2026 ...` (it was `01/Des/2026`). The message is part of the genesis commitment, so the genesis hash, nonce, merkle root, transaction root and receipt root of all three networks are new (`consensus/genesis.rs`, `docs/SPECIFICATION.md`, `docs/GENESIS_AND_RULES.md`). This is a new network: nodes of 0.2.0 do not connect to nodes that run an earlier build with the old genesis, and an old chain cannot be continued.

### 🔢 What changed in this version
- The software version is `0.2.0` in the `Cargo.toml` of the three crates, `Cargo.lock`, `VERSION` in `version/mod.rs`, the P2P user agent, `docs/SPECIFICATION.md`, `AGENTS.md` and every packaging manifest (`.deb` example, `.rpm`, Homebrew, Scoop, winget).
- **Wallet backup fix:** `backupwallet` used a plain file copy, which truncates the destination. Naming the wallet itself (or a path or symlink that leads to it) as the destination emptied `wallet.dat`. The command now creates the backup with `create_new` (mode 0600 on Unix) and refuses an existing destination.
- **P2P denial-of-service fixes:** (1) the network task wrote to each peer with `write_all(..).await`, which waits until the peer has taken all the data. A peer that finished the handshake, asked for a lot of blocks and never read them froze the whole node (all other peers, timeouts, relay). Writes are now non-blocking (`try_write`), the rest stays queued (limit 16 MiB), and a peer that takes no data for 60 s is disconnected. (2) Every pass of the main loop waited up to 100 ms for data on each connection, so about 115 idle sockets made one pass last about 11 s and delayed all honest peers. The wait is now 2 ms.
- **Genesis:** new pinned constants for main, test and regtest (see above). `contrib/genesis_check.py` (Python, independent of the node code) produced them; `tests/repo/test_genesis.py` recomputes every pinned hash from the pinned nonce, and checks that the message, the documents and the constants agree.
- **RPC fix (user visible):** the `xepay` client sends every argument as a string, but the node read the fee of `sendtoaddress` and `sendmessage` and the start and end heights of `getmessages` only as JSON numbers. A custom fee or a height range was therefore ignored without a message. The node now accepts numbers and strings of digits, and a value that is neither is an error (`invalid fee: ...`). `sendmessage` also accepts `null` as the from address (the default wallet address). No consensus code was touched.
- **Dependencies:** `pbkdf2` is pinned to 0.12 (0.13 needs `digest` 0.11, but `sha2` 0.10 uses `digest` 0.10, so 0.13 does not compile with it; the output is the same) and `bincode` to 1.3 (version 3.0.0 on crates.io is a deliberate `compile_error!` stub; the format and API used here are those of 1.x). `Cargo.lock` must be regenerated: `cargo update -p bincode --precise 1.3.3` and `cargo update -p pbkdf2 --precise 0.12.2`.
- **CLI:** the usage text of `xepay sendtoaddress` no longer lists a `[nonce]` argument; the node never read it.
- **New folders** (none of them is part of the node binaries):
  - `test-vectors/`: known-answer files for SHA3-256, keys, addresses (Base58Check and Bech32), network parameters and signed transactions, written by `generate.py` (pure Python, with its own Ed25519). `tests/integration/vectors_test.rs` checks the Rust code against them.
  - `scripts/`: `bump-version.py` (the version in every place, with a check) and `release.sh` (reproducible release archives and `.sha256` files).
  - `clients/python/`: `xepay_rpc.py`, a client for the RPC (standard library only), with four examples.
  - `man/` and `contrib/completions/`: manual pages for `xepay`, `xepayd`, `xepay-miner`, `xepay-genesis` and `xepay.conf`, and bash, zsh and fish completions. The `.deb` and `.rpm` packages install them.
  - `Makefile`: `vectors`, `vectors-check`, `bump`, `release`, `man-check`.
- `tests/repo/` has new checks for all of the above (vectors, scripts, client, manual pages and completions).
- `version/mod.rs` is the one file that holds the software version (`docs/VERSIONING.md`); `consensus/spec.rs` re-exports it.
- Logging and metrics (`docs/OBSERVABILITY.md`): `node/log.rs` (levels, text or JSON lines, `XEPAY_LOG`, `XEPAY_LOG_FORMAT`), `node/metrics.rs` (counters) and the RPC `getmetrics` (`xepay getmetrics [json|prometheus]`). They only observe; no consensus code reads them.
- Transaction queue for nonce gaps, `txpoolstatus` and `txpoolcontent` (`docs/TXPOOL.md`).
- State snapshots: `dumpsnapshot`, `verifysnapshot`, `-loadsnapshot` (`docs/SNAPSHOTS.md`).
- Encrypted P2P transport (in-band upgrade, opt-out) and opt-in NAT-PMP (`docs/P2P_ENCRYPTION.md`).
- Design that is NOT implemented: `docs/DESIGN_PRUNING.md` (block pruning, snapshot sync without old blocks).

### ⚠️ Upgrade notes
- Replace the binaries and start with a NEW data directory (or delete `blocks/`, `chainstate/`, `undo/`, `peers.json` and `mempool.json` of an old one): a chain built on the old genesis is rejected. Keep `wallet.dat` (back it up first); the keys do not depend on the chain.
- The P2P user agent string is now `/xepay:0.2.0/`; peers do not depend on it.
- If you used wallet encryption in 0.1.0, the warning in `release-v0.1.1.md` and `docs/BACKUP_AND_RECOVERY.md` (section 6) still applies: treat that wallet file and its backups as exposed and move the funds to a new wallet with a new passphrase.
- `getinfo` reports `"version": "0.2.0"`.
- Packaging manifests contain placeholders for the SHA-256 values. After the `v0.2.0` release archives exist, run `packaging/update-checksums.sh 0.2.0`.
- Fix: the node aborted with "thread 'rpc-conn' has overflowed its stack" during long mining runs and at `stop`. Cause: the block index (LevelDB) was opened and dropped for every saved block, and dropping an open handle recurses deeply. The index is now opened once per folder and never dropped (`storage/blocks/block_store.rs`); RPC threads and the async runtime also have large stacks (`node/threads.rs`).
- Crash safety (`docs/CRASH_RECOVERY.md`): panic records in `debug.log`, detection of an unclean shutdown with a check of the last blocks, and `scripts/xepayd-keepalive.sh` to restart the node after a crash.
- Code layout: the 3,300-line `rpc/rpc.rs` is split; the commands are in `rpc/handlers/` (network, node, mining, chain, transactions, mempool, snapshot, wallet, checkpoints). Behaviour is unchanged.
- RPC and CLI `getnetworkhashrate [nblocks] [height]`: estimated network hash rate from the work and time of the last blocks (`chain/hashrate.rs`, `docs/RPC_API.md`).
