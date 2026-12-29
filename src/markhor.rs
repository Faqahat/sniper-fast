// =====================================================================================================================
// dip115 MARKHOR 2 (mk2), THE CURVE PART, NOTES ONLY. The study is TENADAY (~/sniper-studies/sniper-tenaday-1228), frozen 29 Dec 12:04 AM PKT. This file is pure: what MARKHOR 2 would try, and what
// that would have made. Nothing in it, and nothing that calls it (bin/snipe_engine/ps120_mk2.rs), can send: there is no path from here to a lane, a lock or an offer.
// A MODEL OF ITS OWN: no score, pick, filter or average of SELLER, SELLER2, SELLER 3 or SWEEP comes in here and nothing goes from here to them. Shared are only the 156 FACTS of a (coin, holder), made
//   by this arm's own copy of the counters (seller.rs `Core`, seller2.rs `Two`; the study took the same text), and the readers of their start files.
//   THE LIST      the three largest holders of every young coin, at the end of slot t = s - 2, for landing slot s.
//   THE GATE      two small forests: chance p, money v; kept when p >= 2e-4 and p (v - 0.0023 + 0.008) >= 1.5e-5. Fixed: not taught again every day.
//   STEP 1        five models of its own (m0 m1 n0 n1 n2), each two forests: the chance that a try buys at four limits (5 8 10 15 %), the money of a buy there, normal and cautious. What kind of
//                 leader the slot has is not asked: every forest is run for all four kinds and averaged (0.41 0.30 0.22 0.07). Over the five: mean, and how far they are apart.
//   STEP 2        a straight line from the promises to the money of a buy at 5 limits (the fifth: 22 %) and 6 sizes, both lines, and a small correction of level and slope from the last days.
//   THE CHOICE    value U = 0.75 cautious + 0.25 normal of the sizes 0.49 0.75 1.0; bought when U - fee / chance > 0; the (limit, size) with the most chance x U - fee.
//   THE BOOK      one holder a coin, best first; two positions; a coin again 3 slots behind its sale; a holder or a launcher that cost 0.8 SOL is left alone; his sale seen in s-1 before 40 / 60 / 75 %
//                 of the slot = nothing is sent (three guesses; the worst is what is said).
//   THE MONEY     2 quiet slots, 25 at most; 100 SOL; 0.0023 SOL a trip; the failed tries' fee by the slot's kind of leader. Every number is MODELLED.
// All in the study's arithmetic (32-bit where numpy had 32-bit): tools/mk2_par.py compares.
// =====================================================================================================================
use crate::buyers;
use crate::seller::two::model::{arrays, Out};
use crate::seller::two::{input_names2, Two, NF2};
use crate::seller::{id8, Core, Named, Tx, KC};
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

pub const LIMITS: [f64; 5] = [0.05, 0.08, 0.10, 0.15, 0.22];
/// step 2 speaks of six sizes, three are bought
pub const SIZES6: [f64; 6] = [0.25, 0.49, 0.75, 1.0, 1.5, 2.0];
pub const BUY: [usize; 3] = [1, 2, 3];
pub const TAGS: [&str; 5] = ["m0", "m1", "n0", "n1", "n2"];
/// failed tries of a coin-slot, SOL, by kind of leader: BAM, Harmonic, Jito, the rest
pub const FEE: [f64; 4] = [8.148e-5, 8.148e-5, 3.9673e-5, 8.148e-5];
/// how often each kind leads
const KIND: [f64; 4] = [0.41, 0.30, 0.22, 0.07];
pub const COST: f64 = 0.0023;
const SHARE: f64 = 0.99;
const CW: f64 = 0.75;
pub const PATS: usize = 240;
pub const NPOS: usize = 2;
pub const GAP: i64 = 3;
/// SOL of settled buys at which a holder / a launcher is left alone; the money of a buy counts so many slots behind its sale
pub const CAP: f64 = -0.8;
const KNOW: i64 = 5;
const XI: u32 = 120;
const TOP: f64 = 100e9;
const FULL: f64 = 115e9;
const BUNDLE: u32 = 2;
const NE: usize = 253;

