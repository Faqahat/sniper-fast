// =====================================================================================================================
// dip90: THE COLLECTOR TAPE for the offline tools (the parity replay src/bin/bn1_replay.rs and the seed tool inside it). Offline
// only: the engine never reads it. Reads files, sends nothing, no RPC.
//   THE TAPE    /data/tapes/collect/run_YYYYMMDD_HHMM/txs/txs_<unix>.jsonl.gz: one JSON line per pump tx (5-minute files):
//               {"s": slot, "i": block index, "bt": block time, "err": null | .., "fee", "signers": [..], "ixn": [instruction names],
//               "ev": [the tx's "Program data:" strings, base64], ..}. Consecutive runs overlap by ~7,000 slots.
//   THE CACHE   one small file per tape file (`extract`): every SUCCESSFUL tx with a pump Create / Trade event, the events decoded by
//               the engine's own decoders (arbx::dip::create_event_raw / trade_event_raw), sorted by (slot, index). A cache file is
//               re-made only when its tape file's size or mtime changed (the newest file of a running tape grows): a refresh decodes
//               only the new files. zstd-compressed; keys in a per-file table.
//   THE FEED    `Feed::run`: the cached txs of the wanted runs in block order, once each: a run gives its slots up to the next run's
//               first slot + 1 (the later run keeps the overlap, as the research's tables; the next run's own first two slots, which
//               may be partial, are taken from the earlier run), duplicates of a (slot, index) dropped, a reorder buffer of 64 slots
//               across file edges.
// =====================================================================================================================
use crate::dip::{create_event_raw, trade_event_raw};
use crate::tx::Pk;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 4] = b"T90\x02";
pub const TAPE: &str = "/data/tapes/collect";
/// txs are released once the feed is this many slots past them (disorder across file edges)
pub const REORDER: u64 = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CRow { pub mint: Pk, pub user: Pk, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64 }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CCreate { pub mint: Pk, pub creator: Pk, pub user: Pk }
/// one successful tx with pump events
#[derive(Clone, Debug, PartialEq)]
pub struct CTx { pub slot: u64, pub idx: u32, pub bt: u32, pub fee: u32, pub mayhem: bool, pub payer: Pk, pub creates: Vec<CCreate>, pub rows: Vec<CRow> }

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] bt: Option<u64>, #[serde(default)] fee: Option<u64>,
    #[serde(default, borrow)] signers: Vec<&'a str>, #[serde(default, borrow)] ixn: Vec<&'a str>, #[serde(default, borrow)] ev: Vec<&'a str>,
}

fn b64(s: &str, buf: &mut Vec<u8>) -> bool {
    use base64::Engine as _;
    buf.clear();
    let e = base64::engine::general_purpose::STANDARD_NO_PAD;
    e.decode_vec(s.trim_end_matches('='), buf).is_ok()
}
pub fn pk_of(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| v.try_into().ok()) }
pub fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }

/// the runs on the tape (sorted), optionally from / to a run name
pub fn runs(tape: &str, from: Option<&str>, to: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(tape).map(|d| d.flatten().filter(|e| e.path().join("txs").is_dir()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with("run_")).collect()).unwrap_or_default();
    v.sort();
    v.into_iter().filter(|r| from.is_none_or(|f| r.as_str() >= f) && to.is_none_or(|t| r.as_str() <= t)).collect()
}
/// a run's tape files (sorted)
pub fn files(tape: &str, run: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(Path::new(tape).join(run).join("txs")).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".jsonl.gz")).collect()).unwrap_or_default();
    v.sort();
    v
}
fn stamp(p: &Path) -> (u64, u64) {
    std::fs::metadata(p).map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()))).unwrap_or((0, 0))
}
pub fn cache_path(cache: &str, run: &str, f: &Path) -> PathBuf {
    Path::new(cache).join(run).join(format!("{}.t90", f.file_name().unwrap().to_string_lossy().trim_end_matches(".jsonl.gz")))
}

