// dip100 SELLER (sl1): the offline tool. The engine's own core (src/seller.rs) over the study's tapes. Reads files, sends nothing, no RPC.
//   model MODEL.sl1m ROWS.bin                     the walker against scikit-learn's own answers
//   golden MODEL [DIR]                            agent YOUNG's golden files: every input, every score
//   run RUNS.txt [--from RUN] [--to RUN] [--in STATE] [--out STATE] [--model M] [--check DIR (UM_ / UX_ tables)] [--live] [--dump DIR]
//        the tapes in order; --out: the wallets' records after the last one; --check: inputs and scores of every row of the study's tables against
//        ours; --live: a coin that leaves the standard curve is dropped only from that trade on, and only the create's mark counts;
//        --paper DIR: DIR/L_<run>.bin (the study's picks) -> DIR/R_<run>.bin (what each would have paid)
//        --dump: the best holder of every coin-slot with a score over 63,000 lamports
//   n89 RUNS ...                                  agent N89's scorer over the tapes (see `fn n89`)
//   files YOUNG.sl1m YOUNG.sl1s N89.sl1m N89.sl1n   the four files of the arm's start as the engine reads them (sha256 of the models, check sums)
//   both RUNS_YOUNG RUNS_N89 ...                  the two models together as the engine runs them (see `fn both`)
use arbx::seller::{golden, self as sl, Core, Named};
use arbx::seller_model::{Model, NF, SHA256};
use arbx::{seller_pre, seller_tape};
use rustc_hash::FxHashMap;
use std::io::Write;
use std::time::Instant;

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("model") => model(&a[1], &a[2]),
        Some("run") => run(&a[1..]),
        Some("n89") => n89(&a[1..]),
        Some("both") => both(&a[1..]),
        Some("files") => files(&a[1..]),
        Some("golden") => golden(&a[1], a.get(2).map_or(golden::DIR, |s| s.as_str())),
        _ => anyhow::bail!("model MODEL ROWS | golden MODEL [DIR] | n89 RUNS ... | run RUNS ..."),
    }
}
fn files(a: &[String]) -> anyhow::Result<()> {
    use arbx::seller_n89 as n;
    let e = anyhow::Error::msg;
    let [my, sy, mn, sn] = a else { anyhow::bail!("files YOUNG.sl1m YOUNG.sl1s N89.sl1m N89.sl1n") };
    let y = Model::load(my, Some(SHA256), &sl::input_names()).map_err(e)?;
    let (w, h) = seller_pre::load(sy, 1 << 20).map_err(e)?;
    let z = Model::load(mn, Some(arbx::seller_model::SHA256_N89), &n::input_names()).map_err(e)?;
    let (v, i) = n::load(sn).map_err(e)?;
    println!("YOUNG {} trees, slot {}, {} wallets, {} MB in memory\nN89 {} trees, slot {}, {} wallets, {} MB in memory", y.trees(), h.slot, h.n, w.bytes() >> 20, z.trees(), i.slot, v.len(), v.bytes() >> 20);
    Ok(())
}
fn model(m: &str, r: &str) -> anyhow::Result<()> {
    let m = Model::load(m, Some(SHA256), &sl::input_names()).map_err(anyhow::Error::msg)?;
    let b = std::fs::read(r)?;
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let (n, k) = (u(4), u(8));
    anyhow::ensure!(&b[..4] == b"SL1R" && k == NF, "rows file");
    let x: Vec<f32> = b[12..12 + n * k * 4].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    let y: Vec<f64> = b[12 + n * k * 4..].chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
    let (mut mp, mut mv, mut exact, mut ms) = (0f64, 0f64, 0usize, 0f64);
    let t0 = Instant::now();
    let pv: Vec<_> = x.chunks_exact(NF).map(|r| m.eval(r)).collect();
    let el = t0.elapsed();
    for (i, p) in pv.iter().enumerate() {
        let (a, c) = (y[i * 2], y[i * 2 + 1]);
        mp = mp.max((p.p - a).abs()); mv = mv.max((p.v - c).abs()); ms = ms.max((p.p * p.v - a * c).abs()); if p.p == a && p.v == c { exact += 1; }
    }
    println!("walker: {n} rows, bit-equal {exact}, largest difference p {mp:e} v {mv:e} score {ms:e}; {:.2} us a row ({} trees)", el.as_secs_f64() * 1e6 / n as f64, m.trees());
    Ok(())
}

/// YOUNG's golden files: his state, his stream, every input and score of his rows
fn golden(m: &str, d: &str) -> anyhow::Result<()> {
    let m = Model::load(m, Some(SHA256), &sl::input_names()).map_err(anyhow::Error::msg)?;
    let t0 = Instant::now();
    let mut c = golden::core(d, Some(m))?;
    let (e, (a, b)) = (golden::events(d)?, golden::slice(d)?);
    println!("golden {d}: slots {}..{b}, {} events, {} wallets, {} coins at the start, read in {:.1} s", a + 1, e.len(), c.w.len(), c.mem_coins(), t0.elapsed().as_secs_f64());
    c.keep_x = Some(Vec::new());
    let (mut out, mut i, mut us) = (Vec::new(), 0, Vec::new());
    for t in a + 1..=b { let t1 = Instant::now(); golden::feed(&mut c, &e, &mut i, t); c.close(t, &mut out); us.push(t1.elapsed().as_nanos() as f64 / 1e3); }
    let r = golden::compare(d, &out, c.keep_x.as_ref().unwrap())?;
    us.sort_by(|a, b| a.total_cmp(b));
    let q = |p: f64| us[((us.len() - 1) as f64 * p) as usize];
    println!("rows {} golden {} missing {} extra {} | other holder {} other bag {} | all 143 inputs bit-equal {} , an input off by > 1e-4 (relative) {} , worst {:e} | score equal {} , off by > 1e-5 {} , worst {:e} | armed in the golden rows {} , armed only in one {}",
        r.rows, r.golden, r.missing, r.extra, r.other_holder, r.other_bag, r.same, r.off, r.worst_input, r.score_same, r.score_off, r.worst_score, r.arm, r.arm_other);
    println!("slot us p50 {:.1} p99 {:.1} max {:.1} | {:?}", q(0.5), q(0.99), q(1.0), c.n);
    anyhow::ensure!(r.rows == r.golden && r.missing + r.extra + r.other_holder + r.off + r.score_off == 0, "NOT EQUAL");
    println!("GOLDEN OK");
    Ok(())
}

