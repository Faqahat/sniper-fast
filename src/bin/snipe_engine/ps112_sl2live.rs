// =====================================================================================================================
// dip111 SELLER2 ("sl2"), THE SENDING PART: the tries of its picks, the position's exit, the caps, the hot switches. The scores, the ranking and the log: ps111_sl2.rs.
// It is SELLER's way of trading (ps101_sl1live.rs tells it whole: the guard with the holder's balance, the fixed limit, the sender's function `send_try` itself, the
// quiet exit) with its own keys, its own counts and its own caps file; what differs stands here.
// "sl2": "live" WORKS ONLY when all of this is so, else it is refused aloud and runs as log: the control file itself says "sl2_size", "sl2_loss_cap" and "sl2_fee_cap"
// ("off" and "table" are said too); CROWDEXIT is live; the re-arm path, the holders' balances and the one-position rule are on; the caps file is whole and no cap is
// reached; and the file said "log" before (a "live" at the first read, from "off", or after a cap, is HELD: write "log", then "live").
// WARMING UP: with the files not loaded yet, or the coins of the last 300 slots not seen from their birth, a "live" waits, says why and how long, and goes live by itself.
//
// WHO GOES FIRST
//   T2 / RA / BOTH   as against SELLER: their window on the coin ends ours ("superseded"), no pick on a coin they hold, wait for or look at. ONE POSITION IN ALL.
//   SELLER (live)    its own picks stand first in the ranking and are its to buy: a coin-slot SELLER took is not ours; its pick on our coin ends our window ("seller_first"),
//                    so do its tries on another coin; while tries of its can still land on another coin nothing of ours goes out. SELLER never waits for us, and none of
//                    its tries, lanes, fees changes. SELLER on log or off: "sl2_own" says what happens to its picks (ps111_sl2.rs)
//   OFFERS           best first; one that cannot be tried for a reason of its own (his balance, the blocklist, the coin just sold ..) lets the next one in
// EVERY KEY IS READ WHILE IT RUNS (every 10 s, one line old -> new). No try and no sale is lost by a change: a coin-slot that was given out keeps the limit, B and number
// of tries it was given with; what the next pick gets is the new number. A smaller size never signs with the old one: picks on a window opened with more wait until that
// window has lapsed. sl2_quiet counts at once, for a coin that is held too; a shorter sl2_hold too, a longer one for the next buy. "log" / "off" while a coin is held: no
// new buy, the coin is sold by the same rules.
// KEYS     sl2_k 8 (tries a slot without a send plan's number) · sl2_max_tries 20 (1 .. 48: never more, whatever the plan says) · sl2_start_ms 160 · sl2_gap_ms 0 ·
//          sl2_deadline_slots 0 (1: the tries of slot s are good for s + 1 too) · sl2_quiet 2 · sl2_hold 25 · sl2_max_fills 60 · sl2_fee_cap 0.30 · sl2_loss_cap 0.50 (each
//          of these three also "off") · sl2_loss_from sum | peak · sl2_cu_price 0 (the run's) · sl2_ra_look skip | try · sl2_yield ra | own · sl2_inflight free | wait ·
//          sl2_give_way true (while T2, RA or BOTH has an armed window: more than 13 tries a slot fall back to 8) | false | 0 .. 13 (then: at most so many of any slot; 0 = the slot is left to them) · sl2_plan_cell auto | sl1 | off (which cell of the send
//          plan: "sl2", else "sl1", else today's routes) · sl2_blocklist live | log
// RECORDS  presend_live_arm / presend_attempt / _fill / _exit / _realized of kind "sl2", sl2_slot (each coin-slot given to the sender), sl2_skip, sl2_budget, sl2_caps,
//          sl2_live_status each minute; run_end dip111_seller2.live
// =====================================================================================================================
use super::ps101_sl1live::{cap_said, guard, Wn};
use super::ps111_sl2::{Said2, K_MODE};
use super::ps55_mh1::M3;
use super::ps90_x::{self as x90, XKeys, SL2};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::seller::two::book::Pick2;
use arbx::seller::two::pick::SAME_COIN;
use arbx::seller_live::{Caps, Quiet, Shot, Shots};
use arbx::seller_paper::{SELL_AT, START_MAX};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, AtomicU8};

// ---------------------------------------------------------------------------------------------------------------- the keys
/// the keys the sender reads at every pass (beside the windows: `Sh47::sl2`)
#[derive(Default)]
pub struct Sw2 { pub max_tries: AtomicU32, pub give_way: AtomicU32, pub cell: AtomicU8, pub bl_log: AtomicBool, /// coin-slots cut to fewer tries for another arm's window
    pub gave_way: AtomicU64, pub bl_would: AtomicU64 }
