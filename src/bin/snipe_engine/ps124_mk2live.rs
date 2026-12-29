// =====================================================================================================================
// dip115 MARKHOR 2, THE CURVE PART'S BUYING AND SELLING ("mk2_mode": "live"). The rule, its models and the notes: ps120_mk2.rs, src/markhor.rs. The way of trading is SELLER 3's (ps119_sl3live.rs), copied, not shared:
// the sender's function, the guard with the holder's balance and the fixed limit are SELLER's (ps101_sl1live.rs). NO OTHER ARM SENDS ANYTHING OTHER THAN BEFORE, and no score or pick of another arm is read here.
// IT TAKES THREE THINGS to be live, each on purpose: the engine's start option `--presend-live-markhor2-curve on` (without it the word is refused aloud), "mk2_mode": "live" in the control file, and what `mk2_no`
//   asks: its five limits written there, CROWDEXIT live, the re-arm path, the balances, the one-position rule, a whole caps file. From a running log only: a "live" at the first read, from off, after a limit or
//   after a refusal while it was live is HELD: write "log", then "live". It waits for its own files and its 300 slots and then goes live by itself. The pools part has an option, a word and limits of its own.
// NEVER LIVE BESIDE SELLER2 OR SWEEP (they do not know this arm): it does not start then, and goes back to log when one of them goes live.
// LIMITS  mk2_size_cap (a buy; a bigger choice of the rule is bought at the cap) · mk2_out_cap (all that is out at once) · mk2_fee_cap · mk2_loss_cap · mk2_buys_day (24 rolling hours). None has a default, none can be
//   "off". The last three reached: back to log, held, said aloud, an alert. They hold across a restart of the engine in the run ("<dip-log>.mk2caps"). The run's kill switch, profit lock, breaker, pause and fee
//   budget stop it as every arm.
// POSITIONS  The rule has two at once. The engine's ONE-POSITION RULE is not touched: while anything is held, nothing of this arm is tried. So two are out only when the tries of two coins were in the air together
//   (at most two coins, under mk2_out_cap). A coin counts from its first try until that try's landing would have been seen.
// WHO GOES FIRST  T2, RA, BOTH, SELLER, SELLER 3. A coin of theirs is not tried; their window on our coin ends ours; while tries of SELLER or SELLER 3 can still land on ANY coin nothing of ours goes out, and a
//   coin-slot either of them takes ends our windows ("seller_first", "seller3_first"). None of them waits for us.
// TRIES   the rule's 13 for a coin-slot, good for that slot alone, evenly over one slot's time from mk2_start_ms (160) into the slot before. Those over 8 are "extra" ones: they leave half of a lane's own limit free. A
//   NOZOMI LANE IS PASSED OVER. No GBX. In the sender's pass they come behind every other arm's.
// THE WINDOW'S NUMBER comes from a counter of this arm alone, in a range of its own (from `MK0` on): the run's counter picks the lanes and the plan window of every arm's tries, and must not be moved by this arm.
// PICKS   only the notes' yes-list of the slot, most expected money first. A holder or a launcher our own buys lost 0.8 SOL on since the model's day began is left alone (the frozen rule's; here by our real results).
// THE WAY OUT  the rule's: 2 slots without a buy of somebody else, 25 at most, 100 SOL on the curve; through the engine's normal sale, which waits for no RPC. RA's wish for the coin sells it earlier.
// RECORDS presend_live_arm / presend_attempt / _fill / _exit / _realized of kind "mk2", mk2_slot, mk2_skip, mk2_budget, mk2_caps, mk2_live_status each minute; run_end dip115_markhor2.live
// =====================================================================================================================
use super::ps101_sl1live::{guard, Wn};
use super::ps111_keys::L2Keys;
use super::ps120_mk2::YesM;
use super::ps55_mh1::M3;
use super::ps90_x::{self as x90, XKeys, MK2};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::markhor::{CAP, GAP, NPOS};
use arbx::seller_live::{CapKeys, Caps, Quiet, Shot, Shots, OFF};
use arbx::seller_paper::{SELL_AT, START_MAX};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const FLAG: &str = "--presend-live-markhor2-curve";
pub const NO_LIVE: &str = "MARKHOR 2's curve part cannot be live in this run: the engine was not started with \"--presend-live-markhor2-curve on\" (off | log)";
/// the biggest size the rule buys
pub const SIZE_TOP: f64 = 1.0;
/// the study's landing places are those of 13 tries
pub const TRIES: u8 = 13;
/// tries that are not "extra"
const USUAL: u32 = 8;
/// his balance must have fallen under this part of what he held (the rule's: any sale of 1 % or more)
const SHARE: f64 = 0.99;
/// what he holds by the notes' count of his trades and by his real token account: as much apart as this and he is not tried (as the pools')
const APART: f64 = 0.001;
const QUIET: u64 = 2;
const HOLD: u64 = 25;
/// two coins, a third window may stand for a slot that is over
const WINDOWS: u64 = NPOS as u64 + 1;
/// this arm's window numbers begin here (dip46's probe windows 1 << 40, MC2's 1 << 41, LC1's catches 1 << 42; the run's count from 1)
pub const MK0: u64 = 1 << 43;
pub fn is_mk2_id(w: u64) -> bool { (MK0..MK0 + (1 << 40)).contains(&w) }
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

