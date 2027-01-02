// =====================================================================================================================
// dip122 CV LIVE, the buying and selling part ("cv_mode": "live"). The model, its rules and its notes: src/cv.rs, ps128_cv.rs (both bit for bit what dip121 had). The bags' file and the pure
// rules: src/cv_live.rs. The same-coin lock: ps130_cvlock.rs.
//
// IT TAKES THREE THINGS to be live, each on purpose: the engine's start option `--presend-live-cv on` (without it the word is refused aloud), "cv_mode": "live" in the control file, and what
//   `cvl_no` asks: six limits written there by hand, the run's durable nonces, CROWDEXIT live (its start checks our guard program for this wallet), a whole bags file. From running notes only: a
//   "live" at the first read, from off, after a limit or a refusal is HELD: write "log", then "live".
// A BOOK OF ITS OWN, OUTSIDE THE ONE-POSITION RULE. Its bags live on its own thread ("cv-live") and are no position of the main loop or of the pre-send engine: no arm pauses, waits or loses a try
//   for them, except ON THE SAME COIN. Several bags at once ("cv_bags"), each with its own state.
// THE BUY  A moment with p over .05 of a coin CV has no bag in: the limits, then the main loop is asked for the coin (the lock, the blocklist, pauses), then one durable nonce, one copy a lane of the
//   slot's leader (never NOZOMI or Helius): at most one can land. Curve: pump's buy; pool: PumpSwap's through the lookup table "cv_alt". Every copy carries the least tokens out, the slot
//   deadline (trigger slot + "cv_deadline_n") in our guard program, and the create of the coin's account that fails when it is there.
// THE SALE (cv.rs' rule): at a later moment of the coin behind our buy with p under -.031; 1,000 slots after the buy at the latest; the day's turn. On the curve, or in the pool when the pool trades.
//   A curve that is full (V over 114.5) waits for the pool and 15 slots from its first trade. No node is asked between the word and the send: the cached blockhash, the amount of the fill. Again every
//   2 slots until it is SEEN (its own stream shows our transactions, failed ones too) . NO FLOOR on a sale, from the first one on (the frozen form has none: a floor of 25 % stopped one sale in five on 26 Dec and cost 4.7 SOL in the replay).
// WHAT CAN GO WRONG AND WHO SAYS SO  a buy not seen by its deadline + 3: our account is read (again every 10 slots until somebody answers: it stays counted); a sale not seen: read from the second try
//   on; a pool that never shows: the chain is asked every 50 slots, said aloud after 300; the thread dies, a run ends with tokens: SELL BY HAND, aloud. A start of the engine reads the bags file: what was
//   left open is found, its account read, and sold (the forecast's history is gone with the engine: no rule could hold it).
// LIMITS  cv_size · cv_out (SOL in bags and buys on their way) · cv_bags · cv_fee_cap (fees of buys that failed) · cv_loss_cap (lost so far + everything out + the next buy must fit) · cv_buys_day (24
//   rolling hours). None has a default. Fees, losses, buys a day, five sales in a row that did not land (about 15 slots: two skipping leaders are not enough), or a bags file that cannot be written: back to log, HELD, said aloud; bags still leave.
// BOOKS  A bag stands in the run's accounts once at every moment: on its way (in flight), from the fill at what it cost (open), until its sale is seen. In flight only while something of it is on
//   its way, so that the profit lock still takes its peak with bags open. A bag found again at a start: the start balance does not have it, so `carried` takes it out again.
// RECORDS  cv_skip · cv_buy · cv_land · cv_sale (its word and every round) · cv_sell (the result, all fees in) · cv_bag (found again, waits, given up) · cv_limit · cv_live_status each minute.
//   EVERY money record carries "run_net": what the part won and lost in this run, failed fees in it.
// =====================================================================================================================
use super::ps130_cvlock as lock;
use super::*;
use arbx::cv::{BAR_SELL, TMAX, V_CAP, V_FULL};
use arbx::cv_live::{self as cl, BagF, Book, PoolI, Way};
use arbx::feeds::clock::now_ns;
use arbx::gd::{self, PoolSt};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const FLAG: &str = "--presend-live-cv";
pub const NO_LIVE: &str = "CV cannot be live in this run: the engine was not started with \"--presend-live-cv on\" (off | log)";
pub const HELD: &str = "a live at the first read, from off, or after a limit, is HELD: write \"log\", then \"live\"";
const CU_CURVE: u32 = 110_000;
const CU_POOL: u32 = 200_000;
const CU_SELL_CURVE: u32 = 100_000;
const CU_SELL_POOL: u32 = 140_000;
/// a sale not seen to land: again after 2 slots this many times, then every 50
const QUICK_SELLS: u32 = 20;
const MAX_CLOSES: u32 = 5;
const SELL_FAIL_MAX: u64 = 5;
/// the least SOL a sale asks for: any price (the frozen form sells at what is there)
const LEAST_SOL: u64 = 1;
/// our account's rent (Token-2022), back when the account is closed
const RENT: u64 = crate::T22_ATA_RENT;
/// a full curve without a pool: the chain is asked from here on, every so often; said aloud from there on
const PROBE_FROM: u64 = 60;
const PROBE_EVERY: u64 = 50;
const SAY_FROM: u64 = 300;
const SAY_EVERY: u64 = 3_000;
/// a run that ends gives up a bag that cannot be sold after so many slots
const GIVE_UP: u64 = 150;
/// a sale that FAILS on chain costs its fee each time: the first ones are sent again in the next slot, then as every other, and after 40 tries only now and then (a person is called)
const FAIL_AT_ONCE: u32 = 3;
const BY_HAND: u32 = 40;
/// the slots between two rounds of a sale that did not land (failed or never seen, the same rule): 2, from the 20th round on 50, from the 40th on 1,000, 2,000, 4,000 .. 20,000. THE BOUND on what a bag nobody can sell costs
fn sell_gap(tries: u32, stop: bool) -> u64 { if tries < QUICK_SELLS { 2 } else if stop { 10 } else if tries < BY_HAND { 50 } else { (1_000u64 << (tries - BY_HAND).min(5)).min(20_000) } }
/// the word "sell everything" gives a bag that is slow by now this many quick rounds again
const KICK: u32 = 10;
/// so many buys in a row whose fate our own stream did not show: back to log (a stream that is silent would hide the fees of buys that fail)
const UNSEEN_MAX: u64 = 10;
pub const Q_LIVE: usize = 65_536;
/// pump's BondingCurveComplete
pub const E_FULL: u32 = 6005;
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
/// SOL of bags an earlier engine left open, at cost: this run's start balance does not have them (the kill switch's and the profit lock's sum takes them off again)
static CARRIED: AtomicU64 = AtomicU64::new(0);
pub fn carried() -> i64 { CARRIED.load(Ordering::SeqCst) as i64 }
/// NOZOMI and Helius never carry anything of CV
pub fn lane_no(name: &str, kind: arbx::config::SendKind, host: &str) -> bool { let has = |s: &str| { let s = s.to_ascii_lowercase(); s.contains("nozomi") || s.contains("temporal") || s.contains("helius") }; matches!(kind, arbx::config::SendKind::Nozomi | arbx::config::SendKind::Helius) || has(name) || has(host) }

// ---------------------------------------------------------------------------------------------------------------- the keys
pub const KEYS_L: [&str; 19] = ["cv_curve", "cv_pool", "cv_size", "cv_out", "cv_bags", "cv_fee_cap", "cv_loss_cap", "cv_buys_day", "cv_price_cap", "cv_deadline_n", "cv_cu_price", "cv_tip", "cv_lanes", "cv_sell_lanes", "cv_keep", "cv_alt", "cv_blocklist", "cv_sell_all", "cv_sale_floor"];
#[derive(Clone, Debug, PartialEq)]
pub struct LKeysV { pub curve: bool, pub pool: bool, pub size: Option<u64>, pub out: Option<u64>, pub bags: Option<u64>, pub fee_cap: Option<u64>, pub loss_cap: Option<u64>, pub buys_day: Option<u64>,
    /// a factor of the price at the trigger (None: off, the frozen form)
    pub price_cap: Option<f64>, pub dl_n: u64, pub cu_price: u64, pub tip: Option<u64>, pub lanes: Vec<String>, pub sell_lanes: Vec<String>, /// SOL left to the other arms
    pub keep: Option<u64>, pub alt: Option<Pk>, pub bl_live: bool, pub sell_all: bool, /// a share of the last price a sale may bring less (None: off, the frozen form)
    pub sale_floor: Option<f64> }
impl Default for LKeysV { fn default() -> LKeysV { LKeysV { curve: true, pool: true, size: None, out: None, bags: None, fee_cap: None, loss_cap: None, buys_day: None, price_cap: None, dl_n: 2, cu_price: 5_000_000, tip: None, lanes: Vec::new(), sell_lanes: Vec::new(), keep: None, alt: None, bl_live: true, sell_all: false, sale_floor: None } } }
impl LKeysV {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let s = |x: Option<u64>| x.map(|x| x as f64 / 1e9).into(); let o = |b: bool| if b { "on" } else { "off" }; let l = |v: &[String]| if v.is_empty() { serde_json::Value::Null } else { serde_json::json!(v) };
        KEYS_L.into_iter().zip([o(self.curve).into(), o(self.pool).into(), s(self.size), s(self.out), self.bags.into(), s(self.fee_cap), s(self.loss_cap), self.buys_day.into(), self.price_cap.map_or("off".into(), |c| (((c - 1.0) * 1e6).round() / 1e4).into()), self.dl_n.into(), self.cu_price.into(), self.tip.into(), l(&self.lanes), l(&self.sell_lanes), s(self.keep), self.alt.map(|k| b58(&k)).into(), if self.bl_live { "live" } else { "log" }.into(), o(self.sell_all).into(), self.sale_floor.map_or("off".into(), |x| ((x * 1e6).round() / 1e4).into())]).collect()
    }
    /// one key (Err: refused, unchanged); None: not one of these
    pub fn set(&mut self, key: &str, x: &serde_json::Value) -> Option<Result<(), String>> {
        if !KEYS_L.contains(&key) { return None; }
        let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}")); let sol = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).map(|v| (v * 1e9).round() as u64).ok_or_else(|| format!("SOL {lo}..{hi}"));
        let onoff = || match x.as_str() { Some("on") => Ok(true), Some("off") => Ok(false), _ => Err("on | off".to_string()) };
        let names = || -> Result<Vec<String>, String> { let w = || "a list of 1..4 lanes".to_string(); let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= 4).ok_or_else(w)?; let v = a.iter().map(|s| s.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(w)).collect::<Result<Vec<_>, _>>()?; if let Some(n) = v.iter().find(|n| lane_no(n, arbx::config::SendKind::Rpc, "")) { return Err(format!("{n}: a Nozomi or Helius lane carries nothing of CV")); } Ok(v) };
        Some((|| -> Result<(), String> { match key {
            "cv_curve" => self.curve = onoff()?, "cv_pool" => self.pool = onoff()?, "cv_size" => self.size = Some(sol(0.001, 0.5)?), "cv_out" => self.out = Some(sol(0.001, 8.0)?), "cv_bags" => self.bags = Some(i(1, 16)?), "cv_fee_cap" => self.fee_cap = Some(sol(0.0001, 2.0)?), "cv_loss_cap" => self.loss_cap = Some(sol(0.001, 20.0)?), "cv_buys_day" => self.buys_day = Some(i(1, 5_000)?),
            "cv_price_cap" => self.price_cap = if x.as_str() == Some("off") { None } else { Some(1.0 + x.as_f64().filter(|v| (0.5..=100.0).contains(v)).ok_or("off, or a percentage .5..100 over the price at the trigger")? / 100.0) },
            "cv_sale_floor" => self.sale_floor = if x.as_str() == Some("off") { None } else { Some(x.as_f64().filter(|v| (5.0..=95.0).contains(v)).ok_or("off, or a percentage 5..95 under the last price")? / 100.0) },
            "cv_deadline_n" => self.dl_n = i(0, 5)?, "cv_cu_price" => self.cu_price = i(1, 20_000_000)?, "cv_tip" => self.tip = Some(i(0, 5_000_000)?), "cv_lanes" => self.lanes = names()?, "cv_sell_lanes" => self.sell_lanes = names()?, "cv_keep" => self.keep = Some(sol(0.0, 100.0)?),
            "cv_alt" => self.alt = Some(x.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| Pk::try_from(v).ok()).filter(|k| *k != [0u8; 32]).ok_or("the lookup table's address")?),
            "cv_blocklist" => self.bl_live = match x.as_str() { Some("live") => true, Some("log") => false, _ => return Err("live | log".into()) }, "cv_sell_all" => self.sell_all = onoff()?, _ => return Err("unknown cv key".into()) } Ok(()) })())
    }
    /// what live asks for and is not written
    pub fn unset(&self) -> Vec<&'static str> { [("cv_size", self.size.is_none()), ("cv_out", self.out.is_none()), ("cv_bags", self.bags.is_none()), ("cv_fee_cap", self.fee_cap.is_none()), ("cv_loss_cap", self.loss_cap.is_none()), ("cv_buys_day", self.buys_day.is_none())].into_iter().filter(|x| x.1).map(|x| x.0).collect() }
    /// a failed try's fee, lamports
    pub fn fee(&self, cu: u32) -> u64 { 5_000 + (cu as u64 * self.cu_price).div_ceil(1_000_000) }
}

// ---------------------------------------------------------------------------------------------------------------- what comes in and what is shared
/// what a coin's moment said, as the notes' thread hands it over
#[derive(Clone, Debug)]
pub struct Pick { pub coin: u64, pub mint: Pk, pub slot: u64, pub idx: u32, pub p: f64, pub v: f64, pub user: Pk, /// a coin on the curve: its reserves, pump's fee (bp), its creator
    pub curve: (u64, u64), pub fbp: u64, pub creator: Option<Pk>, /// a coin in its pool
    pub pool: Option<(PoolI, PoolSt)>, pub first: Option<u64>, /// feed time, when the forecast was there
    pub t_rx: u64, pub t_ready: u64, pub cv_id: u64 }
/// a trade of a coin CV has (or is buying)
#[derive(Clone, Debug)]
pub struct RowV { pub coin: u64, pub slot: u64, pub idx: u32, pub v: f64, pub dec: Option<f64>, pub curve: Option<(u64, u64)>, pub pool: Option<(PoolI, PoolSt)>, pub t_ready: u64 }
/// one of our own transactions as a stream shows it
#[derive(Clone, Debug)]
pub struct OwnTx { pub sig: [u8; 64], pub slot: u64, pub idx: u32, pub ok: bool, pub err: Option<u32>, pub err_ix: Option<u8>, pub fee: u64, /// what the wallet's SOL changed by (None: the main feed's copy does not say)
    pub delta: Option<i64>, /// the coin trade in it: (coin, a buy, tokens, SOL)
    pub trade: Option<(Pk, bool, u64, u64)>, pub t: u64 }
