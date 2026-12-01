// =====================================================================================================================
// dip62n (owner 12-01): HM1, THE HOLDER MODEL ARM, its PURE core (no clock except the scoring stopwatch, no I/O, no thread).
// Study: ~/sniper-studies/sniper-premodel-1201 (HOLDER_MODEL.md, src/pm.cpp = the features, src/train.py = the models,
// src/evaluate.py + psim.py = the decision and the replay, out/FROZEN.txt = the frozen setting); the independent check:
// ~/sniper-studies/sniper-premodel-1201-verify/FINDINGS.md. The engine wrapper is src/bin/snipe_engine/pshm1.rs.
//
// WHAT IT DOES. After every slot in which a token traded (a standard pump.fun curve followed from its create, curve 31..100 SOL),
// the up to 4 biggest holders whose full sale would take the curve to <= 0.97 x (price about -6%) are scored by gradient-boosted
// trees on 83 inputs (`Feat`: a line-by-line port of pm.cpp): p2 / p8 = the chance that the holder sells at least half within 2 / 8
// slots, ns = how many slots an 8-slot window stays open, v0 / v1 / v2 = the value of one fill (0.5 SOL, 1-slot exit) behind that
// sale with the price limit at 0.97 / 0.94 / 0.90 x the curve now. The decision (evaluate.py `decide`):
//     EV(window N, level r) = p_N x v_r x (size / 0.5) - k x fail fee x min(ns, N)        best (N, r); armed when EV > the cut
// one holder per token state (the best EV). An armed decision sends k tries in every slot s+1 ..= min(s+N, the token's next trade
// slot); the token's next trade makes the next state and the next decision. A try may fill only when the holder's token account
// is at or under (1 - sold) x its bag AND the curve before our buy is at or under level x the curve at the decision.
// `Book` keeps the armed decisions as CHAINS (consecutive decisions on the same token and holder = one window), plans each slot
// (the best `max_tok` tokens by EV send), sees the holder's sale and prices the paper at PD7's position rows behind it
// (predl7::Core::paper_with: 1-slot and 5-slot exits, followers x1.0 / 0.8 / 0.6).
// Units inside `Feat`: SOL and whole tokens (f64), exactly as the study's ev.bin, so that every float operation is pm.cpp's.
// =====================================================================================================================
use crate::predl7 as p7;
use crate::predl7::{Cell, Tp};
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// the arm kind's number on the PD7 machinery (0 PD7, 1 / 2 its value lists, 3 split, 4 devx)
pub const KIND: u8 = 5;
pub const NAME: &str = "hm1";
/// the model's inputs (pm.cpp's X[0..83); X[83] is the study's unused spare)
pub const NF: usize = 83;
/// the token's own inputs come first (the holder's follow)
pub const NT: usize = 51;
pub const FEAT: [&str; NF] = ["vsol", "age", "vt", "ntr", "gap", "ls_buy", "ls_sell", "ls_n", "slot_ret", "bs5", "ss5", "nb5", "ns5", "bs25", "ss25", "nb25", "ns25", "bs150", "ss150", "nb150", "ns150",
    "mx25", "mx150", "mxall", "mn25", "mn150", "ubuy", "n1pct", "top1", "top5", "nhold", "cs_rem", "cr_bal", "cr_sold", "relay_share", "sell_buy_ratio", "riv25", "riv150", "rivfail25", "rivlh25", "bots_ever", "botbuys150",
    "ndumps", "dump_follow_mean", "dump_follow_last", "mk_follow", "mk_rate", "mk_follow_long", "hour", "cr_nlaunch", "cr_dumprate",
    "h_bag", "h_drop", "h_rank", "h_left", "h_nb", "h_ns", "h_since_first", "h_since_buy", "h_since_sell", "h_entry_off", "h_cs", "h_is_cr", "h_relay", "h_cup", "h_tip", "h_firstsol", "h_unreal", "h_realized", "h_xfer_in",
    "hh_npos", "hh_d5", "hh_d20", "hh_d150", "hh_d600", "hh_loghold", "hh_mult", "hh_fullfirst", "hh_csshare", "hh_dipshare", "hh_age_vs_hold", "hh_presendfails", "hh_isbot"];
const SUPPLY: f64 = 1e9;
/// the price levels with a value model (the curve at the fill <= level x the curve at the decision) and the windows with a hazard model
pub const LEVELS: [f64; 3] = [0.97, 0.94, 0.90];
pub const WINDOWS: [u64; 2] = [2, 8];
/// the frozen cuts (SOL of expected value per decision): version A takes more trades, B is pickier
pub const CUT_A: f64 = 2e-4;
pub const CUT_B: f64 = 6e-4;
/// the paper's exits (slots after the fill; [0] is the arm's own) and how long a sale's paper waits for the tape
pub const EXITS: [u64; 2] = [1, 5];
pub const FINAL_SLOTS: u64 = 7;
/// a token without any event for this many slots leaves the state (~6 h; the study never drops: a token that trades again later is
/// unknown here and never armed)
pub const IDLE_SLOTS: i64 = 54_000;
/// a token balance change that is no trade is taken only for an owner that already traded the token on the curve, or for an account
/// then holding at least this (2% of supply, raw): the study's rule (prep.py), without its look ahead ("... or trades it later")
pub const XFER_MIN_RAW: u64 = 20_000_000 * 1_000_000;
/// the standard curve's product (lamports x raw tokens) as the study's prep.py accepts it
pub const K_LO: f64 = 31.9e9 * 1e9 * 1e6;
pub const K_HI: f64 = 32.6e9 * 1e9 * 1e6;

#[inline]
pub fn h64(k: &Pk) -> u64 { u64::from_le_bytes(k[..8].try_into().unwrap()) }
#[inline]
fn lg(x: f64) -> f32 { x.max(0.0).ln_1p() as f32 }
pub fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }

// ---- THE MODEL ----------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Node { t: f64, v: f64, f: i32, l: u32, r: u32, ml: bool }
/// one gradient-boosted tree model (sklearn HistGradientBoosting, exported by hm1_preload.py): score = base + the leaf reached in
/// each tree; at a node go left when x[f] <= t, a missing input (NaN) goes where the node says.
/// THE THRESHOLDS TRAVEL AS BIT PATTERNS ("tb": the f64's 64 bits as an integer): many thresholds are EQUAL to input values (ties
/// in the training data), and this crate's JSON number parser may be one unit in the last place off, which sends such an input the
/// wrong way (found by the parity replay: 0.8% of the rows scored differently with decimal thresholds)
#[derive(Clone, Debug)]
pub struct Gbt { base: f64, nodes: Vec<Node>, roots: Vec<u32>, sigmoid: bool }
impl Gbt {
    /// {"base": b, "sigmoid": bool, "trees": [{"f": [..], "tb": [..], "l": [..], "r": [..], "v": [..], "m": [..]}]} ("f" -1 = a leaf)
    pub fn from_json(j: &serde_json::Value) -> Result<Gbt, String> {
        let base = j.get("base").and_then(|x| x.as_f64()).filter(|b| b.is_finite()).ok_or("no \"base\"")?;
        let sigmoid = j.get("sigmoid").and_then(|x| x.as_bool()).ok_or("no \"sigmoid\"")?;
        let ts = j.get("trees").and_then(|x| x.as_array()).ok_or("no \"trees\"")?;
        if ts.is_empty() || ts.len() > 5000 { return Err(format!("{} trees", ts.len())); }
        let (mut nodes, mut roots) = (Vec::new(), Vec::with_capacity(ts.len()));
        for (n, t) in ts.iter().enumerate() {
            let arr = |k: &str| t.get(k).and_then(|x| x.as_array()).ok_or(format!("tree {n}: no \"{k}\""));
            let (f, tt, l, r, v, m) = (arr("f")?, arr("tb")?, arr("l")?, arr("r")?, arr("v")?, arr("m")?);
            let k = f.len();
            if k == 0 || k > 100_000 || tt.len() != k || l.len() != k || r.len() != k || v.len() != k || m.len() != k { return Err(format!("tree {n}: its lists differ in length")); }
            let off = nodes.len() as u32;
            roots.push(off);
            for i in 0..k {
                let fi = f[i].as_i64().filter(|x| (-1..NF as i64).contains(x)).ok_or(format!("tree {n}: a bad \"f\""))? as i32;
                let vi = v[i].as_f64().filter(|x| x.is_finite()).ok_or(format!("tree {n}: a bad \"v\""))?;
                if fi < 0 { nodes.push(Node { t: 0.0, v: vi, f: -1, l: 0, r: 0, ml: false }); continue; }
                let ti = tt[i].as_u64().map(f64::from_bits).filter(|x| x.is_finite()).ok_or(format!("tree {n}: a bad \"tb\""))?;
                let (li, ri) = (l[i].as_u64().unwrap_or(0) as usize, r[i].as_u64().unwrap_or(0) as usize);
                if li <= i || ri <= i || li >= k || ri >= k { return Err(format!("tree {n}: node {i} is malformed")); }
                let ml = m[i].as_bool().or_else(|| m[i].as_u64().map(|x| x != 0)).ok_or(format!("tree {n}: a bad \"m\""))?;
                nodes.push(Node { t: ti, v: vi, f: fi, l: off + li as u32, r: off + ri as u32, ml });
            }
        }
        Ok(Gbt { base, nodes, roots, sigmoid })
    }
    pub fn trees(&self) -> usize { self.roots.len() }
    #[inline]
    pub fn raw(&self, x: &[f64; NF]) -> f64 {
        let mut s = self.base;
        for &root in &self.roots {
            let mut i = root as usize;
            loop {
                let n = &self.nodes[i];
                if n.f < 0 { s += n.v; break; }
                let xv = x[n.f as usize];
                i = (if xv.is_nan() { if n.ml { n.l } else { n.r } } else if xv <= n.t { n.l } else { n.r }) as usize;
            }
        }
        s
    }
    #[inline]
    pub fn predict(&self, x: &[f64; NF]) -> f64 { let r = self.raw(x); if self.sigmoid { 1.0 / (1.0 + (-r).exp()) } else { r } }
}

