//! LPBOT'S WHOLE LIFE against the real PumpSwap program: the same state machine as in production, its signed bytes run in the program, the
//! program's events come back to it as the feed would bring them. No network, throw-away keys.
#![allow(dead_code)]
mod common;
#[path = "common/market.rs"] mod market;
#[path = "../../../src/bin/lpbot/bot.rs"] mod bot;
#[path = "../../../src/bin/lpbot/desk.rs"] mod desk;
#[path = "../../../src/bin/lpbot/ev.rs"] mod ev;
#[path = "../../../src/bin/lpbot/eyes.rs"] mod eyes;
#[path = "../../../src/bin/lpbot/facts.rs"] mod facts;
#[path = "../../../src/bin/lpbot/feed.rs"] mod feed;
#[path = "../../../src/bin/lpbot/guard.rs"] mod guard;
#[path = "../../../src/bin/lpbot/ix.rs"] mod ix;
#[path = "../../../src/bin/lpbot/live.rs"] mod live;
#[path = "../../../src/bin/lpbot/node.rs"] mod node;
#[path = "../../../src/bin/lpbot/pen.rs"] mod pen;
#[path = "../../../src/bin/lpbot/plan.rs"] mod plan;
#[path = "../../../src/bin/lpbot/record.rs"] mod record;
#[path = "../../../src/bin/lpbot/rule.rs"] mod rule;
#[path = "../../../src/bin/lpbot/util.rs"] mod util;
#[path = "../../../src/bin/lpbot/watch.rs"] mod watch;
use util::{pkt, Args};

