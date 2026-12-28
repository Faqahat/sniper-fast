// =====================================================================================================================
// dip112 engine tests: THE LAUNCHES A LIVE ARM REFUSES, in the papers of SELLER2 and SWEEP (ps115_launch.rs; the pure parts: src/sweep/tests.rs, src/seller2_book_tests.rs)
//  * the main loop's answer = the live gate's own refusal, for every kind of launch, with the coin's accounts learned from the tx and from the run's map
//  * SWEEP's and SELLER2's records and sums: refused apart, no position held, not known = said; SELLER2's "early" with its time
//  * nothing is asked and nothing is answered while neither arm runs; asking changes no send
// =====================================================================================================================
use super::super::ps111_sl2::dip111_sl2_tests::{self as t2, at, w, Coin, H};
use super::super::ps113_sw1::dip112_sw1_tests as t1;
use super::super::ps100_sl1::STx;
use super::super::ps90_x as x90;
use super::super::ps93_both::dip93_both_tests::Ctx;
use super::*;
const S: u64 = 1_000_000_000;
const M: u64 = 1_000_000;

#[test]
fn dip112_launch_ask_and_answer() {
    let a = Ask::default(); assert!(!a.due() && a.get(&w(1), 100).is_none());
    a.ask(100, [w(1), w(2), w(1)].into_iter()); assert!(a.due() && a.n.load(Ordering::Relaxed) == 2);
    // the other thread holds a lock: this tx does without it, the next one answers
    { let g = a.said.lock().unwrap(); a.answer(|_| panic!("asked while the lock is held")); drop(g); assert!(a.due()); }
    a.answer(|m| (*m == w(1)).then_some("mayhem")); assert!(!a.due());
    assert_eq!((a.get(&w(1), 100), a.get(&w(2), 100), a.get(&w(1), 101)), (Some(Some("mayhem")), Some(None), None), "each slot has its own answer");
    a.upto(100 + KEEP - 1); assert!(a.get(&w(1), 100).is_some()); a.upto(100 + KEEP); assert!(a.get(&w(1), 100).is_none() && a.said.lock().unwrap().is_empty());
    // a main loop that stands still: what is asked does not pile up
    for s in 0..1_000u32 { a.ask(s, [w(1)].into_iter()); } assert!(a.n.load(Ordering::Relaxed) <= KEEP as usize);
}

