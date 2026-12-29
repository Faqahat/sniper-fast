// =====================================================================================================================
// dip115 MARKHOR 2 (mk2), THE POOLS PART: the model file, the choice, the price of a pick and the book. What a pool and a holder are: markhor_pools.rs. Pure: no clock, no file, no send.
// THE BOOK'S LINES (LINES). The main one is ONE NAME A TRY: the guard on the chain can hold one holder's balance against a bound in one try, so the tries take the pick's two names in turn (the coordinator's word,
// 29 Dec: the rule's buy waits for a sale of EITHER of the two, so both have to be asked). Beside it: 0.5 SOL; twice as far behind the opening; the tries that really leave; the study's own count (any of the two
// names, in every try); a chain that asks nobody (the price limit alone); always the first name. MODELLED, all of them.
// =====================================================================================================================
use crate::buyers;
use crate::markhor::{draw, Places, KNOWN, PATS};
use crate::markhor_pools::{hold, names, Core, Ev, Row, Slots, NX, QUIET2};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

/// the rule
pub const BAR: f32 = 0.010;
pub const LIMIT: f64 = 0.10;
pub const SIZE: f64 = 1.5;
pub const HALF: f64 = 0.5;
pub const NAMES: usize = 2;
pub const NPOS: usize = 4;
pub const NEED: f64 = 0.9;
const LEAST: f64 = 7.5e-5;
/// a trip there and back, SOL
pub const COST: f64 = 0.0029;
const GATE: f64 = 0.0005;

