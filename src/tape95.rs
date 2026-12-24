// dip95: THE COLLECTOR TAPE as the pool arm's transactions, for the offline tools and tests only (the engine never reads it). One tape line =
// one tx of a block that names a token launched during the run ("s" slot, "i" block index, "err", "signers", "mints" = the tracked tokens it
// names, "progs", "ev" = its events). Each line becomes the update a provider would send (feeds/grpc_pool.rs `synth`) and goes through the
// engine's own decoder (`pool_tx`). NOT on the tape: a tx's account list (only its tracked tokens), so whether it names PumpSwap is not known.
use crate::feeds::grpc::pool::{pool_tx, synth};
use crate::pool::PTx;
use crate::tape90::pk_of;
use crate::tx::Pk;
use base64::Engine as _;
use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::io::BufRead;

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] bt: u64, #[serde(default)] err: Option<serde_json::Value>, #[serde(default)] fee: u64,
    #[serde(default, borrow)] signers: Vec<Cow<'a, str>>, #[serde(default, borrow)] mints: Vec<Cow<'a, str>>, #[serde(default, borrow)] progs: Vec<Cow<'a, str>>, #[serde(default, borrow)] ev: Vec<Cow<'a, str>>,
}
/// one tape tx: the pool stream's view, and what the engine's pump stream says of it (launches, curve trades per token)
pub struct Row { pub tx: PTx, pub bt: u64, pub launches: Vec<Pk>, pub curve: Vec<Pk>, pub pamm: bool, pub prog: Option<Pk> }
#[derive(Clone, Copy, Debug, Default)]
pub struct St { pub files: u64, pub lines: u64, pub bad: u64, pub t_first: u64, pub t_last: u64 }

const PUMP: &str = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P";
const PAMM: &str = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";

/// the run's files in time order
pub fn files(run_dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(run_dir.join("txs")).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".jsonl.gz")).collect()).unwrap_or_default();
    v.sort();
    v
}
/// one file's txs in order (a gzip pipe; the tape is only read)
pub fn scan(f: &std::path::Path) -> (Vec<Row>, St) {
    let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(f).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("gzip");
    let mut rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    let (mut out, mut st, mut memo) = (Vec::new(), St { files: 1, ..Default::default() }, FxHashMap::default());
    let mut l = Vec::with_capacity(1 << 14);
    loop {
        l.clear();
        match rd.read_until(b'\n', &mut l) { Ok(0) | Err(_) => break, Ok(_) => {} }
        st.lines += 1;
        match line(&l, &mut memo) { Some(r) => { if st.t_first == 0 { st.t_first = r.bt; } st.t_last = r.bt; out.push(r); } None => st.bad += 1 }
    }
    let _ = ch.wait();
    (out, st)
}
/// one line (`memo`: base58 -> key, the same tokens and wallets come again and again)
pub fn line(l: &[u8], memo: &mut FxHashMap<String, Option<Pk>>) -> Option<Row> {
    let x: Line = serde_json::from_slice(l).ok()?;
    if memo.len() > 400_000 { memo.clear(); }
    let mut key = |s: &str| -> Option<Pk> { if let Some(k) = memo.get(s) { return *k; } let k = pk_of(s); memo.insert(s.to_string(), k); k };
    let signer = key(x.signers.first()?)?;
    let names: Vec<Pk> = x.mints.iter().filter_map(|m| key(m)).collect();
    let ok = x.err.is_none();
    let custom = x.err.as_ref().and_then(|e| e["InstructionError"][1]["Custom"].as_u64()).map(|c| c as u32);
    let (mut evs, mut launches, mut curve) = (Vec::new(), Vec::new(), Vec::new());
    let pump = x.progs.iter().any(|p| p == PUMP);
    if ok {
        for e in &x.ev {
            if e.len() < 100 { continue; }
            let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(e.as_bytes()) else { continue };
            if crate::pool::is_trade(&raw) || crate::pool::is_create(&raw) { evs.push(raw); continue; }
            // the study counts the curve trades of a token with the event's full layout (249 bytes) in a tx that ran pump
            if let Some(c) = crate::dip::create_event_raw(&raw) { launches.push(c.mint); }
            else if pump && raw.len() >= 249 { if let Some(t) = crate::dip::trade_event_raw(&raw).filter(|t| t.vsol > 0) { curve.push(t.mint); } }
        }
    }
    let prog = x.progs.iter().find(|p| !p.starts_with("1111") && !p.starts_with("ComputeB") && !p.starts_with("Token") && !p.starts_with("AToken") && !p.starts_with("Memo") && *p != PAMM).and_then(|p| key(p));
    Some(Row { tx: pool_tx(synth(x.s, x.i, signer, ok, custom, x.fee, &names, &evs), 0)?, bt: x.bt, launches, curve, pamm: x.progs.iter().any(|p| p == PAMM), prog })
}