/// THE SAME WORD AS THE LIVE GATE'S, for every kind of launch
#[test]
fn dip112_launch_the_gates_word() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("d112la", &["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-tbal", "on", "--presend-live-fam-log"]);
    let mut z = c.token(90, 1000, &[]);
    let kinds: [(&str, fn(&mut Launch)); 6] = [("ok", |_| {}), ("mayhem", |l| l.is_mayhem = true), ("legacy_create", |l| l.is_create_v2 = false), ("non_vanilla", |l| l.is_cashback = true), ("non_vanilla", |l| l.creator_fee_bps = 5), ("no_launch_accounts", |_| {})];
    let mut coins = Vec::new();
    for (i, (_, f)) in kinds.iter().enumerate() { let t = c.token(1 + i as u8, 1000, &[]); let l = c.launches.get_mut(&t.mint).unwrap(); f(l); if i == 5 { c.launches.remove(&t.mint); } coins.push(t); }
    let g = c.token(20, 1000, &[]); let l = c.launches.remove(&g.mint).unwrap(); // (known only to the run's own map)
    // NEITHER ARM RUNS: nobody answers
    c.p.sw1.sh.launch.ask(1_002, coins.iter().map(|t| t.mint)); c.clock(&mut z, 1001, 1001); assert!(c.p.sw1.sh.launch.due());
    // each arm alone is answered, on the next tx
    let k = c.p.sw1.k.clone(); c.p.sw1_apply(super::super::ps113_sw1::ctl_parse(br#"{"sw1": "log"}"#, &k, S), "t"); let k = c.p.sl2.k.clone(); c.p.sl2_apply(super::super::ps111_sl2::ctl_parse(br#"{"sl2": "log"}"#, &k, S), "t"); c.drain();
    assert!(c.p.sw1.tap.is_some() && c.p.sl2.tap.is_some());
    let all: Vec<Pk> = coins.iter().map(|t| t.mint).chain([g.mint]).collect();
    for hold in [0, 5] {
        c.p.allow_holder = hold == 5; c.p.launches.insert(g.mint, l.clone());
        let s = 1_010 + hold; c.p.sw1.sh.launch.ask(s as u32, all.iter().copied()); c.p.sl2.sh.launch.ask(s as u32, all.iter().copied());
        c.clock(&mut z, s, s); assert!(!c.p.sw1.sh.launch.due() && !c.p.sl2.sh.launch.due());
        // (the run's map is swept with the time)
        c.p.launches.insert(g.mint, l.clone());
        let ls = c.launches.clone();
        for (i, m) in all.iter().enumerate() {
            let want = kinds.get(i).map(|k| k.0).filter(|k| *k != "ok");
            assert_eq!((c.p.sw1.sh.launch.get(m, s as u32), c.p.sl2.sh.launch.get(m, s as u32)), (Some(want), Some(want)), "{i}");
            // the gate itself
            for a in [x90::SW1, x90::SL2] { let r = c.p.x90_gate(a, m, s, 40 * S, false, &|m: &Pk| ls.get(m).cloned(), &|_| false); match want { None => assert!(r.is_ok(), "{i} {:?}", r.err()), Some(x) => assert_eq!(r.err(), Some(("blocked_launch", false, Some(x)))) } }
        }
        // (a holder-reward launch: refused or not by the run's own flag)
        let mut h = c.launches[&all[0]].clone(); h.is_holder_reward = true; assert_eq!(psrearm::launch_refusal(Some(&h), c.p.allow_holder).is_none(), hold == 5);
    }
    assert!(c.p.wins.is_empty() && c.p.armed.is_empty() && c.cmds.is_empty());
}

/// SWEEP: the refused coin's buy is out of the sums and holds no position; the record has the word; nobody answered = said, and counted as before
#[test]
fn dip112_launch_in_sweeps_paper() {
    let f = t1::files("launch");
    // (`ans`: of a coin and the slot it was named for)
    let run = |ans: Option<&dyn Fn(&Pk, u32) -> Option<&'static str>>| {
        let mut c = t1::K::new(&t1::keys_of(&f, "a.sw1m", ""));
        // (one coin sells in slot 10, the other one in slot 14)
        let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_010), Coin::new(w(0x72), 1_000_006, 1_000_014)];
        for s in 1_000_000..=1_000_030 { c.play(&mut coins, s, s); if let Some(a) = ans { c.k.sh.launch.answer(|m| a(m, s + 1)); } }
        let j = c.k.json(); (c, j)
    };
    let get = |c: &t1::K, m: u8, s: u32| c.of("sw1_would").into_iter().find(|r| r["slot"] == s && r["mint"] == b58(&w(m))).cloned();
    let (a, ja) = run(Some(&|_, _| None)); let (b, jb) = run(Some(&|m, _| (*m == w(0x71)).then_some("no_launch_accounts"))); let (o, jo) = run(None);
    // (the first try on the first coin that buys: the slot of his sale, or the one before it, whose tries are good for it)
    let s = a.of("sw1_would").iter().find(|r| r["tried"] == true && r["mint"] == b58(&w(0x71)) && r["f"].as_f64() > Some(0.0)).expect("a buy")["slot"].as_u64().unwrap() as u32;
    let x = get(&a, 0x71, s).unwrap(); let y = get(&b, 0x71, s).unwrap();
    assert!(x["tried"] == true && x.get("launch").is_none() && x.get("launch_open").is_none() && ja["refused"]["tried"] == 0 && ja["refused"]["not_known"] == 0, "{x}");
    assert!(y["tried"] == false && y["why"] == "launch" && y["launch"] == "no_launch_accounts" && y["f"] == x["f"] && y["plain"] == x["plain"], "{y}");
    // every try on the first coin is gone from the sums and stands among the refused
    let sum = |c: &t1::K, w: &str, q: &str| c.of("sw1_would").iter().filter(|r| r[w] == true).map(|r| r[q].as_f64().unwrap()).sum::<f64>();
    assert!(b.of("sw1_would").iter().all(|r| !(r["tried"] == true && r["mint"] == b58(&w(0x71)))) && b.of("sw1_would").iter().all(|r| r["launch"].is_null() || r["mint"] == b58(&w(0x71))));
    assert!(jb["refused"]["tried"].as_u64().unwrap() > 0 && (jb["refused"]["net"].as_f64().unwrap() + jb["refused"]["tried"].as_f64().unwrap() * arbx::sweep::book::FEE - sum(&b, "apart", "plain")).abs() < 1e-6 && (jb["paper"]["plain"].as_f64().unwrap() - sum(&b, "tried", "plain")).abs() < 1e-6, "{jb}");
    assert!(jb["names"]["not_tried"]["launch"].as_u64().unwrap() >= jb["refused"]["tried"].as_u64().unwrap());
    // NO POSITION ON IT: refused for that one slot only, its buy no longer keeps the next slot out
    let (d, _) = run(Some(&|_, q| (q == s).then_some("mayhem"))); assert!(get(&d, 0x71, s).unwrap()["why"] == "launch" && get(&a, 0x71, s + 1).unwrap()["why"] == "position" && get(&d, 0x71, s + 1).unwrap()["tried"] == true, "{:?}", get(&d, 0x71, s + 1));
    // nobody answered: as before, and it says so
    let n = |c: &t1::K| c.of("sw1_would").iter().map(|r| (r["slot"].clone(), r["mint"].clone(), r["why"].clone(), r["net"].clone())).collect::<Vec<_>>();
    assert_eq!(n(&o), n(&a)); assert!(o.of("sw1_would").iter().all(|r| r["launch_open"] == true) && jo["refused"]["not_known"].as_u64() == Some(o.n("sw1_would") as u64));
}

