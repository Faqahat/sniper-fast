// =====================================================================================================================
// dip92 RECON ("rec1", 24 Dec 2026): THE REC ARM: pre-sent limit buys on ANY standard pump token while rivals with a good recent record
// are trying it. The pure core is src/recon.rs (the frozen rule, the 100-slot cap, the runs); the record sums are dip91's (ps91_rec.rs: the
// list "rec_preload", the feed tap, the book: they run while "rec1" is log / live, whatever dip91's own rules say); the live window is
// BOUNCER's machinery (ps90_x.rs: a re-arm-path window with its own limit, size, k, exits, counters and budgets).
//
// THE RULE: slot s is ON when REC(s-6..s-2) > rec1_min5 AND REC(s-2) > rec1_min2; at most rec1_max_slots used slots a token. No model, no
// whale, no dump: none of T2's / RA's arm rules is asked (design: any standard token). What is asked at every ON slot is the state arms'
// gate (ps90_x.rs x90_gate): the stop / kill switch / profit lock, the pause window, the breaker, ONE WINDOW PER TOKEN (a token T2, RA,
// BOUNCER or any other arm holds is left alone), our position / token account / a try still in flight, the launch accounts, the
// untradeable curve, rec1_max_vsol / _max_age, and in live rec1_max_windows. No usable list or a silent tap: nothing is ON (fail closed: this
// arm OPENS risk).
//
// THE CLOCK: at the END of on_exec (behind the tx's T2 / RA decisions and sends, BOUNCER and SEER), when our slot clock moved to c: the
// tokens with a listed try in slot c-2 are looked at for slot c (the second look), those with one in slot c-1 for slot c+1 (the first
// look: the window is with the sender before slot c+1 begins).
// THE LIVE WINDOW stays with the sender rec1_cap (3) slots behind its last ON slot (closing and re-opening would block it on our own tries
// in flight) but THE SENDER SENDS ONLY IN SLOTS THE MAIN LOOP APPROVED (`approve` / `ok`: a lock-free ring of slot numbers): every other
// slot of it is "rec1_off", and so is every try the sender had already taken when the window ended.
//
// KEYS (the ledger control file; no "rec1" key = the engine without it byte for byte): "rec1" off | log | live (a live at the first read is HELD
// at log; a budget sends it back to log and holds it) · rec1_min5 0.016 · rec1_min2 0.002 · rec1_max_slots 100 · the state arms' common keys:
// rec1_cap 3 (see above), rec1_limit 0.12, rec1_size 0.49 SOL, rec1_k (absent = the re-arm's), rec1_max_windows 4, rec1_cooldown 2 (after a
// fill), rec1_exit_slots / rec1_exit_ms (absent = the RA position's: its timer, take-profit, stop-loss), rec1_botdepth off | run (off: the
// verdict is recorded), rec1_rivalgate off | run (off here: the frozen rule had none), rec1_max_fills 80, rec1_fee_cap 0.6, rec1_loss_cap 0.5
// (SOL; a test at a smaller size loses by design: the fees do not shrink with it), rec1_max_vsol / rec1_max_age (absent = none).
//
// RECORDS: rec1_arm (a run opens: lo, r2, r5, the reserve, age, the used slots so far, w = its live window), rec1_skip (once per streak: why an
// ON slot was not used), rec1_window_end {cw, lo, hi, k, size, drop, why} (a run's end: the common paper's dry window; with a live window
// "w" its real tries count instead), rec1_status + "REC1 status:" each minute, rec1_budget; run_end dip92_recon; the filter state part
// dip92_recon. LIVE: the usual presend_live_* / presend_attempt records with "kind": "rec1"; its fills carry the "behind" tag always.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps90_x::{self as x90, REC1};
use arbx::rectap::Rec;
use arbx::recon::{self as rc, Core, Look, Params, Run, KIND, NAME};
use std::collections::BTreeMap;

