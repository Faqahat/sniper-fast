// dip63 PF1 parity replay (offline; reads files, sends nothing): the ENGINE's PF1 decision code (arbx::pf1: the payer table, the seen
// book of creates after the table's last slot (failed create txs included), the create facts, the 54 inputs, the model through
// arbx::gbt, the gates) over a collector tape run, one JSON line per create, for a line-by-line compare with the Python side
// (/home/it/sniper-handoff/dip63/part3_scratch/compare_pf1.py, pf1_model.py's walk on the same table).
//
// usage: pf1_replay --run /data/tapes/collect/run_YYYYMMDD_HHMM --payers TABLE.json --model pf1_model.json --out OUT.jsonl
//                   [--from-slot N (default: the table's last_slot + 1)] [--to-slot N] [--tau X] [--min-dev 1.0] [--max-age-s N (default: no
//                   staleness check: one frozen table)] [--workers 6]
//   The tape (ops/collect/collect_v2.py): run_*/txs/txs_<unix>.jsonl.gz, one JSON line per tx (s, i, bt, sig, err, fee, cup, signers,
//   ev = the tx's "Program data:" strings, ixn). Only lines with a CreateEvent are read (its base64 starts "G3KpTd7r"). The creates are
//   processed in (slot, tx index) order. The create facts come from the tape as the collector recorded them (the engine computes the
//   same from the transaction: cup = the last top-level SetComputeUnitPrice, -1 if none; nsig = the required signatures; fee = meta
//   fee); "hour" from the tape's block time (the engine: its clock at the create); quote = SOL unless the create tx's own trades show a
//   zero virtual SOL reserve (the engine: the create's quote mint account).
use arbx::dip::{create_event_raw, trade_event_raw, CreateEvent, TradeEvent};
use arbx::pf1;
use arbx::tx::Pk;
use std::io::{BufRead, Write};
use std::path::PathBuf;

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] bt: Option<i64>, #[serde(default, borrow)] sig: Option<&'a str>, #[serde(default)] err: Option<serde::de::IgnoredAny>,
    #[serde(default)] fee: Option<u64>, #[serde(default)] cup: Option<u64>, #[serde(default, borrow)] signers: Vec<&'a str>, #[serde(default, borrow)] ev: Vec<&'a str>,
    #[serde(default, borrow)] ixn: Vec<&'a str>,
}

/// one create tx of the tape
#[derive(Clone)]
struct Item { s: u64, i: u64, bt: i64, sig: String, ok: bool, fee: u64, cup: Option<u64>, signers: Vec<Pk>, creates: Vec<CreateEvent>, trades: Vec<TradeEvent>, mayhem: bool }

fn b64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let pad = (4 - s.len() % 4) % 4;
    let mut t = s.to_string(); for _ in 0..pad { t.push('='); }
    base64::engine::general_purpose::STANDARD.decode(t).ok()
}

