// dip99: the gate of several executed streams (merge.rs), alone and behind real local gRPC servers
use super::*;
use crate::feeds::grpc::{self, DeshredTx, PbHeader, PbIx, PbMessage, PbMeta, PbTransaction, PbTxError, SubscribeDeshredRequest, SubscribeRequest, SubscribeUpdate, SubscribeUpdateDeshred, TxInfo, UpdateTx};
use crate::feeds::{Event, Interest};
use tonic::codec::ProstCodec;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

const US: Pk = [0x5A; 32];
const MS: u64 = 1_000_000;
const T0: u64 = 1_800_000_000_000_000_000;
const A: u16 = 2;
const B: u16 = 4;

fn b64(raw: &[u8]) -> String { use base64::Engine as _; base64::engine::general_purpose::STANDARD.encode(raw) }
fn trade_line(mint: Pk, user: Pk, buy: bool, sol: u64, vsol: u64) -> String {
    let mut r = vec![0u8; 225];
    r[..8].copy_from_slice(&crate::dip::TRADE_EVENT_DISC);
    r[8..40].copy_from_slice(&mint); r[40..48].copy_from_slice(&sol.to_le_bytes()); r[48..56].copy_from_slice(&(sol * 30).to_le_bytes()); r[56] = buy as u8; r[57..89].copy_from_slice(&user);
    r[97..105].copy_from_slice(&vsol.to_le_bytes()); r[105..113].copy_from_slice(&(1_000_000_000_000_000u64).to_le_bytes());
    format!("Program data: {}", b64(&r))
}
fn sig(n: u64) -> [u8; 64] { let mut s = [0x11u8; 64]; s[..8].copy_from_slice(&n.to_be_bytes()); s[56..].copy_from_slice(&n.wrapping_mul(0x9E37_79B9_7F4A_7C15).to_le_bytes()); s }
/// transaction `n` of `payer` in (slot, idx) with `logs`; `err`: failed
fn mk(n: u64, payer: Pk, slot: u64, idx: u64, logs: Vec<String>, err: bool) -> UpdateTx {
    let msg = PbMessage { header: Some(PbHeader { num_required_signatures: 1, ..Default::default() }), account_keys: vec![payer.to_vec(), crate::snipe::PUMP.to_vec()], recent_blockhash: vec![7; 32],
        instructions: vec![PbIx { program_id_index: 1, accounts: vec![0], data: vec![9; 8] }], ..Default::default() };
    UpdateTx { slot, bank_id: 0, transaction: Some(TxInfo { signature: sig(n).to_vec(), is_vote: false, index: idx, transaction: Some(PbTransaction { signatures: vec![sig(n).to_vec()], message: Some(msg) }),
        meta: Some(PbMeta { fee: 5_000, err: err.then(|| PbTxError { err: vec![8, 0, 0, 0, 5, 25, 0, 0, 0, 0x72, 0x17, 0, 0] }), log_messages: logs, ..Default::default() }) }) }
}
fn inv() -> String { "Program 6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P invoke [1]".into() }
/// a buy of token `k`
fn buy(n: u64, k: u8, slot: u64, idx: u64) -> UpdateTx { mk(n, [0x77; 32], slot, idx, vec![inv(), trade_line([k; 32], [0x66; 32], true, 1_000 + n, 30_000_000_000 + n)], false) }
fn failed(n: u64, slot: u64, idx: u64) -> UpdateTx { mk(n, [0x77; 32], slot, idx, vec![inv()], true) }

struct Rig { m: ExecMerge, c: FeedCounters, out: Vec<(u64, u64, u64, u16)> }
impl Rig {
    fn new() -> Rig { Rig { m: ExecMerge::new(vec![(A, "a".into()), (B, "b".into())], US).unwrap(), c: Default::default(), out: Vec::new() } }
    /// true: the copy went on
    fn go(&mut self, feed: u16, u: &UpdateTx, t_ms: u64) -> bool {
        let n = self.out.len();
        let i = u.transaction.as_ref().unwrap();
        let k = u64::from_be_bytes(i.signature[..8].try_into().unwrap());
        let out = &mut self.out;
        assert!(self.m.take(feed, u.clone(), T0 + t_ms * MS, &self.c, |u| { out.push((k, u.slot, u.transaction.as_ref().unwrap().index, feed)); true }));
        self.out.len() > n
    }
    fn n(&self, k: &str) -> u64 { self.m.run()[k].as_u64().unwrap() }
}

#[test]
fn no_gate_without_a_second_stream() {
    assert!(ExecMerge::new(vec![], US).is_none() && ExecMerge::new(vec![(2, "x".into())], US).is_none() && ExecMerge::new((0..9).map(|i| (i, "x".into())).collect(), US).is_none());
}

