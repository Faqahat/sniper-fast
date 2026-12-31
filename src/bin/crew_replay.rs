// dip118 CREW: the core (src/crew.rs) over the study's extracted tapes, offline. Reads files, sends nothing; the engine never uses it.
//   crew_replay OUT WRITEFROM [options] prefix:MMDDHHMM ...      the tapes in order, as the frozen builder takes them (crew4 OUT FIRSTDAY prefix:day ...)
// writes, for each tape from WRITEFROM on: OUT/f_DAY.bin (the builder's file: every event's 117 numbers, in the order of the first buys)
//                                          OUT/s_DAY.bin (an event a row: slot u32, place of the last buy u32, coin u64, ground u8 + whole u8 + rows u16, boosted f64, random f64, mint, score f32, blocked / starts a block / would-buy / launch refused u8 each)
// options: --model DAY=FILE   score that tape's ground events with this model file (.crwm)
//          --state-in FILE    start from a start file (.crws); --from DAY: the first tape to take (the ones before it are in the file)
//          --state-at DAY=FILE  write the start file behind that tape too (more than one may be given)
//          --state-out FILE   write the start file after the last tape; --to DAY: the last tape to take
//          --refused FILE     the coins whose launch the study's rule refuses (their first 8 bytes, u64 each): they take no part in the block table
//          --live-bad         a coin that leaves the standard curve is known only from that trade on (what a run sees); default: for the whole tape (the builder)
//          --pump-sizes       block sizes as a run without the entries feed knows them (the highest place seen)
//          --no-tape-borders  (a run's view) the tapes' windows and ends are not told; one turn a tape
use arbx::crew::{self, Core, Out, Tr};
use std::io::Write;

