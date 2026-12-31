// =====================================================================================================================
// dip118 CREW, THE CORE (pure: no clock, no network, no key; reads and writes only the files it is handed).
// A group of 2-12 wallets buys one standard curve coin in one slot, neighbours at most 3 places apart: the frozen CREWMODEL of
// sniper-goal15-1227/crew (src/crew4.cpp = the builder this file follows line by line, out/FREEZE.txt) in the frozen form of
// sniper-crewopt-1231 (out/FROZEN.txt). The builder reads a whole tape twice; this core takes the same trades one by one in chain
// order and gives the same 117 numbers an event (60 of them are the models' inputs), known at the group's last buy:
//   * the coin so far: its rows since the tape's start (the day's turn in a run), each wallet's tokens, the rows of the last 100 slots
//   * records of pairs / wallets / fee prints / launchers: an event's two paper results enter 65 slots after it
//   * wallets' own trades (first slot, coins, money in and out), as of just before the group's first buy
// The frozen binary was built with fused multiply-adds (g++ -O2 -march=native); the same places are fused here (`mul_add`).
// CREW is a model of its own: nothing of any other arm goes in, nothing of it goes out to them.
// =====================================================================================================================
use crate::markhor_sleep::Sleep;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileExt;

pub type Pk = [u8; 32];
pub const NF: usize = 117;
pub const NAMES: [&str; NF] = ["w", "rows", "span", "pos", "R0", "R1", "jump", "age", "born", "ntr", "nbuyers", "nhold", "peak", "offpeak", "gap", "b5", "s5", "b20", "n100", "bsh100", "m5", "m20", "m100", "top1", "top5", "lhold", "lin", "known", "gtok", "gheld", "ssol", "smax", "smin", "scv", "slast", "fee", "feemax", "feerng", "tip", "tipmax", "othersg", "nsg", "nev", "fbp", "nburst", "sbprev", "hour",
    "pn", "ptied", "pp30", "psh", "pew", "pwin", "page", "plast", "phold", "prun", "pnp", "n3", "n1sh", "n3sh", "pnmean", "mxew", "mxsh", "tiedmax", "wcmin", "wcmax", "wcmean", "wamin", "wamax", "fresh", "wpmean", "wpmax", "wpmin", "whold", "wroi", "wroimin", "wroimax", "wpnl", "wburst",
    "q0n", "q0sh", "q0ew", "q0win", "q0last", "q1n", "q1sh", "q1ew", "q1win", "q1last", "q2n", "q2sh", "q2ew", "q2win", "q2last", "lbn", "lbsh", "lbew", "lnc", "lroi", "lage", "mkt", "mkt2", "psh2", "pew2", "mxsh2", "mxew2", "wp2mean", "wp2max", "wp2min", "q0sh2", "q0ew2", "q1sh2", "q1ew2", "q2sh2", "q2ew2", "lbsh2"];
/// the models' 60 inputs in the order of crew/src/final.py (C2)
pub const INPUTS: [&str; 60] = ["w", "R0", "R1", "jump", "age", "pn", "ptied", "pp30", "psh", "pew", "pwin", "mxsh", "mxew", "tiedmax", "wpmean", "wpmax", "wroi", "q1sh", "q1n", "q2sh", "q0sh", "phold", "prun", "ssol", "offpeak", "nbuyers", "b20", "gap", "m20", "top1", "gtok", "lbsh", "hour", "pos", "span",
    "psh2", "pew2", "mxsh2", "mxew2", "wp2mean", "wp2max", "wp2min", "q0sh2", "q1sh2", "q1ew2", "q2sh2", "lbsh2", "mkt2", "wcmin", "wcmax", "wamin", "tip", "tipmax", "fee", "feemax", "b5", "slast", "smax", "n100", "othersg"];
/// the models' 60 inputs out of an event's 117 numbers
pub fn inputs(f: &[f32; NF]) -> [f32; 60] { use std::sync::OnceLock; static C: OnceLock<[usize; 60]> = OnceLock::new(); C.get_or_init(|| INPUTS.map(col)).map(|i| f[i]) }
pub fn col(name: &str) -> usize { NAMES.iter().position(|n| *n == name).expect("a name of the 117") }

/// SOL x tokens of the standard curve, as the builder writes it
const K: f64 = 30.0 * 1.073e15 / 1e6;
const FEE: f64 = 0.0125;
const TRIP: f64 = 0.0029;
const AGE0: u32 = 30;
const PLS: i64 = 105;
/// an event's results enter the records when a trade more than so many slots later is seen
pub const CLOSE: u32 = 65;
/// a coin not traded for so many slots (about a day) leaves the table of the day's coins at the day's turn
pub const RETIRE: u32 = 400_000;

#[inline]
pub fn fm(mut x: u64) -> u64 { x ^= x >> 33; x = x.wrapping_mul(0xff51afd7ed558ccd); x ^= x >> 33; x = x.wrapping_mul(0xc4ceb9fe1a85ec53); x ^= x >> 33; x }
/// the builder's number of an address (wallet or coin)
#[inline]
pub fn key(p: &Pk) -> u64 { let a = u64::from_le_bytes(p[0..8].try_into().unwrap()); let b = u64::from_le_bytes(p[8..16].try_into().unwrap()); let h = a ^ fm(b); if h == 0 { 1 } else { h } }
/// the builder's test of the standard curve (raw units), 0.2 %
#[inline]
pub fn standard(vsol: u64, vtok: u64) -> bool { ((vsol as f64 * vtok as f64) / 3.219e25 - 1.0).abs() < 2e-3 }

// ---------------------------------------------------------------------------------------------------------------------
// records
// ---------------------------------------------------------------------------------------------------------------------
/// what a table keeps asleep in a file: N bytes a record
pub trait Bytes<const N: usize>: Copy + Default { fn put(&self, o: &mut Vec<u8>); fn get(b: &[u8]) -> Self; }
fn f4(b: &[u8], i: usize) -> f32 { f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()) }
fn u4(b: &[u8], i: usize) -> u32 { u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()) }

/// the pay record of a key (pair / wallet / fee print / launcher)
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rec { pub sum2: f32, pub ew2: f32, pub sum: f32, pub ew: f32, pub run: f32, pub hold: f32, pub n: u32, pub np: u32, pub win: u32, pub last: u32, pub first: u32, pub lastcoin: u32 }
impl Bytes<48> for Rec {
    fn put(&self, o: &mut Vec<u8>) { for x in [self.sum2, self.ew2, self.sum, self.ew, self.run, self.hold] { o.extend_from_slice(&x.to_le_bytes()); } for x in [self.n, self.np, self.win, self.last, self.first, self.lastcoin] { o.extend_from_slice(&x.to_le_bytes()); } }
    fn get(b: &[u8]) -> Rec { Rec { sum2: f4(b, 0), ew2: f4(b, 1), sum: f4(b, 2), ew: f4(b, 3), run: f4(b, 4), hold: f4(b, 5), n: u4(b, 6), np: u4(b, 7), win: u4(b, 8), last: u4(b, 9), first: u4(b, 10), lastcoin: u4(b, 11) } }
}
/// a wallet's own trades. flags: 1 = it has a group record
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Wal { pub first: u32, pub nc: u32, pub nclosed: u32, pub pnl: f32, pub spent: f32, pub hold: f32, pub flags: u32 }
impl Bytes<28> for Wal {
    fn put(&self, o: &mut Vec<u8>) { for x in [self.first, self.nc, self.nclosed] { o.extend_from_slice(&x.to_le_bytes()); } for x in [self.pnl, self.spent, self.hold] { o.extend_from_slice(&x.to_le_bytes()); } o.extend_from_slice(&self.flags.to_le_bytes()); }
    fn get(b: &[u8]) -> Wal { Wal { first: u4(b, 0), nc: u4(b, 1), nclosed: u4(b, 2), pnl: f4(b, 3), spent: f4(b, 4), hold: f4(b, 5), flags: u4(b, 6) } }
}
/// a coin that is not traded now: first slot seen, highest reserve, first buyer at 30 SOL (0: not seen from its first trade), last slot
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Old { pub s0: u32, pub peak: f32, pub launcher: u64, pub last: u32 }
impl Bytes<20> for Old {
    fn put(&self, o: &mut Vec<u8>) { o.extend_from_slice(&self.s0.to_le_bytes()); o.extend_from_slice(&self.peak.to_le_bytes()); o.extend_from_slice(&self.launcher.to_le_bytes()); o.extend_from_slice(&self.last.to_le_bytes()); }
    fn get(b: &[u8]) -> Old { Old { s0: u4(b, 0), peak: f4(b, 1), launcher: u64::from_le_bytes(b[8..16].try_into().unwrap()), last: u4(b, 4) } }
}
/// one event's results into a record (the builder's `upd`). `lo`: the tape's (the day's) first slot: a "same coin as last time" of an earlier tape does not count
fn upd(r: &mut Rec, s: u32, coin: u32, pay: f32, run: f32, hold: f32, pay2: f32, lo: u32) {
    if !pay.is_nan() { r.ew2 = if r.np != 0 { r.ew2.mul_add(0.8, pay2 * 0.2) } else { pay2 }; r.sum2 += pay2; }
    if r.n == 0 { r.first = s; }
    if r.n == 0 || r.lastcoin != coin || r.last <= lo { r.n += 1; }
    r.lastcoin = coin; r.last = s;
    if !pay.is_nan() { r.ew = if r.np != 0 { r.ew.mul_add(0.8, pay * 0.2) } else { pay }; r.sum += pay; r.np += 1; r.win += (pay > 0.0) as u32; }
    r.run += run; r.hold += hold;
}
fn stat(r: &Rec) -> [f32; 4] { [(r.n as f64).ln_1p() as f32, ((r.sum / (r.np as f32 + 3.0)) as f64 * 1e3) as f32, if r.np != 0 { (r.ew as f64 * 1e3) as f32 } else { 0.0 }, (r.win as f32 + 0.35f32 * 3.0) / (r.np as f32 + 3.0)] }

