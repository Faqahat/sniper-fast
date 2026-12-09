// =====================================================================================================================
// dip62s LR1 ("launch reaction"; owner OK 4 Dec 2026): THE PURE PARTS (no clock, no I/O). Study ~/sniper-studies/sniper-reactbest-1204
// (out/SUMMARY.txt, lch_check.txt, rules.txt; src/ev.py = the event set and the 35 inputs, src/train_rb.py = the model, src/hl.py = the
// paper's landing rows and costs, src/rules.py / lch_check.py = the L1 rule). The engine wrapper is src/bin/snipe_engine/lr1ctl.rs
// (hot keys, budgets, records, the fire through the regular live buy path); the offline parity replay is src/bin/lr1_replay.rs.
//
// THE TRIGGER (ev.py `evs`, restricted to the model's family `age0`): one executed trade of a token THIS FEED SAW CREATED, in its
//   CREATE SLOT, of a non-Mayhem token whose curve rows so far keep the constant product (ev.py excludes Mayhem / "weird" mints), not
//   ours, that is a BUY >= 0.5 SOL or a SELL >= 0.3 SOL whose own row drops the price >= 3%.
// THE 35 INPUTS (ev.py FEATS; 28 "i" / 29 "ipos" are zeroed: the "noi" model never splits on them) are computed EXACTLY as ev.py /
//   prep_c.py do, from the token's rows BEFORE the trigger (slot, tx index, event order) and the trigger row itself:
//   every raw amount is first rounded the way the study's tape stored it (f32 of SOL / whole tokens), the arithmetic is f64, every
//   input is stored as f32. Differences that can not be removed (counted by the parity replay): the study's window sums are
//   differences of whole-day float cumulative sums (here: direct sums; ~1e-10 SOL), its "weird" / "fake" mint exclusion looks at the
//   whole day (here: the rows so far), and it removed our own rows from the curve (here: our rows are not counted, the curve is
//   the chain's).
// THE MODEL: the frozen sklearn HistGradientBoostingRegressor RB-lchnoi exported node by node (lr1_model_export.py; thresholds and leaf
//   values as IEEE bits). Fire when float32(prediction) > float32(tau / 1000) (numpy compares a float32 array with a float in float32).
// THE L1 RULE (rules.py / lch_check.py L1): buy, age 0, amount >= 2.0 SOL, trade number 5..12, no sell in 25 slots, curve <= 45 SOL
//   (all compared in float32 as the study's float32 inputs).
// THE PAPER (hl.py): landing rows at +20/+100/+110/+190/+350 tx positions after the trigger ("M0", the MEASURED r121 reactive mix;
//   a row spills to the next slot when its position > 1.1 x the slot's last pump tx index), plus S10 (+25), S30 (+75), S60 (+150), N50
//   (next slot +50); fill only if the landing price <= guard x the trigger's post-trade price (else a failed buy, 0.5 mSOL); exit
//   N slots after the landing slot at the same position; pump fee 1.25% a side inside the curve math, 3.0 mSOL fixed per round trip;
//   stresses plain / fol8 (followers keep 80% of the rise) / strict (fol8 + our buy replaces later buying + fills x0.74) / cal
//   (strict - 2.5 mSOL per fill x size / 0.2, the MEASURED r121 haircut).
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;

pub const NF: usize = 35;
pub const FEAT: [&str; NF] = ["kind", "amt", "move", "qr", "age", "iscr", "frac", "hold", "entry_age", "pnl", "cin", "ntr", "nb5", "ns5", "bs5", "ss5", "bs25", "ss25", "nb25", "ns25",
    "ret5", "ret25", "dd", "maxqr", "since_buy", "since_dump", "ndump100", "same_slot", "i", "ipos", "dev_left", "nbot100", "actor_bot", "net100", "pvl"];
/// the inputs the model was fitted without (zeroed at fit and predict; no split uses them)
pub const DROPPED: [usize; 2] = [28, 29];
/// a trigger: a buy of at least this (SOL) / a sell of at least this dropping the price at least EV_DROP (ev.py `evs`)
pub const EV_BUY_MIN: f64 = 0.5;
pub const EV_SELL_MIN: f64 = 0.3;
pub const EV_DROP: f64 = 0.03;
/// the frequent-wallet set: wallets with at least this many trades on the previous run's tape (ev.py BOTN)
pub const BOTN: u64 = 300;
/// the curve's constant product (SOL x whole tokens; ev.py K0) and the "weird" mint test (evmap.mayhem_rows: consecutive rows' product
/// ratio off by more than this)
pub const K0: f64 = 30.0 * 1.073e9;
pub const CP_TOL: f64 = 0.005;
/// prep_c.py `fake`: a buy of more than 20 SOL on a curve that held under 35 SOL before it
pub const FAKE_SOL: i64 = 20_000_000_000;
pub const FAKE_X: i64 = 35_000_000_000;
/// the study's own wallets (ev.py OURS): never a trigger, never counted
pub const STUDY_OURS: [&str; 3] = ["EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x", "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR", "2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE"];
/// the paper's costs (hl.py): pump fee per side, fixed SOL per round trip, a failed buy's fee, the guard, the r121 haircut per fill at 0.2
pub const FEE: f64 = 0.0125;
pub const CFIX: f64 = 0.0030;
pub const REJ: f64 = 0.0005;
pub const GUARD: f64 = 1.05;
pub const HC: f64 = 0.0025;
pub const SPILLC: f64 = 1.1;
/// tx keys of the paper's locate (ev.py KS)
pub const KS: u64 = 12;

/// one trade row in the study's units: SOL and whole tokens rounded to f32 as the tape stored them (`tok64`: the unrounded token amount
/// prep_c.py summed for the wallet's balance)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row { pub s: u64, pub i: u32, pub j: u32, pub user: Pk, pub buy: bool, pub ours: bool, pub amt: f32, pub tok: f32, pub tok64: f64, pub qr: f32, pub br: f32 }
impl Row {
    /// from the feed's TradeEvent (lamports, raw token units, the virtual reserves after the trade)
    #[allow(clippy::too_many_arguments)]
    pub fn raw(s: u64, i: u32, j: u32, user: Pk, buy: bool, ours: bool, sol: u64, tok: u64, vsol: u64, vtok: u64) -> Row {
        Row { s, i, j, user, buy, ours, amt: (sol as f64 / 1e9) as f32, tok: (tok as f64 / 1e6) as f32, tok64: tok as f64 / 1e6, qr: (vsol as f64 / 1e9) as f32, br: (vtok as f64 / 1e6) as f32 }
    }
    #[inline]
    pub fn key(&self) -> (u64, u32, u32) { (self.s, self.i, self.j) }
    #[inline]
    fn px(&self) -> f64 { self.qr as f64 / self.br as f64 }
    /// ev.py's per-row price drop of a sell (0 for a buy / an empty curve)
    pub fn drop(&self) -> f64 {
        let (qr, br, amt, tok) = (self.qr as f64, self.br as f64, self.amt as f64, self.tok as f64);
        if !self.buy && br - tok > 0.0 { 1.0 - (qr / br) / ((qr + amt) / (br - tok)) } else { 0.0 }
    }
    /// a dump row of ev.py's counters (a sell >= 0.3 SOL dropping >= 3%)
    fn is_dump(&self) -> bool { !self.buy && self.drop() >= EV_DROP && self.amt as f64 >= EV_SELL_MIN }
}

/// ev.py `evs` for one valid row: a buy >= 0.5 SOL or a sell >= 0.3 SOL dropping the price >= 3%
pub fn is_event(r: &Row) -> bool {
    !r.ours && ((r.buy && r.amt as f64 >= EV_BUY_MIN) || (!r.buy && r.amt as f64 >= EV_SELL_MIN && r.drop() >= EV_DROP))
}

/// what the inputs need of the launch: its create slot, its creator and the create's signer (prep_c.py `iscr`: user == creator or user)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Launch { pub cs: u64, pub creator: Pk, pub signer: Pk }

