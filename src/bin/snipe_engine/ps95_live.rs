// =====================================================================================================================
// dip95 STAGE 2: THE POOL ARM'S LIVE PATH ("pp1": "live"; the arm, its stream and its decisions: ps95_pp1.rs). Nothing of this file runs
// while "pp1" is absent / off / log: its thread starts with the first "live".
//
// ITS OWN THREAD (pp1-live), fed by the core thread (ON slots, trades of the pools it cares for, our own txs) and by the engine's slot
// clock. The engine's loop only switches it and reads its flags: a slow signature, lane or RPC here never holds another arm, and if the
// stream or the core thread dies, positions still leave on the slot clock (and on the wall clock when that stands still).
//
// THE BUY (gd.rs buy_tx_ixs, dip67's builder): for an ON slot s, pp1_k tries spread over slot s, each its own signature (its CU price +
// its number in micro-lamports), on pp1_lanes in turn. Each: pp1_size SOL, minimum tokens = what the size buys pp1_limit under the price
// of the newest trade seen when it is signed, valid through slot s + pp1_deadline_slots.
// WHAT PROTECTS A POOL BUY, on chain: (1) the minimum out: no fill above the limit; (2) the Lighthouse slot deadline: no late fill; (3) our
// token account is made with the NON-idempotent create: while it exists every other try fails, so one position per pool even when we have
// not seen the fill yet; (4) everything is in one tx: a failed try costs its fee, never a tip, never SOL left in a wrapped account.
// WHAT DOES NOT: our snipe-guard program (its curve band reads a pump CURVE account; its holder floors are not wired here), so a pool buy
// has no check on who sold; nothing on chain stops a fall after the buy: that is the timer and pp1_stop, which need our sale to land.
//
// THE SALE: everything, signed when the slot clock reaches buy slot + pp1_exit_slots - pp1_sell_lead, so that it lands at + pp1_exit_slots;
// at once when the price is pp1_stop under the price right after our buy, or when the run stops. One copy per pp1_sell_lanes; a try not
// landed after 2 slots is repeated with a lower floor (none from the third on; every 50 slots after 20 tries; given up aloud at the run's end). The token account is closed inside the sale (its rent
// comes back) unless one of our buys could still land (then a second fill would be possible: it stays open).
//
// CAPS (run; any one reached: no more buys, "pp1" back to log and held, open positions still leave): pp1_max_fills, pp1_fee_cap,
// pp1_loss_cap, pp1_max_windows, pp1_sell_fail_max. At once: pp1_max_open pools. RATE: pp1_max_per_sec, and pp1_reserve of every lane's own
// budget is left to the other arms. The position counts at cost in the run's kill switch / profit lock, its result in the run's realized.
// RECORDS: pp1_try, pp1_land (every tx of ours the stream shows: buy, sell, close), pp1_fill, pp1_exit (why; each sale and close sent), pp1_position, pp1_budget; the part "live" of pp1_status / dip95_pool.
// =====================================================================================================================
use super::*;
use super::super::gd67::Lane;
use arbx::gd::{self, PoolSt};
use std::collections::VecDeque;

pub const KEYS_L: [&str; 17] = ["pp1_lanes", "pp1_sell_lanes", "pp1_cu_limit", "pp1_sell_cu_limit", "pp1_deadline_slots", "pp1_slot_ms", "pp1_max_per_sec", "pp1_reserve", "pp1_max_open", "pp1_sell_lead", "pp1_sell_slip", "pp1_stop",
    "pp1_max_fills", "pp1_fee_cap", "pp1_loss_cap", "pp1_max_windows", "pp1_sell_fail_max"];
