// =====================================================================================================================
// dip81 LC1 (Leader Copy 1; spec ~/sniper-handoff/dip81/SPEC_LC1.md, study ~/sniper-studies/sniper-lc1-1217): THE CONTROL READER and
// the PURE RULES of the arm ps81_lc1.rs (no clock, no I/O, no engine state). Every key is a hot key of the ledger control file
// (--presend-live-ledger-control; re-read every ~10 s on its mtime). EVERY "lc1*" KEY ABSENT = dip80 byte for byte (golden);
// "lc1": "off" with any other lc1 key = the same (nothing is written). A bad value: the old value stays +
// presend_live_ledger_mode {ok: false, key, err, dip81: true} + a "REFUSED" line. An unknown "lc1_*" key is refused aloud.
//   "lc1": "off" | "log" | "catch" | "probe" | "live"       absent = off
//        log   = arm decisions, leader buys, what a try would have carried, the paper value; NOTHING is sent
//        catch = REAL tries that can never buy (the guard's T = u64::MAX AND the buy's min tokens out = u64::MAX); own budget
//        probe / live = real buys at lc1_size_sol (the same engine behaviour; the name is the owner's stage)
//        A sending mode (catch / probe / live) in the file at the run's FIRST read is HELD at log until the key reads "log" /
//        "off" once; the same after an auto-stop. A sending mode is refused in a run that does not send (log). probe / live are
//        refused until the engine SAW a catch try of THIS run land on at least one lane (the WF1 lane-probe rule).
//   lists (hot reload on their mtime, a stat every 30 s; a bad file keeps the old list):
//        "lc1_hosts" /root/dip/lc1_hosts.json (JSON array of metadata URI hosts) | "lc1_leaders" /root/dip/lc1_leaders.json (JSON
//        array of <= 40 wallets: the 0x57 limit; more = refused)
//   arm:   "lc1_min_dev_sol" 2.0 | "lc1_win_from" 3 | "lc1_win_to" 80 | "lc1_max_vsol" 70 | "lc1_max_open" 1
//   tries: "lc1_leader_min_sol" 0.4 | "lc1_k" 3 (1..6; the seat study of 18 Dec: the optimum is 2-3) | "lc1_cu_limit" 110000 | "lc1_cu_price" 0 (micro-lamports per CU) |
//        "lc1_tip_sol" 0 (= the lane's own configured tip; else max(this, the lane kind's minimum)) | "lc1_max_tries_per_s" 20 |
//        "lc1_floor" "on" (the 0x57 curve floor B = the curve + the leader's minimum buy; "off": B = 0) | "lc1_guard_program" CYBER..
//   timing (the lead's 18 Dec correction: tries are scheduled by TARGET slot T, last valid slot = T, never the send slot):
//        "lc1_lead_ms" 80 (0..400): try i of target slot T's k leaves at start(T) - lc1_lead_ms + i x slot / k |
//        "lc1_stagger" "even" | "off" (default even; off = all k at start(T) - lc1_lead_ms) |
//        "lc1_slot_ms" 0 (0 = the engine's measured slot time, else 400; or 100..1000: the slot length the offsets and the
//        prediction of start(T) use)
//   size / exit: "lc1_size_sol" 0.49 | "lc1_exit_slots" 2 | "lc1_leader_exit" "off" | "log" | "live" (default log)
//   budgets: catch "lc1_catch_fee_budget_sol" 0.85, "lc1_catch_max_hours" 6 | probe / live "lc1_max_fills" 60, "lc1_loss_cap_sol"
//        1.0, "lc1_fail_fee_budget_sol" 2.6, "lc1_max_hours" 12, "lc1_stop_catch" 0.60
//   dip87 (each absent / false = dip82b byte for byte: not in the records' key set while false):
//        "lc1_catch_keep" false | true: in CATCH mode a T2 / RA / PD7 / wide / .. take-over does NOT end the catch window ("superseded");
//             it keeps its tries to its own end (win_to / mode / budget), journaled lc1_catch_kept + lc1_window_end {kept_after_supersede}
//             (catch tries cannot buy: no position / token-account clash). Probe / live windows are superseded as before
//        "lc1_last_valid_next" false | true: every LC1 try aimed at target slot T is valid through T + 1 (the guard's last valid slot);
//             the aim (T, the send times, the on-target statistics) and every price / size guard unchanged
// =====================================================================================================================
use super::ps55_mh1::Kv;
use super::*;
use serde_json::{json, Value};