/// the 35 inputs of event row `q` (ev.py `feats` + prep_c.py's wallet state), from `prior` = the token's rows before it in (slot, index,
/// event) order (every row: ours too; only the valid ones are counted, as ev.py's `valid`)
pub fn features(prior: &[Row], q: &Row, l: &Launch, bot: &dyn Fn(&Pk) -> bool) -> [f32; NF] {
    let mut x = [0f32; NF];
    let (qr, br, amt, tok) = (q.qr as f64, q.br as f64, q.amt as f64, q.tok as f64);
    let px = qr / br;
    let iscr = |u: &Pk| *u == l.creator || *u == l.signer;
    // the wallet's state on the token before q (prep_c.py ustate_k over every row: balance, first slot; ev.py ustate over curve rows: cash in / out)
    let (mut b, mut ufs, mut ci, mut co, mut seen) = (0f64, q.s, 0f64, 0f64, false);
    for r in prior.iter().filter(|r| r.user == q.user) {
        if !seen { ufs = r.s; seen = true; }
        if r.buy { b += r.tok64; ci += r.amt as f64 * 1.0125; } else { b -= r.tok64; co += r.amt as f64 * 0.9875; }
    }
    let (ubal, cin, cout) = ((b as f32) as f64, (ci as f32) as f64, (co as f32) as f64);
    // the windows' first rows (any row: ev.py's two pointers run over the whole block) and the block's first row
    let first_at = |lo: i64| prior.iter().position(|r| r.s as i64 >= lo).unwrap_or(prior.len());
    let (p5, p25, p100) = (first_at(q.s as i64 - 5), first_at(q.s as i64 - 25), first_at(q.s as i64 - 100));
    let px_at = |p: usize| if p < prior.len() { prior[p].px() } else { px };
    // counters over the valid rows of each window, the running state over every valid row before q
    #[derive(Default, Clone, Copy)]
    struct W { nb: f64, ns: f64, bs: f64, ss: f64, nbot: f64, ndump: f64 }
    let (mut w5, mut w25, mut w100) = (W::default(), W::default(), W::default());
    let (mut ntr, mut maxpx, mut maxq) = (0u64, 0f64, 0f64);
    let (mut lastbuy, mut lastdump): (Option<u64>, Option<u64>) = (None, None);
    let (mut crb, mut crmax, mut crseen) = (0f64, 0f64, false);
    for (k, r) in prior.iter().enumerate() {
        if r.ours { continue; }
        ntr += 1;
        let dump = r.is_dump();
        for (w, p) in [(&mut w5, p5), (&mut w25, p25), (&mut w100, p100)] {
            if k < p { continue; }
            if r.buy { w.nb += 1.0; w.bs += r.amt as f64; if bot(&r.user) { w.nbot += 1.0; } } else { w.ns += 1.0; w.ss += r.amt as f64; }
            if dump { w.ndump += 1.0; }
        }
        let p = r.px();
        if p > maxpx { maxpx = p; }
        if r.qr as f64 > maxq { maxq = r.qr as f64; }
        if r.buy { lastbuy = Some(r.s); } else if dump { lastdump = Some(r.s); }
        if iscr(&r.user) {
            crseen = true;
            if r.buy { crb += r.tok as f64; } else { crb -= r.tok as f64; }
            if crb > crmax { crmax = crb; }
        }
    }
    ntr += 1;
    let (pb, mv) = if q.buy {
        let pb = (qr - amt) / (br + tok);
        (pb, (px / pb - 1.0) * 100.0)
    } else {
        let pb = (qr + amt) / (br - tok).max(1.0);
        (pb, (1.0 - px / pb) * 100.0)
    };
    let age = (q.s as f64 - l.cs as f64) as f32 as f64;
    x[0] = if q.buy { 1.0 } else { 0.0 };
    x[1] = amt as f32;
    x[2] = mv as f32;
    x[3] = qr as f32;
    x[4] = age as f32;
    x[5] = if iscr(&q.user) { 1.0 } else { 0.0 };
    x[6] = if q.buy { if ubal > 0.0 { 1.0 } else { 0.0 } } else { (tok / ubal.max(1.0)).min(1.5) as f32 };
    let hold = if ubal > 0.0 || cin > 0.0 { (q.s as f64 - ufs as f64) as f32 } else { 0.0 };
    x[7] = hold;
    x[8] = (age - hold as f64) as f32;
    x[9] = if q.buy { -1.0 } else { ((cout + amt * 0.9875) / cin.max(1e-3)) as f32 };
    x[10] = cin as f32;
    x[11] = ntr as f32;
    x[12] = w5.nb as f32; x[13] = w5.ns as f32; x[14] = w5.bs as f32; x[15] = w5.ss as f32;
    x[16] = w25.bs as f32; x[17] = w25.ss as f32; x[18] = w25.nb as f32; x[19] = w25.ns as f32;
    x[20] = (pb / px_at(p5)) as f32;
    x[21] = (pb / px_at(p25)) as f32;
    x[22] = (px / maxpx.max(px)) as f32;
    x[23] = maxq.max(qr) as f32;
    x[24] = lastbuy.map_or(9999.0, |s| (q.s - s) as f32);
    x[25] = lastdump.map_or(9999.0, |s| (q.s - s) as f32);
    x[26] = w100.ndump as f32;
    x[27] = prior.iter().rev().take_while(|r| r.s == q.s).count() as f32;
    // 28 "i", 29 "ipos": zeroed (the model was fitted without them)
    x[30] = if crseen && crmax > 0.0 { (crb / crmax) as f32 } else if crseen { 1.0 } else { -1.0 };
    x[31] = w100.nbot as f32;
    x[32] = if bot(&q.user) { 1.0 } else { 0.0 };
    x[33] = (w100.bs - w100.ss) as f32;
    x[34] = (px / px_at(0)) as f32;
    x
}

// ---- the model ------------------------------------------------------------------------------------------------------------------

struct Tree { f: Vec<u16>, t: Vec<f64>, ml: Vec<bool>, l: Vec<u32>, r: Vec<u32>, v: Vec<f64>, leaf: Vec<bool> }