pub enum LIn { Pick(Box<Pick>), Row(Box<RowV>), /// a pool opened for a coin CV has
    Pool(u64, PoolI), /// the day's turn of the notes
    Turn, /// the notes' thread is gone: nobody can say when to sell
    Dead, /// the main loop's answer
    Ans(u64, Pk, std::result::Result<(), &'static str>), Own(Box<OwnTx>), Set(Box<LKeysV>), /// it goes live (again)
    Fresh, Finish(crossbeam_channel::Sender<serde_json::Value>) }
/// the live thread's question to the main loop
#[derive(Clone, Debug)]
pub struct CvAsk { pub n: u64, pub mint: Pk, pub in_pool: bool, pub user: Pk, pub slot: u64, pub cost: u64, pub t: u64 }
/// the notes' thread and the live thread
#[derive(Default)]
pub struct Tie { /// picks are wanted (live now)
    pub want: AtomicBool, /// coins that are done with: the notes' thread lets them go
    pub gone: Mutex<Vec<u64>>, pub gone_n: AtomicU64, pub tx: Mutex<Option<crossbeam_channel::Sender<LIn>>>, pub lost: AtomicU64, /// our wallet: its own transactions are wanted from the pool stream
    pub user: OnceLock<Pk> }
impl Tie {
    pub fn tell(&self, m: LIn) -> bool { let g = self.tx.lock().unwrap_or_else(|e| e.into_inner()); let Some(t) = g.as_ref() else { return false }; let ok = t.try_send(m).is_ok(); if !ok { self.lost.fetch_add(1, Ordering::Relaxed); } ok }
    fn let_go(&self, coin: u64) { let mut g = self.gone.lock().unwrap_or_else(|e| e.into_inner()); g.push(coin); self.gone_n.store(g.len() as u64, Ordering::Release); }
    pub fn take_gone(&self) -> Vec<u64> { if self.gone_n.load(Ordering::Acquire) == 0 { return Vec::new(); } let mut g = self.gone.lock().unwrap_or_else(|e| e.into_inner()); self.gone_n.store(0, Ordering::Release); std::mem::take(&mut *g) }
}
/// the main loop and the live thread
#[derive(Default)]
pub struct LSh { pub live: AtomicBool, /// the run ends or was stopped: no buy, everything sold now
    pub stop: AtomicBool, /// the run's pause, breaker: no buy, bags go on
    pub hold: AtomicBool, /// everything sold now, no buy ("cv_sell_all", or the mode goes off)
    pub all: AtomicBool, pub open: AtomicU64, pub cap: AtomicBool, pub limit: Mutex<Option<(&'static str, String)>>, pub held: Mutex<Vec<String>>, pub stat: Mutex<serde_json::Value>, /// the lookup table of its pool buys as last checked
    pub alt: Mutex<Option<Arc<build::Alt>>>, /// what the other arms need of the balance
    pub keep: AtomicU64 }

// ---------------------------------------------------------------------------------------------------------------- a bag in the run's accounts
#[derive(Clone, Copy, Debug, PartialEq)]
enum AS { Out, Fly, Doubt, Open, Selling }
/// counted once at every moment. Fly: in flight. Doubt: in flight, and at cost (nobody knows whether the wallet has paid). Open: at cost. Selling: at cost, in flight
pub struct Acc { mint: Pk, cost: u64, s: AS }
impl Acc {
    fn fly(mint: Pk) -> Acc { ACCT.inflight.fetch_add(1, Ordering::SeqCst); acct_bump(); Acc { mint, cost: 0, s: AS::Fly } }
    /// a bag found again at a start: open at cost, and taken off again in `carried`
    fn adopted(mint: Pk, cost: u64) -> Acc { CARRIED.fetch_add(cost, Ordering::SeqCst); ACCT.open.fetch_add(cost, Ordering::SeqCst); acct_bump(); Acc { mint, cost, s: AS::Open } }
    fn worth(&mut self, cost: u64) { if cost > self.cost { ACCT.open.fetch_add(cost - self.cost, Ordering::SeqCst); } else { ACCT.open.fetch_sub(self.cost - cost, Ordering::SeqCst); } self.cost = cost; if let Some(x) = ACCT.open_pos.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&self.mint) { *x = cost; } }
    fn flying(&self) -> bool { matches!(self.s, AS::Fly | AS::Doubt | AS::Selling) }
    fn to(&mut self, s: AS) { let (a, b) = (self.flying(), matches!(s, AS::Fly | AS::Doubt | AS::Selling)); if a && !b { ACCT.inflight.fetch_sub(1, Ordering::SeqCst); } else if b && !a { ACCT.inflight.fetch_add(1, Ordering::SeqCst); } self.s = s; acct_bump(); }
    fn doubt(&mut self, cost: u64) { if self.s == AS::Fly { self.worth(cost); self.to(AS::Doubt); } }
    fn open(&mut self, cost: u64, slot: u64) { self.worth(cost); acct_slot(slot); self.to(AS::Open); }
    fn cost(&mut self, cost: u64) { if !matches!(self.s, AS::Out | AS::Fly) { self.worth(cost); acct_bump(); } }
    fn selling(&mut self, on: bool) { match (self.s, on) { (AS::Open, true) => self.to(AS::Selling), (AS::Selling, false) => self.to(AS::Open), _ => {} } }
    fn done(&mut self, slot: u64) { if self.s == AS::Out { return; } self.worth(0); acct_slot(slot); self.to(AS::Out); }
}
impl Drop for Acc { fn drop(&mut self) { self.done(0); } }

// ---------------------------------------------------------------------------------------------------------------- the live thread's state
#[derive(Clone, Copy, Debug, PartialEq)]
enum S { /// the main loop is asked for the coin
    Asked, /// its copies are on their way
    Fly, /// not seen in time: our account is asked
    Doubt, Open, /// its sale is decided
    Exit, /// sold; its empty account is still there
    Left }
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { Buy, Sell(u32), Close }
#[derive(Clone, Debug)]
struct Tr { n: u64, kind: Kind, slot: u64, tip: u64, tips: u8, lane: String, t: u64, close: bool }
struct Bag { f: BagF, coin: u64, s: S, p: f64, v: f64, min_out: u64, fbp: u64, curve: (u64, u64), st: Option<PoolSt>, /// the coin's newest trade was the pool's
    in_pool: bool, acc: Acc, /// the cost is an estimate until our stream shows the transaction; the signature of the fill
    est: Option<[u8; 64]>, rows: Vec<(u64, u32, f64, bool)>, tries: u32, last_sell: u64, /// the last sale was seen to fail
    seen_fail: bool, /// fees of its failed sales (booked at once; in the record of the bag's result) · a person was called
    sfee: u64, called: bool, lane_wait: Option<u64>, waits: bool, full: Option<u64>, asked_at: u64, said_at: u64, probe_at: u64, closes: u32, left_at: u64, /// times, ns: feed, forecast, the limits passed and the loop asked, its answer, bytes handed over
    t: [u64; 5], t_exit: u64, sell_us: f32, cv_id: u64, gone: Option<u64>, restart: bool, out: i64, t_fill: Option<Instant> }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub picks: u64, pub buys: u64, pub copies: u64, pub fills: u64, pub failed: u64, pub not_landed: u64, pub unseen: u64, pub sales: u64, pub sells: u64, pub sold: u64, pub wins: u64, pub sell_fail: u64, pub given_up: u64, pub adopted: u64, pub to_pool: u64, pub waited: u64, pub skips: BTreeMap<&'static str, u64>, pub exits: BTreeMap<String, u64>, pub res: BTreeMap<String, u64>, pub most_bags: u64, pub most_out: u64, pub bytes: usize, pub rpc: u64, pub bl_would: u64 }
/// how a signed transaction leaves: the run's lanes; the replay's model of a chain (ps131_cvdry.rs); a test's list
pub enum Wire { Paths(Arc<send::Paths>, tokio::runtime::Handle), Sim(Arc<send::Paths>, Box<super::ps131_cvdry::Sim>), Test(Arc<send::Paths>, Vec<(String, Vec<u8>)>) }
/// an answer of a node: our account of a bag's coin (None: nobody answered); the curve (V, tokens, full) and the pool (address, its coin's creator, state) of a bag that waits
#[derive(Clone, Debug)]
pub struct Said { pub n: u64, pub tokens: Option<Option<u64>>, pub curve: Option<(u64, u64, bool)>, pub pool: Option<(PoolI, PoolSt)> }
pub type Ans = Arc<Mutex<Vec<Said>>>;
pub type Wake = Box<dyn Fn(CvAsk) + Send>;

pub struct Lv {
    pub k: LKeysV, user: Pk, key: Arc<SigningKey>, rpc: Arc<rpc::Rpc>, out: crossbeam_channel::Sender<Out>, pub sh: Arc<LSh>, pub tie: Arc<Tie>, pub wire: Wire, dry: bool, size_top: u64, g: ps43_guard::G43, path: Option<Arc<send::Path>>, nonces: Option<Arc<noncefan::Pool>>, wake: Wake,
    bags: BTreeMap<u64, Bag>, by: FxHashMap<u64, u64>, pend: FxHashMap<[u8; 64], Tr>, pub n: Cnt, rc: gd::Recipients, clock: u64, ans: Ans, pub asks: Vec<u64>, pub book: Book, said: FxHashMap<(u64, &'static str), u64>, late: FxHashMap<u64, Pk>, /// coins our wallet has an account of that nobody of us tracks: every buy would fail at its create
    bad: FxHashSet<u64>, blind: bool, errs: Arc<Mutex<BTreeMap<String, u64>>>,
    us_ask: Ring, us_ans: Ring, us_out: Ring, us_sell: Ring, ms_land: Ring, /// when the run's stop was first seen
    stop_at: Option<Instant>, all_was: bool, /// buys in a row our own stream showed nothing of
    unseen_row: u64, /// bags booked by an estimate (nobody showed the sale): what was taken as come in
    guess: FxHashMap<u64, i64>, /// tests: the clock of the buys a day runs ahead
    pub ahead: u64, next: u64,
}
fn sol(x: u64) -> f64 { x as f64 / 1e9 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
impl Lv {
    #[allow(clippy::too_many_arguments)]
    pub fn new(k: LKeysV, user: Pk, key: Arc<SigningKey>, rpc: Arc<rpc::Rpc>, out: crossbeam_channel::Sender<Out>, sh: Arc<LSh>, tie: Arc<Tie>, wire: Wire, dry: bool, size_top: u64, g: (Pk, Option<Pk>), path: Option<Arc<send::Path>>, nonces: Option<Arc<noncefan::Pool>>, wake: Wake, book: Book) -> Lv {
        let next = book.c.last_n; Lv { k, user, key, rpc, out, sh, tie, wire, dry, size_top, g: super::ps101_sl1live::guard(g.0, g.1), path, nonces, wake, bags: BTreeMap::new(), by: FxHashMap::default(), pend: FxHashMap::default(), n: Cnt::default(), rc: gd::Recipients::default(), clock: 0, ans: Ans::default(), asks: Vec::new(), book, said: FxHashMap::default(), late: FxHashMap::default(), bad: FxHashSet::default(), blind: false,
            errs: Default::default(), us_ask: Ring::default(), us_ans: Ring::default(), us_out: Ring::default(), us_sell: Ring::default(), ms_land: Ring::default(), stop_at: None, all_was: false, unseen_row: 0, guess: FxHashMap::default(), ahead: 0, next }
    }
    fn rec(&self, ev: &str, mut v: serde_json::Value) { v["ev"] = ev.into(); v["part"] = "live".into(); v["t"] = now_ns().into(); if self.dry { v["dry"] = true.into(); } let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    fn aloud(&self, lv: arbx::alerts::Level, id: &'static str, key: &str, head: &str, body: String) { if !self.dry { tg::raise(lv, id, key, if matches!(lv, arbx::alerts::Level::Critical) { "🛑" } else { "⏸️" }, head, arbx::alerts::format::Body::new().txt(&body), false); } }
    fn paths(&self) -> &Arc<send::Paths> { match &self.wire { Wire::Paths(p, _) | Wire::Sim(p, _) | Wire::Test(p, _) => p } }
    fn now_s(&self) -> u64 { now_ns() / 1_000_000_000 + self.ahead }
    /// what a buy costs: the size written by hand under the run's own cap for a buy
    pub fn size(&self) -> u64 { self.k.size.unwrap_or(0).min(self.size_top) }
    /// SOL in bags and in buys on their way (at cost, or the size), how many they are, how many of them are not filled yet
    fn out_now(&self) -> (u64, u64, u64) { self.bags.values().filter(|b| b.s != S::Left).fold((0, 0, 0), |a, b| (a.0 + b.f.cost.max(b.f.size), a.1 + 1, a.2 + b.f.fill.is_none() as u64)) }
    fn lost(&self) -> i64 { self.book.c.lost() }

    pub fn on_msg(&mut self, m: LIn) {
        match m {
            LIn::Pick(p) => self.pick(*p), LIn::Row(r) => self.row(*r), LIn::Ans(n, mint, r) => self.answered(n, mint, r), LIn::Own(x) => self.own(&x),
            LIn::Pool(coin, p) => if let Some(b) = self.by.get(&coin).and_then(|n| self.bags.get_mut(n)) { if b.f.pool.is_none_or(|q| q.pool != p.pool) { b.f.pool = Some(p); let (n, f) = (b.f.n, b.f.first); self.book.pool(n, &p, f); } },
            LIn::Turn => { let v: Vec<u64> = self.bags.values().filter(|b| b.s == S::Open).map(|b| b.f.n).collect(); for n in v { self.exit(n, "day_turn"); } }
            LIn::Dead => { self.blind = true; let v: Vec<u64> = self.bags.values().filter(|b| b.s == S::Open).map(|b| b.f.n).collect(); for n in v { self.exit(n, "notes_gone"); } }
            LIn::Set(k) => { self.k = *k; self.limits(); } LIn::Fresh => { self.n.sell_fail = 0; self.unseen_row = 0; self.blind = false; self.limits(); } LIn::Finish(_) => {}
        }
        self.share();
    }

    // ---- the buy ----
    /// a pick that is not bought: counted each time, written once a coin and reason in 1,000 slots
    fn skip(&mut self, p: (u64, Pk, u64, f64, bool), why: &'static str) {
        *self.n.skips.entry(why).or_default() += 1; if self.said.len() > 8_192 { let c = self.clock; self.said.retain(|_, s| *s + 1_000 > c); }
        let new = self.said.get(&(p.0, why)).is_none_or(|s| *s + 1_000 <= p.2); if new { self.said.insert((p.0, why), p.2); self.rec("cv_skip", serde_json::json!({"mint": b58(&p.1), "slot": p.2, "p": p.3, "venue": if p.4 { "pool" } else { "curve" }, "why": why})); }
    }
    /// what is asked before a buy, in this order; the first "no"
    fn gate(&self, p: &Pick) -> Option<&'static str> {
        if !self.sh.live.load(Ordering::SeqCst) { return Some("not_live"); } if self.sh.stop.load(Ordering::SeqCst) || DIP_NO_FIRE.load(Ordering::Relaxed) || fires_paused() { return Some("stopped"); }
        if self.sh.hold.load(Ordering::SeqCst) { return Some("run_pauses"); } if self.sh.all.load(Ordering::SeqCst) || self.k.sell_all { return Some("sell_all"); } if self.sh.cap.load(Ordering::SeqCst) { return Some("limit"); } if self.blind { return Some("notes_gone"); } if self.bad.contains(&p.coin) { return Some("account_there"); }
        if p.pool.is_some() { if !self.k.pool { return Some("cv_pool_off"); } if self.sh.alt.lock().unwrap_or_else(|e| e.into_inner()).is_none() { return Some("no_lookup_table"); } } else { if !self.k.curve { return Some("cv_curve_off"); } if p.creator.is_none() { return Some("no_launch_accounts"); } }
        let size = self.size(); if size == 0 { return Some("no_size"); } if p.pool.is_none() && p.v + sol(size) > V_CAP { return Some("curve_full"); }
        let (out, bags, fly) = self.out_now(); if bags >= self.k.bags.unwrap_or(0) { return Some("cv_bags"); } if out + size > self.k.out.unwrap_or(0) { return Some("cv_out"); }
        // (the loss cap and the buys of a day hold also when everything that is out goes to nothing and everything on its way fills)
        if self.lost() + (out + size) as i64 > self.k.loss_cap.unwrap_or(0) as i64 { return Some("cv_loss_cap"); } if self.book.c.day(self.now_s()) + fly + 1 > self.k.buys_day.unwrap_or(0) { return Some("cv_buys_day"); }
        // (what the other arms need of the balance stays: no gate of theirs may close because of CV)
        let bal = ACCT.bal.load(Ordering::SeqCst); let way: u64 = self.bags.values().filter(|b| matches!(b.s, S::Asked | S::Fly | S::Doubt)).map(|b| b.f.size + 5_000_000).sum(); if bal > 0 && bal < size + 5_000_000 + way + ACCT.reserved.load(Ordering::SeqCst) + self.k.keep.unwrap_or(self.sh.keep.load(Ordering::SeqCst)) { return Some("balance"); }
        if self.nonces.as_ref().is_none_or(|n| n.counts().0 == 0) { return Some("no_nonce"); } None
    }
    fn pick(&mut self, p: Pick) {
        if let Wire::Sim(_, s) = &mut self.wire { s.sees(p.mint, (p.pool.is_none()).then_some(p.curve), p.pool, p.v, p.slot); }
        self.n.picks += 1; let id = (p.coin, p.mint, p.slot, p.p, p.pool.is_some());
        let why = if self.by.contains_key(&p.coin) { return } else { self.gate(&p) }; if let Some(w) = why { self.skip(id, w); self.tie.let_go(p.coin); return; }
        let size = self.size(); let cap = self.k.price_cap; let min = match &p.pool { Some((_, st)) => cl::least_pool(st, size, cap), None => cl::least_curve(p.curve.0, p.curve.1, size, p.fbp, cap) };
        let Some(min_out) = min else { self.skip(id, "no_quote"); self.tie.let_go(p.coin); return };
        self.next += 1; let n = self.next; let t = now_ns();
        let f = BagF { n, mint: p.mint, in_pool: p.pool.is_some(), size, dl: p.slot + self.k.dl_n, slot: p.slot, creator: p.creator.unwrap_or_default(), bb: *arbx::snipe::DEFAULT_BUYBACK, fill: None, tokens: 0, sol: 0, cost: 0, pool: p.pool.map(|x| x.0), first: if p.pool.is_some() { Some(p.first.unwrap_or(p.slot)) } else { None }, exit: None };
        let b = Bag { coin: p.coin, s: S::Asked, p: p.p, v: p.v, min_out, fbp: p.fbp, curve: p.curve, st: p.pool.map(|x| x.1), in_pool: p.pool.is_some(), acc: Acc { mint: p.mint, cost: 0, s: AS::Out }, est: None, rows: Vec::new(), tries: 0, last_sell: 0, seen_fail: false, sfee: 0, called: false, lane_wait: None, waits: false, full: None, asked_at: self.clock, said_at: 0, probe_at: 0, closes: 0, left_at: 0, t: [p.t_rx, p.t_ready, t, 0, 0], t_exit: 0, sell_us: 0.0, cv_id: p.cv_id, gone: None, restart: false, out: 0, t_fill: None, f };
        self.us_ask.add(t.saturating_sub(p.t_ready) as f32 / 1e3); self.bags.insert(n, b); self.by.insert(p.coin, n); (self.wake)(CvAsk { n, mint: p.mint, in_pool: p.pool.is_some(), user: p.user, slot: p.slot, cost: size, t });
    }
    /// the main loop's word: the coin is CV's (the lock is taken), or why not
    fn answered(&mut self, n: u64, mint: Pk, r: std::result::Result<(), &'static str>) {
        let now = now_ns(); let Some(b) = self.bags.get_mut(&n).filter(|b| b.s == S::Asked) else { self.late.remove(&n); if r.is_ok() { lock::free(&mint); } return };
        b.t[3] = now; let (id, ask) = ((b.coin, mint, b.f.slot, b.p, b.f.in_pool), b.t[2]); self.us_ans.add(now.saturating_sub(ask) as f32 / 1e3);
        match r { Err(w) => { self.forget(n); self.skip(id, w); } Ok(()) => if let Err(w) = self.send_buy(n) { self.forget(n); lock::free(&mint); self.skip(id, w); } }
    }
    /// a bag that never was, or is over: out of the maps, the notes' thread may pick the coin again
    fn forget(&mut self, n: u64) { if let Some(b) = self.bags.remove(&n) { self.by.remove(&b.coin); self.tie.let_go(b.coin); } }
    /// the lanes of a buy: those written by hand, else the slot's leader's as every reactive buy takes them; never NOZOMI or Helius; one whose budget the other arms need is passed over
    fn lanes(&self, sale: bool) -> Vec<Arc<send::Path>> {
        let by = |v: &[String]| v.iter().filter_map(|l| self.paths().index(l).map(|j| self.paths().list[j].clone())).collect::<Vec<_>>();
        let leader = || self.path.as_ref().map(|p| lat::buy_paths(p, ALSO_PATH.get(), Some(self.clock)).0).unwrap_or_default();
        let v: Vec<Arc<send::Path>> = match (sale, if sale { &self.k.sell_lanes } else { &self.k.lanes }) { (_, l) if !l.is_empty() => by(l), (false, _) => leader(),
            // a sale: the leader's lanes too, and the run's own sale lanes that want no tip
            (true, _) => { let mut v = leader(); for f in self.path.iter().map(sp).chain(SELL_FANOUT.get().into_iter().flatten()).chain(SELL_FALLBACK.get()) { if !v.iter().any(|x| x.name == f.name) && (v.is_empty() || f.tip(0).is_none_or(|t| t.1 == 0)) { v.push(f.clone()); } } v } };
        v.into_iter().filter(|p| !lane_no(&p.name, p.kind, p.host())).collect()
    }
    fn send_buy(&mut self, n: u64) -> std::result::Result<(), &'static str> {
        // (between the question and the answer a limit, a pause or the word "log" may have come)
        if !self.sh.live.load(Ordering::SeqCst) || self.sh.cap.load(Ordering::SeqCst) { return Err("not_live"); } if self.sh.stop.load(Ordering::SeqCst) || self.sh.hold.load(Ordering::SeqCst) || self.sh.all.load(Ordering::SeqCst) || DIP_NO_FIRE.load(Ordering::Relaxed) { return Err("stopped"); }
        let (f, min_out) = { let b = &self.bags[&n]; (b.f.clone(), b.min_out) }; if self.clock > f.dl { return Err("late"); }
        // half of a lane's budget stays with the arms that hammer it
        let lanes: Vec<Arc<send::Path>> = self.lanes(false).into_iter().filter(|p| p.budget_room().is_none_or(|(free, per)| free > per / 2)).filter(|p| p.fast_budget()).collect(); if lanes.is_empty() { return Err("no_lane"); }
        let alt = if f.in_pool { Some(self.sh.alt.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("no_lookup_table")?) } else { None };
        let pool = self.nonces.clone().ok_or("no_nonce")?; let lease = pool.take().ok_or("no_nonce")?;
        let mut txs = Vec::new();
        for p in &lanes { match self.buy_tx(&f, min_out, p, &lease, alt.as_deref()) { Ok(x) => txs.push((p.clone(), x)), Err(e) => { pool.give_back(&lease); return Err(e); } } }
        // ON PAPER BEFORE ON THE WIRE: the bag's line is in the file before its first copy leaves
        self.book.buy(&f, self.now_s()); if self.book.err.is_some() { pool.give_back(&lease); self.book.step(serde_json::json!({"e": "nofill", "n": n, "fee": 0})); self.limits(); return Err("bags_file"); }
        pool.fired(&lease, Some(f.dl)); let b = self.bags.get_mut(&n).unwrap(); b.s = S::Fly; b.acc = Acc::fly(f.mint); let mut sent = Vec::new(); let t = now_ns();
        for (p, (raw, sig, tip, tips)) in txs { self.n.bytes = self.n.bytes.max(raw.len()); self.n.copies += 1; self.pend.insert(sig, Tr { n, kind: Kind::Buy, slot: self.clock, tip, tips, lane: p.name.clone(), t, close: false }); sent.push(serde_json::json!({"lane": p.name, "sig": bs58::encode(&sig).into_string(), "tip": tip, "bytes": raw.len()})); self.put(p, Arc::new(raw)); }
        let tt = { let b = self.bags.get_mut(&n).unwrap(); b.t[4] = now_ns(); b.t }; let us = |a: usize, c: usize| (tt[c].saturating_sub(tt[a])) as f64 / 1e3; self.us_out.add(us(1, 4) as f32); self.n.buys += 1;
        let (out, bags, _) = { let o = self.out_now(); self.n.most_out = self.n.most_out.max(o.0); self.n.most_bags = self.n.most_bags.max(o.1); o }; let b = &self.bags[&n]; let cu = if f.in_pool { CU_POOL } else { CU_CURVE };
        self.rec("cv_buy", serde_json::json!({"id": n, "cv_id": b.cv_id, "mint": b58(&f.mint), "venue": if f.in_pool { "pool" } else { "curve" }, "pool": f.pool.map(|p| b58(&p.pool)), "slot": f.slot, "clock": self.clock, "deadline": f.dl, "n": self.k.dl_n, "p": b.p, "V": b.v, "size": f.size, "min_out": min_out, "price_cap": self.k.price_cap.map(|c| r6(c - 1.0)), "cu_limit": cu, "cu_price": self.k.cu_price, "fee": self.k.fee(cu), "nonce": b58(&lease.key), "leader": lat::leader_of(self.clock).map(|l| l.1), "copies": sent, "bags": bags, "out_now": out,
            "us": {"feed_to_forecast": us(0, 1), "forecast_to_asked": us(1, 2), "asked_to_answer": us(2, 3), "answer_to_out": us(3, 4), "forecast_to_out": us(1, 4)}}));
        Ok(())
    }
    /// one copy: the nonce first, the lane's tip, then the buy with the guard (pure but for the signature)
    fn buy_tx(&self, f: &BagF, min_out: u64, path: &Arc<send::Path>, lease: &noncefan::Lease, alt: Option<&build::Alt>) -> std::result::Result<(Vec<u8>, [u8; 64], u64, u8), &'static str> {
        let g = self.g.ix(self.user, f.dl, &ps43_guard::HSet::default(), 0, None);
        let ixs = match (f.in_pool, f.pool) {
            (true, Some(p)) => { let keys = gd::PoolKeys::new(p.pool, f.mint, p.creator, p.prog); gd::buy_tx_ixs(&keys, self.user, &self.recipients(&p), f.size, min_out, CU_POOL, self.k.cu_price, Some(g)) }
            (true, None) => return Err("no_pool"), _ => { let l = launch(f); pl::attempt_ixs(self.user, &l, f.size, min_out, CU_CURVE, self.k.cu_price, g, None).0 }
        };
        self.sign(vec![build::advance_nonce_ix(lease.key, self.user)], ixs, std::slice::from_ref(path), lease.value, alt, &[lease.key])
    }
    /// the fee accounts our instructions may name: the built-in list, unless the pool's newest trade paid one that is not in it (a mayhem coin, a changed list): then that one
    fn recipients(&self, p: &PoolI) -> gd::Recipients { if p.fee_to == [0; 32] || self.rc.protocol.contains(&p.fee_to) { self.rc.clone() } else { gd::Recipients { protocol: vec![p.fee_to], buyback: self.rc.buyback.clone() } } }
    /// head, one tip a lane family, the instructions -> the signed transaction, its signature, the tips and how many
    fn sign(&self, head: Vec<build::Ix>, ixs: Vec<build::Ix>, lanes: &[Arc<send::Path>], bh: [u8; 32], alt: Option<&build::Alt>, keep: &[Pk]) -> std::result::Result<(Vec<u8>, [u8; 64], u64, u8), &'static str> {
        let ovr: Vec<(String, u64)> = self.k.tip.map(|t| lanes.iter().filter(|p| p.tip(0).is_some_and(|x| x.1 > 0)).map(|p| (p.name.clone(), t.max(p.kind.min_tip()))).collect()).unwrap_or_default(); let tips = lat::tips_for_o(lanes, &ovr); let mut keep = keep.to_vec(); keep.extend(tips.iter().map(|t| t.0)); let h = head.len() as u8;
        let v: Vec<build::Ix> = head.into_iter().chain(tips.iter().map(|(t, l)| build::transfer_ix(self.user, *t, *l))).chain(ixs).collect(); let alts: Vec<&build::Alt> = alt.into_iter().collect();
        let raw = build::sign(&build::compile_v0(self.user, &v, bh, &alts, &keep).map_err(|_| "compile")?, &self.key); if raw.len() > 1232 { return Err("tx_size"); } let sig: [u8; 64] = raw.get(1..65).and_then(|s| s.try_into().ok()).ok_or("sign")?;
        Ok((raw, sig, tips.iter().map(|t| t.1).sum(), h + tips.len() as u8))
    }
    /// the bytes leave (the caller took the lane's slot)
    fn put(&mut self, path: Arc<send::Path>, raw: Arc<Vec<u8>>) {
        match &mut self.wire {
            Wire::Test(_, v) => v.push((path.name.clone(), raw.to_vec())), Wire::Sim(_, s) => { s.port(&path, &raw); s.sent(&path.name, &raw, self.clock) }
            Wire::Paths(_, h) => { let errs = self.errs.clone(); h.spawn(async move { if let Err(e) = path.send_prepaid(&raw, None).await { let why = e.code.map(str::to_string).or(e.status.map(|s| s.to_string())).unwrap_or_else(|| "no_answer".into()); *errs.lock().unwrap_or_else(|e| e.into_inner()).entry(format!("{}: {why}", path.name)).or_default() += 1; } }); }
        }
    }

