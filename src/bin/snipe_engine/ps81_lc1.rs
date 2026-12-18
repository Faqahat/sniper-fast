// =====================================================================================================================
// dip81 LC1 (Leader Copy 1; owner OK to BUILD 17 Dec 2026; spec ~/sniper-handoff/dip81/SPEC_LC1.md, study
// ~/sniper-studies/sniper-lc1-1217 and the 2UADLZxx crack ~/sniper-studies/sniper-crack-2uadl-1217). The keys, the mode machine and
// every pure rule: lc1ctl.rs. NOTHING OF LC1 RUNS until "lc1" reads log / catch / probe / live (no tap, no state, no record, no line:
// one branch per executed tx, per trade, per tick, per drained try, one relaxed load per sender window).
// THE ARM (at the create, in its slot): the creator's SOL spend in the create tx >= lc1_min_dev_sol, not Mayhem, the metadata URI's
//   host in the host list (the feed's create-URI tap, arbx::dip::uri_tap: on only while LC1 is on). One arm per mint (a mint is
//   created once): ONE BUY PER MINT PER RUN.
// THE WINDOW: create + lc1_win_from .. create + lc1_win_to; a slot is skipped while the newest executed curve is above lc1_max_vsol.
// THE TRY (the WF1 live path's bytes, arbx::wf1_live: guard_ix / try_ixs_v1 / compile_v1): a v1 transaction, FIRST instruction =
//   guard instruction 0x57 of OUR snipe-guard program (on chain v0.4; no program change): last valid slot = the TARGET slot, T, B, the
//   token accounts of EVERY listed leader that holds 0 of the mint at signing (a leader that holds is left out), our own token account
//   (must be empty), the bonding curve (>= B). Then the NON-idempotent creation of our token account (the double-fill guard), the WSOL
//   account, the pump buy with min tokens out = lc1_size_sol's tokens at vSOL = lc1_max_vsol (the price cap), the lane's tip LAST
//   (inside the guarded transaction: a failed try pays no tip). T = the tokens lc1_leader_min_sol buys at the newest executed curve;
//   B = that curve + the leader's minimum buy net of the fee. CU limit lc1_cu_limit (110,000), CU price lc1_cu_price (0).
//   CATCH: the same try with T = u64::MAX AND min tokens out = u64::MAX: it can only fail at the guard ("no_watched_holder").
// SENDING (the sender thread, ps81_lc1::send_pass; no other window's path is touched): lc1_k (3) tries per armed mint per slot at
//   their send times against their TARGET slot T (start(T) - lc1_lead_ms + i x slot / k; last valid slot = T), the lanes of the slot leader's route in rotation; LC1'S DUE TRIES ARE ITS OWN QUEUE, WORKED AFTER EVERY OTHER DUE TRY OF
//   THE PASS (after WF1's and MC2's): a try takes a lane only with room ABOVE the reserve (half the burst) in the lane's and the
//   global bucket, then a slot of LC1's own HARD cap lc1_max_tries_per_s (a rolling second, no burst; over it the NEWEST arms go
//   first, the rest are dropped, counted and journaled lc1_rate_drop); AT MOST ONE LC1 TRY IS BUILT PER SENDER PASS (the others wait
//   in the queue for the next pass, 0.5 ms later; one whose target slot has passed is dropped). A probe / live try goes only on a lane the engine SAW an LC1 catch try land on in
//   this run (the WF1 lane-probe rule: the engine must see what its tries do).
// WINDOWS: catch = sender windows in LC1's own id space (never in `armed`, never in the real tries' book: none of the run's counts,
//   budgets, fee caps see them); probe / live = a live window on the PF1 machinery (as MC1 / MC2: the regular fill -> position ->
//   slot-timer exit lc1_exit_slots -> the run's sell path -> realized), in `armed`: a T2 / RA / PD7 / HM1 / DEVX arm or an MC2 (E5)
//   arm on the mint ENDS it ("superseded": they win the token).
// THE RUN'S RULES: the kill switch / stop, the profit lock (DIP_NO_FIRE), the breaker's pause and the pause window end every LC1
//   sender window at the next tick and stop new ones; a blocklisted creator / create payer is not armed; LC1's realized results and
//   failed-try fees are presend_live_realized / presend_attempt_land records as every arm's (RUN P&L), the catch tries' fees are
//   lc1_try records (dipmon counts them into RUN P&L).
// RECORDS: lc1_arm (every create while on), lc1_try (every resolved try), lc1_event (every listed leader's buy >= the minimum),
//   lc1_fill, lc1_exit, lc1_state (every 60 s), lc1_stop, lc1_rate_drop, lc1_leader_exit, lc1_lists, lc1_window_end;
//   presend_live_ledger_mode {dip81: {..}}; status " | LC1 ..."; run_end "dip81_lc1".
// =====================================================================================================================
use super::lc1ctl::{self as c1, Keys, Lx, Mode, Modes};
use super::ps55_mh1::Kv;
use super::*;
use arbx::wf1_live as wl;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;
use std::sync::RwLock;

/// catch sender windows' ids start here (dip46's probe windows 1 << 40, MC2's 1 << 41; real windows count from 1)
pub const L1C0: u64 = 1 << 42;
#[inline]
pub fn is_catch_id(w: u64) -> bool { (L1C0..L1C0 + (1 << 40)).contains(&w) }
/// LC1's queue of due tries holds at most this many (a queue that long means the sender cannot keep up: the oldest are dropped, counted)
pub const QUEUE_MAX: usize = 256;
/// armed mints followed at once (a create beyond it is not armed: "cap_armed")
pub const ARMS_MAX: usize = 512;
/// an event is settled this many slots after its slot (its tries are resolved by then), or after this long on the wall clock
const SETTLE_SLOTS: u64 = 4;
const SETTLE_WALL: Duration = Duration::from_secs(8);
const CTL_EVERY: Duration = Duration::from_secs(10);
const LISTS_EVERY: Duration = Duration::from_secs(30);
const STATE_EVERY: Duration = Duration::from_secs(60);
const TAPE_MAX: usize = 512;
/// pump's starting curve (a create without a dev buy)
const VSOL0: u64 = 30_000_000_000;
const VTOK0: u64 = 1_073_000_000_000_000;
/// watchdog (WF1's): this many ACKED tries in a row the engine never saw -> back to log
pub const UNSEEN_RUN_MAX: u64 = 12;

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// an LC1 sender window (by window id)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct L1W { pub catch: bool, pub lo: u64, pub hi: u64, pub seq: u64 }
/// what the main loop keeps fresh for the sender: the newest executed curve, the leaders that hold (bit i), the leaders' token
/// accounts of the mint and our own (None until derived off the main loop: no try before)
#[derive(Clone, Debug, Default)]
pub struct Dyn { pub vsol: u64, pub vtok: u64, pub fr: f64, pub hold: u64, pub atas: Option<Arc<Vec<Pk>>>, pub own: Pk }
/// the keys the sender reads
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SKeys { pub sends: bool, pub even: bool, pub slot_ms: u64, pub lead_ms: u64, pub k: u32, pub cu_limit: u32, pub cu_price: u64, pub tip: u64, pub tps: u32, pub size: u64, pub max_vsol: u64, pub leader_min: u64, pub floor: bool, pub max_open: u64, pub program: Pk }
impl SKeys {
    pub fn of(k: &Keys, mode: Mode) -> SKeys {
        SKeys { sends: mode.sends(), even: k.even, slot_ms: k.slot_ms, lead_ms: k.lead_ms, k: k.k, cu_limit: k.cu_limit, cu_price: k.cu_price, tip: k.tip, tps: k.tps, size: k.size, max_vsol: k.max_vsol, leader_min: k.leader_min, floor: k.floor, max_open: k.max_open, program: k.program }
    }
}
impl Default for SKeys { fn default() -> SKeys { SKeys::of(&Keys::defaults(u64::MAX), Mode::Off) } }
/// a try's side note (by signature) for its lc1_try record
#[derive(Clone, Copy, Debug)]
pub struct Side { pub n_leaders: u8, pub cu_price: u64,
    /// the try left this long (us; negative = before) against its TARGET slot's start on the sender's clock
    pub off_us: i32 }
