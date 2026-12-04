// dip62s LR1 parity replay (offline; reads files, sends nothing): the ENGINE's LR1 code (arbx::lr1: the create-slot book, the 35
// inputs, the frozen model's evaluator, the L1 rule, the paper) over a recorded tape, one JSON line per trigger, for a line-by-line
// compare with the study (~/sniper-handoff/dip62s/lr1_parity.py).
//
// usage: lr1_replay --tape FILE.bin --model lr1_model.json --freq lr1_freq.json [--ours PUBKEY] [--out FILE.jsonl] [--paper 0.2]
//        lr1_replay --eval-x X.f32 --eval-p P.f64 --model lr1_model.json      (the evaluator on the study's own rows: max |diff| vs sklearn)
//   tape records (little-endian, chain order: slot, tx index, event index; a create before its own tx's trades):
//     0u8 create: mint[32] slot u64 idx u32 creator[32] signer[32] mayhem u8
//     1u8 trade:  mint[32] slot u64 idx u32 j u32 user[32] buy u8 sol u64 tok u64 vsol u64 vtok u64
//     2u8 slot:   slot u64 last_idx u64   (the slot's last tape tx index: the paper's spill rule)
use arbx::lr1;
use std::io::{Read, Write};

fn rd<const N: usize>(b: &[u8], o: &mut usize) -> [u8; N] { let mut a = [0u8; N]; a.copy_from_slice(&b[*o..*o + N]); *o += N; a }
fn u64_(b: &[u8], o: &mut usize) -> u64 { u64::from_le_bytes(rd::<8>(b, o)) }
fn u32_(b: &[u8], o: &mut usize) -> u32 { u32::from_le_bytes(rd::<4>(b, o)) }