    // ---- what the streams show ----
    fn own(&mut self, x: &OwnTx) {
        // a fill the main feed showed first: our own stream's copy says what the wallet really paid
        if let (Some(d), Some(n)) = (x.delta, self.bags.iter().find(|b| b.1.est == Some(x.sig)).map(|b| *b.0)) { let b = self.bags.get_mut(&n).unwrap(); b.est = None; let c = (-d).max(0) as u64; if x.ok && c > 0 && c != b.f.cost { b.f.cost = c; b.acc.cost(c); self.book.step(serde_json::json!({"e": "cost", "n": n, "cost": c})); } return; }
        // (the main feed's copy of a SALE is left to our own stream: only that one says what came in)
        if x.delta.is_none() && self.pend.get(&x.sig).is_some_and(|t| t.kind != Kind::Buy) { return; }
        let Some(tr) = self.pend.remove(&x.sig) else { return }; if x.delta.is_some() { self.unseen_row = 0; } let at = |i: u8| x.err_ix == Some(tr.tips + i);
        let res: String = if x.ok { "ok".into() } else { match tr.kind {
            // (behind the nonce and the tip: CU limit, CU price, the guard, the create of our account)
            Kind::Buy if at(2) => "deadline".into(), Kind::Buy if at(3) => "have_account".into(), Kind::Buy if x.err == Some(gd::ERR_BUY_CAP) || x.err == Some(6042) => "price".into(), _ if x.err == Some(E_FULL) => "curve_full".into(), _ => format!("failed{}", x.err.map(|e| format!(":{e}")).unwrap_or_default()) } };
        let kind = match tr.kind { Kind::Buy => "buy", Kind::Sell(_) => "sell", Kind::Close => "close" }; *self.n.res.entry(format!("{kind}:{}", res.split(':').next().unwrap_or(""))).or_default() += 1;
        let paid = x.fee + if x.ok { tr.tip } else { 0 }; self.ms_land.add((x.t.saturating_sub(tr.t)) as f32 / 1e6); let land = serde_json::json!({"sig": bs58::encode(&x.sig).into_string(), "lane": tr.lane, "res": res, "err": x.err, "err_ix": x.err_ix, "sent_slot": tr.slot, "slot": x.slot, "idx": x.idx, "fee": x.fee, "tip": if x.ok { tr.tip } else { 0 }, "ms": (x.t as f64 - tr.t as f64) / 1e6});
        // a transaction of a bag that is over (a second sale that came too late, a copy of a buy behind its deadline): its fee is paid all the same
        let alive = self.bags.get(&tr.n).is_some_and(|b| match tr.kind { Kind::Buy => matches!(b.s, S::Fly | S::Doubt), Kind::Sell(_) => b.s == S::Exit, Kind::Close => true });
        if !alive && tr.kind == Kind::Buy { if x.ok { self.rec("cv_bag", serde_json::json!({"id": tr.n, "what": "A BUY LANDED BEHIND ITS END: SELL BY HAND", "land": land})); self.line(format!("  CV #{}: A BUY OF OURS LANDED after it was given up: SELL BY HAND: {land}", tr.n)); self.aloud(arbx::alerts::Level::Critical, "dip_cv_late", "late", "CV: a buy landed after it was given up", land.to_string()); self.money(x.delta.unwrap_or(-(paid as i64))); } else { self.fee_of(x.fee); } self.limits(); return; }
        // (the sale of a bag that was booked by an estimate shows after all: what was guessed is taken back, or the sale would count twice)
        if !alive { let guess = if x.ok && matches!(tr.kind, Kind::Sell(_)) { self.guess.remove(&tr.n).unwrap_or(0) } else { 0 }; if x.ok { self.money(x.delta.unwrap_or(-(paid as i64)) - guess); } else { self.fee_of(x.fee); } self.limits(); return; }
        match tr.kind {
            Kind::Buy => { self.pend.retain(|_, t| !(t.n == tr.n && t.kind == Kind::Buy)); match x.trade.filter(|e| x.ok && e.1 && self.bags.get(&tr.n).is_some_and(|b| b.f.mint == e.0 || b.f.pool.is_some_and(|p| p.pool == e.0))) {
                Some((_, _, tokens, sol)) => { let cost = x.delta.map(|d| (-d).max(0) as u64).filter(|c| *c >= sol).unwrap_or(sol + paid + RENT); self.filled(tr.n, (x.slot, x.idx), tokens, sol, cost, x.delta.is_none().then_some(x.sig), "stream", land); }
                // it landed but its trade cannot be read, or our account is there already: our account is asked
                None if x.ok || res == "have_account" => { if !x.ok { self.fee_of(x.fee); if let Some(b) = self.bags.get(&tr.n) { self.bad.insert(b.coin); } } self.doubt(tr.n); }
                // (one nonce: the copy that failed on chain used it up, no other copy can land)
                None => self.nofill(tr.n, x.fee, "failed", land) } }
            Kind::Sell(_) => { let Some(b) = self.bags.get_mut(&tr.n) else { return };
                if x.ok { let out = x.delta.unwrap_or_else(|| x.trade.map_or(0, |t| t.3 as i64) - paid as i64 + if tr.close { RENT as i64 } else { 0 }); b.out += out; if !tr.close { b.left_at = x.slot; } self.sold(tr.n, (x.slot, x.idx), Some(land), tr.close); }
                else { b.sfee += x.fee; if x.err == Some(E_FULL) { b.full.get_or_insert(x.slot); if b.v <= V_FULL { b.v = V_CAP + 0.1; } } b.seen_fail = true; if b.tries <= FAIL_AT_ONCE { b.last_sell = 0; } let v = serde_json::json!({"id": tr.n, "what": "failed", "fee": x.fee, "land": land}); self.fee_of(x.fee); self.rec("cv_sale", v); self.n.sell_fail += 1; self.limits(); } }
            Kind::Close => if x.ok { self.money(x.delta.unwrap_or(RENT as i64 - paid as i64)); self.over(tr.n); } else { self.fee_of(x.fee); }
        }
        self.limits(); self.share();
    }
    /// the fee of a transaction that failed on chain and ended no bag (a sale, a close, a buy whose bag is in question): in the run's books at once, and under "cv_fee_cap"
    fn fee_of(&mut self, fee: u64) { ACCT.realized.fetch_sub(fee as i64, Ordering::SeqCst); self.book.step(serde_json::json!({"e": "fee", "fee": fee})); }
    /// money outside a bag's own sum
    fn money(&mut self, v: i64) { if v == 0 { return; } ACCT.realized.fetch_add(v, Ordering::SeqCst); self.book.step(serde_json::json!({"e": "money", "net": v})); }
    #[allow(clippy::too_many_arguments)]
    fn filled(&mut self, n: u64, at: (u64, u32), tokens: u64, sol_in: u64, cost: u64, est: Option<[u8; 64]>, via: &'static str, land: serde_json::Value) {
        let t = self.now_s(); let clock = self.clock; let Some(b) = self.bags.get_mut(&n) else { return }; b.s = S::Open; b.est = est; b.f.fill = Some((at.0, at.1 as u64)); b.f.tokens = tokens; b.f.sol = sol_in; b.f.cost = cost; b.acc.open(cost, at.0); b.t_fill = Some(Instant::now()); self.n.fills += 1;
        self.book.step(serde_json::json!({"e": "fill", "n": n, "slot": at.0, "idx": at.1, "tokens": tokens, "sol": sol_in, "cost": cost, "t": t}));
        let b = &self.bags[&n]; self.rec("cv_land", serde_json::json!({"id": n, "mint": b58(&b.f.mint), "result": "filled", "via": via, "slot": at.0, "idx": at.1, "slots_behind": at.0 as i64 - b.f.slot as i64, "tokens": tokens, "sol_in": sol_in, "cost": cost, "min_out": b.min_out, "land": land, "run_net": self.book.c.net}));
        self.line(format!("  CV BUY #{n} {} FILLED | {:.4} SOL in the {} | slot {} idx {} ({} behind the trigger) {via} | bags {}", b58(&b.f.mint), sol(sol_in), if b.f.in_pool { "pool" } else { "curve" }, at.0, at.1, at.0 as i64 - b.f.slot as i64, self.out_now().1));
        // the moments behind our place that came before we knew it
        let b = self.bags.get_mut(&n).unwrap(); let rows = std::mem::take(&mut b.rows); let first = rows.iter().find(|r| (r.0, r.1) > at && r.2 < BAR_SELL).copied(); let all = self.sh.stop.load(Ordering::SeqCst) || self.sh.all.load(Ordering::SeqCst) || self.k.sell_all;
        if all { self.exit(n, "sell_all"); } else if self.blind { self.exit(n, "notes_gone"); } else if let Some(r) = first { self.exit_by(n, "forecast", Some(r.2), r.3); } else if clock >= at.0 + TMAX as u64 { self.exit(n, "1000_slots"); }
        self.share();
    }
    /// the buy did not become a bag
    fn nofill(&mut self, n: u64, fee: u64, what: &'static str, land: serde_json::Value) {
        let Some(mut b) = self.bags.remove(&n) else { return }; self.by.remove(&b.coin); b.acc.done(0); if what == "failed" { self.n.failed += 1; } else { self.n.not_landed += 1; }
        if fee > 0 { ACCT.realized.fetch_sub(fee as i64, Ordering::SeqCst); } self.book.step(serde_json::json!({"e": "nofill", "n": n, "fee": fee})); lock::free(&b.f.mint); self.tie.let_go(b.coin);
        self.rec("cv_land", serde_json::json!({"id": n, "mint": b58(&b.f.mint), "result": what, "fee": fee, "deadline": b.f.dl, "land": land, "run_net": self.book.c.net})); self.limits();
    }