pub const NAME: &str = "LC1";
pub const K_MODE: &str = "lc1";
pub const HOSTS_DEF: &str = "/root/dip/lc1_hosts.json";
pub const LEADERS_DEF: &str = "/root/dip/lc1_leaders.json";
/// dip84: the default is ps84_guardcfg::program() (--guard-program, else this id); kept for the record / tests
#[allow(dead_code)]
pub const PROGRAM_DEF: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
/// the 0x57 instruction reads at most this many watched accounts
pub const MAX_LEADERS: usize = arbx::wf1_live::MAX_N;
/// every key beside the mode, in the order of the records
pub const KEYS: [&str; 28] = ["lc1_hosts", "lc1_leaders", "lc1_guard_program", "lc1_min_dev_sol", "lc1_win_from", "lc1_win_to", "lc1_max_vsol", "lc1_max_open", "lc1_leader_min_sol", "lc1_k",
    "lc1_cu_limit", "lc1_cu_price", "lc1_tip_sol", "lc1_max_tries_per_s", "lc1_floor", "lc1_stagger", "lc1_slot_ms", "lc1_lead_ms", "lc1_size_sol", "lc1_exit_slots", "lc1_leader_exit", "lc1_catch_fee_budget_sol", "lc1_catch_max_hours",
    "lc1_max_fills", "lc1_loss_cap_sol", "lc1_fail_fee_budget_sol", "lc1_max_hours", "lc1_stop_catch"];
