// THE FOURTH REVIEW: one node with an empty list of the wallet made the program forget an open deposit. What the nodes say together, what one of them shows
// when our accounts are read by address, and the words when half of an answer is missing
use super::*;
use super::faults::chain_node;
use super::proofs::{dropped, open};
use super::as_node;

/// how a node is wrong
#[derive(Clone, Copy, Debug, PartialEq)]
enum Is { Well, /** its list of the wallet is empty, everything else is there (the reviewer's V7) */ Empty, /** and it does not give our accounts by address (an error) */ ListOnly, /** it knows no account at all */ Nothing, /** it does not tell the history of an account */ Mute, /** it does not know our withdrawal yet */ Lags, Dead }
/// a node that shows the wallet as the simulator has it now, the list and the accounts by address
fn node_of(w: &World, is: Is) -> String {
    if is == Is::Dead { return "http://127.0.0.1:9".into(); }
    let m = w.mine(); let inner = arbx::rpc::Rpc::new(chain_node(w, &[m.lp, m.coin], &[m.lp, m.coin])); let slot = w.slot;
    let out: Vec<String> = w.hist.iter().filter(|t| t["meta"]["err"].is_null() && t["transaction"]["message"]["accountKeys"].as_array().unwrap().iter().any(|k| *k == arbx::tx::b58(&w.side.pool).as_str())).skip(1).map(|t| t["transaction"]["signatures"][0].as_str().unwrap().to_string()).collect();
    serve(move |q| { let (n, ctx) = (q["method"].as_str().unwrap(), |v: Value| json!({"context": {"slot": slot}, "value": v})); match (is, n) {
        (_, "getSlot") => json!(slot),
        (Is::Empty | Is::ListOnly | Is::Nothing, "getTokenAccountsByOwner") => ctx(json!([])),
        (Is::ListOnly, "getMultipleAccounts") => Value::Null,
        (Is::Nothing, "getMultipleAccounts") => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|_| Value::Null).collect())),
        (Is::Mute, "getSignaturesForAddress") => Value::Null,
        (Is::Lags, "getSignaturesForAddress") => Value::Array(wait(inner.call(n, q["params"].clone())).unwrap().as_array().unwrap().iter().filter(|t| !out.iter().any(|o| t["signature"] == o.as_str())).cloned().collect()),
        (Is::Lags, "getTransaction") if out.iter().any(|o| q["params"][0] == o.as_str()) => Value::Null,
        _ => wait(inner.call(n, q["params"].clone())).unwrap(),
    } })
}
fn nodes(w: &World, v: &[Is]) -> node::Nodes { node::Nodes::new(v.iter().enumerate().map(|(i, x)| arbx::rpc::Endpoint { name: ["node one", "node two"][i].into(), url: node_of(w, *x), bearer: None }).collect()) }
/// the driver's look at the wallet (live.rs): every node by itself, then what they say together
fn look(w: &mut World, v: &[Is]) -> Vec<Pk> {
    let n = nodes(w, v); let open: Vec<_> = w.bot.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| (p.side.pool, p.coin)).collect(); let also = w.bot.over();
    let all: Vec<(usize, live::Seen)> = (0..v.len()).filter_map(|i| Some((i, wait(live::look_now(&n.one(i), &w.me, &open, &also)).ok()?))).collect();
    let t: Vec<_> = live::together(&w.bot.book(), &all).into_iter().map(|h| h.0).collect(); let now = w.now; w.bot.looked(&t, now)
}
use Is::*;
const WRONG: [[Is; 2]; 9] = [[Empty, Well], [Well, Empty], [Empty, Empty], [Empty, Dead], [ListOnly, Well], [ListOnly, Dead], [Nothing, Well], [Nothing, Dead], [Nothing, ListOnly]];

