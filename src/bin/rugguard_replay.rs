// dip65 RULE A parity replay (offline; reads files, sends nothing, no RPC): the ENGINE's rule A code (arbx::rugguard: the per-mint state,
// the fingerprint groups, A1 / A2, the eviction) over the collector tapes around re-arm windows, one JSON line per window, for the
// compare with the study (~/sniper-studies/sniper-rugguard-1207/data/win_feat.jsonl, out/fills_rugguard.csv;
// /home/it/sniper-handoff/dip65/scratch/compare_a.py).
//
// usage: rugguard_replay --windows W.jsonl --tipmap tipmap.json --out OUT.jsonl [--tapes /data/tapes/collect] [--workers 3]
//        rugguard_replay --floor FILLS.jsonl --tipmap tipmap.json --out OUT.jsonl   (RULE B: the engine's small_floor over the journals' fill
//                                                                              records' cascade.set, one line per fill)
//        rugguard_replay --cost RUN_DIR --tipmap tipmap.json [--chunks N]     (every successful tx of N chunks through the state: ns per
//                                                                              trade, peak mints / wallets: the engine's per-trade cost)
//   W.jsonl: {"run", "w", "mint", "arm_slot", "dumper", "dump_slot"} per re-arm window (the journals' presend_live_arm kind rearm).
//   THE TAPE (ops/collect: run_*/txs/txs_<unix>.jsonl.gz, one JSON line per tx: s, i, err, cup, cul, signers, mints, ev = the tx's
//   "Program data:" strings (the first 12), ixn, tips = [[account, lamports]] = every positive balance change on a tip-map account or one
//   starting "noz"). Read with a `gzip -dc | grep -F` subprocess; the newest chunk of the run still being written (current_run) is skipped.
//   Per window: the chunks from 1 chunk before (dump slot - 300) to 1 chunk after the arm slot; the mint's records sorted by (slot, index).
//   THE SAME CALLS AS THE ENGINE (ps65_rg.rs rg65_exec): a successful tx's CreateEvents (not a mayhem launch) -> Core::create(mint, slot,
//   creator); begin_tx; every TradeEvent -> Core::trade with the tx's fingerprint. The ONE difference: the fingerprint's tip comes from
//   the tape's balance changes (the largest; the study's input), the engine reads top-level System transfers (a CPI tip is invisible).
//   The decision point: every record with slot < arm_slot (the study's), then Core::judge(mint, dumper, Params::default(), true).
use arbx::dip::{create_event_raw, trade_event_raw};
use arbx::rugguard as rg;
use arbx::tx::Pk;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] err: Option<serde::de::IgnoredAny>, #[serde(default)] cup: Option<u64>, #[serde(default)] cul: Option<u32>,
    #[serde(default, borrow)] ev: Vec<&'a str>, #[serde(default, borrow)] ixn: Vec<&'a str>, #[serde(default, borrow)] tips: Vec<(&'a str, i64)>,
}

/// one tape tx as the rule needs it
#[derive(Clone, Debug)]
struct Rec { s: u64, i: u64, ok: bool, mayhem: bool, fp: rg::TxFp, creates: Vec<arbx::dip::CreateEvent>, trades: Vec<arbx::dip::TradeEvent> }

fn b64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let pad = (4 - s.len() % 4) % 4;
    let mut t = s.to_string(); for _ in 0..pad { t.push('='); }
    base64::engine::general_purpose::STANDARD.decode(t).ok()
}
fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| v.try_into().ok()) }
fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }

/// a tape line -> its record (the fingerprint from the tape: cup / cul as recorded, the largest tip of the balance changes, the first on a tie)
fn rec_of(l: &[u8], tm: &rg::TipMap) -> Option<Rec> {
    let x: Line = serde_json::from_slice(l).ok()?;
    let ok = x.err.is_none();
    let mut tip: Option<(rg::Fam, u64)> = None;
    for (a, lam) in &x.tips {
        if *lam <= 0 { continue; }
        let Some(k) = pk_of(a) else { continue };
        let Some(f) = tm.fam(&k) else { continue };
        if tip.is_none_or(|t| *lam as u64 > t.1) { tip = Some((f, *lam as u64)); }
    }
    let (mut creates, mut trades) = (Vec::new(), Vec::new());
    if ok {
        for e in &x.ev {
            let Some(raw) = b64(e) else { continue };
            if let Some(c) = create_event_raw(&raw) { creates.push(c); } else if let Some(t) = trade_event_raw(&raw) { trades.push(t); }
        }
    }
    Some(Rec { s: x.s, i: x.i, ok, mayhem: x.ixn.iter().any(|n| *n == "InitializeMayhemState"), fp: rg::TxFp { cu_price: x.cup, cu_limit: x.cul, tip }, creates, trades })
}

/// a chunk's lines that contain one of `pats` (grep -F), or every line (`pats` empty)
fn read_chunk(p: &Path, pats: &[String], tmp: &Path, mut f: impl FnMut(&[u8])) -> u64 {
    let mut n = 0u64;
    let mut ch = if pats.is_empty() {
        std::process::Command::new("gzip").arg("-dc").arg("--").arg(p).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("gzip")
    } else {
        std::fs::write(tmp, pats.join("\n") + "\n").expect("pattern file");
        std::process::Command::new("sh").arg("-c").arg("gzip -dc -- \"$1\" 2>/dev/null | grep -F -f \"$2\"").arg("sh").arg(p).arg(tmp)
            .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("sh")
    };
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    for l in rd.split(b'\n') { let Ok(l) = l else { break }; n += 1; f(&l); }
    let _ = ch.wait();
    n
}

/// a chunk's first slot (its first line)
fn first_slot(p: &Path) -> Option<u64> {
    let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(p).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut rd = std::io::BufReader::new(ch.stdout.take()?);
    let mut l = String::new();
    let _ = rd.read_line(&mut l);
    let _ = ch.kill(); let _ = ch.wait();
    let v: serde_json::Value = serde_json::from_str(&l).ok()?;
    v["s"].as_u64()
}

/// every tape run: (start slot, its chunks sorted); the newest chunk of the run being written is left out
fn runs(root: &Path) -> Vec<(u64, PathBuf, Vec<PathBuf>)> {
    let cur = std::fs::read_to_string(root.join("current_run")).unwrap_or_default().trim().to_string();
    let mut v = Vec::new();
    for e in std::fs::read_dir(root).expect("tapes").flatten() {
        let d = e.path();
        let name = d.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        if !name.starts_with("run_") || !d.is_dir() { continue; }
        let Some(s0) = std::fs::read_to_string(d.join("run.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|j| j["start_slot"].as_u64()) else { continue };
        let mut ch: Vec<PathBuf> = std::fs::read_dir(d.join("txs")).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".jsonl.gz")).collect()).unwrap_or_default();
        ch.sort();
        if name == cur { ch.pop(); }
        v.push((s0, d, ch));
    }
    v.sort_by_key(|x| x.0);
    v
}

fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let tm = rg::TipMap::from_json(&std::fs::read(arg(&a, "--tipmap").expect("--tipmap FILE")).expect("tip map")).expect("tip map");
    if let Some(run) = arg(&a, "--cost") { cost(Path::new(&run), &tm, arg(&a, "--chunks").map_or(12, |x| x.parse().unwrap())); return; }
    if let Some(f) = arg(&a, "--floor") { floor(&f, &arg(&a, "--out").expect("--out FILE")); return; }
    let root = PathBuf::from(arg(&a, "--tapes").unwrap_or("/data/tapes/collect".into()));
    let workers: usize = arg(&a, "--workers").map_or(3, |x| x.parse().unwrap());
    let wins: Vec<serde_json::Value> = std::fs::read_to_string(arg(&a, "--windows").expect("--windows FILE")).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let outp = arg(&a, "--out").expect("--out FILE");
    let t0 = std::time::Instant::now();
    let rs = runs(&root);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&outp).unwrap());
    // one engine run at a time (bounded memory): its windows, the chunks around them, its mints' records
    let mut by_run: BTreeMap<i64, Vec<serde_json::Value>> = BTreeMap::new();
    for w in wins { by_run.entry(w["run"].as_i64().unwrap_or(-1)).or_default().push(w); }
    let mut n_out = 0usize;
    for (run, ws) in by_run {
        n_out += batch(&rs, &ws, &tm, workers, &mut out, &t0);
        out.flush().unwrap();
        eprintln!("run {run}: {} windows ({:.0} s)", ws.len(), t0.elapsed().as_secs_f64());
    }
    eprintln!("DONE: {n_out} windows judged -> {outp} ({:.0} s)", t0.elapsed().as_secs_f64());
}