pub const Q_LIVE: usize = 16_384;
/// a sale not seen to land: again after 2 slots this many times, then every 50 slots; when the run stops it is given up after them, aloud
const QUICK_SELLS: u32 = 20;
/// closing an account that is not empty (someone sent tokens to it) fails each time: that many tries
const MAX_CLOSES: u32 = 5;
/// SOL kept free besides the size (as the other arms' balance gate)
const FREE: u64 = 30_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct LKeys {
    pub lanes: Vec<Lane>, pub sell_lanes: Option<Vec<Lane>>, pub cu_limit: u32, pub sell_cu: u32, pub dl: u64, pub slot_ms: u64, pub per_sec: u64, pub reserve: f64, pub max_open: u64, pub sell_lead: u64, pub slip: f64, pub stop: f64,
    pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64, pub max_windows: u64, pub sell_fail_max: u64,
}
impl Default for LKeys {
    fn default() -> LKeys {
        LKeys { lanes: Vec::new(), sell_lanes: None, cu_limit: 180_000, sell_cu: 140_000, dl: 1, slot_ms: 216, per_sec: 60, reserve: 0.5, max_open: 3, sell_lead: 1, slip: 0.25, stop: 0.30,
            max_fills: 40, fee_cap: 600_000_000, loss_cap: 500_000_000, max_windows: 3_000, sell_fail_max: 3 }
    }
}
impl LKeys {
    /// (absent or empty: "live" is refused: a sale must never leave at the buys' price by accident)
    pub fn sell_lanes(&self) -> &[Lane] { self.sell_lanes.as_deref().unwrap_or(&[]) }
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let l = |v: &[Lane]| serde_json::json!(v.iter().map(|x| x.json()).collect::<Vec<_>>());
        vec![("pp1_lanes", l(&self.lanes)), ("pp1_sell_lanes", self.sell_lanes.as_deref().map(l).unwrap_or_default()), ("pp1_cu_limit", self.cu_limit.into()), ("pp1_sell_cu_limit", self.sell_cu.into()),
            ("pp1_deadline_slots", self.dl.into()), ("pp1_slot_ms", self.slot_ms.into()), ("pp1_max_per_sec", self.per_sec.into()), ("pp1_reserve", self.reserve.into()), ("pp1_max_open", self.max_open.into()),
            ("pp1_sell_lead", self.sell_lead.into()), ("pp1_sell_slip", self.slip.into()), ("pp1_stop", self.stop.into()), ("pp1_max_fills", self.max_fills.into()), ("pp1_fee_cap", sol_j(self.fee_cap)),
            ("pp1_loss_cap", sol_j(self.loss_cap)), ("pp1_max_windows", self.max_windows.into()), ("pp1_sell_fail_max", self.sell_fail_max.into())]
    }
    /// one key (Err: refused, unchanged); None: not one of these
    pub fn set(&mut self, key: &str, x: &serde_json::Value) -> Option<Result<(), String>> {
        fn go(k: &mut LKeys, key: &str, x: &serde_json::Value) -> Result<(), String> {
            match key {
                "pp1_lanes" => k.lanes = super::super::gd67::lanes_of(x)?,
                "pp1_sell_lanes" => k.sell_lanes = Some(super::super::gd67::lanes_of(x)?),
                "pp1_cu_limit" => k.cu_limit = int(x, 120_000, 400_000)? as u32,
                "pp1_sell_cu_limit" => k.sell_cu = int(x, 100_000, 400_000)? as u32,
                "pp1_deadline_slots" => k.dl = int(x, 0, 8)?,
                "pp1_slot_ms" => k.slot_ms = int(x, 50, 1_000)?,
                "pp1_max_per_sec" => k.per_sec = int(x, 1, 1_000)?,
                "pp1_reserve" => k.reserve = flt(x, 0.0, 1.0)?,
                "pp1_max_open" => k.max_open = int(x, 1, 16)?,
                "pp1_sell_lead" => k.sell_lead = int(x, 0, 10)?,
                "pp1_sell_slip" => k.slip = flt(x, 0.01, 0.9)?,
                "pp1_stop" => k.stop = flt(x, 0.0, 0.95)?,
                "pp1_max_fills" => k.max_fills = int(x, 1, 100_000)?,
                "pp1_fee_cap" => k.fee_cap = lam(x, 0.001, 10.0)?,
                "pp1_loss_cap" => k.loss_cap = lam(x, 0.001, 50.0)?,
                "pp1_max_windows" => k.max_windows = int(x, 1, 1_000_000)?,
                "pp1_sell_fail_max" => k.sell_fail_max = int(x, 1, 50)?,
                _ => unreachable!(),
            }
            Ok(())
        }
        KEYS_L.contains(&key).then(|| go(self, key, x))
    }
    pub fn keep(&mut self, s: &LKeys, key: &str) {
        let s = s.clone();
        match key {
            "pp1_lanes" => self.lanes = s.lanes, "pp1_sell_lanes" => self.sell_lanes = s.sell_lanes, "pp1_cu_limit" => self.cu_limit = s.cu_limit, "pp1_sell_cu_limit" => self.sell_cu = s.sell_cu, "pp1_deadline_slots" => self.dl = s.dl,
            "pp1_slot_ms" => self.slot_ms = s.slot_ms, "pp1_max_per_sec" => self.per_sec = s.per_sec, "pp1_reserve" => self.reserve = s.reserve, "pp1_max_open" => self.max_open = s.max_open, "pp1_sell_lead" => self.sell_lead = s.sell_lead,
            "pp1_sell_slip" => self.slip = s.slip, "pp1_stop" => self.stop = s.stop, "pp1_max_fills" => self.max_fills = s.max_fills, "pp1_fee_cap" => self.fee_cap = s.fee_cap, "pp1_loss_cap" => self.loss_cap = s.loss_cap,
            "pp1_max_windows" => self.max_windows = s.max_windows, "pp1_sell_fail_max" => self.sell_fail_max = s.sell_fail_max, _ => {}
        }
    }
}

