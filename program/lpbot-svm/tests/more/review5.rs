// FIFTH LOOK: random lives beside TWO nodes that lag, are mute or have only an empty list (build 5). Made from review4.rs (only the wallet closes a deposit; withdrawals believed without a word; whose coins with several nodes)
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

/// one look at the wallet as the driver does it: (slot when it arrives, [(node, what it shows)])
type Look = (u64, Vec<(usize, live::Seen)>);
/// node = (slots behind, what: 0 well, 1 mute, 2 only its list, and that is empty, 3 fresh slot but an empty list, accounts well). A look that has a mute node takes 3 s
fn ask2(w: &mut World, old: &std::collections::VecDeque<(u64, Held)>, nodes: &[(u64, u8); 2]) -> Option<Look> {
    let mut all = vec![]; let mut wait = 1; for (i, (lag, how)) in nodes.iter().enumerate() { if *how == 1 { wait = 14; continue; } let Some((s, h)) = old.iter().rev().find(|x| x.0 + lag <= w.slot) else { continue };
        let mut h = asked(w, h); let blind = if *how == 2 { for x in &mut h { (x.1, x.2) = (0, 0); } h.iter().map(|x| x.0).collect() } else { vec![] }; for p in w.bot.over() { if !h.iter().any(|x| x.0 == p) { h.push((p, 0, 0)); } } all.push((i, live::Seen { slot: *s, held: h, blind })); }
    (!all.is_empty()).then_some((w.slot + wait, all))
}
fn arrive(w: &mut World, all: &[Pit], mut l: Vec<(usize, live::Seen)>) { let top = w.bot.top(); l.retain(|x| x.1.slot + live::STALE >= top); if std::env::var("SOLO").is_ok() { let hi = l.iter().map(|x| x.1.slot).max().unwrap_or(0); l.retain(|x| x.1.slot == hi); l.truncate(1); } let v: Vec<_> = live::together(&w.bot.book(), &l).into_iter().map(|h| h.0).collect(); let n = w.now; let un = w.bot.looked(&v, n);
    if !un.is_empty() { let keys: Vec<Pk> = all.iter().flat_map(|p| { let m = ix::Mine::new(w.me, p.coin, &p.side); [m.lp, m.coin] }).collect(); if let Ok(f) = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(w, &keys, &[])), &w.me, &[])) { let f: Vec<_> = f.into_iter().filter(|f| un.contains(&f.side.pool) && !w.bot.pos.iter().any(|p| p.side.pool == f.side.pool && p.phase != Phase::Done)).collect(); if !f.is_empty() { live::found_late(&mut w.bot, f, &Value::Null, n); } } } }
