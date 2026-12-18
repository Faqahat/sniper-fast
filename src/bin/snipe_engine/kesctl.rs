// =====================================================================================================================
// dip82 KESTREL-Lite (the launch sniper of ~/sniper-studies/sniper-launchbest-1217, KESTREL_STRATEGY.md / VALIDATION_1218.md /
// FROZEN_SPEC.json; owner 18 Dec 2026 ~09:47 AM PKT "build this in the engine": the AMS dip engine, a new arm): THE CONTROL READER and
// the PURE RULES of the arm ps82_kestrel.rs (no clock, no I/O, no engine state). Every key is a hot key of the ledger control file
// (--presend-live-ledger-control; re-read every ~10 s on its mtime). EVERY "kestrel*" KEY ABSENT = dip81 byte for byte (golden);
// "kestrel": "off" with any other kestrel key = the same (nothing is written, nothing is loaded). A bad value: the old value stays +
// presend_live_ledger_mode {ok: false, key, err, dip82: true} + a "REFUSED" line. An unknown "kestrel_*" key is refused aloud.
//   "kestrel": "off" | "log" | "probe" | "live"       absent = off
//        log   = the model and the state load (on KESTREL's own thread), every standard SOL non-Mayhem create is scored at its first
//                shred -> kestrel_score (score, pick, the legs, the would-buy and its guard), the paper value; NOTHING is sent
//        probe / live = real buys from the run's trading wallet (the same engine behaviour; the name is the owner's stage)
//        A sending mode in the file at the run's FIRST read is HELD at log until the key reads "log" / "off" once; the same after an
//        auto-stop. A sending mode is refused in a run that does not send, and while the state / model are not loaded or the state's
//        gap (its last launch -> its load) is older than kestrel_state_max_age_min ("state_old": log goes on with any gap, journaled)
//   files: "kestrel_model" /root/dip/kestrel_model_B_EVh_1217.txt (sha256 28a2377f...: any other file is refused) |
//        "kestrel_state" /root/dip/kestrel_state.kst (the warm start: kestrel_build_state.sh on the tape host) |
//        "kestrel_state_max_age_min" 30 (1..1440)
//   pick: "kestrel_thr" 0.0 (-100..100: pick if the model's score >= it) | "kestrel_log_x" "off" | "on" (the 122 inputs of EVERY scored
//        create in its kestrel_score; picks always carry them)
//   entry: "kestrel_size_sol" 0.25 (0.01..1.0, <= --max-sol) | "kestrel_first_tol" 0.01 (0..0.2) | "kestrel_create_fee_bps" 225
//        (125..500: the create-slot fee in min_out) | "kestrel_legs_unknown" "skip" | "wait" | "buy" | "kestrel_bundle_wait_us" 2000
//        (0..20000) | "kestrel_tries" 2 (1..4: tries per pick, one per sender pass, rotating lanes) | "kestrel_cu_price" 0 (micro-lamports
//        per CU; 0 = the run's own)
//   exit: "kestrel_exit_slots" 3 (1..40: the sell this many slots after the landing, the run's sell path)
//   budgets (probe / live; each one reached = back to LOG, held): "kestrel_max_fills" 100 | "kestrel_loss_cap_sol" 0.5 (realized) |
//        "kestrel_revert_fee_budget_sol" 0.3 (failed tries' fees) | "kestrel_max_hours" 12 | realized P&L <= 0 after 60 closed fills
//        (fixed) | "kestrel_max_open" 2 (1..8: a gate, never a stop)
//   dip82b SIZE BY SCORE: "kestrel_size_table" [[min_score, size_sol], ..] (1..8 bands, min_score strictly rising, -100..100; sizes
//        0.01..1.0 and <= --max-sol): a pick's size = the size of the highest band whose min_score <= its score; a score below the
//        lowest band = the lowest band's size. ABSENT (or null) = the flat kestrel_size_sol (dip82 byte for byte: the key is not in
//        KEYS, not in the records' key lists while absent, no band field anywhere). The guard (min_out at the create-slot fee), the
//        window's spend, the balance gate and the paper value all take the pick's own size.
// =====================================================================================================================
use super::ps55_mh1::Kv;