    // ---- the coin's trades ----
    fn row(&mut self, r: RowV) {
        let Some(&n) = self.by.get(&r.coin) else { return }; if let Wire::Sim(_, s) = &mut self.wire { s.sees(self.bags[&n].f.mint, r.curve, r.pool, r.v, r.slot); } let Some(b) = self.bags.get_mut(&n) else { return }; b.v = r.v;
        if r.curve.is_some() && b.f.first.is_some() { b.v = V_CAP + 0.1; return; }
        if let Some(c) = r.curve { b.curve = c; b.in_pool = false; if r.v > V_FULL { b.full.get_or_insert(r.slot); } }
        if let Some((p, st)) = r.pool { b.st = Some(st); b.in_pool = true; let new = b.f.pool != Some(p) || b.f.first.is_none(); b.f.pool = Some(p); if b.f.first.is_none() { b.f.first = Some(r.slot); } if new { let f = b.f.first; self.book.pool(n, &p, f); if !self.bags[&n].f.in_pool { self.rec("cv_bag", serde_json::json!({"id": n, "mint": b58(&self.bags[&n].f.mint), "what": "pool_first_trade", "slot": r.slot, "pool": b58(&p.pool)})); } } }
        let b = self.bags.get_mut(&n).unwrap(); let Some(d) = r.dec else { return };
        match b.s { S::Asked | S::Fly | S::Doubt => if b.rows.len() < 512 { b.rows.push((r.slot, r.idx, d, r.pool.is_some())); }, S::Open => { let f = b.f.fill.unwrap_or((0, 0)); if (r.slot, r.idx as u64) > f && d < BAR_SELL { b.t_exit = r.t_ready; self.exit_by(n, "forecast", Some(d), r.pool.is_some()); } } _ => {} }
    }