/// sklearn HistGradientBoostingRegressor on numeric data: x <= threshold goes left, NaN by the node's flag; base + the leaves in tree order
pub struct Gbt { pub base: f64, trees: Vec<Tree> }
impl Gbt {
    pub fn trees(&self) -> usize { self.trees.len() }
    pub fn nodes(&self) -> usize { self.trees.iter().map(|t| t.f.len()).sum() }
    fn from_json(j: &serde_json::Value) -> Result<Gbt, String> {
        let f64_of = |v: &serde_json::Value, b: &serde_json::Value| -> Option<f64> { b.as_u64().map(f64::from_bits).or_else(|| v.as_f64()) };
        let base = f64_of(&j["base"], &j["base_bits"]).filter(|b| b.is_finite()).ok_or("no \"base\"")?;
        let ts = j["trees"].as_array().filter(|a| !a.is_empty()).ok_or("no \"trees\"")?;
        let mut trees = Vec::with_capacity(ts.len());
        for (ti, t) in ts.iter().enumerate() {
            let arr = |k: &str| t[k].as_array().ok_or_else(|| format!("tree {ti}: no \"{k}\""));
            let (f, th, ml, l, r, v, lf) = (arr("f")?, arr("t")?, arr("ml")?, arr("l")?, arr("r")?, arr("v")?, arr("leaf")?);
            let (tb, vb) = (t["tb"].as_array(), t["vb"].as_array());
            let n = f.len();
            if n == 0 || [th.len(), ml.len(), l.len(), r.len(), v.len(), lf.len()].iter().any(|x| *x != n) || tb.is_some_and(|a| a.len() != n) || vb.is_some_and(|a| a.len() != n) {
                return Err(format!("tree {ti}: its arrays differ in length"));
            }
            let mut tr = Tree { f: Vec::with_capacity(n), t: Vec::with_capacity(n), ml: Vec::with_capacity(n), l: Vec::with_capacity(n), r: Vec::with_capacity(n), v: Vec::with_capacity(n), leaf: Vec::with_capacity(n) };
            for i in 0..n {
                let leaf = lf[i].as_u64().ok_or_else(|| format!("tree {ti} node {i}: leaf"))? != 0;
                let (fi, li, ri) = (f[i].as_i64().unwrap_or(-1), l[i].as_u64().unwrap_or(0) as usize, r[i].as_u64().unwrap_or(0) as usize);
                if !leaf && (fi < 0 || fi >= NF as i64 || DROPPED.contains(&(fi as usize)) || li <= i || ri <= i || li >= n || ri >= n) { return Err(format!("tree {ti} node {i}: a bad split")); }
                let thr = f64_of(&th[i], tb.map_or(&serde_json::Value::Null, |a| &a[i])).ok_or_else(|| format!("tree {ti} node {i}: threshold"))?;
                let val = f64_of(&v[i], vb.map_or(&serde_json::Value::Null, |a| &a[i])).filter(|x| x.is_finite()).ok_or_else(|| format!("tree {ti} node {i}: value"))?;
                tr.f.push(if leaf { 0 } else { fi as u16 }); tr.t.push(thr); tr.ml.push(ml[i].as_u64().unwrap_or(0) != 0);
                tr.l.push(li as u32); tr.r.push(ri as u32); tr.v.push(val); tr.leaf.push(leaf);
            }
            trees.push(tr);
        }
        Ok(Gbt { base, trees })
    }
    /// the prediction (expected net SOL of a 0.2 SOL buy) of the f32 inputs
    pub fn predict(&self, x: &[f32; NF]) -> f64 {
        let mut s = self.base;
        for t in &self.trees {
            let mut i = 0usize;
            while !t.leaf[i] {
                let xv = x[t.f[i] as usize] as f64;
                i = (if xv.is_nan() { if t.ml[i] { t.l[i] } else { t.r[i] } } else if xv <= t.t[i] { t.l[i] } else { t.r[i] }) as usize;
            }
            s += t.v[i];
        }
        s
    }
}

/// the self test's tolerance (the file's own sklearn predictions)
pub const SELFTEST_TOL: f64 = 1e-9;

/// the model file (lr1_model_export.py)
pub struct Model { pub gbt: Gbt, pub tau_default: f64, pub meta: serde_json::Value, pub id: String, pub selftest_n: usize, pub selftest_max: f64 }
pub fn fnv8(b: &[u8]) -> String { let mut h: u64 = 0xcbf29ce484222325; for x in b { h ^= *x as u64; h = h.wrapping_mul(0x100000001b3); } format!("{:08x}", (h >> 32) as u32 ^ h as u32) }
impl Model {
    pub fn from_bytes(b: &[u8]) -> Result<Model, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["lr1_model"] != 1 { return Err("not an LR1 model file (\"lr1_model\": 1)".into()); }
        let fe = j["features"].as_array().ok_or("no \"features\"")?;
        if fe.len() != NF || fe.iter().zip(FEAT.iter()).any(|(a, b)| a.as_str() != Some(*b)) { return Err(format!("its \"features\" are not the study's {NF} inputs in order")); }
        let gbt = Gbt::from_json(&j)?;
        let st = j["selftest"].as_array().filter(|a| !a.is_empty()).ok_or("no \"selftest\"")?;
        let mut worst = 0.0f64;
        for (i, r) in st.iter().enumerate() {
            let xs = r["x"].as_array().filter(|a| a.len() == NF).ok_or_else(|| format!("selftest row {i}: not {NF} inputs"))?;
            let mut x = [0f32; NF];
            for (k, v) in xs.iter().enumerate() { x[k] = v.as_f64().map_or(f32::NAN, |f| f as f32); }
            let want = r["pb"].as_u64().map(f64::from_bits).or_else(|| r["p"].as_f64()).ok_or_else(|| format!("selftest row {i}: no \"p\""))?;
            worst = worst.max((gbt.predict(&x) - want).abs());
        }
        if !(worst <= SELFTEST_TOL) { return Err(format!("the self test FAILED: the trees differ from the file's own sklearn predictions by up to {worst:e}")); }
        let tau_default = j["tau_default_msol"].as_f64().unwrap_or(1.0);
        let id = fnv8(b);
        let meta = serde_json::json!({"id": id, "name": j["name"], "pkl_sha256": j["pkl_sha256"], "sklearn": j["sklearn"], "built_utc": j["built_utc"], "trees": gbt.trees(), "nodes": gbt.nodes(),
            "tau_default_msol": tau_default, "selftest": {"rows": st.len(), "max_diff": worst}});
        Ok(Model { gbt, tau_default, meta, id, selftest_n: st.len(), selftest_max: worst })
    }
}

/// the study's fire rule: float32(prediction) > float32(tau / 1000) (lch_check.py: `pred > t / 1000` on a float32 array)
#[inline]
pub fn model_fires(pred: f64, tau_msol: f64) -> bool { (pred as f32) > ((tau_msol / 1000.0) as f32) }

// ---- the frequent-wallet set (lr1_freq_build.py) -------------------------------------------------------------------------------

pub struct Freq { pub set: FxHashSet<Pk>, pub meta: serde_json::Value, pub id: String }
impl Freq {
    pub fn from_bytes(b: &[u8]) -> Result<Freq, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["lr1_freq"] != 1 { return Err("not an LR1 frequent-wallet file (\"lr1_freq\": 1)".into()); }
        let a = j["wallets"].as_array().ok_or("no \"wallets\"")?;
        let mut set: FxHashSet<Pk> = FxHashSet::default();
        for w in a {
            let k = w.as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| format!("{w} is not a wallet"))?;
            set.insert(k);
        }
        if set.len() != a.len() { return Err(format!("{} repeated wallet(s)", a.len() - set.len())); }
        if set.is_empty() { return Err("no wallet in it".into()); }
        let id = fnv8(b);
        let meta = serde_json::json!({"id": id, "n": set.len(), "run": j["run"], "min_trades": j["min_trades"], "rows": j["rows"], "first_slot": j["first_slot"], "last_slot": j["last_slot"],
            "built_utc": j["built_utc"]});
        Ok(Freq { set, meta, id })
    }
}

// ---- the L1 rule ---------------------------------------------------------------------------------------------------------------

/// rules.py family L: a create-slot BUY >= min_buy SOL that is the ntr_lo..ntr_hi-th trade, no sell in 25 slots (no_sell), curve <= curve_max SOL
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule { pub min_buy: f64, pub ntr_lo: u32, pub ntr_hi: u32, pub no_sell: bool, pub curve_max: f64 }
impl Rule {
    /// the frozen L1 (rules.py: chosen on the 6 training days; lch_check.py `L1`)
    pub const L1: Rule = Rule { min_buy: 2.0, ntr_lo: 5, ntr_hi: 12, no_sell: true, curve_max: 45.0 };
    /// None: passes; Some(the first condition that fails). Compared in float32 as the study's inputs
    pub fn check(&self, x: &[f32; NF]) -> Option<&'static str> {
        if x[0] != 1.0 { return Some("rule_not_buy"); }
        if x[4] != 0.0 { return Some("rule_age"); }
        if x[1] < self.min_buy as f32 { return Some("rule_min_buy"); }
        if x[11] < self.ntr_lo as f32 || x[11] > self.ntr_hi as f32 { return Some("rule_ntr"); }
        if self.no_sell && x[19] != 0.0 { return Some("rule_sold"); }
        if x[3] > self.curve_max as f32 { return Some("rule_curve"); }
        None
    }
}

// ---- the per-token book (create slot only) ---------------------------------------------------------------------------------------

