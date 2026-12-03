// =====================================================================================================================
// dip62q (owner 12-03; study ~/sniper-studies/sniper-dx1opt-1203/FINDINGS.md 2, src/feat_x.py, feats.py, p30_final.py "B_slot"):
// THE DX1 SCORER, PURE (no clock, no I/O). The engine wrapper is src/bin/snipe_engine/ps62q.rs + ps62m.rs (the hot key
// "devx_score": off | log | live, "devx_score_model": FILE); the per-slot verdict is made in predl7m::Core::clock.
// THE MODEL FILE (JSON, ~/sniper-handoff/dip62q/dx1_model_build.py): the study's own last walk-forward fold (102 gradient-boosted
//   regression trees of depth 4 on 65 inputs), its frozen threshold theta 0.001 (a slot passes when the prediction is ABOVE it), the
//   per-dev history table and the market numbers frozen at the file's build, the three wallet lists the inputs count, a self test.
//   A file whose trees do not reproduce the self test's predictions is refused.
// THE 65 INPUTS at send slot s of an armed DEVX window (dev h, create slot ls), from the token's trades of every wallet but ours in
//   slots < s (the study reads them at the dev's exit slot; the engine at every send slot):
//   ARM (the create slot's facts)   ct, delay, a_ncs, cs_sol, a_nd_buy_sol, a_bd, a_fp, a_reg, a_curve, a_first, creator, hour_pkt
//   NOT COMPUTED (always NaN = the model's own "missing" branch, as in the study's two newest runs): a_riv, a_fleet
//   FROZEN IN THE FILE   dh_n, dh_m5, dh_m10, dh_m30, dh_flat10, dh_fol10, dh_age10, dh_age_sd10 (the dev's earlier windows' PAPER
//                        results: the engine has no such paper) and mk_y6, mk_y24, mk_fol6, mk_fol24, mk_n6 (the same of all devs);
//                        dh_ew decays and dh_gap_h grows with the clock from the file's values. A dev that is not in the file:
//                        dh_n 0, the rest NaN (the study's value of a dev without history)
//   SLOT (the state as slot s starts)   age, n_tr, n_buy, n_sell, nbuyers, nsellers, buy_sol, sell_sol, max_buy, tr5 .. tr560,
//                        buyers100, bsol100, bsol20, ssol20, last_gap, last_any_gap, bd100, fp100, reg100, bd_hold, fp_hold, holders,
//                        hold_pct, top1, dev_share, dd560, lone50, pieces, hb, ref, pred_drop, cap_room
//   DIFFERENCE FROM THE STUDY that can not be removed: hb / pieces (and pred_drop, cap_room, dev_share from hb) are the dev's balance
//   and sell count as slot s STARTS; the study took them right before the exit tx, so a dev trade earlier in the exit slot itself is
//   in the study's value and not in the engine's.
// Units as the study: SOL, whole tokens (raw / 1e6), virtual reserves after the trade.
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};

pub const NF: usize = 65;
pub const FEAT: [&str; NF] = ["ct", "delay", "a_ncs", "cs_sol", "a_nd_buy_sol", "a_bd", "a_fp", "a_reg", "a_curve", "a_first", "a_riv", "a_fleet", "creator", "hour_pkt",
    "dh_n", "dh_m5", "dh_m10", "dh_m30", "dh_ew", "dh_flat10", "dh_fol10", "dh_age10", "dh_age_sd10", "dh_gap_h", "mk_y6", "mk_y24", "mk_fol6", "mk_fol24", "mk_n6",
    "age", "n_tr", "n_buy", "n_sell", "nbuyers", "nsellers", "buy_sol", "sell_sol", "max_buy", "tr5", "tr20", "tr100", "tr280", "tr560", "buyers100", "bsol100", "bsol20", "ssol20",
    "last_gap", "last_any_gap", "bd100", "fp100", "reg100", "bd_hold", "fp_hold", "holders", "hold_pct", "top1", "dev_share", "dd560", "lone50", "pieces", "hb", "ref", "pred_drop", "cap_room"];