// ---------------------------------------------------------------------------------------------------------------- the model
#[derive(Clone, Copy, Debug)]
struct Gn { f: u16, th: f32, l: u32, r: u32, leaf: bool, v: f32 }
#[derive(Clone, Copy, Debug)]
struct Nd { f: i16, b: u8, l: u16, r: u16, v: f32 }
/// a forest on bins (gbx.cpp `gpred`): the leaves' sum in 32 bits, the base on top
#[derive(Clone, Debug)]
struct Forest { base: f32, k: usize, n: Vec<Nd> }
impl Forest {
    fn raw(&self, x: &[u8; NX]) -> f32 { let mut o = 0f32; for t in self.n.chunks_exact(self.k) { let mut q = 0usize; loop { let n = &t[q]; if n.f < 0 { o += n.v; break; } q = if x[n.f as usize] <= n.b { n.l } else { n.r } as usize; } } self.base + o }
    fn chance(&self, x: &[u8; NX]) -> f32 { 1.0 / (1.0 + (-self.raw(x)).exp()) }
}
/// what p1 says of a holder: the chance that he sells, the money of a buy behind it, the share of the try-sets that fill
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Say { pub p: f32, pub v: f32, pub f: f32 }
impl Say { pub fn w(&self) -> f32 { self.p * (self.v - BAR * self.f) } }
/// THE MODEL FILE: b"MK2Q\1\0\0\0", the JSON head, the inputs' edges, the gate, twelve forests (kit: mk2p_export.py)
#[derive(Clone, Debug)]
pub struct Model { pub name: String, pub sha256: String, pub slot: u32, pub head: serde_json::Value, e: Vec<Vec<f32>>, gb: f64, gr: Vec<u32>, gn: Vec<Gn>, m: Vec<Forest> }
pub const PARTS: [&str; 3] = ["chance", "money", "share"];
impl Model {
    pub const MAGIC: [u8; 8] = *b"MK2Q\x01\0\0\0";
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Model, String> {
        let (h, mut b, sha256) = buyers::head(b, &Self::MAGIC, want)?; let got: Vec<&str> = h["inputs"].as_array().map(|v| v.iter().map(|x| x.as_str().unwrap_or("?")).collect()).unwrap_or_default();
        if got != names() { return Err(format!("{} inputs, not this engine's {NX} in their order", got.len())); }
        let mut take = |n: usize| -> Result<&[u8], String> { let (x, y) = b.split_at_checked(n).ok_or("the file ends too early")?; b = y; Ok(x) }; let fl = |x: &[u8]| -> Vec<f32> { x.chunks_exact(4).map(|x| f32::from_le_bytes(x.try_into().unwrap())).collect() }; let i4 = |x: &[u8]| i32::from_le_bytes(x[..4].try_into().unwrap());
        let ne: Vec<usize> = h["edges"].as_array().map(|v| v.iter().map(|x| x.as_u64().unwrap_or(999) as usize).collect()).unwrap_or_default(); if ne.len() != NX || ne.iter().any(|n| *n > 254) { return Err("edges".into()); }
        let mut e = Vec::new(); for (i, n) in ne.iter().enumerate() { let v = fl(take(4 * n)?); if v.iter().any(|x| x.is_nan()) || v.windows(2).any(|w| w[0] >= w[1]) { return Err(format!("input {i}: its edges do not rise")); } e.push(v); }
        let g = take(16)?; let gb = f64::from_le_bytes(g[..8].try_into().unwrap()); let (nt, nn) = (i4(&g[8..]), i4(&g[12..])); if !gb.is_finite() || !(1..=20_000).contains(&nt) || !(nt..=2_000_000).contains(&nn) { return Err("the gate's head".into()); } let nn = nn as usize;
        let gr: Vec<u32> = take(4 * nt as usize)?.chunks_exact(4).map(|x| i4(x) as u32).collect(); let mut gn = Vec::new();
        for (i, x) in take(24 * nn)?.chunks_exact(24).enumerate() { let n = Gn { f: i4(x) as u16, th: f32::from_le_bytes(x[4..8].try_into().unwrap()), l: i4(&x[8..]) as u32, r: i4(&x[12..]) as u32, leaf: x[17] != 0, v: f32::from_le_bytes(x[20..24].try_into().unwrap()) };
            if n.leaf { if !n.v.is_finite() { return Err("the gate: a leaf without a number".into()); } } else if i4(x) < 0 || i4(x) as usize >= NX || n.l as usize >= nn || n.r as usize >= nn || n.l as usize <= i || n.r as usize <= i || x[16] != 1 || n.th.is_nan() { return Err(format!("the gate: node {i}")); } gn.push(n); }
        if gr.iter().any(|r| *r as usize >= nn) { return Err("the gate's roots".into()); }
        let fs = h["forests"].as_array().filter(|v| v.len() == 12).ok_or("not twelve forests")?; let mut m = Vec::new();
        for (i, x) in fs.iter().enumerate() {
            let (t, k) = (x["trees"].as_u64().unwrap_or(0) as usize, x["nodes"].as_u64().unwrap_or(0) as usize); let base = x["base"].as_u64().map(|b| f32::from_bits(b as u32)).filter(|b| b.is_finite()).ok_or("a forest without a base")?; let want = format!("{} {}", PARTS[i / 4], i % 4);
            if x["name"] != want.as_str() || t == 0 || t > 20_000 || k == 0 || k > 4096 { return Err(format!("forest {i} is not \"{want}\"")); }
            let c = t * k; let a = take(11 * c)?; let i2 = |o: usize, q: usize| i16::from_le_bytes([a[o + 2 * q], a[o + 2 * q + 1]]); let mut n = Vec::with_capacity(c);
            for q in 0..c { let at = (q % k) as i16; let y = Nd { f: i2(0, q), b: a[6 * c + q], l: i2(2 * c, q) as u16, r: i2(4 * c, q) as u16, v: f32::from_le_bytes(a[7 * c + 4 * q..7 * c + 4 * q + 4].try_into().unwrap()) };
                if y.f >= 0 && (y.f as usize >= NX || y.l as usize >= k || y.r as usize >= k || y.l as i16 <= at || y.r as i16 <= at) || !y.v.is_finite() { return Err(format!("{want}: tree {} node {at}", q / k)); } n.push(y); }
            m.push(Forest { base, k, n });
        }
        if !b.is_empty() { return Err(format!("{} bytes left over", b.len())); } let slot = h["slot"].as_u64().unwrap_or(0) as u32; if slot == 0 { return Err("its head does not say its last slot".into()); }
        Ok(Model { name: h["name"].as_str().unwrap_or("?").into(), sha256, slot, e, gb, gr, gn, m, head: h })
    }
    pub fn trees(&self) -> usize { self.gr.len() + self.m.iter().map(|f| f.n.len() / f.k).sum::<usize>() }
    /// the gate's word on a holder: his chance (kept over 0.0005)
    pub fn gate(&self, x: &[f32; NX]) -> f64 { let mut s = self.gb; for r in &self.gr { let mut k = *r as usize; loop { let n = &self.gn[k]; if n.leaf { s += n.v as f64; break; } let v = x[n.f as usize]; k = if v.is_nan() || v <= n.th { n.l } else { n.r } as usize; } } 1.0 / (1.0 + (-s).exp()) }
    pub fn keeps(&self, x: &[f32; NX]) -> bool { self.gate(x) > GATE }
    pub fn bins(&self, x: &[f32]) -> [u8; NX] { let mut b = [0u8; NX]; for (i, b) in b.iter_mut().enumerate() { *b = if x[i].is_nan() { 0 } else { (self.e[i].partition_point(|e| *e < x[i]) + 1) as u8 }; } b }
    pub fn say(&self, b: &[u8; NX]) -> Say { let mean = |k: usize, f: &dyn Fn(&Forest) -> f32| { let mut s = 0f32; for m in &self.m[4 * k..4 * k + 4] { s += f(m); } s / 4.0 }; Say { p: mean(0, &|m| m.chance(b)), v: mean(1, &|m| m.raw(b)), f: mean(2, &|m| m.raw(b)).clamp(0.01, 1.0) } }
}

