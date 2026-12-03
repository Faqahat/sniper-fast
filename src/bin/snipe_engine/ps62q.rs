// =====================================================================================================================
// dip62q (owner 12-03; studies ~/sniper-studies/sniper-hm1opt-1203/FINDINGS.md 1.3 / 3 / 7, sniper-dx1opt-1203/FINDINGS.md 2 / 6):
// FOUR SWITCHES, ALL HOT KEYS OF THE LEDGER CONTROL FILE (read with the "predl7" key), ALL OFF WHEN ABSENT. A run whose control
// file names none of them is dip62p: the same tries, records, lines and filter-state hash.
// HM1 (pshm1.rs; only with --presend-live-hm1-preload):
//   "hm1_missing": "block" | "pass"       absent = block (dip62p: a read that does not list the holder = live_skip "hm1_moved").
//        pass: such a read ("missing": the holder is not an owner among the token's largest accounts) counts as proof-whole ONLY
//        when the true-balance book knows the holder's real token account holding >= 90% of the bag (PD7's own account rule);
//        otherwise live_skip "hm1_missing_no_acct". "moved", a read error, a timeout, a capped read block exactly as before.
//   "hm1_acct_fallback": "off" | "on"     absent = off. on: when every live rule passed and only the holder's account is missing
//        from the book (live_skip "predl7_no_account"), the holder's largest account IN THE READ'S OWN LIST is used for the
//        on-chain check when it holds >= 90% of the bag. NOT built for "no_launch_accounts": that skip is a token whose launch
//        (curve accounts, creator, launch flags) the engine does not hold, which no balance read supplies.
//   "hm1_tier": "off" | "log" | "live"    absent = off. THE VALUE TIER (VT50): V = the model's value at the decision's price level
//        (score.v[level], SOL), p = p8 for the 8-slot window, p2 for the 2-slot one, EV05 = the decision's EV at the 0.5 SOL scale
//        (= its EV + p x V x (1 - hm1_size / 0.5): the engine's EV is p x V x size / 0.5 - the tries' bill). Size by "hm1_tier_spec"
//        (the highest row whose V is reached; below the first row: no trade), cut to "hm1_tier_max" and --max-sol; kept only if
//        the SIZE-CORRECTED EV = EV05 - p x (V + 0.0023) x (1 - size / 0.5) > 0. log: every arm record says the tier, the size and
//        the skip it would make; nothing else changes. live: a live window's size is the tier's; a skip = no live window
//        (live_skip "hm1_tier_v": V under the first row; "hm1_tier_ev": the corrected EV <= 0). A "live" in the file at the run's
//        first read is HELD at log. The paper and the worker's decisions (made at the "hm1_size" scale) are never changed: the
//        study's VT50 set is the 0.5-scale decision set, so its exact replica is "hm1_size": 0.5 with the tier live.
//   "hm1_tier_spec": [[V SOL, size SOL], ...]   absent = [[0.002, 0.20], [0.004, 0.35], [0.006, 0.50]] (1..6 rows, V rising, sizes
//        not falling, each in (0, 2])
//   "hm1_tier_max": SOL                   absent = 0.5 ((0, 2], <= --max-sol when the run sends)
//   "hm1_tier_ab": "off" | "on"           absent = off. on: the tier acts only on mints whose first key byte is even ("tier_arm":
//        "tier"); the others stay at the flat "hm1_size" ("tier_arm": "flat") - the study's A/B.
//   records (only once one of the six keys was in the control file; before that every record is dip62p's): presend_live_hm1_arm /
//        _go / _result "read_class" (whole | missing | capped | moved | error | timeout | pending | none | unavailable),
//        "acct_fb", "tier" {mode, arm, v, p, ev05, tier, size, evc, skip}; presend_live_fill / presend_live_realized "hm1"
//        {read_class, acct_fb, size, tier, tier_arm, sale_seen, sale: [slot, idx], tx_behind}: sale_seen = the holder's sale was on
//        the feed before our fill (false = the study's "spurious fill"); the result record's "live_fill" says the same once the
//        chain's sale is known.
// DX1 (ps62m.rs; only with --presend-live-devx-list):
//   "devx_score": "off" | "log" | "live"  absent = off. The dx1opt study's frozen scorer (src/dx1.rs) at every send slot of an
//        armed DEVX window. log: the verdicts are recorded (presend_live_devx_result "score"), nothing changes. live: a failing
//        slot's tries are withheld ("devx_score"), the window stays armed; with "devx_quiet" live as well a try goes only if both
//        pass. A slot that can not be judged (the window was armed while the scorer was off, the tape is too long) is sent.
//        Refused without a loaded model. A first-read "live" is HELD at log.
//   "devx_score_model": "FILE"            the frozen model file (dx1_model_build.py); re-read when its mtime changes; a bad file:
//        the old model stays (no old one: the scorer is off)
//   "devx_keep_on_t2": "off" | "on"       absent = off (dip62p: a T2 / wide trigger on the token ends the DEVX window
//        "superseded"). on: while a live DEVX window is armed on the token a T2 / wide trigger does NOT arm (presend_live_skip
//        why "devx_keep_on_t2") and the DEVX window goes on. One window and one position per token as before: the window that
//        yields is the T2 one. A re-arm check still takes the token (not touched).
// =====================================================================================================================
use super::*;
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use arbx::hm1 as h1;
use arbx::predl7m as pm;