/// a followed token: its launch, its create-slot rows in key order, why it is no longer followed, the arm took it
#[derive(Clone, Debug)]
pub struct Tok { pub l: Launch, pub rows: Vec<Row>, pub dead: Option<&'static str>, pub taken: bool, pub paper: bool, pub triggers: u32 }

/// a trigger: the token, its row, the 35 inputs, the token's rows before it, the arm already took the token (a would-fire / a send) /
/// already has a paper position, the trigger's number on the token
#[derive(Clone, Debug)]
pub struct Trig { pub mint: Pk, pub row: Row, pub x: [f32; NF], pub prior: usize, pub taken: bool, pub paper: bool, pub launch: Launch, pub nth: u32,
    /// the trade's own chain values (lamports, raw tokens, the reserves after it)
    pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64,
    /// dip71: a "mid" family trigger's facts (None: the create family)
    pub mid: Option<MidTrig> }

// ---- dip71 the "mid" trigger family (owner 8 Dec 2026 ~7 PM PKT; ~/sniper-studies/sniper-validate-mom-1208/FINDINGS.md 9) -----------
// "lr1_family": "create" (dip62s: a token's CREATE slot, the model / the L1 rule) | "mid": a token's later life, only to MEASURE where a
// reactive buy lands behind a mid-life trigger (the probe; no model). The book keeps LIGHT state for every non-Mayhem SOL-curve token this
// feed saw created (create slot, creator / create signer, the last trigger slot, this slot's buys so far; pruned 6 h after its create or
// once its curve reached 100 vSOL) and returns a trigger for an executed BUY >= min_buy SOL at age >= 3 slots by neither the creator nor
// the create signer (nor ours), the curve after it < 80 vSOL, at most one per token per 70 slots, sampled at `rate` (a deterministic hash
// of mint / slot / tx / event) under an hourly cap (feed time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family { Create, Mid }
impl Family {
    pub fn s(self) -> &'static str { match self { Family::Create => "create", Family::Mid => "mid" } }
    pub fn parse(s: &str) -> Option<Family> { match s { "create" => Some(Family::Create), "mid" => Some(Family::Mid), _ => None } }
}
/// the mid family's settings: the trigger buy (lamports), the sample rate (0..1), the hourly cap
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidCfg { pub min_buy: u64, pub rate: f64, pub max_per_hour: u32 }
impl Default for MidCfg { fn default() -> MidCfg { MidCfg { min_buy: 1_000_000_000, rate: 0.3, max_per_hour: 60 } } }
pub const MID_MIN_AGE: u64 = 3;
pub const MID_MAX_VSOL: u64 = 80_000_000_000;
pub const MID_GAP: u64 = 70;
/// 6 h at the measured 212 ms slot (the detector's idle horizon)
pub const MID_KEEP_SLOTS: u64 = 6 * 3600 * 1000 / 212;
/// a curve at or above this (vSOL lamports) is graduating / gone: no longer followed
pub const MID_DONE_VSOL: u64 = 100_000_000_000;
/// a followed token (light state)
#[derive(Clone, Debug)]
pub struct MidTok { pub cs: u64, pub creator: Pk, pub signer: Pk, pub last: Option<u64>, pub dead: bool, pub slot: u64, pub slot_buys: u32, pub slot_buy_sol: u64, pub n: u32 }
/// a mid trigger's facts: its age, this slot's buys so far (the trigger included) and their SOL, the sample draw, the hour's count;
/// dip72: the buyer's wallet-table score (None: no wallet table in force)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidTrig { pub age: u64, pub slot_buys: u32, pub slot_buy_sol: u64, pub u: f64, pub hour_n: u32, pub wscore: Option<f32> }
impl MidTrig {
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"age": self.age, "slot_buys": self.slot_buys, "slot_buy_sol": self.slot_buy_sol as f64 / 1e9, "u": (self.u * 1e6).round() / 1e6, "hour_n": self.hour_n});
        // dip72: only with a wallet table in force (dip71's record otherwise)
        if let Some(w) = self.wscore { j["w_score"] = f32j(w); }
        j
    }
}
/// a short f32 (its shortest text), null when not finite
pub fn f32j(v: f32) -> serde_json::Value { if v.is_finite() { v.to_string().parse::<f64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null) } else { serde_json::Value::Null } }