fn main() -> anyhow::Result<()> {
    let argv: Vec<String> = std::env::args().collect();
    let arg = |f: &str| argv.iter().position(|x| x == f).and_then(|i| argv.get(i + 1)).cloned();
    let model = lr1::Model::from_bytes(&std::fs::read(arg("--model").ok_or_else(|| anyhow::anyhow!("--model FILE"))?)?).map_err(|e| anyhow::anyhow!(e))?;
    eprintln!("model {}: {} trees, selftest {} rows max |diff| {:e}", model.id, model.gbt.trees(), model.selftest_n, model.selftest_max);
    // the evaluator on the study's own rows
    if let (Some(xf), Some(pf)) = (arg("--eval-x"), arg("--eval-p")) {
        let (xb, pb) = (std::fs::read(xf)?, std::fs::read(pf)?);
        let n = pb.len() / 8;
        anyhow::ensure!(xb.len() == n * lr1::NF * 4, "X / P sizes differ");
        let (mut worst, mut flips, mut fires, mut exact) = (0f64, 0u64, 0u64, 0u64);
        let t0 = std::time::Instant::now();
        for k in 0..n {
            let mut x = [0f32; lr1::NF];
            for (c, v) in x.iter_mut().enumerate() { let o = (k * lr1::NF + c) * 4; *v = f32::from_le_bytes(xb[o..o + 4].try_into().unwrap()); }
            let want = f64::from_le_bytes(pb[k * 8..k * 8 + 8].try_into().unwrap());
            let got = model.gbt.predict(&x);
            worst = worst.max((got - want).abs());
            if got.to_bits() == want.to_bits() { exact += 1; }
            if lr1::model_fires(got, 1.0) != lr1::model_fires(want, 1.0) { flips += 1; }
            if lr1::model_fires(got, 1.0) { fires += 1; }
        }
        let us = t0.elapsed().as_secs_f64() * 1e6 / n.max(1) as f64;
        println!("{}", serde_json::json!({"eval_rows": n, "max_abs_diff": worst, "bit_identical": exact, "fire_tau1": fires, "fire_flips": flips, "us_per_row": us}));
        return Ok(());
    }
    let freq = lr1::Freq::from_bytes(&std::fs::read(arg("--freq").ok_or_else(|| anyhow::anyhow!("--freq FILE"))?)?).map_err(|e| anyhow::anyhow!(e))?;
    let ours: Vec<arbx::tx::Pk> = arg("--ours").and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).into_iter().collect();
    let paper_size: Option<f64> = arg("--paper").and_then(|s| s.parse().ok());
    let mut buf = Vec::new();
    std::fs::File::open(arg("--tape").ok_or_else(|| anyhow::anyhow!("--tape FILE"))?)?.read_to_end(&mut buf)?;
    let mut out: Box<dyn Write> = match arg("--out") { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p)?)), None => Box::new(std::io::stdout()) };
    let mut book = lr1::Book::new(&ours);
    let mut paper = lr1::Paper::default();
    let bot = |u: &arbx::tx::Pk| freq.set.contains(u);
    let (mut o, mut n_tr, mut n_trig, mut slot_now, mut ns) = (0usize, 0u64, 0u64, 0u64, 0f64);
    let mut id = 0u64;
    while o < buf.len() {
        let kind = buf[o]; o += 1;
        if kind == 2 {
            // the slot's last tape tx index (the spill rule)
            let (slot, mi) = (u64_(&buf, &mut o), u64_(&buf, &mut o));
            paper.note_idx(slot, mi);
            continue;
        }
        if kind == 0 {
            let mint = rd::<32>(&buf, &mut o); let slot = u64_(&buf, &mut o); let _idx = u32_(&buf, &mut o);
            let creator = rd::<32>(&buf, &mut o); let signer = rd::<32>(&buf, &mut o); let may = buf[o] != 0; o += 1;
            book.create(mint, slot, creator, signer, may);
            continue;
        }
        let mint = rd::<32>(&buf, &mut o); let s = u64_(&buf, &mut o); let i = u32_(&buf, &mut o); let j = u32_(&buf, &mut o);
        let user = rd::<32>(&buf, &mut o); let buy = buf[o] != 0; o += 1;
        let (sol, tok, vsol, vtok) = (u64_(&buf, &mut o), u64_(&buf, &mut o), u64_(&buf, &mut o), u64_(&buf, &mut o));
        n_tr += 1;
        if s > slot_now {
            slot_now = s;
            book.prune(slot_now);
            for p in paper.due(slot_now, 2) {
                writeln!(out, "{}", serde_json::json!({"ev": "paper", "id": p.id, "mint": bs58::encode(p.mint).into_string(), "m0": p.m0, "m0_fill": p.m0_fill, "rec": p.rec}))?;
            }
        }
        if paper_size.is_some() {
            let ours_row = book.ours.contains(&user);
            paper.trade(&mint, s, i, j, buy, ours_row, sol, vsol, vtok);
        }
        let t0 = std::time::Instant::now();
        let Some(t) = book.trade(&mint, s, i, j, user, buy, sol, tok, vsol, vtok, &bot) else { continue };
        let pred = model.gbt.predict(&t.x);
        ns += t0.elapsed().as_nanos() as f64;
        n_trig += 1;
        let fire = lr1::model_fires(pred, 1.0);
        let rule = lr1::Rule::L1.check(&t.x);
        // the paper of EVERY model fire (the study prices every event: its rows are compared one by one)
        if let (Some(sz), true) = (paper_size, fire) {
            id += 1;
            paper.open(id, &t, sz, lr1::GUARD, 1, serde_json::Value::Null);
        }
        writeln!(out, "{}", serde_json::json!({"mint": bs58::encode(t.mint).into_string(), "s": s, "i": i, "j": j, "user": bs58::encode(user).into_string(), "buy": buy,
            "x": t.x.iter().map(|v| *v as f64).collect::<Vec<_>>(), "pred": pred, "fire": fire, "rule": rule.is_none(), "rule_why": rule, "prior": t.prior, "taken": t.taken, "nth": t.nth,
            "paper_id": if paper_size.is_some() && fire { Some(id) } else { None }}))?;
    }
    for p in paper.due(u64::MAX / 4, 0) {
        writeln!(out, "{}", serde_json::json!({"ev": "paper", "id": p.id, "mint": bs58::encode(p.mint).into_string(), "m0": p.m0, "m0_fill": p.m0_fill, "rec": p.rec}))?;
    }
    out.flush()?;
    eprintln!("{}", serde_json::json!({"trades": n_tr, "triggers": n_trig, "book": format!("{:?}", book.st), "us_per_trigger_incl_model": ns / 1e3 / n_trig.max(1) as f64}));
    Ok(())
}
