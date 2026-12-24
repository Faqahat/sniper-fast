//! dip99: SEVERAL EXECUTED STREAMS, EVERY TRANSACTION ONCE. Two yellowstone-tx streams of two companies deliver the same executed
//! transactions. Without this gate each copy goes through every side tap and the whole engine on its own (5 Dec, r124: one landed buy was
//! booked as two fills 2 ms apart, a sale of twice the tokens failed with 6023, a false loss of 0.711 SOL stopped the run).
//!
//! THE ONE PLACE: `take` stands in the executed streams' tasks (grpc.rs `feed_once`), in front of `tx_stream_item`: before every side tap
//! (own failures, record book, gate / fail / rival / HM1 taps, balances, recorder) and before the engine's channel. It exists only with two or
//! more enabled yellowstone-tx feeds (`feeds::start_merged`); shred feeds never come here, so a not yet executed copy can neither hide an
//! executed one nor be hidden by one.
//!
//! WHAT COUNTS (key = the full 64-byte signature):
//!  * the first COMPLETE copy goes on; every later one is only counted (who was first, by how much, do slot / index / events agree).
//!  * INCOMPLETE: no meta, or a success without its log lines (the pump events are read from them). It never counts and never blocks the
//!    complete copy of another stream. A failed transaction needs its error only; without log lines it is held back while its stream also
//!    delivers successes without them. OUR OWN failed transaction with an error always counts.
//!  * a copy that differs from the first: slot and index of the first stay. Two exceptions, both at most once: the first copy said FAILED and a
//!    later one says OK (a dropped block; the later landing is real), and the first copy had no pump event and a later one has (cut logs).
//!  * the same signature again in ANOTHER slot (the first block was dropped, it landed again), from any stream: a later copy like any other.
//!  * LATE first copies: one that is more than LATE_SLOTS behind another living stream or the newest slot passed, or behind a later trade of
//!    the same token that came from another stream, would bring an old price and old reserves: it is left out and counted, a hole as one stream
//!    has today. Our own transaction still counts up to OWN_LATE_SLOTS (its fill / its fee is ours to know).
//! ORDER: judging, the taps and the hand-over to the engine happen under one lock, so the engine sees each stream's own order.
//! MEMORY: signatures are kept KEEP_NS (150 s, more than the 69 s outage of 24 Dec) and at most MAX_SIGS; our own for the whole run.
use super::grpc::UpdateTx;
use super::FeedCounters;
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// a stream's bit in `Ent::seen`: at most 8 executed streams
pub const MAX_STREAMS: usize = 8;
pub const KEEP_NS: u64 = 150_000_000_000;
pub const MAX_SIGS: usize = 400_000;
pub const MAX_OWN: usize = 100_000;
/// a first copy more than this many slots behind is old news
pub const LATE_SLOTS: u64 = 2;
/// ... our own transaction: up to here (2.6 s; after that the engine has long read its token account over RPC)
pub const OWN_LATE_SLOTS: u64 = 12;
/// a stream without a message for this long says nothing about where the chain is
const LIVING_NS: u64 = 2_000_000_000;
/// every first copy was late for this long (the clock is wrong, not the copies): the clock starts again
const RESET_NS: u64 = 3_000_000_000;
const RESET_N: u32 = 50;

/// 4 buckets per factor of 2, microseconds
const HB: usize = 128;
#[derive(Clone)]
struct Hist { b: [u32; HB], n: u64, max: u64 }
impl Default for Hist { fn default() -> Hist { Hist { b: [0; HB], n: 0, max: 0 } } }
impl Hist {
    fn add(&mut self, ns: u64) { let us = ns / 1_000; let i = (((us + 1) as f64).log2() * 4.0) as usize; self.b[i.min(HB - 1)] += 1; self.n += 1; self.max = self.max.max(ns); }
    /// the bucket's upper edge, ms (never above the largest value seen)
    fn q(&self, q: f64) -> Option<f64> {
        if self.n == 0 { return None; }
        let want = ((self.n - 1) as f64 * q) as u64;
        let mut c = 0u64;
        for (i, k) in self.b.iter().enumerate() { c += *k as u64; if c > want { return Some(((2f64.powf((i + 1) as f64 / 4.0) - 1.0) / 1e3).min(self.max as f64 / 1e6)); } }
        None
    }
}