fn die(m: &str) -> ! { eprintln!("crew_replay: {m}"); std::process::exit(2) }
fn status(k: &str) -> u64 { std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1).and_then(|x| x.parse().ok()))).unwrap_or(0) }
struct Map { p: *const u8, n: usize }
impl Map {
    fn open(path: &str) -> Map { use std::os::fd::AsRawFd; let f = std::fs::File::open(path).unwrap_or_else(|e| die(&format!("{path}: {e}"))); let n = f.metadata().unwrap().len() as usize; if n == 0 { return Map { p: std::ptr::null(), n: 0 }; }
        // SAFETY: a read-only private map of a file that is not changed while we run; unmapped in drop
        let p = unsafe { libc::mmap(std::ptr::null_mut(), n, libc::PROT_READ, libc::MAP_PRIVATE, f.as_raw_fd(), 0) }; if p == libc::MAP_FAILED { die(&format!("{path}: cannot be mapped")); } Map { p: p as *const u8, n } }
    fn b(&self) -> &[u8] { if self.n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(self.p, self.n) } } }
}
impl Drop for Map { fn drop(&mut self) { if self.n > 0 { unsafe { libc::munmap(self.p as *mut libc::c_void, self.n); } } } }
#[derive(Clone, Copy)]
struct T { s: u32, i: u16, j: u8, fl: u8, mint: u32, user: u32, signer: u32, sol: u64, tok: u64, vsol: u64, vtok: u64, fee: u32, tip: u32, fbp: u16, nev: u16 }
fn row(b: &[u8], q: usize) -> T { let b = &b[72 * q..72 * q + 72]; let u4 = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()); let u8_ = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap()); let u2 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    T { s: u4(0), i: u2(4), j: b[6], fl: b[7], mint: u4(8), user: u4(12), signer: u4(16), sol: u8_(20), tok: u8_(28), vsol: u8_(36), vtok: u8_(44), fee: u4(60), tip: u4(64), fbp: u2(68), nev: u2(70) } }

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect(); if a.len() < 3 { die("crew_replay OUT WRITEFROM [options] prefix:day ..."); }
    let (out, wf) = (a[0].clone(), a[1].parse::<u64>().unwrap_or_else(|_| die("WRITEFROM")));
    let (mut models, mut tapes): (Vec<(String, String)>, Vec<(String, String)>) = (Vec::new(), Vec::new()); let mut state_at: Vec<(String, String)> = Vec::new(); let (mut st_in, mut st_out, mut from, mut to) = (None, None, 0u64, u64::MAX); let (mut live_bad, mut pump, mut noborder, mut steps) = (false, false, false, false); let mut refused: std::collections::HashSet<u64> = Default::default(); let mut blocks = crew::Blocks::default();
    let mut i = 2; while i < a.len() { match a[i].as_str() {
        "--state-at" => { let (d, f) = a[i + 1].split_once('=').unwrap_or_else(|| die("--state-at DAY=FILE")); state_at.push((d.into(), f.into())); i += 1; }
        "--model" => { let (d, f) = a[i + 1].split_once('=').unwrap_or_else(|| die("--model DAY=FILE")); models.push((d.into(), f.into())); i += 1; }
        "--state-in" => { st_in = Some(a[i + 1].clone()); i += 1; } "--state-out" => { st_out = Some(a[i + 1].clone()); i += 1; } "--from" => { from = a[i + 1].parse().unwrap_or_else(|_| die("--from DAY")); i += 1; } "--to" => { to = a[i + 1].parse().unwrap_or_else(|_| die("--to DAY")); i += 1; }
        "--refused" => { let b = std::fs::read(&a[i + 1]).unwrap_or_else(|e| die(&format!("{}: {e}", a[i + 1]))); refused = b.chunks_exact(8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).collect(); i += 1; }
        "--live-bad" => live_bad = true, "--pump-sizes" => pump = true, "--no-tape-borders" => noborder = true, "--steps" => steps = true,
        x => { let c = x.rfind(':').unwrap_or_else(|| die(&format!("{x}: prefix:day"))); tapes.push((x[..c].into(), x[c + 1..].into())); } } i += 1; }
    std::fs::create_dir_all(&out).ok();
    let t_all = std::time::Instant::now();
    let (mut core, mut prev_end) = match &st_in { Some(f) => { let (c, h) = Core::load(f, std::path::Path::new(&out)).unwrap_or_else(|e| die(&format!("{f}: {e}"))); let s = c.lo; println!("start file {f}: {h}"); (c, s) } None => (Core::new(), 0u32) };
    core.live_bad = live_bad; core.steps = steps; core.hole = 0;
    for (p, day) in &tapes {
        if day.parse::<u64>().unwrap_or(0) < from || day.parse::<u64>().unwrap_or(0) > to { continue; }
        let t0 = std::time::Instant::now();
        let kb = std::fs::read(format!("{p}.keys.bin")).unwrap_or_else(|e| die(&format!("{p}.keys.bin: {e}"))); let nk = kb.len() / 32; let pk = |k: u32| -> crew::Pk { kb[k as usize * 32..k as usize * 32 + 32].try_into().unwrap() };
        let m = Map::open(&format!("{p}.tr.bin")); let b = m.b(); let n = b.len() / 72;
        // the coins that leave the standard curve anywhere on the tape (the builder leaves them out as a whole)
        let mut bad = vec![false; nk]; for q in 0..n { let t = row(b, q); if !crew::standard(t.vsol, t.vtok) { bad[t.mint as usize] = true; } }
        // block sizes: (slot, highest place, lines)
        let sl = std::fs::read(format!("{p}.sl.bin")).unwrap_or_else(|e| die(&format!("{p}.sl.bin: {e}"))); let mut so: Vec<(u32, u32)> = sl.chunks_exact(12).map(|c| (u32::from_le_bytes(c[0..4].try_into().unwrap()), u32::from_le_bytes(c[4..8].try_into().unwrap()))).collect(); so.sort_unstable();
        let (smin, smax) = (so[0].0, so.last().unwrap().0);
        // block time of the tape's files
        let mut bt: Vec<(u32, f64)> = std::fs::read_to_string(format!("{p}.files.txt")).unwrap_or_default().lines().filter_map(|l| { let w: Vec<&str> = l.split_whitespace().collect(); if w.len() != 7 { return None; } let (s0, b0) = (w[1].parse::<u32>().ok()?, w[2].parse::<u64>().ok()?); (b0 > 1_000_000_000).then_some((s0, b0 as f64)) }).collect(); bt.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let tim = |s: u32| -> f64 { if bt.is_empty() { return 0.0; } let mut q = bt.partition_point(|x| x.0 <= s); if q > 0 { q -= 1; } (s as f64 - bt[q].0 as f64).mul_add(0.2163, bt[q].1) };
        // the rows in the builder's order: slot, place, the coin's turn on the tape, the event's place in its transaction
        let mut lm = vec![u32::MAX; nk]; let mut nm = 0u32; let mut ord: Vec<(u32, u16, u32, u8, u32)> = Vec::new();
        for q in 0..n { let t = row(b, q); if bad[t.mint as usize] && !live_bad { continue; } if lm[t.mint as usize] == u32::MAX { lm[t.mint as usize] = nm; nm += 1; } ord.push((t.s, t.i, lm[t.mint as usize], t.j, q as u32)); }
        ord.sort_unstable(); ord.dedup_by(|x, y| (x.0, x.1, x.2, x.3) == (y.0, y.1, y.2, y.3));
        let (lo, hi) = (prev_end, smax - 420);
        if noborder { core.turn(ord.first().map_or(lo, |x| x.0.saturating_sub(1))); } else { core.tape_start(lo); core.bad.clear(); if !live_bad { for k in 0..nk { if bad[k] { core.bad.insert(crew::key(&pk(k as u32))); } } } }
        if let Some((_, f)) = models.iter().find(|x| x.0 == *day) { let mb = std::fs::read(f).unwrap_or_else(|e| die(&format!("{f}: {e}"))); core.model = Some(crew::Model::read(&mb).unwrap_or_else(|e| die(&format!("{f}: {e}")))); } else { core.model = None; }
        let write = day.parse::<u64>().unwrap_or(0) >= wf; let mut evs: Vec<Box<crew::Eval>> = Vec::new(); let mut si = 0usize; let mut steps_n = 0u64; let mut us: Vec<u32> = Vec::new();
        let c0 = core.n; let mut peak_bytes = 0usize;
        for (k, o) in ord.iter().enumerate() {
            let t = row(b, o.4 as usize);
            while si < so.len() && so[si].0 <= t.s { if !pump { core.size_exact(so[si].0, so[si].1 + 1); } si += 1; }
            if pump { core.saw(t.s, t.i as u32); }
            let tr = Tr { s: t.s, i: t.i as u32, j: t.j, buy: t.fl & 1 != 0, mint: pk(t.mint), user: pk(t.user), payer: pk(t.signer), sol: t.sol, tok: t.tok, vsol: t.vsol, vtok: t.vtok, fee: t.fee, tip: t.tip, fbp: t.fbp, nev: t.nev };
            let inwin = noborder || (t.s > lo && t.s <= hi);
            let t1 = std::time::Instant::now(); core.row(&tr, inwin, tim(t.s)); let d = t1.elapsed().as_nanos() as u32;
            if !core.out.is_empty() { us.push(d); for x in core.out.drain(..) { match x { Out::Final(e) => { if write { evs.push(e); } } Out::Step(_) => steps_n += 1 } } }
            if k % 200_000 == 0 { peak_bytes = peak_bytes.max(core.bytes()); }
        }
        while si < so.len() { if !pump { core.size_exact(so[si].0, so[si].1 + 1); } si += 1; }
        peak_bytes = peak_bytes.max(core.bytes());
        if !noborder { core.tape_end(smax); } for x in core.out.drain(..) { if let Out::Final(e) = x { if write { evs.push(e); } } }
        prev_end = hi; let _ = smin;
        if write {
            evs.sort_by_key(|e| e.seqx);
            let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{out}/f_{day}.bin")).unwrap()); for x in [evs.len() as i32, crew::NF as i32, 14, 0] { f.write_all(&x.to_le_bytes()).unwrap(); } for e in &evs { for v in e.feat.iter() { f.write_all(&v.to_le_bytes()).unwrap(); } }
            let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{out}/s_{day}.bin")).unwrap()); for e in &evs { f.write_all(&e.slot.to_le_bytes()).unwrap(); f.write_all(&(e.y_i as u32).to_le_bytes()).unwrap(); f.write_all(&e.coin.to_le_bytes()).unwrap(); f.write_all(&[e.ground as u8, e.whole as u8]).unwrap(); f.write_all(&(e.rows.min(65535) as u16).to_le_bytes()).unwrap(); f.write_all(&e.h.to_le_bytes()).unwrap(); f.write_all(&e.e.to_le_bytes()).unwrap(); f.write_all(&e.mint).unwrap();
                // the frozen form: a signal over .002 on a coin whose launch is not refused, in chain order
                let rf = refused.contains(&u64::from_le_bytes(e.mint[..8].try_into().unwrap())); let v = if e.ground && !e.score.is_nan() && !rf { blocks.signal(e.coin, e.slot, e.score) } else { crew::Verdict { blocked: false, starts: false, would_buy: false } };
                f.write_all(&e.score.to_le_bytes()).unwrap(); f.write_all(&[v.blocked as u8, v.starts as u8, v.would_buy as u8, rf as u8]).unwrap(); }
        }
        us.sort_unstable(); let pc = |q: f64| if us.is_empty() { 0.0 } else { us[((us.len() as f64 * q) as usize).min(us.len() - 1)] as f64 / 1e3 };
        let c = core.n;
        println!("{day} rows {} events {} ground {} closed {} cross {} approx {} late {} dup {} steps {steps_n} | wallets {} (awake {}) records {} prints {} (awake {}) launchers {} pairs {} coins {} | core {} MB (day's highest {} MB), process anon {} MB, highest {} MB | a row with a group: {:.1} us middle, {:.1} us 99 % | {:.1} s",
            c.rows - c0.rows, c.events - c0.events, c.ground - c0.ground, c.closed - c0.closed, c.cross - c0.cross, c.approx - c0.approx, c.late - c0.late, c.dup - c0.dup, core.wal.len(), core.wal.w.len(), core.wrec.len(), core.prints.len(), core.prints.awake.len(), core.launch.len(), core.pairs.len(), core.coins(),
            core.bytes() >> 20, peak_bytes >> 20, status("RssAnon:") >> 10, status("VmHWM:") >> 10, pc(0.5), pc(0.99), t0.elapsed().as_secs_f64());
        if let Some((_, f)) = state_at.iter().find(|x| x.0 == *day) { let h = core.save(f, prev_end, serde_json::json!({"upto": day})).unwrap_or_else(|e| die(&format!("{f}: {e}"))); println!("start file {f}: {h}"); }
        std::io::stdout().flush().ok();
    }
    if let Some(f) = &st_out { let t0 = std::time::Instant::now(); let h = core.save(f, prev_end, serde_json::json!({"upto": tapes.iter().filter(|x| x.1.parse::<u64>().unwrap_or(0) <= to).next_back().map(|x| x.1.clone())})).unwrap_or_else(|e| die(&format!("{f}: {e}"))); println!("start file {f}: {h} ({:.1} s)", t0.elapsed().as_secs_f64()); }
    println!("all {:.1} s", t_all.elapsed().as_secs_f64());
}
