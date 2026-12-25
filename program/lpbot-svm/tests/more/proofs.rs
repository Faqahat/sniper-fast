// THE REVIEW'S FAULTS 1, 2, 4 in the parts the old program did not have: a blockhash judged by its slot, the proof of an exit by the node, the way out
// after a fault of our own code; the transfer back of fault 5; the lines of fault 12
use super::*;
use super::faults::{chain_node, restart};
use crate::bot::{PROOF_NS, SLOT_NS as SN};

pub fn open(set: Set) -> World { let mut w = World::new(set); w.enter(); w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w }
fn hash(n: u64) -> [u8; 32] { let mut h = [1u8; 32]; h[..8].copy_from_slice(&n.to_le_bytes()); h }

/// FAULT 1. Two nodes, asked once a second. Whose blockhash do we sign with, how old is it, and when do we leave?
#[test]
fn f01_the_blockhash_is_judged_by_its_slot() {
    // (what hangs from slot 20 on, does the program leave, blockhash at the end alive)
    // 0: nothing. 1: node 1 hangs but answers. 2: node 2. 3: both nodes. 4: the stream alone. 5: a node that jumps on in steps of 40 slots
    for case in 0..6u8 {
        let mut w = World::new(set()); w.enter();
        let s0 = w.slot; let (mut oldest, mut left) = (0, None);
        for i in 0..200u64 {
            w.slots(1);
            if case != 4 || i < 20 { w.trade_norm(SOL / 1000); } else { let n = w.now; w.bot.last_msg = n; } // case 4: it is alive and tells old slots
            if i % 5 == 0 { for node in 0..2usize {
                let hangs = i >= 20 && (case == 3 || (case == 1 && node == 0) || (case == 2 && node == 1));
                let at = if hangs { s0 + 20 } else if case == 5 { s0 + i / 40 * 40 } else { w.slot };
                let n = w.now; w.bot.hash(node, hash(at), at, n);
            } }
            w.tick();
            let b = w.bot.bh; let signed = (s0..=w.slot).find(|s| hash(*s) == b.0).unwrap();
            let (true_age, told) = (w.slot - signed, w.now.saturating_sub(b.1) / SN);
            if case != 4 { assert!(told >= true_age && told <= true_age + 6, "case {case}, slot {i}: {told} slots told, {true_age} true"); }
            oldest = oldest.max(true_age);
            let v = w.acts();
            if !v.is_empty() && left.is_none() { left = Some((i, true_age, w.bot.pos[0].why.clone())); assert!(true_age < 60, "it goes out while the blockhash lives"); }
            if case == 1 && i == 150 { let l = w.bot.lines(w.now).join("\n"); println!("{l}"); assert!(l.contains("NODE 1 HANGS") && l.contains("from node 2")); }
        }
        println!("F01 case {case}: oldest blockhash {oldest} slots, left (slot, age of the blockhash, why): {left:?}");
        match case { 0 | 1 | 2 | 5 => assert!(left.is_none() && oldest <= 45), 3 => { let l = left.unwrap(); assert!(l.2 == "no fresh blockhash" && (70..90).contains(&l.0), "{l:?}"); } _ => { let l = left.unwrap(); assert_eq!(l.2, "the stream is behind the node"); } }
    }
    // the status line shows the true age of a dead one
    let mut w = World::new(set()); w.enter(); let n = w.now; let s = w.slot; w.bot.hash(0, hash(s), s, n); w.slots(100); for _ in 0..100 { w.slots(1); w.trade_norm(SOL / 1000); let n = w.now; w.bot.hash(0, hash(s), s, n); w.tick(); }
    let l = w.bot.lines(w.now)[0].clone(); println!("{l}"); assert!(l.contains("TOO OLD") && l.contains("200 slots old"));
}
/// FAULT 1, one step further: the first node keeps up (or even claims a slot far ahead of the chain), but its blockhashes are of blocks no leader
/// knows. The second round is signed with the other's
#[test]
fn f01_a_node_with_wrong_blockhashes() {
    for ahead in [2u64, 5_000] {
        let mut w = open(set());
        let feed = |w: &mut World| { let (n, s) = (w.now, w.slot); w.bot.hash(0, { let mut h = [0xee; 32]; h[0] = s as u8; h }, s + ahead, n); w.bot.hash(1, hash(s), s, n); };
        feed(&mut w); w.op_leaves(false); let his = w.slot; let mut out = None;
        for _ in 0..20 {
            w.slots(1); feed(&mut w); w.tick();
            for o in w.acts() { if o.raw.windows(8).any(|x| x == [0xee; 8]) { continue; } w.run(&o.raw); } // the leaders do not know it
            if out.is_none() && w.bot.pos[0].lp == 0 { out = Some(w.slot - his); }
        }
        println!("F01 one node's blockhashes are wrong, {ahead} slots ahead: out {out:?} slots after he left");
        assert!(out.is_some_and(|o| o <= 5)); assert_eq!(w.sim.tokens(&w.mine().coin), 0);
    }
}
/// a block with one of our transactions that the chain drops: it runs, the stream brings it, and then nothing of it is true any more
pub fn dropped(w: &mut World, raw: &[u8]) -> bool {
    let keys = arbx::tx::parse_wire(raw).unwrap().0.keys;
    let before: Vec<(Pk, Option<Account>)> = keys.iter().filter(|k| ![*gd::PUMPSWAP, *TOKEN_PROGRAM, *TOKEN_2022].contains(k)).map(|k| (*k, w.sim.get(k))).collect();
    let c = w.confirm.take();
    let ok = w.run(raw).err.is_none();
    w.confirm = c; w.hist.pop();
    for (k, a) in before { if w.sim.get(&k).is_some_and(|a| a.executable) { continue; } w.sim.set(&k, a.unwrap_or_default()); }
    ok
}
/// FAULT 4. Our exit was in a block the chain dropped: it goes out again after 3 seconds, long before the 40 slots, whatever else happens: failed
/// copies in between, the look at the wallet far away, the last sale in the dropped block too
#[test]
fn f04_the_exit_was_in_a_dropped_block() {
    for (what, copies_fail, sale_too) in [("only the exit", false, false), ("the other copies fail behind it", true, false), ("the exit and the sale of the rest", true, true)] {
        let mut w = open(set());
        w.op_leaves(false); let his = w.slot;
        w.slots(1);
        let v = w.acts(); let out = v.iter().find(|o| o.tag == "out").unwrap().clone();
        assert!(dropped(&mut w, &out.raw));
        assert_eq!(w.bot.pos[0].phase, Phase::Selling); assert_eq!(w.bot.pos[0].proofs.len(), 1);
        let (mut again, mut rest) = (None, 0);
        for i in 1..60u64 {
            w.slots(1); w.trade_norm(SOL / 1000);
            if copies_fail && i < 12 { let k = key(1); let m = w.mine(); let raw = w.sign(&k, &[build::transfer_ix(m.user, m.user, 100 * SOL)]); w.run(&raw); } // one of our own that fails, slot after slot
            w.tick();
            let v = w.acts();
            if v.is_empty() { continue; }
            if v.iter().any(|o| o.tag == "sell rest") { if sale_too && rest == 0 { rest += 1; let raw = v[0].raw.clone(); let _ = dropped(&mut w, &raw); } continue; }
            again.get_or_insert(w.slot - his);
            for o in v { w.run(&o.raw); }
            break;
        }
        println!("F04 {what}: sent again {again:?} slots after he left");
        assert!(again.is_some_and(|a| a <= 18), "3 seconds are 14 slots");
        assert_eq!(w.sim.tokens(&w.mine().lp), 0);
        finish(&mut w);
        assert_eq!((w.sim.tokens(&w.mine().coin), w.bot.trip.clone()), (0, None));
        assert!(gain(&w) > -0.02, "{}", gain(&w));
        let real = w.bot.pos[0].story.out_slot; assert!(real >= his + 14, "the record has the landing that counts, not the dropped one");
        for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    }
}
/// FAULT 4, the other side: the exit stands and only the word comes late, or never comes while the wallet on the chain says it. Nothing is lost, the
/// book is right to the lamport, and the money is not counted twice
#[test]
fn f04_the_proof_comes_late() {
    for (case, late) in [("in time", Some(4u64)), ("after 5 seconds", Some(24)), ("after 20 seconds", Some(93)), ("never, but the wallet is looked at", None)] {
        let mut w = open(set());
        w.confirm = late;
        w.op_leaves(false); w.slots(1); let w1 = w.wallet() as i64; let b1 = w.bot.pos[0].flow;
        let mut waves = 0;
        for o in w.acts() { w.run(&o.raw); }
        for i in 1..160u64 {
            w.slots(1); w.trade_norm(SOL / 1000); w.tick();
            for o in w.acts() { waves += 1; w.run(&o.raw); }
            if late.is_none() && i % 14 == 0 { let h = [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))]; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); }
        }
        let p = &w.bot.pos[0];
        println!("F04 the word comes {case}: {waves} more copies, phase {:?}, late {:?}, book {:+} wallet {:+}", p.phase, p.story.late(), w.bot.realized - b1, w.wallet() as i64 - w1);
        assert_eq!(p.phase, Phase::Done); if late.is_some() { assert_eq!(p.story.late(), Some(1)); }
        assert_eq!(w.sim.tokens(&w.mine().lp) + w.sim.tokens(&w.mine().coin), 0);
        assert!(w.bot.trip.is_none());
        settle(&mut w);
        assert_eq!(w.wallet() as i64 - 2_600_000_000, w.bot.realized, "the ledger is the wallet, to the lamport");
        assert_eq!(w.bot.pos[0].story.late(), Some(1), "from the wallet's own transactions if nothing else said it");
        if late.is_some() { assert_eq!(w.journal("deposit closed").len(), 1); }
    }
    assert_eq!(PROOF_NS, 3 * SOL);
}
/// the same transaction once more on the stream: from the second stream (nothing), from another block (that one counts)
#[test]
fn f04_the_exit_lands_in_another_block() {
    let mut w = open(set()); w.confirm = None;
    w.op_leaves(false); w.slots(1); let v = w.acts(); let out = v.iter().find(|o| o.tag == "out").unwrap().clone();
    let r = w.sim.run(&out.raw); let evs: Vec<E> = r.evs.iter().filter_map(|e| ev::event(e)).collect();
    let me = w.me; let msg = |slot: u64, now: u64| Msg { tx: Tx { slot, idx: 9, sig: out.sig, signer: me, bt: 1, t: now, evs: evs.clone() }, keys: vec![], ok: true, err: None, fee: r.fee };
    let (s, n) = (w.slot, w.now); w.bot.on_msg(msg(s, n), n);
    let at = w.bot.pos[0].proofs[0].at;
    w.slots(1); let n = w.now; w.bot.again(msg(s, n), n); assert_eq!(w.bot.pos[0].proofs[0].at, at, "the second stream's copy of the same block");
    // three seconds without the word: taken back and sent again; then the stream brings it from a later block
    for _ in 0..14 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); }
    assert_eq!((w.bot.pos[0].phase, w.bot.pos[0].undone.len()), (Phase::Leaving, 1));
    let (s2, n) = (w.slot, w.now); w.bot.again(msg(s2, n), n);
    assert_eq!((w.bot.pos[0].phase, w.bot.pos[0].proofs.len(), w.bot.pos[0].story.out_slot), (Phase::Selling, 1, s2));
    w.bot.acts.clear(); let n = w.now; w.bot.confirmed(&out.sig, s2, n);
    w.confirm = Some(1); finish(&mut w); assert_eq!(w.sim.tokens(&w.mine().coin), 0);
}
/// FAULT 4: our ENTRY was in a dropped block, and its second copy lands: one deposit, counted once
#[test]
fn f04_the_entry_was_in_a_dropped_block() {
    let mut w = World::new(set()); w.to_decision();
    let v = w.acts(); assert_eq!(v.len(), 2);
    assert!(dropped(&mut w, &v[0].raw)); assert_eq!(w.bot.pos[0].phase, Phase::Open);
    w.slots(2); assert!(w.run(&v[1].raw).err.is_none());
    assert_eq!(w.bot.pos[0].lp, w.sim.tokens(&w.mine().lp), "not twice");
    w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w.op_leaves(false); w.land(); finish(&mut w); settle(&mut w);
    assert_eq!(w.wallet() as i64 - 2_600_000_000, w.bot.realized);
}
/// FAULT 2. A fault in our own code (here: every tick panics) with a deposit open: the program does not end, nothing new goes in, and the simplest exit
/// brings the money out
#[test]
fn f02_a_panic_does_not_end_the_program() {
    let mut w = open(set());
    w.bot.boom = true;
    let hook = std::panic::take_hook(); std::panic::set_hook(Box::new(|_| {}));
    let mut n = 0;
    for _ in 0..60 {
        w.slots(3); let now = w.now;
        let whole = live::guarded(&mut w.bot, "the clock", |b| b.tick(now));
        assert!(!whole);
        live::guarded(&mut w.bot, "the last way out", |b| b.rescue(now));
        n += w.land().iter().filter(|x| x.1.is_none()).count();
    }
    std::panic::set_hook(hook);
    println!("F02 every tick panics: {n} of our transactions went through; stop {:?}", w.bot.stop);
    assert_eq!((w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin)), (0, 0));
    assert!(w.bot.stop.as_ref().unwrap().contains("a fault in the program"));
}
/// FAULT 5. The transfer back, run in the simulator: everything but the fee is at the owner's address and the wallet is empty. And what must not go
#[test]
fn f05_the_money_goes_back() {
    let mut w = open(set()); let me = w.me; let to = pkof(&key(77));
    let nodes = |w: &World| -> node::Nodes {
        let (m, c, lam) = (w.mine(), std::sync::Arc::new(std::sync::atomic::AtomicU64::new(w.slot)), w.wallet());
        let base = chain_node(w, &[m.lp, m.coin], &[]);
        node::Nodes::new(vec![arbx::rpc::Endpoint { name: "a".into(), url: front(base, c, lam), bearer: None }])
    };
    // a deposit is open: no
    let (_, no) = wait(desk::back_no(&nodes(&w), &me, &[], true)).unwrap(); println!("F05 {no:?}"); assert!(no.iter().any(|n| n.contains("a deposit is open")));
    // withdrawn, but the coins are not sold: no; and with --leave-coins yes
    w.op_leaves(false); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none());
    let known = [(w.side.pool, w.coin)];
    let (_, no) = wait(desk::back_no(&nodes(&w), &me, &known, false)).unwrap(); println!("F05 {no:?}"); assert!(no.iter().any(|n| n.contains("not sold yet")));
    let (_, no) = wait(desk::back_no(&nodes(&w), &me, &[], false)).unwrap(); println!("F05 {no:?}"); assert!(no.iter().any(|n| n.contains("--leave-coins")));
    let (_, no) = wait(desk::back_no(&nodes(&w), &me, &[], true)).unwrap(); assert!(no.is_empty(), "{no:?}");
    finish(&mut w); for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let (b, no) = wait(desk::back_no(&nodes(&w), &me, &[], false)).unwrap(); assert!(no.is_empty() && b == w.wallet(), "{no:?}");
    // the addresses that are refused
    let s = |k: &Pk| arbx::tx::b58(k);
    for bad in [s(&me), "abc".into(), s(&w.side.pool), s(&w.mine().coin), s(&[0; 32]), format!("{}x", s(&to))] { assert!(desk::back_to(&me, &bad).is_err(), "{bad}"); }
    assert_eq!(desk::back_to(&me, &format!(" {} ", s(&to))).unwrap(), to);
    let (out, raw) = desk::back_tx(&key(1), to, b, [9; 32]).unwrap();
    let r = w.sim.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs);
    println!("F05 {out} lamports sent, {} compute units; wallet {}, owner {}", r.cu, w.wallet(), w.sim.lam(&to));
    assert_eq!((w.wallet(), w.sim.lam(&to), out), (0, b - desk::BACK_FEE, b - desk::BACK_FEE));
    assert!(desk::back_tx(&key(1), to, desk::BACK_FEE, [9; 32]).is_err());
}
/// before the chain's answers: a slot that moves on with every question, the balance
fn front(base: String, slot: std::sync::Arc<std::sync::atomic::AtomicU64>, lam: u64) -> String {
    let inner = arbx::rpc::Rpc::new(base);
    serve(move |q| match q["method"].as_str().unwrap() {
        "getSlot" => json!(slot.fetch_add(3, std::sync::atomic::Ordering::Relaxed)),
        "getBalance" => json!({"context": {"slot": 1}, "value": lam}),
        m => wait(inner.call(m, q["params"].clone())).unwrap(),
    })
}
/// FAULT 14b. "No deposit is open" is only said when every node keeps up and says so
#[test]
fn f14_nobody_calls_the_wallet_empty_by_guess() {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    let w = open(set()); let m = w.mine(); let empty = World::new(set());
    let end = |n: &str, url: String| arbx::rpc::Endpoint { name: n.into(), url, bearer: None };
    let node = |w: &World, own: &[Pk], moves: bool| { let c = std::sync::Arc::new(AtomicU64::new(w.slot)); if moves { front(chain_node(w, own, &[]), c, 1) } else { let inner = arbx::rpc::Rpc::new(chain_node(w, own, &[])); serve(move |q| if q["method"] == "getSlot" { json!(c.load(Relaxed)) } else { wait(inner.call(q["method"].as_str().unwrap(), q["params"].clone())).unwrap() }) } };
    let ask = |v: Vec<arbx::rpc::Endpoint>| wait(live::word(&node::Nodes::new(v), &w.me, &[], true)).unwrap();
    let ours = [m.lp, m.coin];
    // both keep up and show nothing
    let x = ask(vec![end("a", node(&empty, &[], true)), end("b", node(&empty, &[], true))]); assert!(x.found.is_empty() && x.doubt.is_none(), "{:?}", x.doubt);
    // the first one hangs and shows nothing; the other one is newer and shows the deposit
    let x = ask(vec![end("a", node(&empty, &[], false)), end("b", node(&w, &ours, true))]); println!("F14 {:?}", x.doubt); assert_eq!(x.found.len(), 1); assert!(x.doubt.unwrap().contains("a stands still"));
    // one does not answer at all, the other shows nothing
    let x = ask(vec![end("a", "http://127.0.0.1:9".into()), end("b", node(&empty, &[], true))]); println!("F14 {:?}", x.doubt); assert!(x.found.is_empty() && x.doubt.unwrap().contains("does not answer"));
    // the only one hangs
    let x = ask(vec![end("a", node(&empty, &[], false))]); assert!(x.found.is_empty() && x.doubt.is_some());
}
/// found late, and the ledger knows it: its numbers are used, so the sum is right at once, and an operator who took a part out meanwhile is noticed
#[test]
fn f14_found_late_with_the_ledgers_numbers() {
    for part in [0u64, 20] {
        let mut w = open(set()); let saved = w.bot.state(); let me = w.wallet() as i64;
        let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), eyes::Core::new(eyes::Cfg { hindsight: false, a: 0.5, ..Default::default() }));
        b.bh = ([33; 32], w.now); b.last_msg = w.now; b.balance = Some(w.wallet()); b.programs = Some(vec![]);
        live::resume(&mut b, &saved); live::take_over(&mut b, vec![], &saved, w.now); w.bot = b;
        if part > 0 { let (o, s) = (pkof(&key(2)), w.side.clone()); let lp = w.sim.tokens(&ata(&o, &s.lp_mint, &TOKEN_2022)); w.by(2, vec![ix::withdraw(&s, o, lp / 100 * part, 0, 0)]); w.bot.acts.clear(); }
        w.slots(100); let (m, n) = (w.mine(), w.now);
        let found = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap();
        live::found_late(&mut w.bot, found, &saved, n);
        assert_eq!((w.bot.used, w.bot.unsettled.len(), w.bot.stop.is_some()), (1, 0, part > 0)); let p = &w.bot.pos[0]; assert!(!p.story.dark && p.flow == saved["open"][0]["flow"].as_i64().unwrap());
        assert_eq!(p.phase, if part > 0 { Phase::Leaving } else { Phase::Open });
        if part == 0 { w.op_leaves(false); } w.land(); finish(&mut w);
        let all = w.bot.realized; println!("F14 found late, {part} % gone meanwhile: {all} lamports booked, the wallet {:+}", w.wallet() as i64 - me);
        assert!(all < 0 && all > -10_000_000);
    }
}
/// FAULT 14, one step further: our own ledger names a deposit and the nodes do not show it: that is a doubt too, also when they agree
#[test]
fn f14_the_ledger_is_a_witness() {
    let w = open(set()); let (m, empty) = (w.mine(), World::new(set())); let k = live::known(&w.bot.state()); assert_eq!(k.len(), 1);
    let ask = |w: &World, own: &[Pk]| wait(live::recover(&arbx::rpc::Rpc::new(chain_node(w, own, &[])), &w.me, &k)).unwrap();
    assert!(!live::lost_sight(&k, &ask(&w, &[m.lp, m.coin])) && live::lost_sight(&k, &ask(&empty, &[])) && !live::lost_sight(&[], &[]));
}
/// FAULT 14, one step further: at the end the program may only believe a node that goes on
#[test]
fn f14_a_node_that_stands_still_is_no_proof() {
    let mut e = live::Empty::default();
    for _ in 0..50 { e.look(0, 1_000, true); e.look(1, 1_890, true); } assert!(e.at.is_none(), "two that stand still, at different slots");
    e.look(1, 1_895, true); assert!(e.at.is_none()); e.look(1, 1_900, true); assert!(e.at.is_some(), "one goes on");
    e.look(0, 1_901, false); assert!(e.at.is_none(), "the other one shows a deposit"); e.look(1, 1_905, true); assert!(e.at.is_none(), "from the beginning again");
}
/// FAULT 6. The eight wallets stand at byte 643 of PumpSwap's configuration (the account of the simulator is a copy of the real one; read again from
/// the public node on 24 December, slot 485,578,535: the same eight). Anything that is not this account gives nothing, and the built-in ones stay
#[test]
fn f06_the_wallets_are_read_from_the_configuration() {
    let w = World::new(set()); let a = w.sim.get(&arbx::gd::GLOBAL_CONFIG).unwrap(); let own = a.owner.to_bytes();
    assert_eq!((a.data.len(), facts::buybacks(&Some((own, a.data.clone())))), (949, Some(ix::buybacks())));
    let mut other = a.data.clone(); other[0] ^= 1;
    for no in [None, Some((own, a.data[..800].to_vec())), Some((pkof(&key(9)), a.data.clone())), Some((own, other)), Some((own, { let mut d = a.data.clone(); d[643..899].fill(0); d }))] { assert_eq!(facts::buybacks(&no), None); }
}
/// FAULT 12. A line in lpbot.env that is no NAME=value, a key in the wrong place of the config: the error never shows it
#[test]
fn f12_no_secret_in_an_error() {
    let d = dir("env"); let secret = "THIS-IS-THE-SECRET-9f3a";
    let toml = |env: &str| format!("env_file = \"{env}\"\n[[feed]]\nname = \"a\"\nkind = \"yellowstone-tx\"\nurl = \"http://127.0.0.1:1\"\n");
    for (i, (text, line)) in [(format!("A_KEY_12=ok\n{secret} x y\n"), 2), (format!("\n\nMY KEY = {secret}\n"), 3), (format!("KEY12=\"{secret}\n"), 1)].iter().enumerate() {
        let e = d.join(format!("e{i}.env")); std::fs::write(&e, text).unwrap(); let t = d.join(format!("t{i}.toml")); std::fs::write(&t, toml(e.to_str().unwrap())).unwrap();
        let r = format!("{:#}", watch::load(t.to_str().unwrap()).err().unwrap());
        println!("F12 {r}"); assert!(!r.contains("SECRET") && !format!("{:?}", watch::load(t.to_str().unwrap()).err().unwrap()).contains("SECRET"));
        assert!(r.contains(&format!("line {line}")), "{r}");
    }
    for bad in [format!("env_file = \"/x\"\n{secret}\n[[feed]]\n"), format!("{secret}=\n"), format!("{secret}=1\n"), format!("env_file = \"a\\\"{secret}\n"), format!("env_file = {secret}\n"), format!("[live]\n{secret} = 1\n{secret} = 2\n"), format!("kind = \"{secret}\"\n"), format!("[[feed]]\nname = \"a\"\nkind = \"{secret}\"\nurl = \"u\"\n")] {
        let t = d.join("bad.toml"); std::fs::write(&t, &bad).unwrap(); let r = format!("{:?}", watch::load(t.to_str().unwrap()).err().unwrap());
        println!("F12 {r}"); assert!(!r.contains("SECRET"), "{r}");
    }
    let f: watch::File = toml::from_str(&format!("[live]\nwallet = \"w\"\nwallet_keystore = \"k\"\nrpc_url = \"r\"\ndeposit_sol = \"{secret}\"\n")).unwrap();
    let r = format!("{:?}", watch::section(&f).err().unwrap()); println!("F12 {r}"); assert!(!r.contains("SECRET"));
}
/// FAULT 8, 9, 13 and a restart in one life: nothing the driver may do in any order makes the bot panic. 60 lives of random events
#[test]
fn any_order_of_events() {
    for seed in 0..60u64 {
        let mut w = World::new(set()); w.seed = seed * 7919 + 1; w.enter();
        let mut lost: Vec<bot::Out> = Vec::new();
        let mut gone = false;
        for _ in 0..250 {
            let n = 1 + w.rnd(6); w.slots(n);
            match w.rnd(14) {
                0 if !gone => { let b = w.high(); w.swap(SOL, b); }
                1 => { w.confirm = [None, Some(0), Some(2), Some(20)][w.rnd(4) as usize]; }
                2 if !gone => { gone = true; w.op_leaves(false); }
                3 => { let (s, t) = (w.slot, w.now); let h = [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))]; if w.bot.pos.iter().any(|p| p.phase != Phase::Done) { w.bot.reconcile(&h, s, t); } }
                4 => { let t = w.now; if let Some(o) = lost.pop() { let s = w.slot; w.bot.landed_hint(&o.sig, s, true, t); } }
                5 => { let t = w.now - 5 * SOL; w.bot.tick(t); }
                6 if w.rnd(6) == 0 => { let st = w.bot.state(); restart(&mut w, &st); }
                7 => { let t = w.now; w.bot.hash(1, hash(t), w.slot - 30, t); }
                _ => w.trade_norm(SOL / 1000),
            }
            w.tick();
            for o in w.acts() { match w.rnd(5) { 0 => lost.push(o), 1 => { dropped(&mut w, &o.raw); } _ => { w.run(&o.raw); } } }
        }
        // quiet waters again: everything is out, sold, and the wallet is right
        w.confirm = Some(1);
        if !gone { w.op_leaves(false); }
        for _ in 0..200 {
            w.slots(4); w.trade_norm(SOL / 1000); w.tick(); for o in w.acts() { w.run(&o.raw); }
            if w.slot % 20 < 4 { let (s, t) = (w.slot, w.now); let h = [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))]; let un = w.bot.reconcile(&h, s, t); if !un.is_empty() { let m = w.mine(); let f = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap(); live::take_over(&mut w.bot, f, &Value::Null, t); } }
            if w.bot.open_count() == 0 && w.sim.tokens(&w.mine().lp) == 0 { break; }
        }
        assert_eq!(w.sim.tokens(&w.mine().lp), 0, "seed {seed}: {:?} {:?}", w.bot.pos.iter().map(|p| (p.phase, p.lp, p.coins, p.tries)).collect::<Vec<_>>(), w.logs().iter().rev().take(5).collect::<Vec<_>>());
        assert_eq!(w.bot.open_count(), 0, "seed {seed}");
    }
}
