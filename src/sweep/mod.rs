// =====================================================================================================================
// dip112 SWEEP (sw1): THE CORE, pure (no clock, no I/O, no feed type). The study rule is W5Q (~/sniper-studies/sniper-newarm-1227: src/tab.py, rec.py, wf.py); the arm
// is called SWEEP everywhere else.
//
// WHAT IT DOES  From the successful curve trades of all coins it keeps, per coin OF ANY AGE, every wallet's bag and history, the last 100 slots of trades and the big
//   sales. `close(t)` = the END of slot t: the slot's trades in chain order, then for every coin that traded in the last 11 slots, stands at 31.3 .. 80 SOL and saw 2 SOL
//   of buys in 30 slots: its (up to) four largest holders whose full sale moves the price 7 % or more: 62 inputs for LANDING SLOT t + 2. What a try behind each of them
//   would have paid is worked out once it is known and becomes the seller's record (rec.rs). The model (model.rs) says the chance and the worth; book.rs picks.
// THE STUDY'S RULES KEPT  standard curve only (a coin ends at its first trade off it), known from its birth (first trade from 30 SOL), a hole in its trades ends it, one
//   holder at most 200 slots quiet (60, unless he is one of the three largest or the first buyer). Wallet = the first 8 bytes of its address. f64 in, f32 out, sums in
//   the study's order: the inputs are the same bits (tools/parity.py).
// NOT KEPT  the study's tables left out every coin with fewer than 30 trades IN THE WHOLE TAPE. Nobody knows that at the moment of a pick: this core has every coin.
// DIFFERENCES a live stream forces (all counted): a trade that comes after its slot was closed counts from the next close on (at its own slot); one that is older than a
//   trade already taken is left out and the coin ends (its bags would be wrong); a coin without a trade for IDLE slots is forgotten; how many txs a slot had is what
//   the caller says, else it is worked out from the places of the trades seen in it: that moves the landing places of the paper a little (tools/ntx.py).
// =====================================================================================================================
pub mod book;
pub mod model;
pub mod rec;
pub mod walk;

use crate::seller::{id8, Row, KC};
use crate::tx::Pk;
use model::{Model, Pats, NF};
use rec::{kind_gap, Ev, Recs};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use walk::{Ask, Got, Tx};

pub const V_LO: f64 = 31.3e9;
pub const V_HI: f64 = 80e9;
const FULLMIN: f64 = 0.07;
/// slots without a trade before s-2 at most; holders a coin-slot; the bag that is looked at; how many of them a coin
const ACT: u32 = 10;
const MAXH: usize = 4;
const BIGTOK: f64 = 1.2e13;
const NBIG: usize = 256;
/// how far back the trades are kept (the longest look is 100 slots; a result needs 27)
const BACK: u32 = 104;
/// a sale's result is known this many slots later (25 held + the landing)
const DONE: u32 = 26;
/// a coin without a trade for this many slots is forgotten (6 h)
pub const IDLE: u32 = 100_000;
/// THE STUDY'S OWN TRY behind the records: 0.49, deadline s, 2 quiet slots / 25, today's guard (labels in tab.py)
pub const LABEL: (f64, f64, f64, u32, u32, u32) = (0.49e9, 0.501, 0.08, 0, 2, 25);
pub const TRIP: f64 = 0.0029;

