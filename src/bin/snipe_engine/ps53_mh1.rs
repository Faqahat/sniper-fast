// =====================================================================================================================
// dip53 MH1: the Mayhem pre-send rule (src/mh1.rs = the rule, frozen Round 4; ops/strategies/mh1/WIRING.md) as a LOG-ONLY arm
// kind "mh1" (human name MH1). OFF unless --presend-live-mh1 on: then `mh1` is None, no hook does anything, every record, line
// and try is dip52b's.
//
//   --presend-live-mh1 on               the rule runs in LOG mode (nothing is ever sent: no Mayhem-capable send path exists)
//   --presend-live-mh1-preload PATH     the Mayhem books at the start (ops/strategies/mh1/mh1_preload.py); without it a token arms
//                                       only once the engine itself has seen 10 agent trades and 60 slots of it
// HOT KEY (the ledger control file): "mh1": "off" | "log". Absent = "log". "live" is REFUSED (the mode stays + a
// presend_live_ledger_mode {ok: false} record). The filter state carries "mh1" only with the flag given.
//
// OFF THE HOT PATH. The main loop does three things per executed pump tx: a slot compare, a set lookup of the trade's mint
// (Mayhem tokens only: created with the Mayhem flag, preloaded, or traded by the agent) and, for those (~22 trades/s), one
// try_send into a BOUNDED queue. The rule, its windows, the paper and every JSON record run on the thread "mh1" (the tests run it
// inline). A full queue DROPS the message and counts it ("dropped" in the hourly record): it never waits.
//
// RECORDS (run jsonl, written by the mh1 thread through the probe's writer):
//   presend_live_mh1_start   the configuration, the preload, the mode
//   presend_live_mh1         ONE PER WINDOW THAT CROSSED (end "cross" | "cross_nofill"; ~22,700/day): the rule's whole record (arming agent
//                            trade, armed slots, limit, the crossing trade, who bought behind it, the six paper rows with BOTH own-impact
//                            conventions `pnl` and `pnl_c`, tries at 3 / 5 per slot and their bills) plus what paper cannot give:
//                              "seen":   the crossing tx as OUR feeds saw it: t_exec (executed feed), t_first / feed_first (first sighting
//                                        before execution: shreds / entries), lead_ms, slot_phase_ms (ms into its slot at first sight),
//                                        b from the instruction when we had the tx, shred_check (predicted price / limit: < 1 = it will cross)
//                              "ag_seen": the same for the ARMING agent trade
//                              "budget": the tries/s the pre-send lanes had FREE (global cap - tries sent in the last second) when the
//                                        window's first armed slot began and at the cross, and the windows open then
//   presend_live_mh1_hour    counters per PKT hour for ALL windows (crossed or not: ~338,000/day would be 0.5 GB as records): windows by
//                            end, armed slots, would-be tries at 3 and 5 per slot and their bills, the paper rows' sums (pnl and pnl_c), and
//                            the SEND BUDGET: per slot, the ARMED windows against the free tries (served3 / served5 = window-slots the
//                            free capacity would have covered at 3 / 5 tries per slot), trades fed, messages dropped
// =====================================================================================================================
use super::*;
use arbx::mh1 as m1;

pub const KEY: &str = "mh1";
/// the queue to the mh1 thread (messages; ~22 trades/s + one clock per slot: minutes of backlog before a drop)
const QUEUE: usize = 16_384;
/// first sightings of agent txs kept (sig -> ...)
const SEEN_MAX: usize = 4_096;