/// THE ENGINE'S OWN BOOK (src/seller_both.rs) over one or more tapes: both models, the live rules (a coin must be seen born, dropped at its first trade off
/// the curve, the live clock rule for events still open), the paper of the arm.
/// THE DAILY FORWARD TEST (a finished tape extract or one that is still growing; the state files are read, never changed):
///   both - - --tr PREFIX --gt TRIES.npy --launches launches.jsonl --model-y F --model-n F --in-y F --in-n F --picks OUT.tsv [--arms ARMS.tsv] --out PREFIX [--size SOL] [--cut SLOTS] [--b SHARE] [--place TXS] [--tries N] [--try-fee SOL] [--max-open N] [--thr X] [--thr2 X] [--cost SOL] [--ours W,W] [--lose SHARE]
///   PREFIX.tr.bin / .keys.bin = the extract; slots the start files already have are skipped; --cut: the newest slots left out (a growing tape: 60);
///   OUT.tsv: every agreed coin-slot with its paper under the chain rule; ARMS.tsv: every coin-slot a model arms, as it arms it; --out: both start files after the tape (PREFIX.sl1s / .sl1n)
///   both RUNS_YOUNG RUNS_N89 --model-y F --model-n F --run RUN [--to RUN] [--in-y F] [--in-n F] [--start SLOT] [--stop SLOT] [--save SLOT:PREFIX ..] [--dump FILE] [--size SOL] [--drop X] [--study]
/// --start: the engine starts there: nothing before it is seen; --save: writes both start files at the end of that slot (PREFIX.sl1s / .sl1n) without
/// touching the run; --study: the study's rules (coins known by their first trade, off-curve coins left out as a whole). Dump rows: 27 x 8 bytes
fn both(a: &[String]) -> anyhow::Result<()> {
    use arbx::{seller_both as b, seller_n89 as n};
    let study = a.iter().any(|x| x == "--study");
    let one = arg(a, "--tr");
    let (ry, rn): (Vec<seller_tape::RunLine>, FxHashMap<String, String>) = match &one {
        Some(p) => (vec![seller_tape::RunLine { run: "tape".into(), prefix: p.clone(), lau: arg(a, "--launches").unwrap_or_default(), next: 0 }], [("tape".to_string(), arg(a, "--gt").unwrap_or_default())].into_iter().collect()),
        None => (seller_tape::runs(&a[0])?, std::fs::read_to_string(&a[1])?.lines().map(|l| { let p: Vec<&str> = l.split_whitespace().collect(); (p[0].to_string(), p[2].to_string()) }).collect()),
    };
    let from = if one.is_some() { "tape".into() } else { arg(a, "--run").unwrap_or_default() };
    let to = arg(a, "--to").unwrap_or(from.clone());
    let cut: u32 = arg(a, "--cut").map_or(Ok(0), |x| x.parse())?;
    let mut picks = arg(a, "--picks").map(|d| std::fs::File::create(d).map(std::io::BufWriter::new)).transpose()?;
    if let Some(f) = picks.as_mut() { writeln!(f, "slot\tmint\tholder\tsame_holder\tage\tyoung_ev\tn89_ev\tbag\tvsol\tsold_before\tsold\tearly\twhy_not_counted\tfee\tfilled\tplain\tcautious\texit_slot\tchance\tchance_plain\tchance_cautious\tstudy_filled\tstudy_plain")?; }
    let mut armf = arg(a, "--arms").map(|d| std::fs::File::create(d).map(std::io::BufWriter::new)).transpose()?;
    if let Some(f) = armf.as_mut() { writeln!(f, "slot\tmint\tyoung\tn89\tyoung_ev\tn89_ev\tyoung_holder\tn89_holder\typ\tyv\tybag\tydrop\tyvsol\tyage\tybroken")?; }
    let (mut start, stop): (u32, u32) = (arg(a, "--start").map_or(Ok(0), |x| x.parse())?, arg(a, "--stop").map_or(Ok(u32::MAX), |x| x.parse())?);
    let saves: Vec<(u32, String)> = a.iter().enumerate().filter(|x| x.1 == "--save").map(|(i, _)| { let (s, p) = a[i + 1].split_once(':').unwrap(); (s.parse().unwrap(), p.to_string()) }).collect();
    // --ours W,W: more wallets of ours (after a wallet change)
    let own: Vec<_> = OWN.iter().map(|w| w.to_string()).chain(arg(a, "--ours").iter().flat_map(|x| x.split(',').map(String::from).collect::<Vec<_>>())).filter(|w| !w.is_empty()).map(|w| arbx::tx::pk(&w)).collect();
    let my = Model::load(&arg(a, "--model-y").unwrap(), Some(SHA256), &sl::input_names()).map_err(anyhow::Error::msg)?;
    let mn = Model::load(&arg(a, "--model-n").unwrap(), Some(arbx::seller_model::SHA256_N89), &n::input_names()).map_err(anyhow::Error::msg)?;
    let wy = match arg(a, "--in-y") { Some(p) => { let (w, h) = seller_pre::load(&p, 1 << 20).map_err(anyhow::Error::msg)?; println!("YOUNG state {p}: {} wallets, slot {}", h.n, h.slot); if one.is_some() { start = start.max(h.slot + 1); } w } None => sl::Wallets::new(1 << 20) };
    let wn = match arg(a, "--in-n") { Some(p) => { let (w, h) = n::load(&p).map_err(anyhow::Error::msg)?; println!("N89 state {p}: {} wallets, slot {}", w.len(), h.slot); if one.is_some() { start = start.max(h.slot + 1); } w } None => Default::default() };
    let mut k = b::Keys::default();
    if let Some(x) = arg(a, "--size") { k.size = x.parse()?; }
    if let Some(x) = arg(a, "--drop") { k.drop = x.parse()?; }
    if let Some(x) = arg(a, "--b") { k.b_share = x.parse()?; }
    if let Some(x) = arg(a, "--place") { k.place = x.parse()?; }
    if let Some(x) = arg(a, "--tries") { k.tries = x.parse()?; }
    if let Some(x) = arg(a, "--try-fee") { k.try_fee = x.parse()?; }
    if let Some(x) = arg(a, "--max-open") { k.max_open = x.parse()?; }
    if let Some(x) = arg(a, "--thr") { k.thr_y = x.parse()?; }
    if let Some(x) = arg(a, "--thr2") { k.thr_n = x.parse()?; }
    if let Some(x) = arg(a, "--cost") { k.cost = x.parse()?; }
    // --lose X: this share of the others' tries never arrives (what a hole in the live stream would do); no part of any normal run
    let lose: f64 = arg(a, "--lose").map_or(Ok(0.0), |x| x.parse())?;
    let mut dice = 0x9E37_79B9_7F4A_7C15u64;
    if a.iter().any(|x| x == "--one") { k.both = false; }
    let mut c = b::Both::new(Core::new(Some(my), wy, &own, !study), Some(n::N89::new(Some(mn), wn, &own)), k);
    let mut dump = arg(a, "--dump").map(|d| std::fs::File::create(d).map(std::io::BufWriter::new)).transpose()?;
    let mut last = 0;
    for r in ry.iter().filter(|r| r.run >= from && r.run <= to) {
        let t = seller_tape::load(r, study)?;
        c.y.new_tape(); if let Some(n) = c.n.as_mut() { n.new_tape(); }
        let by: FxHashMap<u64, usize> = t.keys.iter().enumerate().map(|(i, k)| (sl::id8(k), i)).collect();
        let g = std::fs::read(&rn[&r.run])?;
        let go = 10 + u16::from_le_bytes([g[8], g[9]]) as usize;
        let gz = if String::from_utf8_lossy(&g[..go]).contains("'prog'") { 40 } else { 24 };
        let u8_ = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let u4 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let gr: Vec<&[u8]> = g[go..].chunks_exact(gz).collect();
        let mut la = t.launches.clone(); la.sort_by_key(|l| l.2);
        let s0 = t.s0.max(start);
        let (mut li, mut gi, mut i) = (la.partition_point(|l| l.2 < start), gr.partition_point(|b| u4(b, 0) < s0), t.rows.partition_point(|x| x.slot < s0));
        let (mut us, mut out, mut done) = (Vec::new(), Vec::new(), Vec::new());
        let (m0, n0, t0) = (c.money.clone(), c.cnt.clone(), Instant::now());
        let s1 = t.s1.min(stop).saturating_sub(cut);
        for s in s0..=s1 {
            let t1 = Instant::now();
            while li < la.len() && la[li].2 <= s { let l = la[li]; li += 1; if let Some(&i) = by.get(&l.0) { let mut u = [0u8; 32]; u[..8].copy_from_slice(&l.1.to_le_bytes()); c.create(&t.keys[i], l.2, &u, l.3); } }
            while gi < gr.len() && u4(gr[gi], 0) <= s { let b = gr[gi]; for _ in 0..u16::from_le_bytes([b[4], b[5]]) { dice ^= dice << 13; dice ^= dice >> 7; dice ^= dice << 17; if (dice >> 11) as f64 / (1u64 << 53) as f64 >= lose { c.try_(u4(b, 0), u8_(b, 8), u8_(b, 16)); } } gi += 1; }
            while i < t.rows.len() && t.rows[i].slot <= s { c.trade(&t.rows[i]); i += 1; }
            c.close(s, 0, &mut out, &mut done);
            us.push(t1.elapsed().as_secs_f32() * 1e6);
            if let Some(f) = armf.as_mut() {
                let h = |x: &Option<Named>| x.as_ref().map_or("-".to_string(), |x| bs58::encode(x.holder_pk).into_string());
                for a in out.iter().filter(|a| a.ya || a.na) { let y = a.y.as_ref(); let q = |f: &dyn Fn(&Named) -> f64| y.map_or(0.0, f);
                    writeln!(f, "{}\t{}\t{}\t{}\t{:.9}\t{:.9}\t{}\t{}\t{:.6}\t{:.9}\t{:.0}\t{:.6}\t{:.0}\t{}\t{}", a.slot, bs58::encode(a.mint).into_string(), a.ya as u8, a.na as u8, a.y_ev(), a.n_ev(), h(&a.y), h(&a.n), q(&|y| y.pv.p), q(&|y| y.pv.v), q(&|y| y.bag), q(&|y| y.xd as f64), q(&|y| y.v as f64), y.map_or(0, |y| y.age), y.is_some_and(|y| y.broken) as u8)?; }
            }
            for (_, p) in saves.iter().filter(|x| x.0 == s) {
                let (a1, _) = seller_pre::save(&format!("{p}.sl1s"), &c.y.w, s, 0, serde_json::json!({}))?;
                let (a2, _) = c.n.as_ref().unwrap().save(&format!("{p}.sl1n"), s, 0, serde_json::json!({}))?;
                println!("saved {p} at the end of slot {s}: {a1} / {a2} wallets");
            }
            if let Some(f) = picks.as_mut() {
                for w in done.iter().filter(|w| w.arm.agree()) {
                    let (y, c, f1) = (w.arm.y.as_ref().unwrap(), &w.chain, w.chain.at.unwrap_or_default());
                    writeln!(f, "{}\t{}\t{}\t{}\t{}\t{:.3e}\t{:.3e}\t{:.0}\t{:.0}\t{:.4}\t{:.4}\t{}\t{}\t{:.7}\t{}\t{:.6}\t{:.6}\t{}\t{:.4}\t{:.6}\t{:.6}\t{}\t{:.6}", w.arm.slot, bs58::encode(w.arm.mint).into_string(), bs58::encode(y.holder_pk).into_string(), w.arm.same() as u8, y.age,
                        w.arm.y_ev(), w.arm.n_ev(), y.bag, y.v, c.sold1, c.sold, c.early as u8, w.out.unwrap_or("-"), w.fee, c.at.is_some() as u8, f1.pnl, f1.cautious, f1.exit, c.f, c.pnl, c.cautious, w.study.at.is_some() as u8, w.study.at.map_or(0.0, |x| x.pnl))?;
                }
            }
            if let Some(d) = dump.as_mut() {
                let mut put = |a: &b::Arm, w: Option<&b::Would>| -> std::io::Result<()> {
                    let (y, n) = (a.y.as_ref(), a.n.as_ref());
                    let mut v: Vec<u64> = vec![sl::id8(&a.mint), a.slot as u64, a.ya as u64 | (a.na as u64) << 1 | (a.same() as u64) << 2 | (w.is_some_and(|w| w.chain.early) as u64) << 3, y.map_or(0, |x| x.holder), n.map_or(0, |x| x.holder)];
                    let p = |q: Option<&arbx::seller_paper::Paper>| -> [f64; 8] { q.map_or([0.0; 8], |p| [p.f, p.pnl, p.cautious, p.at.is_some() as u8 as f64, p.at.map_or(0.0, |f| f.pnl), p.at.map_or(0.0, |f| f.cautious), p.at.map_or(0.0, |f| f.exit as f64), p.sold]) };
                    let f = [a.y_ev(), a.n_ev(), y.map_or(0.0, |x| x.bag), y.map_or(0.0, |x| x.v), w.map_or(0.0, |w| w.out.is_none() as u8 as f64), w.map_or(0.0, |w| w.plain - w.fee)];
                    v.extend(f.iter().chain(&p(w.map(|w| &w.study))).chain(&p(w.map(|w| &w.chain))).map(|x| x.to_bits()));
                    for x in v { d.write_all(&x.to_le_bytes())?; }
                    Ok(())
                };
                for a in out.iter().filter(|a| a.na && !a.ya) { put(a, None)?; }
                for w in &done { put(&w.arm, Some(w))?; }
            }
        }
        last = s1;
        let (m, n) = (&c.money, &c.cnt);
        println!("{} slots {} | coin-slots scored {} YOUNG arms {} N89 arms {} both {} (same holder {}) | paper: tried {} fills {} (early {}) fees {:.3} plain {:+.3} cautious {:+.3} net {:+.3} / {:+.3} ; study rule fills {} {:+.3} / {:+.3} ; lost {} | {:.1}s slot us {}", r.run, us.len(),
            n.coin_slots - n0.coin_slots, n.y - n0.y, n.n - n0.n, n.agree - n0.agree, n.same - n0.same, m.slots - m0.slots, m.fills - m0.fills, m.early - m0.early, m.fees - m0.fees, m.plain - m0.plain, m.cautious - m0.cautious,
            m.plain - m0.plain - m.fees + m0.fees, m.cautious - m0.cautious - m.fees + m0.fees, m.study_fills - m0.study_fills, m.study_plain - m0.study_plain, m.study_cautious - m0.study_cautious, m.lost - m0.lost, t0.elapsed().as_secs_f64(), pct(&mut us));
        println!("   YOUNG {:?}\n   N89 {:?}", c.y.n, c.n.as_ref().unwrap().n);
    }
    if let Some(p) = arg(a, "--out") {
        let (a1, _) = seller_pre::save(&format!("{p}.sl1s"), &c.y.w, last, 0, serde_json::json!({"by": "sl1_replay"}))?;
        let (a2, _) = c.n.as_ref().unwrap().save(&format!("{p}.sl1n"), last, 0, serde_json::json!({"by": "sl1_replay"}))?;
        println!("start files {p}.sl1s / .sl1n: up to slot {last}, {a1} / {a2} wallets");
    }
    Ok(())
}