/// the sending part's keys: five limits (None = not said, no live), when the first try leaves, what a try pays (0: as the run)
#[derive(Clone, Debug, PartialEq)]
pub struct LKeysM { pub live: bool, pub size_cap: Option<u64>, pub out_cap: Option<u64>, pub fee_cap: Option<u64>, pub loss_cap: Option<u64>, pub buys_day: Option<u64>, pub start_ms: u64, pub cu_price: u64 }
impl Default for LKeysM { fn default() -> LKeysM { LKeysM { live: false, size_cap: None, out_cap: None, fee_cap: None, loss_cap: None, buys_day: None, start_ms: 160, cu_price: 0 } } }
pub const LKEYS: [&str; 7] = ["mk2_size_cap", "mk2_out_cap", "mk2_fee_cap", "mk2_loss_cap", "mk2_buys_day", "mk2_start_ms", "mk2_cu_price"];
impl LKeysM {
    /// only what was said, or differs from the default, stands in the state
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let sol = |x: Option<u64>| serde_json::Value::from(x.map(|x| x as f64 / 1e9)); let v = |k: &LKeysM| -> [serde_json::Value; 7] { [sol(k.size_cap), sol(k.out_cap), sol(k.fee_cap), sol(k.loss_cap), k.buys_day.into(), k.start_ms.into(), k.cu_price.into()] };
        LKEYS.into_iter().zip(v(self)).zip(v(&LKeysM::default())).filter(|x| x.0 .1 != x.1).map(|x| x.0).collect()
    }
    /// None: not a key of this part
    pub fn set(&mut self, key: &str, x: &serde_json::Value) -> Option<Result<(), String>> {
        let sol = |hi: f64| x.as_f64().filter(|v| *v >= 0.001 && *v <= hi).map(|v| Some((v * 1e9).round() as u64)).ok_or_else(|| format!("a number 0.001..{hi} (SOL; no \"off\")")); let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}"));
        let r = match key {
            "mk2_size_cap" => sol(SIZE_TOP).map(|v| self.size_cap = v), "mk2_out_cap" => sol(SIZE_TOP * NPOS as f64).map(|v| self.out_cap = v), "mk2_fee_cap" => sol(10.0).map(|v| self.fee_cap = v), "mk2_loss_cap" => sol(5.0).map(|v| self.loss_cap = v),
            "mk2_buys_day" => i(1, 5_000).map(|v| self.buys_day = Some(v)), "mk2_start_ms" => i(0, 400).map(|v| self.start_ms = v), "mk2_cu_price" => i(0, 200_000_000).map(|v| self.cu_price = v), _ => return None,
        };
        Some(r)
    }
    pub fn unset(&self) -> Vec<&'static str> { [("mk2_size_cap", self.size_cap.is_none()), ("mk2_out_cap", self.out_cap.is_none()), ("mk2_fee_cap", self.fee_cap.is_none()), ("mk2_loss_cap", self.loss_cap.is_none()), ("mk2_buys_day", self.buys_day.is_none())].iter().filter(|x| x.1).map(|x| x.0).collect() }
}

#[derive(Clone, Copy)]
struct Cv { v: u64, t: u64, fr: f64, pos: (u64, u32, i32) }
/// an open window: the coin, who is watched for which slot
struct Wm { id: u64, mint: Pk, sh: Arc<Wn>, who: VecDeque<(u64, Pk, Pk, u64)> }
/// a coin tried a moment ago: the last slot one of its tries can land in, what a buy of it costs
#[derive(Clone, Copy, Debug, PartialEq)]
struct Air { end: u64, spend: u64 }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub slots_offered: u64, pub picks: u64, pub slots: u64, pub skips: BTreeMap<&'static str, u64>, pub sales: u64, pub yields: u64, /// the most SOL (lamports) and coins that were in the air at once
    pub most: u64, pub coins: u64 }
