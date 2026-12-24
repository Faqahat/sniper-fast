//! dip70 PAPER: the one paper for every arm (owner 8 Dec 2026 ~6:20 AM PKT, "Yes, build it"). Design and proof:
//! ~/sniper-studies/sniper-paper-1208/ (DESIGN.md, PROOF.md); the reference implementation is that study's `src/paper_core.py`, of which
//! this file is a line-for-line port (parity: per window f / e_net / var equal to the prototype's, `paper_check --parity`).
//!
//! PURE: no I/O, no clock, no random numbers. A window = the arm's own decisions (its tries: signing position, limit, slot deadline, fee;
//! its size; its exit rule); the market = the mint's trades (every other wallet's trade with its post-trade reserves; OUR wallet's trades
//! are taken out and the paper's buy is put in); the landing = the frozen, versioned landing model (`paper_model.rs`): a library of
//! MEASURED landing patterns per cell + the MEASURED sell landing sets + the landed share of sent tries. paper = the expected value over
//! the model's library (deterministic).
//!
//! Numbers: lamports (curve maths in exact integers, i128 where Python used big ints), floats in the order Python evaluated them, sums
//! with numpy's pairwise summation (`np_sum`), Python's round-half-even (`py_round`).

use crate::paper_model::Model;

/// 1.25 % a side: sol_in = spend / 1.0125 (MEASURED), the sell fee 1.25 % rounded up
pub const PUMP_FEE_NUM: i128 = 125;
pub const PUMP_FEE_DEN: i128 = 10_000;
/// the ATA rent paid at the buy and back at the close, minus the close tx's fee (MEASURED: 1,513,840 - 1,508,820)
pub const ATA_NET: f64 = 5020.0;
pub const BASE_FEE: u64 = 5000;
/// a rebound-relative pattern on a window without a same-slot rebound: as if the rebound came at 40
pub const OFF_REB_DEFAULT: i64 = 40;
/// ms: a pattern try maps to the window's try sent at the same time before / after C (+-9 ms = half of the 12-per-slot spacing)
pub const AGE_TOL: f64 = 9.0;
/// the age of a try when the crossing's feed time is unknown (the prototype's 1e9: never within AGE_TOL of a pattern try)
pub const AGE_UNKNOWN: f64 = 1e9;

/// a block position: slot x 100,000 + index x 10 + the event's place in its tx (the prototype's `pos`)
#[inline]
pub fn pos(s: u64, i: i64, j: i64) -> i64 { s as i64 * 100_000 + i * 10 + j }

// ------------------------------------------------------------------------------------------------ numpy / Python arithmetic
/// numpy's pairwise summation of float64 (`np.sum`, `np.mean`'s sum): blocks of 8 accumulators up to 128, halves above
pub fn np_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut r = 0.0;
        for x in a { r += *x; }
        r
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - (n % 8) {
            for j in 0..8 { r[j] += a[i + j]; }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n { res += a[i]; i += 1; }
        res
    } else {
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        np_sum(&a[..n2]) + np_sum(&a[n2..])
    }
}
/// `np.mean` (NaN for an empty slice, as numpy's 0/0)
pub fn np_mean(a: &[f64]) -> f64 { np_sum(a) / a.len() as f64 }
/// `np.var` (ddof 0): mean of the squared deviations from the pairwise mean
pub fn np_var(a: &[f64]) -> f64 {
    let m = np_mean(a);
    let d: Vec<f64> = a.iter().map(|x| { let y = x - m; y * y }).collect();
    np_sum(&d) / a.len() as f64
}
/// `np.median`
pub fn np_median(a: &[f64]) -> f64 {
    let mut v = a.to_vec();
    v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n == 0 { return f64::NAN; }
    if n % 2 == 1 { v[n / 2] } else { np_mean(&v[n / 2 - 1..n / 2 + 1]) }
}
/// `np.sign`
pub fn np_sign(x: f64) -> f64 { if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else if x == 0.0 { 0.0 } else { f64::NAN } }
/// Python's `round(x)` to an int: half to even
pub fn py_round(x: f64) -> i64 { x.round_ties_even() as i64 }
/// Python's floor division of i64
#[inline]
fn fdiv(a: i64, b: i64) -> i64 { a.div_euclid(b) }

