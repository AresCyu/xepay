# XEPAY CHAIN Release History - v0.3.0

A feature and hardening release. The storage engine under the block index and the state database is replaced (fjall by default, redb as an option), the dependencies are vendored so a build needs no download, and a number of node features are added: light client account proofs, an optional address index, DNS seed bootstrapping with peer scoring, mempool and pool quotas, and a Stratum server. Three bugs found in a code review are fixed. Everything that changes consensus (difficulty rule, reorganization depth limit, Falcon-512) is prepared but **not active**.

**There is no consensus change.** The genesis blocks, the rule schedule, the pinned constants and the P2P protocol version are the same as in 0.2.0. Nodes of both versions stay on the same chain. Existing blocks and chain state are compatible. Every item below that touches consensus code (ASERT, reorganization depth limit, Falcon-512) is switched off: its activation parameters are `None`, and turning one on needs an activation height and an announcement (`docs/SOFT_FORK_ANNOUNCEMENT.md`).

### What changed

**Storage**
- **New storage engine.** The block index and the state database go through one facade (`storage/src/kv/mod.rs`) with two engines: `fjall` (LSM-tree, default) and `redb` (copy-on-write B-tree, one file). Choose at build time: `cargo build --release` or `cargo build --release --no-default-features --features redb`. See `docs/STORAGE_ENGINES.md`.
- **Vendored sources.** Ed25519 (`crypto/`), the two engines (`db/src/`) and, with `make vendor`, every other dependency (`vendor/`) are in the repository, so `cargo build --release --offline` works. See `docs/VENDORING.md`.
- **Correction to the 0.2.0 notes.** The 0.2.0 note says that the stack-overflow abort (`thread 'rpc-conn' has overflowed its stack`) was caused by the old block index being opened and dropped for every block. That explanation is **not proven**: a node still aborted after the index was shared and the stack was raised. The sharing of the index and the larger stacks stay (they remove thousands of open/close cycles), but they are a reduction of exposure, not a cure. The old engine is gone in this release; whether the abort is gone with it is not yet shown. `docs/CRASH_RECOVERY.md` has the current status and the step trace (`XEPAY_TRACE=all`) for finding the place.

**RPC and wallet-facing**
- `getaccountproof`: a Merkle proof of one account against the `state_root` of a block header, for light clients (`docs/LIGHT_CLIENT_PROOFS.md`, verifier in `clients/python/xepay_proof.py`).
- `-addrindex` and `getaddresstxs`: an optional index of what each address did. It is not part of consensus; a node with it and a node without it behave the same on the network (`docs/ADDRESS_INDEX.md`).

**P2P and node**
- DNS seed bootstrapping and peer scoring (`p2p/src/session/peer_score.rs`): misbehaviour adds to a score that fades with time, and a peer over the limit is banned. Codes that only mean "my state differs from yours" are not punished.
- Quotas for the transaction pool and for the waiting pools of blocks and orphans (byte budgets, per-peer limits, cheap checks before the expensive ones).
- Stratum server (`docs/STRATUM.md`): mining pools and miners can connect with line-JSON. It is not consensus and it is optional.

**Prepared, not active**
- ASERT difficulty rule (`docs/ASERT_DIFFICULTY.md`): implemented and tested, `MAIN_ASERT` and `TEST_ASERT` are `None`.
- Reorganization depth limit (`docs/REORG_DEPTH_LIMIT.md`): implemented, not enabled.
- Falcon-512 hard fork guide and code in `xepay-core` (`docs/FALCON_HARDFORK.md`): the node is not wired to it.
- Design only, NOT implemented: block pruning and snapshot sync (`docs/DESIGN_PRUNING.md`).

**Bug fixes (found in a code review)**
- The list of known addresses was rebuilt with a quadratic `Vec::contains` after each sync and reorganization step and at load. It now uses a hash set (`chain/src/addresses.rs`); the result is the same, long chains no longer stall.
- The Stratum server had no timeout on its calls to the node, so one hung node call froze every miner. Template and submit calls now time out after 20 s and the tip check after 5 s.
- The code `E901` ("this branch is not known yet") counted as misbehaviour and could get an honest peer banned during a reorganization. It is now in the list of codes that are not punished.

**Build and release**
- `.github/workflows/ci.yml` builds the binaries on 12 platforms (linux x64/arm64/armhf/i686, macOS x64/arm64, Windows x64/i686, a debug build and three redb builds); the five main platforms must pass, the others may fail without failing the run. `release.yml` builds the same set on a tag and publishes archives with `SHA256SUMS` (`docs/CI.md`). The checks (format, clippy, tests, deny) are run by hand; see `AGENTS.md`.
- `scripts/src/release.sh` knows the new platforms and the `-debug` and `-experimental` variants.
- The root crate has `publish = false`; `deny.toml` lists one documented exception (an unmaintained dev-dependency of the copied Ed25519 tests).

### Upgrade notes
- Replace the binaries and restart. The databases of earlier builds (LevelDB, RocksDB) cannot be read by the new engines. On the first start the old block index is moved to `blocks/index.<engine>` and a new one is made from the block files, and the old state database is moved to `chainstate/state_db.<engine>` and rebuilt by replaying the chain. Block files, wallet, peers and configuration are not touched and nothing is deleted. This takes time on a long chain. Back up the data directory first (`cp -a ~/.xepay ~/.xepay.bak`); if a start fails with an engine error, `-repair` or `-reindex` rebuild everything from the block files (`docs/STORAGE_ENGINES.md`). The list of blocks an old index had marked `Invalid` is lost; they are checked again if a peer sends them.
- The new storage code has never been compiled or run by its author. The first starts on real data are the real test; send the log if one fails.
- Keep `wallet.dat`; nothing in the wallet format changed.
- The P2P user agent string is now `/xepay:0.3.0/`; peers do not depend on it.
- `getinfo` reports `"version": "0.3.0"`.
- This version number is a plain `0.3.0`: the version tests accept exactly three numbers, so a pre-release suffix such as `-rc1` is not used. A tag with a `-` would also mark the GitHub release as a pre-release.
- Packaging manifests contain placeholders for the SHA-256 values. After the `v0.3.0` release archives exist, run `packaging/src/update-checksums.sh 0.3.0`.
- Not run by the author of this release: `cargo fmt`, `cargo clippy` and the Rust tests (the maintainer runs them, `AGENTS.md`). New Rust tests that have never been run: `address_list_test.rs`, `stratum_test.rs`, `pool_admission_test.rs`. Run `cargo test --features skip-pow --release --lib` and `--test integration` before tagging.
