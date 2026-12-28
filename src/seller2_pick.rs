// =====================================================================================================================
// dip111 SELLER2 (sl2): THE SCORE OF A TRY AND THE PICKS, pure. A TABLE file says what is bought (JSON, its sha256 in the control file). Two kinds of rule:
//   "v": 1, BANDS: one chance and one money, the settings by the score.
//   {"v": 1, "name": "small", "p": "p_c", "money": "c49", "cost": 0.0023, "try_fee": {"bam": .., "harmonic": .., "jito": .., "rest": ..},
//    "bands": [{"over": 0.020, "limit": 0.05, "size": 0.49, "share": 0.99}],
//    "own": {"add": 0.015, "limit": 0.08, "share": 0.501, "size": 0.49}}
//     THE SCORE, SOL a filled buy: money - cost - the failed tries' fee of the slot's leader kind / the chance to be filled. A BAND holds for a score OVER its
//     bound (up to the next one's). Under the lowest bound nothing is bought.
//   "v": 2, THE BEST CHOICE (the study SELLER2MAX, 28 Dec): every choice (limit, size) has its own chance and its own money in the model.
//   {"v": 2, "name": "V3", "cost": 0.0023, "try_fee": {..}, "bar": 0.006, "share": 0.99,
//    "choices": [{"limit": 0.05, "size": 0.49, "p": "chance_limit5", "money": "cautious_limit5_size0.49"}, ..],
//    "own": {"add": 0.015, "limit": 0.08, "share": 0.501, "size": 0.49, "big": {"size": 1.0, "over": "cautious_limit8_size1", "under": "cautious_limit8_size0.49",
//    "add": 0.0153}}}
//     E = chance x (money - cost - bar) - fee; the choice with the largest E is taken; its score = money - cost - fee / chance; bought when the score is over the bar.
// A limit: how far his sale must have pushed the price; a size: ours; a share: how much of his bag may be left (0.99: any sale of his).
// SELLER'S OWN PICKS come first, whatever their score: with their own limit / size / share where "own" names them, else (bands only) with the band's of (their
//   score, at least 0) + "add". "big": the larger size when, on his own row, "over" - "under" + "add" is more than 0 (no row: "size").
// WHO: the best-scored holder of a coin; then one coin a slot (`Book`).
// THE CONTROL FILE'S NUMBERS (`Rules`) over the table's: a bar (it moves the choice too); one limit or one size: only the choices that have it, or, where none
//   has, it is put on the choice; the upper bound of the size: choices over it are out (all over it: cut to it).
// =====================================================================================================================
use crate::tx::Pk;

/// kinds of leader, the study's order: 0 BAM, 1 Harmonic, 2 Jito, 3 the rest
pub const LEADERS: [&str; 4] = ["bam", "harmonic", "jito", "rest"];
/// a coin we just sold is not bought again for this many slots; tries can land this many slots after the one they are aimed at
pub const SAME_COIN: u32 = 12;
pub const TRY_REACH: u32 = 2;
/// under this chance the failed tries' fee alone is more than any buy pays: no money is worked out
pub const P_MIN: f32 = 1e-4;
/// the most outputs a table may name
pub const OUTS: usize = 32;

/// what the control file says about the picks (None: the table's)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules { /// dip113 ("sl2_cut"): bought only when the score is over this too; the choice is made with the bar alone (None: no cut)
    pub cut: Option<f64>, pub bar: Option<f64>, pub limit: Option<f64>, pub share: Option<f64>, pub size: Option<f64>, pub size_max: f64, /// our place behind the tx that opened the check (the paper's)
    pub place: u32, /// SELLER's own picks stand in the ranking / not first but where their score puts them
    pub own: bool, pub by_score: bool }
impl Default for Rules { fn default() -> Rules { Rules { cut: None, bar: None, limit: None, share: None, size: None, size_max: 0.49, place: 40, own: true, by_score: false } } }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band { pub over: f64, pub limit: f64, pub size: f64, pub share: f64 }
/// `p`, `money`: numbers in `Table::outs`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice { pub limit: f64, pub size: f64, pub p: usize, pub money: usize }
#[derive(Clone, Debug, PartialEq)]
pub enum Rule { Bands(Vec<Band>), Best { bar: f64, share: f64, c: Vec<Choice> } }
/// SELLER's own pick gets `size` when out[over] - out[under] + add > 0
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Big { pub size: f64, pub over: usize, pub under: usize, pub add: f64 }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Own { pub add: f64, pub limit: Option<f64>, pub size: Option<f64>, pub share: Option<f64>, pub big: Option<Big> }
#[derive(Clone, Debug, PartialEq)]
pub struct Table { pub name: String, pub sha256: String, /// the names of the model's outputs it asks for (bands: the chance, the money)
    pub outs: Vec<String>, pub cost: f64, pub try_fee: [f64; 4], pub rule: Rule, pub own: Own, /// bands: the control file's bar over the lowest band's; dip113: the control file's cut
    cut: Option<f64> }