// ------------------------------------------------------------------------------------------------ the market of one mint
/// one mint's trades sorted by position (duplicates removed); `ours` = a trade by our own wallet (skipped by the replay)
#[derive(Clone, Debug, Default)]
pub struct MintTape {
    pub s: Vec<u64>, pub i: Vec<i64>, pub j: Vec<i64>, pub buy: Vec<bool>, pub sol: Vec<u64>, pub tok: Vec<u64>, pub vs: Vec<u64>, pub vt: Vec<u64>,
    pub pos: Vec<i64>, pub ours: Vec<bool>,
    /// per trade: the trader (an index into the caller's key table; u32::MAX = unknown), the feed time (ns; 0 = unknown), the first 8
    /// bytes of its tx signature (little-endian u64; 0 = unknown)
    pub user: Vec<u32>, pub t_rx: Vec<u64>, pub sig8: Vec<u64>,
}
impl MintTape {
    pub fn len(&self) -> usize { self.s.len() }
    pub fn is_empty(&self) -> bool { self.s.is_empty() }
    #[allow(clippy::too_many_arguments)]
    pub fn push(&mut self, s: u64, i: i64, j: i64, buy: bool, sol: u64, tok: u64, vs: u64, vt: u64, ours: bool, user: u32, t_rx: u64, sig8: u64) {
        self.s.push(s); self.i.push(i); self.j.push(j); self.buy.push(buy); self.sol.push(sol); self.tok.push(tok); self.vs.push(vs); self.vt.push(vt);
        self.pos.push(pos(s, i, j)); self.ours.push(ours); self.user.push(user); self.t_rx.push(t_rx); self.sig8.push(sig8);
    }
    /// sort by position and drop exact duplicates (a tx seen twice), keeping the first of each position (the prototype's np.unique)
    pub fn finish(&mut self) {
        let n = self.len();
        let mut idx: Vec<usize> = (0..n).collect();
        idx.sort_by_key(|&k| (self.pos[k], k));
        let mut keep: Vec<usize> = Vec::with_capacity(n);
        for k in idx { if keep.last().is_none_or(|&l| self.pos[l] != self.pos[k]) { keep.push(k); } }
        let t = std::mem::take(self);
        for k in keep { self.push(t.s[k], t.i[k], t.j[k], t.buy[k], t.sol[k], t.tok[k], t.vs[k], t.vt[k], t.ours[k], t.user[k], t.t_rx[k], t.sig8[k]); }
    }
    /// the first index with pos >= p (`searchsorted(.., 'left')`)
    #[inline]
    pub fn lb(&self, p: i64) -> usize { self.pos.partition_point(|&x| x < p) }
    /// the first index with pos > p (`searchsorted(.., 'right')`)
    #[inline]
    pub fn ub(&self, p: i64) -> usize { self.pos.partition_point(|&x| x <= p) }
    /// the index of the last trade before p (-1: none)
    #[inline]
    pub fn k_before(&self, p: i64) -> i64 { self.lb(p) as i64 - 1 }
    /// the post-trade price of trade k (vs / vt, both exact in f64)
    #[inline]
    pub fn price(&self, k: usize) -> f64 { self.vs[k] as f64 / self.vt[k] as f64 }

    /// (vs, vt) just before position p with our own trades taken out: from the last trade before p, replaying from the last trade before
    /// our first trade in front of p if any of ours is there
    pub fn state_before(&self, p: i64) -> Option<(i128, i128)> {
        let k = self.k_before(p);
        if k < 0 { return None; }
        let k = k as usize;
        let first_mine = (0..=k).find(|&x| self.ours[x]);
        match first_mine {
            None => Some((self.vs[k] as i128, self.vt[k] as i128)),
            Some(m) => {
                if m == 0 { return None; }
                let k0 = m - 1;
                Some(self.replay(k0 as i64, (self.vs[k0] as i128, self.vt[k0] as i128), p))
            }
        }
    }
    /// apply every other trade with index > k0 and position < p_end to the state by its amounts (buys by SOL, sells by tokens)
    pub fn replay(&self, k0: i64, st: (i128, i128), p_end: i64) -> (i128, i128) {
        let (mut vs, mut vt) = st;
        let n = self.len();
        let mut k = (k0 + 1).max(0) as usize;
        while k < n && self.pos[k] < p_end {
            if !self.ours[k] {
                if self.buy[k] {
                    let sol = self.sol[k] as i128;
                    let t = vt - (vs * vt).div_euclid(vs + sol);
                    vs += sol; vt -= t;
                } else {
                    let tok = self.tok[k] as i128;
                    let so = (vs * tok).div_euclid(vt + tok);
                    vs -= so; vt += tok;
                }
            }
            k += 1;
        }
        (vs, vt)
    }
    /// dip93: `replay` with `left` lamports of the others' buys gone: the first buys give way to ours until it is used up (REDTEAM's
    /// "cautious": our SOL replaces the first buys behind us). left 0 = `replay`
    pub fn replay_eat(&self, k0: i64, st: (i128, i128), p_end: i64, left: &mut i128) -> (i128, i128) {
        let (mut vs, mut vt) = st;
        let mut k = (k0 + 1).max(0) as usize;
        while k < self.len() && self.pos[k] < p_end {
            if !self.ours[k] {
                if self.buy[k] {
                    let u = (*left).min(self.sol[k] as i128);
                    *left -= u;
                    let sol = self.sol[k] as i128 - u;
                    if sol > 0 { let t = vt - (vs * vt).div_euclid(vs + sol); vs += sol; vt -= t; }
                } else {
                    let tok = self.tok[k] as i128;
                    let so = (vs * tok).div_euclid(vt + tok);
                    vs -= so; vt += tok;
                }
            }
            k += 1;
        }
        (vs, vt)
    }
    /// other wallets' trades strictly between two positions
    pub fn others_between(&self, p_lo: i64, p_hi: i64) -> usize {
        let a = self.ub(p_lo);
        let b = self.lb(p_hi);
        if b <= a { return 0; }
        (a..b).filter(|&k| !self.ours[k]).count()
    }
    /// a background offset (txs that are not other trades of this mint) -> the landing (slot, idx)
    pub fn bg_to_si(&self, cs: u64, ci: i64, off: i64) -> (u64, i64) {
        let (s, base, lo, off) = if off < 100_000 { (cs, ci, pos(cs, ci, 0), off) } else {
            let s = cs + fdiv(off, 100_000) as u64;
            (s, 0, pos(s, 0, 0) - 1, off.rem_euclid(100_000))
        };
        let mut l = base + off;
        for _ in 0..50 {
            let r = self.others_between(lo, pos(s, l, 0)) as i64;
            let l2 = base + off + r;
            if l2 == l { break; }
            l = l2;
        }
        (s, l)
    }
}