    // ---- the sale ----
    fn exit(&mut self, n: u64, why: &str) { let p = self.bags.get(&n).is_some_and(|b| b.in_pool); self.exit_by(n, why, None, p); }
    /// the word to sell: kept in the file, the first round leaves at once
    fn exit_by(&mut self, n: u64, why: &str, p: Option<f64>, behind_pool: bool) {
        let clock = self.clock; let Some(b) = self.bags.get_mut(&n).filter(|b| b.s == S::Open) else { return }; b.s = S::Exit; if b.t_exit == 0 { b.t_exit = now_ns(); } b.f.exit = Some((why.into(), clock, behind_pool)); self.n.sales += 1; *self.n.exits.entry(why.into()).or_default() += 1;
        let t0 = b.t_exit; self.sell(n, true); let b = &self.bags[&n]; let us = if b.sell_us > 0.0 { Some(b.sell_us) } else { None }; if let Some(u) = us { self.us_sell.add(u); }
        // (the file and the record behind the send: a sale waits for neither)
        self.book.step(serde_json::json!({"e": "exit", "n": n, "why": why, "slot": clock, "behind_pool": behind_pool}));
        let b = &self.bags[&n]; self.rec("cv_sale", serde_json::json!({"id": n, "mint": b58(&b.f.mint), "what": "decided", "why": why, "p": p, "slot": clock, "V": b.v, "behind_a_pool_trade": behind_pool, "waits_for_the_pool": b.waits, "held": clock.saturating_sub(b.f.fill.map_or(clock, |f| f.0)), "word_to_out_us": us, "t_word": t0}));
    }
    /// one round of the sale: one transaction with a tip for each lane, handed to every lane that has room. `round`: a new try
    fn sell(&mut self, n: u64, round: bool) {
        let clock = self.clock; let now_all = self.sh.stop.load(Ordering::SeqCst) || self.sh.all.load(Ordering::SeqCst) || self.k.sell_all; let Some(b) = self.bags.get(&n) else { return }; let behind = b.f.exit.as_ref().is_some_and(|e| e.2);
        let way = cl::way(behind, b.v, b.f.first.filter(|_| b.f.pool.is_some()), clock, now_all || b.restart);
        if way == Way::Wait { let b = self.bags.get_mut(&n).unwrap(); if !b.waits { b.waits = true; b.full.get_or_insert(clock); self.n.waited += 1; let (m, v, f) = (b58(&b.f.mint), b.v, b.f.first); if let Some(b) = self.bags.get_mut(&n) { b.acc.selling(false); } self.rec("cv_bag", serde_json::json!({"id": n, "mint": m, "what": "full_curve_waits_for_the_pool", "slot": clock, "V": v, "pool_first_trade": f})); } return; }
        let all = self.lanes(true); let lanes: Vec<Arc<send::Path>> = all.iter().filter(|p| p.fast_budget()).cloned().collect(); let b = self.bags.get_mut(&n).unwrap(); b.waits = false;
        // no lane has room now: nothing is sent, and it is due again at every step as the same try
        if lanes.is_empty() { if b.lane_wait.is_none() { b.lane_wait = Some(clock); *self.n.skips.entry("sale_waits_for_a_lane").or_default() += 1; } return; }
        if round || b.lane_wait.is_some() { b.tries += 1; } b.lane_wait = None; b.last_sell = clock; b.seen_fail = false; let k = b.tries; let (f, fbp, curve, st, clean) = (b.f.clone(), b.fbp, b.curve, b.st, b.closes == 0); let price = self.k.cu_price + k as u64;
        // the account goes with the sale (its rent comes back); from the third try on it is left open: a token of somebody else's in it would fail the close, and the sale with it
        let close = k <= 2 && clean; let pool = way == Way::Pool;
        // "cv_sale_floor" (off: the frozen form): the first three rounds of a sale by the rule ask for so much of the last price; then any price, so that no bag stays for it
        let sf = self.k.sale_floor; let least = move |est: u64| match sf { Some(x) if k <= 3 && !now_all => (est as f64 * (1.0 - x)) as u64, _ => 0 }.max(LEAST_SOL);
        let (ixs, est) = if pool { let p = f.pool.unwrap(); let keys = gd::PoolKeys::new(p.pool, f.mint, p.creator, p.prog); let est = st.and_then(|s| s.sell_out(f.tokens)).unwrap_or(0); (gd::sell_tx_ixs(&keys, self.user, &self.recipients(&p), f.tokens, least(est), CU_SELL_POOL, price, close), est) }
            else { let est = (arbx::dip::sell_sol_out(curve.0, curve.1, f.tokens) as f64 * (1.0 - fbp as f64 / 1e4)) as u64; let mut v = snipe_build::sell_message_ixs(self.user, &launch(&f), f.tokens, least(est), CU_SELL_CURVE, price, false); if !close { v.pop(); } (v, est) };
        let bh = crate::cached_blockhash(Duration::from_secs(20)).map(|x| x.0); let r = bh.ok_or("no_blockhash").and_then(|h| { let mut l = lanes.clone(); loop { match self.sign(Vec::new(), ixs.clone(), &l, h, None, &[]) { Err("tx_size") if l.len() > 1 => { l.pop(); } r => return r.map(|x| (x, l)) } } });
        match r {
            Ok(((raw, sig, tip, tips), l)) => { self.n.sells += 1; self.n.bytes = self.n.bytes.max(raw.len()); let t = now_ns(); self.pend.insert(sig, Tr { n, kind: Kind::Sell(k), slot: clock, tip, tips, lane: l.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("+"), t, close }); let raw = Arc::new(raw); let names: Vec<String> = l.iter().map(|p| p.name.clone()).collect(); let bytes = raw.len(); for p in l { self.put(p, raw.clone()); }
                let t2 = now_ns(); let b = self.bags.get_mut(&n).unwrap(); b.acc.selling(true); if k == 1 { b.sell_us = t2.saturating_sub(b.t_exit) as f32 / 1e3; }
                self.rec("cv_sale", serde_json::json!({"id": n, "what": "sent", "try": k, "venue": if pool { "pool" } else { "curve" }, "tokens": f.tokens, "est": est, "least": least(est), "closes_account": close, "slot": clock, "sig": bs58::encode(&sig).into_string(), "lanes": names, "tip": tip, "bytes": bytes})); }
            // (nothing left: no round was used up; written the first times, then every hundredth)
            Err(e) => { self.bags.get_mut(&n).unwrap().tries -= 1; let c = self.n.skips.entry("sale_not_sent").or_default(); *c += 1; if *c <= 20 || *c % 100 == 0 { self.rec("cv_sale", serde_json::json!({"id": n, "what": "not_sent", "try": k, "why": e, "slot": clock})); } self.bags.get_mut(&n).unwrap().seen_fail = true; self.n.sell_fail += 1; self.limits(); return; }
        }
        // the second try means that none of the first was seen to land: what does our account hold?
        if k >= 2 { self.ask(n, false); }
    }
    /// the sale is seen (or the account read empty): the bag's result. `out` stands in the bag already; None `land`: no sale was seen, valued at the last price
    fn sold(&mut self, n: u64, at: (u64, u32), land: Option<serde_json::Value>, closed: bool) {
        let Some(b) = self.bags.get_mut(&n) else { return }; let seen = land.is_some(); if !seen { let st = if b.in_pool { b.st.and_then(|s| s.sell_out(b.f.tokens)).unwrap_or(0) } else { (arbx::dip::sell_sol_out(b.curve.0, b.curve.1, b.f.tokens) as f64 * (1.0 - b.fbp as f64 / 1e4)) as u64 }; b.out += st as i64 + if closed { RENT as i64 } else { 0 } - 1_500_000; self.guess.insert(n, b.out); }
        let net = b.out - b.f.cost as i64; b.acc.done(at.0); let to_pool = !b.f.in_pool && b.in_pool; let (f, out, tries, restart, cv_id, sfee) = (b.f.clone(), b.out, b.tries, b.restart, b.cv_id, b.sfee as i64); ACCT.realized.fetch_add(net, Ordering::SeqCst); self.book.step(serde_json::json!({"e": "sold", "n": n, "net": net})); self.n.sold += 1; self.n.sell_fail = 0; self.n.wins += (net > 0) as u64; self.n.to_pool += to_pool as u64;
        let ex = f.exit.clone().unwrap_or_default(); let fs = f.fill.map_or(0, |x| x.0);
        self.rec("cv_sell", serde_json::json!({"id": n, "cv_id": cv_id, "mint": b58(&f.mint), "pnl": net - sfee, "net": net - sfee, "fees_of_failed_sales": sfee, "src": if seen { "wallet" } else { "estimated: no sale was seen, the account is empty" }, "bought": if f.in_pool { "pool" } else { "curve" }, "sold": if to_pool || f.in_pool { "pool" } else { "curve" }, "curve_to_pool": to_pool, "why": ex.0, "fill_slot": fs, "word_slot": ex.1, "sold_slot": at.0, "sold_idx": at.1, "held": at.0.saturating_sub(fs), "size": f.size, "sol_in": f.sol, "cost": f.cost, "sol_back": out, "tries": tries, "after_a_restart": restart, "land": land, "run_net": self.book.c.net, "fees_failed": self.book.c.fees}));
        self.line(format!("  CV SOLD #{n} {} {}{}: net {:+.6} SOL{} | CV in this run {:+.6} SOL, {} bags open", b58(&f.mint), ex.0, if to_pool { ", bought on the curve, sold in the pool" } else { "" }, net as f64 / 1e9, if seen { "" } else { " (estimated)" }, self.book.c.net as f64 / 1e9, self.out_now().1.saturating_sub(1)));
        if closed { self.over(n); } else { let c = self.clock; if let Some(b) = self.bags.get_mut(&n) { b.s = S::Left; b.left_at = c.max(at.0); } } self.limits();
    }
    /// everything of it is done: the coin is free again
    fn over(&mut self, n: u64) { if let Some(b) = self.bags.get(&n) { let m = b.f.mint; self.forget(n); lock::free(&m); } }
    /// our empty account goes (its rent comes back)
    fn close(&mut self, n: u64) {
        let clock = self.clock; let Some(b) = self.bags.get_mut(&n) else { return }; b.left_at = clock; b.closes += 1; if b.closes > MAX_CLOSES { let m = b58(&b.f.mint); self.line(format!("  CV: the empty account of {m} could not be closed in {MAX_CLOSES} tries: left open")); self.over(n); return; }
        let (mint, prog) = (b.f.mint, b.f.pool.map_or(*pda::TOKEN_2022, |p| p.prog)); let mut l = self.lanes(true); l.sort_by_key(|p| p.tip(0).map_or(0, |t| t.1)); let Some(path) = l.into_iter().find(|p| p.fast_budget()) else { return }; let ata = pda::ata(&self.user, &mint, &prog); let ixs = vec![build::cu_limit_ix(20_000), build::cu_price_ix(1_000 + clock % 1_000), build::close_account_ix(ata, self.user, self.user, prog)];
        let Some((bh, _)) = crate::cached_blockhash(Duration::from_secs(20)) else { return }; if let Ok((raw, sig, tip, tips)) = self.sign(Vec::new(), ixs, std::slice::from_ref(&path), bh, None, &[]) { self.pend.insert(sig, Tr { n, kind: Kind::Close, slot: clock, tip, tips, lane: path.name.clone(), t: now_ns(), close: true }); self.put(path, Arc::new(raw)); }
    }

    // ---- what nobody showed ----
    /// a buy whose fate the stream did not show: counted at cost from here on, our account is asked
    fn doubt(&mut self, n: u64) { let c = self.clock; let fee = self.k.fee(CU_POOL) + 1_000_000 + RENT; if let Some(b) = self.bags.get_mut(&n).filter(|b| matches!(b.s, S::Fly | S::Doubt)) { if b.s == S::Fly { self.n.unseen += 1; } b.s = S::Doubt; let cost = b.f.size + fee; b.acc.doubt(cost); b.asked_at = c; self.ask(n, false); } }
    fn ask(&mut self, n: u64, chain: bool) {
        self.asks.push(n); if self.asks.len() > 1_024 { self.asks.drain(..512); } self.n.rpc += 1; let Some(b) = self.bags.get(&n) else { return }; if let Wire::Sim(_, s) = &mut self.wire { let m = b.f.mint; s.ask(n, m, chain); return; } let Wire::Paths(_, h) = &self.wire else { return }; let f = b.f.clone(); let prog = f.pool.map_or(*pda::TOKEN_2022, |p| p.prog); let (rpc, ans, user) = (self.rpc.clone(), self.ans.clone(), self.user); let min = if b.tries > 0 { b.last_sell } else { f.dl + 1 };
        h.spawn(async move { let ata = pda::ata(&user, &f.mint, &prog); let tokens = crate::tok_read_retry(&rpc, &ata, "confirmed", min, 5).await.amount(); let (curve, pool) = if chain { look(&rpc, &f).await } else { (None, None) }; ans.lock().unwrap_or_else(|e| e.into_inner()).push(Said { n, tokens: Some(tokens), curve, pool }); });
    }
    /// (also the tests' and the replay's hook)
    pub fn say(&self, s: Said) { self.ans.lock().unwrap_or_else(|e| e.into_inner()).push(s); }
    fn answers(&mut self) {
        let v = std::mem::take(&mut *self.ans.lock().unwrap_or_else(|e| e.into_inner()));
        for a in v {
            let clock = self.clock; let Some(b) = self.bags.get_mut(&a.n) else { continue };
            if let Some((s, t, full)) = a.curve { if !b.in_pool { b.curve = (s, t); b.v = if full { V_CAP + 0.1 } else { sol(s) }; if full { b.full.get_or_insert(clock); } } }
            if let Some((p, st)) = a.pool { if b.f.first.is_none() { b.f.pool = Some(p); b.st = Some(st); b.in_pool = true; b.f.first = Some(clock.saturating_sub(arbx::cv::POOL_WAIT as u64)); let f = b.f.first; let m = b58(&b.f.mint); self.book.pool(a.n, &p, f); self.line(format!("  CV #{} {m}: its pool was found by asking the chain, the stream never showed it", a.n)); } }
            let Some(tok) = a.tokens else { continue }; let b = self.bags.get_mut(&a.n).unwrap();
            match (b.s, tok) {
                (_, None) => { *self.n.skips.entry("rpc_no_answer").or_default() += 1; }
                // no tokens: the buy never filled (behind its deadline nothing of it can land any more)
                (S::Doubt, Some(0)) if !b.restart => { self.unseen_row += 1; let fee = 0; self.nofill(a.n, fee, "not_landed", serde_json::Value::Null); }
                (S::Doubt, Some(t)) if !b.restart => { self.unseen_row += 1; let (size, dl) = (b.f.size, b.f.dl); let cost = size + self.k.fee(CU_CURVE) + 1_000_000 + RENT; self.filled(a.n, (dl, u32::MAX), t, size, cost, None, "account", serde_json::Value::Null); }
                // a bag an earlier engine left: still there, or gone while nobody looked
                (S::Doubt, Some(t)) => self.found(a.n, t),
                // our account is empty after a sale of ours: it landed, the stream did not show it
                (S::Exit, Some(0)) if b.tries > 0 => self.sold(a.n, (clock, 0), None, true),
                (S::Exit, Some(t)) if t != b.f.tokens => { b.f.tokens = t; b.closes = b.closes.max(1); self.line(format!("  CV #{}: our account holds {t} tokens: the next sale takes them all", a.n)); }
                _ => {}
            }
            self.limits();
        }
    }
    /// a bag of an earlier engine, its account read: sold (the forecast's history of the coin is gone with that engine), or gone
    fn found(&mut self, n: u64, tokens: u64) {
        let t = self.now_s(); let b = self.bags.get_mut(&n).unwrap(); let m = b58(&b.f.mint);
        if tokens == 0 {
            // (sold by hand or by a sale that landed while no engine ran: what it brought is in the start balance already; for the limits it counts as lost in full)
            let c = b.f.cost; let never = b.f.fill.is_none(); b.acc.done(0); CARRIED.fetch_sub(c, Ordering::SeqCst); let net = if never { 0 } else { -(c as i64) }; if never { self.book.step(serde_json::json!({"e": "nofill", "n": n, "fee": 0})); } else { self.book.step(serde_json::json!({"e": "sold", "n": n, "net": net})); }
            self.rec("cv_bag", serde_json::json!({"id": n, "mint": m, "what": if never { "left by an earlier engine: its buy never filled" } else { "left by an earlier engine: our account is empty, its sale was not seen; counted as lost in full in the limits" }, "cost": c, "run_net": self.book.c.net})); self.line(format!("  CV #{n} {m}: left by an earlier engine, {}", if never { "its buy never filled" } else { "its tokens are gone (sold while no engine ran?)" })); self.over(n); return;
        }
        if b.f.fill.is_none() { let (dl, c) = (b.f.dl, b.f.cost); b.f.fill = Some((dl, 0)); b.f.sol = b.f.size; self.book.step(serde_json::json!({"e": "fill", "n": n, "slot": dl, "idx": 0, "tokens": tokens, "sol": self.bags[&n].f.size, "cost": c, "t": t})); self.n.fills += 1; }
        let b = self.bags.get_mut(&n).unwrap(); if b.f.tokens != tokens && b.f.tokens != 0 { b.closes = 1; } b.f.tokens = tokens; b.s = S::Open; b.acc.selling(false); self.rec("cv_bag", serde_json::json!({"id": n, "mint": m, "what": "found again after a restart", "tokens": tokens, "V": self.bags[&n].v, "pool": self.bags[&n].in_pool})); self.exit(n, "restart");
    }
    /// at a start: the bags the file left open are CV's again, each account is asked
    pub fn adopt(&mut self) {
        let v: Vec<BagF> = self.book.bags.values().cloned().collect(); if v.is_empty() { return; } let t = now_ns();
        for f in v {
            let (n, mint) = (f.n, f.mint); let est = f.size + self.k.fee(CU_POOL) + 1_000_000 + RENT; let cost = if f.cost > 0 { f.cost } else { est }; let coin = arbx::cv::key(&mint); lock::adopt(&mint, cost); let acc = Acc::adopted(mint, cost); self.n.adopted += 1; if let Wire::Sim(_, w) = &mut self.wire { if f.tokens > 0 { w.holds(mint, f.tokens, f.pool.filter(|_| f.first.is_some())); } }
            let mut f = f; f.cost = cost; let in_pool = f.first.is_some() && f.pool.is_some(); let line = format!("  CV #{n} {} WAS LEFT OPEN by an earlier engine ({:.4} SOL, {}): found again, its account is being read", b58(&mint), sol(cost), if f.fill.is_some() { "filled" } else { "its buy was on its way" });
            self.bags.insert(n, Bag { coin, s: S::Doubt, p: 0.0, v: if in_pool { 0.0 } else { 1.0 }, min_out: 0, fbp: 125, curve: (0, 0), st: None, in_pool, acc, est: None, rows: Vec::new(), tries: 0, last_sell: 0, seen_fail: false, sfee: 0, called: false, lane_wait: None, waits: false, full: None, asked_at: 0, said_at: 0, probe_at: 0, closes: 0, left_at: 0, t: [t; 5], t_exit: 0, sell_us: 0.0, cv_id: 0, gone: None, restart: true, out: 0, t_fill: None, f }); self.by.insert(coin, n);
            self.line(line); self.rec("cv_bag", serde_json::json!({"id": n, "mint": b58(&mint), "what": "left open by an earlier engine", "cost": cost}));
        }
        let k = self.bags.len(); self.aloud(arbx::alerts::Level::Warning, "dip_cv_found", "found", "CV: bags of an earlier engine", format!("{k} bag(s) were left open; each is read and sold")); self.share();
    }

