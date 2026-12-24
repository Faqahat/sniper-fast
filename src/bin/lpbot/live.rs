// LIVE: the state machine of bot.rs with the engine's senders, the engine's keystore loader and a read-only RPC beside it. It refuses to start
// without its own start flag, a size typed on the command line that covers the config's, and a wallet file the owner unlocks at the terminal.
use crate::bot::{Act, Bot, Facts, Lane, Lim, Phase};
use crate::eyes::{Cfg, Core, Last};
use crate::facts::{self, Acc};
use crate::feed::{self, Msg, Once};
use crate::ix::Pool;
use crate::watch::{self, now_ns, write_file, Grads};
use crate::{pkt, Args};
use anyhow::{bail, Context, Result};
use arbx::rpc::Rpc;
use arbx::send;
use arbx::tx::{b58, Pk};
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Live {
    /// the wallet's address, its keystore file (the engine's v3 format; the passphrase is asked at the start), the RPC for reading
    pub wallet: String, pub wallet_keystore: String, pub rpc_url: String,
    pub deposit_sol: f64, pub max_total_sol: f64, pub loss_cap_sol: f64,
    pub max_open: Option<usize>, pub keep_sol: Option<f64>, pub slip_bps: Option<u64>, pub slack_bps: Option<u64>, pub tries_in: Option<u32>, pub cu_price: Option<u64>, pub cu_urgent: Option<u64>, pub cu_price_max: Option<u64>, pub px_gap: Option<f64>, pub dump: Option<f64>, pub fall: Option<f64>, pub retry_ms: Option<u64>,
    /// a file whose existence means: leave every deposit and stop
    pub stop_file: Option<String>,
    #[serde(rename = "send", default)]
    pub sends: Vec<arbx::config::SendPath>,
}
/// THE HARD CEILING of this first version, whatever the config says
pub const MAX_DEPOSIT_SOL: f64 = 1.0;

/// fewer provider tokens than this are somebody's gift, not a deposit (0.02 SOL is about ten million)
const DUST: u64 = 10_000;

fn lam(x: f64) -> u64 { (x * 1e9).round() as u64 }
pub fn limits(l: &Live, allowed: f64) -> Result<Lim> {
    let d = Lim::default();
    let ok = |x: f64| x.is_finite() && x > 0.0;
    if !ok(l.deposit_sol) || !ok(l.max_total_sol) || !ok(l.loss_cap_sol) { bail!("deposit_sol, max_total_sol and loss_cap_sol must be above 0"); }
    if l.deposit_sol < 0.02 { bail!("deposit_sol {} is under 0.02: the fixed costs would eat it", l.deposit_sol); }
    if l.deposit_sol > MAX_DEPOSIT_SOL { bail!("deposit_sol {} is above this version's ceiling of {MAX_DEPOSIT_SOL} SOL", l.deposit_sol); }
    if l.max_total_sol < l.deposit_sol { bail!("max_total_sol is smaller than deposit_sol"); }
    if !ok(allowed) || l.max_total_sol > allowed { bail!("--max-sol {allowed} does not cover the config's max_total_sol {}", l.max_total_sol); }
    let k = Lim { a: lam(l.deposit_sol), total: lam(l.max_total_sol), loss_cap: lam(l.loss_cap_sol), max_open: l.max_open.unwrap_or(d.max_open), keep: l.keep_sol.map_or(d.keep, lam), slip_bps: l.slip_bps.unwrap_or(d.slip_bps), slack_bps: l.slack_bps.unwrap_or(d.slack_bps), tries_in: l.tries_in.unwrap_or(d.tries_in),
        cu_price: l.cu_price.unwrap_or(d.cu_price), cu_urgent: l.cu_urgent.unwrap_or(d.cu_urgent), cu_price_max: l.cu_price_max.unwrap_or(d.cu_price_max), px_gap: l.px_gap.unwrap_or(d.px_gap), dump: l.dump.unwrap_or(d.dump), fall: l.fall.unwrap_or(d.fall), retry_ns: l.retry_ms.map_or(d.retry_ns, |m| m * 1_000_000), ..d };
    if k.max_open == 0 || k.slip_bps > 1_000 || k.slack_bps > 1_000 || !(0.005..0.5).contains(&k.px_gap) || !(0.01..0.9).contains(&k.dump) || !(0.01..0.9).contains(&k.fall) || k.retry_ns < 200_000_000 || k.tries_in == 0 || k.tries_in > 10 { bail!("a limit is out of its range"); }
    Ok(k)
}
/// the head of the two program accounts (45 bytes each): what speaks against new deposits
pub async fn programs(rpc: &Rpc) -> Result<Vec<String>> { let (_, a) = rpc.accounts_slice(&facts::program_keys(), 0, 45).await?; Ok(facts::programs(&a.into_iter().map(acc).collect::<Vec<_>>())) }
fn acc(a: Option<arbx::rpc::Account>) -> Acc { a.map(|a| (a.owner, a.data)) }

