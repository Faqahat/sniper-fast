// THE LIVE SIDE as a state machine without I/O: feed messages and time in, signed transactions out. The driver (live.rs) sends them through the
// engine's senders; the simulator test (program/lpbot-svm) runs them against the real program. Nothing here opens a pool, launches a coin or
// trades back and forth: a coin is bought once (in the deposit's own transaction) and sold once (after the withdrawal).
use crate::eyes::{Core, Kind, Now};
use crate::ev::E;
use crate::feed::Msg;
use crate::guard::{self, Guard};
use crate::ix::{self, Mine, Pool};
use crate::plan::{self, Entry, Pay, St};
use arbx::build;
use arbx::tx::{b58, Pk};
use ed25519_dalek::SigningKey;
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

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
}
impl Default for Lim {
    fn default() -> Lim { Lim { a: 100_000_000, total: 100_000_000, max_open: 1, loss_cap: 50_000_000, keep: 20_000_000, slip_bps: 100, slack_bps: 100, tries_in: 3, cu_price: 100_000, cu_urgent: 500_000, cu_price_max: 2_000_000,
        px_gap: 0.05, dump: 0.10, fall: 0.05, quiet: 2777, silent_ns: 3_000_000_000, bh_max_ns: 12_000_000_000, retry_ns: 400_000_000 } }
}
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
}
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
pub struct Facts { pub no: Vec<String>, pub bb_side: Option<usize>, pub bb_norm: Option<usize> }