pub const K_MODE: &str = KIND;
pub const K_MIN5: &str = "rec1_min5";
pub const K_MIN2: &str = "rec1_min2";
pub const K_MAX: &str = "rec1_max_slots";
pub const OWN: [&str; 3] = [K_MIN5, K_MIN2, K_MAX];
pub const SK_OFF: &str = "rec1_off";
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const RETIRE_SLOTS: u64 = 2048;
/// approved slots kept per live window
const APPR: usize = 8;

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub vals: Vec<(String, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool, /// dip93: the same file asks for "sr1": "live" (BOTH)
    pub both_live: bool }
fn check_own(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    match k {
        K_MAX => x.as_u64().filter(|v| (1..=100_000).contains(v)).map(|_| ()).ok_or_else(|| "an integer 1..100000".into()),
        _ => x.as_f64().filter(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0).map(|_| ()).ok_or_else(|| "a number 0..1".into()),
    }
}
/// the control file's keys of this arm (pure: unit-tested). `cap`: the per-buy cap. Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let all: Vec<String> = OWN.iter().map(|k| k.to_string()).chain(x90::XSUF.iter().map(|s| format!("rec1_{s}"))).collect();
    let mut vals = Vec::new();
    for k in &all {
        let kv = match o.get(k).filter(|x| !x.is_null()) {
            None => Kv::Absent,
            Some(x) => match if OWN.contains(&k.as_str()) { check_own(k, x) } else { x90::xcheck(&k[5..], x, cap) } { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.clone(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } },
        };
        vals.push((k.clone(), kv));
    }
    for k in o.keys() { if k.starts_with("rec1_") && !all.contains(k) { errs.push((k.clone(), format!("\"{k}\": unknown RECON key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("rec1_"));
    Ok(Ctl { mode, vals, errs, any, both_live: o.get("sr1").and_then(|x| x.as_str()) == Some("live") })
}

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// the slots the main loop approved for a live window: slot numbers in a small ring; an ended window's is closed for good
#[derive(Debug, Default)]
pub struct Appr { s: [AtomicU64; APPR], closed: AtomicBool }
impl Appr {
    pub fn approve(&self, slot: u64) { self.s[(slot % APPR as u64) as usize].store(slot, Ordering::Release); }
    pub fn close(&self) { self.closed.store(true, Ordering::Release); }
    #[inline]
    pub fn ok(&self, slot: u64) -> bool { slot != 0 && !self.closed.load(Ordering::Acquire) && self.s[(slot % APPR as u64) as usize].load(Ordering::Acquire) == slot }
}
/// the sender <-> main loop part (psctl47::Sh47's field)
#[derive(Default)]
pub struct Rec1Sh { /// the live windows and the last KEEP_CLOSED ended ones (closed)
    pub wins: std::sync::RwLock<FxHashMap<u64, Arc<Appr>>>, pub n: std::sync::atomic::AtomicUsize, /// due tries in slots that were not approved
    pub off: AtomicU64 }
/// ended windows whose closed entry stays: THE SENDER TAKES A PASS'S DUE TRIES FIRST AND ASKS THEN, so a window can end in between, when
/// the state arms' registry (ps90_x) no longer knows it: without its entry here that try would go out as a plain re-arm try
const KEEP_CLOSED: usize = 64;
impl Rec1Sh {
    fn put(&self, id: u64) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.insert(id, Arc::new(Appr::default())); self.n.store(g.len(), Ordering::Release); }
    fn close(&self, id: u64) {
        let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = g.get(&id) { a.close(); }
        while g.len() > KEEP_CLOSED { // (window ids only grow: the smallest closed one is the oldest)
            let Some(o) = g.iter().filter(|x| x.1.closed.load(Ordering::Relaxed)).map(|x| *x.0).min() else { break };
            g.remove(&o);
        }
        self.n.store(g.len(), Ordering::Release);
    }
}
/// a due try of the re-arm-path window `w` may go out in `slot`: true for every window that is not RECON's (one load while it has had none);
/// `is_rec1`: the state arms' registry says it is RECON's (an approval must be there)
#[inline]
pub fn send_ok(g: &Rec1Sh, w: u64, slot: u64, is_rec1: bool) -> bool {
    if !is_rec1 && g.n.load(Ordering::Acquire) == 0 { return true; }
    let ok = g.wins.read().unwrap_or_else(|e| e.into_inner()).get(&w).map_or(!is_rec1, |a| a.ok(slot));
    if !ok { g.off.fetch_add(1, Ordering::Relaxed); }
    ok
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
/// a token's newest curve; `bad`: a trade broke the standard curve's product
#[derive(Clone, Copy, Debug)]
pub struct Cv { pub vsol: u64, pub vtok: u64, pub fr: f64, pub pos: (u64, u32, i32), pub bad: bool }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub arms: u64, pub skips: BTreeMap<&'static str, u64>, pub ends: BTreeMap<&'static str, u64>, pub bad_curve: u64, pub no_curve: u64, pub slots: u64, pub retired: u64, pub open_loop: u64 }
pub struct Rec1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool,
    pub p: Params,
    pub core: Option<Core>,
    pub cur: FxHashMap<Pk, Cv>,
    pub clock: u64, last_retire: u64, last_status: Option<Instant>,
    toks: Vec<Pk>, ends_buf: Vec<(Pk, Run)>,
    /// the live window of a run (run id -> window id: its end record says it)
    lw: FxHashMap<u64, u64>,
    pub n: Cnt, pub ctl_changes: u64, pub ctl_errors: u64,
    pub us_tx: Ring, pub us_slot: Ring,
}
impl Default for Rec1 {
    fn default() -> Rec1 { Rec1 { ctl: None, used: false, first_done: false, p: Params::default(), core: None, cur: FxHashMap::default(), clock: 0, last_retire: 0, last_status: None, toks: Vec::new(), ends_buf: Vec::new(),
        lw: FxHashMap::default(), n: Cnt::default(), ctl_changes: 0, ctl_errors: 0, us_tx: Ring::default(), us_slot: Ring::default() } }
}
fn r7(x: f64) -> f64 { (x * 1e7).round() / 1e7 }

impl PsLive {
    #[inline]
    pub(super) fn rec1_mode(&self) -> M3 { self.x90.arms[REC1].mode }
    pub(super) fn rec1_start(&mut self) {
        self.rec1 = Rec1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.rec1_ctl_check(true);
    }
    pub(super) fn rec1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.rec1.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.rec1.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.rec1.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
        self.rec1_apply(got, &path);
    }
    pub(super) fn rec1_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip92").is_none() { r["dip92"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn rec1_state(&self) -> serde_json::Value {
        let p = &self.rec1.p;
        let mut j = serde_json::json!({K_MODE: self.rec1_mode().s(), K_MIN5: p.min5, K_MIN2: p.min2, K_MAX: p.max_slots});
        self.x90.arms[REC1].k.put(KIND, &mut j);
        j
    }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn rec1_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.rec1.first_done;
        self.rec1.first_done = true;
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.rec1.used = true; }
        if !self.rec1.used { return; }
        for (k, e) in c.errs.clone() {
            self.rec1.ctl_errors += 1;
            self.rec1_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip92: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.rec1_state();
        let (old_p, old_x) = (self.rec1.p, self.x90.arms[REC1].k.clone());
        let (mut p, mut xk) = (Params::default(), x90::XKeys::rec1());
        for (key, v) in &c.vals {
            match (key.as_str(), v) {
                (_, Kv::Absent) => {}
                (K_MIN5, Kv::Val(j)) => p.min5 = j.as_f64().unwrap(), (K_MIN5, Kv::Bad) => p.min5 = old_p.min5,
                (K_MIN2, Kv::Val(j)) => p.min2 = j.as_f64().unwrap(), (K_MIN2, Kv::Bad) => p.min2 = old_p.min2,
                (K_MAX, Kv::Val(j)) => p.max_slots = j.as_u64().unwrap() as u32, (K_MAX, Kv::Bad) => p.max_slots = old_p.max_slots,
                (k, Kv::Val(j)) => x90::xapply(&mut xk, &k[5..], j),
                (k, Kv::Bad) => x90::xkeep(&mut xk, &old_x, &k[5..]),
            }
        }
        self.rec1.p = p;
        if let Some(core) = self.rec1.core.as_mut() { core.p = p; }
        self.x90.arms[REC1].k = xk;
        let x = &mut self.x90.arms[REC1];
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => x.mode };
        let mut held_now = false;
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held || x.budget.is_some() { want = M3::Log; } }
            Kv::Bad => {}
            _ => { x.held = false; x.budget = None; }
        }
        let live_no = if want != M3::Live { None } else if self.cfg.dry { Some(("live in a dry run", "a dry run")) } else if !self.cfg.rearm.on { Some(("live needs --presend-live-rearm on", "its window is a re-arm-path window: --presend-live-rearm on was not given")) } else { None };
        if let Some((e, w)) = live_no { want = M3::Log; self.rec1_out(false, serde_json::json!({"key": K_MODE, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip92: \"{K_MODE}\" live REFUSED ({w}): stays log")); }
        let was_mode = self.x90.arms[REC1].mode;
        // dip93: NEVER live while "sr1" (BOTH) is asked to be: one rival-following arm (ps93_both.rs)
        if c.mode == Kv::Val(M3::Live) && self.b93_one(c.both_live) { want = M3::Log; self.rec1_yield(path, was_mode == M3::Live); }
        self.x90.arms[REC1].mode = want;
        if held_now {
            self.rec1_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip92: \"{K_MODE}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        if was_mode == M3::Live && want != M3::Live { self.x90_end_live(REC1, "rec1_mode"); }
        if want == M3::Off { if self.rec1.core.is_some() { self.rec1_end_all("stopped"); } self.rec1.core = None; self.rec1.cur.clear(); self.rec1.clock = 0; }
        else if self.rec1.core.is_none() { self.rec1.core = Some(Core::new(p)); }
        // the record sums (dip91's tap, list and book) and the "behind" rings run while this arm does (dip93: or BOTH)
        self.recs_need(path);
        let now_s = self.rec1_state();
        if now_s != was {
            self.rec1.ctl_changes += 1;
            let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
            for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
            let m = self.rec1_meaning();
            self.rec1_out(true, serde_json::json!({"dip92": ch, "was": {"dip92": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip92: {} ({path}) | {m}", txt.join(", ")));
        }
    }
    fn rec1_meaning(&self) -> String {
        let (x, p) = (&self.x90.arms[REC1], &self.rec1.p);
        match x.mode {
            M3::Off => format!("{NAME} OFF: nothing"),
            m => format!("{NAME} {}{}{}: any standard token in slots with REC(s-6..s-2) > {} and REC(s-2) > {}, <= {} slots a token, limit {:.0}% price drop | {}", m.s().to_uppercase(), if x.held { " [live HELD]" } else { "" },
                x.budget.map(|b| format!(" [budget {b}: held at log]")).unwrap_or_default(), p.min5, p.min2, p.max_slots, x.k.limit * 100.0,
                if m == M3::Live { format!("LIVE: a re-arm-path window, {:.3} SOL, {} tries per slot, <= {} window(s); budgets {} fills / {:.3} SOL fees / {:.3} SOL loss", x.k.size as f64 / 1e9, x.k.k.map_or_else(|| "the re-arm's".to_string(), |k| k.to_string()),
                    x.k.max_windows, x.k.max_fills, x.k.fee_cap as f64 / 1e9, x.k.loss_cap as f64 / 1e9) } else { "LOG: would-windows and the common paper only, nothing sent".into() }),
        }
    }

    // ---- the feed ----
    /// ONE EXECUTED TX, at the END of on_exec: the trades' curves; when our slot clock moved: the looks of slot c and slot c+1
    pub(super) fn rec1_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        if self.rec1.core.is_none() { return; }
        let t0 = Instant::now();
        for (j, e) in x.trades.iter().enumerate() {
            if !self.det.followed(&e.mint) { continue; }
            let bad = !rc::standard(e.vsol, e.vtok) || self.rec1.cur.get(&e.mint).is_some_and(|c| c.bad);
            self.rec1.cur.insert(e.mint, Cv { vsol: e.vsol, vtok: e.vtok, fr: arbx::presend::fee_rate(e.fbps as u64, e.cbps as u64), pos: (a.slot, x.index as u32, j as i32), bad });
        }
        let c = self.sh.cur_slot();
        if c <= self.rec1.clock { self.rec1.us_tx.add(t0.elapsed().as_nanos() as f32 / 1e3); return; }
        self.rec1.clock = c;
        self.rec1.n.slots += 1;
        // (what the feed handed over up to this tx is in the book: the drain runs at every executed arrival)
        let open = self.sh.f47.rec.open(arbx::fast::mono_ns());
        if open { self.rec1.n.open_loop += 1; }
        let mut toks = std::mem::take(&mut self.rec1.toks);
        for s in [c, c + 1] {
            if open { break; }
            toks.clear();
            if let Some(b) = self.bh90.rec.book.as_ref() { toks.extend_from_slice(b.touched(s - 2)); }
            for i in 0..toks.len() { let m = toks[i]; self.rec1_look(&m, s, c, launch_of, reactive_open); }
        }
        self.rec1.toks = toks;
        let mut out = std::mem::take(&mut self.rec1.ends_buf);
        if let Some(core) = self.rec1.core.as_mut() { core.sweep(c, &mut out); }
        for (m, r) in out.drain(..) { self.rec1_end_rec(&m, r, "off"); }
        self.rec1.ends_buf = out;
        if c >= self.rec1.last_retire + RETIRE_SLOTS {
            self.rec1.last_retire = c;
            let (r, det) = (&mut self.rec1, &self.det);
            r.cur.retain(|m, _| det.followed(m));
            if let Some(core) = r.core.as_mut() { r.n.retired += core.retire(|m| det.followed(m)) as u64; }
        }
        self.rec1.us_slot.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// token `m` for slot `s` (`c` = the slot clock now)
    fn rec1_look(&mut self, m: &Pk, s: u64, c: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(r) = self.bh90.rec.book.as_ref().map(|b| b.read(m, s)) else { return };
        let look = match self.rec1.core.as_mut() { Some(core) => core.look(m, s, &r), None => return };
        match look {
            Look::Off | Look::Used => return,
            Look::Full => return self.rec1_deny(m, s, &r, "max_slots", None),
            Look::Cool => return self.rec1_deny(m, s, &r, "cooldown", None),
            Look::Cand => {}
        }
        let Some(cv) = self.rec1.cur.get(m).copied() else { self.rec1.n.no_curve += 1; return };
        if cv.bad { self.rec1.n.bad_curve += 1; return self.rec1_deny(m, s, &r, "non_standard", None); }
        let live = self.rec1_mode() == M3::Live;
        let cap = self.x90.arms[REC1].k.cap;
        // its live window runs already: this slot joins it
        if let Some(&id) = self.x90.arms[REC1].by_mint.get(m) {
            if self.rearm_halted() || breaker_paused(&self.sh) { return self.rec1_deny(m, s, &r, "stopped", None); }
            self.rec1_use(m, s, &r, Some(id), &cv);
            self.rec1_approve(id, s);
            self.x90_extend(REC1, id, s + cap);
            return;
        }
        let launch = match self.x90_gate(REC1, m, s.saturating_sub(1), cv.vsol, live, launch_of, reactive_open) { Ok(l) => l, Err((why, _, det)) => return self.rec1_deny(m, s, &r, why, det) };
        if !live { self.rec1_use(m, s, &r, None, &cv); return; }
        let tag = serde_json::json!({"dec_slot": c, "slot": s, "r2": r7(r.r2), "r5": r7(r.r5)});
        let rec = serde_json::json!({"name": NAME, "dec_slot": c, "slot": s, "r2": r7(r.r2), "r5": r7(r.r5), "used": self.rec1.core.as_ref().map_or(0, |x| x.used(m)), "vsol": cv.vsol});
        // the wallet the window "waits behind": none (a zero key: nobody is left out of the holder reads)
        let cw = self.rec1.n.arms + 1;
        let Some(id) = self.x90_arm_live(REC1, *m, launch, cw, [0u8; 32], s.saturating_sub(1), s + cap, (cv.vsol, cv.vtok, cv.fr, cv.pos), None, tag, rec) else { return };
        self.sh.f47.rec1.put(id);
        self.rec1_approve(id, s);
        self.rec1_use(m, s, &r, Some(id), &cv);
    }
    fn rec1_approve(&self, id: u64, s: u64) { if let Some(a) = self.sh.f47.rec1.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id) { a.approve(s); } }
    /// an ON slot is used: the run's record when it opens
    fn rec1_use(&mut self, m: &Pk, s: u64, r: &Rec, w: Option<u64>, cv: &Cv) {
        let Some((old, new)) = self.rec1.core.as_mut().map(|c| c.take(m, s, r)) else { return };
        if let Some(o) = old { self.rec1_end_rec(m, o, "off"); }
        if !new { return; }
        let run = self.rec1.core.as_ref().and_then(|c| c.run(m)).cloned().expect("just opened");
        self.rec1.n.arms += 1;
        if let Some(w) = w { self.rec1.lw.insert(run.id, w); }
        let age = self.det.create_slot(m).map(|s0| s.saturating_sub(s0));
        let xk = &self.x90.arms[REC1].k;
        let (k, size, limit) = (xk.k.unwrap_or_else(|| self.d61_rearm_k()), xk.size, xk.limit);
        let mut rec = serde_json::json!({"ev": "rec1_arm", "name": NAME, "mode": self.rec1_mode().s(), "mint": b58(m), "cw": run.id, "lo": run.lo, "r2": r7(r.r2), "r5": r7(r.r5), "vsol": cv.vsol, "vtok": cv.vtok, "age": age, "used": run.n0,
            "limit": limit, "size": size, "k": k, "w": w, "t": arbx::feeds::clock::now_ns()});
        if let Some(j) = self.bd_json_ra(m, s) { rec["botdepth"] = j; }
        self.rec(rec);
    }
    /// something kept an ON slot from being used (a record once per streak of the same reason)
    fn rec1_deny(&mut self, m: &Pk, s: u64, r: &Rec, why: &'static str, det: Option<&'static str>) {
        if !self.rec1.core.as_mut().is_some_and(|c| c.deny(m, why)) { return; }
        *self.rec1.n.skips.entry(why).or_default() += 1;
        if self.rec1_mode() == M3::Live { *self.x90.arms[REC1].n.not_armed.entry(why).or_default() += 1; }
        self.rec(serde_json::json!({"ev": "rec1_skip", "name": NAME, "mode": self.rec1_mode().s(), "mint": b58(m), "why": why, "detail": det, "slot": s, "r2": r7(r.r2), "r5": r7(r.r5), "t": arbx::feeds::clock::now_ns()}));
    }
    /// a run ended: the common paper's record
    fn rec1_end_rec(&mut self, m: &Pk, r: Run, why: &'static str) {
        *self.rec1.n.ends.entry(why).or_default() += 1;
        let w = self.rec1.lw.remove(&r.id);
        let xk = &self.x90.arms[REC1].k;
        let (k, size, limit) = (xk.k.unwrap_or_else(|| self.d61_rearm_k()), xk.size, xk.limit);
        self.rec(serde_json::json!({"ev": "rec1_window_end", "name": NAME, "mode": self.rec1_mode().s(), "mint": b58(m), "cw": r.id, "w": w, "why": why, "lo": r.lo, "hi": r.hi, "r2": r7(r.first.r2), "r5": r7(r.first.r5), "r5_max": r7(r.max5), "used": r.n0,
            "k": k, "size": size, "drop": limit, "t": arbx::feeds::clock::now_ns()}));
    }
    pub(super) fn rec1_end_all(&mut self, why: &'static str) {
        let mut out = Vec::new();
        let c = self.rec1.clock;
        if let Some(core) = self.rec1.core.as_mut() { core.end_all(&mut out); }
        for (m, mut r) in out { r.hi = r.hi.min(c.max(r.lo)); self.rec1_end_rec(&m, r, why); }
    }
    /// a T2 / re-arm window armed on `mint`: the would-run on it ends (a live window was disarmed before the arm)
    pub(super) fn rec1_superseded(&mut self, mint: &Pk) {
        let c = self.rec1.clock;
        if let Some(r) = self.rec1.core.as_mut().and_then(|x| x.end(mint, c)) { self.rec1_end_rec(mint, r, "superseded"); }
    }
    /// disarm(): the machinery ended RECON's live window `id`: the sender's approvals go, its run ends with it; a fill starts the cooldown
    pub(super) fn rec1_live_ended(&mut self, mint: &Pk, id: u64, why: &'static str) {
        self.sh.f47.rec1.close(id);
        let (c, cool) = (self.rec1.clock, self.x90.arms[REC1].k.cooldown);
        let Some(core) = self.rec1.core.as_mut() else { return };
        if why == "filled" { core.cooldown(mint, c, cool); }
        if let Some(r) = core.end(mint, c) { self.rec1_end_rec(mint, r, if why == "expired" { "lapsed" } else { why }); }
    }
    // ---- the clock, the status ----
    pub(super) fn rec1_tick(&mut self) {
        self.rec1_ctl_check(false);
        if !self.rec1.used { return; }
        self.x90_drain(REC1);
        if self.rec1.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.rec1.last_status = Some(Instant::now()); self.rec1_status_rec(); }
    }
    fn rec1_json(&self) -> serde_json::Value {
        let (b, x) = (&self.rec1, &self.x90.arms[REC1]);
        let c = b.core.as_ref();
        let (tx, sl) = (b.us_tx.pct(), b.us_slot.pct());
        serde_json::json!({"name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget,
            "core": c.map(|c| serde_json::json!({"tokens": c.tokens(), "looks": c.n.looks, "on": c.n.on, "used": c.n.used, "windows": c.n.runs, "full": c.n.full, "cool": c.n.cool, "curves": b.cur.len(), "slots": b.n.slots,
                "no_curve": b.n.no_curve, "bad_curve": b.n.bad_curve, "list_open_slots": b.n.open_loop})),
            "windows": b.n.arms, "open": c.map_or(0, |c| c.open_runs()), "not_armed": b.n.skips, "ends": b.n.ends, "live": x.live_json(), "sender_off": self.sh.f47.rec1.off.load(Ordering::Relaxed),
            "speed_us": {"tx_p50": tx.0, "tx_p99": tx.1, "slot_end_p50": sl.0, "slot_end_p99": sl.1}, "keys": self.rec1_state()})
    }
    fn rec1_status_rec(&mut self) {
        let mut j = self.rec1_json();
        j["ev"] = "rec1_status".into(); j["t"] = arbx::feeds::clock::now_ns().into();
        let (b, x) = (&self.rec1, &self.x90.arms[REC1]);
        let c = b.core.as_ref();
        let line = format!("REC1 status: {}{}{} | ON slots {} used {} in {} window(s) (open {}) on {} token(s) | live arms {} open {} tries {} fills {} realized {:+.4} SOL failed-try fees {:.4} SOL | not used {:?} | added work per tx {:.2} / {:.2} us, per slot {:.1} / {:.1} us",
            x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" }, x.budget.map(|b| format!(" (budget {b})")).unwrap_or_default(), c.map_or(0, |c| c.n.on), c.map_or(0, |c| c.n.used), b.n.arms, c.map_or(0, |c| c.open_runs()),
            c.map_or(0, |c| c.tokens()), x.n.live_arms, x.open_live(), x.n.tries, x.n.fills, x.n.realized as f64 / 1e9, x.n.fee_failed as f64 / 1e9, b.n.skips, b.us_tx.pct().0, b.us_tx.pct().1, b.us_slot.pct().0, b.us_slot.pct().1);
        self.rec(j);
        self.line(line);
    }
    pub(super) fn rec1_fs(&self) -> Option<serde_json::Value> { self.rec1.used.then(|| self.rec1_state()) }
    pub(super) fn rec1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.rec1.used { return None; }
        self.rec1_end_all("stopped");
        let mut j = self.rec1_json();
        j["ctl_changes"] = self.rec1.ctl_changes.into(); j["ctl_errors"] = self.rec1.ctl_errors.into();
        Some(j)
    }
}

#[cfg(test)]
#[path = "dip92_rec1_tests.rs"]
mod dip92_rec1_tests;
