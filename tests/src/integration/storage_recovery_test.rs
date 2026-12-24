// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! What happens when the disk does not do what the node asks, and what the
//! node trusts after a restart:
//!
//! - `save_chain` reports a block store that cannot be written (it used to say
//!   `Ok(())` and print a warning);
//! - a block that was applied but could not be stored halts the chain (the
//!   active-tip path, the side-branch path);
//! - a block store that is not one continuous chain stops the start;
//! - a state database without its tip marker is not trusted because it "looks
//!   complete": it is accepted only when its root is the root committed by the
//!   tip block, otherwise the chain is replayed.
//!
//! The block store is broken without touching the code under test: the block
//! index (a database directory) is replaced by a plain file, so it can no longer
//! be opened.

use serial_test::serial;
use std::sync::Mutex;
use xepay::block::Block;
use xepay::blockchain::Blockchain;
use xepay::datadir;
use xepay::p2p::sync::{rollback_to_height, switch_branch, SyncState};
use xepay::storage::{self, BlockStatus, BlockStore, StateDB};

use super::branch_support::{mine_for, mine_for_pow, miner_address};

static ENV_MUTEX: Mutex<()> = Mutex::new(());

fn with_temp_datadir<F: FnOnce()>(f: F) {
    let _guard = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir failed");
    std::env::set_var("XEPC_DATADIR", dir.path());
    f();
    std::env::remove_var("XEPC_DATADIR");
}

/// The block store can no longer be opened (its index is a file, not a database).
fn break_the_block_index() {
    let dir = datadir::blocks_dir();
    std::fs::create_dir_all(&dir).expect("the blocks folder"); // it may not exist yet
    let index = dir.join("index");
    let _ = std::fs::remove_dir_all(&index);
    std::fs::write(&index, b"this is not a database").expect("replace the block index by a file");
}

// ------------------------------------------------------------- save_chain

#[test]
#[serial]
fn save_chain_reports_a_block_store_that_cannot_be_opened() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        mine_for(&mut chain, &miner);
        storage::save_chain(&mut chain).expect("a first save works");

        mine_for(&mut chain, &miner);
        break_the_block_index();
        let err = storage::save_chain(&mut chain)
            .expect_err("a chain that could not be stored must not be reported as saved");
        assert!(
            err.to_string().contains("block store"),
            "the error names the block store: {}",
            err
        );
    });
}

// ------------------------------------------- blocks that cannot be stored

/// The tip block (height 3) was taken off the chain again, the block index is
/// broken, and the block comes back from a peer: it extends the active tip.
#[test]
#[serial]
fn an_accepted_block_that_cannot_be_stored_halts_the_chain() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        mine_for_pow(&mut chain, &miner);
        mine_for_pow(&mut chain, &miner);
        let next = mine_for_pow(&mut chain, &miner);
        rollback_to_height(&mut chain, 2).expect("rollback");
        assert!(chain.fault().is_none());

        break_the_block_index();
        let mut sync = SyncState::new();
        let result = SyncState::process_block(&mut chain, next, Some(1), &mut sync);

        assert!(result.is_err(), "the block was not stored: {:?}", result);
        let fault = chain.fault().expect("the chain must be halted");
        assert!(fault.contains("block store"), "unexpected fault: {}", fault);
    });
}

/// A block of a competing branch (it does not extend the tip) that cannot be
/// stored: the reorganization reads its blocks from the block store, so the
/// failure is not ignored either.
#[test]
#[serial]
fn a_side_branch_block_that_cannot_be_stored_halts_the_chain() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..3 {
            mine_for_pow(&mut chain, &miner);
        }
        let ours: Vec<Block> = chain.chain.clone();
        // Another timestamp, so that the competitor is another block.
        std::thread::sleep(std::time::Duration::from_millis(20));
        rollback_to_height(&mut chain, 1).expect("rollback");
        let rival = mine_for_pow(&mut chain, &miner);
        assert_ne!(rival.hash, ours[2].hash);
        switch_branch(&mut chain, 1, &ours[2..]).expect("back to our branch");
        assert!(chain.fault().is_none());

        break_the_block_index();
        let mut sync = SyncState::new();
        let result = SyncState::process_block(&mut chain, rival, Some(1), &mut sync);

        assert!(result.is_err(), "the block was not stored: {:?}", result);
        let fault = chain.fault().expect("the chain must be halted");
        assert!(fault.contains("block store"), "unexpected fault: {}", fault);
    });
}

// ------------------------------------------------------------ continuity

