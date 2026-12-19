#!/bin/sh
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

# Container health check: the node answers on its RPC address.
# "xepay" prints "error: ..." but still exits with 0, so the output is checked, not the exit code.

out=$(xepay getblockcount 2>&1)
case "$out" in
    ''|*error*) exit 1 ;;
esac
exit 0
