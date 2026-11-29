// =====================================================================================================================
// dip57 BT1 / BT2 ("busy token" dip pre-send): THE RULE, pure (no clock, no I/O, no engine types but the token tracker and
// the try's limit formula). SPEC: ~/sniper-studies/sniper-w3qvu2/bt/SPEC.md; the reference this file must equal:
// bt/btref.py (plain Python); the vectors: testdata/bt/golden (24 real tokens, 430 states, 300 score rows).
//
//   token state     toktrack::Tracker (per-slot buckets, 500 slots) + here: wallet balances from the trades seen, the holder
//                   count, the last trade (SPEC 4)
//   the 16 inputs   `features` (SPEC 4 table; a window of w slots = slots s - w ..= s, the state's own slot included)
//   BT1             four counters (bs15 >= 4, ss5 >= 0.75, nb2 >= 6, nb150 <= 180)                       (SPEC 5)
//   BT2             score(x) >= cut: `Model` = the preload's trees, inputs rounded to 32-bit first       (SPEC 5, 11)
//   arm timing      a state = the token right after the LAST trade of an active slot s. It is judged when slot s is complete
//                   (`clock(n)`, n > s: the executed feed entered slot n) and arms slots s+1, s+2. The first slot the token
//                   trades in again ends the window with that slot; that slot's close is judged afresh    (SPEC 6)
//   the try         pl::limit_min_out(ref_vsol, ref_vtok, spend, fr, 0.0784); slot deadline = the armed slot (SPEC 7)
//   the paper       `paper_fill`: rows +10 / +20 / +40 positions behind the dump and the next slot, 0.35 and 0.5 SOL,
//                   standard replay and crowding stress, sold at the start of fill slot + 6               (SPEC 10)
//   one position    per token, on paper: a row-20 fill of the run's size keeps the token until fill slot + 6. THREE
//                   sequences are kept: BT1 alone, BT2 alone, either rule (the spec's `paper_pos` = the last one)
//
// dip60 HOLDERS AT THE ARM (`Hold`, `HCfg`): per token each wallet's net token balance from the curve trades seen (buys - sells,
//   clamped >= 0 when read; our own wallet(s) left out; the curve account is never a trader) and its first-buy slot; the creator
//   (when the create named one). At every arm: top1 / top3 = the largest / 3 largest balances, bund = the balances of the wallets
//   whose first buy was in the create slot, dev = the creator's, as % of the 1e9-token supply (1e15 raw); age = state slot - create
//   slot. The skip per kind (`HCfg::skip`: holder, bundle, age; 0 = off) goes with the plan to the main loop (the live arm is
//   skipped, live_skip = the key); the paper is NOT filtered (it keeps every window, marked "skip"); each sequence also counts the
//   skipped windows and their +20 cells ("hskip"). Every window / paper record carries "hold" and "would_skip" (at the study's
//   values BT1 holder 20 / bundle 30, BT2 off) whatever the flags
//
// dip62h THE CREATOR-EXIT ANNOTATION (`CrX`, `crexit`; LOG ONLY: it decides nothing). Per token the holder snapshot (dev %, bund %)
//   of every armed state is kept by slot (`Ext::crh`, the newest CR_KEEP). With it on (`Core::crx` Some), each arm gets a verdict:
//   "would" = for dev or bund: its max over the snapshots of the last N slots BEFORE the state (slots s - N ..= s - 1; the state's own
//   slot never counts) >= A % AND its value now <= B % (study sniper-btcreatorexit1128 abs_any_A20_B5_N20; dev unknown = 0). The
//   verdict goes with the plan and into the window / paper records ("crexit"); off = no field (every record dip62g's)
//
// `Core` is the worker's brain (the thread "bt" of ps57_bt.rs; inline in the tests): trades in block order and one clock per
// executed slot in; window / paper records, the plans for the live path and the counters out.
// =====================================================================================================================
use crate::presend_live as pl;
use crate::toktrack::{self, Pk, TrackCfg, Tracker};
use rustc_hash::FxHashMap;
use serde::Serialize;

/// pump's fee rate on a buy and on a sell (the paper's)
pub const FEE: f64 = 0.0125;
/// virtual SOL x virtual tokens of a standard curve (lamports x raw token units)
pub const K_STD: f64 = 3.219e25;
/// the try fills when the curve's virtual SOL <= close x (1 - 0.04) = a PRICE drop of 1 - 0.96^2
pub const DROP_CURVE: f64 = 0.04;
pub const DROP_PRICE: f64 = 0.0784;
/// dip59: the entry limit as a CURVE FRACTION of the close (per kind; 0.96 = dip58 exactly) and its allowed range
pub const LIM_REF: f64 = 0.96;
pub const LIM_MIN: f64 = 0.85;
pub const LIM_MAX: f64 = 0.99;
/// the try's PRICE drop of a curve fraction (0.96 -> DROP_PRICE exactly, the dip58 constant)
#[inline]
pub fn drop_of(lim: f64) -> f64 { if lim == LIM_REF { DROP_PRICE } else { 1.0 - lim * lim } }
/// the paper's curve fraction (0.96 -> 1 - DROP_CURVE exactly, as dip58 computes it)
#[inline]
pub fn curve_of(lim: f64) -> f64 { if lim == LIM_REF { 1.0 - DROP_CURVE } else { lim } }
/// a usable limit (a curve fraction in LIM_MIN ..= LIM_MAX)
pub fn lim_ok(x: f64) -> bool { x.is_finite() && (LIM_MIN..=LIM_MAX).contains(&x) }
pub const UNTRADE_V: f64 = 100_000_000_000.0;
/// slots since the token's create; older tokens are never armed
pub const MAX_AGE: u64 = 7200;
/// slots of trades kept (the longest window any input uses)
pub const KEEP: u64 = 500;
/// the 16 inputs, in the order of `features` (the first 14 = the model's default order)
pub const NAMES: [&str; 16] = ["nhold", "vsol", "bs15", "age", "bs2", "hour", "ss2", "pmn150", "nb2", "ss0", "tr_bal", "nb500", "nb50", "bs150", "ss5", "nb150"];
pub const NF: usize = 16;
const I_BS15: usize = 2;
const I_NB2: usize = 8;
const I_SS5: usize = 14;
const I_NB150: usize = 15;
/// the paper's landing rows: positions behind the dump in its slot; -1 = the next slot
pub const ROWS: [i32; 4] = [10, 20, 40, -1];
pub const ROW20: usize = 1;
pub const SIZES: [u64; 2] = [350_000_000, 500_000_000];
/// the paper's bill: a landed failed try, a landed buy + sell (lamports)
pub const FAIL_FEE: u64 = 5_110;
pub const TRIP_FEE: u64 = 3_600_000;
/// the preload format this build reads
pub const PRELOAD_V: u64 = 1;
/// the self-test's tolerance
pub const SELFTEST_TOL: f64 = 1e-9;

/// x rounded to the nearest 32-bit float
#[inline]
pub fn f32r(x: f64) -> f64 { x as f32 as f64 }

