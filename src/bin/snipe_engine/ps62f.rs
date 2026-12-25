// =====================================================================================================================
// dip62f (owner 11-26 "make sure all re-arms can accept slot and timer exits"): THE RE-ARM POSITIONS' OWN EXIT.
// dip62e: a re-arm position exits as a T2 one: the run's slot timer (--presend-exit-slots) and, when on, the run's ms timer
// (--presend-live-exit-ms / "exit_ms" / the exit A/B), whichever is due first. dip62f lets the re-arm kind carry its own values:
//   --presend-rearm-exit-slots N   hot key "rearm_exit_slots"   an integer 1..64: sell when the feed reaches fill slot + N
//   --presend-rearm-exit-ms X      hot key "rearm_exit_ms"      an integer 25..60000: sell X ms after our fill is seen
// Both need --presend-live-rearm on. EVERYTHING HERE IS OFF BY DEFAULT: without a flag / key every record, line and filter-state
// hash is dip62e's. Each value on its own: one not set = the run's (the slot timer: --presend-exit-slots; the ms timer: the run's
// --presend-live-exit-ms / "exit_ms" / exit A/B value, 0 = none). THE FIRST OF THE TWO FIRES (pslive::time_exit_due_w, the run
// exit's own rule: "time-ms", then "time-limit", then the wall-clock backstop = max(the run's, the own slot timer's)).
// A position takes the values AT ITS OPENING (its fill; a status-opened / read-found position the same): a change of a key
// applies to re-arm positions FILLED AFTER it, an open position keeps its exit. The exact-exit wake-up (next_exit_in) follows a
// re-arm position's own ms timer, also when the run has no ms timer.
// WHICH RE-ARMS: there is one re-arm kind in the engine, armed by one function (psrearm::rearm_arm): the window after a whale
// dump, armed at once or DEFERRED (the waiting window); its filters (QUIET stop, R5, the fleet rule, the per-mint cap, the fresh
// skip) only decide whether it arms. Every position of such a window is PPos.rearm (fill / status / read-found) and is covered.
// UNCHANGED: TP / SL, the dump exit, the lots exit, the sell path, every other kind's exit (T2, wide, PD7, MH1, BT, WF1).
// HOT KEYS: read from --presend-live-ledger-control every ~10 s (its mtime); absent = the start flag; a bad value is refused with
// a presend_live_ledger_mode {ok:false} record and the old value stays; a change = a record {"dip62f": {key: new}} and a line.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;

// the flags: pslive.rs D62FFLAGS (the start-up flag check reads the names there)
pub const KEYS: [&str; 2] = ["rearm_exit_slots", "rearm_exit_ms"];
/// the keys' ranges (inclusive)
pub const RANGE: [(u64, u64); 2] = [(1, 64), (25, 60_000)];

/// the re-arm positions' own exit (None = the run's)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rx { pub slots: Option<u64>, pub ms: Option<u64> }

impl Rx {
    pub fn get(&self, i: usize) -> Option<u64> { [self.slots, self.ms][i] }
    pub fn set(&mut self, i: usize, v: Option<u64>) { if i == 0 { self.slots = v } else { self.ms = v } }
    pub fn any(&self) -> bool { self.slots.is_some() || self.ms.is_some() }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({KEYS[0]: self.slots, KEYS[1]: self.ms}) }

    /// the start flags. `rearm_on` = --presend-live-rearm on
    pub fn from_argv(argv: &[String], rearm_on: bool) -> Result<Rx> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        for f in D62FFLAGS.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        if !rearm_on { if let Some(f) = D62FFLAGS.iter().find(|f| has(f)) { bail!("{f} needs --presend-live-rearm on"); } }
        let mut v = Rx::default();
        for (i, f) in D62FFLAGS.iter().enumerate() {
            let Some(s) = arg(f) else { continue };
            let x = s.parse::<u64>().map(serde_json::Value::from).unwrap_or(serde_json::Value::Null);
            v.set(i, Some(check(i, f, &x).map_err(|e| anyhow::anyhow!("{f} {s}: refused ({e})"))?));
        }
        Ok(v)
    }
}

