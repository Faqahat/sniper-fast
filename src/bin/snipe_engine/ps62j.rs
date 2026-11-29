// =====================================================================================================================
// dip62j (owner 11-30; study ~/sniper-studies/sniper-breaker1130): THE CIRCUIT BREAKER'S PERCENT THRESHOLD and its HOT SPEC KEY.
//   --presend-live-breaker N:L:W:P       L is SOL as before ("2:0.069:30:60"), or a PERCENT of the position's cost with a trailing %
//                                        ("2:14%:30:45" = 2 losses of >= 14% of what the position cost, any kind, within 30 min ->
//                                        no new buys for 45 min; the study's best on the long 125 ms runs). 0 < percent <= 100.
//   hot key "breaker_spec": "N:L:W:P"    (the ledger control file; the same syntax). Absent = the start flag. A bad value: the old
//                                        one stays + presend_live_ledger_mode {ok: false}. Accepted only when the run STARTED with
//                                        --presend-live-breaker (a run without it has no breaker to change). A change empties the
//                                        window of counted losses (they were counted under the old rule); a running pause stays.
//   The mode key "breaker": "log" | "live" (dip43) is unchanged: log = a trip is recorded, nothing is paused.
// THE PERCENT: a position's realized P&L against its COST = the sum of its buys' payer deltas (spend + fees + tip + the token
//   account's rent; a buy whose tx is not found: its cost estimate) - the same base the realized record's "buy_delta" has.
// RECORDS: presend_live_breaker gets "spec", "mode" and (percent rule) "last_pct"; the trip line says the rule in its own unit and, in
//   log mode, that nothing is paused. The status part shows the rule in force. Filter state "breaker_spec" and run_end "dip62j" only
//   once the hot key changed the rule. A SOL rule with the key unused = dip62i's tries, pauses and filter-state hash.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;

pub const KEY: &str = "breaker_spec";

/// a position's cost (lamports) from its buys' tx answers: the payer's delta when the tx was found, else the cost estimate (pure)
pub fn cost_of(bs: &[(Option<(i64, u64, bool)>, u64)]) -> u64 {
    bs.iter().map(|(b, c)| match b { Some((d, _, _)) if *d < 0 => d.unsigned_abs(), Some(_) => 0, None => *c }).sum()
}

/// the control file's key (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<(Kv<Breaker>, Option<String>), String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    Ok(match o.get(KEY).filter(|x| !x.is_null()) {
        None => (Kv::Absent, None),
        Some(x) => match x.as_str().map(Breaker::parse) {
            Some(Ok(b)) => (Kv::Val(b), None),
            Some(Err(e)) => (Kv::Bad, Some(format!("\"{KEY}\": {x} ({e:#})"))),
            None => (Kv::Bad, Some(format!("\"{KEY}\": {x} (a string N:L:W:P, L in SOL or with %, e.g. \"2:14%:30:45\")"))),
        },
    })
}

#[derive(Default)]
pub struct D62J {
    /// the start flag's rule (off: n = 0)
    pub start: Breaker,
    /// the hot key changed the rule at least once (the filter state / run_end name it from then on)
    pub show: bool,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub ctl_errors: u64, pub ctl_changes: u64,
    started: bool,
}

impl PsLive {
    /// the rule in force now
    pub(super) fn bk62_cur(&self) -> Breaker { *self.sh.brk_cur.lock().unwrap() }

    /// the start: the flag's rule to the shared copy; the control file's first read
    pub(super) fn bk62_start(&mut self) {
        if self.d62j.started { return; }
        self.d62j.started = true;
        self.d62j.start = self.cfg.breaker;
        *self.sh.brk_cur.lock().unwrap() = self.cfg.breaker;
        self.d62j.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        self.bk62_ctl_check(true);
    }

    pub(super) fn bk62_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.d62j.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.d62j.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.d62j.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.bk62_ctl_apply(got, &path);
    }

    /// apply the parsed key (the tests call it directly)
    pub(super) fn bk62_ctl_apply(&mut self, got: std::result::Result<(Kv<Breaker>, Option<String>), String>, path: &str) {
        let now = arbx::feeds::clock::now_ns();
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok((kv, err)) = got else { return };
        let was = self.bk62_cur();
        let want = match kv {
            Kv::Absent => self.d62j.start,
            Kv::Val(b) => b,
            Kv::Bad => { self.bk62_refuse(&err.unwrap_or_default(), path, now); return; }
        };
        if want == was { return; }
        if !self.d62j.start.on() { self.bk62_refuse(&format!("\"{KEY}\" needs --presend-live-breaker at the start (this run has no circuit breaker)"), path, now); return; }
        *self.sh.brk_cur.lock().unwrap() = want;
        // the losses counted so far were counted under the old rule
        self.sh.brk_losses.lock().unwrap().clear();
        self.d62j.show = true;
        self.d62j.ctl_changes += 1;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62j": {KEY: want.spec()}, "was": {"dip62j": {KEY: was.spec()}}, "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62j: {KEY} {} -> {} ({path}): CIRCUIT BREAKER now {} | the counted losses start again; a running pause stays",
            was.spec(), want.spec(), want.desc()));
    }
    fn bk62_refuse(&mut self, e: &str, path: &str, now: u64) {
        self.d62j.ctl_errors += 1;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "kept": self.bk62_cur().spec(), "path": path, "dip62j": true, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62j: \"{KEY}\" REFUSED ({e}): the old rule stays ({})", self.bk62_cur().spec()));
    }

    /// the filter state's part (only once the hot key changed the rule: else dip62i's state, its hash unchanged)
    pub(super) fn bk62_fs(&self) -> Option<serde_json::Value> { self.d62j.show.then(|| self.bk62_cur().spec().into()) }
    /// run_end's part (None while the hot key never changed the rule)
    pub(super) fn bk62_finish(&self) -> Option<serde_json::Value> {
        let d = &self.d62j;
        d.show.then(|| serde_json::json!({KEY: self.bk62_cur().spec(), "start": d.start.spec(), "ctl_changes": d.ctl_changes, "ctl_errors": d.ctl_errors}))
    }
}