#[derive(Clone, Copy, Debug)]
struct Wal { g: u64, pk: Pk, bal: f64, mxb: f64, cin: f64, cout: f64, lfr: f64, lbs: f64, nbuy: u32, nsell: u32, lb: u32, ls: u32, fb: u32, big: bool, own: bool }
/// a sale that lowered the price 4 % or more: its slot, the curve's SOL behind it and at the end of the next slot
#[derive(Clone, Copy, Debug)]
struct Big { s: u32, va: f64, post: f64 }
#[derive(Clone, Debug, Default)]
struct Coin {
    mint: Pk, m: u64, s0: u32, last: (u32, u32), va: f64, rmax: f64, ntr: u32, nhold: i64, cb: f64, cs: f64,
    w: Vec<Wal>, ix: FxHashMap<u64, u32>, tr: Vec<Tx>, big: Vec<u32>, bs: VecDeque<Big>, bdone: u32, br1: f64, blast: u32,
    /// a trade is missing: no row any more, its trades still tell what older rows paid; `off`: it left the standard curve, nothing is taken
    broken: bool, off: bool, hot: bool, dirty: bool, wait: u32,
}
/// ONE ROW: a holder of a coin for landing slot `s`, all known at the end of slot s-2
#[derive(Clone, Debug, PartialEq)]
pub struct RowS { pub c: u32, pub mint: Pk, pub m: u64, pub s: u32, pub g: u64, pub holder: Pk, pub bag: f64, pub vref: f64, pub kind: u32, pub gap: u32, pub x: [f32; NF] }
#[derive(Clone, Copy, Debug)]
struct Pend { c: u32, s: u32, g: u64, bag: f64, vref: f64, kind: u32, gap: u32 }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub trades: u64, pub births: u64, pub unborn: u64, pub off_curve: u64, pub breaks: u64, pub late: u64, pub stale: u64, pub twice: u64, pub idle: u64, pub rows: u64, pub sales: u64 }

pub struct Core {
    ix: FxHashMap<u64, u32>, c: Vec<Coin>, free: Vec<u32>, hot: Vec<u32>, own: FxHashSet<u64>, buf: Vec<Row>, pub t: u32, pub recs: Recs, pub n: Cnt,
    /// rows by landing slot; sales waiting for their result
    pend: [Vec<Pend>; 4], sold: VecDeque<(Pend, f64)>, ntx: Vec<(u32, u32, u32, bool)>, sub: Pats, got: Vec<Option<Got>>, swept: u32, /// the tape tool: no coin is ever forgotten
    pub keep: bool, /// the tools: every sale's record as it is made
    pub evs: Option<Vec<Ev>>, /// the study's filter, for the comparison with its own tables only: rows of these coins alone (their mint's 8 bytes)
    pub only: Option<FxHashSet<u64>>,
}
impl Core {
    /// `sub`: the patterns behind the records (the model file's 256); `own`: our wallets
    pub fn new(recs: Recs, sub: Pats, own: &[Pk]) -> Core {
        Core { ix: FxHashMap::default(), c: Vec::new(), free: Vec::new(), hot: Vec::new(), own: own.iter().map(id8).collect(), buf: Vec::new(), t: 0, recs, n: Cnt::default(), pend: Default::default(), sold: VecDeque::new(), ntx: vec![(0, 0, 0, false); 64], sub, got: Vec::new(), swept: 0, keep: false, evs: None, only: None }
    }
    pub fn set_sub(&mut self, p: &Pats) { self.sub = p.clone(); }
    pub fn coins(&self) -> usize { self.ix.len() }
    pub fn wallets(&self) -> usize { self.ix.values().map(|c| self.c[*c as usize].w.len()).sum() }
    pub fn knows(&self, m: &Pk) -> bool { self.ix.get(&id8(m)).is_some_and(|c| { let c = &self.c[*c as usize]; !c.off && !c.broken }) }
    /// the coins and what waits are forgotten, the sellers' records stay
    pub fn forget(&mut self) { let (r, s, o, k, n) = (std::mem::take(&mut self.recs), std::mem::take(&mut self.sub), std::mem::take(&mut self.own), self.keep, self.n.clone()); let t = self.t; *self = Core { own: o, keep: k, n, t, swept: t, ..Core::new(r, s, &[]) }; }

    /// HOW MANY TXS SLOT `s` HAD (the landing patterns are parts of a slot). `count`: somebody knows it; else from the places of the pump trades seen in it (`seen`): of k
    /// places spread over n the highest is n k / (k + 1) in the middle, so n = highest + highest / k, never over what the last slots had by more than their middle
    pub fn seen(&mut self, s: u32, i: u32) { let e = &mut self.ntx[s as usize % 64]; if e.0 != s { if e.0 > s { return; } *e = (s, 0, 0, false); } if !e.3 { e.1 = e.1.max(i + 1); } e.2 += 1; }
    pub fn count(&mut self, s: u32, n: u32) { let e = &mut self.ntx[s as usize % 64]; if e.0 <= s { let k = if e.0 == s { e.2 } else { 0 }; *e = (s, n, k, true); } }
    pub fn txs(&self, s: u32) -> u32 { let e = self.ntx[s as usize % 64]; if e.0 != s { 0 } else if e.3 { e.1 } else { e.1 + (e.1 / e.2.max(1)).min(e.1 / 4) } }
    /// the highest place seen in the slot, + 1; the number is known, not worked out
    pub fn top(&self, s: u32) -> u32 { let e = self.ntx[s as usize % 64]; if e.0 == s { e.1 } else { 0 } }
    pub fn exact(&self, s: u32) -> bool { let e = self.ntx[s as usize % 64]; e.0 == s && e.3 }
    pub fn trade(&mut self, r: &Row) { self.seen(r.slot, r.idx); self.buf.push(*r); }