/// one chunk -> its create txs
fn decode(p: &PathBuf) -> (Vec<Item>, u64) {
    let mut out = Vec::new();
    let mut bad = 0u64;
    let Ok(mut ch) = std::process::Command::new("gzip").arg("-dc").arg("--").arg(p).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return (out, 1) };
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    for l in rd.split(b'\n') {
        let Ok(l) = l else { bad += 1; break };
        if memchr_find(&l, b"\"G3KpTd7r").is_none() { continue; }
        let Ok(x) = serde_json::from_slice::<Line>(&l) else { bad += 1; continue };
        let mut creates = Vec::new();
        let mut trades = Vec::new();
        for e in &x.ev {
            let Some(raw) = b64(e) else { continue };
            if let Some(c) = create_event_raw(&raw) { creates.push(c); } else if let Some(t) = trade_event_raw(&raw) { trades.push(t); }
        }
        if creates.is_empty() { continue; }
        let signers: Vec<Pk> = x.signers.iter().filter_map(|s| pf1::pk_of(s)).collect();
        out.push(Item { s: x.s, i: x.i, bt: x.bt.unwrap_or(0), sig: x.sig.unwrap_or("").to_string(), ok: x.err.is_none(), fee: x.fee.unwrap_or(0), cup: x.cup, signers, creates, trades,
            mayhem: x.ixn.iter().any(|n| *n == "InitializeMayhemState") });
    }
    let _ = ch.wait();
    (out, bad)
}
fn memchr_find(h: &[u8], n: &[u8]) -> Option<usize> { h.windows(n.len()).position(|w| w == n) }

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let run = PathBuf::from(arg("--run").ok_or_else(|| anyhow::anyhow!("--run DIR"))?);
    let model = pf1::Model::from_bytes(&std::fs::read(arg("--model").ok_or_else(|| anyhow::anyhow!("--model FILE"))?)?).map_err(|e| anyhow::anyhow!(e))?;
    let t0 = std::time::Instant::now();
    let table = pf1::Table::from_bytes(&std::fs::read(arg("--payers").ok_or_else(|| anyhow::anyhow!("--payers FILE"))?)?).map_err(|e| anyhow::anyhow!(e))?;
    let parse_ms = t0.elapsed().as_secs_f64() * 1e3;
    let bind = pf1::Bind::of(&model, &table);
    eprintln!("model {} ({}, {} trees, selftest {} rows max |diff| {:e}) | table {} payers last_slot {} last_unix {} (parsed in {parse_ms:.0} ms) | bind {}",
        model.id, model.name, model.ens.trees(), model.selftest.0, model.selftest.1, table.rows.len(), table.last_slot, table.last_unix, if bind.is_ok() { "ok" } else { "FAILED" });
    let from = arg("--from-slot").and_then(|x| x.parse().ok()).unwrap_or(table.last_slot + 1);
    let to = arg("--to-slot").and_then(|x| x.parse().ok()).unwrap_or(u64::MAX);
    let tau = arg("--tau").and_then(|x| x.parse().ok()).unwrap_or(model.tau);
    let min_dev = arg("--min-dev").and_then(|x| x.parse().ok()).unwrap_or(1.0);
    let max_age: Option<u64> = arg("--max-age-s").and_then(|x| x.parse().ok());
    let workers: usize = arg("--workers").and_then(|x| x.parse().ok()).unwrap_or(6).max(1);
    let mut files: Vec<(u64, PathBuf)> = arbx::presend_quiet::chunks(&run, 0, u64::MAX);
    files.sort();
    anyhow::ensure!(!files.is_empty(), "no chunk files in {}", run.display());
    // decode in parallel; then every create tx in (slot, index) order
    let (jtx, jrx) = crossbeam_channel::unbounded::<PathBuf>();
    for (_, p) in &files { jtx.send(p.clone()).unwrap(); }
    drop(jtx);
    let (rtx, rrx) = crossbeam_channel::unbounded::<(Vec<Item>, u64)>();
    let mut hs = Vec::new();
    for _ in 0..workers { let (jrx, rtx) = (jrx.clone(), rtx.clone()); hs.push(std::thread::spawn(move || { while let Ok(p) = jrx.recv() { if rtx.send(decode(&p)).is_err() { break; } } })); }
    drop(rtx);
    let mut items: Vec<Item> = Vec::new();
    let mut bad = 0u64;
    for (v, b) in rrx.iter() { items.extend(v); bad += b; }
    for h in hs { let _ = h.join(); }
    items.sort_by_key(|x| (x.s, x.i));
    items.dedup_by_key(|x| (x.s, x.i));
    eprintln!("{} chunk files, {} create txs ({} failed), {bad} bad lines, decoded in {:.0} s", files.len(), items.len(), items.iter().filter(|x| !x.ok).count(), t0.elapsed().as_secs_f64());
    let mut out: Box<dyn Write> = match arg("--out") { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p)?)), None => Box::new(std::io::stdout()) };
    let mut seen = pf1::Seen::default();
    let (mut n, mut would, mut scored) = (0u64, 0u64, 0u64);
    let mut why: std::collections::BTreeMap<&'static str, u64> = Default::default();
    let te = std::time::Instant::now();
    for it in &items {
        if it.s > to { break; }
        let Some(payer) = it.signers.first().copied() else { continue };
        // a create before the table's cut is in the table already; the window's creates feed the seen book whatever they decide
        if it.s <= table.last_slot { continue; }
        if !it.ok || it.s < from { for c in &it.creates { seen.note(payer, it.s, it.i as u32, c.mint); } continue; }
        let quote_sol = !it.trades.iter().any(|t| t.vsol == 0);
        for c in &it.creates {
            let cu = (it.cup.map_or(-1, |x| x.min(i64::MAX as u64) as i64), -1);
            let create = pf1::create_facts(&it.trades, &c.mint, &c.creator, &c.user, &payer, it.bt, model.tz, cu, it.signers.len() as u32, it.fee);
            let ask = pf1::Ask { payer, slot: it.s, idx: it.i as u32, mayhem: it.mayhem, quote_sol, create, min_dev, model: Some(&model), table: Some(&table), bind: Some(&bind),
                now_unix: it.bt.max(0) as u64, max_age_s: max_age.unwrap_or(u64::MAX / 4), tau, seen: seen.earlier(&payer, table.last_slot, it.s, it.i as u32, &c.mint) };
            let d = pf1::decide(&ask);
            n += 1;
            if d.raw.is_some() { scored += 1; }
            if d.would() { would += 1; } else if let Some(w) = d.why { *why.entry(w).or_default() += 1; }
            let x: Option<Vec<serde_json::Value>> = d.x.as_ref().map(|v| v.iter().map(|f| if f.is_finite() { serde_json::json!(*f as f64) } else { serde_json::Value::Null }).collect());
            writeln!(out, "{}", serde_json::json!({"mint": pf1::b58(&c.mint), "payer": pf1::b58(&payer), "creator": pf1::b58(&c.creator), "slot": it.s, "idx": it.i, "bt": it.bt, "sig": it.sig,
                "raw": d.raw, "raw_bits": d.raw.map(|r| r.to_bits()), "would_arm": d.would(), "why": d.why, "mayhem": it.mayhem, "quote_sol": quote_sol, "create": create.json(),
                "live": d.live.map(|l| l.json()), "x": x}))?;
            seen.note(payer, it.s, it.i as u32, c.mint);
        }
    }
    out.flush()?;
    eprintln!("{}", serde_json::json!({"creates": n, "scored": scored, "would_arm": would, "why": why, "tau": tau, "min_dev": min_dev, "decide_us_per_create": te.elapsed().as_secs_f64() * 1e6 / n.max(1) as f64}));
    Ok(())
}
