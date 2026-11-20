// =====================================================================================================================
// dip55 SELL TIP A/B + SELL LANDING STATS (owner 11-20: "A smaller sell tip: 0.00001 instead of 0.0002, the way the rivals
// send"). OFF BY DEFAULT: without --sell-tip-lamports / --sell-land-stats `ss55` is None, no hook below does anything and
// every sell, record and line is dip54's.
//
//   --sell-tip-lamports N      the LOW tip a sell may carry instead of each tipped sell lane's own (today: helius-swqos 200,000).
//                              Checked at the start against the sell lanes (snipe_engine.rs `sell_tip_check`): never under a
//                              lane's minimum; a Helius Sender lane must have ?swqos_only=true in its URL (Helius docs 11-20:
//                              the SWQoS-only route takes 0.000005 SOL; every other route wants 0.001). Giving the flag changes
//                              NOTHING by itself: the mode below starts "off".
//   --sell-tip-mode off|ab|on  the start mode (default off). HOT KEY "sell_tip": "off" | "ab" | "on" (absent = the start mode;
//                              a bad value is refused, the mode stays; every change a presend_live_ledger_mode record + line).
//                                off  every sell as today
//                                ab   a position whose id has bit 2 set ((pid >> 2) & 1 == 1) sells with the low tip, the others
//                                     as today. Bit 2 lines up with neither the cheap timer-sell A/B (bit 1) nor the lots /
//                                     exit-timer A/Bs (bit 0): the four arms cross evenly.
//                                on   every pre-send position sells with the low tip
//                              The low tip is carried by the FIRST send of a sell round only: a retry of that round goes out with
//                              the lanes' own tips (a sell that did not land is not left on the experimental tip). Reactive
//                              sells, --sell-held, the UNSOLD background retry and the run's end sells are never touched.
//   --sell-land-stats on       the landing records and summary below without the tip A/B (e.g. to judge the cheap timer-sell
//                              arms of dip43 B4); implied by --sell-tip-lamports.
//
// WHY A HOT KEY IS SAFE: the arm is decided in the main loop when a sell round starts and travels with that round's command
// (Cmd::Sell.tip55); the sell loop holds no shared tip state, so a mode change can only affect rounds started after it.
//
// RECORDS (only with one of the flags):
//   presend_live_exit        + "sell_tip": {mode, arm: "low" | "base", tip}                      (the decision)
//   presend_live_sell_land   + "dec": {slot, slots, ms}  = the exit decision's slot, slots and ms from it to this landing
//   presend_live_sell_stat   one per closed position: kind, exit reason, the arms (sell_tip low / base, timer_sell cheap / base),
//                            the planned tip, the decision, the first landing (slot, idx, slots and ms after the decision),
//                            sells sent / seen landed, retry (more than one sell sent), tips paid, the lanes the last sell went to
//   WHICH LANE LANDED A SELL CANNOT BE KNOWN: one signature goes to every sell lane and carries every lane's tip.
// SUMMARY (the 60 s status line, run_end "sell_stats"): per arm: sells, the share landed in the decision slot / +1 / later / not
// seen, ms p50 / p90, retries, realized P&L of its positions.
// =====================================================================================================================
use super::*;

pub const KEY: &str = "sell_tip";
/// the A/B's bit of the position id
pub const AB_BIT: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipMode { Off, Ab, On }
impl TipMode {
    pub fn s(self) -> &'static str { match self { TipMode::Off => "off", TipMode::Ab => "ab", TipMode::On => "on" } }
    pub fn parse(s: &str) -> Option<TipMode> { match s { "off" => Some(TipMode::Off), "ab" => Some(TipMode::Ab), "on" => Some(TipMode::On), _ => None } }
}

/// a position's arm (pure): None = the feature is off for it (no arm), Some(true) = the low tip, Some(false) = the A/B's base arm
pub fn tip_arm(mode: TipMode, pid: u64) -> Option<bool> {
    match mode { TipMode::Off => None, TipMode::On => Some(true), TipMode::Ab => Some((pid >> AB_BIT) & 1 == 1) }
}

