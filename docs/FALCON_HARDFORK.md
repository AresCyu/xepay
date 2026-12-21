# Falcon-512 hard fork guide (`algo_id = 0x02`)

This guide shows where to plug Falcon-512 / FN-DSA into the stand-alone `xepay-core` crate
(`core/src/`) at a future hard fork **without touching balances or the addresses of existing `0x01`
accounts**. The node (`crypto/src/ed25519/`) uses Ed25519 only and is not wired to `xepay-core` yet
(see `core/README.md`); the node needs the same migration in stages when the core is adopted.
File names below are relative to `core/src/`.

## Why existing accounts are not affected

* The state is keyed by the permanent address `[0x01] || xephash(PubKey_0)`.
  The address never depends on a later key or on the witness algorithm.
* Authorization is only `xephash(public_key) == active_auth_hash`. The hash
  does not care which algorithm produced the key, so an account can rotate
  from an Ed25519 key to a Falcon-512 key through an ordinary transaction.
* The signed digest already contains `[algo_id]`, so a signature made for one
  algorithm can never be replayed as another.

## What is already prepared (nothing to change)

| Place | Preparation |
|---|---|
| `scheme.rs` | `ALGO_FALCON_512`, key/signature sizes (897 / 666), `expected_lengths`, KDF input contains `algo_id` |
| `types.rs` `TxWitness` | `public_key` / `signature` use `u16` length prefixes and the decoder accepts up to 2048 bytes |
| `params.rs` | `falcon_activation_height: Option<u64>` and `is_algo_enabled` |
| `consensus.rs` | witness algorithm, exact lengths and address prefixes are checked through `params` and `scheme`, never hard-coded |
| `wallet.rs` | `algo_at(index)` and `schedule_algo_switch(from_index)` |

## Step 1: add the Falcon crate (only at fork time)

Add one Falcon-512 implementation to `core/Cargo.toml`. Before you choose it
check two things: it must verify the signature format you want on chain (the
666-byte figure is the padded format; confirm it against the standard version
you adopt), and it must allow **deterministic key generation from a 32-byte
seed**, because the wallet derives every key from `kdf_seed(..)`.

## Step 2: fill the three hooks in `scheme.rs`

The function names below are placeholders: adapt them to the crate you pick.

```rust
// 1. Verification (consensus path, must never panic).
ALGO_FALCON_512 => verify_falcon_512(public_key, digest, signature),

fn verify_falcon_512(pk: &[u8], digest: &Hash32, sig: &[u8]) -> Result<(), ConsensusError> {
    let vk = falcon::VerifyingKey::from_bytes(pk).map_err(|_| ConsensusError::InvalidPublicKey)?;
    vk.verify(digest, sig).map_err(|_| ConsensusError::InvalidSignature)
}

// 2. Public key derivation (wallet).
ALGO_FALCON_512 => {
    let mut seed = kdf_seed(master_seed, algo_id, index);      // domain separated by algo_id
    let keypair = falcon::KeyPair::from_seed(&seed);           // deterministic keygen
    secure_zero(&mut seed);
    Ok(keypair.public_key_bytes().to_vec())
}

// 3. Signing (wallet).
ALGO_FALCON_512 => {
    let mut seed = kdf_seed(master_seed, algo_id, index);
    let keypair = falcon::KeyPair::from_seed(&seed);
    secure_zero(&mut seed);
    Ok((keypair.public_key_bytes().to_vec(), keypair.sign(digest).to_vec()))
}
```

## Step 3: choose the activation height

In the new release set `falcon_activation_height = Some(H)` in `ConsensusParams`
and ship the node **well before** height `H`. Before `H`, `is_algo_enabled`
returns `false` for `0x02`, so Falcon witnesses and `0x02` addresses are
rejected. From `H` on they are accepted.

## Step 4: migrate an account (no balance or address change)

Do the migration **after** `H` has been reached:

1. Call `wallet.schedule_algo_switch(i + 1)` where `i` is the wallet's current
   key index.
2. Send a normal payment. `create_transaction` signs with Ed25519 key `i` (still
   valid) and commits `next_auth_hash = xephash(FalconPubKey[i + 1])`.
3. The next transaction carries `algo_id = 0x02`, a 897-byte key and a
   666-byte signature, and is verified through the new Falcon hook.

Keep `algo_switch_index` in the wallet file. `sync_key_index` derives every
index with `algo_at(index)`, so a wallet restored without that value cannot
find keys at or above the switch index (it would derive them as Ed25519). A
later improvement can make `sync_key_index` try both algorithms.

## Step 5 (optional): retire Ed25519 in an emergency

