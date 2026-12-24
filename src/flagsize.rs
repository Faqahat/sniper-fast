// =====================================================================================================================
// dip98 SIZE BY FLAGS, THE PURE CORE (no clock, no I/O): the class of a send slot, the spend it gives, and what a real fill would have earned at
// another size / with a later sale. Research: sniper-program-1224/holdon (SUMMARY.md, out/SPEC_HOLDON.md). The engine glue is
// src/bin/snipe_engine/ps98_fsz.rs.
//   THE CLASS of a try's slot, from BOTH's two halves (src/both.rs): both | s2 (SEER only) | rec (record only) | none | na (not known: today's size).
//   THE SPEND never goes below today's and never above the caps.
//   THE REPLAY is a port of holdon/src/hl.py `sim` / `held` and final.py `hold2`: exact constant product behind our own real buy; every other
//     trade comes again with ITS OWN input (a buy = the same SOL in, a sell = the same tokens, but a wallet cannot sell more than it now
//     bought behind us). PLAIN: the others trade as they did. CAUTIOUS: SOL of ours that is in the curve and was not there in reality replaces
//     the next buys of the others, once. Neither is a measurement: plain is the kind side, cautious the hard one.
//   TIMES are in slots after our buy, by place in the block: slot difference + index / (places + 1), less our own.
// =====================================================================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cls { Both = 0, S2 = 1, Rec = 2, None = 3, Na = 4 }
pub const CLS: [&str; 5] = ["both", "s2", "rec", "none", "na"];
impl Cls {
    pub fn s(self) -> &'static str { CLS[self as usize] }
    pub fn from_u(x: u64) -> Option<Cls> { match x { 0 => Some(Cls::Both), 1 => Some(Cls::S2), 2 => Some(Cls::Rec), 3 => Some(Cls::None), 4 => Some(Cls::Na), _ => None } }
    pub fn of(s2: bool, rec: bool) -> Cls { match (s2, rec) { (true, true) => Cls::Both, (true, false) => Cls::S2, (false, true) => Cls::Rec, _ => Cls::None } }
    pub fn one(self) -> bool { matches!(self, Cls::S2 | Cls::Rec) }
    pub fn flagged(self) -> bool { matches!(self, Cls::Both | Cls::S2 | Cls::Rec) }
}

/// the sizes (lamports): one flag (None: today's size), both flags, the part's own hard cap, the run's per-buy cap
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes { pub one: Option<u64>, pub both: u64, pub max: u64, pub cap: u64 }
impl Sizes {
    /// what a try spends that spends `base` today: never less, and more only up to both caps
    pub fn want(&self, base: u64, c: Cls) -> u64 {
        let x = match c { Cls::Both => Some(self.both), Cls::S2 | Cls::Rec => self.one, _ => None };
        x.map_or(base, |x| self.top(base, x))
    }
    pub fn top(&self, base: u64, x: u64) -> u64 { base.max(x.min(self.max).min(self.cap)) }
}

// ---------------------------------------------------------------------------------------------------------------- the replay
/// pump's curve constant (lamports x raw tokens)
pub const K: f64 = 30e9 * 1.073e15;
/// the exit's flight as HOLDON measured it (out/delays.npz): from the crossing to the sale's place, three quantiles; the trigger's part of it
pub const QD: [f64; 3] = [0.17664711, 0.29338174, 0.44996282];
pub const TD: f64 = 0.33;

/// one trade of another wallet behind our buy: its place (slots after our buy), its SOL (curve side) and tokens, its wallet's number
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tr { pub pos: f64, pub buy: bool, pub sol: f64, pub tok: f64, pub w: usize }
/// one real fill: the curve's SOL before it, the SOL it put into the curve, the place of its real sale, the others' trades by place
#[derive(Clone, Debug, PartialEq)]
pub struct Path { pub v0: f64, pub x: f64, pub xs: f64, pub tr: Vec<Tr>, /// how many wallets `tr` numbers
    pub nw: usize }
