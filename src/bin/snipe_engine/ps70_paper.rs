// =====================================================================================================================
// dip70 PAPER, the one paper for every arm (owner 8 Dec 2026 ~6:20 AM PKT: "Yes, build it"). Design / proof:
// ~/sniper-studies/sniper-paper-1208 (DESIGN.md, PROOF.md); the records: ops/paper/PAPER_RECORDS.md. The pure parts are the lib's
// paper.rs (the core), paper_model.rs (the frozen landing model), paper_win.rs (the window assembler, the owner's bar), paper_online.rs
// (the online assembler + the dry sender), paper_arms.rs (one PaperArm per kind).
//   WHAT IT DOES  every window of every arm (live: its own tries; log: its would-window on the DRY SENDER, which never builds or sends a
//                 transaction) is replayed against the executed feed with our own trades taken out; only the try landing and the sell
//                 landing come from the frozen model (the expected value over its library: deterministic). Records paper_window (per
//                 window), paper_pair (a live window: live vs paper), paper_status (THE COMMON PER-ARM SHAPE, every 60 s) + "PAPER status:",
//                 paper_drift (a live arm left the owner's bar) + "PAPER DRIFT:" + a Telegram warning, run_end "dip70_paper".
//   OFF THE HOT PATH  its own thread ("paper"); its inputs are COPIES: the writer thread's records (ps-log, after they are written) and the
//                 executed feed's trades (on_exec: a Vec of the tx's trades + try_send); a bounded queue (DROP and count when full: the
//                 sender and the feed never wait). Paper never changes a decision, a send, a size, a filter or a budget: nothing reads its
//                 state but its own records.
// HOT KEYS (the ledger control file, read on its mtime every ~10 s). NO "paper" KEY (or "off") = dip69: no thread, no record, no line.
//   "paper": off | on | "paper_model": /root/dip/paper_model_v2.json (re-read on its mtime, a stat every 60 s; a file that fails the
//   checks is refused and the old model stays; without a model nothing settles)
// =====================================================================================================================
use super::*;
use arbx::paper_model::Model;
use arbx::paper_online::{FeedTrade, Online, OnlineCfg};
use arbx::dip::{CreateEvent, TradeEvent};

pub const K_MODE: &str = "paper";
pub const K_MODEL: &str = "paper_model";
pub const MODEL_DEF: &str = "/root/dip/paper_model_v2.json";
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const MODEL_STAT: Duration = Duration::from_secs(60);
const POLL_EVERY: Duration = Duration::from_millis(500);
/// the queue between the engine and the paper thread (records + trades); full = dropped and counted
pub const QUEUE: usize = 1 << 17;

/// the records the paper reads (the writer's tee lets only these through: one string compare per record)
pub fn wanted(ev: &str) -> bool {
    matches!(ev, "presend_live_arm" | "presend_attempt" | "presend_attempt_land" | "presend_live_disarm" | "presend_live_fill" | "presend_live_close"
        | "presend_live_realized" | "presend_live_exit" | "presend_live_ata_close" | "presend_live_mh1" | "presend_live_wf1_trig" | "presend_live_bt_win"
        | "presend_sch_would_arm" | "lr1_decision" | "gd_arm" | "gd_trigger"
        // dip70a: MC1 / PF1 / PF2's readers (their windows, their keys, the lean_only profiles)
        | "mc1_arm" | "mc1_window_end" | "mc1_paper" | "pf1_decision"
        // dip88 MC3 (ps87_mc3): MC1's readers under its own names (kind "mc3")
        | "mc3_arm" | "mc3_window_end" | "mc3_paper" | "pf1_window_end" | "presend_live_ledger_mode" | "send_profiles"
        // dip70a GD-P (its graduations) and GD's own paper rows (a cross-check)
        | "gd_grad" | "gd_paper"
        // dip71 LEADCOPY: its would-window (the dry sender's) and its end (the window's real last slot)
        | "presend_lc_would_arm" | "presend_lc_window_end"
        // dip73: a skipped re-arm window's shadow (ps73_rss.rs; LOG ONLY: the paper arm "rearm_skip", never the live RA's numbers)
        | "presend_live_rearm_skip_shadow"
        // dip75 E5F (log only): the rival-follow shadow window (ps75_e5f.rs; the paper arm "e5f")
        | "e5f_window"
        // dip78 MC2: the E5-follow window (ps78_mc2.rs; the paper arm "mc2")
        | "mc2_window"
        // dip90 BOUNCER: its would-window, written at its end with its armed slots, k, size and limit (the paper arm "bn1")
        | "bn1_window_end"
        // dip90 SEER: its would-window (score >= sr1_log_thr), written at its end as BOUNCER's (the paper arm "sr1")
        | "sr1_window_end"
        // dip92 RECON: its would-window (a run of ON slots), written at its end as BOUNCER's (the paper arm "rec1")
        | "rec1_window_end"
        // dip93 BOTH: its would-window (a run of slots where the model and the record rule agree), written at its end (the paper arm "both")
        | "sr1_both_window_end"
        // dip95 THE POOL ARM: its would-window on a PumpSwap pool, written at its end (the paper arm "pp1")
        | "pp1_window_end")
        || (ev.starts_with("presend_live_") && (ev.ends_with("_arm") || ev.ends_with("_result")) && ["predl7", "pd7v4", "pd7v6", "devx", "split", "hm1"].iter().any(|k| ev.contains(k)))
}

