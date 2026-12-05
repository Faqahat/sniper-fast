//! dbc_bot (dbc1 v0): an independent, minimal, LOG-ONLY bot for Meteora's Dynamic Bonding Curve
//! (`dbcij3LWUppWqq96dh6gJWwBifmcGfLSB5D4DuSMaqN`). It measures whether we see a pool creation early enough to land a buy in
//! the creation slot or the next one. It reads no wallet, signs nothing and sends nothing.
//!
//!   dbc_bot --config dbc1_fra.toml --env-file /path/.env            run on the feeds of the config (log mode)
//!   dbc_bot --config dbc1_fra.toml --check-config                   parse the config, say what would run, exit
//!   dbc_bot --replay <txs_*.jsonl.gz ...> --replay-configs <configs.jsonl> --out <dir> [--config f.toml]
//!
//! What it writes (per UTC day, in `out_dir`; formats in /home/it/sniper-handoff/dbc1/JOURNAL.md):
//!   dbc1_rx_YYYYMMDD.tsv      per feed, the first receive time of every transaction that names the DBC program
//!   dbc1_slots_YYYYMMDD.tsv   per finished slot: leader, and per feed the first / last arrival and the slot statuses
//!   dbc1_events_YYYYMMDD.jsonl creations (decision, plans), config fetches, plan self-checks, pool tracking, status, faults
//!   dbc1_YYYYMMDD.log         the human log: a status line every 60 s and a line for every fault
//!   dbc1_configs.jsonl        every PoolConfig account fetched (the next start's cache)
//!
//! Feeds are the engine's `[[feed]]` blocks (jito-entries, yellowstone-deshred, yellowstone-tx). Tokens come from the env var a
//! block names (`token_env`), read from the process environment or the `--env-file`; URLs and tokens are never logged.
#![recursion_limit = "1024"]
mod cfg;
mod core;
mod ix;
mod journal;
mod math;
mod net;
mod plan;
mod replay;
#[cfg(test)]
mod tests;

use crate::core::{Core, CoreCfg, FeedInfo, FeedKind, FeedStats, Msg};
use anyhow::{bail, Context, Result};
use arbx::tx::Pk;
use rustc_hash::FxHashMap;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

pub const VERSION: &str = "dbc1-v0";
const PUBLIC_RPC: &str = "https://api.mainnet-beta.solana.com";

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct BotCfg {
    /// "log" (the only mode built). "live" refuses to start
    mode: String,
    /// where the journal goes
    out_dir: String,
    /// KEY=VALUE file with the feed tokens (same file the engine uses); `--env-file` overrides
    env_file: Option<String>,
    /// the name of an env var holding the whole RPC URL (wins over `rpc_url`)
    rpc_url_env: Option<String>,
    /// the RPC URL; `${NAME}` is expanded from the environment. Neither set: the public RPC
    rpc_url: Option<String>,
    /// hard cap on the bot's RPC calls per second (all methods together)
    rpc_max_per_s: f64,
    /// follow every new pool this many slots
    track_slots: u64,
    /// stop the receive-time tape below this much free disk (GB)
    min_free_gb: f64,
    /// status line period (s)
    status_every_s: u64,
    /// a slot is written once nothing of it arrived for this long (ms) and a newer slot exists
    slot_finish_ms: u64,
    /// config pubkeys (one per line) and / or jsonl lines {"k": pubkey, "d": base64 account data} to know before the first creation
    config_seed_file: Option<String>,
    /// when a config is not on the RPC yet, ask again this many ms after the request (a fresh config exists only once its
    /// creation ran)
    config_fetch_retry_ms: Vec<u64>,
    /// configs that were not found on the RPC are asked for again this often (s; at least 600, 0 = never)
    config_refresh_s: u64,
    /// tokio worker threads
    worker_threads: usize,
    /// replay only: the executed feed's delay and the simulated config fetch time (ms)
    replay_exec_lag_ms: u64,
    replay_fetch_ms: u64,
    filter: cfg::FilterCfg,
    plan: plan::PlanCfg,
    feed: Vec<FeedCfg>,
}

