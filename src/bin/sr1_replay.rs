// dip90 SEER: THE OFFLINE TOOLS (they read files; nothing is sent, no RPC, no key): the PRELOAD BUILDER (`seed`) and the PARITY
// REPLAY (`replay`). Both run the ENGINE's code: the events decoded by the engine's decoders (the tape cache of arbx::tape90), the
// tokens followed by the engine's detector, BOUNCER's core feeding the shared dump ledger and SEER's pure core reading it, fed in the
// engine's order by arbx::seer_run::Driver.
//
// usage (every command under `systemd-run --user --scope -p MemoryMax=5G`):
//   sr1_replay seed --cache DIR --out sr1_tables.bin [--bn-out bn1_ledger.json] [--prev sr1_tables.bin] [--r83 LIST.json]
//                   [--extract [--workers 6]] [--tape /data/tapes/collect] [--from run_..] [--to run_..] [--hi SLOT] [--warm-days 1] [--knots FILE]
//       THE SEED TOOL: (--extract: the cache of the runs it reads, only new / changed tape files are decoded), then ONE replay of the
//       last 3,300,000 slots + the warm-up days up to the tape's newest slot (--hi: up to that slot), and from it BOTH files:
//       SEER's tables (--out) and BOUNCER's ledger (--bn-out). --prev: the creator history continues from that file (its counts
//       as of its slot, the replay adds the later launches); without it the history is what this replay saw (give --from the
//       tape's first run for the full history). Written atomically (.new + rename), read back and checked.
//   sr1_replay replay --cache DIR --out DIR [--from run_..] [--to run_..] [--lo SLOT] [--hi SLOT] [--preload sr1_tables.bin]
//                     [--r83 LIST.json] [--knots FILE] [--cr-over FILE] [--p7-float GIDS] [--dump-from SLOT] [--dump-to SLOT]
//                     [--dump-compact] [--win-from SLOT] [--timing] [--events-from SLOT] [--fates] [--extra-events FILE]
//       the parity replay: every candidate state's 137 inputs + score (features.bin), the windows / ON states / papers of both
//       tracks (log = the wide threshold, live = the core threshold), the ledger's events, the counts and the work per tx / slot end.
//       --knots: the research's slot -> time knots (else the tape's block time); --cr-over: the research's own cr_nprev per mint
//       (the look-ahead input: to measure its effect); --p7-float: the research's f32 running sums for pl*_mb (the file = its
//       mint ids, the order of a day's events).
//   sr1_replay info --preload FILE                    the file's header and counts, or why it is refused
//   sr1_replay diff --a FILE --b FILE                 two preload files, section by section
//   sr1_replay parity [--model FILE --sha HEX] [--vectors FILE]     the tree parity on the 2,000 vectors (default: the embedded ones)
use arbx::dumpled::{self as dl, Ledger};
use arbx::seer::{self as sr, Core, Model, Out, Params, Tables, NF};
use arbx::seer_pre::Preload;
use arbx::seer_run::{Driver, Extra, P7Emu};
use arbx::tape90::{self as tp, b58, pk_of, Feed};
use arbx::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::io::Write;