/// one candidate's scores (32-bit, as the study stored and compared them)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score { pub p2: f32, pub p8: f32, pub ns: f32, pub v: [f32; 3], /* the value models ran (p8 > 0.004 or p2 > 0.002) */ pub full: bool }

pub const SELFTEST_TOL: f64 = 1e-6;
/// the preloaded model set + the tip accounts the collector's "tip" input is counted on
#[derive(Clone, Debug)]
pub struct Model { pub p2: Gbt, pub p8: Gbt, pub ns: Gbt, pub v: [Gbt; 3], pub tips: FxHashSet<Pk>, pub meta: serde_json::Value, pub selftest_n: usize, pub selftest_max: f64 }
impl Model {
    /// the model file: {"hm1_model": 1, "built_utc", "features": [83 names], "models": {"p2", "p8", "ns", "v0", "v1", "v2"}, "tips": [..],
    /// "selftest": [{"x": [83, null = missing], "y": [p2, p8, ns, v0, v1, v2]}]}. Err: why it is unusable (the self-test included)
    pub fn from_bytes(b: &[u8]) -> Result<Model, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["hm1_model"] != 1 { return Err("not an HM1 model (\"hm1_model\": 1)".into()); }
        let names: Vec<&str> = j["features"].as_array().ok_or("no \"features\"")?.iter().filter_map(|x| x.as_str()).collect();
        if names != FEAT { return Err(format!("the model's {} inputs are not this engine's 83 (order and names must match)", names.len())); }
        let g = |k: &str| Gbt::from_json(&j["models"][k]).map_err(|e| format!("model {k}: {e}"));
        let (p2, p8, ns, v) = (g("p2")?, g("p8")?, g("ns")?, [g("v0")?, g("v1")?, g("v2")?]);
        if !p2.sigmoid || !p8.sigmoid || ns.sigmoid || v.iter().any(|m| m.sigmoid) { return Err("p2 / p8 must be classifiers, ns / v0..v2 regressors".into()); }
        let mut tips = FxHashSet::default();
        for x in j["tips"].as_array().ok_or("no \"tips\"")? {
            tips.insert(x.as_str().and_then(|t| bs58::decode(t).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or("a bad tip account")?);
        }
        let mut m = Model { p2, p8, ns, v, tips, meta: serde_json::Value::Null, selftest_n: 0, selftest_max: 0.0 };
        let rows = j["selftest"].as_array().cloned().unwrap_or_default();
        if rows.is_empty() { return Err("no self-test rows".into()); }
        for (i, r) in rows.iter().enumerate() {
            let (Some(xs), Some(ys)) = (r["x"].as_array().filter(|a| a.len() == NF), r["y"].as_array().filter(|a| a.len() == 6)) else { return Err(format!("self-test row {i} is malformed")); };
            let mut x = [f64::NAN; NF];
            // the inputs are 32-bit values: rounded back to them (a decimal's last-place parse error must not move one across a threshold)
            for (a, b) in x.iter_mut().zip(xs) { *a = b.as_f64().map_or(f64::NAN, |v| v as f32 as f64); }
            let got = [m.p2.predict(&x), m.p8.predict(&x), m.ns.predict(&x), m.v[0].predict(&x), m.v[1].predict(&x), m.v[2].predict(&x)];
            for (a, b) in got.iter().zip(ys) { let d = (a - b.as_f64().unwrap_or(f64::NAN)).abs(); if !(d <= m.selftest_max) { m.selftest_max = d; } }
        }
        m.selftest_n = rows.len();
        if !(m.selftest_max <= SELFTEST_TOL) { return Err(format!("the self-test differs by {:.3e} (> {SELFTEST_TOL:.0e}) on {} rows", m.selftest_max, rows.len())); }
        m.meta = serde_json::json!({"built_utc": j["built_utc"], "fit": j["fit"], "trees": {"p2": m.p2.trees(), "p8": m.p8.trees(), "ns": m.ns.trees(), "v0": m.v[0].trees(), "v1": m.v[1].trees(), "v2": m.v[2].trees()},
            "tips": m.tips.len(), "selftest": {"rows": m.selftest_n, "max_diff": m.selftest_max}});
        Ok(m)
    }
    /// train.py `score`: the hazards always; ns and the values only for p8 > 0.004 or p2 > 0.002
    pub fn score(&self, x32: &[f32; NF]) -> Score {
        let mut x = [0.0f64; NF];
        for (a, b) in x.iter_mut().zip(x32) { *a = *b as f64; }
        let (p8, p2) = (self.p8.predict(&x) as f32, self.p2.predict(&x) as f32);
        if !(p8 > 0.004f32 || p2 > 0.002f32) { return Score { p2, p8, ns: 0.0, v: [-1.0; 3], full: false }; }
        Score { p2, p8, ns: self.ns.predict(&x) as f32, v: [self.v[0].predict(&x) as f32, self.v[1].predict(&x) as f32, self.v[2].predict(&x) as f32], full: true }
    }
}

// ---- THE HISTORY TABLES -------------------------------------------------------------------------------------------------

/// the wallet / dip-buyer / creator histories built from EARLIER collector runs (build.py write_hist): by the wallet's first 8 bytes
#[derive(Clone, Debug, Default)]
pub struct Hist {
    /// npos, d5, d20, d150, d600, loghold, mult, fullfirst, cshare, dipshare
    pub hi: FxHashMap<u64, [f32; 10]>,
    /// wallets: presend fails, is a dip bot; creators: launches, share dumped within 150 slots
    pub ch: FxHashMap<u64, [f32; 4]>,
    pub meta: serde_json::Value,
}
pub const HIST_MAGIC: &[u8; 8] = b"HM1HIST1";
impl Hist {
    /// the study's two files (hist.bin: u64 + 10 x f32 rows; chist.bin: u64 + 4 x f32 rows)
    pub fn from_parts(hi: &[u8], ch: &[u8]) -> Result<Hist, String> {
        if hi.len() % 48 != 0 || ch.len() % 24 != 0 { return Err(format!("history tables of {} / {} bytes are not whole rows", hi.len(), ch.len())); }
        let mut h = Hist::default();
        h.hi.reserve(hi.len() / 48); h.ch.reserve(ch.len() / 24);
        for r in hi.chunks_exact(48) { let mut f = [0f32; 10]; for (q, x) in f.iter_mut().enumerate() { *x = f32::from_le_bytes(r[8 + 4 * q..12 + 4 * q].try_into().unwrap()); } h.hi.insert(u64::from_le_bytes(r[..8].try_into().unwrap()), f); }
        for r in ch.chunks_exact(24) { let mut f = [0f32; 4]; for (q, x) in f.iter_mut().enumerate() { *x = f32::from_le_bytes(r[8 + 4 * q..12 + 4 * q].try_into().unwrap()); } h.ch.insert(u64::from_le_bytes(r[..8].try_into().unwrap()), f); }
        Ok(h)
    }
    /// the engine's one file (hm1_preload.py): "HM1HIST1", wallet rows, creator rows, built (unix s), the last slot it knows, then the
    /// two tables
    pub fn from_bytes(b: &[u8]) -> Result<Hist, String> {
        if b.len() < 40 || &b[..8] != HIST_MAGIC { return Err("not an HM1 history file (\"HM1HIST1\")".into()); }
        let u = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let (nh, nc, built, last) = (u(8) as usize, u(16) as usize, u(24), u(32));
        if nh > 50_000_000 || nc > 50_000_000 || b.len() != 40 + nh * 48 + nc * 24 { return Err(format!("{} bytes for {nh} wallet and {nc} creator rows: truncated or damaged", b.len())); }
        let mut h = Hist::from_parts(&b[40..40 + nh * 48], &b[40 + nh * 48..])?;
        if nh == 0 { return Err("no wallet rows".into()); }
        h.meta = serde_json::json!({"wallets": h.hi.len(), "others": h.ch.len(), "dip_bots": h.ch.values().filter(|f| f[1] > 0.5).count(), "built": built, "last_slot": last});
        Ok(h)
    }
    #[inline]
    fn bot(&self, w: u64) -> bool { self.ch.get(&w).is_some_and(|f| f[1] > 0.5) }
}

// ---- THE STATE AND THE FEATURES (pm.cpp) --------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Hold { /* the balance in raw units (exact: the holder check's ceiling is cut from it) */ raw: f64, bal: f64, maxbal: f64, bsol: f64, btok: f64, ssol: f64, stok: f64, tin: f64, first_sol: f64, first: i64, lastb: i64, lasts: i64, nb: i32, ns: i32, cup: f32, tip: f32, cs: bool, rel: bool }
impl Default for Hold { fn default() -> Hold { Hold { raw: 0.0, bal: 0.0, maxbal: 0.0, bsol: 0.0, btok: 0.0, ssol: 0.0, stok: 0.0, tin: 0.0, first_sol: 0.0, first: -1, lastb: -1, lasts: -1, nb: 0, ns: 0, cup: 0.0, tip: 0.0, cs: false, rel: false } } }
#[derive(Clone, Copy, Debug)]
struct Trd { s: i64, buy: bool, bot: bool, sol: f64, vsol: f64 }