/// the inputs the engine never fills (NaN)
pub const NAN_FEAT: [&str; 2] = ["a_riv", "a_fleet"];
/// whole tokens
pub const SUP: f64 = 1e9;
/// the curve's product in SOL x whole tokens (the study's K)
pub const K: f64 = 30.0 * 1073e6;
/// the price cap's factor in cap_room (the study's CAPF)
pub const CAPF: f64 = 0.4;
/// seconds per slot in the window's time (the study's SLOT_S)
pub const SLOT_S: f64 = 60.0 / 280.0;
pub const SELFTEST_TOL: f64 = 1e-9;
/// a tape longer than this is no longer judged (the verdict is "na")
pub const ROWS_MAX: usize = 8192;

struct Tree { f: Vec<u16>, t: Vec<f64>, ml: Vec<bool>, l: Vec<u32>, r: Vec<u32>, v: Vec<f64>, leaf: Vec<bool> }
/// the trees (sklearn HistGradientBoostingRegressor: x <= threshold goes left, NaN by the node's own flag)
pub struct Gbt { base: f64, trees: Vec<Tree> }
impl Gbt {
    pub fn trees(&self) -> usize { self.trees.len() }
    pub fn from_json(j: &serde_json::Value) -> Result<Gbt, String> {
        let base = j["base"].as_f64().filter(|b| b.is_finite()).ok_or("no \"base\"")?;
        let ts = j["trees"].as_array().filter(|a| !a.is_empty()).ok_or("no \"trees\"")?;
        let mut trees = Vec::with_capacity(ts.len());
        for (ti, t) in ts.iter().enumerate() {
            let arr = |k: &str| t[k].as_array().ok_or_else(|| format!("tree {ti}: no \"{k}\""));
            let (f, th, ml, l, r, v, lf) = (arr("f")?, arr("t")?, arr("ml")?, arr("l")?, arr("r")?, arr("v")?, arr("leaf")?);
            let n = f.len();
            if n == 0 || [th.len(), ml.len(), l.len(), r.len(), v.len(), lf.len()].iter().any(|x| *x != n) { return Err(format!("tree {ti}: its arrays differ in length")); }
            let mut tr = Tree { f: Vec::with_capacity(n), t: Vec::with_capacity(n), ml: Vec::with_capacity(n), l: Vec::with_capacity(n), r: Vec::with_capacity(n), v: Vec::with_capacity(n), leaf: Vec::with_capacity(n) };
            for i in 0..n {
                let leaf = lf[i].as_u64().ok_or_else(|| format!("tree {ti} node {i}: leaf"))? != 0;
                let (fi, li, ri) = (f[i].as_u64().unwrap_or(u64::MAX), l[i].as_u64().unwrap_or(0) as usize, r[i].as_u64().unwrap_or(0) as usize);
                // a split's children come after it (the walk ends) and its input exists
                if !leaf && (fi >= NF as u64 || li <= i || ri <= i || li >= n || ri >= n) { return Err(format!("tree {ti} node {i}: a bad split")); }
                let val = v[i].as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("tree {ti} node {i}: value"))?;
                tr.f.push(if leaf { 0 } else { fi as u16 }); tr.t.push(th[i].as_f64().unwrap_or(0.0)); tr.ml.push(ml[i].as_u64().unwrap_or(0) != 0);
                tr.l.push(li as u32); tr.r.push(ri as u32); tr.v.push(val); tr.leaf.push(leaf);
            }
            trees.push(tr);
        }
        Ok(Gbt { base, trees })
    }
    pub fn predict(&self, x: &[f64; NF]) -> f64 {
        let mut s = self.base;
        for t in &self.trees {
            let mut i = 0usize;
            while !t.leaf[i] {
                let xv = x[t.f[i] as usize];
                i = (if xv.is_nan() { if t.ml[i] { t.l[i] } else { t.r[i] } } else if xv <= t.t[i] { t.l[i] } else { t.r[i] }) as usize;
            }
            s += t.v[i];
        }
        s
    }
}