/// dip87: the two new keys (bools, default false; in the records only while true)
pub const KEYS87: [&str; 2] = ["lc1_catch_keep", "lc1_last_valid_next"];
/// THE AUTO-STOPS' fixed counts (the spec's): the catch rate after this many armed leader events; the realized P&L after this many
/// closed fills; the median trades-behind after this many fills, above this
pub const STOP_EVENTS: u64 = 50;
pub const STOP_PNL_FILLS: u64 = 40;
pub const STOP_BEHIND_FILLS: usize = 20;
pub const STOP_BEHIND_MED: f64 = 2.0;
/// the size's hard ceiling (SOL) whatever --max-sol says
pub const SIZE_MAX: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log, Catch, Probe, Live }
impl Mode {
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "catch" => Some(Mode::Catch), "probe" => Some(Mode::Probe), "live" => Some(Mode::Live), _ => None } }
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Catch => "catch", Mode::Probe => "probe", Mode::Live => "live" } }
    /// real transactions leave the engine
    pub fn sends(self) -> bool { matches!(self, Mode::Catch | Mode::Probe | Mode::Live) }
    /// a try of this mode can buy
    pub fn buys(self) -> bool { matches!(self, Mode::Probe | Mode::Live) }
}
/// "lc1_leader_exit"
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lx { Off, Log, Live }
impl Lx { pub fn s(self) -> &'static str { match self { Lx::Off => "off", Lx::Log => "log", Lx::Live => "live" } } }

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub hosts: String, pub leaders: String, pub program: Pk,
    pub min_dev: u64, pub win_from: u64, pub win_to: u64, pub max_vsol: u64, pub max_open: u64,
    pub leader_min: u64, pub k: u32, pub cu_limit: u32, pub cu_price: u64, pub tip: u64, pub tps: u32, pub floor: bool,
    /// "lc1_stagger": even = the k tries of a target slot spread over the slot; off = all at start - lead. "lc1_slot_ms": 0 = the
    /// engine's measured slot time. "lc1_lead_ms": the first try leaves this long before the target slot's start
    pub even: bool, pub slot_ms: u64, pub lead_ms: u64,
    pub size: u64, pub exit: u64, pub leader_exit: Lx,
    pub catch_fee: u64, pub catch_hours: f64, pub max_fills: u64, pub loss_cap: u64, pub fail_fee: u64, pub max_hours: f64, pub stop_catch: f64,
    /// --max-sol (the per-buy cap): the size never exceeds it
    pub cap: u64,
    /// dip87: "lc1_catch_keep", "lc1_last_valid_next"
    pub catch_keep: bool, pub lv_next: bool,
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
        Keys { hosts: HOSTS_DEF.into(), leaders: LEADERS_DEF.into(), program: ps84_guardcfg::program(), min_dev: 2_000_000_000, win_from: 3, win_to: 80, max_vsol: 70_000_000_000, max_open: 1,
            leader_min: 400_000_000, k: 3, cu_limit: 110_000, cu_price: 0, tip: 0, tps: 20, floor: true, even: true, slot_ms: 0, lead_ms: 80, size: 490_000_000u64.min(cap.max(10_000_000)), exit: 2, leader_exit: Lx::Log,
            catch_fee: 850_000_000, catch_hours: 6.0, max_fills: 60, loss_cap: 1_000_000_000, fail_fee: 2_600_000_000, max_hours: 12.0, stop_catch: 0.60, cap, catch_keep: false, lv_next: false }
    }
    /// one key's value as the records show it
    pub fn get(&self, k: &str) -> Value {
        let s = |v: u64| json!(v as f64 / 1e9);
        match k {
            "lc1_hosts" => json!(self.hosts), "lc1_leaders" => json!(self.leaders), "lc1_guard_program" => json!(b58(&self.program)), "lc1_min_dev_sol" => s(self.min_dev), "lc1_win_from" => json!(self.win_from),
            "lc1_win_to" => json!(self.win_to), "lc1_max_vsol" => s(self.max_vsol), "lc1_max_open" => json!(self.max_open), "lc1_leader_min_sol" => s(self.leader_min), "lc1_k" => json!(self.k),
            "lc1_cu_limit" => json!(self.cu_limit), "lc1_cu_price" => json!(self.cu_price), "lc1_tip_sol" => s(self.tip), "lc1_max_tries_per_s" => json!(self.tps), "lc1_floor" => json!(if self.floor { "on" } else { "off" }),
            "lc1_stagger" => json!(if self.even { "even" } else { "off" }), "lc1_slot_ms" => json!(self.slot_ms), "lc1_lead_ms" => json!(self.lead_ms),
            "lc1_size_sol" => s(self.size), "lc1_exit_slots" => json!(self.exit), "lc1_leader_exit" => json!(self.leader_exit.s()), "lc1_catch_fee_budget_sol" => s(self.catch_fee),
            "lc1_catch_max_hours" => json!(self.catch_hours), "lc1_max_fills" => json!(self.max_fills), "lc1_loss_cap_sol" => s(self.loss_cap), "lc1_fail_fee_budget_sol" => s(self.fail_fee),
            "lc1_max_hours" => json!(self.max_hours), "lc1_stop_catch" => json!(self.stop_catch),
            "lc1_catch_keep" => json!(self.catch_keep), "lc1_last_valid_next" => json!(self.lv_next), _ => Value::Null,
        }
    }
    /// one key's value against its range: set, or the reason it is refused (nothing changes then)
    pub fn set(&mut self, k: &str, x: &Value) -> std::result::Result<(), String> {
        let path = |x: &Value| x.as_str().filter(|s| !s.is_empty() && s.len() < 512).map(String::from).ok_or_else(|| format!("\"{k}\": {x} (a file path)"));
        match k {
            "lc1_hosts" => self.hosts = path(x)?,
            "lc1_leaders" => self.leaders = path(x)?,
            "lc1_guard_program" => {
                let s = x.as_str().ok_or_else(|| format!("\"{k}\": {x} (a program id)"))?;
                let g = arbx::wf1::pk(s).filter(|g| arbx::wf1::b58(g) == s).ok_or_else(|| format!("\"{k}\": {x} (not a public key)"))?;
                if g == [0u8; 32] || g == *arbx::snipe::PUMP || g == *arbx::pda::TOKEN_2022 || g == *arbx::pda::TOKEN_PROGRAM { return Err(format!("\"{k}\": {x} (that is not a guard program)")); }
                if !ps84_guardcfg::hot_ok(&g) { return Err(format!("\"{k}\": {x} ({})", ps84_guardcfg::hot_err())); }
                self.program = g;
            }
            "lc1_min_dev_sol" => self.min_dev = sol_of(x, k, 0.0, 100.0)?,
            "lc1_win_from" => self.win_from = int_of(x, k, 1, 400)?,
            "lc1_win_to" => self.win_to = int_of(x, k, 1, 400)?,
            "lc1_max_vsol" => self.max_vsol = sol_of(x, k, 30.0, 115.0)?,
            "lc1_max_open" => self.max_open = int_of(x, k, 1, 5)?,
            "lc1_leader_min_sol" => self.leader_min = sol_of(x, k, 0.01, 50.0)?,
            "lc1_k" => self.k = int_of(x, k, 1, 6)? as u32,
            // MEASURED 11-24 (sg_ops sim-wf1): a FILLING v1 try used 93,012 CU; below 95,000 a fill could run out of CU
            "lc1_cu_limit" => self.cu_limit = int_of(x, k, 95_000, 400_000)? as u32,
            "lc1_cu_price" => self.cu_price = int_of(x, k, 0, 3_000_000)?,
            "lc1_tip_sol" => { let v = sol_of(x, k, 0.0, 0.005)?; if v != 0 && v < 1_000 { return Err(format!("\"{k}\": {x} (0 = the lane's own tip, else >= 0.000001 SOL)")); } self.tip = v; }
            "lc1_max_tries_per_s" => self.tps = int_of(x, k, 1, 200)? as u32,
            "lc1_floor" => self.floor = match x.as_str() { Some("on") => true, Some("off") => false, _ => return Err(format!("\"{k}\": {x} (\"on\" | \"off\")")) },
            "lc1_stagger" => self.even = match x.as_str() { Some("even") => true, Some("off") => false, _ => return Err(format!("\"{k}\": {x} (\"off\" | \"even\")")) },
            "lc1_slot_ms" => self.slot_ms = match x.as_u64() { Some(0) => 0, _ => int_of(x, k, 100, 1_000).map_err(|e| format!("{e}, or 0 = the engine's measured slot time"))? },
            "lc1_lead_ms" => self.lead_ms = int_of(x, k, 0, 400)?,
            "lc1_size_sol" => {
                let hi = SIZE_MAX.min(self.cap.max(10_000_000));
                let v = sol_of(x, k, 0.01, 1.0)?;
                if v > hi { return Err(format!("\"{k}\": {x} (SOL, <= {} = --max-sol)", hi as f64 / 1e9)); }
                self.size = v;
            }
            "lc1_exit_slots" => self.exit = int_of(x, k, 1, 40)?,
            "lc1_leader_exit" => self.leader_exit = match x.as_str() { Some("off") => Lx::Off, Some("log") => Lx::Log, Some("live") => Lx::Live, _ => return Err(format!("\"{k}\": {x} (\"off\" | \"log\" | \"live\")")) },
            "lc1_catch_fee_budget_sol" => self.catch_fee = sol_of(x, k, 0.001, 20.0)?,
            "lc1_catch_max_hours" => self.catch_hours = f_of(x, k, 0.01, 48.0)?,
            "lc1_max_fills" => self.max_fills = int_of(x, k, 1, 100_000)?,
            "lc1_loss_cap_sol" => self.loss_cap = sol_of(x, k, 0.001, 20.0)?,
            "lc1_fail_fee_budget_sol" => self.fail_fee = sol_of(x, k, 0.001, 20.0)?,
            "lc1_max_hours" => self.max_hours = f_of(x, k, 0.01, 72.0)?,
            "lc1_stop_catch" => self.stop_catch = f_of(x, k, 0.0, 1.0)?,
            "lc1_catch_keep" => self.catch_keep = x.as_bool().ok_or_else(|| format!("\"{k}\": {x} (true | false)"))?,
            "lc1_last_valid_next" => self.lv_next = x.as_bool().ok_or_else(|| format!("\"{k}\": {x} (true | false)"))?,
            _ => return Err(format!("\"{k}\": unknown LC1 key")),
        }
        Ok(())
    }
    /// the records' key set: KEYS, then dip87's keys only while true (false = dip82b's records)
    pub fn json(&self) -> Value {
        let mut m: serde_json::Map<String, Value> = KEYS.iter().map(|k| (k.to_string(), self.get(k))).collect();
        for k in KEYS87 { if self.get(k) == json!(true) { m.insert(k.to_string(), json!(true)); } }
        Value::Object(m)
    }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<Mode>, pub vals: Vec<(&'static str, Kv<Value>)>, pub errs: Vec<(&'static str, String)>,
    /// the file names an lc1 key at all
    pub any: bool }