struct Tok {
    cslot: i64, creator: u64, curve: Pk,
    hold: FxHashMap<Pk, Hold>, ubuy: FxHashSet<u64>, bots: FxHashSet<u64>,
    /// the trades of the last 150 slots (older ones are never read again); every trade counts in `ntr`
    tr: VecDeque<Trd>, ntr: u64,
    fails: VecDeque<(i64, u64)>, lfails: VecDeque<(i64, u64)>,
    /// the last two distinct trade slots, how many there were
    ts_last: i64, ts_prev: i64, nts: u32,
    /// this token's sells that took the curve to <= 0.97 x: (slot, the buying in the 2 slots after)
    dumps: Vec<(i64, f64)>,
    /// the same sells in the market table, while their follow window is open: (slot, index there)
    mko: Vec<(i64, usize)>,
    vsol: f64, vtok: f64, maxv: f64, nrel: i32, nbuyt: i32, nsellt: i32, cr_bal: f64, cr_sold: bool, cr_max: f64, last_bt: u32,
    /// the slot of the events being taken, the curve when it began, its buys / sells (SOL) and trades
    cs: i64, ssv: f64, lbs: f64, lss: f64, lnt: i32,
    last_ev: i64,
    /// the curve as the chain has it (lamports, raw tokens), its fee rate, the last trade's block index
    vs_raw: u64, vt_raw: u64, fr: f64, last_i: u32,
}

/// one trade as the features take it (SOL / whole tokens; the curve AFTER it)
#[derive(Clone, Copy, Debug)]
pub struct TradeIn { pub s: u64, pub i: u32, pub mint: Pk, pub user: Pk, /* the fee payer is not the trader */ pub rel: bool, pub buy: bool, pub sol: f64, pub tok: f64, pub vsol: f64, pub vtok: f64,
    /// the traded tokens in raw units
    pub tok_raw: u64,
    /// the tx's ComputeBudget price (u32::MAX: none), its tips (lamports), block time (s)
    pub cup: u32, pub tip: u32, pub bt: u32,
    /// the curve after it as the chain has it, the fee rate
    pub vs_raw: u64, pub vt_raw: u64, pub fr: f64 }

/// a holder a token state offers to the model
#[derive(Clone, Debug)]
pub struct Cand { pub mint: Pk, pub holder: Pk, pub s: u64, pub rank: u32, /* whole tokens; raw units */ pub bag: f64, pub bag_raw: f64, /* SOL, whole tokens */ pub vref: f64, pub vtref: f64, pub x: [f32; NF],
    pub vs_raw: u64, pub vt_raw: u64, pub fr: f64, pub idx: u32 }

/// the candidate rules' numbers (hot keys; the defaults are the study's)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CandP { /* the curve band (SOL) */ pub vs_lo: f64, pub vs_hi: f64, /* the bag's full sale takes the curve to <= this x */ pub bag_curve: f64, /* holders per state */ pub holders: u32 }
impl CandP { pub const DEFAULT: CandP = CandP { vs_lo: 31.0, vs_hi: 100.0, bag_curve: 0.97, holders: 4 }; }

pub struct Feat {
    pub hist: Hist,
    tok: FxHashMap<Pk, Tok>,
    /// the tokens that traded in the slot being taken
    dirty: Vec<Pk>,
    /// the market's dumps (every followed token): slot, the buying after (raw; capped at 30 when summed), the running sum of the
    /// closed ones (index 0 = `mk_base` entries ago)
    mk_s: Vec<i64>, mk_f: Vec<f64>, mkc: Vec<f64>,
    /// the standard-curve test on every trade (live; the study's replay takes its own pre-filtered tape)
    pub kcheck: bool,
    /// a token idle this many slots leaves (IDLE_SLOTS; the parity replay of the study's own event set: never)
    pub idle: i64,
    pub n_created: u64, pub n_bad: u64, pub n_idle: u64, pub n_unknown: u64,
    last_prune: i64,
}

impl Feat {
    pub fn new(hist: Hist) -> Feat {
        Feat { hist, tok: FxHashMap::default(), dirty: Vec::new(), mk_s: Vec::new(), mk_f: Vec::new(), mkc: vec![0.0], kcheck: false, idle: IDLE_SLOTS, n_created: 0, n_bad: 0, n_idle: 0, n_unknown: 0, last_prune: 0 }
    }
    pub fn tokens(&self) -> usize { self.tok.len() }
    pub fn holders(&self) -> usize { self.tok.values().map(|t| t.hold.len()).sum() }
    pub fn tracked(&self, mint: &Pk) -> bool { self.tok.contains_key(mint) }
    pub fn curve_of(&self, mint: &Pk) -> Option<Pk> { self.tok.get(mint).map(|t| t.curve) }
    /// a holder's balance now (whole tokens; raw units)
    pub fn bal(&self, mint: &Pk, w: &Pk) -> Option<f64> { self.tok.get(mint).and_then(|t| t.hold.get(w)).map(|h| h.bal) }
    pub fn raw(&self, mint: &Pk, w: &Pk) -> Option<f64> { self.tok.get(mint).and_then(|t| t.hold.get(w)).map(|h| h.raw) }
    /// `w` has traded the token on the curve
    pub fn traded(&self, mint: &Pk, w: &Pk) -> bool { self.tok.get(mint).and_then(|t| t.hold.get(w)).is_some_and(|h| h.nb + h.ns > 0) }
    /// the token's curve now: (SOL, lamports, raw tokens, fee rate, the last trade's block index)
    pub fn curve(&self, mint: &Pk) -> Option<(f64, u64, u64, f64, u32)> { self.tok.get(mint).map(|t| (t.vsol, t.vs_raw, t.vt_raw, t.fr, t.last_i)) }
    /// the payers of failed pre-send tries on the token in the 150 slots up to `s`
    pub fn rivals(&self, mint: &Pk, s: u64) -> FxHashSet<u64> { self.tok.get(mint).map(|t| t.fails.iter().filter(|f| f.0 > s as i64 - 150).map(|f| f.1).collect()).unwrap_or_default() }

    /// a token's create: followed from now (a second create of a followed mint: ignored)
    pub fn create(&mut self, mint: Pk, slot: u64, creator: &Pk, curve: Pk, bt: u32) {
        if self.tok.contains_key(&mint) { return; }
        self.n_created += 1;
        self.tok.insert(mint, Tok { cslot: slot as i64, creator: h64(creator), curve, hold: FxHashMap::default(), ubuy: FxHashSet::default(), bots: FxHashSet::default(), tr: VecDeque::new(), ntr: 0, fails: VecDeque::new(),
            lfails: VecDeque::new(), ts_last: -1, ts_prev: -1, nts: 0, dumps: Vec::new(), mko: Vec::new(), vsol: 30.0, vtok: 1_073_000_000.0, maxv: 30.0, nrel: 0, nbuyt: 0, nsellt: 0, cr_bal: 0.0, cr_sold: false, cr_max: 0.0,
            last_bt: bt, cs: -1, ssv: 30.0, lbs: 0.0, lss: 0.0, lnt: 0, last_ev: slot as i64, vs_raw: 30_000_000_000, vt_raw: 1_073_000_000_000_000, fr: p7::FEE, last_i: 0 });
    }

    #[inline]
    fn slot_of(t: &mut Tok, s: i64) {
        if t.cs != s { t.cs = s; t.ssv = t.vsol; t.lbs = 0.0; t.lss = 0.0; t.lnt = 0; }
        t.last_ev = s;
    }

    /// ONE TRADE -> (the trader's balance before / after it in RAW units, the curve before it in SOL); None: not a followed token
    pub fn trade(&mut self, x: &TradeIn) -> Option<(f64, f64, f64)> {
        let s = x.s as i64;
        if self.kcheck { let k = x.vs_raw as f64 * x.vt_raw as f64; if !(K_LO..=K_HI).contains(&k) { if self.tok.remove(&x.mint).is_some() { self.n_bad += 1; } return None; } }
        let Some(t) = self.tok.get_mut(&x.mint) else { self.n_unknown += 1; return None };
        Self::slot_of(t, s);
        t.last_bt = x.bt;
        if t.ts_last != s { t.ts_prev = t.ts_last; t.ts_last = s; t.nts += 1; self.dirty.push(x.mint); }
        let before = t.vsol;
        t.vsol = x.vsol; t.vtok = x.vtok; t.maxv = t.maxv.max(t.vsol);
        t.vs_raw = x.vs_raw; t.vt_raw = x.vt_raw; t.fr = x.fr; t.last_i = x.i;
        let w = h64(&x.user);
        let isbot = self.hist.bot(w);
        t.lnt += 1;
        let h = t.hold.entry(x.user).or_default();
        let r0 = h.raw;
        if x.buy {
            t.lbs += x.sol; t.nbuyt += 1; t.ubuy.insert(w);
            if x.rel { t.nrel += 1; }
            if h.first < 0 { h.first = s; h.cs = s == t.cslot; h.rel = x.rel; h.cup = if x.cup == u32::MAX { 0.0 } else { x.cup as f32 }; h.tip = x.tip as f32; h.first_sol = x.sol; }
            h.bal += x.tok; h.btok += x.tok; h.bsol += x.sol; h.nb += 1; h.lastb = s;
            h.raw += x.tok_raw as f64;
            if isbot { t.bots.insert(w); }
            // the buying after this token's dumps (slots d+1 ..= d+2) and after the market's (the same slot's later buys too)
            for d in t.dumps.iter_mut().rev() { if d.0 + 2 < s { break; } if s > d.0 { d.1 += x.sol; } }
            t.mko.retain(|m| m.0 + 2 >= s);
            for m in &t.mko { self.mk_f[m.1] += x.sol; }
        } else {
            t.lss += x.sol; t.nsellt += 1;
            h.bal -= x.tok; if h.bal < 0.0 { h.bal = 0.0; }
            h.raw = (h.raw - x.tok_raw as f64).max(0.0);
            h.stok += x.tok; h.ssol += x.sol; h.ns += 1; h.lasts = s;
            if before > 0.0 && t.vsol / before <= 0.97 {
                t.dumps.push((s, 0.0));
                t.mko.push((s, self.mk_s.len()));
                self.mk_s.push(s); self.mk_f.push(0.0);
            }
        }
        h.maxbal = h.maxbal.max(h.bal);
        let b1 = h.bal;
        if w == t.creator { t.cr_bal = b1; t.cr_max = t.cr_max.max(b1); if !x.buy { t.cr_sold = true; } }
        t.tr.push_back(Trd { s, buy: x.buy, bot: isbot, sol: x.sol, vsol: t.vsol });
        t.ntr += 1;
        while t.tr.front().is_some_and(|q| q.s <= s - 150) { t.tr.pop_front(); }
        Some((r0, t.hold[&x.user].raw, before))
    }

