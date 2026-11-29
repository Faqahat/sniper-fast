// =====================================================================================================================
// dip62i (owner 11-30; study ~/sniper-studies/sniper-lossfilter1129 §2.1): THE PD7 RIVAL GATE "pd7_rival" - LOG AT THE START.
//   --presend-live-pd7-rival log         the gate runs in LOG ("off" / absent = off = dip62h; "live" at the start is REFUSED: the gate
//                                        goes live by the hot key only)
//   --presend-live-pd7-rival-max N       the threshold (default 4, the study's; 0..15)
//   needs --presend-live-predl7 on and --presend-live-rival-gate (the rival tap = the executed feed's failed txs; psrival49.rs)
//   hot keys (the ledger control file, read with the "predl7" key): "pd7_rival": "off" | "log" | "live", "pd7_rival_max": N.
//     Absent = the start values. A bad value: the old one stays + presend_live_ledger_mode {ok: false}. A "live" that is in the
//     file at the run's FIRST read is HELD at log (said once) until the key reads something else: write "log", then "live".
// THE RULE (per PD7 try, at its signing slot s; the T2 rival gate's own count, psrival49::RgSnap::rivals):
//     rivals = DISTINCT fee payers (never ours) of failed slippage-type txs naming the mint in slots [s - N, s - 1]
//              (N = --presend-live-rival-gate-slots, 20)
//     would  = rivals <= MAX
//   log:  every real PD7 try is SENT; its verdict is on its records.          live: a "would" try is WITHHELD (not-sent
//   "pd7_rival_withheld"). FAIL OPEN (never withheld, the reason recorded): "stale" = no slippage fail seen on any mint for 60 s,
//   "blind" = the executed feed's blind episode. Probe tries are never judged. A window armed while the gate was off is not judged.
// WHERE: the PD7 window's own copy of the mint's rival payers (Pd7W.rv), taken at the ARM and refreshed by the main loop when a rival
//   fails on the mint (psrival49::rg49_drain); the sender: that copy + 4 relaxed atomic loads, no lock, no allocation.
//   The T2 rival gate (--presend-live-rival-gate, "rival_gate") is NOT changed: its own copy (SWin.rg) and its verdict stay as they are.
// RECORDS: presend_live_predl7_arm "pd7_rival" {rivals, max, mode, blocked, open?} (every PD7 arm, paper or live; rivals in the N slots
//   up to and including the arm slot); presend_attempt / presend_live_fill / presend_live_realized "pd7_rival" {rivals, max, on,
//   blocked, open?} (the try's own verdict); per window with a would / withheld / open try: presend_live_pd7_rival {tries, passed,
//   withheld, would, open, rivals_min, rivals_max} (a record only, no line); the status part, the filter state ("pd7_rival") and
//   run_end ("dip62i"). OFF (no flag) = every record, line, try and filter-state hash is dip62h's.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;
use super::psrival49::{RgSnap, ShRg, STALE_NS};

pub const KEY: &str = "pd7_rival";
pub const KEY_MAX: &str = "pd7_rival_max";
pub const MAX_DEF: u32 = 4;
pub const MAX_HI: u32 = 15;
pub const SKIP: &str = "pd7_rival_withheld";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RMode { Off, Log, Live }
impl RMode {
    pub fn s(self) -> &'static str { match self { RMode::Off => "off", RMode::Log => "log", RMode::Live => "live" } }
    pub fn parse(s: &str) -> Option<RMode> { match s { "off" => Some(RMode::Off), "log" => Some(RMode::Log), "live" => Some(RMode::Live), _ => None } }
}

