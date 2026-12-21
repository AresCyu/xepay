# ASERT difficulty rule (implemented, not active)

Status: **implemented and tested, NOT ACTIVE on any network.** `MAIN_ASERT` and `TEST_ASERT` in
`consensus/src/asert.rs` are `None`, so every network keeps the height-based window rule
(`docs/CONSENSUS.md`, "Difficulty"). No block, header, hash or genesis value changes with this code. Turning it on is a
consensus change with an activation height: see section 6. Nothing was compiled or run by the author of this change
(rules of `AGENTS.md`): the Rust tests are prepared and must be run by the maintainer (section 8).

This is option "D" of `docs/EDA_PROPOSAL.md`. It answers the finding of `docs/DIFFICULTY_AUDIT.md`: with a window of
2,400 blocks the chain needs about 20 hours after the hashrate falls to 50 %, about 50 hours after a fall to 20 %, and
more than 5 days after a fall to 10 %.

## 1. The rule

The anchor is the block just before the activation height (`activation - 1`). It is read from the chain, so the
release does not have to know a block that does not exist yet. For the block that follows the tip:

```
time_diff   = tip.timestamp - anchor.timestamp          (seconds)
height_diff = tip.height    - anchor.height
x           = floor((time_diff - spacing * height_diff) * 65536 / half_life)
target      = anchor_target * 2^(x / 65536)             clamped to 1 .. pow_limit
```

* `spacing` is the target block time in force (15 s, `target_spacing_at`).
* `half_life` is 3,600 s (240 blocks). Every hour of delay doubles the target, every hour of surplus halves it.
* The first ASERT block (the parent is the anchor) has `x = 0` and carries the anchor's own `nbits`.
* The result depends on the anchor and on the tip's height and timestamp only. Every node, every side branch and every
  restart computes the same value, and rounding does not accumulate from block to block.
* Integer arithmetic only: `2^(x/65536)` uses a fixed-point cubic approximation of `2^f` for the fraction (error below
  0.013 %), and a 320-bit integer holds the product, so nothing can overflow. A zero spacing or half-life returns the
  anchor's `nbits`. Extreme inputs saturate to the limit or to target 1.
* After the activation the window rule is not used: `DIFFICULTY_ADJUST_INTERVAL` no longer matters for blocks at or
  above the activation height. The Xephash restart (`XEPHASH_ACTIVATION_*`) stays as it is; the activation must lie
  above it (`validate_params`).

## 2. What it does (model, `scripts/src/asert_ref.py --simulate`)

Expected block times, deterministic model, half-life 3,600 s. "Back" = block time within 25 % of 15 s.

| hashrate left | ASERT: back on schedule | window rule (2,400 blocks) |
|---|---|---|
| 50 % | block 318, 2.0 hours | 20 hours |
| 25 % | block 458, 3.6 hours | 40 hours |
| 20 % | block 480, 4.0 hours | 50 hours |
| 10 % | block 520, 5.2 hours | 125 hours (5.2 days) |
| 5 % | block 539, 6.2 hours | 250 hours |
| 1 % | block 552, 8.6 hours | 1,328 hours |

(Run the script for the exact figures; they are a model of the expected values, not of the random spread of real
block times.) For a rise of the hashrate to 5 times the difficulty follows within about 900 blocks and settles at
the new level without overshoot (`tests/src/integration/asert_test.rs`).

## 3. Manipulation of timestamps

A miner may stamp a block up to 600 s ahead of its clock (`E050`). Because only the tip's timestamp enters, one such
block eases the next target by `2^(600/3600)`, about 12 %; the effect is not cumulative, because the next block cannot
be earlier than its parent, and it disappears when real time catches up. Going back in time is impossible (`E032`).
A long-run advance of the schedule needs real hashrate: the average block time over any long stretch is fixed by the
clock. The window rule used median time past at both ends of a window; ASERT has no window, so the reasoning above
replaces it. A median-time-past rule remains a separate consensus change (`docs/TIMESTAMP_AUDIT.md`).

## 4. Where it is wired in (all inactive paths)

