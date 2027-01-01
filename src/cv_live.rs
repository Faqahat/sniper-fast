// =====================================================================================================================
// dip122 CV LIVE, the pure parts (no clock, no thread, no send; used by src/bin/snipe_engine/ps129_cvlive.rs). The model, its rules and the paper book: src/cv.rs, unchanged.
//   Book     THE BAGS AND THE COUNTS of this run in one file beside its journal ("<dip-log>.cvbook"): a line is ADDED for each step (a buy on its way BEFORE it is sent, a fill, a fee, the
//            pool, the sale's word, the result), each with a check sum. A start of the engine reads them again: a bag left open is there with everything its sale needs. A last line that was
//            cut off while written is left out and said; a damaged line in the middle: no live, and every bag that can still be read is kept.
//   way      WHERE A DECIDED SALE GOES NOW (core.py's rule): on the curve; in the pool at once when the sale was decided behind a pool trade; a full curve waits for the pool and 15 slots.
//   least_*  THE FEWEST TOKENS a buy may bring. The frozen form has no price cap: its one on-chain rule is "not if the curve's V + the size is over 114.9". A bound far outside what the
//            replays ever showed (3 x the price at the trigger; the most in 2,271 buys of 26, 27, 28 and 30 Dec: 2.08 x) stands for "never at any price". "cv_price_cap" makes it tighter.
// =====================================================================================================================
use crate::cv::{POOL_WAIT, V_CAP, V_FULL};
use crate::tx::Pk;
use std::collections::BTreeMap;
use std::io::{Read, Write};

/// the price bound that stands in for "no cap", as a factor of the price at the trigger
pub const BOUND: f64 = 3.0;
pub const DAY_S: u64 = 86_400;
fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
fn pk(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| Pk::try_from(v).ok()) }
fn sum(s: &str) -> u64 { s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) }

// ---------------------------------------------------------------------------------------------------------------- the sale's way
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way { Curve, Pool, Wait }
/// a decided sale at slot `now`. `behind_pool`: it was decided behind a trade of the pool; `v`: the curve's V as last seen; `first`: the slot of the pool's first trade; `now_all`: the run ends or
/// "cv_sell_all": no 15 slots
pub fn way(behind_pool: bool, v: f64, first: Option<u64>, now: u64, now_all: bool) -> Way {
    match first { Some(f) => if behind_pool || now_all || now >= f + POOL_WAIT as u64 { Way::Pool } else { Way::Wait }, None => if v > V_FULL { Way::Wait } else { Way::Curve } }
}

// ---------------------------------------------------------------------------------------------------------------- the fewest tokens
/// tokens `size` lamports buy on a curve at (`vs`, `vt`), pump's fee of `fbp` basis points inside the size
pub fn curve_out(vs: f64, vt: f64, size: u64, fbp: u64) -> f64 { let x = size as f64 * 1e4 / (1e4 + fbp as f64); vt * x / (vs + x) }
/// a curve buy: no fewer tokens than where V + the size reaches 114.9 (the frozen rule), nor than at `cap` x the price at the trigger (None: BOUND). None: no buy here
pub fn least_curve(vsol: u64, vtok: u64, size: u64, fbp: u64, cap: Option<f64>) -> Option<u64> {
    if vsol == 0 || vtok == 0 || size == 0 { return None; } let (v, t) = (vsol as f64, vtok as f64); let full = V_CAP * 1e9 - size as f64; if v > full { return None; }
    let r = cap.unwrap_or(BOUND).max(1.0).sqrt(); let at = |vs: f64| curve_out(vs, v * t / vs, size, fbp); let m = at((v * r).min(full)); (m >= 1.0).then(|| (m * (1.0 - 1e-6)).floor().max(1.0) as u64)
}
/// a pool buy: the same bound on the pool's state at the trigger
pub fn least_pool(st: &crate::gd::PoolSt, size: u64, cap: Option<f64>) -> Option<u64> { if size == 0 || st.base == 0 { return None; } crate::gd::min_out_at_cap(st, size, cap.unwrap_or(BOUND).max(1.0)) }