impl Default for BotCfg {
    fn default() -> Self {
        BotCfg { mode: "log".into(), out_dir: "dbc1_out".into(), env_file: None, rpc_url_env: None, rpc_url: None, rpc_max_per_s: 5.0, track_slots: 300, min_free_gb: 5.0,
            status_every_s: 60, slot_finish_ms: 3000, config_seed_file: None, config_fetch_retry_ms: vec![150, 300, 500, 800, 1200, 2000, 3500, 6000, 10_000], config_refresh_s: 600, worker_threads: 2,
            replay_exec_lag_ms: 350, replay_fetch_ms: 120, filter: Default::default(), plan: Default::default(), feed: Vec::new() }
    }
}

/// One `[[feed]]` block: the engine's `config::Feed` keys (the ones dbc_bot does not use are accepted and ignored)
#[derive(Debug, Deserialize, Clone)]
struct FeedCfg {
    name: String,
    kind: String,
    #[serde(default = "yes")] enabled: bool,
    url: Option<String>,
    /// the whole URL from an env var (for endpoints that embed a key)
    url_env: Option<String>,
    token_env: Option<String>,
    token_header: Option<String>,
    #[serde(default)] account_include: Vec<String>,
    /// yellowstone kinds: also subscribe slot statuses (default true; the bot falls back to false if the provider refuses)
    slots: Option<bool>,
    /// yellowstone-tx: false = successful transactions only; true or absent = failed ones too
    failed: Option<bool>,
    // engine keys with no meaning here
    #[serde(default)] #[allow(dead_code)] bind: Option<String>,
    #[serde(default)] #[allow(dead_code)] group: Option<String>,
    #[serde(default)] #[allow(dead_code)] port: Option<u16>,
    #[serde(default)] #[allow(dead_code)] interface: Option<String>,
    #[serde(default)] #[allow(dead_code)] allowed_src: Vec<String>,
    #[serde(default)] #[allow(dead_code)] split_include: bool,
    #[serde(default)] #[allow(dead_code)] max_accounts: Option<usize>,
}
fn yes() -> bool { true }

/// names inside `${...}` of a string
fn placeholders(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("${") {
        let Some(j) = rest[i..].find('}') else { break };
        out.push(rest[i + 2..i + j].to_string());
        rest = &rest[i + j + 1..];
    }
    out
}

/// Put the env vars the config names (and only those) from the env file into the process environment. Values are never printed.
/// Returns the values (for redaction)
fn load_env(path: Option<&str>, wanted: &HashSet<String>) -> Result<Vec<String>> {
    if let Some(p) = path {
        let it = dotenvy::from_path_iter(p).map_err(|e| anyhow::anyhow!("--env-file: cannot read the file ({})", match e { dotenvy::Error::Io(i) => i.kind().to_string(), _ => "parse error".into() }))?;
        for (k, v) in it.filter_map(|x| x.ok()) {
            if wanted.contains(&k) && std::env::var(&k).map_or(true, |x| x.trim().is_empty()) { std::env::set_var(&k, v); }
        }
    }
    Ok(wanted.iter().filter_map(|k| std::env::var(k).ok()).map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string()).filter(|v| !v.is_empty()).collect())
}

struct Args { config: Option<String>, env_file: Option<String>, out: Option<String>, replay: Vec<String>, replay_configs: Option<String>, check: bool, quiet: bool,
    sim_config: Option<String>, sim_mint: Option<String>, sim_payer: Option<String>, sim_size: f64 }

