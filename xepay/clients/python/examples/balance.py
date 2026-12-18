#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Print the balance of an address (or of the whole wallet) in XEPC and in Aldian.

    python3 balance.py [ADDRESS] [--network main|test|regtest] [--datadir DIR]
"""

import argparse
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from xepay_rpc import RpcError, XepayRpc, format_xepc  # noqa: E402


def main(argv=None, rpc=None):
    parser = argparse.ArgumentParser(description="Balance of an address or of the wallet.")
    parser.add_argument("address", nargs="?")
    parser.add_argument("--network", choices=["main", "test", "regtest"])
    parser.add_argument("--datadir")
    args = parser.parse_args(argv)
    try:
        rpc = rpc or XepayRpc.from_datadir(network=args.network, datadir=args.datadir)
        total = rpc.balance_ald(args.address)
        print("%s XEPC (%d ALD)" % (format_xepc(total), total))
        if args.address:
            spendable = rpc.balance_ald(args.address, mature=True)
            print("spendable now: %s XEPC" % format_xepc(spendable))
    except RpcError as error:
        print("error: %s" % error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
