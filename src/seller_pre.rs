// =====================================================================================================================
// dip100 SELLER (sl1): THE START FILE: the wallets' records after weeks of tape (src/seller.rs `Ws`). Written by src/bin/sl1_replay.rs (the same
// core over the study's tapes) and by the engine itself; read at the arm's start on its own thread. Never in the repo.
//   b"SL1S\x01\0\0\0", u32 length of the JSON head, the head {slot, made_t, n, fields, tapes, own, ..}, n x (u64 wallet = its address' first 8 bytes,
//   22 x f32), u64 xxh3 of all bytes before it. Little endian. Wallets without any record are left out. Read and written in pieces: no second copy
//   in memory.
// =====================================================================================================================
use crate::seller::{Wallets, Ws, WSN};
use std::io::{Read, Write};
use xxhash_rust::xxh3::Xxh3;

pub const MAGIC: [u8; 8] = *b"SL1S\x01\0\0\0";
pub const FIELDS: [&str; WSN] = ["nbuyc", "nsold", "shold", "smult", "pnl", "nclose", "nfol", "sfol", "nd", "sb1", "sb10", "nb1", "nb10", "ncre", "scremax", "ncremax", "usf", "us1", "us10", "usn", "nu", "sfr"];
const REC: usize = 8 + WSN * 4;

#[derive(Clone, Debug)]
pub struct Head { pub slot: u32, pub made_t: u64, pub n: usize, pub j: serde_json::Value }

/// write to `path` (over `path`.tmp and a rename). `slot`: the last slot in the records. -> (wallets, bytes)
pub fn save(path: &str, w: &Wallets, slot: u32, made_t: u64, more: serde_json::Value) -> std::io::Result<(usize, usize)> {
    let n = w.iter().filter(|x| !x.1.is_empty()).count();
    let mut h = serde_json::json!({"slot": slot, "made_t": made_t, "n": n, "fields": FIELDS});
    if let Some(o) = more.as_object() { for (k, v) in o { h[k] = v.clone(); } }
    let h = serde_json::to_vec(&h)?;
    let tmp = format!("{path}.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    let (mut x, mut b, mut total) = (Xxh3::new(), Vec::with_capacity(1 << 20), 0usize);
    b.extend_from_slice(&MAGIC); b.extend_from_slice(&(h.len() as u32).to_le_bytes()); b.extend_from_slice(&h);
    for (k, r) in w.iter().filter(|x| !x.1.is_empty()) {
        b.extend_from_slice(&k.to_le_bytes());
        for v in r.to_arr() { b.extend_from_slice(&v.to_le_bytes()); }
        if b.len() + REC > 1 << 20 { x.update(&b); f.write_all(&b)?; total += b.len(); b.clear(); }
    }
    x.update(&b); f.write_all(&b)?; total += b.len();
    f.write_all(&x.digest().to_le_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok((n, total + 8))
}

/// read it; `room`: more wallets than the file's that fit before the index grows
pub fn load(path: &str, room: usize) -> Result<(Wallets, Head), String> {
    let e = |e: std::io::Error| format!("{path}: {e}");
    let mut f = std::fs::File::open(path).map_err(e)?;
    let size = f.metadata().map_err(e)?.len() as usize;
    let mut x = Xxh3::new();
    let mut hd = [0u8; 12];
    f.read_exact(&mut hd).map_err(e)?;
    if hd[..8] != MAGIC { return Err(format!("{path}: not an SL1S file")); }
    let hl = u32::from_le_bytes(hd[8..].try_into().unwrap()) as usize;
    if hl > 4 << 20 { return Err(format!("{path}: head too long")); }
    let mut hb = vec![0u8; hl];
    f.read_exact(&mut hb).map_err(e)?;
    x.update(&hd); x.update(&hb);
    let j: serde_json::Value = serde_json::from_slice(&hb).map_err(|e| format!("{path}: head: {e}"))?;
    if j["fields"] != serde_json::json!(FIELDS) { return Err(format!("{path}: other fields than this build's")); }
    let (n, slot) = (j["n"].as_u64().ok_or("no n")? as usize, j["slot"].as_u64().ok_or("no slot")? as u32);
    if size != 12 + hl + n * REC + 8 { return Err(format!("{path}: {size} bytes, {n} wallets need {}", 12 + hl + n * REC + 8)); }
    let mut w = Wallets::new(n + room);
    let mut b = vec![0u8; REC * 8192];
    let mut left = n;
    while left > 0 {
        let k = left.min(8192);
        let c = &mut b[..k * REC];
        f.read_exact(c).map_err(e)?;
        x.update(c);
        for r in c.chunks_exact(REC) {
            let mut a = [0f32; WSN];
            for (i, v) in a.iter_mut().enumerate() { *v = f32::from_le_bytes(r[8 + i * 4..12 + i * 4].try_into().unwrap()); if !v.is_finite() { return Err(format!("{path}: a record that is no number")); } }
            let g = w.id(u64::from_le_bytes(r[..8].try_into().unwrap()));
            *w.mt(g) = Ws::from_arr(&a);
        }
        left -= k;
    }
    let mut d = [0u8; 8];
    f.read_exact(&mut d).map_err(e)?;
    if u64::from_le_bytes(d) != x.digest() { return Err(format!("{path}: damaged (its check sum does not fit)")); }
    Ok((w, Head { slot, made_t: j["made_t"].as_u64().unwrap_or(0), n, j }))
}
