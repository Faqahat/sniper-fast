// =====================================================================================================================
// dip112 SWEEP (sw1): NAMING A COIN-SLOT AND ITS PAPER, the pure part. At the end of slot s-2, per coin: among its holders with chance >= `h` and worth >= `v` the one worth most;
// the coins by that worth. What the engine would have done with the slot and what it would have paid is written later, slot after slot in order, when the longest hold is over: by then
// it is known which windows and positions of T2 / RA / BOTH there were, whether SELLER named the slot, and whether he had sold a slot early.
// THE RULE OF THE STUDY (rule.py, price.py `clean` and `mc`, posthoc/saleseen.py), kept: a coin with a window of ours is no candidate; of the others the best one, no second choice; not in SELLER's slot;
// one position; the same coin again GAP slots after its sale; a sale of his in s-1 = nothing is sent; a launch the live gate refuses = nothing either (the slot is used up, as live). The money: every landing pattern's result averaged (`mean`), and one pattern drawn by a
// hash (`draw`): the drawn one says whether a position is open afterwards.
// =====================================================================================================================
use super::model::Model;
use super::walk::{self, Ask, Got};
use super::{Core, RowS};
use std::collections::VecDeque;

/// the same coin again so many slots after the sale; SOL a tried coin-slot (all its failed tries, MEASURED on r148)
pub const GAP: u32 = 12;
pub const FEE: f64 = 0.000065;

/// what a coin-slot is named and tried with: fixed at the moment it is named
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Set { pub h: f32, pub v: f32, /// lamports; the price fall and the part of his balance the check asks for
    pub size: u64, pub drop: f64, pub share: f64, pub late: u32, pub quiet: u32, pub cap: u32 }
#[derive(Clone, Debug)]
pub struct Named { pub r: Box<RowS>, pub h: f32, pub v: f32, /// the coin's place among the slot's named coins, how many there were
    pub nth: u32, pub of: u32, pub set: Set, /// his token account and what is in it (the engine; None: not known)
    pub real: Option<(crate::tx::Pk, u64)>, /// named when the slot before it was over already
    pub late: bool }
