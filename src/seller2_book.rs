// =====================================================================================================================
// dip111 SELLER2 (sl2): A SLOT'S PICKS AND THEIR PAPER, pure (the engine's thread and the tests run this very code; the table and the ranking: seller2_pick.rs).
//   THE PICKS    at the end of slot s-2 every scored holder of every coin and SELLER's own picks for landing slot s become the slot's offers, best first
//                (`Desk::offers`), under the control file's numbers: lowest score, limit, his share, size, the upper bound of the size (it wins over all).
//   THE PAPER    27 slots after s, when what happened is known: ONE position in all, one coin a slot, the first offer the slots before allow is "tried" (the study's
//                order: seller2_pick.rs `Book`); it costs the table's failed tries' fee of the slot's leader, filled or not; it fills by the check on chain (his bag
//                at most `share` of what it was, whenever he sold) `place` transactions behind the one that opened it (src/seller_paper.rs, as SELLER's).
//                TWICE, each with its own position: tries good for slot s only (as SELLER sends today), and for s and s+1 ("sl2_deadline_slots": 1): there a slot
//                that did not fill is asked again in s+1, `place` behind the tx that opens the check there (or behind the slot's start when it is open).
//   REFUSED      dip112: a coin whose launch a live arm refuses (`done`'s `refused`: the live gate's own word) is not tried, as live: the slot goes to its next offer and no
//                position is held on it. What it would have paid is written beside (`Would2::launch`) and summed apart (`Money2::refused`), one position among themselves.
//   NOT TRIED    `no`: "late" (the landing slot had begun), "broken" (a hole in the coin's trades), "near_end" (80 SOL or more), "no_balance" (his real balance is
//                not known or 0). `why_not` counts them and the book's reasons.
// =====================================================================================================================
use super::pick::{rank, Book, Cand, No, Offer, Table, OUTS};
pub use super::pick::Rules;
use super::*;
use crate::seller_paper::{Ask, Fill, Paper, START_MAX};
use std::collections::{BTreeMap, VecDeque};

/// a pick of SELLER's own for the slot
#[derive(Clone, Debug)]
pub struct OwnPick { pub mint: Pk, pub holder: u64, pub holder_pk: Pk, pub bag: f64, pub v: f64, pub age: u32, pub xd: f64, pub broken: bool }
/// one offer of a slot
#[derive(Clone, Debug)]
pub struct Pick2 {
    pub mint: Pk, pub slot: u32, pub holder: u64, pub holder_pk: Pk, /// SELLER picked it itself
    pub own: bool, /// SOL a filled buy (the score), the number its band was looked up with; the chance to be filled, the money (NaN: this holder has no row here)
    pub sc: f64, pub score: f64, pub p: f32, pub money: f32, pub limit: f64, pub size: f64, pub share: f64,
    /// the coin at the end of s-2: SOL, age (slots), his part of the fall; his bag as the inputs see it, his token account and what is really in it
    pub v: f64, pub age: u32, pub xd: f64, pub bag: f64, pub real: Option<(Pk, u64)>, pub broken: bool, pub late: bool, pub lead: u8,
    /// why it is not tried at all; the row its score came from (None: an own pick this arm has no row of) and its hash
    pub no: Option<&'static str>, pub x: Option<Box<[f32; NF2]>>, pub hash: u64,
}
impl Pick2 {
    /// B: at most this may be left in his account
    pub fn b_max(&self) -> f64 { (self.real.map_or(self.bag, |r| r.1 as f64) * self.share).floor() }
}
/// one scored holder: his number in the core's list of the slot, the chance and the money he was scored with, what is bought at it (None: nothing): limit, size,
/// share; `big`: as SELLER's own pick he gets the larger size
#[derive(Clone, Copy, Debug)]
pub struct Sc2 { pub at: u32, pub p: f32, pub money: f32, pub score: f64, pub buy: Option<(f64, f64, f64)>, pub big: bool }
/// the two ways of the paper: tries good for their slot, for the next one too
pub const WAYS: [&str; 2] = ["s", "s1"];

