// =====================================================================================================================
// dip58 PD7 GROUP RISK GATE (owner 11-22, after r102: one wallet group took 4 big PD7 losses: 88UqCRfa dumps, we fill, the linked
// holders 8YcbyX92 / BddzswyZ / 5fMFE7rb sell in the slot of our 2-slot timer sell, ahead of us; the dip30 "group risk" annotation
// said WOULD BLOCK on every one of them but it is computed at the FILL and blocks nothing).
//
// THE RULE (the annotation's test, BEFORE our buy): the holders of the token holding >= MIN_PCT % of supply (never us, never the
// window's trigger holder: it is the one dumping), at most 12, whose hold clock says >= RISK holds at risk and a 3-slot first-sell
// hazard >= HZ3 at their hold age now; their holdings summed >= SUM_PCT % -> the window's tries are WITHHELD (live) / counted (log).
// Evaluated on the MAIN LOOP: at the PD7 arm, then once per armed slot (the executed feed's first tx of each new slot, next to the
// window's reference update). The sender only loads one AtomicBool per due try (ps52_predl7::att_limit), like the PD7 cap.
//
//   --presend-live-pd7-grp off | log | live        default off: nothing of this runs (every record, line, try and state hash = dip57)
//   --presend-live-pd7-grp-min-pct X (2.0)         a member's holding, % of supply (0.1..50)
//   --presend-live-pd7-grp-risk N (5)              holds at risk (1..16)
//   --presend-live-pd7-grp-hz3 X (0.3)             3-slot hazard (0.01..1)
//   --presend-live-pd7-grp-sum-pct X (6.0)         the group's sum, % of supply (0.5..100)
//   needs --presend-live-predl7 on and --presend-live-ann on (the hold clocks are kept only with it)
//
// HOT KEY (the ledger control file, read with the "predl7" key): "pd7_grp": "log" | "live". Absent = the start flag's mode; a bad
// value = the mode stays + presend_live_ledger_mode {ok: false, key: "pd7_grp"}. Ignored when the flag is off (dip57 behaviour).
// RECORDS: presend_live_pd7_grp at every PD7 arm (paper or live; "at": "arm") and at every verdict change of a live window on a later
// armed slot ("at": "slot"); the live window's disarm / fill records carry "pd7_grp"; the end record's "predl7" carries the counters.
// =====================================================================================================================
use super::*;

/// the control key
pub const KEY: &str = "pd7_grp";
/// the fill / disarm verdicts kept for windows that ended (bounded)
const DONE: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GMode { Log, Live }
impl GMode {
    pub fn s(self) -> &'static str { match self { GMode::Log => "log", GMode::Live => "live" } }
    pub fn parse(s: &str) -> Option<GMode> { match s { "log" => Some(GMode::Log), "live" => Some(GMode::Live), _ => None } }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GrpCfg {
    /// None = off (the default)
    pub start: Option<GMode>,
    pub min_pct: f64,
    pub risk: u32,
    pub hz3: f32,
    pub sum_pct: f64,
}

impl GrpCfg {
    pub fn off() -> GrpCfg { GrpCfg { start: None, min_pct: 2.0, risk: 5, hz3: 0.3, sum_pct: 6.0 } }
    pub fn on(&self) -> bool { self.start.is_some() }

