// THE REVIEW'S FAULTS, each as a test that fails on the program of 25 December 2:50 AM (binary 75e6209b) and passes now. This file only uses what the
// old program had too, so it runs against both (BUILD.md, "Tests again")
use super::*;

fn b58(k: &Pk) -> String { arbx::tx::b58(k) }
fn acc(w: &World, k: &Pk) -> Value { use base64::Engine as _; w.sim.get(k).map_or(Value::Null, |a| json!({"lamports": a.lamports, "owner": b58(&a.owner.to_bytes()), "data": [base64::engine::general_purpose::STANDARD.encode(&a.data), "base64"], "executable": false, "rentEpoch": 0, "space": a.data.len()})) }
/// a node that shows the wallet's accounts `own`, and any other account as the simulator has it now
pub fn chain_node(w: &World, own: &[Pk], more: &[Pk]) -> String {
    let mut all = std::collections::HashMap::new();
    let mut ks = facts::keys(&w.side.pool, &w.coin);
    ks.extend([w.side.lp_mint, w.norm.lp_mint, ata(&pkof(&key(2)), &w.side.lp_mint, &TOKEN_2022)]);
    ks.extend(more);
    for k in ks { all.insert(b58(&k), acc(w, &k)); }
    let own: Vec<Value> = own.iter().filter(|k| w.sim.get(k).is_some()).map(|k| json!({"pubkey": b58(k), "account": acc(w, k)})).collect();
    let (slot, told) = (w.slot, history(w));
    serve(move |q| { let ctx = |v: Value| json!({"context": {"slot": slot}, "value": v}); match q["method"].as_str().unwrap() {
        "getMultipleAccounts" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|k| all.get(k.as_str().unwrap()).cloned().unwrap_or(Value::Null)).collect())),
        "getTokenAccountsByOwner" => ctx(Value::Array(own.clone())),
        "getSignaturesForAddress" | "getTransaction" | "getSignatureStatuses" => told(q),
        m => panic!("{m}") } })
}
/// a new process: the key, the ledger and what the node answers
pub fn restart(w: &mut World, saved: &Value) {
    let m = w.mine();
    let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), eyes::Core::new(eyes::Cfg { hindsight: false, a: 0.5, ..Default::default() }));
    b.bh = ([33; 32], w.now); b.last_msg = w.now; b.balance = Some(w.wallet()); b.programs = Some(vec![]);
    live::resume(&mut b, saved);
    let found = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(w, &[m.lp, m.coin], &[])), &w.me, &live::known(saved))).unwrap();
    live::take_over(&mut b, found, saved, w.now);
    w.bot = b;
}
fn open(set: Set) -> World { let mut w = World::new(set); w.enter(); w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w }

