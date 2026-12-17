# Crash safety

A node that runs for days will be killed, will lose power, or will hit a bug. The goal is the same as
for the reference node: **a crash never corrupts the data, and the next start repairs itself.**
This document says what is in place, and what is not.

## The cause of the stack-overflow aborts

The block index (`<datadir>/blocks/index`) is a LevelDB. The store used to be opened and dropped
again for **every** saved block, every uncle lookup and every reorganization step. Dropping an open
LevelDB handle that holds many entries ends in a deep recursion; once the index was big enough the stack ran out and the
process aborted (`thread 'rpc-conn' has overflowed its stack`). Mining through RPC hits it first,
because it saves a block after every block, and so does `stop`. The code base had met the same recursion
before at shutdown (see the note in `cmd/src/xepayd.rs`).

**Status: not proven.** After the block index was shared (below) and the RPC stack was raised to 32 MiB,
a node still aborted with the same message right after the first block that was mined after a restart. So the
recursion is not (only) the drop of the block index, and it is not just a stack that is a little too small.
The step trace (next section) is there to find the place. Until it is found, treat the fixes below as
reducing the exposure, not as the cure.

Fix (`storage/src/blocks/block_store.rs`): the index of a folder is opened **once** and kept for the life of
the process; it is never dropped. `BlockStore` is a cheap handle to it. This also removes thousands
of open/close cycles. As a second line of defence the RPC threads have a 256 MiB stack (the system
may give less: the thread falls back to 128, 64, ... 8 MiB) and the async runtime 16 MiB
(`node/src/threads.rs`). `generatetoaddress` no longer saves the whole chain after every block (that was
O(n) per block: every block checked against the index, the snapshot rewritten). Like the P2P path it flushes the state and stores the new block;
the whole-chain save runs once when the run ends and at shutdown.

## Finding the place of an abort

Start the node with the step trace on:

```
XEPAY_TRACE=all ./xepayd
```

The steps of the mining loop (`mine`) and of `save_chain` (`save`) are appended to `<datadir>/trace.log`
(`~/.xepay/trace.log`), each line is on disk before the next step starts. After an abort, the last
lines say where the process was:

```
tail -n 20 ~/.xepay/trace.log
```

Topics: `save`, `mine`, or `all`. Off by default (`node/src/trace.rs`).

## What survives a crash

| Moment of the crash | What happens at the next start |
|---|---|
| after the state of a block was committed, before the block was written to the block files | the state is one block ahead of the chain: it is rolled back by its undo record (`storage::load_chain`, `recover_state`) |
| while saving (`save_chain`) | every file is written atomically (temp file, flush, rename); a block file is append-only and idempotent; the next save writes what is missing |
| the state is behind the chain | the missing blocks are replayed and every declared state root is verified |
| the state tip or root does not fit | the state is rebuilt from the blocks |
| a reorganization was cut short | the journal finishes it or undoes it before the chain is read (`reorg_journal`) |
| power loss | the same repair; LevelDB's own log protects the index and the state |

## What is added in this change

* **Unclean shutdown is noticed.** The PID file (`xepayd.pid`) is removed only at a clean shutdown. If
  it is still there at start and the process is gone, the node says so and checks the last
  `TAIL_CHECK_BLOCKS` (6) blocks: hash matches content, heights follow, `previous_hash` links
  (`node/src/crash.rs`, like `-checkblocks` of the reference node). A problem is reported, with the advice to start once with
  `-reindex`; the node does not refuse to start on it. The full check is `xepay verifychain`.
* **Every panic is written down.** `node::crash::install_panic_hook` writes a one-line record
  (`PANIC thread=... at=file:line message=...`) to `debug.log`, then lets the normal message and
  `RUST_BACKTRACE` backtrace appear. Control characters are removed, so peer data cannot forge log lines.
* **Restart after a crash.** `scripts/src/xepayd-keepalive.sh` restarts the node after an abnormal exit,
  with a growing delay (5 s up to 60 s), and stops on a clean exit or on Ctrl+C/SIGTERM. On a server
  use systemd: `contrib/systemd/xepayd.service` has `Restart=on-failure`; Docker uses
  `restart: unless-stopped` (`docker-compose.yml`).

## What is not possible

* A stack overflow is not a panic. Rust cannot catch it, the process aborts. The fixes above remove the known cause;
  a different recursion would still abort the node. Then `debug.log`, `RUST_BACKTRACE=1`
  and `gdb -batch -ex run -ex "bt 40" --args ./xepayd` show where.
* The unclean-shutdown check needs `/proc` (Linux). On other systems the node cannot tell whether
  the old process is gone, and does not run the extra check. The repair at load time does not depend on it.
* Mining work in progress (the block being searched) is lost at a crash. Everything that was mined and connected is kept.

## Provoking a crash on purpose

Waiting for a crash is slow. `scripts/src/xepay-stress-stop.sh <rounds> <mining address>` starts the node with
`XEPAY_TRACE=all`, mines a few blocks (odd rounds) or stops the node in the middle of a long mining run
(even rounds), and repeats. It stops at the first round that exits with a code other than 0, prints a
crash message or does not stop within 60 seconds, and shows the last lines of the node output and of
`trace.log`. A `save_chain start` without a following `save_chain done` in `trace.log` marks a run that
died while saving.

## A fatal memory fault names its code

On Linux, `xepayd` installs a handler for SIGSEGV and SIGBUS (`node/src/segv_trace.rs`). A stack
overflow or another fatal memory fault then writes one `FAULT` line (the first 48 frames of the
faulting stack as raw addresses) and the `FAULT-MAP` lines of the executable to the screen and
to `debug.log`, and the process dies as before. To read the frames as function names:

```
scripts/src/symbolize-crash.py ./xepayd ~/.xepay/debug.log
```

The binary must be the same build that crashed, and must not be stripped.