/// a table whose idle records sleep in a file (markhor_sleep.rs): a record wakes the first time its key is asked for
pub struct Tab<T: Bytes<N>, const N: usize> { pub awake: FxHashMap<u64, T>, pub asleep: Option<Sleep<N>>, pub fresh: usize, pub sick: bool }
impl<T: Bytes<N>, const N: usize> Default for Tab<T, N> { fn default() -> Self { Tab { awake: FxHashMap::default(), asleep: None, fresh: 0, sick: false } } }
impl<T: Bytes<N>, const N: usize> Tab<T, N> {
    fn wake(&mut self, k: u64) -> bool {
        if self.awake.contains_key(&k) { return true; }
        let Some(s) = &self.asleep else { return false };
        match s.find(k) { Ok(Some(b)) => { self.awake.insert(k, T::get(&b)); true } Ok(None) => false, Err(_) => { self.sick = true; false } }
    }
    pub fn peek(&mut self, k: u64) -> Option<&T> { if self.wake(k) { self.awake.get(&k) } else { None } }
    pub fn has(&mut self, k: u64) -> bool { self.wake(k) }
    pub fn entry(&mut self, k: u64) -> &mut T { if !self.wake(k) { self.fresh += 1; } self.awake.entry(k).or_default() }
    pub fn len(&self) -> usize { self.asleep.as_ref().map_or(0, |s| s.len()) + self.fresh }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn bytes(&self) -> usize { self.awake.capacity() * (N + 8 + 1) + self.asleep.as_ref().map_or(0, |s| s.bytes()) }
}
/// the wallets: a number for each one met in this run (their tokens in each coin hang on it)
#[derive(Default)]
pub struct Wallets { pub ix: FxHashMap<u64, u32>, pub key: Vec<u64>, pub w: Vec<Wal>, pub asleep: Option<Sleep<28>>, pub fresh: usize, pub sick: bool }
impl Wallets {
    pub fn id(&mut self, k: u64) -> u32 {
        if let Some(i) = self.ix.get(&k) { return *i; }
        let mut w = Wal::default();
        match self.asleep.as_ref().map(|s| s.find(k)) { Some(Ok(Some(b))) => w = Wal::get(&b), Some(Err(_)) => self.sick = true, _ => self.fresh += 1 }
        let i = self.w.len() as u32; self.ix.insert(k, i); self.key.push(k); self.w.push(w); i
    }
    pub fn len(&self) -> usize { self.asleep.as_ref().map_or(0, |s| s.len()) + self.fresh }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn bytes(&self) -> usize { self.ix.capacity() * 13 + self.key.capacity() * 8 + self.w.capacity() * 28 + self.asleep.as_ref().map_or(0, |s| s.bytes()) }
}
#[derive(Default)]
pub struct Pair { pub rec: Rec, pub ring: Box<[f32]> }

// ---------------------------------------------------------------------------------------------------------------------
// the stream
// ---------------------------------------------------------------------------------------------------------------------
/// one trade as the feed (or a tape) shows it
#[derive(Clone, Copy, Debug)]
pub struct Tr { pub s: u32, pub i: u32, pub j: u8, pub buy: bool, pub mint: Pk, pub user: Pk, pub payer: Pk, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub fee: u32, pub tip: u32, pub fbp: u16, pub nev: u16 }
#[derive(Clone, Copy)]
struct Row { s: u32, i: u16, j: u8, buy: bool, u: u64, sg: u64, v: f64, t: f64, sol: f32, fee: u32, tip: u32, fbp: u16, nev: u16 }
/// a wallet's tokens in one coin (since the tape's start) and what it paid. meta: 1 = bought in the window, 2 = sold, the rest = its turn in the coin's list of holders
#[derive(Clone, Copy, Default)]
struct Pos { hold: f64, spent: f32, tok: f32, s0: u32, meta: u32 }
struct Chain { x: u64, y: u64, s: u32, seqx: u64, pks: Vec<Pk>, eval: Option<Box<Eval>> }
struct Coin {
    key: u64, pk: Pk, s0: u32, launcher: u64, peak: f64, last_s: u32, broken: bool, /// its turn among this run's trades when it was first met, + 1 (0: it comes from the start file)
    seq0: u64,
    /// rows so far (never reset); the tape's first row; the rows kept and the number of the first one
    n: u64, a: u64, first_s: u32, ring: VecDeque<Row>, base: u64,
    applied: u64, nbuyers: u32, hold: FxHashMap<u32, Pos>, hseq: u32, nb: u32, lastb: u32, chain: Option<Chain>, open: u32, keep: u64,
}
/// a group as it stands at one of its buys: the builder's event if no further buy follows
#[derive(Clone, Debug)]
pub struct Eval {
    pub mint: Pk, pub coin: u64, pub slot: u32, pub x_i: u16, pub y_i: u16, pub y_j: u8, pub rows: u32, pub nw: u8, pub w: [u64; 12], pub wpk: Vec<Pk>, pub v1: f64, pub feat: Box<[f32; NF]>,
    pub ground: bool, pub h: f64, pub e: f64, pub score: f32, /// seen from its first trade, nothing missed since
    pub whole: bool, pub seqx: u64, pk3: [u64; 3],
}
pub enum Out { /** a group grew by a buy and stands on the ground: scored as if this buy were the last */ Step(Box<Eval>), /** the group is whole: the frozen event */ Final(Box<Eval>) }
struct Ev { c: u32, s: u32, seqx: u64, y: u64, v1: f64, nw: u8, w: [u64; 12], pk3: [u64; 3] }
#[derive(Default, Clone, Copy, Debug)]
pub struct Count { pub rows: u64, pub late: u64, pub dup: u64, pub bad_rows: u64, pub events: u64, pub ground: u64, pub closed: u64, pub cross: u64, pub approx: u64, pub steps: u64 }

pub struct Core {
    pub wal: Wallets, pub wrec: Tab<Rec, 48>, pub prints: Tab<Rec, 48>, pub launch: Tab<Rec, 48>, pub old: Tab<Old, 20>, pub pairs: FxHashMap<(u64, u64), Pair>,
    coins: Vec<Coin>, cix: FxHashMap<u64, u32>, pub bad: FxHashSet<u64>,
    pq: VecDeque<Ev>, pub mk: f64, pub mq: f64, /// the tape's (the day's) first slot
    pub lo: u32, pub cur: u32, seq: u64, undo: Vec<(u64, u32, Wal)>, open: Vec<u32>, sizes: Vec<(u32, u32, u32)>,
    /// a hole in the stream at this slot: the coins met before it are not whole (`hole_mark`: how many trades this run had taken then)
    pub hole: u32, hole_mark: u64, /// a coin that leaves the standard curve is known as such from that trade on (a run); else the caller names them first (a tape, as the builder)
    pub live_bad: bool, pub steps: bool, pub model: Option<Model>, pub out: Vec<Out>, pub n: Count, sweep_at: u32,
}
impl Default for Core { fn default() -> Core { Core::new() } }
const NS: usize = 2048;
impl Core {
    pub fn new() -> Core {
        Core { wal: Wallets::default(), wrec: Tab::default(), prints: Tab::default(), launch: Tab::default(), old: Tab::default(), pairs: FxHashMap::default(), coins: Vec::new(), cix: FxHashMap::default(), bad: FxHashSet::default(),
            pq: VecDeque::new(), mk: 0.0, mq: 0.0, lo: 0, cur: 0, seq: 0, undo: Vec::new(), open: Vec::new(), sizes: vec![(0, 0, 0); NS], hole: 0, hole_mark: 0, live_bad: true, steps: false, model: None, out: Vec::new(), n: Count::default(), sweep_at: 0 }
    }
    pub fn sick(&self) -> bool { self.wal.sick || self.wrec.sick || self.prints.sick || self.launch.sick || self.old.sick }
    pub fn coins(&self) -> usize { self.coins.len() }
    pub fn open_events(&self) -> usize { self.pq.len() }
    /// the block of `slot` held `n` transactions (the tape's count; in a run the entries feed's)
    pub fn size_exact(&mut self, slot: u32, n: u32) { let e = &mut self.sizes[slot as usize % NS]; if e.0 != slot { *e = (slot, 0, 0); } e.1 = n; }
    /// a transaction at place `i` of `slot` was seen
    pub fn saw(&mut self, slot: u32, i: u32) { let e = &mut self.sizes[slot as usize % NS]; if e.0 != slot { *e = (slot, 0, 0); } e.2 = e.2.max(i + 1); }
    /// the highest place seen in `slot`, + 1 (0: nothing of it was seen); is its block's size known?
    pub fn seen(&self, slot: u32) -> (u32, bool) { let e = self.sizes[slot as usize % NS]; if e.0 == slot { (e.2, e.1 > 0) } else { (0, false) } }
    fn size(&mut self, slot: u32) -> i64 { let e = self.sizes[slot as usize % NS]; if e.0 != slot { return 0; } if e.1 > 0 { e.1 as i64 } else { if e.2 > 0 { self.n.approx += 1; } e.2 as i64 } }
    /// places from row a to row b of a coin (b not before a)
    fn dist(&mut self, a: &Row, b: &Row) -> i64 { let mut d = b.i as i64 - a.i as i64; let mut s = a.s; while s < b.s { d += self.size(s); s += 1; if b.s - s > NS as u32 { return i64::MAX / 2; } } d }