#[derive(Clone, Copy, Debug)]
struct Nd { f: u16, l: u16, r: u16, b: u8, leaf: u8 }
/// a forest whose leaves carry K numbers (mb.py): sum in f32, each step worked out in f64
#[derive(Clone, Debug)]
struct Many { name: String, logistic: bool, base: Vec<f32>, lr: f64, nodes: usize, leaves: usize, n: Vec<Nd>, v: Vec<f32> }
impl Many {
    fn read(j: &serde_json::Value, b: &mut &[u8]) -> Result<Many, String> {
        let name = j["name"].as_str().unwrap_or("?").to_string();
        let g = |k: &str, hi: u64| j[k].as_u64().filter(|x| *x > 0 && *x <= hi).map(|x| x as usize).ok_or(format!("{name}: {k}"));
        let (t, k, l, o) = (g("trees", 20_000)?, g("nodes", 1024)?, g("leaves", 1024)?, g("outputs", 16)?);
        let base: Vec<f32> = j["base"].as_array().map(|v| v.iter().filter_map(|x| x.as_u64()).map(|x| f32::from_bits(x as u32)).collect()).unwrap_or_default();
        let lr = j["lr"].as_f64().filter(|x| *x > 0.0 && *x <= 1.0).ok_or(format!("{name}: lr"))?;
        if base.len() != o || base.iter().any(|x| !x.is_finite()) { return Err(format!("{name}: base")); }
        let c = t * k; let need = c * 9 + t * l * o * 4;
        if b.len() < need { return Err(format!("{name}: the file ends too early")); }
        let (a, rest) = b.split_at(need); *b = rest;
        let i2 = |w: usize, i: usize| i16::from_le_bytes([a[2 * (w * c + i)], a[2 * (w * c + i) + 1]]);
        let mut n = Vec::with_capacity(c);
        for i in 0..c {
            let (f, x, y, z) = (i2(0, i), i2(1, i), i2(2, i), i2(3, i)); let at = i % k;
            if f < 0 { if z < 0 || z as usize >= l { return Err(format!("{name}: tree {} node {at}: leaf {z}", i / k)); } n.push(Nd { f: 0, l: z as u16, r: 0, b: 0, leaf: 1 }); }
            else { if f as usize > NF2 || x as usize >= k || y as usize >= k || x as usize <= at || y as usize <= at { return Err(format!("{name}: tree {} node {at}: bad split", i / k)); } n.push(Nd { f: f as u16, l: x as u16, r: y as u16, b: a[8 * c + i], leaf: 0 }); }
        }
        let v: Vec<f32> = a[9 * c..].chunks_exact(4).map(|x| f32::from_le_bytes(x.try_into().unwrap())).collect();
        if v.iter().any(|x| !x.is_finite()) { return Err(format!("{name}: a leaf without a number")); }
        Ok(Many { name, logistic: j["logistic"] == true, base, lr, nodes: k, leaves: l, n, v })
    }
    fn trees(&self) -> usize { self.n.len() / self.nodes }
    /// `x`: the 156 bins, then the kind of leader
    fn eval<const K: usize>(&self, x: &[u8; NF2 + 1]) -> [f32; K] {
        let mut o: [f32; K] = self.base[..].try_into().unwrap();
        for (t, q) in self.n.chunks_exact(self.nodes).enumerate() {
            let mut i = 0usize; loop { let n = &q[i]; if n.leaf != 0 { i = n.l as usize; break; } i = if x[n.f as usize] <= n.b { n.l } else { n.r } as usize; }
            for (o, v) in o.iter_mut().zip(&self.v[(t * self.leaves + i) * K..]) { *o = (*o as f64 + self.lr * *v as f64) as f32; }
        }
        if self.logistic { for o in &mut o { *o = 1.0 / (1.0 + (-*o).exp()); } }
        o
    }
}

/// THE MODEL FILE: b"MK2M\1\0\0\0", the JSON head, the bin edges, the gate's two forests, the five models' ten, step 2 (tools / kit: mk2_export.py)
#[derive(Clone, Debug)]
pub struct Model { pub name: String, pub sha256: String, pub slot: u32, pub head: serde_json::Value, e: Vec<f32>, gate: [Out; 2], m: Vec<[Many; 2]>, c: Vec<[f64; 12]>, a: [[f64; 12]; 2] }
/// what step 1 says of a holder: chance and money (normal, cautious) at the four limits, the spread of the money over the five models
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Say { pub gate: (f32, f32), pub p: [f32; 4], pub v: [f32; 8], pub sd: [f32; 8] }
/// what step 2 asks besides
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts { /// SOL in the curve at the end of s-2 (0: his bag is not known), the fall his whole bag makes, the coin's age, his place among the holders
    pub v0: f64, pub xd: f32, pub age: f32, pub rank: u8 }
