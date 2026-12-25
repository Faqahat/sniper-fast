// WATCH on the live feed: the same core as the tape replay, a JSON journal, a plain status file. It never sends anything and has no wallet.
use crate::eyes::{Cfg, Core, Last, Now};
use crate::feed::{self, Once, Sh};
use crate::{pkt, rule};
use anyhow::{anyhow, bail, Context, Result};
use arbx::tx::{b58, Pk};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};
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
    let text = std::fs::read_to_string(p).with_context(|| format!("reading {p}"))?;
    let f: File = toml::from_str(&text).map_err(|e| anyhow!("{p}, line {}: {}", e.span().map_or(0, |s| 1 + text[..s.start.min(text.len())].matches('\n').count()), covered(e.message())))?;
    if let Some(e) = &f.env_file { env(e)?; }
    if !f.feeds.iter().any(|x| x.enabled) { bail!("{p}: no [[feed]]"); }
    Ok(f)
}
/// the [live] section
pub fn section(f: &File) -> Result<crate::live::Live> { f.live.clone().context("no [live] section in the config")?.try_into().map_err(|e: toml::de::Error| anyhow!("[live]: {}", covered(e.message()))) }
/// an error text without what the file itself said there: a value of a config may be a key that was written into the wrong place
pub fn covered(m: &str) -> String {
    let mut m = match (m.find('"'), m.rfind('"')) { (Some(a), Some(b)) => format!("{}\"...\"{}", &m[..a], &m[(b + 1).max(a + 1)..]), _ => m.to_string() };
    // "unknown variant `...`", "unknown field `...`": a name of ours that is only misspelt may be seen
    for k in ["unknown variant `", "unknown field `", "duplicate key `"] { if let Some(a) = m.find(k).map(|a| a + k.len()) { let b = m[a..].find('`').map_or(m.len(), |b| a + b); if m[a..b].len() > 24 || !m[a..b].chars().all(|c| c == '_' || c.is_ascii_lowercase()) { m.replace_range(a..b, "..."); } } }
    m
}
/// NAME=value lines into the environment (a name that is set already keeps its value). A line that cannot be read is named by its number, never
/// shown: what stands in it is a key
fn env(p: &str) -> Result<()> {
    let text = std::fs::read_to_string(p).with_context(|| format!("env_file {p}"))?;
    let text = text.trim_start_matches('\u{feff}');
    for x in dotenvy::from_read_iter(text.as_bytes()) {
        match x {
            Ok((k, v)) => if std::env::var_os(&k).is_none() { std::env::set_var(k, v); },
            Err(dotenvy::Error::LineParse(l, _)) => { let first = l.lines().next().unwrap_or("").trim().to_string(); let n = text.lines().position(|x| x.trim() == first).map_or("a line".into(), |i| format!("line {}", i + 1)); bail!("env_file {p}: {n} is not NAME=value (it is not shown here, it may hold a key)") }
            Err(_) => bail!("env_file {p} cannot be read"),
        }
    }
    Ok(())
}
/// the machine's clock: only for what a person reads and for dates in files. It can be set back or forward at any moment
pub fn wall_ns() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) }
/// THE CLOCK FOR EVERY WAIT: it starts at the machine's time and then only counts what has passed
pub fn now_ns() -> u64 { static T: LazyLock<(u64, Instant)> = LazyLock::new(|| (wall_ns(), Instant::now())); T.0 + T.1.elapsed().as_nanos() as u64 }
/// a moment that somebody else took from the machine's clock a moment ago (the stream's reader, the senders), on ours
pub fn from_wall(t: u64) -> u64 { if t == 0 { 0 } else { now_ns().saturating_sub(wall_ns().saturating_sub(t)) } }
/// the time of day in Pakistan, for people
/// how the last status of a run begins when a node has shown that nothing is left behind (the alarm beside the program looks for it)
pub const OVER: &str = "LPBOT HAS ENDED, NOTHING IS OPEN";
pub fn at() -> String { pkt(wall_ns() / 1_000_000_000) }

