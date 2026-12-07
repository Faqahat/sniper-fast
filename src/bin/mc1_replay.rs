// =====================================================================================================================
// dip68 mc1_replay: THE ENGINE'S MC1 CORE (arbx::mc1::Core, the calls the engine makes: create at the create, trade per TradeEvent, clock when
// the executed feed enters a slot) over a study compact tape day (t_*.npy; rows in GLOBAL chain order: slot, tx index, event order), with the
// day's recorder launches.jsonl (creates: slot, creator, user, payer, uri, name, the create's first instruction, Mayhem) and the preload
// (mc1_preload_DD.json: launch counts before the day, the dumper ledger). -> the windows and the paper rows, compared with the study's
// windows (mc1ref/windows_thr070_DD.jsonl) and paper (paper_thr070_DD.jsonl).
// Keys are the tape's h64 (the first 8 bytes of a public key); full keys from launches / the preload are cut to them (users / creators /
// payers / ledger). `--venue1`: also feed the PumpSwap rows (the study's tape has them; the live engine's pump feed does not).
// =====================================================================================================================
use arbx::mc1::{self, Core, Hist, LaunchIn, Model, Out, Params, Row};
use std::collections::HashMap;
use std::io::{BufRead, Write};

type Pk = [u8; 32];
fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }
fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| v.try_into().ok()) }
fn h64(p: &Pk) -> u64 { u64::from_le_bytes(p[..8].try_into().unwrap()) }
fn cut(p: &Pk) -> Pk { let mut k = [0u8; 32]; k[..8].copy_from_slice(&p[..8]); k }
fn of_h(h: u64) -> Pk { let mut k = [0u8; 32]; k[..8].copy_from_slice(&h.to_le_bytes()); k }

