// =====================================================================================================================
// dip63 PF1 ("payer, first dump"; owner approved 5 Dec 2026, DESIGN.md 7 / 7.1b / 12, INTERFACES.md 1-5): THE PURE PARTS (no clock,
// no I/O but the file bytes handed in). The engine wrapper is src/bin/snipe_engine/ps63_pf1.rs (+ pf1ctl.rs, the hot keys); the
// offline replay is src/bin/pf1_replay.rs. The data side (feature code, payer table builder, model export) is
// /home/it/sniper-handoff/dip63/pf1/ (pf1_features.py, pf1_payers_build.py, pf1_model.py).
//
// THE MODEL FILE (pf1_model.json / pf1_model_mimic.json; INTERFACES 1 + 5): {"pf1_model": 1, "name", "label", "features": [54 names],
//   "base"/"base_bits", "trees", "tau"/"tau_bits", "selftest" (>= 64 rows, all within 1e-9 or the file is refused), "hour_tz_offset_s"}.
//   Evaluated by src/gbt.rs (raw = base + the leaves; SELF: predicted gross SOL of a 1 SOL S10 buy, MIMIC: log-odds). ARM when raw >= tau
//   (the hot key pf1_tau overrides the file's). A name is a LIVE count (p_n p_n1h p_n6h p_n24h p_gap_h), a CREATE fact (dev_buy_sol
//   payer_is_creator hour ct_cup ct_cul ct_nsig ct_fee) or a PAYER column (the table's "features"); the dropped study names (ct_tip,
//   ct_tool*, ct_tipsvc*, ct_wrap, mayhem, quote) are refused.
// THE PAYER TABLE (pf1_payers.json; INTERFACES 2 + 5): {"pf1_payers": 1, "built_unix", "last_slot", "last_unix", "features": [payer
//   columns], "payers": {"<b58 fee payer>": {"f": [f32 | null], "t": [unix], "s": [slot], "ls": slot, "n": count}}}; null = NaN.
//   STALE (no arm): now - built_unix > pf1_payers_max_age_s OR now - last_unix > pf1_payers_max_age_s. A payer not in it: no arm.
// THE LIVE COUNTS (pf1_features.py LIVE-COUNT definitions, pf1_model.LIVE_COUNT_NOTE; SLOT_H = 9000 SLOTS) at a create in slot c over
//   the same fee payer's EARLIER creates in (slot, tx index) order, failed create txs included: the table's "s" / "ls" / "n" + the
//   creates the engine saw live after the table's last_slot (strictly earlier (slot, index) than this one):
//   p_n = n + seen; p_n1h / p_n6h / p_n24h = launches with slot > c - 9000 / c - 54000 / c - 216000; p_gap_h = (c - the latest
//   earlier launch's slot) / 9000.0, 999.0 when there is none.
// THE CREATE FACTS (pf1_features.create_features + the collector, ops/collect/collect_v2.py): dev_buy_sol = SOL of the buys by the
//   creator or the create's user on the mint INSIDE the create tx (TradeEvent sol / 1e9; the study summed the create slot, "identical
//   arms", INTERFACES 5); payer_is_creator = tx key 0 == the CreateEvent's creator; hour = ((block time + hour_tz_offset_s) / 3600) % 24
//   (the engine: its clock at the create; the replay: the tape's block time); ct_cup / ct_cul = the LAST top-level ComputeBudget
//   SetComputeUnitPrice (3) / SetComputeUnitLimit (2) instruction's value, -1 if none (a v1 tx carries none: -1, as the collector's
//   getBlock read); ct_nsig = the header's required signatures; ct_fee = the tx's fee (meta). Never NaN.
// THE WINDOW: tries from slot c + 1 until the fill, or the creator's first sell + pf1_after_sell slots, never past c + pf1_window_slots.
// THE PAPER: PD7's paper (predl7::Core::paper_rows) at rows 5 / 10 / 20 / 40 / 80 / next behind the creator's first sell, followers
//   x1.0 / 0.8 / 0.6, a pf1_exit-slot exit; a row fills when the curve before our buy is at or under the limit state of the tries'
//   reference (the curve just before the sell: limit_min_out's drop, vs0 <= ref x sqrt(1 - drop)).
// =====================================================================================================================
use crate::dip::TradeEvent;
use crate::gbt::Ensemble;
use crate::predl7 as p7;
use crate::tx::{Pk, Tx};
use rustc_hash::FxHashMap;

/// the live counts' hour, in slots (pf1_features.SLOT_H)
pub const SLOT_H: u64 = 9000;
/// p_gap_h when the payer has no earlier launch
pub const GAP_NONE: f64 = 999.0;
pub const LIVE_NAMES: [&str; 5] = ["p_n", "p_n1h", "p_n6h", "p_n24h", "p_gap_h"];
pub const CREATE_NAMES: [&str; 7] = ["dev_buy_sol", "payer_is_creator", "hour", "ct_cup", "ct_cul", "ct_nsig", "ct_fee"];
/// study names dropped from PF1 (INTERFACES 1): a model naming one is refused
pub const REFUSED_NAMES: [&str; 8] = ["ct_tip", "ct_tool", "ct_tool_code", "ct_tipsvc", "ct_tipsvc_code", "ct_wrap", "mayhem", "quote"];
/// the self test's tolerance and its least rows
pub const SELFTEST_TOL: f64 = 1e-9;
pub const SELFTEST_MIN: usize = 64;
/// the default hour offset (PKT)
pub const TZ_DEF: i64 = 18_000;
/// the paper's rows (block positions behind the creator's first sell; -1 = the next slot)
pub const ROWS: [i32; 6] = [5, 10, 20, 40, 80, -1];
/// the ComputeBudget program
pub const COMPUTE_BUDGET: Pk = crate::tx::COMPUTE_BUDGET;

pub fn fnv8(b: &[u8]) -> String { let mut h: u64 = 0xcbf29ce484222325; for x in b { h ^= *x as u64; h = h.wrapping_mul(0x100000001b3); } format!("{:08x}", (h >> 32) as u32 ^ h as u32) }
pub fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
pub fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()) }

// ---------------------------------------------------------------------------------------------------------------- the model

/// where a model input comes from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Src { Live(u8), Create(u8), Payer }

#[derive(Clone, Debug)]
pub struct Model {
    pub ens: Ensemble,
    pub feats: Vec<String>,
    pub src: Vec<Src>,
    /// the file's tau (arm when raw >= tau)
    pub tau: f64,
    pub name: String, pub label: String,
    /// "hour" = ((unix + tz) / 3600) % 24
    pub tz: i64,
    /// fnv8 of the bytes (the records' model id)
    pub id: String,
    pub selftest: (usize, f64, usize),
    pub meta: serde_json::Value,
}

