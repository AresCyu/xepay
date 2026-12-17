#!/usr/bin/env bash
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
#
# Build the copy of RocksDB in db/src/rocksdb/ with the CMake options of build.rs and run
# scripts/src/rocksdb-smoke.c against its C API, then damage the database and show the error text.
# No cargo, no network. It takes a long time the first time (about 760 C++ files).
#
# Usage: scripts/src/check-rocksdb-build.sh [build-dir]
# With a build directory that holds an earlier build, only what changed is compiled again.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
build="${1:-$(mktemp -d)}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$build"

# The CMake options are the ones in build.rs.
options="$(sed -n '/^const CMAKE_OPTIONS/,/^];/p' "$root/build.rs" | grep -o '"-D[^"]*"' | tr -d '"')"
# shellcheck disable=SC2086
cmake -S "$root/db/src/rocksdb" -B "$build" $options > "$work/configure.log"
cmake --build "$build" --target rocksdb --parallel "${JOBS:-2}"

test -f "$build/librocksdb.a"
gcc -std=c11 -I "$root/db/src/rocksdb/include" "$root/scripts/src/rocksdb-smoke.c" "$build/librocksdb.a" \
    -lstdc++ -lpthread -ldl -lm -o "$work/smoke"
echo "plain file" > "$work/plain"
"$work/smoke" "$work/db" "$work/plain"

# A database whose table file is damaged must not open or read silently.
table="$(ls "$work"/db/*.sst | head -n 1)"
size="$(stat -c %s "$table")"
dd if=/dev/urandom of="$table" bs=1 seek=$((size / 2)) count=16 conv=notrunc 2>/dev/null
if "$work/smoke" read "$work/db"; then
    echo "FAILED: a damaged table file was read without an error"
    exit 1
fi
echo "rocksdb build check ok"