pub struct Bot {
    key: SigningKey, pub me: Pk, pub lim: Lim, pub lanes: Vec<Lane>, pub core: Core, pub pos: Vec<Pos>, pub facts: FxHashMap<Pk, Facts>, pub acts: Vec<Act>, pub log: Vec<Value>, pub dirty: bool,
    /// what the programs' deploy slots say (None: not read yet): it stops new deposits, never an exit
    pub programs: Option<Vec<String>>, facts_at: FxHashMap<Pk, u64>,
    pub bh: ([u8; 32], u64), pub last_msg: u64, pub balance: Option<u64>, pub balance0: Option<u64>, pub realized: i64, pub stop: Option<String>, pub asked: rustc_hash::FxHashSet<(Pk, bool)>, pub last_own: u64, doubt: Vec<(Pk, u64, u64)>,
    tips_of: FxHashMap<[u8; 64], u64>, turn: usize,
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

impl Bot {
    pub fn new(key: SigningKey, lim: Lim, lanes: Vec<Lane>, core: Core) -> Bot {
        let me = *key.verifying_key().as_bytes();
        Bot { key, me, lim, lanes, core, pos: Vec::new(), facts: FxHashMap::default(), acts: Vec::new(), log: Vec::new(), dirty: false, programs: None, facts_at: FxHashMap::default(), bh: ([0; 32], 0), last_msg: 0, balance: None, balance0: None, realized: 0, stop: None, asked: Default::default(), last_own: 0, doubt: Vec::new(), tips_of: FxHashMap::default(), turn: 0 }
    }
    /// nothing open and the emptied accounts closed (or given up)
    pub fn idle(&self) -> bool { self.open_count() == 0 && !self.pos.iter().any(|p| p.opened_ok && p.sent_ns > 0 && p.swept == 0) }
    pub fn open_count(&self) -> usize { self.pos.iter().filter(|p| p.phase != Phase::Done).count() }
    fn say(&mut self, v: Value) { self.log.push(v); }
    /// the accounts of a pool as just read
    pub fn took(&mut self, pool: Pk, mut f: Facts, now: u64) {
        let seen = self.facts.get(&pool).and_then(|f| f.bb_side);
        if seen.is_some() { f.bb_side = seen; }
        self.say(json!({"ev": "accounts read", "pool": b58(&pool), "no": f.no}));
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
    fn send(&mut self, v: Vec<Out>) {
        for o in v {
            let tip = self.lanes[o.lane].tip; // the first wave's; the exact one is read back from the transaction by the driver's journal
            if self.tips_of.len() > 20_000 { self.tips_of.clear(); }
            let paid = arbx::tx::parse_wire(&o.raw).map_or(tip, |(t, _)| arbx::send::tip_paid(&t, &self.lanes[o.lane].tips));
            self.tips_of.insert(o.sig, paid);
            self.acts.push(Act::Send(o));
        }
        self.turn += 1;
    }

    // ------------------------------------------------------------------------------------------------------------ messages
    /// one landed (or our own failed) transaction from the feed
    pub fn on_msg(&mut self, m: Msg, now: u64) {
        self.last_msg = now;
        if m.tx.signer == self.me || m.tx.evs.iter().any(|e| matches!(e, E::Lp(l) if l.user == self.me)) { self.mine(&m, now); }
        if !m.ok { return; }
        // the buy-back account a trade in a side pool names: it exists, so ours may name it too
        for e in &m.tx.evs { if let E::Trade(t, _) = e { if let Some(o) = self.core.op(&t.pool) { let coin = o.coin; let f = self.facts.entry(t.pool).or_default(); if f.bb_side.is_none() {
            f.bb_side = (0..8).find(|i| m.keys.contains(&arbx::pda::ata(&ix::buyback(*i), &coin, &arbx::pda::TOKEN_2022))); } } } }
        // the slot before is over: its last prices are judged now, before this transaction changes them
        if m.tx.slot > self.core.top { self.watch(now, true); }
        let top = self.core.top;
        let hot = if self.pos.iter().any(|p| p.phase != Phase::Done) { Some(m.tx.clone()) } else { None };
        self.core.on_tx(m.tx);
        self.heed(now);
        if let Some(t) = hot { self.signs(&t, now); }
        if self.core.top > top { self.core.close_to(self.core.top.saturating_sub(2)); self.heed(now); }
        // a minute after the opening (short rounds are over by then) and once more ten seconds before the decision: is there anything in the
        // accounts, in PumpSwap's own switches or in its version that speaks against it?
        if self.core.top > top { for i in self.core.ops.len().saturating_sub(200)..self.core.ops.len() { let o = &self.core.ops[i]; let w = self.core.k.wait; if o.kind == Kind::Big && o.gone.is_none() && self.core.top >= o.s0 + 280 && self.core.top < o.s0 + w && self.asked.insert((o.pool, self.core.top + 50 >= o.s0 + w)) { let (pool, coin) = (o.pool, o.coin); self.acts.push(Act::Facts { pool, coin }); } } }
    }
    /// what the core saw
    fn heed(&mut self, now: u64) {
        for n in std::mem::take(&mut self.core.now) {
            match n {
                Now::OperatorOut { pool, one_tx, t, .. } => if let Some(i) = self.pos.iter().position(|p| p.side.pool == pool && p.phase != Phase::Done) { self.alarm(i, if one_tx { "operator left and sold in one transaction" } else { "operator left" }, if t > 0 { t } else { now }, now); },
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
    fn mine(&mut self, m: &Msg, now: u64) {
        let tip = self.tips_of.get(&m.tx.sig).copied().unwrap_or(0);
        self.last_own = self.last_own.max(m.tx.slot);
        let pool = m.tx.evs.iter().find_map(|e| match e { E::Lp(l) => Some(l.pool), E::Trade(t, _) => Some(t.pool), _ => None });
        let i = pool.and_then(|p| self.pos.iter().position(|x| x.side.pool == p || (x.norm.pool == p && x.phase != Phase::Done)));
        let cost = if m.tx.signer == self.me { m.fee as i64 + if m.ok { tip as i64 } else { 0 } } else { 0 };
        let Some(i) = i else { self.realized -= cost; if m.ok && !self.tips_of.contains_key(&m.tx.sig) { self.say(json!({"ev": "unknown own transaction", "sig": bs58::encode(m.tx.sig).into_string(), "slot": m.tx.slot})); } return };
        let mut said = Vec::new();
        {
            let me = self.me;
            let p = &mut self.pos[i];
            p.flow -= cost;
            if m.ok { for e in &m.tx.evs { match e {
                E::Lp(l) if l.user == me && l.deposit => { p.lp += l.lp; p.flow -= l.base as i64; p.coins = p.coins.saturating_sub(l.quote); if matches!(p.phase, Phase::Entering | Phase::Done) { p.phase = Phase::Open; p.opened = m.tx.slot; p.last_trade = m.tx.slot; p.tries = 0; p.opened_ok = true; } }
                E::Lp(l) if l.user == me => { p.lp = p.lp.saturating_sub(l.lp); p.flow += l.base as i64; p.coins += l.quote; if p.lp == 0 { p.phase = Phase::Selling; p.tries = 0; p.next_ns = now; } }
                E::Trade(t, _) if t.user == me && t.pool == p.side.pool && !t.buy => { p.flow -= t.base as i64; p.coins += t.user_quote; }
                E::Trade(t, _) if t.user == me && t.pool == p.norm.pool && !t.buy => { p.coins = p.coins.saturating_sub(t.base); p.flow += t.user_quote as i64; }
                _ => {}
            } } }
            if p.phase == Phase::Selling && p.coins == 0 && p.lp == 0 { p.phase = Phase::Done; }
            said.push(json!({"ev": "ours landed", "ok": m.ok, "slot": m.tx.slot, "idx": m.tx.idx, "sig": bs58::encode(m.tx.sig).into_string(), "pool": b58(&p.side.pool), "phase": p.phase.s(), "lp": p.lp, "coins": p.coins, "flow": p.flow, "cost": cost,
                "ms_after_cause": if p.cause_ns > 0 { json!((now.saturating_sub(p.cause_ns)) / 1_000_000) } else { Value::Null }}));
            if p.phase == Phase::Done { said.push(json!({"ev": "deposit closed", "pool": b58(&p.side.pool), "coin": b58(&p.coin), "why": p.why, "gain_lamports": p.flow, "gain": p.flow as f64 / 1e9})); self.realized += p.flow; p.flow = 0; }
        }
        for v in said { self.say(v); }
        self.dirty = true;
        // an entry that landed although we already wanted out
        if self.pos[i].phase == Phase::Open && (self.stop.is_some() || !self.pos[i].why.is_empty()) { let w = if self.pos[i].why.is_empty() { self.stop.clone().unwrap() } else { self.pos[i].why.clone() }; self.pos[i].why.clear(); self.leave(i, &w, true, now, now); }
        if self.realized <= -(self.lim.loss_cap as i64) { self.halt("the run's loss limit"); }
    }
    pub fn halt(&mut self, why: &str) { if self.stop.is_none() { self.stop = Some(why.to_string()); self.say(json!({"ev": "stop", "why": why, "open": self.open_count()})); } }

    // ------------------------------------------------------------------------------------------------------------ in
    fn enter(&mut self, pool: Pk, slot: u64, now: u64) {
        let mut no: Vec<String> = Vec::new();
        let Some(o) = self.core.op(&pool) else { return };
        let (coin, creator) = (o.coin, o.creator);
        if o.kind != Kind::Big { no.push(format!("kind {}", o.kind.s())); }
        if let Some(s) = &self.stop { no.push(format!("stopping: {s}")); }
        if self.open_count() >= self.lim.max_open { no.push(format!("{} deposits open already", self.open_count())); }
        let out: u64 = self.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| p.plan.map_or(self.lim.a, |e| e.a)).sum();
        if out + self.lim.a > self.lim.total { no.push("the total limit".into()); }
        if self.realized <= -(self.lim.loss_cap as i64) { no.push("the run's loss limit".into()); }
        match self.balance { None => no.push("the wallet's balance is not known".into()), Some(b) if b < self.lim.a + self.lim.keep => no.push(format!("the wallet holds {:.4} SOL", b as f64 / 1e9)), _ => {} }
        if now.saturating_sub(self.bh.1) > self.lim.bh_max_ns { no.push("no fresh blockhash".into()); }
        match self.facts.get(&pool) { None => no.push("the pool's accounts were not read".into()), Some(f) if f.bb_norm.is_none() => no.push("the pool's accounts were not read".into()), Some(f) => no.extend(f.no.iter().cloned()) }
        if self.facts_at.get(&pool).is_none_or(|t| now.saturating_sub(*t) > 60_000_000_000) { no.push("the pool's accounts were not read in the last minute".into()); }
        match &self.programs { None => no.push("the programs' versions were not read".into()), Some(v) => no.extend(v.iter().cloned()) }
        let (sp, np) = (self.st(&pool).map_or(0.0, |s| s.side_price()), self.core.now_of(&crate::ix::Pool::normal(coin).pool).map_or(0.0, |l| l.price()));
        if np <= 0.0 || sp <= 0.0 || (sp / np - 1.0).abs() > self.lim.px_gap { no.push("the two pools' prices are apart: it would have to leave at once".into()); }
        if self.pos.iter().any(|p| p.side.pool == pool) { no.push("already used".into()); }
        if self.pos.iter().any(|p| p.coin == coin && p.phase != Phase::Done) { no.push("a deposit with this coin is open".into()); }
        if creator == self.me { no.push("our own wallet opened it".into()); }
        if !no.is_empty() { self.say(json!({"ev": "live: not entered", "pool": b58(&pool), "slot": slot, "no": no})); return; }
        let f = self.facts[&pool].clone();
        let side = Pool::side(pool, coin);
        let price0 = self.st(&pool).map_or(0.0, |s| s.side_price());
        self.pos.push(Pos { coin, me: Mine::new(self.me, coin, &side), norm: Pool::normal(coin), side, phase: Phase::Entering, lp: 0, coins: 0, flow: 0, bb_side: f.bb_side.unwrap_or(0), bb_make: f.bb_side.is_none(), plan: None, price0, tries: 0, next_ns: now, until_ns: 0, why: String::new(), urgent: false,
            cause_ns: now, sent_ns: 0, opened: slot, last_trade: slot, swept: 0, opened_ok: false, guard: Guard::at(slot, np), ready: Vec::new(), ready_key: Default::default(), ready_ns: 0 });
        let i = self.pos.len() - 1;
        self.dirty = true;
        self.try_enter(i, now);
    }
    fn try_enter(&mut self, i: usize, now: u64) {
        let p = &self.pos[i];
        let (pool, coin, tries) = (p.side.pool, p.coin, p.tries);
        let stopping = self.stop.clone();
        let st = self.st(&pool);
        let bad = if let Some(s) = stopping { Some(s) } else if self.core.op(&pool).is_none_or(|o| o.gone.is_some()) { Some("the operator has left".to_string()) } else if now.saturating_sub(self.bh.1) > self.lim.bh_max_ns { Some("no fresh blockhash".into()) }
            else if st.is_none_or(|s| (s.side_price() / p.price0 - 1.0).abs() > 0.03) { Some("the price moved more than 3 % since the decision".into()) } else { None };
        let e = st.and_then(|s| plan::entry(&s, self.lim.a, self.lim.slip_bps, self.lim.slack_bps));
        let (None, Some(e)) = (&bad, e) else {
            let w = bad.unwrap_or_else(|| "no amounts".into());
            self.say(json!({"ev": "entry given up", "pool": b58(&pool), "why": w, "tries": tries}));
            // a copy already sent may still land: `mine` would find the position again and leave at once
            let p = &mut self.pos[i]; p.tries = u32::MAX; p.why = w; if p.sent_ns == 0 { p.phase = Phase::Done; } self.dirty = true;
            return;
        };
        let p = &self.pos[i];
        let v: Vec<Out> = (0..self.lanes.len()).filter_map(|l| self.sign("in", pool, l, &plan::enter_ixs(&p.side, &p.me, &e, ix::buyback(p.bb_side), p.bb_make, &self.pay(l, plan::CU_IN, tries, false)))).collect();
        let n = v.len();
        let p = &mut self.pos[i];
        p.plan = Some(e); p.tries += 1; p.next_ns = now + self.lim.retry_ns; p.sent_ns = now; p.until_ns = self.bh.1 + 45_000_000_000;
        self.say(json!({"ev": "entry sent", "pool": b58(&pool), "try": tries + 1, "copies": n, "bag": self.core.bags.get(&coin), "a": e.a, "buys_with": e.x, "coins": e.coins, "lp": e.lp, "max_base": e.max_base}));
        self.dirty = true;
        self.send(v);
    }

    // ------------------------------------------------------------------------------------------------------------ out
    /// the exit's transactions: joint, withdrawal alone, the sale behind it
    fn compose(&self, i: usize, wave: u32, urgent: bool) -> Vec<Out> {
        let p = &self.pos[i];
        let Some(nl) = self.core.now_of(&p.norm.pool) else { return self.alone(i, wave, urgent) };
        let bb = ix::buyback(self.facts.get(&p.side.pool).and_then(|f| f.bb_norm).unwrap_or(0));
        let fl = |v: u64| -> u64 { let t: &[f64] = if urgent { &FLOOR_FAST } else { &FLOOR_CALM }; ((v as f64 * t[(wave as usize).min(t.len() - 1)]) as u64).max(1) };
        let worth = |c: u64| nl.st().sell_out(c).unwrap_or(0);
        let mut v = Vec::new();
        if p.lp > 0 {
            let q = self.st(&p.side.pool).map_or(0, |s| s.pays(p.lp).1);
            let need = (q as f64 * (1.0 - COIN_MARGIN)) as u64;
            let c = need + p.coins;
            for l in 0..self.lanes.len() {
                if c > 0 { v.extend(self.sign("out", p.side.pool, l, &plan::exit_ixs(&p.side, &p.norm, &p.me, p.lp, need, c, fl(worth(c)), bb, &self.pay(l, plan::CU_OUT, wave, urgent)))); }
                if urgent || wave > 0 {
                    v.extend(self.sign("withdraw", p.side.pool, l, &plan::withdraw_ixs(&p.side, &p.me, p.lp, &self.pay(l, plan::CU_WD, wave, urgent))));
                    if c > 0 { v.extend(self.sign("sell", p.side.pool, l, &plan::sell_ixs(&p.norm, &p.me, c, fl(worth(c)), bb, &self.pay(l, plan::CU_SELL, wave, urgent)))); }
                }
            }
        } else if p.coins > 0 {
            for l in 0..self.lanes.len() { v.extend(self.sign("sell rest", p.side.pool, l, &plan::sell_ixs(&p.norm, &p.me, p.coins, fl(worth(p.coins)), bb, &self.pay(l, plan::CU_SELL, wave, urgent)))); }
        }
        v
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
        self.send(v);
        let p = &mut self.pos[i];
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
                else if now.saturating_sub(self.last_msg) > self.lim.silent_ns { Some(("the feed is silent".to_string(), false)) }
                else if now.saturating_sub(self.bh.1) > self.lim.bh_max_ns { Some(("no fresh blockhash".to_string(), false)) }
                else if quiet > self.lim.quiet { Some(("10 minutes without a trade".to_string(), false)) }
                else if let Some(n) = nl.filter(|_| over) {
                    if n.slot_q0 > 0.0 && 1.0 - n.sol() * 1e9 / n.slot_q0 > self.lim.dump { Some(("a big sale in the normal pool".to_string(), true)) }
                    else if n.price() > 0.0 && side > 0.0 && (side / n.price() - 1.0).abs() > self.lim.px_gap { Some(("price apart from the normal pool".to_string(), true)) } else { None }
                } else { None };
            if let Some((w, urgent)) = why { self.leave(i, &w, urgent, now, now); }
        }
    }
    /// time: retries, silence, the prepared exit
    pub fn tick(&mut self, now: u64) {
        self.watch(now, false);
        for i in 0..self.pos.len() {
            let p = &self.pos[i];
            match p.phase {
                Phase::Entering => {
                    if p.tries < self.lim.tries_in { if now >= p.next_ns { self.try_enter(i, now); } }
                    else if now > p.until_ns { let p = &mut self.pos[i]; p.phase = Phase::Done; let v = json!({"ev": "not entered: no try landed", "pool": b58(&p.side.pool), "flow": p.flow}); self.realized += p.flow; p.flow = 0; self.dirty = true; self.say(v); }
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
                        let Some(n) = self.core.now_of(&p.norm.pool) else { self.pos[i].next_ns = now + 5_000_000_000; continue }; // its price is not known yet
                        let worth = n.st().sell_out(p.coins).unwrap_or(0);
                        let cost = 10_000 + self.lanes.iter().map(|l| l.tip).min().unwrap_or(0);
                        if worth < cost { let p = &mut self.pos[i]; p.phase = Phase::Done; self.realized += p.flow; let v = json!({"ev": "deposit closed", "pool": b58(&p.side.pool), "coin": b58(&p.coin), "why": p.why, "gain_lamports": p.flow, "gain": p.flow as f64 / 1e9, "coins_left": p.coins, "coins_left_worth": worth}); p.flow = 0; self.dirty = true; self.say(v); continue; }
                    }
                    let (w, urgent, pool, tag) = (p.tries, p.urgent, p.side.pool, p.phase.s());
                    let v = self.compose(i, w.min(9), urgent);
                    let n = v.len();
                    self.send(v);
                    let p = &mut self.pos[i];
                    p.tries += 1; p.next_ns = now + self.lim.retry_ns * match w { 0..=20 => 1, 21..=60 => 5, _ => 100 };
                    if w < 20 || w % 20 == 0 { self.say(json!({"ev": "exit sent again", "pool": b58(&pool), "phase": tag, "wave": w, "copies": n})); }
                },
                // the rent of the emptied accounts (when no old copy of the entry can land any more): cheap, one lane, twice at most, and no harm if it fails
                Phase::Done => if p.swept < 2 && p.opened_ok && p.sent_ns > 0 && now >= p.next_ns.max(p.sent_ns + 5_000_000_000).max(p.until_ns) {
                    let lane = (0..self.lanes.len()).min_by_key(|l| self.lanes[*l].tip).unwrap_or(0);
                    let v: Vec<Out> = self.sign("close accounts", p.side.pool, lane, &plan::sweep_ixs(&p.me, p.coins == 0, &self.pay(lane, plan::CU_SWEEP, 0, false))).into_iter().collect();
                    self.send(v);
                    let p = &mut self.pos[i]; p.swept += 1; p.next_ns = now + 40_000_000_000;
                },
            }
        }
        if self.realized <= -(self.lim.loss_cap as i64) { self.halt("the run's loss limit"); }
    }

    // ------------------------------------------------------------------------------------------------------------ restart
    /// an open deposit found on chain at the start. The core gets the pool as it stands, so that every exit works as before
    /// `high`: the coin's high since the entry, as open.json has it (0: not known, it starts anew)
    pub fn adopt(&mut self, high: f64, coin: Pk, side: Pool, creator: Pk, s: St, lp: u64, coins: u64, flow: i64, slot: u64, facts: Facts) {
        self.core.adopt(side.pool, coin, creator, &s, slot);
        self.facts.insert(side.pool, facts);
        self.asked.insert((side.pool, true));
        self.pos.push(Pos { coin, me: Mine::new(self.me, coin, &side), norm: Pool::normal(coin), phase: if lp > 0 { Phase::Open } else { Phase::Selling }, lp, coins, flow, bb_side: 0, bb_make: true, plan: None, price0: 0.0, tries: 0, next_ns: 0, until_ns: 0, why: String::new(), urgent: false, cause_ns: 0, sent_ns: 0,
            opened: slot, last_trade: slot, swept: 0, opened_ok: false, guard: Guard::at(0, high), ready: Vec::new(), ready_key: Default::default(), ready_ns: 0, side });
        self.pos.last_mut().unwrap().opened_ok = true;
        self.dirty = true;
    }
    /// the wallet as the chain has it (every half minute), against this program's own picture: a transaction of ours the feed never brought.
    /// `held`: (pool, provider tokens, coins) for every open deposit of ours and every pool with our provider tokens. Two answers in a row must
    /// say the same, both newer than our last own transaction. Returns the pools with a deposit this program does not manage
    pub fn reconcile(&mut self, held: &[(Pk, u64, u64)], slot: u64, now: u64) -> Vec<Pk> {
        if slot <= self.last_own + 40 { self.doubt.clear(); return Vec::new(); }
        let mut new = Vec::new();
        for h in held {
            match self.pos.iter().find(|p| p.side.pool == h.0 && p.phase != Phase::Done) {
                Some(p) if p.phase != Phase::Entering && (p.lp, p.coins) == (h.1, h.2) => {}
                Some(p) if p.phase == Phase::Entering && h.1 == 0 => {}
                None if h.1 == 0 => {}
                _ => new.push(*h),
            }
        }
        let sure: Vec<_> = new.iter().filter(|x| self.doubt.contains(x)).copied().collect();
        self.doubt = new;
        let mut unknown = Vec::new();
        for (pool, lp, coins) in sure {
            let Some(p) = self.pos.iter_mut().find(|p| p.side.pool == pool && p.phase != Phase::Done) else { unknown.push(pool); continue };
            let old = (p.lp, p.coins, p.phase.s());
            (p.lp, p.coins, p.opened_ok) = (lp, coins, true);
            p.next_ns = now; p.ready.clear(); p.ready_key = Default::default();
            if lp > 0 { if p.phase != Phase::Leaving { p.phase = Phase::Open; } } else if coins > 0 { p.phase = Phase::Selling; if p.why.is_empty() { p.why = "the withdrawal was not seen on the feed".into(); } } else { p.phase = Phase::Done; self.realized += p.flow; p.flow = 0; }
            let v = json!({"ev": "put right from the chain", "pool": b58(&pool), "was": format!("{old:?}"), "lp": lp, "coins": coins, "phase": p.phase.s()});
            let (leave, w) = (p.phase == Phase::Open && !p.why.is_empty(), p.why.clone());
            self.dirty = true;
            self.say(v);
            if leave { if let Some(i) = self.pos.iter().position(|p| p.side.pool == pool && p.phase == Phase::Open) { self.pos[i].why.clear(); self.leave(i, &w, true, now, now); } }
        }
        unknown
    }
    /// the open deposits for open.json (the chain is asked at a restart; this file only keeps the money side of the story)
    pub fn state(&self) -> Value {
        json!({"realized": self.realized, "open": self.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| json!({"pool": b58(&p.side.pool), "coin": b58(&p.coin), "lp_mint": b58(&p.side.lp_mint), "phase": p.phase.s(), "lp": p.lp, "coins": p.coins, "flow": p.flow, "high": p.guard.hi, "bag": self.core.bags.get(&p.coin), "opened": p.opened, "a": p.plan.map(|e| e.a)})).collect::<Vec<_>>()})
    }
    pub fn lines(&self, now: u64) -> Vec<String> {
        let mut o = vec![format!("LIVE wallet {} balance {} | realized {:+.5} SOL (limit -{:.3}) | blockhash {} ms old | {}", b58(&self.me), self.balance.map_or("?".into(), |b| format!("{:.4}", b as f64 / 1e9)), self.realized as f64 / 1e9, self.lim.loss_cap as f64 / 1e9, now.saturating_sub(self.bh.1) / 1_000_000,
            self.stop.as_ref().map_or("running".into(), |s| format!("STOPPING: {s}")))];
        for p in self.pos.iter().filter(|p| p.phase != Phase::Done) {
            let (b, q) = self.st(&p.side.pool).map_or((0, 0), |s| s.pays(p.lp));
            let c = self.core.now_of(&p.norm.pool).and_then(|n| n.st().sell_out(q + p.coins)).unwrap_or(0);
            o.push(format!("  DEPOSIT {} {} | {:.4} SOL + coins worth {:.4} SOL, so far {:+.5} SOL | exit prepared {} ms ago", &b58(&p.side.pool)[..8], p.phase.s(), b as f64 / 1e9, c as f64 / 1e9, (p.flow + b as i64 + c as i64) as f64 / 1e9, now.saturating_sub(p.ready_ns) / 1_000_000));
        }
        o
    }
}
