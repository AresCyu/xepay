#!/usr/bin/env bash
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
#
# Copy the source of every crates.io dependency into vendor/ and tell cargo to build from there,
# so that a build downloads nothing (docs/VENDORING.md). Needs the network once, for the copy.
#
#   scripts/src/vendor.sh            copy the sources, write the cargo configuration
#   scripts/src/vendor.sh --check    only say whether vendor/ and the configuration are in place
#
# The versions are the ones in Cargo.lock; nothing is updated. The packages that are already in
# the repository as path dependencies (db/src/...) are not copied again.
set -eu

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
config=".cargo/config.toml"
begin="# >>> vendored sources (scripts/src/vendor.sh) >>>"
end="# <<< vendored sources <<<"

have_config() { grep -qF "$begin" "$config" 2>/dev/null; }

if [ "${1:-}" = "--check" ]; then
    if [ -d vendor ] && have_config; then
        echo "vendor/ and the cargo configuration are in place"
        exit 0
    fi
    echo "vendor/ is not set up; run: make vendor" >&2
    exit 1
fi

command -v cargo >/dev/null 2>&1 || { echo "cargo is not installed" >&2; exit 1; }

# Take the configuration out first: while it points at an empty vendor/ cargo cannot read the
# registry it needs to copy from.
if have_config; then
    python3 - "$config" "$begin" "$end" <<'PY'
import sys
path, begin, end = sys.argv[1:4]
text = open(path, encoding="utf-8").read()
a = text.index(begin)
b = text.index(end) + len(end)
open(path, "w", encoding="utf-8").write(text[:a].rstrip("\n") + "\n" + text[b:].lstrip("\n"))
PY
fi

rm -rf vendor
cargo vendor --versioned-dirs vendor >/dev/null

{
    echo
    echo "$begin"
    echo "[source.crates-io]"
    echo 'replace-with = "vendored-sources"'
    echo
    echo "[source.vendored-sources]"
    echo 'directory = "vendor"'
    echo "$end"
} >> "$config"

count="$(find vendor -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d ' ')"
echo "vendor/: $count crates copied, $config points cargo at them"
echo "Build without the network:  cargo build --release --offline"