impl Model {
    pub fn from_bytes(b: &[u8]) -> Result<Model, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["pf1_model"] != 1 { return Err("not a PF1 model file (\"pf1_model\": 1)".into()); }
        let fe = j["features"].as_array().filter(|a| !a.is_empty()).ok_or("no \"features\"")?;
        let mut feats = Vec::with_capacity(fe.len());
        let mut src = Vec::with_capacity(fe.len());
        for (i, f) in fe.iter().enumerate() {
            let n = f.as_str().filter(|s| !s.is_empty()).ok_or_else(|| format!("feature {i} is not a name"))?;
            if feats.iter().any(|x: &String| x == n) { return Err(format!("feature \"{n}\" twice")); }
            if REFUSED_NAMES.contains(&n) { return Err(format!("feature \"{n}\" is not allowed in PF1 (dropped from the model: INTERFACES 1)")); }
            src.push(if let Some(k) = LIVE_NAMES.iter().position(|x| *x == n) { Src::Live(k as u8) } else if let Some(k) = CREATE_NAMES.iter().position(|x| *x == n) { Src::Create(k as u8) } else { Src::Payer });
            feats.push(n.to_string());
        }
        let ens = Ensemble::from_json(&j, feats.len())?;
        let selftest = ens.selftest(&j["selftest"], SELFTEST_TOL, SELFTEST_MIN)?;
        let tau = match j.get("tau_bits").and_then(|x| x.as_u64()) { Some(b) => f64::from_bits(b), None => j["tau"].as_f64().ok_or("no \"tau\"")? };
        if !tau.is_finite() { return Err("\"tau\" is not finite".into()); }
        let tz = match j.get("hour_tz_offset_s") { None => TZ_DEF, Some(x) if x.is_null() => TZ_DEF, Some(x) => x.as_i64().filter(|t| t.abs() <= 14 * 3600).ok_or("\"hour_tz_offset_s\" is not an offset")? };
        let name = j["name"].as_str().unwrap_or("").to_string();
        let label = j["label"].as_str().unwrap_or("").to_string();
        let id = fnv8(b);
        let meta = serde_json::json!({"id": id, "name": name, "label": label, "built_utc": j["built_utc"], "train_days": j["train_days"], "pkl_sha256": j["pkl_sha256"],
            "features": feats.len(), "trees": ens.trees(), "nodes": ens.nodes(), "tau": tau, "hour_tz_offset_s": tz,
            "selftest": {"rows": selftest.0, "max_diff": selftest.1, "bit_identical": selftest.2}});
        Ok(Model { ens, feats, src, tau, name, label, tz, id, selftest, meta })
    }
    /// the payer columns the model reads
    pub fn payer_cols(&self) -> Vec<&str> { self.feats.iter().zip(&self.src).filter(|(_, s)| **s == Src::Payer).map(|(f, _)| f.as_str()).collect() }
    pub fn raw(&self, x: &[f32]) -> f64 { self.ens.predict(x) }
}

// ---------------------------------------------------------------------------------------------------------------- the payer table

/// one payer's row: the columns in the table's order (NaN = null), its launch slots of the last ~24 h, the latest launch's slot, its count
#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub f: Vec<f32>, pub s: Vec<u64>, pub ls: u64, pub n: u64 }

#[derive(Clone, Debug)]
pub struct Table {
    pub built_unix: u64, pub last_slot: u64, pub last_unix: u64, pub built_utc: String,
    pub features: Vec<String>,
    pub rows: FxHashMap<Pk, Row>,
    pub id: String,
}

#[derive(serde::Deserialize)]
struct TableJ { pf1_payers: u64, built_unix: u64, last_slot: u64, last_unix: u64, #[serde(default)] built_utc: Option<String>, features: Vec<String>,
    payers: std::collections::HashMap<String, RowJ> }
#[derive(serde::Deserialize)]
struct RowJ { f: Vec<Option<f64>>, #[serde(default)] t: Option<Vec<u64>>, s: Vec<u64>, ls: u64, n: u64 }

impl Table {
    /// the whole file or nothing (Err names the first bad part)
    pub fn from_bytes(b: &[u8]) -> Result<Table, String> {
        let j: TableJ = serde_json::from_slice(b).map_err(|e| format!("bad payer table: {e}"))?;
        if j.pf1_payers != 1 { return Err("not a PF1 payer table (\"pf1_payers\": 1)".into()); }
        if j.features.is_empty() { return Err("no \"features\"".into()); }
        for (i, f) in j.features.iter().enumerate() { if j.features[..i].contains(f) { return Err(format!("column \"{f}\" twice")); } }
        let nf = j.features.len();
        let mut rows = FxHashMap::with_capacity_and_hasher(j.payers.len(), Default::default());
        for (k, r) in j.payers {
            let p = pk_of(&k).ok_or_else(|| format!("payer \"{k}\" is not a key"))?;
            if r.f.len() != nf { return Err(format!("payer {k}: {} values for {nf} columns", r.f.len())); }
            if r.t.as_ref().is_some_and(|t| t.len() != r.s.len()) { return Err(format!("payer {k}: \"t\" and \"s\" differ in length")); }
            if r.n < 1 || r.ls > j.last_slot || r.s.iter().any(|s| *s > j.last_slot) { return Err(format!("payer {k}: a launch after last_slot / n 0")); }
            if (r.s.len() as u64) > r.n { return Err(format!("payer {k}: more slots than launches")); }
            rows.insert(p, Row { f: r.f.iter().map(|v| v.map_or(f32::NAN, |x| x as f32)).collect(), s: r.s, ls: r.ls, n: r.n });
        }
        if rows.is_empty() { return Err("no payer in it".into()); }
        Ok(Table { built_unix: j.built_unix, last_slot: j.last_slot, last_unix: j.last_unix, built_utc: j.built_utc.unwrap_or_default(), features: j.features, rows, id: fnv8(b) })
    }
    /// the table's age now (seconds): the older of its build and its data
    pub fn age_s(&self, now_unix: u64) -> u64 { now_unix.saturating_sub(self.built_unix).max(now_unix.saturating_sub(self.last_unix)) }
    /// STALE: now - built_unix > max_age OR now - last_unix > max_age
    pub fn stale(&self, now_unix: u64, max_age_s: u64) -> bool { now_unix.saturating_sub(self.built_unix) > max_age_s || now_unix.saturating_sub(self.last_unix) > max_age_s }
    pub fn meta(&self) -> serde_json::Value {
        serde_json::json!({"id": self.id, "payers": self.rows.len(), "built_utc": self.built_utc, "built_unix": self.built_unix, "last_slot": self.last_slot, "last_unix": self.last_unix,
            "columns": self.features.len()})
    }
}

/// a model bound to a table: each input's source column (Err: the table lacks a column the model reads)
#[derive(Clone, Debug, PartialEq)]
pub struct Bind { pub col: Vec<Option<usize>> }
impl Bind {
    pub fn of(m: &Model, t: &Table) -> Result<Bind, String> {
        let mut col = Vec::with_capacity(m.feats.len());
        for (f, s) in m.feats.iter().zip(&m.src) {
            col.push(match s { Src::Payer => Some(t.features.iter().position(|x| x == f).ok_or_else(|| format!("the payer table has no column \"{f}\" (model {})", m.id))?), _ => None });
        }
        Ok(Bind { col })
    }
}

// ---------------------------------------------------------------------------------------------------------------- live counts

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Live { pub p_n: u64, pub p_n1h: u64, pub p_n6h: u64, pub p_n24h: u64, pub p_gap_h: f64 }
impl Live {
    pub fn get(&self, k: u8) -> f64 { match k { 0 => self.p_n as f64, 1 => self.p_n1h as f64, 2 => self.p_n6h as f64, 3 => self.p_n24h as f64, _ => self.p_gap_h } }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"p_n": self.p_n, "p_n1h": self.p_n1h, "p_n6h": self.p_n6h, "p_n24h": self.p_n24h, "p_gap_h": self.p_gap_h}) }
}