/// dip60: the token supply in raw units (1e9 tokens x 1e6)
pub const SUPPLY: f64 = 1e15;
/// dip60: the holders of a token at an arm (% of the supply; `dev` None = creator unknown; age in slots). dip60 (btfilt2): `nfp` = the
/// FP-NOBOT cohort wallets (ours out) that traded the token in slots [s - fpnb slots, s] (None: no bot list); the creator; its BT
/// ledger (our closed BT positions on its tokens: count, realized net lamports); the curve (lamports) and the PKT hour of the state
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Hold { pub top1: f64, pub top3: f64, pub bund: f64, pub dev: Option<f64>, pub age: u64,
    pub nfp: Option<u64>, pub creator: Option<Pk>, pub led: (u64, i64), pub vsol: u64, pub hour: u64 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
impl Hold {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"top1": r4(self.top1), "top3": r4(self.top3), "bund": r4(self.bund), "dev": self.dev.map(r4), "age": self.age, "nfp100": self.nfp, "creator": self.creator.as_ref().map(b58),
            "ledger": {"n": self.led.0, "net": self.led.1, "net_sol": self.led.1 as f64 / 1e9}, "vsol": self.vsol as f64 / 1e9, "hour": self.hour})
    }
}
/// dip60: one kind's holder skip (0 = that part off; all 0 = off = dip59). btfilt2: the bot-depth gate (fewer than `min_fpnb` cohort
/// bots traded the token in the window) and the creator ledger (>= `cr_n` of our BT positions on the creator summing to <= -`cr_sol` SOL)
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize)]
pub struct HCfg { pub holder: f64, pub bundle: f64, pub min_age: u64, pub min_fpnb: u64, pub cr_n: u64, pub cr_sol: f64 }
/// dip60: the skip keys (live_skip / "skip")
pub const H_KEYS: [&str; 5] = ["bt_holder", "bt_bundle", "bt_age", "bt_fpnb", "bt_cr_loss"];
/// dip60: the bot-depth window's default (slots back from the state, the state's slot included)
pub const FP_SLOTS: u64 = 100;
impl HCfg {
    pub const OFF: HCfg = HCfg { holder: 0.0, bundle: 0.0, min_age: 0, min_fpnb: 0, cr_n: 0, cr_sol: 0.0 };
    /// the studies' values (sniper-btfilt + btfilt2 S3): BT1 holder 20 / bundle 30 / >= 2 cohort bots / creator 1:0.02; BT2 creator 1:0.02
    pub const REC: [HCfg; 2] = [HCfg { holder: 20.0, bundle: 30.0, min_age: 0, min_fpnb: 2, cr_n: 1, cr_sol: 0.02 }, HCfg { holder: 0.0, bundle: 0.0, min_age: 0, min_fpnb: 0, cr_n: 1, cr_sol: 0.02 }];
    pub fn on(&self) -> bool { *self != HCfg::OFF }
    /// the key that skips this arm (holder, bundle, age, bot depth, creator ledger)
    pub fn skip(&self, h: &Hold) -> Option<&'static str> {
        if self.holder > 0.0 && h.top1 >= self.holder { return Some(H_KEYS[0]); }
        if self.bundle > 0.0 && h.bund >= self.bundle { return Some(H_KEYS[1]); }
        if h.age < self.min_age { return Some(H_KEYS[2]); }
        if self.min_fpnb > 0 && h.nfp.is_some_and(|n| n < self.min_fpnb) { return Some(H_KEYS[3]); }
        if self.cr_n > 0 && h.led.0 >= self.cr_n && (h.led.1 as f64) <= -(self.cr_sol * 1e9).round() { return Some(H_KEYS[4]); }
        None
    }
    pub fn cr_txt(&self) -> String { if self.cr_n == 0 { "0".into() } else { format!("{}:{}", self.cr_n, self.cr_sol) } }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"max_holder_pct": self.holder, "max_bundle_pct": self.bundle, "min_age_slots": self.min_age, "min_fpnb_bots": self.min_fpnb, "cr_loss": self.cr_txt()})
    }
}
/// dip60: a creator-ledger value "N:SOL" (N 1..20 positions, SOL in (0, 5]) or 0 / "0" (off) -> (N, SOL)
pub fn cr_parse(x: &serde_json::Value) -> Result<(u64, f64), String> {
    if x.as_f64() == Some(0.0) || x.as_str() == Some("0") || x.as_str() == Some("off") { return Ok((0, 0.0)); }
    let bad = || format!("{x} (N:SOL, positions 1..20, realized sum SOL in (0, 5], e.g. \"1:0.02\"; 0 = off)");
    let s = x.as_str().ok_or_else(bad)?;
    let (n, v) = s.split_once(':').ok_or_else(bad)?;
    let (n, v): (u64, f64) = (n.trim().parse().map_err(|_| bad())?, v.trim().parse().map_err(|_| bad())?);
    if !(1..=20).contains(&n) || !(v > 0.0 && v <= 5.0) { return Err(bad()); }
    Ok((n, v))
}
/// dip60: the per-kind skips of an arm (None for a kind that did not arm it)
pub fn skips_of(hc: &[HCfg; 2], arm: &[bool; 2], h: &Hold) -> [Option<&'static str>; 2] { [0, 1].map(|k| if arm[k] { hc[k].skip(h) } else { None }) }
/// dip60: a window is skipped for the "either" sequence / the live arm when every kind that armed it is skipped; the key: BT2's first
pub fn skip_all(arm: &[bool; 2], sk: &[Option<&'static str>; 2]) -> Option<&'static str> {
    if (arm[0] && sk[0].is_none()) || (arm[1] && sk[1].is_none()) || !(arm[0] || arm[1]) { return None; }
    sk[1].or(sk[0])
}
/// dip60: what the study's values would skip (the record's `would_skip`)
pub fn would_skip(arm: &[bool; 2], h: &Hold) -> Option<&'static str> { skip_all(arm, &skips_of(&HCfg::REC, arm, h)) }

/// dip62h: the creator-exit rule's values: A = the high (%), B = the low now (%), N = the look-back (slots before the state)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CrX { pub a: f64, pub b: f64, pub n: u64 }
/// dip62h: the snapshots kept per token (the newest) and the look-back's ceiling
pub const CR_KEEP: usize = 64;
pub const CR_N_MAX: u64 = 400;
impl CrX {
    /// the study's best (abs_any_A20_B5_N20)
    pub const DEF: CrX = CrX { a: 20.0, b: 5.0, n: 20 };
    pub fn txt(&self) -> String { format!("{}:{}:{}", self.a, self.b, self.n) }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"a": self.a, "b": self.b, "n": self.n}) }
    /// "A:B:N" (A in (0, 100], B in [0, A), N 1..=CR_N_MAX) or "on" (the study's 20:5:20)
    pub fn parse(s: &str) -> Result<CrX, String> {
        let s = s.trim();
        if s == "on" { return Ok(CrX::DEF); }
        let bad = || format!("{s} (A:B:N = high %, low % now, slots back, e.g. 20:5:20; A in (0, 100], B in [0, A), N 1..{CR_N_MAX}; or \"on\" = 20:5:20)");
        let v: Vec<&str> = s.split(':').map(str::trim).collect();
        if v.len() != 3 { return Err(bad()); }
        let (a, b, n): (f64, f64, u64) = (v[0].parse().map_err(|_| bad())?, v[1].parse().map_err(|_| bad())?, v[2].parse().map_err(|_| bad())?);
        if !(a.is_finite() && a > 0.0 && a <= 100.0 && b.is_finite() && b >= 0.0 && b < a && (1..=CR_N_MAX).contains(&n)) { return Err(bad()); }
        Ok(CrX { a, b, n })
    }
}
/// dip62h: one arm's verdict. `by` = the field that fired ("dev" first, then "bund"); max_* = None without a snapshot in the look-back;
/// `pts` = the snapshots in it
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct CrV { pub would: bool, pub by: Option<&'static str>, pub max_dev: Option<f64>, pub max_bund: Option<f64>, pub dev: f64, pub bund: f64, pub n: u64, pub pts: u32 }
impl CrV {
    /// the record's "crexit": {would, max, now (the firing field's; else the field with the higher max), n, pts, by, dev, bund}
    pub fn json(&self) -> serde_json::Value {
        let use_bund = match self.by { Some(b) => b == "bund", None => self.max_bund.unwrap_or(0.0) > self.max_dev.unwrap_or(0.0) };
        let (mx, now) = if use_bund { (self.max_bund, self.bund) } else { (self.max_dev, self.dev) };
        serde_json::json!({"would": self.would, "max": mx.map(r4), "now": r4(now), "n": self.n, "pts": self.pts, "by": self.by,
            "dev": {"max": self.max_dev.map(r4), "now": r4(self.dev)}, "bund": {"max": self.max_bund.map(r4), "now": r4(self.bund)}})
    }
}
/// dip62h THE RULE (pure): `hist` = the token's snapshots (slot, dev %, bund %) sorted by slot; the state at slot `s` with dev / bund now.
/// Only snapshots of slots s - N ..= s - 1 count (no look-ahead, not the state's own slot)
pub fn crexit(hist: &[(u64, f64, f64)], s: u64, dev: f64, bund: f64, c: &CrX) -> CrV {
    let lo = s.saturating_sub(c.n);
    let (mut md, mut mb, mut pts) = (None::<f64>, None::<f64>, 0u32);
    for &(sl, d, b) in hist.iter() {
        if sl < lo || sl >= s { continue; }
        pts += 1;
        md = Some(md.map_or(d, |x| x.max(d)));
        mb = Some(mb.map_or(b, |x| x.max(b)));
    }
    let fd = md.is_some_and(|m| m >= c.a) && dev <= c.b;
    let fb = mb.is_some_and(|m| m >= c.a) && bund <= c.b;
    CrV { would: fd || fb, by: if fd { Some("dev") } else if fb { Some("bund") } else { None }, max_dev: md, max_bund: mb, dev, bund, n: c.n, pts }
}
/// dip62h: a state's snapshot into the token's history (sorted by slot; the same slot is replaced; the newest CR_KEEP kept)
pub fn cr_push(hist: &mut Vec<(u64, f64, f64)>, s: u64, dev: f64, bund: f64) {
    match hist.iter().position(|x| x.0 >= s) {
        Some(i) if hist[i].0 == s => hist[i] = (s, dev, bund),
        Some(i) => hist.insert(i, (s, dev, bund)),
        None => hist.push((s, dev, bund)),
    }
    if hist.len() > CR_KEEP { let k = hist.len() - CR_KEEP; hist.drain(..k); }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Bt1 { pub bs15_min: f64, pub ss5_min: f64, pub nb2_min: f64, pub nb150_max: f64 }
impl Bt1 {
    pub const V1: Bt1 = Bt1 { bs15_min: 4.0, ss5_min: 0.75, nb2_min: 6.0, nb150_max: 180.0 };
    /// SPEC 5 (the age test is the tracker's: a state older than MAX_AGE does not exist)
    #[inline]
    pub fn pass(&self, x: &[f64; NF]) -> bool { x[I_BS15] >= self.bs15_min && x[I_SS5] >= self.ss5_min && x[I_NB2] >= self.nb2_min && x[I_NB150] <= self.nb150_max }
    fn from_json(v: &serde_json::Value) -> Option<Bt1> {
        let g = |k: &str| v.get(k).and_then(|x| x.as_f64()).filter(|x| x.is_finite() && *x >= 0.0);
        Some(Bt1 { bs15_min: g("bs15_min")?, ss5_min: g("ss5_min")?, nb2_min: g("nb2_min")?, nb150_max: g("nb150_max")? })
    }
}

#[derive(Clone, Debug)]
struct Tree { f: Vec<i32>, t: Vec<f64>, l: Vec<u32>, r: Vec<u32>, v: Vec<f64> }

/// the exported BT2 model (SPEC 11): score = base + the leaf reached in each tree; at a node go left when x[f] <= t
#[derive(Clone, Debug)]
pub struct Model {
    pub features: Vec<String>,
    /// per model input: its place in the 16 inputs
    ix: Vec<usize>,
    pub base: f64,
    trees: Vec<Tree>,
}

impl Model {
    /// `features` = the preload's list (mapped by NAME), `m` = {"base", "trees": [{"f","t","l","r","v"}]}. Err: why the model is unusable
    pub fn from_parts(features: &serde_json::Value, m: &serde_json::Value) -> Result<Model, String> {
        let names: Vec<String> = features.as_array().ok_or("\"features\" is not a list")?.iter().map(|x| x.as_str().map(String::from).ok_or("a feature name is not text")).collect::<Result<_, _>>()?;
        if names.is_empty() || names.len() > 64 { return Err(format!("{} features", names.len())); }
        let ix: Vec<usize> = names.iter().map(|n| NAMES.iter().position(|k| k == n).ok_or(format!("unknown input \"{n}\""))).collect::<Result<_, _>>()?;
        let base = m.get("base").and_then(|x| x.as_f64()).filter(|x| x.is_finite()).ok_or("no \"base\"")?;
        let ts = m.get("trees").and_then(|x| x.as_array()).ok_or("no \"trees\"")?;
        if ts.is_empty() || ts.len() > 5000 { return Err(format!("{} trees", ts.len())); }
        let mut trees = Vec::with_capacity(ts.len());
        for (n, t) in ts.iter().enumerate() {
            let arr = |k: &str| t.get(k).and_then(|x| x.as_array()).ok_or(format!("tree {n}: no \"{k}\""));
            let f: Vec<i32> = arr("f")?.iter().map(|x| x.as_i64().filter(|v| (-1_000_000..=1_000_000).contains(v)).map(|v| v as i32).ok_or(format!("tree {n}: a bad \"f\""))).collect::<Result<_, _>>()?;
            let tt: Vec<f64> = arr("t")?.iter().map(|x| x.as_f64().filter(|v| v.is_finite()).ok_or(format!("tree {n}: a bad \"t\""))).collect::<Result<_, _>>()?;
            let l: Vec<u32> = arr("l")?.iter().map(|x| x.as_u64().filter(|v| *v < 1_000_000).map(|v| v as u32).ok_or(format!("tree {n}: a bad \"l\""))).collect::<Result<_, _>>()?;
            let r: Vec<u32> = arr("r")?.iter().map(|x| x.as_u64().filter(|v| *v < 1_000_000).map(|v| v as u32).ok_or(format!("tree {n}: a bad \"r\""))).collect::<Result<_, _>>()?;
            let v: Vec<f64> = arr("v")?.iter().map(|x| x.as_f64().filter(|v| v.is_finite()).ok_or(format!("tree {n}: a bad \"v\""))).collect::<Result<_, _>>()?;
            let k = f.len();
            if k == 0 || tt.len() != k || l.len() != k || r.len() != k || v.len() != k { return Err(format!("tree {n}: its lists differ in length")); }
            for i in 0..k {
                if f[i] < 0 { continue; }
                // an inner node: a known input, children further down the list (so every walk ends)
                if f[i] as usize >= ix.len() || (l[i] as usize) <= i || (r[i] as usize) <= i || l[i] as usize >= k || r[i] as usize >= k { return Err(format!("tree {n}: node {i} is malformed")); }
            }
            trees.push(Tree { f, t: tt, l, r, v });
        }
        Ok(Model { features: names, ix, base, trees })
    }
    pub fn trees(&self) -> usize { self.trees.len() }
    /// the score of a row given in the model's own input order (rounded to 32-bit first)
    pub fn score_vec(&self, x: &[f64]) -> f64 {
        debug_assert_eq!(x.len(), self.ix.len());
        let mut xs = [0f64; 64];
        for (i, v) in x.iter().enumerate().take(64) { xs[i] = f32r(*v); }
        self.walk(&xs)
    }
    /// the score of a state's 16 inputs
    pub fn score(&self, x: &[f64; NF]) -> f64 {
        let mut xs = [0f64; 64];
        for (i, j) in self.ix.iter().enumerate() { xs[i] = f32r(x[*j]); }
        self.walk(&xs)
    }
    /// the model's inputs of a state, as scored (32-bit values, the model's order)
    pub fn inputs(&self, x: &[f64; NF]) -> Vec<f64> { self.ix.iter().map(|j| f32r(x[*j])).collect() }
    #[inline]
    fn walk(&self, xs: &[f64; 64]) -> f64 {
        let mut s = self.base;
        for t in &self.trees {
            let mut i = 0usize;
            while t.f[i] >= 0 { i = if xs[t.f[i] as usize] <= t.t[i] { t.l[i] } else { t.r[i] } as usize; }
            s += t.v[i];
        }
        s
    }
}

/// the preload file as the engine takes it (SPEC 11)
#[derive(Clone, Debug)]
pub struct Preload {
    pub built: f64, pub built_pkt: String, pub last_slot: u64, pub fit_days: Vec<String>, pub rows: u64, pub features: Vec<String>,
    pub cut: f64,
    /// the preload's BT1 numbers (None: absent / unusable -> the built-in ones)
    pub bt1: Option<Bt1>,
    /// the BT2 model; None: refused, `model_err` = (the code "bt2_bad_preload" | "bt2_selftest", why)
    pub model: Option<Model>,
    pub model_err: Option<(&'static str, String)>,
    pub trees: usize, pub selftest_n: usize, pub selftest_max: f64,
}

/// parse and check a preload. Err: not a BT preload at all (nothing of it is used). A bad MODEL is not an Err: BT1's numbers
/// still count, `model` is None and `model_err` says why
pub fn preload_json(txt: &str) -> Result<Preload, String> {
    let v: serde_json::Value = serde_json::from_str(txt).map_err(|e| format!("bad JSON: {e}"))?;
    if !v.is_object() { return Err("not an object".into()); }
    if v.get("bt_preload").and_then(|x| x.as_u64()) != Some(PRELOAD_V) { return Err(format!("not a BT preload (\"bt_preload\" must be {PRELOAD_V})")); }
    let built = v.get("built").and_then(|x| x.as_f64()).filter(|x| x.is_finite() && *x > 1.0e9).ok_or("no \"built\" time")?;
    let last_slot = v.get("last_slot").and_then(|x| x.as_u64()).filter(|x| *x > 0).ok_or("no \"last_slot\"")?;
    let features: Vec<String> = v.get("features").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let fit_days: Vec<String> = v.get("fit_days").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let mut p = Preload { built, built_pkt: v.get("built_pkt").and_then(|x| x.as_str()).unwrap_or("").to_string(), last_slot, fit_days, rows: v.get("rows").and_then(|x| x.as_u64()).unwrap_or(0), features,
        cut: 0.01, bt1: v.get("bt1").and_then(Bt1::from_json), model: None, model_err: None, trees: 0, selftest_n: 0, selftest_max: 0.0 };
    let bad = |p: &mut Preload, why: String| p.model_err = Some(("bt2_bad_preload", why));
    let cut = v.get("cut").and_then(|x| x.as_f64()).filter(|x| x.is_finite() && x.abs() <= 1.0);
    let Some(cut) = cut else { bad(&mut p, "no usable \"cut\"".into()); return Ok(p) };
    p.cut = cut;
    let m = match Model::from_parts(v.get("features").unwrap_or(&serde_json::Value::Null), v.get("model").unwrap_or(&serde_json::Value::Null)) { Ok(m) => m, Err(e) => { bad(&mut p, e); return Ok(p) } };
    p.trees = m.trees();
    // the self-test: every row must reproduce
    let rows = v.get("selftest").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    if rows.is_empty() { p.model_err = Some(("bt2_selftest", "no self-test rows".into())); return Ok(p); }
    let mut worst = 0f64;
    for (i, r) in rows.iter().enumerate() {
        let x: Option<Vec<f64>> = r.get("x").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|y| y.as_f64()).collect());
        let (Some(x), Some(want)) = (x.filter(|x| x.len() == m.features.len()), r.get("score").and_then(|y| y.as_f64())) else { p.model_err = Some(("bt2_selftest", format!("self-test row {i} is malformed"))); return Ok(p) };
        let d = (m.score_vec(&x) - want).abs();
        if !(d <= worst) { worst = d; }
    }
    p.selftest_n = rows.len(); p.selftest_max = worst;
    if !(worst <= SELFTEST_TOL) { p.model_err = Some(("bt2_selftest", format!("the self-test differs by {worst:.3e} (> {SELFTEST_TOL:.0e}) on {} rows", rows.len()))); return Ok(p); }
    p.model = Some(m);
    Ok(p)
}

/// one trade of a token as the paper replays it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ev { pub slot: u64, pub idx: u32, pub k: u16, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64 }
impl Ev { #[inline] fn pos(&self) -> (u64, u32, u16) { (self.slot, self.idx, self.k) } }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row { /// in the dump's slot, behind every trade of the token whose tx index <= the dump's + n
    Pos(u32),
    /// d slots later, behind the trades of that slot whose tx index < the dump's
    Slot(u64) }
pub fn row_of(r: i32) -> Row { if r < 0 { Row::Slot((-r) as u64) } else { Row::Pos(r as u32) } }

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Cell { pub fill: bool, pub fill_slot: u64, pub vsol: f64, pub tokens: u64, pub exit_slot: u64, pub pnl: f64 }

/// btref.paper_fill: `ev` = the token's trades in block order, `g` = the dump (the trade that first took the curve to <= close x 0.96),
/// engine buy (`spend` lamports in total), sold at the start of slot (fill slot + timer). pnl in SOL after both pump fees, before tx costs
pub fn paper_fill(ev: &[Ev], g: usize, close_vsol: u64, spend: f64, row: Row, timer: u64, stress: bool) -> Cell { paper_fill_at(ev, g, close_vsol, spend, row, timer, stress, 1.0 - DROP_CURVE) }
/// dip59: the same at curve fraction `frac` of the close (`g` = the dump at THAT limit)
#[allow(clippy::too_many_arguments)]
pub fn paper_fill_at(ev: &[Ev], g: usize, close_vsol: u64, spend: f64, row: Row, timer: u64, stress: bool, frac: f64) -> Cell {
    let e = &ev[g];
    let s = e.slot;
    let lim = (close_vsol as f64 * frac).min(UNTRADE_V - 1.0);
    let mut p = g + 1;
    let eslot = match row {
        Row::Pos(n) => { while p < ev.len() && (ev[p].slot < s || (ev[p].slot == s && ev[p].idx <= e.idx + n)) { p += 1; } s }
        Row::Slot(d) => { while p < ev.len() && (ev[p].slot < s + d || (ev[p].slot == s + d && ev[p].idx < e.idx)) { p += 1; } s + d }
    };
    let vs0 = ev[p - 1].vsol as f64;
    if vs0 > lim { return Cell { fill: false, fill_slot: eslot, vsol: vs0 / 1e9, tokens: 0, exit_slot: 0, pnl: 0.0 }; }
    let vt0 = K_STD / vs0;
    let x = spend / (1.0 + FEE);
    let q = (vt0 * x / (vs0 + x)).floor();
    let mut vs = if stress { vs0 } else { vs0 + x };
    let mut vt = K_STD / vs;
    for t in &ev[p..] {
        if t.slot >= eslot + timer { break; }
        if stress { vs = t.vsol as f64; vt = K_STD / vs; }
        else if t.buy { vs += t.sol as f64; vt = K_STD / vs; }
        else { vt += t.tok as f64; vs = K_STD / vt; }
    }
    let out = (vs - K_STD / (vt + q)) * (1.0 - FEE);
    Cell { fill: true, fill_slot: eslot, vsol: vs0 / 1e9, tokens: q as u64, exit_slot: eslot + timer, pnl: (out - spend) / 1e9 }
}

/// one landed curve trade as the worker gets it
#[derive(Clone, Copy, Debug)]
pub struct Tr { pub slot: u64, pub idx: u32, pub k: u16, pub mint: Pk, pub user: Pk, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64,
    /// block time (unix s; the engine: the receive time), the token's fee rate, the receive time (ns)
    pub bt: u64, pub fr: f64, pub t_ns: u64,
    /// OUR OWN trade (a live fill / its sell): in the token's state as any trade, never in a paper tape (it is not a dump and not a
    /// follower of a paper fill)
    pub own: bool }

/// pump's fee rate of a trade from its event's bps (95 / 30 when the event does not carry them), in 64-bit: 0.0125 exactly as the
/// reference has it (the engine's presend::fee_rate rounds to 32-bit: a min-out 2e-10 apart)
pub fn fee_rate(fbps: u64, cbps: u64) -> f64 { ((if fbps != 0 { fbps } else { 95 }) + (if cbps != 0 { cbps } else { 30 })) as f64 / 1e4 }

#[derive(Clone, Copy, Debug)]
struct Last { slot: u64, idx: u32, k: u16, buy: bool, sol: u64, vsol: u64, vtok: u64, bt: u64, had: u64 }

/// what the rules run on (the hot values of the run)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct P {
    /// BT1 / BT2 judged (mode log or live)
    pub on: [bool; 2],
    /// the BT2 cut in force (the control key, else the preload's)
    pub cut: f64,
    pub k: u64, pub size: u64, pub exit_slots: u64, pub max_windows: u64, pub fail_fee: u64,
}
impl P { pub const V1: P = P { on: [true, true], cut: 0.01, k: 5, size: 350_000_000, exit_slots: 6, max_windows: 3, fail_fee: FAIL_FEE }; }

