#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Model of the XEPAY difficulty retarget under a loss of hashrate.

This is a MODEL of the rule in `Blockchain::nbits_after_view` and
`compute_retarget` (height based, 2,400 block windows, 15 s blocks, change per
window limited to 0.25x .. 4x). It does not read the chain and it changes
nothing. It exists to put numbers on the sentence in docs/CONSENSUS.md ("if the
hashrate falls by much more than 4x the chain can slow down to a crawl until a
window is finished").

Model: the difficulty D is the multiple of the work that gives one block per
15 s at the full hashrate (D = 1: on schedule). With a share `h` of the full
hashrate, a block takes 15 * D / h seconds on average. A window of `interval`
blocks therefore takes interval * 15 * D / h seconds; the retarget multiplies
the target by window_time / timespan, clamped to `clamp_lo` .. `clamp_hi`, so
D is divided by that factor. The loss happens right after a retarget (the worst
case: a whole window is mined at the old difficulty first).

Run:   python3 scripts/src/difficulty_sim.py            # the table of docs
       python3 scripts/src/difficulty_sim.py --check    # self test (used by tests/src/repo)
"""
import argparse
import sys

SPACING = 15
INTERVAL = 2400
CLAMP_LO = 0.25
CLAMP_HI = 4.0


def windows_until_recovered(h, interval=INTERVAL, lo=CLAMP_LO, hi=CLAMP_HI, tolerance=1.25, limit=200):
    """Windows and hours until blocks come again every <= 15 s * tolerance.

    Returns (list of (window_hours, block_seconds) per window, total_hours).
    """
    timespan = interval * SPACING
    d = 1.0
    rows = []
    total = 0.0
    for _ in range(limit):
        block_s = SPACING * d / h
        if block_s <= SPACING * tolerance:
            break
        window_s = interval * block_s
        rows.append((window_s / 3600.0, block_s))
        total += window_s
        factor = min(max(window_s / timespan, lo), hi)
        d = d / factor
    return rows, total / 3600.0


def pause_effect(pause_hours, interval=INTERVAL, hi=CLAMP_HI):
    """Easing of the next window after a stop of `pause_hours` inside a window
    whose blocks otherwise came on schedule (the miners come back at once)."""
    timespan = interval * SPACING
    window_s = timespan + pause_hours * 3600.0
    ratio = int(window_s * 256 / timespan)  # the fixed point of the rule
    ratio = min(max(ratio, 64), int(hi * 256))
    return ratio / 256.0


def fmt_h(hours):
    if hours >= 48:
        return "%.1f days" % (hours / 24.0)
    return "%.1f h" % hours


def table(interval):
    print("interval %d blocks (window %s at full speed)" % (interval, fmt_h(interval * SPACING / 3600.0)))
    print("%-14s %-9s %-22s %s" % ("hashrate left", "windows", "first window", "until blocks are back"))
    for share in (0.5, 0.25, 0.10, 0.05, 0.01, 0.001):
        rows, total = windows_until_recovered(share, interval)
        first = rows[0][0] if rows else 0.0
        print("%-14s %-9d %-22s %s" % ("%g%%" % (share * 100), len(rows), fmt_h(first), fmt_h(total)))
    print()


def self_check():
    # On schedule: nothing to recover.
    rows, total = windows_until_recovered(1.0)
    assert rows == [] and total == 0.0
    # 4x less hashrate: one window at 60 s blocks (40 h), then back on schedule.
    rows, total = windows_until_recovered(0.25)
    assert len(rows) == 1 and abs(rows[0][0] - 40.0) < 1e-9, rows
    # 10x less: the first window eases by 4x only, a second one finishes it.
    rows, total = windows_until_recovered(0.10)
    assert len(rows) == 2, rows
    assert abs(rows[0][0] - 100.0) < 1e-9 and abs(rows[1][0] - 25.0) < 1e-9, rows
    # A stop of 10 h inside a window eases the next one by 2x; 24 h by 3.4x; days by 4x.
    assert pause_effect(10) == 2.0
    assert abs(pause_effect(24) - 870 / 256.0) < 1e-12
    assert pause_effect(24 * 5) == 4.0
    # A shorter window recovers faster.
    _, slow = windows_until_recovered(0.01, 2400)
    _, fast = windows_until_recovered(0.01, 240)
    assert fast < slow
    print("difficulty_sim: self check passed")


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true", help="run the self test and exit")
    ap.add_argument("--interval", type=int, action="append", help="window size in blocks (repeatable)")
    args = ap.parse_args(argv)
    if args.check:
        self_check()
        return 0
    print("Loss of hashrate right after a retarget (rule as implemented: 0.25x..4x per window)\n")
    for interval in args.interval or [INTERVAL]:
        table(interval)
    print("Stop of all miners inside one window, then full return:")
    for hours in (10, 24, 72, 120):
        print("  %3d h stop -> next window eased by %.2fx (limit 4x)" % (hours, pause_effect(hours)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
