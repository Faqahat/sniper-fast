// =====================================================================================================================
// dip113 stage 2, THE BUYER FORECAST ("sl2_forecast"): what will a buy behind THIS holder's sale bring, from who is around the coin at the end of slot s-2. The study SELLERFIX
// (28 Dec, feat.py `run`, fitlast.py): 78 inputs of the coin, its buyers, its earlier falls, the holder and the market; the arm's score, limit and leader kind; two forests and a line.
//   WALLET RECORDS  of every wallet that traded or whose tries failed: buys, buys behind a fall, SOL bought, sales, quick sales, failed tries, buys at a launch, falls it made as the main
//                   seller, what came back behind them, SOL bought behind them. They run on from day to day; a day's start file holds them after a quarter was forgotten (`forget`).
//   A SLOT          its trades in chain order, then its failed tries, then its falls (8 % and more), then the falls 8 slots old, then the questions: the study's own order.
//   NUMBERS         as the study's: f64 in the records, the 78 inputs added up in f32 (its array), so that a row has the same bits when it saw the same trades.
//   BOUNDED         a coin nobody traded for `IDLE` slots is forgotten; over `WMAX` wallets those with next to nothing in their record go. Both are counted.
// Pure: no clock, no file but the two `from_bytes`. The engine's thread and the offline tool run this very code.
// =====================================================================================================================
use crate::seller::{id8, Row, KC};
use crate::markhor_sleep::Sleep;
use rustc_hash::{FxHashMap, FxHashSet};
use sha2::Digest;
use std::collections::VecDeque;

pub const NX: usize = 78;
/// the 78, then the arm's score (V: SELLER2's, S: SELLER's), the limit, the leader kind
pub const NIN: usize = NX + 4;
pub const NAMES: [&str; NX] = ["age", "v", "r1", "r3", "r10", "r30", "dd", "pkage", "b1", "b3", "b10", "b30", "s1", "s3", "s10", "s30", "n1", "n3", "n10", "n30", "w10", "w30", "new3", "new10", "new30", "snew3", "snew10", "snew30", "dipsh30", "unksh30", "botsh30", "dipb10", "ndipw", "flat_n",
    "flat_s", "hold_n", "hold_s", "flatall_s", "hold10_s", "try1", "try5", "tryw5", "trydip5", "trydip1", "nfall", "fage", "fsize", "fb1", "fbm", "fsol", "dipnow", "bag", "full", "mult", "held", "hsold", "hnb", "hdip", "hbot", "hnr", "hb1", "hb8", "hsol8", "o1", "o2", "osum", "onum", "ofresh",
    "mk50", "mk1k", "mb100", "mb1k", "mt50", "mf1k", "lastb", "lasts", "avgb30", "medgap"];
pub const MORE: [&str; 4] = ["sc_sl2", "sc_sl1", "limit", "lead"];
/// numbers in a wallet's record
pub const NW: usize = 11;
/// quiet slots until a coin is forgotten: 30 hours. With 20,000 a coin that woke up later was "not seen from birth": 4 of 5 rows then differed from the study's in the market's numbers and 41 of
/// 11,337 yes were others (27 Dec); with this one 99.95 % of the rows are the study's to the last bit and every yes is. It costs about 90 MB a day
pub const IDLE: u32 = 500_000;
pub const WMAX: usize = 3_000_000;
/// a day of slots (0.216 s): a run that goes on for longer forgets a quarter once a day itself, as the study does once a tape
pub const DAY: u32 = 400_000;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy)]
pub(crate) struct T { pub s: u32, pub i: u32, pub u: u32, pub own: bool, pub va: f64, pub ds: f64, pub dt: f64 }
struct Coin { m: u64, cs: u32, a: Vec<T>, /// falls: how many, the last one's slot, its size, what came back behind the last known one, the sum of it, how many are known, SOL bought behind them
    fa: [f64; 7], ts: [i64; 6], tc: [[f64; 3]; 6], seen: u32, broken: bool, wait: u32 }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt { pub trades: u64, pub tries: u64, pub late: u64, pub unborn: u64, pub off_curve: u64, pub mayhem: u64, pub breaks: u64, pub coins_gone: u64, pub wallets_gone: u64, pub asked: u64, pub unknown: u64 }

/// dip115: THE START FILE'S WALLETS ASLEEP (src/markhor_sleep.rs): a record comes into the table the first time its wallet is met. What happened to all records in between (a quarter forgotten: None; those with no more than so much dropped) is done to it
/// then, in the same order with the same numbers; a wallet that woke once is never read again. So every record, count and answer is the one of the table that held them all
#[derive(Clone)]
struct Nap { s: std::sync::Arc<Sleep<{ 8 * NW }>>, taken: Vec<u64>, /// how many of those still asleep were not dropped
    left: usize, ev: Vec<Option<f64>> }
