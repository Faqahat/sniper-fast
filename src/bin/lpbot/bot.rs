// THE LIVE SIDE as a state machine without I/O: feed messages and time in, signed transactions out. The driver (live.rs) sends them through the
// engine's senders; the simulator test (program/lpbot-svm) runs them against the real program. Nothing here opens a pool, launches a coin or
// trades back and forth: a coin is bought once (in the deposit's own transaction) and sold once (after the withdrawal).
use crate::eyes::{Core, Kind, Last, Now};
use crate::ev::E;
use crate::facts::REPLACED;
use crate::feed::Msg;
use crate::guard::{self, Guard};
use crate::ix::{self, Mine, Pool};
use crate::plan::{self, Entry, Pay, St};
use crate::record::{level, Rep, Story};
use arbx::build;
use arbx::tx::{b58, Pk};
use ed25519_dalek::SigningKey;
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

/// one slot in December 2026
pub const SLOT_NS: u64 = 216_000_000;
/// HOW LONG AN EXIT MAY WAIT FOR ITS PROOF. The stream shows a transaction as soon as one block has it, and the chain can still drop that block. The
/// proof is the node's word "confirmed"; measured on the public node (60 times) it comes 0 to 2 slots after the block, and we ask every
/// 0.4 s. After 3 seconds (14 slots, far under the 40 of the test) without it the exit goes out again. A false alarm costs the fees of the copies
/// that find nothing left to take out (about 0.002 SOL); waiting longer could cost the deposit
pub const PROOF_NS: u64 = 3_000_000_000;
/// AN EXIT THAT PUMPSWAP KEEPS REFUSING (`pace`). The first three minutes it is tried as fast as ever, 225 times: everything that this program can cure
/// itself (the buy-back wallets, a node that is wrong) is cured by then. What is left is a switch or a new version on PumpSwap's side, and no number of
/// tries turns that: then a try every 5 seconds, after 10 minutes every 20, after an hour every minute, shared by all deposits that are stuck (they take turns). When
/// something changes (`wake`: another error, a version or a switch of PumpSwap, the first exit of ANYBODY after five minutes without one) it is as
/// fast as at the start again for 15 seconds, ten times at most
const FAST_NS: u64 = 180_000_000_000;
const WAKE_NS: u64 = 15_000_000_000;
const WAKES: u32 = 10;
/// so long without anybody's withdrawal (or sale) in all of PumpSwap, then one: they are switched on again
const STILL_NS: u64 = 300_000_000_000;
/// WHAT REFUSED TRIES MAY NOT EAT: a withdrawal needs up to 0.0042 SOL of rent for the accounts it opens, four of them 0.017. Under this only one
/// try every ten minutes, all deposits together (0.004 SOL a day), or when something changes
pub const RESERVE: u64 = 20_000_000;
/// the wallet may hold this much less than the book says (rent and fees nobody could read); more is money the book does not know of
pub const GAP: i64 = 30_000_000;

