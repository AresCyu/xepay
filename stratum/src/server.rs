// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The Stratum server (`docs/STRATUM.md`).
//!
//! Miners connect over plain TCP, say who they are (`mining.authorize` with `<address>.<worker>`),
//! receive jobs (`mining.notify`) and send back nonces (`mining.submit`). The server
//!
//! * builds one template per reward address through the node (`NodeApi`) and shares it between the
//!   connections of that address; a new template is taken when the chain tip moves or after
//!   `job_refresh_secs`;
//! * hands every connection its own part of the nonce space (the extranonce, `job.rs`);
//! * judges shares with the light Xephash verification and tunes the share difficulty of each
//!   connection (`vardiff.rs`);
//! * submits a share that also meets the network target to the node as a block. The reward goes
//!   to the address of the job: this is a solo server, it keeps no account of shares and pays
//!   nobody.
//!
//! The server is exposed to strangers, so every limit is explicit: connections (total and per IP),
//! line length, distinct reward addresses, new-address lookups per minute, bad messages per
//! connection, the time to authorize and the idle time. Nothing here changes consensus: a block is
//! still validated in full by the node.

use crate::ed25519::address;
use crate::stratum::job::{self, Job, ShareKind, NONCE_BITS};
use crate::stratum::lines::LineBuffer;
use crate::stratum::protocol::{
    self, Request, ERR_DUPLICATE, ERR_LOW_DIFFICULTY, ERR_NOT_SUBSCRIBED, ERR_OTHER, ERR_STALE,
    ERR_UNAUTHORIZED,
};
use crate::stratum::source::NodeApi;
use crate::stratum::target;
use crate::stratum::vardiff::VarDiff;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// Jobs a connection may still submit shares for.
const MAX_JOBS: usize = 4;
/// Time a new connection has to authorize.
const AUTH_TIMEOUT: Duration = Duration::from_secs(30);
/// A connection that sends nothing for this long is closed.
const IDLE_TIMEOUT: Duration = Duration::from_secs(1800);
/// Time one write may take.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Time the node has to answer a template or a block (the RPC client has no timeout of its own).
const NODE_TIMEOUT: Duration = Duration::from_secs(20);
/// Time the node has to answer the question for its best block.
const TIP_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the previous share target is still accepted after a change.
const TARGET_GRACE: Duration = Duration::from_secs(15);
/// Bad messages and rejected shares of one connection per minute before it is closed.
const MAX_BAD_PER_MINUTE: u32 = 50;
/// Remembered `(job, nonce)` pairs per connection.
const MAX_SEEN: usize = 4096;
/// Lookups of an address the server has no job for yet, per minute, for the whole server.
const MAX_NEW_ADDRESSES_PER_MINUTE: u32 = 30;

/// Settings of the server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Address and port to listen on, for example `127.0.0.1:3333`.
    pub listen: String,
    /// Most connections at the same time.
    pub max_connections: usize,
    /// Most connections from one IP address (a loopback address is not limited).
    pub max_per_ip: usize,
    /// Most different reward addresses served at the same time.
    pub max_addresses: usize,
    /// A job is renewed after this many seconds even when the tip has not moved (fresh
    /// transactions, fresh timestamp).
    pub job_refresh_secs: u64,
}

impl ServerConfig {
    pub fn new(listen: &str) -> Self {
        ServerConfig {
            listen: listen.to_string(),
            max_connections: 256,
            max_per_ip: 16,
            max_addresses: 64,
            job_refresh_secs: 30,
        }
    }
}

/// Counters, printed once a minute.
#[derive(Default)]
struct Stats {
    shares: AtomicU64,
    rejected: AtomicU64,
    stale: AtomicU64,
    blocks: AtomicU64,
    blocks_refused: AtomicU64,
}

/// Which connection numbers are taken, and how many connections each IP address has.
struct Registry {
    used: Vec<bool>,
    per_ip: HashMap<IpAddr, usize>,
}

impl Registry {
    fn new(max_connections: usize) -> Self {
        Registry {
            used: vec![false; max_connections.clamp(1, 65_535)],
            per_ip: HashMap::new(),
        }
    }

