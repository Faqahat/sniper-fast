// THE OWNER'S COMMANDS around a test: what the config says about the senders and what an exit costs, everything that can be checked before a
// start, one pool looked up on the chain. No key is opened, nothing is sent.
use crate::feed::{self, Msg};
use crate::live::{self, Live};
use crate::plan::{CU_IN, CU_OUT, CU_SELL, CU_SWEEP, CU_WD};
use crate::watch::{self, now_ns};
use crate::{facts, Args};
use anyhow::{bail, Context, Result};
use arbx::config::SendPath;
use arbx::tx::{b58, Pk};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn load(a: &Args) -> Result<(watch::File, Live)> {
    let f = watch::load(&a.need("--config")?)?;
    let l: Live = f.live.clone().context("no [live] section in the config")?.try_into().context("[live]")?;
    Ok((f, l))
}
/// the network's fee of one transaction, lamports
pub fn fee(cu: u32, price: u64) -> u64 { 5_000 + (cu as u64 * price).div_ceil(1_000_000) }
/// the price of a wave, micro-lamports per compute unit (bot.rs `pay`)
fn price(l: &Live, wave: usize, urgent: bool) -> u64 {
    let d = crate::bot::Lim::default();
    let (c, u, m) = (l.cu_price.unwrap_or(d.cu_price), l.cu_urgent.unwrap_or(d.cu_urgent), l.cu_price_max.unwrap_or(d.cu_price_max));
    (if urgent { u.max(c) } else { c } * [1, 3, 6, 10][wave.min(3)]).min(m.max(c))
}
fn sol(l: u64) -> f64 { l as f64 / 1e9 }
/// what an exit costs in lamports: (every copy of the first `waves` waves lands and fails, one joint exit of the last wave lands and pays the
/// highest tip while every other copy fails)
pub fn exit_cost(l: &Live, sends: &[&SendPath], waves: usize, urgent: bool) -> (u64, u64) {
    let (mut failed, mut landed) = (0, 0);
    for w in 0..waves {
        let p = price(l, w, urgent);
        let three = urgent || w > 0;
        let some: Vec<&&SendPath> = sends.iter().filter(|s| three || !l.exit_only.contains(&s.name)).collect();
        let all = fee(CU_OUT, p) + if three { fee(CU_WD, p) + fee(CU_SELL, p) } else { 0 };
        failed += all * some.len() as u64;
        if w + 1 == waves { landed = failed + some.iter().map(|s| s.tip_lamports).max().unwrap_or(0) * [1, 2, 3, 4][w.min(3)]; }
    }
    (failed, landed)
}
pub fn lanes(a: &Args) -> Result<()> { let (_, l) = load(a)?; print!("{}", lanes_text(&l)); Ok(()) }
pub fn lanes_text(l: &Live) -> String {
    let mut o = Vec::new();
    let on: Vec<&SendPath> = l.sends.iter().filter(|s| s.enabled).collect();
    o.push(format!("SENDERS: {} switched on in the config, {} of them for entries too", on.len(), on.iter().filter(|s| !l.exit_only.contains(&s.name)).count()));
    for s in &l.sends {
        // the names of the variables only, never what is in them
        let mut vars: Vec<String> = s.token_env.iter().chain(s.jito_auth_env.iter()).cloned().collect();
        let mut rest = s.url.as_str();
        while let Some(i) = rest.find("${") { let Some(j) = rest[i..].find('}') else { break }; vars.push(rest[i + 2..i + j].to_string()); rest = &rest[i + j + 1..]; }
        let missing: Vec<&String> = vars.iter().filter(|v| std::env::var(v).map_or(true, |x| x.trim().is_empty())).collect();
        let kind = serde_json::to_value(s.kind).ok().and_then(|k| k.as_str().map(String::from)).unwrap_or_default();
        o.push(format!("  {:16} {:14} tip {:.6} SOL (its least {:.6}){}{}{}{}", s.name, kind, sol(s.tip_lamports), sol(s.kind.min_tip()), if s.enabled { "" } else { " | OFF" }, if l.exit_only.contains(&s.name) { " | only urgent exits" } else { "" },
            s.max_per_sec.map_or(String::new(), |n| format!(" | at most {n} a second{}", if n < 8 { ": it takes only a part of the copies (3 a wave, a wave every 0.4 s)" } else { "" })), if missing.is_empty() { String::new() } else { format!(" | NOT USABLE HERE: {} not set", missing.iter().map(|m| m.as_str()).collect::<Vec<_>>().join(", ")) }));
        if s.tip_lamports < s.kind.min_tip() && s.enabled { o.push(format!("      its tip is under the sender's minimum: it will not deliver")); }
    }
    let calm = on.iter().filter(|s| !l.exit_only.contains(&s.name)).count();
    let n = on.len();
    o.push(String::new());
    o.push("COPIES".into());
    o.push(format!("  entry: {calm} copies a try (one per sender), at most {} tries", l.tries_in.unwrap_or(3)));
    o.push(format!("  urgent exit (the operator left, the coin falls, the stream is dead): {} copies in every wave, a wave every {} ms: per sender the joint exit, the withdrawal alone, the sale alone", 3 * n, l.retry_ms.unwrap_or(400)));
    o.push(format!("  calm exit (10 quiet minutes, you stop it): {calm} copies in the first wave, then {} a wave", 3 * n));
    o.push(String::new());
    o.push("FEES (network fee + highest tip; a transaction that fails pays its fee and no tip)".into());
    let p = price(l, 0, false);
    let tip = on.iter().filter(|s| !l.exit_only.contains(&s.name)).map(|s| s.tip_lamports).max().unwrap_or(0);
    let entry = fee(CU_IN, p) * calm as u64;
    o.push(format!("  entry, one try: nothing lands well {:.6} SOL, one lands {:.6} SOL", sol(entry), sol(entry + tip)));
    for w in 1..=4 { let (f, g) = exit_cost(l, &on, w, true); o.push(format!("  urgent exit over {w} wave(s): all {} copies fail {:.6} SOL; one lands in wave {w} {:.6} SOL", 3 * n * w, sol(f), sol(g))); }
    let (f, g) = exit_cost(l, &on, 1, false);
    o.push(format!("  calm exit, one wave: all fail {:.6} SOL; one lands {:.6} SOL", sol(f), sol(g)));
    let rest = fee(CU_SELL, price(l, 0, true)) * calm as u64 + tip;
    let whole = entry + tip + exit_cost(l, &on, 1, true).1 + rest + fee(CU_SWEEP, p);
    o.push(format!("  A WHOLE DEPOSIT, in and out at the first try, with the sale of the last coins and the closing of the accounts: at most {:.6} SOL", sol(whole)));
    if let Some(d) = l.deposit_sol { o.push(format!("  that is {:.2} % of a deposit of {d} SOL (the replay counts 0.0006 SOL; 0.5 % of difference is allowed in the test)", 100.0 * sol(whole) / d)); }
    o.join("\n") + "\n"
}