    /// one trade, in chain order. `inwin`: inside the tape's window (always in a run); `secs`: its time (unix seconds)
    pub fn row(&mut self, t: &Tr, inwin: bool, secs: f64) {
        self.n.rows += 1;
        if t.s != self.cur { if t.s < self.cur { self.n.late += 1; if let Some(c) = self.cix.get(&key(&t.mint)) { self.coins[*c as usize].broken = true; } return; } self.slot_turn(t.s); }
        if inwin { self.close_due(t.s); }
        let ck = key(&t.mint);
        if self.bad.contains(&ck) { self.n.bad_rows += 1; return; }
        if self.live_bad && !standard(t.vsol, t.vtok) { self.n.bad_rows += 1; self.bad.insert(ck); if let Some(c) = self.cix.get(&ck).copied() { let c = &mut self.coins[c as usize]; c.broken = true; c.chain = None; c.hold = FxHashMap::default(); if c.open == 0 { c.base = c.n; c.ring = VecDeque::new(); } } return; }
        let uk = key(&t.user);
        let r = Row { s: t.s, i: t.i.min(65535) as u16, j: t.j, buy: t.buy, u: uk, sg: if t.payer == t.user { uk } else { key(&t.payer) }, v: t.vsol as f64 / 1e9, t: t.tok as f64 / 1e6, sol: (t.sol as f64 / 1e9) as f32, fee: t.fee, tip: t.tip, fbp: t.fbp, nev: t.nev };
        let ci = match self.cix.get(&ck) { Some(c) => *c as usize, None => {
            let before = if r.buy { r.v - r.sol as f64 } else { r.v + r.sol as f64 };
            let o = match self.old.peek(ck) { Some(o) => *o, None => Old { s0: r.s, peak: 30.0, launcher: if (before - 30.0).abs() < 0.01 { uk } else { 0 }, last: 0 } };
            self.old.awake.remove(&ck);
            let known = o.last != 0 || o.s0 != r.s; self.coins.push(Coin { key: ck, pk: t.mint, s0: o.s0, launcher: o.launcher, peak: o.peak as f64, last_s: 0, broken: false, seq0: if known { 0 } else { self.seq + 1 }, n: 0, a: 0, first_s: r.s, ring: VecDeque::new(), base: 0, applied: 0, nbuyers: 0, hold: FxHashMap::default(), hseq: 0, nb: 0, lastb: 0, chain: None, open: 0, keep: u64::MAX });
            self.cix.insert(ck, self.coins.len() as u32 - 1); self.coins.len() - 1 } };
        { let c = &mut self.coins[ci];
          if c.n > c.a { let p = c.ring.back().unwrap(); let (a, b) = ((p.s, p.i, p.j), (r.s, r.i, r.j)); if b == a { self.n.dup += 1; return; } if b < a { self.n.late += 1; c.broken = true; return; } }
          if c.n == c.a { c.first_s = r.s; }
          c.ring.push_back(r); c.n += 1; c.last_s = r.s; }
        let abs = self.coins[ci].n - 1; let first = abs == self.coins[ci].a;
        let ext = { let c = &self.coins[ci]; c.chain.as_ref().is_some_and(|h| { let p = &c.ring[(h.y - c.base) as usize]; r.buy && r.s == h.s && r.i as i32 - p.i as i32 <= 3 && r.u != p.u }) };
        if ext { let c = &mut self.coins[ci]; let h = c.chain.as_mut().unwrap(); h.y = abs; if h.pks.len() < 16 { h.pks.push(t.user); } self.evaluate(ci, secs); }
        else {
            self.finalize(ci);
            let c = &mut self.coins[ci];
            if r.buy && r.s.wrapping_sub(c.s0) >= AGE0 && inwin { c.chain = Some(Chain { x: abs, y: abs, s: r.s, seqx: self.seq, pks: vec![t.user], eval: None }); self.open.push(ci as u32); } else { self.apply(ci, abs); }
        }
        if inwin { self.wallet(ci, &r, first); }
        self.seq += 1;
        self.trim(ci);
    }
    /// a later slot begins: the groups of the earlier one are whole
    fn slot_turn(&mut self, s: u32) {
        let o = std::mem::take(&mut self.open); for c in o { self.finalize(c as usize); }
        self.undo.clear(); self.cur = s;
        if s >= self.sweep_at { self.sweep_at = s + 256; for c in self.coins.iter_mut() { if c.open == 0 && c.chain.is_none() && c.ring.len() > 1 && c.last_s + 103 < s { let k = c.ring.len() - 1; c.base += k as u64; c.ring.drain(..k); c.ring.shrink_to_fit(); } } }
    }
    /// the caller's clock: nothing came for `slot`, yet it has begun
    pub fn tick(&mut self, slot: u32) { if slot > self.cur { self.slot_turn(slot); self.close_due(slot); } }
    fn trim(&mut self, ci: usize) {
        let c = &mut self.coins[ci]; let cur = c.last_s;
        while c.ring.len() > 2 { let nx = &c.ring[1]; let abs0 = c.base; if nx.s + 102 >= cur || abs0 + 1 >= c.keep || abs0 + 1 >= c.applied || c.chain.as_ref().is_some_and(|h| abs0 + 1 >= h.x) { break; } c.ring.pop_front(); c.base += 1; }
    }
    /// a row into the coin's tokens-held table and its peak (the builder's `apply`)
    fn apply(&mut self, ci: usize, abs: u64) {
        let (u, buy, t, v) = { let c = &self.coins[ci]; let r = &c.ring[(abs - c.base) as usize]; (r.u, r.buy, r.t, r.v) };
        let w = self.wal.id(u); let c = &mut self.coins[ci]; debug_assert!(abs == c.applied);
        let p = c.hold.entry(w).or_default(); if p.meta >> 8 == 0 { c.hseq += 1; p.meta |= c.hseq << 8; }
        if buy { if p.hold == 0.0 { c.nbuyers += 1; } p.hold += t; } else { p.hold = (p.hold - t).max(0.0); }
        if v > c.peak { c.peak = v; } c.applied = abs + 1;
    }
    /// the group is over (a row that does not belong to it, or the slot's end): the event, if it is one; its rows into the coin's tables
    fn finalize(&mut self, ci: usize) {
        let Some(h) = self.coins[ci].chain.take() else { return };
        if h.y > h.x { if let Some(mut e) = h.eval {
            // (a row of the coin that came out of order, or a hole, since the last buy was scored)
            { let c = &self.coins[ci]; e.whole = c.launcher != 0 && c.seq0 > self.hole_mark && !c.broken; }
            let c = &mut self.coins[ci]; c.nb += 1; c.lastb = h.s; c.open += 1; c.keep = c.keep.min(h.y);
            let ev = Ev { c: ci as u32, s: h.s, seqx: h.seqx, y: h.y, v1: e.v1, nw: e.nw, w: e.w, pk3: e.pk3 };
            let at = self.pq.iter().rposition(|x| x.seqx < ev.seqx).map_or(0, |i| i + 1); self.pq.insert(at, ev);
            self.n.events += 1; if e.ground { self.n.ground += 1; } self.out.push(Out::Final(e));
        } }
        for a in h.x..=h.y { self.apply(ci, a); }
    }
    /// the wallet's state as it was before the row numbered `seqx` (rows of this slot only)
    fn wal_at(&self, w: u32, seqx: u64) -> Wal { for u in &self.undo { if u.1 == w && u.0 >= seqx { return u.2; } } self.wal.w[w as usize] }
    /// the wallet's own books (the builder's time-ordered pass)
    fn wallet(&mut self, ci: usize, r: &Row, first: bool) {
        let w = self.wal.id(r.u); self.undo.push((self.seq, w, self.wal.w[w as usize]));
        let g = &mut self.wal.w[w as usize]; if g.first == 0 { g.first = r.s; }
        let c = &mut self.coins[ci]; let had = c.hold.get(&w).is_some_and(|p| p.meta & 1 != 0);
        if r.buy {
            let z = c.hold.entry(w).or_default();
            if !had { z.s0 = r.s; z.spent = r.sol * 1.0125; z.tok = r.t as f32; z.meta |= 1; g.nc += 1; } else { z.spent += r.sol * 1.0125; z.tok = (z.tok as f64 + r.t) as f32; }
            g.spent += r.sol * 1.0125;
            if first && c.launcher == r.u && !self.launch.has(r.u) { self.launch.entry(r.u); }
        } else if had {
            let z = c.hold.get_mut(&w).unwrap();
            if z.meta & 2 == 0 { z.meta |= 2; g.nclosed += 1; g.hold += r.s.wrapping_sub(z.s0) as f32; }
            let fr = if z.tok > 0.0 { (r.t / z.tok as f64).min(1.0) } else { 1.0 };
            let sp = z.spent as f64;
            g.pnl = (g.pnl as f64 + (-sp).mul_add(fr, (r.sol * 0.9875) as f64)) as f32;
            z.spent = (-sp).mul_add(fr, sp) as f32;
            z.tok = (z.tok as f64 - (z.tok as f64).min(r.t)) as f32;
        }
    }
    /// events more than 65 slots old: their results into the records, in the order of their first buys
    fn close_due(&mut self, s: u32) { while self.pq.front().is_some_and(|e| e.s + CLOSE < s) { let e = self.pq.pop_front().unwrap(); self.close(&e, true); } }
    fn close(&mut self, e: &Ev, with_launcher: bool) {
        let ci = e.c as usize;
        // where a 0.25 buy 105 places behind the last buy stands, and what it makes (sold 60 slots on; sold after 2 quiet slots)
        let (yr, rows): (Row, Vec<Row>) = { let c = &self.coins[ci]; let o = (e.y - c.base) as usize; (c.ring[o], c.ring.iter().skip(o).copied().collect()) };
        let mut j = 0; let mut crossed = false;
        while j + 1 < rows.len() { let d = self.dist(&yr, &rows[j + 1]); if d > PLS { break; } j += 1; }
        if rows[j].s > yr.s { crossed = true; }
        if crossed { self.n.cross += 1; }
        let ratio = (rows[j].v / e.v1) as f32;
        let q = |o: f32| -> f32 { ((o as f64 * 1e4).clamp(-32000.0, 32000.0) as i16) as f32 / 1e4 };
        let (o1, o2) = if rows[j].v >= 114.5 { (0.0, 0.0) } else { (walk60(&rows, j, e.s), walk_quiet(&rows, j, e.s)) };
        let pay = if ratio as f64 > 1.08 { f32::NAN } else { q(o1) }; let pay2 = q(o2);
        let (mut m, mut hs) = (e.v1, 61u32);
        for r in rows.iter().skip(1) { if r.s > e.s + 60 { break; } if r.v > m { m = r.v; } if hs == 61 && !r.buy && e.w[..e.nw as usize].contains(&r.u) { hs = r.s - e.s; } }
        let (run, hold) = ((m / e.v1 - 1.0) as f32, hs as f32);
        { let c = &mut self.coins[ci]; c.open -= 1; if c.open == 0 { c.keep = u64::MAX; } }
        // the builder's closeEv
        let lo = self.lo; let coin = self.coins[ci].key as u32;
        if pay.is_nan() { self.mk *= 0.99; self.mq *= 0.99; } else { self.mk = (pay as f64).mul_add(0.01, self.mk * 0.99); self.mq = self.mq * 0.99 + pay2 as f64 * 0.01; }
        let nw = e.nw as usize;
        for p in 0..nw {
            upd(self.wrec.entry(e.w[p]), e.s, coin, pay, run, hold, pay2, lo);
            let wi = self.wal.id(e.w[p]); self.wal.w[wi as usize].flags |= 1;
            for z in p + 1..nw {
                let k = (e.w[p].min(e.w[z]), e.w[p].max(e.w[z])); let g = self.pairs.entry(k).or_default(); upd(&mut g.rec, e.s, coin, pay, run, hold, pay2, lo);
                if !pay.is_nan() { let mut v: Vec<f32> = std::mem::take(&mut g.ring).into_vec(); if v.len() >= 30 { v.remove(0); } v.push(pay); g.ring = v.into_boxed_slice(); }
            }
        }
        for (q, k) in e.pk3.iter().enumerate() { upd(self.prints.entry(k.wrapping_add(q as u64)), e.s, coin, pay, run, hold, pay2, lo); }
        if with_launcher { let la = self.coins[ci].launcher; if la != 0 && self.launch.has(la) { upd(self.launch.entry(la), e.s, coin, pay, run, hold, pay2, lo); } }
        self.n.closed += 1;
    }