/// one key's value against its range
pub fn check(i: usize, k: &str, x: &serde_json::Value) -> std::result::Result<u64, String> {
    let (lo, hi) = RANGE[i];
    let what = ["slots after the fill", "ms after the fill"][i];
    x.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("\"{k}\": {x} (an integer {lo}..{hi}: {what})"))
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub kv: [Kv<u64>; 2], pub errs: Vec<(&'static str, String)> }

/// the control file's dip62f re-arm exit keys (pure: unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut c = Ctl { kv: [Kv::Absent; 2], errs: Vec::new() };
    for (i, k) in KEYS.iter().enumerate() {
        if let Some(x) = o.get(*k).filter(|x| !x.is_null()) { match check(i, k, x) { Ok(n) => c.kv[i] = Kv::Val(n), Err(e) => { c.kv[i] = Kv::Bad; c.errs.push((k, e)); } } }
    }
    Ok(c)
}

/// the values after a control file read (pure): absent = the start's, bad = the current one
pub fn resolve(c: &Ctl, start: &Rx, cur: &Rx) -> Rx {
    let mut n = *cur;
    for i in 0..KEYS.len() { n.set(i, match c.kv[i] { Kv::Absent => start.get(i), Kv::Bad => cur.get(i), Kv::Val(v) => Some(v) }); }
    n
}

/// the probe's dip62f re-arm exit state
pub struct D62F {
    pub start: Rx, pub cur: Rx,
    /// a value is or was set (the records / the status name them from then on)
    pub show: bool,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub ctl_errors: u64, pub ctl_changes: u64,
    started: bool,
    /// per re-arm position (pid): its own exit, taken at its opening (only when one was set then)
    pub px: std::collections::BTreeMap<u64, Rx>,
}
impl D62F {
    pub fn new(v: &Rx) -> D62F { D62F { start: *v, cur: *v, show: v.any(), ctl: None, ctl_errors: 0, ctl_changes: 0, started: false, px: Default::default() } }
}

fn txt(v: Option<u64>) -> String { v.map_or("-".to_string(), |x| x.to_string()) }