// ---------------------------------------------------------------------------------------------------------------- the choice
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Name { pub h: u64, /// his tokens as the study has them (a 32-bit number)
    pub bal: f64, pub say: Say, pub w: f32, pub rk: u8 }
/// ONE PICK: the tries of slot `s` wait for a sale of one of the names
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pick { pub p: u32, pub m8: u64, pub s: u32, pub n: [Name; NAMES], /// chance x money - bar, both names; the money of a buy
    pub e: f64, pub value: f64, pub age: u32, pub px: f64, pub yy: f64, pub lead: u8, /// everything of the pool was seen
    pub ok: bool, pub late: bool }
/// a slot's rows (`x`: their numbers) -> its picks, by pool. `each`: every row with what the model says (the tape tool)
pub fn picks(m: &Model, core: &Core, rows: &[Row], x: &[f32], lead: u8, late: bool, each: &mut dyn FnMut(&Row, &[u8; NX], &Say)) -> Vec<Pick> {
    let mut o: Vec<Pick> = Vec::new(); let mut all: Vec<(u32, Row, Say)> = Vec::new();
    for (r, x) in rows.iter().zip(x.chunks_exact(NX)) { let b = m.bins(x); let s = m.say(&b); each(r, &b, &s); if s.w() > 0.0 { all.push((r.p, *r, s)); } }
    all.sort_by(|a, b| a.0.cmp(&b.0).then(b.2.w().total_cmp(&a.2.w()))); let mut z = 0;
    while z < all.len() {
        let mut k = z; while k < all.len() && all[k].0 == all[z].0 { k += 1; } let g = &all[z..k.min(z + NAMES)]; z = k; let r = g[0].1; let e: f64 = g.iter().map(|x| x.2.w() as f64).sum(); if !(e > LEAST) { continue; }
        let mut p = Pick { p: r.p, m8: core.mint8(r.p), s: r.s, e, age: r.age, px: r.px, yy: r.yy, lead, ok: r.ok, late, ..Default::default() }; for (n, x) in p.n.iter_mut().zip(g) { *n = Name { h: x.1.h, bal: x.1.sh as f64 * 1e15, say: x.2, w: x.2.w(), rk: x.1.rk }; }
        let (a, b) = g.iter().fold((0f64, 0f64), |a, x| (a.0 + (x.2.p * x.2.v) as f64, a.1 + (x.2.p * x.2.f) as f64)); p.value = a / b.max(1e-9); o.push(p);
    }
    o
}

// ---------------------------------------------------------------------------------------------------------------- the price
/// who is asked by a try: one of the names (any), nobody (the price alone), the names in turn, the first name
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask { Any, Nobody, Turn, First }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line { pub name: &'static str, /// 0 all tries leave, 1 those that really leave
    pub set: usize, pub size: f64, pub far: f64, pub ask: Ask }