fn sum(w: &[f64; NW]) -> f64 { w.iter().sum::<f64>() }
impl Nap {
    fn new(s: Sleep<{ 8 * NW }>) -> Nap { let n = s.len(); Nap { s: std::sync::Arc::new(s), taken: vec![0; n / 64 + 1], left: n, ev: Vec::new() } }
    fn now(&self, b: &[u8]) -> Option<[f64; NW]> { let mut w: [f64; NW] = std::array::from_fn(|i| f64::from_le_bytes(b[8 * i..8 * i + 8].try_into().unwrap())); for e in &self.ev { match e { None => for x in w.iter_mut() { *x *= 0.75; }, Some(cut) => if !(sum(&w) > *cut) { return None; } } } Some(w) }
    fn is_taken(&self, i: usize) -> bool { self.taken[i / 64] >> (i % 64) & 1 != 0 }
    /// the wallet's record, once
    fn wake(&mut self, k: u64) -> std::io::Result<Option<[f64; NW]>> { let Some((i, b)) = self.s.row_of(k)? else { return Ok(None) }; if self.is_taken(i) { return Ok(None); } self.taken[i / 64] |= 1 << (i % 64); let w = self.now(&b); self.left -= w.is_some() as usize; Ok(w) }
    fn knows(&self, k: u64) -> std::io::Result<bool> { Ok(self.s.row_of(k)?.is_some_and(|(i, b)| !self.is_taken(i) && self.now(&b).is_some())) }
    /// all that sleep, by their number
    fn each(&self, f: &mut dyn FnMut(u64, &[f64; NW]) -> std::io::Result<()>) -> std::io::Result<()> {
        const M: usize = 2_048; let mut a = 0; while a < self.s.len() { let (k, b) = self.s.rows(a, M)?; for (j, k) in k.iter().enumerate() { if self.is_taken(a + j) { continue; } if let Some(w) = self.now(&b[8 * NW * j..8 * NW * (j + 1)]) { f(*k, &w)?; } } a += M; } Ok(())
    }
    fn count(&self, cut: f64) -> std::io::Result<usize> { let mut n = 0; self.each(&mut |_, w| { n += (sum(w) > cut) as usize; Ok(()) })?; Ok(n) }
}
/// THE RECORDS AS THEY STAND, to be written by another thread: the ones in memory copied (by their number), the sleeping ones as their file and what happened to them
pub struct Save { slot: u32, forgot: u32, market: [f64; 6], up: Vec<(u64, [f64; NW])>, nap: Option<Nap> }
struct Sha<W: std::io::Write> { o: W, h: sha2::Sha256 }
impl<W: std::io::Write> Sha<W> { fn put(&mut self, b: &[u8]) -> std::io::Result<()> { self.h.update(b); self.o.write_all(b) } }
impl Save {
    /// both kinds in one row, by the wallet's number, wallets with an empty record left out
    fn each(&self, f: &mut dyn FnMut(u64, &[f64; NW]) -> std::io::Result<()>) -> std::io::Result<()> {
        let mut i = 0; let up = &self.up; if let Some(n) = &self.nap { n.each(&mut |k, w| { while i < up.len() && up[i].0 < k { f(up[i].0, &up[i].1)?; i += 1; } if sum(w) > 0.0 { f(k, w)?; } Ok(()) })?; } while i < up.len() { f(up[i].0, &up[i].1)?; i += 1; } Ok(())
    }
    /// a start file's bytes, in pieces -> its sha256, how many wallets
    pub fn write(&self, o: impl std::io::Write) -> std::io::Result<(String, usize)> {
        let mut n = 0; self.each(&mut |_, _| { n += 1; Ok(()) })?; let mut o = Sha { o: std::io::BufWriter::with_capacity(1 << 18, o), h: sha2::Sha256::new() }; o.put(&Start::file_head(n, self.slot, self.forgot, Some(self.market)))?;
        let mut m = 0; let mut b = Vec::with_capacity(1 << 16); self.each(&mut |k, _| { m += 1; b.extend(k.to_le_bytes()); if b.len() >= 1 << 16 { o.put(&b)?; b.clear(); } Ok(()) })?; o.put(&b)?; b.clear();
        self.each(&mut |_, w| { for x in w { b.extend(x.to_le_bytes()); } if b.len() >= 1 << 16 { o.put(&b)?; b.clear(); } Ok(()) })?; o.put(&b)?; std::io::Write::flush(&mut o.o)?; if m != n { return Err(std::io::Error::other("its wallets were not the same twice")); }
        Ok((o.h.finalize().iter().map(|x| format!("{x:02x}")).collect(), n))
    }
}

pub struct Core {
    nap: Option<Nap>, /// a sleeping record that could not be read: nothing this core says may be used any more
    pub sick: Option<String>,
    own: FxHashSet<u64>, ix: FxHashMap<u64, u32>, c: Vec<Coin>, free: Vec<u32>, /// the create notices: slot, Mayhem or not
    born: FxHashMap<u64, (u32, bool)>, pub wx: FxHashMap<u64, u32>, key: Vec<u64>, w: Vec<[f64; NW]>, last: Vec<u32>,
    buf: Vec<Row>, tries: Vec<(u32, u64, u64)>, falls: VecDeque<(u32, u64, u32, f64, u32)>, t: u32, sq: u32, stamp: Vec<u32>, slot_of: Vec<u32>, hot: Vec<u32>, /// the market: SOL bought a slot (over 50 / 1,000 slots), what came back behind falls (100 / 1,000 falls), falls (1,000 slots), the slot's SOL so far; failed tries a slot (50)
    e: [f64; 6], t50: f64, pub n: Cnt, wmax: usize, /// forgets a quarter every so many slots (0: never, the tape tool), counted from `forgot`
    pub every: u32, pub forgot: u32, /// a coin nobody traded for so many slots is forgotten
    pub idle: u32 }
/// a wallet on the coin asked about
#[derive(Clone, Copy)]
struct On { w: u32, bal: f64, bs: f64, fst: u32, lsb: i64 }

fn kind_dip(w: &[f64; NW]) -> bool { w[0] >= 8.0 && w[1] >= 0.35 * w[0] }
fn kind_bot(w: &[f64; NW]) -> bool { w[6] >= 30.0 || (w[4] >= 8.0 && w[5] >= 0.6 * w[4]) }
#[inline]
fn add(x: &mut f32, y: f64) { *x = (*x as f64 + y) as f32; }