/// what became of a slot's tried offer
#[derive(Clone, Debug)]
pub struct Would2 { pub pick: Pick2, /// how many offers the slot had, which of them was tried
    pub of: usize, pub nth: usize, pub paper: Paper, pub fee: f64, /// which ways tried it (bit 0: slot s only, bit 1: s and s + 1); filled in s + 1 only: (the check was open when it began, the tx's place, the fill)
    pub ways: u8, pub next: Option<(bool, u32, Fill)>, /// a live arm refuses the coin's launch: `ways` are those in which it is counted among the refused, nothing was tried
    pub launch: Option<&'static str>, /// the check stood open when the slot began: the tx (its place in s - 1) with the sale of his that did it
    pub opened: Option<u32> }
impl Would2 { /// what it paid in way `w` (None: not filled, or not tried)
    pub fn fill(&self, w: usize) -> Option<Fill> { if self.ways >> w & 1 == 0 { None } else if w == 0 { self.paper.at } else { self.paper.at.or(self.next.map(|n| n.2)) } } }
/// a slot that had something to try: its leader kind, and per way why nothing was tried (None: tried)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Went { pub slot: u32, pub lead: u8, pub no: [Option<No>; 2] }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sum { pub slots: u64, pub fills: u64, pub early: u64, pub wins: u64, pub fees: f64, pub plain: f64, pub cautious: f64 }
/// the arm's paper: all of it, the part of SELLER's own picks
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Money2 { pub all: Sum, pub own: Sum, /// apart from both: launches a live arm refuses, as if they could be bought
    pub refused: Sum, /// still open when the stream had a hole
    pub lost: u64 }