/// the start flags
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RvCfg { pub on: bool, pub max: u32 }
impl RvCfg {
    pub fn off() -> RvCfg { RvCfg { on: false, max: MAX_DEF } }
    /// `flags` = pslive's D62IFLAGS; `pd7_on` = --presend-live-predl7 on; `tap` = --presend-live-rival-gate given (the rival tap runs)
    pub fn from_argv(argv: &[String], flags: &[&str; 2], pd7_on: bool, tap: bool) -> Result<RvCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let [f_on, f_max] = *flags;
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let on = match arg(f_on).as_deref() {
            None | Some("off") => false,
            Some("log") => true,
            Some("live") => bail!("{f_on} live: refused (the gate starts at log; it goes live by the hot key \"{KEY}\" only)"),
            Some(x) => bail!("{f_on} {x}: off | log"),
        };
        if !on {
            if has(f_max) { bail!("{f_max} needs {f_on} log"); }
            return Ok(RvCfg::off());
        }
        if !pd7_on { bail!("{f_on} needs --presend-live-predl7 on (it judges PD7 tries)"); }
        if !tap { bail!("{f_on} needs {} (the rival tap: the failed txs of the executed feed)", psrival49::FLAG); }
        let max = match arg(f_max) { None => MAX_DEF, Some(v) => v.parse::<u32>().ok().filter(|x| *x <= MAX_HI).with_context(|| format!("{f_max} {v}: an integer 0..{MAX_HI}"))? };
        Ok(RvCfg { on: true, max })
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"mode": if self.on { "log" } else { "off" }, "max": self.max}) }
}

/// the control file's keys (pure: unit-tested). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<RMode>, pub max: Kv<u32>, pub errs: Vec<(&'static str, String)> }
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(KEY).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str().and_then(RMode::parse) { Some(m) => Kv::Val(m), None => { errs.push((KEY, format!("\"{KEY}\": {x} (off | log | live)"))); Kv::Bad } },
    };
    let max = match o.get(KEY_MAX).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_u64().filter(|n| *n <= MAX_HI as u64) { Some(n) => Kv::Val(n as u32), None => { errs.push((KEY_MAX, format!("\"{KEY_MAX}\": {x} (an integer 0..{MAX_HI})"))); Kv::Bad } },
    };
    Ok(Ctl { mode, max, errs })
}

/// the sender's view (atomics)
#[derive(Default)]
pub struct ShRv {
    /// 0 = off; else 1 << 63 | max << 32 | slots
    pub spec: AtomicU64,
    pub live: AtomicBool,
    /// [passed, withheld, would, open]
    pub n: [AtomicU64; 4],
}
impl ShRv {
    pub fn set(&self, mode: RMode, max: u32, slots: u64) {
        self.live.store(mode == RMode::Live, Ordering::Release);
        self.spec.store(if mode == RMode::Off { 0 } else { 1 << 63 | (max as u64) << 32 | slots.clamp(1, 0xFFFF_FFFF) }, Ordering::Release);
    }
}

/// why the gate cannot judge now (fail open): the T2 rival gate's own two reasons
#[inline]
pub fn open_of(rg: &ShRg, now: u64) -> Option<&'static str> {
    let lf = rg.last_fail.load(Ordering::Relaxed);
    if lf == 0 || now.saturating_sub(lf) > STALE_NS { Some("stale") } else if rg.blind.load(Ordering::Relaxed) { Some("blind") } else { None }
}

/// a PD7 try's verdict
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rv7 { pub rivals: u32, pub max: u32, pub live: bool, pub would: bool, pub open: Option<&'static str> }
impl Rv7 {
    pub fn withhold(&self) -> bool { self.live && self.would && self.open.is_none() }
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"rivals": self.rivals, "max": self.max, "on": if self.live { "live" } else { "log" }, "blocked": self.would});
        if let Some(o) = self.open { j["open"] = o.into(); }
        j
    }
    fn idx(&self) -> usize { if !self.would { 0 } else if self.open.is_some() { 3 } else if self.live { 1 } else { 2 } }
}

