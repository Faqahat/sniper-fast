// =====================================================================================================================
// dip112 SWEEP ("sw1"), THE SENDING PART: the tries of its picks, the position's exit, the limits, the hot switches. The names, the paper and the log: ps113_sw1.rs; the keys:
// ps113_keys.rs. It is SELLER's way of trading (ps101_sl1live.rs tells it whole: the guard with the holder's balance, the fixed limit, the sender's function `send_try` itself, the
// quiet exit) with its own keys, its own counts and its own caps file; what differs stands here.
// "sw1": "live" WORKS ONLY when all of this is so, else it is refused aloud and runs as log: the control file itself says "sw1_size", "sw1_loss", "sw1_fees" and "sw1_buys" (the
// last three may be "off", which is said too; the size never); CROWDEXIT is live; the re-arm path, the holders' balances and the one-position rule are on; SELLER2 is not live; the
// caps file is whole and no limit is reached; and the file said "log" before (a "live" at the first read, from "off", or after a limit, is HELD: write "log", then "live").
// WARMING UP: with the files not loaded yet, or the first 100 slots not over, a "live" waits, says why, and goes live by itself.
//
// WHO GOES FIRST   T2 / RA / BOTH, then SELLER, then SWEEP. One position in all.
//   T2 / RA / BOTH   as against SELLER: their window on the coin ends ours ("superseded"), no pick on a coin they hold, wait for or look at: then the slot's next coin has it.
//   SELLER (live)    A SLOT SELLER NAMED IS SELLER'S, whatever the coin: nothing of ours goes out for it. A pick waits (sw1_wait_ms at most) for SELLER's word on its slot; the first
//                    try leaves 160 ms into the slot before, so this costs nothing. A pick of SELLER's that comes later all the same ends our window ("seller_first"). While tries of
//                    SELLER's can still land on another coin nothing of ours goes out. SELLER never waits for us, none of its tries, lanes or fees changes. SELLER on log or off:
//                    every slot is free; a coin-slot SELLER's own rule names too carries "sl1_pick": true in every record (only known while SELLER runs, at log)
//   SELLER2          the two are never live together: the one that is live stays, the other is refused aloud and HELD (its "live" does not come by itself later).
//                    Why: both name whole slots by their own ranking; no test says who should have one, and two arms that both hold back for the other's tries lose slots of both.
//   OTHERWISE        the slot's best coin has the slot or nobody has: whatever stops it (his balance, the blocklist, a sale in s-1 ..), no other coin takes its place. That is the
//                    tested rule. A try on one coin keeps every other coin away while it can still land (27 Dec, REPLAY: 60 of 8,239 coin-slots).
// EVERY KEY IS READ WHILE IT RUNS (every 10 s, one line old -> new). A coin-slot that was given out keeps the size, limit, share, tries, slots and exit it was given with, and so does
// the position it buys; what the next pick gets is the new number. A window signs with the size of its opening: a pick with another size waits until that window has lapsed (three slots).
// "log" / "off" while a coin is held: no new buy, the coin is sold by its own exit.
// HE SOLD ALREADY   any sale of his in s-1, and an account that shrank since the end of s-2, stops the tries for slot s (the study's rule "sale seen").
// RECORDS  presend_live_arm / presend_attempt / _fill / _exit / _realized of kind "sw1", sw1_slot (each coin-slot given to the sender), sw1_skip, sw1_budget, sw1_caps, sw1_live_status
//          each minute (coin-slots, tries, fees of failed tries and what they come to in 24 h); run_end dip112_sweep.live
// =====================================================================================================================
use super::ps101_sl1live::{cap_said, guard, Wn};
use super::ps113_sw1::{Said, K_MODE};
use super::ps55_mh1::M3;
use super::ps90_x::{self as x90, XKeys, SW1};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::seller_live::{Caps, Quiet, Shot, Shots};
use arbx::seller_paper::{SELL_AT, START_MAX};
use arbx::sweep::book::{Named, GAP};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicU32;

/// the keys the sender reads at every pass (beside the windows: `Sh47::sw1`): SELLER2's shape (the most tries, giving way, the plan's cell, the blocklist at log), the GBX copies a slot
#[derive(Default)]
pub struct SwW { pub k: super::ps112_sl2live::Sw2, pub gbx: AtomicU32 }

#[derive(Clone, Copy)]
struct Cv { v: u64, t: u64, fr: f64, pos: (u64, u32, i32) }
struct Wm { id: u64, mint: Pk, sh: Arc<Wn>, who: VecDeque<(u64, Pk, Pk, u64)> }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub slots_offered: u64, pub picks: u64, pub slots: u64, pub skips: BTreeMap<&'static str, u64>, pub sales: u64, pub yields: u64, pub cap_errs: u64, pub bl_would: u64, /// coin-slots given to the sender that SELLER's rule names too
    pub sl1_picks: u64, /// slots that waited for SELLER's word; that did not get it in time
    pub waited: u64, pub unheard: u64 }