/// what the main loop knows about an armed state (the window record's live half)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note { pub armed_other: Option<&'static str>, pub other_pos: bool, pub launch: Option<&'static str>, pub bl: Option<String>, pub live_skip: Option<&'static str>, pub w: Option<u64>,
    pub mode: [&'static str; 2] }

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Dump { pub slot: u64, pub idx: u32, pub user: Pk, pub sol: u64, pub vsol: u64 }

/// an armed state's window
#[derive(Clone, Debug)]
pub struct PWin {
    pub s: u64, pub idx: u32, pub arm: [bool; 2], pub score: Option<f64>, pub x: [f64; NF], pub xm: Vec<f64>,
    pub ref_vsol: u64, pub ref_vtok: u64, pub lim_vsol: u64, pub min_out: u64, pub spend: u64, pub fr: f64, pub k: u64,
    /// the first slot after s the token traded in (the window ends with it)
    pub t_slot: Option<u64>,
    pub dump: Option<Dump>,
    /// dip59: the window's limit (curve fraction of the close, its kind's at the arm); the other reference (0.96) when it differs,
    /// its dump; the dumps' tape positions [the active limit's, the reference's]
    pub lim: f64, pub alt: Option<f64>, pub dump2: Option<Dump>, dk: [u16; 2],
    /// the token's trades from the first dump on (the paper's tape; with `alt`: from the earlier of the two dumps); our own trades left out
    evs: Vec<Ev>,
    pub own_n: u32,
    pub late_n: u32, pub late_ms: f64, pub ref_wait_ms: f64,
    /// a paper position was open at this state: [BT1's sequence, BT2's, either rule's]
    pub pp: [bool; 3],
    pub note: Option<Note>,
    /// dip60: the holders at the arm; the skip per kind under the values at the arm
    pub h: Hold, pub skip: [Option<&'static str>; 2],
    /// dip62h: the creator-exit verdict at the arm (None: the annotation is off)
    pub cr: Option<CrV>,
}
impl PWin {
    /// dip60: the skip of sequence q (0 BT1, 1 BT2, 2 either)
    fn skip_q(&self, q: usize) -> Option<&'static str> { if q < 2 { self.skip[q] } else { skip_all(&self.arm, &self.skip) } }
    /// dip60: the record's holder fields (always) and the skip (once a holder value is or was set)
    fn hold_into(&self, j: &mut serde_json::Value, show: bool) {
        j["hold"] = self.h.json();
        j["would_skip"] = would_skip(&self.arm, &self.h).into();
        if show { j["skip"] = skip_all(&self.arm, &self.skip).into(); j["skip_k"] = serde_json::json!({"bt1": self.skip[0], "bt2": self.skip[1]}); }
        // dip62h: only with the annotation on
        if let Some(c) = self.cr { j["crexit"] = c.json(); }
    }
}

impl PWin {
    /// dip59: the dump at the reference limit 0.96 (the window's own when its limit is 0.96)
    pub fn d96(&self) -> Option<Dump> { if self.alt.is_some() { self.dump2 } else { self.dump } }
    /// the tape index of dump j (0 = the window's limit, 1 = the reference): 0 when the tape starts with it (always so at 0.96)
    fn gi(&self, j: usize) -> usize {
        let Some(d) = (if j == 0 { self.dump } else { self.dump2 }) else { return 0 };
        self.evs.iter().position(|e| (e.slot, e.idx, e.k) == (d.slot, d.idx, self.dk[j])).unwrap_or(0)
    }
}
fn cell_json(a: &Cell, b: &Cell) -> serde_json::Value {
    if a.fill { serde_json::json!({"fill": true, "fill_slot": a.fill_slot, "vsol": a.vsol, "tokens": a.tokens, "exit_slot": a.exit_slot, "pnl": a.pnl, "pnl_stress": b.pnl}) }
    else { serde_json::json!({"fill": false, "fill_slot": a.fill_slot, "vsol": a.vsol}) }
}
fn dump_json(d: &Dump) -> serde_json::Value { serde_json::json!({"slot": d.slot, "idx": d.idx, "user": b58(&d.user), "sol": d.sol, "vsol": d.vsol}) }

/// the worker -> the main loop
#[derive(Clone, Debug)]
pub enum Up {
    /// a state armed (or, `upd`: its reference was replaced by a late trade): slots lo ..= hi on the reference
    Plan(Plan),
    /// the armed state is no longer one (a late trade): stop its tries
    Cancel { mint: Pk, s: u64, why: &'static str },
    /// the paper record of a window the main loop armed live
    Paper { mint: Pk, s: u64, w: u64, rec: Box<serde_json::Value> },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan { pub mint: Pk, pub s: u64, pub idx: u32, pub lo: u64, pub hi: u64, pub ref_vsol: u64, pub ref_vtok: u64, pub fr: f64, pub arm: [bool; 2], pub score: Option<f64>, pub upd: bool,
    /// the clock this plan was made at (the executed feed's slot)
    pub n: u64,
    /// dip60: the holders at the arm; the holder skip per kind (None: not skipped / the kind did not arm it)
    pub h: Hold, pub skip: [Option<&'static str>; 2],
    /// dip62h: the creator-exit verdict (None: off)
    pub cr: Option<CrV> }

/// a dump's paper fill waiting for its exit slot
struct Pend { w: PWin, mint: Pk, armed_slots: u64, done_at: u64, opens: [bool; 3] }

/// a wallet on a token: `b` = SPEC 4's balance (the holder count's: floor 0 per sell, out at <= 2%); dip60: `net` = buys - sells
/// (the study's balance, clamped >= 0 when read) and the first buy's slot (u64::MAX: none yet)
#[derive(Clone, Copy, Debug)]
struct Bal { b: u64, net: i64, fb: u64 }
impl Default for Bal { fn default() -> Bal { Bal { b: 0, net: 0, fb: u64::MAX } } }

/// dip60: the holders of a token now (create slot `cs`, state slot `s`), the bot depth (window `fw` slots; None without a list), the
/// creator's ledger
fn hold_of(e: &Ext, cs: u64, s: u64, bots: bool, fw: u64, led: &FxHashMap<Pk, (u64, i64)>) -> Hold {
    let (mut x1, mut x2, mut x3, mut bund, mut dev) = (0i64, 0i64, 0i64, 0i64, 0i64);
    for (u, w) in e.bal.iter() {
        let v = w.net;
        if v <= 0 || e.own.contains(u) { continue; }
        if w.fb == cs { bund += v; }
        if e.creator.as_ref() == Some(u) { dev = v; }
        if v > x1 { x3 = x2; x2 = x1; x1 = v; } else if v > x2 { x3 = x2; x2 = v; } else if v > x3 { x3 = v; }
    }
    let pc = |v: i64| v as f64 / SUPPLY * 100.0;
    let nfp = bots.then(|| {
        let lo = s.saturating_sub(fw);
        let mut ws: Vec<&Pk> = e.fpt.iter().filter(|x| x.0 >= lo && x.0 <= s && !e.own.contains(&x.1)).map(|x| &x.1).collect();
        ws.sort_unstable(); ws.dedup();
        ws.len() as u64
    });
    let l = e.last;
    Hold { top1: pc(x1), top3: pc(x1 + x2 + x3), bund: pc(bund), dev: e.creator.map(|_| pc(dev)), age: s.saturating_sub(cs), nfp, creator: e.creator,
        led: e.creator.and_then(|c| led.get(&c).copied()).unwrap_or((0, 0)), vsol: l.map_or(0, |l| l.vsol), hour: l.map_or(0, |l| ((l.bt + 5 * 3600) / 3600) % 24) }
}

#[derive(Default)]
struct Ext {
    /// the standard-curve test of the first trade (None: no trade yet)
    std: Option<bool>,
    bal: FxHashMap<Pk, Bal>,
    nhold: i64,
    /// dip60: the creator (when the create named one); our own wallets seen trading the token
    creator: Option<Pk>, own: Vec<Pk>,
    /// dip60 (btfilt2): the trades of FP-NOBOT cohort wallets on the token (slot, wallet), the newest KEEP slots
    fpt: Vec<(u64, Pk)>,
    last: Option<Last>,
    fr: f64,
    win: Option<Box<PWin>>,
    /// a paper position is open until this slot: [BT1's sequence, BT2's, either rule's]
    pos_until: [u64; 3],
    pends: Vec<Pend>,
    /// real fills of the other kinds on this token (slot, kind)
    fills: Vec<(u64, &'static str)>,
    dirty: bool,
    /// dip62h: the holder snapshots of the token's armed states (slot, dev %, bund %), sorted, the newest CR_KEEP (kept whether the
    /// annotation is on or not: switching it on mid-run sees the history)
    crh: Vec<(u64, f64, f64)>,
}

/// one sequence's counters (BT1 alone / BT2 alone / either rule), paper positions respected
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Seq {
    pub windows: u64, pub armed_slots: u64, pub tries: u64, pub dumps: u64, pub blocked_pos: u64,
    /// [row][size]: paper fills, their P&L (SOL) standard / crowding stress
    pub fills: [[u64; 2]; 4], pub pnl: [[f64; 2]; 4], pub stress: [[f64; 2]; 4],
    pub ends: [u64; 5],
    /// windows with another kind on the token at the arm; row-20 fills (the run's size) with a real fill of another kind within 10 slots
    pub other: u64, pub other_fills: u64, pub other_pnl: f64,
    /// windows of the first / second armed slot that ended on a dump
    pub gap: [u64; 2],
    /// dip59: the same windows judged at the reference limit 0.96 (= the cells above for a window whose limit is 0.96)
    pub r96: R96,
    /// dip60: the windows the holder skip took (counted in the cells above as before; zero while the skip is off)
    #[serde(skip_serializing_if = "HSk::zero")]
    pub hskip: HSk,
}
/// dip60: a sequence's skipped windows per key (H_KEYS order) and their +20 cells at the run's size (fills, P&L, stress)
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct HSk { pub windows: [u64; 5], pub dumps: u64, pub fills: u64, pub pnl: f64, pub stress: f64 }
impl HSk { pub fn zero(&self) -> bool { *self == HSk::default() } }
/// dip59: a sequence's paper at the reference limit 0.96
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct R96 { pub dumps: u64, pub fills: [[u64; 2]; 4], pub pnl: [[f64; 2]; 4], pub stress: [[f64; 2]; 4] }
impl R96 {
    pub fn net(&self, row: usize, si: usize, tries: u64, fail_fee: u64) -> f64 { self.pnl[row][si] - self.fills[row][si] as f64 * TRIP_FEE as f64 / 1e9 - tries as f64 * fail_fee as f64 / 1e9 }
}
pub const ENDS: [&str; 5] = ["dump", "traded", "expired", "late_state", "mode"];
impl Seq {
    /// NET (SOL) of a row and size: the cells less the trip cost of every fill and the bill of every try
    pub fn net(&self, row: usize, si: usize, fail_fee: u64) -> f64 { self.pnl[row][si] - self.fills[row][si] as f64 * TRIP_FEE as f64 / 1e9 - self.tries as f64 * fail_fee as f64 / 1e9 }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cnt {
    /// [BT1's sequence, BT2's, either rule's]
    pub seq: [Seq; 3],
    pub trades: u64, pub states: u64, pub armed_states: u64, pub slots: u64, pub slots_armed: u64, pub at_once_max: u64, pub over_cap_slots: u64, pub over_cap_token_slots: u64,
    pub late: u64, pub late_old: u64, pub nonstd: u64, pub untradeable: u64, pub win_recs: u64, pub paper_recs: u64, pub plans: u64, pub cancels: u64,
}

pub struct Core {
    pub p: P,
    pub bt1: Bt1,
    pub model: Option<Model>,
    pub track: Tracker,
    ext: FxHashMap<Pk, Ext>,
    /// slots < clock are complete on the executed feed
    pub clock: u64,
    clock_t: u64,
    clock_wait: f64,
    dirty: Vec<Pk>,
    open: Vec<Pk>,
    pend_n: usize,
    pub out: Vec<serde_json::Value>,
    pub ups: Vec<Up>,
    pub cnt: Cnt,
    /// dip59: the entry limit per kind [bt1, bt2] (curve fraction of the close; a window takes its kind's at the arm) and `show`:
    /// the records carry the limits (false while every limit was always 0.96: then every record is dip58's)
    pub lim: [f64; 2],
    pub show: bool,
    /// dip60: the holder skip per kind (taken at the arm) and `show_h`: one is or was set (the records carry the skip)
    pub hc: [HCfg; 2],
    pub show_h: bool,
    /// dip60 (btfilt2): the FP-NOBOT cohort (ours out; empty = no list: nfp None), the bot-depth window, the BT creator ledger
    pub bots: rustc_hash::FxHashSet<Pk>, pub fp_slots: u64, pub led: FxHashMap<Pk, (u64, i64)>,
    /// dip62h: the creator-exit annotation (None = off: no verdict, no record field)
    pub crx: Option<CrX>,
}

fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }

/// SPEC 4: the 16 inputs of the state right after the token's last trade
fn features(t: &toktrack::Tok, e: &Ext, l: &Last) -> [f64; NF] {
    let s = l.slot;
    let (mut bs2, mut bs15, mut bs150, mut ss0, mut ss2, mut ss5) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut nb2, mut nb50, mut nb150, mut nb500) = (0u64, 0u64, 0u64, 0u64);
    let mut lo150 = u64::MAX;
    for b in t.ring_rev() {
        if b.slot > s { continue; }
        let d = s - b.slot;
        if d > KEEP { break; }
        nb500 += b.n_buy as u64;
        if d <= 150 { bs150 += b.buy_sol; nb150 += b.n_buy as u64; lo150 = lo150.min(b.v_lo); }
        if d <= 50 { nb50 += b.n_buy as u64; }
        if d <= 15 { bs15 += b.buy_sol; }
        if d <= 5 { ss5 += b.sell_sol; }
        if d <= 2 { bs2 += b.buy_sol; ss2 += b.sell_sol; nb2 += b.n_buy as u64; }
        if d == 0 { ss0 += b.sell_sol; }
    }
    let v = l.vsol as f64 / 1e9;
    let so = l.sol as f64 / 1e9;
    // the level just before the last trade, from its SOL amount; then the lowest level after any trade of window 150
    let mut mn = if l.buy { v - so } else { v + so };
    if lo150 != u64::MAX && (lo150 as f64 / 1e9) < mn { mn = lo150 as f64 / 1e9; }
    let hour = ((l.bt + 5 * 3600) / 3600) % 24;
    [e.nhold as f64, v, bs15 as f64 / 1e9, s.saturating_sub(t.s0) as f64, bs2 as f64 / 1e9, hour as f64, ss2 as f64 / 1e9, v / mn, nb2 as f64, ss0 as f64 / 1e9, l.had as f64 / 1e12, nb500 as f64, nb50 as f64,
     bs150 as f64 / 1e9, ss5 as f64 / 1e9, nb150 as f64]
}

/// a state as the tests / the status probe see it
#[derive(Clone, Debug)]
pub struct State { pub slot: u64, pub idx: u32, pub x: [f64; NF], pub bt1: bool, pub score: Option<f64>, pub vsol: u64, pub vtok: u64, pub std: bool }

impl Core {
    pub fn new(p: P, bt1: Bt1, model: Option<Model>) -> Core {
        Core { p, bt1, model, track: Tracker::new(TrackCfg { win: KEEP, big_buy: u64::MAX, max_age: MAX_AGE, recent: 0 }), ext: FxHashMap::default(), clock: 0, clock_t: 0, clock_wait: 0.0, dirty: Vec::new(),
            open: Vec::new(), pend_n: 0, out: Vec::new(), ups: Vec::new(), cnt: Cnt::default(), lim: [LIM_REF; 2], show: false, hc: [HCfg::OFF; 2], show_h: false, bots: Default::default(), fp_slots: FP_SLOTS, led: FxHashMap::default(), crx: None }
    }
    /// dip62h: the creator-exit annotation now (None = off; the open windows keep their verdict)
    pub fn set_crx(&mut self, c: Option<CrX>) { self.crx = c; }
    /// dip62h: a token's snapshot history (tests / the status probe)
    pub fn cr_hist(&self, mint: &Pk) -> Option<&[(u64, f64, f64)]> { self.ext.get(mint).map(|e| e.crh.as_slice()) }
    /// dip60: the holder skip now (the open windows keep theirs); `show_h` stays on once set
    pub fn set_hold(&mut self, hc: [HCfg; 2], show: bool) { self.hc = hc; self.show_h |= show || hc != [HCfg::OFF; 2]; }
    /// dip60: the bot list (ours out by the caller; empty = none) and the window
    pub fn set_bots(&mut self, bots: rustc_hash::FxHashSet<Pk>) { self.bots = bots; }
    pub fn set_fp_slots(&mut self, n: u64) { self.fp_slots = n.clamp(1, KEEP); }
    /// dip60: one creator's BT ledger now (count, realized net lamports)
    pub fn set_led(&mut self, creator: Pk, v: (u64, i64)) { self.led.insert(creator, v); }
    /// dip59: the limits now (the open windows keep theirs); `show` stays on once set
    pub fn set_lim(&mut self, lim: [f64; 2], show: bool) { self.lim = lim; self.show |= show || lim != [LIM_REF; 2]; }
    pub fn tokens(&self) -> usize { self.track.toks.len() }
    pub fn windows_open(&self) -> usize { self.open.len() }
    pub fn papers_open(&self) -> usize { self.pend_n }
    pub fn take(&mut self) -> Vec<serde_json::Value> { std::mem::take(&mut self.out) }
    pub fn take_ups(&mut self) -> Vec<Up> { std::mem::take(&mut self.ups) }
    /// the paper's size column (0.35 / 0.5 SOL) nearest to the run's size
    pub fn size_ix(&self) -> usize { if self.p.size >= 425_000_000 { 1 } else { 0 } }

    /// a token's creation (the first one seen counts)
    pub fn create(&mut self, mint: Pk, slot: u64) { self.create_by(mint, slot, None) }
    /// dip60: with the creator (its balance = the record's `dev`)
    pub fn create_by(&mut self, mint: Pk, slot: u64, creator: Option<Pk>) {
        if self.track.toks.contains_key(&mint) { return; }
        self.track.create(mint, slot, [0u8; 32]);
        self.ext.insert(mint, Ext { fr: FEE, creator: creator.filter(|c| *c != [0u8; 32]), ..Default::default() });
    }
    /// dip60: the holders of a token now (tests / the status probe)
    pub fn hold(&self, mint: &Pk) -> Option<Hold> {
        let (t, e) = (self.track.toks.get(mint)?, self.ext.get(mint)?);
        Some(hold_of(e, t.s0, e.last.map_or(t.s0, |l| l.slot), !self.bots.is_empty(), self.fp_slots, &self.led))
    }

    /// a real fill of another kind on a token (the paper record's `other_fill`)
    pub fn our_fill(&mut self, mint: &Pk, slot: u64, kind: &'static str) {
        if let Some(e) = self.ext.get_mut(mint) { if e.fills.len() < 64 { e.fills.push((slot, kind)); } }
    }

    /// the main loop's half of an armed state's record
    pub fn note(&mut self, mint: &Pk, s: u64, n: Note) {
        let Some(e) = self.ext.get_mut(mint) else { return };
        if let Some(w) = e.win.as_mut().filter(|w| w.s == s) { w.note = Some(n); return; }
        if let Some(p) = e.pends.iter_mut().find(|p| p.w.s == s) { p.w.note = Some(n); }
    }

    /// the state of a token now (after its last trade)
    pub fn state(&self, mint: &Pk) -> Option<State> {
        let (t, e) = (self.track.toks.get(mint)?, self.ext.get(mint)?);
        let l = e.last?;
        let x = features(t, e, &l);
        Some(State { slot: l.slot, idx: l.idx, x, bt1: self.bt1.pass(&x), score: self.model.as_ref().map(|m| m.score(&x)), vsol: l.vsol, vtok: l.vtok, std: e.std == Some(true) })
    }

    /// ONE LANDED CURVE TRADE (block order; a trade of a slot < clock is a late one and is applied at once)
    pub fn trade(&mut self, tr: &Tr) {
        if tr.vsol == 0 || tr.vtok == 0 { return; }
        let Some(e) = self.ext.get_mut(&tr.mint) else { return };
        if e.std == Some(false) { return; }
        if e.std.is_none() {
            // SPEC 3: a standard bonding curve (+-0.1% of 3.219e25 at the first trade); anything else is never followed
            let k = tr.vsol as f64 * tr.vtok as f64;
            let ok = (k / K_STD - 1.0).abs() <= 1e-3;
            e.std = Some(ok);
            if !ok { self.cnt.nonstd += 1; return; }
        }
        let (followed, old) = self.track.trade_any(&tr.mint, tr.slot, tr.buy, tr.sol, tr.vsol, tr.vtok);
        if !followed { return; }
        self.cnt.trades += 1;
        if old { self.cnt.late_old += 1; }
        // the wallet's balance from the trades seen; the holder count
        let wb = e.bal.get(&tr.user).copied().unwrap_or_default();
        let had = wb.b;
        let new = if tr.buy {
            if had == 0 { e.nhold += 1; }
            had + tr.tok
        } else {
            let n = had.saturating_sub(tr.tok);
            // a wallet that sold down to 2% of what it held is out
            if had > 0 && (n as f64) <= 0.02 * had as f64 { e.nhold -= 1; 0 } else { n }
        };
        // dip60: the study's balance and the first buy's slot; our own wallet is remembered (left out of the holders)
        let net = if tr.buy { wb.net.saturating_add(tr.tok as i64) } else { wb.net.saturating_sub(tr.tok as i64) };
        let fb = if tr.buy && wb.fb == u64::MAX { tr.slot } else { wb.fb };
        e.bal.insert(tr.user, Bal { b: new, net, fb });
        if tr.own && !e.own.contains(&tr.user) && e.own.len() < 8 { e.own.push(tr.user); }
        // dip60 (btfilt2): a cohort bot's trade (buy or sell, any size)
        if !tr.own && self.bots.contains(&tr.user) {
            e.fpt.push((tr.slot, tr.user));
            if e.fpt.len() > 512 { let lo = tr.slot.saturating_sub(KEEP); e.fpt.retain(|x| x.0 >= lo); if e.fpt.len() > 512 { e.fpt.drain(..e.fpt.len() - 512); } }
        }
        if tr.fr > 0.0 && tr.fr < 0.5 { e.fr = tr.fr; }
        let pos = (tr.slot, tr.idx, tr.k);
        let newest = e.last.is_none_or(|l| pos >= (l.slot, l.idx, l.k));
        if newest { e.last = Some(Last { slot: tr.slot, idx: tr.idx, k: tr.k, buy: tr.buy, sol: tr.sol, vsol: tr.vsol, vtok: tr.vtok, bt: tr.bt, had }); }
        let ev = Ev { slot: tr.slot, idx: tr.idx, k: tr.k, buy: tr.buy, sol: tr.sol, tok: tr.tok, vsol: tr.vsol };
        for p in e.pends.iter_mut() { if tr.own { p.w.own_n += 1; } else { push_ev(&mut p.w.evs, ev); } }
        let late = tr.slot < self.clock;
        if late { self.cnt.late += 1; }
        let mut rejudge = false;
        if let Some(w) = e.win.as_mut() {
            if tr.slot > w.s {
                // a trade in an armed slot (or past the window: `settle` ends it as expired first)
                if tr.slot <= w.s + 2 || w.t_slot.is_some() {
                    if w.t_slot.is_none() { w.t_slot = Some(tr.slot); }
                    if w.t_slot == Some(tr.slot) && !tr.own {
                        // the dump = the trade that first takes the curve to <= close x the window's limit (dip58: x 0.96)
                        if w.dump.is_none() && (tr.vsol as f64) <= w.ref_vsol as f64 * w.lim {
                            w.dump = Some(Dump { slot: tr.slot, idx: tr.idx, user: tr.user, sol: tr.sol, vsol: tr.vsol }); w.dk[0] = tr.k;
                        }
                        if let Some(a) = w.alt { if w.dump2.is_none() && (tr.vsol as f64) <= w.ref_vsol as f64 * a { w.dump2 = Some(Dump { slot: tr.slot, idx: tr.idx, user: tr.user, sol: tr.sol, vsol: tr.vsol }); w.dk[1] = tr.k; } }
                    }
                    if w.dump.is_some() || w.dump2.is_some() { if tr.own { w.own_n += 1; } else { push_ev(&mut w.evs, ev); } }
                }
                if late { rejudge = true; }
            } else {
                // a late trade of the state's own slot (or an older one): the state this window stands on changed. A window that a
                // later slot's trade has ended already only counts it (the clock judges the token's newest close as always)
                w.late_n += 1;
                w.late_ms = (tr.t_ns.saturating_sub(self.clock_t)) as f64 / 1e6;
                rejudge = w.t_slot.is_none();
            }
        } else if late { rejudge = true; }
        if rejudge { self.late_judge(tr); return; }
        if !e.dirty { e.dirty = true; self.dirty.push(tr.mint); }
    }

    /// a late trade (its slot is over on our clock already): the token's window is settled / its state judged NOW
    fn late_judge(&mut self, tr: &Tr) {
        let n = self.clock;
        let mint = tr.mint;
        let Some(e) = self.ext.get_mut(&mint) else { return };
        let same = e.win.as_ref().is_some_and(|w| tr.slot <= w.s);
        if same {
            // the same state slot: the rule again on the new state. Passes: the reference is replaced; fails: the window stops
            let (late_n, late_ms) = e.win.as_ref().map_or((0, 0.0), |w| (w.late_n, w.late_ms));
            let old = e.win.take();
            self.open.retain(|m| *m != mint);
            let was_s = old.as_ref().map_or(0, |w| w.s);
            match self.arm_state(&mint, n, Some((late_n, late_ms)), true) {
                true => {}
                false => {
                    if let Some(w) = old { self.cnt.cancels += 1; self.ups.push(Up::Cancel { mint, s: was_s, why: "late_state" }); self.close(mint, *w, "late_state"); }
                }
            }
            return;
        }
        // a late trade in an armed slot / on a token without a window: settle what is open, then the new close is judged if its
        // window is not over yet
        self.settle(&mint, n);
        let Some(e) = self.ext.get_mut(&mint) else { return };
        if e.win.is_some() { return; }
        if e.dirty { return; }            // the clock will judge it
        let ms = (tr.t_ns.saturating_sub(self.clock_t)) as f64 / 1e6;
        if e.last.is_some_and(|l| l.slot + 2 >= n && l.slot < n) { self.arm_state(&mint, n, Some((1, ms)), false); }
    }

    /// THE CLOCK: the executed feed entered slot `n` (every slot < n is complete). `t_ns` = when; `wait_ms` = how long after slot n
    /// started on our own clock that was
    pub fn clock(&mut self, n: u64, t_ns: u64, wait_ms: f64) {
        if n <= self.clock { return; }
        self.clock = n; self.clock_t = t_ns; self.clock_wait = wait_ms;
        self.cnt.slots += 1;
        // 1. the open windows: traded -> over with that slot; two slots without a trade -> expired
        for m in std::mem::take(&mut self.open) { self.settle(&m, n); }
        // 2. the tokens that traded since the last clock: their close is a new state
        for m in std::mem::take(&mut self.dirty) {
            let Some(e) = self.ext.get_mut(&m) else { continue };
            e.dirty = false;
            if e.win.is_some() { continue; }
            self.arm_state(&m, n, None, false);
        }
        // 3. the paper fills whose exit slot is on the tape
        if self.pend_n > 0 {
            let ms: Vec<Pk> = self.ext.iter().filter(|(_, e)| e.pends.iter().any(|p| n >= p.done_at)).map(|(m, _)| *m).collect();
            for m in ms { self.papers(&m, n); }
        }
        // 4. how many tokens are armed in this slot (the capacity statistic)
        let mut at_once = 0u64;
        for m in &self.open {
            let Some(w) = self.ext.get(m).and_then(|e| e.win.as_ref()) else { continue };
            if !w.pp[2] && n > w.s && n <= w.s + 2 && w.t_slot.is_none() { at_once += 1; }
        }
        if at_once > 0 { self.cnt.slots_armed += 1; }
        self.cnt.at_once_max = self.cnt.at_once_max.max(at_once);
        if at_once > self.p.max_windows { self.cnt.over_cap_slots += 1; self.cnt.over_cap_token_slots += at_once - self.p.max_windows; }
        // 5. the tokens past the age
        let mut gone: Vec<Pk> = Vec::new();
        self.track.sweep(n, |m| gone.push(*m));
        for m in gone {
            self.settle(&m, u64::MAX);
            self.papers(&m, u64::MAX);
            self.open.retain(|x| *x != m);
            self.ext.remove(&m);
        }
    }

    /// the token's open window at clock n: over (it traded in an armed slot < n), expired (n > s + 2), or still armed
    fn settle(&mut self, mint: &Pk, n: u64) {
        let Some(e) = self.ext.get_mut(mint) else { return };
        let Some(w) = e.win.as_ref() else { return };
        let end = match w.t_slot { Some(t) if n > t => Some(if w.dump.is_some() { "dump" } else { "traded" }), None if n > w.s + 2 => Some("expired"), _ => None };
        match end {
            Some(why) => { let w = e.win.take().expect("checked"); self.open.retain(|m| m != mint); self.close(*mint, *w, why); }
            None => { if !self.open.contains(mint) { self.open.push(*mint); } }
        }
    }

    /// the state after the token's last trade, judged at clock n: armed -> a window (and the plan for the live path). `late`: the
    /// judgement was forced by a late trade; `upd`: it replaces the window of the same state
    fn arm_state(&mut self, mint: &Pk, n: u64, late: Option<(u32, f64)>, upd: bool) -> bool {
        let p = self.p;
        let (Some(t), Some(e)) = (self.track.toks.get(mint), self.ext.get_mut(mint)) else { return false };
        let Some(l) = e.last else { return false };
        if e.std != Some(true) || l.slot >= n { return false; }
        let s = l.slot;
        let x = features(t, e, &l);
        self.cnt.states += 1;
        let ok1 = p.on[0] && self.bt1.pass(&x);
        let score = self.model.as_ref().map(|m| m.score(&x));
        let ok2 = p.on[1] && score.is_some_and(|sc| sc >= p.cut);
        if !(ok1 || ok2) { return false; }
        // dip59: the window's limit = its kind's (kind_of: bt2 when BT2 armed it)
        let lim = self.lim[ok2 as usize];
        let Some((min_out, _, lim_vsol)) = pl::limit_min_out(l.vsol, l.vtok, p.size, e.fr, drop_of(lim)) else { self.cnt.untradeable += 1; return false };
        if !upd { self.cnt.armed_states += 1; }
        let xm = self.model.as_ref().map_or_else(|| x[..14].iter().map(|v| f32r(*v)).collect(), |m| m.inputs(&x));
        let pp = [s < e.pos_until[0], s < e.pos_until[1], s < e.pos_until[2]];
        let h = hold_of(e, t.s0, s, !self.bots.is_empty(), self.fp_slots, &self.led);
        let skip = skips_of(&self.hc, &[ok1, ok2], &h);
        // dip62h: the verdict from the earlier states' snapshots only, then this state's snapshot joins the history
        let (dv, bd) = (h.dev.unwrap_or(0.0), h.bund);
        let cr = self.crx.map(|c| crexit(&e.crh, s, dv, bd, &c));
        cr_push(&mut e.crh, s, dv, bd);
        let w = PWin { s, idx: l.idx, arm: [ok1, ok2], score, x, xm, ref_vsol: l.vsol, ref_vtok: l.vtok, lim_vsol, min_out, spend: p.size, fr: e.fr, k: p.k, t_slot: None, dump: None,
            lim, alt: (lim != LIM_REF).then_some(LIM_REF), dump2: None, dk: [0; 2], evs: Vec::new(), own_n: 0,
            late_n: late.map_or(0, |x| x.0), late_ms: late.map_or(0.0, |x| x.1), ref_wait_ms: if late.is_some() { self.clock_wait + late.map_or(0.0, |x| x.1) } else { self.clock_wait }, pp, note: None, h, skip, cr };
        self.cnt.plans += 1;
        self.ups.push(Up::Plan(Plan { mint: *mint, s, idx: l.idx, lo: s + 1, hi: s + 2, ref_vsol: l.vsol, ref_vtok: l.vtok, fr: e.fr, arm: [ok1, ok2], score, upd, n, h, skip, cr }));
        if n > s + 2 { self.close(*mint, w, "expired"); return true; }
        e.win = Some(Box::new(w));
        if !self.open.contains(mint) { self.open.push(*mint); }
        true
    }

    /// a window ended: its record; a dump -> the paper fill waits for its exit slot (the row-20 fill opens the paper position now)
    fn close(&mut self, mint: Pk, mut w: PWin, why: &'static str) {
        let armed_slots = match (why, w.t_slot) { ("dump" | "traded", Some(t)) => (t - w.s).clamp(1, 2), ("expired", _) => 2, _ => self.clock.saturating_sub(w.s).clamp(1, 2) };
        let si = self.size_ix();
        let timer = self.p.exit_slots;
        let member = [w.arm[0], w.arm[1], true];
        let other = w.note.as_ref().is_some_and(|n| n.armed_other.is_some() || n.other_pos);
        let ei = ENDS.iter().position(|e| *e == why).unwrap_or(4);
        for q in 0..3 {
            if !member[q] { continue; }
            let c = &mut self.cnt.seq[q];
            if w.pp[q] { c.blocked_pos += 1; continue; }
            c.windows += 1; c.armed_slots += armed_slots; c.tries += w.k * armed_slots; c.ends[ei] += 1;
            if other { c.other += 1; }
            if why == "dump" { c.dumps += 1; c.gap[(armed_slots - 1) as usize] += 1; }
            // dip59: the reference limit's dumps (a window at 0.96: its own)
            if matches!(why, "dump" | "traded") && w.d96().is_some() { c.r96.dumps += 1; }
            // dip60: the holder skip's share (the cells stay as they were)
            if let Some(k) = w.skip_q(q) { c.hskip.windows[H_KEYS.iter().position(|x| *x == k).unwrap_or(0)] += 1; if why == "dump" { c.hskip.dumps += 1; } }
        }
        self.cnt.win_recs += 1;
        let mut wj = win_json(&mint, &w, why, armed_slots, self.p.fail_fee, self.model.as_ref(), self.show);
        w.hold_into(&mut wj, self.show_h);
        self.out.push(wj);
        // dip59: a window whose own limit was not reached but the reference's was: its reference paper only (no paper position)
        let alt_only = why == "traded" && w.dump2.is_some();
        if why != "dump" && !alt_only { return; }
        let Some(d) = w.dump.or(w.dump2) else { return };
        // the paper position: the row-20 fill of the run's size, for every sequence this window is a member of and that is free
        let c20 = if alt_only { None } else { Some(paper_fill_at(&w.evs, w.gi(0), w.ref_vsol, SIZES[si] as f64, row_of(ROWS[ROW20]), timer, false, curve_of(w.lim))) };
        let mut opens = [false; 3];
        if let Some(e) = self.ext.get_mut(&mint) {
            if let Some(c20) = c20 { for q in 0..3 { if member[q] && !w.pp[q] && c20.fill { opens[q] = true; e.pos_until[q] = c20.exit_slot; } } }
            w.evs.shrink_to_fit();
            e.pends.push(Pend { w, mint, armed_slots, done_at: d.slot + 1 + timer, opens });
            self.pend_n += 1;
        }
    }

    /// the token's paper fills whose exit slot is complete at clock n: the cells, the record
    fn papers(&mut self, mint: &Pk, n: u64) {
        let (si, timer) = (self.size_ix(), self.p.exit_slots);
        let Some(e) = self.ext.get_mut(mint) else { return };
        let (due, keep): (Vec<Pend>, Vec<Pend>) = std::mem::take(&mut e.pends).into_iter().partition(|p| n >= p.done_at);
        e.pends = keep;
        let fills = e.fills.clone();
        for p in due {
            self.pend_n = self.pend_n.saturating_sub(1);
            let member = [p.w.arm[0], p.w.arm[1], true];
            // dip59: the cells at the reference limit 0.96 of a window whose own limit differs (its 0.96 dump, if any)
            let mut alt_cells = serde_json::Map::new();
            if let (Some(_), Some(d2)) = (p.w.alt, p.w.dump2) {
                let g2 = p.w.gi(1);
                for (r, row) in ROWS.iter().enumerate() {
                    for (z, size) in SIZES.iter().enumerate() {
                        let a = paper_fill_at(&p.w.evs, g2, p.w.ref_vsol, *size as f64, row_of(*row), timer, false, curve_of(LIM_REF));
                        let b = paper_fill_at(&p.w.evs, g2, p.w.ref_vsol, *size as f64, row_of(*row), timer, true, curve_of(LIM_REF));
                        for q in 0..3 { if member[q] && !p.w.pp[q] && a.fill { let c = &mut self.cnt.seq[q].r96; c.fills[r][z] += 1; c.pnl[r][z] += a.pnl; c.stress[r][z] += b.pnl; } }
                        alt_cells.insert(format!("{}|{:.2}", row, *size as f64 / 1e9), cell_json(&a, &b));
                    }
                }
                if p.w.dump.is_none() {
                    // the reference dumped, the window's own limit did not: its own record
                    let nt = p.w.note.as_ref();
                    let rec = serde_json::json!({"ev": "presend_live_bt_paper_alt", "kind": kind_of(&p.w.arm), "mint": b58(&p.mint), "slot": p.w.s, "arm": {"bt1": p.w.arm[0], "bt2": p.w.arm[1]}, "score": p.w.score,
                        "limit": p.w.lim, "paper_pos": p.w.pp[2], "paper_pos_k": {"bt1": p.w.pp[0], "bt2": p.w.pp[1]}, "w": nt.and_then(|n| n.w), "gap": d2.slot - p.w.s, "armed_slots": p.armed_slots, "ref_vsol": p.w.ref_vsol,
                        "own_trades": p.w.own_n, "exit_slots": timer, "size": p.w.spend, "alt": {"limit": LIM_REF, "dump": dump_json(&d2), "cells": alt_cells}});
                    let mut rec = rec;
                    p.w.hold_into(&mut rec, self.show_h);
                    self.out.push(rec);
                    continue;
                }
            }
            let Some(d) = p.w.dump else { continue };
            let g = p.w.gi(0);
            let frac = curve_of(p.w.lim);
            let mut cells = serde_json::Map::new();
            let other_fill = fills.iter().find(|f| f.0.abs_diff(d.slot) <= 10).copied();
            for (r, row) in ROWS.iter().enumerate() {
                for (z, size) in SIZES.iter().enumerate() {
                    let a = paper_fill_at(&p.w.evs, g, p.w.ref_vsol, *size as f64, row_of(*row), timer, false, frac);
                    let b = paper_fill_at(&p.w.evs, g, p.w.ref_vsol, *size as f64, row_of(*row), timer, true, frac);
                    for q in 0..3 {
                        if !member[q] || p.w.pp[q] || !a.fill { continue; }
                        let c = &mut self.cnt.seq[q];
                        c.fills[r][z] += 1; c.pnl[r][z] += a.pnl; c.stress[r][z] += b.pnl;
                        if r == ROW20 && z == si && other_fill.is_some() { c.other_fills += 1; c.other_pnl += a.pnl; }
                        if r == ROW20 && z == si && p.w.skip_q(q).is_some() { c.hskip.fills += 1; c.hskip.pnl += a.pnl; c.hskip.stress += b.pnl; }
                        // a window at 0.96: the reference cells are its own
                        if p.w.alt.is_none() { let x = &mut c.r96; x.fills[r][z] += 1; x.pnl[r][z] += a.pnl; x.stress[r][z] += b.pnl; }
                    }
                    let key = format!("{}|{:.2}", row, *size as f64 / 1e9);
                    cells.insert(key, if a.fill { serde_json::json!({"fill": true, "fill_slot": a.fill_slot, "vsol": a.vsol, "tokens": a.tokens, "exit_slot": a.exit_slot, "pnl": a.pnl, "pnl_stress": b.pnl}) }
                        else { serde_json::json!({"fill": false, "fill_slot": a.fill_slot, "vsol": a.vsol}) });
                }
            }
            let nt = p.w.note.as_ref();
            let mut rec = serde_json::json!({"ev": "presend_live_bt_paper", "kind": kind_of(&p.w.arm), "mint": b58(&p.mint), "slot": p.w.s, "arm": {"bt1": p.w.arm[0], "bt2": p.w.arm[1]}, "score": p.w.score,
                "armed_other": nt.and_then(|n| n.armed_other), "other_pos": nt.is_some_and(|n| n.other_pos), "paper_pos": p.w.pp[2], "paper_pos_k": {"bt1": p.w.pp[0], "bt2": p.w.pp[1]}, "w": nt.and_then(|n| n.w),
                "gap": d.slot - p.w.s, "armed_slots": p.armed_slots, "dump": {"slot": d.slot, "idx": d.idx, "user": b58(&d.user), "sol": d.sol, "vsol": d.vsol}, "ref_vsol": p.w.ref_vsol, "lim_vsol": p.w.lim_vsol,
                "cells": cells, "own_trades": p.w.own_n, "opens_pos": p.opens[2], "opens_pos_k": {"bt1": p.opens[0], "bt2": p.opens[1]}, "exit_slots": timer, "size": p.w.spend,
                "other_fill": other_fill.map(|f| serde_json::json!({"kind": f.1, "slot": f.0}))});
            // dip59 (only once a limit is not 0.96): the limit used; the cells at the reference 0.96 when it differs
            if self.show {
                rec["limit"] = p.w.lim.into(); rec["drop_price"] = drop_of(p.w.lim).into();
                if p.w.alt.is_some() { rec["alt"] = serde_json::json!({"limit": LIM_REF, "dump": p.w.dump2.as_ref().map(dump_json), "cells": alt_cells}); }
            }
            p.w.hold_into(&mut rec, self.show_h);
            self.cnt.paper_recs += 1;
            if let Some(w) = nt.and_then(|n| n.w) { self.ups.push(Up::Paper { mint: p.mint, s: p.w.s, w, rec: Box::new(rec.clone()) }); }
            self.out.push(rec);
        }
    }

    /// a rule went off / the values changed: the open windows end ("mode"); nothing else is lost
    pub fn set(&mut self, p: P) {
        let ends = p.on != self.p.on;
        self.p = p;
        if !ends { return; }
        for m in std::mem::take(&mut self.open) {
            let Some(e) = self.ext.get_mut(&m) else { continue };
            let keep = e.win.as_ref().is_some_and(|w| (w.arm[0] && p.on[0]) || (w.arm[1] && p.on[1]));
            if keep { self.open.push(m); continue; }
            if let Some(w) = e.win.take() { self.close(m, *w, "mode"); }
        }
    }
    pub fn set_model(&mut self, model: Option<Model>, bt1: Bt1) { self.model = model; self.bt1 = bt1; }

    /// the run's end: the open windows and the waiting paper fills are written with what the tape has
    pub fn finish(&mut self) {
        let ms: Vec<Pk> = self.ext.iter().filter(|(_, e)| e.win.is_some() || !e.pends.is_empty()).map(|(m, _)| *m).collect();
        for m in ms {
            if let Some(w) = self.ext.get_mut(&m).and_then(|e| e.win.take()) {
                let why = match w.t_slot { Some(_) if w.dump.is_some() => "dump", Some(_) => "traded", None => "expired" };
                self.close(m, *w, why);
            }
            self.papers(&m, u64::MAX);
        }
        self.open.clear();
    }
}

/// a trade into a tape kept in block order (a late one goes to its place)
fn push_ev(v: &mut Vec<Ev>, ev: Ev) {
    if v.last().is_none_or(|l| l.pos() <= ev.pos()) { v.push(ev); return; }
    // never before the tape's first trade (the dump)
    let i = v.partition_point(|x| x.pos() <= ev.pos()).max(1);
    v.insert(i, ev);
}

/// the kind tag of a window: "bt2" when BT2 armed it, else "bt1"
pub fn kind_of(arm: &[bool; 2]) -> &'static str { if arm[1] { "bt2" } else { "bt1" } }

/// the window record (SPEC 10)
fn win_json(mint: &Pk, w: &PWin, why: &'static str, armed_slots: u64, fail_fee: u64, model: Option<&Model>, show: bool) -> serde_json::Value {
    let nt = w.note.as_ref();
    let tries = w.k * armed_slots;
    let mut j = serde_json::json!({"ev": "presend_live_bt_win", "kind": kind_of(&w.arm), "mint": b58(mint), "slot": w.s, "idx": w.idx, "arm": {"bt1": w.arm[0], "bt2": w.arm[1]},
        "mode": nt.map(|n| serde_json::json!({"bt1": n.mode[0], "bt2": n.mode[1]})), "score": w.score, "x": w.xm, "features": model.is_none().then(|| &NAMES[..14]), "ss5": w.x[I_SS5], "nb150": w.x[I_NB150],
        "ref_vsol": w.ref_vsol, "ref_vtok": w.ref_vtok, "lim_vsol": w.lim_vsol, "min_out": w.min_out, "spend": w.spend, "fr": w.fr, "first_slot": w.s + 1, "last_slot": w.s + 2, "armed_slots": armed_slots, "end": why,
        "tries": tries, "try_fee": fail_fee, "try_cost": tries as f64 * fail_fee as f64 / 1e9, "late": {"n": w.late_n, "ms": w.late_ms}, "ref_wait_ms": w.ref_wait_ms,
        "armed_other": nt.and_then(|n| n.armed_other), "other_pos": nt.is_some_and(|n| n.other_pos), "launch": nt.and_then(|n| n.launch), "bl": nt.and_then(|n| n.bl.clone()), "noted": nt.is_some(),
        "paper_pos": w.pp[2], "paper_pos_k": {"bt1": w.pp[0], "bt2": w.pp[1]}, "live_skip": nt.and_then(|n| n.live_skip), "w": nt.and_then(|n| n.w),
        "dump": w.dump.map(|d| serde_json::json!({"slot": d.slot, "idx": d.idx, "vsol": d.vsol}))});
    // dip59 (only once a limit is not 0.96): the limit this window used; the reference's dump when it differs
    if show {
        j["limit"] = w.lim.into(); j["drop_price"] = drop_of(w.lim).into();
        if w.alt.is_some() { j["dump_096"] = w.dump2.map(|d| serde_json::json!({"slot": d.slot, "idx": d.idx, "vsol": d.vsol})).into(); }
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> String { format!("{}/testdata/bt", env!("CARGO_MANIFEST_DIR")) }
    fn load(p: &str) -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap_or_else(|e| panic!("{p}: {e}")) }
    fn golden_model() -> (Model, f64) {
        let m = load(&format!("{}/golden/model.json", dir()));
        (Model::from_parts(&m["features"], &serde_json::json!({"base": m["base"], "trees": m["trees"]})).expect("the golden model"), m["cut"].as_f64().unwrap())
    }
    fn wallet(name: &str) -> Pk { let n: u32 = name[1..].parse().unwrap(); let mut k = [0u8; 32]; k[..4].copy_from_slice(&n.to_le_bytes()); k[31] = 0xAA; k }

    /// golden/score_vectors.json: 300 rows -> score +-1e-9; the sample preload: its 20 self-test rows, its model = the golden one
    #[test]
    fn bt_score_vectors_and_preload_selftest() {
        let (m, cut) = golden_model();
        let v = load(&format!("{}/golden/score_vectors.json", dir()));
        assert_eq!(v["features"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect::<Vec<_>>(), m.features.iter().map(String::as_str).collect::<Vec<_>>());
        let rows = v["vectors"].as_array().unwrap();
        assert_eq!((rows.len(), cut, m.trees()), (300, 0.01, 120));
        let mut worst = 0f64;
        for r in rows {
            let x: Vec<f64> = r["x"].as_array().unwrap().iter().map(|y| y.as_f64().unwrap()).collect();
            let d = (m.score_vec(&x) - r["score"].as_f64().unwrap()).abs();
            worst = worst.max(d);
            assert!(d <= 1e-9, "score differs by {d:e} on {x:?}");
        }
        eprintln!("BT score vectors: 300 rows, largest difference {worst:e}");
        let p = preload_json(&std::fs::read_to_string(format!("{}/bt_preload_r102_sample.json", dir())).unwrap()).expect("the sample preload");
        assert_eq!((p.model.is_some(), p.model_err.clone(), p.trees, p.selftest_n, p.cut, p.bt1, p.last_slot, p.fit_days.len(), p.features.len()), (true, None, 120, 20, 0.01, Some(Bt1::V1), 471_531_244, 10, 14));
        assert!(p.selftest_max <= 1e-9 && p.built > 1.79e9, "self-test max {:e}", p.selftest_max);
        // the same rows through the preload's model
        let pm = p.model.unwrap();
        for r in rows { let x: Vec<f64> = r["x"].as_array().unwrap().iter().map(|y| y.as_f64().unwrap()).collect(); assert!((pm.score_vec(&x) - r["score"].as_f64().unwrap()).abs() <= 1e-9); }
    }

    /// what a preload is refused for, and what still runs
    #[test]
    fn bt_preload_refusals() {
        let txt = std::fs::read_to_string(format!("{}/bt_preload_r102_sample.json", dir())).unwrap();
        let good: serde_json::Value = serde_json::from_str(&txt).unwrap();
        let with = |f: &dyn Fn(&mut serde_json::Value)| { let mut v = good.clone(); f(&mut v); preload_json(&v.to_string()) };
        // not a preload at all
        assert!(preload_json("{").unwrap_err().starts_with("bad JSON"));
        assert_eq!(preload_json("[1]").unwrap_err(), "not an object");
        assert!(with(&|v| v["bt_preload"] = 2.into()).unwrap_err().contains("not a BT preload"));
        assert!(with(&|v| { v.as_object_mut().unwrap().remove("built"); }).unwrap_err().contains("built"));
        assert!(with(&|v| v["last_slot"] = 0.into()).unwrap_err().contains("last_slot"));
        // a bad model: BT2 refused, BT1's numbers kept
        let code = |r: Result<Preload, String>| { let p = r.expect("a preload"); assert!(p.model.is_none()); assert_eq!(p.bt1, Some(Bt1::V1)); p.model_err.expect("an error") };
        assert_eq!(code(with(&|v| v["features"][3] = "nope".into())), ("bt2_bad_preload", "unknown input \"nope\"".to_string()));
        assert_eq!(code(with(&|v| v["model"]["trees"] = serde_json::json!([]))).0, "bt2_bad_preload");
        assert_eq!(code(with(&|v| v["model"]["trees"][7]["l"][0] = 0.into())), ("bt2_bad_preload", "tree 7: node 0 is malformed".to_string()));
        assert_eq!(code(with(&|v| { v["model"]["trees"][3]["v"].as_array_mut().unwrap().pop(); })).1, "tree 3: its lists differ in length");
        assert_eq!(code(with(&|v| v["model"]["trees"][0]["f"][0] = 99.into())).0, "bt2_bad_preload");
        assert_eq!(code(with(&|v| { v.as_object_mut().unwrap().remove("cut"); })).0, "bt2_bad_preload");
        assert_eq!(code(with(&|v| { v.as_object_mut().unwrap().remove("selftest"); })), ("bt2_selftest", "no self-test rows".to_string()));
        assert_eq!(code(with(&|v| v["selftest"][4]["x"] = serde_json::json!([1.0]))).0, "bt2_selftest");
        // the base moved by 2e-9: the self-test catches it (1e-9); by 1e-12: it passes
        let e = code(with(&|v| v["model"]["base"] = (good["model"]["base"].as_f64().unwrap() + 2e-9).into()));
        assert_eq!(e.0, "bt2_selftest");
        assert!(e.1.contains("differs by 2.0"), "{}", e.1);
        assert!(with(&|v| v["model"]["base"] = (good["model"]["base"].as_f64().unwrap() + 1e-12).into()).unwrap().model.is_some());
        // BT1's numbers missing / bad: the built-in ones are used (None), the model still loads
        let p = with(&|v| { v["bt1"].as_object_mut().unwrap().remove("ss5_min"); }).unwrap();
        assert!(p.bt1.is_none() && p.model.is_some());
        let p = with(&|v| v["bt1"]["nb150_max"] = 150.into()).unwrap();
        assert_eq!(p.bt1.unwrap().nb150_max, 150.0);
    }

    /// btref.limit_min_out's worked example (SPEC 7)
    #[test]
    fn bt_limit_worked_example() {
        let a = pl::limit_min_out(45_000_000_000, 715_333_333_333_333, 350_000_000, FEE, DROP_PRICE).unwrap();
        let b = pl::limit_min_out(45_000_000_000, 715_333_333_333_333, 500_000_000, FEE, DROP_PRICE).unwrap();
        assert_eq!((a.0, a.2, b.0), (5_915_142_007_509, 43_200_000_000, 8_421_551_637_532));
    }

    struct G { armed: usize, dumps: usize, opens: usize, blocked: usize, cells: usize, states: usize, values: usize }

    /// one golden token through the Core, `every` = a clock for every slot number (else only where the token trades)
    fn run_golden(path: &str, every: bool, g: &mut G) {
        let j = load(path);
        let (model, cut) = golden_model();
        assert_eq!(cut, j["cut"].as_f64().unwrap());
        let bt1 = Bt1::from_json(&j["bt1"]).unwrap();
        let mut c = Core::new(P::V1, bt1, Some(model));
        let mint = [0x42u8; 32];
        let cs = j["create_slot"].as_u64().unwrap();
        let scen = j["scenario_slot"].as_u64().unwrap();
        c.create(mint, cs);
        let ev = j["events"].as_array().unwrap();
        let want: FxHashMap<u64, &serde_json::Value> = j["slots"].as_array().unwrap().iter().map(|s| (s["slot"].as_u64().unwrap(), s)).collect();
        let (mut wins, mut papers): (FxHashMap<u64, serde_json::Value>, FxHashMap<u64, serde_json::Value>) = (FxHashMap::default(), FxHashMap::default());
        let mut clock = cs;
        let drain = |c: &mut Core, wins: &mut FxHashMap<u64, serde_json::Value>, papers: &mut FxHashMap<u64, serde_json::Value>| for r in c.take() {
            let s = r["slot"].as_u64().unwrap();
            if r["ev"] == "presend_live_bt_win" { assert!(wins.insert(s, r).is_none(), "{path}: two windows of state {s}"); } else { assert!(papers.insert(s, r).is_none(), "{path}: two papers of state {s}"); }
        };
        for (i, e) in ev.iter().enumerate() {
            let slot = e["slot"].as_u64().unwrap();
            if slot > clock { if every { for n in clock + 1..=slot { c.clock(n, 0, 0.0); } } else { c.clock(slot, 0, 0.0); } clock = slot; }
            c.trade(&Tr { slot, idx: e["idx"].as_u64().unwrap() as u32, k: e["k"].as_u64().unwrap() as u16, mint, user: wallet(e["user"].as_str().unwrap()), buy: e["is_buy"].as_bool().unwrap(), sol: e["sol"].as_u64().unwrap(),
                tok: e["tok"].as_u64().unwrap(), vsol: e["vsol"].as_u64().unwrap(), vtok: e["vtok"].as_u64().unwrap(), bt: e["bt"].as_u64().unwrap(), fr: FEE, t_ns: 0, own: false });
            if ev.get(i + 1).is_some_and(|n| n["slot"].as_u64().unwrap() == slot) { continue; }
            let Some(w) = want.get(&slot) else { assert!(slot > scen, "{path}: no expected state for slot {slot}"); continue };
            // the state right after the slot's last trade: the 16 inputs, BT1, the score, the limit
            let st = c.state(&mint).unwrap();
            assert_eq!((st.slot, w["last_event"].as_u64().unwrap() as usize, st.vsol, st.vtok, st.std), (slot, i, w["close_vsol"].as_u64().unwrap(), w["close_vtok"].as_u64().unwrap(), true), "{path} slot {slot}");
            for (k, name) in NAMES.iter().enumerate() {
                let exp = w["state"][*name].as_f64().unwrap();
                let exact = matches!(*name, "nhold" | "age" | "hour" | "nb2" | "nb50" | "nb150" | "nb500");
                if exact { assert_eq!(st.x[k], exp, "{path} slot {slot}: {name}"); } else { assert_eq!(f32r(st.x[k]), f32r(exp), "{path} slot {slot}: {name} {} vs {exp}", st.x[k]); }
                g.values += 1;
            }
            let sc = st.score.unwrap();
            assert!((sc - w["bt2_score"].as_f64().unwrap()).abs() <= 1e-9, "{path} slot {slot}: score {sc} vs {}", w["bt2_score"]);
            assert_eq!((st.bt1, sc >= cut), (w["bt1_arm"].as_bool().unwrap(), w["bt2_arm"].as_bool().unwrap()), "{path} slot {slot}: the arm flags");
            let (l35, l50) = (pl::limit_min_out(st.vsol, st.vtok, SIZES[0], FEE, DROP_PRICE).unwrap(), pl::limit_min_out(st.vsol, st.vtok, SIZES[1], FEE, DROP_PRICE).unwrap());
            assert_eq!((l35.2, l35.0, l50.0), (w["limit"]["level_vsol"].as_u64().unwrap(), w["limit"]["min_out_035"].as_u64().unwrap(), w["limit"]["min_out_050"].as_u64().unwrap()), "{path} slot {slot}: the limit");
            assert_eq!(w["limit"]["drop_price"].as_f64().unwrap(), DROP_PRICE);
            g.states += 1;
            drain(&mut c, &mut wins, &mut papers);
        }
        let end = ev.last().unwrap()["slot"].as_u64().unwrap();
        c.clock(end + 40, 0, 0.0);
        c.finish();
        drain(&mut c, &mut wins, &mut papers);
        assert_eq!((c.windows_open(), c.papers_open()), (0, 0));
        // every expected state against its window record / paper record
        for (slot, w) in want.iter() {
            let armed = w["bt1_arm"].as_bool().unwrap() || w["bt2_arm"].as_bool().unwrap();
            let Some(r) = wins.get(slot) else { assert!(!armed, "{path} slot {slot}: armed, no window record"); continue };
            assert!(armed, "{path} slot {slot}: a window record of a state that is not armed");
            g.armed += 1;
            assert_eq!((r["arm"]["bt1"].as_bool(), r["arm"]["bt2"].as_bool()), (w["bt1_arm"].as_bool(), w["bt2_arm"].as_bool()), "{path} slot {slot}");
            assert_eq!(r["kind"], if w["bt2_arm"] == true { "bt2" } else { "bt1" });
            assert_eq!((r["ref_vsol"].as_u64(), r["ref_vtok"].as_u64(), r["lim_vsol"].as_u64(), r["min_out"].as_u64(), r["first_slot"].as_u64(), r["last_slot"].as_u64(), r["spend"].as_u64()),
                (w["close_vsol"].as_u64(), w["close_vtok"].as_u64(), w["limit"]["level_vsol"].as_u64(), w["limit"]["min_out_035"].as_u64(), w["limit"]["first_slot"].as_u64(), w["limit"]["last_slot"].as_u64(), Some(SIZES[0])), "{path} slot {slot}");
            assert!((r["score"].as_f64().unwrap() - w["bt2_score"].as_f64().unwrap()).abs() <= 1e-9);
            assert_eq!(r["x"].as_array().unwrap().len(), 14);
            for (k, name) in NAMES[..14].iter().enumerate() { assert_eq!(r["x"][k].as_f64().unwrap(), f32r(w["state"][*name].as_f64().unwrap()), "{path} slot {slot}: record x {name}"); }
            let blocked = w["blocked_by_our_position"] == true;
            assert_eq!(r["paper_pos"].as_bool().unwrap(), blocked, "{path} slot {slot}: the one-position sequence");
            if blocked { g.blocked += 1; }
            let gap = w["next_active_gap"].as_u64().unwrap();
            if w["dump"].is_null() {
                let (end, slots) = match w["window_end"].as_str().unwrap() { "no trade in the 2 armed slots" => ("expired", 2), "a trade came but the curve did not reach the limit" => ("traded", gap), x => panic!("{x}") };
                assert_eq!((r["end"].as_str().unwrap(), r["armed_slots"].as_u64().unwrap(), r["tries"].as_u64().unwrap()), (end, slots, 5 * slots), "{path} slot {slot}: the window's end");
                assert!(!papers.contains_key(slot), "{path} slot {slot}: a paper record without a dump");
                assert!(w.get("opens_position").is_none());
                continue;
            }
            g.dumps += 1;
            let d = &w["dump"];
            let de = &ev[d["event"].as_u64().unwrap() as usize];
            assert_eq!((r["end"].as_str().unwrap(), r["armed_slots"].as_u64().unwrap()), ("dump", gap), "{path} slot {slot}");
            let p = papers.get(slot).unwrap_or_else(|| panic!("{path} slot {slot}: a dump, no paper record"));
            assert_eq!((p["dump"]["slot"].as_u64(), p["dump"]["idx"].as_u64(), p["dump"]["vsol"].as_u64(), p["dump"]["sol"].as_u64(), p["gap"].as_u64()), (d["slot"].as_u64(), d["idx"].as_u64(), d["vsol_after"].as_u64(), de["sol"].as_u64(), Some(gap)));
            assert_eq!(p["dump"]["user"], b58(&wallet(de["user"].as_str().unwrap())));
            assert_eq!(p["paper_pos"].as_bool().unwrap(), blocked);
            for row in ["10", "20", "40", "-1"] {
                for sz in ["0.35", "0.50"] {
                    let key = format!("{row}|{sz}");
                    let (a, b, got) = (&w["fills"][&key], &w["fills"][format!("{key}|stress")], &p["cells"][&key]);
                    assert_eq!((got["fill"].as_bool(), got["fill_slot"].as_u64()), (a["fill"].as_bool(), a["fill_slot"].as_u64()), "{path} slot {slot} cell {key}");
                    assert_eq!(a["fill"], b["fill"]);
                    assert!((got["vsol"].as_f64().unwrap() - a["vsol_at_fill"].as_f64().unwrap()).abs() <= 1e-9);
                    g.cells += 1;
                    if a["fill"] != true { continue; }
                    assert_eq!((got["tokens"].as_u64(), got["exit_slot"].as_u64()), (a["tokens"].as_u64(), a["exit_slot"].as_u64()), "{path} slot {slot} cell {key}");
                    assert_eq!(a["tokens"], b["tokens"]);
                    assert!((got["pnl"].as_f64().unwrap() - a["pnl_sol"].as_f64().unwrap()).abs() <= 1e-9, "{path} slot {slot} cell {key}: pnl {} vs {}", got["pnl"], a["pnl_sol"]);
                    assert!((got["pnl_stress"].as_f64().unwrap() - b["pnl_sol"].as_f64().unwrap()).abs() <= 1e-9, "{path} slot {slot} cell {key}: stress {} vs {}", got["pnl_stress"], b["pnl_sol"]);
                }
            }
            match w.get("opens_position") {
                Some(o) => {
                    g.opens += 1;
                    assert_eq!(p["opens_pos"], true, "{path} slot {slot}: this fill opens the paper position");
                    assert_eq!((p["cells"]["20|0.35"]["fill_slot"].as_u64(), p["cells"]["20|0.35"]["exit_slot"].as_u64()), (o["fill_slot"].as_u64(), o["sell_slot"].as_u64()));
                }
                None => assert_eq!(p["opens_pos"], false, "{path} slot {slot}: no paper position from this state"),
            }
        }
        // no window record for a state up to the scenario slot that the vectors do not arm
        for s in wins.keys().filter(|s| **s <= scen) { assert!(want.contains_key(s), "{path}: a window of slot {s}, not an active slot of the vectors"); }
    }

    /// THE GOLDEN VECTORS: all 24 tokens, both clock styles; every expected value (SPEC 14, golden/README "what a port must reproduce")
    #[test]
    fn bt_golden_vectors() {
        let d = format!("{}/golden", dir());
        let ix = load(&format!("{d}/index.json"));
        let files: Vec<String> = ix["files"].as_array().unwrap().iter().map(|f| f["file"].as_str().unwrap().to_string()).collect();
        assert_eq!(files.len(), 24);
        let on_disk = std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().as_bytes()[0].is_ascii_digit()).count();
        assert_eq!(on_disk, 24, "every token file is in index.json");
        let mut tot = [0usize; 7];
        for every in [false, true] {
            let mut g = G { armed: 0, dumps: 0, opens: 0, blocked: 0, cells: 0, states: 0, values: 0 };
            for f in &files { run_golden(&format!("{d}/{f}"), every, &mut g); }
            let got = [g.states, g.values, g.armed, g.dumps, g.opens, g.blocked, g.cells];
            if every { assert_eq!(got, tot, "a clock per slot and a clock per active slot give the same"); }
            tot = got;
        }
        eprintln!("BT golden: 24 tokens, {} states, {} input values, {} armed states, {} dumps, {} positions opened, {} states blocked by the paper position, {} paper cells x 2 replays", tot[0], tot[1], tot[2], tot[3], tot[4], tot[5], tot[6]);
        assert_eq!((tot[0], tot[1]), (430, 430 * 16));
        assert_eq!((tot[2], tot[3], tot[4], tot[5]), (158, 35, 22, 30), "golden/README's counts (158 armed states of the sequence; 97 + 26 no dump; 22 + 9 + 4 dumps)");
        assert_eq!(tot[6], 35 * 8);
        // index.json's own per-file counts
        let (a, f): (u64, u64) = ix["files"].as_array().unwrap().iter().fold((0, 0), |s, x| (s.0 + x["armed_slots"].as_u64().unwrap(), s.1 + x["fills"].as_u64().unwrap()));
        assert_eq!(a as usize, tot[2]);
        let _ = f;
    }

    /// the three sequences, the counters and the late paths on a small synthetic token
    #[test]
    fn bt_sequences_counters_and_late_trades() {
        const S: u64 = 1_000_000_000;
        let mint = [9u8; 32];
        // a model of one tree: score = 0.02 when nb2 <= 7.5, else -0.02 (so BT2 arms the quieter states, BT1 the busy ones)
        let model = Model::from_parts(&serde_json::json!(NAMES[..14]), &serde_json::json!({"base": 0.0, "trees": [{"f": [8, -1, -1], "t": [7.5, 0.0, 0.0], "l": [1, 0, 0], "r": [2, 0, 0], "v": [0.0, 0.02, -0.02]}]})).unwrap();
        let mut c = Core::new(P::V1, Bt1::V1, Some(model));
        c.create(mint, 1000);
        let mut v = 30 * S;
        let mut idx = 0u32;
        let mut tr = |c: &mut Core, slot: u64, buy: bool, sol: u64, user: u8, t_ns: u64| {
            v = if buy { v + sol } else { v - sol };
            idx += 1;
            let vt = (K_STD / v as f64) as u64;
            c.trade(&Tr { slot, idx, k: 0, mint, user: [user; 32], buy, sol, tok: sol * 30_000, vsol: v, vtok: vt, bt: 1_795_000_000, fr: FEE, t_ns, own: false });
        };
        // slot 1001: 6 buys of 1 SOL and a 1 SOL sell: bs15 6, ss5 1, nb2 6, nb150 6 -> BT1 passes; nb2 6 <= 7.5 -> BT2 passes
        c.clock(1001, 0, 0.0);
        for u in 1..=6 { tr(&mut c, 1001, true, S, u, 0); }
        tr(&mut c, 1001, false, S, 1, 0);
        let st = c.state(&mint).unwrap();
        assert_eq!((st.bt1, st.score, st.x[I_NB2], st.x[I_SS5], st.x[0]), (true, Some(0.02), 6.0, 1.0, 5.0), "wallet 1 sold all it held: out, 5 holders left");
        c.clock(1002, 5_000_000, 3.5);
        let ups = c.take_ups();
        assert!(matches!(ups[..], [Up::Plan(Plan { s: 1001, lo: 1002, hi: 1003, arm: [true, true], upd: false, n: 1002, .. })]), "{ups:?}");
        assert_eq!((c.windows_open(), c.cnt.armed_states, c.cnt.slots_armed, c.cnt.at_once_max), (1, 1, 1, 1));
        c.note(&mint, 1001, Note { armed_other: Some("t2"), other_pos: false, launch: None, bl: None, live_skip: Some("blocked_armed"), w: None, mode: ["log", "live"] });
        // slot 1002: a small buy, then a dump of 3 SOL (35 -> 32.x: under 0.96 x 35 = 33.6), then a buy back
        tr(&mut c, 1002, true, S / 10, 7, 0);
        tr(&mut c, 1002, false, 3 * S, 2, 0);
        tr(&mut c, 1002, true, S / 2, 8, 0);
        c.clock(1003, 0, 0.0);
        let recs = c.take();
        let w = recs.iter().find(|r| r["ev"] == "presend_live_bt_win").expect("the window record");
        assert_eq!((w["end"].as_str(), w["armed_slots"].as_u64(), w["tries"].as_u64(), w["try_fee"].as_u64(), w["armed_other"].as_str(), w["live_skip"].as_str(), w["mode"]["bt2"].as_str(), w["ref_wait_ms"].as_f64(), w["noted"].as_bool()),
            (Some("dump"), Some(1), Some(5), Some(5110), Some("t2"), Some("blocked_armed"), Some("live"), Some(3.5), Some(true)));
        assert_eq!(w["try_cost"].as_f64().unwrap(), 5.0 * 5110.0 / 1e9);
        // the state of slot 1002 (8 buys in 3 slots: BT1 yes, BT2 no) is judged at once, with the paper position open on all three sequences
        assert_eq!((c.cnt.seq[0].windows, c.cnt.seq[1].windows, c.cnt.seq[2].windows, c.cnt.seq[2].dumps, c.cnt.seq[2].other, c.papers_open()), (1, 1, 1, 1, 1, 1));
        assert!(matches!(c.take_ups()[..], [Up::Plan(Plan { s: 1002, arm: [true, false], .. })]));
        // nothing in 1003, 1004: that window expires; its record says paper_pos
        c.clock(1006, 0, 0.0);
        let recs = c.take();
        let w = recs.iter().find(|r| r["ev"] == "presend_live_bt_win").unwrap();
        assert_eq!((w["slot"].as_u64(), w["end"].as_str(), w["armed_slots"].as_u64(), w["paper_pos"].as_bool(), w["paper_pos_k"]["bt1"].as_bool(), w["kind"].as_str(), w["noted"].as_bool()), (Some(1002), Some("expired"), Some(2), Some(true), Some(true), Some("bt1"), Some(false)));
        assert_eq!((c.cnt.seq[0].blocked_pos, c.cnt.seq[1].blocked_pos, c.cnt.seq[2].blocked_pos, c.cnt.seq[0].windows), (1, 0, 1, 1), "BT2 did not arm that state: not in its sequence at all");
        // the paper record at the exit slot (dump slot 1002 + 1 + 6 = 1009)
        c.our_fill(&mint, 1010, "t2");
        c.clock(1009, 0, 0.0);
        let recs = c.take();
        let p = recs.iter().find(|r| r["ev"] == "presend_live_bt_paper").expect("the paper record");
        assert_eq!((p["slot"].as_u64(), p["gap"].as_u64(), p["opens_pos"].as_bool(), p["cells"]["20|0.35"]["fill"].as_bool(), p["cells"]["20|0.35"]["exit_slot"].as_u64(), p["cells"]["-1|0.50"]["fill_slot"].as_u64(), p["other_fill"]["kind"].as_str(), p["other_fill"]["slot"].as_u64()),
            (Some(1001), Some(1), Some(true), Some(true), Some(1008), Some(1003), Some("t2"), Some(1010)));
        let s2 = &c.cnt.seq[2];
        assert_eq!((s2.fills[ROW20][0], s2.fills[ROW20][1], s2.other_fills, s2.gap), (1, 1, 1, [1, 0]));
        assert!((s2.net(ROW20, 0, FAIL_FEE) - (s2.pnl[ROW20][0] - 0.0036 - 5.0 * 5110.0 / 1e9)).abs() < 1e-15);
        assert_eq!(c.cnt.seq[0].fills, c.cnt.seq[1].fills, "both rules armed the filled state");

        // LATE TRADES. A fresh busy state at 1020 (clock 1021 arms it) ...
        for u in 10..=15 { tr(&mut c, 1020, true, S, u, 0); }
        tr(&mut c, 1020, false, S, 10, 0);
        c.clock(1021, 100_000_000, 1.0);
        let Up::Plan(p0) = c.take_ups()[0].clone() else { panic!() };
        assert_eq!((p0.s, p0.upd), (1020, false));
        // ... a late BUY of slot 1020 after the clock: the same state again on the new reference (still armed: an update)
        tr(&mut c, 1020, true, S / 4, 16, 102_500_000);
        let ups = c.take_ups();
        let Up::Plan(p1) = ups[0].clone() else { panic!("{ups:?}") };
        assert_eq!((p1.s, p1.upd, p1.ref_vsol > p0.ref_vsol, c.cnt.late, c.windows_open()), (1020, true, true, 1, 1));
        // ... a late SELL burst of slot 1020 that takes nb2 over BT2's 7.5 and keeps BT1: still armed, by BT1 only; then two more buys
        // push nb150 nowhere near 180: stays armed. A state that FAILS: turn BT1 off and BT2's tree fails -> Cancel + "late_state"
        let mut p = c.p; p.on = [false, true]; c.set(p);
        assert_eq!(c.windows_open(), 1, "BT2 armed it too: the window stays");
        tr(&mut c, 1020, true, S / 4, 17, 103_000_000);
        tr(&mut c, 1020, true, S / 4, 18, 104_000_000);
        let ups = c.take_ups();
        assert!(matches!(ups.last(), Some(Up::Cancel { s: 1020, why: "late_state", .. })), "nb2 9 > 7.5: BT2 fails on the new state: {ups:?}");
        let recs = c.take();
        let w = recs.iter().rev().find(|r| r["ev"] == "presend_live_bt_win").unwrap();
        assert_eq!((w["end"].as_str(), w["slot"].as_u64(), w["late"]["n"].as_u64()), (Some("late_state"), Some(1020), Some(2)));
        assert!(w["late"]["ms"].as_f64().unwrap() > 2.9);
        assert_eq!((c.windows_open(), c.cnt.cancels), (0, 1));
        // a clock that jumps past a state's whole window: the armed state is still recorded (expired at once)
        let mut p = c.p; p.on = [true, true]; c.set(p);
        for u in 20..=25 { tr(&mut c, 1030, true, S / 2, u, 0); }
        tr(&mut c, 1030, false, 2 * S, 20, 0);
        tr(&mut c, 1030, true, 3 * S, 26, 0);
        c.clock(1040, 0, 0.0);
        let recs = c.take();
        let w = recs.iter().rev().find(|r| r["ev"] == "presend_live_bt_win").expect("recorded");
        assert_eq!((w["slot"].as_u64(), w["end"].as_str(), w["armed_slots"].as_u64()), (Some(1030), Some("expired"), Some(2)));
        assert_eq!(c.windows_open(), 0);
        // a late trade of a state's slot AFTER the token traded in the armed slot: the window is over with that slot already; nothing
        // is re-armed on the old state (only the count); the clock settles it and judges the newest close
        let _ = (c.take_ups(), c.take());
        for u in 30..=35 { tr(&mut c, 1050, true, S / 2, u, 0); }
        tr(&mut c, 1050, false, 2 * S, 30, 0);
        c.clock(1051, 200_000_000, 0.0);
        assert!(matches!(c.take_ups()[..], [Up::Plan(Plan { s: 1050, upd: false, .. })]));
        tr(&mut c, 1051, true, S / 10, 36, 0);
        let n_ups = { tr(&mut c, 1050, true, S / 10, 37, 201_000_000); c.take_ups().len() };
        assert_eq!((n_ups, c.windows_open()), (0, 1), "no plan, no cancel: the window ended with slot 1051's trade");
        c.clock(1052, 0, 0.0);
        let recs = c.take();
        let w = recs.iter().find(|r| r["ev"] == "presend_live_bt_win" && r["slot"] == 1050).expect("settled by the clock");
        assert_eq!((w["end"].as_str(), w["armed_slots"].as_u64(), w["late"]["n"].as_u64()), (Some("traded"), Some(1), Some(1)));
        // a non-standard curve is never followed; an unknown token neither
        let m2 = [8u8; 32];
        c.create(m2, 1040);
        c.trade(&Tr { slot: 1041, idx: 1, k: 0, mint: m2, user: [1; 32], buy: true, sol: S, tok: 1, vsol: 31 * S, vtok: 500_000_000_000_000, bt: 0, fr: 0.0, t_ns: 0, own: false });
        c.trade(&Tr { slot: 1041, idx: 2, k: 0, mint: [7u8; 32], user: [1; 32], buy: true, sol: S, tok: 1, vsol: 31 * S, vtok: 1_038_387_096_774_193, bt: 0, fr: 0.0, t_ns: 0, own: false });
        assert_eq!((c.cnt.nonstd, c.state(&m2).is_none(), c.state(&[7u8; 32]).is_none()), (1, true, true));
    }

    // ------------------------------------------------------------------------------------------- dip62h: the creator-exit rule
    fn hist(v: &[(u64, f64)]) -> Vec<(u64, f64, f64)> { let mut h = Vec::new(); for &(sl, d) in v { cr_push(&mut h, sl, d, d); } h }

    /// THE ECj2FQM8 CASE (r116 BT2, -0.148): dev 20.6 % held to slot 574, then 13.2 -> 9.2 -> 6.5 -> 4.5 -> 3.2 within 26 slots; the
    /// arms at 4.5 % (589) and 3.2 % (591, 592) fire, the ones still above 5 % do not
    #[test]
    fn dip62h_crexit_fires_on_ecj2() {
        let h = hist(&[(567, 20.6), (569, 20.6), (570, 20.6), (571, 20.6), (573, 20.6), (574, 20.6), (578, 13.2), (580, 13.2), (587, 9.2), (588, 6.5), (589, 4.5), (590, 4.5), (591, 3.2)]);
        let v = crexit(&h, 592, 3.2, 3.2, &CrX::DEF);
        assert!(v.would && v.by == Some("dev") && v.max_dev == Some(20.6) && v.dev == 3.2 && v.n == 20, "{v:?}");
        assert_eq!(v.pts, 9, "the snapshots of slots 572 ..= 591");
        assert!(crexit(&h[..10], 589, 4.5, 4.5, &CrX::DEF).would, "4.5 % at 589: 574's 20.6 % is 15 slots back");
        assert!(!crexit(&h[..8], 587, 9.2, 9.2, &CrX::DEF).would, "9.2 % now: above B");
        assert!(!crexit(&h[..9], 588, 6.5, 6.5, &CrX::DEF).would, "6.5 % now: above B");
        let j = v.json();
        assert_eq!((j["would"].as_bool(), j["max"].as_f64(), j["now"].as_f64(), j["n"].as_u64(), j["by"].as_str(), j["pts"].as_u64()), (Some(true), Some(20.6), Some(3.2), Some(20), Some("dev"), Some(9)));
    }

    /// a SLOW exit (20.6 % 40 slots back, 10 % within the last 20) does not fire; a drop only inside N = 60 fires at 60, not at 20;
    /// no history / only the state's own slot / a later snapshot (look-ahead) never fires
    #[test]
    fn dip62h_crexit_no_fire_cases() {
        let slow = hist(&[(1000, 20.6), (1010, 15.0), (1020, 10.0), (1030, 6.0)]);
        let v = crexit(&slow, 1040, 3.2, 3.2, &CrX::DEF);
        assert!(!v.would && v.max_dev == Some(10.0) && v.pts == 2, "{v:?}");
        let n60 = hist(&[(500, 20.6), (520, 12.0)]);
        assert!(!crexit(&n60, 545, 3.2, 3.2, &CrX::DEF).would, "N = 20: 500 is 45 slots back");
        assert!(crexit(&n60, 545, 3.2, 3.2, &CrX { n: 60, ..CrX::DEF }).would, "N = 60 sees it");
        let v = crexit(&[], 600, 0.0, 0.0, &CrX::DEF);
        assert!(!v.would && v.max_dev.is_none() && v.max_bund.is_none() && v.pts == 0);
        assert!(v.json()["max"].is_null());
        assert!(!crexit(&hist(&[(600, 30.0)]), 600, 1.0, 1.0, &CrX::DEF).would, "the state's own slot does not count");
        assert!(!crexit(&hist(&[(601, 30.0)]), 600, 1.0, 1.0, &CrX::DEF).would, "no look-ahead");
        assert!(crexit(&hist(&[(580, 30.0)]), 600, 1.0, 1.0, &CrX::DEF).would, "exactly N slots back counts (s - N)");
        assert!(!crexit(&hist(&[(579, 30.0)]), 600, 1.0, 1.0, &CrX::DEF).would);
        // the edges of A and B
        assert!(crexit(&hist(&[(590, 20.0)]), 600, 5.0, 5.0, &CrX::DEF).would, ">= A, <= B");
        assert!(!crexit(&hist(&[(590, 19.99)]), 600, 5.0, 5.0, &CrX::DEF).would);
        assert!(!crexit(&hist(&[(590, 20.0)]), 600, 5.01, 5.01, &CrX::DEF).would);
    }

    /// "any": the bundle alone fires (by "bund"); dev high but still held does not
    #[test]
    fn dip62h_crexit_bund_and_any() {
        let mut h = Vec::new();
        cr_push(&mut h, 590, 2.0, 25.0);
        let v = crexit(&h, 600, 2.0, 3.0, &CrX::DEF);
        assert!(v.would && v.by == Some("bund"), "{v:?}");
        assert_eq!((v.json()["max"].as_f64(), v.json()["now"].as_f64()), (Some(25.0), Some(3.0)));
        let mut h = Vec::new();
        cr_push(&mut h, 590, 25.0, 25.0);
        assert!(!crexit(&h, 600, 24.0, 24.0, &CrX::DEF).would, "still held");
    }

    /// the history: sorted by slot, the same slot replaced, the newest CR_KEEP; the values' parse
    #[test]
    fn dip62h_crexit_history_and_parse() {
        let mut h = Vec::new();
        for (sl, d) in [(10, 1.0), (5, 2.0), (10, 3.0), (7, 4.0)] { cr_push(&mut h, sl, d, 0.0); }
        assert_eq!(h, vec![(5, 2.0, 0.0), (7, 4.0, 0.0), (10, 3.0, 0.0)]);
        for sl in 100..200 { cr_push(&mut h, sl, 1.0, 1.0); }
        assert_eq!((h.len(), h[0].0, h[CR_KEEP - 1].0), (CR_KEEP, 200 - CR_KEEP as u64, 199));
        assert_eq!(CrX::parse("20:5:20"), Ok(CrX::DEF));
        assert_eq!(CrX::parse("on"), Ok(CrX::DEF));
        assert_eq!(CrX::parse(" 25 : 2.5 : 60 "), Ok(CrX { a: 25.0, b: 2.5, n: 60 }));
        for bad in ["", "20:5", "20:5:20:1", "0:0:20", "101:5:20", "20:20:20", "20:-1:20", "20:5:0", "20:5:401", "x:5:20", "20:5:2.5", "log"] { assert!(CrX::parse(bad).is_err(), "{bad}"); }
        assert_eq!(CrX::DEF.txt(), "20:5:20");
    }
}