pub const K_MISSING: &str = "hm1_missing";
pub const K_FB: &str = "hm1_acct_fallback";
pub const K_TIER: &str = "hm1_tier";
pub const K_SPEC: &str = "hm1_tier_spec";
pub const K_TMAX: &str = "hm1_tier_max";
pub const K_AB: &str = "hm1_tier_ab";
pub const K_SCORE: &str = "devx_score";
pub const K_MODEL: &str = "devx_score_model";
pub const K_KEEP_T2: &str = "devx_keep_on_t2";
pub const HKEYS: [&str; 6] = [K_MISSING, K_FB, K_TIER, K_SPEC, K_TMAX, K_AB];
pub const DKEYS: [&str; 3] = [K_SCORE, K_MODEL, K_KEEP_T2];
/// the fixed cost per fill the model's value carries at the 0.5 scale (SOL; the study's FIXED), the scale itself
pub const TIER_FIXED: f64 = 0.0023;
pub const TIER_BASE: f64 = 0.5;
pub const TIER_MAX_DEF: u64 = 500_000_000;
pub const SIZE_MAX: u64 = 2_000_000_000;

/// "hm1_tier_spec": rows (V in SOL, size in lamports), V rising
#[derive(Clone, Debug, PartialEq)]
pub struct TierSpec { pub rows: Vec<(f64, u64)> }
impl TierSpec {
    /// the study's VT50
    pub fn vt50() -> TierSpec { TierSpec { rows: vec![(0.002, 200_000_000), (0.004, 350_000_000), (0.006, 500_000_000)] } }
    pub fn json(&self) -> serde_json::Value { self.rows.iter().map(|r| serde_json::json!([r.0, r.1 as f64 / 1e9])).collect::<Vec<_>>().into() }
    pub fn parse(x: &serde_json::Value) -> std::result::Result<TierSpec, String> {
        let bad = || format!("\"{K_SPEC}\": {x} (1..6 rows [V SOL, size SOL], V above 0 and rising, sizes in (0, 2] and not falling)");
        let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= 6).ok_or_else(bad)?;
        let mut rows: Vec<(f64, u64)> = Vec::new();
        for r in a {
            let p = r.as_array().filter(|p| p.len() == 2).ok_or_else(bad)?;
            let (v, s) = (p[0].as_f64().filter(|v| v.is_finite() && *v > 0.0 && *v <= 1.0).ok_or_else(bad)?, p[1].as_f64().filter(|s| s.is_finite() && *s > 0.0 && *s <= SIZE_MAX as f64 / 1e9).ok_or_else(bad)?);
            let l = (s * 1e9).round() as u64;
            if rows.last().is_some_and(|q| !(v > q.0) || l < q.1) { return Err(bad()); }
            rows.push((v, l));
        }
        Ok(TierSpec { rows })
    }
}

