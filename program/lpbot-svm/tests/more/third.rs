// THE THIRD REVIEW'S FAULT: a deposit was closed because a small sale was proved, with 0.24 SOL of coins still in the wallet. Only the wallet itself closes one
use super::*;
use super::proofs::{dropped, open};
use super::as_node;

fn worth(w: &World, c: u64) -> f64 { w.bot.core.now_of(&w.norm.pool).map_or(0, |n| n.st().sell_out(c.max(1)).unwrap_or(0)) as f64 / 1e9 }
/// a transaction of ours that lands and that the stream never shows
fn unseen(w: &mut World, raw: &[u8]) -> bool { w.idx += 1; let b0 = w.wallet(); let r = w.sim.run(raw); let b1 = w.wallet(); let v = as_node(raw, &r, w.slot, b0, b1); w.hist.push(v); r.err.is_none() }
fn result(w: &mut World, blind: bool) { for _ in 0..4 { w.slots(110); w.tick(); w.land(); } let n = w.now; let mut v = w.bot.to_settle(n); v.extend(w.bot.unsettled.iter().cloned()); for x in v { let p: Pk = bs58::decode(&x.pool).into_vec().unwrap().try_into().unwrap(); let r = if blind { None } else { wait(node::settle(&arbx::rpc::Rpc::new(serve(history(w))), w.me, &x, &Default::default())).ok() }; w.bot.settled(p, r); } }

/// 1. The stream shows the joint exit in a block that is dropped, the bare withdrawal lands unseen, the first sales are lost; then the small rest is sold and
/// proved. The coins must be sold all the same, soon, and the book must be the wallet's. `word`: slots until the nodes confirm, `lag`: until they tell of
/// the withdrawal that the stream never showed (999: never)
#[test]
fn a_another_copy_landed() {
    for blind in [false, true] { for word in [1u64, 3, 20] { for lag in [2u64, 5, 14, 999] {
        let mut w = World::new(set()); let w0 = w.wallet() as i64; w.enter(); w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w.confirm = Some(word); w.op_leaves(false); let his = w.slot;
        let v = w.acts(); let o = |t: &str| v.iter().find(|o| o.tag == t).unwrap().raw.clone(); assert!(dropped(&mut w, &o("out"))); assert!(unseen(&mut w, &o("withdraw")));
        let (mut sold, mut over) = (None, None);
        for i in 1..700u64 {
            w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } if i >= lag && i % 2 == 0 { super::review3::ask(&mut w); } w.tick(); w.land();
            let every = if w.bot.pos.iter().any(|p| !p.proofs.is_empty() || !p.undone.is_empty() && p.phase != Phase::Done) { 14 } else { 93 };
            if i % every == 0 && w.bot.open_count() > 0 { let m = w.mine(); let h = [(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))]; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); }
            if sold.is_none() && w.sim.tokens(&w.mine().coin) == 0 { sold = Some(w.slot - his); }
            // never closed while the wallet holds more than dust
            if w.bot.open_count() == 0 { assert!(worth(&w, w.sim.tokens(&w.mine().coin)) < 0.0001, "closed with coins in the wallet"); over.get_or_insert(w.slot - his); }
        }
        let left = w.sim.tokens(&w.mine().coin); result(&mut w, blind); let real = w.wallet() as i64 - w0;
        println!("1 word after {word:2} slots, the nodes tell of the withdrawal after {lag:3}, history {}: sold {sold:?} and closed {over:?} slots after he left, coins left {left}; the book {:+.4}, the wallet {:+.4}, trip {:?}", if blind { "unreadable" } else { "readable" }, w.bot.realized as f64 / 1e9, real as f64 / 1e9, w.bot.trip);
        assert_eq!(left, 0); assert!(sold.unwrap() <= 40 && over.unwrap() <= 60); assert!(w.bot.realized <= real + 1_000_000, "never better than the wallet (but for a fee nobody saw)"); if !blind { assert!(w.bot.trip.is_none() && w.bot.realized == real); }
    } } }
}

