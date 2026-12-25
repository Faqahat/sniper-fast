// LPBOT2: the limits of the small test (0.5 SOL a deposit, 2 SOL in all, 4 at once, 20 deposits, -0.6 SOL, 40 slots, 5 %), older coins, the
// stream that dies, the record, and every way to lose the whole deposit that a test can cover. All against the real PumpSwap program
use super::*;
use crate::bot::Facts;
use crate::live::Live;
use crate::record::Story;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const HALF: u64 = SOL / 2;
fn small() -> Lim { Lim { a: HALF, total: 2 * SOL, max_open: 4, max_deposits: 20, loss_cap: 600_000_000, keep: 80_000_000, max_exit_slots: 40, max_drop: 0.05, ..Lim::default() } }
fn set() -> Set { Set { lim: small(), lanes: 2, wallet: 2_600_000_000, ..Set::default() } }
fn dir(name: &str) -> PathBuf { let d = PathBuf::from(std::env::var("LPBOT_DIR").unwrap_or_else(|_| "/home/it/sniper-data/lpbot2-build/tests".into())).join(format!("{name}_{}", std::env::var("PROGRAM_DIR").map_or("old", |_| "new"))); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
fn pct(w: &World, a: u64) -> f64 { 100.0 * w.bot.realized as f64 / a as f64 }

// ---------------------------------------------------------------------------------------------------------------------- the mock node
/// one of our transactions as a node's getTransaction (encoding json) tells it
pub fn as_node(raw: &[u8], r: &Res, slot: u64, before: u64, after: u64) -> Value {
    let (t, _) = arbx::tx::parse_wire(raw).unwrap();
    let mut keys: Vec<String> = t.keys.iter().map(arbx::tx::b58).collect();
    let me = arbx::tx::b58(&gd::PUMPSWAP);
    let pi = keys.iter().position(|k| *k == me).unwrap_or_else(|| { keys.push(me); keys.len() - 1 });
    let ins: Vec<Value> = r.evs.iter().map(|e| { let mut d = gd::EV_CPI.to_vec(); d.extend(e); json!({"programIdIndex": pi, "accounts": [], "data": bs58::encode(d).into_string()}) }).collect();
    json!({"slot": slot, "blockTime": 1_797_000_000u64, "transaction": {"signatures": [bs58::encode(&raw[1..65]).into_string()], "message": {"accountKeys": keys}},
        "meta": {"err": r.err, "fee": r.fee, "innerInstructions": [{"index": 0, "instructions": ins}], "loadedAddresses": {"writable": [], "readonly": []}, "preBalances": [before], "postBalances": [after]}})
}
/// a node on 127.0.0.1 with the answers of `f`
fn serve(f: impl Fn(&Value) -> Value + Send + Sync + 'static) -> String {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let f = std::sync::Arc::new(f);
    std::thread::spawn(move || for s in l.incoming() {
        let Ok(mut s) = s else { return };
        let f = f.clone();
        std::thread::spawn(move || {
            let (mut buf, mut x) = (Vec::new(), [0u8; 65_536]);
            let body = loop {
                let n = s.read(&mut x).unwrap_or(0); if n == 0 { return; } buf.extend(&x[..n]);
                let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
                let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
                if buf.len() >= h + 4 + len { break buf[h + 4..h + 4 + len].to_vec(); }
            };
            let q: Value = serde_json::from_slice(&body).unwrap();
            let r = json!({"jsonrpc": "2.0", "id": q["id"], "result": f(&q)}).to_string();
            let _ = write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{r}", r.len());
        });
    });
    url
}
/// the wallet's history as a node has it
fn history(w: &World) -> impl Fn(&Value) -> Value + Send + Sync + 'static {
    let h = w.hist.clone();
    move |q| match q["method"].as_str().unwrap() {
        "getSignaturesForAddress" => Value::Array(h.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0])).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect()),
        "getTransaction" => h.iter().find(|t| t["transaction"]["signatures"][0] == q["params"][0]).cloned().unwrap_or(Value::Null),
        "getSignatureStatuses" => json!({"context": {"slot": 1}, "value": q["params"][0].as_array().unwrap().iter().map(|s| h.iter().find(|t| t["transaction"]["signatures"][0] == *s).map_or(Value::Null, |t| json!({"slot": t["slot"], "err": t["meta"]["err"], "confirmationStatus": "confirmed"}))).collect::<Vec<_>>()}),
        m => panic!("the node is asked for {m}"),
    }
}
fn wait<T>(f: impl std::future::Future<Output = T>) -> T { tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f) }
/// the wallet's own numbers of every finished deposit, as the driver reads them
fn settle(w: &mut World) {
    for _ in 0..3 { w.slots(110); w.tick(); w.land(); }
    let n = w.now;
    let v = w.bot.to_settle(n);
    if v.is_empty() { return; }
    let rpc = arbx::rpc::Rpc::new(serve(history(w)));
    for x in v { let r = wait(node::settle(&rpc, w.me, &x, &Default::default())); let r = r.unwrap_or_else(|e| panic!("{e:#}")); w.bot.settled(r.pool, Some(r)); }
}

// ---------------------------------------------------------------------------------------------------------------------- more pools
#[derive(Clone)]
struct Pit { coin: Pk, side: ix::Pool, norm: ix::Pool }
fn pit(w: &World) -> Pit { Pit { coin: w.coin, side: w.side.clone(), norm: w.norm.clone() } }
fn pick(w: &mut World, p: &Pit) { w.coin = p.coin; w.side = p.side.clone(); w.norm = p.norm.clone(); }
fn born(index: u16, creator: Pk, base: Pk, quote: Pk, b: u64, q: u64, pool: Pk) -> gd::CreatePool { gd::CreatePool { index, creator, base_mint: base, quote_mint: quote, base: b, quote: q, pool, coin_creator: creator, tail: vec![0; 8] } }
fn sig(w: &mut World) -> [u8; 64] { w.n += 1; let mut s = [3u8; 64]; s[..4].copy_from_slice(&w.n.to_le_bytes()); s }
/// another coin with its normal pool, graduated 100,000 slots ago
fn add_coin(w: &mut World, seed: u8, norm_sol: u64) -> Pk {
    let (coin, opk, trk) = (pkof(&key(seed)), pkof(&key(2)), pkof(&key(3)));
    w.sim.mint(&coin, None, 1_000_000_000_000_000, 6);
    let norm = ix::Pool::normal(coin);
    let na = PoolAcc { pool: norm.pool, index: 0, creator: gd::pool_authority(&coin), base: coin, quote: wsol(), sup: 4_000_000_000_000, coin_creator: opk, virt: 0, held: 0 };
    w.sim.set(&norm.pool, Account { lamports: rent(301), data: na.bytes(), owner: ad(&gd::PUMPSWAP), executable: false, rent_epoch: u64::MAX });
    w.sim.mint(&norm.lp_mint, Some(&norm.pool), na.sup, 9);
    w.sim.token(&norm.base_vault, &coin, &norm.pool, NB, None);
    w.sim.token(&norm.quote_vault, &wsol(), &norm.pool, norm_sol * SOL, None);
    for (k, c) in [(opk, OPC), (trk, 60_000_000_000_000)] { w.sim.token(&ata(&k, &coin, &TOKEN_2022), &coin, &k, c, None); }
    w.sim.token(&ata(&ix::buyback(2), &coin, &TOKEN_2022), &coin, &ix::buyback(2), 0, None);
    let (s, keep) = (sig(w), w.slot);
    w.slot -= 100_000;
    w.feed(vec![E::Create(born(0, gd::pool_authority(&coin), coin, wsol(), NB, 85 * SOL, norm.pool), 4_000_000_000_000)], opk, true, 5_000, s, vec![]);
    w.slot = keep;
    (w.coin, w.norm) = (coin, norm);
    w.trade_norm(SOL);
    coin
}
/// the operator opens a side pool on the current coin, at the normal pool's price
fn open_side(w: &mut World, index: u16, side_sol: u64) -> Pit {
    let (coin, opk) = (w.coin, pkof(&key(2)));
    let (nb, nq) = (w.sim.tokens(&w.norm.base_vault), w.sim.tokens(&w.norm.quote_vault));
    let (sb, sq) = (side_sol * SOL, (side_sol as u128 * SOL as u128 * nb as u128 / nq as u128) as u64);
    let sup = ((sb as f64) * (sq as f64)).sqrt() as u64;
    let side = ix::Pool::side(ix::pool_pda(index, &opk, &wsol(), &coin), coin);
    let sa = PoolAcc { pool: side.pool, index, creator: opk, base: wsol(), quote: coin, sup, coin_creator: [0; 32], virt: 0, held: 0 };
    w.sim.set(&side.pool, Account { lamports: rent(301), data: sa.bytes(), owner: ad(&gd::PUMPSWAP), executable: false, rent_epoch: u64::MAX });
    w.sim.mint(&side.lp_mint, Some(&side.pool), sup, 9);
    w.sim.token(&side.base_vault, &wsol(), &side.pool, sb, None);
    w.sim.token(&side.quote_vault, &coin, &side.pool, sq, None);
    w.sim.token(&ata(&opk, &side.lp_mint, &TOKEN_2022), &side.lp_mint, &opk, sup - 100, None);
    w.side = side.clone();
    let s = sig(w);
    w.idx += 1;
    w.feed(vec![E::Create(born(index, opk, wsol(), coin, sb, sq, side.pool), sup)], opk, true, 5_000, s, vec![]);
    pit(w)
}
/// strangers trade in all these pools until the bot wants to enter or refuses `p`; true: it went in
fn decide(w: &mut World, all: &[Pit], p: &Pit) -> bool {
    let name = arbx::tx::b58(&p.side.pool);
    for _ in 0..75 {
        w.slots(20);
        w.bot.balance = Some(w.wallet()); // the driver reads it every five seconds
        for q in all { pick(w, q); let b = w.high(); w.swap(12 * SOL, b); if w.bot.acts.iter().any(|a| matches!(a, Act::Send(_))) { break; } }
        if w.bot.acts.iter().any(|a| matches!(a, Act::Send(o) if o.tag == "in")) { pick(w, p); let r = w.land(); assert!(r.iter().any(|x| x.0 == "in" && x.1.is_none()), "{r:?}"); return true; }
        if w.bot.log.iter().any(|v| v["ev"] == "live: not entered" && v["pool"] == name.as_str()) { pick(w, p); let v = w.acts(); assert!(v.is_empty()); return false; }
        let v = w.acts(); assert!(v.is_empty(), "{:?}", v[0].tag);
        w.tick();
        w.land();
    }
    panic!("no decision: {:?}", w.logs().last());
}
fn no(w: &World) -> String { w.journal("live: not entered").last().map(|v| v["no"].to_string()).unwrap_or_default() }