use arbx::build::{self, Ix};
use arbx::gd;
use arbx::pda::{ata, TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::Pk;
use bot::{Act, Bot, Lane, Lim, Phase};
use common::*;
use market::*;
use ed25519_dalek::SigningKey;
use ev::{Tx, E};
use feed::Msg;
use plan::St;
use solana_account::Account;

const MS: u64 = 1_000_000;
/// rent of PumpSwap's own counter for a wallet (its first trade ever makes it, it stays): once a wallet, not in the bot's book
const COUNTER: u64 = 682_375;
const SLOT_NS: u64 = 216 * MS;
struct World { sim: Sim, bot: Bot, coin: Pk, side: ix::Pool, norm: ix::Pool, me: Pk, slot: u64, idx: u32, now: u64, n: u32, bytes: Vec<(&'static str, usize, u64)>, seed: u64, hold: bool, s0: u64, held: Vec<bot::Out>, hist: Vec<serde_json::Value>,
    /// the node's word "confirmed" for our own transactions: after how many slots it comes (None: never), and those still on their way
    confirm: Option<u64>, words: Vec<(u64, [u8; 64], u64)> }
/// the whole file runs a second time with CONFIRM=3: the node's word then comes three slots late in every test
fn late_words() -> Option<u64> { std::env::var("CONFIRM").ok().map_or(Some(0), |x| x.parse().ok()) }
/// `old`: 0 a coin that graduated today (as always); 1 the graduation seen, but older than a day; 2 never seen; 3 like 2 with the key off
struct Set { lim: Lim, lanes: usize, side_sol: u64, norm_sol: u64, wallet: u64, old: u8 }
impl Default for Set { fn default() -> Set { Set { lim: Lim { a: SOL, total: SOL, loss_cap: SOL, ..Lim::default() }, lanes: 1, side_sol: 1_031, norm_sol: 8_421, wallet: 3 * SOL, old: 0 } } }

impl World {
    fn new(s: Set) -> World {
        let m = Market::new(s.side_sol, s.norm_sol, s.wallet);
        let (mut sim, me_k, coin, side, norm, me, opk, slot, index, sup, sb, sq, nb) = (m.sim, key(1), m.coin, m.side, m.norm, m.me, m.op, m.slot, m.index, m.sup, m.sb, m.sq, m.nb);
        let lanes = (0..s.lanes).map(|i| Lane { name: format!("lane{i}"), tips: vec![pkof(&key(50 + i as u8))], tip: 200_000 + 100_000 * i as u64 }).collect();
        for i in 0..s.lanes { sim.fund(&pkof(&key(50 + i as u8)), SOL); }
        let core = eyes::Core::new(eyes::Cfg { hindsight: false, a: s.lim.a as f64 / 1e9, allow_old: s.old == 1 || s.old == 2, old: if s.old == 1 { 50_000 } else { 400_000 }, ..Default::default() });
        let mut bot = Bot::new(me_k, s.lim, lanes, core);
        bot.balance = Some(s.wallet);
        bot.programs = Some(Vec::new());
        let mut w = World { sim, bot, coin, side: side.clone(), norm: norm.clone(), me, slot, idx: 0, now: 1_797_000_000 * SOL, n: 0, bytes: Vec::new(), seed: 7, hold: false, s0: 0, held: Vec::new(), hist: Vec::new(), confirm: late_words(), words: Vec::new() };
        w.bot.bh = ([9; 32], w.now); w.bot.last_msg = w.now;
        // the graduation long before, then the opening, as events
        let mk = |pool: Pk, creator: Pk, base: Pk, quote: Pk, b: u64, q: u64, index: u16| gd::CreatePool { index, creator, base_mint: base, quote_mint: quote, base: b, quote: q, pool, coin_creator: opk, tail: vec![0; 8] };
        w.slot -= 100_000;
        if s.old < 2 { w.feed(vec![E::Create(mk(norm.pool, gd::pool_authority(&coin), coin, wsol(), nb, 85 * SOL, 0), 4_000_000_000_000)], opk, true, 5_000, [77; 64], vec![]); }
        w.slot += 100_000;
        w.trade_norm(SOL); // the bot knows the normal pool from its trades
        if s.old >= 2 { for _ in 0..260 { w.slots(20); w.trade_norm(SOL / 100); } } // it watches long enough to know that no graduation was missed
        w.idx += 1;
        w.feed(vec![E::Create(mk(side.pool, opk, wsol(), coin, sb, sq, index), sup)], opk, true, 5_000, [78; 64], vec![]);
        w.s0 = w.slot;
        w
    }
    fn rnd(&mut self, n: u64) -> u64 { self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (self.seed >> 33) % n }
    fn feed(&mut self, evs: Vec<E>, signer: Pk, ok: bool, fee: u64, sig: [u8; 64], keys: Vec<Pk>) { self.feed_err(evs, signer, ok, fee, sig, keys, None) }
    /// `err`: the program's error number of one that failed
    fn feed_err(&mut self, evs: Vec<E>, signer: Pk, ok: bool, fee: u64, sig: [u8; 64], keys: Vec<Pk>, err: Option<u32>) {
        let (slot, idx, now) = (self.slot, self.idx, self.now);
        self.bot.on_msg(Msg { tx: Tx { slot, idx, sig, signer, bt: now / SOL, t: now, evs }, keys, ok, fee, err }, now);
    }
    /// one signed transaction into the program, its events to the bot. The bot's answer is run right away unless `hold`
    fn run(&mut self, raw: &[u8]) -> Res {
        self.idx += 1;
        let b0 = self.wallet();
        let r = self.sim.run(raw);
        let (t, _) = arbx::tx::parse_wire(raw).unwrap();
        if t.keys[0] == self.me { let b1 = self.wallet(); self.hist.push(attacks::as_node(raw, &r, self.slot, b0, b1)); }
        let evs = r.evs.iter().filter_map(|e| ev::event(e)).collect();
        let sig = raw[1..65].try_into().unwrap();
        let err = r.err.as_ref().and_then(|e| e.split("Custom(").nth(1)?.split(')').next()?.parse().ok());
        self.feed_err(evs, t.keys[0], r.err.is_none(), r.fee, sig, t.keys.clone(), err);
        if t.keys[0] == self.me && r.err.is_none() { if let Some(n) = self.confirm { self.words.push((self.slot + n, sig, self.slot)); self.hear(); } }
        r
    }
    /// the node's words that are due
    fn hear(&mut self) { let (s, n) = (self.slot, self.now); let (due, rest) = std::mem::take(&mut self.words).into_iter().partition::<Vec<_>, _>(|w| w.0 <= s); self.words = rest; for w in due { self.bot.confirmed(&w.1, w.2, n); } self.wallet_word(); }
    /// the driver's look at the wallet when a deposit only waits for that (`Bot::waiting`): the node has the wallet as it was at the end of a slot, as
    /// many slots late as its other words (None: it says nothing)
    fn wallet_word(&mut self) {
        let Some(late) = self.confirm else { return };
        if !self.bot.waiting() || self.slot <= self.bot.last_own + late.max(1) { return; }
        let v: Vec<(Pk, u64, u64)> = self.bot.pos.iter().filter(|p| p.phase == Phase::Selling).map(|p| (p.side.pool, self.sim.tokens(&p.me.lp), self.sim.tokens(&p.me.coin))).collect();
        let (s, n) = (self.slot - 1, self.now);
        self.bot.shows(&v, s, n);
    }
    fn sign(&mut self, who: &SigningKey, ixs: &[Ix]) -> Vec<u8> { self.n += 1; let mut v = vec![build::cu_limit_ix(400_000 + self.n)]; v.extend(ixs.iter().cloned()); build::sign(&build::compile_v0(pkof(who), &v, [9; 32], &[], &[]).unwrap(), who) }
    fn by(&mut self, who: u8, ixs: Vec<Ix>) -> Res { let k = key(who); let raw = self.sign(&k, &ixs); let r = self.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); r }
    /// a buy-back wallet the program takes: the usual one, or, when PumpSwap's configuration names others now, the one of them with open accounts
    fn bb(&self, i: usize) -> Pk { let c = self.sim.get(&arbx::gd::GLOBAL_CONFIG).unwrap().data; let k = |i: usize| -> Pk { c[643 + 32 * i..675 + 32 * i].try_into().unwrap() }; if k(i) == ix::buyback(i) { k(i) } else { k(3) } }
    fn trade_norm(&mut self, sol: u64) { let i = buy_v2(&self.norm, pkof(&key(3)), self.bb(0), sol); self.by(3, vec![i]); }
    /// a stranger's swap in the side pool: SOL for coins, or coins worth as much back
    fn swap(&mut self, sol: u64, back: bool) -> Res {
        let u = pkof(&key(3));
        let i = if back { let s = self.chain(); let c = (sol as u128 * s.eff() as u128 / s.base as u128) as u64; buy_v2(&self.side, u, self.bb(2), c) } else { ix::sell_v2(&self.side, u, self.bb(2), sol, 1) };
        self.by(3, vec![i])
    }
    /// the side pool's price is above the normal pool's: the next stranger brings coins
    fn high(&self) -> bool { let t = |k: &Pk| self.sim.tokens(k) as f64; let (s, n) = (&self.side, &self.norm); t(&s.base_vault) / t(&s.quote_vault) > t(&n.quote_vault) / t(&n.base_vault) }
    /// the arbitrage bots: the side pool's price back at the normal pool's
    fn arb(&mut self) { let (s, n) = (self.chain(), self.bot.core.now_of(&self.norm.pool).unwrap()); let k = s.base as f64 * s.eff() as f64; let want = (k / 1e6 * n.price() * 1e9).sqrt(); let d = want - s.base as f64; if d > s.base as f64 / 2e3 { self.swap(d as u64, false); } else if d < -(s.base as f64) / 2e3 { let i = buy_v2(&self.side, pkof(&key(3)), ix::buyback(2), (k / want - s.eff() as f64) as u64); self.by(3, vec![i]); } }
    /// the side pool as the chain has it
    fn chain(&self) -> St {
        let a = |k: &Pk| self.sim.get(k).map(|a| (a.owner.to_bytes(), a.data));
        let p = facts::pool(&a(&self.side.pool)).unwrap();
        facts::state(&p, &a(&self.side.base_vault), &a(&self.side.quote_vault), (25, 5, 0)).unwrap()
    }
    fn next_slot(&mut self) { self.slots(1); }
    fn slots(&mut self, n: u64) { self.slot += n; self.now += n * SLOT_NS; self.idx = 0; self.sim.slot(self.slot, (self.now / SOL) as i64); self.bot.bh = ([(self.slot % 250) as u8 + 1; 32], self.now); self.hear(); }
    fn acts(&mut self) -> Vec<bot::Out> {
        let mut v = Vec::new();
        for a in std::mem::take(&mut self.bot.acts) { match a {
            Act::Send(o) => { assert!(o.raw.len() <= 1_232, "{} {}", o.tag, o.raw.len()); v.push(o); }
            Act::Facts { pool, coin } => { let f = self.facts(&pool, &coin); let n = self.now; self.bot.took(pool, f, n); }
        } }
        v
    }
    /// as the driver reads them (live.rs `read_facts`)
    fn facts(&self, pool: &Pk, coin: &Pk) -> bot::Facts {
        let mut bb = self.bot.bb;
        loop {
            let a: Vec<facts::Acc> = facts::keys_of(pool, coin, &bb).iter().map(|k| self.sim.get(k).map(|a| (a.owner.to_bytes(), a.data))).collect();
            let f = facts::judge_of(pool, coin, &a, 0, &bb);
            match f.bb { Some(l) if l != bb => bb = l, _ => return f }
        }
    }
    /// everything the bot wants to send lands in this order; what it answers with too
    fn land(&mut self) -> Vec<(&'static str, Option<String>, u64)> {
        let mut out = Vec::new();
        loop { let v = self.acts(); if v.is_empty() { break; } for o in v { let r = self.run(&o.raw); self.bytes.push((o.tag, o.raw.len(), r.cu)); out.push((o.tag, r.err, r.cu)); } }
        out
    }
    fn tick(&mut self) { let n = self.now; self.bot.tick(n); self.wallet_word(); }
    /// five minutes of trading by strangers, then the decision
    fn to_decision(&mut self) { for i in 0..70 { let _ = i; self.slots(20); let b = self.high(); self.swap(12 * SOL, b); if self.bot.acts.iter().any(|a| matches!(a, Act::Send(_))) { break; } let v = self.acts(); assert!(v.is_empty()); self.tick(); } }
    fn enter(&mut self) { self.to_decision(); let r = self.land(); assert!(r.iter().any(|x| x.0 == "in" && x.1.is_none()), "{r:?} {:?}", self.logs()); assert_eq!(self.bot.pos[0].phase, Phase::Open); }
    fn logs(&self) -> Vec<String> { self.bot.core.out.iter().filter(|v| v["ev"] == "decision").chain(self.bot.log.iter()).map(|v| v.to_string()).collect() }
    fn wallet(&self) -> u64 { self.sim.lam(&self.me) }
    fn mine(&self) -> ix::Mine { ix::Mine::new(self.me, self.coin, &self.side) }
    fn op_leaves(&mut self, dump: bool) {
        let o = pkof(&key(2));
        let lp = self.sim.tokens(&ata(&o, &self.side.lp_mint, &TOKEN_2022));
        let mut v = vec![ix::withdraw(&self.side, o, lp, 0, 0)];
        if dump { v.push(ix::sell_v2(&self.norm, o, ix::buyback(0), OPC, 1)); }
        self.by(2, v);
    }
    fn journal(&self, ev: &str) -> Vec<serde_json::Value> { self.bot.log.iter().filter(|v| v["ev"] == ev).cloned().collect() }
}

/// DEPOSIT, 1,000 SWAPS BY OTHERS, HIS WITHDRAWAL, OUR EXIT: every number of ours follows from the formula, to the lamport
#[test]
fn whole_life_to_the_lamport() {
    let mut w = World::new(Set::default());
    w.to_decision();
    let w0 = w.wallet();
    let before = w.chain();
    let r = w.land();
    assert_eq!(r.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>(), [("in", None)]);
    let p = w.bot.pos[0].clone();
    let e = p.plan.unwrap();
    // the entry took what the plan said
    let (coins, after_buy) = before.sell(e.x).unwrap();
    assert_eq!(coins, e.coins);
    let mut m = after_buy.deposit(e.lp);
    let c = w.chain(); assert_eq!((c.base, c.eff(), c.sup), (m.base, m.eff(), m.sup), "the pool after our entry");
    assert_eq!((p.lp, p.coins), (e.lp, e.coins - e.quote_in));
    let rent2 = 2 * 767_350; // the coin account and the provider-token account
    let fee = 5_000 + (plan::CU_IN as u64 * w.bot.lim.cu_price).div_ceil(1_000_000);
    assert_eq!(w0 - w.wallet(), e.x + e.base_in + rent2 + COUNTER + fee + 200_000, "what left the wallet");
    println!("entry: {} lamports buy {} coins, {} + {} deposited, {} provider tokens of {}", e.x, e.coins, e.base_in, e.quote_in, e.lp, m.sup);
    // 1,000 swaps by others; the formula is carried along with nothing but their amounts
    let mut wrong = 0;
    for i in 0..1_000u32 {
        w.next_slot();
        let (sol, back) = ((1 + w.rnd(1_200)) * SOL / 100, w.high());
        let r = w.swap(sol, back);
        let E::Trade(t, _) = ev::event(&r.evs[0]).unwrap() else { panic!() };
        // the side's two directions: SOL in (our own formula), coins in (from the event: the amounts of a stranger's buy)
        if !back { m = m.sell(t.base).unwrap().1; } else { let c = w.chain(); m = St { base: m.base - t.base, quote: c.quote, virt: c.virt, ..m }; }
        let c = w.chain();
        if (c.base, c.eff(), c.sup) != (m.base, m.eff(), m.sup) { wrong += 1; if wrong < 4 { println!("swap {i}: chain {c:?} formula {m:?}"); } m = St { lp: 25, proto: 5, cr: 0, ..c }; }
        if i % 7 == 0 { w.trade_norm(SOL / 10); }
        w.tick();
        let v = w.land(); assert!(v.is_empty(), "swap {i}: {v:?} {:?}", w.logs().last());
        // the bot's own picture is the chain's
        let (o, sup) = (w.bot.core.now_of(&w.side.pool).unwrap(), w.bot.core.sup_now(&w.side.pool).unwrap());
        assert_eq!((o.base, o.quote as i64 + o.virt, sup), (c.base, c.quote as i64 + c.virt, c.sup), "swap {i}");
    }
    assert_eq!(wrong, 0);
    // he leaves
    w.next_slot(); w.swap(SOL, false); w.tick();
    let w1 = w.wallet();
    w.op_leaves(false);
    let s = w.chain();
    let (b, q) = s.pays(e.lp);
    let nl = w.bot.core.now_of(&w.norm.pool).unwrap();
    let sent = w.acts();
    assert_eq!(sent.iter().map(|o| o.tag).collect::<Vec<_>>(), ["out", "withdraw", "sell"]);
    assert!(w.journal("leaving")[0]["ready_before"] == true, "{:?}", w.journal("leaving"));
    // the joint exit, exactly as prepared before he left
    let r = w.run(&sent[0].raw);
    assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs);
    let evs: Vec<E> = r.evs.iter().filter_map(|e| ev::event(e)).collect();
    let E::Lp(l) = &evs[0] else { panic!() };
    assert_eq!((l.base, l.quote), (b, q), "the withdrawal pays share x reserves, rounded down");
    let E::Trade(t, _) = &evs[1] else { panic!() };
    let got = nl.st().sell_out(t.base).unwrap();
    assert_eq!(t.user_quote, got, "the sale in the normal pool");
    let fee = |cu: u32| 5_000 + (cu as u64 * w.bot.lim.cu_urgent).div_ceil(1_000_000);
    assert_eq!(w.wallet() - w1, b + got - fee(plan::CU_OUT) - 200_000, "to the lamport");
    println!("out: {b} lamports + {} coins, {} of them sold for {got}; CU {}", q, t.base, r.cu);
    // the two spare copies fail and cost only their fees; the few coins left are sold; the accounts are closed
    for o in &sent[1..] { let r = w.run(&o.raw); assert!(r.err.is_some(), "{}", o.tag); }
    let left = q + (e.coins - e.quote_in) - t.base;
    assert_eq!(w.bot.pos[0].coins, left);
    assert_eq!(w.bot.pos[0].phase, Phase::Selling);
    w.next_slot(); w.tick();
    let r = w.land();
    assert_eq!(r.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>(), [("sell rest", None)]);
    assert_eq!(w.bot.pos[0].phase, Phase::Selling); let n = w.confirm.unwrap_or(0).max(1); w.slots(n + 1); // over only when a node shows the empty wallet
    assert_eq!(w.bot.pos[0].phase, Phase::Done);
    w.slots(220); w.tick();
    let r = w.land();
    assert_eq!(r.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>(), [("close accounts", None)]);
    let m = w.mine();
    for k in [m.coin, m.lp, m.wsol] { assert!(w.sim.get(&k).is_none(), "an account of ours is still there"); }
    // the wallet's whole story equals the bot's own book
    let book = w.bot.realized;
    assert_eq!(w.wallet() as i64 - w0 as i64 + COUNTER as i64, book, "wallet against the bot's own count (all rent is back)");
    println!("the whole life: {book:+} lamports on {} | {:?}", e.a, w.bytes);
}

