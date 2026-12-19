// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Micro benchmarks of the hot paths of a node: hashing, signatures, Xephash verification,
//! transaction encoding, address checks and P2P message decoding.
//!
//! Use them to compare a change before and after (for example before a block size increase).

use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};
use xepay::ed25519::{address, keypair::KeyPair, sign, verify};
use xepay::p2p::message::Message;
use xepay::transaction::Transaction;
use xepay::base58;
use xepay_crypto::sha3_256;
use xepay_crypto::xephash::{Engine, Params};

fn hashing(c: &mut Criterion) {
    let data = vec![0xabu8; 1024];
    let mut group = c.benchmark_group("sha3_256");
    group.throughput(Throughput::Bytes(data.len() as u64));
    group.bench_function("1_KiB", |b| b.iter(|| sha3_256(black_box(&data))));
    group.finish();
}

fn signatures(c: &mut Criterion) {
    let master = KeyPair::from_secret(&[7u8; 32]).expect("master key");
    let key = master.key_at(0).expect("key 0");
    let message = [0x5au8; 32];
    let signature = sign::sign(&key.secret_key, &message).expect("signature");

    c.bench_function("ed25519/sign", |b| {
        b.iter(|| sign::sign(black_box(&key.secret_key), black_box(&message)))
    });
    c.bench_function("ed25519/verify", |b| {
        b.iter(|| verify::verify(black_box(&key.public_key), black_box(&message), black_box(&signature)))
    });
    c.bench_function("ed25519/key_at_rotation", |b| {
        b.iter(|| master.key_at(black_box(1_000)))
    });
}

fn xephash(c: &mut Criterion) {
    let header_hash = [0x11u8; 32];

    // Regtest size: tiny data, shows the cost of the algorithm itself.
    let regtest = Engine::new(Params::REGTEST).expect("regtest engine");
    let _ = regtest.verify(0, &header_hash, 0); // builds the cache once, outside the timing
    let mut nonce = 0u64;
    c.bench_function("xephash/verify_regtest", |b| {
        b.iter(|| {
            nonce = nonce.wrapping_add(1);
            regtest.verify(0, black_box(&header_hash), nonce)
        })
    });

    // Production size: 4 MiB cache, 128 MiB dataset (light verification as a node does it).
    let main = Engine::new(Params::MAIN).expect("main engine");
    let _ = main.verify(0, &header_hash, 0);
    let mut nonce = 0u64;
    c.bench_function("xephash/verify_main", |b| {
        b.iter(|| {
            nonce = nonce.wrapping_add(1);
            main.verify(0, black_box(&header_hash), nonce)
        })
    });
}

fn transactions(c: &mut Criterion) {
    let tx = Transaction::new("sender", "receiver", 1_000, 10, 0);
    let json = serde_json::to_vec(&tx).expect("encode");

    c.bench_function("transaction/compute_txid", |b| b.iter(|| black_box(&tx).compute_txid()));
    c.bench_function("transaction/json_encode", |b| {
        b.iter(|| serde_json::to_vec(black_box(&tx)))
    });
    c.bench_function("transaction/json_decode", |b| {
        b.iter(|| serde_json::from_slice::<Transaction>(black_box(&json)))
    });
}

fn addresses(c: &mut Criterion) {
    let key = KeyPair::from_secret(&[9u8; 32]).expect("key");
    let legacy = address::address_from_public_key(&key.public_key).expect("legacy address");
    let bech32 = address::address_from_public_key_bech32(&key.public_key).expect("bech32 address");

    c.bench_function("address/verify_legacy", |b| {
        b.iter(|| address::verify_legacy_address(black_box(&legacy)))
    });
    c.bench_function("address/verify_bech32", |b| {
        b.iter(|| address::verify_bech32_address(black_box(&bech32)))
    });
    c.bench_function("address/base58_decode", |b| {
        b.iter(|| base58::decode(black_box(&legacy)))
    });
}

fn messages(c: &mut Criterion) {
    let payload = 42u64.to_le_bytes();
    let ping = Message::deserialize("ping", &payload).expect("ping");
    c.bench_function("p2p/ping_decode", |b| {
        b.iter(|| Message::deserialize("ping", black_box(&payload)))
    });
    c.bench_function("p2p/ping_encode", |b| b.iter(|| black_box(&ping).serialize()));
}

criterion_group!(benches, hashing, signatures, xephash, transactions, addresses, messages);
criterion_main!(benches);
