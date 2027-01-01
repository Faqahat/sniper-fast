// =====================================================================================================================
// dip115 MARKHOR 2, THE POOLS' BUYING AND SELLING ("mk2_pools": "live"). The rule, the picks and the notes: ps121_mk2p.rs, src/markhor_pools.rs, src/markhor_poolbook.rs. Its way of trading on a pool is the pool arm's
// (ps95_live.rs: own thread, sales that wait for nothing, what a landed or lost tx means), copied, not shared: no other arm's transaction changes.
//
// IT TAKES THREE THINGS to be live, each on purpose: the engine's start option `--presend-live-markhor2-pools on` (without it the word is refused aloud), "mk2_pools": "live" in the control file, and what `mk2pl_no`
//   asks: five limits and its lanes written there by hand, CROWDEXIT live (its start checks our guard program for this wallet), the balances, a whole caps file. From running notes only: a "live" at the first read, from
//   off, after a limit or after a refusal while it was live is HELD: write "log", then "live". It waits for its own files and then goes live by itself.
// THE BUY  For a pick of slot s: 13 tries, evenly over one slot's time from `mk2p_start_ms` into slot s-1 on (as SELLER 3's: the study's landing places are those), good for slot s alone, on mk2p_lanes in turn. NOZOMI NEVER.
//   Each names ONE of the pick's two holders, in turn, and its first instruction behind the CU ones is our guard program's (v0.4, as deployed): slot s at the latest AND his one token account holds at most a tenth of what
//   he held when the pick was made. Then the pool buy with a fixed smallest amount of tokens: what the size buys 10 % under the price at the end of slot s-2. All in one tx: a try that is stopped costs its fee, nothing else.
//   THERE IS NO WAY AROUND THE CHECK: his account not seen, more than one, a balance that does not fit, a built tx without exactly this check, a tx over 1232 bytes = no try, counted and written by its name. `has_check`
//   reads every built list again right before it is signed.
//   A name's sale seen in the pool ends the tries of the pick (the rule buys behind a sale it does not know of yet). A launch the live gate refuses, or that nobody could judge yet: no try. The blocklist as for the other arms.
// THE WAY OUT  2 slots without a buy of somebody else (0.02 SOL and more), 25 at most. A stream that stands still: sold by the slot clock.
// LIMITS  mk2p_size_cap · mk2p_out_cap (the most SOL in positions and in tries that can still fill, all pools together) · mk2p_fee_cap · mk2p_loss_cap · mk2p_buys_day (24 rolling hours). None has a default. The last three
//   reached, or mk2p_sell_fail_max sales that did not land: back to log, held, said aloud; open positions still leave. Kept over a restart in "<dip-log>.mk2pcaps". At most 4 pools at once (the rule's). The run's stop, kill
//   switch, pause and breaker hold here too.
// RECORDS ("part": "pools")  mk2_try · mk2_land · mk2_fill · mk2_exit · mk2_position · mk2_limit · mk2_notry (a pick that could not be tried: why) ; the part "live" of mk2_status
// =====================================================================================================================
use super::gd67::Lane;
use super::ps119_sl3live::lane_ok;
use super::ps95_pp1::ps95_live::PoolId;
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::gd::{self, PoolSt};
use arbx::markhor_poolbook::NPOS;
use arbx::pool::{self, PTx};
use arbx::seller_live::{CapKeys, Caps, Quiet, OFF};
use std::collections::{BTreeMap, VecDeque};
use std::sync::OnceLock;

pub const FLAG: &str = "--presend-live-markhor2-pools";
pub const NO_LIVE: &str = "MARKHOR 2's pools cannot be live in this run: the engine was not started with \"--presend-live-markhor2-pools on\" (off | log)";
pub const TRIES: u64 = 13;
pub const NEED: f64 = arbx::markhor_poolbook::NEED;
const QUIET: u64 = 2;
const HOLD: u64 = 25;
/// a buy smaller than this keeps nobody in
const LEAST_BUY: u64 = 20_000_000;
/// the guard's words: the slot is over; the account holds more than the check allows
pub const K_DEADLINE: u8 = 4;
pub const K_HIGH: u8 = 6;
pub const Q_LIVE: usize = 16_384;
/// a sale not seen to land: again after 2 slots this many times, then every 50 slots; when the run stops it is given up after them, aloud
const QUICK_SELLS: u32 = 20;
const MAX_CLOSES: u32 = 5;
/// SOL kept free besides the size (as the other arms' balance gate)
const FREE: u64 = 30_000_000;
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

// ---------------------------------------------------------------------------------------------------------------- the keys
pub const KEYS_L: [&str; 17] = ["mk2p_size_cap", "mk2p_out_cap", "mk2p_fee_cap", "mk2p_loss_cap", "mk2p_buys_day", "mk2p_lanes", "mk2p_sell_lanes", "mk2p_start_ms", "mk2p_gap_ms", "mk2p_cu_limit", "mk2p_sell_cu_limit", "mk2p_max_per_sec", "mk2p_reserve", "mk2p_sell_slip", "mk2p_sell_fail_max", "mk2p_blocklist", "mk2p_table"];
#[derive(Clone, Debug, PartialEq)]
pub struct LKeysP { pub size_cap: Option<u64>, pub out_cap: Option<u64>, pub fee_cap: Option<u64>, pub loss_cap: Option<u64>, pub buys_day: Option<u64>, pub lanes: Vec<Lane>, pub sell_lanes: Vec<Lane>, pub start_ms: u64, pub gap_ms: u64, pub cu_limit: u32, pub sell_cu: u32, pub per_sec: u64, pub reserve: f64, pub slip: f64, pub sell_fail_max: u64, pub bl_live: bool, /// the lookup table its buys name (ps123_mk2ptab.rs)
    pub table: Option<Pk> }
impl Default for LKeysP { fn default() -> LKeysP { LKeysP { size_cap: None, out_cap: None, fee_cap: None, loss_cap: None, buys_day: None, lanes: Vec::new(), sell_lanes: Vec::new(), start_ms: 160, gap_ms: 0, cu_limit: 200_000, sell_cu: 140_000, per_sec: 150, reserve: 0.5, slip: 0.25, sell_fail_max: 3, bl_live: true, table: None } } }
impl LKeysP {
    pub fn sell_lanes(&self) -> &[Lane] { &self.sell_lanes }
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let l = |v: &[Lane]| if v.is_empty() { serde_json::Value::Null } else { serde_json::json!(v.iter().map(|x| x.json()).collect::<Vec<_>>()) }; let s = |x: Option<u64>| x.map(|x| x as f64 / 1e9).into();
        vec![("mk2p_size_cap", s(self.size_cap)), ("mk2p_out_cap", s(self.out_cap)), ("mk2p_fee_cap", s(self.fee_cap)), ("mk2p_loss_cap", s(self.loss_cap)), ("mk2p_buys_day", self.buys_day.into()), ("mk2p_lanes", l(&self.lanes)), ("mk2p_sell_lanes", l(&self.sell_lanes)), ("mk2p_start_ms", self.start_ms.into()), ("mk2p_gap_ms", self.gap_ms.into()),
            ("mk2p_cu_limit", self.cu_limit.into()), ("mk2p_sell_cu_limit", self.sell_cu.into()), ("mk2p_max_per_sec", self.per_sec.into()), ("mk2p_reserve", self.reserve.into()), ("mk2p_sell_slip", self.slip.into()), ("mk2p_sell_fail_max", self.sell_fail_max.into()), ("mk2p_blocklist", if self.bl_live { "live" } else { "log" }.into()), ("mk2p_table", self.table.map(|k| b58(&k)).into())]
    }
    /// one key (Err: refused, unchanged); None: not one of these
    pub fn set(&mut self, key: &str, x: &serde_json::Value) -> Option<Result<(), String>> {
        if !KEYS_L.contains(&key) { return None; }
        let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}")); let f = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}")); let sol = |lo: f64, hi: f64| f(lo, hi).map(|v| (v * 1e9).round() as u64);
        Some((|| -> Result<(), String> { match key {
            "mk2p_size_cap" => self.size_cap = Some(sol(0.001, arbx::markhor_poolbook::SIZE)?), "mk2p_out_cap" => self.out_cap = Some(sol(0.001, NPOS as f64 * arbx::markhor_poolbook::SIZE)?), "mk2p_fee_cap" => self.fee_cap = Some(sol(0.0001, 5.0)?), "mk2p_loss_cap" => self.loss_cap = Some(sol(0.001, 50.0)?), "mk2p_buys_day" => self.buys_day = Some(i(1, 1_000)?),
            "mk2p_lanes" => { let v = super::gd67::lanes_of(x)?; if let Some(l) = v.iter().find(|l| super::ps119_sl3live::lane_no(&l.lane, arbx::config::SendKind::Rpc, "")) { return Err(format!("{}: a Nozomi lane carries no tries", l.lane)); } self.lanes = v }
            "mk2p_sell_lanes" => self.sell_lanes = super::gd67::lanes_of(x)?, "mk2p_start_ms" => self.start_ms = i(0, 400)?, "mk2p_gap_ms" => self.gap_ms = i(0, 200)?, "mk2p_cu_limit" => self.cu_limit = i(100_000, 400_000)? as u32, "mk2p_sell_cu_limit" => self.sell_cu = i(100_000, 400_000)? as u32,
            "mk2p_max_per_sec" => self.per_sec = i(1, 1_000)?, "mk2p_reserve" => self.reserve = f(0.0, 1.0)?, "mk2p_sell_slip" => self.slip = f(0.01, 0.9)?, "mk2p_sell_fail_max" => self.sell_fail_max = i(1, 50)?, "mk2p_blocklist" => self.bl_live = match x.as_str() { Some("live") => true, Some("log") => false, _ => return Err("live | log".into()) },
            "mk2p_table" => self.table = Some(x.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| Pk::try_from(v).ok()).filter(|k| *k != [0u8; 32]).ok_or("the lookup table's address")?),
            _ => return Err("unknown mk2p key".into()) } Ok(()) })())
    }
    /// what live asks for and is not written
    pub fn unset(&self) -> Vec<&'static str> { [("mk2p_size_cap", self.size_cap.is_none()), ("mk2p_out_cap", self.out_cap.is_none()), ("mk2p_fee_cap", self.fee_cap.is_none()), ("mk2p_loss_cap", self.loss_cap.is_none()), ("mk2p_buys_day", self.buys_day.is_none()), ("mk2p_lanes", self.lanes.is_empty()), ("mk2p_sell_lanes", self.sell_lanes.is_empty()), ("mk2p_table", self.table.is_none())].into_iter().filter(|x| x.1).map(|x| x.0).collect() }
    fn caps(&self) -> CapKeys { CapKeys { fills: OFF, fees: self.fee_cap.unwrap_or(0), loss: self.loss_cap.unwrap_or(0), peak: false } }
}