use serde_json::{json, Value};

pub const NAME: &str = "KESTREL";
pub const K_MODE: &str = "kestrel";
pub const MODEL_DEF: &str = "/root/dip/kestrel_model_B_EVh_1217.txt";
pub const STATE_DEF: &str = "/root/dip/kestrel_state.kst";
/// every key beside the mode, in the order of the records
pub const KEYS: [&str; 18] = ["kestrel_model", "kestrel_state", "kestrel_state_max_age_min", "kestrel_thr", "kestrel_log_x", "kestrel_size_sol", "kestrel_first_tol", "kestrel_create_fee_bps",
    "kestrel_legs_unknown", "kestrel_bundle_wait_us", "kestrel_tries", "kestrel_cu_price", "kestrel_exit_slots", "kestrel_max_open", "kestrel_max_fills", "kestrel_loss_cap_sol",
    "kestrel_revert_fee_budget_sol", "kestrel_max_hours"];
/// THE STAGE STOP's fixed count (the spec's): realized P&L <= 0 after this many closed fills
pub const STOP_PNL_FILLS: u64 = 60;
/// the study's deadline: our buy may land in the create slot or the next one (FROZEN_SPEC probe.max_slot_delta 1)
pub const DEADLINE_SLOTS: u64 = 1;
/// the size's hard ceiling whatever --max-sol says
pub const SIZE_MAX: u64 = 1_000_000_000;
/// pump's creator fee (bps) and the protocol fee of a buy after the create slot (1.25% in all: the creator's own legs)
pub const CREATOR_BPS: u64 = arbx::kestrel::live::CREATOR_FEE_BPS;
/// dip82b: the size-by-score table (NOT in KEYS: absent = dip82's records byte for byte)
pub const K_TABLE: &str = "kestrel_size_table";
/// dip82b: the table's band count limit
pub const BANDS_MAX: usize = 8;