/// the sender's gate: a PD7 window's real tries only (`snap` = the window's copy; `on` false: armed with the gate off). Lock-free
#[inline]
pub fn gate(sh: &ShRv, rg: &ShRg, snap: &RgSnap, probe: bool, slot: u64, now: u64) -> Option<Rv7> {
    if !snap.on || probe { return None; }
    let sp = sh.spec.load(Ordering::Relaxed);
    if sp == 0 { return None; }
    let (max, slots) = (((sp >> 32) & 0xFFFF) as u32, sp & 0xFFFF_FFFF);
    let rivals = snap.rivals(slot, slots);
    let v = Rv7 { rivals, max, live: sh.live.load(Ordering::Relaxed), would: rivals <= max, open: open_of(rg, now) };
    sh.n[v.idx()].fetch_add(1, Ordering::Relaxed);
    Some(v)
}

/// the sender's per-window counts; a window with a would / withheld / open try gets one summary record ~2 s after its last try
#[derive(Default)]
pub struct SendRv { w: FxHashMap<u64, SumW>, at: u64 }
struct SumW { mint: Pk, c: [u32; 4], rmin: u32, rmax: u32, open: &'static str, last: u64, live: bool, max: u32 }
impl SendRv {
    pub fn note(&mut self, w: u64, mint: Pk, v: &Rv7, now: u64) {
        let e = self.w.entry(w).or_insert(SumW { mint, c: [0; 4], rmin: u32::MAX, rmax: 0, open: "", last: now, live: v.live, max: v.max });
        e.c[v.idx()] += 1; e.rmin = e.rmin.min(v.rivals); e.rmax = e.rmax.max(v.rivals); e.last = now; e.live = v.live; e.max = v.max;
        if let Some(o) = v.open { e.open = o; }
    }
    pub fn flush(&mut self, out: &crossbeam_channel::Sender<Out>, now: u64, all: bool) {
        if self.w.is_empty() || (!all && now < self.at + 1_000_000_000) { return; }
        self.at = now;
        let done: Vec<u64> = self.w.iter().filter(|(_, e)| all || now > e.last + 2_000_000_000).map(|(k, _)| *k).collect();
        for k in done {
            let Some(e) = self.w.remove(&k) else { continue };
            // every try passed: nothing to say (its attempts carry their verdicts)
            if e.c[1] + e.c[2] + e.c[3] == 0 { continue; }
            let mut r = serde_json::json!({"ev": "presend_live_pd7_rival", "w": k, "mint": b58(&e.mint), "kind": "predl7", "mode": if e.live { "live" } else { "log" }, "max": e.max,
                "tries": e.c.iter().sum::<u32>(), "passed": e.c[0], "withheld": e.c[1], "would": e.c[2], "open": e.c[3], "rivals_min": if e.rmin == u32::MAX { 0 } else { e.rmin }, "rivals_max": e.rmax,
                "t": arbx::feeds::clock::now_ns()});
            if !e.open.is_empty() { r["open_why"] = e.open.into(); }
            let _ = out.send(Out::Rec(r));
        }
    }
}

/// the main loop's state
pub struct D62I {
    pub cfg: RvCfg,
    pub mode: RMode,
    pub max: u32,
    /// a "live" found at the run's first read: held at log until the key reads something else
    pub held: bool,
    first_done: bool,
    /// PD7 arms judged (paper or live) / would block at the arm; fills judged / would block
    pub arms: u64, pub arms_would: u64, pub fills: u64, pub fills_would: u64,
    /// per window its fill's verdict (the realized record's)
    pub done: FxHashMap<u64, serde_json::Value>,
    pub ctl_changes: u64, pub ctl_errors: u64,
}
impl D62I {
    pub fn new(cfg: &RvCfg) -> D62I {
        D62I { cfg: *cfg, mode: if cfg.on { RMode::Log } else { RMode::Off }, max: cfg.max, held: false, first_done: false, arms: 0, arms_would: 0, fills: 0, fills_would: 0,
            done: FxHashMap::default(), ctl_changes: 0, ctl_errors: 0 }
    }
    pub fn on(&self) -> bool { self.cfg.on && self.mode != RMode::Off }
}

impl PsLive {
    /// the start (before the PD7 control file's first read): the sender's values and the flag's line (nothing without the flag)
    pub(super) fn rv62_start(&mut self) {
        if !self.d62i.cfg.on { return; }
        self.sh.rv7.set(self.d62i.mode, self.d62i.max, self.cfg.rival_slots);
        self.line(format!("DIP62I PD7 RIVAL GATE: LOG at the start (hot keys \"{KEY}\": off | log | live, \"{KEY_MAX}\": 0..{MAX_HI}) | a PD7 try signed in slot s is marked \"blocked\" when rivals <= {} (distinct payers of failed slippage txs on the mint in the {} slots before s) | log: every try sent, the verdict on its records | live: such a try is WITHHELD ({SKIP}); fail open on a stale fail stream / a blind feed",
            self.d62i.max, self.cfg.rival_slots));
    }