/// one decision's tier verdict
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TierV { pub v: f64, pub p: f64, pub ev05: f64, /* the spec's row (None: V under the first) */ pub tier: Option<usize>, /* lamports (0: no trade) */ pub size: u64, pub evc: f64, pub skip: Option<&'static str> }
impl TierV {
    pub fn json(&self, mode: Mode, arm: Option<&'static str>) -> serde_json::Value {
        let r6 = |x: f64| (x * 1e6).round() / 1e6;
        let mut j = serde_json::json!({"mode": mode.s(), "v": r6(self.v), "p": r6(self.p), "ev05": r6(self.ev05), "tier": self.tier, "size": self.size, "evc": r6(self.evc), "skip": self.skip});
        if let Some(a) = arm { j["arm"] = a.into(); }
        j
    }
}
/// THE VALUE TIER (pure). `v`: the model's value at the chosen level (SOL); `p`: the chosen window's sale probability; `ev`: the
/// decision's EV at `scale` SOL (the "hm1_size" it was made with); `max`: the size ceiling (lamports)
pub fn tier_of(spec: &TierSpec, max: u64, v: f64, p: f64, ev: f64, scale: f64) -> TierV {
    let ev05 = ev + p * v * (1.0 - scale / TIER_BASE);
    let tier = spec.rows.iter().rposition(|r| v >= r.0);
    let size = tier.map_or(0, |i| spec.rows[i].1.min(max));
    let evc = ev05 - p * (v + TIER_FIXED) * (1.0 - size as f64 / 1e9 / TIER_BASE);
    let skip = if tier.is_none() || size == 0 { Some("hm1_tier_v") } else if !(evc > 0.0) { Some("hm1_tier_ev") } else { None };
    TierV { v, p, ev05, tier, size: if skip.is_some() { 0 } else { size }, evc, skip }
}
/// the decision's inputs of the tier: (V, p)
pub fn dec_vp(d: &h1::Dec) -> (f64, f64) { (d.sc.v[d.r] as f64, if d.n == 8 { d.sc.p8 } else { d.sc.p2 } as f64) }
/// "hm1_tier_ab": the tier acts on this mint
pub fn ab_tier(mint: &Pk) -> bool { mint[0] % 2 == 0 }

/// the HM1 keys of the control file (pure)
#[derive(Debug, PartialEq)]
pub struct HCtl { pub missing: Kv<bool>, pub fb: Kv<bool>, pub tier: Kv<Mode>, pub spec: Kv<TierSpec>, pub tmax: Kv<u64>, pub ab: Kv<bool>, pub errs: Vec<(&'static str, String)>, /* a key is in the file */ pub any: bool }
/// the DEVX keys of the control file (pure)
#[derive(Debug, PartialEq)]
pub struct DCtl { pub score: Kv<Mode>, pub model: Kv<String>, pub keep_t2: Kv<bool>, pub errs: Vec<(&'static str, String)>, pub any: bool }
fn two(o: &serde_json::Map<String, serde_json::Value>, k: &'static str, a: &str, b: &str, errs: &mut Vec<(&'static str, String)>) -> Kv<bool> {
    match o.get(k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str() { Some(t) if t == a => Kv::Val(false), Some(t) if t == b => Kv::Val(true), _ => { errs.push((k, format!("\"{k}\": {x} ({a} | {b})"))); Kv::Bad } },
    }
}
fn mode3(o: &serde_json::Map<String, serde_json::Value>, k: &'static str, errs: &mut Vec<(&'static str, String)>) -> Kv<Mode> {
    match o.get(k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { errs.push((k, format!("\"{k}\": {x} (off | log | live)"))); Kv::Bad } },
    }
}
/// `cap`: --max-sol when the run sends (the tier ceiling's own ceiling)
pub fn hctl_parse(b: &[u8], cap: u64) -> std::result::Result<HCtl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let (missing, fb, tier, ab) = (two(o, K_MISSING, "block", "pass", &mut errs), two(o, K_FB, "off", "on", &mut errs), mode3(o, K_TIER, &mut errs), two(o, K_AB, "off", "on", &mut errs));
    let spec = match o.get(K_SPEC).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match TierSpec::parse(x) { Ok(s) => Kv::Val(s), Err(e) => { errs.push((K_SPEC, e)); Kv::Bad } } };
    let hi = SIZE_MAX.min(cap);
    let tmax = match o.get(K_TMAX).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_f64().filter(|f| f.is_finite()).map(|f| (f * 1e9).round()).filter(|l| *l >= 1.0 && *l <= hi as f64) {
            Some(l) => Kv::Val(l as u64),
            None => { errs.push((K_TMAX, format!("\"{K_TMAX}\": {x} (SOL, above 0 and <= {}{})", hi as f64 / 1e9, if hi < SIZE_MAX { " = --max-sol" } else { "" }))); Kv::Bad }
        },
    };
    let any = HKEYS.iter().any(|k| o.get(*k).is_some_and(|x| !x.is_null()));
    Ok(HCtl { missing, fb, tier, spec, tmax, ab, errs, any })
}
pub fn dctl_parse(b: &[u8]) -> std::result::Result<DCtl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let (score, keep_t2) = (mode3(o, K_SCORE, &mut errs), two(o, K_KEEP_T2, "off", "on", &mut errs));
    let model = match o.get(K_MODEL).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str().filter(|t| !t.is_empty()) { Some(t) => Kv::Val(t.to_string()), None => { errs.push((K_MODEL, format!("\"{K_MODEL}\": {x} (a file path)"))); Kv::Bad } },
    };
    let any = DKEYS.iter().any(|k| o.get(*k).is_some_and(|x| !x.is_null()));
    Ok(DCtl { score, model, keep_t2, errs, any })
}

