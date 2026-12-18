#!/bin/bash
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

# Start, mine, stop and start again, many times, and stop at the first run that does not end
# cleanly. Use it to provoke a crash on purpose instead of waiting for one (see
# docs/CRASH_RECOVERY.md). The step trace is switched on, so after a failure the last lines of
# <datadir>/trace.log name the step where the node died.
#
# usage:
#   scripts/src/xepay-stress-stop.sh <rounds> <mining address>
#   e.g.  scripts/src/xepay-stress-stop.sh 30 XXXPjZe4gqqQE9vuthJeXnGAukYZqNDtsP
#
# Odd rounds mine a few blocks and stop. Even rounds start a long mining run and stop the node
# in the middle of it after 1 to 4 seconds. A round fails when the node exits with a code other
# than 0, prints "overflowed its stack" or "panicked", or does not stop within 60 seconds.
#
# The blocks are mined into the real data directory (a few per round). Back it up first if it
# matters:  cp -a ~/.xepay ~/.xepay.bak
#
# settings (environment):
#   XEPAY_STRESS_DIR     the folder with xepayd and xepay (default: the current folder)
#   XEPAY_STRESS_LOGS    where the node output of every round goes (default: a new folder in /tmp)

set -u

if [ $# -ne 2 ]; then
    echo "usage: $0 <rounds> <mining address>" >&2
    exit 2
fi
rounds="$1"
addr="$2"
case "$rounds" in
    '' | *[!0-9]* | 0)
        echo "stress: the number of rounds must be a positive whole number" >&2
        exit 2
        ;;
esac

dir="${XEPAY_STRESS_DIR:-.}"
node="$dir/xepayd"
cli="$dir/xepay"
for f in "$node" "$cli"; do
    if [ ! -x "$f" ]; then
        echo "stress: $f not found or not executable (set XEPAY_STRESS_DIR)" >&2
        exit 2
    fi
done

logs="${XEPAY_STRESS_LOGS:-$(mktemp -d /tmp/xepay-stress.XXXXXX)}"
mkdir -p "$logs"

# The client always exits with 0, also when the node cannot be reached (see man xepay, EXIT STATUS),
# so a running node is recognised by its answer: getinfo prints its JSON, with "height", to stdout.
node_is_up() {
    "$cli" getinfo 2>/dev/null | grep -q '"height"'
}

if node_is_up; then
    echo "stress: a node is already running; stop it first (xepay stop)" >&2
    exit 2
fi

fail() {
    echo "stress: ROUND $1 FAILED: $2" >&2
    echo "---- last lines of the node output ($logs/node-$1.log)" >&2
    tail -n 15 "$logs/node-$1.log" >&2
    trace="$HOME/.xepay/trace.log"
    if [ -f "$trace" ]; then
        echo "---- last lines of $trace" >&2
        tail -n 15 "$trace" >&2
    fi
    exit 1
}

i=1
while [ "$i" -le "$rounds" ]; do
    log="$logs/node-$i.log"
    XEPAY_TRACE=all "$node" >"$log" 2>&1 &
    pid=$!

    ready=0
    tries=0
    while [ "$tries" -lt 60 ]; do
        if ! kill -0 "$pid" 2>/dev/null; then
            wait "$pid"
            fail "$i" "the node ended while starting (exit code $?)"
        fi
        if node_is_up; then
            ready=1
            break
        fi
        tries=$((tries + 1))
        sleep 1
    done
    if [ "$ready" -ne 1 ]; then
        kill "$pid" 2>/dev/null
        fail "$i" "the node was not ready after 60 seconds"
    fi

    mpid=""
    if [ $((i % 2)) -eq 1 ]; then
        "$cli" generatetoaddress 3 "$addr" >/dev/null 2>&1
        mode="mine 3 blocks, then stop"
    else
        "$cli" generatetoaddress 100000 "$addr" >/dev/null 2>&1 &
        mpid=$!
        sleep $((RANDOM % 4 + 1))
        mode="stop in the middle of mining"
    fi

    "$cli" stop >/dev/null 2>&1

    waited=0
    while kill -0 "$pid" 2>/dev/null; do
        if [ "$waited" -ge 60 ]; then
            kill -9 "$pid" 2>/dev/null
            fail "$i" "the node did not stop within 60 seconds"
        fi
        waited=$((waited + 1))
        sleep 1
    done
    wait "$pid"
    code=$?
    if [ -n "$mpid" ]; then
        wait "$mpid" 2>/dev/null
    fi

    if [ "$code" -ne 0 ]; then
        fail "$i" "exit code $code ($mode)"
    fi
    if grep -q "overflowed its stack\|panicked" "$log"; then
        fail "$i" "the output reports a crash ($mode)"
    fi

    echo "stress: round $i of $rounds ok ($mode)"
    i=$((i + 1))
done

echo "stress: $rounds rounds without a crash (logs in $logs)"
