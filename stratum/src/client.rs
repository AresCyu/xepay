// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The Stratum client: a CPU miner that takes its work from a Stratum server instead of the RPC
//! of a node (`xepay-miner` with `XEPC_STRATUM_CONNECT`, `docs/STRATUM.md`).
//!
//! The client logs in as `<address>.<worker>`, receives jobs, and every thread searches its own
//! slice of the nonce space (thread `t` of `T` tries `t, t + T, t + 2T, ...` inside the range
//! the server gave to this connection). A nonce that meets the share target is sent back at once.
//! When the connection breaks the client waits a few seconds and connects again.

use crate::stratum::job::{nonce_base, NONCE_BITS};
use crate::stratum::lines::LineBuffer;
use crate::stratum::protocol::{self, ServerMessage};
use crate::stratum::target;
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Ids of the requests that are not a share.
const SUBSCRIBE_ID: u64 = 1;
const AUTHORIZE_ID: u64 = 2;
/// The ids of the shares start here.
const FIRST_SHARE_ID: u64 = 100;
/// Time the server has to answer the login.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
/// Time between two lines of progress.
const REPORT_EVERY: Duration = Duration::from_secs(30);

/// Settings of the client.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// `host:port` of the server.
    pub server: String,
    /// Address that receives the block reward.
    pub address: String,
    /// Name of this miner (letters, digits, `-`, `_`).
    pub worker: String,
    /// Number of mining threads.
    pub threads: usize,
}

/// One job as the server sent it.
struct Work {
    id: String,
    height: u64,
    seal: [u8; 32],
    network_target: [u8; 32],
}

struct Shared {
    user: String,
    work: Mutex<Option<Arc<Work>>>,
    /// Raised at every new job: the threads start over.
    generation: AtomicU64,
    share_target: Mutex<[u8; 32]>,
    stop: AtomicBool,
    hashes: AtomicU64,
    accepted: AtomicU64,
    rejected: AtomicU64,
    next_id: AtomicU64,
    writer: Mutex<TcpStream>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads server lines from a socket that has a read timeout.
struct Reader {
    stream: TcpStream,
    lines: LineBuffer,
}

impl Reader {
    /// The next message, or `None` when nothing arrived within the read timeout.
    fn next_message(&mut self) -> io::Result<Option<ServerMessage>> {
        loop {
            match self.lines.next_line() {
                Ok(Some(line)) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    return protocol::parse_server_message(&line)
                        .map(Some)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
                }
                Ok(None) => {}
                Err(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "a line from the server is too long or not text",
                    ))
                }
            }
            let mut chunk = [0u8; 1024];
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the server closed the connection",
                    ))
                }
                Ok(n) => self.lines.push(&chunk[..n]),
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::TimedOut =>
                {
                    return Ok(None)
                }
                Err(e) => return Err(e),
            }
        }
    }
}

/// What the login learned.
#[derive(Default)]
struct Login {
    extranonce: Option<u16>,
    authorized: bool,
}

fn parse_work(params: &[Value]) -> Option<Work> {
    Some(Work {
        id: params.first()?.as_str()?.to_string(),
        height: params.get(1)?.as_u64()?,
        seal: target::from_hex(params.get(2)?.as_str()?)?,
        network_target: target::from_hex(params.get(5)?.as_str()?)?,
    })
}