#[derive(Clone, Debug)]
pub struct Lane { pub name: String, pub tips: Vec<Pk>, pub tip: u64 }
/// the owner's limits. All amounts in lamports
#[derive(Clone, Debug)]
pub struct Lim {
    /// one deposit; all open deposits together; how many at once; the run stops after losing this much; SOL that must stay in the wallet
    pub a: u64, pub total: u64, pub max_open: usize, pub loss_cap: u64, pub keep: u64,
    pub slip_bps: u64, pub slack_bps: u64, pub tries_in: u32,
    /// micro-lamports per CU: first try of an entry or a calm exit, first try of an urgent exit, and the most a retry may reach
    pub cu_price: u64, pub cu_urgent: u64, pub cu_price_max: u64,
    /// leave when the pool's price is this far from the normal pool's; when this share of the normal pool's SOL goes in one slot; after this many
    /// slots without a trade; when the feed says nothing for this long; when the newest blockhash is older than this
    /// `fall`: leave at once when the coin is this far under its high since our entry
    pub px_gap: f64, pub dump: f64, pub fall: f64, pub quiet: u64, pub silent_ns: u64, pub bh_max_ns: u64,
    pub retry_ns: u64,
    /// THE TEST: how many deposits in all (counted over restarts); STOP FOR GOOD when an exit lands more slots than this after the operator's
    /// withdrawal, or when one deposit ends more than this share down
    pub max_deposits: u32, pub max_exit_slots: u64, pub max_drop: f64,
    /// leave when the node is this many slots ahead of the stream for `silent_ns`
    pub behind: u64,
    /// senders (by name) that only carry urgent exits: their tip is not worth it for an entry
    pub exit_only: Vec<String>,
}
impl Default for Lim {
    fn default() -> Lim { Lim { a: 100_000_000, total: 100_000_000, max_open: 1, loss_cap: 50_000_000, keep: 20_000_000, slip_bps: 100, slack_bps: 100, tries_in: 3, cu_price: 100_000, cu_urgent: 500_000, cu_price_max: 2_000_000,
        px_gap: 0.05, dump: 0.10, fall: 0.05, quiet: 2777, silent_ns: 3_000_000_000, bh_max_ns: 12_000_000_000, retry_ns: 400_000_000,
        max_deposits: u32::MAX, max_exit_slots: u64::MAX, max_drop: f64::INFINITY, behind: 40, exit_only: Vec::new() } }
}
/// fewer provider tokens than this are somebody's gift, not a deposit (0.02 SOL is about ten million)
pub const DUST: u64 = 10_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase { Entering, Open, Leaving, Selling, Done }
impl Phase { pub fn s(self) -> &'static str { match self { Phase::Entering => "entering", Phase::Open => "open", Phase::Leaving => "leaving", Phase::Selling => "selling", Phase::Done => "done" } } }

#[derive(Clone, Debug)]
pub struct Pos {
    pub coin: Pk, pub side: Pool, pub norm: Pool, pub me: Mine, pub phase: Phase, pub lp: u64, pub coins: u64,
    /// lamports in and out of the wallet by this deposit so far (rent of accounts that are closed again is not in it)
    pub flow: i64, pub bb_side: usize, pub bb_make: bool, pub plan: Option<Entry>, pub price0: f64, pub tries: u32, pub next_ns: u64, pub until_ns: u64, pub why: String, pub urgent: bool, pub cause_ns: u64, pub sent_ns: u64, pub opened: u64, pub last_trade: u64,
    /// tries to close the emptied token accounts (their rent)
    pub swept: u32, pub opened_ok: bool, pub guard: Guard,
    ready: Vec<Out>, ready_key: (u64, u64, u64, [u8; 32]), ready_ns: u64,
    /// what the record will say; `settle`: 0 not asked yet, 1 the driver reads the wallet's transactions, 2 done
    pub story: Story, pub settle: u8, pre_his: Option<(f64, f64)>,
    /// waves of this phase whose copy without any limit reached the chain and FAILED there: the program refuses us (withdrawals switched off)
    pub refused: u32, refused_wave: u32,
    /// refused since, awake until, how often something has changed, the error of the last refusal
    stuck_ns: u64, wake_ns: u64, wakes: u32, err: Option<u32>,
    /// exits and sales the stream has shown and the chain has not confirmed yet; those that were taken back because the proof did not come (the node
    /// may still say later that they stand)
    pub proofs: Vec<Proof>, pub undone: Vec<Msg>,
    /// withdrawals without a word of their own, believed because coins that only a withdrawal can have brought were sold; and what each of them changed.
    /// The sale does not say WHICH of the copies it was: when another one is told, or the wallet shows more coins, this one was not it
    claims: Vec<(Proof, (i64, i64, i64))>,
    /// the slot of the wallet's own word that `lp` and `coins` come from: what a transaction up to there did is in them already
    look: u64,
}
/// one of our exits in a block that the chain may still drop, and the deposit as it was before it
#[derive(Clone, Debug)]
pub struct Proof { pub sig: [u8; 64], pub slot: u64, pub at: u64, msg: Msg, before: (u64, u64, i64, Story) }
impl Pos {
    /// AN EXIT STANDS that changed the deposit from `a` to `b`. The `k` exits before it still wait for their own word: should one of them have to be
    /// taken back, the deposit is as it was before that one, but with this change. Only a withdrawal without which this exit could not have been (it
    /// sold coins that came out there) stands with it
    fn stands(&mut self, k: usize, a: (u64, u64, i64), b: (u64, u64, i64)) {
        let by = |a: (u64, u64, i64), b: (u64, u64, i64)| (b.0 as i64 - a.0 as i64, b.1 as i64 - a.1 as i64, b.2 - a.2);
        let (mut d, mut to) = (by(a, b), a);
        for j in (0..k).rev() {
            let x = &mut self.proofs[j].before;
            let from = (x.0, x.1, x.2);
            if from.0 > 0 && from.1 as i64 + d.1 < 0 { let e = by(from, to); d = (d.0 + e.0, d.1 + e.1, d.2 + e.2); let f = self.proofs.remove(j); self.claims.push((f, e)); }
            else { (x.0, x.1, x.2) = ((from.0 as i64 + d.0).max(0) as u64, (from.1 as i64 + d.1).max(0) as u64, from.2 + d.2); }
            to = from;
        }
    }
}
/// a node's newest blockhash: its slot, and when this program saw it first
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hash { pub h: [u8; 32], pub slot: u64, pub first: u64 }
/// one signed transaction for one lane
#[derive(Clone, Debug, PartialEq)]
pub struct Out { pub tag: &'static str, pub pool: Pk, pub lane: usize, pub raw: Vec<u8>, pub sig: [u8; 64] }
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Send(Out),
    /// read the accounts of a new side pool and its coin now, minutes before any money goes in
    Facts { pool: Pk, coin: Pk },
}
/// what the accounts say (live.rs reads them): None = nothing speaks against it
#[derive(Clone, Debug, Default)]
pub struct Facts { pub no: Vec<String>, /** the buy-back wallets in PumpSwap's configuration */ pub bb: Option<[Pk; 8]>, pub bb_side: Option<usize>, pub bb_norm: Option<usize>, /** the two pools as the chain has them */ pub side: Option<St>, pub norm: Option<Last> }
/// a transaction of ours on its way
#[derive(Clone, Debug)]
pub struct Way { pub pool: Pk, pub tag: &'static str, pub lane: usize, pub wave: u32, pub tip: u64, pub at: u64, pub seen: bool, pub good: bool, pub told: bool }
/// what the wallet's own transactions of one deposit say (live.rs reads them)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settled { pub pool: Pk, pub change: i64, pub landed: u32, pub failed: u32, pub fees: u64, pub in_slot: u64, pub out_slot: u64, pub sold_slot: u64 }

pub struct Bot {
    key: SigningKey, pub me: Pk, pub lim: Lim, pub lanes: Vec<Lane>, pub core: Core, pub pos: Vec<Pos>, pub facts: FxHashMap<Pk, Facts>, pub acts: Vec<Act>, pub log: Vec<Value>, pub dirty: bool,
    /// what the programs' deploy slots say (None: not read yet): it stops new deposits, and a program that was replaced ends the open ones too
    pub programs: Option<Vec<String>>, facts_at: FxHashMap<Pk, u64>,
    pub bh: ([u8; 32], u64), pub last_msg: u64, pub balance: Option<u64>, pub balance0: Option<u64>, pub realized: i64, pub stop: Option<String>, pub asked: rustc_hash::FxHashSet<(Pk, bool)>, pub last_own: u64, doubt: Vec<(Pk, u64, u64)>,
    way: FxHashMap<[u8; 64], Way>, turn: usize,
    /// THE TEST over all its starts: deposits begun, the reason it was stopped for good, deposits whose wallet result is still missing, the
    /// records that are ready to be written, the driver must write the ledger BEFORE it sends an entry
    pub used: u32, pub begun: u32, pub trip: Option<String>, pub unsettled: Vec<Story>, pub records: Vec<Value>, pub ledger_first: bool,
    /// the node's newest slot and since when the stream has been behind it
    pub node: (u64, u64), behind_since: u64,
    /// every node's newest blockhash; the newest slot anybody has shown and when; the buy-back wallets of the day and when they were asked for last
    pub hashes: Vec<Hash>, tip: (u64, u64), pub bb: [Pk; 8], bb_at: u64,
    /// when anybody's last withdrawal and last sale went through; deposits that never landed as far as the nodes' histories go, until the wallet itself
    /// has shown it (pool, slot of the last look, looks); the balance that was seen once with nothing of ours moving, and its slot; the slot at which
    /// the book was last compared with the wallet
    went: [u64; 2], back: Vec<(Pk, u64, u8)>, calm: Option<(u64, u64)>, agreed: u64,
    /// time never runs backwards in here: (the last moment, what is added to the caller's clock)
    clk: (u64, u64),
    /// tests only: `tick` panics
    #[cfg(test)]
    pub boom: bool,
}

/// how much of the expected SOL (at the price when it was signed) the sale must bring at least, by wave; 0 = one lamport.
/// CALM: nobody is running, a sale that fails is only sent again. FAST (the pre-signed exit too): the first wave takes a price up to 75 % lower
/// than when it was signed, every later one takes any price. The limit protects little here: to push a pool of 2,000 SOL down by a quarter and
/// back costs a sandwicher more in fees than our half of the deposit is worth, while an exit that fails on its own limit costs the deposit
const FLOOR_CALM: [f64; 4] = [0.95, 0.85, 0.50, 0.0];
pub const FLOOR_FAST: [f64; 2] = [0.25, 0.0];
/// the withdrawal may bring this share fewer coins than when it was signed and the joint exit still works; the few coins above it are sold
/// afterwards. Measured in 14 pools of deposits: the coins of a share never shrank by more than 1.8 % within 3 slots
const COIN_MARGIN: f64 = 0.02;
/// after this many refused waves only single cheap tries go out: a full wave that fails on the chain costs up to 0.004 SOL, and a wallet that ran
/// dry could not pay for the other exits any more
pub const REFUSED: u32 = 2;

/// does this transaction take a deposit of ours out of its pool?
fn takes_out(m: &Msg, me: &Pk) -> bool { m.tx.evs.iter().any(|e| matches!(e, E::Lp(l) if l.user == *me && !l.deposit)) }

impl Bot {
    pub fn new(key: SigningKey, lim: Lim, lanes: Vec<Lane>, core: Core) -> Bot {
        let me = *key.verifying_key().as_bytes();
        Bot { key, me, lim, lanes, core, pos: Vec::new(), facts: FxHashMap::default(), acts: Vec::new(), log: Vec::new(), dirty: false, programs: None, facts_at: FxHashMap::default(), bh: ([0; 32], 0), last_msg: 0, balance: None, balance0: None, realized: 0, stop: None, asked: Default::default(), last_own: 0, doubt: Vec::new(), way: FxHashMap::default(), turn: 0, used: 0, begun: 0, trip: None, unsettled: Vec::new(), records: Vec::new(), ledger_first: false, node: (0, 0), behind_since: 0,
            hashes: Vec::new(), tip: (0, 0), bb: ix::buybacks(), bb_at: 0, went: [0; 2], back: Vec::new(), calm: None, agreed: 0, clk: (0, 0), #[cfg(test)] boom: false }
    }
    /// nothing open and the emptied accounts closed (or given up)
    pub fn idle(&self) -> bool { self.open_count() == 0 && !self.pos.iter().any(|p| p.opened_ok && p.sent_ns > 0 && p.swept == 0) }
    pub fn open_count(&self) -> usize { self.pos.iter().filter(|p| p.phase != Phase::Done).count() }
    fn say(&mut self, v: Value) { self.log.push(v); }
    /// a caller whose clock was set back must not make every wait longer by that much
    fn clock(&mut self, now: u64) -> u64 { let t = now + self.clk.1; if t < self.clk.0 { self.clk.1 = self.clk.0 - now; } self.clk.0 = now + self.clk.1; self.clk.0 }
    /// THE NEWEST BLOCKHASH OF ONE NODE. What counts is its slot against the newest slot anybody has shown us, not when we asked: a node that hangs
    /// answers at once, with a blockhash that is dead
    pub fn hash(&mut self, node: usize, h: [u8; 32], slot: u64, now: u64) {
        let now = self.clock(now);
        while self.hashes.len() <= node { self.hashes.push(Hash::default()); }
        let x = &mut self.hashes[node];
        if h != x.h && slot >= x.slot { *x = Hash { h, slot, first: now }; }
        let top = self.hashes.iter().map(|x| x.slot).max().unwrap_or(0);
        self.node_at(top, now);
        self.freshest(now);
    }
    /// how many slots behind the chain a blockhash is; when nobody shows new slots any more, time goes on all the same
    fn hash_age(&self, x: &Hash, now: u64) -> u64 { (self.tip.0 + now.saturating_sub(self.tip.1) / SLOT_NS).saturating_sub(x.slot).max(now.saturating_sub(x.first) / SLOT_NS) }
    /// the blockhash to sign with: the youngest one, and its true age
    fn freshest(&mut self, now: u64) {
        let t = self.core.top.max(self.node.0);
        if t > self.tip.0 { self.tip = (t, now); }
        let Some(b) = self.hashes.iter().filter(|x| x.slot > 0).max_by_key(|x| x.slot).copied() else { return };
        self.bh = (b.h, now.saturating_sub(self.hash_age(&b, now) * SLOT_NS));
    }
    /// another node's blockhash that still lives: every second round of an exit is signed with it. A node can be wrong in a way its slots do not show
    /// (blockhashes of a block no leader knows, a slot far ahead of the chain), and then the other one's must get us out. It lives when it is new to
    /// us and not far behind the stream; the first node's own slot is not asked about it
    fn second(&self, now: u64) -> Option<[u8; 32]> { self.hashes.iter().filter(|x| x.slot + 100 > self.core.top.max(100) && x.h != self.bh.0 && now.saturating_sub(x.first) < 100 * SLOT_NS).max_by_key(|x| x.slot).map(|x| x.h) }
    /// `f` with that one, when there is one and `odd`
    fn with_second<T>(&mut self, odd: bool, now: u64, f: impl FnOnce(&Self) -> T) -> T { let keep = self.bh.0; if let Some(h) = self.second(now).filter(|_| odd) { self.bh.0 = h; } let r = f(self); self.bh.0 = keep; r }
    /// PumpSwap's buy-back wallets as its configuration has them now. Other ones: every open deposit's accounts are read again for them
    pub fn set_bb(&mut self, bb: [Pk; 8]) {
        if bb == self.bb { return; }
        self.bb = bb;
        for f in self.facts.values_mut() { (f.bb_side, f.bb_norm) = (None, None); }
        for p in self.pos.iter_mut() { if p.phase != Phase::Done { self.acts.push(Act::Facts { pool: p.side.pool, coin: p.coin }); } p.ready.clear(); p.ready_key = Default::default(); }
        self.say(json!({"ev": "PumpSwap's buy-back wallets were changed: the new ones are used", "wallets": bb.iter().map(b58).collect::<Vec<_>>()}));
        self.wake("other buy-back wallets", None);
    }
    /// what the programs' deploy slots and PumpSwap's switches say now
    pub fn set_programs(&mut self, v: Vec<String>) {
        if self.programs.as_ref() == Some(&v) { return; }
        self.say(json!({"ev": "programs", "no": v}));
        if self.programs.replace(v).is_some() { self.wake("PumpSwap's version or switches", None); }
    }
    /// SOMETHING HAS CHANGED for exits that are refused (`kind` 0: withdrawals, 1: sales, None: both): they are tried at full pace again
    fn wake(&mut self, why: &str, kind: Option<usize>) {
        // (under the reserve two tries at a time and no more: ten times that for four deposits is 0.002 SOL)
        let (now, long) = (self.clk.0, if self.balance.is_some_and(|b| b < RESERVE) { 500_000_000 } else { WAKE_NS });
        for i in 0..self.pos.len() {
            let slow = self.pace(i, now) > self.lim.retry_ns * 2;
            let p = &mut self.pos[i];
            if !slow || p.phase == Phase::Done || p.refused < REFUSED || p.wakes >= WAKES || kind.is_some_and(|k| k != usize::from(p.lp == 0)) { continue; }
            (p.wakes, p.wake_ns, p.next_ns) = (p.wakes + 1, now + long, now);
            let v = json!({"ev": "something has changed: the refused exit is tried at full pace again", "pool": b58(&p.side.pool), "why": why});
            self.say(v);
        }
    }
    /// deposits that are stuck take turns: after a slow try of one, the next one's is a step later. So one of them finds out early for all
    fn turns(&mut self, i: usize, now: u64, step: u64) {
        if self.pos[i].refused < REFUSED || step <= self.lim.retry_ns * 2 { return; }
        let v: Vec<usize> = (0..self.pos.len()).filter(|j| self.pos[*j].phase != Phase::Done && self.pos[*j].refused >= REFUSED).collect();
        for &j in &v { if j != i && self.pace(j, now) > self.lim.retry_ns * 2 { let p = &mut self.pos[j]; p.next_ns = p.next_ns.max(now + step / v.len() as u64); } }
    }
    /// how long after a refused try the next one goes out
    fn pace(&self, i: usize, now: u64) -> u64 {
        let (p, fast) = (&self.pos[i], self.lim.retry_ns * 2);
        let poor = self.balance.is_some_and(|b| b < RESERVE);
        if now < p.wake_ns || (now < p.stuck_ns + FAST_NS && !poor) { return fast; }
        let n = self.pos.iter().filter(|p| p.phase != Phase::Done && p.refused >= REFUSED).count().max(1) as u64;
        n * if poor { 600_000_000_000 } else { match now.saturating_sub(p.stuck_ns) / 60_000_000_000 { 0..=9 => 5_000_000_000, 10..=59 => 20_000_000_000, _ => 60_000_000_000 } }
    }
    /// the accounts of a pool as just read
    pub fn took(&mut self, pool: Pk, mut f: Facts, now: u64) {
        if let Some(b) = f.bb.filter(|b| *b != self.bb) {
            self.set_bb(b);
            // read with the old list: once more with the new one
            if let Some(coin) = self.core.op(&pool).map(|o| o.coin).filter(|_| !self.acts.iter().any(|a| matches!(a, Act::Facts { pool: q, .. } if *q == pool))) { self.acts.push(Act::Facts { pool, coin }); }
        }
        // a node that hangs behind must not say yes to an entry
        if let Some(n) = f.norm.filter(|n| n.slot > 0 && n.slot + 60 < self.top()) { let w = json!({"ev": "accounts from a node that is behind: not used", "pool": b58(&pool), "slot": n.slot}); self.say(w); return; }
        let seen = self.facts.get(&pool).and_then(|f| f.bb_side);
        if seen.is_some() { f.bb_side = seen; }
        self.say(json!({"ev": "accounts read", "pool": b58(&pool), "no": f.no}));
        if let (Some(n), Some(coin)) = (f.norm.filter(|n| n.slot > 0), self.core.op(&pool).map(|o| o.coin)) { self.core.set_normal(&coin, n); }
        self.facts.insert(pool, f);
        self.facts_at.insert(pool, now);
    }

    /// the side pool now, as the maths wants it
    fn st(&self, pool: &Pk) -> Option<St> {
        self.core.op(pool)?;
        let (l, sup) = (self.core.now_of(pool)?, self.core.sup_now(pool)?);
        Some(St { base: l.base, quote: l.quote, virt: l.virt, lp: if l.lp == 0 { 25 } else { l.lp }, proto: if l.lp == 0 { 5 } else { l.proto }, cr: l.cr, sup })
    }
    fn pay(&self, lane: usize, cu: u32, wave: u32, urgent: bool) -> Pay {
        let l = &self.lanes[lane];
        let up = [1u64, 3, 6, 10][wave.min(3) as usize];
        let tip = (!l.tips.is_empty() && l.tip > 0).then(|| (l.tips[(self.turn + lane) % l.tips.len()], l.tip * [1, 2, 3, 4][wave.min(3) as usize]));
        Pay { cu_limit: cu, cu_price: (if urgent { self.lim.cu_urgent.max(self.lim.cu_price) } else { self.lim.cu_price } * up).min(self.lim.cu_price_max.max(self.lim.cu_price)), tip }
    }
    fn sign(&self, tag: &'static str, pool: Pk, lane: usize, ixs: &[build::Ix]) -> Option<Out> {
        let m = build::compile_v0(self.me, ixs, self.bh.0, &[], &[]).ok()?;
        if build::tx_bytes(&m) > build::MAX_TX_BYTES { return None; }
        let raw = build::sign(&m, &self.key);
        let sig = raw[1..65].try_into().unwrap();
        Some(Out { tag, pool, lane, raw, sig })
    }
    fn send(&mut self, v: Vec<Out>, wave: u32, now: u64) {
        if let Some(p) = v.first().and_then(|o| self.pos.iter_mut().find(|p| p.side.pool == o.pool)) {
            let x = &mut p.story;
            for o in &v {
                x.sigs.push(bs58::encode(o.sig).into_string());
                if matches!(o.tag, "out" | "withdraw" | "sell" | "sell rest") { x.copies += 1; x.waves = x.waves.max(wave + 1); let n = &self.lanes[o.lane].name; if !x.lanes.contains(n) { x.lanes.push(n.clone()); } }
            }
        }
        for o in v {
            let tip = self.lanes[o.lane].tip; // the first wave's; the exact one is read back from the transaction by the driver's journal
            if self.way.len() > 20_000 { self.way.retain(|_, w| w.at + 600_000_000_000 > now); }
            let paid = arbx::tx::parse_wire(&o.raw).map_or(tip, |(t, _)| arbx::send::tip_paid(&t, &self.lanes[o.lane].tips));
            self.way.insert(o.sig, Way { pool: o.pool, tag: o.tag, lane: o.lane, wave, tip: paid, at: now, seen: false, good: false, told: false });
            self.acts.push(Act::Send(o));
        }
        self.turn += 1;
    }

    // ------------------------------------------------------------------------------------------------------------ messages
    /// one landed (or our own failed) transaction from the feed
    pub fn on_msg(&mut self, m: Msg, now: u64) { let now = self.clock(now); self.last_msg = now; self.take(m, now, false); }
    /// one of OUR transactions, read from the node because the stream did not bring it. It says nothing about the stream's health
    pub fn on_node(&mut self, m: Msg, now: u64) { let now = self.clock(now); self.take(m, now, true); }
    /// the stream brings one of OUR transactions a second time: the block that had it was dropped and another one has it now
    pub fn again(&mut self, m: Msg, now: u64) {
        let now = self.clock(now);
        if !m.ok || m.tx.signer != self.me { return; }
        let sig = m.tx.sig;
        // it failed in the block that was dropped, and went through in this one
        if self.way.get(&sig).is_some_and(|w| w.seen && !w.good) { return self.take(m, now, false); }
        // the same block once more (a second stream): nothing new
        if let Some(f) = self.pos.iter_mut().flat_map(|p| p.proofs.iter_mut()).find(|f| f.sig == sig) { if m.tx.slot > f.slot { (f.slot, f.at) = (m.tx.slot, now); } return; }
        let Some(i) = self.pos.iter().position(|p| p.undone.iter().any(|u| u.tx.sig == sig && u.tx.slot < m.tx.slot)) else { return };
        self.pos[i].undone.retain(|u| u.tx.sig != sig);
        self.mine(&m, now, false);
    }
    fn take(&mut self, m: Msg, now: u64, node: bool) {
        if m.tx.signer == self.me || m.tx.evs.iter().any(|e| matches!(e, E::Lp(l) if l.user == self.me)) { self.mine(&m, now, node); }
        if !m.ok { return; }
        // the buy-back account a trade in a side pool names: it exists, so ours may name it too
        for e in &m.tx.evs { if let E::Trade(t, _) = e { if let Some(o) = self.core.op(&t.pool) { let coin = o.coin; let f = self.facts.entry(t.pool).or_default(); if f.bb_side.is_none() {
            f.bb_side = self.bb.iter().position(|b| m.keys.contains(&arbx::pda::ata(b, &coin, &arbx::pda::TOKEN_2022))); } } } }
        // somebody's withdrawal (or sale) went through, wherever it was, after a long time without one: ours may too
        if self.went[0] == 0 { self.went = [now; 2]; }
        for e in &m.tx.evs {
            let k = match e { E::Lp(l) if !l.deposit => 0, E::Trade(t, _) if !t.buy => 1, _ => continue };
            // one of our own is the best sign of all: it counts whatever went through before, and however often we were wrong
            let ours = m.tx.signer == self.me; if ours { for p in &mut self.pos { p.wakes = p.wakes.min(WAKES - 1); } }
            if ours || now > self.went[k] + STILL_NS { self.wake([["somebody's withdrawal went through", "somebody's sale went through"], ["our withdrawal from another pool went through", "our sale of another coin went through"]][usize::from(ours)][k], Some(k)); }
            self.went[k] = now;
        }
        // the slot before is over: its last prices are judged now, before this transaction changes them
        if m.tx.slot > self.core.top { self.watch(now, true); }
        let top = self.core.top;
        let hot = if self.pos.iter().any(|p| p.phase != Phase::Done) { Some(m.tx.clone()) } else { None };
        // the pool as it stood just before somebody's withdrawal: if it is the operator's, the replay values our part there
        for e in &m.tx.evs { if let E::Lp(l) = e { if !l.deposit && l.user != self.me { if let Some(i) = self.pos.iter().position(|p| p.side.pool == l.pool && p.phase != Phase::Done) { self.pos[i].pre_his = self.st(&l.pool).map(|s| (level(&s), s.side_price())); } } } }
        self.core.on_tx(m.tx);
        self.heed(now);
        if let Some(t) = hot { self.signs(&t, now); }
        if self.core.top > top { self.core.close_to(self.core.top.saturating_sub(2)); self.heed(now); }
        // a minute after the opening (short rounds are over by then) and once more ten seconds before the decision: is there anything in the
        // accounts, in PumpSwap's own switches or in its version that speaks against it?
        if self.core.top > top { for i in self.core.ops.len().saturating_sub(200)..self.core.ops.len() { let o = &self.core.ops[i]; let w = self.core.k.wait; if self.wanted(o.kind) && o.gone.is_none() && self.core.top >= o.s0 + 280 && self.core.top < o.s0 + w && self.asked.insert((o.pool, self.core.top + 50 >= o.s0 + w)) { let (pool, coin) = (o.pool, o.coin); self.acts.push(Act::Facts { pool, coin }); } } }
    }
    /// the kinds of pools this program may enter
    fn wanted(&self, k: Kind) -> bool { k == Kind::Big || (k == Kind::Old && self.core.k.allow_old) }
    /// what the core saw
    fn heed(&mut self, now: u64) {
        for n in std::mem::take(&mut self.core.now) {
            match n {
                Now::OperatorOut { pool, one_tx, t, slot, .. } => if let Some(i) = self.pos.iter().position(|p| p.side.pool == pool && p.phase != Phase::Done) {
                    let p = &mut self.pos[i];
                    if p.story.his_slot == 0 && p.story.out_slot == 0 { p.story.his_slot = slot; p.story.his_seen_ns = if t > 0 { t } else { now }; p.story.his_state = p.pre_his; }
                    self.alarm(i, if one_tx { "operator left and sold in one transaction" } else { "operator left" }, if t > 0 { t } else { now }, now);
                },
                Now::Enter { pool, slot } => self.enter(pool, slot, now),
                Now::Leave { .. } => {} // the paper deposit's own exits; ours are judged in `watch` on the real position
            }
        }
    }
    /// a matter of slots: out now, whatever we were doing
    fn alarm(&mut self, i: usize, why: &str, cause: u64, now: u64) {
        let p = &mut self.pos[i];
        match p.phase {
            Phase::Open | Phase::Entering => self.leave(i, why, true, cause, now),
            // we were leaving at our ease
            Phase::Leaving | Phase::Selling if !p.urgent => { (p.urgent, p.tries, p.next_ns) = (true, 0, now); let v = json!({"ev": "now urgent", "pool": b58(&p.side.pool), "why": why}); self.say(v); }
            _ => {}
        }
    }
    /// the first signs of a dump in the coin's normal pool, on every transaction as it arrives
    fn signs(&mut self, tx: &crate::ev::Tx, now: u64) {
        for i in 0..self.pos.len() {
            if self.pos[i].phase == Phase::Done { continue; }
            let (norm, coin) = (self.pos[i].norm.pool, self.pos[i].coin);
            let Some(l) = self.core.now_of(&norm).filter(|l| (l.slot, l.idx) == (tx.slot, tx.idx)) else { continue }; // older than what we know: nothing new
            let (fell, bag) = guard::signs(tx, &norm, self.core.bags.get(&coin).copied(), l.price(), self.lim.fall, &mut self.pos[i].guard);
            if fell || bag {
                let hi = self.pos[i].guard.hi;
                if self.pos[i].phase == Phase::Open || self.pos[i].phase == Phase::Entering { self.say(json!({"ev": "sign", "slot": tx.slot, "pool": b58(&self.pos[i].side.pool), "fell": fell, "bag": bag, "price": l.price(), "high": hi, "sig": bs58::encode(tx.sig).into_string()})); }
                self.alarm(i, if bag { guard::BAG } else { guard::FELL }, if tx.t > 0 { tx.t } else { now }, now);
            }
        }
    }
    /// our own transactions as the chain reports them
    fn mine(&mut self, m: &Msg, now: u64, node: bool) {
        let w = self.way.get_mut(&m.tx.sig).map(|w| { w.seen = true; w.good |= m.ok; w.clone() });
        let tip = w.as_ref().map_or(0, |w| w.tip);
        // only what went through changes the wallet: a copy that failed says nothing about it, and the look at the chain must not wait for it
        if m.ok { self.last_own = self.last_own.max(m.tx.slot); }
        let pool = m.tx.evs.iter().find_map(|e| match e { E::Lp(l) => Some(l.pool), E::Trade(t, _) => Some(t.pool), _ => None });
        let cost = if m.tx.signer == self.me { m.fee as i64 + if m.ok { tip as i64 } else { 0 } } else { 0 };
        if !m.ok { if let Some(w) = w.as_ref() { self.refusal(w, m.err); } }
        let Some(i) = pool.and_then(|p| self.pos.iter().position(|x| x.side.pool == p || (x.norm.pool == p && x.phase != Phase::Done))) else {
            // a copy that failed, or the closing of the emptied accounts: no event names the pool, our own list does
            match w.as_ref().and_then(|w| self.pos.iter_mut().find(|p| p.side.pool == w.pool)).map(|p| { if m.ok { p.story.tips += tip; } p }) {
                Some(p) if p.phase != Phase::Done => p.flow -= cost,
                Some(p) => { self.realized -= cost; p.story.booked -= cost; if m.ok && w.as_ref().is_some_and(|w| w.tag == "close accounts") { p.swept = 2; } self.dirty = true; }
                None => self.realized -= cost,
            }
            if m.ok && w.is_none() { self.say(json!({"ev": "unknown own transaction", "sig": bs58::encode(m.tx.sig).into_string(), "slot": m.tx.slot})); }
            return;
        };
        // told late, by a node: the wallet's word about the coins is newer than this transaction
        let old = m.tx.slot <= self.pos[i].look && !m.tx.evs.iter().any(|e| matches!(e, E::Lp(l) if l.user == self.me && l.deposit));
        // the same money cannot come out twice: an exit we believed was in a block that was dropped, this one took its place
        if m.ok && !old && !self.pos[i].proofs.is_empty() {
            let (me, p, sold) = (self.me, &self.pos[i], self.sold(m, i));
            let k = if takes_out(m, &me) { p.proofs.iter().position(|f| f.before.0 > 0).filter(|_| p.lp == 0) } else if sold > p.coins { p.proofs.iter().rposition(|f| f.before.1 >= sold) } else { None };
            if let Some(k) = k { self.take_back(i, k, now); }
        }
        let (at, ph) = ((self.pos[i].lp, self.pos[i].coins, self.pos[i].flow), self.pos[i].phase);
        // our withdrawal is told although we took another copy of it for the one that landed: that one was not it, and what it brought never came
        let mut never = 0;
        if m.ok && !old && at.0 == 0 && takes_out(m, &self.me) {
            let p = &mut self.pos[i];
            if let Some((f, e)) = p.claims.pop() { (p.lp, p.flow, never) = ((-e.0).max(0) as u64, p.flow - e.2, e.1); p.story.not_out(&f.before.3); } else if p.story.out_slot > 0 { p.story.dark = true; }
        }
        // both pools as they stood just before this transaction: what the replay is fed with
        let blind = node || now.saturating_sub(self.last_msg) > self.lim.silent_ns;
        let (st0, nl0) = (self.st(&self.pos[i].side.pool), self.core.now_of(&self.pos[i].norm.pool));
        let lane = w.as_ref().and_then(|w| self.lanes.get(w.lane)).map(|l| l.name.clone()).unwrap_or_default();
        let mut said = Vec::new();
        {
            let me = self.me;
            let p = &mut self.pos[i];
            let is = |f: &dyn Fn(&E) -> bool| m.ok && m.tx.evs.iter().any(f);
            // only ONE entry can stand on the chain (its second copy fails): the one we knew was in a block that was dropped
            if is(&|e| matches!(e, E::Lp(l) if l.user == me && l.deposit)) && p.lp > 0 && p.phase != Phase::Done { said.push(json!({"ev": "our entry landed again: the block of the first one was dropped", "pool": b58(&p.side.pool), "slot": m.tx.slot})); (p.lp, p.coins, p.flow, p.story.dark) = (0, 0, 0, false); }
            // an exit or a sale from the stream: believed for the next steps, but not final until the chain confirms it
            if !node && p.phase != Phase::Done && is(&|e| matches!(e, E::Lp(l) if l.user == me && !l.deposit) || matches!(e, E::Trade(t, _) if t.user == me && t.pool == p.norm.pool && !t.buy)) { p.proofs.push(Proof { sig: m.tx.sig, slot: m.tx.slot, at: now, msg: m.clone(), before: (p.lp, p.coins, p.flow, p.story.clone()) }); }
            p.flow -= cost;
            if m.ok { p.story.tips += tip; }
            if m.ok { for e in &m.tx.evs { match e {
                E::Lp(l) if l.user == me && l.deposit => { p.lp += l.lp; p.flow -= l.base as i64; p.coins = p.coins.saturating_sub(l.quote); if matches!(p.phase, Phase::Entering | Phase::Done) { p.phase = Phase::Open; p.opened = m.tx.slot; p.last_trade = m.tx.slot; p.tries = 0; p.opened_ok = true; p.story.in_slot = m.tx.slot; if !blind { p.story.rep = st0.and_then(|s| Rep::at(p.story.a, &s)); } } }
                E::Lp(l) if l.user == me => {
                    p.lp = p.lp.saturating_sub(l.lp); p.flow += l.base as i64; p.coins += l.quote;
                    if p.lp == 0 {
                        p.phase = Phase::Selling; p.tries = 0; p.next_ns = now; (p.refused, p.refused_wave, p.wakes, p.err) = (0, 0, 0, None);
                        let x = &mut p.story;
                        if x.out_slot == 0 {
                            (x.out_slot, x.out_lane, x.by_node, x.why) = (m.tx.slot, lane.clone(), node, p.why.clone());
                            if let Some(w) = &w { (x.out_tag, x.out_wave) = (w.tag.to_string(), w.wave); }
                            x.blind |= blind;
                            // WATCH's rule: after the operator's withdrawal the pool's level and price are the ones just before it, or the normal
                            // pool's price when that is lower
                            if let (Some(r), Some(s), Some(n)) = (x.rep.filter(|_| !x.blind), st0, nl0) {
                                let (l, pr) = match (x.his_slot > 0, x.his_state) { (true, Some(h)) => (h.0, h.1.min(n.price())), _ => (level(&s), s.side_price()) };
                                x.rep_parts = Some(r.parts(l, pr));
                            }
                        }
                    }
                }
                E::Trade(t, _) if t.user == me && t.pool == p.side.pool && !t.buy => { p.flow -= t.base as i64; p.coins += t.user_quote; }
                E::Trade(t, _) if t.user == me && t.pool == p.norm.pool && !t.buy => {
                    p.coins = p.coins.saturating_sub(t.base); p.flow += t.user_quote as i64;
                    let x = &mut p.story;
                    x.sold_slot = m.tx.slot;
                    if let (None, Some(r), Some(c), Some(n), false) = (x.rep_sol, x.rep, x.rep_parts, nl0, blind) { x.rep_sol = Some(r.gain(c, &n)); }
                }
                _ => {}
            } } }
            p.coins = (p.coins as i64 - never).max(0) as u64;
            // (its money too: the wallet's own transactions say what the deposit brought, and nothing may count twice until then)
            if old { (p.lp, p.coins, p.flow, p.phase) = (at.0, at.1, at.2 - cost, ph); }
            // the node only tells what is confirmed: this one stands, whatever becomes of those that still wait for their word
            if node && m.ok { let (n, to) = (p.proofs.len(), (p.lp, p.coins, p.flow)); p.stands(n, at, to); }
            said.push(json!({"ev": "ours landed", "ok": m.ok, "slot": m.tx.slot, "idx": m.tx.idx, "sig": bs58::encode(m.tx.sig).into_string(), "pool": b58(&p.side.pool), "tag": w.as_ref().map(|w| w.tag), "lane": lane, "from_node": node, "phase": p.phase.s(), "lp": p.lp, "coins": p.coins, "flow": p.flow, "cost": cost,
                "ms_after_cause": if p.cause_ns > 0 { json!((now.saturating_sub(p.cause_ns)) / 1_000_000) } else { Value::Null }}));
        }
        for v in said { self.say(v); }
        self.dirty = true;
        if self.pos[i].phase == Phase::Done { let p = &mut self.pos[i]; self.realized += p.flow; p.story.booked += p.flow; p.flow = 0; }
        self.judge_exit(i);
        // an entry that landed although we already wanted out
        if self.pos[i].phase == Phase::Open && (self.stop.is_some() || !self.pos[i].why.is_empty()) { let w = if self.pos[i].why.is_empty() { self.stop.clone().unwrap() } else { self.pos[i].why.clone() }; self.pos[i].why.clear(); self.leave(i, &w, true, now, now); }
        self.loss_limit();
    }
    /// how many coins of deposit `i` this transaction of ours sold
    fn sold(&self, m: &Msg, i: usize) -> u64 { m.tx.evs.iter().map(|e| match e { E::Trade(t, _) if t.user == self.me && t.pool == self.pos[i].norm.pool && !t.buy => t.base, _ => 0 }).sum() }
    /// what a sale of so few coins would bring is less than it costs
    fn too_few(&self, worth: u64) -> bool { worth < 10_000 + self.lanes.iter().map(|l| l.tip).min().unwrap_or(0) }
    /// a few provider tokens that a stranger sent us after our withdrawal are no deposit: nobody could withdraw them
    fn no_dust(&self, held: &[(Pk, u64, u64, u64)]) -> Vec<(Pk, u64, u64, u64)> { held.iter().map(|h| if h.1 < DUST && self.pos.iter().any(|p| p.side.pool == h.0 && p.phase == Phase::Selling && p.lp == 0) { (h.0, 0, h.2, h.3) } else { *h }).collect() }
    /// what we think of the open deposits: (pool, provider tokens, coins)
    pub fn book(&self) -> Vec<(Pk, u64, u64)> { self.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| (p.side.pool, p.lp, p.coins)).collect() }
    /// pools of ours that are over, or that never began as far as we know: the look at the wallet reads their provider tokens by address too
    pub fn over(&self) -> Vec<Pk> {
        let mut v: Vec<Pk> = Vec::new();
        let old = self.unsettled.iter().filter_map(|x| bs58::decode(&x.pool).into_vec().ok()?.try_into().ok());
        for p in self.back.iter().filter(|b| b.2 < 2).map(|b| b.0).chain(old).chain(self.pos.iter().rev().filter(|p| p.phase == Phase::Done).map(|p| p.side.pool)) {
            if v.len() < 20 && !v.contains(&p) && !self.pos.iter().any(|q| q.side.pool == p && q.phase != Phase::Done) { v.push(p); }
        }
        v
    }
    /// deposits that are out and sold as far as we saw: they only wait for the wallet itself (`shows`)
    pub fn waiting(&self) -> bool { self.pos.iter().any(|p| p.phase == Phase::Selling && p.lp == 0 && (p.coins == 0 || self.core.now_of(&p.norm.pool).is_some_and(|n| self.too_few(n.st().sell_out(p.coins).unwrap_or(0))))) }
    /// ONLY THE WALLET ITSELF CLOSES A DEPOSIT. `held`: what a node shows at "confirmed" in `slot`, behind everything of ours that we know of: no provider
    /// tokens and no coins of it (or so few that a sale costs more). That a sale is proved says only that SOME withdrawal stands: the copy the stream
    /// showed can have been in a block that was dropped, and one without the sale in its place. More coins than we think are sold at once
    /// (a transaction that waits for its own word gets it, or is taken back, before anything is sold again)
    pub fn shows(&mut self, held: &[(Pk, u64, u64)], slot: u64, now: u64) { self.shows_at(&held.iter().map(|h| (h.0, h.1, h.2, slot)).collect::<Vec<_>>(), now) }
    /// the same with a slot for every line: what all nodes together say (`live::together`)
    fn shows_at(&mut self, held: &[(Pk, u64, u64, u64)], now: u64) {
        let (now, held) = (self.clock(now), self.no_dust(held));
        for h in held {
            let slot = h.3;
            let Some(i) = self.pos.iter().position(|p| p.side.pool == h.0 && p.phase != Phase::Done) else { continue };
            let p = &mut self.pos[i];
            // it says what we say, in a slot after every exit that waits for its word: that is the proof for all of them at once, for each of them has
            // changed what it holds, and one that is missing would leave provider tokens or coins there
            if (p.lp, p.coins) == (h.1, h.2) && p.proofs.iter().all(|f| slot > f.slot) { p.proofs.clear(); }
            if p.phase != Phase::Selling || p.lp + h.1 > 0 || slot <= self.last_own { continue; }
            let norm = p.norm.pool;
            let Some(worth) = (if h.2 == 0 { Some(0) } else { self.core.now_of(&norm).map(|n| n.st().sell_out(h.2).unwrap_or(0)) }) else { continue }; // its price is not known yet
            let few = h.2 == 0 || self.too_few(worth);
            let p = &mut self.pos[i];
            // nothing left of what we think is there: a sale that we did not see (`reconcile` looks twice)
            if few && h.2 < p.coins { continue; }
            if few {
                (p.coins, p.look) = (h.2, slot); p.proofs.clear(); p.phase = Phase::Done;
                self.closed(i, (h.2 > 0).then_some(worth), now);
                self.judge_exit(i);
            } else if h.2 != p.coins && p.proofs.is_empty() {
                // more: what we took for a sale was none, and the book has money in it that never came. Fewer: we would try to sell what is not there
                let v = json!({"ev": if h.2 > p.coins { "the wallet still holds coins of this deposit: they are sold now" } else { "the wallet holds fewer coins of this deposit than we thought: these are sold" }, "pool": b58(&h.0), "we_thought": p.coins, "coins": h.2, "worth": worth, "slot": slot});
                (p.coins, p.look, p.story.dark, p.tries, p.next_ns) = (h.2, slot, true, 0, now);
                p.undone.clear(); p.claims.clear();
                self.dirty = true;
                self.say(v);
            }
        }
    }
    /// the node's word for one of our transactions that the stream has shown: its block is confirmed
    pub fn confirmed(&mut self, sig: &[u8; 64], slot: u64, now: u64) {
        let now = self.clock(now);
        if let Some(i) = self.pos.iter().position(|p| p.proofs.iter().any(|f| f.sig == *sig)) {
            let p = &mut self.pos[i];
            let k = p.proofs.iter().position(|f| f.sig == *sig).unwrap_or(0);
            let was = p.proofs[k].slot;
            // the same transaction in a later block than the one we saw
            if slot > was { let x = &mut p.story; if x.out_slot == was { x.out_slot = slot; } if x.sold_slot == was { x.sold_slot = slot; } }
            // EVERY EXIT WAITS FOR ITS OWN WORD. This one says nothing about those before it: their block can have been dropped all the same
            let b = |f: &Proof| (f.before.0, f.before.1, f.before.2);
            let (from, to) = (b(&p.proofs[k]), p.proofs.get(k + 1).map_or((p.lp, p.coins, p.flow), b));
            p.proofs.remove(k);
            p.stands(k, from, to);
            self.judge_exit(i); self.loss_limit();
        } else if let Some(p) = self.pos.iter_mut().find(|p| p.claims.iter().any(|c| c.0.sig == *sig)) {
            p.claims.retain(|c| c.0.sig != *sig); // it was this one
        } else if let Some(i) = self.pos.iter().position(|p| p.undone.iter().any(|u| u.tx.sig == *sig)) {
            // it stood all the time, only the proof came late: what was sent in between found nothing
            let k = self.pos[i].undone.iter().position(|u| u.tx.sig == *sig).unwrap_or(0);
            let mut m = self.pos[i].undone.remove(k);
            m.tx.slot = slot;
            // it sold coins that only our withdrawal can have brought: then that one stands too, whichever of its copies it was
            if !takes_out(&m, &self.me) && self.pos[i].lp > 0 && self.sold(&m, i) > self.pos[i].coins { if let Some(j) = self.pos[i].undone[..k].iter().rposition(|u| takes_out(u, &self.me)) { let w = self.pos[i].undone.remove(j); let a = &self.pos[i]; let a = (a.lp, a.coins, a.flow, a.story.clone()); self.mine(&w, now, true);
                let p = &mut self.pos[i]; let e = (p.lp as i64 - a.0 as i64, p.coins as i64 - a.1 as i64, p.flow - a.2); p.claims.push((Proof { sig: w.tx.sig, slot: w.tx.slot, at: now, msg: w, before: a }, e)); } }
            self.say(json!({"ev": "the proof came late: this exit stands", "pool": b58(&self.pos[i].side.pool), "slot": slot, "sig": bs58::encode(sig).into_string()}));
            self.mine(&m, now, true);
        }
    }
    /// the deposit as it was before exit number `k` of those without a proof
    fn take_back(&mut self, i: usize, k: usize, now: u64) {
        let p = &mut self.pos[i];
        if k >= p.proofs.len() || p.phase == Phase::Done { return; }
        let v = p.proofs.split_off(k);
        let (lp, coins, flow, old) = v[0].before.clone();
        (p.lp, p.coins, p.flow) = (lp, coins, flow);
        p.story.not_out(&old);
        (p.story.sold_slot, p.story.tips) = (old.sold_slot, old.tips);
        p.phase = if lp > 0 { Phase::Leaving } else { Phase::Selling };
        (p.refused, p.refused_wave, p.wakes, p.err, p.tries, p.next_ns) = (0, 0, 0, None, 0, now);
        p.undone.extend(v.into_iter().map(|f| f.msg));
        self.dirty = true;
    }
    /// EXITS WITHOUT A PROOF: the block that had them was dropped, or nobody can say. Then the money may still be in there: out again
    fn unproven(&mut self, now: u64) {
        for i in 0..self.pos.len() {
            let Some(f) = self.pos[i].proofs.first().filter(|f| now >= f.at + PROOF_NS) else { continue };
            let v = json!({"ev": "our exit is not confirmed: it goes out again", "pool": b58(&self.pos[i].side.pool), "landed_in": f.slot, "slots_ago": self.top().saturating_sub(f.slot), "sig": bs58::encode(f.sig).into_string()});
            self.say(v);
            self.take_back(i, 0, now);
            self.pos[i].urgent = true;
        }
    }
    /// a copy that no price can stop failed on the chain while the money is still in there
    fn refusal(&mut self, w: &Way, err: Option<u32>) {
        // a sale that fails may name a buy-back wallet that is none any more: the configuration is read now, not at the next round
        if matches!(w.tag, "out" | "sell" | "sell rest") && self.clk.0 > self.bb_at + 1_000_000_000 { if let Some(p) = self.pos.iter().find(|p| p.side.pool == w.pool && p.phase != Phase::Done && p.lp + p.coins > 0) { self.bb_at = self.clk.0; self.acts.push(Act::Facts { pool: p.side.pool, coin: p.coin }); } }
        let Some(p) = self.pos.iter_mut().find(|p| p.side.pool == w.pool) else { return };
        let stuck = match p.phase { Phase::Leaving => p.lp > 0 && w.tag == "withdraw", Phase::Selling => p.coins > 0 && w.tag == "sell rest" && w.wave > 0, _ => false };
        if !stuck { return; }
        let other = err.is_some() && p.err.is_some() && err != p.err;
        if err.is_some() { p.err = err; }
        if w.wave + 1 > p.refused_wave { p.refused_wave = w.wave + 1; p.refused += 1; if p.refused == REFUSED { p.stuck_ns = self.clk.0; let v = json!({"ev": "the program refuses our exit: one cheap try at a time until one goes through", "pool": b58(&p.side.pool), "phase": p.phase.s(), "error": err}); self.say(v); } }
        if other { self.wake("another error", None); }
    }
    fn loss_limit(&mut self) { if self.realized <= -(self.lim.loss_cap as i64) { self.trip_for("the run's loss limit"); } }
    /// a deposit is over: its result goes into the sum and is held against the limit for one deposit
    fn closed(&mut self, i: usize, coins_left: Option<u64>, now: u64) {
        let p = &mut self.pos[i];
        // what was not seen is never a gain, not even for the moment until the wallet's own transactions are read
        if p.story.dark { p.flow = p.flow.min(0); }
        let mut v = json!({"ev": "deposit closed", "pool": b58(&p.side.pool), "coin": b58(&p.coin), "why": p.why, "gain_lamports": p.flow, "gain": p.flow as f64 / 1e9});
        if let Some(w) = coins_left { v["coins_left"] = json!(p.coins); v["coins_left_worth"] = json!(w); }
        self.realized += p.flow;
        p.story.booked += p.flow;
        p.story.summed = !p.story.dark;
        if p.story.why.is_empty() { p.story.why = p.why.clone(); }
        p.story.closed_at = crate::pkt(now / 1_000_000_000);
        // no sale at all: the replay's coins are worth nothing either
        if let (None, Some(r), Some(c), false) = (p.story.rep_sol, p.story.rep, p.story.rep_parts, p.story.blind) { p.story.rep_sol = Some(c.0 - r.a - crate::rule::TX); }
        let (gain, a) = (p.flow, p.story.a);
        p.flow = 0;
        self.dirty = true;
        self.say(v);
        // what a deposit brought whose way was not seen only the wallet's own transactions can say (`settled`)
        if !self.pos[i].story.dark { self.drop_limit(i, gain, a); }
    }
    fn drop_limit(&mut self, i: usize, gain: i64, a: u64) { if a > 0 && (gain as f64) < -self.lim.max_drop * a as f64 { let w = format!("deposit {} in pool {} ended {:.1} % down (the limit is {:.1} %)", self.pos[i].story.n, b58(&self.pos[i].side.pool), -100.0 * gain as f64 / a as f64, 100.0 * self.lim.max_drop); self.trip_for(&w); } }
    /// was the exit in time?
    pub fn judge_exit(&mut self, i: usize) {
        if self.lim.max_exit_slots == u64::MAX { return; }
        let x = &self.pos[i].story;
        if let Some(l) = x.late().filter(|l| *l > self.lim.max_exit_slots) { let w = format!("the exit of deposit {} landed {l} slots after the operator's withdrawal (the limit is {})", x.n, self.lim.max_exit_slots); self.trip_for(&w); }
        else if x.down { let w = format!("the operator left deposit {} while this program was not running: nobody knows how late that exit is", x.n); self.trip_for(&w); }
    }
    /// STOP FOR GOOD: leave everything, enter nothing more, also after a restart, until the owner deletes the file the driver writes
    pub fn trip_for(&mut self, why: &str) { if self.trip.is_none() { self.trip = Some(why.to_string()); self.say(json!({"ev": "STOPPED FOR GOOD", "why": why})); self.dirty = true; } self.halt(why); }
    pub fn halt(&mut self, why: &str) { if self.stop.is_none() { self.stop = Some(why.to_string()); self.say(json!({"ev": "stop", "why": why, "open": self.open_count()})); } }

