// dip100 SELLER (sl1): the study's trade tapes for the offline tool (src/bin/sl1_replay.rs): `<prefix>.tr.bin` (72-byte rows), `<prefix>.keys.bin`
// (32-byte addresses), the launch list (.npy of agent YOUNG's lau.py), the run list (out/runs.txt: run, prefix, tries, launches, the next tape's
// first slot). Reads files, sends nothing. The engine never uses it.
use crate::seller::{std_curve, Row};
use crate::tx::Pk;

/// our wallets (the study's list: never named, their trades never count as others')
pub const OWN: [&str; 4] = ["G27GWaRgSQ8z2VbHDyPxCNaoM4zdXCnJGEC9vV9vc1Pn", "8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA", "EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x", "EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR"];

pub struct RunLine { pub run: String, pub prefix: String, pub lau: String, pub next: u32 }
pub fn runs(path: &str) -> anyhow::Result<Vec<RunLine>> {
    Ok(std::fs::read_to_string(path)?.lines().filter_map(|l| { let p: Vec<&str> = l.split_whitespace().collect(); (p.len() == 5).then(|| RunLine { run: p[0].into(), prefix: p[1].into(), lau: p[3].into(), next: p[4].parse().unwrap_or(0) }) }).collect())
}
/// (mint's 8 bytes, creator's 8 bytes, slot, mayhem)
pub type Launch = (u64, u64, u32, bool);
pub struct Tape { pub rows: Vec<Row>, pub launches: Vec<Launch>, pub keys: Vec<Pk>, pub s0: u32, pub s1: u32, pub bad_coins: usize, pub late_bad: usize }

/// one tape: its trades as one row per (tx, coin), in chain order. `whole_bad`: coins that ever leave the standard curve are left out as a
/// whole (the study); else their rows stay, marked (what a live stream shows)
pub fn load(r: &RunLine, whole_bad: bool) -> anyhow::Result<Tape> {
    let kb = std::fs::read(format!("{}.keys.bin", r.prefix))?;
    let keys: Vec<Pk> = kb.chunks_exact(32).map(|c| c.try_into().unwrap()).collect();
    let tb = std::fs::read(format!("{}.tr.bin", r.prefix))?;
    #[derive(Clone, Copy)]
    struct T { s: u32, i: u16, j: u8, fl: u8, mint: u32, user: u32, sol: u64, vsol: u64, vtok: u64, fee: u32 }
    let u4 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u8_ = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let mut t: Vec<T> = tb.chunks_exact(72).map(|b| T { s: u4(b, 0), i: u16::from_le_bytes([b[4], b[5]]), j: b[6], fl: b[7], mint: u4(b, 8), user: u4(b, 12), sol: u8_(b, 20), vsol: u8_(b, 36), vtok: u8_(b, 44), fee: u4(b, 60) }).collect();
    drop(tb);
    let mut bad = vec![false; keys.len()];
    for x in &t { if !std_curve(x.vsol, x.vtok) { bad[x.mint as usize] = true; } }
    if whole_bad { t.retain(|x| !bad[x.mint as usize]); }
    if r.next > 0 { t.retain(|x| x.s < r.next); }
    t.sort_by_key(|x| (x.mint, x.s, x.i, x.j));
    let mut rows: Vec<(u32, u32, u32, Row)> = Vec::with_capacity(t.len());
    let (mut z, mut late_bad) = (0usize, 0usize);
    while z < t.len() {
        let p = t[z];
        let mut y = z;
        while y + 1 < t.len() && t[y + 1].mint == p.mint && t[y + 1].s == p.s && t[y + 1].i == p.i { y += 1; }
        let l = t[y];
        let std = t[z..=y].iter().all(|x| std_curve(x.vsol, x.vtok));
        if z > 0 && t[z - 1].mint == p.mint && !std { late_bad += 1; }
        let pre = p.vsol as f64 - if p.fl & 1 != 0 { p.sol as f64 } else { -(p.sol as f64) };
        rows.push((p.s, p.i as u32, p.mint, Row { slot: p.s, idx: p.i as u32, mint: keys[p.mint as usize], user: keys[l.user as usize], fee: p.fee, vsol: l.vsol, vtok: l.vtok, pre, std }));
        z = y + 1;
    }
    drop(t);
    rows.sort_by_key(|r| (r.0, r.1, r.2));
    let launches = if r.lau.is_empty() { Vec::new() } else { launches(&r.lau)? };
    let (s0, mut s1) = (rows.first().map_or(0, |r| r.0), rows.last().map_or(0, |r| r.0));
    if r.next > 0 { s1 = s1.min(r.next); }
    Ok(Tape { rows: rows.into_iter().map(|r| r.3).collect(), launches, keys, s0, s1, bad_coins: bad.iter().filter(|b| **b).count(), late_bad })
}

/// the launch list: agent YOUNG's .npy (lau.py), or the collector's own launches.jsonl of a tape (finished or still growing), read by the same rule
pub fn launches(path: &str) -> anyhow::Result<Vec<Launch>> {
    let lb = std::fs::read(path)?;
    if !path.ends_with(".jsonl") {
        let u4 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let u8_ = |b: &[u8], o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let o = 10 + u16::from_le_bytes([lb[8], lb[9]]) as usize;
        return Ok(lb[o..].chunks_exact(32).map(|b| (u8_(b, 0), u8_(b, 8), u4(b, 16), b[22] != 0)).collect());
    }
    let h8 = |s: &str| -> Option<u64> { let v = bs58::decode(s).into_vec().ok()?; (v.len() == 32).then(|| u64::from_le_bytes(v[..8].try_into().unwrap())) };
    let (mut v, mut may): (Vec<Launch>, rustc_hash::FxHashSet<u64>) = Default::default();
    for l in lb.split(|c| *c == b'\n') {
        // (a growing file's last line may be half written)
        let Ok(d) = serde_json::from_slice::<serde_json::Value>(l) else { continue };
        let Some(m) = d["mint"].as_str().and_then(h8) else { continue };
        if d["ixn"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str().is_some_and(|x| x.contains("Mayhem")))) { may.insert(m); }
        let bad = match &d["err"] { serde_json::Value::Null => false, serde_json::Value::Bool(b) => *b, serde_json::Value::String(s) => !s.is_empty(), _ => true };
        if bad || d.get("uri").is_none() { continue; }
        let (Some(u), Some(s)) = (d["user"].as_str().and_then(h8), d["slot"].as_u64()) else { continue };
        v.push((m, u, s as u32, false));
    }
    for x in v.iter_mut() { x.3 = may.contains(&x.0); }
    Ok(v)
}
