// WATCH on the live feed: the same core as the tape replay, a JSON journal, a plain status file. It never sends anything and has no wallet.
use crate::eyes::{Cfg, Core, Last, Now};
use crate::feed::{self, Once, Sh};
use crate::{pkt, rule};
use anyhow::{bail, Context, Result};
use arbx::tx::{b58, Pk};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// lpbot.toml
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    #[serde(rename = "feed", default)]
    pub feeds: Vec<arbx::config::Feed>,
    /// optional: a file with the providers' tokens (NAME=value), read at start like the engine does
    pub env_file: Option<String>,
    /// optional, WATCH: a node to read from (two calls for a side pool whose coin's normal pool has not traded since the start). Reading only
    pub rpc_url: Option<String>,
    #[serde(default)]
    pub live: Option<toml::Value>,
}
pub fn load(p: &str) -> Result<File> {
    let f: File = toml::from_str(&std::fs::read_to_string(p).with_context(|| format!("reading {p}"))?).with_context(|| p.to_string())?;
    if let Some(e) = &f.env_file { dotenvy::from_path(e).with_context(|| format!("env_file {e}"))?; }
    if !f.feeds.iter().any(|x| x.enabled) { bail!("{p}: no [[feed]]"); }
    Ok(f)
}
pub fn now_ns() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) }

