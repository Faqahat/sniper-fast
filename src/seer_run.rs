// =====================================================================================================================
// dip90 SEER: THE OFFLINE DRIVER (the tools only: the seed tool and the parity replay of src/bin/sr1_replay.rs; the engine never
// uses it). It feeds one tape tx to the engine's detector (arbx::presend_live::Detector), to BOUNCER's core (which owns and feeds
// the SHARED dump ledger) and to SEER's core, in the order the engine's glue must use:
//   a new slot:   BOUNCER's clock (the ledger resolves its due events), then SEER's clock (the states of the tokens that traded)
//   the creates:  the detector; BOUNCER's core for a followed token; SEER's core for EVERY create (its creator history)
//   the trades:   the detector; then per token, in the tx's order: a followed token -> BOUNCER's tx, then SEER's tx (reading
//                 BOUNCER's ledger); a token the detector left -> both cores drop it; any other token -> SEER's `other`
// One replay therefore makes both files: `driver.bn.led.to_json(..)` (BOUNCER's ledger) and `Preload::make(&driver.sr,
// &driver.bn.led, ..)` (SEER's tables).
// =====================================================================================================================
use crate::bouncer as bn;
use crate::dumpled::Ledger;
use crate::presend_live as pl;
use crate::seer as sr;
use crate::tape90::CTx;
use crate::tx::Pk;

/// a log-scale histogram of nanoseconds (16 steps per power of two: quantiles within ~4%)
#[derive(Clone, Debug)]
pub struct Hist { b: Vec<u64>, pub n: u64, pub sum: u64, pub max: u64,
    /// the samples above 100 microseconds / 1 millisecond, and the five largest with the caller's tag (the slot)
    pub over_100us: u64, pub over_1ms: u64, pub top: Vec<(u64, u64)> }
impl Default for Hist { fn default() -> Hist { Hist { b: vec![0; 64 * 16], n: 0, sum: 0, max: 0, over_100us: 0, over_1ms: 0, top: Vec::new() } } }
impl Hist {
    #[inline]
    pub fn add(&mut self, ns: u64) { self.add_at(ns, 0) }
    #[inline]
    pub fn add_at(&mut self, ns: u64, tag: u64) {
        self.n += 1; self.sum += ns; if ns > self.max { self.max = ns; }
        if ns > 100_000 {
            self.over_100us += 1; if ns > 1_000_000 { self.over_1ms += 1; }
            self.top.push((ns, tag)); self.top.sort_by(|a, b| b.0.cmp(&a.0)); self.top.truncate(5);
        }
        let i = if ns < 16 { ns as usize } else { let m = 63 - ns.leading_zeros() as usize; m * 16 + ((ns >> (m - 4)) & 15) as usize };
        self.b[i] += 1;
    }
    /// the quantile `q` (0..1), nanoseconds (the lower edge of its step)
    pub fn q(&self, q: f64) -> u64 {
        if self.n == 0 { return 0; }
        let want = ((self.n as f64) * q).ceil().max(1.0) as u64;
        let mut c = 0u64;
        for (i, x) in self.b.iter().enumerate() {
            c += x;
            if c >= want { return if i < 16 { i as u64 } else { let m = i / 16; (1u64 << m) + (((i % 16) as u64) << (m - 4)) }; }
        }
        self.max
    }
    /// "n .. | mean | p50 | p99 | p99.9 | max" in microseconds
    pub fn line(&self) -> String {
        format!("n {} | mean {:.2} | p50 {:.2} | p90 {:.2} | p99 {:.2} | p99.9 {:.2} | p99.99 {:.2} | max {:.1} (microseconds) | over 100 us: {} | over 1 ms: {} | the largest [us, slot]: {:?}", self.n, if self.n > 0 { self.sum as f64 / self.n as f64 / 1e3 } else { 0.0 },
            self.q(0.5) as f64 / 1e3, self.q(0.9) as f64 / 1e3, self.q(0.99) as f64 / 1e3, self.q(0.999) as f64 / 1e3, self.q(0.9999) as f64 / 1e3, self.max as f64 / 1e3, self.over_100us, self.over_1ms,
            self.top.iter().map(|x| (x.0 / 1000, x.1)).collect::<Vec<_>>())
    }
}

