// REVIEW ONLY (branch lpbot2-review): event sequences that look for a way to lose money or to get stuck
use super::*;

fn b58(k: &Pk) -> String { arbx::tx::b58(k) }
fn acc(w: &World, k: &Pk) -> Value { use base64::Engine as _; w.sim.get(k).map_or(Value::Null, |a| json!({"lamports": a.lamports, "owner": b58(&a.owner.to_bytes()), "data": [base64::engine::general_purpose::STANDARD.encode(&a.data), "base64"], "executable": false, "rentEpoch": 0, "space": a.data.len()})) }
/// a node that shows the wallet's accounts `own` besides the usual ones
fn chain_node(w: &World, own: &[Pk], extra: &[Pk]) -> String {
    let mut all = std::collections::HashMap::new();
    let mut ks = facts::keys(&w.side.pool, &w.coin);
    ks.extend([w.side.pool, w.side.lp_mint, w.norm.lp_mint, w.coin, w.side.base_vault, w.side.quote_vault, w.norm.pool, w.norm.base_vault, w.norm.quote_vault, ata(&pkof(&key(2)), &w.side.lp_mint, &TOKEN_2022)]);
    ks.extend(extra);
    for k in ks { all.insert(b58(&k), acc(w, &k)); }
    let own: Vec<Value> = own.iter().filter(|k| w.sim.get(k).is_some()).map(|k| json!({"pubkey": b58(k), "account": acc(w, k)})).collect();
    let slot = w.slot;
    serve(move |q| { let ctx = |v: Value| json!({"context": {"slot": slot}, "value": v}); match q["method"].as_str().unwrap() {
        "getMultipleAccounts" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|k| all.get(k.as_str().unwrap()).cloned().unwrap_or(Value::Null)).collect())),
        "getTokenAccountsByOwner" => ctx(Value::Array(own.clone())),
        m => panic!("{m}") } })
}
fn restart(w: &mut World, saved: &Value) {
    let m = w.mine();
    let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), eyes::Core::new(eyes::Cfg { hindsight: false, a: 0.5, ..Default::default() }));
    b.bh = ([33; 32], w.now); b.last_msg = w.now; b.balance = Some(w.wallet()); b.programs = Some(vec![]);
    live::resume(&mut b, saved);
    let found = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(w, &[m.lp, m.coin], &[])), &w.me, &live::known(saved))).unwrap();
    live::take_over(&mut b, found, saved, w.now);
    w.bot = b;
}

/// pump.fun changes the buy-back wallets in PumpSwap's configuration (no new program: the deploy slot stays)
#[test]
fn r1_the_buyback_wallets_are_changed() {
    let c = *gd::GLOBAL_CONFIG;
    let change = |w: &mut World| { let mut a = w.sim.get(&c).unwrap(); for i in 0..8 { let k = pkof(&key(200 + i as u8)); a.data[643 + 32 * i..675 + 32 * i].copy_from_slice(&k); } w.sim.set(&c, a); };
    // before the entry: do the accounts say no?
    let mut w = World::new(set()); w.to_decision(); change(&mut w);
    println!("R1 judge after the change: {:?}", w.facts(&w.side.pool, &w.coin).no);
    let r = w.land(); println!("R1 entry copies: {:?}", r.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>());
    // with a deposit open
    let mut w = World::new(set()); w.enter(); change(&mut w);
    w.slots(3); let s = w.side.clone(); let _ = s;
    w.op_leaves(false);
    let r = w.land(); println!("R1 exit, first wave: {:?}", r.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>());
    let mut n = 0; for _ in 0..250 { w.slots(1); w.tick(); n += w.land().iter().filter(|x| x.1.is_none()).count(); }
    println!("R1 after 250 slots: phase {:?}, provider tokens {}, coins {} (worth {:.3} SOL), landed {n}, trip {:?}", w.bot.pos[0].phase, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin), w.bot.core.now_of(&w.norm.pool).unwrap().st().sell_out(w.sim.tokens(&w.mine().coin)).unwrap_or(0) as f64 / 1e9, w.bot.trip);
    println!("R1 last log {:?}", w.logs().last());
}

