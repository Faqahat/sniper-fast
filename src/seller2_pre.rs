// =====================================================================================================================
// dip111 SELLER2 (sl2): THE START FILE of what this score knows of the wallets beyond YOUNG's records (src/seller_pre.rs, SL1S): how their tries went
// (`Wt`). Same rules: written by sl2_replay after weeks of tape and by the engine itself, never in the repo; read on the arm's own thread.
//   b"SL2S\x01\0\0\0", u32 length of the JSON head {slot, made_t, n, fields, ..}, n x (u64 wallet, f32 tn, f32 tv1, f32 tv10, u32 slot), u64 xxh3 of all bytes before it
// =====================================================================================================================
use super::{Wt, Wts};
use xxhash_rust::xxh3::xxh3_64;

pub const MAGIC: [u8; 8] = *b"SL2S\x01\0\0\0";
pub const FIELDS: [&str; 4] = ["tn", "tv1", "tv10", "slot"];
const REC: usize = 24;

/// write to `path` (over `path`.tmp and a rename). `slot`: the last slot in the records. -> (wallets, bytes)
pub fn save(path: &str, w: &Wts, slot: u32, made_t: u64, more: serde_json::Value) -> std::io::Result<(usize, usize)> {
    use std::io::Write;
    let full = |x: &(u64, &Wt)| x.1.slot != 0;
    let n = w.iter().filter(full).count();
    let mut h = serde_json::json!({"slot": slot, "made_t": made_t, "n": n, "fields": FIELDS});
    if let Some(o) = more.as_object() { for (k, v) in o { h[k] = v.clone(); } }
    let h = serde_json::to_vec(&h)?;
    let mut b = Vec::with_capacity(20 + h.len() + n * REC);
    b.extend_from_slice(&MAGIC); b.extend_from_slice(&(h.len() as u32).to_le_bytes()); b.extend_from_slice(&h);
    for (k, r) in w.iter().filter(full) { b.extend_from_slice(&k.to_le_bytes()); for v in [r.tn, r.tv1, r.tv10] { b.extend_from_slice(&v.to_le_bytes()); } b.extend_from_slice(&r.slot.to_le_bytes()); }
    let x = xxh3_64(&b); b.extend_from_slice(&x.to_le_bytes());
    let tmp = format!("{path}.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&b)?; f.sync_all()?; drop(f);
    std::fs::rename(&tmp, path)?;
    Ok((n, b.len()))
}
/// read it; `room`: more wallets than the file's that fit before the index grows. -> (the records, their last slot, the head)
pub fn load(path: &str, room: usize) -> Result<(Wts, u32, serde_json::Value), String> {
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let e = |s: &str| format!("{path}: {s}");
    if b.len() < 20 || b[..8] != MAGIC { return Err(e("not an SL2S file")); }
    let hl = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let j: serde_json::Value = serde_json::from_slice(b.get(12..12 + hl).ok_or(e("its head ends too early"))?).map_err(|x| e(&format!("head: {x}")))?;
    if j["fields"] != serde_json::json!(FIELDS) { return Err(e("other fields than this build's")); }
    let (n, slot) = (j["n"].as_u64().ok_or(e("no n"))? as usize, j["slot"].as_u64().ok_or(e("no slot"))? as u32);
    if b.len() != 12 + hl + n * REC + 8 { return Err(e(&format!("{} bytes, {n} wallets need {}", b.len(), 12 + hl + n * REC + 8))); }
    let z = b.len() - 8;
    if xxh3_64(&b[..z]) != u64::from_le_bytes(b[z..].try_into().unwrap()) { return Err(e("damaged (its check sum does not fit)")); }
    let mut w = Wts::with_room(n + room);
    for r in b[12 + hl..z].chunks_exact(REC) {
        let f = |o: usize| f32::from_le_bytes(r[o..o + 4].try_into().unwrap());
        let x = Wt { tn: f(8), tv1: f(12), tv10: f(16), slot: u32::from_le_bytes(r[20..24].try_into().unwrap()) };
        if !(x.tn.is_finite() && x.tv1.is_finite() && x.tv10.is_finite()) || x.slot > slot { return Err(e("a record that cannot be")); }
        w.put(u64::from_le_bytes(r[..8].try_into().unwrap()), x);
    }
    Ok((w, slot, j))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sl2_start_file() {
        let p = std::env::temp_dir().join(format!("sl2pre_{}.sl2s", std::process::id())); let p = p.to_str().unwrap();
        let mut w = Wts::default();
        w.put(7, Wt { tn: 1.5, tv1: -0.25, tv10: 0.5, slot: 90 }); w.put(9, Wt { tn: 3.0, tv1: 0.0, tv10: 0.0, slot: 100 }); w.id(11); // (11 never had a record)
        assert_eq!(save(p, &w, 100, 5, serde_json::json!({"by": "t"})).unwrap().0, 2);
        let (r, s, j) = load(p, 10).unwrap();
        assert_eq!((r.len(), s, r.get(7), r.get(9), r.get(11), j["by"].as_str()), (2, 100, w.get(7), w.get(9), Wt::default(), Some("t")));
        let mut b = std::fs::read(p).unwrap(); let k = b.len() - 20; b[k] ^= 1; std::fs::write(p, &b).unwrap();
        assert!(load(p, 0).unwrap_err().contains("damaged"));
        b.truncate(b.len() - 1); std::fs::write(p, &b).unwrap(); assert!(load(p, 0).unwrap_err().contains("bytes"));
        // another build's fields: refused by name, though the file is whole
        save(p, &w, 100, 5, serde_json::Value::Null).unwrap(); let b = std::fs::read(p).unwrap(); let (z, k) = (b.len() - 8, b.windows(3).position(|x| x == b"tv1").unwrap());
        let mut c = b[..z].to_vec(); c[k + 2] = b'9'; let x = xxh3_64(&c); c.extend_from_slice(&x.to_le_bytes()); std::fs::write(p, &c).unwrap(); assert!(load(p, 0).unwrap_err().contains("other fields"));
        std::fs::write(p, b"SL1S\x01\0\0\0aaaaaaaaaaaaaaaaaaaa").unwrap(); assert!(load(p, 0).unwrap_err().contains("not an SL2S"));
        std::fs::remove_file(p).unwrap();
    }
}