    // ------------------------------------------------------------------------------------------------------------ in
    fn enter(&mut self, pool: Pk, slot: u64, now: u64) {
        let mut no: Vec<String> = Vec::new();
        let Some(o) = self.core.op(&pool) else { return };
        let (coin, creator) = (o.coin, o.creator);
        let (kind, s0) = (o.kind, o.s0);
        if !self.wanted(kind) { no.push(format!("kind {}", kind.s())); }
        no.extend(self.limits_no(None, now));
        if s0 < self.core.since { no.push("the stream had a hole while this pool was watched".into()); }
        match self.facts.get(&pool) { None => no.push("the pool's accounts were not read".into()), Some(f) if f.bb_norm.is_none() => no.push("the pool's accounts were not read".into()), Some(f) => no.extend(f.no.iter().cloned()) }
        if self.facts_at.get(&pool).is_none_or(|t| now.saturating_sub(*t) > 60_000_000_000) { no.push("the pool's accounts were not read in the last minute".into()); }
        let (sp, np) = (self.st(&pool).map_or(0.0, |s| s.side_price()), self.core.now_of(&crate::ix::Pool::normal(coin).pool).map_or(0.0, |l| l.price()));
        if np <= 0.0 || sp <= 0.0 || (sp / np - 1.0).abs() > self.lim.px_gap { no.push("the two pools' prices are apart: it would have to leave at once".into()); }
        // the stream's picture against the chain's: a hole in the stream, or a normal pool that is not the one we think
        if let Some(f) = self.facts.get(&pool) {
            if let Some(n) = f.norm.filter(|n| n.price() > 0.0 && np > 0.0 && (np / n.price() - 1.0).abs() > self.lim.px_gap) { no.push(format!("the normal pool's price on the chain ({:.3e}) is not the stream's ({np:.3e})", n.price())); }
            if let (Some(c), Some(s)) = (f.side, self.st(&pool)) { if (c.sup as f64 / s.sup.max(1) as f64 - 1.0).abs() > 0.5 { no.push("the side pool's provider tokens on the chain are not the stream's".into()); } }
        }
        if self.pos.iter().any(|p| p.side.pool == pool) || self.unsettled.iter().any(|x| x.pool == b58(&pool)) { no.push("already used".into()); }
        if self.pos.iter().any(|p| p.coin == coin && p.phase != Phase::Done) { no.push("a deposit with this coin is open".into()); }
        if creator == self.me { no.push("our own wallet opened it".into()); }
        if !no.is_empty() { self.say(json!({"ev": "live: not entered", "pool": b58(&pool), "slot": slot, "no": no})); return; }
        let f = self.facts[&pool].clone();
        let side = Pool::side(pool, coin);
        let price0 = self.st(&pool).map_or(0.0, |s| s.side_price());
        self.pos.push(Pos { coin, me: Mine::new(self.me, coin, &side), norm: Pool::normal(coin), side, phase: Phase::Entering, lp: 0, coins: 0, flow: 0, bb_side: f.bb_side.unwrap_or(0), bb_make: f.bb_side.is_none(), plan: None, price0, tries: 0, next_ns: now, until_ns: 0, why: String::new(), urgent: false,
            cause_ns: now, sent_ns: 0, opened: slot, last_trade: slot, swept: 0, opened_ok: false, guard: Guard::at(slot, np), stuck_ns: 0, wake_ns: 0, wakes: 0, err: None, ready: Vec::new(), ready_key: Default::default(), ready_ns: 0,
            story: Story { n: self.begun + 1, pool: b58(&pool), coin: b58(&coin), kind: kind.s().into(), a: self.lim.a, decided: slot, ..Default::default() }, settle: 0, pre_his: None, refused: 0, refused_wave: 0, proofs: Vec::new(), undone: Vec::new(), claims: Vec::new(), look: 0 });
        let i = self.pos.len() - 1;
        self.dirty = true;
        self.try_enter(i, now);
    }
    /// THE LIMITS AS THEY STAND NOW, asked at the decision and again for every single entry that goes out. `own`: the deposit that asks, already in
    /// the list and in the count
    fn limits_no(&self, own: Option<usize>, now: u64) -> Vec<String> {
        let (mut no, l) = (Vec::new(), &self.lim);
        if let Some(t) = &self.trip { no.push(format!("stopped for good: {t}")); }
        if let Some(s) = &self.stop { no.push(format!("stopping: {s}")); }
        let open: Vec<&Pos> = self.pos.iter().enumerate().filter(|(i, p)| p.phase != Phase::Done && Some(*i) != own).map(|x| x.1).collect();
        if open.len() >= l.max_open { no.push(format!("{} deposits open already", open.len())); }
        let out: u64 = open.iter().map(|p| if p.story.a > 0 { p.story.a } else { l.a }).sum();
        if out + l.a > l.total { no.push("the total limit".into()); }
        let counted = own.is_some_and(|i| self.pos[i].sent_ns > 0);
        let used = self.used - u32::from(counted);
        if used >= l.max_deposits { no.push(format!("all {} deposits of this test are used", l.max_deposits)); }
        // what the open deposits have lost by now counts here too (it does not stop anything: a price can come back)
        let paper: i64 = open.iter().map(|p| self.worth(p).unwrap_or(0).min(0)).sum();
        if self.realized <= -(l.loss_cap as i64) { no.push("the run's loss limit".into()); }
        else if self.realized + paper <= -(l.loss_cap as i64) { no.push("the run's loss limit, with what the open deposits have lost".into()); }
        if self.pos.iter().any(|p| p.phase == Phase::Done && (p.story.blind || p.story.dark) && p.story.wallet.is_none() && p.settle < 2) { no.push("the result of the last deposit is not known yet".into()); }
        if self.unsettled.iter().any(|x| !x.summed) { no.push("the result of an earlier deposit is not known yet".into()); }
        if open.iter().any(|p| p.story.his_slot > 0 && p.lp > 0 && self.top() > p.story.his_slot + l.max_exit_slots.min(1 << 40)) { no.push("an exit is late".into()); }
        match self.balance { None => no.push("the wallet's balance is not known".into()), Some(b) if b + if counted { l.a } else { 0 } < l.a + l.keep => no.push(format!("the wallet holds {:.4} SOL", b as f64 / 1e9)), _ => {} }
        if now.saturating_sub(self.bh.1) > l.bh_max_ns { no.push("no fresh blockhash".into()); }
        if now.saturating_sub(self.last_msg) > l.silent_ns || self.behind_since > 0 { no.push("the stream is silent or behind".into()); }
        match &self.programs { None => no.push("the programs' versions were not read".into()), Some(v) => no.extend(v.iter().cloned()) }
        no
    }

