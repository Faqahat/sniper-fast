// =====================================================================================================================
// dip111 SELLER2 (sl2): THE SCORE OF A TRY AND THE PICKS, pure. A TABLE file says what is bought (JSON, its sha256 in the control file):
//   {"v": 1, "name": "small", "p": "p_c", "money": "c49", "cost": 0.0023, "try_fee": {"bam": .., "harmonic": .., "jito": .., "rest": ..},
//    "bands": [{"over": 0.020, "limit": 0.05, "size": 0.49, "share": 0.99}],
//    "own": {"add": 0.015, "limit": 0.08, "share": 0.501, "size": 0.49}}
// THE SCORE, SOL a filled buy: money - cost - the failed tries' fee of the slot's leader kind / the chance to be filled.
// A BAND holds for a score OVER its bound (up to the next one's): how far his sale must have pushed the price, our size, how much of his bag may be left (0.99: any
//   sale of his). Under the lowest bound nothing is bought.
// SELLER'S OWN PICKS come first, whatever their score: with their own limit / size / share where "own" names them, else with the band's of (their score, at least
//   0) + "add".
// WHO: the best-scored holder of a coin; then one coin a slot (`Book`).
// =====================================================================================================================
use crate::tx::Pk;

/// kinds of leader, the study's order: 0 BAM, 1 Harmonic, 2 Jito, 3 the rest
pub const LEADERS: [&str; 4] = ["bam", "harmonic", "jito", "rest"];
/// a coin we just sold is not bought again for this many slots; tries can land this many slots after the one they are aimed at
pub const SAME_COIN: u32 = 12;
pub const TRY_REACH: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band { pub over: f64, pub limit: f64, pub size: f64, pub share: f64 }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Own { pub add: f64, pub limit: Option<f64>, pub size: Option<f64>, pub share: Option<f64> }
#[derive(Clone, Debug, PartialEq)]
pub struct Table { pub name: String, pub sha256: String, /// the names of the model's outputs: the chance, the money
    pub p: String, pub money: String, pub cost: f64, pub try_fee: [f64; 4], pub bands: Vec<Band>, pub own: Own }
fn keys(j: &serde_json::Value, what: &str, ok: &[&str]) -> Result<(), String> {
    let o = j.as_object().ok_or(format!("{what} is no object"))?;
    match o.keys().find(|k| !ok.contains(&k.as_str())) { Some(k) => Err(format!("{what}: unknown \"{k}\"")), None => Ok(()) }
}
impl Table {
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Table, String> {
        let sha = crate::seller::two::model::sha_hex(b);
        if let Some(w) = want { if !w.eq_ignore_ascii_case(&sha) { return Err(format!("sha256 {sha}, wanted {w}")); } }
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        keys(&j, "the table", &["v", "name", "p", "money", "cost", "try_fee", "bands", "own", "note"])?;
        if j["v"].as_u64() != Some(1) { return Err("\"v\" is not 1".into()); }
        // (every number in its bounds: a wrong digit must not become a wrong buy)
        let num = |x: &serde_json::Value, w: &str, lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or(format!("{w}: {x} ({lo} to {hi})"));
        let st = |k: &str| j[k].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or(format!("no \"{k}\""));
        keys(&j["try_fee"], "try_fee", &LEADERS)?;
        let mut try_fee = [0.0; 4];
        for (i, l) in LEADERS.iter().enumerate() { try_fee[i] = num(&j["try_fee"][l], &format!("try_fee {l}"), 0.0, 0.01)?; }
        let mut bands = Vec::new();
        for (i, x) in j["bands"].as_array().filter(|b| !b.is_empty()).ok_or("no \"bands\"")?.iter().enumerate() {
            let w = format!("band {i}");
            keys(x, &w, &["over", "limit", "size", "share"])?;
            bands.push(Band { over: num(&x["over"], &format!("{w} over"), 0.0, 1.0)?, limit: num(&x["limit"], &format!("{w} limit"), 0.01, 0.9)?, size: num(&x["size"], &format!("{w} size"), 0.001, 2.0)?, share: num(&x["share"], &format!("{w} share"), 0.0, 0.999)? });
        }
        if bands.windows(2).any(|w| w[0].over >= w[1].over) { return Err("the bands' bounds do not rise".into()); }
        let o = &j["own"];
        keys(o, "own", &["add", "limit", "size", "share"])?;
        let op = |k: &str, lo: f64, hi: f64| if o[k].is_null() { Ok(None) } else { num(&o[k], &format!("own {k}"), lo, hi).map(Some) };
        let own = Own { add: num(&o["add"], "own add", 0.0, 1.0)?, limit: op("limit", 0.01, 0.9)?, size: op("size", 0.001, 2.0)?, share: op("share", 0.0, 0.999)? };
        let t = Table { name: st("name")?, sha256: sha, p: st("p")?, money: st("money")?, cost: num(&j["cost"], "cost", 0.0, 0.1)?, try_fee, bands, own };
        if (t.own.limit.is_none() || t.own.size.is_none() || t.own.share.is_none()) && t.band(t.own.add).is_none() { return Err("own picks without a limit, size or share, and \"add\" reaches no band".into()); }
        Ok(t)
    }
    pub fn load(path: &str, want: Option<&str>) -> Result<Table, String> { Table::from_bytes(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?, want).map_err(|e| format!("{path}: {e}")) }
    /// the table under the control file's own numbers (None: the table's): a lowest score, one limit / share / size for every score. A lowest score UNDER the table's
    /// lowest bound opens its lowest band down to there; one over it is asked by the caller (`rank`'s `bar`). SELLER's own picks keep the limit and share of their own
    pub fn with(&self, bar: Option<f64>, limit: Option<f64>, share: Option<f64>, size: Option<f64>) -> Table {
        let mut t = self.clone();
        if let Some(b) = bar { if b < t.bands[0].over { t.bands[0].over = b; } }
        for b in &mut t.bands { if let Some(x) = limit { b.limit = x; } if let Some(x) = share { b.share = x; } if let Some(x) = size { b.size = x; } }
        if let (Some(x), Some(_)) = (size, t.own.size) { t.own.size = Some(x); }
        t
    }
    #[inline]
    pub fn score(&self, p: f32, money: f32, leader: usize) -> f64 { money as f64 - self.cost - self.try_fee[leader.min(3)] / (p as f64).max(1e-6) }
    pub fn band(&self, score: f64) -> Option<&Band> { self.bands.iter().rev().find(|b| score > b.over) }
}