/// one batch of windows: the chunk index around them, the chunks read (only the needed mints' own events, only in their slot range: the
/// earliest dump - 400 to the last arm slot), every window judged at its decision point -> windows written
fn batch(rs: &[(u64, PathBuf, Vec<PathBuf>)], wins: &[serde_json::Value], tm: &rg::TipMap, workers: usize, out: &mut impl Write, t0: &std::time::Instant) -> usize {
    let lo = wins.iter().filter_map(|w| w["dump_slot"].as_u64()).min().unwrap_or(0).saturating_sub(5_000);
    let hi = wins.iter().filter_map(|w| w["arm_slot"].as_u64()).max().unwrap_or(0) + 5_000;
    let mut idx: Vec<(u64, PathBuf)> = Vec::new();
    for (k, (s0, _d, ch)) in rs.iter().enumerate() {
        let s1 = rs.get(k + 1).map_or(u64::MAX, |x| x.0);
        if s1 < lo || *s0 > hi { continue; }
        for p in ch {
            // the run dirs overlap a little (a day's tail): a chunk whose first slot is far outside is not read for its slot
            if let Some(s) = first_slot(p) { if s + 20_000 >= lo && s <= hi + 20_000 { idx.push((s, p.clone())); } }
        }
    }
    idx.sort();
    // per mint: its slot range; per chunk: the mints it must give
    let mut range: HashMap<String, (u64, u64)> = HashMap::new();
    let mut need: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for w in wins {
        let (Some(m), Some(ds), Some(as_)) = (w["mint"].as_str(), w["dump_slot"].as_u64(), w["arm_slot"].as_u64()) else { continue };
        let r = range.entry(m.to_string()).or_insert((u64::MAX, 0));
        r.0 = r.0.min(ds.saturating_sub(400)); r.1 = r.1.max(as_);
        let from = ds.saturating_sub(300);
        let i0 = idx.partition_point(|x| x.0 <= from).saturating_sub(2);
        let i1 = (idx.partition_point(|x| x.0 <= as_) + 1).min(idx.len());
        for i in i0..i1 { let v = need.entry(i).or_default(); if !v.iter().any(|x| x == m) { v.push(m.to_string()); } }
    }
    let jobs: Vec<(usize, Vec<String>)> = need.into_iter().collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let recs: std::sync::Mutex<HashMap<String, Vec<Rec>>> = std::sync::Mutex::new(HashMap::new());
    std::thread::scope(|sc| {
        for wk in 0..workers {
            let (jobs, next, recs, idx, range) = (&jobs, &next, &recs, &idx, &range);
            sc.spawn(move || {
                let tmp = std::env::temp_dir().join(format!("rugguard_replay_{}_{wk}.pat", std::process::id()));
                loop {
                    let j = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some((ci, ms)) = jobs.get(j) else { break };
                    let mut got: Vec<(String, Rec)> = Vec::new();
                    read_chunk(&idx[*ci].1, ms, &tmp, |l| {
                        let ms_in: Vec<&String> = ms.iter().filter(|m| memfind(l, m.as_bytes())).collect();
                        if ms_in.is_empty() { return; }
                        let Some(r) = rec_of(l, tm) else { return };
                        for m in ms_in {
                            let (a, b) = range[m];
                            if r.s < a || r.s > b { continue; }
                            let Some(mk) = pk_of(m) else { continue };
                            // this mint's own events only (a multi-mint tx keeps one record per mint)
                            let mut x = Rec { s: r.s, i: r.i, ok: r.ok, mayhem: r.mayhem, fp: r.fp, creates: Vec::new(), trades: Vec::new() };
                            x.creates = r.creates.iter().filter(|c| c.mint == mk).cloned().collect();
                            x.trades = r.trades.iter().filter(|e| e.mint == mk).cloned().collect();
                            if x.creates.is_empty() && x.trades.is_empty() { continue; }
                            got.push((m.clone(), x));
                        }
                    });
                    let mut g = recs.lock().unwrap();
                    for (m, r) in got { g.entry(m).or_default().push(r); }
                }
                let _ = std::fs::remove_file(&tmp);
            });
        }
    });
    let mut recs = recs.into_inner().unwrap();
    eprintln!("  {} windows, {} chunks read, {} mints ({:.0} s)", wins.len(), jobs.len(), recs.len(), t0.elapsed().as_secs_f64());
    // per mint: its records in order, its windows judged at their decision points
    let mut by_mint: BTreeMap<String, Vec<&serde_json::Value>> = BTreeMap::new();
    for w in wins { if let Some(m) = w["mint"].as_str() { by_mint.entry(m.to_string()).or_default().push(w); } }
    let p = rg::Params::default();
    let mut n_out = 0;
    for (m, mut ws) in by_mint {
        let Some(mint) = pk_of(&m) else { continue };
        let mut v = recs.remove(&m).unwrap_or_default();
        v.sort_by_key(|r| (r.s, r.i));
        v.dedup_by_key(|r| (r.s, r.i));
        ws.sort_by_key(|w| w["arm_slot"].as_u64().unwrap_or(0));
        let mut c = rg::Core::new(&[]);
        let mut k = 0usize;
        let mut judge = |c: &rg::Core, w: &serde_json::Value, n_before: usize| {
            let dumper = w["dumper"].as_str().and_then(pk_of).unwrap_or([0u8; 32]);
            let vd = c.judge(&mint, &dumper, &p, true);
            let j = serde_json::json!({"run": w["run"], "w": w["w"], "mint": m, "arm_slot": w["arm_slot"], "dumper": w["dumper"], "cov": vd.cov, "fgn": vd.fgn, "fgp": vd.fgp,
                "key": vd.key.map(|k| k.json()), "dumper_launch": vd.dumper_launch, "a1": vd.a1, "a2": vd.a2, "would_skip": vd.would_skip(), "q": vd.q, "n_wal": vd.n_wal, "recs_before": n_before,
                "cslot": c.m.get(&mint).map(|s| s.cslot), "creator": c.m.get(&mint).map(|s| b58(&s.creator))});
            serde_json::to_writer(&mut *out, &j).unwrap(); out.write_all(b"\n").unwrap();
        };
        for (ri, r) in v.iter().enumerate() {
            while k < ws.len() && r.s >= ws[k]["arm_slot"].as_u64().unwrap_or(0) { judge(&c, ws[k], ri); k += 1; n_out += 1; }
            if !r.ok { continue; }
            if !r.mayhem { for cr in &r.creates { c.create(cr.mint, r.s, cr.creator); } }
            if r.trades.is_empty() { continue; }
            c.begin_tx();
            let fp = r.fp;
            for e in &r.trades { c.trade(&e.mint, &e.user, e.buy, e.tok, r.s, &mut || (fp, true)); }
        }
        while k < ws.len() { judge(&c, ws[k], v.len()); k += 1; n_out += 1; }
    }
    n_out
}

