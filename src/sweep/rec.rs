// =====================================================================================================================
// dip112 SWEEP (sw1): THE SELLERS' RECORDS: every sale of a holder the arm looked at, with what a 0.49 try behind it paid at our landing places (walk.rs, the study's 256
// patterns, deadline s, 2 quiet slots, 25 at most). 15 inputs of a row come from his earlier sales: only those 30 slots old or more (their result is known) and not older
// than 2,000,000 slots (~5 days), the last 400. Port of the study's src/rec.py.
// THE START FILE, SW1S: b"SW1S\x01\0\0\0", u32 length of the JSON head {slot, made_t, n, ..}, n records of 48 bytes, u64 xxh3 of all bytes before it.
// =====================================================================================================================
use rustc_hash::FxHashMap;
use std::io::{Read, Write};
use xxhash_rust::xxh3::Xxh3;

pub const LAG: u32 = 30;
pub const WIN: u32 = 2_000_000;
const HALF: f64 = 400_000.0;
const LAST: usize = 400;
pub const MAGIC: [u8; 8] = *b"SW1S\x01\0\0\0";
const REC: usize = 48;

/// one sale: the wallet, the coin (as i64, the study's order), its slot; the part of the patterns that bought, plain and cautious over all of them, the part of his bag; its kind (1: he had sold before, after his last
/// buy) and the slots since then
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ev { pub g: u64, pub m: u64, pub s: u32, pub f: f32, pub p: f32, pub a: f32, pub q: f32, pub kind: u32, pub gap: u32 }
/// his clock: (kind, slots since his last sale or buy), from the two ages (-1: none)
pub fn kind_gap(dbuy: i64, dsell: i64) -> (u32, u32) { let k = dsell >= 0 && (dsell <= dbuy || dbuy < 0); (k as u32, (if k { dsell } else { dbuy }).clamp(0, 100_000) as u32) }

#[derive(Clone, Debug, Default)]
pub struct Recs { w: FxHashMap<u64, Vec<Ev>>, n: usize }
impl Recs {
    pub fn len(&self) -> usize { self.n }
    pub fn is_empty(&self) -> bool { self.n == 0 }
    pub fn wallets(&self) -> usize { self.w.len() }
    /// (kept in the study's order: slot, then coin)
    pub fn add(&mut self, e: Ev) {
        let v = self.w.entry(e.g).or_default();
        let k = (e.s, e.m as i64);
        let i = v.partition_point(|x| (x.s, x.m as i64) <= k);
        v.insert(i, e);
        self.n += 1;
    }
    /// what is too old for every later slot goes
    pub fn trim(&mut self, now: u32) {
        let mut gone = 0;
        self.w.retain(|_, v| { let k = v.partition_point(|x| x.s as u64 + WIN as u64 <= now as u64); if k > 0 { v.drain(..k); gone += k; } !v.is_empty() });
        self.n -= gone;
    }
    pub fn iter(&self) -> impl Iterator<Item = &Ev> { self.w.values().flatten() }
    /// the 15 inputs of a row: wallet `g`, target slot `s`, his clock there
    pub fn row(&self, g: u64, s: u32, kind: u32, gap: u32, o: &mut [f32]) {
        o[..13].fill(0.0);
        o[13] = kind as f32; o[14] = gap as f32;
        let v = self.w.get(&g).map_or(&[][..], |v| v);
        let e = v.partition_point(|x| x.s + LAG <= s);
        let b = v.partition_point(|x| x.s as u64 + WIN as u64 <= s as u64).max(e.saturating_sub(LAST));
        if e <= b { o[9] = -1.0; return; }
        let (mut sn, mut sw, mut sf, mut sp, mut sa, mut wf, mut wp, mut wa, mut sq, mut so) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
        let (mut nc, mut lm, mut at, mut ge, mut w3) = (0u32, None, 0f64, 0f64, 0f64);
        let g0 = gap as i64;
        let wd = 2f64.max(0.15 * g0 as f64);
        for x in &v[b..e] {
            let w = 0.5f64.powf((s - x.s) as f64 / HALF);
            let (f, p, a) = (x.f as f64, x.p as f64, x.a as f64);
            sn += 1.0; sw += w; sf += f; sp += p; sa += a; wf += w * f; wp += w * p; wa += w * a; sq += x.q as f64; so += (f > 0.0) as u8 as f64;
            if lm != Some(x.m) { nc += 1; lm = Some(x.m); }
            if x.kind == kind {
                let d = x.gap as i64;
                if d >= g0 - 1 { ge += 1.0; }
                if d == g0 { at += 1.0; } else if (d - g0).abs() == 1 { at += 0.5; }
                if (d - g0).abs() as f64 <= wd { w3 += 1.0; }
            }
        }
        let r = [sn, sw, sf / (sn + 2.0), 1e3 * sp / (sf + 1.0), 1e3 * sa / (sf + 1.0), 1e3 * wp / (wf + 1.0), 1e3 * wa / (wf + 1.0), sq / sn, so / sn, (s - v[e - 1].s) as f64, nc as f64, (at / 2.0) / (ge + 1.0), (w3 / (2.0 * wd + 1.0)) / (ge + 1.0)];
        for (o, r) in o.iter_mut().zip(r) { *o = r as f32; }
    }
}