    /// the flags (`flags` = pslive's D58FLAGS); `pd7_on` = --presend-live-predl7 on, `ann` = --presend-live-ann on
    pub fn from_argv(argv: &[String], flags: &[&str; 5], pd7_on: bool, ann: bool) -> Result<GrpCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let [f_on, f_min, f_risk, f_hz, f_sum] = *flags;
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let start = match arg(f_on).as_deref() { None | Some("off") => None, Some(x) => Some(GMode::parse(x).with_context(|| format!("{f_on} {x}: off | log | live"))?) };
        let mut c = GrpCfg::off();
        if start.is_none() {
            if let Some(f) = flags[1..].iter().find(|f| has(f)) { bail!("{f} needs {f_on} log | live"); }
            return Ok(c);
        }
        if !pd7_on { bail!("{f_on} needs --presend-live-predl7 on (it gates PD7 windows)"); }
        if !ann { bail!("{f_on} needs --presend-live-ann on (the hold clocks are kept only with it)"); }
        c.start = start;
        let num = |f: &str, lo: f64, hi: f64| -> Result<Option<f64>> {
            match arg(f) { None => Ok(None), Some(v) => Ok(Some(v.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= lo && *x <= hi).with_context(|| format!("{f} {v}: a number {lo}..{hi}"))?)) }
        };
        if let Some(x) = num(f_min, 0.1, 50.0)? { c.min_pct = x; }
        if let Some(x) = num(f_risk, 1.0, 16.0)? { if x.fract() != 0.0 { bail!("{f_risk} {x}: an integer 1..16"); } c.risk = x as u32; }
        if let Some(x) = num(f_hz, 0.01, 1.0)? { c.hz3 = x as f32; }
        if let Some(x) = num(f_sum, 0.5, 100.0)? { c.sum_pct = x; }
        Ok(c)
    }

    pub fn thr_json(&self) -> serde_json::Value { serde_json::json!({"min_pct": self.min_pct, "risk": self.risk, "hz3": self.hz3, "sum_pct": self.sum_pct}) }
    pub fn json(&self) -> serde_json::Value { let mut j = self.thr_json(); j["mode"] = self.start.map_or("off", |m| m.s()).into(); j }
    /// the raw-token floor of a member
    pub fn min_raw(&self) -> i64 { (self.min_pct / 100.0 * pl::SUPPLY) as i64 }
}

/// the control file's "pd7_grp": Ok(None) absent, Ok(Some(mode)), Err(why) (pure: unit-tested)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Option<GMode>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    match o.get(KEY) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(x) => x.as_str().and_then(GMode::parse).map(Some).ok_or_else(|| format!("\"{KEY}\": {x} (log | live)")),
    }
}

/// one verdict: the group's members (wallet, % of supply, holds at risk, hazard) and their sum
#[derive(Clone, Debug, PartialEq)]
pub struct V { pub pct: f64, pub members: Vec<(Pk, f64, u32, f32)>, pub block: bool }

impl V {
    pub fn members_json(&self) -> serde_json::Value {
        serde_json::Value::Array(self.members.iter().map(|(w, p, r, h)| serde_json::json!({"w": b58(w), "pct": (p * 1e4).round() / 1e4, "risk": r, "hz3": h})).collect())
    }
    pub fn members_line(&self) -> String { self.members.iter().map(|(w, p, _, _)| format!("{} {:.1}%", &b58(w)[..8], p)).collect::<Vec<_>>().join(" + ") }
}

/// THE RULE (pure: unit-tested). `hc` = the token's holders >= the floor now (ours out), largest first; `trig` = the window's holder
pub fn verdict(hc: &[pl::HolderClock], trig: &Pk, c: &GrpCfg) -> V {
    let min = c.min_raw();
    let members: Vec<(Pk, f64, u32, f32)> = hc.iter().filter(|h| h.w != *trig && h.bal >= min && h.risk >= c.risk && h.hz3 >= c.hz3)
        .take(12).map(|h| (h.w, h.bal as f64 / pl::SUPPLY * 100.0, h.risk, h.hz3)).collect();
    let pct: f64 = members.iter().map(|m| m.1).sum();
    V { block: pct >= c.sum_pct, pct, members }
}

/// what the sender withholds: a block verdict in live mode (pure)
#[inline]
pub fn withhold(mode: GMode, block: bool) -> bool { mode == GMode::Live && block }

/// a verdict's name on the records: "pass" / "would_withhold" (log, or a paper arm) / "withhold"
pub fn verdict_s(mode: GMode, block: bool, live_window: bool) -> &'static str {
    if !block { "pass" } else if live_window && mode == GMode::Live { "withhold" } else { "would_withhold" }
}