#[derive(Clone, Copy)]
struct Ent { t: u64, slot: u64, idx: u32, first: u8, seen: u8, ok: bool, ev: u16, lines: u16 }

/// a stream's latest COMPLETE copy: its slot and time; whether its last success came without log lines
#[derive(Default, Clone, Copy)]
struct Last { slot: u64, t: u64, bare: bool }

/// one stream's counts since the last record
#[derive(Default, Clone)]
struct St { copies: u64, first: u64, second: u64, again: u64, weak: u64, late: u64, old: u64, no_inner: u64, alone: u64, lag: Hist }

#[derive(Default)]
struct Book {
    m: FxHashMap<[u8; 64], Ent>,
    q: VecDeque<(u64, [u8; 64])>,
    own: FxHashMap<[u8; 64], Ent>,
    last: Vec<Last>,
    /// the newest slot passed; first copies left out as late since the last one passed, when that was
    top: u64, late_run: u32, last_pass: u64,
    /// token -> the newest trade passed (slot, index, stream), of the last ~1,000 slots
    mints: FxHashMap<Pk, (u64, u32, u8)>, mints_slot: u64,
    st: Vec<St>,
    /// two copies compared: same index / another one; another slot; other pump events; FAILED then OK / OK then FAILED; events only in a later copy
    idx_same: u64, idx_diff: u64, slot_diff: u64, ev_diff: u64, fail_ok: u64, ok_fail: u64, ev_late: u64, own_late: u64, resets: u64, full: u64,
    passed: u64, dropped: u64,
    /// MAX_SIGS (a test takes less)
    cap: usize,
}

pub struct ExecMerge {
    /// (`Arrival::feed`, name); the first one is the MAIN stream, the others are its backups
    streams: Vec<(u16, String)>,
    own: Pk,
    b: Mutex<Book>,
    /// per stream: when its last complete copy came (ns; 0 = none yet)
    good: Vec<AtomicU64>,
}

