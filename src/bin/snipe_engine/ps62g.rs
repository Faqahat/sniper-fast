// =====================================================================================================================
// dip62g (owner 11-27, a lane refusing every try mid-run: "astralane-ps" 429 / 400): THE "lanes_off" HOT KEY — switch pre-send
// send lanes OFF / ON during a run, without a restart.
//   "lanes_off": ["astralane-ps"]      a list of lane names (a string "a,b" / "a+b" works too); "" / [] / absent = none off
// A switched-off lane is NEVER chosen for a pre-send try of ANY kind: every kind picks its lane in ONE place, the sender's route
// pick (pslive.rs sender: T2, re-arm, PD7, the dip46 probes through ps43_b::pick_route; MH1 ps55_mh1::pick, BT ps57_bt::pick,
// WF1 ps62_wf1::pick, each with its own lane list on top). With lanes off the pick runs over the route's lanes that are ON, in
// route order, with the same rotation ((w.n + w.id) mod the lanes left) and the same re-route / per-path rate caps / global cap.
// WF1's lane probe sends nothing on a switched-off lane (a "lane_off" record instead); WF1 live never uses one (the same pick).
// REFUSED (a presend_live_ledger_mode {ok:false} record + a line; the old value stays): not a string / list of strings, an unknown
// lane (the refusal lists the run's lanes), every lane of a route class off, every lane a kind may use (its -lanes flag) off.
// UNCHANGED: the sells (sell fan-out / reactive paths: not pre-send routes), tips, CU prices, fees, the lanes themselves.
// OFF BY DEFAULT: while the key was never set every record, line, try and filter-state hash is dip62f's (the sender's only extra
// work is one relaxed load per try). A change = presend_live_ledger_mode {"dip62g": {"lanes_off": [...]}, "was": ...} + a line;
// the filter state's "lanes_off", the status part and run_end's "dip62g" appear once the key is or was set.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;

pub const KEY: &str = "lanes_off";

/// the run's routes from the --presend-live-routes spec ("class=a+b;class=c"): (class, its lanes in route order), classes sorted
pub fn routes_of(spec: &str) -> Vec<(String, Vec<String>)> {
    let mut v: Vec<(String, Vec<String>)> = spec.split(';').map(str::trim).filter(|s| !s.is_empty()).filter_map(|p| p.split_once('='))
        .map(|(c, l)| (c.trim().to_string(), l.split(['+', ',']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect())).collect();
    v.sort();
    v
}
/// every lane name of the routes, sorted, distinct: the switch mask's bit order (lanes past the 64th cannot be switched)
pub fn names_of(routes: &[(String, Vec<String>)]) -> Vec<String> {
    let mut v: Vec<String> = routes.iter().flat_map(|r| r.1.iter().cloned()).collect();
    v.sort();
    v.dedup();
    v
}
/// a lane's bit (0: not a known lane / past the 64th: never off)
pub fn bit(names: &[String], lane: &str) -> u64 { names.iter().position(|n| n == lane).filter(|&i| i < 64).map_or(0, |i| 1u64 << i) }
pub fn mask(names: &[String], off: &[String]) -> u64 { off.iter().fold(0, |m, l| m | bit(names, l)) }

/// THE SENDER: the route's lanes that are ON (route order). None = no lane off: every lane, exactly the dip62f pick
pub fn active(off: u64, bits: &[u64]) -> Option<Vec<usize>> {
    if off == 0 { return None; }
    Some((0..bits.len()).filter(|&j| bits[j] & off == 0).collect())
}
/// (the lanes the pick runs over, the planned one among them) for a try whose rotation seed is `seed` (w.n + w.id)
pub fn plan(act: &Option<Vec<usize>>, n: usize, seed: usize) -> (usize, usize) {
    match act { None => (n, seed % n), Some(a) => (a.len(), seed % a.len().max(1)) }
}
/// the route index of the pick's j-th lane
pub fn at(act: &Option<Vec<usize>>, j: usize) -> usize { act.as_ref().map_or(j, |a| a[j]) }

/// the key's value -> the lanes off (sorted, distinct; pure). Err: not a string / a list of strings
pub fn parse_val(x: &serde_json::Value) -> std::result::Result<Vec<String>, String> {
    let mut v: Vec<String> = match x {
        serde_json::Value::String(s) => s.split([',', '+']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
        serde_json::Value::Array(a) => {
            let mut v = Vec::new();
            for e in a { match e.as_str() { Some(s) if !s.trim().is_empty() => v.push(s.trim().to_string()), Some(_) => {}, None => return Err(format!("'{e}' is not a lane name (a list of lane names, e.g. [\"astralane-ps\"])")) } }
            v
        }
        _ => return Err(format!("'{x}' (a list of lane names, e.g. [\"astralane-ps\"]; \"\" or [] = none off)")),
    };
    v.sort();
    v.dedup();
    Ok(v)
}

/// the lanes off against the run (pure): every name a lane of the routes; no route class left without a lane; no kind with its own
/// lane list (`kinds`: (kind, its lanes)) left without one
pub fn check(off: &[String], routes: &[(String, Vec<String>)], kinds: &[(&str, &[String])]) -> std::result::Result<(), String> {
    let names = names_of(routes);
    for l in off {
        if !names.contains(l) { return Err(format!("\"{l}\" is not a lane of --presend-live-routes (its lanes: {})", names.join(", "))); }
        if bit(&names, l) == 0 { return Err(format!("\"{l}\" is past the 64th lane: it cannot be switched")); }
    }
    for (c, ls) in routes {
        if !ls.is_empty() && ls.iter().all(|l| off.contains(l)) { return Err(format!("every lane of route class {c} ({}) would be off: at least one must stay on", ls.join("+"))); }
    }
    for (k, ls) in kinds {
        if !ls.is_empty() && ls.iter().all(|l| off.contains(l)) { return Err(format!("every lane {k} may use ({}) would be off: at least one must stay on", ls.join("+"))); }
    }
    Ok(())
}

/// the control file's key (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<(Kv<Vec<String>>, Option<String>), String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    Ok(match o.get(KEY).filter(|x| !x.is_null()) {
        None => (Kv::Absent, None),
        Some(x) => match parse_val(x) { Ok(l) => (Kv::Val(l), None), Err(e) => (Kv::Bad, Some(e)) },
    })
}

