// THE SECOND REVIEW'S FAULTS (B to F), each as a test that fails on build 2 (commit 2bd14dec, binary 620418fd) and passes now. This file only uses what
// build 2 had too, so it runs against both (BUILD.md, "Tests again"). What is new in build 3 is tested in book.rs, the finished program in dress_second.rs
use super::*;
use super::faults::{chain_node, restart};
use super::proofs::{dropped, open};

fn real_lanes(w: &mut World) { let t = |i: usize| vec![pkof(&key(50 + i as u8))]; w.bot.lanes = vec![Lane { name: "staked-rpc".into(), tips: vec![], tip: 0 }, Lane { name: "tpu-direct".into(), tips: vec![], tip: 0 }, Lane { name: "helius-swqos".into(), tips: t(2), tip: 200_000 }, Lane { name: "nozomi".into(), tips: t(3), tip: 1_000_000 }, Lane { name: "astralane".into(), tips: t(4), tip: 1_000_000 }]; w.bot.lim.exit_only = vec!["nozomi".into(), "astralane".into()]; }
pub fn five() -> Set { Set { lanes: 5, ..set() } }
/// the example config's five senders, a deposit in, the operator about to leave
pub fn five_open() -> World { let mut w = World::new(five()); real_lanes(&mut w); w.enter(); w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w }
pub fn four_open() -> (World, Vec<Pit>) {
    let mut w = World::new(Set { wallet: 2_150_000_000, ..five() }); real_lanes(&mut w);
    let mut all = vec![pit(&w)]; let p0 = all[0].clone(); assert!(decide(&mut w, &all.clone(), &p0));
    for i in 1..4u8 { add_coin(&mut w, 100 + i, 8_421); let p = open_side(&mut w, 10 + i as u16, 1_031); all.push(p.clone()); assert!(decide(&mut w, &all.clone(), &p)); }
    (w, all)
}
/// PumpSwap's switch: 4 withdrawals, 16 sales
pub fn switch(w: &mut World, bit: u8, off: bool) { let c = *gd::GLOBAL_CONFIG; let mut a = w.sim.get(&c).unwrap(); if off { a.data[56] |= bit; } else { a.data[56] &= !bit; } w.sim.set(&c, a); }
fn look(w: &mut World) { let m = w.mine(); let h = [(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))]; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); }
fn unread(w: &mut World) { for _ in 0..3 { w.slots(110); w.tick(); w.land(); } let n = w.now; assert_eq!(w.bot.to_settle(n).len(), 1); let p = w.side.pool; w.bot.settled(p, None); }
/// the deposit goes in, but the stream never shows it: two looks at the wallet find it
fn unseen_entry() -> (World, i64) {
    let mut w = World::new(set()); w.to_decision(); let w0 = w.wallet() as i64;
    let v = w.acts(); assert!(w.sim.run(&v[0].raw).err.is_none());
    for i in 1..200u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.sim.run(&o.raw); } if i == 93 || i == 186 { look(&mut w); } }
    assert_eq!(w.bot.pos[0].phase, Phase::Open);
    (w, w0)
}

