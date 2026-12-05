// dip64 MH2-R parity replay (offline; reads files, sends nothing): the ENGINE's own trigger + filter + paper code (arbx::mh2: the
// books, `decide`, the one-position-per-token chain, the paper rows) over a collector tape run, one JSON line per TRIGGER (an agent
// sell whose drop from the slot-start price is >= mh2_drop and a new low of its slot) and one per finished paper window, for the
// compare with the study's picks (~/sniper-studies/sniper-mh2plan-1205: cache/V_<run>.parquet; the script
// ~/sniper-handoff/dip64/scratch/compare_mh2.py).
//
// usage: mh2_replay --run /data/tapes/collect/run_YYYYMMDD_HHMM --out OUT.jsonl [--prev DIR]... [--workers 6] [--files N] [--launch-flag-only]
//                   [--drop 0.40] [--b-max 10000] [--limit 0.60] [--act-min 2] [--reserve 0.30] [--min-age 60] [--min-agn 10]
//   The tape (ops/collect/collect_v2.py): run_*/txs/txs_<unix>.jsonl.gz, one JSON line per tx (s, i, sig, err, signers, ev = the tx's
//   "Program data:" strings); run_*/launches.jsonl names the Mayhem launches (ixn has InitializeMayhemState; --prev: the runs before,
//   for tokens launched earlier). Read: every successful tx with a pump TradeEvent on a Mayhem mint or by the agent, in (slot, index)
//   order. AS THE ENGINE: a book opens at a token's Mayhem create or its first agent trade; the real SOL reserve comes from the event
//   (offset 113: the engine's dip::rsol_of side channel); every agent SELL is shown to the rule BEFORE its trade is applied, with the b
//   its SOL implies on the book (the tape has no instruction bytes; the engine reads b from the instruction in the shreds).
//   The tape's executed order stands in for "seen before execution" (the engine: ~97% of crossing agent sells are, C9B).
use arbx::mh1 as m1;
use arbx::mh2;
use arbx::tx::Pk;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] err: Option<serde::de::IgnoredAny>, #[serde(default, borrow)] signers: Vec<&'a str>, #[serde(default, borrow)] ev: Vec<&'a str>,
}
/// one pump trade of the tape: the event's fields the rule needs
#[derive(Clone, Copy)]
struct Ev { mint: Pk, agent: bool, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64, rsol: u64, fr: f64 }
struct Item { s: u64, i: u64, evs: Vec<Ev> }

fn b64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let pad = (4 - s.len() % 4) % 4;
    let mut t = s.to_string(); for _ in 0..pad { t.push('='); }
    base64::engine::general_purpose::STANDARD.decode(t).ok()
}
fn find(h: &[u8], n: &[u8]) -> bool { h.windows(n.len()).any(|w| w == n) }

/// one chunk -> its Mayhem trades
fn decode(p: &PathBuf, mh: &rustc_hash::FxHashSet<Pk>, agent_signer: &str, agent_user: &Pk) -> (Vec<Item>, u64) {
    let mut out = Vec::new();
    let mut bad = 0u64;
    let Ok(mut ch) = std::process::Command::new("gzip").arg("-dc").arg("--").arg(p).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return (out, 1) };
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    for l in rd.split(b'\n') {
        let Ok(l) = l else { bad += 1; break };
        if !find(&l, b"\"vdt/007mYe") { continue; }
        let Ok(x) = serde_json::from_slice::<Line>(&l) else { bad += 1; continue };
        if x.err.is_some() { continue; }
        let by_agent = x.signers.first().is_some_and(|s| *s == agent_signer);
        let mut evs = Vec::new();
        for e in &x.ev {
            if !e.starts_with("vdt/007mYe") { continue; }
            let Some(raw) = b64(e) else { continue };
            let Some(t) = arbx::dip::trade_event_raw(&raw) else { continue };
            if raw.len() < 121 || t.tok == 0 { continue; }
            let agent = by_agent || t.user == *agent_user;
            if !agent && !mh.contains(&t.mint) { continue; }
            evs.push(Ev { mint: t.mint, agent, buy: t.buy, sol: t.sol, tok: t.tok, vsol: t.vsol, vtok: t.vtok, rsol: u64::from_le_bytes(raw[113..121].try_into().unwrap()), fr: arbx::presend::fee_rate(t.fbps, t.cbps) });
        }
        if !evs.is_empty() { out.push(Item { s: x.s, i: x.i, evs }); }
    }
    let _ = ch.wait();
    (out, bad)
}