/// our exit is seen in a block that the chain drops afterwards (the stream is 'processed'): when does the bot send again? The driver looks at the
/// wallet every 20 s; `phase`: seconds from our exit to the next look
#[test]
fn r2_the_exit_was_in_a_dropped_block() {
    for (phase, dump) in [(1u64, false), (10, false), (19, false), (10, true)] {
        let mut w = World::new(set()); w.enter();
        w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        w.op_leaves(false);
        let copies = w.acts();
        // the block with our exit: run, told to the bot, taken back
        let out = copies.iter().find(|o| o.tag == "out").unwrap();
        let keys = arbx::tx::parse_wire(&out.raw).unwrap().0.keys;
        let before: Vec<(Pk, Option<Account>)> = keys.iter().filter(|k| ![*gd::PUMPSWAP, *TOKEN_PROGRAM, *TOKEN_2022].contains(k)).map(|k| (*k, w.sim.get(k))).collect();
        w.confirm = None; // LPBOT2: the node never confirms what stands in a dropped block
        assert!(w.run(&out.raw).err.is_none());
        w.confirm = Some(2);
        for (k, a) in before { if w.sim.get(&k).is_some_and(|a| a.executable) { continue; } w.sim.set(&k, a.unwrap_or_default()); }
        let (lp, t0, his) = (w.sim.tokens(&w.mine().lp), w.now, w.bot.pos[0].story.his_slot);
        assert!(lp > 0);
        let mut again = None;
        let phase_right = w.bot.pos[0].phase;
        let mut next_look = t0 + phase * SOL;
        for i in 1..6000u64 {
            w.slots(1);
            if dump && i == 63 { let nm = w.norm.clone(); w.by(2, vec![ix::sell_v2(&nm, pkof(&key(2)), ix::buyback(0), OPC, 1)]); for _ in 0..30 { w.arb(); } } else { w.trade_norm(SOL / 1000); }
            w.tick();
            if w.now >= next_look {
                next_look += 20 * SOL;
                let held = [(w.side.pool, w.sim.tokens(&w.mine().lp), 0u64)];
                let open = w.bot.pos.iter().any(|p| p.phase != Phase::Done);
                let h = if open { [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))] } else { held };
                let (s, n) = (w.slot, w.now);
                let un = w.bot.reconcile(&h, s, n);
                if !un.is_empty() { let m = w.mine(); let f = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[m.lp, m.coin], &[])), &w.me, &[])).unwrap(); live::take_over(&mut w.bot, f, &Value::Null, n); }
            }
            let v = w.acts();
            if v.iter().any(|o| matches!(o.tag, "out" | "withdraw")) && again.is_none() { again = Some((i, (w.now - t0) as f64 / 1e9)); }
            for o in v { w.run(&o.raw); }
            if again.is_some() && w.sim.tokens(&w.mine().lp) == 0 { break; }
        }
        let _ = his;
        for _ in 0..40 { w.slots(4); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
        println!("R2 coins in the book {:?}, failed sales so far {}; next look {phase:2} s after the exit, dump at slot 63: {dump}: phase right after {:?}; sent again after {again:?} (slots, s); recorded as late: {:?}; trip {:?}; wallet {:.4}", w.bot.pos.last().map(|p| (p.phase, p.lp, p.coins)), w.hist.iter().filter(|h| !h["meta"]["err"].is_null()).count(), phase_right, w.bot.pos.last().and_then(|p| p.story.late()), w.bot.trip, w.wallet() as f64 / 1e9);
    }
}

/// the machine's clock is set back while an exit is under way and its first copies are lost
#[test]
fn r3_the_clock_is_set_back() {
    let mut w = World::new(set()); w.enter();
    w.slots(3); w.swap(SOL, false); w.tick(); w.land();
    w.op_leaves(false); let first = w.acts().len();
    w.now -= 60 * SOL; let mut waves = 0; let mut at = None;
    for i in 1..400u64 { w.slots(1); w.tick(); if !w.acts().is_empty() { waves += 1; at.get_or_insert(i); } }
    println!("R3 first wave {first} copies lost, clock set back by 60 s: next wave after {at:?} slots; waves in 400 slots {waves}");
}