/// B. The stream missed our ENTRY, the wallet look found the deposit, nobody can read a transaction. Nobody knows what it brought: all of it counts as lost
/// and the test stops, whether it ended well or his dump hit us. Build 2 booked the money that came out as a gain of 0.49
#[test]
fn b_an_entry_that_nobody_saw_is_never_a_gain() {
    for dump in [false, true] {
        let (mut w, w0) = unseen_entry(); let a = w.bot.lim.a as i64;
        w.op_leaves(dump); if dump { let v = std::mem::take(&mut w.bot.acts); for _ in 0..30 { w.arb(); } w.bot.acts = v; } w.land(); finish(&mut w);
        let (book, real) = (w.bot.realized, w.wallet() as i64 - w0);
        println!("B dump {dump}: booked {:+.4} at the close, really {:+.4}, trip {:?}", book as f64 / 1e9, real as f64 / 1e9, w.bot.trip);
        assert!(book <= real + 2_000_000, "the book says {book}, the wallet {real}");
        assert!(dump || w.bot.trip.is_none(), "a good end is no reason to stop, the wallet's own numbers are asked for first");
        unread(&mut w);
        assert_eq!(w.bot.realized, -a, "nobody knows: all of it"); assert!(w.bot.trip.as_ref().unwrap().contains("is not known"));
    }
}
/// B, the same by a third road: the nodes answer, but their history knows nothing of a deposit whose way out we saw. "Nothing ever happened" would be a
/// result of 0 for a loss of 0.5. Build 2 took it
#[test]
fn b_an_empty_history_is_no_result() {
    let mut w = open(set()); w.op_leaves(false); w.slots(1); w.land(); finish(&mut w); for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let n = w.now; let x = w.bot.to_settle(n).pop().unwrap(); assert!(x.out_slot > 0);
    let r = wait(node::settle(&arbx::rpc::Rpc::new(serve(|q| if q["method"] == "getTransaction" { Value::Null } else { json!([]) })), w.me, &x, &Default::default()));
    println!("B an empty history: {r:?}"); assert!(r.unwrap_err().to_string().contains("does not know our deposit"));
    // one that lags has the withdrawal and not yet the sale: a quarter of the money would be missing, and the test would stop for nothing
    let mut w = open(set()); w.op_leaves(false); w.slots(1); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none()); let k = w.hist.len(); w.slots(1); w.tick(); w.land(); finish(&mut w);
    for _ in 0..3 { w.slots(110); w.tick(); w.land(); } let n = w.now; let x = w.bot.to_settle(n).pop().unwrap(); assert!(x.sold_slot > 0); w.hist.truncate(k);
    let r = wait(node::settle(&arbx::rpc::Rpc::new(serve(history(&w))), w.me, &x, &Default::default())); println!("B without the sale: {r:?}"); assert!(r.unwrap_err().to_string().contains("sale"));
}
/// B, killed inside the three seconds after an exit that stood in a dropped block: the ledger must not hand its money to the next start
#[test]
fn b_killed_before_the_word_came() {
    let mut w = open(set()); let (w0, f0) = (w.wallet() as i64, w.bot.pos[0].flow); w.confirm = None;
    w.op_leaves(false); w.slots(1); let v = w.acts(); let out = v.iter().find(|o| o.tag == "out").unwrap().clone(); assert!(dropped(&mut w, &out.raw));
    let saved = w.bot.state(); restart(&mut w, &saved); w.confirm = Some(1);
    assert_eq!(w.bot.pos[0].flow, f0, "the money that never came");
    w.land(); finish(&mut w);
    let real = w.wallet() as i64 - w0 + f0; println!("B killed: booked {:+.4}, really {:+.4}", w.bot.realized as f64 / 1e9, real as f64 / 1e9);
    assert!((w.bot.realized - real).abs() < 2_000_000);
    // the same, but the withdrawal stood: the chain shows only coins, and the ledger knows which money belongs to that
    let mut w = open(set()); let (w0, f0) = (w.wallet() as i64, w.bot.pos[0].flow); w.confirm = None;
    w.op_leaves(false); w.slots(1); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none());
    w.slots(1); w.tick(); let v = w.acts(); let s = v.iter().find(|o| o.tag == "sell rest").unwrap().clone(); assert!(dropped(&mut w, &s.raw));
    let saved = w.bot.state(); restart(&mut w, &saved); w.confirm = Some(1);
    for _ in 0..40 { w.slots(2); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    let real = w.wallet() as i64 - w0 + f0; println!("B killed, the withdrawal stood: booked {:+.4}, really {:+.4}, trip {:?}", w.bot.realized as f64 / 1e9, real as f64 / 1e9, w.bot.trip);
    assert_eq!((w.bot.open_count(), w.sim.tokens(&w.mine().coin)), (0, 0)); assert!((w.bot.realized - real).abs() < 2_000_000 && w.bot.trip.is_none());
}