/// dip82b: one band of kestrel_size_table chosen for a pick (its index, its min score, its size in lamports)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band { pub i: usize, pub min: f64, pub size: u64 }
impl Band {
    /// the band's name in the records / summaries: "b<i> >=<min_score> <size SOL>"
    pub fn label(&self) -> String { format!("b{} >={} {}", self.i, self.min, self.size as f64 / 1e9) }
    pub fn json(&self) -> Value { json!({"i": self.i, "min_score": self.min, "size": self.size as f64 / 1e9, "label": self.label()}) }
}
/// dip82b: the band of `score` (pure): the highest band whose min_score <= score; below the lowest (or a NaN score) = the lowest
pub fn band_of(t: &[(f64, u64)], score: f64) -> Option<Band> {
    if t.is_empty() { return None; }
    let i = t.iter().rposition(|b| b.0 <= score).unwrap_or(0);
    Some(Band { i, min: t[i].0, size: t[i].1 })
}
/// dip82b: kestrel_size_table's value against its rules (pure): the bands, or why the value is refused
pub fn table_of(x: &Value, cap: u64) -> std::result::Result<Vec<(f64, u64)>, String> {
    let k = K_TABLE;
    let a = x.as_array().ok_or_else(|| format!("\"{k}\": {x} (a list of [min_score, size_sol] bands)"))?;
    if a.is_empty() || a.len() > BANDS_MAX { return Err(format!("\"{k}\": {} bands (1..{BANDS_MAX})", a.len())); }
    let hi = SIZE_MAX.min(cap.max(10_000_000));
    let mut v: Vec<(f64, u64)> = Vec::with_capacity(a.len());
    for (i, b) in a.iter().enumerate() {
        let p = b.as_array().filter(|p| p.len() == 2).ok_or_else(|| format!("\"{k}\": band {i} {b} (a pair [min_score, size_sol])"))?;
        let m = p[0].as_f64().filter(|f| f.is_finite() && *f >= -100.0 && *f <= 100.0).ok_or_else(|| format!("\"{k}\": band {i} min_score {} (a number -100 .. 100)", p[0]))?;
        let sz = sol_of(&p[1], k, 0.01, 1.0).map_err(|_| format!("\"{k}\": band {i} size {} (SOL, 0.01 .. 1)", p[1]))?;
        if sz > hi { return Err(format!("\"{k}\": band {i} size {} (SOL, <= {} = --max-sol)", p[1], hi as f64 / 1e9)); }
        if let Some(l) = v.last() { if m <= l.0 { return Err(format!("\"{k}\": band {i} min_score {m} not above band {} ({}): the bands must be sorted by min_score, rising", i - 1, l.0)); } }
        v.push((m, sz));
    }
    Ok(v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log, Probe, Live }
impl Mode {
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "probe" => Some(Mode::Probe), "live" => Some(Mode::Live), _ => None } }
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Probe => "probe", Mode::Live => "live" } }
    /// real transactions leave the engine (they are buys)
    pub fn sends(self) -> bool { matches!(self, Mode::Probe | Mode::Live) }
}
/// "kestrel_legs_unknown": a pick decided before its bundle legs are known
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lu { Skip, Wait, Buy }
impl Lu {
    pub fn s(self) -> &'static str { match self { Lu::Skip => "skip", Lu::Wait => "wait", Lu::Buy => "buy" } }
    pub fn parse(s: &str) -> Option<Lu> { match s { "skip" => Some(Lu::Skip), "wait" => Some(Lu::Wait), "buy" => Some(Lu::Buy), _ => None } }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub model: String, pub state: String, pub max_age_min: u64, pub thr: f64, pub log_x: bool,
    pub size: u64, pub tol: f64, pub fee_bps: u64, pub lu: Lu, pub wait_us: u64, pub tries: u32, pub cu_price: u64,
    pub exit: u64, pub max_open: u64, pub max_fills: u64, pub loss_cap: u64, pub revert_fee: u64, pub max_hours: f64,
    /// dip82b kestrel_size_table: [(min_score, size lamports)], rising; None = the flat `size`
    pub table: Option<Vec<(f64, u64)>>,
    /// --max-sol (the per-buy cap): the size never exceeds it
    pub cap: u64,
}
fn sol_of(x: &Value, k: &str, lo: f64, hi: f64) -> std::result::Result<u64, String> {
    let f = x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| format!("\"{k}\": {x} (a number, SOL)"))?;
    if !(f >= lo && f <= hi) { return Err(format!("\"{k}\": {x} (SOL, {lo} .. {hi})")); }
    Ok((f * 1e9).round() as u64)
}
fn int_of(x: &Value, k: &str, lo: u64, hi: u64) -> std::result::Result<u64, String> { x.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("\"{k}\": {x} (an integer {lo}..{hi})")) }
fn f_of(x: &Value, k: &str, lo: f64, hi: f64) -> std::result::Result<f64, String> { x.as_f64().filter(|f| f.is_finite() && *f >= lo && *f <= hi).ok_or_else(|| format!("\"{k}\": {x} (a number {lo} .. {hi})")) }
impl Keys {
    pub fn defaults(cap: u64) -> Keys {
        Keys { model: MODEL_DEF.into(), state: STATE_DEF.into(), max_age_min: 30, thr: 0.0, log_x: false, size: 250_000_000u64.min(cap.max(10_000_000)), tol: 0.01, fee_bps: 225, lu: Lu::Skip,
            wait_us: 2_000, tries: 2, cu_price: 0, exit: 3, max_open: 2, max_fills: 100, loss_cap: 500_000_000, revert_fee: 300_000_000, max_hours: 12.0, table: None, cap }
    }
    /// one key's value as the records show it
    pub fn get(&self, k: &str) -> Value {
        let s = |v: u64| json!(v as f64 / 1e9);
        match k {
            "kestrel_model" => json!(self.model), "kestrel_state" => json!(self.state), "kestrel_state_max_age_min" => json!(self.max_age_min), "kestrel_thr" => json!(self.thr),
            "kestrel_log_x" => json!(if self.log_x { "on" } else { "off" }), "kestrel_size_sol" => s(self.size), "kestrel_first_tol" => json!(self.tol), "kestrel_create_fee_bps" => json!(self.fee_bps),
            "kestrel_legs_unknown" => json!(self.lu.s()), "kestrel_bundle_wait_us" => json!(self.wait_us), "kestrel_tries" => json!(self.tries), "kestrel_cu_price" => json!(self.cu_price),
            "kestrel_exit_slots" => json!(self.exit), "kestrel_max_open" => json!(self.max_open), "kestrel_max_fills" => json!(self.max_fills), "kestrel_loss_cap_sol" => s(self.loss_cap),
            "kestrel_revert_fee_budget_sol" => s(self.revert_fee), "kestrel_max_hours" => json!(self.max_hours),
            K_TABLE => self.table.as_ref().map_or(Value::Null, |t| t.iter().map(|b| json!([b.0, b.1 as f64 / 1e9])).collect::<Vec<_>>().into()),
            _ => Value::Null,
        }
    }
    /// one key's value against its range: set, or the reason it is refused (nothing changes then)
    pub fn set(&mut self, k: &str, x: &Value) -> std::result::Result<(), String> {
        let path = |x: &Value| x.as_str().filter(|s| !s.is_empty() && s.len() < 512).map(String::from).ok_or_else(|| format!("\"{k}\": {x} (a file path)"));
        match k {
            "kestrel_model" => self.model = path(x)?,
            "kestrel_state" => self.state = path(x)?,
            "kestrel_state_max_age_min" => self.max_age_min = int_of(x, k, 1, 1_440)?,
            "kestrel_thr" => self.thr = f_of(x, k, -100.0, 100.0)?,
            "kestrel_log_x" => self.log_x = match x.as_str() { Some("on") => true, Some("off") => false, _ => return Err(format!("\"{k}\": {x} (\"on\" | \"off\")")) },
            "kestrel_size_sol" => {
                let hi = SIZE_MAX.min(self.cap.max(10_000_000));
                let v = sol_of(x, k, 0.01, 1.0)?;
                if v > hi { return Err(format!("\"{k}\": {x} (SOL, <= {} = --max-sol)", hi as f64 / 1e9)); }
                self.size = v;
            }
            "kestrel_first_tol" => self.tol = f_of(x, k, 0.0, 0.2)?,
            "kestrel_create_fee_bps" => self.fee_bps = int_of(x, k, 125, 500)?,
            "kestrel_legs_unknown" => self.lu = x.as_str().and_then(Lu::parse).ok_or_else(|| format!("\"{k}\": {x} (\"skip\" | \"wait\" | \"buy\")"))?,
            "kestrel_bundle_wait_us" => self.wait_us = int_of(x, k, 0, 20_000)?,
            "kestrel_tries" => self.tries = int_of(x, k, 1, 4)? as u32,
            "kestrel_cu_price" => self.cu_price = int_of(x, k, 0, 5_000_000)?,
            "kestrel_exit_slots" => self.exit = int_of(x, k, 1, 40)?,
            "kestrel_max_open" => self.max_open = int_of(x, k, 1, 8)?,
            "kestrel_max_fills" => self.max_fills = int_of(x, k, 1, 100_000)?,
            "kestrel_loss_cap_sol" => self.loss_cap = sol_of(x, k, 0.001, 20.0)?,
            "kestrel_revert_fee_budget_sol" => self.revert_fee = sol_of(x, k, 0.001, 20.0)?,
            "kestrel_max_hours" => self.max_hours = f_of(x, k, 0.01, 72.0)?,
            K_TABLE => self.table = if x.is_null() { None } else { Some(table_of(x, self.cap)?) },
            _ => return Err(format!("\"{k}\": unknown KESTREL key")),
        }
        Ok(())
    }
    /// every key (dip82b: kestrel_size_table only while it is set: absent = dip82's object byte for byte)
    pub fn json(&self) -> Value {
        let mut m: serde_json::Map<String, Value> = KEYS.iter().map(|k| (k.to_string(), self.get(k))).collect();
        if self.table.is_some() { m.insert(K_TABLE.to_string(), self.get(K_TABLE)); }
        Value::Object(m)
    }
    /// dip82b: a pick's size and its band (None: no table = the flat kestrel_size_sol)
    pub fn size_for(&self, score: f64) -> (u64, Option<Band>) {
        match self.table.as_deref().and_then(|t| band_of(t, score)) { Some(b) => (b.size, Some(b)), None => (self.size, None) }
    }
    /// dip82b: the table as one short text ("-1:0.25 0:0.5 3:1") or None
    pub fn table_s(&self) -> Option<String> { self.table.as_ref().map(|t| t.iter().map(|b| format!("{}:{}", b.0, b.1 as f64 / 1e9)).collect::<Vec<_>>().join(" ")) }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<Mode>, pub vals: Vec<(&'static str, Kv<Value>)>, pub errs: Vec<(&'static str, String)>,
    /// the file names a kestrel key at all
    pub any: bool,
    /// dip82b: kestrel_size_table (Absent = the flat size)
    pub table: Kv<Value> }

