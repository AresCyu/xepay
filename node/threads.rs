// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Stack sizes of the threads that do the heavy work.
//!
//! A thread that is started with the default stack (2 MiB for threads of the standard library and of the
//! async runtime) can overflow it in the middle of a long call chain: mining through RPC, saving the
//! chain, flushing the databases, validating a big block. A stack overflow is not a panic. The
//! process aborts at once ("has overflowed its stack"), without saving anything.
//!
//! The stack of a thread is reserved as address space and only the pages that are used are
//! committed, so a large limit costs nothing while it is not needed.

use std::io;
use std::thread::{Builder, JoinHandle};

/// Stack of an RPC connection thread. Mining (`generatetoaddress`), `stop` and the save of the
/// chain run on it.
pub const RPC_THREAD_STACK: usize = 256 * 1024 * 1024;

/// Stack of the threads of the async runtime (P2P task, block validation, saving, blocking pool).
pub const RUNTIME_THREAD_STACK: usize = 16 * 1024 * 1024;

/// The smallest stack that `spawn_heavy` falls back to.
pub const MIN_HEAVY_STACK: usize = 8 * 1024 * 1024;

/// The stack sizes that are tried, largest first: `stack`, half of it, a quarter, ... down to
/// `MIN_HEAVY_STACK`.
pub fn stack_ladder(stack: usize) -> Vec<usize> {
    let mut sizes = Vec::new();
    let mut size = stack.max(MIN_HEAVY_STACK);
    loop {
        sizes.push(size);
        if size / 2 < MIN_HEAVY_STACK {
            break;
        }
        size /= 2;
    }
    sizes
}

/// The largest stack of the ladder that the system gives, found with a thread that does nothing.
/// The system can refuse a very large stack (strict memory limits); the real thread must not
/// fail because of it.
fn usable_stack(stack: usize) -> usize {
    for size in stack_ladder(stack) {
        let probe = Builder::new().stack_size(size).spawn(|| ());
        if let Ok(handle) = probe {
            let _ = handle.join();
            return size;
        }
    }
    MIN_HEAVY_STACK
}

/// Start a named thread with the stack that is meant for heavy work. If the system refuses such
/// a large stack, a smaller one is used, down to `MIN_HEAVY_STACK`.
pub fn spawn_heavy<F, T>(name: &str, stack: usize, f: F) -> io::Result<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    Builder::new()
        .name(name.to_string())
        .stack_size(usable_stack(stack))
        .spawn(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Uses about `depth * 1 KiB` of stack.
    #[inline(never)]
    fn recurse(depth: usize) -> usize {
        let pad = [depth as u8; 1024];
        if depth == 0 {
            return pad[0] as usize;
        }
        recurse(depth - 1).wrapping_add(std::hint::black_box(pad)[7] as usize)
    }

    // Checked when the code is compiled: the limits stay far above the default stack.
    const _: () = assert!(RPC_THREAD_STACK >= 16 * 1024 * 1024);
    const _: () = assert!(RUNTIME_THREAD_STACK >= 16 * 1024 * 1024);

    #[test]
    fn a_heavy_thread_survives_a_call_chain_that_a_default_thread_could_not() {
        // 8,000 frames of about 1 KiB are about 8 MiB: more than the 2 MiB default.
        let handle = spawn_heavy("test-heavy", RPC_THREAD_STACK, || recurse(8_000)).expect("spawn");
        assert!(handle.join().is_ok());
    }

    #[test]
    fn the_ladder_goes_down_in_halves_and_stops_at_the_minimum() {
        let ladder = stack_ladder(256 * 1024 * 1024);
        assert_eq!(ladder.first(), Some(&(256 * 1024 * 1024)));
        assert_eq!(ladder.last(), Some(&MIN_HEAVY_STACK));
        assert!(ladder.windows(2).all(|w| w[1] * 2 == w[0]));
        assert_eq!(stack_ladder(1024), vec![MIN_HEAVY_STACK], "a request below the minimum is raised");
    }

    #[test]
    fn the_thread_gets_its_name() {
        let handle = spawn_heavy("test-name", RUNTIME_THREAD_STACK, || {
            std::thread::current().name().map(str::to_string)
        })
        .expect("spawn");
        assert_eq!(handle.join().expect("join").as_deref(), Some("test-name"));
    }
}
