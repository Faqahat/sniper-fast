// THE OWNER'S COMMANDS around a test: what the config says about the senders and what an exit costs, everything that can be checked before a
// start, one pool looked up on the chain. None of them opens a key or sends anything, but for the last one: `send_back` (the SOL back to the owner).
use crate::feed::{self, Msg};
use crate::live::{self, Live};
use crate::node::{self, Nodes};
use crate::plan::{CU_IN, CU_OUT, CU_SELL, CU_SWEEP, CU_WD};
use crate::watch::{self, now_ns};
use crate::{bot, facts, pen, Args};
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
/// COINS IN THE WALLET THAT BELONG TO NO DEPOSIT WE KNOW OF, worth more than 0.001 SOL: how many, what the normal pool pays for all of them, and what our
/// own signed transactions say about them (`node::ours`). `not`: the coins of the deposits that are known
pub struct Rest { pub coin: Pk, pub have: u64, pub worth: u64, pub ours: Result<node::Ours> }
impl Rest {
    /// ours: what we took out of side pools and never sold, never more than there is
    fn mine(&self) -> u64 { self.ours.as_ref().map_or(0, |o| o.coins.min(self.have)) }
    fn mine_worth(&self) -> u64 { (self.worth as u128 * self.mine() as u128 / self.have.max(1) as u128) as u64 }
}
#[allow(dead_code)]
pub async fn rests(rpc: &arbx::rpc::Rpc, me: &Pk, not: &[Pk]) -> Result<Vec<Rest>> { rests_of(&[rpc.clone()], live::holdings(rpc, me).await?.1, me, not).await }
/// THE SAME FROM EVERY NODE: coins that any of them shows count (one whose list of the wallet is empty is wrong, not the wallet), and whose they are says
/// what all of them know together. The words: nodes that did not show the wallet, and what is not known because of it
pub async fn leftover(n: &Nodes, me: &Pk, not: &[Pk]) -> Result<(Vec<Rest>, Vec<String>)> {
    let (mut all, mut deaf, mut last) = (Vec::new(), Vec::new(), None);
    for i in 0..n.len() { match live::holdings(&n.one(i), me).await { Ok(h) => all.push((i, h)), Err(e) => { deaf.push(format!("{} did not show the wallet's coins ({})", n.names[i], scrub(&format!("{e:#}")))); last = Some(e); } } }
    let Some(hi) = all.iter().map(|a| a.1.0).max() else { return Err(last.unwrap_or_else(|| anyhow::anyhow!("no node"))) };
    // one that hangs shows what was there long ago
    for (i, (s, _)) in all.iter().filter(|a| a.1.0 + live::STALE < hi) { deaf.push(format!("{} hangs, {} slots behind the other: it cannot say what lies in the wallet now", n.names[*i], hi - s)); }
    let mut have: Vec<(Pk, u64)> = Vec::new();
    for (_, (_, v)) in all.into_iter().filter(|a| a.1.0 + live::STALE >= hi) { for (c, x) in v { match have.iter_mut().find(|h| h.0 == c) { Some(h) => h.1 = h.1.max(x), None => have.push((c, x)) } } }
    let mut rpcs: Vec<_> = (0..n.len()).map(|i| n.one(i)).collect(); rpcs.rotate_left(n.best());
    Ok((rests_of(&rpcs, have, me, not).await?, deaf))
}
async fn rests_of(all: &[arbx::rpc::Rpc], have: Vec<(Pk, u64)>, me: &Pk, not: &[Pk]) -> Result<Vec<Rest>> {
    let mut v = Vec::new();
    for (coin, have) in have.into_iter().filter(|h| !not.contains(&h.0)) {
        let p = crate::ix::Pool::normal(coin);
        // the price from the first node that has the pool: "there is none" counts only when every node says so
        let (mut worth, mut told, mut bad) = (0, false, None);
        for r in all {
            let a: Vec<facts::Acc> = match r.accounts(&[p.pool, p.base_vault, p.quote_vault]).await { Ok(a) => a.1.into_iter().map(|a| a.map(|a| (a.owner, a.data))).collect(), Err(e) => { bad = Some(e); continue; } };
            told = true;
            if let Some(s) = facts::pool(&a[0]).and_then(|q| facts::state(&q, &a[1], &a[2], (20, 5, 5))) { worth = s.sell(have).map_or(0, |s| s.0); break; }
        }
        if let (false, Some(e)) = (told, bad) { return Err(e); }
        if worth > 1_000_000 { v.push(Rest { coin, have, worth, ours: node::ours_of(all, *me, coin).await }); }
    }
    Ok(v)
}
/// is half of the answer missing? A node did not tell its list of our transactions, and by what the other one knows not all of the coins are ours
fn half(r: &Rest) -> Option<String> { r.ours.as_ref().ok().filter(|o| !o.deaf.is_empty() && r.have > r.mine()).map(|o| format!("{} did not tell its list of our transactions", o.deaf.join(" and "))) }
/// the same in words, for those that ask: (is it money of ours that waits for a sale?, what to say)
pub fn rest_words(r: &Rest) -> (bool, String) {
    let t = format!("coins worth about {:.4} SOL lie in the wallet (coin {})", sol(r.worth), b58(&r.coin));
    match &r.ours {
        Err(e) => (true, format!("{t}. Whose they are could not be read ({}): run `lpbot sell-coins`, it looks again", scrub(&format!("{e:#}")))),
        Ok(_) if r.mine_worth() < 1_000_000 => match half(r) {
            Some(h) => (true, format!("{t}. IT IS NOT KNOWN WHOSE THEY ARE: {h}, and the other one knows nothing that makes them ours. They can be ours: run this again until every node answers")),
            None => (false, format!("{t}. A stranger sent them: no transaction of ours brought them out of a side pool. They are left alone")),
        },
        Ok(o) => (true, format!("OUR COINS worth about {:.4} SOL (coin {}), withdrawn from side pool {}, are NOT SOLD{}. Their price can fall: run `lpbot sell-coins`", sol(r.mine_worth()), b58(&r.coin), o.pool.map_or("?".into(), |p| b58(&p)), if r.have > r.mine() { match half(r) {
            Some(h) => format!(" (more, worth {:.4} SOL, lie with them, and IT IS NOT KNOWN WHOSE THOSE ARE: {h}. They can be ours too: look again when every node answers)", sol(r.worth - r.mine_worth())),
            None => format!(" (a stranger's, worth {:.4} SOL, lie with them and stay)", sol(r.worth - r.mine_worth())),
        } } else { String::new() })),
    }
}
/// COINS OF OURS THAT ARE NOT SOLD, for the last words of a run and the file that says why it was stopped: every coin with the full command (empty: a node
/// has shown that there are none)
pub async fn unsold(n: &Nodes, me: &Pk, cfg: &str, dir: &str) -> String {
    match tokio::time::timeout(Duration::from_secs(20), leftover(n, me, &[])).await {
        Ok(Ok((v, _))) => { let t: Vec<String> = v.iter().map(rest_words).filter(|r| r.0).map(|r| r.1).collect(); if t.is_empty() { String::new() } else { format!("{}. The command: ./lpbot sell-coins --config {cfg} --out {dir}", t.join(". ")) } }
        _ => format!("IT IS NOT KNOWN whether coins of ours are still unsold: no node could show it. Run ./lpbot check --config {cfg} --out {dir}"),
    }
}
/// does a node give a whole transaction? Without that no deposit's result can be read from the wallet
async fn whole(rpc: &arbx::rpc::Rpc, me: &Pk) -> Result<()> {
    // one of our own; a new wallet has none: then one of PumpSwap's
    for (who, n) in [(b58(me), 1), (b58(&arbx::gd::PUMPSWAP), 200)] {
        let v = rpc.call("getSignaturesForAddress", json!([who, {"limit": n, "commitment": "confirmed"}])).await?;
        let Some(s) = v.as_array().and_then(|l| l.last()).and_then(|t| t["signature"].as_str()) else { continue };
        for i in 0..4 { // a node that has just listed it may need a moment
            if i > 0 { tokio::time::sleep(Duration::from_millis(500)).await; }
            if !rpc.call("getTransaction", json!([s, {"encoding": "json", "commitment": "confirmed", "maxSupportedTransactionVersion": 0}])).await?.is_null() { return Ok(()); }
        }
        bail!("it does not give a transaction that it lists itself");
    }
    bail!("it lists no transaction to try it with")
}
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
        let r = rt.block_on(whole(&rpc, &w));
        say(r.is_ok(), false, format!("{n} answers getTransaction{}", r.err().map_or(String::new(), |e| format!(": {}. Without it nobody can read what a deposit brought: it counts as lost and the test stops", scrub(&format!("{e:#}"))))));
    }
    if nodes.len() > 0 && up == 0 { say(false, true, "no node answers: without one nothing can be sent".into()); }
    if let [(t0, a), (t1, b)] = slots[..] { let want = a as f64 + (t1 - t0).as_secs_f64() / 0.216; let d = b as f64 - want; say(d.abs() < 40.0, false, format!("the two nodes stand at the same slot{}", if d.abs() < 40.0 { String::new() } else { format!(": NO, the {} one is about {:.0} slots behind", if d < 0.0 { "second" } else { "first" }, d.abs()) })); }
    // WHAT LIES IN THE WALLET. A deposit that is open changes everything: then the start is urgent, and no FAIL about money or a stream forbids it
    // (nobody has shown it: then it is NOT KNOWN, never "no")
    let (mut open, mut unknown, mut coins, mut seen, mut maybe, had) = (0, Some(if me.is_none() { "the wallet's address cannot be read" } else { "no node answers" }.to_string()), 0u64, false, false, ledger(a));
    if let (Some(w), true) = (me, up > 0) {
        unknown = None;
        let mut not = Vec::new();
        match rt.block_on(live::word(&nodes, &w, &had, true)) {
            Ok(x) => { open = x.found.len(); not = x.found.iter().flat_map(|f| [f.coin, f.side.lp_mint]).collect(); if open > 0 { say(true, false, format!("OPEN DEPOSITS IN THE WALLET: {open} ({})", x.found.iter().map(|f| b58(&f.side.pool)).collect::<Vec<_>>().join(", "))); } else if let Some(d) = x.doubt { say(false, false, format!("nobody can say whether a deposit is open: {d}")); unknown = Some(d); } else { say(true, false, "no deposit is open in the wallet".into()); } }
            Err(e) => { let d = scrub(&format!("{e:#}")); say(false, false, format!("the wallet's token accounts: {d}")); unknown = Some(d); }
        }
        match rt.block_on(leftover(&nodes, &w, &not)) {
            Ok((v, deaf)) => {
                seen = deaf.is_empty();
                for r in v { let (ours, t) = rest_words(&r); if ours { let sure = r.ours.is_ok() && half(&r).is_none(); maybe |= !sure; coins += if sure { r.mine_worth() } else { r.worth }; say(false, false, t); } else { println!("       {t}"); } }
                for d in deaf { say(false, false, format!("{d}: coins that only this node knows of would not be named here")); }
            }
            Err(e) => say(false, false, format!("whether unsold coins lie in the wallet cannot be read: {}", scrub(&format!("{e:#}")))),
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
    let (mut broken, mut ended) = (false, None);
    if let Some(d) = a.get("--out") {
        let p = std::path::Path::new(&d);
        if let Ok(s) = std::fs::read_to_string(p.join(crate::record::STOPPED)) { let w = s.lines().next().unwrap_or("?").to_string(); println!("       {d} was stopped for good ({w}): a start only leaves what is open"); ended = Some((d.clone(), w)); }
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
    if running { println!("THE PROGRAM IS RUNNING with this wallet{}. Do not start a second one. Nothing was sent, no key was opened.", if open > 0 { format!(", {open} deposit(s) are open") } else if let Some(d) = &unknown { format!("; whether a deposit is open is not known here ({d})") } else { String::new() }); return Ok(()); }
    if open > 0 {
        println!("START NOW, A DEPOSIT IS OPEN: {open} deposit(s) are in the pools and NOBODY IS WATCHING THEM.");
        if block.is_empty() { println!("{} {}The program finds the deposit by itself and leaves when it must.", if broken { format!("The ledger is broken, so: make the stop file {stop}, then start with a NEW folder (--out ANOTHER_FOLDER --new-test, START.md, step 6).") } else { "Start with the same folder as before (START.md, step 3, the line without --new-test).".into() }, if bad > 0 { "The lines with FAIL above do not forbid this start. " } else { "" }); return Ok(()); }
        println!("First repair what makes a start impossible, at once: {}", block.join(" | "));
        bail!("a deposit is open and the program cannot be started yet");
    }
    if let Some(d) = unknown {
        println!("IT IS NOT KNOWN WHETHER A DEPOSIT IS OPEN ({d}).");
        match (a.get("--out"), had.len()) {
            (Some(p), n) if n > 0 => println!("The ledger in {p} names {n} open deposit(s): {}.", had.iter().map(|k| b58(&k.0)).collect::<Vec<_>>().join(", ")),
            (Some(p), _) => println!("The ledger in {p} names none{}. It does not have to be right.", if broken { ", for it is broken" } else { "" }),
            (None, _) => println!("Run this again with --out and the folder of the test: then it also says which deposits its ledger names."),
        }
        println!("{}", if broken { format!("START NOW all the same: make the stop file {stop} first, then start with a NEW folder (--out ANOTHER_FOLDER --new-test, START.md, step 6). It waits a minute for a node; start it again until one answers.") } else { "START NOW with the SAME folder as before (START.md, step 3, the line without --new-test). The program waits until a node answers, looks by itself, leaves what is open, and only ends when it is sure. Only if you have never started a test with this wallet: repair the lines with FAIL first.".into() });
        bail!("{bad} check(s) failed");
    }
    if coins > 0 { println!("NOT READY: coins {} worth about {:.4} SOL ARE NOT SOLD. Sell them now: lpbot sell-coins --config {}{}", if maybe { "that can be ours" } else { "of ours" }, sol(coins), a.get("--config").unwrap_or_default(), a.get("--out").map_or(String::new(), |d| format!(" --out {d}"))); bail!("{bad} check(s) failed"); }
    if let Some((d, w)) = ended {
        println!("THIS TEST WAS STOPPED FOR GOOD: {w}.\nNo deposit is open{}: the nodes have just shown it. A start puts nothing in. Read `lpbot report {d}`. Only if you want the test to go on: delete {d}/{} and run this check again.{}", if seen { " and no coins of ours are left" } else { " (whether coins of ours are left could not be read from every node)" }, crate::record::STOPPED, if bad > 0 { " The lines with FAIL are to be repaired too." } else { "" });
        bail!("the test was stopped for good");
    }
    println!("{}", if bad == 0 { "EVERYTHING IS READY. No deposit is open: the nodes have just shown it. Nothing was sent, no key was opened." } else { "NOT READY: look at the lines with FAIL. No deposit is open: the nodes have just shown it." });
    if !had.is_empty() { println!("(The ledger still names {} deposit(s) that are not there any more: the next start with the same folder reads from the wallet what they brought.)", had.len()); }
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
    let mut no = Vec::new();
    let w = live::word(n, me, known, true).await?;
    if let Some(d) = &w.doubt { no.push(format!("nobody can say whether a deposit is open ({d}). Try again when all nodes answer")); }
    for f in &w.found { no.push(if f.lp > 0 { format!("a deposit is open in pool {}. START THE PROGRAM: it finds it and leaves", b58(&f.side.pool)) } else { format!("the coins of pool {} are not sold yet. START THE PROGRAM: it sells them", b58(&f.side.pool)) }); }
    // coins of value that lie there: a sale that never went through, or somebody's gift
    let not: Vec<Pk> = w.found.iter().flat_map(|f| [f.coin, f.side.lp_mint]).collect();
    let (v, deaf) = leftover(n, me, &not).await?;
    for d in deaf { no.push(format!("{d}. Try again when all nodes answer")); }
    for r in v { let (ours, t) = rest_words(&r); if ours && !coins { no.push(format!("{t}, or add --leave-coins to leave them behind")); } else { println!("  {t}{}", if ours { ". THEY STAY BEHIND (--leave-coins)" } else { "" }); } }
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
    let key = unlock(&l, &me).context("nothing is sent")?;
    // he took his time to type: everything once more
    let (now, no) = look()?;
    if !no.is_empty() || now != balance { bail!("nothing is sent: the wallet has changed in the meantime ({:.9} SOL now{}). Run it again", sol(now), no.iter().map(|n| format!(", {n}")).collect::<String>()); }
    let (bh, last) = rt.block_on(nodes.rpc().latest_blockhash()).map_err(|e| anyhow::anyhow!("nothing is sent: {}", scrub(&format!("{e:#}"))))?;
    let (out, raw) = back_tx(&key, to, balance, bh)?;
    drop(key);
    let name = bs58::encode(&raw[1..65]).into_string();
    match rt.block_on(deliver(&nodes, &raw, last, "the transfer"))? {
        End::Done => {}
        End::Refused => bail!("the chain refused the transfer {name}: nothing was sent"),
        End::Late => bail!("the transfer did not land and cannot land any more: nothing was sent. Run it again"),
    }
    println!("DONE: {:.9} SOL are at {}. Transaction {name}", sol(out), b58(&to));
    Ok(())
}
/// the wallet's key, with the passphrase from the terminal; it stays in this process
fn unlock(l: &Live, me: &Pk) -> Result<ed25519_dalek::SigningKey> {
    arbx::wallet::harden_process();
    let blob = std::fs::read_to_string(&l.wallet_keystore).with_context(|| format!("reading {}", l.wallet_keystore))?;
    let pass = arbx::wallet::read_pass()?;
    let key = arbx::wallet::keypair(&arbx::wallet::decrypt(&blob, pass.as_bytes())?)?;
    if *me != *key.verifying_key().as_bytes() { bail!("{} holds {}, but [live] wallet is {}", l.wallet_keystore, b58(key.verifying_key().as_bytes()), l.wallet); }
    Ok(key)
}
/// what the owner is asked before a sale: `out` lamports for coins that were worth `was` when they came out and are worth `spot` at the price of now
/// -> (the least the sale may bring: the calm exit's first limit, 95 %; why this is a bad price)
pub fn offer(out: u64, was: u64, spot: f64) -> (u64, Option<String>) {
    let bad = if (out as f64) < 0.85 * was as f64 { Some(format!("{:.0} % less than they were worth when they came out of the side pool", 100.0 - 100.0 * out as f64 / was.max(1) as f64)) }
        else if (out as f64) < 0.95 * spot { Some(format!("the coin's pool is so small that the sale itself costs {:.0} % of their worth", 100.0 - 100.0 * out as f64 / spot)) } else { None };
    ((out as f64 * 0.95) as u64, bad)
}
/// `lpbot sell-coins`: coins that were withdrawn from a side pool and not sold, and that no start finds any more because the ledger is broken or a new
/// one. Only what our own signed transactions brought out of a side pool and never sold; a stranger's gift stays where it is. The owner sees the price,
/// says yes, and the sale brings at least 95 % of what he saw or does not happen
pub fn sell_coins(a: &Args) -> Result<()> {
    let (_, l) = load(a)?;
    let me: Pk = bs58::decode(&l.wallet).into_vec().ok().and_then(|w| w.try_into().ok()).with_context(|| format!("[live] wallet \"{}\" is not an address", l.wallet))?;
    let _wallet = pen::only(&l.wallet).context("nothing is sold here: the program that is running sells by itself")?;
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let nodes = live::nodes(&l)?;
    for i in 0..nodes.len() { if rt.block_on(nodes.foreign(i)) == Some(true) { bail!("{} is not a node of Solana's main network", nodes.names[i]); } }
    let no = |e: anyhow::Error| anyhow::anyhow!("nothing is sold: {}", scrub(&format!("{e:#}")));
    let w = rt.block_on(live::word(&nodes, &me, &ledger(a), true)).map_err(no)?;
    if let Some(f) = w.found.first() { bail!("nothing is sold: {} in pool {}. START THE PROGRAM with the test's folder: it leaves the pool and sells the coins by itself", if f.lp > 0 { "a deposit is open" } else { "the ledger knows these coins" }, b58(&f.side.pool)); }
    if let Some(d) = w.doubt { println!("  (nobody can say whether a deposit is open as well: {d})"); }
    let (mut key, mut sold) = (None, 0);
    let (all, deaf) = rt.block_on(leftover(&nodes, &me, &[])).map_err(no)?;
    for d in &deaf { println!("  ({d}: coins that only this node knows of are not named here)"); }
    for r in &all { if let Err(e) = &r.ours { bail!("nothing is sold: whose the coins {} are could not be read ({}). Try again", b58(&r.coin), scrub(&format!("{e:#}"))); } }
    for r in &all {
        let (coins, o) = (r.mine(), r.ours.as_ref().unwrap());
        if r.mine_worth() < 1_000_000 { println!("  {}", rest_words(r).1); continue; }
        let Some(pool) = o.pool else { continue };
        let (norm, mine) = (crate::ix::Pool::normal(r.coin), crate::ix::Mine::new(me, r.coin, &crate::ix::Pool::side(pool, r.coin)));
        // what the normal pool pays now, and the buy-back wallets a sale has to name
        let ask = || -> Result<(u64, f64, bot::Facts)> { let f = rt.block_on(live::read_facts(&nodes.rpc(), &pool, &r.coin, crate::ix::buybacks()))?.2; let s = f.norm.context("the coin's normal pool cannot be read")?; Ok((s.st().sell_out(coins).unwrap_or(0), coins as f64 / 1e6 * s.price() * 1e9, f)) };
        let (out, spot, _) = ask().map_err(no)?;
        let (least, bad) = offer(out, o.was, spot);
        println!("SELL COINS\n  coin   {}\n  out of side pool {}\n  amount {:.6}{}\n  they were worth {:.4} SOL when they came out; the normal pool pays {:.4} SOL for them now, its fees included\n  the sale brings at least {:.4} SOL, or it does not happen", b58(&r.coin), b58(&pool), coins as f64 / 1e6, if r.have > coins { let m = (r.have - coins) as f64 / 1e6; match half(r) { Some(h) => format!(" ({m:.6} more lie there and stay for now: IT IS NOT KNOWN WHOSE THEY ARE, {h}. They can be ours too: run this again when every node answers)"), None => format!(" ({m:.6} more lie there that are not ours: they stay)") } } else { String::new() }, sol(o.was), sol(out), sol(least));
        let yes = if let Some(b) = &bad { println!("  A BAD PRICE: {b}. Waiting may help, or make it worse"); "SELL AT A BAD PRICE" } else { "SELL" };
        if arbx::wallet::prompt_visible(&format!("Type {yes} to sell them (anything else = they stay): ")).context("nothing is sold")?.trim() != yes { println!("  they stay"); continue; }
        let b = rt.block_on(nodes.rpc().call("getBalance", json!([b58(&me)]))).map_err(no)?["value"].as_u64().unwrap_or(0);
        if b < 4_000_000 { bail!("nothing is sold: the wallet holds {:.4} SOL and a sale needs 0.004 for a moment. Put 0.01 SOL into it first", sol(b)); }
        if key.is_none() { key = Some(unlock(&l, &me).context("nothing is sold")?); }
        // `shows`: how many of these coins the wallet holds NOW, as every node that answers says it. A sale that no node confirms may have landed all the
        // same: then the next one would sell what a stranger sent. So nothing is tried again before they have shown that the coins are still there
        let mut why = String::new();
        let (since, slot0) = (Instant::now(), rt.block_on(newest(&nodes)));
        let shows = || -> std::result::Result<u64, String> { let mut no = String::new(); for i in 0..12 { if i > 0 { std::thread::sleep(Duration::from_secs(1)); } match rt.block_on(have_now(&nodes, &me, &r.coin, if slot0 == 0 { u64::MAX } else { slot0 + 2 * since.elapsed().as_secs() + 1 })) { Ok(h) => return Ok(h), Err(e) => no = e } } Err(no) };
        for k in 0..6usize {
            // the price again before every try; under the limit he agreed to nothing goes out
            let (out, _, f) = match ask() { Ok(x) => x, Err(e) => { why = scrub(&format!("{e:#}")); continue; } };
            if out < least { why = format!("the price has fallen: {:.4} SOL now", sol(out)); break; }
            // the wallets of PumpSwap's configuration; when they are refused, those this program was tested with
            let bb = if k % 2 == 0 { f.bb.unwrap_or_else(crate::ix::buybacks)[f.bb_norm.unwrap_or(0) % 8] } else { crate::ix::buybacks()[k / 2] };
            let (bh, last) = match rt.block_on(nodes.rpc().latest_blockhash()) { Ok(x) => x, Err(e) => { why = scrub(&format!("{e:#}")); continue; } };
            let ixs = crate::plan::sell_ixs(&norm, &mine, coins, least, bb, &crate::plan::Pay { cu_limit: CU_SELL, cu_price: price(&l, 1, true), tip: None });
            let m = arbx::build::compile_v0(me, &ixs, bh, &[], &[]).map_err(|e| anyhow::anyhow!(e))?;
            let raw = arbx::build::sign(&m, key.as_ref().unwrap());
            let end = rt.block_on(deliver(&nodes, &raw, last, "the sale"));
            match end {
                Ok(End::Done) => { why.clear(); sold += 1; let got = (0..nodes.len()).find_map(|i| rt.block_on(node::transaction(&nodes.one(i), &raw[1..65].try_into().unwrap())).ok().flatten()); println!("SOLD{}. Transaction {}", got.map_or(String::new(), |g| format!(": {:+.6} SOL in the wallet, fees paid", g.1 as f64 / 1e9)), bs58::encode(&raw[1..65]).into_string()); break; }
                Ok(End::Refused) => why = "PumpSwap refused the sale".into(),
                Ok(End::Late) => why = "the sale did not land in time".into(),
                Err(e) => { why = scrub(&format!("{e:#}")); break; }
            }
            if shows() != Ok(r.have) { break; }
        }
        if !why.is_empty() { match shows() {
            Ok(h) if h == r.have => println!("  NOT SOLD: {why}. The coins are still there: every node that answers has just shown them. Run it again to see the price of now"),
            Ok(h) if h + coins == r.have => { sold += 1; println!("SOLD: no node says that the sale landed ({why}), but every node that answers shows that the coins are gone. `lpbot check` shows the balance"); }
            h => bail!("IT IS NOT KNOWN YET whether the coins are sold ({why}; {}). Do not sell again before you know: run `lpbot check`", h.map_or_else(|e| e, |h| format!("{:.6} of them lie there now, {:.6} before", h as f64 / 1e6, r.have as f64 / 1e6))),
        } }
    }
    if sold == 0 { println!("Nothing was sold.{}", if all.iter().any(|r| r.mine_worth() >= 1_000_000) { "" } else if all.iter().any(|r| half(r).is_some()) || !deaf.is_empty() { " IT IS NOT KNOWN whether coins of ours wait for a sale: not every node has answered. Run it again." } else { " No coins of ours wait for a sale." }); }
    Ok(())
}
/// the newest slot any node stands at (0: none answers)
async fn newest(n: &Nodes) -> u64 { let mut m = 0; for i in 0..n.len() { m = m.max(n.one(i).slot().await.unwrap_or(0)); } m }
/// how many coins our account holds, read by its address: every node that has come at least to slot `from` must say the same (one that hangs would still
/// show what was sold long ago). Err: why nobody can say it
async fn have_now(n: &Nodes, me: &Pk, coin: &Pk, from: u64) -> std::result::Result<u64, String> {
    let (mut v, mut no) = (Vec::new(), Vec::new());
    for i in 0..n.len() { match live::in_account(&n.one(i), me, coin).await {
        Ok((s, Some(h))) if s >= from => v.push((i, h)),
        Ok((_, Some(_))) => no.push(format!("{} hangs", n.names[i])),
        Ok(_) => no.push(format!("{} does not know our account", n.names[i])),
        Err(_) => no.push(format!("{} does not answer", n.names[i])),
    } }
    let Some(h) = v.first().map(|x| x.1) else { return Err(format!("no node shows the wallet: {}", no.join(", "))) };
    if v.iter().any(|x| x.1 != h) { return Err(format!("the nodes do not say the same: {}", v.iter().map(|x| format!("{} shows {:.6} of them", n.names[x.0], x.1 as f64 / 1e6)).collect::<Vec<_>>().join(", "))); }
    Ok(h)
}
/// how a transaction of `deliver` ended
enum End { Done, /** it is in the chain and failed there */ Refused, /** it can never land any more */ Late }
/// one signed transaction to every node, the same one every two seconds, until its block is confirmed or it can never land any more (`last`: the last
/// block height that takes it). It is the same transaction every time: it cannot pay twice
async fn deliver(n: &Nodes, raw: &[u8], last: u64, what: &str) -> Result<End> {
    use base64::Engine as _;
    let sig: [u8; 64] = raw[1..65].try_into().unwrap();
    let (text, name, t) = (base64::engine::general_purpose::STANDARD.encode(raw), bs58::encode(sig).into_string(), Instant::now());
    println!("  sent, waiting for the chain: {name}");
    loop {
        let mut why = String::new();
        for i in 0..n.len() { if let Err(e) = n.one(i).call("sendTransaction", json!([text, {"encoding": "base64", "skipPreflight": true, "maxRetries": 0}])).await { why = scrub(&format!("{e:#}")); } }
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            for i in 0..n.len() { for l in node::landed(&n.one(i), &[sig], true).await.unwrap_or_default() { if l.sure { return Ok(if l.ok { End::Done } else { End::Refused }); } } }
        }
        // the chain's block height is past the last one that takes it, on every node, and nobody knows it
        let mut over = 0;
        for i in 0..n.len() { if n.one(i).call("getBlockHeight", json!([{"commitment": "finalized"}])).await.ok().and_then(|h| h.as_u64()).is_some_and(|h| h > last) { over += 1; } }
        if over == n.len() { return Ok(End::Late); }
        if t.elapsed() > Duration::from_secs(300) { bail!("it is not known whether {what} {name} landed{}: look at the balance before you run it again", if why.is_empty() { String::new() } else { format!(" ({why})") }); }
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