fn gain(w: &World) -> f64 { w.bot.realized as f64 / 1e9 }
fn finish(w: &mut World) { for _ in 0..80 { w.slots(4); w.tick(); w.land(); if w.bot.open_count() == 0 { return; } } panic!("not closed: {:?}", w.logs().iter().rev().take(6).collect::<Vec<_>>()); }

/// THE WORST CASE: withdrawal and dump of nearly the whole supply in ONE transaction. What is left of a deposit of 0.1, 1 and 4 SOL, when our
/// exit is the next transaction and when the arbitrage bots level the pool (now only we are in it) before us, as they did in uFXk2XvX's slot
#[test]
fn he_leaves_and_dumps_in_one_transaction() {
    for (a, norm, bots) in [(SOL / 10, 8_421, false), (SOL, 8_421, false), (4 * SOL, 8_421, false), (SOL / 10, 8_421, true), (SOL, 8_421, true), (4 * SOL, 8_421, true)] {
        let mut w = World::new(Set { lim: Lim { a, total: a, loss_cap: 100 * SOL, ..Lim::default() }, wallet: a + SOL, norm_sol: norm, ..Set::default() });
        w.enter();
        w.slots(3); w.swap(5 * SOL, false); w.tick(); w.land();
        w.op_leaves(true);
        assert_eq!(w.bot.pos[0].why, "operator left and sold in one transaction");
        let left = w.bot.core.now_of(&w.norm.pool).unwrap().sol();
        if bots { let v = std::mem::take(&mut w.bot.acts); w.arb(); w.bot.acts = v; }
        let r = w.land();
        finish(&mut w);
        println!("ONE TX: deposit {:.1} SOL, normal pool {norm} SOL before and {left:.1} after his sale, {}: we lose {:.4} SOL = {:.1} % | {:?}", a as f64 / 1e9, if bots { "bots level our pool before us" } else { "we are next" }, -gain(&w), -100.0 * w.bot.realized as f64 / a as f64, r.iter().map(|x| (x.0, x.1.is_none())).collect::<Vec<_>>());
        assert!(w.bot.realized < 0);
        assert_eq!(w.sim.tokens(&w.mine().lp), 0);
    }
}
/// he leaves, and sells some slots later, when we are already out
#[test]
fn he_leaves_and_dumps_two_slots_later() {
    let mut w = World::new(Set::default());
    w.enter();
    w.slots(3); w.swap(5 * SOL, false); w.tick(); w.land();
    w.op_leaves(false);
    w.slots(1);
    let r = w.land();
    assert!(r[0].0 == "out" && r[0].1.is_none(), "{r:?}");
    w.slots(1);
    w.by(2, vec![ix::sell_v2(&w.norm.clone(), pkof(&key(2)), ix::buyback(0), OPC, 1)]);
    finish(&mut w);
    println!("out one slot after him, his sale one slot behind us: {:+.5} SOL", gain(&w));
    assert!(gain(&w) > -0.021);
}
/// THE LIMITS OF THE PRE-SIGNED EXIT: the coin falls between our signature and the landing. Up to 75 % the joint exit goes through as it is;
/// below that the withdrawal alone (it has no limit) lands in the same wave and the coins are sold by the next wave, which takes any price
#[test]
fn the_price_falls_under_the_signed_exit() {
    // sales of 11, 20, 40, 87 and 133 % of the coins in the normal pool
    for (m, joint) in [(11u64, true), (20, true), (40, true), (87, true), (133, false)] {
        let mut w = World::new(Set::default());
        w.enter();
        w.slots(3); w.swap(5 * SOL, false); w.tick(); w.land();
        let o = pkof(&key(2));
        let lp = w.sim.tokens(&ata(&o, &w.side.lp_mint, &TOKEN_2022));
        let (side, norm) = (w.side.clone(), w.norm.clone());
        w.by(2, vec![ix::withdraw(&side, o, lp, 0, 0)]);
        let mine = w.acts();
        let p0 = w.bot.core.now_of(&norm.pool).unwrap().price();
        w.by(2, vec![ix::sell_v2(&norm, o, ix::buyback(0), m * NB / 100, 1)]);
        let p1 = w.bot.core.now_of(&norm.pool).unwrap().price();
        let mut res = Vec::new();
        for x in mine { let r = w.run(&x.raw); res.push((x.tag, r.err.is_none())); }
        let t = w.slot;
        assert_eq!(res, if joint { [("out", true), ("withdraw", false), ("sell", false)] } else { [("out", false), ("withdraw", true), ("sell", false)] }, "{m} {:?}", w.logs());
        assert_eq!(w.sim.tokens(&w.mine().lp), 0);
        w.tick(); w.slots(1); let r = w.land();
        println!("price x{:.2} between signature and landing: joint exit {}; the rest {:?} {} slot later; the whole deposit {:+.4} SOL of 1", p1 / p0, if joint { "lands" } else { "fails on its limit, the withdrawal alone lands beside it" }, r.iter().map(|x| (x.0, x.1.is_none())).collect::<Vec<_>>(), w.slot - t, { finish(&mut w); gain(&w) });
        assert_eq!(w.sim.tokens(&w.mine().coin), 0);
    }
}
/// one of the operator's bag wallets
fn with_bags(set: Set) -> World {
    let mut w = World::new(set);
    let (coin, k) = (w.coin, pkof(&key(5)));
    w.sim.fund(&k, SOL);
    w.sim.token(&ata(&k, &coin, &TOKEN_2022), &coin, &k, BAGC, None);
    w.sim.token(&ata(&k, &wsol(), &TOKEN_PROGRAM), &wsol(), &k, SOL, None);
    w.bot.core.bags.insert(coin, BAGC);
    w
}
fn bag_sells(w: &mut World, raw: u64) { let n = w.norm.clone(); w.by(5, vec![ix::sell_v2(&n, pkof(&key(5)), ix::buyback(0), raw, 1)]); }
/// THE FIRST SIGNS, on the transaction itself: 5 % under the high, or a bag holder who sells. Dust and a slow walk of 4 % are no sign
#[test]
fn the_first_signs() {
    let set = || Set { norm_sol: 5_040, ..Set::default() };
    // a holder's dust sale: nothing
    let mut w = with_bags(set()); w.enter(); w.slots(3); bag_sells(&mut w, 300_000); w.tick(); assert!(w.acts().is_empty());
    // 3 % of a bag: the price moves 0.8 %, but he sells
    w.slots(2); bag_sells(&mut w, BAGC * 3 / 100);
    assert_eq!(w.bot.pos[0].why, guard::BAG); assert!(w.land()[0].1.is_none()); finish(&mut w);
    println!("a bag holder sells 3 % of his bag: {:+.5} SOL", gain(&w));
    // a stranger walks the price down 1.3 % at a time: out behind the fourth sale, not before
    let mut w = with_bags(set()); w.enter();
    let mut n = 0; while w.bot.pos[0].phase == Phase::Open { w.slots(5); let nm = w.norm.clone(); w.by(3, vec![ix::sell_v2(&nm, pkof(&key(3)), ix::buyback(0), NB / 150, 1)]); w.arb(); n += 1; assert!(n < 9); }
    assert_eq!((w.bot.pos[0].why.as_str(), n), (guard::FELL, 4));
    let s = w.journal("sign"); println!("walked down: {}", s[0]);
    // a purchase and its sale inside one slot make no high
    let mut w = World::new(set()); w.enter(); w.slots(3);
    w.trade_norm(400 * SOL); let n = w.norm.clone(); w.by(3, vec![ix::sell_v2(&n, pkof(&key(3)), ix::buyback(0), NB / 100 * 7, 1)]);
    w.arb(); w.tick(); assert_eq!(w.bot.pos[0].phase, Phase::Open, "{:?}", w.logs().last());
}
/// THE ACCIDENT OF uFXk2XvX (23 Dec): a bag holder sells his whole bag while the operator's pool is open. How many slots until our deposit is out
/// and until the coins are sold, when a transaction needs `need` slots to land and the first `lost` waves never land at all
#[test]
fn the_dump_begins_before_he_leaves() {
    println!("lost waves, slots to land -> deposit out, all coins sold after slots | result of 1 SOL");
    for lost in 0..4u32 { for need in 1..4u64 {
        let mut w = with_bags(Set { norm_sol: 5_040, ..Set::default() });
        w.enter();
        for _ in 0..3 { w.slots(2); let b = w.high(); w.swap(SOL, b); w.tick(); w.land(); }
        let s0 = w.slot;
        bag_sells(&mut w, BAGC);
        assert_eq!(w.bot.pos[0].why, guard::BAG, "both signs are there; the bag names it");
        assert!(w.journal("leaving")[0]["ready_before"] == true && w.journal("sign")[0]["fell"] == true);
        // the network: whatever is sent in one go is a wave
        let (mut way, mut waves, mut out, mut sold): (Vec<(u64, bot::Out)>, u32, u64, u64) = (Vec::new(), 0, 0, 0);
        for _ in 0..40 {
            for k in 0..10 {
                let v = w.acts();
                if !v.is_empty() { waves += 1; if waves > lost { let at = w.slot + need; way.extend(v.into_iter().map(|o| (at, o))); } }
                if k < 9 { w.now += SLOT_NS / 10; w.bot.last_msg = w.now; w.tick(); }
            }
            w.now -= SLOT_NS * 9 / 10;
            w.slots(1);
            let (now, later): (Vec<_>, Vec<_>) = way.into_iter().partition(|x| x.0 <= w.slot);
            way = later;
            for (_, o) in now { w.run(&o.raw); }
            if out == 0 && w.sim.tokens(&w.mine().lp) == 0 { out = w.slot - s0; }
            if out > 0 && w.sim.tokens(&w.mine().coin) == 0 { sold = w.slot - s0; break; }
        }
        assert!(sold > 0);
        for _ in 0..3 { w.slots(1); w.tick(); w.land(); }
        println!("  {lost} {need} -> {out:2} {sold:2} | {:+.4}", gain(&w));
        assert!(out <= need + 2 * lost as u64 + 1, "{lost} {need} {out}");
    } }
}
/// two copies of one entry: the second fails, whatever the lane; two lanes, one deposit
#[test]
fn an_entry_never_lands_twice() {
    let mut w = World::new(Set { lanes: 3, ..Set::default() });
    w.to_decision();
    let v = w.acts();
    assert_eq!(v.len(), 3);
    let r: Vec<bool> = v.iter().map(|o| w.run(&o.raw).err.is_none()).collect();
    assert_eq!(r, [true, false, false]);
    assert_eq!(w.bot.pos.len(), 1);
    let p = &w.bot.pos[0];
    assert_eq!(p.lp, p.plan.unwrap().lp);
    assert_eq!(w.sim.tokens(&w.mine().lp), p.lp);
    // the exit from three lanes: one joint exit lands, everything else fails, the book is still right to the lamport
    let w0 = 3 * SOL;
    w.slots(2); w.swap(SOL, false); w.tick(); w.land();
    w.op_leaves(false);
    let r = w.land();
    assert_eq!(r.len(), 9);
    assert_eq!(r.iter().filter(|x| x.1.is_none()).map(|x| x.0).collect::<Vec<_>>(), ["out"], "{r:?}");
    finish(&mut w);
    w.slots(220); w.tick(); w.land();
    assert_eq!(w.wallet() as i64 - w0 as i64 + COUNTER as i64, w.bot.realized);
}
/// he has left before our entry lands: the limits refuse it, nothing is in
#[test]
fn he_leaves_before_our_entry_lands() {
    let mut w = World::new(Set::default());
    w.to_decision();
    let v = w.acts();
    assert_eq!(v.len(), 1);
    w.op_leaves(false);
    let r = w.run(&v[0].raw);
    println!("our entry after his withdrawal: {:?}", r.err);
    if r.err.is_none() { // it may land when the ratio is unchanged: then it must come out at once
        w.land(); finish(&mut w); assert!(gain(&w) > -0.05);
    } else {
        for _ in 0..300 { w.slots(1); w.tick(); w.land(); }
        assert_eq!(w.bot.open_count(), 0);
    }
    assert_eq!(w.sim.tokens(&w.mine().lp), 0);
    w.slots(300); w.tick(); w.land(); w.slots(300); w.tick(); w.land();
    println!("cost of it: {:+.6} SOL", (w.wallet() as f64 - 3e9) / 1e9);
}
/// somebody sends us provider tokens and coins to block the closing of our accounts: the exit does not care
#[test]
fn a_gift_of_tokens_does_not_block_the_exit() {
    let mut w = World::new(Set::default());
    w.enter();
    let m = w.mine();
    let (lp, c) = (w.sim.tokens(&m.lp), w.sim.tokens(&m.coin));
    let (lpm, coin, me) = (w.side.lp_mint, w.coin, w.me);
    w.sim.token(&m.lp, &lpm, &me, lp + 1, None);
    w.sim.token(&m.coin, &coin, &me, c + 1, None);
    w.slots(3); w.swap(5 * SOL, false); w.tick(); w.land();
    w.op_leaves(false);
    let r = w.land();
    assert!(r[0].1.is_none(), "{r:?}");
    finish(&mut w);
    w.slots(220); w.tick(); w.land();
    assert_eq!((w.sim.tokens(&m.lp), w.sim.tokens(&m.coin)), (1, 1));
}
/// every reason to leave without his withdrawal
#[test]
fn the_other_reasons_to_leave() {
    // 1: the stop
    let mut w = World::new(Set::default());
    w.enter(); w.bot.halt("the stop file"); w.slots(1); w.tick(); w.land(); finish(&mut w);
    assert_eq!(w.journal("leaving")[0]["why"], "the stop file");
    println!("stop: {:+.5}", gain(&w));
    // 2: the feed is silent for more than 3 s
    let mut w = World::new(Set::default());
    w.enter(); w.slots(13); w.tick(); assert!(w.acts().is_empty(), "2.8 s: not yet"); w.slots(2); w.tick();
    assert_eq!(w.journal("leaving")[0]["why"], "the feed is silent");
    let r = w.land(); assert!(r[0].1.is_none()); finish(&mut w);
    // 3: no blockhash for 12 s
    let mut w = World::new(Set::default());
    w.enter(); for _ in 0..60 { let b = w.bot.bh; w.slots(1); w.bot.bh = b; w.trade_norm(SOL / 100); w.tick(); }
    assert_eq!(w.journal("leaving")[0]["why"], "no fresh blockhash");
    // 4: ten minutes without a trade in the side pool, while the normal pool trades on
    let mut w = World::new(Set::default());
    w.enter(); let mut n = 0; for i in 0..400u64 { w.slots(8); w.trade_norm(SOL / 100); w.tick(); if !w.journal("leaving").is_empty() { n = i * 8; break; } }
    assert_eq!(w.journal("leaving")[0]["why"], "10 minutes without a trade"); assert!((2_700..2_860).contains(&n), "{n}");
    // 5: 12 % of the normal pool's SOL sold in one slot by several wallets: the first of the sales is enough
    let mut w = World::new(Set::default());
    w.enter(); w.slots(2); w.trade_norm(SOL / 100);
    w.slots(1); for _ in 0..4 { let norm = w.norm.clone(); w.by(3, vec![ix::sell_v2(&norm, pkof(&key(3)), ix::buyback(0), NB / 25, 1)]); } 
    w.slots(1); w.trade_norm(SOL / 100);
    let l = w.journal("leaving"); println!("dump: {:?}", l); assert_eq!(l[0]["why"], guard::FELL);
    w.land(); finish(&mut w); println!("after a fall of the normal pool: {:+.5}", gain(&w));
    // 6: the run's loss limit stops new entries
    let mut w = World::new(Set { lim: Lim { a: SOL, total: SOL, loss_cap: SOL / 1000, ..Lim::default() }, ..Set::default() });
    w.enter(); w.slots(2); w.swap(SOL, false); w.tick(); w.land(); w.op_leaves(true); w.land(); finish(&mut w);
    assert_eq!(w.bot.stop.as_deref(), Some("the run's loss limit"));
}
/// nothing goes in when a limit or an account speaks against it
#[test]
fn refusals() {
    let why = |f: &dyn Fn(&mut World)| -> String { let mut w = World::new(Set::default()); f(&mut w); w.to_decision(); assert!(w.acts().is_empty()); assert!(!w.journal("live: not entered").is_empty(), "{:?} {:?}", w.logs(), w.bot.core.n); w.journal("live: not entered")[0]["no"].to_string() };
    assert!(why(&|w| w.bot.balance = Some(SOL)).contains("the wallet holds"));
    assert!(why(&|w| w.bot.balance = None).contains("balance is not known"));
    assert!(why(&|w| w.bot.halt("x")).contains("stopping"));
    // a coin with a freeze authority
    assert!(why(&|w| { let c = w.coin; let mut a = w.sim.get(&c).unwrap(); a.data[46] = 1; a.data[50] = 9; w.sim.set(&c, a); }).contains("freeze authority"));
    // a cashback pool
    assert!(why(&|w| { let c = w.norm.pool; let mut a = w.sim.get(&c).unwrap(); a.data[244] = 1; w.sim.set(&c, a); }).contains("cashback"));
    // withdrawals switched off by the program's owner
    assert!(why(&|w| { let c = *gd::GLOBAL_CONFIG; let mut a = w.sim.get(&c).unwrap(); a.data[56] |= 4; w.sim.set(&c, a); }).contains("switched off"));
    // clock pools: opened right after the graduation; too small; a coin whose graduation nobody saw
    for (f, k) in [(100u64, "CLOCK"), (0, "OLD-COIN")] {
        let mut w = World::new(Set::default());
        for _ in 0..3 { w.slots(2); w.trade_norm(SOL / 100); }
        let p = w.side.pool; let i = w.bot.core.ops.iter().position(|o| o.pool == p).unwrap();
        w.bot.core.ops[i].kind = if f > 0 { eyes::Kind::Clock } else { eyes::Kind::Old };
        w.to_decision(); assert!(w.acts().is_empty()); assert!(w.bot.pos.is_empty(), "{k}");
    }
    let mut w = World::new(Set { side_sol: 260, ..Set::default() });
    w.to_decision(); assert_eq!(w.bot.core.ops[0].kind, eyes::Kind::Clock); assert!(w.acts().is_empty() && w.bot.pos.is_empty());
}