/// THE LIVE COUNTS at a create in slot `c`: the table row's launches (s, ls, n) + `seen` = the slots of this payer's creates the engine saw
/// live after the table's last_slot, strictly earlier than this create (the caller's filter: Seen::earlier)
pub fn live_counts(r: &Row, c: u64, seen: &[u64]) -> Live {
    let n = r.n + seen.len() as u64;
    let win = |h: u64| r.s.iter().chain(seen).filter(|s| (**s as i128) > c as i128 - h as i128).count() as u64;
    let last = seen.iter().copied().chain(std::iter::once(r.ls)).max();
    let gap = match (n, last) { (0, _) | (_, None) => GAP_NONE, (_, Some(l)) => (c as f64 - l as f64) / SLOT_H as f64 };
    Live { p_n: n, p_n1h: win(SLOT_H), p_n6h: win(6 * SLOT_H), p_n24h: win(24 * SLOT_H), p_gap_h: gap }
}

/// THE CREATES SEEN LIVE (failed create txs too): per fee payer, (slot, tx index, mint) of every create the engine saw, kept KEEP slots.
/// One entry per MINT, as the study's registry (pf1_features.update_launches: "the latest line wins": a failed create retried with the
/// same mint is one launch, at the retry's slot): a later create of the same mint moves its entry, and a create never counts its own mint
#[derive(Default, Debug)]
pub struct Seen { by: FxHashMap<Pk, Vec<(u64, u32, Pk)>>, pub n: u64, pruned: u64 }
impl Seen {
    /// kept this many slots (the 24 h count reaches 216,000 back; a table can lag hours at a collector handover)
    pub const KEEP: u64 = 400_000;
    /// a create of `payer` at (slot, index) of `mint` (the same mint again: its entry moves to the later create)
    pub fn note(&mut self, payer: Pk, slot: u64, idx: u32, mint: Pk) {
        let v = self.by.entry(payer).or_default();
        self.n += 1;
        if let Some(e) = v.iter_mut().find(|e| e.2 == mint) { if (slot, idx) > (e.0, e.1) { e.0 = slot; e.1 = idx; } return; }
        v.push((slot, idx, mint));
    }
    /// the slots of `payer`'s creates after `last_slot`, strictly before (c, ci), of another mint than `mint`
    pub fn earlier(&self, payer: &Pk, last_slot: u64, c: u64, ci: u32, mint: &Pk) -> Vec<u64> {
        self.by.get(payer).map_or_else(Vec::new, |v| v.iter().filter(|(s, i, m)| *s > last_slot && (*s, *i) < (c, ci) && m != mint).map(|x| x.0).collect())
    }
    /// creates older than KEEP slots before `slot` leave (a full sweep, at most once per 1,000 slots: ~10k entries)
    pub fn prune(&mut self, slot: u64) {
        if slot < self.pruned + 1_000 { return; }
        self.pruned = slot;
        let lo = slot.saturating_sub(Seen::KEEP);
        self.by.retain(|_, v| { v.retain(|x| x.0 >= lo); !v.is_empty() });
    }
    pub fn payers(&self) -> usize { self.by.len() }
}

// ---------------------------------------------------------------------------------------------------------------- create facts

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Create { pub dev_buy_sol: f64, pub payer_is_creator: bool, pub hour: u32, pub ct_cup: i64, pub ct_cul: i64, pub ct_nsig: u32, pub ct_fee: u64 }
impl Create {
    pub fn get(&self, k: u8) -> f64 {
        match k { 0 => self.dev_buy_sol, 1 => if self.payer_is_creator { 1.0 } else { 0.0 }, 2 => self.hour as f64, 3 => self.ct_cup as f64, 4 => self.ct_cul as f64, 5 => self.ct_nsig as f64, _ => self.ct_fee as f64 }
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"dev_buy_sol": self.dev_buy_sol, "payer_is_creator": self.payer_is_creator as u8, "hour": self.hour, "ct_cup": self.ct_cup, "ct_cul": self.ct_cul, "ct_nsig": self.ct_nsig, "ct_fee": self.ct_fee})
    }
}

/// the dev buy (SOL) inside the create tx: the TradeEvent buys on `mint` by the creator or the create's user (pf1_features dev_ctx)
pub fn dev_buy_sol(trades: &[TradeEvent], mint: &Pk, creator: &Pk, user: &Pk) -> f64 {
    let l: u64 = trades.iter().filter(|e| e.buy && e.mint == *mint && (e.user == *creator || e.user == *user)).map(|e| e.sol).sum();
    l as f64 / 1e9
}

/// the hour of a unix time with the model's offset
pub fn hour_of(unix: i64, tz: i64) -> u32 { (unix + tz).div_euclid(3600).rem_euclid(24) as u32 }

