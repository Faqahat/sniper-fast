// =====================================================================================================================
// dip62m part 3 (owner 12-01): THE KILL SWITCH and THE PROFIT LOCK as hot keys of the ledger control file.
//   "max_loss_sol": X            the kill switch: no new buys once the run's PnL is below -X (start: --max-loss-sol)
//   "profit_lock_min_sol": M     the profit lock's minimum give-back      (start: --profit-lock-min-sol / --profit-lock M,F)
//   "profit_lock_frac": F        its fraction of the peak profit, (0, 1]  (start: --profit-lock-frac)
//   The balance task (dipmode.rs) reads the three values at every 2 s poll from atomics; only this reader writes them. Absent key
//   = the start flag's value. The lock's keys need the lock ON at the start (they never switch it on or off).
// THE DIRECTION OF RISK (from the code: the lock's floor = max(-cap, peak - max(M, F x peak))): for all three a SMALLER value stops
//   the run sooner = LOWER risk; a LARGER value lets it lose / give back more = HIGHER risk.
// THE SAFETY RULE
//   lower risk (a smaller value)    applies AT ONCE (it can trip the switch / the lock at the next poll: that is what was asked)
//   higher risk (a larger value)    is NOT applied on the read that first shows it: it is PENDING. It applies only when a LATER
//                                   version of the file (a later read, at least 10 s after) still carries exactly the same value.
//                                   Any other value in between (a bad one too) cancels it. A key removed from the file asks for the
//                                   start value: when that is larger than the value now it is a raise like any other.
//   never: 0 / negative / "off" (neither can be disabled), max_loss_sol above 3 x the start flag's, profit_lock_min_sol above
//   1000 SOL, profit_lock_frac outside (0, 1]. A kill switch / lock that already tripped is never un-tripped (the task has ended;
//   no key reaches it).
// RECORDS: presend_live_ledger_mode {ok: true, "dip62m_risk": {key: new}, "was": {...}, "how": "lowered" | "confirmed"} for an
//   applied change; {ok: true, "dip62m_risk_pending": {key: value}, ...} for a raise waiting for its confirmation;
//   {ok: true, "dip62m_risk_cancelled": {key: value}}; {ok: false, key, err, dip62m: true} for a refused value. A line each.
//   The filter state carries a key only while its value is not the start's. No key in the file = nothing is ever written.
// =====================================================================================================================
use super::*;

pub const KEYS: [&str; 3] = ["max_loss_sol", "profit_lock_min_sol", "profit_lock_frac"];
/// max_loss_sol never above this x the start flag's
pub const CAP_X: f64 = 3.0;
/// a raise is confirmed by a later read at least this many seconds after it was first seen
pub const CONFIRM_S: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step { Same, Lowered, Pending, Waiting, Confirmed, Cancelled }

/// a raise waiting for its confirmation: (the value, the file version that first showed it, when: s)
pub type Pend = Option<(f64, u64, u64)>;

/// ONE KEY, ONE READ (pure): the value now `cur`, the value the file asks for `want`, the pending raise, this read's version and
/// time -> (the value from now on, the pending raise from now on, what happened). A smaller value is lower risk for every key.
pub fn step(cur: f64, want: f64, pend: Pend, ver: u64, now_s: u64) -> (f64, Pend, Step) {
    if want == cur { return (cur, None, if pend.is_some() { Step::Cancelled } else { Step::Same }); }
    if want < cur { return (want, None, Step::Lowered); }
    match pend {
        Some((v, pv, pt)) if v == want => if ver != pv && now_s >= pt + CONFIRM_S { (want, None, Step::Confirmed) } else { (cur, pend, Step::Waiting) },
        _ => (cur, Some((want, ver, now_s)), Step::Pending),
    }
}

/// a key's value from the file (pure): lamports for the two SOL keys, the fraction for the third. `start`: the start values
pub fn parse(i: usize, x: &serde_json::Value, start: &[f64; 3]) -> std::result::Result<f64, String> {
    let f = x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| format!("\"{}\": {x} is not a number (it can not be switched off)", KEYS[i]))?;
    match i {
        0 => {
            let hi = start[0] * CAP_X / 1e9;
            if !(f > 0.0 && f <= hi) { return Err(format!("\"{}\": {f} (SOL, above 0 and at most {CAP_X} x the start's = {hi})", KEYS[0])); }
            Ok((f * 1e9).round())
        }
        1 => { if !(f > 0.0 && f <= 1_000.0) { return Err(format!("\"{}\": {f} (SOL, above 0)", KEYS[1])); } Ok((f * 1e9).round()) }
        _ => { if !(f > 0.0 && f <= 1.0) { return Err(format!("\"{}\": {f} (a fraction in (0, 1])", KEYS[2])); } Ok(f) }
    }
}
/// a value as the records show it (SOL / the fraction)
pub fn show(i: usize, v: f64) -> f64 { if i < 2 { v / 1e9 } else { v } }