// ---- dip72 the mid family's WALLET TABLE and its other settings (owner 9 Dec 2026 ~8 PM PKT: the Phase-2 landing probe "on the rules of
// the strategy" LWR3, ~/sniper-studies/sniper-launchwatch-1208; builder ~/sniper-studies/sniper-dip72-probe) ---------------------------
// "lr1_mid_wallets": FILE   a mid trigger also needs its BUYER in this table (and its score >= "lr1_mid_min_score" when that key is set);
//                           the table in force is the last good file (a bad file keeps the old one); the key set and no table loaded yet
//                           = no mid trigger at all (fail closed). Absent: no wallet filter (dip71).
// "lr1_mid_max_vsol": SOL   the curve after the trigger < this (absent 80 = dip71's MID_MAX_VSOL)
// "lr1_mid_gap_slots": N    one trigger per token per N slots (absent 70 = dip71's MID_GAP); counted between triggers that passed the table
/// the mid family's dip72 settings (Default = dip71: no table, vSOL < 80, one per token per 70 slots)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidExt { pub wallets: bool, pub min_score: Option<f64>, pub max_vsol: u64, pub gap: u64 }
impl Default for MidExt { fn default() -> MidExt { MidExt { wallets: false, min_score: None, max_vsol: MID_MAX_VSOL, gap: MID_GAP } } }
/// the wallet table file ({"lr1_mid_wallets": 1, "wallets": {"<base58>": score, ...}, "meta": {...}}): wallet -> score (f32)
#[derive(Debug)]
pub struct MidWallets { pub map: FxHashMap<Pk, f32>, pub meta: serde_json::Value, pub id: String }
impl MidWallets {
    pub fn from_bytes(b: &[u8]) -> Result<MidWallets, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["lr1_mid_wallets"] != 1 { return Err("not an LR1 mid wallet table (\"lr1_mid_wallets\": 1)".into()); }
        let w = j["wallets"].as_object().ok_or("no \"wallets\" object")?;
        if w.is_empty() { return Err("no wallet in it".into()); }
        let mut map: FxHashMap<Pk, f32> = FxHashMap::default();
        map.reserve(w.len());
        for (k, v) in w {
            let pk = bs58::decode(k).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| format!("{k} is not a wallet"))?;
            let s = v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("{k}: {v} is not a finite score"))?;
            if map.insert(pk, s as f32).is_some() { return Err(format!("{k} twice")); }
        }
        let id = fnv8(b);
        let meta = serde_json::json!({"id": id, "n": map.len(), "meta": j["meta"]});
        Ok(MidWallets { map, meta, id })
    }
    pub fn len(&self) -> usize { self.map.len() }
    pub fn is_empty(&self) -> bool { self.map.is_empty() }
}
/// dip72: the wallet filter's counts (an eligible buy: no table yet / buyer not listed / listed below the score / listed and passed)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MidWStats { pub no_table: u64, pub not_listed: u64, pub below: u64, pub listed: u64 }
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MidStats { pub creates: u64, pub trades: u64, pub eligible: u64, pub spaced: u64, pub sampled_out: u64, pub capped: u64, pub triggers: u64, pub done: u64 }
/// the sample's draw in [0, 1): FNV-1a of mint, slot, tx index, event index
pub fn mid_draw(mint: &Pk, s: u64, i: u32, j: u32) -> f64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in mint.iter().chain(s.to_le_bytes().iter()).chain(i.to_le_bytes().iter()).chain(j.to_le_bytes().iter()) { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    (h >> 11) as f64 / (1u64 << 53) as f64
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BookStats { pub creates: u64, pub mayhem: u64, pub rows: u64, pub late_rows: u64, pub not_cp: u64, pub fake: u64, pub triggers: u64, pub ours: u64 }

/// every non-Mayhem token this feed saw created, followed for its create slot only (pruned two slots later)
#[derive(Default)]
pub struct Book { pub toks: FxHashMap<Pk, Tok>, pub ours: FxHashSet<Pk>, pub st: BookStats,
    /// dip71: the family in force; the mid family's tokens, settings, counts and its hourly count (hour bucket of the feed time, count)
    pub fam: Option<Family>, pub mid: FxHashMap<Pk, MidTok>, pub mcfg: MidCfg, pub mst: MidStats, pub hour: (u64, u32),
    /// dip72: the mid family's wallet filter / vSOL ceiling / gap, the wallet table in force, the filter's counts
    pub mx: MidExt, pub wal: Option<std::sync::Arc<MidWallets>>, pub wst: MidWStats }
impl Book {
    /// dip71: the mid family is in force
    #[inline]
    pub fn is_mid(&self) -> bool { self.fam == Some(Family::Mid) }
    /// dip71: the family / the mid settings (a family change empties the book: the other family's tokens are not followed)
    /// dip72: the mid family's wallet filter / vSOL ceiling / gap (the table itself: `wal`, set by its loader)
    pub fn set_mid_ext(&mut self, x: MidExt) { self.mx = x; if !x.wallets { self.wal = None; } }
    pub fn set_family(&mut self, f: Family, cfg: MidCfg) {
        let want = (f == Family::Mid).then_some(Family::Mid);
        if want != self.fam { self.toks.clear(); self.mid.clear(); self.hour = (0, 0); }
        self.fam = want;
        self.mcfg = cfg;
    }
    /// dip71: one executed trade of the MID family (feed order; `t_rx` = its feed time for the hourly cap): Some(trigger) per the rule above
    #[allow(clippy::too_many_arguments)]
    pub fn trade_mid(&mut self, mint: &Pk, s: u64, i: u32, j: u32, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64, t_rx: u64) -> Option<Trig> {
        let t = self.mid.get_mut(mint)?;
        if t.dead || vsol == 0 { return None; }
        if vsol >= MID_DONE_VSOL { t.dead = true; self.mst.done += 1; return None; }
        self.mst.trades += 1;
        if t.slot != s { t.slot = s; t.slot_buys = 0; t.slot_buy_sol = 0; }
        if buy { t.slot_buys += 1; t.slot_buy_sol += sol; }
        if !buy || sol < self.mcfg.min_buy || self.ours.contains(&user) { return None; }
        let age = s.saturating_sub(t.cs);
        // dip72: the vSOL ceiling and the gap are keys (their defaults = dip71's MID_MAX_VSOL / MID_GAP)
        if age < MID_MIN_AGE || user == t.creator || user == t.signer || vsol >= self.mx.max_vsol { return None; }
        self.mst.eligible += 1;
        // dip72: the wallet table (before the gap: the gap counts between triggers that passed it, as the strategy's one position per token)
        let mut wscore = None;
        if self.mx.wallets {
            let Some(w) = self.wal.as_ref() else { self.wst.no_table += 1; return None };
            match w.map.get(&user) {
                None => { self.wst.not_listed += 1; return None; }
                Some(&sc) if self.mx.min_score.is_some_and(|m| (sc as f64) < m) => { self.wst.below += 1; return None; }
                Some(&sc) => { self.wst.listed += 1; wscore = Some(sc); }
            }
        }
        if t.last.is_some_and(|l| s < l + self.mx.gap) { self.mst.spaced += 1; return None; }
        let u = mid_draw(mint, s, i, j);
        if u >= self.mcfg.rate { self.mst.sampled_out += 1; return None; }
        let hb = t_rx / 3_600_000_000_000;
        if self.hour.0 != hb { self.hour = (hb, 0); }
        if self.hour.1 >= self.mcfg.max_per_hour { self.mst.capped += 1; return None; }
        self.hour.1 += 1;
        t.last = Some(s);
        t.n += 1;
        self.mst.triggers += 1;
        let r = Row::raw(s, i, j, user, buy, false, sol, tok, vsol, vtok);
        let mt = MidTrig { age, slot_buys: t.slot_buys, slot_buy_sol: t.slot_buy_sol, u, hour_n: self.hour.1, wscore };
        Some(Trig { mint: *mint, row: r, x: [0.0; NF], prior: 0, taken: false, paper: true, launch: Launch { cs: t.cs, creator: t.creator, signer: t.signer }, nth: t.n, sol, tok, vsol, vtok,
            mid: Some(mt) })
    }
    /// `ours`: the engine's wallet (the study's three are added)
    pub fn new(ours: &[Pk]) -> Book {
        let mut o: FxHashSet<Pk> = ours.iter().copied().collect();
        for s in STUDY_OURS { if let Ok(v) = bs58::decode(s).into_vec() { if let Ok(k) = <[u8; 32]>::try_from(v) { o.insert(k); } } }
        Book { toks: FxHashMap::default(), ours: o, st: BookStats::default(), ..Default::default() }
    }
    /// a pump create (a Mayhem launch is not followed)
    pub fn create(&mut self, mint: Pk, slot: u64, creator: Pk, signer: Pk, mayhem: bool) {
        if mayhem { self.st.mayhem += 1; return; }
        // dip71: the mid family follows the token's later life (light state); the create family is dip62s's
        if self.is_mid() {
            if !self.mid.contains_key(&mint) { self.mst.creates += 1; self.mid.insert(mint, MidTok { cs: slot, creator, signer, last: None, dead: false, slot: 0, slot_buys: 0, slot_buy_sol: 0, n: 0 }); }
            return;
        }
        if self.toks.contains_key(&mint) { return; }
        self.st.creates += 1;
        self.toks.insert(mint, Tok { l: Launch { cs: slot, creator, signer }, rows: Vec::new(), dead: None, taken: false, paper: false, triggers: 0 });
    }
    /// one executed trade (feed order): Some(trigger) when it is an LR1 event (module header). Its inputs use only the rows before it
    #[allow(clippy::too_many_arguments)]
    pub fn trade(&mut self, mint: &Pk, s: u64, i: u32, j: u32, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64, bot: &dyn Fn(&Pk) -> bool) -> Option<Trig> {
        let t = self.toks.get_mut(mint)?;
        if t.dead.is_some() { return None; }
        // prep_c.py: a curve row with no virtual SOL reserve is not on the tape
        if vsol == 0 { return None; }
        // the create slot only (a token's later rows are no LR1 trigger)
        if s != t.l.cs { return None; }
        self.st.rows += 1;
        // prep_c.py `fake`
        if buy && sol as i64 > FAKE_SOL && (vsol as i64 - sol as i64) < FAKE_X { t.dead = Some("fake"); self.st.fake += 1; return None; }
        let ours = self.ours.contains(&user);
        if ours { self.st.ours += 1; }
        let r = Row::raw(s, i, j, user, buy, ours, sol, tok, vsol, vtok);
        let p = t.rows.partition_point(|x| x.key() <= r.key());
        if p < t.rows.len() { self.st.late_rows += 1; }
        t.rows.insert(p, r);
        // evmap.mayhem_rows: consecutive curve rows keep the constant product (both neighbours of an out-of-order row)
        let k = |x: &Row| x.qr as f64 * x.br as f64;
        let bad = |a: &Row, b: &Row| ((k(b) / k(a)) - 1.0).abs() > CP_TOL;
        if (p > 0 && bad(&t.rows[p - 1], &t.rows[p])) || (p + 1 < t.rows.len() && bad(&t.rows[p], &t.rows[p + 1])) { t.dead = Some("not_cp"); self.st.not_cp += 1; return None; }
        if !is_event(&r) { return None; }
        let x = features(&t.rows[..p], &r, &t.l, bot);
        t.triggers += 1;
        self.st.triggers += 1;
        Some(Trig { mint: *mint, row: r, x, prior: p, taken: t.taken, paper: t.paper, launch: t.l, nth: t.triggers, sol, tok, vsol, vtok, mid: None })
    }
    /// the arm took the token (one LR1 buy per token)
    pub fn take(&mut self, mint: &Pk) { if let Some(t) = self.toks.get_mut(mint) { t.taken = true; } }
    /// the token has its paper position (one per token: the study's per-token gap)
    pub fn paper_take(&mut self, mint: &Pk) { if let Some(t) = self.toks.get_mut(mint) { t.paper = true; } }
    pub fn clear(&mut self) { self.toks.clear(); self.mid.clear(); }
    /// tokens whose create slot is more than 2 slots behind the feed; dip71: mid tokens 6 h after their create or once gone
    pub fn prune(&mut self, slot_now: u64) {
        self.toks.retain(|_, t| t.l.cs + 2 >= slot_now);
        if !self.mid.is_empty() { self.mid.retain(|_, t| !t.dead && t.cs + MID_KEEP_SLOTS >= slot_now); }
    }
    pub fn len(&self) -> usize { self.toks.len() + self.mid.len() }
    pub fn is_empty(&self) -> bool { self.toks.is_empty() && self.mid.is_empty() }
}

// ---- the paper (hl.py) ----------------------------------------------------------------------------------------------------------

/// the landing rows (ev.py ROWS: name, slots after the trigger's (0 = same slot, spill-aware), tx positions)
pub const ROWS: [(&str, u64, u64); 10] = [("D25", 0, 25), ("D75", 0, 75), ("D150", 0, 150), ("D20", 0, 20), ("D100", 0, 100), ("D110", 0, 110), ("D190", 0, 190), ("D350", 0, 350), ("N35", 1, 35), ("N50", 1, 50)];
/// the row groups (hl.py ROWDEF): S10, S30, M0 (the MEASURED r121 reactive mix, equal weights), S60, N50
pub const GROUPS: [(&str, &[usize]); 5] = [("S10", &[0]), ("S30", &[1]), ("M0", &[3, 4, 5, 6, 7]), ("S60", &[2]), ("N50", &[9])];
/// stresses (hl.py STRESS): (hair, replace, fill factor)
pub const STRESS: [(&str, f64, bool, f64); 3] = [("plain", 1.0, false, 1.0), ("fol8", 0.8, false, 1.0), ("strict", 0.8, true, 0.74)];

/// hl.py `trade`: net SOL of `size` bought at (x, y) and sold at (xe, ye), followers keep `hair` of the rise, `rep` our buy replaces later buying
#[allow(clippy::too_many_arguments)]
pub fn trade_net(x: f64, y: f64, xe: f64, ye: f64, size: f64, hair: f64, rep: bool, cfix: f64) -> f64 {
    let dx = size / (1.0 + FEE);
    let q = y * dx / (x + dx);
    let (p0, p1) = (x / y, xe / ye);
    let keep = if rep { let v = (xe - x).max(1e-9); (1.0 - dx / v).clamp(0.0, 1.0) } else { 1.0 };
    let p1n = if p1 > p0 { p0 * (1.0 + hair * keep * (p1 / p0 - 1.0)) } else { p1 };
    let xe2 = p1n * ye;
    let rec = (xe2 + dx) * q / ye * (1.0 - FEE);
    rec - size - cfix
}

/// one paper row of the tape after the trigger: key, the counterfactual curve (our rows taken out, ev.py)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PRow { pub s: u64, pub i: u32, pub j: u32, pub qr: f32, pub br: f32 }
impl PRow { fn key(&self) -> u64 { (self.s << KS) | self.i as u64 } }

/// an open paper position: the trigger's tape from its row on
#[derive(Clone, Debug)]
pub struct PaperPos { pub id: u64, pub mint: Pk, pub s: u64, pub i: u32, pub j: u32, pub pk: f64, pub size: f64, pub guard: f64, pub exit: u64, pub rows: Vec<PRow>, cum: f64, pub tag: serde_json::Value }

/// one finished paper result: per landing row (fill, landing slot / position, spilled, net plain / fol8 / strict), per group the
/// expected net (SOL) under plain / fol8 / strict / cal and the fill probability (strict's)
#[derive(Clone, Debug)]
pub struct PaperOut { pub id: u64, pub mint: Pk, pub rec: serde_json::Value, pub m0: [f64; 4], pub m0_fill: f64, pub tag: serde_json::Value }

#[derive(Default)]
pub struct Paper { pub open: Vec<PaperPos>, maxi: BTreeMap<u64, u64>, by_mint: FxHashMap<Pk, u32> }
impl Paper {
    /// a paper position at the trigger `t` (its own row first)
    pub fn open(&mut self, id: u64, t: &Trig, size: f64, guard: f64, exit: u64, tag: serde_json::Value) {
        let r = &t.row;
        let pk = ((r.qr as f64 / r.br as f64) as f32) as f64;
        self.open.push(PaperPos { id, mint: t.mint, s: r.s, i: r.i, j: r.j, pk, size, guard, exit: exit.max(1), rows: vec![PRow { s: r.s, i: r.i, j: r.j, qr: r.qr, br: r.br }], cum: 0.0, tag });
        *self.by_mint.entry(t.mint).or_default() += 1;
        self.note_idx(r.s, r.i as u64);
    }
    pub fn is_empty(&self) -> bool { self.open.is_empty() }
    pub fn clear(&mut self) { self.open.clear(); self.by_mint.clear(); self.maxi.clear(); }
    /// any executed tx's slot and index (the slot's last pump tx index for the spill rule; kept for the last few slots)
    pub fn note_idx(&mut self, s: u64, i: u64) {
        let e = self.maxi.entry(s).or_insert(0);
        if i > *e { *e = i; }
    }
    /// a trade of the token after the trigger (every row; ours are taken out of the curve as ev.py's counterfactual)
    #[allow(clippy::too_many_arguments)]
    pub fn trade(&mut self, mint: &Pk, s: u64, i: u32, j: u32, buy: bool, ours: bool, sol: u64, vsol: u64, vtok: u64) {
        if self.open.is_empty() || !self.by_mint.contains_key(mint) || vsol == 0 { return; }
        for p in self.open.iter_mut().filter(|p| p.mint == *mint) {
            if (s, i, j) <= (p.s, p.i, p.j) { continue; }
            if ours { p.cum += if buy { 1.0 } else { -1.0 } * ((sol as f64 / 1e9) as f32) as f64; }
            let (mut qr, mut br) = (((vsol as f64 / 1e9) as f32) as f64, ((vtok as f64 / 1e6) as f32) as f64);
            if p.cum != 0.0 { qr -= p.cum; br = K0 / qr; }
            let row = PRow { s, i, j, qr: qr as f32, br: br as f32 };
            let at = p.rows.partition_point(|x| (x.s, x.i, x.j) <= (s, i, j));
            p.rows.insert(at, row);
        }
    }
    /// the positions whose last needed slot is `margin` slots behind the feed -> their results
    pub fn due(&mut self, slot_now: u64, margin: u64) -> Vec<PaperOut> {
        let mut out = Vec::new();
        let mut k = 0;
        while k < self.open.len() {
            let p = &self.open[k];
            if slot_now >= p.s + 1 + p.exit + margin {
                let p = self.open.swap_remove(k);
                if let Some(n) = self.by_mint.get_mut(&p.mint) { *n -= 1; if *n == 0 { self.by_mint.remove(&p.mint); } }
                out.push(self.price(&p));
            } else { k += 1; }
        }
        let lo = self.open.iter().map(|p| p.s).min().unwrap_or(u64::MAX).min(slot_now.saturating_sub(4));
        if self.maxi.first_key_value().is_some_and(|(k, _)| *k < lo) { self.maxi = self.maxi.split_off(&lo); }
        out
    }
    fn mi(&self, s: u64) -> u64 { self.maxi.get(&s).copied().unwrap_or(0) }
    /// ev.py `locate`: the last row with key <= target (never before the trigger's own row)
    fn locate(rows: &[PRow], from: usize, target: u64) -> usize {
        let n = rows[from..].partition_point(|r| r.key() <= target);
        if n == 0 { from } else { from + n - 1 }
    }
    /// ev.py `labels` + hl.py `price` for one position
    pub fn price(&self, p: &PaperPos) -> PaperOut {
        let (sk, ik) = (p.s, p.i as u64);
        let mk = self.mi(sk).max(ik);
        let mut per: Vec<serde_json::Value> = Vec::with_capacity(ROWS.len());
        // per landing row: (fill ok, net per stress)
        let mut lr: Vec<(bool, [f64; 3])> = Vec::with_capacity(ROWS.len());
        for (name, so, pos) in ROWS {
            let (es, ep, spill) = if so == 0 {
                let q = ik + pos;
                if (q as f64) <= SPILLC * mk as f64 { (sk, q, false) } else { (sk + 1, q.saturating_sub(mk).max(5), true) }
            } else { (sk + so, pos, true) };
            let a = Self::locate(&p.rows, 0, (es << KS) + ep.min(4095));
            let (x, y) = (p.rows[a].qr as f64, p.rows[a].br as f64);
            let xs = es + p.exit;
            let b = Self::locate(&p.rows, a, (xs << KS) + ep.min(4095));
            let (xe, ye) = (p.rows[b].qr as f64, p.rows[b].br as f64);
            let ok = (x / y) <= p.guard * p.pk;
            let mut nets = [0f64; 3];
            for (k, (_, hair, rep, _)) in STRESS.iter().enumerate() { nets[k] = trade_net(x, y, xe, ye, p.size, *hair, *rep, CFIX); }
            lr.push((ok, nets));
            per.push(serde_json::json!({"row": name, "land": [es, ep], "spill": spill, "fill": ok, "exit": [xs, ep], "p_land": x / y, "p_exit": xe / ye,
                "net": {"plain": r6(nets[0]), "fol8": r6(nets[1]), "strict": r6(nets[2])}}));
        }
        let mut groups = serde_json::Map::new();
        let mut m0 = [0f64; 4];
        let mut m0_fill = 0.0;
        for (g, idx) in GROUPS {
            let mut v = [0f64; 4];
            let mut fp = [0f64; 3];
            for &l in idx {
                let (ok, nets) = lr[l];
                for (k, (_, _, _, ff)) in STRESS.iter().enumerate() {
                    v[k] += (if ok { ff * nets[k] - (1.0 - ff) * REJ } else { -REJ }) / idx.len() as f64;
                    fp[k] += (if ok { *ff } else { 0.0 }) / idx.len() as f64;
                }
            }
            v[3] = v[2] - fp[2] * HC * p.size / 0.2;
            if g == "M0" { m0 = v; m0_fill = fp[2]; }
            groups.insert(g.to_string(), serde_json::json!({"plain": r6(v[0]), "fol8": r6(v[1]), "strict": r6(v[2]), "cal": r6(v[3]), "fill": r4(fp[0]), "fill_strict": r4(fp[2])}));
        }
        let rec = serde_json::json!({"slot": p.s, "idx": p.i, "pk": p.pk, "size": p.size, "guard": p.guard, "exit_slots": p.exit, "slot_last_idx": mk, "rows_seen": p.rows.len(),
            "groups": groups, "rows": per});
        PaperOut { id: p.id, mint: p.mint, rec, m0, m0_fill, tag: p.tag.clone() }
    }
}

fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }

#[cfg(test)]
mod tests_mid {
    use super::*;
    const M: Pk = [0x11; 32];
    const C: Pk = [0xC1; 32];
    const S: Pk = [0xC2; 32];
    fn book(rate: f64, cap: u32) -> Book {
        let mut b = Book::new(&[[0x5A; 32]]);
        b.set_family(Family::Mid, MidCfg { min_buy: 1_000_000_000, rate, max_per_hour: cap });
        b.create(M, 1000, C, S, false);
        b
    }
    const H: u64 = 3_600_000_000_000;
    fn buy(b: &mut Book, m: &Pk, s: u64, i: u32, user: Pk, sol: u64, vsol: u64, t: u64) -> Option<Trig> { b.trade_mid(m, s, i, 0, user, true, sol, 1_000, vsol, 800_000_000_000_000, t) }
    #[test]
    fn mid_book_rules() {
        let u = [0x77; 32];
        let mut b = book(1.0, 60);
        // age < 3 slots, the creator / create signer, a buy under 1 SOL, a sell, ours, vSOL >= 80: no trigger
        assert!(buy(&mut b, &M, 1002, 5, u, 2_000_000_000, 40_000_000_000, H).is_none(), "age 2");
        assert!(buy(&mut b, &M, 1003, 5, C, 2_000_000_000, 40_000_000_000, H).is_none() && buy(&mut b, &M, 1003, 6, S, 2_000_000_000, 40_000_000_000, H).is_none(), "creator / signer");
        assert!(buy(&mut b, &M, 1003, 7, u, 999_999_999, 40_000_000_000, H).is_none(), "under 1 SOL");
        assert!(b.trade_mid(&M, 1003, 8, 0, u, false, 2_000_000_000, 1, 40_000_000_000, 1, H).is_none(), "a sell");
        assert!(buy(&mut b, &M, 1003, 9, [0x5A; 32], 2_000_000_000, 40_000_000_000, H).is_none(), "ours");
        assert!(buy(&mut b, &M, 1003, 10, u, 2_000_000_000, 80_000_000_000, H).is_none(), "vSOL 80");
        // the trigger: its age, this slot's buys so far (the creator's, the signer's, the small one, ours, the vSOL-80 one and itself)
        let t = buy(&mut b, &M, 1003, 11, u, 2_000_000_000, 40_000_000_000, H).expect("a mid trigger");
        let mt = t.mid.unwrap();
        assert_eq!((mt.age, mt.slot_buys, t.nth, t.launch.cs, t.x, t.paper, t.taken), (3, 6, 1, 1000, [0.0; NF], true, false));
        // one per token per 70 slots
        assert!(buy(&mut b, &M, 1072, 1, u, 2_000_000_000, 40_000_000_000, H).is_none(), "69 slots later");
        assert!(buy(&mut b, &M, 1073, 1, u, 2_000_000_000, 40_000_000_000, H).is_some(), "70 slots later");
        assert_eq!((b.mst.eligible, b.mst.spaced, b.mst.triggers), (3, 1, 2));
        // a token not created on the feed / Mayhem: not followed
        assert!(buy(&mut b, &[0x12; 32], 2000, 1, u, 2_000_000_000, 40_000_000_000, H).is_none());
        b.create([0x13; 32], 1000, C, S, true);
        assert!(buy(&mut b, &[0x13; 32], 2000, 1, u, 2_000_000_000, 40_000_000_000, H).is_none(), "Mayhem");
        // a curve at 100 vSOL: gone; pruned 6 h after its create
        assert!(buy(&mut b, &M, 1200, 1, u, 2_000_000_000, 100_000_000_000, H).is_none() && b.mid[&M].dead);
        b.create([0x14; 32], 5000, C, S, false);
        b.prune(5000 + MID_KEEP_SLOTS);
        assert!(b.mid.contains_key(&[0x14; 32]) && !b.mid.contains_key(&M));
        b.prune(5001 + MID_KEEP_SLOTS);
        assert!(b.mid.is_empty());
    }
    #[test]
    fn mid_rate_and_hourly_cap() {
        let u = [0x77; 32];
        // rate 0: nothing; rate 1: everything eligible
        let mut b = book(0.0, 60);
        for k in 0..20u64 { assert!(buy(&mut b, &M, 1003 + 70 * k, 1, u, 2_000_000_000, 40_000_000_000, H).is_none()); }
        assert_eq!(b.mst.sampled_out, 20);
        // rate 0.3: about 30% of many tokens' draws (deterministic)
        let mut b = book(0.3, 100_000);
        let mut n = 0;
        for k in 0..2000u32 { let m = { let mut x = [0u8; 32]; x[..4].copy_from_slice(&k.to_le_bytes()); x }; b.create(m, 1000, C, S, false); if buy(&mut b, &m, 1010, 1, u, 2_000_000_000, 40_000_000_000, H).is_some() { n += 1; } }
        assert!((500..700).contains(&n), "{n} of 2000 at rate 0.3");
        assert_eq!(n as u64 + b.mst.sampled_out, 2000);
        // the hourly cap: 3 per hour of feed time, a new hour resets it
        let mut b = book(1.0, 3);
        for k in 0..5u32 { let m = [0x40 + k as u8; 32]; b.create(m, 1000, C, S, false); let _ = buy(&mut b, &m, 1010, 1, u, 2_000_000_000, 40_000_000_000, H + k as u64); }
        assert_eq!((b.mst.triggers, b.mst.capped), (3, 2));
        let m = [0x60; 32]; b.create(m, 1000, C, S, false);
        assert!(buy(&mut b, &m, 1010, 1, u, 2_000_000_000, 40_000_000_000, 2 * H).is_some(), "the next hour");
        // the family switch empties the book; the create family is dip62s's (no mid token)
        b.set_family(Family::Create, MidCfg::default());
        assert!(b.mid.is_empty() && !b.is_mid());
        b.create([0x61; 32], 1000, C, S, false);
        assert!(b.mid.is_empty() && b.toks.contains_key(&[0x61; 32]));
        assert_eq!(mid_draw(&M, 1, 2, 3), mid_draw(&M, 1, 2, 3));
    }
}