impl Core {
    pub fn new(own: &[crate::tx::Pk], st: Start) -> Core {
        let n = st.key.len(); let m = st.market.unwrap_or_default(); let wx = st.key.iter().enumerate().map(|(i, k)| (*k, i as u32)).collect();
        Core { nap: None, sick: None, own: own.iter().map(id8).collect(), ix: FxHashMap::default(), c: Vec::new(), free: Vec::new(), born: FxHashMap::default(), wx, key: st.key, w: st.w, last: vec![0; n], buf: Vec::new(), tries: Vec::new(), falls: VecDeque::new(), t: 0, sq: 0,
            stamp: vec![0; n], slot_of: vec![0; n], hot: Vec::new(), e: [m[0], m[1], m[2], m[3], m[4], 0.0], t50: m[5], n: Cnt::default(), wmax: WMAX, every: 0, forgot: st.forgot, idle: IDLE }
    }
    /// as `new`, the start file's wallets asleep in a nameless file in the folder `dir`. When that file cannot be made: all of them in memory as before, and why
    pub fn asleep(own: &[crate::tx::Pk], mut st: Start, dir: &std::path::Path) -> (Core, Option<String>) {
        let (k, w) = (std::mem::take(&mut st.key), std::mem::take(&mut st.w)); if k.len() != w.len() { st.key = k; st.w = w; return (Core::new(own, st), Some("no record for each wallet".into())); }
        match Sleep::of(dir, &k, &mut |i, o| for x in &w[i] { o.extend(x.to_le_bytes()); }) { Ok(s) => { drop((k, w)); let mut c = Core::new(own, st); c.nap = Some(Nap::new(s)); (c, None) } Err(e) => { st.key = k; st.w = w; (Core::new(own, st), Some(e.to_string())) } }
    }
    pub fn wallets(&self) -> usize { self.key.len() + self.nap.as_ref().map_or(0, |n| n.left) }
    /// the looks into the sleeping file: how many, median, 99 %, longest (us)
    pub fn wake_us(&self) -> (u64, f32, f32, f32) { self.nap.as_ref().map_or((0, 0.0, 0.0, 0.0), |n| n.s.us()) }
    /// for tests
    #[doc(hidden)]
    pub fn asleep_file(&self) -> Option<&Sleep<{ 8 * NW }>> { self.nap.as_ref().map(|n| &*n.s) }
    /// of them in memory
    pub fn awake(&self) -> usize { self.key.len() }
    pub fn coins(&self) -> usize { self.ix.len() }
    pub fn closed(&self) -> u32 { self.t }
    pub fn bytes(&self) -> usize { self.key.capacity() * (8 + NW * 8 + 12 + 24) + self.nap.as_ref().map_or(0, |n| n.s.bytes() + n.taken.len() * 8) + self.c.iter().map(|c| c.a.capacity() * std::mem::size_of::<T>()).sum::<usize>() }
    fn wid(&mut self, k: u64) -> u32 {
        if let Some(i) = self.wx.get(&k) { return *i; }
        let i = self.key.len() as u32; self.wx.insert(k, i);
        // (grows by an eighth, not to twice its size: a million wallets are 130 MB)
        if self.key.len() == self.key.capacity() { let n = self.key.len() / 8 + 1_024; self.key.reserve_exact(n); self.w.reserve_exact(n); self.last.reserve_exact(n); self.stamp.reserve_exact(n); self.slot_of.reserve_exact(n); } self.key.push(k); let w = self.wake(k); self.w.push(w); self.last.push(self.t); self.stamp.push(0); self.slot_of.push(0); i
    }
    fn ill(&mut self, e: std::io::Error) { if self.sick.is_none() { self.sick = Some(format!("a sleeping record could not be read: {e}")); } }
    fn wake(&mut self, k: u64) -> [f64; NW] { match self.nap.as_mut().map(|n| n.wake(k)) { None | Some(Ok(None)) => [0.0; NW], Some(Ok(Some(w))) => w, Some(Err(e)) => { self.ill(e); [0.0; NW] } } }
    /// the number of a wallet that is known, awake or asleep
    fn known(&mut self, k: u64) -> Option<u32> { if let Some(i) = self.wx.get(&k) { return Some(*i); } match self.nap.as_ref()?.knows(k) { Ok(true) => Some(self.wid(k)), Ok(false) => None, Err(e) => { self.ill(e); None } } }
    pub fn create(&mut self, m: u64, slot: u32, mayhem: bool) { self.born.entry(m).or_insert((slot, mayhem)).1 |= mayhem; }
    pub fn trade(&mut self, r: &Row) { self.buf.push(*r); }
    /// one failed try of anybody on a coin (`m`: the coin's first 8 bytes; a coin we do not know counts for the wallet and the market)
    pub fn try_(&mut self, slot: u32, m: u64, who: u64) { self.tries.push((slot, m, who)); }
    pub fn tries_n(&mut self, slot: u32, m: u64, who: u64, n: u32) { for _ in 0..n { self.tries.push((slot, m, who)); } }
    /// a hole in the stream: the coins are forgotten, the wallets stay
    pub fn forget_coins(&mut self) { self.ix.clear(); self.c.clear(); self.free.clear(); self.falls.clear(); self.hot.clear(); self.buf.clear(); self.tries.clear(); }