fn parse_args() -> Result<Args> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut r = Args { config: None, env_file: None, out: None, replay: Vec::new(), replay_configs: None, check: false, quiet: false, sim_config: None, sim_mint: None, sim_payer: None, sim_size: 0.1 };
    let mut i = 0;
    let val = |i: &mut usize, k: &str| -> Result<String> { *i += 1; a.get(*i).cloned().with_context(|| format!("{k} needs a value")) };
    while i < a.len() {
        match a[i].as_str() {
            "--config" => r.config = Some(val(&mut i, "--config")?),
            "--env-file" => r.env_file = Some(val(&mut i, "--env-file")?),
            "--out" => r.out = Some(val(&mut i, "--out")?),
            "--replay-configs" => r.replay_configs = Some(val(&mut i, "--replay-configs")?),
            "--replay" => { while i + 1 < a.len() && !a[i + 1].starts_with("--") { i += 1; r.replay.push(a[i].clone()); } if r.replay.is_empty() { bail!("--replay needs tape files"); } }
            "--check-config" => r.check = true,
            "--sim-config" => r.sim_config = Some(val(&mut i, "--sim-config")?),
            "--sim-mint" => r.sim_mint = Some(val(&mut i, "--sim-mint")?),
            "--sim-payer" => r.sim_payer = Some(val(&mut i, "--sim-payer")?),
            "--sim-size" => r.sim_size = val(&mut i, "--sim-size")?.parse().context("--sim-size is a number of SOL")?,
            "--quiet" => r.quiet = true,
            "--version" => { println!("{VERSION} (commit {}{})", option_env!("ARBX_GIT_COMMIT").unwrap_or("unknown"), if option_env!("ARBX_GIT_DIRTY") == Some("true") { ", dirty" } else { "" }); std::process::exit(0); }
            "--help" | "-h" => { println!("dbc_bot {VERSION}: log-only Meteora DBC bot\n  --config FILE [--env-file FILE] [--out DIR] [--check-config] [--quiet]\n  --replay FILES... --replay-configs FILE --out DIR [--config FILE]\n  --sim-config CONFIG --sim-mint MINT --sim-payer PUBKEY [--sim-size SOL] [--config FILE]   simulate a buy + sell plan on a live pool (RPC simulateTransaction, nothing is sent)"); std::process::exit(0); }
            x => bail!("unknown argument {x} (see --help)"),
        }
        i += 1;
    }
    Ok(r)
}

fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s.trim()).into_vec().ok()?.try_into().ok() }

/// A seed / cache file: lines that are a pubkey (to fetch) or {"k": pubkey, "d": base64} (known). Returns (known, to fetch)
fn read_cfg_file(path: &Path) -> Result<(Vec<(Pk, Vec<u8>)>, Vec<Pk>)> {
    use base64::Engine;
    use std::io::BufRead;
    let f = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let (mut known, mut keys) = (Vec::new(), Vec::new());
    for l in std::io::BufReader::new(f).lines() {
        let l = l?;
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { continue; }
        if l.starts_with('{') {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else { continue };
            let (Some(k), Some(d)) = (v["k"].as_str().and_then(pk_of), v["d"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok())) else { continue };
            known.push((k, d));
        } else if let Some(k) = pk_of(l.split_whitespace().next().unwrap_or("")) { keys.push(k); }
    }
    Ok((known, keys))
}

/// The RPC URL: the env var `rpc_url_env` names, else `rpc_url` with `${NAME}` expanded, else the public RPC. Returns (url, what
/// to call it in the log: never the URL itself)
fn resolve_rpc(bc: &BotCfg, notes: &mut Vec<(bool, String)>) -> Result<(String, String)> {
    Ok(match (&bc.rpc_url_env, &bc.rpc_url) {
        (Some(k), _) if std::env::var(k).is_ok_and(|v| !v.trim().is_empty()) => (std::env::var(k).unwrap().trim().to_string(), format!("env var {k}")),
        (_, Some(u)) => match arbx::config::expand(u) { Some(x) => (x, "the config's rpc_url".to_string()), None => bail!("rpc_url: an env var named in it is not set") },
        (Some(k), None) => { notes.push((true, format!("rpc_url_env {k} is not set: using the public RPC"))); (PUBLIC_RPC.to_string(), "the public RPC (fallback)".to_string()) }
        (None, None) => (PUBLIC_RPC.to_string(), "the public RPC (fallback)".to_string()),
    })
}