If Ed25519 must be switched off, add a second height to `ConsensusParams`
(for example `ed25519_sunset_height: Option<u64>`) and return `false` for
`ALGO_ED25519` in `is_algo_enabled` from that height. Accounts that did not
migrate would then be frozen, so announce this long in advance and give users a
migration window.

## Step 6: size and fee policy

A Falcon-512 transaction is about 1.7 KB (146 bytes of core + 897 + 666 +
prefixes) against about 300 bytes for an Ed25519 transaction of the node. Review `min_fee`,
`max_txs_per_block` and the P2P message limits before activation.

## Tests to add at fork time

* A Falcon transaction before `H` is rejected, after `H` it is accepted.
* An Ed25519 account migrates through the two-step flow and keeps its address,
  balance and nonce.
* Old Ed25519 keys cannot spend after the account rotated to a Falcon key
  (the existing `old_key_cannot_be_used_after_rotation` test, extended).
* A Falcon signature with a flipped bit, and one with a wrong length, are rejected.

## Node side (`consensus/src/sigscheme.rs`)

The sections above are about the stand-alone `xepay-core` crate. The node has its own preparation, in
one small module, so that the migration is a short and reviewable change. **It is preparation only:
Falcon-512 is not active, no validation code calls the module yet, and the node accepts exactly what it
accepted before.**

What is there:

* `SigAlgo` (`Ed25519`, `Falcon512`): the id that goes into the signing hash, the exact public key and
  signature sizes (32 / 64 and 897 / 666), and `from_public_key_len`.
* `FALCON_ACTIVATION_MAIN`, `_TEST`, `_REGTEST`: all `None`.
* `FALCON_VERIFIER_BUILT_IN = false` and `validate_params()` (called by `rules::validate_schedule`): an
  activation height is **refused** while no verifier is compiled in, and must lie above the Xephash
  activation. So a release cannot announce a height that its own code cannot honour.
* `check_witness(public_key_len, signature_len, height, network)`: the check a validation hook will
  call: the key length picks the scheme, the signature must have that scheme's exact size, and the
  scheme must be active at `height`.

### Why no new transaction field is needed

The signing hash already contains the algorithm id, and every transaction carries its public key, whose
length belongs to one scheme only. The address and the `auth_hash` do not depend on the scheme. So an
account changes scheme through an ordinary transaction: it signs with its Ed25519 key and announces
`next_auth_hash = hash(FalconPubKey)`; the next transaction carries the Falcon key and signature. Same
address, same balance, same nonce, and no change to the transaction encoding.

### What the migration changes in the node (checklist, in this order)

1. **Dependency.** Add one reviewed Falcon-512 implementation (`Cargo.toml`, `deny.toml`, vendored under
   `crypto/src/` like the dalek crates, `docs/VENDORING.md`). It must verify the 666-byte padded format
   and derive keys deterministically from a 32-byte seed.
2. **Verifier.** Add `falcon` next to `crypto/src/ed25519/verify.rs` (never panics on bad input) and set
   `FALCON_VERIFIER_BUILT_IN = true`.
3. **Signing hash.** `chain/src/types/transaction.rs` (`signing_hash`) passes `ALGO_ED25519` today; it
   must pass the id of the scheme of the key. For Ed25519 the bytes are identical, so no existing
   signature or txid changes. Add a known-answer vector for a Falcon transaction to `test-vectors/`.
4. **Validation hook.** `rule_signature_with` (`chain/src/validation.rs`): call `check_witness` with the
   height of the block, then verify with the scheme it returns. The mempool path needs the height of the
   next block.
5. **Sizes.** The genesis fingerprint keeps the Ed25519 sizes on purpose (they are genesis parameters and
   must not change). Check: the transaction size counted in `blockchain.rs` (mempool bytes), the P2P
   message limits, `MAX_TX_PER_BLOCK` against the block size (a Falcon transaction is about 1.7 KB, an
   Ed25519 one about 0.3 KB), `min_fee` per byte, and the wallet file filter in `wallet/src/file.rs`
   (it accepts 64 hex characters only).
6. **Wallet.** Keep the index where the scheme switches (`algo_switch_index`, like in `core/`), and make
   key recovery try both schemes so that a wallet restored without that value still finds its keys.
7. **Activation.** Set `FALCON_ACTIVATION_TEST` first, run a test network through the migration, then
   announce the mainnet height in `docs/SOFT_FORK_ANNOUNCEMENT.md` and update `docs/CONSENSUS.md` and
   `docs/GENESIS_AND_RULES.md`. This is a rule change: it needs the approval that `AGENTS.md` asks for,
   and the release must be out well before the height.

Until step 7 nothing of this reaches consensus. The Python test `tests/src/repo/test_falcon_ready.py`
keeps the module and this guide in step, and checks that every activation height is `None`.