/// the collector's CU price / limit read of a tx (collect_v2.py): the LAST top-level ComputeBudget instruction with tag 3 (price: the
/// bytes after the tag, little-endian, at most 8) / tag 2 (limit, at most 4); -1 when none
pub fn cu_of(tx: &Tx) -> (i64, i64) {
    let (mut cup, mut cul) = (-1i64, -1i64);
    let le = |b: &[u8], n: usize| b.iter().take(n).enumerate().fold(0u64, |a, (i, x)| a | (*x as u64) << (8 * i));
    for ix in &tx.ixs {
        if tx.keys.get(ix.program as usize) != Some(&COMPUTE_BUDGET) { continue; }
        match ix.data.first() {
            Some(3) => cup = le(&ix.data[1..], 8).min(i64::MAX as u64) as i64,
            Some(2) => cul = le(&ix.data[1..], 4) as i64,
            _ => {}
        }
    }
    (cup, cul)
}

/// the create facts of a create tx (`unix`: the engine's clock at the create / the tape's block time)
#[allow(clippy::too_many_arguments)]
pub fn create_facts(trades: &[TradeEvent], mint: &Pk, creator: &Pk, user: &Pk, payer: &Pk, unix: i64, tz: i64, cu: (i64, i64), nsig: u32, fee: u64) -> Create {
    Create { dev_buy_sol: dev_buy_sol(trades, mint, creator, user), payer_is_creator: payer == creator, hour: hour_of(unix, tz), ct_cup: cu.0, ct_cul: cu.1, ct_nsig: nsig, ct_fee: fee }
}

/// THE INPUTS in the model's order, as f32 (a payer column's null = NaN; live counts and create facts never NaN)
pub fn inputs(m: &Model, b: &Bind, r: &Row, lc: &Live, cf: &Create) -> Vec<f32> {
    m.src.iter().zip(&b.col).map(|(s, c)| match s {
        Src::Live(k) => lc.get(*k) as f32,
        Src::Create(k) => cf.get(*k) as f32,
        Src::Payer => c.and_then(|i| r.f.get(i).copied()).unwrap_or(f32::NAN),
    }).collect()
}

// ---------------------------------------------------------------------------------------------------------------- the decision

/// what the decision knows of one create
#[derive(Clone, Debug)]
pub struct Ask<'a> {
    pub payer: Pk, pub slot: u64, pub idx: u32,
    pub mayhem: bool, pub quote_sol: bool,
    pub create: Create,
    pub min_dev: f64,
    /// the model, the table and their binding (None: not loaded / Err: the table lacks a column)
    pub model: Option<&'a Model>, pub table: Option<&'a Table>, pub bind: Option<&'a Result<Bind, String>>,
    /// the engine's unix clock now, pf1_payers_max_age_s
    pub now_unix: u64, pub max_age_s: u64,
    /// the tau in force (pf1_tau or the model's)
    pub tau: f64,
    /// this payer's creates seen live after the table's last_slot, before this one (slots)
    pub seen: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    /// the score (whenever the model, the table and the payer's row are there, whatever the gates say)
    pub raw: Option<f64>,
    pub x: Option<Vec<f32>>,
    pub live: Option<Live>,
    /// the first gate that failed (None: a would-arm)
    pub why: Option<&'static str>,
    pub table_age_s: Option<u64>,
}
impl Decision { pub fn would(&self) -> bool { self.why.is_none() } }

/// THE DECISION's gates in order: mayhem, quote_not_sol, dev_buy (< pf1_min_dev), no_model, no_table, table_mismatch, stale_table,
/// table_ahead (the create is not after the table's last slot), payer_absent, below_tau. The live gates (blocklisted_launcher,
/// position_open, max_windows, the token's own blocks) come after a would-arm (`arm_gate`)
pub fn decide(a: &Ask) -> Decision {
    let mut d = Decision { raw: None, x: None, live: None, why: None, table_age_s: a.table.map(|t| t.age_s(a.now_unix)) };
    // the score when computable (records for the shadow, whatever the gates)
    if let (Some(m), Some(t), Some(Ok(b))) = (a.model, a.table, a.bind) {
        if let Some(r) = t.rows.get(&a.payer) {
            let lc = live_counts(r, a.slot, &a.seen);
            let x = inputs(m, b, r, &lc, &a.create);
            d.raw = Some(m.raw(&x));
            d.x = Some(x);
            d.live = Some(lc);
        }
    }
    let why = if a.mayhem { Some("mayhem") }
        else if !a.quote_sol { Some("quote_not_sol") }
        else if !(a.create.dev_buy_sol >= a.min_dev) { Some("dev_buy") }
        else if a.model.is_none() { Some("no_model") }
        else if a.table.is_none() { Some("no_table") }
        else if a.bind.is_none_or(|b| b.is_err()) { Some("table_mismatch") }
        else if a.table.is_some_and(|t| t.stale(a.now_unix, a.max_age_s)) { Some("stale_table") }
        else if a.table.is_some_and(|t| a.slot <= t.last_slot) { Some("table_ahead") }
        else if a.table.is_some_and(|t| !t.rows.contains_key(&a.payer)) { Some("payer_absent") }
        else if d.raw.is_none_or(|r| !(r >= a.tau)) { Some("below_tau") }
        else { None };
    d.why = why;
    d
}

/// THE LIVE GATES after a would-arm (in order): the launcher (the create's fee payer / creator) blocklisted, a PF1 position open, PF1
/// windows open >= pf1_max_windows
pub fn arm_gate(blocklisted: bool, position_open: bool, windows_open: u64, max_windows: u64) -> Option<&'static str> {
    if blocklisted { Some("blocklisted_launcher") } else if position_open { Some("position_open") } else if windows_open >= max_windows { Some("max_windows") } else { None }
}

// ---------------------------------------------------------------------------------------------------------------- the window

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinRule { pub window_slots: u64, pub after_sell: u64 }
impl WinRule {
    /// the first slot a try may go in
    pub fn first(c: u64) -> u64 { c + 1 }
    /// the last slot a try may go in: c + window_slots, or the creator's first sell + after_sell when that is earlier
    pub fn last(&self, c: u64, sell: Option<u64>) -> u64 { let cap = c + self.window_slots; sell.map_or(cap, |s| cap.min(s + self.after_sell)) }
    /// why the window is over at `slot` (None: it runs): "fill" | "after_sell" (the first sell + after_sell passed) | "max_slots"
    pub fn end_why(&self, slot: u64, c: u64, sell: Option<u64>, filled: bool) -> Option<&'static str> {
        if filled { return Some("fill"); }
        if slot <= self.last(c, sell) { return None; }
        Some(if sell.is_some_and(|s| s + self.after_sell < c + self.window_slots) { "after_sell" } else { "max_slots" })
    }
}