/// the main loop's state
#[derive(Default)]
pub struct R62 {
    /// the start values [kill switch lamports, lock M lamports, lock F] and whether the lock is on (None: not known yet / not a live run)
    pub start: Option<([f64; 3], bool)>,
    pub cur: [f64; 3],
    pub pend: [Pend; 3],
    /// the values go to the balance task's atomics (false: a test's start values)
    publish: bool,
    ctl: Option<(Option<std::time::SystemTime>, Instant)>,
    t0: Option<Instant>,
    /// file versions read; the tests' clock (s)
    pub ver: u64, pub clock_s: Option<u64>,
    pub changes: u64, pub pendings: u64, pub cancelled: u64, pub refused: u64,
}

impl PsLive {
    /// the start values as the run's own task has them (a live run only); the tests give theirs
    pub(super) fn r62_set_start(&mut self, cap: f64, lock: Option<(f64, f64)>, publish: bool) {
        let s = [cap, lock.map_or(0.0, |l| l.0), lock.map_or(0.0, |l| l.1)];
        self.r62.start = Some((s, lock.is_some()));
        self.r62.cur = s;
        self.r62.publish = publish;
    }

    /// the control file's three keys (every ~10 s from tick, on its mtime; `force`: now). Nothing without a control file / a live run
    pub(super) fn r62_ctl_check(&mut self, force: bool) {
        let Some(path) = self.cfg.ledger_ctl.clone() else { return };
        let (mt0, at) = self.r62.ctl.unwrap_or((None, Instant::now() - Duration::from_secs(60)));
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let first = self.r62.ctl.is_none();
        self.r62.ctl = Some((mt, Instant::now()));
        if !force && !first && mt == mt0 { return; }
        // the start values: the balance task's own (set when a live run starts it)
        if self.r62.start.is_none() {
            let cap = KS_CAP.load(Ordering::SeqCst);
            if cap > 0 {
                let lock = PL_ON.load(Ordering::SeqCst).then(|| (PL_M.load(Ordering::SeqCst) as f64, f64::from_bits(PL_F.load(Ordering::SeqCst))));
                self.r62_set_start(cap as f64, lock, true);
            }
        }
        let Ok(b) = std::fs::read(&path) else { return };
        // a file that is not a JSON object: the other readers of the same file say so; nothing changes here
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) else { return };
        if v.is_object() { self.r62_apply(&v, &path); }
    }

    /// one read of the file (the tests call it directly): each key through `step`
    pub(super) fn r62_apply(&mut self, v: &serde_json::Value, path: &str) {
        let now_s = self.r62.clock_s.unwrap_or_else(|| self.r62.t0.get_or_insert_with(Instant::now).elapsed().as_secs());
        self.r62.ver += 1;
        let ver = self.r62.ver;
        let t = arbx::feeds::clock::now_ns();
        let mut touched = false;
        for (i, k) in KEYS.iter().enumerate() {
            let x = v.get(*k).filter(|x| !x.is_null());
            let Some((start, lock)) = self.r62.start else {
                // not a live run (no kill switch to move): a key is refused once per read
                if x.is_some() { self.r62_refuse(i, "ignored: this run has no balance kill switch (not --live)".into(), path, t); }
                continue;
            };
            if i > 0 && !lock {
                if x.is_some() { self.r62_refuse(i, "ignored: needs the profit lock at the start (--profit-lock-min-sol); a key never switches it on".into(), path, t); }
                continue;
            }
            let (cur, pend) = (self.r62.cur[i], self.r62.pend[i]);
            let want = match x {
                None => start[i],
                Some(x) => match parse(i, x, &start) {
                    Ok(w) => w,
                    Err(e) => {
                        // a bad value: refused, and a raise waiting for its confirmation is cancelled
                        self.r62_refuse(i, e, path, t);
                        if let Some((pv, _, _)) = pend { self.r62.pend[i] = None; self.r62_note(i, "cancelled", pv, cur, path, t); }
                        continue;
                    }
                },
            };
            let (new, np, st) = step(cur, want, pend, ver, now_s);
            self.r62.cur[i] = new; self.r62.pend[i] = np;
            match st {
                Step::Same | Step::Waiting => {}
                Step::Lowered => { touched = true; self.r62_note(i, "lowered", new, cur, path, t); }
                Step::Confirmed => { touched = true; self.r62_note(i, "confirmed", new, cur, path, t); }
                Step::Pending => {
                    // another value was waiting: it is gone
                    if let Some((pv, _, _)) = pend { self.r62_note(i, "cancelled", pv, cur, path, t); }
                    self.r62_note(i, "pending", want, cur, path, t);
                }
                Step::Cancelled => { if let Some((pv, _, _)) = pend { self.r62_note(i, "cancelled", pv, cur, path, t); } }
            }
        }
        if touched {
            if self.r62.publish {
                KS_CAP.store(self.r62.cur[0] as i64, Ordering::SeqCst);
                if self.r62.start.is_some_and(|s| s.1) { PL_M.store(self.r62.cur[1] as i64, Ordering::SeqCst); PL_F.store(self.r62.cur[2].to_bits(), Ordering::SeqCst); }
            }
            self.fs_refresh("control");
        }
    }

    fn r62_refuse(&mut self, i: usize, e: String, path: &str, t: u64) {
        self.r62.refused += 1;
        let kept = show(i, self.r62.cur[i]);
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEYS[i], "err": e, "kept": kept, "path": path, "dip62m": true, "t": t}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62m risk: \"{}\" REFUSED ({e}): stays {kept}", KEYS[i]));
    }

    /// a change / a pending raise / a cancelled one: its record and line (`val`: the value concerned, `cur`: the value before)
    fn r62_note(&mut self, i: usize, how: &'static str, val: f64, cur: f64, path: &str, t: u64) {
        let (k, v, c) = (KEYS[i], show(i, val), show(i, cur));
        match how {
            "pending" => {
                self.r62.pendings += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62m_risk_pending": {k: v}, "now": {k: c}, "confirm": format!("write the same value again in a later file version (>= {CONFIRM_S} s later)"), "path": path, "t": t}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62m risk: {k} {c} -> {v} RAISES the risk: PENDING, NOT applied (stays {c}) | to confirm: write the same value again in a later version of the file, at least {CONFIRM_S} s from now; any other value cancels it ({path})"));
            }
            "cancelled" => {
                self.r62.cancelled += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62m_risk_cancelled": {k: v}, "now": {k: show(i, self.r62.cur[i])}, "path": path, "t": t}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62m risk: the pending raise of {k} to {v} is CANCELLED (the file no longer carries it): {k} is {}", show(i, self.r62.cur[i])));
            }
            _ => {
                self.r62.changes += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62m_risk": {k: v}, "was": {"dip62m_risk": {k: c}}, "how": how, "path": path, "t": t}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip62m risk: {k} {c} -> {v} ({}) | applies at the balance task's next poll (2 s){} ({path})",
                    if how == "lowered" { "lower risk: applied at once" } else { "a raise, CONFIRMED by a second file version" },
                    match i { 0 => "; the kill switch stops new buys below the new loss", _ => "; the lock's floor follows from the peak so far" }));
            }
        }
    }

    /// the filter state's part: a key only while its value is not the start's
    pub(super) fn r62_fs(&self) -> Vec<(&'static str, serde_json::Value)> {
        let Some((s, _)) = self.r62.start else { return Vec::new() };
        (0..3).filter(|i| self.r62.cur[*i] != s[*i]).map(|i| (KEYS[i], show(i, self.r62.cur[i]).into())).collect()
    }
    /// run_end's part (None while no key was ever read and nothing changed)
    pub(super) fn r62_finish(&self) -> Option<serde_json::Value> {
        let r = &self.r62;
        if r.changes + r.pendings + r.cancelled + r.refused == 0 { return None; }
        let vals = |v: &[f64; 3]| serde_json::json!({KEYS[0]: show(0, v[0]), KEYS[1]: show(1, v[1]), KEYS[2]: show(2, v[2])});
        Some(serde_json::json!({"now": vals(&r.cur), "start": r.start.map(|s| vals(&s.0)), "lock": r.start.map(|s| s.1), "changes": r.changes, "pending": r.pendings, "cancelled": r.cancelled, "refused": r.refused,
            "waiting": (0..3).filter_map(|i| r.pend[i].map(|p| serde_json::json!({KEYS[i]: show(i, p.0)}))).collect::<Vec<_>>()}))
    }
}