/// the control file's KESTREL keys (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { mode: Kv::Absent, vals: Vec::with_capacity(KEYS.len()), errs: Vec::new(), any: false, table: Kv::Absent };
    match o.get(K_MODE) {
        None | Some(Value::Null) => {}
        Some(x) => { c.any = true; match x.as_str().and_then(Mode::parse) { Some(m) => c.mode = Kv::Val(m), None => { c.mode = Kv::Bad; c.errs.push((K_MODE, format!("\"{K_MODE}\": {x} (off | log | probe | live)"))); } } }
    }
    let mut scratch = Keys::defaults(cap);
    for k in KEYS.iter() {
        match o.get(*k) {
            None | Some(Value::Null) => c.vals.push((k, Kv::Absent)),
            Some(x) => { c.any = true; match scratch.set(k, x) { Ok(()) => c.vals.push((k, Kv::Val(x.clone()))), Err(e) => { c.vals.push((k, Kv::Bad)); c.errs.push((k, e)); } } }
        }
    }
    match o.get(K_TABLE) {
        None | Some(Value::Null) => {}
        Some(x) => { c.any = true; match scratch.set(K_TABLE, x) { Ok(()) => c.table = Kv::Val(x.clone()), Err(e) => { c.table = Kv::Bad; c.errs.push((K_TABLE, e)); } } }
    }
    for k in o.keys().filter(|k| k.starts_with("kestrel_") && !KEYS.contains(&k.as_str()) && k.as_str() != K_TABLE) { c.any = true; c.errs.push(("kestrel_?", format!("\"{k}\": unknown KESTREL key"))); }
    Ok(c)
}

