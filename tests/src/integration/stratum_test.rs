// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The Stratum server and client (`stratum/`, `docs/STRATUM.md`): the pure parts, and the server
//! over a real TCP connection with a made-up node.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;
use xepay::block::Block;
use xepay::ed25519::{address, keypair::KeyPair};
use xepay::pow;
use xepay::stratum::job::{judge, nonce_base, nonce_in_range, Job, ShareKind};
use xepay::stratum::lines::{LineBuffer, LineError};
use xepay::stratum::protocol::{self, ServerMessage};
use xepay::stratum::server::{self, ServerConfig};
use xepay::stratum::source::{block_from_template, NodeApi};
use xepay::stratum::target;
use xepay::stratum::vardiff::{
    VarDiff, INITIAL_SHIFT, MAX_STEP, TARGET_SECS_PER_SHARE, WINDOW_SECS,
};

/// A target with only the lowest byte set.
fn low(value: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[31] = value;
    out
}

fn miner_address() -> String {
    let kp = KeyPair::generate().expect("keypair");
    address::address_from_public_key_bech32(&kp.public_key).expect("address")
}

// ---- targets ----

#[test]
fn a_target_is_shifted_left_bit_by_bit() {
    let limit = [0xffu8; 32];
    // 1 << 8 moves the byte
    let mut want = [0u8; 32];
    want[30] = 1;
    assert_eq!(target::shl_capped(&low(1), 8, &limit), want);
    // 0x81 << 3 = 0x0408 crosses a byte border
    let mut want = [0u8; 32];
    want[30] = 0x04;
    want[31] = 0x08;
    assert_eq!(target::shl_capped(&low(0x81), 3, &limit), want);
    assert_eq!(target::shl_capped(&low(0x81), 0, &limit), low(0x81));
}

#[test]
fn a_shifted_target_never_passes_the_limit_or_overflows() {
    // above the limit: the limit
    assert_eq!(target::shl_capped(&low(1), 3, &low(5)), low(5));
    // a target already above the limit is capped without a shift
    assert_eq!(target::shl_capped(&low(9), 0, &low(5)), low(5));
    // a set bit would be pushed out: the limit, not a wrapped value
    let mut top = [0u8; 32];
    top[0] = 0x80;
    assert_eq!(target::shl_capped(&top, 1, &low(7)), low(7));
    assert_eq!(target::shl_capped(&low(1), 256, &low(7)), low(7));
    // zero stays zero
    assert_eq!(target::shl_capped(&[0u8; 32], 12, &low(7)), [0u8; 32]);
}

#[test]
fn leading_zero_bits_count_from_the_top() {
    assert_eq!(target::leading_zero_bits(&[0u8; 32]), 256);
    assert_eq!(target::leading_zero_bits(&low(1)), 255);
    let mut top = [0u8; 32];
    top[0] = 0x10;
    assert_eq!(target::leading_zero_bits(&top), 3);
}

#[test]
fn a_target_goes_through_hex_and_bad_hex_is_refused() {
    let mut t = [0u8; 32];
    t[3] = 0xab;
    t[31] = 0x01;
    let text = target::to_hex(&t);
    assert_eq!(text.len(), 64);
    assert_eq!(target::from_hex(&text), Some(t));
    assert_eq!(target::from_hex("abcd"), None);
    assert_eq!(target::from_hex(&"zz".repeat(32)), None);
    assert_eq!(target::easier(&low(3), &low(9)), low(9));
}

// ---- lines ----

#[test]
fn lines_come_out_whole_and_in_order() {
    let mut buf = LineBuffer::new(64);
    buf.push(b"one\r\ntw");
    assert_eq!(buf.next_line(), Ok(Some("one".to_string())));
    assert_eq!(buf.next_line(), Ok(None));
    buf.push(b"o\nthree\n");
    assert_eq!(buf.next_line(), Ok(Some("two".to_string())));
    assert_eq!(buf.next_line(), Ok(Some("three".to_string())));
    assert_eq!(buf.next_line(), Ok(None));
    assert_eq!(buf.pending(), 0);
}