/// a row's answer: the chance and the money it was scored with, the score, what is bought (None: nothing): limit, size, share
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ans { pub p: f32, pub money: f32, pub score: f64, pub at: Option<(f64, f64, f64)> }
fn keys(j: &serde_json::Value, what: &str, ok: &[&str]) -> Result<(), String> {
    let o = j.as_object().ok_or(format!("{what} is no object"))?;
    match o.keys().find(|k| !ok.contains(&k.as_str())) { Some(k) => Err(format!("{what}: unknown \"{k}\"")), None => Ok(()) }
}
// (every number in its bounds: a wrong digit must not become a wrong buy)
fn num(x: &serde_json::Value, w: &str, lo: f64, hi: f64) -> Result<f64, String> { x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or(format!("{w}: {x} ({lo} to {hi})")) }
fn st(j: &serde_json::Value, k: &str) -> Result<String, String> { j[k].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or(format!("no \"{k}\"")) }
fn at(outs: &mut Vec<String>, n: String) -> usize { outs.iter().position(|o| *o == n).unwrap_or_else(|| { outs.push(n); outs.len() - 1 }) }
impl Table {
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Table, String> {
        let sha = crate::seller::two::model::sha_hex(b);
        if let Some(w) = want { if !w.eq_ignore_ascii_case(&sha) { return Err(format!("sha256 {sha}, wanted {w}")); } }
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        let v2 = match j["v"].as_u64() { Some(1) => false, Some(2) => true, _ => return Err("\"v\" is not 1 or 2".into()) };
        keys(&j, "the table", if v2 { &["v", "name", "cost", "try_fee", "bar", "share", "choices", "own", "note"] } else { &["v", "name", "p", "money", "cost", "try_fee", "bands", "own", "note"] })?;
        keys(&j["try_fee"], "try_fee", &LEADERS)?;
        let mut try_fee = [0.0; 4];
        for (i, l) in LEADERS.iter().enumerate() { try_fee[i] = num(&j["try_fee"][l], &format!("try_fee {l}"), 0.0, 0.01)?; }
        let mut outs: Vec<String> = Vec::new();
        let list = |k: &str| j[k].as_array().filter(|b| !b.is_empty()).ok_or(format!("no \"{k}\""));
        let rule = if v2 {
            let mut c: Vec<Choice> = Vec::new();
            for (i, x) in list("choices")?.iter().enumerate() {
                let w = format!("choice {i}");
                keys(x, &w, &["limit", "size", "p", "money"])?;
                let q = Choice { limit: num(&x["limit"], &format!("{w} limit"), 0.01, 0.9)?, size: num(&x["size"], &format!("{w} size"), 0.001, 2.0)?, p: at(&mut outs, st(x, "p").map_err(|e| format!("{w}: {e}"))?), money: at(&mut outs, st(x, "money").map_err(|e| format!("{w}: {e}"))?) };
                if q.p == q.money { return Err(format!("{w}: its chance and its money are the same output")); }
                if c.iter().any(|o| (o.limit, o.size) == (q.limit, q.size)) { return Err(format!("{w}: this limit and size stand there twice")); }
                c.push(q);
            }
            Rule::Best { bar: num(&j["bar"], "bar", 0.0, 1.0)?, share: num(&j["share"], "share", 0.0, 0.999)?, c }
        } else {
            let mut bands = Vec::new();
            for (i, x) in list("bands")?.iter().enumerate() {
                let w = format!("band {i}");
                keys(x, &w, &["over", "limit", "size", "share"])?;
                bands.push(Band { over: num(&x["over"], &format!("{w} over"), 0.0, 1.0)?, limit: num(&x["limit"], &format!("{w} limit"), 0.01, 0.9)?, size: num(&x["size"], &format!("{w} size"), 0.001, 2.0)?, share: num(&x["share"], &format!("{w} share"), 0.0, 0.999)? });
            }
            if bands.windows(2).any(|w| w[0].over >= w[1].over) { return Err("the bands' bounds do not rise".into()); }
            at(&mut outs, st(&j, "p")?); at(&mut outs, st(&j, "money")?);
            if outs.len() != 2 { return Err("its chance and its money are the same output".into()); }
            Rule::Bands(bands)
        };
        let o = &j["own"];
        keys(o, "own", &["add", "limit", "size", "share", "big"])?;
        let op = |k: &str, lo: f64, hi: f64| if o[k].is_null() { Ok(None) } else { num(&o[k], &format!("own {k}"), lo, hi).map(Some) };
        let big = if o["big"].is_null() { None } else { let b = &o["big"]; keys(b, "own big", &["size", "over", "under", "add"])?;
            Some(Big { size: num(&b["size"], "own big size", 0.001, 2.0)?, over: at(&mut outs, st(b, "over").map_err(|e| format!("own big: {e}"))?), under: at(&mut outs, st(b, "under").map_err(|e| format!("own big: {e}"))?), add: num(&b["add"], "own big add", 0.0, 1.0)? }) };
        let own = Own { add: num(&o["add"], "own add", 0.0, 1.0)?, limit: op("limit", 0.01, 0.9)?, size: op("size", 0.001, 2.0)?, share: op("share", 0.0, 0.999)?, big };
        if outs.len() > OUTS { return Err(format!("{} outputs ({OUTS} at most)", outs.len())); }
        let t = Table { name: st(&j, "name")?, sha256: sha, outs, cost: num(&j["cost"], "cost", 0.0, 0.1)?, try_fee, rule, own, cut: None };
        if (t.own.limit.is_none() || t.own.size.is_none() || t.own.share.is_none()) && t.band(t.own.add).is_none() { return Err("own picks without a limit, size or share, and \"add\" reaches no band".into()); }
        Ok(t)
    }
    pub fn load(path: &str, want: Option<&str>) -> Result<Table, String> { Table::from_bytes(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?, want).map_err(|e| format!("{path}: {e}")) }
    /// where in the model each of its outputs stands; Err: the model has not got one of them (the two do not belong together)
    pub fn fit(&self, m: &crate::seller::two::model::Model2) -> Result<Vec<usize>, String> { self.outs.iter().map(|n| m.out(n).ok_or_else(|| format!("the model {} has no output \"{n}\" the table {} asks for", m.name, self.name))).collect() }
    /// the lowest score that is bought
    pub fn bar(&self) -> f64 { match &self.rule { Rule::Bands(b) => self.cut.unwrap_or(b[0].over), Rule::Best { bar, .. } => *bar } }
    /// how many ways to buy it has
    pub fn ways(&self) -> usize { match &self.rule { Rule::Bands(b) => b.len(), Rule::Best { c, .. } => c.len() } }
    /// the table under the control file's own numbers. SELLER's own picks keep the limit and share of their own; a size for all is theirs too
    pub fn with(&self, k: &Rules) -> Table {
        let mut t = self.clone();
        match &mut t.rule {
            // (a bar UNDER the lowest bound opens the lowest band down to there)
            Rule::Bands(b) => {
                if let Some(x) = k.bar { if x < b[0].over { b[0].over = x; } t.cut = Some(x); }
                for b in b { if let Some(x) = k.limit { b.limit = x; } if let Some(x) = k.share { b.share = x; } if let Some(x) = k.size { b.size = x; } b.size = b.size.min(k.size_max); }
            }
            Rule::Best { bar, share, c } => {
                if let Some(x) = k.bar { *bar = x; }
                if let Some(x) = k.share { *share = x; }
                let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
                if let Some(x) = k.limit { if c.iter().any(|q| near(q.limit, x)) { c.retain(|q| near(q.limit, x)); } else { for q in c.iter_mut() { q.limit = x; } } }
                if let Some(x) = k.size { if c.iter().any(|q| near(q.size, x)) { c.retain(|q| near(q.size, x)); } else { for q in c.iter_mut() { q.size = x; } } }
                let m = k.size_max + 1e-9;
                if c.iter().any(|q| q.size <= m) { c.retain(|q| q.size <= m); } else { for q in c.iter_mut() { q.size = k.size_max; } }
            }
        }
        if let Some(x) = k.cut { t.cut = Some(t.cut.map_or(x, |c| c.max(x))); }
        if let (Some(x), Some(_)) = (k.size, t.own.size) { t.own.size = Some(x); t.own.big = None; }
        t.own.size = t.own.size.map(|x| x.min(k.size_max));
        if let Some(b) = t.own.big.as_mut() { b.size = b.size.min(k.size_max); }
        t
    }
    pub fn fee(&self, leader: usize) -> f64 { self.try_fee[leader.min(3)] }
    #[inline]
    pub fn score(&self, p: f32, money: f32, leader: usize) -> f64 { money as f64 - self.cost - self.fee(leader) / (p as f64).max(1e-6) }
    pub fn band(&self, score: f64) -> Option<&Band> { match &self.rule { Rule::Bands(b) => b.iter().rev().find(|b| score > b.over), _ => None } }
    /// dip114: it asks the model for other outputs than `o` does
    pub fn rule_differs(&self, o: &Table) -> bool { let f = |t: &Table| match &t.rule { Rule::Bands(_) => vec![(0, 1)], Rule::Best { c, .. } => c.iter().map(|q| (q.p, q.money)).collect::<Vec<_>>() }; f(self) != f(o) }
    /// which outputs have to be known for every row (the chances); the others only where a chance leaves them a meaning (`needs`)
    pub fn chances(&self) -> Vec<usize> { let mut v: Vec<usize> = match &self.rule { Rule::Bands(_) => vec![0], Rule::Best { c, .. } => c.iter().map(|q| q.p).collect() }; v.sort_unstable(); v.dedup(); v }
    /// the outputs a row still needs: `v` holds the chances. `hi`: the most each output can say (`Out::hi`): a money that cannot lift its choice over a score of 0 is left out
    pub fn needs(&self, v: &[f32; OUTS], hi: &[f32], leader: usize, o: &mut Vec<usize>) {
        o.clear();
        match &self.rule {
            Rule::Bands(_) => if v[0] > P_MIN { o.push(1); },
            Rule::Best { c, .. } => for q in c { if v[q.p] > P_MIN && v[q.p] as f64 * (hi[q.money] as f64 - self.cost) > self.fee(leader) { o.push(q.money); } },
        }
        o.sort_unstable(); o.dedup();
    }
    /// THE RULE on one row: `v` holds the outputs that were worked out, NaN the others
    pub fn answer(&self, v: &[f32; OUTS], leader: usize) -> Ans {
        match &self.rule {
            Rule::Bands(_) => { let (p, m) = (v[0], if v[1].is_nan() { 0.0 } else { v[1] }); let s = self.score(p, m, leader); Ans { p, money: m, score: s, at: self.band(s).filter(|_| self.cut.is_none_or(|c| s > c)).map(|b| (b.limit, b.size, b.share)) } }
            Rule::Best { bar, share, c } => {
                let fee = self.fee(leader);
                let mut best: Option<(f64, &Choice)> = None;
                for q in c { let (p, m) = (v[q.p] as f64, v[q.money] as f64); if m.is_nan() { continue; } let e = p * (m - self.cost - bar) - fee; if best.is_none_or(|b| e > b.0) { best = Some((e, q)); } }
                let Some((_, q)) = best else { return Ans { p: v[c[0].p], money: 0.0, score: self.score(v[c[0].p], 0.0, leader), at: None } };
                let (p, m) = (v[q.p], v[q.money]);
                let s = self.score(p, m, leader);
                Ans { p, money: m, score: s, at: (s > *bar && self.cut.is_none_or(|c| s > c)).then_some((q.limit, q.size, *share)) }
            }
        }
    }
    /// SELLER's own pick with this row gets the larger size (`v`: its two outputs are worked out)
    pub fn big(&self, v: &[f32; OUTS]) -> bool { self.own.big.is_some_and(|b| v[b.over] as f64 - v[b.under] as f64 + b.add > 0.0) }
}