/// C. Block N: our withdrawal. Block N+1, dropped: the sale of the coin half. Block N+2: the sale of the few coins that seemed to be left, confirmed.
/// It proves nothing about the sale before it: the coin half is sold again. Build 2 closed the deposit with 0.25 SOL of coins in the wallet
#[test]
fn c_a_later_exit_proves_nothing_about_an_earlier_one() {
    let mut w = open(set()); w.confirm = Some(3); w.op_leaves(false); let his = w.slot; w.slots(1);
    let v = w.acts(); let (wd, sell) = (v.iter().find(|o| o.tag == "withdraw").unwrap().clone(), v.iter().find(|o| o.tag == "sell").unwrap().clone());
    assert!(w.run(&wd.raw).err.is_none()); w.slots(1); let _ = w.acts();
    assert!(dropped(&mut w, &sell.raw)); let truth = w.sim.tokens(&w.mine().coin);
    w.slots(1); w.tick(); let v = w.acts(); let r = v.iter().find(|o| o.tag == "sell rest").unwrap().clone(); assert!(w.run(&r.raw).err.is_none());
    let left = w.sim.tokens(&w.mine().coin); assert!(left > truth * 9 / 10);
    for _ in 0..60 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    println!("C closed {} slots after he left, coins left {}, booked {:+.4}", w.slot - his, w.sim.tokens(&w.mine().coin), w.bot.realized as f64 / 1e9);
    assert_eq!((w.bot.open_count(), w.sim.tokens(&w.mine().coin)), (0, 0)); assert!(w.slot - his <= 40);
    let book = w.bot.realized; settle(&mut w); assert!((w.bot.realized - book).abs() < 2_000_000, "the book was right before the wallet was asked");
}
/// C, the late word: a sale that stands, whose own word came too late, does not make a withdrawal true that it did not need
#[test]
fn c_a_late_word_counts_for_its_own_exit_only() {
    let mut w = open(set()); w.confirm = None; w.op_leaves(false); w.slots(1); let v = w.acts();
    // the entry's own few leftover coins are sold in a block that stays; the withdrawal beside it is dropped
    let out = v.iter().find(|o| o.tag == "out").unwrap().clone();
    assert!(dropped(&mut w, &out.raw)); let (lp, coins) = (w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin)); assert!(lp > 0 && coins > 0);
    let (n, s) = (w.norm.clone(), w.bb(0)); let k = key(1); let raw = w.sign(&k, &plan::sell_ixs(&n, &w.mine(), coins, 1, s, &plan::Pay { cu_limit: 100_000, cu_price: 0, tip: None })[1..]);
    w.slots(1); let r = w.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs);
    let sig: [u8; 64] = raw[1..65].try_into().unwrap(); let sl = w.slot;
    w.slots(16); w.tick(); let _ = w.acts(); let now = w.now; w.bot.confirmed(&sig, sl, now);
    println!("C the bot: lp {} coins {}", w.bot.pos[0].lp, w.bot.pos[0].coins);
    assert_eq!(w.bot.pos[0].lp, lp, "the money is still in the pool");
    w.confirm = Some(1); finish(&mut w); assert_eq!((w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin)), (0, 0));
}
/// C, the look at the wallet (`reconcile`): it proves all exits at once, but only when it shows exactly what all of them together leave
#[test]
fn c_the_wallet_itself_is_the_only_proof_for_all() {
    let mut w = open(set()); w.confirm = Some(8); w.op_leaves(false); w.slots(1); let v = w.acts();
    assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none());
    w.slots(1); w.tick(); let v = w.acts(); let s = v.iter().find(|o| o.tag == "sell rest").unwrap().clone(); assert!(dropped(&mut w, &s.raw));
    assert_eq!((w.bot.pos[0].coins, w.bot.pos[0].proofs.len()), (0, 2));
    w.slots(1); look(&mut w); assert_eq!((w.bot.open_count(), w.bot.pos[0].proofs.len()), (1, 2), "the coins are there: nothing is proved");
    w.confirm = Some(1); for _ in 0..40 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } } assert_eq!(w.sim.tokens(&w.mine().coin), 0);
    // and when it is really empty, one look is enough, without any word about the transactions
    let mut w = open(set()); w.confirm = None; w.op_leaves(false); w.slots(1); w.land(); w.slots(1); w.tick(); w.land(); assert_eq!(w.sim.tokens(&w.mine().coin), 0);
    w.slots(1); look(&mut w); assert_eq!(w.bot.open_count(), 0);
}

