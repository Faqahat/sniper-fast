// WHAT IS NEW IN BUILD 3: the book against the wallet, whose the coins in the wallet are and what a sale of them must bring, the pace of an exit that is
// refused and what makes it fast again, the reserve that refused tries leave alone
use super::*;
use super::faults::{chain_node, restart};
use super::proofs::open;
use super::second::{five_open, switch};
use crate::bot::{RESERVE, GAP};

/// the balance as the driver brings it: twice, ten slots apart, long after our last transaction
fn count(w: &mut World) { for _ in 0..3 { w.slots(45); w.trade_norm(SOL / 1000); let (b, s) = (w.wallet(), w.slot); w.bot.balance_at(b, s); } }
fn pay(w: &mut World, sol: f64) { let me = w.me; let mut a = w.sim.get(&me).unwrap(); a.lamports = (a.lamports as i64 + (sol * 1e9) as i64) as u64; w.sim.set(&me, a); }
/// one deposit in and out, read from the wallet
fn one_life() -> World { let mut w = World::new(set()); let b = w.wallet(); w.bot.balance_at(b, w.slot); w.enter(); w.slots(3); w.op_leaves(false); w.slots(1); w.land(); finish(&mut w); settle(&mut w); w }

/// B, THE GENERAL GUARD. The book says what the wallet holds: nothing happens. Money is gone that the book does not know of: stop for good, the size of
/// the gap in the reason, and it is counted as lost, so that deleting the file does not make it go away
#[test]
fn b_the_book_against_the_wallet() {
    let mut w = one_life(); let r = w.bot.realized; count(&mut w);
    assert!(w.bot.trip.is_none() && w.bot.realized == r, "{:?}", w.bot.trip);
    // 0.25 SOL are not there, for whatever reason
    pay(&mut w, -0.25); let b = w.wallet(); w.slots(50); let s = w.slot; w.bot.balance_at(b, s); assert!(w.bot.trip.is_none(), "one answer is not enough");
    w.bot.balance_at(b, s + 5); assert!(w.bot.trip.is_none(), "nor two of the same moment");
    count(&mut w); let t = w.bot.trip.clone().unwrap(); println!("B {t}"); assert!(t.contains("0.25") && t.contains("LESS"));
    assert_eq!(w.bot.realized / 1_000_000, (r - 250_000_000) / 1_000_000);
    // a new start after the owner has deleted the file: the count goes on from there, no second alarm for the same gap
    let mut saved = w.bot.state(); saved["stopped_for_good"] = Value::Null; restart(&mut w, &saved); assert!(w.bot.trip.is_none()); count(&mut w); assert!(w.bot.trip.is_none(), "{:?}", w.bot.trip);
    // a second one takes the sum over the limit of the test
    pay(&mut w, -0.36); count(&mut w); assert!(w.bot.trip.is_some() && w.bot.realized < -600_000_000);
}
/// B. The owner puts SOL in: no gain, no stop, and the guard still sees what is missing afterwards. He takes some out: counted as lost, stopped for good
#[test]
fn b_the_owner_puts_in_and_takes_out() {
    let mut w = one_life(); let r = w.bot.realized; pay(&mut w, 1.0); count(&mut w); assert!(w.bot.trip.is_none() && w.bot.realized == r); assert_eq!(w.journal("the wallet holds more than this test's book says: SOL came in from outside. It is not counted as a gain").len(), 1);
    pay(&mut w, -0.2); count(&mut w); println!("B {:?}", w.bot.trip); assert!(w.bot.trip.as_ref().unwrap().contains("Did you take SOL out?")); assert!(w.bot.realized < r - 190_000_000);
    // the end of a run waits for this look (live.rs)
    let mut w = one_life(); assert!(!w.bot.compared()); count(&mut w); assert!(w.bot.compared());
    // what fees and rent can explain is no reason
    let mut w = one_life(); pay(&mut w, -0.02); count(&mut w); assert!(w.bot.trip.is_none() && GAP == 30_000_000);
}
/// B. While a deposit is open, or its result is not read yet, nothing is compared; the first quiet moment does it
#[test]
fn b_nothing_is_compared_while_money_moves() {
    let mut w = open(set()); w.bot.balance0 = Some(2_600_000_000); pay(&mut w, -0.3); count(&mut w); assert!(w.bot.trip.is_none(), "open");
    w.op_leaves(false); w.slots(1); w.land(); finish(&mut w); count(&mut w); assert!(w.bot.trip.is_none(), "not read yet: {:?}", w.bot.trip);
    settle(&mut w); count(&mut w); assert!(w.bot.trip.as_ref().unwrap().contains("0.30"), "{:?}", w.bot.trip);
}