/// one holder of a coin with its score and what is bought at it; `big`: as SELLER's own pick it gets the larger size
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cand { pub mint: Pk, pub holder: u64, pub score: f64, pub at: Option<(f64, f64, f64)>, pub big: bool }
/// what may be tried in a slot, best first
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer { pub mint: Pk, pub holder: u64, pub own: bool, /// own: at least 0, + add
    pub score: f64, pub limit: f64, pub size: f64, pub share: f64 }
/// all offers of one slot. `t`: the table under the control file's numbers (`with`); `own`: SELLER's own picks (coin, holder). A coin SELLER picked and the score too
/// stands in the list as SELLER's only. `by_score`: SELLER's own stand where their row's own score puts them (without a row: last), not first
pub fn rank(t: &Table, c: &[Cand], own: &[(Pk, u64)], by_score: bool) -> Vec<Offer> {
    let mut o: Vec<(f64, Offer)> = Vec::new();
    for (m, h) in own {
        let r = c.iter().find(|x| x.mint == *m && x.holder == *h);
        let s = r.map_or(0.0, |x| x.score.max(0.0)) + t.own.add;
        let b = t.band(s);
        let size = match t.own.big { Some(g) if r.is_some_and(|r| r.big) => Some(g.size), _ => t.own.size };
        let (Some(limit), Some(size), Some(share)) = (t.own.limit.or(b.map(|b| b.limit)), size.or(b.map(|b| b.size)), t.own.share.or(b.map(|b| b.share))) else { continue };
        o.push((r.map_or(f64::NEG_INFINITY, |r| r.score), Offer { mint: *m, holder: *h, own: true, score: s, limit, size, share }));
    }
    for x in c {
        if own.iter().any(|w| w.0 == x.mint) { continue; }
        let Some((limit, size, share)) = x.at else { continue };
        let f = Offer { mint: x.mint, holder: x.holder, own: false, score: x.score, limit, size, share };
        match o.iter_mut().find(|y| y.1.mint == x.mint) { Some(y) => if f.score > y.1.score { *y = (f.score, f); }, None => o.push((f.score, f)) }
    }
    o.sort_by(|a, b| (!by_score && b.1.own).cmp(&(!by_score && a.1.own)).then(if by_score { b.0.total_cmp(&a.0) } else { b.1.score.total_cmp(&a.1.score) }).then(a.1.mint.cmp(&b.1.mint)));
    o.into_iter().map(|x| x.1).collect()
}
/// why a slot's best offer was not taken
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No { /// a position is open
    Busy, /// tries on another coin may still land
    Tries, /// this coin was sold a moment ago
    Same, /// a live arm refuses the coin's launch (never from `why`)
    Launch }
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
    const V3: &str = include_str!("sl2_tables/v3.json");
    const V1: &str = include_str!("sl2_tables/v1.json");
    fn t(s: &str) -> Table { Table::from_bytes(s.as_bytes(), None).unwrap() }
    fn max(x: f64) -> Rules { Rules { size_max: x, ..Rules::default() } }
    /// a scored holder as `Desk::score_all` leaves him, by the bands of `x`
    fn cb(x: &Table, v: &[(u8, u64, f64)]) -> Vec<Cand> { v.iter().map(|(m, h, s)| Cand { mint: [*m; 32], holder: *h, score: *s, at: x.band(*s).map(|b| (b.limit, b.size, b.share)), big: false }).collect() }
    /// the outputs by name, the others not worked out
    fn outs(x: &Table, v: &[(&str, f32)]) -> [f32; OUTS] { let mut o = [f32::NAN; OUTS]; for (n, z) in v { o[x.outs.iter().position(|q| q == n).unwrap_or_else(|| panic!("{n}"))] = *z; } o }

    #[test]
    fn sl2_score_of_a_try() {
        let x = t(SMALL);
        assert_eq!(x.score(0.2, 0.03, 2), 0.03f32 as f64 - 0.0023 - 3.9673e-05 / 0.2f32 as f64);
        assert_eq!(x.score(0.0, 0.03, 9), 0.03f32 as f64 - 0.0023 - 81.48);
        let a = x.answer(&outs(&x, &[("p_c", 0.2), ("c49", 0.03)]), 2);
        assert_eq!((a.score, a.at), (x.score(0.2, 0.03, 2), Some((0.05, 0.49, 0.99))));
        assert_eq!(x.answer(&outs(&x, &[("p_c", 0.2)]), 2).at, None);
    }
    /// a model without an output the table asks for: no pair, said by its name; every output is found by its name, not by its place
    #[test]
    fn sl2_table_and_model_fit() {
        use crate::seller::two::model::{pack, Model2};
        let m = |outs: &[&str]| {
            let mut b = (outs.len() as i32).to_le_bytes().to_vec();
            for _ in outs { for x in [0i32, 1, 1] { b.extend(x.to_le_bytes()); } b.extend(0f32.to_le_bytes()); for x in [-1i16, 0, 0] { b.extend(x.to_le_bytes()); } b.push(0); b.extend(0f32.to_le_bytes()); }
            let e: Vec<u8> = [1f32, 2.0].iter().flat_map(|x| x.to_le_bytes()).collect();
            Model2::from_bytes(&pack(&e, &b, &["age".to_string()], &outs.iter().map(|o| o.to_string()).collect::<Vec<_>>(), serde_json::json!({"name": "M"})).unwrap(), None, &["age"]).unwrap()
        };
        let x = t(SMALL);
        let mut v: Vec<&str> = x.outs.iter().map(|o| o.as_str()).collect(); v.push("more"); v.reverse();
        assert_eq!(x.fit(&m(&v)).unwrap(), (0..x.outs.len()).map(|i| x.outs.len() - i).collect::<Vec<_>>());
        v.retain(|o| *o != x.outs[1]); let e = x.fit(&m(&v)).unwrap_err(); assert!(e.contains(&x.outs[1]) && e.contains("the model M has no output"), "{e}");
    }
    /// small buys: over 20 m only, 5 %, any sale; SELLER's own first with 8 % and half his bag, whatever its score
    #[test]
    fn sl2_small_buys() {
        let x = t(SMALL);
        let o = rank(&x, &cb(&x, &[(1, 11, 0.020), (2, 21, 0.021), (2, 22, 0.050), (3, 31, 0.030), (4, 41, -0.5), (3, 32, 0.029)]), &[([4; 32], 41)], false);
        assert_eq!(o.iter().map(|o| (o.mint[0], o.holder, o.own, o.limit, o.size, o.share)).collect::<Vec<_>>(), vec![(4, 41, true, 0.08, 0.49, 0.501), (2, 22, false, 0.05, 0.49, 0.99), (3, 31, false, 0.05, 0.49, 0.99)]);
        assert_eq!(o[0].score, 0.015);
        // SELLER's own coin is never in twice; the control file's bound wins over the table
        let y = x.with(&max(0.3));
        let o = rank(&y, &cb(&y, &[(4, 42, 0.4)]), &[([4; 32], 41)], false);
        assert_eq!((o.len(), o[0].holder, o[0].size), (1, 41, 0.3));
    }
    /// SIMPLE: the bands' limits and sizes; own picks at their score + 15 m in the same bands, with half his bag
    #[test]
    fn sl2_simple_table() {
        let x = t(SIMPLE);
        for (s, w) in [(0.012, None), (0.0121, Some((0.08, 0.49))), (0.020, Some((0.08, 0.49))), (0.025, Some((0.05, 0.49))), (0.050, Some((0.08, 1.0))), (0.0501, Some((0.05, 1.0)))] { assert_eq!(x.band(s).map(|b| (b.limit, b.size)), w, "{s}"); }
        let own = |s: f64, m: f64| { let y = x.with(&max(m)); let o = rank(&y, &cb(&y, &[(1, 11, s)]), &[([1; 32], 11)], false); (o[0].limit, o[0].size, o[0].share) };
        assert_eq!((own(-1.0, 2.0), own(0.006, 2.0), own(0.016, 2.0), own(0.036, 2.0), own(0.036, 0.49)), ((0.08, 0.49, 0.501), (0.05, 0.49, 0.501), (0.08, 1.0, 0.501), (0.05, 1.0, 0.501), (0.05, 0.49, 0.501)));
    }
    /// V3: the choice with the largest E = P x (V - 0.0023 - 0.006) - fee; its score V - 0.0023 - fee / P has to be over 0.006
    #[test]
    fn sl2_the_best_choice() {
        let x = t(V3);
        assert_eq!((x.name.as_str(), x.outs.len(), x.ways(), x.bar(), x.chances().len()), ("V3", 8, 4, 0.006, 4), "eight of the model's twelve outputs");
        let v = [("chance_limit5", 0.30), ("chance_limit8", 0.20), ("chance_limit10", 0.10), ("chance_limit15", 0.05), ("cautious_limit5_size0.49", 0.020), ("cautious_limit8_size0.49", 0.030), ("cautious_limit10_size0.49", 0.050), ("cautious_limit15_size0.49", 0.060)];
        // E: 3.43e-3, 4.26e-3, 4.09e-3, 2.50e-3 -> 8 %
        let a = x.answer(&outs(&x, &v), 0);
        assert_eq!((a.p, a.money, a.at), (0.20, 0.030, Some((0.08, 0.49, 0.99)))); assert_eq!(a.score, 0.030f32 as f64 - 0.0023 - 8.148e-5 / 0.20f32 as f64);
        // the leader's fee moves the bar of a small chance: 0.012 at 1.5 % pays on Jito (0.0071), not on BAM (0.0043)
        let w = [("chance_limit5", 0.015), ("chance_limit8", 0.0), ("chance_limit10", 0.0), ("chance_limit15", 0.0), ("cautious_limit5_size0.49", 0.012)];
        assert_eq!((x.answer(&outs(&x, &w), 2).at, x.answer(&outs(&x, &w), 0).at), (Some((0.05, 0.49, 0.99)), None));
        assert!(x.answer(&outs(&x, &w), 0).score > 0.0, "the score is said although nothing is bought");
        // a score that is the bar itself is not over it; nothing worked out: nothing bought
        let y = x.with(&Rules { bar: Some(a.score), ..Rules::default() }); assert_eq!(y.answer(&outs(&y, &v), 0).at.map(|z| z.0), Some(0.10), "a higher bar moves the choice to the dearer fill");
        let b = y.answer(&outs(&y, &v[..6]), 0); assert_eq!((b.score, b.at), (a.score, None));
        assert_eq!(x.answer(&outs(&x, &[("chance_limit5", 0.0), ("chance_limit8", 0.0), ("chance_limit10", 0.0), ("chance_limit15", 0.0)]), 0).at, None);
    }
    /// what is worked out: every chance; a money only where its largest value could lift the choice over a score of 0. What is left out never changes what is bought
    #[test]
    fn sl2_needs_only() {
        let x = t(V1);
        assert_eq!((x.outs.len(), x.chances().len()), (12, 4));
        let mut z = 7u64; let mut r = move || { z ^= z << 13; z ^= z >> 7; z ^= z << 17; (z >> 11) as f64 / (1u64 << 53) as f64 };
        let hi: Vec<f32> = x.outs.iter().map(|n| if n.starts_with("chance") { 1.0 } else { 0.3 }).collect();
        let (mut o, mut asked, mut bought) = (Vec::new(), 0, 0);
        for i in 0..20_000 {
            let mut v = [f32::NAN; OUTS];
            for (k, n) in x.outs.iter().enumerate() { v[k] = if n.starts_with("chance") { 10f64.powf(-5.0 * r()) as f32 } else { (r().powi(4) * 0.3) as f32 }; }
            let mut w = [f32::NAN; OUTS]; for c in x.chances() { w[c] = v[c]; }
            x.needs(&w, &hi, i % 4, &mut o); asked += o.len(); for k in &o { w[*k] = v[*k]; }
            let (a, b) = (x.answer(&v, i % 4), x.answer(&w, i % 4));
            assert_eq!(a.at, b.at); if a.at.is_some() { bought += 1; assert_eq!(a, b); }
        }
        assert!(bought > 1_000 && asked < 20_000 * 8 * 8 / 10, "{bought} {asked}");
        // bands: the money behind any chance that is one
        let s = t(SMALL); s.needs(&outs(&s, &[("p_c", 0.01)]), &[1.0, 0.0], 0, &mut o); assert_eq!(o, vec![1]); s.needs(&outs(&s, &[("p_c", 5e-5)]), &[1.0, 0.0], 0, &mut o); assert!(o.is_empty());
    }
    /// V1: two sizes. SELLER's own gets 1.0 where its own row says so; the control file's bound leaves V3's four choices
    #[test]
    fn sl2_two_sizes_and_the_bound() {
        let x = t(V1);
        let g = |a: f32, b: f32| x.big(&outs(&x, &[("cautious_limit8_size1", a), ("cautious_limit8_size0.49", b)]));
        assert_eq!((g(0.010, 0.030), g(0.010, 0.020), g(-0.1, -0.09), x.big(&[f32::NAN; OUTS])), (false, true, true, false));
        let o = |big: bool, row: bool, m: f64| { let y = x.with(&max(m)); let c = [Cand { mint: [1; 32], holder: 11, score: -0.3, at: None, big }]; let o = rank(&y, if row { &c } else { &[] }, &[([1; 32], 11)], false); assert_eq!((o[0].limit, o[0].share), (0.08, 0.501)); o[0].size };
        assert_eq!((o(true, true, 2.0), o(false, true, 2.0), o(true, false, 2.0), o(true, true, 0.7), o(true, true, 0.49)), (1.0, 0.49, 0.49, 0.7, 0.49));
        let (y, z) = (x.with(&max(0.49)), t(V3));
        assert_eq!(y.ways(), 4); if let (Rule::Best { c: a, .. }, Rule::Best { c: b, .. }) = (&y.rule, &z.rule) { for (a, b) in a.iter().zip(b) { assert_eq!((a.limit, a.size, &y.outs[a.p], &y.outs[a.money]), (b.limit, b.size, &z.outs[b.p], &z.outs[b.money])); } } else { panic!() }
    }
    /// the control file's limit and size on such a table: the choices that have it; where none has: the choice with that number put on it
    #[test]
    fn sl2_best_under_the_control_file() {
        let x = t(V1);
        let c = |k: Rules| match x.with(&k).rule { Rule::Best { c, .. } => c.iter().map(|q| (q.limit, q.size)).collect::<Vec<_>>(), _ => panic!() };
        let d = max(2.0);
        assert_eq!(c(Rules { limit: Some(0.10), ..d }), vec![(0.10, 0.49), (0.10, 1.0)]);
        assert_eq!(c(Rules { size: Some(1.0), ..d }), vec![(0.05, 1.0), (0.08, 1.0), (0.10, 1.0), (0.15, 1.0)]);
        assert_eq!(c(Rules { size: Some(0.05), limit: Some(0.08), ..d }), vec![(0.08, 0.05), (0.08, 0.05)]);
        assert_eq!(c(Rules { size_max: 0.1, ..d }), vec![(0.05, 0.1), (0.05, 0.1), (0.08, 0.1), (0.08, 0.1), (0.10, 0.1), (0.10, 0.1), (0.15, 0.1), (0.15, 0.1)]);
        let y = x.with(&Rules { size: Some(0.2), share: Some(0.5), limit: Some(0.05), ..d }); assert_eq!((y.own.size, y.own.limit, y.own.share, y.own.big), (Some(0.2), Some(0.08), Some(0.501), None), "SELLER's own keep limit and share");
        assert!(matches!(y.rule, Rule::Best { share, .. } if share == 0.5));
    }
    /// "by the score": SELLER's own picks stand where their row puts them, one without a row last
    #[test]
    fn sl2_own_by_the_score() {
        let x = t(V3);
        let c = |m: u8, h: u64, s: f64| Cand { mint: [m; 32], holder: h, score: s, at: (s > 0.006).then_some((0.05, 0.49, 0.99)), big: false };
        let r = [c(1, 11, 0.03), c(2, 21, 0.02), c(3, 31, 0.004), c(4, 41, 0.01)];
        let own = [([2; 32], 21), ([3; 32], 31), ([9; 32], 91)];
        let n = |b: bool| rank(&x, &r, &own, b).iter().map(|o| (o.mint[0], o.own)).collect::<Vec<_>>();
        assert_eq!(n(false), vec![(2, true), (3, true), (9, true), (1, false), (4, false)]);
        assert_eq!(n(true), vec![(1, false), (2, true), (4, false), (3, true), (9, true)]);
    }
    #[test]
    fn sl2_table_refuses() {
        let of = |s: &str, a: &str, b: &str| { let z = s.replacen(a, b, 1); assert_ne!(z, s); Table::from_bytes(z.as_bytes(), None).unwrap_err() };
        let no = |a: &str, b: &str| of(SMALL, a, b);
        assert!(no("\"v\": 1", "\"v\": 3").contains("not 1 or 2"));
        assert!(no("\"v\": 1", "\"v\": 2").contains("unknown"), "the keys of the one kind are none of the other");
        assert!(no("\"limit\": 0.05", "\"limit\": 5").contains("band 0 limit"));
        assert!(no("\"size\": 0.49", "\"size\": 49").contains("band 0 size"));
        assert!(no("\"cost\"", "\"costs\"").contains("unknown \"costs\""));
        assert!(no("\"jito\": 3.9673e-05,", "").contains("try_fee jito"));
        assert!(no(", \"limit\": 0.08", "").contains("reaches no band"), "own picks without a limit and 15 m under the lowest bound");
        assert!(of(SIMPLE, "0.030", "0.020").contains("do not rise"));
        let no = |a: &str, b: &str| of(V1, a, b);
        assert!(no("\"bar\": 0.006", "\"bar\": 6").contains("bar"));
        assert!(no("\"limit\": 0.05, \"size\": 1.00", "\"limit\": 0.05, \"size\": 0.49").contains("choice 1: this limit and size stand there twice"));
        assert!(no("\"money\": \"cautious_limit5_size0.49\"", "\"money\": \"chance_limit5\"").contains("the same output"));
        assert!(no(", \"p\": \"chance_limit5\"", "").contains("choice 0: no \"p\""));
        assert!(no(" \"over\": \"cautious_limit8_size1\",", "").contains("own big: no \"over\""));
        assert!(no("\"limit\": 0.08, \"share\": 0.501,", "").contains("reaches no band"), "this kind has no bands: own picks say everything themselves");
        let h = t(SMALL).sha256;
        assert!(Table::from_bytes(SMALL.as_bytes(), Some(&h)).is_ok() && Table::from_bytes(SMALL.as_bytes(), Some("ab")).unwrap_err().contains("wanted ab"));
    }
    /// one coin a slot: the next best when the best is barred; another coin only when the last tries cannot land any more; a sold coin again after 12 slots
    #[test]
    fn sl2_the_book() {
        let x = t(SMALL);
        let o = rank(&x, &cb(&x, &[(1, 11, 0.05), (2, 21, 0.04)]), &[], false);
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