#[cfg(test)]
mod tests_mid72 {
    use super::*;
    const M: Pk = [0x11; 32];
    const C: Pk = [0xC1; 32];
    const S: Pk = [0xC2; 32];
    const H: u64 = 3_600_000_000_000;
    fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
    fn book(x: MidExt) -> Book {
        let mut b = Book::new(&[[0x5A; 32]]);
        b.set_family(Family::Mid, MidCfg { min_buy: 100_000_000, rate: 1.0, max_per_hour: 100_000 });
        b.set_mid_ext(x);
        b.create(M, 1000, C, S, false);
        b
    }
    fn buy(b: &mut Book, s: u64, i: u32, user: Pk, sol: u64, vsol: u64) -> Option<Trig> { b.trade_mid(&M, s, i, 0, user, true, sol, 1_000, vsol, 800_000_000_000_000, H) }
    fn table(ws: &[(Pk, f64)]) -> std::sync::Arc<MidWallets> {
        let o: serde_json::Map<String, serde_json::Value> = ws.iter().map(|(k, v)| (b58(k), serde_json::json!(v))).collect();
        std::sync::Arc::new(MidWallets::from_bytes(serde_json::json!({"lr1_mid_wallets": 1, "wallets": o, "meta": {"days": 2}}).to_string().as_bytes()).unwrap())
    }
    /// absent (MidExt::default) = dip71: vSOL < 80, one per token per 70 slots, no table
    #[test]
    fn mid72_default_is_dip71() {
        let d = MidExt::default();
        assert_eq!((d.wallets, d.min_score, d.max_vsol, d.gap), (false, None, MID_MAX_VSOL, MID_GAP));
        let u = [0x77; 32];
        let mut b = book(d);
        assert!(buy(&mut b, 1003, 1, u, 200_000_000, 80_000_000_000).is_none(), "vSOL 80");
        let t = buy(&mut b, 1003, 2, u, 200_000_000, 79_999_999_999).expect("a trigger");
        assert_eq!(t.mid.unwrap().wscore, None);
        assert!(t.mid.unwrap().json().get("w_score").is_none(), "dip71's record");
        assert!(buy(&mut b, 1072, 1, u, 200_000_000, 40_000_000_000).is_none() && buy(&mut b, 1073, 1, u, 200_000_000, 40_000_000_000).is_some());
        assert_eq!(b.wst, MidWStats::default());
    }
    /// the table: in / out / below the score / no table yet (fail closed); the gap counts only listed triggers; the vSOL ceiling / gap keys
    #[test]
    fn mid72_wallet_filter() {
        let (a, bw, c) = ([0xA1; 32], [0xB1; 32], [0xD1; 32]);
        let mut b = book(MidExt { wallets: true, min_score: Some(0.5), max_vsol: 82_000_000_000, gap: 3 });
        // the key set and no table loaded: nothing (fail closed)
        assert!(buy(&mut b, 1003, 1, a, 200_000_000, 40_000_000_000).is_none());
        assert_eq!(b.wst.no_table, 1);
        b.wal = Some(table(&[(a, 0.9), (bw, 0.2)]));
        // not listed / below the score / listed
        assert!(buy(&mut b, 1004, 1, c, 200_000_000, 40_000_000_000).is_none());
        assert!(buy(&mut b, 1004, 2, bw, 200_000_000, 40_000_000_000).is_none());
        let t = buy(&mut b, 1004, 3, a, 200_000_000, 81_000_000_000).expect("listed, score 0.9 >= 0.5, vSOL 81 < 82");
        assert_eq!(t.mid.unwrap().wscore, Some(0.9));
        assert_eq!(t.mid.unwrap().json()["w_score"].as_f64(), Some(0.9));
        assert_eq!((b.wst.not_listed, b.wst.below, b.wst.listed), (1, 1, 1));
        // vSOL 82: refused; the gap of 3 slots (the strategy's one position per token per 3 slots)
        assert!(buy(&mut b, 1010, 1, a, 200_000_000, 82_000_000_000).is_none());
        assert!(buy(&mut b, 1006, 1, a, 200_000_000, 40_000_000_000).is_none(), "2 slots later");
        assert!(buy(&mut b, 1007, 1, a, 200_000_000, 40_000_000_000).is_some(), "3 slots later");
        // an unlisted buy does not move the gap: the listed one right after it fires
        assert!(buy(&mut b, 1010, 1, c, 200_000_000, 40_000_000_000).is_none());
        assert!(buy(&mut b, 1010, 2, a, 200_000_000, 40_000_000_000).is_some());
        // no min score: every listed wallet passes
        b.set_mid_ext(MidExt { wallets: true, min_score: None, max_vsol: 82_000_000_000, gap: 3 });
        assert!(b.wal.is_some(), "the table stays while the key is set");
        assert!(buy(&mut b, 1013, 1, bw, 200_000_000, 40_000_000_000).is_some());
        // the key gone: no table, no filter (dip71)
        b.set_mid_ext(MidExt::default());
        assert!(b.wal.is_none());
        assert!(buy(&mut b, 1100, 1, c, 200_000_000, 40_000_000_000).is_some());
    }
    /// the file: refusals (whole file), its id and meta
    #[test]
    fn mid72_wallet_file() {
        let a = b58(&[0xA1; 32]);
        for (bad, why) in [(r#"{"wallets": {}}"#.to_string(), "lr1_mid_wallets"), (r#"{"lr1_mid_wallets": 1, "wallets": {}}"#.to_string(), "no wallet"),
            (r#"{"lr1_mid_wallets": 1}"#.to_string(), "no \"wallets\""), (r#"{"lr1_mid_wallets": 1, "wallets": {"xyz": 1}}"#.to_string(), "not a wallet"),
            (format!(r#"{{"lr1_mid_wallets": 1, "wallets": {{"{a}": "x"}}}}"#), "finite"), ("not json".to_string(), "bad JSON")] {
            let e = MidWallets::from_bytes(bad.as_bytes()).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
        let f = format!(r#"{{"lr1_mid_wallets": 1, "wallets": {{"{a}": 0.25}}, "meta": {{"built_utc": "x"}}}}"#);
        let w = MidWallets::from_bytes(f.as_bytes()).unwrap();
        assert_eq!((w.len(), w.id.len(), w.meta["n"].as_u64(), w.meta["meta"]["built_utc"].as_str()), (1, 8, Some(1), Some("x")));
    }
}
