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
/// the most members "crowdexit_n" takes (dip79: 12 = the guard program v0.4's limit, was 8; a 1,232-byte try fits 8 floors next to
/// the buy without the buy's lookup table: the builder drops the rest from the tail)
pub const N_MAX: u8 = 12;
/// how many of the book's top holders are scanned for the band (33 can hold >= 3%, + ours + the trigger + 12)
pub const SCAN: usize = 48;
/// dip79 CROWDEXIT2 (the wide set of ~/sniper-studies/sniper-bigloss-1216 6.3, "E1"): the most members "crowdexit2_n" takes (16 = the
/// guard program v0.5's limit) and the most floors ANY guard program version takes
pub const N2_MAX: u8 = 16;
/// dip79: the floors the guard program ON CHAIN accepts today (v0.4: 12). The engine's hot key "guard_max_floors" starts here; the v0.5
/// upgrade (16) raises the KEY, not this constant
pub const PROGRAM_FLOORS: u8 = 12;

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
impl Params {
    /// dip79 CROWDEXIT2's defaults: the 16 biggest holders of 0.3 .. 3.0 %, abort at 4 below 0.9 x (the study's E1)
    pub fn wide() -> Params { Params { k: 4, n: 16, floor: 0.9, band: (0.3, 3.0) } }
    /// dip79: how many of the book's top holders a set of these params scans: every holder that can sit at or above the band's upper
    /// edge (100 / hi), ours, the trigger, the n members; never fewer than SCAN
    pub fn scan(&self) -> usize {
        let above = if self.band.1 > 0.0 { (100.0 / self.band.1).ceil() as usize } else { 0 };
        (above.min(4096) + 2 + self.n as usize).max(SCAN)
    }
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

// =====================================================================================================================
// dip79 CROWDEXIT2, THE WIDE SET (~/sniper-studies/sniper-bigloss-1216/FINDINGS.md 6.3 / 6.4). One ordered list of at most 16 members:
//   BASE     base_cx: CROWDEXIT's own set as it is now (its n, its band: "today's 8 biggest holders of 0.5-3%"); else nothing
//   FILL     the biggest holders of `band` not yet in, until BASE + FILL has `n` members
//   RECENT   the `recent` MOST RECENT BUYERS holding recent_band.0 % <= balance < recent_band.1 % that are not yet in: ranked by
//            their last buy of the token as the book knows it NOW (= the try's signing position), newest first; equal positions by
//            balance (largest first), then by key; a holder with no known buy (tokens received by transfer) ranks last
// ours and the window's trigger wallet are never members. The order is the order of the guard's floors: the size loop drops from the
// tail (RECENT first), group A is the head.
// THE VERDICT (two thresholds, as the guard program v0.5 checks them): would_abort when `k` or more of ALL members are below their
// floor, OR (k_a > 0) when `k_a` or more of the FIRST n_a members (group A) are. k_a = 0: the one threshold over all (v0.4's check).
//   the study's "mixed" set (6.4): base_cx, n = CROWDEXIT's n (8: no fill), recent 4 of [0.2, 3.0], k 3           (fits v0.4: 12 floors)
//   the study's E1 next to today's rule: base_cx, n 16 of [0.3, 3.0], k 4, k_a 3 of n_a 8                          (needs v0.5)
// =====================================================================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wide {
    /// k (over all members), n (BASE + FILL), floor, band (FILL's)
    pub p: Params,
    /// BASE = CROWDEXIT's own set
    pub base_cx: bool,
    pub recent: u8,
    pub recent_band: (f64, f64),
    /// group A: abort when k_a of the first n_a are below (0: no group A)
    pub k_a: u8,
    pub n_a: u8,
}
impl Default for Wide {
    fn default() -> Wide { Wide { p: Params::wide(), base_cx: false, recent: 0, recent_band: (0.2, 3.0), k_a: 0, n_a: 8 } }
}
/// the most recent buyers "crowdexit2_recent" takes
pub const RECENT_MAX: u8 = 8;
impl Wide {
    /// the most members the set can have
    pub fn max_members(&self) -> usize { self.p.n as usize + self.recent as usize }
    /// the keys' own consistency (None: fine): at most N2_MAX members, k <= the members, k_a <= n_a < 16
    pub fn check(&self) -> Option<String> {
        if self.max_members() > N2_MAX as usize { return Some(format!("crowdexit2_n {} + crowdexit2_recent {} = {} members: at most {}", self.p.n, self.recent, self.max_members(), N2_MAX)); }
        if self.p.k as usize > self.max_members() { return Some(format!("crowdexit2_k {} > the {} members the set can have (k <= crowdexit2_n + crowdexit2_recent)", self.p.k, self.max_members())); }
        if self.k_a > 0 && self.k_a > self.n_a { return Some(format!("crowdexit2_k_a {} > crowdexit2_n_a {} (k_a <= n_a)", self.k_a, self.n_a)); }
        None
    }
}
/// a wide set: its members in floor order and the sizes of its parts [BASE, FILL, RECENT]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WideSet { pub m: Vec<Member>, pub parts: [u8; 3] }