    // ---- the clock ----
    pub fn step(&mut self, clock: u64) {
        let new = clock > self.clock; if new { self.clock = clock; } let c = self.clock;
        if let Wire::Sim(_, s) = &mut self.wire { let v = s.due(c); let recs = std::mem::take(&mut s.recs); for r in recs { let e = r["ev"].as_str().unwrap_or("").to_string(); self.rec(&e, r); } for x in v.0 { self.own(&x); } for a in v.1 { self.say(a); } } self.answers(); let stop = self.sh.stop.load(Ordering::SeqCst); let all = self.sh.all.load(Ordering::SeqCst) || self.k.sell_all;
        // the word "sell everything" comes: a bag that is slow by now is tried at once, and quickly for a while
        if all && !self.all_was { for b in self.bags.values_mut().filter(|b| b.s == S::Exit && b.tries > KICK) { b.tries = KICK; b.last_sell = 0; b.seen_fail = true; b.called = false; } } self.all_was = all;
        let due: Vec<(u64, &str)> = self.bags.values().filter(|b| b.s == S::Open).filter_map(|b| { let f = b.f.fill.map_or(c, |f| f.0); if stop { Some((b.f.n, "run_end")) } else if all { Some((b.f.n, "sell_all")) } else if c >= f + TMAX as u64 || b.t_fill.is_some_and(|t| t.elapsed() > Duration::from_millis(TMAX as u64 * 450 + 3_000)) { Some((b.f.n, "1000_slots")) } else { None } }).collect(); for (n, why) in due { self.exit(n, why); }
        // (the run ends and the slots stand still: nobody may keep the engine from ending)
        if stop && self.stop_at.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(90) { let v: Vec<u64> = self.bags.keys().copied().collect(); for n in v { self.give_up(n); } } if !stop { self.stop_at = None; }
        let waits: Vec<u64> = self.bags.values().filter(|b| b.s == S::Exit && b.lane_wait.is_some()).map(|b| b.f.n).collect(); for n in waits { self.sell(n, false); }
        if new {
            // the main loop did not answer: the coin is not asked for any longer (an answer that comes later gives it back)
            let v: Vec<(u64, Pk, (u64, Pk, u64, f64, bool))> = self.bags.values().filter(|b| b.s == S::Asked && c > b.asked_at + 2).map(|b| (b.f.n, b.f.mint, (b.coin, b.f.mint, b.f.slot, b.p, b.f.in_pool))).collect(); for (n, m, id) in v { self.forget(n); self.late.insert(n, m); self.skip(id, "no_answer"); }
            let v: Vec<u64> = self.bags.values().filter(|b| b.s == S::Fly && c > b.f.dl + 3 || b.s == S::Doubt && c >= b.asked_at + 10).map(|b| b.f.n).collect();
            for n in v { if self.bags[&n].restart { self.bags.get_mut(&n).unwrap().asked_at = c; self.ask(n, true); } else { self.doubt(n); } self.nag(n, "nobody can say whether its buy filled: no node answers"); }
            // sales: those that waited for the pool, those not seen
            let v: Vec<(u64, bool)> = self.bags.values().filter(|b| b.s == S::Exit && b.lane_wait.is_none() && (b.waits || c > b.last_sell + sell_gap(b.tries, stop))).map(|b| (b.f.n, b.waits)).collect();
            // (a bag that waits is looked at in every slot; one that was tried already is SENT again only by the same rule as all: a curve that seems full, then not, then full must not send in every slot)
            for (n, w) in v { if !w && self.bags[&n].tries > 0 && self.bags[&n].last_sell > 0 && !self.bags[&n].seen_fail { self.n.sell_fail += 1; self.limits(); } if !w || c > self.bags[&n].last_sell + sell_gap(self.bags[&n].tries, stop) { self.sell(n, true); } if self.bags.get(&n).is_some_and(|b| b.waits) { self.look_for_pool(n); } else { self.nag(n, "its sale does not land"); if self.bags.get(&n).is_some_and(|b| b.tries >= BY_HAND && !b.called) { self.bags.get_mut(&n).unwrap().called = true; let m = b58(&self.bags[&n].f.mint); self.rec("cv_bag", serde_json::json!({"id": n, "mint": m, "what": "40 sales did not land: SELL BY HAND", "tokens": self.bags[&n].f.tokens})); self.line(format!("  CV #{n} {m}: 40 SALES DID NOT LAND: SELL BY HAND (it goes on trying, every 1,000 slots, then ever more slowly, 20,000 at most; \"cv_sell_all\" gives it ten quick rounds)")); self.aloud(arbx::alerts::Level::Critical, "dip_cv_hand", "hand", "CV: a bag cannot be sold", format!("{m}: 40 sales did not land, sell by hand")); } } }
            let v: Vec<u64> = self.bags.values().filter(|b| b.s == S::Left && c > b.left_at + 4).map(|b| b.f.n).collect(); for n in v { self.close(n); }
            if stop { let v: Vec<u64> = self.bags.values_mut().filter_map(|b| { let g = *b.gone.get_or_insert(c); (c > g + GIVE_UP).then_some(b.f.n) }).collect(); for n in v { self.give_up(n); } }
            let b = &self.bags; self.pend.retain(|_, t| c < t.slot + 400 || t.kind == Kind::Buy && b.contains_key(&t.n));
        }
        self.share();
    }
    /// said aloud when something takes too long, then every 3,000 slots
    fn nag(&mut self, n: u64, what: &str) { let c = self.clock; let Some(b) = self.bags.get_mut(&n) else { return }; let from = b.f.exit.as_ref().map_or(b.f.dl, |e| e.1); if c < from + SAY_FROM || b.said_at != 0 && c < b.said_at + SAY_EVERY { return; } b.said_at = c; let m = b58(&b.f.mint); let t = b.f.tokens; self.rec("cv_bag", serde_json::json!({"id": n, "mint": m, "what": what, "slots": c - from, "tokens": t})); self.line(format!("  CV #{n} {m}: {what} for {} slots; it is tried again. By hand: {t} tokens", c - from)); self.aloud(arbx::alerts::Level::Critical, "dip_cv_stuck", &m, "CV: a bag cannot be sold yet", format!("{what}: mint {m}, {t} tokens; the engine goes on trying")); }
    /// a full curve whose pool the stream has not shown: the chain is asked now and then; a curve that went back under 114.5 is sold on
    fn look_for_pool(&mut self, n: u64) { let c = self.clock; let Some(b) = self.bags.get_mut(&n) else { return }; let from = b.full.unwrap_or(c); if c > from + PROBE_FROM && c >= b.probe_at + PROBE_EVERY && b.f.first.is_none() { b.probe_at = c; self.ask(n, true); } self.nag(n, "its curve is full and its pool has not opened"); }
    /// the run ends and the bag could not be sold: called out; it stays open in the file, the next start of this run finds it
    fn give_up(&mut self, n: u64) {
        let Some(b) = self.bags.get(&n) else { return }; if b.s == S::Left { self.over(n); return; } let (m, t, s) = (b58(&b.f.mint), b.f.tokens, b.s); self.n.given_up += 1; self.rec("cv_bag", serde_json::json!({"id": n, "mint": m, "what": "given up at the run's end: SELL BY HAND (it stays open in the bags file)", "tokens": t, "state": format!("{s:?}")}));
        self.line(format!("  CV #{n} UNSOLD at the run's end: SELL BY HAND: mint {m} tokens {t}")); self.aloud(arbx::alerts::Level::Critical, "dip_cv_unsold", &m, "CV: a bag could not be sold", format!("sell by hand: mint {m} tokens {t}")); self.forget(n);
    }

    // ---- limits, state ----
    /// A LIMIT IS REACHED: back to log, held, said aloud; bags still leave
    fn limits(&mut self) {
        if !self.sh.live.load(Ordering::SeqCst) { return; } let (c, k) = (&self.book.c, &self.k); let (fee, loss, day) = (k.fee_cap.unwrap_or(0), k.loss_cap.unwrap_or(0), k.buys_day.unwrap_or(0)); let d = c.day(self.now_s()); let out = self.out_now();
        let hit = if let Some(e) = self.book.err.clone() { Some(("cv_bags_file", format!("its bags file cannot be written: {e}"))) } else if self.n.sell_fail >= SELL_FAIL_MAX { Some(("cv_sales", format!("{} sales in a row did not land", self.n.sell_fail))) } else if self.unseen_row >= UNSEEN_MAX { Some(("cv_unseen", format!("our own stream showed nothing of the last {} buys", self.unseen_row))) } else if c.fees >= fee { Some(("cv_fee_cap", format!("fees of failed transactions {:.4} >= {:.4} SOL", sol(c.fees), sol(fee)))) } else if d >= day { Some(("cv_buys_day", format!("{d} buys in 24 hours >= {day}"))) }
            else if c.lost() >= loss as i64 { Some(("cv_loss_cap", format!("lost {:.4} >= {:.4} SOL", c.lost() as f64 / 1e9, sol(loss)))) } else if out.1 == 0 && c.lost() + self.size() as i64 > loss as i64 { Some(("cv_loss_cap", format!("lost {:.4} of {:.4} SOL: a further buy of {:.4} does not fit under it", c.lost() as f64 / 1e9, sol(loss), sol(self.size())))) } else { None };
        let Some((why, what)) = hit else { return }; *self.sh.limit.lock().unwrap_or_else(|e| e.into_inner()) = Some((why, what.clone())); self.sh.cap.store(true, Ordering::SeqCst); self.sh.live.store(false, Ordering::SeqCst); self.tie.want.store(false, Ordering::SeqCst);
        self.rec("cv_limit", serde_json::json!({"why": why, "what": what, "fills": self.book.c.fills, "fees": self.book.c.fees, "run_net": self.book.c.net, "bags": out.1})); self.line(format!("  CV STOPPED ({why}: {what}): back to LOG and HELD (it goes live again only by the words \"log\", then \"live\") | {:+.6} SOL, {} bag(s) still sold by the rules", self.book.c.net as f64 / 1e9, out.1)); self.aloud(arbx::alerts::Level::Warning, "dip_cv_limit", why, "CV back to LOG", format!("{why}: {what}"));
    }
    fn share(&mut self) {
        let n = self.bags.len() as u64; if self.sh.open.swap(n, Ordering::SeqCst) != n || n > 0 { *self.sh.held.lock().unwrap_or_else(|e| e.into_inner()) = self.bags.values().filter(|b| !matches!(b.s, S::Asked | S::Left)).map(|b| format!("mint {} tokens {}", b58(&b.f.mint), b.f.tokens)).collect(); }
    }
    pub fn json(&self) -> serde_json::Value {
        let (n, c, p) = (&self.n, &self.book.c, |r: &Ring| { let x = r.pct(); serde_json::json!([x.0, x.1]) }); let out = self.out_now(); let clock = self.clock;
        serde_json::json!({"live": self.sh.live.load(Ordering::SeqCst), "dry": self.dry, "limit": self.sh.limit.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|x| x.0), "picks": n.picks, "no_buy": n.skips, "buys": n.buys, "copies": n.copies, "filled": n.fills, "failed": n.failed, "not_landed": n.not_landed, "unseen": n.unseen, "sales": n.sales, "sale_rounds": n.sells, "sold": n.sold, "wins": n.wins, "curve_to_pool": n.to_pool, "waited_for_the_pool": n.waited, "exits": n.exits, "landings": n.res, "given_up": n.given_up, "found_again": n.adopted, "send_errors": *self.errs.lock().unwrap_or_else(|e| e.into_inner()), "node_reads": n.rpc,
            "bags": self.bags.values().map(|b| serde_json::json!({"id": b.f.n, "mint": b58(&b.f.mint), "state": format!("{:?}", b.s), "venue": if b.in_pool { "pool" } else { "curve" }, "cost": b.f.cost.max(b.f.size), "V": r6(b.v), "held": b.f.fill.map(|f| clock.saturating_sub(f.0)), "why": b.f.exit.as_ref().map(|e| e.0.clone()), "waits": b.waits, "tries": b.tries})).collect::<Vec<_>>(),
            "out_now": out.0, "on_their_way": out.2, "most_bags": n.most_bags, "most_out": n.most_out, "longest_tx": n.bytes, "size": self.size(), "counts": {"starts": c.starts, "buys": c.buys, "fills": c.fills, "buys_24h": c.day(self.now_s()), "fees_failed": c.fees, "run_net": c.net, "open": self.book.bags.len()}, "run_net": c.net, "rows_lost": self.tie.lost.load(Ordering::Relaxed), "coins_locked": lock::n(),
            "us": {"forecast_to_asked": p(&self.us_ask), "asked_to_answer": p(&self.us_ans), "forecast_to_out": p(&self.us_out), "sale_word_to_out": p(&self.us_sell), "what": "middle, 99 % over the last 4,096"}, "ms_out_to_seen": p(&self.ms_land), "chain_model": if let Wire::Sim(_, s) = &self.wire { s.json() } else { serde_json::Value::Null }})
    }
    #[cfg(test)]
    pub fn states(&self) -> Vec<(u64, String)> { self.bags.values().map(|b| (b.f.n, format!("{:?}", b.s))).collect() }
}
/// the curve's accounts of a bag's coin
fn launch(f: &BagF) -> Launch { let mut l = snipe_build::launch_from_target(f.mint, f.creator); if f.bb != [0u8; 32] { l.buyback_fee_recipient = f.bb; } l }
/// what the chain says of a coin's curve and of the pool pump's migration opens for it
async fn look(rpc: &rpc::Rpc, f: &BagF) -> (Option<(u64, u64, bool)>, Option<(PoolI, PoolSt)>) {
    let addr = f.pool.map_or_else(|| gd::canonical_pool(&f.mint), |p| p.pool); let Ok((_, v)) = rpc.accounts(&[snipe_build::bonding_curve(&f.mint), addr]).await else { return (None, None) }; let curve = v.first().and_then(|a| a.as_ref()).and_then(|a| cl::curve_account(&a.data));
    let Some((m, creator, vq)) = v.get(1).and_then(|a| a.as_ref()).filter(|a| a.owner == *gd::PUMPSWAP).and_then(|a| cl::pool_account(&a.data)).filter(|p| p.0 == f.mint) else { return (curve, None) }; let _ = m;
    let prog = f.pool.map_or(*pda::TOKEN_2022, |p| p.prog); let k = gd::PoolKeys::new(addr, f.mint, creator, prog); let Ok((_, w)) = rpc.accounts(&[k.base_vault, k.quote_vault]).await else { return (curve, None) }; let amt = |i: usize| w.get(i).and_then(|a| a.as_ref()).and_then(|a| cl::token_account(&a.data));
    match (amt(0), amt(1)) { (Some(base), Some(quote)) if base > 0 => (curve, Some((PoolI { pool: addr, creator, prog, fee_to: [0; 32] }, PoolSt { base, quote, vq, lp: 20, proto: 5, cr: 100 }))), _ => (curve, None) }
}
/// THE LIVE THREAD
pub fn live_thread(mut l: Lv, rx: crossbeam_channel::Receiver<LIn>, slot: Arc<Shared>) {
    let mut last = Instant::now(); l.adopt();
    loop {
        match rx.recv_timeout(Duration::from_millis(1)) {
            Ok(LIn::Finish(r)) => { let _ = r.send(l.json()); return; }
            Ok(m) => { l.on_msg(m); for _ in 0..256 { match rx.try_recv() { Ok(LIn::Finish(r)) => { let _ = r.send(l.json()); return; } Ok(m) => l.on_msg(m), Err(_) => break } } }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {} Err(crossbeam_channel::RecvTimeoutError::Disconnected) => { if l.bags.is_empty() { return; } std::thread::sleep(Duration::from_millis(2)); }
        }
        l.step(slot.cur_slot()); if last.elapsed() >= Duration::from_secs(1) { last = Instant::now(); *l.sh.stat.lock().unwrap_or_else(|e| e.into_inner()) = l.json(); }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Default)]