fn draw(w: &mut World, bad: bool) -> [(u64, u8); 2] { let mut f = |w: &mut World| { let lag = [1u64, 2, 10, 30, 45, 58][w.rnd(6) as usize]; let how = if bad { [0u8, 0, 0, 0, 1, 2][w.rnd(6) as usize] } else { 0 }; (lag, how) }; let mut n = [f(w), f(w)]; if n.iter().all(|x| x.1 != 0) { n[w.rnd(2) as usize].1 = 0; } n }
struct End { wait: u64, real: Option<bool>, left: f64, lp: u64, open: usize, over: i64, trip: String, stuck: bool, gifts: u64 }
/// one life in any order of events. Nodes that look are 1 to 55 slots late; `gifts`: a stranger sends coins and provider tokens, also in the middle of an exit
fn one(seed: u64, four: bool, gifts: bool, blind: bool, tr: bool) -> End {
    let (mut w, all) = if four { four_open() } else { let w = five_open(); let p = pit(&w); (w, vec![p]) }; w.seed = seed * 15_485_863 + 11;
    let w0 = w.bot.balance0.map_or(w.wallet() as i64 - w.bot.pos.iter().map(|p| p.flow).sum::<i64>(), |b| b as i64); w.bot.balance0 = Some(w0 as u64); // the driver sets it before the first deposit
    // a stranger with provider tokens of every side pool, for his gifts
    for p in &all { pick(&mut w, p); let (k, s) = (pkof(&key(3)), w.side.clone()); let x = w.chain().sup / 500; w.by(3, vec![build::create_ata_idempotent_ix(k, k, s.lp_mint, *TOKEN_2022), ix::deposit(&s, k, x, 1_000 * SOL, OPC)]); }
    let mut gone = vec![false; all.len()]; let (mut gc, mut gl) = (vec![0u64; all.len()], vec![0u64; all.len()]); let (mut old, mut lost, mut hidden, mut given, mut told): (std::collections::VecDeque<(u64, Held)>, Vec<bot::Out>, Vec<[u8; 64]>, u64, usize) = (Default::default(), vec![], vec![], 0, 0);
    let step = |w: &mut World, old: &mut std::collections::VecDeque<(u64, Held)>| { let h = all_of(w, &all); old.push_back((w.slot, h)); while old.front().is_some_and(|x| x.0 + 75 < w.slot) { old.pop_front(); } };
    let mut real = None; let (mut empty, mut wait_) = (None, 0u64); let mut nodes = draw(&mut w, true); let mut way: Vec<Look> = vec![]; let mut last = 0u64;
    for _ in 0..220 {
        if w.rnd(12) == 0 { nodes = draw(&mut w, true); if tr { println!("   NODES {nodes:?}"); } }
        if way.is_empty() && w.slot >= last + if w.bot.waiting() { 5 } else { 14 } { last = w.slot; if let Some(l) = ask2(&mut w, &old, &nodes) { way.push(l); } }
        if way.first().is_some_and(|l| l.0 <= w.slot) { let l = way.remove(0); arrive(&mut w, &all, l.1); }
        if w.bot.open_count() > 0 && gone.iter().all(|g| *g) && all_of(&w, &all).iter().zip(&gl).all(|(h, g)| h.1 < 10_000 + g) && all_of(&w, &all).iter().zip(&gc).all(|(h, g)| h.2 <= *g) { let e = *empty.get_or_insert(w.slot); wait_ = wait_.max(w.slot - e); } else { empty = None; }
        let n = 1 + w.rnd(5); w.slots(n); let i = w.rnd(all.len() as u64) as usize; pick(&mut w, &all[i]);
        if tr { for l in w.bot.log.iter().skip(told) { if l["ev"] != "accounts read" { println!("   {}", l.to_string().chars().take(300).collect::<String>()); } } told = w.bot.log.len(); println!("@{} {:?} | {:?}", w.slot, w.bot.pos.iter().map(|p| (p.phase, p.lp, p.coins, p.proofs.len(), p.undone.len(), p.flow)).collect::<Vec<_>>(), all_of(&w, &all).iter().map(|h| (h.1, h.2)).collect::<Vec<_>>()); }
        match w.rnd(20) {
            0 if !gone[i] => { let b = w.high(); w.swap(SOL, b); }
            1 => { w.confirm = [Some(60), Some(1), Some(2), Some(20), None][w.rnd(5) as usize]; }
            2 | 3 if !gone[i] => { gone[i] = true; w.op_leaves(false); }
            4 | 5 | 6 | 7 => {}
            8 => { let t = w.now; if let Some(o) = lost.pop() { let s = w.slot; w.bot.landed_hint(&o.sig, s, true, t); } }
            9 => { let t = w.now; if let Some(g) = hidden.pop() { let v = w.hist.iter().find(|t| t["transaction"]["signatures"][0] == bs58::encode(g).into_string().as_str()).cloned(); if let Some((m, _)) = v.and_then(|v| node::message(&v, &g)) { let s = m.tx.slot; if m.ok { w.bot.landed_hint(&g, s, true, t); w.bot.on_node(m, t); } } } }
            10 | 11 if !four && w.rnd(6) == 0 => { let st = w.bot.state(); if tr { println!("   RESTART"); } restart(&mut w, &st); told = 0; }
            12 if gifts => { let x = [1u64, 700_000, 3_000_000, 40_000_000][w.rnd(4) as usize]; let c = w.mine().coin; if w.sim.get(&c).is_some_and(|a| a.data.len() >= 72) { let h = w.sim.tokens(&c); put(&mut w, &c, h + x); given += 1; gc[i] += x; if tr { println!("   GIFT {x} coins"); } } }
            13 if gifts => { let x = [5u64, 9_999, 12_000, 1_000_000][w.rnd(4) as usize]; let p = all[i].clone(); if gift_lp(&mut w, &p, x) { gl[i] += x; } given += 1; if tr { println!("   GIFT {x} provider tokens"); } }
            14 | 15 => balance(&mut w),
            _ => w.trade_norm(SOL / 1000),
        }
        if w.rnd(3) == 0 { super::review3::ask(&mut w); }
        w.tick(); if real.is_none() && w.bot.trip.as_ref().is_some_and(|t| t.contains("still in")) { real = Some(all_of(&w, &all).iter().zip(&gl).any(|(h, g)| h.1 >= 10_000 + g)); }
        for o in w.acts() { let k = w.rnd(8); let tag = o.tag; let r = match k { 0 => { lost.push(o); None }, 1 => Some(dropped(&mut w, &o.raw)), 2 => { let r = unseen(&mut w, &o.raw); if r { hidden.push(o.sig); } Some(r) } _ => Some(w.run(&o.raw).err.is_none()) }; if tr { println!("     @{} {tag} {} {r:?}", w.slot, ["lost", "DROPPED", "UNSEEN", "real"][(k as usize).min(3)]); } }
        step(&mut w, &mut old);
    }
    w.confirm = Some(2); for i in 0..all.len() { if !gone[i] { pick(&mut w, &all[i]); w.op_leaves(false); } } let mut stuck = true; empty = None; nodes = [draw(&mut w, false)[0], draw(&mut w, true)[1]];
    for _ in 0..500 {
        w.slots(3); let i = w.rnd(all.len() as u64) as usize; pick(&mut w, &all[i]); w.trade_norm(SOL / 1000); super::review3::ask(&mut w); w.tick(); for o in w.acts() { w.run(&o.raw); } step(&mut w, &mut old);
        if way.is_empty() && w.slot >= last + if w.bot.waiting() { 5 } else { 14 } { last = w.slot; if let Some(l) = ask2(&mut w, &old, &nodes) { way.push(l); } }
        if way.first().is_some_and(|l| l.0 <= w.slot) { let l = way.remove(0); arrive(&mut w, &all, l.1); }
        if w.bot.open_count() > 0 && all_of(&w, &all).iter().zip(&gl).all(|(h, g)| h.1 < 10_000 + g) && all_of(&w, &all).iter().zip(&gc).all(|(h, g)| h.2 <= *g) { let e = *empty.get_or_insert(w.slot); wait_ = wait_.max(w.slot - e); }
        if tr { for l in w.bot.log.iter().skip(told) { if l["ev"] != "accounts read" { println!("   {}", l.to_string().chars().take(300).collect::<String>()); } } told = w.bot.log.len(); }
        if w.bot.open_count() == 0 && all_of(&w, &all).iter().zip(&gl).all(|(h, g)| h.1 < 10_000 + g) { stuck = false; break; }
    }
    for _ in 0..40 { w.slots(23); w.trade_norm(SOL / 1000); w.tick(); w.land(); read_all(&mut w, blind); balance(&mut w); let h = all_of(&w, &all); let s = w.slot; look(&mut w, &all, &h, s); }
    let h = all_of(&w, &all); let left = all.iter().zip(&h).zip(&gc).map(|((p, h), g)| if h.2 > *g { worth_of(&w, &p.norm.pool, h.2 - g) } else { 0.0 }).sum();
    if tr { for l in w.bot.log.iter().skip(told) { println!("   {}", l.to_string().chars().take(300).collect::<String>()); } }
    End { wait: wait_, real, left, lp: h.iter().zip(&gl).map(|(h, g)| h.1.saturating_sub(*g)).max().unwrap(), open: w.bot.open_count(), over: w.bot.realized - (w.wallet() as i64 - w0), trip: w.bot.trip.clone().unwrap_or_default(), stuck, gifts: given }
}
fn many(name: &str, four: bool, gifts: bool, blind: bool, n: u64) {
    let only = std::env::var("ONLY").ok().map(|s| s.parse::<u64>().unwrap()); let (mut coins, mut lp, mut stuck, mut less, mut better, mut worse, mut trips, mut given, mut wait) = (vec![], vec![], vec![], vec![], (0i64, 0), 0i64, std::collections::BTreeMap::<String, u32>::new(), 0, vec![]);
    let from = std::env::var("FROM").map_or(0u64, |s| s.parse().unwrap()); for s in from..from + std::env::var("SEEDS").map_or(n, |s| s.parse().unwrap()) { if only.is_some_and(|o| o != s) { continue; }
        let e = one(s, four, gifts, blind, only.is_some()); if e.trip.contains("still in") { println!("LATE seed {s}: provider tokens of a pool really still in when it was said: {:?} | {}", e.real, e.trip); } given += e.gifts; wait.push((e.wait, s));
        if e.left > 0.0005 { coins.push((s, (e.left * 1e4).round() / 1e4)); } if e.lp >= 10_000 { lp.push((s, e.lp)); } if e.stuck || e.open > 0 { stuck.push(s); } if e.trip.contains("LESS") { less.push(s); }
        if e.over > better.0 { better = (e.over, s); } worse = worse.min(e.over); *trips.entry(e.trip.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect::<String>().replace("##", "#").replace("##", "#")).or_default() += 1;
    } wait.sort(); let q = |f: f64| wait.get(((wait.len() as f64 - 1.0) * f) as usize).copied().unwrap_or_default();
    println!("W {name}: coins left (seed, SOL) {coins:?}; provider tokens left {lp:?}; not over {stuck:?}; stopped for missing SOL {less:?}; the book at most {:+.4} better (seed {}) and {:+.4} worse than the wallet; {given} gifts; slots between empty and closed: median {:?}, 90 % {:?}, most {:?}; stops {trips:?}", better.0 as f64 / 1e9, better.1, worse as f64 / 1e9, q(0.5), q(0.9), q(1.0));
}
#[test] fn z1_one_deposit_two_nodes() { many("one deposit, two nodes", false, false, false, 100) }
#[test] fn z2_one_deposit_gifts_two_nodes() { many("one deposit, gifts, two nodes", false, true, false, 100) }
#[test] fn z3_four_deposits_two_nodes() { many("four deposits, two nodes", true, false, false, 50) }
#[test] fn z4_four_deposits_gifts_two_nodes() { many("four deposits, gifts, two nodes", true, true, false, 50) }

