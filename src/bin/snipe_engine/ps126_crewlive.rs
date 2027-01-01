// =====================================================================================================================
// dip118 CREW, THE SENDING PART ("crew_mode": "live"). The rule and the notes: ps125_crew.rs, src/crew.rs. BUILT OFF: nothing of this file runs unless the engine was started with
// `--presend-live-crew on` AND "crew_mode" is "live" in the control file AND `crew_no` finds its five limits there. NO OTHER ARM SENDS ANYTHING OTHER THAN BEFORE.
// ONE WAY OUT  a pick of CREW's thread -> one message into the main loop (`Msg::Crew`) -> `on_msg` here -> the gates -> the engine's EXISTING reactive buy, dipmode's `fire_exec` (a ready
//   durable nonce of the run's pool, the lanes of the leader's client, the slot guard). No lane, socket or signer of its own: this file calls `fire_exec` in ONE place and `trigger_exit` in ONE.
//   NOZOMI and Helius lanes are taken out of the lane list before the buy is built. No nonce account ready = no buy (never the multi-tip transaction without a nonce).
// THE BUY  fixed SOL in ("crew_size", never above 0.49); least tokens out = what the size buys at 1.02 x the reserve after the group's last buy: a later, dearer landing fails on chain and
//   costs its fee. CU limit / CU price / tip: "crew_cu_limit" 100000, "crew_cu_price" 5000000 (micro-lamports a CU), "crew_tip" (lamports; absent = each lane's own): the twin test's values.
// THE DEADLINE  every buy on this path carries the slot guard. Frozen default ("crew_deadline" off): lands at or before the group's slot + N, N = the run's --buy-max-slot-delta (the frozen
//   form itself has no deadline: said in every crew_buy). "same_slot": at or before the group's own slot.
// WHEN  "crew_at" closed (default, the frozen rule: the group is known to be whole) | cross (a test row, NOT the frozen rule: at the first buy that takes the score over the bar).
// THE SALE  its thread counts 2 whole slots without a buy by anybody from our landing slot and asks for the sale; the main loop's `trigger_exit` sells through the run's own sale, whose
//   first send takes the cached blockhash and the known amount (no node call before it). 200 slots at most (the position's own hold in `time_exits`). Thread gone or "off": sold at once.
// LIMITS  crew_size · crew_out (the most SOL out at once) · crew_fee_cap · crew_loss_cap (lost so far + everything open or in flight + the next buy's full size must fit) · crew_buys_day
//   (24 rolling hours). None has a default. The last three reached: back to log, HELD, said once; an open position still goes out by its rule. They hold across a restart of the engine
//   in the run ("<dip-log>.crewcaps"). The run's kill switch, profit lock and pauses stop it as every reactive buy: `Pos::new` at the fire counts the buy in flight and the open position.
// RECORDS  fire / buy_land / exit / sell_land / close of "kind": "crew" (the main loop's own, as LWR3's) · crew_buy (every buy sent: deadline, when, size, least tokens out, lanes, fee, tip,
//   the times decision ready -> fire_exec entered -> bytes handed over) · crew_skip (a pick not bought: why) · crew_land (a try's end: filled / failed / not landed, its fee) · crew_sell
//   (a position's result) · crew_limit · crew_caps · crew_live_status each minute.
// =====================================================================================================================
use super::*;
use arbx::crew;
use arbx::feeds::clock::now_ns;
use arbx::seller_live::{CapKeys, Caps, Quiet, OFF};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const FLAG: &str = "--presend-live-crew";
pub const NO_LIVE: &str = "CREW has no sending part in this run: the engine was not started with \"--presend-live-crew on\" (off | log)";
/// the frozen size: no buy above it
pub const SIZE_TOP: f64 = 0.49;
/// a CREW buy is an Lr1Pos with an id from here on (LWR3's begin at 2^40, LR1's at 1): asked BEFORE `lwr3ctl::is_lw` at every hook
pub const ID_BASE: u64 = 1 << 56;
#[inline]
pub fn is_crew(id: u64) -> bool { id >= ID_BASE }
/// the twin test's values (rtwinctl CUL_DEF / CUP_DEF)
pub const CUL_DEF: u32 = 100_000;
pub const CUP_DEF: u64 = 5_000_000;
/// its fills: not counted by --max-buys (as LWR3's and LR1's are not)
pub static CREW_LANDED: AtomicU64 = AtomicU64::new(0);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const SAID_FROZEN: &str = "the frozen form has no deadline";