/// `lpbot check`: the owner runs it before every start
pub fn check(a: &Args) -> Result<()> {
    let (f, l) = load(a)?;
    let mut bad = 0;
    let mut say = |ok: bool, t: String| { if !ok { bad += 1; } println!("{} {t}", if ok { "  ok  " } else { " FAIL " }); };
    match live::limits(&l, l.max_total_sol.unwrap_or(0.0)) {
        Ok(k) => say(true, format!("limits: {} SOL a deposit, {} SOL in all, {} at once, {} deposits, stop at -{} SOL, at an exit over {} slots, at a deposit {} % down, {} SOL stay in the wallet. Older coins: {}", sol(k.a), sol(k.total), k.max_open, k.max_deposits, sol(k.loss_cap), k.max_exit_slots, 100.0 * k.max_drop, sol(k.keep), if l.allow_old_coins { "yes" } else { "no" })),
        Err(e) => say(false, format!("limits: {e:#}")),
    }
    let me: Option<Pk> = bs58::decode(&l.wallet).into_vec().ok().and_then(|w| w.try_into().ok());
    say(me.is_some(), format!("wallet address {}", l.wallet));
    say(std::path::Path::new(&l.wallet_keystore).is_file(), format!("wallet file {} is there (not opened)", l.wallet_keystore));
    let stop = l.stop_file.clone().unwrap_or_else(|| "LPBOT_STOP".into());
    say(!std::path::Path::new(&stop).exists(), format!("no stop file at {stop}"));
    say(l.rpc_backup_url.as_ref().is_some_and(|x| !x.is_empty()), "a second node (rpc_backup_url): without one nobody confirms an exit when the first node dies with the stream".into());
    let on = f.feeds.iter().filter(|x| x.enabled).count();
    say(on > 0, format!("{on} stream(s) switched on{}", if on == 1 { ". One company only: when it dies the program leaves every deposit after 3 seconds" } else { "" }));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    // the node(s), one by one
    for (n, u) in [("node", Some(l.rpc_url.clone())), ("second node", l.rpc_backup_url.clone().filter(|u| !u.is_empty()))] {
        let Some(u) = u else { continue };
        let r = live::rpc(&Live { rpc_url: u, rpc_backup_url: None, ..l.clone() });
        let Ok(rpc) = r else { say(false, format!("{n}: its address names a variable that is not set")); continue };
        let t = Instant::now();
        match rt.block_on(rpc.slot()) { Ok(s) => say(s > 0, format!("{n} answers in {} ms, slot {s}", t.elapsed().as_millis())), Err(e) => { say(false, format!("{n}: {}", arbx::rpc::scrub(&format!("{e:#}")))); continue } }
        match rt.block_on(live::programs(&rpc)) { Ok(v) if v.is_empty() => say(true, format!("{n}: PumpSwap and its fee program are the tested versions")), Ok(v) => say(false, format!("{n}: {}", v.join("; "))), Err(_) => say(false, format!("{n}: the programs' versions cannot be read")) }
        // the calls the record and the confirmation need
        let w = me.unwrap_or([0; 32]);
        for (m, p) in [("getSignaturesForAddress", json!([b58(&w), {"limit": 1}])), ("getSignatureStatuses", json!([["1111111111111111111111111111111111111111111111111111111111111111"]])), ("getTokenAccountsByOwner", json!([b58(&w), {"programId": b58(&arbx::pda::TOKEN_2022)}, {"encoding": "base64"}]))] {
            let r = rt.block_on(rpc.call(m, p));
            say(r.is_ok(), format!("{n} answers {m}{}", r.err().map_or(String::new(), |e| format!(": {}", arbx::rpc::scrub(&format!("{e:#}"))))));
        }
        if let (Some(w), "node") = (me, n) {
            match rt.block_on(rpc.call("getBalance", json!([b58(&w)]))) {
                Ok(v) => { let b = sol(v["value"].as_u64().unwrap_or(0)); let need = l.max_total_sol.unwrap_or(0.0) + l.keep_sol.unwrap_or(0.02 * l.max_open.unwrap_or(1) as f64); say(b >= need, format!("the wallet holds {b:.4} SOL (all deposits at once and the reserve need {need:.3})")); if b > need * 1.5 { say(false, format!("the wallet holds much more than the test needs: put only about {need:.2} SOL there")); } }
                Err(_) => say(false, "the wallet's balance cannot be read".into()),
            }
            match rt.block_on(live::recover(&rpc, &w, &[])) { Ok(v) => say(true, format!("open deposits in the wallet: {}", v.len())), Err(e) => say(false, format!("the wallet's token accounts: {}", arbx::rpc::scrub(&format!("{e:#}")))) }
        }
    }
    // the senders are opened (connections, keys of their own), nothing is sent
    match rt.block_on(arbx::send::Paths::new(&l.sends, arbx::send::PathsOpts { queue_ms: 0, payer: me }, arbx::rec::Rec::off(), true)) {
        Ok((p, notes)) => { say(p.list.len() >= 2, format!("{} sender(s) can be used: {}", p.list.len(), p.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", "))); for n in notes { println!("       {}", arbx::rpc::scrub(&n)); } }
        Err(e) => say(false, format!("senders: {}", arbx::rpc::scrub(&format!("{e:#}")))),
    }
    print!("\n{}\n", lanes_text(&l));
    // the streams: ten seconds each brings PumpSwap or not
    let end = Arc::new(AtomicBool::new(false));
    let (tx, rx) = crossbeam_channel::unbounded::<Msg>();
    let sh = feed::start(&f.feeds, None, end.clone(), tx);
    let secs: u64 = a.num("--secs", 10)?;
    let t = Instant::now();
    let mut n = 0u64;
    while t.elapsed() < Duration::from_secs(secs) { if rx.recv_timeout(Duration::from_millis(100)).is_ok() { n += 1; } }
    end.store(true, Relaxed);
    for s in &sh { let age = now_ns().saturating_sub(s.last_rx.load(Relaxed)) / 1_000_000; let k = s.rx.load(Relaxed); say(k > 0 && age < 3_000, format!("stream {}: {k} transactions in {secs} s{}", s.name, Some(s.last_err.lock().unwrap_or_else(|x| x.into_inner()).clone()).filter(|e| !e.is_empty()).map_or(String::new(), |e| format!(", last error: {e}")))); }
    println!("       {n} transactions in all");
    println!("\n{}", if bad == 0 { "EVERYTHING IS READY. Nothing was sent, no key was opened." } else { "NOT READY: look at the lines with FAIL." });
    if bad > 0 { bail!("{bad} check(s) failed"); }
    Ok(())
}

