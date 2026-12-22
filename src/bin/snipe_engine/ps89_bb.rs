// =====================================================================================================================
// dip89 BUNDLEBAIT (owner pre-approved 22 Dec 2026): the bait-dump filters of the RE-ARM arm (T2 untouched). The pure rule code is
// src/bundlebait.rs (the parity replay src/bin/bundlebait_replay.rs runs the same code). Study: ~/sniper-studies/sniper-baitfilter-1222
// (rule A = its "J", rule B = its "M4E"); ~/sniper-handoff/dip89/BUILD.md.
//
// HOT KEYS of the ledger control file (--presend-live-ledger-control; its own reader, every ~10 s on the file's mtime). BOTH MODE KEYS
// ABSENT OR "off" = dip88 byte for byte: nothing of it runs (no state, no record, no line, no filter-state part, no status part).
// A bad value: the old value stays + presend_live_ledger_mode {ok: false, key, err, dip89: true} + "PRESEND LIVE LEDGER MODES dip89:
// "<key>" REFUSED (<why>): the old value stays". A change: presend_live_ledger_mode {ok: true, dip89: {..new}, was: {dip89: {..old}}} +
// one line "PRESEND LIVE LEDGER MODES dip89: <key> <old> -> <new>, ... (<path>) | <meaning>".
//   "bundlebait": "off" | "log" | "live"        RULE A (the launch run). absent = off.
//   "bundlebait_b": "off" | "log" | "live"      RULE B (the create-slot seller + a small armed holder). absent = off.
//   "bundlebait_b_pct": 1.0..50.0               rule B's holder line, % of supply; absent 8.0
//        log:  the state is kept (every followed mint from its create: its create-slot trades; bounded) and every re-arm ARM record
//              gets "bundlebait" {a: {would_skip, cov, run_n, same, seller_in, holder_in, mode}, b: {would_skip, cov, seller_cs,
//              seller_own, holder_pct, thr, mode}} (only the part whose key is on); the window's FILL record carries the same object.
//              Nothing is skipped.
//        live: log + a re-arm window whose verdict says skip is NOT armed: presend_live_skip {kind: rearm, why: "rearm_bundlebait"
//              (rule A) / "rearm_bundlebait_b" (rule B), bundlebait, nohist, fleetra, holders, r5, ..} + the line "PRESEND LIVE REARM
//              BUNDLEBAIT SKIP <mint> | ..."; no try is sent for that window (exactly rule C's live path). Not covered (cov false) = armed.
//        A "live" in the file at the run's FIRST read is HELD at log until the key reads something else (write "log", then "live");
//        each mode key has its own hold.
// WHERE IN THE RE-ARM ARM (psrearm.rs rearm_arm, before the window gets an id): after the fresh_holders skip and after FLEETSHIELD
// (rule A of dip65: its verdict and its live skip), BEFORE FRESHWHALE (rule C, rearm_nohist); rule A before rule B. With BUNDLEBAIT and
// FRESHWHALE both live, a window both would skip is a BUNDLEBAIT skip (the more precise rule gets the attribution).
// SCORING BESIDE THE OTHER FILTERS: the skip records of the filters that take the same candidates (fresh_holders, rearm_fleet_fp,
// rearm_nohist = FRESHWHALE) carry the same "bundlebait" object while a key is log / live, so the rules can be scored on the windows
// those filters skip. A BUNDLEBAIT skip record carries "nohist" {would_skip, name, mode} (rule C's verdict from r5) and, with rule A of
// dip65 on, "fleetra".
// THE STATE IS ITS OWN (src/bundlebait.rs): it does not need "rearm_fleetra" (FLEETSHIELD's per-wallet first buys) or "toolmark" on.
// A mint created before a BUNDLEBAIT key was on (or while both were off) has no state: "cov": false (never a skip).
// =====================================================================================================================
use super::*;
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use arbx::bundlebait as bb;