/// the control file's LC1 keys (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { mode: Kv::Absent, vals: Vec::with_capacity(KEYS.len()), errs: Vec::new(), any: false };
    match o.get(K_MODE) {
        None | Some(Value::Null) => {}
        Some(x) => { c.any = true; match x.as_str().and_then(Mode::parse) { Some(m) => c.mode = Kv::Val(m), None => { c.mode = Kv::Bad; c.errs.push((K_MODE, format!("\"{K_MODE}\": {x} (off | log | catch | probe | live)"))); } } }
    }
    let mut scratch = Keys::defaults(cap);
    for k in KEYS.iter().chain(KEYS87.iter()) {
        match o.get(*k) {
            None | Some(Value::Null) => c.vals.push((k, Kv::Absent)),
            Some(x) => { c.any = true; match scratch.set(k, x) { Ok(()) => c.vals.push((k, Kv::Val(x.clone()))), Err(e) => { c.vals.push((k, Kv::Bad)); c.errs.push((k, e)); } } }
        }
    }
    // the window: from <= to on the values the file gives (absent = the default)
    if scratch.win_to < scratch.win_from {
        for v in c.vals.iter_mut().filter(|v| v.0 == "lc1_win_from" || v.0 == "lc1_win_to") { if matches!(v.1, Kv::Val(_)) { v.1 = Kv::Bad; } }
        c.errs.push(("lc1_win_to", format!("\"lc1_win_to\" {} is before \"lc1_win_from\" {}", scratch.win_to, scratch.win_from)));
    }
    for k in o.keys().filter(|k| k.starts_with("lc1_") && !KEYS.contains(&k.as_str()) && !KEYS87.contains(&k.as_str())) { c.any = true; c.errs.push(("lc1_?", format!("\"{k}\": unknown LC1 key"))); }
    Ok(c)
}

/// dip87: the guard's last valid slot of a try aimed at target slot `tgt` ("lc1_last_valid_next": T + 1, else T)
#[inline]
pub fn last_valid(tgt: u64, next: bool) -> u64 { if next { tgt + 1 } else { tgt } }