/// money of a buy after the trip's cost: [limit][size of `SIZES6`][normal, cautious]
pub type Q = [[[f32; 2]; 6]; 5];
/// the choice: `e` the expected money of a try after its fee (the book's order), `u` the value of a buy, `p` its chance; indexes into LIMITS and SIZES6
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Choice { pub e: f64, pub u: f32, pub p: f32, pub lim: u8, pub size: u8, pub q: [f32; 2] }
impl Model {
    pub const MAGIC: [u8; 8] = *b"MK2M\x01\0\0\0";
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Model, String> {
        let (h, mut b, sha256) = buyers::head(b, &Self::MAGIC, want)?;
        let names: Vec<&str> = h["inputs"].as_array().map(|v| v.iter().map(|x| x.as_str().unwrap_or("?")).collect()).unwrap_or_default();
        if names != input_names2() { return Err(format!("{} inputs, not this engine's {NF2} in their order", names.len())); }
        if h["edges"] != NE { return Err("edges".into()); }
        let mut take = |n: usize| -> Result<&[u8], String> { let (x, y) = b.split_at_checked(n).ok_or("the file ends too early")?; b = y; Ok(x) };
        let e: Vec<f32> = take(NF2 * NE * 4)?.chunks_exact(4).map(|x| f32::from_le_bytes(x.try_into().unwrap())).collect();
        for (i, c) in e.chunks_exact(NE).enumerate() { if c.iter().any(|x| x.is_nan()) || c.windows(2).any(|w| w[0] > w[1]) { return Err(format!("input {i}: its edges do not rise")); } }
        let g = h["gate"].as_array().filter(|v| v.len() == 2).ok_or("no gate")?; let mut gate = Vec::new();
        for (x, name) in g.iter().zip(["chance", "money"]) {
            let (t, k) = (x["trees"].as_u64().unwrap_or(0) as usize, x["nodes"].as_u64().unwrap_or(0) as usize); if x["name"] != name || t == 0 || k == 0 || t > 20_000 || k > 1024 || x["logistic"] != (name == "chance") { return Err(format!("the gate's {name}")); }
            gate.push(arrays(take(t * k * 11)?, name, name == "chance", f32::from_bits(x["base"].as_u64().ok_or("the gate's base")? as u32), t, k, NF2)?);
        }
        let j = h["models"].as_array().filter(|v| v.len() == 10).ok_or("not five models")?; let mut m = Vec::new();
        for (i, t) in TAGS.iter().enumerate() {
            let (p, v) = (Many::read(&j[2 * i], &mut b)?, Many::read(&j[2 * i + 1], &mut b)?);
            if p.name != format!("{t} chance") || !p.logistic || p.base.len() != 4 || v.name != format!("{t} money") || v.logistic || v.base.len() != 8 { return Err(format!("model {t}: {} / {}", p.name, v.name)); }
            m.push([p, v]);
        }
        let d: Vec<f64> = b.chunks_exact(8).map(|x| f64::from_le_bytes(x.try_into().unwrap())).collect(); if b.len() != 8 * 18 * 12 || d.iter().any(|x| !x.is_finite()) { return Err(format!("step 2: {} bytes", b.len())); }
        let mut r = d.chunks_exact(12).map(|x| -> [f64; 12] { x.try_into().unwrap() }); let c: Vec<[f64; 12]> = r.by_ref().take(16).collect(); let a = [r.next().unwrap(), r.next().unwrap()];
        let slot = h["slot"].as_u64().unwrap_or(0) as u32; if slot == 0 { return Err("its head does not say its last slot".into()); }
        Ok(Model { name: h["name"].as_str().unwrap_or("?").into(), sha256, slot, e, gate: gate.try_into().unwrap(), m, c, a, head: h })
    }
    pub fn trees(&self) -> usize { self.gate.iter().map(|g| g.trees).sum::<usize>() + self.m.iter().flatten().map(|f| f.trees()).sum::<usize>() }
    pub fn bytes(&self) -> usize { self.e.len() * 4 + self.gate.iter().map(|g| g.trees * g.nodes * 12).sum::<usize>() + self.m.iter().flatten().map(|f| f.n.len() * std::mem::size_of::<Nd>() + f.v.len() * 4).sum::<usize>() }
    pub fn bins(&self, x: &[f32; NF2]) -> [u8; NF2 + 1] { let mut b = [0u8; NF2 + 1]; for (i, (b, x)) in b.iter_mut().zip(x).enumerate() { *b = if x.is_finite() { self.e[i * NE..(i + 1) * NE].partition_point(|e| e < x) as u8 } else { 255 }; } b }
    /// step 1; None: the gate leaves him out
    pub fn say(&self, x: &[f32; NF2]) -> Option<Say> { self.say_bins(&mut self.bins(x)) }
    pub fn say_bins(&self, b: &mut [u8; NF2 + 1]) -> Option<Say> {
        let gp = self.gate[0].eval(&b[..NF2]); if gp < 2e-4 { return None; }
        let gv = self.gate[1].eval(&b[..NF2]); let gw = gp * (gv - 0.0023 + 0.008); if gw < 1.5e-5 { return None; }
        let (mut ps, mut vs) = ([[0f32; 4]; 5], [[0f32; 8]; 5]);
        for (k, [mp, mv]) in self.m.iter().enumerate() {
            let (mut sp, mut sv) = ([0f64; 4], [0f64; 8]);
            for (j, w) in KIND.iter().enumerate() {
                b[NF2] = j as u8; let (p, v): ([f32; 4], [f32; 8]) = (mp.eval(b), mv.eval(b));
                for i in 0..4 { sp[i] += w * p[i] as f64; } for i in 0..8 { sv[i] += w * p[i / 2] as f64 * v[i] as f64; }
            }
            for i in 0..4 { ps[k][i] = sp[i] as f32; } for i in 0..8 { vs[k][i] = (sv[i] / sp[i / 2].max(1e-9)) as f32; }
        }
        let mean = |i: usize, f: &dyn Fn(usize, usize) -> f32| { let mut s = f(0, i); for k in 1..5 { s += f(k, i); } s / 5.0 };
        let mut o = Say { gate: (gp, gv), ..Default::default() };
        for i in 0..4 { o.p[i] = mean(i, &|k, i| ps[k][i]); }
        for i in 0..8 { let m = mean(i, &|k, i| vs[k][i]); o.v[i] = m; let d = |k: usize| { let d = vs[k][i] - m; d * d }; let mut s = d(0); for k in 1..5 { s += d(k); } o.sd[i] = (s / 5.0).sqrt(); }
        Some(o)
    }
    /// step 2 (cal2.py `feats`, `apply`)
    pub fn step2(&self, s: &Say, f: &Facts) -> Q {
        let c0 = COST as f32; let at = |x: &[f32; 8], i: usize, l: usize| x[if i < 4 { 2 * i } else { 6 } + l];
        let pc: [f32; 5] = std::array::from_fn(|i| at(&s.v, i, 1) - c0); let pn: [f32; 5] = std::array::from_fn(|i| at(&s.v, i, 0) - c0); let p = five(&s.p);
        let mut m = pc[0]; for x in &pc[1..] { m += x; } m /= 5.0;
        let d = 50.0 / f.v0.max(20.0) - 1.0; let xd = (if f.xd.is_nan() { 0.0 } else { f.xd }).min(0.6); let mut q: Q = Default::default();
        for i in 0..5 {
            let mut x = [0f32; 16];
            x[0] = 1.0; x[1] = pc[i] * 20.0; x[2] = (pn[i] - pc[i]) * 20.0; x[3] = (m - pc[i]) * 20.0; x[4] = at(&s.sd, i, 1) * 100.0; x[5] = d as f32; x[6] = (d * pc[i] as f64 * 20.0) as f32;
            x[7] = p[i].max(1e-5).ln() / 3.0 + 1.0; x[8] = xd; x[9] = (f.rank == 0) as u8 as f32; x[10] = ((f.age.max(0.0).ln_1p() / 4.0) as f64 - 1.0) as f32; if i > 0 { x[10 + i] = 1.0; } x[15] = (pc[i] - 0.02).max(0.0) * 20.0;
            for z in 0..12 { let mut y = 0f64; for k in 0..16 { y += x[k] as f64 * self.c[k][z]; } y = y + self.a[0][z] + self.a[1][z] * (y - 0.01); q[i][z / 2][z % 2] = (y * (SIZES6[z / 2] / 0.49)) as f32; }
        }
        q
    }
    /// pol3.py `choose`. `lead`: the kind that leads slot s
    pub fn choose(p: &[f32; 4], q: &Q, lead: u8) -> Option<Choice> {
        let (p, fee) = (five(p), FEE[lead.min(3) as usize]); let mut best: Option<Choice> = None;
        for i in 0..5 { for z in BUY {
            let [n, c] = q[i][z]; let u = CW as f32 * c + (1.0 - CW) as f32 * n;
            if !(u as f64 - fee / p[i].max(1e-6) as f64 > 0.0) { continue; }
            let e = (p[i] * u) as f64 - fee; if e > best.map_or(0.0, |b| b.e) { best = Some(Choice { e, u, p: p[i], lim: i as u8, size: z as u8, q: [n, c] }); }
        } }
        best
    }
    /// the study keeps a holder for step 2 only when one of the four limits promises more than - 0.01 a buy after the fee (mkbase.py)
    pub fn worth_a_look(s: &Say, lead: u8) -> bool { let fee = FEE[lead.min(3) as usize]; (0..4).any(|i| (s.v[2 * i].max(s.v[2 * i + 1]) - COST as f32) as f64 - fee / s.p[i].max(1e-6) as f64 > -0.01) }
    pub fn judge(&self, s: &Say, f: &Facts, lead: u8) -> Option<Choice> { if Self::worth_a_look(s, lead) { Self::choose(&s.p, &self.step2(s, f), lead) } else { None } }
}
fn five(p: &[f32; 4]) -> [f32; 5] { [p[0], p[1], p[2], p[3], p[3] * 0.6] }