#[inline]
fn ratio(st: (i128, i128)) -> f64 { st.0 as f64 / st.1 as f64 }

/// the curve buy of `spend` lamports (the fee inside the spend) -> (sol_in, tokens)
pub fn buy_tokens(vs: i128, vt: i128, spend: i128) -> (i128, i128) {
    let sol_in = (spend * PUMP_FEE_DEN).div_euclid(PUMP_FEE_DEN + PUMP_FEE_NUM);
    (sol_in, vt - (vs * vt).div_euclid(vs + sol_in) - 1)
}
/// the curve sell of `tok` -> (SOL out after the 1.25 % fee rounded up, SOL out before it)
pub fn sell_net(vs: i128, vt: i128, tok: i128) -> (i128, i128) {
    let so = (vs * tok).div_euclid(vt + tok);
    (so - (so * PUMP_FEE_NUM + PUMP_FEE_DEN - 1).div_euclid(PUMP_FEE_DEN), so)
}

/// a landing offset after C -> (slot, idx): same slot = idx delta; a later slot ds = ds x 100,000 + idx
pub fn off_to_si(cs: u64, ci: i64, off: i64) -> (u64, i64) {
    if off < 100_000 { (cs, ci + off) } else { (cs + fdiv(off, 100_000) as u64, off.rem_euclid(100_000)) }
}

