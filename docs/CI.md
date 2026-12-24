# Continuous integration

The workflows live in `.github/workflows/`. Nothing in them changes how the code is compiled. The token of every workflow can only read the repository, except the last step of a release (`contents: write`).

CI only answers one question: does the code build? Formatting (`cargo fmt --all`), lints (`cargo clippy --all-targets -- -D warnings`), `cargo deny check`, the Rust tests and the repository checks (`make repo-check`) are run by the maintainer by hand when wanted (`CONTRIBUTING.md`, `AGENTS.md`).

## `ci.yml` (every push to `master`/`main` and every pull request)

| Job | What it runs |
|---|---|
| Minimum Rust version | `cargo check --workspace` with Rust 1.90 (`rust-version` in `Cargo.toml`) |
| redb engine | `cargo check --no-default-features --features redb --all-targets` (the second storage engine, `docs/STORAGE_ENGINES.md`, has to keep compiling) |
| Build | `cargo build --release --bins` for every platform of the table in the release section below (the five main ones and the extra ones; an extra one that fails does not turn the run red); the binaries are kept for 7 days |

A newer push to the same branch cancels the older run.

## `release.yml` (a tag `vX.Y.Z`, or run by hand)

1. The tag must be `v` + the version in `Cargo.toml`, the version must be the same in every place, and the repository checks must pass.
2. The four binaries (`xepay`, `xepayd`, `xepay-miner`, `xepay-genesis`) are built for the platforms below. The two macOS builds run on one Apple-silicon runner; the Intel one is cross-compiled. The five main platforms must build, otherwise there is no release. The extra ones are optional: if one fails to build, it is left out and the release goes on.

   | Platform | Rust target | Note |
   |---|---|---|
   | `linux-x64` | `x86_64-unknown-linux-gnu` | main |
   | `linux-arm64` | `aarch64-unknown-linux-gnu` | main |
   | `macos-x64` | `x86_64-apple-darwin` | main |
   | `macos-arm64` | `aarch64-apple-darwin` | main |
   | `windows-x64` | `x86_64-pc-windows-msvc` | main |
   | `linux-armhf` | `armv7-unknown-linux-gnueabihf` | 32-bit ARM (Raspberry Pi OS 32-bit), cross-compiled |
   | `linux-i686` | `i686-unknown-linux-gnu` | 32-bit x86 |
   | `windows-i686` | `i686-pc-windows-msvc` | 32-bit Windows |
   | `linux-x64-debug` | `x86_64-unknown-linux-gnu` | not optimised, with debug symbols (for bug reports and crash traces) |
   | `linux-x64-experimental`, `linux-arm64-experimental`, `windows-x64-experimental` | as above | the second storage engine, redb (`--no-default-features --features redb`, `docs/STORAGE_ENGINES.md`) |

   There is no "no wallet" build: the wallet is part of the `xepay` crate and has no feature switch.
3. One Linux machine packs all archives with `scripts/src/release.sh` (same tar/zip tools, the time stamp of the released commit, so the archives can be reproduced). `scripts/src/release.sh` refuses to pack when `docs/release-history/release-v<version>.md` is missing or still has a TODO line.
4. For a tag, every archive that was built, its `.sha256` file and `SHA256SUMS` are attached to a GitHub release whose text is that release note. A tag with a `-` in it (`v0.3.0-rc1`) is marked as a pre-release.

Run by hand (without a tag) the workflow builds and packs everything and keeps the archives as a workflow artifact, but publishes nothing.

To release: change the version with `scripts/src/bump-version.py`, write the release note, commit, then `git tag vX.Y.Z && git push origin vX.Y.Z`.

## `dependabot.yml`

Keeps the versions of the actions up to date (monthly). Rust crates are not updated by a bot: a dependency changes by hand, together with `Cargo.lock` and `deny.toml` (`AGENTS.md`, rule 11).

## Notes

* The workflows do not pass `--locked`: if `Cargo.lock` is missing an entry, cargo adds it on the runner and the run goes on. CI may therefore build with newer compatible crate versions than the ones in `Cargo.lock`. The `Makefile` still uses `--locked`; commit a complete `Cargo.lock` when you want exact, repeatable builds.
* The actions are referenced by major version (`@v4`). For a stricter supply chain, pin each one to a commit hash; Dependabot can then update the hashes.