/// each transaction once, whichever stream is first; the later copy moves the stream's counters (it is alive), and only them
#[test]
fn once_in_both_orders() {
    let mut r = Rig::new();
    for (i, gap) in [0u64, 1, 10, 30, 60, 5_000].into_iter().enumerate() {
        for (j, (x, y)) in [(A, B), (B, A)].into_iter().enumerate() {
            let n = (i * 2 + j) as u64; let s = 1_000 + n * 40;
            for (d, u) in [(0u64, buy(100 + n, n as u8 + 1, s, 5)), (1, failed(200 + n, s, 6)), (2, mk(300 + n, US, s, 7, vec![inv(), trade_line([99; 32], US, true, 5, 6)], false)), (3, mk(400 + n, US, s, 8, vec![inv()], true))] {
                let t = s * 216 + d;
                assert!(r.go(x, &u, t) && !r.go(y, &u, t + gap), "{n} {d}");
                assert!(!r.go(x, &u, t + gap + 1) && !r.go(y, &u, t + gap + 2), "and never again");
            }
        }
    }
    assert_eq!((r.out.len(), r.n("passed"), r.n("dropped"), r.n("idx_same"), r.n("idx_diff"), r.n("slot_diff"), r.n("ev_diff")), (48, 48, 144, 48, 0, 0, 0));
    assert_eq!(r.c.packets.load(Ordering::Relaxed), 144);
    let rec = r.m.record(1);
    let s = &rec["streams"];
    assert_eq!((s[0]["name"].as_str(), s[0]["role"].as_str(), s[1]["role"].as_str()), (Some("a"), Some("main"), Some("backup")));
    // (record() was read by n() before: the per-stream counts start again with every record)
    assert_eq!(s[0]["copies"], 0);
}

/// the race's numbers
#[test]
fn the_race_is_counted() {
    let mut r = Rig::new();
    for n in 0..1_000u64 { let u = buy(n, (n % 200) as u8, 1_000 + n / 100, n % 100); let (x, y, d) = if n % 5 == 0 { (B, A, 8) } else { (A, B, 2) }; r.go(x, &u, n * 2); r.go(y, &u, n * 2 + d); }
    let u = buy(5_000, 201, 1_010, 1); r.go(A, &u, 2_100);
    r.go(A, &buy(5_001, 202, 1_020, 1), 2_100 + KEEP_NS / MS);
    let v = r.m.record(7); let (a, b) = (&v["streams"][0], &v["streams"][1]);
    assert_eq!((a["first"].as_u64(), a["second"].as_u64(), b["first"].as_u64(), b["second"].as_u64(), a["alone"].as_u64(), b["alone"].as_u64()), (Some(802), Some(200), Some(200), Some(800), Some(1), Some(0)), "{v}");
    let q = |v: &Value, k: &str| v[k].as_f64().unwrap();
    assert!((q(a, "lag_ms_p50") - 8.0).abs() < 1.5 && (q(b, "lag_ms_p50") - 2.0).abs() < 0.4 && q(a, "lag_ms_max") == 8.0, "{v}");
}

/// INCOMPLETE copies: never count, never block the complete one; the stream that sends them is as good as silent
#[test]
fn incomplete_copies_never_count() {
    let mut r = Rig::new();
    let full = buy(1, 1, 1_000, 5);
    let mut no_meta = full.clone(); no_meta.transaction.as_mut().unwrap().meta = None;
    let mut no_logs = full.clone(); { let m = no_logs.transaction.as_mut().unwrap().meta.as_mut().unwrap(); m.log_messages.clear(); m.log_messages_none = true; }
    assert!(!r.go(B, &no_meta, 0) && !r.go(B, &no_logs, 1));
    assert_eq!((r.m.good_ns(B), r.m.good_ns(7)), (Some(0), None));
    // (it is alive as a connection: its counters moved)
    assert_eq!(r.c.last_msg_ns.load(Ordering::Relaxed), T0 + MS);
    assert!(r.go(A, &full, 2) && !r.go(B, &no_logs, 3) && !r.go(B, &full, 4));
    assert_eq!(r.m.good_ns(B), Some(T0 + 4 * MS));
    // failed ones without log lines: from a stream that has logs they count (a transaction can fail before its first line) ...
    let bare = |n: u64, p: Pk| { let mut u = mk(n, p, 1_001, n, vec![], true); u.transaction.as_mut().unwrap().meta.as_mut().unwrap().log_messages_none = true; u };
    assert!(r.go(A, &bare(10, [1; 32]), 5) && r.go(B, &bare(11, [1; 32]), 5));
    // ... from one that sends successes without them they wait for the other stream; ours never waits: its error is all we need
    assert!(!r.go(B, &no_logs, 6) && !r.go(B, &bare(12, [1; 32]), 7) && r.go(B, &bare(13, US), 8) && r.go(A, &bare(12, [1; 32]), 9));
    // no inner instructions: a complete copy (the pump events are in the log lines); it is counted
    let v = r.m.record(0);
    assert_eq!((v["streams"][1]["incomplete"].as_u64(), v["streams"][0]["no_inner"].as_u64()), (Some(5), Some(3)), "{v}");
}