/// a coin-slot that was given out: the window, the slot, its exit (whole slots without a buy, slots at the most)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Given { w: u64, slot: u64, quiet: u64, cap: u64 }
#[derive(Default)]
pub struct LvW {
    /// the arm trades (dry: builds) now; it has been live in this run (its hooks run on: positions, results)
    pub on: bool, pub run: bool, /// "live" needs the word "log" first
    pub held: bool, /// the file says "live" (it may be held, refused, or warming up)
    pub asked: bool, pub said: Option<String>, pub caps: Option<Caps>, pub caps_path: Option<String>, wtx: Option<crossbeam_channel::Sender<Caps>>, werr: Arc<Mutex<Option<String>>>,
    cur: FxHashMap<Pk, Cv>, win: Option<Wm>, last: Option<(Pk, u64)>, q: BTreeMap<u64, (Pk, Quiet)>, given: VecDeque<Given>, wanted: Option<Pk>, clock: u64, status_at: Option<Instant>, pub n: Cnt, pub unset: Vec<&'static str>, read: VecDeque<u64>,
    /// a coin's last slot a try of ours can still land in (apart from the engine's `quiet` with "free"); the coins we sold and when
    out: FxHashMap<Pk, u64>, sold: VecDeque<(Pk, u64)>, peak_said: bool, asked_at: Option<Instant>, /// picks that wait for SELLER's word: the slot's, when slot s-1 began, since when they wait
    wait: Vec<(Vec<Named>, u64, u64)>, /// how long it was live in this engine (seconds; since when it is)
    live_s: f64, live_at: Option<Instant>,
}
/// a pick that is not tried: why, a detail, the slot's next coin may have it
type NoW = (&'static str, Option<&'static str>, bool);

