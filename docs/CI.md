# Continuous integration

The workflows live in `.github/workflows/`. Nothing in them changes how the code is compiled. The token of every workflow can only read the repository, except the last step of a release (`contents: write`).

CI only answers one question: does the code build? Formatting (`cargo fmt --all`), lints (`cargo clippy --all-targets -- -D warnings`), `cargo deny check`, the Rust tests and the repository checks (`make repo-check`) are run by the maintainer by hand when wanted (`CONTRIBUTING.md`, `AGENTS.md`).

## `ci.yml` (every push to `master`/`main` and every pull request)

| Job | What it runs |
|---|---|
| Minimum Rust version | `cargo check --workspace` with Rust 1.90 (`rust-version` in `Cargo.toml`) |
| redb engine | `cargo check --no-default-features --features redb --all-targets` (the second storage engine, `docs/STORAGE_ENGINES.md`, has to keep compiling) |
| Build | `cargo build --release --bins` on Linux (x64 and arm64), macOS and Windows; the binaries are kept for 7 days |

A newer push to the same branch cancels the older run.

## `release.yml` (a tag `vX.Y.Z`, or run by hand)

1. The tag must be `v` + the version in `Cargo.toml`, the version must be the same in every place, and the repository checks must pass.
2. The four binaries (`xepay`, `xepayd`, `xepay-miner`, `xepay-genesis`) are built for `linux-x64`, `linux-arm64`, `macos-x64`, `macos-arm64` and `windows-x64`. The two macOS builds run on one Apple-silicon runner; the Intel one is cross-compiled.
3. One Linux machine packs all archives with `scripts/src/release.sh` (same tar/zip tools, the time stamp of the released commit, so the archives can be reproduced). `scripts/src/release.sh` refuses to pack when `docs/release-history/release-v<version>.md` is missing or still has a TODO line.
4. For a tag, the archives, their `.sha256` files and `SHA256SUMS` are attached to a GitHub release whose text is that release note. A tag with a `-` in it (`v0.3.0-rc1`) is marked as a pre-release.

Run by hand (without a tag) the workflow builds and packs everything and keeps the archives as a workflow artifact, but publishes nothing.

To release: change the version with `scripts/src/bump-version.py`, write the release note, commit, then `git tag vX.Y.Z && git push origin vX.Y.Z`.

## `dependabot.yml`

Keeps the versions of the actions up to date (monthly). Rust crates are not updated by a bot: a dependency changes by hand, together with `Cargo.lock` and `deny.toml` (`AGENTS.md`, rule 11).

## Notes

* The workflows do not pass `--locked`: if `Cargo.lock` is missing an entry, cargo adds it on the runner and the run goes on. CI may therefore build with newer compatible crate versions than the ones in `Cargo.lock`. The `Makefile` still uses `--locked`; commit a complete `Cargo.lock` when you want exact, repeatable builds.
* The actions are referenced by major version (`@v4`). For a stricter supply chain, pin each one to a commit hash; Dependabot can then update the hashes.