    pub fn top(&self) -> u64 { self.core.top.max(self.node.0) }
    /// what an open deposit would bring now against what it cost (None: not known)
    fn worth(&self, p: &Pos) -> Option<i64> {
        if p.phase == Phase::Entering { return None; }
        let (b, q) = if p.lp > 0 { self.st(&p.side.pool)?.pays(p.lp) } else { (0, 0) };
        let c = if q + p.coins > 0 { self.core.now_of(&p.norm.pool)?.st().sell_out(q + p.coins)? } else { 0 };
        Some(p.flow + b as i64 + c as i64)
    }
    fn try_enter(&mut self, i: usize, now: u64) {
        let p = &self.pos[i];
        let (pool, coin, tries) = (p.side.pool, p.coin, p.tries);
        let stopping = self.stop.clone();
        let st = self.st(&pool);
        let limit = self.limits_no(Some(i), now).into_iter().next();
        let bad = if let Some(s) = stopping { Some(s) } else if self.core.op(&pool).is_none_or(|o| o.gone.is_some()) { Some("the operator has left".to_string()) } else if now.saturating_sub(self.bh.1) > self.lim.bh_max_ns { Some("no fresh blockhash".into()) }
            else if st.is_none_or(|s| (s.side_price() / p.price0 - 1.0).abs() > 0.03) { Some("the price moved more than 3 % since the decision".into()) } else { limit };
        let e = st.and_then(|s| plan::entry(&s, self.lim.a, self.lim.slip_bps, self.lim.slack_bps));
        let (None, Some(e)) = (&bad, e) else {
            let w = bad.unwrap_or_else(|| "no amounts".into());
            self.say(json!({"ev": "entry given up", "pool": b58(&pool), "why": w, "tries": tries}));
            // a copy already sent may still land: `mine` would find the position again and leave at once
            let p = &mut self.pos[i]; p.tries = u32::MAX; p.why = w; if p.sent_ns == 0 { p.phase = Phase::Done; } self.dirty = true;
            return;
        };
        let p = &self.pos[i];
        let v: Vec<Out> = self.calm_lanes().into_iter().filter_map(|l| self.sign("in", pool, l, &plan::enter_ixs(&p.side, &p.me, &e, self.bb[p.bb_side % 8], p.bb_make, &self.pay(l, plan::CU_IN, tries, false)))).collect();
        let n = v.len();
        // it counts from the first transaction on, whether one lands or not (only the wallet's own history can give it back: `settled`)
        if p.sent_ns == 0 { self.used += 1; self.begun += 1; self.balance = self.balance.map(|b| b.saturating_sub(self.lim.a)); }
        self.ledger_first = true;
        let p = &mut self.pos[i];
        p.plan = Some(e); p.tries += 1; p.next_ns = now + self.lim.retry_ns; p.sent_ns = now; p.until_ns = self.bh.1 + 45_000_000_000;
        self.say(json!({"ev": "entry sent", "pool": b58(&pool), "try": tries + 1, "copies": n, "bag": self.core.bags.get(&coin), "a": e.a, "buys_with": e.x, "coins": e.coins, "lp": e.lp, "max_base": e.max_base}));
        self.dirty = true;
        self.send(v, tries, now);
    }