    /// a mint's rival payers now, for a PD7 window armed now (`on` false with the gate off / no rival tap)
    pub(super) fn rv62_snap(&self, mint: &Pk) -> RgSnap {
        match self.rg49.as_ref() {
            Some(r) if self.d62i.on() => { let mut s = r.mints.get(mint).copied().unwrap_or_default(); s.on = true; s }
            _ => RgSnap::default(),
        }
    }

    /// a PD7 arm (paper or live): the arm record's part (None with the gate off). Rivals in the N slots up to and including `slot`
    pub(super) fn rv62_arm(&mut self, mint: &Pk, slot: u64) -> Option<serde_json::Value> {
        if !self.d62i.on() { return None; }
        let s = self.rg49.as_ref()?.mints.get(mint).copied().unwrap_or_default();
        let rivals = s.rivals(slot + 1, self.cfg.rival_slots);
        let would = rivals <= self.d62i.max;
        self.d62i.arms += 1;
        if would { self.d62i.arms_would += 1; }
        let mut j = serde_json::json!({"rivals": rivals, "max": self.d62i.max, "mode": self.d62i.mode.s(), "blocked": would});
        if let Some(o) = open_of(&self.sh.rg, arbx::fast::mono_ns()) { j["open"] = o.into(); }
        Some(j)
    }

    /// rivals failed on these mints (psrival49::rg49_drain): the armed PD7 windows' copies follow (nothing with the gate off)
    pub(super) fn rv62_touch(&mut self, touched: &[Pk]) {
        if !self.d62i.on() { return; }
        let snaps: Vec<(u64, RgSnap)> = touched.iter().filter_map(|m| { let id = *self.armed.get(m)?; self.pd7_w(id).then(|| (id, self.rv62_snap(m))) }).collect();
        if snaps.is_empty() { return; }
        let mut g = self.sh.wins.lock().unwrap();
        for (id, s) in snaps { if let Some(x) = g.iter_mut().find(|w| w.id == id).and_then(|w| w.pd7.as_mut()) { if x.rv.on { x.rv = s; } } }
    }

    /// a PD7 fill (its try's verdict): the counters and the realized record's copy
    pub(super) fn rv62_fill(&mut self, w: u64, v: &Rv7) {
        self.d62i.fills += 1;
        if v.would { self.d62i.fills_would += 1; }
        if self.d62i.done.len() > 8192 { self.d62i.done.clear(); }
        self.d62i.done.insert(w, v.json());
    }
    /// the realized record of window `w` (None: not a judged PD7 fill)
    pub(super) fn rv62_realized(&self, w: u64) -> Option<serde_json::Value> { self.d62i.done.get(&w).cloned() }

