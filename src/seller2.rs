// =====================================================================================================================
// dip111 SELLER2 (sl2): THE SECOND SCORE'S INPUTS, pure (no clock, no I/O, no feed type). THE definition is yxf.cpp of the study SELLER20
// (~/sniper-studies/sniper-seller20-1227/src): 156 inputs for each of the three biggest holders of a coin 3 to 300 slots old, at the end of slot t
// for landing slot t + 2. 143 of them ARE agent YOUNG's (src/seller.rs computes them already, the same text in both C++ files); this file adds the 13
// that come from OTHERS' TRIES: 12 of the coin (the tries of slot t and of the last five slots) and the holder's own try record.
//
// WHAT A TRY IS     the tape's rule (rectap::counted), as the live tap hands it over (feeds::TryTx: slot, index, payer, the 8-byte heads of every
//   account and token it names): slot, coin, payer are all that yxf reads of its table; its other columns (fee, tip, program, kind) are never used.
// A TRIER'S RECORD  `Wt`: tries on coins older than 2 slots, what a buy of 0.49 behind a fall of >= 12 % in that very slot paid at our measured places,
//   sold after 1 slot and after 10; halved every 2 days, but only at the moment it is written (reads never fade it: kept from the study).
//   Written 3 slots (count, 1 slot) and 13 slots (10 slots) after the try.
// QUIRKS KEPT       no record is written in the first 13 slots after a start (the C++ waits 13 slots on each tape); the count of a wallet that tried twice
//   in one slot on one coin is one.
// LATE TRIES        a try that arrives after its slot was closed is put into its slot's cell when it comes (at most 12 slots late): the next slot's
//   inputs see it. A try of a coin nobody saw born counts nowhere.
// OUR OWN WALLETS   never count, here and in the core.
// =====================================================================================================================
use super::*;
#[path = "seller2_model.rs"]
pub mod model;
#[path = "seller2_pick.rs"]
pub mod pick;
#[path = "seller2_pre.rs"]
pub mod pre;
#[path = "seller2_book.rs"]
pub mod book;
#[path = "seller2_load.rs"]
pub mod load;
#[path = "seller2_vers.rs"]
pub mod vers;

/// the inputs of the coin that come from others' tries; the whole row: YOUNG's 118 of the coin, these 12, YOUNG's 25 of the holder, his try record
pub const NT: usize = 12;
pub const NF2: usize = NF + NT + 1;
/// where the coin's 12 stand in the row
pub const FIRST_TRY: usize = NC;
const HL: f64 = 2.0 * 86400.0 / 0.2165;
const RS: usize = 16;

/// the 156 inputs' names, in the study's order (unames.txt)
pub fn input_names2() -> Vec<&'static str> {
    const T: [&str; NT] = ["t0n", "t0w", "t0r", "t0r10", "t0mx", "t0np", "t5n", "t5w", "t5r", "t5r10", "t5mx", "t5np"];
    let y = input_names();
    y[..NC].iter().chain(&T).chain(&y[NC..]).copied().chain(["u_try"]).collect()
}

/// the money less 2.8 m a fill, rounded ONCE: the study's binary was built with fused multiply-add
#[inline]
fn less_cost(v: f32, f: f32) -> f32 { (-0.0028f32).mul_add(f, v) }
/// one wallet's record as a trier: tries, what they were worth after 1 / 10 slots (SOL, clipped), the slot it was last written
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wt { pub tn: f32, pub tv1: f32, pub tv10: f32, pub slot: u32 }
impl Wt {
    fn fade(&mut self, t: u32) {
        if self.slot != 0 && t > self.slot { let f = (-((t - self.slot) as f64) / HL).exp2() as f32; self.tn *= f; self.tv1 *= f; self.tv10 *= f; }
        self.slot = t;
    }
    /// the record a try counts with: (after 1 slot, after 10), thousandths of a SOL a try, held back while he has few
    #[inline]
    fn r(&self) -> (f32, f32) { (self.tv1 / (self.tn + 200.0) * 1000.0, self.tv10 / (self.tn + 200.0) * 1000.0) }
}
#[derive(Clone, Debug, Default)]
pub struct Wts { ix: FxHashMap<u64, u32>, k: Vec<u64>, r: Vec<Wt> }
impl Wts {
    pub fn with_room(n: usize) -> Wts { Wts { ix: FxHashMap::with_capacity_and_hasher(n, Default::default()), k: Vec::with_capacity(n), r: Vec::with_capacity(n) } }
    pub fn id(&mut self, k: u64) -> u32 { let k = if k == 0 { 1 } else { k }; let n = self.r.len() as u32; let g = *self.ix.entry(k).or_insert(n); if g == n { self.k.push(k); self.r.push(Wt::default()); } g }
    pub fn get(&self, k: u64) -> Wt { self.ix.get(&k).map_or(Wt::default(), |g| self.r[*g as usize]) }
    pub fn put(&mut self, k: u64, w: Wt) { let g = self.id(k); self.r[g as usize] = w; }
    pub fn len(&self) -> usize { self.r.len() }
    pub fn is_empty(&self) -> bool { self.r.is_empty() }
    pub fn iter(&self) -> impl Iterator<Item = (u64, &Wt)> { self.k.iter().copied().zip(&self.r) }
    /// about what it holds in memory
    pub fn bytes(&self) -> usize { self.ix.capacity() * 8 / 7 * 17 + self.k.capacity() * 8 + self.r.capacity() * std::mem::size_of::<Wt>() }
}

