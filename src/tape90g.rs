// =====================================================================================================================
// dip90 PART 3: THE COLLECTOR TAPE's GATE-TRY CANDIDATES for the offline tool (src/bin/gate_replay.rs). Offline only: the engine
// never reads it. Reads files, sends nothing, no RPC. (The lead's cache, src/tape90.rs, holds only successful txs with pump events:
// the gate tries are failed txs and do-nothing successes, so they need this extraction of their own.)
//   THE TAPE    /data/tapes/collect/run_YYYYMMDD_HHMM/txs/txs_<unix>.jsonl.gz, one JSON line per tx that names a tracked mint:
//               {"s","i","bt","err","fee","cu","cup","cul","signers":[..],"mints":[..],"progs":[top-level + inner programs],
//               "ixn":[instruction names, at most 16], ..}.
//   A CANDIDATE a tx with "ixn":[] (no named instruction), ONE signer, exactly one program that is none of the known ones and no
//               known program besides System / ComputeBudget, and either a success of <= KEEP_CU compute units or an
//               InstructionError with a Custom code. EVERY shape field is kept (src/gatetap.rs `Shape`), so the rule itself
//               (`gatetap::classify` with a `Rule`) is applied at replay time and can be changed without a new extraction.
//               One row per (tx, tracked mint).
//   THE CACHE   one file per tape file, re-made only when the tape file's size or mtime changed (the newest file of a running tape
//               grows). zstd; keys in a per-file table; the file's slot range over ALL its lines in the header.
//   THE FEED    the rows of the wanted runs in block order, ONCE each: consecutive runs overlap by ~7,000 slots, and a run only
//               holds the mints created inside its own window, so the overlap is the UNION of both runs (as the study's
//               build_fam.py: de-duplicated on (slot, index)), not one of them.
// =====================================================================================================================
use crate::gatetap::{Progs, Shape};
use crate::tape90::{files, pk_of};
use crate::tx::Pk;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 4] = b"G90\x02";
/// successes above this many CU are not candidates (the rule's no-op is <= 4,000; the margin is for the sensitivity tables)
pub const KEEP_CU: u32 = 16_000;
pub const REORDER: u64 = 64;
/// bytes of one cached row
const ROW: usize = 55;

/// one candidate (tx, mint)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GRow { pub slot: u64, pub idx: u32, pub bt: u32, pub fee: u32, pub signer: Pk, pub mint: Pk, pub n_mints: u8, pub shape: Shape }

#[derive(serde::Deserialize)]
struct Line<'a> {
    s: u64, i: u64, #[serde(default)] bt: Option<u64>, #[serde(default)] err: Option<serde_json::Value>, #[serde(default)] fee: Option<u64>,
    #[serde(default)] cu: Option<u64>, #[serde(default)] cup: Option<u64>, #[serde(default)] cul: Option<u64>,
    #[serde(default, borrow)] signers: Vec<&'a str>, #[serde(default, borrow)] mints: Vec<&'a str>, #[serde(default, borrow)] progs: Vec<&'a str>,
}

/// what a tape file held (the extract log)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FileStat {
    pub lines: u64,
    /// lines with "ixn":[]
    pub ixn0: u64,
    pub bad_json: u64,
    pub multi_signer: u64,
    /// not exactly one unknown program / a known program besides System and ComputeBudget
    pub progs_out: u64,
    /// a success above KEEP_CU / a failure that is not InstructionError(Custom)
    pub ok_big: u64, pub err_other: u64,
    pub no_mint: u64,
    /// candidate txs / rows (one per tracked mint)
    pub txs: u64, pub rows: u64,
    /// the file's slot range over all its lines
    pub lo: u64, pub hi: u64,
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> { h.windows(n.len()).position(|w| w == n) }
/// the tape's "s" of a line without a JSON parse (every line starts {"s":<slot>,)
fn slot_of(l: &[u8]) -> Option<u64> {
    let r = l.strip_prefix(b"{\"s\":")?;
    let e = r.iter().position(|c| !c.is_ascii_digit())?;
    std::str::from_utf8(&r[..e]).ok()?.parse().ok()
}
/// the tape's err -> (Custom code, instruction index)
fn custom_of(e: &serde_json::Value) -> Option<(u32, u8)> {
    let ie = e.get("InstructionError")?.as_array()?;
    let c = ie.get(1)?.get("Custom")?.as_u64()?;
    Some((c.min(u32::MAX as u64) as u32, ie.first()?.as_u64()?.min(255) as u8))
}

