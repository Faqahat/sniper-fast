// FOURTH LOOK: attacks on what is new in build 4 (only the wallet closes a deposit; withdrawals believed without a word; whose coins with several nodes)
use super::*;
use super::faults::{chain_node, restart};
use super::proofs::dropped;
use super::second::{five_open, four_open, switch};
use super::as_node;

fn worth_of(w: &World, norm: &Pk, c: u64) -> f64 { w.bot.core.now_of(norm).map_or(0, |n| n.st().sell_out(c.max(1)).unwrap_or(0)) as f64 / 1e9 }
fn unseen(w: &mut World, raw: &[u8]) -> bool { w.idx += 1; let b0 = w.wallet(); let r = w.sim.run(raw); let b1 = w.wallet(); let v = as_node(raw, &r, w.slot, b0, b1); w.hist.push(v); r.err.is_none() }
fn read_all(w: &mut World, blind: bool) { let n = w.now; let mut v = w.bot.to_settle(n); v.extend(w.bot.unsettled.iter().cloned()); if v.is_empty() { return; } let rpc = arbx::rpc::Rpc::new(serve(history(w))); for x in v { let p: Pk = bs58::decode(&x.pool).into_vec().unwrap().try_into().unwrap(); let r = if blind { None } else { wait(node::settle(&rpc, w.me, &x, &Default::default())).ok() }; w.bot.settled(p, r); } }
fn balance(w: &mut World) { let (b, s) = (w.wallet(), w.slot); w.bot.balance_at(b, s); }
/// what lies in the wallet, pool by pool, as `look_now` tells it: the open deposits with their coins, and other pools with provider tokens of ours
type Held = Vec<(Pk, u64, u64)>;
fn all_of(w: &World, all: &[Pit]) -> Held { all.iter().map(|p| { let m = ix::Mine::new(w.me, p.coin, &p.side); (p.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin)) }).collect() }
fn asked(w: &World, h: &Held) -> Held { h.iter().filter_map(|x| if w.bot.pos.iter().any(|p| p.side.pool == x.0 && p.phase != Phase::Done) { Some(*x) } else if x.1 >= 10_000 { Some((x.0, x.1, 0)) } else { None }).collect() }
fn look(w: &mut World, all: &[Pit], h: &Held, slot: u64) { let (h, n) = (asked(w, h), w.now); let un = w.bot.reconcile(&h, slot, n); if !un.is_empty() { let keys: Vec<Pk> = all.iter().flat_map(|p| { let m = ix::Mine::new(w.me, p.coin, &p.side); [m.lp, m.coin] }).collect(); if let Ok(f) = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(w, &keys, &[])), &w.me, &[])) { let f: Vec<_> = f.into_iter().filter(|f| un.contains(&f.side.pool) && !w.bot.pos.iter().any(|p| p.side.pool == f.side.pool && p.phase != Phase::Done)).collect(); if !f.is_empty() { live::found_late(&mut w.bot, f, &Value::Null, n); } } } }
/// a stranger puts provider tokens of the side pool into our account
fn gift_lp(w: &mut World, p: &Pit, x: u64) -> bool { let (k, s) = (pkof(&key(3)), p.side.clone()); let m = ix::Mine::new(w.me, p.coin, &p.side); if w.sim.get(&m.lp).is_none_or(|a| a.data.len() < 72) { return false; } let from = ata(&k, &s.lp_mint, &TOKEN_2022); let have = w.sim.tokens(&from); if have < x { return false; } let ours = w.sim.tokens(&m.lp); put(w, &from, have - x); put(w, &m.lp, ours + x); true }
fn put(w: &mut World, a: &Pk, n: u64) { let mut x = w.sim.get(a).unwrap(); x.data[64..72].copy_from_slice(&n.to_le_bytes()); w.sim.set(a, x); }