#[derive(Clone, Debug, PartialEq)]
pub struct Mh1Cfg { pub on: bool, pub preload: Option<String> }
impl Mh1Cfg {
    pub fn off() -> Mh1Cfg { Mh1Cfg { on: false, preload: None } }
    /// `flags` = pslive's D53FLAGS (the names live there for the start-up flag check)
    pub fn from_argv(argv: &[String], flags: &[&str; 2]) -> Result<Mh1Cfg> {
        let has = |f: &str| argv.iter().skip(1).any(|x| x == f);
        let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
        let [f_on, f_pre] = *flags;
        for f in flags.iter() { if has(f) && arg(f).is_none_or(|v| v.starts_with("--")) { bail!("{f} needs a value"); } }
        let on = match arg(f_on).as_deref() { None | Some("off") => false, Some("on") => true, Some(x) => bail!("{f_on} {x}: on | off (log only: there is no live mode)") };
        if !on { if has(f_pre) { bail!("{f_pre} needs {f_on} on"); } return Ok(Mh1Cfg::off()); }
        Ok(Mh1Cfg { on, preload: arg(f_pre) })
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"preload": self.preload, "params": m1::Params::V1, "tag": m1::Params::V1.tag()}) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Log }
impl Mode { pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log" } } }

/// the control file's "mh1": Ok(None) absent, Ok(Some(mode)), Err(why) ("live" is refused here)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Option<Mode>, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    match o.get(KEY) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(x) => match x.as_str() {
            Some("off") => Ok(Some(Mode::Off)),
            Some("log") => Ok(Some(Mode::Log)),
            Some("live") => Err("live refused: MH1 is log-only in this build (no Mayhem-capable buy / sell path)".into()),
            _ => Err(format!("\"{KEY}\": {x} (off | log)")),
        },
    }
}

/// what the engine's own feeds saw of one agent trade
#[derive(Clone, Copy, Debug, Default)]
pub struct AgMeta { pub t_exec: u64, pub t_first: Option<u64>, pub feed_first: u16, pub phase_ms: f32, pub b_ix: Option<u16>, pub free: f32 }

pub enum Msg {
    Clock { slot: u64, free: f32 },
    Create { mint: Pk, slot: u64 },
    Trade { tr: m1::Tr, meta: Option<AgMeta> },
    Stop(crossbeam_channel::Sender<serde_json::Value>),
}

#[derive(Default, Clone)]
struct Hour {
    key: String, windows: u64, ends: std::collections::BTreeMap<&'static str, u64>, armed_slots: u64, tries: [u64; 2], bill: [[f64; 2]; 2],
    row_n: [u64; m1::NR], pnl: [f64; m1::NR], pnl_c: [f64; m1::NR],
    /// dip64 paper v2: the wallet-true rows' fills and sums (m1::ROWS_W)
    row_w_n: [u64; m1::NR], pnl_w: [f64; m1::NR],
    slots: u64, free_sum: f64, win_slots: u64, served: [u64; 2], trades: u64, agent: u64, crosses_seen_first: u64, lead_ms_sum: f64,
}

/// THE WORK (the mh1 thread; inline in the tests): the rule, the per-window records, the hourly counters
pub struct Work {
    pub core: m1::Core,
    out: crossbeam_channel::Sender<Out>,
    /// per mint: its newest agent trades as our feeds saw them (slot, idx, meta, the shred check before execution)
    metas: FxHashMap<Pk, VecDeque<(u64, u32, AgMeta, Option<f64>)>>,
    /// the free send budget per recent slot
    free: VecDeque<(u64, f32, u32)>,
    hour: Hour, tot: Hour,
    slot_s: f64,
    pub recs: u64,
    /// dip55 (None without the live interlock: nothing is sent): the main loop's plans (while live) and every window's paper record
    pub up: Option<(Arc<ps55_mh1::Mh1Sh>, crossbeam_channel::Sender<ps55_mh1::Up>)>,
}

fn pkt_hour(ns: u64) -> String {
    let s = ns / 1_000_000_000 + 5 * 3600;
    let (d, h) = (s / 86_400, (s % 86_400) / 3600);
    // civil date from days since the epoch (Howard Hinnant's algorithm)
    let z = d as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, mon) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let _ = era;
    format!("{mon:02}-{day:02} {h:02}")
}