/// reads a coin's normal pool (its address follows from the coin) when no trade of it was seen, and its biggest holdings (the operator's bags). A thread of its own; at most one question a second
pub struct Look { ask: crossbeam_channel::Sender<(Pk, bool)>, back: crossbeam_channel::Receiver<Ans>, asked: rustc_hash::FxHashSet<(Pk, bool)>, pub programs: Option<Vec<String>> }
pub enum Ans { Programs(Vec<String>), Normal(Pk, Last), NoNormal(Pk), Bag(Pk, Option<u64>) }
impl Look {
    pub fn start(url: &str, stop: Arc<AtomicBool>) -> Result<Look> {
        let rpc = arbx::rpc::Rpc::new(arbx::config::expand(url).context("rpc_url names a variable that is not set")?);
        Self::with(rpc, stop)
    }
    pub fn with(rpc: arbx::rpc::Rpc, stop: Arc<AtomicBool>) -> Result<Look> {
        let ((ask, q), (tx, back)) = (crossbeam_channel::bounded::<(Pk, bool)>(1_000), crossbeam_channel::unbounded());
        std::thread::Builder::new().name("lplook".into()).spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            // the programs' versions, at the start and every ten minutes
            let mut seen: Option<Instant> = None;
            while !stop.load(Relaxed) {
                if seen.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) { seen = Some(Instant::now()); if let Ok(v) = rt.block_on(crate::live::programs(&rpc)) { let _ = tx.send(Ans::Programs(v)); } }
                let Ok((coin, bag)) = q.recv_timeout(Duration::from_millis(500)) else { continue };
                for _ in 0..3 {
                    if bag {
                        if let Ok(v) = rt.block_on(rpc.call("getTokenLargestAccounts", json!([b58(&coin), {"commitment": "confirmed"}]))) {
                            let have: Vec<u64> = v["value"].as_array().into_iter().flatten().filter_map(|a| a["amount"].as_str()?.parse().ok()).collect();
                            let _ = tx.send(Ans::Bag(coin, crate::guard::bag_of(&have)));
                            break;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                    let n = crate::ix::Pool::normal(coin);
                    if let Ok((slot, a)) = rt.block_on(rpc.accounts(&[n.pool, n.base_vault, n.quote_vault])) {
                        let a: Vec<crate::facts::Acc> = a.into_iter().map(|a| a.map(|a| (a.owner, a.data))).collect();
                        if a.len() == 3 && a[0].is_none() { let _ = tx.send(Ans::NoNormal(coin)); }
                        if let (3, Some(p)) = (a.len(), crate::facts::pool(&a[0])) { if let Some(l) = crate::facts::state(&p, &a[1], &a[2], (20, 5, 5)) { let _ = tx.send(Ans::Normal(coin, Last { slot, base: l.base, quote: l.quote, virt: l.virt, lp: l.lp, proto: l.proto, cr: l.cr, ..Default::default() })); } }
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        })?;
        Ok(Look { ask, back, asked: Default::default(), programs: None })
    }
    pub fn turn(&mut self, core: &mut Core) {
        for (_, coin) in core.missing_normal() { if self.asked.insert((coin, false)) { let _ = self.ask.try_send((coin, false)); } }
        for coin in core.missing_bag() { if self.asked.insert((coin, true)) { let _ = self.ask.try_send((coin, true)); } }
        while let Ok(a) = self.back.try_recv() { match a {
            Ans::Programs(v) => if self.programs.as_ref() != Some(&v) { core.out.push(json!({"ev": "programs", "tested": v.is_empty(), "no": v})); self.programs = Some(v); },
            Ans::Bag(coin, b) => { core.out.push(json!({"ev": "equal bags", "coin": b58(&coin), "bag": b.map(|b| b as f64 / 1e6)})); if let Some(b) = b { core.bags.insert(coin, b); } }
            // a coin without a normal pool is refused anyway ("no state of the normal pool"); with older coins allowed the journal says why
            Ans::NoNormal(coin) => if core.k.allow_old { core.out.push(json!({"ev": "no normal pool on the chain", "coin": b58(&coin)})); core.no_normal.insert(coin); },
            Ans::Normal(coin, l) => { core.out.push(json!({"ev": "normal pool read from the chain", "coin": b58(&coin), "slot": l.slot, "sol": l.sol()})); core.set_normal(&coin, l); }
        } }
        if self.asked.len() > 20_000 { self.asked.clear(); }
    }
}

/// the graduations seen in the last day, kept over a restart: without its graduation a coin is an OLD COIN and never entered
pub struct Grads { path: PathBuf, f: std::fs::File, have: rustc_hash::FxHashSet<Pk> }
impl Grads {
    pub fn open(p: &Path, core: &mut Core) -> Result<Grads> {
        let mut have = rustc_hash::FxHashSet::default();
        let day_ago = now_ns() / 1_000_000_000 - 90_000;
        if let Ok(s) = std::fs::read_to_string(p) {
            for l in s.lines() {
                let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
                let k = |n: &str| -> Option<Pk> { bs58::decode(v[n].as_str()?).into_vec().ok()?.try_into().ok() };
                if let (Some(c), Some(pool), Some(s), Some(t)) = (k("coin"), k("pool"), v["slot"].as_u64(), v["t"].as_u64()) {
                    // a watcher with the key off also notes a coin / SOL pool that somebody opened himself: with older coins allowed that is no graduation
                    if core.k.allow_old && pool != arbx::gd::canonical_pool(&c) { continue; }
                    if t >= day_ago { core.grads.entry(c).or_insert((pool, s)); have.insert(c); } }
            }
        }
        Ok(Grads { path: p.to_path_buf(), f: std::fs::OpenOptions::new().create(true).append(true).open(p)?, have })
    }
    pub fn save(&mut self, core: &Core) -> Result<()> {
        if core.grads.len() == self.have.len() { return Ok(()); }
        for (c, (p, s)) in &core.grads { if self.have.insert(*c) { writeln!(self.f, "{}", json!({"coin": b58(c), "pool": b58(p), "slot": s, "t": now_ns() / 1_000_000_000}))?; } }
        let _ = &self.path;
        Ok(())
    }
}

pub fn status(core: &Core, sh: &[Arc<Sh>], started: u64, silent: bool, extra: &[String]) -> String {
    let now = now_ns();
    let mut o = vec![format!("LPBOT {} {} (up {} min){}", if extra.is_empty() { "WATCH" } else { "LIVE, REAL MONEY" }, pkt(now / 1_000_000_000), (now - started) / 60_000_000_000, if silent { "  FEED SILENT" } else { "" })];
    for s in sh {
        let last = s.last_rx.load(Relaxed);
        o.push(format!("feed {:12} last {} ms ago, {} txs, {} connections, {} dropped{}", s.name, if last == 0 { "-".into() } else { ((now.saturating_sub(last)) / 1_000_000).to_string() }, s.rx.load(Relaxed), s.conns.load(Relaxed), s.dropped.load(Relaxed),
            Some(s.last_err.lock().unwrap_or_else(|x| x.into_inner()).clone()).filter(|e| !e.is_empty()).map_or(String::new(), |e| format!("  last error: {e}"))));
    }
    let n = &core.n;
    o.push(format!("slot {} | {} trades, {} pools known, {} coins that graduated in the last day | {} side pools, {} decided, {} would enter, {} on older coins (paper only), {} short rounds | late {}", core.top, n.trades, core.last.len(), core.grads.len(), n.ops, n.decisions, n.entered, n.old_paper, n.short, n.late));
    for p in core.ops.iter().rev().filter(|o| o.held.is_none() && (!o.ended || o.entered)).take(20) {
        let nl = core.normal(p);
        let st = match (&p.paper, &p.gone) { (_, Some(g)) => format!("operator left at slot {}{}", g.slot, if g.one_tx { " (sold in the same transaction)" } else { "" }), (Some(x), None) if !x.done => format!("PAPER DEPOSIT open {:.0} min, fees {:+.2} %", (core.top.saturating_sub(x.slot)) as f64 * rule::SL * 60.0, 100.0 * (p.path.g.last().unwrap_or(&0.0) - x.g0)), (Some(_), None) => "paper deposit closed".into(), _ => p.why_kind.clone() };
        o.push(format!("  {} coin {} {:9} opened {:.0} min ago with {:.0} SOL, now {:.0}, normal pool {:.0} SOL | {}", &b58(&p.pool)[..8], &b58(&p.coin)[..8], p.kind.s(), (core.top.saturating_sub(p.s0)) as f64 * rule::SL * 60.0, p.open, p.base as f64 / 1e9, nl.map_or(0.0, |l| l.sol()), st));
    }
    o.extend(extra.iter().cloned());
    o.join("\n") + "\n"
}
pub fn write_file(p: &Path, s: &str) -> Result<()> { let t = p.with_extension("tmp"); std::fs::write(&t, s)?; std::fs::rename(&t, p)?; Ok(()) }

pub fn live(cfgp: &str, dir: &str, k: Cfg, secs: u64) -> Result<()> {
    let f = load(cfgp)?;
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    let mut j = std::io::BufWriter::new(std::fs::OpenOptions::new().create(true).append(true).open(dir.join("journal.jsonl"))?);
    let mut core = Core::new(Cfg { hindsight: false, ..k.clone() });
    let mut gr = Grads::open(&dir.join("grads.jsonl"), &mut core)?;
    let stop = Arc::new(AtomicBool::new(false));
    signals(stop.clone())?;
    let (tx, rx) = crossbeam_channel::bounded(200_000);
    let mut look = match &f.rpc_url { Some(u) => Some(Look::start(u, stop.clone())?), None => None };
    let sh = feed::start(&f.feeds, None, stop.clone(), tx);
    let (t0, started) = (Instant::now(), now_ns());
    writeln!(j, "{}", json!({"ev": "start", "at": pkt(started / 1_000_000_000), "mode": "watch", "rule": {"wait": k.wait, "fee_min": k.fee_min, "ref_min": k.ref_min, "open_min": k.open_min, "a": k.a}, "graduations_known": core.grads.len()}))?;
    let (mut once, mut last_msg, mut silent, mut last_stat) = (Once::default(), Instant::now(), false, Instant::now() - Duration::from_secs(60));
    while !stop.load(Relaxed) && (secs == 0 || t0.elapsed().as_secs() < secs) {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(m) => {
                last_msg = Instant::now();
                if silent { silent = false; writeln!(j, "{}", json!({"ev": "feed back", "at": pkt(now_ns() / 1_000_000_000)}))?; }
                if once.first(&m.tx.sig) { let top = core.top; core.on_tx(m.tx); if core.top > top { core.close_to(core.top.saturating_sub(2)); } }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
        for n in std::mem::take(&mut core.now) { if let Now::OperatorOut { pool, slot, share, one_tx, t, .. } = n { writeln!(j, "{}", json!({"ev": "operator out, seen", "at": pkt(t / 1_000_000_000), "pool": b58(&pool), "slot": slot, "share": share, "one_tx": one_tx, "us_after_feed": (now_ns().saturating_sub(t)) / 1000}))?; } }
        if !silent && last_msg.elapsed() > Duration::from_secs(3) { silent = true; writeln!(j, "{}", json!({"ev": "feed silent", "at": pkt(now_ns() / 1_000_000_000)}))?; j.flush()?; }
        if let Some(l) = &mut look { l.turn(&mut core); }
        if !core.out.is_empty() { let at = pkt(now_ns() / 1_000_000_000); for mut v in std::mem::take(&mut core.out) { v["at"] = json!(at); writeln!(j, "{v}")?; } j.flush()?; }
        if last_stat.elapsed() > Duration::from_secs(10) { last_stat = Instant::now(); gr.save(&core)?; j.flush()?; let no: Vec<String> = look.as_ref().and_then(|l| l.programs.clone()).unwrap_or_default().into_iter().map(|n| format!("NOTE: {n}")).collect(); write_file(&dir.join("status.txt"), &status(&core, &sh, started, silent, &no))?; }
    }
    stop.store(true, Relaxed);
    core.finish();
    for v in std::mem::take(&mut core.out) { writeln!(j, "{v}")?; }
    gr.save(&core)?;
    writeln!(j, "{}", json!({"ev": "stop", "at": pkt(now_ns() / 1_000_000_000), "counts": format!("{:?}", core.n)}))?;
    j.flush()?;
    write_file(&dir.join("status.txt"), &status(&core, &sh, started, silent, &["stopped".into()]))
}
/// SIGINT / SIGTERM: a clean stop (LIVE: leave everything, then end); the second one ends the program on the spot, whatever is open
pub fn signals(stop: Arc<AtomicBool>) -> Result<()> { for s in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] { signal_hook::flag::register_conditional_shutdown(s, 1, stop.clone())?; signal_hook::flag::register(s, stop.clone())?; } Ok(()) }
