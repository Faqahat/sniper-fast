// dip100 SELLER (sl1): the offline tool. The engine's own core (src/seller.rs) over the study's tapes. Reads files, sends nothing, no RPC.
//   model MODEL.sl1m ROWS.bin                     the walker against scikit-learn's own answers
//   run RUNS.txt [--from RUN] [--to RUN] [--in STATE] [--out STATE] [--model M] [--check DIR (UM_ / UX_ tables)] [--live] [--dump DIR]
//        the tapes in order; --out: the wallets' records after the last one; --check: inputs and scores of every row of the study's tables against
//        ours; --live: a coin that leaves the standard curve is dropped only from that trade on, and only the create's mark counts;
//        --dump: the best holder of every coin-slot with a score over 63,000 lamports
use arbx::seller::{self as sl, Core, Named};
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
        _ => anyhow::bail!("model MODEL ROWS | run RUNS ..."),
    }
}
fn model(m: &str, r: &str) -> anyhow::Result<()> {
    let m = Model::load(m, Some(SHA256)).map_err(anyhow::Error::msg)?;
    let b = std::fs::read(r)?;
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let (n, k) = (u(4), u(8));
    anyhow::ensure!(&b[..4] == b"SL1R" && k == NF, "rows file");
    let x: Vec<f32> = b[12..12 + n * k * 4].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    let y: Vec<f64> = b[12 + n * k * 4..].chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
    let (mut mp, mut mv, mut exact, mut ms) = (0f64, 0f64, 0usize, 0f64);
    let t0 = Instant::now();
    let pv: Vec<_> = x.chunks_exact(NF).map(|r| m.eval(r.try_into().unwrap())).collect();
    let el = t0.elapsed();
    for (i, p) in pv.iter().enumerate() {
        let (a, c) = (y[i * 2], y[i * 2 + 1]);
        mp = mp.max((p.p - a).abs()); mv = mv.max((p.v - c).abs()); ms = ms.max((p.p * p.v - a * c).abs()); if p.p == a && p.v == c { exact += 1; }
    }
    println!("walker: {n} rows, bit-equal {exact}, largest difference p {mp:e} v {mv:e} score {ms:e}; {:.2} us a row ({} trees)", el.as_secs_f64() * 1e6 / n as f64, m.trees());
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
    let model = match arg(a, "--model") { Some(p) => Some(Model::load(&p, None).map_err(anyhow::Error::msg)?), None => None };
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
const OWN: [&str; 4] = ["G27GWaRgSQ8z2VbHDyPxCNaoM4zdXCnJGEC9vV9vc1Pn", "8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA", "EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x", "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR"];