pub const LINES: [Line; 9] = [
    Line { name: "one_name_a_try", set: 0, size: SIZE, far: 1.0, ask: Ask::Turn }, Line { name: "half_sol", set: 0, size: HALF, far: 1.0, ask: Ask::Turn }, Line { name: "twice_as_far", set: 0, size: SIZE, far: 2.0, ask: Ask::Turn },
    Line { name: "half_sol_twice_as_far", set: 0, size: HALF, far: 2.0, ask: Ask::Turn }, Line { name: "tries_that_really_leave", set: 1, size: SIZE, far: 1.0, ask: Ask::Turn }, Line { name: "half_sol_really_leave", set: 1, size: HALF, far: 1.0, ask: Ask::Turn },
    Line { name: "study_two_names", set: 0, size: SIZE, far: 1.0, ask: Ask::Any }, Line { name: "price_limit_alone", set: 0, size: SIZE, far: 1.0, ask: Ask::Nobody }, Line { name: "always_the_first_name", set: 0, size: SIZE, far: 1.0, ask: Ask::First }];
/// the study's own line (tools/mk2p_par.py holds it against the study)
pub const STUDY: usize = 6;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State { pub plain: f32, pub cautious: f32, pub exit: u32, /// a name had sold when it bought
    pub sold: bool }
/// what no replay of the study says of a pick: where his sale stood, the first try of others behind it, is the price still under the limit so many places later
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen { pub sale: Option<(u32, u32)>, pub who: u8, /// the check of the rule opened at this place of slot s
    pub open: Option<u32>, pub next_try: Option<u32>, pub tries: u32, pub under: [Option<bool>; 3] }
pub const BEHIND: [u32; 3] = [5, 20, 60];
#[derive(Clone, Debug, Default)]
pub struct Priced { /// the part of slot s-1 at which one of the names first sold 1 % (-1: none did)
    pub f1: f64, pub to: Vec<Vec<i32>>, pub st: Vec<State>, pub seen: Seen, pub known: bool }
impl Priced {
    pub fn at(&self, l: usize, z: usize) -> Option<&State> { self.to.get(l)?.get(z).filter(|x| **x >= 0).map(|x| &self.st[*x as usize]) }
    /// over the 240 patterns: the part that buys, a buy's money on both lines (the trip off)
    pub fn mean(&self, l: usize) -> [f64; 3] { let mut m = [0.0; 3]; for s in (0..PATS).filter_map(|z| self.at(l, z)) { m[0] += 1.0; m[1] += s.plain as f64 - COST; m[2] += s.cautious as f64 - COST; } let n = m[0].max(1.0); [m[0] / PATS as f64, m[1] / n, m[2] / n] }
}
/// slots behind s that must be over before a pick can be priced
pub const WAIT: u32 = 28;
/// THE PRICE of a pick (poolr.py `fireR`): `v` the pool's trades, `tried` the places of the others' tries of slot s, `id` a wallet's id by its number
pub fn price(v: &[Ev], k: &Pick, sl: &dyn Slots, pl: &Places, tried: &[u32], id: &dyn Fn(u32) -> u64) -> Priced {
    let mut r = Priced { f1: -1.0, to: vec![vec![-1; PATS]; LINES.len()], ..Default::default() }; let s = k.s; let r1 = v.partition_point(|e| e.s + 1 < s); if r1 == 0 { return r; } r.known = true;
    let lim = v[r1 - 1].px() * (1.0 - LIMIT); let a = v.partition_point(|e| e.s < s); let e2 = v.partition_point(|e| e.s <= s); let n1 = sl.txs(s - 1).max(1) as f64; let mut cum = [0f64; NAMES];
    // state q: behind the first q trades of slot s
    let mut ok = Vec::with_capacity(e2 - a + 1); let good = |cum: &[f64; NAMES], e: &Ev| -> [bool; 3] { let u = e.px() <= lim; let h = |x: usize| k.n[x].h != 0 && cum[x] >= NEED * k.n[x].bal; [u, u && h(0), u && h(1)] };
    for (q, e) in v[r1..e2].iter().enumerate().map(|(q, e)| (q + r1, e)) {
        if q == a { ok.push(good(&cum, &v[a - 1])); }
        for x in 0..NAMES { if k.n[x].h != 0 && id(e.g) == k.n[x].h {
            cum[x] += if e.buy { -(e.b as f64) } else { e.b as f64 }; if q < a && r.f1 < 0.0 && cum[x] >= 0.01 * k.n[x].bal { r.f1 = e.i as f64 / n1; }
            if r.seen.sale.is_none() && cum[x] >= NEED * k.n[x].bal { r.seen.sale = Some((e.s, e.i)); r.seen.who = x as u8; }
        } }
        if q >= a { ok.push(good(&cum, e)); }
    }
    if ok.is_empty() { ok.push(good(&cum, &v[a - 1])); }
    // ---- the notes for the sending part
    let any = |g: &[bool; 3]| g[1] || g[2]; r.seen.open = ok.iter().position(any).map(|q| if q == 0 { 0 } else { v[a + q - 1].i }); r.seen.tries = tried.len() as u32;
    if let Some((ss, i)) = r.seen.sale { if ss == s { r.seen.next_try = tried.iter().find(|x| **x > i).map(|x| x - i); for (o, d) in r.seen.under.iter_mut().zip(BEHIND) { let q = v[a..e2].partition_point(|e| e.i <= i + d); *o = Some(ok[q][0]); } } }
    if !ok.iter().any(|x| x[0]) { return r; }
    let lead = k.lead as usize; let n0 = sl.txs(s) as f64; let mut st: FxHashMap<(usize, u64), i32> = FxHashMap::default();
    for (li, l) in LINES.iter().enumerate() {
        let is = |g: &[bool; 3], y: usize| match l.ask { Ask::Any => g[1] || g[2], Ask::Nobody => g[0], Ask::First => g[1], Ask::Turn => if k.n[1].h != 0 && y % 2 == 1 { g[2] } else { g[1] } };
        let Some(op) = ok.iter().position(|g| match l.ask { Ask::Any | Ask::Turn => any(g), Ask::Nobody => g[0], Ask::First => g[1] }) else { continue }; let pos = if op == 0 { 0.0 } else { v[a + op - 1].i as f64 };
        for z in 0..PATS { for (y, f) in pl.of(l.set, lead, z).iter().enumerate() {
            let mut x = f * n0; if l.far != 1.0 && x > pos { x = pos + (x - pos) * l.far; if x > n0 { continue; } }
            let q = v[a..e2].partition_point(|e| e.i <= x as u32); if !is(&ok[q], y + z) { continue; }
            let i = *st.entry((q, l.size.to_bits())).or_insert_with(|| { let (p, e) = hold(v, a + q - 1, s, l.size * 1e9, false, QUIET2); let (c, _) = hold(v, a + q - 1, s, l.size * 1e9, true, QUIET2); r.st.push(State { plain: p as f32, cautious: c as f32, exit: e, sold: any(&ok[q]) }); r.st.len() as i32 - 1 });
            r.to[li][z] = i; break;
        } }
    }
    r
}

