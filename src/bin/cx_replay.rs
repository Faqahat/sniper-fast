// =====================================================================================================================
// dip68 cx_replay: CROWDEXIT's parity on recorded fills. For every T2 / re-arm fill of a journal (extract: scratch extract_fills.py ->
// one JSON line per fill: run, w, kind, mint, slot, idx, trig_wallet, trig_pos, bd = the study's BD flag), the recorder tape of that
// mint (/data/tapes/collect/run_*/txs/*.jsonl.gz, read with `gzip -dc | grep -F`, the needed mints only, the slot range [fill - lookback,
// fill]) is fed in chain order through THE ENGINE'S OWN BOOK (arbx::ps43_book::TBook: the create, every tx's post token balances "tb")
// and THE ENGINE'S OWN RULE (arbx::crowdexit::select / verdict): the set at the signing proxy S = the end of slot fill-1 (or the
// trigger's position when later: the study's), the verdict just before our buy. -> one JSON line per fill + the agreement with BD.
// The engine's live book also has the RPC snapshot at the arm (not on the tape): holders that never traded in the range are missing here.
// =====================================================================================================================
use arbx::crowdexit as cxr;
use arbx::ps43_book::TBook;
use arbx::dip::create_event_raw;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

type Pk = [u8; 32];
fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| v.try_into().ok()) }
fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }

/// one tape record of a needed mint: (slot, index, the mint's post balances (owner, amount), the curve if it is the mint's create)
struct R { s: u64, i: u64, tb: Vec<(Pk, u64)>, create: Option<Pk> }

