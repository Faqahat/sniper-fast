// LPBOT's eyes: the operators' side pools (base = wSOL, quote = a pump.fun coin), each coin's normal pool, the frozen entry rule, a paper
// deposit with the exits a live deposit would have. Pure: no I/O, no clock, no send. The tape replay and the live feed drive it the same way:
// `on_tx` when a transaction arrives, `close_to(slot)` when a slot is known to be over.
use crate::ev::{self, Tx, E};
use crate::guard::{self, Guard};
use crate::rule::{self, Path, Ref};
use arbx::gd;
use arbx::tx::{b58, Pk};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Cfg {
    /// SOL of one paper deposit
    pub a: f64,
    /// THE FROZEN RULE (slots of 0.216 s): decide this long after the opening, fees of the last `wait` slots, normal pool at least this deep,
    /// a trade in the last `silent` slots, out after `quiet` slots without a trade
    pub wait: u64, pub fee_min: f64, pub ref_min: f64, pub silent: u64, pub quiet: u64, pub open_min: f64, pub track_min: f64,
    /// CLOCK POOLS are never entered. One sign is enough: opened with less than `open_min` (164 of 164 on 19 tapes); fewer than `clock_gap`
    /// slots after the coin's graduation (they: 0 to 128; the 84 good deposits: two at 1,962 and 4,800, all others above 134,000); more than
    /// `clock_users` wallets in the first 5 minutes in a pool under `crowd_open` SOL (they: median 126; the good ones of that size: at most 83)
    pub clock_gap: u64, pub clock_users: usize, pub crowd_open: f64,
    /// a coin whose graduation is older than this (or was not seen at all) is logged with its own mark and never entered
    pub old: u64,
    /// slots from a decision to the landed deposit, from an exit's cause to the landed withdrawal
    pub lag_in: u64, pub lag_out: u64,
    /// safety exits: price of the pool against the normal pool; share of the normal pool's SOL sold away in one slot; the coin this far under its
    /// high since the entry
    pub px_gap: f64, pub dump: f64, pub fall: f64,
    /// the frozen rule's result of every pool at the end of a tape (hindsight)
    pub hindsight: bool,
    /// OLDER COINS (graduation more than `old` slots ago, or never seen) may be entered like any other. False = they stay on paper
    pub allow_old: bool,
}
impl Default for Cfg {
    fn default() -> Cfg { Cfg { a: 4.0, wait: 1388, fee_min: 0.0005, ref_min: 2000.0, silent: 280, quiet: 2777, open_min: 300.0, track_min: 200.0, clock_gap: 5_000, clock_users: 99, crowd_open: 1000.0, old: 400_000,
        lag_in: 3, lag_out: 2, px_gap: 0.05, dump: 0.10, fall: 0.05, hindsight: true, allow_old: false } }
}