impl Work {
    pub fn new(core: m1::Core, out: crossbeam_channel::Sender<Out>) -> Work {
        Work { core, out, metas: FxHashMap::default(), free: VecDeque::new(), hour: Hour::default(), tot: Hour::default(),
            slot_s: arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) as f64 / 1e6, recs: 0, up: None }
    }
    fn free_at(&self, slot: u64) -> Option<(f32, u32)> { self.free.iter().rev().find(|x| x.0 <= slot).map(|x| (x.1, x.2)) }

    pub fn handle(&mut self, m: Msg) -> bool {
        match m {
            Msg::Clock { slot, free } => {
                self.core.clock(slot);
                // the windows in an armed slot now: the ones a pre-send would send tries for in this slot
                let open = self.core.armed_windows() as u32;
                self.free.push_back((slot, free, open));
                while self.free.len() > 512 { self.free.pop_front(); }
                // the send budget of this slot: the free tries of one slot against 3 / 5 tries for every open window
                let cap = (free as f64 * self.slot_s).max(0.0);
                for h in [&mut self.hour, &mut self.tot] {
                    h.slots += 1; h.free_sum += free as f64; h.win_slots += open as u64;
                    for (i, k) in self.core.p.tries.iter().enumerate() { h.served[i] += ((cap / (*k).max(1) as f64).floor() as u64).min(open as u64); }
                }
                self.flush();
            }
            Msg::Create { mint, slot } => {
                self.core.books.entry(mint).or_insert(m1::Book { res: m1::Res { v: m1::S_FRESH, k: 1.073e15, r: 0.0 }, r_known: true, first_slot: slot, last_slot: slot, agn: 0, last_ag_slot: 0 });
            }
            Msg::Trade { tr, meta } => {
                for h in [&mut self.hour, &mut self.tot] { h.trades += 1; h.agent += meta.is_some() as u64; }
                if let Some(mt) = meta {
                    // the instruction's b against the armed window BEFORE the trade moves the book (what a live arm would have known)
                    let chk = mt.b_ix.and_then(|b| self.core.shred_check(&tr.mint, !tr.buy, b)).map(|x| x.0);
                    let q = self.metas.entry(tr.mint).or_default();
                    q.push_back((tr.slot, tr.idx, mt, chk));
                    // a window lives up to its timer (23 slots) past its cross: its arming and crossing trades must still be here at its end
                    while q.len() > 32 { q.pop_front(); }
                    if self.metas.len() > 20_000 { let books = &self.core.books; self.metas.retain(|k, _| books.contains_key(k)); }
                }
                self.core.trade(&tr);
                // dip55: while live, the window this agent trade opened goes to the main loop as a plan (nothing without the interlock)
                if let (true, Some((sh, tx))) = (tr.agent, &self.up) {
                    if sh.live.load(Ordering::Relaxed) {
                        if let Some((lo, hi, res)) = self.core.window_of(&tr.mint, tr.slot, tr.idx) {
                            let _ = tx.send(ps55_mh1::Up::Plan(ps55_mh1::Plan { mint: tr.mint, ag_slot: tr.slot, ag_idx: tr.idx, ag_buy: tr.buy, lo, hi, v: res.v, k: res.k }));
                        }
                    }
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

    fn meta_json(&self, mint: &Pk, slot: u64, idx: u32) -> Option<serde_json::Value> {
        let (_, _, m, chk) = self.metas.get(mint)?.iter().find(|x| x.0 == slot && x.1 == idx)?;
        Some(serde_json::json!({"t_exec": m.t_exec, "t_first": m.t_first, "feed_first": m.t_first.map(|_| m.feed_first), "lead_ms": m.t_first.map(|t| (m.t_exec as i64 - t as i64) as f64 / 1e6),
            "slot_phase_ms": m.phase_ms, "b_ix": m.b_ix, "shred_check": chk, "free": m.free}))
    }

    /// the finished windows: counters for all, a record for those that crossed
    fn flush(&mut self) {
        if self.core.out.is_empty() { return; }
        let now = arbx::feeds::clock::now_ns();
        let hk = pkt_hour(now);
        if self.hour.key != hk { if !self.hour.key.is_empty() { self.hour_rec(); } self.hour = Hour { key: hk, ..Default::default() }; }
        for r in self.core.take() {
            let crossed = r.end == "cross" || r.end == "cross_nofill";
            let seen = if crossed { self.meta_json(&r.mint, r.x_slot, r.x_idx) } else { None };
            for h in [&mut self.hour, &mut self.tot] {
                h.windows += 1; *h.ends.entry(r.end).or_default() += 1; h.armed_slots += r.armed_slots as u64;
                for i in 0..2 { h.tries[i] += r.tries[i] as u64; for f in 0..2 { h.bill[f][i] += r.try_bill[f][i]; } }
                for (j, row) in r.rows.iter().enumerate() { if row.fill { h.row_n[j] += 1; h.pnl[j] += row.pnl; h.pnl_c[j] += row.pnl_c; } }
                for (j, row) in r.rows_w.iter().enumerate() { if row.fill { h.row_w_n[j] += 1; h.pnl_w[j] += row.pnl_w; } }
                if let Some(l) = seen.as_ref().and_then(|s| s["lead_ms"].as_f64()) { h.crosses_seen_first += 1; h.lead_ms_sum += l; }
            }
            // dip55: the paper record to the main loop (it keeps those of its live windows; nothing without the interlock)
            if let Some((_, tx)) = &self.up { let _ = tx.send(ps55_mh1::Up::Paper(Box::new(r.clone()))); }
            if !crossed { continue; }
            let Ok(mut j) = serde_json::to_value(&r) else { continue };
            j["ev"] = "presend_live_mh1".into();
            j["t"] = now.into();
            // dip64: the window's id shared by the paper and the live records ("<arming slot>:<its index>:<mint>")
            j["wkey"] = ps55_mh1::wkey(&r.mint, r.ag_slot, r.ag_idx).into();
            if let Some(s) = seen { j["seen"] = s; }
            if let Some(s) = self.meta_json(&r.mint, r.ag_slot, r.ag_idx) { j["ag_seen"] = s; }
            let (fa, fx) = (self.free_at(r.arm_slot), self.free_at(r.x_slot));
            j["budget"] = serde_json::json!({"arm_free": fa.map(|x| x.0), "arm_armed": fa.map(|x| x.1), "cross_free": fx.map(|x| x.0), "cross_armed": fx.map(|x| x.1),
                "need": [self.core.p.tries[0] as f64 / self.slot_s, self.core.p.tries[1] as f64 / self.slot_s]});
            self.recs += 1;
            let _ = self.out.send(Out::Rec(j));
        }
    }

    fn hour_json(&self, h: &Hour) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = m1::ROWS.iter().enumerate().map(|(j, r)| serde_json::json!({"row": r, "fills": h.row_n[j], "pnl": h.pnl[j], "pnl_c": h.pnl_c[j]})).collect();
        serde_json::json!({"windows": h.windows, "ends": h.ends, "armed_slots": h.armed_slots, "tries": h.tries, "try_bill": h.bill, "try_fee": self.core.p.fail_fee, "tries_per_slot": self.core.p.tries,
            "rows": rows, "size": self.core.p.size,
            "rows_w": m1::ROWS_W.iter().enumerate().map(|(j, r)| serde_json::json!({"row": r, "fills": h.row_w_n[j], "pnl_w": h.pnl_w[j]})).collect::<Vec<_>>(), "trip_real": self.core.p.trip_real,
            "budget": {"slots": h.slots, "free_avg": if h.slots > 0 { h.free_sum / h.slots as f64 } else { 0.0 }, "window_slots": h.win_slots, "served": h.served,
                "served_share": [if h.win_slots > 0 { h.served[0] as f64 / h.win_slots as f64 } else { 0.0 }, if h.win_slots > 0 { h.served[1] as f64 / h.win_slots as f64 } else { 0.0 }]},
            "trades": h.trades, "agent_trades": h.agent, "crosses_seen_before_exec": h.crosses_seen_first,
            "lead_ms_avg": if h.crosses_seen_first > 0 { Some(h.lead_ms_sum / h.crosses_seen_first as f64) } else { None }})
    }
    fn hour_rec(&mut self) {
        if self.hour.key.is_empty() || (self.hour.windows == 0 && self.hour.slots == 0) { return; }
        let mut j = self.hour_json(&self.hour);
        j["ev"] = "presend_live_mh1_hour".into(); j["kind"] = "mh1".into(); j["hour_pkt"] = self.hour.key.clone().into(); j["t"] = arbx::feeds::clock::now_ns().into();
        j["books"] = self.core.books.len().into(); j["open_windows"] = self.core.open_windows().into();
        let _ = self.out.send(Out::Rec(j));
    }
    pub fn totals(&self) -> serde_json::Value {
        let mut j = self.hour_json(&self.tot);
        j["books"] = self.core.books.len().into(); j["records"] = self.recs.into();
        j
    }
}

/// the probe's MH1 state (the main loop's side)
pub struct Mh1 {
    pub cfg: Mh1Cfg,
    pub mode: Mode,
    /// the Mayhem tokens (created with the flag, preloaded, traded by the agent): only their trades are fed
    mints: FxHashSet<Pk>,
    agent_user: Pk, agent_signer: Pk, program: Pk,
    tx: Option<crossbeam_channel::Sender<Msg>>,
    /// the tests' inline worker (no thread)
    pub inline: Option<Work>,
    /// agent txs first seen before execution: sig -> (t_rx, feed, phase ms, b)
    seen: FxHashMap<[u8; 64], (u64, u16, f32, Option<u16>)>, seen_q: VecDeque<[u8; 64]>,
    /// the slot clock: the executed feed's slot; any feed's newest slot and when it was first seen (the slot phase)
    clock: u64, slot_first: (u64, u64),
    /// tries sent, sampled per tick: (mono ns, total): the free send budget
    sent: VecDeque<(u64, u64)>, last_free: f32,
    pub fed: u64, pub dropped: u64, pub shreds: u64,
    ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    ctl_errors: u64,
    loaded: serde_json::Value,
    /// dip55 MH1 LIVE (None without --presend-live-mh1-live-allow on: nothing of it runs)
    pub lv: Option<ps55_mh1::Live>,
}

impl Mh1 {
    pub fn open(cfg: &Mh1Cfg, out: &crossbeam_channel::Sender<Out>, thread: bool) -> Mh1 { Mh1::open55(cfg, &ps55_mh1::LiveCfg::off(), out, thread) }
    /// dip55: `open` with the live configuration (off = dip53's open exactly: the rule's V1, no plan channel)
    pub fn open55(cfg: &Mh1Cfg, lcfg: &ps55_mh1::LiveCfg, out: &crossbeam_channel::Sender<Out>, thread: bool) -> Mh1 {
        let mut core = m1::Core::new(lcfg.params());
        let loaded = match &cfg.preload {
            None => serde_json::json!({"preload": null}),
            Some(p) => match std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|t| m1::preload_json(&mut core, &t)) {
                Ok((n, slot)) => serde_json::json!({"preload": p, "ok": true, "books": n, "slot": slot}),
                Err(e) => { eprintln!("DIP53 MH1: preload NOT loaded ({e}): the books start empty"); serde_json::json!({"preload": p, "ok": false, "err": e}) }
            },
        };
        let mints: FxHashSet<Pk> = core.books.keys().copied().collect();
        let mut work = Work::new(core, out.clone());
        let lv = lcfg.allow.then(|| { let (l, utx) = ps55_mh1::Live::new(lcfg); work.up = Some((l.sh.clone(), utx)); l });
        let (tx, inline) = if thread {
            let (tx, rx) = crossbeam_channel::bounded::<Msg>(QUEUE);
            let mut w = work;
            std::thread::Builder::new().name("mh1".into()).spawn(move || { while let Ok(m) = rx.recv() { if !w.handle(m) { break; } } }).expect("mh1 thread");
            (Some(tx), None)
        } else { (None, Some(work)) };
        let k = |s: &str| m1::pk(s).expect("a constant key");
        Mh1 { cfg: cfg.clone(), mode: Mode::Log, mints, agent_user: k(m1::AGENT_USER), agent_signer: k(m1::AGENT_SIGNER), program: k(m1::MAYHEM_PROGRAM), tx, inline,
            seen: FxHashMap::default(), seen_q: VecDeque::new(), clock: 0, slot_first: (0, 0), sent: VecDeque::new(), last_free: 0.0, fed: 0, dropped: 0, shreds: 0, ctl: None, ctl_errors: 0, loaded, lv }
    }
    /// dip55: the agent's signer; is `mint` a Mayhem token the thread is fed
    pub(super) fn agent_signer(&self) -> Pk { self.agent_signer }
    pub(super) fn is_mayhem(&self, mint: &Pk) -> bool { self.mints.contains(mint) }
    /// tests: a queue of `cap` messages that nothing drains (the drop-and-count path)
    #[cfg(test)]
    pub fn test_stuck_queue(&mut self, cap: usize) -> crossbeam_channel::Receiver<Msg> {
        let (tx, rx) = crossbeam_channel::bounded::<Msg>(cap);
        self.tx = Some(tx); self.inline = None;
        rx
    }
    /// tests: a token known to be a Mayhem one before its first trade (as the preload's tokens are)
    #[cfg(test)]
    pub fn test_mark(&mut self, mint: Pk) { self.mints.insert(mint); }
    pub fn tokens(&self) -> usize { self.mints.len() }
    #[inline]
    fn send(&mut self, m: Msg) {
        match (&self.tx, self.inline.as_mut()) {
            (Some(tx), _) => { if tx.try_send(m).is_err() { self.dropped += 1; } }
            (None, Some(w)) => { w.handle(m); }
            _ => {}
        }
    }
    /// tries/s the pre-send lanes have free now: the global cap minus the tries sent in the last second
    fn free(&mut self, now: u64, sent_total: u64, cap: u64) -> f32 {
        self.sent.push_back((now, sent_total));
        while self.sent.len() > 2 && self.sent[1].0 + 1_000_000_000 <= now { self.sent.pop_front(); }
        let (t0, s0) = self.sent[0];
        let dt = (now.saturating_sub(t0)) as f64 / 1e9;
        let rate = if dt >= 0.2 { (sent_total.saturating_sub(s0)) as f64 / dt.max(1.0) } else { 0.0 };
        (cap as f64 - rate).max(0.0) as f32
    }
}

impl PsLive {
    /// the start record and line, the mode from the control file (nothing without the flag)
    pub(super) fn mh1_start(&mut self) {
        let Some(d) = self.mh1.as_mut() else { return };
        d.ctl = self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now()));
        let r = serde_json::json!({"ev": "presend_live_mh1_start", "kind": "mh1", "cfg": d.cfg.json(), "mode": d.mode.s(), "loaded": d.loaded, "books": d.mints.len(), "queue": QUEUE,
            "global_cap": self.cfg.max_per_sec, "t": arbx::feeds::clock::now_ns()});
        let l = format!("DIP53 MH1 (Mayhem pre-send, frozen Round 4 rule, LOG ONLY: nothing is sent): arm {}..{} slots after an agent trade, limit {:.2}x the slot-start price, paper size {} SOL, TP {}x / {} slots | {} Mayhem books preloaded ({}) | own thread, queue {QUEUE}, drop-and-count | control key \"{KEY}\": off | log (live refused)",
            m1::Params::V1.lo, m1::Params::V1.hi, m1::Params::V1.limit, m1::Params::V1.size, m1::Params::V1.tp, m1::Params::V1.timer, d.mints.len(), d.cfg.preload.as_deref().unwrap_or("no preload"));
        self.rec(r);
        self.line(l);
        // dip55: the live part's record and line (nothing without the interlock)
        self.mh1_live_start();
        self.mh1_ctl_check(true);
    }

    pub(super) fn mh1_ctl_check(&mut self, force: bool) {
        let Some(d) = self.mh1.as_mut() else { return };
        let Some((path, mt0, at)) = d.ctl.clone() else { return };
        if !force && at.elapsed() < Duration::from_secs(10) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = d.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = d.ctl.as_mut() { c.1 = mt; }
        // dip55: with the live interlock the keys are ps55's (the mode off | log | live, the sizes / caps / budgets)
        if let Some(l) = d.lv.as_ref() {
            let (cap, gcap) = (l.cfg.cap, l.cfg.gcap);
            let bytes = std::fs::read(&path);
            // dip64: the Mayhem arms' reserve guard ("mh_reserve_min"; an unreadable file changes nothing)
            match &bytes { Ok(b) => self.mh1_reserve_ctl(ps55_mh1::reserve_parse(b), &path), Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.mh1_reserve_ctl(ps55_mh1::Kv::Absent, &path), Err(_) => {} }
            let got = match bytes { Ok(b) => ps55_mh1::ctl_parse(&b, cap, gcap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ps55_mh1::ctl_parse(b"{}", cap, gcap), Err(e) => Err(e.to_string()) };
            return self.mh1_ctl55(got, &path, force);
        }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.to_string()) };
        self.mh1_ctl_apply(got, &path);
    }

    /// apply a parsed control value (the tests call it directly)
    pub(super) fn mh1_ctl_apply(&mut self, got: std::result::Result<Option<Mode>, String>, path: &str) {
        let Some(d) = self.mh1.as_mut() else { return };
        let was = d.mode;
        match got.map(|m| m.unwrap_or(Mode::Log)) {
            Err(e) => {
                d.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": KEY, "err": e, "kept": was.s(), "path": path, "dip53": true, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip53: \"{KEY}\" REFUSED ({e}): stays {}", was.s()));
            }
            Ok(m) if m == was => {}
            Ok(m) => {
                d.mode = m;
                self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip53": {KEY: m.s()}, "was": {"dip53": {KEY: was.s()}}, "path": path, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  PRESEND LIVE LEDGER MODES dip53: {KEY} {} -> {} ({path})", was.s(), m.s()));
            }
        }
    }

    /// EVERY arrival of every feed (on_arrival's first lines): the slot's first sighting; an agent tx seen before execution
    #[inline]
    pub(super) fn mh1_arrival(&mut self, a: &arbx::feeds::Arrival) {
        let Some(d) = self.mh1.as_mut() else { return };
        if d.mode == Mode::Off { return; }
        if a.slot > d.slot_first.0 { d.slot_first = (a.slot, a.t_rx); }
        if a.executed == Some(true) || a.tx.keys.first() != Some(&d.agent_signer) { return; }
        if d.seen.contains_key(&a.tx.sig) { return; }
        d.shreds += 1;
        // the Mayhem instruction's b (the third instruction of the agent's tx; any instruction of the program is taken)
        let ag = a.tx.ixs.iter().filter(|ix| a.tx.keys.get(ix.program as usize) == Some(&d.program)).find_map(|ix| {
            let accs: Vec<Pk> = ix.accounts.iter().filter_map(|i| a.tx.keys.get(*i as usize).copied()).collect();
            m1::parse_agent_ix(&ix.data, &accs)
        });
        let b = ag.map(|x| x.b);
        let phase = if d.slot_first.0 == a.slot { (a.t_rx.saturating_sub(d.slot_first.1)) as f32 / 1e6 } else { 0.0 };
        d.seen.insert(a.tx.sig, (a.t_rx, a.feed, phase, b));
        d.seen_q.push_back(a.tx.sig);
        while d.seen_q.len() > SEEN_MAX { if let Some(k) = d.seen_q.pop_front() { d.seen.remove(&k); } }
        // dip55: stop-on-shred for an armed live window (nothing without the interlock)
        if let (Some(x), true) = (ag, d.lv.is_some()) { self.mh1_shred(a.slot, &x); }
    }

    /// ONE EXECUTED TX (on_exec): the slot clock with the free send budget, a Mayhem create, the Mayhem tokens' trades: queued for the
    /// mh1 thread (never a wait)
    #[inline]
    pub(super) fn mh1_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, reactive_open: &dyn Fn(&Pk) -> bool) {
        self.mh1_feed(a, x);
        // dip55: the live windows (nothing without the interlock)
        if self.mh1_lv() { self.mh1_live_exec(a, x, reactive_open); }
    }

    #[inline]
    fn mh1_feed(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        let cap = self.cfg.max_per_sec;
        let sent = self.sh.sent.load(Ordering::Relaxed) + self.sh.p46.sent.load(Ordering::Relaxed) + self.mh1_sent();
        let Some(d) = self.mh1.as_mut() else { return };
        if d.mode == Mode::Off || !x.ok { return; }
        if a.slot > d.clock {
            d.clock = a.slot;
            if a.slot > d.slot_first.0 { d.slot_first = (a.slot, a.t_rx); }
            let free = d.free(arbx::fast::mono_ns(), sent, cap);
            d.last_free = free;
            d.send(Msg::Clock { slot: a.slot, free });
        }
        if x.mayhem { for c in &x.creates { if d.mints.insert(c.mint) { d.send(Msg::Create { mint: c.mint, slot: a.slot }); } } }
        if x.trades.is_empty() { return; }
        let by_agent = a.tx.keys.first() == Some(&d.agent_signer);
        for e in x.trades.iter().filter(|e| e.tok != 0) {
            let agent = by_agent || e.user == d.agent_user;
            if !agent && !d.mints.contains(&e.mint) { continue; }
            if agent { d.mints.insert(e.mint); }
            let meta = agent.then(|| {
                let s = d.seen.remove(&a.tx.sig);
                let phase = if d.slot_first.0 == a.slot { (a.t_rx.saturating_sub(d.slot_first.1)) as f32 / 1e6 } else { 0.0 };
                AgMeta { t_exec: a.t_rx, t_first: s.map(|x| x.0), feed_first: s.map_or(0, |x| x.1), phase_ms: s.map_or(phase, |x| x.2), b_ix: s.and_then(|x| x.3), free: d.last_free }
            });
            let tr = m1::Tr { slot: a.slot, idx: x.index as u32, mint: e.mint, user: e.user, agent, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, rsol: None, b: meta.and_then(|m| m.b_ix) };
            d.fed += 1;
            d.send(Msg::Trade { tr, meta });
        }
    }

    pub(super) fn mh1_tick(&mut self) { if self.mh1.is_some() { self.mh1_ctl_check(false); self.mh1_live_tick(); } }

    pub(super) fn mh1_status(&self) -> String {
        let Some(d) = self.mh1.as_ref() else { return String::new() };
        format!(" | MH1 {} (paper only): Mayhem tokens {} | trades fed {} dropped {} | agent txs seen before execution {}{}", d.mode.s().to_uppercase(), d.mints.len(), d.fed, d.dropped, d.shreds,
            d.inline.as_ref().map(|w| format!(" | windows {} records {}", w.core.n_windows, w.recs)).unwrap_or_default()) + &self.mh1_live_status()
    }

    /// run_end's totals: the open windows closed, the last hour written (None without the flag)
    pub(super) fn mh1_finish(&mut self) -> Option<serde_json::Value> {
        // dip55: the live totals first (the open stories' comparison records; None without the interlock)
        let live = self.mh1_live_finish();
        let d = self.mh1.as_mut()?;
        let tot = match (d.tx.take(), d.inline.as_mut()) {
            (Some(tx), _) => {
                let (atx, arx) = crossbeam_channel::bounded(1);
                // the stop must not be dropped: wait for room (the run is over)
                let _ = tx.send_timeout(Msg::Stop(atx), Duration::from_secs(3));
                arx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| serde_json::json!({"err": "the mh1 thread did not answer"}))
            }
            (None, Some(w)) => { let (atx, arx) = crossbeam_channel::bounded(1); w.handle(Msg::Stop(atx)); arx.try_recv().unwrap_or_default() }
            _ => serde_json::Value::Null,
        };
        let mut j = serde_json::json!({"cfg": d.cfg.json(), "mode": d.mode.s(), "mayhem_tokens": d.mints.len(), "fed": d.fed, "dropped": d.dropped, "agent_txs_seen_before_exec": d.shreds,
            "ctl_errors": d.ctl_errors, "totals": tot});
        if let Some(l) = live { j["live"] = l; }
        Some(j)
    }
}
