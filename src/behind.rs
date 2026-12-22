// =====================================================================================================================
// dip90 PART 4: WHAT A FILL LANDED BEHIND (pure; log only). Lead, 22 Dec 2026: a live MC3 fill lost 38% by buying in the middle of a
// run of small sells from many wallets; behind ONE big sell the same arm made money. No arm's paper showed the difference.
//   THE TAG of a buy that meets the price `p_meet` at block position (slot, index):
//     sell_drop  price drop (%) of the single sell the buy landed behind = the last sell (not ours) before it in the two slots
//     sells2     sells of the token (not ours) in the buy's slot and the slot before, up to the buy
//     sellers2   distinct sellers among them
//     sold2      their SOL (the curve's SOL they took out, lamports)
//     cum_drop   price drop (%) from the highest price in those two slots to the price the buy met
//   One big sell: sell_drop ~ cum_drop, sellers2 = 1. A slide: sell_drop small, cum_drop large, many sellers.
// `Ring` = one token's trades of its newest slots (bounded); `Book` = the rings of every token of the feed (the engine's tag for
// live fills of every arm, key "behind_tag"); BOUNCER's core keeps a ring per followed token for its paper.
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// slots a ring keeps (the tag reads 2; a paper record can come a slot or two after its dump)
pub const KEEP_SLOTS: u64 = 6;
/// trades a ring keeps at most (a hot token's two slots)
pub const RING_CAP: usize = 512;
/// tokens a book keeps at most; a token with no trade for this many slots leaves at the sweep
pub const BOOK_CAP: usize = 60_000;
pub const BOOK_IDLE: u64 = 64;

/// one trade event: its block position, who, the curve SOL it moved, the price before / after it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tr { pub slot: u64, pub idx: u32, pub user: Pk, pub buy: bool, pub sol: u64, pub p0: f64, pub p1: f64 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tag { pub sell_drop: f64, pub sells2: u32, pub sellers2: u32, pub sold2: u64, pub cum_drop: f64 }
impl Tag {
    pub fn json(&self) -> serde_json::Value {
        let r = |x: f64| (x * 1e3).round() / 1e3;
        serde_json::json!({"sell_drop": r(self.sell_drop), "sells2": self.sells2, "sellers2": self.sellers2, "sold2": self.sold2, "cum_drop": r(self.cum_drop)})
    }
}

#[derive(Clone, Debug, Default)]
pub struct Ring { v: VecDeque<Tr>, pub last: u64 }
impl Ring {
    pub fn push(&mut self, t: Tr) {
        self.last = self.last.max(t.slot);
        let lo = self.last.saturating_sub(KEEP_SLOTS);
        while self.v.front().is_some_and(|f| f.slot < lo) { self.v.pop_front(); }
        if self.v.len() >= RING_CAP { self.v.pop_front(); }
        self.v.push_back(t);
    }
    pub fn len(&self) -> usize { self.v.len() }
    pub fn is_empty(&self) -> bool { self.v.is_empty() }
    /// the trades at positions in [(lo_slot, 0), (slot, idx)) (block order by (slot, index); a trade of the same tx index is not before)
    fn before(&self, lo_slot: u64, slot: u64, idx: u32) -> impl Iterator<Item = &Tr> { self.v.iter().filter(move |t| t.slot >= lo_slot && (t.slot, t.idx) < (slot, idx)) }
    /// THE TAG of a buy at (slot, idx) that meets `p_meet`; `not`: our wallet (its trades never count)
    pub fn tag(&self, slot: u64, idx: u32, p_meet: f64, not: &Pk) -> Tag {
        let lo = slot.saturating_sub(1);
        let mut g = Tag::default();
        let mut sellers: FxHashSet<Pk> = FxHashSet::default();
        let (mut hi, mut last_sell): (f64, Option<&Tr>) = (p_meet, None);
        for t in self.before(lo, slot, idx) {
            if t.user == *not { continue; }
            hi = hi.max(t.p0).max(t.p1);
            if !t.buy {
                g.sells2 += 1; g.sold2 += t.sol;
                sellers.insert(t.user);
                if last_sell.is_none_or(|l| (l.slot, l.idx) <= (t.slot, t.idx)) { last_sell = Some(t); }
            }
        }
        g.sellers2 = sellers.len() as u32;
        g.sell_drop = last_sell.map_or(0.0, |t| if t.p0 > 0.0 { (1.0 - t.p1 / t.p0) * 100.0 } else { 0.0 });
        g.cum_drop = if hi > 0.0 { ((1.0 - p_meet / hi) * 100.0).max(0.0) } else { 0.0 };
        g
    }
    /// the highest price a try signed since (from_slot, from_idx) and inside the two slots before (slot, idx) saw (the signing
    /// points of the tries that can still land now); None: no trade there
    pub fn max_since(&self, from: (u64, u32), slot: u64, idx: u32) -> Option<f64> {
        let lo = slot.saturating_sub(1);
        let mut hi: Option<f64> = None;
        for t in self.before(lo, slot, idx) {
            if (t.slot, t.idx) < from { continue; }
            // the standing price before the first trade of the span, then every price a trade left
            let x = if hi.is_none() && (t.slot, t.idx) > from { t.p0.max(t.p1) } else { t.p1 };
            hi = Some(hi.map_or(x, |h: f64| h.max(x)));
        }
        hi
    }
}