/// agent N89's scorer over the tapes. RUNS: run, trades' prefix, tries file (.npy), his candidate rows (sl1_n89_rows.py; "-": none), first slot of the next
/// tape. --quiet Q: the live rule for events still open (else: the coin's last slot on the tape, as the study); --no-tries; --dump DIR: every row
fn n89(a: &[String]) -> anyhow::Result<()> {
    use arbx::seller::Scorer;
    use arbx::seller_n89 as n;
    let runs: Vec<Vec<String>> = std::fs::read_to_string(&a[0])?.lines().map(|l| l.split_whitespace().map(String::from).collect()).collect();
    let model = arg(a, "--model").map(|m| Model::load(&m, Some(arbx::seller_model::SHA256_N89), &n::input_names())).transpose().map_err(anyhow::Error::msg)?;
    let (from, to) = (arg(a, "--from"), arg(a, "--to"));
    let quiet: Option<u32> = arg(a, "--quiet").map(|q| q.parse()).transpose()?;
    let shown: u64 = arg(a, "--show").map_or(Ok(0), |q| q.parse())?;
    let no_tries = a.iter().any(|x| x == "--no-tries");
    let own: Vec<_> = arbx::seller_tape::OWN.iter().map(|w| arbx::tx::pk(w)).collect();
    let w = match arg(a, "--in") { Some(p) => { let t0 = Instant::now(); let (w, h) = n::load(&p).map_err(anyhow::Error::msg)?; println!("state {p}: {} wallets, slot {}, read in {:.0} ms, {} MB in memory", w.len(), h.slot, t0.elapsed().as_secs_f64() * 1e3, w.bytes() >> 20); w } None => Default::default() };
    let mut c = n::N89::new(model, w, &own);
    if let Some(q) = quiet { c.quiet = n::Quiet::Slots(q); } else { c.idle = u32::MAX; }
    let mut last = 0u32;
    for r in runs.iter().skip_while(|r| from.as_ref().is_some_and(|f| *f != r[0])) {
        let t0 = Instant::now();
        let t = seller_tape::load(&seller_tape::RunLine { run: r[0].clone(), prefix: r[1].clone(), lau: String::new(), next: r[4].parse()? }, true)?;
        let g = std::fs::read(&r[2])?;
        let go = 10 + u16::from_le_bytes([g[8], g[9]]) as usize;
        // (slot, tries, .., coin, signer sit at the same places in both kinds of file; the older ones have 16 bytes more)
        let gz = if String::from_utf8_lossy(&g[..go]).contains("'prog'") { 40 } else { 24 };
        let u8_ = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let u4 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        c.new_tape();
        let mut lastm: FxHashMap<u64, u32> = FxHashMap::default();
        for x in &t.rows { lastm.insert(sl::id8(&x.mint), x.slot); }
        if quiet.is_none() { c.quiet = n::Quiet::Known(lastm.clone()); }
        // (the study counts the minutes that two tapes share twice; here the older tape ends where the newer one begins)
        let end: u32 = r[4].parse()?;
        let want: Vec<[u8; 196]> = if r[3] == "-" { vec![] } else { std::fs::read(&r[3])?.chunks_exact(196).map(|b| -> [u8; 196] { b.try_into().unwrap() }).filter(|b| end == 0 || u4(b, 16) < end).collect() };
        let ix: FxHashMap<(u64, u64, u32), usize> = want.iter().enumerate().map(|(i, b)| ((u8_(b, 0), u8_(b, 8), u4(b, 16)), i)).collect();
        c.keep_x = (!want.is_empty()).then(Vec::new);
        let golden = arg(a, "--golden").map(|d| -> anyhow::Result<_> { Ok((serde_json::from_slice::<serde_json::Value>(&std::fs::read(format!("{d}/golden_state.json"))?)?, std::fs::read(format!("{d}/golden_rows.bin"))?)) }).transpose()?;
        let grows: FxHashMap<(u64, u64, u32), &[u8]> = golden.iter().flat_map(|g| g.1.chunks_exact(220)).map(|b| ((u8_(b, 0), u8_(b, 8), u4(b, 16)), b)).collect();
        let (mut gn, mut geq, mut gpv, mut garm, mut garmw, mut gextra, mut gea) = (0, 0, 0, 0, 0, 0, 0);
        const G0: u32 = 485_563_421;
        const G1: u32 = 485_568_964;
        if golden.is_some() { c.keep_x = Some(Vec::new()); }
        let mut dump = match arg(a, "--dump") { Some(d) => Some(std::io::BufWriter::new(std::fs::File::create(format!("{d}/N_{}.bin", r[0]))?)), None => None };
        let (mut i, mut gi, mut out, mut us) = (0usize, 0usize, Vec::new(), Vec::new());
        let gr: Vec<&[u8]> = g[go..].chunks_exact(gz).collect();
        while gi < gr.len() && u4(gr[gi], 0) < t.s0.saturating_sub(12) { gi += 1; }
        let (mut hit, mut same, mut off, mut armed_same, mut armed_want, mut armed_other, mut extra, mut worst) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, Vec::new(), [0f64; n::NF]);
        let mut nd = [0u64; n::NF];
        for s in t.s0..=t.s1 {
            let t1 = Instant::now();
            while !no_tries && gi < gr.len() && u4(gr[gi], 0) <= s { let b = gr[gi]; c.tries_n(u4(b, 0), u8_(b, 8), u8_(b, 16), u16::from_le_bytes([b[4], b[5]]) as u32); gi += 1; }
            while i < t.rows.len() && t.rows[i].slot <= s { c.trade(&t.rows[i]); i += 1; }
            out.clear();
            if let Some(k) = c.keep_x.as_mut() { k.clear(); }
            c.close(s, &mut out);
            us.push(t1.elapsed().as_nanos() as f64 / 1e3);
            if let Some((st, _)) = golden.as_ref().filter(|_| s == G0 - 61) {
                let (mut miss, mut n) = (0, 0);
                for (k, w) in st.as_object().unwrap() {
                    let f = |x: &serde_json::Value| x.as_f64().unwrap();
                    let i = |x: &serde_json::Value| x.as_i64().unwrap().max(0) as u32;
                    let sums = std::array::from_fn(|i| f(&w["s"][i]));
                    let wait = w["later"].as_array().unwrap().iter().map(|l| n::Sold { slot: i(&l[0]), p: f(&l[1]) as f32, f: f(&l[2]) as f32 }).collect();
                    let ev: Vec<_> = w["ring"].as_array().unwrap().iter().map(|r| (i(&r[0]) == 1, i(&r[1]), i(&r[2]), i(&r[3]) == 2, i(&r[4]), i(&r[5]) == 17)).collect();
                    miss += c.put(k.parse()?, s, sums, i(&w["n"]), wait, &ev); n += 1;
                }
                println!("GOLDEN state of {n} wallets put in at the end of slot {s} ({miss} of their open events not found here)");
            }
            for (z, x) in out.iter().enumerate() {
                let ev = x.pv.p * x.pv.v;
                if golden.is_some() && x.slot > G0 + 1 && x.slot <= G1 + 2 {
                    match grows.get(&(sl::id8(&x.mint), x.holder, x.slot)) {
                        None => { gextra += 1; gea += (ev > n::THR) as u32; }
                        Some(b) => {
                            gn += 1;
                            let k = &c.keep_x.as_ref().unwrap()[z];
                            let bad: Vec<_> = (0..n::NF).filter(|f| { let q = f32::from_le_bytes(b[24 + f * 4..28 + f * 4].try_into().unwrap()); q.to_bits() != k[*f].to_bits() && !(q.is_nan() && k[*f].is_nan()) && q != k[*f] }).collect();
                            let q = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
                            geq += bad.is_empty() as u32; gpv += ((q(196) - x.pv.p).abs() < 1e-9 && (q(204) - x.pv.v).abs() < 1e-9) as u32;
                            let y = u4(b, 212) == 1;
                            garmw += y as u32; garm += (y == (ev > n::THR)) as u32;
                            if !bad.is_empty() && gn - geq <= 10 { println!("   GOLDEN row off: slot {} k {} {:?}", x.slot, x.rank, bad.iter().map(|f| (n::input_names()[*f], k[*f], f32::from_le_bytes(b[24 + f * 4..28 + f * 4].try_into().unwrap()))).collect::<Vec<_>>()); }
                        }
                    }
                }
                if let Some(d) = dump.as_mut() { for v in [sl::id8(&x.mint), x.holder] { d.write_all(&v.to_le_bytes())?; } d.write_all(&x.slot.to_le_bytes())?; d.write_all(&(x.rank as u32).to_le_bytes())?; d.write_all(&x.pv.p.to_le_bytes())?; d.write_all(&x.pv.v.to_le_bytes())?; }
                if want.is_empty() { continue; }
                let Some(&j) = ix.get(&(sl::id8(&x.mint), x.holder, x.slot)) else { extra.push((sl::id8(&x.mint), x.holder, x.slot, ev > n::THR)); continue };
                hit += 1;
                let k = &c.keep_x.as_ref().unwrap()[z];
                let (mut eq, mut bad) = (true, false);
                for (f, v) in k.iter().enumerate() {
                    let q = f32::from_le_bytes(want[j][24 + f * 4..28 + f * 4].try_into().unwrap());
                    if q.to_bits() == v.to_bits() || (q.is_nan() && v.is_nan()) || q == *v { continue; }
                    eq = false; nd[f] += 1;
                    let e = if q.is_nan() || v.is_nan() { f64::INFINITY } else { (q as f64 - *v as f64).abs() / (q.abs() as f64).max(1e-9) };
                    worst[f] = worst[f].max(e);
                    if e > 1e-4 { bad = true; }
                }
                same += eq as u64; off += bad as u64;
                if bad && off <= shown { println!("      ROW coin {:016x} holder {:016x} slot {} k {} | here {:?} | study {:?}", sl::id8(&x.mint), x.holder, x.slot, x.rank, &k[31..], (31..n::NF).map(|f| f32::from_le_bytes(want[j][24 + f * 4..28 + f * 4].try_into().unwrap())).collect::<Vec<_>>()); }
                if let Some(m) = &c.model {
                    let q: [f32; n::NF] = std::array::from_fn(|f| f32::from_le_bytes(want[j][24 + f * 4..28 + f * 4].try_into().unwrap()));
                    let y = m.eval(&q);
                    let (y, z) = (y.p * y.v > n::THR, ev > n::THR);
                    armed_want += y as u64; armed_same += (y && z) as u64; armed_other += (y != z) as u64;
                }
            }
        }
        us.sort_by(|a, b| a.total_cmp(b));
        let q = |p: f64| us[((us.len() - 1) as f64 * p) as usize];
        println!("{} rows {} | {:?} | wallets {} | {:.1}s | slot us p50 {:.1} p99 {:.1} p99.9 {:.1} max {:.1} | {} MB", r[0], t.rows.len(), c.n, c.w.len(), t0.elapsed().as_secs_f64(), q(0.5), q(0.99), q(0.999), q(1.0), c.w.bytes() >> 20);
        if golden.is_some() { println!("GOLDEN rows {} found {gn}, all 43 inputs equal {geq}, P and V equal (1e-9) {gpv}, armed the same {garm} (armed in the export {garmw}); more rows here {gextra} (armed {gea})", grows.len()); }
        if !want.is_empty() {
            // rows the study does not have: it stops at his next trade (a live engine learns it 2 slots later), and 2 slots after the coin's last trade
            let tr: rustc_hash::FxHashSet<(u64, u64, u32)> = t.rows.iter().map(|x| (sl::id8(&x.mint), sl::id8(&x.user), x.slot)).collect();
            let e1 = extra.iter().filter(|e| tr.contains(&(e.0, e.1, e.2 - 1))).count();
            let e2 = extra.iter().filter(|e| !tr.contains(&(e.0, e.1, e.2 - 1)) && e.2 > lastm[&e.0] + 2).count();
            println!("   CHECK study rows {} found {hit} (all 43 inputs equal: {same}) | an input off by > 1e-4: {off} | armed in the study {armed_want} also here {armed_same} armed only in one {armed_other} | more rows here {}: his trade one slot before {e1}, coin silent for good {e2}, unexplained {} ; armed of them {}",
                want.len(), extra.len(), extra.len() - e1 - e2, extra.iter().filter(|e| e.3).count());
            let nm = n::input_names();
            for f in 0..n::NF { if nd[f] > 0 { println!("      {:8} differs in {} rows, worst {:.2e}", nm[f], nd[f], worst[f]); } }
        }
        last = t.s1;
        if to.as_ref().is_some_and(|x| *x == r[0]) { break; }
    }
    if let Some(p) = arg(a, "--out") { c.new_tape(); let t0 = Instant::now(); let (n_, b) = c.save(&p, last, 0, serde_json::json!({"tape": to}))?; println!("written {p}: {n_} wallets, {b} bytes, {:.0} ms", t0.elapsed().as_secs_f64() * 1e3); }
    Ok(())
}