static OPEN: OnceLock<()> = OnceLock::new();
#[cfg(test)]
thread_local! { pub static TEST_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; pub static TEST_PATH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// the start option's word -> is it open?
pub fn open(v: Option<&str>) -> std::result::Result<bool, String> { match v { None | Some("off") => Ok(false), Some("on") => { let _ = OPEN.set(()); Ok(true) } Some(x) => Err(format!("{FLAG} {x}: on | off")) } }
pub fn opened() -> bool {
    #[cfg(test)]
    return TEST_OPEN.with(|t| t.get());
    #[cfg(not(test))]
    OPEN.get().is_some()
}
/// the control file's word "live" counts (the run was started for it)
pub fn asked(word: Option<&str>) -> bool { word == Some("live") && opened() }
/// the mode's word in the records
pub fn word(notes: bool, live: bool) -> &'static str { if live { "live" } else if notes { "log" } else { "off" } }
static DRY_PATH: AtomicBool = AtomicBool::new(false);
/// the replay tool's dry pump alone says this (never a run)
pub fn dry_path_on() { DRY_PATH.store(true, Ordering::Relaxed); }
/// the run can send a reactive buy on a durable nonce under the slot guard: (the fast path, the nonce pool, the guard)
fn path_there() -> (bool, bool, bool) {
    #[cfg(test)]
    if TEST_PATH.with(|t| t.get()) { return (true, true, true); }
    // (the replay tool's dry pump, ps127_crewdry.rs, stands where the run's fast path stands: its own sender on the dry lanes)
    if DRY_PATH.load(Ordering::Relaxed) { return (true, noncefan::get().is_some(), SLOT_GUARD.get().is_some()); }
    (fastfire::get().is_some(), noncefan::get().is_some(), SLOT_GUARD.get().is_some())
}
/// NOZOMI and Helius never carry a try of CREW
pub fn lane_never(name: &str, kind: arbx::config::SendKind, host: &str) -> bool {
    let has = |s: &str| { let s = s.to_ascii_lowercase(); s.contains("nozomi") || s.contains("temporal") || s.contains("helius") };
    matches!(kind, arbx::config::SendKind::Nozomi | arbx::config::SendKind::Helius) || has(name) || has(host)
}

// ---------------------------------------------------------------------------------------------------------------- the keys
pub const LKEYS: [&str; 10] = ["crew_size", "crew_out", "crew_fee_cap", "crew_loss_cap", "crew_buys_day", "crew_deadline", "crew_at", "crew_cu_limit", "crew_cu_price", "crew_tip"];
/// the five that "live" needs written
pub const LIMITS: [&str; 5] = ["crew_size", "crew_out", "crew_fee_cap", "crew_loss_cap", "crew_buys_day"];
/// lamports, except `buys_day`, `cu_limit` and `cu_price` (micro-lamports a CU)
#[derive(Clone, Debug, PartialEq)]
pub struct LKeys { pub live: bool, pub size: Option<u64>, pub out: Option<u64>, pub fee_cap: Option<u64>, pub loss_cap: Option<u64>, pub buys_day: Option<u64>, pub same_slot: bool, pub cross: bool, pub cu_limit: u32, pub cu_price: u64, pub tip: Option<u64> }
impl Default for LKeys { fn default() -> LKeys { LKeys { live: false, size: None, out: None, fee_cap: None, loss_cap: None, buys_day: None, same_slot: false, cross: false, cu_limit: CUL_DEF, cu_price: CUP_DEF, tip: None } } }
impl LKeys {
    /// the keys that are written (a control file without one of them shows nothing of it)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let sol = |x: Option<u64>| x.map(|v| serde_json::json!(v as f64 / 1e9));
        let d = LKeys::default();
        let all: [Option<serde_json::Value>; 10] = [sol(self.size), sol(self.out), sol(self.fee_cap), sol(self.loss_cap), self.buys_day.map(Into::into), self.same_slot.then(|| "same_slot".into()), self.cross.then(|| "cross".into()),
            (self.cu_limit != d.cu_limit).then(|| self.cu_limit.into()), (self.cu_price != d.cu_price).then(|| self.cu_price.into()), self.tip.map(Into::into)];
        LKEYS.into_iter().zip(all).filter_map(|(k, v)| v.map(|v| (k, v))).collect()
    }
    /// the fee of one landed try: 5,000 + CU limit x CU price (a failed one pays this and no tip)
    pub fn fee(&self) -> u64 { 5_000 + (self.cu_limit as u128 * self.cu_price as u128 / 1_000_000) as u64 }
    pub fn unset(&self) -> Vec<&'static str> { LIMITS.into_iter().zip([self.size.is_none(), self.out.is_none(), self.fee_cap.is_none(), self.loss_cap.is_none(), self.buys_day.is_none()]).filter(|x| x.1).map(|x| x.0).collect() }
}
/// one live key into `k` (Err: refused, `k` unchanged)
pub fn set_key(k: &mut LKeys, key: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    let sol = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).map(|v| (v * 1e9).round() as u64).ok_or_else(|| format!("SOL, a number {lo}..{hi}"));
    let int = |lo: u64, hi: u64| x.as_u64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match key {
        "crew_size" => k.size = Some(sol(0.001, SIZE_TOP)?), "crew_out" => k.out = Some(sol(0.001, 5.0)?), "crew_fee_cap" => k.fee_cap = Some(sol(0.001, 10.0)?), "crew_loss_cap" => k.loss_cap = Some(sol(0.001, 5.0)?),
        "crew_buys_day" => k.buys_day = Some(int(1, 5_000)?),
        "crew_deadline" => k.same_slot = match x.as_str() { Some("off") => false, Some("same_slot") => true, _ => return Err("off | same_slot".into()) },
        "crew_at" => k.cross = match x.as_str() { Some("closed") => false, Some("cross") => true, _ => return Err("closed | cross".into()) },
        "crew_cu_limit" => k.cu_limit = int(60_000, 400_000)? as u32, "crew_cu_price" => k.cu_price = int(0, 50_000_000)?, "crew_tip" => k.tip = Some(int(1_000, 20_000_000)?),
        _ => return Err("unknown crew key".into()),
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------- what the thread and the main loop tell each other
/// a pick of CREW's thread: the group's last buy (its place, time, signature, buyer, the curve behind it), the group's wallets, its score, when the score was ready
pub struct Pick { pub mint: Pk, pub slot: u64, pub idx: u64, pub t_rx: u64, pub sig: [u8; 64], pub user: Pk, pub wallets: Vec<Pk>, pub vsol: u64, pub vtok: u64, pub fbp: u16, pub score: f32, pub rows: u32, pub cross: bool,
    /// the clock when the pick left its thread; the notes' time feed -> score ready (us)
    pub t_ready: u64, pub us_ready: f32 }
/// the ONLY kind of message CREW puts into the main loop. A pick exists only while `ShL::want`; a sale only for a position the main loop told the thread of
pub enum CrewMsg { Pick(Box<Pick>), Sale { mint: Pk, why: &'static str, slot: u64, t: u64 }, SellAll(&'static str), Warm }
pub type Wake = Box<dyn Fn(CrewMsg) + Send + Sync>;
/// shared by the thread and the main loop: is it live, when to act, are the notes ready, the way into the main loop (set only in a run started with the option)
#[derive(Default)]
pub struct ShL { want: AtomicBool, cross: AtomicBool, ready: AtomicBool, wake: OnceLock<Wake> }
impl ShL {
    #[inline]
    pub fn want(&self) -> bool { self.want.load(Ordering::Acquire) }
    #[inline]
    pub fn cross(&self) -> bool { self.cross.load(Ordering::Acquire) }
    pub fn ready(&self) -> bool { self.ready.load(Ordering::Acquire) }
    pub fn ready_is(&self, r: bool) { self.ready.store(r, Ordering::Release); }
    /// the thread's one way to the main loop. false: there is none (no start option): nothing happened
    pub fn tell(&self, m: CrewMsg) -> bool { match self.wake.get() { Some(w) => { w(m); true } None => false } }
}
/// what the main loop tells the thread of a pick's fate
pub enum LvIn { Landed(Pk, u64), Gone(Pk) }
struct Watch { since: u64, last_buy: u64, q: Option<Quiet>, asked: bool }
/// THE THREAD'S SIDE of a live position: the buys on a picked coin from the pick on, the quiet count from our landing slot, the sale asked once
#[derive(Default)]
pub struct ThL { w: FxHashMap<Pk, Watch>, now: u64 }
impl ThL {
    #[inline]
    pub fn idle(&self) -> bool { self.w.is_empty() }
    /// a pick leaves: its coin's buys are watched from here (a landing may be told later than the buys behind it)
    pub fn pick(&mut self, mint: Pk, slot: u64) { self.w.entry(mint).or_insert(Watch { since: slot, last_buy: slot, q: None, asked: false }); }
    pub fn told(&mut self, m: LvIn) {
        match m {
            LvIn::Landed(mint, land) => { let w = self.w.entry(mint).or_insert(Watch { since: land, last_buy: land, q: None, asked: false }); let mut q = Quiet::new(land, crew::QUIET as u64, crew::HOLD_MAX as u64); if w.last_buy > land { q.buy(w.last_buy); } w.q = Some(q); w.asked = false; }
            LvIn::Gone(mint) => { self.w.remove(&mint); }
        }
    }
    /// a trade of anybody on a watched coin
    pub fn trade(&mut self, mint: &Pk, buy: bool, slot: u64) { if !buy { return; } if let Some(w) = self.w.get_mut(mint) { w.last_buy = w.last_buy.max(slot); if let Some(q) = w.q.as_mut() { q.buy(slot); } } }
    /// slot `now` has begun: the sales that are due, each asked once; a pick nobody answered is forgotten
    pub fn clock(&mut self, now: u64, sh: &ShL) {
        if now <= self.now { return; } self.now = now;
        for (m, w) in self.w.iter_mut() {
            let Some(q) = w.q else { continue }; if w.asked { continue; }
            if let Some(why) = q.due(now) { w.asked = true; sh.tell(CrewMsg::Sale { mint: *m, why: if why == "sl1-quiet" { "crew-quiet" } else { "crew-cap" }, slot: now, t: now_ns() }); }
        }
        self.w.retain(|_, w| w.q.is_some() || w.since + 400 > now);
    }
    pub fn held(&self) -> usize { self.w.values().filter(|w| w.q.is_some()).count() }
}
/// LEAST TOKENS OUT: what `size` lamports buy when the curve's virtual SOL stands at 1.02 x the reserve after the group's last buy (`vsol`, `vtok`: the curve right behind that buy;
/// `fbp`: pump's fee in basis points). The buy fills only while the reserve at our landing is at or below that
pub fn least_out(size: u64, vsol: u64, vtok: u64, fbp: u16) -> Option<u64> { arbx::wf1_live::min_out(vsol, vtok, vsol, crew::LIMIT, size, (fbp.max(1)) as f64 / 1e4).map(|x| x.0) }

// ---------------------------------------------------------------------------------------------------------------- the gate (pure)
/// what is asked before a buy, in this order
#[derive(Clone, Debug, Default)]
pub struct Gate {
    /// "crew_mode" is live now; the run can fire (--live with the fast path); the run's nonce pool; the slot guard
    pub live: bool, pub can_fire: bool, pub nonce: bool, pub guard: bool,
    /// the coin's launch accounts: None = not held; Some(why) = the launch gate's refusal now
    pub launch: Option<Option<&'static str>>,
    /// no new buys (kill switch / profit lock / end of run); a position of the main loop on the coin; its positions, --max-inflight
    pub no_fire: bool, pub open_on_token: bool, pub open_n: usize, pub max_inflight: usize,
    /// CREW's SOL out now (in flight and open), the size, "crew_out"
    pub out_now: u64, pub size: u64, pub out_cap: u64,
    /// a pre-send arm holds the coin or is armed on it / its token account or cool-down; the blocklist
    pub blocks: Option<&'static str>, pub more: Option<&'static str>, pub blocklisted: bool,
    /// paused (balance unreadable / no blockhash); the balance, what is reserved
    pub paused: bool, pub bal: u64, pub reserved: u64,
    /// the loss cap has room for this buy beside everything open and in flight; buys of the last 24 hours with those in flight, "crew_buys_day"
    pub room: bool, pub day: u64, pub day_cap: u64,
    /// lanes left without NOZOMI and Helius; the least tokens out could be worked out
    pub lanes: usize, pub quote: bool,
}
pub fn gate_why(g: &Gate) -> Option<&'static str> {
    if !g.live { return Some("not_live"); }
    if !g.can_fire { return Some("run_not_live"); }
    if !g.nonce { return Some("no_nonce_pool"); }
    if !g.guard { return Some("no_slot_guard"); }
    match g.launch { None => return Some("no_launch_accounts"), Some(Some(w)) => return Some(w), Some(None) => {} }
    if g.no_fire { return Some("no_new_buys"); }
    if g.open_on_token { return Some("open_on_token"); }
    if g.out_now + g.size > g.out_cap { return Some("crew_out"); }
    if g.open_n >= g.max_inflight { return Some("max_open"); }
    if let Some(w) = g.blocks { return Some(w); }
    if let Some(w) = g.more { return Some(w); }
    if g.blocklisted { return Some("crew_blocklist"); }
    if g.paused { return Some("paused"); }
    if g.bal > 0 && g.bal < g.size + 30_000_000 + g.reserved { return Some("balance"); }
    if !g.room { return Some("crew_loss_cap"); }
    if g.day + 1 > g.day_cap { return Some("crew_buys_day"); }
    if g.lanes == 0 { return Some("no_lane"); }
    if !g.quote { return Some("no_quote"); }
    None
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CntL { pub picks: u64, pub fired: u64, pub fills: u64, pub failed: u64, pub not_landed: u64, pub sales: u64, pub sold: u64, pub unsold: u64, pub untold: u64, pub results: u64 }
/// one buy of CREW from its fire to its result
#[derive(Clone, Debug)]
pub struct PosL { pub id: u64, pub spend: u64, pub slot: u64, pub land: Option<u64>, pub buy_sig: String, pub t_fire: u64, pub exit: Option<(&'static str, u64, u64)>, pub sold: Option<bool>, pub launch: Launch }
#[derive(Default)]
pub struct Lv {
    pub k: LKeys, /// "live" is written and the notes run; it is live now; held at log until "log", then "live"; the notes ran at the last read; it was live once in this run
    pub asked: bool, pub on: bool, pub held: bool, pub log: bool, pub run: bool, pub said: Option<String>,
    pub caps: Option<Caps>, pub caps_path: Option<String>, wtx: Option<crossbeam_channel::Sender<Caps>>, werr: Arc<Mutex<Option<String>>>,
    /// its buys in flight and open; those sold whose result is awaited
    pub pos: FxHashMap<Pk, PosL>, pub done: FxHashMap<Pk, PosL>,
    /// the launch accounts of the coins its thread asked about and the gate let through (kept only in a run started with the option): (accounts, the slot they came)
    pub launches: FxHashMap<Pk, (Launch, u64)>, pub next_id: u64, pub n: CntL, pub skips: BTreeMap<&'static str, u64>,
    /// us: decision ready -> the main loop has the message; -> fire_exec entered; -> bytes handed to the sender
    pub us_wake: Ring, pub us_enter: Ring, pub us_handed: Ring, pub warm: Option<(u64, u32, u64, Option<u64>)>, status_at: Option<Instant>, sold_all: Option<Instant>,
    /// tests: the clock of the day count runs ahead by this (s); no writer thread
    pub ahead: u64,
}
fn ren(w: &'static str) -> &'static str { match w { "sl1_fee_cap" => "crew_fee_cap", "sl1_loss_cap" => "crew_loss_cap", "sl1_max_fills" => "crew_max_fills", x => x } }
// the realized result of a sold position comes back from the engine's own reader (spawn_realized_x -> dipmode::crew_rz_hook), as LWR3's does
static RZ_ON: AtomicBool = AtomicBool::new(false);
#[allow(clippy::type_complexity)]
static RZ: Mutex<(Vec<Pk>, Vec<(Pk, i64, &'static str)>)> = Mutex::new((Vec::new(), Vec::new()));
pub fn rz_watch(mint: Pk) { RZ_ON.store(true, Ordering::SeqCst); RZ.lock().unwrap_or_else(|e| e.into_inner()).0.push(mint); }
pub fn rz_hook(mint: &Pk, pnl: i64, src: &'static str) -> bool {
    if !RZ_ON.load(Ordering::Relaxed) { return false; }
    let mut g = RZ.lock().unwrap_or_else(|e| e.into_inner());
    let Some(i) = g.0.iter().position(|m| m == mint) else { return false };
    g.0.swap_remove(i); g.1.push((*mint, pnl, src)); true
}
fn rz_drain() -> Vec<(Pk, i64, &'static str)> { if !RZ_ON.load(Ordering::Relaxed) { return Vec::new(); } std::mem::take(&mut RZ.lock().unwrap_or_else(|e| e.into_inner()).1) }

impl PsLive {
    fn crew_lv_now(&self) -> u64 { now_ns() / 1_000_000_000 + self.crew.lv.ahead }
    fn crew_lv_keys(&self) -> CapKeys { let k = &self.crew.lv.k; CapKeys { fills: OFF, fees: k.fee_cap.unwrap_or(0), loss: k.loss_cap.unwrap_or(0), peak: false } }
    /// SOL of its buys that are out now (in flight or open) and how many of them are still in flight
    fn crew_lv_out(&self) -> (u64, u64, u64) { self.crew.lv.pos.values().fold((0, 0, 0), |a, p| (a.0 + p.spend, a.1 + if p.land.is_none() { p.spend } else { 0 }, a.2 + p.land.is_none() as u64)) }
    /// a limit that is reached (or a loss cap no further buy fits under)
    fn crew_lv_hit(&self) -> Option<(&'static str, String)> {
        let c = self.crew.lv.caps.as_ref()?; let k = &self.crew.lv.k;
        let (d, m) = (c.day(self.crew_lv_now()), k.buys_day.unwrap_or(0));
        c.over(&self.crew_lv_keys(), k.size.unwrap_or(0)).map(|(w, t)| (ren(w), t)).or_else(|| (d >= m).then(|| ("crew_buys_day", format!("{d} buys in 24 hours >= {m}"))))
    }
    /// why "live" cannot be now (None: it can). The caps file is opened here
    fn crew_no(&mut self) -> Option<String> {
        if !opened() { return Some(NO_LIVE.into()); }
        let k = self.crew.lv.k.clone();
        let unset = k.unset();
        if !unset.is_empty() { return Some(format!("live needs its five limits written in the control file: {} (no defaults, no \"off\")", unset.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        let (size, out) = (k.size.unwrap_or(0), k.out.unwrap_or(0));
        if size > self.cfg.size_cap { return Some(format!("\"crew_size\" {} is above the run's largest buy {} SOL", size as f64 / 1e9, self.cfg.size_cap as f64 / 1e9)); }
        if out < size { return Some(format!("\"crew_out\" {} is below \"crew_size\" {}: no buy fits under it", out as f64 / 1e9, size as f64 / 1e9)); }
        let (fast, nonce, guard) = path_there();
        if !fast { return Some("live needs a run that sends reactive buys (--live with the fast path)".into()); }
        if !nonce { return Some("live needs the run's durable nonces (--nonce-fanout): every buy of CREW goes on one".into()); }
        if !guard { return Some("live needs the slot guard (--buy-max-slot-delta): every buy of CREW carries it".into()); }
        if self.crew.lv.caps.is_none() {
            let Some(p) = self.crew.lv.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.crewcaps"))) else { return Some("live needs --dip-log (its caps file is kept beside it)".into()) };
            match Caps::start(&p) {
                Ok(c) => {
                    let d = c.day(self.crew_lv_now());
                    self.rec(serde_json::json!({"ev": "crew_caps", "path": p, "start": c.starts, "fills": c.fills, "buys_24h": d, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "t": now_ns()}));
                    self.line(format!("  CREW limits of this run (engine start {}): {d} buys in 24 hours, {} in all, {:.4} SOL fees, {:+.4} SOL realized{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9, if c.orphan > 0 { format!(", {:.3} SOL in positions an earlier engine left open (count as lost)", c.orphan as f64 / 1e9) } else { String::new() }));
                    self.crew.lv.caps = Some(c); self.crew.lv.caps_path = Some(p);
                }
                Err(e) => return Some(format!("its caps file: {e}")),
            }
        }
        let hit = self.crew_lv_hit();
        if hit.is_some() { self.crew.lv.held = true; }
        hit.map(|(w, t)| format!("a limit is reached: {w} ({t})"))
    }
    /// what a "live" waits for by itself: its notes (thread, model, records)
    fn crew_warming(&self) -> Option<String> {
        if self.crew.dead || self.crew.sh.dead.load(Ordering::Acquire) { return Some("its notes' thread died: write \"crew_mode\" off, then log".into()); }
        if self.crew.tap.is_none() { return Some("its notes do not run".into()); }
        (!self.crew.sh.lv.ready()).then(|| "its notes are not ready yet (the lines \"CREW .. NOT taken\" say what is missing)".to_string())
    }
    /// the control file was read, or the tick asks again: is it live now? What is said is said once
    pub(super) fn crew_lv_apply(&mut self, path: &str) {
        let (notes, live) = (self.crew.on, self.crew.lv.k.live);
        let was_log = std::mem::replace(&mut self.crew.lv.log, notes);
        self.crew.lv.asked = notes && live;
        if !self.crew.lv.asked { self.crew.lv.held = false; self.crew.lv.said = None; self.crew_lv_sync(false); return; }
        if !was_log { self.crew.lv.held = true; }
        let on = self.crew.lv.on;
        let no = self.crew_no().or_else(|| self.crew.lv.held.then(|| "a live at the first read, from off, or after a limit, is HELD: write \"log\", then \"live\"".to_string())).or_else(|| if on { None } else { self.crew_warming() });
        let Some(e) = no else { self.crew.lv.said = None; self.crew_lv_sync(true); return };
        // (no way back by itself from a live that was refused)
        if on { self.crew.lv.held = true; }
        let cut = |s: &String| s.split(", ").next().unwrap_or("").to_string();
        let new = self.crew.lv.said.as_ref().map(cut) != Some(cut(&e));
        self.crew.lv.said = Some(e.clone());
        self.crew_lv_sync(false);
        if new {
            let waits = !self.crew.lv.held && e.starts_with("its notes");
            let mut j = serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "dip118": true, "key": "crew_mode", "err": e, "kept": "log", "path": path, "t": now_ns()}); if waits { j["waits"] = true.into(); }
            self.rec(j); self.line(format!("  PRESEND LIVE LEDGER MODES dip118: \"crew_mode\" \"live\" {} ({e}): log", if waits { "WAITS and goes live by itself" } else { "REFUSED" }));
        }
    }
    /// on or off, and what its thread reads of it. THE ONLY PLACE that lets a pick out
    fn crew_lv_sync(&mut self, on: bool) {
        let was = std::mem::replace(&mut self.crew.lv.on, on);
        let h = &self.crew.sh.lv;
        h.cross.store(self.crew.lv.k.cross, Ordering::Release);
        h.want.store(on, Ordering::Release);
        if on { self.crew.lv.run = true; self.crew_lv_writer(); }
        if on && (!was || self.crew.lv.warm != Some(self.crew_lv_shape())) { self.crew.lv.warm = Some(self.crew_lv_shape()); let _ = self.mtx.send(Msg::Crew(Box::new(CrewMsg::Warm))); }
    }
    /// a thread of the notes starts: its way into the main loop (ONLY in a run started with the option: without it no message of CREW can exist), what is live now, the positions that are open
    pub(super) fn crew_lv_thread(&mut self, tap: &crossbeam_channel::Sender<super::ps125_crew::CIn>) {
        let h = &self.crew.sh.lv;
        if opened() { let m = self.mtx.clone(); let _ = h.wake.set(Box::new(move |x| { let _ = m.send(Msg::Crew(Box::new(x))); })); }
        h.cross.store(self.crew.lv.k.cross, Ordering::Release);
        for (m, p) in &self.crew.lv.pos { if let Some(l) = p.land { let _ = tap.try_send(super::ps125_crew::CIn::Lv(LvIn::Landed(*m, l))); } }
    }
    fn crew_lv_shape(&self) -> (u64, u32, u64, Option<u64>) { let k = &self.crew.lv.k; (k.size.unwrap_or(0), k.cu_limit, k.cu_price, k.tip) }
    pub(super) fn crew_meaning(&self) -> String {
        let (k, sol) = (&self.crew.lv.k, |x: Option<u64>| x.unwrap_or(0) as f64 / 1e9);
        let n = SLOT_GUARD.get().map_or(0, |g| g.1);
        format!("CREW LIVE: buys of {} SOL, at most {} SOL out at once, {}; the buy fails on chain above 1.02 x the reserve behind the group's last buy and {}; through the run's reactive path on a durable nonce, CU limit {} at {} micro-lamports, tip {}, no nozomi, no helius; sold after {} whole slots without a buy, {} at the latest; back to log at {} SOL fees of failed tries, {} SOL lost, {} buys in 24 hours",
            sol(k.size), sol(k.out), if k.cross { "at the FIRST buy that takes the score over the bar (\"crew_at\" cross: NOT the frozen rule)" } else { "when the group is known to be whole (the frozen rule)" },
            if k.same_slot { "unless it lands in the group's own slot (\"crew_deadline\" same_slot)".to_string() } else { format!("later than {n} slot(s) behind the group's ({SAID_FROZEN}; the path's guard)") },
            k.cu_limit, k.cu_price, k.tip.map_or("each lane's own".to_string(), |t| format!("{t} lamports")), crew::QUIET, crew::HOLD_MAX, sol(k.fee_cap), sol(k.loss_cap), k.buys_day.unwrap_or(0))
    }

    // ---- the limits ----
    fn crew_lv_writer(&mut self) {
        if self.crew.lv.wtx.is_some() || self.crew.no_threads { return; }
        let Some(p) = self.crew.lv.caps_path.clone() else { return };
        let (tx, rx) = crossbeam_channel::unbounded::<Caps>();
        let err = self.crew.lv.werr.clone();
        let run = move || while let Ok(mut c) = rx.recv() { while let Ok(n) = rx.try_recv() { c = n; } if let Err(e) = c.save(&p) { *err.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); } };
        match std::thread::Builder::new().name("crew-caps".into()).spawn(run) { Ok(_) => self.crew.lv.wtx = Some(tx), Err(e) => *self.crew.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("no thread: {e}")) }
    }
    fn crew_lv_save(&mut self) {
        let Some(c) = self.crew.lv.caps.clone() else { return };
        let bad = match (&self.crew.lv.wtx, &self.crew.lv.caps_path) { (Some(t), _) => t.send(c).err().map(|_| "its thread is gone".to_string()), (None, Some(p)) => c.save(p).err(), _ => Some("no path".into()) };
        if let Some(e) = bad { *self.crew.lv.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); }
    }
    /// BACK TO LOG, HELD, said aloud. An open position still goes out by its rule
    fn crew_back(&mut self, why: &'static str, what: String) {
        self.crew.lv.held = true; self.crew.lv.said = Some(format!("{why}: {what}"));
        self.crew_lv_sync(false);
        let c = self.crew.lv.caps.as_ref();
        self.rec(serde_json::json!({"ev": "crew_limit", "why": why, "what": what, "fills": c.map(|c| c.fills), "fees": c.map(|c| c.fees), "realized": c.map(|c| c.realized), "open": self.crew.lv.pos.len(), "t": now_ns()}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip118": {"crew_mode": "log"}, "was": {"dip118": {"crew_mode": "live"}}, "budget": why, "t": now_ns()}));
        self.line(format!("  CREW STOPPED ({why}: {what}): back to LOG and HELD (an open position still exits; it goes live again only by the words \"log\", then \"live\")"));
        self.alert(arbx::alerts::Level::Warning, "dip_crew_limit", why, "⏸️", "CREW back to LOG", arbx::alerts::format::Body::new().kv("why", why.to_string()).kv("what", what));
    }
    /// a limit is reached, or the caps cannot be written
    fn crew_lv_caps(&mut self) {
        if !self.crew.lv.on { return; }
        let e = self.crew.lv.werr.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((why, what)) = e.map(|e| ("crew_caps_file", format!("its caps cannot be written: {e}"))).or_else(|| self.crew_lv_hit()) { self.crew_back(why, what); }
    }
    fn crew_tell(&mut self, m: LvIn) -> bool { match self.crew.tap.as_ref() { Some(t) => t.try_send(super::ps125_crew::CIn::Lv(m)).is_ok(), None => false } }

    // ---- the hooks of the main loop: a buy of CREW landed, failed, was sold, has its result ----
    /// its buy landed with tokens in `slot`: the limits count it, its thread counts the quiet slots from here
    pub(in super::super) fn crew_lv_fill(&mut self, mint: &Pk, slot: u64, via: &'static str) {
        let Some(p) = self.crew.lv.pos.get_mut(mint) else { return }; if p.land.is_some() { return; }
        p.land = Some(slot); let (spend, id, t_fire) = (p.spend, p.id, p.t_fire);
        self.crew.lv.n.fills += 1; let now = self.crew_lv_now();
        if let Some(c) = self.crew.lv.caps.as_mut() { c.fill(mint, spend); c.bought(now); }
        self.crew_lv_save();
        self.rec(serde_json::json!({"ev": "crew_land", "id": id, "mint": b58(mint), "result": "filled", "slot": slot, "via": via, "ms_after_fire": (now_ns().saturating_sub(t_fire)) as f64 / 1e6, "t": now_ns()}));
        // (its thread cannot be told: nobody would count the quiet slots: sold now)
        if !self.crew_tell(LvIn::Landed(*mint, slot)) { self.crew.lv.n.untold += 1; let _ = self.mtx.send(Msg::Crew(Box::new(CrewMsg::Sale { mint: *mint, why: "crew-untold", slot, t: now_ns() }))); }
        self.crew_lv_caps();
    }
    /// its buy failed on chain (`landed`: its fee is paid) or was never seen
    pub(in super::super) fn crew_lv_failed(&mut self, mint: &Pk, landed: Option<u64>, err: Option<String>) {
        let Some(p) = self.crew.lv.pos.remove(mint) else { return };
        let fee = self.crew.lv.k.fee();
        if landed.is_some() { self.crew.lv.n.failed += 1; if let Some(c) = self.crew.lv.caps.as_mut() { c.failed(fee); } self.crew_lv_save(); } else { self.crew.lv.n.not_landed += 1; }
        self.rec(serde_json::json!({"ev": "crew_land", "id": p.id, "mint": b58(mint), "result": if landed.is_some() { "failed" } else { "not_landed" }, "slot": landed, "slots_behind": landed.map(|s| s as i64 - p.slot as i64), "fee": if landed.is_some() { fee } else { 0 }, "err": err, "t": now_ns()}));
        let _ = self.crew_tell(LvIn::Gone(*mint));
        self.crew_lv_caps();
    }
    /// the main loop closed its position (`sold`: the token account is confirmed empty). Not sold: the engine's background retry goes on selling; the limits keep it as open until its result
    pub(in super::super) fn crew_lv_sold(&mut self, mint: &Pk, sold: bool, why: &'static str, slot: u64, last_qty: (u64, bool)) {
        let Some(mut p) = self.crew.lv.pos.remove(mint) else { return };
        p.sold = Some(sold); if p.exit.is_none() { p.exit = Some((why, slot, now_ns())); }
        if sold { self.crew.lv.n.sold += 1; } else {
            self.crew.lv.n.unsold += 1;
            if let (Some(path), Some(land)) = (self.path.clone(), p.land) { spawn_unsold_retry((*self.key).clone(), self.user, (*self.rpc).clone(), sp(&path).clone(), p.launch.clone(), pda::ata(&self.user, mint, &pda::TOKEN_2022), land, last_qty, false, None); }
        }
        let _ = self.crew_tell(LvIn::Gone(*mint));
        self.crew.lv.done.insert(*mint, p);
    }
    /// the sale of its position was asked (its thread's quiet count, the 200 slots, or the arm going away)
    fn crew_lv_exit(&mut self, mint: &Pk, why: &'static str, slot: u64, t_decided: u64) { self.crew.lv.n.sales += 1; if let Some(p) = self.crew.lv.pos.get_mut(mint) { p.exit = Some((why, slot, t_decided)); } }
    /// a position's realized result (the engine's own reader of its transactions)
    fn crew_lv_result(&mut self, mint: &Pk, pnl: i64, src: &'static str) {
        self.crew.lv.n.results += 1; let now = self.crew_lv_now();
        // (a position nobody told us of is a buy as well)
        if let Some(c) = self.crew.lv.caps.as_mut() { if !c.result(mint, pnl) { c.bought(now); } }
        self.crew_lv_save();
        let p = self.crew.lv.done.remove(mint); let c = self.crew.lv.caps.as_ref().map(|c| (c.realized, c.fees, c.fills));
        self.rec(serde_json::json!({"ev": "crew_sell", "id": p.as_ref().map(|p| p.id), "mint": b58(mint), "pnl": pnl, "src": src, "sold": p.as_ref().and_then(|p| p.sold), "why": p.as_ref().and_then(|p| p.exit).map(|e| e.0), "exit_slot": p.as_ref().and_then(|p| p.exit).map(|e| e.1),
            "land": p.as_ref().and_then(|p| p.land), "slots_held": p.as_ref().and_then(|p| p.land.zip(p.exit).map(|(l, e)| e.1 as i64 - l as i64)), "spend": p.as_ref().map(|p| p.spend), "buy_sig": p.as_ref().map(|p| p.buy_sig.clone()),
            "realized_total": c.map(|c| c.0), "fees_total": c.map(|c| c.1), "fills": c.map(|c| c.2), "t": now_ns()}));
        self.line(format!("  CREW SOLD {} {:+.6} SOL ({src}); its run so far {:+.6} SOL in {} buys, {:.6} SOL fees of failed tries", b58(mint), pnl as f64 / 1e9, c.map_or(0, |c| c.0) as f64 / 1e9, c.map_or(0, |c| c.2), c.map_or(0, |c| c.1) as f64 / 1e9));
        self.crew_lv_caps();
    }
    /// the launch gate let a coin through that its thread asked about: its accounts are kept for a buy (only in a run started with the option)
    pub(super) fn crew_lv_launch(&mut self, mint: &Pk, l: &Launch, slot: u64) { if opened() { self.crew.lv.launches.entry(*mint).or_insert_with(|| (l.clone(), slot)); } }
    /// the tick of the main loop's side (called while a crew key was ever read): results, limits, a "live" that waited, its thread gone, the status
    pub(super) fn crew_lv_tick(&mut self) {
        let lv = &self.crew.lv;
        if !(lv.asked || lv.run || lv.on) { return; }
        for (m, pnl, src) in rz_drain() { self.crew_lv_result(&m, pnl, src); }
        self.crew_lv_caps();
        // (a live that waits for its notes, or whose notes went away)
        if self.crew.lv.asked && !self.crew.lv.held { let was = self.crew.lv.on; let path = self.crew.ctl.as_ref().map(|c| c.0.clone()).unwrap_or_default(); self.crew_lv_apply(&path); if self.crew.lv.on != was { self.crew_lv_said(was, &path); } }
        // (live without its notes' thread: back to log)
        if self.crew.lv.on && (self.crew.tap.is_none() || self.crew.dead) { self.crew_back("crew_thread", "its notes' thread is gone".into()); }
        // (nobody counts the quiet slots of an open position: sold now, asked again every 5 s while it is there)
        if self.crew.tap.is_none() && self.crew.lv.pos.values().any(|p| p.land.is_some() && p.exit.is_none()) && self.crew.lv.sold_all.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.crew.lv.sold_all = Some(Instant::now()); let _ = self.mtx.send(Msg::Crew(Box::new(CrewMsg::SellAll("crew-off"))));
        }
        // (the launches of two days ago: no coin of the notes is that old after the day's turn)
        let slot = self.sh.cur_slot();
        if self.crew.lv.launches.len() > 4_096 && slot % 4_096 == 0 { self.crew.lv.launches.retain(|_, x| x.1 + 800_000 > slot); }
        if self.crew.lv.run && self.crew.lv.status_at.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.crew.lv.status_at = Some(Instant::now()); let j = self.crew_lv_json(); self.rec(serde_json::json!({"ev": "crew_live_status", "live": j, "t": now_ns()})); }
    }
    /// live came or went outside a read of the control file: said as a read says it
    fn crew_lv_said(&mut self, was: bool, path: &str) {
        let (a, b) = (if was { "live" } else { "log" }, if self.crew.lv.on { "live" } else { "log" });
        let m = if self.crew.lv.on { self.crew_meaning() } else { "CREW LOG".to_string() };
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip118": {"crew_mode": b}, "was": {"dip118": {"crew_mode": a}}, "path": path, "t": now_ns()}));
        self.line(format!("  PRESEND LIVE LEDGER MODES dip118: crew_mode \"{a}\" -> \"{b}\" ({path}) | {m}"));
    }
    pub(super) fn crew_lv_json(&self) -> serde_json::Value {
        let lv = &self.crew.lv; let c = lv.caps.as_ref(); let p = |r: &Ring| { let x = r.pct(); serde_json::json!([x.0, x.1]) }; let out = self.crew_lv_out();
        serde_json::json!({"mode": if lv.on { "live" } else if self.crew.on { "log" } else { "off" }, "asked": lv.asked, "held": lv.held, "why_not": lv.said, "opened": opened(), "picks": lv.n.picks, "fired": lv.n.fired, "fills": lv.n.fills, "failed": lv.n.failed,
            "not_landed": lv.n.not_landed, "sales_asked": lv.n.sales, "sold": lv.n.sold, "unsold": lv.n.unsold, "results": lv.n.results, "untold": lv.n.untold, "skips": lv.skips, "out_now": out.0, "in_flight": out.2, "open": lv.pos.len(), "awaiting_result": lv.done.len(),
            "caps": c.map(|c| serde_json::json!({"fills": c.fills, "buys_24h": c.day(self.crew_lv_now()), "fees": c.fees, "realized": c.realized, "open": c.open.len(), "orphan": c.orphan})), "launches_kept": lv.launches.len(),
            "us": {"decision_to_loop": p(&lv.us_wake), "decision_to_fire_exec": p(&lv.us_enter), "decision_to_handed": p(&lv.us_handed), "what": "middle, 99 %: the pick left its thread -> the main loop has it -> fire_exec entered -> bytes handed to the sender"}})
    }
}

// ---------------------------------------------------------------------------------------------------------------- in the main loop
/// what CREW's message needs of the main loop
pub(in super::super) struct LoopCx<'a, 'b> {
    pub env: Option<&'a FireEnv<'b>>, pub toks: &'a HashMap<Pk, Tok>, pub path: &'a Arc<send::Path>, pub max_inflight: usize, pub slot_now: u64, pub key: &'a Arc<SigningKey>, pub user: Pk,
    pub rpc: &'a Arc<rpc::Rpc>, pub mtx: &'a tokio::sync::mpsc::UnboundedSender<Msg>, pub log: &'a Arc<DipLog>,
}
/// ONE MESSAGE OF CREW in the main loop: a pick -> the gates -> the buy; a sale asked by its thread -> the run's own sale
pub(in super::super) fn on_msg(m: CrewMsg, ps: &mut PsLive, cx: &LoopCx, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>) {
    match m {
        CrewMsg::Pick(p) => ps.crew_pick(*p, cx, open, pend),
        CrewMsg::Sale { mint, why, slot, t } => sell(ps, cx, open, Some(mint), why, slot, t),
        CrewMsg::SellAll(why) => sell(ps, cx, open, None, why, cx.slot_now, now_ns()),
        CrewMsg::Warm => {
            let (Some(e), true) = (cx.env, ps.crew.lv.on) else { return }; let k = ps.crew.lv.k.clone(); let Some(size) = k.size else { return };
            let (_cu, _sp, _tt, t0) = (cu_scope(Some(k.cu_price)), sp_scope(Some(k.cu_limit), None), twin_tip_scope(k.tip), Instant::now());
            let n = if e.npool.is_some() { e.f.warm_nonce_templates(&[size]) } else { 0 };
            eprintln!("  DIP118 CREW: buy templates for {:.3} SOL at CU limit {} / price {} ready ({n}) in {:.1} ms", size as f64 / 1e9, k.cu_limit, k.cu_price, t0.elapsed().as_secs_f64() * 1e3);
        }
    }
}
/// the sale of one position of CREW (or of all of them): never another arm's
fn sell(ps: &mut PsLive, cx: &LoopCx, open: &mut HashMap<Pk, LivePos>, one: Option<Pk>, why: &'static str, slot: u64, t: u64) {
    for p in open.values_mut() {
        if !p.lr1.is_some_and(|l| is_crew(l.id)) || one.is_some_and(|m| m != p.mint) || p.exit.is_some() || p.land.is_none() { continue; }
        let s = cx.slot_now.max(slot);
        trigger_exit(p, why, s, f64::NAN, t, cx.log, cx.key, cx.user, cx.rpc, cx.path, cx.mtx);
        ps.crew_lv_exit(&p.mint, why, s, t);
    }
}
impl PsLive {
    fn crew_skip(&mut self, p: &Pick, why: &'static str, t_msg: u64, more: serde_json::Value) {
        *self.crew.lv.skips.entry(why).or_default() += 1;
        let mut j = serde_json::json!({"ev": "crew_skip", "mint": b58(&p.mint), "slot": p.slot, "place": p.idx, "score": p.score, "why": why, "at": if p.cross { "cross" } else { "closed" }, "us_decision_to_loop": (t_msg.saturating_sub(p.t_ready)) as f64 / 1e3, "t": now_ns()});
        if let (Some(a), Some(b)) = (j.as_object_mut(), more.as_object()) { for (k, v) in b { a.insert(k.clone(), v.clone()); } }
        self.rec(j);
        let _ = self.crew_tell(LvIn::Gone(p.mint));
        if matches!(why, "crew_loss_cap" | "crew_buys_day") { self.crew_lv_caps(); }
    }
    /// A PICK: the gates on the state as it is now, then THE ONE CALL of the engine's reactive buy
    fn crew_pick(&mut self, p: Pick, cx: &LoopCx, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>) {
        let t_msg = now_ns();
        self.crew.lv.n.picks += 1;
        let k = self.crew.lv.k.clone();
        let size = k.size.unwrap_or(0);
        let n = SLOT_GUARD.get().map(|g| g.1);
        let launch = cx.toks.get(&p.mint).and_then(|t| t.launch.clone()).or_else(|| self.crew.lv.launches.get(&p.mint).map(|x| x.0.clone())).or_else(|| self.launches.get(&p.mint).cloned());
        // the lanes of the leader now (the group's slot at the least), without NOZOMI and Helius
        let route_slot = cx.slot_now.max(p.slot);
        let (mut fan, meta) = lat::buy_paths(cx.path, ALSO_PATH.get(), Some(route_slot));
        let dropped: Vec<String> = fan.iter().filter(|x| lane_never(&x.name, x.kind, x.host())).map(|x| x.name.clone()).collect();
        fan.retain(|x| !lane_never(&x.name, x.kind, x.host()));
        let min_out = least_out(size, p.vsol, p.vtok, p.fbp);
        let (out_now, flying, flying_n) = self.crew_lv_out();
        let keys = self.crew_lv_keys();
        let g = Gate { live: self.crew.lv.on, can_fire: cx.env.is_some(), nonce: cx.env.is_some_and(|e| e.npool.is_some()), guard: n.is_some(),
            launch: launch.as_ref().map(|l| psrearm::launch_refusal(Some(l), self.allow_holder)), no_fire: DIP_NO_FIRE.load(Ordering::Relaxed), open_on_token: open.contains_key(&p.mint), open_n: open.len(), max_inflight: cx.max_inflight,
            out_now, size, out_cap: k.out.unwrap_or(0), blocks: self.blocks_reactive(&p.mint), more: self.reg_blocks_more(&p.mint),
            blocklisted: self.reg_blocklisted(&p.mint, &p.user) || p.wallets.iter().any(|w| self.bl_listed(w)), paused: KS_PAUSE.load(Ordering::Relaxed) || FIRE_PAUSE.load(Ordering::Relaxed),
            bal: ACCT.bal.load(Ordering::SeqCst), reserved: ACCT.reserved.load(Ordering::SeqCst), room: self.crew.lv.caps.as_ref().is_some_and(|c| c.room(&keys, flying + size)),
            day: self.crew.lv.caps.as_ref().map_or(u64::MAX - 100, |c| c.day(self.crew_lv_now())) + flying_n, day_cap: k.buys_day.unwrap_or(0), lanes: fan.len(), quote: min_out.is_some() };
        if let Some(why) = gate_why(&g) { return self.crew_skip(&p, why, t_msg, serde_json::json!({"leader": meta.leader, "client": meta.client, "route": meta.route})); }
        let (Some(env), Some(launch), Some(min_out), Some(n)) = (cx.env, launch, min_out, n) else { return };
        self.crew.lv.next_id += 1;
        let id = ID_BASE + self.crew.lv.next_id;
        // the guard counts from the slot handed in: the group's (lands at or before it + N), or N before it (lands in the group's own slot)
        let from = if k.same_slot { p.slot.saturating_sub(n) } else { p.slot };
        let lanes: Vec<String> = fan.iter().map(|x| x.name.clone()).collect();
        let arr = arbx::feeds::Arrival { feed: 0, slot: p.slot, t_rx: p.t_rx, t_decoded: p.t_rx, executed: Some(true), tx: arbx::tx::Tx { sig: p.sig, ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        let sig = bs58::encode(&p.sig).into_string();
        let lp = Lr1Pos { probe: false, id, hold: crew::HOLD_MAX as u64, cu: Some(k.cu_price), logged: false, land: None, mid: None };
        let fired = {
            // the twin test's way: CU price, CU limit and tip in force on this thread for this one prepare
            let (_cu, _sp, _tt) = (cu_scope(Some(k.cu_price)), sp_scope(Some(k.cu_limit), None), twin_tip_scope(k.tip));
            let t_enter = now_ns();
            let rq = FireReq { a: &arr, idx: p.idx, mint: p.mint, launch: launch.clone(), sig: &sig, min_out, spend: size, fan, meta: meta.clone(), keys: None, lat: [p.t_ready, t_msg, t_enter], score: p.score as f64, vsol: p.vsol, vtok: p.vtok,
                dev: false, reg: false, lr1: Some(lp), line: FireLine::Crew { score: p.score, rows: p.rows, cross: p.cross, from }, twin: None };
            fire_exec(env, rq, open, pend).map(|_| t_enter)
        };
        let Ok(t_enter) = fired else { return self.crew_skip(&p, "prepare_failed", t_msg, serde_json::json!({"what": "no nonce account was ready, or the buy could not be built: nothing was sent", "lanes": lanes})) };
        let Some(o) = open.get(&p.mint) else { return };
        let (us_wake, us_enter, us_handed) = ((t_msg.saturating_sub(p.t_ready)) as f64 / 1e3, (t_enter.saturating_sub(p.t_ready)) as f64 / 1e3, (o.t_fire_ns.saturating_sub(p.t_ready)) as f64 / 1e3);
        self.crew.lv.n.fired += 1; self.crew.lv.us_wake.add(us_wake as f32); self.crew.lv.us_enter.add(us_enter as f32); self.crew.lv.us_handed.add(us_handed as f32);
        self.crew.lv.pos.insert(p.mint, PosL { id, spend: size, slot: p.slot, land: None, buy_sig: o.buy_sig.clone(), t_fire: o.t_fire_ns, exit: None, sold: None, launch });
        let j = serde_json::json!({"ev": "crew_buy", "id": id, "mint": b58(&p.mint), "slot": p.slot, "place": p.idx, "group_sig": sig, "score": p.score, "rows": p.rows, "wallets": p.wallets.len(),
            "crew_at": if p.cross { "cross" } else { "closed" }, "crew_deadline": if k.same_slot { "same_slot" } else { "off" }, "deadline": from + n, "n": n, "replaces": SAID_FROZEN,
            "size": size, "min_out": min_out, "limit": crew::LIMIT, "reserve": p.vsol, "vtok": p.vtok, "fee_bps": p.fbp, "cu_limit": k.cu_limit, "cu_price": k.cu_price, "fee": k.fee(), "tip": k.tip, "tips": o.tips,
            "lanes": lanes, "dropped_lanes": dropped, "route": o.route, "route_slot": route_slot, "leader": o.leader, "client": o.client, "buy_sig": o.buy_sig,
            "copies": o.vars.iter().map(|v| serde_json::json!({"sig": v.sig, "tip": v.tip, "lanes": v.paths})).collect::<Vec<_>>(),
            "us": {"feed_to_decision": p.us_ready, "decision_to_loop": us_wake, "decision_to_fire_exec": us_enter, "decision_to_handed": us_handed, "feed_to_handed": (o.t_fire_ns.saturating_sub(p.t_rx)) as f64 / 1e3}, "t": now_ns()});
        self.rec(j);
    }
}
#[cfg(test)]
#[path = "dip118_crewlive_tests.rs"]
mod dip118_crewlive_tests;
