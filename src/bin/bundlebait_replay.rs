// dip89 BUNDLEBAIT parity replay (offline; reads files, sends nothing, no RPC): the ENGINE's code (arbx::bundlebait: the per-mint
// create-slot state, the launch run, rule A, rule B) over rows pulled from the collector tapes, one JSON line per re-arm window, for the
// compare with the study's verdicts (~/sniper-data/baitfilter-1222/ra_windows_rules.csv, columns J and M4E).
//
// usage: bundlebait_replay --rows DIR --windows W.jsonl --out OUT.jsonl [--pct 8.0]
//   DIR/*.jsonl.gz: one JSON line per SUCCESSFUL tape tx on a window's mint, block order inside a file (the pull:
//     ~/sniper-data/dip89-build/pull.py): {"m": [mints], "s": slot, "i": block index, "fee", "cup", "cul", "sg": [signers], "mh": 0 | 1,
//     "ev": [the tx's pump Create / Trade "Program data:" strings, base64]}. Files overlap (the tape days do): a (slot, index) is fed once.
//   W.jsonl: {"run", "w", "mint", "seller", "holder", "holder_pct"} per window (the journals' presend_live_arm kind rearm:
//     dump.seller, holders[0].w, holders[0].pct).
//   THE SAME CALLS AS THE ENGINE (ps89_bb.rs bb89_exec): a successful tx's CreateEvents (not a mayhem launch) -> Core::create(mint, slot,
//   index, creator, user, the tx's first signer); every TradeEvent -> Core::trade(mint, slot, index, first signer, user, buy, (fee, cup,
//   cul)). The events are decoded by the engine's own decoders. The state keeps create-slot events only, so the verdict after the whole
//   tape = the verdict at the arm (an arm is >= 3 slots after its dump). No sweep here (every mint stays).
use arbx::bundlebait as bb;
use arbx::dip::{create_event_raw, trade_event_raw};
use arbx::tx::Pk;
use std::collections::HashSet;
use std::io::{BufRead, Write};

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] fee: Option<u64>, #[serde(default)] cup: Option<u64>, #[serde(default)] cul: Option<u32>,
    #[serde(default, borrow)] sg: Vec<&'a str>, #[serde(default)] mh: u8, #[serde(default, borrow)] ev: Vec<&'a str>,
}

fn b64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let pad = (4 - s.len() % 4) % 4;
    let mut t = s.to_string(); for _ in 0..pad { t.push('='); }
    base64::engine::general_purpose::STANDARD.decode(t).ok()
}
fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| v.try_into().ok()) }
fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
fn arg(a: &[String], k: &str) -> Option<String> { a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned() }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = arg(&a, "--rows").expect("--rows DIR");
    let wins: Vec<serde_json::Value> = std::fs::read_to_string(arg(&a, "--windows").expect("--windows FILE")).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let outp = arg(&a, "--out").expect("--out FILE");
    let thr: f64 = arg(&a, "--pct").map_or(bb::B_PCT_DEF, |x| x.parse().unwrap());
    let want: HashSet<Pk> = wins.iter().filter_map(|w| w["mint"].as_str().and_then(pk_of)).collect();
    let t0 = std::time::Instant::now();
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).expect("rows dir").flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".jsonl.gz")).collect();
    files.sort();
    let mut core = bb::Core::default();
    // a create-slot (mint, index) fed once (the tape days overlap); the create's own (mint) too
    let mut seen: HashSet<(Pk, u64)> = HashSet::new();
    let (mut n_rows, mut n_ev, mut n_dup, mut n_nofee) = (0u64, 0u64, 0u64, 0u64);
    for f in &files {
        let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(f).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("gzip");
        let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
        for l in rd.split(b'\n') {
            let Ok(l) = l else { break };
            let Ok(x) = serde_json::from_slice::<Line>(&l) else { continue };
            n_rows += 1;
            let Some(payer) = x.sg.first().and_then(|s| pk_of(s)) else { continue };
            if x.fee.is_none() { n_nofee += 1; }
            let fee = bb::Fee { fee: x.fee.unwrap_or(0), cup: x.cup, cul: x.cul };
            let (mut creates, mut trades) = (Vec::new(), Vec::new());
            for e in &x.ev {
                let Some(raw) = b64(e) else { continue };
                if let Some(c) = create_event_raw(&raw) { creates.push(c); } else if let Some(t) = trade_event_raw(&raw) { trades.push(t); }
            }
            if x.mh == 0 { for c in &creates { if want.contains(&c.mint) { core.create(c.mint, x.s, x.i, c.creator, c.user, payer); } } }
            // one decision per (mint, tx): a tx seen again in an overlapping file is not fed twice
            let mut fed: Vec<Pk> = Vec::new();
            for e in &trades {
                let Some(m) = core.m.get(&e.mint) else { continue };
                if m.cslot != x.s { continue; }
                if !fed.contains(&e.mint) {
                    if !seen.insert((e.mint, x.i)) { n_dup += 1; continue; }
                    fed.push(e.mint);
                }
                n_ev += 1;
                core.trade(&e.mint, x.s, x.i, &payer, &e.user, e.buy, &|| fee);
            }
        }
        let _ = ch.wait();
        eprintln!("{}: rows {n_rows} create-slot events {n_ev} mints {} ({:.0} s)", f.file_name().unwrap().to_string_lossy(), core.mints(), t0.elapsed().as_secs_f64());
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(&outp).unwrap());
    let mut n = 0usize;
    for w in &wins {
        let (Some(mint), Some(seller)) = (w["mint"].as_str().and_then(pk_of), w["seller"].as_str().and_then(pk_of)) else { continue };
        let holder = w["holder"].as_str().and_then(pk_of);
        let va = core.judge_a(&mint, &seller, holder.as_ref());
        let vb = core.judge_b_pct(&mint, &seller, w["holder_pct"].as_f64(), thr);
        let st = core.m.get(&mint);
        let run: Vec<serde_json::Value> = st.map(|m| m.run().iter().map(|r| serde_json::json!([b58(&r.0), r.1.json()])).collect()).unwrap_or_default();
        let j = serde_json::json!({"run": w["run"], "w": w["w"], "mint": w["mint"], "a": va.json("log"), "b": vb.json("log"), "cslot": st.map(|m| m.cslot), "cidx": st.map(|m| m.cidx),
            "cs_n": st.map(|m| m.cs.len()), "runw": run});
        writeln!(out, "{j}").unwrap();
        n += 1;
    }
    out.flush().unwrap();
    eprintln!("DONE: {n} windows judged -> {outp} | rows {n_rows}, create-slot events fed {n_ev}, repeated txs skipped {n_dup}, rows without a fee {n_nofee}, mints tracked {} of {} wanted, overflowed {} ({:.0} s)",
        core.mints(), want.len(), core.c.ovf_mints, t0.elapsed().as_secs_f64());
}