/// the control file's "sell_tip": Ok(None) absent, Ok(Some(mode)), Err(why) (pure)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Option<TipMode>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    match o.get(KEY) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(x) => x.as_str().and_then(TipMode::parse).map(Some).ok_or_else(|| format!("\"{KEY}\": {x} (off | ab | on)")),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SellCfg { pub tip: Option<u64>, pub mode: TipMode, pub stats: bool }
impl SellCfg {
    pub fn off() -> SellCfg { SellCfg { tip: None, mode: TipMode::Off, stats: false } }
    pub fn on(&self) -> bool { self.tip.is_some() || self.stats }
    /// `flags` = pslive's D55SFLAGS
    pub fn from_argv(argv: &[String], flags: &[&str; 3]) -> Result<SellCfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let [f_tip, f_mode, f_stats] = *flags;
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let tip = match arg(f_tip) { None => None, Some(v) => Some(v.parse::<u64>().ok().filter(|n| (TIP_MIN..=TIP_MAX).contains(n)).with_context(|| format!("{f_tip} {v}: lamports, {TIP_MIN}..{TIP_MAX}"))?) };
        let mode = match arg(f_mode) { None => TipMode::Off, Some(v) => TipMode::parse(&v).with_context(|| format!("{f_mode} {v}: off | ab | on"))? };
        if has(f_mode) && tip.is_none() { bail!("{f_mode} needs {f_tip} N"); }
        let stats = match arg(f_stats).as_deref() { None | Some("off") => false, Some("on") => true, Some(x) => bail!("{f_stats} {x}: on | off") };
        Ok(SellCfg { tip, mode, stats: stats || tip.is_some() })
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"tip": self.tip, "mode": self.mode.s(), "stats": self.stats, "ab_bit": AB_BIT}) }
}
pub const TIP_MIN: u64 = 5_000;
pub const TIP_MAX: u64 = 1_000_000;

/// an exit decision waiting for its landing / its close
struct Dec { w: u64, kind: &'static str, why: &'static str, slot: u64, t: u64, tip: Option<bool>, b4: Option<bool>, land: Option<(u64, u64, u64)>, at: Instant }

#[derive(Default, Clone)]
pub struct Agg { pub n: u64, pub same: u64, pub plus1: u64, pub later: u64, pub unseen: u64, pub retry: u64, pub ms: Vec<f32>, pub pnl: i64, pub pnl_n: u64 }
impl Agg {
    fn pct(&self, q: f64) -> Option<f64> {
        if self.ms.is_empty() { return None; }
        let mut v = self.ms.clone(); v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Some(v[((v.len() - 1) as f64 * q).round() as usize] as f64)
    }
    pub fn json(&self) -> serde_json::Value {
        let sh = |x: u64| if self.n > 0 { (x as f64 / self.n as f64 * 1e4).round() / 1e4 } else { 0.0 };
        serde_json::json!({"n": self.n, "same_slot": self.same, "plus1": self.plus1, "later": self.later, "not_seen": self.unseen, "share_same": sh(self.same), "share_plus1": sh(self.plus1), "share_later": sh(self.later),
            "ms_p50": self.pct(0.5), "ms_p90": self.pct(0.9), "retry": self.retry, "realized": self.pnl, "realized_n": self.pnl_n})
    }
    fn line(&self, name: &str) -> String {
        let p = |x: u64| if self.n > 0 { format!("{:.0}%", x as f64 / self.n as f64 * 100.0) } else { "-".into() };
        format!("{name} {} sells: same slot {} / +1 {} / later {} / not seen {}, ms p50 {} p90 {}, retries {}, realized {:+.4} SOL over {}", self.n, p(self.same), p(self.plus1), p(self.later), self.unseen,
            self.pct(0.5).map_or("-".into(), |x| format!("{x:.0}")), self.pct(0.9).map_or("-".into(), |x| format!("{x:.0}")), self.retry, self.pnl as f64 / 1e9, self.pnl_n)
    }
}

/// the probe's sell-tip / sell-stats state (None without its flags)
pub struct Ss {
    pub cfg: SellCfg,
    pub mode: TipMode,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    dec: FxHashMap<u64, Dec>,
    /// closed positions whose realized result is still to come: pid -> its arm names
    arms: FxHashMap<u64, Vec<&'static str>>, arms_q: VecDeque<u64>,
    pub agg: std::collections::BTreeMap<&'static str, Agg>,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    pub ctl_changes: u64, ctl_errors: u64, low_sells: u64,
}
impl Ss {
    pub fn new(cfg: &SellCfg) -> Ss {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Ss { cfg: cfg.clone(), mode: cfg.mode, ctl: None, dec: FxHashMap::default(), arms: FxHashMap::default(), arms_q: VecDeque::new(), agg: Default::default(), rz_tx, rz_rx, ctl_changes: 0, ctl_errors: 0, low_sells: 0 }
    }
    pub fn rz(&self) -> crossbeam_channel::Sender<(u64, i64)> { self.rz_tx.clone() }
}
fn arm_names(tip: Option<bool>, b4: Option<bool>) -> Vec<&'static str> {
    let mut v = Vec::new();
    match tip { Some(true) => v.push("sell_tip:low"), Some(false) => v.push("sell_tip:base"), None => {} }
    match b4 { Some(true) => v.push("timer_sell:cheap"), Some(false) => v.push("timer_sell:base"), None => {} }
    if v.is_empty() { v.push("all"); }
    v
}