// ---------------------------------------------------------------------------------------------------------------- the book
/// one landing pattern's positions and money (poolbook.py `psim`)
#[derive(Clone, Debug, Default)]
struct Pos { ends: [u32; NPOS], busy: FxHashMap<u32, u32>, tried: u64, fills: u64, won: u64, stray: u64, fees: f64, plain: f64, cautious: f64, coins: FxHashMap<u64, (f64, f64)> }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Money { pub known: f64, pub tried: f64, pub fills: f64, pub won: f64, /// buys that found no sale of a name
    pub stray: f64, pub fees: f64, pub plain: f64, pub cautious: f64, pub n5: f64, pub c5: f64, pub low: f64, pub high: f64 }
/// EVERY LINE'S BOOK, for the three guesses of how early a sale in slot s-1 is seen, each `draws` times: 4 positions, one a pool
pub struct Books { draws: usize, l: Vec<Pos>, pub picks: u64 }
impl Books {
    pub fn new(draws: usize) -> Books { Books { draws, l: vec![Pos::default(); LINES.len() * 3 * draws], picks: 0 } }
    /// a priced pick, in the order of slot and pool. In how many draws of the rule (guess 0.6) it was bought
    pub fn add(&mut self, k: &Pick, p: &Priced, pl: &Places) -> usize {
        self.picks += 1; let mut n = 0;
        for (li, l) in LINES.iter().enumerate() { let fee = pl.fee(l.set, k.lead as usize); for (c, cut) in KNOWN.iter().enumerate() { for z in 0..self.draws {
            let b = &mut self.l[(li * 3 + c) * self.draws + z]; if b.busy.get(&k.p).is_some_and(|e| k.s <= *e) { continue; } let Some(f) = b.ends.iter().position(|e| *e < k.s) else { continue }; if p.f1 >= 0.0 && p.f1 < *cut { continue; }
            b.fees += fee; b.tried += 1; let Some(x) = p.at(li, draw(k.s, k.m8, z)) else { continue }; let (q, w) = (x.plain as f64 - COST, x.cautious as f64 - COST);
            b.fills += 1; b.won += (q > 0.0) as u64; b.stray += !x.sold as u64; b.plain += q; b.cautious += w; let e = b.coins.entry(k.m8).or_default(); e.0 += q; e.1 += w; b.ends[f] = x.exit; b.busy.insert(k.p, x.exit); if li == 0 && c == 1 { n += 1; }
        } } }
        n
    }
    pub fn money_at(&self, li: usize, c: usize) -> Money {
        let n = self.draws as f64; let mut m = Money { known: KNOWN[c], low: f64::MAX, high: f64::MIN, ..Default::default() };
        for x in &self.l[(li * 3 + c) * self.draws..][..self.draws] {
            let mut v: Vec<(f64, f64)> = x.coins.values().copied().collect(); v.sort_by(|a, b| b.0.total_cmp(&a.0)); v.truncate(5); let b = v.iter().fold((0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1)); let (p, c) = (x.plain - x.fees, x.cautious - x.fees);
            for (a, y) in [(&mut m.tried, x.tried as f64), (&mut m.fills, x.fills as f64), (&mut m.won, x.won as f64), (&mut m.stray, x.stray as f64), (&mut m.fees, x.fees), (&mut m.plain, p), (&mut m.cautious, c), (&mut m.n5, p - b.0), (&mut m.c5, c - b.1)] { *a += y / n; } m.low = m.low.min(c); m.high = m.high.max(c);
        }
        m
    }
    /// the worst of the three guesses by cautious money
    pub fn money(&self, li: usize) -> Money { (0..3).map(|k| self.money_at(li, k)).min_by(|a, b| a.cautious.total_cmp(&b.cautious)).unwrap() }
    pub fn forget(&mut self) { for l in &mut self.l { l.ends = [0; NPOS]; l.busy.clear(); } }
    pub fn trim(&mut self, s: u32) { for l in &mut self.l { l.busy.retain(|_, e| *e >= s); } }
}
#[derive(Clone, Debug)]
pub struct Told { pub pick: Pick, pub p: Priced, pub lost: Option<&'static str>, pub bought: usize }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub rows: u64, pub picks: u64, pub not_whole: u64, pub late: u64, pub lost: u64, pub priced: u64 }
/// THE DESK: a slot's picks in; once slot s + 28 is over their money. The engine's thread and the tape tool run this same code
pub struct Desk { pub b: Books, pub n: Cnt, wait: VecDeque<Pick> }
impl Desk {
    pub fn new(draws: usize) -> Desk { Desk { b: Books::new(draws), n: Cnt::default(), wait: VecDeque::new() } }
    pub fn put(&mut self, v: &[Pick]) { self.n.picks += v.len() as u64; self.wait.extend(v.iter().copied()); }
    pub fn done(&mut self, t: u32, core: &Core, sl: &dyn Slots, pl: &Places, strict: bool, out: &mut Vec<Told>) {
        out.clear();
        while self.wait.front().is_some_and(|p| p.s + WAIT <= t) {
            let k = self.wait.pop_front().unwrap(); let lost = if strict && !k.ok { self.n.not_whole += 1; Some("not all of the pool was seen") } else if k.late { self.n.late += 1; Some("late") } else { None };
            let p = price(core.trades(k.p), &k, sl, pl, &core.tried(k.p, k.s), &|g| core.w.key(g)); let lost = lost.or_else(|| (!p.known).then(|| { self.n.lost += 1; "not known any more" })); let bought = if lost.is_none() { self.n.priced += 1; self.b.add(&k, &p, pl) } else { 0 }; out.push(Told { pick: k, p, lost, bought });
        }
        if t % 4096 == 0 { self.b.trim(t.saturating_sub(100)); }
    }
    pub fn waiting(&self) -> usize { self.wait.len() }
    pub fn forget(&mut self) { self.b.forget(); self.n.lost += self.wait.len() as u64; self.wait.clear(); }
}

#[cfg(test)]
#[path = "markhor_poolbook_tests.rs"]
mod tests;