/// DECODE one tape file: its successful txs with pump Create / Trade events, sorted by (slot, index); (txs, lines read, lines kept)
pub fn decode_file(f: &Path) -> std::io::Result<(Vec<CTx>, u64, u64)> {
    let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(f).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn()?;
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    let mut out: Vec<CTx> = Vec::new();
    let (mut n, mut k) = (0u64, 0u64);
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    for l in rd.split(b'\n') {
        let Ok(l) = l else { break };
        if l.is_empty() { continue; }
        n += 1;
        // a failed tx never moves a curve: left out before the JSON parse
        if memchr_find(&l, b"\"err\":null").is_none() { continue; }
        // no pump Create / Trade event string at all
        if memchr_find(&l, b"vdt/007mYe").is_none() && memchr_find(&l, b"G3KpTd7rY3").is_none() { continue; }
        let Ok(x) = serde_json::from_slice::<Line>(&l) else { continue };
        let (mut creates, mut rows) = (Vec::new(), Vec::new());
        for e in &x.ev {
            if !(e.starts_with("vdt/007mYe") || e.starts_with("G3KpTd7rY3")) { continue; }
            if !b64(e, &mut buf) { continue; }
            if let Some(c) = create_event_raw(&buf) { creates.push(CCreate { mint: c.mint, creator: c.creator, user: c.user }); }
            else if let Some(t) = trade_event_raw(&buf) { rows.push(CRow { mint: t.mint, user: t.user, buy: t.buy, sol: t.sol, tok: t.tok, vsol: t.vsol, vtok: t.vtok }); }
        }
        if creates.is_empty() && rows.is_empty() { continue; }
        k += 1;
        out.push(CTx { slot: x.s, idx: x.i as u32, bt: x.bt.unwrap_or(0) as u32, fee: x.fee.unwrap_or(0).min(u32::MAX as u64) as u32, mayhem: x.ixn.iter().any(|n| *n == "InitializeMayhemState"),
            payer: x.signers.first().and_then(|s| pk_of(s)).unwrap_or([0u8; 32]), creates, rows });
    }
    let _ = ch.wait();
    out.sort_by_key(|t| (t.slot, t.idx));
    out.dedup_by_key(|t| (t.slot, t.idx));
    Ok((out, n, k))
}
fn memchr_find(h: &[u8], n: &[u8]) -> Option<usize> { h.windows(n.len()).position(|w| w == n) }