// ---------------------------------------------------------------------------------------------------------------- the bags and the counts
/// what a pool's buy / sale names
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolI { pub pool: Pk, pub creator: Pk, pub prog: Pk, pub fee_to: Pk }
#[derive(Clone, Debug, PartialEq)]
pub struct BagF { pub n: u64, pub mint: Pk, pub in_pool: bool, pub size: u64, pub dl: u64, pub slot: u64, /// of a coin bought on the curve: its creator and the buyback account (zero: bought in the pool)
    pub creator: Pk, pub bb: Pk, /// None: on its way
    pub fill: Option<(u64, u64)>, pub tokens: u64, pub sol: u64, pub cost: u64, pub pool: Option<PoolI>, pub first: Option<u64>, pub exit: Option<(String, u64, bool)> }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts { pub starts: u64, pub buys: u64, pub fills: u64, /// fees of buys that failed on chain
    pub fees: u64, /// everything the part won and lost, failed fees in it
    pub net: i64, /// unix seconds of the fills of the last 24 hours
    pub day: Vec<u64>, pub last_n: u64 }
impl Counts {
    pub fn day(&self, now: u64) -> u64 { self.day.iter().filter(|t| **t + DAY_S > now).count() as u64 }
    pub fn lost(&self) -> i64 { -self.net }
}
#[derive(Default)]
pub struct Book { pub c: Counts, pub bags: BTreeMap<u64, BagF>, f: Option<std::fs::File>, pub path: String, /// what was wrong in the file as it was read: a last line cut off (left out); damaged lines (no live)
    pub torn: bool, keep: u64, pub damaged: u64, pub wallet: Option<String>, /// a write failed
    pub err: Option<String> }
impl Book {
    /// one step, applied and written. A failed write is kept in `err`
    pub fn step(&mut self, j: serde_json::Value) { self.apply(&j); let s = j.to_string(); let l = format!("{s} {:016x}\n", sum(&s)); if let Some(f) = self.f.as_mut() { if let Err(e) = f.write_all(l.as_bytes()) { self.err = Some(e.to_string()); } } else { self.err.get_or_insert("its file is not open".into()); } }
    fn apply(&mut self, j: &serde_json::Value) -> bool {
        let u = |k: &str| j[k].as_u64(); let i = |k: &str| j[k].as_i64().unwrap_or(0); let k = |x: &serde_json::Value| x.as_str().and_then(pk); let c = &mut self.c;
        let pool = |x: &serde_json::Value| -> Option<PoolI> { Some(PoolI { pool: k(&x[0])?, creator: k(&x[1])?, prog: k(&x[2])?, fee_to: k(&x[3]).unwrap_or_default() }) };
        match j["e"].as_str() {
            Some("start") => { c.starts += 1; self.wallet = j["wallet"].as_str().map(String::from); }
            Some("buy") => { let (Some(n), Some(m)) = (u("n"), k(&j["mint"])) else { return false }; c.buys += 1; c.last_n = c.last_n.max(n);
                self.bags.insert(n, BagF { n, mint: m, in_pool: j["in_pool"] == true, size: u("size").unwrap_or(0), dl: u("dl").unwrap_or(0), slot: u("slot").unwrap_or(0), creator: k(&j["creator"]).unwrap_or_default(), bb: k(&j["bb"]).unwrap_or_default(), fill: None, tokens: 0, sol: 0, cost: 0, pool: pool(&j["pool"]), first: u("first"), exit: None }); }
            Some("fill") => { let Some(b) = u("n").and_then(|n| self.bags.get_mut(&n)) else { return false }; if b.fill.is_none() { c.fills += 1; let t = u("t").unwrap_or(0); c.day.retain(|x| x + DAY_S > t); c.day.push(t); } b.fill = Some((u("slot").unwrap_or(0), u("idx").unwrap_or(0))); b.tokens = u("tokens").unwrap_or(0); b.sol = u("sol").unwrap_or(0); b.cost = u("cost").unwrap_or(0); }
            Some("cost") => { let Some(b) = u("n").and_then(|n| self.bags.get_mut(&n)) else { return false }; b.cost = u("cost").unwrap_or(b.cost); }
            Some("pool") => { let Some(b) = u("n").and_then(|n| self.bags.get_mut(&n)) else { return false }; if let Some(p) = pool(&j["pool"]) { b.pool = Some(p); } if let Some(f) = u("first") { b.first = Some(f); } }
            Some("exit") => { let Some(b) = u("n").and_then(|n| self.bags.get_mut(&n)) else { return false }; b.exit = Some((j["why"].as_str().unwrap_or("").into(), u("slot").unwrap_or(0), j["behind_pool"] == true)); }
            // a buy that did not become a bag: its fee (0: never landed); a bag that ended: its net; money outside a bag
            Some("nofill") => { let fee = u("fee").unwrap_or(0); c.fees += fee; c.net -= fee as i64; if u("n").and_then(|n| self.bags.remove(&n)).is_none() { return false; } }
            Some("sold") => { c.net += i("net"); if u("n").and_then(|n| self.bags.remove(&n)).is_none() { return false; } }
            Some("fee") => { let f = u("fee").unwrap_or(0); c.fees += f; c.net -= f as i64; } Some("money") => c.net += i("net"),
            _ => return false,
        }
        true
    }
    /// the file's text -> what stands in it (nothing is written)
    pub fn read(text: &[u8]) -> Book {
        let mut b = Book::default(); let t = String::from_utf8_lossy(text); let whole = t.ends_with('\n') || t.is_empty(); let n = t.lines().count(); b.keep = text.iter().rposition(|c| *c == b'\n').map_or(0, |i| i as u64 + 1);
        for (i, l) in t.lines().enumerate() {
            let ok = l.rsplit_once(' ').filter(|(s, h)| u64::from_str_radix(h, 16).is_ok_and(|h| h == sum(s))).and_then(|(s, _)| serde_json::from_str::<serde_json::Value>(s).ok()).is_some_and(|j| b.apply(&j));
            if !ok && !l.is_empty() { if i + 1 == n && !whole { b.torn = true; } else { b.damaged += 1; } }
        }
        b
    }
    /// what an earlier engine left in `path` (None: no such file). Nothing is written
    pub fn look(path: &str) -> Result<Option<Book>, String> { let mut v = Vec::new(); match std::fs::File::open(path) { Ok(mut f) => { f.read_to_end(&mut v).map_err(|e| format!("{path}: {e}"))?; let mut b = Book::read(&v); b.path = path.into(); Ok(Some(b)) } Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(format!("{path}: {e}")) } }
    /// open it for this engine: what stands in it, and one more "start" line
    pub fn open(path: &str, wallet: &Pk, now: u64) -> Result<Book, String> {
        let old = Book::look(path)?; let mut b = old.unwrap_or_default(); b.path = path.into(); let w = b58(wallet);
        if b.wallet.as_ref().is_some_and(|x| *x != w) { return Err(format!("{path} belongs to another wallet ({})", b.wallet.clone().unwrap_or_default())); }
        let f = std::fs::File::options().append(true).create(true).open(path).map_err(|e| format!("{path}: {e}"))?;
        // (a last line that was cut off while written leaves the file: what it said never took effect)
        if b.torn { std::fs::File::options().write(true).open(path).and_then(|g| g.set_len(b.keep)).map_err(|e| format!("{path}: {e}"))?; } b.f = Some(f); b.step(serde_json::json!({"e": "start", "wallet": w, "t": now})); match b.err.take() { Some(e) => Err(format!("{path}: {e}")), None => Ok(b) }
    }
    pub fn buy(&mut self, b: &BagF, t: u64) { let p = b.pool.map(|p| [b58(&p.pool), b58(&p.creator), b58(&p.prog), b58(&p.fee_to)]); self.step(serde_json::json!({"e": "buy", "n": b.n, "mint": b58(&b.mint), "in_pool": b.in_pool, "size": b.size, "dl": b.dl, "slot": b.slot, "creator": b58(&b.creator), "bb": b58(&b.bb), "pool": p, "first": b.first, "t": t})); }
    pub fn pool(&mut self, n: u64, p: &PoolI, first: Option<u64>) { self.step(serde_json::json!({"e": "pool", "n": n, "pool": [b58(&p.pool), b58(&p.creator), b58(&p.prog), b58(&p.fee_to)], "first": first})); }
}