// ---------------------------------------------------------------------------------------------------------------------- 2: the limits
const TOML: &str = r#"
wallet = "11111111111111111111111111111112"
wallet_keystore = "x"
rpc_url = "http://127.0.0.1:1"
deposit_sol = 0.5
max_total_sol = 2.0
max_open = 4
max_deposits = 20
loss_cap_sol = 0.6
max_exit_slots = 40
max_drop_pct = 5.0
"#;
#[test]
fn live_refuses_without_every_limit() {
    let l: Live = toml::from_str(TOML).unwrap();
    let k = live::limits(&l, 2.0).unwrap();
    assert_eq!((k.a, k.total, k.max_open, k.max_deposits, k.loss_cap, k.max_exit_slots, k.max_drop, l.allow_old_coins), (HALF, 2 * SOL, 4, 20, 600_000_000, 40, 0.05, false));
    for key in ["deposit_sol", "max_total_sol", "max_open", "max_deposits", "loss_cap_sol", "max_exit_slots", "max_drop_pct"] {
        let t: String = TOML.lines().filter(|l| !l.starts_with(key)).map(|l| format!("{l}\n")).collect();
        let e = live::limits(&toml::from_str(&t).unwrap(), 2.0).unwrap_err().to_string();
        assert!(e.contains("Missing") && e.contains(key), "{key}: {e}");
    }
    // the size on the command line, the ceiling, nonsense
    assert!(live::limits(&l, 1.9).is_err());
    for (a, b) in [("deposit_sol = 0.5", "deposit_sol = 1.5"), ("max_open = 4", "max_open = 0"), ("max_drop_pct = 5.0", "max_drop_pct = 0.0"), ("loss_cap_sol = 0.6", "loss_cap_sol = 3.0"), ("max_exit_slots = 40", "max_exit_slots = 0"), ("max_open = 4", "max_open = 4\nkeep_sol = 0.01")] { assert!(live::limits(&toml::from_str(&TOML.replace(a, b)).unwrap(), 5.0).is_err(), "{b}"); }
    assert!(toml::from_str::<Live>(&TOML.replace("max_open", "max_opne")).is_err(), "a misspelt key");
}
/// four at once, 2 SOL together, never a fifth; the wallet is asked too
#[test]
fn four_open_deposits_and_never_a_fifth() {
    let mut w = World::new(Set { wallet: 5 * SOL, ..set() });
    w.enter();
    let mut all = vec![pit(&w)];
    for i in 0..3u8 { add_coin(&mut w, 100 + i, 8_421); let p = open_side(&mut w, 1, 900); all.push(p.clone()); assert!(decide(&mut w, &all, &p), "{} {:?}", no(&w), w.logs().last()); }
    assert_eq!((w.bot.open_count(), w.bot.used), (4, 4));
    add_coin(&mut w, 110, 8_421); let p = open_side(&mut w, 1, 900); all.push(p.clone());
    assert!(!decide(&mut w, &all, &p));
    println!("the fifth: {}", no(&w));
    assert!(no(&w).contains("4 deposits open already") && no(&w).contains("the total limit"));
    // all four operators leave in ONE slot: twelve exits (two senders) are out at once, everything lands, nothing stays
    w.slots(2); for q in &all[..4] { pick(&mut w, q); w.swap(SOL, false); } w.tick(); w.land();
    let keep: Vec<_> = Vec::new(); w.held = keep;
    for q in &all[..4] { pick(&mut w, q); let o = pkof(&key(2)); let lp = w.sim.tokens(&ata(&o, &w.side.lp_mint, &TOKEN_2022)); let v = vec![ix::withdraw(&w.side, o, lp, 0, 0)]; w.by(2, v); }
    let n = w.acts(); assert_eq!(n.len(), 4 * 6, "four joint exits, withdrawals, sales through two senders");
    for o in n { w.run(&o.raw); }
    for _ in 0..80 { w.slots(4); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    assert_eq!(w.bot.open_count(), 0);
    println!("four at once, all four operators leave in one slot: {:+.5} SOL together, out in slot {:?} after them", gain(&w), w.bot.pos.iter().map(|p| p.story.late()).collect::<Vec<_>>());
    assert!(w.bot.pos.iter().all(|p| p.story.late() == Some(0)) && w.bot.trip.is_none());
}
/// SHORT ROUNDS: one operator opens and leaves again and again (11 to 16 minutes, dozens a day). Every round costs a little; the count holds
/// over a restart; after the twentieth nothing more goes in
#[test]
fn twenty_short_rounds_and_not_one_more() {
    let mut w = World::new(Set { old: 1, ..set() });
    let d = dir("rounds");
    let mut cost = Vec::new();
    for n in 1..=21u16 {
        if n > 1 { open_side(&mut w, 100 + n, 900); }
        let p = pit(&w);
        let r0 = w.bot.realized;
        let went = decide(&mut w, &[p.clone()], &p);
        if n == 21 { assert!(!went); break; }
        assert!(went, "round {n}: {}", no(&w));
        // he stays another eight minutes in which his own money goes round and earns us next to nothing
        for _ in 0..4 { w.slots(20); w.trade_norm(SOL / 100); w.tick(); w.land(); }
        w.slots(3); w.swap(SOL / 100, false); w.tick(); w.land();
        w.op_leaves(false);
        w.land(); finish(&mut w);
        settle(&mut w);
        cost.push((w.bot.realized - r0) as f64 / HALF as f64);
        live::write_ledger(&d, &w.bot.state(), true).unwrap();
        if n % 7 == 0 { // the program is stopped and started again
            let f = live::folder(&d, &arbx::tx::b58(&w.me), false, Path::new("/nonexistent/STOP")).unwrap();
            let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), std::mem::replace(&mut w.bot.core, eyes::Core::new(eyes::Cfg::default())));
            b.programs = Some(vec![]); b.bh = w.bot.bh; b.last_msg = w.now; b.balance = Some(w.wallet());
            live::resume(&mut b, &f.saved);
            assert_eq!((b.used, b.realized), (n as u32, w.bot.realized));
            w.bot = b;
        }
    }
    println!("20 rounds: {:.4} SOL a round for each SOL (first {:.4}, last {:.4}); together {:+.4} SOL of the loss limit 0.6; then: {} | {:?}", cost.iter().sum::<f64>() / cost.len() as f64, cost[0], cost[19], gain(&w), no(&w), w.bot.stop);
    assert_eq!((cost.len(), w.bot.used), (20, 20));
    assert!(cost.iter().all(|c| *c < 0.0 && *c > -0.02), "{cost:?}");
    assert!(no(&w).contains("all 20 deposits of this test are"), "{}", no(&w));
    assert_eq!(w.bot.stop.as_deref(), Some("all 20 deposits of this test are done"));
    assert!(w.bot.trip.is_none());
}
/// the limits are asked again for every single entry that goes out, not only at the decision
#[test]
fn the_limits_are_asked_again_at_the_moment_of_sending() {
    for (what, f) in [("stopped for good", (|b: &mut Bot| b.trip_for("x")) as fn(&mut Bot)), ("loss", |b| b.realized = -600_000_000), ("count", |b| b.used = 21), ("balance", |b| b.balance = Some(1000)), ("program", |b| b.programs = Some(vec!["replaced".into()])), ("blockhash", |b| b.bh.1 = 0), ("stream", |b| b.last_msg = 1)] {
        let mut w = World::new(set());
        w.to_decision();
        let v = w.acts(); assert_eq!((v.len(), v[0].tag), (2, "in")); // the first try is lost on the way
        f(&mut w.bot);
        w.now += 500 * MS; w.tick();
        let v = w.acts(); assert!(v.is_empty(), "{what}: {} copies", v.len());
        println!("{what}: {}", w.journal("entry given up")[0]["why"]);
    }
    // nothing of that: the second try goes out
    let mut w = World::new(set()); w.to_decision(); w.acts(); w.now += 500 * MS; w.tick(); assert_eq!(w.acts().len(), 2);
}
// ---------------------------------------------------------------------------------------------------------------------- 2: stop for good
/// our exits do not land for `n` slots after he left
fn late(w: &mut World, n: u64) {
    w.slots(3); w.swap(SOL, false); w.tick(); w.land();
    w.op_leaves(false);
    let mut way = w.acts();
    for _ in 0..n { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); way = { let v = w.acts(); if v.is_empty() { way } else { v } }; }
    for o in way { w.run(&o.raw); }
}
#[test]
fn one_late_exit_stops_the_test_until_the_owner_says_so() {
    // 40 slots are in time
    let mut w = World::new(set()); w.enter(); late(&mut w, 40); finish(&mut w);
    assert_eq!((w.bot.pos[0].story.late(), w.bot.trip.clone()), (Some(40), None));
    // 41 are not
    let mut w = World::new(Set { wallet: 5 * SOL, ..set() });
    w.enter(); let first = pit(&w);
    add_coin(&mut w, 100, 8_421); let second = open_side(&mut w, 1, 900);
    assert!(decide(&mut w, &[first.clone(), second.clone()], &second), "{}", no(&w));
    pick(&mut w, &first);
    late(&mut w, 41);
    println!("{:?}", w.bot.trip);
    assert!(w.bot.trip.as_ref().unwrap().contains("41 slots after"));
    // the other deposit is left too
    for _ in 0..80 { w.slots(4); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    assert_eq!(w.bot.open_count(), 0);
    assert!(w.bot.pos[1].story.why.contains("41 slots after"), "{}", w.bot.pos[1].story.why);
    settle(&mut w);
    let d = dir("late");
    live::write_ledger(&d, &w.bot.state(), true).unwrap();
    live::write_stopped(&d, w.bot.trip.as_ref().unwrap()).unwrap();
    { use std::io::Write; let mut f = std::fs::File::create(d.join("exits.jsonl")).unwrap(); for r in &w.bot.records { writeln!(f, "{r}").unwrap(); } }
    let me = arbx::tx::b58(&w.me);
    let f = live::folder(&d, &me, false, Path::new("/nonexistent/STOP")).unwrap();
    assert!(f.leave_only.as_ref().unwrap().contains("41 slots after"), "{:?}", f.leave_only);
    println!("{}\n{}", std::fs::read_to_string(d.join(record::STOPPED)).unwrap(), record::report(&d).unwrap());
    let r = record::report(&d).unwrap(); assert!(r.contains("NOT PASSED") && r.contains("0 of 1.   FAIL"));
    // only the owner's hand lets it go on, and the count goes on with it
    std::fs::remove_file(d.join(record::STOPPED)).unwrap();
    let f = live::folder(&d, &me, false, Path::new("/nonexistent/STOP")).unwrap();
    assert!(f.leave_only.is_none() && f.saved["deposits"] == 2);
    // the folder's other answers
    assert!(live::folder(&d, &me, true, Path::new("/x")).err().unwrap().to_string().contains("holds a test already"));
    assert!(live::folder(&d, "somebody else", false, Path::new("/x")).err().unwrap().to_string().contains("belongs to the wallet"));
    assert!(live::folder(&dir("empty"), &me, false, Path::new("/x")).err().unwrap().to_string().contains("--new-test"));
    assert!(live::folder(&dir("empty"), &me, true, Path::new("/x")).unwrap().leave_only.is_none());
    let s = d.join("STOP"); std::fs::write(&s, "").unwrap();
    assert!(live::folder(&d, &me, false, &s).unwrap().leave_only.unwrap().contains("stop file"));
}
/// an exit that does not land at all: the test stops without waiting for it
#[test]
fn an_exit_that_never_lands_stops_the_test_too() {
    let mut w = World::new(set()); w.enter();
    w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w.op_leaves(false); w.acts();
    let mut waves = 0; let mut at = 0;
    for i in 1..=260u64 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); if !w.acts().is_empty() { waves += 1; } if at == 0 && w.bot.trip.is_some() { at = i; } }
    println!("{waves} more waves in 260 slots (56 s); stopped after {at} slots: {:?}", w.bot.trip);
    assert!(at > 150 && at < 200 && waves >= 30);
    w.tick(); w.slots(100); w.trade_norm(SOL / 1000); w.tick(); let r = w.land(); assert!(r.iter().any(|x| x.1.is_none()), "it never gives up: {r:?}");
    assert_eq!(w.sim.tokens(&w.mine().lp), 0);
}
/// a loss of more than 5 % on one deposit, and the sum of the losses over two starts
#[test]
fn a_big_loss_stops_the_test() {
    let mut w = World::new(set()); w.enter();
    w.slots(3); w.swap(SOL, false); w.tick(); w.land();
    w.op_leaves(true); let v = std::mem::take(&mut w.bot.acts); for _ in 0..30 { w.arb(); } w.bot.acts = v; w.land(); finish(&mut w); settle(&mut w);
    println!("he leaves and dumps in one transaction, the bots level our pool before us, 0.5 SOL in: {:+.4} SOL = {:.1} % | {:?}", gain(&w), pct(&w, HALF), w.bot.trip);
    assert!(w.bot.trip.as_ref().unwrap().contains("down (the limit is 5.0 %)"));
    let (saved, lost) = (w.bot.state(), w.bot.realized);
    assert!(lost < -400_000_000 && lost > -(HALF as i64) - 10_000_000);
    // the next start knows the loss; a small one more and the sum is reached
    let mut w = World::new(set());
    live::resume(&mut w.bot, &saved);
    assert_eq!((w.bot.realized, w.bot.used), (lost, 1));
    w.enter(); assert_eq!(w.bot.used, 2);
    w.slots(3); w.swap(SOL, false); w.tick(); w.land();
    w.bot.realized -= 600_000_000 + lost - 1_000_000; // 0.001 SOL before the limit
    assert!(w.bot.trip.is_none());
    w.op_leaves(false); w.land(); finish(&mut w);
    assert_eq!(w.bot.trip.as_deref(), Some("the run's loss limit"));
    // and a start with the sum already used up stops at once
    let saved = w.bot.state(); let mut w = World::new(set()); live::resume(&mut w.bot, &saved); w.to_decision(); assert!(w.acts().is_empty() && w.bot.pos.is_empty()); assert_eq!(w.bot.trip.as_deref(), Some("the run's loss limit"));
}
// ---------------------------------------------------------------------------------------------------------------------- 1: older coins
/// the same pool, four times: the coin graduated today; more than a day ago; nobody saw when; the key is off
#[test]
fn older_coins_only_with_the_key_and_only_when_the_age_is_sure() {
    for (old, kind, goes) in [(0u8, "BIG", true), (1, "OLD-COIN", true), (2, "OLD-COIN", true), (3, "OLD-COIN", false)] {
        let mut w = World::new(Set { old, ..set() });
        let p = pit(&w);
        if goes { assert!(decide(&mut w, &[p.clone()], &p), "{old} {}", no(&w)); assert_eq!(w.bot.pos[0].story.kind, kind); }
        else { for _ in 0..75 { w.slots(20); let b = w.high(); w.swap(12 * SOL, b); w.tick(); assert!(w.acts().is_empty()); } assert!(w.bot.pos.is_empty()); }
        let d = w.bot.core.out.iter().find(|v| v["ev"] == "decision").unwrap().clone();
        assert_eq!((d["kind"].as_str().unwrap(), d["enter"].as_bool().unwrap(), d["paper_only"].as_bool().unwrap()), (kind, goes, old == 3), "{d}");
    }
    // a coin whose graduation nobody saw, and the program has watched for only 1,000 slots: it could have graduated a minute before we started
    // (a clock pool, 99 % gone). Refused
    let mut w = World::new(Set { old: 3, ..set() });
    w.bot.core.k.allow_old = true; w.bot.core.since = w.s0 - 1_000;
    let p = pit(&w);
    for _ in 0..75 { w.slots(20); let b = w.high(); w.swap(12 * SOL, b); w.tick(); assert!(w.acts().is_empty()); }
    let d = w.bot.core.out.iter().find(|v| v["ev"] == "decision").unwrap().clone();
    println!("{}", d["no"]);
    assert!(d["enter"] == false && d["no"].to_string().contains("age is not known"));
    let _ = p;
    // the stream had a hole while the pool was watched: the operator may have left inside it
    let mut w = World::new(Set { old: 1, ..set() });
    let p = pit(&w);
    for _ in 0..20 { w.slots(20); let b = w.high(); w.swap(12 * SOL, b); w.tick(); w.acts(); }
    w.slots(120); // 26 seconds of nothing
    assert!(!decide(&mut w, &[p.clone()], &p)); println!("{}", no(&w)); assert!(no(&w).contains("hole"));
}
/// A FAKE NORMAL POOL. Everybody can open a coin / SOL pool of his own and trade in it; only pump.fun's own counts, and it must be on the chain
#[test]
fn a_fake_normal_pool_is_no_proof() {
    let base = || { let w = World::new(Set { old: 1, ..set() }); let f = w.facts(&w.side.pool, &w.coin); assert!(f.no.is_empty(), "{:?}", f.no); assert!(f.norm.unwrap().sol() > 8_000.0 && f.side.is_some()); w };
    type Edit = Box<dyn Fn(&mut World)>;
    let gone = |f: fn(&World) -> Pk| -> Edit { Box::new(move |w| { let k = f(w); w.sim.set(&k, Account::default()); }) };
    let cases: Vec<(&str, Edit, &str)> = vec![
        ("no normal pool at all", gone(|w| w.norm.pool), "no normal pool on the chain"),
        ("something else at its address", Box::new(|w| { let k = w.norm.pool; let mut a = w.sim.get(&k).unwrap(); a.owner = ad(&key(9).verifying_key().to_bytes()); w.sim.set(&k, a); }), "cannot be read"),
        ("another index", Box::new(|w| { let k = w.norm.pool; let mut a = w.sim.get(&k).unwrap(); a.data[9] = 1; w.sim.set(&k, a); }), "not opened by pump.fun"),
        ("another creator", Box::new(|w| { let k = w.norm.pool; let mut a = w.sim.get(&k).unwrap(); a.data[11..43].copy_from_slice(&pkof(&key(2))); w.sim.set(&k, a); }), "not opened by pump.fun"),
        ("another coin in it", Box::new(|w| { let k = w.norm.pool; let mut a = w.sim.get(&k).unwrap(); a.data[43..75].copy_from_slice(&pkof(&key(8))); w.sim.set(&k, a); }), "not coin / SOL"),
        ("no SOL vault", gone(|w| w.norm.quote_vault), "vaults are missing"),
        ("a vault of somebody else", Box::new(|w| { let (k, c) = (w.norm.base_vault, w.coin); let o = pkof(&key(2)); w.sim.token(&k, &c, &o, NB, None); }), "vaults are missing or not its own"),
        ("a frozen vault", Box::new(|w| { let k = w.norm.base_vault; let mut a = w.sim.get(&k).unwrap(); a.data[108] = 2; w.sim.set(&k, a); }), "vaults are missing or not its own"),
        ("1,999 SOL", Box::new(|w| { let (k, p) = (w.norm.quote_vault, w.norm.pool); w.sim.token(&k, &wsol(), &p, 1_999 * SOL, None); }), "holds 1999 SOL on the chain (under 2000)"),
        ("no coins in it", Box::new(|w| { let (k, p, c) = (w.norm.base_vault, w.norm.pool, w.coin); w.sim.token(&k, &c, &p, 0, None); }), "holds no coins"),
        ("somebody else can print its provider token", Box::new(|w| { let k = w.norm.lp_mint; let o = pkof(&key(2)); w.sim.mint(&k, Some(&o), 1, 9); }), "provider token is not the usual one"),
        ("the side pool's vault is empty air", gone(|w| w.side.base_vault), "side pool's vaults"),
    ];
    for (name, edit, want) in &cases {
        let mut w = base(); edit(&mut w);
        let f = w.facts(&w.side.pool, &w.coin);
        println!("{name}: {:?}", f.no);
        assert!(f.no.iter().any(|n| n.contains(want)), "{name}: {:?}", f.no);
        // and the bot stays out, although the stream shows a healthy normal pool all the time
        let p = pit(&w); let (side, coin) = (w.side.pool, w.coin); let n = w.now;
        let mut b = World::new(Set { old: 1, ..set() });
        for _ in 0..75 { b.slots(20); let h = b.high(); b.swap(12 * SOL, h); let v = std::mem::take(&mut b.bot.acts); for a in v { match a { Act::Send(o) => panic!("{name}: {} went out", o.tag), Act::Facts { .. } => { let t = b.now; b.bot.took(side, f.clone(), t); } } } b.tick(); if !b.journal("live: not entered").is_empty() { break; } }
        assert!(no(&b).contains(want) && b.bot.pos.is_empty(), "{name}"); let _ = (p, coin, n);
    }
}
/// an attacker's own coin / SOL pool, opened before or after the real one, never passes for the graduation, and never hides a fresh one
#[test]
fn an_own_coin_sol_pool_is_not_a_graduation() {
    let opk = pkof(&key(2));
    for on in [true, false] {
        let mut c = eyes::Core::new(eyes::Cfg { hindsight: false, allow_old: on, ..Default::default() });
        let coin = pkof(&key(4));
        let (real, own) = (gd::canonical_pool(&coin), ix::pool_pda(7, &opk, &coin, &wsol()));
        let ev = |c: &mut eyes::Core, slot: u64, n: u8, e: gd::CreatePool| { c.on_tx(Tx { slot, idx: 1, sig: [n; 64], signer: opk, bt: 1, t: 1, evs: vec![E::Create(e, 1_000_000)] }); c.close_to(slot); };
        ev(&mut c, 1_000, 1, born(7, opk, coin, wsol(), NB, 90 * SOL, own));         // his own pool first
        ev(&mut c, 600_000, 2, born(0, gd::pool_authority(&coin), coin, wsol(), NB, 85 * SOL, real)); // the real graduation, 599,000 slots later
        let side = ix::pool_pda(3, &opk, &wsol(), &coin);
        ev(&mut c, 600_100, 3, born(3, opk, wsol(), coin, 900 * SOL, 9_000_000, side)); // a CLOCK pool, 100 slots after the graduation
        let o = c.op(&side).unwrap();
        println!("key {}: {:?} {}", if on { "on" } else { "off" }, o.kind, o.why_kind);
        if on { assert_eq!(o.kind, eyes::Kind::Clock); assert_eq!(o.norm, real); } else { assert!(!matches!(o.kind, eyes::Kind::Big)); }
        // another coin with nothing but the attacker's pool: its graduation is not known, its normal pool is the real address, which is empty
        let coin2 = pkof(&key(6)); let own2 = ix::pool_pda(7, &opk, &coin2, &wsol()); let side2 = ix::pool_pda(3, &opk, &wsol(), &coin2);
        ev(&mut c, 600_200, 4, born(7, opk, coin2, wsol(), NB, 90 * SOL, own2));
        ev(&mut c, 620_000, 5, born(3, opk, wsol(), coin2, 900 * SOL, 9_000_000, side2));
        let o = c.op(&side2).unwrap();
        if on { assert_eq!((o.kind, o.norm), (eyes::Kind::Old, gd::canonical_pool(&coin2))); } else { assert_eq!(o.kind, eyes::Kind::NoNormal); }
    }
}
/// the paper watcher's list of graduations (key off) holds such pools too: a live start with the key on must not believe them
#[test]
fn the_watchers_list_of_graduations_is_checked() {
    let d = dir("grads"); let f = d.join("grads.jsonl");
    let (coin, coin2) = (pkof(&key(4)), pkof(&key(6)));
    let own = ix::pool_pda(7, &pkof(&key(2)), &coin, &wsol());
    let t = crate::watch::now_ns() / 1_000_000_000;
    std::fs::write(&f, [(coin, own), (coin2, gd::canonical_pool(&coin2))].iter().map(|(c, p)| format!("{}\n", json!({"coin": arbx::tx::b58(c), "pool": arbx::tx::b58(p), "slot": 1000, "t": t}))).collect::<String>()).unwrap();
    for (on, n) in [(false, 2), (true, 1)] {
        let mut c = eyes::Core::new(eyes::Cfg { hindsight: false, allow_old: on, ..Default::default() });
        crate::watch::Grads::open(&f, &mut c);
        assert_eq!((c.grads.len(), c.grads.contains_key(&coin)), (n, !on));
    }
}
/// COINS THAT COULD HOLD OUR MONEY BACK: freeze and mint authority, every Token-2022 extension that is not a name, the old token program
#[test]
fn a_coin_that_can_hold_us_back_is_refused() {
    let w = World::new(set());
    let a = w.sim.get(&w.coin).unwrap();
    let mint = |f: &dyn Fn(&mut Vec<u8>)| { let mut d = a.data.clone(); f(&mut d); facts::coin(&Some((a.owner.to_bytes(), d))) };
    let ext = |t: u16| mint(&|d| { d.resize(166, 0); d[165] = 1; d.extend(t.to_le_bytes()); d.extend(4u16.to_le_bytes()); d.extend([1, 2, 3, 4]); });
    assert!(mint(&|_| {}).is_empty());
    assert!(mint(&|d| d[46] = 1)[0].contains("freeze authority"));
    assert!(mint(&|d| d[0] = 1)[0].contains("can still be minted"));
    assert!(mint(&|d| d[45] = 0)[0].contains("never set up"));
    for (t, name) in [(1u16, "transfer fee"), (3, "mint close authority"), (4, "confidential transfers"), (6, "accounts born frozen"), (9, "not transferable"), (10, "interest"), (12, "permanent delegate"), (14, "transfer hook"), (25, "scaled amount"), (26, "pausable")] {
        let n = ext(t); println!("{name}: {n:?}"); assert!(n[0].contains(&format!("extension {t}")), "{name}");
    }
    for t in [18u16, 19] { assert!(ext(t).is_empty(), "a coin's name is harmless"); }
    // two extensions, the bad one behind the name
    let two = mint(&|d| { d.resize(166, 0); d[165] = 1; for (t, l) in [(18u16, 64u16), (14, 4)] { d.extend(t.to_le_bytes()); d.extend(l.to_le_bytes()); d.extend(vec![1; l as usize]); } });
    assert!(two[0].contains("extension 14"));
    assert!(facts::coin(&Some((*TOKEN_PROGRAM, a.data.clone())))[0].contains("not a Token-2022 coin"));
    assert!(facts::coin(&None)[0].contains("not found"));
    // the whole way: the bot stays out
    for (i, v) in [(46usize, 1u8), (0, 1)] { let mut w = World::new(Set { old: 1, ..set() }); let c = w.coin; let mut a = w.sim.get(&c).unwrap(); a.data[i] = v; w.sim.set(&c, a); let p = pit(&w); assert!(!decide(&mut w, &[p.clone()], &p)); println!("{}", no(&w)); }
}
/// REAL POOLS OF OLDER COINS, read from the public node on 24 Dec 2026 (`lpbot pool --save`): what the program says about them
#[test]
fn real_older_coins_as_the_chain_has_them() {
    use base64::Engine as _;
    let v: Vec<Value> = serde_json::from_str(include_str!("real_pools.json")).unwrap();
    assert!(v.len() >= 3);
    for x in v {
        let k = |s: &str| arbx::tx::pk(s);
        let a: Vec<facts::Acc> = x["accounts"].as_array().unwrap().iter().map(|a| a.as_array().map(|a| (k(a[0].as_str().unwrap()), base64::engine::general_purpose::STANDARD.decode(a[1].as_str().unwrap()).unwrap()))).collect();
        let f = facts::judge(&k(x["pool"].as_str().unwrap()), &k(x["coin"].as_str().unwrap()), &a);
        println!("{} coin {}: normal pool {} | {:?}", &x["pool"].as_str().unwrap()[..8], &x["coin"].as_str().unwrap()[..8], f.norm.map_or("none".into(), |n| format!("{:.0} SOL", n.sol())), f.no);
        assert_eq!(f.no.is_empty(), x["good"].as_bool().unwrap(), "{}", x["pool"]);
    }
}

