//! korrace_mock: the mock entries stream of korrace's tests (src/bin/korrace/mock.rs) as a program, for the measurement of korrace's memory
//! and CPU on this machine. It is no part of the engine and stands in for no real endpoint.
//!   cargo build --release --example korrace_mock
//!   korrace_mock --port 20639 --tps 1500 --msgs 100 --slot-ms 400 --seconds 330 [--journal FILE]
//! Every call of SubscribeEntries gets a steady stream: --msgs messages a second with --tps transactions a second in all (legacy
//! transactions of ~330..630 bytes with made-up signatures, a tick and entries of up to 8 transactions in each message; every 50th message
//! carries the transactions of the one before again). After --seconds it prints what it sent and, with --journal, writes a MADE-UP piece of
//! engine journal for the comparer (tools/korrace_cmp.py) with known answers: for 1 in 40 transactions a race_tx record that says our
//! first feed ("turbo-kaldera") had it 1 ms AFTER the mock sent it, "kaldera" 3 ms after, "erpc" 10 ms after, "kaldera-tx" 20 ms after;
//! 1 in 50 of those records names a transaction that was never sent (so the coverage must read 98 %); and a leader client for every
//! fifth leader turn.
#[path = "../src/bin/korrace/mock.rs"]
mod mock;
use mock::{Conn, End, Step};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn sig_of(n: u64) -> [u8; 64] {
    let mut s = [0u8; 64];
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    for c in s.chunks_mut(8) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; c.copy_from_slice(&x.to_le_bytes()); }
    s
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |k: &str| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).cloned();
    let num = |k: &str, d: u64| arg(k).map_or(d, |x| x.parse().unwrap_or_else(|_| panic!("{k}: a number")));
    let (port, tps, msgs, slot_ms, seconds) = (num("--port", 0) as u16, num("--tps", 1500), num("--msgs", 100).max(1), num("--slot-ms", 400).max(1), num("--seconds", 60));
    let journal = arg("--journal");
    let (n_tx, t0) = (Arc::new(AtomicU64::new(0)), Instant::now());
    let plan: mock::Plan = {
        let n_tx = n_tx.clone();
        Arc::new(move |_call| {
            let n_tx = n_tx.clone();
            let (mut k, mut owed, mut prev): (u64, u64, Vec<u64>) = (0, 0, Vec::new());
            let steps = std::iter::from_fn(move || {
                let at_ms = k * 1000 / msgs;
                owed += tps;
                let want = owed / msgs;
                owed -= want * msgs;
                let again = k % 50 == 49 && !prev.is_empty();
                let ids: Vec<u64> = if again { prev.clone() } else { (0..want).map(|_| n_tx.fetch_add(1, Relaxed)).collect() };
                k += 1;
                let mut ents: Vec<(u64, Vec<Vec<u8>>)> = vec![(12_500, Vec::new())];
                let mut keys = Vec::with_capacity(ids.len());
                for part in ids.chunks(8) {
                    ents.push((7, part.iter().map(|id| { let s = sig_of(*id); keys.push(mock::k8(&s)); mock::legacy_tx(&s, [3u8; 32], 160 + (*id % 300) as usize) }).collect()));
                }
                prev = ids;
                let slot = 400_000_000 + t0.elapsed().as_millis() as u64 / slot_ms;
                Some(Step { at_ms, slot, n_entries: ents.len(), entries: mock::entries(&ents), keys })
            });
            Some(Conn { steps: Box::new(steps), end: End::Hold })
        })
    };
    let m = mock::start_on(port, plan, true).await;
    println!("{}", m.url);
    eprintln!("korrace_mock: {} for {seconds} s: {tps} txs a second in {msgs} messages a second, slots of {slot_ms} ms", m.url);
    tokio::time::sleep(Duration::from_secs(seconds)).await;
    let sent = m.sent.lock().unwrap().clone();
    let (n_msgs, n_keys, bytes) = (sent.len(), sent.iter().map(|s| s.keys.len()).sum::<usize>(), 0);
    let _ = bytes;
    eprintln!("korrace_mock: sent {n_msgs} messages with {n_keys} transactions ({} different) on {} call(s); most streams open at once: {}",
        n_tx.load(Relaxed), m.calls.load(Relaxed), m.max_open.load(Relaxed));
    if let Some(p) = journal {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&p).expect("--journal FILE"));
        let (mut seen, mut n, mut recs, mut fake) = (std::collections::HashSet::new(), 0u64, 0u64, 0u64);
        let mut turns = std::collections::BTreeSet::new();
        for s in &sent {
            turns.insert(s.slot / 4);
            for k in &s.keys {
                if !seen.insert(*k) { continue; }
                n += 1;
                if n % 40 != 0 { continue; }
                recs += 1;
                let key = if recs % 50 == 0 { fake += 1; mock::k8(&sig_of(1 << 60 | n)) } else { *k };
                writeln!(f, "{{\"ev\":\"race_tx\",\"first\":\"turbo-kaldera\",\"idx\":null,\"lag_us\":{{\"erpc\":9000.0,\"kaldera\":2000.0,\"kaldera-tx\":19000.0}},\"sampled\":true,\"sig8\":\"{key:016x}\",\"slot\":{},\"t\":{},\"tag\":0}}", s.slot, s.t + 1_000_000).unwrap();
            }
        }
        for (i, g) in turns.iter().enumerate() {
            if i % 5 == 0 { writeln!(f, "{{\"client\":\"{}\",\"ev\":\"sp1_slot\",\"slot\":{}}}", ["JitoLabs", "AgaveBam", "HarmonicFiredancer"][i / 5 % 3], g * 4 + 1).unwrap(); }
        }
        f.flush().unwrap();
        eprintln!("korrace_mock: journal {p}: {recs} race_tx records, {fake} of them of transactions never sent");
    }
}