/// a live window's gate state
struct WinSt { mint: Pk, holder: Pk, flag: Arc<AtomicBool>, last: V, checks: u32, slots_block: u32, last_slot: u64 }

#[derive(Default)]
struct St { arms: u64, arms_block: u64, live_arms: u64, live_arms_block: u64, windows_block_any: u64, rechecks: u64, flips: u64, slots_block: u64,
    fills: u64, fills_block: u64, ctl_changes: u64, ctl_errors: u64 }

/// the gate's state (in the PD7 state; None = the flag off)
pub struct G58 {
    pub cfg: GrpCfg,
    pub mode: GMode,
    wins: FxHashMap<u64, WinSt>,
    /// ended windows: (last block, slots blocked, checks) for a late fill record
    done: FxHashMap<u64, (bool, u32, u32, f64)>, done_q: VecDeque<u64>,
    st: St,
}

impl G58 {
    pub fn new(cfg: &GrpCfg) -> Option<G58> {
        let mode = cfg.start?;
        Some(G58 { cfg: cfg.clone(), mode, wins: FxHashMap::default(), done: FxHashMap::default(), done_q: VecDeque::new(), st: St::default() })
    }
    /// a window's sender flag (the tests)
    pub fn flag(&self, id: u64) -> Option<bool> { self.wins.get(&id).map(|w| w.flag.load(Ordering::Relaxed)) }
}

impl PsLive {
    fn g58_on(&self) -> bool { self.pd7.as_ref().is_some_and(|d| d.grp.is_some()) }

    /// the rule on the detector's state now
    fn g58_eval(&self, mint: &Pk, trig: &Pk, slot: u64) -> Option<V> {
        let g = self.pd7.as_ref()?.grp.as_ref()?;
        let hc = self.det.holder_clocks(mint, g.cfg.min_raw(), &self.user, slot, 13);
        Some(verdict(&hc, trig, &g.cfg))
    }

    /// the start (after the PD7 state is open): the gate's state and its line (nothing with the flag off)
    pub(super) fn g58_start(&mut self) {
        let Some(g) = G58::new(&self.cfg.g58) else { return };
        let l = format!("DIP58 PD7 GROUP RISK gate: {} at the start (hot key \"{KEY}\": log | live) | holders >= {}% (not us, not the trigger holder) with >= {} holds at risk and 3-slot hazard >= {}, summed >= {}% -> {} | checked at the PD7 arm and every armed slot",
            g.mode.s(), g.cfg.min_pct, g.cfg.risk, g.cfg.hz3, g.cfg.sum_pct, if g.mode == GMode::Live { "the window's tries are WITHHELD" } else { "logged (sent anyway)" });
        if let Some(d) = self.pd7.as_mut() { d.grp = Some(g); }
        self.line(l);
    }

    /// a PD7 arm (paper or live; `w` = the live window): its verdict record; a live window gets its sender flag (returned for its SWin)
    pub(super) fn g58_arm(&mut self, mint: &Pk, holder: &Pk, slot: u64, w: Option<u64>) -> Option<Arc<AtomicBool>> {
        let v = self.g58_eval(mint, holder, slot)?;
        let d = self.pd7.as_mut()?;
        let pd7_mode = d.mode.s();
        let g = d.grp.as_mut()?;
        let (mode, thr) = (g.mode, g.cfg.thr_json());
        g.st.arms += 1;
        if v.block { g.st.arms_block += 1; }
        let flag = w.map(|id| {
            g.st.live_arms += 1;
            if v.block { g.st.live_arms_block += 1; g.st.windows_block_any += 1; g.st.slots_block += 1; }
            let f = Arc::new(AtomicBool::new(withhold(mode, v.block)));
            g.wins.insert(id, WinSt { mint: *mint, holder: *holder, flag: f.clone(), last: v.clone(), checks: 1, slots_block: v.block as u32, last_slot: slot });
            f
        });
        let vs = verdict_s(mode, v.block, w.is_some());
        let mut r = serde_json::json!({"ev": "presend_live_pd7_grp", "at": "arm", "mode": mode.s(), "pd7_mode": pd7_mode, "mint": b58(mint), "holder": b58(holder), "slot": slot,
            "pct": (v.pct * 1e4).round() / 1e4, "holders": v.members_json(), "verdict": vs, "block": v.block, "thr": thr, "t": arbx::feeds::clock::now_ns()});
        if let Some(id) = w { r["w"] = id.into(); }
        self.rec(r);
        if v.block {
            self.line(format!("  PRESEND LIVE PD7 GROUP {} {} holder {}: {} ({}) {:.1}% = {}", w.map_or("paper".to_string(), |id| format!("w{id}")), b58(mint), &b58(holder)[..8],
                vs.to_uppercase(), mode.s(), v.pct, v.members_line()));
        }
        flag
    }