/// a dev's history as the file froze it (the study's add_hist over every window of the dev in its table)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevH { pub delay: Option<f64>, pub n: f64, pub m5: f64, pub m10: f64, pub m30: f64, pub ew_num: f64, pub ew_den: f64, pub flat10: f64, pub fol10: f64, pub age10: f64, pub age_sd10: f64, pub t_last: f64 }

pub struct Model {
    pub gbt: Gbt,
    /// a slot passes when the prediction is above this
    pub theta: f64,
    pub devs: FxHashMap<Pk, DevH>,
    /// mk_y6, mk_y24, mk_fol6, mk_fol24, mk_n6 (NaN: none in the file)
    pub mk: [f64; 5],
    /// the history's reference time (unix s), the decay's half life (s), the shrink count
    pub t_ref: f64, pub hl: f64, pub shrink: f64,
    pub bd: FxHashSet<Pk>, pub fp: FxHashSet<Pk>, pub reg: FxHashSet<Pk>,
    /// {built_utc, id, trees, devs, as_of_slot, as_of_t, train, fit_check, theta}; `id`: 8 hex of the file's bytes (FNV-1a)
    pub meta: serde_json::Value, pub id: String,
    pub selftest_n: usize, pub selftest_max: f64,
}
fn pk_of(x: &serde_json::Value) -> Option<Pk> { x.as_str().and_then(|t| bs58::decode(t).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()) }
fn fnv8(b: &[u8]) -> String { let mut h: u64 = 0xcbf29ce484222325; for x in b { h ^= *x as u64; h = h.wrapping_mul(0x100000001b3); } format!("{:08x}", (h >> 32) as u32 ^ h as u32) }
impl Model {
    pub fn from_bytes(b: &[u8]) -> Result<Model, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["dx1_model"] != 1 { return Err("not a DX1 scorer file (\"dx1_model\": 1)".into()); }
        let fe = j["features"].as_array().ok_or("no \"features\"")?;
        if fe.len() != NF || fe.iter().zip(FEAT.iter()).any(|(a, b)| a.as_str() != Some(*b)) { return Err(format!("its \"features\" are not the engine's {NF} inputs in order")); }
        let theta = j["theta"].as_f64().filter(|x| x.is_finite()).ok_or("no \"theta\"")?;
        let gbt = Gbt::from_json(&j)?;
        let h = &j["hist"];
        let (t_ref, hl, shrink) = (h["as_of_t"].as_f64().filter(|x| *x > 0.0).ok_or("no \"hist\".\"as_of_t\"")?, h["half_life_s"].as_f64().filter(|x| *x > 0.0).ok_or("no \"hist\".\"half_life_s\"")?, h["shrink"].as_f64().filter(|x| *x >= 0.0).ok_or("no \"hist\".\"shrink\"")?);
        let mut devs = FxHashMap::default();
        for (w, d) in h["devs"].as_object().ok_or("no \"hist\".\"devs\"")? {
            let k = pk_of(&serde_json::Value::from(w.as_str())).ok_or_else(|| format!("\"hist\".\"devs\": {w} is not a wallet"))?;
            let f = |name: &str| d[name].as_f64().unwrap_or(f64::NAN);
            devs.insert(k, DevH { delay: d["delay"].as_f64(), n: d["n"].as_f64().unwrap_or(0.0), m5: f("m5"), m10: f("m10"), m30: f("m30"), ew_num: f("ew_num"), ew_den: f("ew_den"), flat10: f("flat10"), fol10: f("fol10"),
                age10: f("age10"), age_sd10: f("age_sd10"), t_last: f("t_last") });
        }
        let m = &j["market"];
        let mk = [m["y6"].as_f64().unwrap_or(f64::NAN), m["y24"].as_f64().unwrap_or(f64::NAN), m["fol6"].as_f64().unwrap_or(f64::NAN), m["fol24"].as_f64().unwrap_or(f64::NAN), m["n6"].as_f64().unwrap_or(f64::NAN)];
        let list = |name: &str| -> Result<FxHashSet<Pk>, String> {
            let a = j["lists"][name].as_array().ok_or_else(|| format!("no \"lists\".\"{name}\""))?;
            let s: FxHashSet<Pk> = a.iter().filter_map(pk_of).collect();
            if s.len() != a.len() { return Err(format!("\"lists\".\"{name}\": {} of {} entries are not wallets (or repeat)", a.len() - s.len(), a.len())); }
            Ok(s)
        };
        let (bd, fp, reg) = (list("bd")?, list("fp")?, list("reg")?);
        // the self test: the file's own rows through these trees
        let st = j["selftest"].as_array().filter(|a| !a.is_empty()).ok_or("no \"selftest\"")?;
        let mut worst = 0.0f64;
        for (i, r) in st.iter().enumerate() {
            let xs = r["x"].as_array().filter(|a| a.len() == NF).ok_or_else(|| format!("selftest row {i}: not {NF} inputs"))?;
            let mut x = [f64::NAN; NF];
            for (k, v) in xs.iter().enumerate() { x[k] = v.as_f64().unwrap_or(f64::NAN); }
            let want = r["p"].as_f64().ok_or_else(|| format!("selftest row {i}: no \"p\""))?;
            worst = worst.max((gbt.predict(&x) - want).abs());
        }
        if !(worst <= SELFTEST_TOL) { return Err(format!("the self test FAILED: the trees differ from the file's own predictions by up to {worst:e}")); }
        let id = fnv8(b);
        let meta = serde_json::json!({"id": id, "built_utc": j["built_utc"], "trees": gbt.trees(), "theta": theta, "devs": devs.len(), "as_of_slot": h["as_of_slot"], "as_of_t": t_ref, "train": j["train"], "fit_check": j["fit_check"],
            "lists": {"bd": bd.len(), "fp": fp.len(), "reg": reg.len()}, "selftest": {"rows": st.len(), "max_diff": worst}});
        Ok(Model { gbt, theta, devs, mk, t_ref, hl, shrink, bd, fp, reg, meta, id, selftest_n: st.len(), selftest_max: worst })
    }
    /// the verdict of a prediction
    #[inline]
    pub fn pass(&self, p: f64) -> bool { p > self.theta }
}

