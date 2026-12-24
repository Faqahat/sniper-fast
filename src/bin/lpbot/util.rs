// the command line and the owner's clock
use anyhow::{anyhow, Result};

pub struct Args(pub Vec<String>);
impl Args {
    pub fn get(&self, k: &str) -> Option<String> { self.0.iter().position(|x| x == k).and_then(|i| self.0.get(i + 1)).cloned() }
    pub fn need(&self, k: &str) -> Result<String> { self.get(k).ok_or_else(|| anyhow!("{k} is missing")) }
    pub fn has(&self, k: &str) -> bool { self.0.iter().any(|x| x == k) }
    pub fn num<T: std::str::FromStr>(&self, k: &str, d: T) -> Result<T> { match self.get(k) { None => Ok(d), Some(s) => s.parse().map_err(|_| anyhow!("{k}: \"{s}\" is not a number")) } }
}
pub fn pkt(bt: u64) -> String {
    let t = bt as i64 + 5 * 3600;
    let (d, s) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let z = d + 719_468; let era = z.div_euclid(146_097); let doe = z.rem_euclid(146_097); let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153; let day = doy - (153 * mp + 2) / 5 + 1; let m = if mp < 10 { mp + 3 } else { mp - 9 }; let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{day:02} {:02}:{:02}:{:02} PKT", s / 3600, s / 60 % 60, s % 60)
}