/// A RESTART WITH AN OPEN DEPOSIT: nothing but the wallet's key; the deposit is found on the (mock) chain and left properly
#[test]
fn restart_with_an_open_deposit() {
    for left_meanwhile in [false, true] {
        let mut w = World::new(Set::default());
        w.enter();
        w.slots(3); w.swap(5 * SOL, false); w.tick(); w.land();
        let saved = w.bot.state();
        let lp = w.bot.pos[0].lp;
        if left_meanwhile { w.op_leaves(false); w.bot.acts.clear(); w.slots(200); }
        // a new process: only the key, the config and what the node answers
        let url = mock_node(&w);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let rpc = arbx::rpc::Rpc::new(url);
        let found = rt.block_on(live::recover(&rpc, &w.me, &live::known(&saved))).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].lp, found[0].side.clone()), (lp, w.side.clone()));
        let lim = w.bot.lim.clone(); let lanes = w.bot.lanes.clone();
        let mut b = Bot::new(key(1), lim, lanes, eyes::Core::new(eyes::Cfg { hindsight: false, ..Default::default() }));
        b.bh = ([33; 32], w.now); b.last_msg = w.now; b.balance = Some(w.wallet());
        live::take_over(&mut b, found, &saved, w.now);
        w.bot = b;
        assert_eq!(w.bot.pos.len(), 1);
        if left_meanwhile { assert_eq!(w.bot.pos[0].phase, Phase::Leaving, "he had left: out at once"); }
        else {
            assert_eq!(w.bot.pos[0].phase, Phase::Open);
            w.slots(2); w.swap(SOL, false); w.trade_norm(SOL / 50); w.tick(); assert!(w.land().is_empty());
            w.op_leaves(false);
            assert!(w.journal("leaving")[0]["ready_before"] == true);
        }
        let r = w.land();
        assert!(r.iter().any(|x| x.0 == "out" && x.1.is_none()), "{r:?}");
        finish(&mut w);
        w.slots(220); w.tick(); w.land();
        println!("restart ({}): {:+.5} SOL, wallet against the book: {} lamports", if left_meanwhile { "he left meanwhile" } else { "he stayed" }, gain(&w), w.wallet() as i64 - 3 * SOL as i64 + COUNTER as i64 - w.bot.realized);
        assert_eq!(w.sim.tokens(&w.mine().lp) + w.sim.tokens(&w.mine().coin), 0);
    }
}
/// a node on 127.0.0.1 that answers the two calls of the recovery from the simulator's accounts as they stand now
fn mock_node(w: &World) -> String {
    use base64::Engine as _;
    use std::io::{Read, Write};
    let b58 = arbx::tx::b58;
    let js = |k: &Pk| -> serde_json::Value { w.sim.get(k).map_or(serde_json::Value::Null, |a| serde_json::json!({"lamports": a.lamports, "owner": b58(&a.owner.to_bytes()), "data": [base64::engine::general_purpose::STANDARD.encode(&a.data), "base64"], "executable": false, "rentEpoch": 0, "space": a.data.len()})) };
    let m = w.mine();
    let mut all: std::collections::HashMap<String, serde_json::Value> = std::collections::HashMap::new();
    let mut ks = facts::keys(&w.side.pool, &w.coin);
    ks.extend([w.side.pool, w.side.lp_mint, w.coin, w.side.base_vault, w.side.quote_vault, w.norm.base_vault, w.norm.quote_vault, ata(&pkof(&key(2)), &w.side.lp_mint, &TOKEN_2022)]);
    for k in ks { all.insert(b58(&k), js(&k)); }
    let own: Vec<serde_json::Value> = [m.lp, m.coin].iter().filter(|k| w.sim.get(k).is_some()).map(|k| serde_json::json!({"pubkey": b58(k), "account": js(k)})).collect();
    let slot = w.slot;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || for s in l.incoming() {
        let Ok(mut s) = s else { return };
        let (all, own) = (all.clone(), own.clone());
        std::thread::spawn(move || {
            let (mut buf, mut x) = (Vec::new(), [0u8; 65_536]);
            let (body, _) = loop {
                let n = s.read(&mut x).unwrap_or(0); if n == 0 { return; } buf.extend(&x[..n]);
                let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
                let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
                if buf.len() >= h + 4 + len { break (buf[h + 4..h + 4 + len].to_vec(), len); }
            };
            let q: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let v = match q["method"].as_str().unwrap() {
                "getMultipleAccounts" => serde_json::Value::Array(q["params"][0].as_array().unwrap().iter().map(|k| all.get(k.as_str().unwrap()).cloned().unwrap_or(serde_json::Value::Null)).collect()),
                "getTokenAccountsByOwner" => serde_json::json!(own),
                m => panic!("the recovery asks for {m}"),
            };
            let r = serde_json::json!({"jsonrpc": "2.0", "id": q["id"], "result": {"context": {"slot": slot}, "value": v}}).to_string();
            let _ = write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{r}", r.len());
        });
    });
    url
}