// ---------------------------------------------------------------------------------------------------------------------- 6: the ways to lose it all
/// ALL FOUR AT ONCE, each operator takes his money out and dumps in one transaction: the most the test can lose, and it stops
#[test]
fn the_worst_that_can_happen_to_the_test() {
    let mut w = World::new(Set { wallet: 2_600_000_000, old: 1, ..set() });
    let w0 = w.wallet();
    w.enter();
    let mut all = vec![pit(&w)];
    for i in 0..3u8 { add_coin(&mut w, 100 + i, 8_421); let p = open_side(&mut w, 1, 900); all.push(p.clone()); assert!(decide(&mut w, &all, &p), "{} {:?}", no(&w), w.logs().last()); }
    w.slots(2); for q in &all { pick(&mut w, q); w.swap(SOL, false); } w.tick(); w.land();
    // and the bots bring each pool to the new price before any of our exits lands
    for q in &all { pick(&mut w, q); w.op_leaves(true); let mut v = std::mem::take(&mut w.bot.acts); for _ in 0..30 { w.arb(); } v.append(&mut w.bot.acts); w.bot.acts = v; }
    for _ in 0..80 { w.slots(4); w.tick(); w.land(); if w.bot.open_count() == 0 { break; } }
    println!("four deposits of 0.5 SOL, all four operators leave and dump in one transaction each, the bots level the pools before us: {:+.4} SOL; wallet {:.4} -> {:.4}; {:?}", gain(&w), w0 as f64 / 1e9, w.wallet() as f64 / 1e9, w.bot.trip);
    assert!(w.bot.open_count() == 0 && w.bot.trip.is_some());
    assert!(gain(&w) > -2.05 && gain(&w) < -1.9 && w.wallet() > 500_000_000, "never more than what was in");
}
/// HE SELLS WHILE HIS POOL IS OPEN, and one sale takes two thirds of the normal pool's SOL. The bots bring our pool to the new price before us
#[test]
fn one_sale_takes_two_thirds_while_his_pool_is_open() {
    println!("our exit lands n slots after the sale -> result of 0.5 SOL (the bots level our pool in the sale's own slot)");
    let mut res = Vec::new();
    for (n, bots) in [(0u64, false), (0, true), (1, true), (5, true), (10, true), (40, true)] {
        let mut w = World::new(Set { old: 1, ..set() }); w.enter();
        w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        let q0 = w.bot.core.now_of(&w.norm.pool).unwrap().sol();
        let nm = w.norm.clone();
        // 2/3 of the SOL goes for twice the coins that are in the pool, with the fee a little more
        w.by(2, vec![ix::sell_v2(&nm, pkof(&key(2)), ix::buyback(0), NB * 205 / 100, 1)]);
        let q1 = w.bot.core.now_of(&w.norm.pool).unwrap().sol();
        assert!((0.62..0.70).contains(&(1.0 - q1 / q0)), "{q0} {q1}");
        assert_eq!(w.bot.pos[0].why, guard::FELL); assert!(w.bot.pos[0].urgent);
        let mut way = w.acts(); assert!(!way.is_empty());
        if bots { for _ in 0..30 { w.arb(); } } let v = w.acts(); if !v.is_empty() { way = v; }
        for _ in 0..n { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); let v = w.acts(); if !v.is_empty() { way = v; } }
        for o in way { w.run(&o.raw); }
        finish(&mut w);
        println!("  {n:2}{} -> {:+.4} SOL = {:.1} % | {:?}", if bots { "" } else { " and before the bots" }, gain(&w), pct(&w, HALF), w.bot.trip.as_deref().unwrap_or("-"));
        assert_eq!(w.bot.pos[0].story.late(), None, "he has not left: it is not an exit after him");
        assert!(w.bot.trip.as_ref().unwrap().contains("down (the limit"));
        res.push(gain(&w));
    }
    // being faster does not save us here: the bots are there in the same slot
    assert!(res.iter().all(|r| *r < -0.10 && *r > -0.5), "{res:?}");
}
/// HE LEAVES AND SELLS 63 SLOTS LATER (the earliest seen, 24 Dec), everything. Out before the sale costs nothing; behind it, everything
#[test]
fn he_sells_sixty_three_slots_after_he_leaves() {
    println!("our exit lands n slots after his withdrawal, his whole bag comes in slot 63 -> result of 0.5 SOL");
    let mut res = Vec::new();
    for n in [1u64, 10, 40, 62, 64, 100] {
        let mut w = World::new(Set { old: 1, ..set() }); w.enter();
        w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        w.op_leaves(false);
        let mut way = w.acts();
        for i in 1..=n { w.slots(1); w.trade_norm(SOL / 1000); if i == 63 { let nm = w.norm.clone(); w.by(2, vec![ix::sell_v2(&nm, pkof(&key(2)), ix::buyback(0), OPC, 1)]); for _ in 0..30 { w.arb(); } } w.tick(); let v = w.acts(); if !v.is_empty() { way = v; } }
        for o in way { w.run(&o.raw); }
        finish(&mut w);
        println!("  {n:3} -> {:+.4} SOL = {:.1} % | {}", gain(&w), pct(&w, HALF), w.bot.trip.as_deref().unwrap_or("goes on"));
        assert_eq!(w.bot.trip.is_some(), n > 40);
        res.push(gain(&w));
    }
    assert!(res[..4].iter().all(|r| *r > -0.02), "{res:?}");
    assert!(res[4..].iter().all(|r| *r < -0.45), "{res:?}");
}
/// PUMPSWAP SWITCHES WITHDRAWALS OFF while we want out: every wave fails, none of them hurts, and the first one after the switch lands
#[test]
fn withdrawals_are_switched_off_for_a_while() {
    let mut w = World::new(set()); w.enter();
    w.slots(3); w.swap(SOL, false); w.tick(); w.land();
    let c = *gd::GLOBAL_CONFIG; let on = w.sim.get(&c).unwrap(); let mut off = on.clone(); off.data[56] |= 4;
    w.op_leaves(false);
    w.sim.set(&c, off);
    let r = w.land(); assert!(r.iter().all(|x| x.1.is_some()), "{r:?}");
    let mut n = r.len();
    for _ in 0..30 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); let r = w.land(); n += r.len(); assert!(r.iter().all(|x| x.1.is_some())); }
    let cost = w.bot.pos[0].flow + w.bot.pos[0].story.a as i64;
    w.sim.set(&c, on);
    for _ in 0..4 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); w.land(); }
    assert_eq!(w.sim.tokens(&w.mine().lp), 0);
    finish(&mut w);
    println!("{n} failed copies in 30 slots; out {} slots after him: {:+.5} SOL (what was gone before the switch came back: {:+.5})", w.bot.pos[0].story.late().unwrap(), gain(&w), cost as f64 / 1e9);
    assert!(w.bot.trip.is_none() && gain(&w) > -0.0125 && w.bot.pos[0].story.late().unwrap() <= 36, "{:?}", w.bot.trip);
}
/// PumpSwap is replaced or the coin's holder is frozen: nothing we can do, and the test stops for good (the exit keeps being sent)
#[test]
fn nobody_gets_out_and_the_test_stops() {
    let mut w = World::new(set()); w.enter();
    w.slots(3); w.swap(SOL, false); w.tick(); w.land();
    let c = *gd::GLOBAL_CONFIG; let mut off = w.sim.get(&c).unwrap(); off.data[56] |= 4;
    w.op_leaves(false); w.sim.set(&c, off); w.land();
    let mut fees = 0;
    for _ in 0..300 { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); w.land(); if fees == 0 && w.slot > w.bot.pos[0].story.his_slot + 45 { fees = w.bot.pos[0].flow; } }
    println!("300 slots (65 s) of failing exits cost {:.4} SOL in fees; {:?}", (w.bot.pos[0].flow + w.bot.pos[0].plan.unwrap().a as i64) as f64 / -1e9, w.bot.trip);
    assert!(w.bot.trip.is_some() && w.bot.open_count() == 1);
    assert!(w.bot.pos[0].flow + w.bot.pos[0].plan.unwrap().a as i64 > -15_000_000, "the other deposits' way out must stay paid for");
    assert_eq!(w.journal("the program refuses our exit: one cheap try at a time until one goes through").len(), 1);
}