/// THE WIDE SET at signing. `holders`: EVERY holder of the book (any order), `cx`: CROWDEXIT's params in force (BASE with base_cx),
/// `last_buy(wallet)`: the position of its last buy of the token (larger = later; 0 = none known)
pub fn select_wide(holders: &[(Pk, u64)], ours: &[Pk], trig: Option<&Pk>, cx: &Params, w: &Wide, last_buy: impl Fn(&Pk) -> u64) -> WideSet {
    let mut m: Vec<Member> = if w.base_cx { select(holders, ours, trig, cx) } else { Vec::new() };
    m.truncate(N2_MAX as usize);
    let n_base = m.len();
    if m.len() < w.p.n as usize {
        // the whole band, biggest first (BASE members among them are skipped)
        let fill = select(holders, ours, trig, &Params { n: u8::MAX, ..w.p });
        for x in fill { if m.len() >= w.p.n as usize { break; } if !m.iter().any(|y| y.0 == x.0) { m.push(x); } }
    }
    let n_fill = m.len() - n_base;
    if w.recent > 0 {
        let mut v: Vec<(u64, Member)> = holders.iter().filter(|(k, b)| {
            let x = pct(*b);
            x >= w.recent_band.0 && x < w.recent_band.1 && !ours.contains(k) && trig != Some(k) && !m.iter().any(|y| y.0 == *k)
        }).map(|x| (last_buy(&x.0), *x)).collect();
        v.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(b.1 .1.cmp(&a.1 .1)).then(a.1 .0.cmp(&b.1 .0)));
        for (_, x) in v.into_iter().take(w.recent as usize) { if m.len() >= N2_MAX as usize { break; } m.push(x); }
    }
    let n_recent = m.len() - n_base - n_fill;
    WideSet { m, parts: [n_base as u8, n_fill as u8, n_recent as u8] }
}

/// group A of a list of `len` members: (n_a, k_a) when the rule is on and the group is not the whole list (then one threshold says it)
#[inline]
pub fn group_a(len: usize, w: &Wide) -> Option<(u8, u8)> { (w.k_a > 0 && (w.n_a as usize) < len).then_some((w.n_a, w.k_a)) }
/// the one threshold over ALL of a list of `len` members: k, or the smaller of k and k_a when group A would be the whole list
#[inline]
pub fn k_all(len: usize, w: &Wide) -> u8 { if w.k_a > 0 && (w.n_a as usize) >= len { w.p.k.min(w.k_a) } else { w.p.k } }

/// a wide verdict
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict2 { pub n: u32, pub below: u32, pub n_a: u32, pub below_a: u32, pub would_abort: bool, /// which threshold: 1 = group A, 2 = all, 0 = none
    pub by: u8 }
/// THE WIDE VERDICT of a list of members (group A first, as the guard: its threshold is checked first)
pub fn verdict_wide(set: &[Member], now: impl Fn(&Pk) -> u64, w: &Wide) -> Verdict2 {
    let n = set.len();
    let bl: Vec<bool> = set.iter().map(|(k, s)| below(*s, now(k), w.p.floor)).collect();
    let b = bl.iter().filter(|x| **x).count() as u32;
    let (n_a, b_a, hit_a) = match group_a(n, w) {
        Some((na, ka)) => { let ba = bl[..na as usize].iter().filter(|x| **x).count() as u32; (na as u32, ba, ba >= ka as u32) }
        None => (0, 0, false),
    };
    let hit_all = b >= k_all(n, w) as u32 && n > 0;
    Verdict2 { n: n as u32, below: b, n_a, below_a: b_a, would_abort: hit_a || hit_all, by: if hit_a { 1 } else if hit_all { 2 } else { 0 } }
}
/// can a list of `len` members fail at all (either threshold reachable)
pub fn can_fail_wide(len: usize, w: &Wide) -> bool {
    len >= k_all(len, w) as usize && k_all(len, w) >= 1 || group_a(len, w).is_some_and(|(na, ka)| na >= ka)
}

#[cfg(test)]
#[path = "crowdexit_tests.rs"]
mod crowdexit_tests;
