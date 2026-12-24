// dip91 THE RECORD TAP: THE OFFLINE TOOL (reads files; nothing is sent, no RPC, no key). It runs the ENGINE's pure core (arbx::rectap: which
// txs count, the list, the per-token sums) on the raw collector tape.
//
// usage (on the research host; every command under `systemd-run --user --scope -q -p MemoryMax=8G -p MemorySwapMax=0 nice -n 12`):
//   rec_replay points --run run_YYYYMMDD_HHMM --list FILE --points FILE --out FILE.csv [--tape DIR] [--workers 4]
//       --list: make_list.py's JSON, or lines "<u64 wallet head> <q>" (the research's list_<day>.npz written out)
//       --points: lines "<id> <mint> <send slot>". For each: r1 / r2 / r5 = REC of slots s-1 / s-2 / s-6..s-2 (rivald.py's d1 / d2 / d5) read
//       from the engine's cells once every tape line below slot s is in; dist5 = DESIGN.md's literal reading (each wallet once over
//       s-6..s-2); n5 / t5 = (wallet, slot) pairs / tries behind r5
//   rec_replay rows --run RUN --list FILE --out FILE.csv [--mints FILE]
//       every counted try of a listed wallet: slot,idx,kind,mint,wallet head (for tracing one difference)
//   rec_replay recon --run RUN --list FILE --out FILE.csv      (dip92 RECON's pure core, arbx::recon, on the same rows)
//       every ON slot: mint,slot,r2,r5,used (1: inside the 100-slot cap),run (the would-window's id). Curves, other windows: not asked
use arbx::rectap::{self as rt, Book, List};
use arbx::tape90::{files, pk_of, TAPE};
use arbx::tape91::{scan, Row, St};
use arbx::tx::Pk;
use rustc_hash::FxHashSet;
use std::io::Write;
use std::sync::{Arc, Mutex};

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn need(a: &[String], k: &str) -> String { arg(a, k).unwrap_or_else(|| panic!("{k} is required")) }
fn out_file(p: &str) -> std::io::BufWriter<std::fs::File> { std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(p).unwrap_or_else(|e| panic!("{p}: {e}"))) }