// ---------------------------------------------------------------------------------------------------------------------- 4: the stream dies
/// THE ONLY STREAM DIES with a deposit open (24 Dec: 69 seconds). Out after 3 seconds, without the stream; the landing is learned from the node; no
/// news of the stream is needed until the deposit is closed and the record written. In half of the cases he leaves and dumps in the dark
#[test]
fn the_stream_dies_with_a_deposit_open() {
    for dumps in [false, true] {
        let mut w = World::new(Set { old: 1, ..set() }); w.enter();
        for _ in 0..3 { w.slots(2); w.swap(SOL, false); w.trade_norm(SOL / 100); w.tick(); w.land(); }
        let (dead, t0) = (w.now, w.slot);
        // from here on nothing reaches the bot: transactions run in the program only
        let mut sent: Vec<bot::Out> = Vec::new();
        let mut at = 0;
        while sent.is_empty() { w.slots(1); w.tick(); sent = w.acts(); at = w.slot; assert!(w.slot < t0 + 30); }
        assert_eq!(w.journal("leaving")[0]["why"], "the feed is silent");
        assert_eq!(sent.iter().map(|o| o.tag).collect::<Vec<_>>(), ["out", "withdraw", "sell", "out", "withdraw", "sell"], "urgent, through both senders");
        println!("silent for {:.1} s: out ({} slots after the last message)", (w.now - dead) as f64 / 1e9, at - t0);
        assert!(w.bot.last_msg == dead && (w.now - dead) < 3_300 * MS);
        // it lands two slots later
        let dark = |w: &mut World, o: &bot::Out| { w.idx += 1; let b0 = w.wallet(); let r = w.sim.run(&o.raw); let b1 = w.wallet(); w.hist.push(as_node(&o.raw, &r, w.slot, b0, b1)); r.err.is_none() };
        w.slots(2);
        let ok: Vec<bool> = sent.iter().map(|o| dark(&mut w, o)).collect();
        assert_eq!(ok, [true, false, false, false, false, false]);
        if dumps { // ten slots behind our landing he leaves and sells everything: nobody tells us, and it does not matter any more
            w.slots(10); let o = pkof(&key(2)); let lp = w.sim.tokens(&ata(&o, &w.side.lp_mint, &TOKEN_2022)); let v = vec![ix::withdraw(&w.side, o, lp, 0, 0), ix::sell_v2(&w.norm, o, ix::buyback(0), OPC, 1)]; let raw = w.sign(&key(2), &v); assert!(w.sim.run(&raw).err.is_none());
        }
        // a second later the node is asked
        w.now += 1_100 * MS;
        let q = w.bot.unseen(w.now); assert!(!q.is_empty());
        let rpc = arbx::rpc::Rpc::new(serve(history(&w)));
        let l: Vec<_> = wait(node::landed(&rpc, &q, false)).unwrap();
        assert_eq!(l.iter().filter(|x| x.ok).count(), 1);
        let (s, slot) = l.iter().find(|x| x.ok && x.sure).map(|x| (x.sig, x.slot)).unwrap();
        let n = w.now; w.bot.landed_hint(&s, slot, true, n);
        w.now += 500 * MS; w.tick(); assert!(w.acts().is_empty(), "nothing is sent again while the amounts are on their way");
        let (m, _) = wait(node::transaction(&rpc, &s)).unwrap().unwrap();
        let n = w.now; w.bot.on_node(m, n);
        assert_eq!(w.bot.pos[0].phase, Phase::Selling); assert_eq!(w.bot.last_msg, dead, "the node's news is no sign of life of the stream");
        // the last few coins, in the dark too
        for _ in 0..40 {
            w.slots(3); w.tick();
            for o in w.acts() { dark(&mut w, &o); }
            w.now += 1_100 * MS;
            let q = w.bot.unseen(w.now); if q.is_empty() { if w.bot.open_count() == 0 { break; } continue; }
            let rpc = arbx::rpc::Rpc::new(serve(history(&w)));
            for (s, slot, ok) in wait(node::landed(&rpc, &q, false)).unwrap().iter().map(|l| (l.sig, l.slot, l.ok)) { if ok { let n = w.now; w.bot.landed_hint(&s, slot, true, n); let (m, _) = wait(node::transaction(&rpc, &s)).unwrap().unwrap(); w.bot.on_node(m, n); } }
            if w.bot.open_count() == 0 { break; }
        }
        assert_eq!(w.bot.open_count(), 0, "{:?}", w.logs().last());
        assert_eq!(w.sim.tokens(&w.mine().lp) + w.sim.tokens(&w.mine().coin), 0);
        for _ in 0..3 { w.slots(110); w.tick(); for o in w.acts() { dark(&mut w, &o); } }
        let n = w.now; let v = w.bot.to_settle(n); assert_eq!(v.len(), 1);
        let rpc = arbx::rpc::Rpc::new(serve(history(&w)));
        let r = wait(node::settle(&rpc, w.me, &v[0], &Default::default())).unwrap(); w.bot.settled(r.pool, Some(r));
        let rec = w.bot.records[0].clone();
        println!("{rec}");
        assert!(rec["confirmed_by_node"] == true && rec["replay_known"] == false && rec["wallet_sol"].as_f64().unwrap() > -0.012, "{rec}");
        // back again: a new pool may be entered only when it was watched without a hole
        assert!(w.bot.trip.is_none());
    }
}
/// STREAM AND NODE DIE TOGETHER (two companies at once) for 69 seconds. The exits go out all the same, with the last blockhash; the chain takes it for
/// 150 slots. Either ours lands at once and nobody tells us, or every copy of these 150 slots is lost and the exit waits until the node is back
#[test]
fn stream_and_node_die_together() {
    // every lane has many tip addresses in turn: each makes a transaction of its own, which the chain charges
    for lost in [false, true] {
        let mut w = World::new(Set { old: 1, ..set() }); w.enter();
        for l in w.bot.lanes.iter_mut() { l.tips = (0..10).map(|i| pkof(&key(60 + i))).collect(); }
        for _ in 0..3 { w.slots(2); w.swap(SOL, false); w.trade_norm(SOL / 100); w.tick(); w.land(); }
        let (t0, bh, b0) = (w.slot, w.bot.bh, w.wallet());
        let (mut first, mut out, mut n, mut failed, mut twice, mut paid) = (None, None, 0, 0, 0, 0u64);
        while w.slot < t0 + 320 { // 69 seconds
            w.slots(1); w.bot.bh = bh; w.tick();
            for o in w.acts() {
                n += 1; first.get_or_insert(w.slot - t0);
                if lost || w.slot > t0 + 150 { continue; }
                w.idx += 1; let (x, lp) = (w.wallet(), w.sim.tokens(&w.mine().lp));
                let r = w.sim.run(&o.raw); let y = w.wallet(); w.hist.push(as_node(&o.raw, &r, w.slot, x, y));
                if r.err.is_some() { if x > y { failed += 1; paid += x - y; } else { twice += 1; } } else if lp > 0 && w.sim.tokens(&w.mine().lp) == 0 { out = Some(w.slot - t0); }
            }
        }
        assert!(first.unwrap() <= 15, "{first:?}");
        println!("stream and node dead for 69 s, {}: first exit after {} slots, {n} copies sent; out after {out:?} slots; {failed} copies failed on the chain and cost {:.4} SOL, {twice} were the same transaction again (the chain takes and charges it once); wallet {:+.4}", if lost { "every copy lost" } else { "the exit lands at once" }, first.unwrap(), paid as f64 / 1e9, (w.wallet() as i64 - b0 as i64) as f64 / 1e9);
        assert_eq!(out.is_some(), !lost);
        // nobody can tell us that it landed, so it is sent until the blockhash is dead: dear (9 % of the deposit), and still right: silence is no landing
        assert!(paid < 60_000_000, "the fees end with the blockhash's life ({paid})");
        // the node is back: a fresh blockhash, and what landed is learned from it
        for _ in 0..40 {
            w.slots(3); w.tick();
            for o in w.acts() { w.idx += 1; let x = w.wallet(); let r = w.sim.run(&o.raw); let y = w.wallet(); w.hist.push(as_node(&o.raw, &r, w.slot, x, y)); }
            let held = [(w.side.pool, w.sim.tokens(&w.mine().lp), w.sim.tokens(&w.mine().coin))]; let (s, t) = (w.slot, w.now); w.bot.reconcile(&held, s, t);
            if w.bot.open_count() == 0 { break; }
        }
        assert_eq!((w.bot.open_count(), w.sim.tokens(&w.mine().lp)), (0, 0), "{:?}", w.logs().last());
        println!("   after the node is back: closed, wallet {:+.4} SOL against before the exit, {} | {:?}", (w.wallet() as i64 - b0 as i64) as f64 / 1e9, w.logs().last().map_or(String::new(), |x| x.to_string().chars().take(160).collect()), w.bot.trip);
    }
}
/// the stream is alive but hangs behind the chain: the node's slot runs away from it
#[test]
fn a_stream_that_falls_behind_counts_as_dead() {
    let mut w = World::new(set()); w.enter();
    for i in 0..60u64 { w.slots(1); w.trade_norm(SOL / 1000); let (s, n) = (w.slot + if i < 30 { 5 } else { 60 }, w.now); w.bot.node_at(s, n); w.tick(); if !w.journal("leaving").is_empty() { println!("left {} slots after it fell behind", i - 30); assert!((13..17).contains(&(i - 30))); break; } }
    assert_eq!(w.journal("leaving")[0]["why"], "the stream is behind the node");
}
/// TWO STREAMS: every transaction comes twice, the second time a little later: the same journal as with one. One of them dies: nothing happens
#[test]
fn a_trade_from_two_streams_counts_once() {
    let mut a = eyes::Core::new(eyes::Cfg { hindsight: false, ..Default::default() });
    let mut b = eyes::Core::new(eyes::Cfg { hindsight: false, ..Default::default() });
    let mut w = World::new(set());
    let mut all: Vec<Tx> = Vec::new();
    for _ in 0..200 { w.slots(3); w.idx = 0; let h = w.high(); let k = key(3); let i = if h { ix::sell_v2(&w.norm, pkof(&k), ix::buyback(0), NB / 5000, 1) } else { buy_v2(&w.norm, pkof(&k), ix::buyback(0), SOL) }; let raw = w.sign(&k, &[i]); let r = w.sim.run(&raw); w.idx += 1; all.push(Tx { slot: w.slot, idx: w.idx, sig: raw[1..65].try_into().unwrap(), signer: pkof(&k), bt: 1, t: 1, evs: r.evs.iter().filter_map(|e| ev::event(e)).collect() }); }
    let mut once = feed::Once::default();
    for t in &all { a.on_tx(t.clone()); a.close_to(a.top.saturating_sub(2)); }
    let mut n = 0;
    for (i, t) in all.iter().enumerate() { // the second stream is five transactions behind the first, and ends in the middle
        if once.first(&t.sig) { b.on_tx(t.clone()); n += 1; }
        if i >= 5 && i < 100 { let t = &all[i - 5]; if once.first(&t.sig) { b.on_tx(t.clone()); n += 1; } }
        b.close_to(b.top.saturating_sub(2));
    }
    assert_eq!(n, 200);
    assert_eq!((a.n.trades, format!("{:?}", a.last)), (b.n.trades, format!("{:?}", b.last)));
}

