// =====================================================================================================================
// dip63 PF1 ("payer, first dump"; owner approved 5 Dec 2026, DESIGN.md 7 / 7.1b / 12, INTERFACES.md 1-5): A PRE-SEND ARM AT THE CREATE.
// The rules are src/pf1.rs (pure); the hot keys, the files and the budgets are pf1ctl.rs. NOTHING HERE RUNS until a PF1 key is in the
// ledger control file (no record, no line, no window: every hook below is one branch on an empty map / a false flag).
// EVERY CREATE on the executed feed (fee payer = tx key 0; failed create txs only feed the live counts) is scored when "pf1" is log /
// paper / live: the payer's table row + its live counts + the create facts -> the model's raw score -> pf1_decision {raw, tau, would_arm,
// why, x (the 54 inputs), create, live, table age, model / table ids}.
// A WOULD-ARM that passes the live gates (blocklisted launcher, a PF1 position open (live), PF1 windows >= pf1_max_windows; live: the
// token's own blocks too: another arm's window, our position / token account, a reactive position, a launch our buy cannot take):
//   paper: a PAPER window: the creator's first sell, then pf1_paper (PD7's paper rows 5 / 10 / 20 / 40 / 80 / next behind the sell,
//          followers x1.0 / 0.8 / 0.6, the pf1_exit-slot exit, sizes pf1_size and 1 SOL; "no_sell" when none came in the window).
//   live:  the paper window + a REAL window on the pre-send sender (ArmK::Pf1: send_pf1 / send_pf1_ab pick a profile; base = the generic
//          attempt path at pf1_k tries per slot, the run's CU limit / price / tip, the plain Lighthouse slot deadline (no snipe-guard floors /
//          curve band), a lane only with room ABOVE the T2 / re-arm reserve), from slot create + 1 until the fill, or the creator's first
//          sell + pf1_after_sell, never past create + pf1_window_slots; min_out = limit_min_out(latest curve, pf1_size, fee rate, pf1_drop);
//          one PF1 position at a time (the sender withholds PF1 tries while one is open: "pf1_position_open"); the exit pf1_exit slots
//          after the landing slot (the slot timer, no TP / SL); a PF1 position never pauses the other kinds (the one-position rule); its
//          fills / failed-try fees / realized result go to PF1's own budgets (never --presend-live-max-fills / the run's 24 h fee budget).
//          The fill's tx_behind is counted against the creator's first sell (the part 2 hook PsLive.sp63.trig).
// TOKEN OWNERSHIP: the window is in `armed` (T2 / PD7 / re-arm / the reactive buys see the token armed) and a fill's account in `atas`
//   until the dip19 close path closes it (blocked_ata_open for every other arm).
// dip68 PF2 (the HONEST LANDING of a live window; new fields of pf1_window_end, nothing else changes): "land" = the window's own tries as
//   the executed feed saw them land (failed or filled; a setup is not a try), over its ARMED slots (create + 1 .. its last slot / the end)
//   that the feed has COMPLETED by the end (slots after "judged_to" are not counted: a try still in flight there lands later):
//   {armed: [lo, hi], judged_to, slots, empty (armed slots without a landed try of ours), landed, per_slot, sent, sent_slots (armed slots
//   with a try sent), unsent (armed slots without one: the sender's holes), first: the first landed try AFTER the creator's first sell
//   {slot, idx, tx_behind (same slot: the txs between; else null), slots_after, filled} | null, first_judged (the sell's slot is complete)};
//   "rate_skip" = the window's copies not sent for rate, by reason; "not_sent" = its other not-sent intents (a lean_only window waiting
//   for its setup) by reason. A window of a "lean_only" profile writes the line "PF2 WINDOW END ..." (PF2 = PF1 on the PF2 recipe).
// RECORDS: pf1_decision, pf1_arm {mode paper | live}, pf1_window_end {why: fill | after_sell | max_slots | mode | stopped | ...}, pf1_paper,
//   pf1_budget, pf1_files; "kind": "pf1" on presend_attempt / _land / _fill / _exit / _close / _realized / _disarm; run_end.pf1; the
//   status line "PF1 status: ..." every status tick.
// =====================================================================================================================
use super::*;
use super::pf1ctl::{Mode, Out as COut, Pf1Ctl};
use arbx::pf1 as p1;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

/// window stories kept (a late fill / a position after its window)
const IDS: usize = 4096;

// ---------------------------------------------------------------------------------------------------------------- the sender's side

/// a live PF1 window as the sender reads it (by window id; SWin has no PF1 field: the golden tests' SWin literals stay as they are)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P1W { pub lo: u64, pub drop: f64 }