/// WRITE a cache file (atomic: .tmp + rename)
pub fn write_cache(p: &Path, src: (u64, u64), txs: &[CTx]) -> std::io::Result<u64> {
    let mut keys: Vec<Pk> = Vec::new();
    let mut ix: rustc_hash::FxHashMap<Pk, u32> = rustc_hash::FxHashMap::default();
    let mut id = |k: &Pk, keys: &mut Vec<Pk>| -> u32 { *ix.entry(*k).or_insert_with(|| { keys.push(*k); keys.len() as u32 - 1 }) };
    let mut body: Vec<u8> = Vec::with_capacity(txs.len() * 80);
    for t in txs {
        body.extend_from_slice(&t.slot.to_le_bytes()); body.extend_from_slice(&t.idx.to_le_bytes()); body.extend_from_slice(&t.bt.to_le_bytes()); body.extend_from_slice(&t.fee.to_le_bytes());
        body.push(t.mayhem as u8); body.push(t.creates.len().min(255) as u8); body.extend_from_slice(&(t.rows.len().min(65535) as u16).to_le_bytes());
        body.extend_from_slice(&id(&t.payer, &mut keys).to_le_bytes());
        for c in t.creates.iter().take(255) { for k in [&c.mint, &c.creator, &c.user] { body.extend_from_slice(&id(k, &mut keys).to_le_bytes()); } }
        for r in t.rows.iter().take(65535) {
            body.extend_from_slice(&id(&r.mint, &mut keys).to_le_bytes()); body.extend_from_slice(&id(&r.user, &mut keys).to_le_bytes()); body.push(r.buy as u8);
            for v in [r.sol, r.tok, r.vsol, r.vtok] { body.extend_from_slice(&v.to_le_bytes()); }
        }
    }
    let mut raw: Vec<u8> = Vec::with_capacity(48 + keys.len() * 32 + body.len());
    raw.extend_from_slice(&(keys.len() as u32).to_le_bytes()); raw.extend_from_slice(&(txs.len() as u32).to_le_bytes());
    raw.extend_from_slice(&txs.first().map_or(0, |t| t.slot).to_le_bytes()); raw.extend_from_slice(&txs.last().map_or(0, |t| t.slot).to_le_bytes());
    for k in &keys { raw.extend_from_slice(k); }
    raw.extend_from_slice(&body);
    let z = zstd::bulk::compress(&raw, 3)?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
    let tmp = p.with_extension("t90.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(MAGIC)?; f.write_all(&src.0.to_le_bytes())?; f.write_all(&src.1.to_le_bytes())?; f.write_all(&(raw.len() as u64).to_le_bytes())?;
        f.write_all(&z)?;
    }
    std::fs::rename(&tmp, p)?;
    Ok(28 + z.len() as u64)
}
/// the tape file's (size, mtime) a cache file was made from (None: no cache / another format)
pub fn cache_stamp(p: &Path) -> Option<(u64, u64)> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = [0u8; 20];
    f.read_exact(&mut h).ok()?;
    if &h[..4] != MAGIC { return None; }
    Some((u64::from_le_bytes(h[4..12].try_into().unwrap()), u64::from_le_bytes(h[12..20].try_into().unwrap())))
}
/// READ a cache file: (txs, first slot, last slot)
pub fn read_cache(p: &Path) -> std::io::Result<(Vec<CTx>, u64, u64)> {
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {m}", p.display()));
    let b = std::fs::read(p)?;
    if b.len() < 28 || &b[..4] != MAGIC { return Err(bad("not a T90 cache")); }
    let n_raw = u64::from_le_bytes(b[20..28].try_into().unwrap()) as usize;
    let raw = zstd::bulk::decompress(&b[28..], n_raw)?;
    if raw.len() < 24 { return Err(bad("short")); }
    let u32at = |o: usize| u32::from_le_bytes(raw[o..o + 4].try_into().unwrap());
    let u64at = |o: usize| u64::from_le_bytes(raw[o..o + 8].try_into().unwrap());
    let (nk, nt, lo, hi) = (u32at(0) as usize, u32at(4) as usize, u64at(8), u64at(16));
    let mut o = 24;
    if raw.len() < o + nk * 32 { return Err(bad("short keys")); }
    let key = |i: u32| -> Pk { let a = 24 + i as usize * 32; raw[a..a + 32].try_into().unwrap() };
    o += nk * 32;
    let mut txs = Vec::with_capacity(nt);
    for _ in 0..nt {
        if raw.len() < o + 28 { return Err(bad("short tx")); }
        let (slot, idx, bt, fee) = (u64at(o), u32at(o + 8), u32at(o + 12), u32at(o + 16));
        let (mayhem, nc, nr) = (raw[o + 20] != 0, raw[o + 21] as usize, u16::from_le_bytes(raw[o + 22..o + 24].try_into().unwrap()) as usize);
        let payer = key(u32at(o + 24));
        o += 28;
        if raw.len() < o + nc * 12 + nr * 41 { return Err(bad("short rows")); }
        let mut creates = Vec::with_capacity(nc);
        for _ in 0..nc { creates.push(CCreate { mint: key(u32at(o)), creator: key(u32at(o + 4)), user: key(u32at(o + 8)) }); o += 12; }
        let mut rows = Vec::with_capacity(nr);
        for _ in 0..nr {
            rows.push(CRow { mint: key(u32at(o)), user: key(u32at(o + 4)), buy: raw[o + 8] != 0, sol: u64at(o + 9), tok: u64at(o + 17), vsol: u64at(o + 25), vtok: u64at(o + 33) });
            o += 41;
        }
        txs.push(CTx { slot, idx, bt, fee, mayhem, payer, creates, rows });
    }
    Ok((txs, lo, hi))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExtractStats { pub files: u64, pub made: u64, pub kept: u64, pub lines: u64, pub txs: u64, pub bytes: u64, pub failed: u64 }

/// EXTRACT: the cache of the wanted runs, `workers` tape files at a time; only the files whose cache is missing or stale are decoded
pub fn extract(tape: &str, cache: &str, runs: &[String], workers: usize, log: &(dyn Fn(String) + Sync)) -> ExtractStats {
    let mut todo: Vec<(String, PathBuf)> = Vec::new();
    let mut st = ExtractStats::default();
    for r in runs {
        for f in files(tape, r) {
            st.files += 1;
            let c = cache_path(cache, r, &f);
            if cache_stamp(&c) == Some(stamp(&f)) { st.kept += 1; } else { todo.push((r.clone(), f)); }
        }
    }
    let q = std::sync::Mutex::new(todo.into_iter().rev().collect::<Vec<_>>());
    let agg = std::sync::Mutex::new(ExtractStats::default());
    std::thread::scope(|s| {
        for _ in 0..workers.max(1) {
            s.spawn(|| loop {
                let Some((r, f)) = q.lock().unwrap().pop() else { break };
                let src = stamp(&f);
                let c = cache_path(cache, &r, &f);
                match decode_file(&f).and_then(|(txs, n, _)| write_cache(&c, src, &txs).map(|b| (txs.len() as u64, n, b))) {
                    Ok((nt, n, b)) => { let mut a = agg.lock().unwrap(); a.made += 1; a.lines += n; a.txs += nt; a.bytes += b; if a.made % 50 == 0 { log(format!("extract: {} files made ({} txs, {:.2} GB of cache)", a.made, a.txs, a.bytes as f64 / 1e9)); } }
                    Err(e) => { agg.lock().unwrap().failed += 1; log(format!("extract: {} FAILED: {e}", f.display())); }
                }
            });
        }
    });
    let a = agg.into_inner().unwrap();
    st.made = a.made; st.lines = a.lines; st.txs = a.txs; st.bytes = a.bytes; st.failed = a.failed;
    st
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FeedStats { pub files: u64, pub txs: u64, pub dups: u64, pub late: u64, pub cut_overlap: u64, pub missing_cache: u64, pub first_slot: u64, pub last_slot: u64 }

/// THE FEED: the cached txs of `runs` in block order, once each, slots in [lo, hi] only
pub struct Feed { pub tape: String, pub cache: String, pub runs: Vec<String>, pub lo: u64, pub hi: u64 }
impl Feed {
    /// the first slot of a run (its first cache file's first slot)
    fn run_s0(&self, run: &str) -> Option<u64> {
        for f in files(&self.tape, run) { if let Ok((t, lo, _)) = read_cache(&cache_path(&self.cache, run, &f)) { if !t.is_empty() { return Some(lo); } } }
        None
    }
    pub fn run(&self, on_tx: &mut dyn FnMut(&CTx)) -> FeedStats {
        let mut st = FeedStats::default();
        let s0: Vec<Option<u64>> = self.runs.iter().map(|r| self.run_s0(r)).collect();
        let mut buf: Vec<CTx> = Vec::new();
        let mut last: (u64, u32) = (0, 0);
        let mut seen_any = false;
        let mut release = |buf: &mut Vec<CTx>, upto: u64, st: &mut FeedStats, last: &mut (u64, u32), seen_any: &mut bool| {
            buf.sort_by_key(|t| (t.slot, t.idx));
            let n = buf.partition_point(|t| t.slot <= upto);
            for t in buf.drain(..n) {
                if *seen_any && (t.slot, t.idx) == *last { st.dups += 1; continue; }
                if *seen_any && (t.slot, t.idx) < *last { st.late += 1; }
                if !*seen_any { st.first_slot = t.slot; }
                *seen_any = true;
                *last = (*last).max((t.slot, t.idx));
                st.last_slot = st.last_slot.max(t.slot);
                st.txs += 1;
                on_tx(&t);
            }
        };
        for (ri, r) in self.runs.iter().enumerate() {
            // this run gives its slots up to the next run's first slot + 1; the next run starts after that
            let cut_hi = s0.get(ri + 1).copied().flatten().map_or(u64::MAX, |s| s + 1);
            let cut_lo = if ri > 0 { s0[ri].map_or(0, |s| s + 2) } else { 0 };
            for f in files(&self.tape, r) {
                let c = cache_path(&self.cache, r, &f);
                let Ok((txs, flo, fhi)) = read_cache(&c) else { st.missing_cache += 1; continue };
                if txs.is_empty() || fhi < self.lo || flo > self.hi { continue; }
                st.files += 1;
                let mut maxs = 0;
                for t in txs {
                    if t.slot < cut_lo || t.slot > cut_hi { st.cut_overlap += 1; continue; }
                    if t.slot < self.lo || t.slot > self.hi { continue; }
                    maxs = maxs.max(t.slot);
                    buf.push(t);
                }
                if maxs > REORDER { release(&mut buf, maxs - REORDER, &mut st, &mut last, &mut seen_any); }
                if flo > cut_hi { break; }
            }
        }
        release(&mut buf, u64::MAX, &mut st, &mut last, &mut seen_any);
        st
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tape90_cache_round_trip() {
        let pk = |b: u8| -> Pk { [b; 32] };
        let txs = vec![
            CTx { slot: 10, idx: 3, bt: 1_797_000_000, fee: 5000, mayhem: false, payer: pk(1), creates: vec![CCreate { mint: pk(9), creator: pk(1), user: pk(2) }],
                rows: vec![CRow { mint: pk(9), user: pk(2), buy: true, sol: 1, tok: 2, vsol: 30_000_000_001, vtok: 1_072_999_999_999_998 }] },
            CTx { slot: 11, idx: 0, bt: 1_797_000_001, fee: 15000, mayhem: true, payer: pk(3), creates: vec![], rows: vec![CRow { mint: pk(9), user: pk(3), buy: false, sol: u64::MAX, tok: 7, vsol: 8, vtok: 9 }; 3] },
        ];
        let d = std::env::temp_dir().join(format!("tape90_test_{}", std::process::id()));
        let p = d.join("a.t90");
        write_cache(&p, (123, 456), &txs).unwrap();
        assert_eq!(cache_stamp(&p), Some((123, 456)));
        let (back, lo, hi) = read_cache(&p).unwrap();
        assert_eq!((back, lo, hi), (txs, 10, 11));
        let _ = std::fs::remove_dir_all(&d);
    }
}