/// a backup without log lines, 10 slots ahead of the main stream: not one of the main stream's copies is left out as late, and the main one alone
/// says who is good; also when the backup tells of our own failed tries (they count)
#[test]
fn a_fast_stream_without_logs_hides_nothing() {
    let mut r = Rig::new();
    for n in 0..300u64 {
        let mut u = buy(1_000 + n + 40, (n % 5) as u8, 1_010 + n / 4, n % 4); u.transaction.as_mut().unwrap().meta.as_mut().unwrap().log_messages.clear();
        assert!(!r.go(B, &u, n * 54));
        if n % 10 == 3 { assert!(r.go(B, &mk(9_000 + n, US, 1_010 + n / 4, 50, vec![], true), n * 54)); }
        assert!(r.go(A, &buy(1_000 + n, (n % 5) as u8, 1_000 + n / 4, n % 4), n * 54 + 1), "{n}");
    }
    assert_eq!((r.m.good_ns(A), r.n("own_late")), (Some(T0 + (299 * 54 + 1) * MS), 0));
}

/// copies that differ: the first one's slot and index stay; events that only a later copy has are taken, once
#[test]
fn copies_that_differ() {
    let mut r = Rig::new();
    let line = |k: u8, n: u64| trade_line([k; 32], [0x66; 32], true, n, 30_000_000_000 + n);
    // another index; another number of events; the inner instructions missing
    let u = buy(1, 1, 1_000, 5); let mut v = u.clone(); v.transaction.as_mut().unwrap().index = 9;
    assert!(r.go(A, &u, 0) && !r.go(B, &v, 1));
    let two = mk(2, [0x77; 32], 1_000, 6, vec![inv(), line(2, 1), line(3, 1)], false); let one = mk(2, [0x77; 32], 1_000, 6, vec![inv(), line(2, 1), "Log truncated".into()], false);
    assert!(r.go(A, &one, 2) && !r.go(B, &two, 3), "the first one had events: they were booked already, the second copy cannot add to them");
    assert_eq!((r.n("idx_diff"), r.n("ev_diff"), r.n("ev_late")), (1, 1, 0));
    // the first copy's log was cut before the first event: the later copy brings them, once
    let cut = mk(3, [0x77; 32], 1_000, 7, vec![inv(), "Log truncated".into()], false); let all = mk(3, [0x77; 32], 1_000, 7, vec![inv(), line(4, 1)], false);
    assert!(r.go(A, &cut, 4) && r.go(B, &all, 5) && !r.go(A, &all, 6) && !r.go(B, &all, 7));
    assert_eq!((r.n("ev_late"), r.n("passed")), (1, 4));
    // a later copy with other "Program data" lines that are no pump events: nothing to take
    let other = mk(4, [0x77; 32], 1_000, 8, vec![inv(), format!("Program data: {}", b64(&[1, 2, 3]))], false); let none = mk(4, [0x77; 32], 1_000, 8, vec![inv()], false);
    assert!(r.go(A, &none, 8) && !r.go(B, &other, 9));
}

/// A DROPPED BLOCK: the same signature in another slot. From any stream it is a later copy like any other; only FAILED then OK goes on (the
/// landing that is real); OK then FAILED is counted
#[test]
fn the_same_signature_in_another_slot() {
    for (x, y) in [(A, A), (A, B), (B, A)] {
        let mut r = Rig::new();
        assert!(r.go(x, &buy(1, 1, 1_000, 5), 0) && !r.go(y, &buy(1, 1, 1_001, 40), 216) && !r.go(x, &buy(1, 1, 1_002, 3), 432));
        assert_eq!((r.out.clone(), r.n("slot_diff")), (vec![(1, 1_000, 5, x)], 2));
        let ours = |slot: u64, err: bool| mk(2, US, slot, 9, if err { vec![inv()] } else { vec![inv(), trade_line([3; 32], US, true, 5, 6)] }, err);
        assert!(r.go(x, &ours(1_003, true), 648) && r.go(y, &ours(1_004, false), 860) && !r.go(x, &ours(1_004, false), 861) && !r.go(y, &ours(1_005, true), 1_080));
        assert_eq!((r.n("fail_ok"), r.n("ok_fail"), r.out.len()), (1, 1, 3));
    }
}

