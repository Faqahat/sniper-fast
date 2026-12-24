// The frozen rule B of LPFEES (rules.py `big`, sha of the frozen text fecb5e94...), ported line by line for the check "same pools, same
// numbers". It looks at a pool's whole path with hindsight, exactly as the study did; the bot itself decides with core.rs.
// Known weakness, kept here on purpose: `end` takes the last trade BEFORE the operator's withdrawal as his exit (POOLOPS). The honest
// number is the "live" result of core.rs.
pub const SL: f64 = 0.216 / 3600.0;
pub const TX: f64 = 0.0006;

/// one state per slot: s, S = SOL side, T = coin side (just before the next trade), G = log growth per provider token from trades
#[derive(Clone, Debug, Default)]
pub struct Path { pub s0: u64, pub open: f64, pub f: f64, pub smax: u64, pub s: Vec<u64>, pub sol: Vec<f64>, pub tok: Vec<f64>, pub g: Vec<f64>, pub n: u64,
    /// slots of withdrawals of more than half of all provider tokens
    pub wd: Vec<u64> }
/// the coin's normal pool: (slot, SOL incl. virtual, price) after the last trade of each slot
pub type Ref = Vec<(u64, f64, f64)>;

fn right(v: &[u64], x: i64) -> i64 { v.partition_point(|s| *s as i64 <= x) as i64 - 1 }
impl Path {
    /// index of the state after all trades of slots <= s (-1: none)
    pub fn st(&self, s: i64) -> i64 { right(&self.s, s) }
    fn at(&self, i: i64) -> usize { if i < 0 { (self.s.len() as i64 + i) as usize } else { i as usize } }
    pub fn end(&self) -> Option<u64> {
        let l: Vec<f64> = self.sol.iter().zip(&self.tok).map(|(a, b)| ((a * b).sqrt() + 1e-12).ln()).collect();
        let j = (1..l.len()).find(|j| (l[*j] - l[*j - 1]) - (self.g[*j] - self.g[*j - 1]) < -0.69).map(|j| self.s[j]);
        match (self.wd.iter().min().copied(), j) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) }
    }
}
pub fn reference(r: &Ref, s: i64) -> Option<(f64, f64)> { let k = r.partition_point(|x| x.0 as i64 <= s); (k > 0).then(|| (r[k - 1].2, r[k - 1].1)) }

#[derive(Clone, Debug, PartialEq)]
pub struct Deal { pub si: u64, pub so: u64, pub pnl: f64, pub why: &'static str, pub fees5: f64, pub refsol: f64 }

/// (v, k): the worth of the deposit at entry after the swap of half of it
fn enter(z: &Path, k: usize, a: f64) -> f64 { let x = a / 2.0; a - (x * z.f + x * x / (z.sol[k] + x)) }
fn deal(z: &Path, r: &Ref, s_in: i64, mut s_out: i64, a: f64, n: i64, se: Option<u64>) -> (f64, &'static str, u64) {
    let k = z.at(z.st(s_in));
    let v = enter(z, k, a);
    let (s0, p0) = (z.sol[k], z.sol[k] / z.tok[k]);
    let grow = |kk: usize| (z.g[kk] - z.g[k]) / (1.0 + v / (2.0 * s0));
    if let Some(se) = se.map(|x| x as i64).filter(|se| s_out >= *se) {
        let kk = z.at(z.st(se - 1).max(k as i64));
        let pb = z.sol[kk] / z.tok[kk];
        let (qp, x) = reference(r, se + n).unwrap_or((pb * 0.03, 20.0));
        let pr = qp.min(pb);
        let l = grow(kk).exp() * v / 2.0 / p0.sqrt();
        let h = l * pr.sqrt();
        return (h + h * (1.0 - 0.0125) * x / (x + h) - a - TX, "operator left", (se + n) as u64);
    }
    let mut cens = false;
    if s_out > z.smax as i64 { s_out = z.smax as i64; cens = true; }
    let kk = z.at(z.st(s_out).max(k as i64));
    let p1 = z.sol[kk] / z.tok[kk];
    let h = grow(kk).exp() * v / 2.0 * (p1 / p0).sqrt();
    (h + h * (1.0 - z.f) * z.sol[kk] / (z.sol[kk] + h) - a - TX, if cens { "tape end" } else { "time" }, s_out as u64)
}
/// rule B on one pool: None = no deposit
pub fn big(z: &Path, r: &Ref, a: f64) -> Option<Deal> {
    if z.open < 200.0 || (200.0..300.0).contains(&z.open) || z.n < 30 { return None; }
    let se = z.end();
    let si = z.s0 as i64 + (5.0 / 60.0 / SL) as i64;
    if se.is_some_and(|se| si >= se as i64) || si >= z.smax as i64 || z.st(si) < 1 { return None; }
    let (k, k5) = (z.st(si) as usize, z.st(si - (5.0 / 60.0 / SL) as i64).max(0) as usize);
    let (_, x) = reference(r, si)?;
    let fees5 = z.g[k] - z.g[k5];
    if x < 2000.0 || fees5 < 0.0005 || si - z.s[k] as i64 > 280 { return None; }
    // the first silence of more than 10 minutes after the entry
    let mut so = z.smax as i64 + 1;
    for i in k..z.s.len() {
        let nx = if i + 1 < z.s.len() { z.s[i + 1] } else { z.smax + 1 };
        if (nx as i64 - z.s[i] as i64) as f64 * SL * 60.0 > 10.0 { so = (z.s[i] as f64 + 10.0 / 60.0 / SL) as i64; break; }
    }
    so = so.min(si + (900.0 / SL) as i64);
    let (pnl, why, out) = deal(z, r, si, so, a, 5, se);
    Some(Deal { si: si as u64, so: out, pnl, why, fees5, refsol: x })
}
