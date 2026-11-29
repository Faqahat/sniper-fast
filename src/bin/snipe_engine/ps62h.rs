// =====================================================================================================================
// dip62h (owner 11-29; study ~/sniper-studies/sniper-btcreatorexit1128): THE BT CREATOR-EXIT ANNOTATION "bt_crexit" - LOG ONLY.
//   --presend-live-bt-crexit A:B:N   (or "on" = 20:5:20, the study's abs_any_A20_B5_N20; needs --presend-live-bt1 / -bt2 on)
//   hot key "bt_crexit": off | log   (absent = the start flag: log with it, off without; "live" is refused: no live mode in dip62h)
// THE RULE (src/bt.rs `crexit`, the bt thread): per token the holder snapshot (dev %, bund %) of every armed BT state is kept by
// slot. At each BT1 / BT2 arm: "would skip" when, for dev or bund, its max over the snapshots of the last N slots BEFORE the state
// (slots s - N ..= s - 1; no look-ahead, not the state's own slot) was >= A % AND its value at the arm is <= B % (dev unknown = 0).
// WHERE: the window / paper records ("presend_live_bt_win" / "_paper") and the live arm record ("presend_live_bt_arm") carry
// "crexit": {would, max, now, n, pts, by, dev: {max, now}, bund: {max, now}}; a "would" arm (not a late-trade update) gives a line
// "PRESEND LIVE BT CREXIT (log) ..."; counts per kind in the status part, the filter state ("bt_crexit") and run_end ("dip62h").
// NOTHING DECIDES ON IT: no skip, no try, no size, no exit changes. OFF (no flag, no key) = every record, line, try and filter-state
// hash is dip62g's. A/B/N are start-only (the flag); the key switches the annotation off / on (on = the flag's values or 20:5:20).
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;
use arbx::bt as b1;

pub const KEY: &str = "bt_crexit";

/// the key's value (pure): true = log, false = off
pub fn parse_val(x: &serde_json::Value) -> std::result::Result<bool, String> {
    match x.as_str() {
        Some("log") => Ok(true),
        Some("off") => Ok(false),
        Some("live") => Err(format!("\"{KEY}\": \"live\" (no live mode in dip62h: off | log)")),
        _ => Err(format!("\"{KEY}\": {x} (off | log)")),
    }
}

/// the control file's key (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<(Kv<bool>, Option<String>), String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    Ok(match o.get(KEY).filter(|x| !x.is_null()) {
        None => (Kv::Absent, None),
        Some(x) => match parse_val(x) { Ok(l) => (Kv::Val(l), None), Err(e) => (Kv::Bad, Some(e)) },
    })
}

#[derive(Default)]
pub struct D62H {
    /// the start flag (None: not given)
    pub start: Option<b1::CrX>,
    /// the rule's values (the flag's, else the study's)
    pub v: Option<b1::CrX>,
    /// the annotation is on now (log)
    pub on: bool,
    /// it is or was on (the filter state / status / run_end name it from then on)
    pub show: bool,
    /// per kind [bt1, bt2]: armed states judged / would skip (late-trade updates not counted again)
    pub seen: [u64; 2], pub would: [u64; 2],
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub ctl_errors: u64, pub ctl_changes: u64,
    started: bool,
}
impl D62H {
    pub fn vals(&self) -> b1::CrX { self.v.unwrap_or(b1::CrX::DEF) }
}

fn mode(on: bool) -> &'static str { if on { "log" } else { "off" } }
fn pc(x: Option<f64>) -> String { x.map_or("-".to_string(), |v| format!("{v:.1}%")) }

impl PsLive {
    /// the start (after bt_start): the flag's line; the control file's first read
    pub(super) fn cx62_start(&mut self) {
        if self.d62h.started { return; }
        self.d62h.started = true;
        let start = self.bt.as_ref().and_then(|d| d.cfg.crx);
        self.d62h.start = start;
        self.d62h.v = start;
        if let Some(c) = start {
            self.d62h.on = true;
            self.d62h.show = true;
            self.line(format!("DIP62H BT CREATOR-EXIT (LOG ONLY): BT1 / BT2 arm marked \"would skip\" when dev or bund was >= {} % in the last {} slots before the state and is <= {} % now | records \"crexit\", line \"PRESEND LIVE BT CREXIT (log)\" | decides nothing | hot key \"{KEY}\": off | log",
                c.a, c.n, c.b));
        }
        self.d62h.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        self.cx62_ctl_check(true);
    }