/// the rings of every token of the feed
#[derive(Debug, Default)]
pub struct Book { m: FxHashMap<Pk, Ring>, swept: u64, pub ovf: u64 }
impl Book {
    pub fn push(&mut self, mint: &Pk, t: Tr) {
        if let Some(r) = self.m.get_mut(mint) { r.push(t); return; }
        if self.m.len() >= BOOK_CAP { self.ovf += 1; return; }
        let mut r = Ring::default();
        r.push(t);
        self.m.insert(*mint, r);
    }
    pub fn tag(&self, mint: &Pk, slot: u64, idx: u32, p_meet: f64, not: &Pk) -> Option<Tag> { self.m.get(mint).map(|r| r.tag(slot, idx, p_meet, not)) }
    /// the price a buy right behind the trade at (slot, idx) meets = the price that trade left (None: not in the ring)
    pub fn price_after(&self, mint: &Pk, slot: u64, idx: u32) -> Option<f64> { self.m.get(mint)?.v.iter().rev().find(|t| (t.slot, t.idx) == (slot, idx)).map(|t| t.p1) }
    pub fn tokens(&self) -> usize { self.m.len() }
    /// tokens idle for BOOK_IDLE slots leave (a walk every 32 slots)
    pub fn sweep(&mut self, slot: u64) {
        if slot < self.swept + 32 { return; }
        self.swept = slot;
        let lo = slot.saturating_sub(BOOK_IDLE);
        self.m.retain(|_, r| r.last >= lo);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pk(b: u8) -> Pk { [b; 32] }
    fn tr(slot: u64, idx: u32, user: u8, buy: bool, sol: u64, p0: f64, p1: f64) -> Tr { Tr { slot, idx, user: pk(user), buy, sol, p0, p1 } }

    /// ONE big sell: the buy right behind it: sell_drop = cum_drop, one seller
    #[test]
    fn behind_one_big_sell() {
        let mut r = Ring::default();
        r.push(tr(99, 5, 1, true, 5, 99.0, 100.0));
        r.push(tr(100, 3, 2, false, 3_000_000_000, 100.0, 85.0));
        let g = r.tag(100, 4, 85.0, &pk(0xEE));
        assert_eq!((g.sells2, g.sellers2, g.sold2), (1, 1, 3_000_000_000));
        assert!((g.sell_drop - 15.0).abs() < 1e-9 && (g.cum_drop - 15.0).abs() < 1e-9);
        assert_eq!(g.json(), serde_json::json!({"sell_drop": 15.0, "sells2": 1, "sellers2": 1, "sold2": 3_000_000_000u64, "cum_drop": 15.0}));
        // a buy at the dump's own block index is not behind it; one in the next slot still sees it (the slot before)
        assert_eq!(r.tag(100, 3, 100.0, &pk(0xEE)).sells2, 0);
        assert_eq!(r.tag(101, 0, 85.0, &pk(0xEE)).sells2, 1);
        assert_eq!(r.tag(102, 0, 85.0, &pk(0xEE)).sells2, 0, "two slots later it is out of the tag");
    }

    /// A SLIDE: five small sells by four wallets over two slots: the last sell alone drops 2%, the run 14%
    #[test]
    fn behind_a_run_of_small_sells() {
        let mut r = Ring::default();
        let mut p = 100.0;
        for (k, (slot, idx, who)) in [(200u64, 1u32, 1u8), (200, 9, 2), (201, 2, 3), (201, 4, 1), (201, 8, 4)].iter().enumerate() {
            let p1 = p * if k == 4 { 0.98 } else { 0.965 };
            r.push(tr(*slot, *idx, *who, false, 400_000_000, p, p1));
            p = p1;
        }
        // our own sell in between never counts
        r.push(tr(201, 6, 0xEE, false, 1, 90.0, 90.0));
        let g = r.tag(201, 9, p, &pk(0xEE));
        assert_eq!((g.sells2, g.sellers2, g.sold2), (5, 4, 2_000_000_000));
        assert!((g.sell_drop - 2.0).abs() < 1e-9, "the single sell we landed behind: {}", g.sell_drop);
        assert!((g.cum_drop - (1.0 - p / 100.0) * 100.0).abs() < 1e-9 && g.cum_drop > 14.0);
        // the signing points of the tries that can land at (201, 9): the highest price since the window armed, inside two slots
        assert_eq!(r.max_since((0, 0), 201, 9), Some(100.0), "the standing price before the first trade of the span");
        assert!((r.max_since((200, 9), 201, 9).unwrap() - 100.0 * 0.965 * 0.965).abs() < 1e-9, "armed at (200, 9): the price that trade left");
        assert_eq!(r.max_since((201, 9), 201, 9), None);
    }

    #[test]
    fn behind_ring_and_book_bounds() {
        let mut r = Ring::default();
        for s in 0..20u64 { r.push(tr(s, 0, 1, false, 1, 1.0, 1.0)); }
        assert_eq!(r.len() as u64, KEEP_SLOTS + 1, "the newest slots only");
        for i in 0..(RING_CAP as u32 + 10) { r.push(tr(20, i, 1, true, 1, 1.0, 1.0)); }
        assert_eq!(r.len(), RING_CAP);
        let mut b = Book::default();
        b.push(&pk(1), tr(100, 0, 1, false, 7, 2.0, 1.0));
        b.push(&pk(2), tr(150, 0, 1, false, 7, 2.0, 1.0));
        assert_eq!((b.tokens(), b.price_after(&pk(1), 100, 0), b.price_after(&pk(1), 100, 1)), (2, Some(1.0), None));
        assert_eq!(b.tag(&pk(1), 100, 1, 1.0, &pk(9)).map(|g| (g.sells2, g.cum_drop)), Some((1, 50.0)));
        assert!(b.tag(&pk(3), 100, 1, 1.0, &pk(9)).is_none());
        b.sweep(170);
        assert_eq!(b.tokens(), 1, "a token idle for 64 slots leaves");
    }
}
