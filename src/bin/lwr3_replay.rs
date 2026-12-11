// dip77 LWR3 parity replay (offline; reads files, sends nothing): the ENGINE's LWR3 code (arbx::lwr3: the book's rows / events / 93
// inputs, the wallet ledger with its PKT-midnight roll, the frozen model's trees, the trigger rule and the per-token gap) over a
// recorded run, one binary record per scored event, for the compare with the study's code (~/sniper-handoff/dip77/lwr3_parity.py).
//
// usage: lwr3_replay --tape RUN.bin --model lwr3_model.json --wallets lwr3_wallets.bin [--no-cutoff] [--theta 0.010] [--out FILE]
//        lwr3_replay --eval-x X.f32 --eval-p P.f64 --model lwr3_model.json      (the trees on the study's own rows: max |diff| vs sklearn)
//   tape (lwr3_build.py tape; little endian, chain order):
//     0u8 create: mint u64, slot u64, idx u64, mayhem u8
//     1u8 tx: slot u64, idx u64, bt f64, fee u64, cup u64 (MAX none), tip u64, nev u32, nrows u32, then per row:
//             j u32, mint u64, user u64, buy u8, creator u8, qa u64, vsol u64, vtok u64, ubal u64 (MAX none)
//   out record (little endian, 435 bytes): s u64, i u64, j u32, mint u64, user u64, age u64, score f64 (NaN none), x 93 x f32, cand u8,
//     selected u8, accepted u8, ns u64
use arbx::lwr3;
use std::io::{Read, Write};


fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let flag = |f: &str| argv.iter().any(|x| x == f);
    let mb = std::fs::read(arg("--model").ok_or_else(|| anyhow::anyhow!("--model FILE"))?)?;
    let model = lwr3::Model::from_bytes(&mb).map_err(|e| anyhow::anyhow!(e))?;
    eprintln!("model {}: {}", model.id, model.meta);
    if let (Some(xf), Some(pf)) = (arg("--eval-x"), arg("--eval-p")) {
        let (xb, pb) = (std::fs::read(xf)?, std::fs::read(pf)?);
        let n = pb.len() / 8;
        anyhow::ensure!(xb.len() == n * lwr3::NF * 4, "X / P sizes differ");
        let (mut worst, mut exact, mut flips, mut fires) = (0f64, 0u64, 0u64, 0u64);
        let t0 = std::time::Instant::now();
        let mut x = [0f32; lwr3::NF];
        for k in 0..n {
            for (c, v) in x.iter_mut().enumerate() { let o = (k * lwr3::NF + c) * 4; *v = f32::from_le_bytes(xb[o..o + 4].try_into().unwrap()); }
            let want = f64::from_le_bytes(pb[k * 8..k * 8 + 8].try_into().unwrap());
            let got = model.score(&x);
            worst = worst.max((got - want).abs());
            if got.to_bits() == want.to_bits() { exact += 1; }
            if lwr3::fires(got, 0.010) != lwr3::fires(want, 0.010) { flips += 1; }
            if lwr3::fires(got, 0.010) { fires += 1; }
        }
        let ns = t0.elapsed().as_secs_f64() * 1e9 / n.max(1) as f64;
        println!("{}", serde_json::json!({"eval_rows": n, "max_abs_diff": worst, "bit_identical": exact, "fire_theta_010": fires, "fire_flips": flips, "ns_per_row": ns}));
        return Ok(());
    }
    let rule = lwr3::Rule { theta: arg("--theta").and_then(|s| s.parse().ok()).unwrap_or(0.010), ..Default::default() };
    let mut book = lwr3::Book::new();
    if let Some(w) = arg("--wallets") {
        let t0 = std::time::Instant::now();
        let mut l = lwr3::Ledger::from_bytes(&std::fs::read(w)?).map_err(|e| anyhow::anyhow!(e))?;
        if flag("--no-cutoff") { l.cutoff = 0; }
        eprintln!("wallets {} loaded in {:.1} s: {}", l.id, t0.elapsed().as_secs_f64(), l.meta);
        book.set_ledger(l);
    }
    let mut buf = Vec::new();
    std::fs::File::open(arg("--tape").ok_or_else(|| anyhow::anyhow!("--tape FILE"))?)?.read_to_end(&mut buf)?;
    let mut out: Box<dyn Write> = match arg("--out") { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p)?)), None => Box::new(std::io::sink()) };
    let mut trigs = Vec::new();
    let mut lat: Vec<u64> = Vec::new();
    let mut lat_tx: Vec<u64> = Vec::new();
    let mut nrec = 0u64;
    let mut werr: Option<std::io::Error> = None;
    let t_all = std::time::Instant::now();
    lwr3::tape_for_each(&buf, |r| match r {
        lwr3::TapeRec::Create { mint, slot, idx, mayhem } => book.create(&mint, slot, idx, mayhem),
        lwr3::TapeRec::Tx { slot, idx, bt, tx } => {
            book.tick(slot);
            trigs.clear();
            let t0 = arbx::feeds::clock::now_ns();
            book.on_tx(slot, idx, bt, &tx, Some(&model), &rule, true, &mut trigs);
            let dt = arbx::feeds::clock::now_ns() - t0;
            if !trigs.is_empty() { lat_tx.push(dt); }
            for t in &trigs {
                let cand = t.why != Some("not_candidate");
                if cand { lat.push(t.ns); }
                let mut r = Vec::with_capacity(435);
                r.extend_from_slice(&t.s.to_le_bytes()); r.extend_from_slice(&t.i.to_le_bytes()); r.extend_from_slice(&t.j.to_le_bytes());
                r.extend_from_slice(&lwr3::h64(&t.mint).to_le_bytes()); r.extend_from_slice(&lwr3::h64(&t.user).to_le_bytes()); r.extend_from_slice(&t.age.to_le_bytes());
                r.extend_from_slice(&t.score.unwrap_or(f64::NAN).to_le_bytes());
                for v in t.x { r.extend_from_slice(&v.to_le_bytes()); }
                r.push(cand as u8); r.push(t.selected as u8); r.push(t.accepted as u8);
                r.extend_from_slice(&t.ns.to_le_bytes());
                if let Err(e) = out.write_all(&r) { werr = Some(e); }
                nrec += 1;
            }
        }
    }).map_err(|e| anyhow::anyhow!(e))?;
    if let Some(e) = werr { return Err(e.into()); }
    book.flush();
    out.flush()?;
    let q = |v: &mut Vec<u64>, p: f64| -> u64 { if v.is_empty() { return 0; } v.sort_unstable(); v[((v.len() - 1) as f64 * p).round() as usize] };
    let l = book.led.as_ref();
    println!("{}", serde_json::json!({"records": nrec, "stats": format!("{:?}", book.st), "tokens_left": book.len(), "buyers_left": book.buyers(),
        "ledger": l.map(|l| serde_json::json!({"day": l.day, "rolls": l.rolls, "rolled_events": l.rolled_events, "late": l.late, "own_pending": l.own.len(), "wallets": l.map.len()})),
        "ns_per_candidate": {"p50": q(&mut lat, 0.5), "p90": q(&mut lat, 0.9), "p99": q(&mut lat, 0.99), "max": q(&mut lat, 1.0), "n": lat.len()},
        "ns_per_tx_with_events": {"p50": q(&mut lat_tx, 0.5), "p99": q(&mut lat_tx, 0.99), "max": q(&mut lat_tx, 1.0)},
        "wall_s": t_all.elapsed().as_secs_f64()}));
    Ok(())
}