/// where the coin-slots go
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cnt3 { pub slots: u64, pub rows: u64, /// rows whose score is over 0 / 10 / 20 m a buy
    pub over: [u64; 3], pub offers: u64, pub own: u64, pub slots_offer: u64, /// slots without any, with a second offer
    pub slots_more: u64, pub no: BTreeMap<&'static str, u64>, pub bal_diff: u64 }

/// one way of the paper: its position, its money, why a slot's offers were not tried
#[derive(Clone, Debug, Default)]
pub struct Way { pub book: Book, /// the refused ones' own position
    pub shade: Book, pub money: Money2, pub no: BTreeMap<&'static str, u64> }
/// THE ARM'S DESK: offers and paper
#[derive(Default)]
pub struct Desk { pub way: [Way; 2], pub cnt: Cnt3, wait: VecDeque<(u32, Vec<Pick2>, u32)>, sc: Vec<Sc2>, /// dip113: the same holders under another bar (`alt_t`; seller2_vers.rs), only while that is asked for
    alt: Vec<Sc2>, pub alt_t: Option<Table>, /// the forecast's versions: bar 0, cut at 6 m
    pub alt6: Option<Table>, a6: Vec<Sc2>, /// dip114: SELLER 3's list: V3's choices with bar 0, cut at 6 m, whatever the control file makes of the table in force
    pub alt3: Option<Table>, a3: Vec<Sc2>, bins: Vec<[u8; NF2]>, ev: Vec<f32>, /// the slots `done` was asked for since the reader emptied it
    pub went: Vec<Went> }
impl Desk {
    pub fn waiting(&self) -> usize { self.wait.len() }
    /// a hole in the stream: what is open is not known any more
    pub fn forget(&mut self) { for w in &mut self.way { w.money.lost += self.wait.len() as u64; w.book = Book::default(); w.shade = Book::default(); } self.wait.clear(); }
    /// the scored holders of the slot just closed (`score_all` wrote them)
    pub fn scored(&self) -> &[Sc2] { &self.sc }

    /// every holder the core named at the end of slot t, scored. `at`: where in the model each output of the table stands; `t`: the table under the control file's
    /// numbers. Only outputs the table names are worked out: the chances of every row, a money only where it can matter (`Table::needs`), and the two that
    /// decide the size of SELLER's own picks (`own`: their coins and holders)
    #[allow(clippy::too_many_arguments)]
    pub fn score_all(&mut self, two: &Two, core: &Core, named: &[Named], m: &model::Model2, at: &[usize], t: &Table, lead: u8, own: &[OwnPick]) {
        self.sc.clear(); self.alt.clear(); self.a6.clear(); self.a3.clear();
        let Some(xs) = core.keep_x.as_ref() else { return };
        let n = named.len().min(xs.len());
        if n == 0 { return; }
        self.bins.resize(n.max(self.bins.len()), [0; NF2]);
        let mut r = [0f32; NF2];
        for (i, (q, x)) in named.iter().zip(xs).enumerate() { two.row(core, q, x, &mut r); m.bins(&r, &mut self.bins[i]); }
        let mut v = vec![[f32::NAN; OUTS]; n];
        let mut run = |o: usize, who: &[u32], v: &mut [[f32; OUTS]]| { if who.is_empty() { return; } m.outs[at[o]].eval_many(&self.bins, who, &mut self.ev); for (w, e) in who.iter().zip(&self.ev) { v[*w as usize][o] = *e; } };
        let all: Vec<u32> = (0..n as u32).collect();
        for o in t.chances() { run(o, &all, &mut v); }
        // (a table in force with fewer limits than V3's: the chances and the money of the others are worked out for SELLER 3 alone)
        let more = self.alt3.as_ref().filter(|z| z.rule_differs(t)); if let Some(z) = more { let h = t.chances(); for o in z.chances() { if !h.contains(&o) { run(o, &all, &mut v); } } }
        let hi: Vec<f32> = at.iter().map(|a| m.outs[*a].hi).collect();
        let (mut need, mut who) = (Vec::new(), vec![Vec::<u32>::new(); at.len()]);
        for i in 0..n {
            t.needs(&v[i], &hi, lead as usize, &mut need);
            if let Some(z) = more { let mut n3 = Vec::new(); z.needs(&v[i], &hi, lead as usize, &mut n3); for o in n3 { if !need.contains(&o) { need.push(o); } } }
            if let Some(b) = t.own.big { if own.iter().any(|w| w.mint == named[i].mint && w.holder == named[i].holder) { for o in [b.over, b.under] { if !need.contains(&o) { need.push(o); } } } }
            for o in &need { who[*o].push(i as u32); }
        }
        for (o, w) in who.iter().enumerate() { run(o, w, &mut v); }
        for (i, v) in v.iter().enumerate() {
            let a = t.answer(v, lead as usize);
            self.cnt.rows += 1;
            for (k, z) in [0.0, 0.010, 0.020].into_iter().enumerate() { self.cnt.over[k] += (a.score > z) as u64; }
            self.sc.push(Sc2 { at: i as u32, p: a.p, money: a.money, score: a.score, buy: a.at, big: t.big(v) });
            if let Some(t) = &self.alt_t { let a = t.answer(v, lead as usize); self.alt.push(Sc2 { at: i as u32, p: a.p, money: a.money, score: a.score, buy: a.at, big: t.big(v) }); }
            if let Some(t) = &self.alt6 { let a = t.answer(v, lead as usize); self.a6.push(Sc2 { at: i as u32, p: a.p, money: a.money, score: a.score, buy: a.at, big: t.big(v) }); }
            if let Some(t) = &self.alt3 { let a = t.answer(v, lead as usize); self.a3.push(Sc2 { at: i as u32, p: a.p, money: a.money, score: a.score, buy: a.at, big: false }); }
        }
    }
    /// THE SLOT'S OFFERS, best first. `t`: the table `score_all` had; `real`: his token account (None: balances are not followed: the bag of the inputs stands in)
    #[allow(clippy::too_many_arguments)]
    pub fn offers(&mut self, two: &Two, core: &Core, named: &[Named], own: &[OwnPick], t: &Table, k: &Rules, lead: u8, late: bool, slot: u32, real: Option<&crate::seller_both::Real>) -> Vec<Pick2> {
        self.cnt.slots += 1;
        let v = Self::list(&self.sc, two, core, named, own, t, k, lead, late, slot, real);
        for p in &v {
            if let Some(w) = p.no { *self.cnt.no.entry(w).or_default() += 1; }
            if let Some((_, q)) = p.real { self.cnt.bal_diff += ((q as f64 - p.bag).abs() > p.bag * 1e-3) as u64; }
        }
        self.cnt.offers += v.len() as u64; self.cnt.own += v.iter().filter(|p| p.own).count() as u64;
        self.cnt.slots_offer += !v.is_empty() as u64; self.cnt.slots_more += (v.len() > 1) as u64;
        v
    }
    /// dip113: the offers under `alt_t` (which 1), `alt6` (2) or `alt3` (3, SELLER 3's list), counted nowhere
    #[allow(clippy::too_many_arguments)]
    pub fn offers_alt(&self, which: u8, two: &Two, core: &Core, named: &[Named], own: &[OwnPick], k: &Rules, lead: u8, late: bool, slot: u32, real: Option<&crate::seller_both::Real>) -> Vec<Pick2> {
        let (t, sc) = match which { 1 => (&self.alt_t, &self.alt), 3 => (&self.alt3, &self.a3), _ => (&self.alt6, &self.a6) }; t.as_ref().map_or(Vec::new(), |t| Self::list(sc, two, core, named, own, t, k, lead, late, slot, real))
    }
    #[allow(clippy::too_many_arguments)]
    fn list(sc: &[Sc2], two: &Two, core: &Core, named: &[Named], own: &[OwnPick], t: &Table, k: &Rules, lead: u8, late: bool, slot: u32, real: Option<&crate::seller_both::Real>) -> Vec<Pick2> {
        let own: &[OwnPick] = if k.own { own } else { &[] };
        let c: Vec<Cand> = sc.iter().filter(|s| s.buy.is_some() || own.iter().any(|o| o.mint == named[s.at as usize].mint)).map(|s| { let n = &named[s.at as usize]; Cand { mint: n.mint, holder: n.holder, score: s.score, at: s.buy, big: s.big } }).collect();
        let o: Vec<Offer> = rank(t, &c, &own.iter().map(|o| (o.mint, o.holder)).collect::<Vec<_>>(), k.by_score);
        o.iter().map(|o| {
            let s = sc.iter().find(|s| { let n = &named[s.at as usize]; n.mint == o.mint && n.holder == o.holder });
            let n = s.map(|s| &named[s.at as usize]);
            let w = own.iter().find(|w| o.own && w.mint == o.mint);
            let (pk, bag, v, age, xd, broken) = match (n, w) { (Some(n), _) => (n.holder_pk, n.bag, n.v, n.age, n.xd, n.broken), (None, Some(w)) => (w.holder_pk, w.bag, w.v, w.age, w.xd, w.broken), _ => unreachable!("an offer is a scored holder's or SELLER's") };
            let rl = real.and_then(|r| r.get(&o.mint, &pk));
            let x = s.map(|s| { let mut r = Box::new([0f32; NF2]); two.row(core, n.unwrap(), &core.keep_x.as_ref().unwrap()[s.at as usize], &mut r); r });
            let no = if late { Some("late") } else if broken { Some("broken") } else if v >= START_MAX { Some("near_end") } else if real.is_some() && rl.is_none_or(|r| r.1 == 0) { Some("no_balance") } else { None };
            Pick2 { mint: o.mint, slot, holder: o.holder, holder_pk: pk, own: o.own, sc: s.map_or(f64::NAN, |s| s.score), score: o.score, p: s.map_or(f32::NAN, |s| s.p), money: s.map_or(f32::NAN, |s| s.money), limit: o.limit, size: o.size, share: o.share,
                v, age, xd, bag, real: rl, broken, late, lead, no, hash: x.as_ref().map_or(0, |x| row_hash(x)), x }
        }).collect()
    }
    /// the row of scored holder `s` (the records of rows that were not picked)
    pub fn row_of(&self, two: &Two, core: &Core, named: &[Named], s: &Sc2) -> Box<[f32; NF2]> { let mut r = Box::new([0f32; NF2]); two.row(core, &named[s.at as usize], &core.keep_x.as_ref().unwrap()[s.at as usize], &mut r); r }
    /// the slot's offers wait for what will have happened
    pub fn put(&mut self, v: Vec<Pick2>, place: u32) { if let Some(p) = v.first() { let due = p.slot + 27; self.wait.push_back((due, v, place)); } }
    /// the end of slot t: every slot whose 27 are over. `refused`: why a live arm refuses the launch of an offer's coin (None: it does not)
    pub fn done(&mut self, t: u32, core: &Core, table_fee: impl Fn(u8) -> f64, cost: f64, refused: impl Fn(&Pick2) -> Option<&'static str>, out: &mut Vec<Would2>) {
        out.clear();
        while self.wait.front().is_some_and(|w| w.0 <= t) {
            let (_, v, place) = self.wait.pop_front().unwrap();
            let slot = v[0].slot;
            let (mut hit, mut off) = ([None; 2], [None; 2]);
            let mut w = Went { slot, lead: v[0].lead, no: [None; 2] };
            for (y, way) in self.way.iter_mut().enumerate() {
                for (i, p) in v.iter().enumerate() {
                    if p.no.is_some() { continue; }
                    match way.book.why(slot, &p.mint).or_else(|| refused(p).map(|_| No::Launch)) { None => { hit[y] = Some(i); w.no[y] = None; break; } Some(o) => { if w.no[y].is_none() { w.no[y] = Some(o); } if o == No::Launch && off[y].is_none() && way.shade.why(slot, &p.mint).is_none() { off[y] = Some(i); } *way.no.entry(match o { No::Busy => "position_open", No::Tries => "tries_on_another_coin", No::Same => "just_sold", No::Launch => "launch_refused" }).or_default() += 1 } }
                }
            }
            if v.iter().any(|p| p.no.is_none()) { self.went.push(w); }
            for i in 0..v.len() {
                let of = |h: &[Option<usize>; 2]| h.iter().enumerate().fold(0u8, |a, (y, h)| a | ((*h == Some(i)) as u8) << y);
                let p = &v[i];
                // (a coin is refused in both ways or in none)
                let (ways, launch) = match of(&off) { 0 => (of(&hit), None), w => (w, refused(p)) };
                if ways == 0 { continue; }
                let bag = p.real.map_or(p.bag, |r| r.1 as f64);
                let q = core.wallet(p.holder).map(|g| Ask { s: slot, g, bag, b_max: p.b_max(), v_ref: p.v, drop: p.limit, size: p.size * 1e9, place, cost, fresh_only: false, ends: true });
                let r = q.and_then(|q| core.paper(&p.mint, &q).map(|r| (q, r)));
                let fee = table_fee(p.lead);
                let Some((q, r)) = r else { for (y, way) in self.way.iter_mut().enumerate() { if ways >> y & 1 == 1 && launch.is_none() { way.book.tried = Some((p.mint, slot)); way.money.lost += 1; } } continue };
                let next = if ways & 2 != 0 && r.at.is_none() { core.paper_next(&p.mint, &q) } else { None };
                let u = Would2 { of: v.len(), nth: i, pick: p.clone(), paper: r, fee, ways, next, launch, opened: if r.early { core.paper_opened(&p.mint, &q) } else { None } };
                for (y, way) in self.way.iter_mut().enumerate().filter(|x| ways >> x.0 & 1 == 1) {
                    let f = u.fill(y);
                    let book = if launch.is_some() { &mut way.shade } else { &mut way.book };
                    book.tried = Some((p.mint, slot));
                    if let Some(f) = f { book.pos = Some((p.mint, f.exit)); }
                    let m = &mut way.money;
                    for s in if launch.is_some() { [Some(&mut m.refused), None] } else { [Some(&mut m.all), p.own.then_some(&mut m.own)] }.into_iter().flatten() {
                        s.slots += 1; s.fees += fee;
                        if let Some(f) = f { s.fills += 1; s.early += (if u.paper.at.is_some() { u.paper.early } else { u.next.is_some_and(|n| n.0) }) as u64; s.wins += (f.pnl > 0.0) as u64; s.plain += f.pnl; s.cautious += f.cautious; }
                    }
                }
                out.push(u);
            }
        }
    }
}

#[cfg(test)]
#[path = "seller2_book_tests.rs"]
mod tests;