#[derive(Default)]
pub struct LvM {
    /// it trades (dry: builds) now; it has been live in this run (its hooks run on: positions, results)
    pub on: bool, pub run: bool, /// "live" needs the word "log" first
    pub held: bool, /// the file says "live"
    pub asked: bool, /// the notes ran when the file was last read
    pub log: bool, pub said: Option<String>, pub caps: Option<Caps>, pub caps_path: Option<String>, wtx: Option<crossbeam_channel::Sender<Caps>>, werr: Arc<Mutex<Option<String>>>,
    cur: FxHashMap<Pk, Cv>, win: Vec<Wm>, air: BTreeMap<Pk, Air>, q: BTreeMap<u64, (Pk, Quiet)>, wanted: Option<Pk>, clock: u64, status_at: Option<Instant>, pub n: Cnt, read: VecDeque<u64>, /// windows armed so far: the arm's own counter
    pub wid: u64, /// who a window's buy was made behind (holder, launcher); what our results say of them (SOL) since the model's day began, which day that is
    of: FxHashMap<u64, [u64; 2]>, by: [FxHashMap<u64, f64>; 2], day: u32,
    /// a coin's last slot a try of ours can still land in; the coins we sold and when
    out: FxHashMap<Pk, u64>, sold: VecDeque<(Pk, u64)>, asked_at: Option<Instant>, /// (tests: the clock of the buys a day runs ahead by this many seconds)
    pub ahead: u64,
}
impl LvM { #[inline] pub fn any(&self) -> bool { self.run || self.asked } }
/// a pick that is not tried: why, a detail, the next one may have the slot
type NoM = (&'static str, Option<&'static str>, bool);

impl PsLive {
    fn mk2_now(&self) -> u64 { now_ns() / 1_000_000_000 + self.mk2.lv.ahead }
    /// the most one of its buys costs; the most that is out at once (lamports)
    fn mk2_top(&self) -> u64 { self.mk2.k.l.size_cap.unwrap_or(0).min(self.cfg.size_cap) }
    fn mk2_outcap(&self) -> u64 { self.mk2.k.l.out_cap.unwrap_or(0) }
    fn mk2_capkeys(&self) -> CapKeys { let k = &self.mk2.k.l; CapKeys { fills: OFF, fees: k.fee_cap.unwrap_or(0), loss: k.loss_cap.unwrap_or(0), peak: false } }
    /// a limit that is reached (or a loss cap no further buy fits under)
    fn mk2_hit(&self) -> Option<(&'static str, String)> {
        let c = self.mk2.lv.caps.as_ref()?;
        let (d, m) = (c.day(self.mk2_now()), self.mk2.k.l.buys_day.unwrap_or(0));
        c.over(&self.mk2_capkeys(), self.mk2_top().min(self.mk2_outcap())).map(|(w, t)| (ren(w), t)).or_else(|| (d >= m).then(|| ("mk2_buys_day", format!("{d} buys in 24 hours >= {m}"))))
    }
    /// why "live" cannot be now (None: it can). The caps file is opened here
    fn mk2_no(&mut self) -> Option<String> {
        if !opened() { return Some(NO_LIVE.into()); }
        let unset = self.mk2.k.l.unset();
        if !unset.is_empty() { return Some(format!("live needs its five limits written in the control file: {} (no defaults, no \"off\")", unset.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if !self.cfg.rearm.on { return Some("live needs --presend-live-rearm on (its windows and positions are on that path)".into()); }
        if self.d43.book.is_none() { return Some("live needs --presend-live-tbal on (the holders' real balances)".into()); }
        if !self.cfg.one_position { return Some("live needs the one-position rule (--presend-live-one-position on)".into()); }
        if !self.cfg.dry && !self.cx68.is_live() { return Some("live needs CROWDEXIT live first (its start checks our guard program for this wallet)".into()); }
        // (held: it must not go live by itself the moment the other one leaves live)
        if let Some((n, w)) = self.mk2_beside() { self.mk2.lv.held = true; return Some(format!("{n} is live: MARKHOR 2's curve part is never live beside it. Put \"{w}\" to log, then write \"mk2_mode\" log and live again")); }
        if self.mk2.lv.caps.is_none() {
            let Some(p) = self.mk2.lv.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.mk2caps"))) else { return Some("live needs --dip-log (its caps file is kept beside it)".into()) };
            match Caps::start(&p) {
                Ok(c) => {
                    let d = c.day(self.mk2_now());
                    self.rec(serde_json::json!({"ev": "mk2_caps", "path": p, "start": c.starts, "fills": c.fills, "buys_24h": d, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "t": now_ns()}));
                    self.line(format!("  MARKHOR 2 curve, limits of this run (engine start {}): {d} buys in 24 hours, {} in all, {:.4} SOL fees, {:+.4} SOL realized{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9, if c.orphan > 0 { format!(", {:.3} SOL in positions an earlier engine left open (count as lost)", c.orphan as f64 / 1e9) } else { String::new() }));
                    self.mk2.lv.caps = Some(c); self.mk2.lv.caps_path = Some(p);
                }
                Err(e) => return Some(format!("its caps file: {e}")),
            }
        }
        let hit = self.mk2_hit();
        if hit.is_some() { self.mk2.lv.held = true; }
        hit.map(|(w, t)| format!("a limit is reached: {w} ({t})"))
    }
    /// SELLER2 or SWEEP live (or asked for): their sending parts do not know this arm
    fn mk2_beside(&self) -> Option<(&'static str, &'static str)> { if self.sl2.lv.on || self.sl2.mode == M3::Live { Some(("SELLER2", "sl2")) } else if self.sw1.lv.on { Some(("SWEEP", "sw1")) } else { None } }
    /// what a "live" waits for by itself: its own files and 300 slots
    fn mk2_warming(&self) -> Option<String> {
        let h = &self.mk2.sh;
        if h.dead.load(Ordering::Acquire) { return Some("its notes' thread died: write \"mk2_mode\" off, then log".into()); }
        if !h.ready.load(Ordering::Acquire) { return Some(format!("{WAITS} (the lines \"MK2 .. NOT loaded\" say what is missing)")); }
        let (c, w) = (h.closed.load(Ordering::Acquire), h.warm.load(Ordering::Acquire));
        (c < w).then(|| format!("{WAITS} ({} slots left)", w - c))
    }
    /// the control file was read, or the tick asks again: is it live now? What is said is said once
    pub(super) fn mk2_live_apply(&mut self, path: &str) {
        let (notes, live) = (self.mk2.on && self.mk2.tap.is_some(), self.mk2.k.l.live);
        let was_log = std::mem::replace(&mut self.mk2.lv.log, notes);
        self.mk2.lv.asked = notes && live;
        if !self.mk2.lv.asked { self.mk2.lv.held = false; self.mk2.lv.said = None; self.mk2_sync(false); return; }
        if !was_log { self.mk2.lv.held = true; }
        let on = self.mk2.lv.on;
        let no = self.mk2_no().or_else(|| self.mk2.lv.held.then(|| "a live at the first read, from off, or after a limit, is HELD: write \"log\", then \"live\"".to_string())).or_else(|| if on { None } else { self.mk2_warming() });
        let Some(e) = no else { self.mk2.lv.said = None; self.mk2_sync(true); if !on { let m = self.mk2_meaning(); self.line(m); } return };
        // (no way back by itself from a live that was refused)
        if on { self.mk2.lv.held = true; }
        let cut = |s: &String| s.split([',', '(']).next().unwrap_or("").to_string();
        let new = self.mk2.lv.said.as_ref().map(cut) != Some(cut(&e));
        self.mk2.lv.said = Some(e.clone());
        self.mk2_sync(false);
        if new {
            let waits = !self.mk2.lv.held && e.starts_with(WAITS);
            let mut j = serde_json::json!({"key": "mk2_mode", "err": e, "kept": "log", "path": path}); if waits { j["waits"] = true.into(); }
            self.mk2_out(false, j, format!("  PRESEND LIVE LEDGER MODES dip115: \"mk2_mode\" \"live\" {} ({e}): log", if waits { "WAITS and goes live by itself" } else { "REFUSED" }));
        }
    }
    /// on or off, and everything the others read of it
    fn mk2_sync(&mut self, on: bool) {
        let was = std::mem::replace(&mut self.mk2.lv.on, on);
        if !on && !was { return; }
        let (l, size) = (self.mk2.k.l.clone(), self.mk2_top());
        self.sh.f47.mk2.cu_price.store(l.cu_price, Ordering::Relaxed);
        // (gives way, the plan's cell by itself, the blocklist live: SELLER2's defaults; no keys for them)
        let (s, d) = (&self.sh.f47.swm, L2Keys::default());
        s.max_tries.store(TRIES as u32, Ordering::Relaxed); s.give_way.store(d.give_way, Ordering::Relaxed); s.cell.store(d.cell, Ordering::Relaxed); s.bl_log.store(!d.bl_live, Ordering::Relaxed);
        self.sh.f47.morem.set([TRIES; 3], USUAL, 0);
        let x = &mut self.x90.arms[MK2];
        x.k = XKeys { size, k: Some(TRIES as u64), max_windows: WINDOWS, exit_slots: Some(HOLD + 1), ..XKeys::sl1() };
        x.mode = if on { M3::Live } else { M3::Log };
        if on { x.budget = None; self.mk2.lv.run = true; }
        let h = &self.mk2.sh;
        h.want.store(on, Ordering::Release);
        if on == was { return; }
        h.offers.lock().unwrap_or_else(|e| e.into_inner()).clear(); h.n_offers.store(0, Ordering::Release);
        if on { self.mk2_writer(); } else { self.x90_end_live(MK2, "mode"); }
    }
    fn mk2_meaning(&self) -> String {
        let (l, sol) = (&self.mk2.k.l, |x: Option<u64>| x.unwrap_or(0) as f64 / 1e9);
        format!("  MARKHOR 2 CURVE LIVE{}: buys of 0.49, 0.75 or 1.0 SOL by its own rule, never over {} SOL a buy and {} SOL out at once; {TRIES} tries for each coin-slot from {} ms into the slot before, every try with the check on the holder's balance and the slot, no nozomi; T2 / RA / BOTH / SELLER / SELLER 3 first; the one-position rule stays: nothing is tried while anything is held; sold after {QUIET} slots without a buy, {HOLD} at the latest; back to log at {} SOL fees of failed tries, {} SOL lost, {} buys in 24 hours",
            if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }, self.mk2_top() as f64 / 1e9, self.mk2_outcap() as f64 / 1e9, l.start_ms, sol(l.fee_cap), sol(l.loss_cap), l.buys_day.unwrap_or(0))
    }

    // ---- the limits ----
    fn mk2_writer(&mut self) {
        if self.mk2.lv.wtx.is_some() || self.mk2.no_threads { return; }
        let Some(p) = self.mk2.lv.caps_path.clone() else { return };
        let (tx, rx) = crossbeam_channel::unbounded::<Caps>();
        let err = self.mk2.lv.werr.clone();
        let run = move || while let Ok(mut c) = rx.recv() { while let Ok(n) = rx.try_recv() { c = n; } if let Err(e) = c.save(&p) { *err.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); } };
        match std::thread::Builder::new().name("mk2-caps".into()).spawn(run) { Ok(_) => self.mk2.lv.wtx = Some(tx), Err(e) => *self.mk2.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("no thread: {e}")) }
    }
    fn mk2_save(&mut self) {
        let Some(c) = self.mk2.lv.caps.clone() else { return };
        let bad = match (&self.mk2.lv.wtx, &self.mk2.lv.caps_path) { (Some(t), _) => t.send(c).err().map(|_| "its thread is gone".to_string()), (None, Some(p)) => c.save(p).err(), _ => Some("no path".into()) };
        if let Some(e) = bad { *self.mk2.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); }
    }
    pub(super) fn mk2_lv_failed(&mut self, fee: u64) { if let Some(c) = self.mk2.lv.caps.as_mut() { c.failed(fee); self.mk2_save(); } }
    pub(super) fn mk2_lv_fill(&mut self, w: u64) {
        if let Some(i) = self.mk2.lv.read.iter().position(|x| *x == w) { self.mk2.lv.read.remove(i); return; }
        let Some((m, s)) = self.x90.arms[MK2].live.get(&w).map(|l| (l.mint, l.spend)) else { return };
        let now = self.mk2_now();
        if let Some(c) = self.mk2.lv.caps.as_mut() { c.fill(&m, s); c.bought(now); self.mk2_save(); }
    }
    /// a fill of window `w` the feed did not show: a status read or a read of our token account found it
    pub(super) fn mk2_lv_read(&mut self, w: u64) {
        if self.x90_arm_of(w) != Some(MK2) { return; }
        self.mk2_lv_fill(w);
        if self.mk2.lv.read.len() >= 64 { self.mk2.lv.read.pop_front(); }
        self.mk2.lv.read.push_back(w);
    }
    /// did another window on coin `m` come behind window `w`? The run's numbers say it by themselves; ours count apart, so with one of ours in it the time does
    pub(super) fn win_behind(&self, m: &Pk, w: u64) -> bool {
        self.wins.values().any(|x| x.mint == *m && x.id != w && if is_mk2_id(x.id) || is_mk2_id(w) { self.wins.get(&w).is_none_or(|y| x.armed_at > y.armed_at) } else { x.id > w })
    }
    /// tokens on a coin with no window named: ours, when our window on it sent tries and no other window came behind it (0: not ours)
    pub(super) fn mk2_lv_whose(&self, m: &Pk) -> u64 {
        let Some((w, l)) = self.x90.arms[MK2].live.iter().filter(|(_, l)| l.mint == *m && l.sent > 0).max_by_key(|x| *x.0) else { return 0 };
        if matches!(l.ended, Some("superseded" | "seller_first" | "seller3_first")) || self.quiet.get(m).is_some_and(|q| *q > l.en_slot) || self.win_behind(m, *w) { 0 } else { *w }
    }
    pub(super) fn mk2_lv_result(&mut self, w: u64, pnl: i64) {
        let Some(m) = self.x90.arms[MK2].live.get(&w).map(|l| l.mint) else { return };
        let now = self.mk2_now();
        if let Some(who) = self.mk2.lv.of.remove(&w) { for (b, k) in self.mk2.lv.by.iter_mut().zip(who) { *b.entry(k).or_default() += pnl as f64 / 1e9; } }
        // (a position nobody told us of is a buy as well)
        if let Some(c) = self.mk2.lv.caps.as_mut() { if !c.result(&m, pnl) { c.bought(now); } self.mk2_save(); }
    }
    /// BACK TO LOG, HELD, said aloud. An open position still goes out by its rules
    fn mk2_back(&mut self, why: &'static str, what: String) {
        self.mk2.lv.held = true; self.mk2.lv.said = Some(format!("{why}: {what}"));
        self.mk2_sync(false);
        self.x90.arms[MK2].budget = Some(why);
        self.rec(serde_json::json!({"ev": "mk2_budget", "name": x90::NAMES[MK2], "why": why, "what": what, "fills": self.mk2.lv.caps.as_ref().map(|c| c.fills), "t": now_ns()}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip115": {"mk2_mode": "log"}, "was": {"dip115": {"mk2_mode": "live"}}, "budget": why, "t": now_ns()}));
        self.line(format!("  MARKHOR 2 CURVE STOPPED ({why}: {what}): back to LOG and HELD (an open position still exits; it goes live again only by the words \"log\", then \"live\")"));
        self.alert(arbx::alerts::Level::Warning, "dip_x90_budget", why, "⏸️", "MARKHOR 2 curve back to LOG", arbx::alerts::format::Body::new().kv("why", why.to_string()).kv("what", what));
    }
    /// a limit is reached, or the caps cannot be written
    pub(super) fn mk2_lv_caps(&mut self) {
        if !self.mk2.lv.on { return; }
        let e = self.mk2.lv.werr.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((why, what)) = e.map(|e| ("mk2_caps_file", format!("its caps cannot be written: {e}"))).or_else(|| self.mk2_hit()) { self.mk2_back(why, what); }
    }

    // ---- the picks ----
    pub(super) fn mk2_lv_wanted(&mut self, m: &Pk) { if self.mk2.lv.q.values().any(|x| x.0 == *m) { self.mk2.lv.wanted = Some(*m); } }
    /// SELLER or SELLER 3 took a coin-slot (on any coin): no further try of ours
    pub(super) fn mk2_first_out(&mut self, why: &'static str) { for id in self.mk2.lv.win.iter().map(|w| w.id).collect::<Vec<_>>() { self.disarm(id, why); } }
    /// what the other coins in the air cost, and how many they are, seen by a pick on `but` for slot `s`
    fn mk2_air(&self, but: &Pk, s: u64) -> (u64, u64) { self.mk2.lv.air.iter().filter(|(m, a)| *m != but && a.end + 1 >= s).fold((0, 0), |x, (_, a)| (x.0 + a.spend, x.1 + 1)) }
    fn mk2_try(&mut self, y: &YesM, t_slot: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> std::result::Result<(), NoM> {
        let all = |w: &'static str| Err((w, None, false));
        let one = |w: &'static str| Err((w, None, true));
        let (p, s, k, start_ms) = (y, y.slot as u64, TRIES as u32, self.mk2.k.l.start_ms);
        // ---- the time
        let cs = self.sh.cur_slot();
        if cs >= s { return all("late"); }
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        let gap = slot_ns / k as u64;
        let t0 = arbx::fast::mono_ns().saturating_sub(now_ns().saturating_sub(t_slot)) + start_ms * 1_000_000;
        // ---- nothing held anywhere; the tries of SELLER and SELLER 3 are over
        if !self.mk2.lv.q.is_empty() || self.sh.pause_pos.load(Ordering::Relaxed) || !self.pos.is_empty() { return all("position_open"); }
        if let Some((m, d)) = self.sl1_out_at() { if d + 1 >= s { return if m == p.mint { all("seller_first") } else { all("seller_in_flight") }; } }
        if let Some((m, d)) = self.sl3_out_at() { if d + 1 >= s { return if m == p.mint { all("seller3_first") } else { all("seller3_in_flight") }; } }
        if self.sl2_out_at().is_some_and(|x| x.1 + 1 >= s) || self.sw1_out_at().is_some_and(|x| x.1 + 1 >= s) { return all("seller2_in_flight"); }
        if self.mk2.lv.sold.iter().any(|(m, x)| *m == p.mint && s <= *x + GAP as u64) { return one("just_sold"); }
        // ---- the rule: a holder, a launcher that cost us this much today is left alone
        if self.mk2.lv.day != p.day { self.mk2.lv.day = p.day; self.mk2.lv.by = Default::default(); }
        if [p.g8, p.la].iter().zip(&self.mk2.lv.by).any(|(k, m)| m.get(k).is_some_and(|x| *x < CAP)) { return one("cost_too_much"); }
        // ---- the size: the rule's under the cap; an open window signs with the size of its opening: never more than the pick asks for
        let (cap, id) = (self.mk2_top(), self.mk2.lv.win.iter().find(|w| w.mint == p.mint).map(|w| w.id));
        let want = ((p.size * 1e9).round() as u64).min(cap);
        if want == 0 { return all("no_size"); }
        let spend = match id { None => want, Some(id) => match self.x90.arms[MK2].live.get(&id) { Some(l) if l.ended.is_none() => if l.spend > want { return one("window_is_bigger") } else { l.spend }, _ => return one("window_over") } };
        // ---- THE MOST THAT IS OUT AT ONCE: this one and every other coin whose tries may still land, under the cap; two coins at most; the same under the loss cap and the buys a day
        let own = self.mk2.lv.air.get(&p.mint).filter(|a| a.end + 1 >= s).map_or(spend, |a| a.spend.max(spend));
        let (sol, n) = self.mk2_air(&p.mint, s);
        if n >= NPOS as u64 || sol + own > self.mk2_outcap() { return one("in_the_air"); }
        let day = self.mk2.lv.caps.as_ref().map_or(u64::MAX - 100, |c| c.day(self.mk2_now()));
        if !self.mk2.lv.caps.as_ref().is_some_and(|c| c.room(&self.mk2_capkeys(), sol + own)) || day + n + 1 > self.mk2.k.l.buys_day.unwrap_or(0) { return all("caps"); }
        if id.is_some() { if self.rearm_halted() { return all("stopped"); } if self.paused47_peek() { return all("pause_window"); } if breaker_paused(&self.sh) { return all("breaker"); } }
        // ---- T2 / RA / BOTH first
        if self.sl1_lv_ra(&p.mint, s) { return one("ra_looks"); }
        // ---- his balance: in one account, what the notes count, not sold yet
        let Some((acct, bal)) = self.d43.book.as_ref().and_then(|q| q.one_account(&p.mint, &p.holder)) else { return one("no_balance") };
        let b = (bal as f64 * SHARE).floor() as u64;
        if b == 0 || b >= bal { return one("no_balance"); }
        if (bal as f64) < p.bag * (1.0 - APART) { return one("sale_seen"); }
        if bal as f64 > p.bag * (1.0 + APART) { return one("other_balance"); }
        if self.bl.is_some() { if let Some((_, role, _, _)) = self.bl_hit(&p.mint, &p.holder, "holder", None) { return Err(("blocklist", Some(role), true)); } }
        // ---- the fixed limit: from the price at the end of s-2, on this coin's curve
        let Some(c) = self.mk2.lv.cur.get(&p.mint).copied() else { return one("no_curve") };
        if !(p.v > 0.0) || p.v >= psrearm::RE_UNTRADE as f64 { return one("untradeable"); }
        if p.v >= START_MAX { return one("near_end"); }
        let vt = (c.v as f64 * c.t as f64 / p.v) as u64;
        let Some((min_out, lim, lim_v)) = pl::limit_min_out(p.v as u64, vt, spend, c.fr, p.limit) else { return one("untradeable") };
        let shot = Shot { slot: s, min_out, acct, b, lim, t0, gap, n: k, sent: 0, stop: None, dl: 0 };
        let j = serde_json::json!({"slot": s, "holder": b58(&p.holder), "acct": b58(&acct), "real": bal, "b": b, "value": p.u, "expected": p.e, "limit": p.limit, "share": SHARE, "vsol2": p.v, "lim_vsol": lim_v, "min_out": min_out, "tries": k, "gap_ms": gap as f64 / 1e6, "start_ms": start_ms,
            "ms_left": t0 as f64 / 1e6 - arbx::fast::mono_ns() as f64 / 1e6, "dl": 0, "air": [n, sol as f64 / 1e9]});
        // ---- the window is there: one more coin-slot; else it opens
        let id = if let Some(w) = self.mk2.lv.win.iter_mut().find(|w| w.mint == p.mint) {
            if !w.sh.shots.put(shot) { return one("window_over"); }
            w.who.push_back((s, p.holder, acct, b));
            while w.who.len() > 4 { w.who.pop_front(); }
            let id = w.id;
            self.x90_extend(MK2, id, shot.end());
            id
        } else {
            let launch = self.x90_gate(MK2, &p.mint, cs, c.v, true, launch_of, reactive_open).map_err(|e| (e.0, e.2, !matches!(e.0, "stopped" | "pause_window" | "breaker" | "rearm_off" | "max_windows")))?;
            let id = MK0 + self.mk2.lv.wid + 1;
            let w = Arc::new(Wn { shots: Shots::default(), g: guard(self.cx68.program, self.cx68.allowlist), out: AtomicU64::new(0) });
            if !w.shots.put(shot) { return one("no_balance"); }
            self.sh.f47.mk2.put(id, w.clone());
            self.mk2.lv.win.push(Wm { id, mint: p.mint, sh: w, who: VecDeque::from([(s, p.holder, acct, b)]) });
            let cw = self.mk2.lv.n.slots;
            let old = { let k = &mut self.x90.arms[MK2].k; (std::mem::replace(&mut k.size, spend), std::mem::replace(&mut k.limit, p.limit)) };
            let got = self.x90_arm_live(MK2, p.mint, launch, cw, p.holder, s - 2, shot.end(), (c.v, c.t, c.fr, c.pos), None, j.clone(), serde_json::json!({"markhor2": j.clone()}));
            { let k = &mut self.x90.arms[MK2].k; k.size = old.0; k.limit = old.1; }
            if got != Some(id) { self.sh.f47.mk2.close(id); self.mk2.lv.win.retain(|w| w.id != id); return all("not_armed"); }
            self.bl_send_refresh(&p.mint, None);
            id
        };
        if self.mk2.lv.of.len() > 8_192 { let x = &self.x90.arms[MK2].live; self.mk2.lv.of.retain(|w, _| x.contains_key(w)); }
        self.mk2.lv.of.insert(id, [p.g8, p.la]);
        let a = self.mk2.lv.air.entry(p.mint).or_insert(Air { end: 0, spend: 0 }); *a = Air { end: a.end.max(shot.end()), spend: own };
        let c = &mut self.mk2.lv.n; c.most = c.most.max(sol + own); c.coins = c.coins.max(n + 1); c.slots += 1;
        let mut r = j;
        r["ev"] = "mk2_slot".into(); r["w"] = id.into(); r["mint"] = b58(&p.mint).into(); r["t"] = now_ns().into(); r["dry"] = self.cfg.dry.into(); r["size"] = (spend as f64 / 1e9).into();
        self.rec(r);
        Ok(())
    }
    /// the number of the next window of arm `a`: this arm's from its own counter, everybody else's from the run's
    pub(super) fn x90_next_id(&mut self, a: usize) -> u64 { if a == MK2 { self.mk2.lv.wid += 1; MK0 + self.mk2.lv.wid } else { self.wid += 1; self.wid } }
    /// disarm(): the last slot a try of this window can still land in (None: not ours; Some(0): no try went out)
    pub(super) fn mk2_hi(&self, id: u64) -> Option<u64> { if !self.mk2.lv.run { return None; } let w = self.sh.f47.mk2.get(id)?; w.shots.close(); Some(w.out.load(Ordering::SeqCst)) }
    /// "a try of window `id` on `mint` can land until slot `d`": our own mark, it keeps nobody else waiting (true); else the engine's `quiet` takes it
    pub(super) fn mk2_mark(&mut self, id: u64, mint: &Pk, d: u64) -> bool {
        if !self.mk2.lv.run || self.sh.f47.mk2.get(id).is_none() { return false; }
        let q = self.mk2.lv.out.entry(*mint).or_default(); *q = (*q).max(d);
        true
    }
    /// the last slot a try of ours on `mint` can land in (0: none known): our token account is not closed before it
    pub(super) fn mk2_last_out(&self, mint: &Pk) -> u64 { if self.mk2.lv.out.is_empty() { 0 } else { self.mk2.lv.out.get(mint).copied().unwrap_or(0) } }
    pub(super) fn mk2_out_sweep(&mut self, slot_now: u64) { if self.mk2.lv.out.is_empty() { return; } let atas = &self.atas; self.mk2.lv.out.retain(|m, d| *d + 300 >= slot_now || atas.contains_key(m)); }
    pub(super) fn mk2_live_ended(&mut self, id: u64) { self.mk2.lv.win.retain(|w| w.id != id); }

    /// ONE EXECUTED TX, the very END of on_exec, behind every other arm's part: the curves, his sale, the buys behind our position, the exits, the picks
    pub(super) fn mk2_lv_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        for (i, e) in x.trades.iter().enumerate().filter(|(_, e)| e.vsol > 0) {
            let l = &mut self.mk2.lv;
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
        if self.mk2.lv.cur.len() > 60_000 { self.mk2.lv.cur.retain(|_, c| c.pos.0 + 40_000 > slot); }
        self.mk2_pos(slot);
        // (SELLER's and SELLER 3's picks that wait are looked at first)
        if self.mk2.sh.n_offers.load(Ordering::Acquire) == 0 || (self.sl1.lv.on && self.sl1.sh.n_picks.load(Ordering::Acquire) > 0) || (self.sl3.lv.on && self.sl2.sh.s3.n_yes.load(Ordering::Acquire) > 0) { return; }
        let v = { let h = &self.mk2.sh; let v = std::mem::take(&mut *h.offers.lock().unwrap_or_else(|e| e.into_inner())); h.n_offers.store(0, Ordering::Release); v };
        if !self.mk2.lv.on { return; }
        self.mk2.lv.air.retain(|_, a| a.end + 8 > slot);
        for (_, v, t_slot) in v {
            self.mk2.lv.n.slots_offered += 1; let mut got = 0;
            for y in v {
                self.mk2.lv.n.picks += 1;
                let Err((why, det, next)) = self.mk2_try(&y, t_slot, launch_of, reactive_open) else { got += 1; if got >= NPOS { break; } continue };
                *self.mk2.lv.n.skips.entry(why).or_default() += 1;
                self.rec(serde_json::json!({"ev": "mk2_skip", "why": why, "by": det, "slot": y.slot, "mint": b58(&y.mint), "holder": b58(&y.holder), "value": y.u, "size": y.size, "clock": self.sh.cur_slot(), "t": now_ns()}));
                if !next { break; }
            }
        }
    }
    /// our positions: a new one gets its exit (and no price exit), a due one is sold
    fn mk2_pos(&mut self, slot: u64) {
        if self.pos.is_empty() && self.mk2.lv.q.is_empty() { self.mk2.lv.clock = self.mk2.lv.clock.max(slot); return; }
        let new: Vec<(u64, Pk, u64)> = self.pos.values().filter(|p| p.exit.is_none() && !self.mk2.lv.q.contains_key(&p.pid) && self.x90_arm_of(p.w) == Some(MK2)).map(|p| (p.pid, p.mint, p.land.0)).collect();
        for (pid, m, land) in new { self.mk2.lv.q.insert(pid, (m, Quiet::new(land, QUIET, HOLD))); }
        let pos = &self.pos;
        let gone: Vec<Pk> = self.mk2.lv.q.iter().filter(|(pid, x)| !pos.get(&x.0).is_some_and(|p| p.pid == **pid && p.exit.is_none())).map(|x| x.1 .0).collect();
        for m in gone { self.mk2.lv.sold.push_back((m, slot)); while self.mk2.lv.sold.len() > 16 { self.mk2.lv.sold.pop_front(); } }
        let pos = &self.pos;
        self.mk2.lv.q.retain(|pid, x| pos.get(&x.0).is_some_and(|p| p.pid == *pid && p.exit.is_none()));
        let next = slot > self.mk2.lv.clock;
        self.mk2.lv.clock = self.mk2.lv.clock.max(slot);
        let due: Vec<(Pk, &'static str)> = self.mk2.lv.q.values().filter_map(|(m, x)| {
            if self.mk2.lv.cur.get(m).is_some_and(|c| c.v >= SELL_AT) { return Some((*m, "mk2-curve-end")); }
            let ra = self.mk2.lv.wanted == Some(*m) || self.rm.as_ref().is_some_and(|r| r.defer.iter().any(|d| d.mint == *m));
            if ra { Some((*m, "mk2-yield")) } else if next { x.due(slot).map(|w| (*m, if w == "sl1-quiet" { "mk2-quiet" } else { "mk2-cap" })) } else { None }
        }).collect();
        self.mk2.lv.wanted = None;
        for (m, why) in due { if why == "mk2-yield" { self.mk2.lv.n.yields += 1; } self.exit(&m, why, slot, f64::NAN, now_ns()); }
    }
    pub(super) fn mk2_lv_json(&self) -> serde_json::Value {
        let (l, s, w, k, o) = (&self.mk2.lv, &self.sh.f47.mk2, &self.sh.f47.swm, &self.mk2.k.l, Ordering::Relaxed);
        let sol = |x: u64| x as f64 / 1e9;
        serde_json::json!({"on": l.on, "held": !l.on && l.held, "why": l.said, "limits": {"size_cap": sol(self.mk2_top()), "out_cap": sol(self.mk2_outcap()), "fees": k.fee_cap.map(sol), "loss": k.loss_cap.map(sol), "buys_day": k.buys_day}, "dry": self.cfg.dry, "slots_offered": l.n.slots_offered, "picks": l.n.picks, "slots": l.n.slots, "skips": l.n.skips, "sales_seen": l.n.sales, "yields": l.n.yields,
            "most_out": sol(l.n.most), "most_coins": l.n.coins, "windows": l.wid, "built_dry": s.dry.load(o), "sent": s.sent.load(o), "not_sent": *s.skips.lock().unwrap_or_else(|e| e.into_inner()), "gave_way": w.gave_way.load(o), "tries": self.sh.f47.morem.json(), "arm": self.x90.arms[MK2].live_json(), "budget": self.x90.arms[MK2].budget,
            "caps": l.caps.as_ref().map(|c| serde_json::json!({"fills": c.fills, "buys_24h": c.day(self.mk2_now()), "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "open": c.open.len(), "starts": c.starts}))})
    }
    /// tick (once the file asked for live): a live that waited; the threads it lives on; the results, the limits, its status each minute
    pub(super) fn mk2_lv_tick(&mut self) {
        let l = &mut self.mk2.lv;
        if l.asked && !l.on && !l.held && l.asked_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            l.asked_at = Some(Instant::now());
            let (was, path) = (self.mk2_state(), self.mk2.ctl.as_ref().map_or(String::new(), |c| c.0.clone()));
            self.mk2_live_apply(&path);
            if self.mk2.lv.on { self.mk2_moved(was, &path); }
        }
        if !self.mk2.lv.run { return; }
        if self.mk2.lv.on {
            let dead = if self.mk2.dead || self.mk2.tap.is_none() || self.mk2.sh.dead.load(Ordering::Acquire) { Some("its notes' thread does not run".to_string()) } else { self.mk2_beside().map(|x| format!("{} is live", x.0)) };
            if let Some(w) = dead { self.mk2_back("mk2_no_picks", w); }
        }
        self.x90_drain(MK2);
        self.mk2_lv_caps();
        if self.mk2.lv.status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            let first = self.mk2.lv.status_at.replace(Instant::now()).is_none();
            if !first {
                let mut j = self.mk2_lv_json();
                j["ev"] = "mk2_live_status".into(); j["t"] = now_ns().into();
                let c = self.mk2.lv.caps.clone().unwrap_or_default();
                self.line(format!("MK2 LIVE status (curve): {}{} | picks {} -> coin-slots {} | tries {} | fills {} fees {:.4} realized {:+.4} SOL", if self.mk2.lv.on { "live" } else { "log" }, if self.cfg.dry { " (dry)" } else { "" }, self.mk2.lv.n.picks, self.mk2.lv.n.slots,
                    self.sh.f47.mk2.sent.load(Ordering::Relaxed) + self.sh.f47.mk2.dry.load(Ordering::Relaxed), c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9));
                self.rec(j);
            }
        }
    }
}
const WAITS: &str = "its notes are not ready yet";
/// the shared pieces' own words name SELLER: ours
pub fn ren(w: &'static str) -> &'static str {
    match w { "sl1_fee_cap" => "mk2_fee_cap", "sl1_loss_cap" => "mk2_loss_cap", "sl1_slot_over" => "mk2_slot_over", "sl1_no_check" => "mk2_no_check", "sl1_busy" => "mk2_busy", "sl1_ended" => "mk2_ended", "sl1_sale_seen" => "mk2_sale_seen", "sl1_reserve_lane" => "mk2_reserve_lane",
        "sl1_reserve_global" => "mk2_reserve_global", x => x }
}

#[cfg(test)]
#[path = "dip115_mk2live_tests.rs"]
mod dip115_mk2live_tests;
