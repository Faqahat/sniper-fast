// =====================================================================================================================
// dip111 SELLER2 (sl2): A SLOT'S PICKS AND THEIR PAPER, pure (the engine's thread and the tests run this very code; the table and the ranking: seller2_pick.rs).
//   THE PICKS    at the end of slot s-2 every scored holder of every coin and SELLER's own picks for landing slot s become the slot's offers, best first
//                (`Desk::offers`), under the control file's numbers: lowest score, limit, his share, size, the upper bound of the size (it wins over all).
//   THE PAPER    26 slots after s, when what happened is known: ONE position in all, one coin a slot, the first offer the slots before allow is "tried" (the study's
//                order: seller2_pick.rs `Book`); it costs the table's failed tries' fee of the slot's leader, filled or not; it fills by the check on chain (his bag
//                at most `share` of what it was, whenever he sold) `place` transactions behind the one that opened it (src/seller_paper.rs, as SELLER's).
//   NOT TRIED    `no`: "late" (the landing slot had begun), "broken" (a hole in the coin's trades), "near_end" (80 SOL or more), "no_balance" (his real balance is
//                not known or 0). `why_not` counts them and the book's reasons.
// =====================================================================================================================
use super::pick::{rank, Book, Cand, No, Offer, Table};
use super::*;
use crate::seller_paper::{Ask, Paper, START_MAX};
use std::collections::{BTreeMap, VecDeque};

/// what the control file says about the picks (None: the table's)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules { pub bar: Option<f64>, pub limit: Option<f64>, pub share: Option<f64>, pub size: Option<f64>, pub size_max: f64, /// our place behind the tx that opened the check (the paper's)
    pub place: u32, /// SELLER's own picks stand in the ranking
    pub own: bool }
impl Default for Rules { fn default() -> Rules { Rules { bar: None, limit: None, share: None, size: None, size_max: 0.49, place: 40, own: true } } }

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
/// one scored holder: his number in the core's list of the slot
#[derive(Clone, Copy, Debug)]
pub struct Sc2 { pub at: u32, pub p: f32, pub money: f32, pub score: f64 }

/// what became of a slot's tried offer
#[derive(Clone, Debug)]
pub struct Would2 { pub pick: Pick2, /// how many offers the slot had, which of them was tried
    pub of: usize, pub nth: usize, pub paper: Paper, pub fee: f64, pub plain: f64, pub cautious: f64 }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sum { pub slots: u64, pub fills: u64, pub early: u64, pub wins: u64, pub fees: f64, pub plain: f64, pub cautious: f64 }
/// the arm's paper: all of it, the part of SELLER's own picks
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Money2 { pub all: Sum, pub own: Sum, /// still open when the stream had a hole
    pub lost: u64 }