impl Named {
    /// B: what his account may hold at most when a try of ours buys
    pub fn b_max(&self) -> u64 { self.real.map_or(0, |r| (r.1 as f64 * self.set.share).floor() as u64) }
    pub fn ask(&self) -> Ask { let (r, s) = (&self.r, &self.set); Ask { s: r.s, g: r.g, bag: r.bag, vref: r.vref, share: s.share, drop: s.drop, spend: s.size as f64, late: s.late, quiet: s.quiet, cap: s.cap, trip: super::TRIP } }
}
/// what is known of a slot once it is over
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fact { /// T2, RA or BOTH had a window on the coin; one of them held a position; SELLER named the slot (any coin); and was live (then the slot is SELLER's); this very coin-slot is a pick of SELLER's
    pub win: bool, pub pos: bool, pub sl1: bool, pub sl1_live: bool, pub sl1_pick: bool, /// the launch a live arm would refuse (its word); nobody could say
    pub launch: Option<&'static str>, pub launch_open: bool }
#[derive(Clone, Debug)]
pub struct Would { pub n: Named, pub fact: Fact, /// None: tried
    pub why: Option<&'static str>, /// the part of his bag he sold in s-1, in s, in s+1
    pub sold: [f64; 3], /// a try behind him at our places: the part of the patterns that buys, plain, cautious (SOL, averaged over all patterns, before the failed tries)
    pub f: f64, pub plain: f64, pub cautious: f64, /// the drawn pattern's
    pub draw: Option<Got>, /// a refused launch (why "launch") that is in `Book::refused`
    pub apart: bool }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum { pub slots: u64, pub buys: f64, pub plain: f64, pub cautious: f64, pub fills: u64, pub d_plain: f64, pub d_cautious: f64, pub wins: u64 }
impl Sum {
    fn add(&mut self, f: f64, plain: f64, cautious: f64, d: Option<Got>) { self.slots += 1; self.buys += f; self.plain += plain; self.cautious += cautious; if let Some(g) = d { self.fills += 1; self.d_plain += g.plain; self.d_cautious += g.cautious; self.wins += (g.plain > 0.0) as u64; } }
    pub fn fees(&self) -> f64 { self.slots as f64 * FEE }
    pub fn net(&self) -> (f64, f64) { (self.plain - self.fees(), self.cautious - self.fees()) }
}
#[derive(Default)]
pub struct Book { wait: VecDeque<Named>, got: Vec<Option<Got>>, busy: u32, coin: u64, last: u32, /// what was tried; why the others were not
    pub sum: Sum, pub no: std::collections::BTreeMap<&'static str, u64>, pub named: u64, pub slots: u64, pub lost: u64, /// THE LAUNCHES A LIVE ARM REFUSES, apart from all of that: what they would have added, one position and GAP slots
    /// among themselves (`rbusy`, `rcoin`); they never hold the paper's position
    pub refused: Sum, rbusy: u32, rcoin: u64 }
fn hash(s: u32, m: u64) -> u64 { let mut x = (s as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ m; x ^= x >> 31; x = x.wrapping_mul(0x94D0_49BB_1331_11EB); x ^ (x >> 29) }

impl Book {
    /// the slot's named coins, best first
    pub fn name(&mut self, m: &Model, rows: &mut Vec<RowS>, set: Set, late: bool) -> Vec<Named> {
        let mut v: Vec<Named> = Vec::new();
        for r in rows.drain(..) {
            let Some((h, w)) = m.over(&r.x, set.h).filter(|x| x.1 >= set.v) else { continue };
            // (the rows come coin by coin)
            match v.last_mut() { Some(l) if l.r.m == r.m => if w >= l.v { *l = Named { r: Box::new(r), h, v: w, ..l.clone() }; }, _ => v.push(Named { r: Box::new(r), h, v: w, nth: 0, of: 0, set, real: None, late }) }
        }
        v.sort_by(|a, b| b.v.total_cmp(&a.v));
        let of = v.len() as u32;
        for (i, x) in v.iter_mut().enumerate() { (x.nth, x.of) = (i as u32, of); }
        self.named += v.len() as u64; self.slots += !v.is_empty() as u64;
        v
    }
    pub fn put(&mut self, v: Vec<Named>) { self.wait.extend(v); }
    pub fn waiting(&self) -> usize { self.wait.len() }
    pub fn forget(&mut self) { self.lost += self.wait.len() as u64; self.wait.clear(); self.busy = 0; self.rbusy = 0; }
    /// THE END OF SLOT `t`: what can be told by now, in slot order. `fact`: of a slot and a coin
    pub fn done(&mut self, t: u32, c: &Core, m: &Model, fact: impl Fn(u32, &Named) -> Fact, out: &mut Vec<Would>) {
        out.clear();
        while self.wait.front().is_some_and(|x| x.r.s + x.set.late + x.set.cap < t) {
            let n = self.wait.pop_front().unwrap();
            let s = n.r.s;
            let q = n.ask();
            let ok = c.paper(&n.r.mint, &q, &m.all, &mut self.got);
            let Some(ok) = ok else { self.lost += 1; continue };
            let (f, plain, cautious) = if ok { walk::mean(&self.got, m.all.n) } else { (0.0, 0.0, 0.0) };
            let sold = [s - 1, s, s + 1].map(|x| c.sold_in(&n.r.mint, n.r.g, x, n.r.bag));
            let fact = fact(s, &n);
            let why = if fact.win { Some("window") } else if s == self.last { Some("other coin") } else {
                // the slot's one candidate: whatever stops it now, no other coin takes its place
                self.last = s;
                if fact.sl1_live && fact.sl1 { Some("seller") } else if n.late { Some("late") } else if fact.pos || s <= self.busy { Some("position") } else if n.r.m == self.coin && s <= self.busy + GAP { Some("same coin") } else if sold[0] > 0.0 { Some("sale seen") } else if fact.launch.is_some() { Some("launch") } else { None }
            };
            let draw = if ok { self.got[(hash(s, n.r.m) % m.all.n as u64) as usize] } else { None };
            let mut apart = false;
            match why {
                Some(w) => {
                    *self.no.entry(w).or_default() += 1;
                    if w == "launch" && s > self.rbusy && !(n.r.m == self.rcoin && s <= self.rbusy + GAP) {
                        apart = true; self.refused.add(f, plain, cautious, draw);
                        if let Some(g) = draw { self.rbusy = g.exit; self.rcoin = n.r.m; }
                    }
                }
                None => { self.sum.add(f, plain, cautious, draw); if let Some(g) = draw { self.busy = g.exit; self.coin = n.r.m; } }
            }
            out.push(Would { n, fact, why, sold, f, plain, cautious, draw, apart });
        }
    }
}
