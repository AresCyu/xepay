// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Money through chain verification and reorganization:
//!
//! - `validate_chain` (the `verifychain` RPC, `Blockchain::is_valid`) recomputes
//!   the fees of every block from its transactions. It used to take the
//!   declared `total_fees` for granted, so a block that declared more fees (and
//!   the matching reward) passed the verification of the stored chain.
//! - A reorganization that abandons a block with a fee-paying transaction gives
//!   every coin back: sender, receiver, miner, state root and supply end up
//!   exactly as on a chain that never saw the block, and the fee is paid once.

use serial_test::serial;
use std::collections::BTreeMap;
use std::sync::Mutex;
use xepay::block::Block;
use xepay::blockchain::Blockchain;
use xepay::ed25519::{address, keypair::KeyPair};
use xepay::p2p::sync::{rollback_to_height, BlockOutcome, SyncState};
use xepay::pow;
use xepay::storage::Account;
use xepay::transaction::Transaction;
use xepay::validation;

use super::branch_support::{mine_for_pow, miner_address};

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

const FEE: u64 = 1_000_000; // 0.01 coin
const START_BALANCE: u64 = 1_000_000_000;
const AMOUNT: u64 = 200_000_000;

struct Wallet {
    kp: KeyPair,
    from: String,
}

/// A wallet with `START_BALANCE`, written into the state.
fn funded_wallet(chain: &mut Blockchain) -> Wallet {
    let kp = KeyPair::generate().expect("keypair");
    let from = address::address_from_public_key(&kp.public_key).expect("address");
    chain
        .state
        .update_account(
            &from,
            &Account {
                nonce: 0,
                balance: START_BALANCE,
                immature_rewards: BTreeMap::new(),
                code: Vec::new(),
                storage: BTreeMap::new(),
                auth_hash: Vec::new(),
            },
        )
        .expect("write account");
    Wallet { kp, from }
}

fn receiver() -> String {
    miner_address()
}

fn signed(w: &Wallet, to: &str, amount: u64, nonce: u64) -> Transaction {
    let mut tx = Transaction::new(&w.from, to, amount, FEE, nonce);
    tx.sign(&w.kp.secret_key_hex()).expect("sign");
    tx
}

/// Search a new nonce so that the (changed) block meets its proof of work again,
/// with the same rule the validation applies. The validation is not changed.
fn reseal(block: &mut Block) {
    loop {
        block.hash = block.calculate_hash();
        if pow::block_meets_pow(block) {
            return;
        }
        block.nonce = block.nonce.checked_add(1).expect("nonce space exhausted");
    }
}

// ------------------------------------------------------------ verifychain

#[test]
#[serial]
fn verifychain_accepts_a_chain_whose_fees_are_the_fees_of_its_transactions() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        let w = funded_wallet(&mut chain);
        mine_for_pow(&mut chain, &miner);
        chain
            .add_transaction_checked(signed(&w, &receiver(), AMOUNT, 0))
            .expect("transaction");
        let block = mine_for_pow(&mut chain, &miner);
        assert_eq!(block.total_fees, FEE);
        assert_eq!(block.reward, block.subsidy + FEE);

        validation::validate_chain(&mut chain).expect("an honest chain verifies");
    });
}

/// A block that declares fees that none of its transactions pay, with the
/// matching reward and a valid proof of work. The reward rule and the hash
/// rules cannot see it; only the recomputation of the fees can.
#[test]
#[serial]
fn verifychain_rejects_a_block_that_declares_fees_its_transactions_did_not_pay() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        mine_for_pow(&mut chain, &miner);
        mine_for_pow(&mut chain, &miner);
        validation::validate_chain(&mut chain).expect("an honest chain verifies");

        let last = chain.chain.len() - 1;
        {
            let b = &mut chain.chain[last];
            b.total_fees = 5_000_000;
            b.reward = b.subsidy + 5_000_000; // consistent with the declared fees
            reseal(b);
        }
        let err = validation::validate_chain(&mut chain)
            .expect_err("fees that no transaction paid must not verify");
        assert_eq!(err.code, "E047", "{}", err.message);
    });
}