    // ------------------------------------------------------------------------------------------------------------ out
    /// the senders for whatever is not in a hurry
    fn calm_lanes(&self) -> Vec<usize> { let v: Vec<usize> = (0..self.lanes.len()).filter(|l| !self.lim.exit_only.contains(&self.lanes[*l].name)).collect(); if v.is_empty() { (0..self.lanes.len()).collect() } else { v } }
    /// the exit's transactions: joint, withdrawal alone, the sale behind it
    fn compose(&self, i: usize, wave: u32, urgent: bool) -> Vec<Out> {
        let p = &self.pos[i];
        if p.refused >= REFUSED { return self.probe(i); }
        let Some(nl) = self.core.now_of(&p.norm.pool) else { return self.alone(i, wave, urgent) };
        let bb = self.bb[self.facts.get(&p.side.pool).and_then(|f| f.bb_norm).unwrap_or(0) % 8];
        let fl = |v: u64| -> u64 { let t: &[f64] = if urgent { &FLOOR_FAST } else { &FLOOR_CALM }; ((v as f64 * t[(wave as usize).min(t.len() - 1)]) as u64).max(1) };
        let worth = |c: u64| nl.st().sell_out(c).unwrap_or(0);
        let mut v = Vec::new();
        let lanes = if urgent || wave > 0 { (0..self.lanes.len()).collect() } else { self.calm_lanes() };
        if p.lp > 0 {
            let q = self.st(&p.side.pool).map_or(0, |s| s.pays(p.lp).1);
            let need = (q as f64 * (1.0 - COIN_MARGIN)) as u64;
            let c = need + p.coins;
            for l in lanes {
                if c > 0 { v.extend(self.sign("out", p.side.pool, l, &plan::exit_ixs(&p.side, &p.norm, &p.me, p.lp, need, c, fl(worth(c)), bb, &self.pay(l, plan::CU_OUT, wave, urgent)))); }
                if urgent || wave > 0 {
                    v.extend(self.sign("withdraw", p.side.pool, l, &plan::withdraw_ixs(&p.side, &p.me, p.lp, &self.pay(l, plan::CU_WD, wave, urgent))));
                    if c > 0 { v.extend(self.sign("sell", p.side.pool, l, &plan::sell_ixs(&p.norm, &p.me, c, fl(worth(c)), bb, &self.pay(l, plan::CU_SELL, wave, urgent)))); }
                }
            }
        } else if p.coins > 0 {
            // the few coins that are left are no emergency; the whole coin half is (`alone` or the withdrawal by itself landed)
            let some = if worth(p.coins) * 20 < p.story.a { self.calm_lanes() } else { lanes };
            for l in some { v.extend(self.sign("sell rest", p.side.pool, l, &plan::sell_ixs(&p.norm, &p.me, p.coins, fl(worth(p.coins)), bb, &self.pay(l, plan::CU_SELL, wave, urgent)))); }
        }
        v
    }
    /// one cheap copy through one sender after the other, without any limit on the price and with twice the compute units it needs
    fn probe(&self, i: usize) -> Vec<Out> { let lanes = self.calm_lanes(); self.bare(i, lanes[self.pos[i].tries as usize % lanes.len()]).into_iter().collect() }
    fn bare(&self, i: usize, l: usize) -> Option<Out> {
        let p = &self.pos[i];
        let mut bb = self.bb[self.facts.get(&p.side.pool).and_then(|f| f.bb_norm).unwrap_or(0) % 8];
        // the list in PumpSwap's configuration may be read wrongly (its layout has moved, a node is wrong): when a sale is refused, every second round
        // through the senders names one of the wallets this program was tested with
        let k = p.tries as usize / self.calm_lanes().len().max(2);
        if p.refused >= REFUSED && self.bb != ix::buybacks() && k % 2 == 1 { bb = ix::buybacks()[k / 2 % 8]; }
        if p.lp > 0 { self.sign("withdraw", p.side.pool, l, &plan::withdraw_ixs(&p.side, &p.me, p.lp, &self.pay(l, plan::CU_IN, 0, false))) }
        else { self.sign("sell rest", p.side.pool, l, &plan::sell_ixs(&p.norm, &p.me, p.coins, 1, bb, &self.pay(l, plan::CU_IN, 0, false))) }
    }
    /// AFTER A FAULT OF THIS PROGRAM'S OWN CODE (live.rs catches it, `guarded`): nothing clever any more, only the simplest exit of every deposit
    /// through every sender, every two seconds
    pub fn rescue(&mut self, now: u64) {
        for i in 0..self.pos.len() {
            let p = &self.pos[i];
            if p.phase == Phase::Done || p.lp + p.coins == 0 || now < p.next_ns { continue; }
            let v: Vec<Out> = self.with_second(self.turn % 2 == 1, now, |s| (0..s.lanes.len()).filter_map(|l| s.bare(i, l)).collect());
            self.send(v, 0, now);
            let step = if self.pos[i].refused >= REFUSED { self.pace(i, now).max(2_000_000_000) } else { 2_000_000_000 };
            let p = &mut self.pos[i];
            (p.next_ns, p.sent_ns) = (now + step, now);
            if p.phase != Phase::Selling { p.phase = if p.lp > 0 { Phase::Leaving } else { Phase::Selling }; }
            self.turns(i, now, step);
        }
    }
    /// the normal pool is not known (right after a restart): at least the money comes out of the side pool
    fn alone(&self, i: usize, wave: u32, urgent: bool) -> Vec<Out> { let p = &self.pos[i]; if p.lp == 0 { return Vec::new(); } (0..self.lanes.len()).filter_map(|l| self.sign("withdraw", p.side.pool, l, &plan::withdraw_ixs(&p.side, &p.me, p.lp, &self.pay(l, plan::CU_WD, wave, urgent)))).collect() }