    /// A free connection number (it becomes the extranonce), or `None` when the server is full or
    /// this IP address has too many connections.
    fn register(&mut self, ip: IpAddr, max_per_ip: usize) -> Option<u16> {
        if !ip.is_loopback() && self.per_ip.get(&ip).copied().unwrap_or(0) >= max_per_ip {
            return None;
        }
        let slot = self.used.iter().position(|taken| !*taken)?;
        let id = u16::try_from(slot).ok()?;
        self.used[slot] = true;
        let count = self.per_ip.entry(ip).or_insert(0);
        *count = count.saturating_add(1);
        Some(id)
    }

    fn release(&mut self, ip: IpAddr, id: u16) {
        if let Some(taken) = self.used.get_mut(usize::from(id)) {
            *taken = false;
        }
        let empty = match self.per_ip.get_mut(&ip) {
            Some(count) => {
                *count = count.saturating_sub(1);
                *count == 0
            }
            None => false,
        };
        if empty {
            self.per_ip.remove(&ip);
        }
    }
}

struct Shared<N: NodeApi> {
    node: Arc<N>,
    cfg: ServerConfig,
    registry: Mutex<Registry>,
    /// The job of each reward address (shared by its connections).
    jobs: tokio::sync::Mutex<HashMap<String, Arc<Job>>>,
    /// Counts the changes of the chain tip.
    generation: AtomicU64,
    tip_tx: watch::Sender<u64>,
    job_counter: AtomicU64,
    /// Start of the current minute and the new-address lookups made in it.
    new_lookups: Mutex<(Instant, u32)>,
    stats: Stats,
}

impl<N: NodeApi> Shared<N> {
    fn lock_registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take_new_address_token(&self) -> bool {
        let mut guard = self.new_lookups.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if now.saturating_duration_since(guard.0) >= Duration::from_secs(60) {
            *guard = (now, 0);
        }
        if guard.1 >= MAX_NEW_ADDRESSES_PER_MINUTE {
            return false;
        }
        guard.1 += 1;
        true
    }

    /// The current job for `address`: the cached one while it is fresh, else a new template.
    async fn job_for(&self, address: &str) -> Result<Arc<Job>, String> {
        let mut jobs = self.jobs.lock().await;
        let generation = self.generation.load(Ordering::SeqCst);
        let refresh = Duration::from_secs(self.cfg.job_refresh_secs);
        if let Some(job) = jobs.get(address) {
            if job.generation == generation && job.created.elapsed() < refresh {
                return Ok(Arc::clone(job));
            }
        }
        if !jobs.contains_key(address) {
            if jobs.len() >= self.cfg.max_addresses {
                jobs.retain(|_, j| j.created.elapsed() < refresh.saturating_mul(4));
            }
            if jobs.len() >= self.cfg.max_addresses {
                return Err("too many different reward addresses on this server".to_string());
            }
            if !self.take_new_address_token() {
                return Err("too many new addresses, try again in a minute".to_string());
            }
        }
        let node = Arc::clone(&self.node);
        let owned = address.to_string();
        // A node that does not answer must not keep the lock of the job table for ever.
        let block = match tokio::time::timeout(
            NODE_TIMEOUT,
            tokio::task::spawn_blocking(move || node.template(&owned)),
        )
        .await
        {
            Ok(joined) => joined.map_err(|e| format!("template task failed: {}", e))??,
            Err(_) => return Err("the node did not answer in time".to_string()),
        };
        let id = format!("{:x}", self.job_counter.fetch_add(1, Ordering::SeqCst) + 1);
        let mut job = Job::from_block(id, block)?;
        job.generation = generation;
        let job = Arc::new(job);
        jobs.insert(address.to_string(), Arc::clone(&job));
        Ok(job)
    }
}

/// Gives the connection number back when the connection ends.
struct ConnGuard<N: NodeApi> {
    shared: Arc<Shared<N>>,
    ip: IpAddr,
    id: u16,
}

impl<N: NodeApi> Drop for ConnGuard<N> {
    fn drop(&mut self) {
        self.shared.lock_registry().release(self.ip, self.id);
    }
}