/// a .npy file's raw little-endian payload after its header (1-D)
fn npy(path: &str) -> Vec<u8> {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(&b[..6], b"\x93NUMPY");
    let (hl, off) = if b[6] == 1 { (u16::from_le_bytes([b[8], b[9]]) as usize, 10) } else { (u32::from_le_bytes([b[8], b[9], b[10], b[11]]) as usize, 12) };
    b[off + hl..].to_vec()
}
fn col<T: Copy>(dir: &str, name: &str, sz: usize, f: impl Fn(&[u8]) -> T) -> Vec<T> { npy(&format!("{dir}/t_{name}.npy")).chunks_exact(sz).map(f).collect() }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = arg(&a, "--tape").expect("--tape DIR (compact t_*.npy)");
    let launches: Vec<String> = arg(&a, "--launches").expect("--launches run.jsonl[,prev.jsonl]").split(',').map(String::from).collect();
    let pre = arg(&a, "--preload").expect("--preload mc1_preload_DD.json");
    let thr: f64 = arg(&a, "--thr").map_or(0.7, |x| x.parse().unwrap());
    let outp = arg(&a, "--out").expect("--out PREFIX");
    let venue1 = a.iter().any(|x| x == "--venue1");
    let t0 = std::time::Instant::now();
    let mut hist = Hist::from_json(&std::fs::read(&pre).unwrap()).unwrap();
    for m in [&mut hist.creator, &mut hist.payer, &mut hist.ledger] { let v: Vec<(Pk, u32)> = m.drain().collect(); for (k, n) in v { *m.entry(cut(&k)).or_default() += n; } }
    eprintln!("preload: {} creators, {} payers, {} ledger wallets, cutoff {} ({:.1} s)", hist.creator.len(), hist.payer.len(), hist.ledger.len(), hist.cutoff_slot, t0.elapsed().as_secs_f64());
    let ours = pk_of("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x").unwrap();
    let mut core = Core::new(Model::embedded(), hist, Params { thr, ..Params::default() }, cut(&ours));
    core.excl = [cut(&pk_of(mc1::MCMC).unwrap()), cut(&ours)];
    core.tape_ubal = true;
    // the creates: the run's first record per mint (age from it), Mayhem from the run + the previous run; token features only for a successful one
    let mut may: std::collections::HashSet<u64> = std::collections::HashSet::new();
    let mut first: HashMap<u64, serde_json::Value> = HashMap::new();
    let mut ok_rec: HashMap<u64, serde_json::Value> = HashMap::new();
    for (fi, f) in launches.iter().enumerate() {
        for l in std::io::BufReader::new(std::fs::File::open(f).unwrap()).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
            let Some(m) = v["mint"].as_str().and_then(pk_of) else { continue };
            let h = h64(&m);
            if v["ixn"].as_array().is_some_and(|x| x.iter().any(|n| n == "InitializeMayhemState")) { may.insert(h); }
            if fi == 0 { first.entry(h).or_insert_with(|| v.clone()); if v["err"].is_null() { ok_rec.entry(h).or_insert(v); } }
        }
    }
    // creates in slot order: (slot, mint, launch, tf)
    let mut cr: Vec<(u64, Pk, LaunchIn, bool)> = Vec::new();
    let mut mint_of: HashMap<u64, Pk> = HashMap::new();
    for (h, v) in &first {
        let m = pk_of(v["mint"].as_str().unwrap()).unwrap();
        mint_of.insert(*h, m);
        let g = |k: &str| v[k].as_str().and_then(pk_of).map(|p| cut(&p));
        let user = g("user").unwrap_or([0; 32]);
        let creator = g("creator").unwrap_or(user);
        let payer = g("payer").unwrap_or(user);
        let okv = ok_rec.get(h);
        let l = LaunchIn { slot: v["slot"].as_u64().unwrap_or(0), creator, user, payer, uri: okv.and_then(|x| x["uri"].as_str()).unwrap_or("").to_string(),
            name: okv.and_then(|x| x["name"].as_str()).unwrap_or("").to_string(), route_v2: okv.is_some_and(|x| x["ixn"][0] == "CreateV2"), mayhem: may.contains(h) };
        cr.push((l.slot, m, l, v["err"].is_null()));
    }
    cr.sort_by_key(|c| c.0);
    eprintln!("launches: {} mints ({} Mayhem) ({:.1} s)", cr.len(), may.len(), t0.elapsed().as_secs_f64());
    // the tape's rows in global chain order
    let mint: Vec<u64> = col(&dir, "mint", 8, |b| u64::from_le_bytes(b.try_into().unwrap()));
    let user: Vec<u64> = col(&dir, "user", 8, |b| u64::from_le_bytes(b.try_into().unwrap()));
    let s: Vec<i32> = col(&dir, "s", 4, |b| i32::from_le_bytes(b.try_into().unwrap()));
    let i: Vec<i32> = col(&dir, "i", 4, |b| i32::from_le_bytes(b.try_into().unwrap()));
    let buy: Vec<bool> = col(&dir, "buy", 1, |b| b[0] != 0);
    let ven: Vec<u8> = col(&dir, "venue", 1, |b| b[0]);
    let f32c = |n: &str| -> Vec<f32> { col(&dir, n, 4, |b| f32::from_le_bytes(b.try_into().unwrap())) };
    let (amt, tok, qr, br, ubal) = (f32c("amt"), f32c("tok"), f32c("qr"), f32c("br"), f32c("ubal"));
    let n = mint.len();
    let mut ord: Vec<u32> = (0..n as u32).collect();
    ord.sort_by_key(|&k| (s[k as usize], i[k as usize], k));
    eprintln!("tape: {n} rows ({:.1} s)", t0.elapsed().as_secs_f64());
    // the first row of each mint must be venue 0 (else the study skips the mint)
    let mut first_v: HashMap<u64, u8> = HashMap::new();
    for k in 0..n { first_v.entry(mint[k]).or_insert(ven[k]); }
    let mut wout = std::io::BufWriter::new(std::fs::File::create(format!("{outp}_windows.jsonl")).unwrap());
    let mut pout = std::io::BufWriter::new(std::fs::File::create(format!("{outp}_paper.jsonl")).unwrap());
    let mut wins: HashMap<(Pk, u64), (u64, u64, Vec<u64>, f64)> = HashMap::new();
    let mut out = Vec::new();
    let mut ci = 0usize;
    let mut cur: i64 = -1;
    let mut fout = std::io::BufWriter::new(std::fs::File::create(format!("{outp}_fires.jsonl")).unwrap());
    let mut flush = |out: &mut Vec<Out>, wins: &mut HashMap<(Pk, u64), (u64, u64, Vec<u64>, f64)>, pout: &mut std::io::BufWriter<std::fs::File>| {
        for o in out.drain(..) {
            match o {
                Out::Arm { mint, w, .. } => { let e = wins.entry((mint, w.id)).or_insert((w.lo, w.hi, Vec::new(), 0.0)); e.1 = w.hi; e.3 = w.max_score; }
                Out::Row { mint, slot, fire: true, .. } => { writeln!(fout, "{}", serde_json::json!({"mint": bs58::encode(mint).into_string(), "slot": slot})).unwrap(); }
                Out::Paper(p) => { writeln!(pout, "{}", serde_json::json!({"mint": bs58::encode(p.mint).into_string(), "w": p.w, "s": p.s, "i": p.i, "amt": p.amt, "vdrop": p.vdrop,
                    "fills": p.fills, "gross": p.gross, "size": p.size_mean})).unwrap(); }
                _ => {}
            }
        }
    };
    for &k in &ord {
        let k = k as usize;
        let sl = s[k] as i64;
        if sl != cur {
            // the feed enters slot sl: the creates up to it, then the clock
            while ci < cr.len() && cr[ci].0 as i64 <= sl {
                let (_, m, l, ok) = cr[ci].clone();
                core.create(m, l);
                if !ok { core.untf(&m); }
                ci += 1;
            }
            core.clock(sl as u64, &mut out);
            flush(&mut out, &mut wins, &mut pout);
            cur = sl;
        }
        if ven[k] != 0 && !venue1 { continue; }
        if first_v.get(&mint[k]) != Some(&0) { continue; }
        let Some(m) = mint_of.get(&mint[k]) else { continue };
        let r = Row { user: of_h(user[k]), s: s[k] as u64, i: i[k] as u64, j: k as u32, buy: buy[k], amt: amt[k], tok: tok[k], qr: qr[k], br: br[k], ubal: ubal[k], tok_unrounded: tok[k] as f64 };
        core.trade(m, r);
    }
    core.clock(u64::MAX - 10, &mut out);
    flush(&mut out, &mut wins, &mut pout);
    let mut v: Vec<_> = wins.into_iter().collect();
    v.sort_by_key(|(k, x)| (x.0, k.1));
    for ((m, id), (lo, hi, fires, ms)) in &v { writeln!(wout, "{}", serde_json::json!({"mint": bs58::encode(m).into_string(), "id": id, "start": lo, "end": hi, "fires": fires, "max_score": ms})).unwrap(); }
    wout.flush().unwrap(); pout.flush().unwrap(); drop(flush); fout.flush().unwrap();
    eprintln!("DONE: rows {} gate {} fires {} windows {} papers {} ({:.1} s)", core.n_rows, core.n_ok, core.n_fires, core.n_windows, core.n_papers, t0.elapsed().as_secs_f64());
}
