// =====================================================================================================================
// dip90: THE STATE ARMS' LIVE WINDOW ON THE RE-ARM PATH. Shared by BOUNCER ("bn1", ps90_bn1.rs) and SEER ("sr1"): each arm decides
// WHEN a window opens and ends (its pure core, at the end of a traded slot); THIS file is how such a window lives as a pre-send
// window. Nothing here runs until an arm armed a live window (`X90.any`): every hook is one branch / one relaxed atomic load.
//
// A LIVE WINDOW = A RE-ARM WINDOW TO THE T2 MACHINERY, opened by another rule: its sender window has `rearm: true`, its id is in the
// re-arm's id book (so `rearm_w(id)` is true and its spend is its own), its position is `PPos.rearm`. Therefore, UNCHANGED and exactly
// as an RA window: the sender's k tries per slot (the dense front), the limit re-read on every trade, deadline + 1, the routes,
// senders, lanes and their caps, the send profile of the re-arm arm when one is set, the fee tier / the re-arm's own CU price, the
// guard program and its config (CROWDEXIT / CROWDEXIT2 floors, the CURVE band, the buy's lookup table), the rolling 24 h fee budget,
// the one-position pause, the circuit breaker; the fill -> position -> exit (TP / SL / the ms and slot timers, the sell profile, the
// dump exit) -> close -> realized path. NO new tx shape, lane, route or fee logic.
// WHAT DIFFERS (all of it here or behind `x90_arm_of`):
//   the rule     no dump, no holders check, no RA arm filter, no RA blocklist, no FP-NOBOT / SKIP-2 cell, no per-send blocklist
//                holder, no re-arm fleet rule: the window is armed by the arm's own state (design section 3: none of those sits in
//                front of it). Its ends are the arm's (slotarm.rs): the machinery's "expired" is its "lapsed".
//   the limit    the arm's own PRICE drop ("bn1_limit") in place of the run's --presend-live-drop (att_drop)
//   the size / k the arm's own ("bn1_size", "bn1_k"; k absent = the re-arm windows')
//   two gates    BOT DEPTH: "<arm>_botdepth" off (default) = the verdict is recorded, never withheld | run = exactly the re-arm
//                lane's gate. RIVAL GATE: the engine's rival gate is a T2-ONLY rule (a re-arm window never carries it); for a state
//                arm "<arm>_rivalgate" run (default) = the run's rule, spec and mode on this window's tries as on a T2 window |
//                off = the verdict is recorded, never withheld.
//   the names    its records say "kind": "bn1" (every record of the window that says "rearm" for an RA window: rewritten in rec()),
//                its FILL / EXIT / CLOSED / REALIZED lines end " [bn1]"
//   the counts   the arm's own (tries, failed-try fees, fills, realized, ends); never the re-arm's status counters, its per-mint
//                cap, its size tier or its side of the realized split. The run's totals (fills, fees, P&L, kill switch, profit
//                lock) count it like every live arm.
//   the ledgers  a state arm's position does not teach the T2 / RA filter ledgers (holder ledger, creator history, FP-NOBOT's
//                book, the anti-bait ledgers); the circuit breaker sees its P&L.
//   the exit     "<arm>_exit_slots" / "<arm>_exit_ms" (absent = the RA position's values: dip62f)
//   caps         "<arm>_max_vsol" (SOL, 30..120) / "<arm>_max_age" (slots, 10..100000), absent = none (part 4): no window on a token whose
//                reserve / age at the state is above the cap (not armed: "max_vsol" / "max_age").
//   budgets      "<arm>_max_fills" / "_fee_cap" (failed tries' fees) / "_loss_cap" (realized loss): a hit sends the arm back to LOG
//                and holds it there.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::M3;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