/// is a trade the creator's sell (the creator or the create's user selling, pf1_features' iscr)
pub fn is_creator_sell(e: &TradeEvent, creator: &Pk, user: &Pk) -> bool { !e.buy && (e.user == *creator || e.user == *user) }

// ---------------------------------------------------------------------------------------------------------------- the paper

/// the creator's first sell as the paper needs it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sell { pub slot: u64, pub idx: u32, pub sol: u64, pub tok: u64, pub vs_before: f64, pub vs_after: f64 }
impl Sell {
    /// the sell's own price drop (1 - (vs_after / vs_before)^2: the price is vsol^2 / K on pump's curve)
    pub fn drop(&self) -> f64 { if self.vs_before > 0.0 { 1.0 - (self.vs_after / self.vs_before).powi(2) } else { 0.0 } }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"slot": self.slot, "idx": self.idx, "sol": self.sol as f64 / 1e9, "tok": self.tok, "curve_before": self.vs_before / 1e9, "curve_after": self.vs_after / 1e9, "drop": self.drop()})
    }
}

/// a paper window: the create, the curve before the sell (the tries' reference), the sell, the tape after it
#[derive(Clone, Debug)]
pub struct PaperW { pub c: u64, pub vs_last: f64, pub sell: Option<Sell>, pub tape: Vec<p7::Tp> }
impl PaperW {
    pub fn new(c: u64, vs_now: f64) -> PaperW { PaperW { c, vs_last: vs_now, sell: None, tape: Vec::new() } }
    /// one trade of the token (chain order); `cr`: it is the creator's sell. -> true: this is the first sell
    pub fn trade(&mut self, slot: u64, idx: u32, e: &TradeEvent, cr: bool) -> bool {
        let vs = e.vsol as f64;
        match self.sell {
            Some(_) => { self.tape.push((slot, idx, e.user, e.buy, e.sol as f64, e.tok as f64, vs)); false }
            None if cr => { self.sell = Some(Sell { slot, idx, sol: e.sol, tok: e.tok, vs_before: self.vs_last, vs_after: vs }); true }
            None => { self.vs_last = vs; false }
        }
    }
    /// the paper can be written: the sell's tape is complete (its next slot + the exit + 1 passed), or no sell came in the window
    pub fn due(&self, slot: u64, r: &WinRule, exit: u64) -> bool {
        match self.sell { Some(s) => slot > s.slot + 2 + exit, None => slot > self.c + r.window_slots }
    }
    /// THE CELLS: PD7's paper (rows x sizes, followers x1.0 / 0.8 / 0.6) behind the sell, a row filling when the curve before our buy
    /// is at or under the tries' limit state (ref x sqrt(1 - drop)); empty without a sell
    pub fn cells(&self, sizes: &[f64], drop: f64, exit: u64) -> Vec<p7::Cell> {
        let Some(s) = self.sell else { return Vec::new() };
        let lim = s.vs_before * (1.0 - drop).max(0.0).sqrt();
        p7::Core::paper_rows(&ROWS, s.slot, s.idx, s.vs_after, &self.tape, sizes, None, false, exit, &|vs0, _| vs0 <= lim)
    }
}