/// every Token-2022 account of the wallet with something in it: (mint, amount), and the slot of the answer
async fn holdings(rpc: &Rpc, me: &Pk) -> Result<(u64, Vec<(Pk, u64)>)> {
    let r = rpc.call("getTokenAccountsByOwner", json!([b58(me), {"programId": b58(&arbx::pda::TOKEN_2022)}, {"encoding": "base64", "commitment": "confirmed"}])).await?;
    let mut v = Vec::new();
    for a in r["value"].as_array().context("getTokenAccountsByOwner: no list")? {
        let d = a["account"]["data"][0].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).context("a token account without data")?;
        if d.len() < 72 { continue; }
        let n = u64::from_le_bytes(d[64..72].try_into().unwrap());
        if n > 0 { v.push((d[..32].try_into().unwrap(), n)); }
    }
    Ok((r["context"]["slot"].as_u64().unwrap_or(0), v))
}
/// one open deposit as the chain shows it
pub struct Found { pub coin: Pk, pub side: Pool, pub creator: Pk, pub st: crate::plan::St, pub lp: u64, pub coins: u64, pub facts: Facts, pub norm: Option<(Pk, Last)>, pub slot: u64 }
/// AFTER A RESTART: the chain is asked, not a file: provider tokens name their pool (its address is the mint's authority), the pool names the rest
/// `known`: (pool, coin) of the deposits open.json still names: coins of theirs without provider tokens were withdrawn but not sold yet
pub async fn recover(rpc: &Rpc, me: &Pk, known: &[(Pk, Pk)]) -> Result<Vec<Found>> {
    let (_, have) = holdings(rpc, me).await?;
    let mut out = Vec::new();
    if have.is_empty() { return Ok(out); }
    let mut todo: Vec<(Pk, u64)> = Vec::new();
    let (_, mints) = rpc.accounts(&have.iter().map(|h| h.0).collect::<Vec<_>>()).await?;
    for ((mint, lp), m) in have.iter().zip(mints) {
        let Some(m) = m.filter(|m| m.data.len() >= 82 && m.data[0] == 1) else { continue };
        let pool: Pk = m.data[4..36].try_into().unwrap();
        if crate::ix::lp_mint(&pool) == *mint && *lp >= DUST { todo.push((pool, *lp)); }
    }
    for (pool, coin) in known { if !todo.iter().any(|t| t.0 == *pool) && have.iter().any(|h| h.0 == *coin) { todo.push((*pool, 0)); } }
    for (pool, lp) in todo {
        let (_, a) = rpc.accounts(&[pool]).await?;
        let Some(p) = facts::pool(&a.into_iter().next().flatten().map(|a| (a.owner, a.data))) else { continue };
        if p.base != *arbx::gd::WSOL { bail!("provider tokens of a pool that is not SOL / coin ({}): this program does not manage it", b58(&pool)); }
        let (side, coin, npool) = (Pool::side(pool, p.quote), p.quote, Pool::normal(p.quote));
        let mut ks = facts::keys(&pool, &coin);
        ks.extend([side.base_vault, side.quote_vault, npool.base_vault, npool.quote_vault]);
        let (slot, a) = rpc.accounts(&ks).await?;
        let a: Vec<Acc> = a.into_iter().map(acc).collect();
        let f = facts::judge(&pool, &coin, &a[..20]);
        let st = facts::state(&p, &a[20], &a[21], (25, 5, 0)).context("the side pool's vaults cannot be read")?;
        let norm = facts::pool(&a[2]).and_then(|q| facts::state(&q, &a[22], &a[23], (20, 5, 5))).map(|s| (npool.pool, Last { slot, base: s.base, quote: s.quote, virt: s.virt, lp: s.lp, proto: s.proto, cr: s.cr, ..Default::default() }));
        let coins = have.iter().find(|h| h.0 == coin).map_or(0, |h| h.1);
        out.push(Found { coin, side, creator: p.creator, st, lp, coins, facts: f, norm, slot });
    }
    Ok(out)
}
/// what the wallet holds now, for `Bot::reconcile`: every pool with provider tokens of ours, and the open deposits
pub async fn look_now(rpc: &Rpc, me: &Pk, open: &[(Pk, Pk, Pk)]) -> Result<(u64, Vec<(Pk, u64, u64)>)> {
    let (slot, have) = holdings(rpc, me).await?;
    let of = |m: &Pk| have.iter().find(|h| h.0 == *m).map_or(0, |h| h.1);
    let mut v: Vec<(Pk, u64, u64)> = open.iter().map(|(pool, coin, lpm)| (*pool, of(lpm), of(coin))).collect();
    let rest: Vec<Pk> = have.iter().map(|h| h.0).filter(|m| !open.iter().any(|o| o.1 == *m || o.2 == *m)).collect();
    if !rest.is_empty() {
        let (_, a) = rpc.accounts(&rest).await?;
        for (m, a) in rest.iter().zip(a) { if let Some(a) = a.filter(|a| a.data.len() >= 82 && a.data[0] == 1) { let pool: Pk = a.data[4..36].try_into().unwrap(); if crate::ix::lp_mint(&pool) == *m && of(m) >= DUST { v.push((pool, of(m), 0)); } } }
    }
    Ok((slot, v))
}
pub fn known(saved: &Value) -> Vec<(Pk, Pk)> {
    let k = |v: &Value| -> Option<Pk> { bs58::decode(v.as_str()?).into_vec().ok()?.try_into().ok() };
    saved["open"].as_array().into_iter().flatten().filter_map(|o| Some((k(&o["pool"])?, k(&o["coin"])?))).collect()
}
/// put what was found into the bot; a pool the operator has left in the meantime is left at once
pub fn take_over(bot: &mut Bot, found: Vec<Found>, saved: &Value, now: u64) {
    for f in found {
        if let Some((k, l)) = f.norm { bot.core.last.entry(k).or_insert(l); }
        let old = saved["open"].as_array().into_iter().flatten().find(|o| o["pool"].as_str() == Some(&b58(&f.side.pool)));
        let (flow, high) = (old.and_then(|o| o["flow"].as_i64()).unwrap_or(0), old.and_then(|o| o["high"].as_f64()).unwrap_or(0.0));
        if let Some(b) = old.and_then(|o| o["bag"].as_u64()) { bot.core.bags.insert(f.coin, b); }
        let alone = f.lp > 0 && f.lp as f64 > 0.3 * f.st.sup as f64;
        bot.log.push(json!({"ev": "deposit found at the start", "pool": b58(&f.side.pool), "coin": b58(&f.coin), "lp": f.lp, "coins": f.coins, "our_share": f.lp as f64 / f.st.sup.max(1) as f64, "flow": flow}));
        bot.adopt(high, f.coin, f.side, f.creator, f.st, f.lp, f.coins, flow, f.slot, f.facts);
        if alone { let i = bot.pos.len() - 1; bot.leave(i, "the operator left while this program was down", true, now, now); }
    }
}

