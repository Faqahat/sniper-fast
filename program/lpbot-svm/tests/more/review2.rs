// SECOND REVIEW: variations the author did not test. They print; the verdict is in the report
use super::*;
use super::faults::chain_node;
use super::proofs::{dropped, open};
use crate::bot::Facts as F;

/// the example config's five senders
fn real_lanes(w: &mut World) { let t = |i: usize| vec![pkof(&key(50 + i as u8))]; w.bot.lanes = vec![Lane { name: "staked-rpc".into(), tips: vec![], tip: 0 }, Lane { name: "tpu-direct".into(), tips: vec![], tip: 0 }, Lane { name: "helius-swqos".into(), tips: t(2), tip: 200_000 }, Lane { name: "nozomi".into(), tips: t(3), tip: 1_000_000 }, Lane { name: "astralane".into(), tips: t(4), tip: 1_000_000 }]; w.bot.lim.exit_only = vec!["nozomi".into(), "astralane".into()]; }
fn five() -> Set { Set { lanes: 5, ..set() } }
fn found(w: &World, known: &[(Pk, Pk)]) -> Vec<live::Found> { let m = w.mine(); wait(live::recover(&arbx::rpc::Rpc::new(chain_node(w, &[m.lp, m.coin], &[])), &w.me, known)).unwrap() }