impl PsLive {
    /// the start: the record and the line (only with a flag), the control file's first read
    pub(super) fn rx62_start(&mut self) {
        if self.d62f.started { return; }
        self.d62f.started = true;
        let v = self.d62f.cur;
        if self.d62f.show {
            self.rec(serde_json::json!({"ev": "presend_live_rearm_exit_start", "values": v.json(), "run": {"exit_slots": self.cfg.exit_slots, "exit_ms": self.cfg.exit_ms}, "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("DIP62F RE-ARM EXIT: a re-arm position sells {} slot(s) after its fill (- = the run's {}) or {} ms after it (- = the run's {}), whichever is first | TP / SL / dump exit unchanged | hot keys {}",
                txt(v.slots), self.cfg.exit_slots, txt(v.ms), self.cfg.exit_ms, KEYS.join(", ")));
        }
        self.d62f.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        self.rx62_ctl_check(true);
    }

    pub(super) fn rx62_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.d62f.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.d62f.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.d62f.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.rx62_ctl_apply(got, &path);
    }

    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn rx62_ctl_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let now = arbx::feeds::clock::now_ns();
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok(mut c) = got else { return };
        if !self.cfg.rearm.on {
            for i in 0..KEYS.len() {
                if matches!(c.kv[i], Kv::Val(_)) { c.kv[i] = Kv::Bad; c.errs.push((KEYS[i], format!("\"{}\": --presend-live-rearm on was not given at the start", KEYS[i]))); }
            }
        }
        for (k, e) in &c.errs {
            self.d62f.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip62f": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62f: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let (start, cur) = (self.d62f.start, self.d62f.cur);
        let new = resolve(&c, &start, &cur);
        if new == cur { return; }
        self.d62f.cur = new;
        self.d62f.show = true;
        for (i, k) in KEYS.iter().enumerate() {
            let (was, want) = (cur.get(i), new.get(i));
            if was == want { continue; }
            self.d62f.ctl_changes += 1;
            let what = if i == 0 { format!("a re-arm position FILLED from now on sells {} slot(s) after its fill (- = the run's {})", txt(want), self.cfg.exit_slots) }
                else { format!("a re-arm position FILLED from now on sells {} ms after its fill (- = the run's ms timer)", txt(want)) };
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62f": {*k: want}, "was": {"dip62f": {*k: was}}, "path": path, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip62f: {k} {} -> {} ({path}): {what}; open positions keep theirs; the first of the slot / ms timer fires", txt(was), txt(want)));
        }
        // the filter state follows at the next tick (fs_tick's automatic check)
    }

    /// a position opened (pid): a re-arm position takes the re-arm exit of now (nothing while none is set)
    pub(super) fn rx62_pos_open(&mut self, pid: u64) {
        let mut v = self.d62f.cur;
        // dip90: a state arm's position (BOUNCER / SEER): its own "<arm>_exit_slots" / "_exit_ms" over the RA position's values
        if self.x90.any { if let Some((s, ms)) = self.pos.values().find(|p| p.pid == pid && p.rearm).and_then(|p| self.x90_exit_keys(p.w)) { v.slots = s.or(v.slots); v.ms = ms.or(v.ms); } }
        // dip102: a SELLER position has no take profit and no stop loss (its exit: ps101_sl1live.rs); nothing for any other
        if self.sl1.lv.run && self.pos.values().any(|p| p.pid == pid && self.x90_arm_of(p.w) == Some(super::ps90_x::SL1)) { self.f47.px.insert(pid, (0, 0.0, 0.0)); }
        if !v.any() || !self.pos.values().any(|p| p.pid == pid && p.rearm) { return; }
        self.d62f.px.insert(pid, v);
        while self.d62f.px.len() > 4096 { let k = *self.d62f.px.keys().next().unwrap(); self.d62f.px.remove(&k); }
    }
    /// a re-arm position's own exit: (slot timer, ms timer; each the run's when not set); None: not one / nothing was set at its opening
    pub(super) fn rx62_exit(&self, pid: u64) -> Option<(u64, u64)> {
        if self.d62f.px.is_empty() { return None; }
        self.d62f.px.get(&pid).map(|r| (r.slots.unwrap_or(self.cfg.exit_slots), r.ms.unwrap_or_else(|| self.b43_exit_ms(pid))))
    }
    /// its wall-clock backstop: max(the run's, its own slot timer's)
    pub(super) fn rx62_wall(&self, pid: u64) -> Option<u64> {
        if self.d62f.px.is_empty() { return None; }
        let s = self.d62f.px.get(&pid)?.slots?;
        Some(ps52_predl7::pd7_wall_ms(self.wall43(), s, self.d43.deadman_live))
    }
    /// an open position carries an own ms timer (the exact-exit wake-up then runs without the run's ms timer too)
    pub(super) fn rx62_ms_open(&self) -> bool { !self.d62f.px.is_empty() && self.pos.values().any(|p| p.exit.is_none() && self.d62f.px.get(&p.pid).is_some_and(|r| r.ms.is_some())) }
    /// the filter state's part (only once a value is or was set: else dip62e's state, its hash unchanged)
    pub(super) fn rx62_fs(&self) -> Option<serde_json::Value> { self.d62f.show.then(|| self.d62f.cur.json()) }
    /// the 60 s status line's part ("" while nothing is set)
    pub(super) fn rx62_status(&self) -> String {
        if !self.d62f.show { return String::new(); }
        let v = &self.d62f.cur;
        format!(" | DIP62F re-arm exit slots {} ms {} (- = the run's){}", txt(v.slots), txt(v.ms), if self.d62f.ctl_errors > 0 { format!(" (control errors {})", self.d62f.ctl_errors) } else { String::new() })
    }
    /// run_end's part (None while nothing is or was set)
    pub(super) fn rx62_finish(&self) -> Option<serde_json::Value> {
        self.d62f.show.then(|| serde_json::json!({"rearm_exit": {"values": self.d62f.cur.json(), "start": self.d62f.start.json(), "ctl_changes": self.d62f.ctl_changes, "ctl_errors": self.d62f.ctl_errors, "positions": self.d62f.px.len()}}))
    }
}