/// one tape line -> its shape and ids (None: not a candidate; `st` says why)
fn parse_line<'a>(l: &'a [u8], st: &mut FileStat) -> Option<(Line<'a>, Shape, Pk)> {
    let Ok(x) = serde_json::from_slice::<Line>(l) else { st.bad_json += 1; return None };
    if x.signers.len() != 1 { st.multi_signer += 1; return None; }
    let mut p = Progs::default();
    for s in &x.progs { match pk_of(s) { Some(k) => p.add(&k), None => { st.bad_json += 1; return None; } } }
    if p.unknown != 1 || p.known_other != 0 { st.progs_out += 1; return None; }
    let cu = x.cu.map_or(u32::MAX, |c| c.min(u32::MAX as u64) as u32);
    let (ok, custom, err_ix) = match &x.err {
        None | Some(serde_json::Value::Null) => { if cu > KEEP_CU { st.ok_big += 1; return None; } (true, None, 0) }
        Some(e) => match custom_of(e) { Some((c, i)) => (false, Some(c), i), None => { st.err_other += 1; return None; } },
    };
    let Some(signer) = pk_of(x.signers[0]) else { st.bad_json += 1; return None };
    let shape = Shape { signers: 1, ok, custom, err_ix, cu, cu_limit: x.cul.map(|v| v.min(u32::MAX as u64) as u32), cu_price: x.cup, named_ix: false, progs: p };
    Some((x, shape, signer))
}

/// DECODE one tape file: its candidate rows sorted by (slot, index, mint)
pub fn decode_file(f: &Path) -> std::io::Result<(Vec<GRow>, FileStat)> {
    let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(f).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn()?;
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    let mut out: Vec<GRow> = Vec::new();
    let mut st = FileStat { lo: u64::MAX, ..FileStat::default() };
    for l in rd.split(b'\n') {
        let Ok(l) = l else { break };
        if l.is_empty() { continue; }
        st.lines += 1;
        if let Some(s) = slot_of(&l) { st.lo = st.lo.min(s); st.hi = st.hi.max(s); }
        // a named instruction ran: left out before the JSON parse
        if find(&l, b"\"ixn\":[]").is_none() { continue; }
        st.ixn0 += 1;
        let Some((x, shape, signer)) = parse_line(&l, &mut st) else { continue };
        let mints: Vec<Pk> = x.mints.iter().filter_map(|m| pk_of(m)).collect();
        if mints.is_empty() { st.no_mint += 1; continue; }
        st.txs += 1;
        for m in &mints {
            st.rows += 1;
            out.push(GRow { slot: x.s, idx: x.i as u32, bt: x.bt.unwrap_or(0) as u32, fee: x.fee.unwrap_or(0).min(u32::MAX as u64) as u32, signer, mint: *m, n_mints: mints.len().min(255) as u8, shape });
        }
    }
    let _ = ch.wait();
    if st.lo == u64::MAX { st.lo = 0; }
    out.sort_by_key(|t| (t.slot, t.idx, t.mint));
    out.dedup_by_key(|t| (t.slot, t.idx, t.mint));
    Ok((out, st))
}

