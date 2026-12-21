#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Reference model of the ASERT difficulty rule (`consensus/src/asert.rs`).

ASERT is NOT active on any network: the anchor constants in
`consensus/src/asert.rs` are `None`. This script is an independent, pure
Python (standard library only) implementation of the same integer arithmetic.
It has three jobs:

1. produce the known-answer vectors that `tests/src/integration/asert_test.rs`
   must contain (`--print-rust`; `tests/src/repo/test_asert.py` checks that the
   Rust file holds exactly these lines);
2. simulate a loss of hashrate under ASERT and under the running height-based
   window rule (`--simulate`), to put numbers on docs/ASERT_DIFFICULTY.md;
3. check itself (`--check`).

The anchor is the block just before the activation height (read from the chain,
so a release does not have to know it). For the block that follows the tip,

    time_diff   = tip.timestamp - anchor.timestamp                (seconds)
    height_diff = tip.height    - anchor.height
    x           = floor((time_diff - spacing * height_diff) * 65536 / half_life)
    target      = anchor_target * 2^(x / 65536)      (cubic approximation of 2^frac)
    clamped to 1 .. pow_limit, then compacted to `nbits`.

A chain that runs exactly on schedule keeps the target; every `half_life`
seconds of delay double it, every `half_life` seconds of surplus halve it.
"""
import argparse
import sys

SPACING = 15
HALF_LIFE = 3600
POW_LIMIT = int("00000fff" + "ff" * 28, 16)  # POW_LIMIT_MAIN
LIMIT320 = 1 << 320


def nbits_to_target(nbits):
    """Mirror of `pow::nbits_to_target`."""
    exponent = nbits >> 24
    mantissa = nbits & 0x007FFFFF
    if nbits & 0x00800000:
        return 0
    if exponent <= 3:
        return mantissa >> (8 * (3 - exponent))
    if exponent > 32:
        return 0
    return mantissa << (8 * (exponent - 3))


def target_to_nbits(target):
    """Mirror of `target_to_nbits` in chain/src/blockchain.rs (truncating)."""
    if target == 0:
        raise ValueError("zero target")
    raw = target.to_bytes(32, "big")
    i = 0
    while i < 32 and raw[i] == 0:
        i += 1
    size = 32 - i
    mantissa = raw[i] << 16
    if i + 1 < 32:
        mantissa |= raw[i + 1] << 8
    if i + 2 < 32:
        mantissa |= raw[i + 2]
    if mantissa & 0x00800000:
        mantissa >>= 8
        size += 1
    return (size << 24) | (mantissa & 0x007FFFFF)


def next_target(anchor_target, time_diff, height_diff, spacing=SPACING, half_life=HALF_LIFE, limit=POW_LIMIT):
    """Mirror of `asert::next_target`."""
    delta = time_diff - spacing * height_diff
    x = (delta * 65536) // half_life  # floor, like div_euclid with a positive divisor
    shifts = x >> 16
    frac = x & 0xFFFF
    cubic = (195766423245049 * frac + 971821376 * frac * frac + 5127 * frac * frac * frac + (1 << 47)) >> 48
    factor = 65536 + cubic
    prod = anchor_target * factor
    net = max(-1000, min(1000, shifts - 16))
    if net >= 0:
        out = prod << net
    else:
        out = prod >> (-net)
    if out >= (1 << 256):
        out = limit
    if out > limit:
        out = limit
    if out == 0:
        out = 1
    return out


def nbits_after(anchor_nbits, anchor_ts, anchor_h, tip_ts, tip_h, spacing=SPACING, half_life=HALF_LIFE, limit=POW_LIMIT):
    t = next_target(nbits_to_target(anchor_nbits), tip_ts - anchor_ts, tip_h - anchor_h, spacing, half_life, limit)
    return target_to_nbits(t)


# ---------------------------------------------------------------------------
# Known-answer vectors. (name, anchor_nbits, time_diff, height_diff)
# ---------------------------------------------------------------------------
VECTORS = [
    ("on_schedule", 0x1D00FFFF, 15 * 100, 100),
    ("one_half_life_late", 0x1D00FFFF, 15 * 100 + 3600, 100),
    ("one_half_life_early", 0x1D00FFFF, 15 * 100 - 3600, 100),
    ("two_half_lives_late", 0x1D00FFFF, 15 * 240 + 7200, 240),
    ("half_of_a_half_life_late", 0x1D00FFFF, 15 * 50 + 1800, 50),
    ("quarter_of_a_half_life_early", 0x1D00FFFF, 15 * 50 - 900, 50),
    ("fraction_cubic_term", 0x1C0A1234, 15 * 7 + 1234, 7),
    ("very_late_hits_the_limit", 0x1D00FFFF, 15 * 10 + 400 * 3600, 10),
    ("very_early_hits_the_floor", 0x1D00FFFF, 0, 400 * 240),
    ("easy_anchor_cannot_pass_the_limit", 0x1E0FFFFF, 15 * 10 + 3600, 10),
    ("first_block_after_anchor", 0x1D123456, 0, 0),
]


def vector_rows():
    rows = []
    for name, anchor_nbits, time_diff, height_diff in VECTORS:
        n = target_to_nbits(next_target(nbits_to_target(anchor_nbits), time_diff, height_diff))
        rows.append((name, anchor_nbits, time_diff, height_diff, n))
    return rows


def rust_lines():
    out = []
    for name, anchor_nbits, time_diff, height_diff, n in vector_rows():
        out.append('    ("%s", 0x%08x, %d, %d, 0x%08x),' % (name, anchor_nbits, time_diff, height_diff, n))
    return out


# ---------------------------------------------------------------------------
# Simulation of a loss of hashrate
# ---------------------------------------------------------------------------
def simulate_asert(share, blocks, half_life=HALF_LIFE):
    """Expected (deterministic) block times after the hashrate falls to `share`.

    D is the difficulty relative to the anchor (1.0 = the anchor target at the
    full hashrate gives one block per SPACING). The next block takes
    SPACING * D / share seconds on average; D follows from the timestamp lag.
    """
    t = 0.0
    out = []
    for h in range(1, blocks + 1):
        lag = t - SPACING * (h - 1)
        d = 2.0 ** (-lag / half_life)
        dt = SPACING * d / share
        t += dt
        out.append((h, t, dt, d))
    return out


def first_block_back_on_schedule(share, tolerance=1.25, half_life=HALF_LIFE, limit=200000):
    t = 0.0
    for h in range(1, limit):
        lag = t - SPACING * (h - 1)
        d = 2.0 ** (-lag / half_life)
        dt = SPACING * d / share
        t += dt
        if dt <= SPACING * tolerance:
            return h, t
    return None


def simulate_window(share, interval=2400, lo=0.25, hi=4.0, tolerance=1.25):
    """The running rule (see difficulty_sim.py): hours until blocks are back."""
    timespan = interval * SPACING
    d = 1.0
    total = 0.0
    for _ in range(200):
        block_s = SPACING * d / share
        if block_s <= SPACING * tolerance:
            break
        window_s = interval * block_s
        total += window_s
        d = d / min(max(window_s / timespan, lo), hi)
    return total / 3600.0


def check():
    problems = []
    rows = {r[0]: r for r in vector_rows()}
    # On schedule: the target does not move (to the compact precision).
    if rows["on_schedule"][4] != 0x1D00FFFF:
        problems.append("on_schedule moved")
    if rows["first_block_after_anchor"][4] != 0x1D123456:
        problems.append("first block after the anchor must keep the anchor nbits")
    # One half-life late doubles the target, one early halves it.
    a = nbits_to_target(0x1D00FFFF)
    late = next_target(a, 15 * 100 + 3600, 100)
    early = next_target(a, 15 * 100 - 3600, 100)
    if abs(late - 2 * a) > a // 4000 or abs(early - a // 2) > a // 4000:
        problems.append("one half-life must double or halve the target")
    if rows["very_late_hits_the_limit"][4] != target_to_nbits(POW_LIMIT):
        problems.append("a huge delay must stop at the proof-of-work limit")
    if nbits_to_target(rows["very_early_hits_the_floor"][4]) != 1:
        problems.append("a huge surplus must stop at target 1")
    if rows["easy_anchor_cannot_pass_the_limit"][4] != target_to_nbits(POW_LIMIT):
        problems.append("an easy anchor must be capped by the limit")
    # Monotone in the delay.
    last = 0
    for k in range(-50, 51):
        t = next_target(a, 15 * 100 + k * 100, 100)
        if t < last:
            problems.append("not monotone at %d" % k)
            break
        last = t
    # The simulation: an 80 % loss is back on schedule far sooner than with the window rule.
    back = first_block_back_on_schedule(0.2)
    if back is None or back[1] > 24 * 3600:
        problems.append("ASERT must recover from an 80% loss within 24 hours")
    if simulate_window(0.2) < 2 * 24:
        problems.append("the window rule model changed (expected more than 2 days for 80%)")
    return problems


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--print-rust", action="store_true", help="print the vector lines for the Rust test")
    ap.add_argument("--simulate", action="store_true", help="print the loss-of-hashrate table")
    ap.add_argument("--check", action="store_true", help="self test")
    args = ap.parse_args(argv)
    if args.print_rust:
        print("\n".join(rust_lines()))
        return 0
    if args.simulate:
        print("share  ASERT: block/time until back on schedule   window rule (2,400 blocks)")
        for share in (0.5, 0.25, 0.2, 0.1, 0.05, 0.01):
            r = first_block_back_on_schedule(share)
            if r is None:
                a = "never"
            else:
                a = "block %d, %.1f h" % (r[0], r[1] / 3600.0)
            print("%4.0f%%  %-40s %.1f h" % (share * 100, a, simulate_window(share)))
        return 0
    problems = check()
    if problems:
        for p in problems:
            print("FAIL:", p)
        return 1
    print("asert_ref: ok (%d vectors)" % len(VECTORS))
    return 0


if __name__ == "__main__":
    sys.exit(main())
