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
pub const RPC_THREAD_STACK: usize = 32 * 1024 * 1024;

/// Stack of the threads of the async runtime (P2P task, block validation, saving, blocking pool).
pub const RUNTIME_THREAD_STACK: usize = 16 * 1024 * 1024;

/// Start a named thread with the stack that is meant for heavy work.
pub fn spawn_heavy<F, T>(name: &str, stack: usize, f: F) -> io::Result<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    Builder::new().name(name.to_string()).stack_size(stack).spawn(f)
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

    #[test]
    fn the_limits_are_far_above_the_default_stack() {
        assert!(RPC_THREAD_STACK >= 16 * 1024 * 1024);
        assert!(RUNTIME_THREAD_STACK >= 16 * 1024 * 1024);
    }

    #[test]
    fn a_heavy_thread_survives_a_call_chain_that_a_default_thread_could_not() {
        // 8,000 frames of about 1 KiB are about 8 MiB: more than the 2 MiB default.
        let handle = spawn_heavy("test-heavy", RPC_THREAD_STACK, || recurse(8_000)).expect("spawn");
        assert!(handle.join().is_ok());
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