// ------------------------------------------------------------------------------------------------ cells
pub fn ci_bucket(ci: i64) -> &'static str { if ci < 250 { "i0" } else if ci < 600 { "i1" } else { "i2" } }
pub fn fl_bucket(n: i64) -> &'static str { if n <= 0 { "f0" } else if n <= 6 { "f1" } else if n <= 14 { "f2" } else { "f3" } }
pub fn lead_bucket(cs: u64, first_send_slot: Option<u64>) -> &'static str { match first_send_slot { None => "l0", Some(f) => if cs <= f { "l0" } else { "l1" } } }
pub fn nb_bucket(nb: i64) -> &'static str { if nb <= 0 { "b0" } else if nb <= 2 { "b1" } else if nb <= 6 { "b2" } else { "b3" } }
pub fn reb_bucket(reb: Option<i64>) -> &'static str {
    match reb { None => "rN", Some(r) if r <= 15 => "r0", Some(r) if r <= 40 => "r1", Some(r) if r < 100_000 => "r2", Some(_) => "r3" }
}
/// a crossing's cell features (market or decision facts only, never our outcome)
#[derive(Clone, Debug)]
pub struct Feat { pub g: String, pub lead: &'static str, pub cib: &'static str, pub flb: &'static str, pub rb: &'static str, pub nbb: &'static str }
impl Feat {
    pub fn get(&self, k: &str) -> &str {
        match k { "lead" => self.lead, "cib" => self.cib, "flb" => self.flb, "rb" => self.rb, "nbb" => self.nbb, "g" => &self.g, _ => "?" }
    }
}
pub fn features(group: &str, cs: u64, ci: i64, first_send_slot: Option<u64>, inflight: i64, reb: Option<i64>, nb: i64) -> Feat {
    Feat { g: group.to_string(), lead: lead_bucket(cs, first_send_slot), cib: ci_bucket(ci), flb: fl_bucket(inflight), rb: reb_bucket(reb), nbb: nb_bucket(nb) }
}
/// most specific first: the group and every feature of the scheme, then the scheme cut from its end, then any group
pub fn cell_keys(scheme: &[String], f: &Feat) -> Vec<String> {
    let vals: Vec<&str> = scheme.iter().map(|x| f.get(x)).collect();
    let mut keys = Vec::with_capacity(vals.len() + 2);
    for n in (0..=vals.len()).rev() {
        let mut parts: Vec<&str> = vec![&f.g];
        parts.extend(vals[..n].iter());
        parts.extend(std::iter::repeat_n("*", vals.len() - n));
        keys.push(parts.join("|"));
    }
    let mut star = vec!["*"; vals.len() + 1];
    star[0] = "*";
    keys.push(star.join("|"));
    keys
}

// ------------------------------------------------------------------------------------------------ the market after C
/// market facts after the crossing C from the trades with our own out (identical for live and log windows): reb = the offset of the first
/// other trade after which the price is above lim0 (the latest pre-C try's limit) within `horizon` slots (None = none); nb = other buys
/// in C's slot after C
pub fn contest(cv: &MintTape, cs: u64, ci: i64, lim0: Option<f64>, horizon: u64) -> (Option<i64>, i64) {
    let pc = pos(cs, ci, 9);
    let mut k = cv.ub(pc);
    let Some(mut st) = cv.state_before(pc) else { return (None, 0) };
    let (mut reb, mut nb) = (None, 0i64);
    let n = cv.len();
    let mut kk = k as i64 - 1;
    let lim = lim0.filter(|x| *x != 0.0);
    while k < n && cv.s[k] <= cs + horizon {
        if !cv.ours[k] {
            st = cv.replay(kk, st, cv.pos[k] + 1);
            kk = k as i64;
            if cv.buy[k] && cv.s[k] == cs { nb += 1; }
            if let (None, Some(l)) = (reb, lim) {
                if ratio(st) > l * (1.0 + 1e-12) {
                    let (s, i) = (cv.s[k], cv.i[k]);
                    reb = Some(if s == cs { i - ci } else { (s - cs) as i64 * 100_000 + i });
                }
            }
        }
        k += 1;
    }
    (reb, nb)
}

// ------------------------------------------------------------------------------------------------ the window (the arm's decisions)
/// one try of the window: its signing position (the newest mint trade the sender had seen), its fee (for the failed-try bill)
#[derive(Clone, Debug, PartialEq)]
pub struct TryIn { pub s: u64, pub i: i64, pub fee: u64 }
/// a try as seen from a crossing: its limit, its slot deadline, its send age at C (ms), its index in the window's try list (the guard
/// asserts' lookup)
#[derive(Clone, Debug, PartialEq)]
pub struct LimIn { pub lim: f64, pub dl: Option<u64>, pub age: f64, pub ix: usize }
/// a crossing C of the window (the engine's rule: the first trade after a try's signing position whose post-trade price is at or below
/// its limit, earliest over the window's tries; C2 / C3 = the same over the tries signed after the previous crossing)
#[derive(Clone, Debug, PartialEq)]
pub struct CrossIn {
    pub s: u64, pub i: i64, pub first_send_slot: Option<u64>, pub inflight: i64,
    /// the tries signed before C, the latest sent first; after C in send order
    pub lims_pre: Vec<LimIn>, pub lims_post: Vec<LimIn>,
}
/// what the arm decided for the window
#[derive(Clone, Debug)]
pub struct WinIn {
    /// the landing group (the cell's arm key) and, when different, the sell set's group
    pub group: String, pub sell_group: Option<String>,
    pub spend: u64, pub tries: Vec<TryIn>, pub cs: Vec<CrossIn>,
    /// dip70a: each try's own spend by its index in the window's try list (LimIn.ix): MC1's tiers (try n takes tier n mod 3); None = `spend`
    /// for every try (every other arm: unchanged)
    pub spends: Option<Vec<u64>>,
    /// the buy's tx fee + tip (mean over the tries in flight at C)
    pub buy_cost: f64,
    /// a timer N slots longer than the sell set's (a borrowed set): its sells N slots later
    pub sell_shift: i64,
    /// the arm's value exit: None = the model's (T2 / RA ±20 %); Some(None) = none; Some(Some((tp, sl)))
    pub tpsl: Option<Option<(f64, f64)>>,
    /// the slots the contest looks after C (the prototype's 2)
    pub horizon: u64,
    /// dip93: also the CAUTIOUS value of a fill (PaperOut.caut: our SOL replaces the first buys behind us). false: nothing more is computed
    pub caut: bool,
}
impl Default for WinIn {
    fn default() -> WinIn { WinIn { group: "t2".into(), sell_group: None, spend: 0, spends: None, tries: Vec::new(), cs: Vec::new(), buy_cost: 110_500.0, sell_shift: 0, tpsl: None, horizon: 2, caut: false } }
}

/// the paper of one window: expected values over the model's paths (lamports)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaperOut {
    pub model: String, pub sha: String, pub n_tries: usize,
    pub f: f64, pub e_net: f64, pub e_gross: f64, pub bill: f64, pub var: f64,
    pub cond_net: Option<f64>, pub cond_gross: Option<f64>, pub sgn_impl: Option<f64>, pub fill_off_med: Option<f64>, pub fill_cross2: Option<f64>,
    pub cell: Option<String>, pub n_lib: usize, pub paths: usize, pub n_cross: usize, pub reb: Option<i64>, pub nb: Option<i64>,
    /// per path: filled, net (the landing lottery itself; for the drift check's per-arm sigma and the ideal lines)
    pub path_net: Vec<f64>, pub path_fill: Vec<bool>,
    /// dip93 (WinIn.caut): the mean over the filling paths of a fill's net WITHOUT the failed tries' bill, lamports: (others unchanged = the
    /// paper's own value, our SOL in place of the first buys behind us, that one's square)
    pub caut: Option<(f64, f64, f64)>,
}
impl PaperOut {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"f": self.f, "e_net": self.e_net, "e_gross": self.e_gross, "bill": self.bill, "var": self.var, "sigma": self.var.sqrt(),
            "cond_net": self.cond_net, "sgn_impl": self.sgn_impl, "cell": self.cell, "n_lib": self.n_lib, "paths": self.paths, "n_cross": self.n_cross,
            "n_tries": self.n_tries, "reb": self.reb, "nb": self.nb, "fill_off_med": self.fill_off_med, "fill_cross2": self.fill_cross2})
    }
}