/// HOW LONG from his withdrawal's arrival (decoded message in hand) to our signed exit in the senders' hands
#[test]
fn time_to_the_exit() {
    let mut us = Vec::new();
    for _ in 0..12 {
        let mut w = World::new(Set { lanes: 3, ..Set::default() });
        w.enter();
        for _ in 0..3 { w.slots(2); w.swap(SOL, false); w.tick(); w.land(); }
        let o = pkof(&key(2));
        let lp = w.sim.tokens(&ata(&o, &w.side.lp_mint, &TOKEN_2022));
        let i = ix::withdraw(&w.side, o, lp, 0, 0);
        let k = key(2); let raw = w.sign(&k, &[i]);
        let r = w.sim.run(&raw);
        let evs: Vec<E> = r.evs.iter().filter_map(|e| ev::event(e)).collect();
        let m = Msg { tx: Tx { slot: w.slot, idx: 500, sig: [5; 64], signer: o, bt: 0, t: w.now, evs }, keys: vec![], ok: true, fee: 0, err: None };
        let t = std::time::Instant::now();
        w.bot.on_msg(m, w.now);
        let d = t.elapsed();
        assert_eq!(w.bot.acts.len(), 9);
        us.push(d.as_nanos() as f64 / 1e3);
    }
    us.sort_by(|a, b| a.total_cmp(b));
    println!("his withdrawal in hand -> nine signed exits handed over: median {:.1} us, worst {:.1} us", us[us.len() / 2], us[us.len() - 1]);
}