/// what a live HM1 window remembers for its fill / realized / result records
#[derive(Clone, Debug)]
pub struct LwInfo { pub cid: u64, pub mint: Pk, pub holder: Pk, pub class: &'static str, pub fb: bool, pub size: u64, pub tier: Option<TierV>, pub tier_arm: Option<&'static str>,
    /// the holder's sale as the feed showed it (slot, block index); our fill (slot, block index, was the sale seen before it)
    pub sale: Option<(u64, u32)>, pub fill: Option<(u64, u32, bool)> }
impl LwInfo {
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"id": self.cid, "read_class": self.class, "acct_fb": self.fb, "size": self.size, "sale_seen": self.fill.map(|f| f.2), "sale": self.sale.map(|s| serde_json::json!([s.0, s.1]))});
        if let Some(t) = &self.tier { j["tier"] = t.tier.into(); j["tier_v"] = ((t.v * 1e6).round() / 1e6).into(); }
        if let Some(a) = self.tier_arm { j["tier_arm"] = a.into(); }
        if let (Some(s), Some(f)) = (self.sale, self.fill) { if s.0 == f.0 && f.1 >= s.1 { j["tx_behind"] = (f.1 - s.1).into(); } else if f.0 > s.0 { j["slots_behind"] = (f.0 - s.0).into(); } }
        j
    }
}
pub const LW_KEEP: usize = 512;

/// HM1's dip62q state (inside pshm1::H1)
pub struct QH {
    /// one of the six keys was in the control file: the records carry the dip62q fields, the filter state the keys
    pub used: bool,
    pub missing_pass: bool, pub acct_fb: bool, pub tier: Mode, pub tier_held: bool, pub spec: TierSpec, pub tier_max: u64, pub ab: bool,
    first_done: bool,
    pub lw: FxHashMap<u64, LwInfo>, pub lw_mint: FxHashMap<Pk, u64>,
    /// counters: "missing" reads passed / blocked for no account; fallback accounts used; the arms' tier verdicts by row ("t0".., "skip_v",
    /// "skip_ev", "flat"); live skips by the tier; live fills and those with the sale seen first, by read class
    pub n_missing_pass: u64, pub n_missing_noacct: u64, pub n_fb: u64, pub tiers: FxHashMap<&'static str, u64>, pub tier_skips: u64, pub fills: FxHashMap<&'static str, (u64, u64)>,
    pub changes: u64, pub errors: u64,
}
impl Default for QH {
    fn default() -> QH {
        QH { used: false, missing_pass: false, acct_fb: false, tier: Mode::Off, tier_held: false, spec: TierSpec::vt50(), tier_max: TIER_MAX_DEF, ab: false, first_done: false, lw: FxHashMap::default(), lw_mint: FxHashMap::default(),
            n_missing_pass: 0, n_missing_noacct: 0, n_fb: 0, tiers: FxHashMap::default(), tier_skips: 0, fills: FxHashMap::default(), changes: 0, errors: 0 }
    }
}
pub const TIER_NAMES: [&str; 6] = ["t0", "t1", "t2", "t3", "t4", "t5"];
impl QH {
    fn state(&self) -> serde_json::Value {
        serde_json::json!({K_MISSING: if self.missing_pass { "pass" } else { "block" }, K_FB: on_off(self.acct_fb), K_TIER: self.tier.s(), K_SPEC: self.spec.json(), K_TMAX: self.tier_max as f64 / 1e9, K_AB: on_off(self.ab)})
    }
    /// the tier verdict of a decision made at `scale` lamports ("hm1_size"), None while the tier is off. -> (the verdict, its A/B arm, does it act)
    pub fn tier_for(&self, d: &h1::Dec, scale: u64, cap: u64) -> Option<(TierV, Option<&'static str>, bool)> {
        if self.tier == Mode::Off { return None; }
        let (v, p) = dec_vp(d);
        let t = tier_of(&self.spec, self.tier_max.min(cap), v, p, d.ev as f64, scale as f64 / 1e9);
        let (arm, acts) = if self.ab { if ab_tier(&d.mint) { (Some("tier"), true) } else { (Some("flat"), false) } } else { (None, true) };
        Some((t, arm, acts))
    }
    pub fn note_tier(&mut self, t: &TierV, acts: bool) {
        let k = if !acts { "flat" } else { match (t.skip, t.tier) { (Some("hm1_tier_v"), _) => "skip_v", (Some(_), _) => "skip_ev", (None, Some(i)) => TIER_NAMES[i.min(5)], _ => "skip_v" } };
        *self.tiers.entry(k).or_default() += 1;
    }
    pub fn lw_put(&mut self, wid: u64, i: LwInfo) {
        if self.lw.len() >= LW_KEEP { if let Some(&old) = self.lw.keys().min() { if let Some(o) = self.lw.remove(&old) { if self.lw_mint.get(&o.mint) == Some(&old) { self.lw_mint.remove(&o.mint); } } } }
        self.lw_mint.insert(i.mint, wid);
        self.lw.insert(wid, i);
    }
}
fn on_off(b: bool) -> &'static str { if b { "on" } else { "off" } }