/// THE RESEARCH'S `pl*_mb` ARITHMETIC (the parity tools only). Its prior-day table stores, per (wallet, PKT day), an f32 RUNNING sum
/// of the clipped bounces since the tape began: the day's sum (f32, Kahan, the day's events in the research's dump-table order =
/// its mint id, then slot, index), then the running sum over the wallet's days (f32, Kahan). `add` keeps `Tables::p7_cum` current.
#[derive(Default)]
pub struct P7Emu {
    /// the research's mint ids (the order inside a day); a mint it does not know sorts last
    pub gid: rustc_hash::FxHashMap<Pk, u32>,
    /// per wallet: the running sum's Kahan state before its open day, the open day, that day's events (gid, slot, idx, clipped bounce)
    w: rustc_hash::FxHashMap<Pk, (f32, f32, i64, Vec<(u32, u64, u32, f32)>)>,
    pub events: u64,
}
#[inline]
fn kahan(s: &mut f32, c: &mut f32, v: f32) { let y = v - *c; let t = *s + y; *c = (t - *s) - y; *s = t; }
impl P7Emu {
    /// one resolved event of `w` on PKT day `day`
    pub fn add(&mut self, tb: &mut sr::Tables, w: &Pk, mint: &Pk, day: i64, slot: u64, idx: u32, b32: f32) {
        self.events += 1;
        let g = self.gid.get(mint).copied().unwrap_or(u32::MAX);
        let e = self.w.entry(*w).or_insert((0.0, 0.0, day, Vec::new()));
        if day > e.2 {
            // the open day is final: into the running sum
            let (mut ds, mut dc) = (0f32, 0f32);
            for x in &e.3 { kahan(&mut ds, &mut dc, x.3); }
            kahan(&mut e.0, &mut e.1, ds);
            e.2 = day; e.3.clear();
        }
        e.3.push((g, slot, idx, b32.clamp(-0.5, 0.5)));
        e.3.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
        let (mut ds, mut dc) = (0f32, 0f32);
        for x in &e.3 { kahan(&mut ds, &mut dc, x.3); }
        let (mut s, mut c) = (e.0, e.1);
        kahan(&mut s, &mut c, ds);
        let v = tb.p7_cum.get_or_insert_with(Default::default).entry(*w).or_default();
        match v.last_mut() { Some(l) if l.0 == e.2 => l.1 = s, _ => v.push((e.2, s)) }
    }
}

/// a ledger event the replay does not make itself (the parity tools: the research's events on tokens the engine's detector does not
/// follow), pushed into the shared ledger when the clock reaches its slot + 2
#[derive(Clone, Copy, Debug)]
pub struct Extra { pub slot: u64, pub idx: u32, pub seller: Pk, pub mint: Pk, pub ev: crate::dumpled::Ev }