use arbx::seller::two::load::give_to;
impl Sw2 {
    /// the number of tries of a slot whose own number is `own` and the plan's `plan`; None: its own
    pub fn tries(&self, own: u32, plan: Option<u32>, others: bool) -> Option<u32> {
        let m = match self.max_tries.load(Ordering::Relaxed) { 0 => 20, m => m };
        let mut n = plan.unwrap_or(own).min(m);
        // (0: the number stays, `cut` takes every try away for as long as the other window is there)
        if let Some(t) = give_to(self.give_way.load(Ordering::Relaxed), n).filter(|t| others && *t > 0) { n = t; self.gave_way.fetch_add(1, Ordering::Relaxed); }
        (n != own).then_some(n)
    }
    /// a try of a slot that began with more: another arm's window came up while its tries went out
    pub fn cut(&self, sent: u32, of: u32, others: bool) -> bool {
        let Some(t) = give_to(self.give_way.load(Ordering::Relaxed), of).filter(|t| others && sent > *t) else { return false };
        if sent == t + 1 { self.gave_way.fetch_add(1, Ordering::Relaxed); }
        true
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Clone, Copy)]
struct Cv { v: u64, t: u64, fr: f64, pos: (u64, u32, i32) }
struct Wm { id: u64, mint: Pk, sh: Arc<Wn>, who: VecDeque<(u64, Pk, Pk, u64)> }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub slots_offered: u64, pub picks: u64, pub slots: u64, pub skips: BTreeMap<&'static str, u64>, pub sales: u64, pub yields: u64, pub cap_errs: u64, pub bl_would: u64 }
#[derive(Default)]
pub struct Lv2 {
    /// the arm trades (dry: builds) now; it has been live in this run (its hooks run on: positions, results)
    pub on: bool, pub run: bool, /// "live" needs the word "log" first
    pub held: bool, /// the file says "live" (it may be held, refused, or warming up)
    pub asked: bool, pub said: Option<String>, pub caps: Option<Caps>, pub caps_path: Option<String>, wtx: Option<crossbeam_channel::Sender<Caps>>, werr: Arc<Mutex<Option<String>>>,
    cur: FxHashMap<Pk, Cv>, win: Option<Wm>, pub(super) last: Option<(Pk, u64)>, q: BTreeMap<u64, (Pk, Quiet)>, wanted: Option<Pk>, clock: u64, status_at: Option<Instant>, pub n: Cnt, pub unset: Vec<&'static str>, read: VecDeque<u64>,
    /// a coin's last slot a try of ours can still land in (apart from the engine's `quiet` with "free"); the coins we sold and when
    out: FxHashMap<Pk, u64>, sold: VecDeque<(Pk, u64)>, peak_said: bool, pub(super) asked_at: Option<Instant>,
}
/// a pick that is not tried: why, a detail, the next offer may have the slot
type No2 = (&'static str, Option<&'static str>, bool);