/// State of one connection.
struct Conn {
    extranonce: u16,
    started: Instant,
    last_line: Instant,
    subscribed: bool,
    /// Reward address and worker name, once authorized.
    user: Option<(String, String)>,
    jobs: VecDeque<Arc<Job>>,
    seen: HashSet<(String, u64)>,
    share_target: [u8; 32],
    previous_target: Option<([u8; 32], Instant)>,
    vardiff: VarDiff,
    bad: u32,
    bad_window: Instant,
    /// Tip generation of the newest job.
    job_generation: u64,
    last_notify: Instant,
    out: Vec<String>,
}

impl Conn {
    fn new(extranonce: u16) -> Self {
        let now = Instant::now();
        Conn {
            extranonce,
            started: now,
            last_line: now,
            subscribed: false,
            user: None,
            jobs: VecDeque::new(),
            seen: HashSet::new(),
            share_target: [0u8; 32],
            previous_target: None,
            vardiff: VarDiff::new(now),
            bad: 0,
            bad_window: now,
            job_generation: 0,
            last_notify: now,
            out: Vec::new(),
        }
    }

    fn reply_err(&mut self, id: &Value, code: i64, message: &str) {
        self.out.push(protocol::response_err(id, code, message));
    }

    fn reject(&mut self, id: &Value, code: i64, message: &str) {
        self.bad = self.bad.saturating_add(1);
        self.reply_err(id, code, message);
    }

    /// The share target in force now (the previous one is still accepted for a moment).
    fn effective_target(&self) -> [u8; 32] {
        match &self.previous_target {
            Some((old, since)) if since.elapsed() < TARGET_GRACE => {
                target::easier(&self.share_target, old)
            }
            _ => self.share_target,
        }
    }

    /// Work out the share target for `job` and tell the miner when it changed.
    fn apply_share_target(&mut self, job: &Job) {
        let limit = crate::blockchain::pow_limit_bytes();
        let shifted = target::shl_capped(&job.network_target, self.vardiff.shift(), &limit);
        // A share is never harder than a block.
        let share = target::easier(&shifted, &job.network_target);
        if share == self.share_target {
            return;
        }
        if !target::is_zero(&self.share_target) {
            self.previous_target = Some((self.share_target, Instant::now()));
        }
        self.share_target = share;
        self.out.push(protocol::notification(
            "mining.set_target",
            vec![json!(target::to_hex(&share))],
        ));
    }

    /// Send a job to the miner. `clean` tells it to drop every earlier job.
    fn install_job(&mut self, job: Arc<Job>, clean: bool) {
        self.apply_share_target(&job);
        if clean {
            self.jobs.clear();
            self.seen.clear();
        }
        self.jobs.push_back(Arc::clone(&job));
        while self.jobs.len() > MAX_JOBS {
            self.jobs.pop_front();
        }
        self.out.push(protocol::notification(
            "mining.notify",
            vec![
                json!(job.id),
                json!(job.height),
                json!(hex::encode(job.seal)),
                json!(format!("{:08x}", job.nbits)),
                json!(clean),
                json!(target::to_hex(&job.network_target)),
            ],
        ));
        self.job_generation = job.generation;
        self.last_notify = Instant::now();
    }

    /// Give the miner new work when the tip moved or the job is old.
    async fn refresh_job<N: NodeApi>(&mut self, shared: &Shared<N>) {
        let address = match &self.user {
            Some((address, _)) => address.clone(),
            None => return,
        };
        let generation = shared.generation.load(Ordering::SeqCst);
        let tip_moved = self.job_generation != generation;
        let old = self.last_notify.elapsed() >= Duration::from_secs(shared.cfg.job_refresh_secs);
        if !tip_moved && !old {
            return;
        }
        match shared.job_for(&address).await {
            Ok(job) => {
                let same = self.jobs.back().is_some_and(|j| j.id == job.id);
                if tip_moved {
                    self.install_job(job, true);
                } else if !same {
                    self.install_job(job, false);
                } else {
                    self.last_notify = Instant::now();
                }
            }
            Err(e) => {
                println!("[stratum] no new work for a connection: {}", e);
                if !tip_moved {
                    self.last_notify = Instant::now();
                }
            }
        }
    }

