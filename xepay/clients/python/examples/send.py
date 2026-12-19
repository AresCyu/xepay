#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Send coins. Nothing is sent unless --yes is given: without it the script only shows what it would do.

    python3 send.py AMOUNT ADDRESS [--from ADDRESS] [--fee ALD] [--yes] [--network ...] [--datadir DIR]

AMOUNT is in XEPC, for example 1.5 (at most 8 decimals). --fee is in Aldian, a whole number.
The wallet must be unlocked on the node (xepay walletpassphrase) if it is encrypted.
"""

import argparse
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from xepay_rpc import RpcError, XepayRpc, format_xepc, parse_xepc  # noqa: E402


def main(argv=None, rpc=None):
    parser = argparse.ArgumentParser(description="Send coins (shows a preview unless --yes).")
    parser.add_argument("amount")
    parser.add_argument("address")
    parser.add_argument("--from", dest="from_address")
    parser.add_argument("--fee", type=int, help="fee in Aldian")
    parser.add_argument("--yes", action="store_true", help="really send")
    parser.add_argument("--network", choices=["main", "test", "regtest"])
    parser.add_argument("--datadir")
    args = parser.parse_args(argv)
    try:
        amount = parse_xepc(args.amount)
    except ValueError as error:
        print("error: %s" % error, file=sys.stderr)
        return 2
    if amount == 0:
        print("error: the amount must be more than zero", file=sys.stderr)
        return 2
    if args.fee is not None and args.fee < 1:
        print("error: the fee must be at least 1 Aldian", file=sys.stderr)
        return 2
    print("send %s XEPC to %s%s" % (format_xepc(amount), args.address,
                                    " with a fee of %d ALD" % args.fee if args.fee else ""))
    if not args.yes:
        print("preview only: add --yes to send")
        return 0
    try:
        rpc = rpc or XepayRpc.from_datadir(network=args.network, datadir=args.datadir)
        print(rpc.send_to_address(format_xepc(amount), args.address, args.from_address, args.fee))
    except RpcError as error:
        print("error: %s" % error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