/// the main loop <-> sender state of LC1 (in Shared; idle while LC1 has no sender window: one relaxed load per window per pass)
pub struct Sh1 {
    wins: RwLock<FxHashMap<u64, (L1W, Dyn)>>,
    n: AtomicUsize,
    keys: RwLock<SKeys>,
    rate: Mutex<c1::RateWin>,
    /// LC1's open positions (lc1_max_open)
    pub open_pos: AtomicU64,
    pub sent: AtomicU64, pub dry: AtomicU64, pub csent: AtomicU64, pub cdry: AtomicU64,
    /// tries not sent, by reason; of them the ones the rate guard dropped
    pub skips: Mutex<BTreeMap<&'static str, u64>>, pub drops: Mutex<BTreeMap<&'static str, u64>>,
    /// per window: the last slot a try was not sent in, why
    why: Mutex<FxHashMap<u64, (u64, &'static str)>>,
    /// the lanes the engine saw an LC1 catch try land on in this run (None: none yet)
    seen: Mutex<Option<FxHashSet<String>>>,
    side: Mutex<FxHashMap<[u8; 64], Side>>,
    /// dip82c: LC1's OWN wallet (--lc1-wallet; None = dip82b: the run wallet signs and pays), its newest balance (0 = never read),
    /// "lc1_wallet_min_sol" (lamports)
    wal: RwLock<Option<Arc<super::ps82c_lc1w::L1Wal>>>,
    pub wal_bal: AtomicU64, pub wal_min: AtomicU64,
}
impl Default for Sh1 {
    fn default() -> Sh1 {
        Sh1 { wins: RwLock::new(FxHashMap::default()), n: AtomicUsize::new(0), keys: RwLock::new(SKeys::default()), rate: Mutex::new(c1::RateWin::new(20)), open_pos: AtomicU64::new(0), sent: AtomicU64::new(0),
            dry: AtomicU64::new(0), csent: AtomicU64::new(0), cdry: AtomicU64::new(0), skips: Mutex::new(BTreeMap::new()), drops: Mutex::new(BTreeMap::new()), why: Mutex::new(FxHashMap::default()),
            seen: Mutex::new(None), side: Mutex::new(FxHashMap::default()), wal: RwLock::new(None), wal_bal: AtomicU64::new(0), wal_min: AtomicU64::new(0) }
    }
}
fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
impl Sh1 {
    #[inline]
    pub fn get(&self, id: u64) -> Option<L1W> { if self.n.load(Ordering::Relaxed) == 0 { return None; } self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).map(|x| x.0) }
    pub fn dyn_of(&self, id: u64) -> Option<Dyn> { self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).map(|x| x.1.clone()) }
    pub fn put(&self, id: u64, w: L1W, d: Dyn) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.insert(id, (w, d)); self.n.store(g.len(), Ordering::Relaxed); }
    pub fn del(&self, id: u64) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.remove(&id); self.n.store(g.len(), Ordering::Relaxed); drop(g); lk(&self.why).remove(&id); }
    pub fn n_wins(&self) -> usize { self.n.load(Ordering::Relaxed) }
    fn upd(&self, id: u64, f: impl FnOnce(&mut Dyn)) { if let Some(x) = self.wins.write().unwrap_or_else(|e| e.into_inner()).get_mut(&id) { f(&mut x.1); } }
    pub fn set_curve(&self, id: u64, vsol: u64, vtok: u64, fr: f64) { self.upd(id, |d| { d.vsol = vsol; d.vtok = vtok; d.fr = fr; }); }
    pub fn set_hold(&self, id: u64, hold: u64) { self.upd(id, |d| d.hold = hold); }
    pub fn set_atas(&self, id: u64, atas: Arc<Vec<Pk>>, own: Pk) { self.upd(id, |d| { d.atas = Some(atas); d.own = own; }); }
    pub fn keys(&self) -> SKeys { *self.keys.read().unwrap_or_else(|e| e.into_inner()) }
    pub fn set_keys(&self, k: SKeys) {
        *self.keys.write().unwrap_or_else(|e| e.into_inner()) = k;
        let mut r = lk(&self.rate);
        if r.cap != k.tps { *r = c1::RateWin::new(k.tps); }
    }
    pub fn rate_ok(&self, now: u64) -> bool { lk(&self.rate).ok(now) }
    pub fn rate_take(&self, now: u64) { lk(&self.rate).take(now); }
    /// a due try not sent (`w` at `slot`), why
    pub fn skip(&self, w: u64, slot: u64, why: &'static str) { *lk(&self.skips).entry(why).or_default() += 1; lk(&self.why).insert(w, (slot, why)); }
    /// ... one the rate guard dropped (LC1's own cap, the pass budget, the reserve, a lane's / the global bucket)
    pub fn note_n(&self, why: &'static str, n: u64) { if n > 0 { *lk(&self.skips).entry(why).or_default() += n; } }
    pub fn drop_note(&self, w: u64, slot: u64, why: &'static str) { *lk(&self.drops).entry(why).or_default() += 1; self.skip(w, slot, why); }
    pub fn why_of(&self, w: u64, slot: u64) -> Option<&'static str> { lk(&self.why).get(&w).filter(|x| x.0 == slot).map(|x| x.1) }
    pub fn drops_total(&self) -> u64 { lk(&self.drops).values().sum() }
    /// a lane a try may use: a catch try any lane of the route (the catch IS the lane probe); a probe / live try only a lane the
    /// engine saw a catch try land on in this run
    pub fn lane_ok(&self, name: &str, catch: bool) -> bool { catch || lk(&self.seen).as_ref().is_some_and(|s| s.contains(name)) }
    pub fn seen_note(&self, lane: &str) { lk(&self.seen).get_or_insert_with(FxHashSet::default).insert(lane.to_string()); }
    pub fn seen_any(&self) -> bool { lk(&self.seen).as_ref().is_some_and(|s| !s.is_empty()) }
    pub fn seen_lanes(&self) -> Vec<String> { let mut v: Vec<String> = lk(&self.seen).as_ref().map(|s| s.iter().cloned().collect()).unwrap_or_default(); v.sort(); v }
    pub fn side_put(&self, sig: [u8; 64], s: Side) { let mut g = lk(&self.side); if g.len() > 65_536 { g.clear(); } g.insert(sig, s); }
    pub fn side_take(&self, sig: &[u8; 64]) -> Option<Side> { lk(&self.side).remove(sig) }
    /// dip82c: LC1's own wallet (None: the run wallet's)
    #[inline]
    pub fn wal(&self) -> Option<Arc<super::ps82c_lc1w::L1Wal>> { self.wal.read().unwrap_or_else(|e| e.into_inner()).clone() }
    pub fn set_wal(&self, w: Option<Arc<super::ps82c_lc1w::L1Wal>>) { *self.wal.write().unwrap_or_else(|e| e.into_inner()) = w; }
}

/// THE SENDER's timing of LC1 tries: BY TARGET SLOT (the lead's 18 Dec correction: more than half of our tries land one slot after
/// the slot they are sent in, so a try is aimed at the slot it should LAND in and carries that slot as its last valid slot).
/// THE CLOCK: the engine's own slot clock as this thread reads it (Shared.slot, polled every 0.5 ms while a window is armed): start(S)
/// = the pass in which the sender first saw slot S (the main loop publishes a slot at its first arrival on any feed); the start of the
/// NEXT slot is predicted start(S) + the slot length and replaced by the seen one when the clock gets there. THE SLOT LENGTH:
/// lc1_slot_ms when set; else the engine's measured slot time = the median of the last 31 one-slot steps of this clock (from 8 on),
/// before that the PoH clock's (feeds::entries::SLOT_US: the RPC's performance samples at the start, 400 ms without them).
/// Try i of target slot T's k is due at start(T) - lc1_lead_ms + i x slot / k ("lc1_stagger": "off": all at start(T) - lc1_lead_ms).
/// Only targets S and S + 1 can be due (a lead under a slot); a target the clock has passed is NEVER served (its unsent tries are
/// gone); with "even", a try whose successor is already due (the clock jumped) is dropped, not bunched. At most one try per window
/// per pass. No timer, no sleep: `due` is a map lookup and a few compares in the sender's own pass
#[derive(Default)]
pub struct SendL1 { st: FxHashMap<u64, [(u64, u32); 2]>, cur: (u64, u64), calls: u64, late: u64,
    /// LC1'S OWN QUEUE of due tries (worked by `send_pass`, ONE per sender pass, after every other arm's due tries)
    pub q: Vec<Job>,
    /// THE MEASURED SLOT TIME: the last one-slot steps of the clock as this thread saw them (ns), their median
    steps: VecDeque<u64>, med: Option<u64> }
/// one-slot steps kept for the measured slot time; it is used from this many on
const STEPS_N: usize = 31;
const STEPS_MIN: usize = 8;
impl SendL1 {
    /// every pass with an LC1 window: the slot's start; a step of exactly one slot is a sample of the slot time
    #[inline]
    pub fn clock(&mut self, slot: u64, now: u64) {
        if self.cur.0 == slot { return; }
        if slot == self.cur.0 + 1 && self.cur.1 > 0 {
            let d = now.saturating_sub(self.cur.1);
            if (50_000_000..=2_000_000_000).contains(&d) {
                if self.steps.len() >= STEPS_N { self.steps.pop_front(); }
                self.steps.push_back(d);
                if self.steps.len() >= STEPS_MIN { let mut v: Vec<u64> = self.steps.iter().copied().collect(); v.sort_unstable(); self.med = Some(v[v.len() / 2]); }
            }
        }
        self.cur = (slot, now);
    }
    /// the slot time this thread measured on the engine's slot clock (the median of the last 31 one-slot steps; None before 8)
    pub fn measured_ns(&self) -> Option<u64> { self.med }
    /// the start of target slot `t` on this thread's clock (mono ns): seen for the slot the clock is in, predicted for a later one
    #[allow(dead_code)]
    pub fn start_of(&self, t: u64, slot_ns: u64) -> u64 { self.cur.1 + t.saturating_sub(self.cur.0) * slot_ns }
    /// the stale tries dropped since the last call
    pub fn take_late(&mut self) -> u64 { std::mem::take(&mut self.late) }
    /// a try of window `id` (target slots lo ..= hi) is due now -> (its target slot, now - start(target) in ns)
    #[allow(clippy::too_many_arguments)]
    pub fn due(&mut self, id: u64, lo: u64, hi: u64, k: &SKeys, slot: u64, now: u64, slot_ns: u64) -> Option<(u64, i64)> {
        self.calls += 1;
        self.clock(slot, now);
        let t0 = self.cur.1 as i64;
        let kk = k.k.max(1);
        let e = self.st.entry(id).or_insert([(0, 0); 2]);
        for t in [slot, slot + 1] {
            if t < lo || t > hi { continue; }
            // the target's counter: its own, else a slot the clock has passed (its unsent tries are never served)
            let j = match e.iter().position(|x| x.0 == t) { Some(j) => j, None => { let Some(j) = e.iter().position(|x| x.0 < slot) else { continue }; e[j] = (t, 0); j } };
            let start = t0 + (t - slot) as i64 * slot_ns as i64;
            while e[j].1 < kk {
                let i = e[j].1;
                if (now as i64) < start + c1::send_off_ns(i, kk, k.lead_ms, slot_ns, k.even) { break; }
                e[j].1 += 1;
                if k.even && i + 1 < kk && (now as i64) >= start + c1::send_off_ns(i + 1, kk, k.lead_ms, slot_ns, true) { self.late += 1; continue; }
                return Some((t, now as i64 - start));
            }
        }
        None
    }
    pub fn gc(&mut self, sh: &Sh1) { if self.calls % 4096 == 0 && !self.st.is_empty() { self.st.retain(|id, _| sh.get(*id).is_some()); } }
}

/// a due try in LC1's queue: its window, the target slot, its offset against the target's start when it fell due, when that was
pub struct Job { pub(super) w: SWin, pub l: L1W, pub tgt: u64, pub off: i64, pub t_due: u64 }

/// THE RATE RULE (pure): an LC1 try takes a lane only with room ABOVE the reserve (half the burst) in its lane's and the global bucket:
/// the other arms' tokens are never the last ones it takes
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + ps55_mh1::reserve(lane.burst())) { return Err("lc1_reserve_lane"); }
    if !global.peek_n(now, 1 + ps55_mh1::reserve(global.burst())) { return Err("lc1_reserve_global"); }
    Ok(())
}
/// the lane: the planned one (the rotation), else the route's next lanes in order; a global refusal ends the walk (pure)
pub fn pick(n: usize, ri0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "no_route";
    for k in 0..n {
        let j = (ri0 + k) % n;
        match take(j) { Ok(()) => return Ok(j), Err(e) if e == "rate_global" || e == "lc1_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}
/// a try's values (pure): (T, B, the min tokens out it SIGNS, the price cap's real min tokens out, the limit price). CATCH: T and the
/// signed min tokens out are u64::MAX (two locks: the guard cannot pass, and were it ever passed the buy cannot fill)
pub fn try_vals(d: &Dyn, k: &SKeys, catch: bool) -> std::result::Result<(u64, u64, u64, u64, f64), &'static str> {
    if d.vsol == 0 || d.vtok == 0 { return Err("lc1_no_curve"); }
    if d.vsol > k.max_vsol { return Err("lc1_vsol"); }
    let Some((min_out, lim, _)) = c1::cap_min_out(d.vsol, d.vtok, k.size, d.fr, k.max_vsol) else { return Err("untradeable") };
    Ok((c1::t_of(d.vsol, d.vtok, k.leader_min, d.fr, catch), c1::floor_of(d.vsol, k.leader_min, d.fr, k.floor), if catch { u64::MAX } else { min_out }, min_out, lim))
}
/// what a try is built from
pub struct TryIn<'a> { pub program: Pk, pub user: Pk, pub launch: &'a Launch, pub own: Pk, pub watch: &'a [Pk],
    /// the TARGET slot = the guard's last valid slot (never the send slot)
    pub slot: u64, pub t: u64, pub b: u64, pub spend: u64, pub min_out: u64,
    pub cu_limit: u32, pub cu_price: u64, pub tip: Option<(Pk, u64)>, pub bh: [u8; 32], pub loaded: u32 }
/// THE TRY'S BYTES (signed; the WF1 live path's builders): the guard first (last valid slot = `slot`, the TARGET slot), the creation, the WSOL creation,
/// the buy, the tip last; v1: the CU limit, the total priority fee and the loaded-data limit in the header. -> (raw, roles, signature)
pub fn build_try(x: &TryIn, key: &SigningKey) -> std::result::Result<(Vec<u8>, pl::Roles, [u8; 64]), String> {
    let g = wl::guard_ix(x.program, x.slot, x.t, x.b, x.watch, Some(x.own), Some(x.launch.bonding_curve)).ok_or_else(|| format!("{} watched accounts", x.watch.len()))?;
    let (ixs, roles) = wl::try_ixs_v1(x.user, x.launch, x.spend, x.min_out, g, x.tip);
    let m = build::compile_v1(x.user, &ixs, x.bh, x.cu_limit, build::v1_priority_fee(x.cu_limit, x.cu_price), x.loaded)?;
    let raw = build::sign_v1(&m, key);
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&raw[raw.len() - 64..]);
    Ok((raw, roles, sig))
}
/// a failed try's fee when the feed gave none: 5,000 + the header's priority fee
pub fn fail_fee(cu_limit: u32, cu_price: u64) -> u64 { 5_000 + build::v1_priority_fee(cu_limit, cu_price) }

/// THE SENDER: LC1's queue, AFTER every other due try of the pass. The newest arms first (the order that matters when LC1's cap
/// bites); a try whose target slot the clock has passed is dropped; ONE try is built and written per pass (about 0.14 ms measured
/// in the dry sender test: the most LC1 can add to the next pass), the rest stay queued for the next pass
#[allow(clippy::too_many_arguments)]
pub(super) fn send_pass(sh: &Shared, sc: &mut SCfg, global: &mut send::TokenBucket, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, q: &mut Vec<Job>, slot_len: u64,
                        bits62g: &FxHashMap<String, Vec<u64>>, body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) {
    let k = sh.lc1.keys();
    c1::newest_first(q, |j| j.l.seq);
    while q.len() > QUEUE_MAX { if let Some(j) = q.pop() { sh.lc1.drop_note(j.w.id, j.tgt, "lc1_queue_full"); } }
    let mut built = false;
    let mut keep: Vec<Job> = Vec::new();
    for j in q.drain(..) {
        if built { keep.push(j); continue; }
        let now = arbx::fast::mono_ns();
        // the slot the sender's clock is in NOW (a queued try may have crossed a slot): never for a target slot that has passed
        let slot = sh.cur_slot();
        if slot > j.tgt { sh.lc1.skip(j.w.id, j.tgt, "lc1_slot_over"); continue; }
        built = send_try(sh, sc, global, out, atx, &j.w, j.l, &k, slot, j.tgt, now, j.off + now.saturating_sub(j.t_due) as i64, slot_len, bits62g, body, req, warned);
    }
    *q = keep;
}