    /// OUR OWN trade: the curve only (the study took our trades out of its tape; live the curve is what it is)
    pub fn curve_only(&mut self, mint: &Pk, s: u64, i: u32, vsol: f64, vtok: f64, vs_raw: u64, vt_raw: u64, fr: f64) {
        let Some(t) = self.tok.get_mut(mint) else { return };
        Self::slot_of(t, s as i64);
        t.vsol = vsol; t.vtok = vtok; t.vs_raw = vs_raw; t.vt_raw = vt_raw; t.fr = fr; t.last_i = i;
    }

    /// a token balance change that is no trade of that owner (a transfer in / out): `tok` whole tokens, `raw` raw units, signed
    /// -> the owner's balance before / after in RAW units; None: nothing changed here
    pub fn xfer(&mut self, s: u64, mint: &Pk, owner: &Pk, tok: f64, raw: f64) -> Option<(f64, f64)> {
        let s = s as i64;
        let t = self.tok.get_mut(mint)?;
        if *owner == t.curve { return None; }
        Self::slot_of(t, s);
        let w = h64(owner);
        match t.hold.get_mut(owner) {
            None => { if tok <= 0.0 { return None; } t.hold.insert(*owner, Hold { first: s, tin: tok, bal: tok, maxbal: tok, raw: raw.max(0.0), ..Hold::default() }); Some((0.0, raw.max(0.0))) }
            Some(h) => {
                let r0 = h.raw;
                h.bal += tok; if h.bal < 0.0 { h.bal = 0.0; }
                h.raw = (h.raw + raw).max(0.0);
                if tok > 0.0 { h.tin += tok; }
                h.maxbal = h.maxbal.max(h.bal);
                // (pm.cpp: the creator's balance follows a transfer only once it is a known holder)
                if w == t.creator { t.cr_bal = h.bal; }
                Some((r0, h.raw))
            }
        }
    }

    /// another payer's failed pre-send try on the token (`light`: it invoked Lighthouse)
    pub fn fail(&mut self, s: u64, mint: &Pk, payer: &Pk, light: bool) {
        let s = s as i64;
        let Some(t) = self.tok.get_mut(mint) else { return };
        Self::slot_of(t, s);
        let w = h64(payer);
        t.fails.push_back((s, w));
        if light { t.lfails.push_back((s, w)); }
        while t.fails.front().is_some_and(|q| q.0 <= s - 150) { t.fails.pop_front(); }
        while t.lfails.front().is_some_and(|q| q.0 <= s - 150) { t.lfails.pop_front(); }
    }

    /// the market's dumps closed before `s - 2` join the running sum
    fn mk_close(&mut self, s: i64) {
        let base = self.mkc.len() - 1;
        let mut n = base;
        while n < self.mk_s.len() && self.mk_s[n] < s - 2 { let c = self.mkc[n] + self.mk_f[n].min(30.0); self.mkc.push(c); n += 1; }
    }
    /// pm.cpp mk_at: the dumps in [s - span, s - 2): (their mean follow, their rate per 1000 slots)
    fn mk_at(&self, s: i64, span: i64) -> (f32, f32) {
        let hi = self.mk_s.partition_point(|x| *x < s - 2).min(self.mkc.len() - 1);
        let lo = self.mk_s.partition_point(|x| *x < s - span).min(hi);
        let cnt = (hi - lo) as f32 * 1000.0f32 / span as f32;
        let mean = if hi > lo { ((self.mkc[hi] - self.mkc[lo]) / (hi - lo) as f64) as f32 } else { f32::NAN };
        (mean, cnt)
    }

    /// THE STATE AFTER SLOT `s`: every token that traded in it -> its candidates (pm.cpp, the block after the slot's events)
    pub fn end_slot(&mut self, s: u64, p: &CandP) -> Vec<Cand> {
        let s = s as i64;
        let mut out = Vec::new();
        let mut dirty = std::mem::take(&mut self.dirty);
        dirty.sort_unstable(); dirty.dedup();
        if !dirty.is_empty() { self.mk_close(s); }
        for mint in &dirty {
            let Some(t) = self.tok.get(mint) else { continue };
            if t.ts_last != s { continue; }
            self.cands(mint, t, s, p, &mut out);
        }
        // the idle tokens leave (every 512 slots)
        if s - self.last_prune >= 512 {
            self.last_prune = s;
            let n0 = self.tok.len();
            let idle = self.idle;
            self.tok.retain(|_, t| t.last_ev > s.saturating_sub(idle));
            self.n_idle += (n0 - self.tok.len()) as u64;
            // the market table keeps 30,000 slots (+ a margin); the running sum is rebased
            let cut = self.mk_s.partition_point(|x| *x < s - 31_000);
            if cut > 100_000 && cut < self.mkc.len() {
                let base = self.mkc[cut];
                self.mk_s.drain(..cut); self.mk_f.drain(..cut); self.mkc.drain(..cut);
                for c in self.mkc.iter_mut() { *c -= base; }
                for t in self.tok.values_mut() { t.mko.retain(|m| m.1 >= cut); for m in t.mko.iter_mut() { m.1 -= cut; } }
            }
        }
        out
    }

    fn cands(&self, mint: &Pk, t: &Tok, s: i64, p: &CandP, out: &mut Vec<Cand>) {
        let (vsol, vtok) = (t.vsol, t.vtok);
        if !(vsol >= p.vs_lo && vsol <= p.vs_hi) { return; }
        let drop_min_bag = vtok * (1.0 / p.bag_curve - 1.0);
        // the holders: the count, the >= 1% ones, the create-slot buyers' rest, the five biggest (by balance, ties by the wallet's number)
        let (mut n1, mut nh, mut csrem) = (0i32, 0i64, 0.0f64);
        let mut top: Vec<(f64, u64, &Pk)> = Vec::with_capacity(8);
        for (k, h) in &t.hold {
            let b = h.bal;
            if b <= 1.0 { continue; }
            nh += 1;
            if b >= 1e7 { n1 += 1; }
            if h.cs { csrem += b; }
            let e = (b, h64(k), k);
            let pos = top.iter().position(|q| e.0 > q.0 || (e.0 == q.0 && e.1 < q.1)).unwrap_or(top.len());
            if pos < 5 { top.insert(pos, e); top.truncate(5); }
        }
        if top.is_empty() || top[0].0 < drop_min_bag { return; }
        let top1 = top[0].0;
        let mut top5 = 0.0f64;
        for q in &top { top5 += q.0; }
        let mut x = [f32::NAN; NF];
        let mut c = 0usize;
        let mut put = |v: f32| { x[c] = v; c += 1; };
        put(vsol as f32); put(lg((s - t.cslot) as f64)); put((vtok / 1e9) as f32); put(lg(t.ntr as f64));
        put(if t.nts > 1 { lg((s - t.ts_prev) as f64) } else { -1.0 });
        put(t.lbs as f32); put(t.lss as f32); put(t.lnt as f32); put(if t.ssv > 0.0 { (vsol / t.ssv) as f32 } else { 1.0 });
        const W: [i64; 3] = [5, 25, 150];
        let (mut bs, mut ss, mut nbq, mut nsq) = ([0.0f64; 3], [0.0f64; 3], [0i32; 3], [0i32; 3]);
        let (mut mx, mut mn) = ([vsol, vsol], [vsol, vsol]);
        let mut botb = 0i32;
        for q in t.tr.iter().rev() {
            if q.s <= s - 150 { break; }
            for w in 0..3 { if q.s > s - W[w] { if q.buy { bs[w] += q.sol; nbq[w] += 1; } else { ss[w] += q.sol; nsq[w] += 1; } } }
            if q.s > s - 25 { mx[0] = mx[0].max(q.vsol); mn[0] = mn[0].min(q.vsol); }
            mx[1] = mx[1].max(q.vsol); mn[1] = mn[1].min(q.vsol);
            if q.buy && q.bot { botb += 1; }
        }
        for w in 0..3 { put(bs[w] as f32); put(ss[w] as f32); put(nbq[w] as f32); put(nsq[w] as f32); }
        put((vsol / mx[0]) as f32); put((vsol / mx[1]) as f32); put((vsol / t.maxv) as f32); put((vsol / mn[0]) as f32); put((vsol / mn[1]) as f32);
        put(lg(t.ubuy.len() as f64)); put(n1 as f32); put((top1 / SUPPLY) as f32); put((top5 / SUPPLY) as f32); put(lg(nh as f64)); put((csrem / SUPPLY) as f32);
        put((t.cr_bal / SUPPLY) as f32); put(if t.cr_sold { 1.0 } else { 0.0 });
        put(if t.nbuyt != 0 { t.nrel as f32 / t.nbuyt as f32 } else { 0.0 }); put(if t.nbuyt != 0 { t.nsellt as f32 / t.nbuyt as f32 } else { 0.0 });
        // the rival pre-send payers
        let (mut p25, mut p150, mut pl): (Vec<u64>, Vec<u64>, Vec<u64>) = (Vec::new(), Vec::new(), Vec::new());
        let mut nf25 = 0i32;
        for f in t.fails.iter().rev() { if f.0 <= s - 150 { break; } p150.push(f.1); if f.0 > s - 25 { p25.push(f.1); nf25 += 1; } }
        for f in t.lfails.iter().rev() { if f.0 <= s - 25 { break; } pl.push(f.1); }
        let uniq = |v: &mut Vec<u64>| { v.sort_unstable(); v.dedup(); v.len() as f32 };
        put(uniq(&mut p25)); put(uniq(&mut p150)); put(lg(nf25 as f64)); put(uniq(&mut pl));
        put(t.bots.len() as f32); put(botb as f32);
        // this token's earlier dumps: what came after
        let (mut fsum, mut flast, mut nd) = (0.0f64, f64::NAN, 0i32);
        for d in &t.dumps { if d.0 + 2 > s { continue; } fsum += d.1; flast = d.1; nd += 1; }
        put(nd as f32); put(if nd != 0 { (fsum / nd as f64) as f32 } else { f32::NAN }); put(flast as f32);
        let ((mf, mc), (mf2, _)) = (self.mk_at(s, 3000), self.mk_at(s, 30000));
        put(mf); put(mc); put(mf2);
        put((((t.last_bt.wrapping_add(5 * 3600)) % 86400) as f64 / 3600.0) as f32);
        let cr = self.hist.ch.get(&t.creator);
        put(cr.map_or(0.0, |f| lg(f[2] as f64))); put(match cr { Some(f) if f[2] > 0.0 => f[3], _ => f32::NAN });
        debug_assert_eq!(c, NT);
        let now = vsol / vtok;
        let mut rank = 0u32;
        for (b, w, k) in top.iter().take(p.holders.min(4) as usize) {
            let (b, w) = (*b, *w);
            if b < drop_min_bag { break; }
            let h = &t.hold[*k];
            let mut y = x;
            let mut c = NT;
            let mut put = |v: f32| { y[c] = v; c += 1; };
            put((b / SUPPLY) as f32); put((1.0 - (vtok / (vtok + b)) * (vtok / (vtok + b))) as f32); put(rank as f32); put(if h.maxbal > 0.0 { (b / h.maxbal) as f32 } else { 1.0 }); put(h.nb as f32); put(h.ns as f32);
            let since_first = lg((s - h.first) as f64);
            put(since_first); put(if h.lastb >= 0 { lg((s - h.lastb) as f64) } else { -1.0 }); put(if h.lasts >= 0 { lg((s - h.lasts) as f64) } else { -1.0 }); put(lg((h.first - t.cslot) as f64));
            put(if h.cs { 1.0 } else { 0.0 }); put(if w == t.creator { 1.0 } else { 0.0 }); put(if h.rel { 1.0 } else { 0.0 }); put(lg(h.cup as f64)); put(lg(h.tip as f64 / 1e3)); put(lg(h.first_sol));
            let entry = if h.btok > 0.0 { h.bsol / h.btok } else { f64::NAN };
            put(if h.btok > 0.0 && entry > 0.0 { (now / entry).ln() as f32 } else { f32::NAN });
            put(if h.bsol > 0.0 { (h.ssol / h.bsol) as f32 } else { f32::NAN }); put(if h.maxbal > 0.0 { (h.tin / h.maxbal) as f32 } else { 0.0 });
            match self.hist.hi.get(&w) {
                Some(f) => { put(lg(f[0] as f64)); for q in 1..10 { put(f[q]); } put(if f[5].is_nan() { f32::NAN } else { since_first - f[5] }); }
                None => { put(0.0); for _ in 1..10 { put(f32::NAN); } put(f32::NAN); }
            }
            let jt = self.hist.ch.get(&w);
            put(jt.map_or(0.0, |f| lg(f[0] as f64))); put(jt.map_or(0.0, |f| f[1]));
            debug_assert_eq!(c, NF);
            out.push(Cand { mint: *mint, holder: **k, s: s as u64, rank, bag: b, bag_raw: h.raw, vref: vsol, vtref: vtok, x: y, vs_raw: t.vs_raw, vt_raw: t.vt_raw, fr: t.fr, idx: t.last_i });
            rank += 1;
        }
    }
}