// ---------------------------------------------------------------------------------------------------------------- what is shared
/// A NAME ON THE BLOCKLIST (or the coin's launcher, or a big holder): asked by the part's thread for each pick, answered by the main loop with the function every arm uses
#[derive(Default)]
pub struct Block { q: Mutex<Vec<(Pk, Pk, u32)>>, n: AtomicU64, said: Mutex<FxHashMap<(Pk, u32), Option<&'static str>>> }
impl Block {
    pub fn ask(&self, m: Pk, who: Pk, s: u32) { let mut q = self.q.lock().unwrap_or_else(|e| e.into_inner()); q.push((m, who, s)); self.n.store(q.len() as u64, Ordering::Release); }
    #[inline]
    pub fn due(&self) -> bool { self.n.load(Ordering::Acquire) > 0 }
    pub fn answer(&self, f: impl Fn(&Pk, &Pk) -> Option<&'static str>) { let (Ok(mut q), Ok(mut s)) = (self.q.try_lock(), self.said.try_lock()) else { return }; for (m, w, t) in q.drain(..) { let y = f(&m, &w); let e = s.entry((m, t)).or_default(); *e = e.or(y); } if s.len() > 4_096 { let top = s.keys().map(|k| k.1).max().unwrap_or(0); s.retain(|k, _| k.1 + 96 > top); } self.n.store(0, Ordering::Release); }
    /// None: nobody answered yet
    pub fn get(&self, m: &Pk, s: u32) -> Option<Option<&'static str>> { self.said.lock().unwrap_or_else(|e| e.into_inner()).get(&(*m, s)).copied() }
}
/// main loop, core thread and live thread
#[derive(Default)]
pub struct LSh {
    /// buys allowed / the run ends or was stopped: no buy, every position sold now
    pub live: AtomicBool, pub stop: AtomicBool, /// the run's pause, breaker: no buy, positions go on
    pub hold: AtomicBool, pub open: AtomicU64, pub pend: AtomicU64, pub cap: AtomicBool, pub limit: Mutex<Option<(&'static str, String)>>, /// messages the core thread could not hand over
    pub drop: AtomicU64, /// (pool, mint, tokens) held now
    pub held: Mutex<Vec<(Pk, Pk, u64)>>, pub stat: Mutex<serde_json::Value>, pub werr: Mutex<Option<String>>, pub bl: Block, /// the lookup table as last checked (None: no buy; a sale never asks)
    pub tab: Mutex<Option<Arc<build::Alt>>>,
}
/// what the check of a name's tries asks
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Who { pub owner: Pk, pub h: u64, pub acct: Pk, pub b: u64 }
#[derive(Clone)]
pub struct Arm { pub id: PoolId, pub slot: u64, /// the pool at the end of slot - 2
    pub st: PoolSt, /// the names there are, each with his account or why there is none
    pub who: Vec<(u64, Result<Who, &'static str>)>, /// when slot - 1 began, ns
    pub t0: u64, /// what the main loop says of the coin's launch
    pub ask: Arc<super::ps121_mk2p::ShP> }
pub enum LIn {
    Arm(Box<Arm>),
    /// a trade on a followed pool
    St { pool: Pk, st: PoolSt, coin_creator: Pk, fee_to: Pk, slot: u64, user: u64, buy: bool, q: u64, own: bool },
    /// slot is over on the part's stream
    Over(u64),
    Own(Box<PTx>), Gap, Set(Box<LKeysP>), /// it goes live (again): the count of sales that did not land begins anew
    Fresh, Finish(crossbeam_channel::Sender<serde_json::Value>),
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { Buy, Sell(u32), Close }
#[derive(Clone, Debug)]
struct Tr { pool: Pk, cw: u64, kind: Kind, slot: u64, dl: u64, lane: u8, tip: u64, tips: u8, t: u64, asked: bool, who: u8 }
/// a pick's tries: `n` were due so far; the price limit as the fewest tokens
struct Shot { a: Arm, min_out: u64, t0: u64, gap: u64, n: u64, stop: Option<&'static str>, ok: bool }
struct Pool1 { id: PoolId, keys: gd::PoolKeys, st: PoolSt, cw: u64, armed: VecDeque<Shot>, m: u64, last_dl: u64, tpl: Vec<build::Ix>, left: Option<u64>, closes: u32, doubt: bool, doubts: u32 }
impl Pool1 {
    /// a trade on the pool named this protocol fee recipient (zero: a v2 trade, none). The buy's instructions are made again only when the account
    /// they name changes
    fn pays(&mut self, rc: &gd::Recipients, to: Pk) {
        if to == [0; 32] || to == self.id.fee_to { return; }
        let old = std::mem::replace(&mut self.id.fee_to, to);
        if !rc.protocol.contains(&to) || old != [0; 32] && !rc.protocol.contains(&old) { self.tpl.clear(); }
    }
    /// the fee recipients our instructions may name: the built-in list, unless the pool's newest trade paid one that is not in it (the program's list was
    /// changed: all 8 were between October and December; or a mayhem coin, which has a list of its own): then that one. A name the program does not
    /// know fails the tx (6013): a buy only costs its fee, a sale would leave us with the tokens
    fn rc(&self, rc: &gd::Recipients) -> gd::Recipients {
        let to = self.id.fee_to;
        if to == [0; 32] || rc.protocol.contains(&to) { rc.clone() } else { gd::Recipients { protocol: vec![to], buyback: rc.buyback.clone() } }
    }
}
struct Pos { n: u64, cw: u64, fill: (u64, u32), t: u64, tokens: u64, sol_in: u64, entry: f64, costs: u64, exit: Option<(&'static str, u64)>, tries: u32, last_sell: u64, wait: Option<u64>, acct: PsAcct, q: Quiet }
#[derive(Clone, Debug, Default)]
pub struct LCnt { pub picks: u64, pub tries: u64, pub skips: BTreeMap<&'static str, u64>, pub res: BTreeMap<String, u64>, pub fills: u64, pub sells: u64, pub sold: u64, pub sell_fail: u64, pub wins: u64, pub fees_failed: u64, pub realized: i64, pub exits: BTreeMap<&'static str, u64>, pub unseen_fills: u64, pub bl_would: u64, pub most: u64, pub bytes: usize, pub sales: u64 }
type Ans = Arc<Mutex<Vec<(Pk, Option<u64>)>>>;
type SendErrs = Arc<Mutex<BTreeMap<String, u64>>>;
/// how a signed tx leaves: the run's lanes; not at all (a dry run builds and signs it); a test's list
pub enum Wire { Paths(Arc<send::Paths>, tokio::runtime::Handle), Dry(Arc<send::Paths>), Test(Arc<send::Paths>, Vec<(String, Vec<u8>)>) }

/// THE CHECK STANDS IN THIS LIST, before its one buy: exactly our guard with this slot, his account and the bound
pub fn has_check(ixs: &[build::Ix], want: &build::Ix, acct: &Pk) -> bool {
    let m = |x: &build::Ix| x.accounts.iter().map(|a| (a.key, a.signer, a.writable)).collect::<Vec<_>>();
    let (Some(i), Some(b)) = (ixs.iter().position(|x| x.program == want.program && x.data == want.data && m(x) == m(want)), ixs.iter().position(|x| x.program == *gd::PUMPSWAP)) else { return false };
    i < b && *acct != [0u8; 32] && want.accounts.iter().any(|a| a.key == *acct) && ixs.iter().filter(|x| x.program == *gd::PUMPSWAP).count() == 1
}

/// THE LIVE THREAD's state (its tests drive it without a thread)
pub struct Lv {
    pub k: LKeysP, user: Pk, key: Arc<SigningKey>, rpc: Arc<rpc::Rpc>, out: crossbeam_channel::Sender<Out>, pub sh: Arc<LSh>, pub wire: Wire, dry: bool, size_top: u64, /// our guard program as deployed: (program, allowlist)
    g: ps43_guard::G43, pools: FxHashMap<Pk, Pool1>, pub(super) pos: FxHashMap<Pk, Pos>, pend: FxHashMap<[u8; 64], Tr>, pub n: LCnt, bucket: send::TokenBucket, rc: gd::Recipients,
    clock: u64, over: u64, li: u64, ans: Ans, pub asks: Vec<Pk>, us_try: Ring, late: Ring, errs: SendErrs, pub caps: Caps, wtx: Option<crossbeam_channel::Sender<Caps>>, save_due: bool, /// (tests: the clock of the buys a day runs ahead)
    pub ahead: u64,
}
impl Lv {
    #[allow(clippy::too_many_arguments)]
    pub fn new(k: LKeysP, user: Pk, key: Arc<SigningKey>, rpc: Arc<rpc::Rpc>, out: crossbeam_channel::Sender<Out>, sh: Arc<LSh>, wire: Wire, dry: bool, size_top: u64, g: (Pk, Option<Pk>), caps: Caps, wtx: Option<crossbeam_channel::Sender<Caps>>) -> Lv {
        let bucket = send::TokenBucket::new(k.per_sec as f64, (k.per_sec / 4).max(TRIES) as u32);
        Lv { k, user, key, rpc, out, sh, wire, dry, size_top, g: super::ps101_sl1live::guard(g.0, g.1), pools: FxHashMap::default(), pos: FxHashMap::default(), pend: FxHashMap::default(), n: LCnt::default(), bucket, rc: gd::Recipients::default(), clock: 0, over: 0, li: 0,
            ans: Ans::default(), asks: Vec::new(), us_try: Ring::default(), late: Ring::default(), errs: SendErrs::default(), caps, wtx, save_due: false, ahead: 0 }
    }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); v["part"] = "pools".into(); if self.dry { v["dry"] = true.into(); } let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    fn paths(&self) -> &Arc<send::Paths> { match &self.wire { Wire::Paths(p, _) | Wire::Dry(p) | Wire::Test(p, _) => p } }
    fn skip(&mut self, why: &'static str) { *self.n.skips.entry(why).or_default() += 1; }
    /// what a buy costs: the rule's size, under the cap written by hand and the run's own cap for a buy
    pub fn size(&self) -> u64 { ((arbx::markhor_poolbook::SIZE * 1e9) as u64).min(self.k.size_cap.unwrap_or(0)).min(self.size_top) }
    /// SOL in positions, and in tries on other pools that can still fill (without pool `but`); how many pools that is
    fn out_now(&self, but: &Pk) -> (u64, u64) {
        let mut o: FxHashSet<Pk> = self.pend.values().filter(|t| t.kind == Kind::Buy && t.dl + 2 >= self.clock).map(|t| t.pool).collect(); o.retain(|p| !self.pos.contains_key(p)); o.remove(but);
        let p: Vec<u64> = self.pos.iter().filter(|x| x.0 != but).map(|x| x.1.sol_in).collect(); (p.iter().sum::<u64>() + o.len() as u64 * self.size(), (p.len() + o.len()) as u64)
    }

    pub fn on_msg(&mut self, m: LIn, now: u64) {
        match m {
            LIn::Arm(a) => self.arm(*a, now),
            LIn::St { pool, st, coin_creator, fee_to, slot, user, buy, q, own } => {
                if let Some(p) = self.pools.get_mut(&pool) {
                    p.st = st;
                    p.pays(&self.rc, fee_to);
                    if p.id.coin_creator != coin_creator { p.id.coin_creator = coin_creator; p.keys = gd::PoolKeys::new(p.id.pool, p.id.mint, coin_creator, p.id.base_prog); p.tpl.clear(); }
                    // A NAME SOLD: the pick's tries are over (for the slot of his sale and the next: a buy behind a sale we know of is not the rule's)
                    if !buy { for s in p.armed.iter_mut().filter(|s| s.stop.is_none() && s.a.slot >= slot && s.a.slot <= slot + 1 && s.a.who.iter().any(|w| w.0 == user)) { s.stop = Some("sale_seen"); self.n.sales += 1; } }
                }
                if buy && !own && q >= LEAST_BUY { if let Some(x) = self.pos.get_mut(&pool) { x.q.buy(slot); } }
            }
            LIn::Over(t) => {
                self.over = self.over.max(t);
                let due: Vec<(Pk, &'static str)> = self.pos.iter().filter(|x| x.1.exit.is_none()).filter_map(|(p, x)| x.q.due(t + 1).map(|w| (*p, if w == "sl1-quiet" { "quiet" } else { "cap" }))).collect();
                for (p, why) in due { self.exit(&p, why, now); }
            }
            LIn::Own(x) => self.own(&x, now),
            LIn::Gap => for p in self.pools.values_mut() { p.armed.clear(); },
            LIn::Set(k) => {
                if k.per_sec != self.k.per_sec { self.bucket = send::TokenBucket::new(k.per_sec as f64, (k.per_sec / 4).max(TRIES) as u32); }
                if (k.size_cap, k.cu_limit) != (self.k.size_cap, self.k.cu_limit) { for p in self.pools.values_mut() { p.tpl.clear(); p.armed.clear(); } }
                self.k = *k; self.limits(now);
            }
            LIn::Fresh => { self.n.sell_fail = 0; self.limits(now); }
            LIn::Finish(_) => {}
        }
        self.share();
    }
    /// A PICK: its tries, when it can be tried at all
    fn arm(&mut self, a: Arm, now: u64) {
        self.n.picks += 1; let (size, slot, pool) = (self.size(), a.slot, a.id.pool);
        let no = if !self.sh.live.load(Ordering::SeqCst) { return } else if a.who.iter().all(|w| w.1.is_err()) { Some(a.who.first().and_then(|w| w.1.err()).unwrap_or("no name")) } else if size == 0 { Some("no_size") } else { None };
        let min = gd::min_out_at_cap(&a.st, size, 1.0 - arbx::markhor_poolbook::LIMIT); let no = no.or(min.is_none().then_some("no_quote"));
        let bad: Vec<_> = a.who.iter().enumerate().filter_map(|(i, w)| w.1.err().map(|e| serde_json::json!({"name": i + 1, "why": e}))).collect();
        if no.is_some() || !bad.is_empty() { self.rec(serde_json::json!({"ev": "mk2_notry", "slot": slot, "mint": b58(&a.id.mint), "why": no, "names": bad}), now); }
        if let Some(w) = no { self.skip(w); return; }
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 216_500_000, us => us * 1_000 }; let gap = if self.k.gap_ms > 0 { self.k.gap_ms * 1_000_000 } else { slot_ns / TRIES }; let t0 = a.t0 + self.k.start_ms * 1_000_000;
        let p = self.pools.entry(pool).or_insert_with(|| Pool1 { tpl: Vec::new(), keys: gd::PoolKeys::new(a.id.pool, a.id.mint, a.id.coin_creator, a.id.base_prog), st: a.st, cw: slot, armed: VecDeque::new(), m: 0, last_dl: 0, id: a.id.clone(), left: None, closes: 0, doubt: false, doubts: 0 });
        if p.id.coin_creator != a.id.coin_creator { p.keys = gd::PoolKeys::new(a.id.pool, a.id.mint, a.id.coin_creator, a.id.base_prog); p.id = a.id.clone(); p.tpl.clear(); }
        p.pays(&self.rc, a.id.fee_to); p.cw = slot;
        // (a name that sold between the pick and here is known by now: his tries never start)
        if !p.armed.iter().any(|s| s.a.slot == slot) { p.armed.push_back(Shot { a, min_out: min.unwrap(), t0, gap, n: 0, stop: None, ok: false }); }
        self.limits(now);
    }
    fn share(&mut self) {
        let open = self.pos.len() as u64;
        if self.sh.open.swap(open, Ordering::SeqCst) != open || open > 0 { *self.sh.held.lock().unwrap_or_else(|e| e.into_inner()) = self.pos.iter().map(|(p, q)| (*p, self.pools.get(p).map_or([0; 32], |x| x.id.mint), q.tokens)).collect(); }
        self.sh.pend.store(self.pend.values().filter(|t| t.kind == Kind::Buy).count() as u64, Ordering::SeqCst);
        if std::mem::take(&mut self.save_due) { if let Some(t) = &self.wtx { if t.send(self.caps.clone()).is_err() { *self.sh.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some("its thread is gone".into()); } } }
    }
    /// the clock: tries due, sales due or to repeat, what was never seen, the RPC's answers
    pub fn step(&mut self, now: u64, clock: u64) {
        let new_slot = clock > self.clock; if new_slot { self.clock = clock; } self.answers(now); let stop = self.sh.stop.load(Ordering::SeqCst);
        // the run's stop; the longest time by the slot clock (and by the wall clock when that stands still); a stream that stands still: who still buys is not known
        let blind = self.clock > self.over + 4; let c = self.clock;
        let due: Vec<(Pk, &'static str)> = self.pos.iter().filter(|(_, q)| q.exit.is_none()).filter_map(|(p, q)| if stop { Some((*p, "run_end")) } else if c > q.fill.0 + HOLD { Some((*p, "timer")) } else if blind && q.q.due(c.saturating_sub(2)).is_some() { Some((*p, "blind")) } else if now > q.t + (HOLD * 450 + 3_000) * 1_000_000 { Some((*p, "timer_wall")) } else { None }).collect();
        for (p, why) in due { self.exit(&p, why, now); }
        let waits: Vec<Pk> = self.pos.iter().filter(|(_, q)| q.wait.is_some()).map(|(p, _)| *p).collect();
        for p in waits { self.sell(&p, now, false); }
        if new_slot {
            let again: Vec<(Pk, bool)> = self.pos.iter().filter(|(_, q)| q.exit.is_some() && self.clock > q.last_sell + if q.tries < QUICK_SELLS || stop { 2 } else { 50 }).map(|(p, q)| (*p, stop && q.tries >= QUICK_SELLS)).collect();
            for (p, give_up) in again { self.sell_failed(now); if give_up { self.unsold(&p, now); } else { self.sell(&p, now, true); } }
            let left: Vec<Pk> = self.pools.iter().filter(|(k, p)| p.left.is_some_and(|at| self.clock > at + 4) && p.closes < MAX_CLOSES && self.clock > p.last_dl && !self.pos.contains_key(*k)).map(|(k, _)| *k).collect();
            for p in left { self.close(&p, now); }
            self.unseen();
        }
        if stop { for p in self.pools.values_mut() { p.armed.clear(); } }
        let mut on: Vec<Pk> = self.pools.iter().filter(|(_, p)| !p.armed.is_empty()).map(|(k, _)| *k).collect(); on.sort_unstable();
        for p in on { self.tries(&p, now); }
        if new_slot && self.clock % 512 == 0 { let c = self.clock; let pos = &self.pos; self.pools.retain(|k, p| pos.contains_key(k) || !p.armed.is_empty() || p.last_dl + 5_000 > c || p.left.is_some() && p.closes < MAX_CLOSES); }
        self.share();
    }
    /// the tries due for one pool: those for slot s leave in s - 1 and s. One a call; a try that is late by a whole step is left out, never sent in a bunch
    fn tries(&mut self, pool: &Pk, now: u64) {
        let clock = self.clock; let Some(p) = self.pools.get_mut(pool) else { return };
        while p.armed.front().is_some_and(|s| s.a.slot < clock || s.n >= TRIES || s.stop.is_some()) { let s = p.armed.pop_front().unwrap(); if s.n == 0 && s.stop.is_none() { *self.n.skips.entry("late_decision").or_default() += 1; } if let Some(w) = s.stop { *self.n.skips.entry(w).or_default() += 1; } }
        let Some(j) = p.armed.iter().position(|s| s.stop.is_none() && s.n < TRIES && s.a.slot <= clock + 1 && now >= s.t0 + s.n * s.gap) else { return }; let s = &mut p.armed[j];
        let due = ((now - s.t0) / s.gap.max(1) + 1).min(TRIES); if due > s.n + 1 { *self.n.skips.entry("behind").or_default() += due - s.n - 1; } let i = due - 1; s.n = due; let at = s.t0 + i * s.gap;
        let t = Instant::now(); match self.send_buy(pool, j, i, now) { Ok(()) => { self.late.add((now.saturating_sub(at)) as f32 / 1e6); self.us_try.add(t.elapsed().as_nanos() as f32 / 1e3); } Err(w) => self.skip(w) }
    }
    fn gate(&mut self, pool: &Pk, j: usize) -> Option<&'static str> {
        if !self.sh.live.load(Ordering::SeqCst) { return Some("not_live"); }
        if self.sh.stop.load(Ordering::SeqCst) || DIP_NO_FIRE.load(Ordering::Relaxed) || fires_paused() { return Some("stopped"); }
        if self.sh.hold.load(Ordering::SeqCst) { return Some("run_pauses"); }
        if self.sh.cap.load(Ordering::SeqCst) { return Some("limit"); }
        if self.pos.contains_key(pool) { return Some("holding"); }
        if self.sh.tab.lock().unwrap_or_else(|e| e.into_inner()).is_none() { return Some("no_table"); }
        let size = self.size(); let (sol, n) = self.out_now(pool);
        let (mint, slot, ok) = { let p = self.pools.get(pool)?; if p.left.is_some() { return Some("account_open"); } if p.doubt { return Some("account_unknown"); } if p.doubts >= 3 { return Some("account_not_ours"); } (p.id.mint, p.armed[j].a.slot, p.armed[j].ok) };
        if n >= NPOS as u64 { return Some("four_pools"); }
        if sol + size > self.k.out_cap.unwrap_or(0) { return Some("out_cap"); }
        // the loss cap and the buys a day hold also when everything that can still fill does, and goes to nothing
        let held: u64 = self.pos.values().map(|q| q.sol_in).sum(); let day = self.caps.day(now_ns() / 1_000_000_000 + self.ahead); if !self.caps.room(&self.k.caps(), sol - held.min(sol) + size) || day + (n - (self.pos.len() as u64).min(n)) + 1 > self.k.buys_day.unwrap_or(0) { return Some("limits_room"); }
        if ACCT.open_pos.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&mint) { return Some("other_arm"); }
        let bal = ACCT.bal.load(Ordering::SeqCst); if bal > 0 && bal < size * (1 + n - (self.pos.len() as u64).min(n)) + FREE + ACCT.reserved.load(Ordering::SeqCst) { return Some("balance"); }
        if !ok {
            let said = self.pools.get(pool)?.armed[j].a.ask.launch.get(&mint, slot as u32); match said { None => return Some("launch_not_judged"), Some(Some(_)) => return Some("launch_refused"), Some(None) => {} }
            match self.sh.bl.get(&mint, slot as u32) { None => return Some("blocklist_not_asked"), Some(Some(_)) if self.k.bl_live => return Some("blocklist"), Some(Some(_)) => self.n.bl_would += 1, Some(None) => {} }
            self.pools.get_mut(pool)?.armed[j].ok = true;
        }
        // dip122: the same-coin lock with CV: this try is written down, then it is asked whether CV has the coin (one load in a run without CV's start option)
        if !super::ps130_cvlock::pools_may(&mint, slot) { return Some("cv_has_the_coin"); }
        self.n.most = self.n.most.max(sol + size); None
    }
    fn send_buy(&mut self, pool: &Pk, j: usize, i: u64, now: u64) -> Result<(), &'static str> {
        if let Some(w) = self.gate(pool, j) { return Err(w); }
        // whose turn it is; no account of his = no try
        let (slot, min_out, wi, who) = { let s = &self.pools.get(pool).ok_or("no_pool")?.armed[j]; let wi = (i % s.a.who.len().max(1) as u64) as usize; (s.a.slot, s.min_out, wi, s.a.who.get(wi).ok_or("no_name")?.1?) };
        if who.b == 0 || who.acct == [0u8; 32] { return Err("no_check"); }
        let nl = self.k.lanes.len(); if nl == 0 { return Err("no_lane"); } if !self.bucket.peek(now) { return Err("rate"); }
        // the lane in turn; one whose budget is wanted by others is passed over
        let mut pick = Err("no_lane");
        for d in 0..nl {
            let ix = ((self.li + d as u64) % nl as u64) as usize; let Some(path) = self.paths().index(&self.k.lanes[ix].lane).map(|j| self.paths().list[j].clone()) else { continue };
            if let Err(w) = lane_ok(&path) { pick = Err(w); continue; } if let Some((free, per)) = path.budget_room() { if free <= (per as f64 * self.k.reserve).floor() as usize { pick = Err("lane_reserve"); continue; } }
            if !path.fast_budget() { pick = Err("lane_rate"); continue; } pick = Ok((ix, path)); break;
        }
        let (ix, path) = pick?; self.bucket.try_take(now); self.li += 1; let lane = self.k.lanes[ix].clone();
        let (size, cul, user, rc) = (self.size(), self.k.cu_limit, self.user, self.rc.clone()); let want = self.g.ix(user, slot, &ps43_guard::HSet::default(), 0, Some((who.acct, who.b)));
        let p = self.pools.get_mut(pool).ok_or("no_pool")?;
        if p.tpl.is_empty() { p.tpl = gd::buy_tx_ixs(&p.keys, user, &p.rc(&rc), size, 1, cul, 1, Some(want.clone())); }
        p.m += 1; let price = lane.cu_price + p.m % 1_000; let mut ixs = p.tpl.clone(); ixs[1] = build::cu_price_ix(price.max(1)); ixs[2] = want.clone(); ixs[7].data[16..24].copy_from_slice(&min_out.to_le_bytes());
        // NOTHING LEAVES WITHOUT THE CHECK ON HIS BALANCE AND THE SLOT
        if !has_check(&ixs, &want, &who.acct) { return Err("no_check"); }
        let (mint, sp) = (p.id.mint, p.st.price()); let (sig, tip, tips, bytes) = { let tab = self.sh.tab.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("no_table")?; self.sign_send(&ixs, &lane, path, Some(&tab))? }; self.n.bytes = self.n.bytes.max(bytes);
        let dry = matches!(self.wire, Wire::Dry(_)); self.n.tries += 1; let p = self.pools.get_mut(pool).unwrap();
        // (a dry run: nothing left, nothing can land)
        if !dry { p.last_dl = p.last_dl.max(slot); self.pend.insert(sig, Tr { pool: *pool, cw: slot, kind: Kind::Buy, slot, dl: slot, lane: ix as u8, tip, tips, t: now, asked: false, who: wi as u8 }); }
        self.rec(serde_json::json!({"ev": "mk2_try", "mint": b58(&mint), "sig": bs58::encode(&sig).into_string(), "slot": slot, "i": i, "name": wi + 1, "holder": b58(&who.owner), "acct": b58(&who.acct), "b": who.b, "size": size, "lane": lane.lane, "cu_price": price, "tip": tip, "min_out": min_out, "p_sign": sp, "bytes": bytes, "clock": self.clock}), now);
        Ok(())
    }
    /// sign one tx for one lane and send it -> (signature, tip, tip transfers in front, bytes). The caller took the lane's slot (`fast_budget`)
    fn sign_send(&mut self, ixs: &[build::Ix], lane: &Lane, path: Arc<send::Path>, tab: Option<&build::Alt>) -> Result<([u8; 64], u64, u8, usize), &'static str> {
        let bh = (*BLOCKHASH_CACHE.lock().unwrap_or_else(|e| e.into_inner())).filter(|(_, t, _)| t.elapsed() < Duration::from_secs(20)).map(|x| x.0).ok_or("no_blockhash")?;
        let ovr: Vec<(String, u64)> = lane.tip.map(|t| vec![(lane.lane.clone(), t)]).unwrap_or_default();
        // the tip first, as every arm's; its account is named in full (a block engine reads a tip only there)
        let tips = if lane.tip == Some(0) { Vec::new() } else { lat::tips_for_o(std::slice::from_ref(&path), &ovr) }; let keep: Vec<Pk> = tips.iter().map(|t| t.0).collect();
        let v: Vec<build::Ix> = tips.iter().map(|(t, l)| build::transfer_ix(self.user, *t, *l)).chain(ixs.iter().cloned()).collect(); let raw = build::sign(&build::compile_v0(self.user, &v, bh, tab.as_slice(), &keep).map_err(|_| "compile")?, &self.key);
        if raw.len() > 1232 { return Err("tx_size"); }
        let sig: [u8; 64] = raw.get(1..65).and_then(|s| s.try_into().ok()).ok_or("sign")?;
        let (tip, nt, n) = (tips.iter().map(|t| t.1).sum(), tips.len() as u8, raw.len());
        match &mut self.wire {
            Wire::Test(_, v) => v.push((lane.lane.clone(), raw)),
            Wire::Dry(_) => {}
            Wire::Paths(_, h) => {
                let errs = self.errs.clone();
                h.spawn(async move {
                    if let Err(e) = path.send_prepaid(&raw, None).await {
                        let why = e.code.map(str::to_string).or(e.status.map(|s| s.to_string())).unwrap_or_else(|| "no_answer".into());
                        *errs.lock().unwrap_or_else(|e| e.into_inner()).entry(format!("{}: {why}", path.name)).or_default() += 1;
                    }
                });
            }
        }
        Ok((sig, tip, nt, n))
    }
    /// OUR TX on the stream, landed or failed
    fn own(&mut self, x: &PTx, now: u64) {
        let Some(tr) = self.pend.remove(&x.sig) else { return };
        let ours = x.evs.iter().find_map(|(_, r)| match (gd::decode(r), pool::event(r)) { (Some(gd::Ev::Pool(p)), Some(pool::Ev::Trade(t))) if p.user == self.user && p.pool == tr.pool => Some((p, t)), _ => None });
        // our own trade moved the pool: a sale signed right after it is priced on that state
        if let (Some((_, t)), Some(p)) = (&ours, self.pools.get_mut(&tr.pool)) { p.st = t.after(); }
        let at = |i: u8| x.err_ix == Some(tr.tips + i);
        let res: String = if x.ok { "ok".into() } else {
            match tr.kind {
                Kind::Buy if x.err == Some(gd::ERR_BUY_CAP) => "limit".into(),
                Kind::Buy if at(2) => match x.err.and_then(snipe_guard::client::decode).map(|f| f.kind) { Some(K_DEADLINE) => "deadline", Some(K_HIGH) => "he_has_not_sold", _ => "guard" }.into(),
                Kind::Buy if at(3) => "have_account".into(),
                _ => format!("failed{}", x.err.map(|e| format!(":{e}")).unwrap_or_default()),
            }
        };
        let paid = x.fee + if x.ok { tr.tip } else { 0 }; if !x.ok && tr.kind == Kind::Buy { self.caps.failed(x.fee); self.save_due = true; }
        let kind = match tr.kind { Kind::Buy => "buy", Kind::Sell(_) => "sell", Kind::Close => "close" };
        *self.n.res.entry(format!("{kind}:{}", res.split(':').next().unwrap_or(""))).or_default() += 1;
        if !x.ok { self.n.fees_failed += x.fee; }
        // (written at the end of this function, with the arm's result after this tx: the monitor's RUN P&L follows "run_net")
        let mut land = serde_json::json!({"ev": "mk2_land", "pick": tr.cw, "kind": kind, "sig": bs58::encode(&x.sig).into_string(), "res": res, "err": x.err, "err_ix": x.err_ix, "sent_slot": tr.slot, "deadline": tr.dl,
            "name": tr.who + 1, "slot": x.slot, "idx": x.idx, "fee": x.fee, "tip": if x.ok { tr.tip } else { 0 }, "lane": tr.lane, "ms": (x.t as f64 - tr.t as f64) / 1e6});
        match tr.kind {
            Kind::Buy => match ours.filter(|e| x.ok && e.0.buy) {
                Some((e, t)) => self.filled(&tr, (x.slot, x.idx), e.base, e.user_sol(), t.after().price(), paid, "stream", now),
                None => {
                    if let Some(q) = self.pos.get_mut(&tr.pool) { q.costs += paid; } else {
                        self.lose(-(paid as i64));
                        // it landed but its event cannot be read, or the account exists and we know of no fill: ask what we hold
                        if x.ok { self.pend.insert(x.sig, Tr { asked: true, ..tr.clone() }); }
                        if x.ok || res == "have_account" && self.pools.get(&tr.pool).is_some_and(|p| p.left.is_none() && !p.doubt && p.doubts < 3) {
                            if let Some(p) = self.pools.get_mut(&tr.pool) { p.doubt = true; }
                            self.ask(&tr.pool);
                        }
                    }
                }
            },
            Kind::Close => { self.lose(-(paid as i64)); if x.ok { if let Some(p) = self.pools.get_mut(&tr.pool) { p.left = None; p.closes = 0; } } }
            Kind::Sell(_) => {
                if let Some(q) = self.pos.get_mut(&tr.pool) { q.costs += paid; } else { self.lose(-(paid as i64)); }
                if let Some((e, _)) = ours.filter(|e| x.ok && !e.0.buy) {
                    // was the account closed inside it?
                    if tr.dl == 0 { if let Some(p) = self.pools.get_mut(&tr.pool) { p.left = Some(0); } }
                    self.sold(&tr.pool, (x.slot, x.idx), Some(e.user_sol()), now);
                } else if x.ok { self.ask(&tr.pool); }
            }
        }
        land["run_net"] = self.n.realized.into();
        self.rec(land, now);
        self.limits(now);
        self.share();
    }
    /// fees outside a position go straight into the run's result
    fn lose(&mut self, v: i64) { self.n.realized += v; ACCT.realized.fetch_add(v, Ordering::SeqCst); }