    pub fn leave(&mut self, i: usize, why: &str, urgent: bool, cause: u64, now: u64) {
        let p = &mut self.pos[i];
        if p.phase == Phase::Entering { p.why = why.to_string(); p.tries = u32::MAX; let w = json!({"ev": "entry given up", "pool": b58(&p.side.pool), "why": why}); self.say(w); return; }
        if p.phase != Phase::Open { return; }
        (p.phase, p.why, p.urgent, p.cause_ns, p.tries) = (Phase::Leaving, why.to_string(), urgent, cause, 0);
        let ready = std::mem::take(&mut p.ready);
        let fresh = !ready.is_empty() && p.ready_key.3 == self.bh.0;
        let v = if urgent && fresh { ready } else { self.compose(i, 0, urgent) };
        let (pool, n, pre) = (self.pos[i].side.pool, v.len(), urgent && fresh);
        self.send(v, 0, now);
        let top = self.top();
        let p = &mut self.pos[i];
        if p.story.first_sent_ns == 0 { p.story.first_sent_ns = now; }
        (p.story.why, p.story.cause_slot) = (why.to_string(), top);
        p.tries = 1; p.next_ns = now + self.lim.retry_ns; p.sent_ns = now;
        self.dirty = true;
        self.say(json!({"ev": "leaving", "pool": b58(&pool), "why": why, "urgent": urgent, "copies": n, "ready_before": pre, "slot": self.core.top}));
    }
    /// the reasons to leave that need no message of their own, on every tick; `over`: a slot is over, its last prices count
    fn watch(&mut self, now: u64, over: bool) {
        for i in 0..self.pos.len() {
            if self.pos[i].phase != Phase::Open { continue; }
            let p = &self.pos[i];
            let (sl, nl) = (self.core.now_of(&p.side.pool), self.core.now_of(&p.norm.pool));
            let quiet = self.core.top.saturating_sub(sl.map_or(p.last_trade, |l| l.slot).max(p.last_trade));
            let side = self.st(&p.side.pool).map_or(0.0, |s| s.side_price());
            let why = if let Some(s) = &self.stop { Some((s.clone(), false)) }
                else if now.saturating_sub(self.last_msg) > self.lim.silent_ns { Some(("the feed is silent".to_string(), true)) }
                else if self.behind_since > 0 && now.saturating_sub(self.behind_since) > self.lim.silent_ns { Some(("the stream is behind the node".to_string(), true)) }
                else if now.saturating_sub(self.bh.1) > self.lim.bh_max_ns { Some(("no fresh blockhash".to_string(), true)) }
                else if let Some(n) = self.programs.iter().flatten().find(|n| n.contains(REPLACED)) { Some((n.clone(), true)) }
                else if quiet > self.lim.quiet { Some(("10 minutes without a trade".to_string(), false)) }
                else if let Some(n) = nl.filter(|_| over) {
                    if n.slot_q0 > 0.0 && 1.0 - n.sol() * 1e9 / n.slot_q0 > self.lim.dump { Some(("a big sale in the normal pool".to_string(), true)) }
                    else if n.price() > 0.0 && side > 0.0 && (side / n.price() - 1.0).abs() > self.lim.px_gap { Some(("price apart from the normal pool".to_string(), true)) } else { None }
                } else { None };
            if let Some((w, urgent)) = why { if w.starts_with("the feed") || w.starts_with("the stream") { self.pos[i].story.blind = true; } self.leave(i, &w, urgent, now, now); }
        }
    }
    /// the node's newest slot, from the driver's own reading beside the stream
    pub fn node_at(&mut self, slot: u64, now: u64) {
        self.node = (self.node.0.max(slot), now);
        if self.core.top > 0 && slot > self.core.top + self.lim.behind { if self.behind_since == 0 { self.behind_since = now; } } else { self.behind_since = 0; }
    }
    /// transactions of ours that carry money, on their way for more than a second, that the stream has not brought: the node is asked for them
    pub fn unseen(&self, now: u64) -> Vec<[u8; 64]> {
        // first the exits that wait for their proof, and those that did not get it in time
        let first: Vec<[u8; 64]> = self.pos.iter().filter(|p| p.phase != Phase::Done).flat_map(|p| p.proofs.iter().map(|f| f.sig).chain(p.undone.iter().map(|u| u.tx.sig)).chain(p.claims.iter().map(|c| c.0.sig))).collect();
        let mut v: Vec<(u64, [u8; 64])> = self.way.iter().filter(|(_, w)| !w.seen && w.tag != "close accounts" && now > w.at + 1_000_000_000 && now < w.at + 90_000_000_000 && self.pos.iter().any(|p| p.side.pool == w.pool && matches!(p.phase, Phase::Entering | Phase::Leaving | Phase::Selling))).map(|(s, w)| (w.at, *s)).collect();
        v.sort_unstable_by(|a, b| b.cmp(a));
        first.into_iter().chain(v.into_iter().map(|x| x.1)).take(256).collect()
    }
    /// exits that did not get their proof in time: the node is asked for them now and then with its long memory
    pub fn lost(&self) -> Vec<[u8; 64]> { self.pos.iter().filter(|p| p.phase != Phase::Done).flat_map(|p| p.undone.iter().map(|u| u.tx.sig)).take(256).collect() }
    /// the node says this one landed; its amounts follow a moment later (`on_node`), when its block is confirmed. Until then nothing is sent again,
    /// but for 4 seconds at most: a block can be dropped. True: the whole transaction should be fetched
    pub fn landed_hint(&mut self, sig: &[u8; 64], slot: u64, ok: bool, now: u64) -> bool {
        let now = self.clock(now);
        let Some(w) = self.way.get_mut(sig).filter(|w| !w.seen) else { return false };
        if !ok { w.seen = true; let w = w.clone(); self.refusal(&w, None); return false; } // its fee comes into the book with the wallet's own numbers
        let (pool, tag) = (w.pool, w.tag);
        if w.told { return true; }
        w.told = true;
        // (that our ENTRY landed holds no exit back)
        if let Some(p) = self.pos.iter_mut().find(|p| p.side.pool == pool && (tag != "in" || p.phase == Phase::Entering)) { p.next_ns = p.next_ns.max(now + 4_000_000_000); }
        self.say(json!({"ev": "the node says it landed", "pool": b58(&pool), "tag": tag, "slot": slot, "sig": bs58::encode(sig).into_string()}));
        true
    }
    /// when the senders really had it (the driver's clock)
    pub fn sent_at(&mut self, sig: &[u8; 64], ns: u64) {
        let Some(w) = self.way.get(sig).filter(|w| matches!(w.tag, "out" | "withdraw" | "sell" | "sell rest")) else { return };
        let (pool, wave) = (w.pool, w.wave);
        if wave > 0 { return; }
        if let Some(p) = self.pos.iter_mut().find(|p| p.side.pool == pool) { let x = &mut p.story; x.first_sent_ns = if x.sent_real { x.first_sent_ns.min(ns) } else { ns }; x.sent_real = true; }
    }
    /// time: retries, silence, the prepared exit
    pub fn tick(&mut self, now: u64) {
        let now = self.clock(now);
        #[cfg(test)]
        if self.boom { panic!("a fault put here by the test"); }
        self.freshest(now);
        self.unproven(now);
        self.watch(now, false);
        for i in 0..self.pos.len() {
            let p = &self.pos[i];
            match p.phase {
                Phase::Entering => {
                    if p.tries < self.lim.tries_in { if now >= p.next_ns { self.try_enter(i, now); } }
                    else if now > p.until_ns { let p = &mut self.pos[i]; p.phase = Phase::Done; p.story.summed = now.saturating_sub(self.last_msg) <= self.lim.silent_ns && self.behind_since == 0; let v = json!({"ev": "not entered: no try landed", "pool": b58(&p.side.pool), "flow": p.flow}); self.realized += p.flow; p.story.booked += p.flow; p.flow = 0; self.dirty = true; self.say(v); }
                }
                Phase::Open => {
                    // the prepared exit follows the pool and the blockhash: at the operator's withdrawal it only has to be handed over
                    let Some(s) = self.st(&p.side.pool) else { continue };
                    let nl = self.core.now_of(&p.norm.pool).map_or(0, |l| l.base);
                    let key = (s.base, s.eff(), nl, self.bh.0);
                    if key != p.ready_key && now.saturating_sub(p.ready_ns) >= 100_000_000 { let v = self.compose(i, 0, true); let p = &mut self.pos[i]; p.ready = v; p.ready_key = key; p.ready_ns = now; }
                }
                Phase::Leaving | Phase::Selling => if now >= p.next_ns {
                    if p.phase == Phase::Selling { // a rest that is worth less than its own transaction stays where it is
                        if p.coins == 0 { continue; } // out and sold, as far as we saw: the wallet's word closes it (`shows`), and `unproven` has the time
                        let Some(n) = self.core.now_of(&p.norm.pool) else { self.pos[i].next_ns = now + 5_000_000_000; continue }; // its price is not known yet
                        if self.too_few(n.st().sell_out(p.coins).unwrap_or(0)) { continue; }
                    }
                    let (w, urgent, pool, tag) = (p.tries, p.urgent, p.side.pool, p.phase.s());
                    let v = self.with_second(w % 2 == 1, now, |s| s.compose(i, w.min(9), urgent));
                    let n = v.len();
                    self.send(v, w, now);
                    let step = if self.pos[i].refused >= REFUSED { self.pace(i, now) } else { self.lim.retry_ns * match w { 0..=20 => 1, 21..=60 => 5, _ => 25 } };
                    let p = &mut self.pos[i];
                    p.sent_ns = now;
                    p.tries += 1; p.next_ns = now + step;
                    self.turns(i, now, step);
                    if w < 20 || w % 20 == 0 { self.say(json!({"ev": "exit sent again", "pool": b58(&pool), "phase": tag, "wave": w, "copies": n})); }
                },
                // the rent of the emptied accounts (when no old copy of the entry can land any more): cheap, one lane, twice at most, and no harm if it fails
                Phase::Done => if p.swept < 2 && p.opened_ok && p.sent_ns > 0 && now >= p.next_ns.max(p.sent_ns + 5_000_000_000).max(p.until_ns) {
                    let lane = (0..self.lanes.len()).min_by_key(|l| self.lanes[*l].tip).unwrap_or(0);
                    let v: Vec<Out> = self.sign("close accounts", p.side.pool, lane, &plan::sweep_ixs(&p.me, p.coins == 0, &self.pay(lane, plan::CU_SWEEP, 0, false))).into_iter().collect();
                    self.send(v, 0, now);
                    let p = &mut self.pos[i]; p.swept += 1; p.next_ns = now + 40_000_000_000;
                },
            }
        }
        self.loss_limit();
        // still in, long after he left (the stream's news of our landing had half a minute to come): do not wait for the landing to stop the test
        let late = self.lim.max_exit_slots.saturating_add(150);
        if let Some(x) = self.pos.iter().find(|p| p.phase != Phase::Done && p.lp > 0 && p.story.his_slot > 0 && self.top() - p.story.his_slot.min(self.top()) > late).map(|p| format!("deposit {} is still in, {} slots after the operator's withdrawal (the limit is {})", p.story.n, self.top() - p.story.his_slot, self.lim.max_exit_slots)) { self.trip_for(&x); }
        if self.stop.is_none() && self.used >= self.lim.max_deposits && self.open_count() == 0 { let w = format!("all {} deposits of this test are done", self.lim.max_deposits); self.halt(&w); }
    }