pub enum PIn {
    Rec(serde_json::Value),
    Trades { slot: u64, idx: u64, t_rx: u64, tr: Vec<(Pk, Pk, bool, u64, u64, u64, u64)> },
    /// a PumpSwap pool's trades (GD's stream, dip95 the pool arm's: one of a pool both follow is taken once)
    Pool { slot: u64, idx: u64, t_rx: u64, tr: Vec<(Pk, Pk, bool, u64, u64, u64, u64)> },
    Slot(u64),
    Model(String),
    Finish(crossbeam_channel::Sender<serde_json::Value>),
    Stop,
}

// ---------------------------------------------------------------------------------------------------------------- the tap (global)
static ON: AtomicBool = AtomicBool::new(false);
/// paper_replay's engine mode (no sender thread, the synthetic feed clock) and its extra "ours" wallets
static REPLAY: AtomicBool = AtomicBool::new(false);
static REPLAY_OURS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());
static DROPPED: AtomicU64 = AtomicU64::new(0);
static TAP: std::sync::RwLock<Option<crossbeam_channel::Sender<PIn>>> = std::sync::RwLock::new(None);
#[inline]
pub fn on() -> bool { ON.load(Ordering::Relaxed) }
fn send(m: PIn) {
    if let Some(t) = TAP.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if t.try_send(m).is_err() { DROPPED.fetch_add(1, Ordering::Relaxed); }
    }
}
/// dip70a GD: the PumpSwap trades of GD's followed pools (GD's own stream: the executed feed is pump only) as rows on the pool's
/// virtual curve (paper_tape::pool_row's shape: mint, user, buy, the quote / base that moved it, Q + V, B). Nothing while paper is off
#[inline]
pub fn pool_trades(slot: u64, idx: u64, t_rx: u64, tr: Vec<(Pk, Pk, bool, u64, u64, u64, u64)>) {
    if !on() || tr.is_empty() { return; }
    send(PIn::Pool { slot, idx, t_rx, tr });
}
/// THE WRITER'S TEE (ps-log thread, after the batch is written): the records paper reads, copied (one relaxed load while paper is off)
#[inline]
pub fn tee(recs: &[serde_json::Value]) {
    if !on() { return; }
    for r in recs { if r.get("ev").and_then(|e| e.as_str()).is_some_and(wanted) { send(PIn::Rec(r.clone())); } }
}

// ---------------------------------------------------------------------------------------------------------------- the engine side
#[derive(Default)]
pub struct Pp70 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, pub mode_on: bool, pub ever_on: bool, pub model_path: String,
    pub thread: Option<std::thread::JoinHandle<()>>,
    /// no writer thread (the tests' PsLive): the records are tee'd from rec()
    pub tee_in_rec: bool,
    /// the paper thread's warnings for Telegram (drift), raised from the main loop
    /// (arm, alert title, text): dip88 the title says the drift's direction (drift_words)
    pub alerts: Arc<Mutex<Vec<(String, String, String)>>>,
    pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Pp70 {
    #[inline]
    pub fn on(&self) -> bool { self.mode_on }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Option<Result<bool, String>>, pub model: Option<Result<String, String>>, pub any: bool }