    #[allow(clippy::too_many_arguments)]
    fn filled(&mut self, tr: &Tr, at: (u64, u32), tokens: u64, sol: u64, entry: f64, paid: u64, via: &'static str, now: u64) {
        let Some(p) = self.pools.get_mut(&tr.pool) else { return };
        p.armed.clear();
        let mint = p.id.mint; self.caps.fill(&mint, sol); self.caps.bought(now / 1_000_000_000 + self.ahead); self.save_due = true;
        self.n.fills += 1;
        if let Some(q) = self.pos.get_mut(&tr.pool) {
            // cannot happen while our account exists; if it does, the tokens are sold with the rest
            q.tokens += tokens; q.sol_in += sol; q.costs += paid; q.acct.add(sol);
        } else {
            let q = Pos { n: self.n.fills, cw: tr.cw, fill: at, t: now, tokens, sol_in: sol, entry, costs: paid, exit: None, tries: 0, last_sell: 0, wait: None, acct: PsAcct::open(mint, sol, at.0), q: Quiet::new(at.0, QUIET, HOLD) };
            self.pos.insert(tr.pool, q);
        }
        self.rec(serde_json::json!({"ev": "mk2_fill", "n": self.n.fills, "pick": tr.cw, "mint": b58(&mint), "pool": b58(&tr.pool), "slot": at.0, "idx": at.1, "sent_slot": tr.slot, "tokens": tokens, "sol_in": sol, "cost": paid, "price": entry, "via": via}), now);
        self.line(format!("  MK2 POOLS FILL #{} {} | {:.4} SOL slot {} idx {} (sent for slot {}) {via}", self.n.fills, b58(&mint), sol as f64 / 1e9, at.0, at.1, tr.slot));
        self.share();
    }