// ---------------------------------------------------------------------------------------------------------------------- restarts and the record
/// killed between the entry's sending and its landing, twice: it landed (found on the chain, goes on), it did not (it does not count)
#[test]
fn killed_right_after_the_entry_was_sent() {
    for lands in [true, false] {
        let mut w = World::new(set());
        w.to_decision();
        let v = w.acts();
        let saved = w.bot.state();
        assert_eq!((saved["deposits"].as_u64(), saved["open"][0]["story"]["sigs"].as_array().unwrap().len()), (Some(1), 2), "written before anything is sent");
        if lands { let b0 = w.wallet(); let r = w.sim.run(&v[0].raw); let b1 = w.wallet(); assert!(r.err.is_none()); let s = w.slot; w.hist.push(as_node(&v[0].raw, &r, s, b0, b1)); }
        let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), eyes::Core::new(eyes::Cfg { hindsight: false, a: 0.5, ..Default::default() }));
        b.bh = ([33; 32], w.now); b.last_msg = w.now; b.balance = Some(w.wallet()); b.programs = Some(vec![]);
        live::resume(&mut b, &saved);
        let found = wait(live::recover(&arbx::rpc::Rpc::new(mock_node(&w)), &w.me, &live::known(&saved))).unwrap();
        assert_eq!(found.len(), usize::from(lands));
        live::take_over(&mut b, found, &saved, w.now);
        w.bot = b;
        assert_eq!(w.bot.used, 1);
        if lands { assert_eq!((w.bot.pos[0].phase, w.bot.pos[0].story.n, w.bot.unsettled.len()), (Phase::Open, 1, 0)); }
        else {
            assert_eq!((w.bot.pos.len(), w.bot.unsettled.len()), (0, 1));
            let x = w.bot.unsettled[0].clone();
            let r = wait(node::settle(&arbx::rpc::Rpc::new(serve(history(&w))), w.me, &x, &Default::default())).unwrap();
            w.bot.settled(r.pool, Some(r));
            assert_eq!((w.bot.used, w.bot.unsettled.len(), w.bot.records.len()), (1, 0, 0), "the history alone does not give it back");
            for _ in 0..3 { w.slots(210); let (s, n) = (w.slot, w.now); w.bot.reconcile(&[], s, n); }
            assert_eq!(w.bot.used, 0, "it never happened: the wallet has shown it twice");
        }
    }
}
/// THE RECORD: the wallet's own result, the replay's for the same slots, and what lies between them is our fees and tips
#[test]
fn the_record_says_what_happened() {
    let d = dir("record");
    let mut w = World::new(Set { old: 1, ..set() });
    let (mut pools, mut diffs) = (Vec::new(), Vec::new());
    for n in 0..3u16 {
        if n > 0 { open_side(&mut w, 100 + n, 900); }
        let p = pit(&w); pools.push(p.clone());
        assert!(decide(&mut w, &[p.clone()], &p), "{}", no(&w));
        for _ in 0..150 * n { w.slots(4); let h = w.high(); w.swap(20 * SOL, h); w.tick(); w.land(); }
        w.slots(2); w.swap(SOL, false); w.tick(); w.land();
        w.op_leaves(false);
        let mut way = w.acts();
        for _ in 0..3 * n { w.slots(1); w.trade_norm(SOL / 1000); w.tick(); let v = w.acts(); if !v.is_empty() { way = v; } }
        for o in way { w.run(&o.raw); }
        finish(&mut w); settle(&mut w);
    }
    use std::io::Write;
    let mut f = std::fs::File::create(d.join("exits.jsonl")).unwrap();
    for r in &w.bot.records { println!("{r}"); writeln!(f, "{r}").unwrap(); }
    live::write_ledger(&d, &w.bot.state(), true).unwrap();
    assert_eq!(w.bot.records.len(), 3);
    for (n, r) in w.bot.records.iter().enumerate() {
        assert_eq!(r["slots_late"], json!(3 * n), "{r}");
        assert_eq!(r["pool"], arbx::tx::b58(&pools[n].side.pool));
        // the program's own book and the wallet agree (the first trade of a wallet pays for PumpSwap's own counter, once)
        let (a, b) = (r["wallet_sol"].as_f64().unwrap(), r["replay_sol"].as_f64().unwrap());
        let costs = r["fees_sol"].as_f64().unwrap() + r["tips_sol"].as_f64().unwrap() + if n == 0 { COUNTER as f64 / 1e9 } else { 0.0 };
        println!("deposit {}: wallet {a:+.6}, replay {b:+.6}, fees and tips {costs:.6}: unexplained {:+.6} SOL", n + 1, a + costs - b - rule::TX);
        assert!((a + costs - b - rule::TX).abs() < 0.0004, "what is left is under 0.1 % of the deposit");
        diffs.push(r["difference_pct"].as_f64().unwrap());
    }
    let sum: f64 = w.bot.records.iter().map(|r| r["wallet_sol"].as_f64().unwrap()).sum();
    assert!((sum - gain(&w)).abs() < 1e-9, "the ledger is the wallet");
    assert_eq!(w.wallet() as i64 - 2_600_000_000, w.bot.realized, "and the wallet is the ledger, to the lamport");
    let t = record::report(&d).unwrap(); println!("{t}");
    assert!(t.contains("Within 10 slots (2 seconds): 3 of 3") && t.contains("PASS"));
}
/// the senders of the small test: how many copies, and what they cost (the numbers BUILD.md prints)
#[test]
fn exits_only_through_the_costly_senders() {
    let mut w = World::new(Set { lim: Lim { exit_only: vec!["lane1".into()], ..small() }, ..set() });
    w.to_decision();
    let v = w.acts(); assert_eq!((v.len(), v[0].lane), (1, 0), "the entry does not use the costly sender");
    w.run(&v[0].raw);
    w.slots(3); w.swap(SOL, false); w.tick(); w.land(); w.op_leaves(false);
    let v = w.acts(); assert_eq!((v.len(), v.iter().filter(|o| o.lane == 1).count()), (6, 3), "the urgent exit does");
    let _ = Facts::default(); let _ = Story::default();
}
/// HE LEAVES WHILE THE PROGRAM IS DOWN, and other outsiders bigger than us are still inside, so that our share of the rest is small: the start must
/// see that his provider tokens are gone, leave at once and stop the test (nobody knows how late that exit is)
#[test]
fn he_left_while_we_were_down_and_others_stayed() {
    for he_left in [false, true] {
        let mut w = World::new(set());
        w.enter();
        w.slots(3); w.swap(SOL, false); w.tick(); w.land();
        // a stranger with forty times our deposit
        let k3 = pkof(&key(3)); let s = w.side.clone();
        let want = w.bot.pos[0].lp * 40;
        w.by(3, vec![build::create_ata_idempotent_ix(k3, k3, s.lp_mint, *TOKEN_2022), ix::deposit(&s, k3, want, 100 * SOL, OPC)]);
        assert_eq!(w.sim.tokens(&ata(&k3, &s.lp_mint, &TOKEN_2022)), want);
        let saved = w.bot.state();
        if he_left { w.op_leaves(false); }
        w.bot.acts.clear(); w.slots(50);
        let found = wait(live::recover(&arbx::rpc::Rpc::new(mock_node(&w)), &w.me, &live::known(&saved))).unwrap();
        assert_eq!((found.len(), found[0].left), (1, he_left));
        assert!((found[0].lp as f64) < 0.05 * found[0].st.sup as f64);
        let mut b = Bot::new(key(1), w.bot.lim.clone(), w.bot.lanes.clone(), eyes::Core::new(eyes::Cfg { hindsight: false, ..Default::default() }));
        b.bh = ([33; 32], w.now); b.last_msg = w.now; b.balance = Some(w.wallet());
        live::resume(&mut b, &saved);
        live::take_over(&mut b, found, &saved, w.now);
        w.bot = b;
        if !he_left { assert_eq!((w.bot.pos[0].phase, w.bot.trip.clone()), (Phase::Open, None)); continue; }
        assert_eq!(w.bot.pos[0].phase, Phase::Leaving);
        assert!(w.bot.trip.as_ref().unwrap().contains("not running"), "{:?}", w.bot.trip);
        let r = w.land(); assert!(r.iter().any(|x| x.0 == "out" && x.1.is_none()), "{r:?}");
        finish(&mut w); println!("he left while we were down: {:+.5} SOL | {:?}", gain(&w), w.bot.trip);
    }
}
/// the reviewer's own tests, as he wrote them but for the places marked LPBOT2
#[path = "review.rs"] mod review;
/// the review's 14 faults: those that show with the old program's own interface too (they fail on it), then those of the new parts
#[path = "faults.rs"] mod faults;
#[path = "proofs.rs"] mod proofs;
#[path = "review2.rs"] mod review2;
#[path = "second.rs"] mod second;
#[path = "book.rs"] mod book;
#[path = "review3.rs"] mod review3;
#[path = "third.rs"] mod third;
#[path = "review4.rs"] mod review4;
#[path = "fourth.rs"] mod fourth;
#[path = "review5.rs"] mod review5;