    fn take(&mut self, r: &Row, t: u32) {
        let m = id8(&r.mint); self.n.trades += 1;
        let ci = match self.ix.get(&m) { Some(c) => *c, None => {
            // (a Mayhem coin is left out like one off the curve: its trades count for nobody, as in the study's tapes)
            let (b, may) = self.born.get(&m).copied().unwrap_or((0, false)); let born = (r.pre - 30e9).abs() < 2e6; let ok = r.std && born && !may;
            if !r.std { self.n.off_curve += 1; } else if !born { self.n.unborn += 1; } else if may { self.n.mayhem += 1; }
            let cs = if b > 0 { b.min(r.slot) } else { r.slot };
            let c = Coin { m, cs, a: Vec::new(), fa: [0.0; 7], ts: [-1; 6], tc: [[0.0; 3]; 6], seen: NONE, broken: !ok, wait: 0 };
            let i = match self.free.pop() { Some(i) => { self.c[i as usize] = c; i } None => { self.c.push(c); (self.c.len() - 1) as u32 } }; self.ix.insert(m, i); i
        } };
        if self.c[ci as usize].broken { self.c[ci as usize].seen = t; return; }
        if !r.std { self.n.off_curve += 1; let c = &mut self.c[ci as usize]; c.broken = true; c.a = Vec::new(); return; }
        let ug = id8(&r.user); let own = self.own.contains(&ug); let u = self.wid(ug); self.last[u as usize] = t;
        let c = &mut self.c[ci as usize];
        let pv = c.a.last().map_or(30e9, |l| l.va);
        if let Some(l) = c.a.last() { if (r.slot, r.idx) <= (l.s, l.i) { return; } }
        if (r.pre - pv).abs() >= 2e6 { self.n.breaks += 1; }
        let va = r.vsol as f64; let (ds, dt) = (va - pv, KC / va - KC / pv);
        c.a.push(T { s: r.slot, i: r.idx, u, own, va, ds, dt });
        if own { return; }
        if c.seen != t { c.seen = t; self.hot.push(ci); }
        let k = c.a.len() - 1; let w = &mut self.w[u as usize];
        if ds > 0.0 {
            w[0] += 1.0; w[2] += ds / 1e9; self.e[5] += ds / 1e9;
            let z = c.a[..k].iter().rposition(|x| (x.s as i64) < t as i64 - 3).unwrap_or(0);
            let top = c.a[z..k].iter().fold(0.0f64, |m, x| m.max(x.va));
            if k > 0 && c.a[k - 1].va <= top * 0.92f64.sqrt() { w[1] += 1.0; }
            if t as i64 - c.cs as i64 <= 2 { w[7] += 1.0; }
        } else {
            w[4] += 1.0;
            for (n, x) in c.a[..k].iter().rev().enumerate() { if n >= 150 || (x.s as i64) < t as i64 - 25 { break; } if x.u == u && x.ds > 0.0 { w[5] += 1.0; break; } }
        }
    }
    /// THE END OF SLOT t: everything told up to it counts
    pub fn close(&mut self, t: u32) {
        if self.t != 0 && t <= self.t { return; }
        // (slots nobody told anything about: the market's averages go on)
        if self.t != 0 && t - self.t <= 2_000 { for s in self.t + 1..t { self.close1(s); } }
        self.close1(t);
    }
    fn close1(&mut self, t: u32) {
        self.t = t; self.e[5] = 0.0; self.hot.clear();
        let mut b = std::mem::take(&mut self.buf); b.sort_by_key(|r| (r.slot, r.idx)); let k = b.partition_point(|r| r.slot <= t);
        for r in &b[..k] { if r.slot < t { self.n.late += 1; } self.take(r, t); }
        b.drain(..k); self.buf = b;
        // the failed tries, one wallet on one coin at once
        let mut f: Vec<(u32, u64, u64)> = Vec::new(); self.tries.retain(|x| { if x.0 <= t { f.push(*x); false } else { true } });
        f.sort_unstable(); let mut tf = 0.0; let mut i = 0;
        while i < f.len() {
            let (s, m, g) = f[i]; let mut n = 0; while i < f.len() && f[i] == (s, m, g) { n += 1; i += 1; }
            if self.own.contains(&g) { continue; }
            self.n.tries += n; let n = n as f64; let u = self.wid(g) as usize; self.last[u] = t; self.w[u][6] += n; tf += n;
            if let Some(ci) = self.ix.get(&m) { let c = &mut self.c[*ci as usize]; let y = s as usize % 6;
                if c.ts[y] > s as i64 { continue; }
                if c.ts[y] != s as i64 { c.ts[y] = s as i64; c.tc[y] = [0.0; 3]; }
                c.tc[y][0] += n; c.tc[y][1] += 1.0; if kind_dip(&self.w[u]) { c.tc[y][2] += 1.0; } }
        }
        // the falls of this slot; the ones 8 slots old
        for ci in std::mem::take(&mut self.hot) {
            let c = &mut self.c[ci as usize]; let Some(l) = c.a.last().map(|x| x.va) else { continue };
            let z = c.a.partition_point(|x| x.s < t); if z == 0 { continue; }
            if l <= c.a[z - 1].va * 0.92f64.sqrt() {
                let (mut b, mut w) = (0.0, NONE); for x in &c.a[z..] { if x.dt > 0.0 && x.dt > b { b = x.dt; w = x.u; } }
                c.fa[0] += 1.0; c.fa[1] = t as f64; c.fa[2] = 1.0 - (l / c.a[z - 1].va).powi(2); c.wait += 1; self.falls.push_back((ci, c.m, t, l, w)); self.e[4] += 1.0;
            }
        }
        while self.falls.front().is_some_and(|x| x.2 + 8 <= t) {
            let (ci, m, s, v, w) = self.falls.pop_front().unwrap(); let c = &mut self.c[ci as usize]; if c.m != m { continue; } c.wait = c.wait.saturating_sub(1);
            let Some(l) = c.a.last() else { continue };
            let rb = ((l.va / v).powi(2) - 1.0).min(1.0); let mut so = 0.0; for x in c.a.iter().rev() { if x.s <= s { break; } if x.ds > 0.0 && !x.own { so += x.ds / 1e9; } }
            c.fa[3] = rb; c.fa[4] += rb; c.fa[5] += 1.0; c.fa[6] += so; self.e[2] += (rb - self.e[2]) / 100.0; self.e[3] += (rb - self.e[3]) / 1000.0;
            if w != NONE { let w = &mut self.w[w as usize]; w[8] += 1.0; w[9] += rb; w[10] += so; }
        }
        let sb = self.e[5]; self.e[0] += (sb - self.e[0]) / 50.0; self.e[1] += (sb - self.e[1]) / 1000.0; self.t50 += (tf - self.t50) / 50.0; self.e[4] *= 0.999;
        if t % 1_024 == 0 { self.sweep(t); }
    }
    fn sweep(&mut self, t: u32) {
        let mut gone = Vec::new();
        for (m, ci) in &self.ix { let c = &self.c[*ci as usize]; let last = c.a.last().map_or(if c.seen == NONE { c.cs } else { c.seen }, |x| x.s); if c.wait == 0 && last.saturating_add(self.idle) < t { gone.push((*m, *ci)); } }
        for (m, ci) in gone { self.ix.remove(&m); self.c[ci as usize] = Coin { m: 0, cs: 0, a: Vec::new(), fa: [0.0; 7], ts: [-1; 6], tc: [[0.0; 3]; 6], seen: NONE, broken: true, wait: 0 }; self.free.push(ci); self.n.coins_gone += 1; }
        self.born.retain(|_, b| b.0.saturating_add(1_200_000) > t);
        if self.every > 0 && t >= self.forgot.saturating_add(self.every) { self.forgot = t; for w in &mut self.w { for x in w.iter_mut() { *x *= 0.75; } } if let Some(n) = self.nap.as_mut() { n.ev.push(None); } self.thin(0.05); }
        if self.wallets() > self.wmax { self.thin(1.0); }
    }
    /// wallets with no more than `cut` in their record go, and more of them until a tenth of the bound is free
    fn thin(&mut self, mut cut: f64) {
        {
            // what a live coin's trades point at stays; of the others the least known go first
            let mut used = vec![false; self.key.len()]; for c in &self.c { for x in &c.a { used[x.u as usize] = true; } } for f in &self.falls { if f.4 != NONE { used[f.4 as usize] = true; } }
            let mut nap = self.nap.take(); let mut bad = None; let mut left = |cut: f64| nap.as_ref().map_or(0, |n| n.count(cut).unwrap_or_else(|e| { bad = Some(e); 0 })); let mut z = left(cut); let keep = |i: usize, cut: f64, z: &Core| used[i] || sum(&z.w[i]) > cut;
            while (0..self.key.len()).filter(|i| keep(*i, cut, self)).count() + z > self.wmax * 9 / 10 && cut < 1e6 { cut *= 2.0; z = left(cut); }
            // (in its own place: a second table beside it took 160 MB for a moment, and one grown row by row keeps room for twice its rows)
            let l = self.key.len(); let mut to = vec![NONE; l]; let mut n = 0; for i in 0..l { if keep(i, cut, self) { to[i] = n as u32; self.key[n] = self.key[i]; self.w[n] = self.w[i]; self.last[n] = self.last[i]; n += 1; } }
            if let Some(q) = nap.as_mut() { self.n.wallets_gone += (q.left - z) as u64; q.left = z; q.ev.push(Some(cut)); } self.nap = nap; if let Some(e) = bad { self.ill(e); }
            self.n.wallets_gone += (l - n) as u64; self.key.truncate(n); self.w.truncate(n); self.last.truncate(n);
            for c in &mut self.c { for x in &mut c.a { x.u = to[x.u as usize]; } } for f in &mut self.falls { if f.4 != NONE { f.4 = to[f.4 as usize]; } }
            self.wx = FxHashMap::default(); self.wx.reserve(n + n / 8); self.wx.extend(self.key.iter().enumerate().map(|(i, k)| (*k, i as u32))); for v in [&mut self.stamp, &mut self.slot_of] { v.truncate(n); v.fill(0); } self.sq = 0;
        }
    }
    /// THE 78 of holder `g8` on coin `m8` for landing slot t + 2, right behind `close(t)`. false: the coin or the holder is not known here (no forecast: not bought)
    pub fn ask(&mut self, m8: u64, g8: u64, x: &mut [f32; NX]) -> bool {
        self.n.asked += 1; *x = [0.0; NX]; let t = self.t as i64;
        let (Some(ci), Some(g)) = (self.ix.get(&m8).copied(), self.known(g8)) else { self.n.unknown += 1; return false };
        let c = &self.c[ci as usize]; let a = &c.a; if a.is_empty() || c.broken { self.n.unknown += 1; return false; }
        self.sq += 1; let sq = self.sq; let v = a[a.len() - 1].va;
        x[0] = (t + 2 - c.cs as i64) as f32; x[1] = (v / 1e9) as f32;
        let (mut pk, mut pks, mut r, mut lb, mut ls) = (0.0f64, t, [30e9f64; 4], -1i64, -1i64); let mut on: Vec<On> = Vec::new();
        for q in a {
            let (w, d) = (q.u as usize, t - q.s as i64); if q.own { continue; }
            if q.va > pk { pk = q.va; pks = q.s as i64; }
            for (r, b) in r.iter_mut().zip([1, 3, 10, 30]) { if d >= b { *r = q.va; } }
            let nu = self.stamp[w] != sq;
            if nu { self.stamp[w] = sq; self.slot_of[w] = on.len() as u32; on.push(On { w: q.u, bal: 0.0, bs: 0.0, fst: q.s, lsb: -1 }); }
            let o = &mut on[self.slot_of[w] as usize]; o.bal -= q.dt;
            if q.ds > 0.0 {
                let y = q.ds / 1e9; o.bs += y; lb = q.s as i64;
                for (k, b) in [1, 3, 10, 30].into_iter().enumerate() { if d < b { add(&mut x[8 + k], y); x[16 + k] += 1.0; } }
                if nu { for (k, b) in [3, 10, 30].into_iter().enumerate() { if d < b { x[22 + k] += 1.0; add(&mut x[25 + k], y); } } }
                if d < 10 && o.lsb < t - 9 { x[20] += 1.0; } if d < 30 && o.lsb < t - 29 { x[21] += 1.0; }
                o.lsb = q.s as i64; let k = &self.w[w]; let dip = kind_dip(k);
                if d < 30 { if dip { add(&mut x[28], y); } else if k[0] < 4.0 { add(&mut x[29], y); } else if kind_bot(k) { add(&mut x[30], y); } }
                if d < 10 && dip { x[31] += 1.0; }
            } else { let y = -q.ds / 1e9; ls = q.s as i64; for (k, b) in [1, 3, 10, 30].into_iter().enumerate() { if d < b { add(&mut x[12 + k], y); } } }
        }
        for k in 0..4 { x[2 + k] = ((v / r[k]).powi(2) - 1.0) as f32; } x[6] = (1.0 - (v / pk).powi(2)) as f32; x[7] = (t - pks) as f32;
        let b30 = (x[11] as f64).max(1e-9); for k in 28..31 { x[k] = (x[k] as f64 / b30) as f32; }
        let (mut o1, mut o2, mut os, mut n5, mut of) = (0.0f64, 0.0f64, 0.0f64, 0u32, 0.0f64);
        for o in on.iter().take(20_000) {
            let k = &self.w[o.w as usize]; let dip = kind_dip(k); let av = if k[0] > 0.0 { (k[2] / k[0]).min(5.0) } else { 0.0 }; let vb = if o.bal > 1e9 { (v - KC / (KC / v + o.bal)) / 1e9 } else { 0.0 };
            if dip { x[32] += 1.0; }
            if o.lsb >= t - 100 { if vb < 0.02 { add(&mut x[37], av); if dip { x[33] += 1.0; add(&mut x[34], av); } } else if dip { x[35] += 1.0; add(&mut x[36], vb); } }
            if o.w != g { if vb > o1 { o2 = o1; o1 = vb; } else if vb > o2 { o2 = vb; } os += vb; n5 += (vb >= 0.5) as u32; if o.fst as i64 >= t - 9 { of += vb; } }
        }
        for y in 0..6 { if c.ts[y] > t - 5 && c.ts[y] <= t { let q = &c.tc[y]; add(&mut x[40], q[0]); add(&mut x[41], q[1]); add(&mut x[42], q[2]); if c.ts[y] == t { x[39] = q[0] as f32; x[43] = q[2] as f32; } } }
        let f = &c.fa; x[44] = f[0] as f32; x[45] = if f[0] > 0.0 { (t as f64 - f[1]) as f32 } else { 999.0 }; x[46] = f[2] as f32;
        (x[47], x[48], x[49]) = if f[5] > 0.0 { (f[3] as f32, (f[4] / f[5]) as f32, (f[6] / f[5]) as f32) } else { (f32::NAN, f32::NAN, f32::NAN) };
        let m = a.iter().rev().take_while(|q| q.s as i64 >= t - 3).fold(0.0f64, |m, q| m.max(q.va)); x[50] = (1.0 - (v / m.max(v)).powi(2)) as f32;
        if self.stamp[g as usize] == sq { let o = on[self.slot_of[g as usize] as usize]; if o.bal > 0.0 {
            let bv = (v - KC / (KC / v + o.bal)) / 1e9; x[51] = bv as f32; x[52] = (1.0 - ((v / 1e9 - bv) / (v / 1e9)).powi(2)) as f32; x[53] = (bv / o.bs.max(1e-3)) as f32; x[54] = (t - o.fst as i64) as f32;
            let mut tb = 0.0; for q in a { if q.u == g && q.dt < 0.0 { tb -= q.dt; } } x[55] = (1.0 - o.bal / f64::max(tb, 1.0)) as f32;
        } }
        let k = &self.w[g as usize]; x[56] = k[0] as f32; x[57] = (k[1] / k[0].max(1.0)) as f32; x[58] = kind_bot(k) as u8 as f32; x[59] = k[8] as f32; x[60] = (k[9] / (k[8] + 3.0)) as f32;
        (x[61], x[62]) = if k[8] > 0.0 { ((k[9] / k[8].max(1e-9)) as f32, (k[10] / k[8].max(1e-9)) as f32) } else { (f32::NAN, f32::NAN) };
        for (i, y) in [o1, o2, os, n5 as f64, of, self.e[0], self.e[1], self.e[2], self.e[3], self.t50, self.e[4]].into_iter().enumerate() { x[63 + i] = y as f32; }
        x[74] = if lb > 0 { (t - lb) as f32 } else { 999.0 }; x[75] = if ls > 0 { (t - ls) as f32 } else { 999.0 }; x[76] = (x[11] as f64 / (x[19] as f64).max(1.0)) as f32; x[77] = (x[19] as f64 / (x[0] as f64).clamp(1.0, 30.0)) as f32;
        x[38] = of as f32;
        true
    }
    /// dip114 (seller3.rs, right for a coin that `ask` knows): a coin's trades as they came, the number of a wallet
    pub(crate) fn trades_of(&self, m8: u64) -> Option<&[T]> { self.ix.get(&m8).map(|c| &self.c[*c as usize]).filter(|c| !c.broken && !c.a.is_empty()).map(|c| &c.a[..]) }
    pub(crate) fn number(&self, g8: u64) -> Option<u32> { self.wx.get(&g8).copied() }
    /// the records as a day's start file holds them: a quarter forgotten, wallets with next to nothing left out, by their number
    pub fn start(&self) -> Start { self.copy(0.75, 0.05) }
    /// the records as they stand (a save while the run goes on): what another thread needs to write them as a start file
    pub fn save(&self) -> Save {
        let mut up: Vec<(u64, [f64; NW])> = self.key.iter().zip(&self.w).filter(|x| sum(x.1) > 0.0).map(|x| (*x.0, *x.1)).collect(); up.sort_unstable_by_key(|x| x.0);
        Save { slot: self.t, forgot: self.forgot, market: [self.e[0], self.e[1], self.e[2], self.e[3], self.e[4], self.t50], up, nap: self.nap.clone() }
    }
    /// the same as bytes in memory (tools, tests)
    pub fn save_now(&self) -> Vec<u8> { let mut b = Vec::new(); self.save().write(&mut b).expect("the sleeping records"); b }
    fn copy(&self, f: f64, min: f64) -> Start {
        let mut v: Vec<(u64, [f64; NW])> = self.key.iter().zip(&self.w).map(|(k, w)| (*k, *w)).collect(); if let Some(n) = &self.nap { n.each(&mut |k, w| { v.push((k, *w)); Ok(()) }).expect("the sleeping records"); }
        let mut v: Vec<(u64, [f64; NW])> = v.into_iter().map(|(k, w)| (k, w.map(|x| x * f))).filter(|x| sum(&x.1) > min).collect(); v.sort_unstable_by_key(|x| x.0); Start { slot: self.t, forgot: self.t, market: None, key: v.iter().map(|x| x.0).collect(), w: v.into_iter().map(|x| x.1).collect(), sha256: String::new() } }
}

