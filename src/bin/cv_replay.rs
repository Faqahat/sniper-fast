// dip121: CV's core over the study's own tables, offline (the parity with the study; never used by the engine, nothing is sent).
//   cv_replay pk PREFIX --table T.cvt --model M.cvm --out DIR [--ok-from SLOT] [--inputs] [--cre-live] [--start SLOT] [--cut SLOT] [--no-pools] [--no-book]
//     PREFIX.rw.zst / .uk / .la / .nm = one tape as funnel/src/pack.py packs it. Rows go in in the order of the chain (slot, place), launches before
//     the rows of their slot. Out: DIR/moms.bin (one record a moment: the row's number in the study's table, slot, place, the four forecasts, the
//     number the book compares), DIR/inputs.f4 with --inputs (137 numbers a moment), DIR/book.jsonl (the paper book), DIR/sum.json.
//     --cre-live: the creator's score as a run takes it (from the table at the launch), not only for a creator who trades that day (the study)
//     --own-draw: the landing draws by the core's own count (as a run), not by the row's number in the study's table
//     --start SLOT: nothing before that slot is seen (a run that starts in the middle of a day); --cut SLOT: nothing behind it
//   cv_replay raw TR_PREFIX --tape TAPE.cvx ... : the same from the pump trade events (TR_PREFIX.tr.bin / .keys.bin) and a CV tape file (tools/cv_tape.py):
//     the rows are made by the core as the engine's thread makes them
use arbx::cv::{self, Core, CurveEv, LaunchIn, Models, Out, Row, Table};
use std::io::{Read, Write};

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1).cloned()) }
fn has(a: &[String], k: &str) -> bool { a.iter().any(|x| x == k) }
fn u4(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u8_(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn f4(b: &[u8], o: usize) -> f32 { f32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn rl(r: &cv::RowL) -> serde_json::Value { serde_json::json!({"s": r.s, "i": r.i, "kx": r.kx, "v": r.v, "k": r.k, "pool": r.pool}) }
pub fn out_json(o: &Out) -> serde_json::Value {
    match o {
        Out::Pick { id, coin, mom, land, open } => serde_json::json!({"ev": "pick", "id": id, "coin": coin, "mom": mom, "land": [land.0, land.1], "open": open}),
        Out::Land { id, coin, j, rows_front, tok, lost } => serde_json::json!({"ev": "land", "id": id, "coin": coin, "j": rl(j), "rows_front": rows_front, "tok": tok, "lost": lost}),
        Out::Sell { id, coin, why, mom, p, kq } => serde_json::json!({"ev": "sell", "id": id, "coin": coin, "why": why, "mom": mom, "p": if p.is_nan() { None } else { Some(*p) }, "kq": kq.as_ref().map(rl)}),
        Out::Exit { id, coin, why, bag, at, z, sold_at, net, trig_net, kq, never } => serde_json::json!({"ev": "exit", "id": id, "coin": coin, "why": why, "k": rl(&bag.k), "j": rl(&bag.j), "land": [bag.land.0, bag.land.1], "p": bag.p, "at": [at.0, at.1], "z": rl(z), "sold_at": sold_at.as_ref().map(rl), "net": net, "trig_net": trig_net, "kq": kq.as_ref().map(rl), "never": never}),
        Out::Grad { id, coin, what, at } => serde_json::json!({"ev": "grad", "id": id, "coin": coin, "what": what, "at": rl(at)}),
        Out::After { id, coin, marks, next_slot, rows } => serde_json::json!({"ev": "after", "id": id, "coin": coin, "marks": marks.iter().map(|m| m.map(|x| [x.0, x.1])).collect::<Vec<_>>(), "next_slot": [next_slot.0 as f64, next_slot.1, next_slot.2], "rows": rows}),
    }
}
struct Sink { moms: std::io::BufWriter<std::fs::File>, inputs: Option<std::io::BufWriter<std::fs::File>>, book: std::io::BufWriter<std::fs::File>, n: u64, us: Vec<f32> }
impl Sink {
    fn new(dir: &str, inputs: bool) -> std::io::Result<Sink> { std::fs::create_dir_all(dir)?; let f = |n: &str| std::fs::File::create(format!("{dir}/{n}")).map(|f| std::io::BufWriter::with_capacity(1 << 22, f)); Ok(Sink { moms: f("moms.bin")?, inputs: if inputs { Some(f("inputs.f4")?) } else { None }, book: f("book.jsonl")?, n: 0, us: Vec::new() }) }
    fn take(&mut self, c: &mut Core) -> std::io::Result<()> {
        for m in c.moms.drain(..) { self.n += 1; let mut b = [0u8; 72]; b[..8].copy_from_slice(&m.row.kx.to_le_bytes()); b[8..12].copy_from_slice(&m.row.s.to_le_bytes()); b[12..16].copy_from_slice(&m.row.i.to_le_bytes()); b[16..24].copy_from_slice(&m.dec.to_le_bytes()); for h in 0..4 { b[24 + 8 * h..32 + 8 * h].copy_from_slice(&m.p[h].to_le_bytes()); } b[56..64].copy_from_slice(&m.row.coin.to_le_bytes()); b[64] = m.no as u8; b[65] = m.row.pool as u8; b[68..72].copy_from_slice(&(m.id as u32).to_le_bytes()); self.moms.write_all(&b)?;
            if let Some(f) = self.inputs.as_mut() { for v in m.x.iter() { f.write_all(&v.to_le_bytes())?; } } }
        for o in c.out.drain(..) { writeln!(self.book, "{}", out_json(&o))?; }
        Ok(())
    }
}
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect(); let mode = a.get(1).cloned().unwrap_or_default(); let pre = a.get(2).cloned().ok_or_else(|| anyhow::anyhow!("cv_replay pk|raw PREFIX --table T --model M --out DIR"))?;
    let need = |k: &str| arg(&a, k).ok_or_else(|| anyhow::anyhow!("{k} is needed")); let out = need("--out")?; let tp = need("--table")?;
    let dir = std::path::Path::new(&out).to_path_buf(); std::fs::create_dir_all(&dir)?;
    let t0 = std::time::Instant::now(); let tab = Table::load(&tp, &dir).map_err(|e| anyhow::anyhow!("{tp}: {e}"))?; let mut c = Core::new(tab);
    if let Some(m) = arg(&a, "--model") { c.model = Some(Models::read(&std::fs::read(&m)?).map_err(|e| anyhow::anyhow!("{m}: {e}"))?); }
    c.all_inputs = has(&a, "--inputs"); c.ok_from = arg(&a, "--ok-from").map(|x| x.parse()).transpose()?.unwrap_or(0); c.book = !has(&a, "--no-book"); c.pools_on = !has(&a, "--no-pools");
    let (start, cut): (u32, u32) = (arg(&a, "--start").map(|x| x.parse()).transpose()?.unwrap_or(0), arg(&a, "--cut").map(|x| x.parse()).transpose()?.unwrap_or(u32::MAX));
    let mut sink = Sink::new(&out, c.all_inputs)?; let mem0 = arbx::memsay::now();
    eprintln!("cv_replay: table {} wallets, last slot {}; model {}; {:.1} s", c.tab.n, c.tab.last_slot, c.model.as_ref().map_or("none".into(), |m| format!("{} ({} test rows the same)", m.head["block"], m.tested)), t0.elapsed().as_secs_f64());
    match mode.as_str() {
        "pk" => {
            let uk: Vec<u64> = std::fs::read(format!("{pre}.uk"))?.chunks_exact(8).map(|x| u8_(x, 0)).collect(); let la = std::fs::read(format!("{pre}.la"))?; let nm: Vec<u32> = std::fs::read(format!("{pre}.nm"))?.chunks_exact(4).map(|x| u4(x, 0)).collect();
            c.sizes.exact = Some((nm[0], nm[1..].to_vec()));
            let mut rw = Vec::new(); zstd::stream::read::Decoder::new(std::fs::File::open(format!("{pre}.rw.zst"))?)?.read_to_end(&mut rw)?; let n = rw.len() / 40;
            // the row's number in the study's table: sorted by coin, curve before pool, slot (stable)
            let key = |k: usize| { let b = &rw[40 * k..]; ((u4(b, 8) as u64) << 33) | (((b[6] & 1) as u64) << 32) | u4(b, 0) as u64 }; let mut ord: Vec<u32> = (0..n as u32).collect(); ord.sort_by_key(|k| key(*k as usize)); let mut kx = vec![0u32; n]; for (p, k) in ord.iter().enumerate() { kx[*k as usize] = p as u32; } drop(ord);
            let (cre_live, own_draw) = (has(&a, "--cre-live"), has(&a, "--own-draw")); let mut li = 0; let nl = la.len() / 72; c.day_start(u4(&rw, 0).max(start), start != 0);
            let mut slot = 0u32;
            for k in 0..n {
                let b = &rw[40 * k..40 * k + 40]; let s = u4(b, 0); if s < start { continue; } if s > cut { break; }
                while li < nl { let l = &la[72 * li..72 * li + 72]; let cs = u4(l, 56); if cs > s { break; } li += 1; if cs < start { continue; } let cr = u8_(l, 16);
                    c.launch(&LaunchIn { coin: u8_(l, 0), slot: cs, creator: cr, name: u8_(l, 32), cfee: f4(l, 64), nix: l[68], refused: l[71] & 1 == 1, cre_in_day: cre_live || uk.binary_search(&cr).is_ok() }); }
                if s != slot { slot = s; c.clock(s); }
                let r = Row { s, i: u16::from_le_bytes([b[4], b[5]]) as u32, pool: b[6] & 1 == 1, bad: b[6] & 2 == 2, nev: b[7], coin: uk[u4(b, 8) as usize], user: uk[u4(b, 12) as usize], fee: f4(b, 20), v: f4(b, 24), k: f4(b, 28), ds: f4(b, 32), dq: f4(b, 36), kx: if own_draw { 0 } else { kx[k] as u64 + 1 } };
                let t = std::time::Instant::now(); let m = c.row(&r); if m.is_some() && sink.us.len() < 4_000_000 { sink.us.push(t.elapsed().as_nanos() as f32 / 1e3); }
                if !c.moms.is_empty() || !c.out.is_empty() { sink.take(&mut c)?; }
            }
        }
        _ => anyhow::bail!("cv_replay pk | raw"),
    }
    let parts = c.parts(); let mem1 = arbx::memsay::now(); let (coins, wal, pos, bytes) = (c.coins(), c.wallets(), c.positions(), c.bytes());
    c.end_books("tape_end"); sink.take(&mut c)?; sink.moms.flush()?; sink.book.flush()?; if let Some(f) = sink.inputs.as_mut() { f.flush()?; }
    sink.us.sort_by(|x, y| x.partial_cmp(y).unwrap()); let q = |p: f64| sink.us.get(((sink.us.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(0.0);
    let j = serde_json::json!({"mode": mode, "tape": pre, "n": format!("{:?}", c.n), "moments_written": sink.n, "coins": coins, "wallets": wal.0, "wallets_with_a_score": wal.1, "positions": pos, "core_bytes": bytes, "parts": parts, "sizes_guessed": c.sizes.guessed, "sick": c.sick(), "asleep_us": format!("{:?}", c.tab.us()),
        "moment_us": {"middle": q(0.5), "p99": q(0.99), "p999": q(0.999), "longest": q(1.0)}, "mem_before": mem0, "mem_at_the_end": mem1, "wall_s": t0.elapsed().as_secs_f64()});
    std::fs::write(format!("{out}/sum.json"), serde_json::to_vec_pretty(&j)?)?; println!("{j}"); Ok(())
}
