// =====================================================================================================================
// dip105 / dip107 GBX ("gbx"): a pre-sent try's COPY as a one-transaction bundle through Astralane's Gravity Block Exchange, in slots whose
// leader is on GBX's connected list. Facts: sniper-handoff/dip105/GBX_FACTS.md, dip107/BID.md. The client, the request, the list, the rate
// limit, the caps file and the probe's shape are src/send/gbx.rs.
//
// dip107: **THE RELEASE. "gbx": "live" CAN send.** In the house style of SELLER's release:
//   * live comes from a running log only: a "live" (or "probe") at the run's FIRST read, or after "off", is HELD at log (write log, then live);
//   * live is refused aloud without ALL of "gbx_fee", "gbx_run_fee_cap", "gbx_max_fills" written in the control file (no defaults for money);
//   * the run's counts (fills through GBX, the priority fees they paid, bundles sent, failures, probes) are in <journal>.gbxcaps and a restart
//     of the engine goes on with them; a file that cannot be read or written = no live (written by a thread of its own, as SELLER's: the
//     main loop never waits for a disk; the counts that decide are the ones in memory);
//   * a reached cap = back to log, held, with a record, a line and an alert;
//   * A GBX-PRICED TRANSACTION SEEN FAILED ON CHAIN (it landed outside its bundle and paid its dear fee) = back to log at once, an alert, and NO
//     live for the rest of the run (it is in the caps file);
//   * in a dry run a bundle goes only to an endpoint on this machine.
//
// WHAT A GBX TRY IS: after a normal try of a T2 / RE-ARM / state-arm window went to its lane as always, and only if
//   * the try's slot is on a FRESH connected list (not older than "gbx_max_age_s"; fetched off the hot path) and the list's validator is the
//     leader our own schedule names,
//   * the window had fewer than "gbx_tries" GBX tries in this slot,
//   * a fee is given: the send plan's cell ("gbx_fee", for a slot the plan sends) or the key "gbx_fee"; cut to "gbx_fee_cap"; live: it fits
//     under what is left of "gbx_run_fee_cap" and a fill is left under "gbx_max_fills",
//   * the finished instruction list can succeed in no other way than by a buy (send::gbx::twin_ixs -> jitotip::can_tip),
//   * a GBX lane (an enabled [[send]] entry of kind gbx-bundle = one auth key at one regional endpoint) has room in its second and (live) a
//     valid token: the lane of the leader's own region first, with "gbx_cross" on (the default) any other after it,
// the same instructions are signed once more with the CU price that pays the fee (less a few micro-lamports that depend on the copy's
// slot and its place in it, send::gbx::bump_of, so no two copies of a window are the same bytes) and without any tip, and go out as
// SendBundle{packets: [that transaction], slot: the try's slot, target_accounts: [the coin's curve]}.
// NOTHING OF THE NORMAL TRY MOVES: it is sent before the copy is even looked at. The copy is registered as a try of its window (its own try
// number: the normal try's + 1,000,000 x its place in the slot) BEFORE its bytes leave, so a landing finds it. ONE POSITION: the copy and the
// window's normal tries create the same token account with the create that cannot be repeated: whichever lands first buys, every other one
// fails there (a normal try: its small fee; a copy: its bundle is dropped, nothing).
//
// THE MAIN LOOP WITH A COPY: it is in the tries' own book (`atts`), so a fill through it is a fill like any other: position, the normal
// exit, the run's P&L, kill switch and profit lock, with its real cost (the chain's fee of that transaction, the priority fee in it). On
// top: the fill's record says "path": the lane's name and "gbx" {lane, fee, the run's counts}, GBX's caps count it, and a copy that does
// not show in a block is counted as "dropped" in GBX's own counts: not an unseen try of its window, not in the lanes' and clients'
// tables, no landing record, no fee booked.
// GBX'S OWN BOOK OF COPIES (the review of 26 Dec): every registered copy stays in it HOLD = 300 slots, whatever the tries' sweep did with
// it at its deadline + 3. A landing found there is handled HOWEVER LATE: a copy that lands FAILED 5 or 100 slots after its slot (it can,
// while its blockhash lives) raises the alarm and its fee is booked; a fill the feed shows after the sweep, or that only a status read
// or a token read (an orphan) shows, is counted in the caps.
// THE CAPS COUNT WHAT IS STILL OUT (`GbxSh::open`, put there by the sender BEFORE a copy is registered, taken out by the main loop only):
//   * "gbx_max_fills": every other window with a copy that could still fill takes one of the fills left (one fill a window; until the
//     EXECUTED feed's own newest slot is past the copy's deadline + 3, or its landing);
//   * "gbx_run_fee_cap": every copy that could still land takes its own fee (until its landing is booked, or it is HOLD slots old);
//     a fill's fee AND a failed landing's fee count as paid.
// (dip109, review 107) A copy HOLD slots old gives its fee back only when the chain, asked for its signature, does not know it, AND the node that says so stands at
// the copy's slot + 150 or later (`final_no`): else it is asked again and everything stays held. Copies nobody has an answer for go into the caps file for the NEXT
// start too ("ghost" lines), over any number of restarts: one of them landing failed is still the alarm.
// So the fee cap is the most GBX can cost in the run whatever GBX does with our bundles, and it also limits how many copies are out at
// one time: (what is left of the cap) / (the fee) in any 300 slots.
// NOT BESIDE "flag_size" live or "rec_release" live: their own caps go by a try's number and would not count a fill through a copy.
// THE EXPENSIVE MISTAKE (a transaction signed with a GBX fee landing the normal way: failed, it pays the fee): the copy's bytes exist in
// `Snd105::twin` alone and are moved into `send::gbx::Gbx::send`, which has no retry. A gbx-bundle path cannot stand in a route (refused at
// the start) and `send::Path::send` refuses the kind. If one is ever seen failed: see above.
//
// PROBE ("gbx": "probe", from a running log): exactly "gbx_probe_n" (1 without the key, at most 5, at most 5 in a run) bundles of ONE
// transaction that can only FAIL (send::gbx::probe_ixs: compute budget + a slot deadline long past; no pump, no token program, no
// transfer: it cannot buy), at GBX's smallest fee, each for the next connected slot of its lane's region. Recorded: the login's answer, each
// bundle's id and latency, and, 60 s after the last one, what THE CHAIN says about every probe signature (asked through the read RPC, with
// history: the feed carries pump transactions and a probe is none) and the wallet's balance before and after. Then back to log, held.
// The key leaving "probe" stops it: no further bundle of it leaves.
//
// THE HOT PATH NEVER WAITS: the list and the token are read with try_lock (busy = not this try), the rate limit likewise, the send is
// spawned on the runtime; one relaxed load without the key.
//
// KEYS (the ledger control file; none of them = the engine without this part byte for byte):
//   "gbx"              off | log | live | probe   absent = off
//   "gbx_fee"          5000..10000000 lamports: the priority fee of a GBX try where no plan cell names one. LIVE NEEDS IT WRITTEN
//   "gbx_run_fee_cap"  0.0001..1 SOL, NO DEFAULT: the most priority fees GBX may cost in this run (fills, failed landings, and the
//                      fees of the copies still out). LIVE NEEDS IT WRITTEN
//   "gbx_max_fills"    1..200, NO DEFAULT: the most fills through GBX in this run. LIVE NEEDS IT WRITTEN
//   "gbx_fee_cap"      5000..10000000 lamports, absent 2500000: the most ONE GBX try pays (a fill pays it in full, a failed try nothing)
//   "gbx_tries"        1..8, absent 1: GBX tries for one window in one slot (the slot's first normal tries get them)
//   "gbx_max_age_s"    10..3600, absent 180;  "gbx_refresh_s"  20..600, absent 60;  "gbx_cross"  on | off, absent on
//   "gbx_probe_n"      1..5, absent 1
// RECORDS (only while a key is there): presend_live_ledger_mode + "dip105"; gbx_caps (the file opened); gbx_request (every copy);
// gbx_answer (a sent bundle's answer); gbx_fill; gbx_budget (a cap reached); gbx_failed (the alarm); gbx_leaders; gbx_token;
// gbx_probe_login / gbx_probe / gbx_probe_chain / gbx_probe_result (gbx_probe_seen: the feed showed one); gbx_status + the "GBX status:" line each minute. A fill's presend_live_fill carries "gbx".
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;
use arbx::send::gbx;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8};

pub const NAME: &str = "GBX";
pub const K_MODE: &str = "gbx";
pub const K_FEE: &str = "gbx_fee";
pub const K_CAP: &str = "gbx_fee_cap";
pub const K_TRIES: &str = "gbx_tries";
pub const K_AGE: &str = "gbx_max_age_s";
pub const K_REFRESH: &str = "gbx_refresh_s";
pub const K_CROSS: &str = "gbx_cross";
pub const K_RUNCAP: &str = "gbx_run_fee_cap";
pub const K_MAXF: &str = "gbx_max_fills";
pub const K_PROBEN: &str = "gbx_probe_n";
/// dip112: SELLER's tries get copies too
pub const K_SL1: &str = "gbx_sl1";
pub const KEYS: [&str; 11] = [K_MODE, K_FEE, K_CAP, K_TRIES, K_AGE, K_REFRESH, K_CROSS, K_RUNCAP, K_MAXF, K_PROBEN, K_SL1];
/// the mark of a GBX copy among the tries (`Att::wst`)
pub const WST: &str = "gbx";
/// a copy's try number: its normal try's + this x (its place in the slot + 1)
pub const N_BASE: u32 = 1_000_000;
/// probes in one run, whatever the key says
pub const PROBES_RUN: u64 = 5;
/// how long a probe's signature is watched for (its blockhash dies after about 150 slots)
const PROBE_WATCH: Duration = Duration::from_secs(60);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode { #[default] Off, Log, Live, Probe }
impl Mode {
    pub fn s(self) -> &'static str { match self { Mode::Off => "off", Mode::Log => "log", Mode::Live => "live", Mode::Probe => "probe" } }
    pub fn parse(s: &str) -> Option<Mode> { match s { "off" => Some(Mode::Off), "log" => Some(Mode::Log), "live" => Some(Mode::Live), "probe" => Some(Mode::Probe), _ => None } }
}
pub const CAP_DEF: u64 = 2_500_000;
pub const MAX_TRIES_SLOT: u64 = 8;
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub mode: Mode, /// lamports; 0 = no key
    pub fee: u64, pub cap: u64, pub tries: u32, pub age_s: u64, pub refresh_s: u64, pub cross: bool, /// lamports; 0 = not written (no default)
    pub run_cap: u64, /// 0 = not written (no default)
    pub max_fills: u64, pub probe_n: u32, /// dip112 "gbx_sl1": off | log | live
    pub sl1: Mode }
