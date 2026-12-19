#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Print the state of the node: version, height, peers and the best block.

    python3 getinfo.py [--network main|test|regtest] [--datadir DIR]
"""

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from xepay_rpc import RpcError, XepayRpc  # noqa: E402


def main(argv=None, rpc=None):
    parser = argparse.ArgumentParser(description="Show the state of a XEPAY node.")
    parser.add_argument("--network", choices=["main", "test", "regtest"])
    parser.add_argument("--datadir")
    args = parser.parse_args(argv)
    try:
        rpc = rpc or XepayRpc.from_datadir(network=args.network, datadir=args.datadir)
        print(json.dumps({"info": rpc.getinfo(), "height": rpc.getblockcount(),
                          "best_block": rpc.getbestblockhash(), "connections": rpc.getconnectioncount()}, indent=2))
    except RpcError as error:
        print("error: %s" % error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