/// THE PLACES: set 0 "all" (every try leaves: the study), 1 "left" (the part of them that left in dip114's dry run of 13 tries), by kind of leader: tools/mk2_places.py
pub struct Places { pub sha256: String, pub head: serde_json::Value, pub left: [f64; 4], p: Vec<(Vec<f64>, Vec<u32>)> }
pub const SETS: [&str; 2] = ["all", "left"];
impl Places {
    pub fn from_bytes(b: &[u8]) -> Result<Places, String> {
        let (head, b, sha256) = buyers::head(b, b"MK2P\x01\0\0\0", None)?; if head["patterns"] != PATS { return Err("patterns".into()); }
        let left: Vec<f64> = head["left"].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).filter(|x| *x > 0.0 && *x <= 1.0).collect()).unwrap_or_default(); let left = left.try_into().map_err(|_| "no part that leaves")?;
        let (mut p, mut k) = (Vec::new(), 0);
        for _ in 0..8 {
            let c = b.get(k..k + PATS).ok_or("cut short")?; k += PATS; let m: usize = c.iter().map(|x| *x as usize).sum(); let f: Vec<f64> = b.get(k..k + 8 * m).ok_or("cut short")?.chunks_exact(8).map(|x| f64::from_le_bytes(x.try_into().unwrap())).collect(); k += 8 * m;
            if f.iter().any(|x| !(0.0..=1.0).contains(x)) { return Err("a place outside the block".into()); }
            let mut e = 0; p.push((f, c.iter().map(|x| { e += *x as u32; e }).collect()));
        }
        if k != b.len() { return Err("bytes left over".into()); } Ok(Places { sha256, head, left, p })
    }
    pub fn embedded() -> &'static Places { static P: std::sync::OnceLock<Places> = std::sync::OnceLock::new(); P.get_or_init(|| Places::from_bytes(include_bytes!("mk2_tables/places.bin")).expect("mk2_tables/places.bin")) }
    pub fn of(&self, set: usize, lead: usize, z: usize) -> &[f64] { let (f, e) = &self.p[set * 4 + lead.min(3)]; &f[if z == 0 { 0 } else { e[z - 1] as usize }..e[z] as usize] }
    pub fn fee(&self, set: usize, lead: usize) -> f64 { FEE[lead.min(3)] * if set == 1 { self.left[lead.min(3)] } else { 1.0 } }
}