pub fn stamp(p: &Path) -> (u64, u64) {
    std::fs::metadata(p).map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()))).unwrap_or((0, 0))
}
pub fn cache_path(cache: &str, run: &str, f: &Path) -> PathBuf {
    Path::new(cache).join(run).join(format!("{}.g90", f.file_name().unwrap().to_string_lossy().trim_end_matches(".jsonl.gz")))
}

/// WRITE a cache file (atomic: .tmp + rename)
pub fn write_cache(p: &Path, src: (u64, u64), rows: &[GRow], st: &FileStat) -> std::io::Result<u64> {
    let mut keys: Vec<Pk> = Vec::new();
    let mut ix: rustc_hash::FxHashMap<Pk, u32> = rustc_hash::FxHashMap::default();
    let mut id = |k: &Pk, keys: &mut Vec<Pk>| -> u32 { *ix.entry(*k).or_insert_with(|| { keys.push(*k); keys.len() as u32 - 1 }) };
    let mut body: Vec<u8> = Vec::with_capacity(rows.len() * ROW);
    for r in rows {
        let s = &r.shape;
        let flags = (s.ok as u8) | (s.custom.is_some() as u8) << 1 | (s.progs.cb as u8) << 2 | (s.progs.sys as u8) << 3 | (s.cu_limit.is_some() as u8) << 4 | (s.cu_price.is_some() as u8) << 5;
        body.extend_from_slice(&r.slot.to_le_bytes()); body.extend_from_slice(&r.idx.to_le_bytes()); body.extend_from_slice(&r.bt.to_le_bytes()); body.extend_from_slice(&r.fee.to_le_bytes());
        body.extend_from_slice(&id(&r.signer, &mut keys).to_le_bytes()); body.extend_from_slice(&id(&r.mint, &mut keys).to_le_bytes()); body.extend_from_slice(&id(&s.progs.gate, &mut keys).to_le_bytes());
        body.extend_from_slice(&s.cu.to_le_bytes()); body.extend_from_slice(&s.cu_limit.unwrap_or(0).to_le_bytes()); body.extend_from_slice(&s.cu_price.unwrap_or(0).to_le_bytes());
        body.extend_from_slice(&s.custom.unwrap_or(0).to_le_bytes());
        body.push(flags); body.push(s.err_ix); body.push(r.n_mints);
    }
    debug_assert_eq!(body.len(), rows.len() * ROW);
    let mut raw: Vec<u8> = Vec::with_capacity(40 + keys.len() * 32 + body.len());
    raw.extend_from_slice(&(keys.len() as u32).to_le_bytes()); raw.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    raw.extend_from_slice(&st.lo.to_le_bytes()); raw.extend_from_slice(&st.hi.to_le_bytes()); raw.extend_from_slice(&st.lines.to_le_bytes()); raw.extend_from_slice(&st.ixn0.to_le_bytes());
    for k in &keys { raw.extend_from_slice(k); }
    raw.extend_from_slice(&body);
    let z = zstd::bulk::compress(&raw, 3)?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
    let tmp = p.with_extension("g90.tmp");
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
/// what a cache file says about its tape file: the slot range over all lines, the lines, the lines with no named instruction
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CacheHead { pub lo: u64, pub hi: u64, pub lines: u64, pub ixn0: u64 }
/// READ a cache file
pub fn read_cache(p: &Path) -> std::io::Result<(Vec<GRow>, CacheHead)> {
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: {m}", p.display()));
    let b = std::fs::read(p)?;
    if b.len() < 28 || &b[..4] != MAGIC { return Err(bad("not a G90 cache")); }
    let n_raw = u64::from_le_bytes(b[20..28].try_into().unwrap()) as usize;
    let raw = zstd::bulk::decompress(&b[28..], n_raw)?;
    if raw.len() < 40 { return Err(bad("short")); }
    let u32at = |o: usize| u32::from_le_bytes(raw[o..o + 4].try_into().unwrap());
    let u64at = |o: usize| u64::from_le_bytes(raw[o..o + 8].try_into().unwrap());
    let (nk, nr) = (u32at(0) as usize, u32at(4) as usize);
    let head = CacheHead { lo: u64at(8), hi: u64at(16), lines: u64at(24), ixn0: u64at(32) };
    if raw.len() != 40 + nk * 32 + nr * ROW { return Err(bad("size")); }
    let key = |i: u32| -> std::io::Result<Pk> { if (i as usize) < nk { let a = 40 + i as usize * 32; Ok(raw[a..a + 32].try_into().unwrap()) } else { Err(bad("key id")) } };
    let mut o = 40 + nk * 32;
    let mut rows = Vec::with_capacity(nr);
    for _ in 0..nr {
        let flags = raw[o + 52];
        let (cul, cup, code) = (u32at(o + 36), u64at(o + 40), u32at(o + 48));
        let progs = Progs { cb: flags & 4 != 0, sys: flags & 8 != 0, known_other: 0, unknown: 1, gate: key(u32at(o + 28))? };
        let shape = Shape { signers: 1, ok: flags & 1 != 0, custom: (flags & 2 != 0).then_some(code), err_ix: raw[o + 53], cu: u32at(o + 32), cu_limit: (flags & 16 != 0).then_some(cul),
            cu_price: (flags & 32 != 0).then_some(cup), named_ix: false, progs };
        rows.push(GRow { slot: u64at(o), idx: u32at(o + 8), bt: u32at(o + 12), fee: u32at(o + 16), signer: key(u32at(o + 20))?, mint: key(u32at(o + 24))?, n_mints: raw[o + 54], shape });
        o += ROW;
    }
    Ok((rows, head))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExtractStats { pub files: u64, pub made: u64, pub kept: u64, pub failed: u64, pub bytes: u64, pub st: FileStat }
fn sum(a: &mut FileStat, b: &FileStat) {
    a.lines += b.lines; a.ixn0 += b.ixn0; a.bad_json += b.bad_json; a.multi_signer += b.multi_signer; a.progs_out += b.progs_out; a.ok_big += b.ok_big; a.err_other += b.err_other;
    a.no_mint += b.no_mint; a.txs += b.txs; a.rows += b.rows;
}

/// EXTRACT: the cache of the wanted runs, `workers` tape files at a time; only the files whose cache is missing or stale are decoded
pub fn extract(tape: &str, cache: &str, runs: &[String], workers: usize, log: &(dyn Fn(String) + Sync)) -> ExtractStats {
    let mut todo: Vec<(String, PathBuf)> = Vec::new();
    let mut st = ExtractStats::default();
    for r in runs {
        for f in files(tape, r) {
            st.files += 1;
            if cache_stamp(&cache_path(cache, r, &f)) == Some(stamp(&f)) { st.kept += 1; } else { todo.push((r.clone(), f)); }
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
                match decode_file(&f).and_then(|(rows, fs)| write_cache(&c, src, &rows, &fs).map(|b| (fs, b))) {
                    Ok((fs, b)) => {
                        let mut a = agg.lock().unwrap();
                        a.made += 1; a.bytes += b; sum(&mut a.st, &fs);
                        if a.made % 100 == 0 { log(format!("extract: {} files made ({} lines, {} candidate rows, {:.2} GB of cache)", a.made, a.st.lines, a.st.rows, a.bytes as f64 / 1e9)); }
                    }
                    Err(e) => { agg.lock().unwrap().failed += 1; log(format!("extract: {} FAILED: {e}", f.display())); }
                }
            });
        }
    });
    let a = agg.into_inner().unwrap();
    st.made = a.made; st.bytes = a.bytes; st.failed = a.failed; st.st = a.st;
    st
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FeedStats { pub files: u64, pub rows: u64, pub dups: u64, pub late: u64, pub missing_cache: u64, pub first_slot: u64, pub last_slot: u64,
    /// the tape's slot range over all lines of the files read
    pub tape_lo: u64, pub tape_hi: u64 }