/// the keys in force after a parsed file: absent = the default, a bad value = the old one
pub fn keys_after(c: &Ctl, old: &Keys, cap: u64) -> Keys {
    let mut k = Keys::defaults(cap);
    for (key, v) in &c.vals {
        match v { Kv::Absent => {}, Kv::Val(x) => { let _ = k.set(key, x); } Kv::Bad => { let _ = k.set(key, &old.get(key)); } }
    }
    // dip82b: the table (absent = none; refused = the old one)
    match &c.table { Kv::Absent => {}, Kv::Val(x) => { let _ = k.set(K_TABLE, x); } Kv::Bad => { k.table = old.table.clone(); } }
    k
}

/// THE MODE MACHINE (pure)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modes { pub mode: Option<Mode>, pub held: Option<&'static str>, pub first_done: bool }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step { pub mode: Mode, pub held: Option<&'static str>, pub refused: Option<&'static str> }
impl Modes {
    pub fn cur(&self) -> Mode { self.mode.unwrap_or(Mode::Off) }
    /// one read of the key. `dry` = the run does not send; `ready` = Ok when the model and a young enough state are loaded, else why
    /// not ("state_loading" | "state_failed" | "state_old") -> the mode now, why a sending mode is held (stays until the key reads log /
    /// off), why it is refused (the mode stays log)
    pub fn step(&mut self, c: &Kv<Mode>, dry: bool, ready: std::result::Result<(), &'static str>) -> Step {
        let asked = match c { Kv::Absent => Mode::Off, Kv::Bad => return Step { mode: self.cur(), held: None, refused: None }, Kv::Val(m) => *m };
        let first = !self.first_done;
        self.first_done = true;
        if !asked.sends() { self.held = None; self.mode = Some(asked); return Step { mode: asked, held: None, refused: None }; }
        if dry { self.mode = Some(Mode::Log); return Step { mode: Mode::Log, held: None, refused: Some("dry_run") }; }
        if first && self.held.is_none() { self.held = Some("start"); }
        if let Some(h) = self.held { self.mode = Some(Mode::Log); return Step { mode: Mode::Log, held: Some(h), refused: None }; }
        if let Err(why) = ready {
            // a running probe / live stays (a key re-read must not stop it); anything else stays / goes to log
            let m = if self.cur().sends() { self.cur() } else { Mode::Log };
            self.mode = Some(m);
            return Step { mode: m, held: None, refused: Some(why) };
        }
        self.mode = Some(asked);
        Step { mode: asked, held: None, refused: None }
    }
    /// an auto-stop: back to log, held until the key reads log / off
    pub fn latch(&mut self, why: &'static str) { self.held = Some(why); self.mode = Some(Mode::Log); }
}

/// THE STATE AGE RULE (pure): the state's gap = its load time - its last launch's block time (s); probe / live need it <= the key
pub fn state_ready(loaded: Option<std::result::Result<i64, ()>>, max_age_min: u64) -> std::result::Result<(), &'static str> {
    match loaded {
        None => Err("state_loading"),
        Some(Err(())) => Err("state_failed"),
        Some(Ok(gap_s)) if gap_s > max_age_min as i64 * 60 => Err("state_old"),
        Some(Ok(_)) => Ok(()),
    }
}