/// one holder of a coin with its score; one coin SELLER itself picked
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cand { pub mint: Pk, pub holder: u64, pub score: f64 }
/// what may be tried in a slot, best first
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer { pub mint: Pk, pub holder: u64, pub own: bool, /// the score its band was looked up with (own: at least 0, + add)
    pub score: f64, pub limit: f64, pub size: f64, pub share: f64 }
/// all offers of one slot. `own`: SELLER's own picks (coin, holder); `size_max`: the control file's bound, over the table's sizes.
/// A coin SELLER picked and the score too stands in the list as SELLER's only
pub fn rank(t: &Table, c: &[Cand], own: &[(Pk, u64)], size_max: f64) -> Vec<Offer> {
    let mut o: Vec<Offer> = Vec::new();
    for (m, h) in own {
        let s = c.iter().find(|x| x.mint == *m && x.holder == *h).map_or(0.0, |x| x.score.max(0.0)) + t.own.add;
        let b = t.band(s);
        let (Some(limit), Some(size), Some(share)) = (t.own.limit.or(b.map(|b| b.limit)), t.own.size.or(b.map(|b| b.size)), t.own.share.or(b.map(|b| b.share))) else { continue };
        o.push(Offer { mint: *m, holder: *h, own: true, score: s, limit, size: size.min(size_max), share });
    }
    for x in c {
        if own.iter().any(|w| w.0 == x.mint) { continue; }
        let Some(b) = t.band(x.score) else { continue };
        let f = Offer { mint: x.mint, holder: x.holder, own: false, score: x.score, limit: b.limit, size: b.size.min(size_max), share: b.share };
        match o.iter_mut().find(|y| y.mint == x.mint) { Some(y) => if f.score > y.score { *y = f; }, None => o.push(f) }
    }
    o.sort_by(|a, b| b.own.cmp(&a.own).then(b.score.total_cmp(&a.score)).then(a.mint.cmp(&b.mint)));
    o
}
/// why a slot's best offer was not taken
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No { /// a position is open
    Busy, /// tries on another coin may still land
    Tries, /// this coin was sold a moment ago
    Same }
/// ONE POSITION, ONE COIN A SLOT: what the slots before allow
#[derive(Clone, Copy, Debug, Default)]
pub struct Book { /// the coin and the slot of the last tries; the last position's coin and the last slot it was open (u32::MAX: it is)
    pub tried: Option<(Pk, u32)>, pub pos: Option<(Pk, u32)> }