/// DEVX's dip62q state (inside ps62m::M62)
pub struct QM {
    pub used: bool,
    pub score: Mode, pub score_held: bool, pub model_path: Option<String>, model_mt: Option<std::time::SystemTime>, pub model_meta: serde_json::Value, pub keep_t2: bool,
    first_done: bool,
    /// counters: windows judged; slots passed / failed / not judged; slots really withheld; slots (and tries) the scorer saves or would save;
    /// the paper row 10 (fills, SOL) of sales in a passing / a failing / an unjudged exit slot; T2 triggers that did not arm; model loads / errors
    pub s_win: u64, pub s_pass: u64, pub s_fail: u64, pub s_na: u64, pub s_wh: u64, pub s_saved: u64, pub s_tries: u64, pub s_paper: [(u64, f64); 3], pub t2_kept: u64, pub loads: u64, pub load_errs: u64,
    pub changes: u64, pub errors: u64,
}
impl Default for QM {
    fn default() -> QM {
        QM { used: false, score: Mode::Off, score_held: false, model_path: None, model_mt: None, model_meta: serde_json::Value::Null, keep_t2: false, first_done: false, s_win: 0, s_pass: 0, s_fail: 0, s_na: 0, s_wh: 0, s_saved: 0, s_tries: 0,
            s_paper: [(0, 0.0); 3], t2_kept: 0, loads: 0, load_errs: 0, changes: 0, errors: 0 }
    }
}
impl QM {
    fn state(&self) -> serde_json::Value { serde_json::json!({K_SCORE: self.score.s(), K_MODEL: self.model_path, K_KEEP_T2: on_off(self.keep_t2)}) }
    /// a DEVX result's scorer counters
    pub fn on_result(&mut self, r: &pm::MRes) {
        if r.sc_mode == 0 { return; }
        self.s_win += 1;
        for q in &r.sc { match q.1 { 1 => self.s_pass += 1, 0 => self.s_fail += 1, _ => self.s_na += 1 } }
        self.s_wh += r.slots.iter().filter(|x| x.why == Some("devx_score")).count() as u64;
        let saved = r.sc.iter().filter(|q| q.1 == 0 && r.slots.iter().any(|x| x.s == q.0 && (x.tries > 0 || x.why == Some("devx_score")))).count() as u64;
        self.s_saved += saved; self.s_tries += saved * r.arm.p.devx.k as u64;
        if let (Some(sale), Some(c)) = (&r.sale, r.cell(0, 10).filter(|c| c.fill)) { if let Some(q) = r.sc.iter().find(|q| q.0 == sale.s) { let b = &mut self.s_paper[match q.1 { 1 => 0, 0 => 1, _ => 2 }]; b.0 += 1; b.1 += c.pnl[0]; } }
    }
}