// ---- THE DECISION (evaluate.py decide) ------------------------------------------------------------------------------------

/// the rule's numbers (hot keys; DEFAULT = out/FROZEN.txt's primary setting "A")
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub cand: CandP,
    /// the EV cut (SOL)
    pub cut: f64,
    /// which price levels (LEVELS) and windows (WINDOWS) may be chosen
    pub levels: [bool; 3], pub windows: [bool; 2],
    /// tries per armed slot (the bill in the EV, the paper's count, a live window's pace)
    pub k: u32,
    /// the holder check: a try may fill when the holder is at or under (1 - sold) x its bag
    pub sold: f64,
    /// tokens that send per slot (the best by EV); paper positions open at a time
    pub max_tok: u32, pub max_pos: u32,
    /// the size the EV is scaled to (SOL; the live size key), one failed try's fee (SOL)
    pub size: f64, pub fail_fee: f64,
}
impl Params {
    pub const DEFAULT: Params = Params { cand: CandP::DEFAULT, cut: CUT_A, levels: [true; 3], windows: [true; 2], k: 4, sold: 0.5, max_tok: 3, max_pos: 1, size: 0.2, fail_fee: 9400e-9 };
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"cut": self.cut, "curve_min": self.cand.vs_lo, "curve_max": self.cand.vs_hi, "bag_curve": self.cand.bag_curve, "holders": self.cand.holders,
            "levels": LEVELS.iter().zip(self.levels).filter(|x| x.1).map(|x| *x.0).collect::<Vec<_>>(), "windows": WINDOWS.iter().zip(self.windows).filter(|x| x.1).map(|x| *x.0).collect::<Vec<_>>(),
            "k": self.k, "sold": self.sold, "max_tok": self.max_tok, "max_pos": self.max_pos, "size_ev": self.size, "fail_fee": self.fail_fee})
    }
}

/// one armed decision
#[derive(Clone, Debug, PartialEq)]
pub struct Dec {
    pub mint: Pk, pub holder: Pk,
    /// the state slot (sends from s + 1), the chosen window (slots) and level (index into LEVELS)
    pub s: u64, pub n: u64, pub r: usize,
    pub ev: f32, pub sc: Score, pub rank: u32,
    /// the holder's bag (raw tokens), the curve at the decision (lamports, raw tokens, fee rate, the last trade's block index)
    pub bag: f64, pub vref: f64, pub vt_raw: u64, pub fr: f64, pub idx: u32,
    /// the parameters it was decided with: tries per slot, the sold fraction
    pub k: u32, pub sold: f64,
    /// the scoring time of this token state's candidates (microseconds), how many they were
    pub us: u32, pub ncand: u32,
}
impl Dec {
    /// the last send slot (unless the token trades before)
    pub fn last(&self) -> u64 { self.s + self.n }
    /// the price limit: the curve BEFORE our buy must be at or under this (lamports)
    pub fn limit(&self) -> f64 { LEVELS[self.r] * self.vref }
    /// the holder check's ceiling (raw tokens)
    pub fn ceiling(&self) -> u64 { ceiling(self.bag, self.sold) }
    pub fn json(&self) -> serde_json::Value {
        let r5 = |x: f32| (x as f64 * 1e5).round() / 1e5;
        serde_json::json!([self.s, LEVELS[self.r], self.n, (self.ev as f64 * 1e6).round() / 1e6, r5(self.sc.p2), r5(self.sc.p8), (self.sc.ns as f64 * 100.0).round() / 100.0, r5(self.sc.v[self.r]), self.us, self.ncand,
            (self.vref / 1e3).round() / 1e6, self.bag, self.rank])
    }
}
/// floor((1 - sold) x bag) raw tokens
#[inline]
pub fn ceiling(bag: f64, sold: f64) -> u64 { ((1.0 - sold) * bag.max(0.0)).floor() as u64 }

/// THE EV RULE on one candidate's scores (32-bit arithmetic as numpy did it): the best (EV, window index, level index); None: no
/// allowed pair has a value above 0. evaluate.py `Run`'s keep rule is applied on these three value models
pub fn ev_best(sc: &Score, p: &Params) -> Option<(f32, usize, usize)> {
    if !sc.full { return None; }
    let vmax = sc.v.iter().cloned().fold(f32::MIN, f32::max);
    if !(vmax > 0.001f32 && (sc.p8 * vmax > 2e-5f32 || sc.p2 * vmax > 2e-5f32)) { return None; }
    let ns = sc.ns.clamp(1.0, 8.0);
    let (scale, kf) = ((p.size / 0.5) as f32, (p.k as f64 * p.fail_fee) as f32);
    let mut best: Option<(f32, usize, usize)> = None;
    for (ni, n) in WINDOWS.iter().enumerate() {
        if !p.windows[ni] { continue; }
        let bill = kf * ns.min(*n as f32);
        let pn = if ni == 0 { sc.p2 } else { sc.p8 };
        for r in 0..3 {
            if !p.levels[r] { continue; }
            let v = if sc.v[r] > 0.0 { sc.v[r] } else { -1.0f32 };
            let ev = pn * v * scale - bill;
            if best.is_none_or(|b| ev > b.0) { best = Some((ev, ni, r)); }
        }
    }
    best
}

/// a token state's scored candidates -> (the candidate's index, its EV, window index, level index) of the decision: the best EV
/// above the cut; one holder per state (the first of equals, as the study's stable sort)
pub fn pick(scores: &[Score], p: &Params) -> Option<(usize, f32, usize, usize)> {
    let mut best: Option<(usize, f32, usize, usize)> = None;
    for (ci, sc) in scores.iter().enumerate() {
        if let Some((ev, ni, r)) = ev_best(sc, p) { if ev as f64 > p.cut && best.is_none_or(|b| ev > b.1) { best = Some((ci, ev, ni, r)); } }
    }
    best
}
/// a token state's candidates -> its decision. `us`: the scoring time of the state's candidates
pub fn decide(model: &Model, cands: &[Cand], p: &Params) -> Option<Dec> {
    let t0 = std::time::Instant::now();
    let scores: Vec<Score> = cands.iter().map(|c| model.score(&c.x)).collect();
    let best = pick(&scores, p);
    let us = t0.elapsed().as_micros().min(u32::MAX as u128) as u32;
    let (ci, ev, ni, r) = best?;
    let c = &cands[ci];
    Some(Dec { mint: c.mint, holder: c.holder, s: c.s, n: WINDOWS[ni], r, ev, sc: scores[ci], rank: c.rank, bag: c.bag_raw, vref: c.vref * 1e9, vt_raw: c.vt_raw, fr: c.fr, idx: c.idx, k: p.k, sold: p.sold, us, ncand: cands.len() as u32 })
}