    /// the 117 numbers of the group as it stands (rows x..y of the coin), as of just before its first buy
    fn evaluate(&mut self, ci: usize, secs: f64) {
        let (x, y, seqx, hs) = { let h = self.coins[ci].chain.as_ref().unwrap(); (h.x, h.y, h.seqx, h.s) };
        let c = &self.coins[ci]; let at = |a: u64| -> &Row { &c.ring[(a - c.base) as usize] };
        let (rx, ry) = (*at(x), *at(y));
        // the group's wallets, in the order of their first buys (the first 16 rows count)
        let nm = ((y - x + 1) as usize).min(16); let mut w = [0u64; 12]; let mut nw = 0usize; let mut over = false;
        for k in 0..nm { let u = at(x + k as u64).u; if !w[..nw].contains(&u) { if nw == 12 { over = true; break; } w[nw] = u; nw += 1; } }
        let v0 = if x > c.a { at(x - 1).v } else { 30.0 }; let v1 = ry.v;
        if over || nw < 2 || v1 > 100.0 { self.coins[ci].chain.as_mut().unwrap().eval = None; return; }
        let mut f = Box::new([0f32; NF]); let mut n = 0usize;
        macro_rules! add { ($v:expr) => {{ f[n] = ($v) as f32; n += 1; }}; }
        let (s0, la) = (c.s0, c.launcher);
        add!(nw as f64); add!(nm as f64); add!(ry.i as i32 - rx.i as i32); add!(rx.i); add!(v0); add!(v1); add!(v1 / v0 - 1.0); add!(rx.s.wrapping_sub(s0)); add!((c.first_s == s0) as u8); add!(x - c.a); add!(c.nbuyers);
        let (mut nh, mut t5, mut lh) = (0u32, [0f64; 5], 0f64); let mut gm: Vec<(u32, f64)> = Vec::new();
        let wid: Vec<u32> = w[..nw].iter().map(|k| self.wal.ix.get(k).copied().unwrap_or(u32::MAX)).collect(); let laid = if la != 0 { self.wal.ix.get(&la).copied().unwrap_or(u32::MAX - 1) } else { u32::MAX - 1 };
        for (u, p) in c.hold.iter() { if p.meta >> 8 == 0 || p.hold <= 1e3 { continue; } nh += 1; if wid.contains(u) { gm.push((p.meta >> 8, p.hold)); continue; } if *u == laid { lh = p.hold; } let mut q = p.hold; for r in t5.iter_mut() { if q > *r { std::mem::swap(&mut q, r); } } }
        gm.sort_unstable_by_key(|g| g.0); let gh: f64 = gm.iter().fold(0.0, |a, g| a + g.1);
        add!(nh); add!(c.peak); add!(v0 / c.peak - 1.0); add!(if x > c.a { rx.s - at(x - 1).s } else { 9999 });
        let (mut b5, mut s5, mut n100, mut b100, mut b20) = (0u32, 0u32, 0u32, 0u32, 0u32); let (mut v20, mut v100, mut v5) = (v0, v0, v0);
        { let mut k = x; while k > c.a { k -= 1; let rk = at(k); let d = rx.s - rk.s; if d > 100 || x - k > 800 { break; } let pv = if k > c.a { at(k - 1).v } else { 30.0 }; n100 += 1; b100 += rk.buy as u32; if d <= 20 { b20 += rk.buy as u32; v20 = pv; } if d <= 5 { if rk.buy { b5 += 1; } else { s5 += 1; } v5 = pv; } v100 = pv; } }
        add!(b5); add!(s5); add!(b20); add!(n100); add!(if n100 != 0 { b100 as f64 / n100 as f64 } else { 0.5 }); add!(v0 / v5 - 1.0); add!(v0 / v20 - 1.0); add!(v0 / v100 - 1.0);
        add!(t5[0] / 1e9); add!((t5[0] + t5[1] + t5[2] + t5[3] + t5[4]) / 1e9); add!(lh / 1e9); add!((la != 0 && w[..nw].contains(&la)) as u8); add!((la != 0) as u8);
        let (mut tk, mut ss, mut s2, mut mx, mut mn, mut fe, mut fmx, mut fmn, mut ti, mut tm, mut fb) = (0f64, 0f64, 0f64, 0f64, 1e9f64, 0f64, 0f64, 1e9f64, 0f64, 0f64, 0f64); let (mut osg, mut nev) = (0u32, 0i32); let mut sgs: Vec<u64> = Vec::new();
        let (mut l, mut l2): (Vec<u64>, Vec<u64>) = (Vec::new(), Vec::new());
        for k in 0..nm { let r = at(x + k as u64); tk += r.t; let z = r.sol as f64; ss += z; s2 += z * z; mx = mx.max(z); mn = mn.min(z); let (lf, lt) = ((r.fee as f64 + 1.0).log10(), (r.tip as f64 + 1.0).log10()); fe += lf; fmx = fmx.max(lf); fmn = fmn.min(lf); ti += lt; tm = tm.max(lt); osg += (r.sg != r.u) as u32; if !sgs.contains(&r.sg) && sgs.len() < 13 { sgs.push(r.sg); } fb += r.fbp as f64; nev = nev.max(r.nev as i32);
            l.push(((r.fee as u64) << 32) | r.tip as u64); l2.push((r.sol as f64 * (1.0 + FEE) * 100.0).round() as i64 as u64); }
        let rows = nm as f64; let m = ss / rows;
        add!(tk / 1e9); add!(gh / 1e9); add!(ss); add!(mx); add!(mn); add!((-m).mul_add(m, s2 / rows).max(0.0).sqrt() / m); add!(ry.sol); add!(fe / rows); add!(fmx); add!(fmx - fmn); add!(ti / rows); add!(tm); add!(osg as f64 / rows); add!(sgs.len()); add!(nev); add!(fb / rows);
        add!(c.nb); add!(if c.lastb != 0 { rx.s - c.lastb } else { 99999 }); add!(((secs + 5.0 * 3600.0) / 3600.0) % 24.0);
        // the fee prints: the last wallet's (fee, tip); all (fee, tip) in order; all sizes in order
        l.sort_unstable(); l2.sort_unstable(); let (mut h1, mut h2) = (7u64, 11u64); for z in &l { h1 = fm(h1 ^ z).wrapping_add(1); } for z in &l2 { h2 = fm(h2 ^ z).wrapping_add(1); }
        let pk3 = [fm(((ry.fee as u64) << 32) | ry.tip as u64) | 1, h1 | 1, h2 | 1];
        let (mint, ckey, broken) = (c.pk, c.key, c.broken); let whole = la != 0 && c.seq0 > self.hole_mark && !broken;
        let wpk: Vec<Pk> = { let h = c.chain.as_ref().unwrap(); let mut v: Vec<Pk> = Vec::new(); let mut seen: Vec<u64> = Vec::new(); for p in &h.pks { let k = key(p); if !seen.contains(&k) { seen.push(k); v.push(*p); } } v.truncate(12); v };
        // ---- the records, as of just before the group's first buy
        let ws = rx.s;
        let wl: Vec<Wal> = w[..nw].iter().map(|k| { let i = self.wal.id(*k); self.wal_at(i, seqx) }).collect();
        let (mut bn, mut n3, mut n1, mut np) = (-1i64, 0u32, 0u32, 0u32); let (mut mxew, mut mxsh, mut tiedmax) = (-99f32, -99f32, 0f32); let mut sn = 0f64; let mut br: Option<(Rec, usize, usize, bool)> = None; let (mut a1, mut a2) = (-99f32, -99f32);
        for p in 0..nw { for z in p + 1..nw {
            np += 1; let k = (w[p].min(w[z]), w[p].max(w[z])); let Some(g) = self.pairs.get(&k) else { continue }; let r = &g.rec;
            n1 += 1; n3 += (r.n >= 3) as u32; sn += r.n as f64;
            if r.np != 0 { mxew = mxew.max(r.ew * 1e3); mxsh = mxsh.max(r.sum / (r.np as f32 + 3.0) * 1e3); a1 = a1.max(r.sum2 / (r.np as f32 + 3.0) * 1e3); a2 = a2.max(r.ew2 * 1e3); }
            let ti = r.n as f32 / wl[p].nc.max(wl[z].nc).max(1) as f32; if r.n >= 2 { tiedmax = tiedmax.max(ti.min(1.0)); }
            if r.n as i64 > bn { bn = r.n as i64; br = Some((*r, p, z, !g.ring.is_empty())); }
        } }
        let (mut tied, mut p30) = (0f64, 0f64);
        if let Some((r, p, z, _)) = &br { tied = (r.n as f64 / wl[*p].nc.max(wl[*z].nc).max(1) as f64).min(1.0); let g = &self.pairs[&(w[*p].min(w[*z]), w[*p].max(w[*z]))].ring; if g.is_empty() { p30 = -99.0; } else { for q in g.iter() { p30 += *q as f64; } p30 = p30 / g.len() as f64 * 1e3; } }
        let b = br.map(|x| x.0);
        add!(bn.max(0)); add!(tied); add!(if b.is_some() { p30 } else { -99.0 }); add!(b.map_or(0.0, |r| (r.sum / (r.np as f32 + 3.0)) as f64 * 1e3)); add!(b.filter(|r| r.np != 0).map_or(0.0, |r| r.ew as f64 * 1e3)); add!(b.map_or(0.33, |r| ((r.win as f32 + 1.0) / (r.np as f32 + 3.0)) as f64));
        add!(b.map_or(0.0, |r| (1.0 + ws as f64 - r.first as f64).log10())); add!(b.map_or(8.0, |r| (1.0 + ws as f64 - r.last as f64).log10())); add!(b.filter(|r| r.n != 0).map_or(-1.0, |r| r.hold / r.n as f32)); add!(b.filter(|r| r.n != 0).map_or(-1.0, |r| r.run / r.n as f32)); add!(b.map_or(0, |r| r.np));
        add!(n3); add!(n1 as f64 / np as f64); add!(n3 as f64 / np as f64); add!(sn / np as f64); add!(mxew); add!(mxsh); add!(tiedmax);
        let (mut mnc, mut mxc, mut sc, mut mna, mut mxa, mut ssh, mut mxs, mut mns, mut sh, mut shn, mut roi, mut mnroi, mut mxroi, mut pl, mut wb) = (1e9f64, 0f64, 0f64, 1e18f64, 0f64, 0f64, -1e9f64, 1e9f64, 0f64, 0f64, 0f64, 1e9f64, -1e9f64, 0f64, 0f64); let mut fresh = 0u32;
        let (mut w2s, mut w2x, mut w2n) = (0f64, -99f64, 99f64);
        for p in 0..nw {
            let g = &wl[p]; let q = if g.flags & 1 != 0 { self.wrec.peek(w[p]).copied().unwrap_or_default() } else { Rec::default() };
            let nc = g.nc as f64; let ag = if g.first != 0 { ws.wrapping_sub(g.first) as f64 } else { 0.0 }; mnc = mnc.min(nc); mxc = mxc.max(nc); sc += nc.ln_1p(); mna = mna.min(ag); mxa = mxa.max(ag); fresh += (ag < 200000.0) as u32;
            let z = q.sum as f64 / (q.np as f64 + 3.0) * 1e3; ssh += z; mxs = mxs.max(z); mns = mns.min(z);
            if g.nclosed != 0 { sh += (g.hold / g.nclosed as f32).ln_1p() as f64; shn += 1.0; }
            let ro = g.pnl as f64 / (g.spent as f64 + 1.0); roi += ro; mnroi = mnroi.min(ro); mxroi = mxroi.max(ro); pl += g.pnl as f64; wb += q.n as f64;
            let z2 = q.sum2 as f64 / (q.np as f64 + 3.0) * 1e3; w2s += z2; w2x = w2x.max(z2); w2n = w2n.min(z2);
        }
        let nwf = nw as f64;
        add!(mnc.ln_1p()); add!(mxc.ln_1p()); add!(sc / nwf); add!((1.0 + mna).log10()); add!((1.0 + mxa).log10()); add!(fresh as f64 / nwf); add!(ssh / nwf); add!(mxs); add!(mns); add!(if shn != 0.0 { sh / shn } else { -1.0 }); add!(roi / nwf); add!(mnroi); add!(mxroi); add!(pl); add!(wb.ln_1p());
        let mut qr: [Option<Rec>; 3] = [None; 3];
        for q in 0..3 { qr[q] = self.prints.peek(pk3[q].wrapping_add(q as u64)).copied(); let (o, last) = match &qr[q] { Some(r) => (stat(r), (1.0 + ws as f64 - r.last as f64).log10()), None => ([0.0, 0.0, 0.0, 0.35], 8.0) }; for v in o { add!(v); } add!(last); }
        let lr = if la != 0 { self.launch.peek(la).copied() } else { None }; let o = lr.as_ref().map_or([0.0, 0.0, 0.0, 0.35], stat);
        let lw = if la != 0 { let i = self.wal.id(la); Some(self.wal_at(i, seqx)) } else { None };
        add!(o[0]); add!(o[1]); add!(o[2]); add!((lw.map_or(0, |g| g.nc) as f64).ln_1p()); add!(lw.map_or(0.0, |g| g.pnl / (g.spent + 1.0))); add!(lw.filter(|g| g.first != 0).map_or(0.0, |g| (1.0 + ws as f64 - g.first as f64).log10()));
        add!(self.mk * 1e3); add!(self.mq * 1e3);
        add!(b.map_or(0.0, |r| (r.sum2 / (r.np as f32 + 3.0)) as f64 * 1e3)); add!(b.filter(|r| r.np != 0).map_or(0.0, |r| r.ew2 as f64 * 1e3)); add!(a1); add!(a2); add!(w2s / nwf); add!(w2x); add!(w2n);
        for r in &qr { add!(r.map_or(0.0, |r| (r.sum2 / (r.np as f32 + 3.0)) as f64 * 1e3)); add!(r.map_or(0.0, |r| r.ew2 as f64 * 1e3)); }
        add!(lr.map_or(0.0, |r| (r.sum2 / (r.np as f32 + 3.0)) as f64 * 1e3));
        debug_assert!(n == NF);
        let g = ground(&f); let (mut h, mut e, mut score) = (f64::NAN, f64::NAN, f32::NAN);
        if g { if let Some(m) = &self.model { let s = m.score(&f); h = s.0; e = s.1; score = s.2; } }
        let ev = Box::new(Eval { mint, coin: ckey, slot: hs, x_i: rx.i, y_i: ry.i, y_j: ry.j, rows: (y - x + 1) as u32, nw: nw as u8, w, wpk, v1, feat: f, ground: g, h, e, score, whole, seqx, pk3 });
        if self.steps && g { self.n.steps += 1; self.out.push(Out::Step(ev.clone())); }
        self.coins[ci].chain.as_mut().unwrap().eval = Some(ev);
    }

