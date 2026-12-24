#!/bin/bash
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

# Make a release archive and its SHA-256 file from binaries that are already built, with exactly the
# layout and names of the release workflow (.github/workflows/release.yml):
#
#   xepay-<platform>.tar.gz (or .zip for Windows) + xepay-<platform>.<ext>.sha256
#   flat layout: xepay, xepayd, xepay-miner, xepay-genesis (.exe on Windows), README.md, LICENSE
#
# usage:
#   scripts/src/release.sh <platform> [--bin-dir DIR] [--out DIR] [--skip-checks]
#
#   <platform>   linux-x64 | linux-arm64 | linux-armhf | linux-i686 | macos-x64 | macos-arm64 |
#                windows-x64 | windows-i686, optionally with the suffix -debug (unoptimised build with
#                symbols) or -experimental (redb storage engine), for example linux-x64-experimental
#   --bin-dir    where the four binaries are (default: target/release; for a cross build use
#                target/<triple>/release)
#   --out        where the archive is written (default: dist)
#   --skip-checks  do not check the version and the release note (see below)
#
# Example (Linux, after "cargo build --release --locked --bins"):
#   scripts/src/release.sh linux-x64
#
# Before it packs anything it checks that the version is the same in every file
# (scripts/src/bump-version.py --check) and that docs/release-history/release-v<version>.md exists
# and has no "TODO" line left. The archive is reproducible: the same binaries give the same archive
# bytes (SOURCE_DATE_EPOCH, default 1767225600 as in the workflow). It needs GNU tar (on macOS:
# "brew install gnu-tar" and TAR=gtar), gzip and sha256sum or shasum; zip for Windows archives.
# It builds nothing and uploads nothing.

set -eu

fail() {
    echo "error: $*" >&2
    exit 1
}

usage() {
    sed -n '/^# usage:/,/^# Example/p' "$0" | sed -e 's/^# \{0,1\}//' -e '$d' >&2
    exit 2
}

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"

PLATFORM=""
BIN_DIR="target/release"
OUT_DIR="dist"
CHECKS=1

while [ "$#" -gt 0 ]; do
    case "$1" in
        --bin-dir) [ "$#" -ge 2 ] || usage; BIN_DIR="$2"; shift 2 ;;
        --out) [ "$#" -ge 2 ] || usage; OUT_DIR="$2"; shift 2 ;;
        --skip-checks) CHECKS=0; shift ;;
        -h|--help) usage ;;
        -*) echo "unknown option: $1" >&2; usage ;;
        *)
            [ -z "$PLATFORM" ] || usage
            PLATFORM="$1"
            shift
            ;;
    esac
done

[ -n "$PLATFORM" ] || usage

BASE="${PLATFORM%-experimental}"
BASE="${BASE%-debug}"
case "$BASE" in
    linux-x64|linux-arm64|linux-armhf|linux-i686|macos-x64|macos-arm64) EXT=""; ARCHIVE="xepay-$PLATFORM.tar.gz" ;;
    windows-x64|windows-i686) EXT=".exe"; ARCHIVE="xepay-$PLATFORM.zip" ;;
    *) fail "unknown platform '$PLATFORM' (linux-x64, linux-arm64, linux-armhf, linux-i686, macos-x64, macos-arm64, windows-x64, windows-i686; add -debug or -experimental)" ;;
esac

# Relative paths are relative to the repository root, so the script works from any folder.
case "$BIN_DIR" in /*) ;; *) BIN_DIR="$ROOT/$BIN_DIR" ;; esac
case "$OUT_DIR" in /*) ;; *) OUT_DIR="$ROOT/$OUT_DIR" ;; esac

# zip stores local time: a fixed time zone keeps the archive identical on every machine.
export TZ=UTC

EPOCH="${SOURCE_DATE_EPOCH:-1767225600}"
case "$EPOCH" in
    ''|*[!0-9]*) fail "SOURCE_DATE_EPOCH must be a number of seconds" ;;
esac

TAR="${TAR:-tar}"

if [ "$CHECKS" -eq 1 ]; then
    command -v python3 >/dev/null 2>&1 || fail "python3 is needed for the version check (or use --skip-checks)"
    python3 "$HERE/bump-version.py" --root "$ROOT" --check >/dev/null \
        || fail "the version is not the same in every file; run: python3 scripts/src/bump-version.py --check"
    VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
    [ -n "$VERSION" ] || fail "could not read the version from Cargo.toml"
    NOTE="$ROOT/docs/release-history/release-v$VERSION.md"
    [ -f "$NOTE" ] || fail "release note missing: docs/release-history/release-v$VERSION.md"
    if grep -q 'TODO' "$NOTE"; then
        fail "docs/release-history/release-v$VERSION.md still has a TODO line"
    fi
fi

BINARIES="xepay xepayd xepay-miner xepay-genesis"
MISSING=""
for bin in $BINARIES; do
    [ -f "$BIN_DIR/$bin$EXT" ] || MISSING="$MISSING $bin$EXT"
done
[ -z "$MISSING" ] || fail "missing in $BIN_DIR:$MISSING (build first: cargo build --release --locked --bins)"

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1"
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1"
    else
        fail "sha256sum or shasum is needed"
    fi
}

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
PKG="$STAGE/package"
mkdir "$PKG"

for bin in $BINARIES; do
    cp "$BIN_DIR/$bin$EXT" "$PKG/$bin$EXT"
    [ -z "$EXT" ] && chmod 0755 "$PKG/$bin"
done
for doc in README.md LICENSE; do
    if [ -f "$ROOT/$doc" ]; then
        cp "$ROOT/$doc" "$PKG/$doc"
        chmod 0644 "$PKG/$doc"
    else
        echo "warning: $doc not found, it is not in the archive" >&2
    fi
done

find "$PKG" -exec touch -d "@$EPOCH" {} +

mkdir -p "$OUT_DIR"
rm -f "$OUT_DIR/$ARCHIVE" "$OUT_DIR/$ARCHIVE.sha256"

if [ -z "$EXT" ]; then
    # gzip -n: no file name and no time stamp in the gzip header, so the archive is reproducible.
    "$TAR" --sort=name --mtime="@$EPOCH" --owner=0 --group=0 --numeric-owner \
        -cf - -C "$PKG" . | gzip -n -9 > "$OUT_DIR/$ARCHIVE"
else
    command -v zip >/dev/null 2>&1 || fail "zip is needed for the Windows archive"
    (cd "$PKG" && LC_ALL=C zip -X -q -9 "$OUT_DIR/$ARCHIVE" $(LC_ALL=C ls))
fi

(cd "$OUT_DIR" && sha256_of "$ARCHIVE" > "$ARCHIVE.sha256")

echo "built $OUT_DIR/$ARCHIVE"
echo "      $(cat "$OUT_DIR/$ARCHIVE.sha256")"