    fn exit(&mut self, pool: &Pk, why: &'static str, now: u64) {
        let clock = self.clock;
        let Some(q) = self.pos.get_mut(pool) else { return };
        if q.exit.is_some() { return; }
        q.exit = Some((why, clock));
        let (n, held) = (q.n, clock.saturating_sub(q.fill.0)); let mint = self.pools.get(pool).map_or([0; 32], |p| p.id.mint);
        *self.n.exits.entry(why).or_default() += 1;
        self.rec(serde_json::json!({"ev": "mk2_exit", "n": n, "mint": b58(&mint), "why": why, "slot": clock, "held": held}), now);
        self.sell(pool, now, true);
    }
    /// one round of the sale: a copy on each sale lane that has room NOW. None has (another arm's tries fill them): nothing is sent, and it is due
    /// again at every step as the same try; three slots later it counts as a failed one. `round`: a new try
    fn sell(&mut self, pool: &Pk, now: u64, round: bool) {
        let (clock, k) = (self.clock, self.k.clone());
        let (Some(q), Some(p)) = (self.pos.get_mut(pool), self.pools.get(pool)) else { return };
        if round { q.tries += 1; q.last_sell = clock; q.wait = None; }
        let (n, tokens, id, cw, since) = (q.tries, q.tokens, q.n, q.cw, q.wait);
        let lanes: Vec<Result<Arc<send::Path>, &'static str>> = k.sell_lanes().iter().map(|l| {
            let path = self.paths().index(&l.lane).map(|j| self.paths().list[j].clone()).ok_or("no_lane")?;
            if path.fast_budget() { Ok(path) } else { Err("lane_rate") }
        }).collect();
        let Some(q) = self.pos.get_mut(pool) else { return };
        if lanes.iter().all(|l| l.is_err()) && lanes.iter().any(|l| l.as_ref().err() == Some(&"lane_rate")) {
            if since.is_none() {
                q.wait = Some(now);
                *self.n.skips.entry("sell_waits").or_default() += 1;
                self.rec(serde_json::json!({"ev": "mk2_exit", "what": "sell_waits", "why": "lane_rate", "n": id, "try": n, "slot": clock}), now);
            }
            return;
        }
        q.wait = None; q.last_sell = clock;
        let waited = since.map_or(0.0, |t| now.saturating_sub(t) as f64 / 1e6);
        let slip = match n { 1 => k.slip, 2 => (k.slip * 2.0).min(0.9), _ => 1.0 };
        let est = p.st.sell_out(tokens).unwrap_or(0);
        let floor = ((est as f64) * (1.0 - slip)).floor().max(1.0) as u64;
        // a buy of ours that could still land would find the account gone and fill again: then it stays open
        let close = clock > p.last_dl && n <= 2;
        let (keys, rc, user) = (p.keys.clone(), p.rc(&self.rc), self.user);
        let mut sent = Vec::new();
        for (ci, (lane, path)) in k.sell_lanes().iter().zip(lanes).enumerate() {
            let price = lane.cu_price + n as u64 * 10 + ci as u64;
            let ixs = gd::sell_tx_ixs(&keys, user, &rc, tokens, floor, k.sell_cu, price.max(1), close);
            let r = path.and_then(|path| self.sign_send(&ixs, lane, path, None));
            match r {
                Ok((sig, tip, tips, _)) => {
                    self.n.sells += 1;
                    // dl 0 = this sale leaves the token account open
                    self.pend.insert(sig, Tr { pool: *pool, cw, kind: Kind::Sell(n), slot: clock, dl: if close { clock + 2 } else { 0 }, lane: ci as u8, tip, tips, t: now, asked: true, who: 0 });
                    sent.push(serde_json::json!({"lane": lane.lane, "sig": bs58::encode(&sig).into_string(), "tip": tip}));
                }
                Err(e) => sent.push(serde_json::json!({"lane": lane.lane, "not_sent": e})),
            }
        }
        self.rec(serde_json::json!({"ev": "mk2_exit", "what": "sell", "n": id, "try": n, "tokens": tokens, "est": est, "floor": floor, "close": close, "slot": clock, "waited_ms": waited, "sends": sent}), now);
        // the second try means that none of the first was seen to land: ask what the account holds (a landed sale must not be missed)
        if n >= 2 { self.ask(pool); }
    }
    /// our empty token account goes (its rent comes back), once no buy of ours can land any more
    fn close(&mut self, pool: &Pk, now: u64) {
        let clock = self.clock;
        // no room on the lane now: this slot's turn is left out, not one of the few tries
        let lane0 = self.k.sell_lanes().first().and_then(|l| self.paths().index(&l.lane)).map(|j| self.paths().list[j].clone());
        if lane0.is_some_and(|p| !p.fast_budget()) { *self.n.skips.entry("close_waits").or_default() += 1; return; }
        let Some(p) = self.pools.get_mut(pool) else { return };
        p.left = Some(clock); p.closes += 1;
        let (cw, mint, ata, prog) = (p.cw, p.id.mint, arbx::pda::ata(&self.user, &p.id.mint, &p.id.base_prog), p.id.base_prog);
        let Some(lane) = self.k.sell_lanes().first().cloned() else { return };
        let Some(path) = self.paths().index(&lane.lane).map(|j| self.paths().list[j].clone()) else { return };
        let ixs = vec![build::cu_limit_ix(20_000), build::cu_price_ix((lane.cu_price + clock % 1_000).max(1)), build::close_account_ix(ata, self.user, self.user, prog)];
        let r = self.sign_send(&ixs, &lane, path, None);
        if let Ok((sig, tip, tips, _)) = r { self.pend.insert(sig, Tr { pool: *pool, cw, kind: Kind::Close, slot: clock, dl: clock, lane: 0, tip, tips, t: now, asked: true, who: 0 }); }
        self.rec(serde_json::json!({"ev": "mk2_exit", "what": "close", "mint": b58(&mint), "slot": clock, "sig": r.as_ref().ok().map(|x| bs58::encode(&x.0).into_string()), "not_sent": r.err()}), now);
    }
    /// the run ends and no sale landed: the position is called out and given up (the run must be able to end); the tokens are still ours
    fn unsold(&mut self, pool: &Pk, now: u64) {
        let Some(mut q) = self.pos.remove(pool) else { return };
        let mint = self.pools.get(pool).map_or([0; 32], |p| p.id.mint);
        q.acct.sold(self.clock);
        let net = -(q.sol_in as i64) - q.costs as i64; self.caps.result(&mint, net); self.save_due = true;
        self.lose(net);
        self.rec(serde_json::json!({"ev": "mk2_position", "n": q.n, "pick": q.cw, "mint": b58(&mint), "pool": b58(pool), "fill_slot": q.fill.0, "exit": "UNSOLD", "tokens": q.tokens, "sol_in": q.sol_in, "sol_out": 0, "costs": q.costs, "net": net,
            "sell_tries": q.tries, "run_net": self.n.realized}), now);
        self.line(format!("  MK2 POOLS POSITION #{} UNSOLD after {} tries: SELL BY HAND: mint {} pool {} tokens {}", q.n, q.tries, b58(&mint), b58(pool), q.tokens));
        if !self.dry { tg::raise(arbx::alerts::Level::Critical, "dip_mk2p_unsold", &b58(&mint), "🛑", "MARKHOR 2 pools: a position could not be sold", arbx::alerts::format::Body::new().txt(&format!("sell by hand: mint {} pool {} tokens {}", b58(&mint), b58(pool), q.tokens)), false); }
    }
    fn sell_failed(&mut self, now: u64) { self.n.sell_fail += 1; self.limits(now); }