    // ------------------------------------------------------------------------------------------------------------ the record
    /// deposits that are over and whose transactions should now be read from the chain: every copy has landed or died
    pub fn to_settle(&mut self, now: u64) -> Vec<Story> {
        let now = self.clock(now);
        let wait = if self.stop.is_some() { 5_000_000_000 } else { 20_000_000_000 };
        let mut v = Vec::new();
        for p in self.pos.iter_mut().filter(|p| p.phase == Phase::Done && p.settle == 0 && p.sent_ns > 0 && (p.swept > 0 || !p.opened_ok)) {
            if now > p.sent_ns + wait && now > p.next_ns.saturating_sub(35_000_000_000) { p.settle = 1; v.push(p.story.clone()); }
        }
        v
    }
    /// not finished with the records yet
    pub fn settling(&self) -> bool { !self.unsettled.is_empty() || self.pos.iter().any(|p| p.phase == Phase::Done && p.settle < 2 && p.sent_ns > 0) }
    /// the wallet's own transactions of a deposit that is over (None: they could not be read)
    pub fn settled(&mut self, pool: Pk, r: Option<Settled>) {
        let i = self.pos.iter().position(|p| p.side.pool == pool && p.phase == Phase::Done && p.settle == 1);
        let k = self.unsettled.iter().position(|x| x.pool == b58(&pool));
        let mut x = match (i, k) { (Some(i), _) => { self.pos[i].settle = 2; self.pos[i].story.clone() } (None, Some(k)) => self.unsettled.remove(k), _ => return };
        self.dirty = true;
        match r {
            Some(r) if r.in_slot == 0 && x.in_slot == 0 => { // nothing ever went in: it is not a deposit
                self.realized += r.change - x.booked;
                // a node's history can lag: the wallet itself must show it too, twice, before the deposit is given back (`reconcile`)
                self.back.push((pool, self.top().max(x.decided + 200), 0));
                self.say(json!({"ev": "no entry landed, as far as the nodes' histories go", "pool": x.pool, "deposit": x.n, "cost": -r.change as f64 / 1e9, "used": self.used}));
                if let Some(i) = i { (self.pos[i].story.booked, self.pos[i].story.wallet) = (r.change, Some(r.change)); }
                self.loss_limit();
                return;
            }
            Some(r) => {
                (x.wallet, x.landed, x.failed, x.fees) = (Some(r.change), r.landed, r.failed, r.fees);
                if x.in_slot == 0 { x.in_slot = r.in_slot; }
                if x.out_slot == 0 { (x.out_slot, x.by_node) = (r.out_slot, true); }
                if x.sold_slot == 0 { x.sold_slot = r.sold_slot; }
                self.realized += r.change - x.booked;
                x.booked = r.change;
            }
            None => {
                self.say(json!({"ev": "the wallet's own transactions could not be read", "pool": x.pool, "deposit": x.n}));
                // the program did not see the whole way out either: nobody knows what this deposit brought. It counts as lost, all of it, until the
                // wallet's transactions can be read (they are asked for again at the next start), and the test stops
                if !x.summed {
                    let all = -(x.a as i64);
                    self.realized += all - x.booked;
                    x.booked = all;
                    self.trip_for(&format!("the result of deposit {} is not known: it is counted as a loss of the whole {} SOL", x.n, x.a as f64 / 1e9));
                    self.unsettled.push(x.clone());
                }
            }
        }
        let v = x.line();
        self.say(json!({"ev": "exit record", "pool": x.pool, "deposit": x.n, "record": v}));
        self.records.push(v);
        let (gain, a) = (x.result(), x.a);
        if let Some(i) = i { self.pos[i].story = x; self.pos[i].swept = 2; self.judge_exit(i); self.drop_limit(i, gain, a); }
        else {
            if x.late().is_some_and(|l| l > self.lim.max_exit_slots) { self.trip_for(&format!("the exit of deposit {} landed {} slots after the operator's withdrawal (the limit is {})", x.n, x.late().unwrap(), self.lim.max_exit_slots)); }
            if (gain as f64) < -self.lim.max_drop * a as f64 { self.trip_for(&format!("deposit {} in pool {} ended {:.1} % down (the limit is {:.1} %)", x.n, x.pool, -100.0 * gain as f64 / a.max(1) as f64, 100.0 * self.lim.max_drop)); }
        }
        self.loss_limit();
    }