/// the control file's paper keys (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mode = o.get(K_MODE).filter(|x| !x.is_null()).map(|x| match x.as_str() { Some("on") => Ok(true), Some("off") => Ok(false), _ => Err(format!("\"{K_MODE}\": {x} (off | on)")) });
    let model = o.get(K_MODEL).filter(|x| !x.is_null()).map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| format!("\"{K_MODEL}\": {x} (a path)")));
    let any = o.keys().any(|k| k == K_MODE || k == K_MODEL || k.starts_with("paper_"));
    Ok(Ctl { mode, model, any })
}

impl PsLive {
    pub(super) fn pp70_start(&mut self, tee_in_rec: bool) {
        self.pp70 = Pp70 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), model_path: MODEL_DEF.into(), tee_in_rec, ..Default::default() };
        self.pp70_ctl_check(true);
    }
    pub(super) fn pp70_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.pp70.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.pp70.ctl.as_mut() { c.2 = Instant::now(); }
        if !(force || mt != mt0) { return; }
        if let Some(c) = self.pp70.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        let Ok(c) = got else { return };
        if c.any { self.pp70.used = true; }
        if !self.pp70.used { return; }
        let was = (self.pp70.mode_on, self.pp70.model_path.clone());
        let mut errs = Vec::new();
        let want = match &c.mode { None => false, Some(Ok(b)) => *b, Some(Err(e)) => { errs.push((K_MODE, e.clone())); self.pp70.mode_on } };
        match &c.model { None => self.pp70.model_path = MODEL_DEF.into(), Some(Ok(p)) => self.pp70.model_path = p.clone(), Some(Err(e)) => errs.push((K_MODEL, e.clone())) }
        for (k, e) in errs {
            self.pp70.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "paper_ctl", "ok": false, "key": k, "err": e, "path": path, "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("  PAPER: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        if want && !self.pp70.mode_on { self.pp70_on(); }
        if !want && self.pp70.mode_on { self.pp70_off(); }
        // a new model path while paper was already on (turning on hands the thread its path at the spawn)
        if want && was.0 && was.1 != self.pp70.model_path { send(PIn::Model(self.pp70.model_path.clone())); }
        if (self.pp70.mode_on, self.pp70.model_path.clone()) != was {
            self.pp70.ctl_changes += 1;
            self.rec(serde_json::json!({"ev": "paper_ctl", "ok": true, "paper": if self.pp70.mode_on { "on" } else { "off" }, "paper_model": self.pp70.model_path, "path": path, "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("  PAPER {} (model {}): {}", if self.pp70.mode_on { "ON" } else { "OFF" }, self.pp70.model_path,
                if self.pp70.mode_on { "every window of every arm settled against the frozen landing model, off the hot path; nothing it does changes a decision" } else { "nothing" }));
        }
    }
    fn pp70_on(&mut self) {
        let (tx, rx) = crossbeam_channel::bounded::<PIn>(QUEUE);
        *TAP.write().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let out = self.out.clone();
        let user = b58(&self.user);
        let alerts = self.pp70.alerts.clone();
        let path = self.pp70.model_path.clone();
        let synth = self.q.is_some();
        let h = std::thread::Builder::new().name("paper".into()).spawn(move || paper_thread(rx, out, user, path, alerts, synth));
        match h {
            Ok(h) => { self.pp70.thread = Some(h); self.pp70.mode_on = true; self.pp70.ever_on = true; ON.store(true, Ordering::SeqCst); }
            Err(e) => { *TAP.write().unwrap_or_else(|e| e.into_inner()) = None; self.line(format!("  PAPER: thread not started ({e}): stays off")); }
        }
    }
    fn pp70_off(&mut self) {
        ON.store(false, Ordering::SeqCst);
        send(PIn::Stop);
        *TAP.write().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(h) = self.pp70.thread.take() { let _ = h.join(); }
        self.pp70.mode_on = false;
    }
    /// the executed feed's trades of this tx (a copy; nothing with paper off)
    #[inline]
    pub(super) fn pp70_exec(&self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        if x.trades.is_empty() { return; }
        let tr = x.trades.iter().map(|e| (e.mint, e.user, e.buy, e.sol, e.tok, e.vsol, e.vtok)).collect();
        send(PIn::Trades { slot: a.slot, idx: x.index, t_rx: a.t_rx, tr });
    }
    /// a try of the tests' PsLive (the test plays the sender: no presend_attempt record) as the paper reads a presend_attempt
    pub(super) fn pp70_att(&self, a: &Att) {
        let kind = if self.rearm_w(a.w) { Some("rearm") } else if self.sch69_w(a.w) { Some("sch") } else if self.lc71_w(a.w) { Some("lc") } else { None };
        let mut r = serde_json::json!({"ev": "presend_attempt", "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "path": a.path, "slot": a.slot,
            "deadline": a.deadline, "lim": a.lim, "p": a.p_sign, "spend": if a.x46.spend > 0 { a.x46.spend } else { self.cfg.spend }, "tip": a.tip, "cu": self.cfg.cu_limit, "cu_price": self.cfg.cu_price,
            "pos": [a.sign_pos.0, a.sign_pos.1, a.sign_pos.2], "t": a.t_send, "dry": false});
        if let Some(k) = kind { r["kind"] = k.into(); }
        send(PIn::Rec(r));
    }
    /// a record of the tests' PsLive (no writer thread): the tee from rec()
    #[inline]
    pub(super) fn pp70_rec(&self, v: &serde_json::Value) {
        if self.pp70.tee_in_rec && on() && v.get("ev").and_then(|e| e.as_str()).is_some_and(wanted) { send(PIn::Rec(v.clone())); }
    }
    pub(super) fn pp70_tick(&mut self, slot_now: u64) {
        self.pp70_ctl_check(false);
        if !self.pp70.mode_on { return; }
        send(PIn::Slot(slot_now));
        let al: Vec<(String, String, String)> = std::mem::take(&mut *self.pp70.alerts.lock().unwrap_or_else(|e| e.into_inner()));
        for (key, title, text) in al {
            self.alert(arbx::alerts::Level::Warning, "dip_paper_drift", &key, "📉", &title, arbx::alerts::format::Body::new().kv("arm", key.clone()).kv("what", text));
        }
    }
    /// run_end: the paper thread's final settle and its numbers (waits up to 5 s); None: paper never on
    pub(super) fn pp70_finish(&mut self) -> Option<serde_json::Value> {
        // "paper" never on in this run (absent / "off"): no run_end part (dip69's run_end byte for byte)
        if !self.pp70.ever_on { return None; }
        if !self.pp70.mode_on { return Some(serde_json::json!({"paper": "off", "ctl_changes": self.pp70.ctl_changes, "ctl_errors": self.pp70.ctl_errors})); }
        let (tx, rx) = crossbeam_channel::bounded(1);
        // the final message must not be dropped: a blocking send with a timeout
        let sent = TAP.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|t| t.send_timeout(PIn::Finish(tx), Duration::from_secs(5)).is_ok());
        let j = if sent { rx.recv_timeout(Duration::from_secs(5)).ok() } else { None };
        self.pp70_off();
        Some(j.unwrap_or_else(|| serde_json::json!({"paper": "on", "err": "no answer from the paper thread", "dropped": DROPPED.load(Ordering::Relaxed)})))
    }
}