/// after a restart the wallet's history cannot be read: is the loss of a deposit that is gone counted?
#[test]
fn r4_the_loss_nobody_counts() {
    let mut w = World::new(set()); w.enter();
    w.slots(3); w.swap(SOL, false); w.tick(); w.land();
    let saved = w.bot.state(); // the ledger as it stood when the program was killed: open
    let b0 = w.wallet();
    w.op_leaves(true); let v = std::mem::take(&mut w.bot.acts); for _ in 0..30 { w.arb(); } w.bot.acts = v; w.land(); finish(&mut w);
    println!("R4 really: wallet {:+.4} SOL since the kill, {:+.4} in all", (w.wallet() as i64 - b0 as i64) as f64 / 1e9, gain(&w));
    w.slots(100);
    restart(&mut w, &saved);
    println!("R4 after the restart: open {}, unsettled {}, realized {:+.4}", w.bot.pos.len(), w.bot.unsettled.len(), gain(&w));
    let p = w.side.pool; w.bot.settled(p, None);
    println!("R4 the history cannot be read: realized {:+.4}, trip {:?}, unsettled {}, record {}", gain(&w), w.bot.trip, w.bot.unsettled.len(), w.bot.records[0]);
}

/// somebody sends us a few provider tokens of a coin's NORMAL pool: can the program still start with a deposit open?
#[test]
fn r5_a_gift_that_blocks_the_start() {
    let mut w = World::new(set()); w.enter();
    let gift = ata(&w.me, &w.norm.lp_mint, &TOKEN_2022);
    let (m, me) = (w.norm.lp_mint, w.me); w.sim.token(&gift, &m, &me, 20_000, None);
    let mine = w.mine(); let saved = w.bot.state();
    let r = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[mine.lp, mine.coin, gift], &[])), &w.me, &live::known(&saved)));
    println!("R5 recover: {:?}", r.err().map(|e| format!("{e:#}")));
    // and a gift of a stranger's side pool's tokens while it runs
    let p = pit(&w); add_coin(&mut w, 101, 8_421); let q = open_side(&mut w, 9, 900); let g2 = ata(&w.me, &w.side.lp_mint, &TOKEN_2022); let m2 = w.side.lp_mint; w.sim.token(&g2, &m2, &me, 20_000, None);
    w.slots(100); let h = vec![(p.side.pool, w.sim.tokens(&mine.lp), w.sim.tokens(&mine.coin)), (q.side.pool, 20_000, 0)];
    for _ in 0..2 { w.slots(95); let (s, n) = (w.slot, w.now); w.trade_norm(SOL / 1000); let un = w.bot.reconcile(&h, s, n); if !un.is_empty() { let mut f = wait(live::recover(&arbx::rpc::Rpc::new(chain_node(&w, &[g2], &[])), &w.me, &[])).unwrap(); f.retain(|x| un.contains(&x.side.pool)); live::take_over(&mut w.bot, f, &Value::Null, n); } }
    println!("R5 20,000 units (0.00002 SOL) of a stranger's side pool: stop {:?}, used {}", w.bot.stop, w.bot.used);
}

/// the operator takes his money out in two parts, the first a little under half
#[test]
fn r6_he_leaves_in_parts() {
    for part in [45u64, 49] {
        let mut w = World::new(set()); w.enter();
        w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        let o = pkof(&key(2)); let s = w.side.clone(); let lp = w.sim.tokens(&ata(&o, &s.lp_mint, &TOKEN_2022));
        w.by(2, vec![ix::withdraw(&s, o, lp / 100 * part, 0, 0)]);
        let after = w.acts().len();
        for _ in 0..20 { w.slots(3); w.trade_norm(SOL / 1000); w.tick(); w.land(); }
        println!("R6 he takes {part} %: exits sent {after}, phase 60 slots later {:?}, his_slot {}", w.bot.pos[0].phase, w.bot.pos[0].story.his_slot);
    }
}

/// PumpSwap is replaced while a deposit is open: does the bot leave?
#[test]
fn r7_a_new_program_with_a_deposit_open() {
    let mut w = World::new(set()); w.enter();
    w.bot.programs = Some(vec!["PumpSwap was replaced at slot 1".into()]);
    for _ in 0..200 { w.slots(3); w.trade_norm(SOL / 1000); w.tick(); w.land(); }
    println!("R7 600 slots after the new program: phase {:?}", w.bot.pos[0].phase);
}