/// FAULT 6. pump.fun writes eight other buy-back wallets into PumpSwap's configuration; no new program. With a deposit open: the first sale names an
/// old one and fails (6053), the configuration is read, the next one goes through. Before an entry: the new ones are used from the start
#[test]
fn f06_other_buyback_wallets() {
    let c = *gd::GLOBAL_CONFIG;
    let change = |w: &mut World| {
        let mut a = w.sim.get(&c).unwrap(); let coin = w.coin;
        for i in 0..8u8 {
            let k = pkof(&key(200 + i));
            a.data[643 + 32 * i as usize..675 + 32 * i as usize].copy_from_slice(&k);
            // PumpSwap's owner opens their accounts before he switches: here two of them
            if i == 3 || i == 5 { w.sim.fund(&k, SOL); w.sim.token(&ata(&k, &wsol(), &TOKEN_PROGRAM), &wsol(), &k, 0, None); w.sim.token(&ata(&k, &coin, &TOKEN_2022), &coin, &k, 0, None); }
        }
        w.sim.set(&c, a);
    };
    // with a deposit open
    let mut w = open(set()); change(&mut w);
    w.slots(3); w.op_leaves(false);
    let (t, r) = (w.slot, w.land());
    println!("F06 the first wave: {:?}", r.iter().map(|x| (x.0, x.1.is_none())).collect::<Vec<_>>());
    let mut n = 0; while w.bot.open_count() > 0 && n < 250 { w.slots(1); w.tick(); w.land(); n += 1; }
    println!("F06 sold {} slots after he left: coins left {}, {:+.4} SOL", w.slot - t, w.sim.tokens(&w.mine().coin), gain(&w));
    assert_eq!((w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin)), (0, 0));
    assert!(w.slot - t < 12 && gain(&w) > -0.02);
    // before the entry
    let mut w = World::new(set()); change(&mut w);
    w.enter(); w.slots(3); w.op_leaves(false); let r = w.land();
    assert!(r[0].0 == "out" && r[0].1.is_none(), "the very first exit goes through: {r:?}");
}
/// FAULT 7. PumpSwap is replaced while a deposit is open: out at once
#[test]
fn f07_a_new_program_ends_the_open_deposit() {
    let mut w = open(set());
    w.bot.programs = Some(vec!["PumpSwap was replaced at slot 1".into()]);
    for _ in 0..20 { w.slots(3); w.trade_norm(SOL / 1000); w.tick(); w.land(); }
    assert_eq!((w.bot.pos[0].phase, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin)), (Phase::Done, 0, 0));
}
/// FAULT 8. The program was down while the deposit ended, and the wallet's history cannot be read: the loss counts as the whole deposit and the test
/// stops. When the history can be read after all, the true number takes its place
#[test]
fn f08_an_unknown_result_is_a_whole_loss() {
    let mut w = open(set());
    let saved = w.bot.state(); // the ledger as it stood when the program was killed: open
    w.op_leaves(true); let v = std::mem::take(&mut w.bot.acts); for _ in 0..30 { w.arb(); } w.bot.acts = v; w.land(); finish(&mut w);
    w.slots(100);
    restart(&mut w, &saved);
    assert_eq!((w.bot.open_count(), w.bot.unsettled.len()), (0, 1));
    let p = w.side.pool; let x = w.bot.unsettled[0].clone();
    w.bot.settled(p, None);
    println!("F08 not known: {:+.4} SOL booked, {:?}, still asked for: {}", gain(&w), w.bot.trip, w.bot.unsettled.len());
    assert_eq!(w.bot.realized, -(HALF as i64));
    assert!(w.bot.trip.is_some() && w.bot.unsettled.len() == 1);
    w.bot.settled(p, None); assert_eq!(w.bot.realized, -(HALF as i64), "asked twice, counted once");
    // the ledger carries it over the next start
    let l = w.bot.state(); assert_eq!((l["realized"].as_i64(), l["unsettled"].as_array().unwrap().len()), (Some(-(HALF as i64)), 1));
    let r = wait(node::settle(&arbx::rpc::Rpc::new(serve(history(&w))), w.me, &x, &Default::default())).unwrap();
    w.bot.settled(p, Some(r.clone()));
    println!("F08 read later: {:+.4} SOL", gain(&w));
    assert_eq!((w.bot.realized, w.bot.unsettled.len()), (r.change, 0));
    // a deposit the program saw from the beginning to the end needs no history: its own sum stays
    let mut w = open(set()); w.op_leaves(false); w.land(); finish(&mut w); for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let sum = w.bot.realized; let n = w.now; let v = w.bot.to_settle(n); assert_eq!(v.len(), 1);
    let p = w.side.pool; w.bot.settled(p, None);
    assert_eq!((w.bot.realized, w.bot.trip.clone()), (sum, None)); assert!(sum > -10_000_000);
}
/// FOUND WHILE TESTING FAULT 14. The nodes show our deposit only some time after the start. What went into it is not known then; its way out must
/// not be booked as a gain of 0.49 (the limit of 0.6 would let 1.1 go), and when nobody can read the wallet it counts as lost
#[test]
fn f14_found_late_is_not_a_gain() {
    for known in [true, false] {
        let mut w = open(set());
        let saved = if known { w.bot.state() } else { Value::Null };
        let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), eyes::Core::new(eyes::Cfg { hindsight: false, a: 0.5, ..Default::default() }));
        b.bh = ([33; 32], w.now); b.last_msg = w.now; b.balance = Some(w.wallet()); b.programs = Some(vec![]);
        live::resume(&mut b, &saved);
        live::take_over(&mut b, vec![], &saved, w.now); w.bot = b; assert_eq!(w.bot.open_count(), 0);
        w.slots(100); let m = w.mine();
        let found = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap(); assert_eq!(found.len(), 1);
        let n = w.now; live::take_over(&mut w.bot, found, &Value::Null, n); assert_eq!((w.bot.open_count(), w.bot.used), (1, 1));
        w.op_leaves(false); w.land(); finish(&mut w);
        println!("F14 found late, in the ledger {known}: {:+.4} SOL booked before the wallet is read", gain(&w));
        assert_eq!(w.bot.open_count(), 0); assert!(w.bot.realized <= 0, "{} is no gain", w.bot.realized);
        for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
        let n = w.now; assert_eq!(w.bot.to_settle(n).len(), 1);
        let p = w.side.pool; w.bot.settled(p, None);
        assert_eq!(w.bot.realized, -(HALF as i64)); assert!(w.bot.trip.is_some());
    }
}
/// FAULT 9. The machine's clock is set back by a minute while an exit is under way whose first copies are lost
#[test]
fn f09_the_clock_is_set_back() {
    let mut w = open(set());
    w.op_leaves(false); assert!(!w.acts().is_empty());
    w.now -= 60 * SOL; let (mut waves, mut first) = (0, None);
    for i in 1..100u64 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); if !w.acts().is_empty() { waves += 1; first.get_or_insert(i); } }
    println!("F09 the next wave after {first:?} slots, {waves} in 100 slots");
    assert!(first.is_some_and(|f| f <= 3) && waves > 10);
}
/// FAULT 10b. Somebody sends us provider tokens: of a coin's normal pool (they must not keep the start from finding our deposit), and a little of
/// a stranger's side pool (that is no deposit of ours and stops nothing)
#[test]
fn f10_gifts_do_not_stop_us() {
    let mut w = open(set());
    let gift = ata(&w.me, &w.norm.lp_mint, &TOKEN_2022);
    let (m, me) = (w.norm.lp_mint, w.me); w.sim.token(&gift, &m, &me, 20_000, None);
    let mine = w.mine(); let saved = w.bot.state();
    let r = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[gift, mine.lp, mine.coin], &[])), &w.me, &live::known(&saved)));
    let r = r.unwrap_or_else(|e| panic!("the start fails: {e:#}"));
    assert_eq!((r.len(), r[0].lp), (1, w.bot.pos[0].lp));
    // and without any ledger (a new folder): ours is still found
    let r = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[gift, mine.lp, mine.coin], &[])), &w.me, &[])).unwrap(); assert_eq!(r.len(), 1);
    let p = pit(&w); add_coin(&mut w, 101, 8_421); let q = open_side(&mut w, 9, 900);
    let (g2, m2) = (ata(&w.me, &w.side.lp_mint, &TOKEN_2022), w.side.lp_mint); w.sim.token(&g2, &m2, &me, 20_000, None);
    for _ in 0..4 {
        w.slots(95); w.trade_norm(SOL / 1000); let (s, n) = (w.slot, w.now);
        let h = vec![(p.side.pool, w.sim.tokens(&mine.lp), w.sim.tokens(&mine.coin)), (q.side.pool, 20_000, 0)];
        let un = w.bot.reconcile(&h, s, n);
        if !un.is_empty() { let mut f = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[g2], &[])), &w.me, &[])).unwrap(); f.retain(|x| un.contains(&x.side.pool)); live::take_over(&mut w.bot, f, &Value::Null, n); }
    }
    assert_eq!((w.bot.stop.clone(), w.bot.used), (None, 1), "a gift of 0.00002 SOL");
}
/// FAULT 10a. The ledger is empty or broken: the start says what to do, and what it says works: a new folder finds the deposit and leaves it
#[test]
fn f10_a_broken_ledger_has_a_way_out() {
    for text in ["", "{\"wallet\": \"", "\0\0\0"] {
        let mut w = open(set());
        let (d, me) = (dir("broken"), b58(&w.me));
        std::fs::write(d.join("ledger.json"), text).unwrap();
        for new in [false, true] { let e = format!("{:#}", live::folder(&d, &me, new, Path::new("/x")).err().unwrap()); assert!(e.contains("--new-test") && e.contains("ANOTHER_FOLDER") && e.contains("START NOW"), "{e}"); }
        let f = live::folder(&dir("broken2"), &me, true, Path::new("/x")).unwrap();
        restart(&mut w, &f.saved);
        assert_eq!((w.bot.open_count(), w.bot.used, w.bot.stop.is_some()), (1, 1, true), "taken over, counted, and it only leaves");
        for _ in 0..40 { w.slots(4); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
        assert_eq!((w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin)), (0, 0));
    }
}
/// FAULT 13. He takes his money out in parts, every one under half of what is there: out behind the first one that is 10 % or more, or as soon as all
/// together are. A stranger's small withdrawal is no sign
#[test]
fn f13_he_leaves_in_parts() {
    for parts in [vec![45u64], vec![49], vec![20], vec![6, 6], vec![3, 3, 3, 3]] {
        let mut w = open(set());
        let (o, s) = (pkof(&key(2)), w.side.clone()); let lp = w.sim.tokens(&ata(&o, &s.lp_mint, &TOKEN_2022));
        let (mut sent, mut sum) = (0, 0);
        for p in &parts { assert_eq!(sent, 0, "{parts:?}: too early at {sum} %"); w.slots(5); w.by(2, vec![ix::withdraw(&s, o, lp / 100 * p, 0, 0)]); sum += p; sent += w.bot.acts.len(); }
        assert!(sent > 0, "{parts:?}: nothing was sent");
        assert!(w.bot.pos[0].why.contains("operator left") && w.bot.pos[0].story.his_slot == w.slot);
        w.land(); finish(&mut w); assert_eq!(w.sim.tokens(&w.mine().lp), 0);
    }
    // a stranger puts in 3 % and takes it out again, twice: nothing
    let mut w = open(set());
    let (k3, s) = (pkof(&key(3)), w.side.clone()); let lp = w.chain().sup / 33;
    w.by(3, vec![build::create_ata_idempotent_ix(k3, k3, s.lp_mint, *TOKEN_2022), ix::deposit(&s, k3, lp, 100 * SOL, OPC)]);
    for _ in 0..2 { w.slots(5); let half = lp / 2; w.by(3, vec![ix::withdraw(&s, k3, half, 0, 0)]); w.tick(); assert!(w.land().is_empty()); }
    assert_eq!(w.bot.pos[0].phase, Phase::Open);
}
/// FAULT 13 over a restart: he took a fifth out while the program was down
#[test]
fn f13_a_part_was_gone_after_the_restart() {
    for part in [0u64, 20] {
        let mut w = open(set());
        let saved = w.bot.state();
        if part > 0 { let (o, s) = (pkof(&key(2)), w.side.clone()); let lp = w.sim.tokens(&ata(&o, &s.lp_mint, &TOKEN_2022)); w.by(2, vec![ix::withdraw(&s, o, lp / 100 * part, 0, 0)]); }
        w.bot.acts.clear(); w.slots(50);
        restart(&mut w, &saved);
        assert_eq!(w.bot.pos[0].phase, if part > 0 { Phase::Leaving } else { Phase::Open });
    }
}