impl PsLive {
    /// the control file's HM1 keys of dip62q (after hm1_ctl_apply; nothing without the preload flag)
    pub(super) fn hm1q_ctl_apply(&mut self, got: std::result::Result<HCtl, String>, path: &str) {
        if !self.hm1_on() { return; }
        let Ok(c) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        let Some(d) = self.pd7.as_mut() else { return };
        let q = &mut d.h.q;
        let first = !q.first_done; q.first_done = true;
        if c.any { q.used = true; }
        let was = q.state();
        let (was_tier, was_spec) = (q.tier, q.spec.clone());
        q.missing_pass = match c.missing { Kv::Absent => false, Kv::Val(x) => x, Kv::Bad => q.missing_pass };
        q.acct_fb = match c.fb { Kv::Absent => false, Kv::Val(x) => x, Kv::Bad => q.acct_fb };
        q.ab = match c.ab { Kv::Absent => false, Kv::Val(x) => x, Kv::Bad => q.ab };
        q.spec = match &c.spec { Kv::Absent => TierSpec::vt50(), Kv::Val(x) => x.clone(), Kv::Bad => was_spec };
        q.tier_max = match c.tmax { Kv::Absent => TIER_MAX_DEF, Kv::Val(x) => x, Kv::Bad => q.tier_max };
        let mut want = match c.tier { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => was_tier };
        if c.tier == Kv::Val(Mode::Live) { if first { q.tier_held = true; } if q.tier_held { want = Mode::Log; } } else if c.tier != Kv::Bad { q.tier_held = false; }
        q.tier = want;
        let held = first && c.tier == Kv::Val(Mode::Live);
        let st = q.state();
        q.errors += c.errs.len() as u64;
        let changed = st != was;
        if changed { q.changes += 1; }
        for (k, e) in &c.errs {
            if let Some(d) = self.pd7.as_mut() { *d.h.key_refused.entry(*k).or_default() += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62q": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62q: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        if held {
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_TIER, "err": "held", "kept": "log", "path": path, "dip62q": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62q: \"{K_TIER}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")"));
        }
        if !changed { return; }
        let diff: Vec<String> = HKEYS.iter().filter(|k| st[**k] != was[**k]).map(|k| format!("{k} {} -> {}", was[*k], st[*k])).collect();
        if let Some(d) = self.pd7.as_mut() { for k in HKEYS.iter().filter(|k| st[**k] != was[**k]) { *d.h.key_changes.entry(*k).or_default() += 1; } }
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62q": st, "was": {"dip62q": was}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62q (HM1): {} ({path}){}", diff.join(", "),
            if want == Mode::Live && was_tier != Mode::Live { " | TIER LIVE: a live HM1 window's size is its value tier's (never above hm1_tier_max / --max-sol); a decision under the first tier or with a size-corrected EV <= 0 arms no live window" } else { "" }));
    }

    /// the control file's DEVX keys of dip62q (after m62_ctl_apply; nothing without the DEVX list)
    pub(super) fn m62q_ctl_apply(&mut self, got: std::result::Result<DCtl, String>, path: &str) {
        if !self.pd7.as_ref().is_some_and(|d| d.m.on(1)) { return; }
        let Ok(c) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        let mut errs = c.errs.clone();
        let Some(d) = self.pd7.as_mut() else { return };
        let q = &mut d.m.q;
        let first = !q.first_done; q.first_done = true;
        if c.any { q.used = true; }
        let was = q.state();
        let was_score = q.score;
        q.keep_t2 = match c.keep_t2 { Kv::Absent => false, Kv::Val(x) => x, Kv::Bad => q.keep_t2 };
        // the model: absent = none; a new path (or the file changed): read now; a bad file: the old model stays
        let mut loaded: Option<serde_json::Value> = None;
        match &c.model {
            Kv::Absent => { q.model_path = None; q.model_mt = None; q.model_meta = serde_json::Value::Null; d.m.core.sc = None; }
            Kv::Bad => {}
            Kv::Val(p) => {
                let mt = std::fs::metadata(p).and_then(|m| m.modified()).ok();
                if q.model_path.as_deref() != Some(p.as_str()) || mt != q.model_mt || d.m.core.sc.is_none() {
                    match std::fs::read(p).map_err(|e| format!("read {p}: {e}")).and_then(|b| arbx::dx1::Model::from_bytes(&b)) {
                        Ok(m) => { q.model_path = Some(p.clone()); q.model_mt = mt; q.model_meta = m.meta.clone(); q.loads += 1; loaded = Some(m.meta.clone()); d.m.core.sc = Some(Arc::new(m)); }
                        Err(e) => { q.load_errs += 1; errs.push((K_MODEL, format!("\"{K_MODEL}\": {e}"))); }
                    }
                }
            }
        }
        let has = d.m.core.sc.is_some();
        let mut want = match c.score { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => was_score };
        if c.score == Kv::Val(Mode::Live) { if first { q.score_held = true; } if q.score_held { want = Mode::Log; } } else if c.score != Kv::Bad { q.score_held = false; }
        let held = first && c.score == Kv::Val(Mode::Live);
        if want != Mode::Off && !has { errs.push((K_SCORE, format!("\"{K_SCORE}\": \"{}\" needs a loaded model (\"{K_MODEL}\": FILE): the scorer is off", want.s()))); want = Mode::Off; }
        q.score = want;
        d.m.core.sc_mode = match want { Mode::Off => 0, Mode::Log => 1, Mode::Live => 2 };
        let st = q.state();
        q.errors += errs.len() as u64;
        let changed = st != was;
        if changed { q.changes += 1; }
        if let Some(meta) = loaded {
            self.rec(serde_json::json!({"ev": "presend_live_devx_score_model", "ok": true, "path": st[K_MODEL], "meta": meta, "t": now}));
            self.line(format!("  PRESEND LIVE DX1 SCORER model loaded: {} trees, theta {}, {} devs, built {} (id {})", meta["trees"], meta["theta"], meta["devs"], meta["built_utc"], meta["id"].as_str().unwrap_or("?")));
        }
        for (k, e) in &errs {
            if let Some(d) = self.pd7.as_mut() { *d.m.key_refused.entry(*k).or_default() += 1; }
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62q": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62q: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        if held {
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_SCORE, "err": "held", "kept": "log", "path": path, "dip62q": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62q: \"{K_SCORE}\": \"live\" HELD at log: it was in the control file when the run started (write \"log\", then \"live\")"));
        }
        if !changed { return; }
        let diff: Vec<String> = DKEYS.iter().filter(|k| st[**k] != was[**k]).map(|k| format!("{k} {} -> {}", was[*k], st[*k])).collect();
        if let Some(d) = self.pd7.as_mut() { for k in DKEYS.iter().filter(|k| st[**k] != was[**k]) { *d.m.key_changes.entry(*k).or_default() += 1; } }
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62q": st, "was": {"dip62q": was}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62q (DX1): {} ({path}){}{}", diff.join(", "),
            if want == Mode::Live && was_score != Mode::Live { " | SCORER LIVE: a DEVX slot the frozen scorer rejects is NOT sent (devx_score); from the next slot" } else { "" },
            if st[K_KEEP_T2] == "on" && was[K_KEEP_T2] != "on" { " | KEEP ON T2: a T2 / wide trigger on a token with a live DEVX window does not arm (presend_live_skip devx_keep_on_t2)" } else { "" }));
    }

    /// tick (~10 s, with the list files): the model file changed on disk: read again (a bad file: the old model stays)
    pub(super) fn m62q_model_check(&mut self) {
        let Some(d) = self.pd7.as_mut().filter(|d| d.m.on(1)) else { return };
        let q = &mut d.m.q;
        let Some(p) = q.model_path.clone() else { return };
        let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if mt == q.model_mt { return; }
        q.model_mt = mt;
        let now = arbx::feeds::clock::now_ns();
        match std::fs::read(&p).map_err(|e| format!("read {p}: {e}")).and_then(|b| arbx::dx1::Model::from_bytes(&b)) {
            Ok(m) => {
                let meta = m.meta.clone();
                q.model_meta = meta.clone(); q.loads += 1; d.m.core.sc = Some(Arc::new(m));
                self.rec(serde_json::json!({"ev": "presend_live_devx_score_model", "ok": true, "path": p, "meta": meta, "reload": true, "t": now}));
                self.line(format!("  PRESEND LIVE DX1 SCORER model reloaded ({p}): id {}", meta["id"].as_str().unwrap_or("?")));
            }
            Err(e) => {
                q.load_errs += 1;
                self.rec(serde_json::json!({"ev": "presend_live_devx_score_model", "ok": false, "path": p, "err": e, "kept": true, "reload": true, "t": now}));
                self.line(format!("  PRESEND LIVE DX1 SCORER model NOT reloaded ({e}): the old model stays"));
            }
        }
    }

    /// "devx_keep_on_t2": a T2 / wide trigger on `mint` must not arm: a live DEVX window is armed on it and the key is on (counted)
    pub(super) fn devx_keep_t2(&mut self, mint: &Pk) -> bool {
        let Some(d) = self.pd7.as_mut().filter(|d| d.m.q.keep_t2) else { return false };
        let Some(id) = self.armed.get(mint) else { return false };
        if !d.wins.get(id).is_some_and(|w| w.var == pm::DEVX) { return false; }
        d.m.q.t2_kept += 1;
        true
    }

    /// the filter state's parts (empty until a key was in the control file: dip62p's state, its hash unchanged)
    pub(super) fn q62_fs(&self) -> Vec<(&'static str, serde_json::Value)> {
        let mut v = Vec::new();
        let Some(d) = self.pd7.as_ref() else { return v };
        if d.h.on() && d.h.q.used { let s = d.h.q.state(); for k in HKEYS { v.push((k, s[k].clone())); } }
        if d.m.on(1) && d.m.q.used { let s = d.m.q.state(); for k in DKEYS { v.push((k, s[k].clone())); } v.push(("devx_score_model_id", d.m.q.model_meta["id"].clone())); }
        v
    }
    /// the 60 s status line's part ("" until a key was in the control file)
    pub(super) fn q62_status(&self) -> String {
        let Some(d) = self.pd7.as_ref() else { return String::new() };
        let mut s = String::new();
        let sorted = |m: &FxHashMap<&'static str, u64>| { let mut v: Vec<(&&str, &u64)> = m.iter().collect(); v.sort(); v.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ") };
        if d.h.on() && d.h.q.used {
            let q = &d.h.q;
            let mut f: Vec<(&&str, &(u64, u64))> = q.fills.iter().collect(); f.sort();
            s += &format!(" | DIP62Q HM1: missing {} (passed {}, no account {}) | acct_fallback {} (used {}) | tier {}{}{} max {} SOL{}: arms {{{}}}, live skips {} | live fills by read class {{{}}}", if q.missing_pass { "PASS" } else { "block" }, q.n_missing_pass, q.n_missing_noacct,
                on_off(q.acct_fb), q.n_fb, q.tier.s().to_uppercase(), if q.tier_held { " (live HELD)" } else { "" }, if q.tier != Mode::Off { format!(" spec {}", q.spec.json()) } else { String::new() }, q.tier_max as f64 / 1e9, if q.ab { " A/B on" } else { "" },
                sorted(&q.tiers), q.tier_skips, f.iter().map(|(k, v)| format!("{k} {} (sale seen first {})", v.0, v.1)).collect::<Vec<_>>().join(", "));
        }
        if d.m.on(1) && d.m.q.used {
            let q = &d.m.q;
            s += &format!(" | DIP62Q DX1 SCORER {}{} (model {}): windows {}, slots passed {} / failed {} / not judged {} (withheld {}), would-skip slots {} = {} tries, paper row 10 exit slot passing {} fills {:+.4} / failing {} fills {:+.4} / not judged {} fills {:+.4} | keep_on_t2 {} (T2 triggers not armed {})",
                q.score.s().to_uppercase(), if q.score_held { " (live HELD)" } else { "" }, q.model_meta["id"].as_str().unwrap_or("none"), q.s_win, q.s_pass, q.s_fail, q.s_na, q.s_wh, q.s_saved, q.s_tries,
                q.s_paper[0].0, q.s_paper[0].1, q.s_paper[1].0, q.s_paper[1].1, q.s_paper[2].0, q.s_paper[2].1, on_off(q.keep_t2), q.t2_kept);
        }
        s
    }
    /// run_end's part (None until a key was in the control file)
    pub(super) fn q62_finish(&self) -> Option<serde_json::Value> {
        let d = self.pd7.as_ref()?;
        let mut j = serde_json::Map::new();
        let map = |m: &FxHashMap<&'static str, u64>| serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect());
        if d.h.on() && d.h.q.used {
            let q = &d.h.q;
            j.insert("hm1".into(), serde_json::json!({"keys": q.state(), "tier_held": q.tier_held, "missing_passed": q.n_missing_pass, "missing_no_acct": q.n_missing_noacct, "acct_fallback_used": q.n_fb, "tier_arms": map(&q.tiers), "tier_live_skips": q.tier_skips,
                "live_fills": serde_json::Value::Object(q.fills.iter().map(|(k, v)| (k.to_string(), serde_json::json!({"fills": v.0, "sale_seen": v.1}))).collect()), "changes": q.changes, "errors": q.errors}));
        }
        if d.m.on(1) && d.m.q.used {
            let q = &d.m.q;
            j.insert("devx".into(), serde_json::json!({"keys": q.state(), "score_held": q.score_held, "model": q.model_meta, "model_loads": q.loads, "model_load_errs": q.load_errs, "windows": q.s_win, "slots_pass": q.s_pass, "slots_fail": q.s_fail, "slots_na": q.s_na,
                "slots_withheld": q.s_wh, "would_skip_slots": q.s_saved, "tries_saved": q.s_tries, "paper_row10_pass": {"fills": q.s_paper[0].0, "x1.0": q.s_paper[0].1}, "paper_row10_fail": {"fills": q.s_paper[1].0, "x1.0": q.s_paper[1].1},
                "paper_row10_na": {"fills": q.s_paper[2].0, "x1.0": q.s_paper[2].1}, "t2_not_armed": q.t2_kept, "changes": q.changes, "errors": q.errors}));
        }
        (!j.is_empty()).then(|| j.into())
    }
}