    pub(super) fn cx62_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.d62h.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.d62h.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.d62h.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.cx62_ctl_apply(got, &path);
    }

    /// apply the parsed key (the tests call it directly)
    pub(super) fn cx62_ctl_apply(&mut self, got: std::result::Result<(Kv<bool>, Option<String>), String>, path: &str) {
        let now = arbx::feeds::clock::now_ns();
        // a file that is not JSON: the other readers of the same file say so; nothing changes here
        let Ok((kv, err)) = got else { return };
        let want = match kv {
            Kv::Absent => self.d62h.start.is_some(),
            Kv::Val(b) => b,
            Kv::Bad => { self.cx62_refuse(&err.unwrap_or_default(), path, now); return; }
        };
        if want && self.bt.is_none() { self.cx62_refuse(&format!("\"{KEY}\": log needs --presend-live-bt1 on or --presend-live-bt2 on"), path, now); return; }
        if want == self.d62h.on { return; }
        let was = self.d62h.on;
        self.d62h.on = want;
        self.d62h.show = true;
        self.d62h.ctl_changes += 1;
        let v = self.d62h.vals();
        if let Some(d) = self.bt.as_mut() { d.set_crx(want.then_some(v)); }
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip62h": {KEY: mode(want)}, "was": {"dip62h": {KEY: mode(was)}}, "values": v.txt(), "path": path, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62h: {KEY} {} -> {} ({path}): BT creator-exit annotation {} (A:B:N {}; log only, decides nothing)",
            mode(was), mode(want), if want { "ON" } else { "OFF" }, v.txt()));
    }
    fn cx62_refuse(&mut self, e: &str, path: &str, now: u64) {
        self.d62h.ctl_errors += 1;
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "path": path, "dip62h": true, "t": now}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip62h: \"{KEY}\" REFUSED ({e}): the old value stays ({})", mode(self.d62h.on)));
    }

    /// a BT plan from the thread (every armed state): count it and say a "would" verdict (log only)
    pub(super) fn cx62_plan(&mut self, p: &b1::Plan) {
        let Some(c) = p.cr else { return };
        if p.upd { return; }
        for k in 0..2 { if p.arm[k] { self.d62h.seen[k] += 1; if c.would { self.d62h.would[k] += 1; } } }
        if !c.would { return; }
        let (f, mx, now) = if c.by == Some("bund") { ("bund", c.max_bund, c.bund) } else { ("dev", c.max_dev, c.dev) };
        self.line(format!("  PRESEND LIVE BT CREXIT (log) {} {} state {}: {f} {} in the last {} slots ({} snapshots) -> {now:.1}% now (dev max {} now {:.1}%, bund max {} now {:.1}%) -> would skip",
            b1::kind_of(&p.arm), b58(&p.mint), p.s, pc(mx), c.n, c.pts, pc(c.max_dev), c.dev, pc(c.max_bund), c.bund));
    }

    /// the filter state's part (only once the annotation is or was on: else dip62g's state, its hash unchanged)
    pub(super) fn cx62_fs(&self) -> Option<serde_json::Value> { self.d62h.show.then(|| serde_json::json!({"mode": mode(self.d62h.on), "values": self.d62h.vals().txt()})) }
    /// the 60 s status line's part ("" while it was never on)
    pub(super) fn cx62_status(&self) -> String {
        if !self.d62h.show { return String::new(); }
        let d = &self.d62h;
        format!(" | DIP62H BT CREXIT {} {} would skip BT1 {}/{} BT2 {}/{}{}", mode(d.on), d.vals().txt(), d.would[0], d.seen[0], d.would[1], d.seen[1],
            if d.ctl_errors > 0 { format!(" (control errors {})", d.ctl_errors) } else { String::new() })
    }
    /// run_end's part (None while it was never on)
    pub(super) fn cx62_finish(&self) -> Option<serde_json::Value> {
        let d = &self.d62h;
        d.show.then(|| serde_json::json!({KEY: mode(d.on), "values": d.vals().json(), "start": d.start.map(|c| c.txt()), "seen": {"bt1": d.seen[0], "bt2": d.seen[1]}, "would": {"bt1": d.would[0], "bt2": d.would[1]},
            "ctl_changes": d.ctl_changes, "ctl_errors": d.ctl_errors}))
    }
}