const R83: &str = "/home/it/sniper-handoff/dip90/ref/botdepth_wallets_r83.json";
const VECTORS: &str = include_str!("../../testdata/dip90/m2r_EVQ_parity_2000.json");

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn flag(a: &[String], k: &str) -> bool { a.iter().any(|x| x == k) }
fn argn(a: &[String], k: &str, d: u64) -> u64 { arg(a, k).map_or(d, |x| x.parse().unwrap_or_else(|_| panic!("{k}: a number"))) }
fn now_ns() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) }
fn load_r83(p: &str) -> FxHashSet<Pk> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("the r83 list {p}: {e}"))).expect("the r83 list: JSON");
    v.as_array().expect("the r83 list: a JSON array of wallets").iter().filter_map(|x| x.as_str().and_then(pk_of)).collect()
}
/// the research's slot -> unix time (g/slot_time.npy as raw f64: n slots, then n times): numpy's interp
struct Knots { xs: Vec<f64>, ys: Vec<f64> }
impl Knots {
    fn load(p: &str) -> Knots {
        let b = std::fs::read(p).unwrap_or_else(|e| panic!("the knots file {p}: {e}"));
        let v: Vec<f64> = b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
        let n = v.len() / 2;
        Knots { xs: v[..n].to_vec(), ys: v[n..].to_vec() }
    }
    fn at(&self, slot: u64) -> f64 {
        let (x, n) = (slot as f64, self.xs.len());
        if x <= self.xs[0] { return self.ys[0]; }
        if x >= self.xs[n - 1] { return self.ys[n - 1]; }
        let j = self.xs.partition_point(|v| *v <= x) - 1;
        if self.xs[j] == x { return self.ys[j]; }
        let slope = (self.ys[j + 1] - self.ys[j]) / (self.xs[j + 1] - self.xs[j]);
        slope * (x - self.xs[j]) + self.ys[j]
    }
}
/// the 2,000 parity vectors: (rows, max |diff|, bit-identical rows, ON agreement at the wide / the core threshold). The file's
/// "raw" is read from its decimal text by Rust's exact parser (serde_json's own float parser can be one ulp off)
fn tree_parity(m: &Model, text: &str) -> (usize, f64, usize, usize, usize) {
    let j: serde_json::Value = serde_json::from_str(text).expect("the vectors: JSON");
    let rows = j["rows"].as_array().expect("rows");
    let mut raws: Vec<f64> = Vec::with_capacity(rows.len());
    let mut o = 0usize;
    while let Some(i) = text[o..].find("\"raw\":") {
        let s = &text[o + i + 6..];
        let s = s.trim_start();
        let e = s.find(|c: char| !(c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == 'e' || c == 'E')).unwrap_or(s.len());
        raws.push(s[..e].parse::<f64>().expect("a raw number"));
        o += i + 6;
    }
    assert_eq!(raws.len(), rows.len(), "one raw per row");
    let (mut worst, mut exact, mut on_w, mut on_c) = (0f64, 0usize, 0usize, 0usize);
    for (r, want) in rows.iter().zip(raws.iter()) {
        let mut x = [0f32; NF];
        let xs = r["x"].as_array().expect("x");
        assert_eq!(xs.len(), NF);
        for (k, v) in xs.iter().enumerate() { x[k] = v.as_f64().expect("a number") as f32; }
        let got = m.score(&x);
        if got.to_bits() == want.to_bits() { exact += 1; }
        worst = worst.max((got - want).abs());
        if sr::is_on(got, sr::THR_WIDE) == sr::is_on(*want, sr::THR_WIDE) { on_w += 1; }
        if sr::is_on(got, sr::THR_CORE) == sr::is_on(*want, sr::THR_CORE) { on_c += 1; }
    }
    (rows.len(), worst, exact, on_w, on_c)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cmd = a.get(1).map(String::as_str).unwrap_or("");
    let tape = arg(&a, "--tape").unwrap_or_else(|| tp::TAPE.to_string());
    let t0 = std::time::Instant::now();
    let log = |s: String| eprintln!("[{:6.0}s] {s}", t0.elapsed().as_secs_f64());
    match cmd {
        "parity" => {
            let m = match (arg(&a, "--model"), arg(&a, "--sha")) {
                (Some(f), Some(s)) => Model::from_bytes(&std::fs::read(&f).expect("the model file"), &s).unwrap_or_else(|e| { eprintln!("the model file {f} is REFUSED: {e}"); std::process::exit(1) }),
                _ => Model::embedded().expect("the embedded model"),
            };
            let text = arg(&a, "--vectors").map(|f| std::fs::read_to_string(f).expect("the vectors file")).unwrap_or_else(|| VECTORS.to_string());
            let (n, worst, exact, on_w, on_c) = tree_parity(&m, &text);
            println!("TREE PARITY: model {} sha256 {} ({} trees{}) | vectors sha256 {} | rows {n} | max |diff| {worst:e} | bit-identical {exact} | ON agreement wide {on_w} core {on_c}",
                m.name, m.sha256, m.trees(), if m.embedded { ", embedded" } else { "" }, sr::sha256_hex(text.as_bytes()));
            if exact != n { std::process::exit(1); }
        }
        "diff" => {
            // two preload files, section by section
            let (fa, fb) = (arg(&a, "--a").expect("--a FILE"), arg(&a, "--b").expect("--b FILE"));
            let (pa, pb) = (Preload::from_bytes(&std::fs::read(&fa).expect("a")).expect("a loads"), Preload::from_bytes(&std::fs::read(&fb).expect("b")).expect("b loads"));
            println!("A {fa}: slot {} day {} counts {}\nB {fb}: slot {} day {} counts {}", pa.slot, pa.day, pa.counts_json(), pb.slot, pb.day, pb.counts_json());
            println!("days: {}", if pa.days == pb.days { "EQUAL".to_string() } else { format!("differ: A {:?} B {:?}", pa.days, pb.days) });
            let (ea, eb): (FxHashSet<(Pk, u64, u8, u32, i32)>, FxHashSet<(Pk, u64, u8, u32, i32)>) = (pa.events.iter().map(|(w, e)| (*w, e.slot, e.fl, e.b32.to_bits(), e.hold)).collect(), pb.events.iter().map(|(w, e)| (*w, e.slot, e.fl, e.b32.to_bits(), e.hold)).collect());
            println!("events: A {} B {} | the same (wallet, slot, bits, bounce, hold) {} | A only {} | B only {}", pa.events.len(), pb.events.len(), ea.intersection(&eb).count(), ea.difference(&eb).count(), eb.difference(&ea).count());
            let (da, db): (FxHashMap<Pk, &Vec<(i32, u32, u32)>>, FxHashMap<Pk, &Vec<(i32, u32, u32)>>) = (pa.dip.iter().map(|(w, c)| (*w, c)).collect(), pb.dip.iter().map(|(w, c)| (*w, c)).collect());
            let same = da.iter().filter(|(w, c)| db.get(*w).is_some_and(|x| x == *c)).count();
            let (flag_a, flag_b): (FxHashMap<Pk, u8>, FxHashMap<Pk, u8>) = (pa.dip.iter().map(|(w, c)| (*w, sr::Dip::flag_of(c, pa.day))).filter(|x| x.1 > 0).collect(), pb.dip.iter().map(|(w, c)| (*w, sr::Dip::flag_of(c, pb.day))).filter(|x| x.1 > 0).collect());
            println!("dip: wallets A {} B {} | wallets with the same cells {} | flagged for the file's day: A {} B {} | the same flag {}", da.len(), db.len(), same, flag_a.len(), flag_b.len(), flag_a.iter().filter(|(w, f)| flag_b.get(*w) == Some(*f)).count());
            println!("dip_today: A {} B {} | {}", pa.dip_today.len(), pb.dip_today.len(), if pa.dip_today == pb.dip_today { "EQUAL" } else { "differ" });
            let (ca, cb): (FxHashMap<Pk, (u32, bool)>, FxHashMap<Pk, (u32, bool)>) = (pa.creators.iter().map(|x| (x.0, (x.1, x.2))).collect(), pb.creators.iter().map(|x| (x.0, (x.1, x.2))).collect());
            let (same_n, same_all) = (ca.iter().filter(|(k, v)| cb.get(*k).is_some_and(|x| x.0 == v.0)).count(), ca.iter().filter(|(k, v)| cb.get(*k) == Some(*v)).count());
            println!("creators: A {} B {} | the same count {} | the same count and key flag {} | A only {} | B only {}", ca.len(), cb.len(), same_n, same_all, ca.keys().filter(|k| !cb.contains_key(*k)).count(), cb.keys().filter(|k| !ca.contains_key(*k)).count());
            println!("untraded: A {} B {} | {}", pa.untraded.len(), pb.untraded.len(), if pa.untraded == pb.untraded { "EQUAL" } else { "differ" });
            println!("r83: {}", if pa.r83 == pb.r83 { "EQUAL" } else { "differ" });
        }
        "info" => {
            let f = arg(&a, "--preload").expect("--preload FILE");
            let b = std::fs::read(&f).expect("the preload file");
            let t1 = std::time::Instant::now();
            match Preload::from_bytes(&b) {
                Ok(p) => {
                    let ms_parse = t1.elapsed().as_secs_f64() * 1e3;
                    // what the engine does with it: into empty tables + an empty ledger (the first load), then again into the running ones (a hot reload)
                    let (mut tb, mut led) = (Tables::default(), Ledger::default());
                    let t2 = std::time::Instant::now();
                    p.apply_tables(&mut tb, true);
                    let (taken, _) = p.apply_ledger(&mut led, u64::MAX);
                    let ms_first = t2.elapsed().as_secs_f64() * 1e3;
                    let t3 = std::time::Instant::now();
                    p.apply_tables(&mut tb, false);
                    let _ = p.apply_ledger(&mut led, p.slot);
                    let ms_reload = t3.elapsed().as_secs_f64() * 1e3;
                    println!("{f}: OK | {} bytes | made {} ns | slot {} | PKT day {} | t_slot {} | counts {} | days {:?}", b.len(), p.t_ns, p.slot, p.day, p.t_slot, p.counts_json(), p.days);
                    println!("   work: check + parse (Preload::from_bytes) {ms_parse:.1} ms | first load into the tables and the ledger {ms_first:.1} ms ({taken} events, {} wallets flagged as dip buyers for the file's day) | a hot reload into running tables and ledger {ms_reload:.1} ms", tb.dip.flags.len());
                }
                Err(e) => { println!("{f}: REFUSED: {e}"); std::process::exit(1); }
            }
        }
        "seed" => {
            let cache = arg(&a, "--cache").expect("--cache DIR");
            let outp = arg(&a, "--out").expect("--out FILE");
            let warm = argn(&a, "--warm-days", 1);
            let hi = argn(&a, "--hi", u64::MAX);
            let mut rs = tp::runs(&tape, arg(&a, "--from").as_deref(), arg(&a, "--to").as_deref());
            let full_hist = arg(&a, "--from").is_some();
            // without --from: the runs the 3,300,000 slots + warm-up need (a run is about a day)
            if !full_hist { let n = (9 + warm + 3) as usize; rs = rs[rs.len().saturating_sub(n)..].to_vec(); }
            log(format!("seed: runs {} .. {} ({})", rs.first().cloned().unwrap_or_default(), rs.last().cloned().unwrap_or_default(), rs.len()));
            if flag(&a, "--extract") {
                let st = tp::extract(&tape, &cache, &rs, argn(&a, "--workers", 6) as usize, &log);
                log(format!("seed: extract {st:?}"));
            }
            let mut newest = 0u64;
            'f: for r in rs.iter().rev() { for f in tp::files(&tape, r).iter().rev() { if let Ok((t, _, h)) = tp::read_cache(&tp::cache_path(&cache, r, f)) { if !t.is_empty() { newest = h; break 'f; } } } }
            let newest = newest.min(hi);
            let per_day = dl::LOOK_BACK / 7;
            let lo = if full_hist { 0 } else { newest.saturating_sub(dl::KEEP + warm * per_day) };
            let mut tb = Tables { r83: load_r83(&arg(&a, "--r83").unwrap_or_else(|| R83.to_string())), ..Default::default() };
            let mut cr_from = 0u64;
            if let Some(pf) = arg(&a, "--prev") {
                match std::fs::read(&pf).map_err(|e| e.to_string()).and_then(|b| Preload::from_bytes(&b)) {
                    Ok(p) => {
                        tb.cr.m = p.creators.iter().map(|(k, n, key)| (*k, sr::Cr { base: *n, own: Vec::new(), key: *key })).collect();
                        tb.cr.untraded = p.untraded.iter().map(|(m, c, q)| (*m, (*c, *q))).collect();
                        cr_from = p.slot;
                        log(format!("seed: the creator history continues from {pf} (slot {}, {} creators, {} untraded launches)", p.slot, p.creators.len(), p.untraded.len()));
                    }
                    Err(e) => { log(format!("seed: --prev {pf} is REFUSED ({e}): the creator history is what this replay sees")); }
                }
            }
            if cr_from > 0 && cr_from < lo { log(format!("seed: WARNING: --prev was made at slot {cr_from}, before this replay's first slot {lo}: the launches in between are NOT in the creator history (give --from an older run, or a newer --prev)")); }
            if cr_from > newest { log(format!("seed: WARNING: --prev was made at slot {cr_from}, after this replay's newest slot {newest}")); }
            let core = Core::new([0u8; 32], Params::default(), Model::embedded().expect("the embedded model"), tb);
            let mut run = Driver::new(core);
            run.sr.tables.cr.from = cr_from;
            let mut bt = 0f64;
            // the clock: the tape's block time (--knots: the research's slot -> time, for the parity proofs)
            let knots = arg(&a, "--knots").map(|p| Knots::load(&p));
            let fs = Feed { tape: tape.clone(), cache: cache.clone(), runs: rs.clone(), lo, hi: newest }.run(&mut |t| { if t.bt > 0 { bt = t.bt as f64; } run.tx(t, match &knots { Some(k) => k.at(t.slot), None => bt }); run.out.clear(); });
            run.bn.led.advance(newest);
            run.bn.led.prune(newest);
            let p = Preload::make(&run.sr, &run.bn.led, now_ns());
            let bytes = p.to_bytes();
            let tmp = format!("{outp}.new");
            std::fs::write(&tmp, &bytes).expect("write");
            std::fs::rename(&tmp, &outp).expect("rename");
            let back = Preload::from_bytes(&std::fs::read(&outp).unwrap()).expect("the written file loads");
            assert_eq!(back, p, "the file reads back equal");
            let mut bn_note = String::new();
            if let Some(bo) = arg(&a, "--bn-out") {
                let s = run.bn.led.to_json(now_ns());
                let tmp = format!("{bo}.new");
                std::fs::write(&tmp, &s).expect("write");
                std::fs::rename(&tmp, &bo).expect("rename");
                let l = Ledger::from_json(&std::fs::read(&bo).unwrap()).expect("BOUNCER's ledger file loads");
                bn_note = format!(" | BOUNCER's ledger {bo}: {} wallets, {} events, {} bytes", l.wallets(), l.events(), s.len());
            }
            log(format!("seed DONE: {outp} ({} bytes) | slot {} PKT day {} | counts {} | feed {fs:?} | txs {} rows {} creates {} (mayhem {}) | SEER {:?} | creators {} launches {} traded {} | tokens {} wallet states {} | ledger pending (not in the file) {}{bn_note} | {:.0} s",
                bytes.len(), p.slot, p.day, p.counts_json(), run.n_tx, run.n_rows, run.n_creates, run.n_mayhem, run.sr.n, run.sr.tables.cr.m.len(), run.sr.tables.cr.launches, run.sr.tables.cr.traded,
                run.sr.tokens(), run.sr.wallets(), run.bn.led.pend.len(), t0.elapsed().as_secs_f64()));
        }
        "replay" => {
            let cache = arg(&a, "--cache").expect("--cache DIR");
            let outd = arg(&a, "--out").expect("--out DIR");
            std::fs::create_dir_all(&outd).expect("out dir");
            let rs = tp::runs(&tape, arg(&a, "--from").as_deref(), arg(&a, "--to").as_deref());
            let (lo, hi) = (argn(&a, "--lo", 0), argn(&a, "--hi", u64::MAX));
            let (dump_from, dump_to, win_from, ev_from) = (argn(&a, "--dump-from", 0), argn(&a, "--dump-to", u64::MAX), argn(&a, "--win-from", 0), argn(&a, "--events-from", u64::MAX));
            let compact = flag(&a, "--dump-compact");
            let knots = arg(&a, "--knots").map(|p| Knots::load(&p));
            let mut tb = Tables { r83: load_r83(&arg(&a, "--r83").unwrap_or_else(|| R83.to_string())), ..Default::default() };
            if let Some(f) = arg(&a, "--cr-over") {
                let b = std::fs::read(&f).expect("the cr-over file");
                let m: FxHashMap<Pk, u32> = b.chunks_exact(36).map(|c| (c[..32].try_into().unwrap(), u32::from_le_bytes(c[32..36].try_into().unwrap()))).collect();
                log(format!("replay: cr_nprev = the RESEARCH's own values ({} mints; the look-ahead input)", m.len()));
                tb.cr_over = Some(m);
            }
            let mut led0 = Ledger::default();
            let mut pre_note = String::from("none");
            if let Some(f) = arg(&a, "--preload") {
                let p = Preload::from_bytes(&std::fs::read(&f).expect("the preload file")).unwrap_or_else(|e| { eprintln!("the preload {f} is REFUSED: {e}"); std::process::exit(1) });
                p.apply_tables(&mut tb, true);
                let (taken, _) = p.apply_ledger(&mut led0, u64::MAX);
                pre_note = format!("{f}: slot {} day {} counts {} ({taken} events into the ledger)", p.slot, p.day, p.counts_json());
            }
            log(format!("replay: runs {} .. {} ({}), slots {lo}..{hi}, preload {pre_note}, clock {}", rs.first().cloned().unwrap_or_default(), rs.last().cloned().unwrap_or_default(), rs.len(), if knots.is_some() { "the research's knots" } else { "the tape's block time" }));
            let mut core = Core::new([0u8; 32], Params::default(), Model::embedded().expect("the embedded model"), tb);
            core.trace = Some(Vec::new());
            if flag(&a, "--fates") { core.fate = Some(Vec::new()); }
            let mut run = Driver::new(core);
            run.bn.led = led0;
            run.bn.led.log = Some(Vec::new());
            run.timing = flag(&a, "--timing");
            if let Some(f) = arg(&a, "--p7-float") {
                let b = std::fs::read(&f).expect("the gid file");
                let gid: FxHashMap<Pk, u32> = b.chunks_exact(36).map(|c| (c[..32].try_into().unwrap(), u32::from_le_bytes(c[32..36].try_into().unwrap()))).collect();
                log(format!("replay: pl*_mb by the RESEARCH's f32 running sums ({} mint ids)", gid.len()));
                let mut e = P7Emu::default(); e.gid = gid; run.emu = Some(e);
            }
            if let Some(f) = arg(&a, "--extra-events") {
                // records of 85 bytes: slot u64, idx u32, seller 32, mint 32, bits u8, bounce f32, hold i32 (ascending slots)
                let b = std::fs::read(&f).expect("the extra-events file");
                run.extra = b.chunks_exact(85).map(|c| Extra { slot: u64::from_le_bytes(c[..8].try_into().unwrap()), idx: u32::from_le_bytes(c[8..12].try_into().unwrap()), seller: c[12..44].try_into().unwrap(), mint: c[44..76].try_into().unwrap(),
                    ev: dl::Ev { slot: u64::from_le_bytes(c[..8].try_into().unwrap()), fl: c[76], b32: f32::from_le_bytes(c[77..81].try_into().unwrap()), hold: i32::from_le_bytes(c[81..85].try_into().unwrap()) } }).collect();
                assert!(run.extra.iter().zip(run.extra.iter().skip(1)).all(|(x, y)| x.slot <= y.slot), "ascending slots");
                log(format!("replay: {} events of the RESEARCH that the replay does not make are added to the ledger", run.extra.len()));
            }
            let mk = |n: &str, h: &str| { let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(format!("{outd}/{n}")).unwrap()); if !h.is_empty() { writeln!(f, "{h}").unwrap(); } f };
            let mut ff = mk("features.bin", "");
            let mut fw: Vec<_> = sr::TRACKS.iter().map(|n| mk(&format!("windows_{n}.csv"), "mint,wid,dec_slot,dec_idx,armed_slot,end_slot,why,states,last_on,papers,score0,score_max,core_states")).collect();
            let mut fp: Vec<_> = sr::TRACKS.iter().map(|n| mk(&format!("papers_{n}.csv"), "mint,wid,slot,idx,seller,drop,sold_pct,vpre,vpost,seller_n,seller_b,open_slot,st1,st2,lag2,nth,single,cum_drop,sell_drop,sells2,sellers2,sold2,score")).collect();
            let mut fs_: Vec<_> = sr::TRACKS.iter().map(|n| mk(&format!("states_{n}.csv"), "mint,wid,slot,idx,score")).collect();
            let mut ffa = mk("fates.bin", "");
            let mut fe = mk("events.csv", "mint,seller,slot,idx,drop,va,vend,bounced,glued,f3,o3,one,b32,hold");
            let (mut n_dump, mut n_hour_diff, mut n_day_diff, mut last_log) = (0u64, 0u64, 0u64, 0u64);
            // the block time of the clock's slot and of the slot before it
            let (mut bt_cur, mut bt_prev, mut bt_last) = (0f64, 0f64, 0f64);
            let (mut max_tok, mut max_wal) = (0usize, 0usize);
            let wwin = |f: &mut std::io::BufWriter<std::fs::File>, mint: &Pk, w: &sr::SWin, why: &str, slot: u64| {
                writeln!(f, "{},{},{},{},{},{slot},{why},{},{},{},{},{},{}", b58(mint), w.id, w.open_slot, w.open_idx, w.armed_slot, w.states, w.last_on, w.papers, w.x.score0, w.x.score_max, w.x.core_states).unwrap();
            };
            let feed = Feed { tape: tape.clone(), cache: cache.clone(), runs: rs.clone(), lo, hi };
            let fst = feed.run(&mut |t| {
                if t.bt > 0 { bt_last = t.bt as f64; }
                if t.slot > run.clock { bt_prev = bt_cur; bt_cur = bt_last; }
                let time = match &knots { Some(k) => k.at(t.slot), None => bt_last };
                run.tx(t, time);
                // every candidate state
                if let Some(tv) = run.sr.trace.as_mut() {
                    for s in tv.drain(..) {
                        if s.slot < dump_from || s.slot > dump_to { continue; }
                        n_dump += 1;
                        if bt_prev > 0.0 { if sr::pkt_hour(bt_prev) as f32 != s.x[107] { n_hour_diff += 1; } if let Some(k) = &knots { if sr::pkt_day(bt_prev) != sr::pkt_day(k.at(s.slot)) { n_day_diff += 1; } } }
                        ff.write_all(&s.mint).unwrap(); ff.write_all(&s.slot.to_le_bytes()).unwrap(); ff.write_all(&s.idx.to_le_bytes()).unwrap(); ff.write_all(&s.np12.to_le_bytes()).unwrap(); ff.write_all(&s.score.to_le_bytes()).unwrap();
                        if compact { for k in [sr::X_CR_NPREV, 107, 110, 114, 118, 23] { ff.write_all(&s.x[k].to_le_bytes()).unwrap(); } }
                        else { for v in s.x.iter() { ff.write_all(&v.to_le_bytes()).unwrap(); } }
                    }
                }
                if let Some(fv) = run.sr.fate.as_mut() { for (m, c, sl) in fv.drain(..) { ffa.write_all(&m).unwrap(); ffa.write_all(&[c]).unwrap(); ffa.write_all(&sl.to_le_bytes()).unwrap(); } }
                let outs: Vec<Out> = run.out.drain(..).collect();
                for x in outs {
                    match x {
                        Out::Cand { mint, tr, st } => { if let Some(w) = run.sr.open(&mint, tr) { if st.slot >= win_from { writeln!(fs_[tr], "{},{},{},{},{}", b58(&mint), w.id, st.slot, st.idx, st.score).unwrap(); } } }
                        Out::Stay { mint, tr, id, st, .. } => { if st.slot >= win_from { writeln!(fs_[tr], "{},{id},{},{},{}", b58(&mint), st.slot, st.idx, st.score).unwrap(); } }
                        Out::End { mint, tr, win, why, slot } => { if win.open_slot >= win_from { wwin(&mut fw[tr], &mint, &win, why, slot); } }
                        Out::Paper(p) => {
                            if p.slot >= win_from {
                                writeln!(fp[p.tr], "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}", b58(&p.mint), p.w, p.slot, p.idx, b58(&p.seller), p.drop, p.sold_pct, p.vpre, p.vpost, p.seller_n, p.seller_b,
                                    p.open_slot, p.st1, p.st2.map_or(-1, |x| x as i64), p.lag2 as u8, p.nth, p.single as u8, p.cum_drop, p.behind.sell_drop, p.behind.sells2, p.behind.sellers2, p.behind.sold2, p.score).unwrap();
                            }
                        }
                    }
                }
                for (p, fl, b32) in run.events.drain(..) {
                    if p.d.slot < ev_from { continue; }
                    let drop = 1.0 - (p.d.va as f64 / p.d.ta as f64) / p.d.pb;
                    writeln!(fe, "{},{},{},{},{drop},{},{},{},{},{},{},{},{b32},{}", b58(&p.d.mint), b58(&p.d.seller), p.d.slot, p.d.idx, p.d.va, p.vend, fl & 1, (fl >> 1) & 1, (fl >> 2) & 1, (fl >> 3) & 1, (fl >> 4) & 1, p.d.hold).unwrap();
                }
                if run.clock >= last_log + 200_000 {
                    last_log = run.clock;
                    max_tok = max_tok.max(run.sr.tokens()); max_wal = max_wal.max(run.sr.wallets());
                    log(format!("replay: slot {} txs {} | SEER tokens {} wallet states {} | states {} candidates {} dumped {} | ON {:?} windows {:?} | ledger events {} wallets {} | creators {} | dip wallets {} flagged {}", run.clock, run.n_tx,
                        run.sr.tokens(), run.sr.wallets(), run.sr.n.states, run.sr.n.cands, n_dump, run.sr.n.on, run.sr.n.windows, run.bn.led.events(), run.bn.led.wallets(), run.sr.tables.cr.m.len(), run.sr.tables.dip.cells.len(), run.sr.tables.dip.flags.len()));
                }
            });
            for tr in 0..2 {
                let mut o = Vec::new();
                run.sr.end_all(tr, "replay_end", &mut o);
                for x in o { if let Out::End { mint, tr, win, why, slot } = x { if win.open_slot >= win_from { wwin(&mut fw[tr], &mint, &win, why, slot); } } }
            }
            ff.flush().unwrap(); fe.flush().unwrap(); ffa.flush().unwrap();
            for f in fw.iter_mut().chain(fp.iter_mut()).chain(fs_.iter_mut()) { f.flush().unwrap(); }
            // the work of a PKT day roll (the dip flags of a new day from the cells): measured on a copy of the tables at the end
            let mut dcopy = run.sr.tables.dip.clone();
            let tr0 = std::time::Instant::now();
            dcopy.roll(run.sr.tables.days.cur + 1);
            let roll_us = tr0.elapsed().as_secs_f64() * 1e6;
            let stats = serde_json::json!({"feed": format!("{fst:?}"), "extra_events_added": run.n_extra, "day_roll_microseconds": roll_us, "txs": run.n_tx, "rows": run.n_rows, "creates": run.n_creates, "mayhem_creates": run.n_mayhem, "gone": run.n_gone,
                "detector": {"creates": run.det.st.creates, "mayhem": run.det.st.mayhem, "trades": run.det.st.trades, "no_hist": run.det.st.no_hist, "excluded": run.det.st.excluded, "retired": run.det.st.retired},
                "seer": format!("{:?}", run.sr.n), "params": format!("{:?}", run.sr.p), "model": sr::MODEL_TAG,
                "dumped": n_dump, "record_bytes": if compact { 56 + 24 } else { 56 + 4 * NF }, "dump_compact": compact,
                "clock": {"mode": if knots.is_some() { "knots" } else { "block_time" }, "dumped_states_hour_differs_from_block_time": n_hour_diff, "dumped_states_day_differs_from_block_time": n_day_diff},
                "bounds": {"max_tokens_seen": max_tok, "max_wallet_states_seen": max_wal, "tokens_end": run.sr.tokens(), "wallet_states_end": run.sr.wallets()},
                "tables": {"days": format!("{:?}", run.sr.tables.days), "dip_wallets": run.sr.tables.dip.cells.len(), "dip_flagged": run.sr.tables.dip.flags.len(), "dip_buys": run.sr.tables.dip.n_buys,
                    "creators": run.sr.tables.cr.m.len(), "launches": run.sr.tables.cr.launches, "launches_traded": run.sr.tables.cr.traded, "untraded": run.sr.tables.cr.untraded.len(), "cr_ovf": run.sr.tables.cr.ovf, "r83": run.sr.tables.r83.len()},
                "ledger": {"stats": format!("{:?}", run.bn.led.st), "wallets": run.bn.led.wallets(), "events_kept": run.bn.led.events()},
                "p7_float_events": run.emu.as_ref().map(|e| e.events),
                "timing_seer_per_tx": run.h_tx.line(), "timing_seer_per_slot_end": run.h_slot.line(), "timing_bouncer_per_tx": run.h_bn_tx.line(), "timing_bouncer_per_slot_end": run.h_bn_slot.line(),
                "seconds": t0.elapsed().as_secs_f64()});
            std::fs::write(format!("{outd}/stats.json"), serde_json::to_string_pretty(&stats).unwrap()).unwrap();
            log(format!("replay DONE: {stats}"));
        }
        _ => { eprintln!("usage: sr1_replay seed | replay | info | parity (see the head of src/bin/sr1_replay.rs)"); std::process::exit(2); }
    }
}