/// what one copy says, read without the lock
struct View { sig: [u8; 64], own: bool, ok: bool, meta: bool, logs: usize, lines: u16, no_inner: bool }
fn view(u: &UpdateTx, own: &Pk) -> Option<View> {
    let i = u.transaction.as_ref()?;
    let sig: [u8; 64] = i.signature.as_slice().try_into().ok()?;
    let payer = i.transaction.as_ref()?.message.as_ref()?.account_keys.first();
    let own = payer.is_some_and(|k| k[..] == own[..]);
    Some(match i.meta.as_ref() {
        None => View { sig, own, ok: true, meta: false, logs: 0, lines: 0, no_inner: true },
        Some(m) => View { sig, own, ok: m.err.is_none(), meta: true, logs: if m.log_messages_none { 0 } else { m.log_messages.len() },
            lines: m.log_messages.iter().filter(|l| l.starts_with("Program data: ")).count().min(u16::MAX as usize) as u16, no_inner: m.inner_instructions_none || m.inner_instructions.is_empty() },
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Take { Pass, Drop }

impl ExecMerge {
    /// None with fewer than two streams (nothing to merge)
    pub fn new(streams: Vec<(u16, String)>, own: Pk) -> Option<ExecMerge> {
        if streams.len() < 2 || streams.len() > MAX_STREAMS { return None; }
        let n = streams.len();
        Some(ExecMerge { b: Mutex::new(Book { last: vec![Last::default(); n], st: vec![St::default(); n], cap: MAX_SIGS, ..Default::default() }), good: (0..n).map(|_| AtomicU64::new(0)).collect(), streams, own })
    }
    pub fn streams(&self) -> &[(u16, String)] { &self.streams }
    /// when stream `feed` last delivered a COMPLETE copy (None: not an executed stream)
    pub fn good_ns(&self, feed: u16) -> Option<u64> { self.streams.iter().position(|s| s.0 == feed).map(|k| self.good[k].load(Ordering::Relaxed)) }

    /// one message of stream `feed`. `pass`: what happens to it without a second stream (the taps and the hand-over); false = the engine is gone
    pub fn take(&self, feed: u16, u: UpdateTx, t: u64, c: &FeedCounters, pass: impl FnOnce(UpdateTx) -> bool) -> bool {
        // nothing to compare by (no signature, no transaction): as without the gate
        let (Some(k), Some(v)) = (self.streams.iter().position(|s| s.0 == feed), view(&u, &self.own)) else { return pass(u) };
        let mut g = self.b.lock().unwrap_or_else(|e| e.into_inner());
        if g.judge(k, &v, &u, t, &self.good[k]) == Take::Pass { return pass(u); }
        drop(g);
        // the stream is alive all the same (`forward` counts the copies that go on)
        c.packets.fetch_add(1, Ordering::Relaxed);
        c.txs.fetch_add(1, Ordering::Relaxed);
        c.seen(u.slot, t);
        true
    }

    /// the run's totals for the status line
    pub fn line(&self) -> String {
        let g = self.b.lock().unwrap_or_else(|e| e.into_inner());
        format!(" | EXECUTED x{}: passed {} second copies {} signatures {} ({} ours) index differs {} slot differs {} events differ {} fail->ok {}", self.streams.len(), g.passed, g.dropped, g.m.len(), g.own.len(),
            g.idx_diff, g.slot_diff, g.ev_diff, g.fail_ok)
    }
    /// the race since the last record (the per-stream counts start again), the run's totals
    pub fn record(&self, t: u64) -> Value {
        let mut g = self.b.lock().unwrap_or_else(|e| e.into_inner());
        let st = std::mem::replace(&mut g.st, vec![St::default(); self.streams.len()]);
        let v: Vec<Value> = st.iter().zip(&self.streams).enumerate().map(|(i, (s, (_, n)))| json!({"name": n, "role": if i == 0 { "main" } else { "backup" }, "copies": s.copies, "first": s.first, "second": s.second,
            "again": s.again, "alone": s.alone, "incomplete": s.weak, "late": s.late, "behind_token": s.old, "no_inner": s.no_inner, "lag_ms_p50": s.lag.q(0.5), "lag_ms_p90": s.lag.q(0.9), "lag_ms_p99": s.lag.q(0.99),
            "lag_ms_max": (s.lag.n > 0).then_some(s.lag.max as f64 / 1e6)})).collect();
        json!({"ev": "exec_merge", "t": t, "slot": g.top, "streams": v, "run": {"passed": g.passed, "dropped": g.dropped, "idx_same": g.idx_same, "idx_diff": g.idx_diff, "slot_diff": g.slot_diff, "ev_diff": g.ev_diff,
            "fail_ok": g.fail_ok, "ok_fail": g.ok_fail, "ev_late": g.ev_late, "own_late": g.own_late, "resets": g.resets, "full": g.full, "sigs": g.m.len(), "own": g.own.len()}})
    }
    #[cfg(test)]
    fn sizes(&self) -> (usize, usize, usize, usize) { let g = self.b.lock().unwrap(); (g.m.len(), g.q.len(), g.own.len(), g.mints.len()) }
    #[cfg(test)]
    fn run(&self) -> Value { self.record(0)["run"].clone() }
}

impl Book {
    fn prune(&mut self, t: u64) {
        while let Some(&(t0, k)) = self.q.front() {
            if t0 + KEEP_NS > t && self.q.len() < self.cap { break; }
            if t0 + KEEP_NS > t { self.full += 1; }
            self.q.pop_front();
            if let Some(e) = self.m.remove(&k) { if e.seen.count_ones() == 1 { self.st[e.first as usize].alone += 1; } }
        }
    }

    fn judge(&mut self, k: usize, v: &View, u: &UpdateTx, t: u64, good: &AtomicU64) -> Take {
        self.prune(t);
        let bit = 1u8 << k;
        let idx = u.transaction.as_ref().map_or(0, |i| i.index).min(u32::MAX as u64) as u32;
        self.st[k].copies += 1;
        // INCOMPLETE
        let bare = v.logs == 0;
        let weak = !v.meta || (v.ok && bare) || (!v.ok && bare && !v.own && self.last[k].bare);
        let l = &mut self.last[k];
        if v.ok { l.bare = weak; }
        // (an incomplete copy says nothing about where the chain is either: a fast stream without log lines must not make the complete one "late")
        if weak { self.st[k].weak += 1; self.dropped += 1; return Take::Drop; }
        let before = l.slot;
        if !l.bare { (l.slot, l.t) = (u.slot, t); }
        good.store(t, Ordering::Relaxed);
        if v.no_inner { self.st[k].no_inner += 1; }
        // A LATER COPY: counted; it goes on only when it brings what the first one lacked
        let mut up = false;
        if let Some(e) = if v.own { self.own.get_mut(&v.sig) } else { self.m.get_mut(&v.sig) } {
            let s = &mut self.st[k];
            if e.seen & bit != 0 { s.again += 1; } else {
                e.seen |= bit; s.second += 1; s.lag.add(t.saturating_sub(e.t));
                if e.slot == u.slot { if e.idx == idx { self.idx_same += 1; } else { self.idx_diff += 1; } }
            }
            if e.slot != u.slot { self.slot_diff += 1; }
            if v.ok && !e.ok { self.fail_ok += 1; up = true; }
            else if e.ok && !v.ok { self.ok_fail += 1; }
            else if v.ok && v.lines != e.lines { if e.ev == 0 && events(u).0 > 0 { self.ev_late += 1; up = true; } else { self.ev_diff += 1; } }
            if !up { self.dropped += 1; return Take::Drop; }
        }
        // OLD NEWS? behind the other living streams, or the newest slot passed
        let head = self.last.iter().enumerate().filter(|(j, l)| *j != k && l.t + LIVING_NS > t).map(|(_, l)| l.slot).max().unwrap_or(0).max(self.top);
        if head.saturating_sub(u.slot) > if v.own { OWN_LATE_SLOTS } else { LATE_SLOTS } {
            self.late_run += 1;
            if v.own { self.own_late += 1; }
            if self.late_run < RESET_N || self.last_pass + RESET_NS > t { self.st[k].late += 1; self.dropped += 1; return Take::Drop; }
            self.top = 0; self.resets += 1;
        }
        // ... or behind a later trade of the same token that another stream brought (in the same slot only while the streams agree on the index)
        let (n, mints) = if v.ok && v.lines > 0 { events(u) } else { (0, Vec::new()) };
        let by_idx = self.idx_same >= 20 && self.idx_diff * 50 < self.idx_same;
        if !v.own && mints.iter().any(|m| self.mints.get(m).is_some_and(|&(s, i, f)| f as usize != k && (s > u.slot || (s == u.slot && by_idx && i > idx)))) {
            self.st[k].old += 1; self.dropped += 1;
            return Take::Drop;
        }
        // IT COUNTS
        if up {
            if let Some(e) = if v.own { self.own.get_mut(&v.sig) } else { self.m.get_mut(&v.sig) } { (e.ok, e.ev, e.lines, e.slot, e.idx) = (true, n, v.lines, u.slot, idx); }
        } else {
            let e = Ent { t, slot: u.slot, idx, first: k as u8, seen: bit, ok: v.ok, ev: n, lines: v.lines };
            if v.own { if self.own.len() < MAX_OWN { self.own.insert(v.sig, e); } } else { self.m.insert(v.sig, e); self.q.push_back((t, v.sig)); }
            self.st[k].first += 1;
        }
        // the newest slot passed: a jump counts once the stream's next message confirms it (one wrong slot number must not hide the chain)
        self.top = self.top.max(u.slot.min(before + 1));
        for m in mints { let e = self.mints.entry(m).or_insert((0, 0, 0)); if (u.slot, idx) >= (e.0, e.1) { *e = (u.slot, idx, k as u8); } }
        if u.slot > self.mints_slot + 8 || self.mints_slot > u.slot + 1_000 { self.mints_slot = u.slot; self.mints.retain(|_, x| x.0 + 1_000 > u.slot); }
        self.passed += 1; self.late_run = 0; self.last_pass = t;
        Take::Pass
    }
}

/// the pump events of a copy: how many, the tokens traded or created
fn events(u: &UpdateTx) -> (u16, Vec<Pk>) {
    let Some(m) = u.transaction.as_ref().and_then(|i| i.meta.as_ref()) else { return (0, Vec::new()) };
    let (t, c) = (crate::dip::trade_events(&m.log_messages), crate::dip::create_events(&m.log_messages));
    let n = (t.len() + c.len()).min(u16::MAX as usize) as u16;
    let mut v: Vec<Pk> = Vec::with_capacity(2);
    for x in t.iter().map(|e| e.mint).chain(c.iter().map(|e| e.mint)) { if !v.contains(&x) { v.push(x); } }
    (n, v)
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
