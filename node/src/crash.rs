// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Crash handling: what the node writes down when it fails, and how it notices at the next start
//! that the last run did not end cleanly. See `docs/CRASH_RECOVERY.md`.
//!
//! Nothing here changes a consensus rule. It only reports.

use std::path::Path;

use crate::blockchain::Blockchain;
use crate::validation;

/// How many blocks at the tip are checked after an unclean shutdown.
pub const TAIL_CHECK_BLOCKS: usize = 6;

/// One line for the log: the panic, where it happened, and in which thread. Control characters
/// are replaced, so a panic message that carries peer data cannot forge log lines.
pub fn format_panic(thread: &str, location: &str, message: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    };
    format!(
        "PANIC thread={} at={} message={}",
        clean(thread),
        clean(location),
        clean(message)
    )
}

/// Write every panic to the screen and to the debug log, then let the default hook run (it prints
/// the usual message and the backtrace if `RUST_BACKTRACE` is set). The hook never panics itself.
///
/// A panic stops the node at once (fail-stop) in the places where that matters, see `cmd/src/xepayd.rs`.
/// The hook makes sure that the reason is not lost.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown".to_string());
        let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "(no message)".to_string()
        };
        crate::datadir::append_debug_log(&format_panic(name, &location, &message));
        previous(info);
    }));
}

/// What the PID file says about the previous run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousRun {
    /// No PID file: the last run ended cleanly, or this is the first start.
    Clean,
    /// A PID file is left behind and that process is gone: the node was killed or crashed.
    Unclean(u32),
    /// A PID file is there but cannot be judged (unreadable, or this system has no `/proc`).
    Unknown,
}

/// The number in a PID file.
pub fn parse_pid(text: &str) -> Option<u32> {
    text.trim().parse::<u32>().ok().filter(|p| *p != 0)
}

/// Is a process with this number alive? `None` when this system cannot tell.
pub fn process_alive(pid: u32) -> Option<bool> {
    if !Path::new("/proc/self").exists() {
        return None;
    }
    Some(Path::new(&format!("/proc/{}", pid)).exists())
}

/// Look at the PID file before the new one is written.
pub fn previous_run(pid_file: &Path) -> PreviousRun {
    let text = match std::fs::read_to_string(pid_file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PreviousRun::Clean,
        Err(_) => return PreviousRun::Unknown,
    };
    match parse_pid(&text) {
        None => PreviousRun::Unclean(0),
        Some(pid) if pid == std::process::id() => PreviousRun::Clean,
        Some(pid) => match process_alive(pid) {
            Some(false) => PreviousRun::Unclean(pid),
            _ => PreviousRun::Unknown,
        },
    }
}

/// The cheap check after an unclean shutdown: the last blocks are consistent with themselves and
/// with each other (hash matches the content, heights follow, `previous_hash` links). Returns the
/// number of blocks that were checked. It is the equivalent of the reference node's `-checkblocks`.
/// The full check is the RPC `verifychain`; a state that does not fit the tip is already repaired
/// by the recovery at load time (`storage::load_chain`).
pub fn tail_check(chain: &Blockchain, count: usize) -> Result<usize, String> {
    let blocks = &chain.chain;
    if blocks.is_empty() {
        return Err("the chain is empty".to_string());
    }
    let start = blocks.len().saturating_sub(count.max(1));
    for (i, block) in blocks.iter().enumerate().skip(start) {
        validation::rule_block_hash_consistent(block)
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        if i > 0 {
            let prev = &blocks[i - 1];
            if block.index != prev.index.saturating_add(1) {
                return Err(format!(
                    "block at position {} has height {} after height {}",
                    i, block.index, prev.index
                ));
            }
            validation::rule_block_previous_hash(prev, block)
                .map_err(|e| format!("{}: {}", e.code, e.message))?;
        }
    }
    Ok(blocks.len() - start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_line_is_one_line() {
        let line = format_panic(
            "rpc-conn",
            "rpc/src/rpc.rs:10",
            "bad\nCRITICAL fake\r\nline",
        );
        assert!(!line.contains('\n') && !line.contains('\r'));
        assert!(line.starts_with("PANIC thread=rpc-conn at=rpc/src/rpc.rs:10 message=bad"));
    }

    #[test]
    fn pid_files_are_read() {
        assert_eq!(parse_pid("1234\n"), Some(1234));
        assert_eq!(parse_pid(" 7 "), Some(7));
        assert_eq!(parse_pid(""), None);
        assert_eq!(parse_pid("0"), None);
        assert_eq!(parse_pid("abc"), None);
        assert_eq!(parse_pid("-5"), None);
    }

    #[test]
    fn no_pid_file_is_a_clean_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            previous_run(&dir.path().join("xepayd.pid")),
            PreviousRun::Clean
        );
    }

    #[test]
    fn a_pid_file_of_a_dead_process_is_an_unclean_start() {
        if process_alive(std::process::id()).is_none() {
            return; // a system without /proc cannot tell
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("xepayd.pid");
        // The highest pid that Linux allows is 2^22; no process has 4,294,000,000.
        std::fs::write(&file, "4294000000\n").expect("write");
        assert_eq!(previous_run(&file), PreviousRun::Unclean(4_294_000_000));
    }

    #[test]
    fn a_pid_file_with_our_own_pid_is_not_a_crash() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("xepayd.pid");
        std::fs::write(&file, format!("{}\n", std::process::id())).expect("write");
        assert_eq!(previous_run(&file), PreviousRun::Clean);
    }

    #[test]
    fn a_garbage_pid_file_is_unclean() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("xepayd.pid");
        std::fs::write(&file, "not a number").expect("write");
        assert_eq!(previous_run(&file), PreviousRun::Unclean(0));
    }

    #[test]
    fn a_live_process_is_found() {
        if let Some(alive) = process_alive(std::process::id()) {
            assert!(alive);
        }
    }
}
