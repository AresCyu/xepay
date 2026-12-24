// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Signature schemes of the node, and the switch for a future Falcon-512 (`0x02`) migration.
//!
//! PREPARATION ONLY. Nothing here changes what the node accepts today: Ed25519 (`0x01`) is the only
//! scheme, `FALCON_ACTIVATION_*` are `None`, and no validation code calls this module yet. It is the
//! one place that holds what a migration needs to know, so that the day it happens it is a short,
//! reviewable change (`docs/FALCON_HARDFORK.md`, "Node side").
//!
//! How the node tells the schemes apart without a new transaction field: the signing hash already
//! contains the algorithm id (a signature made for one scheme cannot be replayed as another), and the
//! public key carried by every transaction has a length that belongs to exactly one scheme (32 bytes
//! for Ed25519, 897 for Falcon-512). `SigAlgo::from_public_key_len` is that mapping. The account
//! address and its `auth_hash` do not depend on the scheme, so an account rotates from an Ed25519
//! key to a Falcon key through an ordinary transaction (`next_auth_hash` is the hash of the new
//! key), with the same address, balance and nonce.
//!
//! Safety interlock: `FALCON_VERIFIER_BUILT_IN` says whether a Falcon-512 verifier is compiled in.
//! `validate_params` refuses an activation height while it is `false`, so no release can announce a
//! height that its own code cannot honour (every node would reject the first Falcon transaction and
//! fork away from the nodes that have the verifier).

use crate::consensus::spec::Network;

/// Algorithm id of Ed25519 (the same value as `crate::ed25519::ALGO_ED25519`).
pub const ALGO_ID_ED25519: u8 = 0x01;
/// Algorithm id of Falcon-512 (`crate::ed25519::ALGO_FALCON_512`).
pub const ALGO_ID_FALCON_512: u8 = 0x02;

/// Public key size of Falcon-512 in bytes.
pub const FALCON_512_PUBLIC_KEY_SIZE: usize = 897;
/// Signature size of Falcon-512 in bytes (the padded, fixed-size format).
pub const FALCON_512_SIGNATURE_SIZE: usize = 666;

/// Height from which Falcon-512 witnesses are accepted on mainnet. `None`: not active.
pub const FALCON_ACTIVATION_MAIN: Option<u64> = None;
/// Height from which Falcon-512 witnesses are accepted on the test network. `None`: not active.
pub const FALCON_ACTIVATION_TEST: Option<u64> = None;
/// Height from which Falcon-512 witnesses are accepted on regtest. `None`: not active.
pub const FALCON_ACTIVATION_REGTEST: Option<u64> = None;

/// True once a Falcon-512 verifier is compiled into the node. It stays `false` until the Falcon
/// crate is added (a reviewed dependency change, `docs/FALCON_HARDFORK.md` step 1).
pub const FALCON_VERIFIER_BUILT_IN: bool = false;

/// The signature schemes the node knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SigAlgo {
    Ed25519,
    Falcon512,
}

impl SigAlgo {
    /// The id that goes into the signing hash.
    pub fn id(self) -> u8 {
        match self {
            SigAlgo::Ed25519 => ALGO_ID_ED25519,
            SigAlgo::Falcon512 => ALGO_ID_FALCON_512,
        }
    }

    pub fn from_id(id: u8) -> Option<SigAlgo> {
        match id {
            ALGO_ID_ED25519 => Some(SigAlgo::Ed25519),
            ALGO_ID_FALCON_512 => Some(SigAlgo::Falcon512),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SigAlgo::Ed25519 => "ed25519",
            SigAlgo::Falcon512 => "falcon-512",
        }
    }

    /// Exact size of a public key of this scheme.
    pub fn public_key_size(self) -> usize {
        match self {
            SigAlgo::Ed25519 => crate::ed25519::PUBLIC_KEY_SIZE,
            SigAlgo::Falcon512 => FALCON_512_PUBLIC_KEY_SIZE,
        }
    }

    /// Exact size of a signature of this scheme.
    pub fn signature_size(self) -> usize {
        match self {
            SigAlgo::Ed25519 => crate::ed25519::SIGNATURE_SIZE,
            SigAlgo::Falcon512 => FALCON_512_SIGNATURE_SIZE,
        }
    }