#[test]
fn a_line_that_never_ends_or_is_not_text_is_refused() {
    let mut buf = LineBuffer::new(8);
    buf.push(b"123456789");
    assert_eq!(buf.next_line(), Err(LineError::TooLong));
    let mut buf = LineBuffer::new(8);
    buf.push(b"123456789\n");
    assert_eq!(buf.next_line(), Err(LineError::TooLong));
    let mut buf = LineBuffer::new(8);
    buf.push(&[0xff, 0xfe, b'\n']);
    assert_eq!(buf.next_line(), Err(LineError::NotUtf8));
}

// ---- protocol ----

#[test]
fn a_request_is_parsed_and_a_bad_one_is_refused() {
    let r = protocol::parse_request(r#"{"id":7,"method":"mining.submit","params":["a","b","c"]}"#)
        .expect("request");
    assert_eq!(r.method, "mining.submit");
    assert_eq!(r.id, json!(7));
    assert_eq!(r.params.len(), 3);
    // no params is an empty list, a null id is allowed
    let r = protocol::parse_request(r#"{"method":"mining.subscribe"}"#).expect("request");
    assert_eq!(r.params.len(), 0);
    assert_eq!(r.id, Value::Null);
    for bad in [
        "not json",
        "[1,2]",
        r#"{"id":1}"#,
        r#"{"id":1,"method":""}"#,
        r#"{"id":[1],"method":"x"}"#,
        r#"{"id":1,"method":"x","params":"nope"}"#,
        r#"{"id":1,"method":"x","params":[1,2,3,4,5,6,7,8,9]}"#,
    ] {
        assert!(
            protocol::parse_request(bad).is_err_and(|e| !e.is_empty()),
            "{}",
            bad
        );
    }
    let long = format!(
        r#"{{"id":1,"method":"{}"}}"#,
        "m".repeat(protocol::MAX_NAME + 1)
    );
    assert_eq!(
        protocol::parse_request(&long).expect_err("a long method name"),
        "bad method name"
    );
}

#[test]
fn the_messages_of_the_server_are_one_line_each_and_read_back() {
    let ok = protocol::response_ok(&json!(1), json!(true));
    assert!(ok.ends_with('\n'));
    assert_eq!(ok.matches('\n').count(), 1);
    let err = protocol::response_err(&json!(2), protocol::ERR_STALE, "stale");
    match protocol::parse_server_message(err.trim_end()).expect("response") {
        ServerMessage::Response { id, error, .. } => {
            assert_eq!(id, json!(2));
            assert_eq!(error, Some((protocol::ERR_STALE, "stale".to_string())));
        }
        other => panic!("not a response: {:?}", other),
    }
    let note = protocol::notification("mining.set_target", vec![json!("00")]);
    match protocol::parse_server_message(note.trim_end()).expect("notification") {
        ServerMessage::Notify { method, params } => {
            assert_eq!(method, "mining.set_target");
            assert_eq!(params, vec![json!("00")]);
        }
        other => panic!("not a notification: {:?}", other),
    }
    // an error text is cut short
    let long = protocol::response_err(&json!(1), 20, &"x".repeat(1000));
    assert!(long.len() < 300);
}

#[test]
fn a_user_name_is_an_address_and_a_clean_worker_name() {
    assert_eq!(
        protocol::split_user("abc123.rig-1_a"),
        Some(("abc123".to_string(), "rig-1_a".to_string()))
    );
    assert_eq!(
        protocol::split_user("abc123"),
        Some(("abc123".to_string(), "default".to_string()))
    );
    for bad in [
        "",
        ".rig",
        "abc.",
        "ab c.rig",
        "abc.ri g",
        "abc.rig.x",
        "a-b.rig",
    ] {
        assert_eq!(protocol::split_user(bad), None, "{:?}", bad);
    }
    assert_eq!(protocol::split_user(&format!("a.{}", "w".repeat(33))), None);
    assert_eq!(protocol::split_user(&"a".repeat(129)), None);
}

#[test]
fn nonces_and_extranonces_have_a_fixed_width() {
    assert_eq!(protocol::format_nonce(255), "00000000000000ff");
    assert_eq!(protocol::parse_nonce("00000000000000ff"), Some(255));
    assert_eq!(protocol::parse_nonce("ff"), None);
    assert_eq!(protocol::parse_nonce("zzzzzzzzzzzzzzzz"), None);
    assert_eq!(protocol::parse_nonce("+000000000000001"), None);
    assert_eq!(protocol::format_extranonce(3), "0003");
    assert_eq!(protocol::parse_extranonce("0003"), Some(3));
    assert_eq!(protocol::parse_extranonce("3"), None);
}

// ---- share difficulty ----

#[test]
fn the_share_difficulty_follows_the_speed_of_the_miner() {
    let t0 = Instant::now();
    let mut v = VarDiff::new(t0);
    assert_eq!(v.shift(), INITIAL_SHIFT);
    // the window is not over yet
    assert_eq!(v.tick(t0 + Duration::from_secs(WINDOW_SECS - 1)), None);
    // no share for a whole window: much easier, but by at most MAX_STEP bits
    let t1 = t0 + Duration::from_secs(WINDOW_SECS);
    assert_eq!(v.tick(t1), Some(INITIAL_SHIFT + MAX_STEP as u32));
    // the right speed: unchanged
    for _ in 0..(WINDOW_SECS / TARGET_SECS_PER_SHARE) {
        v.record_share();
    }
    let t2 = t1 + Duration::from_secs(WINDOW_SECS);
    assert_eq!(v.tick(t2), None);
    // far too many shares: harder, again by at most MAX_STEP bits
    for _ in 0..600 {
        v.record_share();
    }
    let t3 = t2 + Duration::from_secs(WINDOW_SECS);
    assert_eq!(v.tick(t3), Some(INITIAL_SHIFT));
}

#[test]
fn the_share_difficulty_stops_at_the_hardest_value() {
    let t0 = Instant::now();
    let mut v = VarDiff::new(t0);
    let mut now = t0;
    let mut seen = Vec::new();
    for _ in 0..5 {
        for _ in 0..1000 {
            v.record_share();
        }
        now += Duration::from_secs(WINDOW_SECS);
        seen.push(v.tick(now));
    }
    // 10 -> 6 -> 2 -> 0, then nothing to change
    assert_eq!(seen, vec![Some(6), Some(2), Some(0), None, None]);
    assert_eq!(v.shift(), 0);
}

// ---- jobs and shares ----

#[test]
fn a_nonce_belongs_to_the_connection_that_owns_its_top_bits() {
    assert_eq!(nonce_base(0), 0);
    assert_eq!(nonce_base(3), 3u64 << 48);
    assert!(nonce_in_range(3, nonce_base(3) | 12345));
    assert!(!nonce_in_range(3, nonce_base(4) | 12345));
    assert!(!nonce_in_range(0, nonce_base(1)));
    assert!(nonce_in_range(u16::MAX, u64::MAX));
}

#[test]
fn a_result_is_a_block_a_share_or_too_weak() {
    let network = low(10);
    let share = low(100);
    assert_eq!(judge(&low(10), &network, &share), ShareKind::Block);
    assert_eq!(judge(&low(0), &network, &share), ShareKind::Block);
    assert_eq!(judge(&low(11), &network, &share), ShareKind::Share);
    assert_eq!(judge(&low(100), &network, &share), ShareKind::Share);
    assert_eq!(judge(&low(101), &network, &share), ShareKind::Low);
}

/// An easy block above the Xephash activation (about half of all hashes meet it).
fn easy_block(index: u64, address: &str) -> Block {
    Block::new_for(
        index,
        "11".repeat(32),
        5_000,
        0,
        0x207f_ffff,
        Vec::new(),
        address.to_string(),
        0,
    )
    .expect("block")
}

#[test]
fn a_job_before_the_xephash_activation_is_refused() {
    let block = easy_block(10, &miner_address());
    let msg = match Job::from_block("1".to_string(), block) {
        Err(msg) => msg,
        Ok(_) => panic!("a job below the activation height must be refused"),
    };
    assert!(msg.contains("Xephash"), "{}", msg);
}

#[test]
fn a_share_that_is_a_block_passes_the_block_rule_of_the_node() {
    let addr = miner_address();
    let job = Job::from_block("1".to_string(), easy_block(60_001, &addr)).expect("job");
    assert_eq!(job.address(), addr);
    let share_target = [0xffu8; 32];
    for k in 0..8u64 {
        let kind = job.evaluate(k, &share_target).expect("hash");
        // everything meets the share target, so it is never "too weak"
        assert_ne!(kind, ShareKind::Low);
        let block = job.block_with_nonce(k);
        assert_eq!(block.nonce, k);
        assert_eq!(block.hash, block.calculate_hash());
        // the server and the consensus rule agree on what a block is
        assert_eq!(
            kind == ShareKind::Block,
            pow::block_meets_pow(&block),
            "nonce {}",
            k
        );
    }
}

// ---- templates ----

fn template(reward: &str) -> Value {
    json!({
        "height": 60_001,
        "previous_hash": "11".repeat(32),
        "previous_chainwork": "0",
        "previous_timestamp": "0",
        "state_root": "",
        "nbits": 0x207f_ffffu32,
        "subsidy_ald": "5000",
        "total_fees_ald": "0",
        "reward_ald": reward,
        "mempool": [],
        "uncles": [],
    })
}

#[test]
fn a_template_becomes_the_block_the_node_expects() {
    let addr = miner_address();
    let block = block_from_template(&template("5000"), &addr).expect("block");
    assert_eq!(block.index, 60_001);
    assert_eq!(block.mined_for, addr);
    assert_eq!(block.nbits, 0x207f_ffff);
    assert_eq!(block.nonce, 0);
}

#[test]
fn a_template_with_a_wrong_reward_or_a_missing_field_is_an_error() {
    let addr = miner_address();
    let msg = block_from_template(&template("1"), &addr).expect_err("reward");
    assert!(msg.contains("reward mismatch"), "{}", msg);
    let mut broken = template("5000");
    broken["mempool"] = json!("not a list");
    let msg = block_from_template(&broken, &addr).expect_err("transactions");
    assert!(msg.contains("bad transactions"), "{}", msg);
    let mut missing = template("5000");
    missing["previous_hash"] = Value::Null;
    let msg = block_from_template(&missing, &addr).expect_err("previous hash");
    assert!(msg.contains("previous_hash"), "{}", msg);
}

// ---- the server over TCP ----

struct MockNode {
    submitted: Mutex<Vec<Block>>,
    templates: AtomicU64,
}

impl MockNode {
    fn new() -> Self {
        MockNode {
            submitted: Mutex::new(Vec::new()),
            templates: AtomicU64::new(0),
        }
    }
}

impl NodeApi for MockNode {
    fn best_hash(&self) -> Result<String, String> {
        Ok("aa".repeat(32))
    }

    fn template(&self, address: &str) -> Result<Block, String> {
        self.templates.fetch_add(1, Ordering::SeqCst);
        Ok(easy_block(60_001, address))
    }

    fn submit(&self, block: &Block) -> Result<String, String> {
        self.submitted
            .lock()
            .map_err(|e| e.to_string())?
            .push(block.clone());
        Ok(format!("height {}", block.index))
    }
}

struct Miner {
    lines: Lines<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
    notes: Vec<Value>,
}

impl Miner {
    async fn connect(addr: std::net::SocketAddr) -> Miner {
        let stream = TcpStream::connect(addr).await.expect("connect");
        let (reader, writer) = stream.into_split();
        Miner {
            lines: BufReader::new(reader).lines(),
            writer,
            notes: Vec::new(),
        }
    }

    async fn send(&mut self, id: u64, method: &str, params: Vec<Value>) {
        let line = protocol::request_line(id, method, params);
        self.writer.write_all(line.as_bytes()).await.expect("write");
    }

    /// The response to request `id`; notifications on the way are kept in `notes`.
    async fn response(&mut self, id: u64) -> Value {
        loop {
            let line = self
                .lines
                .next_line()
                .await
                .expect("read")
                .expect("the server closed the connection");
            let value: Value = serde_json::from_str(&line).expect("json");
            if value.get("method").is_some() {
                self.notes.push(value);
            } else if value["id"] == json!(id) {
                return value;
            }
        }
    }

    async fn closed(&mut self) -> bool {
        matches!(self.lines.next_line().await, Ok(None) | Err(_))
    }
}

async fn start_server(node: Arc<MockNode>) -> std::net::SocketAddr {
    let cfg = ServerConfig::new("127.0.0.1:0");
    let listener = server::bind(&cfg).await.expect("bind");
    let addr = listener.local_addr().expect("local address");
    tokio::spawn(server::serve(listener, node, cfg));
    addr
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_miner_logs_in_gets_work_and_finds_a_block() {
    let node = Arc::new(MockNode::new());
    let addr = start_server(Arc::clone(&node)).await;
    let reward_address = miner_address();
    let user = format!("{}.rig1", reward_address);

    tokio::time::timeout(Duration::from_secs(120), async {
        let mut m = Miner::connect(addr).await;
        m.send(1, "mining.subscribe", vec![json!("test")]).await;
        let sub = m.response(1).await;
        assert_eq!(sub["result"]["algo"], json!("xephash1"));
        assert_eq!(sub["result"]["nonce_bits"], json!(48));
        let extranonce =
            protocol::parse_extranonce(sub["result"]["extranonce"].as_str().expect("extranonce"))
                .expect("4 hex characters");

        m.send(2, "mining.authorize", vec![json!(user), json!("x")])
            .await;
        assert_eq!(m.response(2).await["result"], json!(true));
        // set_target and notify follow the answer
        while m.notes.len() < 2 {
            let line = m.lines.next_line().await.expect("read").expect("open");
            m.notes.push(serde_json::from_str(&line).expect("json"));
        }
        assert_eq!(m.notes[0]["method"], json!("mining.set_target"));
        assert_eq!(m.notes[1]["method"], json!("mining.notify"));
        let params = m.notes[1]["params"].as_array().expect("params").clone();
        let job_id = params[0].as_str().expect("job id").to_string();
        assert_eq!(params[1], json!(60_001));
        assert_eq!(params[2].as_str().expect("seal").len(), 64);
        assert_eq!(params[3], json!("207fffff"));
        assert_eq!(params[4], json!(true));

        // About half of the nonces are blocks; the others are refused as too weak.
        let mut winner = None;
        for k in 1..=24u64 {
            let nonce = nonce_base(extranonce) | k;
            m.send(
                10 + k,
                "mining.submit",
                vec![
                    json!(user),
                    json!(job_id),
                    json!(protocol::format_nonce(nonce)),
                ],
            )
            .await;
            let answer = m.response(10 + k).await;
            if answer["result"] == json!(true) {
                winner = Some(nonce);
                break;
            }
            assert_eq!(answer["error"][0], json!(protocol::ERR_LOW_DIFFICULTY));
        }
        let winner = winner.expect("a block within 24 nonces");

        // the node got the block, with the winning nonce, for the address of the login
        {
            let submitted = node.submitted.lock().expect("lock");
            assert_eq!(submitted.len(), 1);
            assert_eq!(submitted[0].nonce, winner);
            assert_eq!(submitted[0].mined_for, reward_address);
            assert_eq!(submitted[0].hash, submitted[0].calculate_hash());
            assert!(pow::block_meets_pow(&submitted[0]));
        }

        // the same share again is a duplicate, a nonce of another connection is refused
        m.send(
            100,
            "mining.submit",
            vec![
                json!(user),
                json!(job_id),
                json!(protocol::format_nonce(winner)),
            ],
        )
        .await;
        assert_eq!(
            m.response(100).await["error"][0],
            json!(protocol::ERR_DUPLICATE)
        );
        let foreign = nonce_base(extranonce.wrapping_add(1)) | 1;
        m.send(
            101,
            "mining.submit",
            vec![
                json!(user),
                json!(job_id),
                json!(protocol::format_nonce(foreign)),
            ],
        )
        .await;
        assert_eq!(
            m.response(101).await["error"][0],
            json!(protocol::ERR_OTHER)
        );
        // an unknown job is stale
        m.send(
            102,
            "mining.submit",
            vec![
                json!(user),
                json!("nope"),
                json!(protocol::format_nonce(nonce_base(extranonce) | 99)),
            ],
        )
        .await;
        assert_eq!(
            m.response(102).await["error"][0],
            json!(protocol::ERR_STALE)
        );

        // a second connection gets its own part of the nonce space and shares the template
        let mut other = Miner::connect(addr).await;
        other.send(1, "mining.subscribe", vec![]).await;
        let second = protocol::parse_extranonce(
            other.response(1).await["result"]["extranonce"]
                .as_str()
                .expect("extranonce"),
        )
        .expect("4 hex characters");
        assert_ne!(second, extranonce);
        other
            .send(2, "mining.authorize", vec![json!(user), json!("x")])
            .await;
        assert_eq!(other.response(2).await["result"], json!(true));
        assert_eq!(node.templates.load(Ordering::SeqCst), 1);
    })
    .await
    .expect("the test took too long");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_miner_that_is_not_logged_in_or_has_a_bad_address_gets_no_work() {
    let node = Arc::new(MockNode::new());
    let addr = start_server(Arc::clone(&node)).await;
    tokio::time::timeout(Duration::from_secs(60), async {
        // authorize before subscribe
        let mut a = Miner::connect(addr).await;
        a.send(
            1,
            "mining.authorize",
            vec![json!(format!("{}.w", miner_address())), json!("x")],
        )
        .await;
        assert_eq!(
            a.response(1).await["error"][0],
            json!(protocol::ERR_NOT_SUBSCRIBED)
        );

        // submit before authorize
        a.send(
            2,
            "mining.submit",
            vec![json!("u"), json!("1"), json!("0000000000000001")],
        )
        .await;
        assert_eq!(
            a.response(2).await["error"][0],
            json!(protocol::ERR_UNAUTHORIZED)
        );

        // an address that is not one: refused, connection closed, the node never asked
        let mut b = Miner::connect(addr).await;
        b.send(1, "mining.subscribe", vec![]).await;
        b.response(1).await;
        b.send(
            2,
            "mining.authorize",
            vec![json!("notanaddress.w"), json!("x")],
        )
        .await;
        assert_eq!(
            b.response(2).await["error"][0],
            json!(protocol::ERR_UNAUTHORIZED)
        );
        assert!(b.closed().await);
        assert_eq!(node.templates.load(Ordering::SeqCst), 0);

        // garbage is answered with an error, not a crash
        let mut c = Miner::connect(addr).await;
        c.writer
            .write_all(b"this is not json\n")
            .await
            .expect("write");
        let line = c.lines.next_line().await.expect("read").expect("open");
        let answer: Value = serde_json::from_str(&line).expect("json");
        assert_eq!(answer["error"][0], json!(protocol::ERR_OTHER));

        // a line that never ends closes the connection
        let mut d = Miner::connect(addr).await;
        let junk = vec![b'x'; protocol::MAX_LINE + 2048];
        let _ = d.writer.write_all(&junk).await; // the server may hang up before the end
        assert!(d.closed().await);
    })
    .await
    .expect("the test took too long");
}
