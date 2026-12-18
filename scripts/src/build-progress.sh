#!/usr/bin/env bash
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
#
# Print the progress of the RocksDB build while cargo runs it: the percentage that CMake writes to the
# log of build.rs, the time spent, and a guess of the time left. `make build` runs it for you.
#
# Usage: scripts/src/build-progress.sh <path of rocksdb-build.log> [seconds between lines]
# It runs until it is killed. Nothing is printed while the library is cached (no log is written).
set -u

log="${1:?usage: build-progress.sh <rocksdb-build.log> [seconds]}"
every="${2:-20}"
started=""
last=""

while true; do
    if [ -f "$log" ]; then
        percent="$(grep -o '^\[ *[0-9]\{1,3\}%\]' "$log" 2>/dev/null | tail -n 1 | tr -dc '0-9')"
        if [ -n "$percent" ]; then
            now="$(date +%s)"
            [ -n "$started" ] || started="$now"
            spent=$((now - started))
            line="[rocksdb] ${percent}%  elapsed $((spent / 60))m$((spent % 60))s"
            if [ "$percent" -ge 3 ] && [ "$percent" -lt 100 ]; then
                left=$((spent * (100 - percent) / percent))
                line="$line  about $((left / 60))m left"
            fi
            if [ "$line" != "$last" ]; then
                echo "$line" >&2
                last="$line"
            fi
            [ "$percent" -ge 100 ] && exit 0
        fi
    fi
    sleep "$every"
done
