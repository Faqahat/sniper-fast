// LIVE: the state machine of bot.rs with the engine's senders, the engine's keystore loader and a read-only RPC beside it. It refuses to start
// without its own start flag, a size typed on the command line that covers the config's, and a wallet file the owner unlocks at the terminal.
use crate::bot::{Act, Bot, Facts, Lane, Lim, Out, Phase, Settled};
use crate::eyes::{Cfg, Core, Last};
use crate::facts::{self, Acc};
use crate::feed::{self, Msg, Once};
use crate::ix::Pool;
use crate::node;
use crate::record::{Story, STOPPED};
use crate::watch::{self, now_ns, write_file, Grads};
use crate::{pkt, Args};
use anyhow::{bail, Context, Result};
use arbx::rpc::Rpc;
use arbx::send;
use arbx::tx::{b58, Pk};
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Live {
    /// the wallet's address, its keystore file (the engine's v3 format; the passphrase is asked at the start), the RPC for reading
    pub wallet: String, pub wallet_keystore: String, pub rpc_url: String,
    /// a second node, asked when the first one does not answer (best from another company)
    pub rpc_backup_url: Option<String>,
    /// THE LIMITS OF THE TEST. All seven are needed: without one of them LIVE does not start (`limits`)
    pub deposit_sol: Option<f64>, pub max_total_sol: Option<f64>, pub max_open: Option<usize>, pub max_deposits: Option<u32>, pub loss_cap_sol: Option<f64>, pub max_exit_slots: Option<u64>, pub max_drop_pct: Option<f64>,
    /// coins whose graduation is more than 24 hours old or was not seen: false = only on paper
    #[serde(default)]
    pub allow_old_coins: bool,
    /// senders that only carry urgent exits
    #[serde(default)]
    pub exit_only: Vec<String>,
    pub keep_sol: Option<f64>, pub slip_bps: Option<u64>, pub slack_bps: Option<u64>, pub tries_in: Option<u32>, pub cu_price: Option<u64>, pub cu_urgent: Option<u64>, pub cu_price_max: Option<u64>, pub px_gap: Option<f64>, pub dump: Option<f64>, pub fall: Option<f64>, pub retry_ms: Option<u64>,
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
    let missing: Vec<&str> = [("deposit_sol", l.deposit_sol.is_none()), ("max_total_sol", l.max_total_sol.is_none()), ("max_open", l.max_open.is_none()), ("max_deposits", l.max_deposits.is_none()), ("loss_cap_sol", l.loss_cap_sol.is_none()), ("max_exit_slots", l.max_exit_slots.is_none()), ("max_drop_pct", l.max_drop_pct.is_none())].iter().filter(|x| x.1).map(|x| x.0).collect();
    if !missing.is_empty() { bail!("LIVE does not start without every limit of the test in [live]. Missing: {}", missing.join(", ")); }
    let (dep, total, cap, open, count, late, drop) = (l.deposit_sol.unwrap(), l.max_total_sol.unwrap(), l.loss_cap_sol.unwrap(), l.max_open.unwrap(), l.max_deposits.unwrap(), l.max_exit_slots.unwrap(), l.max_drop_pct.unwrap());
    let ok = |x: f64| x.is_finite() && x > 0.0;
    if !ok(dep) || !ok(total) || !ok(cap) || !ok(drop) { bail!("deposit_sol, max_total_sol, loss_cap_sol and max_drop_pct must be above 0"); }
    if dep < 0.02 { bail!("deposit_sol {dep} is under 0.02: the fixed costs would eat it"); }
    if dep > MAX_DEPOSIT_SOL { bail!("deposit_sol {dep} is above this version's ceiling of {MAX_DEPOSIT_SOL} SOL"); }
    if total < dep { bail!("max_total_sol is smaller than deposit_sol"); }
    if !ok(allowed) || total > allowed { bail!("--max-sol {allowed} does not cover the config's max_total_sol {total}"); }
    if open == 0 || open > 20 || count == 0 || count > 1_000 || late == 0 || late > 1_000 || drop > 50.0 { bail!("a limit of the test is out of its range (max_open 1 to 20, max_deposits 1 to 1000, max_exit_slots 1 to 1000, max_drop_pct up to 50)"); }
    if cap > total { bail!("loss_cap_sol {cap} is more than max_total_sol {total}: it could never stop anything in time"); }
    // every open deposit must be able to pay for its way out
    let need = 0.02 * open as f64;
    let keep = l.keep_sol.unwrap_or(need);
    if !ok(keep) || keep < need { bail!("keep_sol {keep} is too little for the exits of {open} open deposits: at least {need}"); }
    let k = Lim { a: lam(dep), total: lam(total), loss_cap: lam(cap), max_open: open, max_deposits: count, max_exit_slots: late, max_drop: drop / 100.0, exit_only: l.exit_only.clone(), keep: lam(keep), slip_bps: l.slip_bps.unwrap_or(d.slip_bps), slack_bps: l.slack_bps.unwrap_or(d.slack_bps), tries_in: l.tries_in.unwrap_or(d.tries_in),
        cu_price: l.cu_price.unwrap_or(d.cu_price), cu_urgent: l.cu_urgent.unwrap_or(d.cu_urgent), cu_price_max: l.cu_price_max.unwrap_or(d.cu_price_max), px_gap: l.px_gap.unwrap_or(d.px_gap), dump: l.dump.unwrap_or(d.dump), fall: l.fall.unwrap_or(d.fall), retry_ns: l.retry_ms.map_or(d.retry_ns, |m| m * 1_000_000), ..d };
    if k.slip_bps > 1_000 || k.slack_bps > 1_000 || !(0.005..0.5).contains(&k.px_gap) || !(0.01..0.9).contains(&k.dump) || !(0.01..0.9).contains(&k.fall) || k.retry_ns < 200_000_000 || k.tries_in == 0 || k.tries_in > 10 { bail!("a limit is out of its range"); }
    let names: Vec<&str> = l.sends.iter().filter(|s| s.enabled).map(|s| s.name.as_str()).collect();
    if let Some(x) = l.exit_only.iter().find(|x| !l.sends.iter().any(|s| s.name == **x)) { bail!("exit_only names \"{x}\", but there is no such [[live.send]]"); }
    if !names.is_empty() && names.iter().all(|n| l.exit_only.iter().any(|x| x == n)) { bail!("every sender is in exit_only: nothing is left for the entries"); }
    Ok(k)
}
/// the node, and behind it the second one: a call that the first does not answer goes to the second
pub fn rpc(l: &Live) -> Result<Rpc> {
    let end = |name: &str, url: &str| -> Result<arbx::rpc::Endpoint> { Ok(arbx::rpc::Endpoint { name: name.into(), url: arbx::config::expand(url).with_context(|| format!("{name}: its address names a variable that is not set"))?, bearer: None }) };
    let mut v = vec![end("rpc_url", &l.rpc_url)?];
    if let Some(b) = l.rpc_backup_url.as_ref().filter(|b| !b.is_empty()) { v.push(end("rpc_backup_url", b)?); }
    let two = v.len() > 1;
    Ok(Rpc::race(v).with_failover(two))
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
pub struct Found { pub coin: Pk, pub side: Pool, pub creator: Pk, pub st: crate::plan::St, pub lp: u64, pub coins: u64, pub facts: Facts, pub norm: Option<(Pk, Last)>, pub slot: u64,
    /// the wallet that opened the pool holds none of its provider tokens any more
    pub left: bool }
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
        // with them, in the same answer: does the operator still hold his provider tokens?
        let mut keys = facts::keys(&pool, &coin);
        keys.push(arbx::pda::ata(&p.creator, &side.lp_mint, &arbx::pda::TOKEN_2022));
        let (slot, a) = rpc.accounts(&keys).await?;
        let mut a: Vec<Acc> = a.into_iter().map(acc).collect();
        let his = a.pop().flatten().filter(|x| x.1.len() >= 72).map_or(0, |x| u64::from_le_bytes(x.1[64..72].try_into().unwrap()));
        let f = facts::judge_at(&pool, &coin, &a, slot);
        let st = facts::state(&p, &a[20], &a[21], (25, 5, 0)).context("the side pool's vaults cannot be read")?;
        let norm = facts::pool(&a[2]).and_then(|q| facts::state(&q, &a[22], &a[23], (20, 5, 5))).map(|s| (npool.pool, Last { slot, base: s.base, quote: s.quote, virt: s.virt, lp: s.lp, proto: s.proto, cr: s.cr, ..Default::default() }));
        let coins = have.iter().find(|h| h.0 == coin).map_or(0, |h| h.1);
        out.push(Found { coin, side, creator: p.creator, st, lp, coins, facts: f, norm, slot, left: his == 0 });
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
    let fresh = bot.pos.is_empty();
    for f in found {
        if let Some((k, l)) = f.norm { bot.core.last.entry(k).or_insert(l); }
        let old = saved["open"].as_array().into_iter().flatten().find(|o| o["pool"].as_str() == Some(&b58(&f.side.pool)));
        let (flow, high) = (old.and_then(|o| o["flow"].as_i64()).unwrap_or(0), old.and_then(|o| o["high"].as_f64()).unwrap_or(0.0));
        if let Some(b) = old.and_then(|o| o["bag"].as_u64()) { bot.core.bags.insert(f.coin, b); }
        let alone = f.lp > 0 && (f.left || f.lp as f64 > 0.3 * f.st.sup as f64);
        bot.log.push(json!({"ev": "deposit found at the start", "pool": b58(&f.side.pool), "coin": b58(&f.coin), "lp": f.lp, "coins": f.coins, "our_share": f.lp as f64 / f.st.sup.max(1) as f64, "flow": flow}));
        let mut x: Story = old.and_then(|o| serde_json::from_value(o["story"].clone()).ok()).unwrap_or_default();
        if let Some(k) = bot.unsettled.iter().position(|y| y.pool == b58(&f.side.pool)) { x = bot.unsettled.remove(k); } // it landed after all
        if let Some(k) = bot.pos.iter().position(|p| p.side.pool == f.side.pool && p.phase == Phase::Done) { x = bot.pos.remove(k).story; }
        let known = x.a > 0;
        if !known { x = Story { n: bot.begun + 1, pool: b58(&f.side.pool), coin: b58(&f.coin), kind: "?".into(), a: bot.lim.a, in_slot: f.slot, ..Default::default() }; bot.begun += 1; bot.used += 1; }
        if alone && x.his_slot == 0 { x.down = true; }
        bot.adopt(high, f.coin, f.side, f.creator, f.st, f.lp, f.coins, flow, f.slot, f.facts, x);
        let i = bot.pos.len() - 1;
        if alone { bot.leave(i, "the operator left while this program was down", true, now, now); bot.judge_exit(i); }
        if !known { bot.halt("a deposit that is not in this folder's ledger was found in the wallet"); }
    }
    // what the ledger calls open and the chain does not know: it never landed, or it was closed in our last moments. Its transactions will tell
    let gone: Vec<Story> = saved["open"].as_array().into_iter().flatten().chain(saved["unsettled"].as_array().into_iter().flatten().filter(|_| fresh)).filter_map(|o| serde_json::from_value::<Story>(if o["story"].is_object() { o["story"].clone() } else { o.clone() }).ok()).filter(|x| x.a > 0 && !bot.pos.iter().any(|p| b58(&p.side.pool) == x.pool)).collect();
    if fresh { bot.unsettled.extend(gone); }
}