/// 15, another road: the stream misses our ENTRY, the wallet look finds it while the deposit is still "entering"; the history cannot be read
#[test]
fn s1_the_entry_was_not_seen() {
    let mut w = World::new(set()); w.to_decision(); let w0 = w.wallet() as i64;
    let v = w.acts(); assert!(w.sim.run(&v[0].raw).err.is_none()); // on the chain, never on the stream
    for i in 1..200u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.sim.run(&o.raw); }
        if i == 93 || i == 186 { let m = w.mine(); let h = [(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))]; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); } }
    println!("S1 after two looks: {:?}, flow {}", w.bot.pos[0].phase, w.bot.pos[0].flow);
    w.op_leaves(false); w.land(); finish(&mut w); for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let n = w.now; let k = w.bot.to_settle(n).len(); let p = w.side.pool; println!("S1 closed: booked {:+.4}, the wallet {:+.4}; asked for the history: {k}", w.bot.realized as f64 / 1e9, (w.wallet() as i64 - w0) as f64 / 1e9);
    w.bot.settled(p, None);
    println!("S1 the history cannot be read: booked {:+.4} SOL, trip {:?}, new entries allowed by the limits: {}", w.bot.realized as f64 / 1e9, w.bot.trip, w.bot.unsettled.is_empty());
}
/// 15, a third road: the exit stands in a dropped block, the ledger has it, the program is killed inside the three seconds
#[test]
fn s2_killed_before_the_proof() {
    let mut w = open(set()); let w0 = w.wallet() as i64; let f0 = w.bot.pos[0].flow;
    w.op_leaves(false); w.slots(1); let v = w.acts(); let out = v.iter().find(|o| o.tag == "out").unwrap().clone(); assert!(dropped(&mut w, &out.raw));
    let saved = w.bot.state(); println!("S2 the ledger: phase {}, lp {}, flow {}", saved["open"][0]["phase"], saved["open"][0]["lp"], saved["open"][0]["flow"]);
    super::faults::restart(&mut w, &saved);
    println!("S2 after the start: {:?} lp {} flow {}, trip {:?}", w.bot.pos[0].phase, w.bot.pos[0].lp, w.bot.pos[0].flow, w.bot.trip);
    w.land(); finish(&mut w); for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let n = w.now; w.bot.to_settle(n); let p = w.side.pool; w.bot.settled(p, None);
    println!("S2 history unreadable: booked {:+.4}, really {:+.4}, trip {:?}; provider tokens {}", w.bot.realized as f64 / 1e9, (w.wallet() as i64 - w0 + f0) as f64 / 1e9, w.bot.trip, w.sim.tokens(&w.mine().lp));
}
/// 4: the withdrawal alone lands and is confirmed, and only the SALE of the whole coin half stands in a dropped block
#[test]
fn s3_only_the_sale_was_dropped() {
    let mut w = open(set()); w.op_leaves(false); let his = w.slot; w.slots(1);
    let v = w.acts(); let wd = v.iter().find(|o| o.tag == "withdraw").unwrap().clone(); assert!(w.run(&wd.raw).err.is_none());
    w.slots(2); w.trade_norm(SOL / 1000); w.tick(); let v = w.acts(); let s = v.iter().find(|o| o.tag == "sell rest").unwrap().clone();
    assert!(dropped(&mut w, &s.raw)); let t = w.slot; println!("S3 the bot: {:?} coins {} proofs {}", w.bot.pos[0].phase, w.bot.pos[0].coins, w.bot.pos[0].proofs.len());
    let mut again = None; for _ in 0..100 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); let v = w.acts(); if !v.is_empty() { again.get_or_insert(w.slot - t); } for o in v { w.run(&o.raw); } if w.bot.open_count() == 0 { break; } }
    println!("S3 the sale goes out again after {again:?} slots, {} slots after he left; coins left {}, done {}", w.slot - his, w.sim.tokens(&w.mine().coin), w.bot.open_count() == 0);
    settle(&mut w); assert_eq!(w.wallet() as i64 - 2_600_000_000, w.bot.realized); println!("S3 the book is the wallet: {:+.5}", w.bot.realized as f64 / 1e9);
}
/// fees: the word "confirmed" comes late while everything else works; the example's five senders
#[test]
fn s4_what_a_late_word_costs() {
    let mut base = 0i64;
    for late in [Some(1u64), Some(10), Some(24), Some(93), Some(460), None] {
        let mut w = World::new(five()); real_lanes(&mut w); w.enter(); w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        w.confirm = late; let w1 = w.wallet() as i64; w.op_leaves(false); w.slots(1); let mut n = 0;
        for o in w.acts() { n += 1; w.run(&o.raw); }
        for _ in 1..1_000u64 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); for o in w.acts() { n += 1; w.run(&o.raw); } }
        let got = w.wallet() as i64 - w1; if late == Some(1) { base = got; }
        println!("S4 confirmed after {late:?} slots: {n} copies in 216 s, {:.4} SOL dearer than with a quick word; open {}, trip {:?}", (base - got) as f64 / 1e9, w.bot.open_count(), w.bot.trip);
    }
}
/// fees: PumpSwap switches sales (or withdrawals) off for a long time with a deposit open: is there an end to the tries?
#[test]
fn s5_refused_for_an_hour() {
    let c = *gd::GLOBAL_CONFIG;
    for (bit, what) in [(16u8, "sales"), (4, "withdrawals")] {
        let mut w = World::new(five()); real_lanes(&mut w); w.enter(); w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        w.op_leaves(false); let _ = w.acts(); let mut off = w.sim.get(&c).unwrap(); off.data[56] |= bit; 
        for i in 0..3 { w.slots(2); w.tick(); let v = w.acts(); if i == 0 && bit == 16 { let x = v.iter().find(|o| o.tag == "withdraw").unwrap().raw.clone(); w.run(&x); } }
        w.sim.set(&c, off.clone());
        let mut keep = w.wallet() as i64; let mut n = 0u64; let t0 = w.slot; let mut said = 0;
        // every tenth of an hour once; nobody trades meanwhile (the stream lives through other coins)
        for i in 0..16_667u64 { w.slots(1); if i % 5 == 0 { w.trade_norm(SOL / 1000); } let x = w.now; w.bot.last_msg = x; w.tick(); for o in w.acts() { n += 1; w.run(&o.raw); } if i % 2_778 == 2_777 && said < 6 { said += 1; println!("S5 {what} off, {:.0} min: {n} tries, {:.4} SOL in fees", (w.slot - t0) as f64 * 0.216 / 60.0, (keep - w.wallet() as i64) as f64 / 1e9); } }
        keep -= w.wallet() as i64; println!("S5 {what} off for an hour: {:.4} SOL in fees for one deposit of 0.5; phase {:?}, coins {}, trip {:?}", keep as f64 / 1e9, w.bot.pos[0].phase, w.bot.pos[0].coins, w.bot.trip);
    }
}
/// 13: false alarms of the 10 % rule: an operator who takes a little out and puts it back, over and over; an outsider we did not see come
#[test]
fn s6_the_ten_percent() {
    let mut w = open(set()); let (o, s) = (pkof(&key(2)), w.side.clone()); let lp = w.sim.tokens(&ata(&o, &s.lp_mint, &TOKEN_2022));
    for i in 0..6 { w.slots(20); w.by(2, vec![ix::withdraw(&s, o, lp / 100 * 4, 0, 0)]); let x = w.land().len(); w.by(2, vec![ix::deposit(&s, o, lp / 100 * 4, 1_000 * SOL, OPC)]); let y = w.land().len(); w.tick(); if x + y > 0 { println!("S6 4 % out and in again, round {}: we left ({})", i + 1, w.bot.pos[0].why); break; } if i == 5 { println!("S6 six rounds of 4 %: we stay"); } }
    finish(&mut w); settle(&mut w); println!("S6 this false alarm cost {:+.5} SOL", w.bot.realized as f64 / 1e9);
    // 9.9 % out, then nothing: how much is there still for a dump, and does the fall take us out?
    let mut w = open(set()); let (o, s) = (pkof(&key(2)), w.side.clone()); let lp = w.sim.tokens(&ata(&o, &s.lp_mint, &TOKEN_2022));
    w.slots(5); w.by(2, vec![ix::withdraw(&s, o, lp / 1000 * 99, 0, 0)]); println!("S6 9.9 % out: {} exits sent", w.land().len());
    // an outsider's 12 %, put in before a restart, taken out after it
    let mut w = open(set()); let (k3, s) = (pkof(&key(3)), w.side.clone()); let x = w.chain().sup / 8;
    w.by(3, vec![build::create_ata_idempotent_ix(k3, k3, s.lp_mint, *TOKEN_2022), ix::deposit(&s, k3, x, 1_000 * SOL, OPC)]); w.tick(); w.land();
    let saved = w.bot.state(); w.slots(20); super::faults::restart(&mut w, &saved); w.trade_norm(SOL / 1000); w.tick(); w.land(); println!("S6 after the restart: {:?}", w.bot.pos[0].phase);
    w.slots(5); w.by(3, vec![ix::withdraw(&s, k3, x, 0, 0)]); println!("S6 an outsider's own 11 % go out after our restart: {} exits sent, {}", w.land().len(), w.bot.pos[0].why);
}
/// the ledger is lost while only COINS are left (withdrawn, not sold): who finds them?
#[test]
fn s7_only_coins_and_no_ledger() {
    let mut w = open(set()); w.op_leaves(false); w.slots(1); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none());
    let c = w.sim.tokens(&w.mine().coin); let worth = w.bot.core.now_of(&w.norm.pool).unwrap().st().sell_out(c).unwrap();
    let k = [(w.side.pool, w.coin)];
    println!("S7 {} coins worth {:.4} SOL in the wallet; found with the ledger: {}, found without it: {}", c, worth as f64 / 1e9, found(&w, &k).len(), found(&w, &[]).len());
}
/// 6: the configuration says eight wallets the program does not take (its layout has shifted, or a node is wrong): is there a way back to the known ones?
#[test]
fn s8_wrong_wallets_from_the_configuration() {
    let mut w = open(set()); let bad: [Pk; 8] = std::array::from_fn(|i| pkof(&key(210 + i as u8)));
    w.bot.set_bb(bad); w.bot.acts.clear(); w.op_leaves(false); let t = w.slot; let mut facts = 0;
    for _ in 0..600 { for a in std::mem::take(&mut w.bot.acts) { match a { Act::Send(o) => { w.run(&o.raw); } Act::Facts { pool, .. } => { facts += 1; let n = w.now; w.bot.took(pool, F { bb: Some(bad), bb_side: Some(0), bb_norm: Some(0), ..Default::default() }, n); } } } w.slots(1); w.trade_norm(SOL / 1000); w.tick(); if w.bot.open_count() == 0 { break; } }
    println!("S8 {} slots after he left: provider tokens {}, coins {}, open {}, the configuration was read {facts} times", w.slot - t, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin), w.bot.open_count());
}
/// one node's history is empty (it lags): the deposit is given back, then the wallet shows it: is it still counted?
#[test]
fn s9_given_back_and_found() {
    let mut w = World::new(set()); w.to_decision(); let v = w.acts(); assert!(w.sim.run(&v[0].raw).err.is_none());
    for i in 1..460u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.sim.run(&o.raw); } }
    let n = w.now; let k = w.bot.to_settle(n).len(); let p = w.side.pool; println!("S9 {:?}, used {}, asked {k}", w.bot.pos[0].phase, w.bot.used);
    w.bot.settled(p, Some(bot::Settled { pool: p, ..Default::default() })); println!("S9 the lagging node knows nothing: used {}", w.bot.used);
    let f = found(&w, &[]); let n = w.now; live::found_late(&mut w.bot, f, &Value::Null, n); println!("S9 found in the wallet: open {}, used {}, stop {:?}", w.bot.open_count(), w.bot.used, w.bot.stop);
}
/// any order of events with the BOOK looked at: before anybody reads the wallet's history, does the program's own sum ever claim more than there is?
#[test]
fn s10_the_book_in_any_order() {
    let (mut worst, mut bad, mut lives) = (0i64, 0, 0);
    for seed in 0..std::env::var("SEEDS").map_or(150, |s| s.parse::<u64>().unwrap()) {
        if std::env::var("ONLY").is_ok_and(|o| o != seed.to_string()) { continue; }
        let mut w = World::new(set()); w.seed = seed * 104_729 + 3; let w0 = w.wallet() as i64; w.enter(); let mut gone = false; let mut lost: Vec<bot::Out> = Vec::new();
        for _ in 0..200 {
            let n = 1 + w.rnd(6); w.slots(n);
            match w.rnd(14) {
                0 if !gone => { let b = w.high(); w.swap(SOL, b); }
                1 => { w.confirm = [Some(60), Some(0), Some(2), Some(20)][w.rnd(4) as usize]; }
                2 if !gone => { gone = true; w.op_leaves(false); }
                3 => { let (s, t) = (w.slot, w.now); let h = [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))]; if w.bot.pos.iter().any(|p| p.phase != Phase::Done) { w.bot.reconcile(&h, s, t); } }
                4 if std::env::var("NOHINT").is_err() => { let t = w.now; if let Some(o) = lost.pop() { let s = w.slot; w.bot.landed_hint(&o.sig, s, true, t); } }
                6 if w.rnd(8) == 0 => { let st = w.bot.state(); super::faults::restart(&mut w, &st); }
                _ => w.trade_norm(SOL / 1000),
            }
            w.tick();
            for o in w.acts() { let k = w.rnd(6); let c = w.confirm; let ok = match k { 0 => { lost.push(o.clone()); None } 1 => Some(dropped(&mut w, &o.raw)), _ => Some(w.run(&o.raw).err.is_none()) }; if std::env::var("ONLY").is_ok() && ok != Some(false) { println!("   @{} {} {}: word after {c:?}; bot {:?} lp {} coins {} proofs {} undone {}", w.slot, o.tag, ["lost", "DROPPED", "real"][(k as usize).min(2)], w.bot.pos[0].phase, w.bot.pos[0].lp, w.bot.pos[0].coins, w.bot.pos[0].proofs.len(), w.bot.pos[0].undone.len()); } }
        }
        w.confirm = Some(1); if !gone { w.op_leaves(false); }
        for _ in 0..200 { w.slots(4); w.trade_norm(SOL / 1000); w.tick(); for o in w.acts() { w.run(&o.raw); }
            if w.slot % 20 < 4 { let (s, t) = (w.slot, w.now); let h = [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))]; let un = w.bot.reconcile(&h, s, t); if !un.is_empty() { let f = found(&w, &[]); live::take_over(&mut w.bot, f, &Value::Null, t); } }
            if w.bot.open_count() == 0 && w.sim.tokens(&w.mine().lp) == 0 { break; } }
        for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
        lives += 1; assert_eq!(w.sim.tokens(&w.mine().lp), 0, "seed {seed}");
        let real = w.wallet() as i64 - w0; let p = w.side.pool; let mut b = w.bot.state(); b["x"] = Value::Null;
        let n = w.now; w.bot.to_settle(n); w.bot.settled(p, None); // nobody can read the history
        let d = w.bot.realized - real; if d > 3_000_000 { bad += 1; if std::env::var("ONLY").is_ok() { for l in w.bot.log.iter() { println!("   {}", l.to_string().chars().take(330).collect::<String>()); } println!("   coins {} proofs {:?} slot {}", w.sim.tokens(&w.mine().coin), w.bot.pos.iter().map(|p| (p.phase, p.lp, p.coins, p.proofs.len())).collect::<Vec<_>>(), w.slot); } if bad <= 4 { println!("S10 seed {seed}: booked {:+.4}, really {:+.4}, trip {:?}, used {}", w.bot.realized as f64 / 1e9, real as f64 / 1e9, w.bot.trip, w.bot.used); } } worst = worst.max(d);
    }
    println!("S10 {lives} lives: the book claims too much in {bad}, at most by {:.4} SOL", worst as f64 / 1e9);
}
/// two blocks compete: the one that stays (slot s) has our plain withdrawal, the other one (slot s+1, on the block before s; it is dropped) has our
/// withdrawal with the sale in it. The stream shows both. What does the program believe, sell and close?
#[test]
fn s11_two_blocks_compete() {
    for same_slot in [true, false] { for dust in [true, false] {
        let mut w = open(set());
        w.op_leaves(false); let t0 = w.slot; w.slots(1);
        let v = w.acts(); let out = v.iter().find(|o| o.tag == "out").unwrap().clone(); let wd = v.iter().find(|o| o.tag == "withdraw").unwrap().clone();
        // the block that will be dropped, as the stream shows it: taken from a copy of the chain before the other block
        w.confirm = None;
        let keep: Vec<_> = { let mut x = w.sim.svm.accounts_db().inner.clone().into_iter().collect::<Vec<_>>(); x.sort_by_key(|a| a.0); x };
        let r = w.sim.run(&out.raw); assert!(r.err.is_none()); for (k, a) in keep { let _ = w.sim.svm.set_account(k, a.into()); }
        let late = std::env::var("LATE").map_or(3, |x| x.parse().unwrap()); w.confirm = Some(late); // the word for the withdrawal
        assert!(w.run(&wd.raw).err.is_none(), "the block that stays"); w.confirm = Some(3); if !same_slot { w.slots(1); }
        println!("S11 after the real withdrawal: {:?} coins {}", w.bot.pos[0].phase, w.bot.pos[0].coins);
        // now the other block arrives
        w.confirm = None; let (t, _) = arbx::tx::parse_wire(&out.raw).unwrap(); let evs = r.evs.iter().filter_map(|e| ev::event(e)).collect(); let sig = out.raw[1..65].try_into().unwrap(); w.feed(evs, t.keys[0], true, r.fee, sig, t.keys.clone()); w.confirm = Some(3);
        if dust { let _ = w.acts(); println!("S11 (the first sale's copies are lost)"); }
        println!("S11 after the block that is dropped later: {:?} coins {} (really {})", w.bot.pos[0].phase, w.bot.pos[0].coins, w.sim.tokens(&w.mine().coin));
        for i in 0..400u64 { if i > 0 { w.slots(1); } w.trade_norm(SOL / 1000); w.tick(); for o in w.acts() { w.run(&o.raw); }
            if i % 20 == 19 { let (s, n) = (w.slot, w.now); let h = [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))]; w.bot.reconcile(&h, s, n); } }
        if dust { for l in w.bot.log.iter().filter(|l| l["ev"] != "accounts read") { println!("   {} {} tag {} ok {} coins {} lp {} slot {}", l["ev"], l["phase"], l["tag"], l["ok"], l["coins"], l["lp"], l["slot"]); } }
        let c = w.sim.tokens(&w.mine().coin); let worth = w.bot.core.now_of(&w.norm.pool).unwrap().st().sell_out(c.max(1)).unwrap_or(0);
        println!("S11 other block one slot later: {}: after {} slots: {:?}, coins still in the wallet {c} worth {:.4} SOL, booked {:+.4}, stop {:?} trip {:?}", !same_slot, w.slot - t0, w.bot.pos[0].phase, worth as f64 / 1e9, w.bot.realized as f64 / 1e9, w.bot.stop, w.bot.trip);
        let n = w.now; w.bot.to_settle(n); for _ in 0..3 { w.slots(110); w.tick(); w.land(); } settle(&mut w);
        println!("S11 with the wallet's history: booked {:+.4}, trip {:?}", w.bot.realized as f64 / 1e9, w.bot.trip);
    } }
}