/// one side pool as the chain has it: what the program would say before an entry
pub fn pool(a: &Args) -> Result<()> {
    let k = |s: &str| -> Result<Pk> { bs58::decode(s).into_vec()?.try_into().ok().with_context(|| format!("{s} is not an address")) };
    let p = k(a.0.iter().skip(1).find(|x| x.len() >= 32 && !x.contains(['/', '.', ':'])).context("which pool?")?)?;
    let rpc = match a.get("--rpc") { Some(u) => arbx::rpc::Rpc::new(u), None => { let (f, l) = load(a)?; let _ = f; live::rpc(&l)? } };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let acc = |a: Option<arbx::rpc::Account>| -> facts::Acc { a.map(|a| (a.owner, a.data)) };
    let (_, v) = rt.block_on(rpc.accounts(&[p]))?;
    let q = facts::pool(&v.into_iter().next().flatten().map(|a| (a.owner, a.data))).context("no PumpSwap pool at this address")?;
    if q.base != *arbx::gd::WSOL { bail!("not a pool with SOL as its base side: this program never enters it"); }
    let ks = facts::keys(&p, &q.quote);
    let (slot, v) = rt.block_on(rpc.accounts(&ks))?;
    // --save FILE: the accounts themselves, for a test
    if let Some(f) = a.get("--save") { use base64::Engine as _; let e = |d: &[u8]| base64::engine::general_purpose::STANDARD.encode(d); std::fs::write(f, serde_json::to_string(&json!({"pool": b58(&p), "coin": b58(&q.quote), "slot": slot, "accounts": v.iter().map(|a| a.as_ref().map(|a| json!([b58(&a.owner), e(&a.data)]))).collect::<Vec<_>>()}))?)?; }
    let f = facts::judge_at(&p, &q.quote, &v.into_iter().map(acc).collect::<Vec<_>>(), slot);
    println!("side pool {} (coin {}, opened by {}), slot {slot}", b58(&p), b58(&q.quote), b58(&q.creator));
    if let Some(s) = f.side { println!("  holds {:.3} SOL and {:.0} coins, price {:.3e} SOL", s.base as f64 / 1e9, s.eff() as f64 / 1e6, s.side_price()); }
    if let Some(n) = f.norm { println!("  the coin's normal pool {} holds {:.1} SOL, price {:.3e} SOL", b58(&arbx::gd::canonical_pool(&q.quote)), n.sol(), n.price()); }
    if f.no.is_empty() { println!("  nothing in the accounts speaks against an entry (the rule itself needs the pool's first five minutes)"); } else { for n in &f.no { println!("  AGAINST AN ENTRY: {n}"); } }
    Ok(())
}