/// the ledger is damaged with a deposit open
#[test]
fn r8_a_damaged_ledger() {
    let mut w = World::new(set()); w.enter();
    let (d, me) = (dir("damaged"), b58(&w.me));
    std::fs::write(d.join("ledger.json"), "").unwrap();
    for new in [false, true] { println!("R8 empty ledger, --new-test {new}: {}", live::folder(&d, &me, new, Path::new("/x")).err().map(|e| format!("{e:#}")).unwrap_or("starts".into())); }
    // the way out: a new folder
    let d2 = dir("damaged2"); let f = live::folder(&d2, &me, true, Path::new("/x")).unwrap();
    restart(&mut w, &f.saved);
    println!("R8 a new folder with --new-test: open {}, stop {:?}, used {}", w.bot.open_count(), w.bot.stop, w.bot.used);
    w.slots(1); w.trade_norm(SOL / 1000); w.tick(); w.land(); for _ in 0..40 { w.slots(4); w.trade_norm(SOL / 1000); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    println!("R8 left: provider tokens {}, coins {}", w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin));
}

/// the compute units of our four transactions over many coins (the addresses' bumps differ)
#[test]
fn r9_compute_units() {
    let mut max: std::collections::BTreeMap<&str, (u64, u64)> = Default::default();
    for seed in 0..40u8 {
        market::COIN.set(Some(10 + seed as u32)); // LPBOT2: a cell of this thread instead of the process's environment
        let mut w = World::new(set()); w.enter();
        w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        w.op_leaves(false);
        let v = w.acts();
        // each alone against the same state
        for tag in ["out", "withdraw"] { let o = v.iter().find(|o| o.tag == tag).unwrap(); let keys = arbx::tx::parse_wire(&o.raw).unwrap().0.keys; let b: Vec<_> = keys.iter().map(|k| (*k, w.sim.get(k))).collect(); let r = w.sim.run(&o.raw); assert!(r.err.is_none(), "{tag} {:?}", r.err); w.bytes.push((o.tag, 0, r.cu)); if tag == "out" { for (k, a) in b { if a.as_ref().is_some_and(|a| a.executable) { continue; } w.sim.set(&k, a.unwrap_or_default()); } } }
        let o = v.iter().find(|o| o.tag == "sell").unwrap(); let r = w.sim.run(&o.raw); if r.err.is_none() { w.bytes.push(("sell", 0, r.cu)); }
        for (t, _, cu) in &w.bytes { let e = max.entry(t).or_insert((u64::MAX, 0)); *e = (e.0.min(*cu), e.1.max(*cu)); }
    }
    market::COIN.set(None);
    println!("R9 least / most compute units over 40 coins: {max:?}; limits in 200000 out 170000 withdraw 90000 sell 110000");
}

/// the normal pool is a 'mayhem' pool: judged fine? and does our sale work there?
#[test]
fn r10_a_mayhem_normal_pool() {
    let mut w = World::new(set()); w.enter();
    let k = w.norm.pool; let mut a = w.sim.get(&k).unwrap(); a.data[243] = 1; w.sim.set(&k, a);
    println!("R10 judge: {:?}", w.facts(&w.side.pool, &w.coin).no);
    w.slots(3); w.op_leaves(false); let r = w.land(); println!("R10 exit: {:?}", r.iter().map(|x| (x.0, x.1.clone())).collect::<Vec<_>>());
}

/// what faked fees cost the operator: his own money goes round until the rule is content
#[test]
fn r11_the_price_of_faked_fees() {
    let mut w = World::new(set());
    let s0 = w.chain(); let l = |s: &St| ((s.base as f64) * (s.eff() as f64)).sqrt() / s.sup as f64;
    let mut vol = 0u64;
    while (l(&w.chain()) / l(&s0)).ln() < 0.0005 { w.slots(1); let b = w.high(); w.swap(12 * SOL, b); vol += 12; w.acts(); }
    println!("R11 pool of 1,031 SOL: {vol} SOL of his own trades reach 0.05 % of fees; the fee goes to himself but for PumpSwap's 0.05 % = {:.3} SOL", vol as f64 * 0.0005);
}