/// what the main loop and the core thread share with the live thread
#[derive(Default)]
pub struct LSh {
    /// "pp1" is live (buys allowed) / the run ends or was stopped: no buy, every position sold now
    pub live: AtomicBool, pub stop: AtomicBool,
    /// positions open; tries that could still fill or are not accounted for yet
    pub open: AtomicU64, pub pend: AtomicU64,
    /// a cap was reached (read at every try, no lock), which one
    pub cap: AtomicBool, pub budget: Mutex<Option<&'static str>>,
    /// messages the core thread could not hand over
    pub drop: AtomicU64,
    /// (pool, mint, tokens) held now: the core thread keeps forwarding their trades; what is left if this thread dies
    pub held: Mutex<Vec<(Pk, Pk, u64)>>,
    /// the thread's numbers (each second), for the status
    pub stat: Mutex<serde_json::Value>,
}
/// a pool as the live thread needs it. `fee_to`: the protocol fee recipient the pool's newest v1 trade named (zero: none seen)
#[derive(Clone, Debug, PartialEq)]
pub struct PoolId { pub pool: Pk, pub mint: Pk, pub coin_creator: Pk, pub base_prog: Pk, pub fee_to: Pk }
pub enum LIn {
    /// slot `slot` is ON for the pool, its state then; `new`: a window begins
    On { id: PoolId, slot: u64, st: PoolSt, cw: u64, new: bool },
    /// a trade on a pool with ON slots or a position
    St { pool: Pk, st: PoolSt, coin_creator: Pk, fee_to: Pk },
    Own(Box<PTx>),
    /// the stream has a gap: what is armed is not sent
    Gap,
    Set(Box<Keys>),
    Finish(crossbeam_channel::Sender<serde_json::Value>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { Buy, Sell(u32), Close }
#[derive(Clone, Debug)]
struct Tr { pool: Pk, cw: u64, kind: Kind, slot: u64, dl: u64, lane: u8, tip: u64, tips: u8, t: u64, asked: bool }
struct Pool1 {
    id: PoolId, keys: gd::PoolKeys, st: PoolSt, cw: u64, armed: VecDeque<u64>,
    /// the slot being sent, when it began, the next try's number in it
    cur: Option<(u64, u64, u64)>,
    /// tries signed for the pool so far (the CU price's last digits: no two tries are the same tx), the last slot one of them can land in
    m: u64, last_dl: u64,
    /// the buy's instructions without the numbers that change
    tpl: Vec<build::Ix>,
    /// our token account is still there after a sale (closed once no buy of ours can land; until then every try would fail): the slot of the last close sent
    left: Option<u64>, closes: u32,
    /// a try said the account exists and we hold nothing we know of: asked, no try until the answer; how often the answer was "empty"
    doubt: bool, doubts: u32,
}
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
struct Pos {
    n: u64, cw: u64, fill: (u64, u32), t: u64, tokens: u64, sol_in: u64, entry: f64, costs: u64, exit: Option<(&'static str, u64)>, tries: u32, last_sell: u64, wait: Option<u64>, acct: PsAcct,
}
#[derive(Clone, Debug, Default)]
pub struct LCnt {
    pub windows: u64, pub on_slots: u64, pub tries: u64, pub skips: BTreeMap<&'static str, u64>, pub res: BTreeMap<String, u64>, pub fills: u64, pub sells: u64, pub sold: u64, pub sell_fail: u64, pub wins: u64,
    pub fees_failed: u64, pub realized: i64, pub exits: BTreeMap<&'static str, u64>, pub unseen_fills: u64,
}
/// a token account's balance as an RPC answered: None = no answer
type Ans = Arc<Mutex<Vec<(Pk, Option<u64>)>>>;
/// what the lanes refused, told by the send tasks: "lane: why" -> count
type SendErrs = Arc<Mutex<BTreeMap<String, u64>>>;

/// how a signed tx leaves: the run's lanes, or a test's list
pub enum Wire { Paths(Arc<send::Paths>, tokio::runtime::Handle), Test(Arc<send::Paths>, Vec<(String, Vec<u8>)>) }

/// THE LIVE THREAD's state (its tests drive it without a thread)
pub struct Lv {
    pub k: Keys, user: Pk, key: Arc<SigningKey>, rpc: Arc<rpc::Rpc>, out: crossbeam_channel::Sender<Out>, pub sh: Arc<LSh>, pub wire: Wire, dry: bool,
    pools: FxHashMap<Pk, Pool1>, pub(super) pos: FxHashMap<Pk, Pos>, pend: FxHashMap<[u8; 64], Tr>, pub n: LCnt, bucket: send::TokenBucket, rc: gd::Recipients,
    clock: u64, t_clock: u64, li: u64, ans: Ans, pub asks: Vec<Pk>, us_try: Ring, late: Ring, errs: SendErrs,
}
impl Lv {
    #[allow(clippy::too_many_arguments)]
    pub fn new(k: Keys, user: Pk, key: Arc<SigningKey>, rpc: Arc<rpc::Rpc>, out: crossbeam_channel::Sender<Out>, sh: Arc<LSh>, wire: Wire, dry: bool) -> Lv {
        let bucket = send::TokenBucket::new(k.l.per_sec as f64, (k.l.per_sec / 4).max(1) as u32);
        Lv { k, user, key, rpc, out, sh, wire, dry, pools: FxHashMap::default(), pos: FxHashMap::default(), pend: FxHashMap::default(), n: LCnt::default(), bucket, rc: gd::Recipients::default(), clock: 0, t_clock: 0, li: 0,
            ans: Ans::default(), asks: Vec::new(), us_try: Ring::default(), late: Ring::default(), errs: SendErrs::default() }
    }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    fn paths(&self) -> &Arc<send::Paths> { match &self.wire { Wire::Paths(p, _) => p, Wire::Test(p, _) => p } }
    fn skip(&mut self, why: &'static str) { *self.n.skips.entry(why).or_default() += 1; }

    pub fn on_msg(&mut self, m: LIn, now: u64) {
        match m {
            LIn::On { id, slot, st, cw, new } => {
                if new { self.n.windows += 1; }
                self.n.on_slots += 1;
                let (user, rc, k) = (self.user, self.rc.clone(), &self.k);
                let fee_to = id.fee_to;
                let p = self.pools.entry(id.pool).or_insert_with(|| {
                    let keys = gd::PoolKeys::new(id.pool, id.mint, id.coin_creator, id.base_prog);
                    Pool1 { tpl: Vec::new(), keys, st, cw, armed: VecDeque::new(), cur: None, m: 0, last_dl: 0, id: id.clone(), left: None, closes: 0, doubt: false, doubts: 0 }
                });
                if p.id.coin_creator != id.coin_creator { p.keys = gd::PoolKeys::new(id.pool, id.mint, id.coin_creator, id.base_prog); p.id = id; p.tpl.clear(); }
                p.pays(&rc, fee_to);
                if p.tpl.is_empty() { p.tpl = gd::buy_tx_ixs(&p.keys, user, &p.rc(&rc), k.size, 1, k.l.cu_limit, 1, Some(guard_ix_enc(SLOT_GUARD.get().map_or(GuardEnc { disc: 0, op: 0, acct: false }, |g| g.0), 0))); }
                p.st = st; p.cw = cw;
                if !p.armed.contains(&slot) { p.armed.push_back(slot); }
                self.budgets(now);
            }
            LIn::St { pool, st, coin_creator, fee_to } => {
                if let Some(p) = self.pools.get_mut(&pool) {
                    p.st = st;
                    p.pays(&self.rc, fee_to);
                    if p.id.coin_creator != coin_creator { p.id.coin_creator = coin_creator; p.keys = gd::PoolKeys::new(p.id.pool, p.id.mint, coin_creator, p.id.base_prog); p.tpl.clear(); }
                }
                let stop = self.k.l.stop;
                if stop > 0.0 && self.pos.get(&pool).is_some_and(|q| q.exit.is_none() && q.entry > 0.0 && st.price() < (1.0 - stop) * q.entry) { self.exit(&pool, "stop", now); }
            }
            LIn::Own(x) => self.own(&x, now),
            LIn::Gap => for p in self.pools.values_mut() { p.armed.clear(); p.cur = None; },
            LIn::Set(k) => {
                if k.l.per_sec != self.k.l.per_sec { self.bucket = send::TokenBucket::new(k.l.per_sec as f64, (k.l.per_sec / 4).max(1) as u32); }
                if (k.size, k.l.cu_limit) != (self.k.size, self.k.l.cu_limit) { for p in self.pools.values_mut() { p.tpl.clear(); } }
                self.k = *k;
            }
            LIn::Finish(_) => {}
        }
        self.share();
    }
    fn share(&self) {
        let open = self.pos.len() as u64;
        if self.sh.open.swap(open, Ordering::SeqCst) != open || open > 0 { *self.sh.held.lock().unwrap_or_else(|e| e.into_inner()) = self.pos.iter().map(|(p, q)| (*p, self.pools.get(p).map_or([0; 32], |x| x.id.mint), q.tokens)).collect(); }
        // (an unseen copy of a sale holds nothing: its position does)
        self.sh.pend.store(self.pend.values().filter(|t| t.kind == Kind::Buy).count() as u64, Ordering::SeqCst);
    }

    /// the clock: tries due, exits due, sales to repeat, what was never seen, the RPC's answers
    pub fn step(&mut self, now: u64, clock: u64) {
        let new_slot = clock > self.clock;
        if new_slot { self.clock = clock; self.t_clock = now; }
        self.answers(now);
        let stop = self.sh.stop.load(Ordering::SeqCst);
        // the exits: the timer, the run's stop, the wall clock when the slot clock stands still
        let k = (self.k.exit, self.k.l.sell_lead);
        let due: Vec<(Pk, &'static str)> = self.pos.iter().filter(|(_, q)| q.exit.is_none()).filter_map(|(p, q)| {
            if stop { Some((*p, "run_end")) } else if self.clock + k.1 >= q.fill.0 + k.0 { Some((*p, "timer")) } else if now > q.t + (k.0 * 450 + 3_000) * 1_000_000 { Some((*p, "timer_wall")) } else { None }
        }).collect();
        for (p, why) in due { self.exit(&p, why, now); }
        // a sale that found every lane full leaves as soon as one has room
        let waits: Vec<Pk> = self.pos.iter().filter(|(_, q)| q.wait.is_some()).map(|(p, _)| *p).collect();
        for p in waits { self.sell(&p, now, false); }
        if new_slot {
            let again: Vec<(Pk, bool)> = self.pos.iter().filter(|(_, q)| q.exit.is_some() && self.clock > q.last_sell + if q.tries < QUICK_SELLS || stop { 2 } else { 50 }).map(|(p, q)| (*p, stop && q.tries >= QUICK_SELLS)).collect();
            for (p, give_up) in again { self.sell_failed(now); if give_up { self.unsold(&p, now); } else { self.sell(&p, now, true); } }
            let left: Vec<Pk> = self.pools.iter().filter(|(k, p)| p.left.is_some_and(|at| self.clock > at + 4) && p.closes < MAX_CLOSES && self.clock > p.last_dl && !self.pos.contains_key(*k)).map(|(k, _)| *k).collect();
            for p in left { self.close(&p, now); }
            self.unseen();
        }
        // the tries
        if stop { for p in self.pools.values_mut() { p.armed.clear(); p.cur = None; } }
        let on: Vec<Pk> = self.pools.iter().filter(|(_, p)| !p.armed.is_empty() || p.cur.is_some()).map(|(k, _)| *k).collect();
        for p in on { self.tries(&p, now); }
        if new_slot && self.clock % 512 == 0 { let c = self.clock; let pos = &self.pos; self.pools.retain(|k, p| pos.contains_key(k) || !p.armed.is_empty() || p.last_dl + 5_000 > c); }
        self.share();
    }

    /// the tries due for one pool: slot s is sent while the slot clock is in s
    fn tries(&mut self, pool: &Pk, now: u64) {
        let (clock, t0, kk, iv) = (self.clock, self.t_clock, self.k.k, self.k.l.slot_ms * 1_000_000 / self.k.k.max(1));
        let Some(p) = self.pools.get_mut(pool) else { return };
        while p.armed.front().is_some_and(|s| *s < clock) {
            let s = p.armed.pop_front().unwrap();
            // armed only after its slot was over: the decision came too late
            if !p.cur.is_some_and(|c| c.0 == s) { *self.n.skips.entry("late_decision").or_default() += 1; }
        }
        if p.cur.is_some_and(|c| c.0 != clock) { p.cur = None; }
        if p.cur.is_none() && p.armed.front() == Some(&clock) { p.cur = Some((clock, t0, 0)); }
        let Some((s, t0, mut i)) = p.cur else { return };
        // the tries whose turn is over by a whole step are left out, never sent in a burst
        while i + 1 < kk && now >= t0 + (i + 1) * iv { i += 1; *self.n.skips.entry("behind").or_default() += 1; }
        if i >= kk || now < t0 + i * iv { p.cur = Some((s, t0, i)); return; }
        p.cur = Some((s, t0, i + 1));
        let t = Instant::now();
        match self.send_buy(pool, s, i, now) { Ok(()) => { self.late.add((now.saturating_sub(t0 + i * iv)) as f32 / 1e6); self.us_try.add(t.elapsed().as_nanos() as f32 / 1e3); } Err(w) => self.skip(w) }
    }
    fn gate(&self, pool: &Pk) -> Option<&'static str> {
        if !self.sh.live.load(Ordering::SeqCst) { return Some("not_live"); }
        if self.sh.stop.load(Ordering::SeqCst) || DIP_NO_FIRE.load(Ordering::Relaxed) || fires_paused() { return Some("stopped"); }
        if self.sh.cap.load(Ordering::SeqCst) { return Some("budget"); }
        if self.pos.contains_key(pool) { return Some("holding"); }
        if let Some(p) = self.pools.get(pool) { if p.left.is_some() { return Some("account_open"); } if p.doubt { return Some("account_unknown"); } if p.doubts >= 3 { return Some("account_not_ours"); } }
        // other pools that hold or could fill now: each may take a whole size
        let mut o: FxHashSet<Pk> = self.pos.keys().copied().collect();
        o.extend(self.pend.values().filter(|t| t.kind == Kind::Buy && t.dl >= self.clock).map(|t| t.pool));
        o.remove(pool);
        if o.len() as u64 >= self.k.l.max_open { return Some("max_open"); }
        let bal = ACCT.bal.load(Ordering::SeqCst);
        let could = o.iter().filter(|p| !self.pos.contains_key(*p)).count() as u64;
        if bal > 0 && bal < self.k.size * (1 + could) + FREE + ACCT.reserved.load(Ordering::SeqCst) { return Some("balance"); }
        None
    }
    fn send_buy(&mut self, pool: &Pk, slot: u64, i: u64, now: u64) -> Result<(), &'static str> {
        if let Some(w) = self.gate(pool) { return Err(w); }
        if SLOT_GUARD.get().is_none() { return Err("no_slot_guard"); }
        let nl = self.k.l.lanes.len();
        if nl == 0 { return Err("no_lane"); }
        if !self.bucket.peek(now) { return Err("rate"); }
        // the lane in turn; one whose budget is wanted by others is passed over
        let mut pick = Err("no_lane");
        for d in 0..nl {
            let ix = ((self.li + d as u64) % nl as u64) as usize;
            let Some(path) = self.paths().index(&self.k.l.lanes[ix].lane).map(|j| self.paths().list[j].clone()) else { continue };
            if let Some((free, per)) = path.budget_room() { if free <= (per as f64 * self.k.l.reserve).floor() as usize { pick = Err("lane_reserve"); continue; } }
            if !path.fast_budget() { pick = Err("lane_rate"); continue; }
            pick = Ok((ix, path)); break;
        }
        let (ix, path) = pick?;
        self.bucket.try_take(now);
        self.li += 1;
        let lane = self.k.l.lanes[ix].clone();
        let (size, limit, dl, cul) = (self.k.size, self.k.limit, slot + self.k.l.dl, self.k.l.cu_limit);
        let (user, rc) = (self.user, self.rc.clone());
        let p = self.pools.get_mut(pool).ok_or("no_pool")?;
        let min_out = gd::min_out_at_cap(&p.st, size, 1.0 - limit).ok_or("no_quote")?;
        if p.tpl.is_empty() { p.tpl = gd::buy_tx_ixs(&p.keys, user, &p.rc(&rc), size, 1, cul, 1, Some(guard_ix_enc(SLOT_GUARD.get().unwrap().0, 0))); }
        p.m += 1;
        let price = lane.cu_price + p.m % 1_000;
        let mut ixs = p.tpl.clone();
        ixs[1] = build::cu_price_ix(price.max(1));
        ixs[2] = guard_ix_enc(SLOT_GUARD.get().unwrap().0, dl);
        ixs[7].data[16..24].copy_from_slice(&min_out.to_le_bytes());
        let (cw, mint, sp) = (p.cw, p.id.mint, p.st.price());
        let (sig, tip, tips, bytes) = self.sign_send(&ixs, &lane, path)?;
        let p = self.pools.get_mut(pool).unwrap();
        p.last_dl = p.last_dl.max(dl);
        self.n.tries += 1;
        self.pend.insert(sig, Tr { pool: *pool, cw, kind: Kind::Buy, slot, dl, lane: ix as u8, tip, tips, t: now, asked: false });
        self.rec(serde_json::json!({"ev": "pp1_try", "cw": cw, "mint": b58(&mint), "sig": bs58::encode(&sig).into_string(), "slot": slot, "i": i, "deadline": dl, "lane": lane.lane, "cu_price": price, "tip": tip, "min_out": min_out,
            "p_sign": sp, "bytes": bytes}), now);
        Ok(())
    }
    /// sign one tx for one lane and send it -> (signature, tip, tip transfers in front, bytes). The caller took the lane's slot (`fast_budget`)
    fn sign_send(&mut self, ixs: &[build::Ix], lane: &Lane, path: Arc<send::Path>) -> Result<([u8; 64], u64, u8, usize), &'static str> {
        let bh = (*BLOCKHASH_CACHE.lock().unwrap_or_else(|e| e.into_inner())).filter(|(_, t, _)| t.elapsed() < Duration::from_secs(20)).map(|x| x.0).ok_or("no_blockhash")?;
        let mut fan = vec![path.clone()];
        let ovr: Vec<(String, u64)> = lane.tip.map(|t| vec![(lane.lane.clone(), t)]).unwrap_or_default();
        let (raw, tips) = if lane.tip == Some(0) { (build::sign(&build::compile_v0(self.user, ixs, bh, &[], &[]).map_err(|_| "compile")?, &self.key), Vec::new()) }
            else { lat::build_tx_o(&self.key, self.user, ixs, &mut fan, bh, &ovr).map_err(|_| "compile")? };
        if raw.len() > 1232 { return Err("tx_size"); }
        let sig: [u8; 64] = raw.get(1..65).and_then(|s| s.try_into().ok()).ok_or("sign")?;
        let (tip, nt, n) = (tips.iter().map(|t| t.1).sum(), tips.len() as u8, raw.len());
        match &mut self.wire {
            Wire::Test(_, v) => v.push((lane.lane.clone(), raw)),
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
                Kind::Buy if at(2) => "deadline".into(),
                Kind::Buy if at(3) => "have_account".into(),
                _ => format!("failed{}", x.err.map(|e| format!(":{e}")).unwrap_or_default()),
            }
        };
        let paid = x.fee + if x.ok { tr.tip } else { 0 };
        let kind = match tr.kind { Kind::Buy => "buy", Kind::Sell(_) => "sell", Kind::Close => "close" };
        *self.n.res.entry(format!("{kind}:{}", res.split(':').next().unwrap_or(""))).or_default() += 1;
        if !x.ok { self.n.fees_failed += x.fee; }
        // (written at the end of this function, with the arm's result after this tx: the monitor's RUN P&L follows "run_net")
        let mut land = serde_json::json!({"ev": "pp1_land", "cw": tr.cw, "kind": kind, "sig": bs58::encode(&x.sig).into_string(), "res": res, "err": x.err, "err_ix": x.err_ix, "sent_slot": tr.slot, "deadline": tr.dl,
            "slot": x.slot, "idx": x.idx, "fee": x.fee, "tip": if x.ok { tr.tip } else { 0 }, "lane": tr.lane, "ms": (x.t as f64 - tr.t as f64) / 1e6});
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
        self.budgets(now);
        self.share();
    }
    /// fees outside a position go straight into the run's result
    fn lose(&mut self, v: i64) { self.n.realized += v; ACCT.realized.fetch_add(v, Ordering::SeqCst); }

    #[allow(clippy::too_many_arguments)]
    fn filled(&mut self, tr: &Tr, at: (u64, u32), tokens: u64, sol: u64, entry: f64, paid: u64, via: &'static str, now: u64) {
        let Some(p) = self.pools.get_mut(&tr.pool) else { return };
        p.armed.clear(); p.cur = None;
        let mint = p.id.mint;
        self.n.fills += 1;
        if let Some(q) = self.pos.get_mut(&tr.pool) {
            // cannot happen while our account exists; if it does, the tokens are sold with the rest
            q.tokens += tokens; q.sol_in += sol; q.costs += paid; q.acct.add(sol);
        } else {
            let q = Pos { n: self.n.fills, cw: tr.cw, fill: at, t: now, tokens, sol_in: sol, entry, costs: paid, exit: None, tries: 0, last_sell: 0, wait: None, acct: PsAcct::open(mint, sol, at.0) };
            self.pos.insert(tr.pool, q);
        }
        self.rec(serde_json::json!({"ev": "pp1_fill", "n": self.n.fills, "cw": tr.cw, "mint": b58(&mint), "pool": b58(&tr.pool), "slot": at.0, "idx": at.1, "sent_slot": tr.slot, "tokens": tokens, "sol_in": sol, "cost": paid, "price": entry, "via": via}), now);
        self.line(format!("  PP1 FILL #{} {} | {:.4} SOL slot {} idx {} (sent for slot {}) {via}", self.n.fills, b58(&mint), sol as f64 / 1e9, at.0, at.1, tr.slot));
        self.share();
    }

    fn exit(&mut self, pool: &Pk, why: &'static str, now: u64) {
        let clock = self.clock;
        let Some(q) = self.pos.get_mut(pool) else { return };
        if q.exit.is_some() { return; }
        q.exit = Some((why, clock));
        let (n, held) = (q.n, clock.saturating_sub(q.fill.0));
        *self.n.exits.entry(why).or_default() += 1;
        self.rec(serde_json::json!({"ev": "pp1_exit", "n": n, "why": why, "slot": clock, "held": held}), now);
        self.sell(pool, now, true);
    }
    /// one round of the sale: a copy on each sale lane that has room NOW. None has (another arm's tries fill them): nothing is sent, and it is due
    /// again at every step as the same try; three slots later it counts as a failed one. `round`: a new try
    fn sell(&mut self, pool: &Pk, now: u64, round: bool) {
        let (clock, k) = (self.clock, self.k.l.clone());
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
                self.rec(serde_json::json!({"ev": "pp1_exit", "what": "sell_waits", "why": "lane_rate", "n": id, "try": n, "slot": clock}), now);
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
            let r = path.and_then(|path| self.sign_send(&ixs, lane, path));
            match r {
                Ok((sig, tip, tips, _)) => {
                    self.n.sells += 1;
                    // dl 0 = this sale leaves the token account open
                    self.pend.insert(sig, Tr { pool: *pool, cw, kind: Kind::Sell(n), slot: clock, dl: if close { clock + 2 } else { 0 }, lane: ci as u8, tip, tips, t: now, asked: true });
                    sent.push(serde_json::json!({"lane": lane.lane, "sig": bs58::encode(&sig).into_string(), "tip": tip}));
                }
                Err(e) => sent.push(serde_json::json!({"lane": lane.lane, "not_sent": e})),
            }
        }
        self.rec(serde_json::json!({"ev": "pp1_exit", "what": "sell", "n": id, "try": n, "tokens": tokens, "est": est, "floor": floor, "close": close, "slot": clock, "waited_ms": waited, "sends": sent}), now);
        // the second try means that none of the first was seen to land: ask what the account holds (a landed sale must not be missed)
        if n >= 2 { self.ask(pool); }
    }
    /// our empty token account goes (its rent comes back), once no buy of ours can land any more
    fn close(&mut self, pool: &Pk, now: u64) {
        let clock = self.clock;
        // no room on the lane now: this slot's turn is left out, not one of the few tries
        let lane0 = self.k.l.sell_lanes().first().and_then(|l| self.paths().index(&l.lane)).map(|j| self.paths().list[j].clone());
        if lane0.is_some_and(|p| !p.fast_budget()) { *self.n.skips.entry("close_waits").or_default() += 1; return; }
        let Some(p) = self.pools.get_mut(pool) else { return };
        p.left = Some(clock); p.closes += 1;
        let (cw, mint, ata, prog) = (p.cw, p.id.mint, arbx::pda::ata(&self.user, &p.id.mint, &p.id.base_prog), p.id.base_prog);
        let Some(lane) = self.k.l.sell_lanes().first().cloned() else { return };
        let Some(path) = self.paths().index(&lane.lane).map(|j| self.paths().list[j].clone()) else { return };
        let ixs = vec![build::cu_limit_ix(20_000), build::cu_price_ix((lane.cu_price + clock % 1_000).max(1)), build::close_account_ix(ata, self.user, self.user, prog)];
        let r = self.sign_send(&ixs, &lane, path);
        if let Ok((sig, tip, tips, _)) = r { self.pend.insert(sig, Tr { pool: *pool, cw, kind: Kind::Close, slot: clock, dl: clock, lane: 0, tip, tips, t: now, asked: true }); }
        self.rec(serde_json::json!({"ev": "pp1_exit", "what": "close", "mint": b58(&mint), "slot": clock, "sig": r.as_ref().ok().map(|x| bs58::encode(&x.0).into_string()), "not_sent": r.err()}), now);
    }
    /// the run ends and no sale landed: the position is called out and given up (the run must be able to end); the tokens are still ours
    fn unsold(&mut self, pool: &Pk, now: u64) {
        let Some(mut q) = self.pos.remove(pool) else { return };
        let mint = self.pools.get(pool).map_or([0; 32], |p| p.id.mint);
        q.acct.sold(self.clock);
        let net = -(q.sol_in as i64) - q.costs as i64;
        self.lose(net);
        self.rec(serde_json::json!({"ev": "pp1_position", "n": q.n, "cw": q.cw, "mint": b58(&mint), "pool": b58(pool), "fill_slot": q.fill.0, "exit": "UNSOLD", "tokens": q.tokens, "sol_in": q.sol_in, "sol_out": 0, "costs": q.costs, "net": net,
            "sell_tries": q.tries, "run_net": self.n.realized}), now);
        self.line(format!("  PP1 POSITION #{} UNSOLD after {} tries: SELL BY HAND: mint {} pool {} tokens {}", q.n, q.tries, b58(&mint), b58(pool), q.tokens));
        if !self.dry { tg::raise(arbx::alerts::Level::Critical, "dip_pp1_unsold", &b58(&mint), "🛑", "Pool arm: a position could not be sold", arbx::alerts::format::Body::new().txt(&format!("sell by hand: mint {} pool {} tokens {}", b58(&mint), b58(pool), q.tokens)), false); }
    }
    fn sell_failed(&mut self, now: u64) { self.n.sell_fail += 1; self.budgets(now); }

    /// the sale landed (`out`: SOL out; None = the account is empty but no sale was seen: valued at the pool's price now)
    fn sold(&mut self, pool: &Pk, at: (u64, u32), out: Option<u64>, now: u64) {
        let Some(mut q) = self.pos.remove(pool) else { return };
        let (mint, est) = self.pools.get(pool).map_or(([0; 32], 0), |p| (p.id.mint, p.st.sell_out(q.tokens).unwrap_or(0)));
        let o = out.unwrap_or(est);
        let net = o as i64 - q.sol_in as i64 - q.costs as i64;
        q.acct.sold(at.0);
        self.lose(net);
        self.n.sold += 1;
        if net > 0 { self.n.wins += 1; }
        let ex = q.exit;
        self.rec(serde_json::json!({"ev": "pp1_position", "n": q.n, "cw": q.cw, "mint": b58(&mint), "pool": b58(pool), "fill_slot": q.fill.0, "fill_idx": q.fill.1, "sold_slot": at.0, "sold_idx": at.1, "held": at.0.saturating_sub(q.fill.0),
            "exit": ex.map(|e| e.0), "sol_in": q.sol_in, "sol_out": o, "out_estimated": out.is_none(), "costs": q.costs, "net": net, "sell_tries": q.tries, "run_net": self.n.realized, "fees_failed": self.n.fees_failed}), now);
        self.line(format!("  PP1 POSITION #{} {} {}: net {:+.6} SOL (in {:.4}, out {:.4}{}, fees {:.6}) | pool arm {:+.6} SOL", q.n, b58(&mint), ex.map_or("?", |e| e.0), net as f64 / 1e9, q.sol_in as f64 / 1e9, o as f64 / 1e9,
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
                        self.rec(serde_json::json!({"ev": "pp1_exit", "what": "not_ours", "mint": b58(&mint), "pool": b58(&pool), "tokens": n, "other_arm": other}), now);
                        self.line(format!("  PP1: the wallet holds {n} of mint {} and no try of the pool arm explains it{}: left alone, no more tries on that pool", b58(&mint), if other { " (another arm's position)" } else { "" }));
                        continue
                    };
                    self.pend.retain(|_, t| !(t.pool == pool && t.asked && t.kind == Kind::Buy));
                    self.n.unseen_fills += 1;
                    if let Some(p) = self.pools.get_mut(&pool) { p.doubts = 0; }
                    let (size, price) = (self.k.size, self.pools.get(&pool).map_or(0.0, |p| p.st.price()));
                    self.filled(&tr, (tr.dl, 0), n, size, price, 5_000, "rpc", now);
                    self.exit(&pool, "unseen_fill", now);
                }
                (None, _) => { *self.n.skips.entry("rpc_no_answer").or_default() += 1; }
                (Some(_), None) => {}
            }
            self.budgets(now);
        }
    }

    fn budgets(&mut self, now: u64) {
        let (n, k) = (&self.n, &self.k.l);
        if !self.sh.live.load(Ordering::SeqCst) { return; }
        let why = if n.fills >= k.max_fills { "max_fills" } else if n.fees_failed >= k.fee_cap { "fee_cap" } else if n.realized <= -(k.loss_cap as i64) { "loss_cap" } else if n.windows > k.max_windows { "max_windows" }
            else if n.sell_fail >= k.sell_fail_max { "sell_fail" } else { return };
        { let mut b = self.sh.budget.lock().unwrap_or_else(|e| e.into_inner()); if b.is_some() { return; } *b = Some(why); }
        self.sh.cap.store(true, Ordering::SeqCst);
        self.sh.live.store(false, Ordering::SeqCst);
        for p in self.pools.values_mut() { p.armed.clear(); p.cur = None; }
        let n = &self.n;
        self.rec(serde_json::json!({"ev": "pp1_budget", "why": why, "fills": n.fills, "fees_failed": n.fees_failed, "realized": n.realized, "windows": n.windows, "sell_fail": n.sell_fail, "open": self.pos.len()}), now);
        self.line(format!("  PP1 CAP REACHED ({why}): the pool arm goes back to LOG and stays there (write \"pp1\": \"log\", then \"live\") | fills {} net {:+.6} SOL, failed tries {:.6} SOL, windows {}, failed sales {} | {} open position(s) still sold",
            n.fills, n.realized as f64 / 1e9, n.fees_failed as f64 / 1e9, n.windows, n.sell_fail, self.pos.len()));
        if !self.dry { tg::raise(arbx::alerts::Level::Info, "dip_pp1_budget", why, "🧪", &format!("Pool arm: cap reached ({why}), back to log"), arbx::alerts::format::Body::new().kv("net", format!("{:+.4} SOL", n.realized as f64 / 1e9)), false); }
    }

    pub fn json(&self) -> serde_json::Value {
        let (n, pc) = (&self.n, |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) });
        serde_json::json!({"windows": n.windows, "on_slots": n.on_slots, "tries": n.tries, "skips": n.skips, "res": n.res, "fills": n.fills, "wins": n.wins, "sold": n.sold, "open": self.pos.len(), "pending": self.pend.len(), "sells": n.sells, "send_err": *self.errs.lock().unwrap_or_else(|e| e.into_inner()),
            "sell_fail": n.sell_fail, "exits": n.exits, "unseen_fills": n.unseen_fills, "fees_failed": n.fees_failed, "realized": n.realized, "budget": *self.sh.budget.lock().unwrap_or_else(|e| e.into_inner()),
            "try_us": pc(&self.us_try), "try_late_ms": pc(&self.late), "msg_drop": self.sh.drop.load(Ordering::Relaxed)})
    }
}
/// nothing open and nothing that could still fill
pub fn idle(sh: &LSh) -> bool { sh.open.load(Ordering::SeqCst) == 0 && sh.pend.load(Ordering::SeqCst) == 0 }

/// the live part of the status line (empty: never live)
pub fn line(j: &serde_json::Value) -> String {
    if !j.is_object() { return String::new(); }
    let u = |k: &str| j[k].as_u64().unwrap_or(0);
    format!(" | LIVE: {} tries, {} fills ({} open), net {:+.4} SOL, failed tries {:.4} SOL{}", u("tries"), u("fills"), u("open"), j["realized"].as_i64().unwrap_or(0) as f64 / 1e9, u("fees_failed") as f64 / 1e9,
        j["budget"].as_str().map(|b| format!(", CAP {b}")).unwrap_or_default())
}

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

#[cfg(test)]
#[path = "dip95_live_tests.rs"]
pub mod dip95_live_tests;
#[cfg(test)]
#[path = "dip98_p32_svm_tests.rs"]
mod dip98_p32_svm_tests;