/// what a buy at one state of the coin makes, before the trip's cost; the slot it is sold in
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State { pub plain: f32, pub cautious: f32, pub exit: u32 }
/// `f1`: the part of slot s-1 at which he sold in it (-1: he did not); `to`: per set and pattern the state the first good try buys in (-1: none)
#[derive(Clone, Debug, Default)]
pub struct Priced { pub f1: f64, pub to: [Vec<i16>; 2], pub st: Vec<State> }
impl Priced {
    pub fn at(&self, set: usize, z: usize) -> Option<&State> { self.to[set].get(z).filter(|x| **x >= 0).map(|x| &self.st[*x as usize]) }
    /// `mean`, nothing when it was not priced
    pub fn mean_or(&self, set: usize) -> [f64; 3] { if self.to[set].is_empty() { [0.0; 3] } else { self.mean(set) } }
    /// over the 240 patterns: (part that buys, normal a buy, cautious a buy; the trip's cost off)
    pub fn mean(&self, set: usize) -> [f64; 3] { let mut m = [0.0; 3]; for s in (0..PATS).filter_map(|z| self.at(set, z)) { m[0] += 1.0; m[1] += s.plain as f64 - COST; m[2] += s.cautious as f64 - COST; } let n = m[0].max(1.0); [m[0] / PATS as f64, m[1] / n, m[2] / n] }
}
#[inline]
fn step(x: &Tx, v: f64) -> f64 { if x.own { v } else if x.ds > 0.0 { v + x.ds } else if x.dt > 0.0 { KC / (KC / v + x.dt) } else { v } }
/// sm.py `hold` with 2 quiet slots, 25 at most. `a`: the trades behind the buy
fn hold(a: &[Tx], v: f64, sl: u32, spend: f64, absorb: bool) -> (f64, u32) {
    let xin = spend / 1.0125; let v1 = v + xin; let q = KC / v - KC / v1; let (mut cur, mut bud) = (v1, if absorb { xin } else { 0.0 });
    let mut top = cur >= TOP; let mut xs = if top { sl + 1 } else { sl + 3 };
    for x in a {
        if x.s > xs || (x.s == xs && x.i >= XI) { break; }
        if x.va >= FULL || cur >= FULL { return (-spend / 1e9, x.s); }
        if x.own { continue; }
        if x.ds > 0.0 { let mut d = x.ds; if bud > 0.0 { let z = bud.min(d); bud -= z; d -= z; } cur += d; if !top && x.s != xs { xs = xs.max((x.s + 3).min(sl + 25)); } }
        else if x.dt > 0.0 { cur = KC / (KC / cur + x.dt); }
        if !top && x.va.max(cur) >= TOP { top = true; xs = (sl + 1).max(xs.min(x.s + 1)); }
    }
    if cur >= FULL { return (-spend / 1e9, xs); }
    (((cur - KC / (KC / cur + q)) * 0.9875 - spend) / 1e9, xs)
}
/// slots behind s that must be over before a coin-slot can be priced
pub const WAIT: u32 = 26;
/// the coin's SOL at the end of slot s-2 as step 2 wants it, from its trades: 0 when his bag by the trades is not above 0
pub fn v_then(all: &[Tx], g: u32, s: u32) -> (f64, f64) { let lo = all.partition_point(|x| x.s < s - 1); let mut bag = 0.0; for x in &all[..lo] { if x.g == g { bag -= x.dt; } } if lo == 0 || bag <= 0.0 { (0.0, 0.0) } else { (all[lo - 1].va, bag) } }
/// THE PRICE of a coin-slot (tn.py `scan`). `all`: the coin's trades, `g` the holder's number, `s` the landing slot, `ntx`: how many txs s-1 and s had
pub fn price(all: &[Tx], g: u32, s: u32, limit: f64, size: f64, lead: usize, ntx: [u32; 2], pl: &Places) -> Priced {
    let mut r = Priced { f1: -1.0, to: [vec![-1; PATS], vec![-1; PATS]], st: Vec::new() };
    let (v0, bag) = v_then(all, g, s); if bag <= 0.0 { return r; }
    let lo = all.partition_point(|x| x.s < s - 1);
    // (trades of one slot at most `BUNDLE` places behind each other are one bundle, at the first one's place: no try of ours lands between them)
    let mut a: Vec<Tx> = all[lo..all.partition_point(|x| x.s <= s + WAIT)].to_vec(); let i0: Vec<u32> = a.iter().map(|x| x.i).collect();
    for k in 1..a.len() { if a[k].s == a[k - 1].s && i0[k].saturating_sub(i0[k - 1]) <= BUNDLE { a[k].i = a[k - 1].i; } }
    let (b, e) = (a.partition_point(|x| x.s < s), a.partition_point(|x| x.s <= s));
    // state k: behind the first k trades from the start of s-1 on
    let (mut v, mut bal, mut rows) = (v0, bag, Vec::with_capacity(e + 1)); let good = |v: f64, bal: f64| { let q = v / v0; 1.0 - q * q >= limit - 2e-6 && bal / bag <= SHARE * (1.0 + 1e-9) }; rows.push((v, false));
    for (k, x) in a[..e].iter().enumerate() {
        v = step(x, v); if x.g == g { bal -= x.dt; if k < b && r.f1 < 0.0 && bal <= bag * 0.99 { r.f1 = i0[k] as f64 / ntx[0].max(1) as f64; } }
        rows.push((v, good(v, bal)));
    }
    if !rows[b..].iter().any(|x| x.1) { return r; }
    let mut st = vec![-1i16; e + 1];
    for set in 0..2 { for z in 0..PATS { for f in pl.of(set, lead, z) {
        let ix = (f * ntx[1] as f64) as u32; let k = b + a[b..e].partition_point(|x| x.i <= ix); if !rows[k].1 { continue; }
        // (the study's table holds one end for all sizes: the smallest one's, normal line)
        if st[k] < 0 { let w = |z: f64, m: bool| hold(&a[k..], rows[k].0, s, z * 1e9, m); st[k] = r.st.len() as i16; r.st.push(State { plain: w(size, false).0 as f32, cautious: w(size, true).0 as f32, exit: w(SIZES6[0], false).1 }); }
        r.to[set][z] = st[k]; break;
    } } }
    r
}