// ---------------------------------------------------------------------------------------------------------------- the paper thread
fn load_model(path: &str) -> std::result::Result<Model, String> { Model::load(path) }

/// dip88: THE PAPER DRIFT WORDS by direction (the trigger is unchanged: paper_online::status). Returns (the line's text, its tail, the
/// alert title). The owner's bar is two-sided (live vs paper P&L within max(0.15, 20% of |live|) or 2 sigma, AND the sign / fill-agreement /
/// fill-rate checks), so a drift can be: live BELOW paper (the paper is too optimistic: the model is stale), live ABOVE paper (the paper is
/// too pessimistic: not a loss), or the P&L inside the bar with a fill check off. dip70-87 said "left the bar ... the landing model is stale"
/// for every one of them.
pub fn drift_words(k: &str, d: &serde_json::Value) -> (String, String, String) {
    let on = d["alarm"].as_bool().unwrap_or(false);
    let name = d["name"].as_str().unwrap_or(k).to_string();
    let scope = d["scope"].as_str().unwrap_or("?");
    let (live, paper, z) = (d["live_sol"].as_f64().unwrap_or(0.0), d["paper_sol"].as_f64().unwrap_or(0.0), d["z"].as_f64().unwrap_or(0.0));
    let nums = format!("live {live:+.3} paper {paper:+.3} (z {z:+.1})");
    if !on { return (format!("{name} is back inside the bar over {scope}: {nums}"), String::new(), String::new()); }
    let b = &d["bar"];
    let total_ok = b["total_ok"].as_bool().unwrap_or(false);
    let off: Vec<&str> = [("sign_ok", "win/loss sign"), ("agree_ok", "fill / no-fill agreement"), ("rate_ok", "fill rate")].iter()
        .filter(|(kk, _)| b[*kk].as_bool() == Some(false)).map(|(_, w)| *w).collect();
    // below: the paper expected more than live made (diff = paper - live > 0, the sign of z too)
    let below = paper - live > 0.0;
    if !total_ok || off.is_empty() {
        if below {
            (format!("{name} live BELOW paper over {scope}, out of the bar: {nums}"),
             ": the paper is too optimistic, the landing model looks stale: propose a refresh (paper_fit + paper_check + owner OK)".into(),
             format!("PAPER DRIFT {name}: live below paper, the landing model looks stale"))
        } else {
            (format!("{name} live ABOVE paper over {scope}, out of the bar: {nums}"),
             ": live beats the paper (the paper is too pessimistic; not a loss): no action needed now, refresh the model at the next fit".into(),
             format!("PAPER DRIFT {name}: live beats paper (paper too pessimistic, not a loss)"))
        }
    } else {
        (format!("{name} P&L inside the bar over {scope} ({nums}) but {} off", off.join(" + ")),
         format!(": the paper's fills disagree with live ({}); P&L agrees: check the landing model at the next fit", off.join(", ")),
         format!("PAPER DRIFT {name}: P&L inside the bar, {} off", off.join(" + ")))
    }
}