/// what the test's folder says before anything is opened: the ledger (None: a new test) and why nothing new may go in
pub struct Folder { pub saved: Value, pub leave_only: Option<String> }
pub fn folder(dir: &Path, wallet: &str, new_test: bool, stop_file: &Path) -> Result<Folder> {
    let p = dir.join("ledger.json");
    let saved = match std::fs::read_to_string(&p) {
        Ok(s) => Some(serde_json::from_str::<Value>(&s).with_context(|| format!("{} cannot be read: it holds the count of deposits and the losses so far. Do not delete it with a deposit open", p.display()))?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| p.display().to_string()),
    };
    match (&saved, new_test) {
        (None, false) => bail!("{} holds no test yet. The first start of a test needs --new-test: the count of deposits and the losses start at zero there. If a test was running, start in ITS folder", dir.display()),
        (Some(_), true) => bail!("{} holds a test already: start without --new-test (it goes on counting), or take a new folder for a new test", dir.display()),
        _ => {}
    }
    if let Some(s) = &saved { if s["wallet"].as_str().is_some_and(|w| w != wallet) { bail!("the ledger in {} belongs to the wallet {}, the config names {wallet}", dir.display(), s["wallet"]); } }
    let leave_only = if let Ok(s) = std::fs::read_to_string(dir.join(STOPPED)) { Some(format!("stopped for good: {}", s.lines().next().unwrap_or("?"))) }
        else if stop_file.exists() { Some(format!("the stop file {} is there", stop_file.display())) } else { None };
    Ok(Folder { saved: saved.unwrap_or(Value::Null), leave_only })
}
/// the sums of an earlier start: they go on counting
pub fn resume(bot: &mut Bot, saved: &Value) {
    bot.realized = saved["realized"].as_i64().unwrap_or(0);
    bot.used = saved["deposits"].as_u64().unwrap_or(0) as u32;
    bot.begun = saved["begun"].as_u64().unwrap_or(0).max(bot.used as u64) as u32;
    bot.balance0 = saved["balance_start"].as_u64();
}
/// to the disk and nowhere else before this returns: an entry goes out only behind it
pub fn write_ledger(dir: &Path, v: &Value, sync: bool) -> Result<()> {
    let (p, t) = (dir.join("ledger.json"), dir.join("ledger.tmp"));
    let mut f = std::fs::File::create(&t)?;
    f.write_all((serde_json::to_string_pretty(v)? + "\n").as_bytes())?;
    if sync { f.sync_all()?; }
    std::fs::rename(&t, &p)?;
    if sync { std::fs::File::open(dir)?.sync_all()?; }
    Ok(())
}
/// the file that keeps the test stopped
pub fn write_stopped(dir: &Path, why: &str) -> Result<()> {
    let p = dir.join(STOPPED);
    if p.exists() { return Ok(()); }
    let text = format!("{why}\n{}\n\nThe program leaves every open deposit and puts nothing new in, also after a restart.\nOnly you decide whether the test goes on: read `lpbot report {}` first, then delete this file and start again.\nThe count of deposits and the losses so far stay in ledger.json.\n", pkt(now_ns() / 1_000_000_000), dir.display());
    let mut f = std::fs::File::create(&p)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    Ok(())
}