    /// once per armed slot (the executed feed's first tx of a new slot): every live window's verdict again; a change -> its record
    pub(super) fn g58_slot(&mut self, slot: u64) {
        if !self.g58_on() { return; }
        let ids: Vec<(u64, Pk, Pk)> = self.pd7.as_ref().and_then(|d| d.grp.as_ref()).map(|g| g.wins.iter().filter(|(_, w)| w.last_slot < slot).map(|(id, w)| (*id, w.mint, w.holder)).collect()).unwrap_or_default();
        for (id, mint, holder) in ids {
            let Some(v) = self.g58_eval(&mint, &holder, slot) else { return };
            let Some(g) = self.pd7.as_mut().and_then(|d| d.grp.as_mut()) else { return };
            let mode = g.mode;
            let Some(ws) = g.wins.get_mut(&id) else { continue };
            ws.checks += 1; ws.last_slot = slot;
            g.st.rechecks += 1;
            if v.block { if ws.slots_block == 0 { g.st.windows_block_any += 1; } ws.slots_block += 1; g.st.slots_block += 1; }
            let was = ws.last.block;
            ws.flag.store(withhold(mode, v.block), Ordering::Relaxed);
            let changed = was != v.block;
            ws.last = v.clone();
            if !changed { continue; }
            g.st.flips += 1;
            let thr = g.cfg.thr_json();
            self.rec(serde_json::json!({"ev": "presend_live_pd7_grp", "at": "slot", "w": id, "mode": mode.s(), "mint": b58(&mint), "holder": b58(&holder), "slot": slot,
                "pct": (v.pct * 1e4).round() / 1e4, "holders": v.members_json(), "verdict": verdict_s(mode, v.block, true), "was": verdict_s(mode, was, true), "block": v.block, "thr": thr, "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("  PRESEND LIVE PD7 GROUP w{id} {} slot {slot}: {} -> {} ({}) {:.1}%{}", b58(&mint), verdict_s(mode, was, true), verdict_s(mode, v.block, true), mode.s(), v.pct,
                if v.block { format!(" = {}", v.members_line()) } else { String::new() }));
        }
    }

    /// a live PD7 window ended: its gate summary for the disarm record (None: not one / the flag off)
    pub(super) fn g58_end(&mut self, id: u64) -> Option<serde_json::Value> {
        let g = self.pd7.as_mut()?.grp.as_mut()?;
        let ws = g.wins.remove(&id)?;
        g.done.insert(id, (ws.last.block, ws.slots_block, ws.checks, ws.last.pct)); g.done_q.push_back(id);
        while g.done_q.len() > DONE { if let Some(o) = g.done_q.pop_front() { g.done.remove(&o); } }
        Some(serde_json::json!({"mode": g.mode.s(), "checks": ws.checks, "slots_block": ws.slots_block, "last": verdict_s(g.mode, ws.last.block, true), "last_pct": (ws.last.pct * 1e4).round() / 1e4}))
    }

    /// a PD7 fill: the gate's verdict at the window's last check (None: not a gated PD7 window)
    pub(super) fn g58_fill(&mut self, id: u64) -> Option<serde_json::Value> {
        let g = self.pd7.as_mut()?.grp.as_mut()?;
        let (block, sb, checks, pct, members) = match g.wins.get(&id) {
            Some(w) => (w.last.block, w.slots_block, w.checks, w.last.pct, Some(w.last.members_json())),
            None => { let (b, s, c, p) = *g.done.get(&id)?; (b, s, c, p, None) }
        };
        g.st.fills += 1;
        if block { g.st.fills_block += 1; }
        let mut j = serde_json::json!({"mode": g.mode.s(), "verdict": verdict_s(g.mode, block, true), "block": block, "pct": (pct * 1e4).round() / 1e4, "checks": checks, "slots_block": sb});
        if let Some(m) = members { j["holders"] = m; }
        Some(j)
    }

    /// the control file's "pd7_grp" (with the predl7 key; nothing with the flag off)
    pub(super) fn g58_ctl_apply(&mut self, got: std::result::Result<Option<GMode>, String>, path: &str) {
        let Some(g) = self.pd7.as_mut().and_then(|d| d.grp.as_mut()) else { return };
        let was = g.mode;
        match got {
            Err(e) => {
                g.st.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "kept": was.s(), "path": path, "dip58": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip58: \"{KEY}\" REFUSED ({e}): stays {}", was.s()));
            }
            Ok(m) => {
                let m = m.or(g.cfg.start).unwrap_or(GMode::Log);
                if m == was { return; }
                g.mode = m; g.st.ctl_changes += 1;
                // every armed live window's sender flag follows at once
                for w in g.wins.values() { w.flag.store(withhold(m, w.last.block), Ordering::Relaxed); }
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip58": {KEY: m.s()}, "was": {"dip58": {KEY: was.s()}}, "path": path, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip58: {KEY} {} -> {} ({path}){}", was.s(), m.s(),
                    if m == GMode::Live { " | LIVE: a PD7 window's tries are withheld while its group risk blocks" } else { " | LOG: would-withhold recorded, tries sent" }));
            }
        }
    }

    /// the filter state's value (None: the flag off)
    pub(super) fn g58_fs(&self) -> Option<&'static str> { self.pd7.as_ref()?.grp.as_ref().map(|g| g.mode.s()) }

    /// the 60 s status line's part ("" with the flag off)
    pub(super) fn g58_status(&self) -> String {
        let Some(g) = self.pd7.as_ref().and_then(|d| d.grp.as_ref()) else { return String::new() };
        let s = &g.st;
        format!(" | PD7 GRP {}: arms {} block {} | live windows {} block at arm {} block any slot {} ({} slots) flips {} | fills {} (block {})",
            g.mode.s().to_uppercase(), s.arms, s.arms_block, s.live_arms, s.live_arms_block, s.windows_block_any, s.slots_block, s.flips, s.fills, s.fills_block)
    }

    /// the end record's part (None with the flag off)
    pub(super) fn g58_finish(&self) -> Option<serde_json::Value> {
        let g = self.pd7.as_ref()?.grp.as_ref()?;
        let s = &g.st;
        let withheld = self.sh.skips.lock().unwrap().get("pd7_grp_withheld").copied().unwrap_or(0);
        Some(serde_json::json!({"cfg": g.cfg.json(), "mode": g.mode.s(), "arms": s.arms, "arms_block": s.arms_block, "live_arms": s.live_arms, "live_arms_block": s.live_arms_block,
            "windows_block_any": s.windows_block_any, "rechecks": s.rechecks, "flips": s.flips, "slots_block": s.slots_block, "fills": s.fills, "fills_block": s.fills_block,
            "tries_withheld": withheld, "ctl_changes": s.ctl_changes, "ctl_errors": s.ctl_errors}))
    }
}