/// which of the 240 patterns draw `z` takes: by the slot and the coin, always the same
pub fn draw(s: u32, m8: u64, z: usize) -> usize {
    let mut x = (s as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ m8.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (z as u64 + 1).wrapping_mul(0x1656_67B1_9E37_79F9);
    x ^= x >> 29; x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9); x ^= x >> 32; (x % PATS as u64) as usize
}
/// a coin-slot MARKHOR 2 wants to try, priced
#[derive(Clone, Debug)]
pub struct Offer { pub s: u32, pub m8: u64, pub g8: u64, /// the wallet that made the coin (not known: the coin itself)
    pub la: u64, pub lead: u8, pub c: Choice, pub p: Priced }
/// a buy of one draw
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buy { pub at: usize, pub plain: f64, pub cautious: f64, pub exit: u32 }
/// from which part of slot s-1 on his sale in it would not be seen in time: three guesses
pub const KNOWN: [f64; 3] = [0.4, 0.6, 0.75];
/// one landing pattern's positions and money (c2.py `sim2`)
#[derive(Clone, Debug, Default)]
pub struct Line { pub tried: u64, pub fills: u64, pub won: u64, pub sol: f64, pub fees: f64, pub plain: f64, pub cautious: f64, busy: [(i64, u64, i64); NPOS], by: [FxHashMap<u64, f64>; 2], due: VecDeque<(i64, u64, u64, f64)>, coins: FxHashMap<u64, (f64, f64)> }
impl Line {
    fn slot(&mut self, sl: i64, q: &[Offer], cut: f64, set: usize, z: usize, pl: &Places, one: bool, out: &mut Vec<Buy>) {
        let mut free = self.busy.iter().filter(|b| b.0 < sl).count(); if one && free < NPOS { free = 0; }
        while self.due.front().is_some_and(|d| d.0 + KNOW < sl) { let d = self.due.pop_front().unwrap(); *self.by[0].entry(d.1).or_default() += d.3; *self.by[1].entry(d.2).or_default() += d.3; }
        let mut n = 0;
        for (at, o) in q.iter().enumerate() {
            if n >= free { break; }
            if [o.g8, o.la].iter().zip(&self.by).any(|(k, m)| m.get(k).is_some_and(|x| *x < CAP)) || self.busy.iter().any(|b| b.1 == o.m8 && b.2 != 0 && sl <= b.0 + GAP && b.2 < sl) { continue; }
            n += 1;
            // (his sale was seen before the tries left: nothing is sent; the place in the slot is gone)
            if o.p.f1 >= 0.0 && o.p.f1 < cut { continue; }
            self.fees += pl.fee(set, o.lead as usize); self.tried += 1;
            let Some(s) = o.p.at(set, draw(o.s, o.m8, z)) else { continue };
            let (p, c) = (s.plain as f64 - COST, s.cautious as f64 - COST);
            self.fills += 1; self.won += (p > 0.0) as u64; self.sol += SIZES6[o.c.size as usize]; self.plain += p; self.cautious += c; let e = self.coins.entry(o.m8).or_default(); e.0 += p; e.1 += c;
            self.due.push_back((s.exit as i64, o.g8, o.la, p));
            if let Some(b) = self.busy.iter_mut().find(|b| b.0 < sl) { *b = (s.exit as i64, o.m8, sl); }
            out.push(Buy { at, plain: p, cautious: c, exit: s.exit });
        }
    }
    fn best5(&self) -> (f64, f64) { let mut v: Vec<(f64, f64)> = self.coins.values().copied().collect(); v.sort_by(|a, b| b.0.total_cmp(&a.0)); v.truncate(5); (v.iter().map(|x| x.0).sum(), v.iter().map(|x| x.1).sum()) }
}
/// money of a book, the mean over its draws, fees off; `n5`, `c5`: without the five coins that made the most
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Money { pub known: f64, pub tried: f64, pub fills: f64, pub won: f64, pub sol: f64, pub fees: f64, pub plain: f64, pub cautious: f64, pub n5: f64, pub c5: f64, /// the worst and the best draw's cautious
    pub low: f64, pub high: f64 }