fn paper_thread(rx: crossbeam_channel::Receiver<PIn>, out: crossbeam_channel::Sender<Out>, user: String, mut path: String, alerts: Arc<Mutex<Vec<(String, String, String)>>>, synth: bool) {
    let rec = |v: serde_json::Value| { let _ = out.send(Out::Rec(v)); };
    let line = |l: String| { let _ = out.send(Out::Line(l)); };
    let replay = REPLAY.load(Ordering::SeqCst);
    let mut ours = vec![user];
    ours.extend(REPLAY_OURS.read().unwrap_or_else(|e| e.into_inner()).iter().cloned());
    let mut o = Online::new(OnlineCfg { ours, synth_clock: replay, dry_empty: replay, ..Default::default() });
    let mut model: Option<Model> = None;
    let mut model_mt: Option<std::time::SystemTime> = None;
    let mut model_stat = Instant::now();
    let try_load = |path: &str, model: &mut Option<Model>, mt: &mut Option<std::time::SystemTime>| {
        *mt = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let now = arbx::feeds::clock::now_ns();
        match load_model(path) {
            Ok(m) => {
                let mut j = m.json(); j["ev"] = "paper_model".into(); j["ok"] = true.into(); j["path"] = path.into(); j["t"] = now.into();
                rec(j);
                line(format!("  PAPER MODEL loaded: {} sha256 {} ({} cells, {} sell sets, fit runs {}) from {path}", m.version, m.sha256, m.cells.len(), m.sell.len(), m.fit_runs.join(",")));
                *model = Some(m);
            }
            Err(e) => {
                rec(serde_json::json!({"ev": "paper_model", "ok": false, "path": path, "err": e, "in_use": model.as_ref().map(|m| m.version.clone()), "t": now}));
                line(format!("  PAPER MODEL NOT loaded ({e}): {}", match model { Some(m) => format!("{} stays", m.version), None => "nothing settles until a model loads".into() }));
            }
        }
    };
    try_load(&path, &mut model, &mut model_mt);
    let (mut last_poll, mut last_status) = (Instant::now(), Instant::now());
    let mut busy = Duration::ZERO;
    let (mut n_win, mut n_pair) = (0u64, 0u64);
    let emit = |set: Vec<arbx::paper_online::Settled>, n_win: &mut u64, n_pair: &mut u64| {
        for s in set {
            let mut r = s.rec;
            if r["ev"] == "paper_pair" { *n_pair += 1; } else { *n_win += 1; }
            r["t"] = arbx::feeds::clock::now_ns().into();
            rec(r);
        }
    };
    let status = |o: &mut Online, model: &Model, busy: Duration, n_win: u64, n_pair: u64, final_: bool| -> serde_json::Value {
        let (arms, parts, drift) = o.status(model);
        for (k, d) in drift {
            let on = d["alarm"].as_bool().unwrap_or(false);
            let (txt, tail, title) = drift_words(&k, &d);
            let mut d = d; d["t"] = arbx::feeds::clock::now_ns().into();
            rec(d);
            line(format!("PAPER DRIFT: {txt}{tail}"));
            if on { alerts.lock().unwrap_or_else(|e| e.into_inner()).push((k.clone(), title, txt)); }
        }
        // dip93: a kill mark's verdict: said once
        for (k, name, d, txt) in o.kill_news() {
            let dead = d["verdict"] == "dead";
            line(format!("*** {name} KILL MARK: {txt}{} ***", if dead { ": THE ARM DOES NOT PAY ON PAPER" } else { "" }));
            rec(serde_json::json!({"ev": "paper_kill", "arm": k, "name": name, "verdict": d["verdict"], "kill": d, "t": arbx::feeds::clock::now_ns()}));
            alerts.lock().unwrap_or_else(|e| e.into_inner()).push((format!("{k}_kill"), format!("{name}: the kill mark of its paper: {}", if dead { "DEAD" } else { "passed" }), txt));
        }
        let j = serde_json::json!({"ev": if final_ { "paper_final" } else { "paper_status" }, "model": model.version, "sha": model.sha12, "queue": 0, "dropped": DROPPED.load(Ordering::Relaxed),
            "windows": n_win, "pairs": n_pair, "cpu_ms": busy.as_millis() as u64, "trades": o.n_trades, "records": o.n_recs, "arms": arms, "t": arbx::feeds::clock::now_ns()});
        if !final_ {
            line(format!("PAPER status: {} ({}) | {}{}", model.version, model.sha12, if parts.is_empty() { "no window yet".into() } else { parts.join(" | ") },
                match DROPPED.load(Ordering::Relaxed) { 0 => String::new(), d => format!(" | DROPPED {d} inputs (queue full)") }));
        }
        j
    };
    let _ = synth;
    loop {
        let m = rx.recv_timeout(POLL_EVERY);
        let t0 = Instant::now();
        match m {
            Ok(PIn::Rec(v)) => o.on_rec(&v),
            Ok(PIn::Trades { slot, idx, t_rx, tr }) => {
                let v: Vec<FeedTrade> = tr.iter().map(|(m, u, b, s, t, vs, vt)| FeedTrade { mint: b58(m), user: b58(u), buy: *b, sol: *s, tok: *t, vs: *vs, vt: *vt }).collect();
                o.on_trades(slot, idx, t_rx, &v);
            }
            Ok(PIn::Pool { slot, idx, t_rx, tr }) => {
                let v: Vec<FeedTrade> = tr.iter().map(|(m, u, b, s, t, vs, vt)| FeedTrade { mint: b58(m), user: b58(u), buy: *b, sol: *s, tok: *t, vs: *vs, vt: *vt }).collect();
                o.on_pool_trades(slot, idx, t_rx, &v);
            }
            Ok(PIn::Slot(s)) => o.on_slot(s),
            Ok(PIn::Model(p)) => { path = p; try_load(&path, &mut model, &mut model_mt); }
            Ok(PIn::Finish(reply)) => {
                let j = match model.as_ref() {
                    Some(mdl) => {
                        let set = o.poll(mdl, true);
                        emit(set, &mut n_win, &mut n_pair);
                        busy += t0.elapsed();
                        let mut j = status(&mut o, mdl, busy, n_win, n_pair, true);
                        if let Some(x) = j.as_object_mut() { x.remove("ev"); }
                        j
                    }
                    None => serde_json::json!({"paper": "on", "model": null, "err": "no model loaded"}),
                };
                let _ = reply.send(j);
                return;
            }
            Ok(PIn::Stop) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
        }
        if last_poll.elapsed() >= POLL_EVERY {
            last_poll = Instant::now();
            if model_stat.elapsed() >= MODEL_STAT {
                model_stat = Instant::now();
                let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                if mt != model_mt { try_load(&path, &mut model, &mut model_mt); }
            }
            if let Some(mdl) = model.as_ref() {
                let set = o.poll(mdl, false);
                emit(set, &mut n_win, &mut n_pair);
                if last_status.elapsed() >= STATUS_EVERY { last_status = Instant::now(); busy += t0.elapsed(); let j = status(&mut o, mdl, busy, n_win, n_pair, false); rec(j); }
            }
        }
        busy += t0.elapsed();
    }
}