/// THE START FILE: b"BFS1\0\0\0\0", u32 length of the JSON head {wallets, slot}, the wallets' first 8 bytes (u64), their records (11 f64 each). Little endian, by the wallet's number
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Start { pub slot: u32, /// the last slot at which a quarter was forgotten (a day's file: its own last slot)
    pub forgot: u32, /// the market's averages (SOL bought over 50 and 1,000 slots, what came back behind 100 and 1,000 falls, falls, failed tries): only a save of a running engine has them. A day's
    /// file does not: the study starts each tape at 0 too, and the averages over 1,000 falls need hours
    pub market: Option<[f64; 6]>, pub key: Vec<u64>, pub w: Vec<[f64; NW]>, pub sha256: String }
fn sha_hex(b: &[u8]) -> String { sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }
pub fn head<'a>(b: &'a [u8], magic: &[u8; 8], want: Option<&str>) -> Result<(serde_json::Value, &'a [u8], String), String> {
    let sha = sha_hex(b); if let Some(w) = want { if !w.eq_ignore_ascii_case(&sha) { return Err(format!("sha256 {sha}, wanted {w}")); } }
    if b.get(..8) != Some(&magic[..]) { return Err(format!("not a {} file", String::from_utf8_lossy(&magic[..4]))); }
    let n = u32::from_le_bytes(b.get(8..12).ok_or("cut short")?.try_into().unwrap()) as usize;
    Ok((serde_json::from_slice(b.get(12..12usize.checked_add(n).ok_or("cut short")?).ok_or("cut short")?).map_err(|e| format!("head: {e}"))?, &b[12 + n..], sha))
}
impl Start {
    pub const MAGIC: [u8; 8] = *b"BFS1\0\0\0\0";
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Start, String> {
        let (h, b, sha256) = head(b, &Self::MAGIC, want)?; let n = h["wallets"].as_u64().ok_or("no number of wallets")? as usize;
        if n > WMAX || b.len() != n * (8 + 8 * NW) { return Err(format!("{n} wallets, {} bytes", b.len())); }
        let key: Vec<u64> = b[..8 * n].chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect(); if key.windows(2).any(|w| w[0] >= w[1]) { return Err("its wallets are not in order".into()); }
        let w: Vec<[f64; NW]> = b[8 * n..].chunks_exact(8 * NW).map(|c| std::array::from_fn(|i| f64::from_le_bytes(c[8 * i..8 * i + 8].try_into().unwrap()))).collect(); if w.iter().flatten().any(|x| !x.is_finite()) { return Err("a record that is no number".into()); }
        let market = match &h["market"] { serde_json::Value::Null => None, m => { let v: Vec<f64> = m.as_array().into_iter().flatten().filter_map(|x| x.as_f64()).collect(); Some(v.try_into().map_err(|_| "the market's averages are not six numbers")?) } };
        let slot = h["slot"].as_u64().ok_or("no slot")? as u32; Ok(Start { slot, forgot: h["forgot"].as_u64().map_or(slot, |x| x as u32), market, key, w, sha256 })
    }
    fn file_head(wallets: usize, slot: u32, forgot: u32, market: Option<[f64; 6]>) -> Vec<u8> { let mut h = serde_json::json!({"wallets": wallets, "slot": slot, "forgot": forgot}); if let Some(m) = market { h["market"] = m.to_vec().into(); } let h = h.to_string(); let mut b = Self::MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h.as_bytes()); b }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Self::file_head(self.key.len(), self.slot, self.forgot, self.market);
        for k in &self.key { b.extend(k.to_le_bytes()); } for x in self.w.iter().flatten() { b.extend(x.to_le_bytes()); } b
    }
}

