// =====================================================================================================================
// dip56 WF1 (wallet follow 1) as a LOG-ONLY arm kind "wf1" (src/wf1.rs = the rule, equal to the study's wf1lib.py;
// src/toktrack.rs = the token state; SPEC: ~/sniper-studies/sniper-presend-rivals/wf1/SPEC.md sections 1-8). OFF unless
// --presend-live-wf1 on: then `wf1` is None, no hook does anything, every record, line and try is dip55's.
//
//   --presend-live-wf1 on               the rule runs in LOG mode: NOTHING IS EVER SENT (no live path exists in this build)
//   --presend-live-wf1-preload PATH     the daily wallet list (wf1_preload.py). Without a usable list WF1 does not run:
//                                       no file / not a WF1 preload / an empty list / built more than 30 h ago
// HOT KEY (the ledger control file): "wf1": "off" | "log". Absent = "log". "live" is REFUSED ("WF1 live is not built"): the
// mode stays + a presend_live_ledger_mode {ok: false} record and a line. The filter state carries "wf1" only with the flag.
//
// OFF THE HOT PATH. Per executed pump tx the main loop does: a slot compare; per create one set insert; per trade one set
// lookup (is the token one we saw created, and still young?) and, for those, one try_send into a BOUNDED queue. The token
// state, the arm rule, the paper and every JSON record run on the thread "wf1" (inline in the tests), which POLLS its queue
// (no wake-up call on the sender's side). A full queue DROPS the message and counts it; it never waits. Only for a >= 0.9 SOL buy of a LISTED wallet (a few hundred a day) the main
// loop also looks up which of our kinds is on the token and copies the tx's account keys (for `ata_ok`).
//
// RECORDS (run jsonl, written by the wf1 thread through the probe's writer; kind "wf1" on each; never through rec(): they
// are in no filter's input (FP-NOBOT, skip2, holder ledger) and in none of the T2 / RA / PD7 / MH1 counts):
//   presend_live_wf1_start   the configuration, the preload (wallets, build time, last slot, history) and its verdict
//   presend_live_wf1_trig    ONE PER TRIGGER (a listed wallet's first-crossing buy >= 0.9 SOL on a followed token): SPEC 8.1.
//                            Armed token: written when the paper exit is on the tape (trigger slot + 4), with the five rows
//                            (+5 / +15 / +30 / +60 / next) x 0.35 and 0.5 SOL. Not armed: at once, "armed": 0, no rows.
//   presend_live_wf1_hour    per PKT hour: armed token-slots, would-send tries (3 per armed token-slot) and their bill at
//                            5,110 lamports, triggers armed / capped / not armed, paper fills / sums / net per row and size,
//                            tokens armed at once (mean, max, slots the cap of 5 cut), coverage
//   run_end "wf1"            the same totals for the run
//
// dip62: THE LIVE PATH is ps62_wf1.rs, behind the interlock --presend-live-wf1-live-allow on (owner OK 11-24). Without that flag
// everything in this file is as described here (log only, "live" refused). With it this file hands over: the control file's
// reading (the mode off | log | live and the live values), a `Link` on the wf1 thread (the armed tokens of each slot and the
// counted triggers go to the main loop), our own trades (state only, never a paper tape).
// =====================================================================================================================
use super::*;
use arbx::wf1 as w1;

pub const KEY: &str = "wf1";
/// the queue to the wf1 thread (creates, followed tokens' trades, one clock per slot)
const QUEUE: usize = 65_536;

#[derive(Clone, Debug, PartialEq)]
pub struct Wf1Cfg { pub on: bool, pub preload: Option<String> }
impl Wf1Cfg {
    pub fn off() -> Wf1Cfg { Wf1Cfg { on: false, preload: None } }
    /// `flags` = pslive's D56FLAGS (the names live there for the start-up flag check)
    pub fn from_argv(argv: &[String], flags: &[&str; 2]) -> Result<Wf1Cfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let [f_on, f_pre] = *flags;
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let on = match arg(f_on).as_deref() { None | Some("off") => false, Some("on") => true, Some(x) => bail!("{f_on} {x}: on | off (log only: WF1 live is not built)") };
        if !on { if has(f_pre) { bail!("{f_pre} needs {f_on} on"); } return Ok(Wf1Cfg::off()); }
        Ok(Wf1Cfg { on, preload: arg(f_pre) })
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"preload": self.preload, "params": w1::Params::V1}) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log }
impl Mode { pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log" } } }

/// the control file's "wf1": Ok(None) absent, Ok(Some(mode)), Err(why) ("live" is refused here: no live path in this build)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Option<Mode>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    match o.get(KEY) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(x) => match x.as_str() {
            Some("off") => Ok(Some(Mode::Off)),
            Some("log") => Ok(Some(Mode::Log)),
            Some("live") => Err("WF1 live is not built (log only in this build)".into()),
            _ => Err(format!("\"{KEY}\": {x} (off | log)")),
        },
    }
}

