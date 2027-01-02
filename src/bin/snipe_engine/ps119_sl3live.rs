// =====================================================================================================================
// dip114 SELLER 3 ("sl3_mode": "live"), THE SENDING PART: the tries of its picks, its positions' exits, its limits. The rule and the notes: ps118_sl3.rs, src/seller3.rs. The way of trading is
// SELLER2's (ps112_sl2live.rs; the sender's function, the guard with the holder's balance, the fixed limit are SELLER's, ps101_sl1live.rs). NO OTHER ARM SENDS ANYTHING OTHER THAN BEFORE.
// IT TAKES THREE THINGS to be live, each on purpose: the engine's start option `--presend-live-seller3 on` (without it the word is refused aloud), "sl3_mode": "live" in the control file, and what
//   `sl3_no` asks: its four limits written there, CROWDEXIT live, the re-arm path, the balances, the one-position rule, a whole caps file. From a running log only: a "live" at the first read, from off,
//   after a limit or after a refusal while it was live is HELD: write "log", then "live". It waits for SELLER2's files and 300 slots, and for its own two files, and then goes live by itself.
// NEVER LIVE BESIDE SELLER2 OR SWEEP: each refuses the other. SELLER2 must run on log (its scores are the list).
// LIMITS  sl3_size_cap · sl3_fee_cap · sl3_loss_cap · sl3_buys_day (24 rolling hours). None has a default, none can be "off". The last three reached: back to log, held, said aloud, an alert. They hold across
//   a restart of the engine in the run ("<dip-log>.sl3caps"). The run's kill switch, profit lock, breaker, pause and fee budget stop it as every arm.
// THE MOST SOL THAT CAN BE OUT AT ONCE IS THE SIZE CAP. A coin counts with its size while it is held (then nothing is tried), and "in the air" while a try for it can still land or its landing may not be
//   seen yet: a pick for slot s, made when s-2 was over, finds a coin in the air whose tries are good for s-1 or later. What does not fit beside the coins in the air is left out ("in_the_air"), never made
//   smaller. On one coin only one try can fill (the token account must not be there yet). So up to a cap of 0.49 one coin is out at a time: the coin after it waits until the tries before are over, one slot
//   longer with "sl3_next_slot"; with 0.98 two buys of 0.49 may be out, or one of 0.98. The loss cap and the buys a day are asked with everything in the air counted as bought (and lost).
// SIZE    0.49 or 0.98 by the forecast, at most the size cap and the run's per-buy cap.
// TRIES   13 for a coin-slot, at SELLER2's start time, price, plan cell and lanes (its keys, read at every change; its number of tries is not taken). Those over 8 are "extra" ones: they leave half of a
//   lane's own limit free (ps116_more.rs). A NOZOMI LANE IS PASSED OVER, whoever names it. No GBX. No lane of its own. In the sender's pass they come behind every other arm's.
//   sl3_next_slot off | on (default off): the tries of slot s are good for s + 1 too, where RA does not look at the coin then.
//   sl3_min_sold SOL (dip116; absent or 0: his account may hold 0.99 of what it held at the pick, dip115's tries byte for byte; else 0.1 to 10): the check asks for a sale of at least so much. THE SOL IS
//   WHAT THE CURVE PAYS OUT BEFORE THE FEE (the TradeEvent's "sol"), and all he sold since the pick counts together. `most_left`: the fewest tokens that bring it on the curve as our newest trade left
//   it, off his balance at the pick, never looser than 0.99. It is fixed when a coin-slot's tries are made, for all 13 of them and the next slot; another value in the file: from the next coin-slot on.
//   sl3_min_sold_small all | skip (default all): his whole bag brings less than that: nine tenths of it must be gone, or the pick is not tried ("bag_small", the next one may have the slot).
//   sl3_limit_x / sl3_limit_split (dip123, ps118_sl3.rs): the pick brings its price limit and says its factor; here they are only written down (sl3_slot, and the fill by its filling coin-slot).
// WHO GOES FIRST  T2, RA, BOTH, SELLER: as SELLER2 (its "sl2_ra_look", "sl2_yield", "sl2_inflight", "sl2_give_way", "sl2_blocklist" count here too).
// PICKS   only the notes' yes-list of the slot, best score first; a pick that cannot be tried for a reason of its own lets the next one in. A hole, a lost queue, an old model, an unknown holder: the notes
//   give nothing. Their thread or SELLER2's dead: back to log.
// THE WAY OUT  V3's: 2 slots without a buy of somebody else, 25 at most, 100 SOL on the curve; through the engine's normal sale, which waits for no RPC.
// RECORDS presend_live_arm / presend_attempt / _fill / _exit / _realized of kind "sl3", sl3_slot, sl3_skip, sl3_budget, sl3_caps, sl3_live_status each minute; run_end dip111_seller2.sl3_live
// =====================================================================================================================
use super::ps101_sl1live::{guard, Wn};
use super::ps118_sl3::Yes3;
use super::ps55_mh1::M3;
use super::ps90_x::{self as x90, XKeys, SL3};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::seller3::{GAP, SHARE, TRIES};
use arbx::seller_live::{CapKeys, Caps, Quiet, Shot, Shots, OFF};
use arbx::seller_paper::{SELL_AT, START_MAX};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const FLAG: &str = "--presend-live-seller3";
pub const NO_LIVE: &str = "SELLER 3 cannot be live in this run: the engine was not started with \"--presend-live-seller3 on\" (off | log)";
/// the biggest size the rule knows
pub const SIZE_TOP: f64 = 0.98;
/// tries that are not "extra"
const USUAL: u32 = 8;
/// V3's way out
const QUIET: u64 = 2;
const HOLD: u64 = 25;
/// a coin's window ends behind its last coin-slot: 0.98 in buys of 0.49 are two coins, a third may stand for a slot that is over
const WINDOWS: u64 = 3;
static OPEN: OnceLock<()> = OnceLock::new();
#[cfg(test)]
thread_local! { pub static TEST_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// the start option's word -> is it open?
pub fn open(v: Option<&str>) -> std::result::Result<bool, String> { match v { None | Some("off") => Ok(false), Some("on") => { let _ = OPEN.set(()); Ok(true) } Some(x) => Err(format!("{FLAG} {x}: on | off")) } }
pub fn opened() -> bool {
    #[cfg(test)]
    return TEST_OPEN.with(|t| t.get());
    #[cfg(not(test))]
    OPEN.get().is_some()
}
/// NOZOMI NEVER: most of its tries fail on purpose (its FAQ says not to send such ones), and it carries our sales
pub fn lane_no(name: &str, kind: arbx::config::SendKind, host: &str) -> bool { let nz = |s: &str| { let s = s.to_ascii_lowercase(); s.contains("nozomi") || s.contains("temporal") }; kind == arbx::config::SendKind::Nozomi || nz(name) || nz(host) }
pub fn lane_ok(p: &crate::send::Path) -> std::result::Result<(), &'static str> { if lane_no(&p.name, p.kind, p.host()) { Err("nozomi_never") } else { Ok(()) } }

/// dip116: a bag that brings less than the minimum: at most this part of it may be left
const SMALL_LEFT: f64 = 0.10;
/// dip116 "sl3_min_sold": the most he may still hold; the fewest tokens whose sale brings the minimum (None: the whole bag brings less)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Left { pub b: u64, pub tokens: Option<u64> }
/// `bal`: what he held at the pick; `share`: today's bound (0.99 of it); (v, t): the curve; `sol`: the minimum in lamports, before the fee. The curve pays floor(q x v / (t + q)) (arbx::dip::pump_sell_quote), so the
/// fewest q for `sol` is ceil(sol x t / (v - sol)). None: a small bag, and those are not tried
pub fn most_left(bal: u64, share: u64, v: u64, t: u64, sol: u64, small_skip: bool) -> Option<Left> {
    let q = if sol < v { u64::try_from((sol as u128 * t as u128).div_ceil((v - sol) as u128)).ok() } else { None }.filter(|q| *q < bal);
    match q { Some(q) => Some(Left { b: share.min(bal - q), tokens: Some(q) }), None if small_skip => None, None => Some(Left { b: share.min((bal as f64 * SMALL_LEFT).floor() as u64), tokens: None }) }
}

#[derive(Clone, Copy)]
struct Cv { v: u64, t: u64, fr: f64, pos: (u64, u32, i32) }
/// an open window: the coin, who is watched for which slot
struct Wm { id: u64, mint: Pk, sh: Arc<Wn>, who: VecDeque<(u64, Pk, Pk, u64)> }
/// a coin tried a moment ago: the last slot one of its tries can land in, what a buy of it costs
#[derive(Clone, Copy, Debug, PartialEq)]
struct Air { end: u64, spend: u64 }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub slots_offered: u64, pub picks: u64, pub slots: u64, pub skips: BTreeMap<&'static str, u64>, pub sales: u64, pub yields: u64, pub bl_would: u64, /// the most SOL (lamports) and coins that were in the air at once
    pub most: u64, pub coins: u64 }