pub struct Lm {
    pub k: LKeysV, /// "live" is written; it is live now; "live" needs the word "log" first; the notes ran when the file was last read
    pub asked: bool, pub on: bool, pub held: bool, log: bool, pub said: Option<String>, asked_at: Option<Instant>, pub path: Option<String>, pub tx: Option<crossbeam_channel::Sender<LIn>>, pub sh: Arc<LSh>, pub tie: Arc<Tie>, h: Option<std::thread::JoinHandle<()>>, pub dead: bool, set_due: bool, /// the notes end when the last bag is gone
    pub off_due: bool, /// new files wait until the last bag is gone
    pub files_wait: bool, /// SOL the other arms need
    keep: u64, book: Option<Book>, looked: bool, status_at: Option<Instant>, pub us_ask: Ring, pub asks: u64, pub nos: BTreeMap<&'static str, u64>, alt: Alt,
    #[cfg(test)]
    pub test_paths: Option<Arc<send::Paths>>,
    #[cfg(test)]
    pub test_nonces: Option<Arc<noncefan::Pool>>,
    #[cfg(test)]
    pub test: Option<(Lv, crossbeam_channel::Receiver<LIn>)>,
}
/// the lookup table of its pool buys ("cv_alt"): MARKHOR's list exactly (src/markhor_alt.rs), read and checked as ps123_mk2ptab.rs does; a sale never needs it
type Read = std::result::Result<(arbx::buy_alt::Table, u64), super::ps79_alt::Bad>;
#[derive(Default)]
struct Alt { want: Option<Pk>, al: Option<Pk>, pub why: Option<String>, next: Option<Instant>, since: Option<Instant>, res: Arc<Mutex<Option<Read>>>, last: Option<u64>, on: bool }