/// 1. OPEN, and then WITHDRAWN AND NOT SOLD: twelve looks in a row beside nodes that call the wallet empty. Nothing is forgotten. Then the way out lands and
/// the stream says nothing: the wallet tells it as soon as one node reads our accounts by address, and never before that
#[test]
fn a_an_empty_list_forgets_nothing() {
    for v in WRONG { for selling in [false, true] {
        let mut w = open(set()); w.confirm = None; let own = w.mine();
        if selling { w.op_leaves(false); let o = w.acts(); assert!(w.run(&o.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none()); }
        let b = w.bot.book(); assert!(b.len() == 1 && (b[0].1 > 0) != selling && (b[0].2 > 10_000_000) == selling);
        for _ in 0..12 { w.slots(14); assert!(look(&mut w, &v).is_empty()); assert_eq!((w.bot.book(), w.bot.open_count()), (b.clone(), 1), "{v:?} selling {selling}"); }
        // now it is really gone, and nobody saw it
        if !selling { w.op_leaves(false); } w.bot.acts.clear();
        let bb = w.bb(0); let (n, s, l) = (w.norm.clone(), w.side.clone(), w.sim.tokens(&own.lp)); let pay = plan::Pay { cu_limit: 200_000, cu_price: 0, tip: None };
        if l > 0 { let raw = w.sign(&key(1), &plan::withdraw_ixs(&s, &own, l, &pay)[1..]); let r = w.sim.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); }
        let c = w.sim.tokens(&own.coin); assert!(c > 0); let raw = w.sign(&key(1), &plan::sell_ixs(&n, &own, c, 1, bb, &pay)[1..]); let r = w.sim.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); assert_eq!((w.sim.tokens(&own.lp), w.sim.tokens(&own.coin)), (0, 0));
        let mut k = 0; while w.bot.open_count() > 0 && k < 12 { w.slots(14); look(&mut w, &v); k += 1; }
        let sees = v.iter().any(|x| matches!(x, Well | Empty)); println!("1 {v:?} {}: never forgotten; really gone: {}", if selling { "coins to sell" } else { "open" }, if w.bot.open_count() == 0 { format!("seen at look {k}") } else { "nobody can say it, it stays in the book".into() }); assert_eq!(w.bot.open_count(), usize::from(!sees), "{v:?}");
    } }
}
/// 1. MORE than we thought is believed from one node: the block of our sale was dropped, one node shows the coins, the other one calls the wallet empty
#[test]
fn b_more_comes_from_one_node() {
    for v in [[ListOnly, Well], [Well, Nothing], [Well, Dead], [Empty, Empty]] {
        let mut w = open(set()); w.confirm = None; w.op_leaves(false); let o = w.acts(); assert!(w.run(&o.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none());
        // (the stream shows a sale, the wallet has its coins all the same)
        w.slots(1); let mut n = 0; for _ in 0..40 { w.slots(2); w.tick(); if let Some(o) = w.acts().into_iter().find(|o| o.tag == "sell rest") { assert!(dropped(&mut w, &o.raw)); n = 1; break; } } assert_eq!(n, 1);
        let c = w.sim.tokens(&w.mine().coin); assert!(c > 0 && w.bot.book()[0].2 == 0); for f in w.bot.pos[0].proofs.clone() { let t = w.now; w.bot.confirmed(&f.sig, f.slot, t); }
        assert_eq!(w.bot.open_count(), 1); w.slots(3); look(&mut w, &v); println!("1 {v:?}: the coins of the dropped sale are seen: {} of {c}", w.bot.book()[0].2); assert_eq!(w.bot.book()[0].2, c); 
    }
}
/// 1. The rule itself: whose slot counts, and who has to agree
#[test]
fn c_what_nodes_say_together() {
    let p = |n: u8| [n; 32]; let s = |slot: u64, held: &[(Pk, u64, u64)], blind: &[Pk]| live::Seen { slot, held: held.to_vec(), blind: blind.to_vec() }; let book = [(p(1), 500u64, 0u64)];
    let ask = |v: Vec<live::Seen>| -> Vec<(Pk, u64, u64, u64)> { live::together(&book, &v.into_iter().enumerate().collect::<Vec<_>>()).into_iter().map(|h| h.0).collect() };
    // one says it is gone, the other one has it: it is there
    assert_eq!(ask(vec![s(105, &[(p(1), 0, 0)], &[]), s(100, &[(p(1), 500, 0)], &[])]), vec![(p(1), 500, 0, 100)]);
    // both say it is gone: at the older one's slot; the withdrawal nobody saw: the same
    assert_eq!(ask(vec![s(105, &[(p(1), 0, 0)], &[]), s(100, &[(p(1), 0, 0)], &[])]), vec![(p(1), 0, 0, 100)]); assert_eq!(ask(vec![s(105, &[(p(1), 0, 70)], &[]), s(100, &[(p(1), 0, 0)], &[])]), vec![(p(1), 0, 70, 100)]);
    // by lists alone: nobody can say; more than the book has: from one, at its own slot
    assert!(ask(vec![s(105, &[(p(1), 0, 0)], &[p(1)]), s(100, &[(p(1), 0, 0)], &[p(1)])]).is_empty()); assert_eq!(ask(vec![s(105, &[(p(1), 600, 0)], &[p(1)]), s(100, &[(p(1), 0, 0)], &[])]), vec![(p(1), 600, 0, 105)]);
    // a pool the book does not know, from one node
    assert_eq!(ask(vec![s(105, &[(p(1), 500, 0), (p(2), 9, 0)], &[]), s(100, &[(p(1), 500, 0)], &[])]), vec![(p(1), 500, 0, 105), (p(2), 9, 0, 105)]); assert!(ask(vec![]).is_empty());
}
/// 1. The same for the SOL in the wallet: one node that shows too little stops nothing
#[test]
fn c_the_balance_of_every_node() { use live::purse; assert_eq!(purse(&[(0, 105), (7, 100)]), Some((7, 100))); assert_eq!(purse(&[(7, 200), (9, 100)]), Some((7, 200)), "one that hangs does not count"); assert_eq!(purse(&[(3, 9)]), Some((3, 9))); assert_eq!(purse(&[]), None); }
/// 1. A stranger opens a second account for our provider token in our name: what lies there is not what our withdrawal can move, and it hides nothing. And a
/// node that shows nothing the second time makes no gift of a deposit
#[test]
fn d_a_second_account_and_a_gift() {
    let w = open(set()); let m = w.mine(); let lp = w.sim.tokens(&m.lp); let k = [(w.side.pool, w.coin)];
    let inner = arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])); let alien = serve(move |q| { let mut v = wait(inner.call(q["method"].as_str().unwrap(), q["params"].clone())).unwrap(); if q["method"] == "getTokenAccountsByOwner" { use base64::Engine as _; let mut a = v["value"][0].clone(); let mut d = base64::engine::general_purpose::STANDARD.decode(a["account"]["data"][0].as_str().unwrap()).unwrap(); d[64..72].copy_from_slice(&1u64.to_le_bytes()); a["account"]["data"][0] = json!(base64::engine::general_purpose::STANDARD.encode(d)); a["pubkey"] = json!(arbx::tx::b58(&[7; 32])); v["value"].as_array_mut().unwrap().insert(0, a); } v });
    let r = arbx::rpc::Rpc::new(alien); assert_eq!(wait(live::holdings(&r, &w.me)).unwrap().1.iter().find(|h| h.0 == w.side.lp_mint).unwrap().1, lp); let f = wait(live::recover(&r, &w.me, &[])).unwrap(); println!("1 a stranger's second account: {} deposit(s), {} provider tokens", f.len(), f[0].lp); assert_eq!((f.len(), f[0].lp), (1, lp));
    let at = |is: Is, known: &[(Pk, Pk)], also: &[Pk]| wait(live::recover_at(&arbx::rpc::Rpc::new(node_of(&w, is)), &w.me, known, also)).unwrap();
    let c = at(Empty, &[], &[]); assert!(c.found.is_empty() && c.gifts.is_empty()); let c = at(Empty, &k, &[]); assert_eq!((c.found.len(), c.found[0].lp, c.blind.len()), (1, lp, 0)); let c = at(Empty, &[], &[w.side.pool]); assert_eq!((c.found.len(), c.gifts.len()), (1, 0)); let c = at(Nothing, &k, &[]); assert_eq!((c.found.len(), c.blind.len()), (0, 1));
    // the words for a start, for `check` and for `send-back`
    let word = |v: &[Is], known: &[(Pk, Pk)], prove: bool| wait(live::word(&nodes(&w, v), &w.me, known, prove)).unwrap(); let x = word(&[Empty, Empty], &k, false); assert!(x.found.len() == 1 && x.doubt.is_none()); let x = word(&[Empty, Well], &[], true); println!("1 the first list is empty, the ledger knows nothing: {} found, {:?}", x.found.len(), x.doubt); assert!(x.found.len() == 1 && x.doubt.unwrap().contains("do not say the same")); let x = word(&[Nothing, Nothing], &k, false); println!("1 no node knows anything: {} found, {:?}", x.found.len(), x.doubt); assert!(x.found.is_empty() && x.doubt.unwrap().contains("does not show the accounts of a deposit the ledger names"));
}
/// 1. A deposit that "never landed" is only given back to the count when our account was read, not because a list is empty
#[test]
fn e_the_count_is_not_given_back_by_an_empty_list() {
    // the entry lands and nobody sees it; a node whose history lags says that nothing ever landed
    let mut w = World::new(set()); w.to_decision(); let v = w.acts(); assert!(w.sim.run(&v[0].raw).err.is_none()); let lp = w.sim.tokens(&w.mine().lp); assert!(lp > 0);
    for i in 1..460u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.sim.run(&o.raw); } } let (n, p) = (w.now, w.side.pool); assert_eq!((w.bot.to_settle(n).len(), w.bot.used), (1, 1)); w.bot.settled(p, Some(bot::Settled { pool: p, ..Default::default() })); assert!(w.bot.over().contains(&p));
    for v in [[ListOnly, ListOnly], [Nothing, Dead], [Empty, Empty], [ListOnly, Well]] { for _ in 0..6 { w.slots(14); look(&mut w, &v); } assert_eq!(w.bot.used, 1, "{v:?}"); }
    let (s, own) = (w.side.clone(), w.mine()); let raw = w.sign(&key(1), &plan::withdraw_ixs(&s, &own, lp, &plan::Pay { cu_limit: 200_000, cu_price: 0, tip: None })[1..]); let r = w.sim.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); assert_eq!(w.sim.tokens(&own.lp), 0); for _ in 0..4 { w.slots(14); look(&mut w, &[Empty, Dead]); } println!("1 the count: 1 beside every empty list, and {} when the account itself is empty", w.bot.used); assert_eq!(w.bot.used, 0);
}
/// 3. and 4. WHOSE THE COINS ARE, asked at every node: any node that sees them counts; when one does not tell its transactions the words say so, and nobody
/// calls them a stranger's
#[test]
fn f_the_words_when_half_is_missing() {
    let mut w = open(set()); w.confirm = Some(1); w.op_leaves(false); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none()); let c = w.sim.tokens(&w.mine().coin);
    let ask = |v: &[Is]| { let (r, deaf) = wait(desk::leftover(&nodes(&w, v), &w.me, &[])).unwrap(); let t: Vec<_> = r.iter().map(desk::rest_words).collect(); println!("3 {v:?}: {t:?} {deaf:?}"); (r, t, deaf) };
    for v in [[Well, Well], [Empty, Well], [Well, Empty], [Lags, Well], [Well, Mute], [Mute, Well]] { let (r, t, deaf) = ask(&v); assert!(r.len() == 1 && r[0].have == c && r[0].ours.as_ref().unwrap().coins == c && t[0].0 && t[0].1.contains("OUR COINS") && !t[0].1.contains("KNOWN") && deaf.is_empty(), "{v:?}"); }
    for v in [[Lags, Mute], [Mute, Lags]] { let (_, t, _) = ask(&v); let name = if v[0] == Mute { "node one" } else { "node two" }; assert!(t[0].0 && t[0].1.contains("KNOWN WHOSE") && t[0].1.contains(&format!("{name} did not tell its list")) && !t[0].1.contains("stranger"), "{v:?}"); }
    let (r, t, deaf) = ask(&[Well, Dead]); assert!(r.len() == 1 && t[0].1.contains("OUR COINS") && deaf.len() == 1 && deaf[0].contains("node two did not show")); let (r, _, deaf) = ask(&[Empty, Dead]); assert!(r.is_empty() && deaf.len() == 1); assert!(wait(desk::leftover(&nodes(&w, &[Dead, Dead]), &w.me, &[])).is_err());
    // both know everything and it is not ours: a stranger's, as before
    let (_, t, _) = ask(&[Lags, Lags]); assert!(!t[0].0 || t[0].1.contains("a stranger's"), "two that lag say the same, and nobody can know better: {t:?}");
}