    /// Handle one line. Returns false when the connection must be closed.
    async fn on_line<N: NodeApi>(&mut self, shared: &Shared<N>, line: &str) -> bool {
        self.last_line = Instant::now();
        let request = match protocol::parse_request(line) {
            Ok(r) => r,
            Err(e) => {
                self.reject(&Value::Null, ERR_OTHER, &e);
                return self.bad < MAX_BAD_PER_MINUTE;
            }
        };
        let keep = match request.method.as_str() {
            "mining.subscribe" => {
                self.subscribe(&request);
                true
            }
            "mining.authorize" => self.authorize(shared, &request).await,
            "mining.submit" => {
                self.submit(shared, &request).await;
                true
            }
            _ => {
                self.reject(&request.id, ERR_OTHER, "unknown method");
                true
            }
        };
        keep && self.bad < MAX_BAD_PER_MINUTE
    }

    fn subscribe(&mut self, request: &Request) {
        self.subscribed = true;
        self.out.push(protocol::response_ok(
            &request.id,
            json!({
                "extranonce": protocol::format_extranonce(self.extranonce),
                "nonce_bits": NONCE_BITS,
                "algo": "xephash1",
            }),
        ));
    }

    async fn authorize<N: NodeApi>(&mut self, shared: &Shared<N>, request: &Request) -> bool {
        if !self.subscribed {
            self.reject(&request.id, ERR_NOT_SUBSCRIBED, "subscribe first");
            return true;
        }
        if self.user.is_some() {
            self.reject(&request.id, ERR_OTHER, "already authorized");
            return true;
        }
        let user = match request.params.first().and_then(Value::as_str) {
            Some(u) => u,
            None => {
                self.reply_err(
                    &request.id,
                    ERR_UNAUTHORIZED,
                    "authorize needs [user, password]",
                );
                return false;
            }
        };
        let (reward_address, worker) = match protocol::split_user(user) {
            Some(parts) => parts,
            None => {
                self.reply_err(
                    &request.id,
                    ERR_UNAUTHORIZED,
                    "the user name must be <address>.<worker>",
                );
                return false;
            }
        };
        if !(address::verify_bech32_address(&reward_address)
            || address::verify_legacy_address(&reward_address))
        {
            self.reply_err(&request.id, ERR_UNAUTHORIZED, "not a valid address");
            return false;
        }
        let job = match shared.job_for(&reward_address).await {
            Ok(job) => job,
            Err(e) => {
                self.reply_err(&request.id, ERR_UNAUTHORIZED, &format!("no work: {}", e));
                return false;
            }
        };
        println!("[stratum] {}.{} authorized", reward_address, worker);
        self.user = Some((reward_address, worker));
        self.out
            .push(protocol::response_ok(&request.id, json!(true)));
        self.install_job(job, true);
        true
    }