impl PsLive {
    /// why "sw1": "live" cannot be in this run (None: it can). The caps file is opened here
    pub(super) fn sw1_lv_no(&mut self) -> Option<String> {
        if !self.sw1.lv.unset.is_empty() { return Some(format!("live needs its money written in the control file: {} (no defaults for money; \"off\" is a word for the last three)", self.sw1.lv.unset.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if !self.cfg.rearm.on { return Some("live needs --presend-live-rearm on (its window and position are on that path)".into()); }
        if self.d43.book.is_none() { return Some("live needs --presend-live-tbal on (the holders' real balances)".into()); }
        if !self.cfg.one_position { return Some("live needs the one-position rule (--presend-live-one-position on)".into()); }
        if !self.cfg.dry && !self.cx68.is_live() { return Some("live needs CROWDEXIT live first (its start checks our guard program for this wallet)".into()); }
        // (held: it must not go live by itself the moment SELLER2 leaves live)
        if self.sl2.lv.on { self.sw1.lv.held = true; return Some("SELLER2 is live: the two are never live together. Put \"sl2\" to log, then write \"sw1\" log and live again".into()); }
        // dip114
        if self.sl3.lv.on { self.sw1.lv.held = true; return Some("SELLER 3 is live: the two are never live together. Put \"sl3_mode\" to log, then write \"sw1\" log and live again".into()); }
        if self.sw1.lv.caps.is_none() {
            let Some(p) = self.sw1.lv.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.sw1caps"))) else { return Some("live needs --dip-log (its caps file is kept beside it)".into()) };
            match Caps::start(&p) {
                Ok(c) => {
                    self.rec(serde_json::json!({"ev": "sw1_caps", "path": p, "start": c.starts, "fills": c.fills, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "t": now_ns()}));
                    self.line(format!("  SWEEP counts of this run (engine start {}): {} buys, {:.4} SOL fees, {:+.4} SOL realized{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9, if c.orphan > 0 { format!(", {:.3} SOL in positions an earlier engine left open (count as lost)", c.orphan as f64 / 1e9) } else { String::new() }));
                    self.sw1.lv.caps = Some(c); self.sw1.lv.caps_path = Some(p);
                }
                Err(e) => return Some(format!("its caps file: {e}")),
            }
        }
        self.sw1_lv_peak();
        let k = self.sw1.k.l.caps();
        let size = self.sw1_size();
        let hit = self.sw1.lv.caps.as_ref().and_then(|c| c.over(&k, size));
        if hit.is_some() { self.sw1.lv.held = true; }
        hit.map(|(w, what)| format!("a limit of the run is reached: {} ({what})", ren(w)))
    }
    /// what one of its buys costs now (lamports), under the run's per-buy cap
    fn sw1_size(&self) -> u64 { ((self.sw1.k.size * 1e9).round() as u64).min(self.cfg.size_cap) }
    /// what a "live" waits for by itself (None: ready): the files, the first 100 slots
    fn sw1_lv_warming(&self) -> Option<String> {
        let sh = &self.sw1.sh;
        let (o, t) = (Ordering::Acquire, sh.closed.load(Ordering::Acquire));
        if self.sw1.dead { return Some("its thread died: off for this run".into()); }
        if !sh.ready.load(o) { return Some("its files are not loaded yet (the lines \"SW1 .. NOT loaded\" say what is missing)".into()); }
        let w = sh.warm.load(o);
        (t < w).then(|| { let n = w - t; let us = super::ps111_sl2::slot_us(); format!("warming up: the first {} slots are not over yet, {n} slots left (about {} s)", super::ps113_sw1::WARM, (n * us).div_ceil(1_000_000)) })
    }
    fn sw1_lv_peak(&mut self) {
        if !self.sw1.k.l.peak || self.sw1.lv.peak_said { return; }
        let Some(c) = self.sw1.lv.caps.as_mut() else { return };
        let (had, best, starts) = (std::mem::replace(&mut c.keep, true), c.best, c.starts);
        self.sw1.lv.peak_said = true;
        if !had { self.sw1_lv_save(); }
        self.rec(serde_json::json!({"ev": "sw1_loss_from", "from": "peak", "best": best, "known": had || starts <= 1, "start": starts, "t": now_ns()}));
        self.line(format!("  SWEEP loss limit counts from the run's best point: {:+.4} SOL now{}", best as f64 / 1e9, if had || starts <= 1 { "" } else { " (NOT KNOWN before this engine start)" }));
    }
    /// the mode the keys ask for (None: a word that is no mode: what runs goes on) -> (the mode that runs, a refusal to say)
    pub(super) fn sw1_lv_want(&mut self, want: Option<M3>) -> (M3, Option<String>) {
        let want = match want { Some(m) => m, None if self.sw1.lv.asked => M3::Live, None => return (self.sw1.mode, None) };
        // live is reached from a running log only
        if want == M3::Live && self.sw1.mode == M3::Off { self.sw1.lv.held = true; }
        self.sw1.lv.asked = want == M3::Live;
        if want != M3::Live { self.sw1.lv.held = false; self.sw1.lv.said = None; return (want, None); }
        let no = self.sw1_lv_no().or_else(|| self.sw1.lv.held.then(|| "a live at the first read, from off, or after a limit, is HELD: write \"log\", then \"live\"".to_string())).or_else(|| if self.sw1.lv.on { None } else { self.sw1_lv_warming() });
        match no {
            None => { self.sw1.lv.said = None; (M3::Live, None) }
            // (the slots left change all the time: said once)
            Some(e) => { let cut = |s: &String| s.split(", ").next().unwrap_or("").to_string(); let new = self.sw1.lv.said.as_ref().map(cut) != Some(cut(&e)); self.sw1.lv.said = Some(e.clone()); (M3::Log, new.then_some(e)) }
        }
    }
    /// tick: a "live" that only waited goes live now. -> true: the mode changed
    pub(super) fn sw1_lv_again(&mut self, path: &str) -> bool {
        if !self.sw1.lv.asked || self.sw1.mode != M3::Log || self.sw1.lv.held || self.sw1.lv.asked_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) { return false; }
        self.sw1.lv.asked_at = Some(Instant::now());
        let (m, no) = self.sw1_lv_want(Some(M3::Live));
        if let Some(e) = no { self.sw1_no(&e, path); }
        self.sw1_lv_say();
        if m != M3::Live { return false; }
        self.sw1.mode = m;
        true
    }
    /// the mode and the keys are set: the arm's place among the state arms, the thread's picks, what the sender reads
    pub(super) fn sw1_lv_sync(&mut self) {
        let live = self.sw1.mode == M3::Live;
        let (l, size) = (self.sw1.k.l, self.sw1_size());
        self.sh.f47.sw1.cu_price.store(l.cu_price, Ordering::Relaxed);
        let s = &self.sh.f47.sww;
        s.k.max_tries.store(l.tries, Ordering::Relaxed); s.k.give_way.store(l.give_way, Ordering::Relaxed); s.k.cell.store(l.cell, Ordering::Relaxed); s.k.bl_log.store(!l.bl_live, Ordering::Relaxed); s.gbx.store(l.gbx, Ordering::Relaxed);
        let x = &mut self.x90.arms[SW1];
        x.k = XKeys { size, limit: self.sw1.k.limit, k: Some(l.tries as u64), max_fills: l.buys, fee_cap: l.fees, loss_cap: l.loss, ..XKeys::sl1() };
        x.mode = self.sw1.mode;
        if live { x.budget = None; }
        let was = std::mem::replace(&mut self.sw1.lv.on, live);
        if live { self.sw1.lv.run = true; }
        if live && !was { self.sw1.lv.live_at = Some(Instant::now()); }
        if was && !live { if let Some(t) = self.sw1.lv.live_at.take() { self.sw1.lv.live_s += t.elapsed().as_secs_f64(); } self.sw1.lv.wait.clear(); }
        self.sw1.sh.want.store(live, Ordering::Release);
        if live && !was { self.sw1_lv_writer(); }
        self.sw1_lv_peak();
        if was && !live { self.x90_end_live(SW1, "mode"); }
    }
    pub(super) fn sw1_lv_say(&self) {
        let (l, b) = (&self.sw1.lv, self.x90.arms[SW1].budget);
        let held = self.sw1.mode == M3::Log && (l.held || l.said.is_some());
        *self.sw1.sh.state.lock().unwrap_or_else(|e| e.into_inner()) = Said { live: self.sw1.mode == M3::Live, held, why: if held { l.said.clone().or_else(|| b.map(String::from)) } else { None } };
    }
    pub(super) fn sw1_lv_meaning(&self) -> String {
        let (k, l) = (&self.sw1.k, &self.sw1.k.l);
        let m = |x: Option<u64>| x.map_or("the model's".to_string(), |x| x.to_string());
        format!("SWEEP LIVE{}: {} SOL a buy behind the named holder's sale, {} tries for each coin-slot from {} ms into the slot before, every try with the check on his balance (<= {:.1} %) and the slot; one coin at a time, T2 / RA / BOTH first, then SELLER{}; sold after {} slots without a buy, {} at the latest; {}; blocklist {}; limits {}",
            if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }, k.size, l.tries, l.start_ms, k.share * 100.0, if self.sl1.lv.on { " (it is live: the slots it names are its own)" } else { " (it is not live: every slot is free)" }, m(k.quiet), m(k.cap),
            match l.gbx { 0 => "no GBX copies".to_string(), n => format!("{n} GBX cop{} a slot while GBX runs", if n == 1 { "y" } else { "ies" }) }, if l.bl_live { "live" } else { "LOG ONLY" }, l.caps_said())
    }

    // ---- the limits ----
    fn sw1_lv_writer(&mut self) {
        if self.sw1.lv.wtx.is_some() || self.sw1.no_threads { return; }
        let Some(p) = self.sw1.lv.caps_path.clone() else { return };
        let (tx, rx) = crossbeam_channel::unbounded::<Caps>();
        let err = self.sw1.lv.werr.clone();
        let run = move || while let Ok(mut c) = rx.recv() { while let Ok(n) = rx.try_recv() { c = n; } if let Err(e) = c.save(&p) { *err.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); } };
        match std::thread::Builder::new().name("sw1-caps".into()).spawn(run) { Ok(_) => self.sw1.lv.wtx = Some(tx), Err(e) => *self.sw1.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("no thread: {e}")) }
    }
    fn sw1_lv_save(&mut self) {
        let Some(c) = self.sw1.lv.caps.clone() else { return };
        let bad = match (&self.sw1.lv.wtx, &self.sw1.lv.caps_path) { (Some(t), _) => t.send(c).err().map(|_| "its thread is gone".to_string()), (None, Some(p)) => c.save(p).err(), _ => Some("no path".into()) };
        if let Some(e) = bad { *self.sw1.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); }
    }
    pub(super) fn sw1_lv_failed(&mut self, fee: u64) { if let Some(c) = self.sw1.lv.caps.as_mut() { c.failed(fee); self.sw1_lv_save(); } }
    pub(super) fn sw1_lv_fill(&mut self, w: u64) {
        if let Some(i) = self.sw1.lv.read.iter().position(|x| *x == w) { self.sw1.lv.read.remove(i); return; }
        let Some((m, s)) = self.x90.arms[SW1].live.get(&w).map(|l| (l.mint, l.spend)) else { return };
        if let Some(c) = self.sw1.lv.caps.as_mut() { c.fill(&m, s); self.sw1_lv_save(); }
    }
    /// a fill of window `w` the feed did not show: a status read or a read of our token account found it
    pub(super) fn sw1_lv_read(&mut self, w: u64) {
        if self.x90_arm_of(w) != Some(SW1) { return; }
        self.sw1_lv_fill(w);
        if self.sw1.lv.read.len() >= 64 { self.sw1.lv.read.pop_front(); }
        self.sw1.lv.read.push_back(w);
    }
    /// tokens on a coin with no window named: ours, when our window on it sent tries and no other window came behind it (0: not ours)
    pub(super) fn sw1_lv_whose(&self, m: &Pk) -> u64 {
        let Some((w, l)) = self.x90.arms[SW1].live.iter().filter(|(_, l)| l.mint == *m && l.sent > 0).max_by_key(|x| *x.0) else { return 0 };
        if matches!(l.ended, Some("superseded") | Some("seller_first")) || self.quiet.get(m).is_some_and(|q| *q > l.en_slot) || self.wins.values().any(|x| x.mint == *m && x.id > *w) { 0 } else { *w }
    }
    pub(super) fn sw1_lv_result(&mut self, w: u64, pnl: i64) {
        let Some(m) = self.x90.arms[SW1].live.get(&w).map(|l| l.mint) else { return };
        if let Some(c) = self.sw1.lv.caps.as_mut() { c.result(&m, pnl); self.sw1_lv_save(); }
    }
    /// a limit reached, no further buy that fits under the loss limit (asked once no position is open), or the counts cannot be written: back to log, held
    pub(super) fn sw1_lv_caps(&mut self) {
        if self.x90.arms[SW1].mode != M3::Live { return; }
        let (k, size) = (self.sw1.k.l.caps(), self.sw1_size());
        let e = self.sw1.lv.werr.lock().unwrap_or_else(|e| e.into_inner()).take();
        let hit = match e { Some(e) => { self.sw1.lv.n.cap_errs += 1; Some(("sw1_caps_file", format!("its counts cannot be written: {e}"))) } None => self.sw1.lv.caps.as_ref().and_then(|c| c.over(&k, size)).map(|(w, t)| (ren(w), t)) };
        let Some((why, what)) = hit else { return };
        let was = self.sw1.mode;
        self.sw1.mode = M3::Log; self.sw1.lv.held = true;
        self.sw1_lv_sync();
        self.x90.arms[SW1].budget = Some(why);
        self.sw1_lv_say();
        self.rec(serde_json::json!({"ev": "sw1_budget", "name": x90::NAMES[SW1], "why": why, "what": what, "fills": self.sw1.lv.caps.as_ref().map(|c| c.fills), "t": now_ns()}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip112": {K_MODE: "log"}, "was": {"dip112": {K_MODE: was.s()}}, "budget": why, "t": now_ns()}));
        self.line(format!("  SWEEP LIMIT REACHED ({why}: {what}): back to LOG (an open position still exits); write \"{K_MODE}\" log, then live to go on"));
        self.alert(arbx::alerts::Level::Warning, "dip_x90_budget", why, "⏸️", "SWEEP back to LOG: a limit was reached", arbx::alerts::format::Body::new().kv("limit", why.to_string()).kv("what", what));
    }

    // ---- the picks ----
    /// an arm that comes before us found our position on a coin it wants
    pub(super) fn sw1_lv_wanted(&mut self, m: &Pk) { if self.sw1.lv.q.values().any(|x| x.0 == *m) { self.sw1.lv.wanted = Some(*m); } }
    /// SELLER took a coin-slot (on any coin): no further try of ours. (A pick of its on OUR coin: its gate has ended our window already, ps90_x.rs)
    pub(super) fn sw1_seller_first(&mut self) { if let Some(id) = self.sw1.lv.win.as_ref().map(|w| w.id) { self.disarm(id, "seller_first"); } }
    /// the coin our tries are for and the last slot one of them can land in (the open window's, else the last one's)
    pub(super) fn sw1_out_at(&self) -> Option<(Pk, u64)> {
        let l = &self.sw1.lv;
        if !l.run { return None; }
        l.win.as_ref().map(|w| (w.mint, w.sh.shots.last().map_or(0, |s| s.end()))).or(l.last)
    }
    fn sw1_lv_try(&mut self, p: &Named, t_slot: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> std::result::Result<(), NoW> {
        let no = |w: &'static str| Err((w, None, false));
        let next = |w: &'static str| Err((w, None, true));
        let (l, r, z, s) = (self.sw1.k.l, &p.r, p.set, p.r.s as u64);
        let k = l.tries;
        // ---- the time
        let cs = self.sh.cur_slot();
        if cs >= s { return no("late"); }
        if s < self.sw1.sh.warm.load(Ordering::Acquire) { return no("warming_up"); }
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        let gap = if l.gap_ms > 0 { l.gap_ms * 1_000_000 } else { slot_ns / k.max(1) as u64 };
        let t0 = arbx::fast::mono_ns().saturating_sub(now_ns().saturating_sub(t_slot)) + l.start_ms * 1_000_000;
        // ---- T2 / RA / BOTH first: a coin of theirs is no candidate, the slot's next one is
        if !l.ra_try && self.sl1_lv_ra(&r.mint, s) { return next("ra_looks"); }
        // ---- one coin at a time, SELLER's and SELLER2's tries counted as ours
        if !self.sw1.lv.q.is_empty() || self.sh.pause_pos.load(Ordering::Relaxed) || !self.pos.is_empty() { return no("position_open"); }
        if let Some((_, d)) = self.sl1_out_at() { if d + 1 >= s { return no("seller_in_flight"); } }
        if let Some((_, d)) = self.sl2_out_at() { if d + 1 >= s { return no("seller2_in_flight"); } }
        if self.sw1.lv.win.as_ref().is_some_and(|w| w.mint != r.mint) { return no("other_coin"); }
        if self.sw1.lv.last.is_some_and(|(m, d)| m != r.mint && d + 1 >= s) { return no("other_coin_in_flight"); }
        if self.sw1.lv.sold.iter().any(|(m, x)| *m == r.mint && s <= *x + GAP as u64) { return no("just_sold"); }
        // ---- the size it was named with; an open window signs with the size of its opening
        let spend = z.size.min(self.cfg.size_cap);
        if spend == 0 { return no("no_size"); }
        if let Some(id) = self.sw1.lv.win.as_ref().map(|w| w.id) { match self.x90.arms[SW1].live.get(&id) { Some(l) if l.ended.is_none() => if l.spend != spend { return no("window_has_another_size") }, _ => return no("window_over") } }
        if !self.sw1.lv.caps.as_ref().is_some_and(|c| c.room(&l.caps(), spend)) { return no("caps"); }
        if self.sw1.lv.win.is_some() { if self.rearm_halted() { return no("stopped"); } if self.paused47_peek() { return no("pause_window"); } if breaker_paused(&self.sh) { return no("breaker"); } }
        // ---- his balance: known at the end of s-2 and now, in one account, nothing sold since
        let Some((acct, bal)) = p.real else { return no("no_balance") };
        let b = p.b_max();
        if b == 0 || b >= bal { return no("no_balance"); }
        match self.d43.book.as_ref().and_then(|q| q.one_account(&r.mint, &r.holder)) { Some((a, _)) if a != acct => return no("account_moved"), Some((_, q)) if q < bal => return no("sale_seen"), Some(_) => {} None => return no("no_balance") }
        if self.bl.is_some() { if let Some((_, role, _, _)) = self.bl_hit(&r.mint, &r.holder, "holder", None) { if l.bl_live { return Err(("blocklist", Some(role), false)); } self.sw1.lv.n.bl_would += 1; } }
        // ---- the fixed limit: from the price at the end of s-2, on this coin's curve
        let Some(c) = self.sw1.lv.cur.get(&r.mint).copied() else { return no("no_curve") };
        if !(r.vref > 0.0) || r.vref >= psrearm::RE_UNTRADE as f64 { return no("untradeable"); }
        if r.vref >= START_MAX { return no("near_end"); }
        let vt = (c.v as f64 * c.t as f64 / r.vref) as u64;
        let Some((min_out, lim, lim_v)) = pl::limit_min_out(r.vref as u64, vt, spend, c.fr, z.drop) else { return no("untradeable") };
        let dl = if z.late > 0 && (l.ra_try || !self.sl1_lv_ra(&r.mint, s + z.late as u64)) { z.late as u64 } else { 0 };
        let shot = Shot { slot: s, min_out, acct, b, lim, t0, gap, n: k, sent: 0, stop: None, dl };
        let f = self.sw1.sh.fact(r.s, r.m);
        let mut j = serde_json::json!({"slot": s, "holder": b58(&r.holder), "acct": b58(&acct), "real": bal, "b": b, "chance": p.h, "worth": p.v, "nth": p.nth, "of": p.of, "limit": z.drop, "share": z.share, "vsol2": r.vref, "lim_vsol": lim_v, "min_out": min_out, "tries": k, "gap_ms": gap as f64 / 1e6, "start_ms": l.start_ms,
            "quiet": z.quiet, "cap": z.cap, "ms_left": t0 as f64 / 1e6 - arbx::fast::mono_ns() as f64 / 1e6, "sl1": self.sl1.mode.s()});
        if z.late > 0 { j["late"] = dl.into(); }
        if f.sl1_pick { j["sl1_pick"] = true.into(); }
        // ---- the window is there: one more coin-slot; else it opens
        let holder = r.holder;
        let id = if let Some(w) = self.sw1.lv.win.as_mut() {
            if !w.sh.shots.put(shot) { return no("window_over"); }
            w.who.push_back((s, holder, acct, b));
            while w.who.len() > 4 { w.who.pop_front(); }
            let id = w.id;
            self.x90_extend(SW1, id, shot.end());
            id
        } else {
            // (a coin with a window of theirs, one they hold or wait for: the slot's next coin; every other refusal is the slot's end)
            let launch = self.x90_gate(SW1, &r.mint, cs, c.v, true, launch_of, reactive_open).map_err(|e| (e.0, e.2, matches!(e.0, "overlap_armed" | "blocked_reactive")))?;
            let id = self.wid + 1;
            let w = Arc::new(Wn { shots: Shots::default(), g: guard(self.cx68.program, self.cx68.allowlist), out: AtomicU64::new(0) });
            if !w.shots.put(shot) { return no("no_balance"); }
            // the sender's part first: it never sees a window of ours without it
            self.sh.f47.sw1.put(id, w.clone());
            self.sw1.lv.win = Some(Wm { id, mint: r.mint, sh: w, who: VecDeque::from([(s, holder, acct, b)]) });
            let cw = self.sw1.lv.n.slots;
            let old = { let k = &mut self.x90.arms[SW1].k; (std::mem::replace(&mut k.size, spend), std::mem::replace(&mut k.limit, z.drop)) };
            let got = self.x90_arm_live(SW1, r.mint, launch, cw, holder, s - 2, shot.end(), (c.v, c.t, c.fr, c.pos), None, j.clone(), serde_json::json!({"sweep": j.clone()}));
            { let k = &mut self.x90.arms[SW1].k; k.size = old.0; k.limit = old.1; }
            if got != Some(id) { self.sh.f47.sw1.close(id); self.sw1.lv.win = None; return no("not_armed"); }
            self.bl_send_refresh(&r.mint, None);
            id
        };
        self.sw1.lv.given.push_back(Given { w: id, slot: s, quiet: z.quiet as u64, cap: z.cap as u64 });
        while self.sw1.lv.given.len() > 256 { self.sw1.lv.given.pop_front(); }
        self.sw1.lv.n.slots += 1; self.sw1.lv.n.sl1_picks += f.sl1_pick as u64;
        let mut x = j;
        x["ev"] = "sw1_slot".into(); x["w"] = id.into(); x["mint"] = b58(&p.r.mint).into(); x["t"] = now_ns().into(); x["dry"] = self.cfg.dry.into(); x["size"] = (spend as f64 / 1e9).into();
        self.rec(x);
        Ok(())
    }
    /// the exit a position of window `w` that landed in slot `land` was named with (None: not known: the keys in force)
    fn sw1_given(&self, w: u64, land: u64) -> Option<Given> { self.sw1.lv.given.iter().rev().find(|g| g.w == w && g.slot <= land).or_else(|| self.sw1.lv.given.iter().rev().find(|g| g.w == w)).copied() }
    /// x90_exit_keys: the most slots a position of window `w` may be held: the longest of its coin-slots, one more (the exit itself is `sw1_lv_pos`)
    pub(super) fn sw1_hold_max(&self, w: u64) -> u64 { self.sw1.lv.given.iter().filter(|g| g.w == w).map(|g| g.cap).max().unwrap_or(60) + 1 }
    /// disarm(): the last slot a try of this window can still land in (None: not ours; Some(0): no try went out)
    pub(super) fn sw1_hi(&self, id: u64) -> Option<u64> { if !self.sw1.lv.run { return None; } let w = self.sh.f47.sw1.get(id)?; w.shots.close(); Some(w.out.load(Ordering::SeqCst)) }
    pub(super) fn sw1_dl(&self, id: u64) -> u64 { if !self.sw1.lv.run { return 0; } self.sh.f47.sw1.get(id).map_or(0, |w| w.shots.dl()) }
    /// "a try of window `id` on `mint` can land until slot `d`": with "free" it is our own mark and keeps nobody waiting (true); else the engine's `quiet` takes it
    pub(super) fn sw1_mark(&mut self, id: u64, mint: &Pk, d: u64) -> bool {
        if !self.sw1.lv.run || !self.sw1.k.l.free || self.sh.f47.sw1.get(id).is_none() { return false; }
        let q = self.sw1.lv.out.entry(*mint).or_default(); *q = (*q).max(d);
        true
    }
    /// the last slot a try of ours on `mint` can land in (0: none known): our token account is not closed before it
    pub(super) fn sw1_last_out(&self, mint: &Pk) -> u64 { if self.sw1.lv.out.is_empty() { 0 } else { self.sw1.lv.out.get(mint).copied().unwrap_or(0) } }
    pub(super) fn sw1_out_sweep(&mut self, slot_now: u64) { if self.sw1.lv.out.is_empty() { return; } let atas = &self.atas; self.sw1.lv.out.retain(|m, d| *d + 300 >= slot_now || atas.contains_key(m)); }
    /// our window ended (disarm)
    pub(super) fn sw1_live_ended(&mut self, mint: &Pk, id: u64) { if let Some(w) = self.sw1.lv.win.take_if(|w| w.id == id) { let d = w.sh.shots.last().map_or(0, |s| s.end()); self.sw1.lv.last = Some((*mint, d)); } }

    /// ONE EXECUTED TX, the very END of on_exec, behind SELLER's part: the curves, his sale, the buys behind our position, the exits, the picks
    pub(super) fn sw1_lv_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        for (i, e) in x.trades.iter().enumerate().filter(|(_, e)| e.vsol > 0) {
            let l = &mut self.sw1.lv;
            l.cur.insert(e.mint, Cv { v: e.vsol, t: e.vtok, fr: arbx::presend::fee_rate(e.fbps, e.cbps), pos: (slot, x.index as u32, i as i32) });
            if e.user == self.user { continue; }
            if e.buy { for q in l.q.values_mut().filter(|q| q.0 == e.mint) { q.1.buy(slot); } continue; }
            // HIS SALE: of any size: nothing more for the slot behind it; his account at or under B (or not known any more): nothing more for this slot either
            if let Some(w) = l.win.as_ref().filter(|w| w.mint == e.mint) {
                let mut n = 0;
                for (_, h, acct, b) in w.who.iter().filter(|q| q.1 == e.user) {
                    n += w.sh.shots.sale_next(acct, slot);
                    if self.d43.book.as_ref().and_then(|k| k.one_account(&e.mint, h)).is_none_or(|(a, q)| a != *acct || q <= *b) { n += w.sh.shots.sale(acct, slot); }
                }
                if n > 0 { l.n.sales += 1; }
            }
        }
        if self.sw1.lv.cur.len() > 60_000 { self.sw1.lv.cur.retain(|_, c| c.pos.0 + 40_000 > slot); }
        self.sw1_lv_pos(slot);
        if self.sw1.sh.n_picks.load(Ordering::Acquire) > 0 {
            let v = std::mem::take(&mut *self.sw1.sh.picks.lock().unwrap_or_else(|e| e.into_inner()));
            self.sw1.sh.n_picks.store(0, Ordering::Release);
            if self.sw1.lv.on { let now = now_ns(); self.sw1.lv.wait.extend(v.into_iter().filter(|p| !p.0.is_empty()).map(|p| (p.0, p.1, now))); }
        }
        if self.sw1.lv.wait.is_empty() { return; }
        // ---- a slot SELLER named is SELLER's: its word on the slot is waited for
        for (v, t_slot, since) in std::mem::take(&mut self.sw1.lv.wait) {
            let s = v[0].r.s;
            // (SELLER runs: it is live and its thread is there)
            let (mut hers, mut unheard) = (false, false);
            if let (true, Some(_)) = (self.sl1.lv.on, self.sl1.tap.as_ref()) {
                let told = self.sl1.sh.told.load(Ordering::Acquire) + 2 >= s as u64;
                if !told && now_ns() < since + self.sw1.k.l.wait_ms * 1_000_000 && self.sh.cur_slot() < s as u64 { self.sw1.lv.wait.push((v, t_slot, since)); continue; }
                hers = self.sl1.sh.named(s).is_some(); unheard = !told;
                self.sw1.lv.n.waited += (now_ns() > since + 1_000_000) as u64; self.sw1.lv.n.unheard += unheard as u64;
            }
            self.sw1.lv.n.slots_offered += 1;
            for p in &v {
                self.sw1.lv.n.picks += 1;
                let r = if hers { Err(("sellers_slot", None, false)) } else { self.sw1_lv_try(p, t_slot, launch_of, reactive_open) };
                let Err((why, det, next)) = r else { break };
                *self.sw1.lv.n.skips.entry(why).or_default() += 1;
                let mut j = serde_json::json!({"ev": "sw1_skip", "why": why, "by": det, "slot": s, "mint": b58(&p.r.mint), "holder": b58(&p.r.holder), "nth": p.nth, "of": p.of, "chance": p.h, "worth": p.v, "clock": self.sh.cur_slot(), "t": now_ns()});
                if unheard { j["seller_not_heard"] = true.into(); }
                self.rec(j);
                if !next { break; }
            }
        }
    }
    /// our positions: a new one gets the exit it was named with (and no price exit), a due one is sold
    fn sw1_lv_pos(&mut self, slot: u64) {
        if self.pos.is_empty() && self.sw1.lv.q.is_empty() { self.sw1.lv.clock = self.sw1.lv.clock.max(slot); return; }
        let new: Vec<(u64, Pk, u64, u64)> = self.pos.values().filter(|p| p.exit.is_none() && !self.sw1.lv.q.contains_key(&p.pid) && self.x90_arm_of(p.w) == Some(SW1)).map(|p| (p.pid, p.mint, p.land.0, p.w)).collect();
        for (pid, m, land, w) in new { let g = self.sw1_given(w, land).unwrap_or(Given { w, slot: land, quiet: self.sw1.k.quiet.unwrap_or(1), cap: self.sw1.k.cap.unwrap_or(6) }); self.sw1.lv.q.insert(pid, (m, Quiet::new(land, g.quiet, g.cap))); }
        let pos = &self.pos;
        let gone: Vec<Pk> = self.sw1.lv.q.iter().filter(|(pid, x)| !pos.get(&x.0).is_some_and(|p| p.pid == **pid && p.exit.is_none())).map(|x| x.1 .0).collect();
        for m in gone { self.sw1.lv.sold.push_back((m, slot)); while self.sw1.lv.sold.len() > 16 { self.sw1.lv.sold.pop_front(); } }
        let pos = &self.pos;
        self.sw1.lv.q.retain(|pid, x| pos.get(&x.0).is_some_and(|p| p.pid == *pid && p.exit.is_none()));
        let next = slot > self.sw1.lv.clock;
        self.sw1.lv.clock = self.sw1.lv.clock.max(slot);
        let y = self.sw1.k.l.yield_ra;
        let due: Vec<(Pk, &'static str)> = self.sw1.lv.q.values().filter_map(|(m, x)| {
            // (asked on every tx: a full curve cannot be sold on)
            if self.sw1.lv.cur.get(m).is_some_and(|c| c.v >= SELL_AT) { return Some((*m, "sw1-curve-end")); }
            let ra = y && (self.sw1.lv.wanted == Some(*m) || self.rm.as_ref().is_some_and(|r| r.defer.iter().any(|d| d.mint == *m)));
            if ra { Some((*m, "sw1-yield")) } else if next { x.due(slot).map(|w| (*m, if w == "sl1-quiet" { "sw1-quiet" } else { "sw1-cap" })) } else { None }
        }).collect();
        self.sw1.lv.wanted = None;
        for (m, why) in due { if why == "sw1-yield" { self.sw1.lv.n.yields += 1; } self.exit(&m, why, slot, f64::NAN, now_ns()); }
    }
    /// what the failed tries of this engine's live time come to in 24 h (INFERRED: the rate so far; None: live for less than ten minutes)
    fn sw1_fees_day(&self) -> Option<f64> {
        let l = &self.sw1.lv;
        let s = l.live_s + l.live_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        (s >= 600.0).then(|| self.x90.arms[SW1].n.fee_failed as f64 / 1e9 * 86_400.0 / s)
    }
    pub(super) fn sw1_lv_json(&self) -> serde_json::Value {
        let (l, s, w, o) = (&self.sw1.lv, &self.sh.f47.sw1, &self.sh.f47.sww.k, Ordering::Relaxed);
        let k = self.sw1.k.l;
        let said = |x: u64| cap_said(x, |x| x.into());
        let tries = s.sent.load(o) + s.dry.load(o);
        let mut j = serde_json::json!({"on": l.on, "held": !l.on && (l.held || l.said.is_some()), "why": l.said, "limits": {"size": self.sw1_size(), "buys": said(k.buys), "fees": said(k.fees), "loss": said(k.loss)}, "dry": self.cfg.dry, "slots_offered": l.n.slots_offered, "picks": l.n.picks, "coin_slots": l.n.slots, "sl1_picks": l.n.sl1_picks,
            "skips": l.n.skips, "sales_seen": l.n.sales, "yields": l.n.yields, "waited_for_seller": l.n.waited, "seller_not_heard": l.n.unheard, "built_dry": s.dry.load(o), "sent": s.sent.load(o), "tries_a_coin_slot": if l.n.slots > 0 { (tries as f64 / l.n.slots as f64 * 100.0).round() / 100.0 } else { 0.0 },
            "live_h": ((l.live_s + l.live_at.map_or(0.0, |t| t.elapsed().as_secs_f64())) / 36.0).round() / 100.0, "failed_fees_sol": self.x90.arms[SW1].n.fee_failed as f64 / 1e9, "failed_fees_24h_at_this_rate": self.sw1_fees_day().map(|x| (x * 1e4).round() / 1e4),
            "not_sent": *s.skips.lock().unwrap_or_else(|e| e.into_inner()), "gave_way": w.gave_way.load(o), "blocklist_would": [l.n.bl_would, w.bl_would.load(o)], "arm": self.x90.arms[SW1].live_json(), "budget": self.x90.arms[SW1].budget,
            "caps": l.caps.as_ref().map(|c| serde_json::json!({"fills": c.fills, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "open": c.open.len(), "starts": c.starts}))});
        if k.peak { j["limits"]["loss_from"] = "peak".into(); if let Some(c) = l.caps.as_ref() { j["caps"]["best"] = c.best.into(); } }
        j
    }
    /// tick (only once it was live): the results, the limits, its status each minute
    pub(super) fn sw1_lv_tick(&mut self) {
        self.x90_drain(SW1);
        self.sw1_lv_caps();
        if self.sw1.lv.status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            let first = self.sw1.lv.status_at.replace(Instant::now()).is_none();
            if !first {
                let mut j = self.sw1_lv_json();
                j["ev"] = "sw1_live_status".into(); j["t"] = now_ns().into();
                let (c, s) = (self.sw1.lv.caps.clone().unwrap_or_default(), &self.sh.f47.sw1);
                self.line(format!("SW1 LIVE status: {}{} | slots {} -> coin-slots {} | tries {} | buys {} fees {:.4} realized {:+.4} SOL | failed tries at this rate {} SOL in 24 h (of the run's shared fee budget)", self.sw1.mode.s(), if self.cfg.dry { " (dry)" } else { "" }, self.sw1.lv.n.slots_offered, self.sw1.lv.n.slots,
                    s.sent.load(Ordering::Relaxed) + s.dry.load(Ordering::Relaxed), c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9, self.sw1_fees_day().map_or("-".into(), |x| format!("{x:.3}"))));
                self.rec(j);
            }
        }
    }
}
/// the shared pieces' own words name SELLER: ours
pub fn ren(w: &'static str) -> &'static str {
    match w { "sl1_max_fills" => "sw1_buys", "sl1_fee_cap" => "sw1_fees", "sl1_loss_cap" => "sw1_loss", "sl1_slot_over" => "sw1_slot_over", "sl1_no_check" => "sw1_no_check", "sl1_busy" => "sw1_busy", "sl1_ended" => "sw1_ended",
        "sl1_sale_seen" => "sw1_sale_seen", "sl1_reserve_lane" => "sw1_reserve_lane", "sl1_reserve_global" => "sw1_reserve_global", x => x }
}

#[cfg(test)]
#[path = "dip112_sw1live_tests.rs"]
mod dip112_sw1live_tests;