    /// the sale landed (`out`: SOL out; None = the account is empty but no sale was seen: valued at the pool's price now)
    fn sold(&mut self, pool: &Pk, at: (u64, u32), out: Option<u64>, now: u64) {
        let Some(mut q) = self.pos.remove(pool) else { return };
        let (mint, est) = self.pools.get(pool).map_or(([0; 32], 0), |p| (p.id.mint, p.st.sell_out(q.tokens).unwrap_or(0)));
        let o = out.unwrap_or(est);
        let net = o as i64 - q.sol_in as i64 - q.costs as i64;
        q.acct.sold(at.0);
        self.lose(net); self.caps.result(&mint, net); self.save_due = true;
        self.n.sold += 1;
        if net > 0 { self.n.wins += 1; }
        let ex = q.exit;
        self.rec(serde_json::json!({"ev": "mk2_position", "n": q.n, "pick": q.cw, "mint": b58(&mint), "pool": b58(pool), "fill_slot": q.fill.0, "fill_idx": q.fill.1, "sold_slot": at.0, "sold_idx": at.1, "held": at.0.saturating_sub(q.fill.0),
            "exit": ex.map(|e| e.0), "sol_in": q.sol_in, "sol_out": o, "out_estimated": out.is_none(), "costs": q.costs, "net": net, "sell_tries": q.tries, "run_net": self.n.realized, "fees_failed": self.n.fees_failed}), now);
        self.line(format!("  MK2 POOLS POSITION #{} {} {}: net {:+.6} SOL (in {:.4}, out {:.4}{}, fees {:.6}) | pools part {:+.6} SOL", q.n, b58(&mint), ex.map_or("?", |e| e.0), net as f64 / 1e9, q.sol_in as f64 / 1e9, o as f64 / 1e9,
            if out.is_none() { " estimated" } else { "" }, q.costs as f64 / 1e9, self.n.realized as f64 / 1e9));
    }