/// the preload at the start: the list (None: WF1 does not run) and what the start record / the acceptance line say
pub struct Loaded { pub list: Option<Vec<Pk>>, pub json: serde_json::Value, pub line: String,
    /// dip62: the file's build time and whether it passed the acceptance line (0 / false for a file that did not parse)
    pub built_unix: u64, pub ok: bool, pub built_pkt: String }

/// a unix time in PKT (UTC+5): (month, day, hour 0..23, minute)
pub(super) fn pkt_parts(unix: u64) -> (i64, i64, u64, u64) {
    let s = unix + 5 * 3600;
    let (d, h, mi) = (s / 86_400, (s % 86_400) / 3600, (s % 3600) / 60);
    let z = d as i64 + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    (if mp < 10 { mp + 3 } else { mp - 9 }, doy - (153 * mp + 2) / 5 + 1, h, mi)
}
/// "MM-DD HH:MM AM PKT" (the builder's style)
pub fn pkt(unix: u64) -> String {
    let (mon, day, h, mi) = pkt_parts(unix);
    format!("{mon:02}-{day:02} {:02}:{mi:02} {} PKT", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

/// read and judge the preload at `now_unix` (pure but for the file read: unit-tested on files)
pub fn load_preload(path: Option<&str>, now_unix: u64) -> Loaded { load_preload_n(path, now_unix, w1::Params::V1.max_list) }
/// dip62: ... with the list cut at `max` wallets (the log build: 80; with the live interlock: 240)
pub fn load_preload_n(path: Option<&str>, now_unix: u64, max: usize) -> Loaded {
    let refused = |why: String| Loaded { built_unix: 0, ok: false, built_pkt: String::new(), list: None, json: serde_json::json!({"preload": path, "ok": false, "arm": false, "err": why}),
        line: format!("WF1 PRELOAD REFUSED ({why}): WF1 does NOT run in this run (no armed slot, no record); the other kinds are not affected") };
    let Some(p) = path else { return refused("no --presend-live-wf1-preload".into()) };
    let txt = match std::fs::read_to_string(p) { Ok(t) => t, Err(e) => return refused(format!("{p}: {e}")) };
    let pre = match w1::preload_json(&txt) { Ok(x) => x, Err(e) => return refused(format!("{p}: {e}")) };
    let (arm, ok, why) = w1::preload_verdict(&pre, now_unix);
    let n = pre.list.len().min(max);
    let body = format!("wallets on {} | dropped {} | last slot {} ({}) | history {:.0} h | scored buys {} from {} wallets | built {}{}", pre.list.len(), pre.dropped, pre.slot, pkt(pre.slot_unix), pre.hist_hours,
        pre.scored, pre.hist_wallets, pre.built_pkt, if pre.list.len() > n { format!(" | the first {n} are used") } else { String::new() });
    let json = serde_json::json!({"preload": p, "ok": ok, "arm": arm, "why": why, "wallets": pre.list.len(), "used": n, "dropped": pre.dropped, "slot": pre.slot, "slot_unix": pre.slot_unix, "built_unix": pre.built_unix,
        "hist_hours": pre.hist_hours, "scored": pre.scored, "hist_wallets": pre.hist_wallets});
    let (bu, bp) = (pre.built_unix, pre.built_pkt.clone());
    if !arm { return Loaded { built_unix: bu, ok: false, built_pkt: bp, list: None, json, line: format!("WF1 PRELOAD REFUSED ({}) | {body}: WF1 does NOT run in this run", why.join("; ")) }; }
    let line = if ok { format!("WF1 PRELOAD OK | {body}") } else { format!("WF1 PRELOAD LOADED, NOT ACCEPTED ({}) | {body}: WF1 logs with this list; the run's log does not count for the acceptance gates", why.join("; ")) };
    Loaded { list: Some(pre.list), json, line, built_unix: bu, ok, built_pkt: bp }
}

/// what the main loop adds to a listed wallet's >= 0.9 SOL buy
pub struct Hot { pub other: Option<&'static str>, pub keys: Vec<Pk> }

pub enum Msg {
    Clock { slot: u64 },
    Create { mint: Pk, slot: u64, creator: Pk },
    Trade { tr: w1::Tr, hot: Option<Box<Hot>> },
    /// dip62: OUR OWN trade (a live WF1 fill / its sell): the token's state only, never a paper tape (sent only with the interlock)
    Own(w1::Tr),
    /// dip62: a reloaded list (rank order)
    List(Vec<Pk>),
    Stop(crossbeam_channel::Sender<serde_json::Value>),
}

/// what the status line reads of the thread's state (copied by the thread once per slot)
#[derive(Clone, Default)]
pub struct Snap { pub cnt: w1::Cnt, pub tokens: usize, pub papers: usize, pub armed_now: u64, pub recs: u64 }

/// THE WORK (the wf1 thread; inline in the tests): the rule, the trigger records, the hourly counters
pub struct Work {
    pub core: w1::Core,
    out: crossbeam_channel::Sender<Out>,
    hour: (String, w1::Cnt),
    snap: Arc<Mutex<Snap>>,
    pub recs: u64,
    /// dip62: the live side's ends (None without --presend-live-wf1-live-allow on: nothing below touches it)
    pub link: Option<ps62_wf1::Link>,
}

pub fn unix_now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
/// the hourly record's key "MM-DD HH" (PKT, 24 h; as MH1's)
fn pkt_hour(ns: u64) -> String { let (mon, day, h, _) = pkt_parts(ns / 1_000_000_000); format!("{mon:02}-{day:02} {h:02}") }

impl Work {
    pub fn new(core: w1::Core, out: crossbeam_channel::Sender<Out>, snap: Arc<Mutex<Snap>>) -> Work { Work { core, out, hour: (String::new(), w1::Cnt::default()), snap, recs: 0, link: None } }

    pub fn handle(&mut self, m: Msg) -> bool {
        match m {
            Msg::Clock { slot } => {
                let a0 = self.core.cnt.armed_slots;
                // the hour's counters start with the first slot (a run without a trigger still writes its armed slots per hour)
                self.roll(arbx::feeds::clock::now_ns());
                self.core.clock(slot);
                // dip62: the tokens armed for this slot go to the main loop while WF1 is live (nothing without the interlock)
                if let Some(l) = self.link.as_mut() { l.clock(&self.core, slot); }
                self.flush();
                if let Ok(mut s) = self.snap.lock() { *s = Snap { cnt: self.core.cnt.clone(), tokens: self.core.tokens(), papers: self.core.papers_open(), armed_now: self.core.cnt.armed_slots - a0, recs: self.recs }; }
            }
            Msg::Create { mint, slot, creator } => self.core.create(mint, slot, creator),
            Msg::Own(tr) => { self.core.trade_own(&tr); self.flush(); }
            Msg::List(l) => { self.core.set_list(&l); if let Some(k) = self.link.as_mut() { k.set_list(&l); } }
            Msg::Trade { tr, hot } => {
                if let (Some(k), Some(h)) = (self.core.trade(&tr), hot) {
                    // SPEC 9.3 `ata_ok`: the buyer's associated Token-2022 account of the mint among the trigger tx's account keys
                    let ata = arbx::pda::ata(&tr.user, &tr.mint, &arbx::pda::TOKEN_2022);
                    self.core.note(k, h.other, Some(h.keys.contains(&ata) as u8));
                }
                self.flush();
            }
            Msg::Stop(ack) => {
                self.core.finish();
                self.flush();
                self.hour_rec();
                let _ = ack.send(self.totals());
                return false;
            }
        }
        true
    }

    /// the PKT hour changed: the hour that ended gets its record
    fn roll(&mut self, now: u64) {
        let hk = pkt_hour(now);
        if self.hour.0 == hk { return; }
        if self.hour.0.is_empty() { self.hour = (hk, self.core.cnt.clone()); return; }
        self.hour_rec();
        self.hour = (hk, self.core.cnt.clone());
    }

    fn flush(&mut self) {
        if self.core.out.is_empty() { return; }
        let now = arbx::feeds::clock::now_ns();
        self.roll(now);
        for r in self.core.take() {
            // dip62: a counted trigger's summary for the catch rate (nothing without the interlock)
            if let Some(l) = self.link.as_ref() { l.trig(&r); }
            let Ok(mut j) = serde_json::to_value(&r) else { continue };
            j["ev"] = "presend_live_wf1_trig".into();
            j["t"] = now.into();
            self.recs += 1;
            let _ = self.out.send(Out::Rec(j));
        }
    }

    /// the counters as a record's body (SPEC 8.2)
    pub fn cnt_json(c: &w1::Cnt, p: &w1::Params) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = w1::ROWS.iter().enumerate().map(|(r, row)| serde_json::json!({"row": if *row < 0 { serde_json::json!("next") } else { serde_json::json!(row) },
            "fills_035": c.fills[r][0], "sum_035": c.sum[r][0], "net_035": c.net(r, 0, p), "fills_05": c.fills[r][1], "sum_05": c.sum[r][1], "net_05": c.net(r, 1, p)})).collect();
        let sh = |n: u64| if c.trig_armed > 0 { (n as f64 / c.trig_armed as f64 * 1e4).round() / 1e4 } else { 0.0 };
        serde_json::json!({"slots": c.slots, "slots_armed": c.slots_armed, "armed_slots": c.armed_slots, "tries": c.tries, "tries_per_slot": p.tries, "try_fee": p.fail_fee, "bill": c.bill(p), "trip_fee": p.trip_fee,
            "at_once": {"mean": if c.slots_armed > 0 { ((c.armed_slots + c.capped_slots) as f64 / c.slots_armed as f64 * 100.0).round() / 100.0 } else { 0.0 }, "max": c.max_at_once, "cap": p.max_armed, "cap_cut_slots": c.cap_cut_slots,
                "capped_token_slots": c.capped_slots},
            "trades": c.trades, "candidates": c.cands, "candidates_listed": c.cands_listed, "trig_armed": c.trig_armed, "trig_capped": c.trig_capped, "trig_unarmed": c.trig_unarmed, "trig_open_pos": c.trig_open,
            "band15": {"in": c.band15[0], "below": c.band15[1], "above": c.band15[2]}, "rows": rows,
            "cov": {"n3": c.cov[0], "n5": c.cov[1], "n10": c.cov[2], "cov3": sh(c.cov[0]), "cov5": sh(c.cov[1]), "cov10": sh(c.cov[2])}})
    }
    fn hour_rec(&mut self) {
        if self.hour.0.is_empty() { return; }
        let d = self.core.cnt.sub(&self.hour.1);
        if d.slots == 0 && d.trades == 0 { return; }
        let mut j = Work::cnt_json(&d, &self.core.p);
        // the hour's own maximum is not kept: the run's so far
        j["ev"] = "presend_live_wf1_hour".into(); j["kind"] = "wf1".into(); j["hour_pkt"] = self.hour.0.clone().into(); j["t"] = arbx::feeds::clock::now_ns().into();
        j["tokens"] = self.core.tokens().into();
        self.hour.1 = self.core.cnt.clone();
        let _ = self.out.send(Out::Rec(j));
    }
    pub fn totals(&self) -> serde_json::Value {
        let mut j = Work::cnt_json(&self.core.cnt, &self.core.p);
        j["tokens"] = self.core.tokens().into(); j["records"] = self.recs.into();
        j["tracker"] = serde_json::json!({"trades": self.core.track.n_trades, "past_age": self.core.track.n_old, "tokens_dropped": self.core.track.n_dropped});
        j
    }
}

/// the wf1 thread's loop: it POLLS the queue (0.5 ms naps when empty) instead of sleeping in recv(). A receiver parked in recv() makes
/// every send of the main loop wake it (a futex call, ~0.5 us measured per trade); a polled queue costs the sender a slot write only
pub fn poll_loop(rx: crossbeam_channel::Receiver<Msg>, mut f: impl FnMut(Msg) -> bool) {
    loop {
        match rx.try_recv() {
            Ok(m) => { if !f(m) { break; } }
            Err(crossbeam_channel::TryRecvError::Empty) => std::thread::sleep(Duration::from_micros(500)),
            Err(crossbeam_channel::TryRecvError::Disconnected) => break,
        }
    }
}

/// the probe's WF1 state (the main loop's side)
pub struct Wf1 {
    pub cfg: Wf1Cfg,
    pub mode: Mode,
    /// the preload gave a usable list (else nothing is fed, whatever the mode)
    pub runs: bool,
    /// the listed wallets (the main loop only asks "is this buyer listed?")
    listed: FxHashSet<Pk>,
    /// the tokens followed: seen created, not older than the tracker keeps them; their creation order for the prune
    young: FxHashMap<Pk, u64>, young_q: VecDeque<(u64, Pk)>,
    tx: Option<crossbeam_channel::Sender<Msg>>,
    /// the tests' inline worker (no thread)
    pub inline: Option<Work>,
    snap: Arc<Mutex<Snap>>,
    clock: u64,
    pub fed: u64, pub dropped: u64, pub hot: u64,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    ctl_errors: u64,
    loaded: serde_json::Value, loaded_line: String,
    /// dip62 LIST RELOAD: the preload file as last seen (path, its modification time, the last look); the build time of the list IN
    /// USE (the newest accepted one); the list's cap (80; 240 with the live interlock); reloads accepted / refused
    pre: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub built_unix: u64, max_list: usize, pub reloads: u64, pub reload_refused: u64,
    /// tests: seconds added to the wall clock (the 30 h rule without waiting)
    pub test_now_add: u64,
}

impl Wf1 {
    pub fn open(cfg: &Wf1Cfg, out: &crossbeam_channel::Sender<Out>, thread: bool) -> Wf1 {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Wf1::open_at(cfg, out, thread, now)
    }
    pub fn open_at(cfg: &Wf1Cfg, out: &crossbeam_channel::Sender<Out>, thread: bool, now_unix: u64) -> Wf1 { Wf1::open_link(cfg, out, thread, now_unix, None) }
    /// dip62: `live` = the live side's "plans wanted" flag and channel (None: exactly dip61's open)
    pub fn open_link(cfg: &Wf1Cfg, out: &crossbeam_channel::Sender<Out>, thread: bool, now_unix: u64, live: Option<(Arc<AtomicBool>, crossbeam_channel::Sender<ps62_wf1::Up>, u64)>) -> Wf1 {
        // dip62: with the interlock the list holds up to 240 wallets (the preload decides) and the paper's bill counts the tries the
        // live split sends per armed token-slot at the start (without it: the frozen 80 / 3 of dip61)
        let par = match &live { Some((_, _, tries)) => w1::Params { max_list: w1::LIVE_MAX_LIST, tries: *tries, ..w1::Params::V1 }, None => w1::Params::V1 };
        let l = load_preload_n(cfg.preload.as_deref(), now_unix, par.max_list);
        let runs = l.list.is_some();
        let built_unix = l.built_unix;
        let pre = cfg.preload.clone().map(|p| { let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok(); (p, mt, Instant::now()) });
        let list = l.list.unwrap_or_default();
        let core = w1::Core::new(par, &list);
        let listed: FxHashSet<Pk> = core.list.keys().copied().collect();
        let snap = Arc::new(Mutex::new(Snap::default()));
        let mut work = Work::new(core, out.clone(), snap.clone());
        if let Some((on, up, _)) = live { work.link = Some(ps62_wf1::Link::new(on, up, &list)); }
        let (tx, inline) = if thread && runs {
            let (tx, rx) = crossbeam_channel::bounded::<Msg>(QUEUE);
            let mut w = work;
            std::thread::Builder::new().name("wf1".into()).spawn(move || poll_loop(rx, move |m| w.handle(m))).expect("wf1 thread");
            (Some(tx), None)
        } else { (None, Some(work)) };
        Wf1 { cfg: cfg.clone(), mode: Mode::Log, runs, listed, young: FxHashMap::default(), young_q: VecDeque::new(), tx, inline, snap, clock: 0, fed: 0, dropped: 0, hot: 0, ctl: None, ctl_errors: 0,
            loaded: l.json, loaded_line: l.line, pre, built_unix, max_list: par.max_list, reloads: 0, reload_refused: 0, test_now_add: 0 }
    }
    /// tests: a queue of `cap` messages that nothing drains (the drop-and-count path)
    #[cfg(test)]
    pub fn test_stuck_queue(&mut self, cap: usize) -> crossbeam_channel::Receiver<Msg> {
        let (tx, rx) = crossbeam_channel::bounded::<Msg>(cap);
        self.tx = Some(tx); self.inline = None;
        rx
    }
    pub fn tokens(&self) -> usize { self.young.len() }
    /// dip62: the wallets on the list in use
    pub fn listed_n(&self) -> usize { self.listed.len() }
    /// dip62: hours since the list in use was built (the NEWEST accepted list's build time)
    pub fn list_age_h(&self) -> f64 { (unix_now() + self.test_now_add).saturating_sub(self.built_unix) as f64 / 3600.0 }
    /// tests: the next look at the preload file is due now
    #[cfg(test)]
    pub fn test_force_reload(&mut self) { if let Some(p) = self.pre.as_mut() { p.1 = None; p.2 = Instant::now() - Duration::from_secs(11); } }
    #[inline]
    fn send(&mut self, m: Msg) {
        match (&self.tx, self.inline.as_mut()) {
            (Some(tx), _) => { if tx.try_send(m).is_err() { self.dropped += 1; } }
            (None, Some(w)) => { w.handle(m); }
            _ => {}
        }
    }
}

impl PsLive {
    /// which of our kinds has a window armed or a position on `mint` now (the trigger record's `other_kind`)
    pub(super) fn wf1_other(&self, mint: &Pk) -> Option<&'static str> {
        // dip62: our own live WF1 window / position says "wf1" (never without the interlock: dip61's kinds)
        let kind = |w: u64| if self.wf1l_w(w) { "wf1" } else if self.rearm_w(w) { "rearm" } else if self.pd7_w(w) { self.pd7_kind(w) } else if self.mh1_w(w) { "mh1" } else if self.wd_win(w).is_some() { "wide" } else { "t2" };
        if let Some(p) = self.pos.get(mint) { return Some(kind(p.w)); }
        self.armed.get(mint).map(|w| kind(*w))
    }

    /// the start record and lines, the mode from the control file (nothing without the flag)
    pub(super) fn wf1_start(&mut self) {
        let Some(d) = self.wf1.as_mut() else { return };
        d.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        let p = w1::Params::V1;
        let r = serde_json::json!({"ev": "presend_live_wf1_start", "kind": "wf1", "cfg": d.cfg.json(), "mode": d.mode.s(), "runs": d.runs, "loaded": d.loaded, "listed": d.listed.len(), "queue": QUEUE,
            "t": arbx::feeds::clock::now_ns()});
        let l = format!("DIP56 WF1 (wallet follow, LOG ONLY: nothing is sent, no live path in this build): trigger = a listed wallet's first-crossing buy >= {:.1} SOL (age {}..{}, curve at slot start >= {} SOL) | armed (A1): age {}..{}, curve {}..{} SOL, >= {} SOL bought in {} slots, last trade <= {} slots, last buy >= {:.1} SOL <= {} slots; at most {} tokens at once | paper: +5 / +15 / +30 / +60 / next, 0.35 and 0.5 SOL, sold {} slots later; would-send {} tries per armed token-slot at {} lamports | own thread, queue {QUEUE}, drop-and-count | control key \"{KEY}\": off | log (live refused)",
            p.min_buy as f64 / 1e9, p.age_min, p.age_max, p.ref_min / 1_000_000_000, p.arm.age_lo, p.arm.age_hi, p.arm.vs_lo / 1_000_000_000, p.arm.vs_hi / 1_000_000_000, p.arm.buy100 / 1_000_000_000, p.win, p.arm.dt,
            p.big_buy as f64 / 1e9, p.arm.sb15, p.max_armed, p.hold, p.tries, p.fail_fee);
        let l2 = d.loaded_line.clone();
        self.rec(r);
        self.line(l);
        self.line(l2);
        self.wf1_ctl_check(true);
    }

    pub(super) fn wf1_ctl_check(&mut self, force: bool) {
        let Some(d) = self.wf1.as_mut() else { return };
        let Some((path, mt0, at)) = d.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = d.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = d.ctl.as_mut() { c.1 = mt; }
        // dip62: with the interlock the live module reads the file (the mode off | log | live and its own keys)
        if self.wf1l_on() {
            let (cap, gcap) = self.wf1l.as_ref().map_or((0, 0), |l| (l.cfg.cap, l.cfg.gcap));
            let got = match std::fs::read(&path) { Ok(b) => ps62_wf1::ctl_parse(&b, cap, gcap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ps62_wf1::ctl_parse(b"{}", cap, gcap), Err(e) => Err(e.to_string()) };
            return self.wf1l_ctl(got, &path, force);
        }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.to_string()) };
        self.wf1_ctl_apply(got, &path);
    }

    /// apply a parsed control value (the tests call it directly)
    pub(super) fn wf1_ctl_apply(&mut self, got: std::result::Result<Option<Mode>, String>, path: &str) {
        let Some(d) = self.wf1.as_mut() else { return };
        let was = d.mode;
        match got.map(|m| m.unwrap_or(Mode::Log)) {
            Err(e) => {
                d.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "kept": was.s(), "path": path, "dip56": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip56: \"{KEY}\" REFUSED ({e}): stays {}", was.s()));
            }
            Ok(m) if m == was => {}
            Ok(m) => {
                d.mode = m;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip56": {KEY: m.s()}, "was": {"dip56": {KEY: was.s()}}, "path": path, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip56: {KEY} {} -> {} ({path})", was.s(), m.s()));
            }
        }
    }

    /// ONE EXECUTED TX (on_exec): the slot clock, the creates, the followed tokens' trades: queued for the wf1 thread (never a wait)
    #[inline]
    pub(super) fn wf1_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        let Some(d) = self.wf1.as_mut() else { return };
        if d.mode == Mode::Off || !d.runs || !x.ok { return; }
        if a.slot > d.clock {
            d.clock = a.slot;
            d.send(Msg::Clock { slot: a.slot });
            // the tokens past the age the tracker follows leave the set
            let lim = w1::Params::V1.track_age;
            while d.young_q.front().is_some_and(|q| q.0 + lim < a.slot) { if let Some((s, m)) = d.young_q.pop_front() { if d.young.get(&m) == Some(&s) { d.young.remove(&m); } } }
        }
        for c in &x.creates {
            if d.young.contains_key(&c.mint) { continue; }
            d.young.insert(c.mint, a.slot); d.young_q.push_back((a.slot, c.mint));
            d.send(Msg::Create { mint: c.mint, slot: a.slot, creator: c.creator });
        }
        if x.trades.is_empty() { return; }
        let min_buy = w1::Params::V1.min_buy;
        for i in 0..x.trades.len() {
            let e = &x.trades[i];
            let Some(d) = self.wf1.as_mut() else { return };
            // the reference's filter: a trade event with no tokens / no SOL / no curve is not a trade
            if e.tok == 0 || e.sol == 0 || e.vsol == 0 || !d.young.contains_key(&e.mint) { continue; }
            let hot = e.buy && e.sol >= min_buy && d.listed.contains(&e.user);
            let tr = w1::Tr { slot: a.slot, idx: x.index as u32, mint: e.mint, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok };
            let hot = if hot {
                // a listed wallet's candidate buy (a few hundred a day): which of our kinds is on the token; the tx's account keys for ata_ok
                let other = self.wf1_other(&e.mint);
                let mut keys = a.tx.keys.clone();
                if let Some((w, r)) = &a.tx.loaded { keys.extend_from_slice(w); keys.extend_from_slice(r); }
                Some(Box::new(Hot { other, keys }))
            } else { None };
            // dip62: with the interlock our own trades reach the token's state but no paper tape (without it: dip61's lines below)
            let own = self.wf1l.is_some() && e.user == self.user;
            let Some(d) = self.wf1.as_mut() else { return };
            if own { d.fed += 1; d.send(Msg::Own(tr)); continue; }
            d.fed += 1; d.hot += hot.is_some() as u64;
            d.send(Msg::Trade { tr, hot });
        }
    }

    pub(super) fn wf1_tick(&mut self) { if self.wf1.is_some() { self.wf1_ctl_check(false); self.wf1_reload_check(); self.wf1l_tick(); } }

    /// dip62 LIST RELOAD (LOG and LIVE): every 10 s the preload file's modification time; when it changed the file is read and
    /// judged as at the start (the acceptance line: >= 60 wallets, >= 120 h of history, last slot within 30 min, built within 30 h)
    /// AND it must be NEWER than the list in use. Accepted: the list is swapped (the main loop's set at once, the wf1 thread's
    /// with the next message of its queue); the tokens' state, the papers under way and every position stay. Refused: the old list
    /// stays. One record (presend_live_wf1_reload) and one line either way. Nothing happens while the file does not change.
    pub(super) fn wf1_reload_check(&mut self) {
        let Some(d) = self.wf1.as_mut() else { return };
        // (a run that started without a usable list stays without WF1: no thread, no state)
        if !d.runs { return; }
        let Some((path, mt0, at)) = d.pre.clone() else { return };
        if at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(p) = d.pre.as_mut() { p.2 = Instant::now(); }
        if mt == mt0 || mt.is_none() { return; }
        if let Some(p) = d.pre.as_mut() { p.1 = mt; }
        let now = unix_now() + d.test_now_add;
        let l = load_preload_n(Some(&path), now, d.max_list);
        let t = arbx::feeds::clock::now_ns();
        let why = match &l.list {
            None => Some(l.json["err"].as_str().map(String::from).unwrap_or_else(|| l.json["why"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("; ")).unwrap_or_default())),
            Some(_) if !l.ok => Some(format!("not accepted: {}", l.json["why"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("; ")).unwrap_or_default())),
            Some(_) if l.built_unix <= d.built_unix => Some(format!("not newer than the list in use (built {} against {})", pkt(l.built_unix), pkt(d.built_unix))),
            Some(_) => None,
        };
        if let Some(why) = why {
            d.reload_refused += 1;
            let (n, bu) = (d.listed.len(), d.built_unix);
            self.rec(serde_json::json!({"ev": "presend_live_wf1_reload", "kind": "wf1", "ok": false, "err": why, "path": path, "file": l.json, "kept": {"wallets": n, "built_unix": bu}, "t": t}));
            self.line(format!("WF1 LIST RELOAD REFUSED ({why}): the list in use stays ({n} wallets, built {})", pkt(bu)));
            return;
        }
        let list: Vec<Pk> = l.list.unwrap_or_default().into_iter().take(d.max_list).collect();
        let set: FxHashSet<Pk> = list.iter().copied().collect();
        let (new, dropped) = (set.difference(&d.listed).count(), d.listed.difference(&set).count());
        let was = (d.listed.len(), d.built_unix);
        d.listed = set;
        d.built_unix = l.built_unix;
        d.loaded = l.json.clone();
        d.reloads += 1;
        let n = d.listed.len();
        d.send(Msg::List(list));
        if let Some(lv) = self.wf1l.as_mut() { lv.n_list = n; }
        let split = self.wf1l.as_ref().map(|lv| lv.split_json());
        self.rec(serde_json::json!({"ev": "presend_live_wf1_reload", "kind": "wf1", "ok": true, "wallets": n, "new": new, "dropped": dropped, "built_unix": l.built_unix, "built_pkt": l.built_pkt, "path": path, "file": l.json,
            "was": {"wallets": was.0, "built_unix": was.1}, "split": split, "t": t}));
        self.line(format!("WF1 LIST RELOADED | wallets on {n} | new {new} | dropped {dropped} | built {} (was {}) | the tokens' state, the papers under way and open positions are kept; a new wallet counts on tokens created from now on",
            pkt(l.built_unix), pkt(was.1)));
        // dip62: with the interlock the split's line again when wallets are not carried
        if let Some(lv) = self.wf1l.as_ref() { let (tr, c, nc) = lv.split(); if nc > 0 { self.line(format!("DIP62 WF1 LIVE SPLIT after the reload: {tr} tries per armed token-slot carry {c} wallets | NOT CARRIED: {nc} [WARNING]")); } }
    }

    pub(super) fn wf1_status(&self) -> String {
        let Some(d) = self.wf1.as_ref() else { return String::new() };
        if !d.runs { return " | WF1 NOT RUNNING (preload refused)".to_string(); }
        let s = match d.inline.as_ref() { Some(w) => Snap { cnt: w.core.cnt.clone(), tokens: w.core.tokens(), papers: w.core.papers_open(), armed_now: 0, recs: w.recs }, None => d.snap.lock().map(|s| s.clone()).unwrap_or_default() };
        let (c, p) = (&s.cnt, w1::Params::V1);
        format!(" | WF1 {} (paper only): list {} | tokens followed {} | armed token-slots {} (this slot {}; at once max {}, cap cut {} slots) | would-send {} tries = {:.4} SOL | listed buys {} -> triggers armed {} capped {} not armed {} (open pos {}) | band +15 in/below/above {}/{}/{} | paper +15: 0.35 SOL {} fills {:+.4} net {:+.4}, 0.5 SOL {} fills {:+.4} net {:+.4} | cov5 {} of {} | trades fed {} dropped {} | records {}",
            d.mode.s().to_uppercase(), d.listed.len(), s.tokens, c.armed_slots, s.armed_now, c.max_at_once, c.cap_cut_slots, c.tries, c.bill(&p) as f64 / 1e9, c.cands_listed, c.trig_armed, c.trig_capped, c.trig_unarmed, c.trig_open,
            c.band15[0], c.band15[1], c.band15[2], c.fills[w1::ROW15][0], c.sum[w1::ROW15][0] as f64 / 1e9, c.net(w1::ROW15, 0, &p) as f64 / 1e9, c.fills[w1::ROW15][1], c.sum[w1::ROW15][1] as f64 / 1e9,
            c.net(w1::ROW15, 1, &p) as f64 / 1e9, c.cov[1], c.trig_armed, d.fed, d.dropped, s.recs)
    }

    /// run_end's totals: the open papers closed, the last hour written (None without the flag)
    pub(super) fn wf1_finish(&mut self) -> Option<serde_json::Value> {
        let d = self.wf1.as_mut()?;
        let tot = match (d.tx.take(), d.inline.as_mut()) {
            (Some(tx), _) => {
                let (atx, arx) = crossbeam_channel::bounded(1);
                let _ = tx.send_timeout(Msg::Stop(atx), Duration::from_secs(3));
                arx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| serde_json::json!({"err": "the wf1 thread did not answer"}))
            }
            (None, Some(w)) if d.runs => { let (atx, arx) = crossbeam_channel::bounded(1); w.handle(Msg::Stop(atx)); arx.try_recv().unwrap_or_default() }
            _ => serde_json::Value::Null,
        };
        Some(serde_json::json!({"kind": "wf1", "cfg": d.cfg.json(), "mode": d.mode.s(), "runs": d.runs, "loaded": d.loaded, "listed": d.listed.len(), "fed": d.fed, "dropped": d.dropped, "listed_buys_seen": d.hot,
            "ctl_errors": d.ctl_errors, "totals": tot, "reloads": d.reloads, "reloads_refused": d.reload_refused, "built_unix": d.built_unix}))
    }
}
