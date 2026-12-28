// =====================================================================================================================
// dip113 SELLER2 (sl2): THE VERSIONS SIDE BY SIDE, notes only ("sl2_versions": "log"; absent = nothing of this runs). The study SELLERFIX (28 Dec) compares today's rule with
// two sets of more tries; here one run says of the same scored holders what each version would have made:
//   now   as it is: 8 tries, the arm's own rule (the control file's bar, table's 6 m)
//   CB    8 / 20 / 20 tries on BAM / Harmonic / Jito, only a buy worth more than 13 m
//   TB    14 / 26 / 26 tries, more than 13 m
//   CF    8 / 20 / 20 tries, more than 6 m and the buyer forecast says yes (only while "sl2_forecast" is not off); no answer = not bought
//   TF    14 / 26 / 26 tries, the same
// CB, TB, CF and TF choose the limit with bar 0 and cut the list at 13 m (6 m), as the study did.
// WHERE THE TRIES STAND  240 patterns a kind of leader (src/sl2_tables/places.bin from the study's pat.npz). The 8 of today are places of our real tries. THE PLACES OF TRIES 9 TO 26 ARE
//   MODELLED: drawn from the places of the 8, not measured.
// A TRY FILLS   when at its place (part of the slot x its txs) his bag is at most `share` and the price at least the limit under the end of s-2; the first such try buys. Tries are good for slot s
//   only. A sale of his in s-1 opens the check before the slot: the first try then buys; those are counted apart (`early`), since a live arm stops when it sees his sale.
//   Trades of the coin at most 2 places apart are one bundle: no try stands between them.
// THE WAY OUT   2 quiet slots, 25 at most, 100 SOL; the round trip costs the table's `cost`. The failed tries' fee of the slot by the number of tries (`FEES`).
// THE BOOK      each version has its own, 12 times: draw z takes the pattern `draw(slot, z)`, the same number in every version; one position, one coin a slot, live's own order of the
//   offers and live's rule about tries still on their way (seller2_pick.rs `Book`). A coin whose launch a live arm refuses is out: the slot goes to the next offer. The sums are the 12's mean.
// =====================================================================================================================
use super::book::Pick2;
use super::pick::Book;
use crate::seller::{Tx, KC};
use std::collections::VecDeque;