/// the real driver's order for S1: the entry is on the chain, the stream missed it, the nodes' status says so, but getTransaction fails (both), and
/// later the history fails too: what is booked, and may the next deposits go in with the true loss near the limit?
#[test]
fn s12_the_cap_is_stretched() {
    let mut w = World::new(set()); w.to_decision();
    let v = w.acts(); assert!(w.sim.run(&v[0].raw).err.is_none()); let sg = v[0].sig;
    for i in 1..200u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); }
        if i % 2 == 0 && w.bot.unseen(w.now).contains(&sg) { let (s, n) = (w.slot, w.now); w.bot.landed_hint(&sg, s, true, n); }
        w.tick(); for o in w.acts() { w.sim.run(&o.raw); }
        if i % 93 == 92 { let m = w.mine(); let h = [(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))]; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); } }
    println!("S12 {:?} flow {}", w.bot.pos[0].phase, w.bot.pos[0].flow);
    // he leaves AND dumps before us: a real loss of a great part of the deposit
    w.op_leaves(true); let v = std::mem::take(&mut w.bot.acts); for _ in 0..30 { w.arb(); } w.bot.acts = v; w.land(); finish(&mut w); for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let n = w.now; w.bot.to_settle(n); let p = w.side.pool; w.bot.settled(p, None);
    println!("S12 his dump hit us: booked {:+.4}, the wallet {:+.4}, trip {:?}, stop {:?}", w.bot.realized as f64 / 1e9, w.wallet() as f64 / 1e9 - 2.6, w.bot.trip, w.bot.stop);
}
/// four deposits, all four operators leave, PumpSwap has withdrawals switched off: how long does the wallet pay for the tries, and can the program
/// still get out with an empty wallet?
#[test]
fn s13_four_deposits_and_no_way_out() {
    let mut w = World::new(Set { wallet: 2_150_000_000, ..five() }); real_lanes(&mut w);
    let mut all = vec![pit(&w)]; let p0 = all[0].clone(); let mut inn = 0;
    inn += decide(&mut w, &all.clone(), &p0) as u32;
    for i in 1..4u8 { add_coin(&mut w, 100 + i, 8_421); let p = open_side(&mut w, 10 + i as u16, 1_031); all.push(p.clone()); inn += decide(&mut w, &all.clone(), &p) as u32; }
    println!("S13 {inn} deposits, {} open, the wallet holds {:.4} SOL", w.bot.open_count(), w.wallet() as f64 / 1e9);
    let c = *gd::GLOBAL_CONFIG; let on = w.sim.get(&c).unwrap(); let mut off = on.clone(); off.data[56] |= 4;
    for p in &all { pick(&mut w, p); w.op_leaves(false); } w.sim.set(&c, off); let t = w.slot; let mut n = 0; let w0 = w.wallet(); let mut out = None; let mut marks = vec![50u64, 300, 1_000, 3_000, 4_000, 5_000, 6_000, 7_000, 8_000];
    while w.slot < t + 20_000 && out.is_none() { w.slots(1); if w.slot % 5 == 0 { pick(&mut w, &p0); w.trade_norm(SOL / 1000); } w.tick();
        for o in w.acts() { let r = w.run(&o.raw); if r.err.is_some() && w.wallet() < 5_000 { out.get_or_insert(w.slot - t); } n += 1; if w.wallet() < 200_000 { out.get_or_insert(w.slot - t); } }
        if marks.first().is_some_and(|m| w.slot >= t + m) { marks.remove(0); println!("S13 {} slots: {n} tries, {:.4} SOL in fees, trip {:?}", w.slot - t, (w0 - w.wallet()) as f64 / 1e9, w.bot.trip); } }
    println!("S13 {} slots: {n} tries; the wallet holds {} lamports", w.slot - t, w.wallet());
    w.sim.set(&c, on); for _ in 0..300 { w.slots(1); pick(&mut w, &p0); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    println!("S13 switched on again: open {}, the wallet {:.4} SOL", w.bot.open_count(), w.wallet() as f64 / 1e9);
    let me = w.me; let mut x = w.sim.get(&me).unwrap(); x.lamports += 50_000_000; w.sim.set(&me, x); for _ in 0..300 { w.slots(1); pick(&mut w, &p0); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } } println!("S13 after 0.05 SOL more: open {}, the wallet {:.4} SOL", w.bot.open_count(), w.wallet() as f64 / 1e9);
}
/// 4, new by the repair: "a later one that is confirmed proves the earlier ones". Block N (stays): our plain withdrawal. Block N+1 (dropped): the sale
/// of the coin half. Block N+2 (stays): the sale of the few coins that seemed to be left. Is the coin half sold in the end?
#[test]
fn s14_the_rest_proves_a_sale_that_was_dropped() {
    let mut w = open(set()); w.confirm = Some(3); w.op_leaves(false); w.slots(1);
    let v = w.acts(); let wd = v.iter().find(|o| o.tag == "withdraw").unwrap().clone(); let sell = v.iter().find(|o| o.tag == "sell").unwrap().clone();
    assert!(w.run(&wd.raw).err.is_none()); println!("S14 N   the withdrawal: bot {:?} coins {}", w.bot.pos[0].phase, w.bot.pos[0].coins);
    w.slots(1); let whole = w.acts(); // the sale of everything, sent behind it: it stands in the dropped block too, as failed (nothing is left there)
    assert!(dropped(&mut w, &sell.raw)); println!("S14 N+1 (dropped) the sale: bot coins {}, in truth {}; {} copies of the whole sale are used up in that block", w.bot.pos[0].coins, w.sim.tokens(&w.mine().coin), whole.len());
    w.slots(1); w.tick(); let v = w.acts(); println!("S14 it sends {:?}", v.iter().map(|o| o.tag).collect::<Vec<_>>()); let r = v.iter().find(|o| o.tag == "sell rest").unwrap().clone(); assert!(w.run(&r.raw).err.is_none());
    for i in 0..600u64 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); for o in w.acts() { w.run(&o.raw); }
        if i % 93 == 92 { let (s, n) = (w.slot, w.now); let m = w.mine(); let h: Vec<_> = if w.bot.open_count() > 0 { vec![(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))] } else { vec![] }; w.bot.reconcile(&h, s, n); } }
    let c = w.sim.tokens(&w.mine().coin); let worth = w.bot.core.now_of(&w.norm.pool).unwrap().st().sell_out(c.max(1)).unwrap_or(0);
    println!("S14 130 s later: {:?}, booked {:+.4}, coins in the wallet {c} worth {:.4} SOL, stop {:?}", w.bot.pos[0].phase, w.bot.realized as f64 / 1e9, worth as f64 / 1e9, w.bot.stop);
    settle(&mut w); println!("S14 with the wallet's history: booked {:+.4}, trip {:?}", w.bot.realized as f64 / 1e9, w.bot.trip);
    let saved = w.bot.state(); super::faults::restart(&mut w, &saved); for _ in 0..30 { w.slots(4); w.trade_norm(SOL / 1000); w.tick(); w.land(); } println!("S14 after a new start: open {}, coins still there {}", w.bot.open_count(), w.sim.tokens(&w.mine().coin));
}
/// four coin halves that cannot be sold (PumpSwap has sales off, or it was replaced and wants another sale): what do the tries cost while nobody looks?
#[test]
fn s16_four_coin_halves_and_no_sale() {
    let mut w = World::new(Set { wallet: 2_150_000_000, ..five() }); real_lanes(&mut w);
    let mut all = vec![pit(&w)]; let p0 = all[0].clone(); let mut inn = decide(&mut w, &all.clone(), &p0) as u32;
    for i in 1..4u8 { add_coin(&mut w, 100 + i, 8_421); let p = open_side(&mut w, 10 + i as u16, 1_031); all.push(p.clone()); inn += decide(&mut w, &all.clone(), &p) as u32; }
    let c = *gd::GLOBAL_CONFIG; let mut off = w.sim.get(&c).unwrap(); off.data[56] |= 16;
    for p in &all { pick(&mut w, p); w.op_leaves(false); } w.sim.set(&c, off); let t = w.slot; for _ in 0..40 { w.slots(1); pick(&mut w, &p0); w.trade_norm(SOL / 1000); w.tick(); w.land(); }
    let w0 = w.wallet(); let mut n = 0; for k in 1..=3u64 { while w.slot < t + 40 + k * 16_667 / 3 { w.slots(1); if w.slot % 5 == 0 { pick(&mut w, &p0); w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.run(&o.raw); n += 1; } } println!("S16 {inn} deposits withdrawn, not sold; after {} min: {n} tries, {:.4} SOL in fees, the wallet {:.4}, trip {:?}", k * 20, (w0 - w.wallet()) as f64 / 1e9, w.wallet() as f64 / 1e9, w.bot.trip.is_some()); }
}
/// how often does s14 come by itself? His exit, our copies land in random blocks, every tenth block is dropped, each word comes by itself after 3 slots.
/// Counted: lives that end "closed" with the coin half still in the wallet
#[test]
fn s17_how_often() {
    for pct in std::env::var("PCT").map_or(vec![1u64, 3, 10], |p| vec![p.parse().unwrap()]) { let (mut left, mut drops, n) = (0, 0, std::env::var("SEEDS").map_or(400u64, |s| s.parse().unwrap()));
        for seed in 0..n { let mut w = open(set()); w.seed = seed * 7_919 + pct; w.confirm = Some(3); w.op_leaves(std::env::var("DUMP").is_ok()); let mut way: Vec<(u64, bot::Out)> = Vec::new();
            for _ in 0..150 { for o in w.acts() { let d = 1 + w.rnd(3); way.push((w.slot + d, o)); } w.slots(1); let bad = w.rnd(100) < pct; let (due, rest): (Vec<_>, Vec<_>) = way.into_iter().partition(|x| x.0 <= w.slot); way = rest;
                // a dropped block: what stood in it goes on to the next leader (half of it) or is lost
                if bad && !due.is_empty() { drops += 1; let c = w.confirm.take(); let keep: Vec<(Pk, Option<Account>)> = { let mut k: Vec<Pk> = due.iter().flat_map(|x| arbx::tx::parse_wire(&x.1.raw).unwrap().0.keys).collect(); k.sort_unstable(); k.dedup(); k.into_iter().map(|k| (k, w.sim.get(&k))).collect() }; let h = w.hist.len(); for x in &due { w.run(&x.1.raw); } w.hist.truncate(h); for (k, a) in keep { if a.as_ref().is_some_and(|a| a.executable) || w.sim.get(&k).is_some_and(|a| a.executable) { continue; } w.sim.set(&k, a.unwrap_or_default()); } w.confirm = c; for x in due { if w.rnd(2) == 0 { way.push((w.slot + 1, x.1)); } } }
                else { for x in due { w.run(&x.1.raw); } if w.slot % 3 == 0 { w.trade_norm(SOL / 1000); } }
                w.tick(); }
            let c = w.sim.tokens(&w.mine().coin); let worth = w.bot.core.now_of(&w.norm.pool).unwrap().st().sell_out(c.max(1)).unwrap_or(0); if seed < 2 { println!("S17 worth now {:.6} SOL", worth as f64 / 1e9); } if w.bot.open_count() == 0 && worth > 5_000_000 { left += 1; } }
        println!("S17 {pct} % of the blocks are dropped: {left} of {n} exits end closed with the coin half in the wallet ({drops} dropped blocks had copies of ours)"); }
}