// ------------------------------------------------------------ reorganization

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    root: String,
    supply: u64,
    sender: u64,
    receiver: u64,
    miner_a: u64,
    miner_b: u64,
}

fn snapshot(chain: &Blockchain, w: &Wallet, to: &str, a: &str, b: &str) -> Snapshot {
    Snapshot {
        root: chain.state.state_root(),
        supply: chain.circulating_supply(),
        sender: chain.state.balance_of(&w.from),
        receiver: chain.state.balance_of(to),
        miner_a: chain.state.balance_of(a),
        miner_b: chain.state.balance_of(b),
    }
}

/// Branch A carries a fee-paying transaction; branch B (heavier, no transaction)
/// takes the chain over. Afterwards the state is exactly the state of branch B
/// built on its own: the amount and the fee go back to the sender, the miner of
/// branch A keeps nothing of block 2, and the supply counts the subsidies of
/// branch B only.
#[test]
#[serial]
fn a_reorganization_that_abandons_a_fee_paying_block_gives_every_coin_back() {
    with_temp_datadir(|| {
        let miner_a = miner_address();
        let miner_b = miner_address();
        let mut chain = Blockchain::new();
        let w = funded_wallet(&mut chain);
        let to = receiver();
        let block1 = mine_for_pow(&mut chain, &miner_a);
        let at_block_1 = snapshot(&chain, &w, &to, &miner_a, &miner_b);

        // Branch A: block 2 carries the transaction and pays the fee once.
        chain
            .add_transaction_checked(signed(&w, &to, AMOUNT, 0))
            .expect("transaction");
        let a2 = mine_for_pow(&mut chain, &miner_a);
        assert_eq!(a2.total_fees, FEE);
        let on_a = snapshot(&chain, &w, &to, &miner_a, &miner_b);
        assert_eq!(on_a.sender, at_block_1.sender - AMOUNT - FEE);
        assert_eq!(on_a.receiver, at_block_1.receiver + AMOUNT);
        assert_eq!(on_a.miner_a, at_block_1.miner_a + a2.subsidy + FEE);
        // Only the subsidy is new money; the fee only moves.
        assert_eq!(on_a.supply, at_block_1.supply + a2.subsidy);

        // Branch B on its own: two blocks above block 1, no transaction.
        rollback_to_height(&mut chain, 1).expect("rollback");
        chain.mempool.clear();
        assert_eq!(
            snapshot(&chain, &w, &to, &miner_a, &miner_b),
            at_block_1,
            "the rollback restores the state of block 1 exactly"
        );
        let b2 = mine_for_pow(&mut chain, &miner_b);
        let b3 = mine_for_pow(&mut chain, &miner_b);
        assert_eq!(b2.previous_hash, block1.hash);
        let on_b = snapshot(&chain, &w, &to, &miner_a, &miner_b);
        assert_eq!(
            on_b.sender, at_block_1.sender,
            "branch B has no transaction"
        );

        // Back to branch A, then branch B arrives and wins.
        rollback_to_height(&mut chain, 1).expect("rollback");
        let mut sync = SyncState::new();
        let outcome = SyncState::process_block(&mut chain, a2.clone(), Some(1), &mut sync)
            .expect("block of branch A");
        assert_eq!(outcome, BlockOutcome::Connected);
        assert_eq!(snapshot(&chain, &w, &to, &miner_a, &miner_b), on_a);

        let mut outcomes = Vec::new();
        for b in [b2, b3] {
            outcomes.push(
                SyncState::process_block(&mut chain, b, Some(1), &mut sync).expect("branch B"),
            );
        }
        assert!(
            outcomes.contains(&BlockOutcome::Reorganized),
            "no reorganization: {:?}",
            outcomes
        );
        assert!(chain.fault().is_none());
        assert_eq!(chain.height(), 3);
        assert_eq!(
            snapshot(&chain, &w, &to, &miner_a, &miner_b),
            on_b,
            "after the reorganization the state is the state of branch B"
        );
        assert_eq!(
            chain.nonce_of(&w.from),
            0,
            "the abandoned transaction is undone"
        );
    });
}