/// 70 SECONDS LATE: the main stream dies, the backup goes on, the main stream comes back and first delivers what it held back: nothing of it
/// is taken (its copies are known, what only it has is too old), the newest slot and the tokens' newest trades stay; its live messages count again.
/// The memory stays bounded all the time
#[test]
fn seventy_seconds_late_and_the_memory() {
    let mut r = Rig::new();
    let per_slot = 40u64;
    let tx = |s: u64, i: u64| if i % 3 == 0 { failed(s * 1_000 + i, s, i) } else { buy(s * 1_000 + i, (i % 200) as u8, s, i) };
    let at = |s: u64, i: u64| s * 216 + i * 2;
    let (die, back, end) = (1_800u64, 2_124u64, 2_900u64); // 324 slots = 70 s
    let mut held: Vec<(u64, u64)> = Vec::new();
    let mut max = (0, 0, 0, 0);
    for s in 1_000..end {
        // back: the backlog in one burst, in its own order, holes of the backup (every 20th) included
        if s == back { let n = r.out.len(); let (top, late) = { let g = r.m.b.lock().unwrap(); (g.top, g.st[0].late) }; for (hs, hi) in held.drain(..) { assert!(!r.go(A, &tx(hs, hi), at(s, 0)), "{hs} {hi} taken {} slots late", s - hs); }
            let g = r.m.b.lock().unwrap(); assert_eq!((r.out.len(), g.top), (n, top)); println!("dip99 backlog: {} late copies that only the main stream had, all left out", g.st[0].late - late); assert!(g.st[0].late > 500); }
        for i in 0..per_slot {
            let u = tx(s, i);
            let hole = i % 20 == 7 && s >= die && s < back - 3;
            if s < die || s >= back { r.go(A, &u, at(s, i)); } else { held.push((s, i)); }
            if !hole { r.go(B, &u, at(s, i) + 1); }
        }
        let z = r.m.sizes(); max = (max.0.max(z.0), max.1.max(z.1), max.2.max(z.2), max.3.max(z.3));
    }
    println!("dip99 memory: at most {max:?} (signatures, queue, ours, tokens) = about {:.1} MB", max.0 as f64 * (64.0 + std::mem::size_of::<Ent>() as f64 + 1.0) * 8.0 / 7.0 * 1.5 / 1e6 + max.1 as f64 * 72.0 / 1e6);
    assert!(max.0 as u64 <= KEEP_NS / MS / 216 * per_slot + 2 * per_slot, "{max:?}");
    // each transaction at most once, in the order of the chain
    let mut seen = std::collections::HashSet::new(); assert!(r.out.iter().all(|x| seen.insert(x.0)));
    assert!(r.out.windows(2).all(|w| (w[0].1, w[0].2) < (w[1].1, w[1].2)), "no old trade behind a newer one");
    let want = (end - 1_000) * per_slot - (back - 3 - die) * 2;
    assert_eq!(r.out.len() as u64, want, "all but the backup's own holes while it was alone");
    // the cap holds whatever the rate
    let mut r = Rig::new(); r.m.b.lock().unwrap().cap = 3_000;
    for n in 0..8_000u64 { r.go(A, &failed(n, 1_000, n), n / 1_000); if n > 3_000 { assert_eq!((r.m.sizes().0, r.m.sizes().1), (3_000, 3_000)); } }
    assert_eq!(r.n("full"), 5_000);
}

/// a trade that only the slower stream has, behind a later trade of its token: left out (an old price); of another token, or in time: taken
#[test]
fn a_hole_filled_in_time_and_too_late() {
    let mut r = Rig::new();
    // before the streams are known to agree on the index only the slot is compared
    assert!(r.go(A, &buy(1, 1, 1_000, 9), 0) && r.go(B, &buy(2, 1, 1_000, 5), 1));
    for n in 0..30 { let u = buy(100 + n, 50, 1_000, 10 + n); assert!(r.go(A, &u, 2) && !r.go(B, &u, 3)); }
    assert!(r.go(A, &buy(3, 1, 1_001, 9), 216));
    assert!(!r.go(B, &buy(4, 1, 1_001, 5), 217), "the same token, the same slot, before the trade the engine has");
    assert!(!r.go(B, &buy(5, 1, 1_000, 95), 217), "the slot before");
    assert!(r.go(B, &buy(6, 2, 1_001, 5), 218), "another token");
    assert!(r.go(B, &buy(7, 1, 1_001, 12), 219), "after it");
    // what the main stream itself brings is never compared with its own trades (as with one stream), and a copy left out does not block it
    assert!(r.go(A, &buy(4, 1, 1_001, 5), 220) == false && r.go(A, &buy(8, 2, 1_001, 6), 221));
    assert!(r.go(A, &buy(9, 60, 1_001, 30), 222) && r.go(A, &buy(10, 60, 1_001, 20), 223), "one stream's own order is its own");
    // three slots behind: too late for others, not for our own; ours up to 12 slots
    assert!(r.go(A, &buy(11, 61, 1_010, 1), 2_160) && r.go(A, &buy(12, 61, 1_010, 2), 2_161));
    assert!(!r.go(B, &buy(13, 70, 1_007, 1), 2_162) && r.go(B, &buy(14, 71, 1_008, 1), 2_163));
    let ours = |n: u64, s: u64| mk(n, US, s, 1, vec![inv(), trade_line([80; 32], US, true, 5, 6)], false);
    assert!(r.go(B, &ours(15, 998), 2_164) && !r.go(B, &ours(16, 997), 2_165) && !r.go(A, &ours(15, 998), 2_166));
    assert_eq!(r.n("own_late"), 1);
}