// ---------------------------------------------------------------------------------------------------------------- what an account says (reads at a start and for a pool that never showed)
/// pump's bonding curve account: virtual SOL, virtual tokens, full
pub fn curve_account(d: &[u8]) -> Option<(u64, u64, bool)> { let u = |o: usize| d.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())); let (t, s, c) = (u(8)?, u(16)?, *d.get(48)?); Some((s, t, c != 0)) }
/// PumpSwap's pool account -> (its coin, its coin creator, its virtual quote reserve). The layout: index @9, creator @11, base mint @43, quote mint @75, the vaults @139 / @171, coin creator @211, the virtual quote @245
pub fn pool_account(d: &[u8]) -> Option<(Pk, Pk, u64)> { let k = |o: usize| d.get(o..o + 32).map(|b| Pk::try_from(b).unwrap()); if d.len() < 253 { return None; } let v = i128::from_le_bytes(d.get(245..261)?.try_into().ok()?); Some((k(43)?, k(211)?, v.clamp(0, u64::MAX as i128) as u64)) }
/// a token account's amount
pub fn token_account(d: &[u8]) -> Option<u64> { d.get(64..72).map(|b| u64::from_le_bytes(b.try_into().unwrap())) }

#[cfg(test)]
#[path = "cv_live_tests.rs"]
mod tests;