/// one landing pattern entry: [offset, signed before C, send age at C (ms), ...]
#[derive(Clone, Debug, PartialEq)]
pub struct PatEnt { pub off: i64, pub pre: bool, pub age: f64 }

fn land_at(cv: &MintTape, e: &PatEnt, cs: u64, ci: i64, reb: Option<i64>, model: &Model) -> (u64, i64) {
    let off = e.off;
    if off >= 1_500_000 {
        // a multiple of the window's rebound offset (offset_mode "ratio")
        let r = (off - 2_000_000) as f64 / 1000.0;
        let base = match reb { Some(b) if 0 < b && b < 100_000 => b, _ => OFF_REB_DEFAULT };
        return (cs, ci + 1i64.max(py_round(base as f64 * r)));
    }
    if off >= 500_000 {
        // relative to the window's rebound (offset_mode "reb")
        let rel = off - 1_000_000;
        if let Some(b) = reb.filter(|b| *b < 100_000) { return (cs, ci + 1i64.max(b + rel)); }
        return off_to_si(cs, ci, 1i64.max(OFF_REB_DEFAULT + rel));
    }
    if model.bg { cv.bg_to_si(cs, ci, off) } else { off_to_si(cs, ci, off) }
}

/// a crossing prepared for the paths
struct Xp<'a> { x: &'a CrossIn, reb: Option<i64>, apre: Option<Vec<f64>>, apost: Option<Vec<f64>> }

/// the index of the entry nearest to `age` (the first of equals: np.argmin)
fn argmin_abs(ag: &[f64], age: f64) -> usize {
    let mut b = 0usize;
    let mut bv = f64::INFINITY;
    for (k, a) in ag.iter().enumerate() { let v = (a - age).abs(); if v < bv || (bv.is_nan() && !v.is_nan()) { bv = v; b = k; } }
    b
}

/// a try valid at its landing (besides the price limit and the slot deadline): the arm's guard asserts on the replayed book, called with
/// (the try's index in the window's list, landing slot, landing index). `None` = no extra asserts (T2 / RA tries without guard floors,
/// the prototype)
pub type TryValid<'a> = &'a dyn Fn(usize, u64, i64) -> bool;

/// one library pattern on one crossing -> (slot, idx, position, state, the try's index) of the first pattern try that fills
fn try_fill(cv: &MintTape, pat: &[PatEnt], xp: &Xp, model: &Model, valid: Option<TryValid>) -> Option<(u64, i64, i64, (i128, i128), usize)> {
    let (cs, ci) = (xp.x.s, xp.x.i);
    for e in pat {
        let ag = if e.pre { xp.apre.as_ref() } else { xp.apost.as_ref() };
        let Some(ag) = ag else { continue };
        let j = argmin_abs(ag, e.age);
        if (ag[j] - e.age).abs() > AGE_TOL { continue; }       // this window had no try sent at that time before / after C
        let l = if e.pre { &xp.x.lims_pre[j] } else { &xp.x.lims_post[j] };
        let (s, i) = land_at(cv, e, cs, ci, xp.reb, model);
        if l.dl.is_some_and(|dl| s > dl) { continue; }          // that try's slot deadline has passed
        let p = pos(s, i, 0);
        let Some(st) = cv.state_before(p) else { continue };
        if let Some(v) = valid { if !v(l.ix, s, i) { continue; } }   // the arm's guard asserts (holder floors, ...)
        if ratio(st) <= l.lim * (1.0 + 1e-12) { return Some((s, i, p, st, l.ix)); }
    }
    None
}

/// dip93: the sale of `tok` at each of the sells' places `sp` (the value exit first), others' buys behind us reduced by `eat` lamports: the
/// same walk as paper_window's own (eat 0: the same numbers, unit-tested). -> the mean SOL out
#[allow(clippy::too_many_arguments)]
fn sale_eat(cv: &MintTape, st: (i128, i128), tok: i128, spend: i128, k0: i64, sp: &[i64], tpsl: Option<(f64, f64)>, eat: i128) -> f64 {
    let (mut tp_at, mut tp_val): (Option<i64>, i128) = (None, 0);
    if let (Some((tp, slx)), Some(&last)) = (tpsl, sp.last()) {
        let (mut v, mut left) = (st, eat);
        let mut hit: Option<usize> = None;
        let mut k = (k0 + 1) as usize;
        while k < cv.len() && cv.pos[k] < last {
            if !cv.ours[k] {
                v = cv.replay_eat(k as i64 - 1, v, cv.pos[k] + 1, &mut left);
                match hit {
                    None => { let val = sell_net(v.0, v.1, tok).0 as f64 / spend as f64; if val >= 1.0 + tp || val <= 1.0 - slx { hit = Some(k); } }
                    Some(h) => { tp_at = Some(cv.pos[h]); tp_val = sell_net(v.0, v.1, tok).0; break; }
                }
            }
            k += 1;
        }
        if let (Some(h), None) = (hit, tp_at) { tp_at = Some(cv.pos[h]); tp_val = sell_net(v.0, v.1, tok).0; }
    }
    let (mut v, mut left, mut kk) = (st, eat, k0);
    let mut vals: Vec<f64> = Vec::with_capacity(sp.len());
    for &q in sp {
        if tp_at.is_some_and(|t| q > t) { vals.push(tp_val as f64); continue; }
        v = cv.replay_eat(kk, v, q, &mut left);
        kk = cv.k_before(q);
        vals.push(sell_net(v.0, v.1, tok).0 as f64);
    }
    np_mean(&vals)
}

