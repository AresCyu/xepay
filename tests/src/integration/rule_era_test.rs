// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Rules that depend on the height, with two different rule sets:
//!
//! - the message rules (exact message amount, maximum message length, the
//!   self-send exception) are judged by the rules of the block's own height,
//!   never by the newest rules, so a later rule era cannot change the verdict
//!   on an old block;
//! - the reward arithmetic of `getsupplyinfo` follows the real reward schedule
//!   (the era that was already passed, and the era length of every rule era).

use xepay::blockchain::Blockchain;
use xepay::consensus::rules::{self, RuleEra, RuleSet, BASE_RULES};
use xepay::ed25519::{address, keypair::KeyPair};
use xepay::transaction::Transaction;
use xepay::validation;

fn sender() -> String {
    let kp = KeyPair::generate().expect("keypair");
    address::address_from_public_key(&kp.public_key).expect("address")
}

/// A message transaction (a self-send) with an explicit amount.
fn message_tx(from: &str, amount: u64, body: &str) -> Transaction {
    let note = format!("{}{}", rules::MESSAGE_PREFIX, hex::encode(body.as_bytes()));
    Transaction::new_with_note(from, from, amount, 1, 0, note)
}

/// Base rules before height 100; from height 100 another message amount and a
/// shorter maximum message.
fn two_rule_sets() -> ([RuleEra; 1], RuleSet) {
    let later = RuleSet {
        min_message_amount: BASE_RULES.min_message_amount + 7,
        max_message_len: BASE_RULES.max_message_len / 2,
        ..BASE_RULES
    };
    (
        [RuleEra {
            activation_height: 100,
            rules: later,
        }],
        later,
    )
}

#[test]
fn the_message_amount_follows_the_rules_of_the_height() {
    let (schedule, later) = two_rule_sets();
    let from = sender();
    let old_amount = message_tx(&from, BASE_RULES.min_message_amount, "hello");
    let new_amount = message_tx(&from, later.min_message_amount, "hello");

    // Before the activation the old amount is right and the new one is wrong ...
    assert!(validation::rule_message_format_in(&schedule, &old_amount, 99).is_ok());
    assert_eq!(
        validation::rule_message_format_in(&schedule, &new_amount, 99)
            .unwrap_err()
            .code,
        "E054"
    );
    // ... from the activation on it is the other way round.
    assert_eq!(
        validation::rule_message_format_in(&schedule, &old_amount, 100)
            .unwrap_err()
            .code,
        "E054"
    );
    assert!(validation::rule_message_format_in(&schedule, &new_amount, 100).is_ok());
}

#[test]
fn the_message_length_follows_the_rules_of_the_height() {
    let (schedule, later) = two_rule_sets();
    let from = sender();
    // Longer than the new limit, within the old one.
    let body = "a".repeat(later.max_message_len + 1);
    assert!(body.len() <= BASE_RULES.max_message_len);

    let under_old = message_tx(&from, BASE_RULES.min_message_amount, &body);
    assert!(validation::rule_message_format_in(&schedule, &under_old, 99).is_ok());

    let under_new = message_tx(&from, later.min_message_amount, &body);
    let err = validation::rule_message_format_in(&schedule, &under_new, 100).unwrap_err();
    assert_eq!(err.code, "E054");
    assert!(err.message.contains("exceeds"), "{}", err.message);
}

#[test]
fn the_self_send_exception_follows_the_rules_of_the_height() {
    let (schedule, later) = two_rule_sets();
    let from = sender();
    let old_amount = message_tx(&from, BASE_RULES.min_message_amount, "hi");
    let new_amount = message_tx(&from, later.min_message_amount, "hi");

    assert!(validation::rule_self_send_in(&schedule, &old_amount, 99).is_ok());
    assert_eq!(
        validation::rule_self_send_in(&schedule, &new_amount, 99)
            .unwrap_err()
            .code,
        "E004"
    );
    assert_eq!(
        validation::rule_self_send_in(&schedule, &old_amount, 100)
            .unwrap_err()
            .code,
        "E004"
    );
    assert!(validation::rule_self_send_in(&schedule, &new_amount, 100).is_ok());
}

#[test]
fn the_rules_of_the_running_network_give_the_same_answer_at_every_height() {
    // The shipped schedule is empty, so the height-aware functions and the
    // "latest" ones agree; the point is that both exist and nothing else changed.
    let from = sender();
    let tx = message_tx(&from, BASE_RULES.min_message_amount, "hello");
    for height in [1u64, 1_000, u64::MAX] {
        assert!(validation::rule_message_format_at(&tx, height).is_ok());
        assert!(validation::rule_self_send_at(&tx, height).is_ok());
    }
    assert!(validation::rule_message_format(&tx).is_ok());
    assert!(validation::rule_self_send(&tx).is_ok());
}

// --------------------------------------------------------- getsupplyinfo

#[test]
fn the_end_of_the_reward_matches_the_real_reward() {
    let needed = Blockchain::reductions_until_no_reward();
    assert!(needed > 0 && needed < 10_000, "needed = {}", needed);

    let end = Blockchain::first_height_without_reward_in(&[]).expect("the reward ends");
    assert_eq!(rules::reward_reductions_in(&[], end), needed);
    assert_eq!(rules::reward_reductions_in(&[], end - 1), needed - 1);
    // The same limit in the real reward function of the running network.
    assert!(Blockchain::calculate_reward(end - 1) > 0);
    assert_eq!(Blockchain::calculate_reward(end), 0);
}

#[test]
fn the_remaining_blocks_follow_the_era_that_was_already_passed() {
    let base = BASE_RULES.subsidy_halving_interval;
    let end = Blockchain::first_height_without_reward_in(&[]).expect("end");

    let h = 5 * base + 3;
    assert_eq!(Blockchain::rewarded_blocks_after_in(&[], h), end - h - 1);
    // One block less for every block mined ...
    assert_eq!(
        Blockchain::rewarded_blocks_after_in(&[], h + 1),
        Blockchain::rewarded_blocks_after_in(&[], h) - 1
    );
    // ... and fewer than at the start: the estimate no longer begins again from
    // the initial reward in every era.
    assert!(
        Blockchain::rewarded_blocks_after_in(&[], 5 * base)
            < Blockchain::rewarded_blocks_after_in(&[], 0)
    );
    assert_eq!(Blockchain::rewarded_blocks_after_in(&[], end), 0);
    assert_eq!(Blockchain::rewarded_blocks_after_in(&[], end + 1_000), 0);
}

#[test]
fn the_remaining_blocks_follow_a_rule_era_that_changes_the_era_length() {
    let base = BASE_RULES.subsidy_halving_interval;
    let schedule = [RuleEra {
        activation_height: 3 * base + 17,
        rules: RuleSet {
            subsidy_halving_interval: (base / 2).max(1),
            ..BASE_RULES
        },
    }];
    let needed = Blockchain::reductions_until_no_reward();
    let end_base = Blockchain::first_height_without_reward_in(&[]).expect("end");
    let end = Blockchain::first_height_without_reward_in(&schedule).expect("end");

    // The first height without reward is the first one with `needed` reductions
    // behind it, by the same function the validation uses for the reward.
    assert_eq!(rules::reward_reductions_in(&schedule, end), needed);
    assert_eq!(rules::reward_reductions_in(&schedule, end - 1), needed - 1);
    // Shorter eras from block 3 * base + 17 on: the reward ends earlier.
    assert!(end < end_base);

    let h = 4 * base;
    assert_eq!(
        Blockchain::rewarded_blocks_after_in(&schedule, h),
        end - h - 1
    );
}
