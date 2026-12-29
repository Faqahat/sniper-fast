// dip115: WALLETS ASLEEP. A start file knows 1.5 million wallets; in a day a run meets a few hundred thousand of them. The others' records need not lie in memory: they stand in a file of our own, sorted by the wallet's number, that nobody else can open
// or change (it loses its name the moment it is made and is gone with the process). The first time a wallet is met its record is read, two reads of the machine's file cache (a few microseconds), and from then on it lives in the table like any other.
// The numbers are the file's own bytes: nothing is rounded, dropped or counted differently. The memory the file cache takes is given back by the system whenever something else needs it. A read that fails is told, never taken for "a wallet nobody knows".
use std::fs::File;
use std::io::{BufWriter, Error, Result, Write};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// keys looked through at once
const B: usize = 64;
pub struct Sleep<const N: usize> { f: File, n: usize, first: Vec<u64>, us: Times, slow_ms: AtomicU32 }
/// how long the looks into the file took: how many, by quarter powers of two of a nanosecond, the longest
pub struct Times { h: [AtomicU32; 160], worst: AtomicU64 }
impl Default for Times { fn default() -> Times { Times { h: std::array::from_fn(|_| AtomicU32::new(0)), worst: AtomicU64::new(0) } } }
impl Times {
    fn add(&self, ns: u64) { self.h[((ns.max(1) as f64).log2() * 4.0).min(159.0) as usize].fetch_add(1, Relaxed); self.worst.fetch_max(ns, Relaxed); }
    /// looks, median, 99 % and the longest in us (the first two to a fifth)
    pub fn us(&self) -> (u64, f32, f32, f32) { let h: Vec<u64> = self.h.iter().map(|x| x.load(Relaxed) as u64).collect(); let n: u64 = h.iter().sum(); let at = |q: f64| { let mut c = 0; for (i, x) in h.iter().enumerate() { c += x; if n > 0 && c as f64 >= q * n as f64 { return (((i as f64 + 1.0) / 4.0).exp2() / 1e3) as f32; } } 0.0 }; (n, at(0.5), at(0.99), self.worst.load(Relaxed) as f32 / 1e3) }
}
fn bad(s: String) -> Error { Error::other(s) }
/// a file of our own that loses its name the moment it is made
fn nameless(dir: &std::path::Path) -> Result<File> {
    static NR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); let name = dir.join(format!(".asleep-{}-{}.tmp", std::process::id(), NR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let f = File::options().read(true).write(true).create_new(true).open(&name)?; std::fs::remove_file(&name)?; Ok(f)
}
impl<const N: usize> Sleep<N> {
    /// the rows of `src` (from byte `at`, N bytes each, row i belongs to wallet `k[i]`) into a nameless file in the folder `dir`; `ok`: is that a record? No second copy of them in memory
    pub fn make(dir: &std::path::Path, k: &[u64], src: &File, at: u64, ok: &mut dyn FnMut(&[u8]) -> bool) -> Result<Sleep<N>> {
        let n = k.len(); if n >= 1 << 31 { return Err(bad(format!("{n} wallets"))); } let mut p: Vec<u32> = (0..n as u32).collect(); if !k.is_sorted() { p.sort_unstable_by_key(|i| k[*i as usize]); }
        if let Some(i) = (1..n).find(|i| k[p[*i] as usize] == k[p[*i - 1] as usize]) { return Err(bad(format!("a wallet stands in it twice (row {})", p[i]))); }
        let mut o = BufWriter::with_capacity(1 << 20, nameless(dir)?);
        for i in &p { o.write_all(&k[*i as usize].to_le_bytes())?; }
        // (rows that already stand one behind the other are read in one piece)
        const M: usize = 4096; let mut b = vec![0u8; M * N]; let mut i = 0;
        while i < n { let mut c = 1; while c < M && i + c < n && p[i + c] == p[i] + c as u32 { c += 1; } let b = &mut b[..c * N]; src.read_exact_at(b, at + p[i] as u64 * N as u64)?; if let Some(q) = b.chunks_exact(N).position(|x| !ok(x)) { return Err(bad(format!("wallet {}: a record that is no number", p[i] as usize + q))); } o.write_all(b)?; i += c; }
        let f = o.into_inner().map_err(|e| e.into_error())?; Ok(Sleep { f, n, us: Times::default(), slow_ms: AtomicU32::new(0), first: p.iter().step_by(B).map(|i| k[*i as usize]).collect() })
    }
    /// the same from rows that are made one by one (`k` in rising order): `row(i, out)` puts wallet i's N bytes behind what `out` holds
    pub fn of(dir: &std::path::Path, k: &[u64], row: &mut dyn FnMut(usize, &mut Vec<u8>)) -> Result<Sleep<N>> {
        let n = k.len(); if n >= 1 << 31 || k.windows(2).any(|w| w[0] >= w[1]) { return Err(bad(format!("{n} wallets, or not in order"))); }
        let mut o = BufWriter::with_capacity(1 << 20, nameless(dir)?); for x in k { o.write_all(&x.to_le_bytes())?; } let mut b = Vec::new();
        for i in 0..n { row(i, &mut b); if b.len() != N * (i % 512 + 1) { return Err(bad(format!("wallet {i}: a record of another length"))); } if i % 512 == 511 { o.write_all(&b)?; b.clear(); } } o.write_all(&b)?;
        let f = o.into_inner().map_err(|e| e.into_error())?; Ok(Sleep { f, n, us: Times::default(), slow_ms: AtomicU32::new(0), first: k.iter().step_by(B).copied().collect() })
    }
    pub fn len(&self) -> usize { self.n }
    pub fn is_empty(&self) -> bool { self.n == 0 }
    /// for tests: the file cut short; a disk that takes so many ms a look
    #[doc(hidden)]
    pub fn cut_for_test(&self, n: u64) { self.f.set_len(n).unwrap(); }
    #[doc(hidden)]
    pub fn slow_for_test(&self, ms: u32) { self.slow_ms.store(ms, Relaxed); }
    pub fn us(&self) -> (u64, f32, f32, f32) { self.us.us() }
    pub fn bytes(&self) -> usize { self.first.capacity() * 8 }
    /// the wallet's record as the start file had it
    pub fn find(&self, h: u64) -> Result<Option<[u8; N]>> { Ok(self.row_of(h)?.map(|x| x.1)) }
    /// the same with the row it stands in
    pub fn row_of(&self, h: u64) -> Result<Option<(usize, [u8; N])>> { let t = std::time::Instant::now(); let s = self.slow_ms.load(Relaxed); if s > 0 { std::thread::sleep(std::time::Duration::from_millis(s as u64)); } let r = self.look(h); self.us.add(t.elapsed().as_nanos() as u64); r }
    fn look(&self, h: u64) -> Result<Option<(usize, [u8; N])>> {
        let i = self.first.partition_point(|x| *x <= h); if i == 0 { return Ok(None); } let a = (i - 1) * B; let c = B.min(self.n - a); let mut b = [0u8; 8 * B]; self.f.read_exact_at(&mut b[..8 * c], 8 * a as u64)?;
        let (mut lo, mut hi) = (0, c); while lo < hi { let m = (lo + hi) / 2; if u64::from_le_bytes(b[8 * m..8 * m + 8].try_into().unwrap()) < h { lo = m + 1; } else { hi = m; } } if lo == c || b[8 * lo..8 * lo + 8] != h.to_le_bytes() { return Ok(None); }
        let mut r = [0u8; N]; self.f.read_exact_at(&mut r, (8 * self.n + (a + lo) * N) as u64)?; Ok(Some((a + lo, r)))
    }
    /// rows from .. from + c: the wallets, their records one behind the other
    pub fn rows(&self, from: usize, c: usize) -> Result<(Vec<u64>, Vec<u8>)> {
        let c = c.min(self.n.saturating_sub(from)); let mut k = vec![0u8; 8 * c]; self.f.read_exact_at(&mut k, 8 * from as u64)?; let mut b = vec![0u8; c * N]; self.f.read_exact_at(&mut b, (8 * self.n + from * N) as u64)?; Ok((k.chunks_exact(8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).collect(), b))
    }
}