fn url_secrets(url: &str, secrets: &mut Vec<String>) {
    if url == PUBLIC_RPC { return; }
    secrets.push(url.to_string());
    if let Some(h) = url.split("://").nth(1) { secrets.push(h.split(['/', '?']).next().unwrap_or(h).to_string()); }
}

/// `--sim-config`: build the buy plan and the sell plan for a live pool from its accounts on the RPC and run them in ONE
/// simulated transaction (simulateTransaction, sigVerify off, blockhash replaced; nothing is signed or sent). The program's own
/// swap events in the simulation are compared with the plans' expected outputs.
fn simulate(args: &Args, bc: &BotCfg) -> Result<()> {
    use base64::Engine;
    let mut plan_cfg = bc.plan.clone();
    if let Some(p) = &args.sim_payer { plan_cfg.payer = Some(p.clone()); }
    if plan_cfg.payer.is_none() { bail!("--sim-payer PUBKEY (or [plan] payer) is needed: a funded wallet's PUBLIC key"); }
    plan_cfg.sizes_sol = vec![args.sim_size];
    let planner = plan::Planner::new(plan_cfg)?;
    let config = pk_of(args.sim_config.as_deref().unwrap_or("")).context("--sim-config is not a public key")?;
    let mint = pk_of(args.sim_mint.as_deref().context("--sim-mint MINT is needed")?).context("--sim-mint is not a public key")?;
    let mut wanted: HashSet<String> = bc.rpc_url_env.iter().cloned().collect();
    if let Some(u) = &bc.rpc_url { wanted.extend(placeholders(u)); }
    let mut secrets = load_env(args.env_file.as_deref().or(bc.env_file.as_deref()), &wanted)?;
    let mut notes = Vec::new();
    let (url, src) = resolve_rpc(bc, &mut notes)?;
    url_secrets(&url, &mut secrets);
    net::set_secrets(secrets);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let rpc = net::RpcLite::new(url, bc.rpc_max_per_s.min(1.0));
        let e = |s: String| anyhow::anyhow!(s);
        let c = cfg::decode(&rpc.account(&config).await.map_err(e)?.context("no such config account")?).map_err(|w| anyhow::anyhow!("not a PoolConfig: {w}"))?;
        let pool = ix::pool_pda(&config, &mint, &c.quote_mint);
        let pd = rpc.account(&pool).await.map_err(e)?.context("no pool of this config and mint")?;
        if pd.len() < 312 { bail!("the pool account is too short"); }
        let u64_at = |o: usize| u64::from_le_bytes(pd[o..o + 8].try_into().unwrap());
        let (sqrt_price, activation, quote_reserve, pool_type) = (u128::from_le_bytes(pd[280..296].try_into().unwrap()), u64_at(296), u64_at(240), pd[304]);
        let slot = rpc.call("getSlot", serde_json::json!([{ "commitment": "processed" }])).await.map_err(e)?.as_u64().unwrap_or(0);
        let point = if c.activation_type == 0 { slot } else { arbx::feeds::clock::real_ns() / 1_000_000_000 };
        println!("rpc: {src}; pool {} of config {} (class {}), token type {}, fee {:.4}%, quote reserve {:.6} of {:.3} SOL threshold, slot {slot}", ix::b58(&pool), ix::b58(&config),
            cfg::Filter::new(bc.filter.clone())?.class(&c), pool_type, c.fee0() * 100.0, quote_reserve as f64 / 1e9, c.mig_quote_thr as f64 / 1e9);
        if quote_reserve >= c.mig_quote_thr { bail!("the curve is complete: nothing to simulate"); }
        let view = plan::PoolView { cfg: &c, config_key: config, base_mint: mint, quote_mint: c.quote_mint, token2022: pool_type == 1, token_quote_program: *arbx::pda::TOKEN_PROGRAM,
            sqrt_price, activation, point, points_per_slot: 0.0 };
        let buy = planner.buy(&view, planner.sizes[0]).map_err(|x| anyhow::anyhow!("buy plan: {x:?}"))?;
        let sell = planner.sell(&view, &buy).map_err(|x| anyhow::anyhow!("sell plan: {x:?}"))?;
        // one transaction: the whole buy up to its swap, then the sell from its swap on (both closes at the end)
        let mut ixs: Vec<ix::Instruction> = buy.ixs[..=buy.swap_index].to_vec();
        ixs.extend_from_slice(&sell.ixs[sell.swap_index..]);
        let (tx, _) = plan::compile_unsigned(&planner.payer, &ixs, &[0u8; 32]);
        println!("plan: buy {} lamports -> expect {} tokens (min {}), sell them -> expect {} lamports; {} instructions, {} bytes", buy.amount_in, buy.expected_out, buy.min_out,
            sell.expected_out, ixs.len(), tx.len());
        let r = rpc.call("simulateTransaction", serde_json::json!([base64::engine::general_purpose::STANDARD.encode(&tx), { "sigVerify": false, "replaceRecentBlockhash": true,
            "encoding": "base64", "commitment": "processed", "innerInstructions": true }])).await.map_err(e)?;
        let v = &r["value"];
        println!("simulation: err {}, units consumed {}", v["err"], v["unitsConsumed"]);
        let mut outs = Vec::new();
        for g in v["innerInstructions"].as_array().into_iter().flatten() {
            for i in g["instructions"].as_array().into_iter().flatten() {
                let Some(d) = i["data"].as_str().and_then(|d| bs58::decode(d).into_vec().ok()) else { continue };
                if let Some(ix::Event::Swap(sw)) = ix::decode_event(&d) { outs.push(sw); }
            }
        }
        for (i, sw) in outs.iter().enumerate() {
            let want = if i == 0 { buy.expected_out } else { sell.expected_out };
            println!("  swap event {}: dir {} in {} out {} fees {} -> plan expected {} ({})", i, sw.dir, sw.in_incl, sw.out, sw.trading_fee + sw.protocol_fee + sw.referral_fee, want,
                if sw.out == want { "EXACT" } else { "DIFFERENT" });
        }
        if !v["err"].is_null() || outs.len() != 2 {
            for l in v["logs"].as_array().into_iter().flatten().rev().take(14).collect::<Vec<_>>().into_iter().rev() { println!("  log: {}", l.as_str().unwrap_or("")); }
        }
        println!("result: {}", if v["err"].is_null() && outs.len() == 2 && outs[0].out == buy.expected_out && outs[1].out == sell.expected_out { "PLAN RUNS, outputs exact" }
            else if v["err"].is_null() { "plan runs; outputs differ from the plan (the pool moved, or see the events)" } else { "simulation FAILED (see the logs)" });
        Ok(())
    })
}