/// one wrong slot number does not blind the engine; two streams that disagree about the index are not compared by it
#[test]
fn a_wrong_slot_number() {
    let mut r = Rig::new();
    for s in 1_000..1_010u64 { assert!(r.go(A, &buy(s, 1, s, 1), s * 216) && !r.go(B, &buy(s, 1, s, 1), s * 216 + 1)); }
    assert!(r.go(A, &failed(50, 9_999_999, 1), 1_010 * 216));
    // the other stream until the wrong one speaks again: left out; then all is well
    assert!(!r.go(B, &buy(60, 3, 1_010, 2), 1_010 * 216 + 1));
    assert!(r.go(A, &buy(61, 3, 1_010, 3), 1_010 * 216 + 2) && r.go(B, &buy(62, 3, 1_010, 4), 1_010 * 216 + 3));
    // two wrong ones in a row: the clock is wrong; after 3 s with nothing passed it starts again
    assert!(r.go(A, &failed(51, 9_999_999, 2), 1_011 * 216) && r.go(A, &failed(52, 9_999_999, 3), 1_011 * 216));
    let mut first = None;
    for n in 0..4_000u64 { let t = 1_011 * 216 + n * 2; if r.go(A, &buy(10_000 + n, (n % 100) as u8, 1_011 + n * 2 / 216, n % 108), t) { first = Some(n * 2); break; } }
    assert_eq!((first, r.n("resets")), (Some(3_000), 1));
    // a stream that numbers its transactions differently
    let mut r = Rig::new();
    for n in 0..200u64 { let s = 1_000 + n / 20; let u = buy(n, 1, s, 20 + n % 20); let mut v = u.clone(); v.transaction.as_mut().unwrap().index = 0;
        if n % 2 == 0 { assert!(r.go(A, &u, n) && !r.go(B, &v, n)); } else { assert!(r.go(B, &v, n) && !r.go(A, &u, n), "{n}"); } }
}

/// REAL THREADS: two streams, each with its own order, jitter and holes: every transaction once, each token's trades in the chain's order
#[test]
fn two_threads_keep_the_order() {
    let mut from_b = 0;
    for round in 0..6u64 {
        let m = Arc::new(ExecMerge::new(vec![(A, "a".into()), (B, "b".into())], US).unwrap());
        let out = Arc::new(Mutex::new(Vec::<(u64, u8, u16)>::new()));
        let n = 4_000u64;
        let us: Arc<Vec<UpdateTx>> = Arc::new((0..n).map(|k| buy(k, (k % 40) as u8, 1_000 + k / 100, k % 100)).collect());
        let t0 = std::time::Instant::now() + Duration::from_millis(2);
        let hs: Vec<_> = [A, B].into_iter().map(|f| { let (m, out, us) = (m.clone(), out.clone(), us.clone()); std::thread::spawn(move || {
            let c = FeedCounters::default(); let mut x = round * 7 + f as u64 + 1;
            // both streams bring transaction k at 60 us x k, each with its own delay of 0 to 200 us
            let at = |k: u64, x: u64| Duration::from_nanos(k * 60_000 + x % 200_000);
            for k in 0..n {
                x ^= x << 13; x ^= x >> 7; x ^= x << 17;
                while t0.elapsed() < at(k, x) { std::hint::spin_loop(); }
                if x % 1_009 == 0 { std::thread::sleep(Duration::from_micros(x % 300)); }
                if x % 211 == 0 { continue; } // a hole
                m.take(f, us[k as usize].clone(), T0 + k * 10_000, &c, |u| { out.lock().unwrap().push((u64::from_be_bytes(u.transaction.unwrap().signature[..8].try_into().unwrap()), (k % 40) as u8, f)); true });
            } }) }).collect();
        for h in hs { h.join().unwrap(); }
        let v = out.lock().unwrap();
        let mut seen = std::collections::HashSet::new(); assert!(v.iter().all(|x| seen.insert(x.0)));
        let mut last = [0u64; 40]; let mut back = 0; for (k, t, _) in v.iter() { if last[*t as usize] > *k { back += 1; } last[*t as usize] = (*k).max(last[*t as usize]); }
        println!("dip99 threads round {round}: {} of {n} once, {} from b, tokens' trades out of order {back}", v.len(), v.iter().filter(|x| x.2 == B).count());
        assert!(v.len() as u64 > n - 60 && back == 0, "{} {back}", v.len());
        from_b += v.iter().filter(|x| x.2 == B).count() as u64;
    }
    assert!((2_400..21_600).contains(&from_b), "both streams are first now and then: {from_b}");
}