// ---------------------------------------------------------------------------------------------------------------- the stops
/// what the stops look at (lamports, seconds)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StopIn { pub fills: u64, pub realized: i64, pub realized_n: u64, pub revert_fee: u64, pub buy_secs: f64 }
/// THE AUTO-STOP of probe / live (pure): a budget or the stage stop -> (its name, what)
pub fn stop_why(mode: Mode, s: &StopIn, k: &Keys) -> Option<(&'static str, String)> {
    if !mode.sends() { return None; }
    let sol = |v: u64| v as f64 / 1e9;
    if s.fills >= k.max_fills { return Some(("max_fills", format!("{} fills >= {}", s.fills, k.max_fills))); }
    if s.realized <= -(k.loss_cap as i64) { return Some(("loss_cap", format!("realized {:+.6} SOL <= -{:.6}", s.realized as f64 / 1e9, sol(k.loss_cap)))); }
    if s.revert_fee >= k.revert_fee { return Some(("revert_fee_budget", format!("failed tries' fees {:.6} SOL >= {:.6}", sol(s.revert_fee), sol(k.revert_fee)))); }
    if s.buy_secs >= k.max_hours * 3600.0 { return Some(("max_hours", format!("{:.2} h in probe / live >= {}", s.buy_secs / 3600.0, k.max_hours))); }
    if s.realized_n >= STOP_PNL_FILLS && s.realized <= 0 { return Some(("pnl_after_60", format!("realized {:+.6} SOL <= 0 after {} closed fills", s.realized as f64 / 1e9, s.realized_n))); }
    None
}