impl Book {
    pub fn why(&self, slot: u32, mint: &Pk) -> Option<No> {
        if let Some((m, s)) = &self.pos { if slot <= *s { return Some(No::Busy); } if m == mint && slot <= s.saturating_add(SAME_COIN) { return Some(No::Same); } }
        if let Some((m, s)) = &self.tried { if m != mint && slot <= s.saturating_add(TRY_REACH) { return Some(No::Tries); } }
        None
    }
    /// the offer of slot `slot` that is tried (its number in the list)
    pub fn choose(&mut self, slot: u32, o: &[Offer]) -> Option<usize> { let i = o.iter().position(|x| self.why(slot, &x.mint).is_none())?; self.tried = Some((o[i].mint, slot)); Some(i) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SMALL: &str = include_str!("sl2_tables/small.json");
    const SIMPLE: &str = include_str!("sl2_tables/simple.json");
    fn t(s: &str) -> Table { Table::from_bytes(s.as_bytes(), None).unwrap() }
    fn c(m: u8, h: u64, score: f64) -> Cand { Cand { mint: [m; 32], holder: h, score } }

    #[test]
    fn sl2_score_of_a_try() {
        let x = t(SMALL);
        assert_eq!(x.score(0.2, 0.03, 2), 0.03f32 as f64 - 0.0023 - 3.9673e-05 / 0.2f32 as f64);
        assert_eq!(x.score(0.0, 0.03, 9), 0.03f32 as f64 - 0.0023 - 81.48);
    }
    /// small buys: over 20 m only, 5 %, any sale; SELLER's own first with 8 % and half his bag, whatever its score
    #[test]
    fn sl2_small_buys() {
        let x = t(SMALL);
        let o = rank(&x, &[c(1, 11, 0.020), c(2, 21, 0.021), c(2, 22, 0.050), c(3, 31, 0.030), c(4, 41, -0.5), c(3, 32, 0.029)], &[([4; 32], 41)], 0.49);
        assert_eq!(o.iter().map(|o| (o.mint[0], o.holder, o.own, o.limit, o.size, o.share)).collect::<Vec<_>>(), vec![(4, 41, true, 0.08, 0.49, 0.501), (2, 22, false, 0.05, 0.49, 0.99), (3, 31, false, 0.05, 0.49, 0.99)]);
        assert_eq!(o[0].score, 0.015);
        // SELLER's own coin is never in twice; the control file's bound wins over the table
        let o = rank(&x, &[c(4, 42, 0.4)], &[([4; 32], 41)], 0.3);
        assert_eq!((o.len(), o[0].holder, o[0].size), (1, 41, 0.3));
    }
    /// SIMPLE: the bands' limits and sizes; own picks at their score + 15 m in the same bands, with half his bag
    #[test]
    fn sl2_simple_table() {
        let x = t(SIMPLE);
        for (s, w) in [(0.012, None), (0.0121, Some((0.08, 0.49))), (0.020, Some((0.08, 0.49))), (0.025, Some((0.05, 0.49))), (0.050, Some((0.08, 1.0))), (0.0501, Some((0.05, 1.0)))] { assert_eq!(x.band(s).map(|b| (b.limit, b.size)), w, "{s}"); }
        let own = |s: f64, max: f64| { let o = rank(&x, &[c(1, 11, s)], &[([1; 32], 11)], max); (o[0].limit, o[0].size, o[0].share) };
        assert_eq!((own(-1.0, 2.0), own(0.006, 2.0), own(0.016, 2.0), own(0.036, 2.0), own(0.036, 0.49)), ((0.08, 0.49, 0.501), (0.05, 0.49, 0.501), (0.08, 1.0, 0.501), (0.05, 1.0, 0.501), (0.05, 0.49, 0.501)));
    }
    #[test]
    fn sl2_table_refuses() {
        let no = |a: &str, b: &str| { let s = SMALL.replacen(a, b, 1); assert_ne!(s, SMALL); Table::from_bytes(s.as_bytes(), None).unwrap_err() };
        assert!(no("\"v\": 1", "\"v\": 2").contains("not 1"));
        assert!(no("\"limit\": 0.05", "\"limit\": 5").contains("band 0 limit"));
        assert!(no("\"size\": 0.49", "\"size\": 49").contains("band 0 size"));
        assert!(no("\"cost\"", "\"costs\"").contains("unknown \"costs\""));
        assert!(no("\"jito\": 3.9673e-05,", "").contains("try_fee jito"));
        assert!(no(", \"limit\": 0.08", "").contains("reaches no band"), "own picks without a limit and 15 m under the lowest bound");
        assert!(Table::from_bytes(SIMPLE.replacen("0.030", "0.020", 1).as_bytes(), None).unwrap_err().contains("do not rise"));
        let h = t(SMALL).sha256;
        assert!(Table::from_bytes(SMALL.as_bytes(), Some(&h)).is_ok() && Table::from_bytes(SMALL.as_bytes(), Some("ab")).unwrap_err().contains("wanted ab"));
    }
    /// one coin a slot: the next best when the best is barred; another coin only when the last tries cannot land any more; a sold coin again after 12 slots
    #[test]
    fn sl2_the_book() {
        let x = t(SMALL);
        let o = rank(&x, &[c(1, 11, 0.05), c(2, 21, 0.04)], &[], 0.49);
        let mut b = Book::default();
        assert_eq!(b.choose(100, &o), Some(0));
        assert_eq!(b.choose(101, &o), Some(0), "the same coin may be tried again");
        assert_eq!((b.choose(103, &o[1..]), b.why(103, &[2; 32])), (None, Some(No::Tries)));
        assert_eq!(b.choose(104, &o[1..]), Some(0));
        b.pos = Some(([1; 32], u32::MAX));
        assert_eq!((b.choose(110, &o), b.why(110, &[2; 32])), (None, Some(No::Busy)));
        b.pos = Some(([1; 32], 120));
        assert_eq!((b.why(120, &[2; 32]), b.why(121, &[1; 32]), b.why(132, &[1; 32]), b.why(133, &[1; 32])), (Some(No::Busy), Some(No::Same), Some(No::Same), None));
        assert_eq!(b.choose(121, &o), Some(1), "the best is barred: the next one");
    }
}
