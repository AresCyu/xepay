#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Print a line every time the node has a new block. Stop with Ctrl-C, or after --count blocks.

    python3 watch_blocks.py [--interval SECONDS] [--count N] [--network ...] [--datadir DIR]

It asks for the block count (a cheap call) and fetches the hash only when the count changed. If the
chain gets shorter (a reorganisation) it says so and keeps watching.
"""

import argparse
import os
import sys
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from xepay_rpc import RpcError, XepayRpc  # noqa: E402


def watch(rpc, interval, count, sleep=time.sleep, out=print):
    """Watch the chain; returns the number of new blocks seen (stops at `count`, if given)."""
    seen = 0
    height = rpc.getblockcount()
    while count is None or seen < count:
        sleep(interval)
        now = rpc.getblockcount()
        if now == height:
            continue
        if now < height:
            out("the chain is shorter now: %d -> %d (reorganisation)" % (height, now))
        else:
            out("height %d  best block %s" % (now, rpc.getbestblockhash()))
            seen += now - height
        height = now
    return seen


def main(argv=None, rpc=None, sleep=time.sleep):
    parser = argparse.ArgumentParser(description="Watch for new blocks.")
    parser.add_argument("--interval", type=float, default=5.0)
    parser.add_argument("--count", type=int)
    parser.add_argument("--network", choices=["main", "test", "regtest"])
    parser.add_argument("--datadir")
    args = parser.parse_args(argv)
    if args.interval <= 0 or (args.count is not None and args.count < 1):
        parser.error("--interval and --count must be positive")
    try:
        rpc = rpc or XepayRpc.from_datadir(network=args.network, datadir=args.datadir)
        watch(rpc, args.interval, args.count, sleep)
    except RpcError as error:
        print("error: %s" % error, file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        return 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