    fn take(&mut self, r: &Row) {
        let m = id8(&r.mint);
        self.n.trades += 1;
        let ci = match self.ix.get(&m) {
            Some(c) => *c,
            None => {
                // born here? Else its bags are not known: a stub says so for as long as it trades
                let born = r.std && (r.pre - 30e9).abs() <= 1e6;
                if !r.std { self.n.off_curve += 1; } else if born { self.n.births += 1; } else { self.n.unborn += 1; }
                let c = Coin { mint: r.mint, m, s0: r.slot, rmax: 30e9, va: 30e9, off: !born, ..Default::default() };
                let i = match self.free.pop() { Some(i) => { self.c[i as usize] = c; i } None => { self.c.push(c); (self.c.len() - 1) as u32 } };
                self.ix.insert(m, i);
                i
            }
        };
        let own = self.own.contains(&id8(&r.user));
        let c = &mut self.c[ci as usize];
        if !c.off && c.ntr > 0 {
            if (r.slot, r.idx) == c.last { self.n.twice += 1; return; }
            if (r.slot, r.idx) < c.last { self.n.stale += 1; if !c.broken { c.broken = true; self.n.breaks += 1; } return; }
        }
        c.last = (r.slot, r.idx);
        // (nothing waits for it any more: its trades are of no use)
        if c.broken && c.wait == 0 && !c.off { c.off = true; c.free(); }
        if c.off { return; }
        if !r.std { c.off = true; self.n.off_curve += 1; if c.wait == 0 { c.free(); } return; }
        // a hole in its trades: the bags are no longer known
        if c.ntr > 0 && !c.broken && (r.pre - c.va).abs() > 1e5 { c.broken = true; self.n.breaks += 1; }
        let (va, g) = (r.vsol as f64, id8(&r.user));
        let (ds, dt) = (va - c.va, KC / va - KC / c.va);
        c.cb += if ds > 0.0 { ds } else { 0.0 };
        c.cs += if ds < 0.0 { -ds } else { 0.0 };
        let mut new = false;
        if !c.broken { new = c.wallet(r, g, own, va, ds, dt); }
        c.va = va; c.ntr += 1; c.dirty = true;
        c.tr.push(Tx { s: r.slot, i: r.idx, g, own, new, va, ds, dt, cb: c.cb, cs: c.cs });
        if !c.hot { c.hot = true; self.hot.push(ci); }
    }