pub const K_A: &str = "bundlebait";
pub const K_B: &str = "bundlebait_b";
pub const K_PCT: &str = "bundlebait_b_pct";
pub const KEYS: [&str; 3] = [K_A, K_B, K_PCT];
/// the live skips' reasons
pub const WHY_A: &str = "rearm_bundlebait";
pub const WHY_B: &str = "rearm_bundlebait_b";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
/// arm verdicts kept for the windows' fills
const WV_MAX: usize = 8_192;
/// the other filters decided at the re-arm arm (fresh_holders and FLEETSHIELD before BUNDLEBAIT, FRESHWHALE after it): their skip
/// records carry its verdicts (the counters' order)
pub const ON_SKIPS: [&str; 3] = ["fresh_holders", super::ps65_rg::WHY_A, super::ps65_rg::WHY_C];

/// the control file's dip89 keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub a: Kv<Mode>, pub b: Kv<Mode>, pub pct: Kv<f64>, pub errs: Vec<(&'static str, String)>, pub any: bool }
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let get = |k: &str| o.get(k).filter(|x| !x.is_null());
    let mut errs: Vec<(&'static str, String)> = Vec::new();
    let mut mode = |k: &'static str| match get(k) {
        None => Kv::Absent,
        Some(x) => match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { errs.push((k, format!("\"{k}\": {x} (off | log | live)"))); Kv::Bad } },
    };
    let (a, b) = (mode(K_A), mode(K_B));
    let pct = match get(K_PCT) {
        None => Kv::Absent,
        Some(x) => match x.as_f64().filter(|p| p.is_finite() && (bb::B_PCT_MIN..=bb::B_PCT_MAX).contains(p)) {
            Some(p) => Kv::Val(p),
            None => { errs.push((K_PCT, format!("\"{K_PCT}\": {x} (a number {:.1}..{:.1}: % of supply)", bb::B_PCT_MIN, bb::B_PCT_MAX))); Kv::Bad }
        },
    };
    let any = KEYS.iter().any(|k| get(k).is_some());
    Ok(Ctl { a, b, pct, errs, any })
}

/// one rule's counters: arm decisions judged (every window that reached BUNDLEBAIT's place in the arm), their would-skips, skipped live,
/// not covered
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rule89 { pub arms: u64, pub would: u64, pub skipped: u64, pub uncov: u64 }
/// the counters (status line, run_end)
#[derive(Clone, Debug, Default)]
pub struct Cnt89 {
    pub a: Rule89, pub b: Rule89,
    /// the verdicts written on the other filters' skip records, in ON_SKIPS' order: (records, rule A would skip, rule B would skip)
    pub on_skips: [(u64, u64, u64); 3],
}

/// the two verdicts of one arm decision (None: that rule's key is off)
#[derive(Clone, Debug, PartialEq)]
pub struct V89 { pub a: Option<bb::VerdictA>, pub b: Option<bb::VerdictB> }

/// BUNDLEBAIT's state (PsLive's; nothing happens until a mode key reads log / live)
pub struct Bb89 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool,
    pub a: Mode, pub b: Mode, pub pct: f64,
    /// each mode key's HOLD (a "live" at the run's first read)
    pub held_a: bool, pub held_b: bool,
    pub core: bb::Core, pub since: Option<u64>, swept: u64,
    pub wv: FxHashMap<u64, serde_json::Value>, wq: VecDeque<u64>,
    pub n: Cnt89,
    pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Default for Bb89 {
    fn default() -> Bb89 {
        Bb89 { ctl: None, used: false, first_done: false, a: Mode::Off, b: Mode::Off, pct: bb::B_PCT_DEF, held_a: false, held_b: false, core: bb::Core::default(), since: None, swept: 0,
            wv: FxHashMap::default(), wq: VecDeque::new(), n: Cnt89::default(), ctl_changes: 0, ctl_errors: 0 }
    }
}

impl Bb89 {
    pub fn new(ctl: Option<String>) -> Bb89 { Bb89 { ctl: ctl.map(|p| (p, None, Instant::now())), ..Default::default() } }
    /// a rule is log / live: the state is kept
    #[inline]
    pub fn on(&self) -> bool { self.a != Mode::Off || self.b != Mode::Off }
    /// every key's value in force (the change records' order)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> { vec![(K_A, self.a.s().into()), (K_B, self.b.s().into()), (K_PCT, self.pct.into())] }