#[derive(serde::Deserialize)]
struct LineM<'a> { #[serde(default, borrow)] mints: Vec<&'a str> }
/// one chunk -> the mints of the agent's transactions (the pre-pass: a token the agent trades is a Mayhem token, however old)
fn agent_mints(p: &PathBuf, agent_signer: &str) -> Vec<Pk> {
    let mut out: rustc_hash::FxHashSet<Pk> = Default::default();
    let Ok(mut ch) = std::process::Command::new("gzip").arg("-dc").arg("--").arg(p).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return Vec::new() };
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    let needle = agent_signer.as_bytes();
    for l in rd.split(b'\n') {
        let Ok(l) = l else { break };
        if !find(&l, needle) { continue; }
        let Ok(x) = serde_json::from_slice::<LineM>(&l) else { continue };
        for m in x.mints { if let Some(k) = m1::pk(m) { out.insert(k); } }
    }
    let _ = ch.wait();
    out.into_iter().collect()
}

/// the Mayhem launches of a run's launches.jsonl: (mint, create slot)
fn launches(dir: &PathBuf, out: &mut rustc_hash::FxHashMap<Pk, u64>) {
    let Ok(f) = std::fs::File::open(dir.join("launches.jsonl")) else { return };
    for l in std::io::BufReader::new(f).lines().map_while(Result::ok) {
        if !l.contains("InitializeMayhemState") { continue; }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
        if !v["ixn"].as_array().is_some_and(|a| a.iter().any(|x| x == "InitializeMayhemState")) { continue; }
        if let Some(m) = v["mint"].as_str().and_then(m1::pk) { out.entry(m).or_insert(v["slot"].as_u64().unwrap_or(0)); }
    }
}