    /// the control file's keys (read with the "predl7" key; nothing without the flag)
    pub(super) fn rv62_ctl_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        if !self.d62i.cfg.on { return; }
        let first = !self.d62i.first_done;
        self.d62i.first_done = true;
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok(c) = got else { return };
        let now = arbx::feeds::clock::now_ns();
        for (k, e) in &c.errs {
            self.d62i.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62i": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62i: \"{k}\" REFUSED ({e}): the old value stays ({} / max {})", self.d62i.mode.s(), self.d62i.max));
        }
        let (was, was_max) = (self.d62i.mode, self.d62i.max);
        let mut want = match c.mode { Kv::Absent => RMode::Log, Kv::Val(m) => m, Kv::Bad => was };
        // a "live" in the file at the run's first read is held at log until the key reads something else
        let mut held_now = false;
        if c.mode == Kv::Val(RMode::Live) {
            if first { self.d62i.held = true; held_now = true; }
            if self.d62i.held { want = RMode::Log; }
        } else if c.mode != Kv::Bad { self.d62i.held = false; }
        let max = match c.max { Kv::Absent => self.d62i.cfg.max, Kv::Val(n) => n, Kv::Bad => was_max };
        if held_now {
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": "held", "kept": want.s(), "path": path, "dip62i": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62i: \"{KEY}\": \"live\" HELD at {}: it was in the control file when the run started (write \"log\", then \"live\")", want.s()));
        }
        if want == was && max == was_max { return; }
        self.d62i.mode = want; self.d62i.max = max;
        self.d62i.ctl_changes += 1;
        self.sh.rv7.set(want, max, self.cfg.rival_slots);
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62i": {KEY: want.s(), KEY_MAX: max}, "was": {"dip62i": {KEY: was.s(), KEY_MAX: was_max}}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62i: {KEY} {} -> {}, max {} -> {} ({path}){}", was.s(), want.s(), was_max, max,
            match want { RMode::Live => " | LIVE: a PD7 try with rivals <= max is WITHHELD", RMode::Log => " | LOG: verdicts recorded, every try sent", RMode::Off => " | OFF: nothing judged" }));
    }

    /// the filter state's part (None without the flag: dip62h's state, its hash unchanged)
    pub(super) fn rv62_fs(&self) -> Option<serde_json::Value> { self.d62i.cfg.on.then(|| serde_json::json!({"mode": self.d62i.mode.s(), "max": self.d62i.max})) }
    /// the 60 s status line's part ("" without the flag)
    pub(super) fn rv62_status(&self) -> String {
        if !self.d62i.cfg.on { return String::new(); }
        let d = &self.d62i;
        let n: Vec<u64> = self.sh.rv7.n.iter().map(|x| x.load(Ordering::Relaxed)).collect();
        format!(" | DIP62I PD7 RIVAL {} max {}{}: arms {} (blocked {}) | tries passed {} withheld {} would {} open {} | fills {} (blocked {}){}", d.mode.s().to_uppercase(), d.max,
            if d.held { " (live HELD)" } else { "" }, d.arms, d.arms_would, n[0], n[1], n[2], n[3], d.fills, d.fills_would,
            if d.ctl_errors > 0 { format!(" (control errors {})", d.ctl_errors) } else { String::new() })
    }
    /// run_end's part (None without the flag)
    pub(super) fn rv62_finish(&self) -> Option<serde_json::Value> {
        let d = &self.d62i;
        if !d.cfg.on { return None; }
        let n: Vec<u64> = self.sh.rv7.n.iter().map(|x| x.load(Ordering::Relaxed)).collect();
        Some(serde_json::json!({KEY: d.mode.s(), KEY_MAX: d.max, "start": d.cfg.json(), "slots": self.cfg.rival_slots, "arms": d.arms, "arms_blocked": d.arms_would,
            "tries": {"passed": n[0], "withheld": n[1], "would": n[2], "open": n[3]}, "fills": d.fills, "fills_blocked": d.fills_would, "ctl_changes": d.ctl_changes, "ctl_errors": d.ctl_errors}))
    }
}