/// what the gate adds to a message (release only: the numbers of BUILD.md)
#[test]
fn what_it_costs() {
    let logs: Vec<String> = (0..45).map(|i| format!("Program log: line {i} of a usual pump transaction, 60 bytes long ....")).collect();
    let us: Vec<UpdateTx> = (0..40_000u64).map(|n| { let mut l = logs.clone(); l.push(trade_line([(n % 200) as u8; 32], [0x66; 32], true, n + 1, 30_000_000_000 + n)); mk(n, [0x77; 32], 1_000 + n / 100, n % 100, l, n % 3 == 0) }).collect();
    let (m, c) = (ExecMerge::new(vec![(A, "a".into()), (B, "b".into())], US).unwrap(), FeedCounters::default());
    let (mut first, mut second) = (Vec::new(), Vec::new());
    for (n, u) in us.into_iter().enumerate() {
        let v = u.clone();
        let t = T0 + n as u64 * 2 * MS;
        let q = std::time::Instant::now(); m.take(A, u, t, &c, |u| { std::hint::black_box(&u); std::mem::forget(u); true }); first.push(q.elapsed().as_nanos() as u64);
        let q = std::time::Instant::now(); m.take(B, v, t + MS, &c, |_| unreachable!()); second.push(q.elapsed().as_nanos() as u64);
    }
    let q = |v: &mut Vec<u64>, p: f64| { v.sort_unstable(); v[((v.len() - 1) as f64 * p) as usize] as f64 / 1e3 };
    println!("dip99 cost: a first copy p50 {:.1} p99 {:.1} p99.9 {:.1} us | a second copy (with freeing it) p50 {:.1} p99 {:.1} p99.9 {:.1} us", q(&mut first, 0.5), q(&mut first, 0.99), q(&mut first, 0.999), q(&mut second, 0.5), q(&mut second, 0.99), q(&mut second, 0.999));
    if !cfg!(debug_assertions) { assert!(q(&mut first, 0.99) < 50.0 && q(&mut second, 0.99) < 50.0); }
}

// ---- real local gRPC servers ----------------------------------------------------------------------------------------------------------------

type Out<T> = std::pin::Pin<Box<dyn tokio_stream::Stream<Item = Result<T, tonic::Status>> + Send>>;
use tonic::codegen::{http, Body, BoxFuture, Context, Poll, Service, StdError};
/// one server: what is sent into the channels goes to whoever is subscribed; `cut`: the open calls end
#[derive(Clone)]
pub struct Fake { pub tx: tokio::sync::broadcast::Sender<SubscribeUpdate>, pub sh: tokio::sync::broadcast::Sender<SubscribeUpdateDeshred>, pub calls: Arc<AtomicU64> }
impl Fake {
    pub async fn serve() -> (Fake, String) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let f = Fake { tx: tokio::sync::broadcast::channel(1 << 16).0, sh: tokio::sync::broadcast::channel(1 << 16).0, calls: Default::default() };
        tokio::spawn(tonic::transport::Server::builder().add_service(f.clone()).serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(l)));
        (f, url)
    }
    pub fn exec(&self, u: &UpdateTx) { let _ = self.tx.send(SubscribeUpdate { transaction: Some(u.clone()), ..Default::default() }); }
    pub fn shred(&self, u: &UpdateTx) {
        let i = u.transaction.clone().unwrap();
        let _ = self.sh.send(SubscribeUpdateDeshred { deshred_transaction: Some(DeshredTx { transaction: Some(grpc::DeshredTxInfo { signature: i.signature, is_vote: false, transaction: i.transaction, ..Default::default() }), slot: u.slot }), ..Default::default() });
    }
}
impl tonic::server::NamedService for Fake { const NAME: &'static str = "geyser.Geyser"; }
fn pump<T: Clone + Send + 'static>(mut rx: tokio::sync::broadcast::Receiver<T>) -> Out<T> {
    let (tx, r) = tokio::sync::mpsc::channel(4096);
    tokio::spawn(async move { while let Ok(m) = rx.recv().await { if tx.send(Ok(m)).await.is_err() { break; } } });
    Box::pin(tokio_stream::wrappers::ReceiverStream::new(r))
}
impl tonic::server::StreamingService<SubscribeRequest> for Fake {
    type Response = SubscribeUpdate; type ResponseStream = Out<SubscribeUpdate>; type Future = BoxFuture<tonic::Response<Self::ResponseStream>, tonic::Status>;
    fn call(&mut self, _: tonic::Request<tonic::Streaming<SubscribeRequest>>) -> Self::Future { let rx = self.tx.subscribe(); self.calls.fetch_add(1, Ordering::SeqCst); Box::pin(async move { Ok(tonic::Response::new(pump(rx))) }) }
}
impl tonic::server::StreamingService<SubscribeDeshredRequest> for Fake {
    type Response = SubscribeUpdateDeshred; type ResponseStream = Out<SubscribeUpdateDeshred>; type Future = BoxFuture<tonic::Response<Self::ResponseStream>, tonic::Status>;
    fn call(&mut self, _: tonic::Request<tonic::Streaming<SubscribeDeshredRequest>>) -> Self::Future { let rx = self.sh.subscribe(); self.calls.fetch_add(1, Ordering::SeqCst); Box::pin(async move { Ok(tonic::Response::new(pump(rx))) }) }
}
impl<R> Service<http::Request<R>> for Fake where R: Body + Send + 'static, R::Error: Into<StdError> + Send + 'static {
    type Response = http::Response<tonic::body::BoxBody>; type Error = std::convert::Infallible; type Future = BoxFuture<Self::Response, Self::Error>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> { Poll::Ready(Ok(())) }
    fn call(&mut self, req: http::Request<R>) -> Self::Future {
        let me = self.clone();
        if req.uri().path().ends_with("Deshred") { Box::pin(async move { Ok(tonic::server::Grpc::new(ProstCodec::<SubscribeUpdateDeshred, SubscribeDeshredRequest>::default()).streaming(me, req).await) }) }
        else { Box::pin(async move { Ok(tonic::server::Grpc::new(ProstCodec::<SubscribeUpdate, SubscribeRequest>::default()).streaming(me, req).await) }) }
    }
}
fn feed(name: &str, kind: &str, url: &str) -> crate::config::Feed { toml::from_str(&format!("name = \"{name}\"\nkind = \"{kind}\"\nenabled = true\nurl = \"{url}\"\naccount_include = [\"6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P\"]\n")).unwrap() }
fn interest() -> Arc<Interest> { Arc::new(crate::snipe::pump_interest()) }
/// (feed, executed, transaction number)
fn drain(rx: &crossbeam_channel::Receiver<Event>, want: usize) -> Vec<(u16, Option<bool>, u64)> {
    let t = std::time::Instant::now(); let mut v = Vec::new();
    while t.elapsed() < Duration::from_millis(if v.len() < want { 5_000 } else { 60 }) {
        match rx.recv_timeout(Duration::from_millis(20)) { Ok(Event::Tx(a)) => v.push((a.feed, a.executed, u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap()))), Ok(_) => {}, Err(_) => if v.len() >= want { break; } }
    }
    v
}