/// An active block that claims height 5 right after block 3 (height 4 is missing) cannot be part
/// of a chain. The index is repaired from the block files: the real chain (genesis to block 3) stays
/// active, the impossible block becomes a side block, and the node starts.
#[test]
#[serial]
fn a_block_that_does_not_fit_the_chain_is_demoted_and_the_node_starts() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..3 {
            mine_for(&mut chain, &miner);
        }
        storage::save_chain(&mut chain).expect("save");

        let mut gap = chain.chain[3].clone();
        gap.index = 5;
        gap.previous_hash = chain.chain[3].hash.clone();
        gap.hash = gap.calculate_hash();
        {
            let store = BlockStore::open_default().expect("block store");
            store
                .write_block(&gap, BlockStatus::Active)
                .expect("write the block");
        }
        let tip = chain.chain[3].hash.clone();
        drop(chain);

        let loaded = storage::load_chain().expect("the index is repaired and the node starts");
        assert_eq!(loaded.chain.len(), 4);
        assert_eq!(loaded.chain[3].hash, tip);

        let store = BlockStore::open_default().expect("block store");
        let entry = store.get_entry(&gap.hash).expect("read").expect("indexed");
        assert_eq!(entry.status, BlockStatus::ValidFork);
        assert!(
            datadir::blocks_dir().join("index.before-repair").is_dir(),
            "the old index is copied before it is changed"
        );
    });
}

/// The case of a real data folder: a block in the middle of the active chain is not marked active
/// in the index (position 2 would hold height 3), while the blocks above it are. The block is in
/// its file, so the repair makes it active again and the whole chain is kept.
#[test]
#[serial]
fn a_missing_active_block_is_found_again_in_the_block_files() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..4 {
            mine_for(&mut chain, &miner);
        }
        storage::save_chain(&mut chain).expect("save");
        let hashes: Vec<String> = chain.chain.iter().map(|b| b.hash.clone()).collect();
        storage::set_block_status(&hashes[2], BlockStatus::ValidFork).expect("demote block 2");
        drop(chain);

        let loaded = storage::load_chain().expect("the gap is repaired and the node starts");
        assert_eq!(loaded.chain.len(), 5, "the whole chain is kept");
        for (i, hash) in hashes.iter().enumerate() {
            assert_eq!(&loaded.chain[i].hash, hash, "block {}", i);
        }
    });
}

/// The repair is a no-op on an index that is right, and a second run changes nothing.
#[test]
#[serial]
fn repairing_the_index_twice_changes_nothing_the_second_time() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..3 {
            mine_for(&mut chain, &miner);
        }
        storage::save_chain(&mut chain).expect("save");
        let genesis = chain.chain[0].hash.clone();
        let tip = chain.chain[3].hash.clone();
        storage::set_block_status(&chain.chain[1].hash, BlockStatus::ValidFork).expect("demote");
        let store = BlockStore::open_default().expect("block store");

        let first = storage::repair::repair_index(&store, &genesis).expect("first repair");
        assert_eq!(first.promoted, 1);
        assert_eq!(first.demoted, 0);
        assert_eq!(first.added, 0);
        assert_eq!(first.tip_height, 3);
        assert_eq!(first.tip_hash, tip);

        let second = storage::repair::repair_index(&store, &genesis).expect("second repair");
        assert_eq!((second.promoted, second.demoted, second.added), (0, 0, 0));
        assert_eq!(second.tip_hash, tip);
    });
}

/// A block file that ends in a cut-off record is reported, and the blocks before it are used.
#[test]
#[serial]
fn a_damaged_tail_of_a_block_file_is_reported_and_the_earlier_blocks_are_used() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..2 {
            mine_for(&mut chain, &miner);
        }
        storage::save_chain(&mut chain).expect("save");
        let genesis = chain.chain[0].hash.clone();
        let tip = chain.chain[2].hash.clone();

        let file = datadir::blocks_dir().join("blk00000.dat");
        {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&file)
                .expect("open the block file");
            f.write_all(b"\x01\x02\x03")
                .expect("append a cut-off header");
        }
        let store = BlockStore::open_default().expect("block store");
        let report = storage::repair::repair_index(&store, &genesis).expect("repair");
        assert_eq!(report.damaged.len(), 1, "{:?}", report.damaged);
        assert!(report.damaged[0].contains("blk00000.dat"));
        assert_eq!(report.tip_height, 2);
        assert_eq!(report.tip_hash, tip);
    });
}