pub struct Driver {
    /// the parity tools: the research's f32 running sums (None: the core's own exact 7-day sums)
    pub emu: Option<P7Emu>,
    /// the parity tools: events to add to the ledger (ascending slots)
    pub extra: std::collections::VecDeque<Extra>,
    pub n_extra: u64,
    pub det: pl::Detector,
    pub bn: bn::Core,
    pub sr: sr::Core,
    pub clock: u64,
    last_retire: u64,
    /// SEER's outputs since the caller last drained them
    pub out: Vec<sr::Out>,
    /// the ledger's resolved events since the caller last drained them (only while `bn.led.log` is Some)
    pub events: Vec<(crate::dumpled::Pend, u8, f32)>,
    bn_out: Vec<bn::Out>,
    rows: Vec<bn::Row>,
    pub n_tx: u64, pub n_rows: u64, pub n_creates: u64, pub n_mayhem: u64, pub n_gone: u64,
    /// measure SEER's own work: per executed tx (its creates and trade events) and per slot end (its clock)
    pub timing: bool,
    pub h_tx: Hist, pub h_slot: Hist, pub h_bn_tx: Hist, pub h_bn_slot: Hist,
}
impl Driver {
    pub fn new(sr: sr::Core) -> Driver {
        Driver { emu: None, extra: Default::default(), n_extra: 0, det: pl::Detector::new(6.0), bn: bn::Core::new([0u8; 32], bn::Params::default(), Ledger::default()), sr, clock: 0, last_retire: 0, out: Vec::new(), events: Vec::new(), bn_out: Vec::new(), rows: Vec::new(),
            n_tx: 0, n_rows: 0, n_creates: 0, n_mayhem: 0, n_gone: 0, timing: false, h_tx: Hist::default(), h_slot: Hist::default(), h_bn_tx: Hist::default(), h_bn_slot: Hist::default() }
    }
    /// ONE EXECUTED TX of the tape; `time` = the unix time of its slot (read only when the slot is new)
    pub fn tx(&mut self, t: &CTx, time: f64) {
        self.n_tx += 1;
        let (mut ns_sr, mut ns_bn) = (0u64, 0u64);
        if t.slot > self.clock {
            self.clock = t.slot;
            let t0 = self.timing.then(std::time::Instant::now);
            self.bn.clock(t.slot, &mut |_, _| None, &mut self.bn_out);
            self.bn_out.clear();
            if !self.extra.is_empty() {
                let (cur, st) = (self.sr.tables.days.cur, self.sr.tables.days.start(self.sr.tables.days.cur).unwrap_or(0));
                while self.extra.front().is_some_and(|e| e.slot + crate::dumpled::RESOLVE <= t.slot) {
                    let e = self.extra.pop_front().unwrap();
                    self.n_extra += 1;
                    self.bn.led.push(e.seller, e.ev);
                    if let Some(emu) = self.emu.as_mut() { emu.add(&mut self.sr.tables, &e.seller, &e.mint, if e.slot >= st { cur } else { cur - 1 }, e.slot, e.idx, e.ev.b32); }
                }
            }
            if let Some(log) = self.bn.led.log.as_mut() {
                // the events the ledger resolved now belong to the day of the previous clock, or to the day before it
                let (cur, st) = (self.sr.tables.days.cur, self.sr.tables.days.start(self.sr.tables.days.cur).unwrap_or(0));
                for (p, fl, b32) in log.drain(..) {
                    if let Some(emu) = self.emu.as_mut() { emu.add(&mut self.sr.tables, &p.d.seller, &p.d.mint, if p.d.slot >= st { cur } else { cur - 1 }, p.d.slot, p.d.idx, b32); }
                    self.events.push((p, fl, b32));
                }
            }
            let t1 = self.timing.then(std::time::Instant::now);
            self.sr.clock(t.slot, time, &self.bn.led, &mut self.out);
            if let (Some(a), Some(b)) = (t0, t1) { self.h_bn_slot.add((b - a).as_nanos() as u64); self.h_slot.add_at(b.elapsed().as_nanos() as u64, t.slot); }
            // the engine: the detector forgets tokens idle for 6 h (every 2048 slots); the cores follow it
            self.det.retire(t.slot, |_| false);
            if t.slot >= self.last_retire + 2048 {
                self.last_retire = t.slot;
                let det = &self.det;
                self.bn.retire(|m| det.followed(m));
                self.bn.led.prune(t.slot);
                self.sr.retire(|m| det.followed(m));
            }
        }
        for c in &t.creates {
            self.n_creates += 1;
            if t.mayhem { self.n_mayhem += 1; }
            self.det.create(c.mint, t.slot, c.creator, c.user, t.mayhem);
            let f = !t.mayhem && self.det.followed(&c.mint);
            if f { self.bn.create(c.mint); }
            let t0 = self.timing.then(std::time::Instant::now);
            self.sr.create(c.mint, t.slot, t.idx, c.creator, f);
            if !f { if let Some(v) = self.sr.fate.as_mut() { v.push((c.mint, if t.mayhem { 5 } else { 6 }, t.slot)); } }
            if let Some(a) = t0 { ns_sr += a.elapsed().as_nanos() as u64; }
        }
        if !t.rows.is_empty() {
            let mut evs: Vec<pl::Det> = Vec::new();
            for (j, r) in t.rows.iter().enumerate() {
                self.n_rows += 1;
                let tr = pl::Trade { mint: r.mint, s: t.slot, i: t.idx, j: j as i32, sig: [0u8; 64], user: r.user, buy: r.buy, sol: r.sol, tok: r.tok, vsol: r.vsol, vtok: r.vtok, fbps: 0, cbps: 0, t_rx: 0 };
                self.det.trade(&tr, &mut evs);
                if !evs.is_empty() { if let Some(v) = self.sr.fate.as_mut() { if evs.iter().any(|e| matches!(e, pl::Det::Gone)) { v.push((r.mint, 9, t.slot)); } } }
                evs.clear();
            }
            // the tx's events per token, in the tx's order
            for (i, r) in t.rows.iter().enumerate() {
                if t.rows[..i].iter().any(|p| p.mint == r.mint) { continue; }
                let m: Pk = r.mint;
                if !self.det.followed(&m) {
                    if self.bn.tracked(&m) { self.bn.drop_mint(&m, &mut self.bn_out); self.bn_out.clear(); self.n_gone += 1; }
                    let t0 = self.timing.then(std::time::Instant::now);
                    if self.sr.tracked(&m) { self.sr.drop_mint(&m, &mut self.out); }
                    for x in t.rows[i..].iter().filter(|x| x.mint == m) { self.sr.other(&m, &x.user); }
                    if let Some(a) = t0 { ns_sr += a.elapsed().as_nanos() as u64; }
                    continue;
                }
                self.rows.clear();
                self.rows.extend(t.rows[i..].iter().filter(|x| x.mint == m).map(|x| bn::Row { user: x.user, buy: x.buy, tok: x.tok, vsol: x.vsol, vtok: x.vtok, fbps: 0, cbps: 0 }));
                let t0 = self.timing.then(std::time::Instant::now);
                self.bn.tx(&m, t.slot, t.idx, &self.rows, &mut self.bn_out);
                self.bn_out.clear();
                let t1 = self.timing.then(std::time::Instant::now);
                self.sr.tx(&m, t.slot, t.idx, &self.rows, &self.bn.led, &mut self.out);
                if let (Some(a), Some(b)) = (t0, t1) { ns_bn += (b - a).as_nanos() as u64; ns_sr += b.elapsed().as_nanos() as u64; }
            }
        }
        if self.timing { self.h_tx.add_at(ns_sr, t.slot); self.h_bn_tx.add(ns_bn); }
    }
}