/// one row of the study's UM_ table (113 bytes)
#[derive(Clone, Copy)]
struct Um { mint: u64, s: u32, rank: u8, holder: u64 }
fn um(p: &str) -> anyhow::Result<Vec<Um>> {
    let b = std::fs::read(p)?;
    let sz = 8 + 4 + 4 + 4 + 8 + 5 * 4 + 36;
    anyhow::ensure!(b.len() % sz == 0, "{p}: {} bytes", b.len());
    Ok(b.chunks_exact(sz).map(|r| Um { mint: u64::from_le_bytes(r[..8].try_into().unwrap()), s: u32::from_le_bytes(r[8..12].try_into().unwrap()), rank: r[18], holder: u64::from_le_bytes(r[20..28].try_into().unwrap()) }).collect())
}
/// the columns of the 156 the model without rivals uses, in order (names in unames.txt)
fn cols(dir: &str) -> anyhow::Result<(Vec<usize>, usize)> {
    let un: Vec<String> = std::fs::read_to_string(format!("{dir}/unames.txt"))?.split_whitespace().map(String::from).collect();
    let c = sl::input_names().iter().map(|n| un.iter().position(|u| u == n).ok_or_else(|| anyhow::anyhow!("no input {n}"))).collect::<Result<Vec<_>, _>>()?;
    Ok((c, un.len()))
}
#[derive(Default)]
struct Chk { rows: u64, equal: u64, missing: u64, holder_bad: u64, bad_rows: u64, bad: Vec<u64>, worst: Vec<f64>, sc_worst: f64, sc_bad: u64, ex: Vec<String> }