/// SELLER2 likewise; and what its record says of a check that his sale in s-1 had opened: when our feed had that sale, and whether a live arm's first try had left by then
#[test]
fn dip112_launch_and_early_in_seller2s_paper() {
    let f = t2::files("launch");
    let sale = 1_000_040u32;
    // the coin is refused up to the names of slot `sale` and learned after: slot sale + 1 is tried, its check stands open from the start
    let run = |ms: u64, more: &str, till: u32| {
        let mut c = t2::K::new(&t2::keys_of(&f, "a.sl2m", "small.json", more)); let mut coin = Coin::new(w(0x71), 1_000_002, sale);
        for s in 1_000_000..=1_000_110 {
            c.k.tx(&STx { slot: s, idx: 1, fee: 1, cr: vec![], tr: vec![] }, at(s, 1)); c.k.tick(at(s, 60), s as u64, None);
            for (i, x) in coin.slot(s).iter().enumerate() { c.k.tx(x, at(s, if s == sale { ms + i as u64 } else { 70 + i as u64 })); }
            c.k.sh.launch.answer(|_| (s < till).then_some("mayhem")); c.pump();
        }
        c
    };
    let a = run(100, "", 0); let b = run(100, "", sale); let all = run(100, "", u32::MAX);
    let of = |c: &t2::K, s: u32| c.of("sl2_would_fill").into_iter().find(|r| r["slot"] == s).cloned();
    // bought in the slot of his sale: the slot behind it is kept out by the position; refused: it is not, and the refused one stands beside with its word
    assert!(of(&a, sale).unwrap()["pays"]["s"].is_array() && of(&a, sale).unwrap().get("launch").is_none() && of(&a, sale + 1).is_none());
    let r = of(&b, sale).unwrap(); assert!(r["launch"] == "mayhem" && r["pays"] == of(&a, sale).unwrap()["pays"] && r["tried_by"] == serde_json::json!(["s"]), "{r}");
    let (ja, jb, jc) = (a.k.json(), b.k.json(), all.k.json()); let q = |j: &serde_json::Value, p: &str, k: &str| j["paper"]["s"][p][k].as_f64().unwrap();
    assert_eq!((q(&ja, "all", "fills"), q(&ja, "refused", "slots"), q(&jb, "all", "fills"), q(&jb, "refused", "fills")), (1.0, 0.0, 1.0, 1.0), "{jb}");
    assert_eq!((q(&jc, "all", "slots"), q(&jc, "refused", "plain"), jc["paper"]["s"]["load"]["sent"].as_u64()), (0.0, q(&ja, "all", "plain"), Some(0))); assert!(jc["paper"]["s"]["load"]["launch_refused"].as_u64().unwrap() > 0);
    // THE TIME of his sale in s-1 (slot `sale` began at 1 ms): 99 ms = before the first try at 160; with a start at 90 ms it had left; 169 ms = behind it
    let e = of(&b, sale + 1).unwrap(); assert!(e["early"] == true && e["early_ms"] == 99.0 && e["early_before_tries"] == true && e.get("launch").is_none() && e["pays"]["s"].is_array(), "{e}");
    let e = of(&run(100, r#""sl2_start_ms": 90"#, sale), sale + 1).unwrap(); assert!(e["early_ms"] == 99.0 && e["early_before_tries"] == false, "{e}");
    let e = of(&run(170, "", sale), sale + 1).unwrap(); assert!(e["early_ms"] == 169.0 && e["early_before_tries"] == false, "{e}");
    assert!(of(&a, sale).unwrap().get("early_ms").is_none(), "a sale in the slot itself is not early");
    let _ = (H, M);
}