    /// The scheme whose public keys have `len` bytes, `None` for any other length.
    pub fn from_public_key_len(len: usize) -> Option<SigAlgo> {
        [SigAlgo::Ed25519, SigAlgo::Falcon512]
            .into_iter()
            .find(|a| a.public_key_size() == len)
    }

    /// Bytes that the witness (public key and signature) of one transaction adds.
    pub fn witness_size(self) -> usize {
        self.public_key_size().saturating_add(self.signature_size())
    }
}

/// The Falcon-512 activation height of `network`.
pub fn falcon_activation_for(network: Network) -> Option<u64> {
    match network {
        Network::Main => FALCON_ACTIVATION_MAIN,
        Network::Test => FALCON_ACTIVATION_TEST,
        Network::Regtest => FALCON_ACTIVATION_REGTEST,
    }
}

/// Is `algo` accepted for a transaction in a block at `height`, with the activation height
/// `falcon_activation`? Ed25519 always is; Falcon-512 from its activation height on, and only if a
/// verifier is built in.
pub fn is_enabled_in(
    algo: SigAlgo,
    height: u64,
    falcon_activation: Option<u64>,
    verifier: bool,
) -> bool {
    match algo {
        SigAlgo::Ed25519 => true,
        SigAlgo::Falcon512 => verifier && matches!(falcon_activation, Some(h) if height >= h),
    }
}

/// `is_enabled_in` with the settings of `network` and of this build.
pub fn is_enabled(algo: SigAlgo, height: u64, network: Network) -> bool {
    is_enabled_in(
        algo,
        height,
        falcon_activation_for(network),
        FALCON_VERIFIER_BUILT_IN,
    )
}

/// The scheme of a witness with these sizes, if it is one that is accepted at `height`. This is the
/// check that a future validation hook calls before it verifies a signature: the key length picks
/// the scheme, the signature length must be the exact size of that scheme, and the scheme must be
/// active.
pub fn check_witness_in(
    public_key_len: usize,
    signature_len: usize,
    height: u64,
    falcon_activation: Option<u64>,
    verifier: bool,
) -> Result<SigAlgo, String> {
    let algo = SigAlgo::from_public_key_len(public_key_len).ok_or_else(|| {
        format!(
            "no signature scheme has a public key of {} bytes",
            public_key_len
        )
    })?;
    if signature_len != algo.signature_size() {
        return Err(format!(
            "a {} signature has {} bytes, got {}",
            algo.name(),
            algo.signature_size(),
            signature_len
        ));
    }
    if !is_enabled_in(algo, height, falcon_activation, verifier) {
        return Err(format!(
            "{} is not active at height {}",
            algo.name(),
            height
        ));
    }
    Ok(algo)
}

/// `check_witness_in` with the settings of `network` and of this build.
pub fn check_witness(
    public_key_len: usize,
    signature_len: usize,
    height: u64,
    network: Network,
) -> Result<SigAlgo, String> {
    check_witness_in(
        public_key_len,
        signature_len,
        height,
        falcon_activation_for(network),
        FALCON_VERIFIER_BUILT_IN,
    )
}

/// Check one setting: an activation height needs a verifier, and must lie above the Xephash restart
/// (the migration is a rule change of the Xephash era, never of the genesis rules).
pub fn validate_one(
    activation: Option<u64>,
    verifier: bool,
    xephash_activation: u64,
) -> Result<(), String> {
    match activation {
        None => Ok(()),
        Some(_) if !verifier => Err(
            "a Falcon-512 activation height is set but no Falcon-512 verifier is built in"
                .to_string(),
        ),
        Some(h) if h <= xephash_activation => {
            Err("the Falcon-512 activation must lie above the Xephash activation".to_string())
        }
        Some(_) => Ok(()),
    }
}