/// 1. The wallet itself says when a deposit is over: not while it holds coins, not on an answer from before our last transaction, not while no node answers
#[test]
fn a_only_the_wallet_closes_a_deposit() {
    let mut w = open(set()); w.confirm = None; w.op_leaves(false); w.land(); w.slots(1); w.tick(); w.land(); let m = w.mine(); assert!(w.sim.tokens(&m.lp) == 0 && w.sim.tokens(&m.coin) == 0);
    // proved by the nodes one by one, all of them: it stays open all the same
    for f in w.bot.pos[0].proofs.clone() { let n = w.now; w.bot.confirmed(&f.sig, f.slot, n); } w.slots(300); w.tick(); assert_eq!((w.bot.pos[0].phase, w.bot.pos[0].proofs.len(), w.bot.open_count()), (Phase::Selling, 0, 1)); assert!(w.bot.waiting() && w.acts().is_empty(), "nothing is sent for it either");
    let (p, last, n) = (w.side.pool, w.bot.last_own, w.now); w.bot.shows(&[(p, 0, 0)], last, n); assert_eq!(w.bot.open_count(), 1, "an old answer closes nothing");
    w.bot.shows(&[(p, 0, 0)], last + 1, n); assert_eq!((w.bot.open_count(), w.bot.pos[0].phase), (0, Phase::Done)); assert!(!w.bot.waiting());
}

/// 2. Whose the coins are says what ALL nodes know together: one that has forgotten everything, and two that each miss something else
#[test]
fn b_two_nodes_know_more_than_one() {
    let mut w = open(set()); w.confirm = Some(1); w.op_leaves(false); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none()); let c = w.sim.tokens(&w.mine().coin);
    // half of it is sold
    let (n, s) = (w.norm.clone(), w.bb(0)); let raw = w.sign(&key(1), &plan::sell_ixs(&n, &w.mine(), c / 2, 1, s, &plan::Pay { cu_limit: 100_000, cu_price: 0, tip: None })[1..]); w.slots(1); let r = w.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); let left = w.sim.tokens(&w.mine().coin);
    let sale = bs58::encode(&raw[1..65]).into_string(); let all = history(&w); let ata = arbx::pda::ata(&w.me, &w.coin, &TOKEN_2022); let first = all(&json!({"method": "getSignaturesForAddress", "params": [arbx::tx::b58(&ata)]})).as_array().unwrap().last().unwrap()["signature"].as_str().unwrap().to_string();
    // a node that leaves out the transactions named (`*`: every one)
    let node = |miss: &str| { let (h, miss) = (history(&w), miss.to_string()); arbx::rpc::Rpc::new(serve(move |q| { let v = h(q); match q["method"].as_str().unwrap() { "getSignaturesForAddress" => Value::Array(v.as_array().unwrap().iter().filter(|t| miss != "*" && t["signature"] != miss.as_str()).cloned().collect()), "getTransaction" if miss == "*" || q["params"][0] == miss.as_str() => Value::Null, _ => v } })) };
    let ask = |v: &[arbx::rpc::Rpc]| wait(node::ours_of(v, w.me, w.coin)).map(|o| o.coins).map_err(|e| format!("{e:#}"));
    println!("2 really {left} of ours. The first alone (forgotten all): {:?}; without the sale: {:?}; without the entry: {:?}", ask(&[node("*")]), ask(&[node(&sale)]), ask(&[node(&first)]));
    assert!(ask(&[node("*")]).unwrap_err().contains("no history")); assert_eq!(ask(&[node("*"), node("")]), Ok(left)); assert_eq!(ask(&[node(""), node("*")]), Ok(left));
    assert_ne!(ask(&[node(&sale)]), Ok(left)); assert_eq!(ask(&[node(&sale), node(&first)]), Ok(left)); assert!(ask(&[node("*"), node("*")]).unwrap_err().contains("the nodes have no history"));
}