/// React to one message of the server.
fn apply(shared: &Shared, message: ServerMessage, login: &mut Login) -> Result<(), String> {
    match message {
        ServerMessage::Notify { method, params } => {
            if method == "mining.set_target" {
                if let Some(t) = params
                    .first()
                    .and_then(Value::as_str)
                    .and_then(target::from_hex)
                {
                    *lock(&shared.share_target) = t;
                }
            } else if method == "mining.notify" {
                if let Some(work) = parse_work(&params) {
                    *lock(&shared.work) = Some(Arc::new(work));
                    shared.generation.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
        ServerMessage::Response { id, result, error } => {
            let id = id.as_u64().unwrap_or(0);
            if id == SUBSCRIBE_ID {
                if let Some((_, text)) = error {
                    return Err(format!("subscribe refused: {}", text));
                }
                login.extranonce = result["extranonce"]
                    .as_str()
                    .and_then(protocol::parse_extranonce);
                if login.extranonce.is_none() {
                    return Err("the server sent no extranonce".to_string());
                }
            } else if id == AUTHORIZE_ID {
                if let Some((_, text)) = error {
                    return Err(format!("login refused: {}", text));
                }
                login.authorized = result.as_bool().unwrap_or(false);
            } else if id >= FIRST_SHARE_ID {
                match error {
                    None => {
                        shared.accepted.fetch_add(1, Ordering::Relaxed);
                    }
                    Some((_, text)) => {
                        shared.rejected.fetch_add(1, Ordering::Relaxed);
                        println!("[miner] share rejected: {}", text);
                    }
                }
            }
        }
    }
    Ok(())
}

fn send(shared: &Shared, line: &str) {
    let mut writer = lock(&shared.writer);
    // A failed write shows up as a failed read in the main loop; nothing to do here.
    let _ = writer.write_all(line.as_bytes());
}

/// One search thread.
fn search(shared: &Shared, index: u64, threads: u64, extranonce: u16) {
    let engine = match crate::pow::xephash_engine() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("[miner] xephash unavailable: {}", e);
            return;
        }
    };
    while !shared.stop.load(Ordering::SeqCst) {
        let generation = shared.generation.load(Ordering::SeqCst);
        let current = lock(&shared.work).clone();
        let work = match current {
            Some(w) => w,
            None => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        // The full dataset makes a hash much faster; the first thread builds it, the others wait.
        let dataset = match engine.full_dataset(work.height, threads as usize) {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("[miner] full dataset unavailable ({}); using light mode", e);
                None
            }
        };
        let mut share_target = *lock(&shared.share_target);
        let mut counter = index;
        let mut done = 0u64;
        loop {
            if shared.stop.load(Ordering::SeqCst)
                || generation != shared.generation.load(Ordering::SeqCst)
            {
                break;
            }
            if counter >> NONCE_BITS != 0 {
                // This thread has used up its range; wait for the next job.
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let nonce = nonce_base(extranonce) | counter;
            let hashed = match &dataset {
                Some(d) => xepay_crypto::xephash::hashimoto_full(d, &work.seal, nonce),
                None => engine.verify(work.height, &work.seal, nonce),
            };
            match hashed {
                Ok(out) => {
                    if xepay_crypto::xephash::meets_target(&out.result, &share_target) {
                        if xepay_crypto::xephash::meets_target(&out.result, &work.network_target) {
                            println!("[miner] block found at height {}", work.height);
                        }
                        let id = shared.next_id.fetch_add(1, Ordering::SeqCst);
                        let line = protocol::request_line(
                            id,
                            "mining.submit",
                            vec![
                                json!(shared.user),
                                json!(work.id),
                                json!(protocol::format_nonce(nonce)),
                            ],
                        );
                        send(shared, &line);
                    }
                }
                Err(e) => {
                    eprintln!("[miner] hashing failed: {}", e);
                    std::thread::sleep(Duration::from_secs(1));
                    break;
                }
            }
            counter = counter.checked_add(threads).unwrap_or(u64::MAX);
            done += 1;
            if done.is_multiple_of(256) {
                shared.hashes.fetch_add(256, Ordering::Relaxed);
                share_target = *lock(&shared.share_target);
            }
        }
    }
}

/// Read the server until the connection breaks; print the progress now and then.
fn drive(shared: &Shared, reader: &mut Reader, login: &mut Login) -> io::Result<()> {
    let mut last_report = Instant::now();
    let mut last_hashes = 0u64;
    loop {
        if let Some(message) = reader.next_message()? {
            apply(shared, message, login).map_err(io::Error::other)?;
        }
        if last_report.elapsed() >= REPORT_EVERY {
            let hashes = shared.hashes.load(Ordering::Relaxed);
            let seconds = last_report.elapsed().as_secs_f64();
            let rate = hashes.saturating_sub(last_hashes) as f64 / seconds;
            println!(
                "[miner] {:.0} H/s, shares accepted {} rejected {}",
                rate,
                shared.accepted.load(Ordering::Relaxed),
                shared.rejected.load(Ordering::Relaxed)
            );
            last_hashes = hashes;
            last_report = Instant::now();
        }
    }
}

/// Connect, log in and mine until the connection breaks.
fn session(cfg: &ClientConfig) -> io::Result<()> {
    let stream = TcpStream::connect(&cfg.server)?;
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let writer = stream.try_clone()?;
    let mut reader = Reader {
        stream,
        lines: LineBuffer::new(protocol::MAX_LINE),
    };
    let shared = Shared {
        user: format!("{}.{}", cfg.address, cfg.worker),
        work: Mutex::new(None),
        generation: AtomicU64::new(0),
        share_target: Mutex::new([0u8; 32]),
        stop: AtomicBool::new(false),
        hashes: AtomicU64::new(0),
        accepted: AtomicU64::new(0),
        rejected: AtomicU64::new(0),
        next_id: AtomicU64::new(FIRST_SHARE_ID),
        writer: Mutex::new(writer),
    };
    send(
        &shared,
        &protocol::request_line(
            SUBSCRIBE_ID,
            "mining.subscribe",
            vec![json!(format!("xepay-miner/{}", crate::version::VERSION))],
        ),
    );
    send(
        &shared,
        &protocol::request_line(
            AUTHORIZE_ID,
            "mining.authorize",
            vec![json!(shared.user), json!("x")],
        ),
    );

    // Login: wait for the extranonce, the answer and the first job.
    let mut login = Login::default();
    let started = Instant::now();
    while !(login.extranonce.is_some() && login.authorized && lock(&shared.work).is_some()) {
        if started.elapsed() > LOGIN_TIMEOUT {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the login took too long",
            ));
        }
        if let Some(message) = reader.next_message()? {
            apply(&shared, message, &mut login).map_err(io::Error::other)?;
        }
    }
    let extranonce = login.extranonce.unwrap_or(0);
    let threads = cfg.threads.clamp(1, 64) as u64;
    println!(
        "[miner] logged in to {} as {} (extranonce {}), {} threads",
        cfg.server,
        shared.user,
        protocol::format_extranonce(extranonce),
        threads
    );

    let shared_ref = &shared;
    std::thread::scope(|scope| {
        for index in 0..threads {
            scope.spawn(move || search(shared_ref, index, threads, extranonce));
        }
        let outcome = drive(shared_ref, &mut reader, &mut login);
        shared_ref.stop.store(true, Ordering::SeqCst);
        outcome
    })
}

/// Mine through the server for ever; reconnects after an error.
pub fn run(cfg: &ClientConfig) -> ! {
    loop {
        match session(cfg) {
            Ok(()) => println!("[miner] the session ended"),
            Err(e) => println!("[miner] {}", e),
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}