/// one trade of the token (not ours): SOL, whole tokens, the virtual reserves after it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row { pub s: u64, pub i: u32, pub w: Pk, pub buy: bool, pub sol: f64, pub tok: f64, pub vs: f64, pub vt: f64 }
impl Row {
    /// from the feed's units (lamports, raw tokens)
    pub fn raw(s: u64, i: u32, w: Pk, buy: bool, sol: f64, tok: f64, vsol: f64, vtok: f64) -> Row { Row { s, i, w, buy, sol: sol / 1e9, tok: tok / 1e6, vs: vsol / 1e9, vt: vtok / 1e6 } }
}
/// add a row keeping the tape in (slot, block index) order (a late row goes to its place; equal positions keep their arrival order)
pub fn push(rows: &mut Vec<Row>, r: Row) {
    let mut k = rows.len();
    while k > 0 && (rows[k - 1].s, rows[k - 1].i) > (r.s, r.i) { k -= 1; }
    rows.insert(k, r);
}

/// THE 65 INPUTS as send slot `s` starts. `rows`: the token's tape in order (push); `ls`: the create slot; `bt`: the create's time
/// (unix s); `delay`: the arm's delay (used when the file has none for the dev). None: no row before `s`, or the dev has no
/// create-slot buy on the tape (the tape is not whole)
#[allow(clippy::too_many_arguments)]
pub fn features(rows: &[Row], ls: u64, dev: &Pk, creator: bool, bt: f64, delay: u64, s: u64, m: &Model) -> Option<[f64; NF]> {
    let n = rows.partition_point(|r| r.s < s);
    if n == 0 { return None; }
    let rows = &rows[..n];
    let mut x = [f64::NAN; NF];
    // ---- the create slot
    let ecs = rows.partition_point(|r| r.s <= ls);
    let (mut ct, mut cs_sol, mut nd_buy_sol, mut first_buy): (f64, f64, f64, Option<bool>) = (0.0, 0.0, 0.0, None);
    let (mut cs_buyers, mut a_bd, mut a_fp, mut a_reg): (FxHashSet<Pk>, FxHashSet<Pk>, FxHashSet<Pk>, FxHashSet<Pk>) = Default::default();
    for r in &rows[..ecs] {
        let is_dev = r.w == *dev;
        if r.buy && r.s == ls {
            cs_buyers.insert(r.w);
            if first_buy.is_none() { first_buy = Some(is_dev); }
            if is_dev { ct += r.tok; cs_sol += r.sol; }
        }
        if !is_dev {
            if r.buy { nd_buy_sol += r.sol; }
            if m.bd.contains(&r.w) { a_bd.insert(r.w); }
            if m.fp.contains(&r.w) { a_fp.insert(r.w); }
            if m.reg.contains(&r.w) { a_reg.insert(r.w); }
        }
    }
    if !(ct > 0.0) || ecs == 0 { return None; }
    let age = s.saturating_sub(ls) as f64;
    let t = bt + age * SLOT_S;
    let h = m.devs.get(dev);
    x[0] = ct / SUP;
    x[1] = h.and_then(|h| h.delay).unwrap_or(delay as f64);
    x[2] = cs_buyers.len() as f64; x[3] = cs_sol; x[4] = nd_buy_sol; x[5] = a_bd.len() as f64; x[6] = a_fp.len() as f64; x[7] = a_reg.len() as f64;
    x[8] = rows[ecs - 1].vs; x[9] = if first_buy == Some(true) { 1.0 } else { 0.0 };
    // x[10] a_riv, x[11] a_fleet: NaN
    x[12] = if creator { 1.0 } else { 0.0 };
    x[13] = (((t + 5.0 * 3600.0).rem_euclid(86400.0)) / 3600.0).floor();
    // ---- the dev's history and the market, as the file froze them
    match h.filter(|h| h.n > 0.0) {
        Some(h) => {
            let f = 0.5f64.powf((t - m.t_ref) / m.hl);
            x[14] = h.n; x[15] = h.m5; x[16] = h.m10; x[17] = h.m30; x[18] = h.ew_num * f / (h.ew_den * f + m.shrink);
            x[19] = h.flat10; x[20] = h.fol10; x[21] = h.age10; x[22] = h.age_sd10; x[23] = (t - h.t_last) / 3600.0;
        }
        None => x[14] = 0.0,
    }
    x[24..29].copy_from_slice(&m.mk);
    // ---- the slot state: every row before s
    let (mut n_buy, mut n_sell, mut buy_sol, mut sell_sol, mut max_buy) = (0u32, 0u32, 0.0f64, 0.0f64, 0.0f64);
    let mut tr = [0u32; 5];
    let (mut bsol100, mut bsol20, mut ssol20) = (0.0f64, 0.0f64, 0.0f64);
    let (mut buyers, mut sellers, mut buyers100, mut bd100, mut fp100, mut reg100): (FxHashSet<Pk>, FxHashSet<Pk>, FxHashSet<Pk>, FxHashSet<Pk>, FxHashSet<Pk>, FxHashSet<Pk>) = Default::default();
    let mut bal: FxHashMap<Pk, f64> = FxHashMap::default();
    let (mut last_nd, mut lone50, mut pmax, mut any560): (Option<u64>, bool, f64, bool) = (None, true, 0.0, false);
    let (mut dev_sells, mut last_dev_sell): (u32, Option<(u64, u32)>) = (0, None);
    const WIN: [u64; 5] = [5, 20, 100, 280, 560];
    for r in rows {
        *bal.entry(r.w).or_default() += if r.buy { r.tok } else { -r.tok };
        if r.s + 560 >= s { let p = r.vs / r.vt; if !any560 || p > pmax { pmax = p; } any560 = true; }
        if r.w == *dev {
            if !r.buy && last_dev_sell != Some((r.s, r.i)) { dev_sells += 1; last_dev_sell = Some((r.s, r.i)); }
            continue;
        }
        last_nd = Some(r.s);
        for (k, wn) in WIN.iter().enumerate() { if r.s + wn >= s { tr[k] += 1; } }
        let (in100, in20) = (r.s + 100 >= s, r.s + 20 >= s);
        if r.buy {
            n_buy += 1; buy_sol += r.sol; if r.sol > max_buy { max_buy = r.sol; }
            buyers.insert(r.w);
            if in100 { buyers100.insert(r.w); bsol100 += r.sol; }
            if in20 { bsol20 += r.sol; }
            if r.s + 50 >= s { lone50 = false; }
        } else {
            n_sell += 1; sell_sol += r.sol; sellers.insert(r.w);
            if in20 { ssol20 += r.sol; }
        }
        if in100 {
            if m.bd.contains(&r.w) { bd100.insert(r.w); }
            if m.fp.contains(&r.w) { fp100.insert(r.w); }
            if m.reg.contains(&r.w) { reg100.insert(r.w); }
        }
    }
    let last = &rows[n - 1];
    let (mut holders, mut bd_hold, mut fp_hold, mut hold_sum, mut top1, mut out_tok) = (0u32, 0u32, 0u32, 0.0f64, 0.0f64, 0.0f64);
    for (w, b) in &bal {
        out_tok += *b;
        if w == dev || !(*b > 1e-3 * SUP) { continue; }
        holders += 1; hold_sum += *b; if *b > top1 { top1 = *b; }
        if m.bd.contains(w) { bd_hold += 1; }
        if m.fp.contains(w) { fp_hold += 1; }
    }
    let hb = bal.get(dev).copied().unwrap_or(0.0);
    let reference = last.vs;
    let p_now = reference / last.vt;
    let pmax = if any560 { pmax } else { p_now };
    let floor = K / (K / reference + hb);
    x[29] = age; x[30] = (n_buy + n_sell) as f64; x[31] = n_buy as f64; x[32] = n_sell as f64; x[33] = buyers.len() as f64; x[34] = sellers.len() as f64;
    x[35] = buy_sol; x[36] = sell_sol; x[37] = max_buy;
    for k in 0..5 { x[38 + k] = tr[k] as f64; }
    x[43] = buyers100.len() as f64; x[44] = bsol100; x[45] = bsol20; x[46] = ssol20;
    x[47] = last_nd.map_or(9999.0, |l| (s - l) as f64); x[48] = (s - last.s) as f64;
    x[49] = bd100.len() as f64; x[50] = fp100.len() as f64; x[51] = reg100.len() as f64;
    x[52] = bd_hold as f64; x[53] = fp_hold as f64; x[54] = holders as f64; x[55] = hold_sum / SUP; x[56] = top1 / SUP;
    x[57] = if out_tok > 0.0 { hb / out_tok } else { 1.0 };
    x[58] = if pmax > 0.0 { (pmax - p_now) / pmax } else { 0.0 };
    x[59] = if lone50 { 1.0 } else { 0.0 };
    x[60] = 1.0 + dev_sells as f64;
    x[61] = hb / SUP; x[62] = reference; x[63] = 1.0 - floor / reference;
    x[64] = (reference - CAPF * (reference - floor) - reference) / reference;
    Some(x)
}

/// the verdict of send slot `s`: (pass, the prediction); None: not judged ("na": no model row, the tape is not whole or too long)
#[allow(clippy::too_many_arguments)]
pub fn verdict(rows: &[Row], whole: bool, ls: u64, dev: &Pk, creator: bool, bt: f64, delay: u64, s: u64, m: &Model) -> Option<(bool, f64)> {
    if !whole || rows.len() > ROWS_MAX { return None; }
    let x = features(rows, ls, dev, creator, bt, delay, s, m)?;
    let p = m.gbt.predict(&x);
    Some((m.pass(p), p))
}