/// 1. The order that a rehearsal of the finished program found: the small rest is sold and proved, THEN a node tells of the bare withdrawal, and only then
/// somebody looks at the wallet. The withdrawal must not count a second time (0.24 SOL and too many coins, a sale that can never go through)
#[test]
fn a_the_other_copy_is_told_first() {
    for lost in [false, true] {
        let mut w = World::new(set()); let w0 = w.wallet() as i64; w.enter(); w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w.confirm = None; w.op_leaves(false); let his = w.slot;
        let v = w.acts(); let o = |t: &str| v.iter().find(|o| o.tag == t).unwrap().raw.clone(); assert!(dropped(&mut w, &o("out"))); assert!(unseen(&mut w, &o("withdraw")));
        w.slots(1); w.tick(); let v = w.acts(); let r = v.iter().find(|o| o.tag == "sell rest").unwrap().raw.clone(); assert!(w.run(&r).err.is_none()); let sig: [u8; 64] = r[1..65].try_into().unwrap();
        // with `lost` the proofs come so late that both exits were taken back before
        if lost { w.slots(20); w.tick(); let _ = w.acts(); } let (s, n) = (w.slot, w.now); w.bot.confirmed(&sig, s, n); assert_eq!(w.bot.pos[0].coins, 0);
        w.slots(6); super::review3::ask(&mut w); let (think, have) = (w.bot.pos[0].coins, w.sim.tokens(&w.mine().coin)); println!("1 the withdrawal told, lost {lost}: we think {think}, there are {have}, flow {:+.4}", w.bot.pos[0].flow as f64 / 1e9); assert_eq!(think, have);
        w.confirm = Some(3); finish(&mut w); println!("1 closed {} slots after he left", w.slot - his); assert!(w.slot - his <= 60); let book = w.bot.realized; result(&mut w, false); let real = w.wallet() as i64 - w0; println!("1 the book before the wallet's transactions were read {:+.4}, after {:+.4}, the wallet {:+.4}", book as f64 / 1e9, w.bot.realized as f64 / 1e9, real as f64 / 1e9);
        assert!(w.bot.trip.is_none() && w.bot.realized == real && (book - real).abs() < 1_000_000);
    }
}
/// 1. Fewer coins than we think: what is there is sold at once, not only after two looks forty slots later
#[test]
fn a_fewer_coins_than_we_think() {
    let mut w = open(set()); w.confirm = Some(1); w.op_leaves(false); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none()); w.slots(3); let his = w.slot;
    w.bot.pos[0].coins += 1_000_000; let m = w.mine(); let h = [(w.side.pool, 0, w.sim.tokens(&m.coin))]; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); assert_eq!(w.bot.pos[0].coins, h[0].2);
    // an empty wallet needs two looks: one node that has forgotten our account closes nothing
    w.slots(1); let (s, n) = (w.slot, w.now); w.bot.reconcile(&[(w.side.pool, 0, 0)], s, n); assert_eq!((w.bot.pos[0].coins, w.bot.open_count()), (h[0].2, 1));
    w.tick(); w.land(); finish(&mut w); assert_eq!(w.sim.tokens(&w.mine().coin), 0); assert!(w.slot - his < 20);
}
/// 1. A node's answer that was on its way while the wallet closed the deposit: it changes nothing any more, neither the coins nor the book
#[test]
fn a_told_after_the_end() {
    let mut w = open(set()); w.confirm = Some(1); w.op_leaves(false); let v = w.acts(); let o = |t: &str| v.iter().find(|o| o.tag == t).unwrap().raw.clone(); assert!(dropped(&mut w, &o("out"))); let x = o("withdraw"); assert!(unseen(&mut w, &x));
    finish(&mut w); assert_eq!((w.bot.open_count(), w.sim.tokens(&w.mine().coin)), (0, 0)); let (book, n) = (w.bot.realized, w.now); assert!(book <= 0, "no gain before the wallet's own transactions are read: {book}");
    let sig: [u8; 64] = x[1..65].try_into().unwrap(); let t = w.hist.iter().find(|t| t["transaction"]["signatures"][0] == bs58::encode(sig).into_string().as_str()).cloned().unwrap(); let (m, _) = node::message(&t, &sig).unwrap(); w.bot.on_node(m, n);
    println!("1 told after the end: open {}, the book {:+.4} before, {:+.4} after", w.bot.open_count(), book as f64 / 1e9, w.bot.realized as f64 / 1e9); assert_eq!((w.bot.open_count(), w.bot.pos[0].phase, w.bot.pos[0].coins), (0, Phase::Done, 0)); assert!((w.bot.realized - book).abs() < 1_000_000);
}