/// THE PAPER of one window (the prototype's paper_window): expected values over the model's library; deterministic
pub fn paper_window(cv: Option<&MintTape>, win: &WinIn, model: &Model, valid: Option<TryValid>) -> PaperOut {
    let group = win.group.as_str();
    let lr = model.land_rate_of(group);
    let fee_sum: u64 = win.tries.iter().map(|t| t.fee).sum();
    let full_bill = lr * fee_sum as f64;
    let mut out = PaperOut { model: model.version.clone(), sha: model.sha12.clone(), n_tries: win.tries.len(), e_net: -full_bill, bill: full_bill, ..Default::default() };
    let Some(cv) = cv else { return out };
    if win.cs.is_empty() { return out; }
    out.n_cross = win.cs.len();
    let mut xps: Vec<Xp> = Vec::with_capacity(win.cs.len());
    let mut libs: Vec<(Option<String>, &[Vec<PatEnt>])> = Vec::with_capacity(win.cs.len());
    for x in &win.cs {
        let lpre0 = x.lims_pre.first().map(|l| l.lim);
        let (reb, nb) = contest(cv, x.s, x.i, lpre0, win.horizon);
        let apre = (!x.lims_pre.is_empty()).then(|| x.lims_pre.iter().map(|l| l.age).collect());
        let apost = (!x.lims_post.is_empty()).then(|| x.lims_post.iter().map(|l| l.age).collect());
        let (cell, lib) = model.lib(&features(group, x.s, x.i, x.first_send_slot, x.inflight, reb, nb));
        if xps.is_empty() { out.reb = reb; out.nb = Some(nb); }
        xps.push(Xp { x, reb, apre, apost });
        libs.push((cell, lib));
    }
    out.cell = libs[0].0.clone();
    out.n_lib = libs[0].1.len();
    let n = libs.iter().map(|l| l.1.len()).max().unwrap_or(0);
    if n == 0 { return out; }
    let sells = model.sell_set(win.sell_group.as_deref().unwrap_or(group)).or_else(|| model.sell_set("*")).unwrap_or(&[]);
    let sell_cost = model.sell_cost_of(group) as f64;
    let spend0 = win.spend as i128;
    // the tries in signing order (pos, then fee: the prototype's sorted tuples) and their running fee sum
    let mut tf: Vec<(i64, u64)> = win.tries.iter().map(|t| (pos(t.s, t.i, 9), t.fee)).collect();
    tf.sort();
    let tpos: Vec<i64> = tf.iter().map(|x| x.0).collect();
    let mut cum: Vec<i64> = vec![0];
    for (_, f) in &tf { let l = *cum.last().unwrap(); cum.push(l + *f as i64); }
    let tpsl = match win.tpsl { None => model.tpsl, Some(x) => x };
    let (mut nets, mut gross, mut bills, mut isf) = (Vec::with_capacity(n), Vec::new(), Vec::with_capacity(n), Vec::with_capacity(n));
    let mut fill_at: Vec<(u64, i64, u64, i64)> = Vec::new();
    let (mut cau, mut pla): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    for j in 0..n {
        let mut filled = None;
        for (xp, (_, lib)) in xps.iter().zip(libs.iter()) {
            if lib.is_empty() { continue; }
            filled = try_fill(cv, &lib[j % lib.len()], xp, model, valid);
            if let Some(f) = filled { fill_at.push((xp.x.s, xp.x.i, f.0, f.1)); break; }
        }
        let Some((s, i, p, st, ix)) = filled else { nets.push(-full_bill); bills.push(full_bill); isf.push(false); continue };
        // the filling try's own spend (MC1's tier); every other arm: the window's
        let spend = win.spends.as_ref().and_then(|v| v.get(ix)).map_or(spend0, |x| *x as i128);
        let (sol_in, tok) = buy_tokens(st.0, st.1, spend);
        let k0 = cv.k_before(p);
        let nb_ = tpos.partition_point(|&x| x < p);
        let c = cum[nb_] as f64;
        let bill = lr * 0f64.max(c - c / (nb_.max(1) as f64));
        let sl = sell_choice(model, group, sells, s, i);
        let shifted: Vec<(i64, i64)>;
        let sl: &[(i64, i64)] = if win.sell_shift != 0 {
            shifted = sl.iter().map(|&(ds, x)| if ds > 0 { (ds + win.sell_shift, x) } else { (win.sell_shift, x) }).collect();
            &shifted
        } else { sl };
        let mut sp: Vec<i64> = sl.iter().map(|&(ds, x)| if ds == 0 { pos(s, i + 1i64.max(x), 0) } else { pos((s as i64 + ds) as u64, x, 0) }).collect();
        sp.sort();
        let (mut vs, mut vt) = (st.0 + sol_in, st.1 - tok);
        let mut kk = k0;
        let mut vals: Vec<f64> = Vec::with_capacity(sp.len());
        let (mut tp_at, mut tp_val): (Option<i64>, i128) = (None, 0);
        if let (Some((tp, slx)), Some(&last)) = (tpsl, sp.last()) {
            // the arm's value exit: after every other trade until the last sell landing, value = sell net / spend; >= 1 + tp or <= 1 - sl
            // sells at once: the sell lands behind the next other trade (MODELLED latency)
            let n_ = cv.len();
            let mut k = (k0 + 1) as usize;
            let (mut v_s, mut v_t) = (vs, vt);
            let mut hit: Option<usize> = None;
            while k < n_ && cv.pos[k] < last {
                if !cv.ours[k] {
                    let r = cv.replay(k as i64 - 1, (v_s, v_t), cv.pos[k] + 1);
                    v_s = r.0; v_t = r.1;
                    match hit {
                        None => {
                            let val = sell_net(v_s, v_t, tok).0 as f64 / spend as f64;
                            if val >= 1.0 + tp || val <= 1.0 - slx { hit = Some(k); }
                        }
                        Some(h) if k > h => { tp_at = Some(cv.pos[h]); tp_val = sell_net(v_s, v_t, tok).0; break; }
                        _ => {}
                    }
                }
                k += 1;
            }
            if let (Some(h), None) = (hit, tp_at) { tp_at = Some(cv.pos[h]); tp_val = sell_net(v_s, v_t, tok).0; }
        }
        for &q in &sp {
            if tp_at.is_some_and(|t| q > t) { vals.push(tp_val as f64); continue; }
            let r = cv.replay(kk, (vs, vt), q);
            vs = r.0; vt = r.1;
            kk = cv.k_before(q);
            vals.push(sell_net(vs, vt, tok).0 as f64);
        }
        let g = np_mean(&vals) - spend as f64;
        nets.push(g - win.buy_cost - sell_cost - ATA_NET - bill);
        // dip93: the same fill with our SOL in place of the first buys behind it, both without the failed tries' bill
        if win.caut {
            let c = sale_eat(cv, (st.0 + sol_in, st.1 - tok), tok, spend, k0, &sp, tpsl, sol_in);
            pla.push(g - win.buy_cost - sell_cost - ATA_NET);
            cau.push(c - spend as f64 - win.buy_cost - sell_cost - ATA_NET);
        }
        gross.push(g); bills.push(bill); isf.push(true);
    }
    out.paths = n;
    out.f = isf.iter().filter(|x| **x).count() as f64 / n as f64;
    out.e_net = np_mean(&nets);
    out.var = np_var(&nets);
    out.bill = np_mean(&bills);
    out.e_gross = if gross.is_empty() { 0.0 } else { np_sum(&gross) / n as f64 };
    if !gross.is_empty() {
        let fn_: Vec<f64> = (0..n).filter(|&k| isf[k]).map(|k| nets[k]).collect();
        let cn = np_mean(&fn_);
        out.cond_net = Some(cn);
        let sg = np_sign(cn);
        let same: Vec<f64> = fn_.iter().map(|x| if np_sign(*x) == sg { 1.0 } else { 0.0 }).collect();
        out.sgn_impl = Some(np_mean(&same));
        out.cond_gross = Some(np_mean(&gross));
        let offs: Vec<f64> = fill_at.iter().map(|&(cs_, ci_, fs, fi)| ((fs as i64 - cs_ as i64) * 100_000 + if fs == cs_ { fi - ci_ } else { fi }) as f64).collect();
        out.fill_off_med = Some(np_median(&offs));
        let (c0s, c0i) = (win.cs[0].s, win.cs[0].i);
        out.fill_cross2 = Some(fill_at.iter().filter(|&&(cs_, ci_, _, _)| (cs_, ci_) != (c0s, c0i)).count() as f64 / n as f64);
    }
    if !cau.is_empty() { let sq: Vec<f64> = cau.iter().map(|x| x * x).collect(); out.caut = Some((np_mean(&pla), np_mean(&cau), np_mean(&sq))); }
    out.path_net = nets;
    out.path_fill = isf;
    out
}