/// the paper's record part: {"<row>|<size>": {fill, place, pnl [x1.0, x0.8, x0.6], followers} | {fill: false, why}}
pub fn cells_json(cells: &[p7::Cell]) -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for c in cells {
        let k = format!("{}|{}", if c.row < 0 { "next".to_string() } else { c.row.to_string() }, c.size);
        m.insert(k, if c.fill { serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "slot": c.fs}) } else { serde_json::json!({"fill": false, "why": c.why}) });
    }
    serde_json::Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> serde_json::Value { serde_json::from_str(include_str!("../testdata/pf1/payers_fixture.json")).unwrap() }
    fn model() -> Model { Model::from_bytes(include_bytes!("../testdata/pf1/pf1_model.json")).unwrap() }
    fn table_of(fx: &serde_json::Value) -> Table { Table::from_bytes(serde_json::to_string(&fx["table"]).unwrap().as_bytes()).unwrap() }
    fn create_of(c: &serde_json::Value) -> Create {
        let f = |k: &str| c[k].as_f64().unwrap();
        Create { dev_buy_sol: f("dev_buy_sol"), payer_is_creator: f("payer_is_creator") == 1.0, hour: f("hour") as u32, ct_cup: f("ct_cup") as i64, ct_cul: -1, ct_nsig: f("ct_nsig") as u32, ct_fee: f("ct_fee") as u64 }
    }

    #[test]
    fn pf1_model_file_loads_and_refuses() {
        let m = model();
        assert_eq!(m.feats.len(), 54);
        assert_eq!(m.name, "PF1-SELF-20261205");
        assert_eq!(m.tau.to_bits(), 4585323258906115464);
        assert_eq!(m.tz, 18_000);
        assert_eq!(m.selftest.0, 64);
        assert_eq!(m.payer_cols().len(), 43);
        assert_eq!(m.src[0], Src::Live(0));
        assert_eq!(m.src[48], Src::Create(0));
        let j: serde_json::Value = serde_json::from_slice(include_bytes!("../testdata/pf1/pf1_model.json")).unwrap();
        let bad = |f: &dyn Fn(&mut serde_json::Value)| { let mut x = j.clone(); f(&mut x); Model::from_bytes(serde_json::to_string(&x).unwrap().as_bytes()).unwrap_err() };
        assert!(bad(&|x| x["pf1_model"] = 2.into()).contains("not a PF1 model"));
        assert!(bad(&|x| x["features"][53] = "ct_tip".into()).contains("not allowed"));
        assert!(bad(&|x| x["features"][53] = "ct_nsig".into()).contains("twice"));
        assert!(bad(&|x| x["selftest"][3]["raw_bits"] = 4585323258906115464u64.into()).contains("self test FAILED"));
        assert!(bad(&|x| { let a = x["selftest"].as_array().unwrap()[..63].to_vec(); x["selftest"] = a.into(); }).contains("at least 64"));
        assert!(bad(&|x| x["trees"][0]["f"][0] = 54.into()).contains("bad split"));
        assert!(Model::from_bytes(b"{").unwrap_err().contains("bad JSON"));
        // the MIMIC file loads the same way when present (the data side's second model)
        if let Ok(b) = std::fs::read("/home/it/sniper-data/pf1_cache/pf1_model_mimic.json") { let mm = Model::from_bytes(&b).unwrap(); assert_eq!(mm.label, "mimic"); }
    }

    #[test]
    fn pf1_payer_table_parse_and_refusals() {
        let fx = fixture();
        let t = table_of(&fx);
        assert_eq!(t.rows.len(), 39);
        assert_eq!(t.features.len(), 43);
        assert_eq!(t.last_slot, 477563401);
        let r = &t.rows[&pk_of("CgjEhU4ZPWQuWuD9Lz1C1zparbqLV8c52bCG3cSwS296").unwrap()];
        assert_eq!((r.n, r.ls, r.s.len()), (7, 477304532, 7));
        assert!(r.f[6].is_nan(), "null = NaN");
        assert_eq!(r.f[0], 7.0);
        let bad = |f: &dyn Fn(&mut serde_json::Value)| { let mut x = fx["table"].clone(); f(&mut x); Table::from_bytes(serde_json::to_string(&x).unwrap().as_bytes()).unwrap_err() };
        let p0 = "CgjEhU4ZPWQuWuD9Lz1C1zparbqLV8c52bCG3cSwS296";
        assert!(bad(&|x| x["pf1_payers"] = 2.into()).contains("not a PF1 payer table"));
        assert!(bad(&|x| { x["payers"][p0]["f"].as_array_mut().unwrap().pop(); }).contains("values for 43 columns"));
        assert!(bad(&|x| { x["payers"][p0]["t"].as_array_mut().unwrap().pop(); }).contains("differ in length"));
        assert!(bad(&|x| x["payers"][p0]["ls"] = 477563402u64.into()).contains("after last_slot"));
        assert!(bad(&|x| x["payers"][p0]["n"] = 0.into()).contains("n 0"));
        assert!(bad(&|x| { let v = x["payers"][p0].clone(); x["payers"]["notakey"] = v; }).contains("not a key"));
        assert!(bad(&|x| { x["payers"][p0].as_object_mut().unwrap().remove("s"); }).contains("bad payer table"));
        assert!(bad(&|x| x["features"][1] = "p_known".into()).contains("twice"));
        assert!(bad(&|x| x["payers"] = serde_json::json!({})).contains("no payer"));
        // the model binds to the table (every payer column there); a table without one of them does not bind
        let m = model();
        assert!(Bind::of(&m, &t).is_ok());
        let mut t2 = t.clone(); t2.features[4] = "zz".into();
        assert!(Bind::of(&m, &t2).unwrap_err().contains("no column \"k2_dump\""));
    }

    #[test]
    fn pf1_staleness_by_build_and_by_data() {
        let t = table_of(&fixture());
        let (b, l) = (t.built_unix, t.last_unix);
        assert!(l < b);
        // fresh: both within 600 s
        assert!(!t.stale(l + 600, 600));
        // the data (last_unix) older than the limit even though the build is fresh: stale
        assert!(t.stale(l + 601, 600));
        assert!(!t.stale(l + 601, 10_000));
        // the build older than the limit (data newer than the build cannot happen, but each side counts alone)
        let mut t2 = t.clone(); t2.last_unix = b + 1_000;
        assert!(t2.stale(b + 601, 600) && !t2.stale(b + 600, 600));
        assert_eq!(t.age_s(b + 10), b + 10 - l);
    }

    /// THE FIXTURE PARITY: the data side's 60 create cases (payers_fixture.json) -> exactly its live counts, 54 inputs (f32) and raw score
    #[test]
    fn pf1_payers_fixture_inputs_and_raw_exact() {
        let fx = fixture();
        let (m, t) = (model(), table_of(&fx));
        assert_eq!(fx["model_name"], m.name.as_str());
        let b = Bind::of(&m, &t);
        let cases = fx["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 60);
        for (k, c) in cases.iter().enumerate() {
            let payer = pk_of(c["payer"].as_str().unwrap()).unwrap();
            let slot = c["slot"].as_u64().unwrap();
            let seen: Vec<u64> = c["seen_slots"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect();
            let cf = create_of(&c["create"]);
            // the seen book gives the same slots (creates after last_slot, before this one)
            let mut sb = Seen::default();
            for (i, s) in seen.iter().enumerate() { sb.note(payer, *s, i as u32, [0x40 + i as u8; 32]); }
            sb.note(payer, t.last_slot, 9, [0x50; 32]);  // in the table already: not counted again
            sb.note(payer, slot, 5, [0x51; 32]);         // this create itself: not earlier
            sb.note([7; 32], slot - 1, 0, [0x52; 32]);   // another payer
            let got_seen = sb.earlier(&payer, t.last_slot, slot, 5, &[0x51; 32]);
            assert_eq!(got_seen, seen, "case {k}: the seen creates");
            let ask = Ask { payer, slot, idx: 5, mayhem: false, quote_sol: true, create: cf, min_dev: 0.0, model: Some(&m), table: Some(&t), bind: Some(&b),
                now_unix: c["unix"].as_u64().unwrap(), max_age_s: 1 << 40, tau: m.tau, seen: got_seen };
            let d = decide(&ask);
            let lc = d.live.unwrap();
            let lw = &c["live"];
            assert_eq!((lc.p_n, lc.p_n1h, lc.p_n6h, lc.p_n24h), (lw["p_n"].as_u64().unwrap(), lw["p_n1h"].as_u64().unwrap(), lw["p_n6h"].as_u64().unwrap(), lw["p_n24h"].as_u64().unwrap()), "case {k}");
            // (serde_json's float parse may be 1 ulp off the Python repr: the f32 the model reads is compared bit for bit below)
            let gw = lw["p_gap_h"].as_f64().unwrap();
            assert!((lc.p_gap_h - gw).abs() <= gw.abs() * 4e-16, "case {k}: p_gap_h {} vs {gw}", lc.p_gap_h);
            assert_eq!((lc.p_gap_h as f32).to_bits(), (gw as f32).to_bits(), "case {k}: p_gap_h as f32");
            let x = d.x.as_ref().unwrap();
            let want: Vec<serde_json::Value> = c["x"].as_array().unwrap().clone();
            assert_eq!(x.len(), 54);
            for (i, (g, w)) in x.iter().zip(&want).enumerate() {
                match w.as_f64() { None => assert!(g.is_nan(), "case {k} input {i} ({}): {g} vs null", m.feats[i]), Some(v) => assert_eq!(g.to_bits(), (v as f32).to_bits(), "case {k} input {i} ({})", m.feats[i]) }
            }
            assert_eq!(d.raw.unwrap().to_bits(), c["raw_bits"].as_u64().unwrap(), "case {k}: raw");
            assert_eq!(d.would(), c["arm"].as_bool().unwrap(), "case {k}: arm ({:?})", d.why);
        }
    }

    #[test]
    fn pf1_live_counts_rules() {
        let r = Row { f: vec![], s: vec![1_000, 50_000, 90_000], ls: 90_000, n: 12 };
        // c = 100,000: 1h = slot > 91,000 -> none of the table's; 6h > 46,000 -> 2; 24h > -116,000 -> 3
        let l = live_counts(&r, 100_000, &[]);
        assert_eq!((l.p_n, l.p_n1h, l.p_n6h, l.p_n24h), (12, 0, 2, 3));
        assert_eq!(l.p_gap_h, 10_000.0 / 9_000.0);
        // a create seen live after the table: counted everywhere, the gap from it
        let l = live_counts(&r, 100_000, &[99_100]);
        assert_eq!((l.p_n, l.p_n1h, l.p_n6h, l.p_n24h), (13, 1, 3, 4));
        assert_eq!(l.p_gap_h, 900.0 / 9_000.0);
        // the boundary: slot > c - 9000 (strict)
        let l = live_counts(&r, 99_000, &[]);
        assert_eq!(l.p_n1h, 0, "90,000 is not > 90,000");
        let l = live_counts(&r, 98_999, &[]);
        assert_eq!(l.p_n1h, 1);
        // a same-slot earlier create counts (gap 0)
        assert_eq!(live_counts(&r, 100_000, &[100_000]).p_gap_h, 0.0);
        // the seen book: failed creates count like any create; strictly earlier (slot, index); repeats once; prune
        let mut sb = Seen::default();
        let p = [1u8; 32];
        let m = |x: u8| [x; 32];
        let z = m(0xEE);
        sb.note(p, 100, 3, m(1)); sb.note(p, 100, 3, m(1)); sb.note(p, 100, 7, m(2)); sb.note(p, 101, 0, m(3)); sb.note(p, 50, 1, m(4));
        assert_eq!(sb.n, 5);
        assert_eq!(sb.earlier(&p, 60, 100, 7, &z), vec![100], "(100, 3) only: (100, 7) is this one");
        assert_eq!(sb.earlier(&p, 60, 101, 0, &z), vec![100, 100]);
        assert_eq!(sb.earlier(&p, 99, 102, 0, &z).len(), 3);
        assert_eq!(sb.earlier(&p, 0, 102, 0, &z).len(), 4);
        // one entry per MINT (the study's registry: the latest create of a mint wins): a failed create retried later moves; never its own mint
        sb.note(p, 101, 9, m(4));
        assert_eq!(sb.earlier(&p, 0, 102, 0, &z), vec![100, 100, 101, 101], "mint 4 moved from slot 50 to 101");
        assert_eq!(sb.earlier(&p, 0, 102, 0, &m(2)).len(), 3, "a create does not count its own mint");
        sb.note(p, 50, 1, m(4));
        assert_eq!(sb.earlier(&p, 0, 102, 0, &z).len(), 4, "an older line of a mint does not move it back");
        sb.note(p, 50, 2, m(5));
        sb.prune(50 + Seen::KEEP + 1);
        assert_eq!(sb.earlier(&p, 0, 102, 0, &z).len(), 4, "slot 50 left");
        sb.prune(2_000 + Seen::KEEP);
        assert_eq!(sb.payers(), 0);
    }

    #[test]
    fn pf1_create_facts_as_the_collector() {
        use crate::tx::Ix;
        let (mint, cr, us, other) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
        let te = |m: Pk, u: Pk, buy: bool, sol: u64| TradeEvent { mint: m, sol, tok: 1, buy, user: u, vsol: 0, vtok: 0, fbps: 0, cbps: 0 };
        let trades = vec![te(mint, cr, true, 1_500_000_000), te(mint, us, true, 250_000_000), te(mint, other, true, 9_000_000_000), te(mint, cr, false, 5), te(other, cr, true, 7)];
        assert_eq!(dev_buy_sol(&trades, &mint, &cr, &us), 1.75);
        // hour: ((unix + 18000) / 3600) % 24
        assert_eq!(hour_of(1796426702, 18_000), ((1796426702i64 + 18000) / 3600 % 24) as u32);
        assert_eq!(hour_of(19 * 3600 - 18_000, 18_000), 19);
        assert_eq!(hour_of(19 * 3600 - 18_001, 18_000), 18);
        // CU price / limit: the last ComputeBudget instruction of each tag; -1 when none; other programs ignored
        let cb = COMPUTE_BUDGET;
        let mut tx = Tx { keys: vec![[9; 32], cb, other], ..Default::default() };
        assert_eq!(cu_of(&tx), (-1, -1));
        let price = |p: u64| { let mut d = vec![3u8]; d.extend_from_slice(&p.to_le_bytes()); d };
        tx.ixs = vec![Ix { program: 1, accounts: vec![], data: vec![2, 0x40, 0x0d, 0x03, 0x00] }, Ix { program: 1, accounts: vec![], data: price(50_000) },
                      Ix { program: 2, accounts: vec![], data: price(7) }, Ix { program: 1, accounts: vec![], data: price(60_000) }];
        assert_eq!(cu_of(&tx), (60_000, 200_000));
        // a short price (the collector's int.from_bytes over what is there)
        tx.ixs = vec![Ix { program: 1, accounts: vec![], data: vec![3, 0x10, 0x27] }];
        assert_eq!(cu_of(&tx), (10_000, -1));
        let c = create_facts(&trades, &mint, &cr, &us, &cr, 19 * 3600 - 18_000, 18_000, (60_000, 200_000), 2, 22_274);
        assert_eq!(c, Create { dev_buy_sol: 1.75, payer_is_creator: true, hour: 19, ct_cup: 60_000, ct_cul: 200_000, ct_nsig: 2, ct_fee: 22_274 });
        assert!(!create_facts(&trades, &mint, &cr, &us, &other, 0, 0, (-1, -1), 1, 0).payer_is_creator);
    }

    /// EVERY SKIP REASON of the decision and of the live gates
    #[test]
    fn pf1_every_skip_reason() {
        let fx = fixture();
        let (m, t) = (model(), table_of(&fx));
        let b = Bind::of(&m, &t);
        let bad_b: Result<Bind, String> = Err("x".into());
        let c0 = &fx["cases"][0];
        let payer = pk_of(c0["payer"].as_str().unwrap()).unwrap();
        let now = t.built_unix + 10;
        let base = Ask { payer, slot: t.last_slot + 50, idx: 1, mayhem: false, quote_sol: true, create: create_of(&c0["create"]), min_dev: 1.0, model: Some(&m), table: Some(&t), bind: Some(&b),
            now_unix: now, max_age_s: 2_000, tau: -1.0, seen: vec![] };
        assert_eq!(decide(&base).why, None, "a would-arm at tau -1");
        assert!(decide(&base).raw.is_some());
        let w = |f: &dyn Fn(&mut Ask)| { let mut a = base.clone(); f(&mut a); decide(&a).why };
        assert_eq!(w(&|a| a.mayhem = true), Some("mayhem"));
        assert_eq!(w(&|a| a.quote_sol = false), Some("quote_not_sol"));
        assert_eq!(w(&|a| a.create.dev_buy_sol = 0.99), Some("dev_buy"));
        assert_eq!(w(&|a| a.create.dev_buy_sol = f64::NAN), Some("dev_buy"));
        assert_eq!(w(&|a| a.model = None), Some("no_model"));
        assert_eq!(w(&|a| a.table = None), Some("no_table"));
        { let mut a = base.clone(); a.bind = Some(&bad_b); assert_eq!(decide(&a).why, Some("table_mismatch")); }
        assert_eq!(w(&|a| a.now_unix = t.last_unix + 2_001), Some("stale_table"));
        assert_eq!(w(&|a| a.now_unix = t.built_unix + 2_001), Some("stale_table"));
        assert_eq!(w(&|a| a.slot = t.last_slot), Some("table_ahead"));
        assert_eq!(w(&|a| a.payer = [5; 32]), Some("payer_absent"));
        assert_eq!(w(&|a| a.tau = 50.0), Some("below_tau"));
        // a skipped create still carries its score when one is computable (mayhem here)
        let mut a = base.clone(); a.mayhem = true; assert!(decide(&a).raw.is_some());
        // the live gates after a would-arm
        assert_eq!(arm_gate(true, false, 0, 2), Some("blocklisted_launcher"));
        assert_eq!(arm_gate(false, true, 0, 2), Some("position_open"));
        assert_eq!(arm_gate(false, false, 2, 2), Some("max_windows"));
        assert_eq!(arm_gate(false, false, 1, 2), None);
    }

    #[test]
    fn pf1_window_end_rules() {
        let r = WinRule { window_slots: 60, after_sell: 2 };
        assert_eq!(WinRule::first(100), 101);
        assert_eq!(r.last(100, None), 160);
        assert_eq!(r.last(100, Some(110)), 112);
        assert_eq!(r.last(100, Some(159)), 160, "capped");
        assert_eq!(r.last(100, Some(100)), 102, "a sell in the create slot");
        assert_eq!(r.end_why(112, 100, Some(110), false), None);
        assert_eq!(r.end_why(113, 100, Some(110), false), Some("after_sell"));
        assert_eq!(r.end_why(161, 100, None, false), Some("max_slots"));
        assert_eq!(r.end_why(161, 100, Some(159), false), Some("max_slots"));
        assert_eq!(r.end_why(101, 100, None, true), Some("fill"));
        let e = TradeEvent { mint: [1; 32], sol: 1, tok: 1, buy: false, user: [2; 32], vsol: 0, vtok: 0, fbps: 0, cbps: 0 };
        assert!(is_creator_sell(&e, &[2; 32], &[3; 32]) && is_creator_sell(&e, &[9; 32], &[2; 32]) && !is_creator_sell(&e, &[9; 32], &[8; 32]));
        assert!(!is_creator_sell(&TradeEvent { buy: true, ..e }, &[2; 32], &[3; 32]));
    }

    #[test]
    fn pf1_paper_rows_behind_the_first_sell() {
        let r = WinRule { window_slots: 60, after_sell: 2 };
        let (cr, a, b) = ([2u8; 32], [5u8; 32], [6u8; 32]);
        let te = |u: Pk, buy: bool, sol: u64, tok: u64, vsol: u64| TradeEvent { mint: [1; 32], sol, tok, buy, user: u, vsol, vtok: 0, fbps: 0, cbps: 0 };
        let mut p = PaperW::new(100, 32e9);
        assert!(!p.trade(101, 3, &te(a, true, 1_000_000_000, 1, 40_000_000_000), false));
        // the creator's sell: 40 -> 30 SOL (price -43.75%)
        assert!(p.trade(103, 10, &te(cr, false, 10_000_000_000, 1, 30_000_000_000), true));
        let s = p.sell.unwrap();
        assert_eq!((s.slot, s.idx, s.vs_before, s.vs_after), (103, 10, 40e9, 30e9));
        assert!((s.drop() - 0.4375).abs() < 1e-12);
        // buyers after it: one 12 positions behind, one in the next slot
        p.trade(103, 22, &te(b, true, 2_000_000_000, 1, 32_000_000_000), false);
        p.trade(104, 4, &te(a, true, 1_000_000_000, 1, 33_000_000_000), false);
        assert!(!p.due(106, &r, 1) && p.due(107, &r, 1));
        let cells = p.cells(&[0.05, 1.0], 0.075, 1);
        assert_eq!(cells.len(), ROWS.len() * 2);
        // rows 5 / 10: the curve before our buy = 30 SOL (<= 40 x sqrt(0.925)): fill; rows 20+: behind the 2 SOL buy (32 SOL): still under
        assert!(cells.iter().all(|c| c.fill), "{cells:?}");
        let r5 = &cells[0];
        assert_eq!((r5.row, r5.vs0, r5.followers), (5, 30e9, 2));
        assert!(r5.pnl[0] > r5.pnl[1] && r5.pnl[1] > r5.pnl[2], "followers x1.0 > x0.8 > x0.6");
        let j = cells_json(&cells);
        assert_eq!(j["5|0.05"]["fill"], true);
        assert!(j["next|1"]["pnl"].is_array());
        // a limit the dump does not reach: no fill
        let mut q = PaperW::new(100, 32e9);
        q.trade(101, 3, &te(a, true, 1, 1, 40_000_000_000), false);
        q.trade(103, 10, &te(cr, false, 1, 1, 39_500_000_000), true);
        assert!(q.cells(&[0.05], 0.075, 1).iter().all(|c| !c.fill && c.why == "limit"));
        // no sell: due after the window, no cells
        let n = PaperW::new(100, 32e9);
        assert!(!n.due(160, &r, 1) && n.due(161, &r, 1) && n.cells(&[0.05], 0.075, 1).is_empty());
    }
}