impl PsLive {
    /// the start: the record, the line, the control file's key (nothing without the flags)
    pub(super) fn ss55_start(&mut self) {
        let ctl = self.cfg.ledger_ctl.clone();
        let Some(s) = self.ss55.as_mut() else { return };
        s.ctl = ctl.map(|p| (p, None, Instant::now()));
        let r = serde_json::json!({"ev": "presend_live_sell_tip_start", "cfg": s.cfg.json(), "mode": s.mode.s(), "t": arbx::feeds::clock::now_ns()});
        let l = match s.cfg.tip {
            Some(n) => format!("DIP55 SELL TIP: low tip {n} lamports on the FIRST send of a pre-send sell round (retries: the lanes' own tips) | mode {} (control key \"{KEY}\": off | ab | on; ab = positions with bit {AB_BIT} of their id set) | landing stats on", s.mode.s()),
            None => "DIP55 SELL LANDING STATS on (per sell: slots and ms from the exit decision to the landing; by arm in the status line and run_end); no sell tip change".to_string(),
        };
        self.rec(r);
        self.line(l);
        self.ss55_ctl_check(true);
    }

    pub(super) fn ss55_ctl_check(&mut self, force: bool) {
        let Some(s) = self.ss55.as_mut() else { return };
        if s.cfg.tip.is_none() { return; }
        let Some((path, mt0, at)) = s.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = s.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = s.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.to_string()) };
        self.ss55_ctl_apply(got, &path);
    }

    /// apply a parsed control value (the tests call it directly): absent = the start mode
    pub(super) fn ss55_ctl_apply(&mut self, got: std::result::Result<Option<TipMode>, String>, path: &str) {
        let Some(s) = self.ss55.as_mut() else { return };
        if s.cfg.tip.is_none() { return; }
        let was = s.mode;
        match got.map(|m| m.unwrap_or(s.cfg.mode)) {
            Err(e) => {
                s.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "kept": was.s(), "path": path, "dip55": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip55: \"{KEY}\" REFUSED ({e}): stays {}", was.s()));
            }
            Ok(m) if m == was => {}
            Ok(m) => {
                s.mode = m; s.ctl_changes += 1;
                let tip = s.cfg.tip.unwrap_or(0);
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip55": {KEY: m.s()}, "was": {"dip55": {KEY: was.s()}}, "path": path, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip55: {KEY} {} -> {} ({path}) | {}", was.s(), m.s(), match m { TipMode::Off => "every sell with the lanes' own tips".to_string(),
                    TipMode::Ab => format!("positions with bit {AB_BIT} of their id set sell with a {tip}-lamport tip (first send), the others as before"), TipMode::On => format!("every pre-send sell round's first send carries a {tip}-lamport tip") }));
            }
        }
    }

    /// sell_round_x: the tip this position's sell round carries on its first send (None: the lanes' own = today's sell)
    pub(super) fn ss55_tip(&mut self, pid: u64) -> Option<u64> {
        let s = self.ss55.as_mut()?;
        let n = s.cfg.tip?;
        if tip_arm(s.mode, pid) == Some(true) { s.low_sells += 1; Some(n) } else { None }
    }

    /// exit(): the decision (its slot and time, its arms); the exit record's "sell_tip"
    pub(super) fn ss55_exit(&mut self, pid: u64, w: u64, kind: &'static str, why: &'static str, slot: u64, t: u64, r: &mut serde_json::Value) {
        let Some(s) = self.ss55.as_mut() else { return };
        let tip = s.cfg.tip.and_then(|_| tip_arm(s.mode, pid));
        // the cheap timer-sell arm as the exit record carries it (dip43 B4; absent: not a timer exit / B4 off)
        let b4 = r["timer_sell"]["arm"].as_str().map(|a| a == "cheap");
        if let Some(n) = s.cfg.tip { r["sell_tip"] = serde_json::json!({"mode": s.mode.s(), "arm": match tip { Some(true) => "low", Some(false) => "base", None => "off" }, "tip": (tip == Some(true)).then_some(n)}); }
        if s.dec.len() > 4096 { s.dec.retain(|_, d| d.at.elapsed() < Duration::from_secs(600)); }
        s.dec.entry(pid).or_insert(Dec { w, kind, why, slot, t, tip, b4, land: None, at: Instant::now() });
    }

    /// on_exec: one of our sells landed (the feed): the first landing of its position against the decision; the record's "dec"
    pub(super) fn ss55_land(&mut self, pid: u64, slot: u64, idx: u64, t_rx: u64, r: &mut serde_json::Value) {
        let Some(d) = self.ss55.as_mut().and_then(|s| s.dec.get_mut(&pid)) else { return };
        r["dec"] = serde_json::json!({"slot": d.slot, "slots": slot as i64 - d.slot as i64, "ms": (t_rx as i64 - d.t as i64) as f64 / 1e6});
        if d.land.is_none() { d.land = Some((slot, idx, t_rx)); }
    }

    /// close_pos: the position's sell stat record and its arms' counts
    pub(super) fn ss55_close(&mut self, p: &PPos, out: &SellOut) {
        let Some(s) = self.ss55.as_mut() else { return };
        let Some(d) = s.dec.remove(&p.pid) else { return };
        let names = arm_names(d.tip, d.b4);
        let (slots, ms) = match d.land { Some((ls, _, lt)) => (Some(ls as i64 - d.slot as i64), Some((lt as i64 - d.t as i64) as f64 / 1e6)), None => (None, None) };
        let sent = p.sells.len();
        let seen = p.sells.iter().filter(|x| x.1).count();
        let retry = sent > 1;
        for n in &names {
            let a = s.agg.entry(n).or_default();
            a.n += 1;
            match slots { Some(x) if x <= 0 => a.same += 1, Some(1) => a.plus1 += 1, Some(_) => a.later += 1, None => a.unseen += 1 }
            if let Some(m) = ms { if a.ms.len() < 8192 { a.ms.push(m as f32); } }
            if retry { a.retry += 1; }
        }
        s.arms.insert(p.pid, names.clone()); s.arms_q.push_back(p.pid);
        while s.arms_q.len() > 4096 { if let Some(o) = s.arms_q.pop_front() { s.arms.remove(&o); } }
        let tip_n = s.cfg.tip;
        let r = serde_json::json!({"ev": "presend_live_sell_stat", "w": d.w, "pid": p.pid, "mint": b58(&p.mint), "kind": d.kind, "why": d.why, "arms": names,
            "sell_tip": d.tip.map(|x| if x { "low" } else { "base" }), "timer_sell": d.b4.map(|x| if x { "cheap" } else { "base" }), "tip_planned": (d.tip == Some(true)).then_some(tip_n).flatten(),
            "decision": {"slot": d.slot, "t": d.t}, "land": d.land.map(|l| serde_json::json!({"slot": l.0, "idx": l.1, "t": l.2})), "slots": slots, "ms": ms, "sells_sent": sent, "sells_seen": seen, "retry": retry,
            "tips_paid": p.sells.iter().filter(|x| x.1).map(|x| x.2).sum::<u64>(), "sell_tips": p.sells.iter().map(|x| x.2).collect::<Vec<_>>(), "rounds": p.round, "sold": out.sold_at.is_some(),
            "lanes": out.last.as_ref().map(|l| l.fan.clone()), "t": arbx::feeds::clock::now_ns()});
        self.rec(r);
    }

    /// tick: the control key; the realized results of closed positions into their arms
    pub(super) fn ss55_tick(&mut self) {
        if self.ss55.is_none() { return; }
        self.ss55_ctl_check(false);
        let Some(s) = self.ss55.as_mut() else { return };
        while let Ok((pid, pnl)) = s.rz_rx.try_recv() {
            let Some(names) = s.arms.get(&pid).cloned() else { continue };
            for n in names { let a = s.agg.entry(n).or_default(); a.pnl += pnl; a.pnl_n += 1; }
        }
    }

    /// the realized task's handle (None with the stats off)
    pub(super) fn ss55_rz(&self) -> Option<crossbeam_channel::Sender<(u64, i64)>> { self.ss55.as_ref().map(|s| s.rz()) }

    pub(super) fn ss55_status(&self) -> String {
        let Some(s) = self.ss55.as_ref() else { return String::new() };
        let arms: Vec<String> = s.agg.iter().map(|(k, a)| a.line(k)).collect();
        format!(" | SELL {}: {}{}", match s.cfg.tip { Some(n) => format!("TIP {} ({n} lamports, {} low-tip rounds)", s.mode.s().to_uppercase(), s.low_sells), None => "LANDING".to_string() },
            if arms.is_empty() { "no sell yet".to_string() } else { arms.join(" || ") }, if s.ctl_errors > 0 { format!(" (control errors {})", s.ctl_errors) } else { String::new() })
    }

    pub(super) fn ss55_finish(&mut self) -> Option<serde_json::Value> {
        self.ss55_tick();
        let s = self.ss55.as_ref()?;
        Some(serde_json::json!({"cfg": s.cfg.json(), "mode": s.mode.s(), "low_tip_rounds": s.low_sells, "arms": s.agg.iter().map(|(k, a)| (k.to_string(), a.json())).collect::<serde_json::Map<_, _>>(),
            "ctl_changes": s.ctl_changes, "ctl_errors": s.ctl_errors}))
    }
}