fn sell(v: f64, q: f64) -> f64 { K / (K / v + q) }
impl Path {
    /// the SOL a buy of `xh` (into the curve) brings back when the whole bag is sold at place `st`, before fees
    pub fn sim(&self, xh: f64, st: f64, cautious: bool) -> f64 {
        let (v0, xr) = (self.v0, self.x);
        let mut v = v0 + xh;
        let q = K / v0 - K / v;
        let mut vt = v0 + xr;
        let qr = K / v0 - K / vt;
        let mut bud = if cautious { (xh - xr).max(0.0) } else { 0.0 };
        let mut rs = false;
        let (mut ht, mut hr) = (vec![0.0f64; self.nw], vec![0.0f64; self.nw]);
        for i in 0..=self.tr.len() {
            let p = self.tr.get(i).map_or(1e18, |t| t.pos);
            loop {
                let b = if rs { 1e18 } else { self.xs };
                if st.min(b) >= p { break; }
                // our (would-)sale: the whole bag, done
                if st <= b { return v - sell(v, q); }
                rs = true;
                let w = sell(vt, qr);
                let rout = vt - w;
                vt = w;
                if cautious { bud += rout * if q < qr { q / qr } else { 1.0 }; }
            }
            let Some(t) = self.tr.get(i) else { break };
            step(t, &mut v, &mut vt, &mut bud, &mut ht, &mut hr);
        }
        // (a place behind every trade is met above: p = 1e18)
        v - sell(v, q)
    }
    /// the curve's SOL right after our buy and after each trade of the others, our bag of `xh` never sold
    fn held(&self, xh: f64, cautious: bool) -> Vec<f64> {
        let (v0, xr) = (self.v0, self.x);
        let mut v = v0 + xh;
        let mut vt = v0 + xr;
        let (qr, q) = (K / v0 - K / vt, K / v0 - K / v);
        let mut bud = if cautious { (xh - xr).max(0.0) } else { 0.0 };
        let mut rs = false;
        let (mut ht, mut hr) = (vec![0.0f64; self.nw], vec![0.0f64; self.nw]);
        let mut r = Vec::with_capacity(self.tr.len() + 1);
        r.push(v);
        for t in &self.tr {
            if !rs && self.xs < t.pos { rs = true; let w = sell(vt, qr); let rout = vt - w; vt = w; if cautious { bud += rout * if q < qr { q / qr } else { 1.0 }; } }
            step(t, &mut v, &mut vt, &mut bud, &mut ht, &mut hr);
            r.push(v);
        }
        r
    }
    /// E1's sale instead of the real one: `h` - 1 slots behind the real place, earlier when the bag's net return crosses +-`stop` on the way (the
    /// sale then lands one flight later: the mean over QD). `fr`: the fee a side. -> the SOL out, before fees
    pub fn hold(&self, xh: f64, h: f64, stop: f64, fr: f64, cautious: bool) -> f64 {
        let e = self.xs + h - 1.0;
        let q = K / self.v0 - K / (self.v0 + xh);
        let r = self.held(xh, cautious);
        let net = |v: f64| (v - sell(v, q)) * (1.0 - fr) / (xh * (1.0 + fr)) - 1.0;
        let hit = r.iter().enumerate().find_map(|(i, v)| {
            let p = if i == 0 { 0.0 } else { self.tr[i - 1].pos };
            let s = net(*v);
            ((s >= stop || s <= -stop) && p >= self.xs - TD && p < e - TD).then_some(p)
        });
        match hit { Some(a) => QD.iter().map(|d| self.sim(xh, (a + d).min(e + 0.4).max(0.15), cautious)).sum::<f64>() / QD.len() as f64, None => self.sim(xh, e, cautious) }
    }
    /// what the same fill earns more (+) or less with `xh` into the curve instead of the real size, both sold at the real place, after fees
    pub fn at_size(&self, xh: f64, fr: f64, cautious: bool) -> f64 { (self.sim(xh, self.xs, cautious) - self.sim(self.x, self.xs, false)) * (1.0 - fr) - (xh - self.x) * (1.0 + fr) }
    /// what the real bag earns more (+) or less with E1's sale instead of the real one, after fees
    pub fn e1(&self, h: f64, stop: f64, fr: f64, cautious: bool) -> f64 { (self.hold(self.x, h, stop, fr, cautious) - self.sim(self.x, self.xs, false)) * (1.0 - fr) }
}
/// one trade of the others on both curves: the would-be one (v) and the real one (vt)
#[inline]
fn step(t: &Tr, v: &mut f64, vt: &mut f64, bud: &mut f64, ht: &mut [f64], hr: &mut [f64]) {
    let w = t.w;
    if t.buy {
        let x = t.sol;
        let dt = K / *vt - K / (*vt + x);
        *vt += x;
        let mut y = x;
        if *bud > 0.0 { let d = bud.min(x); *bud -= d; y = x - d; }
        let dr = K / *v - K / (*v + y);
        *v += y; ht[w] += dt; hr[w] += dr;
    } else {
        let q = t.tok;
        *vt = sell(*vt, q);
        let a = q.min(ht[w]);
        let mut u = q;
        if a > 0.0 { let f = hr[w] / ht[w]; u = q - a + a * f; hr[w] -= a * f; ht[w] -= a; }
        *v = sell(*v, u);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flagsize98_classes_and_sizes() {
        assert_eq!([(true, true), (true, false), (false, true), (false, false)].map(|x| Cls::of(x.0, x.1)), [Cls::Both, Cls::S2, Cls::Rec, Cls::None]);
        for i in 0..5 { assert_eq!(Cls::from_u(i).unwrap().s(), CLS[i as usize]); }
        assert_eq!(Cls::from_u(5), None);
        let s = |x: f64| (x * 1e9) as u64;
        // the defaults: one flag = today's size, both 0.75, the cap 0.80
        let d = Sizes { one: None, both: s(0.75), max: s(0.8), cap: s(1.05) };
        assert_eq!([Cls::Both, Cls::S2, Cls::Rec, Cls::None, Cls::Na].map(|c| d.want(s(0.49), c)), [s(0.75), s(0.49), s(0.49), s(0.49), s(0.49)]);
        // never smaller than today's; never above either cap
        assert_eq!(d.want(s(0.9), Cls::Both), s(0.9));
        assert_eq!(Sizes { both: s(1.5), ..d }.want(s(0.49), Cls::Both), s(0.8));
        assert_eq!(Sizes { cap: s(0.6), ..d }.want(s(0.49), Cls::Both), s(0.6));
        assert_eq!(Sizes { cap: s(0.3), ..d }.want(s(0.49), Cls::Both), s(0.49));
        assert_eq!(Sizes { one: Some(s(0.6)), ..d }.want(s(0.49), Cls::Rec), s(0.6));
        assert_eq!(Sizes { one: Some(s(0.2)), ..d }.want(s(0.49), Cls::S2), s(0.49));
    }
    /// HOLDON's own Python on real fills (logs/scripts/holdon_vectors.py): every number the engine writes, to 1e-9 SOL
    #[test]
    fn flagsize98_replay_is_holdons() {
        let j: serde_json::Value = serde_json::from_str(include_str!("../testdata/dip98/holdon_vectors.json")).unwrap();
        let (mut n, mut worst, mut crossed) = (0, 0f64, 0);
        for f in j["fills"].as_array().unwrap() {
            let g = |k: &str| f[k].as_f64().unwrap();
            let tr: Vec<Tr> = f["tr"].as_array().unwrap().iter().map(|t| Tr { pos: t[0].as_f64().unwrap(), buy: t[1] == 1, sol: t[2].as_f64().unwrap(), tok: t[3].as_f64().unwrap(), w: t[4].as_u64().unwrap() as usize }).collect();
            let nw = tr.iter().map(|t| t.w + 1).max().unwrap_or(0);
            let p = Path { v0: g("v0"), x: g("x"), xs: g("xs"), tr, nw };
            let mut eq = |nm: &str, got: f64| { let d = (got / 1e9 - g(nm)).abs(); worst = worst.max(d); assert!(d < 1e-9, "fill {} {nm}: {} v {}", f["uid"], got / 1e9, g(nm)); n += 1; };
            eq("base", p.sim(p.x, p.xs, false));
            eq("h5p", p.hold(p.x, 5.0, 0.2, 0.0125, false)); eq("h5c", p.hold(p.x, 5.0, 0.2, 0.0125, true));
            for (k, xh) in [("s75", 0.75e9 / 1.0125), ("s150", 1.5e9 / 1.0125), ("s30", 0.30e9 / 1.0125)] { eq(&format!("{k}p"), p.sim(xh, p.xs, false)); eq(&format!("{k}c"), p.sim(xh, p.xs, true)); }
            // the differences the records carry
            let e = p.e1(5.0, 0.2, 0.0125, true) / 1e9 - (g("h5c") - g("base")) * 0.9875; assert!(e.abs() < 1e-9);
            let a = p.at_size(0.75e9 / 1.0125, 0.0125, true) / 1e9 - ((g("s75c") - g("base")) * 0.9875 - (0.75 / 1.0125 - g("x") / 1e9) * 1.0125); assert!(a.abs() < 1e-9);
            crossed += (f["cross"] == 1) as u32;
        }
        eprintln!("flagsize98: {} fills, {n} numbers equal HOLDON's Python (largest difference {worst:.1e} SOL), {crossed} of them with a stop / take-profit on the way", j["fills"].as_array().unwrap().len());
        assert!(n >= 500 && crossed >= 10);
    }
}