/// THE FEED: the cached rows of `runs` in block order, once each, slots in [lo, hi] only
pub struct Feed { pub tape: String, pub cache: String, pub runs: Vec<String>, pub lo: u64, pub hi: u64 }
impl Feed {
    /// a run's first slot (over all lines of its first tape file)
    fn run_s0(&self, run: &str) -> Option<u64> {
        for f in files(&self.tape, run) { if let Ok((_, h)) = read_cache(&cache_path(&self.cache, run, &f)) { if h.lines > 0 { return Some(h.lo); } } }
        None
    }
    pub fn run(&self, on_row: &mut dyn FnMut(&GRow)) -> FeedStats {
        let mut st = FeedStats { tape_lo: u64::MAX, ..FeedStats::default() };
        let s0: Vec<Option<u64>> = self.runs.iter().map(|r| self.run_s0(r)).collect();
        let mut buf: Vec<GRow> = Vec::new();
        let mut last: Option<(u64, u32, Pk)> = None;
        let mut release = |buf: &mut Vec<GRow>, upto: u64, st: &mut FeedStats, last: &mut Option<(u64, u32, Pk)>| {
            buf.sort_by_key(|t| (t.slot, t.idx, t.mint));
            let n = buf.partition_point(|t| t.slot <= upto);
            for t in buf.drain(..n) {
                let k = (t.slot, t.idx, t.mint);
                if *last == Some(k) { st.dups += 1; continue; }
                if last.is_some_and(|l| k < l) { st.late += 1; }
                if last.is_none() { st.first_slot = t.slot; }
                *last = Some(last.map_or(k, |l| l.max(k)));
                st.last_slot = st.last_slot.max(t.slot);
                st.rows += 1;
                on_row(&t);
            }
        };
        for (ri, r) in self.runs.iter().enumerate() {
            // the slots from the next run's first slot on wait for that run's rows (the overlap is the union of both)
            let hold = s0.get(ri + 1).copied().flatten().unwrap_or(u64::MAX);
            let mut maxs = 0u64;
            for f in files(&self.tape, r) {
                let Ok((rows, h)) = read_cache(&cache_path(&self.cache, r, &f)) else { st.missing_cache += 1; continue };
                if h.lines == 0 || h.hi < self.lo || h.lo > self.hi { continue; }
                st.files += 1;
                st.tape_lo = st.tape_lo.min(h.lo); st.tape_hi = st.tape_hi.max(h.hi);
                buf.extend(rows.into_iter().filter(|t| t.slot >= self.lo && t.slot <= self.hi));
                maxs = maxs.max(h.hi);
                if maxs > REORDER { release(&mut buf, (maxs - REORDER).min(hold.saturating_sub(1)), &mut st, &mut last); }
            }
        }
        release(&mut buf, u64::MAX, &mut st, &mut last);
        if st.tape_lo == u64::MAX { st.tape_lo = 0; }
        st
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gatetap::{classify, Kind, Rule};

    #[test]
    fn tape90g_parse_line_shapes() {
        let mut st = FileStat::default();
        // a line-B no-op as the tape holds it (the family's shape; keys shortened to valid base58 32-byte keys)
        let gate = bs58::encode([0xA1u8; 32]).into_string();
        let w = bs58::encode([7u8; 32]).into_string();
        let m = bs58::encode([9u8; 32]).into_string();
        let noop = format!(r#"{{"s":484457783,"i":153,"bt":1797911750,"sig":"x","err":null,"fee":17221,"cu":1711,"cup":28394,"cul":64832,"signers":["{w}"],"mints":["{m}"],"progs":["ComputeBudget111111111111111111111111111111","{gate}"],"ixn":[],"ev":[],"tb":[],"sd":[],"tips":[]}}"#);
        let (x, s, signer) = parse_line(noop.as_bytes(), &mut st).unwrap();
        assert_eq!((x.s, x.i, signer, s.ok, s.cu, s.cu_limit, s.cu_price, s.progs.sys, s.progs.gate), (484457783, 153, [7u8; 32], true, 1711, Some(64832), Some(28394), false, [0xA1u8; 32]));
        assert_eq!(classify(&s, &Rule::default()), Some(Kind::Noop));
        assert_eq!(slot_of(noop.as_bytes()), Some(484457783));
        // a tipped try that failed at instruction 3 with a Custom code
        let fail = format!(r#"{{"s":484457858,"i":1,"bt":1,"sig":"x","err":{{"InstructionError":[3,{{"Custom":6001}}]}},"fee":5062,"cu":1787,"cup":1288,"cul":64878,"signers":["{w}"],"mints":["{m}"],"progs":["11111111111111111111111111111111","ComputeBudget111111111111111111111111111111","{gate}"],"ixn":[]}}"#);
        let (_, s, _) = parse_line(fail.as_bytes(), &mut st).unwrap();
        assert_eq!((s.ok, s.custom, s.err_ix, s.progs.sys), (false, Some(6001), 3, true));
        assert_eq!(classify(&s, &Rule::default()), Some(Kind::Fail));
        // not candidates: two signers; pump among the programs; a non-Custom error; a big success
        let two = noop.replace(&format!(r#""signers":["{w}"]"#), &format!(r#""signers":["{w}","{m}"]"#));
        assert!(parse_line(two.as_bytes(), &mut st).is_none());
        let pump = noop.replace(r#""progs":["#, r#""progs":["6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P","#);
        assert!(parse_line(pump.as_bytes(), &mut st).is_none());
        let other = fail.replace(r#"{"Custom":6001}"#, r#""ProgramFailedToComplete""#);
        assert!(parse_line(other.as_bytes(), &mut st).is_none());
        let big = noop.replace(r#""cu":1711"#, r#""cu":56815"#);
        assert!(parse_line(big.as_bytes(), &mut st).is_none());
        assert_eq!((st.multi_signer, st.progs_out, st.err_other, st.ok_big, st.bad_json), (1, 1, 1, 1, 0));
    }

    #[test]
    fn tape90g_cache_round_trip() {
        let pk = |b: u8| -> Pk { [b; 32] };
        let sh = |ok: bool, sys: bool| Shape { signers: 1, ok, custom: (!ok).then_some(1_448_083_472), err_ix: if ok { 0 } else { 2 }, cu: 919, cu_limit: Some(62_010), cu_price: if ok { Some(26_250) } else { None },
            named_ix: false, progs: Progs { cb: true, sys, known_other: 0, unknown: 1, gate: pk(0xA1) } };
        let rows = vec![
            GRow { slot: 10, idx: 3, bt: 1_797_000_000, fee: 5932, signer: pk(1), mint: pk(9), n_mints: 1, shape: sh(true, false) },
            GRow { slot: 10, idx: 4, bt: 1_797_000_000, fee: 5102, signer: pk(1), mint: pk(9), n_mints: 2, shape: sh(false, true) },
            GRow { slot: 11, idx: 0, bt: 1_797_000_001, fee: 5102, signer: pk(2), mint: pk(8), n_mints: 1, shape: Shape { cu: u32::MAX, cu_limit: None, ..sh(false, false) } },
        ];
        let st = FileStat { lines: 77, ixn0: 12, lo: 9, hi: 12, ..FileStat::default() };
        // (under the crate's target directory: nothing in /tmp)
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("tape90g_test_{}", std::process::id()));
        let p = d.join("a.g90");
        write_cache(&p, (123, 456), &rows, &st).unwrap();
        assert_eq!(cache_stamp(&p), Some((123, 456)));
        let (back, h) = read_cache(&p).unwrap();
        assert_eq!(back, rows);
        assert_eq!(h, CacheHead { lo: 9, hi: 12, lines: 77, ixn0: 12 });
        let _ = std::fs::remove_dir_all(&d);
    }
}
