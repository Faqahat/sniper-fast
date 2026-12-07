// =====================================================================================================================
// dip68 CROWDEXIT (the study's "B-deep", ~/sniper-studies/sniper-coordattack-1207/SPEC.md): fail our T2 / re-arm buy when a crowd of
// small holders is already leaving at landing. PURE (no I/O): the set at signing, the verdict at landing, the guard's floors.
//   the set   at a try's signing: the holders with band.0 % <= balance < band.1 % of the supply (default 0.5 .. 3.0), OUR wallet and the
//             window's TRIGGER wallet (T2 whale / re-arm dumper) excluded, the dev NOT excluded; the top `n` (8) by balance (ties by key)
//   floor     `floor` (0.9) x the signing balance (raw units); the guard carries it in WHOLE tokens, rounded down
//   verdict   below = members whose balance at landing < floor x signing balance; would_abort = below >= k (3)
// Rule B (dip65 small_floor, now HOLDFLOOR) takes the top 8 holders OVERALL then drops those >= 3%: often only 3-5 are floored; CROWDEXIT
// takes the top n INSIDE the band.
// =====================================================================================================================
use crate::tx::Pk;

/// pump tokens: 1e9 whole tokens of 6 decimals
pub const SUPPLY: f64 = 1e15;
/// one whole token in raw units (the guard's floors are whole tokens)
pub const UNIT: u64 = 1_000_000;
/// the most floors a try may carry (the guard takes 12; a 1,232-byte try fits about 8 next to the buy)
pub const N_MAX: u8 = 8;
/// how many of the book's top holders are scanned for the band (33 can hold >= 3%, + ours + the trigger + 8)
pub const SCAN: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// abort when at least k members are below their floor
    pub k: u8,
    /// the top n band holders
    pub n: u8,
    /// floor = floor x the signing balance
    pub floor: f64,
    /// the band in % of the supply: lo <= pct < hi
    pub band: (f64, f64),
}
impl Default for Params {
    fn default() -> Params { Params { k: 3, n: 8, floor: 0.9, band: (0.5, 3.0) } }
}

/// one member of a set: (wallet, signing balance raw)
pub type Member = (Pk, u64);

#[inline]
pub fn pct(raw: u64) -> f64 { raw as f64 / SUPPLY * 100.0 }

/// THE SET at signing. `holders`: the book's holders (any order; the curve excluded by the book), `ours`: our wallet(s), `trig`: the
/// window's trigger wallet (None: none known)
pub fn select(holders: &[(Pk, u64)], ours: &[Pk], trig: Option<&Pk>, p: &Params) -> Vec<Member> {
    let mut v: Vec<Member> = holders.iter().filter(|(w, b)| {
        let x = pct(*b);
        x >= p.band.0 && x < p.band.1 && !ours.contains(w) && trig != Some(w)
    }).copied().collect();
    v.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(p.n as usize);
    v
}

/// is a member below its floor at landing (`now`: its balance then, raw)
#[inline]
pub fn below(sign: u64, now: u64, floor: f64) -> bool { (now as f64) < floor * sign as f64 }

/// THE VERDICT: (members, below, would_abort)
pub fn verdict(set: &[Member], now: impl Fn(&Pk) -> u64, p: &Params) -> (u32, u32, bool) {
    let n = set.len() as u32;
    let b = set.iter().filter(|(w, s)| below(*s, now(w), p.floor)).count() as u32;
    (n, b, b >= p.k as u32)
}

/// can the check fail at all (at least k members)
#[inline]
pub fn can_fail(set: &[Member], p: &Params) -> bool { set.len() >= p.k as usize && p.k >= 1 }

/// the guard's floor of a member, whole tokens (rounded down; on chain "below" = balance < floor x 1e6)
pub fn floor_tokens(sign: u64, floor: f64) -> u32 { ((sign as f64 * floor) / UNIT as f64).floor().clamp(0.0, u32::MAX as f64) as u32 }

/// the guard's max_viol for k (abort when MORE THAN max_viol are below)
#[inline]
pub fn max_viol(k: u8) -> u8 { k.saturating_sub(1) }

/// the record's set: [[wallet, sign_pct, land_pct], ...] (4 decimals)
pub fn set_json(set: &[Member], now: impl Fn(&Pk) -> u64) -> serde_json::Value {
    let r4 = |x: f64| (x * 1e4).round() / 1e4;
    serde_json::Value::Array(set.iter().map(|(w, s)| serde_json::json!([bs58::encode(w).into_string(), r4(pct(*s)), r4(pct(now(w)))])).collect())
}

#[cfg(test)]
#[path = "crowdexit_tests.rs"]
mod crowdexit_tests;
