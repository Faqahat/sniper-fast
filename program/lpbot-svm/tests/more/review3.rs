// THIRD REVIEW: attacks on what is new in build 3 (the wallet guard, the slower tries, whose coins, the exits that wait for their own word). They print,
// and assert only what must never happen; the verdict is in the report
use super::*;
use super::faults::{chain_node, restart};
use super::proofs::{dropped, open};
use super::second::{five, five_open, four_open, switch};

fn worth_of(w: &World, c: u64) -> f64 { w.bot.core.now_of(&w.norm.pool).map_or(0, |n| n.st().sell_out(c.max(1)).unwrap_or(0)) as f64 / 1e9 }
/// a transaction of ours that lands and that the stream never shows: only the nodes know it
fn unseen(w: &mut World, raw: &[u8]) -> bool { w.idx += 1; let b0 = w.wallet(); let r = w.sim.run(raw); let b1 = w.wallet(); let v = attacks_as_node(raw, &r, w.slot, b0, b1); w.hist.push(v); r.err.is_none() }
use super::as_node as attacks_as_node;
fn real_lanes(w: &mut World) { let t = |i: usize| vec![pkof(&key(50 + i as u8))]; w.bot.lanes = vec![Lane { name: "staked-rpc".into(), tips: vec![], tip: 0 }, Lane { name: "tpu-direct".into(), tips: vec![], tip: 0 }, Lane { name: "helius-swqos".into(), tips: t(2), tip: 200_000 }, Lane { name: "nozomi".into(), tips: t(3), tip: 1_000_000 }, Lane { name: "astralane".into(), tips: t(4), tip: 1_000_000 }]; w.bot.lim.exit_only = vec!["nozomi".into(), "astralane".into()]; }
/// every result that is due, read from the wallet's own transactions as the driver does it; `blind`: nobody can read them
fn read_all(w: &mut World, blind: bool) { let n = w.now; let mut v = w.bot.to_settle(n); v.extend(w.bot.unsettled.iter().cloned()); if v.is_empty() { return; } let rpc = arbx::rpc::Rpc::new(serve(history(w))); for x in v { let p: Pk = bs58::decode(&x.pool).into_vec().unwrap().try_into().unwrap(); let r = if blind { None } else { wait(node::settle(&rpc, w.me, &x, &Default::default())).map_err(|e| println!("   settle: {e:#}")).ok() }; w.bot.settled(p, r); } }
fn balance(w: &mut World) { let (b, s) = (w.wallet(), w.slot); w.bot.balance_at(b, s); }

/// the node's side of the driver: what landed and the stream did not show is asked for, every second slot
pub fn ask(w: &mut World) { let n = w.now; for g in w.bot.unseen(n) { let v = w.hist.iter().find(|t| t["transaction"]["signatures"][0] == bs58::encode(g).into_string().as_str()).cloned(); if let Some((m, _)) = v.and_then(|v| node::message(&v, &g)) { let s = m.tx.slot; if w.bot.landed_hint(&g, s, m.ok, n) { w.bot.on_node(m, n); } } } }

