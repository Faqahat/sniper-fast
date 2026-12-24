// THE FIRST SIGNS OF A DUMP, judged on every transaction as it arrives (LIVE) or in block order (WATCH, tapes). Pure.
//   1. the coin's price in its normal pool is `fall` under its high since our entry. The high counts only prices that stood at the end of a slot
//      (a purchase and its sale inside one slot make no high); the fall is judged after every single transaction
//   2. somebody who held exactly one of the operator's equal bags (0.5 % around it) sells at least `BAG_PART` of it, or anybody sells `BAG_ANY` of
//      a bag. Not "any of it": his holders sell dust all day (17,200 sales inside open pools on 24 tapes, all but 3 under 0.1 % of a bag)
use crate::ev::{Tx, E};
use arbx::pool::Trade;
use arbx::tx::Pk;

pub const FELL: &str = "the coin fell from its high";
pub const BAG: &str = "a holder of one of the operator's equal bags sells";
pub const BAG_PART: f64 = 0.02;
pub const BAG_ANY: f64 = 0.20;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guard { pub hi: f64, slot: u64, p: f64 }
impl Guard {
    pub fn at(slot: u64, p: f64) -> Guard { Guard { hi: p, slot, p } }
    /// the price after a transaction -> how far it is under the high
    pub fn see(&mut self, slot: u64, p: f64) -> f64 {
        if p <= 0.0 { return 0.0; }
        if slot > self.slot { self.hi = self.hi.max(self.p); self.slot = slot; }
        self.p = p;
        if self.hi > 0.0 { 1.0 - p / self.hi } else { self.hi = p; 0.0 }
    }
}
pub fn bag_sale(t: &Trade, bag: u64) -> bool {
    let (b, had, sold) = (bag as f64, t.user_base as f64, t.base as f64);
    !t.buy && bag > 0 && (((had / b - 1.0).abs() < 0.005 && sold >= BAG_PART * b) || sold >= BAG_ANY * b)
}
/// one transaction against one deposit: `after` = the normal pool's price once it is through
pub fn signs(tx: &Tx, norm: &Pk, bag: Option<u64>, after: f64, fall: f64, g: &mut Guard) -> (bool, bool) {
    let (mut any, mut sold) = (false, false);
    for e in &tx.evs { if let E::Trade(t, _) = e { if t.pool == *norm { any = true; sold |= bag.is_some_and(|b| bag_sale(t, b)); } } }
    (any && g.see(tx.slot, after) > fall, sold)
}
/// the operator's bag from the coin's biggest holdings (the node names twenty): the amount that at least five of them share within 0.5 %
pub fn bag_of(held: &[u64]) -> Option<u64> {
    let mut v: Vec<u64> = held.iter().copied().filter(|a| *a >= 10_000_000_000).collect();
    v.sort_unstable();
    let near = |a: u64| v.iter().filter(|b| (**b as f64 / a as f64 - 1.0).abs() < 0.005).count();
    let best = v.iter().copied().max_by_key(|a| near(*a))?;
    (near(best) >= 5).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lp_guard_high_and_fall() {
        let mut g = Guard::at(10, 100.0);
        assert!(g.see(11, 120.0) < 0.0 && g.see(11, 99.0) < 0.011); // 120 stood only inside slot 11: no high
        assert!(g.see(12, 110.0) < 0.0);
        assert!(g.see(13, 105.0) < 0.05);
        assert!(g.see(13, 104.0) > 0.05); // 110 stood at the end of slot 12
        assert_eq!(g.see(14, 0.0), 0.0);
    }
    #[test]
    fn lp_bag() {
        let b = 441_834_991_139u64;
        let mut v = vec![b; 17]; v.extend([3_430_453_120_000, 1_146_657_434_085, 25_000_000_000]);
        assert_eq!(bag_of(&v), Some(b));
        assert_eq!(bag_of(&[1_000_000_000_000, 5_000_000_000_000, 7_000_000_000]), None);
        let t = |had: u64, base: u64, buy: bool| Trade { buy, user_base: had, base, ..trade() };
        assert!(bag_sale(&t(b, b, false), b) && bag_sale(&t(b + 900_000, b / 40, false), b) && bag_sale(&t(3 * b, b / 4, false), b));
        assert!(!bag_sale(&t(b, 1_000, false), b) && !bag_sale(&t(b, b, true), b) && !bag_sale(&t(b / 9, b / 9, false), b));
    }
    fn trade() -> Trade { Trade { buy: false, pool: [0; 32], user: [0; 32], base: 0, q: 0, user_base: 0, pool_base: 0, pool_quote: 0, virt: 0, lp_bps: 0, proto_bps: 0, cr_bps: 0, quote_lp: 0, user_quote: 0, coin_creator: [0; 32] } }
}