/// D. WHOSE ARE THE COINS? Withdrawn and not sold, no ledger: our own transactions prove them. A gift on top of them stays out of it, a gift alone too,
/// and what was sold is sold. The sale in the program: to the owner's limit, never under it
#[test]
fn d_whose_coins_and_for_how_much() {
    let mut w = open(set()); w.op_leaves(false); w.slots(1); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none());
    let (me, coin, m) = (w.me, w.coin, w.mine()); let c = w.sim.tokens(&m.coin);
    let rpc = |w: &World| { let m = w.mine(); arbx::rpc::Rpc::new(chain_node(w, &[m.lp, m.coin], &[])) };
    let o = wait(node::ours(&rpc(&w), me, coin)).unwrap(); println!("D {o:?}, in the wallet {c}"); assert_eq!((o.coins, o.pool), (c, Some(w.side.pool)));
    let now = w.bot.core.now_of(&w.norm.pool).unwrap().st().sell_out(c).unwrap(); assert!((o.was as f64 / now as f64 - 1.0).abs() < 0.02, "worth {} when they came out, {now} now", o.was);
    // a node that lists every transaction twice, the second copy as failed (the pretended ones of the rehearsals do)
    { let h = w.hist.clone(); let twice = serve(move |q| match q["method"].as_str().unwrap() { "getSignaturesForAddress" => Value::Array(h.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0])).flat_map(|t| [json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": "AlreadyProcessed"}), json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})]).collect()), _ => h.iter().find(|t| t["transaction"]["signatures"][0] == q["params"][0]).cloned().unwrap_or(Value::Null) });
      assert_eq!(wait(node::ours(&arbx::rpc::Rpc::new(twice), me, coin)).unwrap().coins, c); }
    assert!(wait(node::ours(&arbx::rpc::Rpc::new(serve(|_| json!([]))), me, coin)).unwrap_err().to_string().contains("no history"), "one that has forgotten does not call them a gift");
    // half as much again from a stranger
    w.sim.token(&m.coin, &coin, &me, c + c / 2, None);
    let r = wait(desk::rests(&rpc(&w), &me, &[])).unwrap(); assert_eq!((r.len(), r[0].have, r[0].ours.as_ref().unwrap().coins), (1, c + c / 2, c)); let t = desk::rest_words(&r[0]); println!("D {t:?}"); assert!(t.0 && t.1.contains("NOT SOLD"));
    // the sale: it brings what was offered; with a limit over the price it fails
    let (least, bad) = desk::offer(now, o.was, now as f64 * 1.005); assert!(bad.is_none() && least == (now as f64 * 0.95) as u64);
    let sale = |w: &World, least: u64| { let v = plan::sell_ixs(&w.norm, &w.mine(), c, least, ix::buyback(0), &plan::Pay { cu_limit: plan::CU_SELL, cu_price: 0, tip: None }); build::sign(&build::compile_v0(me, &v, [9; 32], &[], &[]).unwrap(), &key(1)) };
    let raw = sale(&w, now * 11 / 10); assert!(w.sim.run(&raw).err.is_some(), "never under the limit");
    let (raw, b0) = (sale(&w, least), w.wallet()); let r = w.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs);
    println!("D sold for {:+.4} SOL, {} coins of the stranger left", (w.wallet() - b0) as f64 / 1e9, w.sim.tokens(&m.coin)); assert_eq!(w.sim.tokens(&m.coin), c / 2);
    // what is left is the stranger's
    let r = wait(desk::rests(&rpc(&w), &me, &[])).unwrap(); let t = desk::rest_words(&r[0]); println!("D {t:?}"); assert!(!t.0 && r[0].ours.as_ref().unwrap().coins == 0 && t.1.contains("A stranger sent them"));
    // nobody can read our transactions: that is said, and it is no permission
    let r = desk::Rest { coin, have: c, worth: now, ours: Err(anyhow::anyhow!("no history")) }; assert!(desk::rest_words(&r).0);
}
/// D. When the owner is asked twice: 15 % under what they were worth, or a pool so small that the sale itself eats more than 5 %
#[test]
fn d_a_bad_price_is_asked_about() {
    assert!(desk::offer(250, 250, 252.0).1.is_none() && desk::offer(213, 250, 214.0).1.is_none());
    assert!(desk::offer(212, 250, 214.0).1.unwrap().contains("15 % less")); assert!(desk::offer(2_000, 2_050, 2_200.0).1.unwrap().contains("so small"));
}

