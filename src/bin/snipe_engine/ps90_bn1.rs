// =====================================================================================================================
// dip90 BOUNCER (ticker / keys / journal kind bn1; owner 22 Dec 2026: "build a live ready production ready. We will log it first then
// turn it live with hot switch"). THE ENGINE WRAPPER: hot keys, the ledger's preload / save, records, the would-window and the live
// window. The pure core is src/bouncer.rs (+ src/dumpled.rs the 7-day dump ledger, src/slotarm.rs the slot-end window); the live
// window's life on the re-arm path is ps90_x.rs; the offline replay / seed tool is src/bin/bn1_replay.rs. Design:
// ~/sniper-handoff/dip90/DESIGN.md; research: ARMHUNT round 1, arm "DL".
//
// NO "bn1" KEY (or "off") AND NO "bn1_ra_mult" KEY = dip89 BYTE FOR BYTE: no record, no line, no status part, no state, no ledger work.
//   "bn1": off | log | live. A "live" at the run's FIRST read is HELD at log until the key reads something else (write log, then live);
//          a budget hit sends it back to log and holds it. live needs --presend-live-rearm on (its window is a re-arm-path window) and
//          a run that sends (not a dry run).
//   LOG    the ledger runs; windows are would-windows; records bn1_preload, bn1_arm, bn1_skip, bn1_window_end, bn1_paper, bn1_status
//          (+ "BN1 status:" every minute); the common paper reads bn1_window_end (arm "bn1").
//          bn1_paper = a would-fill inside a window: "kind": "single" (one sell tx dropped the price >= the limit: the research's
//          dip) | "slide" (a run of smaller sells left the price >= the limit under what a try signed inside its two slots saw:
//          part 4), each with "behind" {sell_drop, sells2, sellers2, sold2, cum_drop} (src/behind.rs).
//   LIVE   a window is ALSO a live pre-send window on the re-arm path (ps90_x.rs): presend_live_arm / presend_attempt / .. /
//          presend_live_realized with "kind": "bn1", lines " [bn1]".
//   WHERE IT RUNS  at the END of on_exec (after this tx's T2 / RA decisions and sends): the slot clock (the states of the slot that
//          ended), then the tx's creates and trade events. Nothing of it sits in front of a T2 / RA send.
//   NOT ARMED (each a bn1_skip record with its reason, once per run of ON states of a token; log and live alike but the cap):
//          stopped | pause_window | breaker | overlap_armed (which arm) | blocked_position / blocked_ata_open / blocked_inflight /
//          blocked_reactive (the RA deferral rules: the state WAITS and opens when the block clears, if it is still inside its cap)
//          | blocked_launch (no / legacy / mayhem / non-vanilla launch accounts) | untradeable (curve >= 100 SOL) | max_windows
//          (live only) | rearm_off (live only).
//   NOTHING OF RA's / T2's ARM RULES SITS IN FRONT (design section 3). What the engine can say for free at the arm is on bn1_arm as
//          "would": young_age / create_slot (the T2 rules), fresh (the fresh-holders value and its RA threshold), freshwhale (the
//          holder has no whale-dump history in the QUIET book), blocklist (the RA blocklist's hit on the holder / a listed holder),
//          bundlebait (rules A / B with the holder in the seller's place). Not computed: quiet, lone_whale, R5, FLEETSHIELD.
// HOT KEYS (the ledger control file, read every ~10 s on its mtime). Absent = default; a bad value is refused
// (presend_live_ledger_mode {ok: false, key, err, dip90: true} + a REFUSED line) and the old value stays; a change writes
// presend_live_ledger_mode {ok: true, dip90: {changed keys}, was: {dip90: {..}}} + one "PRESEND LIVE LEDGER MODES dip90: ..." line.
//   bn1_hold_pct 6.0 (2.0..50.0) | bn1_first_slots 60 (1..1000) | bn1_bots_min 0 (0..20; > 0 needs the run's BOT DEPTH list) |
//   bn1_cap 10 (1..40) | bn1_limit 0.12 (0.03..0.50) | bn1_size 0.25 SOL (0.001..2, <= the per-buy cap) | bn1_k (absent = the re-arm
//   windows' tries per slot; 1..64) | bn1_max_windows 4 (1..16) | bn1_cooldown 2 (0..20) | bn1_exit_slots (1..64) / bn1_exit_ms
//   (25..60000) (absent = the RA position's) | bn1_max_vsol (SOL 30..120) / bn1_max_age (slots 10..100000) (absent = no cap; part 4) |
//   bn1_botdepth off | run | bn1_rivalgate run | off | bn1_preload
//   /root/dip/bn1_ledger.json | bn1_state /root/dip/bn1_state.json | bn1_max_fills 100 | bn1_fee_cap 0.30 | bn1_loss_cap 0.30 |
//   bn1_ra_mult (absent / 1.0 = off; 1.0 < x <= 3.0; needs bn1 log or live): THE RA SIZE TIER: a re-arm window whose largest armed
//   holder is GOOD in the ledger at its arm spends size x mult (never above the per-buy cap); its arm record says "bn1_mult".
//   A change of a value applies to windows opened after it; an open window keeps its values.
// THE LEDGER ON THE OTHER ARMS (log only, while bn1 is log / live): every T2 arm record gets "bn1": {"trig": [n, bounced] | null},
// every RA arm record "bn1": {"h0": .., "seller": ..} (null = no resolved event in 7 days).
// THE LEDGER FILE: preloaded from "bn1_preload" when the arm comes on (missing / bad / another rule = an empty ledger + a warning
// record, never a crash); saved to "bn1_state" every 10 min and at the run's end (the same format, .new + rename; a thread).
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps90_x::{self as x90, BN1};
use arbx::bouncer::{self as bn, Out};
use arbx::dumpled::Ledger;
use std::collections::BTreeMap;

pub const NAME: &str = bn::NAME;
pub const K_MODE: &str = "bn1";
pub const K_HOLD: &str = "bn1_hold_pct";
pub const K_FIRST: &str = "bn1_first_slots";
pub const K_BOTS: &str = "bn1_bots_min";
pub const K_PRE: &str = "bn1_preload";
pub const K_STATE: &str = "bn1_state";
pub const K_MULT: &str = "bn1_ra_mult";
pub const OWN: [&str; 6] = [K_HOLD, K_FIRST, K_BOTS, K_PRE, K_STATE, K_MULT];
pub const PRELOAD_DEF: &str = "/root/dip/bn1_ledger.json";
pub const STATE_DEF: &str = "/root/dip/bn1_state.json";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const SAVE_EVERY: Duration = Duration::from_secs(600);
const RETIRE_SLOTS: u64 = 2048;