/// reads a coin's normal pool (its address follows from the coin) when no trade of it was seen, and its biggest holdings (the operator's bags). A thread of its own; at most one question a second
pub struct Look { ask: crossbeam_channel::Sender<(Pk, bool)>, back: crossbeam_channel::Receiver<Ans>, asked: rustc_hash::FxHashSet<(Pk, bool)>, pub programs: Option<Vec<String>> }
pub enum Ans { Programs(Vec<String>), Normal(Pk, Last), NoNormal(Pk), Bag(Pk, Option<u64>) }
impl Look {
    pub fn start(url: &str, stop: Arc<AtomicBool>) -> Result<Look> {
        let rpc = arbx::rpc::Rpc::new(arbx::config::expand(url).context("rpc_url names a variable that is not set")?);
        Self::with(move || rpc.clone(), stop)
    }
    /// `rpc`: the node to ask now
    pub fn with(rpc: impl Fn() -> arbx::rpc::Rpc + Send + 'static, stop: Arc<AtomicBool>) -> Result<Look> {
        let ((ask, q), (tx, back)) = (crossbeam_channel::bounded::<(Pk, bool)>(1_000), crossbeam_channel::unbounded());
        std::thread::Builder::new().name("lplook".into()).spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            // the programs' versions, at the start and every ten minutes
            let mut seen: Option<Instant> = None;
            while !stop.load(Relaxed) {
                if seen.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) { seen = Some(Instant::now()); if let Ok(v) = rt.block_on(crate::live::programs(&rpc())) { let _ = tx.send(Ans::Programs(v)); } }
                let Ok((coin, bag)) = q.recv_timeout(Duration::from_millis(500)) else { continue };
                for _ in 0..3 {
                    if bag {
                        if let Ok(v) = rt.block_on(rpc().call("getTokenLargestAccounts", json!([b58(&coin), {"commitment": "confirmed"}]))) {
                            let have: Vec<u64> = v["value"].as_array().into_iter().flatten().filter_map(|a| a["amount"].as_str()?.parse().ok()).collect();
                            let _ = tx.send(Ans::Bag(coin, crate::guard::bag_of(&have)));
                            break;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                    let n = crate::ix::Pool::normal(coin);
                    if let Ok((slot, a)) = rt.block_on(rpc().accounts(&[n.pool, n.base_vault, n.quote_vault])) {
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
pub struct Grads { path: PathBuf, have: rustc_hash::FxHashSet<Pk> }
impl Grads {
    pub fn open(p: &Path, core: &mut Core) -> Grads {
        let mut have = rustc_hash::FxHashSet::default();
        let day_ago = (wall_ns() / 1_000_000_000).saturating_sub(90_000);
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
        Grads { path: p.to_path_buf(), have }
    }
    /// the lines that are not in the file yet
    pub fn fresh(&mut self, core: &Core) -> String {
        let mut o = String::new();
        if core.grads.len() == self.have.len() { return o; }
        let t = wall_ns() / 1_000_000_000;
        for (c, (p, s)) in &core.grads { if self.have.insert(*c) { o += &format!("{}\n", json!({"coin": b58(c), "pool": b58(p), "slot": s, "t": t})); } }
        o
    }
    pub fn save(&mut self, core: &Core) -> Result<()> {
        let v = self.fresh(core);
        if !v.is_empty() { std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?.write_all(v.as_bytes())?; }
        Ok(())
    }
}

pub fn status(core: &Core, sh: &[Arc<Sh>], started: u64, silent: bool, extra: &[String]) -> String {
    let now = now_ns();
    let mut o = vec![format!("LPBOT {} {} (up {} min){}", if extra.is_empty() { "WATCH" } else { "LIVE, REAL MONEY" }, at(), now.saturating_sub(started) / 60_000_000_000, if silent { "  FEED SILENT" } else { "" })];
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
    let mut gr = Grads::open(&dir.join("grads.jsonl"), &mut core);
    let stop = Arc::new(AtomicBool::new(false));
    signals(stop.clone())?;
    let (tx, rx) = crossbeam_channel::bounded(200_000);
    let mut look = match &f.rpc_url { Some(u) => Some(Look::start(u, stop.clone())?), None => None };
    let sh = feed::start(&f.feeds, None, stop.clone(), tx);
    let (t0, started) = (Instant::now(), now_ns());
    writeln!(j, "{}", json!({"ev": "start", "at": at(), "mode": "watch", "rule": {"wait": k.wait, "fee_min": k.fee_min, "ref_min": k.ref_min, "open_min": k.open_min, "a": k.a}, "graduations_known": core.grads.len()}))?;
    let (mut once, mut last_msg, mut silent, mut last_stat) = (Once::default(), Instant::now(), false, Instant::now() - Duration::from_secs(60));
    while !stop.load(Relaxed) && (secs == 0 || t0.elapsed().as_secs() < secs) {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(m) => {
                last_msg = Instant::now();
                if silent { silent = false; writeln!(j, "{}", json!({"ev": "feed back", "at": at()}))?; }
                if once.first(&m.tx.sig) { let top = core.top; core.on_tx(m.tx); if core.top > top { core.close_to(core.top.saturating_sub(2)); } }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
        for n in std::mem::take(&mut core.now) { if let Now::OperatorOut { pool, slot, share, one_tx, t, .. } = n { writeln!(j, "{}", json!({"ev": "operator out, seen", "at": pkt(t / 1_000_000_000), "pool": b58(&pool), "slot": slot, "share": share, "one_tx": one_tx, "us_after_feed": (now_ns().saturating_sub(t)) / 1000}))?; } }
        if !silent && last_msg.elapsed() > Duration::from_secs(3) { silent = true; writeln!(j, "{}", json!({"ev": "feed silent", "at": at()}))?; j.flush()?; }
        if let Some(l) = &mut look { l.turn(&mut core); }
        if !core.out.is_empty() { let at = at(); for mut v in std::mem::take(&mut core.out) { v["at"] = json!(at); writeln!(j, "{v}")?; } j.flush()?; }
        if last_stat.elapsed() > Duration::from_secs(10) { last_stat = Instant::now(); gr.save(&core)?; j.flush()?; let no: Vec<String> = look.as_ref().and_then(|l| l.programs.clone()).unwrap_or_default().into_iter().map(|n| format!("NOTE: {n}")).collect(); write_file(&dir.join("status.txt"), &status(&core, &sh, started, silent, &no))?; }
    }
    stop.store(true, Relaxed);
    core.finish();
    for v in std::mem::take(&mut core.out) { writeln!(j, "{v}")?; }
    gr.save(&core)?;
    writeln!(j, "{}", json!({"ev": "stop", "at": at(), "counts": format!("{:?}", core.n)}))?;
    j.flush()?;
    write_file(&dir.join("status.txt"), &status(&core, &sh, started, silent, &["stopped".into()]))
}
/// SIGINT / SIGTERM: a clean stop (LIVE: leave everything, then end); the second one ends the program on the spot, whatever is open. SIGHUP (the
/// window was closed, the connection to the server is gone) is a clean stop too, and comes more than once: it never ends the program by itself,
/// and one Ctrl-C after it does not either
pub fn signals(stop: Arc<AtomicBool>) -> Result<()> {
    use signal_hook::{consts::{SIGHUP, SIGINT, SIGTERM}, flag};
    let asked = Arc::new(AtomicBool::new(false));
    for s in [SIGINT, SIGTERM] { flag::register_conditional_shutdown(s, 1, asked.clone())?; flag::register(s, asked.clone())?; flag::register(s, stop.clone())?; }
    flag::register(SIGHUP, stop)?;
    // a file that may not grow any more is an error of that write, not the end
    unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN); }
    Ok(())
}