    /// THE END OF SLOT `t`: every row for landing slot t + 2 into `out`
    pub fn close(&mut self, t: u32, out: &mut Vec<RowS>) {
        out.clear();
        self.t = t;
        let mut b = std::mem::take(&mut self.buf);
        b.sort_by_key(|r| (r.slot, r.idx));
        let k = b.partition_point(|r| r.slot <= t);
        for r in &b[..k] { if r.slot < t { self.n.late += 1; } self.take(r); }
        b.drain(..k);
        self.buf = b;
        self.sales(t);
        self.results(t);
        let mut hot = std::mem::take(&mut self.hot);
        hot.retain(|i| {
            let c = &mut self.c[*i as usize];
            c.trim(t);
            let on = !c.off && !c.broken && c.last.0 + ACT >= t;
            if on && self.only.as_ref().is_none_or(|o| o.contains(&c.m)) { c.rows(*i, t, &self.recs, out); }
            // (a coin whose sales still wait for their result is kept in shape too)
            let stay = on || c.wait > 0;
            c.hot = stay;
            stay
        });
        self.hot = hot;
        self.n.rows += out.len() as u64;
        let p = &mut self.pend[(t as usize + 2) % 4];
        for r in out.iter() { p.push(Pend { c: r.c, s: r.s, g: r.g, bag: r.bag, vref: r.vref, kind: r.kind, gap: r.gap }); self.c[r.c as usize].wait += 1; }
        if t >= self.swept + 4_096 { self.swept = t; self.sweep(t); }
    }
    /// which of the rows of slot `t` sold in it?
    fn sales(&mut self, t: u32) {
        let mut p = std::mem::take(&mut self.pend[t as usize % 4]);
        for r in p.drain(..) {
            let c = &mut self.c[r.c as usize];
            let mut sold = 0.0;
            // (rows of a slot that was never closed are dropped: their slot is over)
            if r.s == t { let a = c.tr.partition_point(|x| x.s < t); for x in &c.tr[a..] { if x.s == t && x.g == r.g && x.dt > 0.0 { sold += x.dt; } } }
            if sold > 0.0 { self.sold.push_back((r, sold)); self.n.sales += 1; } else { c.wait -= 1; if c.off && c.wait == 0 { c.free(); } }
        }
        self.pend[t as usize % 4] = p;
    }
    /// what a try behind the sales of slot t - 26 paid: into the sellers' records
    fn results(&mut self, t: u32) {
        let mut got = std::mem::take(&mut self.got);
        while self.sold.front().is_some_and(|x| x.0.s + DONE <= t) {
            let (r, sold) = self.sold.pop_front().unwrap();
            let ntx = [self.txs(r.s), self.txs(r.s + 1)];
            let c = &mut self.c[r.c as usize];
            let l = LABEL;
            let q = Ask { s: r.s, g: r.g, bag: r.bag, vref: r.vref, share: l.1, drop: l.2, spend: l.0, late: l.3, quiet: l.4, cap: l.5, trip: TRIP };
            let (f, p, a) = if walk::fire(&c.tr, &q, &self.sub, ntx, &mut got) { walk::mean(&got, self.sub.n) } else { (0.0, 0.0, 0.0) };
            c.wait -= 1;
            let m = c.m;
            if c.off && c.wait == 0 { c.free(); }
            let e = Ev { g: r.g, m, s: r.s, f: f as f32, p: p as f32, a: a as f32, q: (sold / r.bag) as f32, kind: r.kind, gap: r.gap };
            if let Some(v) = self.evs.as_mut() { v.push(e); }
            self.recs.add(e);
        }
        self.got = got;
    }
    fn sweep(&mut self, t: u32) {
        self.recs.trim(t);
        if self.keep { return; }
        let (c, free, n) = (&mut self.c, &mut self.free, &mut self.n);
        self.ix.retain(|_, i| { let k = &mut c[*i as usize];
            // (a coin that is quiet: only the price before its next trade is asked for)
            if !k.hot && k.tr.len() > 1 && k.last.0 + BACK < t { let l = k.tr.len() - 1; k.tr.drain(..l); k.tr.shrink_to_fit(); }
            let gone = k.last.0 + IDLE < t && k.wait == 0 && !k.hot; if gone { *k = Coin::default(); free.push(*i); n.idle += 1; } !gone });
    }
    /// the paper of a named coin-slot (every pattern of `p`), once slot s + late + cap is over
    pub fn paper(&self, m: &Pk, q: &Ask, p: &Pats, out: &mut Vec<Option<Got>>) -> Option<bool> { let c = &self.c[*self.ix.get(&id8(m))? as usize]; if c.tr.is_empty() { return None; } Some(walk::fire(&c.tr, q, p, [self.txs(q.s), self.txs(q.s + 1)], out)) }
    /// did wallet `g` sell any of the coin in slot `s`? (the part of `bag`)
    pub fn sold_in(&self, m: &Pk, g: u64, s: u32, bag: f64) -> f64 { let Some(i) = self.ix.get(&id8(m)) else { return 0.0 }; let c = &self.c[*i as usize]; let a = c.tr.partition_point(|x| x.s < s); c.tr[a..].iter().take_while(|x| x.s == s).filter(|x| x.g == g && x.dt > 0.0).map(|x| x.dt).sum::<f64>() / bag }
    /// the longest a coin-slot's paper may look back: its trades are kept that long
    pub const PAPER_MAX: u32 = BACK - 4;
}

