// =====================================================================================================================
// dip100 SELLER (sl1): WHAT A TRY WOULD HAVE PAID (paper, src/seller.rs keeps the coins' trades for it). Asked when the arm names a holder for landing
// slot s (decided at the end of slot s-2), answered 28 slots after s-2, when the longest hold (25 slots) is over.
//   A TRY FILLS when, at its own place in the block, the holder's bag is <= `b_max` tokens AND the price is <= (1 - drop) x the price at the end of
//   slot s-2. That is what the check on chain reads: it does not ask WHEN he sold. The study counted only sales inside slot s (`fresh_only`); a
//   sale in slot s-1 passes the check as well (`early`): then the place counts from the start of the block.
//   OUR PLACE  `place` txs behind the tx that made both true; and the measured spread over 13 places (seller.rs H4, by that tx's fee).
//   THE EXIT   sold when 2 whole slots passed without a buy (lands 3 slots after the last buy), at most 25 slots after the buy.
//   MONEY      size x (1 - 1.25 %) buys, 1.25 % off the sale, `cost` SOL a round trip; plain = the others trade on as they did, cautious = our SOL
//              takes the place of the first buys behind us. Failed tries are not in it.
//   THE CURVE'S END (dip103, `ends`; live follows the same two numbers, ps101_sl1live.rs): this engine sells on the curve only. No try when the coin stands
//              at START_MAX or more at the end of slot s-2; a coin we hold is sold as soon as its curve stands at SELL_AT (the sale lands a slot later).
//              A curve that is full before the sale lands: NO SALE, all of the buy counts as lost (`stuck`).
//              START_MAX from the tapes of 21 to 24 Dec: 967 coin-slots both models armed, 17 at 80 SOL or more. The largest rises within a hold (28 slots) of a
//              coin that started under 80: 31 SOL (77 -> 108); 80 + 31 is still under the end at 115. Of all the tapes' coin-slots between 75 and 80 SOL 0.5 %
//              saw 100 within 28 slots and 0.1 % the end; between 90 and 95 SOL 8.5 % and 0.6 %
// =====================================================================================================================
use crate::seller::{addf64, Tx, KC, NQ, QQ};

/// the virtual SOL of a coin's curve (it starts at 30, it is full at 115): no pick at this or more; a coin we hold is sold at this or more; full
pub const START_MAX: f64 = 80e9;
pub const SELL_AT: u64 = 100_000_000_000;
pub const FULL: f64 = 115e9;

#[derive(Clone, Copy, Debug)]
pub struct Ask { pub s: u32, pub g: u32, pub bag: f64, pub b_max: f64, pub v_ref: f64, pub drop: f64, pub size: f64, pub place: u32, pub cost: f64, pub fresh_only: bool, /// the rules of the curve's end (above)
    pub ends: bool }
/// one place's result
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fill { pub v_in: f64, pub pnl: f64, pub cautious: f64, pub exit: u32, /// the curve was full before the sale: nothing came back
    pub stuck: bool }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Paper {
    /// the part of his bag (end of s-2) gone by the end of slot s-1 / of slot s; the price drop at the end of slot s
    pub sold1: f64, pub sold: f64, pub drop_end: f64,
    /// index of the tx that made a try fillable (early: 0), its fee, the price drop there; None: never in slot s
    pub trig: Option<(u32, u32, f64)>, pub early: bool,
    /// at our usual place: None = the price was back above the limit (or he bought again)
    pub at: Option<Fill>,
    /// over the 13 places: chance filled, plain, cautious (SOL)
    pub f: f64, pub pnl: f64, pub cautious: f64,
}