fn pct(v: &mut [f32]) -> String { if v.is_empty() { return "-".into(); } v.sort_by(|a, b| a.partial_cmp(b).unwrap()); let q = |p: f64| v[((v.len() - 1) as f64 * p) as usize]; format!("p50 {:.1} p90 {:.1} p99 {:.1} p99.9 {:.1} max {:.1}", q(0.5), q(0.9), q(0.99), q(0.999), v[v.len() - 1]) }

fn run(a: &[String]) -> anyhow::Result<()> {
    let rl = seller_tape::runs(&a[0])?;
    let (from, to) = (arg(a, "--from").unwrap_or_default(), arg(a, "--to").unwrap_or("~".into()));
    let live = a.iter().any(|x| x == "--live");
    let model = match arg(a, "--model") { Some(p) => Some(Model::load(&p, None, &sl::input_names()).map_err(anyhow::Error::msg)?), None => None };
    let (w, from_slot, mut tapes) = match arg(a, "--in") {
        Some(p) => { let t0 = Instant::now(); let (w, h) = seller_pre::load(&p, 1 << 20).map_err(anyhow::Error::msg)?; println!("state {p}: {} wallets, slot {}, read in {:.0} ms, {:.0} MB in memory", h.n, h.slot, t0.elapsed().as_secs_f64() * 1e3, w.bytes() as f64 / 1e6); (w, h.slot, h.j["tapes"].as_array().cloned().unwrap_or_default()) }
        None => (sl::Wallets::new(1 << 20), 0, Vec::new()),
    };
    let own: Vec<_> = OWN.iter().map(|s| arbx::tx::pk(s)).collect();
    let mut c = Core::new(model, w, &own, live);
    let chk = match arg(a, "--check") { Some(d) => { let (k, n) = cols(&d)?; Some((d, k, n)) } None => None };
    let mut last = 0u32;
    for r in rl.iter().filter(|r| r.run >= from && r.run <= to) {
        let t = seller_tape::load(r, !live)?;
        anyhow::ensure!(t.s0 > from_slot, "{}: starts before the state's slot", r.run);
        c.new_tape();
        c.last_slot = t.s1;
        let by: FxHashMap<u64, usize> = t.keys.iter().enumerate().map(|(i, k)| (u64::from_le_bytes(k[..8].try_into().unwrap()), i)).collect();
        if !live { for l in &t.launches { if let Some(&i) = by.get(&l.0) { let mut u = [0u8; 32]; u[..8].copy_from_slice(&l.1.to_le_bytes()); c.create(&t.keys[i], l.2, &u, l.3); } } }
        let mut la = t.launches.clone(); la.sort_by_key(|l| l.2); let mut li = 0usize;
        // the study's rows of this tape: (mint, slot, rank) -> its row number
        let want: Option<(FxHashMap<(u64, u32, u8), usize>, Vec<Um>, Vec<u8>)> = match &chk {
            Some((d, _, _)) if std::path::Path::new(&format!("{d}/UM_{}.bin", r.run)).exists() => { let m = um(&format!("{d}/UM_{}.bin", r.run))?; let x = std::fs::read(format!("{d}/UX_{}.f32", r.run))?; Some((m.iter().enumerate().map(|(i, u)| ((u.mint, u.s, u.rank), i)).collect(), m, x)) }
            _ => None,
        };
        c.keep_x = want.as_ref().map(|_| Vec::new());
        let mut ck = Chk { bad: vec![0; NF], worst: vec![0.0; NF], ..Default::default() };
        let mut seen = 0u64;
        // --paper LIST DIR: the study's picks of this tape (mint, holder: 8 bytes; slot u32, pad u32) valued by src/seller_paper.rs, study rule and chain rule
        let mut asks: FxHashMap<u32, Vec<(usize, u64, u64, arbx::seller_paper::Ask, arbx::tx::Pk)>> = FxHashMap::default();
        let mut want_p: FxHashMap<u32, Vec<(usize, u64, u64)>> = FxHashMap::default();
        let mut pres: Vec<[f64; 16]> = Vec::new();
        if let Some(d) = arg(a, "--paper") { if let Ok(b) = std::fs::read(format!("{d}/L_{}.bin", r.run)) { for (i, x) in b.chunks_exact(24).enumerate() { let u = |o: usize| u64::from_le_bytes(x[o..o + 8].try_into().unwrap()); want_p.entry(u(16) as u32).or_default().push((i, u(0), u(8))); pres.push([f64::NAN; 16]); } } }
        let mut dump = match arg(a, "--dump") { Some(d) => Some(std::io::BufWriter::new(std::fs::File::create(format!("{d}/P_{}.bin", r.run))?)), None => None };
        let (mut us, mut out): (Vec<f32>, Vec<Named>) = (Vec::new(), Vec::new());
        let (n0, t0) = (c.n.clone(), Instant::now());
        let (mut z, mut over) = (0usize, 0u64);
        for s in t.s0..=t.s1 {
            if live { while li < la.len() && la[li].2 <= s { let l = la[li]; li += 1; if let Some(&i) = by.get(&l.0) { let mut u = [0u8; 32]; u[..8].copy_from_slice(&l.1.to_le_bytes()); c.create(&t.keys[i], l.2, &u, l.3); } } }
            let t1 = Instant::now();
            while z < t.rows.len() && t.rows[z].slot == s { c.trade(&t.rows[z]); z += 1; }
            out.clear();
            if let Some(k) = c.keep_x.as_mut() { k.clear(); }
            c.close(s, &mut out);
            if !pres.is_empty() {
                for (i, m, h) in want_p.remove(&(s + 2)).unwrap_or_default() {
                    let mk = t.keys[by[&m]];
                    let Some(g) = c.wallet(h) else { continue };
                    let Some((bag, v)) = c.bag(&mk, g) else { continue };
                    asks.entry(s + 28).or_default().push((i, m, h, arbx::seller_paper::Ask { s: s + 2, g, bag, b_max: bag * 0.5, v_ref: v, drop: 0.08, size: 0.49e9, place: 40, cost: 0.0021, fresh_only: true, ends: false }, mk));
                }
                for (i, _, _, mut q, mk) in asks.remove(&s).unwrap_or_default() {
                    for k in 0..2 {
                        q.fresh_only = k == 0;
                        let Some(p) = c.paper(&mk, &q) else { continue };
                        pres[i][k * 8..k * 8 + 8].copy_from_slice(&[p.f, p.pnl, p.cautious, p.at.map_or(0.0, |f| f.pnl), p.at.is_some() as u8 as f64, p.trig.map_or(-1.0, |t| t.0 as f64), p.early as u8 as f64, p.sold]);
                    }
                }
            }
            us.push(t1.elapsed().as_secs_f32() * 1e6);
            for o in &out { if o.ev() > 1.89e-4 { over += 1; } }
            if let Some(d) = dump.as_mut() {
                // the best holder of each coin-slot with a score over one try fee, as the study's test files keep them
                let mut i = 0;
                while i < out.len() {
                    let mut j = i; let mut b = i;
                    while j < out.len() && out[j].mint == out[i].mint { if out[j].ev() > out[b].ev() { b = j; } j += 1; }
                    let o = &out[b];
                    if o.ev() > 63e-6 {
                        let mut r = Vec::with_capacity(40);
                        r.extend_from_slice(&o.mint[..8]); r.extend_from_slice(&o.holder.to_le_bytes()); r.extend_from_slice(&o.slot.to_le_bytes()); r.extend_from_slice(&(o.rank as u32).to_le_bytes());
                        for v in [o.ev(), o.pv.p as f32, o.pv.v as f32, o.broken as u8 as f32] { r.extend_from_slice(&v.to_le_bytes()); }
                        d.write_all(&r)?;
                    }
                    i = j;
                }
            }
            if let (Some((m, u, x)), Some((_, kc, un)), Some(k)) = (want.as_ref(), chk.as_ref(), c.keep_x.as_ref()) {
                for (o, y) in out.iter().zip(k) {
                    let mk = u64::from_le_bytes(o.mint[..8].try_into().unwrap());
                    let Some(&i) = m.get(&(mk, o.slot, o.rank)) else { continue };
                    seen += 1; ck.rows += 1;
                    if u[i].holder != o.holder { ck.holder_bad += 1; continue; }
                    let row: Vec<f32> = kc.iter().map(|&j| { let q = (i * un + j) * 4; f32::from_le_bytes(x[q..q + 4].try_into().unwrap()) }).collect();
                    let mut any = false;
                    if row.iter().zip(y).all(|(a, b)| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())) { ck.equal += 1; }
                    for j in 0..NF {
                        let (a, b) = (row[j], y[j]);
                        if a.is_nan() != b.is_nan() { ck.bad[j] += 1; ck.worst[j] = f64::INFINITY; any = true; if ck.ex.len() < 12 { ck.ex.push(format!("{} slot {} rank {} {}: study {a} ours {b}", hexs(&o.mint), o.slot, o.rank, sl::input_names()[j])); } continue; }
                        if a.is_nan() { continue; }
                        let d = (a as f64 - b as f64).abs() / (a.abs() as f64).max(1e-6);
                        if d > ck.worst[j] && (a - b).abs() > 1e-7 { ck.worst[j] = d; }
                        if d > 1e-4 && (a - b).abs() > 1e-7 { ck.bad[j] += 1; any = true; if ck.ex.len() < 12 { ck.ex.push(format!("{} slot {} rank {} {}: study {a} ours {b}", hexs(&o.mint), o.slot, o.rank, sl::input_names()[j])); } }
                    }
                    if any { ck.bad_rows += 1; }
                    if let Some(md) = c.model.as_ref() {
                        let e = md.eval(row.as_slice().try_into().unwrap());
                        let d = (e.p * e.v - o.pv.p * o.pv.v).abs();
                        if d > ck.sc_worst { ck.sc_worst = d; }
                        if d > 1e-5 { ck.sc_bad += 1; }
                    }
                }
            }
        }
        if !pres.is_empty() { std::fs::write(format!("{}/R_{}.bin", arg(a, "--paper").unwrap(), r.run), pres.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?; }
        let el = t0.elapsed().as_secs_f64();
        last = t.s1;
        tapes.push(r.run.clone().into());
        println!("{} rows {} coins {} coin-slots {} scored {} over {} wallets {} holder sales {} | bad coins {} late-bad rows {} | {:.1}s {:.0} MB | slot us {}", r.run, t.rows.len(), c.n.coins - n0.coins, c.n.coin_slots - n0.coin_slots, c.n.scored - n0.scored, over, c.w.len(),
            c.n.holder_sales - n0.holder_sales, t.bad_coins, t.late_bad, el, c.w.bytes() as f64 / 1e6, pct(&mut us));
        let d = |f: fn(&sl::Cnt) -> u64| f(&c.n) - f(&n0);
        println!("   unborn {} mayhem {} nonstd {} stale {} breaks {} gaps {}", d(|n| n.unborn), d(|n| n.mayhem), d(|n| n.nonstd), d(|n| n.stale), d(|n| n.breaks), d(|n| n.gaps));
        if let Some((_, u, _)) = want.as_ref() {
            ck.missing = u.len() as u64 - seen;
            println!("   CHECK rows in the study {} found {} (all 143 inputs bit-equal: {}) missing {} other holder {} | rows with an input off by > 1e-4: {} | score: worst {:e}, over 1e-5: {}", u.len(), ck.rows, ck.equal, ck.missing, ck.holder_bad, ck.bad_rows, ck.sc_worst, ck.sc_bad);
            let names = sl::input_names();
            for j in 0..NF { if ck.bad[j] > 0 { println!("      {}: {} rows off, worst {:e}", names[j], ck.bad[j], ck.worst[j]); } }
            println!("      largest relative difference of any input: {:e}", ck.worst.iter().cloned().fold(0.0, f64::max));
            for e in &ck.ex { println!("      {e}"); }
        }
    }
    if let Some(o) = arg(a, "--out") {
        let t0 = Instant::now();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
        let (n, b) = seller_pre::save(&o, &c.w, last, now, serde_json::json!({"tapes": tapes, "by": "sl1_replay"}))?;
        println!("written {o}: {n} wallets with a record of {} known, {b} bytes, {:.0} ms", c.w.len(), t0.elapsed().as_secs_f64() * 1e3);
    }
    Ok(())
}
fn hexs(p: &arbx::tx::Pk) -> String { bs58::encode(p).into_string() }
/// the study's list of our wallets
use arbx::seller_tape::OWN;