/// the keys in force after a parsed file: absent = the default, a bad value = the old one
pub fn keys_after(c: &Ctl, old: &Keys, cap: u64) -> Keys {
    let mut k = Keys::defaults(cap);
    for (key, v) in &c.vals {
        match v { Kv::Absent => {}, Kv::Val(x) => { let _ = k.set(key, x); } Kv::Bad => { let _ = k.set(key, &old.get(key)); } }
    }
    if k.win_to < k.win_from { k.win_from = old.win_from; k.win_to = old.win_to; }
    k
}

/// THE MODE MACHINE (pure)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modes { pub mode: Option<Mode>, pub held: Option<&'static str>, pub first_done: bool }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step { pub mode: Mode, pub held: Option<&'static str>, pub refused: Option<&'static str> }
impl Modes {
    pub fn cur(&self) -> Mode { self.mode.unwrap_or(Mode::Off) }
    /// one read of the key. `dry` = the run does not send; `seen` = the engine saw a catch try of this run land; `guard` = a guard
    /// program is set. -> the mode now, why a sending mode is held (stays until the key reads log / off), why it is refused
    pub fn step(&mut self, c: &Kv<Mode>, dry: bool, seen: bool) -> Step {
        let asked = match c { Kv::Absent => Mode::Off, Kv::Bad => return Step { mode: self.cur(), held: None, refused: None }, Kv::Val(m) => *m };
        let first = !self.first_done;
        self.first_done = true;
        if !asked.sends() { self.held = None; self.mode = Some(asked); return Step { mode: asked, held: None, refused: None }; }
        if dry { self.mode = Some(Mode::Log); return Step { mode: Mode::Log, held: None, refused: Some("dry_run") }; }
        if first && self.held.is_none() { self.held = Some("start"); }
        if let Some(h) = self.held { self.mode = Some(Mode::Log); return Step { mode: Mode::Log, held: Some(h), refused: None }; }
        if asked.buys() && !seen {
            // (the mode stays where it is: a running catch goes on)
            let m = match self.cur() { Mode::Catch => Mode::Catch, _ => Mode::Log };
            self.mode = Some(m);
            return Step { mode: m, held: None, refused: Some("no_catch_seen") };
        }
        self.mode = Some(asked);
        Step { mode: asked, held: None, refused: None }
    }
    /// an auto-stop: back to log, held until the key reads log / off
    pub fn latch(&mut self, why: &'static str) { self.held = Some(why); self.mode = Some(Mode::Log); }
}

// ---------------------------------------------------------------------------------------------------------------- the stops
/// what the stops look at (lamports, seconds)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StopIn { pub catch_fee: u64, pub catch_secs: f64, pub fills: u64, pub realized: i64, pub realized_n: u64, pub fail_fee: u64, pub buy_secs: f64, pub ev_armed: u64, pub ev_caught: u64, pub behind: Vec<u64> }
pub fn median(v: &[u64]) -> Option<f64> {
    if v.is_empty() { return None; }
    let mut s = v.to_vec(); s.sort_unstable();
    let n = s.len();
    Some(if n % 2 == 1 { s[n / 2] as f64 } else { (s[n / 2 - 1] as f64 + s[n / 2] as f64) / 2.0 })
}
/// THE AUTO-STOP of the mode in force (pure): a budget, or one of the three stage stops -> (its name, what)
pub fn stop_why(mode: Mode, s: &StopIn, k: &Keys) -> Option<(&'static str, String)> {
    let sol = |v: u64| v as f64 / 1e9;
    match mode {
        Mode::Catch => {
            if s.catch_fee >= k.catch_fee { return Some(("catch_fee_budget", format!("catch tries' fees {:.6} SOL >= {:.6}", sol(s.catch_fee), sol(k.catch_fee)))); }
            if s.catch_secs >= k.catch_hours * 3600.0 { return Some(("catch_max_hours", format!("{:.2} h in catch >= {}", s.catch_secs / 3600.0, k.catch_hours))); }
            None
        }
        Mode::Probe | Mode::Live => {
            if s.fills >= k.max_fills { return Some(("max_fills", format!("{} fills >= {}", s.fills, k.max_fills))); }
            if s.realized <= -(k.loss_cap as i64) { return Some(("loss_cap", format!("realized {:+.6} SOL <= -{:.6}", s.realized as f64 / 1e9, sol(k.loss_cap)))); }
            if s.fail_fee >= k.fail_fee { return Some(("fail_fee_budget", format!("failed-try fees {:.6} SOL >= {:.6}", sol(s.fail_fee), sol(k.fail_fee)))); }
            if s.buy_secs >= k.max_hours * 3600.0 { return Some(("max_hours", format!("{:.2} h in probe / live >= {}", s.buy_secs / 3600.0, k.max_hours))); }
            if s.ev_armed >= STOP_EVENTS && (s.ev_caught as f64) < k.stop_catch * s.ev_armed as f64 {
                return Some(("catch_rate", format!("caught {} of {} armed leader events = {:.1}% < {:.0}%", s.ev_caught, s.ev_armed, s.ev_caught as f64 / s.ev_armed as f64 * 100.0, k.stop_catch * 100.0)));
            }
            if s.realized_n >= STOP_PNL_FILLS && s.realized <= 0 { return Some(("pnl_after_40", format!("realized {:+.6} SOL <= 0 after {} closed fills", s.realized as f64 / 1e9, s.realized_n))); }
            if s.behind.len() >= STOP_BEHIND_FILLS { if let Some(m) = median(&s.behind).filter(|m| *m > STOP_BEHIND_MED) { return Some(("trades_behind", format!("median trades behind the leader {m} > {STOP_BEHIND_MED} over {} fills", s.behind.len()))); } }
            None
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------------------------- the arm rule
/// a metadata URI's host, lower case (scheme, user, port, path cut); None: no host (ipfs://.., empty, a bare word)
pub fn uri_host(uri: &str) -> Option<String> {
    let u = uri.trim();
    let rest = u.split_once("://").map(|(sch, r)| (sch.to_ascii_lowercase(), r));
    let r = match rest { Some((sch, r)) if sch == "http" || sch == "https" => r, Some(_) => return None, None => u };
    let h = r.split(['/', '?', '#']).next().unwrap_or("");
    let h = h.rsplit('@').next().unwrap_or("");
    let h = h.split(':').next().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || !h.contains('.') || h.len() > 253 || !h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_') { return None; }
    Some(h)
}
/// THE ARM RULE at the create (pure): None = arm; else why not ("mayhem", "dev_sol", "no_host", "host")
pub fn arm_why(dev_lamports: u64, mayhem: bool, host: Option<&str>, hosts: &FxHashSet<String>, k: &Keys) -> Option<&'static str> {
    if mayhem { return Some("mayhem"); }
    if dev_lamports < k.min_dev { return Some("dev_sol"); }
    match host { None => Some("no_host"), Some(h) if !hosts.contains(h) => Some("host"), _ => None }
}
/// the try window of a mint created in slot `c`: (first, last) slot
pub fn window(c: u64, k: &Keys) -> (u64, u64) { (c + k.win_from, c + k.win_to) }

/// the host list file (pure): a JSON array of hosts, or {"hosts": [..]} -> lower-case set. Err: keep the old list
pub fn parse_hosts(b: &[u8]) -> std::result::Result<FxHashSet<String>, String> {
    let v: Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let a = v.as_array().or_else(|| v.get("hosts").and_then(|x| x.as_array())).ok_or("not an array of hosts (or {\"hosts\": [..]})")?;
    let mut out = FxHashSet::default();
    for x in a {
        let s = x.as_str().ok_or_else(|| format!("{x}: not a host"))?.trim().to_ascii_lowercase();
        if uri_host(&s).as_deref() != Some(s.as_str()) { return Err(format!("\"{s}\": not a host name")); }
        out.insert(s);
    }
    if out.is_empty() { return Err("no host".into()); }
    if out.len() > 4_096 { return Err(format!("{} hosts (at most 4096)", out.len())); }
    Ok(out)
}
/// the leader list file (pure): a JSON array of wallets, or {"leaders": [..]}, in order, no repeats, 1..=40 (the 0x57 limit: a
/// longer list is REFUSED, never cut silently)
pub fn parse_leaders(b: &[u8]) -> std::result::Result<Vec<Pk>, String> {
    let v: Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let a = v.as_array().or_else(|| v.get("leaders").and_then(|x| x.as_array())).ok_or("not an array of wallets (or {\"leaders\": [..]})")?;
    let mut out: Vec<Pk> = Vec::with_capacity(a.len());
    for x in a {
        let s = x.as_str().ok_or_else(|| format!("{x}: not a wallet"))?;
        let k = arbx::wf1::pk(s).filter(|k| arbx::wf1::b58(k) == s && *k != [0u8; 32]).ok_or_else(|| format!("\"{s}\": not a public key"))?;
        if out.contains(&k) { return Err(format!("\"{s}\": listed twice")); }
        out.push(k);
    }
    if out.is_empty() { return Err("no wallet".into()); }
    if out.len() > MAX_LEADERS { return Err(format!("{} wallets: the guard instruction 0x57 reads at most {MAX_LEADERS}", out.len())); }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------- the try's values
/// T (raw tokens) = what `leader_min` lamports (fee on top) buy at the curve (vsol, vtok); never 0. CATCH: u64::MAX (no account can
/// hold it: the guard fails "no_watched_holder" on every catch try)
pub fn t_of(vsol: u64, vtok: u64, leader_min: u64, fr: f64, catch: bool) -> u64 { if catch { u64::MAX } else { pl::buy_out(vsol, vtok, leader_min, fr).max(1) } }
/// B (the 0x57 curve floor, lamports of virtual SOL) = the curve + the leader's minimum buy net of the fee ("lc1_floor": "off" = 0)
pub fn floor_of(vsol: u64, leader_min: u64, fr: f64, on: bool) -> u64 { if !on { 0 } else { vsol.saturating_add((leader_min as f64 / (1.0 + fr)) as u64) } }
/// THE PRICE CAP: min tokens out = what `size` (fee on top) buys with the curve at `max_vsol` on the pool's own constant: the buy
/// fills only while the curve's virtual SOL is at or below max_vsol (above it: pump's 6042). CATCH: the caller signs u64::MAX.
/// -> (min tokens out, the limit price, the limit state's virtual SOL); None: no pool / the curve is already above the cap
pub fn cap_min_out(vsol: u64, vtok: u64, size: u64, fr: f64, max_vsol: u64) -> Option<(u64, f64, u64)> {
    if vsol == 0 || vtok == 0 || size == 0 || vsol > max_vsol || !(0.0..1.0).contains(&fr) { return None; }
    let vl = (max_vsol as f64).min(pl::UNTRADE_V as f64 - 1.0);
    let tl = vsol as f64 * vtok as f64 / vl;
    let x = size as f64 / (1.0 + fr);
    let q = (tl * x / (vl + x)).floor();
    if !(q >= 1.0) { return None; }
    Some((q as u64, vl / tl, vl as u64))
}
/// the watched accounts of a try: every leader's token account whose leader holds 0 of the mint now (`hold` bit i = leader i holds)
pub fn watch(atas: &[Pk], hold: u64) -> Vec<Pk> { atas.iter().enumerate().filter(|(i, _)| hold & (1u64 << i) == 0).map(|(_, a)| *a).take(MAX_LEADERS).collect() }
/// a try's tip on its lane: "lc1_tip_sol" 0 = the lane's own tip (the run's --presend-live-tip when given: WF1's rule); else the
/// key, never below the lane kind's minimum. None: an untipped lane
pub fn tip_of(key_tip: u64, lane: Option<(Pk, u64)>, run_tip: Option<u64>, lane_min: u64) -> Option<(Pk, u64)> {
    lane.map(|(a, l)| (a, if key_tip == 0 { run_tip.unwrap_or(l) } else { key_tip.max(lane_min) }))
}

/// the slot length (ns) the timing uses: "lc1_slot_ms" when set, else the engine's measured slot time (`measured_ns`; 0 = none: 400 ms)
pub fn slot_len_ns(slot_ms: u64, measured_ns: u64) -> u64 { if slot_ms > 0 { slot_ms * 1_000_000 } else if measured_ns > 0 { measured_ns } else { 400_000_000 } }
/// THE SEND TIME of try `i` (0-based) of a TARGET slot's `k`, relative to that slot's start (ns, signed: negative = before it):
/// -lc1_lead_ms + i x slot / k ("lc1_stagger": "off": every try at -lc1_lead_ms)
pub fn send_off_ns(i: u32, k: u32, lead_ms: u64, slot_ns: u64, even: bool) -> i64 { -(lead_ms as i64) * 1_000_000 + if even { (i as u64 * slot_ns / k.max(1) as u64) as i64 } else { 0 } }
/// the k send times of a target slot (ms vs its start)
#[allow(dead_code)]
pub fn send_offsets_ms(k: u32, lead_ms: u64, slot_ms: u64, even: bool) -> Vec<f64> { (0..k.max(1)).map(|i| send_off_ns(i, k, lead_ms, slot_ms * 1_000_000, even) as f64 / 1e6).collect() }
/// where a try landed against its target slot: 0 on target, 1 early (a slot before it: still valid), 2 late (after it: the guard's slot
/// check fails it)
pub fn landing(target: u64, land: u64) -> usize { if land == target { 0 } else if land < target { 1 } else { 2 } }
/// THE ON-TARGET WARNING: the share of the last `ON_TARGET_N` landed tries that landed in their target slot is under `ON_TARGET_MIN`
pub const ON_TARGET_N: usize = 500;
pub const ON_TARGET_MIN: f64 = 0.60;
pub fn on_target_warn(last: &VecDeque<bool>) -> Option<f64> {
    if last.len() < ON_TARGET_N { return None; }
    let share = last.iter().filter(|x| **x).count() as f64 / last.len() as f64;
    (share < ON_TARGET_MIN).then_some(share)
}

/// THE RATE GUARD: a HARD cap of tries in any rolling second (no burst)
#[derive(Clone, Debug)]
pub struct RateWin { pub cap: u32, q: VecDeque<u64> }
impl RateWin {
    pub fn new(cap: u32) -> RateWin { RateWin { cap: cap.max(1), q: VecDeque::new() } }
    /// a try may go at `now` (mono ns)
    pub fn ok(&mut self, now: u64) -> bool {
        while self.q.front().is_some_and(|t| t.saturating_add(1_000_000_000) <= now) { self.q.pop_front(); }
        (self.q.len() as u32) < self.cap
    }
    pub fn take(&mut self, now: u64) { self.q.push_back(now); }
    #[allow(dead_code)]
    pub fn used(&self) -> usize { self.q.len() }
}
/// the due tries' order when the cap bites: the newest arms first (the highest arm number)
/// (a stable sort: tries of one arm keep their order)
pub fn newest_first<T>(due: &mut [T], seq: impl Fn(&T) -> u64) { due.sort_by(|a, b| seq(b).cmp(&seq(a))); }

// ---------------------------------------------------------------------------------------------------------------- the events
/// the mint's trades strictly between the leader's buy and our try in the leader's slot (`tape` = the mint's trades (slot, block index))
pub fn trades_behind(tape: &VecDeque<(u64, u32)>, slot: u64, leader_idx: u32, our_idx: u32) -> u64 { tape.iter().filter(|(s, i)| *s == slot && *i > leader_idx && *i < our_idx).count() as u64 }
/// what the engine knows about one leader buy when its slot is settled
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EvIn {
    /// the mint was armed by LC1 and the buy's slot is inside its try window
    pub armed: bool,
    /// the leader already held before this buy (left out of the tries), or we already hold / bought this mint
    pub held: bool,
    /// the mode sent at that slot (catch / probe / live)
    pub sending: bool,
    /// why the sender sent no try in that slot, when it said so
    pub why: Option<&'static str>,
    pub sent: u32,
    /// the tries were catch tries (they fail at the guard by design)
    pub catch: bool,
    /// the landed tries of the slot: (block index, result)
    pub lands: Vec<(u32, String)>,
    pub leader_idx: u32,
}
/// -> (CAUGHT = a try of ours landed behind the leader in his slot, whatever its result (the seat is known then); the miss reason:
/// why there was no catch, or why the try behind him did not buy; the first landed try after the leader: its index in `lands`)
pub fn judge(e: &EvIn) -> (bool, Option<&'static str>, Option<usize>) {
    if !e.armed { return (false, Some("not_armed"), None); }
    if e.held { return (false, Some("held"), None); }
    let first = e.lands.iter().enumerate().filter(|(_, l)| l.0 > e.leader_idx).min_by_key(|(_, l)| l.0).map(|(i, _)| i);
    if let Some(i) = first {
        // a try sat behind the leader in his slot: CAUGHT. Catch: it fails at the guard by design; probe / live: why it did not buy
        return (true, match e.lands[i].1.as_str() {
            "ok" => None,
            "g1_no_holder" if e.catch => None,
            "6042" => Some("price_cap"),
            "ata_exists" | "g3_own" => Some("held"),
            _ => Some("other"),
        }, first);
    }
    if !e.lands.is_empty() { return (false, Some("all_before"), None); }
    if e.sent > 0 { return (false, Some("unseen"), None); }
    (false, Some(match e.why {
        Some("lc1_vsol") | Some("untradeable") => "vsol",
        Some("lc1_rate") | Some("lc1_queue_full") | Some("lc1_reserve_lane") | Some("lc1_reserve_global") | Some("rate_path") | Some("rate_global") | Some("rate_path_config") => "rate",
        // a budget / stop of LC1's or the run's (the mode went back to log, max open, the kill switch, the breaker, the pause window)
        Some("lc1_max_open") | Some("lc1_mode") | Some("lc1_list") | Some("stopped") | Some("breaker") | Some("pause_window") | Some("paused_reactive_position") | Some("paused_presend_position") => "budget",
        Some("lc1_no_leaders") | Some("bought") => "held",
        None if !e.sending => "budget",
        None => "no_try",
        _ => "other",
    }), None)
}
/// THE PAPER VALUE of one event (lamports): `size` bought right behind the leader's buy (the curve after it), sold whole at the curve
/// `end` (the last state of the exit slot); our own price impact ignored (the study's replay)
pub fn paper(after: (u64, u64), end: (u64, u64), size: u64, fr: f64) -> i64 {
    let tok = pl::buy_out(after.0, after.1, size, fr);
    let out = arbx::dip::sell_sol_out(end.0, end.1, tok) as f64 * (1.0 - fr);
    out as i64 - size as i64
}
/// the trades-behind histogram's bucket: 0, 1, 2, 3, 4+
pub fn hist_i(behind: u64) -> usize { (behind as usize).min(4) }
