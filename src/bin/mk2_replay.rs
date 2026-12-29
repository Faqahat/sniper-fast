// dip115 MARKHOR 2 (mk2): the offline tool: the engine's own core (src/markhor.rs) over one tape of the study. Reads files, sends nothing, no RPC.
//   run RUNS.txt --run RUN --in PREFIX --model M.mk2m --leads LEADS.bin --ntx NTX.bin --la LA.bin --refuse REF.bin [--tries A_DIR | GT.npy] [--live] [--each-row] [--cut SLOT] [--rows OUT.bin] [--picks OUT.csv] [--draws 20] [--time]
//      PREFIX.sl1s / .sl2s: the wallets' records at the tape's start. LEADS, NTX: u32 slot, u32 kind of leader / number of txs. LA: u64 coin, u64 launcher. REF: u64 coins the launch gate refuses.
//      --one: nothing is tried while anything is held (the engine's one-position rule; two coins still fit in one slot).
//      --live: the live rules (a coin must be seen born; it is dropped at its first trade off the curve, not as a whole). --each-row: a wallet its tries table holds twice counts twice, as in the study.
//      --cut SLOT: the tape ends with that slot (its trades, tries and launches behind it are taken out before anything is read from them).
//      --rows: 432 bytes for every holder the gate let through (tools/mk2_par.py reads them). --picks: every pick with its price over the 240 landing patterns.
use arbx::markhor::{Desk, Model, Places, KNOWN, SETS};
use arbx::seller::two::{self, Two, NF2};
use arbx::seller::{self as sl, Core, Named};
use arbx::{seller_pre, seller_tape};
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::Write;
use std::time::Instant;

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn u4(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u8_(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn e(s: String) -> anyhow::Error { anyhow::Error::msg(s) }
fn tries(p: &str) -> anyhow::Result<Vec<(u32, u32, u64, u64)>> {
    let g = std::fs::read(p)?;
    if !p.ends_with(".npy") { return Ok(g.chunks_exact(24).map(|b| (u4(b, 0), u4(b, 4), u8_(b, 8), u8_(b, 16))).collect()); }
    let o = 10 + u16::from_le_bytes([g[8], g[9]]) as usize; let z = if String::from_utf8_lossy(&g[..o]).contains("'prog'") { 40 } else { 24 };
    Ok(g[o..].chunks_exact(z).map(|b| (u4(b, 0), u16::from_le_bytes([b[4], b[5]]) as u32, u8_(b, 8), u8_(b, 16))).collect())
}
fn pct(us: &mut [f32]) -> String { us.sort_by(|a, b| a.total_cmp(b)); let q = |p: f64| us[((us.len() - 1) as f64 * p) as usize]; format!("mean {:.0} p50 {:.0} p99 {:.0} p99.9 {:.0} max {:.0}", us.iter().map(|x| *x as f64).sum::<f64>() / us.len() as f64, q(0.5), q(0.99), q(0.999), q(1.0)) }
fn rss() -> u64 { std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines().find(|l| l.starts_with("VmRSS")).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) >> 10 }
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect(); anyhow::ensure!(a.first().map(|s| s.as_str()) == Some("run") && a.len() > 2, "run RUNS.txt .. (see the head of src/bin/mk2_replay.rs)"); let a = &a[1..];
    let need = |k: &str| arg(a, k).ok_or(e(format!("{k} is missing"))); let has = |k: &str| a.iter().any(|x| x == k);
    let run = need("--run")?; let gts: FxHashMap<String, String> = std::fs::read_to_string(&a[0])?.lines().map(|l| { let p: Vec<&str> = l.split_whitespace().collect(); (p[0].to_string(), p[2].to_string()) }).collect();
    let rl = seller_tape::runs(&a[0])?; let r = rl.iter().find(|r| r.run == run).ok_or(e(format!("no {run}")))?; let live = has("--live");
    let m = Model::from_bytes(&std::fs::read(need("--model")?)?, None).map_err(e)?; let pl = Places::embedded(); println!("model {} {}.. {} trees {} KB, taught up to slot {}; places {}..", m.name, &m.sha256[..12], m.trees(), m.bytes() >> 10, m.slot, &pl.sha256[..12]);
    let p = need("--in")?; let r0 = rss(); let (w, h) = seller_pre::load(&format!("{p}.sl1s"), 1 << 18).map_err(e)?; let (tr, s2, _) = two::pre::load(&format!("{p}.sl2s"), 1 << 18).map_err(e)?;
    println!("records {p}: slot {} / {s2}, {} traders ({} MB), {} triers ({} MB), memory {} MB", h.slot, w.len(), w.bytes() >> 20, tr.len(), tr.bytes() >> 20, rss() - r0);
    let own: Vec<_> = seller_tape::OWN.iter().map(|s| arbx::tx::pk(s)).collect(); let mut c = Core::new(None, w, &own, live); let mut t2 = Two::new(tr, &own); t2.each_row = has("--each-row"); c.keep_x = Some(Vec::new());
    let pairs = |k: &str| -> anyhow::Result<FxHashMap<u32, u32>> { Ok(std::fs::read(need(k)?)?.chunks_exact(8).map(|b| (u4(b, 0), u4(b, 4))).collect()) }; let (leads, ntx) = (pairs("--leads")?, pairs("--ntx")?);
    let la: FxHashMap<u64, u64> = std::fs::read(need("--la")?)?.chunks_exact(16).map(|b| (u8_(b, 0), u8_(b, 8))).collect(); let no: FxHashSet<u64> = std::fs::read(need("--refuse")?)?.chunks_exact(8).map(|b| u8_(b, 0)).collect();
    let mut t = seller_tape::load(r, !live)?; let mut g = match arg(a, "--tries") { Some(d) if !d.ends_with(".npy") => tries(&format!("{d}/A_{run}.bin"))?, Some(f) => tries(&f)?, None => tries(&gts[&run])? }; let mut lau = t.launches.clone();
    if let Some(x) = arg(a, "--cut") { let x: u32 = x.parse()?; t.rows.retain(|r| r.slot <= x); g.retain(|r| r.0 <= x); lau.retain(|l| l.2 <= x); t.s1 = x; }
    c.last_slot = t.s1; lau.sort_by_key(|l| l.2); let by: FxHashMap<u64, usize> = t.keys.iter().enumerate().map(|(i, k)| (sl::id8(k), i)).collect();
    let born = |c: &mut Core, l: &seller_tape::Launch| if let Some(&i) = by.get(&l.0) { let mut u = [0u8; 32]; u[..8].copy_from_slice(&l.1.to_le_bytes()); c.create(&t.keys[i], l.2, &u, l.3); };
    if !live { for l in &t.launches { born(&mut c, l); } }
    let mut rows = arg(a, "--rows").map(|p| std::fs::File::create(p).map(std::io::BufWriter::new)).transpose()?; let mut csv = arg(a, "--picks").map(|p| std::fs::File::create(p).map(std::io::BufWriter::new)).transpose()?;
    if let Some(f) = csv.as_mut() { writeln!(f, "slot,m8,g8,la,lead,lim,size,e,u,p,f1,f,plain,cautious,f_left,plain_left,cautious_left,lost,drawn")?; }
    let mut d = Desk::new(arg(a, "--draws").map_or(Ok(20), |x| x.parse())?); d.b.one = has("--one"); let (mut z, mut gi, mut li) = (0, g.partition_point(|x| x.0 < t.s0), 0); let mut named: Vec<Named> = Vec::new(); let mut out = Vec::new(); let (mut us, mut uf, mut up): (Vec<f32>, Vec<f32>, Vec<f32>) = Default::default(); let t0 = Instant::now();
    for s in t.s0..=t.s1 {
        let t1 = Instant::now();
        if live { while li < lau.len() && lau[li].2 <= s { let l = lau[li]; li += 1; born(&mut c, &l); } }
        while z < t.rows.len() && t.rows[z].slot == s { c.trade(&t.rows[z]); z += 1; }
        named.clear(); if let Some(k) = c.keep_x.as_mut() { k.clear(); } c.close(s, &mut named);
        while gi < g.len() && g[gi].0 <= s { t2.tries_n(g[gi].0, g[gi].2, g[gi].3, g[gi].1); gi += 1; } t2.close(s, &c); uf.push(t1.elapsed().as_secs_f32() * 1e6);
        let t1 = Instant::now(); let lead = leads.get(&(s + 2)).copied().unwrap_or(3) as u8; let mut buf: Vec<u8> = Vec::new();
        let v = if s + 2 > t.s0 + 5 { d.picks(&m, &c, &t2, &named, c.keep_x.as_ref().unwrap(), lead, false, &|m| la.get(&m).copied().unwrap_or(m), &mut |n, b, y, f, ch| if rows.is_some() {
            let q = m.step2(y, f); let mk = sl::id8(&n.mint); for x in [n.slot, n.rank as u32] { buf.extend(x.to_le_bytes()); } for x in [mk, n.holder] { buf.extend(x.to_le_bytes()); } for x in [lead as u32, no.contains(&mk) as u32] { buf.extend(x.to_le_bytes()); }
            for x in [y.gate.0, y.gate.1].iter().chain(&y.p).chain(&y.v).chain(&y.sd).chain(&[f.xd, f.age]) { buf.extend(x.to_le_bytes()); } buf.extend(f.v0.to_le_bytes());
            for l in &q { for z in arbx::markhor::BUY { for x in l[z] { buf.extend(x.to_le_bytes()); } } } for x in ch.map_or([-1, -1], |c| [c.lim as i32, c.size as i32]) { buf.extend(x.to_le_bytes()); } buf.extend(ch.map_or(-1.0, |c| c.e).to_le_bytes()); buf.extend(&b[..NF2]); buf.extend([0u8; 4]);
        }) } else { Vec::new() };
        us.push(t1.elapsed().as_secs_f32() * 1e6); if let Some(f) = rows.as_mut() { f.write_all(&buf)?; }
        let t1 = Instant::now(); d.put(v); let buys = d.done(s, &c, pl, &mut |s| ntx.get(&s).copied().unwrap_or(0), &|p| no.contains(&p.m8).then_some("refused"), &mut out); up.push(t1.elapsed().as_secs_f32() * 1e6);
        if let Some(f) = csv.as_mut() { for (i, w) in out.iter().enumerate() { let (p, x, y) = (&w.pick, w.p.mean_or(0), w.p.mean_or(1)); writeln!(f, "{},{},{},{},{},{},{},{:e},{:e},{:e},{:e},{},{:e},{:e},{},{:e},{:e},{},{}", p.s, p.m8, p.g8, p.la, p.lead, p.c.lim, p.c.size, p.c.e, p.c.u, p.c.p, w.p.f1, x[0], x[1], x[2], y[0], y[1], y[2], w.lost.unwrap_or(""), buys[0].iter().filter(|b| b.at == i).count())?; } }
    }
    println!("{run}{}: {} slots in {:.0} s, memory {} MB | {:?} | still waiting {}", if live { " LIVE rules" } else { "" }, us.len(), t0.elapsed().as_secs_f64(), rss(), d.n, d.waiting());
    println!("microseconds a slot: the counters {} | the models {} | prices and books {}", pct(&mut uf), pct(&mut us), pct(&mut up));
    for (set, n) in SETS.iter().enumerate() { for (k, x) in KNOWN.iter().enumerate() { let q = d.b.money_at(set, k); println!("MODELLED {n:4} known {x:.2}: tried {:.0} buys {:.1} won {:.0}% {:.1} SOL bought, fees {:.3} | normal {:+.3} cautious {:+.3} | without the 5 best coins {:+.3} / {:+.3} | cautious of the draws {:+.2} .. {:+.2}", q.tried, q.fills, q.won / q.fills.max(1.0) * 100.0, q.sol, q.fees, q.plain, q.cautious, q.n5, q.c5, q.low, q.high); } }
    Ok(())
}
