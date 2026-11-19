// dip53 MH1 parity replay (offline; reads files, sends nothing): the rule code of src/mh1.rs over a flattened Mayhem tape
// (ops/strategies/mh1/mh1_tape.py), writing one JSON record per window for a line-by-line compare with the Python reference
// (ops/strategies/mh1/mh1_ref.py). src/mh1.rs is compiled in here directly, so `cargo test --release --bin mh1_replay` runs its tests
// before the engine wiring adds `pub mod mh1;` to lib.rs.
//
// usage: mh1_replay --tape FILE.jsonl [--preload FILE.json] [--out FILE] [--params v1|alt]
//   tape rows: [slot, idx, mint, user, agent 0|1, buy 0|1, sol, tok, vsol, vtok, rsol]   (chain order)
#[path = "../mh1.rs"]
#[allow(dead_code)]
mod mh1;
use mh1::{Core, Params, Tr};
use std::io::{BufRead, Write};

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let tape = arg("--tape").ok_or_else(|| anyhow::anyhow!("--tape FILE.jsonl"))?;
    let p = if arg("--params").as_deref() == Some("alt") { Params::ALT } else { Params::V1 };
    let mut core = Core::new(p);
    if let Some(f) = arg("--preload") {
        let (n, slot) = mh1::preload_json(&mut core, &std::fs::read_to_string(&f)?).map_err(|e| anyhow::anyhow!(e))?;
        eprintln!("preload {f}: books {n} at slot {slot}");
    }
    let mut out: Box<dyn Write> = match arg("--out") { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p)?)), None => Box::new(std::io::stdout()) };
    // read everything first: the timing below is the rule alone
    let mut trs: Vec<Tr> = Vec::new();
    let mut keys: rustc_hash::FxHashMap<String, mh1::Pk> = Default::default();
    for line in std::io::BufReader::new(std::fs::File::open(&tape)?).lines() {
        let line = line?;
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        let Some(a) = v.as_array() else { continue };
        if a.len() < 11 { continue; }
        let mut key = |s: &str| -> Option<mh1::Pk> { if let Some(k) = keys.get(s) { return Some(*k); } let k = mh1::pk(s)?; keys.insert(s.to_string(), k); Some(k) };
        let (Some(mint), Some(user)) = (a[2].as_str().and_then(&mut key), a[3].as_str().and_then(&mut key)) else { continue };
        let u = |i: usize| a[i].as_u64().unwrap_or(0);
        trs.push(Tr { slot: u(0), idx: u(1) as u32, mint, user, agent: u(4) == 1, buy: u(5) == 1, sol: u(6), tok: u(7), vsol: u(8), vtok: u(9), rsol: Some(u(10)), b: None });
    }
    let t0 = std::time::Instant::now();
    let (mut n_rec, mut max_books, mut max_wins) = (0u64, 0usize, 0usize);
    for t in &trs {
        core.trade(t);
        if !core.out.is_empty() { for r in core.take() { writeln!(out, "{}", serde_json::to_string(&r)?)?; n_rec += 1; } }
        if core.n_trades % 4096 == 0 { max_books = max_books.max(core.books.len()); max_wins = max_wins.max(core.open_windows()); }
    }
    let el = t0.elapsed();
    core.finish();
    for r in core.take() { writeln!(out, "{}", serde_json::to_string(&r)?)?; n_rec += 1; }
    out.flush()?;
    let per_book = std::mem::size_of::<mh1::Book>() + 32 + 16;
    eprintln!("trades {} (agent {}) windows {} (records {n_rec}) unarmed {} ignored arming trades {} | {:.0} ns per trade incl. record output | books now {} max {} (~{:.1} MB at {} B each), open windows max {}",
        core.n_trades, core.n_agent, core.n_windows, core.n_unarmed, core.n_ignored, el.as_nanos() as f64 / trs.len().max(1) as f64, core.books.len(), max_books, max_books as f64 * per_book as f64 / 1e6, per_book, max_wins);
    Ok(())
}
