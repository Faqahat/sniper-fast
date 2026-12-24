// THE OWNER'S COMMANDS around a test: what the config says about the senders and what an exit costs, everything that can be checked before a
// start, one pool looked up on the chain. None of them opens a key or sends anything, but for the last one: `send_back` (the SOL back to the owner).
use crate::feed::{self, Msg};
use crate::live::{self, Live};
use crate::node::{self, Nodes};
use crate::plan::{CU_IN, CU_OUT, CU_SELL, CU_SWEEP, CU_WD};
use crate::watch::{self, now_ns};
use crate::{facts, pen, Args};
use anyhow::{bail, Context, Result};
use arbx::config::SendPath;
use arbx::rpc::scrub;
use arbx::tx::{b58, Pk};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn load(a: &Args) -> Result<(watch::File, Live)> {
    let f = watch::load(&a.need("--config")?)?;
    let l: Live = watch::section(&f)?;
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

/// what the ledger in DIR still names as open (nothing without --out, and nothing when it cannot be read)
fn ledger(a: &Args) -> Vec<(Pk, Pk)> { a.get("--out").and_then(|d| std::fs::read_to_string(std::path::Path::new(&d).join("ledger.json")).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map_or(Vec::new(), |v| live::known(&v)) }
/// the words of the example config that the owner has to replace
fn unfilled(v: &str) -> bool { v.contains("/PATH/TO/") || v.starts_with("ADDRESS OF") || v.contains("ANOTHER-COMPANY") }

/// `lpbot check`: the owner runs it before every start, and after a crash
pub fn check(a: &Args) -> Result<()> {
    let (f, l) = load(a)?;
    // `bad`: every FAIL; `block`: those without which a start is not possible at all
    let (mut bad, mut block) = (0, Vec::<String>::new());
    let mut say = |ok: bool, must: bool, t: String| { if !ok { bad += 1; if must { block.push(t.clone()); } } println!("{} {t}", if ok { "  ok  " } else { " FAIL " }); };
    match live::limits(&l, l.max_total_sol.unwrap_or(0.0)) {
        Ok(k) => say(true, true, format!("limits: {} SOL a deposit, {} SOL in all, {} at once, {} deposits, stop at -{} SOL, at an exit over {} slots, at a deposit {} % down, {} SOL stay in the wallet. Older coins: {}", sol(k.a), sol(k.total), k.max_open, k.max_deposits, sol(k.loss_cap), k.max_exit_slots, 100.0 * k.max_drop, sol(k.keep), if l.allow_old_coins { "yes" } else { "no" })),
        Err(e) => say(false, true, format!("limits: {e:#}")),
    }
    let me: Option<Pk> = bs58::decode(&l.wallet).into_vec().ok().and_then(|w| w.try_into().ok());
    say(me.is_some(), true, format!("wallet address {}", l.wallet));
    say(std::path::Path::new(&l.wallet_keystore).is_file(), true, format!("wallet file {} is there (not opened)", l.wallet_keystore));
    let stop = l.stop_file.clone().unwrap_or_else(|| "LPBOT_STOP".into());
    let home = std::path::Path::new(&stop).parent().is_none_or(|d| d.as_os_str().is_empty() || d.is_dir());
    if unfilled(&stop) { say(false, false, format!("stop_file is still {stop}: write a real place there, or nothing can stop the program from outside")); }
    else if !home { say(false, false, format!("stop_file {stop}: its folder does not exist, the file could never be made")); }
    else { say(!std::path::Path::new(&stop).exists(), false, format!("no stop file at {stop}")); }
    let running = me.is_some_and(|_| pen::only(&l.wallet).is_err());
    say(l.rpc_backup_url.as_ref().is_some_and(|x| !x.is_empty()), false, "a second node (rpc_backup_url): without one nobody confirms an exit when the first node dies with the stream".into());
    let on = f.feeds.iter().filter(|x| x.enabled).count();
    say(on > 0, true, format!("{on} stream(s) switched on{}", if on == 1 { ". One company only: when it dies the program leaves every deposit after 3 seconds" } else { "" }));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    // the node(s), one by one
    let nodes = match live::nodes(&l) { Ok(n) => n, Err(e) => { say(false, true, format!("{e:#}")); Nodes::new(Vec::new()) } };
    let (mut up, mut slots) = (0, Vec::new());
    for i in 0..nodes.len() {
        let (n, rpc) = (["node", "second node"][i.min(1)], nodes.one(i));
        let t = Instant::now();
        let s = match rt.block_on(rpc.slot()) { Ok(s) => { say(s > 0, false, format!("{n} answers in {} ms, slot {s}", t.elapsed().as_millis())); s } Err(e) => { say(false, false, format!("{n}: {}", scrub(&format!("{e:#}")))); continue } };
        if rt.block_on(nodes.foreign(i)) == Some(true) { say(false, true, format!("{n} is not a node of Solana's main network")); continue; }
        // a node that hangs answers too, always with the same old slot
        std::thread::sleep(Duration::from_millis(1500));
        let s2 = rt.block_on(rpc.slot()).unwrap_or(0);
        say(s2 > s, false, format!("{n} keeps up: {} slots in 1.5 seconds", s2.saturating_sub(s)));
        nodes.saw(i, s2); slots.push((Instant::now(), s2)); up += 1;
        match rt.block_on(live::programs(&rpc)) { Ok(v) if v.is_empty() => say(true, false, format!("{n}: PumpSwap and its fee program are the tested versions")), Ok(v) => say(false, false, format!("{n}: {}", v.join("; "))), Err(_) => say(false, false, format!("{n}: the programs' versions cannot be read")) }
        match rt.block_on(live::buybacks(&rpc)) { Some(_) => say(true, false, format!("{n}: PumpSwap's buy-back wallets can be read")), None => say(false, false, format!("{n}: PumpSwap's buy-back wallets cannot be read (the ones of December 2026 are used)")) }
        // the calls the record and the confirmation need
        let w = me.unwrap_or([0; 32]);
        for (m, p) in [("getSignaturesForAddress", json!([b58(&w), {"limit": 1}])), ("getSignatureStatuses", json!([["1111111111111111111111111111111111111111111111111111111111111111"], {"searchTransactionHistory": true}])), ("getTokenAccountsByOwner", json!([b58(&w), {"programId": b58(&arbx::pda::TOKEN_2022)}, {"encoding": "base64"}]))] {
            let r = rt.block_on(rpc.call(m, p));
            say(r.is_ok(), false, format!("{n} answers {m}{}", r.err().map_or(String::new(), |e| format!(": {}", scrub(&format!("{e:#}"))))));
        }
    }
    if nodes.len() > 0 && up == 0 { say(false, true, "no node answers: without one nothing can be sent".into()); }
    if let [(t0, a), (t1, b)] = slots[..] { let want = a as f64 + (t1 - t0).as_secs_f64() / 0.216; let d = b as f64 - want; say(d.abs() < 40.0, false, format!("the two nodes stand at the same slot{}", if d.abs() < 40.0 { String::new() } else { format!(": NO, the {} one is about {:.0} slots behind", if d < 0.0 { "second" } else { "first" }, d.abs()) })); }
    // WHAT LIES IN THE WALLET. A deposit that is open changes everything: then the start is urgent, and no FAIL about money or a stream forbids it
    let (mut open, mut unknown) = (0, None::<String>);
    if let (Some(w), true) = (me, up > 0) {
        let had = ledger(a);
        match rt.block_on(live::word(&nodes, &w, &had, true)) {
            Ok(x) => { open = x.found.len(); if open > 0 { say(true, false, format!("OPEN DEPOSITS IN THE WALLET: {open} ({})", x.found.iter().map(|f| b58(&f.side.pool)).collect::<Vec<_>>().join(", "))); } else if let Some(d) = x.doubt { say(false, false, format!("nobody can say whether a deposit is open: {d}")); unknown = Some(d); } else { say(true, false, "no deposit is open in the wallet".into()); } }
            Err(e) => { let d = scrub(&format!("{e:#}")); say(false, false, format!("the wallet's token accounts: {d}")); unknown = Some(d); }
        }
        match rt.block_on(nodes.rpc().call("getBalance", json!([b58(&w)]))) {
            Ok(v) => {
                let b = sol(v["value"].as_u64().unwrap_or(0));
                let (dep, keep, most) = (l.deposit_sol.unwrap_or(0.0), l.keep_sol.unwrap_or(0.02 * l.max_open.unwrap_or(1) as f64), l.max_open.unwrap_or(1));
                let need = l.max_total_sol.unwrap_or(0.0) + keep;
                let k = if dep > 0.0 { (((b - keep) / dep + 1e-9).max(0.0) as usize).min(most) } else { 0 };
                // the rest of the money is in the pools: that is no fault
                if open > 0 || running { say(true, false, format!("the wallet holds {b:.4} SOL besides what is in the pools; the way out costs about 0.005 SOL a deposit")); }
                else { say(k > 0, false, format!("the wallet holds {b:.4} SOL: {}", if k == 0 { format!("not enough for one deposit of {dep} and the {keep} that stay for the exits") } else if k < most { format!("enough for {k} deposit(s) at once, {need:.2} SOL would be enough for all {most}. It works, only with fewer at a time") } else { format!("enough for {most} deposits at once") })); }
                if b > need * 1.5 { say(open > 0 || running, false, format!("the wallet holds much more than the test needs ({need:.2} SOL): what is in there can be lost with it")); }
            }
            Err(_) => say(false, false, "the wallet's balance cannot be read".into()),
        }
    }
    let mut broken = false;
    if let Some(d) = a.get("--out") {
        let p = std::path::Path::new(&d);
        if let Ok(s) = std::fs::read_to_string(p.join(crate::record::STOPPED)) { println!("       {d} was stopped for good ({}): a start only leaves what is open", s.lines().next().unwrap_or("?")); }
        if p.join("ledger.json").exists() && std::fs::read_to_string(p.join("ledger.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).is_none() { broken = true; say(false, false, format!("{d}/ledger.json is broken: this test is over (START.md, step 6)")); }
    }
    // the senders are opened (connections, keys of their own), nothing is sent
    match rt.block_on(arbx::send::Paths::new(&l.sends, arbx::send::PathsOpts { queue_ms: 0, payer: me }, arbx::rec::Rec::off(), true)) {
        Ok((p, notes)) => { say(p.list.len() >= 2, p.list.is_empty(), format!("{} sender(s) can be used: {}", p.list.len(), p.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", "))); for n in notes { println!("       {}", scrub(&n)); } }
        Err(e) => say(false, true, format!("senders: {}", scrub(&format!("{e:#}")))),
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
    for s in &sh { let age = now_ns().saturating_sub(s.last_rx.load(Relaxed)) / 1_000_000; let k = s.rx.load(Relaxed); say(k > 0 && age < 3_000, false, format!("stream {}: {k} transactions in {secs} s{}", s.name, Some(s.last_err.lock().unwrap_or_else(|x| x.into_inner()).clone()).filter(|e| !e.is_empty()).map_or(String::new(), |e| format!(", last error: {e}")))); }
    println!("       {n} transactions in all");
    println!();
    if running { println!("THE PROGRAM IS RUNNING with this wallet{}. Do not start a second one. Nothing was sent, no key was opened.", if open > 0 { format!(", {open} deposit(s) are open") } else { String::new() }); return Ok(()); }
    if open > 0 {
        println!("START NOW, A DEPOSIT IS OPEN: {open} deposit(s) are in the pools and NOBODY IS WATCHING THEM.");
        if block.is_empty() { println!("{} {}The program finds the deposit by itself and leaves when it must.", if broken { format!("The ledger is broken, so: make the stop file {stop}, then start with a NEW folder (--out ANOTHER_FOLDER --new-test, START.md, step 6).") } else { "Start with the same folder as before (START.md, step 3, the line without --new-test).".into() }, if bad > 0 { "The lines with FAIL above do not forbid this start. " } else { "" }); return Ok(()); }
        println!("First repair what makes a start impossible, at once: {}", block.join(" | "));
        bail!("a deposit is open and the program cannot be started yet");
    }
    if let Some(d) = unknown { println!("IT IS NOT KNOWN WHETHER A DEPOSIT IS OPEN ({d}). If the program did not say \"ended\" the last time, START NOW with the same folder: it looks by itself and only ends when it is sure."); bail!("{bad} check(s) failed"); }
    println!("{}", if bad == 0 { "EVERYTHING IS READY. No deposit is open. Nothing was sent, no key was opened." } else { "NOT READY: look at the lines with FAIL. No deposit is open." });
    if bad > 0 { bail!("{bad} check(s) failed"); }
    Ok(())
}

// ----------------------------------------------------------------------------------------------------------------- the SOL back to the owner
/// the compute units of the transfer and what each may cost (micro-lamports): 0.00001 SOL in all
const BACK: (u32, u64) = (1_000, 5_000_000);
pub const BACK_FEE: u64 = 10_000;
/// everything the wallet holds but the fee, to one address: the only transfer this program knows
pub fn back_tx(key: &ed25519_dalek::SigningKey, to: Pk, balance: u64, bh: [u8; 32]) -> Result<(u64, Vec<u8>)> {
    let me = *key.verifying_key().as_bytes();
    let out = balance.checked_sub(BACK_FEE).filter(|o| *o > 0).context("there is nothing to send")?;
    let m = arbx::build::compile_v0(me, &[arbx::build::cu_limit_ix(BACK.0), arbx::build::cu_price_ix(BACK.1), arbx::build::transfer_ix(me, to, out)], bh, &[], &[]).map_err(|e| anyhow::anyhow!(e))?;
    Ok((out, arbx::build::sign(&m, key)))
}
/// is this an address the owner can have? What speaks against it
pub fn back_to(me: &Pk, to: &str) -> Result<Pk> {
    let k: Pk = bs58::decode(to.trim()).into_vec().ok().and_then(|w| w.try_into().ok()).with_context(|| format!("\"{to}\" is not an address"))?;
    if k == *me { bail!("that is the test's own wallet"); }
    if k == [0; 32] || ed25519_dalek::VerifyingKey::from_bytes(&k).is_err() { bail!("{to} is not a wallet: nobody can have a key for it"); }
    Ok(k)
}
/// WHAT MUST BE OUT FIRST: every reason why the SOL must not go yet. `coins`: leftover coins may stay where they are
pub async fn back_no(n: &Nodes, me: &Pk, known: &[(Pk, Pk)], coins: bool) -> Result<(u64, Vec<String>)> {
    let (mut no, mut notes) = (Vec::new(), Vec::new());
    let w = live::word(n, me, known, true).await?;
    if let Some(d) = &w.doubt { no.push(format!("nobody can say whether a deposit is open ({d}). Try again when all nodes answer")); }
    for f in &w.found { no.push(if f.lp > 0 { format!("a deposit is open in pool {}. START THE PROGRAM: it finds it and leaves", b58(&f.side.pool)) } else { format!("the coins of pool {} are not sold yet. START THE PROGRAM: it sells them", b58(&f.side.pool)) }); }
    // coins of value that lie there: a sale that never went through, or somebody's gift
    let (_, have) = live::holdings(&n.rpc(), me).await?;
    let mine: Vec<Pk> = w.found.iter().flat_map(|f| [f.coin, f.side.lp_mint]).collect();
    for (mint, amount) in have.into_iter().filter(|h| !mine.contains(&h.0)) {
        let p = crate::ix::Pool::normal(mint);
        let (_, a) = n.rpc().accounts(&[p.pool, p.base_vault, p.quote_vault]).await?;
        let a: Vec<facts::Acc> = a.into_iter().map(|a| a.map(|a| (a.owner, a.data))).collect();
        let worth = facts::pool(&a[0]).and_then(|q| facts::state(&q, &a[1], &a[2], (20, 5, 5))).and_then(|s| arbx::gd::PoolSt { base: s.base, quote: s.quote, vq: s.virt.max(0) as u64, lp: s.lp, proto: s.proto, cr: s.cr }.sell_out(amount)).unwrap_or(0);
        if worth > 1_000_000 { let t = format!("coins worth about {:.4} SOL lie in the wallet ({})", sol(worth), b58(&mint)); if coins { notes.push(format!("{t}: they stay there")); } else { no.push(format!("{t}. The program sells what it bought itself; add --leave-coins to leave them behind")); } }
    }
    for t in notes { println!("  {t}"); }
    // the balance as every node has it: money that is still moving is not sent
    let mut b = Vec::new();
    for i in 0..n.len() { b.push(n.one(i).call("getBalance", json!([b58(me), {"commitment": "confirmed"}])).await?["value"].as_u64().context("no balance in the answer")?); }
    if b.iter().any(|x| *x != b[0]) { no.push("the nodes do not agree on the balance: something is still moving, try again in a minute".into()); }
    Ok((b[0], no))
}
/// `lpbot send-back --to ADDRESS`: the test is over, its SOL goes back to the owner. One transfer, only with everything out, only after he typed the
/// address a second time and the passphrase. The key stays in this process and is never shown or written
pub fn send_back(a: &Args) -> Result<()> {
    let (_, l) = load(a)?;
    let me: Pk = bs58::decode(&l.wallet).into_vec().ok().and_then(|w| w.try_into().ok()).with_context(|| format!("[live] wallet \"{}\" is not an address", l.wallet))?;
    let to = back_to(&me, &a.need("--to")?)?;
    let _wallet = pen::only(&l.wallet).context("nothing is sent")?;
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let nodes = live::nodes(&l)?;
    for i in 0..nodes.len() { if rt.block_on(nodes.foreign(i)) == Some(true) { bail!("{} is not a node of Solana's main network", nodes.names[i]); } }
    let known = ledger(a);
    let look = || rt.block_on(back_no(&nodes, &me, &known, a.has("--leave-coins"))).map_err(|e| anyhow::anyhow!("nothing is sent: {}", scrub(&format!("{e:#}"))));
    let (balance, no) = look()?;
    if !no.is_empty() { for n in &no { println!("  NOT YET: {n}"); } bail!("nothing is sent"); }
    if balance <= BACK_FEE { bail!("nothing is sent: the wallet holds {:.9} SOL", sol(balance)); }
    let (_, there) = rt.block_on(nodes.rpc().accounts(&[to])).map_err(|e| anyhow::anyhow!("nothing is sent: {}", scrub(&format!("{e:#}"))))?;
    match there.into_iter().next().flatten() {
        Some(x) if x.owner != [0; 32] || !x.data.is_empty() => bail!("nothing is sent: {} is not a wallet, it belongs to the program {}", b58(&to), b58(&x.owner)),
        Some(_) => {}
        None => println!("  LOOK TWICE: the address {} has never been used, or is empty now.", b58(&to)),
    }
    println!("SEND EVERYTHING BACK\n  from   {}\n  to     {}\n  amount {:.9} SOL (all of {:.9} but the fee of {:.6})", l.wallet, b58(&to), sol(balance - BACK_FEE), sol(balance), sol(BACK_FEE));
    let again = arbx::wallet::prompt_visible("Type the address again (anything else = nothing is sent): ").context("nothing is sent")?;
    if again.trim() != b58(&to) { bail!("nothing is sent: that is not the same address"); }
    arbx::wallet::harden_process();
    let key = {
        let blob = std::fs::read_to_string(&l.wallet_keystore).with_context(|| format!("reading {}", l.wallet_keystore))?;
        let pass = arbx::wallet::read_pass()?;
        arbx::wallet::keypair(&arbx::wallet::decrypt(&blob, pass.as_bytes())?)?
    };
    if me != *key.verifying_key().as_bytes() { bail!("nothing is sent: {} holds {}, but [live] wallet is {}", l.wallet_keystore, b58(key.verifying_key().as_bytes()), l.wallet); }
    // he took his time to type: everything once more
    let (now, no) = look()?;
    if !no.is_empty() || now != balance { bail!("nothing is sent: the wallet has changed in the meantime ({:.9} SOL now{}). Run it again", sol(now), no.iter().map(|n| format!(", {n}")).collect::<String>()); }
    let (bh, last) = rt.block_on(nodes.rpc().latest_blockhash()).map_err(|e| anyhow::anyhow!("nothing is sent: {}", scrub(&format!("{e:#}"))))?;
    let (out, raw) = back_tx(&key, to, balance, bh)?;
    drop(key);
    rt.block_on(deliver(&nodes, &raw, last))?;
    println!("DONE: {:.9} SOL are at {}. Transaction {}", sol(out), b58(&to), bs58::encode(&raw[1..65]).into_string());
    Ok(())
}
/// one signed transaction to every node, the same one every two seconds, until its block is confirmed or it can never land any more (`last`: the last
/// block height that takes it). It is the same transaction every time: it cannot pay twice
async fn deliver(n: &Nodes, raw: &[u8], last: u64) -> Result<()> {
    use base64::Engine as _;
    let sig: [u8; 64] = raw[1..65].try_into().unwrap();
    let (text, name, t) = (base64::engine::general_purpose::STANDARD.encode(raw), bs58::encode(sig).into_string(), Instant::now());
    println!("  sent, waiting for the chain: {name}");
    loop {
        let mut why = String::new();
        for i in 0..n.len() { if let Err(e) = n.one(i).call("sendTransaction", json!([text, {"encoding": "base64", "skipPreflight": true, "maxRetries": 0}])).await { why = scrub(&format!("{e:#}")); } }
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            for i in 0..n.len() { for l in node::landed(&n.one(i), &[sig], true).await.unwrap_or_default() { if l.sure { if l.ok { return Ok(()); } bail!("the chain refused the transfer {name}: nothing was sent"); } } }
        }
        // the chain's block height is past the last one that takes it, on every node, and nobody knows it
        let mut over = 0;
        for i in 0..n.len() { if n.one(i).call("getBlockHeight", json!([{"commitment": "finalized"}])).await.ok().and_then(|h| h.as_u64()).is_some_and(|h| h > last) { over += 1; } }
        if over == n.len() { bail!("the transfer did not land and cannot land any more: nothing was sent. Run it again"); }
        if t.elapsed() > Duration::from_secs(300) { bail!("it is not known whether the transfer {name} landed{}: look at the balance before you run it again", if why.is_empty() { String::new() } else { format!(" ({why})") }); }
    }
}

/// one side pool as the chain has it: what the program would say before an entry
pub fn pool(a: &Args) -> Result<()> {
    let k = |s: &str| -> Result<Pk> { bs58::decode(s).into_vec()?.try_into().ok().with_context(|| format!("{s} is not an address")) };
    let p = k(a.0.iter().skip(1).find(|x| x.len() >= 32 && !x.contains(['/', '.', ':'])).context("which pool?")?)?;
    let rpc = match a.get("--rpc") { Some(u) => arbx::rpc::Rpc::new(u), None => { let (f, l) = load(a)?; let _ = f; live::rpc(&l)? } };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let (_, v) = rt.block_on(rpc.accounts(&[p]))?;
    let q = facts::pool(&v.into_iter().next().flatten().map(|a| (a.owner, a.data))).context("no PumpSwap pool at this address")?;
    if q.base != *arbx::gd::WSOL { bail!("not a pool with SOL as its base side: this program never enters it"); }
    let (slot, v, f) = rt.block_on(live::read_facts(&rpc, &p, &q.quote, crate::ix::buybacks()))?;
    // --save FILE: the accounts themselves, for a test
    if let Some(to) = a.get("--save") { use base64::Engine as _; let e = |d: &[u8]| base64::engine::general_purpose::STANDARD.encode(d); std::fs::write(to, serde_json::to_string(&json!({"pool": b58(&p), "coin": b58(&q.quote), "slot": slot, "accounts": v.iter().map(|a| a.as_ref().map(|(o, d)| json!([b58(o), e(d)]))).collect::<Vec<_>>()}))?)?; }
    println!("side pool {} (coin {}, opened by {}), slot {slot}", b58(&p), b58(&q.quote), b58(&q.creator));
    if let Some(s) = f.side { println!("  holds {:.3} SOL and {:.0} coins, price {:.3e} SOL", s.base as f64 / 1e9, s.eff() as f64 / 1e6, s.side_price()); }
    if let Some(n) = f.norm { println!("  the coin's normal pool {} holds {:.1} SOL, price {:.3e} SOL", b58(&arbx::gd::canonical_pool(&q.quote)), n.sol(), n.price()); }
    if f.no.is_empty() { println!("  nothing in the accounts speaks against an entry (the rule itself needs the pool's first five minutes)"); } else { for n in &f.no { println!("  AGAINST AN ENTRY: {n}"); } }
    Ok(())
}