pub fn eval(a: &[Tx], q: &Ask, h4: &[[f64; NQ]; 3]) -> Paper {
    let mut r = Paper::default();
    let lo = a.partition_point(|x| x.s < q.s - 1);
    let pp = a.partition_point(|x| x.s < q.s);
    let pe = a.partition_point(|x| x.s <= q.s);
    let mut bal = q.bag;
    for x in &a[lo..pp] { if x.g == q.g { bal -= x.dt; } }
    r.sold1 = 1.0 - bal / q.bag;
    let ok = |v: f64, e: f64| 1.0 - (v / q.v_ref) * (v / q.v_ref) >= q.drop - e;
    let start = bal;
    // (e: the last trade tx before our place; the state there)
    let mut d: Option<(usize, u32, u32, f64)> = None;
    if !q.fresh_only && bal <= q.b_max && pp > 0 && ok(a[pp - 1].va, 1e-12) { d = Some((pp - 1, 0, 0, a[pp - 1].va)); r.early = true; }
    for (z, x) in a.iter().enumerate().take(pe).skip(pp) {
        if x.g == q.g { bal -= x.dt; }
        // the study's own condition: half of what he held when the slot began
        let gone = if q.fresh_only { (start - bal) / start >= 0.5 - 1e-12 } else { bal <= q.b_max };
        if d.is_none() && !x.own && gone && ok(x.va, 1e-12) { d = Some((z, x.i, x.fee, x.va)); }
    }
    r.sold = 1.0 - bal / q.bag;
    if pe > 0 { r.drop_end = 1.0 - (a[pe - 1].va / q.v_ref).powi(2); }
    let Some((dz, di, dfee, dv)) = d else { return r };
    r.trig = Some((di, dfee, 1.0 - (dv / q.v_ref).powi(2)));
    if q.ends && q.v_ref >= START_MAX { return r; }
    let at = |sl: u32, iq: u32| fill_at(a, q, lo, (dz, dv), sl, iq);
    r.at = at(q.s, di + q.place);
    let cl = if dfee > 400_000 { 2 } else if dfee > 80_000 { 1 } else { 0 };
    for (k, w) in h4[cl].iter().enumerate() {
        let (sl, iq) = if QQ[k] >= 0 { (q.s, di + QQ[k] as u32) } else { (q.s + 1, (-QQ[k]) as u32) };
        if let Some(f) = at(sl, iq) { addf64(&mut r.f, *w); r.pnl += w * f.pnl; r.cautious += w * f.cautious; }
    }
    r
}
/// a try that stands at place `iq` of slot `sl`, its check open since tx `d` (its number in `a`, the coin's SOL there); `lo`: the first trade of slot s-1
fn fill_at(a: &[Tx], q: &Ask, lo: usize, d: (usize, f64), sl: u32, iq: u32) -> Option<Fill> {
    // his bag at the place (he may have bought again)
    let bag_at = |e: usize| { let mut b = q.bag; for x in &a[lo..=e.min(a.len() - 1)] { if x.g == q.g && x.s >= q.s - 1 { b -= x.dt; } } b };
    let (mut e, mut v) = d;
    while e + 1 < a.len() && (a[e + 1].s < sl || (a[e + 1].s == sl && a[e + 1].i <= iq)) {
        e += 1;
        if a[e].own { continue; }
        if a[e].ds > 0.0 { v += a[e].ds; } else if a[e].dt > 0.0 { v = KC / (KC / v + a[e].dt); }
    }
    if !low(q, v, 1e-9) || (!q.fresh_only && bag_at(e) > q.b_max) { return None; }
    let (p, x, f) = hold(a, e, v, sl, iq, q.size, false, q.ends);
    let (c, ..) = hold(a, e, v, sl, iq, q.size, true, q.ends);
    Some(Fill { v_in: v, pnl: p - q.cost, cautious: c - q.cost, exit: x, stuck: f })
}
/// the price stands low enough
fn low(q: &Ask, v: f64, e: f64) -> bool { 1.0 - (v / q.v_ref) * (v / q.v_ref) >= q.drop - e }
/// dip111, THE SLOT BEHIND: the tries of slot s are good for s+1 too ("sl2_deadline_slots": 1) and none was filled in s. The first moment of s+1 at which his bag and the
/// price pass the check (from its start: true), the tx's place there, the fill `place` behind it. It asks for a try of ours at that place: how many of the tries of s
/// really land that late is not in it
pub fn next(a: &[Tx], q: &Ask) -> Option<(bool, u32, Fill)> {
    if q.ends && q.v_ref >= START_MAX { return None; }
    let n = q.s + 1;
    let lo = a.partition_point(|x| x.s < q.s - 1);
    let (pp, pe) = (a.partition_point(|x| x.s < n), a.partition_point(|x| x.s <= n));
    let mut bal = q.bag;
    for x in &a[lo..pp] { if x.g == q.g { bal -= x.dt; } }
    let mut d = (bal <= q.b_max && pp > 0 && low(q, a[pp - 1].va, 1e-12)).then(|| (pp - 1, 0, a[pp - 1].va, true));
    for (z, x) in a.iter().enumerate().take(pe).skip(pp) {
        if d.is_some() { break; }
        if x.g == q.g { bal -= x.dt; }
        if !x.own && bal <= q.b_max && low(q, x.va, 1e-12) { d = Some((z, x.i, x.va, false)); }
    }
    let (z, i, v, open) = d?;
    fill_at(a, q, lo, (z, v), n, i + q.place).map(|f| (open, i, f))
}
/// dip112: the check stood open when slot s began (`Paper::early`): the place in s-1 of the tx with the sale of his that left him `b_max` or less
pub fn opened(a: &[Tx], q: &Ask) -> Option<u32> {
    let (mut bal, mut o) = (q.bag, None);
    for x in &a[a.partition_point(|x| x.s < q.s - 1)..a.partition_point(|x| x.s < q.s)] { if x.g == q.g { bal -= x.dt; o = if bal <= q.b_max { o.or(Some(x.i)) } else { None }; } }
    o
}
/// buy `spend` lamports right behind trade e (state v), sold when 2 slots passed without a buy; `ends`: a slot behind the tx that brought the curve to SELL_AT,
/// and never when it is full by then: (SOL made, the slot of the sale, full)
#[allow(clippy::too_many_arguments)]
fn hold(a: &[Tx], e: usize, v: f64, sl: u32, iq: u32, spend: f64, absorb: bool, ends: bool) -> (f64, u32, bool) {
    let xin = spend / 1.0125;
    let v1 = v + xin;
    let q = KC / v - KC / v1;
    let (mut cur, mut bud) = (v1, if absorb { xin } else { 0.0 });
    let mut xs = sl + 3;
    let mut top = false;
    if ends && cur >= SELL_AT as f64 { (top, xs) = (true, sl + 1); }
    for x in &a[(e + 1).min(a.len())..] {
        if (x.s, x.i) >= (xs, iq) { break; }
        if ends && (x.va >= FULL || cur >= FULL) { return (-spend / 1e9, x.s, true); }
        if x.own { continue; }
        if x.ds > 0.0 { let mut d = x.ds; if bud > 0.0 { let u = bud.min(d); bud -= u; d -= u; } cur += d; if !top { xs = (x.s + 3).min(sl + 25); } } else if x.dt > 0.0 { cur = KC / (KC / cur + x.dt); }
        if ends && !top && x.va.max(cur) >= SELL_AT as f64 { top = true; xs = xs.min(x.s + 1); }
    }
    if ends && cur >= FULL { return (-spend / 1e9, xs, true); }
    (((cur - KC / (KC / cur + q)) * 0.9875 - spend) / 1e9, xs, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOL: f64 = 1e9;
    /// (slot, index, wallet, SOL in / tokens back as SOL out) after a coin that stands at `v`; wallet 7 is the holder
    fn txs(mut v: f64, l: &[(u32, u32, u32, f64)]) -> Vec<Tx> {
        let mut o = vec![Tx { s: 99, i: 1, g: 1, fee: 5_000, own: false, va: v, ds: 1.0, dt: -1.0 }];
        for &(s, i, g, d) in l { let w = v; v += d; o.push(Tx { s, i, g, fee: 5_000, own: false, va: v, ds: d, dt: KC / v - KC / w }); }
        o
    }
    const B: f64 = 6.0;
    fn run(v: f64, ends: bool, l: &[(u32, u32, u32, f64)]) -> Paper {
        // he sells all he has (6 SOL of the curve) in slot 102, index 5; our place: 5 + 40
        let mut x = vec![(102, 5, 7, -B * SOL)]; x.extend(l.iter().map(|q| (q.0, q.1, q.2, q.3 * SOL)));
        let a = txs(v, &x);
        let bag = a[1].dt;
        eval(&a, &Ask { s: 102, g: 7, bag, b_max: (bag * 0.501).floor(), v_ref: v, drop: 0.08, size: 0.25 * SOL, place: 40, cost: 0.0021, fresh_only: false, ends }, &[[0.0; NQ]; 3])
    }
    /// tries good for one slot more: a sale in s+1 fills them there, and a check that stands open when s+1 begins does too; what filled in s, and what is over, is no matter of it
    #[test]
    fn sl2_the_slot_behind() {
        let go = |sale: (u32, u32), more: &[(u32, u32, u32, f64)], b: f64, drop: f64| {
            let mut x = vec![(sale.0, sale.1, 7, -B * SOL)]; x.extend(more.iter().map(|q| (q.0, q.1, q.2, q.3 * SOL)));
            let a = txs(50.0 * SOL, &x); let bag = a[1].dt;
            let q = Ask { s: 102, g: 7, bag, b_max: (bag * b).floor(), v_ref: 50.0 * SOL, drop, size: 0.49 * SOL, place: 40, cost: 0.0023, fresh_only: false, ends: true };
            (eval(&a, &q, &[[0.0; NQ]; 3]).at, next(&a, &q))
        };
        // he sells in s+1 at place 5: never a fill in s, one in s+1 at place 45, sold 3 slots later
        let (s, n) = go((103, 5), &[(104, 9, 9, 2.0)], 0.99, 0.08); assert!(s.is_none()); let (open, i, f) = n.unwrap(); assert_eq!((open, i, f.exit), (false, 5, 107)); assert!((f.v_in - 44.0 * SOL).abs() < 1.0 && f.pnl > 0.0);
        // in s+2: too late for both
        assert_eq!(go((104, 5), &[], 0.99, 0.08), (None, None));
        // he sells in s, a buy puts the price back up at once, a sale of somebody else in s+1 brings it down again: open only in s+1 (his bag is gone since s)
        let (s, n) = go((102, 5), &[(102, 20, 9, 5.0), (103, 30, 9, -4.0), (104, 9, 9, 2.0)], 0.99, 0.08); assert!(s.is_none(), "{s:?}"); assert_eq!((n.unwrap().0, n.unwrap().1), (false, 30));
        // his sale opens it in s and it still stands open when s+1 begins: the place counts from the slot's start
        let (s, n) = go((102, 5), &[], 0.99, 0.08); assert!(s.is_some()); assert_eq!((n.unwrap().0, n.unwrap().1), (true, 0));
        // the limit and his share are asked in s+1 as in s
        assert_eq!(go((103, 5), &[], 0.99, 0.30), (None, None));
        let (_, n) = go((103, 5), &[(104, 1, 7, 6.0)], 0.99, 0.08); assert!(n.is_some(), "he buys again behind our place"); assert!(go((103, 5), &[(103, 30, 7, 6.0)], 0.99, 0.001).1.is_none(), "he bought again before it");
    }
    /// which sale of his opened the check before the slot began: the first one that left him B or less, unless he bought again
    #[test]
    fn sl2_the_sale_that_opened_it() {
        let go = |l: &[(u32, u32, u32, f64)], b: f64| {
            let a = txs(50.0 * SOL, &l.iter().map(|q| (q.0, q.1, q.2, q.3 * SOL)).collect::<Vec<_>>());
            let bag = KC / (44.0 * SOL) - KC / (50.0 * SOL);
            let q = Ask { s: 102, g: 7, bag, b_max: (bag * b).floor(), v_ref: 50.0 * SOL, drop: 0.08, size: 0.49 * SOL, place: 40, cost: 0.0023, fresh_only: false, ends: true };
            (eval(&a, &q, &[[0.0; NQ]; 3]).early, opened(&a, &q))
        };
        assert_eq!(go(&[(101, 5, 7, -6.0)], 0.5), (true, Some(5)));
        // in two parts: the second one; somebody else's sale is no matter
        assert_eq!(go(&[(101, 5, 7, -2.0), (101, 9, 8, -1.0), (101, 12, 7, -4.0)], 0.5), (true, Some(12)));
        // sold, bought back, sold again: the last time it opened; bought back for good, or sold in s: not before the slot
        assert_eq!(go(&[(101, 5, 7, -6.0), (101, 9, 7, 6.0), (101, 14, 7, -6.0)], 0.5), (true, Some(14)));
        assert_eq!(go(&[(101, 5, 7, -6.0), (101, 9, 7, 6.0)], 0.5), (false, None)); assert_eq!(go(&[(102, 5, 7, -6.0)], 0.5), (false, None));
    }
    /// a coin at 80 SOL or more is no pick; one lamport under it is
    #[test]
    fn sl1_no_try_near_the_end_of_the_curve() {
        let r = run(START_MAX, true, &[]); assert!(r.at.is_none() && r.f == 0.0 && r.trig.is_some());
        assert!(run(START_MAX, false, &[]).at.is_some(), "the study's rule");
        let r = run(START_MAX - 1.0, true, &[]); assert!(r.at.is_some());
    }
    /// a curve that comes to 100 SOL: the sale lands a slot behind that tx, though buys go on; one that is full before the sale: no sale, all lost
    #[test]
    fn sl1_the_curves_end_in_the_paper() {
        // 79 -> 73 (his sale) -> 97 in 103, 101 in 104, a buy in every slot behind it
        let up: Vec<_> = [(103, 50, 9, 24.0), (104, 50, 9, 4.0), (105, 60, 9, 1.0), (106, 50, 9, 1.0), (107, 50, 9, 1.0)].to_vec();
        let (a, b) = (run(79.0 * SOL, true, &up).at.unwrap(), run(79.0 * SOL, false, &up).at.unwrap());
        assert_eq!((a.exit, b.exit, a.stuck), (105, 110, false)); assert!(a.pnl > 0.05 && b.pnl > a.pnl, "{a:?} {b:?}");
        // never at 100: its own exit, the same as without the rule
        let low = [(103, 50, 9, 20.0), (105, 50, 9, 5.0)]; let (a, b) = (run(79.0 * SOL, true, &low).at, run(79.0 * SOL, false, &low).at); assert!(a == b && a.unwrap().exit == 108);
        // full in slot 105 before our sale's place: 0.25 and the round trip's cost are gone. The rule of before booked a win there
        let full = [(103, 50, 9, 24.0), (104, 50, 9, 4.0), (105, 3, 9, 14.1)]; let (a, b) = (run(79.0 * SOL, true, &full).at.unwrap(), run(79.0 * SOL, false, &full).at.unwrap());
        assert!(a.stuck && (a.pnl + 0.2521).abs() < 1e-9 && (a.cautious + 0.2521).abs() < 1e-9 && b.pnl > 0.1, "{a:?} {b:?}");
        // full in one tx: the same; full behind our sale: sold
        assert!(run(79.0 * SOL, true, &[(103, 50, 9, 42.1)]).at.unwrap().stuck);
        let r = run(79.0 * SOL, true, &[(103, 50, 9, 28.0), (104, 60, 9, 15.0)]).at.unwrap(); assert!(!r.stuck && r.exit == 104 && r.pnl > 0.1, "{r:?}");
    }
}