fn memfind(h: &[u8], n: &[u8]) -> bool { !n.is_empty() && h.windows(n.len()).any(|w| w == n) }

/// THE PER-TRADE COST: every successful tx of `chunks` chunks of a tape run (in the file's order) through the engine's state calls
/// (create / begin_tx / trade / the sweep every 32 slots), the time inside them only (the tape's parse excluded)
fn cost(run: &Path, tm: &rg::TipMap, chunks: usize) {
    let mut ch: Vec<PathBuf> = std::fs::read_dir(run.join("txs")).unwrap().flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".jsonl.gz")).collect();
    ch.sort();
    let mut c = rg::Core::new(&[]);
    let (mut ns, mut ntr, mut ntx, mut swept, mut ns_sweep) = (0u128, 0u64, 0u64, 0u64, 0u128);
    let tmp = std::env::temp_dir().join("rugguard_cost.pat");
    for p in ch.iter().take(chunks) {
        let mut v: Vec<Rec> = Vec::new();
        read_chunk(p, &[], &tmp, |l| { if let Some(r) = rec_of(l, tm) { if r.ok && (!r.trades.is_empty() || !r.creates.is_empty()) { v.push(r); } } });
        for r in &v {
            let t = std::time::Instant::now();
            if !r.mayhem { for cr in &r.creates { c.create(cr.mint, r.s, cr.creator); } }
            if !r.trades.is_empty() {
                c.begin_tx();
                let fp = r.fp;
                for e in &r.trades { c.trade(&e.mint, &e.user, e.buy, e.tok, r.s, &mut || (fp, true)); }
            }
            ns += t.elapsed().as_nanos();
            ntr += r.trades.len() as u64; ntx += 1;
            if r.s >= swept + 32 { swept = r.s; let t = std::time::Instant::now(); c.sweep(r.s, &|_| false); ns_sweep += t.elapsed().as_nanos(); }
        }
        eprintln!("{}: txs {ntx} trades {ntr} | {:.1} ns per trade ({:.1} per tx) | mints {} wallets {} (peak {} / {}) | sweeps {:.1} ms total",
            p.display(), ns as f64 / ntr.max(1) as f64, ns as f64 / ntx.max(1) as f64, c.mints(), c.wallets(), c.c.peak_mints, c.c.peak_wallets, ns_sweep as f64 / 1e6);
    }
    println!("{}", serde_json::json!({"run": run.display().to_string(), "chunks": chunks.min(ch.len()), "txs": ntx, "trades": ntr, "ns_per_trade": ns as f64 / ntr.max(1) as f64,
        "ns_per_tx": ns as f64 / ntx.max(1) as f64, "sweep_ms": ns_sweep as f64 / 1e6, "peak_mints": c.c.peak_mints, "peak_wallets": c.c.peak_wallets, "tracked_trades": c.c.tracked_trades,
        "first_buys": c.c.first_buys, "evicted": c.c.evicted}));
}

