# Continuous integration

The workflows live in `.github/workflows/`. They run the same commands as `make ci` and the aliases in `.cargo/config.toml`; nothing in them changes how the code is compiled. The token of every workflow can only read the repository, except the last step of a release (`contents: write`).

## `ci.yml` (every push to `master`/`main` and every pull request)

| Job | What it runs |
|---|---|
| Repository checks | `python3 -m unittest discover -s tests/src/repo -t .`, `test-vectors/src/generate.py --check`, `scripts/src/bump-version.py --check` |
| Clippy | `cargo clippy --all-targets` (warnings are shown, they do not fail the job; the maintainer's own check is `cargo clippy --all-targets -- -D warnings`) |
| Minimum Rust version | `cargo check --workspace` with Rust 1.90 (`rust-version` in `Cargo.toml`) |
| Tests | `cargo test --features skip-pow --release --lib`, the same with `--test integration`, the tests of `xepay-crypto` and `xepay-core`, and the doc tests |
| redb engine | `cargo check --no-default-features --features redb --all-targets` |
| Build | `cargo build --release --bins` on Linux (x64 and arm64), macOS and Windows; the binaries are kept for 7 days |
| Dependencies | `cargo-deny check` (licenses, sources, advisories; `deny.toml`). Informational: the job may fail without turning the run red |

`skip-pow` is the test-only switch that skips the proof of work. It is only used by the test job and never by a build that is shipped.

Formatting is deliberately not checked in CI: run `cargo fmt --all` by hand before a commit.

A newer push to the same branch cancels the older run.

## `release.yml` (a tag `vX.Y.Z`, or run by hand)

1. The tag must be `v` + the version in `Cargo.toml`, the version must be the same in every place, and the repository checks must pass.
2. The four binaries (`xepay`, `xepayd`, `xepay-miner`, `xepay-genesis`) are built for `linux-x64`, `linux-arm64`, `macos-x64`, `macos-arm64` and `windows-x64`. The two macOS builds run on one Apple-silicon runner; the Intel one is cross-compiled.
3. One Linux machine packs all archives with `scripts/src/release.sh` (same tar/zip tools, the time stamp of the released commit, so the archives can be reproduced). `scripts/src/release.sh` refuses to pack when `docs/release-history/release-v<version>.md` is missing or still has a TODO line.
4. For a tag, the archives, their `.sha256` files and `SHA256SUMS` are attached to a GitHub release whose text is that release note. A tag with a `-` in it (`v0.3.0-rc1`) is marked as a pre-release.

Run by hand (without a tag) the workflow builds and packs everything and keeps the archives as a workflow artifact, but publishes nothing.

To release: change the version with `scripts/src/bump-version.py`, write the release note, commit, then `git tag vX.Y.Z && git push origin vX.Y.Z`.

## `security.yml` (every Monday, or by hand)

Runs `cargo-deny check` (informational, like the job in `ci.yml`), so a new advisory for a dependency shows up even when nobody has pushed.

## `dependabot.yml`

Keeps the versions of the actions up to date (monthly). Rust crates are not updated by a bot: a dependency changes by hand, together with `Cargo.lock` and `deny.toml` (`AGENTS.md`, rule 11).

## Notes

* The workflows do not pass `--locked`: if `Cargo.lock` is missing an entry, cargo adds it on the runner and the run goes on. That keeps CI from failing on the lock file, but it also means CI may build with newer compatible crate versions than the ones in `Cargo.lock`. The `Makefile` still uses `--locked`; commit a complete `Cargo.lock` (and `vendor/`, `docs/VENDORING.md`) when you want exact, repeatable builds.
* The actions are referenced by major version (`@v4`). For a stricter supply chain, pin each one to a commit hash; Dependabot can then update the hashes.