    /// tries past their deadline that the stream never showed: one question per pool: does our token account hold anything?
    fn unseen(&mut self) {
        let c = self.clock;
        let mut ps: Vec<Pk> = self.pend.values().filter(|t| t.kind == Kind::Buy && !t.asked && c > t.dl + 3).map(|t| t.pool).collect();
        ps.sort_unstable(); ps.dedup();
        for p in &ps { for t in self.pend.values_mut().filter(|t| t.pool == *p && t.kind == Kind::Buy && c > t.dl + 3) { t.asked = true; } self.ask(p); }
        self.pend.retain(|_, t| if t.kind == Kind::Buy { !(t.asked && c > t.dl + 400) } else { c < t.slot + 400 });
    }
    fn ask(&mut self, pool: &Pk) {
        let Some(p) = self.pools.get(pool) else { return };
        let ata = arbx::pda::ata(&self.user, &p.id.mint, &p.id.base_prog);
        self.asks.push(*pool);
        if self.asks.len() > 1_024 { self.asks.drain(..512); }
        let Wire::Paths(_, h) = &self.wire else { return };
        let (rpc, ans, pool, min) = (self.rpc.clone(), self.ans.clone(), *pool, p.last_dl + 1);
        h.spawn(async move { let r = crate::tok_read_retry(&rpc, &ata, "confirmed", min, 5).await.amount(); ans.lock().unwrap_or_else(|e| e.into_inner()).push((pool, r)); });
    }
    /// a test's RPC answer
    #[cfg(test)]
    pub fn answer(&self, pool: Pk, a: Option<u64>) { self.ans.lock().unwrap().push((pool, a)); }
    fn answers(&mut self, now: u64) {
        let v = std::mem::take(&mut *self.ans.lock().unwrap_or_else(|e| e.into_inner()));
        for (pool, a) in v {
            let c = self.clock;
            if let Some(p) = self.pools.get_mut(&pool) { if p.doubt && a.is_some() { p.doubt = false; p.doubts += 1; } }
            match (a, self.pos.get(&pool).map(|q| q.exit.is_some())) {
                // the account is empty after a sale of ours: it landed, the stream did not show it
                (Some(0), Some(true)) => {
                    let open = self.pend.values().any(|t| t.pool == pool && matches!(t.kind, Kind::Sell(_)) && t.dl == 0);
                    if open { if let Some(p) = self.pools.get_mut(&pool) { p.left = Some(0); } }
                    self.sold(&pool, (c, 0), None, now)
                }
                (Some(0), None) => self.pend.retain(|_, t| !(t.pool == pool && t.asked && t.kind == Kind::Buy)),
                // we know of the position: the tries asked about are over (the answer is from after their last slot)
                (Some(_), Some(_)) => self.pend.retain(|_, t| !(t.pool == pool && t.asked && t.kind == Kind::Buy)),
                // a buy landed that the stream did not show: it is ours, sold at once (how old it is nobody knows)
                (Some(n), None) if n > 0 => {
                    // another arm of this wallet holds the token, or no try of ours is open: not ours to sell, and no try can fill here
                    let mint = self.pools.get(&pool).map_or([0; 32], |p| p.id.mint);
                    let other = ACCT.open_pos.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&mint);
                    let tr = self.pend.values().filter(|t| t.pool == pool && t.kind == Kind::Buy).max_by_key(|t| t.t).cloned().filter(|_| !other);
                    let Some(tr) = tr else {
                        if let Some(p) = self.pools.get_mut(&pool) { p.doubts = 3; }
                        self.rec(serde_json::json!({"ev": "mk2_exit", "what": "not_ours", "mint": b58(&mint), "pool": b58(&pool), "tokens": n, "other_arm": other}), now);
                        self.line(format!("  MK2 pools: the wallet holds {n} of mint {} and no try of the pools part explains it{}: left alone, no more tries on that pool", b58(&mint), if other { " (another arm's position)" } else { "" }));
                        continue
                    };
                    self.pend.retain(|_, t| !(t.pool == pool && t.asked && t.kind == Kind::Buy));
                    self.n.unseen_fills += 1;
                    if let Some(p) = self.pools.get_mut(&pool) { p.doubts = 0; }
                    let (size, price) = (self.size(), self.pools.get(&pool).map_or(0.0, |p| p.st.price()));
                    self.filled(&tr, (tr.dl, 0), n, size, price, 5_000, "rpc", now);
                    self.exit(&pool, "unseen_fill", now);
                }
                (None, _) => { *self.n.skips.entry("rpc_no_answer").or_default() += 1; }
                (Some(_), None) => {}
            }
            self.limits(now);
        }
    }
    /// A LIMIT IS REACHED: back to log, held, said aloud; positions still leave
    fn limits(&mut self, now: u64) {
        if !self.sh.live.load(Ordering::SeqCst) { return; } let (n, k) = (&self.n, &self.k); let sol = |x: i64| x as f64 / 1e9;
        let day = self.caps.day(now / 1_000_000_000 + self.ahead); let werr = self.sh.werr.lock().unwrap_or_else(|e| e.into_inner()).take();
        let hit = if let Some(e) = werr { Some(("mk2p_caps_file", format!("its caps cannot be written: {e}"))) } else if n.sell_fail >= k.sell_fail_max { Some(("mk2p_sell_fail_max", format!("{} sales did not land", n.sell_fail))) } else if day >= k.buys_day.unwrap_or(0) { Some(("mk2p_buys_day", format!("{day} buys in 24 hours >= {}", k.buys_day.unwrap_or(0)))) }
            else { self.caps.over(&k.caps(), self.size()).map(|(w, t)| (match w { "sl1_fee_cap" => "mk2p_fee_cap", "sl1_loss_cap" => "mk2p_loss_cap", x => x }, t)) };
        let Some((why, what)) = hit else { return };
        *self.sh.limit.lock().unwrap_or_else(|e| e.into_inner()) = Some((why, what.clone())); self.sh.cap.store(true, Ordering::SeqCst); self.sh.live.store(false, Ordering::SeqCst); for p in self.pools.values_mut() { p.armed.clear(); }
        self.rec(serde_json::json!({"ev": "mk2_limit", "why": why, "what": what, "fills": self.caps.fills, "fees": self.caps.fees, "realized": self.caps.realized, "open": self.pos.len()}), now);
        self.line(format!("  MARKHOR 2 POOLS STOPPED ({why}: {what}): back to LOG and HELD (it goes live again only by the words \"log\", then \"live\") | {:+.6} SOL, {} open position(s) still sold", sol(self.caps.realized), self.pos.len()));
        if !self.dry { tg::raise(arbx::alerts::Level::Warning, "dip_mk2p_limit", why, "⏸️", "MARKHOR 2 pools back to LOG", arbx::alerts::format::Body::new().kv("why", why.to_string()).kv("what", what), false); }
    }
    pub fn json(&self) -> serde_json::Value {
        let (n, c, pc) = (&self.n, &self.caps, |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) }); let sol = |x: u64| x as f64 / 1e9;
        serde_json::json!({"live": self.sh.live.load(Ordering::SeqCst), "dry": self.dry, "picks": n.picks, "tries": n.tries, "no_try": n.skips, "sales_seen": n.sales, "res": n.res, "fills": n.fills, "wins": n.wins, "sold": n.sold, "open": self.pos.len(), "pending": self.pend.len(), "sells": n.sells, "send_err": *self.errs.lock().unwrap_or_else(|e| e.into_inner()), "sell_fail": n.sell_fail, "exits": n.exits,
            "unseen_fills": n.unseen_fills, "fees_failed": n.fees_failed, "realized": n.realized, "most_out": sol(n.most), "longest_tx": n.bytes, "blocklist_would": n.bl_would, "size": sol(self.size()), "caps": {"fills": c.fills, "buys_24h": c.day(now_ns() / 1_000_000_000 + self.ahead), "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "open": c.open.len(), "starts": c.starts}, "limit": self.sh.limit.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|x| x.0),
            "try_us": pc(&self.us_try), "try_late_ms": pc(&self.late), "msg_drop": self.sh.drop.load(Ordering::Relaxed)})
    }
}
/// nothing open and nothing that could still fill
pub fn idle(sh: &LSh) -> bool { sh.open.load(Ordering::SeqCst) == 0 && sh.pend.load(Ordering::SeqCst) == 0 }
/// THE LIVE THREAD
pub fn live_thread(mut l: Lv, rx: crossbeam_channel::Receiver<LIn>, slot: Arc<Shared>) {
    let mut last = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(1)) {
            Ok(LIn::Finish(r)) => { let _ = r.send(l.json()); return; }
            Ok(m) => { l.on_msg(m, now_ns()); for _ in 0..256 { match rx.try_recv() { Ok(LIn::Finish(r)) => { let _ = r.send(l.json()); return; } Ok(m) => l.on_msg(m, now_ns()), Err(_) => break } } }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            // the core thread is gone: the positions still leave on the clock
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => { if idle(&l.sh) { return; } std::thread::sleep(Duration::from_millis(2)); }
        }
        l.step(now_ns(), slot.cur_slot());
        if last.elapsed() >= Duration::from_secs(1) { last = Instant::now(); *l.sh.stat.lock().unwrap_or_else(|e| e.into_inner()) = l.json(); }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Default)]
