//! dip115 (12-29): the notes book of MARKHOR 2's pools by hand: four positions, one a pool, the names' early sale, the money without the five best coins, a hole
use super::*;
fn near(a: f64, b: f64) -> bool { (a - b).abs() < 1e-6 }
/// a pick of pool `p` in slot `s` that every landing pattern buys: `gain` before the trip's cost, sold in `exit`
fn buy(b: &mut Books, s: u32, p: u32, gain: f32, exit: u32, f1: f64) -> usize {
    let k = Pick { p, m8: 1_000 + p as u64, s, ..Default::default() }; let q = Priced { f1, to: vec![vec![0; PATS]; LINES.len()], st: vec![State { plain: gain, cautious: gain / 2.0, exit, sold: true }], seen: Seen::default(), known: true }; b.add(&k, &q, Places::embedded())
}
#[test]
fn dip115_mk2p_the_book() {
    // four positions: the fifth pool waits, until one is sold (the slot of the sale itself is still taken)
    let mut b = Books::new(1); for p in 1..=4 { assert_eq!(buy(&mut b, 100, p, 0.1, 110 + p, -1.0), 1, "pool {p}"); } assert_eq!(buy(&mut b, 101, 5, 0.1, 130, -1.0), 0, "a fifth position"); assert_eq!(buy(&mut b, 111, 5, 0.1, 130, -1.0), 0); assert_eq!(buy(&mut b, 112, 5, 0.1, 130, -1.0), 1);
    // one position a pool; free again behind its sale
    let mut b = Books::new(1); assert_eq!(buy(&mut b, 100, 1, 0.1, 110, -1.0), 1); assert_eq!(buy(&mut b, 110, 1, 0.1, 120, -1.0), 0); assert_eq!(buy(&mut b, 111, 1, 0.1, 120, -1.0), 1);
    // a name sold at half of the slot before: a guess that sees 60 or 75 % of it sends nothing, the one that sees 40 % does
    let mut b = Books::new(1); assert_eq!(buy(&mut b, 100, 1, 0.1, 110, 0.5), 0); assert_eq!([0, 1, 2].map(|c| (b.money_at(0, c).tried, b.money_at(0, c).fills)), [(1.0, 1.0), (0.0, 0.0), (0.0, 0.0)]);
    // the money: the trip and the tries' fees off; without the FIVE best coins
    let mut b = Books::new(2); for i in 0..7u32 { buy(&mut b, 200 + 50 * i, i, 0.01 * (i + 1) as f32, 210 + 50 * i, -1.0); } let m = b.money(0); let fee = 7.0 * Places::embedded().fee(0, 0);
    assert!(near(m.fills, 7.0) && near(m.fees, fee) && near(m.plain, 0.28 - 7.0 * COST - fee) && near(m.cautious, 0.14 - 7.0 * COST - fee) && near(m.n5, 0.03 - 2.0 * COST - fee) && near(m.c5, 0.015 - 2.0 * COST - fee) && b.picks == 7, "{m:?}");
    // a hole: what is open is forgotten, the money stays
    let mut b = Books::new(1); for p in 1..=4 { buy(&mut b, 100, p, 0.1, 900, -1.0); } b.forget(); for p in 1..=4 { assert_eq!(buy(&mut b, 101, p, 0.1, 900, -1.0), 1, "pool {p} behind a hole"); } assert_eq!(buy(&mut b, 101, 5, 0.1, 900, -1.0), 0); assert!(near(b.money_at(0, 1).fills, 8.0));
}