    // ---- a tape's borders (the daily tool) and the day's turn (a run)
    /// the tape's window begins behind slot `lo`: the tables the builder starts anew with each tape
    pub fn tape_start(&mut self, lo: u32) {
        self.lo = lo; self.cur = 0; self.sweep_at = 0;
        for c in self.coins.iter_mut() { debug_assert!(c.chain.is_none()); c.a = c.n; c.applied = c.n; c.hold = FxHashMap::default(); c.nbuyers = 0; c.hseq = 0; c.nb = 0; c.lastb = 0; c.peak = c.peak as f32 as f64; if c.open == 0 { c.base = c.n; c.ring = VecDeque::new(); } }
    }
    /// the tape is over (its last slot `smax`): every open event is closed as the builder does it, pairs met once and not for 1.6 M slots are dropped
    pub fn tape_end(&mut self, smax: u32) {
        let o = std::mem::take(&mut self.open); for c in o { self.finalize(c as usize); } self.undo.clear();
        while let Some(e) = self.pq.pop_front() { self.close(&e, false); }
        let lim = smax.wrapping_sub(1_600_000); self.pairs.retain(|_, g| !(g.rec.n <= 1 && g.rec.last < lim));
    }
    /// the day's turn in a run: as a tape's border, but the open events live on
    pub fn turn(&mut self, slot: u32) {
        let o = std::mem::take(&mut self.open); for c in o { self.finalize(c as usize); } self.undo.clear();
        let lim = slot.wrapping_sub(1_600_000); self.pairs.retain(|_, g| !(g.rec.n <= 1 && g.rec.last < lim));
        self.bad.clear(); let cur = self.cur; self.tape_start(slot); self.cur = cur;
        // coins nobody traded for a day go back to the idle ones (the events still open name their coin by its place in the table)
        if self.coins.iter().any(|c| c.open == 0 && c.last_s + RETIRE < slot) {
            let old = std::mem::take(&mut self.coins); let mut at = vec![u32::MAX; old.len()]; self.cix.clear();
            for (i, c) in old.into_iter().enumerate() { if c.open == 0 && c.last_s + RETIRE < slot { self.old.awake.insert(c.key, Old { s0: c.s0, peak: c.peak as f32, launcher: c.launcher, last: c.last_s }); } else { at[i] = self.coins.len() as u32; self.cix.insert(c.key, at[i]); self.coins.push(c); } }
            for e in self.pq.iter_mut() { e.c = at[e.c as usize]; } self.cix.shrink_to_fit();
        }
    }
    /// forget what the day has shown of coins (after a hole): they are not whole any more
    pub fn hole_at(&mut self, slot: u32) { self.hole = self.hole.max(slot); self.hole_mark = self.seq; }
    pub fn mint_of(&self, coin: u64) -> Option<Pk> { self.cix.get(&coin).map(|c| self.coins[*c as usize].pk) }
    pub fn has_coin(&self, coin: u64) -> bool { self.cix.contains_key(&coin) }
    pub fn bytes(&self) -> usize {
        let mut b = self.wal.bytes() + self.wrec.bytes() + self.prints.bytes() + self.launch.bytes() + self.old.bytes() + self.pairs.capacity() * 89 + self.cix.capacity() * 13 + self.coins.capacity() * std::mem::size_of::<Coin>() + self.bad.capacity() * 9 + NS * 12;
        for g in self.pairs.values() { b += g.ring.len() * 4 + 16; }
        for c in &self.coins { b += c.ring.capacity() * std::mem::size_of::<Row>() + c.hold.capacity() * (std::mem::size_of::<Pos>() + 5); }
        b + self.model.as_ref().map_or(0, |m| m.bytes())
    }
}
/// the builder's `walk`, the one result the records use: sold when a row more than 60 slots after the group is seen (0.25 SOL, plain)
fn walk60(r: &[Row], j: usize, s0: u32) -> f32 { walk(r, j, s0, false) }
/// the builder's `walk2`, the one result the records use: sold after 2 whole slots without a buy (lands at place 105 of the next), 60 slots at most
fn walk_quiet(r: &[Row], j: usize, s0: u32) -> f32 { walk(r, j, s0, true) }
fn walk(r: &[Row], j: usize, s0: u32, quiet: bool) -> f32 {
    const Q: f64 = 0.25; let x = Q / (1.0 + FEE); let mut cv = r[j].v; let mut ct = K / cv; let tm = ct - K / (cv + x); cv += x; ct = K / cv;
    let mut val = (cv - K / (ct + tm)) * (1.0 - FEE); let (mut lb, mut cm) = (r[j].s, 0u32); let mut k = j + 1;
    loop {
        let endc = k >= r.len(); let (sk, ik) = if endc { (u32::MAX, 0) } else { (r[k].s, r[k].i as i64) }; let d: i64 = if endc { 1_000_000 } else { sk as i64 - s0 as i64 };
        if quiet { if cm == 0 && sk >= lb + 3 { cm = lb + 3; } if (cm != 0 && (sk > cm || (sk == cm && ik > PLS))) || d > 60 { break; } } else if d > 60 { break; }
        if endc { break; }
        let pv = r[k - 1].v; if r[k].v > pv { cv += r[k].v - pv; ct = K / cv; } else { ct += K / r[k].v - K / pv; cv = K / ct; }
        if cv > 115.0 { cv = 115.0; ct = K / cv; } val = (cv - K / (ct + tm)) * (1.0 - FEE);
        if r[k].buy { lb = r[k].s; } k += 1;
    }
    (val - Q - TRIP) as f32
}
/// the frozen ground (crew/src/pack2.py): a paid record of the pair, the fee print or a wallet
pub fn ground(f: &[f32; NF]) -> bool {
    use std::sync::OnceLock; static C: OnceLock<[usize; 7]> = OnceLock::new();
    let c = C.get_or_init(|| ["pn", "mxsh2", "mxsh", "q1n", "q1sh2", "wp2max", "jump"].map(col));
    (f[c[0]] >= 2.0 && (f[c[1]] > -2.0 || f[c[2]] > 1.0)) || (f[c[3]] > 1.0 && f[c[4]] > -1.0) || (f[c[5]] > 0.0 && f[c[6]] > 0.02)
}