/// THE WHOLE FEED LAYER over real connections: two shred streams (one of them a second location, "kaldera-fra") and two executed streams, by
/// config alone. A shred copy and an executed copy of one transaction never hide each other, in either order; with one executed stream there is no gate
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn four_streams_by_config() {
    let ((sa, ua), (sf, uf), (xa, ue), (xb, ub)) = (Fake::serve().await, Fake::serve().await, Fake::serve().await, Fake::serve().await);
    let feeds = vec![feed("kaldera", "yellowstone-deshred", &ua), feed("kaldera-tx", "yellowstone-tx", &ue), feed("kaldera-fra", "yellowstone-deshred", &uf), feed("erpc-grpc-ams", "yellowstone-tx", &ub)];
    let up = |v: Vec<Fake>| async move { for _ in 0..200 { if v.iter().all(|f| f.calls.load(Ordering::SeqCst) > 0) { return; } tokio::time::sleep(Duration::from_millis(20)).await; } panic!("not connected"); };
    let (tx, rx) = crossbeam_channel::unbounded();
    let stop = Arc::new(AtomicBool::new(false));
    let f = crate::feeds::start_merged(&feeds, interest(), tx, stop.clone(), &tokio::runtime::Handle::current(), &crate::rec::Rec::off(), None, US).unwrap();
    assert_eq!(f.names, ["kaldera", "kaldera-tx", "kaldera-fra", "erpc-grpc-ams"]);
    let m = f.merge.clone().unwrap(); assert_eq!(m.streams(), [(1, "kaldera-tx".to_string()), (3, "erpc-grpc-ams".to_string())]);
    up(vec![sa.clone(), sf.clone(), xa.clone(), xb.clone()]).await;
    // after every message: wait until its feed has it
    let n = std::cell::RefCell::new([0u64; 4]);
    let wait = |i: usize| { n.borrow_mut()[i] += 1; let (want, c) = (n.borrow()[i], f.counters[i].clone()); async move { for _ in 0..2_000 { if c.txs.load(Ordering::Relaxed) >= want { return; } tokio::time::sleep(Duration::from_millis(2)).await; } panic!("feed {i}: no message") } };
    // 1: shreds first, then executed (the backup first); 2: executed first, then the shreds; 3: only a shred copy; 4: only the backup has it
    let (a, b, c, d) = (buy(1, 1, 1_000, 1), buy(2, 2, 1_000, 2), buy(3, 3, 1_000, 3), buy(4, 4, 1_000, 4));
    sa.shred(&a); wait(0).await; sf.shred(&a); wait(2).await; xb.exec(&a); wait(3).await; xa.exec(&a); wait(1).await;
    xa.exec(&b); wait(1).await; xb.exec(&b); wait(3).await; sf.shred(&b); wait(2).await; sa.shred(&b); wait(0).await;
    sa.shred(&c); wait(0).await; xb.exec(&d); wait(3).await;
    let got = tokio::task::block_in_place(|| drain(&rx, 8));
    assert_eq!(got, [(0, None, 1), (2, None, 1), (3, Some(true), 1), (1, Some(true), 2), (2, None, 2), (0, None, 2), (0, None, 3), (3, Some(true), 4)]);
    let v = m.record(1); assert_eq!((v["run"]["passed"].as_u64(), v["run"]["dropped"].as_u64(), v["streams"][0]["copies"].as_u64(), v["streams"][1]["copies"].as_u64()), (Some(3), Some(2), Some(2), Some(3)), "{v}");
    // the counters of a stream whose copy was second move too (who still delivers is read from them)
    assert_eq!((f.counters[1].txs.load(Ordering::Relaxed), f.counters[1].forwarded.load(Ordering::Relaxed), f.counters[3].txs.load(Ordering::Relaxed), f.counters[3].forwarded.load(Ordering::Relaxed)), (2, 1, 3, 2));
    stop.store(true, Ordering::SeqCst);
    // ONE executed stream (today's config, also with a second shred location): no gate; `start` never has one
    let (tx, _rx) = crossbeam_channel::unbounded();
    let stop = Arc::new(AtomicBool::new(true));
    let mut one = feeds.clone(); one[3].enabled = false;
    assert!(crate::feeds::start_merged(&one, interest(), tx.clone(), stop.clone(), &tokio::runtime::Handle::current(), &crate::rec::Rec::off(), None, US).unwrap().merge.is_none());
    assert!(crate::feeds::start(&feeds, interest(), tx, stop, &tokio::runtime::Handle::current(), &crate::rec::Rec::off(), None).unwrap().merge.is_none());
}