/// ONE LC1 TRY (catch or probe / live). Nothing of any other window's path runs here. -> true once a try was BUILT (signed): the
/// pass builds no second one
#[allow(clippy::too_many_arguments)]
fn send_try(sh: &Shared, sc: &mut SCfg, global: &mut send::TokenBucket, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, w: &SWin, l: L1W, k: &SKeys, slot: u64, tgt: u64, now: u64, off_ns: i64, slot_len: u64,
            bits62g: &FxHashMap<String, Vec<u64>>, body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) -> bool {
    let t0 = arbx::fast::mono_ns();
    // (`slot` = the slot the sender's clock is in = the SEND slot; `tgt` = the TARGET slot the try is aimed at = its last valid slot)
    let skip = |why: &'static str| sh.lc1.skip(w.id, tgt, why);
    if !k.sends { skip("lc1_mode"); return false; }
    if tgt < l.lo || tgt > l.hi || tgt < slot { skip("window_over"); return false; }
    // dip82c: LC1's own wallet (None = dip82b: the run wallet signs and pays)
    let wal = sh.lc1.wal();
    // the run's own gate (the kill switch / stop, the profit lock, the one-position pauses), as every arm's try; dip82c: with LC1's
    // own wallet, ITS balance instead of the run wallet's
    let gate = match &wal { None => send_gate(sh, sc.cfg.one_position, k.size), Some(_) => super::ps82c_lc1w::wal_gate(sh, sc.cfg.one_position, k.size, l.catch) };
    if let Some(why) = gate { skip(why); return false; }
    if !l.catch && sh.lc1.open_pos.load(Ordering::Relaxed) >= k.max_open { skip("lc1_max_open"); return false; }
    let Some(d) = sh.lc1.dyn_of(w.id) else { skip("window_over"); return false };
    let (t, b, min_sig, min_out, lim) = match try_vals(&d, k, l.catch) { Ok(v) => v, Err(why) => { skip(why); return false; } };
    // THE CATCH LOCK, checked again where the bytes are made: a catch try never leaves with a T or a min tokens out that could pass
    if l.catch && (t != u64::MAX || min_sig != u64::MAX) { skip("lc1_catch_lock"); return false; }
    let Some(atas) = d.atas.as_ref() else { skip("lc1_no_atas"); return false };
    let watch = c1::watch(atas, d.hold);
    if watch.is_empty() { skip("lc1_no_leaders"); return false; }
    // the TARGET slot's leader decides the route
    let (leader, client) = lat::leader_of(tgt).unwrap_or_default();
    if sc.cfg.b43.skip_client(&client) { skip("skip_client"); return false; }
    // LC1's own HARD cap first (nothing taken), then a lane with room above the reserve, then LC1's slot of the second
    if !sh.lc1.rate_ok(now) { sh.lc1.drop_note(w.id, tgt, "lc1_rate"); return false; }
    let class = lat::class(&client);
    let rkey = if sc.routes.contains_key(class) { class } else { "default" };
    let Some(rs) = sc.routes.get_mut(rkey) else { skip("no_route"); return false };
    if rs.is_empty() { skip("no_route"); return false; }
    let off62g = sh.f47.lanes_off.load(Ordering::Acquire);
    let act62g = if off62g == 0 { None } else { ps62g::active(off62g, bits62g.get(rkey).map_or(&[][..], |v| v.as_slice())) };
    if act62g.as_ref().is_some_and(|a| a.is_empty()) { skip("lanes_off"); return false; }
    // THE ROTATION: try n of the window takes the route's lane n (the window's own offset), the next ones in turn
    let (rn, rk0) = ps62g::plan(&act62g, rs.len(), w.n as usize + w.id as usize);
    let at = |j: usize| ps62g::at(&act62g, j);
    let ri = match pick(rn, rk0, |j| { let r = &mut rs[at(j)]; if !sh.lc1.lane_ok(&r.path.name, l.catch) { return Err("lc1_lane_unseen"); } rate_ok(&*global, &r.bucket, now)?;
        take_rate(&mut *global, &mut r.bucket, now, || r.path.fast_budget()) }) {
        Ok(i) => at(i), Err(why) => { if why == "lc1_lane_unseen" || why == "no_route" { skip(why) } else { sh.lc1.drop_note(w.id, tgt, why) } return false; } };
    sh.lc1.rate_take(now);
    let r = &mut rs[ri];
    let tip = c1::tip_of(k.tip, r.path.tip(0), sc.cfg.tip, r.path.kind.min_tip());
    let Some((bh, bh_age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) else { skip("no_blockhash"); return false };
    if bh_age > Duration::from_secs(20) { skip("blockhash_old"); return false; }
    let (user, key) = match &wal { Some(w) => (w.user, &*w.key), None => (sc.user, &sc.key) };
    let x = TryIn { program: k.program, user, launch: &w.launch, own: d.own, watch: &watch, slot: tgt, t, b, spend: k.size, min_out: min_sig, cu_limit: k.cu_limit, cu_price: k.cu_price, tip, bh,
        loaded: speed16::loaded_limit().unwrap_or(wl::V1_LOADED_DEFAULT) };
    let (raw, roles, sig) = match build_try(&x, key) { Ok(v) => v, Err(e) => { skip("build_error"); warn_once(out, warned, "lc1_build", &e); return true; } };
    if let Err(e) = r.path.check(&raw) { skip("path_check"); warn_once(out, warned, &r.path.name, &format!("{e:#}")); return true; }
    #[cfg(test)]
    test_raw::note(w.id, tgt, slot, &raw);
    let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
    let tag = pl::PS_TAG | seq;
    let t_send = arbx::feeds::clock::now_ns();
    let t1 = arbx::fast::mono_ns();
    let x46 = psprobe46::X46 { probe: None, ab: 0, spend: k.size, fr: d.fr, sv: d.vsol, st: d.vtok, min: min_out };
    let mut a = Att { sp: None, w: w.id, n: w.n, mint: w.mint, sig, tag, path: r.path.name.clone(), client: client.clone(), slot, deadline: tgt, lim, min_out: min_sig, p_sign: d.vsol as f64 / d.vtok.max(1) as f64,
        sign_pos: w.pos, t_send, roles, tip: tip.map_or(0, |t| t.1), wst: "dry", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46, rf: None, rg: None, rv7: None };
    if !sc.cfg.dry {
        sh.lc1.side_put(sig, Side { n_leaders: watch.len() as u8, cu_price: k.cu_price, off_us: (off_ns / 1_000).clamp(i32::MIN as i64, i32::MAX as i64) as i32 });
        // a failed try's fee on its own header values (the main loop's fallback when the feed gave none)
        if !l.catch { ps43_b::tier_fee_note(&sig, fail_fee(k.cu_limit, k.cu_price)); }
        // registered BEFORE the write: the main loop knows the signature before its landing can arrive
        let _ = atx.send(a.clone());
        a.wst = if sc.cfg.b43.single_token { ps43_b::send_one_prepaid(r, &raw, tag, &sc.handle, body, req) } else { send_one(r, &raw, tag, &sc.handle, body, req) };
        if l.catch { sh.lc1.csent.fetch_add(1, Ordering::Relaxed); } else { sh.lc1.sent.fetch_add(1, Ordering::Relaxed); }
    } else if l.catch { sh.lc1.cdry.fetch_add(1, Ordering::Relaxed); } else { sh.lc1.dry.fetch_add(1, Ordering::Relaxed); }
    let t2 = arbx::fast::mono_ns();
    let lc1 = json!({"catch": l.catch, "win": [l.lo, l.hi], "target_slot": tgt, "send_slot": slot, "last_valid": tgt, "T": t, "B": b, "n_leaders": watch.len(), "max_vsol": k.max_vsol, "class": class, "format": "v1",
        "send_off_ms": off_ns as f64 / 1e6, "stagger": if k.even { "even" } else { "off" }, "lead_ms": k.lead_ms, "slot_ms": slot_len as f64 / 1e6});
    // dip82c: the paying wallet (only with LC1's own wallet: without it the record is dip82b's)
    let mut lc1 = lc1;
    if wal.is_some() { lc1["wallet"] = b58(&user).into(); }
    // a live try: the regular attempt record (the paper / dipmon count real tries); a catch try: its lc1_try at its landing (a dry
    // run's catch try: here, it has no landing)
    if !l.catch {
        let _ = out.send(Out::Rec(json!({"ev": "presend_attempt", "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "tag": seq, "path": a.path, "client": a.client,
            "leader": leader.chars().take(8).collect::<String>(), "slot": slot, "deadline": tgt, "en_slot": l.hi, "vsol": d.vsol, "vtok": d.vtok, "p": a.p_sign, "lim": lim, "min_out": min_sig, "spend": k.size,
            "tip": a.tip, "cu": k.cu_limit, "cu_price": k.cu_price, "pos": [w.pos.0, w.pos.1, w.pos.2], "t": t_send, "w_status": a.wst, "dry": sc.cfg.dry, "build_us": (t1 - t0) as f64 / 1e3,
            "write_us": (t2 - t1) as f64 / 1e3, "bh_age_ms": bh_age.as_secs_f64() * 1e3, "bytes": raw.len(), "kind": "lc1", "lc1": lc1})));
    } else if sc.cfg.dry {
        let mut r = json!({"ev": "lc1_try", "dry": true, "catch": true, "w": a.w, "n": a.n, "sig": bs58::encode(&a.sig).into_string(), "mint": b58(&a.mint), "lane": a.path, "leader_client": a.client,
            "target_slot": tgt, "send_slot": slot, "send_off_ms": off_ns as f64 / 1e6, "land_slot": null, "index": null, "on_target": null, "err": null, "fee": 0, "cu_price": k.cu_price, "n_leaders": watch.len(), "min_out": min_sig, "would_min_out": min_out, "tip": a.tip, "cu": k.cu_limit,
            "bytes": raw.len(), "lc1": lc1, "t": t_send});
        if wal.is_some() { r["wallet"] = b58(&user).into(); }
        let _ = out.send(Out::Rec(r));
    }
    true
}

/// tests: the signed bytes of the tries the sender built (window, target slot, send slot, raw), kept only while a test asks
#[cfg(test)]
pub mod test_raw {
    pub static KEEP: std::sync::Mutex<Option<Vec<(u64, u64, u64, Vec<u8>)>>> = std::sync::Mutex::new(None);
    pub fn note(w: u64, tgt: u64, slot: u64, raw: &[u8]) { if let Some(v) = KEEP.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { v.push((w, tgt, slot, raw.to_vec())); } }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's state
/// an armed mint (followed from its create; with or without a sender window)
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Arm {
    pub mint: Pk, pub c: u64, pub lo: u64, pub hi: u64, pub dev: u64, pub host: String, pub seq: u64,
    pub vsol: u64, pub vtok: u64, pub fr: f64,
    /// each listed leader's net tokens from the trades seen; the mask of the ones that hold
    pub bal: Vec<u64>, pub hold: u64,
    /// the mint's trades (slot, block index); the last curve of each slot (slot, vsol, vtok)
    pub tape: VecDeque<(u64, u32)>, pub ends: VecDeque<(u64, u64, u64)>,
    /// the sender window (a catch id or a live window), the mode it was armed in
    pub wid: Option<u64>, pub mode: Mode,
    /// why it has no sender window (a sending mode only)
    pub no_send: Option<&'static str>,
    /// tries sent per TARGET slot; the landed tries (slot, block index, signature, lane, result)
    pub sent: BTreeMap<u64, u32>, pub lands: Vec<(u64, u32, [u8; 64], String, String)>,
    /// the leader buys seen (slot, block index, leader)
    pub buys: Vec<(u64, u32, Pk)>,
}
/// one listed leader's buy, waiting for its slot to settle
#[derive(Clone, Debug)]
pub struct Ev { pub mint: Pk, pub leader: Pk, pub slot: u64, pub idx: u32, pub sol: u64, pub vsol: u64, pub vtok: u64, pub fr: f64, pub armed: bool, pub held: bool, pub mode: Mode, pub wid: Option<u64>,
    pub no_send: Option<&'static str>, pub lag: i64, pub carry: usize, pub t_rx: u64, pub at: Instant }
/// an open LC1 position's story
#[derive(Clone, Debug)]
pub struct PosX { pub w: u64, pub mint: Pk, pub sig: [u8; 64], pub slot: u64, pub idx: u32, pub size: u64, pub tokens: u64, pub behind: Option<u64>, pub leader: Option<Pk>, pub leader_exit: Option<&'static str>,
    pub sell: Option<(u64, String)>, pub closed: Option<Instant>, pub done: bool }
#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub creates: u64, pub armed: u64, pub not_armed: BTreeMap<&'static str, u64>, pub no_send: BTreeMap<&'static str, u64>, pub win_ends: BTreeMap<&'static str, u64>,
    /// leader buys seen; of them on an armed mint in its window while sending and not held; caught; by miss reason
    pub events: u64, pub ev_armed: u64, pub ev_caught: u64, pub miss: BTreeMap<&'static str, u64>, pub hist: [u64; 5], pub paper: i64, pub paper_n: u64,
    /// ... since the mode last went to probe / live (the catch-rate stop)
    pub b_armed: u64, pub b_caught: u64,
    /// catch tries: registered, landed, unseen, fees, by result; live tries likewise
    pub c_tries: u64, pub c_landed: u64, pub c_unseen: u64, pub c_fee: u64, pub c_res: BTreeMap<String, u64>,
    pub l_tries: u64, pub l_landed: u64, pub l_unseen: u64, pub l_fee: u64, pub l_res: BTreeMap<String, u64>,
    /// per lane: sent, landed, unseen, landed ON TARGET (in the target slot), early (a slot before it), late (after it)
    pub lanes: BTreeMap<String, [u64; 6]>,
    /// the last landed tries: on target?; the on-target warnings said
    pub last_on: VecDeque<bool>, pub warns: u64,
    pub fills: u64, pub wins: u64, pub realized: i64, pub rz_n: u64, pub behind: Vec<u64>, pub exits: BTreeMap<&'static str, u64>, pub closed: u64, pub unsold: u64, pub impossible: u64,
    pub lx_log: u64, pub lx_live: u64, pub superseded: u64, pub drops_said: u64,
}
pub struct Lc1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the arm's mode was not off (or a key was refused) once: only then anything of it is written
    pub used: bool,
    /// THE SWITCH the hot paths read (mode != off)
    pub on: bool,
    pub m: Modes, pub mode: Mode, pub k: Keys, pub stop: Option<(&'static str, String)>, pub trips: u64,
    pub hosts: Arc<FxHashSet<String>>, pub leaders: Arc<Vec<Pk>>, lead_ix: FxHashMap<Pk, usize>,
    /// the list files in use: (path, mtime, last stat, the last error said)
    lists: [(String, Option<std::time::SystemTime>, Option<Instant>, Option<String>); 2],
    /// the executed feed's newest slot; arm / catch-window counters
    pub exec: u64, pub seq: u64, pub cn: u64,
    pub arms: FxHashMap<Pk, Arm>, arm_q: VecDeque<(u64, Pk)>,
    /// the mints LC1 bought in this run (one buy per mint per run)
    pub bought: FxHashSet<Pk>,
    /// sender windows: catch id -> mint, live window -> mint
    pub cw: FxHashMap<u64, Pk>, pub lw: FxHashMap<u64, Pk>,
    /// the catch tries' own book
    pub catts: FxHashMap<[u8; 64], (Att, bool)>, corder: VecDeque<(u64, [u8; 64], Instant)>,
    pub evs: VecDeque<Ev>,
    pub pos: FxHashMap<u64, PosX>,
    pub rz_tx: crossbeam_channel::Sender<(u64, i64)>, pub rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    pub n: Cnt,
    /// seconds spent in catch / in probe + live (the hours budgets); the mode's start
    pub catch_secs: f64, pub buy_secs: f64, since: Option<Instant>,
    /// tests: seconds added to the running mode's time
    pub test_secs: f64,
    pub unseen_run: u64,
    pub(super) last_state: Option<Instant>, last_drop: Option<Instant>, last_warn: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the token-account worker (None: derived on the calling thread: the tests)
    ata_tx: Option<crossbeam_channel::Sender<AtaJob>>,
}
pub struct AtaJob { pub id: u64, pub mint: Pk, pub leaders: Arc<Vec<Pk>>, pub user: Pk }
/// the leaders' token accounts of a mint (Token-2022: a create_v2 launch's) and our own, into the sender's registry
pub fn ata_job(sh: &Sh1, j: &AtaJob) {
    let atas: Vec<Pk> = j.leaders.iter().map(|w| arbx::pda::ata(w, &j.mint, &arbx::pda::TOKEN_2022)).collect();
    sh.set_atas(j.id, Arc::new(atas), arbx::pda::ata(&j.user, &j.mint, &arbx::pda::TOKEN_2022));
}
impl Default for Lc1 {
    fn default() -> Lc1 {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Lc1 { ctl: None, used: false, on: false, m: Modes::default(), mode: Mode::Off, k: Keys::defaults(u64::MAX), stop: None, trips: 0, hosts: Arc::new(FxHashSet::default()), leaders: Arc::new(Vec::new()),
            lead_ix: FxHashMap::default(), lists: [(String::new(), None, None, None), (String::new(), None, None, None)], exec: 0, seq: 0, cn: 0, arms: FxHashMap::default(), arm_q: VecDeque::new(),
            bought: FxHashSet::default(), cw: FxHashMap::default(), lw: FxHashMap::default(), catts: FxHashMap::default(), corder: VecDeque::new(), evs: VecDeque::new(), pos: FxHashMap::default(), rz_tx, rz_rx,
            n: Cnt::default(), catch_secs: 0.0, buy_secs: 0.0, since: None, test_secs: 0.0, unseen_run: 0, last_state: None, last_drop: None, last_warn: None, ctl_changes: 0, ctl_errors: 0, ata_tx: None }
    }
}
fn sol(v: u64) -> f64 { v as f64 / 1e9 }
fn sig58(s: &[u8; 64]) -> String { bs58::encode(s).into_string() }
impl Lc1 {
    /// the state as one object (the mode + every key): the ledger-mode records' "dip81": {"lc1": ..}
    pub fn state(&self) -> serde_json::Value { let mut j = self.k.json(); j[c1::K_MODE] = self.mode.s().into(); j }
    /// seconds in catch / in probe + live, the running stretch included
    pub fn secs(&self) -> (f64, f64) {
        let run = self.since.map_or(0.0, |t| t.elapsed().as_secs_f64()) + self.test_secs;
        match self.mode { Mode::Catch => (self.catch_secs + run, self.buy_secs), Mode::Probe | Mode::Live => (self.catch_secs, self.buy_secs + run), _ => (self.catch_secs, self.buy_secs) }
    }
    pub fn stop_in(&self) -> c1::StopIn {
        let (cs, bs) = self.secs();
        c1::StopIn { catch_fee: self.n.c_fee, catch_secs: cs, fills: self.n.fills, realized: self.n.realized, realized_n: self.n.rz_n, fail_fee: self.n.l_fee, buy_secs: bs, ev_armed: self.n.b_armed, ev_caught: self.n.b_caught,
            behind: self.n.behind.clone() }
    }
    pub fn catch_rate(&self) -> Option<f64> { (self.n.ev_armed > 0).then(|| self.n.ev_caught as f64 / self.n.ev_armed as f64) }
    /// set the lists by hand (tests)
    #[cfg(test)]
    pub fn test_lists(&mut self, hosts: &[&str], leaders: &[Pk]) {
        self.hosts = Arc::new(hosts.iter().map(|s| s.to_string()).collect());
        self.leaders = Arc::new(leaders.to_vec());
        self.lead_ix = leaders.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    }
}

impl PsLive {
    // ------------------------------------------------------------------------------------------------ the control file
    pub(super) fn lc1_start(&mut self) {
        self.lc1 = Lc1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), k: Keys::defaults(self.cfg.size_cap), ..Default::default() };
        self.lc1_ctl_check(true);
    }
    pub(super) fn lc1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.lc1.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.lc1.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.lc1.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => c1::ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => c1::ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
        self.lc1_apply(got, &path);
    }
    fn lc1_out(&mut self, ok: bool, mut j: serde_json::Value, l: String) {
        j["ev"] = "presend_live_ledger_mode".into(); j["ok"] = ok.into(); if j.get("dip81").is_none() { j["dip81"] = true.into(); } j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(l);
    }
    /// one read of the control file (pure parse in; records, lines, the state out)
    pub(super) fn lc1_apply(&mut self, got: std::result::Result<c1::Ctl, String>, path: &str) {
        let c = match got {
            Err(e) => {
                // a file that is not JSON: LC1 says so only when it was ever on (the other arms' readers say it for themselves)
                if self.lc1.used { self.lc1.ctl_errors += 1; self.lc1_out(false, json!({"key": c1::K_MODE, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip81: the control file REFUSED ({e}): nothing changes")); }
                return;
            }
            Ok(c) => c,
        };
        // NOTHING until an lc1 key asks for something: "lc1" absent / off with no refused key = dip80 byte for byte
        let wants = !matches!(c.mode, Kv::Absent | Kv::Val(Mode::Off));
        if !self.lc1.used && !wants { return; }
        self.lc1.used = true;
        for (k, e) in &c.errs {
            self.lc1.ctl_errors += 1;
            self.lc1_out(false, json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip81: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let old = self.lc1.k.clone();
        let new = c1::keys_after(&c, &old, self.cfg.size_cap);
        if new != old {
            let (mut was, mut now) = (serde_json::Map::new(), serde_json::Map::new());
            for k in c1::KEYS.iter().chain(c1::EXTRA.iter()) { let (a, b) = (old.get(k), new.get(k)); if a != b { was.insert(k.to_string(), a); now.insert(k.to_string(), b); } }
            self.lc1.k = new;
            self.lc1.ctl_changes += 1;
            let l = format!("  PRESEND LIVE LEDGER MODES dip81: LC1 keys {} ({path})", now.iter().map(|(k, v)| format!("{k} {} -> {v}", was.get(k).cloned().unwrap_or_default())).collect::<Vec<_>>().join(", "));
            self.lc1_out(true, json!({"dip81": {"lc1": now}, "was": {"dip81": {"lc1": was}}, "path": path}), l);
            if self.lc1.on { self.lc1_lists_check(true); }
        }
        // the mode
        let was = self.lc1.mode;
        let dry = self.cfg.dry;
        let mut st = self.lc1.m.step(&c.mode, dry, self.sh.lc1.seen_any());
        // dip82c: with LC1's own wallet, a sending mode needs the wallet ready (refused aloud, kept at log; nothing without the wallet)
        if self.l1w.user.is_some() && st.held.is_none() && st.refused.is_none() && st.mode.sends() && st.mode != self.lc1.mode { st.mode = self.lc1w_gate_mode(st.mode, path); }
        if let Some(h) = st.held {
            self.lc1_out(false, json!({"key": c1::K_MODE, "err": format!("held ({h})"), "kept": st.mode.s(), "path": path}), format!("  PRESEND LIVE LEDGER MODES dip81: \"lc1\" is HELD at {} ({}): write \"lc1\": \"log\", then the mode again",
                st.mode.s(), if h == "start" { "a sending mode was in the control file when the run started".to_string() } else { format!("LC1 stopped itself: {h}") }));
        }
        if let Some(r) = st.refused {
            self.lc1_out(false, json!({"key": c1::K_MODE, "err": format!("refused ({r})"), "kept": st.mode.s(), "path": path}), format!("  PRESEND LIVE LEDGER MODES dip81: \"lc1\" is REFUSED, kept at {} ({})", st.mode.s(), match r {
                "dry_run" => "this run does not send".to_string(),
                _ => "probe / live need a catch try of THIS run that the engine saw land: run \"lc1\": \"catch\" first, then write the mode again".to_string() }));
        }
        if !matches!(c.mode, Kv::Val(m) if m.sends()) && self.lc1.stop.is_some() && st.held.is_none() { self.lc1.stop = None; }
        self.lc1_set_mode(st.mode, was, path, None);
        self.sh.lc1.set_keys(SKeys::of(&self.lc1.k, self.lc1.mode));
        if self.lc1.mode.sends() { self.lc1_stop_check(); }
    }
    /// the mode moves: the clocks of the hours budgets, the tap, the lists, the sender windows of the old mode end
    fn lc1_set_mode(&mut self, want: Mode, was: Mode, path: &str, by: Option<&'static str>) {
        if want == was { return; }
        // the old mode's time
        if let Some(t) = self.lc1.since.take() { let s = t.elapsed().as_secs_f64() + self.lc1.test_secs; match was { Mode::Catch => self.lc1.catch_secs += s, Mode::Probe | Mode::Live => self.lc1.buy_secs += s, _ => {} } }
        self.lc1.test_secs = 0.0;
        self.lc1.mode = want;
        self.lc1.on = want != Mode::Off;
        if want.sends() { self.lc1.since = Some(Instant::now()); }
        if want.buys() && !was.buys() { self.lc1.n.b_armed = 0; self.lc1.n.b_caught = 0; }
        self.lc1.ctl_changes += 1;
        arbx::dip::uri_tap(self.lc1.on);
        if self.lc1.on { self.lc1_lists_check(true); self.lc1_ata_thread(); }
        self.sh.lc1.set_keys(SKeys::of(&self.lc1.k, want));
        let mut r = json!({"dip81": {"lc1": {"lc1": want.s()}}, "was": {"dip81": {"lc1": {"lc1": was.s()}}}, "path": path, "state": self.lc1.state()});
        if let Some(b) = by { r["by"] = "stop".into(); r["stop"] = b.into(); }
        let l = format!("  PRESEND LIVE LEDGER MODES dip81: lc1 {} -> {} ({}) | {}", was.s(), want.s(), by.map_or(path.to_string(), |b| format!("by itself: {b}")), self.lc1_meaning());
        self.lc1_out(true, r, l);
        // every sender window of the old mode ends (the armed mints stay followed: their events are still judged); new creates arm in the new mode
        self.lc1_end_windows("lc1_mode");
        if want == Mode::Off { self.lc1.arms.clear(); self.lc1.arm_q.clear(); self.lc1.evs.clear(); }
    }
    fn lc1_meaning(&self) -> String {
        let k = &self.lc1.k;
        match self.lc1.mode {
            Mode::Off => "LC1 OFF: nothing runs".to_string(),
            Mode::Log => format!("LC1 LOG: arm decisions, leader buys and the paper value are recorded; NOTHING is sent | {} hosts, {} leaders", self.lc1.hosts.len(), self.lc1.leaders.len()),
            Mode::Catch => format!("LC1 CATCH: REAL tries that can never buy (T = u64::MAX, min tokens out = u64::MAX): {} per armed mint per slot, <= {}/s, CU price {}; costs failed-try fees only; stops itself at {:.3} SOL of fees or {} h",
                k.k, k.tps, k.cu_price, sol(k.catch_fee), k.catch_hours),
            m => format!("LC1 {}: REAL BUYS of {:.3} SOL behind a listed leader's buy >= {:.2} SOL, exit {} slot(s) after the fill | {} tries per armed mint per slot, <= {}/s | budgets: {} fills, loss {:.2} SOL, failed-try fees {:.2} SOL, {} h; stops: catch < {:.0}% after {} events, P&L <= 0 after {} fills, median trades behind > {} after {} fills",
                m.s().to_uppercase(), sol(k.size), sol(k.leader_min), k.exit, k.k, k.tps, k.max_fills, sol(k.loss_cap), sol(k.fail_fee), k.max_hours, k.stop_catch * 100.0, c1::STOP_EVENTS, c1::STOP_PNL_FILLS, c1::STOP_BEHIND_MED, c1::STOP_BEHIND_FILLS),
        }
    }
    /// the token-account worker (once; the tests derive on the calling thread)
    fn lc1_ata_thread(&mut self) {
        if self.lc1.ata_tx.is_some() || cfg!(test) { return; }
        let (tx, rx) = crossbeam_channel::unbounded::<AtaJob>();
        let sh = self.sh.clone();
        if std::thread::Builder::new().name("lc1-ata".into()).spawn(move || { while let Ok(j) = rx.recv() { ata_job(&sh.lc1, &j); } }).is_ok() { self.lc1.ata_tx = Some(tx); }
    }
    /// the list files: re-read when their path or mtime changed (a stat every 30 s); a bad file keeps the old list, said once per error
    pub(super) fn lc1_lists_check(&mut self, force: bool) {
        for i in 0..2 {
            let path = if i == 0 { self.lc1.k.hosts.clone() } else { self.lc1.k.leaders.clone() };
            let (p0, mt0, at, err0) = self.lc1.lists[i].clone();
            if !force && p0 == path && at.is_some_and(|t| t.elapsed() < LISTS_EVERY) { continue; }
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            self.lc1.lists[i].2 = Some(Instant::now());
            if p0 == path && mt == mt0 && (mt.is_some() || err0.is_some()) { continue; }
            self.lc1.lists[i].0 = path.clone();
            self.lc1.lists[i].1 = mt;
            let what = if i == 0 { "hosts" } else { "leaders" };
            let got: std::result::Result<usize, String> = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| if i == 0 {
                c1::parse_hosts(&b).map(|h| { let n = h.len(); self.lc1.hosts = Arc::new(h); n })
            } else {
                c1::parse_leaders(&b).map(|l| { let n = l.len(); self.lc1.lead_ix = l.iter().enumerate().map(|(i, k)| (*k, i)).collect(); self.lc1.leaders = Arc::new(l); n })
            });
            match got {
                Ok(n) => {
                    self.lc1.lists[i].3 = None;
                    self.rec(json!({"ev": "lc1_lists", "what": what, "ok": true, "n": n, "path": path, "t": arbx::feeds::clock::now_ns()}));
                    self.line(format!("  LC1 LIST {what}: {n} loaded from {path}"));
                    // a new leader list: the armed mints' balances are per list index: the sender windows end, the mints are followed on the new list from now
                    if i == 1 { self.lc1_end_windows("lc1_list"); let n = self.lc1.leaders.len(); for a in self.lc1.arms.values_mut() { a.bal = vec![0; n]; a.hold = 0; } }
                }
                Err(e) => {
                    if err0.as_deref() != Some(e.as_str()) {
                        let kept = if i == 0 { self.lc1.hosts.len() } else { self.lc1.leaders.len() };
                        self.rec(json!({"ev": "lc1_lists", "what": what, "ok": false, "err": e, "kept": kept, "path": path, "t": arbx::feeds::clock::now_ns()}));
                        self.line(format!("  LC1 LIST {what}: {path} REFUSED ({e}): the old list stays ({kept})"));
                    }
                    self.lc1.lists[i].3 = Some(e);
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------------ the feed
    /// window `w` is a live LC1 window (armed, ended, or its position open)
    #[inline]
    pub(super) fn lc1_w(&self, w: u64) -> bool { !self.lc1.lw.is_empty() && self.lc1.lw.contains_key(&w) }
    /// disarm(): the last slot a try of live LC1 window `w` can land in: the slot after the one the clock is in (a try's last valid slot
    /// is its target slot: the send slot or the next)
    pub(super) fn lc1_hi(&self, w: u64) -> Option<u64> { self.lc1_w(w).then(|| self.sh.cur_slot() + 1) }
    /// on_exec, after the detector took this tx's creates: the executed slot clock, the arm decisions of its creates
    pub(super) fn lc1_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        if a.slot > self.lc1.exec { self.lc1.exec = a.slot; self.lc1_clock(); }
        if !x.ok { return; }
        for c in &x.creates { self.lc1_create(a, x, c, launch_of, reactive_open); }
    }
    /// ONE CREATE: the arm rule, the run's rules, the record lc1_arm; armed -> followed (and, in a sending mode, its sender window)
    fn lc1_create(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, c: &arbx::dip::CreateEvent, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let slot = a.slot;
        self.lc1.n.creates += 1;
        let uri = arbx::dip::uri_take(&c.mint);
        let host = uri.as_deref().and_then(c1::uri_host);
        let dev: u64 = x.trades.iter().filter(|e| e.buy && e.mint == c.mint && (e.user == c.creator || e.user == c.user)).map(|e| e.sol).sum();
        let payer = a.tx.keys.first().copied().unwrap_or(c.user);
        let mut why = c1::arm_why(dev, x.mayhem, host.as_deref(), &self.lc1.hosts, &self.lc1.k);
        if why.is_none() && self.lc1.leaders.is_empty() { why = Some("no_leaders"); }
        if why.is_none() && (self.bl_listed(&payer) || self.bl_listed(&c.creator)) { why = Some("blocklist"); }
        if why.is_none() && self.lc1.arms.contains_key(&c.mint) { why = Some("seen"); }
        if why.is_none() && self.lc1.arms.len() >= ARMS_MAX { why = Some("cap_armed"); }
        let mode = self.lc1.mode;
        let (lo, hi) = c1::window(slot, &self.lc1.k);
        let mut r = json!({"ev": "lc1_arm", "mint": b58(&c.mint), "create_slot": slot, "dev_sol": sol(dev), "host": host, "mayhem": x.mayhem, "armed": why.is_none(), "reason_if_not": why, "mode": mode.s(),
            "creator": b58(&c.creator), "idx": x.index, "t": arbx::feeds::clock::now_ns()});
        if let Some(w) = why { *self.lc1.n.not_armed.entry(w).or_default() += 1; self.rec(r); return; }
        self.lc1.n.armed += 1;
        self.lc1.seq += 1;
        let seq = self.lc1.seq;
        // the curve after the create tx (its dev buy's reserves), else pump's starting curve
        let last = x.trades.iter().rev().find(|e| e.mint == c.mint);
        let (vsol, vtok, fr) = last.map_or((VSOL0, VTOK0, arbx::presend::fee_rate(0, 0)), |e| (e.vsol, e.vtok, arbx::presend::fee_rate(e.fbps, e.cbps)));
        let n = self.lc1.leaders.len();
        let mut arm = Arm { mint: c.mint, c: slot, lo, hi, dev, host: host.clone().unwrap_or_default(), seq, vsol, vtok, fr, bal: vec![0; n], hold: 0, tape: VecDeque::new(), ends: VecDeque::new(), wid: None, mode,
            no_send: None, sent: BTreeMap::new(), lands: Vec::new(), buys: Vec::new() };
        arm.ends.push_back((slot, vsol, vtok));
        // a listed leader that bought inside the create tx already holds
        for e in x.trades.iter().filter(|e| e.mint == c.mint) { if let Some(&li) = self.lc1.lead_ix.get(&e.user) { if e.buy { arm.bal[li] = arm.bal[li].saturating_add(e.tok); } else { arm.bal[li] = arm.bal[li].saturating_sub(e.tok); } } }
        arm.hold = arm.bal.iter().enumerate().filter(|(_, b)| **b > 0).fold(0u64, |m, (i, _)| m | (1u64 << i));
        if mode.sends() {
            let launch = self.launches.get(&c.mint).cloned().or_else(|| launch_of(&c.mint));
            let gate: Option<&'static str> = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
                else if breaker_paused(&self.sh) { Some("breaker") }
                else if self.paused47_peek() { Some("pause_window") }
                // dip82: a KESTREL window (the create slot + 1 at most) never blocks LC1 (its window starts later; LC1 takes `armed` over)
                else if mode.buys() && self.armed.get(&c.mint).is_some_and(|id| !self.kes_w(*id)) { Some("blocked_armed") }
                else if mode.buys() && (self.pos.contains_key(&c.mint) || self.free_at.get(&c.mint).is_some_and(|f| Instant::now() < *f)) { Some("blocked_position") }
                else if mode.buys() && self.atas.contains_key(&c.mint) { Some("blocked_ata_open") }
                else if mode.buys() && reactive_open(&c.mint) { Some("reactive_position") }
                else if mode.buys() && self.lc1.bought.contains(&c.mint) { Some("bought") }
                else { psrearm::launch_refusal(launch.as_ref(), self.allow_holder) };
            match (gate, launch) {
                (None, Some(la)) => { let id = self.lc1_window(&arm, la, mode); arm.wid = Some(id); r["w"] = id.into(); }
                (g, _) => { let g = g.unwrap_or("no_launch_accounts"); arm.no_send = Some(g); *self.lc1.n.no_send.entry(g).or_default() += 1; r["no_window"] = g.into(); }
            }
        }
        r["win"] = json!([lo, hi]);
        r["curve"] = json!({"vsol": vsol, "vtok": vtok});
        r["leaders"] = n.into();
        self.lc1.arm_q.push_back((hi, c.mint));
        self.lc1.arms.insert(c.mint, arm);
        self.rec(r);
    }
    /// the sender window of an armed mint: catch = LC1's own id space (not armed, its own book); probe / live = a live window on the PF1
    /// machinery. The sender's registry is set BEFORE the window is pushed (it must never be seen without it)
    fn lc1_window(&mut self, arm: &Arm, launch: Launch, mode: Mode) -> u64 {
        let k = self.lc1.k.clone();
        let d = Dyn { vsol: arm.vsol, vtok: arm.vtok, fr: arm.fr, hold: arm.hold, atas: None, own: [0u8; 32] };
        let now = arbx::fast::mono_ns();
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        let id = if mode == Mode::Catch {
            self.lc1.cn += 1;
            let id = L1C0 + self.lc1.cn;
            self.launches.insert(arm.mint, launch.clone());
            self.sh.lc1.put(id, L1W { catch: true, lo: arm.lo, hi: arm.hi, seq: arm.seq }, d);
            self.sh.wins.lock().unwrap().push(SWin { id, mint: arm.mint, launch, st_ns: now, stop_ns: u64::MAX, en_slot: arm.hi, vsol: arm.vsol, vtok: arm.vtok, fr: arm.fr, pos: (arm.c, 0, 0),
                pace: pl::Pace::new(now, k.k as u64, slot_ns), n: 0, done: false, spend: k.size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None,
                rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None });
            self.lc1.cw.insert(id, arm.mint);
            id
        } else {
            let id = self.pf1_arm_lc1(arm.mint, L1W { catch: false, lo: arm.lo, hi: arm.hi, seq: arm.seq }, d, arm.vsol, arm.vtok, arm.fr, (arm.c, 0, 0), launch, k.size, k.exit, k.k);
            self.lc1.lw.insert(id, arm.mint);
            id
        };
        // dip82c: the window's payer = the LC1 wallet when set (its token account is the one the guard checks), else the run's
        let user = self.lc1w_arm(id, arm.mint);
        let job = AtaJob { id, mint: arm.mint, leaders: self.lc1.leaders.clone(), user };
        match self.lc1.ata_tx.as_ref() { Some(tx) => { let _ = tx.send(job); } None => ata_job(&self.sh.lc1, &job) }
        id
    }
    /// ONE EXECUTED TRADE while LC1 is on: an armed mint's curve / tape / leader balances (and its sender window's copy); a listed
    /// leader's buy = an event; the copied leader's sell on an open LC1 position
    pub(super) fn lc1_trade(&mut self, t: &pl::Trade) {
        let li = self.lc1.lead_ix.get(&t.user).copied();
        let cur = self.sh.cur_slot();
        let (min, mode) = (self.lc1.k.leader_min, self.lc1.mode);
        let Some(arm) = self.lc1.arms.get_mut(&t.mint) else {
            // a listed leader's buy on a mint LC1 did not arm
            if li.is_some() && t.buy && t.sol >= min {
                self.lc1.evs.push_back(Ev { mint: t.mint, leader: t.user, slot: t.s, idx: t.i, sol: t.sol, vsol: t.vsol, vtok: t.vtok, fr: arbx::presend::fee_rate(t.fbps, t.cbps), armed: false, held: false, mode, wid: None,
                    no_send: None, lag: cur as i64 - t.s as i64, carry: 0, t_rx: t.t_rx, at: Instant::now() });
            }
            return;
        };
        arm.vsol = t.vsol; arm.vtok = t.vtok; arm.fr = arbx::presend::fee_rate(t.fbps, t.cbps);
        if arm.tape.len() >= TAPE_MAX { arm.tape.pop_front(); }
        arm.tape.push_back((t.s, t.i));
        match arm.ends.back_mut() { Some(e) if e.0 == t.s => { e.1 = t.vsol; e.2 = t.vtok; } _ => { if arm.ends.len() >= 256 { arm.ends.pop_front(); } arm.ends.push_back((t.s, t.vsol, t.vtok)); } }
        let wid = arm.wid;
        let mut ev: Option<Ev> = None;
        let mut sold_by: Option<Pk> = None;
        if let Some(li) = li.filter(|i| *i < arm.bal.len()) {
            let before = arm.bal[li];
            if t.buy { arm.bal[li] = before.saturating_add(t.tok); } else { arm.bal[li] = before.saturating_sub(t.tok); sold_by = Some(t.user); }
            let hold0 = arm.hold;
            if arm.bal[li] > 0 { arm.hold |= 1u64 << li; } else { arm.hold &= !(1u64 << li); }
            if t.buy && t.sol >= min {
                let inw = t.s >= arm.lo && t.s <= arm.hi;
                arm.buys.push((t.s, t.i, t.user));
                ev = Some(Ev { mint: t.mint, leader: t.user, slot: t.s, idx: t.i, sol: t.sol, vsol: t.vsol, vtok: t.vtok, fr: arm.fr, armed: inw, held: before > 0, mode, wid, no_send: arm.no_send,
                    lag: cur as i64 - t.s as i64, carry: (arm.bal.len() - hold0.count_ones() as usize).min(c1::MAX_LEADERS), t_rx: t.t_rx, at: Instant::now() });
            }
            if let Some(w) = wid { if arm.hold != hold0 { self.sh.lc1.set_hold(w, arm.hold); } }
        }
        if let Some(w) = wid { self.sh.lc1.set_curve(w, t.vsol, t.vtok, arbx::presend::fee_rate(t.fbps, t.cbps)); }
        if let Some(e) = ev { self.lc1.evs.push_back(e); }
        if let Some(who) = sold_by { if !self.lc1.pos.is_empty() { self.lc1_leader_sold(t, who); } }
    }
    /// a listed leader SOLD a mint we hold through LC1, before our timer: the copied leader (the one our fill followed; a fill with no
    /// leader buy seen: any listed leader) -> lc1_leader_exit log = what it would have done / live = sell at once
    fn lc1_leader_sold(&mut self, t: &pl::Trade, who: Pk) {
        let lx = self.lc1.k.leader_exit;
        if lx == Lx::Off { return; }
        let Some((w, leader)) = self.lc1.pos.values().find(|p| p.mint == t.mint && !p.done && p.leader_exit.is_none()).map(|p| (p.w, p.leader)) else { return };
        if leader.is_some_and(|l| l != who) { return; }
        // only while the position is open and its exit has not begun
        if !self.pos.get(&t.mint).is_some_and(|p| p.w == w && p.exit.is_none()) { return; }
        let tokens = self.lc1.pos.get(&w).map_or(0, |p| p.tokens);
        let value = (arbx::dip::sell_sol_out(t.vsol, t.vtok, tokens) as f64 * (1.0 - arbx::presend::fee_rate(t.fbps, t.cbps))) as u64;
        let live = lx == Lx::Live;
        if let Some(p) = self.lc1.pos.get_mut(&w) { p.leader_exit = Some(if live { "live" } else { "log" }); }
        if live { self.lc1.n.lx_live += 1; } else { self.lc1.n.lx_log += 1; }
        self.rec(json!({"ev": "lc1_leader_exit", "mode": lx.s(), "mint": b58(&t.mint), "w": w, "leader": b58(&who), "slot": t.s, "index": t.i, "leader_sol": t.sol, "vsol": t.vsol, "value_now": value,
            "did": if live { "sell" } else { "would_sell" }, "t": arbx::feeds::clock::now_ns()}));
        if live { let slot = self.sh.cur_slot(); self.exit(&t.mint, "lc1_leader_exit", slot, f64::NAN, arbx::feeds::clock::now_ns()); }
    }
    /// the executed feed entered a new slot: the catch windows past their last slot end, old arms leave
    fn lc1_clock(&mut self) {
        let s = self.lc1.exec;
        let cur = self.sh.cur_slot();
        let gone: Vec<u64> = self.lc1.cw.iter().filter(|(_, m)| self.lc1.arms.get(*m).is_none_or(|a| a.hi < cur.min(s))).map(|(id, _)| *id).collect();
        for id in gone { self.lc1_catch_end(id, "expired"); }
        self.lc1_settle(false);
        // an arm leaves once its window and its events' settling are over
        let keep = SETTLE_SLOTS + self.lc1.k.exit + 8;
        while self.lc1.arm_q.front().is_some_and(|(hi, _)| hi + keep < s) {
            let Some((_, m)) = self.lc1.arm_q.pop_front() else { break };
            if self.lc1.arms.get(&m).is_some_and(|a| a.wid.is_none_or(|w| !self.lc1.cw.contains_key(&w) && !self.wins.get(&w).is_some_and(|x| x.disarmed.is_none()))) { self.lc1.arms.remove(&m); }
        }
    }
    /// the events whose slot is settled: judged, counted, recorded lc1_event
    fn lc1_settle(&mut self, all: bool) {
        loop {
            let need = SETTLE_SLOTS.max(self.lc1.k.exit + 1);
            let Some(e) = self.lc1.evs.front() else { return };
            if !(all || self.lc1.exec >= e.slot + need || e.at.elapsed() >= SETTLE_WALL) { return; }
            let Some(e) = self.lc1.evs.pop_front() else { return };
            let exit = self.lc1.k.exit;
            let size = self.lc1.k.size;
            let arm = self.lc1.arms.get(&e.mint);
            let sending = e.mode.sends() && e.wid.is_some();
            let lands: Vec<(u32, [u8; 64], String, String)> = arm.map_or(Vec::new(), |a| a.lands.iter().filter(|l| l.0 == e.slot).map(|l| (l.1, l.2, l.3.clone(), l.4.clone())).collect());
            let sent = arm.and_then(|a| a.sent.get(&e.slot).copied()).unwrap_or(0);
            let why = e.wid.and_then(|w| self.sh.lc1.why_of(w, e.slot)).or(if e.mode.sends() { e.no_send } else { None });
            let held = e.held || (e.mode.buys() && self.lc1.bought.contains(&e.mint) && !lands.iter().any(|l| l.3 == "ok"));
            let (caught, miss, first) = c1::judge(&c1::EvIn { armed: e.armed, held, sending, why, sent, catch: e.mode == Mode::Catch, lands: lands.iter().map(|l| (l.0, l.3.clone())).collect(), leader_idx: e.idx });
            // (log mode sends nothing: no miss reason of its own; the paper value says what a seat behind the leader was worth)
            let miss = if e.armed && !held && !e.mode.sends() { None } else { miss };
            let behind = first.and_then(|i| arm.map(|a| c1::trades_behind(&a.tape, e.slot, e.idx, lands[i].0)));
            let paper = arm.filter(|_| e.armed && !e.held).and_then(|a| a.ends.iter().rev().find(|x| x.0 <= e.slot + exit).filter(|x| x.0 >= e.slot).map(|x| c1::paper((e.vsol, e.vtok), (x.1, x.2), size, e.fr)));
            let n = &mut self.lc1.n;
            n.events += 1;
            if e.armed && !held && sending {
                n.ev_armed += 1;
                if e.mode.buys() { n.b_armed += 1; }
                if caught { n.ev_caught += 1; if e.mode.buys() { n.b_caught += 1; } if let Some(b) = behind { n.hist[c1::hist_i(b)] += 1; } }
            }
            if let Some(m) = miss { *n.miss.entry(m).or_default() += 1; }
            if let Some(p) = paper { n.paper += p; n.paper_n += 1; }
            let (ea, ec) = (n.ev_armed, n.ev_caught);
            self.rec(json!({"ev": "lc1_event", "mint": b58(&e.mint), "leader": b58(&e.leader), "slot": e.slot, "index": e.idx, "sol": sol(e.sol), "vsol": sol(e.vsol), "armed": e.armed, "mode": e.mode.s(), "w": e.wid,
                "tries_in_slot": sent, "tries_landed": lands.len(), "tries_before": lands.iter().filter(|l| l.0 < e.idx).count(), "tries_after": lands.iter().filter(|l| l.0 > e.idx).count(), "first_try_after": first.map(|i| json!({"sig": sig58(&lands[i].1), "index": lands[i].0, "lane": lands[i].2, "res": lands[i].3})),
                "trades_behind": behind, "miss_reason": miss, "caught": caught, "filled": lands.iter().any(|l| l.3 == "ok" && l.0 > e.idx), "held": held, "lag_slots": e.lag, "would_carry": e.carry,
                "paper": paper.map(|p| json!({"seat": 0, "size": sol(size), "exit_slots": exit, "value": p as f64 / 1e9})), "catch": {"n": ea, "caught": ec}, "t_rx": e.t_rx, "t": arbx::feeds::clock::now_ns()}));
            if e.mode.buys() { self.lc1_stop_check(); }
        }
    }

    // ------------------------------------------------------------------------------------------------ the tries
    /// one try's end: the counts and its record lc1_try (`land` = the slot and block index it landed at; None: never seen)
    #[allow(clippy::too_many_arguments)]
    fn lc1_try_done(&mut self, att: &Att, catch: bool, res: &str, err: &str, fee: u64, land: Option<(u64, Option<u64>)>) {
        let side = self.sh.lc1.side_take(&att.sig);
        let n = &mut self.lc1.n;
        let lane = n.lanes.entry(att.path.clone()).or_default();
        // (the try's TARGET slot is its last valid slot = att.deadline; att.slot = the slot it was sent in)
        match land { Some((s, _)) => { lane[1] += 1; let w = c1::landing(att.deadline, s); lane[3 + w] += 1; if n.last_on.len() >= c1::ON_TARGET_N { n.last_on.pop_front(); } n.last_on.push_back(w == 0); } None => lane[2] += 1 }
        let (cnt, landed, unseen) = if catch { (&mut n.c_res, &mut n.c_landed, &mut n.c_unseen) } else { (&mut n.l_res, &mut n.l_landed, &mut n.l_unseen) };
        *cnt.entry(res.to_string()).or_default() += 1;
        if land.is_some() { *landed += 1; } else { *unseen += 1; }
        if let (Some((s, Some(i))), Some(a)) = (land, self.lc1.arms.get_mut(&att.mint)) { if a.lands.len() < 4_096 { a.lands.push((s, i as u32, att.sig, att.path.clone(), res.to_string())); } }
        // THE WATCHDOG (WF1's): acked tries in a row the engine never saw
        let acked = pl::ack_of(att.tag).is_some_and(|a| (200..300).contains(&a.0));
        if land.is_some() { self.lc1.unseen_run = 0; } else if acked { self.lc1.unseen_run += 1; }
        let r = json!({"ev": "lc1_try", "catch": catch, "w": att.w, "sig": sig58(&att.sig), "mint": b58(&att.mint), "lane": att.path, "leader_client": att.client, "target_slot": att.deadline,
            "send_slot": att.slot, "send_off_ms": side.map(|s| s.off_us as f64 / 1e3), "land_slot": land.map(|l| l.0), "index": land.and_then(|l| l.1), "on_target": land.map(|l| l.0 == att.deadline), "res": res, "err": if err.is_empty() { serde_json::Value::Null } else { err.into() }, "fee": fee,
            "cu_price": side.map(|s| s.cu_price), "n_leaders": side.map(|s| s.n_leaders), "tip": att.tip, "t": arbx::feeds::clock::now_ns()});
        // dip82c: the paying wallet (only with LC1's own wallet)
        let mut r = r;
        if let Some(u) = self.l1w.user.filter(|_| self.lc1w_win(att.w)) { r["wallet"] = b58(&u).into(); }
        self.rec(r);
    }
    /// drain_atts: a catch try (its own book: none of the real tries' counts, quiet slots, last deadlines, accounting)
    pub(super) fn lc1_catch_reg(&mut self, a: &Att) {
        self.lc1.n.c_tries += 1;
        self.lc1.n.lanes.entry(a.path.clone()).or_default()[0] += 1;
        if let Some(arm) = self.lc1.arms.get_mut(&a.mint) { *arm.sent.entry(a.deadline).or_default() += 1; }
        self.lc1.corder.push_back((a.deadline, a.sig, Instant::now()));
        self.lc1.catts.insert(a.sig, (a.clone(), false));
    }
    /// on_arrival: our failed tx = a catch try's landing (its own book; true: handled, nothing else sees it)
    pub(super) fn lc1_catch_arrival(&mut self, a: &arbx::feeds::Arrival) -> bool {
        let Some((att, done)) = self.lc1.catts.get_mut(&a.tx.sig) else { return false };
        if *done { return true; }
        *done = true;
        let att = att.clone();
        let of = arbx::feeds::own_fail_take(&a.tx.sig);
        let (idx, fee, err) = match &of { Some(f) => (Some(f.index), f.fee, f.err.clone()), None => (None, fail_fee(self.lc1.k.cu_limit, self.lc1.k.cu_price), "?".to_string()) };
        let res = if of.is_some() { wl::classify(&err, &att.roles) } else { "failed_unknown" };
        self.lc1.n.c_fee += fee;
        // a catch try that failed at the guard as planned, SEEN by the engine: its lane may carry probe / live tries
        if res == "g1_no_holder" { self.sh.lc1.seen_note(&att.path); }
        self.lc1_try_done(&att, true, res, &err, fee, Some((a.slot, idx)));
        self.lc1_stop_check();
        true
    }
    /// our buy with a catch try's signature: impossible (T = u64::MAX, min tokens out = u64::MAX). Never booked as a fill; LC1 stops,
    /// loud; the tokens are sold as an orphan
    pub(super) fn lc1_impossible_fill(&mut self, t: &pl::Trade) -> bool {
        let Some((att, done)) = self.lc1.catts.get_mut(&t.sig) else { return false };
        let w = att.w;
        *done = true;
        self.lc1.n.impossible += 1;
        self.rec(json!({"ev": "lc1_catch_filled", "w": w, "mint": b58(&t.mint), "sig": sig58(&t.sig), "tokens": t.tok, "sol": t.sol, "slot": t.s, "t": t.t_rx}));
        self.line(format!("  LC1 CATCH TRY FILLED?! w{w} {} {} tokens: IMPOSSIBLE (T = u64::MAX, min tokens out = u64::MAX): LC1 stops; sold as an orphan [STOP]", b58(&t.mint), t.tok));
        self.lc1_stop_now("catch_filled", format!("a catch try bought {} tokens of {}", t.tok, b58(&t.mint)));
        self.orphan(t.mint, t.tok, t.s, w, "lc1_catch");
        true
    }
    /// a catch window ends: it leaves the sender first, then the registry; its tries in flight resolve from the book
    fn lc1_catch_end(&mut self, id: u64, why: &'static str) {
        let Some(mint) = self.lc1.cw.remove(&id) else { return };
        { let mut g = self.sh.wins.lock().unwrap(); g.retain(|x| x.id != id); }
        self.sh.lc1.del(id);
        *self.lc1.n.win_ends.entry(why).or_default() += 1;
        if why == "superseded" { self.lc1.n.superseded += 1; }
        let sent = self.lc1.arms.get_mut(&mint).map(|a| { if a.wid == Some(id) { a.wid = None; a.no_send = Some(why); } a.sent.values().sum::<u32>() });
        if why != "expired" { self.rec(json!({"ev": "lc1_window_end", "catch": true, "w": id, "mint": b58(&mint), "why": why, "sent": sent, "slot": self.sh.cur_slot(), "t": arbx::feeds::clock::now_ns()})); }
    }
    /// every LC1 sender window ends (the mode moved, a stop, the run's pause / kill switch)
    pub(super) fn lc1_end_windows(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.lc1.cw.keys().copied().collect();
        for id in ids { self.lc1_catch_end(id, why); }
        let ids: Vec<u64> = self.lc1.lw.keys().copied().filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).collect();
        for id in ids { self.disarm(id, why); }
    }
    /// a T2 / RA / PD7 / HM1 / DEVX arm or an MC2 (E5) arm takes the token: LC1's window on it ends "superseded" (they win)
    pub(super) fn lc1_take_over(&mut self, mint: &Pk) {
        if self.lc1.cw.is_empty() && self.lc1.lw.is_empty() { return; }
        let Some(w) = self.lc1.arms.get(mint).and_then(|a| a.wid) else { return };
        if self.lc1.cw.contains_key(&w) { self.lc1_catch_end(w, "superseded"); }
        else if self.armed.get(mint) == Some(&w) { self.lc1.n.superseded += 1; self.disarm(w, "superseded"); }
    }
    /// pf1_end (disarm): a live LC1 window ended
    pub(super) fn lc1_end(&mut self, id: u64, why: &'static str, land: serde_json::Value) {
        self.sh.lc1.del(id);
        let Some(mint) = self.lc1.lw.get(&id).copied() else { return };
        *self.lc1.n.win_ends.entry(why).or_default() += 1;
        if let Some(a) = self.lc1.arms.get_mut(&mint) { if a.wid == Some(id) && why != "fill" { a.no_send = Some(why); } }
        // the story of a window without a position leaves with it
        if !self.lc1.pos.contains_key(&id) && !self.pos.values().any(|p| p.w == id) && why != "fill" { self.lc1.lw.remove(&id); }
        self.rec(json!({"ev": "lc1_window_end", "catch": false, "w": id, "mint": b58(&mint), "why": why, "land": land, "slot": self.sh.cur_slot(), "t": arbx::feeds::clock::now_ns()}));
    }
    /// pf1_att (drain_atts): a registered live try
    pub(super) fn lc1_att(&mut self, a: &Att) {
        self.lc1.n.l_tries += 1;
        self.lc1.n.lanes.entry(a.path.clone()).or_default()[0] += 1;
        if let Some(arm) = self.lc1.arms.get_mut(&a.mint) { *arm.sent.entry(a.deadline).or_default() += 1; }
    }
    /// pf1_resolved: a live try never seen by its deadline (a failed one: lc1_failed; a fill: lc1_fill)
    pub(super) fn lc1_resolved(&mut self, att: &Att, res: &str) {
        if res != "unseen" { return; }
        self.lc1_try_done(att, false, "unseen", "", 0, None);
        self.lc1_stop_check();
    }
    /// on_arrival: a landed FAILED live try: LC1's own fee budget (never the run's 24 h fee budget), its record
    pub(super) fn lc1_failed(&mut self, att: &Att, res: &str, err: &str, fee: u64, slot: u64, idx: Option<u64>) {
        self.lc1.n.l_fee += fee;
        self.lc1_try_done(att, false, res, err, fee, Some((slot, idx)));
        self.lc1_stop_check();
    }
    /// tick: a live try's landing record says its kind
    pub(super) fn lc1_land(&self, r: &mut serde_json::Value, l: &Land) { if self.lc1_w(l.att.w) { r["kind"] = "lc1".into(); } }
    /// pf1_fill (fill_inner): a live try FILLED: the position's story, lc1_fill, one buy per mint per run
    pub(super) fn lc1_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64) -> Option<serde_json::Value> {
        let mint = t.mint;
        self.lc1.n.fills += 1;
        self.lc1.bought.insert(mint);
        // the leader this fill followed: the last listed leader's buy before it in its slot
        let (leader, behind) = self.lc1.arms.get(&mint).map_or((None, None), |a| {
            let lb = a.buys.iter().filter(|b| b.0 == t.s && b.1 < t.i).max_by_key(|b| b.1);
            (lb.map(|b| b.2), lb.map(|b| c1::trades_behind(&a.tape, t.s, b.1, t.i)))
        });
        if let Some(b) = behind { self.lc1.n.behind.push(b); }
        self.lc1_try_done(att, false, "ok", "", fee, Some((t.s, Some(t.i as u64))));
        self.lc1.pos.insert(att.w, PosX { w: att.w, mint, sig: att.sig, slot: t.s, idx: t.i, size: t.sol, tokens: t.tok, behind, leader, leader_exit: None, sell: None, closed: None, done: false });
        let j = json!({"name": c1::NAME, "slot": t.s, "idx": t.i, "send_slot": att.slot, "size": att.x46.spend, "tokens": t.tok, "sol_in": t.sol, "trades_behind": behind, "leader": leader.map(|l| b58(&l)),
            "lim": att.lim, "min_out": att.min_out, "fee": fee, "tip": att.tip, "path": att.path});
        let r = json!({"ev": "lc1_fill", "w": att.w, "mint": b58(&mint), "sig": sig58(&att.sig), "slot": t.s, "index": t.i, "size": sol(t.sol), "tokens": t.tok, "trades_behind": behind,
            "leader": leader.map(|l| b58(&l)), "lane": att.path, "fee": fee, "tip": att.tip, "t": arbx::feeds::clock::now_ns()});
        // dip82c: the paying wallet (only with LC1's own wallet)
        let mut r = r;
        if let Some(u) = self.l1w.user.filter(|_| self.lc1w_win(att.w)) { r["wallet"] = b58(&u).into(); }
        self.rec(r);
        Some(j)
    }
    pub(super) fn lc1_fill_budget(&mut self) { self.lc1_stop_check(); }
    pub(super) fn lc1_pos_sync(&mut self) {
        let n = self.pos.values().filter(|p| self.lc1_w(p.w)).count() as u64;
        self.sh.lc1.open_pos.store(n, Ordering::Relaxed);
    }
    pub(super) fn lc1_exit_note(&mut self, w: u64, why: &'static str) { if self.lc1_w(w) { *self.lc1.n.exits.entry(why).or_default() += 1; } }
    /// close_pos: an LC1 position is done (its sell's landing kept for lc1_exit, written when its realized result is in)
    pub(super) fn lc1_close_pos(&mut self, p: &PPos, sold: bool) {
        self.lc1.n.closed += 1;
        if !sold { self.lc1.n.unsold += 1; }
        if let Some(x) = self.lc1.pos.get_mut(&p.w) {
            x.sell = p.sell_lands.last().map(|l| (l.0, p.sells.last().map(|s| s.0.clone()).unwrap_or_default()));
            x.closed = Some(Instant::now());
        }
    }
    fn lc1_exit_rec(&mut self, w: u64, realized: Option<i64>) {
        let Some(x) = self.lc1.pos.get_mut(&w) else { return };
        if x.done { return; }
        x.done = true;
        let x = x.clone();
        let r = json!({"ev": "lc1_exit", "w": w, "mint": b58(&x.mint), "sig": sig58(&x.sig), "slot": x.slot, "index": x.idx, "size": sol(x.size), "tokens": x.tokens, "trades_behind": x.behind,
            "sell_slot": x.sell.as_ref().map(|s| s.0), "sell_sig": x.sell.as_ref().map(|s| s.1.clone()), "realized": realized.map(|r| r as f64 / 1e9), "leader_exit": x.leader_exit,
            "leader": x.leader.map(|l| b58(&l)), "t": arbx::feeds::clock::now_ns()});
        // dip82c: the paying wallet (only with LC1's own wallet)
        let mut r = r;
        if let Some(u) = self.l1w.user.filter(|_| self.lc1w_win(w)) { r["wallet"] = b58(&u).into(); }
        self.rec(r);
    }

    // ------------------------------------------------------------------------------------------------ the stops
    /// THE AUTO-STOPS (after a try's landing, a fill, a realized result, an event, every tick): the mode's budget or stage stop, the
    /// watchdog -> back to LOG by itself, held; lc1_stop + the ledger-mode record + a line + an alert
    pub(super) fn lc1_stop_check(&mut self) {
        if !self.lc1.mode.sends() { return; }
        let hit = if self.lc1.unseen_run >= UNSEEN_RUN_MAX { Some(("tries_unseen", format!("{} acked LC1 tries in a row were never seen landing or failing: the engine may be blind to its own tries", self.lc1.unseen_run))) }
            else { c1::stop_why(self.lc1.mode, &self.lc1.stop_in(), &self.lc1.k) };
        if let Some((why, what)) = hit { self.lc1_stop_now(why, what); }
    }
    pub(super) fn lc1_stop_now(&mut self, why: &'static str, what: String) {
        let from = self.lc1.mode;
        if !from.sends() { return; }
        self.lc1.unseen_run = 0;
        self.lc1.trips += 1;
        self.lc1.m.latch(why);
        self.lc1.stop = Some((why, what.clone()));
        let n = &self.lc1.n;
        self.rec(json!({"ev": "lc1_stop", "why": why, "what": what, "mode_was": from.s(), "fills": n.fills, "realized": n.realized, "fees_catch": n.c_fee, "fees_failed": n.l_fee, "events": n.ev_armed, "caught": n.ev_caught,
            "limits": self.lc1.k.json(), "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  LC1 STOPPED ITSELF ({why}: {what}): lc1 {} -> log (an open LC1 position finishes its exit). To continue: read the stop, raise its key if it is a budget, write \"lc1\": \"log\", then \"{}\" [STOP]", from.s(), from.s()));
        self.lc1_set_mode(Mode::Log, from, "stop", Some(why));
        self.alert(arbx::alerts::Level::Warning, "dip_lc1_stop", why, "⏸️", "LC1 back to LOG: it stopped itself", arbx::alerts::format::Body::new().kv("stop", why.to_string()).kv("what", what).kv("mode", from.s().to_string()));
    }

    // ------------------------------------------------------------------------------------------------ tick / state / run end
    pub(super) fn lc1_tick(&mut self, slot_now: u64) {
        self.lc1_ctl_check(false);
        // dip82c: LC1's own wallet: its balance, its minimum, its nonce file (nothing without --lc1-wallet)
        if self.l1w.user.is_some() { self.lc1w_tick(); }
        if !self.lc1.used { return; }
        if self.lc1.on { self.lc1_lists_check(false); }
        // the run's stop / profit lock / breaker pause / pause window: no LC1 try while they hold
        if (!self.lc1.cw.is_empty() || !self.lc1.lw.is_empty()) && self.lc1.mode.sends() {
            let why = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") } else if breaker_paused(&self.sh) { Some("breaker") } else if self.paused47_peek() { Some("pause_window") } else { None };
            if let Some(w) = why { self.lc1_end_windows(w); }
        }
        // the catch tries never seen by their last valid slot + 3 (or 6 s on the wall clock)
        while let Some(&(dl, sig, at)) = self.lc1.corder.front() {
            if !(slot_now > dl + 3 || at.elapsed() > Duration::from_secs(6)) { break; }
            self.lc1.corder.pop_front();
            let Some((att, done)) = self.lc1.catts.remove(&sig) else { continue };
            if !done { self.lc1_try_done(&att, true, "unseen", "", 0, None); }
        }
        // realized results
        let mut rz: Vec<(u64, i64)> = Vec::new();
        while let Ok(x) = self.lc1.rz_rx.try_recv() { rz.push(x); }
        for (w, pnl) in rz {
            self.lc1.n.realized += pnl; self.lc1.n.rz_n += 1;
            if pnl > 0 { self.lc1.n.wins += 1; }
            self.lc1_exit_rec(w, Some(pnl));
        }
        // a closed position whose realized result never came: its exit record without it
        let late: Vec<u64> = self.lc1.pos.values().filter(|p| !p.done && p.closed.is_some_and(|t| t.elapsed() >= Duration::from_secs(120))).map(|p| p.w).collect();
        for w in late { self.lc1_exit_rec(w, None); }
        if self.lc1.pos.len() > 256 { self.lc1.pos.retain(|_, p| !p.done); }
        self.lc1_settle(false);
        if !self.lc1.lw.is_empty() { self.lc1_pos_sync(); let open: FxHashSet<u64> = self.pos.values().map(|p| p.w).collect(); let wins = &self.wins; self.lc1.lw.retain(|id, _| open.contains(id) || wins.get(id).is_some_and(|w| w.disarmed.is_none())); }
        self.lc1_stop_check();
        // THE ON-TARGET WARNING: under 60% of the last 500 landed tries landed in their target slot (said at most once a minute)
        if self.lc1.mode.sends() && self.lc1.last_warn.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            if let Some(s) = c1::on_target_warn(&self.lc1.n.last_on) {
                self.lc1.last_warn = Some(Instant::now());
                self.lc1.n.warns += 1;
                let lanes: serde_json::Value = serde_json::Value::Object(self.lc1.n.lanes.iter().map(|(k, v)| (k.clone(), json!({"landed": v[1], "on_target": v[3], "early": v[4], "late": v[5]}))).collect());
                self.rec(json!({"ev": "lc1_warn", "what": "on_target", "share": s, "min": c1::ON_TARGET_MIN, "n": c1::ON_TARGET_N, "lead_ms": self.lc1.k.lead_ms, "lanes": lanes, "t": arbx::feeds::clock::now_ns()}));
                self.line(format!("  LC1 WARNING: only {:.0}% of the last {} landed tries landed in their TARGET slot (< {:.0}%): the lead (lc1_lead_ms {}) does not fit the lanes now [WARNING]", s * 100.0, c1::ON_TARGET_N, c1::ON_TARGET_MIN * 100.0, self.lc1.k.lead_ms));
            }
        }
        // the rate guard's drops: journaled at most once a second
        let drops = self.sh.lc1.drops_total();
        if drops > self.lc1.n.drops_said && self.lc1.last_drop.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            let by = lk(&self.sh.lc1.drops).clone();
            self.rec(json!({"ev": "lc1_rate_drop", "n": drops - self.lc1.n.drops_said, "total": drops, "by": by, "cap_per_s": self.lc1.k.tps, "t": arbx::feeds::clock::now_ns()}));
            self.lc1.n.drops_said = drops;
            self.lc1.last_drop = Some(Instant::now());
        }
        if self.lc1.on && self.lc1.last_state.is_none_or(|t| t.elapsed() >= STATE_EVERY) { self.lc1.last_state = Some(Instant::now()); let j = self.lc1_state_json(); self.rec(j); }
    }
    /// lc1_state (every 60 s; run_end's counts)
    pub(super) fn lc1_state_json(&self) -> serde_json::Value {
        let (l, n, k) = (&self.lc1, &self.lc1.n, &self.lc1.k);
        let (cs, bs) = l.secs();
        let left = |cap: u64, used: u64| sol(cap.saturating_sub(used));
        let mut j = json!({"ev": "lc1_state", "mode": l.mode.s(), "held": l.m.held, "stop": l.stop.as_ref().map(|s| json!({"why": s.0, "what": s.1})), "armed": l.arms.values().filter(|a| a.hi >= l.exec).count(),
            "creates": n.creates, "arms": n.armed, "not_armed": n.not_armed, "no_window": n.no_send, "window_ends": n.win_ends,
            "tries": n.c_tries + n.l_tries, "landed": n.c_landed + n.l_landed, "unseen": n.c_unseen + n.l_unseen, "t": arbx::feeds::clock::now_ns()});
        j["windows"] = json!({"catch": l.cw.len(), "live": l.lw.len()});
        j["catch_tries"] = json!({"sent": n.c_tries, "landed": n.c_landed, "unseen": n.c_unseen, "fees": sol(n.c_fee), "results": n.c_res, "dry": self.sh.lc1.cdry.load(Ordering::Relaxed)});
        j["live_tries"] = json!({"sent": n.l_tries, "landed": n.l_landed, "unseen": n.l_unseen, "fees_failed": sol(n.l_fee), "results": n.l_res, "dry": self.sh.lc1.dry.load(Ordering::Relaxed)});
        let share = |a: u64, b: u64| (b > 0).then(|| (a as f64 / b as f64 * 1e4).round() / 1e4);
        j["lanes"] = serde_json::Value::Object(n.lanes.iter().map(|(k, v)| (k.clone(), json!({"sent": v[0], "landed": v[1], "unseen": v[2], "on_target": v[3], "early": v[4], "late": v[5],
            "on_target_share": share(v[3], v[1]), "early_share": share(v[4], v[1]), "late_share": share(v[5], v[1])}))).collect());
        let tot = n.lanes.values().fold([0u64; 4], |mut a, v| { a[0] += v[1]; a[1] += v[3]; a[2] += v[4]; a[3] += v[5]; a });
        let last = n.last_on.iter().filter(|x| **x).count();
        j["on_target"] = json!({"landed": tot[0], "on_target": tot[1], "early": tot[2], "late": tot[3], "share": share(tot[1], tot[0]), "last_n": n.last_on.len(), "last_share": share(last as u64, n.last_on.len() as u64),
            "warn": c1::on_target_warn(&n.last_on).map(|s| format!("on-target share {:.0}% < {:.0}% over the last {} landed tries", s * 100.0, c1::ON_TARGET_MIN * 100.0, c1::ON_TARGET_N)), "warns": n.warns});
        j["lanes_seen"] = json!(self.sh.lc1.seen_lanes());
        j["not_sent"] = json!(lk(&self.sh.lc1.skips).clone());
        j["rate_drops"] = json!(lk(&self.sh.lc1.drops).clone());
        j["events"] = n.events.into(); j["events_armed"] = n.ev_armed.into(); j["caught"] = n.ev_caught.into(); j["catch_rate"] = json!(l.catch_rate());
        j["miss"] = json!(n.miss); j["behind_hist"] = json!(n.hist);
        j["paper"] = json!({"n": n.paper_n, "sum": n.paper as f64 / 1e9});
        j["fills"] = n.fills.into(); j["wins"] = n.wins.into(); j["realized"] = json!(n.realized as f64 / 1e9); j["realized_n"] = n.rz_n.into(); j["behind_median"] = json!(c1::median(&n.behind));
        j["exits"] = json!(n.exits); j["closed"] = n.closed.into(); j["unsold"] = n.unsold.into(); j["fees"] = json!(sol(n.c_fee + n.l_fee));
        j["leader_exit"] = json!({"mode": k.leader_exit.s(), "log": n.lx_log, "live": n.lx_live});
        j["superseded"] = n.superseded.into(); j["impossible_fills"] = n.impossible.into();
        j["budgets_left"] = json!({"catch_fee": left(k.catch_fee, n.c_fee), "catch_hours": (k.catch_hours - cs / 3600.0).max(0.0), "fills": k.max_fills.saturating_sub(n.fills),
            "loss": sol(k.loss_cap) + (n.realized.min(0) as f64 / 1e9), "fail_fee": left(k.fail_fee, n.l_fee), "hours": (k.max_hours - bs / 3600.0).max(0.0)});
        j["hours"] = json!({"catch": cs / 3600.0, "buy": bs / 3600.0});
        j["open"] = self.sh.lc1.open_pos.load(Ordering::Relaxed).into(); j["hosts"] = l.hosts.len().into(); j["leaders"] = l.leaders.len().into(); j["trips"] = l.trips.into();
        j["keys"] = l.state();
        // dip82c: LC1's own wallet (only with --lc1-wallet)
        if let Some(w) = self.lc1w_json() { j["wallet"] = w; }
        j
    }
    /// the 60 s status line's part ("" until LC1 was on once)
    pub(super) fn lc1_status(&self) -> String {
        if !self.lc1.used { return String::new(); }
        let (l, n) = (&self.lc1, &self.lc1.n);
        format!(" | LC1 {}{}: armed {} of {} creates (now {}) | tries {} landed {} unseen {} drops {} | events {} armed {} caught {} ({}) | fills {} realized {:+.4} SOL over {} | fees catch {:.4} failed {:.4} SOL | lanes seen {}{}",
            l.mode.s().to_uppercase(), l.m.held.map(|h| format!(" (held: {h})")).unwrap_or_default(), n.armed, n.creates, l.arms.values().filter(|a| a.hi >= l.exec).count(), n.c_tries + n.l_tries, n.c_landed + n.l_landed,
            n.c_unseen + n.l_unseen, self.sh.lc1.drops_total(), n.events, n.ev_armed, n.ev_caught, l.catch_rate().map_or("n/a".to_string(), |r| format!("{:.0}%", r * 100.0)), n.fills, n.realized as f64 / 1e9, n.rz_n,
            sol(n.c_fee), sol(n.l_fee), { let v = self.sh.lc1.seen_lanes(); if v.is_empty() { "NONE".to_string() } else { v.join("+") } }, l.stop.as_ref().map(|s| format!(" | STOPPED: {}", s.0)).unwrap_or_default())
            + &self.lc1w_status()
    }
    /// run_end's "dip81_lc1" (None until LC1 was on once)
    pub(super) fn lc1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.lc1.used { return None; }
        self.lc1_settle(true);
        let open: Vec<u64> = self.lc1.pos.values().filter(|p| !p.done).map(|p| p.w).collect();
        for w in open { self.lc1_exit_rec(w, None); }
        let mut j = self.lc1_state_json();
        j["ev"] = serde_json::Value::Null;
        j["ctl_changes"] = self.lc1.ctl_changes.into();
        j["ctl_errors"] = self.lc1.ctl_errors.into();
        Some(j)
    }
}

#[cfg(test)]
#[path = "dip81_lc1_tests.rs"]
mod dip81_lc1_tests;