#[derive(Clone, Debug)]
pub struct Head { pub slot: u32, pub made_t: u64, pub n: usize, pub j: serde_json::Value }
/// write to `path` (over `path`.tmp and a rename). `slot`: every sale up to it is in the records -> (sales, bytes)
pub fn save(path: &str, r: &Recs, slot: u32, made_t: u64, more: serde_json::Value) -> std::io::Result<(usize, usize)> {
    let mut v: Vec<&Ev> = r.iter().filter(|e| e.s as u64 + WIN as u64 > slot as u64).collect();
    v.sort_by_key(|e| (e.g, e.s, e.m as i64));
    let mut h = serde_json::json!({"slot": slot, "made_t": made_t, "n": v.len(), "first": v.iter().map(|e| e.s).min()});
    if let Some(o) = more.as_object() { for (k, x) in o { h[k] = x.clone(); } }
    let h = serde_json::to_vec(&h)?;
    let mut b = Vec::with_capacity(20 + h.len() + v.len() * REC);
    b.extend_from_slice(&MAGIC); b.extend_from_slice(&(h.len() as u32).to_le_bytes()); b.extend_from_slice(&h);
    for e in &v { b.extend(e.g.to_le_bytes()); b.extend(e.m.to_le_bytes()); b.extend(e.s.to_le_bytes()); for x in [e.f, e.p, e.a, e.q] { b.extend(x.to_le_bytes()); } b.extend(e.kind.to_le_bytes()); b.extend(e.gap.to_le_bytes()); b.extend(0u32.to_le_bytes()); }
    let mut x = Xxh3::new(); x.update(&b); let d = x.digest();
    b.extend(d.to_le_bytes());
    let tmp = format!("{path}.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&b)?; f.sync_all()?; drop(f);
    std::fs::rename(&tmp, path)?;
    Ok((v.len(), b.len()))
}
/// only the head: which slot does a start file end at?
pub fn head(path: &str) -> Result<serde_json::Value, String> {
    let e = |e: std::io::Error| format!("{path}: {e}");
    let mut f = std::fs::File::open(path).map_err(e)?;
    let mut h = [0u8; 12];
    f.read_exact(&mut h).map_err(e)?;
    if h[..8] != MAGIC { return Err(format!("{path}: not an SW1S file")); }
    let n = u32::from_le_bytes(h[8..].try_into().unwrap()) as usize;
    if n > 1 << 20 { return Err(format!("{path}: head too long")); }
    let mut b = vec![0u8; n];
    f.read_exact(&mut b).map_err(e)?;
    serde_json::from_slice(&b).map_err(|e| format!("{path}: head: {e}"))
}
pub fn parse(b: &[u8]) -> Result<(Recs, Head), String> {
    if b.len() < 20 || b[..8] != MAGIC { return Err("not an SW1S file".into()); }
    let hl = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let j: serde_json::Value = serde_json::from_slice(b.get(12..12 + hl).ok_or("the file ends too early")?).map_err(|e| format!("head: {e}"))?;
    let (n, slot) = (j["n"].as_u64().ok_or("no n")? as usize, j["slot"].as_u64().ok_or("no slot")? as u32);
    if n.checked_mul(REC).and_then(|x| x.checked_add(12 + hl + 8)) != Some(b.len()) { return Err(format!("{} bytes do not hold {n} sales", b.len())); }
    let mut x = Xxh3::new(); x.update(&b[..b.len() - 8]);
    if x.digest() != u64::from_le_bytes(b[b.len() - 8..].try_into().unwrap()) { return Err("damaged (its check sum does not fit)".into()); }
    let mut r = Recs::default();
    let u4 = |c: &[u8], a: usize| u32::from_le_bytes(c[a..a + 4].try_into().unwrap());
    let f4 = |c: &[u8], a: usize| f32::from_le_bytes(c[a..a + 4].try_into().unwrap());
    for c in b[12 + hl..b.len() - 8].chunks_exact(REC) {
        let e = Ev { g: u64::from_le_bytes(c[..8].try_into().unwrap()), m: u64::from_le_bytes(c[8..16].try_into().unwrap()), s: u4(c, 16), f: f4(c, 20), p: f4(c, 24), a: f4(c, 28), q: f4(c, 32), kind: u4(c, 36), gap: u4(c, 40) };
        if [e.f, e.p, e.a, e.q].iter().any(|x| !x.is_finite()) || e.s > slot || e.kind > 1 { return Err("a sale that is no number".into()); }
        r.add(e);
    }
    Ok((r, Head { slot, made_t: j["made_t"].as_u64().unwrap_or(0), n, j }))
}
pub fn load(path: &str) -> Result<(Recs, Head), String> { parse(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}")) }

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(s: u32, m: u64, f: f32, p: f32, kind: u32, gap: u32) -> Ev { Ev { g: 5, m, s, f, p, a: p - 0.01, q: 0.5, kind, gap } }
    #[test]
    fn sw1_record_of_a_seller() {
        let mut r = Recs::default();
        let mut o = [9f32; 15];
        r.row(5, 1_000, 1, 4, &mut o); assert_eq!((o[0], o[9], o[13], o[14]), (0.0, -1.0, 1.0, 4.0), "nothing known of him");
        // (added late and out of order: kept by slot)
        for e in [ev(900, 2, 0.5, 0.02, 0, 7), ev(700, 1, 0.0, 0.0, 1, 5), ev(971, 3, 1.0, 9.0, 1, 4)] { r.add(e); }
        r.row(5, 1_000, 1, 4, &mut o);
        assert_eq!((o[0], o[9], o[10]), (2.0, 100.0, 2.0), "the one 29 slots ago is not known yet");
        assert!((o[2] - 0.5 / 4.0).abs() < 1e-7 && (o[3] - 20.0 / 1.5).abs() < 1e-5 && (o[4] - 10.0 / 1.5).abs() < 1e-5 && o[7] == 0.5 && o[8] == 0.5);
        // his clock: of his part sales one came 5 slots after the one before: at 4 it counts half, a wait of 4 - 1 or more is one
        assert!((o[11] - 0.25 / 2.0).abs() < 1e-7 && (o[12] - (1.0 / 5.0) / 2.0).abs() < 1e-7);
        r.row(5, 1_001, 1, 4, &mut o); assert_eq!((o[0], o[9]), (3.0, 30.0));
        // two million slots later they are forgotten
        r.row(5, 700 + WIN, 1, 4, &mut o); assert_eq!(o[0], 2.0);
        r.trim(700 + WIN); assert_eq!((r.len(), r.wallets()), (2, 1)); r.trim(971 + WIN); assert!(r.is_empty() && r.wallets() == 0);
        // the last 400 only
        for i in 0..500 { r.add(ev(10_000 + i, i as u64 / 2, 1.0, 0.0, 0, 1)); } r.row(5, 20_000, 0, 1, &mut o); assert_eq!((o[0], o[10]), (400.0, 200.0));
        assert_eq!((kind_gap(5, -1), kind_gap(-1, 3), kind_gap(3, 3), kind_gap(3, 9), kind_gap(200_000, -1), kind_gap(-1, -1)), ((0, 5), (1, 3), (1, 3), (0, 3), (0, 100_000), (0, 0)));
    }
    #[test]
    fn sw1_start_file() {
        let d = std::env::temp_dir().join(format!("sw1s_{}", std::process::id())); std::fs::create_dir_all(&d).unwrap();
        let f = d.join("x.sw1s"); let f = f.to_str().unwrap();
        let mut r = Recs::default(); for (i, e) in [ev(900, 2, 0.5, 0.02, 0, 7), ev(700, 1, 0.0, 0.0, 1, 5)].into_iter().enumerate() { r.add(Ev { g: i as u64 + 1, ..e }); }
        assert_eq!(save(f, &r, 950, 12, serde_json::json!({"by": "t"})).unwrap().0, 2);
        let (q, h) = load(f).unwrap(); assert_eq!((h.slot, h.made_t, h.n, h.j["by"].as_str(), head(f).unwrap()["slot"].as_u64()), (950, 12, 2, Some("t"), Some(950)));
        let v = |r: &Recs| { let mut v: Vec<Ev> = r.iter().copied().collect(); v.sort_by_key(|e| e.g); v }; assert_eq!(v(&q), v(&r));
        let b = std::fs::read(f).unwrap(); for n in 0..b.len() { assert!(parse(&b[..n]).is_err(), "cut at {n}"); }
        let mut c = b.clone(); let k = c.len() - 20; c[k] ^= 1; assert!(parse(&c).unwrap_err().contains("damaged"));
        assert_eq!(save(f, &r, 700 + WIN, 12, serde_json::Value::Null).unwrap().0, 1, "what is too old is not written");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