/// a refused exit that has been slow for a while -> how many tries go out in the next `slots`
fn tries(w: &mut World, slots: u64) -> u64 { let mut n = 0; for i in 0..slots { w.slots(1); if i % 5 == 0 { w.trade_norm(SOL / 1000); } let x = w.now; w.bot.last_msg = x; w.tick(); for o in w.acts() { n += 1; w.run(&o.raw); } } n }
fn stuck() -> World { let mut w = five_open(); w.op_leaves(false); let _ = w.acts(); switch(&mut w, 4, true); tries(&mut w, 17_500); w }
/// E. WHAT MAKES IT FAST AGAIN, for 15 seconds each time: another error, a version or a switch of PumpSwap, somebody's withdrawal after five minutes
/// without one. Not: the same error, a withdrawal like any other. Ten times at most
#[test]
fn e_what_wakes_a_refused_exit() {
    let mut w = stuck(); let calm = tries(&mut w, 700); println!("E in 150 seconds without news: {calm} tries"); assert!(calm <= 3);
    // the program's version, as the driver reads it every 20 seconds
    w.bot.set_programs(vec!["PumpSwap was replaced at slot 1".into()]); let n = tries(&mut w, 75); println!("E a new version: {n} tries in 16 seconds"); assert!((16..=22).contains(&n)); assert!(tries(&mut w, 250) <= 2, "then slow again");
    w.bot.set_programs(vec!["PumpSwap was replaced at slot 1".into()]); assert!(tries(&mut w, 75) <= 1, "nothing new");
    // another error
    let fail = |w: &mut World, code: u32| { loop { w.slots(1); let x = w.now; w.bot.last_msg = x; w.tick(); if let Some(o) = w.acts().pop() { let (s, me) = (o.raw[1..65].try_into().unwrap(), w.me); w.feed_err(vec![], me, false, 5_000, s, vec![], Some(code)); return; } } };
    fail(&mut w, 7_777); let n = tries(&mut w, 75); println!("E another error: {n} tries"); assert!(n >= 16); let _ = tries(&mut w, 100);
    // withdrawals by others: the first after a long time counts, the next ones do not
    let other = |w: &mut World| { let (s, me) = (sig(w), pkof(&key(3))); let l = ev::Lp { deposit: false, ts: 0, lp: 1, lim_base: 0, lim_quote: 0, user_base: 0, user_quote: 0, pool_base: 1, pool_quote: 1, base: 1, quote: 1, supply: 9, pool: [44; 32], user: me, user_base_ta: me, user_quote_ta: me, user_lp_ta: me }; w.feed(vec![E::Lp(l)], me, true, 5_000, s, vec![]); };
    let _ = tries(&mut w, 1_500); other(&mut w); let n = tries(&mut w, 75); println!("E somebody's withdrawal: {n} tries"); assert!(n >= 16);
    let _ = tries(&mut w, 300); other(&mut w); assert!(tries(&mut w, 75) <= 1);
    // an endless change of things does not cost an endless number of tries
    let mut n = 0; for i in 0..40 { w.bot.set_programs(vec![format!("{i}")]); n += tries(&mut w, 200); } println!("E 40 changes in half an hour: {n} tries"); assert!(n < 7 * 20 + 40);
}
/// E. THE RESERVE: under 0.02 SOL a refused try goes out every ten minutes at most, but a change still opens the way, and the first waves of an exit do not ask
#[test]
fn e_the_reserve() {
    let mut w = five_open(); w.op_leaves(false); let _ = w.acts(); switch(&mut w, 4, true); w.bot.balance = Some(RESERVE - 1);
    let first = tries(&mut w, 30); assert!(first >= 27, "the first waves go out as always: {first}");
    let n = tries(&mut w, 16_667); println!("E an hour under the reserve: {n} tries"); assert!(n <= 7);
    let need = 4 * 4_200_000; assert!(RESERVE > need && RESERVE - need >= 3_000_000, "four withdrawals can still open their accounts");
    switch(&mut w, 4, false); w.bot.set_programs(vec!["on again".into()]); tries(&mut w, 40); assert_eq!(w.sim.tokens(&w.mine().lp), 0, "out within 40 slots after the switch");
}
/// E. Under the reserve even ten changes for each of four deposits leave enough to open the accounts of four withdrawals
#[test]
fn e_the_reserve_and_ten_changes() {
    let (mut w, all) = super::second::four_open(); for p in &all { pick(&mut w, p); w.op_leaves(false); } switch(&mut w, 4, true); for _ in 0..60 { w.slots(1); pick(&mut w, &all[0]); w.trade_norm(SOL / 1000); w.tick(); for o in w.acts() { w.run(&o.raw); } }
    let me = w.me; let mut a = w.sim.get(&me).unwrap(); a.lamports = RESERVE; w.sim.set(&me, a);
    for i in 0..5_000u64 { w.slots(1); w.bot.balance = Some(w.wallet().min(RESERVE - 1)); if i % 100 == 99 { w.bot.set_programs(vec![format!("{i}")]); } let x = w.now; w.bot.last_msg = x; w.tick(); for o in w.acts() { w.run(&o.raw); } }
    println!("E the reserve after 50 changes in 18 minutes: {:.4} SOL left", w.wallet() as f64 / 1e9); assert!(w.wallet() >= 4 * 4_200_000);
    switch(&mut w, 4, false); w.bot.set_programs(vec!["on".into()]); let t = w.slot; for _ in 0..4_000 { w.slots(1); let b = w.wallet(); w.bot.balance = Some(b); pick(&mut w, &all[0]); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    println!("E all four out {} slots after it was switched on", w.slot - t); assert_eq!(w.bot.open_count(), 0); assert!(w.slot - t < 3_000, "one of them tries every ten minutes, and the first that is out wakes the others");
}
/// E. PumpSwap's switches are read with the versions: one that is off speaks against an entry, and its change wakes a refused exit
#[test]
fn e_the_switches_are_read() {
    let w = World::new(set()); let mut c = w.sim.get(&gd::GLOBAL_CONFIG).unwrap().data; let o = *gd::PUMPSWAP;
    assert!(facts::switches(&Some((o, c[..57].to_vec()))).is_none()); c[56] = 4; assert!(facts::switches(&Some((o, c[..57].to_vec()))).unwrap().contains("switched off")); c[56] = 1; assert!(facts::switches(&Some((o, c))).is_none(), "new pools are none of our business");
}
/// a deposit with thousands of refused tries: its history is read to the end, and one that begins in the middle is not believed
#[test]
fn b_a_long_history_is_read_whole() {
    let mut w = open(set()); w.op_leaves(false); w.slots(1); w.land(); finish(&mut w); for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let (n, me) = (w.now, w.me); let x = w.bot.to_settle(n).pop().unwrap(); let want = w.bot.realized;
    let h = w.hist.clone(); let lp = arbx::tx::b58(&w.mine().lp); let i = h.iter().position(|t| t["slot"].as_u64() > Some(x.in_slot)).unwrap();
    // 2,500 refused tries between the way in and the way out
    let bad = |k: usize| { let s = { let mut s = [9u8; 64]; s[..8].copy_from_slice(&(k as u64).to_le_bytes()); bs58::encode(s).into_string() }; json!({"slot": x.in_slot + 1, "blockTime": 1, "transaction": {"signatures": [s], "message": {"accountKeys": [arbx::tx::b58(&me), lp]}}, "meta": {"err": {"InstructionError": [2, {"Custom": 6000}]}, "fee": 5000, "innerInstructions": [], "loadedAddresses": {"writable": [], "readonly": []}, "preBalances": [10_000], "postBalances": [5_000]}}) };
    let mut all: Vec<Value> = h[..i].to_vec(); let late = h[i..].to_vec(); all.extend((0..2_500).map(bad)); all.extend(h[i..].iter().cloned());
    let node = |all: Vec<Value>| serve(move |q| match q["method"].as_str().unwrap() {
        "getSignaturesForAddress" => { let l: Vec<&Value> = all.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0])).collect(); let b = &q["params"][1]["before"]; let k = l.iter().position(|t| t["transaction"]["signatures"][0] == *b).map_or(0, |k| k + 1); Value::Array(l[k..].iter().take(1000).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect()) }
        _ => all.iter().find(|t| t["transaction"]["signatures"][0] == q["params"][0]).cloned().unwrap_or(Value::Null) });
    // a node that names a transaction twice (the pretended ones of the rehearsals do, for two copies of the same one)
    let twice: Vec<Value> = h.iter().flat_map(|t| [t.clone(), t.clone()]).collect(); let r = wait(node::settle(&arbx::rpc::Rpc::new(node(twice)), me, &x, &Default::default())).unwrap(); assert!((r.change - want).abs() < 2_000_000 && r.in_slot == x.in_slot);
    let r = wait(node::settle(&arbx::rpc::Rpc::new(node(all)), me, &x, &Default::default())).unwrap();
    println!("B {} failed, change {:+.4}, the book {:+.4}", r.failed, r.change as f64 / 1e9, want as f64 / 1e9); assert!(r.failed >= 2_500 && r.in_slot == x.in_slot && (r.change + 2_500 * 5_000 - want).abs() < 2_000_000);
    assert!(wait(node::settle(&arbx::rpc::Rpc::new(node(late)), me, &x, &Default::default())).unwrap_err().to_string().contains("does not know our deposit"));
}