#[derive(Default)]
pub struct Lv3 {
    /// it trades (dry: builds) now; it has been live in this run (its hooks run on: positions, results)
    pub on: bool, pub run: bool, /// "live" needs the word "log" first
    pub held: bool, /// the file says "live"
    pub asked: bool, /// the notes ran when the file was last read
    pub log: bool, pub said: Option<String>, pub caps: Option<Caps>, pub caps_path: Option<String>, wtx: Option<crossbeam_channel::Sender<Caps>>, werr: Arc<Mutex<Option<String>>>,
    cur: FxHashMap<Pk, Cv>, win: Vec<Wm>, air: BTreeMap<Pk, Air>, q: BTreeMap<u64, (Pk, Quiet)>, wanted: Option<Pk>, clock: u64, status_at: Option<Instant>, pub n: Cnt, read: VecDeque<u64>,
    /// a coin's last slot a try of ours can still land in; the coins we sold and when
    out: FxHashMap<Pk, u64>, sold: VecDeque<(Pk, u64)>, asked_at: Option<Instant>, /// (tests: the clock of the buys a day runs ahead by this many seconds)
    pub ahead: u64,
}
impl Lv3 { #[inline] pub fn any(&self) -> bool { self.run || self.asked } }
#[derive(Default)]
pub struct Sl3 { pub lv: Lv3, /// dip119: the start table of its sending plan 2 (ps125_sl3plan2.rs)
    pub p2: super::ps125_sl3plan2::Main, /// dip123: the coin-slots tried while a key of the price limit was there, for their fills' record (empty without one)
    pub lx: VecDeque<LxShot> }
/// dip123: a tried coin-slot: its window, its slot, the last slot a try can land in, its smallest amount of tokens, the limit used and its factor
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LxShot { w: u64, slot: u64, end: u64, min_out: u64, limit: f64, lx: arbx::seller3::Lx }
/// a pick that is not tried: why, a detail, the next one may have the slot
type No3 = (&'static str, Option<&'static str>, bool);

impl PsLive {
    fn sl3_now(&self) -> u64 { now_ns() / 1_000_000_000 + self.sl3.lv.ahead }
    /// the most one of its buys costs, and the most that is out at once (lamports)
    fn sl3_cap(&self) -> u64 { self.sl2.k.s3.size_cap.unwrap_or(0).min(self.cfg.size_cap) }
    fn sl3_keys(&self) -> CapKeys { let k = &self.sl2.k.s3; CapKeys { fills: OFF, fees: k.fee_cap.unwrap_or(0), loss: k.loss_cap.unwrap_or(0), peak: false } }
    /// a limit that is reached (or a loss cap no further buy fits under)
    fn sl3_hit(&self) -> Option<(&'static str, String)> {
        let c = self.sl3.lv.caps.as_ref()?;
        let (d, m) = (c.day(self.sl3_now()), self.sl2.k.s3.buys_day.unwrap_or(0));
        c.over(&self.sl3_keys(), self.sl3_cap()).map(|(w, t)| (ren(w), t)).or_else(|| (d >= m).then(|| ("sl3_buys_day", format!("{d} buys in 24 hours >= {m}"))))
    }
    /// why "live" cannot be now (None: it can). The caps file is opened here
    fn sl3_no(&mut self) -> Option<String> {
        if !opened() { return Some(NO_LIVE.into()); }
        let k = &self.sl2.k.s3;
        let unset: Vec<&str> = [("sl3_size_cap", k.size_cap.is_none()), ("sl3_fee_cap", k.fee_cap.is_none()), ("sl3_loss_cap", k.loss_cap.is_none()), ("sl3_buys_day", k.buys_day.is_none())].iter().filter(|x| x.1).map(|x| x.0).collect();
        if !unset.is_empty() { return Some(format!("live needs its four limits written in the control file: {} (no defaults, no \"off\")", unset.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if !self.cfg.rearm.on { return Some("live needs --presend-live-rearm on (its windows and positions are on that path)".into()); }
        if self.d43.book.is_none() { return Some("live needs --presend-live-tbal on (the holders' real balances)".into()); }
        if !self.cfg.one_position { return Some("live needs the one-position rule (--presend-live-one-position on)".into()); }
        if !self.cfg.dry && !self.cx68.is_live() { return Some("live needs CROWDEXIT live first (its start checks our guard program for this wallet)".into()); }
        // (held: it must not go live by itself the moment the other one leaves live)
        for (on, n, w) in [(self.sl2.lv.on || self.sl2.mode == M3::Live, "SELLER2", "sl2"), (self.sw1.lv.on, "SWEEP", "sw1")] {
            if on { self.sl3.lv.held = true; return Some(format!("{n} is live: the two are never live together. Put \"{w}\" to log, then write \"sl3_mode\" log and live again")); }
        }
        if self.sl3.lv.caps.is_none() {
            let Some(p) = self.sl3.lv.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.sl3caps"))) else { return Some("live needs --dip-log (its caps file is kept beside it)".into()) };
            match Caps::start(&p) {
                Ok(c) => {
                    let d = c.day(self.sl3_now());
                    self.rec(serde_json::json!({"ev": "sl3_caps", "path": p, "start": c.starts, "fills": c.fills, "buys_24h": d, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "t": now_ns()}));
                    self.line(format!("  SELLER 3 limits of this run (engine start {}): {d} buys in 24 hours, {} in all, {:.4} SOL fees, {:+.4} SOL realized{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9, if c.orphan > 0 { format!(", {:.3} SOL in positions an earlier engine left open (count as lost)", c.orphan as f64 / 1e9) } else { String::new() }));
                    self.sl3.lv.caps = Some(c); self.sl3.lv.caps_path = Some(p);
                }
                Err(e) => return Some(format!("its caps file: {e}")),
            }
        }
        let hit = self.sl3_hit();
        if hit.is_some() { self.sl3.lv.held = true; }
        hit.map(|(w, t)| format!("a limit is reached: {w} ({t})"))
    }
    /// what a "live" waits for by itself: SELLER2's files and 300 slots, its own two files
    fn sl3_warming(&self) -> Option<String> {
        if self.sl2.sh.s3.dead.load(Ordering::Acquire) { return Some("its notes' thread died: write \"sl3_mode\" off, then log".into()); }
        self.sl2_lv_warming().map(|e| format!("SELLER2 is not ready: {e}")).or_else(|| (!self.sl2.sh.s3.ready.load(Ordering::Acquire)).then(|| "its notes are not ready yet (the lines \"SL3 .. NOT taken\" say what is missing)".to_string()))
    }
    /// the control file was read, or the tick asks again: is it live now? What is said is said once
    pub(super) fn sl3_apply(&mut self, path: &str) {
        self.p2_apply();
        let (notes, live) = (self.sl2.mode != M3::Off && self.sl2.k.s3.on, self.sl2.k.s3.live);
        let was_log = std::mem::replace(&mut self.sl3.lv.log, notes);
        self.sl3.lv.asked = notes && live;
        if !self.sl3.lv.asked { self.sl3.lv.held = false; self.sl3.lv.said = None; self.sl3_sync(false); return; }
        if !was_log { self.sl3.lv.held = true; }
        let on = self.sl3.lv.on;
        let no = self.sl3_no().or_else(|| self.sl3.lv.held.then(|| "a live at the first read, from off, or after a limit, is HELD: write \"log\", then \"live\"".to_string())).or_else(|| if on { None } else { self.sl3_warming() });
        let Some(e) = no else { self.sl3.lv.said = None; self.sl3_sync(true); if !on { let m = self.sl3_meaning(); self.line(m); } return };
        // (no way back by itself from a live that was refused)
        if on { self.sl3.lv.held = true; }
        let cut = |s: &String| s.split(", ").next().unwrap_or("").to_string();
        let new = self.sl3.lv.said.as_ref().map(cut) != Some(cut(&e));
        self.sl3.lv.said = Some(e.clone());
        self.sl3_sync(false);
        if new {
            let waits = !self.sl3.lv.held && (e.starts_with("SELLER2 is not ready") || e.starts_with("its notes are not ready"));
            let mut j = serde_json::json!({"key": "sl3_mode", "err": e, "kept": "log", "path": path}); if waits { j["waits"] = true.into(); }
            self.sl2_out(false, j, format!("  PRESEND LIVE LEDGER MODES dip111: \"sl3_mode\" \"live\" {} ({e}): log", if waits { "WAITS and goes live by itself" } else { "REFUSED" }));
        }
    }
    /// on or off, and everything the others read of it
    fn sl3_sync(&mut self, on: bool) {
        let was = std::mem::replace(&mut self.sl3.lv.on, on);
        if !on && !was { return; }
        let (l, size) = (self.sl2.k.l, self.sl3_cap());
        // SELLER2's sending keys, as they are now
        self.sh.f47.sl3.cu_price.store(l.cu_price, Ordering::Relaxed);
        let s = &self.sh.f47.sw3;
        s.max_tries.store(TRIES as u32, Ordering::Relaxed); s.give_way.store(l.give_way, Ordering::Relaxed); s.cell.store(l.cell, Ordering::Relaxed); s.bl_log.store(!l.bl_live, Ordering::Relaxed);
        self.sh.f47.more3.set([TRIES; 3], USUAL, 0);
        let x = &mut self.x90.arms[SL3];
        x.k = XKeys { size, k: Some(TRIES as u64), max_windows: WINDOWS, exit_slots: Some(HOLD + 1), ..XKeys::sl1() };
        x.mode = if on { M3::Live } else { M3::Log };
        if on { x.budget = None; self.sl3.lv.run = true; }
        let h = &self.sl2.sh.s3;
        h.want.store(on, Ordering::Release);
        if on == was { return; }
        h.yes.lock().unwrap_or_else(|e| e.into_inner()).clear(); h.n_yes.store(0, Ordering::Release);
        if on { self.sl3_writer(); } else { self.x90_end_live(SL3, "mode"); }
    }
    fn sl3_meaning(&self) -> String {
        let (k, l, sol) = (&self.sl2.k.s3, &self.sl2.k.l, |x: Option<u64>| x.unwrap_or(0) as f64 / 1e9);
        format!("  SELLER 3 LIVE{}: buys of 0.49 or 0.98 SOL by its forecast, never over {} SOL, which is also the most that is out at once; behind V3's named holders, {TRIES} tries for each coin-slot from {} ms into the slot before{}, every try with the check on his balance and the slot, no nozomi; T2 / RA / BOTH / SELLER first; sold after {QUIET} slots without a buy, {HOLD} at the latest{}; blocklist {}; back to log at {} SOL fees of failed tries, {} SOL lost, {} buys in 24 hours",
            if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }, self.sl3_cap() as f64 / 1e9, l.start_ms, if k.next { ", good for the next slot too" } else { "" }, if k.min_sold > 0 { format!("; HIS SALE must have brought at least {} SOL before the fee (a smaller bag: {})", k.min_sold as f64 / 1e9, if k.small_skip { "no try" } else { "nine tenths of it gone" }) } else { String::new() }, if l.bl_live { "live" } else { "LOG ONLY" }, sol(k.fee_cap), sol(k.loss_cap), k.buys_day.unwrap_or(0)) + &k.p2.words() + &k.lx_words()
    }

    // ---- the limits ----
    fn sl3_writer(&mut self) {
        if self.sl3.lv.wtx.is_some() || self.sl2.no_threads { return; }
        let Some(p) = self.sl3.lv.caps_path.clone() else { return };
        let (tx, rx) = crossbeam_channel::unbounded::<Caps>();
        let err = self.sl3.lv.werr.clone();
        let run = move || while let Ok(mut c) = rx.recv() { while let Ok(n) = rx.try_recv() { c = n; } if let Err(e) = c.save(&p) { *err.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); } };
        match std::thread::Builder::new().name("sl3-caps".into()).spawn(run) { Ok(_) => self.sl3.lv.wtx = Some(tx), Err(e) => *self.sl3.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("no thread: {e}")) }
    }
    fn sl3_save(&mut self) {
        let Some(c) = self.sl3.lv.caps.clone() else { return };
        let bad = match (&self.sl3.lv.wtx, &self.sl3.lv.caps_path) { (Some(t), _) => t.send(c).err().map(|_| "its thread is gone".to_string()), (None, Some(p)) => c.save(p).err(), _ => Some("no path".into()) };
        if let Some(e) = bad { *self.sl3.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); }
    }
    pub(super) fn sl3_lv_failed(&mut self, fee: u64) { if let Some(c) = self.sl3.lv.caps.as_mut() { c.failed(fee); self.sl3_save(); } }
    pub(super) fn sl3_lv_fill(&mut self, w: u64) {
        if let Some(i) = self.sl3.lv.read.iter().position(|x| *x == w) { self.sl3.lv.read.remove(i); return; }
        let Some((m, s)) = self.x90.arms[SL3].live.get(&w).map(|l| (l.mint, l.spend)) else { return };
        let now = self.sl3_now();
        if let Some(c) = self.sl3.lv.caps.as_mut() { c.fill(&m, s); c.bought(now); self.sl3_save(); }
    }
    /// a fill of window `w` the feed did not show: a status read or a read of our token account found it
    pub(super) fn sl3_lv_read(&mut self, w: u64) {
        if self.x90_arm_of(w) != Some(SL3) { return; }
        self.sl3_lv_fill(w);
        if self.sl3.lv.read.len() >= 64 { self.sl3.lv.read.pop_front(); }
        self.sl3.lv.read.push_back(w);
    }
    /// tokens on a coin with no window named: ours, when our window on it sent tries and no other window came behind it (0: not ours)
    pub(super) fn sl3_lv_whose(&self, m: &Pk) -> u64 {
        let Some((w, l)) = self.x90.arms[SL3].live.iter().filter(|(_, l)| l.mint == *m && l.sent > 0).max_by_key(|x| *x.0) else { return 0 };
        if matches!(l.ended, Some("superseded") | Some("seller_first")) || self.quiet.get(m).is_some_and(|q| *q > l.en_slot) || self.win_behind(m, *w) { 0 } else { *w }
    }
    pub(super) fn sl3_lv_result(&mut self, w: u64, pnl: i64) {
        let Some(m) = self.x90.arms[SL3].live.get(&w).map(|l| l.mint) else { return };
        let now = self.sl3_now();
        // (a position nobody told us of is a buy as well)
        if let Some(c) = self.sl3.lv.caps.as_mut() { if !c.result(&m, pnl) { c.bought(now); } self.sl3_save(); }
    }
    /// BACK TO LOG, HELD, said aloud. An open position still goes out by its rules
    fn sl3_back(&mut self, why: &'static str, what: String) {
        self.sl3.lv.held = true; self.sl3.lv.said = Some(format!("{why}: {what}"));
        self.sl3_sync(false);
        self.x90.arms[SL3].budget = Some(why);
        self.rec(serde_json::json!({"ev": "sl3_budget", "name": x90::NAMES[SL3], "why": why, "what": what, "fills": self.sl3.lv.caps.as_ref().map(|c| c.fills), "t": now_ns()}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip111": {"sl3_mode": "log"}, "was": {"dip111": {"sl3_mode": "live"}}, "budget": why, "t": now_ns()}));
        self.line(format!("  SELLER 3 STOPPED ({why}: {what}): back to LOG and HELD (an open position still exits; it goes live again only by the words \"log\", then \"live\")"));
        self.alert(arbx::alerts::Level::Warning, "dip_x90_budget", why, "⏸️", "SELLER 3 back to LOG", arbx::alerts::format::Body::new().kv("why", why.to_string()).kv("what", what));
    }
    /// a limit is reached, or the caps cannot be written
    pub(super) fn sl3_lv_caps(&mut self) {
        if !self.sl3.lv.on { return; }
        let e = self.sl3.lv.werr.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((why, what)) = e.map(|e| ("sl3_caps_file", format!("its caps cannot be written: {e}"))).or_else(|| self.sl3_hit()) { self.sl3_back(why, what); }
    }

    // ---- the picks ----
    pub(super) fn sl3_lv_wanted(&mut self, m: &Pk) { if self.sl3.lv.q.values().any(|x| x.0 == *m) { self.sl3.lv.wanted = Some(*m); } }
    /// SELLER took a coin-slot (on any coin): no further try of ours
    pub(super) fn sl3_seller_first(&mut self) { for id in self.sl3.lv.win.iter().map(|w| w.id).collect::<Vec<_>>() { self.disarm(id, "seller_first"); } }
    /// dip115, for MARKHOR 2: the coin whose tries can land the longest, and until when
    pub(super) fn sl3_out_at(&self) -> Option<(Pk, u64)> { self.sl3.lv.air.iter().map(|(m, a)| (*m, a.end)).max_by_key(|x| x.1) }
    /// what the other coins in the air cost, and how many they are, seen by a pick on `but` for slot `s`
    fn sl3_air(&self, but: &Pk, s: u64) -> (u64, u64) { self.sl3.lv.air.iter().filter(|(m, a)| *m != but && a.end + 1 >= s).fold((0, 0), |x, (_, a)| (x.0 + a.spend, x.1 + 1)) }
    fn sl3_try(&mut self, y: &Yes3, t_slot: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> std::result::Result<(), No3> {
        let all = |w: &'static str| Err((w, None, false));
        let one = |w: &'static str| Err((w, None, true));
        let (l, p, s, k) = (self.sl2.k.l, y.p, y.slot as u64, TRIES as u32);
        // ---- the time
        let cs = self.sh.cur_slot();
        if cs >= s { return all("late"); }
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        let gap = if l.gap_ms > 0 { l.gap_ms * 1_000_000 } else { slot_ns / k as u64 };
        let t0 = arbx::fast::mono_ns().saturating_sub(now_ns().saturating_sub(t_slot)) + l.start_ms * 1_000_000;
        // ---- nothing held anywhere; the tries of the three sellers before us are over
        if !self.sl3.lv.q.is_empty() || self.sh.pause_pos.load(Ordering::Relaxed) || !self.pos.is_empty() { return all("position_open"); }
        if let Some((m, d)) = self.sl1_out_at() { if d + 1 >= s { return if m == p.mint { all("seller_first") } else { all("seller_in_flight") }; } }
        if let Some((_, d)) = self.sl2_out_at() { if d + 1 >= s { return all("seller2_in_flight"); } }
        if let Some((_, d)) = self.sw1_out_at() { if d + 1 >= s { return all("sweep_in_flight"); } }
        if self.sl3.lv.sold.iter().any(|(m, x)| *m == p.mint && s <= *x + GAP as u64) { return one("just_sold"); }
        // ---- the size: the forecast's under the cap; an open window signs with the size of its opening: never more than the pick asks for
        let (cap, id) = (self.sl3_cap(), self.sl3.lv.win.iter().find(|w| w.mint == p.mint).map(|w| w.id));
        // dip119 part 1 ("sl3_start"; None without the key: the start above, as ever): the start by the slot's leader and its place in his turn, never before now
        let st3 = self.p2_start(id.unwrap_or(self.wid + 1), s, l.start_ms, t0, gap);
        let t0 = st3.as_ref().map_or(t0, |x| x.0);
        let want = ((y.size * 1e9).round() as u64).min(cap);
        if want == 0 { return all("no_size"); }
        let spend = match id { None => want, Some(id) => match self.x90.arms[SL3].live.get(&id) { Some(l) if l.ended.is_none() => if l.spend > want { return one("window_is_bigger") } else { l.spend }, _ => return one("window_over") } };
        // ---- THE MOST THAT IS OUT AT ONCE: this one and every other coin whose tries may still land, under the size cap; the same under the loss cap and the buys a day
        let own = self.sl3.lv.air.get(&p.mint).filter(|a| a.end + 1 >= s).map_or(spend, |a| a.spend.max(spend));
        let (sol, n) = self.sl3_air(&p.mint, s);
        if sol + own > cap { return one("in_the_air"); }
        let day = self.sl3.lv.caps.as_ref().map_or(u64::MAX - 100, |c| c.day(self.sl3_now()));
        if !self.sl3.lv.caps.as_ref().is_some_and(|c| c.room(&self.sl3_keys(), sol + own)) || day + n + 1 > self.sl2.k.s3.buys_day.unwrap_or(0) { return all("caps"); }
        if id.is_some() { if self.rearm_halted() { return all("stopped"); } if self.paused47_peek() { return all("pause_window"); } if breaker_paused(&self.sh) { return all("breaker"); } }
        // ---- T2 / RA / BOTH first
        if !l.ra_try && self.sl1_lv_ra(&p.mint, s) { return one("ra_looks"); }
        // ---- his balance: known then and now, in one account, not sold yet
        let Some((acct, bal)) = p.real else { return one("no_balance") };
        let b = (bal as f64 * SHARE).floor() as u64;
        if b == 0 || b >= bal { return one("no_balance"); }
        // dip116: at least "sl3_min_sold" of SOL must have come out of his bag
        let (min, small) = (self.sl2.k.s3.min_sold, self.sl2.k.s3.small_skip);
        let (b, least) = if min == 0 { (b, None) } else {
            let Some(c) = self.sl3.lv.cur.get(&p.mint) else { return one("no_curve") };
            let Some(l) = most_left(bal, b, c.v, c.t, min, small) else { return one("bag_small") }; if l.b == 0 { return one("no_balance"); }
            (l.b, Some((l, c.v, c.t)))
        };
        match self.d43.book.as_ref().and_then(|q| q.one_account(&p.mint, &p.holder)) { Some((a, _)) if a != acct => return one("account_moved"), Some((_, q)) if q <= b => return one("sale_seen"), Some(_) => {} None => return one("no_balance") }
        if self.bl.is_some() { if let Some((_, role, _, _)) = self.bl_hit(&p.mint, &p.holder, "holder", None) { if l.bl_live { return Err(("blocklist", Some(role), true)); } self.sl3.lv.n.bl_would += 1; } }
        // ---- the fixed limit: from the price at the end of s-2, on this coin's curve
        let Some(c) = self.sl3.lv.cur.get(&p.mint).copied() else { return one("no_curve") };
        if !(p.v > 0.0) || p.v >= psrearm::RE_UNTRADE as f64 { return one("untradeable"); }
        if p.v >= START_MAX { return one("near_end"); }
        let vt = (c.v as f64 * c.t as f64 / p.v) as u64;
        let Some((min_out, lim, lim_v)) = pl::limit_min_out(p.v as u64, vt, spend, c.fr, y.limit) else { return one("untradeable") };
        let dl = if self.sl2.k.s3.next && (l.ra_try || !self.sl1_lv_ra(&p.mint, s + 1)) { 1 } else { 0 };
        let shot = Shot { slot: s, min_out, acct, b, lim, t0, gap, n: k, sent: 0, stop: None, dl };
        let mut j = serde_json::json!({"slot": s, "holder": b58(&p.holder), "acct": b58(&acct), "real": bal, "b": b, "score": p.sc, "f49": y.f[0], "f98": y.f[1], "limit": y.limit, "share": SHARE, "vsol2": p.v, "lim_vsol": lim_v, "min_out": min_out, "tries": k, "gap_ms": gap as f64 / 1e6, "start_ms": l.start_ms,
            "ms_left": t0 as f64 / 1e6 - arbx::fast::mono_ns() as f64 / 1e6, "dl": dl, "air": [n, sol as f64 / 1e9]});
        if let Some((_, x)) = st3.as_ref().filter(|x| x.1.table) { j["start_ms"] = x.ms.into(); }
        if let Some((l, v, t)) = least { j["min_sold"] = serde_json::json!({"sol": min as f64 / 1e9, "tokens": l.tokens, "small": l.tokens.is_none(), "bag_sol": arbx::dip::pump_sell_quote(v, t, bal).map(|x| x.0 as f64 / 1e9), "vsol": v, "vtok": t}); }
        // ---- the window is there: one more coin-slot; else it opens
        let id = if let Some(w) = self.sl3.lv.win.iter_mut().find(|w| w.mint == p.mint) {
            if !w.sh.shots.put(shot) { return one("window_over"); }
            w.who.push_back((s, p.holder, acct, b));
            while w.who.len() > 4 { w.who.pop_front(); }
            let id = w.id;
            self.x90_extend(SL3, id, shot.end());
            id
        } else {
            let launch = self.x90_gate(SL3, &p.mint, cs, c.v, true, launch_of, reactive_open).map_err(|e| (e.0, e.2, !matches!(e.0, "stopped" | "pause_window" | "breaker" | "rearm_off" | "max_windows")))?;
            let id = self.wid + 1;
            let w = Arc::new(Wn { shots: Shots::default(), g: guard(self.cx68.program, self.cx68.allowlist), out: AtomicU64::new(0) });
            if !w.shots.put(shot) { return one("no_balance"); }
            self.sh.f47.sl3.put(id, w.clone());
            self.sl3.lv.win.push(Wm { id, mint: p.mint, sh: w, who: VecDeque::from([(s, p.holder, acct, b)]) });
            let cw = self.sl3.lv.n.slots;
            let old = { let k = &mut self.x90.arms[SL3].k; (std::mem::replace(&mut k.size, spend), std::mem::replace(&mut k.limit, y.limit)) };
            let got = self.x90_arm_live(SL3, p.mint, launch, cw, p.holder, s - 2, shot.end(), (c.v, c.t, c.fr, c.pos), None, j.clone(), serde_json::json!({"seller3": j.clone()}));
            { let k = &mut self.x90.arms[SL3].k; k.size = old.0; k.limit = old.1; }
            if got != Some(id) { self.sh.f47.sl3.close(id); self.sl3.lv.win.retain(|w| w.id != id); return all("not_armed"); }
            self.bl_send_refresh(&p.mint, None);
            id
        };
        let a = self.sl3.lv.air.entry(p.mint).or_insert(Air { end: 0, spend: 0 }); *a = Air { end: a.end.max(shot.end()), spend: own };
        let c = &mut self.sl3.lv.n; c.most = c.most.max(sol + own); c.coins = c.coins.max(n + 1); c.slots += 1;
        let mut r = j;
        if let Some((_, x)) = &st3 { r["start"] = self.p2_note(id, s, x); }
        super::ps118_sl3::put_lx(&mut r, &y.lx);
        if y.lx.side.is_some() { let l = &mut self.sl3.lx; if l.len() >= 256 { l.pop_front(); } l.push_back(LxShot { w: id, slot: s, end: shot.end(), min_out, limit: y.limit, lx: y.lx }); }
        r["ev"] = "sl3_slot".into(); r["w"] = id.into(); r["mint"] = b58(&p.mint).into(); r["t"] = now_ns().into(); r["dry"] = self.cfg.dry.into(); r["size"] = (spend as f64 / 1e9).into();
        self.rec(r);
        Ok(())
    }
    /// dip123 (rec(), only while `lx` holds something): A FILL OF OURS SAYS THE FACTOR OF THE COIN-SLOT WHOSE TRY FILLED. A window may hold coin-slots of both sides: the try's smallest amount of tokens names
    /// its coin-slot, and it landed in the slot before, in it, or up to its last one. More than one that fits with different factors, or none (a fill known by a status read only): nothing is written
    pub(super) fn sl3_lx_rec(&self, v: &mut serde_json::Value) {
        if v["ev"] != "presend_live_fill" { return; }
        let (Some(w), Some(m), Some(s)) = (v["w"].as_u64(), v["min_out"].as_u64(), v["slot"].as_u64()) else { return };
        let mut it = self.sl3.lx.iter().rev().filter(|x| x.w == w && x.min_out == m && s + 1 >= x.slot && s <= x.end);
        let Some(x) = it.next() else { return }; if it.any(|y| y.lx != x.lx) { return; }
        super::ps118_sl3::put_lx(v, &x.lx); v["limit_used"] = x.limit.into(); v["limit_slot"] = x.slot.into();
    }
    /// disarm(): the last slot a try of this window can still land in (None: not ours; Some(0): no try went out)
    pub(super) fn sl3_hi(&self, id: u64) -> Option<u64> { if !self.sl3.lv.run { return None; } let w = self.sh.f47.sl3.get(id)?; w.shots.close(); Some(w.out.load(Ordering::SeqCst)) }
    pub(super) fn sl3_dl(&self, id: u64) -> u64 { if !self.sl3.lv.run { return 0; } self.sh.f47.sl3.get(id).map_or(0, |w| w.shots.dl()) }
    /// "a try of window `id` on `mint` can land until slot `d`": with SELLER2's "sl2_inflight" "free" it is our own mark and keeps nobody waiting (true); else the engine's `quiet` takes it
    pub(super) fn sl3_mark(&mut self, id: u64, mint: &Pk, d: u64) -> bool {
        if !self.sl3.lv.run || !self.sl2.k.l.free || self.sh.f47.sl3.get(id).is_none() { return false; }
        let q = self.sl3.lv.out.entry(*mint).or_default(); *q = (*q).max(d);
        true
    }
    /// the last slot a try of ours on `mint` can land in (0: none known): our token account is not closed before it
    pub(super) fn sl3_last_out(&self, mint: &Pk) -> u64 { if self.sl3.lv.out.is_empty() { 0 } else { self.sl3.lv.out.get(mint).copied().unwrap_or(0) } }
    pub(super) fn sl3_out_sweep(&mut self, slot_now: u64) { if self.sl3.lv.out.is_empty() { return; } let atas = &self.atas; self.sl3.lv.out.retain(|m, d| *d + 300 >= slot_now || atas.contains_key(m)); }
    pub(super) fn sl3_live_ended(&mut self, id: u64) { self.sl3.lv.win.retain(|w| w.id != id); }

    /// ONE EXECUTED TX, the very END of on_exec, behind every other arm's part: the curves, his sale, the buys behind our position, the exits, the picks
    pub(super) fn sl3_lv_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        for (i, e) in x.trades.iter().enumerate().filter(|(_, e)| e.vsol > 0) {
            let l = &mut self.sl3.lv;
            l.cur.insert(e.mint, Cv { v: e.vsol, t: e.vtok, fr: arbx::presend::fee_rate(e.fbps, e.cbps), pos: (slot, x.index as u32, i as i32) });
            if e.user == self.user { continue; }
            if e.buy { for q in l.q.values_mut().filter(|q| q.0 == e.mint) { q.1.buy(slot); } continue; }
            // HIS SALE: his account is at or under B now (or we do not know it any more): nothing more for this slot and the next
            if let Some(w) = l.win.iter().find(|w| w.mint == e.mint) {
                let mut n = 0;
                for (_, h, acct, b) in w.who.iter().filter(|q| q.1 == e.user) { if self.d43.book.as_ref().and_then(|k| k.one_account(&e.mint, h)).is_none_or(|(a, q)| a != *acct || q <= *b) { n += w.sh.shots.sale(acct, slot); } }
                if n > 0 { l.n.sales += 1; }
            }
        }
        if self.sl3.lv.cur.len() > 60_000 { self.sl3.lv.cur.retain(|_, c| c.pos.0 + 40_000 > slot); }
        self.sl3_pos(slot);
        // (SELLER's picks of the slot came before ours: they are looked at first)
        if self.sl2.sh.s3.n_yes.load(Ordering::Acquire) == 0 || (self.sl1.lv.on && self.sl1.sh.n_picks.load(Ordering::Acquire) > 0) { return; }
        let v = { let h = &self.sl2.sh.s3; let v = std::mem::take(&mut *h.yes.lock().unwrap_or_else(|e| e.into_inner())); h.n_yes.store(0, Ordering::Release); v };
        if !self.sl3.lv.on { return; }
        self.sl3.lv.air.retain(|_, a| a.end + 8 > slot);
        for (_, v, t_slot) in v {
            self.sl3.lv.n.slots_offered += 1;
            for y in v {
                self.sl3.lv.n.picks += 1;
                let Err((why, det, next)) = self.sl3_try(&y, t_slot, launch_of, reactive_open) else { if self.mk2.lv.run { self.mk2_first_out("seller3_first"); } break };
                *self.sl3.lv.n.skips.entry(why).or_default() += 1;
                self.rec(serde_json::json!({"ev": "sl3_skip", "why": why, "by": det, "slot": y.slot, "mint": b58(&y.p.mint), "holder": b58(&y.p.holder), "score": y.p.sc, "size": y.size, "clock": self.sh.cur_slot(), "t": now_ns()}));
                if !next { break; }
            }
        }
    }
    /// our positions: a new one gets its exit (and no price exit), a due one is sold
    fn sl3_pos(&mut self, slot: u64) {
        if self.pos.is_empty() && self.sl3.lv.q.is_empty() { self.sl3.lv.clock = self.sl3.lv.clock.max(slot); return; }
        let new: Vec<(u64, Pk, u64)> = self.pos.values().filter(|p| p.exit.is_none() && !self.sl3.lv.q.contains_key(&p.pid) && self.x90_arm_of(p.w) == Some(SL3)).map(|p| (p.pid, p.mint, p.land.0)).collect();
        for (pid, m, land) in new { self.sl3.lv.q.insert(pid, (m, Quiet::new(land, QUIET, HOLD))); }
        let pos = &self.pos;
        let gone: Vec<Pk> = self.sl3.lv.q.iter().filter(|(pid, x)| !pos.get(&x.0).is_some_and(|p| p.pid == **pid && p.exit.is_none())).map(|x| x.1 .0).collect();
        for m in gone { self.sl3.lv.sold.push_back((m, slot)); while self.sl3.lv.sold.len() > 16 { self.sl3.lv.sold.pop_front(); } }
        let pos = &self.pos;
        self.sl3.lv.q.retain(|pid, x| pos.get(&x.0).is_some_and(|p| p.pid == *pid && p.exit.is_none()));
        let next = slot > self.sl3.lv.clock;
        self.sl3.lv.clock = self.sl3.lv.clock.max(slot);
        let y = self.sl2.k.l.yield_ra;
        let due: Vec<(Pk, &'static str)> = self.sl3.lv.q.values().filter_map(|(m, x)| {
            if self.sl3.lv.cur.get(m).is_some_and(|c| c.v >= SELL_AT) { return Some((*m, "sl3-curve-end")); }
            let ra = y && (self.sl3.lv.wanted == Some(*m) || self.rm.as_ref().is_some_and(|r| r.defer.iter().any(|d| d.mint == *m)));
            if ra { Some((*m, "sl3-yield")) } else if next { x.due(slot).map(|w| (*m, if w == "sl1-quiet" { "sl3-quiet" } else { "sl3-cap" })) } else { None }
        }).collect();
        self.sl3.lv.wanted = None;
        for (m, why) in due { if why == "sl3-yield" { self.sl3.lv.n.yields += 1; } self.exit(&m, why, slot, f64::NAN, now_ns()); }
    }
    pub(super) fn sl3_lv_json(&self) -> serde_json::Value {
        let (l, s, w, k, o) = (&self.sl3.lv, &self.sh.f47.sl3, &self.sh.f47.sw3, &self.sl2.k.s3, Ordering::Relaxed);
        let sol = |x: u64| x as f64 / 1e9;
        let mut j = serde_json::json!({"on": l.on, "held": !l.on && l.held, "why": l.said, "limits": {"size_cap": sol(self.sl3_cap()), "fees": k.fee_cap.map(sol), "loss": k.loss_cap.map(sol), "buys_day": k.buys_day}, "next_slot": k.next, "dry": self.cfg.dry, "slots_offered": l.n.slots_offered, "picks": l.n.picks, "slots": l.n.slots, "skips": l.n.skips, "sales_seen": l.n.sales, "yields": l.n.yields,
            "most_out": sol(l.n.most), "most_coins": l.n.coins, "built_dry": s.dry.load(o), "sent": s.sent.load(o), "not_sent": *s.skips.lock().unwrap_or_else(|e| e.into_inner()), "gave_way": w.gave_way.load(o), "blocklist_would": [l.n.bl_would, w.bl_would.load(o)], "tries": self.sh.f47.more3.json(), "arm": self.x90.arms[SL3].live_json(), "budget": self.x90.arms[SL3].budget,
            "caps": l.caps.as_ref().map(|c| serde_json::json!({"fills": c.fills, "buys_24h": c.day(self.sl3_now()), "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "open": c.open.len(), "starts": c.starts}))});
        if k.min_sold > 0 { j["limits"]["min_sold"] = sol(k.min_sold).into(); j["limits"]["min_sold_small"] = if k.small_skip { "skip" } else { "all" }.into(); }
        if let Some(x) = self.p2_json() { j["plan2"] = x; }
        j
    }
    /// tick (once the file asked for live): a live that waited; the threads it lives on; the results, the limits, its status each minute
    pub(super) fn sl3_tick(&mut self) {
        let l = &mut self.sl3.lv;
        if l.asked && !l.on && !l.held && l.asked_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            l.asked_at = Some(Instant::now());
            let (was, path) = (self.sl2_state(), self.sl2.ctl.as_ref().map_or(String::new(), |c| c.0.clone()));
            self.sl3_apply(&path);
            if self.sl3.lv.on { self.sl2_moved(was, &path); }
        }
        if !self.sl3.lv.run { return; }
        if self.sl3.lv.on {
            let dead = if self.sl2.dead || self.sl2.tap.is_none() { Some("SELLER2's thread does not run") } else if self.sl2.sh.s3.dead.load(Ordering::Acquire) { Some("its notes' thread died") } else if self.sl2.lv.on || self.sw1.lv.on { Some("SELLER2 or SWEEP is live") } else { None };
            if let Some(w) = dead { self.sl3_back("sl3_no_picks", w.into()); }
        }
        self.x90_drain(SL3);
        self.sl3_lv_caps();
        if self.sl3.lv.status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            let first = self.sl3.lv.status_at.replace(Instant::now()).is_none();
            if !first {
                let mut j = self.sl3_lv_json();
                j["ev"] = "sl3_live_status".into(); j["t"] = now_ns().into();
                let c = self.sl3.lv.caps.clone().unwrap_or_default();
                self.line(format!("SL3 LIVE status: {}{} | picks {} -> coin-slots {} | tries {} | fills {} fees {:.4} realized {:+.4} SOL", if self.sl3.lv.on { "live" } else { "log" }, if self.cfg.dry { " (dry)" } else { "" }, self.sl3.lv.n.picks, self.sl3.lv.n.slots,
                    self.sh.f47.sl3.sent.load(Ordering::Relaxed) + self.sh.f47.sl3.dry.load(Ordering::Relaxed), c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9));
                self.rec(j);
            }
        }
    }
}
/// the shared pieces' own words name SELLER: ours
pub fn ren(w: &'static str) -> &'static str {
    match w { "sl1_fee_cap" => "sl3_fee_cap", "sl1_loss_cap" => "sl3_loss_cap", "sl1_slot_over" => "sl3_slot_over", "sl1_no_check" => "sl3_no_check", "sl1_busy" => "sl3_busy", "sl1_ended" => "sl3_ended", "sl1_sale_seen" => "sl3_sale_seen", "sl1_reserve_lane" => "sl3_reserve_lane",
        "sl1_reserve_global" => "sl3_reserve_global", x => x }
}

#[cfg(test)]
#[path = "dip114_sl3live_tests.rs"]
mod dip114_sl3live_tests;
