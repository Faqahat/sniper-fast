// dip91: THE COLLECTOR TAPE's tries of listed rivals, for the offline tools and the end-to-end replay test. Offline only: the engine never
// reads it. One tape line per tx that names a tracked token: "s" slot, "i" block index, "err", "signers" (the payer first), "mints" (the
// tracked tokens it names: account keys and token balances), "ixn" (its "Program log: Instruction:" names, at most 16). Which lines count
// is the ENGINE's rule (src/rectap.rs `counted`).
use crate::rectap::{self as rt, Kind, List};
use crate::tape90::pk_of;
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::io::BufRead;

#[derive(serde::Deserialize)]
struct Line<'a> { s: u64, i: u64, #[serde(default)] err: Option<serde::de::IgnoredAny>, #[serde(default, borrow)] signers: Vec<&'a str>, #[serde(default, borrow)] mints: Vec<&'a str>, #[serde(default)] ixn: Vec<String> }

/// one counted try of a listed wallet
#[derive(Clone, Debug)]
pub struct Row { pub slot: u64, pub idx: u32, pub kind: Kind, pub payer: u64, pub mints: Vec<Pk> }
/// what a scan read
#[derive(Clone, Copy, Debug, Default)]
pub struct St { pub files: u64, pub lines: u64, pub listed: u64, pub counted: u64, pub bad: u64, pub lo: u64, pub hi: u64 }

/// the first signer without a JSON parse
fn signer(l: &[u8]) -> Option<&str> {
    let f = memchr::memmem::find(l, b"\"signers\":[\"")? + 12;
    let e = memchr::memchr(b'"', &l[f..])?;
    std::str::from_utf8(&l[f..f + e]).ok()
}
pub fn scan(f: &std::path::Path, list: &List, st: &mut St) -> Vec<Row> {
    let mut ch = std::process::Command::new("gzip").arg("-dc").arg("--").arg(f).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().expect("gzip");
    let rd = std::io::BufReader::with_capacity(1 << 20, ch.stdout.take().unwrap());
    let mut out = Vec::new();
    let mut memo: FxHashMap<String, Option<u64>> = FxHashMap::default();
    for l in rd.split(b'\n') {
        let Ok(l) = l else { break };
        if l.is_empty() { continue; }
        st.lines += 1;
        if let Some(r) = l.strip_prefix(b"{\"s\":") { if let Some(e) = r.iter().position(|c| !c.is_ascii_digit()) { if let Some(s) = std::str::from_utf8(&r[..e]).ok().and_then(|s| s.parse::<u64>().ok()) { st.lo = st.lo.min(s); st.hi = st.hi.max(s); } } }
        let Some(sg) = signer(&l) else { continue };
        let k = match memo.get(sg) { Some(k) => *k, None => { let k = pk_of(sg).map(|p| rt::head(&p)).filter(|k| list.m.contains_key(k)); memo.insert(sg.to_string(), k); k } };
        let Some(payer) = k else { continue };
        st.listed += 1;
        let Ok(x) = serde_json::from_slice::<Line>(&l) else { st.bad += 1; continue };
        let Some(kind) = rt::counted(x.err.is_none(), x.ixn.iter().map(|s| s.as_str())) else { continue };
        let mut mints: Vec<Pk> = x.mints.iter().filter_map(|m| pk_of(m)).collect();
        mints.sort_unstable(); mints.dedup();
        st.counted += 1;
        let _ = x.signers.len();
        out.push(Row { slot: x.s, idx: x.i as u32, kind, payer, mints });
    }
    let _ = ch.wait();
    st.files += 1;
    out
}