/// Check the settings of the three networks (`rules::validate_schedule` calls it).
pub fn validate_params() -> Result<(), String> {
    use crate::consensus::rules::{
        XEPHASH_ACTIVATION_MAIN, XEPHASH_ACTIVATION_REGTEST, XEPHASH_ACTIVATION_TEST,
    };
    validate_one(
        FALCON_ACTIVATION_MAIN,
        FALCON_VERIFIER_BUILT_IN,
        XEPHASH_ACTIVATION_MAIN,
    )?;
    validate_one(
        FALCON_ACTIVATION_TEST,
        FALCON_VERIFIER_BUILT_IN,
        XEPHASH_ACTIVATION_TEST,
    )?;
    validate_one(
        FALCON_ACTIVATION_REGTEST,
        FALCON_VERIFIER_BUILT_IN,
        XEPHASH_ACTIVATION_REGTEST,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ids_and_sizes_agree_with_the_crypto_crate() {
        assert_eq!(ALGO_ID_ED25519, crate::ed25519::ALGO_ED25519);
        assert_eq!(ALGO_ID_FALCON_512, crate::ed25519::ALGO_FALCON_512);
        assert_eq!(
            SigAlgo::Ed25519.public_key_size(),
            crate::ed25519::PUBLIC_KEY_SIZE
        );
        assert_eq!(
            SigAlgo::Ed25519.signature_size(),
            crate::ed25519::SIGNATURE_SIZE
        );
        assert_eq!(SigAlgo::Falcon512.witness_size(), 897 + 666);
    }

    #[test]
    fn a_key_length_picks_one_scheme() {
        assert_eq!(SigAlgo::from_public_key_len(32), Some(SigAlgo::Ed25519));
        assert_eq!(SigAlgo::from_public_key_len(897), Some(SigAlgo::Falcon512));
        assert_eq!(SigAlgo::from_public_key_len(0), None);
        assert_eq!(SigAlgo::from_public_key_len(33), None);
        assert_eq!(SigAlgo::from_id(1), Some(SigAlgo::Ed25519));
        assert_eq!(SigAlgo::from_id(2), Some(SigAlgo::Falcon512));
        assert_eq!(SigAlgo::from_id(3), None);
    }

    #[test]
    fn nothing_is_active_today_but_ed25519() {
        for net in [Network::Main, Network::Test, Network::Regtest] {
            assert_eq!(falcon_activation_for(net), None);
            assert!(is_enabled(SigAlgo::Ed25519, 0, net));
            assert!(!is_enabled(SigAlgo::Falcon512, u64::MAX, net));
        }
        assert_eq!(validate_params(), Ok(()));
        let verifier = FALCON_VERIFIER_BUILT_IN;
        assert!(
            !verifier,
            "a release must not claim a verifier it does not have"
        );
    }

    #[test]
    fn falcon_turns_on_at_its_height_and_only_with_a_verifier() {
        assert!(!is_enabled_in(SigAlgo::Falcon512, 99, Some(100), true));
        assert!(is_enabled_in(SigAlgo::Falcon512, 100, Some(100), true));
        assert!(!is_enabled_in(SigAlgo::Falcon512, 100, Some(100), false));
        assert!(!is_enabled_in(SigAlgo::Falcon512, 100, None, true));
    }

    #[test]
    fn a_witness_is_checked_by_size_and_by_activation() {
        assert_eq!(
            check_witness_in(32, 64, 5, None, false),
            Ok(SigAlgo::Ed25519)
        );
        assert_eq!(
            check_witness_in(32, 666, 5, None, false),
            Err("a ed25519 signature has 64 bytes, got 666".to_string())
        );
        assert_eq!(
            check_witness_in(897, 666, 99, Some(100), true),
            Err("falcon-512 is not active at height 99".to_string())
        );
        assert_eq!(
            check_witness_in(897, 666, 100, Some(100), true),
            Ok(SigAlgo::Falcon512)
        );
        assert_eq!(
            check_witness_in(100, 64, 5, None, false),
            Err("no signature scheme has a public key of 100 bytes".to_string())
        );
    }

    #[test]
    fn an_activation_height_without_a_verifier_or_below_xephash_is_refused() {
        assert!(validate_one(Some(500), false, 100)
            .expect_err("no verifier")
            .contains("no Falcon-512 verifier"));
        assert!(validate_one(Some(100), true, 100)
            .expect_err("too low")
            .contains("above the Xephash activation"));
        assert_eq!(validate_one(Some(101), true, 100), Ok(()));
        assert_eq!(validate_one(None, false, 100), Ok(()));
    }
}