pub const DRAWS: usize = 12;
pub const PATS: usize = 240;
/// the study's cut
pub const CUT: f64 = 0.013;
/// the forecast's versions
pub const CUT_F: f64 = 0.006;
/// where in its block a sale of ours stands
const XI: u32 = 120;
const TOP: f64 = 100e9;
const FULL: f64 = 115e9;
/// failed tries of a coin-slot, SOL, by the number of tries: today's 8 as booked, a further one 5.1e-6 on Harmonic and Jito, 1.02e-5 on BAM and the rest (the study's feek.py)
const A: [f64; 4] = [8.148e-5, 8.148e-5, 3.9673e-5, 8.148e-5];
pub const FEES: [[f64; 4]; 3] = [A, [A[0], A[1] + 12.0 * 5.1e-6, A[2] + 12.0 * 5.1e-6, A[3]], [A[0] + 6.0 * 1.02e-5, A[1] + 18.0 * 5.1e-6, A[2] + 18.0 * 5.1e-6, A[3] + 6.0 * 1.02e-5]];
pub const TRIES: [[u8; 4]; 3] = [[8, 8, 8, 8], [8, 20, 20, 8], [14, 26, 26, 14]];
/// a version: its name, its places and fees (a set), its picks (0: the arm's own, 1: bar 0 cut at `CUT`, 2: at `CUT_F` with the forecast)
pub struct Ver { pub name: &'static str, pub set: usize, pub list: usize }
pub const VERS: [Ver; 5] = [Ver { name: "now", set: 0, list: 0 }, Ver { name: "CB", set: 1, list: 1 }, Ver { name: "TB", set: 2, list: 1 }, Ver { name: "CF", set: 1, list: 2 }, Ver { name: "TF", set: 2, list: 2 }];

/// one set's patterns by kind of leader: the parts of the block, the ends of the patterns
pub struct Places { pub sha256: String, pub head: serde_json::Value, p: Vec<(Vec<f64>, Vec<u32>)> }
impl Places {
    pub fn from_bytes(b: &[u8]) -> Result<Places, String> {
        if b.len() < 12 || &b[..8] != b"SL2P\x01\0\0\0" { return Err("not an SL2P file".into()); }
        let n = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
        let head: serde_json::Value = serde_json::from_slice(b.get(12..12 + n).ok_or("cut short")?).map_err(|e| e.to_string())?;
        if head["patterns"] != PATS { return Err(format!("{} patterns", head["patterns"])); }
        let (mut p, mut k) = (Vec::new(), 12 + n);
        for t in TRIES.iter().flatten() {
            let c = b.get(k..k + PATS).ok_or("cut short")?; k += PATS;
            if c.iter().any(|x| x > t) { return Err(format!("a pattern of more than {t} tries")); }
            let m: usize = c.iter().map(|x| *x as usize).sum();
            let f: Vec<f64> = b.get(k..k + 8 * m).ok_or("cut short")?.chunks_exact(8).map(|x| f64::from_le_bytes(x.try_into().unwrap())).collect(); k += 8 * m;
            if f.iter().any(|x| !(0.0..=1.0).contains(x)) { return Err("a place outside the block".into()); }
            let mut e = 0; p.push((f, c.iter().map(|x| { e += *x as u32; e }).collect()));
        }
        if k != b.len() { return Err(format!("{} bytes too many", b.len() - k)); }
        Ok(Places { sha256: super::model::sha_hex(b), head, p })
    }
    pub fn embedded() -> &'static Places { static P: std::sync::OnceLock<Places> = std::sync::OnceLock::new(); P.get_or_init(|| Places::from_bytes(include_bytes!("sl2_tables/places.bin")).expect("sl2_tables/places.bin")) }
    pub fn of(&self, set: usize, lead: usize, z: usize) -> &[f64] { let (f, e) = &self.p[set * 4 + lead.min(3)]; &f[if z == 0 { 0 } else { e[z - 1] as usize }..e[z] as usize] }
}

/// how many txs a slot had (the places are parts of it): what somebody knows, else from the places of the pump trades seen in it, as SWEEP does (sweep/mod.rs)
#[derive(Default)]
pub struct Ntx(Vec<(u32, u32, u32, bool)>);
impl Ntx {
    fn at(&mut self, s: u32) -> &mut (u32, u32, u32, bool) { if self.0.is_empty() { self.0 = vec![(0, 0, 0, false); 64]; } &mut self.0[s as usize % 64] }
    pub fn seen(&mut self, s: u32, i: u32) { let e = self.at(s); if e.0 != s { if e.0 > s { return; } *e = (s, 0, 0, false); } if !e.3 { e.1 = e.1.max(i + 1); } e.2 += 1; }
    pub fn count(&mut self, s: u32, n: u32) { let e = self.at(s); if e.0 <= s { let k = if e.0 == s { e.2 } else { 0 }; *e = (s, n, k, true); } }
    pub fn txs(&mut self, s: u32) -> u32 { let e = *self.at(s); if e.0 != s { 0 } else if e.3 { e.1 } else { e.1 + (e.1 / e.2.max(1)).min(e.1 / 4) } }
    pub fn top(&mut self, s: u32) -> u32 { let e = *self.at(s); if e.0 == s { e.1 } else { 0 } }
    pub fn exact(&mut self, s: u32) -> bool { let e = *self.at(s); e.0 == s && e.3 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask3 { pub s: u32, pub g: u32, pub bag: f64, pub b_max: f64, pub v_ref: f64, pub drop: f64, /// lamports; SOL
    pub size: f64, pub cost: f64 }
/// what a buy at one state of the coin makes
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State { pub plain: f64, pub cautious: f64, pub exit: u32 }
/// a coin-slot priced: `f1` the part of s-1 at which he first sold there (9: he did not), the check stood open when s began, per set and pattern the state its first good try buys in (-1: none)
#[derive(Clone, Debug, Default)]
pub struct Priced { pub f1: f64, pub early: bool, pub to: [Vec<i16>; 3], pub st: Vec<State> }
impl Priced {
    pub fn at(&self, set: usize, z: usize) -> Option<State> { self.to[set].get(z).filter(|x| **x >= 0).map(|x| self.st[*x as usize]) }
    /// all 240: (part that buys, plain, cautious; one that does not buy counts as 0)
    pub fn mean(&self, set: usize) -> (f64, f64, f64) { let mut m = (0.0, 0.0, 0.0); for s in (0..PATS).filter_map(|z| self.at(set, z)) { m.0 += 1.0; m.1 += s.plain; m.2 += s.cautious; } let n = PATS as f64; (m.0 / n, m.1 / n, m.2 / n) }
}
fn step(x: &Tx, v: f64) -> f64 { if x.own { v } else if x.ds > 0.0 { v + x.ds } else if x.dt > 0.0 { KC / (KC / v + x.dt) } else { v } }
/// the study's `walk` with its way out of today (2, 2, 25)
fn walk(a: &[Tx], e: usize, v: f64, sl: u32, spend: f64, absorb: bool) -> (f64, u32) {
    let xin = spend / 1.0125; let v1 = v + xin; let tok = KC / v - KC / v1;
    let (mut cur, mut bud) = (v1, if absorb { xin } else { 0.0 });
    let mut top = cur >= TOP; let mut xs = if top { sl + 1 } else { sl + 3 };
    for x in &a[e + 1..] {
        if x.s > xs || (x.s == xs && x.i >= XI) { break; }
        if x.va >= FULL || cur >= FULL { return (-spend / 1e9, x.s); }
        if x.own { continue; }
        if x.ds > 0.0 { let mut d = x.ds; if bud > 0.0 { let z = bud.min(d); bud -= z; d -= z; } cur += d; if !top && x.s != xs { xs = xs.max((x.s + 3).min(sl + 25)); } }
        else if x.dt > 0.0 { cur = KC / (KC / cur + x.dt); }
        if !top && x.va.max(cur) >= TOP { top = true; xs = (sl + 1).max(xs.min(x.s + 1)); }
    }
    if cur >= FULL { return (-spend / 1e9, xs); }
    (((cur - KC / (KC / cur + tok)) * 0.9875 - spend) / 1e9, xs)
}
/// trades of the coin in one slot at most `BUNDLE` places behind each other count as one bundle at the first one's place: no try of ours lands between them (the study's `merge`)
const BUNDLE: u32 = 2;
fn bundled(a: &[Tx]) -> Vec<Tx> { let mut o: Vec<Tx> = a.to_vec(); for k in 1..o.len() { if a[k].s == a[k - 1].s && a[k].i.saturating_sub(a[k - 1].i) <= BUNDLE { o[k].i = o[k - 1].i; } } o }
/// THE PRICE of a coin-slot under the wanted sets. `a`: the coin's trades; `ntx`: how many txs slot s-1 and slot s had. None: nothing to price (no trade before s-1, a slot whose size nobody knows)
pub fn price(all: &[Tx], q: &Ask3, lead: usize, ntx: [u32; 2], want: [bool; 3], pl: &Places) -> Option<Priced> {
    let from = all.partition_point(|x| x.s < q.s - 1).saturating_sub(1);
    let a = bundled(&all[from..]); let a = &a[..];
    let (lo, b, e2) = (a.partition_point(|x| x.s < q.s - 1), a.partition_point(|x| x.s < q.s), a.partition_point(|x| x.s <= q.s));
    if lo == 0 || ntx[1] == 0 { return None; }
    let mut r = Priced { f1: 9.0, ..Default::default() };
    let lim = q.v_ref * (1.0 - q.drop).sqrt() * (1.0 + 1e-9);
    let (mut v, mut bal) = (a[lo - 1].va, q.bag);
    for x in &a[lo..b] { v = step(x, v); if x.g == q.g { bal -= x.dt; if x.dt > 0.0 && r.f1 > 1.0 { r.f1 = x.i as f64 / ntx[0].max(1) as f64; } } }
    let mut rows = vec![(v, v <= lim && bal <= q.b_max)];
    r.early = rows[0].1;
    for x in &a[b..e2] { v = step(x, v); if x.g == q.g { bal -= x.dt; } rows.push((v, v <= lim && bal <= q.b_max)); }
    if !rows.iter().any(|x| x.1) { return Some(r); }
    let mut st = vec![-1i16; rows.len()];
    for set in 0..3 {
        if !want[set] { continue; }
        for z in 0..PATS {
            let mut to = -1;
            for f in pl.of(set, lead, z) {
                let ix = (f * ntx[1] as f64) as u32;
                let k = a[b..e2].partition_point(|x| x.i <= ix);
                if !rows[k].1 { continue; }
                if st[k] < 0 { let w = |m| walk(a, b + k - 1, rows[k].0, q.s, q.size, m); let (p, c) = (w(false), w(true)); st[k] = r.st.len() as i16; r.st.push(State { plain: p.0 - q.cost, cautious: c.0 - q.cost, exit: p.1.max(c.1) }); }
                to = st[k]; break;
            }
            r.to[set].push(to);
        }
    }
    Some(r)
}
/// which pattern draw `z` takes in slot `s` (splitmix64)
pub fn draw(s: u32, z: usize) -> usize { let mut x = ((s as u64) << 8 | z as u64).wrapping_add(0x9E37_79B9_7F4A_7C15); x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9); x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB); ((x ^ x >> 31) % PATS as u64) as usize }

/// money of a version, summed over its 12 draws (a draw's mean: `/ DRAWS`); `e_`: the part whose check stood open before the slot
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum3 { pub slots: u64, pub fills: u64, pub wins: u64, pub fees: f64, pub plain: f64, pub cautious: f64, pub e_fills: u64, pub e_plain: f64, pub e_cautious: f64, /// slots in which a refused coin stood in the way / offers that could not be priced
    pub refused: u64, pub lost: u64 }
#[derive(Clone, Debug)]
pub struct Side { pub book: [Book; DRAWS], pub sum: Sum3 }
impl Default for Side { fn default() -> Side { Side { book: [Book::default(); DRAWS], sum: Sum3::default() } } }
/// a slot's two lists: the arm's own, and by bar 0 cut at 13 m
struct Wait { due: u32, slot: u32, lead: u8, l: [Vec<Pick2>; 3] }
/// a priced coin-slot, for the record
pub struct Row3 { pub pick: Pick2, pub lists: u8, pub refused: Option<&'static str>, pub ntx: u32, pub p: Priced }
#[derive(Default)]
pub struct Vers { /// 3 without the forecast, 5 with it; offers whose forecast never came
    pub n: usize, pub no_answer: u64, pub side: [Side; 5], wait: VecDeque<Wait>, pub slots: u64 }
impl Vers {
    pub fn forget(&mut self) { for s in &mut self.side { s.book = [Book::default(); DRAWS]; s.sum.lost += self.wait.len() as u64; } self.wait.clear(); }
    pub fn put(&mut self, slot: u32, lead: u8, l: [Vec<Pick2>; 3]) { if l.iter().flatten().any(|p| p.no.is_none()) { self.wait.push_back(Wait { due: slot + 27, slot, lead, l }); } }
    /// the end of slot t. `trades`: a coin's trades; `wallet`: a holder's number
    pub fn done(&mut self, t: u32, core: &super::Core, ntx: &mut Ntx, cost: f64, refused: impl Fn(&Pick2) -> Option<&'static str>, yes: impl Fn(&Pick2) -> Option<bool>, out: &mut Vec<Row3>) {
        let nv = if self.n == 0 { 3 } else { self.n };
        out.clear();
        while self.wait.front().is_some_and(|w| w.due <= t) {
            let w = self.wait.pop_front().unwrap();
            self.slots += 1;
            let from = out.len();
            let n = [ntx.txs(w.slot - 1), ntx.txs(w.slot)];
            // (the same holder under the same terms stands in both lists: priced once)
            let same = |a: &Pick2, b: &Pick2| a.mint == b.mint && a.holder == b.holder && a.limit == b.limit && a.size == b.size && a.share == b.share;
            let mut ix = [Vec::new(), Vec::new(), Vec::new()];
            for (y, l) in w.l.iter().enumerate() {
                for p in l.iter().filter(|p| p.no.is_none()) {
                    // (no answer is a no)
                    if y == 2 && !p.own { match yes(p) { Some(true) => {} Some(false) => continue, None => { self.no_answer += 1; continue } } }
                    if let Some(k) = out[from..].iter().position(|r| same(&r.pick, p)) { out[from + k].lists |= 1 << y; ix[y].push(Some(from + k)); continue; }
                    let bag = p.real.map_or(p.bag, |r| r.1 as f64);
                    let q = core.wallet(p.holder).map(|g| Ask3 { s: w.slot, g, bag, b_max: p.b_max(), v_ref: p.v, drop: p.limit, size: p.size * 1e9, cost });
                    let more = y > 0 || w.l[1..].iter().any(|l| l.iter().any(|x| x.no.is_none() && same(x, p)));
                    let want = [y == 0, more, more];
                    let r = q.and_then(|q| core.trades_of(&p.mint).and_then(|a| price(a, &q, w.lead as usize, n, want, Places::embedded())));
                    ix[y].push(r.map(|r| { out.push(Row3 { pick: p.clone(), lists: 1 << y, refused: refused(p), ntx: n[1], p: r }); out.len() - 1 }));
                }
            }
            for (v, side) in VERS.iter().zip(&mut self.side).take(nv) {
                let mut off = false;
                for z in 0..DRAWS {
                    for i in &ix[v.list] {
                        let Some(i) = i else { if z == 0 { side.sum.lost += 1; } continue };
                        let r = &out[*i];
                        if side.book[z].why(w.slot, &r.pick.mint).is_some() { continue; }
                        if r.refused.is_some() { off |= z == 0; continue; }
                        side.book[z].tried = Some((r.pick.mint, w.slot));
                        let m = &mut side.sum;
                        m.slots += 1; m.fees += FEES[v.set][w.lead.min(3) as usize];
                        if let Some(s) = r.p.at(v.set, draw(w.slot, z)) {
                            side.book[z].pos = Some((r.pick.mint, s.exit));
                            m.fills += 1; m.wins += (s.plain > 0.0) as u64; m.plain += s.plain; m.cautious += s.cautious;
                            if r.p.early { m.e_fills += 1; m.e_plain += s.plain; m.e_cautious += s.cautious; }
                        }
                        break;
                    }
                }
                side.sum.refused += off as u64;
            }
        }
    }
    pub fn line(&self) -> String {
        let n = DRAWS as f64;
        let l: Vec<String> = VERS.iter().zip(&self.side).take(self.n.max(3)).map(|(v, s)| { let (m, t) = (&s.sum, TRIES[v.set]); format!("{} ({}/{}/{} tries{}) {:.1} buys ({:.1} early) fees {:.3} net {:+.3} / {:+.3} ◎", v.name, t[0], t[1], t[2], if v.set > 0 { ", places of 9 to 26 MODELLED" } else { "" },
            m.fills as f64 / n, m.e_fills as f64 / n, m.fees / n, (m.plain - m.fees) / n, (m.cautious - m.fees) / n) }).collect();
        format!("SL2 versions (notes, REPLAY of the same holders): {}", l.join(" | "))
    }
    /// the versions' money, a draw's mean. Without `early` their fills only are taken out (what the book would have done instead is not known)
    pub fn json(&self) -> serde_json::Value {
        let n = DRAWS as f64; let r9 = |x: f64| (x * 1e9).round() / 1e9; let r2 = |x: u64| (x as f64 / n * 100.0).round() / 100.0;
        let mut j = serde_json::json!({"slots": self.slots, "waiting": self.wait.len(), "draws": DRAWS, "places": Places::embedded().sha256[..12].to_string(), "modelled": "the places of tries 9 to 26 are MODELLED, not measured"});
        if self.n == 5 { j["forecast_no_answer"] = self.no_answer.into(); }
        for (v, s) in VERS.iter().zip(&self.side).take(self.n.max(3)) { let m = &s.sum; let t = TRIES[v.set];
            j[v.name] = serde_json::json!({"tries": [t[0], t[1], t[2]], "cut": match v.list { 1 => Some(CUT), 2 => Some(CUT_F), _ => None }, "modelled": v.set > 0, "slots": r2(m.slots), "fills": r2(m.fills), "wins": r2(m.wins), "fees": r9(m.fees / n), "plain": r9(m.plain / n), "cautious": r9(m.cautious / n), "net": r9((m.plain - m.fees) / n), "net_cautious": r9((m.cautious - m.fees) / n),
                "early": {"fills": r2(m.e_fills), "plain": r9(m.e_plain / n), "cautious": r9(m.e_cautious / n)}, "refused": m.refused, "lost": m.lost}); }
        j
    }
}

#[cfg(test)]
#[path = "seller2_vers_tests.rs"]
mod tests;