pub struct Lm {
    /// it trades (dry: builds) now; "live" needs the word "log" first; the notes ran when the file was last read
    pub on: bool, pub held: bool, log: bool, pub said: Option<String>, asked_at: Option<Instant>, pub caps_path: Option<String>, caps: Option<Caps>, pub tx: Option<crossbeam_channel::Sender<LIn>>, pub sh: Arc<LSh>, h: Option<std::thread::JoinHandle<()>>, pub dead: bool, pub set_due: bool, pub stop_due: bool,
    #[cfg(test)]
    pub test_paths: Option<Arc<send::Paths>>,
    #[cfg(test)]
    pub test: Option<(Lv, crossbeam_channel::Receiver<LIn>)>,
}
impl PsLive {
    /// why "live" cannot be now (None: it can). The caps file is opened here
    fn mk2pl_no(&mut self) -> Option<String> {
        if !opened() { return Some(NO_LIVE.into()); }
        let k = self.mk2p.k.l.clone(); let u = k.unset(); if !u.is_empty() { return Some(format!("live needs its limits and lanes written in the control file: {} (no defaults, no \"off\")", u.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "))); }
        if self.mk2p.lv.dead { return Some("its live thread died in this run".into()); }
        if let Some((w, waits)) = self.mk2p.tab.no(self.mk2p.lv.on) { if !waits { self.mk2p.lv.held = true; } return Some(w); }
        if self.d43.book.is_none() { return Some("live needs --presend-live-tbal on (the holders' real balances)".into()); }
        if !self.cfg.dry && !self.cx68.is_live() { return Some("live needs CROWDEXIT live first (its start checks our guard program for this wallet)".into()); }
        // one token account per coin: a balance could not be told apart
        if let Some(w) = self.mk2pl_other() { self.mk2p.lv.held = true; return Some(format!("{w} (one token account per coin)")); }
        let Some(ps) = self.mk2pl_paths() else { return Some("no send paths".into()) };
        for l in k.lanes.iter().chain(k.sell_lanes()) { if ps.index(&l.lane).is_none() { return Some(format!("lane {} is not one of this run's send paths", l.lane)); } }
        if let Some(l) = k.lanes.iter().find(|l| ps.index(&l.lane).is_some_and(|i| lane_ok(&ps.list[i]).is_err())) { return Some(format!("{}: a Nozomi lane carries no tries", l.lane)); }
        if self.mk2p.lv.tx.is_none() && self.mk2p.lv.caps.is_none() {
            let Some(p) = self.mk2p.lv.caps_path.clone().or_else(|| crate::arg("--dip-log").map(|p| format!("{p}.mk2pcaps"))) else { return Some("live needs --dip-log (its caps file is kept beside it)".into()) };
            match Caps::start(&p) {
                Ok(c) => { let d = c.day(now_ns() / 1_000_000_000); self.rec(serde_json::json!({"ev": "mk2_caps", "part": "pools", "path": p, "start": c.starts, "fills": c.fills, "buys_24h": d, "fees": c.fees, "realized": c.realized, "orphan": c.orphan, "t": now_ns()}));
                    self.line(format!("  MARKHOR 2 POOLS limits of this run (engine start {}): {d} buys in 24 hours, {} in all, {:.4} SOL fees, {:+.4} SOL realized{} | {p}", c.starts, c.fills, c.fees as f64 / 1e9, c.realized as f64 / 1e9, if c.orphan > 0 { format!(", {:.3} SOL in positions an earlier engine left open (count as lost)", c.orphan as f64 / 1e9) } else { String::new() })); self.mk2p.lv.caps = Some(c); self.mk2p.lv.caps_path = Some(p); }
                Err(e) => return Some(format!("its caps file: {e}")),
            }
        }
        // a buy that cannot fit under its limits is refused here, not by its thread a moment after "live" was said
        if !self.mk2p.lv.on {
            let sol = |x: u64| x as f64 / 1e9; let size = ((arbx::markhor_poolbook::SIZE * 1e9) as u64).min(k.size_cap.unwrap_or(0)).min(self.cfg.size_cap); let (o, l) = (k.out_cap.unwrap_or(0), k.loss_cap.unwrap_or(0));
            if size > o { return Some(format!("a buy of {} SOL does not fit under mk2p_out_cap {}", sol(size), sol(o))); } if size > l { return Some(format!("a buy of {} SOL does not fit under mk2p_loss_cap {}", sol(size), sol(l))); }
            if let Some((w, t)) = self.mk2p.lv.caps.as_ref().and_then(|c| c.over(&k.caps(), size)) { return Some(format!("a limit is reached: {} ({t})", w.replacen("sl1_", "mk2p_", 1))); }
        }
        None
    }
    fn mk2pl_other(&self) -> Option<&'static str> { if self.pp1.mode == super::ps55_mh1::M3::Live { Some("the pool arm pp1 is live") } else if self.gd67.mode == super::ps52_predl7::Mode::Live || !self.gd67.pos.is_empty() { Some("the GD arm is live or holds a position") } else { None } }
    fn mk2pl_paths(&self) -> Option<Arc<send::Paths>> {
        #[cfg(test)]
        if let Some(p) = &self.mk2p.lv.test_paths { return Some(p.clone()); }
        ALL_PATHS.get().cloned()
    }
    /// the control file was read, or the tick asks again: is it live now? What is said is said once
    pub(super) fn mk2pl_apply(&mut self, path: &str) {
        let (notes, live) = (self.mk2p.on && self.mk2p.tap.is_some() && !self.mk2p.dead, self.mk2p.asked); let was_log = std::mem::replace(&mut self.mk2p.lv.log, notes);
        if !(notes && live) { self.mk2p.lv.held = false; self.mk2p.lv.said = None; self.mk2pl_sync(false); return; }
        if !was_log { self.mk2p.lv.held = true; } let on = self.mk2p.lv.on;
        let no = self.mk2pl_no().or_else(|| self.mk2p.lv.held.then(|| "a live at the first read, from off, or after a limit, is HELD: write \"log\", then \"live\"".to_string())).or_else(|| (!on && !self.mk2p.sh.ready.load(Ordering::Acquire)).then(|| "its notes are not ready yet".to_string()));
        let Some(e) = no else { self.mk2p.lv.said = None; self.mk2pl_sync(true); if !on && self.mk2p.lv.on { let m = self.mk2pl_meaning(); self.mk2p_out(true, serde_json::json!({"dip115p": {"mk2_pools": "live"}, "was": {"dip115p": {"mk2_pools": "log"}}, "path": path}), m); } return };
        if on { self.mk2p.lv.held = true; } let new = self.mk2p.lv.said.as_ref() != Some(&e); self.mk2p.lv.said = Some(e.clone()); self.mk2pl_sync(false);
        if new { let waits = !self.mk2p.lv.held && (e.starts_with("its notes are not ready") || e.starts_with(super::ps123_mk2ptab::WAITS)); let mut j = serde_json::json!({"key": "mk2_pools", "err": e, "kept": "log", "path": path}); if waits { j["waits"] = true.into(); } self.mk2p_out(false, j, format!("  PRESEND LIVE LEDGER MODES dip115 pools: \"mk2_pools\" \"live\" {} ({e}): log", if waits { "WAITS and goes live by itself" } else { "REFUSED" })); }
    }
    fn mk2pl_sync(&mut self, on: bool) {
        if on && self.mk2p.lv.tx.is_none() && !self.mk2pl_start() { return; } let was = std::mem::replace(&mut self.mk2p.lv.on, on); if !on && !was { return; }
        if on && !was { *self.mk2p.lv.sh.limit.lock().unwrap_or_else(|e| e.into_inner()) = None; self.mk2p.lv.sh.cap.store(false, Ordering::SeqCst); }
        self.mk2p.lv.sh.live.store(on, Ordering::SeqCst); if on { self.mk2p.lv.set_due = true; self.mk2pl_set(); if !was { if let Some(t) = &self.mk2p.lv.tx { let _ = t.try_send(LIn::Fresh); } self.mk2p_to_core(); } }
    }
    fn mk2pl_set(&mut self) { if !std::mem::take(&mut self.mk2p.lv.set_due) { return; } if let Some(t) = &self.mk2p.lv.tx { self.mk2p.lv.set_due = matches!(t.try_send(LIn::Set(Box::new(self.mk2p.k.l.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); } }
    /// its thread (once per run, at the first live)
    fn mk2pl_start(&mut self) -> bool {
        let (Some(paths), Some(caps)) = (self.mk2pl_paths(), self.mk2p.lv.caps.take()) else { return false }; let (tx, rx) = crossbeam_channel::bounded::<LIn>(Q_LIVE); let sh = self.mk2p.lv.sh.clone(); let g = (self.cx68.program, self.cx68.allowlist);
        // the caps' file: written by a thread of its own, a sale never waits for the disk
        let wtx = self.mk2p.lv.caps_path.clone().and_then(|p| { let (t, r) = crossbeam_channel::unbounded::<Caps>(); let s = sh.clone(); std::thread::Builder::new().name("mk2p-caps".into()).spawn(move || while let Ok(mut c) = r.recv() { while let Ok(n) = r.try_recv() { c = n; } if let Err(e) = c.save(&p) { *s.werr.lock().unwrap_or_else(|e| e.into_inner()) = Some(e); } }).ok().map(|_| t) });
        if wtx.is_none() { self.line("  MARKHOR 2 POOLS LIVE: no thread for its caps: log".into()); return false; }
        #[cfg(test)]
        if self.mk2p.no_threads { let l = Lv::new(self.mk2p.k.l.clone(), self.user, self.key.clone(), self.rpc.clone(), self.out.clone(), sh, Wire::Test(paths, Vec::new()), true, self.cfg.size_cap, g, caps, wtx); self.mk2p.lv.test = Some((l, rx)); self.mk2p.lv.tx = Some(tx); return true; }
        let wire = if self.cfg.dry { Wire::Dry(paths) } else { match tokio::runtime::Handle::try_current() { Ok(h) => Wire::Paths(paths, h), Err(_) => { self.line("  MARKHOR 2 POOLS LIVE: no async runtime here: log".into()); return false; } } };
        let l = Lv::new(self.mk2p.k.l.clone(), self.user, self.key.clone(), self.rpc.clone(), self.out.clone(), sh, wire, self.cfg.dry, self.cfg.size_cap, g, caps, wtx); let clock = self.sh.clone();
        match std::thread::Builder::new().name("mk2p-live".into()).spawn(move || live_thread(l, rx, clock)) { Ok(h) => { self.mk2p.lv.h = Some(h); self.mk2p.lv.tx = Some(tx); true } Err(e) => { self.line(format!("  MARKHOR 2 POOLS LIVE: no thread ({e}): log")); false } }
    }
    fn mk2pl_meaning(&self) -> String {
        let k = &self.mk2p.k.l; let top = self.cfg.size_cap as f64 / 1e9; let sol = |x: Option<u64>| x.unwrap_or(0) as f64 / 1e9; let n = |v: &[Lane]| v.iter().map(|l| l.lane.as_str()).collect::<Vec<_>>().join("+");
        format!("  MARKHOR 2 POOLS LIVE{}: buys of up to {} SOL (the rule's {}{}), at most {} SOL out at once in all pools together, {TRIES} tries for each pick from {} ms into the slot before on {}, each with the check on ONE name's token account and the slot, through the lookup table {}, no nozomi; sold after {QUIET} slots without a buy, {HOLD} at the latest, on {}; back to log at {} SOL fees of failed tries, {} SOL lost, {} buys a day",
            if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }, sol(k.size_cap).min(arbx::markhor_poolbook::SIZE).min(top), arbx::markhor_poolbook::SIZE, if top < sol(k.size_cap) { format!("; its size cap says {}, but NO BUY OF THIS RUN MAY BE OVER {top} SOL: the start's --max-sol", sol(k.size_cap)) } else { String::new() }, sol(k.out_cap), k.start_ms, n(&k.lanes), k.table.map_or(String::new(), |t| b58(&t)), n(&k.sell_lanes), sol(k.fee_cap), sol(k.loss_cap), k.buys_day.unwrap_or(0))
    }
    pub(super) fn mk2pl_idle(&self) -> bool { self.mk2p.lv.tx.is_none() || self.mk2p.lv.dead || idle(&self.mk2p.lv.sh) }
    pub(super) fn mk2pl_open(&self) -> u64 { if self.mk2p.lv.tx.is_none() || self.mk2p.lv.dead { 0 } else { self.mk2p.lv.sh.open.load(Ordering::SeqCst) } }
    pub(super) fn mk2pl_why(&self) -> String { format!("MARKHOR 2 pools: {} position(s) open, {} tries unresolved", self.mk2p.lv.sh.open.load(Ordering::SeqCst), self.mk2p.lv.sh.pend.load(Ordering::SeqCst)) }
    /// what the blocklist says of the picks' names (the main loop, behind its own work for a tx)
    pub(super) fn mk2pl_block(&self) { self.mk2p.lv.sh.bl.answer(|m, w| if self.bl.is_none() { None } else { self.bl_hit(m, w, "holder", None).map(|x| x.1) }); }
    fn mk2pl_back(&mut self, why: &str) { self.mk2p.lv.held = true; self.mk2p.lv.said = Some(why.to_string()); self.mk2pl_sync(false); self.mk2p_out(true, serde_json::json!({"dip115p": {"mk2_pools": "log"}, "was": {"dip115p": {"mk2_pools": "live"}}, "why": why}), format!("  PRESEND LIVE LEDGER MODES dip115 pools: \"mk2_pools\" \"live\" -> \"log\", HELD ({why})")); }
    pub(super) fn mk2pl_tick(&mut self) {
        if self.mk2p.asked && !self.mk2p.lv.on && !self.mk2p.lv.held && self.mk2p.lv.asked_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) { self.mk2p.lv.asked_at = Some(Instant::now()); let p = self.mk2p.ctl.as_ref().map_or(String::new(), |c| c.0.clone()); self.mk2pl_apply(&p); }
        if self.mk2p.lv.tx.is_none() { return; }
        // a stop of the run reaches the thread within one tick: no buy, everything sold; its pause and breaker: no buy
        let stop = matches!(self.stopped, Some("run_end") | Some("run_stopping") | Some("kill_switch")) || self.stopped.is_some() && DIP_NO_FIRE.load(Ordering::Relaxed); let hold = self.rearm_halted() || self.paused47_peek() || breaker_paused(&self.sh); self.mk2p.lv.sh.stop.store(stop, Ordering::SeqCst); self.mk2p.lv.sh.hold.store(hold, Ordering::SeqCst); self.mk2pl_set();
        if self.mk2p.lv.on { if let Some((w, _)) = self.mk2p.tab.no(true) { self.mk2pl_back(&w); } }
        if self.mk2p.lv.on { if let Some(w) = self.mk2pl_other() { self.mk2pl_back(w); } } if self.mk2p.lv.on && self.mk2p.dead { self.mk2pl_back("its notes' thread died"); }
        let l = self.mk2p.lv.sh.limit.lock().unwrap_or_else(|e| e.into_inner()).clone(); if let Some((w, t)) = l.filter(|_| self.mk2p.lv.on) { self.mk2pl_back(&format!("{w}: {t}")); }
        if self.mk2p.lv.stop_due && self.mk2pl_idle() { self.mk2p.lv.stop_due = false; if !self.mk2p.on { self.mk2p_threads_stop(); } }
        if !self.mk2p.lv.dead && self.mk2p.lv.h.as_ref().is_some_and(|h| h.is_finished()) {
            self.mk2p.lv.dead = true; if self.mk2p.lv.on { self.mk2pl_back("its live thread died"); } self.mk2p.lv.sh.live.store(false, Ordering::SeqCst); let held: Vec<String> = if self.mk2p.lv.sh.open.load(Ordering::SeqCst) == 0 { Vec::new() } else { self.mk2p.lv.sh.held.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(p, m, n)| format!("mint {} pool {} tokens {n}", b58(m), b58(p))).collect() };
            self.rec(serde_json::json!({"ev": "mk2_file", "part": "pools", "ok": false, "what": "live thread died", "held": held, "t": now_ns()})); self.line(format!("  MARKHOR 2 POOLS: its live thread DIED: no more buys. {}", if held.is_empty() { "It held nothing.".into() } else { format!("SELL BY HAND: {}", held.join("; ")) }));
            if !self.cfg.dry { tg::raise(arbx::alerts::Level::Critical, "dip_mk2p_dead", "dead", "🛑", "MARKHOR 2 pools: the live thread died", arbx::alerts::format::Body::new().txt(&if held.is_empty() { "it held nothing".to_string() } else { format!("sell by hand: {}", held.join("; ")) }), false); }
        }
    }
    pub(super) fn mk2pl_finish(&mut self) -> Option<serde_json::Value> {
        let t = self.mk2p.lv.tx.take()?; let last = || self.mk2p.lv.sh.stat.lock().unwrap_or_else(|e| e.into_inner()).clone(); let (tx, rx) = crossbeam_channel::bounded(1);
        #[cfg(test)]
        if let Some((l, _)) = &self.mk2p.lv.test { return Some(l.json()); }
        Some(if self.mk2p.lv.dead || t.send_timeout(LIn::Finish(tx), Duration::from_secs(1)).is_err() { serde_json::json!({"err": "no live thread", "last": last()}) } else { rx.recv_timeout(Duration::from_secs(2)).unwrap_or_else(|_| last()) })
    }
}
#[cfg(test)]
#[path = "dip115_mk2plive_tests.rs"]
mod dip115_mk2plive_tests;
