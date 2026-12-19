# XEPAY CHAIN Release History - v0.1.1

A maintenance release. It fixes a serious wallet bug, makes the node buildable on Windows and macOS with the usual per-system data directories, removes a few panics, and adds the files a public project needs (Docker, systemd, security policy, contribution guides).

**There is no consensus change.** The genesis blocks, the rule schedule, the pinned constants and the P2P protocol version (2) are the same as in 0.1.0. Nodes of 0.1.0 and 0.1.1 stay on the same chain. Existing blocks and chain state are compatible.

### 🔐 Security fixes
- **Wallet passphrase written to `wallet.dat` (serious):** the passphrase of an encrypted wallet was serialized into the file in plaintext, next to the ciphertext. It is now kept in memory only and never written. Old wallet files still load, and the field is dropped on the next save.
  **If you encrypted a wallet with 0.1.0, treat that file and all its backups as exposed.** Create a new wallet, encrypt it with a NEW passphrase and move the funds (steps in `docs/BACKUP_AND_RECOVERY.md`, section 6).
- **Broken salt:** key derivation no longer falls back to an empty salt when the stored salt is not valid hex. The wallet now refuses a salt that is not hex or shorter than 16 bytes (`try_derive_key`).
- **Unlock timeout and lock:** `walletpassphrase <password> [seconds]` can lock the wallet again by itself (1 to 86400 seconds), and the new `walletlock` command locks it at once. `encryptwallet` rejects an empty password.
- **Panics removed:** `now_millis` (system clock before 1970), message transaction validation and `testmempoolaccept` no longer use `unwrap()`.
- A follow-up review of coin creation and crash paths found no way to create coins from nothing (see `docs/SECURITY_AUDIT.md`).

### 🖥️ Portability
- **Data directory per system:** Linux and other Unix keep `~/.xepay`; macOS uses `~/Library/Application Support/Xepay`; Windows uses `%APPDATA%\Xepay` (testnet and regtest use `Xepay-testnet` and `Xepay-regtest`). On macOS and Windows an existing `~/.xepay` keeps being used until the new folder exists, so nothing is moved. `-datadir` and `XEPC_DATADIR` still override all of this.
- **Windows build:** `nix` is now a Unix-only dependency, the node has a Ctrl+C handler on non-Unix systems, and `-daemon` works on Windows (detached process). This is not yet tested on a real Windows machine; the new CI job `portability` runs `cargo check` on macOS and Windows.

### 📦 Deployment and project files
- `Dockerfile`, `.dockerignore`, `docker-compose.yml` (only the P2P port is published; the RPC stays inside the container).
- `contrib/systemd/xepayd.service` and `contrib/xepay.conf.example`.
- `docker/`: Alpine image, container health check, testnet and regtest compose files.
- `packaging/`: `.deb` and `.rpm` repackaging of the release archives (the service is installed but not enabled, and the data directory is never removed), Homebrew formula, Scoop and winget manifests, and `update-checksums.sh` to fill in the SHA-256 values from the release. These were written without being run.
- `tests/repo/`: 76 Python checks of the repository files (version number in every place, ports in the documents, Docker and compose files, systemd unit, packaging manifests, the configuration example against the keys the node reads, security regressions such as the passphrase field, and the rule about other coin names). Run them with `make repo-check`; they build nothing.
- `fuzz/`: `cargo-fuzz` targets for P2P messages and frames, transaction and block JSON, and address decoding. `benches/`: Criterion benchmarks. Both are stand-alone crates with their own `Cargo.lock`, so the node's `Cargo.lock` does not change.
- `SECURITY.md` (reporting policy), `AGENTS.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, issue and pull request templates, `CODEOWNERS` (fill in the real owner), Dependabot configuration.
- Tooling configuration: `rust-toolchain.toml`, `deny.toml`, `tombi.toml`, `.cargo/` (aliases, audit and profiling configuration), `.config/nextest.toml`, `.editorconfig`, `.gitattributes`, `.typos.toml`.
- Documentation: new `docs/BACKUP_AND_RECOVERY.md`; the other documents were updated to match the current code, the whitepapers use the name "XEPAY CHAIN"; logo set under `contrib/` and `assets/`.
- The separate `CHANGELOG.md` was removed; release notes live in this folder.

### ⚠️ Upgrade notes
- Replace the binaries and restart. No reindex and no new data directory are needed.
- The P2P user agent string is now `/xepay:0.1.1/`; peers do not depend on it.
- Check the wallet note above if you used wallet encryption in 0.1.0.
- `getinfo` reports `"version": "0.1.1"`.