/// the driver's way out: the senders, and what they say back
struct Wire { paths: Arc<send::Paths>, rt: tokio::runtime::Handle, rpc: Rpc, dir: PathBuf, attempt: u64, ftx: crossbeam_channel::Sender<(Pk, Facts)>, stx: crossbeam_channel::Sender<send::Sent> }
impl Wire {
    fn fire(&mut self, bot: &mut Bot, v: Vec<Out>) {
        if v.is_empty() { return; }
        let mut copies = Vec::new();
        for o in v {
            bot.log.push(json!({"ev": "sent", "tag": o.tag, "lane": bot.lanes[o.lane].name, "sig": bs58::encode(o.sig).into_string(), "pool": b58(&o.pool)}));
            copies.push(send::Copy { path: o.lane, raw: Arc::new(o.raw), tip: None, blockhash_slot: None, leader_kind: None });
        }
        self.attempt += 1;
        let _g = self.rt.enter();
        let (h, stx) = (self.paths.fire(self.attempt, copies, send::Prio::default()), self.stx.clone());
        self.rt.spawn(async move { if let Ok(f) = h.await { for c in f.copies { let _ = stx.send(c); } } });
    }
}

pub fn run(a: &Args, k: Cfg) -> Result<()> {
    let cfgp = a.need("--config")?;
    if !a.has("--start-live") { bail!("LIVE is off: it needs --start-live and --max-sol SOL on the command line (WATCH: lpbot watch --feed {cfgp} --out DIR)"); }
    let allowed: f64 = a.num("--max-sol", 0.0)?;
    let f = watch::load(&cfgp)?;
    let l: Live = f.live.clone().context("no [live] section in the config")?.try_into().context("[live]")?;
    let lim = limits(&l, allowed)?;
    let k = Cfg { allow_old: l.allow_old_coins, ..k };
    if l.wallet_keystore.is_empty() || l.wallet.is_empty() { bail!("[live] wallet and wallet_keystore are needed"); }
    let me: Pk = bs58::decode(&l.wallet).into_vec().ok().and_then(|w| w.try_into().ok()).with_context(|| format!("[live] wallet \"{}\" is not an address", l.wallet))?;
    if !l.sends.iter().any(|s| s.enabled) { bail!("[live] has no [[live.send]]"); }
    let stop_file = PathBuf::from(l.stop_file.clone().unwrap_or_else(|| "LPBOT_STOP".into()));
    let dir = PathBuf::from(a.need("--out")?);
    std::fs::create_dir_all(&dir)?;
    // two programs with one ledger would both count from the same number
    let one = std::fs::File::create(dir.join("running.lock"))?;
    if one.try_lock().is_err() { bail!("another lpbot is running in {}", dir.display()); }
    let Folder { saved, leave_only } = folder(&dir, &l.wallet, a.has("--new-test"), &stop_file)?;
    println!("LPBOT LIVE: wallet {}, {} SOL a deposit, {} SOL in all, at most {} at once, {} deposits in the whole test ({} used), stops for good after a loss of {} SOL (so far {:+.4}), an exit later than {} slots, or a deposit {} % down. Older coins: {}",
        l.wallet, lim.a as f64 / 1e9, lim.total as f64 / 1e9, lim.max_open, lim.max_deposits, saved["deposits"].as_u64().unwrap_or(0), lim.loss_cap as f64 / 1e9, saved["realized"].as_f64().unwrap_or(0.0) / 1e9, lim.max_exit_slots, 100.0 * lim.max_drop, if k.allow_old { "yes" } else { "only on paper" });
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build()?;
    let rpc = rpc(&l)?;
    // stopped, and nothing of ours lies anywhere: there is nothing to do, and the key stays closed
    if let Some(w) = &leave_only {
        let found = rt.block_on(recover(&rpc, &me, &known(&saved))).context("looking for open deposits on chain")?;
        if found.is_empty() { bail!("nothing is started: {w}. No deposit is open. Read `lpbot report {}`; to go on, remove {}", dir.display(), if dir.join(STOPPED).exists() { dir.join(STOPPED) } else { stop_file }.display()); }
        println!("{w}. {} deposit(s) are still open: this start only leaves them, nothing new goes in", found.len());
    }
    // the same loader as the engine: the keystore file, the passphrase from the terminal, the key only in this process
    let key = {
        arbx::wallet::harden_process();
        let blob = std::fs::read_to_string(&l.wallet_keystore).with_context(|| format!("reading {}", l.wallet_keystore))?;
        let pass = arbx::wallet::read_pass()?;
        arbx::wallet::keypair(&arbx::wallet::decrypt(&blob, pass.as_bytes())?)?
    };
    if me != *key.verifying_key().as_bytes() { bail!("{} holds {}, but [live] wallet is {}", l.wallet_keystore, b58(key.verifying_key().as_bytes()), l.wallet); }
    let (paths, notes) = rt.block_on(send::Paths::new(&l.sends, send::PathsOpts { queue_ms: 0, payer: Some(me) }, arbx::rec::Rec::off(), true))?;
    for n in &notes { println!("{n}"); }
    if paths.list.is_empty() { bail!("no sender could be opened"); }
    let lanes: Vec<Lane> = paths.list.iter().map(|p| Lane { name: p.name.clone(), tips: p.tip_accounts().to_vec(), tip: p.tip_lamports_cfg() }).collect();
    if lanes.iter().all(|x| lim.exit_only.contains(&x.name)) { bail!("only exit_only senders could be opened: nothing is left for the entries"); }

    let mut j = std::io::BufWriter::new(std::fs::OpenOptions::new().create(true).append(true).open(dir.join("journal.jsonl"))?);
    let mut core = Core::new(Cfg { hindsight: false, a: lim.a as f64 / 1e9, ..k });
    let mut gr = Grads::open(&dir.join("grads.jsonl"), &mut core)?;
    let mut bot = Bot::new(key, lim.clone(), lanes, core);
    resume(&mut bot, &saved);
    if let Some(w) = &leave_only { bot.halt(w); }

    // reading beside the main loop: blockhash (and the node's slot) every second, balance every five, a new pool's accounts on demand
    let stop = Arc::new(AtomicBool::new(false));
    let bh: Arc<Mutex<([u8; 32], u64, u64)>> = Arc::new(Mutex::new(([0; 32], 0, 0)));
    let bal = Arc::new(AtomicU64::new(u64::MAX));
    let (t, (h, s)) = (now_ns(), rt.block_on(blockhash(&rpc)).context("the first blockhash")?);
    *bh.lock().unwrap() = (h, t, s);
    bot.bh = (h, t);
    {
        let (rpc, bh, stop) = (rpc.clone(), bh.clone(), stop.clone());
        rt.spawn(async move { while !stop.load(Relaxed) { let t = now_ns(); if let Ok((h, s)) = blockhash(&rpc).await { let mut g = bh.lock().unwrap(); if g.1 < t { *g = (h, t, s); } } tokio::time::sleep(Duration::from_millis(1000)).await; } });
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
    let mut look = watch::Look::with(self::rpc(&l)?, stop.clone())?;
    let sh = feed::start(&f.feeds, Some(me), stop.clone(), tx);
    paths.start(stop.clone(), Duration::from_secs(5), |s| eprintln!("{s}"));
    let (stx, srx) = crossbeam_channel::unbounded::<send::Sent>();
    let mut wire = Wire { paths: paths.clone(), rt: rt.handle().clone(), rpc: rpc.clone(), dir: dir.clone(), attempt: 0, ftx, stx };
    let started = now_ns();
    bot.last_msg = started;
    writeln!(j, "{}", json!({"ev": "start", "at": pkt(started / 1_000_000_000), "mode": "LIVE", "wallet": l.wallet, "limits": format!("{lim:?}"), "older_coins": bot.core.k.allow_old, "deposits_used": bot.used, "realized": bot.realized as f64 / 1e9, "leave_only": leave_only, "senders": paths.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "found": found.len()}))?;
    take_over(&mut bot, found, &saved, now_ns());
    write_ledger(&dir, &bot.state(), true).context("the ledger cannot be written")?;
    let (ltx, lrx) = crossbeam_channel::unbounded::<(u64, Vec<(Pk, u64, u64)>)>();
    let (rtx, rrx) = crossbeam_channel::unbounded::<Vec<Found>>();
    // our transactions through the node: what landed, the message the stream did not bring; the wallet's numbers of a finished deposit
    let (ntx, nrx) = crossbeam_channel::unbounded::<Node>();
    let asking = Arc::new(AtomicBool::new(false));
    for x in bot.unsettled.clone() { ask_wallet(&rt, &rpc, me, x, &bot, ntx.clone(), if leave_only.is_some() { 0 } else { 60 }); }
    let (mut last_look, mut last_ask, mut last_try) = (Instant::now(), Instant::now(), None::<Instant>);
    let (mut once, mut last_stat, mut last_tick, mut halted, mut idle, mut written) = (Once::default(), Instant::now() - Duration::from_secs(60), Instant::now(), None::<Instant>, None::<Instant>, dir.join(STOPPED).exists());
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) { Ok(m) => if once.first(&m.tx.sig) { bot.on_msg(m, now_ns()); }, Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}, Err(_) => bot.halt("the feed threads ended") }
        flush(&mut bot, &mut wire, &mut j)?;
        if last_tick.elapsed() >= Duration::from_millis(20) {
            last_tick = Instant::now();
            { let g = *bh.lock().unwrap(); if g.1 > bot.bh.1 { bot.bh = (g.0, g.1); bot.node_at(g.2, now_ns()); } }
            // the sender that goes straight to the block leader looks up the leader of THIS slot (in the engine somebody else sets it)
            let top = bot.core.top.max(bot.node.0); if top > 0 { send::tpu::SLOT.store(top, Relaxed); }
            let b = bal.swap(u64::MAX, Relaxed);
            if b != u64::MAX { bot.balance = Some(b); if bot.balance0.is_none() { bot.balance0 = Some(b); } }
            while let Ok((p, f)) = frx.try_recv() { bot.took(p, f, now_ns()); }
            while let Ok(v) = prx.try_recv() { if bot.programs.as_ref() != Some(&v) { bot.log.push(json!({"ev": "programs", "no": v})); bot.programs = Some(v); } }
            while let Ok(c) = srx.try_recv() {
                let s: Option<[u8; 64]> = c.sig.as_ref().and_then(|s| bs58::decode(s).into_vec().ok()?.try_into().ok());
                if let Some(s) = s.filter(|_| c.t_sent > 0) { bot.sent_at(&s, c.t_sent); }
                if !c.ok { bot.log.push(json!({"ev": "a sender did not take it", "lane": c.path, "sig": c.sig, "why": c.reply.as_deref().map(arbx::rpc::scrub)})); }
            }
            look.turn(&mut bot.core);
            // money on its way, and the stream has not said that it landed: ask the node
            if last_ask.elapsed() >= Duration::from_millis(400) && !asking.load(Relaxed) {
                last_ask = Instant::now();
                let v = bot.unseen(now_ns());
                if !v.is_empty() { asking.store(true, Relaxed); let (rpc, ntx, asking) = (rpc.clone(), ntx.clone(), asking.clone()); rt.spawn(async move { ask_node(&rpc, v, &ntx).await; asking.store(false, Relaxed); }); }
            }
            while let Ok(n) = nrx.try_recv() { match n {
                Node::Landed(sig, slot, ok) => bot.landed_hint(&sig, slot, ok, now_ns()),
                Node::Tx(m) => if once.first(&m.tx.sig) { bot.on_node(*m, now_ns()); },
                Node::Wallet(pool, r) => bot.settled(pool, r),
            } }
            for x in bot.to_settle(now_ns()) { ask_wallet(&rt, &rpc, me, x, &bot, ntx.clone(), 0); }
            // the wallet on chain against our own picture; every three seconds while an exit is under way and the stream says nothing
            let blind = now_ns().saturating_sub(bot.last_msg) > lim.silent_ns && bot.open_count() > 0;
            if last_look.elapsed() > Duration::from_secs(if blind { 3 } else { 20 }) {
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
            flush(&mut bot, &mut wire, &mut j)?;
        }
        // STOPPED FOR GOOD: the exits are on their way already, now the file
        if bot.trip.is_some() && !written && last_try.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            last_try = Some(Instant::now());
            match write_stopped(&dir, bot.trip.as_deref().unwrap_or("?")) { Ok(()) => written = true, Err(e) => eprintln!("{STOPPED} cannot be written: {e:#}") }
        }
        if !bot.records.is_empty() {
            let mut x = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("exits.jsonl"))?;
            for v in std::mem::take(&mut bot.records) { writeln!(x, "{v}")?; }
            x.sync_all()?;
            bot.dirty = true;
        }
        if bot.dirty { bot.dirty = false; if let Err(e) = write_ledger(&dir, &bot.state(), false) { eprintln!("the ledger cannot be written: {e:#}"); bot.halt("the ledger cannot be written"); } }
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
            let quiet = bot.idle() || (bot.open_count() == 0 && bot.pos.iter().all(|p| now_ns() > p.until_ns + 60_000_000_000));
            // the records wait for the wallet's own transactions, but not for ever: what is missing is asked again at the next start
            if !quiet { idle = None; } else if !bot.settling() || idle.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(25) { if bot.records.is_empty() { break; } }
            // it never walks away from an open deposit by itself; it says so once a minute
            if t.elapsed() > Duration::from_secs(60) && bot.open_count() > 0 { halted = Some(Instant::now()); eprintln!("{}: still {} deposit(s) open, still trying to leave", pkt(now_ns() / 1_000_000_000), bot.open_count()); }
        }
    }
    stop.store(true, Relaxed);
    flush(&mut bot, &mut wire, &mut j)?;
    writeln!(j, "{}", json!({"ev": "end", "at": pkt(now_ns() / 1_000_000_000), "why": bot.stop, "realized": bot.realized as f64 / 1e9, "deposits_used": bot.used}))?;
    j.flush()?;
    write_ledger(&dir, &bot.state(), true)?;
    println!("LPBOT ended: {} | the test so far: {} of {} deposits, {:+.6} SOL", bot.stop.clone().unwrap_or_default(), bot.used, lim.max_deposits, bot.realized as f64 / 1e9);
    if let Ok(r) = crate::record::report(&dir) { println!("\n{r}"); }
    Ok(())
}
/// the newest blockhash and the node's slot behind it
async fn blockhash(rpc: &Rpc) -> Result<([u8; 32], u64)> {
    let r = rpc.call("getLatestBlockhash", json!([{"commitment": "confirmed"}])).await?;
    let h = bs58::decode(r["value"]["blockhash"].as_str().context("no blockhash")?).into_vec()?.try_into().ok().context("not a blockhash")?;
    Ok((h, r["context"]["slot"].as_u64().unwrap_or(0)))
}
enum Node { Landed([u8; 64], u64, bool), Tx(Box<Msg>), Wallet(Pk, Option<Settled>) }
/// the statuses of our transactions, and the whole transaction of each one that went through (the node has it a moment later)
async fn ask_node(rpc: &Rpc, sigs: Vec<[u8; 64]>, out: &crossbeam_channel::Sender<Node>) {
    let Ok(v) = node::landed(rpc, &sigs).await else { return };
    for (sig, slot, ok) in v {
        let _ = out.send(Node::Landed(sig, slot, ok));
        if !ok { continue; }
        let (rpc, out) = (rpc.clone(), out.clone());
        tokio::spawn(async move { for _ in 0..40 { if let Ok(Some((m, _))) = node::transaction(&rpc, &sig).await { let _ = out.send(Node::Tx(Box::new(m))); return; } tokio::time::sleep(Duration::from_millis(250)).await; } });
    }
}
/// the wallet's own numbers of one finished deposit, a few tries
fn ask_wallet(rt: &tokio::runtime::Runtime, rpc: &Rpc, me: Pk, x: Story, bot: &Bot, out: crossbeam_channel::Sender<Node>, wait: u64) {
    let Some(pool) = bs58::decode(&x.pool).into_vec().ok().and_then(|p| <Pk>::try_from(p).ok()) else { return };
    let other: rustc_hash::FxHashSet<String> = bot.pos.iter().map(|p| &p.story).chain(bot.unsettled.iter()).filter(|y| y.pool != x.pool).flat_map(|y| y.sigs.iter().cloned()).collect();
    let (rpc, tries) = (rpc.clone(), if bot.stop.is_some() { 4 } else { 12 });
    rt.spawn(async move {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let mut why = String::new();
        for i in 0..tries {
            if i > 0 { tokio::time::sleep(Duration::from_secs(if tries > 4 { 10 } else { 3 })).await; }
            match node::settle(&rpc, me, &x, &other).await { Ok(r) => { let _ = out.send(Node::Wallet(pool, Some(r))); return; } Err(e) => why = format!("{e:#}") }
        }
        eprintln!("deposit {}: the wallet's transactions could not be read: {}", x.n, arbx::rpc::scrub(&why));
        let _ = out.send(Node::Wallet(pool, None));
    });
}
/// hand the bot's transactions to the senders and its questions to the RPC; write its journal. Exits first; an entry only behind the ledger
fn flush(bot: &mut Bot, w: &mut Wire, j: &mut impl Write) -> Result<()> {
    if !bot.acts.is_empty() {
        let (mut out, mut ins) = (Vec::new(), Vec::new());
        for a in std::mem::take(&mut bot.acts) {
            match a {
                Act::Send(o) => if o.tag == "in" { ins.push(o) } else { out.push(o) },
                Act::Facts { pool, coin } => { let (rpc, ftx) = (w.rpc.clone(), w.ftx.clone()); w.rt.spawn(async move { for _ in 0..5 { if let Ok((slot, a)) = rpc.accounts(&facts::keys(&pool, &coin)).await { let a: Vec<Acc> = a.into_iter().map(acc).collect(); let _ = ftx.send((pool, facts::judge_at(&pool, &coin, &a, slot))); return; } tokio::time::sleep(Duration::from_secs(2)).await; } }); }
            }
        }
        w.fire(bot, out);
        if !ins.is_empty() {
            match write_ledger(&w.dir, &bot.state(), true) {
                Ok(()) => { bot.ledger_first = false; w.fire(bot, ins); }
                Err(e) => { bot.log.push(json!({"ev": "no entry: the ledger cannot be written", "why": format!("{e:#}")})); bot.halt("the ledger cannot be written"); }
            }
        }
    }
    if !bot.log.is_empty() || !bot.core.out.is_empty() {
        let at = pkt(now_ns() / 1_000_000_000);
        for mut v in std::mem::take(&mut bot.log).into_iter().chain(std::mem::take(&mut bot.core.out)) { v["at"] = json!(at); writeln!(j, "{v}")?; }
        j.flush()?;
    }
    Ok(())
}