fn read_chunk(p: &Path, pat_file: &Path, mut f: impl FnMut(&[u8])) {
    let mut ch = std::process::Command::new("sh").arg("-c").arg("gzip -dc -- \"$1\" 2>/dev/null | grep -F -f \"$2\"").arg("sh").arg(p).arg(pat_file)
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("sh");
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    for l in rd.split(b'\n') { let Ok(l) = l else { break }; f(&l); }
    let _ = ch.wait();
}
fn first_slot(p: &Path) -> Option<u64> {
    let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(p).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut rd = std::io::BufReader::new(ch.stdout.take()?);
    let mut l = String::new();
    let _ = rd.read_line(&mut l);
    let _ = ch.kill(); let _ = ch.wait();
    serde_json::from_str::<serde_json::Value>(&l).ok()?["s"].as_u64()
}
fn b64(s: &str) -> Option<Vec<u8>> { use base64::Engine as _; base64::engine::general_purpose::STANDARD.decode(s).ok() }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fills: Vec<serde_json::Value> = std::fs::read_to_string(arg(&a, "--fills").expect("--fills FILE")).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let root = PathBuf::from(arg(&a, "--tapes").unwrap_or("/data/tapes/collect".into()));
    let look: u64 = arg(&a, "--lookback").map_or(9_000, |x| x.parse().unwrap());
    let outp = arg(&a, "--out").expect("--out FILE");
    let tmp = PathBuf::from(arg(&a, "--tmp").expect("--tmp DIR"));
    let p = cxr::Params::default();
    let ours = [pk_of("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x").unwrap(), pk_of("EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR").unwrap()];
    let t0 = std::time::Instant::now();
    // the chunks and their first slots (every run; the newest chunk of the run being written left out)
    let cur = std::fs::read_to_string(root.join("current_run")).unwrap_or_default().trim().to_string();
    let mut chunks: Vec<(u64, PathBuf)> = Vec::new();
    for e in std::fs::read_dir(&root).expect("tapes").flatten() {
        let d = e.path();
        let name = d.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        if !name.starts_with("run_2026120") || !d.is_dir() { continue; }
        let mut ch: Vec<PathBuf> = std::fs::read_dir(d.join("txs")).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".jsonl.gz")).collect()).unwrap_or_default();
        ch.sort();
        if name == cur { ch.pop(); }
        for c in ch { chunks.push((0, c)); }
    }
    // only the chunks of the needed days: first slots read lazily for chunks whose run could matter
    let lo_all = fills.iter().filter_map(|f| f["slot"].as_u64()).min().unwrap_or(0).saturating_sub(look);
    let hi_all = fills.iter().filter_map(|f| f["slot"].as_u64()).max().unwrap_or(0);
    let mut keep: Vec<(u64, PathBuf)> = Vec::new();
    for (_, c) in &chunks {
        // a run's chunk names carry the unix time; read its first slot
        if let Some(s) = first_slot(c) { keep.push((s, c.clone())); }
    }
    keep.sort();
    // a chunk covers [its first slot, the next chunk's first slot)
    let mut cov: Vec<(u64, u64, PathBuf)> = Vec::new();
    for k in 0..keep.len() { let hi = keep.get(k + 1).map_or(u64::MAX, |x| x.0); cov.push((keep[k].0, hi, keep[k].1.clone())); }
    cov.retain(|c| c.1 >= lo_all && c.0 <= hi_all + 2);
    eprintln!("{} fills, {} chunks in [{lo_all}, {hi_all}] ({:.0} s)", fills.len(), cov.len(), t0.elapsed().as_secs_f64());
    // per chunk: the mints whose range it overlaps
    let mut need: Vec<(Pk, u64, u64)> = Vec::new();
    for f in &fills { if let (Some(m), Some(s)) = (f["mint"].as_str().and_then(pk_of), f["slot"].as_u64()) { need.push((m, s.saturating_sub(look), s + 1)); } }
    let mut recs: HashMap<Pk, BTreeMap<(u64, u64), R>> = HashMap::new();
    std::fs::create_dir_all(&tmp).unwrap();
    for (ci, (c0, c1, path)) in cov.iter().enumerate() {
        let ms: HashSet<Pk> = need.iter().filter(|n| n.1 < *c1 && n.2 >= *c0).map(|n| n.0).collect();
        if ms.is_empty() { continue; }
        let pf = tmp.join("pats.txt");
        std::fs::write(&pf, ms.iter().map(b58).collect::<Vec<_>>().join("\n") + "\n").unwrap();
        read_chunk(path, &pf, |l| {
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(l) else { return };
            if !v["err"].is_null() { return; }
            let (Some(s), Some(i)) = (v["s"].as_u64(), v["i"].as_u64()) else { return };
            let mut by: HashMap<Pk, R> = HashMap::new();
            for t in v["tb"].as_array().into_iter().flatten() {
                let (Some(m), Some(o), Some(am)) = (t[0].as_str().and_then(pk_of), t[1].as_str().and_then(pk_of), t[3].as_u64()) else { continue };
                if !ms.contains(&m) { continue; }
                by.entry(m).or_insert_with(|| R { s, i, tb: Vec::new(), create: None }).tb.push((o, am));
            }
            for e in v["ev"].as_array().into_iter().flatten() {
                if let Some(c) = e.as_str().and_then(b64).and_then(|r| create_event_raw(&r)) {
                    if ms.contains(&c.mint) { by.entry(c.mint).or_insert_with(|| R { s, i, tb: Vec::new(), create: None }).create = Some(c.bonding_curve); }
                }
            }
            for (m, r) in by { recs.entry(m).or_default().insert((s, i), r); }
        });
        if ci % 20 == 0 { eprintln!("chunk {ci}/{} ({:.0} s)", cov.len(), t0.elapsed().as_secs_f64()); }
    }
    // per fill: the engine's book in chain order, the set at S, the verdict before our buy
    let mut out = std::io::BufWriter::new(std::fs::File::create(&outp).unwrap());
    let (mut n, mut eq, mut both1, mut only_eng, mut only_study, mut noref) = (0, 0, 0, 0, 0, 0);
    for f in &fills {
        let (Some(m), Some(fs), Some(fi)) = (f["mint"].as_str().and_then(pk_of), f["slot"].as_u64(), f["idx"].as_u64()) else { continue };
        let trig = f["trig_wallet"].as_str().and_then(pk_of);
        let tp = (f["trig_pos"][0].as_u64().unwrap_or(0), f["trig_pos"][1].as_u64().unwrap_or(0));
        let s_pt = std::cmp::max((fs - 1, u64::MAX), tp);
        let mut b = TBook::new();
        let mut set: Option<Vec<cxr::Member>> = None;
        let mut created = false;
        let rs = recs.get(&m);
        let mut n_rec = 0usize;
        for (k, r) in rs.into_iter().flatten() {
            if *k >= (fs, fi) { break; }
            if *k > s_pt && set.is_none() { set = Some(cxr::select(&b.top_holders(&m, cxr::SCAN), &ours, trig.as_ref(), &p)); }
            if let Some(c) = r.create { b.create(m, r.s, c); created = true; }
            if !created { b.create(m, r.s, [0u8; 32]); created = true; }
            for (o, am) in &r.tb { b.post(&arbx::feeds::TokBal { mint: m, owner: *o, acct: *o, amount: *am }, r.s); }
            n_rec += 1;
        }
        let set = set.unwrap_or_else(|| cxr::select(&b.top_holders(&m, cxr::SCAN), &ours, trig.as_ref(), &p));
        let now = |w: &Pk| b.true_balance(&m, w).unwrap_or(0);
        let (sn, below, ab) = cxr::verdict(&set, now, &p);
        let bd = f["bd"].as_array().and_then(|v| v.first()).and_then(|x| x.as_i64());
        let scored = f["bd_scored"].as_array().and_then(|v| v.first()).and_then(|x| x.as_i64()) == Some(1);
        n += 1;
        match bd {
            None => noref += 1,
            Some(x) => { let s1 = x == 1; if s1 == ab { eq += 1; if ab { both1 += 1; } } else if ab { only_eng += 1; } else { only_study += 1; } }
        }
        writeln!(out, "{}", serde_json::json!({"run": f["run"], "w": f["w"], "kind": f["kind"], "mint": f["mint"], "slot": fs, "idx": fi, "recs": n_rec, "created": created,
            "n": sn, "below": below, "would_abort": ab, "bd": bd, "bd_scored": scored, "set": cxr::set_json(&set, now)})).unwrap();
    }
    out.flush().unwrap();
    let with = n - noref;
    eprintln!("DONE {n} fills ({noref} without a study row): engine == study BD on {eq} / {with} ({:.1}%); both abort {both1}; engine only {only_eng}; study only {only_study} ({:.0} s)",
        100.0 * eq as f64 / with.max(1) as f64, t0.elapsed().as_secs_f64());
}