fn main() {
    if let Err(e) = run() {
        eprintln!("dbc_bot: {}", net::safe(&format!("{e:#}")));
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args = parse_args()?;
    let bc: BotCfg = match &args.config {
        Some(p) => toml::from_str(&std::fs::read_to_string(p).with_context(|| format!("read {p}"))?).map_err(|e| anyhow::anyhow!("config {p}: {}", e.message()))?,
        None if !args.replay.is_empty() || args.sim_config.is_some() => BotCfg::default(),
        None => bail!("--config FILE is required (see --help)"),
    };
    match bc.mode.as_str() {
        "log" => {}
        "live" => { eprintln!("dbc_bot: mode = \"live\" is not built in dbc1 v0. This binary only logs: it has no wallet, signs nothing and sends nothing. Set mode = \"log\"."); std::process::exit(2); }
        m => bail!("mode = \"{m}\" is not a mode (use \"log\")"),
    }
    let out_dir = PathBuf::from(args.out.clone().unwrap_or_else(|| bc.out_dir.clone()));
    std::fs::create_dir_all(&out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let filter = cfg::Filter::new(bc.filter.clone())?;
    let planner = plan::Planner::new(bc.plan.clone())?;
    let cc = |replay: bool, quiet: bool| CoreCfg { out_dir: out_dir.clone(), track_slots: bc.track_slots, min_free_bytes: (bc.min_free_gb * 1e9) as u64,
        status_every_ns: bc.status_every_s.max(1) * 1_000_000_000, slot_finish_ns: bc.slot_finish_ms.max(200) * 1_000_000, seen_keep_ns: 180_000_000_000, replay, drop_on_create: replay, quiet,
        cfg_refresh_ns: if replay || bc.config_refresh_s == 0 { 0 } else { bc.config_refresh_s.max(600) * 1_000_000_000 },
        version: format!("{VERSION} {}", option_env!("ARBX_GIT_COMMIT").map(|c| &c[..c.len().min(8)]).unwrap_or("unknown")) };

    if args.sim_config.is_some() { return simulate(&args, &bc); }

    // ---------------- replay
    if !args.replay.is_empty() {
        let sim = std::rc::Rc::new(std::cell::RefCell::new(replay::SimState::default()));
        let feeds = vec![FeedInfo { name: "replay-deshred".into(), kind: FeedKind::Deshred, stats: Arc::new(FeedStats::default()) },
            FeedInfo { name: "replay-ytx".into(), kind: FeedKind::YTx, stats: Arc::new(FeedStats::default()) }];
        let mut core = Core::new(cc(true, true), feeds, filter, planner, Box::new(plan::LogLane::default()), Box::new(replay::SimFetcher(sim.clone())));
        let mut configs: FxHashMap<Pk, Vec<u8>> = FxHashMap::default();
        if let Some(p) = &args.replay_configs {
            let (known, _) = read_cfg_file(Path::new(p))?;
            core.preload(known.clone());
            configs = known.into_iter().collect();
        }
        let opts = replay::ReplayOpts { files: args.replay.clone(), exec_lag_ms: bc.replay_exec_lag_ms, fetch_ms: bc.replay_fetch_ms, ladder: bc.config_fetch_retry_ms.clone(), resolve_alts: true };
        let t0 = std::time::Instant::now();
        let st = replay::run(&mut core, sim, &configs, &opts)?;
        core.finish("replay end");
        let c = &core.counts;
        println!("replay: {} files, {} txs ({} duplicates, {} unreadable), slots {}..{} at {:.2} ms/slot, {:.1} s wall", st.files, st.txs, st.dup, st.bad, st.first_slot, st.last_slot,
            st.slot_ns / 1e6, t0.elapsed().as_secs_f64());
        println!("replay: creations {} (unexec {} exec-only {}), passed {}, config known {} miss {}, late decisions {} (pass {}), plans {}, plan checks ok {} bad {}, pool txs {} / exec {}, faults {}",
            c.creations, c.creations_unexec, c.creations_exec_only, c.passed, c.cfg_known, c.cfg_miss, c.late_decisions, c.late_pass, c.plans, c.check_ok, c.check_bad, c.pooltx,
            c.pooltx_exec, c.faults);
        println!("replay: journal in {}", out_dir.display());
        return Ok(());
    }

    // ---------------- live (log mode): the env, the feeds, the RPC
    let enabled: Vec<&FeedCfg> = bc.feed.iter().filter(|f| f.enabled).collect();
    let mut wanted: HashSet<String> = HashSet::new();
    for f in &enabled {
        wanted.extend(f.token_env.iter().cloned());
        wanted.extend(f.url_env.iter().cloned());
        if let Some(u) = &f.url { wanted.extend(placeholders(u)); }
    }
    wanted.extend(bc.rpc_url_env.iter().cloned());
    if let Some(u) = &bc.rpc_url { wanted.extend(placeholders(u)); }
    let env_path = args.env_file.clone().or_else(|| bc.env_file.clone());
    let mut secrets = load_env(env_path.as_deref(), &wanted)?;
    let dbc = ix::b58(&ix::DBC);
    let mut specs = Vec::new();
    let mut infos = Vec::new();
    let mut notes = Vec::new();
    for f in &enabled {
        let kind = match f.kind.as_str() {
            "jito-entries" => FeedKind::Entries,
            "yellowstone-deshred" => FeedKind::Deshred,
            "yellowstone-tx" => FeedKind::YTx,
            k => { notes.push((true, format!("feed {}: kind \"{k}\" is not supported by dbc_bot (skipped)", f.name))); continue; }
        };
        let url = match (&f.url_env, &f.url) {
            (Some(k), _) => std::env::var(k).ok().filter(|v| !v.trim().is_empty()).with_context(|| format!("feed {}: env var {k} (url_env) is not set", f.name))?.trim().to_string(),
            (None, Some(u)) => arbx::config::expand(u).with_context(|| format!("feed {}: an env var named in its url is not set", f.name))?,
            (None, None) => bail!("feed {}: needs url or url_env", f.name),
        };
        let token = match &f.token_env {
            Some(k) => Some(std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).with_context(|| format!("feed {}: env var {k} (token_env) is not set (process env or --env-file)", f.name))?),
            None => None,
        };
        secrets.push(url.clone());
        if let Some(h) = url.split("://").nth(1) { secrets.push(h.split('/').next().unwrap_or(h).to_string()); }
        // the subscription filter is the DBC program and nothing else, whatever the copied block lists
        let include = if kind == FeedKind::Entries { Vec::new() } else { vec![dbc.clone()] };
        if kind != FeedKind::Entries && !f.account_include.is_empty() && f.account_include != include {
            notes.push((false, format!("feed {}: account_include replaced by the DBC program alone (dbc_bot watches nothing else)", f.name)));
        }
        if specs.len() >= 32 { bail!("at most 32 feeds"); }
        let st = Arc::new(FeedStats::default());
        infos.push(FeedInfo { name: f.name.clone(), kind, stats: st.clone() });
        specs.push((net::FeedSpec { id: specs.len() as u16, name: f.name.clone(), kind, url, token, token_header: f.token_header.clone(), account_include: include,
            slots: f.slots.unwrap_or(true),
            // Yellowstone: Some(false) = successful only, Some(true) = FAILED only; the bot wants both unless told "successful only"
            failed: if f.failed == Some(false) { Some(false) } else { None } }, st));
    }
    if specs.is_empty() { bail!("no enabled feed of a supported kind (jito-entries, yellowstone-deshred, yellowstone-tx)"); }
    let (rpc_url, rpc_src) = resolve_rpc(&bc, &mut notes)?;
    url_secrets(&rpc_url, &mut secrets);
    net::set_secrets(secrets);
    if bc.rpc_max_per_s <= 0.0 { bail!("rpc_max_per_s must be above 0"); }

    if args.check {
        println!("dbc_bot {VERSION}: config ok, mode log (nothing is signed or sent)");
        for (s, _) in &specs { println!("  feed {} kind {} token {} include {} slots {}", s.name, s.kind.as_str(), if s.token.is_some() { "set" } else { "none" }, s.account_include.len(), s.slots); }
        println!("  rpc: {rpc_src}, at most {} calls/s", bc.rpc_max_per_s);
        println!("  out_dir {} | track_slots {} | sizes {:?} SOL | plan payer {}", out_dir.display(), bc.track_slots, bc.plan.sizes_sol, ix::b58(&planner.payer));
        for (fault, n) in &notes { println!("  {}{n}", if *fault { "NOTE: " } else { "" }); }
        return Ok(());
    }

    // config cache: the persisted store of earlier runs, then the seed file
    let (mut known, mut to_fetch) = (Vec::new(), Vec::new());
    let store = out_dir.join("dbc1_configs.jsonl");
    if store.exists() { let (k, _) = read_cfg_file(&store)?; known.extend(k); }
    let n_store = known.len();
    if let Some(p) = &bc.config_seed_file {
        match read_cfg_file(Path::new(p)) {
            Ok((k, f)) => { known.extend(k); to_fetch = f; }
            Err(e) => notes.push((true, format!("config_seed_file not read: {}", net::safe(&format!("{e:#}"))))),
        }
    }

    let (tx, rx) = crossbeam_channel::bounded::<Msg>(1 << 17);
    let (req_tx, req_rx) = tokio::sync::mpsc::unbounded_channel::<net::Req>();
    let mut core = Core::new(cc(false, args.quiet), infos, filter, planner, Box::new(plan::LogLane::default()), Box::new(net::LiveFetcher(req_tx)));
    let n_known = core.preload(known);
    core.open_cfg_store();
    let seed: Vec<Pk> = { let mut seen = HashSet::new(); to_fetch.into_iter().filter(|k| !core.cfg_known(k) && seen.insert(*k)).collect() };
    core.started(serde_json::json!({ "rpc": rpc_src, "rpc_max_per_s": bc.rpc_max_per_s, "seed_to_fetch": seed.len(), "env_file": env_path.is_some() }));
    for (fault, n) in &notes { core.say(*fault, n); }
    core.say(false, &format!("config cache: {n_known} configs known at start ({n_store} lines in dbc1_configs.jsonl, the rest from the seed file); {} seed configs to fetch", seed.len()));
    core.say(false, &format!("rpc: {rpc_src}, at most {} calls/s", bc.rpc_max_per_s));

    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(bc.worker_threads.clamp(1, 8)).thread_name("dbc1-net").enable_all().build()?;
    for (spec, st) in specs {
        core.say(false, &format!("feed {} kind {} starting", spec.name, spec.kind.as_str()));
        rt.spawn(net::feed_loop(spec, tx.clone(), st));
    }
    let rpc = net::RpcLite::new(rpc_url, bc.rpc_max_per_s);
    rt.spawn(net::rpc_task(rpc, req_rx, seed, bc.config_fetch_retry_ms.clone(), tx.clone()));
    // signals: SIGINT and SIGTERM stop the run cleanly (final summary record)
    rt.spawn(async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async { if let Some(s) = term.as_mut() { s.recv().await; } else { std::future::pending::<()>().await } } => {}
        }
        net::STOP.store(true, Ordering::Relaxed);
    });
    drop(tx);

    // the core loop (this thread)
    let mut last_tick = std::time::Instant::now();
    let mut panics = 0u32;
    // a message that makes the core panic is skipped and said as a fault; the run goes on (it stops after 100 of them)
    let handle = |core: &mut Core, m: Msg, panics: &mut u32| {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| core.handle(m))).is_err() {
            *panics += 1;
            core.say(true, &format!("internal error while handling a message (skipped; {} so far)", *panics));
        }
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(m) => {
                handle(&mut core, m, &mut panics);
                for _ in 0..512 { match rx.try_recv() { Ok(m) => handle(&mut core, m, &mut panics), Err(_) => break } }
                if panics >= 100 { core.say(true, "100 internal errors: stopping"); break; }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }
        if last_tick.elapsed() >= Duration::from_millis(200) { last_tick = std::time::Instant::now(); core.tick(); }
        if net::STOP.load(Ordering::Relaxed) { break; }
    }
    core.finish(if net::STOP.load(Ordering::Relaxed) { "signal" } else { "feeds gone" });
    rt.shutdown_timeout(Duration::from_secs(2));
    Ok(())
}