struct End { left: f64, lp: u64, open: usize, over: i64, trip: String, stuck: bool, gifts: u64 }
/// one life in any order of events. Nodes that look are 1 to 55 slots late; `gifts`: a stranger sends coins and provider tokens, also in the middle of an exit
fn one(seed: u64, four: bool, gifts: bool, blind: bool, tr: bool) -> End {
    let (mut w, all) = if four { four_open() } else { let w = five_open(); let p = pit(&w); (w, vec![p]) }; w.seed = seed * 15_485_863 + 11;
    let w0 = w.bot.balance0.map_or(w.wallet() as i64 - w.bot.pos.iter().map(|p| p.flow).sum::<i64>(), |b| b as i64); w.bot.balance0 = Some(w0 as u64); // the driver sets it before the first deposit
    // a stranger with provider tokens of every side pool, for his gifts
    for p in &all { pick(&mut w, p); let (k, s) = (pkof(&key(3)), w.side.clone()); let x = w.chain().sup / 500; w.by(3, vec![build::create_ata_idempotent_ix(k, k, s.lp_mint, *TOKEN_2022), ix::deposit(&s, k, x, 1_000 * SOL, OPC)]); }
    let mut gone = vec![false; all.len()]; let (mut gc, mut gl) = (vec![0u64; all.len()], vec![0u64; all.len()]); let (mut old, mut lost, mut hidden, mut given, mut told): (std::collections::VecDeque<(u64, Held)>, Vec<bot::Out>, Vec<[u8; 64]>, u64, usize) = (Default::default(), vec![], vec![], 0, 0);
    let step = |w: &mut World, old: &mut std::collections::VecDeque<(u64, Held)>| { let h = all_of(w, &all); old.push_back((w.slot, h)); while old.front().is_some_and(|x| x.0 + 55 < w.slot) { old.pop_front(); } };
    for _ in 0..220 {
        let n = 1 + w.rnd(5); w.slots(n); let i = w.rnd(all.len() as u64) as usize; pick(&mut w, &all[i]);
        if tr { for l in w.bot.log.iter().skip(told) { if l["ev"] != "accounts read" { println!("   {}", l.to_string().chars().take(300).collect::<String>()); } } told = w.bot.log.len(); println!("@{} {:?} | {:?}", w.slot, w.bot.pos.iter().map(|p| (p.phase, p.lp, p.coins, p.proofs.len(), p.undone.len(), p.flow)).collect::<Vec<_>>(), all_of(&w, &all).iter().map(|h| (h.1, h.2)).collect::<Vec<_>>()); }
        match w.rnd(20) {
            0 if !gone[i] => { let b = w.high(); w.swap(SOL, b); }
            1 => { w.confirm = [Some(60), Some(1), Some(2), Some(20), None][w.rnd(5) as usize]; }
            2 | 3 if !gone[i] => { gone[i] = true; w.op_leaves(false); }
            4 | 5 | 6 => { let k = w.rnd(old.len().max(1) as u64) as usize; if let Some((s, h)) = old.get(k).cloned() { look(&mut w, &all, &h, s); } }
            7 => { if let Some((s, h)) = old.back().cloned() { look(&mut w, &all, &h, s); } }
            8 => { let t = w.now; if let Some(o) = lost.pop() { let s = w.slot; w.bot.landed_hint(&o.sig, s, true, t); } }
            9 => { let t = w.now; if let Some(g) = hidden.pop() { let v = w.hist.iter().find(|t| t["transaction"]["signatures"][0] == bs58::encode(g).into_string().as_str()).cloned(); if let Some((m, _)) = v.and_then(|v| node::message(&v, &g)) { let s = m.tx.slot; if m.ok { w.bot.landed_hint(&g, s, true, t); w.bot.on_node(m, t); } } } }
            10 | 11 if !four && w.rnd(6) == 0 => { let st = w.bot.state(); if tr { println!("   RESTART"); } restart(&mut w, &st); told = 0; }
            12 if gifts => { let x = [1u64, 700_000, 3_000_000, 40_000_000][w.rnd(4) as usize]; let c = w.mine().coin; if w.sim.get(&c).is_some_and(|a| a.data.len() >= 72) { let h = w.sim.tokens(&c); put(&mut w, &c, h + x); given += 1; gc[i] += x; if tr { println!("   GIFT {x} coins"); } } }
            13 if gifts => { let x = [5u64, 9_999, 12_000, 1_000_000][w.rnd(4) as usize]; let p = all[i].clone(); if gift_lp(&mut w, &p, x) { gl[i] += x; } given += 1; if tr { println!("   GIFT {x} provider tokens"); } }
            14 | 15 => balance(&mut w),
            _ => w.trade_norm(SOL / 1000),
        }
        if w.rnd(3) == 0 { super::review3::ask(&mut w); }
        w.tick();
        for o in w.acts() { let k = w.rnd(8); let tag = o.tag; let r = match k { 0 => { lost.push(o); None }, 1 => Some(dropped(&mut w, &o.raw)), 2 => { let r = unseen(&mut w, &o.raw); if r { hidden.push(o.sig); } Some(r) } _ => Some(w.run(&o.raw).err.is_none()) }; if tr { println!("     @{} {tag} {} {r:?}", w.slot, ["lost", "DROPPED", "UNSEEN", "real"][(k as usize).min(3)]); } }
        step(&mut w, &mut old);
    }
    w.confirm = Some(2); for i in 0..all.len() { if !gone[i] { pick(&mut w, &all[i]); w.op_leaves(false); } } let mut stuck = true;
    for _ in 0..500 {
        w.slots(3); let i = w.rnd(all.len() as u64) as usize; pick(&mut w, &all[i]); w.trade_norm(SOL / 1000); super::review3::ask(&mut w); w.tick(); for o in w.acts() { w.run(&o.raw); } step(&mut w, &mut old);
        if old.len() > 3 { let (s, h) = old[old.len() - 2].clone(); look(&mut w, &all, &h, s); }
        if tr { for l in w.bot.log.iter().skip(told) { if l["ev"] != "accounts read" { println!("   {}", l.to_string().chars().take(300).collect::<String>()); } } told = w.bot.log.len(); }
        if w.bot.open_count() == 0 && all_of(&w, &all).iter().zip(&gl).all(|(h, g)| h.1 < 10_000 + g) { stuck = false; break; }
    }
    for _ in 0..40 { w.slots(23); w.trade_norm(SOL / 1000); w.tick(); w.land(); read_all(&mut w, blind); balance(&mut w); let h = all_of(&w, &all); let s = w.slot; look(&mut w, &all, &h, s); }
    let h = all_of(&w, &all); let left = all.iter().zip(&h).zip(&gc).map(|((p, h), g)| if h.2 > *g { worth_of(&w, &p.norm.pool, h.2 - g) } else { 0.0 }).sum();
    if tr { for l in w.bot.log.iter().skip(told) { println!("   {}", l.to_string().chars().take(300).collect::<String>()); } }
    End { left, lp: h.iter().zip(&gl).map(|(h, g)| h.1.saturating_sub(*g)).max().unwrap(), open: w.bot.open_count(), over: w.bot.realized - (w.wallet() as i64 - w0), trip: w.bot.trip.clone().unwrap_or_default(), stuck, gifts: given }
}
fn many(name: &str, four: bool, gifts: bool, blind: bool, n: u64) {
    let only = std::env::var("ONLY").ok().map(|s| s.parse::<u64>().unwrap()); let (mut coins, mut lp, mut stuck, mut less, mut better, mut worse, mut trips, mut given) = (vec![], vec![], vec![], vec![], (0i64, 0), 0i64, std::collections::BTreeMap::<String, u32>::new(), 0);
    let from = std::env::var("FROM").map_or(0u64, |s| s.parse().unwrap()); for s in from..from + std::env::var("SEEDS").map_or(n, |s| s.parse().unwrap()) { if only.is_some_and(|o| o != s) { continue; }
        let e = one(s, four, gifts, blind, only.is_some()); given += e.gifts;
        if e.left > 0.0005 { coins.push((s, (e.left * 1e4).round() / 1e4)); } if e.lp >= 10_000 { lp.push((s, e.lp)); } if e.stuck || e.open > 0 { stuck.push(s); } if e.trip.contains("LESS") { less.push(s); }
        if e.over > better.0 { better = (e.over, s); } worse = worse.min(e.over); *trips.entry(e.trip.split(|c: char| c.is_ascii_digit()).next().unwrap_or("").to_string()).or_default() += 1;
    }
    println!("W {name}: coins left (seed, SOL) {coins:?}; provider tokens left {lp:?}; not over {stuck:?}; stopped for missing SOL {less:?}; the book at most {:+.4} better (seed {}) and {:+.4} worse than the wallet; {given} gifts; stops {trips:?}", better.0 as f64 / 1e9, better.1, worse as f64 / 1e9);
}
#[test] fn w1_one_deposit() { many("one deposit", false, false, false, 400) }
#[test] fn w2_one_deposit_and_gifts() { many("one deposit, gifts", false, true, false, 400) }
#[test] fn w3_four_deposits() { many("four deposits", true, false, false, 150) }
#[test] fn w4_four_deposits_and_gifts() { many("four deposits, gifts", true, true, false, 150) }
#[test] fn w5_no_history() { many("one deposit, no history", false, false, true, 200) }

