// The collector tape (read only): one JSON line per transaction. Only landed transactions that ran PumpSwap matter here.
use crate::ev::{event, Tx};
use arbx::tx::Pk;
use base64::Engine as _;
use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};

#[derive(serde::Deserialize)]
struct Line<'a> { s: u64, i: u64, #[serde(default)] bt: u64, #[serde(borrow)] sig: Cow<'a, str>, #[serde(default, borrow)] signers: Vec<Cow<'a, str>>, #[serde(default, borrow)] ev: Vec<Cow<'a, str>> }

#[derive(Clone, Copy, Debug, Default)]
pub struct St { pub files: u64, pub lines: u64, pub kept: u64, pub bad: u64 }

pub fn files(run_dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(run_dir.join("txs")).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".jsonl.gz")).collect()).unwrap_or_default();
    v.sort();
    v
}
fn key(s: &str, memo: &mut FxHashMap<String, Pk>) -> Option<Pk> {
    if let Some(k) = memo.get(s) { return Some(*k); }
    let k: Pk = bs58::decode(s).into_vec().ok()?.try_into().ok()?;
    if memo.len() > 200_000 { memo.clear(); }
    memo.insert(s.to_string(), k);
    Some(k)
}
/// a line worth parsing: landed, and PumpSwap ran in it
fn wanted(l: &[u8]) -> bool {
    let head = &l[..l.len().min(400)];
    memchr::memmem::find(head, b"\"err\":null").is_some() && memchr::memmem::find(l, b"pAMMBay6oceH9fJ").is_some()
}
/// one line -> the transaction with its PumpSwap events (None: nothing of ours in it)
pub fn line(l: &[u8], memo: &mut FxHashMap<String, Pk>) -> Result<Option<Tx>, ()> {
    if !wanted(l) { return Ok(None); }
    let x: Line = serde_json::from_slice(l).map_err(|_| ())?;
    let mut evs = Vec::new();
    for e in &x.ev { if e.len() < 300 { continue; } if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(e.as_bytes()) { if let Some(e) = event(&raw) { evs.push(e); } } }
    if evs.is_empty() { return Ok(None); }
    let signer = x.signers.first().and_then(|s| key(s, memo)).ok_or(())?;
    let mut sig = [0u8; 64];
    let _ = bs58::decode(x.sig.as_bytes()).onto(&mut sig);
    Ok(Some(Tx { slot: x.s, idx: x.i as u32, sig, signer, bt: x.bt, t: 0, evs }))
}
fn reader(f: &Path) -> Box<dyn Read> {
    if f.extension().is_some_and(|e| e == "gz") {
        let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(f).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("gzip");
        Box::new(ch.stdout.take().unwrap())
    } else { Box::new(std::fs::File::open(f).expect("open")) }
}
/// one file; `keep`: also hand back the raw lines of the transactions `keep` says yes to
pub fn scan(f: &Path, keep: Option<&(dyn Fn(&Tx) -> bool + Sync)>) -> (Vec<Tx>, Vec<u8>, St) {
    let mut rd = std::io::BufReader::with_capacity(1 << 20, reader(f));
    let (mut out, mut raw, mut st, mut memo, mut l) = (Vec::new(), Vec::new(), St { files: 1, ..Default::default() }, FxHashMap::default(), Vec::with_capacity(1 << 14));
    loop {
        l.clear();
        match rd.read_until(b'\n', &mut l) { Ok(0) | Err(_) => break, Ok(_) => {} }
        st.lines += 1;
        match line(&l, &mut memo) {
            Ok(Some(t)) => { st.kept += 1; match keep { None => out.push(t), Some(k) => if k(&t) { raw.extend_from_slice(&l); } } }
            Ok(None) => {}
            Err(()) => st.bad += 1,
        }
    }
    (out, raw, st)
}
/// the files parsed by `nth` threads, handed to `f` in order (at most nth + 2 waiting)
pub fn run(fl: Vec<PathBuf>, nth: usize, keep: Option<Arc<dyn Fn(&Tx) -> bool + Send + Sync>>, mut f: impl FnMut(usize, Vec<Tx>, Vec<u8>, St)) {
    let n = fl.len();
    let (mut txs, mut rxs) = (Vec::new(), Vec::new());
    for _ in 0..n { let (t, r) = mpsc::sync_channel(1); txs.push(Mutex::new(Some(t))); rxs.push(r); }
    let (next, fl, txs, done) = (Arc::new(Mutex::new(0usize)), Arc::new(fl), Arc::new(txs), Arc::new((Mutex::new(0usize), Condvar::new())));
    for _ in 0..nth.max(1) {
        let (next, fl, txs, done, keep) = (next.clone(), fl.clone(), txs.clone(), done.clone(), keep.clone());
        std::thread::spawn(move || loop {
            let i = { let mut n = next.lock().unwrap(); let i = *n; *n += 1; i };
            if i >= fl.len() { return; }
            { let mut d = done.0.lock().unwrap(); while i >= *d + nth + 2 { d = done.1.wait(d).unwrap(); } }
            let r = scan(&fl[i], keep.as_ref().map(|k| &**k as &(dyn Fn(&Tx) -> bool + Sync)));
            let _ = txs[i].lock().unwrap().take().unwrap().send(r);
        });
    }
    for (i, rx) in rxs.into_iter().enumerate() {
        let (v, raw, st) = rx.recv().expect("a file's thread died");
        *done.0.lock().unwrap() += 1;
        done.1.notify_all();
        f(i, v, raw, st);
    }
}