fn load_list(p: &str) -> List {
    let b = std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    if b.first() == Some(&b'{') { return rt::parse_list(&b).unwrap_or_else(|e| panic!("{p}: {e}")); }
    let mut l = List::default();
    for x in String::from_utf8(b).unwrap().lines() { let mut f = x.split_whitespace(); let (Some(k), Some(q)) = (f.next(), f.next()) else { continue }; l.m.insert(k.parse().unwrap(), q.parse().unwrap()); }
    l
}
fn rows(a: &[String], list: &List) -> (Vec<Row>, St) {
    let tape = arg(a, "--tape").unwrap_or_else(|| TAPE.to_string());
    let run = need(a, "--run");
    let q = Mutex::new(files(&tape, &run));
    let agg: Mutex<(Vec<Row>, St)> = Mutex::new((Vec::new(), St { lo: u64::MAX, ..St::default() }));
    std::thread::scope(|s| for _ in 0..arg(a, "--workers").map_or(4, |x| x.parse().unwrap()) {
        s.spawn(|| loop {
            let Some(f) = q.lock().unwrap().pop() else { break };
            let mut st = St { lo: u64::MAX, ..St::default() };
            let v = scan(&f, list, &mut st);
            let mut g = agg.lock().unwrap();
            g.0.extend(v);
            let t = &mut g.1;
            t.files += st.files; t.lines += st.lines; t.listed += st.listed; t.counted += st.counted; t.bad += st.bad; t.lo = t.lo.min(st.lo); t.hi = t.hi.max(st.hi);
        });
    });
    let (mut v, st) = agg.into_inner().unwrap();
    v.sort_by(|a, b| (a.slot, a.idx).cmp(&(b.slot, b.idx)));
    v.dedup_by(|a, b| (a.slot, a.idx) == (b.slot, b.idx));
    (v, st)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let t0 = std::time::Instant::now();
    let list = load_list(&need(&a, "--list"));
    match a.first().map(|s| s.as_str()) {
        Some("points") => {
            let mut pts: Vec<(u64, u64, Pk)> = std::fs::read_to_string(need(&a, "--points")).unwrap().lines().filter_map(|l| { let mut f = l.split_whitespace(); Some((f.next()?.parse().ok()?, f.next().map(|s| s.to_string())?, f.next()?.parse().ok()?)) })
                .filter_map(|(id, m, s): (u64, String, u64)| Some((s, id, pk_of(&m)?))).collect();
            pts.sort_unstable();
            let (rs, st) = rows(&a, &list);
            let mut o = out_file(&need(&a, "--out"));
            writeln!(o, "id,slot,r1,r2,r5,dist5,n5,t5").unwrap();
            let mut b = Book::new(Arc::new(list), &[]);
            let mut k = 0;
            let (mut n, mut pr) = (0u64, 0u64);
            for (slot, id, m) in &pts {
                while k < rs.len() && rs[k].slot < *slot { let r = &rs[k]; b.add(r.slot, r.payer, &r.mints, r.mints.len(), r.kind); k += 1; }
                if *slot > pr + 1000 { b.prune(*slot); pr = *slot; }
                if *slot < st.lo + 6 || *slot > st.hi + 1 { continue; }
                let r = b.read(m, *slot);
                let (mut n5, mut t5) = (0, 0);
                if let Some(t) = b.tok(m) { for s in slot - 6..=slot - 2 { let x = t.at(s); n5 += x.0; t5 += x.1; } }
                writeln!(o, "{id},{slot},{:.9},{:.9},{:.9},{:.9},{n5},{t5}", r.r1, r.r2, r.r5, b.distinct(m, slot - 6, slot - 2)).unwrap();
                n += 1;
            }
            o.flush().unwrap();
            println!("{} | {st:?} | rows {} | points {n} of {} | book {:?} | {:.0} s", need(&a, "--run"), rs.len(), pts.len(), b.n, t0.elapsed().as_secs_f64());
        }
        Some("rows") => {
            let keep: Option<FxHashSet<Pk>> = arg(&a, "--mints").map(|f| std::fs::read_to_string(f).unwrap().split_whitespace().filter_map(pk_of).collect());
            let (rs, st) = rows(&a, &list);
            let mut o = out_file(&need(&a, "--out"));
            writeln!(o, "slot,idx,kind,n_mints,mint,payer").unwrap();
            for r in &rs { for m in &r.mints { if keep.as_ref().is_none_or(|k| k.contains(m)) { writeln!(o, "{},{},{},{},{},{}", r.slot, r.idx, r.kind.name(), r.mints.len(), bs58::encode(m).into_string(), r.payer).unwrap(); } } }
            o.flush().unwrap();
            println!("{st:?} | rows {} | {:.0} s", rs.len(), t0.elapsed().as_secs_f64());
        }
        Some("recon") => {
            use arbx::recon::{Core, Look, Params};
            let (rs, st) = rows(&a, &list);
            let mut o = out_file(&need(&a, "--out"));
            writeln!(o, "mint,slot,r2,r5,used,run").unwrap();
            let mut b = Book::new(Arc::new(list), &[]);
            let mut c = Core::new(Params::default());
            let mut k = 0;
            let mut ended = Vec::new();
            while k < rs.len() {
                // every tape line of slot p is in: the tokens it touched are looked at for slot p + 2 (the engine's first look)
                let p = rs[k].slot;
                while k < rs.len() && rs[k].slot == p { let r = &rs[k]; b.add(r.slot, r.payer, &r.mints, r.mints.len(), r.kind); k += 1; }
                if p % 1000 == 0 { b.prune(p); }
                if p + 2 < st.lo + 6 { continue; }
                c.sweep(p + 1, &mut ended);
                ended.clear();
                for m in b.touched(p).to_vec() {
                    let r = b.read(&m, p + 2);
                    let used = match c.look(&m, p + 2, &r) { Look::Cand => { c.take(&m, p + 2, &r); true } Look::Full => false, _ => continue };
                    writeln!(o, "{},{},{:.9},{:.9},{},{}", bs58::encode(m).into_string(), p + 2, r.r2, r.r5, used as u8, c.run(&m).map_or(0, |x| x.id)).unwrap();
                }
            }
            o.flush().unwrap();
            println!("{} | {st:?} | rows {} | {:?} | book {:?} | {:.0} s", need(&a, "--run"), rs.len(), c.n, b.n, t0.elapsed().as_secs_f64());
        }
        _ => { eprintln!("rec_replay points | rows | recon (see the head of src/bin/rec_replay.rs)"); std::process::exit(2); }
    }
}