/// THE TWO BOOKS ("all", "left"), each for the three guesses, each `draws` times
pub struct Books { draws: usize, l: Vec<Line>, pub slots: u64, pub offers: u64, /// a question of the tape tool, never the engine's: nothing is tried while anything is held (the engine's one-position rule)
    pub one: bool }
impl Books {
    pub fn new(draws: usize) -> Books { Books { draws, l: vec![Line::default(); 6 * draws], slots: 0, offers: 0, one: false } }
    /// a slot's offers, one a coin (any order; they come back best first). Every buy of the draws at the guess 0.6, for the two sets
    pub fn slot(&mut self, sl: u32, q: &mut [Offer], pl: &Places) -> [Vec<Buy>; 2] {
        q.sort_by(|a, b| b.c.e.total_cmp(&a.c.e).then(a.m8.cmp(&b.m8))); self.slots += 1; self.offers += q.len() as u64; let mut r = [Vec::new(), Vec::new()]; let mut no = Vec::new();
        for set in 0..2 { for (k, cut) in KNOWN.iter().enumerate() { for z in 0..self.draws { no.clear(); self.l[(set * 3 + k) * self.draws + z].slot(sl as i64, q, *cut, set, z, pl, self.one, if k == 1 { &mut r[set] } else { &mut no }); } } }
        r
    }
    /// a hole in the stream: what is open is not known any more; the money made stays
    pub fn forget(&mut self) { for l in &mut self.l { l.busy = Default::default(); l.due.clear(); } }
    /// a new day's models: the holders and the launchers begin again (the study counts them tape by tape)
    pub fn new_day(&mut self) { for l in &mut self.l { l.by = Default::default(); l.due.clear(); } }
    pub fn line(&self, set: usize, k: usize, z: usize) -> &Line { &self.l[(set * 3 + k) * self.draws + z] }
    pub fn money_at(&self, set: usize, k: usize) -> Money {
        let n = self.draws as f64; let mut m = Money { known: KNOWN[k], low: f64::MAX, high: f64::MIN, ..Default::default() };
        for x in &self.l[(set * 3 + k) * self.draws..][..self.draws] {
            let b = x.best5(); let (p, c) = (x.plain - x.fees, x.cautious - x.fees);
            for (a, y) in [(&mut m.tried, x.tried as f64), (&mut m.fills, x.fills as f64), (&mut m.won, x.won as f64), (&mut m.sol, x.sol), (&mut m.fees, x.fees), (&mut m.plain, p), (&mut m.cautious, c), (&mut m.n5, p - b.0), (&mut m.c5, c - b.1)] { *a += y / n; }
            m.low = m.low.min(c); m.high = m.high.max(c);
        }
        m
    }
    /// the worst of the three guesses by cautious money
    pub fn money(&self, set: usize) -> Money { (0..3).map(|k| self.money_at(set, k)).min_by(|a, b| a.cautious.total_cmp(&b.cautious)).unwrap() }
}
/// one holder a coin: the one with the most expected money (`e`), the first one of equals
pub fn one_a_coin<T>(v: &mut Vec<T>, key: impl Fn(&T) -> (u64, f64)) { v.sort_by(|a, b| key(b).1.total_cmp(&key(a).1)); let mut seen: Vec<u64> = Vec::new(); v.retain(|x| { let m = key(x).0; let y = !seen.contains(&m); if y { seen.push(m); } y }); }

/// ONE PICK: this holder's sale is what the tries of slot `s` wait for. Known when slot s-2 is over
#[derive(Clone, Debug)]
pub struct Pick { pub s: u32, pub mint: Pk, pub m8: u64, pub holder: Pk, pub g8: u64, pub la: u64, pub lead: u8, pub f: Facts, pub say: Say, pub c: Choice, pub bag: f64, pub v: f64, /// the slot's end was judged too late for its tries
    pub late: bool }