#[derive(Clone, Copy, Debug)]
struct Node { v: f64, cut: f64, f: u16, l: u16, r: u16, fl: u16 }
#[derive(Clone, Debug)]
pub(crate) struct Forest { base: f64, first: Vec<u32>, n: Vec<Node> }
impl Forest {
    pub(crate) fn trees(&self) -> usize { self.first.len() }
    /// one forest of a model file: `j` its part of the head {base, trees, nodes}, `b` the bytes left (moved on), `nin` how many inputs there are. Every node is looked at: a damaged tree must not be walked
    pub(crate) fn read(j: &serde_json::Value, w: &str, b: &mut &[u8], nin: usize) -> Result<Forest, String> {
        let mut take = |n: usize| -> Result<&[u8], String> { let r = b.get(..n).ok_or("the file ends too early")?; *b = &b[n..]; Ok(r) };
        let base = j["base"].as_f64().filter(|x| x.is_finite()).ok_or(format!("{w}: no base"))?; let (t, n) = (j["trees"].as_u64().unwrap_or(0) as usize, j["nodes"].as_u64().unwrap_or(0) as usize);
        if t == 0 || t > 4_000 || n < t || n > 400_000 { return Err(format!("{w}: {t} trees of {n} nodes")); }
        let first: Vec<u32> = take(4 * t)?.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        if first[0] != 0 || first.windows(2).any(|w| w[0] >= w[1]) || *first.last().unwrap() as usize >= n { return Err(format!("{w}: its trees do not follow each other")); }
        let d = |c: &[u8], a: usize| f64::from_le_bytes(c[a..a + 8].try_into().unwrap()); let u = |c: &[u8], a: usize| u16::from_le_bytes([c[a], c[a + 1]]);
        let v: Vec<Node> = take(24 * n)?.chunks_exact(24).map(|c| Node { v: d(c, 0), cut: d(c, 8), f: u(c, 16), l: u(c, 18), r: u(c, 20), fl: u(c, 22) }).collect();
        for (k, a) in first.iter().enumerate() { let e = first.get(k + 1).map_or(n, |x| *x as usize) - *a as usize;
            for (i, x) in v[*a as usize..*a as usize + e].iter().enumerate() { let ok = if x.fl & 1 != 0 { x.v.is_finite() } else { (x.f as usize) < nin && !x.cut.is_nan() && x.l as usize > i && x.r as usize > i && (x.l as usize) < e && (x.r as usize) < e }; if !ok || x.fl > 3 { return Err(format!("{w}: tree {k} node {i} is damaged")); } } }
        Ok(Forest { base, first, n: v })
    }
    pub(crate) fn raw(&self, x: &[f64]) -> f64 {
        let mut s = self.base;
        for &a in &self.first { let mut i = a as usize; loop { let n = &self.n[i]; if n.fl & 1 != 0 { s += n.v; break; } let y = x[n.f as usize]; let left = if y.is_nan() { n.fl & 2 != 0 } else { y <= n.cut }; i = a as usize + if left { n.l } else { n.r } as usize; } }
        s
    }
}
/// THE MODEL FILE: b"BFM1\0\0\0\0", the JSON head {name, inputs[82], base {base, trees, nodes}, rec {..}, line {m[4], sd[4], b[5]}, upto, slot}, then for `base` and `rec` the trees' first nodes (u32) and the
/// nodes (value f64, cut f64, input u16, left u16, right u16, flags u16: 1 leaf, 2 no number goes left): SWEEP's layout. Written by tools/bf_export.py
#[derive(Clone, Debug)]
pub struct Model { pub name: String, pub sha256: String, pub slot: u32, pub head: serde_json::Value, f: [Forest; 2], m: [f64; 4], sd: [f64; 4], b: [f64; 5] }
impl Model {
    pub const MAGIC: [u8; 8] = *b"BFM1\0\0\0\0";
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Model, String> {
        let (h, mut b, sha256) = head(b, &Self::MAGIC, want)?;
        let names: Vec<&str> = h["inputs"].as_array().ok_or("no inputs")?.iter().map(|x| x.as_str().unwrap_or("?")).collect();
        if !names.iter().copied().eq(NAMES.into_iter().chain(MORE)) { return Err(format!("{} inputs, not this engine's {NIN} in their order", names.len())); }
        let mut forest = |w: &str| Forest::read(&h[w], w, &mut b, NIN);
        let f = [forest("base")?, forest("rec")?]; if !b.is_empty() { return Err("bytes left over".into()); }
        let l = |k: &str, n: usize| -> Result<Vec<f64>, String> { h["line"][k].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).collect::<Vec<_>>()).filter(|v| v.len() == n && v.iter().all(|x| x.is_finite())).ok_or(format!("line: no {n} numbers \"{k}\"")) };
        let (m, sd, bb) = (l("m", 4)?, l("sd", 4)?, l("b", 5)?); if sd.iter().any(|x| *x <= 0.0) { return Err("line: a spread of 0".into()); }
        Ok(Model { name: h["name"].as_str().unwrap_or("?").into(), sha256, slot: h["slot"].as_u64().unwrap_or(0) as u32, f, m: m.try_into().unwrap(), sd: sd.try_into().unwrap(), b: bb.try_into().unwrap(), head: h })
    }
    /// THE FORECAST of SELLER2's row: the money of a buy behind his sale, cautious, in % of it. `sc`: V3's score (SOL a buy), `limit` 0.05 .. 0.15, `lead` 0 BAM 1 Harmonic 2 Jito 3 rest
    pub fn say(&self, x: &[f32; NX], sc: f32, limit: f32, lead: u8) -> f32 {
        let mut w = [0.0f64; NIN]; for (a, b) in w.iter_mut().zip(x) { *a = *b as f64; } w[NX] = sc as f64; w[NX + 1] = f64::NAN; w[NX + 2] = limit as f64; w[NX + 3] = lead as f64;
        let s = sc as f64; let f = [(s * 1000.0).min(120.0), (s * 1000.0).max(0.5).ln(), self.f[0].raw(&w) as f32 as f64, self.f[1].raw(&w) as f32 as f64];
        (self.b[0] + (0..4).map(|i| (f[i] - self.m[i]) / self.sd[i] * self.b[i + 1]).sum::<f64>()) as f32
    }
    pub fn trees(&self) -> usize { self.f[0].first.len() + self.f[1].first.len() }
}

#[cfg(test)]
#[path = "buyers_tests.rs"]
mod tests;