#[derive(Default)]
pub struct Sh1 {
    wins: std::sync::RwLock<FxHashMap<u64, P1W>>,
    n: AtomicUsize,
    pub open_pos: AtomicU64,
    pub sent: AtomicU64, pub dry: AtomicU64,
    pub skips: Mutex<FxHashMap<&'static str, u64>>,
    /// dip68 PF2: per live window, its copies not sent for rate / its other not-sent intents by reason (the main loop takes them at the end)
    wsk: Mutex<FxHashMap<u64, (BTreeMap<&'static str, u64>, BTreeMap<&'static str, u64>)>>,
}
impl Sh1 {
    /// the window's PF1 values (None: not a PF1 window; one relaxed load while PF1 has none)
    #[inline]
    pub fn get(&self, id: u64) -> Option<P1W> { if self.n.load(Ordering::Relaxed) == 0 { return None; } self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).copied() }
    pub fn put(&self, id: u64, w: P1W) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.insert(id, w); self.n.store(g.len(), Ordering::Relaxed); }
    pub fn del(&self, id: u64) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.remove(&id); self.n.store(g.len(), Ordering::Relaxed); }
    pub fn skip(&self, why: &'static str) { *self.skips.lock().unwrap_or_else(|e| e.into_inner()).entry(why).or_default() += 1; }
    /// dip68 PF2: a live PF1 window's copy not sent for rate (the lane walk's refusal), by reason (nothing for any other window)
    pub fn rate_skip(&self, id: u64, why: &'static str) { self.wnote(id, why, true) }
    /// dip68 PF2: a live PF1 window's intent not sent for another reason (a lean_only window waiting for its setup)
    pub fn not_sent(&self, id: u64, why: &'static str) { self.wnote(id, why, false) }
    fn wnote(&self, id: u64, why: &'static str, rate: bool) {
        if self.get(id).is_none() { return; }
        let mut g = self.wsk.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() > 256 { g.clear(); }
        let e = g.entry(id).or_default();
        *(if rate { &mut e.0 } else { &mut e.1 }).entry(why).or_default() += 1;
    }
    /// dip68 PF2: a window's per-window counts (taken at its end)
    pub fn wsk_take(&self, id: u64) -> (BTreeMap<&'static str, u64>, BTreeMap<&'static str, u64>) {
        self.wsk.lock().unwrap_or_else(|e| e.into_inner()).remove(&id).unwrap_or_default()
    }
}

/// THE RATE RULE of a base PF1 try (pure: unit-tested): room ABOVE the reserve (half the burst) in its lane's bucket and in the global one
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + ps55_mh1::reserve(lane.burst())) { return Err("pf1_reserve_lane"); }
    if !global.peek_n(now, 1 + ps55_mh1::reserve(global.burst())) { return Err("pf1_reserve_global"); }
    Ok(())
}
/// the lane of a base PF1 try: the planned one, else the class's next lanes in route order; a global refusal ends the search
pub fn pick(n: usize, ri0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "no_route";
    for k in 0..n {
        let j = (ri0 + k) % n;
        match take(j) { Ok(()) => return Ok(j), Err(e) if e == "rate_global" || e == "pf1_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's state

/// a live window: its last slot now, its cap (create + pf1_window_slots at the arm)
#[derive(Clone, Debug)]
struct PWin { mint: Pk, en_slot: u64, cap: u64 }
/// a live window's story (kept after its end for its fill / position)
#[derive(Clone, Debug)]
struct Story { payer: Pk, c: u64, raw: f64, size: u64, exit: u64, sell: Option<(u64, u32)>, sent: u64, end: Option<&'static str>, fill: Option<serde_json::Value>, l: Land68,
    /// dip68: an MC1 window riding this machinery (its counts, budgets and records are MC1's: ps68_mc1)
    ext: bool,
    /// dip78: with `ext`, an MC2 window (its counts, budgets and records are MC2's: ps78_mc2)
    m2: bool,
    /// dip81: with `ext`, an LC1 window (its counts, budgets and records are LC1's: ps81_lc1)
    l1: bool,
    /// dip82: with `ext`, a KESTREL window (its counts, budgets and records are KESTREL's: ps82_kestrel)
    ks: bool,
    /// dip87: with `ext`, an MC3 window (its counts, budgets and records are MC3's: ps87_mc3)
    m3: bool }

/// dip68 PF2: a live window's own tries while it is armed: tries sent per send slot, landings (slot, block index, filled), its profile
#[derive(Clone, Debug, Default)]
pub struct Land68 { pub sent: BTreeMap<u64, u32>, pub lands: Vec<(u64, Option<u32>, bool)>, pub sp: Option<Arc<str>> }
/// a window's landings kept at most (a 200-slot window at 64 tries per slot)
const LANDS_MAX: usize = 16_384;

/// dip68 PF2: THE HONEST LANDING of a window (pure; unit-tested): its armed slots lo..=hi, the executed feed complete through `judged_to`,
/// the creator's first sell `sell` (slot, index), the landings / sends of Land68 -> pf1_window_end's "land" object
pub fn land68(l: &Land68, lo: u64, hi: u64, judged_to: u64, sell: Option<(u64, u32)>) -> serde_json::Value {
    let jhi = hi.min(judged_to);
    let slots = if jhi >= lo { jhi - lo + 1 } else { 0 };
    let mut per: BTreeMap<u64, u64> = BTreeMap::new();
    for (s, _, _) in &l.lands { if (lo..=jhi).contains(s) { *per.entry(*s).or_default() += 1; } }
    let landed: u64 = per.values().sum();
    let sent_slots = l.sent.range(lo..=hi.max(lo)).filter(|(_, n)| **n > 0).count() as u64;
    let armed = if hi >= lo { hi - lo + 1 } else { 0 };
    // the first landed try after the sell: by (slot, index); a landing without its index (no side channel) counts in a later slot only
    let first = sell.and_then(|(ss, si)| l.lands.iter().filter(|(s, i, _)| *s > ss || (*s == ss && i.is_some_and(|i| i > si)))
        .min_by_key(|(s, i, _)| (*s, i.unwrap_or(u32::MAX))).map(|(s, i, f)| {
            let tb = (*s == ss).then(|| i.map(|i| (i - si - 1) as u64)).flatten();
            serde_json::json!({"slot": s, "idx": i, "tx_behind": tb, "slots_after": s - ss, "filled": f})
        }));
    serde_json::json!({"armed": [lo, hi], "judged_to": judged_to, "slots": slots, "empty": slots - per.len() as u64, "landed": landed,
        "per_slot": if slots > 0 { ((landed as f64 / slots as f64) * 100.0).round() / 100.0 } else { 0.0 },
        "sent": l.sent.values().map(|n| *n as u64).sum::<u64>(), "sent_slots": sent_slots, "unsent": armed - sent_slots.min(armed),
        "first": first, "first_judged": sell.map(|(ss, _)| ss <= judged_to)})
}
/// a paper window
#[derive(Clone, Debug)]
struct Pap { id: u64, w: Option<u64>, payer: Pk, creator: Pk, cuser: Pk, c: u64, raw: f64, tau: f64, pw: p1::PaperW, size: u64, drop: f64, exit: u64, rule: p1::WinRule }

#[derive(Default)]
struct St {
    creates: u64, failed_creates: u64, scored: u64, would: u64, arms_paper: u64, arms_live: u64,
    why: BTreeMap<&'static str, u64>, gate: BTreeMap<&'static str, u64>, ends: BTreeMap<&'static str, u64>,
    fills: u64, late_fills: u64, failed: u64, fee_failed: u64, tb: Vec<u64>, next_slot: u64, no_sell_fill: u64, closed: u64, unsold: u64,
    realized: i64, rz_n: u64, exits: BTreeMap<&'static str, u64>,
    paper_n: u64, paper_sell: u64, paper_fill10: u64, paper_sum10: [f64; 3],
}

/// PF1's state on PsLive (empty and idle until a PF1 key is in the control file)
pub struct Pf1 {
    pub c: Pf1Ctl,
    pub seen: p1::Seen,
    wins: FxHashMap<u64, PWin>, by_mint: FxHashMap<Pk, u64>,
    ids: FxHashMap<u64, Story>, ids_q: std::collections::VecDeque<u64>,
    paper: FxHashMap<Pk, Pap>, pap_id: u64,
    st: St,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    /// the mode the windows were last synced to (a change ends windows / paper)
    synced: Mode,
}
impl Pf1 {
    /// `cap` --max-sol when the run sends (u64::MAX otherwise), the control file, `sync` = parse the files inline (tests)
    pub fn new(cap: u64, ctl: Option<String>, sync: bool) -> Pf1 {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Pf1 { c: Pf1Ctl::new(cap, ctl, sync), seen: p1::Seen::default(), wins: FxHashMap::default(), by_mint: FxHashMap::default(), ids: FxHashMap::default(), ids_q: Default::default(),
            paper: FxHashMap::default(), pap_id: 0, st: St::default(), rz_tx, rz_rx, synced: Mode::Off }
    }
    /// the window id is a live PF1 window's (armed, ended, or its position)
    #[inline]
    pub fn is_win(&self, w: u64) -> bool { !self.ids.is_empty() && self.ids.contains_key(&w) }
    /// anything to follow on the feed (paper or live windows)
    #[inline]
    fn follows(&self) -> bool { !self.paper.is_empty() || !self.by_mint.is_empty() }
}
impl Default for Pf1 { fn default() -> Pf1 { Pf1::new(u64::MAX, None, true) } }

fn day_of(unix: u64) -> u64 { unix / 86_400 }
fn unix_now() -> u64 { arbx::feeds::clock::now_ns() / 1_000_000_000 }
fn xj(x: &[f32]) -> serde_json::Value { x.iter().map(|v| if v.is_finite() { serde_json::json!(*v as f64) } else { serde_json::Value::Null }).collect::<Vec<_>>().into() }
/// pump's curve right after a create without a buy (30 SOL / 1.073e15 raw tokens)
const VSOL0: u64 = 30_000_000_000;
const VTOK0: u64 = 1_073_000_000_000_000;

impl PsLive {
    /// window `w` is a live PF1 window (armed, ended, or its position open)
    #[inline]
    pub(super) fn pf1_w(&self, w: u64) -> bool { self.pf1.is_win(w) }
    /// any live PF1 window ever (its stories)
    #[inline]
    pub(super) fn pf1_any(&self) -> bool { !self.pf1.ids.is_empty() }
    /// a PF1 position's exit: (slot timer, no ms timer); its wall-clock backstop
    pub(super) fn pf1_exit(&self, w: u64) -> Option<(u64, u64)> { self.pf1.ids.get(&w).map(|s| (s.exit, 0)) }
    pub(super) fn pf1_wall(&self, w: u64) -> Option<u64> { self.pf1.ids.get(&w).map(|s| ps43::st::wall_ms(s.exit, self.d43.deadman_live)) }
    /// the realized record's tag ("kind": "pf1")
    pub(super) fn pf1_tag(&self, w: u64) -> Option<(&'static str, &'static str, serde_json::Value)> {
        let s = self.pf1.ids.get(&w)?;
        if s.ext && s.ks { return Some(("kestrel", "kestrel", serde_json::json!({"size": s.size, "exit": s.exit, "sent": s.sent, "end": s.end, "fill": s.fill, "create_slot": s.c}))); }
        if s.ext && s.l1 { return Some(("lc1", "lc1", serde_json::json!({"size": s.size, "exit": s.exit, "sent": s.sent, "end": s.end, "fill": s.fill}))); }
        if s.ext && s.m2 { return Some(("mc2", "mc2", serde_json::json!({"size": s.size, "exit": s.exit, "sent": s.sent, "end": s.end, "fill": s.fill}))); }
        if s.ext && s.m3 { return Some(("mc3", "mc3", serde_json::json!({"size": s.size, "exit": s.exit, "sent": s.sent, "end": s.end, "fill": s.fill}))); }
        if s.ext { return Some(("mc1", "mc1", serde_json::json!({"size": s.size, "exit": s.exit, "sent": s.sent, "end": s.end, "fill": s.fill}))); }
        Some(("pf1", "pf1", serde_json::json!({"create_slot": s.c, "raw": s.raw, "payer": b58(&s.payer), "first_sell": s.sell.map(|x| [x.0, x.1 as u64]), "size": s.size, "exit": s.exit,
            "sent": s.sent, "end": s.end, "fill": s.fill})))
    }
    /// the realized task's channel back (a PF1 position's result -> its loss budget)
    pub(super) fn pf1_rz(&self, w: u64) -> Option<crossbeam_channel::Sender<(u64, i64)>> {
        if self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.ks) { return Some(self.kes.rz_tx.clone()); }
        if self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.l1) { return Some(self.lc1.rz_tx.clone()); }
        if self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.m2) { return Some(self.mc2_rz()); }
        if self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.m3) { return Some(self.mc3_rz()); }
        if self.pf1.ids.get(&w).is_some_and(|s| s.ext) { return Some(self.mc68_rz()); }
        self.pf1.is_win(w).then(|| self.pf1.rz_tx.clone())
    }
    /// dip68: is window `w` an MC1 window on this machinery
    pub(super) fn pf1_ext(&self, w: u64) -> bool { self.pf1.ids.get(&w).is_some_and(|s| s.ext) }
    /// dip78: is window `w` an MC2 window on this machinery
    pub(super) fn pf1_m2(&self, w: u64) -> bool { self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.m2) }
    /// dip68 / dip78: the records' kind of a window on this machinery ("mc2" / "mc1" / "pf1")
    /// dip81: is window `w` an LC1 window on this machinery
    pub(super) fn pf1_l1(&self, w: u64) -> bool { self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.l1) }
    /// dip82: is window `w` a KESTREL window on this machinery
    pub(super) fn pf1_ks(&self, w: u64) -> bool { self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.ks) }
    pub(super) fn pf1_kname(&self, w: u64) -> &'static str { if self.pf1_ks(w) { "kestrel" } else if self.pf1_l1(w) { "lc1" } else if self.pf1_m2(w) { "mc2" } else if self.mc68_w(w) { "mc1" } else if self.pf1_m3(w) { "mc3" } else { "pf1" } }
    /// dip87: is window `w` an MC3 window on this machinery
    pub(super) fn pf1_m3(&self, w: u64) -> bool { self.pf1.ids.get(&w).is_some_and(|s| s.ext && s.m3) }
    /// dip87: an MC1-style window just armed by pf1_arm_ext is MC3's
    pub(super) fn pf1_mark_m3(&mut self, w: u64) { if let Some(s) = self.pf1.ids.get_mut(&w) { s.m3 = true; } }

    /// the control's outputs: record, line, Telegram
    fn pf1_emit(&mut self, outs: Vec<COut>) {
        for o in outs {
            if !o.rec.is_null() { self.rec(o.rec); }
            if !o.line.is_empty() { self.line(o.line); }
            if let Some((why, what)) = o.alert {
                self.alert(arbx::alerts::Level::Warning, "dip_pf1_budget", why, "⏸️", "PF1 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what));
            }
        }
        self.pf1_sync_mode();
    }

    /// the mode moved: live windows end when it is no longer live; paper windows end when it is neither paper nor live
    fn pf1_sync_mode(&mut self) {
        let m = self.pf1.c.mode;
        if m == self.pf1.synced { return; }
        self.pf1.synced = m;
        if m != Mode::Live {
            let ids: Vec<u64> = self.pf1.wins.keys().copied().filter(|id| !self.pf1.ids.get(id).is_some_and(|s| s.ext)).collect();
            for id in ids { self.disarm(id, "pf1_mode"); }
        }
        if !m.paper() { self.pf1.paper.clear(); }
    }

    /// the clock (PsLive::tick): the control file / the files (stat on their mtimes), the realized results, the paper due, the seen book's prune
    pub(super) fn pf1_tick(&mut self, slot_now: u64) {
        if self.pf1.c.ctl.is_none() { return; }
        let day = day_of(unix_now());
        let o = self.pf1.c.check(false, day);
        if !o.is_empty() { self.pf1_emit(o); }
        if !self.pf1.c.used { return; }
        while let Ok((w, pnl)) = self.pf1.rz_rx.try_recv() {
            self.pf1.st.realized += pnl; self.pf1.st.rz_n += 1;
            let _ = w;
            let o = self.pf1.c.on_realized(pnl, day);
            self.pf1_emit(o);
        }
        if !self.pf1.paper.is_empty() { self.pf1_paper_due(slot_now, false); }
        self.pf1.seen.prune(slot_now);
    }

    /// the start (PsLive::start / the tests): the control file's first read (a "live" there is HELD)
    pub(super) fn pf1_start(&mut self) {
        self.pf1 = Pf1::new(self.cfg.size_cap, self.cfg.ledger_ctl.clone(), self.q.is_some());
        if self.pf1.c.ctl.is_none() { return; }
        let o = self.pf1.c.check(true, day_of(unix_now()));
        self.pf1_emit(o);
    }

    /// a FAILED create tx (on_arrival: the executed feed's failed txs carry their logged CreateEvents): the live counts only
    pub(super) fn pf1_failed_create(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        if self.pf1.c.ctl.is_none() || x.creates.is_empty() { return; }
        let Some(payer) = a.tx.keys.first().copied() else { return };
        for c in &x.creates { self.pf1.seen.note(payer, a.slot, x.index as u32, c.mint); }
        self.pf1.st.failed_creates += 1;
    }

    /// ONE EXECUTED TX's creates (on_exec, after the trades of the tx went through the windows): each scored, a would-arm's windows
    pub(super) fn pf1_creates(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        if self.pf1.c.ctl.is_none() || x.creates.is_empty() { return; }
        let Some(payer) = a.tx.keys.first().copied() else { return };
        if !self.pf1.c.on() { for c in &x.creates { self.pf1.seen.note(payer, a.slot, x.index as u32, c.mint); } return; }
        let unix = if a.t_rx > 1_000_000_000_000_000_000 { a.t_rx / 1_000_000_000 } else { unix_now() };
        let cu = p1::cu_of(&a.tx);
        let nsig = (a.tx.num_signers as usize).min(a.tx.keys.len()) as u32;
        let quote_sol = arbx::snipe::create_quote_mint(&a.tx).is_none();
        for c in x.creates.clone() {
            self.pf1_score(a, x, &c, payer, unix, cu, nsig, quote_sol, launch_of, reactive_open);
            self.pf1.seen.note(payer, a.slot, x.index as u32, c.mint);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pf1_score(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, c: &arbx::dip::CreateEvent, payer: Pk, unix: u64, cu: (i64, i64), nsig: u32, quote_sol: bool,
                 launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let (slot, idx) = (a.slot, x.index as u32);
        let mode = self.pf1.c.mode;
        let tz = self.pf1.c.model.as_ref().map_or(p1::TZ_DEF, |m| m.tz);
        let create = p1::create_facts(&x.trades, &c.mint, &c.creator, &c.user, &payer, unix as i64, tz, cu, nsig, x.fee);
        let k = self.pf1.c.k.clone();
        let tau = self.pf1.c.tau().unwrap_or(f64::INFINITY);
        let table = self.pf1.c.table.clone();
        let model = self.pf1.c.model.clone();
        let bind = self.pf1.c.bind.clone();
        let seen = table.as_ref().map_or_else(Vec::new, |t| self.pf1.seen.earlier(&payer, t.last_slot, slot, idx, &c.mint));
        let ask = p1::Ask { payer, slot, idx, mayhem: x.mayhem, quote_sol, create, min_dev: k.min_dev, model: model.as_deref(), table: table.as_deref(), bind: bind.as_ref(),
            now_unix: unix, max_age_s: k.max_age_s, tau, seen };
        let d = p1::decide(&ask);
        self.pf1.st.creates += 1;
        if d.raw.is_some() { self.pf1.st.scored += 1; }
        // the live gates of a would-arm (paper / live)
        let mut gate: Option<&'static str> = None;
        let mut launch: Option<Launch> = None;
        if d.would() {
            self.pf1.st.would += 1;
            let bl = self.bl_listed(&payer) || self.bl_listed(&c.creator);
            let pos_open = mode == Mode::Live && self.sh.pf1.open_pos.load(Ordering::Relaxed) > 0;
            let open = if mode == Mode::Live { self.pf1.wins.len() } else { self.pf1.paper.values().filter(|p| p.pw.sell.is_none()).count() } as u64;
            gate = p1::arm_gate(bl, pos_open, open, k.max_windows);
            if gate.is_none() && mode == Mode::Live {
                launch = self.launches.get(&c.mint).cloned().or_else(|| launch_of(&c.mint));
                gate = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
                    else if self.armed.contains_key(&c.mint) { Some("blocked_armed") }
                    else if self.pos.contains_key(&c.mint) || self.free_at.get(&c.mint).is_some_and(|f| Instant::now() < *f) { Some("blocked_position") }
                    else if self.atas.contains_key(&c.mint) { Some("blocked_ata_open") }
                    else if reactive_open(&c.mint) { Some("reactive_position") }
                    else if self.paused47_peek() { Some("pause_window") }
                    else { psrearm::launch_refusal(launch.as_ref(), self.allow_holder) };
            }
            if let Some(g) = gate { *self.pf1.st.gate.entry(g).or_default() += 1; }
        } else if let Some(w) = d.why { *self.pf1.st.why.entry(w).or_default() += 1; }
        let arm = d.would() && gate.is_none() && mode.paper();
        let mut r = serde_json::json!({"ev": "pf1_decision", "kind": "pf1", "mode": mode.s(), "mint": b58(&c.mint), "payer": b58(&payer), "creator": b58(&c.creator), "slot": slot, "idx": idx,
            "sig": bs58::encode(&a.tx.sig).into_string(), "raw": d.raw, "raw_bits": d.raw.map(|r| r.to_bits()), "tau": self.pf1.c.tau(), "would_arm": d.would(), "why": d.why, "gate": gate, "arm": arm,
            "create": create.json(), "mayhem": x.mayhem, "quote_sol": quote_sol, "live": d.live.map(|l| l.json()), "table_age_s": d.table_age_s,
            "model": model.as_ref().map(|m| m.id.clone()), "table": table.as_ref().map(|t| t.id.clone()), "t": arbx::feeds::clock::now_ns()});
        if let Some(xv) = &d.x { r["x"] = xj(xv); }
        self.rec(r);
        if !arm { return; }
        let raw = d.raw.unwrap_or(f64::NAN);
        // the curve after the create tx (its dev buy's reserves), else pump's starting curve
        let last = x.trades.iter().rev().find(|e| e.mint == c.mint);
        let (vsol, vtok, fr) = last.map_or((VSOL0, VTOK0, arbx::presend::fee_rate(0, 0)), |e| (e.vsol, e.vtok, arbx::presend::fee_rate(e.fbps, e.cbps)));
        let w = if mode == Mode::Live { launch.and_then(|l| self.pf1_arm_live(c, payer, slot, idx, raw, vsol, vtok, fr, l)) } else { None };
        self.pf1.pap_id += 1;
        let pid = self.pf1.pap_id;
        self.pf1.paper.insert(c.mint, Pap { id: pid, w, payer, creator: c.creator, cuser: c.user, c: slot, raw, tau, pw: p1::PaperW::new(slot, vsol as f64), size: k.size, drop: k.drop, exit: k.exit, rule: k.rule() });
        self.pf1.st.arms_paper += 1;
        self.rec(serde_json::json!({"ev": "pf1_arm", "kind": "pf1", "mode": mode.s(), "paper": pid, "w": w, "mint": b58(&c.mint), "payer": b58(&payer), "slot": slot, "idx": idx, "raw": raw, "tau": tau,
            "first_slot": p1::WinRule::first(slot), "last_slot": k.rule().last(slot, None), "size": k.size, "k": k.k, "drop": k.drop, "exit": k.exit, "after_sell": k.after_sell,
            "curve": {"vsol": vsol, "vtok": vtok, "fr": fr}, "t": arbx::feeds::clock::now_ns()}));
        if let Some(id) = w {
            self.line(format!("  PF1 ARM w{id} {} payer {} raw {raw:.5} >= tau {tau:.5} | slots {}..{} (or the creator's first sell + {}) | {} tries/slot (base), {:.3} SOL, limit -{:.1}%, exit {} slot(s)",
                b58(&c.mint), &b58(&payer)[..8], p1::WinRule::first(slot), k.rule().last(slot, None), k.after_sell, k.k, k.size as f64 / 1e9, k.drop * 100.0, k.exit));
        }
    }

    /// ARM a live PF1 window now: the sender's window (its PF1 values by id), the main loop's window, the story
    #[allow(clippy::too_many_arguments)]
    fn pf1_arm_live(&mut self, c: &arbx::dip::CreateEvent, payer: Pk, slot: u64, idx: u32, raw: f64, vsol: u64, vtok: u64, fr: f64, launch: Launch) -> Option<u64> {
        let k = self.pf1.c.k.clone();
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        let en_slot = k.rule().last(slot, None);
        let mint = c.mint;
        self.launches.insert(mint, launch.clone());
        self.sh.pf1.put(id, P1W { lo: p1::WinRule::first(slot), drop: k.drop });
        // no T2 / re-arm filter state on this window (no FP-NOBOT cell, fee arm, blocklist cell, bot depth copy, holder floors, fleet / rival snapshot)
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot, vsol, vtok, fr, pos: (slot, idx, 0), pace: pl::Pace::new(st_ns, k.k as u64, slot_ns), n: 0, done: false,
            spend: k.size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        let user = self.user;
        self.wins.insert(id, Win { id, mint, whale: user, trig_slot: slot, en_slot, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        let open: FxHashSet<u64> = self.pos.values().map(|x| x.w).collect();
        let l = &mut self.pf1;
        l.wins.insert(id, PWin { mint, en_slot, cap: en_slot });
        l.by_mint.insert(mint, id);
        l.ids.insert(id, Story { payer, c: slot, raw, size: k.size, exit: k.exit, sell: None, sent: 0, end: None, fill: None, l: Land68::default(), ext: false, m2: false, l1: false, ks: false, m3: false });
        l.ids_q.push_back(id);
        let mut n = 0;
        while l.ids_q.len() > IDS && n < 64 {
            n += 1;
            let Some(o) = l.ids_q.pop_front() else { break };
            if l.wins.contains_key(&o) || open.contains(&o) { l.ids_q.push_back(o); continue; }
            l.ids.remove(&o);
            self.sp63.trig.remove(&o);
        }
        self.pf1.st.arms_live += 1;
        Some(id)
    }

    /// dip68: ARM an MC1 window on this machinery (ps68_mc1): armed slots lo ..= hi, the window's first tier as its size / drop (the sender
    /// takes each try's tier), `k` tries per armed slot on the base sender, the sell `exit` slots after the landing
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pf1_arm_ext(&mut self, mint: Pk, lo: u64, hi: u64, vsol: u64, vtok: u64, fr: f64, launch: Launch, size: u64, drop: f64, k: u32, exit: u64) -> u64 {
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        self.launches.insert(mint, launch.clone());
        self.sh.pf1.put(id, P1W { lo, drop });
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot: hi, vsol, vtok, fr, pos: (lo.saturating_sub(1), 0, 0), pace: pl::Pace::new(st_ns, k as u64, slot_ns), n: 0, done: false,
            spend: size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        let user = self.user;
        self.wins.insert(id, Win { id, mint, whale: user, trig_slot: lo.saturating_sub(1), en_slot: hi, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        let l = &mut self.pf1;
        l.wins.insert(id, PWin { mint, en_slot: hi, cap: hi });
        l.by_mint.insert(mint, id);
        l.ids.insert(id, Story { payer: user, c: lo.saturating_sub(1), raw: 0.0, size, exit, sell: None, sent: 0, end: None, fill: None, l: Land68::default(), ext: true, m2: false, l1: false, ks: false, m3: false });
        l.ids_q.push_back(id);
        id
    }
    /// dip81: ARM an LC1 LIVE window on this machinery (ps81_lc1): armed slots l.lo ..= l.hi, its size, the sell `exit` slots after the
    /// landing. The sender reads it from Shared.lc1 (never sh.pf1 / sh.m2: LC1's own send path, ps81_lc1::send_pass)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pf1_arm_lc1(&mut self, mint: Pk, l: ps81_lc1::L1W, d: ps81_lc1::Dyn, vsol: u64, vtok: u64, fr: f64, pos: (u64, u32, i32), launch: Launch, size: u64, exit: u64, k: u32) -> u64 {
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        self.launches.insert(mint, launch.clone());
        // the sender's registry FIRST (the sender must never see this window without it: it would take another path)
        self.sh.lc1.put(id, l, d);
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot: l.hi, vsol, vtok, fr, pos, pace: pl::Pace::new(st_ns, k as u64, slot_ns), n: 0, done: false,
            spend: size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        let user = self.user;
        self.wins.insert(id, Win { id, mint, whale: user, trig_slot: l.lo.saturating_sub(1), en_slot: l.hi, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        let open: FxHashSet<u64> = self.pos.values().map(|x| x.w).collect();
        let p = &mut self.pf1;
        p.wins.insert(id, PWin { mint, en_slot: l.hi, cap: l.hi });
        p.by_mint.insert(mint, id);
        p.ids.insert(id, Story { payer: user, c: l.lo.saturating_sub(1), raw: 0.0, size, exit, sell: None, sent: 0, end: None, fill: None, l: Land68::default(), ext: true, m2: false, l1: true, ks: false, m3: false });
        p.ids_q.push_back(id);
        let mut n = 0;
        while p.ids_q.len() > IDS && n < 64 {
            n += 1;
            let Some(o) = p.ids_q.pop_front() else { break };
            if p.wins.contains_key(&o) || open.contains(&o) { p.ids_q.push_back(o); continue; }
            p.ids.remove(&o);
        }
        id
    }
    /// dip82: ARM a KESTREL LIVE window on this machinery (ps82_kestrel): slots k.lo (the create slot) ..= k.hi (its deadline), its size, the
    /// sell `exit` slots after the landing. The sender reads it from Shared.kes (never sh.pf1 / sh.m2 / sh.lc1: KESTREL's own send path)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pf1_arm_kes(&mut self, mint: Pk, k: ps82_kestrel::KW, vsol: u64, vtok: u64, fr: f64, pos: (u64, u32, i32), launch: Launch, size: u64, exit: u64, tries: u32) -> u64 {
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        self.launches.insert(mint, launch.clone());
        // the sender's registry FIRST (the sender must never see this window without it: it would take another path)
        self.sh.kes.put(id, k);
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot: k.hi, vsol, vtok, fr, pos, pace: pl::Pace::new(st_ns, tries as u64, slot_ns), n: 0, done: false,
            spend: size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        let user = self.user;
        self.wins.insert(id, Win { id, mint, whale: user, trig_slot: k.lo, en_slot: k.hi, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        let open: FxHashSet<u64> = self.pos.values().map(|x| x.w).collect();
        let p = &mut self.pf1;
        p.wins.insert(id, PWin { mint, en_slot: k.hi, cap: k.hi });
        p.by_mint.insert(mint, id);
        p.ids.insert(id, Story { payer: user, c: k.lo, raw: 0.0, size, exit, sell: None, sent: 0, end: None, fill: None, l: Land68::default(), ext: true, m2: false, l1: false, ks: true, m3: false });
        p.ids_q.push_back(id);
        let mut n = 0;
        while p.ids_q.len() > IDS && n < 64 {
            n += 1;
            let Some(o) = p.ids_q.pop_front() else { break };
            if p.wins.contains_key(&o) || open.contains(&o) { p.ids_q.push_back(o); continue; }
            p.ids.remove(&o);
        }
        id
    }
    /// dip78: ARM an MC2 LIVE window on this machinery (ps78_mc2): armed slots lo ..= hi, its size, the sell `exit` slots after the landing.
    /// The sender reads it from Shared.m2 (never sh.pf1: MC2's own send path, ps78_mc2::send_try); `k` = the pace until its first slot.
    /// Its story is pruned with PF1's (ended windows without an open position)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pf1_arm_mc2(&mut self, mint: Pk, lo: u64, hi: u64, vsol: u64, vtok: u64, fr: f64, pos: (u64, u32, i32), launch: Launch, size: u64, exit: u64, k: u32) -> u64 {
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        self.launches.insert(mint, launch.clone());
        // the sender's registry FIRST (the sender must never see this window without it: it would take another path)
        self.sh.m2.put(id, ps78_mc2::M2W { probe: false, lo });
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot: hi, vsol, vtok, fr, pos, pace: pl::Pace::new(st_ns, k as u64, slot_ns), n: 0, done: false,
            spend: size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        let user = self.user;
        self.wins.insert(id, Win { id, mint, whale: user, trig_slot: lo.saturating_sub(1), en_slot: hi, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        let open: FxHashSet<u64> = self.pos.values().map(|x| x.w).collect();
        let l = &mut self.pf1;
        l.wins.insert(id, PWin { mint, en_slot: hi, cap: hi });
        l.by_mint.insert(mint, id);
        l.ids.insert(id, Story { payer: user, c: lo.saturating_sub(1), raw: 0.0, size, exit, sell: None, sent: 0, end: None, fill: None, l: Land68::default(), ext: true, m2: true, l1: false, ks: false, m3: false });
        l.ids_q.push_back(id);
        let mut n = 0;
        while l.ids_q.len() > IDS && n < 64 {
            n += 1;
            let Some(o) = l.ids_q.pop_front() else { break };
            if l.wins.contains_key(&o) || open.contains(&o) { l.ids_q.push_back(o); continue; }
            l.ids.remove(&o);
            self.sp63.trig.remove(&o);
        }
        id
    }
    /// dip68: an MC1 window's last slot moves (a fire inside it)
    pub(super) fn pf1_ext_extend(&mut self, id: u64, hi: u64) {
        let Some(x) = self.pf1.wins.get_mut(&id) else { return };
        x.en_slot = hi; x.cap = hi;
        if let Some(x) = self.wins.get_mut(&id) { x.en_slot = hi; }
        let mut g = self.sh.wins.lock().unwrap();
        if let Some(sw) = g.iter_mut().find(|s| s.id == id) { sw.en_slot = hi; }
    }

    /// ONE TRADE of the executed feed (on_exec, in chain order, before the windows' price update): the paper windows' tape and their
    /// creator's first sell; a live window's first sell moves its last slot (first sell + pf1_after_sell) and sets its tx_behind trigger
    pub(super) fn pf1_trade(&mut self, slot: u64, idx: u32, e: &arbx::dip::TradeEvent) {
        if !self.pf1.follows() || e.user == self.user { return; }
        let Some(p) = self.pf1.paper.get_mut(&e.mint) else { return };
        let cr = p.pw.sell.is_none() && p1::is_creator_sell(e, &p.creator, &p.cuser);
        if !p.pw.trade(slot, idx, e, cr) { return; }
        let (c, rule, w) = (p.c, p.rule, p.w);
        let Some(id) = w.filter(|id| self.pf1.wins.contains_key(id)) else { return };
        let en = rule.last(c, Some(slot));
        if let Some(x) = self.pf1.wins.get_mut(&id) { x.en_slot = x.en_slot.min(en); }
        if let Some(s) = self.pf1.ids.get_mut(&id) { s.sell = Some((slot, idx)); }
        if let Some(x) = self.wins.get_mut(&id) { x.en_slot = x.en_slot.min(en); }
        { let mut g = self.sh.wins.lock().unwrap(); if let Some(sw) = g.iter_mut().find(|s| s.id == id) { sw.en_slot = sw.en_slot.min(en); } }
        // THE PART 2 HOOK: tx_behind against the creator's first sell
        self.sp63.trig.insert(id, (slot, idx));
    }

    /// the paper windows whose tape is complete (or every one: the run's end): pf1_paper
    fn pf1_paper_due(&mut self, slot_now: u64, all: bool) {
        let due: Vec<Pk> = self.pf1.paper.iter().filter(|(_, p)| all || p.pw.due(slot_now, &p.rule, p.exit)).map(|(m, _)| *m).collect();
        for m in due {
            let Some(p) = self.pf1.paper.remove(&m) else { continue };
            let sizes = [p.size as f64 / 1e9, 1.0];
            let cells = p.pw.cells(&sizes, p.drop, p.exit);
            let st = &mut self.pf1.st;
            st.paper_n += 1;
            if p.pw.sell.is_some() { st.paper_sell += 1; }
            if let Some(c10) = cells.iter().find(|c| c.row == 10 && c.size == sizes[0] && c.fill) { st.paper_fill10 += 1; for i in 0..3 { st.paper_sum10[i] += c10.pnl[i]; } }
            let result = if p.pw.sell.is_some() { "sell" } else if all { "run_end" } else { "no_sell" };
            self.rec(serde_json::json!({"ev": "pf1_paper", "kind": "pf1", "paper": p.id, "w": p.w, "mint": b58(&m), "payer": b58(&p.payer), "create_slot": p.c, "raw": p.raw, "tau": p.tau,
                "result": result, "first_sell": p.pw.sell.map(|s| s.json()), "age": p.pw.sell.map(|s| s.slot - p.c), "ref_vsol": p.pw.sell.map(|s| s.vs_before / 1e9), "drop": p.drop, "exit": p.exit,
                "sizes": sizes, "fills": p1::cells_json(&cells), "t": arbx::feeds::clock::now_ns()}));
        }
    }

    /// disarm(): a PF1 window ended: its record pf1_window_end and the disarm record's part (None: not one)
    pub(super) fn pf1_end(&mut self, id: u64, why: &'static str) -> Option<serde_json::Value> {
        let w = self.pf1.wins.remove(&id)?;
        if self.pf1.by_mint.get(&w.mint) == Some(&id) { self.pf1.by_mint.remove(&w.mint); }
        self.sh.pf1.del(id);
        let s = self.pf1.ids.get_mut(&id)?;
        // dip68: an MC1 window: its end is MC1's (mc1_live_end with the same honest landing), PF1's counts untouched
        // dip78: an MC2 window likewise (mc2_live_end)
        if s.ext {
            let why = match why { "expired" => "max_slots", "filled" => "fill", x => x };
            s.end = Some(why);
            let l68 = std::mem::take(&mut s.l);
            let (sent, lo, m2, l1, ks, m3) = (s.sent, s.c + 1, s.m2, s.l1, s.ks, s.m3);
            // dip82: a KESTREL window's armed slots start at the create slot itself
            let lo = if ks { s.c } else { lo };
            let land = land68(&l68, lo, w.en_slot.min(self.sh.cur_slot().max(lo)), self.sp63.exec_slot.saturating_sub(1), None);
            let _ = self.sh.pf1.wsk_take(id);
            if ks { self.kes_end(id, why, land); } else if l1 { self.lc1_end(id, why, land); } else if m2 { self.mc2_end(id, why, land); } else if m3 { self.mc3_end(id, why, land); } else { self.mc68_end(id, why, land); }
            return Some(serde_json::json!({"end": why, "sent": sent, "last_slot": w.en_slot}));
        }
        let why = match why { "expired" => if s.sell.is_some() && w.en_slot < w.cap { "after_sell" } else { "max_slots" }, "filled" => "fill", x => x };
        s.end = Some(why);
        let (sent, sell, c, raw) = (s.sent, s.sell, s.c, s.raw);
        // dip68 PF2: the window's landing story leaves with its end (a late landing is not the window's any more)
        let l68 = std::mem::take(&mut s.l);
        *self.pf1.st.ends.entry(why).or_default() += 1;
        let j = serde_json::json!({"create_slot": c, "raw": raw, "last_slot": w.en_slot, "first_sell": sell.map(|x| [x.0, x.1 as u64]), "end": why, "sent": sent});
        let cur = self.sh.cur_slot();
        let mut r = serde_json::json!({"ev": "pf1_window_end", "kind": "pf1", "w": id, "mint": b58(&w.mint), "why": why, "create_slot": c, "last_slot": w.en_slot, "slot": cur,
            "first_sell": sell.map(|x| [x.0, x.1 as u64]), "sent": sent, "t": arbx::feeds::clock::now_ns()});
        // dip68 PF2: the honest landing (new fields): the armed slots create + 1 .. the last slot (or the slot now, an earlier end), judged through
        // the executed feed's last complete slot; the window's rate skips / not-sent intents by reason
        let (lo, hi) = (p1::WinRule::first(c), w.en_slot.min(cur.max(p1::WinRule::first(c))));
        let land = land68(&l68, lo, hi, self.sp63.exec_slot.saturating_sub(1), sell);
        let (rsk, nsent) = self.sh.pf1.wsk_take(id);
        let pf2 = l68.sp.as_ref().is_some_and(|n| self.snap63().file.get(n).is_some_and(|p| p.lean_only));
        if pf2 { self.line(pf2_line(id, &w.mint, why, &land, &rsk, l68.sp.as_deref().unwrap_or("?"))); }
        r["land"] = land;
        r["rate_skip"] = serde_json::json!(rsk);
        r["not_sent"] = serde_json::json!(nsent);
        if let Some(n) = &l68.sp { r["sp"] = (**n).into(); }
        self.rec(r);
        Some(j)
    }

    /// drain_atts: a registered PF1 try (its own counts; dip68 PF2: its send slot and profile while the window is armed)
    pub(super) fn pf1_att(&mut self, a: &Att) {
        if self.pf1_ks(a.w) { self.kes_att(a); } else if self.pf1_l1(a.w) { self.lc1_att(a); } else if self.pf1_m2(a.w) { self.mc2_att(a); } else if self.pf1_m3(a.w) { self.mc3_att(a); } else if self.pf1_ext(a.w) { self.mc68_att(a); }
        let live = self.pf1.wins.contains_key(&a.w);
        if let Some(s) = self.pf1.ids.get_mut(&a.w) {
            s.sent += 1;
            if live {
                *s.l.sent.entry(a.slot).or_default() += 1;
                if s.l.sp.is_none() { if let Some(st) = a.sp.as_ref().filter(|x| !x.base) { s.l.sp = Some(st.sp.clone()); } }
            }
        }
    }
    /// dip68 PF2: a lean setup of a live PF1 window (pssend63::setup_reg63): its profile, for the window end (a setup is not a try)
    pub(super) fn pf1_setup_sp(&mut self, w: u64, sp: &Arc<str>) {
        if !self.pf1.wins.contains_key(&w) { return; }
        if let Some(s) = self.pf1.ids.get_mut(&w) { if s.l.sp.is_none() { s.l.sp = Some(sp.clone()); } }
    }
    /// dip68 PF2: one of a live PF1 window's tries LANDED (on_arrival: failed, `idx` from the feed's side channel; pf1_fill: filled)
    pub(super) fn pf1_landed(&mut self, w: u64, slot: u64, idx: Option<u64>, filled: bool) {
        if !self.pf1.wins.contains_key(&w) { return; }
        if let Some(s) = self.pf1.ids.get_mut(&w) { if s.l.lands.len() < LANDS_MAX { s.l.lands.push((slot, idx.map(|i| i as u32), filled)); } }
    }
    /// resolve(): a PF1 try's result (the T2 per-path tables never see it)
    pub(super) fn pf1_resolved(&mut self, att: &Att, res: &str) { if self.pf1_ks(att.w) { self.kes_resolved(att, res); return; } if self.pf1_l1(att.w) { self.lc1_resolved(att, res); return; } if self.pf1_m2(att.w) { self.mc2_resolved(res); return; } if self.pf1_m3(att.w) { self.mc3_resolved(res); return; } if self.pf1_ext(att.w) { self.mc68_resolved(res); return; } if res != "ok" && res != "unseen" { self.pf1.st.failed += 1; } }
    /// a landed FAILED PF1 try's fee / a PF1 window's setup / close fee: PF1's own budgets (never the run's 24 h fee budget)
    pub(super) fn pf1_fee(&mut self, fee: u64, t_ns: u64) {
        self.pf1.st.fee_failed += fee;
        let unix = if t_ns > 1_000_000_000_000_000_000 { t_ns / 1_000_000_000 } else { unix_now() };
        let o = self.pf1.c.on_fee(fee, day_of(unix));
        self.pf1_emit(o);
    }
    /// tick: a PF1 try's landing record ("kind": "pf1")
    pub(super) fn pf1_land_rec(&self, r: &mut serde_json::Value, l: &Land) { if self.pf1_w(l.att.w) && !self.pf1_ext(l.att.w) { r["kind"] = "pf1".into(); } }

    /// fill_inner: a PF1 try filled: its counts, its budget, where it landed behind the creator's first sell
    pub(super) fn pf1_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64, window_open: bool) -> Option<serde_json::Value> {
        if !self.pf1_w(att.w) { return None; }
        self.pf1_landed(att.w, t.s, Some(t.i as u64), true);
        if self.pf1_ks(att.w) { return self.kes_fill(att, t, fee); }
        if self.pf1_l1(att.w) { return self.lc1_fill(att, t, fee); }
        if self.pf1_m2(att.w) { return self.mc2_fill(att, t, fee); }
        if self.pf1_m3(att.w) { return self.mc3_fill(att, t, fee); }
        if self.pf1_ext(att.w) { return self.mc68_fill(att, t, fee); }
        let s = self.pf1.ids.get(&att.w)?.clone();
        let st = &mut self.pf1.st;
        st.fills += 1;
        if !window_open { st.late_fills += 1; }
        let tb = match s.sell { Some((ss, si)) if ss == t.s && t.i > si => Some((t.i - si - 1) as u64), _ => None };
        match (s.sell, tb) { (_, Some(x)) => st.tb.push(x), (Some(_), None) => st.next_slot += 1, (None, None) => st.no_sell_fill += 1 }
        let j = serde_json::json!({"create_slot": s.c, "raw": s.raw, "first_sell": s.sell.map(|x| [x.0, x.1 as u64]), "tx_behind_sell": tb, "slot": t.s, "idx": t.i, "slots_after_create": t.s - s.c,
            "lim": att.lim, "p_pre": t.p_pre(), "fee": fee, "tip": att.tip, "path": att.path});
        if let Some(x) = self.pf1.ids.get_mut(&att.w) { x.fill = Some(j.clone()); }
        Some(j)
    }
    /// fill_inner's end: a PF1 fill's budget (after its records: a budget reached ends the other PF1 windows "pf1_mode")
    pub(super) fn pf1_fill_budget(&mut self) {
        let o = self.pf1.c.on_fill(day_of(unix_now()));
        self.pf1_emit(o);
    }
    /// the one-position count for the sender (after a fill / a close)
    pub(super) fn pf1_pos_sync(&mut self) {
        let n = self.pos.values().filter(|p| self.pf1.is_win(p.w) && !self.pf1_ext(p.w)).count() as u64;
        self.sh.pf1.open_pos.store(n, Ordering::Relaxed);
        self.mc68_pos_sync();
        if !self.mc2.live.is_empty() { self.mc2_pos_sync(); }
        if !self.lc1.lw.is_empty() { self.lc1_pos_sync(); }
        if !self.kes.lw.is_empty() { self.kes_pos_sync(); }
        if !self.mc3.live.is_empty() { self.mc3_pos_sync(); }
    }
    pub(super) fn pf1_exit_note(&mut self, w: u64, why: &'static str) { if self.pf1_ks(w) { self.kes_exit_note(w, why); return; } if self.pf1_l1(w) { self.lc1_exit_note(w, why); return; } if self.pf1_m2(w) { self.mc2_exit_note(w, why); return; } if self.pf1_m3(w) { self.mc3_exit_note(w, why); return; } if self.pf1_ext(w) { self.mc68_exit_note(w, why); return; } if self.pf1.is_win(w) { *self.pf1.st.exits.entry(why).or_default() += 1; } }
    /// close_pos: a PF1 position is done
    pub(super) fn pf1_close(&mut self, p: &PPos, sold: bool) {
        if !self.pf1_w(p.w) { return; }
        if self.pf1_ks(p.w) { self.kes_close_pos(p, sold); self.pf1_pos_sync(); return; }
        if self.pf1_l1(p.w) { self.lc1_close_pos(p, sold); self.pf1_pos_sync(); return; }
        if self.pf1_m2(p.w) { self.mc2_close_pos(sold); self.pf1_pos_sync(); return; }
        if self.pf1_m3(p.w) { self.mc3_close(sold); self.pf1_pos_sync(); return; }
        if self.pf1_ext(p.w) { self.mc68_close(sold); self.pf1_pos_sync(); return; }
        self.pf1.st.closed += 1;
        if !sold { self.pf1.st.unsold += 1; }
        self.pf1_pos_sync();
    }

    /// the status tick: the "PF1 status:" line (nothing until a PF1 key was in the control file)
    pub(super) fn pf1_status(&mut self) {
        if !self.pf1.c.used { return; }
        let day = day_of(unix_now());
        let (sent, dry) = (self.sh.pf1.sent.load(Ordering::Relaxed), self.sh.pf1.dry.load(Ordering::Relaxed));
        let line = {
            let l = &self.pf1;
            let st = &l.st;
            let mut tb = st.tb.clone(); tb.sort_unstable();
            let nf = (st.tb.len() as u64 + st.next_slot).max(1) as f64;
            let med = if tb.is_empty() { "-".to_string() } else { tb[tb.len() / 2].to_string() };
            let le = |x: u64| st.tb.iter().filter(|v| **v <= x).count() as f64 / nf * 100.0;
            let skips: FxHashMap<&'static str, u64> = self.sh.pf1.skips.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let mut sk: Vec<(&&str, &u64)> = skips.iter().collect(); sk.sort();
            let age = l.c.table.as_ref().map_or("none".to_string(), |t| format!("{} s (last_slot {})", t.age_s(unix_now()), t.last_slot));
            format!("PF1 status: mode {}{} | creates {} (failed {}) scored {} would-arm {} arms paper {} live {} | windows open {} paper open {} | tries {} dry {} | fills {} (late {}) landing tx_behind median {} <=10 {:.0}% <=30 {:.0}% next-slot {} no-sell {} | paper rows {} (sold {}, row 10 fills {} sum x1.0/x0.8/x0.6 {:+.4}/{:+.4}/{:+.4} SOL) | real P&L {:+.4} SOL ({} results) closed {} unsold {} | {} | payer table age {} | model {}{}{}{}",
                l.c.mode.s(), if l.c.held && l.c.mode != Mode::Live { " (live HELD)" } else { "" }, st.creates, st.failed_creates, st.scored, st.would, st.arms_paper, st.arms_live,
                l.wins.len(), l.paper.len(), sent, dry, st.fills, st.late_fills, med, le(10), le(30), st.next_slot, st.no_sell_fill,
                st.paper_n, st.paper_sell, st.paper_fill10, st.paper_sum10[0], st.paper_sum10[1], st.paper_sum10[2], st.realized as f64 / 1e9, st.rz_n, st.closed, st.unsold,
                l.c.keys_line(day), age, l.c.model.as_ref().map_or("none".to_string(), |m| format!("{} ({})", m.id, m.name)),
                if st.why.is_empty() { String::new() } else { format!(" | why {:?}", st.why) }, if st.gate.is_empty() { String::new() } else { format!(" | gates {:?}", st.gate) },
                if sk.is_empty() { String::new() } else { format!(" | not sent {}", sk.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) })
        };
        self.line(line);
    }

    /// run_end.pf1 (None until a PF1 key was in the control file)
    pub fn pf1_json(&self) -> Option<serde_json::Value> {
        let l = &self.pf1;
        if !l.c.used { return None; }
        let st = &l.st;
        let mut j = l.c.json(day_of(unix_now()));
        let mut tb = st.tb.clone(); tb.sort_unstable();
        j["counts"] = serde_json::json!({"creates": st.creates, "failed_creates": st.failed_creates, "scored": st.scored, "would_arm": st.would, "arms_paper": st.arms_paper, "arms_live": st.arms_live,
            "why": st.why, "gates": st.gate, "window_ends": st.ends, "tries": self.sh.pf1.sent.load(Ordering::Relaxed), "dry": self.sh.pf1.dry.load(Ordering::Relaxed),
            "not_sent": self.sh.pf1.skips.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, v)| (k.to_string(), serde_json::json!(v))).collect::<serde_json::Map<_, _>>(),
            "fills": st.fills, "late_fills": st.late_fills, "failed": st.failed, "fee_failed": st.fee_failed, "tx_behind": tb, "next_slot": st.next_slot, "no_sell_fills": st.no_sell_fill,
            "exits": st.exits, "closed": st.closed, "unsold": st.unsold, "realized": st.realized, "realized_n": st.rz_n,
            "paper": {"rows": st.paper_n, "sold": st.paper_sell, "row10_fills": st.paper_fill10, "row10_sum": st.paper_sum10, "open": l.paper.len()}, "seen_creates": l.seen.n});
        Some(j)
    }

    /// the run's end (PsLive::finish): the paper windows still open are written with the tape so far
    pub(super) fn pf1_finish(&mut self) { if !self.pf1.paper.is_empty() { self.pf1_paper_due(u64::MAX, true); } }
}

#[cfg(test)]
#[path = "dip63_pf1_tests.rs"]
mod dip63_pf1_tests;

#[cfg(test)]
#[path = "dip68_pf2_tests.rs"]
mod dip68_pf2_tests;

/// dip68 PF2: the window-end line of a window on a "lean_only" profile (PF2 = PF1 on the PF2 recipe; display only)
fn pf2_line(id: u64, mint: &Pk, why: &str, land: &serde_json::Value, rsk: &BTreeMap<&'static str, u64>, sp: &str) -> String {
    let u = |k: &str| land[k].as_u64().unwrap_or(0);
    let f = &land["first"];
    let first = if f.is_null() { match land["first_judged"].as_bool() { None => "no sell".to_string(), Some(true) => "none landed after the sell (judged)".to_string(),
            Some(false) => "none seen yet (the sell's slot not complete)".to_string() } }
        else { match f["tx_behind"].as_u64() { Some(t) => format!("{t} tx behind the sell{}", if f["filled"] == true { " (filled)" } else { "" }), None => format!("{} slot(s) after the sell", f["slots_after"]) } };
    let rs: u64 = rsk.values().sum();
    format!("  PF2 WINDOW END w{id} {} {why} [{sp}] | armed slots {} (judged) landed {} = {}/slot, empty {} | sent {} in {} of {} slots (holes {}) | first landed after the sell: {first} | rate_skip {rs}{}",
        b58(mint), u("slots"), u("landed"), land["per_slot"], u("empty"), u("sent"), u("sent_slots"), u("sent_slots") + u("unsent"), u("unsent"),
        if rsk.is_empty() { String::new() } else { format!(" ({})", rsk.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", ")) })
}