/// the last known state of any PumpSwap pool
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Last { pub slot: u64, pub idx: u32, pub base: u64, pub quote: u64, pub virt: i64, pub lp: u64, pub proto: u64, pub cr: u64, pub coin_creator: Pk, pub slot_q0: f64 }
impl Last {
    pub fn sol(&self) -> f64 { (self.quote as f64 + self.virt as f64) / 1e9 }
    /// SOL per coin (coins have 6 decimals)
    pub fn price(&self) -> f64 { if self.base == 0 { 0.0 } else { self.sol() / (self.base as f64 / 1e6) } }
    /// a negative virtual part = fees that wait in the vault and do not count for the price
    pub fn st(&self) -> gd::PoolSt { gd::PoolSt { base: self.base, quote: self.quote.saturating_sub(self.virt.min(0).unsigned_abs()), vq: self.virt.max(0) as u64, lp: self.lp, proto: self.proto, cr: self.cr } }
    /// SOL for `coins` (raw) after every fee; what the pool cannot pay is lost
    pub fn sell(&self, coins: f64) -> f64 { if coins < 1.0 { return 0.0; } self.st().sell_out(coins as u64).map_or(self.quote as f64 / 1e9 * 0.99, |q| q as f64 / 1e9) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { Big, Clock, Old, NoNormal }
impl Kind { pub fn s(self) -> &'static str { match self { Kind::Big => "BIG", Kind::Clock => "CLOCK", Kind::Old => "OLD-COIN", Kind::NoNormal => "NO-NORMAL-POOL" } } }

/// the operator's exit
#[derive(Clone, Debug)]
pub struct Gone { pub slot: u64, pub idx: u32, pub sig: [u8; 64], pub share: f64, pub one_tx: bool, pub dump_gap: Option<u64>, pub p_before: f64, pub pool_p: f64, pub g: f64, pub last_trade: u64 }

#[derive(Clone, Debug)]
pub struct Paper { pub slot: u64, pub a: f64, pub v: f64, pub s0: f64, pub p0: f64, pub g0: f64, pub exit: Option<(u64, &'static str)>, pub done: bool, pub low: f64, pub guard: Guard,
    /// the safety rules that fired, each once: (slot, rule, what leaving then would have brought)
    pub signs: Vec<(u64, &'static str, f64)> }

#[derive(Clone, Debug)]
pub struct Op {
    pub pool: Pk, pub coin: Pk, pub creator: Pk, pub s0: u64, pub open: f64, pub norm: Pk,
    pub path: Path, pub sup: u64, pub sup_top: u64, pub users: FxHashSet<Pk>, pub kind: Kind, pub why_kind: String, pub entered: bool, pub gone: Option<Gone>, pub paper: Option<Paper>, pub last_trade: u64, pub ended: bool, pub deposits: u32, pub withdrawals: u32,
    pub base: u64, pub quote: u64, pub virt: i64, pub vol: f64,
    /// the pool's first journal line, kept back for an operator of short rounds; after the decision only the last state is kept (live)
    pub held: Option<Value>, pub thin: bool, pub sup_at: (u64, u32),
    /// the provider tokens taken out so far: as the transactions arrived, and in block order
    pub out_now: Outs, pub out: Outs,
    /// slots from the coin's graduation to this pool's opening (None: the graduation was not seen)
    pub age: Option<u64>,
}
/// WHAT HAS LEFT A POOL of the money it was opened with. A stranger who takes out what he had put in himself (we too) does not count; everything the
/// operator's own wallet takes out does
#[derive(Clone, Debug, Default)]
pub struct Outs { pub sum: u64, put: FxHashMap<Pk, u64> }
impl Outs {
    fn lp(&mut self, l: &ev::Lp, creator: &Pk) {
        if l.user == *creator { if !l.deposit { self.sum += l.lp; } return; }
        let p = self.put.entry(l.user).or_default();
        if l.deposit { *p += l.lp; } else { let own = (*p).min(l.lp); *p -= own; self.sum += l.lp - own; }
    }
}
/// a coin's rounds that ended before their decision
#[derive(Clone, Copy, Debug, Default)]
pub struct Rounds { pub n: u32, pub fresh: u32, pub slots: u64, pub fees: f64, pub operator: Pk }
impl Op {
    fn price(&self) -> f64 { let t = self.quote as f64 + self.virt as f64; if t <= 0.0 { 0.0 } else { (self.base as f64 / 1e9) / (t / 1e6) } }
    fn g(&self) -> f64 { self.path.g.last().copied().unwrap_or(0.0) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tm { Decide, Enter, Minute, Exit, Safe, EndWatch }

/// what the live side must act on at once, before the slot is over
#[derive(Clone, Debug, PartialEq)]
pub enum Now { OperatorOut { pool: Pk, slot: u64, idx: u32, share: f64, one_tx: bool, t: u64 }, Enter { pool: Pk, slot: u64 }, Leave { pool: Pk, slot: u64, why: &'static str } }

#[derive(Default, Debug, Clone)]
pub struct Cnt { pub txs: u64, pub trades: u64, pub creates: u64, pub deposits: u64, pub withdrawals: u64, pub late: u64, pub ops: u64, pub decisions: u64, pub entered: u64, pub breaks: u64, pub old_paper: u64, pub stale: u64, pub short: u64 }

pub struct Core {
    pub k: Cfg, pub n: Cnt, pub last: FxHashMap<Pk, Last>, pub grads: FxHashMap<Pk, (Pk, u64)>, pub ops: Vec<Op>, by_pool: FxHashMap<Pk, usize>, pub refs: FxHashMap<Pk, Ref>, norm_of: FxHashMap<Pk, Pk>,
    /// the operators' equal bags, coin by coin (raw units)
    pub bags: FxHashMap<Pk, u64>,
    /// followed pools as the last transaction ARRIVED left them (`last` waits until a slot is over), and a side pool's provider tokens
    near: FxHashMap<Pk, Last>, near_sup: FxHashMap<Pk, u64>,
    buf: BTreeMap<u64, Vec<Tx>>, timers: BTreeMap<(u64, Tm), Vec<usize>>, pub closed: u64, pub top: u64, pub smax: u64, pub out: Vec<Value>, pub now: Vec<Now>, open: Vec<usize>, watch: Vec<usize>, pub bt: u64, pub rounds: FxHashMap<Pk, Rounds>, rounds_at: u64, pruned_at: u64,
    /// the slot since which the stream has been watched without a hole (a hole: `HOLE` slots without any transaction)
    pub since: u64,
    /// coins for which the chain has no normal pool (only asked with `allow_old`)
    pub no_normal: FxHashSet<Pk>,
}
/// about five seconds: PumpSwap is in every block, so nothing at all for that long is our stream, not the market
pub const HOLE: u64 = 25;
/// HE LEAVES IN PARTS: he has left as soon as all withdrawals together pass this share of the most provider tokens the pool ever had. On the 19
/// tapes the first withdrawal of 584 operators took 99.9 % and none had taken out anything before; strangers together at most 0.2 %
pub const PARTS: f64 = 0.10;
fn k8(k: &Pk) -> String { b58(k) }
fn r(x: f64, d: i32) -> f64 { let m = 10f64.powi(d); (x * m).round() / m }

impl Core {
    pub fn new(k: Cfg) -> Core { Core { k, n: Cnt::default(), last: FxHashMap::default(), grads: FxHashMap::default(), ops: Vec::new(), by_pool: FxHashMap::default(), refs: FxHashMap::default(), norm_of: FxHashMap::default(),
        bags: FxHashMap::default(), near: FxHashMap::default(), near_sup: FxHashMap::default(), buf: BTreeMap::new(), timers: BTreeMap::new(), closed: 0, top: 0, smax: 0, out: Vec::new(), now: Vec::new(), open: Vec::new(), watch: Vec::new(), bt: 0, rounds: FxHashMap::default(), rounds_at: 0, pruned_at: 0, since: 0, no_normal: FxHashSet::default() } }
    pub fn op(&self, pool: &Pk) -> Option<&Op> { self.by_pool.get(pool).map(|i| &self.ops[*i]) }
    pub fn normal(&self, o: &Op) -> Option<&Last> { self.last.get(&o.norm) }
    /// a pool as of the last transaction that arrived
    pub fn now_of(&self, pool: &Pk) -> Option<Last> { match (self.near.get(pool), self.last.get(pool)) { (Some(n), Some(l)) => Some(if (n.slot, n.idx) >= (l.slot, l.idx) { *n } else { *l }), (n, l) => n.or(l).copied() } }
    pub fn sup_now(&self, pool: &Pk) -> Option<u64> { self.near_sup.get(pool).copied().or_else(|| self.op(pool).map(|o| o.sup)) }
    fn arrive(&mut self, tx: &Tx) {
        for e in &tx.evs {
            let (pool, side) = match e { E::Trade(t, _) => (t.pool, false), E::Lp(l) => (l.pool, true), E::Create(c, _) => (c.pool, c.base_mint == *gd::WSOL) };
            if !(side && matches!(e, E::Create(..)) || self.near_sup.contains_key(&pool) || self.norm_of.contains_key(&pool)) { continue; }
            let old = self.now_of(&pool).unwrap_or_default();
            if (tx.slot, tx.idx) < (old.slot, old.idx) { continue; }
            let n = match e {
                E::Trade(t, _) => { let a = t.after(); Last { slot: tx.slot, idx: tx.idx, base: a.base, quote: a.quote, virt: t.virt, lp: t.lp_bps, proto: t.proto_bps, cr: t.cr_bps, coin_creator: t.coin_creator, slot_q0: if old.slot != tx.slot { ev::sides(t).q0 } else { old.slot_q0 } } }
                E::Lp(l) => {
                    let s = |x: u64, y: u64| if l.deposit { x.saturating_add(y) } else { x.saturating_sub(y) };
                    if let Some(x) = self.near_sup.get_mut(&pool) { *x = s(l.supply, l.lp); }
                    Last { slot: tx.slot, idx: tx.idx, base: s(l.pool_base, l.base), quote: s(l.pool_quote, l.quote), slot_q0: if old.slot != tx.slot { l.pool_quote as f64 + old.virt as f64 } else { old.slot_q0 }, ..old }
                }
                E::Create(c, liq) => { self.near_sup.insert(pool, *liq); Last { slot: tx.slot, idx: tx.idx, base: c.base, quote: c.quote, lp: 25, proto: 5, ..Default::default() } }
            };
            self.near.insert(pool, n);
        }
    }

    /// a landed transaction, on arrival. The operator's withdrawal is reported here, before its slot is over
    pub fn on_tx(&mut self, tx: Tx) {
        self.n.txs += 1;
        if self.top == 0 || tx.slot > self.top + HOLE { self.since = tx.slot; }
        self.top = self.top.max(tx.slot);
        if !self.k.hindsight { self.arrive(&tx); }
        for e in &tx.evs {
            if let E::Lp(l) = e { if let Some(i) = self.by_pool.get(&l.pool).copied() {
                let by = self.ops[i].creator;
                self.ops[i].out_now.lp(l, &by);
                let o = &self.ops[i];
                // more than half of all provider tokens in one go, or the withdrawals together pass `PARTS`
                if o.gone.is_none() && !l.deposit && (l.lp as f64 > 0.5 * l.supply as f64 || o.out_now.sum as f64 > PARTS * o.sup_top as f64) {
                    let one = self.sells_normal(&tx, o);
                    self.now.push(Now::OperatorOut { pool: l.pool, slot: tx.slot, idx: tx.idx, share: l.lp as f64 / l.supply.max(1) as f64, one_tx: one, t: tx.t });
                }
            } }
        }
        if tx.slot <= self.closed { self.n.late += 1; self.apply(tx); return; }
        self.buf.entry(tx.slot).or_default().push(tx);
    }
    fn sells_normal(&self, tx: &Tx, o: &Op) -> bool { tx.evs.iter().any(|e| matches!(e, E::Trade(t, _) if !t.buy && t.pool == o.norm)) }

    /// every slot up to `s` is over: apply it in block order, then what falls due
    pub fn close_to(&mut self, s: u64) {
        while let Some((&slot, _)) = self.buf.range(..=s).next() {
            let mut v = self.buf.remove(&slot).unwrap();
            v.sort_by_key(|t| t.idx);
            self.due(slot - 1);
            for t in v { self.apply(t); }
            self.slot_end(slot);
            self.closed = self.closed.max(slot);
        }
        self.due(s);
        self.closed = self.closed.max(s);
    }

    fn apply(&mut self, tx: Tx) {
        self.bt = self.bt.max(tx.bt);
        for e in &tx.evs {
            match e {
                E::Trade(t, f) => self.trade(&tx, t, *f),
                E::Create(c, liq) => self.create(&tx, c, *liq),
                E::Lp(l) => self.lp(&tx, l),
            }
        }
        self.signs(&tx);
    }
    /// the first signs of a dump, for the open paper deposits
    fn signs(&mut self, tx: &Tx) {
        let (fall, lag) = (self.k.fall, self.k.lag_out);
        for i in self.open.clone() {
            let o = &mut self.ops[i];
            let Some(p) = o.paper.as_mut().filter(|p| p.exit.is_none()) else { continue };
            let Some(l) = self.last.get(&o.norm) else { continue };
            let (fell, bag) = guard::signs(tx, &o.norm, self.bags.get(&o.coin).copied(), l.price(), fall, &mut p.guard);
            for (hit, why) in [(bag, guard::BAG), (fell, guard::FELL)] { if hit { self.sign(i, tx.slot, why, lag); } }
        }
    }
    /// a safety rule fired (each counts once a deposit)
    fn sign(&mut self, i: usize, s: u64, why: &'static str, lag: u64) {
        let np = self.last.get(&self.ops[i].norm).map_or(0.0, |l| l.price());
        let o = &mut self.ops[i];
        let p = o.paper.as_mut().unwrap();
        if p.signs.iter().any(|x| x.1 == why) { return; }
        p.signs.push((s, why, f64::NAN));
        let hi = p.guard.hi;
        self.now.push(Now::Leave { pool: o.pool, slot: s, why });
        self.out.push(json!({"ev": "sign", "slot": s, "pool": k8(&o.pool), "coin": k8(&o.coin), "why": why, "price": np, "high": hi, "under_high": if hi > 0.0 { json!(r(1.0 - np / hi, 4)) } else { Value::Null }}));
        self.timer(s + lag, Tm::Safe, i);
    }
    fn trade(&mut self, tx: &Tx, t: &arbx::pool::Trade, f: f64) {
        self.n.trades += 1;
        self.smax = self.smax.max(tx.slot);
        let sd = ev::sides(t);
        let a = t.after();
        let l = self.last.entry(t.pool).or_default();
        // a transaction that a second connection brings late must not put an old state over a newer one
        if (tx.slot, tx.idx) < (l.slot, l.idx) { self.n.stale += 1; return; }
        if l.slot != tx.slot { l.slot_q0 = sd.q0; }
        *l = Last { slot: tx.slot, idx: tx.idx, base: a.base, quote: a.quote, virt: t.virt, lp: t.lp_bps, proto: t.proto_bps, cr: t.cr_bps, coin_creator: t.coin_creator, slot_q0: l.slot_q0 };
        if let Some(coin) = self.norm_of.get(&t.pool) {
            let h = self.refs.entry(*coin).or_default();
            let row = (tx.slot, sd.q1 / 1e9, (sd.q1 / 1e9) / (sd.b1 / 1e6));
            match h.last_mut() { Some(x) if x.0 == tx.slot => *x = row, _ => h.push(row) }
            if !self.k.hindsight && h.len() > 4_096 { h.drain(..2_048); }
        }
        let Some(&i) = self.by_pool.get(&t.pool) else { return };
        let k = &self.k;
        let o = &mut self.ops[i];
        if o.path.s.is_empty() { o.path.f = f; }
        if tx.slot <= o.s0 + k.wait { o.users.insert(t.user); }
        let p = &mut o.path;
        // the state before this trade replaces the last one: deposits, withdrawals and fee sweeps in between are in it
        if let Some(x) = p.sol.last_mut() { if (*x / (sd.b0 / 1e9) - 1.0).abs() > 1e-6 && o.gone.is_none() && (o.base != t.pool_base) { self.n.breaks += 1; } *x = sd.b0 / 1e9; *p.tok.last_mut().unwrap() = sd.q0 / 1e6; }
        let g = p.g.last().copied().unwrap_or(0.0) + ((sd.b1 * sd.q1).max(1.0) / (sd.b0 * sd.q0).max(1.0)).ln() / 2.0;
        p.n += 1;
        if p.s.last() == Some(&tx.slot) { let j = p.s.len() - 1; p.sol[j] = sd.b1 / 1e9; p.tok[j] = sd.q1 / 1e6; p.g[j] = g; }
        else { if o.thin { p.s.clear(); p.sol.clear(); p.tok.clear(); p.g.clear(); } p.s.push(tx.slot); p.sol.push(sd.b1 / 1e9); p.tok.push(sd.q1 / 1e6); p.g.push(g); }
        (o.base, o.quote, o.virt) = (a.base, a.quote, t.virt);
        o.vol += t.base as f64 / 1e9;
        o.last_trade = tx.slot;
    }
    fn create(&mut self, tx: &Tx, c: &gd::CreatePool, liq: u64) {
        self.n.creates += 1;
        self.smax = self.smax.max(tx.slot);
        if c.quote_mint == *gd::WSOL && c.quote > 50_000_000_000 {
            // anybody can open a coin / SOL pool of his own. With older coins allowed only pump.fun's own pool is a graduation, whatever came before it
            if !self.k.allow_old { self.grads.entry(c.base_mint).or_insert((c.pool, tx.slot)); }
            else if c.pool == gd::canonical_pool(&c.base_mint) { self.grads.insert(c.base_mint, (c.pool, tx.slot)); }
        }
        if c.base_mint != *gd::WSOL || (c.base as f64) < self.k.track_min * 1e9 || self.by_pool.contains_key(&c.pool) { return; }
        self.n.ops += 1;
        let coin = c.quote_mint;
        let can = gd::canonical_pool(&coin);
        let (norm, made) = match self.grads.get(&coin) { Some((p, s)) => (*p, Some(*s)), None => (can, None) };
        let open = c.base as f64 / 1e9;
        let have = self.last.get(&norm).copied();
        let (mut kind, mut why) = (Kind::Big, String::new());
        let gap = made.map(|m| tx.slot.saturating_sub(m));
        if open < self.k.open_min { kind = Kind::Clock; why = format!("opened with {open:.0} SOL (under {:.0})", self.k.open_min); }
        else if gap.is_some_and(|g| g < self.k.clock_gap) { kind = Kind::Clock; why = format!("opened {} slots after the coin's graduation", gap.unwrap()); }
        else if made.is_none() || gap.is_some_and(|g| g > self.k.old) { kind = Kind::Old; why = format!("older coin: its graduation was not seen in the last day{}", if self.k.allow_old { "" } else { " (paper only)" }); }
        else if norm != can { kind = Kind::NoNormal; why = "the coin's first SOL pool is not pump.fun's own".into(); }
        self.norm_of.insert(norm, coin);
        let rf = self.refs.entry(coin).or_default();
        if rf.is_empty() { if let Some(l) = have { rf.push((l.slot, l.sol(), l.price())); } }
        let i = self.ops.len();
        let path = Path { s0: tx.slot, open, ..Default::default() };
        let line = json!({"ev": "pool", "slot": tx.slot, "bt": tx.bt, "sig": bs58::encode(tx.sig).into_string(), "pool": k8(&c.pool), "coin": k8(&coin), "operator": k8(&c.creator), "sol": r(open, 3), "coins": c.quote as f64 / 1e6, "kind": kind.s(), "why": why,
            "normal": k8(&norm), "normal_sol": have.map(|l| r(l.sol(), 1)), "slots_after_graduation": gap, "decide_at": tx.slot + self.k.wait});
        // an operator with many short rounds (2,400 a day seen) gets a line only for the rounds that live to their decision
        let held = if !self.k.hindsight && self.rounds.get(&coin).is_some_and(|x| x.n >= 5) { Some(line) } else { self.out.push(line); None };
        self.ops.push(Op { pool: c.pool, coin, creator: c.creator, s0: tx.slot, open, norm, path, sup: liq, sup_top: liq, users: FxHashSet::default(), kind, why_kind: why,
            entered: false, gone: None, paper: None, last_trade: tx.slot, ended: false, deposits: 0, withdrawals: 0, base: c.base, quote: c.quote, virt: 0, vol: 0.0, held, thin: false, sup_at: (tx.slot, tx.idx), out_now: Outs::default(), out: Outs::default(), age: gap });
        self.by_pool.insert(c.pool, i);
        self.watch.push(i);
        self.timer(tx.slot + self.k.wait, Tm::Decide, i);
    }
    fn lp(&mut self, tx: &Tx, l: &ev::Lp) {
        if l.deposit { self.n.deposits += 1; } else { self.n.withdrawals += 1; }
        let s = |x: u64, y: u64| if l.deposit { x.saturating_add(y) } else { x.saturating_sub(y) };
        let newer = self.last.get(&l.pool).is_none_or(|x| (tx.slot, tx.idx) >= (x.slot, x.idx));
        if let Some(x) = self.last.get_mut(&l.pool).filter(|_| newer) { if x.slot != tx.slot { x.slot_q0 = l.pool_quote as f64 + x.virt as f64; } x.base = s(l.pool_base, l.base); x.quote = s(l.pool_quote, l.quote); (x.slot, x.idx) = (tx.slot, tx.idx); }
        let Some(&i) = self.by_pool.get(&l.pool) else { return };
        let one = self.sells_normal(tx, &self.ops[i]);
        let nl = self.last.get(&self.ops[i].norm).copied().unwrap_or_default();
        let o = &mut self.ops[i];
        if l.deposit { o.deposits += 1; } else { o.withdrawals += 1; }
        let pool_p = o.price();
        let g = o.g();
        if (tx.slot, tx.idx) >= o.sup_at { o.sup = s(l.supply, l.lp); o.sup_at = (tx.slot, tx.idx); }
        o.sup_top = o.sup_top.max(o.sup);
        let by = o.creator; o.out.lp(l, &by);
        if newer { (o.base, o.quote) = (s(l.pool_base, l.base), s(l.pool_quote, l.quote)); }
        let big = !l.deposit && l.lp as f64 > 0.5 * l.supply as f64;
        if big { o.path.wd.push(tx.slot); }
        if o.held.is_none() { self.out.push(json!({"ev": if l.deposit { "deposit" } else { "withdrawal" }, "slot": tx.slot, "idx": tx.idx, "bt": tx.bt, "sig": bs58::encode(tx.sig).into_string(), "pool": k8(&l.pool), "by": k8(&l.user), "operator": l.user == o.creator, "share": r(l.lp as f64 / l.supply.max(1) as f64, 6), "sol": r(l.base as f64 / 1e9, 6), "one_tx_sale": one})); }
        if o.gone.is_none() && !l.deposit && (big || o.out.sum as f64 > PARTS * o.sup_top as f64) {
            // the normal pool's price before this slot: a dump that came first in the same slot still counts as a fall
            let p_before = self.refs.get(&o.coin).and_then(|h| rule::reference(h, tx.slot as i64 - 1)).map_or(nl.price(), |x| x.0);
            o.gone = Some(Gone { slot: tx.slot, idx: tx.idx, sig: tx.sig, share: l.lp as f64 / l.supply.max(1) as f64, one_tx: one, dump_gap: None, p_before, pool_p, g, last_trade: o.last_trade });
            let lag = self.k.lag_out;
            if let Some(p) = o.paper.as_mut().filter(|p| p.exit.is_none()) { p.exit = Some((tx.slot, "operator left")); self.timer(tx.slot + lag, Tm::Exit, i); }
        }
    }

    /// a side pool that was opened before this program started (a deposit of ours lies in it): followed from its state now, never entered
    pub fn adopt(&mut self, pool: Pk, coin: Pk, creator: Pk, s: &crate::plan::St, slot: u64) {
        if self.by_pool.contains_key(&pool) { return; }
        let norm = gd::canonical_pool(&coin);
        self.norm_of.insert(norm, coin);
        let i = self.ops.len();
        let open = s.base as f64 / 1e9;
        self.ops.push(Op { pool, coin, creator, s0: slot, open, norm, path: Path { s0: slot, open, ..Default::default() }, sup: s.sup, sup_top: s.sup, users: FxHashSet::default(), kind: Kind::Old, why_kind: "found at the start".into(),
            entered: false, gone: None, paper: None, last_trade: slot, ended: false, deposits: 0, withdrawals: 0, base: s.base, quote: s.quote, virt: s.virt, vol: 0.0, held: None, thin: !self.k.hindsight, sup_at: (slot, 0), out_now: Outs::default(), out: Outs::default(), age: None });
        self.by_pool.insert(pool, i);
        self.near.insert(pool, Last { slot, base: s.base, quote: s.quote, virt: s.virt, lp: s.lp, proto: s.proto, cr: s.cr, ..Default::default() });
        self.near_sup.insert(pool, s.sup);
        self.watch.push(i);
    }

    fn timer(&mut self, slot: u64, t: Tm, i: usize) { self.timers.entry((slot, t)).or_default().push(i); }
    /// everything that falls due up to the end of slot `s`
    fn due(&mut self, s: u64) {
        loop {
            // a silence ends at a slot of its own
            let q = self.open.iter().copied().filter(|i| { let o = &self.ops[*i]; o.paper.as_ref().is_some_and(|p| p.exit.is_none()) }).map(|i| (self.ops[i].last_trade + self.k.quiet, i)).min();
            let t = self.timers.keys().next().copied();
            match (t, q) {
                (Some((ts, _)), Some((qs, i))) if qs < ts && qs <= s => self.quiet(i, qs),
                (None, Some((qs, i))) if qs <= s => self.quiet(i, qs),
                (Some(key), _) if key.0 <= s => { let v = self.timers.remove(&key).unwrap(); for i in v { self.fire(key.0, key.1, i); } }
                _ => return,
            }
        }
    }
    fn quiet(&mut self, i: usize, s: u64) {
        let lag = self.k.lag_out;
        let o = &mut self.ops[i];
        o.paper.as_mut().unwrap().exit = Some((s, "10 minutes without a trade"));
        self.now.push(Now::Leave { pool: o.pool, slot: s, why: "10 minutes without a trade" });
        self.timer(s + lag, Tm::Exit, i);
    }
    fn fire(&mut self, s: u64, t: Tm, i: usize) {
        match t {
            Tm::Decide => self.decide(i, s),
            Tm::Enter => self.enter(i, s),
            Tm::Minute => { if self.ops[i].paper.as_ref().is_some_and(|p| !p.done) { self.minute(i, s); self.timer(s + 278, Tm::Minute, i); } }
            Tm::Exit => self.leave(i, s),
            Tm::Safe => { let (v, lag) = (self.worth(i), self.k.lag_out); if let Some(p) = self.ops[i].paper.as_mut() { let g = v - p.a - rule::TX; for x in p.signs.iter_mut().filter(|x| x.0 + lag == s) { x.2 = g; } } }
            Tm::EndWatch => self.end_watch(i, s),
        }
    }

    /// THE FROZEN ENTRY RULE at the end of slot s0 + 5 min
    fn decide(&mut self, i: usize, s: u64) {
        self.n.decisions += 1;
        let k = self.k.clone();
        let o = &self.ops[i];
        let p = &o.path;
        let ki = p.st(s as i64);
        let (mut no, mut fees) = (Vec::<String>::new(), 0.0);
        let nl = self.refs.get(&o.coin).and_then(|h| rule::reference(h, s as i64));
        if o.gone.is_some() { no.push("the operator has left".into()); }
        if ki < 1 { no.push("fewer than 2 slots with trades".into()); }
        else {
            let k5 = p.st(s as i64 - k.wait as i64).max(0) as usize;
            fees = p.g[ki as usize] - p.g[k5];
            if fees < k.fee_min { no.push(format!("provider fees {:.3} % (under {:.3} %)", fees * 100.0, k.fee_min * 100.0)); }
            if s - p.s[ki as usize] > k.silent { no.push(format!("no trade for {} slots", s - p.s[ki as usize])); }
        }
        match nl { None => no.push("no state of the normal pool".into()), Some((_, x)) if x < k.ref_min => no.push(format!("normal pool holds {x:.0} SOL (under {:.0})", k.ref_min)), _ => {} }
        let users = o.users.len();
        let rule_ok = no.is_empty();
        let (mut kind, mut why) = (o.kind, o.why_kind.clone());
        let crowd = users > k.clock_users && o.open < k.crowd_open;
        if matches!(kind, Kind::Big | Kind::Old) && crowd { kind = Kind::Clock; why = format!("{users} wallets in the first 5 minutes"); }
        if fees > 0.2 { no.push("more fees than a pool can earn in 5 minutes".into()); }
        if kind != Kind::Big && !(k.allow_old && kind == Kind::Old) { no.push(format!("{}: {why}", kind.s())); }
        if k.allow_old && kind == Kind::Old {
            // a graduation we did not see is only an OLD one when we watched long enough before the pool opened: else it could be a clock pool
            // (they open 0 to 128 slots after the graduation and lose everything)
            if o.age.is_none() && o.s0 < self.since + k.clock_gap { no.push(format!("the coin's age is not known: its graduation was not seen, and the stream was watched for only {} slots before the pool opened ({} are needed)", o.s0.saturating_sub(self.since), k.clock_gap)); }
            if self.no_normal.contains(&o.coin) { no.push("the coin has no normal pool on the chain".into()); }
        }
        let go = no.is_empty();
        // the same rule on an older coin while the key is off: a paper deposit with its own mark, never a real one
        let old = rule_ok && kind == Kind::Old && o.open >= k.open_min && !go;
        if o.gone.is_some() && !k.hindsight { self.short_round(i, s); return; }
        let held = self.ops[i].held.take();
        self.out.extend(held);
        let o = &self.ops[i];
        let p = &o.path;
        self.out.push(json!({"ev": "decision", "slot": s, "pool": k8(&o.pool), "coin": k8(&o.coin), "enter": go, "paper_only": old, "kind": kind.s(), "rule_alone": rule_ok, "no": no, "fees5": r(fees, 6), "wallets": users, "trades": p.n, "pool_sol": r(o.base as f64 / 1e9, 3), "normal_sol": nl.map(|x| r(x.1, 1)),
            "price_gap": nl.map(|x| r(o.price() / x.0 - 1.0, 5)), "last_trade_ago": s.saturating_sub(o.last_trade)}));
        let o = &mut self.ops[i];
        (o.kind, o.why_kind) = (kind, why);
        if go { o.entered = true; self.n.entered += 1; let pool = o.pool; self.now.push(Now::Enter { pool, slot: s }); self.timer(s + k.lag_in, Tm::Enter, i); }
        else if old { self.n.old_paper += 1; self.timer(s + k.lag_in, Tm::Enter, i); }
        if !k.hindsight { let o = &mut self.ops[i]; o.thin = true; o.users = FxHashSet::default(); }
    }
    /// a round that was over before its decision: the first five of a coin get their ending line, the others are counted
    fn short_round(&mut self, i: usize, s: u64) {
        let o = &mut self.ops[i];
        let (life, fees) = o.gone.as_ref().map_or((0, 0.0), |g| (g.slot - o.s0, g.g));
        let quiet = o.held.take().is_some();
        (o.thin, o.users) = (true, FxHashSet::default());
        o.path = Path { s0: o.s0, open: o.open, ..Default::default() };
        let (coin, operator) = (o.coin, o.creator);
        let x = self.rounds.entry(coin).or_default();
        x.n += 1; x.slots += life; x.fees += fees; x.operator = operator;
        self.n.short += 1;
        if quiet { x.fresh += 1; self.ops[i].ended = true; self.watch.retain(|j| *j != i); }
        let _ = s;
    }
    /// live only: one line an hour for each operator of short rounds, and old pool states go
    fn keep_house(&mut self, s: u64) {
        if self.k.hindsight || s < self.rounds_at + 16_667 { return; }
        self.rounds_at = s;
        for (c, x) in self.rounds.iter_mut().filter(|(_, x)| x.fresh > 0) {
            self.out.push(json!({"ev": "short rounds", "slot": s, "coin": k8(c), "operator": k8(&x.operator), "new": x.fresh, "all": x.n, "mean_life_s": r(x.slots as f64 / x.n as f64 * 0.216, 1), "mean_fees": r(x.fees / x.n as f64, 6)}));
            x.fresh = 0;
        }
        if s > self.pruned_at + 100_000 {
            self.pruned_at = s;
            let (by, no) = (&self.by_pool, &self.norm_of);
            self.last.retain(|k, l| l.slot + 1_200_000 > s || by.contains_key(k) || no.contains_key(k));
            self.grads.retain(|_, g| g.1 + 800_000 > s);
        }
    }
    /// side pools that need their coin's normal pool read from the chain: opened a minute ago, still there, no state of it seen
    pub fn missing_normal(&self) -> Vec<(Pk, Pk)> {
        self.ops.iter().rev().take(200).filter(|o| o.gone.is_none() && matches!(o.kind, Kind::Big | Kind::Old) && self.top >= o.s0 + 280 && self.top < o.s0 + self.k.wait && !self.last.contains_key(&o.norm)).map(|o| (o.pool, o.coin)).collect()
    }
    /// coins whose bags should be read: a side pool worth an entry has been open for a minute
    pub fn missing_bag(&self) -> Vec<Pk> {
        self.ops.iter().rev().take(200).filter(|o| o.gone.is_none() && matches!(o.kind, Kind::Big | Kind::Old) && (self.top >= o.s0 + 280 || o.thin) && !o.ended && !self.bags.contains_key(&o.coin)).map(|o| o.coin).collect()
    }
    /// what the chain said about it; a trade seen in the meantime is newer and stays
    pub fn set_normal(&mut self, coin: &Pk, l: Last) {
        let norm = gd::canonical_pool(coin);
        if self.last.contains_key(&norm) { return; }
        self.last.insert(norm, l);
        let h = self.refs.entry(*coin).or_default();
        if h.is_empty() { h.push((l.slot, l.sol(), l.price())); }
    }
    fn enter(&mut self, i: usize, s: u64) {
        let a = self.k.a;
        let o = &mut self.ops[i];
        if o.gone.is_some() { self.out.push(json!({"ev": "enter", "slot": s, "pool": k8(&o.pool), "done": false, "why": "the operator left before our deposit landed: our price limit refuses it"})); return; }
        let (s0, p0) = (o.base as f64 / 1e9, o.price());
        let np = self.last.get(&o.norm).map_or(0.0, |l| l.price());
        let mark = o.kind.s();
        let x = a / 2.0;
        let v = a - (x * o.path.f + x * x / (s0 + x));
        o.paper = Some(Paper { slot: s, a, v, s0, p0, g0: o.g(), exit: None, done: false, low: 0.0, guard: Guard::at(s, np), signs: Vec::new() });
        self.open.push(i);
        self.out.push(json!({"ev": "enter", "slot": s, "pool": k8(&o.pool), "done": true, "kind": mark, "a": a, "into": r(v, 6), "pool_sol": r(s0, 3), "price": p0}));
        self.timer(s + 278, Tm::Minute, i);
    }
    /// our provider part: (SOL side, coin side in raw units) at the pool price `p`
    fn parts(&self, o: &Op, g: f64, p: f64) -> (f64, f64) {
        let q = o.paper.as_ref().unwrap();
        let l = ((g - q.g0) / (1.0 + q.v / (2.0 * q.s0))).exp() * q.v / 2.0 / q.p0.sqrt();
        (l * p.sqrt(), l / p.sqrt() * 1e6)
    }
    /// what the deposit is worth now: out of the pool, coins sold in the normal pool with its real fees
    fn worth(&self, i: usize) -> f64 {
        let o = &self.ops[i];
        let nl = self.last.get(&o.norm).copied().unwrap_or_default();
        let (g, p) = match &o.gone { Some(z) => (z.g, z.pool_p.min(nl.price())), None => (o.g(), o.price()) };
        if p <= 0.0 { return 0.0; }
        let (h, c) = self.parts(o, g, p);
        h + nl.sell(c)
    }
    fn minute(&mut self, i: usize, s: u64) {
        let w = self.worth(i);
        let o = &mut self.ops[i];
        let nl = self.last.get(&o.norm).copied().unwrap_or_default();
        let pp = o.price();
        let p = o.paper.as_mut().unwrap();
        p.low = p.low.min(w - p.a);
        self.out.push(json!({"ev": "minute", "slot": s, "pool": k8(&o.pool), "kind": o.kind.s(), "worth": r(w, 6), "gain": r(w - p.a - rule::TX, 6), "fees": r(o.path.g.last().unwrap() - p.g0, 6), "price": pp, "price_gap": r(pp / nl.price() - 1.0, 5), "pool_sol": r(o.base as f64 / 1e9, 3), "normal_sol": r(nl.sol(), 1), "quiet": s.saturating_sub(o.last_trade)}));
    }
    fn leave(&mut self, i: usize, s: u64) {
        let w = self.worth(i);
        self.open.retain(|x| *x != i);
        let o = &mut self.ops[i];
        let p = o.paper.as_mut().unwrap();
        p.done = true;
        let (at, why) = p.exit.unwrap();
        let pnl = w - p.a - rule::TX;
        let signs: Vec<Value> = p.signs.iter().map(|x| json!({"at": x.0, "why": x.1, "gain": r(x.2, 6)})).collect();
        self.out.push(json!({"ev": "exit", "slot": s, "pool": k8(&o.pool), "coin": k8(&o.coin), "kind": o.kind.s(), "why": why, "cause_slot": at, "held_min": r((s - p.slot) as f64 * rule::SL * 60.0, 1), "a": p.a, "gain": r(pnl, 6), "low": r(p.low, 6), "signs": signs,
            "one_tx": o.gone.as_ref().map(|g| g.one_tx)}));
    }
    /// after every slot with trades: the safety exits of an open deposit, and the falls of the normal pools after an ending
    fn slot_end(&mut self, s: u64) {
        let (gap, dump, lag) = (self.k.px_gap, self.k.dump, self.k.lag_out);
        let mut due = Vec::new();
        for &i in &self.open {
            let o = &self.ops[i];
            if !o.paper.as_ref().is_some_and(|p| p.exit.is_none()) { continue; }
            let Some(nl) = self.last.get(&o.norm) else { continue };
            let np = nl.price();
            if np > 0.0 && (o.price() / np - 1.0).abs() > gap { due.push((i, "price apart from the normal pool")); }
            if nl.slot == s && nl.slot_q0 > 0.0 && 1.0 - nl.sol() * 1e9 / nl.slot_q0 > dump { due.push((i, "a big sale in the normal pool")); }
        }
        for (i, w) in due { self.sign(i, s, w, lag); }
        let mut end = Vec::new();
        self.watch.retain(|i| {
            let o = &mut self.ops[*i];
            let Some(z) = o.gone.as_mut() else { return true };
            let np = self.last.get(&o.norm).map_or(0.0, |l| l.price());
            if np < 0.5 * z.p_before { z.dump_gap = Some(s - z.slot); end.push(*i); return false; }
            if s > z.slot + if self.k.hindsight { 400_000 } else { 100_000 } { end.push(*i); return false; }
            true
        });
        for i in end { self.timer(s, Tm::EndWatch, i); }
        self.keep_house(s);
        self.due(s);
    }
    fn end_watch(&mut self, i: usize, s: u64) { self.ending(i, s); }
    fn ending(&mut self, i: usize, s: u64) {
        let o = &mut self.ops[i];
        if o.ended { return; }
        o.ended = true;
        let np = self.last.get(&o.norm).map_or(0.0, |l| l.price());
        let split = match &o.gone { None => "still open", Some(z) => match z.dump_gap { Some(0) if z.one_tx => "withdrawal and dump in ONE transaction", Some(0) => "dump in the same slot", Some(g) if g <= 100 => "dump within 100 slots", Some(_) => "dump later", None => "no dump seen" } };
        self.out.push(json!({"ev": "ending", "slot": s, "pool": k8(&o.pool), "coin": k8(&o.coin), "kind": o.kind.s(), "open": r(o.open, 1), "split": split, "entered": o.entered, "gone": o.gone.as_ref().map(|z| json!({"slot": z.slot, "idx": z.idx, "sig": bs58::encode(z.sig).into_string(), "share": r(z.share, 4), "one_tx": z.one_tx,
            "dump_gap": z.dump_gap, "last_trade_before": z.slot - z.last_trade.min(z.slot), "normal_price_now": r(np / z.p_before, 4)})), "life_min": r((o.gone.as_ref().map_or(s, |z| z.slot) - o.s0) as f64 * rule::SL * 60.0, 1)}));
    }
    /// the end of a tape: open deposits are valued where they stand, and the frozen rule is worked out with hindsight for every pool
    pub fn finish(&mut self) {
        let s = self.buf.keys().next_back().copied().unwrap_or(self.closed).max(self.closed);
        self.close_to(s);
        for i in self.open.clone() { let o = &mut self.ops[i]; if let Some(p) = o.paper.as_mut() { if p.exit.is_none() { p.exit = Some((s, "tape end")); } } self.leave(i, s); }
        for i in 0..self.ops.len() {
            self.ending(i, s);
            if !self.k.hindsight { continue; }
            let smax = self.smax;
            let o = &mut self.ops[i];
            o.path.smax = smax;
            let e = Ref::new();
            let h = self.refs.get(&o.coin).unwrap_or(&e);
            if let Some(d) = rule::big(&o.path, h, self.k.a) {
                self.out.push(json!({"ev": "rule", "slot": s, "pool": k8(&o.pool), "coin": k8(&o.coin), "open": r(o.open, 3), "s0": o.s0, "si": d.si, "so": d.so, "gain": r(d.pnl, 6), "why": d.why, "fees5": r(d.fees5, 6), "normal_sol": r(d.refsol, 0), "entered": o.entered, "kind": o.kind.s()}));
            }
        }
    }
}
