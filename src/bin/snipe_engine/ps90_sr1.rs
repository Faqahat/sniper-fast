// =====================================================================================================================
// dip90 SEER (ticker / keys / journal kind sr1): THE ENGINE WRAPPER (its LIVE window: dip93, ps93_both.rs). The pure core is src/seer.rs (the frozen
// model m2r_EVQ: 400 trees, 137 inputs; the per-token states; the two window tracks by src/slotarm.rs), the preload file
// src/seer_pre.rs, the offline replay / seed tool src/bin/sr1_replay.rs. Design: ~/sniper-handoff/dip90/DESIGN.md part 2; research:
// ARMHUNT round 2 part B, arm "MOD-Q".
//
// NO "sr1" KEY (or "off") = THE ENGINE WITHOUT SEER BYTE FOR BYTE: no record, no line, no status part, no state, no work (and no
// BOUNCER core running for it).
//   "sr1": off | log | live. LIVE (dip93) = the arm BOTH: windows only in slots where this model AND the rivals' record rule agree
//          (ps93_both.rs: its keys, records, budgets, the model's age); the model's would-windows below run beside it unchanged.
//   LOG    the core runs. At the END of every traded slot of a followed token with >= 1 holder able to drop the price >= 12% alone
//          (a candidate) the model scores its state. TWO would-window tracks, each by the common slot-end rules (open at the first ON
//          state, stay while ON, off, lapsed after sr1_cap slots, superseded, stopped, token_gone):
//            score >= sr1_log_thr  THE WOULD-WINDOW: records sr1_arm, sr1_skip, sr1_window_end, sr1_paper; the common paper reads
//                                  sr1_window_end (arm "sr1")
//            score >= sr1_thr      THE WINDOW LIVE WOULD ARM: the same four records named sr1_thr_arm, sr1_thr_skip,
//                                  sr1_thr_window_end, sr1_thr_paper (never papered a second time: it lies inside the first)
//          every record says its "track" ("log" | "live"); an arm record carries the score, both thresholds and which the state
//          passed ("on"), np12, the token's age, the three largest holders, all 137 inputs ("x", the model's order) and "also"
//          (["bn1"] when BOUNCER has a would-window on the token). + sr1_preload, sr1_model, sr1_status ("SR1 status:" each minute).
//   WHERE IT RUNS  at the END of on_exec, after BOUNCER's hook (the shared ledger advances first): the slot clock (the states of the
//          slot that ended, scored there and only there), then the tx's creates and trade events. Nothing sits in front of a T2 / RA send.
//   THE CLOCK  the model's hour / PKT-day inputs use the receive time of the first executed pump tx of a slot (the engine has no
//          block time).
//   NOT ARMED  the shared frame's gate (ps90_x.rs x90_gate, log mode): stopped | pause_window | breaker | overlap_armed (which arm) |
//          blocked_position / blocked_ata_open / blocked_inflight / blocked_reactive (the state WAITS and opens when the block clears,
//          while still inside its cap) | blocked_launch | untradeable | max_vsol | max_age. One skip record per reason per run of
//          ON states.
// THE SHARED DUMP LEDGER (src/dumpled.rs): ONE ledger serves BOUNCER and SEER: it lives in BOUNCER's core (self.bn1.core), which
//   feeds it; SEER only reads it. With "bn1" off / absent and "sr1" on, a BOUNCER core runs as SEER's SILENT LEDGER FEEDER
//   (Bn1.feeder: no bn1 record, line, field, status part, window or save). SEER's preload carries the ledger's events with all their
//   outcome bits: they go into the shared ledger (first load: every event of the file, the ledger keeps its own events newer than the
//   file's slot; a reload: the file's events before the engine's own first slot).
// THE PRELOAD "sr1_preload" (default /root/dip/sr1_tables.bin; src/seer_pre.rs): read, checked and built into the core on a LOADER
//   THREAD (the main loop only takes the finished core). HOT RELOAD: every ~10 s the file's mtime is looked at; a new one is read on the
//   thread and merged on the main loop (the day tables before the file's own day; `sr1_preload` record: day / slot / counts /
//   apply_ms). Missing / refused: EMPTY tables + a warning record, SEER stays in LOG and the status says why; a refused RELOAD leaves
//   the tables in memory. The core rolls its own day tables at PKT midnight: a reload is not needed for that.
// THE MODEL: embedded (src/seer.rs MODEL_JSON, its sha256 checked). "sr1_model" + "sr1_model_sha256" at the first read of the control
//   file: a file whose sha256 or feature list differs is refused and the embedded model stays (record + line); a later change of both
//   loads that file on a thread (dip93: ps93_both.rs b93_swap_check), refused the same way (the running model stays).
// HOT KEYS (the ledger control file, read every ~10 s on its mtime; absent = default; a bad value is refused and the old value stays;
// a change writes presend_live_ledger_mode {ok: true, dip90: {changed keys}, was: {dip90: {..}}} + one line):
//   sr1_thr 0.0007987704455935 (0.00001..0.1) | sr1_log_thr 0.0003680669760263 (0.00001..0.1, <= sr1_thr) | sr1_cap 3 (1..40) |
//   sr1_limit 0.12 | sr1_cooldown 2 | sr1_max_vsol / sr1_max_age (absent = no cap) | sr1_preload | sr1_model / sr1_model_sha256 |
//   sr1_size 0.25 (the paper's size), sr1_k (the paper's tries per slot; absent = the re-arm's) and, used by BOTH's live window only:
//   sr1_max_windows, sr1_exit_slots / sr1_exit_ms, sr1_botdepth, sr1_rivalgate, sr1_max_fills / sr1_fee_cap / sr1_loss_cap. (While
//   BOTH's part runs the defaults of these are its own: ps93_both.rs xkeys.)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps90_x::{self as x90, SR1};
use super::ps93_both as b93;
use arbx::bouncer as bn;
use arbx::dumpled::{Ev, Ledger};
use arbx::seer::{self as sr, Out};
use arbx::seer_pre::Preload;
use std::collections::BTreeMap;

pub const NAME: &str = sr::NAME;
pub const K_MODE: &str = "sr1";
pub const K_THR: &str = "sr1_thr";
pub const K_LOG: &str = "sr1_log_thr";
pub const K_PRE: &str = "sr1_preload";
pub const K_MODEL: &str = "sr1_model";
pub const K_SHA: &str = "sr1_model_sha256";
pub const OWN: [&str; 5] = [K_THR, K_LOG, K_PRE, K_MODEL, K_SHA];
pub const PRELOAD_DEF: &str = "/root/dip/sr1_tables.bin";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const RETIRE_SLOTS: u64 = 2048;
/// what the records say of live while dip93's part (ps93_both.rs: the live window) was not asked for: dip92's words
pub const LIVE_REFUSED: &str = "live is not in this build: SEER ships LOG-ONLY (its feature parity missed the per-input target: 38 of 137 inputs under 99.5% equal to the research rows)";
/// the record names of the two tracks: [the would-window (score >= sr1_log_thr), the window live would arm (score >= sr1_thr)]
const EV_ARM: [&str; 2] = ["sr1_arm", "sr1_thr_arm"];
const EV_SKIP: [&str; 2] = ["sr1_skip", "sr1_thr_skip"];
const EV_END: [&str; 2] = ["sr1_window_end", "sr1_thr_window_end"];
const EV_PAPER: [&str; 2] = ["sr1_paper", "sr1_thr_paper"];