    async fn submit<N: NodeApi>(&mut self, shared: &Shared<N>, request: &Request) {
        let (reward_address, worker) = match &self.user {
            Some((a, w)) => (a.clone(), w.clone()),
            None => {
                self.reject(&request.id, ERR_UNAUTHORIZED, "authorize first");
                return;
            }
        };
        let (job_id, nonce_text) = match (
            request.params.get(1).and_then(Value::as_str),
            request.params.get(2).and_then(Value::as_str),
        ) {
            (Some(j), Some(n)) => (j, n),
            _ => {
                self.reject(&request.id, ERR_OTHER, "submit needs [user, job, nonce]");
                return;
            }
        };
        let nonce = match protocol::parse_nonce(nonce_text) {
            Some(n) => n,
            None => {
                self.reject(&request.id, ERR_OTHER, "the nonce is 16 hex characters");
                return;
            }
        };
        if !job::nonce_in_range(self.extranonce, nonce) {
            self.reject(
                &request.id,
                ERR_OTHER,
                "the nonce is outside the range of this connection",
            );
            return;
        }
        let job = match self.jobs.iter().find(|j| j.id == job_id) {
            Some(j) => Arc::clone(j),
            None => {
                shared.stats.stale.fetch_add(1, Ordering::Relaxed);
                self.reply_err(&request.id, ERR_STALE, "stale or unknown job");
                return;
            }
        };
        if self.seen.len() >= MAX_SEEN {
            self.seen.clear();
        }
        if !self.seen.insert((job.id.clone(), nonce)) {
            self.reject(&request.id, ERR_DUPLICATE, "duplicate share");
            return;
        }
        let share_target = self.effective_target();
        let hashed = Arc::clone(&job);
        let kind = match tokio::task::spawn_blocking(move || hashed.evaluate(nonce, &share_target))
            .await
        {
            Ok(Ok(kind)) => kind,
            Ok(Err(e)) => {
                self.reply_err(&request.id, ERR_OTHER, &format!("cannot verify: {}", e));
                return;
            }
            Err(e) => {
                self.reply_err(
                    &request.id,
                    ERR_OTHER,
                    &format!("verification failed: {}", e),
                );
                return;
            }
        };
        match kind {
            ShareKind::Low => {
                shared.stats.rejected.fetch_add(1, Ordering::Relaxed);
                self.reject(
                    &request.id,
                    ERR_LOW_DIFFICULTY,
                    "the share does not meet the target",
                );
            }
            ShareKind::Share => {
                shared.stats.shares.fetch_add(1, Ordering::Relaxed);
                self.vardiff.record_share();
                self.out
                    .push(protocol::response_ok(&request.id, json!(true)));
            }
            ShareKind::Block => {
                shared.stats.shares.fetch_add(1, Ordering::Relaxed);
                self.vardiff.record_share();
                let block = job.block_with_nonce(nonce);
                let node = Arc::clone(&shared.node);
                let verdict = match tokio::time::timeout(
                    NODE_TIMEOUT,
                    tokio::task::spawn_blocking(move || node.submit(&block)),
                )
                .await
                {
                    Ok(joined) => joined,
                    Err(_) => {
                        self.reply_err(&request.id, ERR_OTHER, "the node did not answer in time");
                        return;
                    }
                };
                match verdict {
                    Ok(Ok(note)) => {
                        shared.stats.blocks.fetch_add(1, Ordering::Relaxed);
                        println!(
                            "[stratum] block found by {}.{}: {}",
                            reward_address, worker, note
                        );
                        self.out
                            .push(protocol::response_ok(&request.id, json!(true)));
                    }
                    Ok(Err(e)) => {
                        shared.stats.blocks_refused.fetch_add(1, Ordering::Relaxed);
                        println!(
                            "[stratum] the node refused a block of {}.{}: {}",
                            reward_address, worker, e
                        );
                        self.reply_err(
                            &request.id,
                            ERR_OTHER,
                            &format!("block refused by the node: {}", e),
                        );
                    }
                    Err(e) => {
                        self.reply_err(
                            &request.id,
                            ERR_OTHER,
                            &format!("block submission failed: {}", e),
                        );
                    }
                }
            }
        }
    }

    /// Every few seconds: time limits, share difficulty, fresh work. False closes the connection.
    async fn on_tick<N: NodeApi>(&mut self, shared: &Shared<N>) -> bool {
        let now = Instant::now();
        if self.user.is_none() {
            return now.saturating_duration_since(self.started) <= AUTH_TIMEOUT;
        }
        if now.saturating_duration_since(self.last_line) > IDLE_TIMEOUT {
            return false;
        }
        if now.saturating_duration_since(self.bad_window) >= Duration::from_secs(60) {
            self.bad = 0;
            self.bad_window = now;
        }
        if self.vardiff.tick(now).is_some() {
            if let Some(job) = self.jobs.back().cloned() {
                self.apply_share_target(&job);
            }
        }
        self.refresh_job(shared).await;
        true
    }
}