/// RULE B over the journals' fill records ({run, w, kind, slot, idx, has_cascade, cascade_set}): the engine's small_floor
fn floor(inp: &str, outp: &str) {
    let mut out = std::io::BufWriter::new(std::fs::File::create(outp).unwrap());
    let (mut n, mut ab) = (0u64, 0u64);
    for l in std::fs::read_to_string(inp).unwrap().lines() {
        let Ok(d) = serde_json::from_str::<serde_json::Value>(l) else { continue };
        let sf = rg::small_floor(&d["cascade_set"]);
        let has = sf.is_some_and(|x| x.0 > 0 || d["cascade_set"].as_array().is_some_and(|a| !a.is_empty()));
        let (nf, below) = sf.unwrap_or((0, 0));
        let w = below >= rg::B_MIN_BELOW;
        n += 1; ab += w as u64;
        serde_json::to_writer(&mut out, &serde_json::json!({"run": d["run"], "w": d["w"], "kind": d["kind"], "slot": d["slot"], "idx": d["idx"], "has_cascade": d["has_cascade"],
            "has_set": has, "n": nf, "below": below, "would_abort": w})).unwrap();
        out.write_all(b"\n").unwrap();
    }
    eprintln!("RULE B: {n} fills, would_abort {ab} -> {outp}");
}