// ---------------------------------------------------------------------------------------------------------------------
// the two tree models (a flat file of our own: 16 bytes a node, the left child is the next node)
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy)]
struct Node { v: f64, r: u32, f: u16, g: u16 }
pub struct Forest { first: Vec<u32>, nd: Vec<Node>, base: f64, div: u32 }
impl Forest {
    /// header (trees, nodes, inputs, divisor: u32 each; base: f64), the trees' first nodes, the nodes
    fn read(b: &[u8], nin: usize) -> Result<(Forest, usize), String> {
        if b.len() < 24 { return Err("a forest cut short".into()); }
        let (nt, nn, ni, div) = (u4(b, 0) as usize, u4(b, 1) as usize, u4(b, 2) as usize, u4(b, 3)); let base = f64::from_le_bytes(b[16..24].try_into().unwrap());
        if nt == 0 || nt > 100_000 || nn > 50_000_000 || ni != nin || div == 0 || !base.is_finite() { return Err(format!("a forest of {nt} trees, {nn} nodes, {ni} inputs")); }
        let end = 24 + 4 * nt + 16 * nn; if b.len() < end { return Err("a forest cut short".into()); }
        let first: Vec<u32> = (0..nt).map(|i| u4(&b[24..], i)).collect(); let o = 24 + 4 * nt;
        let nd: Vec<Node> = (0..nn).map(|i| { let p = &b[o + 16 * i..o + 16 * i + 16]; Node { v: f64::from_le_bytes(p[0..8].try_into().unwrap()), r: u32::from_le_bytes(p[8..12].try_into().unwrap()), f: u16::from_le_bytes([p[12], p[13]]), g: u16::from_le_bytes([p[14], p[15]]) } }).collect();
        for t in 0..nt { let (a, z) = (first[t] as usize, if t + 1 < nt { first[t + 1] as usize } else { nn }); if a >= z || z > nn { return Err(format!("tree {t}: its place")); }
            for i in a..z { let n = &nd[i]; if n.v.is_nan() { return Err(format!("tree {t}: no number")); } if n.f == 65535 { continue; } if n.f as usize >= nin || i + 1 >= z || (n.r as usize) <= i - a + 1 || a + n.r as usize >= z { return Err(format!("tree {t} node {}: a bad split", i - a)); } } }
        Ok((Forest { first, nd, base, div }, end))
    }
    /// sklearn's walk: an input (as f64) at or under the cut goes left; the leaves are added in tree order
    pub fn eval(&self, x: &[f32]) -> f64 {
        let mut s = self.base;
        for a in &self.first { let a = *a as usize; let mut i = a; loop { let n = &self.nd[i]; if n.f == 65535 { s += n.v; break; } let v = x[n.f as usize] as f64; i = if if v.is_nan() { n.g & 1 != 0 } else { v <= n.v } { i + 1 } else { a + n.r as usize }; } }
        if self.div > 1 { s / self.div as f64 } else { s }
    }
    pub fn trees(&self) -> usize { self.first.len() }
    pub fn nodes(&self) -> usize { self.nd.len() }
}
pub const MODEL_MAGIC: &[u8; 8] = b"CRWM\x01\0\0\0";
pub struct Model { pub boost: Forest, pub rand: Forest, ix: [usize; 60], pub head: serde_json::Value, pub slot: u32, pub tested: usize }
impl Model {
    /// the file: magic, u32 head length, JSON head, the boosted forest, the random forest, test rows (60 inputs as f32, both scores as f64)
    pub fn read(b: &[u8]) -> Result<Model, String> {
        if b.len() < 12 || &b[..8] != MODEL_MAGIC { return Err("not a CREW model file".into()); }
        let hl = u4(&b[8..], 0) as usize; if b.len() < 12 + hl { return Err("its head is cut".into()); }
        let head: serde_json::Value = serde_json::from_slice(&b[12..12 + hl]).map_err(|e| format!("its head: {e}"))?;
        let names: Vec<&str> = head["inputs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
        if names != INPUTS { return Err("its inputs are not the frozen 60".into()); }
        let slot = head["slot"].as_u64().ok_or("no \"slot\"")? as u32; let nt = head["test_rows"].as_u64().unwrap_or(0) as usize;
        let mut o = 12 + hl; let (boost, n) = Forest::read(&b[o..], 60)?; o += n; let (rand, n) = Forest::read(&b[o..], 60)?; o += n;
        if b.len() != o + nt * (240 + 16) { return Err("its length".into()); }
        let m = Model { boost, rand, ix: INPUTS.map(col), head, slot, tested: nt };
        for t in 0..nt { let p = &b[o + t * 256..o + t * 256 + 256]; let x: Vec<f32> = (0..60).map(|i| f4(p, i)).collect(); let (h, e) = (f64::from_le_bytes(p[240..248].try_into().unwrap()), f64::from_le_bytes(p[248..256].try_into().unwrap()));
            if m.boost.eval(&x).to_bits() != h.to_bits() || m.rand.eval(&x).to_bits() != e.to_bits() { return Err(format!("its own test row {t} gives another score")); } }
        if nt < 100 { return Err("fewer than 100 test rows".into()); }
        Ok(m)
    }
    pub fn inputs(&self, f: &[f32; NF]) -> [f32; 60] { self.ix.map(|i| f[i]) }
    /// (boosted, random trees, their mean as the study takes it: of the two as f32)
    pub fn score(&self, f: &[f32; NF]) -> (f64, f64, f32) { let x = self.inputs(f); let (h, e) = (self.boost.eval(&x), self.rand.eval(&x)); (h, e, (h as f32 + e as f32) / 2.0) }
    pub fn bytes(&self) -> usize { (self.boost.nd.capacity() + self.rand.nd.capacity()) * 16 + (self.boost.first.capacity() + self.rand.first.capacity()) * 4 }
}

// ---------------------------------------------------------------------------------------------------------------------
// the frozen form's block table (sniper-crewopt-1231/src/form.py, lab.py lock)
// ---------------------------------------------------------------------------------------------------------------------
pub const BAR_BLOCK: f32 = 0.002;
pub const BAR_BUY: f32 = 0.003;
pub const GAP: u32 = 200;
pub const LIMIT: f64 = 1.02;
pub const SIZE: f64 = 0.49;
#[derive(Default)]
pub struct Blocks { last: FxHashMap<u64, u32> }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict { pub blocked: bool, pub starts: bool, pub would_buy: bool }
impl Blocks {
    /// a signal (score over .002, its coin's launch not refused), in chain order: is the coin blocked, does it start a block, would we buy
    pub fn signal(&mut self, coin: u64, slot: u32, score: f32) -> Verdict {
        if !(score > BAR_BLOCK) { return Verdict { blocked: false, starts: false, would_buy: false }; }
        if let Some(l) = self.last.get(&coin) { if slot.wrapping_sub(*l) < GAP { return Verdict { blocked: true, starts: false, would_buy: false }; } }
        self.last.insert(coin, slot); Verdict { blocked: false, starts: true, would_buy: score > BAR_BUY }
    }
    pub fn forget(&mut self, before: u32) { self.last.retain(|_, s| *s >= before); }
    pub fn len(&self) -> usize { self.last.len() }
    pub fn is_empty(&self) -> bool { self.last.is_empty() }
}

// ---------------------------------------------------------------------------------------------------------------------
// the notes' paper: the ruler of sniper-crewopt-1231 (src/eng.py `one` = sniper-reactbase-1231/src/price_lim.py), on the coin's rows in chain order
// ---------------------------------------------------------------------------------------------------------------------
pub const TRIP_COST: f64 = 0.0035;
pub const REFUSED_COST: f64 = 0.0006;
pub const HOLD_MAX: u32 = 200;
pub const QUIET: u32 = 2;
/// a row of the coin: slot, place, the event's turn in its transaction, a buy?, the reserve behind it (SOL)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PRow { pub s: u32, pub i: u32, pub j: u8, pub buy: bool, pub v: f64 }
/// the last row at or before the place (slot, place) where our transaction stands. rows[0] is the group's last buy and always in front of us
pub fn land_row(rows: &[PRow], at: (u32, u32)) -> usize { let mut j = 0; while j + 1 < rows.len() && (rows[j + 1].s, rows[j + 1].i) <= at { j += 1; } j }
/// the slot in which the sale is decided, as far as the rows say: 2 whole slots without a buy by anybody, counted from our landing slot; 200 slots at most
pub fn sale_slot(rows: &[PRow], j: usize, s_land: u32) -> u32 { let mut last = s_land; let mut k = j + 1; loop { let qd = (last + QUIET + 1).min(s_land + HOLD_MAX); if k >= rows.len() || rows[k].s >= qd { return qd; } if rows[k].buy { last = rows[k].s; } k += 1; } }
/// what `size` SOL bought behind row j and sold behind row y make, before the trip's cost: (normal: the later trades move the price on top of ours; cautious: sold at the recorded reserve)
pub fn money(rows: &[PRow], j: usize, y: usize, size: f64) -> (f64, f64) {
    let q = size / 1.0125; let tok = K / rows[j].v - K / (rows[j].v + q); let mut w = rows[j].v + q;
    for t in j + 1..=y { if rows[t].v > rows[t - 1].v { w += rows[t].v - rows[t - 1].v; } else { w = K / (K / w + (K / rows[t].v - K / rows[t - 1].v)); } }
    let ca = if y > j { rows[y].v.max(30.0 + q) } else { rows[y].v + q };
    ((w - K / (K / w + tok)) * 0.9875 - size, (ca - K / (K / ca + tok)) * 0.9875 - size)
}

// ---------------------------------------------------------------------------------------------------------------------
// the start file (.crws): the records at the end of a tape (the daily tool) or of a run's hour (the own save)
// ---------------------------------------------------------------------------------------------------------------------
pub const STATE_MAGIC: &[u8; 8] = b"CRWS\x01\0\0\0";
fn io<T>(r: std::io::Result<T>) -> Result<T, String> { r.map_err(|e| e.to_string()) }
/// one table into the file: its keys in rising order, then its records. Sleeping records are read in pieces, never all at once
fn put_tab<T: Bytes<N>, const N: usize>(o: &mut BufWriter<File>, awake: &mut dyn Iterator<Item = (u64, T)>, asleep: Option<&Sleep<N>>) -> Result<u64, String> {
    let mut a: Vec<(u64, T)> = awake.collect(); a.sort_unstable_by_key(|x| x.0);
    let ns = asleep.map_or(0, |s| s.len()); const P: usize = 8192;
    // which sleeping rows are replaced by a woken one
    let mut n = ns as u64; { let mut i = 0; let mut from = 0; let mut fresh = 0u64;
        while from < ns { let (k, _) = io(asleep.unwrap().rows(from, P))?; for x in &k { while i < a.len() && a[i].0 < *x { fresh += 1; i += 1; } if i < a.len() && a[i].0 == *x { i += 1; } } from += k.len(); } fresh += (a.len() - i) as u64; n += fresh; }
    io(o.write_all(&n.to_le_bytes()))?;
    for pass in 0..2 {
        let mut i = 0; let mut from = 0; let mut buf: Vec<u8> = Vec::new(); let mut wrote = 0u64;
        let one = |k: u64, rec: Option<&T>, raw: &[u8], buf: &mut Vec<u8>| { if pass == 0 { buf.extend_from_slice(&k.to_le_bytes()); } else if let Some(r) = rec { r.put(buf); } else { buf.extend_from_slice(raw); } };
        while from < ns { let (k, b) = io(asleep.unwrap().rows(from, P))?;
            for (q, x) in k.iter().enumerate() { while i < a.len() && a[i].0 < *x { one(a[i].0, Some(&a[i].1), &[], &mut buf); wrote += 1; i += 1; } if i < a.len() && a[i].0 == *x { one(*x, Some(&a[i].1), &[], &mut buf); i += 1; } else { one(*x, None, &b[q * N..q * N + N], &mut buf); } wrote += 1; }
            from += k.len(); io(o.write_all(&buf))?; buf.clear(); }
        while i < a.len() { one(a[i].0, Some(&a[i].1), &[], &mut buf); wrote += 1; i += 1; if buf.len() > 1 << 20 { io(o.write_all(&buf))?; buf.clear(); } }
        io(o.write_all(&buf))?; if wrote != n { return Err(format!("a table of {n} records wrote {wrote}")); }
    }
    Ok(n)
}
/// one table out of the file at `at`: its records go to sleep in a nameless file of `dir`. -> the next table's place
fn get_tab<const N: usize>(f: &File, at: u64, len: u64, dir: &std::path::Path) -> Result<(Option<Sleep<N>>, u64), String> {
    let mut b = [0u8; 8]; io(f.read_exact_at(&mut b, at))?; let n = u64::from_le_bytes(b) as usize; let end = at + 8 + (n * (8 + N)) as u64; if end > len || n > 1 << 30 { return Err("a table reaches over the file's end".into()); }
    if n == 0 { return Ok((None, end)); }
    let mut kb = vec![0u8; 8 * n]; io(f.read_exact_at(&mut kb, at + 8))?; let k: Vec<u64> = kb.chunks_exact(8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).collect(); drop(kb);
    if k.windows(2).any(|w| w[0] >= w[1]) { return Err("a table's keys are not in order".into()); }
    let s = io(Sleep::<N>::make(dir, &k, f, at + 8 + 8 * n as u64, &mut |_| true))?; Ok((Some(s), end))
}
impl Core {
    /// write the records to `path` (through a .tmp beside it). `slot`: the last slot they know; `extra`: more words for the head
    pub fn save(&mut self, path: &str, slot: u32, extra: serde_json::Value) -> Result<serde_json::Value, String> {
        let tmp = format!("{path}.tmp"); let f = io(File::create(&tmp))?; let mut o = BufWriter::with_capacity(1 << 20, f);
        let mut head = serde_json::json!({"crew_state": 1, "slot": slot, "lo": self.lo, "mk_bits": self.mk.to_bits(), "mk2_bits": self.mq.to_bits(), "mk": self.mk, "mk2": self.mq, "pairs": self.pairs.len(), "open_events_dropped": self.pq.len()});
        if let (Some(h), Some(e)) = (head.as_object_mut(), extra.as_object()) { for (k, v) in e { h.insert(k.clone(), v.clone()); } }
        // (the head's place is kept; the tables' sizes are written into it at the end)
        let hl = 1024usize; io(o.write_all(STATE_MAGIC))?; io(o.write_all(&(hl as u32).to_le_bytes()))?; io(o.write_all(&vec![b' '; hl]))?;
        let nw = { let (k, w) = (&self.wal.key, &self.wal.w); put_tab::<Wal, 28>(&mut o, &mut k.iter().copied().zip(w.iter().copied()), self.wal.asleep.as_ref())? };
        let nr = put_tab::<Rec, 48>(&mut o, &mut self.wrec.awake.iter().map(|(k, v)| (*k, *v)), self.wrec.asleep.as_ref())?;
        let nq = put_tab::<Rec, 48>(&mut o, &mut self.prints.awake.iter().map(|(k, v)| (*k, *v)), self.prints.asleep.as_ref())?;
        let nl = put_tab::<Rec, 48>(&mut o, &mut self.launch.awake.iter().map(|(k, v)| (*k, *v)), self.launch.asleep.as_ref())?;
        let nc = put_tab::<Old, 20>(&mut o, &mut self.coins.iter().map(|c| (c.key, Old { s0: c.s0, peak: c.peak as f32, launcher: c.launcher, last: c.last_s })).chain(self.old.awake.iter().map(|(k, v)| (*k, *v))), self.old.asleep.as_ref())?;
        let mut pk: Vec<&(u64, u64)> = self.pairs.keys().collect(); pk.sort_unstable(); let mut rings = 0u64; let mut buf = Vec::new();
        io(o.write_all(&(pk.len() as u64).to_le_bytes()))?;
        for k in pk { let g = &self.pairs[k]; buf.clear(); buf.extend_from_slice(&k.0.to_le_bytes()); buf.extend_from_slice(&k.1.to_le_bytes()); g.rec.put(&mut buf); buf.extend_from_slice(&(g.ring.len() as u32).to_le_bytes()); for x in g.ring.iter() { buf.extend_from_slice(&x.to_le_bytes()); } rings += g.ring.len() as u64; io(o.write_all(&buf))?; }
        let h = head.as_object_mut().unwrap(); for (k, v) in [("wallets", nw), ("wallet_records", nr), ("prints", nq), ("launchers", nl), ("coins", nc), ("ring_floats", rings)] { h.insert(k.into(), v.into()); }
        let hs = serde_json::to_vec(&head).map_err(|e| e.to_string())?; if hs.len() > hl { return Err("the head is too long".into()); }
        let mut f = io(o.into_inner().map_err(|e| e.into_error()))?; io(f.seek(SeekFrom::Start(12)))?; io(f.write_all(&hs))?; io(f.sync_all())?; drop(f); io(std::fs::rename(&tmp, path))?;
        Ok(head)
    }
    /// right behind the day's turn and a save to `path`: every wallet, fee print, launcher and idle coin back to sleep in that file's records (the coins of the day, the pairs and the open events stay)
    pub fn resleep(&mut self, path: &str, dir: &std::path::Path) -> Result<(), String> {
        if !self.undo.is_empty() || self.coins.iter().any(|c| c.chain.is_some() || !c.hold.is_empty()) { return Err("not at a day's turn".into()); }
        let mut f = io(File::open(path))?; let len = io(f.metadata())?.len(); let mut b = [0u8; 12]; io(f.read_exact(&mut b))?; if &b[..8] != STATE_MAGIC { return Err("not a CREW start file".into()); }
        let mut at = 12 + u4(&b[8..], 0) as u64;
        let (s1, n) = get_tab::<28>(&f, at, len, dir)?; at = n; let (s2, n) = get_tab::<48>(&f, at, len, dir)?; at = n; let (s3, n) = get_tab::<48>(&f, at, len, dir)?; at = n; let (s4, n) = get_tab::<48>(&f, at, len, dir)?; at = n; let (s5, _) = get_tab::<20>(&f, at, len, dir)?;
        self.wal = Wallets { asleep: s1, ..Default::default() }; self.wrec = Tab { asleep: s2, ..Default::default() }; self.prints = Tab { asleep: s3, ..Default::default() }; self.launch = Tab { asleep: s4, ..Default::default() }; self.old = Tab { asleep: s5, ..Default::default() };
        Ok(())
    }
    /// a core that starts from the file: wallets, fee prints, launchers and idle coins asleep in nameless files of `dir`, the pairs in memory
    pub fn load(path: &str, dir: &std::path::Path) -> Result<(Core, serde_json::Value), String> {
        let mut f = io(File::open(path))?; let len = io(f.metadata())?.len(); let mut b = [0u8; 12]; io(f.read_exact(&mut b))?;
        if &b[..8] != STATE_MAGIC { return Err("not a CREW start file".into()); } let hl = u4(&b[8..], 0) as usize; if hl > 1 << 20 || 12 + hl as u64 > len { return Err("its head is cut".into()); }
        let mut hb = vec![0u8; hl]; io(f.read_exact(&mut hb))?; let head: serde_json::Value = serde_json::from_slice(&hb).map_err(|e| format!("its head: {e}"))?;
        let mut c = Core::new(); let mut at = 12 + hl as u64;
        let (s, n) = get_tab::<28>(&f, at, len, dir)?; c.wal.asleep = s; at = n;
        let (s, n) = get_tab::<48>(&f, at, len, dir)?; c.wrec.asleep = s; at = n;
        let (s, n) = get_tab::<48>(&f, at, len, dir)?; c.prints.asleep = s; at = n;
        let (s, n) = get_tab::<48>(&f, at, len, dir)?; c.launch.asleep = s; at = n;
        let (s, n) = get_tab::<20>(&f, at, len, dir)?; c.old.asleep = s; at = n;
        let mut r = std::io::BufReader::with_capacity(1 << 20, f); io(r.seek(SeekFrom::Start(at)))?; let mut b8 = [0u8; 8]; io(r.read_exact(&mut b8))?; let np = u64::from_le_bytes(b8) as usize; if np > 1 << 28 { return Err("its pairs".into()); }
        c.pairs.reserve(np); let mut p = [0u8; 68];
        for _ in 0..np { io(r.read_exact(&mut p))?; let k = (u64::from_le_bytes(p[0..8].try_into().unwrap()), u64::from_le_bytes(p[8..16].try_into().unwrap())); let rec = Rec::get(&p[16..64]); let rl = u4(&p[64..], 0) as usize; if rl > 30 { return Err("a pair's results".into()); } let mut rb = vec![0u8; 4 * rl]; io(r.read_exact(&mut rb))?; c.pairs.insert(k, Pair { rec, ring: (0..rl).map(|i| f4(&rb, i)).collect() }); }
        let mut one = [0u8; 1]; if io(r.read(&mut one))? != 0 { return Err("more bytes than its tables".into()); }
        c.mk = head["mk_bits"].as_u64().map(f64::from_bits).ok_or("no \"mk_bits\"")?; c.mq = head["mk2_bits"].as_u64().map(f64::from_bits).ok_or("no \"mk2_bits\"")?; c.lo = head["slot"].as_u64().ok_or("no \"slot\"")? as u32; c.cur = c.lo; c.hole = c.lo;
        for (k, n) in [("wallets", c.wal.len()), ("wallet_records", c.wrec.len()), ("prints", c.prints.len()), ("launchers", c.launch.len()), ("coins", c.old.len()), ("pairs", c.pairs.len())] { if head[k].as_u64() != Some(n as u64) { return Err(format!("its head says {} {k}, the file holds {n}", head[k])); } }
        Ok((c, head))
    }
}

#[cfg(test)]
#[path = "crew_tests.rs"]
mod crew_tests;