    // ------------------------------------------------------------------------------------------------------------ restart
    /// an open deposit found on chain at the start. The core gets the pool as it stands, so that every exit works as before
    /// `high`: the coin's high since the entry, as open.json has it (0: not known, it starts anew)
    pub fn adopt(&mut self, high: f64, coin: Pk, side: Pool, creator: Pk, s: St, lp: u64, coins: u64, flow: i64, slot: u64, facts: Facts, story: Story) {
        self.core.adopt(side.pool, coin, creator, &s, slot);
        self.facts.insert(side.pool, facts);
        self.asked.insert((side.pool, true));
        self.pos.push(Pos { coin, me: Mine::new(self.me, coin, &side), norm: Pool::normal(coin), phase: if lp > 0 { Phase::Open } else { Phase::Selling }, lp, coins, flow, bb_side: 0, bb_make: true, plan: None, price0: 0.0, tries: 0, next_ns: 0, until_ns: 0, why: String::new(), urgent: false, cause_ns: 0, sent_ns: 0,
            opened: slot, last_trade: slot, swept: 0, opened_ok: false, guard: Guard::at(0, high), stuck_ns: 0, wake_ns: 0, wakes: 0, err: None, ready: Vec::new(), ready_key: Default::default(), ready_ns: 0, story, settle: 0, pre_his: None, refused: 0, refused_wave: 0, proofs: Vec::new(), undone: Vec::new(), claims: Vec::new(), look: 0, side });
        self.pos.last_mut().unwrap().opened_ok = true;
        self.dirty = true;
    }
    /// the wallet as ONE whole answer has it: a deposit that is not in it is not there (`looked`)
    #[allow(dead_code)]
    pub fn reconcile(&mut self, held: &[(Pk, u64, u64)], slot: u64, now: u64) -> Vec<Pk> {
        let none: Vec<_> = self.back.iter().filter(|b| !held.iter().any(|h| h.0 == b.0)).map(|b| (b.0, 0, 0, slot)).collect();
        self.looked(&held.iter().map(|h| (h.0, h.1, h.2, slot)).chain(none).collect::<Vec<_>>(), now)
    }
    /// the wallet as the chain has it, against this program's own picture: a transaction of ours the feed never brought. `held`: (pool, provider
    /// tokens, coins, slot) for every open deposit of ours and every pool with our provider tokens, as all nodes together say it (`live::together`);
    /// a pool that is not in it: nobody can say. Two answers in a row must say the same, both newer than our last own transaction. Returns the
    /// pools with a deposit this program does not manage
    pub fn looked(&mut self, held: &[(Pk, u64, u64, u64)], now: u64) -> Vec<Pk> {
        let (now, held) = (self.clock(now), &self.no_dust(held)[..]);
        // a deposit that never landed is given back when the wallet, long after its last transaction could land, has shown twice that it is not there
        let (mut back, mut free) = (std::mem::take(&mut self.back), 0);
        for b in back.iter_mut().filter(|b| b.2 < 2) { let Some(h) = held.iter().find(|h| h.0 == b.0) else { continue }; if h.1 > 0 { (b.1, b.2) = (h.3 + 10, 0); } else if h.3 > b.1 { (b.1, b.2) = (h.3 + 10, b.2 + 1); free += u32::from(b.2 == 2); } }
        self.back = back;
        if free > 0 { self.used = self.used.saturating_sub(free); self.dirty = true; let v = json!({"ev": "the wallet shows it too: a deposit that never landed does not count", "how_many": free, "used": self.used}); self.say(v); }
        self.shows_at(held, now);
        let mut new = Vec::new();
        for h in held.iter().filter(|h| h.3 > self.last_own + 40) {
            match self.pos.iter().find(|p| p.side.pool == h.0 && p.phase != Phase::Done) {
                Some(p) if p.phase != Phase::Entering && (p.lp, p.coins) == (h.1, h.2) => {}
                Some(p) if p.phase == Phase::Entering && h.1 == 0 => {}
                None if h.1 == 0 => {}
                _ => new.push((h.0, h.1, h.2)),
            }
        }
        let at = |pool: &Pk| held.iter().find(|h| h.0 == *pool).map_or(0, |h| h.3);
        let sure: Vec<_> = new.iter().filter(|x| self.doubt.contains(x)).copied().collect();
        self.doubt = new;
        let mut unknown = Vec::new();
        for (pool, lp, coins) in sure {
            let Some(p) = self.pos.iter_mut().find(|p| p.side.pool == pool && p.phase != Phase::Done) else { unknown.push(pool); continue };
            let (old, slot) = ((p.lp, p.coins, p.phase.s()), at(&pool));
            // money moved that we did not see: nobody knows how much, and the book must never call it a gain. What lies in the pool cost the whole
            // stake; the wallet's own transactions will say better, and without them it counts as lost
            if lp != p.lp || coins < p.coins { p.story.dark = true; }
            if lp > p.lp { p.flow = -(p.story.a as i64) + if p.phase == Phase::Entering { p.flow } else { 0 }; }
            if p.story.in_slot == 0 && lp + coins > 0 { p.story.in_slot = slot; }
            (p.lp, p.coins, p.look, p.opened_ok) = (lp, coins, slot, true);
            p.next_ns = now; p.ready.clear(); p.ready_key = Default::default(); p.proofs.clear(); p.undone.clear(); p.claims.clear();
            p.story.blind = true;
            if lp > 0 { if p.phase != Phase::Leaving { p.phase = Phase::Open; } } else if coins > 0 { p.phase = Phase::Selling; if p.why.is_empty() { p.why = "the withdrawal was not seen on the feed".into(); } } else { // what came in was never seen: the sum waits for the wallet's own transactions (`settled`), and nothing new goes in until then
                p.phase = Phase::Done; p.sent_ns = p.sent_ns.max(1); if p.story.why.is_empty() { p.story.why = p.why.clone(); } p.story.closed_at = crate::pkt(now / 1_000_000_000); p.flow = 0; }
            let v = json!({"ev": "put right from the chain", "pool": b58(&pool), "was": format!("{old:?}"), "lp": lp, "coins": coins, "phase": p.phase.s()});
            let (leave, w) = (p.phase == Phase::Open && !p.why.is_empty(), p.why.clone());
            self.dirty = true;
            self.say(v);
            if leave { if let Some(i) = self.pos.iter().position(|p| p.side.pool == pool && p.phase == Phase::Open) { self.pos[i].why.clear(); self.leave(i, &w, true, now, now); } }
        }
        unknown
    }
    /// THE LEDGER (ledger.json): the test's sums over all its starts, the open deposits (the chain is asked at a restart; the file keeps the money
    /// side of the story), and those whose wallet result is still missing
    pub fn state(&self) -> Value {
        let wait: Vec<&Story> = self.pos.iter().filter(|p| p.phase == Phase::Done && p.settle < 2 && p.sent_ns > 0).map(|p| &p.story).chain(self.unsettled.iter()).collect();
        json!({"wallet": b58(&self.me), "realized": self.realized, "deposits": self.used, "begun": self.begun, "stopped_for_good": self.trip, "balance_start": self.balance0, "balance": self.balance,
            "limits": {"deposit_sol": self.lim.a as f64 / 1e9, "max_total_sol": self.lim.total as f64 / 1e9, "max_open": self.lim.max_open, "max_deposits": self.lim.max_deposits, "loss_cap_sol": self.lim.loss_cap as f64 / 1e9, "max_exit_slots": self.lim.max_exit_slots, "max_drop_pct": if self.lim.max_drop.is_finite() { json!(100.0 * self.lim.max_drop) } else { Value::Null }},
            "open": self.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| {
                // as it was before the first exit that nobody has confirmed yet; `since`: what each of those exits left behind (`take_over` asks the
                // chain which of them stand)
                let (lp, coins, flow, story) = p.proofs.first().map_or((p.lp, p.coins, p.flow, p.story.clone()), |f| (f.before.0, f.before.1, f.before.2, Story { sigs: p.story.sigs.clone(), ..f.before.3.clone() }));
                let since: Vec<_> = p.proofs.iter().skip(1).map(|f| (f.before.0, f.before.1, f.before.2)).chain((!p.proofs.is_empty()).then_some((p.lp, p.coins, p.flow))).collect();
                json!({"pool": b58(&p.side.pool), "coin": b58(&p.coin), "lp_mint": b58(&p.side.lp_mint), "phase": p.phase.s(), "lp": lp, "coins": coins, "flow": flow, "since": since, "high": p.guard.hi, "sup": self.core.op(&p.side.pool).map(|o| o.sup_top), "bag": self.core.bags.get(&p.coin), "opened": p.opened, "a": p.plan.map(|e| e.a), "story": story})
            }).collect::<Vec<_>>(),
            "unsettled": wait})
    }
    /// a deposit found in the wallet that the nodes' histories did not know: is it still in the count? (None: it was never in question)
    pub fn found_again(&mut self, pool: &Pk) -> Option<bool> { let k = self.back.iter().position(|b| b.0 == *pool)?; Some(self.back.remove(k).2 < 2) }
    /// has the book been compared with the wallet since our last transaction?
    pub fn compared(&self) -> bool { self.agreed > self.last_own }
    /// THE BOOK AGAINST THE WALLET. `b`: its balance as a node had it at `slot`. With nothing of ours open, moving or unknown, and two answers ten slots
    /// apart that say the same, the wallet holds what the test began with and what its deposits brought. Less than that is money the book does not
    /// know of, whatever the reason: it counts as lost, and the test stops for good. More came in from outside: no gain, only a new start of the count
    pub fn balance_at(&mut self, b: u64, slot: u64) {
        self.balance = Some(b);
        let b0 = *self.balance0.get_or_insert(b) as i64;
        let still = self.unsettled.is_empty() && slot > self.last_own + 40 && self.pos.iter().all(|p| p.phase == Phase::Done && (p.settle == 2 || p.sent_ns == 0));
        match self.calm.filter(|_| still) {
            Some((x, s)) if x == b => if slot < s + 10 { return; },
            _ => { self.calm = still.then_some((b, slot)); return; }
        }
        self.agreed = slot;
        let gap = b as i64 - b0 - self.realized;
        if gap < -GAP {
            self.realized += gap;
            self.trip_for(&format!("the wallet holds {:.4} SOL LESS than this test's book says ({:.4} SOL instead of {:.4}). It is counted as lost. Did you take SOL out? If not, run `lpbot check`", -gap as f64 / 1e9, b as f64 / 1e9, (b as i64 - gap) as f64 / 1e9));
        } else if gap > GAP {
            self.balance0 = Some((b0 + gap) as u64); self.dirty = true;
            self.say(json!({"ev": "the wallet holds more than this test's book says: SOL came in from outside. It is not counted as a gain", "sol": gap as f64 / 1e9}));
        }
    }
    /// the true age of the blockhash we sign with, and which nodes hang behind
    fn hash_line(&self, now: u64) -> String {
        let Some(top) = self.hashes.iter().map(|x| x.slot).max().filter(|t| *t > 0) else { return format!("{:.1} s old", now.saturating_sub(self.bh.1) as f64 / 1e9) };
        let i = self.hashes.iter().position(|x| x.slot == top).unwrap_or(0);
        let age = self.hash_age(&self.hashes[i], now);
        let late: Vec<String> = self.hashes.iter().enumerate().filter(|(k, x)| *k != i && x.slot + 20 < top).map(|(k, x)| if x.slot == 0 { format!("node {} has not answered", k + 1) } else { format!("NODE {} HANGS {} slots behind", k + 1, top - x.slot) }).collect();
        format!("{age} slots old ({:.1} s, dead at 150; from node {}){}{}", (age * SLOT_NS) as f64 / 1e9, i + 1, if age > 60 { " TOO OLD" } else { "" }, late.iter().map(|l| format!(", {l}")).collect::<String>())
    }
    pub fn lines(&self, now: u64) -> Vec<String> {
        let mut o = vec![format!("LIVE wallet {} balance {} | realized {:+.5} SOL (limit -{:.3}) | blockhash {} | {}", b58(&self.me), self.balance.map_or("?".into(), |b| format!("{:.4}", b as f64 / 1e9)), self.realized as f64 / 1e9, self.lim.loss_cap as f64 / 1e9, self.hash_line(now),
            self.stop.as_ref().map_or("running".into(), |s| format!("STOPPING: {s}")))];
        o.push(format!("  THE TEST: {} of {} deposits used, {} open (at most {}), {:.2} SOL in (at most {:.2}){}", self.used, self.lim.max_deposits, self.open_count(), self.lim.max_open, self.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| p.story.a).sum::<u64>() as f64 / 1e9, self.lim.total as f64 / 1e9, self.trip.as_ref().map_or(String::new(), |t| format!(" | STOPPED FOR GOOD: {t}"))));
        for p in self.pos.iter().filter(|p| p.phase != Phase::Done) {
            let (b, q) = self.st(&p.side.pool).map_or((0, 0), |s| s.pays(p.lp));
            let c = self.core.now_of(&p.norm.pool).and_then(|n| n.st().sell_out(q + p.coins)).unwrap_or(0);
            o.push(format!("  DEPOSIT {} {} | {:.4} SOL + coins worth {:.4} SOL, so far {:+.5} SOL | exit prepared {} ms ago", &b58(&p.side.pool)[..8], p.phase.s(), b as f64 / 1e9, c as f64 / 1e9, (p.flow + b as i64 + c as i64) as f64 / 1e9, now.saturating_sub(p.ready_ns) / 1_000_000));
        }
        o
    }
}