/// W6. Whose coins: the first node lags (it has not seen the withdrawal, or nothing after the entry), the second one FAILS. Nobody says that half the
/// answer is missing
#[test]
fn w6_one_node_lags_and_the_other_fails() {
    let mut w = five_open(); w.confirm = Some(1); w.op_leaves(false); let v = w.acts(); let x = v.iter().find(|o| o.tag == "withdraw").unwrap().raw.clone(); assert!(w.run(&x).err.is_none()); let have = w.sim.tokens(&w.mine().coin); let out = bs58::encode(&x[1..65]).into_string();
    let node = |miss: &str, dead: bool| { let (h, miss) = (history(&w), miss.to_string()); arbx::rpc::Rpc::new(serve(move |q| { if dead { return Value::Null; } let v = h(q); match q["method"].as_str().unwrap() { "getSignaturesForAddress" => Value::Array(v.as_array().unwrap().iter().filter(|t| t["signature"] != miss.as_str()).cloned().collect()), "getTransaction" if q["params"][0] == miss.as_str() => Value::Null, _ => v } })) };
    for (t, rpcs) in [("both well", vec![node("", false), node("", false)]), ("the first lags, the second is well", vec![node(&out, false), node("", false)]), ("the first lags, the second fails", vec![node(&out, false), node("", true)]), ("the first fails, the second lags", vec![node("", true), node(&out, false)]), ("both lag", vec![node(&out, false), node(&out, false)])] {
        let o = wait(node::ours_of(&rpcs, w.me, w.coin)); let r = o.map(|o| (o.coins, o.was)).map_err(|e| format!("{e:#}")); println!("W6 {t}: {have} coins lie there, ours are {r:?}");
    }
}
/// W7. Refused for hours without a word from the operator: does anything ever say STOPPED FOR GOOD (that is all the alarm knows of a program that lives)?
#[test]
fn w7_stuck_and_nobody_says_so() {
    for (t, bit, why) in [("withdrawals refused, he left", 4u8, 0), ("withdrawals refused, the stop file", 4, 1), ("sales refused, he left", 16, 0), ("sales refused, the stop file", 16, 1)] {
        let (mut w, all) = four_open(); for p in &all { pick(&mut w, p); if why == 0 { w.op_leaves(false); } } if why == 1 { w.bot.halt("the stop file"); } switch(&mut w, bit, true); let t0 = w.slot;
        while w.slot < t0 + 60 * 60 * 1_000 / 216 { w.slots(4); if w.slot % 5 == 0 { pick(&mut w, &all[0]); w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.run(&o.raw); } }
        let h = all_of(&w, &all); println!("W7 {t}: after one hour {} open, {} with provider tokens, coins worth {:.4} SOL; stopped for good: {:?}", w.bot.open_count(), h.iter().filter(|h| h.1 > 0).count(), all.iter().zip(&h).map(|(p, h)| worth_of(&w, &p.norm.pool, h.2)).sum::<f64>(), w.bot.trip);
    }
}