#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub hold_pct: f64, pub first_slots: u64, pub bots_min: u32, pub preload: String, pub state: String, pub ra_mult: Option<f64> }
impl Keys {
    pub fn defaults() -> Keys { Keys { hold_pct: 6.0, first_slots: 60, bots_min: 0, preload: PRELOAD_DEF.into(), state: STATE_DEF.into(), ra_mult: None } }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub vals: Vec<(String, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }

fn check_own(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match k {
        K_HOLD => f(2.0, 50.0), K_FIRST => i(1, 1000), K_BOTS => i(0, 20), K_MULT => f(1.0, 3.0),
        K_PRE | K_STATE => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a path".into()),
        _ => Err("unknown".into()),
    }
}
/// the control file's BOUNCER keys (pure: unit-tested). `cap`: the per-buy cap. Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut vals = Vec::new();
    let all: Vec<String> = OWN.iter().map(|k| k.to_string()).chain(x90::XSUF.iter().map(|s| format!("bn1_{s}"))).collect();
    for k in &all {
        let kv = match o.get(k).filter(|x| !x.is_null()) {
            None => Kv::Absent,
            Some(x) => {
                let r = if OWN.contains(&k.as_str()) { check_own(k, x) } else { x90::xcheck(&k[4..], x, cap) };
                match r { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.clone(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } }
            }
        };
        vals.push((k.clone(), kv));
    }
    // a misspelled bn1_* key is refused aloud
    for k in o.keys() { if k.starts_with("bn1_") && !all.contains(k) { errs.push((k.clone(), format!("\"{k}\": unknown BOUNCER key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("bn1_"));
    Ok(Ctl { mode, vals, errs, any })
}

#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub arms: u64, pub skips: BTreeMap<&'static str, u64>, pub waited: u64, pub ends: BTreeMap<&'static str, u64>, pub papers: u64, pub papers_single: u64, pub papers_lag2: u64, pub papers_holder: u64,
    /// per PKT day: (paper dumps, single-sell ones, lag-2 ones)
    pub paper_days: BTreeMap<String, (u64, u64, u64)>, pub saves: u64, pub save_errs: u64, pub note_t2: u64, pub note_ra: u64, pub ra_mult: u64, pub retired: u64,
}

pub struct Bn1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool,
    pub k: Keys,
    pub core: Option<bn::Core>,
    /// the preload: the path asked, the loader's answer
    pre_at: Option<String>, pre_rx: Arc<Mutex<Option<std::result::Result<(Ledger, usize), String>>>>, pre_loading: bool, pub pre_info: Option<serde_json::Value>,
    /// the save: the last one, one under way, its answer (ok, wallets, good wallets, bytes | the error)
    last_save: Option<Instant>, save_busy: Arc<AtomicBool>, save_rx: Arc<Mutex<Option<std::result::Result<(usize, usize, usize), String>>>>, pub good: Option<usize>,
    last_status: Option<Instant>, last_retire: u64,
    /// the tokens whose ON state waits on a deferral block (when it began)
    defer: Vec<(Pk, Instant)>,
    rows: Vec<bn::Row>, outs: Vec<Out>,
    pub n: Cnt, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the added work per executed tx / per slot end (microseconds)
    pub us_tx: Ring, pub us_slot: Ring,
    /// dip90 SEER: the core runs only as SEER's SILENT LEDGER FEEDER ("bn1" off / absent, "sr1" on): it feeds the shared dump ledger and
    /// says, opens and saves nothing; the first slot this run fed the core (0: none yet)
    pub feeder: bool, pub fed_from: u64,
}
impl Default for Bn1 {
    fn default() -> Bn1 {
        Bn1 { ctl: None, used: false, first_done: false, k: Keys::defaults(), core: None, pre_at: None, pre_rx: Arc::new(Mutex::new(None)), pre_loading: false, pre_info: None, last_save: None,
            save_busy: Arc::new(AtomicBool::new(false)), save_rx: Arc::new(Mutex::new(None)), good: None, last_status: None, last_retire: 0, defer: Vec::new(), rows: Vec::new(), outs: Vec::new(),
            n: Cnt::default(), ctl_changes: 0, ctl_errors: 0, us_tx: Ring::default(), us_slot: Ring::default(), feeder: false, fed_from: 0 }
    }
}
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn pkt_day(ns: u64) -> String { let (mon, day, _, _) = ps56_wf1::pkt_parts(ns / 1_000_000_000); format!("{mon:02}-{day:02}") }
fn led_json(nb: (u32, u32)) -> serde_json::Value { if nb.0 == 0 { serde_json::Value::Null } else { serde_json::json!([nb.0, nb.1]) } }
/// the ledger file on disk, atomically (.new + rename)
fn save_file(path: &str, s: &str) -> std::result::Result<(), String> {
    let tmp = format!("{path}.new");
    std::fs::write(&tmp, s).map_err(|e| format!("{tmp}: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{path}: {e}"))
}

impl PsLive {
    #[inline]
    pub(super) fn bn1_mode(&self) -> M3 { self.x90.arms[BN1].mode }
    pub(super) fn bn1_start(&mut self) {
        self.bn1 = Bn1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.bn1_ctl_check(true);
    }
    fn bn1_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip90").is_none() { r["dip90"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn bn1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bn1.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.bn1.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.bn1.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
                self.bn1_apply(got, &path);
            }
        }
    }
    /// the whole state (the keys and the mode) as the records say it
    pub(super) fn bn1_state(&self) -> serde_json::Value {
        let k = &self.bn1.k;
        let mut j = serde_json::json!({K_MODE: self.bn1_mode().s(), K_HOLD: k.hold_pct, K_FIRST: k.first_slots, K_BOTS: k.bots_min, K_PRE: k.preload, K_STATE: k.state, K_MULT: k.ra_mult});
        self.x90.arms[BN1].k.put("bn1", &mut j);
        j
    }
    pub(super) fn bn1_params(&self) -> bn::Params {
        let (k, x) = (&self.bn1.k, &self.x90.arms[BN1].k);
        bn::Params { hold_pct: k.hold_pct, first_slots: k.first_slots, bots_min: k.bots_min, cap: x.cap, limit: x.limit, cooldown: x.cooldown }
    }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn bn1_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(mut c) = got else { return };
        let first = !self.bn1.first_done;
        self.bn1.first_done = true;
        // values that parse but cannot be used in this run
        let mode_on = matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || (matches!(c.mode, Kv::Bad) && self.bn1_mode() != M3::Off);
        let bd_list = self.bd.as_ref().is_some_and(|b| b.org.is_none() && matches!(b.gate, psbd::Gate::List { .. }));
        for (k, v) in c.vals.iter_mut() {
            let Kv::Val(x) = v else { continue };
            let bad = if k == K_BOTS && x.as_u64().unwrap_or(0) > 0 && !bd_list { Some("needs the run's BOT DEPTH list (--presend-live-botdepth MIN:SLOTS with a list)") }
                else if k == K_MULT && x.as_f64().unwrap_or(1.0) > 1.0 && !mode_on { Some("needs \"bn1\": log or live (the ledger)") }
                else if k == K_MULT && x.as_f64().unwrap_or(1.0) > 1.0 && !self.cfg.rearm.on { Some("--presend-live-rearm on was not given at the start") }
                else { None };
            if let Some(w) = bad { c.errs.push((k.clone(), format!("\"{k}\": {x} ({w})"))); *v = Kv::Bad; }
        }
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.bn1.used = true; }
        if !self.bn1.used { return; }
        for (k, e) in c.errs.clone() {
            self.bn1.ctl_errors += 1;
            self.bn1_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip90: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.bn1_state();
        // absent = default, a value = it, bad = the old value stays
        let (old_k, old_x) = (self.bn1.k.clone(), self.x90.arms[BN1].k.clone());
        let (mut k, mut xk) = (Keys::defaults(), x90::XKeys::defaults(10));
        for (key, v) in &c.vals {
            let own = OWN.contains(&key.as_str());
            match v {
                Kv::Val(j) if own => match key.as_str() {
                    K_HOLD => k.hold_pct = j.as_f64().unwrap(), K_FIRST => k.first_slots = j.as_u64().unwrap(), K_BOTS => k.bots_min = j.as_u64().unwrap() as u32,
                    K_PRE => k.preload = j.as_str().unwrap().trim().into(), K_STATE => k.state = j.as_str().unwrap().trim().into(),
                    _ => k.ra_mult = j.as_f64().filter(|m| *m > 1.0),
                },
                Kv::Val(j) => x90::xapply(&mut xk, &key[4..], j),
                Kv::Bad if own => match key.as_str() {
                    K_HOLD => k.hold_pct = old_k.hold_pct, K_FIRST => k.first_slots = old_k.first_slots, K_BOTS => k.bots_min = old_k.bots_min, K_PRE => k.preload = old_k.preload.clone(),
                    K_STATE => k.state = old_k.state.clone(), _ => k.ra_mult = old_k.ra_mult,
                },
                Kv::Bad => match &key[4..] {
                    "cap" => xk.cap = old_x.cap, "limit" => xk.limit = old_x.limit, "size" => xk.size = old_x.size, "k" => xk.k = old_x.k, "max_windows" => xk.max_windows = old_x.max_windows,
                    "cooldown" => xk.cooldown = old_x.cooldown, "exit_slots" => xk.exit_slots = old_x.exit_slots, "exit_ms" => xk.exit_ms = old_x.exit_ms, "botdepth" => xk.bd_run = old_x.bd_run,
                    "rivalgate" => xk.rg_run = old_x.rg_run, "max_fills" => xk.max_fills = old_x.max_fills, "fee_cap" => xk.fee_cap = old_x.fee_cap, "loss_cap" => xk.loss_cap = old_x.loss_cap,
                    "max_vsol" => xk.max_vsol = old_x.max_vsol, _ => xk.max_age = old_x.max_age,
                },
                Kv::Absent => {}
            }
        }
        self.bn1.k = k;
        self.x90.arms[BN1].k = xk;
        let x = &mut self.x90.arms[BN1];
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => x.mode };
        let mut held_now = false;
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held || x.budget.is_some() { want = M3::Log; } }
            Kv::Bad => {}
            _ => { x.held = false; x.budget = None; }
        }
        if want == M3::Live && self.cfg.dry { want = M3::Log; self.bn1_out(false, serde_json::json!({"key": K_MODE, "err": "live in a dry run", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip90: \"{K_MODE}\" live REFUSED (a dry run): stays log")); }
        if want == M3::Live && !self.cfg.rearm.on {
            want = M3::Log;
            self.bn1_out(false, serde_json::json!({"key": K_MODE, "err": "live needs --presend-live-rearm on", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip90: \"{K_MODE}\" live REFUSED (its window is a re-arm-path window: --presend-live-rearm on was not given at the start): stays log"));
        }
        let was_mode = self.x90.arms[BN1].mode;
        self.x90.arms[BN1].mode = want;
        if held_now {
            self.bn1_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip90: \"{K_MODE}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        if was_mode == M3::Live && want != M3::Live { self.x90_end_live(BN1, "bn1_mode"); }
        if want == M3::Off {
            // off: the windows end, the ledger is saved, nothing runs
            if self.bn1.core.is_some() && !self.bn1.feeder { self.bn1_end_all("stopped"); self.bn1_save(true); }
            // dip90 SEER: while "sr1" is on the core stays, as its silent ledger feeder
            if self.sr1_needs_ledger() { self.bn1.feeder = self.bn1.core.is_some(); } else { self.bn1.core = None; self.bn1.feeder = false; self.bn1.fed_from = 0; }
            self.bn1.pre_at = None; self.bn1.defer.clear();
        } else {
            self.bn1.feeder = false;
            let p = self.bn1_params();
            if let Some(core) = self.bn1.core.as_mut() { core.p = p; }
            self.bn1_preload_check();
        }
        let now_s = self.bn1_state();
        if now_s != was {
            self.bn1.ctl_changes += 1;
            let (mut ch, mut old) = (serde_json::json!({}), serde_json::json!({}));
            let mut txt: Vec<String> = Vec::new();
            for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
            let m = self.bn1_meaning();
            self.bn1_out(true, serde_json::json!({"dip90": ch, "was": {"dip90": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip90: {} ({path}) | {m}", txt.join(", ")));
        }
    }
    fn bn1_meaning(&self) -> String {
        let (x, k) = (&self.x90.arms[BN1], &self.bn1.k);
        match x.mode {
            M3::Off => format!("{NAME} OFF: nothing{}", k.ra_mult.map(|_| " (bn1_ra_mult needs bn1 log / live)").unwrap_or_default()),
            m => format!("{NAME} {}{}{}: a wallet whose big dumps bounced (>= 3 in 7 days, >= 65% bounced) holds >= {}% of supply, first buy <= {} slots ago, bots >= {} -> a window (cap {} slots, limit {:.0}% price drop) | {} | ledger preload {}{}{}",
                m.s().to_uppercase(), if x.held { " [live HELD]" } else { "" }, x.budget.map(|b| format!(" [budget {b}: held at log]")).unwrap_or_default(), k.hold_pct, k.first_slots, k.bots_min, x.k.cap, x.k.limit * 100.0,
                if m == M3::Live { format!("LIVE: a re-arm-path window, {:.3} SOL, {} tries per slot, <= {} window(s), cooldown {}, botdepth {}, rivalgate {}; budgets {} fills / {:.3} SOL fees / {:.3} SOL loss", x.k.size as f64 / 1e9,
                    x.k.k.map_or_else(|| "the re-arm's".to_string(), |k| k.to_string()), x.k.max_windows, x.k.cooldown, if x.k.bd_run { "run" } else { "off" }, if x.k.rg_run { "run" } else { "off" }, x.k.max_fills, x.k.fee_cap as f64 / 1e9, x.k.loss_cap as f64 / 1e9) }
                else { "LOG: would-windows and paper only, nothing sent".into() },
                k.preload, if self.bn1.core.is_none() { " (loading)" } else { "" }, k.ra_mult.map(|m| format!(" | RA SIZE TIER x{m} on a good largest holder")).unwrap_or_default()),
        }
    }

    // ---- the ledger file ----
    /// the preload is read on a loader thread when the arm is on and the path is new
    fn bn1_preload_check(&mut self) {
        if self.bn1_mode() == M3::Off || self.bn1.pre_loading { return; }
        let path = self.bn1.k.preload.clone();
        if self.bn1.pre_at.as_deref() == Some(path.as_str()) { return; }
        self.bn1.pre_at = Some(path.clone());
        self.bn1.pre_loading = true;
        let slot = self.bn1.pre_rx.clone();
        let spawned = std::thread::Builder::new().name("bn1-preload".into()).spawn(move || {
            let r = std::fs::read(&path).map_err(|e| format!("{path}: {e}")).and_then(|b| Ledger::from_json(&b).map_err(|e| format!("{path}: {e}"))).map(|l| { let g = l.n_good(l.newest + arbx::dumpled::RESOLVE); (l, g) });
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        if spawned.is_err() { self.bn1.pre_loading = false; *self.bn1.pre_rx.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("no loader thread".into())); self.bn1.pre_loading = true; }
    }
    /// the loader's answer: the core starts with it (an empty ledger when the file is missing / bad); a later path's ledger is merged
    pub(super) fn bn1_preload_take(&mut self) {
        if !self.bn1.pre_loading { return; }
        let Some(r) = self.bn1.pre_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.bn1.pre_loading = false;
        if self.bn1_mode() == M3::Off { return; }
        let now = arbx::feeds::clock::now_ns();
        let (led, info) = match r {
            Ok((l, good)) => {
                let info = serde_json::json!({"ok": true, "path": self.bn1.k.preload, "wallets": l.wallets(), "events": l.events(), "good": good, "slot": l.newest, "age_slots": self.sh.cur_slot().saturating_sub(l.newest),
                    "ovf_wallets": l.st.ovf_wallets, "ovf_events": l.st.ovf_events, "rule": Ledger::rule_json()});
                self.line(format!("  {NAME} LEDGER loaded: {} wallets, {} events, {} good wallets, newest slot {} ({})", l.wallets(), l.events(), good, l.newest, self.bn1.k.preload));
                self.bn1.good = Some(good);
                (l, info)
            }
            Err(e) => {
                self.line(format!("  {NAME} LEDGER NOT loaded ({e}): {}", if self.bn1.core.is_some() { "the ledger in memory stays" } else { "an EMPTY ledger (a wallet needs 3 resolved dumps of this run before it counts)" }));
                (Ledger::default(), serde_json::json!({"ok": false, "path": self.bn1.k.preload, "err": e, "in_use": self.bn1.core.is_some(), "wallets": 0, "events": 0}))
            }
        };
        let merged = match self.bn1.core.as_mut() {
            Some(c) => Some(c.led.merge(&led)),
            None => { let p = self.bn1_params(); self.bn1.core = Some(bn::Core::new(self.user, p, led)); None }
        };
        let mut r = info.clone(); r["ev"] = "bn1_preload".into(); r["name"] = NAME.into(); r["merged"] = merged.into(); r["t"] = now.into();
        self.rec(r);
        self.bn1.pre_info = Some(info);
        self.bn1.last_save = Some(Instant::now());
    }
    /// SAVE the ledger (`sync`: now, on this thread: the run's end / the arm going off; else a copy to a thread)
    pub(super) fn bn1_save(&mut self, sync: bool) {
        let Some(core) = self.bn1.core.as_mut() else { return };
        let path = self.bn1.k.state.clone();
        let clock = core.clock;
        self.bn1.last_save = Some(Instant::now());
        if sync {
            core.led.prune(clock);
            let s = core.led.to_json(arbx::feeds::clock::now_ns());
            let (wallets, good) = (core.led.wallets(), core.led.n_good(clock));
            let r = save_file(&path, &s).map(|_| (wallets, good, s.len()));
            self.bn1_save_done(r);
            return;
        }
        if self.bn1.save_busy.swap(true, Ordering::SeqCst) { return; }
        // a copy of the resolved events (the wallets' lists) for the thread: the JSON, the good count and the write happen there
        let mut copy = Ledger::default();
        copy.merge(&core.led);
        copy.newest = core.led.newest;
        let (busy, out, t) = (self.bn1.save_busy.clone(), self.bn1.save_rx.clone(), arbx::feeds::clock::now_ns());
        let spawned = std::thread::Builder::new().name("bn1-save".into()).spawn(move || {
            let mut copy = copy;
            copy.prune(clock);
            let s = copy.to_json(t);
            let r = save_file(&path, &s).map(|_| (copy.wallets(), copy.n_good(clock), s.len()));
            *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            busy.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() { self.bn1.save_busy.store(false, Ordering::SeqCst); }
    }
    fn bn1_save_done(&mut self, r: std::result::Result<(usize, usize, usize), String>) {
        let t = arbx::feeds::clock::now_ns();
        match r {
            Ok((wallets, good, bytes)) => { self.bn1.n.saves += 1; self.bn1.good = Some(good); self.rec(serde_json::json!({"ev": "bn1_save", "name": NAME, "ok": true, "path": self.bn1.k.state, "wallets": wallets, "good": good, "bytes": bytes, "t": t})); }
            Err(e) => { self.bn1.n.save_errs += 1; self.rec(serde_json::json!({"ev": "bn1_save", "name": NAME, "ok": false, "path": self.bn1.k.state, "err": e, "t": t})); self.line(format!("  {NAME} LEDGER NOT saved ({e})")); }
        }
    }

    // ---- the feed ----
    /// ONE EXECUTED TX, at the END of on_exec (after this tx's T2 / RA decisions): the slot clock when the feed entered a new slot (the
    /// states of the tokens that traded, the windows), then this tx's creates and trade events (per token, in the tx's order)
    pub(super) fn bn1_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(mut core) = self.bn1.core.take() else { return };
        let t0 = Instant::now();
        if self.bn1.fed_from == 0 { self.bn1.fed_from = a.slot; }
        let mut outs = std::mem::take(&mut self.bn1.outs);
        let mut rows = std::mem::take(&mut self.bn1.rows);
        let slot_end = a.slot > core.clock;
        if slot_end { core.clock(a.slot, &mut |m, s| self.bd_list_depth(m, s), &mut outs); }
        if x.ok {
            if !x.mayhem { for c in &x.creates { if self.det.followed(&c.mint) { core.create(c.mint); } } }
            for (i, e) in x.trades.iter().enumerate() {
                if x.trades[..i].iter().any(|p| p.mint == e.mint) || !core.tracked(&e.mint) { continue; }
                // the detector left the token (a non-standard curve, its retire): the core follows it
                if !self.det.followed(&e.mint) { core.drop_mint(&e.mint, &mut outs); continue; }
                rows.clear();
                rows.extend(x.trades[i..].iter().filter(|t| t.mint == e.mint).map(|t| bn::Row { user: t.user, buy: t.buy, tok: t.tok, vsol: t.vsol, vtok: t.vtok, fbps: t.fbps as u32, cbps: t.cbps as u32 }));
                core.tx(&e.mint, a.slot, x.index as u32, &rows, &mut outs);
            }
        }
        self.bn1.core = Some(core);
        self.bn1.rows = rows;
        // SEER's silent ledger feeder: the ledger was fed; BOUNCER itself opens and says nothing
        if self.bn1.feeder { outs.clear(); }
        if !outs.is_empty() { for o in outs.drain(..) { self.bn1_on_out(o, None, launch_of, reactive_open); } }
        self.bn1.outs = outs;
        // the states that wait on a deferral block: open when it cleared (while still inside their cap)
        if !self.bn1.defer.is_empty() { self.bn1_defer_retry(launch_of, reactive_open); }
        let us = t0.elapsed().as_secs_f64() * 1e6;
        if slot_end { self.bn1.us_slot.add(us as f32); } else { self.bn1.us_tx.add(us as f32); }
    }
    fn bn1_defer_retry(&mut self, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let list = std::mem::take(&mut self.bn1.defer);
        for (mint, at) in list {
            let Some(st) = self.bn1.core.as_ref().and_then(|c| c.pending(&mint)) else { continue };
            if !self.bn1_try_open(mint, st, Some(at), launch_of, reactive_open) { self.bn1.defer.push((mint, at)); }
        }
    }
    /// one output of the core. `live_id`: the live window this End belongs to when the machinery ended it (disarm)
    fn bn1_on_out(&mut self, o: Out, live_id: Option<u64>, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        match o {
            Out::Cand { mint, st } => { if !self.bn1_try_open(mint, st, None, launch_of, reactive_open) && !self.bn1.defer.iter().any(|d| d.0 == mint) { self.bn1.defer.push((mint, Instant::now())); } }
            Out::Stay { mint, st, en_slot, .. } => {
                if let Some(&id) = self.x90.arms[BN1].by_mint.get(&mint) {
                    self.x90_extend(BN1, id, en_slot);
                    if let Some(w) = self.wins.get_mut(&id) { w.whale = st.holder; }
                }
            }
            Out::End { mint, win, why, slot } => self.bn1_end_rec(mint, win, why, slot, live_id),
            Out::Paper(p) => self.bn1_paper_rec(p),
        }
    }
    /// an ON state with no window: the gate, then the would-window (and in live its live window). -> false: it keeps waiting
    fn bn1_try_open(&mut self, mint: Pk, st: bn::State, waited: Option<Instant>, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> bool {
        let live = self.bn1_mode() == M3::Live;
        let t = arbx::feeds::clock::now_ns();
        let launch = match self.x90_gate(BN1, &mint, st.slot, st.vsol, live, launch_of, reactive_open) {
            Ok(l) => l,
            Err((why, keep, det)) => {
                let new = self.bn1.core.as_mut().is_some_and(|c| c.deny(&mint, why, keep));
                if new {
                    *self.bn1.n.skips.entry(why).or_default() += 1;
                    if live { *self.x90.arms[BN1].n.not_armed.entry(why).or_default() += 1; }
                    let (n, b) = st.st.counts();
                    self.rec(serde_json::json!({"ev": "bn1_skip", "name": NAME, "mode": self.bn1_mode().s(), "mint": b58(&mint), "why": why, "detail": det, "waits": keep, "slot": st.slot, "holder": b58(&st.holder),
                        "pct": r4(st.pct as f64), "led": [n, b], "first": st.first, "bots": st.bots, "vsol": st.vsol, "t": t}));
                }
                return !keep;
            }
        };
        let Some(w) = self.bn1.core.as_mut().and_then(|c| c.open(&mint)) else { return true };
        self.bn1.n.arms += 1;
        let waited_ms = waited.map(|a| a.elapsed().as_secs_f64() * 1e3);
        if waited.is_some() { self.bn1.n.waited += 1; }
        let (n, b) = st.st.counts();
        let xk = self.x90.arms[BN1].k.clone();
        let k = xk.k.unwrap_or_else(|| self.d61_rearm_k());
        let would = self.bn1_would(&mint, &st);
        let rival = self.bn1_rival(&mint, st.slot + 1);
        let holder = serde_json::json!({"w": b58(&st.holder), "pct": r4(st.pct as f64), "led": [n, b], "first": st.first, "read_slot": st.read_slot});
        let live_id = if live {
            let tag = serde_json::json!({"holder": b58(&st.holder), "pct": r4(st.pct as f64), "led": [n, b], "dec_slot": st.slot});
            let r = serde_json::json!({"name": NAME, "holder": holder.clone(), "dec_slot": st.slot, "dec_idx": st.idx, "n_hold": st.n_hold, "bots": st.bots, "cap": w.cap, "would": would.clone(), "rival_gate": rival.clone()});
            self.x90_arm_live(BN1, mint, launch, w.id, st.holder, st.slot, w.en_slot(), (st.vsol, st.vtok, arbx::presend::fee_rate(st.fbps as u64, st.cbps as u64), (st.slot, st.idx, 0)), waited_ms, tag, r)
        } else { None };
        let mut r = serde_json::json!({"ev": "bn1_arm", "name": NAME, "mode": self.bn1_mode().s(), "mint": b58(&mint), "cw": w.id, "dec_slot": st.slot, "dec_idx": st.idx, "armed_slot": w.armed_slot, "en_slot": w.en_slot(),
            "holder": holder, "n_hold": st.n_hold, "bots": st.bots, "cap": w.cap, "limit": w.limit, "size": xk.size, "k": k, "vsol": st.vsol, "vtok": st.vtok, "w": live_id, "waited_ms": waited_ms,
            "would": would, "rival_gate": rival, "t": t});
        if let Some(j) = self.bd_json_ra(&mint, st.slot) { r["botdepth"] = j; }
        // dip90 SEER (only while "sr1" runs): SEER has a would-window on the token already
        if let Some(j) = self.sr1_also(&mint) { r["also"] = j; }
        self.rec(r);
        true
    }
    /// what RA's / T2's arm rules would say of this window (log only; each only when the engine has it for free)
    fn bn1_would(&mut self, mint: &Pk, st: &bn::State) -> serde_json::Value {
        let mut j = serde_json::json!({});
        let age = st.slot.saturating_sub(self.det.create_slot(mint).unwrap_or(st.slot));
        j["age_slots"] = age.into();
        j["young_age"] = (age < self.cfg.min_age_slots).into();
        j["create_slot"] = (age == 0).into();
        if self.cfg.f3_log {
            let (fresh, fresh_n) = f3_fresh(&self.det, mint, &self.user, &st.holder, st.slot);
            let thr = self.f47.cur.and_then(|v| v.fresh).map(|f| f.1).filter(|t| *t > 0.0);
            j["fresh"] = serde_json::json!({"pct": fresh, "n": fresh_n, "thr": thr, "would_skip": thr.is_some_and(|t| fresh >= t)});
        }
        if let Some(b) = self.qt.as_ref().and_then(|q| q.book.as_ref()) {
            let (fol, dumps) = b.whale(&st.holder, st.slot, arbx::feeds::clock::now_ns());
            j["freshwhale"] = serde_json::json!({"wh_dumps": dumps, "wh_fol": fol, "would_skip": dumps == 0});
        }
        if self.bl.is_some() {
            j["blocklist"] = match self.bl_hit(mint, &st.holder, "holder", None) { Some(h) => serde_json::json!({"would_skip": true, "wallet": b58(&h.0), "role": h.1, "pct": (h.2 * 1000.0).round() / 1000.0, "why": h.3}), None => serde_json::json!({"would_skip": false}) };
        }
        let bal = (st.pct as f64 / 100.0 * pl::SUPPLY) as i64;
        if let Some(v) = self.bb89_judge(mint, &st.holder, &[(st.holder, bal)]) { j["bundlebait"] = self.bb89.json(&v); }
        j
    }
    /// the rival gate's verdict on this token now (None: the run's gate is off): recorded, never a decision here
    fn bn1_rival(&self, mint: &Pk, slot: u64) -> Option<serde_json::Value> {
        let snap = self.rg49_snap(mint, true);
        psrival49::peek(&self.sh.rg, &snap, slot, arbx::fast::mono_ns()).map(|v| v.json())
    }
    /// a window ended: bn1_window_end (the common paper's record); its live window ends with it
    fn bn1_end_rec(&mut self, mint: Pk, win: bn::BWin, why: &'static str, slot: u64, live_id: Option<u64>) {
        // the core ended it (off / lapsed): the live window goes too
        let lid = live_id.or_else(|| self.x90.arms[BN1].by_mint.get(&mint).copied());
        if live_id.is_none() { if let Some(id) = lid { self.disarm(id, why); } }
        *self.bn1.n.ends.entry(why).or_default() += 1;
        let clock = self.bn1.core.as_ref().map_or(slot, |c| c.clock);
        // the slots it was armed in: from its opening to the last slot before the state that ended it
        let hi = if why == "off" { clock.saturating_sub(1) } else { slot }.max(win.armed_slot);
        let xk = &self.x90.arms[BN1].k;
        let (k, size) = (xk.k.unwrap_or_else(|| self.d61_rearm_k()), xk.size);
        self.rec(serde_json::json!({"ev": "bn1_window_end", "name": NAME, "mode": self.bn1_mode().s(), "mint": b58(&mint), "cw": win.id, "w": lid, "why": why, "slot": slot, "dec_slot": win.open_slot, "lo": win.armed_slot, "hi": hi,
            "states": win.states, "last_on": win.last_on, "papers": win.papers, "holder": b58(&win.x.holder), "k": k, "size": size, "drop": win.limit, "cap": win.cap, "t": arbx::feeds::clock::now_ns()}));
    }
    fn bn1_paper_rec(&mut self, p: bn::Paper) {
        let t = arbx::feeds::clock::now_ns();
        let n = &mut self.bn1.n;
        n.papers += 1; if p.single { n.papers_single += 1; } if p.single && p.lag2 { n.papers_lag2 += 1; } if p.seller_is_holder { n.papers_holder += 1; }
        let d = n.paper_days.entry(pkt_day(t)).or_default(); d.0 += 1; if p.single { d.1 += 1; } if p.single && p.lag2 { d.2 += 1; }
        let lid = self.x90.arms[BN1].by_mint.get(&p.mint).copied();
        let rival = self.bn1_rival(&p.mint, p.slot);
        // "kind": single = this one sell tx dropped the price >= the limit (the research's dip); slide = a run of smaller sells did (part 4)
        self.rec(serde_json::json!({"ev": "bn1_paper", "name": NAME, "mint": b58(&p.mint), "cw": p.w, "w": lid, "slot": p.slot, "idx": p.idx, "seller": b58(&p.seller), "kind": if p.single { "single" } else { "slide" },
            "drop": r6(p.drop), "cum_drop": r6(p.cum_drop), "behind": p.behind.json(), "sold_pct": r4(p.sold_pct as f64),
            "vpre": p.vpre, "vpost": p.vpost, "seller_is_holder": p.seller_is_holder, "holder": b58(&p.holder), "seller_led": led_json((p.seller_n, p.seller_b)), "dec_slot": p.open_slot, "st1": p.st1, "st2": p.st2,
            "lag2": p.lag2, "nth": p.nth, "bots": self.bd_list_depth(&p.mint, p.slot), "rival_gate": rival, "t": t}));
    }
    /// every window ends (the stop, the arm going off)
    pub(super) fn bn1_end_all(&mut self, why: &'static str) {
        let Some(core) = self.bn1.core.as_mut() else { return };
        if core.open_windows() == 0 { return; }
        let mut outs = Vec::new();
        core.end_all(why, &mut outs);
        for o in outs { if let Out::End { mint, win, why, slot } = o { self.bn1_end_rec(mint, win, why, slot, None); } }
    }
    /// a T2 / re-arm window armed on `mint`: BOUNCER's would-window on it ends "superseded" (a live one was disarmed before the arm)
    pub(super) fn bn1_superseded(&mut self, mint: &Pk) {
        let Some(core) = self.bn1.core.as_mut() else { return };
        if core.window(mint).is_none() { return; }
        let mut outs = Vec::new();
        core.end(mint, "superseded", &mut outs);
        for o in outs { if let Out::End { mint, win, why, slot } = o { self.bn1_end_rec(mint, win, why, slot, None); } }
    }
    /// disarm(): the machinery ended BOUNCER's live window `id` on `mint`: its would-window ends with it
    pub(super) fn bn1_live_ended(&mut self, mint: &Pk, id: u64, why: &'static str) {
        let Some(core) = self.bn1.core.as_mut() else { return };
        let mut outs = Vec::new();
        let why = if why == "expired" { "lapsed" } else { why };
        if why == "filled" { let c = core.clock; core.filled(mint, c, &mut outs); } else { core.end(mint, why, &mut outs); }
        for o in outs { if let Out::End { mint, win, why, slot } = o { self.bn1_end_rec(mint, win, why, slot, Some(id)); } }
    }

    // ---- the ledger on the other arms (design section 5) ----
    /// a T2 arm record: the trigger whale's ledger at its buy
    pub(super) fn bn1_note_t2(&mut self, r: &mut serde_json::Value, whale: &Pk, slot: u64) {
        if self.bn1.feeder { return; }
        let Some(c) = self.bn1.core.as_ref() else { return };
        r["bn1"] = serde_json::json!({"trig": led_json(c.led.look0(whale, slot))});
        self.bn1.n.note_t2 += 1;
    }
    /// a re-arm arm record: the largest armed holder's and the dump seller's ledger at the arm
    pub(super) fn bn1_note_ra(&mut self, r: &mut serde_json::Value, holders: &[(Pk, i64)], seller: &Pk, slot: u64, mult: Option<f64>) {
        if self.bn1.feeder { return; }
        let Some(c) = self.bn1.core.as_ref() else { return };
        r["bn1"] = serde_json::json!({"h0": holders.first().map_or(serde_json::Value::Null, |h| led_json(c.led.look0(&h.0, slot))), "seller": led_json(c.led.look0(seller, slot))});
        if let Some(m) = mult { r["bn1_mult"] = m.into(); }
        self.bn1.n.note_ra += 1;
    }
    /// THE RA SIZE TIER ("bn1_ra_mult"; None without the key / the ledger: the re-arm's size untouched): a re-arm window whose
    /// largest armed holder is GOOD at the arm's slot spends size x mult, never above the per-buy cap
    pub(super) fn bn1_ra_spend(&mut self, spend: u64, holders: &[(Pk, i64)], slot: u64) -> Option<(u64, f64)> {
        if self.bn1.feeder { return None; }
        let m = self.bn1.k.ra_mult?;
        let c = self.bn1.core.as_ref()?;
        let h0 = holders.first()?;
        if !c.led.status(&h0.0, slot).good() { return None; }
        self.bn1.n.ra_mult += 1;
        Some((((spend as f64 * m).round() as u64).min(self.cfg.size_cap), m))
    }

    // ---- the clock, the status ----
    pub(super) fn bn1_tick(&mut self, _slot_now: u64) {
        self.bn1_ctl_check(false);
        if !self.bn1.used { return; }
        self.bn1_preload_take();
        if self.x90_drain(BN1) && self.bn1_mode() != M3::Live { /* a budget sent it back to log */ }
        let saved = self.bn1.save_rx.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = saved { self.bn1_save_done(r); }
        if self.bn1.core.is_some() && !self.bn1.feeder {
            if self.bn1.last_save.is_none_or(|t| t.elapsed() >= SAVE_EVERY) { self.bn1_save(false); }
            // the tokens the detector forgot leave the core; old events leave the ledger
            let clock = self.bn1.core.as_ref().map_or(0, |c| c.clock);
            if clock >= self.bn1.last_retire + RETIRE_SLOTS {
                self.bn1.last_retire = clock;
                let (core, det) = (self.bn1.core.as_mut().unwrap(), &self.det);
                self.bn1.n.retired += core.retire(|m| det.followed(m)) as u64;
                core.led.prune(clock);
            }
        }
        if self.bn1.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.bn1.last_status = Some(Instant::now()); self.bn1_status_rec(); }
    }
    fn bn1_status_rec(&mut self) {
        let (b, x) = (&self.bn1, &self.x90.arms[BN1]);
        let c = b.core.as_ref();
        let (tx, sl) = (b.us_tx.pct(), b.us_slot.pct());
        let led = c.map(|c| serde_json::json!({"wallets": c.led.wallets(), "events": c.led.events(), "good": b.good, "pending": c.led.pend.len(), "newest": c.led.newest, "seen": c.led.st.events, "resolved": c.led.st.resolved,
            "bounced": c.led.st.bounced, "ovf_wallets": c.led.st.ovf_wallets, "ovf_events": c.led.st.ovf_events, "dropped_pending": c.led.st.dropped_pending}));
        let core = c.map(|c| serde_json::json!({"tokens": c.tokens(), "txs": c.n.txs, "rows": c.n.rows, "events": c.n.events, "states": c.n.states, "on": c.n.on, "cands": c.n.cands, "windows": c.n.windows, "open": c.open_windows(),
            "ends": c.n.ends, "papers": c.n.papers, "papers_lag2": c.n.papers_lag2, "cool": c.n.cool, "breaks": c.n.breaks, "init_bad": c.n.init_bad, "bots_unknown": c.n.bots_unknown, "ovf_tokens": c.n.ovf_tokens,
            "ovf_hl": c.n.ovf_hl, "late": c.n.late, "reads": c.n.reads, "reads_good": c.n.reads_good, "retired": b.n.retired}));
        let n = &b.n;
        let j = serde_json::json!({"ev": "bn1_status", "name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "preload": b.pre_info, "ledger": led, "core": core,
            "windows": n.arms, "open": c.map_or(0, |c| c.open_windows()), "waiting": b.defer.len(), "armed_after_waiting": n.waited, "not_armed": n.skips, "ends": n.ends,
            "paper": {"dumps": n.papers, "single": n.papers_single, "slide": n.papers - n.papers_single, "lag2": n.papers_lag2, "by_holder": n.papers_holder,
                "days": n.paper_days.iter().map(|(d, v)| (d.clone(), serde_json::json!({"dumps": v.0, "single": v.1, "lag2": v.2}))).collect::<serde_json::Map<_, _>>()},
            "live": x.live_json(), "notes": {"t2": n.note_t2, "ra": n.note_ra, "ra_mult": n.ra_mult}, "saves": n.saves, "save_errs": n.save_errs,
            "speed_us": {"tx_p50": tx.0, "tx_p99": tx.1, "slot_end_p50": sl.0, "slot_end_p99": sl.1}, "keys": self.bn1_state(), "t": arbx::feeds::clock::now_ns()});
        let line = format!("BN1 status: {}{}{} | ledger {} wallets {} events, good {}{} | tokens {} dumps seen {} | windows {} (open {}, waiting {}) | paper dumps {} (single {}, lag-2 {}, by the holder {}) | live arms {} open {} tries {} fills {} realized {:+.4} SOL fees {:.4} SOL{} | added work p50 / p99: {:.1} / {:.1} us per tx, {:.1} / {:.1} us per slot end",
            x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" }, x.budget.map(|b| format!(" (budget {b})")).unwrap_or_default(), c.map_or(0, |c| c.led.wallets()), c.map_or(0, |c| c.led.events()),
            b.good.map_or_else(|| "?".to_string(), |g| g.to_string()), if c.is_none() { " | LEDGER loading: nothing runs yet" } else { "" }, c.map_or(0, |c| c.tokens()), c.map_or(0, |c| c.n.events), n.arms,
            c.map_or(0, |c| c.open_windows()), b.defer.len(), n.papers, n.papers_single, n.papers_lag2, n.papers_holder, x.n.live_arms, x.open_live(), x.n.tries, x.n.fills, x.n.realized as f64 / 1e9, x.n.fee_failed as f64 / 1e9,
            if n.skips.is_empty() { String::new() } else { format!(" | not armed {:?}", n.skips) }, tx.0, tx.1, sl.0, sl.1);
        self.rec(j);
        self.line(line);
    }
    /// the filter state's part (only once the arm was used)
    pub(super) fn bn1_fs(&self) -> Option<serde_json::Value> { self.bn1.used.then(|| self.bn1_state()) }
    /// the 60 s status line's part ("" until the arm was used)
    pub(super) fn bn1_status(&self) -> String {
        if !self.bn1.used { return String::new(); }
        let x = &self.x90.arms[BN1];
        format!(" | BN1 {}: windows {} papers {} live arms {} fills {}", x.mode.s().to_uppercase(), self.bn1.n.arms, self.bn1.n.papers, x.n.live_arms, x.n.fills)
    }
    /// run_end's part (None until the arm was used); the ledger's last save
    pub(super) fn bn1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.bn1.used { return None; }
        if self.bn1.core.is_some() && !self.bn1.feeder { self.bn1_end_all("stopped"); self.bn1_save(true); }
        let (b, x) = (&self.bn1, &self.x90.arms[BN1]);
        let c = b.core.as_ref();
        let (tx, sl) = (b.us_tx.pct(), b.us_slot.pct());
        Some(serde_json::json!({"name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "keys": self.bn1_state(), "preload": b.pre_info,
            "ledger": c.map(|c| serde_json::json!({"wallets": c.led.wallets(), "events": c.led.events(), "good": b.good, "seen": c.led.st.events, "resolved": c.led.st.resolved, "bounced": c.led.st.bounced})),
            "core": c.map(|c| serde_json::json!({"tokens": c.tokens(), "txs": c.n.txs, "events": c.n.events, "states": c.n.states, "on": c.n.on, "windows": c.n.windows, "papers": c.n.papers, "breaks": c.n.breaks})),
            "windows": b.n.arms, "not_armed": b.n.skips, "ends": b.n.ends, "paper": {"dumps": b.n.papers, "single": b.n.papers_single, "slide": b.n.papers - b.n.papers_single, "lag2": b.n.papers_lag2, "by_holder": b.n.papers_holder}, "live": x.live_json(),
            "notes": {"t2": b.n.note_t2, "ra": b.n.note_ra, "ra_mult": b.n.ra_mult}, "saves": b.n.saves, "save_errs": b.n.save_errs, "ctl_changes": b.ctl_changes, "ctl_errors": b.ctl_errors,
            "speed_us": {"tx_p50": tx.0, "tx_p99": tx.1, "slot_end_p50": sl.0, "slot_end_p99": sl.1}}))
    }
}

#[cfg(test)]
#[path = "dip90_bn1_tests.rs"]
mod dip90_bn1_tests;