/// the probe's lanes_off state (the sender reads psctl47::Sh47::lanes_off, the mask)
pub struct D62G {
    pub routes: Vec<(String, Vec<String>)>,
    pub names: Vec<String>,
    /// the lanes off now (sorted)
    pub off: Vec<String>,
    /// the key is or was set (the filter state / status / run_end name it from then on)
    pub show: bool,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub ctl_errors: u64, pub ctl_changes: u64,
    started: bool,
}
impl D62G {
    pub fn new(spec: &str) -> D62G { let routes = routes_of(spec); let names = names_of(&routes); D62G { routes, names, off: Vec::new(), show: false, ctl: None, ctl_errors: 0, ctl_changes: 0, started: false } }
}

fn txt(v: &[String]) -> String { if v.is_empty() { "none".to_string() } else { v.join(", ") } }

impl PsLive {
    /// the start: the control file's first read (nothing is said while the key is absent)
    pub(super) fn lo62_start(&mut self) {
        if self.d62g.started { return; }
        self.d62g.started = true;
        self.d62g.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        self.lo62_ctl_check(true);
    }

    pub(super) fn lo62_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.d62g.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.d62g.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.d62g.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.lo62_ctl_apply(got, &path);
    }

    /// the kinds with their own lane list (on in this run)
    fn lo62_kinds(&self) -> Vec<(&'static str, Vec<String>)> {
        let mut k = Vec::new();
        if self.cfg.bt.any() { if let Some(l) = &self.cfg.bt.lanes { k.push(("BT (--presend-live-bt-lanes)", l.clone())); } }
        if self.cfg.mh1x.allow { if let Some(l) = &self.cfg.mh1x.lanes { k.push(("MH1 (--presend-live-mh1-lanes)", l.clone())); } }
        if self.cfg.wf1x.allow { if let Some(l) = &self.cfg.wf1x.lanes { k.push(("WF1 (--presend-live-wf1-lanes)", l.clone())); } }
        k
    }

    /// apply the parsed key (the tests call it directly)
    pub(super) fn lo62_ctl_apply(&mut self, got: std::result::Result<(Kv<Vec<String>>, Option<String>), String>, path: &str) {
        let now = arbx::feeds::clock::now_ns();
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok((kv, err)) = got else { return };
        let want = match kv {
            Kv::Absent => Vec::new(),
            Kv::Val(l) => {
                let kinds = self.lo62_kinds();
                let kr: Vec<(&str, &[String])> = kinds.iter().map(|(k, l)| (*k, l.as_slice())).collect();
                match check(&l, &self.d62g.routes, &kr) { Ok(()) => l, Err(e) => { self.lo62_refuse(&e, path, now); return; } }
            }
            Kv::Bad => { self.lo62_refuse(&err.unwrap_or_default(), path, now); return; }
        };
        if want == self.d62g.off { return; }
        let was = std::mem::replace(&mut self.d62g.off, want.clone());
        self.sh.f47.lanes_off.store(mask(&self.d62g.names, &want), Ordering::Release);
        self.d62g.show = true;
        self.d62g.ctl_changes += 1;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62g": {KEY: want}, "was": {"dip62g": {KEY: was}}, "path": path, "t": now}));
        let on: Vec<String> = self.d62g.names.iter().filter(|n| !want.contains(n)).cloned().collect();
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62g: {KEY} [{}] -> [{}] ({path}): pre-send tries of every kind (T2, re-arm, PD7, MH1, BT, WF1) use only lanes {} | sells unchanged",
            txt(&was), txt(&want), on.join(", ")));
        // the filter state follows at the next tick (fs_tick's automatic check)
    }
    fn lo62_refuse(&mut self, e: &str, path: &str, now: u64) {
        self.d62g.ctl_errors += 1;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "path": path, "dip62g": true, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62g: \"{KEY}\" REFUSED ({e}): the old value stays (off: {})", txt(&self.d62g.off)));
    }

    /// the filter state's part (only once the key is or was set: else dip62f's state, its hash unchanged)
    pub(super) fn lo62_fs(&self) -> Option<serde_json::Value> { self.d62g.show.then(|| serde_json::json!(self.d62g.off)) }
    /// the 60 s status line's part ("" while the key was never set)
    pub(super) fn lo62_status(&self) -> String {
        if !self.d62g.show { return String::new(); }
        format!(" | DIP62G LANES OFF {} (tries moved off them {}){}", txt(&self.d62g.off), self.sh.f47.lanes_moved.load(Ordering::Relaxed),
            if self.d62g.ctl_errors > 0 { format!(" (control errors {})", self.d62g.ctl_errors) } else { String::new() })
    }
    /// run_end's part (None while the key was never set)
    pub(super) fn lo62_finish(&self) -> Option<serde_json::Value> {
        self.d62g.show.then(|| serde_json::json!({KEY: self.d62g.off, "lanes": self.d62g.names, "moved": self.sh.f47.lanes_moved.load(Ordering::Relaxed), "ctl_changes": self.d62g.ctl_changes, "ctl_errors": self.d62g.ctl_errors}))
    }
}