/// A LIVE HM1 TRY's limit on the token's own product `k` (lamports x raw tokens): pump's min tokens out that passes exactly when
/// the curve at execution (before our buy) is at or under `lim` lamports. -> (min tokens out, that state's price, its virtual
/// SOL); Err: why no try can be built
pub fn try_limit(lim: f64, k: f64, spend: u64, fr: f64) -> Result<(u64, f64, u64), &'static str> {
    if !(lim > 0.0 && k > 0.0 && spend > 0 && (0.0..1.0).contains(&fr)) { return Err("hm1_no_state"); }
    if lim >= 400e9 { return Err("hm1_no_limit"); }
    let x = spend as f64 / (1.0 + fr);
    let tl = k / lim;
    let q = (tl * x / (lim + x)).floor();
    if !(q >= 1.0) { return Err("hm1_no_limit"); }
    Ok((q as u64, lim / tl, lim as u64))
}
/// the paper's fill test: the curve before our buy at or under the limit
#[inline]
pub fn fills(vs0: f64, lim: f64) -> bool { vs0 <= lim + 1.0 }

// ---- THE BOOK: chains, the slot plan, the sale, the paper -------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct SlotRec { pub s: u64, pub tries: u32, pub why: Option<&'static str>, /* the state slot of the decision it was sent on */ pub dec: u64 }

/// the holder's qualifying sale (its token account at or under the ceiling)
#[derive(Clone, Debug)]
pub struct Sale {
    pub s: u64, pub i: u32, pub t_rx: u64, pub sol: f64, /* a transfer out, not a sell */ pub xfer: bool,
    pub b_before: f64, pub b_after: f64, pub vs_before: f64, pub vs_after: f64,
    /// why the sale's slot was not a sent slot of the chain (None: it was)
    pub why: Option<&'static str>,
    /// THE FRESH-ARM FACTS: slots from the deciding state to the sale; ms from the decision's hand-over to the sale's arrival; the
    /// PREVIOUS decision of the chain (its state slot; its tries were sent in the slot before the sale; its ceiling / its limit
    /// would pass on this sale)
    pub gap: u64, pub lead_ms: f64, pub prev: Option<(u64, bool, bool, bool)>,
    /// the rival payers on the token at the sale (failed pre-send tries, 150 slots)
    pub rivals: FxHashSet<u64>,
}
impl Sale {
    /// were tries able to fill on this sale in flight: "new" (the deciding state is two or more slots back: its own tries), "old"
    /// (the first send slot, but the chain's previous decision's tries were sent the slot before and would pass too), "race" (the
    /// first send slot of a fresh decision that was handed over before the sale arrived: its tries had `lead_ms` to be sent and
    /// land), "none" (the sale arrived before the decision)
    pub fn in_flight(&self) -> &'static str {
        if self.gap >= 2 { "new" } else if self.prev.is_some_and(|p| p.1 && p.2 && p.3) { "old" } else if self.lead_ms > 0.0 { "race" } else { "none" }
    }
}

struct Chain {
    id: u64, decs: Vec<Dec>, slots: Vec<SlotRec>,
    /// when the newest decision was handed over (ns, the caller's clock)
    t_dec: u64,
    sale: Option<Sale>, tape: Vec<Tp>,
}
impl Chain { fn cur(&self) -> &Dec { self.decs.last().expect("a chain has a decision") } }

/// one chain's line in a slot's plan
#[derive(Clone, Debug)]
pub struct Item { pub id: u64, pub dec: Dec, /* the chain began with this decision / this decision is new this slot */ pub new_chain: bool, pub new_dec: bool, pub send: bool, pub why: Option<&'static str> }
/// what the tries of slot `slot` do: every armed chain (best EV first), the chains that ended (id, mint, why)
#[derive(Clone, Debug, Default)]
pub struct Plan { pub slot: u64, pub items: Vec<Item>, pub ended: Vec<(u64, Pk, &'static str)>,
    /// what the slot before took in the worker, from its first newer tx to this plan (microseconds): its txs, the states, the scoring
    pub close_us: u32 }

/// a chain's end: its record's facts
#[derive(Clone, Debug)]
pub struct Res { pub id: u64, pub decs: Vec<Dec>, pub slots: Vec<SlotRec>, pub result: &'static str, pub last: u64, pub sale: Option<Sale>, pub cells: [Vec<Cell>; 2], pub size: f64,
    /// the buyers behind the sale in its slot: (wallet, block index, SOL, a dip bot of the history, a rival payer on the token)
    pub behind: Vec<(Pk, u32, f64, bool, bool)> }

impl Res {
    pub fn tries(&self) -> u64 { self.slots.iter().map(|r| r.tries as u64).sum() }
    pub fn sent_slots(&self) -> u64 { self.slots.iter().filter(|r| r.tries > 0).count() as u64 }
    pub fn cell(&self, exit: usize, row: i32) -> Option<&Cell> { self.cells[exit].iter().find(|c| c.row == row) }
    /// the known bots (a history dip bot or a rival payer; `extra`: the caller's own list) that bought in the sale slot ahead of our
    /// paper place of `row`: (how many, their SOL)
    pub fn rivals_ahead(&self, row: i32, extra: &dyn Fn(&Pk) -> bool) -> (u32, f64) {
        let Some(d) = &self.sale else { return (0, 0.0) };
        let lim = if row < 0 { u32::MAX } else { d.i + row as u32 };
        self.behind.iter().filter(|b| b.1 <= lim && (b.3 || b.4 || extra(&b.0))).fold((0, 0.0), |a, b| (a.0 + 1, a.1 + b.2))
    }
    /// the result record's rule part (the wrapper adds the mode, the live window, the tries' bill, its own bot list's marks)
    pub fn json(&self, extra: &dyn Fn(&Pk) -> bool) -> serde_json::Value {
        let sol = |x: f64| (x / 1e9 * 1e6).round() / 1e6;
        let key = |row: i32, size: f64| format!("{}|{}", row, if size.fract() == 0.0 { format!("{size:.1}") } else { format!("{size}") });
        let (d0, d1) = (&self.decs[0], self.decs.last().unwrap());
        let (mut fmap, mut f5) = (serde_json::Map::new(), serde_json::Map::new());
        for c in &self.cells[0] {
            fmap.insert(key(c.row, c.size), if c.fill {
                let tk = p7::K / c.vs0 - p7::K / (c.vs0 + c.net);
                let (n, s) = self.rivals_ahead(c.row, extra);
                serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "followers_sol": (c.followers_sol * 1e3).round() / 1e3, "slot": c.fs, "exit_slot": c.fs + EXITS[0],
                    "curve_pre": sol(c.vs0), "curve_post": sol(c.vs0 + c.net), "price": c.size * 1e9 / tk / 1e3, "rivals_ahead": n, "rivals_ahead_sol": (s * 1e3).round() / 1e3})
            } else { serde_json::json!({"fill": false, "why": c.why}) });
        }
        for c in &self.cells[1] {
            f5.insert(key(c.row, c.size), if c.fill { serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "slot": c.fs, "exit_slot": c.fs + EXITS[1]}) } else { serde_json::json!({"fill": false, "why": c.why}) });
        }
        let mut wh = serde_json::Map::new();
        for r in self.slots.iter().filter(|r| r.tries == 0) { let k = r.why.unwrap_or("?"); let n = wh.get(k).and_then(|x| x.as_u64()).unwrap_or(0); wh.insert(k.to_string(), (n + 1).into()); }
        let slots: Vec<serde_json::Value> = self.slots.iter().map(|r| serde_json::json!([r.s, r.tries, r.why, r.dec])).collect();
        let dump = self.sale.as_ref().map(|d| {
            let lim = d1.limit();
            let mut j = serde_json::json!({"slot": d.s, "idx": d.i, "sol": (d.sol * 1e3).round() / 1e3, "transfer": d.xfer, "holder_before": d.b_before, "holder_after": d.b_after,
                "pct_sold": if d.b_before > 0.0 { ((d.b_before - d.b_after) / d.b_before * 1e4).round() / 100.0 } else { 0.0 }, "curve_before": sol(d.vs_before), "curve_after": sol(d.vs_after), "ref": sol(d1.vref), "limit": sol(lim),
                "crossed": fills(d.vs_after, lim), "sent": d.why.is_none(), "state_slot": d1.s, "gap": d.gap, "lead_ms": (d.lead_ms * 100.0).round() / 100.0, "first_send_slot": d.gap <= 1, "in_flight": d.in_flight(),
                "prev": d.prev.map(|p| serde_json::json!({"state_slot": p.0, "sent": p.1, "ceiling_ok": p.2, "limit_ok": p.3}))});
            if let Some(w) = d.why { j["why"] = w.into(); }
            j
        });
        // (b) the known bots that bought behind the sale in its slot: the first 12 buyers there, marked
        let behind: Vec<serde_json::Value> = self.behind.iter().take(12).map(|b| serde_json::json!([b58(&b.0).chars().take(8).collect::<String>(), b.1, (b.2 * 1e3).round() / 1e3,
            if b.3 { "bot" } else { "" }, if b.4 { "riv" } else { "" }, if extra(&b.0) { "list" } else { "" }])).collect();
        let rv: Vec<serde_json::Value> = p7::ROWS.iter().map(|row| { let (n, s) = self.rivals_ahead(*row, extra); serde_json::json!([row, n, (s * 1e3).round() / 1e3]) }).collect();
        serde_json::json!({"kind": NAME, "id": self.id, "mint": b58(&d0.mint), "wallet": b58(&d0.holder), "holder": b58(&d0.holder), "arm_slot": d0.s, "first_slot": d0.s + 1, "window_last": d1.last(),
            "result": self.result, "last_slot": self.last, "armed_slots": self.sent_slots(), "window_slots": self.slots.len(), "slots": slots, "withheld": wh,
            "decisions": self.decs.iter().map(|d| d.json()).collect::<Vec<_>>(), "n_decisions": self.decs.len(),
            "score": {"ev": d1.ev, "p2": d1.sc.p2, "p8": d1.sc.p8, "ns": d1.sc.ns, "v": d1.sc.v, "level": LEVELS[d1.r], "window": d1.n, "us": d1.us, "cands": d1.ncand},
            "us_max": self.decs.iter().map(|d| d.us).max(), "ceiling": d1.ceiling(), "bag": d1.bag, "curve": sol(d1.vref), "limit": sol(d1.limit()),
            "dump": dump, "fills": fmap, "fills_x5": f5, "exits": EXITS, "behind": behind, "rivals_ahead": rv})
    }
}