#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub thr: f64, pub log_thr: f64, pub preload: String }
impl Keys {
    pub fn defaults() -> Keys { Keys { thr: sr::THR_CORE, log_thr: sr::THR_WIDE, preload: PRELOAD_DEF.into() } }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub vals: Vec<(String, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }

fn check_own(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    match k {
        K_THR | K_LOG => x.as_f64().filter(|v| v.is_finite() && *v >= 0.00001 && *v <= 0.1).map(|_| ()).ok_or_else(|| "a number 0.00001..0.1".into()),
        K_PRE | K_MODEL => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a path".into()),
        K_SHA => x.as_str().map(str::trim).filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(|_| ()).ok_or_else(|| "64 hex characters".into()),
        _ => Err("unknown".into()),
    }
}
/// the control file's SEER keys (pure: unit-tested). `cap`: the per-buy cap. Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut vals = Vec::new();
    // (dip93: + BOTH's keys)
    let all: Vec<String> = OWN.iter().map(|k| k.to_string()).chain(x90::XSUF.iter().map(|s| format!("sr1_{s}"))).chain(b93::KEYS.iter().map(|k| k.to_string())).collect();
    for k in &all {
        let kv = match o.get(k).filter(|x| !x.is_null()) {
            None => Kv::Absent,
            Some(x) => {
                let r = if OWN.contains(&k.as_str()) { check_own(k, x) } else if b93::KEYS.contains(&k.as_str()) { b93::check_own(k, x) } else { x90::xcheck(&k[4..], x, cap) };
                match r { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.clone(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } }
            }
        };
        vals.push((k.clone(), kv));
    }
    // a misspelled sr1_* key is refused aloud
    for k in o.keys() { if k.starts_with("sr1_") && !all.contains(k) { errs.push((k.clone(), format!("\"{k}\": unknown SEER key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("sr1_"));
    Ok(Ctl { mode, vals, errs, any })
}

/// one track's counters
#[derive(Clone, Debug, Default)]
pub struct TCnt {
    pub arms: u64, pub skips: BTreeMap<&'static str, u64>, pub waited: u64, pub ends: BTreeMap<&'static str, u64>, pub papers: u64, pub papers_single: u64, pub papers_lag2: u64, pub papers_holder: u64,
    /// per PKT day: (paper dumps, single-sell ones, lag-2 ones)
    pub paper_days: BTreeMap<String, (u64, u64, u64)>,
}

// ---------------------------------------------------------------------------------------------------------------- the loader thread
/// what the loader thread is asked: the file, a FIRST load (it builds the whole core) or a reload (the file for the merge), the model
/// of the run (None: resolve it now: the start's "sr1_model" keys, else the embedded one), the engine's own first fed slot
pub struct Job { pub path: String, pub first: bool, pub user: Pk, pub p: sr::Params, pub model: Option<sr::Model>, pub model_keys: (Option<String>, Option<String>), pub own_from: u64 }
#[derive(Clone, Debug)]
pub struct Hdr { pub slot: u64, pub day: i64, pub t_slot: f64, pub t_ns: u64, pub counts: serde_json::Value }
pub struct Loaded {
    pub path: String, pub mtime: Option<std::time::SystemTime>, pub first: bool, pub ms: f64, pub bytes: usize,
    /// the run's model (Err: not even the embedded one loads: SEER cannot run) and why a model FILE was refused
    pub model: std::result::Result<sr::Model, String>, pub model_err: Option<String>,
    /// dip93: the model file's date (None: the embedded model, no date in the file, a reload)
    pub mdate: Option<(f64, &'static str)>,
    /// the file's header values | why it was refused / could not be read
    pub hdr: std::result::Result<Hdr, String>,
    /// a first load: the ready core (the file's tables, or EMPTY ones); a reload: the file (its tables are merged on the main loop)
    pub core: Option<Box<sr::Core>>, pub pre: Option<Box<Preload>>,
    /// the file's ledger events (a first load: all; a reload: those before the engine's own first slot), their wallets / good wallets
    pub led: Ledger, pub taken: usize, pub good: usize,
}
/// (the run's model, why a model FILE was refused, the file's date)
type Resolved = (std::result::Result<sr::Model, String>, Option<String>, Option<(f64, &'static str)>);
fn resolve_model(keys: &(Option<String>, Option<String>)) -> Resolved {
    let emb = sr::Model::embedded;
    match keys {
        (Some(p), Some(s)) => match b93::read_model(p, s) { Ok(f) => (Ok(f.model), None, f.date), Err(e) => (emb(), Some(e), None) },
        (Some(_), None) => (emb(), Some(format!("\"{K_MODEL}\" needs \"{K_SHA}\"")), None),
        (None, Some(_)) => (emb(), Some(format!("\"{K_SHA}\" without \"{K_MODEL}\"")), None),
        (None, None) => (emb(), None, None),
    }
}
/// THE LOADER (its own thread; pure but for the two file reads): everything heavy happens here, never on the main loop
pub fn load(j: Job) -> Loaded {
    let t0 = Instant::now();
    let mtime = std::fs::metadata(&j.path).and_then(|m| m.modified()).ok();
    let (model, model_err, mdate) = match j.model { Some(m) => (Ok(m), None, None), None => resolve_model(&j.model_keys) };
    let mut bytes = 0usize;
    let pre = std::fs::read(&j.path).map_err(|e| format!("{}: {e}", j.path)).and_then(|b| { bytes = b.len(); Preload::from_bytes(&b).map_err(|e| format!("{}: {e}", j.path)) });
    let mut led = Ledger::default();
    let (mut taken, mut good) = (0usize, 0usize);
    let mut tables = sr::Tables::default();
    let hdr = match &pre {
        Ok(p) => {
            taken = p.apply_ledger(&mut led, if j.first { u64::MAX } else { j.own_from }).0;
            good = led.n_good(p.slot + arbx::dumpled::RESOLVE);
            if j.first { p.apply_tables(&mut tables, true); }
            Ok(Hdr { slot: p.slot, day: p.day, t_slot: p.t_slot, t_ns: p.t_ns, counts: p.counts_json() })
        }
        Err(e) => Err(e.clone()),
    };
    let core = match (&model, j.first) { (Ok(m), true) => Some(Box::new(sr::Core::new(j.user, j.p, m.clone(), tables))), _ => None };
    let pre = if j.first { None } else { pre.ok().map(Box::new) };
    Loaded { path: j.path, mtime, first: j.first, ms: t0.elapsed().as_secs_f64() * 1e3, bytes, model, model_err, mdate, hdr, core, pre, led, taken, good }
}
/// THE FILE's LEDGER TAKES OVER (src/seer_pre.rs apply_ledger's second half, the first half having run on the loader thread): `new`
/// holds the file's events; the running ledger's events that `keep` says are its own move in, with its pending events, its log and its
/// counters. -> the events kept. The old ledger is freed on a thread.
pub fn adopt(live: &mut Ledger, mut new: Ledger, keep: impl Fn(&Ev) -> bool) -> usize {
    let mut kept = 0usize;
    for (w, v) in live.iter() { for e in v { if keep(e) { new.push(*w, *e); kept += 1; } } }
    let st = live.st;
    new.pend = std::mem::take(&mut live.pend);
    new.newest = new.newest.max(live.newest);
    new.log = live.log.take();
    new.st.events = st.events; new.st.dropped_pending = st.dropped_pending; new.st.pruned = st.pruned;
    new.st.ovf_wallets += st.ovf_wallets; new.st.ovf_events += st.ovf_events;
    let old = std::mem::replace(live, new);
    if old.wallets() > 1024 { let _ = std::thread::Builder::new().name("sr1-free".into()).spawn(move || drop(old)); }
    kept
}

pub struct Sr1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool,
    pub k: Keys,
    pub core: Option<sr::Core>,
    /// the run's model (resolved by the first load), what the records say of it, the start's "sr1_model" / "sr1_model_sha256"
    pub model: Option<sr::Model>, pub model_info: Option<serde_json::Value>, pub model_keys: (Option<String>, Option<String>),
    /// the preload: the (path, mtime) taken last, the loader's answer, one under way, the last look at the file, the last record
    pre_at: Option<(String, Option<std::time::SystemTime>)>, pre_rx: Arc<Mutex<Option<Loaded>>>, pre_loading: bool, pre_looked: Option<Instant>, pub pre_info: Option<serde_json::Value>,
    pub pre_loads: u64, pub pre_errs: u64, pre_ok_at: Option<Instant>,
    last_status: Option<Instant>, last_retire: u64,
    /// the (token, track) whose ON state waits on a deferral block (when it began)
    defer: Vec<(Pk, usize, Instant)>,
    /// the open windows' three largest holders at their newest state (a paper dump's "seller_is_holder")
    tops: FxHashMap<(Pk, usize), [Option<Pk>; 3]>,
    rows: Vec<sr::Row>, outs: Vec<Out>,
    pub n: [TCnt; 2], pub ctl_changes: u64, pub ctl_errors: u64, pub live_refused: u64, pub retired: u64,
    /// the added work per executed tx / per slot end (microseconds; SEER's own)
    pub us_tx: Ring, pub us_slot: Ring,
    /// THE TESTS ONLY: the unix time handed to the core's clock (None: the receive time of the slot's first executed tx)
    pub t_fix: Option<f64>,
    /// dip93 BOTH (ps93_both.rs): the live window of this arm, the model file's swap and age
    pub b: b93::Bo,
}
impl Default for Sr1 {
    fn default() -> Sr1 {
        Sr1 { ctl: None, used: false, first_done: false, k: Keys::defaults(), core: None, model: None, model_info: None, model_keys: (None, None), pre_at: None, pre_rx: Arc::new(Mutex::new(None)), pre_loading: false,
            pre_looked: None, pre_info: None, pre_loads: 0, pre_errs: 0, pre_ok_at: None, last_status: None, last_retire: 0, defer: Vec::new(), tops: FxHashMap::default(), rows: Vec::new(), outs: Vec::new(),
            n: [TCnt::default(), TCnt::default()], ctl_changes: 0, ctl_errors: 0, live_refused: 0, retired: 0, us_tx: Ring::default(), us_slot: Ring::default(), t_fix: None, b: b93::Bo::new() }
    }
}
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn pkt_day(ns: u64) -> String { let (mon, day, _, _) = ps56_wf1::pkt_parts(ns / 1_000_000_000); format!("{mon:02}-{day:02}") }
fn led_json(nb: (u32, u32)) -> serde_json::Value { if nb.0 == 0 { serde_json::Value::Null } else { serde_json::json!([nb.0, nb.1]) } }
/// an f32 as the shortest decimal that reads back as the same f32 (a model input in a record)
pub fn f32j(v: f32) -> serde_json::Value {
    if !v.is_finite() { return serde_json::Value::Null; }
    if v == v.trunc() && v.abs() < 1e15 { return serde_json::json!(v as i64); }
    format!("{v}").parse::<f64>().ok().and_then(serde_json::Number::from_f64).map_or(serde_json::Value::Null, serde_json::Value::Number)
}
fn tops_json(t: &[Option<Pk>; 3]) -> serde_json::Value { serde_json::Value::Array(t.iter().map(|x| x.map_or(serde_json::Value::Null, |k| b58(&k).into())).collect()) }

impl PsLive {
    #[inline]
    pub(super) fn sr1_mode(&self) -> M3 { self.x90.arms[SR1].mode }
    /// BOUNCER's core must run (or stay) for SEER: the shared ledger's feeder
    #[inline]
    pub(super) fn sr1_needs_ledger(&self) -> bool { self.x90.arms[SR1].mode != M3::Off }
    pub(super) fn sr1_start(&mut self) {
        self.sr1 = Sr1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.sr1_ctl_check(true);
    }
    pub(super) fn sr1_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip90").is_none() { r["dip90"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn sr1_ctl_check(&mut self, force: bool) {
        // (every tick: one clock read, nothing else until the 10 s are over)
        let Some(c) = self.sr1.ctl.as_ref() else { return };
        if !(force || c.2.elapsed() >= CTL_EVERY) { return; }
        let (path, mt0) = (c.0.clone(), c.1);
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.sr1.ctl.as_mut() { c.2 = Instant::now(); }
        if force || mt != mt0 {
            if let Some(c) = self.sr1.ctl.as_mut() { c.1 = mt; }
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
            self.sr1_apply(got, &path);
        }
    }
    /// the whole state (the keys and the mode) as the records say it
    pub(super) fn sr1_state(&self) -> serde_json::Value {
        let (k, mk) = (&self.sr1.k, &self.sr1.model_keys);
        let mut j = serde_json::json!({K_MODE: self.sr1_mode().s(), K_THR: k.thr, K_LOG: k.log_thr, K_PRE: k.preload, K_MODEL: mk.0, K_SHA: mk.1});
        self.x90.arms[SR1].k.put("sr1", &mut j);
        // (dip93: its keys only while its part runs)
        if self.sr1.b.on { self.b93_put(&mut j); }
        j
    }
    pub(super) fn sr1_params(&self) -> sr::Params {
        let (k, x) = (&self.sr1.k, &self.x90.arms[SR1].k);
        sr::Params { thr: [k.log_thr, k.thr], cap: x.cap, limit: x.limit, cooldown: x.cooldown }
    }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn sr1_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(mut c) = got else { return };
        let first = !self.sr1.first_done;
        self.sr1.first_done = true;
        // the model keys: the START's values; dip93: a later change of BOTH asks for that model file (ps93_both.rs b93_swap_check: a loader
        // thread); one key alone, or a key that went away, is refused: this run's model stays
        let sval = |c: &Ctl, k: &str| c.vals.iter().find(|v| v.0 == k).and_then(|v| match &v.1 { Kv::Val(j) => j.as_str().map(|s| s.trim().to_string()), _ => None });
        if first { self.sr1.model_keys = (sval(&c, K_MODEL), sval(&c, K_SHA)); }
        else if let (Some(p), Some(s)) = (sval(&c, K_MODEL), sval(&c, K_SHA)) {
            // (the keys the start refused may name a good file by now)
            let refused = self.sr1.model_info.as_ref().is_some_and(|m| m["refused"].is_string());
            self.sr1.b.want = ((Some(&p), Some(&s)) != (self.sr1.model_keys.0.as_ref(), self.sr1.model_keys.1.as_ref()) || refused).then_some((p, s));
        } else {
            self.sr1.b.want = None;
            for (k, old) in [(K_MODEL, self.sr1.model_keys.0.clone()), (K_SHA, self.sr1.model_keys.1.clone())] {
                let now = sval(&c, k);
                let bad = c.vals.iter().any(|v| v.0 == k && v.1 == Kv::Bad);
                if !bad && now != old {
                    c.errs.push((k.to_string(), format!("\"{k}\": {} (\"{K_MODEL}\" and \"{K_SHA}\" change together: this run's model stays)", now.map_or("absent".to_string(), |s| format!("\"{s}\"")))));
                    if let Some(v) = c.vals.iter_mut().find(|v| v.0 == k) { v.1 = Kv::Bad; }
                }
            }
        }
        // sr1_log_thr <= sr1_thr (the would-window is the wider one)
        let fval = |c: &Ctl, k: &str, old: f64, def: f64| c.vals.iter().find(|v| v.0 == k).map_or(def, |v| match &v.1 { Kv::Val(j) => j.as_f64().unwrap_or(def), Kv::Bad => old, Kv::Absent => def });
        let (thr, lthr) = (fval(&c, K_THR, self.sr1.k.thr, sr::THR_CORE), fval(&c, K_LOG, self.sr1.k.log_thr, sr::THR_WIDE));
        if lthr > thr {
            c.errs.push((K_LOG.to_string(), format!("\"{K_LOG}\": {lthr} (above \"{K_THR}\" {thr}: the would-window's threshold is the lower one)")));
            if let Some(v) = c.vals.iter_mut().find(|v| v.0 == K_LOG) { v.1 = Kv::Bad; }
        }
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.sr1.used = true; }
        if !self.sr1.used { return; }
        for (k, e) in c.errs.clone() {
            self.sr1.ctl_errors += 1;
            self.sr1_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip90: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.sr1_state();
        // absent = default, a value = it, bad = the old value stays
        let (old_k, old_x) = (self.sr1.k.clone(), self.x90.arms[SR1].k.clone());
        // dip93: BOTH's part runs once one of its keys is there or live is asked for, until "sr1" is off again; then the common keys' defaults are its own
        let off = matches!(c.mode, Kv::Absent | Kv::Val(M3::Off)) || (c.mode == Kv::Bad && self.sr1_mode() == M3::Off);
        self.sr1.b.on = !off && (self.sr1.b.on || c.mode == Kv::Val(M3::Live) || b93::any_key(&c.vals) || self.fs98_asks());
        let (mut k, mut xk) = (Keys::defaults(), if self.sr1.b.on { b93::xkeys() } else { x90::XKeys::defaults(3) });
        for (key, v) in &c.vals {
            let own = OWN.contains(&key.as_str());
            match v {
                Kv::Val(j) if own => match key.as_str() { K_THR => k.thr = j.as_f64().unwrap(), K_LOG => k.log_thr = j.as_f64().unwrap(), K_PRE => k.preload = j.as_str().unwrap().trim().into(), _ => {} },
                Kv::Val(j) => x90::xapply(&mut xk, &key[4..], j),
                Kv::Bad if own => match key.as_str() { K_THR => k.thr = old_k.thr, K_LOG => k.log_thr = old_k.log_thr, K_PRE => k.preload = old_k.preload.clone(), _ => {} },
                Kv::Bad => x90::xkeep(&mut xk, &old_x, &key[4..]),
                Kv::Absent => {}
            }
        }
        // (a refused sr1_log_thr whose old value is above the new sr1_thr: never above it)
        if k.log_thr > k.thr { k.log_thr = k.thr; }
        // dip93: thresholds written with new model keys belong to that model: they wait for it
        self.sr1.b.want_thr = self.sr1.b.want.is_some().then_some((k.thr, k.log_thr));
        if self.sr1.b.want.is_some() { k.thr = old_k.thr; k.log_thr = old_k.log_thr; }
        self.sr1.k = k;
        self.x90.arms[SR1].k = xk;
        self.b93_keys(&c.vals);
        // dip93: LIVE (ps93_both.rs): held when the run's first read finds it, held after a budget, refused where it cannot be (the arm acts as log)
        let x = &mut self.x90.arms[SR1];
        let (was_mode, mut held_now) = (x.mode, false);
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => x.mode };
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held || x.budget.is_some() { want = M3::Log; } }
            Kv::Bad => {}
            _ => { x.held = false; x.budget = None; }
        }
        if let Some((e, w)) = (c.mode == Kv::Val(M3::Live)).then(|| self.b93_live_no()).flatten() {
            want = M3::Log;
            self.sr1.live_refused += 1;
            self.sr1_out(false, serde_json::json!({"key": K_MODE, "err": e, "kept": "log", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip93: \"{K_MODE}\" live REFUSED ({w}): stays log"));
        }
        self.x90.arms[SR1].mode = want;
        if held_now {
            self.sr1_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip93: \"{K_MODE}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        if was_mode == M3::Live && want != M3::Live { self.x90_end_live(SR1, "sr1_mode"); }
        if want == M3::Off {
            // off: the windows end, nothing runs; BOUNCER's core goes too when it ran only as SEER's ledger feeder
            if self.sr1.core.is_some() { self.sr1_end_all("stopped"); }
            self.sr1.core = None; self.sr1.pre_at = None; self.sr1.defer.clear(); self.sr1.tops.clear();
            if self.bn1.feeder { self.bn1.core = None; self.bn1.feeder = false; self.bn1.fed_from = 0; }
            self.sr1.b.want = None; self.sr1.b.want_thr = None;
        } else {
            let p = self.sr1_params();
            if let Some(core) = self.sr1.core.as_mut() { core.p = p; }
            self.sr1_preload_check(true);
        }
        self.b93_sync(path);
        self.sr1_said(was, path);
        // dip93: BOTH asked live: RECON's live run ends (one rival-following arm)
        if c.mode == Kv::Val(M3::Live) && self.x90.arms[super::ps90_x::REC1].mode == M3::Live { self.rec1_yield(path, true); }
    }
    /// the change record and line of what the keys (or, dip93, a new model file) moved
    pub(super) fn sr1_said(&mut self, was: serde_json::Value, path: &str) {
        let now_s = self.sr1_state();
        if now_s != was {
            self.sr1.ctl_changes += 1;
            let (mut ch, mut old) = (serde_json::json!({}), serde_json::json!({}));
            let mut txt: Vec<String> = Vec::new();
            for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
            let m = self.sr1_meaning();
            self.sr1_out(true, serde_json::json!({"dip90": ch, "was": {"dip90": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip90: {} ({path}) | {m}", txt.join(", ")));
        }
    }
    fn sr1_meaning(&self) -> String {
        let (x, k) = (&self.x90.arms[SR1], &self.sr1.k);
        match x.mode {
            M3::Off => format!("{NAME} OFF: nothing"),
            _ if self.sr1.b.on => format!("{NAME}'s two would-window tracks run beside it (score >= {} / >= {}; papered at {:.3} SOL); tables preload {}{} | {}", k.log_thr, k.thr, x.k.size as f64 / 1e9, k.preload,
                if self.sr1.core.is_none() { " (loading)" } else { "" }, self.b93_meaning()),
            _ => format!("{NAME} LOG (its live window is BOTH's: dip93): the frozen model scores a followed token's state at the end of each traded slot with a holder able to drop the price >= 12% alone; score >= {} -> a would-window (cap {} slots, limit {:.0}% price drop; papered at {:.3} SOL), score >= {} -> the window live would arm (recorded) | nothing is sent | tables preload {}{}",
                k.log_thr, x.k.cap, x.k.limit * 100.0, x.k.size as f64 / 1e9, k.thr, k.preload, if self.sr1.core.is_none() { " (loading)" } else { "" }),
        }
    }

    // ---- the preload and the model ----
    /// the file is (re)read on the loader thread when the arm is on and its path or mtime is new (`force`: look now; else every ~10 s)
    fn sr1_preload_check(&mut self, force: bool) {
        if self.sr1_mode() == M3::Off || self.sr1.pre_loading { return; }
        if !force && self.sr1.pre_looked.is_some_and(|t| t.elapsed() < CTL_EVERY) { return; }
        self.sr1.pre_looked = Some(Instant::now());
        let path = self.sr1.k.preload.clone();
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.sr1.pre_at.as_ref().is_some_and(|a| a.0 == path && a.1 == mt) { return; }
        // a first load builds the whole core (also when the tables in memory are still the empty ones of a missing / refused file)
        let first = self.sr1.core.as_ref().is_none_or(|c| !c.tables.loaded);
        let job = Job { path, first, user: self.user, p: self.sr1_params(), model: self.sr1.model.clone(), model_keys: self.sr1.model_keys.clone(), own_from: if self.bn1.fed_from > 0 { self.bn1.fed_from } else { u64::MAX } };
        self.sr1.pre_loading = true;
        let slot = self.sr1.pre_rx.clone();
        let (jp, jf) = (job.path.clone(), job.first);
        let spawned = std::thread::Builder::new().name("sr1-preload".into()).spawn(move || { let l = load(job); *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(l); });
        if spawned.is_err() {
            // no thread: nothing was read; the next look tries again
            self.sr1.pre_loading = false;
            self.line(format!("  {NAME} TABLES: no loader thread for {jp} (first {jf}): tried again at the next look"));
        }
    }
    /// the loader's answer. A first load: the finished core is taken (the file's tables, or EMPTY ones when it is missing / refused),
    /// the file's ledger events go into the shared ledger. A reload: the tables are merged, the ledger takes the file's older events
    pub(super) fn sr1_preload_take(&mut self) {
        if !self.sr1.pre_loading { return; }
        let Some(l) = self.sr1.pre_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.sr1.pre_loading = false;
        if self.sr1_mode() == M3::Off { return; }
        let t0 = Instant::now();
        let now = arbx::feeds::clock::now_ns();
        self.sr1.pre_at = Some((l.path.clone(), l.mtime));
        self.sr1.pre_loads += 1;
        // the model: once
        if self.sr1.model.is_none() && self.sr1.model_info.is_none() {
            let keys = self.sr1.model_keys.clone();
            let info = match &l.model {
                Ok(m) => serde_json::json!({"ok": true, "embedded": m.embedded, "name": m.name, "sha256": m.sha256, "trees": m.trees(), "inputs": sr::NF, "path": if m.embedded { None } else { keys.0.clone() }, "refused": l.model_err}),
                Err(e) => serde_json::json!({"ok": false, "err": e}),
            };
            if let Some(e) = &l.model_err {
                self.sr1.ctl_errors += 1;
                self.sr1_out(false, serde_json::json!({"key": K_MODEL, "err": e, "kept": "the embedded model", "path": keys.0}), format!("  PRESEND LIVE LEDGER MODES dip90: \"{K_MODEL}\" REFUSED ({e}): the embedded model stays"));
            }
            match &l.model {
                Ok(m) => self.line(format!("  {NAME} MODEL: {} ({} trees, {} inputs, sha256 {})", if m.embedded { format!("embedded {}", m.name) } else { format!("the file {} ({})", keys.0.clone().unwrap_or_default(), m.name) }, m.trees(), sr::NF, m.sha256)),
                Err(e) => self.line(format!("  {NAME} MODEL NOT loaded ({e}): {NAME} cannot run")),
            }
            let mut r = info.clone(); r["ev"] = "sr1_model".into(); r["name"] = NAME.into(); r["t"] = now.into();
            self.rec(r);
            self.sr1.model_info = Some(info);
            self.sr1.model = l.model.clone().ok();
            self.sr1.b.date = l.mdate;
        }
        let file_slot = l.hdr.as_ref().map_or(0, |h| h.slot);
        let (mut kept, mut created) = (0usize, false);
        let ok = l.hdr.is_ok();
        let in_use;
        if l.first {
            let Some(core) = l.core else { self.sr1.pre_info = Some(serde_json::json!({"ok": false, "path": l.path, "err": "no model", "in_use": false})); return };
            // a core that ran on empty tables starts again with the file's
            if self.sr1.core.is_some() { self.sr1_end_all("stopped"); self.sr1.defer.clear(); self.sr1.tops.clear(); }
            in_use = false;
            // THE SHARED LEDGER: BOUNCER's core holds it; none yet: one is made (SEER's silent feeder while "bn1" is off)
            match self.bn1.core.as_mut() {
                Some(c) => { if ok { kept = adopt(&mut c.led, l.led, |e| e.slot > file_slot); } }
                None => {
                    let off = self.bn1_mode() == M3::Off;
                    let p = if off { bn::Params::default() } else { self.bn1_params() };
                    self.bn1.core = Some(bn::Core::new(self.user, p, l.led));
                    self.bn1.feeder = off; self.bn1.fed_from = 0;
                    created = true;
                }
            }
            let mut core = *core;
            core.p = self.sr1_params();
            // dip93: a model that was swapped in while this core was built; the decisions of every traded slot while BOTH runs
            if let Some(m) = self.sr1.model.as_ref().filter(|m| m.sha256 != core.model.sha256) { core.model = m.clone(); }
            if self.sr1.b.core.is_some() { core.decs = Some(Vec::new()); }
            self.sr1.core = Some(core);
            self.sr1.last_retire = 0;
        } else {
            in_use = true;
            if let (Some(pre), Some(core)) = (l.pre.as_ref(), self.sr1.core.as_mut()) {
                pre.apply_tables(&mut core.tables, false);
                let own_from = if self.bn1.fed_from > 0 { self.bn1.fed_from } else { u64::MAX };
                if let Some(c) = self.bn1.core.as_mut() { kept = adopt(&mut c.led, l.led, |e| e.slot >= own_from || e.slot > file_slot); }
            }
        }
        self.b93_hold(true);
        let apply_ms = t0.elapsed().as_secs_f64() * 1e3;
        let cur = self.sh.cur_slot();
        let info = match &l.hdr {
            Ok(h) => {
                self.sr1.pre_ok_at = Some(Instant::now());
                let wallets = h.counts["wallets"].clone();
                self.line(format!("  {NAME} TABLES {}: PKT day {} slot {} ({} ledger events of {} wallets, {} good; {} dip-buy wallets, {} creators, {} listed bots) from {} ({} bytes; read + built in {:.0} ms on the loader thread, taken in {:.2} ms)",
                    if l.first { "loaded" } else { "RELOADED" }, h.day, h.slot, h.counts["events"], wallets, l.good, h.counts["dip_wallets"], h.counts["creators"], h.counts["r83"], l.path, l.bytes, l.ms, apply_ms));
                serde_json::json!({"ok": true, "path": l.path, "first": l.first, "day": h.day, "slot": h.slot, "t_slot": h.t_slot, "made_t": h.t_ns, "age_slots": cur.saturating_sub(h.slot), "counts": h.counts,
                    "wallets": wallets, "events": h.counts["events"], "good": l.good, "ledger": {"taken": l.taken, "kept": kept, "feeder_made": created}, "bytes": l.bytes, "load_ms": r4(l.ms), "apply_ms": r4(apply_ms),
                    "rule": Preload::rule_json()})
            }
            Err(e) => {
                self.sr1.pre_errs += 1;
                self.line(format!("  {NAME} TABLES NOT {} ({e}): {}", if l.first { "loaded" } else { "reloaded" },
                    if in_use { "the tables in memory stay" } else { "EMPTY tables (the day-table, creator and listed-bot inputs read as nothing; the ledger inputs as the ledger in memory): SEER stays in LOG" }));
                serde_json::json!({"ok": false, "path": l.path, "first": l.first, "err": e, "in_use": in_use, "wallets": 0, "events": 0, "ledger": {"taken": 0, "kept": kept, "feeder_made": created}, "load_ms": r4(l.ms), "apply_ms": r4(apply_ms)})
            }
        };
        let mut r = info.clone(); r["ev"] = "sr1_preload".into(); r["name"] = NAME.into(); r["loads"] = self.sr1.pre_loads.into(); r["t"] = now.into();
        self.rec(r);
        // a refused reload does not replace what the status says of the tables in use
        if ok || !in_use || self.sr1.pre_info.is_none() { self.sr1.pre_info = Some(info); }
    }

    // ---- the feed ----
    /// ONE EXECUTED TX, at the END of on_exec, after BOUNCER's hook (the shared ledger's clock and this tx's dumps are in): the slot
    /// clock when the feed entered a new slot (the states and scores of the tokens that traded, the windows), then this tx's creates
    /// (every one: the creator history) and trade events (per token, in the tx's order)
    pub(super) fn sr1_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(mut core) = self.sr1.core.take() else { return };
        let t0 = Instant::now();
        let mut outs = std::mem::take(&mut self.sr1.outs);
        let mut rows = std::mem::take(&mut self.sr1.rows);
        let slot_end = a.slot > core.clock;
        if let Some(led) = self.bn1.core.as_ref().map(|c| &c.led) {
            if slot_end { core.clock(a.slot, self.sr1.t_fix.unwrap_or(a.t_rx as f64 / 1e9), led, &mut outs); }
            if x.ok {
                for c in &x.creates { core.create(c.mint, a.slot, x.index as u32, c.creator, !x.mayhem && self.det.followed(&c.mint)); }
                for (i, e) in x.trades.iter().enumerate() {
                    if x.trades[..i].iter().any(|p| p.mint == e.mint) { continue; }
                    if !self.det.followed(&e.mint) {
                        // a token the detector does not follow (a mayhem launch, a non-standard curve, forgotten): the creator history only
                        if core.tracked(&e.mint) { core.drop_mint(&e.mint, &mut outs); }
                        for t in x.trades[i..].iter().filter(|t| t.mint == e.mint) { core.other(&e.mint, &t.user); }
                        continue;
                    }
                    rows.clear();
                    rows.extend(x.trades[i..].iter().filter(|t| t.mint == e.mint).map(|t| sr::Row { user: t.user, buy: t.buy, tok: t.tok, vsol: t.vsol, vtok: t.vtok, fbps: t.fbps as u32, cbps: t.cbps as u32 }));
                    core.tx(&e.mint, a.slot, x.index as u32, &rows, led, &mut outs);
                }
            }
        }
        self.sr1.core = Some(core);
        self.sr1.rows = rows;
        if !outs.is_empty() { for o in outs.drain(..) { self.sr1_on_out(o, launch_of, reactive_open); } }
        self.sr1.outs = outs;
        // the states that wait on a deferral block: open when it cleared (while still inside their cap)
        if !self.sr1.defer.is_empty() { self.sr1_defer_retry(launch_of, reactive_open); }
        let us = t0.elapsed().as_secs_f64() * 1e6;
        if slot_end { self.sr1.us_slot.add(us as f32); } else { self.sr1.us_tx.add(us as f32); }
        // dip93 BOTH: LAST: this tx's new decisions, the looks of our slot and the next (one branch while the part does not run)
        if self.sr1.b.core.is_some() { self.b93_exec(launch_of, reactive_open); }
        // dip98: the flags of the open T2 / RE-ARM windows, behind BOTH's looks (one branch without its keys)
        if self.bh90.fs98.eff.0 != M3::Off { self.fs98_exec(); }
    }
    fn sr1_defer_retry(&mut self, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let list = std::mem::take(&mut self.sr1.defer);
        for (mint, tr, at) in list {
            let Some(st) = self.sr1.core.as_ref().and_then(|c| c.pending(&mint, tr)).copied() else { continue };
            if !self.sr1_try_open(mint, tr, &st, Some(at), launch_of, reactive_open) { self.sr1.defer.push((mint, tr, at)); }
        }
    }
    fn sr1_on_out(&mut self, o: Out, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        match o {
            Out::Cand { mint, tr, st } => { if !self.sr1_try_open(mint, tr, &st, None, launch_of, reactive_open) && !self.sr1.defer.iter().any(|d| d.0 == mint && d.1 == tr) { self.sr1.defer.push((mint, tr, Instant::now())); } }
            Out::Stay { mint, tr, st, .. } => { self.sr1.tops.insert((mint, tr), st.top); }
            Out::End { mint, tr, win, why, slot } => self.sr1_end_rec(mint, tr, win, why, slot),
            Out::Paper(p) => self.sr1_paper_rec(p),
        }
    }
    /// the other state arm with a would-window on the token (Some only while SEER runs): on BOUNCER's arm record
    pub(super) fn sr1_also(&self, mint: &Pk) -> Option<serde_json::Value> {
        let c = self.sr1.core.as_ref()?;
        Some(if c.window(mint, sr::LOG).is_some() || c.window(mint, sr::LIVE).is_some() { serde_json::json!(["sr1"]) } else { serde_json::json!([]) })
    }
    /// an ON state of a track with no window: the gate, then the would-window. -> false: it keeps waiting
    fn sr1_try_open(&mut self, mint: Pk, tr: usize, st: &sr::State, waited: Option<Instant>, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> bool {
        let t = arbx::feeds::clock::now_ns();
        let mode = self.sr1_mode().s();
        // (dip93: BOTH's own live window on the token does not stop these would-windows)
        if let Err((why, keep, det)) = self.x90_gate_over(SR1, &mint, st.slot, st.vsol, false, launch_of, reactive_open) {
            let new = self.sr1.core.as_mut().is_some_and(|c| c.deny(&mint, tr, why, keep));
            if new {
                *self.sr1.n[tr].skips.entry(why).or_default() += 1;
                self.rec(serde_json::json!({"ev": EV_SKIP[tr], "name": NAME, "mode": mode, "track": sr::TRACKS[tr], "mint": b58(&mint), "why": why, "detail": det, "waits": keep, "slot": st.slot, "score": st.score,
                    "np12": st.np12, "age": st.age, "vsol": st.vsol, "t": t}));
            }
            return !keep;
        }
        let Some(w) = self.sr1.core.as_mut().and_then(|c| c.open(&mint, tr)) else { return true };
        self.sr1.n[tr].arms += 1;
        self.sr1.tops.insert((mint, tr), st.top);
        let waited_ms = waited.map(|a| a.elapsed().as_secs_f64() * 1e3);
        if waited.is_some() { self.sr1.n[tr].waited += 1; }
        let xk = self.x90.arms[SR1].k.clone();
        let k = xk.k.unwrap_or_else(|| self.d61_rearm_k());
        let would = serde_json::json!({"age_slots": st.age, "young_age": st.age < self.cfg.min_age_slots, "create_slot": st.age == 0});
        let rival = self.sr1_rival(&mint, st.slot + 1);
        // the other state arm's would-window on the token (BOUNCER's hook ran first: a window it opened at this slot end is there)
        let also = if !self.bn1.feeder && self.bn1.core.as_ref().is_some_and(|c| c.window(&mint).is_some()) { serde_json::json!(["bn1"]) } else { serde_json::json!([]) };
        let mut r = serde_json::json!({"ev": EV_ARM[tr], "name": NAME, "mode": mode, "track": sr::TRACKS[tr], "mint": b58(&mint), "cw": w.id, "dec_slot": st.slot, "dec_idx": st.idx, "armed_slot": w.armed_slot,
            "en_slot": w.en_slot(), "score": st.score, "thr": w.x.p.thr[tr], "thr_log": w.x.p.thr[sr::LOG], "thr_live": w.x.p.thr[sr::LIVE], "on": {"log": st.on[sr::LOG], "live": st.on[sr::LIVE]}, "np12": st.np12,
            "age": st.age, "top": tops_json(&st.top), "cap": w.cap, "limit": w.limit, "size": xk.size, "k": k, "vsol": st.vsol, "vtok": st.vtok, "w": null, "waited_ms": waited_ms, "would": would,
            "rival_gate": rival, "also": also, "caps": {"max_vsol": xk.max_vsol.map(|v| v as f64 / 1e9), "max_age": xk.max_age}, "x": st.x.iter().map(|v| f32j(*v)).collect::<Vec<_>>(), "t": t});
        if let Some(j) = self.bd_json_ra(&mint, st.slot) { r["botdepth"] = j; }
        self.rec(r);
        true
    }
    /// the rival gate's verdict on this token now (None: the run's gate is off): recorded, never a decision here
    fn sr1_rival(&self, mint: &Pk, slot: u64) -> Option<serde_json::Value> {
        let snap = self.rg49_snap(mint, true);
        psrival49::peek(&self.sh.rg, &snap, slot, arbx::fast::mono_ns()).map(|v| v.json())
    }
    /// a window ended: sr1_window_end (the common paper's record) / sr1_thr_window_end
    fn sr1_end_rec(&mut self, mint: Pk, tr: usize, win: sr::SWin, why: &'static str, slot: u64) {
        *self.sr1.n[tr].ends.entry(why).or_default() += 1;
        self.sr1.tops.remove(&(mint, tr));
        let clock = self.sr1.core.as_ref().map_or(slot, |c| c.clock);
        // the slots it was armed in: from its opening to the last slot before the state that ended it
        let hi = if why == "off" { clock.saturating_sub(1) } else { slot }.max(win.armed_slot);
        let xk = &self.x90.arms[SR1].k;
        let (k, size) = (xk.k.unwrap_or_else(|| self.d61_rearm_k()), xk.size);
        self.rec(serde_json::json!({"ev": EV_END[tr], "name": NAME, "mode": self.sr1_mode().s(), "track": sr::TRACKS[tr], "mint": b58(&mint), "cw": win.id, "w": null, "why": why, "slot": slot, "dec_slot": win.open_slot,
            "lo": win.armed_slot, "hi": hi, "states": win.states, "last_on": win.last_on, "papers": win.papers, "k": k, "size": size, "drop": win.limit, "cap": win.cap, "score0": win.x.score0,
            "score_max": win.x.score_max, "score_last": win.x.score_last, "core_states": win.x.core_states, "t": arbx::feeds::clock::now_ns()}));
    }
    fn sr1_paper_rec(&mut self, p: sr::Paper) {
        let t = arbx::feeds::clock::now_ns();
        let holder = self.sr1.tops.get(&(p.mint, p.tr)).is_some_and(|t| t.contains(&Some(p.seller)));
        let n = &mut self.sr1.n[p.tr];
        n.papers += 1; if p.single { n.papers_single += 1; } if p.single && p.lag2 { n.papers_lag2 += 1; } if holder { n.papers_holder += 1; }
        let d = n.paper_days.entry(pkt_day(t)).or_default(); d.0 += 1; if p.single { d.1 += 1; } if p.single && p.lag2 { d.2 += 1; }
        let rival = self.sr1_rival(&p.mint, p.slot);
        // "kind": single = this one sell tx dropped the price >= the limit (the research's dip); slide = a run of smaller sells did (part 4);
        // "seller_is_holder": the seller is one of the token's three largest holders at the window's newest state
        self.rec(serde_json::json!({"ev": EV_PAPER[p.tr], "name": NAME, "track": sr::TRACKS[p.tr], "mint": b58(&p.mint), "cw": p.w, "w": null, "slot": p.slot, "idx": p.idx, "seller": b58(&p.seller),
            "kind": if p.single { "single" } else { "slide" }, "drop": r6(p.drop), "cum_drop": r6(p.cum_drop), "behind": p.behind.json(), "sold_pct": r4(p.sold_pct as f64), "vpre": p.vpre, "vpost": p.vpost,
            "seller_is_holder": holder, "seller_led": led_json((p.seller_n, p.seller_b)), "dec_slot": p.open_slot, "st1": p.st1, "st2": p.st2, "lag2": p.lag2, "nth": p.nth, "score": p.score,
            "bots": self.bd_list_depth(&p.mint, p.slot), "rival_gate": rival, "t": t}));
    }
    /// every window ends (the stop, the arm going off)
    pub(super) fn sr1_end_all(&mut self, why: &'static str) {
        self.b93_end_all(why);
        let Some(core) = self.sr1.core.as_mut() else { return };
        if core.open_windows(sr::LOG) + core.open_windows(sr::LIVE) == 0 { return; }
        let mut outs = Vec::new();
        for tr in 0..2 { core.end_all(tr, why, &mut outs); }
        for o in outs { if let Out::End { mint, tr, win, why, slot } = o { self.sr1_end_rec(mint, tr, win, why, slot); } }
    }
    /// a T2 / re-arm window armed on `mint`: SEER's would-windows on it end "superseded"
    pub(super) fn sr1_superseded(&mut self, mint: &Pk) {
        self.b93_superseded(mint);
        let Some(core) = self.sr1.core.as_mut() else { return };
        if core.window(mint, sr::LOG).is_none() && core.window(mint, sr::LIVE).is_none() { return; }
        let mut outs = Vec::new();
        for tr in 0..2 { core.end(mint, tr, "superseded", &mut outs); }
        for o in outs { if let Out::End { mint, tr, win, why, slot } = o { self.sr1_end_rec(mint, tr, win, why, slot); } }
    }

    // ---- the clock, the status ----
    pub(super) fn sr1_tick(&mut self, _slot_now: u64) {
        self.sr1_ctl_check(false);
        if !self.sr1.used { return; }
        self.sr1_preload_take();
        self.sr1_preload_check(false);
        // dip93: a new model file, the model's age, BOTH's results and status
        self.b93_tick();
        if self.sr1.core.is_some() {
            // the tokens the detector forgot leave the core; while BOUNCER's core runs only as the feeder: its tokens and the ledger's old events too
            let clock = self.sr1.core.as_ref().map_or(0, |c| c.clock);
            if clock >= self.sr1.last_retire + RETIRE_SLOTS {
                self.sr1.last_retire = clock;
                let (core, det) = (self.sr1.core.as_mut().unwrap(), &self.det);
                self.sr1.retired += core.retire(|m| det.followed(m)) as u64;
                if self.bn1.feeder { if let Some(b) = self.bn1.core.as_mut() { b.retire(|m| det.followed(m)); b.led.prune(clock); } }
            }
        }
        if self.sr1.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.sr1.last_status = Some(Instant::now()); self.sr1_status_rec(); }
    }
    /// why the status is not a plain "running" (None: the tables are loaded and the core runs)
    fn sr1_note(&self) -> Option<String> {
        match self.sr1.core.as_ref() {
            None if self.sr1_mode() == M3::Off => None,
            None if self.sr1.model_info.as_ref().is_some_and(|m| m["ok"] == false) => Some("NO MODEL: nothing runs".into()),
            None => Some("TABLES loading: nothing runs yet".into()),
            Some(c) if !c.tables.loaded => Some(format!("EMPTY TABLES ({}): the day-table / creator / listed-bot inputs read as nothing",
                self.sr1.pre_info.as_ref().and_then(|p| p["err"].as_str()).unwrap_or("no preload"))),
            Some(_) => None,
        }
    }
    fn sr1_track_json(&self, tr: usize) -> serde_json::Value {
        let (n, c) = (&self.sr1.n[tr], self.sr1.core.as_ref());
        serde_json::json!({"windows": n.arms, "open": c.map_or(0, |c| c.open_windows(tr)), "waiting": self.sr1.defer.iter().filter(|d| d.1 == tr).count(), "armed_after_waiting": n.waited, "not_armed": n.skips,
            "ends": n.ends, "papers": n.papers, "papers_single": n.papers_single, "papers_slide": n.papers - n.papers_single, "papers_lag2": n.papers_lag2, "papers_by_holder": n.papers_holder})
    }
    fn sr1_core_json(&self) -> Option<serde_json::Value> {
        let c = self.sr1.core.as_ref()?;
        let led = self.bn1.core.as_ref().map(|b| &b.led);
        Some(serde_json::json!({"tokens": c.tokens(), "wallets": c.wallets(), "txs": c.n.txs, "rows": c.n.rows, "events": led.map_or(0, |l| l.st.events), "states": c.n.states, "cands": c.n.cands, "on": c.n.on[sr::LOG],
            "on_thr": c.n.on[sr::LIVE], "windows": c.n.windows[sr::LOG], "windows_thr": c.n.windows[sr::LIVE], "creates": c.n.creates, "breaks": c.n.breaks, "init_bad": c.n.init_bad, "late": c.n.late, "untracked": c.n.untracked,
            "dip_buys": c.n.dip_buys, "day_rolls": c.n.day_rolls, "p7_short": c.n.p7_short, "retired": self.sr1.retired, "day": c.tables.days.cur, "creators": c.tables.cr.m.len(), "listed_bots": c.tables.r83.len()}))
    }
    /// the bounds' counts (a create not taken, a token that stopped giving states, a list cap): "evictions"
    fn sr1_evict_json(&self) -> Option<serde_json::Value> {
        let n = &self.sr1.core.as_ref()?.n;
        Some(serde_json::json!({"ovf_tokens": n.ovf_tokens, "ovf_wal_tok": n.ovf_wal_tok, "ovf_rows": n.ovf_rows, "ovf_h05": n.ovf_h05, "ovf_h2": n.ovf_h2, "ovf_lst": n.ovf_lst, "ovf_dip": n.ovf_dip,
            "max_wal_tok": n.max_wal_tok, "retired": self.sr1.retired}))
    }
    fn sr1_status_rec(&mut self) {
        let b = &self.sr1;
        let x = &self.x90.arms[SR1];
        let c = b.core.as_ref();
        let (tx, sl) = (b.us_tx.pct(), b.us_slot.pct());
        let (n, nt) = (&b.n[sr::LOG], &b.n[sr::LIVE]);
        let led = c.and_then(|_| self.bn1.core.as_ref()).map(|bc| serde_json::json!({"wallets": bc.led.wallets(), "events": bc.led.events(), "good": self.bn1.good, "pending": bc.led.pend.len(), "newest": bc.led.newest,
            "seen": bc.led.st.events, "resolved": bc.led.st.resolved, "feeder": self.bn1.feeder, "fed_from": self.bn1.fed_from}));
        let note = self.sr1_note();
        let pre_age = b.pre_ok_at.map(|t| t.elapsed().as_secs());
        // the tables' age: slots since the file's own slot (the day tables before the file's day are as old as that)
        let pre_slots = b.pre_info.as_ref().filter(|p| p["ok"] == true).and_then(|p| p["slot"].as_u64()).map(|s| self.sh.cur_slot().saturating_sub(s));
        let open = |tr: usize| c.map_or(0, |c| c.open_windows(tr));
        let waiting = |tr: usize| b.defer.iter().filter(|d| d.1 == tr).count();
        let mut feed = serde_json::Value::Null;
        if self.bn1.feeder { let (ft, fs) = (self.bn1.us_tx.pct(), self.bn1.us_slot.pct()); feed = serde_json::json!({"tx_p50": ft.0, "tx_p99": ft.1, "slot_end_p50": fs.0, "slot_end_p99": fs.1}); }
        let j = serde_json::json!({"ev": "sr1_status", "name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "live_refused": if self.sr1.b.used { None } else { Some(LIVE_REFUSED) }, "live_asked": b.live_refused, "note": note, "preload": b.pre_info,
            "preload_loads": b.pre_loads, "preload_errs": b.pre_errs, "preload_age_s": pre_age, "preload_age_slots": pre_slots, "model": b.model_info, "ledger": led, "core": self.sr1_core_json(),
            "windows": n.arms, "open": open(sr::LOG), "waiting": waiting(sr::LOG), "armed_after_waiting": n.waited, "not_armed": n.skips, "ends": n.ends,
            "paper": {"dumps": n.papers, "single": n.papers_single, "slide": n.papers - n.papers_single, "lag2": n.papers_lag2, "by_holder": n.papers_holder,
                "days": n.paper_days.iter().map(|(d, v)| (d.clone(), serde_json::json!({"dumps": v.0, "single": v.1, "lag2": v.2}))).collect::<serde_json::Map<_, _>>()},
            "at_thr": self.sr1_track_json(sr::LIVE), "evictions": self.sr1_evict_json(), "live": x.live_json(),
            "speed_us": {"tx_p50": tx.0, "tx_p99": tx.1, "slot_end_p50": sl.0, "slot_end_p99": sl.1}, "ledger_feed_us": feed, "keys": self.sr1_state(), "t": arbx::feeds::clock::now_ns()});
        let ev = self.sr1_evict_json();
        let evs = ev.as_ref().map_or(0, |e| ["ovf_tokens", "ovf_wal_tok", "ovf_rows"].iter().map(|k| e[*k].as_u64().unwrap_or(0)).sum::<u64>());
        let line = format!("SR1 status: {}{}{} | tables {} | tokens {} states {} candidates {} ON {} (at sr1_thr {}) | would-windows {} (open {}, waiting {}) at sr1_thr {} (open {}) | paper dumps {} (single {}, lag-2 {}) at sr1_thr {} (single {}){} | bounds hit {} | added work p50 / p99: {:.1} / {:.1} us per tx, {:.1} / {:.1} us per slot end",
            x.mode.s().to_uppercase(), if self.sr1.b.used { " (its live window: BOTH)" } else { " (live refused: a LOG-ONLY build)" }, note.as_ref().map(|s| format!(" | {s}")).unwrap_or_default(),
            b.pre_info.as_ref().filter(|p| p["ok"] == true).map_or_else(|| "none".to_string(), |p| format!("day {} slot {} (loads {})", p["day"], p["slot"], b.pre_loads)),
            c.map_or(0, |c| c.tokens()), c.map_or(0, |c| c.n.states), c.map_or(0, |c| c.n.cands), c.map_or(0, |c| c.n.on[sr::LOG]), c.map_or(0, |c| c.n.on[sr::LIVE]),
            n.arms, open(sr::LOG), waiting(sr::LOG), nt.arms, open(sr::LIVE), n.papers, n.papers_single, n.papers_lag2, nt.papers, nt.papers_single,
            if n.skips.is_empty() { String::new() } else { format!(" | not armed {:?}", n.skips) }, evs, tx.0, tx.1, sl.0, sl.1);
        self.rec(j);
        self.line(line);
    }
    /// the filter state's part (only once the arm was used)
    pub(super) fn sr1_fs(&self) -> Option<serde_json::Value> { self.sr1.used.then(|| self.sr1_state()) }
    /// the 60 s status line's part ("" until the arm was used)
    pub(super) fn sr1_status(&self) -> String {
        if !self.sr1.used { return String::new(); }
        let (n, nt) = (&self.sr1.n[sr::LOG], &self.sr1.n[sr::LIVE]);
        format!(" | SR1 {}: windows {} papers {} at thr {} / {}", self.sr1_mode().s().to_uppercase(), n.arms, n.papers, nt.arms, nt.papers)
    }
    /// run_end's part (None until the arm was used)
    pub(super) fn sr1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.sr1.used { return None; }
        if self.sr1.core.is_some() { self.sr1_end_all("stopped"); }
        // dip93: the live windows whose landings were still awaited
        self.b93_lands(true);
        let b = &self.sr1;
        let x = &self.x90.arms[SR1];
        let n = &b.n[sr::LOG];
        let (tx, sl) = (b.us_tx.pct(), b.us_slot.pct());
        let mut j = serde_json::json!({"name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "live_refused": if self.sr1.b.used { None } else { Some(LIVE_REFUSED) }, "live_asked": b.live_refused, "note": self.sr1_note(), "keys": self.sr1_state(), "preload": b.pre_info,
            "preload_loads": b.pre_loads, "preload_errs": b.pre_errs, "model": b.model_info, "core": self.sr1_core_json(), "windows": n.arms, "not_armed": n.skips, "ends": n.ends,
            "paper": {"dumps": n.papers, "single": n.papers_single, "slide": n.papers - n.papers_single, "lag2": n.papers_lag2, "by_holder": n.papers_holder}, "at_thr": self.sr1_track_json(sr::LIVE),
            "evictions": self.sr1_evict_json(), "live": x.live_json(), "feeder": self.bn1.feeder, "ctl_changes": b.ctl_changes, "ctl_errors": b.ctl_errors,
            "speed_us": {"tx_p50": tx.0, "tx_p99": tx.1, "slot_end_p50": sl.0, "slot_end_p99": sl.1}});
        if self.sr1.b.used { j["both"] = self.b93_json(); }
        Some(j)
    }
}

#[cfg(test)]
#[path = "dip90_sr1_tests.rs"]
mod dip90_sr1_tests;
