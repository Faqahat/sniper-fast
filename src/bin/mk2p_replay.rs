// dip115 MARKHOR 2 (mk2), pools part: the offline tool: the engine's own core (src/markhor_pools.rs, markhor_poolbook.rs) over one tape as the study packs it. Reads files, sends nothing, no RPC.
//   run IN_PREFIX --records R.pls --model M.mk2p [--study-order] [--cut SLOT] [--rows OUT.bin] [--picks OUT.csv] [--save OUT.pls] [--draws 20]
//      IN_PREFIX.{pt,pl,cv,uk,nm,lt,tb}: tools/mk2p_in.py writes them (the study's own packing: goal15 mk.py `pack`). --cut SLOT: nothing behind that slot is read (trades, tries, pools, slot sizes).
//      --skip N: the first N pools of the tape are left out (an engine that starts with the tape does not know their coins).
//      --rows: 24 + 201 + 12 bytes for every holder the gate lets through (tools/mk2p_par.py). --save: the wallets' records behind the tape, as the study keeps them.
use arbx::buyers;
use arbx::markhor::{Places, KNOWN};
use arbx::markhor_poolbook::{picks, Desk, Model, LINES};
use arbx::markhor_pools::{Core, Cv, Ev, Open, Pats, Recs, Slots, NO_PLACE, REC_BYTES};
use std::io::Write;
use std::time::Instant;

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn e(s: String) -> anyhow::Error { anyhow::Error::msg(s) }
fn u2(b: &[u8], o: usize) -> u16 { u16::from_le_bytes(b[o..o + 2].try_into().unwrap()) }
fn u4(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u8_(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn f4(b: &[u8], o: usize) -> f32 { f32::from_bits(u4(b, o)) }
fn f8(b: &[u8], o: usize) -> f64 { f64::from_bits(u8_(b, o)) }
fn mem(k: &str) -> u64 { std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) >> 10 }
fn pct(us: &mut [f32]) -> String { us.sort_by(|a, b| a.total_cmp(b)); let q = |p: f64| us[((us.len() - 1) as f64 * p) as usize]; format!("mean {:.0} p50 {:.0} p99 {:.0} p99.9 {:.0} max {:.0}", us.iter().map(|x| *x as f64).sum::<f64>() / us.len() as f64, q(0.5), q(0.99), q(0.999), q(1.0)) }
struct Sl { s0: u32, nm: Vec<u32>, lt: Vec<u8> }
impl Slots for Sl { fn txs(&self, s: u32) -> u32 { s.checked_sub(self.s0).and_then(|i| self.nm.get(i as usize)).copied().unwrap_or(1300) } fn lead(&self, s: u32) -> u8 { s.checked_sub(self.s0).and_then(|i| self.lt.get(i as usize)).copied().unwrap_or(3) } }
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect(); anyhow::ensure!(a.first().map(|s| s.as_str()) == Some("run") && a.len() > 2, "run IN_PREFIX .. (see the head of src/bin/mk2p_replay.rs)"); let p = &a[1]; let need = |k: &str| arg(&a, k).ok_or(e(format!("{k} is missing"))); let rd = |x: &str| std::fs::read(format!("{p}.{x}"));
    let m = Model::from_bytes(&std::fs::read(need("--model")?)?, None).map_err(e)?; let r0 = mem("VmRSS"); let rb = std::fs::read(need("--records")?)?; let (h, b, sha) = buyers::head(&rb, b"MK2W\x01\0\0\0", None).map_err(e)?;
    let n = h["wallets"].as_u64().unwrap_or(0) as usize; anyhow::ensure!(b.len() == n * (8 + REC_BYTES), "records: {n} wallets, {} bytes", b.len()); let mut w = Recs::new(n + (n >> 2)); for i in 0..n { w.put(u8_(b, 8 * i), &b[8 * n + REC_BYTES * i..][..REC_BYTES]); } let hs = h["slot"].as_u64().unwrap_or(0); drop(rb);
    // --asleep: the start file's wallets stay in a nameless file in that folder until they are met (as in the engine)
    if let Some(d) = arg(&a, "--asleep") { let f = std::fs::File::open(need("--records")?)?; let l = f.metadata()?.len(); let mut k = vec![0u8; 8 * n]; use std::os::unix::fs::FileExt; f.read_exact_at(&mut k, l - (n * (8 + REC_BYTES)) as u64)?; let k: Vec<u64> = k.chunks_exact(8).map(|x| u8_(x, 0).max(1)).collect(); w = Recs::asleep(arbx::markhor_sleep::Sleep::make(std::path::Path::new(&d), &k, &f, l - (n * REC_BYTES) as u64, &mut |_| true)?); }
    println!("model {} {}.. {} trees, taught up to slot {} | records {}.. {n} wallets up to slot {hs}, {} MB (process {} MB) | places {}..", m.name, &m.sha256[..12], m.trees(), m.slot, &sha[..12], w.bytes() >> 20, mem("VmRSS") - r0, &Pats::embedded().sha256[..12]);
    let nm = rd("nm")?; let cut: u32 = arg(&a, "--cut").map_or(Ok(u32::MAX), |x| x.parse())?; let s0 = u4(&nm, 0); let mut sl = Sl { s0, nm: nm[4..].chunks_exact(4).map(|x| u4(x, 0)).collect(), lt: rd("lt")? }; if cut != u32::MAX { sl.nm.truncate((cut - s0 + 1) as usize); }
    let uk: Vec<u64> = rd("uk")?.chunks_exact(8).map(|x| u8_(x, 0)).collect(); let skip: usize = arg(&a, "--skip").map_or(Ok(0), |x| x.parse())?; let pl = rd("pl")?[36 * skip..].to_vec(); let np = pl.len() / 36; let mut cv: Vec<Vec<Cv>> = vec![Vec::new(); np];
    for x in rd("cv")?.chunks_exact(29).filter(|x| u4(x, 0) as usize >= skip) { cv[u4(x, 0) as usize - skip].push(Cv { s: u4(x, 4), i: 0, buy: x[12] & 1 != 0, own: x[12] & 2 != 0, u: uk[u4(x, 8) as usize], sol: f8(x, 13), tok: f8(x, 21) }); }
    let mut pt: Vec<(u32, u64, Ev)> = rd("pt")?.chunks_exact(46).filter(|x| u2(x, 6) as usize >= skip).map(|x| ((u2(x, 6) as usize - skip) as u32, uk[u4(x, 8) as usize], Ev { s: u4(x, 0), i: u2(x, 4) as u32, j: x[13], buy: x[12] & 1 != 0, own: x[12] & 2 != 0, g: 0, lp: f4(x, 14), b: f4(x, 18), q: f4(x, 22), ub: f4(x, 26), y0: f8(x, 30), yy0: f8(x, 38) })).collect(); 
    pt.sort_by_key(|x| x.2.s); let tb: Vec<(u32, u32, u64)> = rd("tb")?.chunks_exact(16).filter(|x| u4(x, 4) as usize >= skip).map(|x| (u4(x, 0), u4(x, 4) - skip as u32, u8_(x, 8))).collect(); let r1 = mem("VmRSS");
    let seen: u32 = arg(&a, "--seen-from").map_or(Ok(0), |x| x.parse())?; let mut c = Core::new(w); let mut d = Desk::new(arg(&a, "--draws").map_or(Ok(20), |x| x.parse())?); let plc = Places::embedded(); let end = (s0 + sl.nm.len() as u32).min(cut.saturating_add(1)); let (mut pi, mut ti, mut oi) = (0, 0, 0); let (mut rows, mut out) = (Vec::new(), Vec::new());
    let mut fr = arg(&a, "--rows").map(|p| std::fs::File::create(p).map(std::io::BufWriter::new)).transpose()?; let mut fc = arg(&a, "--picks").map(|p| std::fs::File::create(p).map(std::io::BufWriter::new)).transpose()?;
    if let Some(f) = fc.as_mut() { writeln!(f, "slot,p,m8,h1,h2,bal1,bal2,e,value,age,lead,px,f1,{},sale_slot,sale_i,who,open,next_try,tries,u5,u20,u60,lost,bought", LINES.iter().map(|l| format!("{0}_f,{0}_n,{0}_c", l.name)).collect::<Vec<_>>().join(","))?; }
    let (mut u1, mut u2_, mut u3): (Vec<f32>, Vec<f32>, Vec<f32>) = Default::default(); let mut kept = 0usize; let mut wide = 0; let t0 = Instant::now();
    for t in s0..end {
        let t1 = Instant::now();
        while oi < np && u4(&pl, 36 * oi) <= t { let x = &pl[36 * oi..]; let mut v = std::mem::take(&mut cv[oi]); let (mut whole, mut launch) = (true, u4(x, 24));
            // --seen-from S: as an engine that started at slot S knows a coin that is older: only its curve trades from S on, not whole
            if launch < seen || v.iter().any(|c| c.s < seen) { whole = false; v.retain(|c| c.s >= seen); launch = v.iter().map(|c| c.s).min().unwrap_or(u4(x, 0)); }
            let q = c.open(Open { s: u4(x, 0), m8: u8_(x, 8), cre: u8_(x, 16), launch, curve: v, whole }); assert_eq!(q as usize, oi); oi += 1; }
        while pi < pt.len() && pt[pi].2.s == t { let x = &pt[pi]; c.trade(x.0, x.1, x.2); pi += 1; } while ti < tb.len() && tb[ti].0 <= t { if tb[ti].0 == t { c.try_(tb[ti].1, tb[ti].2, NO_PLACE, t); } ti += 1; }
        c.close(t, &sl, &mut |x| m.keeps(x), &mut rows); u1.push(t1.elapsed().as_secs_f32() * 1e6); let t1 = Instant::now(); let mut buf: Vec<u8> = Vec::new();
        let v = picks(&m, &c, &rows, &c.x, sl.lead(t + 2), false, &mut |r, b, y| if fr.is_some() { buf.extend(r.p.to_le_bytes()); buf.extend(r.s.to_le_bytes()); buf.extend(r.h.to_le_bytes()); buf.extend((r.rk as u32).to_le_bytes()); buf.extend(r.sh.to_le_bytes()); buf.extend(b); for x in [y.p, y.v, y.f] { buf.extend(x.to_le_bytes()); } });
        if let Some(f) = fr.as_mut() { f.write_all(&buf)?; } wide = wide.max(rows.len()); kept += rows.len(); d.n.rows += rows.len() as u64; if !v.is_empty() { u2_.push(t1.elapsed().as_secs_f32() * 1e6); } d.put(&v); let t1 = Instant::now();
        d.done(t, &c, &sl, plc, true, &mut out); if !out.is_empty() { u3.push(t1.elapsed().as_secs_f32() * 1e6); }
        if let Some(f) = fc.as_mut() { for w in &out { let (k, p, s) = (&w.pick, &w.p, &w.p.seen); let o = |x: Option<u32>| x.map_or(-1, |x| x as i64); write!(f, "{},{},{},{},{},{:e},{:e},{:e},{:e},{},{},{:e},{:e}", k.s, k.p, k.m8, k.n[0].h, k.n[1].h, k.n[0].bal, k.n[1].bal, k.e, k.value, k.age, k.lead, k.px, p.f1)?;
            for l in 0..LINES.len() { let q = p.mean(l); write!(f, ",{},{:e},{:e}", q[0], q[1], q[2])?; } writeln!(f, ",{},{},{},{},{},{},{},{},{},{},{}", o(s.sale.map(|x| x.0)), o(s.sale.map(|x| x.1)), s.who, o(s.open), o(s.next_try), s.tries, o(s.under[0].map(|x| x as u32)), o(s.under[1].map(|x| x as u32)), o(s.under[2].map(|x| x as u32)), w.lost.unwrap_or(""), w.bought)?; } }
    }
    println!("{} slots in {:.0} s, gate kept {kept} (at most {wide} a slot) | {:?} | {:?} | waiting {}", u1.len(), t0.elapsed().as_secs_f64(), c.n, d.n, d.waiting()); println!("microseconds a slot: counters + gate {} | model, in the {} slots with a pick {} | prices and books {}", pct(&mut u1), u2_.len(), if u2_.is_empty() { String::new() } else { pct(&mut u2_) }, if u3.is_empty() { String::new() } else { pct(&mut u3) });
    println!("memory: records at start {} MB, now {} wallets ({} in memory) {} MB; process {} MB, of it the tape {} MB; pools open {}, holders {}", 0, c.w.len(), c.w.awake(), c.w.bytes() >> 20, mem("VmRSS"), r1 - r0, c.followed(), c.holders());
    for (l, n) in LINES.iter().enumerate() { for k in 0..KNOWN.len() { let q = d.b.money_at(l, k); println!("MODELLED {:26} known {:.2}: tried {:.0} buys {:.1} won {:.0}% fees {:.3} | normal {:+.3} cautious {:+.3} | without the 5 best coins {:+.3} / {:+.3} | cautious of the draws {:+.2} .. {:+.2} | buys without his sale {:.1}", n.name, q.known, q.tried, q.fills, q.won / q.fills.max(1.0) * 100.0, q.fees, q.plain, q.cautious, q.n5, q.c5, q.low, q.high, q.stray); } }
    if let Some(p) = arg(&a, "--save") { let mut z = c.w.kept(c.closed); c.w.kept_more(&mut z, usize::MAX)?; let mut b = (z.has.len() as u64).to_le_bytes().to_vec(); for x in &z.keys { b.extend(x.to_le_bytes()); } b.extend(c.w.kept_bytes(&z, 0, z.has.len())?); std::fs::write(p, b)?; let g = &z.has; println!("records saved: {}", g.len()); }
    Ok(())
}