impl Coin {
    fn free(&mut self) { self.tr = Vec::new(); self.w = Vec::new(); self.ix = FxHashMap::default(); self.big = Vec::new(); self.bs = VecDeque::new(); }
    fn wallet(&mut self, r: &Row, g: u64, own: bool, va: f64, ds: f64, dt: f64) -> bool {
        let (s, q, pre) = (r.slot, -dt, va - ds);
        let mut new = false;
        let x = *self.ix.entry(g).or_insert_with(|| { new = true; (self.w.len()) as u32 });
        if new { self.w.push(Wal { g, pk: r.user, bal: 0.0, mxb: 0.0, cin: 0.0, cout: 0.0, lfr: 0.0, lbs: 0.0, nbuy: 0, nsell: 0, lb: 0, ls: 0, fb: 0, big: false, own }); }
        let w = &mut self.w[x as usize];
        // (the study calls a wallet new until it has bought or sold something: a tx that moved nothing does not count)
        let first = w.fb == 0 && w.lb == 0 && w.ls == 0;
        let was = w.bal > 1e9;
        if q > 0.0 {
            w.bal += q; w.nbuy += 1; w.lb = s; w.cin += ds; w.lbs = ds;
            if w.fb == 0 { w.fb = s; }
            if w.bal > w.mxb { w.mxb = w.bal; }
        } else if q < 0.0 {
            w.lfr = -q / w.bal.max(-q); w.bal += q; w.nsell += 1; w.ls = s; w.cout -= ds;
            let y = va / pre;
            if 1.0 - y * y >= 0.04 { self.bs.push_back(Big { s, va, post: va }); }
        }
        let now = w.bal > 1e9;
        if now && !was { self.nhold += 1; }
        if was && !now { self.nhold -= 1; }
        if w.bal >= BIGTOK && !w.big && self.big.len() < NBIG { w.big = true; self.big.push(x); }
        // where the curve stood at the end of the slot behind each big sale
        for b in self.bs.iter_mut().rev() { if b.s + 1 < s { break; } b.post = va; }
        if va > self.rmax { self.rmax = va; }
        first
    }
    /// trades older than every look back go (the last of them stays: "the price before")
    fn trim(&mut self, t: u32) {
        let k = self.tr.partition_point(|x| x.s + BACK < t);
        if k > 65 && k * 2 > self.tr.len() { self.tr.drain(..k - 1); }
    }
    fn rows(&mut self, ci: u32, t: u32, recs: &Recs, out: &mut Vec<RowS>) {
        let Coin { w, tr, big, bs, va, rmax, ntr, s0, last, cb, cs, nhold, mint, m, br1, bdone, blast, dirty, .. } = self;
        let (vv, rmax, ntr, s0, last, cb, cs, w) = (*va, *rmax, *ntr, *s0, *last, *cb, *cs, w);
        // holders that fell under the floor
        if std::mem::take(dirty) { big.retain(|x| { let w = &mut w[*x as usize]; let k = w.bal >= BIGTOK; if !k { w.big = false; } k }); }
        if !(V_LO..V_HI).contains(&vv) || big.is_empty() { return; }
        let (s, b, vt) = (t + 2, t, KC / vv);
        let full = |bal: f64| { let z = 1.0 + bal / vt; 1.0 - 1.0 / (z * z) };
        let (mut cand, mut n6, mut over) = (Vec::with_capacity(8), 0u32, 0f64);
        for x in big.iter() {
            let q = &w[*x as usize];
            let f = full(q.bal);
            if f >= 0.06 { n6 += 1; }
            if f >= 0.04 { over += q.bal; }
            if f >= FULLMIN && !q.own { cand.push(*x); }
        }
        if cand.is_empty() { return; }
        // (the study's own sort: the order of equals is part of it)
        for i in 0..cand.len() { for j in i + 1..cand.len() { if w[cand[j] as usize].bal > w[cand[i] as usize].bal { cand.swap(i, j); } } }
        let j = tr.len();
        let from = |c: u32| tr.partition_point(|x| x.s < c);
        // SOL bought / sold from slot `c` on; the curve before it
        let cum = |c: u32| { let k = from(c); let (p, q) = if k > 0 { (tr[k - 1].cb, tr[k - 1].cs) } else { (0.0, 0.0) }; (cb - p, cs - q, j - k) };
        let was = |c: u32| { let k = from(c); if k > 0 { tr[k - 1].va } else { 30e9 } };
        if cum(b.saturating_sub(29)).0 < 2e9 || s - s0 < 3 { return; }
        while bs.front().is_some_and(|x| x.s <= s - 4) { let x = bs.pop_front().unwrap(); let y = x.post / x.va; *br1 += y * y - 1.0; *bdone += 1; *blast = x.s; }
        // ---- what all its holders share
        let mut r = [0f32; NF];
        r[0] = (vv / 1e9) as f32; r[1] = (s - s0) as f32; r[2] = ntr as f32; r[3] = (b - last.0) as f32;
        for (i, d) in [1u32, 3, 10, 30, 100].into_iter().enumerate() {
            let (p, q, n) = cum((b + 1).saturating_sub(d));
            r[4 + i] = (p / 1e9) as f32; r[9 + i] = (q / 1e9) as f32;
            if (1..4).contains(&i) { r[13 + i] = n as f32; }
        }
        r[17] = (vv / rmax) as f32;
        r[18] = (vv / was(b.saturating_sub(9))) as f32; r[19] = (vv / was(b.saturating_sub(29))) as f32;
        r[20] = n6 as f32; r[21] = (over / vt) as f32; r[22] = *bdone as f32;
        r[23] = if *bdone > 0 { (*br1 / *bdone as f64) as f32 } else { f32::NAN };
        r[24] = if *bdone > 0 { (s - *blast) as f32 } else { -1.0 };
        r[25] = tr[from(b.saturating_sub(29))..].iter().filter(|x| x.new).count() as f32; r[26] = *nhold as f32;
        let bal = |k: usize| w[cand[k] as usize].bal;
        r[42] = (bal(0) / vt) as f32; r[43] = if cand.len() > 1 { (bal(1) / vt) as f32 } else { 0.0 }; r[44] = cand.len() as f32;
        r[45] = (vv / was(b.saturating_sub(2))) as f32;
        let mut took = 0;
        for (y, x) in cand.iter().enumerate() {
            let q = &w[*x as usize];
            let la = q.lb.max(q.ls);
            if s - la > 200 || !(s - la <= 60 || y < 3 || *x == 0) { continue; }
            if took >= MAXH { break; }
            took += 1;
            let mut r = r;
            let (bg, age) = (q.bal, |a: u32| if a > 0 { (s - a) as f32 } else { -1.0 });
            let rest = KC / (vt + bg);
            r[27] = full(bg) as f32; r[28] = ((vv - rest) / 1e9) as f32; r[29] = y as f32; r[30] = (*x == 0) as u8 as f32;
            r[31] = q.nbuy as f32; r[32] = q.nsell as f32; r[33] = age(q.lb); r[34] = age(q.ls); r[35] = age(q.fb);
            r[36] = (q.cin / 1e9) as f32; r[37] = (q.cout / 1e9) as f32; r[38] = ((q.cout + vv - rest) / q.cin.max(1e7)) as f32; r[39] = q.lfr as f32; r[40] = (q.lbs / 1e9) as f32; r[41] = (bg / q.mxb.max(1.0)) as f32;
            r[46] = if q.fb > 0 { (q.fb - s0) as f32 } else { -1.0 };
            let (kind, gap) = kind_gap(r[33] as i64, r[34] as i64);
            recs.row(q.g, s, kind, gap, &mut r[47..]);
            out.push(RowS { c: ci, mint: *mint, m: *m, s, g: q.g, holder: q.pk, bag: bg, vref: vv, kind, gap, x: r });
        }
    }
}
/// (h, v) of every row
pub fn score(m: &Model, rows: &[RowS]) -> Vec<(f32, f32)> { rows.iter().map(|r| m.both(&r.x)).collect() }

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