    /// the control file's dip89 keys (`got`: ctl_parse of the file; a missing file = "{}") -> (record, line) pairs
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<(serde_json::Value, String)> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        // nothing of it exists until a mode key reads log / live (or a value is refused): "off" values write nothing
        let live_or_log = |k: &Kv<Mode>| matches!(k, Kv::Val(Mode::Log) | Kv::Val(Mode::Live));
        if c.any && (live_or_log(&c.a) || live_or_log(&c.b) || !c.errs.is_empty()) { self.used = true; }
        if !self.used { return out; }
        let now = arbx::feeds::clock::now_ns();
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip89": true, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip89: \"{k}\" REFUSED ({e}): the old value stays")));
        }
        let was = self.state();
        let was_on = self.on();
        // each mode key: absent = off, a bad value keeps the old one. THE HOLD: a "live" at the run's first read stays at log until the
        // key reads something else (absent / off / log releases it; a bad value does not)
        let mut step = |key: &'static str, kv: Kv<Mode>, cur: Mode, held: &mut bool| -> Mode {
            let mut m = match kv { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => cur };
            match kv {
                Kv::Val(Mode::Live) => { if first { *held = true; } if *held { m = Mode::Log; } }
                Kv::Bad => {}
                _ => *held = false,
            }
            if first && kv == Kv::Val(Mode::Live) {
                out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": key, "err": "held", "kept": "log", "path": path, "dip89": true, "t": now}),
                    format!("  PRESEND LIVE LEDGER MODES dip89: \"{key}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")")));
            }
            m
        };
        let (mut ha, mut hb) = (self.held_a, self.held_b);
        self.a = step(K_A, c.a, self.a, &mut ha);
        self.b = step(K_B, c.b, self.b, &mut hb);
        (self.held_a, self.held_b) = (ha, hb);
        self.pct = match c.pct { Kv::Absent => bb::B_PCT_DEF, Kv::Val(p) => p, Kv::Bad => self.pct };
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip89": obj(&now_s), "was": {"dip89": obj(&was)}, "path": path, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip89: {what} ({path}) | {}", self.meaning(was_on))));
        }
        out
    }

    /// what the modes now mean (a change line's end)
    pub fn meaning(&self, was_on: bool) -> String {
        let a = match self.a {
            Mode::Off => "BUNDLEBAIT A (launch run) OFF".to_string(),
            Mode::Log => format!("BUNDLEBAIT A (launch run) LOG{}: re-arm arm records get bundlebait.a {{would_skip, cov, run_n, same, seller_in, holder_in}} (>= {} wallets buying back-to-back right after the create, >= {} of them on one fee setting, the dump's seller and the largest holder both among them); nothing skipped",
                if self.held_a { " [live HELD]" } else { "" }, bb::RUN_MIN, bb::SAME_MIN),
            Mode::Live => format!("BUNDLEBAIT A (launch run) LIVE: a re-arm window whose arm verdict bundlebait.a.would_skip is true (>= {} wallets buying back-to-back right after the create, >= {} of them on one fee setting, the dump's seller and the largest holder both among them) is NOT armed (skip {WHY_A}); not covered = armed",
                bb::RUN_MIN, bb::SAME_MIN),
        };
        let b = match self.b {
            Mode::Off => "BUNDLEBAIT B (create-slot seller) OFF".to_string(),
            Mode::Log => format!("BUNDLEBAIT B (create-slot seller) LOG{}: re-arm arm records get bundlebait.b {{would_skip, cov, seller_cs, seller_own, holder_pct, thr}} (the dump's seller first bought in the create slot, is not the creator / payer, and the largest holder holds <= {}% of supply); nothing skipped",
                if self.held_b { " [live HELD]" } else { "" }, self.pct),
            Mode::Live => format!("BUNDLEBAIT B (create-slot seller) LIVE: a re-arm window whose arm verdict bundlebait.b.would_skip is true (the dump's seller first bought in the create slot, is not the creator / payer, and the largest holder holds <= {}% of supply) is NOT armed (skip {WHY_B}); not covered = armed",
                self.pct),
        };
        format!("{a} | {b} | T2 untouched{}", if self.on() && !was_on { " | mints created before now are not covered (cov false: never skipped)" } else { "" })
    }

    /// the verdicts as the records carry them: {a: {..}, b: {..}} (only the part whose key is on)
    pub fn json(&self, v: &V89) -> serde_json::Value {
        let mut j = serde_json::json!({});
        if let Some(x) = &v.a { j["a"] = x.json(self.a.s()); }
        if let Some(x) = &v.b { j["b"] = x.json(self.b.s()); }
        j
    }

    /// the verdicts on `mint` now (None: both keys off): the dump's seller, the check's holders (largest first: holders[0] is the
    /// armed holder, its wallet and its share)
    pub fn judge(&self, mint: &Pk, seller: &Pk, holders: &[(Pk, i64)]) -> Option<V89> {
        if !self.on() { return None; }
        let h0 = holders.first();
        Some(V89 { a: (self.a != Mode::Off).then(|| self.core.judge_a(mint, seller, h0.map(|h| &h.0))),
            b: (self.b != Mode::Off).then(|| self.core.judge_b(mint, seller, h0.map(|h| h.1), self.pct)) })
    }
    /// the LIVE skip these verdicts mean now: rule A before rule B (None: nothing live says skip)
    pub fn live_why(&self, v: &V89) -> Option<&'static str> {
        if self.a == Mode::Live && v.a.as_ref().is_some_and(|x| x.would_skip()) { return Some(WHY_A); }
        if self.b == Mode::Live && v.b.as_ref().is_some_and(|x| x.would_skip()) { return Some(WHY_B); }
        None
    }

    /// the window's arm verdicts, kept for its fill (bounded)
    fn keep(&mut self, w: u64, j: serde_json::Value) {
        self.wv.insert(w, j);
        self.wq.push_back(w);
        while self.wq.len() > WV_MAX { if let Some(o) = self.wq.pop_front() { self.wv.remove(&o); } }
    }
}

