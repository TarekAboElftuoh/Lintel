//! One core, one full record or one leaf at a time, through the same code that
//! the engine calls: `leaf_hash`, and `snow`'s cipher objects.

use std::hint::black_box;
use std::time::{Duration, Instant};

use lintel_core::integrity::leaf_hash;
use lintel_proto::TransportChannel;
use lintel_proto::channel::AEAD_TAG_LEN;
use lintel_proto::resume::LEAF_SIZE;
use snow::params::CipherChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};

use crate::{Outcome, sys};

const SLICE: Duration = Duration::from_millis(500);
const RUNS: usize = 5;

fn rate(len: usize, mut work: impl FnMut()) -> String {
    let mut one = || {
        let (start, mut bytes) = (Instant::now(), 0u64);
        while start.elapsed() < SLICE {
            work();
            bytes += len as u64;
        }
        bytes as f64 / start.elapsed().as_secs_f64() / 1e6
    };
    sys::spread((0..RUNS).map(|_| one()).collect())
}

pub fn run() -> Outcome {
    let leaf = vec![7u8; LEAF_SIZE as usize];
    let hash = rate(leaf.len(), || {
        black_box(leaf_hash(black_box(&leaf)));
    });
    println!("blake3 1 MiB leaf    {hash} MB/s");

    let plain = vec![7u8; TransportChannel::WifiLan.max_plaintext()];
    let mut sealed = vec![0u8; plain.len() + AEAD_TAG_LEN];
    let mut opened = vec![0u8; sealed.len()];
    for (name, choice) in [
        ("chacha20-poly1305", CipherChoice::ChaChaPoly),
        ("aes-256-gcm", CipherChoice::AESGCM),
    ] {
        let mut cipher = DefaultResolver
            .resolve_cipher(&choice)
            .ok_or("cipher missing")?;
        cipher.set(&[1; 32]);
        let seal = rate(plain.len(), || {
            black_box(cipher.encrypt(0, b"", black_box(&plain), &mut sealed));
        });
        let mut intact = true;
        let open = rate(plain.len(), || {
            intact &= cipher
                .decrypt(0, b"", black_box(&sealed), &mut opened)
                .is_ok();
        });
        if !intact || opened[..plain.len()] != plain {
            return Err("a record did not open".into());
        }
        println!("{name:<20} seal {seal}, open {open} MB/s");
    }
    Ok(())
}