/// A data folder from the earliest builds: its block index was made by the old pure-Rust engine, which
/// this build cannot read. The old folder is moved aside (nothing is deleted), a new index is
/// made from the block files, and the node starts with the whole chain.
#[test]
#[serial]
fn an_index_of_the_old_engine_is_moved_aside_and_rebuilt_from_the_block_files() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..3 {
            mine_for(&mut chain, &miner);
        }
        storage::save_chain(&mut chain).expect("save");
        let hashes: Vec<String> = chain.chain.iter().map(|b| b.hash.clone()).collect();
        let source = datadir::blocks_dir();
        drop(chain);

        // A second data folder that holds the same block files and an index of the old engine.
        let other = tempfile::tempdir().expect("tempdir");
        std::env::set_var("XEPC_DATADIR", other.path());
        let blocks = datadir::blocks_dir();
        std::fs::create_dir_all(blocks.join("index")).expect("index folder");
        std::fs::write(blocks.join("index").join("CURRENT"), b"MANIFEST-000001\n")
            .expect("CURRENT");
        std::fs::write(blocks.join("index.engine"), b"rusty-leveldb\n").expect("marker");
        for entry in std::fs::read_dir(&source).expect("read_dir").flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("blk") && name.ends_with(".dat") {
                std::fs::copy(entry.path(), blocks.join(&name)).expect("copy a block file");
            }
        }

        let loaded = storage::load_chain().expect("the index is rebuilt and the node starts");
        assert_eq!(loaded.chain.len(), 4, "the whole chain is kept");
        for (i, hash) in hashes.iter().enumerate() {
            assert_eq!(&loaded.chain[i].hash, hash, "block {}", i);
        }
        assert!(
            blocks.join("index.rusty-leveldb").join("CURRENT").is_file(),
            "the old index folder is kept"
        );
        assert!(blocks.join("index").is_dir());
    });
}

// ------------------------------------------------- state without its marker

/// Change the balance of `address` in the state database of the data directory
/// and delete the tip marker, the way a damaged database looks after a crash.
fn tamper_with_the_state_and_remove_the_tip_marker(address: &str) {
    let path = datadir::state_db_path();
    {
        let mut db = StateDB::open(&path).expect("open the state database");
        let mut account = db
            .get_account(address)
            .expect("read the account")
            .expect("the miner has an account");
        account.balance += 123_456;
        db.update_account(address, &account).expect("write");
        db.flush().expect("flush");
    }
    let mut raw = xepay::storage::kv::KvDb::open(&path).expect("open the state database directly");
    raw.delete(b"\x00tip").expect("delete the tip marker");
    raw.flush().expect("flush");
}

fn remove_the_tip_marker() {
    let path = datadir::state_db_path();
    let mut raw = xepay::storage::kv::KvDb::open(&path).expect("open the state database directly");
    raw.delete(b"\x00tip").expect("delete the tip marker");
    raw.flush().expect("flush");
}

/// The account records look complete (the same accounts, the reward of the tip
/// block is there) but one balance is wrong, and the tip marker is gone. The old
/// check accepted such a state and took its own root as the truth. The state
/// must be rebuilt from the blocks.
#[test]
#[serial]
fn a_state_without_a_tip_marker_is_not_trusted_because_it_looks_complete() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..3 {
            mine_for(&mut chain, &miner);
        }
        let good_root = chain.state.state_root();
        let tip = chain.chain.last().expect("tip").clone();
        let good_balance = chain.state.balance_of(&tip.mined_for);
        storage::save_chain(&mut chain).expect("save");
        drop(chain);

        tamper_with_the_state_and_remove_the_tip_marker(&tip.mined_for);

        let loaded = storage::load_chain().expect("restart");
        assert_eq!(
            loaded.state.state_root(),
            good_root,
            "the tampered state must have been replaced by the replay of the blocks"
        );
        assert_eq!(loaded.state.balance_of(&tip.mined_for), good_balance);
        let marker = loaded.state.tip().expect("the tip marker is written again");
        assert_eq!(
            (marker.height, marker.hash.as_str()),
            (3, tip.hash.as_str())
        );
    });
}

/// The same database, untouched, without its marker: the state is the right one
/// and the marker is written again (by a replay, or because the root equals the
/// root the tip block commits to). Either way the result is the committed state.
#[test]
#[serial]
fn a_state_without_a_tip_marker_that_is_intact_ends_up_at_the_committed_root() {
    with_temp_datadir(|| {
        let miner = miner_address();
        let mut chain = Blockchain::new();
        for _ in 0..3 {
            mine_for(&mut chain, &miner);
        }
        let good_root = chain.state.state_root();
        let tip = chain.chain.last().expect("tip").clone();
        storage::save_chain(&mut chain).expect("save");
        drop(chain);

        remove_the_tip_marker();

        let loaded = storage::load_chain().expect("restart");
        assert_eq!(loaded.state.state_root(), good_root);
        let marker = loaded.state.tip().expect("the tip marker is written again");
        assert_eq!(
            (marker.height, marker.hash.as_str()),
            (3, tip.hash.as_str())
        );
        assert_eq!(loaded.chain.len(), 4);
    });
}