/// the armed decisions of every token, as chains
pub struct Book {
    /// the paper's size (SOL)
    pub size: f64,
    ch: FxHashMap<Pk, Chain>,
    pend: Vec<Chain>,
    /// the paper's one-position books per exit
    books: [FxHashMap<(i32, usize), u64>; 2],
    next_id: u64,
    /// the chains whose holder sold in the slot being taken (id, mint): they leave the next plan as ended "sale"
    sold: Vec<(u64, Pk)>,
    pub res: Vec<Res>,
    pub n_chains: u64, pub n_decs: u64,
}
impl Book {
    pub fn new(size: f64) -> Book { Book { size, ch: FxHashMap::default(), pend: Vec::new(), books: Default::default(), next_id: 0, sold: Vec::new(), res: Vec::new(), n_chains: 0, n_decs: 0 } }
    pub fn armed_now(&self) -> usize { self.ch.len() }
    pub fn pending(&self) -> usize { self.pend.len() }
    pub fn watching(&self, mint: &Pk) -> bool { self.ch.contains_key(mint) || self.pend.iter().any(|p| p.cur().mint == *mint) }
    /// every armed chain goes without a record (the arm was switched off)
    pub fn clear(&mut self) { self.ch.clear(); self.pend.clear(); self.sold.clear(); }

    fn close(&mut self, mint: &Pk, result: &'static str, last: u64) -> Option<u64> {
        let c = self.ch.remove(mint)?;
        let id = c.id;
        self.res.push(Res { id, decs: c.decs, slots: c.slots, result, last, sale: None, cells: [Vec::new(), Vec::new()], size: self.size, behind: Vec::new() });
        Some(id)
    }

    /// ONE TRADE of a token (after the features took it): the waiting papers' tape; the holder's sale. `b0` / `b1`: the trader's
    /// balance before / after (RAW units); the curve before (SOL)
    #[allow(clippy::too_many_arguments)]
    pub fn trade(&mut self, x: &TradeIn, t_rx: u64, b0: f64, b1: f64, vs_before: f64, rivals: &dyn Fn() -> FxHashSet<u64>) {
        for p in self.pend.iter_mut().filter(|p| p.cur().mint == x.mint) { p.tape.push((x.s, x.i, x.user, x.buy, x.sol * 1e9, x.tok_raw as f64, x.vs_raw as f64)); }
        if x.buy { return; }
        self.holder_down(&x.mint, &x.user, x.s, x.i, t_rx, x.sol, false, b0, b1, vs_before * 1e9, x.vs_raw as f64, rivals);
    }
    /// a transfer out of the holder's account (no trade): the same test (the price did not move: the paper's limit decides)
    #[allow(clippy::too_many_arguments)]
    pub fn xfer(&mut self, mint: &Pk, owner: &Pk, s: u64, i: u32, t_rx: u64, b0: f64, b1: f64, vs: f64, rivals: &dyn Fn() -> FxHashSet<u64>) {
        if b1 >= b0 { return; }
        self.holder_down(mint, owner, s, i, t_rx, 0.0, true, b0, b1, vs * 1e9, vs * 1e9, rivals);
    }
    #[allow(clippy::too_many_arguments)]
    fn holder_down(&mut self, mint: &Pk, who: &Pk, s: u64, i: u32, t_rx: u64, sol: f64, xfer: bool, b0: f64, b1: f64, vs_before: f64, vs_after: f64, rivals: &dyn Fn() -> FxHashSet<u64>) {
        let Some(c) = self.ch.get(mint) else { return };
        let d = c.cur();
        if d.holder != *who || b1 > d.ceiling() as f64 { return; }
        // the sale: was its slot a sent slot of the chain
        let rec = c.slots.iter().rev().find(|r| r.s == s);
        let why = match rec { None if s <= d.s => Some("before_first"), None => Some("after_window"), Some(r) if r.tries == 0 => r.why.or(Some("withheld")), Some(_) => None };
        let prev = (c.decs.len() >= 2).then(|| {
            let q = &c.decs[c.decs.len() - 2];
            (q.s, c.slots.iter().any(|r| r.s + 1 == s && r.tries > 0 && r.dec == q.s), b1 <= q.ceiling() as f64, fills(vs_after, q.limit()))
        });
        let sale = Sale { s, i, t_rx, sol, xfer, b_before: b0, b_after: b1, vs_before, vs_after, why, gap: s.saturating_sub(d.s), lead_ms: (t_rx as f64 - c.t_dec as f64) / 1e6, prev, rivals: rivals() };
        let mut c = self.ch.remove(mint).expect("checked");
        self.sold.push((c.id, *mint));
        c.sale = Some(sale);
        self.pend.push(c);
    }

    /// THE END OF SLOT `s`: `traded` = the tokens that traded in it with their new decision (None: no decision); `t_now`: the
    /// caller's clock (ns) at the hand-over. -> the plan of slot s + 1. The chains that ended and the papers due are in `res`
    pub fn end_slot(&mut self, s: u64, traded: Vec<(Pk, Option<Dec>)>, t_now: u64, p: &Params) -> Plan {
        let mut plan = Plan { slot: s + 1, items: Vec::new(), ended: Vec::new(), close_us: 0 };
        for (id, mint) in self.sold.drain(..) { plan.ended.push((id, mint, "sale")); }
        // a chain whose window was over before this slot (the feed skipped slots): ended where its window ended
        let over: Vec<Pk> = self.ch.iter().filter(|(_, c)| c.cur().last() < s).map(|(m, _)| *m).collect();
        for mint in over { let last = self.ch[&mint].cur().last(); if let Some(id) = self.close(&mint, "expired", last) { plan.ended.push((id, mint, "expired")); } }
        let mut fresh: FxHashMap<Pk, (bool, bool)> = FxHashMap::default();
        for (mint, dec) in traded {
            // a token whose sale's paper is still waiting takes no new chain (one window per token)
            if self.pend.iter().any(|q| q.cur().mint == mint) { continue; }
            match (self.ch.get_mut(&mint), dec) {
                (Some(c), Some(d)) if c.cur().holder == d.holder => { c.decs.push(d); c.t_dec = t_now; self.n_decs += 1; fresh.insert(mint, (false, true)); }
                (Some(_), d) => {
                    let why = if d.is_some() { "holder_change" } else { "no_decision" };
                    if let Some(id) = self.close(&mint, why, s) { plan.ended.push((id, mint, why)); }
                    if let Some(d) = d { self.open(mint, d, t_now); fresh.insert(mint, (true, true)); }
                }
                (None, Some(d)) => { self.open(mint, d, t_now); fresh.insert(mint, (true, true)); }
                (None, None) => {}
            }
        }
        // the chains past their window
        let gone: Vec<Pk> = self.ch.iter().filter(|(_, c)| s + 1 > c.cur().last()).map(|(m, _)| *m).collect();
        for mint in gone { let last = self.ch[&mint].cur().last(); if let Some(id) = self.close(&mint, "expired", last) { plan.ended.push((id, mint, "expired")); } }
        // slot s + 1: the best `max_tok` tokens by EV send
        let mut order: Vec<Pk> = self.ch.keys().copied().collect();
        order.sort_unstable_by(|a, b| { let (x, y) = (&self.ch[a], &self.ch[b]); y.cur().ev.partial_cmp(&x.cur().ev).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)) });
        for (n, mint) in order.iter().enumerate() {
            let c = self.ch.get_mut(mint).expect("listed");
            let send = (n as u32) < p.max_tok;
            let (k, ds) = (c.cur().k, c.cur().s);
            let why = if send { None } else { Some("max_tok") };
            c.slots.push(SlotRec { s: s + 1, tries: if send { k } else { 0 }, why, dec: ds });
            let (nc, nd) = fresh.get(mint).copied().unwrap_or((false, false));
            plan.items.push(Item { id: c.id, dec: c.cur().clone(), new_chain: nc, new_dec: nd, send, why });
        }
        // the papers due
        let mut i = 0;
        while i < self.pend.len() {
            if s + 1 >= self.pend[i].sale.as_ref().map_or(0, |d| d.s) + FINAL_SLOTS { let c = self.pend.remove(i); self.finalize(c, p.max_pos); } else { i += 1; }
        }
        plan
    }

    fn open(&mut self, mint: Pk, d: Dec, t_now: u64) {
        self.next_id += 1; self.n_chains += 1; self.n_decs += 1;
        self.ch.insert(mint, Chain { id: self.next_id, decs: vec![d], slots: Vec::new(), t_dec: t_now, sale: None, tape: Vec::new() });
    }

    fn finalize(&mut self, c: Chain, max_pos: u32) {
        let size = self.size;
        let Some(d) = c.sale.clone() else { return };
        let lim = c.cur().limit();
        let mut cells: [Vec<Cell>; 2] = [Vec::new(), Vec::new()];
        for (xi, exit) in EXITS.iter().enumerate() {
            cells[xi] = match d.why {
                Some(why) => p7::ROWS.iter().map(|&row| Cell { row, size, fill: false, why, place: 0, fs: if row < 0 { d.s + 1 } else { d.s }, vs0: d.vs_after, net: p7::net_of(size), pnl: [0.0; 3], followers: 0, followers_sol: 0.0 }).collect(),
                None => p7::Core::paper_with(d.s, d.i, d.vs_after, &c.tape, &[size], Some(&mut self.books[xi]), max_pos <= 1, *exit, &|vs0, _net| fills(vs0, lim)),
            };
        }
        let behind = c.tape.iter().filter(|t| t.0 == d.s && t.3).map(|t| (t.2, t.1, t.4 / 1e9, false, d.rivals.contains(&h64(&t.2)))).collect();
        self.res.push(Res { id: c.id, decs: c.decs, slots: c.slots, result: "sale", last: d.s, sale: c.sale, cells, size, behind });
    }

    /// the run's end: every sale's paper with the tape so far, every armed chain closed where it stands
    pub fn finish(&mut self, s: u64, max_pos: u32) {
        let keys: Vec<Pk> = self.ch.keys().copied().collect();
        for k in keys { self.close(&k, "run_end", s); }
        for c in std::mem::take(&mut self.pend) { self.finalize(c, max_pos); }
    }
}