/// A1. THE DEPOSIT IS OVER AND ITS TWO ACCOUNTS ARE CLOSED. One and the same node says so by address, but its list still names them, at a fresh slot. "By address decides"?
#[test] fn a1_the_accounts_are_closed_and_a_list_still_names_them() {
    let w = five_open(); let m = w.mine(); let lp = w.sim.tokens(&m.lp); let inner = arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[m.lp, m.coin])); let own = [arbx::tx::b58(&m.lp), arbx::tx::b58(&m.coin)];
    let r = arbx::rpc::Rpc::new(serve(move |q| { let n = q["method"].as_str().unwrap(); let mut v = wait(inner.call(n, q["params"].clone())).unwrap(); if n == "getMultipleAccounts" { for (i, k) in q["params"][0].as_array().unwrap().iter().enumerate() { if own.iter().any(|o| *k == o.as_str()) { v["value"][i] = Value::Null; } } } v }));
    for (t, open, also) in [("still in the book", vec![(w.side.pool, w.coin)], vec![]), ("over", vec![], vec![w.side.pool])] { let s = wait(live::look_now(&r, &w.me, &open, &also)).unwrap(); let by = wait(live::in_account(&r, &w.me, &w.side.lp_mint)).unwrap(); println!("A1 {t}: by address {by:?}, the look says {:?}, blind {}", s.held.iter().map(|h| (h.1, h.2)).collect::<Vec<_>>(), s.blind.len()); let _ = lp; }
}
/// A2. How many provider tokens does the exit ask for, when the book has more than there are?
#[test] fn a2_one_node_shows_twice_as_much() {
    for twice in [false, true] { let mut w = five_open(); let m = w.mine(); let l = w.sim.tokens(&m.lp); let c = w.sim.tokens(&m.coin); if twice { for _ in 0..2 { w.slots(93); w.trade_norm(SOL / 1000); let s = w.slot; let p = w.side.pool; let book = w.bot.book(); let v = live::together(&book, &[(0, live::Seen { slot: s, held: vec![(p, l, c)], blind: vec![] }), (1, live::Seen { slot: s, held: vec![(p, 2 * l, c)], blind: vec![] })]); let n = w.now; w.bot.looked(&v.into_iter().map(|h| h.0).collect::<Vec<_>>(), n); } }
        println!("A2 the book has {} of {l}", w.bot.book()[0].1); let b0 = w.wallet(); w.op_leaves(false); let (s0, mut sent, mut ok) = (w.slot, 0, 0); for _ in 0..190 { for o in w.acts() { sent += 1; ok += usize::from(w.run(&o.raw).err.is_none()); } w.slots(1); w.tick(); } println!("   {} slots after he left: {} provider tokens still in, {sent} sent, {ok} went through, the wallet {:+.4}; stopped for good {:?}", w.slot - s0, w.sim.tokens(&m.lp), (w.wallet() as i64 - b0 as i64) as f64 / 1e9, w.bot.trip); }
}