pub fn run(a: &Args, k: Cfg) -> Result<()> {
    let cfgp = a.need("--config")?;
    if !a.has("--start-live") { bail!("LIVE is off: it needs --start-live and --max-sol SOL on the command line (WATCH: lpbot watch --feed {cfgp} --out DIR)"); }
    let allowed: f64 = a.num("--max-sol", 0.0)?;
    let f = watch::load(&cfgp)?;
    let l: Live = f.live.clone().context("no [live] section in the config")?.try_into().context("[live]")?;
    let lim = limits(&l, allowed)?;
    if l.wallet_keystore.is_empty() || l.wallet.is_empty() { bail!("[live] wallet and wallet_keystore are needed"); }
    if !l.sends.iter().any(|s| s.enabled) { bail!("[live] has no [[live.send]]"); }
    let stop_file = PathBuf::from(l.stop_file.clone().unwrap_or_else(|| "LPBOT_STOP".into()));
    if stop_file.exists() { bail!("the stop file {} is there: remove it first", stop_file.display()); }
    let dir = PathBuf::from(a.need("--out")?);
    std::fs::create_dir_all(&dir)?;
    println!("LPBOT LIVE: wallet {}, {} SOL a deposit, {} SOL in all, stops after a loss of {} SOL", l.wallet, l.deposit_sol, l.max_total_sol, l.loss_cap_sol);
    // the same loader as the engine: the keystore file, the passphrase from the terminal, the key only in this process
    let key = {
        arbx::wallet::harden_process();
        let blob = std::fs::read_to_string(&l.wallet_keystore).with_context(|| format!("reading {}", l.wallet_keystore))?;
        let pass = arbx::wallet::read_pass()?;
        arbx::wallet::keypair(&arbx::wallet::decrypt(&blob, pass.as_bytes())?)?
    };
    let me: Pk = *key.verifying_key().as_bytes();
    if b58(&me) != l.wallet { bail!("{} holds {}, but [live] wallet is {}", l.wallet_keystore, b58(&me), l.wallet); }
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build()?;
    let rpc = Rpc::new(arbx::config::expand(&l.rpc_url).context("rpc_url names a variable that is not set")?);
    let (paths, notes) = rt.block_on(send::Paths::new(&l.sends, send::PathsOpts { queue_ms: 0, payer: Some(me) }, arbx::rec::Rec::off(), true))?;
    for n in &notes { println!("{n}"); }
    if paths.list.is_empty() { bail!("no sender could be opened"); }
    let lanes = paths.list.iter().map(|p| Lane { name: p.name.clone(), tips: p.tip_accounts().to_vec(), tip: p.tip_lamports_cfg() }).collect();

    let mut j = std::io::BufWriter::new(std::fs::OpenOptions::new().create(true).append(true).open(dir.join("journal.jsonl"))?);
    let mut core = Core::new(Cfg { hindsight: false, a: l.deposit_sol, ..k });
    let mut gr = Grads::open(&dir.join("grads.jsonl"), &mut core)?;
    let mut bot = Bot::new(key, lim.clone(), lanes, core);
    let saved: Value = std::fs::read_to_string(dir.join("open.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    bot.realized = 0;

    // reading beside the main loop: blockhash every second, balance every five, a new pool's accounts on demand
    let stop = Arc::new(AtomicBool::new(false));
    let bh: Arc<Mutex<([u8; 32], u64)>> = Arc::new(Mutex::new(([0; 32], 0)));
    let bal = Arc::new(AtomicU64::new(u64::MAX));
    let (h, t) = (rt.block_on(rpc.latest_blockhash()).context("the first blockhash")?.0, now_ns());
    *bh.lock().unwrap() = (h, t);
    bot.bh = (h, t);
    {
        let (rpc, bh, stop) = (rpc.clone(), bh.clone(), stop.clone());
        rt.spawn(async move { while !stop.load(Relaxed) { let t = now_ns(); if let Ok((h, _)) = rpc.latest_blockhash().await { let mut g = bh.lock().unwrap(); if g.1 < t { *g = (h, t); } } tokio::time::sleep(Duration::from_millis(1000)).await; } });
    }
    {
        let (rpc, bal, stop, w) = (rpc.clone(), bal.clone(), stop.clone(), b58(&me));
        rt.spawn(async move { while !stop.load(Relaxed) { if let Ok(r) = rpc.call("getBalance", json!([w, {"commitment": "processed"}])).await { if let Some(b) = r["value"].as_u64() { bal.store(b, Relaxed); } } tokio::time::sleep(Duration::from_secs(5)).await; } });
    }
    let (ftx, frx) = crossbeam_channel::unbounded::<(Pk, Facts)>();
    // the version of PumpSwap and its fee program: now, and every 20 seconds
    let (ptx, prx) = crossbeam_channel::unbounded::<Vec<String>>();
    let v = rt.block_on(programs(&rpc)).unwrap_or_else(|_| vec!["the programs' deploy slots cannot be read".into()]);
    for n in &v { println!("NO NEW DEPOSITS: {n}"); }
    bot.programs = Some(v);
    {
        let (rpc, stop) = (rpc.clone(), stop.clone());
        rt.spawn(async move { while !stop.load(Relaxed) { tokio::time::sleep(Duration::from_secs(20)).await; if let Ok(v) = programs(&rpc).await { let _ = ptx.send(v); } } });
    }
    let found = rt.block_on(recover(&rpc, &me, &known(&saved))).context("looking for open deposits on chain")?;
    // the feed first, then the hand-over: from here on the core follows the found pools
    let sig = Arc::new(AtomicBool::new(false));
    watch::signals(sig.clone())?;
    let (tx, rx) = crossbeam_channel::bounded::<Msg>(200_000);
    let mut look = watch::Look::start(&l.rpc_url, stop.clone())?;
    let sh = feed::start(&f.feeds, Some(me), stop.clone(), tx);
    paths.start(stop.clone(), Duration::from_secs(5), |s| eprintln!("{s}"));
    let started = now_ns();
    bot.last_msg = started;
    writeln!(j, "{}", json!({"ev": "start", "at": pkt(started / 1_000_000_000), "mode": "LIVE", "wallet": l.wallet, "limits": format!("{lim:?}"), "senders": paths.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "found": found.len()}))?;
    take_over(&mut bot, found, &saved, now_ns());
    let (ltx, lrx) = crossbeam_channel::unbounded::<(u64, Vec<(Pk, u64, u64)>)>();
    let (rtx, rrx) = crossbeam_channel::unbounded::<Vec<Found>>();
    let mut last_look = Instant::now();
    let (mut once, mut last_stat, mut last_tick, mut attempt, mut halted) = (Once::default(), Instant::now() - Duration::from_secs(60), Instant::now(), 0u64, None::<Instant>);
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) { Ok(m) => if once.first(&m.tx.sig) { bot.on_msg(m, now_ns()); }, Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}, Err(_) => bot.halt("the feed threads ended") }
        flush(&mut bot, &paths, &mut attempt, &rt, &rpc, &ftx, &mut j)?;
        if last_tick.elapsed() >= Duration::from_millis(20) {
            last_tick = Instant::now();
            { let g = *bh.lock().unwrap(); if g.1 > bot.bh.1 { bot.bh = g; } }
            let b = bal.load(Relaxed);
            if b != u64::MAX { bot.balance = Some(b); if bot.balance0.is_none() { bot.balance0 = Some(b); } }
            while let Ok((p, f)) = frx.try_recv() { bot.took(p, f, now_ns()); }
            while let Ok(v) = prx.try_recv() { if bot.programs.as_ref() != Some(&v) { bot.log.push(json!({"ev": "programs", "no": v})); bot.programs = Some(v); } }
            look.turn(&mut bot.core);
            // the wallet on chain against our own picture
            if last_look.elapsed() > Duration::from_secs(20) {
                last_look = Instant::now();
                let open: Vec<_> = bot.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| (p.side.pool, p.coin, p.side.lp_mint)).collect();
                let (rpc, ltx) = (rpc.clone(), ltx.clone());
                rt.spawn(async move { if let Ok(x) = look_now(&rpc, &me, &open).await { let _ = ltx.send(x); } });
            }
            while let Ok((slot, held)) = lrx.try_recv() {
                let un = bot.reconcile(&held, slot, now_ns());
                if !un.is_empty() { let (rpc, rtx) = (rpc.clone(), rtx.clone()); rt.spawn(async move { if let Ok(mut f) = recover(&rpc, &me, &[]).await { f.retain(|x| un.contains(&x.side.pool)); let _ = rtx.send(f); } }); }
            }
            while let Ok(f) = rrx.try_recv() { let f: Vec<Found> = f.into_iter().filter(|f| !bot.pos.iter().any(|p| p.side.pool == f.side.pool && p.phase != Phase::Done)).collect(); take_over(&mut bot, f, &Value::Null, now_ns()); }
            bot.tick(now_ns());
            flush(&mut bot, &paths, &mut attempt, &rt, &rpc, &ftx, &mut j)?;
        }
        if bot.dirty { bot.dirty = false; write_file(&dir.join("open.json"), &(serde_json::to_string_pretty(&bot.state())? + "\n"))?; }
        if last_stat.elapsed() > Duration::from_secs(2) {
            last_stat = Instant::now();
            if sig.load(Relaxed) { bot.halt("stopped by the owner (signal)"); }
            if stop_file.exists() { bot.halt("the stop file"); }
            gr.save(&bot.core)?;
            j.flush()?;
            let now = now_ns();
            write_file(&dir.join("status.txt"), &watch::status(&bot.core, &sh, started, now.saturating_sub(bot.last_msg) > lim.silent_ns, &bot.lines(now)))?;
        }
        if bot.stop.is_some() {
            let t = *halted.get_or_insert_with(Instant::now);
            if bot.idle() || (bot.open_count() == 0 && bot.pos.iter().all(|p| now_ns() > p.until_ns + 60_000_000_000)) { break; }
            // it never walks away from an open deposit by itself; it says so once a minute
            if t.elapsed() > Duration::from_secs(60) && bot.open_count() > 0 { halted = Some(Instant::now()); eprintln!("{}: still {} deposit(s) open, still trying to leave", pkt(now_ns() / 1_000_000_000), bot.open_count()); }
        }
    }
    stop.store(true, Relaxed);
    writeln!(j, "{}", json!({"ev": "end", "at": pkt(now_ns() / 1_000_000_000), "why": bot.stop, "realized": bot.realized as f64 / 1e9}))?;
    j.flush()?;
    write_file(&dir.join("open.json"), &(serde_json::to_string_pretty(&bot.state())? + "\n"))?;
    println!("LPBOT ended: {} | realized {:+.6} SOL", bot.stop.clone().unwrap_or_default(), bot.realized as f64 / 1e9);
    Ok(())
}
/// hand the bot's transactions to the senders and its questions to the RPC; write its journal
#[allow(clippy::too_many_arguments)]
fn flush(bot: &mut Bot, paths: &Arc<send::Paths>, attempt: &mut u64, rt: &tokio::runtime::Runtime, rpc: &Rpc, ftx: &crossbeam_channel::Sender<(Pk, Facts)>, j: &mut impl Write) -> Result<()> {
    if !bot.acts.is_empty() {
        let mut copies = Vec::new();
        for a in std::mem::take(&mut bot.acts) {
            match a {
                Act::Send(o) => { copies.push(send::Copy { path: o.lane, raw: Arc::new(o.raw.clone()), tip: None, blockhash_slot: None, leader_kind: None }); bot.log.push(json!({"ev": "sent", "tag": o.tag, "lane": bot.lanes[o.lane].name, "sig": bs58::encode(o.sig).into_string(), "pool": b58(&o.pool)})); }
                Act::Facts { pool, coin } => { let (rpc, ftx) = (rpc.clone(), ftx.clone()); rt.spawn(async move { for _ in 0..5 { if let Ok((_, a)) = rpc.accounts(&facts::keys(&pool, &coin)).await { let a: Vec<Acc> = a.into_iter().map(acc).collect(); let _ = ftx.send((pool, facts::judge(&pool, &coin, &a))); return; } tokio::time::sleep(Duration::from_secs(2)).await; } }); }
            }
        }
        if !copies.is_empty() { *attempt += 1; let _g = rt.enter(); drop(paths.fire(*attempt, copies, send::Prio::default())); }
    }
    if !bot.log.is_empty() || !bot.core.out.is_empty() {
        let at = pkt(now_ns() / 1_000_000_000);
        for mut v in std::mem::take(&mut bot.log).into_iter().chain(std::mem::take(&mut bot.core.out)) { v["at"] = json!(at); writeln!(j, "{v}")?; }
        j.flush()?;
    }
    Ok(())
}