/// the tries of one slot on one coin: tries, wallets, the sum and the best of their records, how many of them have a good one
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tr { s: u32, n: f32, w: f32, r1: f32, r10: f32, mx: f32, np: f32 }
impl Default for Tr { fn default() -> Tr { Tr { s: 0, n: 0.0, w: 0.0, r1: 0.0, r10: 0.0, mx: -1.0, np: 0.0 } } }
/// one slot's tries: (coin, wallet) once each, in the order they came
#[derive(Clone, Debug, Default)]
struct Cell { s: u32, rows: Vec<(u64, u32)>, seen: FxHashSet<(u64, u32)> }

/// THE COINS A TRY COUNTS FOR, the tape's rule (collect.py + gx.cpp): the coins it names that were born since we listen, Mayhem ones too; one or two: it counts for
/// each; three or more: nowhere (None). `keys`: every account and token it names
#[inline]
pub fn coins_of(keys: &[u64], born: impl Fn(u64) -> bool) -> Option<([u64; 2], usize)> {
    let (mut c, mut n) = ([0u64; 2], 0usize);
    for &k in keys { if born(k) && !c[..n].contains(&k) { if n == 2 { return None; } c[n] = k; n += 1; } }
    Some((c, n))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cnt2 {
    /// tries told / of them: our own; on a coin that is not followed (not born here, over); more than 12 slots late; late but placed
    pub tries: u64, pub ours: u64, pub no_coin: u64, pub too_late: u64, pub late: u64,
    /// (coin, wallet, slot) once each; records written; falls of >= 8 % that a try met
    pub rows: u64, pub written: u64, pub falls: u64,
    pub scored: u64, pub gaps: u64,
}

/// the 13 inputs' state; the coins and the holders are the core's
pub struct Two {
    pub w: Wts, own: Vec<u64>, h4: [[f64; NQ]; 3], cells: Vec<Cell>, buf: Vec<(u32, u64, u64, u32)>,
    /// per coin number of the core: (its first 8 bytes, its last 8 slots' tries)
    tr: Vec<(u64, [Tr; 8])>, memo: FxHashMap<u64, Option<(f32, f32, f32)>>,
    /// the last closed slot, the first one of this stream
    pub clock: u32, start: u32,
    /// tools only: every told row counts as a wallet of its own. The study's table holds a wallet twice where its tries of one slot lie in two of the collector's
    /// files; the live rule (false) counts it once
    pub each_row: bool,
    pub n: Cnt2,
}
impl Two {
    pub fn new(w: Wts, own: &[Pk]) -> Two {
        Two { w, own: own.iter().map(id8).collect(), h4: h4(), cells: vec![Cell::default(); RS], buf: Vec::new(), tr: Vec::new(), memo: FxHashMap::default(), clock: 0, start: 0, each_row: false, n: Cnt2::default() }
    }
    /// a hole in the stream, a new tape: every open slot is forgotten, the records stay
    pub fn forget(&mut self) { for c in &mut self.cells { *c = Cell::default(); } self.buf.clear(); self.tr.clear(); self.clock = 0; self.start = 0; }
    /// a try of anybody on a coin: its slot, the coin's and the payer's first 8 bytes
    #[inline]
    pub fn try_(&mut self, slot: u32, mint: u64, payer: u64) { self.tries_n(slot, mint, payer, 1) }
    /// (tools) `n` tries of one wallet in one slot at once
    pub fn tries_n(&mut self, slot: u32, mint: u64, payer: u64, n: u32) { self.buf.push((slot, mint, payer, n)); }

    fn take(&mut self, c: &Core, t: u32) {
        let mut b = std::mem::take(&mut self.buf);
        let mut keep = 0usize;
        for i in 0..b.len() {
            let (s, m, p, n) = b[i];
            if s > t { b[keep] = b[i]; keep += 1; continue; }
            self.n.tries += n as u64;
            if self.own.contains(&p) { self.n.ours += n as u64; continue; }
            if s + 12 < t || s < self.start { self.n.too_late += n as u64; continue; }
            // (followed when the slot's tries are counted: a coin that stops at the end of this very slot still is)
            let Some(&ci) = c.by8.get(&m) else { self.n.no_coin += n as u64; continue };
            let co = c.coins[ci as usize].as_ref().unwrap();
            if !(co.act || co.stop >= s) || co.a.first().is_none_or(|x| x.s > s) { self.n.no_coin += n as u64; continue; }
            if s < t { self.n.late += n as u64; }
            let g = self.w.id(p);
            if self.tr.len() <= ci as usize { self.tr.resize(ci as usize + 1, (0, [Tr::default(); 8])); }
            let q = &mut self.tr[ci as usize];
            if q.0 != m { *q = (m, [Tr::default(); 8]); }
            let r = &mut q.1[s as usize & 7];
            // (a late one whose place in the coin's ring is taken by a newer slot: only its wallet's record is still written)
            let live = r.s <= s;
            if r.s < s { *r = Tr { s, ..Tr::default() }; }
            if live { r.n += n as f32; }
            let e = &mut self.cells[s as usize % RS];
            if e.s != s { e.s = s; e.rows.clear(); e.seen.clear(); }
            if !e.seen.insert((m, g)) && !self.each_row { continue; }
            e.rows.push((m, g));
            self.n.rows += 1;
            if live {
                let (r1, r10) = self.w.r[g as usize].r();
                r.w += 1.0; r.r1 += r1; r.r10 += r10;
                if r1 > r.mx { r.mx = r1; }
                r.np += (r1 as f64 > 0.02) as u8 as f32;
            }
        }
        b.truncate(keep);
        self.buf = b;
    }
    /// the tries of slot `s` are `t - s` slots old: their wallets' records
    fn write(&mut self, c: &Core, t: u32, s: u32, ten: bool) {
        let k = s as usize % RS;
        if self.cells[k].s != s { return; }
        self.memo.clear();
        let rows = std::mem::take(&mut self.cells[k].rows);
        for &(m, g) in &rows {
            let Some(co) = c.by8.get(&m).and_then(|i| c.coins[*i as usize].as_ref()) else { continue };
            if s < co.cs + 3 { continue; }
            let e = *self.memo.entry(m).or_insert_with(|| fall_value(&co.a, s, &self.h4));
            let w = &mut self.w.r[g as usize];
            if !ten {
                w.fade(t);
                w.tn += 1.0;
                self.n.written += 1;
                if let Some((f, v1, _)) = e { self.n.falls += 1; w.tv1 += less_cost(v1, f).min(0.15).max(-0.1); }
            } else if let Some((f, _, v10)) = e { w.fade(t); w.tv10 += less_cost(v10, f).min(0.25).max(-0.15); }
        }
        self.cells[k].rows = rows;
    }
    /// THE END OF SLOT t, after the core's own `close(t)` (its trades are in, its rows are made): the tries, what is known of older ones
    pub fn close(&mut self, t: u32, c: &Core) {
        if self.clock > 0 && t <= self.clock { return; }
        if self.clock > 0 && t - self.clock > GAP_MAX { self.n.gaps += 1; let b = std::mem::take(&mut self.buf); self.forget(); self.buf = b; }
        if self.start == 0 { self.start = t; }
        let from = if self.clock == 0 { t } else { self.clock + 1 };
        for s in from..=t { self.clock = s; self.take(c, s); if s >= self.start + 13 { self.write(c, s, s - 3, false); self.write(c, s, s - 13, true); } }
    }
    /// the 156 inputs of the holder `named`, whose 143 the core made (`Core::keep_x`), at the end of the slot just closed
    pub fn row(&self, c: &Core, named: &Named, x: &[f32; NF], o: &mut [f32; NF2]) {
        let t = self.clock;
        o[..NC].copy_from_slice(&x[..NC]);
        let (mut z0, mut z5) = (Tr::default(), Tr::default());
        let m = id8(&named.mint);
        if let Some(q) = c.by8.get(&m).and_then(|i| self.tr.get(*i as usize)).filter(|q| q.0 == m) {
            for b in 0..5u32.min(t) {
                let r = &q.1[(t - b) as usize & 7];
                if r.s != t - b { continue; }
                if b == 0 { z0 = *r; }
                z5.n += r.n; z5.w += r.w; z5.r1 += r.r1; z5.r10 += r.r10; z5.mx = z5.mx.max(r.mx); z5.np += r.np;
            }
        }
        o[NC..NC + NT].copy_from_slice(&[z0.n, z0.w, z0.r1, z0.r10, z0.mx, z0.np, z5.n, z5.w, z5.r1, z5.r10, z5.mx, z5.np]);
        o[NC + NT..NF2 - 1].copy_from_slice(&x[NC..]);
        o[NF2 - 1] = self.w.get(named.holder).tn;
    }
}

/// one holder with the second score's answer
#[derive(Clone, Copy, Debug)]
pub struct Scored { pub mint: Pk, pub slot: u32, pub rank: u8, pub holder: u64, pub holder_pk: Pk, /// the chance to be filled, the money of a filled try (SOL)
    pub p: f32, pub money: f32, /// xxh3 of the 156 inputs' bytes: what the check script compares with the study's row
    pub hash: u64, pub broken: bool }
/// THE SCORES OF A SLOT: every holder the core named at the end of the slot just closed. `p` / `money`: the outputs' numbers in the model file. The money is worked out
/// only where the chance leaves it a meaning (`p_min`: under it the failed tries' fee alone is more than any buy pays)
pub fn score(two: &Two, c: &Core, named: &[Named], x: &[[f32; NF]], m: &model::Model2, p: usize, money: usize, p_min: f32, out: &mut Vec<Scored>) {
    let (mut r, mut b) = ([0f32; NF2], [0u8; NF2]);
    for (n, x) in named.iter().zip(x) {
        two.row(c, n, x, &mut r);
        m.bins(&r, &mut b);
        let q = m.outs[p].eval(&b);
        let v = if q > p_min { m.outs[money].eval(&b) } else { 0.0 };
        out.push(Scored { mint: n.mint, slot: n.slot, rank: n.rank, holder: n.holder, holder_pk: n.holder_pk, p: q, money: v, hash: row_hash(&r), broken: n.broken });
    }
}
pub fn row_hash(r: &[f32; NF2]) -> u64 { let mut b = [0u8; NF2 * 4]; for (o, v) in b.chunks_exact_mut(4).zip(r) { o.copy_from_slice(&v.to_le_bytes()); } xxhash_rust::xxh3::xxh3_64(&b) }

/// did the coin fall >= 8 % under its last price before slot `s` (by a trade not ours)? Then: how often a 0.49 buy at our measured places behind the
/// first trade >= 12 % down still finds it so (0: never that deep), and what it pays, sold after 1 slot and after 10. The C++'s `Ev`: F[1], V[1][0][0], V[1][3][0]
fn fall_value(a: &[Tx], s: u32, h4: &[[f64; NQ]; 3]) -> Option<(f32, f32, f32)> {
    let p = a.partition_point(|x| x.s < s);
    let mut e = p;
    while e < a.len() && a[e].s == s { e += 1; }
    if e == p || p == 0 { return None; }
    let rf = a[p - 1].va;
    let at = |d: f64| (p..e).find(|&z| a[z].va <= rf * (1.0f64 - d).sqrt() && !a[z].own);
    at(0.08)?;
    let Some(d) = at(0.12) else { return Some((0.0, 0.0, 0.0)) };
    let cl = if a[d].fee > 400_000 { 2 } else if a[d].fee > 80_000 { 1 } else { 0 };
    let (mut cur, mut v) = (d, a[d].va);
    let (mut f, mut y1, mut y10) = (0f32, 0f32, 0f32);
    for q in 0..NQ {
        let (sl, iq) = if QQ[q] >= 0 { (s, a[d].i + QQ[q] as u32) } else { (s + 1, (-QQ[q]) as u32) };
        let (mut e, mut vv) = (cur, v);
        while e + 1 < a.len() && (a[e + 1].s < sl || (a[e + 1].s == sl && a[e + 1].i <= iq)) {
            e += 1;
            if a[e].own { continue; }
            if a[e].ds > 0.0 { vv += a[e].ds; } else if a[e].dt > 0.0 { vv = KC / (KC / vv + a[e].dt); }
        }
        if QQ[q] >= 0 && QQ[q] < 350 { cur = e; v = vv; }
        if vv > rf * (1.0f64 - 0.12).sqrt() * (1.0 + 1e-9) { continue; }
        let g = walk(a, e, vv, sl, iq);
        let wq = h4[cl][q];
        addf(&mut f, wq); addf(&mut y1, wq * g[0]); addf(&mut y10, wq * g[1]);
    }
    Some((f, y1, y10))
}

#[cfg(test)]
#[path = "seller2_tests.rs"]
mod tests;