/// the feed loses our own transactions: the wallet on chain puts the bot's picture right, for a lost entry and for a lost exit
#[test]
fn our_own_transactions_never_seen_on_the_feed() {
    let held = |w: &World| vec![(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))];
    let mut w = World::new(Set::default());
    w.to_decision();
    let v = w.acts();
    assert!(w.sim.run(&v[0].raw).err.is_none()); // it lands, nobody tells us
    let lp = w.sim.tokens(&w.mine().lp);
    assert!(lp > 0);
    for i in 0..5 { w.slots(45); w.trade_norm(SOL / 100); let (h, s, n) = (held(&w), w.slot, w.now); let un = w.bot.reconcile(&h, s, n); assert!(un.is_empty()); if i == 0 { assert_eq!(w.bot.pos[0].phase, Phase::Entering, "one answer is not enough"); } }
    assert_eq!((w.bot.pos[0].phase, w.bot.pos[0].lp), (Phase::Open, lp));
    // he leaves; our exit lands, but again nobody tells us
    w.slots(2); w.swap(SOL, false); w.tick(); w.land();
    w.op_leaves(false);
    let v = w.acts();
    assert!(w.sim.run(&v[0].raw).err.is_none());
    assert_eq!(w.bot.pos[0].phase, Phase::Leaving);
    for _ in 0..3 { w.slots(45); w.trade_norm(SOL / 100); let (h, s, n) = (held(&w), w.slot, w.now); w.bot.reconcile(&h, s, n); }
    assert_eq!(w.bot.pos[0].phase, Phase::Selling, "{:?}", w.logs().last());
    finish(&mut w);
    assert_eq!(w.sim.tokens(&w.mine().lp) + w.sim.tokens(&w.mine().coin), 0);
    // a deposit of ours in a pool the bot has no position for is named, so that the driver can take it over
    let mut w = World::new(Set::default());
    let h = vec![(w.side.pool, 5_000_000, 0)];
    let (s, n) = (w.slot + 100, w.now);
    assert!(w.bot.reconcile(&h, s, n).is_empty());
    assert_eq!(w.bot.reconcile(&h, s + 100, n), vec![w.side.pool]);
}
/// stopped between the withdrawal and the sale: the coins are found and sold
#[test]
fn restart_with_unsold_coins() {
    let mut w = World::new(Set::default());
    w.enter();
    w.slots(3); w.swap(5 * SOL, false); w.tick(); w.land();
    w.op_leaves(false);
    let v = w.acts();
    assert!(w.run(&v[1].raw).err.is_none(), "the withdrawal alone");
    let saved = w.bot.state();
    w.slots(100);
    let url = mock_node(&w);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let found = rt.block_on(live::recover(&arbx::rpc::Rpc::new(url), &w.me, &live::known(&saved))).unwrap();
    assert_eq!((found.len(), found[0].lp), (1, 0));
    let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), eyes::Core::new(eyes::Cfg { hindsight: false, ..Default::default() }));
    b.bh = ([33; 32], w.now); b.last_msg = w.now;
    live::take_over(&mut b, found, &saved, w.now);
    w.bot = b;
    assert_eq!(w.bot.pos[0].phase, Phase::Selling);
    w.tick(); w.land(); finish(&mut w);
    assert_eq!(w.sim.tokens(&w.mine().coin), 0);
    println!("coins left over from before the restart are sold; the whole deposit {:+.5} SOL", gain(&w));
}
/// THE PROGRAM IS REPLACED: nothing new goes in, and an open deposit is left at once (fault 7 of the review; until then it stayed in)
#[test]
fn a_new_program_version_stops_entries_and_ends_the_open_ones() {
    let head = |slot: u64| -> facts::Acc { let mut d = vec![3, 0, 0, 0]; d.extend(slot.to_le_bytes()); d.resize(45, 0); Some(([2; 32], d)) };
    let ok = [head(facts::TESTED[0].2), head(facts::TESTED[1].2)];
    assert!(facts::programs(&ok).is_empty());
    let new = facts::programs(&[head(facts::TESTED[0].2 + 9), head(facts::TESTED[1].2)]);
    assert!(new.len() == 1 && new[0].contains("was replaced"), "{new:?}");
    assert_eq!(facts::programs(&[None, None]).len(), 2);
    // a node that hangs months behind shows an older version: no entry, but nothing was replaced and nobody runs
    let older = facts::programs(&[head(facts::TESTED[0].2 - 9), head(facts::TESTED[1].2)]);
    assert!(older.len() == 1 && !older[0].contains(facts::REPLACED), "{older:?}");
    let mut w = World::new(Set::default());
    w.bot.programs = Some(new.clone());
    w.to_decision(); assert!(w.acts().is_empty());
    assert!(w.journal("live: not entered")[0]["no"].to_string().contains("was replaced"));
    let mut w = World::new(Set::default());
    w.bot.programs = None;
    w.to_decision(); assert!(w.acts().is_empty() && w.bot.pos.is_empty());
    let mut w = World::new(Set::default());
    w.enter();
    w.bot.programs = Some(older); w.slots(3); w.swap(SOL, false); w.tick(); assert!(w.land().is_empty());
    w.bot.programs = Some(vec!["the deploy slot of PumpSwap cannot be read".into()]); w.slots(3); w.swap(SOL, false); w.tick(); assert!(w.land().is_empty());
    w.bot.programs = Some(new);
    w.slots(1); w.tick();
    assert!(w.journal("leaving")[0]["why"].as_str().unwrap().contains("was replaced") && w.journal("leaving")[0]["urgent"] == true);
    let r = w.land(); assert!(r[0].0 == "out" && r[0].1.is_none(), "{r:?}");
    finish(&mut w);
}

/// everything that can cost the whole deposit, with older coins in mind, and the limits of the small test
#[path = "more/attacks.rs"] mod attacks;
