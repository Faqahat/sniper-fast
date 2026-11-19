// dip52 PRE-DL7 parity replay (offline; reads files, sends nothing): the engine's rule code (arbx::predl7::Core, the same code
// src/bin/snipe_engine/ps52_predl7.rs drives) over the collector tape as flattened by
// ~/sniper-studies/sniper-predl7/engine_port/tape_convert.py, writing the Python shadow's record format for a line-by-line compare
// with shadow/records.jsonl.
//
// usage: predl7_replay --tape DIR [--preload FILE] [--out FILE] [--state-out FILE] [--sizes 0.69,2.0] [--from UNIX] [--to UNIX]
//   DIR: launches.json + txs_<unix>.jsonl (rows [s] = a clock tick, [s, i, bt, mint, user, isbuy, sol, tok, vsol, vtok, plain, sig16])
use arbx::predl7::{Core, Ev, Hist, Params, Sig, Tr};
use std::io::{BufRead, Write};

fn pk(s: &str) -> Option<[u8; 32]> { bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()) }

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let tape = arg("--tape").ok_or_else(|| anyhow::anyhow!("--tape DIR"))?;
    let sizes: Vec<f64> = arg("--sizes").unwrap_or_else(|| "0.69,2.0".into()).split(',').filter_map(|x| x.parse().ok()).collect();
    let (t0, t1) = (arg("--from").and_then(|x| x.parse::<u64>().ok()).unwrap_or(0), arg("--to").and_then(|x| x.parse::<u64>().ok()).unwrap_or(u64::MAX));
    let mut core = Core::new(Params::V1, sizes);
    if let Some(p) = arg("--preload") {
        let (w, n, slot) = core.hist.load(&p).map_err(|e| anyhow::anyhow!(e))?;
        eprintln!("preload {p}: wallets {w} records {n} last slot {slot}");
    }
    let lj: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{tape}/launches.json"))?)?;
    let mut nl = 0usize;
    for (m, v) in lj.as_object().ok_or_else(|| anyhow::anyhow!("launches.json: not an object"))? {
        let (Some(mint), Some(slot)) = (pk(m), v[0].as_u64()) else { continue };
        core.create(mint, slot, v[1].as_str().and_then(pk).unwrap_or([0u8; 32]));
        nl += 1;
    }
    let mut files: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(&tape)?.filter_map(|e| e.ok()).map(|e| e.path())
        .filter_map(|p| { let n = p.file_name()?.to_str()?.to_string(); let t = n.strip_prefix("txs_")?.strip_suffix(".jsonl")?.parse::<u64>().ok()?; Some((t, p)) }).collect();
    files.sort();
    let mut out: Box<dyn Write> = match arg("--out") { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p)?)), None => Box::new(std::io::stdout()) };
    let (mut n_tr, mut n_rec, mut n_files) = (0u64, 0u64, 0u64);
    let mut emit = |core: &mut Core, out: &mut Box<dyn Write>, n_rec: &mut u64| -> anyhow::Result<()> {
        for e in core.take() {
            if let Ev::Result(r) = e {
                let mut j = r.shadow_json();
                // not the shadow's: the holder's share of supply at the arm (>= 6% = also a T2 trigger size in the live runs)
                j["holder_pct"] = ((r.arm.bal / 1e15 * 1e4).round() / 100.0).into();
                // the holder's Token-2022 associated token account (what a live try's holder check reads)
                j["ata"] = arbx::predl7::b58(&arbx::pda::ata(&r.holder, &r.mint, &arbx::pda::TOKEN_2022)).into();
                if r.xcross.is_some() { j["xcross"] = r.engine_json(0.69, 0.5)["xcross"].clone(); }
                writeln!(out, "{j}")?;
                *n_rec += 1;
            }
        }
        Ok(())
    };
    for (_, p) in files.iter().filter(|(t, _)| *t >= t0 && *t < t1) {
        n_files += 1;
        for line in std::io::BufReader::new(std::fs::File::open(p)?).lines() {
            let line = line?;
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let Some(a) = v.as_array() else { continue };
            let Some(s) = a.first().and_then(|x| x.as_u64()) else { continue };
            core.clock(s);
            if a.len() >= 12 {
                let (Some(mint), Some(user)) = (a[3].as_str().and_then(pk), a[4].as_str().and_then(pk)) else { continue };
                let tr = Tr { s, i: a[1].as_u64().unwrap_or(0) as u32, bt: a[2].as_u64().unwrap_or(0), mint, user, buy: a[5].as_u64() == Some(1), sol: a[6].as_f64().unwrap_or(0.0),
                    tok: a[7].as_f64().unwrap_or(0.0), vsol: a[8].as_f64().unwrap_or(0.0), plain: a[10].as_u64() == Some(1), sig: Sig::Text(a[11].as_str().unwrap_or("")) };
                core.trade(&tr);
                n_tr += 1;
            }
            if !core.ev.is_empty() { emit(&mut core, &mut out, &mut n_rec)?; }
        }
    }
    core.finish();
    emit(&mut core, &mut out, &mut n_rec)?;
    out.flush()?;
    if let Some(p) = arg("--state-out") { Hist::save(&core.hist.to_json(core.cur_slot), &p).map_err(|e| anyhow::anyhow!(e))?; }
    eprintln!("files {n_files} launches {nl} trade rows {n_tr} (taken {} unknown-launch {}) arms {} refused {} records {n_rec} | wallets {} records {} listed now {}",
        core.n_trades, core.n_unknown, core.n_arms, core.n_refused, core.hist.wallets(), core.hist.recs(), core.hist.listed_now(&core.p));
    Ok(())
}