/// where the coin-slots go
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cnt3 { pub slots: u64, pub rows: u64, /// rows whose score is over 0 / 10 / 20 m a buy
    pub over: [u64; 3], pub offers: u64, pub own: u64, pub slots_offer: u64, /// slots without any, with a second offer
    pub slots_more: u64, pub no: BTreeMap<&'static str, u64>, pub bal_diff: u64 }

/// THE ARM'S DESK: offers and paper
pub struct Desk { pub book: Book, pub cnt: Cnt3, pub money: Money2, wait: VecDeque<(u32, Vec<Pick2>, u32)>, sc: Vec<Sc2> }
impl Default for Desk { fn default() -> Desk { Desk { book: Book::default(), cnt: Cnt3::default(), money: Money2::default(), wait: VecDeque::new(), sc: Vec::new() } } }
impl Desk {
    pub fn waiting(&self) -> usize { self.wait.len() }
    /// a hole in the stream: what is open is not known any more
    pub fn forget(&mut self) { self.money.lost += self.wait.len() as u64; self.wait.clear(); self.book = Book::default(); }
    /// the scored holders of the slot just closed (`score_all` wrote them)
    pub fn scored(&self) -> &[Sc2] { &self.sc }

    /// every holder the core named at the end of slot t, scored. `p` / `money`: the outputs' numbers in the model
    #[allow(clippy::too_many_arguments)]
    pub fn score_all(&mut self, two: &Two, core: &Core, named: &[Named], m: &model::Model2, p: usize, money: usize, t: &Table, lead: u8) {
        self.sc.clear();
        let Some(xs) = core.keep_x.as_ref() else { return };
        let (mut r, mut b) = ([0f32; NF2], [0u8; NF2]);
        for (i, (n, x)) in named.iter().zip(xs).enumerate() {
            two.row(core, n, x, &mut r);
            m.bins(&r, &mut b);
            let q = m.outs[p].eval(&b);
            // (under a chance of 1e-4 the failed tries' fee alone is more than any buy pays: its money is not worked out)
            let v = if q > 1e-4 { m.outs[money].eval(&b) } else { 0.0 };
            let s = t.score(q, v, lead as usize);
            self.cnt.rows += 1;
            for (k, z) in [0.0, 0.010, 0.020].into_iter().enumerate() { self.cnt.over[k] += (s > z) as u64; }
            self.sc.push(Sc2 { at: i as u32, p: q, money: v, score: s });
        }
    }
    /// THE SLOT'S OFFERS, best first. `real`: his token account (None: balances are not followed: the bag of the inputs stands in)
    #[allow(clippy::too_many_arguments)]
    pub fn offers(&mut self, two: &Two, core: &Core, named: &[Named], own: &[OwnPick], t: &Table, k: &Rules, lead: u8, late: bool, slot: u32, real: Option<&crate::seller_both::Real>) -> Vec<Pick2> {
        self.cnt.slots += 1;
        let tb = t.with(k.bar, k.limit, k.share, k.size);
        let own: &[OwnPick] = if k.own { own } else { &[] };
        let c: Vec<Cand> = self.sc.iter().filter(|s| k.bar.is_none_or(|b| s.score > b) || own.iter().any(|o| o.mint == named[s.at as usize].mint)).map(|s| { let n = &named[s.at as usize]; Cand { mint: n.mint, holder: n.holder, score: s.score } }).collect();
        let o: Vec<Offer> = rank(&tb, &c, &own.iter().map(|o| (o.mint, o.holder)).collect::<Vec<_>>(), k.size_max);
        let v: Vec<Pick2> = o.iter().map(|o| {
            let s = self.sc.iter().find(|s| { let n = &named[s.at as usize]; n.mint == o.mint && n.holder == o.holder });
            let n = s.map(|s| &named[s.at as usize]);
            let w = own.iter().find(|w| o.own && w.mint == o.mint);
            let (pk, bag, v, age, xd, broken) = match (n, w) { (Some(n), _) => (n.holder_pk, n.bag, n.v, n.age, n.xd, n.broken), (None, Some(w)) => (w.holder_pk, w.bag, w.v, w.age, w.xd, w.broken), _ => unreachable!("an offer is a scored holder's or SELLER's") };
            let rl = real.and_then(|r| r.get(&o.mint, &pk));
            let x = s.map(|s| { let mut r = Box::new([0f32; NF2]); two.row(core, n.unwrap(), &core.keep_x.as_ref().unwrap()[s.at as usize], &mut r); r });
            let no = if late { Some("late") } else if broken { Some("broken") } else if v >= START_MAX { Some("near_end") } else if real.is_some() && rl.is_none_or(|r| r.1 == 0) { Some("no_balance") } else { None };
            if let Some(w) = no { *self.cnt.no.entry(w).or_default() += 1; }
            if let Some((_, q)) = rl { self.cnt.bal_diff += ((q as f64 - bag).abs() > bag * 1e-3) as u64; }
            Pick2 { mint: o.mint, slot, holder: o.holder, holder_pk: pk, own: o.own, sc: s.map_or(f64::NAN, |s| s.score), score: o.score, p: s.map_or(f32::NAN, |s| s.p), money: s.map_or(f32::NAN, |s| s.money), limit: o.limit, size: o.size, share: o.share,
                v, age, xd, bag, real: rl, broken, late, lead, no, hash: x.as_ref().map_or(0, |x| row_hash(x)), x }
        }).collect();
        self.cnt.offers += v.len() as u64; self.cnt.own += v.iter().filter(|p| p.own).count() as u64;
        self.cnt.slots_offer += !v.is_empty() as u64; self.cnt.slots_more += (v.len() > 1) as u64;
        v
    }
    /// the row of scored holder `s` (the records of rows that were not picked)
    pub fn row_of(&self, two: &Two, core: &Core, named: &[Named], s: &Sc2) -> Box<[f32; NF2]> { let mut r = Box::new([0f32; NF2]); two.row(core, &named[s.at as usize], &core.keep_x.as_ref().unwrap()[s.at as usize], &mut r); r }
    /// the slot's offers wait for what will have happened
    pub fn put(&mut self, v: Vec<Pick2>, place: u32) { if let Some(p) = v.first() { let due = p.slot + 26; self.wait.push_back((due, v, place)); } }
    /// the end of slot t: every slot whose 26 are over
    pub fn done(&mut self, t: u32, core: &Core, table_fee: impl Fn(u8) -> f64, cost: f64, out: &mut Vec<Would2>) {
        out.clear();
        while self.wait.front().is_some_and(|w| w.0 <= t) {
            let (_, v, place) = self.wait.pop_front().unwrap();
            let slot = v[0].slot;
            let mut hit = None;
            for (i, p) in v.iter().enumerate() {
                if p.no.is_some() { continue; }
                match self.book.why(slot, &p.mint) { None => { hit = Some(i); break; } Some(w) => *self.cnt.no.entry(match w { No::Busy => "position_open", No::Tries => "tries_on_another_coin", No::Same => "just_sold" }).or_default() += 1 }
            }
            let Some(i) = hit else { continue };
            let p = &v[i];
            self.book.tried = Some((p.mint, slot));
            let bag = p.real.map_or(p.bag, |r| r.1 as f64);
            let Some(g) = core.wallet(p.holder) else { self.money.lost += 1; continue };
            let Some(r) = core.paper(&p.mint, &Ask { s: slot, g, bag, b_max: p.b_max(), v_ref: p.v, drop: p.limit, size: p.size * 1e9, place, cost, fresh_only: false, ends: true }) else { self.money.lost += 1; continue };
            let fee = table_fee(p.lead);
            let (mut plain, mut cautious) = (0.0, 0.0);
            if let Some(f) = r.at { (plain, cautious) = (f.pnl, f.cautious); self.book.pos = Some((p.mint, f.exit)); }
            for s in [Some(&mut self.money.all), p.own.then_some(&mut self.money.own)].into_iter().flatten() {
                s.slots += 1; s.fees += fee;
                if r.at.is_some() { s.fills += 1; s.early += r.early as u64; s.wins += (plain > 0.0) as u64; s.plain += plain; s.cautious += cautious; }
            }
            out.push(Would2 { of: v.len(), nth: i, pick: v.into_iter().nth(i).unwrap(), paper: r, fee, plain, cautious });
        }
    }
}

#[cfg(test)]
#[path = "seller2_book_tests.rs"]
mod tests;