fn rss_peak_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0) / 1024.0
}

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let num = |f: &str, d: f64| arg(f).and_then(|x| x.parse::<f64>().ok()).unwrap_or(d);
    let run = PathBuf::from(arg("--run").ok_or_else(|| anyhow::anyhow!("--run DIR"))?);
    let workers: usize = arg("--workers").and_then(|x| x.parse().ok()).unwrap_or(6).max(1);
    let d = mh2::Params::V1;
    let p = mh2::Params { drop: num("--drop", d.drop), b_max: num("--b-max", d.b_max as f64) as u16, limit: num("--limit", d.limit), act_min: num("--act-min", d.act_min as f64) as u32,
        reserve_min: num("--reserve", d.reserve_min), min_age: num("--min-age", d.min_age as f64) as u64, min_agn: num("--min-agn", d.min_agn as f64) as u32, ..d };
    let t0 = std::time::Instant::now();
    // the Mayhem mints: this run's launches and the earlier runs'
    let mut la: rustc_hash::FxHashMap<Pk, u64> = Default::default();
    launches(&run, &mut la);
    let own = la.len();
    for (i, a) in argv.iter().enumerate() { if a == "--prev" { if let Some(d) = argv.get(i + 1) { launches(&PathBuf::from(d), &mut la); } } }
    let mut files: Vec<(u64, PathBuf)> = arbx::presend_quiet::chunks(&run, 0, u64::MAX);
    files.sort();
    if let Some(n) = arg("--files").and_then(|x| x.parse::<usize>().ok()) { files.truncate(n); }
    anyhow::ensure!(!files.is_empty(), "no chunk files in {}", run.display());
    // THE PRE-PASS (as the engine: a token the agent trades has a book, however long ago it was launched): the mints of every agent
    // tx of the tape. `--launch-flag-only`: only the launch-flagged mints (the study's own token set)
    let mut mhs: rustc_hash::FxHashSet<Pk> = la.keys().copied().collect();
    if !argv.iter().any(|a| a == "--launch-flag-only") {
        let (jtx, jrx) = crossbeam_channel::unbounded::<PathBuf>();
        for (_, f) in &files { jtx.send(f.clone()).unwrap(); }
        drop(jtx);
        let (rtx, rrx) = crossbeam_channel::unbounded::<Vec<Pk>>();
        let mut hs = Vec::new();
        for _ in 0..workers { let (jrx, rtx) = (jrx.clone(), rtx.clone()); hs.push(std::thread::spawn(move || { while let Ok(f) = jrx.recv() { if rtx.send(agent_mints(&f, m1::AGENT_SIGNER)).is_err() { break; } } })); }
        drop(rtx);
        let n0 = mhs.len();
        for v in rrx.iter() { mhs.extend(v); }
        for h in hs { let _ = h.join(); }
        eprintln!("pre-pass: {} mints in the agent's txs, {} of them not launch-flagged in the runs given ({:.0} s)", mhs.len(), mhs.len() - n0, t0.elapsed().as_secs_f64());
    }
    let mh: Arc<rustc_hash::FxHashSet<Pk>> = Arc::new(mhs);
    eprintln!("mh2_replay {}: {} chunk files, Mayhem launches {} of this run + {} earlier | params {}", run.display(), files.len(), own, la.len() - own, serde_json::to_string(&p)?);
    let (jtx, jrx) = crossbeam_channel::unbounded::<PathBuf>();
    for (_, f) in &files { jtx.send(f.clone()).unwrap(); }
    drop(jtx);
    let (rtx, rrx) = crossbeam_channel::unbounded::<(Vec<Item>, u64)>();
    let (ags, agu) = (m1::AGENT_SIGNER.to_string(), m1::pk(m1::AGENT_USER).unwrap());
    let mut hs = Vec::new();
    for _ in 0..workers {
        let (jrx, rtx, mh, ags) = (jrx.clone(), rtx.clone(), mh.clone(), ags.clone());
        hs.push(std::thread::spawn(move || { while let Ok(f) = jrx.recv() { if rtx.send(decode(&f, &mh, &ags, &agu)).is_err() { break; } } }));
    }
    drop(rtx);
    let mut items: Vec<Item> = Vec::new();
    let mut bad = 0u64;
    for (v, b) in rrx.iter() { items.extend(v); bad += b; }
    for h in hs { let _ = h.join(); }
    items.sort_by_key(|x| (x.s, x.i));
    items.dedup_by_key(|x| (x.s, x.i));
    let n_ev: usize = items.iter().map(|x| x.evs.len()).sum();
    eprintln!("{} txs, {n_ev} Mayhem trade events, {bad} bad lines, decoded in {:.0} s (peak rss {:.0} MB)", items.len(), t0.elapsed().as_secs_f64(), rss_peak_mb());
    let mut out: Box<dyn Write> = match arg("--out") { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p)?)), None => Box::new(std::io::stdout()) };
    let mut core = mh2::Core::new(p);
    // a Mayhem create's fresh curve is known before its first trade (the engine: the create's own event)
    let mut creates: Vec<(u64, Pk)> = la.iter().filter(|(_, s)| **s > 0).map(|(m, s)| (*s, *m)).collect();
    creates.sort();
    let mut ci = 0usize;
    let te = std::time::Instant::now();
    let (mut n_trig, mut n_pass, mut n_would, mut n_paper, mut max_books) = (0u64, 0u64, 0u64, 0u64, 0usize);
    let mut paper_pnl = [0f64; mh2::NR];
    let mut paper_fill = [0u64; mh2::NR];
    for it in &items {
        while ci < creates.len() && creates[ci].0 <= it.s {
            let (s, m) = creates[ci]; ci += 1;
            if !core.books.contains_key(&m) { core.preload(m, mh2::Book::new(m1::Res { v: m1::S_FRESH, k: 1.073e15, r: 0.0 }, true, s, s, 0, 0)); }
        }
        core.clock(it.s);
        for e in &it.evs {
            // the agent's SELL before its trade is applied: the rule on the book as it stands, b implied from the trade's SOL
            if e.agent && !e.buy {
                let ib = core.implied_b(&e.mint, e.sol);
                // for the compare's classes: a sell the rule does not take as a trigger although it is near one (or cannot judge)
                match ib {
                    None => writeln!(out, "{}", serde_json::json!({"t": "near", "mint": m1::b58(&e.mint), "slot": it.s, "idx": it.i, "why": if core.books.contains_key(&e.mint) { "r_unknown" } else { "no_book" }}))?,
                    Some(b) => if let Some(d0) = core.books.get(&e.mint).map(|bk| mh2::decide(bk, it.s, b, &core.p, None)) {
                        if !d0.trigger && (d0.f.drop >= core.p.drop - 0.05 || d0.why != "drop") {
                            writeln!(out, "{}", serde_json::json!({"t": "near", "mint": m1::b58(&e.mint), "slot": it.s, "idx": it.i, "why": d0.why, "b": b, "drop": d0.f.drop, "v_after": d0.f.v1 / 1e9}))?;
                        }
                    }
                }
                if let Some(b) = ib {
                    if let Some(pn) = core.shred(&e.mint, it.s, b, None) {
                        let (dd, f) = (pn.d, pn.d.f);
                        n_trig += 1;
                        if dd.pass { n_pass += 1; }
                        let would = dd.pass && pn.paper;
                        if would { n_would += 1; }
                        writeln!(out, "{}", serde_json::json!({"t": "trig", "id": pn.id, "mint": m1::b58(&e.mint), "slot": it.s, "idx": it.i, "b": f.b, "drop": f.drop, "v_after": f.v1 / 1e9, "v0": f.v0 / 1e9,
                            "r0": f.r0 / 1e9, "rtv": f.rtv, "act": f.act, "age": f.age, "agn": f.agn, "band": f.band, "size": f.size, "min_out": f.min_out, "pass": dd.pass, "would_fire": would,
                            "why": if dd.pass { if pn.paper { "" } else { "paper_open" } } else { dd.why }, "v_real": e.vsol as f64 / 1e9}))?;
                    }
                }
            }
            core.trade(&mh2::Tr { slot: it.s, idx: it.i as u32, mint: e.mint, agent: e.agent, ours: false, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, rsol: Some(e.rsol), fr: e.fr });
        }
        if !core.out.is_empty() {
            for r in core.take() {
                n_paper += 1;
                for (j, row) in r.rows.iter().enumerate() { paper_pnl[j] += row.pnl; if row.fill { paper_fill[j] += 1; } }
                let mut j = serde_json::to_value(&r)?;
                j["t"] = "paper".into();
                writeln!(out, "{j}")?;
            }
        }
        if core.n_trades % 8192 == 0 { max_books = max_books.max(core.books.len()); }
    }
    core.finish();
    for r in core.take() {
        n_paper += 1;
        for (j, row) in r.rows.iter().enumerate() { paper_pnl[j] += row.pnl; if row.fill { paper_fill[j] += 1; } }
        let mut j = serde_json::to_value(&r)?;
        j["t"] = "paper".into();
        writeln!(out, "{j}")?;
    }
    out.flush()?;
    eprintln!("{}", serde_json::json!({"trades": core.n_trades, "agent_trades": core.n_agent, "agent_sells_seen": core.n_sells_seen, "triggers": n_trig, "pass": n_pass, "would_fire": n_would, "paper": n_paper,
        "why": core.why, "paper_rows": mh2::ROWS.iter().enumerate().map(|(j, r)| serde_json::json!({"row": r, "fills": paper_fill[j], "pnl": paper_pnl[j]})).collect::<Vec<_>>(),
        "books": core.books.len(), "books_max": max_books.max(core.books.len()), "rule_us_per_trade": te.elapsed().as_secs_f64() * 1e6 / core.n_trades.max(1) as f64, "seconds": t0.elapsed().as_secs_f64(),
        "rss_peak_mb": rss_peak_mb()}));
    Ok(())
}
