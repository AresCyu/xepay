# Design: state pruning and snapshots

Status: **design only, not implemented.** The one part that already exists is described first.

## What already exists

* **Undo data is pruned.** The data that is needed to undo a block (for a reorganization) is kept for
  `rules::UNDO_RETENTION` blocks and deleted after that (`storage/accounts/state.rs`). So the
  state database does not grow with the number of undo records.
* **The state root.** From height `STATE_ROOT_ACTIVATION_MAIN` (50,000) every block commits to the
  root of the account trie (`storage/accounts/trie.rs`). A copy of the state can therefore be
  checked against a block header without replaying the chain.

## What is not there, and why it was not added in this change

**Pruning the block files.** Other node software has a `-prune` option that deletes old block bodies. Here two things stand in
the way:

1. `load_chain` refuses a gap in the block store (added on purpose: a missing block is a corrupted
   store, and the node halts instead of continuing on a partial chain). Pruning needs a different
   rule: "blocks below height P are absent by design", with `P` written in the store and checked.
2. A node that prunes cannot serve old blocks to a syncing peer. It must say so in its handshake
   (a service bit, like `NODE_NETWORK_LIMITED`), and peers must not ban it for it.

Both are changes to the storage and sync safety checks. They deserve their own review and tests
(restart after pruning, `-reindex` refused, serving a pruned range), not a blind edit.

## Proposal

### Step 1: snapshot export and verify (read-only, no risk to consensus)

* `xepay dumpsnapshot <height> <file>`: write every account (all its fields) of the state at `<height>`, sorted by key, with a header (network, height, block hash,
  state root).
* `xepay verifysnapshot <file>`: rebuild the trie from the file and compare the root with the
  header's state root and with the block header of the running node. Prints OK or the first
  difference. Nothing is changed in the data directory.

This gives operators backups they can verify, and is the base for step 2. It only reads state.

### Step 2: fast start from a snapshot (needs approval)

`-loadsnapshot=<file>`: start from a verified snapshot at a height `H` that is **at or below a
checkpoint** (`docs/CHECKPOINTS.md`), download headers and the blocks above `H`, and (optionally)
verify the history below `H` in the background. The trust model must be written down first: the node
trusts the checkpoint, exactly as it already does for the header chain.

### Step 3: block-file pruning (needs approval)

`-prune=<N>` keeps the last `N` blocks (N at least `UNDO_RETENTION` plus a safety margin), with the
store marker and the service bit above. Incompatible with `-reindex` and with `-txindex`-style
lookups of old transactions.

## What is needed from the maintainer

1. Approval to start with step 1 (it is read-only).
2. A decision on the trust model for step 2 (which checkpoint height is allowed).
3. Approval to relax the block-store continuity check for step 3.