impl Default for Keys { fn default() -> Keys { Keys { mode: Mode::Off, fee: 0, cap: CAP_DEF, tries: 1, age_s: 180, refresh_s: 60, cross: true, run_cap: 0, max_fills: 0, probe_n: 1, sl1: Mode::Off } } }
#[derive(Debug, PartialEq)]
pub struct Ctl { pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }
fn check(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    let int = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("a whole number {lo}..{hi}"));
    match k {
        K_MODE => x.as_str().and_then(Mode::parse).map(|_| ()).ok_or_else(|| "off | log | live | probe".into()),
        K_RUNCAP => x.as_f64().filter(|v| v.is_finite() && (0.0001..=1.0).contains(v)).map(|_| ()).ok_or_else(|| "SOL, a number 0.0001..1 (not lamports)".into()),
        K_MAXF => int(1, 200),
        K_SL1 => x.as_str().and_then(Mode::parse).filter(|m| *m != Mode::Probe).map(|_| ()).ok_or_else(|| "off | log | live".into()),
        K_PROBEN => int(1, 5),
        K_FEE | K_CAP => int(gbx::MIN_FEE, gbx::MAX_FEE),
        K_TRIES => int(1, MAX_TRIES_SLOT),
        K_AGE => int(10, 3_600),
        K_REFRESH => int(20, 600),
        _ => x.as_str().filter(|s| *s == "on" || *s == "off").map(|_| ()).ok_or_else(|| "on | off".into()),
    }
}
/// the control file's keys of this part (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let vals = KEYS.iter().map(|k| (*k, match o.get(*k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match check(k, x) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.to_string(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } },
    })).collect();
    for k in o.keys() { if (k == "gbx" || k.starts_with("gbx_")) && !KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown GBX key"))); } }
    let any = !errs.is_empty() || o.keys().any(|k| KEYS.contains(&k.as_str()));
    Ok(Ctl { vals, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- what is shared
/// why a GBX try was not made (counted; the status record says how often)
pub const SKIPS: [&str; 14] = ["list_busy", "list_stale", "leader_mismatch", "no_fee", "no_lane", "rate", "auth_stale", "shape", "build_error", "too_big", "dry_run", "cap", "same_sig", "caps_busy"];
pub const S_BUSY: usize = 0; pub const S_STALE: usize = 1; pub const S_LEADER: usize = 2; pub const S_NOFEE: usize = 3; pub const S_NOLANE: usize = 4; pub const S_RATE: usize = 5;
pub const S_AUTH: usize = 6; pub const S_SHAPE: usize = 7; pub const S_BUILD: usize = 8; pub const S_BIG: usize = 9; pub const S_DRY: usize = 10; pub const S_CAP: usize = 11; pub const S_SAME: usize = 12; pub const S_OBUSY: usize = 13;

/// one GBX lane: an enabled gbx-bundle [[send]] entry
pub struct Lane { pub name: String, pub gbx: Arc<gbx::Gbx> }

/// the sender's and the helpers' view (psctl47::F47; all zero / empty without the key)
pub struct GbxSh {
    /// 0 off, 1 log, 2 live
    pub mode: AtomicU8,
    /// dip112 SELLER's tries: 0 no copies, 1 built and recorded only, 2 as "gbx" says ("gbx_sl1", what runs)
    pub sl1: AtomicU8,
    /// live: the priority fees still free under "gbx_run_fee_cap" (lamports) and the fills still free under "gbx_max_fills" (the main loop keeps them)
    pub fee_room: AtomicU64, pub fills_left: AtomicU64,
    pub fee: AtomicU64, pub cap: AtomicU64, pub tries: AtomicU32, pub max_age_ms: AtomicU64, pub refresh_ms: AtomicU64, pub cross: AtomicBool,
    pub book: gbx::BookCell,
    pub lanes: std::sync::OnceLock<Vec<Lane>>,
    pub skips: [AtomicU64; 14],
    /// GBX tries built / handed to the runtime; their fees asked (lamports); connected slots a window had a normal try in
    pub built: AtomicU64, pub sent: AtomicU64, pub fee_sum: AtomicU64, pub seen: AtomicU64,
    /// the helpers' notes for the main loop's records
    pub ev_tx: crossbeam_channel::Sender<serde_json::Value>, pub ev_rx: crossbeam_channel::Receiver<serde_json::Value>,
    /// the helper tasks end
    pub stop: Arc<AtomicBool>,
    /// a probe run may go on (cleared when the key leaves "probe": no further bundle of it is sent)
    pub probe_go: Arc<AtomicBool>,
    /// LIVE: WHAT IS OUT AND STILL COUNTS AGAINST THE RUN'S CAPS. The sender adds a copy here BEFORE it registers and sends it; only the
    /// main loop takes one out again (ps105's book of copies). Read and written under its lock: the sender with try_lock (busy = no copy)
    pub open: Mutex<Open>,
    /// tests: a fixed bump for every copy (u64::MAX: the real one), to make two copies the same bytes on purpose
    #[cfg(test)]
    pub test_bump: AtomicU64,
    /// tests: the bytes of every request the sender built (None: not kept)
    #[cfg(test)]
    pub tap: Mutex<Option<Vec<Vec<u8>>>>,
}
/// the copies that still count against the caps:
///   * `wins`: for each window, its copies that could still FILL (from the send until the main loop has seen the copy's deadline + 3 slots
///     pass on the feed's own slot clock, or its landing). One window can fill once, so the fill cap counts WINDOWS;
///   * `fees`: the priority fees of every copy that could still LAND AND PAY (from the send until its landing is booked, or until it is
///     HOLD slots old and its blockhash is dead). Each copy could pay its own fee, so the fee cap counts COPIES
#[derive(Default)]
pub struct Open { pub wins: FxHashMap<u64, u32>, pub fees: u64, pub copies: u64, /// what each copy holds, by its signature, until the main loop has registered it: (its window, its priority fee)
    pub new: FxHashMap<[u8; 64], (u64, u64)> }
/// how long a copy that was never seen in a block stays in the book and holds its fee against the cap: 300 slots (a transaction's
/// blockhash lives 150 blocks)
pub const HOLD: u64 = 300;
impl Default for GbxSh {
    fn default() -> GbxSh {
        let (ev_tx, ev_rx) = crossbeam_channel::unbounded();
        let k = Keys::default();
        GbxSh { mode: AtomicU8::new(0), sl1: AtomicU8::new(0), fee_room: AtomicU64::new(0), fills_left: AtomicU64::new(0), fee: AtomicU64::new(k.fee), cap: AtomicU64::new(k.cap), tries: AtomicU32::new(k.tries), max_age_ms: AtomicU64::new(k.age_s * 1_000), refresh_ms: AtomicU64::new(k.refresh_s * 1_000),
            cross: AtomicBool::new(k.cross), book: Default::default(), lanes: Default::default(), skips: Default::default(), built: AtomicU64::new(0), sent: AtomicU64::new(0), fee_sum: AtomicU64::new(0), seen: AtomicU64::new(0),
            ev_tx, ev_rx, stop: Arc::new(AtomicBool::new(false)), probe_go: Arc::new(AtomicBool::new(false)), open: Default::default(), #[cfg(test)] test_bump: AtomicU64::new(u64::MAX), #[cfg(test)] tap: Mutex::new(None) }
    }
}
impl GbxSh {
    #[inline]
    fn skip(&self, i: usize) { self.skips[i].fetch_add(1, Ordering::Relaxed); }
    pub fn lanes(&self) -> &[Lane] { self.lanes.get().map_or(&[], |v| v.as_slice()) }
    fn set(&self, k: &Keys, mode: Mode) {
        self.fee.store(k.fee, Ordering::Relaxed); self.cap.store(k.cap, Ordering::Relaxed); self.tries.store(k.tries, Ordering::Relaxed);
        self.max_age_ms.store(k.age_s * 1_000, Ordering::Relaxed); self.refresh_ms.store(k.refresh_s * 1_000, Ordering::Relaxed); self.cross.store(k.cross, Ordering::Relaxed);
        self.mode.store(match mode { Mode::Off => 0, Mode::Log | Mode::Probe => 1, Mode::Live => 2 }, Ordering::Release);
    }
    pub fn skips_json(&self) -> serde_json::Value { SKIPS.iter().zip(&self.skips).filter_map(|(k, v)| { let n = v.load(Ordering::Relaxed); (n > 0).then(|| (k.to_string(), n.into())) }).collect::<serde_json::Map<String, serde_json::Value>>().into() }
}
fn unix_ms() -> i64 { (arbx::feeds::clock::now_ns() / 1_000_000) as i64 }

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// what the sender hands over of the normal try it has just sent
pub(super) struct Try<'a> { pub(super) w: &'a SWin, pub(super) att: &'a Att, pub(super) slot: u64, pub(super) leader: &'a str, pub(super) ixs: &'a [build::Ix], pub(super) bh: [u8; 32], pub(super) alts: &'a [&'a build::Alt], pub(super) keep: &'a [Pk], /// dip112: a try of SELLER's or SWEEP's (None: every other arm's)
    pub(super) own: Option<Own<'a>> }
/// dip112: what a try of SELLER's sender function brings along: its kind; the most its copies may be (1 log, 2 live); how many a slot (None: "gbx_tries"); THE QUESTION WHETHER A LIST
/// CARRIES THE CHECK ON THE HOLDER'S BALANCE, asked of the copy's own list
pub(super) struct Own<'a> { pub(super) arm: &'static str, pub(super) most: u8, pub(super) n: Option<u32>, pub(super) check: &'a dyn Fn(&[build::Ix]) -> bool }

#[derive(Default)]
pub struct Snd105 { /// window -> (the slot, its GBX tries in it, the slot was counted as seen)
    w: FxHashMap<u64, (u64, u32, bool)>,
    /// the last 64 copies' signatures
    sigs: VecDeque<[u8; 64]> }
impl Snd105 {
    /// one relaxed load: the part runs (log or live)
    #[inline]
    pub(super) fn on(sh: &Shared) -> bool { sh.f47.gbx.mode.load(Ordering::Relaxed) != 0 }
    /// does one more copy of window `w` with the priority fee `fee` fit under the run's caps, with everything that is out counted: every
    /// OTHER window that could still fill takes one of the fills left; every copy that could still land takes its fee
    fn fits(g: &GbxSh, o: &Open, w: u64, fee: u64) -> bool {
        let others = o.wins.len() as u64 - o.wins.contains_key(&w) as u64;
        others < g.fills_left.load(Ordering::Relaxed) && o.fees + fee <= g.fee_room.load(Ordering::Relaxed)
    }
    /// THE GBX COPY of the normal try `t` (already with its lane). `plan_fee(i)`: the send plan's fee for the slot's i-th GBX try
    pub(super) fn twin(&mut self, sh: &Arc<Shared>, sc: &SCfg, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, t: Try, plan_fee: impl Fn(u32) -> Option<u64>) {
        let g = &sh.f47.gbx;
        let mode = g.mode.load(Ordering::Acquire).min(t.own.as_ref().map_or(2, |o| o.most));
        if mode == 0 { return; }
        let t0 = arbx::fast::mono_ns();
        // the list, without a wait; a slot that is not on it: nothing (nearly every slot)
        let Some(book) = g.book.get() else { g.skip(S_BUSY); return };
        let Some((val, region)) = book.at(t.slot) else { return };
        if self.w.len() > 4096 && !self.w.contains_key(&t.w.id) { let s = t.slot; self.w.retain(|_, x| x.0 + 256 >= s); }
        let e = self.w.entry(t.w.id).or_insert((0, 0, false));
        if e.0 != t.slot { *e = (t.slot, 0, false); }
        if !e.2 { e.2 = true; g.seen.fetch_add(1, Ordering::Relaxed); }
        if e.1 >= t.own.as_ref().and_then(|o| o.n).unwrap_or_else(|| g.tries.load(Ordering::Relaxed)) { return; }
        let now_ms = unix_ms();
        let age = now_ms - book.fetched_ms;
        if !book.fresh(now_ms, g.max_age_ms.load(Ordering::Relaxed) as i64) { g.skip(S_STALE); return; }
        // our own schedule must name the same leader (no schedule: the list alone decides)
        if !t.leader.is_empty() && t.leader != val { g.skip(S_LEADER); return; }
        let key_fee = g.fee.load(Ordering::Relaxed);
        let Some(asked) = plan_fee(e.1).or((key_fee > 0).then_some(key_fee)) else { g.skip(S_NOFEE); return };
        let fee = asked.min(g.cap.load(Ordering::Relaxed)).clamp(gbx::MIN_FEE, gbx::MAX_FEE);
        // the copy's instructions: only of a list that can succeed by a buy alone
        let bump = gbx::bump_of(t.slot, e.1);
        #[cfg(test)]
        let bump = match g.test_bump.load(Ordering::Relaxed) { u64::MAX => bump, b => b };
        let (ixs, cu, price) = match gbx::twin_ixs(t.ixs, &sc.user, fee, bump) { Ok(v) => v, Err(_) => { g.skip(S_SHAPE); return } };
        // dip112: the copy of a try with the check on the holder's balance has it too, before its buy
        if t.own.as_ref().is_some_and(|o| !(o.check)(&ixs)) { g.skip(S_SHAPE); return; }
        // a lane with room in its second: the leader's region first
        // live: UNDER THE RUN'S CAPS, COUNTING WHAT IS STILL OUT (a first look, so that a capped slot costs no signing; the count that
        // holds is taken under the same lock right before the copy is registered)
        let this = gbx::fee_of(cu, price);
        if mode == 2 { match g.open.try_lock() { Ok(o) => if !Self::fits(g, &o, t.w.id, this) { g.skip(S_CAP); return; }, Err(_) => { g.skip(S_OBUSY); return; } } }
        let lanes = g.lanes();
        let (mut pick, mut stale, mut any) = (None, false, false);
        'lanes: for own in [true, false] {
            if !own && !g.cross.load(Ordering::Relaxed) { break; }
            for (i, l) in lanes.iter().enumerate() {
                if l.gbx.region_is(region) != own { continue; }
                any = true;
                // (a dry run sends a bundle only to an endpoint on this machine)
                if mode == 2 && (!sc.cfg.dry || l.gbx.local) && l.gbx.cached_token(now_ms).is_none() { stale = true; continue; }
                if l.gbx.limiter.try_take(t0) { pick = Some(i); break 'lanes; }
            }
        }
        let Some(li) = pick else { g.skip(if !any { S_NOLANE } else if stale { S_AUTH } else { S_RATE }); return };
        let lane = &lanes[li];
        let live = mode == 2 && (!sc.cfg.dry || lane.gbx.local);
        let raw = match build::compile_v0(sc.user, &ixs, t.bh, t.alts, t.keep) { Ok(m) => build::sign(&m, &sc.key), Err(_) => { g.skip(S_BUILD); return } };
        if raw.len() > 1232 { g.skip(S_BIG); return; }
        let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
        // ONE TRY, ONE SIGNATURE: a copy that is byte for byte one of the last 64 (it cannot be, by its bump) is not made a second time
        if self.sigs.contains(&sig) { g.skip(S_SAME); return; }
        // THE COUNT THAT HOLDS (live): this copy is put among what is out (its window, its fee), or it is not made and nothing of it is
        // counted or recorded. Only this thread puts copies out, so what the first look saw can only have got smaller; from here on only
        // the main loop takes this one out again
        if live {
            let Ok(mut o) = g.open.try_lock() else { g.skip(S_OBUSY); return };
            if !Self::fits(g, &o, t.w.id, this) { drop(o); g.skip(S_CAP); return; }
            *o.wins.entry(t.w.id).or_insert(0) += 1; o.fees += this; o.copies += 1; o.new.insert(sig, (t.w.id, this));
        }
        if self.sigs.len() >= 64 { self.sigs.pop_front(); }
        self.sigs.push_back(sig);
        let req = gbx::request(&raw, t.slot, &[t.w.launch.bonding_curve]);
        let bytes = gbx::encode(&req);
        let sha = gbx::digest(&bytes);
        #[cfg(test)]
        if let Some(v) = g.tap.lock().unwrap().as_mut() { v.push(bytes.clone()); }
        let i = e.1;
        e.1 += 1;
        g.built.fetch_add(1, Ordering::Relaxed);
        g.fee_sum.fetch_add(gbx::fee_of(cu, price), Ordering::Relaxed);
        let t_send = arbx::feeds::clock::now_ns();
        let why = if live { "" } else if mode == 1 { "log" } else { g.skip(S_DRY); "dry_run" };
        if live {
            // THE COPY IS REGISTERED AS A TRY OF ITS WINDOW BEFORE ITS BYTES LEAVE (the main loop knows the signature before a landing can come),
            // with its own try number; its failed fee is noted for the main loop (a failed landing is the alarm); then the bundle is handed to the
            // runtime and this thread goes on at once. `req` (the only place the signed bytes are) is moved into Gbx::send and dropped there
            let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
            let mut a = t.att.clone();
            (a.sig, a.tag, a.path, a.tip, a.t_send, a.wst, a.sp, a.n, a.fa) = (sig, pl::PS_TAG | seq, lane.name.clone(), 0, t_send, WST, None, t.att.n + N_BASE * (i + 1), None);
            ps43_b::tier_fee_note(&sig, psfeeab::fail_fee(cu, price));
            let _ = atx.send(a);
            g.sent.fetch_add(1, Ordering::Relaxed);
            let (cl, tx, s58) = (lane.gbx.clone(), g.ev_tx.clone(), bs58::encode(&sig).into_string());
            let (name, shc) = (lane.name.clone(), sh.clone());
            sc.handle.spawn(async move {
                let t = Instant::now();
                // (the newest slot is asked when the connection is ready: a bundle whose slot is over by then is not sent)
                let r = cl.send(req, move || shc.cur_slot()).await;
                let ms = t.elapsed().as_secs_f64() * 1e3;
                let mut j = serde_json::json!({"ev": "gbx_answer", "sig": s58, "lane": name, "ms": (ms * 1e3).round() / 1e3, "t": arbx::feeds::clock::now_ns()});
                match r { Ok(u) => { j["ok"] = true.into(); j["uuid"] = u.into(); } Err(e) => { j["ok"] = false.into(); j["code"] = e.code().into(); j["err"] = e.to_string().chars().take(200).collect::<String>().into(); } }
                let _ = tx.send(j);
            });
        }
        let t1 = arbx::fast::mono_ns();
        let mut r = serde_json::json!({"ev": "gbx_request", "w": t.w.id, "n": t.att.n, "i": i, "mint": b58(&t.w.mint), "slot": t.slot, "leader": val.chars().take(8).collect::<String>(), "region": region,
            "lane": lane.name, "key": lane.gbx.pubkey().chars().take(8).collect::<String>(), "sig": bs58::encode(&sig).into_string(), "twin_of": bs58::encode(&t.att.sig).into_string(),
            "fee": gbx::fee_of(cu, price), "fee_asked": asked, "cu": cu, "cu_price": price, "target": [b58(&t.w.launch.bonding_curve)], "bytes": raw.len(), "req_bytes": bytes.len(), "req_sha256": sha,
            "mode": if mode == 2 { "live" } else { "log" }, "sent": live, "list_age_ms": age, "build_us": (t1 - t0) as f64 / 1e3, "t": t_send});
        if !live { r["why_not_sent"] = why.into(); }
        if asked != fee { r["fee_cut"] = true.into(); }
        if let Some(o) = &t.own { r["kind"] = o.arm.into(); }
        let _ = out.send(Out::Rec(r));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the helpers (off the hot path)
/// THE LIST'S KEEPER: every "gbx_refresh_s" it asks one lane's endpoint for the connected leaders (keyless, read-only) and swaps the list
/// in; a failed read keeps the old list, which then grows old. Asks nothing while the part is off. Ends with the run
pub(super) async fn keep_book(sh: Arc<Shared>) {
    let g = &sh.f47.gbx;
    let (mut k, mut asked_region) = (0usize, vec![false; g.lanes().len()]);
    while !sh.stop.load(Ordering::Relaxed) && !g.stop.load(Ordering::Relaxed) {
        let lanes = g.lanes();
        if g.mode.load(Ordering::Relaxed) == 0 || lanes.is_empty() { tokio::time::sleep(Duration::from_millis(250)).await; continue; }
        let l = &lanes[k % lanes.len()];
        // once a lane: where its endpoint says it is (the entry's region; its host name's first part until then)
        if !asked_region[k % lanes.len()] { if l.gbx.regions().await.is_ok() { asked_region[k % lanes.len()] = true; } }
        let t = Instant::now();
        match l.gbx.leaders().await {
            Ok(b) => {
                let slot = sh.cur_slot();
                let _ = g.ev_tx.send(serde_json::json!({"ev": "gbx_leaders", "ok": true, "lane": l.name, "region": l.gbx.region(), "validators": b.validators.len(), "slots": b.n_slots(),
                    "ahead": b.ahead(slot).into_iter().map(|x| (x.0, x.1.into())).collect::<serde_json::Map<String, serde_json::Value>>(), "ms": (t.elapsed().as_secs_f64() * 1e6).round() / 1e3, "t": arbx::feeds::clock::now_ns()}));
                g.book.set(b);
            }
            Err(e) => {
                let _ = g.ev_tx.send(serde_json::json!({"ev": "gbx_leaders", "ok": false, "lane": l.name, "err": arbx::rpc::scrub(&format!("{e:#}")).chars().take(200).collect::<String>(), "t": arbx::feeds::clock::now_ns()}));
                // the next lane's endpoint at the next turn
                k += 1;
            }
        }
        let until = Instant::now() + Duration::from_millis(g.refresh_ms.load(Ordering::Relaxed));
        while Instant::now() < until && !sh.stop.load(Ordering::Relaxed) && !g.stop.load(Ordering::Relaxed) && g.mode.load(Ordering::Relaxed) != 0 { tokio::time::sleep(Duration::from_millis(250)).await; }
    }
    g.stop.store(true, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
/// what the chain says at a probe's end: (the wallet's balance, each signature's (slot, succeeded) or None = the chain does not know it);
/// None = that read failed
pub type ChainRead = (Option<u64>, Option<Vec<Option<(u64, bool)>>>);
/// the first contact's probe run
#[derive(Default)]
pub struct Probe { pub on: bool, /// (signature, the slot the FEED showed it in: 0 = never; the chain is asked at the end whatever the feed showed)
    pub sigs: Vec<([u8; 64], u64)>, n: u32, ok: u32, at: Option<Instant>, pub runs: u64,
    /// tests: how long the signatures are watched (None: PROBE_WATCH); the guard's encoding when the engine's own (SLOT_GUARD, set at a real
    /// start) is not there; the chain's answers (None: the engine's read RPC)
    pub watch: Option<Duration>, pub guard: Option<GuardEnc>, pub reader: Option<Arc<dyn Fn(&[[u8; 64]], bool) -> ChainRead + Send + Sync>>,
    /// tests and replays: the slot the node behind `reader` has reached (None: far ahead of every copy)
    pub ctx: Option<Arc<dyn Fn() -> Option<u64> + Send + Sync>> }
/// THE CHAIN, ASKED (two reads of the engine's read RPC, nothing is sent): the wallet's balance, and with `sigs` their statuses with history
async fn probe_chain(rpc: &rpc::Rpc, user: &Pk, sigs: &[[u8; 64]]) -> (Option<u64>, Option<Status>) {
    let t = Duration::from_secs(8);
    let bal = tokio::time::timeout(t, rpc.call("getBalance", serde_json::json!([b58(user), {"commitment": "confirmed"}]))).await.ok().and_then(|r| r.ok()).and_then(|v| v["value"].as_u64());
    if sigs.is_empty() { return (bal, None); }
    (bal, chain_status(rpc, sigs).await)
}
/// THE CHAIN'S ANSWER: the slot the node that answered had reached (the answer's own context.slot; None: it did not say), and for each signature
/// (slot, succeeded) or None = that node does not know it
type Status = (Option<u64>, Vec<Option<(u64, bool)>>);
/// dip109 (review 107, a): "NOT KNOWN" COUNTS ONLY FROM A NODE THAT HAS REACHED THE COPY'S SLOT + THIS (a blockhash lives 150 blocks): a node that is
/// behind says the same of a copy that landed long ago. An answer without its slot is not such an answer
pub const BH_LIFE: u64 = 150;
#[inline]
fn final_no(ctx: Option<u64>, slot: u64) -> bool { ctx.is_some_and(|c| c >= slot + BH_LIFE) }
/// what the chain says of each signature (asked with history; a read, nothing is sent). None = the read failed
async fn chain_status(rpc: &rpc::Rpc, sigs: &[[u8; 64]]) -> Option<Status> {
    let ss: Vec<String> = sigs.iter().map(|s| bs58::encode(s).into_string()).collect();
    tokio::time::timeout(Duration::from_secs(8), rpc.call("getSignatureStatuses", serde_json::json!([ss, {"searchTransactionHistory": true}]))).await.ok().and_then(|r| r.ok())
        .and_then(|v| v["value"].as_array().map(|a| (v["context"]["slot"].as_u64(), a.iter().map(|x| if x.is_null() { None } else { Some((x["slot"].as_u64().unwrap_or(0), x["err"].is_null())) }).collect::<Vec<_>>()))).filter(|a| a.1.len() == sigs.len())
}
/// a copy in the main loop's book
pub struct Copy { pub w: u64, pub mint: Pk, pub slot: u64, pub deadline: u64, /// its priority fee (what it pays on top of 5,000 lamports if it lands)
    pub prio: u64, pub st: u8, /// its window still counts as one that could fill / its fee is still held against the fee cap
    pub open: bool, pub held: bool, pub n: u32, pub path: String,
    /// THE CHAIN MUST BE ASKED for this signature (the number of the question it waits for; 0: no): after a gap of the feed while it
    /// was out, and ALWAYS once at its end (`fin`: that last question was put), before its fee is given back
    pub ask: u64, pub fin: bool,
    /// a copy of the ENGINE BEFORE A RESTART (from the caps file): its fee was counted as paid at this start; a landing of it is still looked for
    pub ghost: bool,
    /// when it came into the book, on the machine's own clock (no feed can move that one)
    pub born: Instant }
/// THE BOOK'S FLOOR IN REAL TIME, a slot: whatever any slot clock says, a copy's window place is not given back before its slots' worth
/// of real time, and the copy does not leave the book (its fee is not given back) before HOLD slots' worth = 64.8 s. In the real engine
/// the engine's slot clock is the newest slot of ANY arrival, the executed feed's included: one wrong slot far ahead moves both slot
/// clocks for the rest of the run, and only this floor is left. (216 ms is the measured slot; at a slower chain the floor is shorter
/// in slots, and 64.8 s is still longer than a blockhash's 150 blocks at 0.4 s)
pub const SLOT_WALL_MS: u64 = 216;
/// a silence of the executed feed of more than this many slots (about 1.7 s; it shows some 17 pump transactions a slot) is a GAP: a
/// landing in it may never have been shown
pub const GAP: u64 = 8;
pub const C_OUT: u8 = 0; pub const C_DROPPED: u8 = 1; pub const C_FILLED: u8 = 2; pub const C_FAILED: u8 = 3;
/// give back what a copy holds among what is out (`fill`: its window's place; `fee`: its fee)
fn release(g: &GbxSh, c: &mut Copy, fill: bool, fee: bool) {
    if !(fill && c.open) && !(fee && c.held) { return; }
    let mut o = g.open.lock().unwrap_or_else(|e| e.into_inner());
    if fill && c.open { c.open = false; if let Some(n) = o.wins.get_mut(&c.w) { *n = n.saturating_sub(1); if *n == 0 { o.wins.remove(&c.w); } } }
    if fee && c.held { c.held = false; o.fees = o.fees.saturating_sub(c.prio); o.copies = o.copies.saturating_sub(1); }
}
#[derive(Default)]
pub struct Gbx105 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, pub k: Keys, /// what runs
    pub eff: Mode,
    /// live / probe is held at log until the key reads log once (the run's first read, off before it, a reached cap, a failed landing, a probe done)
    pub held: bool, said: Option<String>,
    /// dip112 "gbx_sl1": what runs, and whether its "live" is held at log until the key reads log once
    pub sl1: Mode, pub sl1_held: bool,
    /// the run's counts (the file <journal>.gbxcaps); None: not opened yet (opened when live or probe is first asked for)
    pub caps: Option<gbx::Caps>, pub caps_path: Option<String>,
    helpers: bool, status_at: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the runtime the helper tasks are spawned on (the start's; the main loop's own thread may have none)
    rt: Option<tokio::runtime::Handle>,
    /// list reads: ok, failed; the last error
    pub reads: (u64, u64), pub last_err: Option<String>,
    /// copies that never showed in a block (dropped bundles: the normal end of a copy); bundles answered: accepted, not
    pub dropped: u64, pub answers: (u64, u64),
    /// a GBX fill's part of its record, by signature
    fills: FxHashMap<[u8; 64], serde_json::Value>,
    /// THE BOOK OF COPIES (review 1, 3, 6, 7): every registered copy, from its registration until it is HOLD slots old, whatever the
    /// tries' own sweep did with it meanwhile. A landing found here is handled however late it comes. In registration order: those whose
    /// window still counts as one that could fill; those not yet HOLD slots old
    pub copies: FxHashMap<[u8; 64], Copy>, cq_open: VecDeque<[u8; 64]>, cq_hold: VecDeque<[u8; 64]>,
    /// the windows a GBX fill is counted for (a window fills once): the priority fee booked for it
    wfill: FxHashMap<u64, u64>,
    /// the run's journal (None: --dip-log), and what a read of it for earlier GBX records found when the caps file was not there
    /// (0 not asked, 1 being read, 2 none, 3 FOUND: the file is gone though the run used GBX)
    pub journal: Option<String>, jscan: Arc<AtomicU8>,
    /// after a restart: live waits until the slot is past this (the last copy of the engine before it + HOLD); 0: no wait
    pub restart_until: u64,
    /// THE EXECUTED FEED'S OWN NEWEST SLOT, as this part keeps it while a copy is in the book: only a slot that is not ahead of the
    /// engine's own (guarded) slot clock is taken; and the slot it stood at when the book was last swept
    pub exec: u64, feed_at: u64,
    /// the feed's gaps so far; when the copies were last marked for one; the chain read under way (since, the gap number it answers);
    /// not before; reads that failed in a row; reads done, failed
    pub gaps: u64, gap_mark: Option<Instant>, ask_out: Option<(Instant, u64)>, ask_next: Option<Instant>, ask_fail: u32, pub asks: (u64, u64),
    /// dip109: answers in a row whose "not known" could not be taken for a copy HOLD slots old: the node was behind that copy's slot + BH_LIFE
    pub ask_old: u32,
    /// the number of the newest question put to the chain (each marking of copies takes the next)
    ask_gen: u64,
    /// the book's floor in real time, a slot (`SLOT_WALL_MS`; the tests, which walk slots without waiting, set their own)
    pub slot_wall: Duration,
    /// THE CAPS FILE'S WRITER (its own thread, as SELLER's: the main loop never waits for a disk): the newest counts go to it; a write that
    /// failed is told here (flag + text). None: no thread (the tests): the file is written in place
    wr: Option<gbx::CapsWriter>,
    pub probe: Probe,
}

impl PsLive {
    pub(super) fn gbx_start(&mut self) {
        self.bh90.gbx = Gbx105 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), rt: tokio::runtime::Handle::try_current().ok(), slot_wall: Duration::from_millis(if cfg!(test) { 0 } else { SLOT_WALL_MS }), ..Default::default() };
        self.gbx_ctl_check(true);
    }
    pub(super) fn gbx_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.gbx.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.gbx.ctl.as_mut() { c.2 = Instant::now(); }
        if force || mt != mt0 {
            if let Some(c) = self.bh90.gbx.ctl.as_mut() { c.1 = mt; }
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
            self.gbx_apply(got, &path);
        }
    }
    fn gbx_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip105").is_none() { r["dip105"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    /// the run's caps file, opened once (one more engine start counted in it). Err: why there is none (then no live, no probe)
    fn gbx_caps_open(&mut self) -> std::result::Result<(), String> {
        if self.bh90.gbx.caps.is_some() { return Ok(()); }
        let p = self.bh90.gbx.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.gbxcaps"))).ok_or("it needs --dip-log (its caps file is kept beside the journal)")?;
        // (review 12) THE FILE IS NOT THERE: because this run never opened it, or because it is gone? The run's own journal says: every
        // opening of the file wrote a record. Read off the main loop (begun when the part first ran, at log); no answer yet = no live
        if !std::path::Path::new(&p).exists() {
            self.gbx_journal_read(&p);
            match self.bh90.gbx.jscan.load(Ordering::Acquire) {
                0 | 2 => {}
                3 => return Err(format!("its caps file is GONE ({p}) though this run's journal has GBX records: the run's counts would start from zero. No live and no probe in this run (put the file back, or start a new run)")),
                4 => return Err("its caps file is not there and the run's journal could not be read for earlier GBX records".into()),
                _ => return Err("its caps file is not there yet: the run's journal is still being read for earlier GBX records (write \"log\", then the mode again)".into()),
            }
        }
        let (c, ghosts) = gbx::Caps::start(&p).map_err(|e| format!("its caps file: {e}"))?;
        // (2nd review, 2) WHAT THE ENGINE BEFORE THIS START STILL HAD OUT: counted as paid (in the file already), and kept in the book as
        // ghosts: this engine was not watching while it was down, so the chain is asked for each at once, and a failed landing the feed
        // shows later still raises the alarm. dip109: also what engines before THAT one had out and nobody has an answer for
        if !ghosts.is_empty() {
            let x = &mut self.bh90.gbx;
            x.gaps += 1;
            for o in &ghosts {
                let slot = if o.slot > 0 { o.slot } else { c.last };
                x.ask_gen += 1;
                x.copies.insert(o.sig, Copy { w: o.w, mint: [0u8; 32], slot, deadline: slot, prio: o.prio, st: C_DROPPED, open: false, held: false, n: 0, path: "?".into(), ask: x.ask_gen, fin: false, ghost: true, born: Instant::now() });
                x.cq_hold.push_back(o.sig);
            }
            let fees: u64 = ghosts.iter().map(|o| o.prio).sum();
            self.line(format!("  {NAME} caps: {} copies were still out when the engine before this start ended: their fees ({:.6} SOL) are COUNTED AS PAID; the chain is asked for each now, and one of them landing failed still raises the alarm", ghosts.len(), fees as f64 / 1e9));
        }
        self.rec(serde_json::json!({"ev": "gbx_caps", "path": p, "start": c.starts, "fills": c.fills, "fees": c.fees, "sent": c.sent, "failed": c.failed, "probes": c.probes, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  {NAME} caps of this run (engine start {}): {} fills, {:.6} SOL of priority fees, {} bundles sent, {} probes{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.sent, c.probes,
            if c.failed > 0 { format!(", {} GBX-PRICED TRANSACTION(S) SEEN FAILED: no live in this run", c.failed) } else { String::new() }));
        // the file's writer: its own thread (the newest counts win; who asked for an answer gets one after the write)
        #[cfg(not(test))]
        if self.bh90.gbx.wr.is_none() { self.bh90.gbx.wr = gbx::caps_writer(p.clone()).ok(); }
        self.bh90.gbx.restart_until = if c.starts > 1 && c.last > 0 { c.last + HOLD } else { 0 };
        (self.bh90.gbx.caps, self.bh90.gbx.caps_path) = (Some(c), Some(p));
        Ok(())
    }
    /// the run's journal read for earlier GBX records, OFF THE MAIN LOOP (once, and only when the caps file is not there and the journal
    /// is not empty): begun when the part first runs at log, so that the answer is there when live or a probe is asked for
    fn gbx_journal_read(&mut self, caps: &str) {
        if self.bh90.gbx.jscan.load(Ordering::Acquire) != 0 || std::path::Path::new(caps).exists() { return; }
        let Some(j) = self.bh90.gbx.journal.clone().or_else(|| crate::arg("--dip-log")).filter(|j| std::fs::metadata(j).is_ok_and(|m| m.len() > 0)) else { return };
        let st = self.bh90.gbx.jscan.clone();
        st.store(1, Ordering::Release);
        let read = move || st.store(match gbx::journal_has_gbx(&j) { Ok(false) => 2, Ok(true) => 3, Err(_) => 4 }, Ordering::Release);
        #[cfg(test)]
        read();
        #[cfg(not(test))]
        if std::thread::Builder::new().name("gbx-scan".into()).spawn(read).is_err() { self.bh90.gbx.jscan.store(4, Ordering::Release); }
    }
    /// the counts as they go to the file: with every copy that is still out (its fee held), so that an engine started later counts those
    /// fees as paid and knows those signatures
    fn gbx_caps_now(&self) -> Option<gbx::Caps> {
        let mut c = self.bh90.gbx.caps.clone()?;
        let of = |f: &dyn Fn(&Copy) -> bool| { let mut v: Vec<gbx::OutCopy> = self.bh90.gbx.copies.iter().filter(|(_, x)| f(x)).map(|(s, x)| gbx::OutCopy { sig: *s, prio: x.prio, slot: x.slot, w: x.w }).collect(); v.sort_by(|a, b| (a.slot, a.sig).cmp(&(b.slot, b.sig))); v };
        c.out = of(&|x| x.held && !x.ghost);
        // dip109 (review 107, b): and the copies of the engines before a restart that nobody has an answer for yet: the next start must know them too
        c.ghosts = of(&|x| x.ghost && (x.st == C_OUT || x.st == C_DROPPED));
        // (and what the sender has put out but the main loop has not registered yet)
        c.out.extend(self.sh.f47.gbx.open.lock().unwrap_or_else(|e| e.into_inner()).new.iter().map(|(s, h)| gbx::OutCopy { sig: *s, prio: h.1, slot: 0, w: h.0 }));
        c.out.sort_by(|a, b| (a.slot, a.sig).cmp(&(b.slot, b.sig)));
        Some(c)
    }
    /// THE COUNTS GO TO THE FILE: handed to the writer's thread; THE MAIN LOOP NEVER WAITS FOR IT (2nd review, 9). -> Err: not handed over;
    /// Ok(Some(answer)): the writer's answer will come there (who must know that the write was made waits for it OFF the main loop);
    /// Ok(None): written in place (no thread: the tests)
    fn gbx_caps_put(&mut self) -> std::result::Result<Option<crossbeam_channel::Receiver<bool>>, ()> {
        let (Some(c), Some(p)) = (self.gbx_caps_now(), self.bh90.gbx.caps_path.clone()) else { return Err(()) };
        let r = match &self.bh90.gbx.wr {
            Some(w) => { let (a, b) = crossbeam_channel::bounded(1); if w.tx.send((c, Some(a))).is_ok() { Ok(Some(b)) } else { Err(()) } }
            None => if c.save(&p).is_ok() { Ok(None) } else { Err(()) },
        };
        if r.is_err() { self.line(format!("  {NAME} caps file NOT written: {p}")); }
        r
    }
    fn gbx_caps_save(&mut self) -> bool { self.gbx_caps_put().is_ok() }
    /// a write the writer's thread could not make (told at the next pass): said, and a live goes back to log, held
    fn gbx_caps_bad(&mut self) {
        let Some(bad) = self.bh90.gbx.wr.as_ref().map(|w| w.bad.clone()) else { return };
        if !bad.0.swap(false, Ordering::AcqRel) { return; }
        let e = bad.1.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
        self.line(format!("  {NAME} caps file NOT written ({e})"));
        if self.bh90.gbx.eff == Mode::Live { self.gbx_back("caps_file", format!("the run's counts could not be written: {e}"), false); }
    }
    /// what is still free under the run's caps, for the sender
    fn gbx_room(&self) {
        let (g, x) = (&self.sh.f47.gbx, &self.bh90.gbx);
        let (fills, fees) = x.caps.as_ref().map_or((0, 0), |c| (c.fills, c.fees));
        g.fills_left.store(x.k.max_fills.saturating_sub(fills), Ordering::Relaxed);
        g.fee_room.store(x.k.run_cap.saturating_sub(fees), Ordering::Relaxed);
    }
    /// why "gbx": "live" cannot be in force now (None: it can). Opens the caps file
    pub(super) fn gbx_live_no(&mut self, k: &Keys) -> Option<String> {
        let lanes = self.sh.f47.gbx.lanes();
        if lanes.is_empty() { return Some("no enabled [[send]] entry of kind gbx-bundle was built".into()); }
        let unset: Vec<&str> = [(K_FEE, k.fee == 0), (K_RUNCAP, k.run_cap == 0), (K_MAXF, k.max_fills == 0)].iter().filter(|x| x.1).map(|x| x.0).collect();
        if !unset.is_empty() { return Some(format!("live needs its money written in the control file: {} (no defaults for money)", unset.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if self.cfg.dry && lanes.iter().any(|l| !l.gbx.local) { return Some("a dry run sends bundles only to an endpoint on this machine".into()); }
        if !lanes.iter().any(|l| l.gbx.may_call()) { return Some(format!("{} is set (the lock of tests and dry runs): no lane may call its endpoint", gbx::LOCAL_ONLY_ENV)); }
        if let Err(e) = self.gbx_caps_open() { return Some(e); }
        let c = self.bh90.gbx.caps.clone().unwrap_or_default();
        if c.failed > 0 { self.bh90.gbx.held = true; return Some(format!("{} GBX-priced transaction(s) were seen FAILED on chain in this run: no live in this run", c.failed)); }
        if let Some(w) = self.gbx_beside() { return Some(w); }
        // (a restart: the engine before it may have copies out that this one does not know)
        let (now, until) = (self.sh.cur_slot(), self.bh90.gbx.restart_until);
        if until > 0 && now <= until { return Some(format!("the engine before this restart sent a copy for slot {}: its copies are not known to this one; live only after slot {until} (slot {now} now: {} more)", until - HOLD, until + 1 - now)); }
        let hit = if c.fills >= k.max_fills { Some(format!("{} fills of {} (\"{K_MAXF}\")", c.fills, k.max_fills)) }
            else if c.fees + k.fee.min(k.cap) > k.run_cap { Some(format!("{:.6} SOL of fees paid, one more fill of {:.6} does not fit under {:.6} (\"{K_RUNCAP}\")", c.fees as f64 / 1e9, k.fee.min(k.cap) as f64 / 1e9, k.run_cap as f64 / 1e9)) } else { None };
        // (a cap set under what is spent already stops it like one that is reached: held until the key reads "log" once)
        if hit.is_some() { self.bh90.gbx.held = true; }
        hit.map(|w| format!("a cap of the run is reached: {w}"))
    }
    /// (review 11) FLAG SIZE and the record release keep their own caps by a try's number; a GBX copy has a number of its own, so a fill
    /// through it would not be counted there: GBX live does not run beside either of them at live. -> why not
    fn gbx_beside(&self) -> Option<String> {
        use super::ps55_mh1::M3;
        let fs = self.bh90.fs98.k.mode == M3::Live;
        let rel = self.bh90.rec.k.rel == M3::Live;
        (fs || rel).then(|| format!("{} is asked live: its own caps would not count a fill through a GBX copy: GBX live does not run beside it (set it to log, or GBX to log)", match (fs, rel) { (true, true) => "\"flag_size\" and \"rec_release\"", (true, false) => "\"flag_size\"", _ => "\"rec_release\"" }))
    }
    /// why a probe cannot run now (None: it can). Opens the caps file
    pub(super) fn gbx_probe_no(&mut self, k: &Keys) -> Option<String> {
        let lanes = self.sh.f47.gbx.lanes();
        if lanes.is_empty() { return Some("no enabled [[send]] entry of kind gbx-bundle was built".into()); }
        if self.cfg.dry && !lanes[0].gbx.local { return Some("a dry run probes only an endpoint on this machine".into()); }
        if !lanes[0].gbx.may_call() { return Some(format!("{} is set (the lock of tests and dry runs): the lane may not call its endpoint", gbx::LOCAL_ONLY_ENV)); }
        if self.bh90.gbx.probe.on { return Some("a probe is under way".into()); }
        // (review 9) its balance reads and its verdict must be the probe's alone
        if !self.pos.is_empty() { return Some(format!("{} position(s) are open: a probe runs only with none (its balance before and after must be its own)", self.pos.len())); }
        if self.bh90.gbx.rt.is_none() && tokio::runtime::Handle::try_current().is_err() { return Some("no runtime to send from".into()); }
        if self.bh90.gbx.probe.guard.is_none() && SLOT_GUARD.get().is_none() { return Some("it needs the slot guard (--buy-max-slot-delta): the probe's transaction is that guard with a deadline long past".into()); }
        if !(*BLOCKHASH_CACHE.lock().unwrap()).is_some_and(|(_, t, _)| t.elapsed() < Duration::from_secs(20)) { return Some("no fresh blockhash".into()); }
        if self.sh.f47.gbx.book.get().is_none_or(|b| !b.fresh(unix_ms(), self.sh.f47.gbx.max_age_ms.load(Ordering::Relaxed) as i64)) { return Some("no fresh connected list yet (the probe aims at a connected leader's slot)".into()); }
        if let Err(e) = self.gbx_caps_open() { return Some(e); }
        let sent = self.bh90.gbx.caps.as_ref().map_or(0, |c| c.probes);
        if sent + k.probe_n as u64 > PROBES_RUN { return Some(format!("this run has sent {sent} probes: at most {PROBES_RUN} a run")); }
        None
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn gbx_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let old = self.bh90.gbx.k.clone();
        let mut k = Keys::default();
        for (key, v) in &c.vals {
            let n = |x: &serde_json::Value| x.as_u64().unwrap();
            match (*key, v) {
                (_, Kv::Absent) => {}
                (K_MODE, Kv::Val(x)) => k.mode = Mode::parse(x.as_str().unwrap()).unwrap(), (K_MODE, Kv::Bad) => k.mode = old.mode,
                (K_FEE, Kv::Val(x)) => k.fee = n(x), (K_FEE, Kv::Bad) => k.fee = old.fee,
                (K_CAP, Kv::Val(x)) => k.cap = n(x), (K_CAP, Kv::Bad) => k.cap = old.cap,
                (K_TRIES, Kv::Val(x)) => k.tries = n(x) as u32, (K_TRIES, Kv::Bad) => k.tries = old.tries,
                (K_AGE, Kv::Val(x)) => k.age_s = n(x), (K_AGE, Kv::Bad) => k.age_s = old.age_s,
                (K_REFRESH, Kv::Val(x)) => k.refresh_s = n(x), (K_REFRESH, Kv::Bad) => k.refresh_s = old.refresh_s,
                // (a money key that is refused counts as not written: live is then refused too)
                (K_RUNCAP, Kv::Val(x)) => k.run_cap = (x.as_f64().unwrap() * 1e9).round() as u64, (K_RUNCAP, Kv::Bad) => k.run_cap = 0,
                (K_MAXF, Kv::Val(x)) => k.max_fills = n(x), (K_MAXF, Kv::Bad) => k.max_fills = 0,
                (K_PROBEN, Kv::Val(x)) => k.probe_n = n(x) as u32, (K_PROBEN, Kv::Bad) => k.probe_n = old.probe_n,
                (K_SL1, Kv::Val(x)) => k.sl1 = Mode::parse(x.as_str().unwrap()).unwrap(), (K_SL1, Kv::Bad) => k.sl1 = old.sl1,
                (_, Kv::Val(x)) => k.cross = x.as_str() == Some("on"), (_, Kv::Bad) => k.cross = old.cross,
            }
        }
        if c.any && (k.mode != Mode::Off || !c.errs.is_empty()) { self.bh90.gbx.used = true; }
        if !self.bh90.gbx.used { self.bh90.gbx.k = k; return; }
        for (key, e) in &c.errs {
            self.bh90.gbx.ctl_errors += 1;
            self.gbx_out(false, serde_json::json!({"key": key, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip105: \"{key}\" REFUSED ({e}): the old value stays"));
        }
        // the lanes: every enabled gbx-bundle [[send]] entry that was built (once; none: said)
        if self.sh.f47.gbx.lanes.get().is_none() {
            let v: Vec<Lane> = ALL_PATHS.get().map(|p| p.list.iter().filter_map(|p| p.gbx.as_ref().map(|g| Lane { name: p.name.clone(), gbx: g.clone() })).collect()).unwrap_or_default();
            let _ = self.sh.f47.gbx.lanes.set(v);
        }
        let n_lanes = self.sh.f47.gbx.lanes().len();
        let was_eff = self.bh90.gbx.eff;
        // LIVE AND PROBE COME FROM A RUNNING LOG ONLY: at the run's first read, and from off, they are HELD whatever else is missing
        let want = k.mode;
        let risky = want == Mode::Live || want == Mode::Probe;
        // (the run's first read finds the part off: held like any other start that is not a running log)
        if risky && was_eff != want && was_eff != Mode::Log { self.bh90.gbx.held = true; }
        if !risky { self.bh90.gbx.held = false; self.bh90.gbx.said = None; }
        // (a probe goes on only while the key says probe: no further bundle of it leaves)
        if want != Mode::Probe { self.sh.f47.gbx.probe_go.store(false, Ordering::Release); }
        let mut m = want;
        if risky && was_eff != want {
            let why = if self.bh90.gbx.held { Some(format!("HELD: \"{}\" comes from a running log only (write \"log\", then \"{}\")", want.s(), want.s())) }
                else if want == Mode::Live { self.gbx_live_no(&k) } else { self.gbx_probe_no(&k) };
            if let Some(w) = why {
                m = Mode::Log;
                // (2nd review, D) A REFUSED LIVE OR PROBE IS HELD, whatever it was refused for: when the reason is gone, the next save
                // of the control file must not switch it on by itself. It takes "log", then the mode again
                self.bh90.gbx.held = true;
                if self.bh90.gbx.said.as_ref() != Some(&w) {
                    self.bh90.gbx.ctl_errors += 1;
                    self.gbx_out(false, serde_json::json!({"key": K_MODE, "err": w, "kept": "log", "asked": want.s(), "held": self.bh90.gbx.held, "path": path}),
                        format!("  PRESEND LIVE LEDGER MODES dip105: \"{K_MODE}\": \"{}\" is REFUSED ({w}): {NAME} runs as LOG", want.s()));
                    self.bh90.gbx.said = Some(w);
                }
            } else { self.bh90.gbx.said = None; }
        } else if risky && was_eff == Mode::Live && want == Mode::Live {
            // live goes on: its money keys may have changed under it (a key taken out, a cap now under what is spent)
            if let Some(w) = self.gbx_live_no(&k) { self.bh90.gbx.k = k.clone(); self.gbx_back("keys", w, false); m = Mode::Log; }
        }
        if m != Mode::Off && n_lanes == 0 && was_eff == Mode::Off {
            self.gbx_out(false, serde_json::json!({"key": K_MODE, "err": "no gbx-bundle path", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip105: {NAME} has no lane: no enabled [[send]] entry of kind gbx-bundle was built (nothing is made)"));
        }
        let was = (was_eff, old.clone());
        let was_sl1 = self.gbx_sl1(k.sl1, path);
        self.bh90.gbx.k = k.clone();
        self.bh90.gbx.eff = m;
        self.gbx_room();
        self.sh.f47.gbx.set(&k, m);
        // (the run's journal is read for earlier GBX records when the part first runs, at log: off the main loop; only when the caps
        // file is not there)
        if m != Mode::Off && self.bh90.gbx.caps.is_none() {
            if let Some(p) = self.bh90.gbx.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.gbxcaps"))) { self.gbx_journal_read(&p); }
        }
        // the helpers start with the part's first use (they sleep while it is off; the token's keeper asks only while live)
        if m != Mode::Off && !self.bh90.gbx.helpers && n_lanes > 0 {
            if let Some(h) = self.bh90.gbx.rt.clone().or_else(|| tokio::runtime::Handle::try_current().ok()) {
                self.bh90.gbx.helpers = true;
                h.spawn(keep_book(self.sh.clone()));
                for (i, l) in self.sh.f47.gbx.lanes().iter().enumerate() {
                    let (sh, tx, name) = (self.sh.clone(), self.sh.f47.gbx.ev_tx.clone(), l.name.clone());
                    h.spawn(l.gbx.clone().keep_token(self.sh.f47.gbx.stop.clone(), move || sh.f47.gbx.mode.load(Ordering::Relaxed) == 2,
                        move |ok, how| { let _ = tx.send(serde_json::json!({"ev": "gbx_token", "ok": ok, "lane": name, "i": i, "how": how, "t": arbx::feeds::clock::now_ns()})); }));
                }
            }
        }
        if m == Mode::Probe && was_eff != Mode::Probe { self.gbx_probe_start(&k); }
        if was == (m, k.clone()) && was_sl1 == self.bh90.gbx.sl1 { return; }
        self.bh90.gbx.ctl_changes += 1;
        let caps = self.bh90.gbx.caps.clone();
        let how = match m { Mode::Off => "OFF: nothing is made".to_string(), Mode::Log => "LOG: every GBX try is built and recorded, NEVER sent".to_string(), Mode::Probe => format!("PROBE: {} bundle(s) that can only fail", k.probe_n),
            Mode::Live => format!("LIVE: copies are SENT | at most {} fills ({} so far) and {:.6} SOL of priority fees ({:.6} so far) in this run", k.max_fills, caps.as_ref().map_or(0, |c| c.fills), k.run_cap as f64 / 1e9, caps.as_ref().map_or(0, |c| c.fees) as f64 / 1e9) };
        let lanes: Vec<serde_json::Value> = self.sh.f47.gbx.lanes().iter().map(|l| serde_json::json!({"lane": l.name, "region": l.gbx.region(), "key": l.gbx.pubkey(), "per_sec": l.gbx.limiter.per_sec(), "host": l.gbx.host, "local": l.gbx.local})).collect();
        let mut j = serde_json::json!({"dip105": {K_MODE: m.s(), "asked": k.mode.s(), "held": self.bh90.gbx.held, K_FEE: k.fee, K_CAP: k.cap, K_TRIES: k.tries, K_AGE: k.age_s, K_REFRESH: k.refresh_s, K_CROSS: if k.cross { "on" } else { "off" },
            K_RUNCAP: k.run_cap as f64 / 1e9, K_MAXF: k.max_fills, K_PROBEN: k.probe_n, "lanes": lanes, "caps": caps.as_ref().map(|c| serde_json::json!({"fills": c.fills, "fees": c.fees, "sent": c.sent, "failed": c.failed, "probes": c.probes, "start": c.starts}))},
            "was": {"dip105": {K_MODE: was.0.s()}}, "path": path});
        // dip112 (nothing of it without the key)
        let sl1 = if self.bh90.gbx.sl1 == Mode::Off && was_sl1 == Mode::Off { String::new() } else {
            j["dip105"][K_SL1] = self.bh90.gbx.sl1.s().into(); if was_sl1 != self.bh90.gbx.sl1 { j["was"]["dip105"][K_SL1] = was_sl1.s().into(); }
            format!(" | SELLER's tries: {}", match self.bh90.gbx.sl1 { Mode::Off => "no copies any more", Mode::Log => "copies built and recorded, NEVER sent", _ => "copies as the others'" })
        };
        self.gbx_out(true, j, format!("  PRESEND LIVE LEDGER MODES dip105: {NAME} {how}{sl1} | {} lane(s): {} | fee {} lamports (the plan's \"gbx_fee\" first), at most {} a try | {} a window and slot | list at most {} s old, asked every {} s | other regions' lanes {} ({path})",
            n_lanes, self.sh.f47.gbx.lanes().iter().map(|l| format!("{} [{} {}/s]", l.name, l.gbx.region(), l.gbx.limiter.per_sec())).collect::<Vec<_>>().join(", "),
            if k.fee > 0 { k.fee.to_string() } else { "none by key".into() }, k.cap, k.tries, k.age_s, k.refresh_s, if k.cross { "may carry" } else { "never carry" }));
    }
    /// dip112 "gbx_sl1": its live comes from a running log only, as every live. -> what ran before
    fn gbx_sl1(&mut self, want: Mode, path: &str) -> Mode {
        let x = &mut self.bh90.gbx;
        let was = x.sl1;
        if want != Mode::Live { x.sl1_held = false; } else if was == Mode::Off { x.sl1_held = true; }
        let run = if want == Mode::Live && x.sl1_held { Mode::Log } else { want };
        x.sl1 = run;
        self.sh.f47.gbx.sl1.store(match run { Mode::Live => 2, Mode::Log => 1, _ => 0 }, Ordering::Release);
        if want == Mode::Live && run == Mode::Log && was == Mode::Off {
            self.bh90.gbx.ctl_errors += 1;
            self.gbx_out(false, serde_json::json!({"key": K_SL1, "err": "HELD", "kept": "log", "asked": "live", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip105: \"{K_SL1}\": \"live\" is HELD at log (it comes from a running log only: write \"log\", then \"live\")"));
        }
        was
    }
    /// BACK TO LOG, HELD (a cap reached, a failed landing, money keys gone): the sender's switch at once, a record, a line, an alert
    fn gbx_back(&mut self, why: &'static str, what: String, critical: bool) {
        self.bh90.gbx.eff = Mode::Log; self.bh90.gbx.held = true;
        self.sh.f47.gbx.mode.store(1, Ordering::Release);
        let c = self.bh90.gbx.caps.clone().unwrap_or_default();
        self.rec(serde_json::json!({"ev": "gbx_budget", "why": why, "what": what, "fills": c.fills, "fees": c.fees, "failed": c.failed, "limits": {K_MAXF: self.bh90.gbx.k.max_fills, K_RUNCAP: self.bh90.gbx.k.run_cap}, "t": arbx::feeds::clock::now_ns()}));
        self.gbx_out(true, serde_json::json!({"dip105": {K_MODE: "log", "held": true, "why": why}, "was": {"dip105": {K_MODE: "live"}}}), format!("  {NAME} BACK TO LOG, HELD ({why}: {what}): no more bundle is sent (a position still exits as always; a copy already out can still land in its slot)"));
        self.alert(if critical { arbx::alerts::Level::Critical } else { arbx::alerts::Level::Warning }, "dip_gbx", why, if critical { "🛑" } else { "⏸️" },
            if critical { "GBX STOPPED: a GBX-priced transaction FAILED on chain" } else { "GBX back to LOG" }, arbx::alerts::format::Body::new().kv("why", why.to_string()).kv("what", what));
    }
    /// A COPY IS REGISTERED (the tries' drain hands every copy here): into the book, with what the sender put among what is out for it
    pub(super) fn gbx_reg(&mut self, a: &Att) {
        if self.bh90.gbx.copies.contains_key(&a.sig) { return; }
        let held = self.sh.f47.gbx.open.lock().unwrap_or_else(|e| e.into_inner()).new.remove(&a.sig);
        // (a copy the sender put nothing out for is a test's own; without a noted fee it is taken at the fee the keys name)
        let k = &self.bh90.gbx.k;
        let prio = held.map_or_else(|| ps43_b::tier_fail_fee(&a.sig).map_or(k.fee.min(k.cap), |f| f.saturating_sub(5_000)), |h| h.1);
        if self.bh90.gbx.copies.is_empty() {
            // (the book's own feed clock starts where the executed feed stands, never ahead of the main loop's own slot)
            let e = self.sp63.exec_slot.min(self.sh.slot.load(Ordering::Relaxed));
            let x = &mut self.bh90.gbx;
            if e > x.exec { x.exec = e; }
            x.feed_at = x.exec;
        }
        self.bh90.gbx.copies.insert(a.sig, Copy { w: a.w, mint: a.mint, slot: a.slot, deadline: a.deadline, prio, st: C_OUT, open: held.is_some(), held: held.is_some(), n: a.n, path: a.path.clone(), ask: 0, fin: false, ghost: false, born: Instant::now() });
        self.bh90.gbx.cq_open.push_back(a.sig); self.bh90.gbx.cq_hold.push_back(a.sig);
        // (into the caps file: the newest copy's slot, and this copy among those that are out)
        if let Some(c) = self.bh90.gbx.caps.as_mut() { if a.slot > c.last { c.last = a.slot; } self.gbx_caps_save(); }
    }
    /// an executed transaction of slot `slot` came from the feed while the engine's own slot clock stood at `engine`: the book's feed
    /// clock. A slot AHEAD of the engine's clock is not taken (2nd review, A: one wrong slot far ahead must not move the book)
    #[inline]
    pub(super) fn gbx_feed(&mut self, slot: u64, engine: u64) { let x = &mut self.bh90.gbx; if slot > x.exec && slot <= engine + 2 { x.exec = slot; } }
    /// THE FEED HAD A GAP (it is silent, it skipped ahead, or the watchdog says it is blind): every copy in the book that was never seen
    /// landed must be ASKED FOR ON CHAIN before its fee is given back
    pub(super) fn gbx_gap(&mut self, why: &'static str) {
        let x = &mut self.bh90.gbx;
        if x.copies.is_empty() { return; }
        x.gaps += 1;
        x.ask_gen += 1;
        x.gap_mark = Some(Instant::now());
        let (g, q, mut n) = (x.gaps, x.ask_gen, 0u32);
        for c in x.copies.values_mut().filter(|c| c.st == C_OUT || c.st == C_DROPPED) { c.ask = q; n += 1; }
        x.ask_next = None;
        if n > 0 { self.rec(serde_json::json!({"ev": "gbx_gap", "why": why, "n": g, "copies": n, "exec_slot": self.bh90.gbx.exec, "slot": self.sh.cur_slot(), "t": arbx::feeds::clock::now_ns()})); }
    }
    /// THE BOOK'S OWN SWEEP. Its clock is the SMALLER of the executed feed's own newest slot and the engine's slot clock: with the feed
    /// late or down nothing is given back, so nothing new goes out. Under both slot clocks stands a floor in real time (SLOT_WALL_MS):
    /// a wrong slot far ahead, on one clock or on both, gives nothing back early. A copy whose
    /// deadline + 3 that clock has passed can no longer FILL unseen: its window's place is given back. A copy HOLD slots old can no
    /// longer land at all: THE CHAIN IS ASKED FOR IT, and only when the chain does not know its signature does it leave the book and
    /// give its fee back
    pub(super) fn gbx_sweep(&mut self, engine: u64) {
        let (exec, feed_at) = (self.bh90.gbx.exec, self.bh90.gbx.feed_at);
        let now = exec.min(engine);
        // a gap: the feed is more than GAP slots behind the engine's clock (asked again every 10 s while it lasts), or it has just
        // come forward by more than GAP slots at once
        let (behind, jumped) = (engine > exec + GAP, exec > feed_at + GAP);
        self.bh90.gbx.feed_at = exec;
        if jumped || (behind && self.bh90.gbx.gap_mark.is_none_or(|t| t.elapsed() > Duration::from_secs(10))) { self.gbx_gap(if jumped { "the executed feed skipped ahead" } else { "the executed feed is behind" }); }
        let (x, g) = (&mut self.bh90.gbx, &self.sh.f47.gbx);
        let mut moved = false;
        // (the floor in real time: see SLOT_WALL_MS. Asked only for a copy whose slots have passed)
        let wall = x.slot_wall;
        let young = |c: &Copy, slots: u64| !wall.is_zero() && c.born.elapsed() < wall * slots.min(HOLD) as u32;
        while let Some(sig) = x.cq_open.front().copied() {
            match x.copies.get_mut(&sig) {
                Some(c) if now <= c.deadline + 3 => break,
                Some(c) if young(c, (c.deadline + 4).saturating_sub(c.slot.min(c.deadline))) => break,
                // (the feed had a gap while it was out: its window may have filled unseen: the chain is asked first)
                Some(c) if c.ask > 0 && (c.st == C_OUT || c.st == C_DROPPED) => break,
                Some(c) => release(g, c, true, false),
                None => {}
            }
            x.cq_open.pop_front();
        }
        // HOLD slots old: BEFORE A COPY THAT WAS NEVER SEEN LANDED LEAVES THE BOOK AND ITS FEE IS GIVEN BACK, THE CHAIN IS ASKED FOR ITS
        // SIGNATURE, always: its blockhash is dead by now, so what the chain says is final. The feed is not trusted to have shown a
        // failed landing (a feed can hide one without any gap). Every copy that is due is marked in one go (one read for all)
        let mut q = 0u64;
        for sig in x.cq_hold.iter() {
            let Some(c) = x.copies.get_mut(sig) else { continue };
            if now <= c.slot + HOLD || young(c, HOLD) { break; }
            if (c.st == C_OUT || c.st == C_DROPPED) && !c.fin { if q == 0 { x.ask_gen += 1; q = x.ask_gen; } c.fin = true; c.ask = q; }
        }
        while let Some(sig) = x.cq_hold.front().copied() {
            match x.copies.get_mut(&sig) {
                Some(c) if now <= c.slot + HOLD || young(c, HOLD) => break,
                Some(c) if c.ask > 0 && (c.st == C_OUT || c.st == C_DROPPED) => break,
                Some(c) => { moved |= c.held || c.ghost; release(g, c, true, true) }
                None => {}
            }
            x.cq_hold.pop_front();
            x.copies.remove(&sig);
        }
        if x.copies.is_empty() && x.wfill.len() > 4_096 { x.wfill.clear(); }
        if moved { self.gbx_caps_save(); }
    }
    /// THE CHAIN IS ASKED for every copy marked for it (one read at a time, off the main loop; again 2 s after an answer, 5 s after a
    /// read that failed)
    fn gbx_ask(&mut self) {
        let x = &self.bh90.gbx;
        if x.ask_out.is_some_and(|t| t.0.elapsed() < Duration::from_secs(20)) || x.ask_next.is_some_and(|t| Instant::now() < t) { return; }
        let sigs: Vec<[u8; 64]> = x.copies.iter().filter(|(_, c)| c.ask > 0 && (c.st == C_OUT || c.st == C_DROPPED)).map(|(s, _)| *s).take(200).collect();
        if sigs.is_empty() { return; }
        let Some(h) = x.rt.clone().or_else(|| tokio::runtime::Handle::try_current().ok()) else { return };
        let (reader, ctx, rpc, tx, gap) = (x.probe.reader.clone(), x.probe.ctx.clone(), self.rpc.clone(), self.sh.f47.gbx.ev_tx.clone(), x.ask_gen);
        self.bh90.gbx.ask_out = Some((Instant::now(), gap));
        h.spawn(async move {
            let st = match reader { Some(r) => r(&sigs, true).1.map(|v| (ctx.map_or(Some(u64::MAX), |f| f()), v)), None => chain_status(&rpc, &sigs).await };
            let _ = tx.send(serde_json::json!({"ev": "gbx_chain", "gap": gap, "n": sigs.len(), "read_ok": st.is_some(), "ctx_slot": st.as_ref().and_then(|v| v.0),
                "status": st.map(|v| v.1.iter().zip(&sigs).map(|(x, s)| serde_json::json!({"sig": bs58::encode(s).into_string(), "slot": x.map(|x| x.0), "succeeded": x.map(|x| x.1)})).collect::<Vec<_>>()), "t": arbx::feeds::clock::now_ns()}));
        });
    }
    /// the chain's answer for the copies asked for
    fn gbx_chain(&mut self, j: &serde_json::Value) {
        let gap = self.bh90.gbx.ask_out.take().map_or(0, |t| t.1);
        let Some(st) = j["status"].as_array() else {
            let x = &mut self.bh90.gbx;
            x.asks.1 += 1; x.ask_fail += 1; x.ask_next = Some(Instant::now() + Duration::from_secs(5));
            if x.ask_fail == 1 || x.ask_fail % 12 == 0 { let n = x.ask_fail; self.line(format!("  {NAME}: the chain could NOT be asked for the copies that were out while the feed had a gap ({n} reads failed in a row): their fees stay held against the cap until it can")); }
            return;
        };
        { let x = &mut self.bh90.gbx; x.asks.0 += 1; x.ask_fail = 0; x.ask_next = Some(Instant::now() + Duration::from_secs(2)); }
        // (the slot of the node that answered, and a copy HOLD slots old whose "not known" it could not vouch for)
        let (ctx, mut old) = (j["ctx_slot"].as_u64(), None::<u64>);
        for e in st {
            let Some(sig) = e["sig"].as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|b| <[u8; 64]>::try_from(b).ok()) else { continue };
            match (e["slot"].as_u64(), e["succeeded"].as_bool()) {
                // the chain does not know it: it has not landed (a gap that came after this question asks again). dip109: ONLY FROM A NODE THAT IS
                // FAR ENOUGH (`final_no`): else the question stands, everything of the copy stays held, and it is put again in 2 s
                (None, _) => if let Some(c) = self.bh90.gbx.copies.get_mut(&sig) { if c.ask <= gap { if final_no(ctx, c.slot) { c.ask = 0; } else if c.fin { old = old.max(Some(c.slot)); } } },
                (Some(slot), Some(true)) => self.gbx_chain_fill(sig, slot),
                (Some(slot), _) => {
                    // IT LANDED FAILED AND THE FEED NEVER SHOWED IT: the alarm; its fee into the run's own books too
                    let Some(fee) = self.bh90.gbx.copies.get(&sig).filter(|c| c.st == C_OUT || c.st == C_DROPPED).map(|c| c.prio + 5_000) else { continue };
                    self.st.fees += fee;
                    self.fee_add(arbx::feeds::clock::now_ns(), fee);
                    self.gbx_failed_sig(sig, None, fee, "chain_read", slot);
                }
            }
        }
        // a copy past its life and a node that is not there yet: OUR READ NODE IS BEHIND: said, and again every 30 answers
        let x = &mut self.bh90.gbx;
        x.ask_old = if old.is_some() { x.ask_old + 1 } else { 0 };
        if let Some(s) = old.filter(|_| x.ask_old % 30 == 1) {
            self.line(format!("  {NAME}: the node that answers our reads is BEHIND (it stands at slot {}; a copy of slot {s} needs {}): its \"not known\" is not taken; the fees stay held against the cap and it is asked again", ctx.map_or("?".into(), |c| c.to_string()), s + BH_LIFE));
        }
    }
    /// a copy the feed never showed landed is still in the book (out, or swept as dropped): a landing of it that comes NOW is new, however
    /// late (the tries' own book calls it done since its sweep)
    pub fn gbx_unlanded(&self, sig: &[u8; 64]) -> bool { self.bh90.gbx.copies.get(sig).is_some_and(|c| c.st == C_OUT || c.st == C_DROPPED) }
    /// A FILL THROUGH A GBX COPY (the fill itself is booked as any fill by the caller): counted ONCE, whenever it is seen (in time, after
    /// the tries' sweep, by a status read): the run's caps, its part of the fill's record
    pub(super) fn gbx_fill(&mut self, att: &Att, fee: u64, slot: u64) {
        // (the chain's fee of the transaction; a feed that gave none: the fee noted at its signing)
        let fee = if fee > 5_000 { fee } else { ps43_b::tier_fail_fee(&att.sig).unwrap_or(fee) };
        let prio = fee.saturating_sub(5_000);
        match self.bh90.gbx.copies.get_mut(&att.sig) {
            Some(c) if c.st == C_FILLED => return,
            Some(c) => { if c.st == C_DROPPED { self.bh90.gbx.dropped = self.bh90.gbx.dropped.saturating_sub(1); } c.st = C_FILLED; c.ask = 0; }
            None => if self.bh90.gbx.fills.contains_key(&att.sig) { return; },
        }
        // (2nd review, C) THE ROOM IS LOWERED FIRST; only then is what the copy held given back: the sender never sees the place free
        // while the fill is not yet counted
        self.gbx_count_fill(att.w, prio);
        if let Some(c) = self.bh90.gbx.copies.get_mut(&att.sig) { release(&self.sh.f47.gbx, c, true, true); }
        let (k, c) = (self.bh90.gbx.k.clone(), self.bh90.gbx.caps.clone().unwrap_or_default());
        let j = serde_json::json!({"lane": att.path, "fee": prio, "n": c.fills, "fees": c.fees, "of": [k.max_fills, k.run_cap]});
        self.bh90.gbx.fills.insert(att.sig, j.clone());
        self.rec(serde_json::json!({"ev": "gbx_fill", "w": att.w, "n": att.n, "mint": b58(&att.mint), "sig": bs58::encode(&att.sig).into_string(), "slot": slot, "lane": att.path, "fee": prio, "tx_fee": fee,
            "fills": c.fills, "fees": c.fees, "limits": {K_MAXF: k.max_fills, K_RUNCAP: k.run_cap}, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  {NAME} FILL {} through {} (slot {slot}): priority fee {:.6} SOL | this run {} of {} fills, {:.6} of {:.6} SOL", b58(&att.mint), att.path, prio as f64 / 1e9, c.fills, k.max_fills, c.fees as f64 / 1e9, k.run_cap as f64 / 1e9));
        self.gbx_caps_check();
    }
    /// a fill ONLY THE CHAIN shows (asked after a gap of the feed): counted in the caps; the tokens are the orphan read's to find and sell
    fn gbx_chain_fill(&mut self, sig: [u8; 64], slot: u64) {
        let Some((w, prio, ghost)) = self.bh90.gbx.copies.get_mut(&sig).filter(|c| c.st == C_OUT || c.st == C_DROPPED).map(|c| { c.ask = 0; (c.w, c.prio, c.ghost) }) else { return };
        if let Some(c) = self.bh90.gbx.copies.get_mut(&sig) { if c.st == C_DROPPED && !ghost { self.bh90.gbx.dropped = self.bh90.gbx.dropped.saturating_sub(1); } c.st = C_FILLED; }
        // (a ghost's fee was counted as paid at the start and its window is another engine's: its fill is one fill more of the run)
        if ghost { self.bh90.gbx.caps.get_or_insert_with(Default::default).fills += 1; self.gbx_room(); self.gbx_caps_save(); } else { self.gbx_count_fill(w, prio); }
        if let Some(c) = self.bh90.gbx.copies.get_mut(&sig) { release(&self.sh.f47.gbx, c, true, true); }
        let (k, c) = (self.bh90.gbx.k.clone(), self.bh90.gbx.caps.clone().unwrap_or_default());
        self.rec(serde_json::json!({"ev": "gbx_fill", "w": w, "sig": bs58::encode(&sig).into_string(), "slot": slot, "from": "chain_read", "ghost": ghost, "fee": prio, "tx_fee": prio + 5_000, "fills": c.fills, "fees": c.fees,
            "limits": {K_MAXF: k.max_fills, K_RUNCAP: k.run_cap}, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  {NAME} FILL ONLY THE CHAIN SHOWS ({} in slot {slot}; the feed had a gap): counted | this run {} of {} fills, {:.6} of {:.6} SOL (its tokens: the orphan read finds and sells them)", bs58::encode(&sig).into_string(), c.fills, k.max_fills, c.fees as f64 / 1e9, k.run_cap as f64 / 1e9));
        self.gbx_caps_check();
    }
    /// one fill of window `w` into the run's counts (a window fills once: a fill counted for it before, from an orphan read whose buy was
    /// not known, becomes this one: its fee is put right, the count stays). THE SENDER'S ROOM IS LOWERED HERE
    fn gbx_count_fill(&mut self, w: u64, prio: u64) {
        let was = self.bh90.gbx.wfill.insert(w, prio);
        let c = self.bh90.gbx.caps.get_or_insert_with(Default::default);
        match was { Some(old) => c.fees = c.fees.saturating_sub(old) + prio, None => { c.fills += 1; c.fees += prio; } }
        self.gbx_room();
        self.gbx_caps_save();
    }
    /// a cap reached while live: back to log, held
    fn gbx_caps_check(&mut self) {
        if self.bh90.gbx.eff != Mode::Live { return; }
        let (k, c) = (self.bh90.gbx.k.clone(), self.bh90.gbx.caps.clone().unwrap_or_default());
        if c.fills >= k.max_fills { self.gbx_back(K_MAXF, format!("{} fills of {}", c.fills, k.max_fills), false); }
        else if c.fees + k.fee.min(k.cap) > k.run_cap { self.gbx_back(K_RUNCAP, format!("{:.6} SOL of fees paid: one more fill of {:.6} does not fit under {:.6}", c.fees as f64 / 1e9, k.fee.min(k.cap) as f64 / 1e9, k.run_cap as f64 / 1e9), false); }
    }
    /// A FILL NOBODY SAW (review 3): tokens in our account with no position, found by a read (`orphan`): its buy is not known. If a GBX
    /// copy of that window (no window named: of that coin) could have been the buy (it is in the book and was never seen landed), the
    /// fill IS COUNTED as GBX's, at the dearest such copy's fee: the caps may count one fill too many, never one too few.
    /// (2nd review, B) THE COPY ITSELF STAYS WHAT IT WAS: not seen landed. Its window's place is given back (the window has filled), its
    /// fee stays held, and a landing of it that comes later, above all a FAILED one, is handled as any: the alarm is not muted
    pub(super) fn gbx_orphan(&mut self, w: u64, mint: &Pk, slot: u64) {
        let Some((sig, cw, prio)) = self.bh90.gbx.copies.iter().filter(|(_, c)| !c.ghost && (c.st == C_OUT || c.st == C_DROPPED) && if w > 0 { c.w == w } else { c.mint == *mint })
            .max_by_key(|(s, c)| (c.prio, **s)).map(|(s, c)| (*s, c.w, c.prio)) else { return };
        if self.bh90.gbx.wfill.contains_key(&cw) { return; }
        self.gbx_count_fill(cw, prio);
        let g = &self.sh.f47.gbx;
        for c in self.bh90.gbx.copies.values_mut().filter(|c| !c.ghost && c.w == cw) { release(g, c, true, false); }
        let (k, c) = (self.bh90.gbx.k.clone(), self.bh90.gbx.caps.clone().unwrap_or_default());
        self.rec(serde_json::json!({"ev": "gbx_fill", "w": cw, "mint": b58(mint), "sig": bs58::encode(&sig).into_string(), "slot": slot, "assumed": true, "from": "orphan", "fee": prio, "tx_fee": prio + 5_000,
            "fills": c.fills, "fees": c.fees, "limits": {K_MAXF: k.max_fills, K_RUNCAP: k.run_cap}, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  {NAME} FILL COUNTED for the orphan {} (w{cw}): its buy was not seen and a GBX copy of that window was out: counted as GBX's at {:.6} SOL | this run {} of {} fills, {:.6} of {:.6} SOL",
            b58(mint), prio as f64 / 1e9, c.fills, k.max_fills, c.fees as f64 / 1e9, k.run_cap as f64 / 1e9));
        self.gbx_caps_check();
    }
    /// THE ALARM: a GBX copy was seen FAILED in a block, at any time while it is in the book. It landed outside its bundle and paid its
    /// fee, which counts against the run's fee cap. GBX stops for the run
    pub(super) fn gbx_failed(&mut self, att: &Att, fee: u64, res: &str, slot: u64) { self.gbx_failed_sig(att.sig, Some(att), fee, res, slot) }
    /// ... `att` None: a landing found without the try's own entry (asked on chain after a gap; a copy of the engine before a restart)
    pub(super) fn gbx_failed_sig(&mut self, sig: [u8; 64], att: Option<&Att>, fee: u64, res: &str, slot: u64) {
        let mut ghost = false;
        let b = match self.bh90.gbx.copies.get_mut(&sig) {
            Some(c) if c.st == C_FAILED => return,
            Some(c) => { if c.st == C_DROPPED && !c.ghost { self.bh90.gbx.dropped = self.bh90.gbx.dropped.saturating_sub(1); } c.st = C_FAILED; c.ask = 0; ghost = c.ghost; Some((c.w, c.n, c.mint, c.path.clone(), c.slot)) }
            None => None,
        };
        let (w, n, mint, path, for_slot) = match (att, b) { (Some(a), _) => (a.w, a.n, a.mint, a.path.clone(), a.slot), (None, Some(b)) => b, (None, None) => return };
        let c = self.bh90.gbx.caps.get_or_insert_with(Default::default);
        // (a ghost's fee was counted as paid when this engine started)
        c.failed += 1; if !ghost { c.fees += fee.saturating_sub(5_000); }
        let (nf, fees) = (c.failed, c.fees);
        // (2nd review, C) the room is lowered first; then what the copy held is given back
        self.gbx_room();
        if let Some(c) = self.bh90.gbx.copies.get_mut(&sig) { release(&self.sh.f47.gbx, c, true, true); }
        self.gbx_caps_save();
        self.rec(serde_json::json!({"ev": "gbx_failed", "w": w, "n": n, "mint": b58(&mint), "sig": bs58::encode(&sig).into_string(), "slot": slot, "sent_for_slot": for_slot, "lane": path, "res": res, "tx_fee": fee, "failed": nf, "fees": fees, "ghost": ghost, "t": arbx::feeds::clock::now_ns()}));
        self.gbx_back("failed_on_chain", format!("{} landed FAILED in slot {slot} ({res}; it was for slot {for_slot}{}) and paid {:.6} SOL: a bundle's transaction outside its bundle", bs58::encode(&sig).into_string(), if ghost { ", sent by the engine before the restart" } else { "" }, fee as f64 / 1e9), true);
    }
    /// A COPY'S END IN THE TRIES' OWN BOOK (`resolve` hands every copy here): its window's count, so the window can close; never the lanes'
    /// / clients' tables. A copy that did not show in a block by then counts as dropped with its bundle (what a copy normally ends as):
    /// GBX's own count, not an unseen try. It stays in GBX's book: a landing that comes later is still handled
    pub(super) fn gbx_resolved(&mut self, att: &Att, res: &str) {
        if let Some(w) = self.wins.get_mut(&att.w) { w.resolved += 1; }
        if res != "unseen" { *self.st.landed.entry(res.to_string()).or_default() += 1; return; }
        match self.bh90.gbx.copies.get_mut(&att.sig) { Some(c) if c.st == C_OUT => { c.st = C_DROPPED; self.bh90.gbx.dropped += 1; } Some(_) => {} None => self.bh90.gbx.dropped += 1 }
    }
    /// a fill's record gets its GBX part
    pub(super) fn gbx_rec(&mut self, v: &mut serde_json::Value) {
        if self.bh90.gbx.fills.is_empty() || v["ev"] != "presend_live_fill" { return; }
        let Some(sig) = v["sig"].as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|b| <[u8; 64]>::try_from(b).ok()) else { return };
        if let Some(j) = self.bh90.gbx.fills.get(&sig) { v["gbx"] = j.clone(); }
    }

    // ---- the probe ----
    /// build the probe's transactions (they can only fail), count them in the caps file, hand them to a task: the wallet's balance read,
    /// the login, one bundle each for the next connected slot of the lane's region, PROBE_WATCH of waiting, then the chain is asked for every
    /// signature and the balance is read again
    fn gbx_probe_start(&mut self, k: &Keys) {
        let built = (|| -> std::result::Result<Vec<(Vec<u8>, [u8; 64])>, &'static str> {
            let guard = self.bh90.gbx.probe.guard.or_else(|| SLOT_GUARD.get().map(|g| g.0)).ok_or("no slot guard")?;
            let bh = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, _, _)| h).ok_or("no blockhash")?;
            let base = self.bh90.gbx.caps.as_ref().map_or(0, |c| c.probes) as u32;
            let mut txs = Vec::new();
            for i in 0..k.probe_n {
                let ixs = gbx::probe_ixs(guard_ix_enc(guard, 1), base + i);
                // (the shape is checked on the finished list: a list that is more than a probe is never signed)
                if !gbx::probe_ok(&ixs) { return Err("its instruction list is not a probe's"); }
                let m = build::compile_v0(self.user, &ixs, bh, &[], &[]).map_err(|_| "it does not compile")?;
                let raw = build::sign(&m, &self.key);
                let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
                txs.push((raw, sig));
            }
            Ok(txs)
        })();
        let h = self.bh90.gbx.rt.clone().or_else(|| tokio::runtime::Handle::try_current().ok());
        let (txs, h) = match (built, h) {
            (Ok(t), Some(h)) => (t, h),
            (b, _) => {
                self.line(format!("  {NAME} PROBE not started ({}): nothing was sent; {NAME} is back at LOG, held", b.err().unwrap_or("no runtime")));
                self.bh90.gbx.eff = Mode::Log; self.bh90.gbx.held = true;
                return;
            }
        };
        if let Some(c) = self.bh90.gbx.caps.as_mut() { c.probes += k.probe_n as u64; }
        // THE PROBES' COUNT IS IN THE FILE BEFORE A BUNDLE LEAVES. The main loop does not wait for the write (2nd review, 9): it hands
        // the counts to the writer and the writer's answer to the probe's own task, which waits for it before anything else
        let Ok(written) = self.gbx_caps_put() else { self.bh90.gbx.eff = Mode::Log; self.bh90.gbx.held = true; return };
        let p = &mut self.bh90.gbx.probe;
        (p.on, p.sigs, p.n, p.ok, p.at, p.runs) = (true, txs.iter().map(|t| (t.1, 0)).collect(), k.probe_n, 0, Some(Instant::now()), p.runs + 1);
        let (watch, reader, ctx) = (p.watch.unwrap_or(PROBE_WATCH), p.reader.clone(), p.ctx.clone());
        let lane = &self.sh.f47.gbx.lanes()[0];
        let (cl, name, sh, tx, rpc, user) = (lane.gbx.clone(), lane.name.clone(), self.sh.clone(), self.sh.f47.gbx.ev_tx.clone(), self.rpc.clone(), self.user);
        let go = self.sh.f47.gbx.probe_go.clone();
        go.store(true, Ordering::Release);
        self.line(format!("  {NAME} PROBE: {} bundle(s) of one transaction that can only fail (compute budget + a slot deadline long past: no buy, no transfer), through {name}; 10,000 lamports each if one ever landed", k.probe_n));
        h.spawn(async move {
            let now = || arbx::feeds::clock::now_ns();
            let sigs: Vec<[u8; 64]> = txs.iter().map(|t| t.1).collect();
            let chain = |s: Vec<[u8; 64]>, end: bool| { let (reader, ctx, rpc) = (reader.clone(), ctx.clone(), rpc.clone()); async move { match reader { Some(r) => { let x = r(&s, end); (x.0, x.1.map(|v| (ctx.map_or(Some(u64::MAX), |f| f()), v))) } None => probe_chain(&rpc, &user, &s).await } } };
            // (the write of the probes' count: waited for HERE, off the main loop, at most 2 s; not written = nothing is sent)
            let counted = match written { None => true, Some(rx) => tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)).await.unwrap_or(false) };
            let bal0 = chain(Vec::new(), false).await.0;
            let t = Instant::now();
            let login = if !counted { Err("the probes' count could not be written into the caps file: nothing is sent".into()) }
                else if go.load(Ordering::Acquire) { cl.login(false).await.map_err(|e| arbx::rpc::scrub(&format!("{e:#}")).chars().take(300).collect::<String>()) } else { Err("stopped".into()) };
            let _ = tx.send(serde_json::json!({"ev": "gbx_probe_login", "ok": login.is_ok(), "how": login.as_ref().ok(), "err": login.as_ref().err(), "ms": (t.elapsed().as_secs_f64() * 1e6).round() / 1e3,
                "token_left_s": cl.token_left_s(unix_ms()), "lane": name, "key": cl.pubkey(), "host": cl.host, "balance_before": bal0, "t": now()}));
            let (mut accepted, mut last) = (0u32, 0u64);
            for (i, (raw, sig)) in txs.into_iter().enumerate() {
                let s58 = bs58::encode(&sig).into_string();
                let no = |code: &str| serde_json::json!({"ev": "gbx_probe", "i": i, "sig": s58, "ok": false, "code": code, "t": now()});
                if login.is_err() { let _ = tx.send(no("no_login")); continue; }
                // the next connected slot (this lane's region first), sent when it is 2 or 3 slots away; at most 45 s of waiting
                let (t0, region, mut target) = (Instant::now(), cl.region(), None);
                while t0.elapsed() < Duration::from_secs(45) && go.load(Ordering::Acquire) && !sh.stop.load(Ordering::Relaxed) {
                    let cur = sh.cur_slot();
                    if let Some(b) = sh.f47.gbx.book.get() { if let Some((s, v, r)) = b.next(cur + 2, Some(&region)).or_else(|| b.next(cur + 2, None)) { if s <= cur + 3 { target = Some((s, v.to_string(), r.to_string(), cur)); break; } } }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                if !go.load(Ordering::Acquire) { let _ = tx.send(no("stopped")); continue; }
                let Some((slot, val, reg, cur)) = target else { let _ = tx.send(no("no_connected_slot")); continue };
                let t1 = Instant::now();
                last = last.max(slot);
                let r = cl.send(gbx::request(&raw, slot, &[]), { let s = sh.clone(); move || s.cur_slot() }).await;
                let mut j = serde_json::json!({"ev": "gbx_probe", "i": i, "sig": s58, "slot": slot, "sent_in_slot": cur, "leader": val.chars().take(8).collect::<String>(), "region": reg, "lane": name, "bytes": raw.len(),
                    "ms": (t1.elapsed().as_secs_f64() * 1e6).round() / 1e3, "t": now()});
                match r { Ok(u) => { accepted += 1; j["ok"] = true.into(); j["uuid"] = u.into(); }
                    // (no answer in time: the bundle may have arrived all the same: the chain is asked for it too)
                    Err(e) => { j["ok"] = false.into(); j["code"] = e.code().into(); j["err"] = e.to_string().chars().take(300).collect::<String>().into(); } }
                let _ = tx.send(j);
            }
            // every bundle is out (or was not sent): wait past the life of the transactions' blockhash, then ASK THE CHAIN
            let t2 = Instant::now();
            if login.is_ok() { tokio::time::sleep(watch).await; }
            let (bal1, st) = chain(sigs.clone(), true).await;
            // (dip109: a "not known" of a node that has not reached the newest probe's slot + BH_LIFE is no answer: the verdict is then "unconfirmed", never "pass")
            let ctx = st.as_ref().and_then(|v| v.0);
            let read_ok = st.as_ref().is_some_and(|v| v.1.iter().all(|x| x.is_some()) || final_no(ctx, last));
            let _ = tx.send(serde_json::json!({"ev": "gbx_probe_chain", "accepted": accepted, "watched_s": t2.elapsed().as_secs(), "balance_before": bal0, "balance_after": bal1, "read_ok": read_ok, "ctx_slot": ctx,
                "status": st.map(|v| v.1.iter().zip(&sigs).map(|(x, s)| serde_json::json!({"sig": bs58::encode(s).into_string(), "slot": x.map(|x| x.0), "succeeded": x.map(|x| x.1)})).collect::<Vec<_>>()), "t": now()}));
        });
    }
    /// a transaction of our wallet on the FEED while a probe is watched: is it a probe's? (The feed shows a probe only if it carries every
    /// transaction of the wallet; the probe's own answer is the chain read at its end)
    pub(super) fn gbx_probe_seen(&mut self, a: &arbx::feeds::Arrival) {
        let Some(x) = self.bh90.gbx.probe.sigs.iter_mut().find(|x| x.0 == a.tx.sig) else { return };
        if x.1 != 0 { return; }
        x.1 = a.slot.max(1);
        let fee = a.exec.as_ref().map(|e| e.fee);
        self.rec(serde_json::json!({"ev": "gbx_probe_seen", "sig": bs58::encode(&a.tx.sig).into_string(), "slot": a.slot, "executed": a.executed, "tx_fee": fee, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  {NAME} PROBE SEEN IN A BLOCK (slot {}, {}): a bundle whose transaction fails was NOT dropped", a.slot, if a.executed == Some(true) { "it SUCCEEDED" } else { "failed, its fee is paid" }));
    }
    /// THE PROBE'S END: what the chain says about every probe signature, the balance before and after -> the result; back to log, held
    fn gbx_probe_end(&mut self, j: &serde_json::Value) {
        let p = &self.bh90.gbx.probe;
        if !p.on { return; }
        let (n, accepted) = (p.n, j["accepted"].as_u64().unwrap_or(0) as u32);
        let on_chain: Vec<(String, u64)> = j["status"].as_array().map(|a| a.iter().filter(|x| x["slot"].is_u64()).map(|x| (x["sig"].as_str().unwrap_or("").to_string(), x["slot"].as_u64().unwrap_or(0))).collect()).unwrap_or_default();
        let feed = p.sigs.iter().filter(|x| x.1 != 0).count();
        let read = j["read_ok"] == true;
        let verdict = if !on_chain.is_empty() || feed > 0 { "LANDED" } else if accepted == 0 { "not_sent" } else if !read { "unconfirmed" } else if accepted == n { "pass" } else { "partly_sent" };
        let (b0, b1) = (j["balance_before"].as_u64(), j["balance_after"].as_u64());
        let secs = p.at.map_or(0, |t| t.elapsed().as_secs());
        self.rec(serde_json::json!({"ev": "gbx_probe_result", "verdict": verdict, "n": n, "accepted": accepted, "on_chain": on_chain.len(), "seen_by_feed": feed, "chain_read": read, "status": j["status"], "watched_s": j["watched_s"],
            "balance_before": b0, "balance_after": b1, "balance_delta": b0.zip(b1).map(|(a, b)| b as i64 - a as i64), "took_s": secs, "t": arbx::feeds::clock::now_ns()}));
        let sol = |x: Option<u64>| x.map_or("not read".to_string(), |x| format!("{:.9}", x as f64 / 1e9));
        self.line(format!("  {NAME} PROBE RESULT: {verdict} | {accepted} of {n} bundle(s) accepted | the chain {} | wallet balance {} -> {} SOL (other trades of the run move it too) | {NAME} is back at LOG, held",
            if !read { "could NOT be asked: look the signatures up by hand".to_string() } else if on_chain.is_empty() { format!("knows none of the {n} signature(s) after {} s", j["watched_s"]) } else { format!("HAS {} of them: {}", on_chain.len(), on_chain.iter().map(|x| format!("{} in slot {}", x.0, x.1)).collect::<Vec<_>>().join(", ")) },
            sol(b0), sol(b1)));
        if verdict == "LANDED" {
            // (review 2) GBX put a failing transaction into a block: the same finding as a copy that landed failed. Counted in the caps
            // file (waited for): no live in this run, also after a restart
            let c = self.bh90.gbx.caps.get_or_insert_with(Default::default);
            c.failed += (on_chain.len().max(feed) as u64).max(1);
            c.fees += 5_000 * (on_chain.len().max(feed) as u64).max(1);
            // (not waited for: the count that decides is the one in memory; the writer's thread has it in a moment)
            self.gbx_room();
            self.gbx_caps_save();
            self.alert(arbx::alerts::Level::Critical, "dip_gbx", "probe_landed", "🛑", "GBX probe: a failing bundle LANDED in a block", arbx::alerts::format::Body::new().kv("on chain", on_chain.len().to_string()).kv("seen by the feed", feed.to_string()));
        }
        self.bh90.gbx.probe.on = false;
        self.sh.f47.gbx.probe_go.store(false, Ordering::Release);
        // (the key may have left "probe" meanwhile: then the mode it chose stays)
        if self.bh90.gbx.eff == Mode::Probe { self.bh90.gbx.eff = Mode::Log; self.bh90.gbx.held = true; self.sh.f47.gbx.mode.store(1, Ordering::Release); }
    }
    /// each pass of the main loop while the part has a control file or is used: the keys, the helpers' notes, the probe, the status
    pub(super) fn gbx_tick(&mut self) {
        self.gbx_ctl_check(false);
        if !self.bh90.gbx.used { return; }
        self.gbx_caps_bad();
        if self.bh90.gbx.eff == Mode::Live { if let Some(w) = self.gbx_beside() { self.gbx_back("beside", w, false); } }
        if !self.bh90.gbx.copies.is_empty() { self.gbx_ask(); }
        while let Ok(j) = self.sh.f47.gbx.ev_rx.try_recv() {
            let ok = j["ok"] == true;
            if j["ev"] == "gbx_leaders" {
                let first = self.bh90.gbx.reads == (0, 0) || (ok && self.bh90.gbx.last_err.is_some());
                if ok { self.bh90.gbx.reads.0 += 1; } else { self.bh90.gbx.reads.1 += 1; }
                let err = j["err"].as_str().map(str::to_string);
                // a line at the first read, at a failure after a good read, and when reads work again
                if ok && first { self.line(format!("  {NAME} connected list: {} validators, {} slots ({}) from {}", j["validators"], j["slots"], j["ahead"], j["lane"].as_str().unwrap_or(""))); }
                if !ok && self.bh90.gbx.last_err.is_none() { self.line(format!("  {NAME} connected list NOT read ({}): the old list stays and grows old", err.clone().unwrap_or_default())); }
                self.bh90.gbx.last_err = err;
            } else if j["ev"] == "gbx_answer" {
                if ok { self.bh90.gbx.answers.0 += 1; } else { self.bh90.gbx.answers.1 += 1; }
                if let Some(c) = self.bh90.gbx.caps.as_mut() { c.sent += 1; }
            } else if j["ev"] == "gbx_probe_login" {
                self.line(format!("  {NAME} PROBE login at {}: {} | wallet balance before: {}", j["host"].as_str().unwrap_or(""), if ok { format!("OK ({}, the token lives {} s)", j["how"].as_str().unwrap_or(""), j["token_left_s"]) } else { format!("REFUSED: {}", j["err"].as_str().unwrap_or("")) },
                    j["balance_before"].as_u64().map_or("not read".to_string(), |b| format!("{:.9} SOL", b as f64 / 1e9))));
            } else if j["ev"] == "gbx_probe_chain" {
                self.gbx_probe_end(&j);
            } else if j["ev"] == "gbx_chain" {
                self.gbx_chain(&j);
            } else if j["ev"] == "gbx_probe" {
                if ok { self.bh90.gbx.probe.ok += 1; }
                self.line(format!("  {NAME} PROBE {} of {}: {}", j["i"].as_u64().unwrap_or(0) + 1, self.bh90.gbx.probe.n, if ok { format!("accepted for slot {} (sent in slot {}), bundle id {}, {} ms: now watching for its signature", j["slot"], j["sent_in_slot"], j["uuid"].as_str().unwrap_or(""), j["ms"]) }
                    else { format!("NOT sent or not accepted ({}): {}", j["code"].as_str().unwrap_or(""), j["err"].as_str().unwrap_or("")) }));
            }
            self.rec(j);
        }
        if self.bh90.gbx.status_at.is_some_and(|t| t.elapsed() < STATUS_EVERY) { return; }
        if self.bh90.gbx.eff == Mode::Off && self.bh90.gbx.status_at.is_some() { return; }
        self.bh90.gbx.status_at = Some(Instant::now());
        // (the bundles sent since the last minute go into the caps file with the status)
        if self.bh90.gbx.caps.is_some() { self.gbx_caps_save(); }
        let (j, l) = self.gbx_status();
        self.rec(j);
        self.line(l);
    }
    pub(super) fn gbx_status(&self) -> (serde_json::Value, String) {
        let (g, x) = (&self.sh.f47.gbx, &self.bh90.gbx);
        let now = unix_ms();
        let book = g.book.get();
        let age = book.as_ref().filter(|b| b.fetched_ms > 0).map(|b| (now - b.fetched_ms) / 1_000);
        let fresh = book.as_ref().is_some_and(|b| b.fresh(now, g.max_age_ms.load(Ordering::Relaxed) as i64));
        let lanes: Vec<serde_json::Value> = g.lanes().iter().map(|l| serde_json::json!({"lane": l.name, "region": l.gbx.region(), "key": l.gbx.pubkey().chars().take(8).collect::<String>(), "per_sec": l.gbx.limiter.per_sec(),
            "token_left_s": l.gbx.token_left_s(now), "may_call": l.gbx.may_call(), "local": l.gbx.local, "calls": l.gbx.stats_json()})).collect();
        let (built, sent, seen) = (g.built.load(Ordering::Relaxed), g.sent.load(Ordering::Relaxed), g.seen.load(Ordering::Relaxed));
        // what is out and counts against the caps now: (copies whose fee is held, windows that could still fill, the fees held)
        let out = { let o = g.open.lock().unwrap_or_else(|e| e.into_inner()); (o.copies, o.wins.len(), o.fees) };
        let c = x.caps.clone();
        let j = serde_json::json!({"ev": "gbx_status", "mode": x.eff.s(), "asked": x.k.mode.s(), "held": x.held, "why": x.said, "released": gbx::RELEASED, "lanes": lanes,
            "list": {"age_s": age, "fresh": fresh, "validators": book.as_ref().map(|b| b.validators.len()), "slots": book.as_ref().map(|b| b.n_slots()), "reads_ok": x.reads.0, "reads_failed": x.reads.1, "last_err": x.last_err},
            "coin_slots": seen, "built": built, "sent": sent, "answered": [x.answers.0, x.answers.1], "dropped": x.dropped, "out": {"copies": out.0, "windows": out.1, "fees": out.2, "book": x.copies.len(), "to_ask": x.copies.values().filter(|c| c.ask > 0).count()},
            "feed": {"exec_slot": x.exec, "gaps": x.gaps, "chain_reads": [x.asks.0, x.asks.1]}, "fee_asked": g.fee_sum.load(Ordering::Relaxed), "not_made": g.skips_json(),
            "caps": c.as_ref().map(|c| serde_json::json!({"fills": c.fills, "fees": c.fees, "sent": c.sent, "failed": c.failed, "probes": c.probes, "start": c.starts})), "limits": {K_MAXF: x.k.max_fills, K_RUNCAP: x.k.run_cap},
            "keys": {K_FEE: x.k.fee, K_CAP: x.k.cap, K_TRIES: x.k.tries, K_AGE: x.k.age_s, K_REFRESH: x.k.refresh_s, K_CROSS: if x.k.cross { "on" } else { "off" }, K_PROBEN: x.k.probe_n}, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors,
            "t": arbx::feeds::clock::now_ns()});
        let l = format!("GBX status: {}{} | {} lane(s) | list {} | connected coin-slots with a try {seen}, copies built {built}, sent {sent} (accepted {}, not {}), dropped {}{} | not made: {}",
            x.eff.s().to_uppercase(), if x.held && x.k.mode != x.eff { format!(" (\"{}\" HELD{})", x.k.mode.s(), x.said.as_ref().map_or(String::new(), |w| format!(": {w}"))) } else { String::new() }, lanes.len(),
            match age { Some(a) => format!("{} validators, {a} s old{}", book.as_ref().map_or(0, |b| b.validators.len()), if fresh { "" } else { " (TOO OLD: no GBX try)" }), None => "none yet".into() },
            x.answers.0, x.answers.1, x.dropped,
            c.as_ref().map_or(String::new(), |c| format!(" | this run: {} of {} fills, {:.6} of {:.6} SOL of priority fees, {} copies out holding {:.6}{}", c.fills, x.k.max_fills, c.fees as f64 / 1e9, x.k.run_cap as f64 / 1e9, out.0, out.2 as f64 / 1e9, if c.failed > 0 { format!(", {} FAILED ON CHAIN", c.failed) } else { String::new() })),
            { let s = g.skips_json(); if s.as_object().is_some_and(|o| o.is_empty()) { "nothing".to_string() } else { s.to_string() } });
        (j, l)
    }
}

#[cfg(test)]
#[path = "dip105_gbx_tests.rs"]
mod dip105_gbx_tests;
#[cfg(test)]
#[path = "dip107_gbxlive_tests.rs"]
mod dip107_gbxlive_tests;
#[cfg(test)]
#[path = "dip109_gbx_tests.rs"]
mod dip109_gbx_tests;
#[cfg(test)]
#[path = "dip112_gbx_tests.rs"]
mod dip112_gbx_tests;