/// the sell landing set for a buy at (s, i): the group's set, by the buy's block index and its slot's place in the leader's 4-slot run
/// (LM-v2), the arm's own sells first; the pooled position cells only for an arm without its own (or T2 / RA, whose own ARE the pooled)
fn sell_choice<'a>(model: &'a Model, group: &str, sells: &'a [(i64, i64)], s: u64, i: i64) -> &'a [(i64, i64)] {
    if !model.sell_by_buy_idx { return sells; }
    let bk = if i < 150 { "b0" } else if i < 400 { "b1" } else { "b2" };
    let own = model.sell_set(group).is_some() && group != "t2" && group != "rearm";
    let mut sl = model.sell_set(&format!("{group}|{bk}")).unwrap_or(sells);
    if model.sell_by_slot_pos {
        let pm = format!("|p{}", s % 4);
        sl = match model.sell_set(&format!("{group}|{bk}{pm}")) {
            Some(x) => x,
            None => if own { sl } else { model.sell_set(&format!("*|{bk}{pm}")).unwrap_or(sl) },
        };
    }
    sl
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numpy_semantics() {
        // np.sum of 1..=50 and of a mixed-sign list (exact integers: any order gives the same; the shape is the point)
        let a: Vec<f64> = (1..=50).map(|x| x as f64).collect();
        assert_eq!(np_sum(&a), 1275.0);
        assert_eq!(np_mean(&[1.0, 2.0, 3.0, 4.0]), 2.5);
        assert_eq!(np_var(&[1.0, 2.0, 3.0, 4.0]), 1.25);
        assert_eq!(np_median(&[3.0, 1.0, 2.0, 10.0]), 2.5);
        assert_eq!(py_round(2.5), 2);
        assert_eq!(py_round(3.5), 4);
        assert_eq!(py_round(-0.5), 0);
        assert_eq!(off_to_si(10, 5, 7), (10, 12));
        assert_eq!(off_to_si(10, 5, 200_030), (12, 30));
    }
    #[test]
    fn curve_maths_match_the_pump_program() {
        // 30 vSOL / 1.073e15 vtok, a 0.85 SOL spend: sol_in = spend / 1.0125 floored; tokens out minus one raw unit
        let (vs, vt) = (30_000_000_000i128, 1_073_000_000_000_000i128);
        let (si, tok) = buy_tokens(vs, vt, 850_000_000);
        assert_eq!(si, 839_506_172);
        assert_eq!(tok, vt - (vs * vt) / (vs + si) - 1);
        let (net, so) = sell_net(vs + si, vt - tok, tok);
        assert!(so <= si && net == so - (so * 125 + 9999) / 10000);
    }

    /// dip93: the cautious sale: with nothing to eat it is paper_window's own walk; our SOL takes the place of the first buys behind us only
    #[test]
    fn dip93_cautious_sale_and_replay() {
        let (v0, t0) = (40_000_000_000i128, 32_190_005_730_000_000i128 / 40);
        let mut d = MintTape::default();
        let (mut vs, mut vt) = (v0, t0);
        let mut put = |d: &mut MintTape, s: u64, i: i64, buy: bool, x: i128| {
            let (sol, tok) = if buy { let t = vt - (vs * vt).div_euclid(vs + x); vs += x; vt -= t; (x, t) } else { let so = (vs * x).div_euclid(vt + x); vs -= so; vt += x; (so, x) };
            d.push(s, i, 0, buy, sol as u64, tok as u64, vs as u64, vt as u64, false, 1, 0, 0);
        };
        put(&mut d, 100, 5, true, 1);                     // the state we buy at
        put(&mut d, 100, 9, true, 300_000_000);           // the first buys behind us
        put(&mut d, 100, 12, true, 400_000_000);
        put(&mut d, 101, 3, false, 1_000_000_000_000);    // a sell
        put(&mut d, 101, 8, true, 900_000_000);
        let st = (d.vs[0] as i128, d.vt[0] as i128);
        let end = pos(102, 0, 0);
        let mut left = 0; assert_eq!(d.replay_eat(0, st, end, &mut left), d.replay(0, st, end));
        // 490 mSOL of ours: the first buy is gone, the second keeps 210
        let mut left = 490_000_000i128;
        let a = d.replay_eat(0, st, pos(100, 12, 9), &mut left);
        assert_eq!((left, a.0), (0, st.0 + 210_000_000));
        let mut left = 5_000_000_000i128;
        let b = d.replay_eat(0, st, end, &mut left);
        assert!(left == 3_400_000_000 && b.0 < st.0, "only the sell is left");
        // the sale: eat 0 = the plain value; cautious less; each with and without the value exit
        let spend = 490_000_000i128;
        let (sin, tok) = buy_tokens(st.0, st.1, spend);
        let (s1, sp) = ((st.0 + sin, st.1 - tok), [pos(101, 5, 0), end]);
        for tpsl in [None, Some((0.02, 0.2)), Some((0.5, 0.0001))] {
            let plain = sale_eat(&d, s1, tok, spend, 0, &sp, tpsl, 0);
            if tpsl.is_none() {
                let v: Vec<f64> = sp.iter().map(|q| { let r = d.replay(0, s1, *q); sell_net(r.0, r.1, tok).0 as f64 }).collect();
                assert_eq!(plain, np_mean(&v));
            }
            assert!(sale_eat(&d, s1, tok, spend, 0, &sp, tpsl, sin) < plain, "{tpsl:?}");
        }
    }
}