/// E. PumpSwap switches withdrawals (or sales) off for an hour. The first three minutes are as fast as in build 2 (a try every 0.8 seconds); the whole hour
/// costs less than 0.02 SOL (build 2: 0.11). Switched on again, somebody's withdrawal is enough and we are out
#[test]
fn e_refused_for_an_hour() {
    for (bit, what) in [(16u8, "sales"), (4, "withdrawals")] {
        let mut w = five_open(); w.op_leaves(false); let v = w.acts(); let t0 = w.slot;
        if bit == 16 { let x = v.iter().find(|o| o.tag == "withdraw").unwrap().raw.clone(); w.slots(1); w.run(&x); }
        switch(&mut w, bit, true); let keep = w.wallet() as i64; let (mut n, mut early, mut stuck) = (0u64, 0u64, None);
        for i in 0..16_667u64 { w.slots(1); if i % 5 == 0 { w.trade_norm(SOL / 1000); } let x = w.now; w.bot.last_msg = x; w.tick();
            for o in w.acts() { n += 1; w.run(&o.raw); } if stuck.is_none() && w.bot.pos[0].refused >= 2 { stuck = Some((w.slot, n)); } if stuck.is_some_and(|s| w.slot == s.0 + 830) { early = n - stuck.unwrap().1; } }
        let cost = keep - w.wallet() as i64; println!("E {what} off for an hour: {n} tries, {early} of them in the first three minutes after the second refusal, {:.4} SOL", cost as f64 / 1e9);
        assert!((205..=235).contains(&early), "the first minutes: {early}"); assert!(cost < 20_000_000, "{cost}");
        // on again; a stranger is the first who gets through
        switch(&mut w, bit, false); let t = w.slot; if bit == 16 { let i = ix::sell_v2(&w.norm, pkof(&key(3)), ix::buyback(0), 1_000_000, 1); w.by(3, vec![i]); } else { let (k, s) = (pkof(&key(3)), w.side.clone()); let x = w.chain().sup / 1000; w.by(3, vec![build::create_ata_idempotent_ix(k, k, s.lp_mint, *TOKEN_2022), ix::deposit(&s, k, x, 1_000 * SOL, OPC), ix::withdraw(&s, k, x, 0, 0)]); }
        for _ in 0..60 { w.slots(1); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
        println!("E {what} on again after {:.0} min: out {} slots later", (t - t0) as f64 * 0.216 / 60.0, w.slot - t); assert!(w.bot.open_count() == 0 && w.slot - t <= 25);
    }
}
/// E, four deposits that cannot be withdrawn: an hour costs less than 0.04 SOL (build 2: 0.42), and the wallet can still pay the way out of all four
#[test]
fn e_four_at_once() {
    let (mut w, all) = four_open(); for p in &all { pick(&mut w, p); w.op_leaves(false); } switch(&mut w, 4, true); let w0 = w.wallet(); let t = w.slot;
    while w.slot < t + 16_667 { w.slots(1); if w.slot % 5 == 0 { pick(&mut w, &all[0]); w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.run(&o.raw); } }
    println!("E four stuck for an hour: {:.4} SOL in fees, {:.4} left", (w0 - w.wallet()) as f64 / 1e9, w.wallet() as f64 / 1e9); assert!(w0 - w.wallet() < 40_000_000 && w.wallet() > 60_000_000);
    // on again; nobody else withdraws. The next slow try finds it out, and the first one that is out wakes the others
    switch(&mut w, 4, false); let t = w.slot; for _ in 0..600 { w.slots(1); pick(&mut w, &all[0]); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    println!("E all four out {} slots after it was switched on", w.slot - t); assert_eq!(w.bot.open_count(), 0);
}

/// F (s8). PumpSwap's configuration is read as eight wallets that the program does not take, again and again: the sale also tries the ones it was tested
/// with. Build 2 never did, and the coin half stayed
#[test]
fn f_a_wrong_list_from_the_configuration() {
    let mut w = open(set()); let bad: [Pk; 8] = std::array::from_fn(|i| pkof(&key(210 + i as u8)));
    w.bot.set_bb(bad); w.bot.acts.clear(); w.op_leaves(false); let t = w.slot;
    for _ in 0..200 { for a in std::mem::take(&mut w.bot.acts) { match a { Act::Send(o) => { w.run(&o.raw); } Act::Facts { pool, .. } => { let n = w.now; w.bot.took(pool, bot::Facts { bb: Some(bad), bb_side: Some(0), bb_norm: Some(0), ..Default::default() }, n); } } } w.slots(1); w.trade_norm(SOL / 1000); w.tick(); if w.bot.open_count() == 0 { break; } }
    println!("F sold {} slots after he left, coins left {}", w.slot - t, w.sim.tokens(&w.mine().coin)); assert_eq!((w.bot.open_count(), w.sim.tokens(&w.mine().coin)), (0, 0)); assert!(w.slot - t < 40);
}
/// F (s9). A node whose history lags says that nothing of a deposit ever landed: it stays in the count until the wallet itself has shown twice that it is
/// not there. Found again, it counts once
#[test]
fn f_given_back_only_when_the_wallet_says_so() {
    let mut w = World::new(set()); w.to_decision(); let v = w.acts(); assert!(w.sim.run(&v[0].raw).err.is_none());
    let wait_out = |w: &mut World, run: bool| for i in 1..460u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { if run { w.sim.run(&o.raw); } } };
    wait_out(&mut w, true); let n = w.now; assert_eq!((w.bot.to_settle(n).len(), w.bot.used), (1, 1)); let p = w.side.pool;
    w.bot.settled(p, Some(bot::Settled { pool: p, ..Default::default() })); println!("F the lagging node knows nothing: used {}", w.bot.used);
    let m = w.mine(); let f = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap(); assert_eq!(f.len(), 1);
    let n = w.now; live::found_late(&mut w.bot, f, &Value::Null, n); println!("F found in the wallet: open {}, used {}", w.bot.open_count(), w.bot.used);
    assert_eq!((w.bot.open_count(), w.bot.used), (1, 1), "it is there and it counts, once");
    // one that really never landed is given back
    let mut w = World::new(set()); w.to_decision(); let _ = w.acts(); wait_out(&mut w, false); let n = w.now; w.bot.to_settle(n); let p = w.side.pool; w.bot.settled(p, Some(bot::Settled { pool: p, ..Default::default() }));
    for _ in 0..4 { w.slots(93); w.trade_norm(SOL / 1000); let (s, n) = (w.slot, w.now); w.bot.reconcile(&[], s, n); } assert_eq!(w.bot.used, 0);
}