// ---------------------------------------------------------------------------------------------------------------- the legs
/// what the engine knows about a create's legs (the create tx's own buy legs and the creator bundle's) when a pick is decided
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Legs {
    /// the create's legs are readable, every bundle tx seen is a plain buy, and the create's own feed moved past the bundle
    Known,
    /// the bundle may not be complete: the create's feed has not shown the next transaction of the slot yet
    Open,
    /// a leg is not readable: the create tx's dev buy is inside an unknown program (CPI)
    CreateUnknown,
    /// a bundle tx of the slot touches the mint but is not a plain buy
    NotPlain,
}
impl Legs {
    pub fn s(self) -> &'static str { match self { Legs::Known => "known", Legs::Open => "bundle_open", Legs::CreateUnknown => "create_legs_unknown", Legs::NotPlain => "bundle_tx_not_a_plain_buy" } }
    /// the state of a window: the create legs readable?, a not-plain bundle tx seen?, the window closed (moved on)?
    pub fn of(create_known: bool, not_plain: bool, closed: bool) -> Legs {
        if !create_known { Legs::CreateUnknown } else if not_plain { Legs::NotPlain } else if !closed { Legs::Open } else { Legs::Known }
    }
}
/// a pick's entry decision on its legs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    /// buy now on the legs seen; `exact` = the legs are known (or the wait ran out with every seen leg a plain buy)
    Buy { exact: bool },
    /// wait for the bundle (the window is open and the wait has time left)
    Wait,
    /// no buy (why)
    Skip(&'static str),
}
/// THE LEGS RULE (pure): "skip" = only known legs buy; "wait" = an open bundle waits up to kestrel_bundle_wait_us after the create's
/// first shred, then buys on the legs seen (the study's FRA probe: always 2000 us); unreadable legs never become known: skip;
/// "buy" = buy now on whatever is known (the guard is priced on the legs seen; a missed leg = a revert)
pub fn legs_go(l: Legs, lu: Lu, waited_us: u64, wait_us: u64) -> Go {
    match (l, lu) {
        (Legs::Known, _) => Go::Buy { exact: true },
        (_, Lu::Buy) => Go::Buy { exact: false },
        (Legs::Open, Lu::Wait) => if waited_us < wait_us { Go::Wait } else { Go::Buy { exact: true } },
        (Legs::Open, Lu::Skip) => Go::Skip("legs_unknown"),
        (_, _) => Go::Skip("legs_unreadable"),
    }
}

// ---------------------------------------------------------------------------------------------------------------- the guard
/// THE FIRST-OR-REVERT GUARD (pure; the probe's kestrel_guard, VALIDATION_1218 issue 2a): the curve after the create tx's own legs
/// (their own fees) and the bundle legs (non-creator create-slot buys: `fee_bps` in all), then our `size` at the create-slot fee ->
/// (vSOL of that state, the expected tokens, min_out = expected x (1 - tol)). `create` None (unreadable) = the launch's dev buy as one
/// exact-in leg of the creator (an estimate, buy mode only). None: a leg would fail on the fresh curve
pub fn guard(create: Option<&[(bool, u64, u64, u64)]>, dev_est: u64, bundle: &[(bool, u64, u64)], fee_bps: u64, size: u64, tol: f64) -> Option<(u64, u64, u64)> {
    let est: Vec<(bool, u64, u64, u64)> = if dev_est > 0 { vec![(true, dev_est, 0, arbx::kestrel::live::PROTO_FEE_CREATOR_BPS)] } else { Vec::new() };
    arbx::kestrel::live::kestrel_guard(create.unwrap_or(&est), bundle, fee_bps, size, tol)
}
/// the last slot our buy may land in (the Lighthouse slot deadline): the create slot + 1
pub fn deadline(create_slot: u64) -> u64 { create_slot + DEADLINE_SLOTS }

/// THE PAPER VALUE of a would-buy (lamports; pure): the expected tokens sold whole at the curve `end` (the last state of the exit slot),
/// at the fee `fr`, minus the size. Our own price impact and the fixed costs (fees, tips) are not in it
pub fn paper(tokens: u64, end: (u64, u64), size: u64, fr: f64) -> i64 {
    let out = arbx::dip::sell_sol_out(end.0, end.1, tokens) as f64 * (1.0 - fr);
    out as i64 - size as i64
}
/// trades of the mint strictly between (a_slot, a_idx) and (b_slot, b_idx) on the tape (slot, block index)
pub fn trades_between(tape: &[(u64, u32)], a: (u64, u32), b: (u64, u32)) -> u64 { tape.iter().filter(|x| **x > a && **x < b).count() as u64 }