impl PsLive {
    /// the start (PsLive::start / the tests): the control file's first read (a "live" there is HELD)
    pub(super) fn bb89_start(&mut self) {
        self.bb89 = Bb89::new(self.cfg.ledger_ctl.clone());
        self.bb89_ctl_check(true);
    }

    /// the control file (every ~10 s on its mtime; `force`: now)
    pub(super) fn bb89_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bb89.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bb89.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.bb89.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.bb89_apply(got, &path);
    }

    /// apply the keys (`got`: ctl_parse) and follow the modes: a rule on = the state tracked from now; both off = dropped
    pub(super) fn bb89_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let o = self.bb89.apply(got, path);
        for (r, l) in o { self.rec(r); self.line(l); }
        if self.bb89.on() {
            if self.bb89.since.is_none() { self.bb89.since = Some(self.sh.slot.load(Ordering::Relaxed)); }
        } else if self.bb89.since.is_some() {
            self.bb89.since = None;
            self.bb89.core.clear();
        }
    }

    /// the clock (PsLive::tick): the control file, the state's sweep (every 32 slots: the mints the engine dropped, the old ones)
    pub(super) fn bb89_tick(&mut self, slot_now: u64) {
        self.bb89_ctl_check(false);
        if self.bb89.on() && slot_now >= self.bb89.swept + 32 {
            self.bb89.swept = slot_now;
            let det = &self.det;
            self.bb89.core.sweep(slot_now, &|k| !det.followed(k));
        }
    }

    /// ONE EXECUTED TX (on_exec, after the re-arm clock and the detector's creates, before anything arms on it): its creates and its
    /// create-slot trades into the state. Nothing with both rules off (one branch)
    #[inline]
    pub(super) fn bb89_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        if !self.bb89.on() || !x.ok { return; }
        let payer = a.tx.keys.first().copied().unwrap_or_default();
        let core = &mut self.bb89.core;
        if !x.mayhem { for c in &x.creates { core.create(c.mint, a.slot, x.index, c.creator, c.user, payer); } }
        if x.trades.is_empty() { return; }
        // the fee fingerprint: the feed's fee and the tx's ComputeBudget settings as rule A2 reads them (a v1 tx carries none)
        let fee = || { let (cup, cul) = if a.tx.v1 { (None, None) } else { (a.tx.cu_price_micro, a.tx.cu_limit) }; bb::Fee { fee: x.fee, cup, cul } };
        for e in &x.trades { core.trade(&e.mint, a.slot, x.index, &payer, &e.user, e.buy, &fee); }
    }

    /// the verdicts on a re-arm arm decision now (pure: nothing counted). None: both keys off
    pub(super) fn bb89_judge(&self, mint: &Pk, seller: &Pk, holders: &[(Pk, i64)]) -> Option<V89> { self.bb89.judge(mint, seller, holders) }

    /// a skip record of another filter decided at the arm (`which`: its place in ON_SKIPS): the verdicts on this window ("bundlebait"),
    /// so the rules can be scored on the windows that filter skips. Nothing with both keys off (`v` None)
    pub(super) fn bb89_on_skip(&mut self, ex: &mut serde_json::Value, which: usize, v: Option<&V89>) {
        let Some(v) = v else { return };
        let n = &mut self.bb89.n.on_skips[which];
        n.0 += 1;
        if v.a.as_ref().is_some_and(|x| x.would_skip()) { n.1 += 1; }
        if v.b.as_ref().is_some_and(|x| x.would_skip()) { n.2 += 1; }
        ex["bundlebait"] = self.bb89.json(v);
    }

    /// THE RE-ARM ARM DECISION reached BUNDLEBAIT's place (rearm_arm: after the fresh_holders skip and FLEETSHIELD, before FRESHWHALE,
    /// before the window gets an id): its verdicts are counted; -> the live skip's reason (rule A before rule B; None: no skip)
    pub(super) fn bb89_arm(&mut self, v: &V89) -> Option<&'static str> {
        let why = self.bb89.live_why(v);
        let b = &mut self.bb89;
        if let Some(x) = &v.a {
            b.n.a.arms += 1;
            if !x.cov { b.n.a.uncov += 1; }
            if x.would_skip() { b.n.a.would += 1; }
        }
        if let Some(x) = &v.b {
            b.n.b.arms += 1;
            if !x.cov { b.n.b.uncov += 1; }
            if x.would_skip() { b.n.b.would += 1; }
        }
        match why { Some(WHY_A) => b.n.a.skipped += 1, Some(_) => b.n.b.skipped += 1, None => {} }
        why
    }

    /// a live skip's line: which rule and its facts
    pub(super) fn bb89_line(&self, why: &'static str, mint: &Pk, dump: &psrearm::RDump, holders: &[(Pk, i64)], v: &V89) {
        let t = &dump.tr;
        let h: String = holders.first().map_or_else(|| "?".to_string(), |h| b58(&h.0)[..8].to_string());
        let facts = if why == WHY_A {
            let a = v.a.as_ref();
            format!("rule A (launch run): {} wallets bought back-to-back right after the create, {} of them on one fee setting, the seller and the largest holder {h} are both among them",
                a.and_then(|x| x.run_n).unwrap_or(0), a.and_then(|x| x.same).unwrap_or(0))
        } else {
            let b = v.b.as_ref();
            format!("rule B (create-slot seller): the seller first bought in the create slot (not the creator / payer), the largest holder {h} holds {:.2}% <= {}%",
                b.and_then(|x| x.holder_pct).unwrap_or(0.0), self.bb89.pct)
        };
        self.line(format!("  PRESEND LIVE REARM BUNDLEBAIT SKIP {} | dump {} {:.1}% slot {} | {facts} | no window", b58(mint), &b58(&t.user)[..8], t.tok as f64 / pl::SUPPLY * 100.0, t.s));
    }

    /// a BUNDLEBAIT skip record's "nohist": rule C's verdict on this window from r5 (would_skip null without an r5 value), its mode
    pub(super) fn bb89_nohist(&self, r5: Option<&serde_json::Value>) -> serde_json::Value {
        serde_json::json!({"would_skip": r5.and_then(arbx::rugguard::nohist), "name": super::ps65_rg::NAME_C, "mode": self.rg65.c.s()})
    }

    /// the arm record (a window armed): "bundlebait"; kept for the window's fill
    pub(super) fn bb89_arm_rec(&mut self, r: &mut serde_json::Value, id: u64, v: Option<&V89>) {
        let Some(v) = v else { return };
        let j = self.bb89.json(v);
        r["bundlebait"] = j.clone();
        self.bb89.keep(id, j);
    }

    /// a re-arm fill record: its window's arm verdicts ("bundlebait")
    pub(super) fn bb89_fill(&mut self, rec: &mut serde_json::Value, w: u64, rearm: bool) {
        if !rearm || !self.bb89.on() { return; }
        if let Some(j) = self.bb89.wv.get(&w) { rec["bundlebait"] = j.clone(); }
    }

    /// the filter state's part (None until a mode key read log / live)
    pub(super) fn bb89_fs(&self) -> Option<serde_json::Value> {
        let b = &self.bb89;
        b.used.then(|| serde_json::Value::Object(b.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
    }

    /// the 60 s status line's part ("" until a mode key read log / live)
    pub(super) fn bb89_status(&self) -> String {
        let b = &self.bb89;
        if !b.used { return String::new(); }
        let rule = |m: Mode, held: bool, n: &Rule89| format!("{}{}: judged {} would_skip {} skipped live {} not covered {}", m.s().to_uppercase(), if held { " (live HELD)" } else { "" }, n.arms, n.would, n.skipped, n.uncov);
        let os = &b.n.on_skips;
        format!(" | DIP89 BUNDLEBAIT A {} | B {} (holder <= {}%) | mints {} create-slot trades {} | on other filters' skips: fresh_holders {} (A {} B {}) fleet {} (A {} B {}) FRESHWHALE {} (A {} B {}){}",
            rule(b.a, b.held_a, &b.n.a), rule(b.b, b.held_b, &b.n.b), b.pct, b.core.mints(), b.core.events(), os[0].0, os[0].1, os[0].2, os[1].0, os[1].1, os[1].2, os[2].0, os[2].1, os[2].2,
            if b.ctl_errors > 0 { format!(" (control errors {})", b.ctl_errors) } else { String::new() })
    }

    /// run_end's part (None until a mode key read log / live)
    pub(super) fn bb89_finish(&self) -> Option<serde_json::Value> {
        let b = &self.bb89;
        if !b.used { return None; }
        let rule = |n: &Rule89| serde_json::json!({"judged": n.arms, "would_skip": n.would, "skipped": n.skipped, "uncovered": n.uncov});
        let c = &b.core.c;
        let os: serde_json::Map<String, serde_json::Value> = ON_SKIPS.iter().zip(b.n.on_skips.iter()).map(|(k, n)| (k.to_string(), serde_json::json!({"records": n.0, "a_would": n.1, "b_would": n.2}))).collect();
        Some(serde_json::json!({K_A: b.a.s(), K_B: b.b.s(), K_PCT: b.pct, "held_a": b.held_a, "held_b": b.held_b, "a": rule(&b.n.a), "b": rule(&b.n.b), "on_skips": os,
            "state": {"mints": b.core.mints(), "events": b.core.events(), "creates": c.creates, "cs_events": c.cs_events, "evicted": c.evicted, "refused_creates": c.refused_creates,
                "ovf_mints": c.ovf_mints, "peak_mints": c.peak_mints, "peak_events": c.peak_events},
            "since_slot": b.since, "ctl_changes": b.ctl_changes, "ctl_errors": b.ctl_errors}))
    }
}