pub const BN1: usize = 0;
pub const SR1: usize = 1;
/// dip92 RECON (ps92_rec1.rs)
pub const REC1: usize = 2;
/// dip102 SELLER (ps101_sl1live.rs): its window waits with the others' on the re-arm path (position, exit, records, counts), its TRIES are its own
/// sender function's: no line of the shared one runs for it
pub const SL1: usize = 3;
/// dip111 SELLER2 (ps112_sl2live.rs): as SELLER's, and behind it: SELLER's pick on the same coin takes the coin over ("seller_first")
pub const SL2: usize = 4;
/// dip112 SWEEP (ps114_sw1live.rs): as SELLER's, and behind it: SELLER's pick on the same coin takes the coin over ("seller_first"). Never live beside SELLER2
pub const SW1: usize = 5;
/// dip114 SELLER 3 (ps119_sl3live.rs): as SELLER2's, behind SELLER. Never live beside SELLER2 or SWEEP. It may have windows on more than one coin
pub const SL3: usize = 6;
/// dip115 MARKHOR 2's curve part (ps124_mk2live.rs): as SELLER 3's, behind it. Never live beside SELLER2 or SWEEP. Its windows' numbers come from a counter of its own
pub const MK2: usize = 7;
pub const N: usize = 8;
pub const KINDS: [&str; N] = ["bn1", "sr1", "rec1", "sl1", "sl2", "sw1", "sl3", "mk2"];
pub const NAMES: [&str; N] = ["BOUNCER", "SEER", "RECON", "SELLER", "SELLER2", "SWEEP", "SELLER 3", "MARKHOR 2"];
pub const TAGS: [&str; N] = [" [bn1]", " [sr1]", " [rec1]", " [sl1]", " [sl2]", " [sw1]", " [sl3]", " [mk2]"];
/// the arms whose tries are SELLER's sender function's (each: behind every other arm)
#[inline]
pub fn sellers(a: usize) -> bool { matches!(a, SL1 | SL2 | SW1 | SL3 | MK2) }
/// ended live windows kept (a late fill, the position's records)
const KEEP_ENDED: usize = 4096;

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// a live state-arm window as the sender reads it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XW { pub arm: u8, pub drop: f64, pub bd_run: bool, pub rg_run: bool }
static XN: AtomicUsize = AtomicUsize::new(0);
static XM: std::sync::RwLock<Option<FxHashMap<u64, XW>>> = std::sync::RwLock::new(None);
/// window `id`'s values (None: not a live state-arm window; one relaxed load while there is none)
#[inline]
pub fn get(id: u64) -> Option<XW> {
    if XN.load(Ordering::Relaxed) == 0 { return None; }
    XM.read().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&id).copied()
}
/// its kind name
#[inline]
pub fn kind_of(id: u64) -> Option<&'static str> { get(id).map(|x| KINDS[x.arm as usize]) }
pub(super) fn put(id: u64, w: XW) { let mut g = XM.write().unwrap_or_else(|e| e.into_inner()); let m = g.get_or_insert_with(FxHashMap::default); m.insert(id, w); XN.store(m.len(), Ordering::Relaxed); }
pub(super) fn del(id: u64) { let mut g = XM.write().unwrap_or_else(|e| e.into_inner()); if let Some(m) = g.as_mut() { m.remove(&id); XN.store(m.len(), Ordering::Relaxed); } }
/// (tests: every engine a test makes empties the map of all of them; a test whose sender runs over it for seconds holds it)
#[cfg(test)]
pub(super) static HOLD: std::sync::Mutex<Option<std::thread::ThreadId>> = std::sync::Mutex::new(None);
#[cfg(test)]
fn held() { while HOLD.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t != std::thread::current().id()) { std::thread::sleep(std::time::Duration::from_millis(1)); } }
fn reset() { #[cfg(test)] held(); let mut g = XM.write().unwrap_or_else(|e| e.into_inner()); *g = None; XN.store(0, Ordering::Relaxed); }

// ---------------------------------------------------------------------------------------------------------------- the common keys
/// the keys every state arm has (prefix "bn1_" / "sr1_")
#[derive(Clone, Debug, PartialEq)]
pub struct XKeys { pub cap: u64, pub limit: f64, pub size: u64, pub k: Option<u64>, pub max_windows: u64, pub cooldown: u64, pub exit_slots: Option<u64>, pub exit_ms: Option<u64>,
    pub bd_run: bool, pub rg_run: bool, pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64,
    /// part 4 (absent = no cap): no window on a token whose reserve (lamports) / age (slots since its create) at the state is above it
    pub max_vsol: Option<u64>, pub max_age: Option<u64> }
pub const XSUF: [&str; 15] = ["cap", "limit", "size", "k", "max_windows", "cooldown", "exit_slots", "exit_ms", "botdepth", "rivalgate", "max_fills", "fee_cap", "loss_cap", "max_vsol", "max_age"];
impl XKeys {
    pub fn defaults(cap: u64) -> XKeys {
        XKeys { cap, limit: 0.12, size: 250_000_000, k: None, max_windows: 4, cooldown: 2, exit_slots: None, exit_ms: None, bd_run: false, rg_run: true, max_fills: 100, fee_cap: 300_000_000, loss_cap: 300_000_000, max_vsol: None, max_age: None }
    }
    /// dip92 RECON's own defaults (`cap` = how long its live window stays with the sender behind its last ON slot)
    pub fn rec1() -> XKeys { XKeys { size: 490_000_000, rg_run: false, max_fills: 80, fee_cap: 600_000_000, loss_cap: 500_000_000, ..XKeys::defaults(3) } }
    /// dip102 SELLER's (set from its own "sl1_*" keys): one window, no gate of the others, its slot timer is only the last resort behind its own exit;
    /// `exit_ms` 60 s: never reached, it only keeps the RUN's own ms timer (T2 / RA: 125 ms) off a SELLER position. The clock on the wall that does sell it, when
    /// the feed stands still, is the machinery's for 26 slots: 26 x 400 + 3,000 ms = 13.4 s (ps52_predl7.rs pd7_wall_ms; its 25 slots are 5.4 s)
    pub fn sl1() -> XKeys { XKeys { limit: 0.08, k: Some(8), max_windows: 1, cooldown: 0, exit_slots: Some(26), exit_ms: Some(60_000), rg_run: false, max_fills: 60, fee_cap: 300_000_000, loss_cap: 500_000_000, ..XKeys::defaults(1) } }
    pub fn put(&self, pre: &str, j: &mut serde_json::Value) {
        let k = |s: &str| format!("{pre}_{s}");
        j[k("cap")] = self.cap.into(); j[k("limit")] = self.limit.into(); j[k("size")] = (self.size as f64 / 1e9).into(); j[k("k")] = self.k.into(); j[k("max_windows")] = self.max_windows.into();
        j[k("cooldown")] = self.cooldown.into(); j[k("exit_slots")] = self.exit_slots.into(); j[k("exit_ms")] = self.exit_ms.into();
        j[k("botdepth")] = (if self.bd_run { "run" } else { "off" }).into(); j[k("rivalgate")] = (if self.rg_run { "run" } else { "off" }).into();
        j[k("max_fills")] = self.max_fills.into(); j[k("fee_cap")] = (self.fee_cap as f64 / 1e9).into(); j[k("loss_cap")] = (self.loss_cap as f64 / 1e9).into();
        j[k("max_vsol")] = self.max_vsol.map(|v| v as f64 / 1e9).into(); j[k("max_age")] = self.max_age.into();
    }
}
/// one common key's value against its range (`suf`: the key without its prefix; `cap`: the per-buy cap when the run sends)
pub fn xcheck(suf: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match suf {
        "cap" => i(1, 40), "limit" => f(0.03, 0.50),
        "size" => { f(0.001, 2.0)?; if (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64 > cap { return Err(format!("above the per-buy cap {:.3} SOL", cap as f64 / 1e9)); } Ok(()) }
        "k" => i(1, 64), "max_windows" => i(1, 16), "cooldown" => i(0, 20), "exit_slots" => i(1, 64), "exit_ms" => i(25, 60_000),
        "botdepth" => match x.as_str() { Some("off") | Some("run") => Ok(()), _ => Err("off | run".into()) },
        "rivalgate" => match x.as_str() { Some("run") | Some("off") => Ok(()), _ => Err("run | off".into()) },
        "max_fills" => i(1, 100_000), "fee_cap" => f(0.001, 100.0), "loss_cap" => f(0.001, 100.0),
        "max_vsol" => f(30.0, 120.0), "max_age" => i(10, 100_000),
        _ => Err("unknown".into()),
    }
}
/// a refused value: the old one stays
pub fn xkeep(k: &mut XKeys, old: &XKeys, suf: &str) {
    match suf {
        "cap" => k.cap = old.cap, "limit" => k.limit = old.limit, "size" => k.size = old.size, "k" => k.k = old.k, "max_windows" => k.max_windows = old.max_windows, "cooldown" => k.cooldown = old.cooldown,
        "exit_slots" => k.exit_slots = old.exit_slots, "exit_ms" => k.exit_ms = old.exit_ms, "botdepth" => k.bd_run = old.bd_run, "rivalgate" => k.rg_run = old.rg_run, "max_fills" => k.max_fills = old.max_fills,
        "fee_cap" => k.fee_cap = old.fee_cap, "loss_cap" => k.loss_cap = old.loss_cap, "max_vsol" => k.max_vsol = old.max_vsol, "max_age" => k.max_age = old.max_age, _ => {}
    }
}
/// a checked value into the keys
pub fn xapply(k: &mut XKeys, suf: &str, x: &serde_json::Value) {
    let sol = |x: &serde_json::Value| (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64;
    match suf {
        "cap" => k.cap = x.as_u64().unwrap(), "limit" => k.limit = x.as_f64().unwrap(), "size" => k.size = sol(x), "k" => k.k = x.as_u64(), "max_windows" => k.max_windows = x.as_u64().unwrap(),
        "cooldown" => k.cooldown = x.as_u64().unwrap(), "exit_slots" => k.exit_slots = x.as_u64(), "exit_ms" => k.exit_ms = x.as_u64(), "botdepth" => k.bd_run = x.as_str() == Some("run"),
        "rivalgate" => k.rg_run = x.as_str() != Some("off"), "max_fills" => k.max_fills = x.as_u64().unwrap(), "fee_cap" => k.fee_cap = sol(x), "loss_cap" => k.loss_cap = sol(x),
        "max_vsol" => k.max_vsol = Some(sol(x)), "max_age" => k.max_age = x.as_u64(),
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------------------------- the state
#[derive(Clone, Debug, Default)]
pub struct XCnt {
    pub live_arms: u64, pub not_armed: BTreeMap<&'static str, u64>, pub deferred_armed: u64, pub tries: u64, pub lands: u64, pub failed: u64, pub fee_failed: u64, pub fills: u64,
    pub exits: BTreeMap<&'static str, u64>, pub closed: u64, pub unsold: u64, pub realized: i64, pub rz_n: u64, pub ends: BTreeMap<&'static str, u64>,
}
/// a live window (by id; kept after its end for its fill / position)
#[derive(Clone, Debug)]
pub struct LW { pub mint: Pk, pub cw: u64, pub arm_slot: u64, pub en_slot: u64, pub spend: u64, pub drop: f64, pub k: u64, pub sent: u64, pub filled: bool, pub ended: Option<&'static str>,
    /// the arm's part of the window's fill / exit / realized records
    pub tag: serde_json::Value }

pub struct XArm {
    pub mode: M3, pub held: bool, pub budget: Option<&'static str>,
    pub k: XKeys,
    pub live: FxHashMap<u64, LW>, pub by_mint: FxHashMap<Pk, u64>, ended_q: VecDeque<u64>,
    pub n: XCnt,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
}
impl XArm {
    fn new(cap: u64) -> XArm {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        XArm { mode: M3::Off, held: false, budget: None, k: XKeys::defaults(cap), live: FxHashMap::default(), by_mint: FxHashMap::default(), ended_q: VecDeque::new(), n: XCnt::default(), rz_tx, rz_rx }
    }
    pub fn open_live(&self) -> usize { self.by_mint.len() }
    pub fn live_json(&self) -> serde_json::Value {
        let n = &self.n;
        serde_json::json!({"arms": n.live_arms, "open": self.open_live(), "not_armed": n.not_armed, "armed_after_waiting": n.deferred_armed, "tries": n.tries, "lands": n.lands, "failed": n.failed,
            "fee_failed": n.fee_failed, "fills": n.fills, "exits": n.exits, "closed": n.closed, "unsold": n.unsold, "realized": n.realized, "realized_n": n.rz_n, "ends": n.ends})
    }
}
pub struct X90 {
    pub arms: [XArm; N],
    /// a live state-arm window was armed in this run (the hooks' gate)
    pub any: bool,
    /// dip103, set by `--sl1-replay-live` alone: BOTH's live windows run in its dry sender beside SELLER's (a dry engine refuses "sr1": "live")
    pub dry_live: bool,
}
impl Default for X90 { fn default() -> X90 { X90 { arms: [XArm::new(10), XArm::new(3), { let mut a = XArm::new(3); a.k = XKeys::rec1(); a }, { let mut a = XArm::new(1); a.k = XKeys::sl1(); a }, { let mut a = XArm::new(1); a.k = XKeys::sl1(); a }, { let mut a = XArm::new(1); a.k = XKeys::sl1(); a }, { let mut a = XArm::new(1); a.k = XKeys::sl1(); a }, { let mut a = XArm::new(1); a.k = XKeys::sl1(); a }], any: false, dry_live: false } } }

/// what keeps a window from arming: (the reason, the state keeps waiting = one of the deferral rules, a detail for the record)
pub type NoArm = (&'static str, bool, Option<&'static str>);

impl PsLive {
    pub(super) fn x90_start(&mut self) { reset(); self.x90 = X90::default(); }
    /// the state arm of window `w` (None: not one)
    #[inline]
    pub(super) fn x90_arm_of(&self, w: u64) -> Option<usize> {
        if !self.x90.any { return None; }
        (0..KINDS.len()).find(|a| self.x90.arms[*a].live.contains_key(&w))
    }
    /// the tail of a FILL / EXIT / CLOSED / REALIZED line of a re-arm-path window
    #[inline]
    pub(super) fn re_tag(&self, w: u64) -> &'static str { match self.x90_arm_of(w) { Some(a) => TAGS[a], None => " [rearm]" } }
    /// rec(): a record of a state arm's window that says "rearm" (the machinery's word) says the arm
    #[inline]
    pub(super) fn x90_rec(&self, v: &mut serde_json::Value) {
        if !self.x90.any || v["kind"] != "rearm" { return; }
        if let Some(a) = v["w"].as_u64().and_then(|w| self.x90_arm_of(w)) { v["kind"] = KINDS[a].into(); }
    }
    /// the kind of the window armed on a token (the "overlap_armed" detail)
    pub(super) fn x90_kind_name(&self, id: u64) -> &'static str {
        if let Some(a) = self.x90_arm_of(id) { return KINDS[a]; }
        if self.lc71_w(id) { "lc" } else if self.sch69_w(id) { "sch" } else if self.rearm_w(id) { "rearm" } else if self.pd7_w(id) { self.pd7_kind(id) } else if self.mh1_w(id) { "mh1" } else if self.bt_w(id) { "bt" }
        else if self.wf1l_w(id) { "wf1" } else if self.mc68_w(id) { "mc1" } else if self.mc3_w(id) { "mc3" } else if self.pf1_w(id) { "pf1" } else if self.wd_win(id).is_some() { "wide" } else { "t2" }
    }

    /// a T2 / re-arm window arms on `mint`: a state arm's LIVE window on it ends "superseded" (the arm's would-window: its own call, after
    /// the new window was handed to the sender)
    pub(super) fn x90_take_over(&mut self, mint: &Pk) {
        if !self.x90.any { return; }
        if let Some(&id) = self.armed.get(mint) { if self.x90_arm_of(id).is_some() { self.disarm(id, "superseded"); } }
    }
    /// THE GATE of a state arm's window on `mint` now (log and live alike; `live`: + the live cap). Ok: the launch accounts
    pub(super) fn x90_gate(&mut self, a: usize, mint: &Pk, slot: u64, vsol: u64, live: bool, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> std::result::Result<Launch, NoArm> {
        // the run stopped / takes no new buys (kill switch, profit lock, run end), the pause window, the circuit breaker's pause
        if self.rearm_halted() { return Err(("stopped", false, None)); }
        if self.paused47_peek() { return Err(("pause_window", false, None)); }
        if breaker_paused(&self.sh) { return Err(("breaker", false, None)); }
        // dip102: SELLER's window never stands in another state arm's way: it gives the coin up (only where that arm goes live now)
        // dip111: SELLER2's neither, SELLER is one of the others to it; its own gate leaves SELLER's window alone
        if live { if let Some(&id) = self.armed.get(mint) { match self.x90_arm_of(id) { Some(SL1) if !sellers(a) => self.disarm(id, "superseded"), Some(o @ (SL2 | SW1 | SL3)) if a != o && (a == SL1 || !sellers(a)) => self.disarm(id, if a == SL1 { "seller_first" } else { "superseded" }),
            // dip115: MARKHOR 2's gives the coin up to every other arm
            Some(MK2) if a != MK2 => self.disarm(id, match a { SL1 => "seller_first", SL3 => "seller3_first", _ => "superseded" }), _ => {} } } }
        // one window per token in the engine
        // (dip102: a gate that only logs passes over SELLER's: it would have given the coin up)
        if let Some(&id) = self.armed.get(mint) { if live || !self.x90_arm_of(id).is_some_and(sellers) { return Err(("overlap_armed", false, Some(self.x90_kind_name(id)))); } }
        // the RA deferral rules (never two fills on a token): the state keeps waiting
        if let Some(b) = self.rearm_block(mint) {
            // dip102: held by a SELLER position: SELLER gives the coin up (its key "sl1_yield")
            if live && !sellers(a) { self.sl1_lv_wanted(mint); self.sl2_lv_wanted(mint); self.sw1_lv_wanted(mint); self.sl3_lv_wanted(mint); self.mk2_lv_wanted(mint); }
            return Err((match b { "ata_open" => "blocked_ata_open", "inflight" => "blocked_inflight", _ => "blocked_position" }, true, Some(b)));
        }
        // dip109: "sl1_inflight": "free" lets the others in, never a second SELLER window behind the first one's tries
        if sellers(a) && self.sl1_own_out(mint) { return Err(("blocked_inflight", true, Some("inflight"))); }
        // dip111: SELLER2's window waits for its own last tries and for SELLER's; SELLER's never for SELLER2's
        // dip112: SWEEP's likewise
        // dip114: SELLER 3's likewise
        if (a == SL2 || a == SW1 || a == SL3) && self.sl2_last_out(mint).max(self.sw1_last_out(mint)).max(self.sl3_last_out(mint)) >= self.sh.cur_slot() { return Err(("blocked_inflight", true, Some("inflight"))); }
        // dip115: MARKHOR 2's waits for its own last tries and for those of all of them; nobody waits for its
        if a == MK2 && self.sl1_last_out(mint) >= self.sh.cur_slot() { return Err(("blocked_inflight", true, Some("inflight"))); }
        if reactive_open(mint) { return Err(("blocked_reactive", true, None)); }
        let launch = launch_of(mint).or_else(|| self.launches.get(mint).cloned());
        if let Some(w) = psrearm::launch_refusal(launch.as_ref(), self.allow_holder) { return Err(("blocked_launch", false, Some(w))); }
        if vsol >= psrearm::RE_UNTRADE { return Err(("untradeable", false, None)); }
        // part 4: the arm's own caps (absent: none)
        if self.x90.arms[a].k.max_vsol.is_some_and(|m| vsol > m) { return Err(("max_vsol", false, None)); }
        if let Some(m) = self.x90.arms[a].k.max_age { if self.det.create_slot(mint).is_some_and(|s0| slot.saturating_sub(s0) > m) { return Err(("max_age", false, None)); } }
        if live {
            if self.rm.is_none() { return Err(("rearm_off", false, None)); }
            if self.x90.arms[a].open_live() as u64 >= self.x90.arms[a].k.max_windows { return Err(("max_windows", false, None)); }
        }
        Ok(launch.expect("checked: blocked_launch otherwise"))
    }

    /// ARM a live window of state arm `a` now: the sender's window (the re-arm path), the probe's window, the record and the line.
    /// `whale`: the wallet the window waits behind; `st_slot`: its state's slot; `r`: the arm's part of the presend_live_arm record
    #[allow(clippy::too_many_arguments)]
    pub(super) fn x90_arm_live(&mut self, a: usize, mint: Pk, launch: Launch, cw: u64, whale: Pk, st_slot: u64, en_slot: u64, curve: (u64, u64, f64, (u64, u32, i32)), deferred_ms: Option<f64>,
                               tag: serde_json::Value, mut r: serde_json::Value) -> Option<u64> {
        let keys = self.x90.arms[a].k.clone();
        let k = keys.k.unwrap_or_else(|| self.d61_rearm_k());
        let (spend, drop, dry) = (keys.size, keys.limit, self.cfg.dry);
        let (vsol, vtok, fr, pos) = curve;
        let id = self.x90_next_id(a);
        let arm_slot = self.rm.as_ref()?.clock.max(st_slot + 1);
        self.rm.as_mut()?.ext_id(id, spend);
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        self.launches.insert(mint, launch.clone());
        // the holders >= 6% now: never counted as followers of our position (as the re-arm's holders)
        let excl: Vec<Pk> = self.det.holders_at_least(&mint, psrearm::RE_BIG, &self.user).unwrap_or_default().iter().map(|h| h.0).collect();
        let ob6 = ob6_pct(&self.det, self.cfg.ann || self.cfg.deep_drop > 0.0, &mint, &whale, &self.user);
        let fab = self.fab_assign(id);
        // the sender knows the window before it can see it
        put(id, XW { arm: a as u8, drop, bd_run: keys.bd_run, rg_run: keys.rg_run });
        self.x90.any = true;
        self.x90.arms[a].live.insert(id, LW { mint, cw, arm_slot, en_slot, spend, drop, k, sent: 0, filled: false, ended: None, tag });
        self.x90.arms[a].by_mint.insert(mint, id);
        self.x90.arms[a].n.live_arms += 1;
        if deferred_ms.is_some() { self.x90.arms[a].n.deferred_armed += 1; }
        self.sh.wins.lock().unwrap().push(SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot, vsol, vtok, fr, pos, pace: pl::Pace::with_front(st_ns, k, slot_ns, self.cfg.d51.front_for(true)), n: 0, done: false,
            spend, rearm: true, ob6, grd: grd_set(&self.det, self.cfg.ann, &mint, &self.user, st_slot), fpg: None, fab, blk: None, bd: self.bd_snap(&mint), g43: self.g43_set(&mint), p46: None,
            rfl: Default::default(), rg: self.rg49_snap(&mint, true), pd7: None, mh1: None, bt: None, wf1: None });
        self.armed.insert(mint, id);
        self.f47_arm(id);
        let _ = self.fu47_event(id, &mint, "arm", st_slot);
        if self.cfg.grpsign { self.g47_snap(id, &mint, pos, st_slot); }
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        self.wins.insert(id, Win { id, mint, whale, trig_slot: st_slot, en_slot, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0,
            last_deadline: 0, disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl });
        // CROWDEXIT / CROWDEXIT2: the window's first set, as a re-arm window's (nothing with them off)
        self.cx68_wset(id, &mint);
        self.cx2_wset(id, &mint);
        let lim0 = vsol as f64 / vtok.max(1) as f64 * (1.0 - drop);
        r["ev"] = "presend_live_arm".into(); r["kind"] = KINDS[a].into(); r["w"] = id.into(); r["mint"] = b58(&mint).into(); r["cw"] = cw.into();
        r["arm_slot"] = arm_slot.into(); r["en_slot"] = en_slot.into(); r["k"] = k.into(); r["spend"] = spend.into(); r["drop"] = drop.into(); r["lim0"] = lim0.into(); r["dry"] = dry.into();
        r["deferred_ms"] = deferred_ms.unwrap_or(0.0).into();
        r["gates"] = serde_json::json!({"botdepth": if keys.bd_run { "run" } else { "off" }, "rivalgate": if keys.rg_run { "run" } else { "off" }});
        if let Some((fs, fk)) = self.cfg.d51.front_for(true) { r["front"] = serde_json::json!([fs, fk]); }
        if let Some(j) = self.bd_json_ra(&mint, arm_slot) { r["botdepth"] = j; }
        if self.cfg.ann { r["ann"] = ann_arm(&self.det, &self.user, &mint, arm_slot); }
        self.rec(r);
        self.line(format!("  PRESEND LIVE {} ARM w{id} {} | behind {} | until slot {en_slot} | {k} attempts/slot, limit {:.2}x, {:.3} SOL{}", NAMES[a], b58(&mint), &b58(&whale)[..8], 1.0 - drop,
            spend as f64 / 1e9, deferred_ms.map(|d| format!(" | armed after waiting {d:.0} ms")).unwrap_or_default()));
        Some(id)
    }
    /// the window's last slot moved (an ON state)
    pub(super) fn x90_extend(&mut self, a: usize, id: u64, en_slot: u64) {
        let Some(l) = self.x90.arms[a].live.get_mut(&id) else { return };
        if l.ended.is_some() { return; }
        l.en_slot = en_slot;
        if let Some(w) = self.wins.get_mut(&id) { if w.disarmed.is_none() { w.en_slot = en_slot; } }
        if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.en_slot = en_slot; }
    }
    /// disarm(): a state arm's live window ended: its own counters, the record's part; None: not one. The arm's core is told by the caller
    pub(super) fn x90_end(&mut self, id: u64, why: &'static str) -> Option<(usize, Pk, serde_json::Value)> {
        let a = self.x90_arm_of(id)?;
        // dip93: the sender refuses this window by name from here on (before the registry forgets it: ps93_both.rs)
        self.sh.f47.both.ended_put(id);
        // dip102: SELLER's own sender function too: its tries stop here
        if a == SL1 { self.sh.f47.sl1.close(id); } else if a == SL2 { self.sh.f47.sl2.close(id); } else if a == SW1 { self.sh.f47.sw1.close(id); } else if a == SL3 { self.sh.f47.sl3.close(id); } else if a == MK2 { self.sh.f47.mk2.close(id); }
        del(id);
        let x = &mut self.x90.arms[a];
        let l = x.live.get_mut(&id)?;
        if l.ended.is_some() { return None; }
        // the machinery's last-slot end is the arm's "lapsed"
        let why = if why == "expired" { "lapsed" } else { why };
        l.ended = Some(why);
        if why == "filled" { l.filled = true; }
        let (mint, j) = (l.mint, serde_json::json!({"cw": l.cw, "arm_slot": l.arm_slot, "en_slot": l.en_slot, "sent": l.sent, "why": why}));
        if x.by_mint.get(&mint) == Some(&id) { x.by_mint.remove(&mint); }
        *x.n.ends.entry(why).or_default() += 1;
        x.ended_q.push_back(id);
        while x.ended_q.len() > KEEP_ENDED { if let Some(o) = x.ended_q.pop_front() { if x.live.get(&o).is_some_and(|l| l.ended.is_some()) { x.live.remove(&o); } } }
        Some((a, mint, j))
    }
    /// every live window of arm `a` ends (the mode left live / a budget)
    pub(super) fn x90_end_live(&mut self, a: usize, why: &'static str) {
        let ids: Vec<u64> = self.x90.arms[a].by_mint.values().copied().collect();
        for id in ids { self.disarm(id, why); }
    }
    // ---- the machinery's callbacks (each: nothing unless the window is a state arm's) ----
    pub(super) fn x90_att(&mut self, w: u64) -> bool {
        let Some(a) = self.x90_arm_of(w) else { return false };
        let x = &mut self.x90.arms[a];
        if let Some(l) = x.live.get_mut(&w) { l.sent += 1; }
        x.n.tries += 1;
        true
    }
    /// a failed try's fee: the arm's own count and budget (the run's 24 h budget is the caller's, as for a re-arm try)
    pub(super) fn x90_failed(&mut self, w: u64, fee: u64) -> bool {
        let Some(a) = self.x90_arm_of(w) else { return false };
        let n = &mut self.x90.arms[a].n;
        n.lands += 1; n.failed += 1; n.fee_failed += fee;
        if a == SL1 { self.sl1_lv_failed(fee); } else if a == SL2 { self.sl2_lv_failed(fee); } else if a == SW1 { self.sw1_lv_failed(fee); } else if a == SL3 { self.sl3_lv_failed(fee); } else if a == MK2 { self.mk2_lv_failed(fee); }
        self.x90_budget(a);
        true
    }
    /// a fill: the arm's count; the record's part
    pub(super) fn x90_fill(&mut self, w: u64) -> Option<(usize, serde_json::Value)> {
        let a = self.x90_arm_of(w)?;
        let x = &mut self.x90.arms[a];
        x.n.fills += 1; x.n.lands += 1;
        let l = x.live.get(&w)?;
        let mut j = l.tag.clone();
        j["cw"] = l.cw.into(); j["arm_slot"] = l.arm_slot.into(); j["name"] = NAMES[a].into();
        if a == SL1 { self.sl1_lv_fill(w); } else if a == SL2 { self.sl2_lv_fill(w); } else if a == SW1 { self.sw1_lv_fill(w); } else if a == SL3 { self.sl3_lv_fill(w); } else if a == MK2 { self.mk2_lv_fill(w); }
        Some((a, j))
    }
    pub(super) fn x90_exit_note(&mut self, w: u64, why: &'static str) { if let Some(a) = self.x90_arm_of(w) { *self.x90.arms[a].n.exits.entry(why).or_default() += 1; } }
    pub(super) fn x90_closed(&mut self, w: u64, sold: bool) -> bool {
        let Some(a) = self.x90_arm_of(w) else { return false };
        let n = &mut self.x90.arms[a].n;
        n.closed += 1; if !sold { n.unsold += 1; }
        true
    }
    /// a position's realized result goes back to its arm (the async lookups' channel)
    pub(super) fn x90_rz(&self, w: u64) -> Option<crossbeam_channel::Sender<(u64, i64)>> { self.x90_arm_of(w).map(|a| self.x90.arms[a].rz_tx.clone()) }
    /// the realized record's tag (kind, field, the arm's part)
    pub(super) fn x90_tag(&self, w: u64) -> Option<(&'static str, &'static str, serde_json::Value)> {
        let a = self.x90_arm_of(w)?;
        let l = self.x90.arms[a].live.get(&w)?;
        let mut j = l.tag.clone();
        j["cw"] = l.cw.into(); j["name"] = NAMES[a].into();
        Some((KINDS[a], KINDS[a], j))
    }
    /// a position of window `w` opens: the arm's own exit over the RA position's (None: not a state arm's / nothing set)
    pub(super) fn x90_exit_keys(&self, w: u64) -> Option<(Option<u64>, Option<u64>)> {
        let a = self.x90_arm_of(w)?;
        if a == SW1 { return Some((Some(self.sw1_hold_max(w)), self.x90.arms[a].k.exit_ms)); }
        let k = &self.x90.arms[a].k;
        (k.exit_slots.is_some() || k.exit_ms.is_some()).then_some((k.exit_slots, k.exit_ms))
    }
    /// tick: the realized results; -> true when one arrived
    pub(super) fn x90_drain(&mut self, a: usize) -> bool {
        let mut any = false;
        while let Ok((w, pnl)) = self.x90.arms[a].rz_rx.try_recv() { let n = &mut self.x90.arms[a].n; n.realized += pnl; n.rz_n += 1; any = true; if a == SR1 { self.b93_realized(w, pnl); } if a == SL1 { self.sl1_lv_result(w, pnl); } else if a == SL2 { self.sl2_lv_result(w, pnl); } else if a == SW1 { self.sw1_lv_result(w, pnl); } else if a == SL3 { self.sl3_lv_result(w, pnl); } else if a == MK2 { self.mk2_lv_result(w, pnl); } }
        if any { self.x90_budget(a); }
        any
    }
    /// THE BUDGETS (live only): fills / failed-try fees / realized loss of the run -> back to LOG, held
    pub(super) fn x90_budget(&mut self, a: usize) {
        // dip102: SELLER's caps hold across a restart of the engine: its own count (ps101_sl1live.rs)
        if a == SL1 { return self.sl1_lv_caps(); }
        if a == SL2 { return self.sl2_lv_caps(); }
        if a == SW1 { return self.sw1_lv_caps(); }
        if a == SL3 { return self.sl3_lv_caps(); }
        if a == MK2 { return self.mk2_lv_caps(); }
        let x = &self.x90.arms[a];
        if x.mode != M3::Live { return; }
        let (n, k, kd) = (&x.n, &x.k, KINDS[a]);
        let hit: Option<(&'static str, String)> = if n.fills >= k.max_fills { Some((["bn1_max_fills", "sr1_max_fills", "rec1_max_fills", "sl1_max_fills", "sl2_max_fills", "sw1_buys", "sl3_buys_day", "mk2_buys_day"][a], format!("{} fills >= {}", n.fills, k.max_fills))) }
            else if n.fee_failed >= k.fee_cap { Some((["bn1_fee_cap", "sr1_fee_cap", "rec1_fee_cap", "sl1_fee_cap", "sl2_fee_cap", "sw1_fees", "sl3_fee_cap", "mk2_fee_cap"][a], format!("failed-try fees {:.4} >= {:.4} SOL", n.fee_failed as f64 / 1e9, k.fee_cap as f64 / 1e9))) }
            else if -n.realized >= k.loss_cap as i64 { Some((["bn1_loss_cap", "sr1_loss_cap", "rec1_loss_cap", "sl1_loss_cap", "sl2_loss_cap", "sw1_loss", "sl3_loss_cap", "mk2_loss_cap"][a], format!("realized {:+.4} SOL <= -{:.4}", n.realized as f64 / 1e9, k.loss_cap as f64 / 1e9))) }
            else { None };
        let Some((why, what)) = hit else { return };
        let fills = n.fills;
        let x = &mut self.x90.arms[a];
        x.budget = Some(why);
        x.mode = M3::Log;
        let t = arbx::feeds::clock::now_ns();
        self.rec(serde_json::json!({"ev": format!("{kd}_budget"), "name": NAMES[a], "why": why, "what": what, "fills": fills, "t": t}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip90": {kd: "log"}, "was": {"dip90": {kd: "live"}}, "budget": why, "t": t}));
        self.line(format!("  {} BUDGET REACHED ({why}: {what}): back to LOG (open positions still exit); write \"{kd}\": \"log\", then \"live\" to resume", NAMES[a]));
        self.alert(arbx::alerts::Level::Warning, "dip_x90_budget", why, "⏸️", &format!("{} back to LOG: a budget was reached", NAMES[a]), arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what));
        self.x90_end_live(a, ["bn1_budget", "sr1_budget", "rec1_budget", "sl1_budget", "sl2_budget", "sw1_budget", "sl3_budget", "mk2_budget"][a]);
    }
}