impl PsLive {
    /// why "sl2": "live" cannot be in this run (None: it can). The caps file is opened here
    fn sl2_lv_no(&mut self) -> Option<String> {
        if !self.sl2.lv.unset.is_empty() { return Some(format!("live needs its money written in the control file: {} (no defaults for money)", self.sl2.lv.unset.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if !self.cfg.rearm.on { return Some("live needs --presend-live-rearm on (its window and position are on that path)".into()); }
        if self.d43.book.is_none() { return Some("live needs --presend-live-tbal on (the holders' real balances)".into()); }
        if !self.cfg.one_position { return Some("live needs the one-position rule (--presend-live-one-position on)".into()); }
        if !self.cfg.dry && !self.cx68.is_live() { return Some("live needs CROWDEXIT live first (its start checks our guard program for this wallet)".into()); }
        // dip112 (held: it must not go live by itself the moment SWEEP leaves live)
        if self.sw1.lv.on { self.sl2.lv.held = true; return Some("SWEEP is live: the two are never live together. Put \"sw1\" to log, then write \"sl2\" log and live again".into()); }
        // dip114
        if self.sl3.lv.on { self.sl2.lv.held = true; return Some("SELLER 3 is live: the two are never live together. Put \"sl3_mode\" to log, then write \"sl2\" log and live again".into()); }
        if self.sl2.lv.caps.is_none() {
            let Some(p) = self.sl2.lv.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.sl2caps"))) else { return Some("live needs --dip-log (its caps file is kept beside it)".into()) };
            match Caps::start(&p) {
                Ok(c) => {
                    self.rec(serde_json::json!({"ev": "sl2_caps", "path": p, "start": c.starts, "fills": c.fills, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "t": now_ns()}));
                    self.line(format!("  SELLER2 caps of this run (engine start {}): {} fills, {:.4} SOL fees, {:+.4} SOL realized{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9, if c.orphan > 0 { format!(", {:.3} SOL in positions an earlier engine left open (count as lost)", c.orphan as f64 / 1e9) } else { String::new() }));
                    self.sl2.lv.caps = Some(c); self.sl2.lv.caps_path = Some(p);
                }
                Err(e) => return Some(format!("its caps file: {e}")),
            }
        }
        self.sl2_lv_peak();
        let k = self.sl2.k.l.caps();
        let size = self.sl2_size_max();
        let hit = self.sl2.lv.caps.as_ref().and_then(|c| c.over(&k, size));
        if hit.is_some() { self.sl2.lv.held = true; }
        hit.map(|(w, what)| format!("a cap of the run is reached: {} ({what})", ren(w)))
    }
    /// the most one of its buys can cost now (lamports): the size (or the table's biggest) under the upper bound and the run's per-buy cap
    fn sl2_size_max(&self) -> u64 { let k = &self.sl2.k; ((k.size.unwrap_or(f64::MAX).min(k.size_max) * 1e9).round() as u64).min(self.cfg.size_cap) }
    /// what a "live" waits for by itself (None: ready): the files, the coins of the last 300 slots
    pub(super) fn sl2_lv_warming(&self) -> Option<String> {
        let sh = &self.sl2.sh;
        let (o, t) = (Ordering::Acquire, sh.closed.load(Ordering::Acquire));
        if self.sl2.dead { return Some("its thread died: off for this run".into()); }
        if !sh.ready.load(o) { return Some("its files are not loaded yet (the lines \"SL2 .. NOT loaded\" say what is missing)".into()); }
        let w = sh.warm.load(o);
        (t < w).then(|| { let n = w - t; let us = super::ps111_sl2::slot_us(); format!("warming up: the coins of the last {} slots are not all seen yet, {n} slots left (about {} s)", super::ps111_sl2::WARM, (n * us).div_ceil(1_000_000)) })
    }
    fn sl2_lv_peak(&mut self) {
        if !self.sl2.k.l.peak || self.sl2.lv.peak_said { return; }
        let Some(c) = self.sl2.lv.caps.as_mut() else { return };
        let (had, best, starts) = (std::mem::replace(&mut c.keep, true), c.best, c.starts);
        self.sl2.lv.peak_said = true;
        if !had { self.sl2_lv_save(); }
        self.rec(serde_json::json!({"ev": "sl2_loss_from", "from": "peak", "best": best, "known": had || starts <= 1, "start": starts, "t": now_ns()}));
        self.line(format!("  SELLER2 loss cap counts from the run's best point: {:+.4} SOL now{}", best as f64 / 1e9, if had || starts <= 1 { "" } else { " (NOT KNOWN before this engine start)" }));
    }
    /// the mode the keys ask for (None: a word that is no mode: what runs goes on) -> (the mode that runs, a refusal to say)
    pub(super) fn sl2_lv_want(&mut self, want: Option<M3>) -> (M3, Option<String>) {
        let want = match want { Some(m) => m, None if self.sl2.lv.asked => M3::Live, None => return (self.sl2.mode, None) };
        // live is reached from a running log only
        if want == M3::Live && self.sl2.mode == M3::Off { self.sl2.lv.held = true; }
        self.sl2.lv.asked = want == M3::Live;
        if want != M3::Live { self.sl2.lv.held = false; self.sl2.lv.said = None; return (want, None); }
        let no = self.sl2_lv_no().or_else(|| self.sl2.lv.held.then(|| "a live at the first read, from off, or after a cap, is HELD: write \"log\", then \"live\"".to_string())).or_else(|| if self.sl2.lv.on { None } else { self.sl2_lv_warming() });
        match no {
            None => { self.sl2.lv.said = None; (M3::Live, None) }
            // (the slots left change all the time: said once)
            Some(e) => { let cut = |s: &String| s.split(", ").next().unwrap_or("").to_string(); let new = self.sl2.lv.said.as_ref().map(cut) != Some(cut(&e)); self.sl2.lv.said = Some(e.clone()); (M3::Log, new.then_some(e)) }
        }
    }
    /// tick: a "live" that only waited goes live now. -> true: the mode changed
    pub(super) fn sl2_lv_again(&mut self, path: &str) -> bool {
        if !self.sl2.lv.asked || self.sl2.mode != M3::Log || self.sl2.lv.held || self.sl2.lv.asked_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) { return false; }
        self.sl2.lv.asked_at = Some(Instant::now());
        let (m, no) = self.sl2_lv_want(Some(M3::Live));
        if let Some(e) = no { self.sl2_no(&e, path); }
        self.sl2_lv_say();
        if m != M3::Live { return false; }
        self.sl2.mode = m;
        true
    }
    /// the mode and the keys are set: the arm's place among the state arms, the thread's picks, what the sender reads
    pub(super) fn sl2_lv_sync(&mut self) {
        let live = self.sl2.mode == M3::Live;
        let (l, size) = (self.sl2.k.l, self.sl2_size_max());
        self.sh.f47.sl2.cu_price.store(l.cu_price, Ordering::Relaxed);
        let s = &self.sh.f47.sw2;
        s.max_tries.store(l.max_tries, Ordering::Relaxed); s.give_way.store(l.give_way, Ordering::Relaxed); s.cell.store(l.cell, Ordering::Relaxed); s.bl_log.store(!l.bl_live, Ordering::Relaxed);
        self.sh.f47.more2.set(l.by, l.k.min(l.max_tries), l.xl);
        let x = &mut self.x90.arms[SL2];
        x.k = XKeys { size, k: Some(l.k.min(l.max_tries) as u64), exit_slots: Some(l.hold + 1), max_fills: l.fills, fee_cap: l.fees, loss_cap: l.loss, ..XKeys::sl1() };
        x.mode = self.sl2.mode;
        if live { x.budget = None; }
        let was = std::mem::replace(&mut self.sl2.lv.on, live);
        if live { self.sl2.lv.run = true; }
        for (_, q) in self.sl2.lv.q.values_mut() { q.quiet = l.quiet; q.cap = q.cap.min(l.hold); }
        self.sl2.sh.want.store(live, Ordering::Release);
        if live && !was { self.sl2_lv_writer(); }
        self.sl2_lv_peak();
        if was && !live { self.x90_end_live(SL2, "mode"); }
    }
    pub(super) fn sl2_lv_say(&self) {
        let (l, b) = (&self.sl2.lv, self.x90.arms[SL2].budget);
        let held = self.sl2.mode == M3::Log && (l.held || l.said.is_some());
        *self.sl2.sh.state.lock().unwrap_or_else(|e| e.into_inner()) = Said2 { live: self.sl2.mode == M3::Live, held, why: if held { l.said.clone().or_else(|| b.map(String::from)) } else { None } };
    }
    pub(super) fn sl2_lv_meaning(&self) -> String {
        let (k, l) = (&self.sl2.k, &self.sl2.k.l);
        format!("SELLER2 LIVE{}: size {}, at most {} SOL a buy, behind the named holder's sale, {} tries for each coin-slot{} (never over {}) from {} ms into the slot before, every try with the check on his balance and the slot{}; one coin at a time, T2 / RA / BOTH / SELLER first (SELLER's own picks: {}); sold after {} slots without a buy, {} at the latest; blocklist {}; caps {}",
            if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }, k.size.map_or("by the table".into(), |s| format!("{s} SOL")), k.size_max, l.k, ps116_more::words(&l.by, l.xl), l.max_tries, l.start_ms, if l.dl > 0 { ", good for the next slot too" } else { "" }, k.own.s(), l.quiet, l.hold, if l.bl_live { "live" } else { "LOG ONLY" }, l.caps_said())
    }

    // ---- the caps ----
    fn sl2_lv_writer(&mut self) {
        if self.sl2.lv.wtx.is_some() || self.sl2.no_threads { return; }
        let Some(p) = self.sl2.lv.caps_path.clone() else { return };
        let (tx, rx) = crossbeam_channel::unbounded::<Caps>();
        let err = self.sl2.lv.werr.clone();
        let run = move || while let Ok(mut c) = rx.recv() { while let Ok(n) = rx.try_recv() { c = n; } if let Err(e) = c.save(&p) { *err.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); } };
        match std::thread::Builder::new().name("sl2-caps".into()).spawn(run) { Ok(_) => self.sl2.lv.wtx = Some(tx), Err(e) => *self.sl2.lv.werr.lock().unwrap() = Some(format!("no thread: {e}")) }
    }
    fn sl2_lv_save(&mut self) {
        let Some(c) = self.sl2.lv.caps.clone() else { return };
        let bad = match (&self.sl2.lv.wtx, &self.sl2.lv.caps_path) { (Some(t), _) => t.send(c).err().map(|_| "its thread is gone".to_string()), (None, Some(p)) => c.save(p).err(), _ => Some("no path".into()) };
        if let Some(e) = bad { *self.sl2.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); }
    }
    pub(super) fn sl2_lv_failed(&mut self, fee: u64) { if let Some(c) = self.sl2.lv.caps.as_mut() { c.failed(fee); self.sl2_lv_save(); } }
    pub(super) fn sl2_lv_fill(&mut self, w: u64) {
        if let Some(i) = self.sl2.lv.read.iter().position(|x| *x == w) { self.sl2.lv.read.remove(i); return; }
        let Some((m, s)) = self.x90.arms[SL2].live.get(&w).map(|l| (l.mint, l.spend)) else { return };
        if let Some(c) = self.sl2.lv.caps.as_mut() { c.fill(&m, s); self.sl2_lv_save(); }
    }
    /// a fill of window `w` the feed did not show: a status read or a read of our token account found it
    pub(super) fn sl2_lv_read(&mut self, w: u64) {
        if self.x90_arm_of(w) != Some(SL2) { return; }
        self.sl2_lv_fill(w);
        if self.sl2.lv.read.len() >= 64 { self.sl2.lv.read.pop_front(); }
        self.sl2.lv.read.push_back(w);
    }
    /// tokens on a coin with no window named: ours, when our window on it sent tries and no other window came behind it (0: not ours)
    pub(super) fn sl2_lv_whose(&self, m: &Pk) -> u64 {
        let Some((w, l)) = self.x90.arms[SL2].live.iter().filter(|(_, l)| l.mint == *m && l.sent > 0).max_by_key(|x| *x.0) else { return 0 };
        if matches!(l.ended, Some("superseded") | Some("seller_first")) || self.quiet.get(m).is_some_and(|q| *q > l.en_slot) || self.wins.values().any(|x| x.mint == *m && x.id > *w) { 0 } else { *w }
    }
    pub(super) fn sl2_lv_result(&mut self, w: u64, pnl: i64) {
        let Some(m) = self.x90.arms[SL2].live.get(&w).map(|l| l.mint) else { return };
        if let Some(c) = self.sl2.lv.caps.as_mut() { c.result(&m, pnl); self.sl2_lv_save(); }
    }
    /// a cap reached, no further buy that fits under the loss cap (asked once no position is open), or the caps cannot be written: back to log, held
    pub(super) fn sl2_lv_caps(&mut self) {
        if self.x90.arms[SL2].mode != M3::Live { return; }
        let (k, size) = (self.sl2.k.l.caps(), self.sl2_size_max());
        let e = self.sl2.lv.werr.lock().unwrap_or_else(|e| e.into_inner()).take();
        let hit = match e { Some(e) => { self.sl2.lv.n.cap_errs += 1; Some(("sl2_caps_file", format!("its caps cannot be written: {e}"))) } None => self.sl2.lv.caps.as_ref().and_then(|c| c.over(&k, size)).map(|(w, t)| (ren(w), t)) };
        let Some((why, what)) = hit else { return };
        let was = self.sl2.mode;
        self.sl2.mode = M3::Log; self.sl2.lv.held = true;
        self.sl2_lv_sync();
        self.x90.arms[SL2].budget = Some(why);
        self.sl2_lv_say();
        self.rec(serde_json::json!({"ev": "sl2_budget", "name": x90::NAMES[SL2], "why": why, "what": what, "fills": self.sl2.lv.caps.as_ref().map(|c| c.fills), "t": now_ns()}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip111": {K_MODE: "log"}, "was": {"dip111": {K_MODE: was.s()}}, "budget": why, "t": now_ns()}));
        self.line(format!("  SELLER2 CAP REACHED ({why}: {what}): back to LOG (an open position still exits)"));
        self.alert(arbx::alerts::Level::Warning, "dip_x90_budget", why, "⏸️", "SELLER2 back to LOG: a cap was reached", arbx::alerts::format::Body::new().kv("cap", why.to_string()).kv("what", what));
    }

    // ---- the picks ----
    /// an arm that comes before us found our position on a coin it wants
    pub(super) fn sl2_lv_wanted(&mut self, m: &Pk) { if self.sl2.lv.q.values().any(|x| x.0 == *m) { self.sl2.lv.wanted = Some(*m); } }
    /// SELLER took a coin-slot (on any coin): no further try of ours. (A pick of its on OUR coin: its gate has ended our window already, ps90_x.rs)
    pub(super) fn sl2_seller_first(&mut self) { if let Some(id) = self.sl2.lv.win.as_ref().map(|w| w.id) { self.disarm(id, "seller_first"); } }
    /// dip112, for SWEEP: the coin our tries are for and the last slot one of them can land in
    pub(super) fn sl2_out_at(&self) -> Option<(Pk, u64)> { let l = &self.sl2.lv; if !l.run { return None; } l.win.as_ref().map(|w| (w.mint, w.sh.shots.last().map_or(0, |s| s.end()))).or(l.last) }
    fn sl2_lv_try(&mut self, p: &Pick2, t_slot: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> std::result::Result<(), No2> {
        // (`one`: a reason of this coin alone: the next offer may have the slot)
        let all = |w: &'static str| Err((w, None, false));
        let one = |w: &'static str| Err((w, None, true));
        let (l, s) = (self.sl2.k.l, p.slot as u64);
        let k = l.k.min(l.max_tries);
        // ---- the time
        let cs = self.sh.cur_slot();
        if cs >= s { return all("late"); }
        if s < self.sl2.sh.warm.load(Ordering::Acquire) { return all("warming_up"); }
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        let gap = if l.gap_ms > 0 { l.gap_ms * 1_000_000 } else { slot_ns / k.max(1) as u64 };
        let t0 = arbx::fast::mono_ns().saturating_sub(now_ns().saturating_sub(t_slot)) + l.start_ms * 1_000_000;
        // ---- one coin at a time, SELLER's tries counted as ours
        if !self.sl2.lv.q.is_empty() || self.sh.pause_pos.load(Ordering::Relaxed) || !self.pos.is_empty() { return all("position_open"); }
        if let Some((m, d)) = self.sl1_out_at() { if d + 1 >= s { return if m == p.mint { all("seller_first") } else { all("seller_in_flight") }; } }
        // dip112: SWEEP was live a moment ago: its tries can still land
        if let Some((_, d)) = self.sw1_out_at() { if d + 1 >= s { return all("sweep_in_flight"); } }
        if self.sl2.lv.win.as_ref().is_some_and(|w| w.mint != p.mint) { return one("other_coin"); }
        if self.sl2.lv.last.is_some_and(|(m, d)| m != p.mint && d + 1 >= s) { return one("other_coin_in_flight"); }
        if self.sl2.lv.sold.iter().any(|(m, x)| *m == p.mint && s <= *x + SAME_COIN as u64) { return one("just_sold"); }
        // ---- the size: the pick's under the bound and the run's cap; an open window signs with the size of its opening: never more than the pick asks for
        let want = ((p.size * 1e9).round() as u64).min(self.sl2_size_max());
        if want == 0 { return all("no_size"); }
        let spend = match self.sl2.lv.win.as_ref().map(|w| w.id) { None => want, Some(id) => match self.x90.arms[SL2].live.get(&id) { Some(l) if l.ended.is_none() => if l.spend > want { return one("window_is_bigger") } else { l.spend }, _ => return one("window_over") } };
        if !self.sl2.lv.caps.as_ref().is_some_and(|c| c.room(&l.caps(), spend)) { return all("caps"); }
        if self.sl2.lv.win.is_some() { if self.rearm_halted() { return all("stopped"); } if self.paused47_peek() { return all("pause_window"); } if breaker_paused(&self.sh) { return all("breaker"); } }
        // ---- T2 / RA / BOTH first
        if !l.ra_try && self.sl1_lv_ra(&p.mint, s) { return one("ra_looks"); }
        // ---- his balance: known then and now, in one account, not sold yet
        let Some((acct, bal)) = p.real else { return one("no_balance") };
        let b = p.b_max() as u64;
        if b == 0 || b >= bal { return one("no_balance"); }
        match self.d43.book.as_ref().and_then(|q| q.one_account(&p.mint, &p.holder_pk)) { Some((a, _)) if a != acct => return one("account_moved"), Some((_, q)) if q <= b => return one("sale_seen"), Some(_) => {} None => return one("no_balance") }
        if self.bl.is_some() { if let Some((_, role, _, _)) = self.bl_hit(&p.mint, &p.holder_pk, "holder", None) { if l.bl_live { return Err(("blocklist", Some(role), true)); } self.sl2.lv.n.bl_would += 1; } }
        // ---- the fixed limit: from the price at the end of s-2, on this coin's curve
        let Some(c) = self.sl2.lv.cur.get(&p.mint).copied() else { return one("no_curve") };
        if !(p.v > 0.0) || p.v >= psrearm::RE_UNTRADE as f64 { return one("untradeable"); }
        if p.v >= START_MAX { return one("near_end"); }
        let vt = (c.v as f64 * c.t as f64 / p.v) as u64;
        let Some((min_out, lim, lim_v)) = pl::limit_min_out(p.v as u64, vt, spend, c.fr, p.limit) else { return one("untradeable") };
        let dl = if l.ra_try || !self.sl1_lv_ra(&p.mint, s + l.dl) { l.dl } else { 0 };
        let shot = Shot { slot: s, min_out, acct, b, lim, t0, gap, n: k, sent: 0, stop: None, dl };
        let mut j = serde_json::json!({"slot": s, "holder": b58(&p.holder_pk), "acct": b58(&acct), "real": bal, "b": b, "score": p.score, "own": p.own, "limit": p.limit, "share": p.share, "vsol2": p.v, "lim_vsol": lim_v, "min_out": min_out, "tries": k, "gap_ms": gap as f64 / 1e6, "start_ms": l.start_ms,
            "ms_left": t0 as f64 / 1e6 - arbx::fast::mono_ns() as f64 / 1e6, "h": format!("{:016x}", p.hash)});
        if l.dl > 0 { j["dl"] = dl.into(); }
        // ---- the window is there: one more coin-slot; else it opens
        let id = if let Some(w) = self.sl2.lv.win.as_mut() {
            if !w.sh.shots.put(shot) { return one("window_over"); }
            w.who.push_back((s, p.holder_pk, acct, b));
            while w.who.len() > 4 { w.who.pop_front(); }
            let id = w.id;
            self.x90_extend(SL2, id, shot.end());
            id
        } else {
            let launch = self.x90_gate(SL2, &p.mint, cs, c.v, true, launch_of, reactive_open).map_err(|e| (e.0, e.2, !matches!(e.0, "stopped" | "pause_window" | "breaker" | "rearm_off" | "max_windows")))?;
            let id = self.wid + 1;
            let w = Arc::new(Wn { shots: Shots::default(), g: guard(self.cx68.program, self.cx68.allowlist), out: AtomicU64::new(0) });
            if !w.shots.put(shot) { return one("no_balance"); }
            self.sh.f47.sl2.put(id, w.clone());
            self.sl2.lv.win = Some(Wm { id, mint: p.mint, sh: w, who: VecDeque::from([(s, p.holder_pk, acct, b)]) });
            let cw = self.sl2.lv.n.slots;
            let old = { let k = &mut self.x90.arms[SL2].k; (std::mem::replace(&mut k.size, spend), std::mem::replace(&mut k.limit, p.limit)) };
            let got = self.x90_arm_live(SL2, p.mint, launch, cw, p.holder_pk, s - 2, shot.end(), (c.v, c.t, c.fr, c.pos), None, j.clone(), serde_json::json!({"seller2": j.clone()}));
            { let k = &mut self.x90.arms[SL2].k; k.size = old.0; k.limit = old.1; }
            if got != Some(id) { self.sh.f47.sl2.close(id); self.sl2.lv.win = None; return all("not_armed"); }
            self.bl_send_refresh(&p.mint, None);
            id
        };
        let mut r = j;
        r["ev"] = "sl2_slot".into(); r["w"] = id.into(); r["mint"] = b58(&p.mint).into(); r["t"] = now_ns().into(); r["dry"] = self.cfg.dry.into(); r["size"] = (spend as f64 / 1e9).into();
        self.rec(r);
        self.sl2.lv.n.slots += 1;
        Ok(())
    }
    /// disarm(): the last slot a try of this window can still land in (None: not ours; Some(0): no try went out)
    pub(super) fn sl2_hi(&self, id: u64) -> Option<u64> { if !self.sl2.lv.run { return None; } let w = self.sh.f47.sl2.get(id)?; w.shots.close(); Some(w.out.load(Ordering::SeqCst)) }
    pub(super) fn sl2_dl(&self, id: u64) -> u64 { if !self.sl2.lv.run { return 0; } self.sh.f47.sl2.get(id).map_or(0, |w| w.shots.dl()) }
    /// "a try of window `id` on `mint` can land until slot `d`": with "free" it is our own mark and keeps nobody waiting (true); else the engine's `quiet` takes it
    pub(super) fn sl2_mark(&mut self, id: u64, mint: &Pk, d: u64) -> bool {
        if !self.sl2.lv.run || !self.sl2.k.l.free || self.sh.f47.sl2.get(id).is_none() { return false; }
        let q = self.sl2.lv.out.entry(*mint).or_default(); *q = (*q).max(d);
        true
    }
    /// the last slot a try of ours on `mint` can land in (0: none known): our token account is not closed before it
    pub(super) fn sl2_last_out(&self, mint: &Pk) -> u64 { if self.sl2.lv.out.is_empty() { 0 } else { self.sl2.lv.out.get(mint).copied().unwrap_or(0) } }
    pub(super) fn sl2_out_sweep(&mut self, slot_now: u64) { if self.sl2.lv.out.is_empty() { return; } let atas = &self.atas; self.sl2.lv.out.retain(|m, d| *d + 300 >= slot_now || atas.contains_key(m)); }
    /// our window ended (disarm)
    pub(super) fn sl2_live_ended(&mut self, mint: &Pk, id: u64) { if let Some(w) = self.sl2.lv.win.take_if(|w| w.id == id) { let d = w.sh.shots.last().map_or(0, |s| s.end()); self.sl2.lv.last = Some((*mint, d)); } }

    /// ONE EXECUTED TX, the very END of on_exec, behind SELLER's part: the curves, his sale, the buys behind our position, the exits, the picks
    pub(super) fn sl2_lv_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        for (i, e) in x.trades.iter().enumerate().filter(|(_, e)| e.vsol > 0) {
            let l = &mut self.sl2.lv;
            l.cur.insert(e.mint, Cv { v: e.vsol, t: e.vtok, fr: arbx::presend::fee_rate(e.fbps, e.cbps), pos: (slot, x.index as u32, i as i32) });
            if e.user == self.user { continue; }
            if e.buy { for q in l.q.values_mut().filter(|q| q.0 == e.mint) { q.1.buy(slot); } continue; }
            // HIS SALE: his account is at or under B now (or we do not know it any more): nothing more for this slot and the next
            if let Some(w) = l.win.as_ref().filter(|w| w.mint == e.mint) {
                let mut n = 0;
                for (_, h, acct, b) in w.who.iter().filter(|q| q.1 == e.user) { if self.d43.book.as_ref().and_then(|k| k.one_account(&e.mint, h)).is_none_or(|(a, q)| a != *acct || q <= *b) { n += w.sh.shots.sale(acct, slot); } }
                if n > 0 { l.n.sales += 1; }
            }
        }
        if self.sl2.lv.cur.len() > 60_000 { self.sl2.lv.cur.retain(|_, c| c.pos.0 + 40_000 > slot); }
        self.sl2_lv_pos(slot);
        // (SELLER's picks of the slot came before ours: they are looked at first)
        if self.sl2.sh.n_picks.load(Ordering::Acquire) == 0 || (self.sl1.lv.on && self.sl1.sh.n_picks.load(Ordering::Acquire) > 0) { return; }
        let v = std::mem::take(&mut *self.sl2.sh.picks.lock().unwrap_or_else(|e| e.into_inner()));
        self.sl2.sh.n_picks.store(0, Ordering::Release);
        if !self.sl2.lv.on { return; }
        for (v, t_slot) in v {
            self.sl2.lv.n.slots_offered += 1;
            for p in v {
                self.sl2.lv.n.picks += 1;
                // SELLER's own pick: its to buy; "take" makes it ours while SELLER is not live
                let r = if p.own && (self.sl1.lv.on || self.sl2.k.own != super::ps111_sl2::OwnM::Take) { Err((if self.sl1.lv.on { "sellers_pick" } else { "sellers_pick_not_bought" }, None, !self.sl1.lv.on || !self.sl1_has(p.slot as u64))) } else { self.sl2_lv_try(&p, t_slot, launch_of, reactive_open) };
                match r {
                    Ok(()) => break,
                    Err((why, det, next)) => {
                        *self.sl2.lv.n.skips.entry(why).or_default() += 1;
                        self.rec(serde_json::json!({"ev": "sl2_skip", "why": why, "by": det, "slot": p.slot, "mint": b58(&p.mint), "holder": b58(&p.holder_pk), "own": p.own, "score": p.score, "clock": self.sh.cur_slot(), "t": now_ns()}));
                        if !next { break; }
                    }
                }
            }
        }
    }
    /// our positions: a new one gets its exit (and no price exit), a due one is sold
    fn sl2_lv_pos(&mut self, slot: u64) {
        if self.pos.is_empty() && self.sl2.lv.q.is_empty() { self.sl2.lv.clock = self.sl2.lv.clock.max(slot); return; }
        let (q, c) = (self.sl2.k.l.quiet, self.sl2.k.l.hold);
        let new: Vec<(u64, Pk, u64)> = self.pos.values().filter(|p| p.exit.is_none() && !self.sl2.lv.q.contains_key(&p.pid) && self.x90_arm_of(p.w) == Some(SL2)).map(|p| (p.pid, p.mint, p.land.0)).collect();
        for (pid, m, land) in new { self.sl2.lv.q.insert(pid, (m, Quiet::new(land, q, c))); }
        let pos = &self.pos;
        let gone: Vec<Pk> = self.sl2.lv.q.iter().filter(|(pid, x)| !pos.get(&x.0).is_some_and(|p| p.pid == **pid && p.exit.is_none())).map(|x| x.1 .0).collect();
        for m in gone { self.sl2.lv.sold.push_back((m, slot)); while self.sl2.lv.sold.len() > 16 { self.sl2.lv.sold.pop_front(); } }
        let pos = &self.pos;
        self.sl2.lv.q.retain(|pid, x| pos.get(&x.0).is_some_and(|p| p.pid == *pid && p.exit.is_none()));
        let next = slot > self.sl2.lv.clock;
        self.sl2.lv.clock = self.sl2.lv.clock.max(slot);
        let y = self.sl2.k.l.yield_ra;
        let due: Vec<(Pk, &'static str)> = self.sl2.lv.q.values().filter_map(|(m, x)| {
            if self.sl2.lv.cur.get(m).is_some_and(|c| c.v >= SELL_AT) { return Some((*m, "sl2-curve-end")); }
            let ra = y && (self.sl2.lv.wanted == Some(*m) || self.rm.as_ref().is_some_and(|r| r.defer.iter().any(|d| d.mint == *m)));
            if ra { Some((*m, "sl2-yield")) } else if next { x.due(slot).map(|w| (*m, if w == "sl1-quiet" { "sl2-quiet" } else { "sl2-cap" })) } else { None }
        }).collect();
        self.sl2.lv.wanted = None;
        for (m, why) in due { if why == "sl2-yield" { self.sl2.lv.n.yields += 1; } self.exit(&m, why, slot, f64::NAN, now_ns()); }
    }
    pub(super) fn sl2_lv_json(&self) -> serde_json::Value {
        let (l, s, w, o) = (&self.sl2.lv, &self.sh.f47.sl2, &self.sh.f47.sw2, Ordering::Relaxed);
        let k = self.sl2.k.l;
        let said = |x: u64| cap_said(x, |x| x.into());
        let mut j = serde_json::json!({"on": l.on, "held": !l.on && (l.held || l.said.is_some()), "why": l.said, "limits": {"size_max": self.sl2_size_max(), "fills": said(k.fills), "fees": said(k.fees), "loss": said(k.loss)}, "dry": self.cfg.dry, "slots_offered": l.n.slots_offered, "picks": l.n.picks, "slots": l.n.slots, "skips": l.n.skips, "sales_seen": l.n.sales, "yields": l.n.yields,
            "built_dry": s.dry.load(o), "sent": s.sent.load(o), "not_sent": *s.skips.lock().unwrap_or_else(|e| e.into_inner()), "gave_way": w.gave_way.load(o), "blocklist_would": [l.n.bl_would, w.bl_would.load(o)], "arm": self.x90.arms[SL2].live_json(), "budget": self.x90.arms[SL2].budget,
            "caps": l.caps.as_ref().map(|c| serde_json::json!({"fills": c.fills, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "open": c.open.len(), "starts": c.starts}))});
        if k.peak { j["limits"]["loss_from"] = "peak".into(); if let Some(c) = l.caps.as_ref() { j["caps"]["best"] = c.best.into(); } }
        j
    }
    /// tick (only once it was live): the results, the caps, its status each minute
    pub(super) fn sl2_lv_tick(&mut self) {
        self.x90_drain(SL2);
        self.sl2_lv_caps();
        if self.sl2.lv.status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            let first = self.sl2.lv.status_at.replace(Instant::now()).is_none();
            if !first {
                let mut j = self.sl2_lv_json();
                if let Some(m) = self.sh.f47.more2.json() { j["more"] = m; }
                j["ev"] = "sl2_live_status".into(); j["t"] = now_ns().into();
                let c = self.sl2.lv.caps.clone().unwrap_or_default();
                self.line(format!("SL2 LIVE status: {}{} | picks {} -> coin-slots {} | tries {} | fills {} fees {:.4} realized {:+.4} SOL", self.sl2.mode.s(), if self.cfg.dry { " (dry)" } else { "" }, self.sl2.lv.n.picks, self.sl2.lv.n.slots,
                    self.sh.f47.sl2.sent.load(Ordering::Relaxed) + self.sh.f47.sl2.dry.load(Ordering::Relaxed), c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9));
                self.rec(j);
            }
        }
    }
}
/// the shared pieces' own words name SELLER: ours
pub fn ren(w: &'static str) -> &'static str {
    match w { "sl1_max_fills" => "sl2_max_fills", "sl1_fee_cap" => "sl2_fee_cap", "sl1_loss_cap" => "sl2_loss_cap", "sl1_slot_over" => "sl2_slot_over", "sl1_no_check" => "sl2_no_check", "sl1_busy" => "sl2_busy", "sl1_ended" => "sl2_ended",
        "sl1_sale_seen" => "sl2_sale_seen", "sl1_reserve_lane" => "sl2_reserve_lane", "sl1_reserve_global" => "sl2_reserve_global", x => x }
}
/// GIVE WAY, the sender's side: is `w` an armed window of T2, RA or BOTH (or of any other arm on their path) whose tries can go out now? Never one of SELLER's or
/// SELLER2's, of LC1, KESTREL, MC2, PF1, MH1, BT, WF1, PRE-DL7, BOUNCER or RECON
pub(super) fn comes_first(sh: &Shared, w: &SWin, slot: u64, now: u64) -> bool {
    if w.done || now >= w.stop_ns || slot > w.en_slot { return false; }
    if w.rearm { return x90::get(w.id).is_none_or(|x| x.arm as usize == x90::SR1); }
    w.pd7.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && sh.m2.get(w.id).is_none() && !ps78_mc2::is_probe_id(w.id) && sh.lc1.get(w.id).is_none() && !ps81_lc1::is_catch_id(w.id) && sh.kes.get(w.id).is_none() && sh.pf1.get(w.id).is_none()
}

#[cfg(test)]
#[path = "dip111_sl2live_tests.rs"]
mod dip111_sl2live_tests;