impl PsLive {
    fn cvl_paths(&self) -> Option<Arc<send::Paths>> {
        #[cfg(test)]
        if let Some(p) = &self.cv.lv.test_paths { return Some(p.clone()); }
        ALL_PATHS.get().cloned()
    }
    fn cvl_nonces(&self) -> Option<Arc<noncefan::Pool>> {
        #[cfg(test)]
        if let Some(p) = &self.cv.lv.test_nonces { return Some(p.clone()); }
        noncefan::get().cloned()
    }
    /// at a start with the option: does an earlier engine of this run have bags in its file? They are sold whatever "cv_mode" says
    pub(super) fn cvl_start(&mut self) {
        let old = crate::arg("--dip-log").map(|p| format!("{p}.cvbook")); if self.cv.lv.path.is_none() { self.cv.lv.path = old.clone(); } let Some(p) = self.cv.lv.path.clone() else { return };
        if !opened() { if !cfg!(test) && std::path::Path::new(&p).exists() { if let Ok(Some(b)) = Book::look(&p) { if !b.bags.is_empty() { let m: Vec<String> = b.bags.values().map(|b| b58(&b.mint)).collect(); self.line(format!("  CV: {} BAG(S) OF AN EARLIER ENGINE ARE OPEN in {p} and this engine was not started with {FLAG} on: NOBODY SELLS THEM: {}", m.len(), m.join(", "))); self.rec(serde_json::json!({"ev": "cv_bag", "part": "live", "what": "bags of an earlier engine, no start option: nobody sells them", "mints": m, "t": now_ns()})); } } } return; }
        lock::on(); let _ = self.cv.lv.tie.user.set(self.user); self.cv.lv.looked = true;
        match Book::look(&p) { Ok(Some(b)) if !b.bags.is_empty() => { let n = b.bags.len(); self.line(format!("  CV: {n} bag(s) of an earlier engine are open in {p}")); if let Err(e) = self.cvl_book() { self.line(format!("  CV: {e}")); } if !self.cvl_thread() { self.line(format!("  CV: {n} BAG(S) OPEN AND NO THREAD TO SELL THEM: SELL BY HAND: {}", b.bags.values().map(|b| b58(&b.mint)).collect::<Vec<_>>().join(", "))); } } Ok(_) => {} Err(e) => self.line(format!("  CV: its bags file cannot be read: {e}")) }
        self.cvl_others(&p);
    }
    /// bags files of other runs beside this one's, of the same wallet: said aloud, never touched
    fn cvl_others(&mut self, own: &str) {
        let Some(d) = std::path::Path::new(own).parent().map(|d| if d.as_os_str().is_empty() { std::path::Path::new(".").to_path_buf() } else { d.to_path_buf() }) else { return }; let w = b58(&self.user);
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); let s = p.to_string_lossy().to_string(); if !s.ends_with(".cvbook") || p.file_name() == std::path::Path::new(own).file_name() { continue; }
            if let Ok(Some(b)) = Book::look(&s) { if !b.bags.is_empty() && b.wallet.as_deref() == Some(w.as_str()) { let m: Vec<String> = b.bags.values().map(|b| b58(&b.mint)).collect(); self.line(format!("  CV: ANOTHER RUN'S FILE HAS {} OPEN BAG(S): {s}: {} (not touched: look whether the wallet still has them)", m.len(), m.join(", "))); self.rec(serde_json::json!({"ev": "cv_bag", "part": "live", "what": "another run's bags file has open bags", "path": s, "mints": m, "t": now_ns()})); } } }
    }
    fn cvl_book(&mut self) -> std::result::Result<(), String> {
        if self.cv.lv.book.is_some() || self.cv.lv.tx.is_some() { return Ok(()); } let Some(p) = self.cv.lv.path.clone() else { return Err("live needs --dip-log (its bags file is kept beside it)".into()) };
        let b = Book::open(&p, &self.user, now_ns() / 1_000_000_000).map_err(|e| format!("its bags file: {e}"))?; let c = &b.c;
        self.rec(serde_json::json!({"ev": "cv_limit", "part": "live", "what": "counts of this run", "path": p, "start": c.starts, "fills": c.fills, "buys_24h": c.day(now_ns() / 1_000_000_000), "fees": c.fees, "run_net": c.net, "open": b.bags.len(), "damaged_lines": b.damaged, "last_line_cut": b.torn, "t": now_ns()}));
        self.line(format!("  CV counts of this run (engine start {}): {} buys filled, {:.4} SOL fees of failed transactions, {:+.4} SOL in all, {} bag(s) open | {p}{}", c.starts, c.fills, sol(c.fees), c.net as f64 / 1e9, b.bags.len(), if b.damaged > 0 { format!(" | {} DAMAGED LINE(S): no live", b.damaged) } else { String::new() })); self.cv.lv.book = Some(b); Ok(())
    }
    /// why "live" cannot be now (None: it can)
    fn cvl_no(&mut self) -> Option<String> {
        if !opened() { return Some(NO_LIVE.into()); } let k = self.cv.lv.k.clone(); let u = k.unset(); if !u.is_empty() { return Some(format!("live needs its six limits written in the control file: {} (no defaults, no \"off\")", u.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if self.cv.lv.dead { return Some("its live thread died in this run".into()); } if !self.cv.k.pools { return Some("live needs \"cv_pools\" on: a bag bought on the curve may have to be sold in its pool".into()); } if k.sell_all { return Some("\"cv_sell_all\" is on".into()); }
        let (size, out, loss) = (k.size.unwrap_or(0), k.out.unwrap_or(0), k.loss_cap.unwrap_or(0)); if size > self.cfg.size_cap { return Some(format!("\"cv_size\" {} is above the run's largest buy {} SOL", sol(size), sol(self.cfg.size_cap))); }
        if size > out { return Some(format!("a buy of {} SOL does not fit under cv_out {}", sol(size), sol(out))); } if size > loss { return Some(format!("a buy of {} SOL does not fit under cv_loss_cap {}", sol(size), sol(loss))); }
        if !self.cfg.dry && !self.cx68.is_live() { return Some("live needs CROWDEXIT live first (its start checks our guard program for this wallet)".into()); }
        if self.cvl_nonces().is_none() { return Some("live needs the run's durable nonces (--nonce-fanout): every buy of CV goes on one".into()); } if let Some(w) = self.cvl_other() { self.cv.lv.held = true; return Some(format!("{w} (one token account a coin)")); }
        let Some(ps) = self.cvl_paths() else { return Some("no send paths".into()) }; for l in k.lanes.iter().chain(&k.sell_lanes) { match ps.index(l) { None => return Some(format!("lane {l} is not one of this run's send paths")), Some(i) if lane_no(&ps.list[i].name, ps.list[i].kind, ps.list[i].host()) => return Some(format!("{l}: a Nozomi or Helius lane carries nothing of CV")), _ => {} } }
        if let Err(e) = self.cvl_book() { return Some(e); } if let Some(b) = &self.cv.lv.book { if b.damaged > 0 { return Some(format!("its bags file has {} damaged line(s): {}", b.damaged, b.path)); } }
        if !self.cv.lv.on { if let Some(b) = &self.cv.lv.book { let c = &b.c; if c.fees >= k.fee_cap.unwrap_or(0) { return Some(format!("a limit is reached: cv_fee_cap (fees {:.4})", sol(c.fees))); } if c.lost() + size as i64 > loss as i64 { return Some(format!("a limit is reached: cv_loss_cap (lost {:.4} so far)", c.lost() as f64 / 1e9)); } if c.day(now_ns() / 1_000_000_000) >= k.buys_day.unwrap_or(0) { return Some("a limit is reached: cv_buys_day".into()); } } } None
    }
    fn cvl_other(&self) -> Option<&'static str> { if self.pp1.mode == super::ps55_mh1::M3::Live { Some("the pool arm pp1 is live") } else if self.gd67.mode == super::ps52_predl7::Mode::Live || !self.gd67.pos.is_empty() { Some("the GD arm is live or holds a position") } else { None } }
    /// the control file was read, or the tick asks again: is it live now? What is said is said once
    pub(super) fn cvl_apply(&mut self, path: &str) {
        if !opened() { return; } let notes = self.cv.on && self.cv.tap.is_some() && !self.cv.dead; let was_log = std::mem::replace(&mut self.cv.lv.log, notes); self.cv.lv.set_due = true; self.cvl_set();
        if !(notes && self.cv.lv.asked) { let was = self.cv.lv.on; self.cv.lv.held = false; self.cv.lv.said = None; self.cvl_sync(false); if was { let to = if self.cv.on { "log" } else { "off" }; let n = self.cvl_open(); self.cv_out(true, serde_json::json!({"dip122": {"cv_mode": to}, "was": {"dip122": {"cv_mode": "live"}}, "bags": n, "path": path, "by": self.cv.k.by}), format!("  PRESEND LIVE LEDGER MODES dip122: cv_mode \"live\" -> \"{to}\" ({path}) | no buy from now on; {n} bag(s) or buy(s) open, {}", if self.cv.on { "sold by the rules" } else { "sold now" })); } return; } if !was_log { self.cv.lv.held = true; } let on = self.cv.lv.on;
        let no = self.cvl_no().or_else(|| self.cv.lv.held.then(|| HELD.to_string())).or_else(|| (!on && !self.cv.sh.ready.load(Ordering::Acquire)).then(|| "its notes are not ready yet (the lines \"CV .. NOT taken\" say what is missing)".to_string()));
        let Some(e) = no else { self.cv.lv.said = None; self.cvl_sync(true); if !on && self.cv.lv.on { let m = self.cvl_meaning(); self.cv_out(true, serde_json::json!({"dip122": {"cv_mode": "live"}, "was": {"dip122": {"cv_mode": "log"}}, "path": path, "by": self.cv.k.by}), format!("  PRESEND LIVE LEDGER MODES dip122: cv_mode \"log\" -> \"live\" ({path}) | {m}")); } return };
        if on { self.cv.lv.held = true; } let new = self.cv.lv.said.as_ref() != Some(&e); self.cv.lv.said = Some(e.clone()); self.cvl_sync(false);
        if new { let waits = !self.cv.lv.held && e.starts_with("its notes are not ready"); let mut j = serde_json::json!({"dip122": true, "key": "cv_mode", "err": e, "kept": "log", "path": path}); if waits { j["waits"] = true.into(); } self.cv_out(false, j, format!("  PRESEND LIVE LEDGER MODES dip122: \"cv_mode\" \"live\" {} ({e}): log", if waits { "WAITS and goes live by itself" } else { "REFUSED" })); }
    }
    /// SOL of the wallet CV leaves alone: the run's largest buy, what MARKHOR's pools may have out, a little for fees
    fn cvl_keep(&self) -> u64 { self.cfg.size_cap + 50_000_000 + if self.mk2p.lv.on { self.mk2p.k.l.out_cap.unwrap_or(0) } else { 0 } }
    /// on or off, and what the two threads read of it. THE ONLY PLACE that lets a pick out
    fn cvl_sync(&mut self, on: bool) {
        self.cv.lv.keep = self.cvl_keep(); if on && self.cv.lv.tx.is_none() && !self.cvl_thread() { return; } let was = std::mem::replace(&mut self.cv.lv.on, on); let sh = &self.cv.lv.sh;
        if on && !was { sh.keep.store(self.cv.lv.keep, Ordering::SeqCst); *sh.limit.lock().unwrap_or_else(|e| e.into_inner()) = None; sh.cap.store(false, Ordering::SeqCst); if let Some(t) = &self.cv.lv.tx { let _ = t.try_send(LIn::Fresh); } }
        if on != was || !on { sh.live.store(on, Ordering::SeqCst); self.cv.lv.tie.want.store(on, Ordering::SeqCst); }
    }
    fn cvl_set(&mut self) { if !std::mem::take(&mut self.cv.lv.set_due) { return; } if let Some(t) = &self.cv.lv.tx { self.cv.lv.set_due = matches!(t.try_send(LIn::Set(Box::new(self.cv.lv.k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); } }
    /// its thread (once a run: at the first live, or at a start that finds bags)
    fn cvl_thread(&mut self) -> bool {
        if self.cv.lv.tx.is_some() { return true; } let (Some(paths), Some(book)) = (self.cvl_paths(), self.cv.lv.book.take()) else { return false }; let (tx, rx) = crossbeam_channel::bounded::<LIn>(Q_LIVE); *self.cv.lv.tie.tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
        let m = self.mtx.clone(); let wake: Wake = Box::new(move |a| { let _ = m.send(Msg::Cv(Box::new(a))); }); let g = (self.cx68.program, self.cx68.allowlist);
        let wire = { #[cfg(test)] { Wire::Test(paths.clone(), Vec::new()) } #[cfg(not(test))] { if self.cfg.dry { match super::ps131_cvdry::Sim::of(self.user, self.cvl_nonces(), g) { Some(s) => Wire::Sim(paths.clone(), Box::new(s)), None => { self.line("  CV LIVE: a dry run sends nothing and has no model of a chain (--sl1-replay-cv-live): log".into()); return false; } } } else { match tokio::runtime::Handle::try_current() { Ok(h) => Wire::Paths(paths.clone(), h), Err(_) => { self.line("  CV LIVE: no async runtime here: log".into()); return false; } } } } };
        let l = Lv::new(self.cv.lv.k.clone(), self.user, self.key.clone(), self.rpc.clone(), self.out.clone(), self.cv.lv.sh.clone(), self.cv.lv.tie.clone(), wire, self.cfg.dry, self.cfg.size_cap, g, self.path.clone().or_else(|| paths.list.first().cloned()), self.cvl_nonces(), wake, book);
        #[cfg(test)]
        if self.cv.no_threads { self.cv.lv.test = Some((l, rx)); self.cv.lv.tx = Some(tx); return true; }
        let clock = self.sh.clone(); match std::thread::Builder::new().name("cv-live".into()).spawn(move || live_thread(l, rx, clock)) { Ok(h) => { self.cv.lv.h = Some(h); self.cv.lv.tx = Some(tx); true } Err(e) => { self.line(format!("  CV LIVE: no thread ({e}): log")); false } }
    }
    fn cvl_meaning(&self) -> String {
        let k = &self.cv.lv.k; let s = |x: Option<u64>| sol(x.unwrap_or(0));
        format!("CV LIVE{}: buys of {} SOL{} when the largest of its 4 forecasts is over .05, at most {} bags and {} SOL out at once; {}; on a durable nonce over the leader's lanes, no nozomi, no helius, CU price {} micro-lamports, tip {}; on chain at or before {} slots behind the trigger{}; sold at a forecast under -.031, {TMAX} slots at the latest, a full curve in its pool; back to log at {} SOL fees of failed buys, {} SOL lost, {} buys in 24 hours",
            if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }, s(k.size), match (k.curve, k.pool) { (true, true) => " on the curve and in pools", (true, false) => " ON THE CURVE ONLY", (false, true) => " IN POOLS ONLY", _ => " NOWHERE (cv_curve and cv_pool are both off)" }, k.bags.unwrap_or(0), s(k.out), if k.pool && !self.cv.lv.alt.on { "no pool buy until its lookup table \"cv_alt\" is there" } else { "pool buys through its lookup table" }, k.cu_price, k.tip.map_or("each lane's own".into(), |t| format!("{t} lamports")), k.dl_n,
            k.price_cap.map_or("; no price cap (the frozen form has none; a bound of 3 x the trigger's price stands in every buy)".into(), |c| format!("; refused above {:.1} % over the trigger's price (\"cv_price_cap\": NOT the frozen form)", (c - 1.0) * 100.0)), s(k.fee_cap), s(k.loss_cap), k.buys_day.unwrap_or(0))
    }
    pub(super) fn cvl_open(&self) -> u64 { if self.cv.lv.tx.is_none() || self.cv.lv.dead { 0 } else { self.cv.lv.sh.open.load(Ordering::SeqCst) } }
    pub(super) fn cvl_idle(&self) -> bool { self.cvl_open() == 0 }
    pub(super) fn cvl_why(&self) -> String { format!("CV: {} bag(s) or buy(s) open", self.cvl_open()) }

    // ---- the same coin ----
    /// who of this wallet has the coin, or may still get it (main loop)
    fn cvl_busy(&mut self, m: &Pk) -> Option<&'static str> {
        self.drain_atts(); let s = self.sh.cur_slot(); if self.pos.contains_key(m) { return Some("position_of_another_arm"); } if self.armed.contains_key(m) { return Some("another_arm_is_armed"); } if let Some(w) = self.rearm_block(m) { return Some(match w { "position" => "position_of_another_arm", "margin" => "cool_down", "ata_open" => "account_of_another_arm", _ => "a_try_may_still_land" }); }
        if self.last_deadline.get(m).is_some_and(|d| *d >= s) || self.wins.values().any(|w| w.mint == *m && (w.disarmed.is_none() || w.resolved < w.sent || w.quiet >= s)) { return Some("a_try_may_still_land"); } if self.reading.contains_key(m) { return Some("account_being_read"); } None
    }
    /// THE LIVE THREAD ASKS FOR A COIN. Here and only here the lock is taken: every arm that arms or buys on this thread has answered
    pub(in super::super) fn cv_ask(&mut self, a: CvAsk, reactive: &dyn Fn(&Pk) -> bool) {
        let t0 = now_ns(); self.cv.lv.asks += 1; self.cv.lv.us_ask.add(t0.saturating_sub(a.t) as f32 / 1e3);
        let r = if !self.cv.lv.on { Err("not_live") } else if self.rearm_halted() { Err("stopped") } else if self.paused47_peek() || breaker_paused(&self.sh) { Err("run_pauses") } else if reactive(&a.mint) { Err("reactive_position") } else if let Some(w) = self.cvl_busy(&a.mint) { Err(w) } else if self.cv.lv.k.bl_live && self.reg_blocklisted(&a.mint, &a.user) { Err("blocklist") } else { lock::take(&a.mint, a.slot.max(self.sh.cur_slot()), a.cost) };
        if let Err(w) = r { *self.cv.lv.nos.entry(w).or_default() += 1; } let ok = r.is_ok(); let Some(t) = &self.cv.lv.tx else { if ok { lock::free(&a.mint); } return }; if t.try_send(LIn::Ans(a.n, a.mint, r)).is_err() && ok { lock::free(&a.mint); }
    }
    /// our own trade on the main feed: a buy of CV is known a moment earlier, or at all when its own stream is away
    pub(super) fn cvl_trade(&self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        let Some(t) = &self.cv.lv.tx else { return }; for e in x.trades.iter().filter(|e| e.user == self.user && e.buy && lock::has(&e.mint)) { let _ = t.try_send(LIn::Own(Box::new(OwnTx { sig: a.tx.sig, slot: a.slot, idx: x.index as u32, ok: x.ok, err: None, err_ix: None, fee: x.fee, delta: None, trade: Some((e.mint, true, e.tok, e.sol)), t: a.t_rx }))); }
    }

    // ---- the clock ----
    fn cvl_back(&mut self, why: &str) { self.cv.lv.held = true; self.cv.lv.said = Some(why.to_string()); self.cvl_sync(false); self.cv_out(true, serde_json::json!({"dip122": {"cv_mode": "log"}, "was": {"dip122": {"cv_mode": "live"}}, "why": why}), format!("  PRESEND LIVE LEDGER MODES dip122: cv_mode \"live\" -> \"log\", HELD ({why})")); }
    pub(super) fn cvl_tick(&mut self) {
        if !opened() { return; }
        if self.cv.lv.asked && !self.cv.lv.on && !self.cv.lv.held && self.cv.lv.asked_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) { self.cv.lv.asked_at = Some(Instant::now()); let p = self.cv.ctl.as_ref().map_or(String::new(), |c| c.0.clone()); self.cvl_apply(&p); }
        self.cvl_alt(); if self.cv.lv.tx.is_none() { return; } self.cvl_set();
        // a stop of the run reaches the thread within one tick: no buy, everything sold; its pause and breaker: no buy
        let stop = matches!(self.stopped, Some("run_end") | Some("run_stopping") | Some("kill_switch")) || self.stopped.is_some() && DIP_NO_FIRE.load(Ordering::Relaxed); let hold = self.rearm_halted() || self.paused47_peek() || breaker_paused(&self.sh) || self.cv.lv.files_wait;
        let keep = self.cvl_keep(); let sh = &self.cv.lv.sh; sh.stop.store(stop, Ordering::SeqCst); sh.hold.store(hold, Ordering::SeqCst); sh.all.store(self.cv.lv.off_due || self.cv.lv.k.sell_all, Ordering::SeqCst); sh.keep.store(keep, Ordering::SeqCst);
        if self.cv.lv.on { if let Some(w) = self.cvl_other() { self.cvl_back(w); } } if self.cv.lv.on && (self.cv.dead || self.cv.tap.is_none()) { self.cvl_back("its notes' thread is gone"); }
        let l = self.cv.lv.sh.limit.lock().unwrap_or_else(|e| e.into_inner()).clone(); if let Some((w, t)) = l.filter(|_| self.cv.lv.on) { self.cvl_back(&format!("{w}: {t}")); }
        // (the word "off" or new files came while bags were open: now they are gone)
        if self.cvl_idle() { if std::mem::take(&mut self.cv.lv.off_due) { self.cv_thread_stop(); self.line("  CV: its last bag is gone: its notes end now, their memory goes back".into()); } if std::mem::take(&mut self.cv.lv.files_wait) { self.line("  CV: its last bag is gone: the new files are read now".into()); self.cv_set_again(); } }
        if self.cv.lv.status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) { self.cv.lv.status_at = Some(Instant::now()); let j = self.cvl_json(); self.rec(serde_json::json!({"ev": "cv_live_status", "part": "live", "live": j, "t": now_ns()})); }
        if !self.cv.lv.dead && self.cv.lv.h.as_ref().is_some_and(|h| h.is_finished()) {
            self.cv.lv.dead = true; if self.cv.lv.on { self.cvl_back("its live thread died"); } self.cv.lv.tie.want.store(false, Ordering::SeqCst); let held = if self.cv.lv.sh.open.load(Ordering::SeqCst) == 0 { Vec::new() } else { self.cv.lv.sh.held.lock().unwrap_or_else(|e| e.into_inner()).clone() };
            self.rec(serde_json::json!({"ev": "cv_bag", "part": "live", "what": "its live thread died", "held": held, "t": now_ns()})); self.line(format!("  CV: its live thread DIED: no more buys. {}", if held.is_empty() { "It held nothing.".into() } else { format!("SELL BY HAND (or start the engine again: it finds them): {}", held.join("; ")) }));
            if !self.cfg.dry { tg::raise(arbx::alerts::Level::Critical, "dip_cv_dead", "dead", "🛑", "CV: the live thread died", arbx::alerts::format::Body::new().txt(&if held.is_empty() { "it held nothing".to_string() } else { format!("sell by hand, or start the engine again: {}", held.join("; ")) }), false); }
        }
    }
    /// the notes' thread died or ends with bags open: nobody can say when to sell
    pub(super) fn cvl_notes_gone(&mut self) { if let Some(t) = &self.cv.lv.tx { if !self.cvl_idle() { let _ = t.try_send(LIn::Dead); } } }
    pub(super) fn cvl_json(&self) -> serde_json::Value {
        let lv = &self.cv.lv; let p = lv.us_ask.pct(); let mut j = lv.sh.stat.lock().unwrap_or_else(|e| e.into_inner()).clone(); if !j.is_object() { j = serde_json::json!({}); } #[cfg(test)] if let Some((l, _)) = &lv.test { j = l.json(); }
        j["mode"] = if lv.on { "live" } else if self.cv.on { "log" } else { "off" }.into(); j["asked"] = lv.asked.into(); j["held"] = lv.held.into(); j["why_not"] = lv.said.clone().into(); j["lookup_table"] = serde_json::json!({"on": lv.alt.on, "why_not": lv.alt.why}); j["loop"] = serde_json::json!({"asked": lv.asks, "refused": lv.nos, "us": [p.0, p.1]}); j["waits"] = serde_json::json!({"off": lv.off_due, "files": lv.files_wait}); j
    }
    pub(super) fn cvl_finish(&mut self) -> Option<serde_json::Value> {
        let t = self.cv.lv.tx.take()?; *self.cv.lv.tie.tx.lock().unwrap_or_else(|e| e.into_inner()) = None; let last = self.cvl_json(); #[cfg(test)] if self.cv.lv.test.is_some() { return Some(last); } let (tx, rx) = crossbeam_channel::bounded(1);
        let v = if self.cv.lv.dead || t.send_timeout(LIn::Finish(tx), Duration::from_secs(1)).is_err() { serde_json::json!({"err": "no live thread", "last": last}) } else { rx.recv_timeout(Duration::from_secs(2)).unwrap_or_else(|_| last.clone()) };
        // the last word of the part in this run's journal: what the minute's record says, at the end
        let mut j = last; if let (Some(a), Some(b)) = (j.as_object_mut(), v.as_object()) { for (k, x) in b { a.insert(k.clone(), x.clone()); } } self.rec(serde_json::json!({"ev": "cv_live_status", "part": "live", "end": true, "live": j, "t": now_ns()})); Some(v)
    }

    // ---- the lookup table of its pool buys ----
    fn cvl_alt(&mut self) {
        let want = self.cv.lv.k.alt.filter(|_| self.cv.on); let (al, user) = (self.cx68.allowlist, self.user); if (want, al) != (self.cv.lv.alt.want, self.cv.lv.alt.al) { *self.cv.lv.sh.alt.lock().unwrap_or_else(|e| e.into_inner()) = None; self.cv.lv.alt = Alt { want, al, why: want.map(|_| "being read".to_string()), next: want.map(|_| Instant::now()), ..Default::default() }; } let Some(table) = want else { return };
        let r = self.cv.lv.alt.res.lock().unwrap_or_else(|e| e.into_inner()).take(); let r = r.or_else(|| self.cv.lv.alt.since.is_some_and(|t| t.elapsed() >= Duration::from_secs(10)).then(|| Err(super::ps79_alt::Bad::Rpc("no answer in 10 s".into()))));
        if let Some(r) = r {
            self.cv.lv.alt.since = None; self.cv.lv.alt.res = Arc::default(); let (alt, why, again) = match r { Err(super::ps79_alt::Bad::Rpc(e)) => (None, Some(format!("no answer: {e}")), 5), Err(super::ps79_alt::Bad::Table(e)) => (None, Some(e), 30), Ok((t, s)) => { let s = s.max(self.cv.lv.alt.last.unwrap_or(0)); self.cv.lv.alt.last = Some(s); match arbx::markhor_alt::check(&t, &arbx::markhor_alt::list(&user, al), s) { Ok(a) => (Some(Arc::new(a)), None, 30), Err(arbx::markhor_alt::No::Young(e)) => (None, Some(format!("too young: {e}")), 5), Err(arbx::markhor_alt::No::Bad(e)) => (None, Some(e), 30) } } };
            let on = alt.is_some(); let new = on != self.cv.lv.alt.on || why != self.cv.lv.alt.why; *self.cv.lv.sh.alt.lock().unwrap_or_else(|e| e.into_inner()) = alt; self.cv.lv.alt.on = on; self.cv.lv.alt.why = why.clone(); self.cv.lv.alt.next = Some(Instant::now() + Duration::from_secs(again));
            if new { self.rec(serde_json::json!({"ev": "cv_file", "what": "lookup table", "ok": on, "table": b58(&table), "err": why, "t": now_ns()})); self.line(format!("  CV lookup table {}: {}", b58(&table), why.map_or("taken: pool buys can be built".into(), |e| format!("NOT used ({e}): no pool buy")))); }
        }
        if self.cv.lv.alt.since.is_none() && self.cv.lv.alt.next.is_some_and(|t| Instant::now() >= t) { self.cv.lv.alt.next = None; if let Ok(h) = tokio::runtime::Handle::try_current() { self.cv.lv.alt.since = Some(Instant::now()); let (rpc, res) = (self.rpc.clone(), self.cv.lv.alt.res.clone()); h.spawn(async move { let r = super::ps79_alt::fetch(&rpc, table).await; *res.lock().unwrap_or_else(|e| e.into_inner()) = Some(r); }); } else { self.cv.lv.alt.why = Some("no async runtime".into()); } }
    }
    /// (the tests' and the replay's hook) the table as a read would have given it
    pub fn cvl_alt_is(&mut self, a: Option<build::Alt>) { let on = a.is_some(); self.cv.lv.alt = Alt { want: self.cv.lv.k.alt.filter(|_| self.cv.on), al: self.cx68.allowlist, on, ..Default::default() }; *self.cv.lv.sh.alt.lock().unwrap_or_else(|e| e.into_inner()) = a.map(Arc::new); }
}
#[cfg(test)]
#[path = "dip122_cvlive_tests.rs"]
pub mod dip122_cvlive_tests;