| Path | Change |
|---|---|
| `Blockchain::nbits_after_view_anchored` | new function; `nbits_after_view` calls it without an `nbits` view. When `asert::active_after(tip)` it returns `asert::nbits_from_view`. |
| `adjust_difficulty`, `validate_chain` (`expected_next`), `branch_nbits_after` (side branch) | pass a view of the `nbits` of the branch, so the anchor is read from the branch itself. |
| `rules::nbits_may_change_after` | true once ASERT is active (every block may change it). |
| `rule_header_nbits_path` (headers) | first ASERT block: exact. Later headers: bound `asert::header_nbits_ok_in`. |
| `rules::validate_schedule` | also calls `asert::validate_params`. |
| `rule_block_nbits`, `rule_block_nbits` side-branch check (`E033`, `E902`) | unchanged: they compare with the value above, so they become exact. |

The header-only check cannot be exact after the first ASERT block, because a header does not carry the anchor. It
refuses a target that is harder than the parent's by more than two blocks of schedule (`2^(-2*spacing/half_life)`),
zero, or above the limit. An easing as large as the timestamp gap before the parent is legal, so it is not bounded.
The exact rule is enforced when the block is checked. A forged header chain with easy `nbits` carries little work and
cannot win on chainwork.

## 5. Risks and limits

* It is a rule change that old nodes do not follow: blocks above the activation height carry `nbits` that the window
  rule refuses. Every node, pool and miner must install the release before the height (`docs/GENESIS_AND_RULES.md`,
  section 4). The chain has holders and miners outside the maintainer's own machines; the activation height must be
  announced weeks ahead.
* A hashrate that comes and goes in large blocks moves the difficulty by a factor 2 per hour of timestamp lag. If that
  is too fast, a longer half-life (for example 7,200 s) is the one number to change before activation; the model
  script takes it as an argument of the functions.
* Nothing here touches the genesis hash, `consensus_fingerprint_for` or any historical block.
* Because activation is not set, the dispatch in `nbits_after_view_anchored`, the header rule and the side-branch path
  cannot run on a real network today. Their tests use explicit settings (`asert_test.rs`) for the rule and the header
  bound; an end-to-end test of a full chain across an activation needs a setting for the test network and is to be
  added together with the activation.

## 6. How to activate it (not done, needs a decision)

1. Decide the half-life and the activation height `A` (weeks ahead of the tip; `A - 1` is the anchor). Run
   `python3 scripts/src/asert_ref.py --simulate` and the tests of section 8.
2. In `consensus/src/asert.rs` set `TEST_ASERT` first, run a test network across `A`, then set `MAIN_ASERT =
   Some(AsertParams { activation_height: A, half_life_secs: 3_600 })`. Change `asert_is_not_active_on_any_network`
   (`asert_test.rs`) and `test_the_rule_is_registered_and_not_active` (`tests/src/repo/test_asert.py`) in the same
   commit.
3. Update `docs/CONSENSUS.md` (Difficulty), `docs/GENESIS_AND_RULES.md` and publish the announcement (section 7).
4. Release with notes and checksums, ask pools, exchanges and node operators to upgrade, watch the share of upgraded
   nodes (`getpeerinfo` user agent).
5. After `A`, add a checkpoint at a deep block (`docs/CHECKPOINTS.md`).

## 7. Announcement (draft, fill in before use)

> XEPAY CHAIN difficulty rule change at block `<A>`. From block `<A>` the difficulty follows a per-block schedule
> (ASERT, half-life `<H>` seconds) instead of the 2,400-block window. Nodes and miners that do not install release
> `<VERSION>` before block `<A>` will stop at block `<A - 1>`. History, balances and the genesis hash are unchanged.
> Details: `docs/ASERT_DIFFICULTY.md`.

## 8. Tests

* `tests/src/integration/asert_test.rs`: 11 known-answer vectors, on-schedule invariance, doubling and halving,
  monotonic, limits (target 1 and the proof-of-work limit), timestamp push, view and header-bound checks, 80 % loss and
  5-fold gain simulations. Run: `cargo test --features skip-pow --release --test integration asert`.
* `consensus/src/asert.rs` unit tests (limb arithmetic, extreme inputs): `cargo test --features skip-pow --release --lib asert`.
* `tests/src/repo/test_asert.py`: the vectors of the Rust test are exactly the ones of `scripts/src/asert_ref.py`
  (an independent Python implementation of the same integer arithmetic), the rule is inactive, integer-only, wired in
  every path.