/// REAL ARRIVALS (run by hand: DIP99_RACE = race_join.py's file): three real streams read side by side for five minutes on 24 Dec, each transaction with its
/// real signature, slot, index and events, in the order and at the times it really came: every one goes on once, none is left out, and what the engine
/// gets of each token is in the chain's order. Then the same with holes, and with one stream dead for 69 s
#[test]
#[ignore]
fn real_arrivals() {
    let txt = std::fs::read_to_string(std::env::var("DIP99_RACE").unwrap()).unwrap();
    let mut tx: std::collections::HashMap<&str, (UpdateTx, u64, u64, Vec<Pk>)> = Default::default();
    let mut arr: Vec<(&str, u64, &str)> = Vec::new();
    let b58 = |s: &str| bs58::decode(s).into_vec().unwrap();
    for l in txt.lines() { let p: Vec<&str> = l.split('\t').collect(); if p[0] == "T" {
        let (slot, idx) = (p[3].parse().unwrap(), p[4].parse().unwrap());
        let mut logs = vec![inv()]; logs.extend(p[7].split(',').filter(|x| !x.is_empty()).map(|x| format!("Program data: {x}")));
        let mut u = mk(0, b58(p[6]).try_into().unwrap(), slot, idx, logs, p[5] == "0"); u.transaction.as_mut().unwrap().signature = b58(p[2]);
        let m = if p[5] == "1" { events(&u).1 } else { Vec::new() }; tx.insert(p[1], (u, slot, idx, m));
    } else { arr.push((p[1], p[2].parse().unwrap(), p[3])); } }
    let id = |f: &str| ["ams", "fra", "ny"].iter().position(|x| *x == f).unwrap() as u16;
    let t0 = arr[0].1;
    let dead = (t0 + 60_000 * MS)..(t0 + 129_000 * MS);
    for (what, feeds) in [("ams + fra", 2usize), ("ams + fra + ny", 3), ("ams + fra, 1 of 200 missing in each", 2), ("ams + fra, ams dead for 69 s", 2)] {
        let m = ExecMerge::new((0..feeds as u16).map(|i| (i, ["ams", "fra", "ny"][i as usize].to_string())).collect(), US).unwrap();
        let c = FeedCounters::default();
        let mut got: Vec<&str> = Vec::new(); let mut last: std::collections::HashMap<Pk, (u64, u64, u16)> = Default::default(); let (mut back, mut back_own) = (0u64, 0u64);
        let mut want: std::collections::HashSet<&str> = Default::default(); let mut cost = Vec::new();
        for (n, (f, t, h)) in arr.iter().enumerate() {
            let f = id(f); if f as usize >= feeds { continue; }
            if what.contains("missing") && (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32 & 0xFFFF_FFFF < (1u64 << 32) / 200 { continue; }
            if what.contains("dead") && f == 0 && dead.contains(t) { continue; }
            want.insert(h);
            let (u, slot, idx, mints) = &tx[h];
            let u = u.clone(); let mut hit = false;
            let q = std::time::Instant::now(); m.take(f, u, *t, &c, |u| { hit = true; std::mem::forget(u); true }); cost.push(q.elapsed().as_nanos() as u64);
            if hit { got.push(h); for k in mints { let e = last.entry(*k).or_insert((0, 0, f)); if (*slot, *idx) < (e.0, e.1) { if e.2 == f { back_own += 1 } else { back += 1; println!("dip99 real arrivals: behind, copy {n}, {:.3} s after the start: slot {slot} idx {idx} of stream {f}, the newest {e:?}", (*t - t0) as f64 / 1e9); } } else { *e = (*slot, *idx, f); } } }
        }
        let uniq: std::collections::HashSet<&str> = got.iter().copied().collect();
        cost.sort_unstable();
        println!("dip99 real arrivals, {what}: {} transactions, {} passed, {} twice, {} left out; a token's trade behind a later one: {back} from the other stream, {back_own} in the stream's own order; a copy costs p50 {:.1} p99 {:.1} us", want.len(), got.len(),
            got.len() - uniq.len(), want.len() - uniq.len(), cost[cost.len() / 2] as f64 / 1e3, cost[cost.len() * 99 / 100] as f64 / 1e3);
        println!("dip99 real arrivals {}", m.record(0));
        assert_eq!((got.len() - uniq.len(), back), (0, 0));
    }
}