/// a pick told of once slot s + 26 is over
#[derive(Clone, Debug)]
pub struct Told { pub pick: Pick, pub p: Priced, pub lost: Option<&'static str> }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub slots: u64, pub rows: u64, pub gate: u64, pub look: u64, pub picks: u64, pub coin_twice: u64, pub broken: u64, pub no_bag: u64, pub refused: u64, pub late: u64, pub lost: u64, pub priced: u64 }
/// THE DESK: a slot's holders in, its picks out; later the picks' money. The engine's thread and the tape tool run this same code
pub struct Desk { pub b: Books, pub n: Cnt, wait: VecDeque<Vec<Pick>>, row: [f32; NF2] }
impl Desk {
    pub fn new(draws: usize) -> Desk { Desk { b: Books::new(draws), n: Cnt::default(), wait: VecDeque::new(), row: [0.0; NF2] } }
    /// THE END OF A SLOT: `named` and their inputs `x` as the core has just closed it. `lead`: who leads the landing slot; `la`: the wallet that made a coin. Best first, one holder a coin.
    /// `each`: every holder the gate let through (the tape tool)
    pub fn picks(&mut self, m: &Model, core: &Core, two: &Two, named: &[Named], x: &[[f32; crate::seller_model::NF]], lead: u8, late: bool, la: &dyn Fn(u64) -> u64, each: &mut dyn FnMut(&Named, &[u8; NF2 + 1], &Say, &Facts, Option<&Choice>)) -> Vec<Pick> {
        self.n.slots += 1; let mut v: Vec<Pick> = Vec::new();
        for (n, x) in named.iter().zip(x) {
            self.n.rows += 1;
            // (a trade of the coin is missing in memory: nobody knows what he holds)
            if n.broken { self.n.broken += 1; continue; }
            two.row(core, n, x, &mut self.row); let mut b = m.bins(&self.row); let Some(say) = m.say_bins(&mut b) else { continue }; self.n.gate += 1;
            let (v0, _) = core.trades_of(&n.mint).zip(core.wallet(n.holder)).map_or((0.0, 0.0), |(a, g)| v_then(a, g, n.slot)); let f = Facts { v0: v0 / 1e9, xd: n.xd as f32, age: n.age as f32, rank: n.rank };
            let c = m.judge(&say, &f, lead); self.n.look += Model::worth_a_look(&say, lead) as u64; each(n, &b, &say, &f, c.as_ref());
            let Some(c) = c else { continue }; if v0 == 0.0 { self.n.no_bag += 1; }
            let m8 = id8(&n.mint); v.push(Pick { s: n.slot, mint: n.mint, m8, holder: n.holder_pk, g8: n.holder, la: la(m8), lead, f, say, c, bag: n.bag, v: n.v, late });
        }
        let all = v.len(); one_a_coin(&mut v, |p| (p.m8, p.c.e)); self.n.coin_twice += (all - v.len()) as u64; self.n.picks += v.len() as u64; v
    }
    pub fn put(&mut self, v: Vec<Pick>) { if !v.is_empty() { self.wait.push_back(v); } }
    /// the end of slot t: the picks whose money is known now. `ntx`: how many txs a slot had; `refused`: the live gate's word on the coin's launch when it was picked
    pub fn done(&mut self, t: u32, core: &Core, pl: &Places, ntx: &mut dyn FnMut(u32) -> u32, refused: &dyn Fn(&Pick) -> Option<&'static str>, out: &mut Vec<Told>) -> [Vec<Buy>; 2] {
        out.clear(); let mut buys = [Vec::new(), Vec::new()];
        while self.wait.front().is_some_and(|v| v[0].s + WAIT <= t) {
            let v = self.wait.pop_front().unwrap(); let s = v[0].s; let n = [ntx(s - 1), ntx(s)]; let from = out.len(); let mut q = Vec::new(); let mut at = Vec::new();
            for p in v {
                let lost = refused(&p).inspect(|_| self.n.refused += 1).or_else(|| p.late.then(|| { self.n.late += 1; "late" }));
                let pr = if lost.is_some() { None } else { core.trades_of(&p.mint).zip(core.wallet(p.g8)).filter(|_| n[1] > 0).map(|(a, g)| price(a, g, s, LIMITS[p.c.lim as usize], SIZES6[p.c.size as usize], p.lead as usize, n, pl)) };
                let lost = lost.or_else(|| pr.is_none().then(|| { self.n.lost += 1; "not known any more" })); let pr = pr.unwrap_or_else(|| Priced { f1: -1.0, ..Default::default() });
                if lost.is_none() { self.n.priced += 1; at.push(out.len()); q.push(Offer { s, m8: p.m8, g8: p.g8, la: p.la, lead: p.lead, c: p.c, p: pr.clone() }); }
                out.push(Told { pick: p, p: pr, lost });
            }
            debug_assert!(from <= out.len());
            if q.is_empty() { continue; }
            let order: FxHashMap<u64, usize> = q.iter().zip(&at).map(|(o, a)| (o.m8, *a)).collect(); let mut r = self.b.slot(s, &mut q, pl);
            for (r, w) in r.iter_mut().zip(&mut buys) { for b in r.iter_mut() { b.at = order[&q[b.at].m8]; } w.append(r); }
        }
        buys
    }
    pub fn waiting(&self) -> usize { self.wait.len() }
    pub fn forget(&mut self) { self.b.forget(); self.n.lost += self.wait.iter().map(|v| v.len() as u64).sum::<u64>(); self.wait.clear(); }
}

#[cfg(test)]
#[path = "markhor_tests.rs"]
mod tests;