/// R1. THE WHOLE TEST: 20 deposits one after the other with everything that goes wrong now and then, the guard fed as the driver feeds it. Does it ever
/// stop the test although nothing is missing, and how far are book and wallet apart at the end?
#[test]
fn r1_twenty_deposits_and_the_guard() {
    for blind in [false, true] {
        let mut w = World::new(Set { wallet: 2_150_000_000, ..five() }); real_lanes(&mut w); let b0 = w.wallet() as i64; balance(&mut w); let mut worst = 0i64;
        for i in 0..20u16 {
            if i > 0 { add_coin(&mut w, 100 + i as u8, 8_421); open_side(&mut w, 10 + i, 1_031); }
            let p = pit(&w); assert!(decide(&mut w, &[p.clone()], &p), "deposit {}: {}", i + 1, no(&w)); w.slots(3); w.swap(SOL, false); w.tick(); w.land(); let k = w.bot.pos.len() - 1;
            match i % 6 {
                1 => { w.op_leaves(false); let _ = w.acts(); w.slots(2); w.tick(); } // the first wave is lost
                2 => { w.op_leaves(false); w.slots(1); let v = w.acts(); let o = v.iter().find(|o| o.tag == "out").unwrap().raw.clone(); w.confirm = None; dropped(&mut w, &o); w.confirm = Some(1); w.slots(16); w.tick(); }
                // dust of ours and of strangers: neither account can be closed, the rent stays there
                3 => { let m = w.mine(); let (c, l, me) = (w.coin, w.side.lp_mint, w.me); w.op_leaves(false); w.slots(1); w.land(); let (a, b) = (w.sim.tokens(&m.coin), w.sim.tokens(&m.lp)); w.sim.token(&m.coin, &c, &me, a + 7, None); w.sim.token(&m.lp, &l, &me, b + 7, None); }
                4 => { w.op_leaves(false); w.slots(1); let v = w.acts(); w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw); switch(&mut w, 16, true); for _ in 0..1_000 { w.slots(1); if w.slot % 5 == 0 { w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.run(&o.raw); } } switch(&mut w, 16, false); }
                5 => { w.op_leaves(false); w.slots(1); for o in w.acts() { unseen(&mut w, &o.raw); } for j in 0..200u64 { w.slots(1); w.trade_norm(SOL / 1000); if j % 2 == 0 { ask(&mut w); } w.tick(); for o in w.acts() { unseen(&mut w, &o.raw); } if j % 20 == 19 { let m = w.mine(); let h = [(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))]; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); } } }
                _ => w.op_leaves(false),
            }
            for j in 0..700u64 { w.slots(1); if j % 5 == 0 { w.trade_norm(SOL / 1000); } w.tick(); w.land(); if j % 23 == 0 { balance(&mut w); } if j % 93 == 92 { let m = w.mine(); let h = if w.bot.pos[k].phase == Phase::Done { vec![] } else { vec![(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))] }; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); } read_all(&mut w, blind); }
            let gap = w.wallet() as i64 - b0 - w.bot.realized; if gap.abs() > worst.abs() { worst = gap; }
            if w.bot.trip.is_some() || w.bot.open_count() > 0 || i == 19 { println!("R1 {} after deposit {}: open {}, the wallet {:+.4}, the book {:+.4}, the widest gap so far {:+.4}, compared {}, trip {:?}", if blind { "nobody can read the history" } else { "the history is read" }, i + 1, w.bot.open_count(), (w.wallet() as i64 - b0) as f64 / 1e9, w.bot.realized as f64 / 1e9, worst as f64 / 1e9, w.bot.compared(), w.bot.trip); }
            if w.bot.trip.is_some() { break; }
        }
    }
}
/// R2. ANY ORDER OF EVENTS with the guard on: lost and dropped copies, landings the stream never shows, late words, restarts, looks at the wallet, a node that
/// says "landed". At the end the results are read. The guard may only stop the test when money is really missing
#[test]
fn r2_random_lives_with_the_guard() {
    let (mut lives, mut wrong, mut less, mut dear, mut slowest) = (0, 0, 0, 0i64, 0u64); let mut unsold: Vec<(u64, f64)> = Vec::new();
    for seed in 0..std::env::var("SEEDS").map_or(150, |s| s.parse::<u64>().unwrap()) {
        if std::env::var("ONLY").is_ok_and(|o| o != seed.to_string()) { continue; }
        let mut w = World::new(set()); w.seed = seed * 15_485_863 + 11; let w0 = w.wallet() as i64; balance(&mut w); w.enter(); let mut gone = None; let mut lost: Vec<bot::Out> = Vec::new(); let mut hidden: Vec<[u8; 64]> = Vec::new(); let mut in_down = false;
        let looks = |w: &mut World| { let m = w.mine(); let h: Vec<_> = if w.bot.pos.iter().any(|p| p.phase != Phase::Done) || w.sim.tokens(&m.lp) > 0 { vec![(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))] } else { vec![] }; let (s, n) = (w.slot, w.now); let un = w.bot.reconcile(&h, s, n); if !un.is_empty() { let f = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap(); live::found_late(&mut w.bot, f, &Value::Null, n); } };
        let tr = std::env::var("ONLY").is_ok(); let mut told = 0usize;
        for _ in 0..200 {
            let n = 1 + w.rnd(6); w.slots(n);
            let (before, conf) = (w.bot.log.len(), w.confirm); let _ = before; if tr { for l in w.bot.log.iter().skip(told) { if !["accounts read"].contains(&l["ev"].as_str().unwrap_or("")) { println!("   {}", l.to_string().chars().take(330).collect::<String>()); } } told = w.bot.log.len(); println!("@{} word {conf:?} words {:?} | bot {:?} | chain lp {} coins {}", w.slot, w.words.len(), w.bot.pos.iter().map(|p| (p.phase, p.lp, p.coins, p.proofs.len(), p.undone.len())).collect::<Vec<_>>(), w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin)); }
            match w.rnd(16) {
                0 if gone.is_none() => { let b = w.high(); w.swap(SOL, b); }
                1 => { w.confirm = [Some(60), Some(0), Some(2), Some(20), None][w.rnd(5) as usize]; }
                2 if gone.is_none() => { gone = Some(w.slot); w.op_leaves(false); }
                3 => looks(&mut w),
                4 => { let t = w.now; if let Some(o) = lost.pop() { let s = w.slot; w.bot.landed_hint(&o.sig, s, true, t); } }
                5 => { let t = w.now; if let Some(g) = hidden.pop() { let v = w.hist.iter().find(|t| t["transaction"]["signatures"][0] == bs58::encode(g).into_string().as_str()).cloned(); if let Some((m, _)) = v.and_then(|v| node::message(&v, &g)) { let s = m.tx.slot; if m.ok { w.bot.landed_hint(&g, s, true, t); w.bot.on_node(m, t); } } } }
                6 | 7 if w.rnd(6) == 0 => { let st = w.bot.state(); if tr { println!("   RESTART"); } restart(&mut w, &st); in_down = true; told = 0; }
                8 | 9 => balance(&mut w),
                _ => w.trade_norm(SOL / 1000),
            }
            if w.rnd(3) == 0 && std::env::var("ASK").map_or(true, |a| a != "0") { ask(&mut w); }
            w.tick();
            for o in w.acts() { let k = w.rnd(8); let tag = o.tag; let r = match k { 0 => { lost.push(o); None }, 1 => Some(dropped(&mut w, &o.raw)), 2 => { let r = unseen(&mut w, &o.raw); if r { hidden.push(o.sig); } Some(r) } _ => Some(w.run(&o.raw).err.is_none()) }; if tr { println!("     @{} {tag} {} {r:?}", w.slot, ["lost", "DROPPED", "UNSEEN", "real"][(k as usize).min(3)]); } }
        }
        w.confirm = Some(1); if gone.is_none() { gone = Some(w.slot); w.op_leaves(false); } let t = w.slot;
        for _ in 0..260 { w.slots(4); w.trade_norm(SOL / 1000); if std::env::var("ASK").map_or(true, |a| a != "0") { ask(&mut w); } w.tick(); for o in w.acts() { w.run(&o.raw); } if w.slot % 20 < 4 { looks(&mut w); } let m = w.mine(); if w.bot.open_count() == 0 && w.sim.tokens(&m.lp) == 0 && worth_of(&w, w.sim.tokens(&m.coin)) < 0.001 { break; } }
        slowest = slowest.max(w.slot - t); let m = w.mine(); assert_eq!(w.sim.tokens(&m.lp), 0, "seed {seed}"); let left = worth_of(&w, w.sim.tokens(&m.coin)); if left >= 0.001 { unsold.push((seed, (left * 1e4).round() / 1e4)); continue; }
        for _ in 0..60 { w.slots(23); w.trade_norm(SOL / 1000); w.tick(); w.land(); read_all(&mut w, false); balance(&mut w); looks(&mut w); }
        lives += 1; let real = w.wallet() as i64 - w0; let d = w.bot.realized - real; dear = dear.max(d.abs());
        let word = w.bot.trip.clone().unwrap_or_default(); if word.contains("LESS") { less += 1; }
        if word.contains("LESS") || d.abs() > 3_000_000 { wrong += 1; if wrong <= 6 { println!("R2 seed {seed} (restarted {in_down}): the wallet {:+.4}, the book {:+.4}, compared {}, used {}, trip {word:?}", real as f64 / 1e9, w.bot.realized as f64 / 1e9, w.bot.compared(), w.bot.used); } }
        if std::env::var("ONLY").is_ok() { for l in &w.bot.log { println!("   {}", l.to_string().chars().take(300).collect::<String>()); } }
    }
    println!("R2 coins LEFT UNSOLD in {} more lives (seed, SOL): {unsold:?}", unsold.len()); println!("R2 {lives} lives: the money came out, at most {slowest} slots after things worked again; the guard stopped {less} of them for missing SOL; book and wallet differ by up to {:.4} SOL; more than 0.003 in {wrong}", dear as f64 / 1e9);
}
/// R3. HOW LONG AFTER THE SWITCH ARE WE OUT? Withdrawals are off for a time, then on. What tells us: `stranger`: somebody withdraws 5 slots later; `node`:
/// the switches are read every 20 seconds, as the driver does; `none`: nothing (no node, or a refusal that no switch shows). One deposit and four
#[test]
fn r3_how_long_after_it_works_again() {
    for four in [false, true] { for mins in [1u64, 2, 4, 9, 12, 45, 65, 180] { let mut row = Vec::new(); for how in ["stranger", "node", "none"] {
        let (mut w, all) = if four { four_open() } else { let w = five_open(); let p = pit(&w); (w, vec![p]) };
        for p in &all { pick(&mut w, p); w.op_leaves(false); } switch(&mut w, 4, true); let t0 = w.slot; let w0 = w.wallet();
        let step = |w: &mut World| { w.slots(1); if w.slot % 5 == 0 { pick(w, &all[0]); w.trade_norm(SOL / 1000); } if w.slot % 23 == 0 { let b = w.wallet(); w.bot.balance = Some(b); } if how == "node" && w.slot % 93 == 0 { let c = w.sim.get(&gd::GLOBAL_CONFIG).unwrap(); let v = facts::switches(&Some((c.owner.to_bytes(), c.data[..57].to_vec()))).into_iter().collect(); w.bot.set_programs(v); } w.tick(); for o in w.acts() { w.run(&o.raw); } };
        while w.slot < t0 + mins * 60 * 1_000 / 216 { step(&mut w); }
        let cost = w0 - w.wallet(); switch(&mut w, 4, false); let t = w.slot; let mut first = None;
        while w.bot.open_count() > 0 && w.slot < t + 12_000 { if how == "stranger" && w.slot == t + 5 { pick(&mut w, &all[0]); let (k, s) = (pkof(&key(3)), w.side.clone()); let x = w.chain().sup / 1000; w.by(3, vec![build::create_ata_idempotent_ix(k, k, s.lp_mint, *TOKEN_2022), ix::deposit(&s, k, x, 1_000 * SOL, OPC), ix::withdraw(&s, k, x, 0, 0)]); } step(&mut w); if first.is_none() && w.bot.pos.iter().any(|p| p.lp == 0) { first = Some(w.slot - t); } }
        let out = w.bot.pos.iter().map(|p| p.story.out_slot.saturating_sub(t)).max().unwrap(); row.push(format!("{how}: {} .. {out}", first.unwrap_or(99_999))); if how == "none" { row.push(format!("fees until then {:.4}", cost as f64 / 1e9)); }
        assert!(all.iter().all(|p| { pick(&mut w, p); w.sim.tokens(&w.mine().lp) == 0 }));
    } println!("R3 {} deposit(s), off for {mins:3} min: slots until the first and the last are out: {}", if four { 4 } else { 1 }, row.join(" | ")); } }
}
/// R4. The wallet has no SOL left for the rent of a withdrawal (0.0042 for a moment): every try is refused for that reason alone. Somebody (the owner, who reads
/// the terminal) sends SOL. How long until we are out? Build 2: the next try, 0.8 seconds
#[test]
fn r4_the_wallet_is_filled_up() {
    for four in [false, true] { for after in [200u64, 2_000, 6_000] {
        let (mut w, all) = if four { four_open() } else { let w = five_open(); let p = pit(&w); (w, vec![p]) };
        let me = w.me; let mut a = w.sim.get(&me).unwrap(); a.lamports = 600_000; w.sim.set(&me, a);
        for p in &all { pick(&mut w, p); w.op_leaves(false); } let t0 = w.slot;
        let step = |w: &mut World| { w.slots(1); if w.slot % 5 == 0 { pick(w, &all[0]); w.trade_norm(SOL / 1000); } if w.slot % 23 == 0 { let b = w.wallet(); w.bot.balance = Some(b); } w.tick(); let mut e = Vec::new(); for o in w.acts() { let r = w.run(&o.raw); if o.tag == "withdraw" { e.push(r.err); } } e };
        let mut last = None; while w.slot < t0 + after { if let Some(e) = step(&mut w).into_iter().flatten().last() { last = Some(e); } } let stuck: Vec<u32> = w.bot.pos.iter().map(|p| p.refused).collect(); let open = w.bot.open_count();
        let mut a = w.sim.get(&me).unwrap(); a.lamports += 100_000_000; w.sim.set(&me, a); let t = w.slot; while w.bot.open_count() > 0 && w.slot < t + 20_000 { step(&mut w); }
        println!("R4 {} deposit(s), the wallet nearly empty for {after} slots ({open} still in, refused {stuck:?}, {}): 0.1 SOL come in, all out {} slots = {:.0} s later", all.len(), last.unwrap_or_default(), w.slot - t, (w.slot - t) as f64 * 0.216);
    } }
}
/// R5. KILLED AT EVERY SLOT of an exit that goes wrong in every way (the withdrawal alone lands, the sale stands in a dropped block, the rest is sold), and
/// started again from the ledger of that moment. Everything must be out and sold, counted once, and the book not better than the wallet
#[test]
fn r5_killed_at_every_step() {
    for case in 0..4u8 { let (mut worst, mut n, mut slow) = (0i64, 0, 0); for at in 0..26u64 {
        let mut w = open(set()); let (w0, f0) = (w.wallet() as i64, w.bot.pos[0].flow); w.confirm = Some([3u64, 8, 3, 20][case as usize]); w.op_leaves(false); let his = w.slot; let mut k = 0; let mut down = false;
        for i in 0..240u64 {
            for o in w.acts() { let sale = o.tag.starts_with("sell"); match (case, k) {
                (0, 0) => if o.tag == "withdraw" { if w.run(&o.raw).err.is_none() { k = 1; } }, (0, 1) => if sale { let c = w.confirm.take(); if dropped(&mut w, &o.raw) { k = 2; } w.confirm = c; },
                (1, 0) => if o.tag == "out" { let c = w.confirm.take(); if dropped(&mut w, &o.raw) { k = 1; } w.confirm = c; },
                (2, 0) => if o.tag == "withdraw" { if unseen(&mut w, &o.raw) { k = 1; } }, (2, 1) => if sale { if unseen(&mut w, &o.raw) { k = 2; } },
                _ => { w.run(&o.raw); } } }
            if i == at && !down { down = true; let st = w.bot.state(); w.slots(12); restart(&mut w, &st); w.confirm = Some(2); }
            w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); if i % 14 == 13 { let m = w.mine(); let h = [(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))]; let (s, t) = (w.slot, w.now); if w.bot.open_count() > 0 { w.bot.reconcile(&h, s, t); } }
            if w.bot.open_count() == 0 && down { slow = slow.max(w.slot - his); break; }
        }
        let m = w.mine(); let c = worth_of(&w, w.sim.tokens(&m.coin)); assert!(w.bot.open_count() == 0 && w.sim.tokens(&m.lp) == 0 && c < 0.001, "case {case}, killed at {at}: open {}, provider tokens {}, coins worth {c}", w.bot.open_count(), w.sim.tokens(&m.lp));
        for _ in 0..4 { w.slots(110); w.tick(); w.land(); } let uns = w.bot.unsettled.clone(); read_all(&mut w, true); for x in uns { let p: Pk = bs58::decode(&x.pool).into_vec().unwrap().try_into().unwrap(); w.bot.settled(p, None); }
        let real = w.wallet() as i64 - w0 + f0; let d = w.bot.realized - real; worst = worst.max(d); n += 1; assert_eq!(w.bot.used, 1, "case {case} at {at}"); assert!(d < 3_000_000, "case {case}, killed at {at}: the book {}, the wallet {real}, trip {:?}", w.bot.realized, w.bot.trip);
    } println!("R5 case {case}: {n} kills, always out and sold, at most {slow} slots after he left; without any history the book is at most {:+.4} better than the wallet", worst as f64 / 1e9); }
}
/// R6. Both nodes' histories know nothing of a deposit that is in (they lag). The guard sees 0.5 missing and stops the test while the deposit is in the pool:
/// is it found, left and sold all the same, and what does the book say?
#[test]
fn r6_the_guard_stops_with_a_deposit_nobody_knows() {
    for found in [true, false] {
        let mut w = World::new(set()); let w0 = w.wallet() as i64; balance(&mut w); w.to_decision(); let v = w.acts(); assert!(unseen(&mut w, &v[0].raw)); let hist = std::mem::take(&mut w.hist);
        for i in 1..460u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); for o in w.acts() { w.sim.run(&o.raw); } if i % 23 == 0 { balance(&mut w); } read_all(&mut w, false); }
        println!("R6 the nodes know nothing: {:?}, used {}, booked {:+.4}, trip {:?}; in the pool: {}", w.bot.pos[0].phase, w.bot.used, w.bot.realized as f64 / 1e9, w.bot.trip, w.sim.tokens(&w.mine().lp) > 0);
        w.hist = hist; if !found { continue; }
        for i in 0..900u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } w.tick(); w.land(); if i % 23 == 0 { balance(&mut w); } if i % 14 == 0 { let m = w.mine(); let h: Vec<_> = if w.sim.tokens(&m.lp) > 0 { vec![(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))] } else { vec![] }; let (s, n) = (w.slot, w.now); let un = w.bot.reconcile(&h, s, n); if !un.is_empty() { let f = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap(); live::found_late(&mut w.bot, f, &Value::Null, n); println!("R6 the look at the wallet finds it {i} slots later"); } } read_all(&mut w, false); }
        let m = w.mine(); println!("R6 at the end: open {}, provider tokens {}, coins {}, used {}, the wallet {:+.4}, the book {:+.4}, trip {:?}", w.bot.open_count(), w.sim.tokens(&m.lp), w.sim.tokens(&m.coin), w.bot.used, (w.wallet() as i64 - w0) as f64 / 1e9, w.bot.realized as f64 / 1e9, w.bot.trip);
        assert_eq!((w.sim.tokens(&m.lp), w.bot.open_count()), (0, 0));
    }
}
/// R7. WHOSE COINS? What `sell-coins`, `check` and `send-back` make of nodes whose history has holes: the coin half is in the wallet, nothing else
#[test]
fn r7_whose_coins_when_the_history_has_holes() {
    let mut w = open(set()); w.op_leaves(false); w.slots(1); let v = w.acts(); assert!(w.run(&v.iter().find(|o| o.tag == "withdraw").unwrap().raw).err.is_none());
    let m = w.mine(); let c = w.sim.tokens(&m.coin); let all = w.hist.clone(); let ok: Vec<Value> = all.iter().filter(|t| t["meta"]["err"].is_null()).cloned().collect(); println!("R7 {} of our transactions went through; the coins are worth {:.4} SOL", ok.len(), worth_of(&w, c));
    for (what, h) in [("everything", ok.clone()), ("not the withdrawal (it lags)", ok[..ok.len() - 1].to_vec()), ("not the entry (it has forgotten)", ok[1..].to_vec()), ("nothing", vec![])] {
        w.hist = h; let r = wait(desk::rests(&arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap(); println!("R7 a node that knows {what}: {:?} | {:?}", r[0].ours.as_ref().map(|o| (o.coins, o.was)).map_err(|e| e.to_string()), desk::rest_words(&r[0]));
    }
    // the same coin a second time, in another pool of his, with a stranger's gift in between, and sold in part
    w.hist = all; let _ = w.acts();
}
/// R8. What does a wrong or a clever price do to the offer: under which price is the owner not warned?
#[test]
fn r8_the_offer() {
    for (out, was, spot) in [(250u64, 250u64, 252.0f64), (213, 250, 214.0), (212, 250, 213.0), (250, 0, 252.0), (150, 0, 151.0), (100, 100, 110.0), (0, 250, 0.0), (240, 250, f64::NAN)] { let (l, b) = desk::offer(out, was, spot); println!("R8 pays {out}, was {was}, at the price of now {spot}: at least {l}, {b:?}"); }
}
/// R9. FALSE ALARMS AND THE GUARD'S STOP with other deposits open: money goes missing while two deposits are open, then one closes. The guard waits for the last
/// one; does anything new go in meanwhile, and is everything out when it stops?
#[test]
fn r9_money_goes_while_deposits_are_open() {
    let (mut w, all) = four_open(); w.bot.balance0 = Some(2_150_000_000); let me = w.me; let mut a = w.sim.get(&me).unwrap(); a.lamports -= 60_000_000; w.sim.set(&me, a);
    let mut seen = None; for (i, p) in all.iter().enumerate() { pick(&mut w, p); w.op_leaves(false); w.land(); for j in 0..300u64 { w.slots(1); if j % 5 == 0 { w.trade_norm(SOL / 1000); } w.tick(); w.land(); if j % 23 == 0 { balance(&mut w); } read_all(&mut w, false); if w.bot.trip.is_some() && seen.is_none() { seen = Some((i, w.bot.open_count(), w.bot.trip.clone().unwrap())); } } }
    println!("R9 0.06 SOL are taken out with four open: the guard speaks {seen:?}; open now {}", w.bot.open_count()); assert!(seen.is_some_and(|s| s.1 == 0));
}

/// R10. THE COPY THAT LANDS IS NOT THE ONE WE SAW. The stream shows `out` (withdrawal and sale in one) in a block that is dropped; on the chain the bare
/// `withdraw` lands and the stream never shows it; then the small rest is sold and proven. Does anybody notice the other 0.24 SOL of coins?
/// `lag`: slots until the nodes tell of what the stream did not show (999: never); `word`: slots until the proofs come
#[test]
fn r10_another_copy_landed() {
    for how in ["shown after the dropped one", "never shown"] { for word in [1u64, 3, 20] { for lag in [2u64, 5, 14, 40, 999] { if how != "never shown" && lag != 5 { continue; }
        let mut w = World::new(set()); w.enter(); w.slots(30); w.confirm = Some(word); w.op_leaves(false); let t0 = w.slot;
        let v = w.acts(); let o = v.iter().find(|o| o.tag == "out").unwrap().raw.clone(); let x = v.iter().find(|o| o.tag == "withdraw").unwrap().raw.clone();
        match how {
            "never shown" => { assert!(dropped(&mut w, &o)); assert!(unseen(&mut w, &x)); }
            _ => { assert!(dropped(&mut w, &o)); assert!(w.run(&x).err.is_none()); } } let mut done = None;
        for i in 1..900u64 { w.slots(1); if i % 3 == 0 { w.trade_norm(SOL / 1000); } if i >= lag && i % 2 == 0 { ask(&mut w); } w.tick(); w.land();
            let every = if w.bot.pos.iter().any(|p| !p.proofs.is_empty() || !p.undone.is_empty() && p.phase != Phase::Done) { 14 } else { 93 };
            if i % every == 0 { let m = w.mine(); let h: Vec<_> = if w.bot.open_count() > 0 || w.sim.tokens(&m.lp) > 0 { vec![(w.side.pool, w.sim.tokens(&m.lp), w.sim.tokens(&m.coin))] } else { vec![] }; let (s, n) = (w.slot, w.now); w.bot.reconcile(&h, s, n); }
            if w.bot.open_count() == 0 && done.is_none() { done = Some(w.slot - t0); } }
        let left = worth_of(&w, w.sim.tokens(&w.mine().coin)); read_all(&mut w, false);
        println!("R10 {how}: proofs after {word:2} slots, the nodes tell of the unseen copy after {lag:3}: over {done:?} slots after he left, coins still in the wallet worth {left:.4} SOL, booked {:+.4}, trip {:?}", w.bot.realized as f64 / 1e9, w.bot.trip);
    } } }
}
