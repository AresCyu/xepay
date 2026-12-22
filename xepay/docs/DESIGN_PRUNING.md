# Design: block pruning and snapshot sync without old blocks

Status: **design only, not implemented.** The first step (verifiable snapshots and fast state
restore) exists: see `docs/SNAPSHOTS.md`. What is left needs a refactor that has to be approved.

## What already exists

* Undo data is pruned after `rules::UNDO_RETENTION` blocks (`storage/src/accounts/state.rs`).
* From `STATE_ROOT_ACTIVATION_MAIN` every block header commits to the account trie root.
* Snapshots can be written, verified and loaded (`docs/SNAPSHOTS.md`).

## Why block pruning and true snapshot sync are not done

`Blockchain.chain` is a `Vec<Block>` and the code assumes that the index is the height. There are
about 19 places that index `.chain[...]` and about 48 that scan it (`len`, `iter`, `last`, `get`);
`circulating_supply()` folds over all blocks. If old blocks are absent, every one of these places
must learn an offset (the first stored height) or a separate in-memory header index. A wrong offset
is a consensus-relevant bug (wrong supply, wrong difficulty window, wrong reorg point), so this is
not a change to make blind.

Also:

1. `load_chain` refuses a gap in the block store on purpose. Pruning needs the rule "blocks below
   height P are absent by design", with `P` written in the store and checked.
2. A pruned node cannot serve old blocks. It must say so in its handshake (a service bit) and peers
   must not ban it for it.
3. Supply and the total work must come from stored values at the snapshot height, not from a fold.

## Proposal (needs approval)

1. Introduce a `ChainStore` type that owns the offset and gives `block_at(height)`, `tip()`,
   `iter_from(height)`; move the 19 + 48 sites to it, with the tests that already exist as the net.
2. Write `P`, the supply and the total work in the store marker; relax the continuity check only
   below `P`.
3. `-prune=<N>` keeps the last `N` blocks (N at least `UNDO_RETENTION` plus a margin).
4. Snapshot sync: download a snapshot at or below a checkpoint (`docs/CHECKPOINTS.md`), verify it
   against the header's state root, then download the blocks above it. The trust model is the
   checkpoint, exactly as for the header chain today.

## Needed from the maintainer

* Approval of the `ChainStore` refactor (step 1).
* A decision on the checkpoint height that a snapshot may start from.