// ---------------------------------------------------------------------------------------------------------------- paper_replay (engine)
/// `snipe_engine --paper-replay IN.schr1 --paper-replay-ctl CTL --paper-replay-out OUT [--paper-replay-ours B58] [--paper-replay-flags "..."]`
/// (paper_replay's engine mode): the engine's decision code over a recorder day in chain order, WITHOUT a sender thread, a send path or an
/// RPC (the test probe's PsLive: chain work is queued, never run), paper on from the control file; paper's records -> OUT. T2 / RA /
/// SCH windows have no sender here: the paper's dry sender runs their schedule from the arm record (k, drop, size, window)
pub fn replay_main(argv: &[String]) -> anyhow::Result<()> {
    use std::io::{Read, Write};
    let arg = |k: &str| argv.iter().position(|x| x == k).and_then(|i| argv.get(i + 1)).cloned();
    let inp = arg("--paper-replay").ok_or_else(|| anyhow::anyhow!("--paper-replay IN.schr1"))?;
    let ctl = arg("--paper-replay-ctl").ok_or_else(|| anyhow::anyhow!("--paper-replay-ctl CTL.json (with \"paper\": \"on\")"))?;
    let outp = arg("--paper-replay-out").ok_or_else(|| anyhow::anyhow!("--paper-replay-out OUT.jsonl"))?;
    let c: serde_json::Value = serde_json::from_slice(&std::fs::read(&ctl)?)?;
    if c["paper"] != "on" { anyhow::bail!("{ctl}: \"paper\" must be \"on\""); }
    for k in ["--live-send", "--fast-send"] { if argv.iter().any(|x| x == k) { anyhow::bail!("{k}: the replay never sends"); } }
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.85",
        "--presend-live-ledger-control", &ctl, "--presend-live-ms", "50"].iter().map(|s| s.to_string()).collect();
    if let Some(f) = arg("--paper-replay-flags") { a.extend(f.split_whitespace().map(String::from)); }
    let whale: f64 = a.iter().position(|x| x == "--presend-whale-pct").and_then(|i| a.get(i + 1)).and_then(|x| x.parse().ok()).unwrap_or(6.0);
    let ps = arbx::presend::Params { whale_pct: whale, tp: 0.20, sl: 0.20, ..Default::default() };
    let cfg = Cfg::from_argv(&a, &ps, true, 1_000_000_000)?.ok_or_else(|| anyhow::anyhow!("no pre-send config"))?;
    let user: Pk = [0x7Au8; 32];
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let _g = rt.enter();
    let ours = arg("--paper-replay-ours").into_iter().collect::<Vec<_>>();
    REPLAY_OURS.write().unwrap_or_else(|e| e.into_inner()).clone_from(&ours);
    REPLAY.store(true, Ordering::SeqCst);
    let (mut p, _atx, orx) = PsLive::for_test(cfg, user);
    let f = std::fs::File::open(&inp)?;
    let mut rd = std::io::BufReader::with_capacity(1 << 24, f);
    let mut hdr = [0u8; 24];
    rd.read_exact(&mut hdr)?;
    if &hdr[..8] != b"SCHR1\0\0\0" { anyhow::bail!("{inp}: not an SCHR1 file (mk_replay_input.py)"); }
    let nk = u64::from_le_bytes(hdr[8..16].try_into().unwrap()) as usize;
    let nr = u64::from_le_bytes(hdr[16..24].try_into().unwrap());
    let mut keys = vec![[0u8; 32]; nk];
    for k in keys.iter_mut() { rd.read_exact(k)?; }
    let mut out = std::io::BufWriter::new(std::fs::File::create(&outp)?);
    let mut n_out = 0usize;
    let mut keep = |orx: &crossbeam_channel::Receiver<Out>, out: &mut std::io::BufWriter<std::fs::File>| {
        for o in orx.try_iter() {
            match o {
                Out::Rec(v) => { if v["ev"].as_str().is_some_and(|e| e.starts_with("paper_")) { let _ = writeln!(out, "{v}"); n_out += 1; } }
                Out::Line(l) => { if l.contains("PAPER") { eprintln!("{l}"); } }
            }
        }
    };
    let launch = |m: &Pk| -> Option<Launch> { Some(snipe_build::launch_from_target(*m, *m)) };
    let (mut cur, mut trades, mut creates, mut mayhem): ((u64, u32, u32), Vec<TradeEvent>, Vec<CreateEvent>, bool) = ((0, 0, 0), Vec::new(), Vec::new(), false);
    let mut last_slot = 0u64;
    let t0 = Instant::now();
    let flush = |p: &mut PsLive, cur: (u64, u32, u32), trades: &mut Vec<TradeEvent>, creates: &mut Vec<CreateEvent>, mayhem: bool| {
        if trades.is_empty() && creates.is_empty() { return; }
        let (s, i, bt) = cur;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&s.to_be_bytes()); sig[8..12].copy_from_slice(&i.to_be_bytes()); sig[12] = 0x70;
        let x = arbx::feeds::ExecInfo { index: i as u64, fee: 5_000, ok: true, trades: std::mem::take(trades), creates: std::mem::take(creates), mayhem };
        let t = bt as u64 * 1_000_000_000 + i as u64 * 1_000;
        let a = arbx::feeds::Arrival { feed: 0, slot: s, t_rx: t, t_decoded: t, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], ..Default::default() }, poh: None,
            raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        p.on_exec(&a, &x, s, launch, &|_| false, None);
    };
    let mut rec = [0u8; 80];
    for _ in 0..nr {
        rd.read_exact(&mut rec)?;
        let s = u64::from_le_bytes(rec[0..8].try_into().unwrap());
        let i = u32::from_le_bytes(rec[8..12].try_into().unwrap());
        let kind = rec[16];
        let buy = rec[17] == 1;
        let bt = u32::from_le_bytes(rec[20..24].try_into().unwrap());
        let (mi, ui, xi) = (u32::from_le_bytes(rec[24..28].try_into().unwrap()) as usize, u32::from_le_bytes(rec[28..32].try_into().unwrap()) as usize, u32::from_le_bytes(rec[32..36].try_into().unwrap()) as usize);
        let q = |o: usize| u64::from_le_bytes(rec[o..o + 8].try_into().unwrap());
        if (s, i) != (cur.0, cur.1) {
            flush(&mut p, cur, &mut trades, &mut creates, mayhem);
            mayhem = false;
            if s > last_slot { if last_slot > 0 && s / 2 != last_slot / 2 { p.tick(s, None); let _ = p.take_cmds(); keep(&orx, &mut out); } last_slot = s; }
            cur = (s, i, bt);
        }
        if cur.2 == 0 { cur.2 = bt; }
        if kind == 0 { trades.push(TradeEvent { mint: keys[mi], sol: q(40), tok: q(48), buy, user: keys[ui], vsol: q(56), vtok: q(64), fbps: 95, cbps: 30 }); }
        else { creates.push(CreateEvent { mint: keys[mi], bonding_curve: [0; 32], user: keys[ui], creator: keys[xi] }); if kind == 2 { mayhem = true; } }
    }
    flush(&mut p, cur, &mut trades, &mut creates, mayhem);
    p.tick(last_slot + 3_000, None);
    let fin = p.finish(last_slot + 3_100, None);
    let _ = p.take_cmds();
    keep(&orx, &mut out);
    let pj = fin.get("dip70_paper").cloned().unwrap_or(serde_json::Value::Null);
    writeln!(out, "{}", serde_json::json!({"ev": "paper_replay_end", "input": inp, "records": nr, "slots_to": last_slot, "paper": pj}))?;
    out.flush()?;
    REPLAY.store(false, Ordering::SeqCst);
    eprintln!("paper_replay (engine): {nr} input records -> {n_out} paper records -> {outp} in {:.0} s", t0.elapsed().as_secs_f64());
    for x in pj["arms"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) { eprintln!("  {}", x); }
    Ok(())
}

#[cfg(test)]
#[path = "dip70_paper_tests.rs"]
mod dip70_paper_tests;
