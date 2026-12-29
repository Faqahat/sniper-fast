// dip115: a table whose start file sleeps against the same table in memory, to the bit
use super::*;
use std::io::Write as _;
struct R(u64);
impl R { fn n(&mut self, m: u64) -> u64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (self.0 >> 33) % m } }
fn rec(r: &mut R) -> [u8; REC_BYTES] {
    let mut b = [0u8; REC_BYTES]; for i in 0..27 { let v = if r.n(3) == 0 { 0.0f32 } else { r.n(100_000) as f32 / 777.0 - 20.0 }; b[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes()); } for i in 27..31 { b[4 * i..4 * i + 4].copy_from_slice(&(r.n(1_000_000) as u32).to_le_bytes()); } b
}
fn file(k: &[u64], v: &[[u8; REC_BYTES]], name: &str) -> (std::path::PathBuf, std::fs::File) {
    let d = std::env::temp_dir().join(format!("dip115-asleep-{}-{name}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); let p = d.join("a"); let mut f = std::fs::File::create(&p).unwrap(); f.write_all(b"headhead!").unwrap(); for x in k { f.write_all(&x.to_le_bytes()).unwrap(); } for x in v { f.write_all(x).unwrap(); } drop(f); (d, std::fs::File::open(p).unwrap())
}
#[test]
fn dip115_sleeping_wallets_are_the_same() {
    for (seed, n, sorted) in [(1u64, 0usize, false), (2, 1, false), (3, 63, false), (4, 64, true), (5, 65, false), (6, 9_000, false), (7, 9_000, true)] {
        let mut r = R(seed); let mut k: Vec<u64> = (0..n).map(|_| r.n(1 << 30) << 21 | r.n(1 << 21) | 2).collect(); k.sort_unstable(); k.dedup(); if !sorted { for i in (1..k.len()).rev() { let j = r.n(i as u64 + 1) as usize; k.swap(i, j); } } let v: Vec<_> = k.iter().map(|_| rec(&mut r)).collect();
        let (d, f) = file(&k, &v, &seed.to_string()); let s = Sleep::<REC_BYTES>::make(&d, &k, &f, 9 + 8 * k.len() as u64, &mut |_| true).unwrap(); assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "our file has no name"); std::fs::write(d.join("a"), b"another file now").unwrap();
        let mut a = Recs::new(16); for (k, v) in k.iter().zip(&v) { a.put(*k, v); } let mut b = Recs::asleep(s); assert_eq!((a.len(), b.len(), b.awake()), (k.len(), k.len(), 0));
        // half of them and some new ones are met; what happens to one happens to its twin
        for _ in 0..n / 2 + 20 { let h = if k.is_empty() || r.n(5) == 0 { r.n(1 << 40) | 1 << 60 } else { k[r.n(k.len() as u64) as usize] }; let (p, q) = (a.gid(h), b.gid(h)); assert_eq!(a.get(p), b.get(q)); let z = r.n(9) as f32; match r.n(4) { 0 => { a.wm(p).nsold += z; b.wm(q).nsold += z; } 1 => { a.xm(p).tv += z; b.xm(q).tv += z; } 2 => { a.dec(p, 1_000_000); b.dec(q, 1_000_000); } _ => {} } }
        assert!(b.sick.is_none() && a.len() == b.len() && (n < 100 || b.awake() < n * 3 / 4)); let t = 1_000_100;
        // the day's file: the same wallets, the same bytes; one that wakes between the list and its turn stands as it is then, once
        let (za, mut zb) = (a.kept(t), b.kept(t)); let mut c = 0; while !b.kept_more(&mut zb, 100).unwrap() { c += 1; if c % 3 == 0 && !k.is_empty() { let h = k[r.n(k.len() as u64) as usize]; a.gid(h); b.gid(h); } } let new: Vec<u64> = k.iter().copied().take(5).collect(); for h in new { let (p, q) = (a.gid(h), b.gid(h)); a.wm(p).sfol += 3.0; b.wm(q).sfol += 3.0; }
        let read = |w: &Recs, z: &Kept, step: usize| { let mut o = Vec::new(); let mut i = 0; while i < z.has.len() { let j = (i + step).min(z.has.len()); o.extend(w.kept_bytes(z, i, j).unwrap()); i = j; } let mut v: Vec<(u64, Vec<u8>)> = z.keys.iter().copied().zip(o.chunks_exact(REC_BYTES).map(|x| x.to_vec())).collect(); v.sort(); v };
        let (x, y) = (read(&a, &za, usize::MAX >> 1), read(&b, &zb, 77)); assert_eq!(x.len(), y.len()); assert!(x == y); assert!(n < 100 || x.len() > n / 2); std::fs::remove_dir_all(d).unwrap();
    }
}
#[test]
fn dip115_sleeping_wallets_bad_files() {
    let mut r = R(9); let k = [5u64, 9, 5]; let v: Vec<_> = k.iter().map(|_| rec(&mut r)).collect(); let (d, f) = file(&k, &v, "bad"); let go = |k: &[u64], at: u64, ok: bool| Sleep::<REC_BYTES>::make(&d, k, &f, at, &mut |_| ok).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(go(&k, 33, true).contains("twice")); assert!(go(&k[..2], 33, false).contains("no number")); assert!(!go(&k[..2], 33 + 200, true).is_empty(), "shorter than its head says"); assert!(go(&k[..2], 33, true).is_empty()); assert!(Sleep::<REC_BYTES>::make(&d.join("none"), &k[..2], &f, 33, &mut |_| true).is_err()); std::fs::remove_dir_all(d).unwrap();
}
