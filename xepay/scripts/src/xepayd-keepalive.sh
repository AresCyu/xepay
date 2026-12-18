#!/bin/bash
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

# Start xepayd and start it again if it stops with an error (a crash, a kill, "stack overflow",
# an abort). A clean stop (exit code 0: `xepay stop`, Ctrl+C, SIGTERM) ends this script too.
# The node repairs its state at every start (see docs/CRASH_RECOVERY.md), so a restart is safe.
#
# usage:
#   scripts/src/xepayd-keepalive.sh [xepayd options]      e.g.  scripts/src/xepayd-keepalive.sh -datadir=/data
#
# Do not pass -daemon: the node would go to the background and this script could not watch it.
# Use systemd (contrib/systemd/xepayd.service) on a server; this script is for a plain terminal or screen.
#
# settings (environment):
#   XEPAY_KEEPALIVE_BIN            the node binary (default: xepayd next to this script's repository, else in PATH)
#   XEPAY_KEEPALIVE_MIN_DELAY      seconds before the first restart (default 5)
#   XEPAY_KEEPALIVE_MAX_DELAY      the delay doubles up to this many seconds (default 60)
#   XEPAY_KEEPALIVE_STABLE_SECS    a run this long resets the delay (default 600)
#   XEPAY_KEEPALIVE_MAX_RESTARTS   give up after this many restarts in a row (default 0 = never)

set -u

for arg in "$@"; do
    case "$arg" in
        -daemon | --daemon)
            echo "keepalive: do not pass $arg; the node must stay in the foreground so that it can be watched" >&2
            exit 2
            ;;
    esac
done

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
bin="${XEPAY_KEEPALIVE_BIN:-}"
if [ -z "$bin" ]; then
    if [ -x "$here/../../target/release/xepayd" ]; then
        bin="$here/../../target/release/xepayd"
    elif [ -x "$here/../../xepayd" ]; then
        bin="$here/../../xepayd"
    else
        bin="xepayd"
    fi
fi

min_delay="${XEPAY_KEEPALIVE_MIN_DELAY:-5}"
max_delay="${XEPAY_KEEPALIVE_MAX_DELAY:-60}"
stable_secs="${XEPAY_KEEPALIVE_STABLE_SECS:-600}"
max_restarts="${XEPAY_KEEPALIVE_MAX_RESTARTS:-0}"

child=0
stopping=0
stop() {
    stopping=1
    if [ "$child" -ne 0 ]; then
        kill -TERM "$child" 2>/dev/null
    fi
}
trap stop TERM INT

delay="$min_delay"
restarts=0
while true; do
    started=$SECONDS
    "$bin" "$@" &
    child=$!
    wait "$child"
    code=$?
    if [ "$stopping" -eq 1 ]; then
        # We were asked to stop: wait until the node has saved and exited, then end.
        while kill -0 "$child" 2>/dev/null; do
            wait "$child" 2>/dev/null
            sleep 0.2
        done
        exit 0
    fi
    child=0

    if [ "$code" -eq 0 ]; then
        echo "keepalive: the node stopped cleanly"
        exit 0
    fi

    ran=$((SECONDS - started))
    if [ "$ran" -ge "$stable_secs" ]; then
        delay="$min_delay"
        restarts=0
    fi
    restarts=$((restarts + 1))
    echo "keepalive: the node stopped with exit code $code after ${ran}s (restart $restarts)" >&2
    if [ "$max_restarts" -gt 0 ] && [ "$restarts" -gt "$max_restarts" ]; then
        echo "keepalive: giving up after $max_restarts restarts in a row" >&2
        exit "$code"
    fi

    echo "keepalive: starting again in ${delay}s" >&2
    sleep "$delay" &
    child=$!
    wait "$child"
    child=0
    if [ "$stopping" -eq 1 ]; then
        exit 0
    fi
    delay=$((delay * 2))
    if [ "$delay" -gt "$max_delay" ]; then
        delay="$max_delay"
    fi
done