async fn serve_connection<N: NodeApi>(shared: Arc<Shared<N>>, stream: TcpStream, extranonce: u16) {
    let _ = stream.set_nodelay(true);
    let (mut reader, mut writer) = stream.into_split();
    let shared: &Shared<N> = &shared;
    let mut conn = Conn::new(extranonce);
    let mut lines = LineBuffer::new(protocol::MAX_LINE);
    let mut chunk = [0u8; 1024];
    let mut tip_rx = shared.tip_tx.subscribe();
    let mut ticker = tokio::time::interval(Duration::from_secs(5));
    'connection: loop {
        let keep = tokio::select! {
            read = reader.read(&mut chunk) => match read {
                Ok(n) if n > 0 => {
                    lines.push(&chunk[..n]);
                    let mut keep = true;
                    loop {
                        match lines.next_line() {
                            Ok(Some(line)) => {
                                if line.trim().is_empty() {
                                    continue;
                                }
                                if !conn.on_line(shared, &line).await {
                                    keep = false;
                                    break;
                                }
                            }
                            Ok(None) => break,
                            Err(_) => {
                                keep = false;
                                break;
                            }
                        }
                    }
                    keep
                }
                _ => false,
            },
            changed = tip_rx.changed() => {
                if changed.is_err() {
                    false
                } else {
                    conn.refresh_job(shared).await;
                    true
                }
            },
            _ = ticker.tick() => conn.on_tick(shared).await,
        };
        for message in std::mem::take(&mut conn.out) {
            match tokio::time::timeout(WRITE_TIMEOUT, writer.write_all(message.as_bytes())).await {
                Ok(Ok(())) => {}
                _ => break 'connection,
            }
        }
        if !keep {
            break;
        }
    }
}

/// Watches the node: a new best block bumps the generation, which makes every connection ask for
/// new work. Also prints the counters once a minute.
async fn watch_tip<N: NodeApi>(shared: Arc<Shared<N>>) {
    let mut last: Option<String> = None;
    let mut seconds = 0u64;
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let node = Arc::clone(&shared.node);
        let asked = tokio::time::timeout(
            TIP_TIMEOUT,
            tokio::task::spawn_blocking(move || node.best_hash()),
        )
        .await;
        if let Ok(Ok(Ok(hash))) = asked {
            if last.as_deref() != Some(hash.as_str()) {
                if last.is_some() {
                    let generation = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
                    let _ = shared.tip_tx.send(generation);
                }
                last = Some(hash);
            }
        }
        seconds += 1;
        if seconds.is_multiple_of(60) {
            let connections = shared.lock_registry().used.iter().filter(|u| **u).count();
            println!(
                "[stratum] connections={} shares={} rejected={} stale={} blocks={} refused={}",
                connections,
                shared.stats.shares.load(Ordering::Relaxed),
                shared.stats.rejected.load(Ordering::Relaxed),
                shared.stats.stale.load(Ordering::Relaxed),
                shared.stats.blocks.load(Ordering::Relaxed),
                shared.stats.blocks_refused.load(Ordering::Relaxed),
            );
        }
    }
}

/// Open the listening socket.
pub async fn bind(cfg: &ServerConfig) -> io::Result<TcpListener> {
    TcpListener::bind(&cfg.listen).await
}

/// Serve miners on `listener` for ever.
pub async fn serve<N: NodeApi>(
    listener: TcpListener,
    node: Arc<N>,
    cfg: ServerConfig,
) -> io::Result<()> {
    let (tip_tx, _first_receiver) = watch::channel(0u64);
    let shared = Arc::new(Shared {
        node,
        registry: Mutex::new(Registry::new(cfg.max_connections)),
        cfg,
        jobs: tokio::sync::Mutex::new(HashMap::new()),
        generation: AtomicU64::new(0),
        tip_tx,
        job_counter: AtomicU64::new(0),
        new_lookups: Mutex::new((Instant::now(), 0)),
        stats: Stats::default(),
    });
    tokio::spawn(watch_tip(Arc::clone(&shared)));
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                println!("[stratum] accept failed: {}", e);
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let registered = shared
            .lock_registry()
            .register(peer.ip(), shared.cfg.max_per_ip);
        let id = match registered {
            Some(id) => id,
            None => continue, // full, or too many from this address: the socket is dropped
        };
        let guard = ConnGuard {
            shared: Arc::clone(&shared),
            ip: peer.ip(),
            id,
        };
        let for_task = Arc::clone(&shared);
        tokio::spawn(async move {
            let _guard = guard;
            serve_connection(for_task, stream, id).await;
        });
    }
}

/// Bind and serve.
pub async fn run<N: NodeApi>(node: Arc<N>, cfg: ServerConfig) -> io::Result<()> {
    let listener = bind(&cfg).await?;
    println!("[stratum] listening on {}", cfg.listen);
    serve(listener, node, cfg).await
}
