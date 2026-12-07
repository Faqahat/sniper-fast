//! dip67 GRAD-DUMP replay: THE ENGINE'S OWN CORE (arbx::gd::Core, the same calls the engine's GD makes) over a recorder tape run
//! (/data/tapes/collect/run_*/txs/*.jsonl.gz, read with a `gzip -dc` subprocess per chunk, read-only). Log mode: the fleet's curve bags,
//! the graduations of fleet-bag mints, the GD-R triggers and their paper, GD-P's arms. Output: one JSON record per line (the engine's
//! gd_arm / gd_grad / gd_trigger / gd_paper records) + a summary on stderr.
//!   gd_replay --run DIR --out FILE [--size SOL] [--skip-newest] [--chunks A:B]
//! A line is parsed only when it can matter (a fleet signer, a CreatePool, or a mint the core follows): the rest is skipped on its
//! "mints" field. The pool's base token program is taken as Token-2022 (pump's create_v2 tokens; the tape keeps no program ids).
use arbx::gd::{self, Core, Out, Params};
use arbx::tx::Pk;
use rustc_hash::FxHashSet;
use std::io::{BufRead, BufReader, Write};

fn arg(f: &str) -> Option<String> { let a: Vec<String> = std::env::args().collect(); a.iter().position(|x| x == f).and_then(|i| a.get(i + 1).cloned()) }
fn has(f: &str) -> bool { std::env::args().any(|x| x == f) }

/// the strings of the line's "mints":[...] field
fn mints_of(l: &str) -> Vec<&str> {
    let Some(a) = l.find("\"mints\":[") else { return Vec::new() };
    let rest = &l[a + 9..];
    let Some(e) = rest.find(']') else { return Vec::new() };
    rest[..e].split(',').map(|s| s.trim_matches('"')).filter(|s| !s.is_empty()).collect()
}

fn main() {
    let run = arg("--run").expect("--run DIR");
    let out_p = arg("--out").expect("--out FILE");
    let size = arg("--size").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.1);
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(format!("{run}/txs")).expect("txs dir").filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "gz")).collect();
    files.sort();
    if has("--skip-newest") { files.pop(); }
    if let Some(r) = arg("--chunks") { let (a, b) = r.split_once(':').unwrap(); let (a, b): (usize, usize) = (a.parse().unwrap(), b.parse().unwrap()); files = files[a.min(files.len())..b.min(files.len())].to_vec(); }
    let p = Params { size: (size * 1e9) as u64, ..Params::default() };
    let fleet_sig: Vec<String> = p.fleet.iter().map(|w| format!("\"signers\":[\"{}\"", bs58::encode(w).into_string())).collect();
    let mut core = Core::new(p);
    let mut known: FxHashSet<String> = FxHashSet::default();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&out_p).expect("out"));
    let (mut lines, mut parsed, mut last_slot, mut recs) = (0u64, 0u64, 0u64, 0u64);
    let t0 = std::time::Instant::now();
    let mut emit = |o: Vec<Out>, out: &mut std::io::BufWriter<std::fs::File>, recs: &mut u64| {
        for x in o { let r = match x { Out::Rec(r) => r, Out::Trig(t) => t.rec }; writeln!(out, "{r}").unwrap(); *recs += 1; }
    };
    let pump_s = bs58::encode(&*gd::PUMP).into_string();
    for (fi, f) in files.iter().enumerate() {
        let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(f).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("gzip");
        let rd = BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
        for l in rd.lines() {
            let Ok(l) = l else { break };
            lines += 1;
            let fleet = fleet_sig.iter().any(|s| l.contains(s.as_str()));
            let cp = l.contains("\"CreatePool\"");
            if !(fleet || cp || mints_of(&l).iter().any(|m| known.contains(*m))) { continue; }
            let Ok(d) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
            parsed += 1;
            let (s, i) = (d["s"].as_u64().unwrap_or(0), d["i"].as_u64().unwrap_or(0) as u32);
            if s > last_slot { if last_slot > 0 { emit(core.slot(s), &mut out, &mut recs); } last_slot = s; }
            if !d["err"].is_null() { continue; }
            let sig: [u8; 64] = d["sig"].as_str().and_then(|x| bs58::decode(x).into_vec().ok()).and_then(|v| v.try_into().ok()).unwrap_or([0u8; 64]);
            let pump_tx = d["progs"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(pump_s.as_str())));
            let evs: Vec<String> = d["ev"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            for raw in gd::tape_events(&evs) {
                if let Some(t) = arbx::dip::trade_event_raw(&raw) {
                    let fl = core.p.fleet.contains(&t.user);
                    let o = core.curve_trade(&t.mint, &t.user, t.buy, t.tok, t.vsol, t.vtok, s);
                    if !o.is_empty() { emit(o, &mut out, &mut recs); }
                    if fl { known.insert(bs58::encode(&t.mint).into_string()); }
                    continue;
                }
                match gd::decode(&raw) {
                    Some(gd::Ev::Create(c)) => {
                        let o = core.create_pool((s, i), &c, pump_tx, *arbx::pda::TOKEN_2022);
                        if core.follows(&c.pool) { known.insert(bs58::encode(&c.base_mint).into_string()); }
                        emit(o, &mut out, &mut recs);
                    }
                    Some(gd::Ev::Pool(e)) => { let o = core.pool_event((s, i), &sig, &e); emit(o, &mut out, &mut recs); }
                    None => {}
                }
            }
        }
        let _ = ch.wait();
        if fi % 24 == 0 { eprintln!("gd_replay {}/{} chunks, {lines} lines, {parsed} parsed, {recs} records, {:.0} s", fi + 1, files.len(), t0.elapsed().as_secs_f64()); }
    }
    emit(core.slot(last_slot + 1_000), &mut out, &mut recs);
    out.flush().unwrap();
    let _: Option<Pk> = None;
    eprintln!("gd_replay DONE {run}: {lines} lines, {parsed} parsed, {recs} records, last slot {last_slot}, {:.0} s | core {:?}", t0.elapsed().as_secs_f64(), core.c);
}