// ---- THE ENGINE OF THE ARM: the tap's transactions in, plans and results out ----------------------------------------------

/// counters of the worker
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats { pub txs: u64, pub late: u64, pub dup: u64, pub trades: u64, pub xfers: u64, pub fails: u64, pub states: u64, pub cands: u64, pub scored_us: u64, pub us_max: u32, pub slots: u64,
    /// closing a slot (its txs, the states, the scoring, the plan): total and worst (microseconds)
    pub close_us: u64, pub close_max: u32,
    /// Mayhem launches left out; transfers left out (the owner never traded the token and holds under 2%)
    pub mayhem: u64, pub xfers_small: u64 }

pub struct Engine {
    pub feat: Feat, pub model: Model, pub book: Book, pub p: Params,
    /// our own wallet (its trades move the curve, nothing else)
    pub own: Pk,
    /// score and arm (false: the features are kept, nothing is decided)
    pub on: bool,
    cur: u64, buf: Vec<crate::feeds::Hm1Tx>, seen: FxHashSet<(u64, u32)>,
    pub st: Stats,
    /// keep the last closed slot's candidates in `cands` (the tests look at their inputs; off in a run)
    pub keep_cands: bool, pub cands: Vec<Cand>,
}
impl Engine {
    pub fn new(model: Model, hist: Hist, p: Params, size: f64, own: Pk) -> Engine {
        let mut feat = Feat::new(hist);
        feat.kcheck = true;
        Engine { feat, model, book: Book::new(size), p, own, on: true, cur: 0, buf: Vec::new(), seen: FxHashSet::default(), st: Stats::default(), keep_cands: false, cands: Vec::new() }
    }
    pub fn slot(&self) -> u64 { self.cur }

    /// ONE TRANSACTION of the tap. A tx of a newer slot closes the slot before: -> its plan (None: the same slot goes on). `now`:
    /// the caller's clock (ns), read when the plan is handed over
    pub fn tx(&mut self, x: crate::feeds::Hm1Tx, now: &dyn Fn() -> u64) -> Option<Plan> {
        self.st.txs += 1;
        let mut plan = None;
        if x.slot > self.cur {
            if self.cur != 0 { plan = Some(self.close(now)); }
            self.cur = x.slot;
        } else if x.slot + 1 == self.cur {
            // a straggler of the slot just closed: its state was decided without it; the books still take it (never dropped)
            self.st.late += 1;
            if self.seen.insert((x.slot, x.idx)) { self.apply(&x); }
            return None;
        } else if x.slot < self.cur { self.st.late += 1; return None; }
        self.buf.push(x);
        plan
    }

    /// close the slot being taken: its transactions in block order, the states, the decisions, the plan of the next slot
    pub fn close(&mut self, now: &dyn Fn() -> u64) -> Plan {
        let t_close = std::time::Instant::now();
        let s = self.cur;
        let mut buf = std::mem::take(&mut self.buf);
        buf.sort_by_key(|x| x.idx);
        self.seen.retain(|k| k.0 + 1 >= s);
        for x in &buf { if !self.seen.insert((x.slot, x.idx)) { self.st.dup += 1; continue; } self.apply(x); }
        buf.clear();
        self.buf = buf;
        self.st.slots += 1;
        let cands = self.feat.end_slot(s, &self.p.cand);
        let mut traded: Vec<(Pk, Option<Dec>)> = Vec::new();
        let mut a = 0;
        while a < cands.len() {
            let mut b = a + 1;
            while b < cands.len() && cands[b].mint == cands[a].mint { b += 1; }
            self.st.states += 1; self.st.cands += (b - a) as u64;
            if self.on {
                let t0 = std::time::Instant::now();
                let d = decide(&self.model, &cands[a..b], &self.p);
                let us = t0.elapsed().as_micros() as u64;
                self.st.scored_us += us; self.st.us_max = self.st.us_max.max(us as u32);
                traded.push((cands[a].mint, d));
            }
            a = b;
        }
        if self.keep_cands { self.cands = cands; }
        if !self.on { return Plan { slot: s + 1, ..Default::default() }; }
        // a token that traded without offering a candidate has a new state too (its chain ends)
        let have: FxHashSet<Pk> = traded.iter().map(|t| t.0).collect();
        let more: Vec<Pk> = self.book.ch.iter().filter(|(m, _)| !have.contains(*m) && self.feat.tok.get(*m).is_none_or(|t| t.ts_last == s as i64)).map(|(m, _)| *m).collect();
        for m in more { traded.push((m, None)); }
        let mut plan = self.book.end_slot(s, traded, now(), &self.p);
        let us = t_close.elapsed().as_micros().min(u32::MAX as u128) as u32;
        plan.close_us = us; self.st.close_us += us as u64; self.st.close_max = self.st.close_max.max(us);
        plan
    }

    fn apply(&mut self, x: &crate::feeds::Hm1Tx) {
        let bt = (x.t_rx / 1_000_000_000) as u32;
        if !x.ok {
            if x.payer == self.own { return; }
            if let Some(m) = x.keys.iter().find(|k| self.feat.tracked(k)) { self.st.fails += 1; self.feat.fail(x.slot, m, &x.payer, x.light); }
            return;
        }
        // a Mayhem launch is never followed (the agent moves its curve off the standard product: the study's tape has none of them)
        if x.mayhem { self.st.mayhem += x.creates.len() as u64; }
        else { for c in &x.creates { let cr = if c.creator == [0u8; 32] { c.user } else { c.creator }; self.feat.create(c.mint, x.slot, &cr, c.bonding_curve, bt); } }
        if x.trades.is_empty() { return; }
        let tip: u64 = x.sol_up.iter().filter(|(k, _)| self.model.tips.contains(k) || b58(k).starts_with("noz")).map(|(_, d)| *d).sum();
        let (cup, tip) = (x.cup.map_or(u32::MAX, |c| c.min(0xFFFF_FFFE) as u32), tip.min(u32::MAX as u64) as u32);
        for e in &x.trades {
            let fr = crate::presend::fee_rate(e.fbps, e.cbps);
            let (vsol, vtok) = (e.vsol as f64 / 1e9, e.vtok as f64 / 1e6);
            if e.user == self.own || x.payer == self.own { self.feat.curve_only(&e.mint, x.slot, x.idx, vsol, vtok, e.vsol, e.vtok, fr); continue; }
            let t = TradeIn { s: x.slot, i: x.idx, mint: e.mint, user: e.user, rel: e.user != x.payer, buy: e.buy, sol: e.sol as f64 / 1e9, tok: e.tok as f64 / 1e6, tok_raw: e.tok, vsol, vtok, cup, tip, bt, vs_raw: e.vsol, vt_raw: e.vtok, fr };
            self.trade(&t, x.t_rx);
        }
        for (mint, owner, pre, post) in &x.tb {
            if *owner == self.own || x.trades.iter().any(|e| e.user == *owner) { continue; }
            if *post < XFER_MIN_RAW && !self.feat.traded(mint, owner) { self.st.xfers_small += 1; continue; }
            self.xfer(x.slot, x.idx, x.t_rx, mint, owner, (*post as f64 - *pre as f64) / 1e6, *post as f64 - *pre as f64);
        }
    }
    /// one trade (the tap's, or the parity replay's own)
    pub fn trade(&mut self, t: &TradeIn, t_rx: u64) {
        let Some((b0, b1, before)) = self.feat.trade(t) else { return };
        self.st.trades += 1;
        if self.book.watching(&t.mint) { let (feat, mint, s) = (&self.feat, t.mint, t.s); self.book.trade(t, t_rx, b0, b1, before, &|| feat.rivals(&mint, s)); }
    }
    pub fn xfer(&mut self, s: u64, i: u32, t_rx: u64, mint: &Pk, owner: &Pk, tok: f64, raw: f64) {
        let Some((b0, b1)) = self.feat.xfer(s, mint, owner, tok, raw) else { return };
        self.st.xfers += 1;
        if self.book.watching(mint) { let feat = &self.feat; let vs = feat.curve(mint).map_or(0.0, |c| c.0); self.book.xfer(mint, owner, s, i, t_rx, b0, b1, vs, &|| feat.rivals(mint, s)); }
    }
    /// the results so far, their `behind` lists marked with the history's dip bots
    pub fn take_res(&mut self) -> Vec<Res> {
        let mut v = std::mem::take(&mut self.book.res);
        for r in v.iter_mut() { for b in r.behind.iter_mut() { b.3 = self.feat.hist.bot(h64(&b.0)); } }
        v
    }
}
