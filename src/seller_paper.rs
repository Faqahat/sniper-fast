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
// =====================================================================================================================
use crate::seller::{addf64, Tx, KC, NQ, QQ};

#[derive(Clone, Copy, Debug)]
pub struct Ask { pub s: u32, pub g: u32, pub bag: f64, pub b_max: f64, pub v_ref: f64, pub drop: f64, pub size: f64, pub place: u32, pub cost: f64, pub fresh_only: bool }
/// one place's result
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fill { pub v_in: f64, pub pnl: f64, pub cautious: f64, pub exit: u32 }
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
    // his bag at the place (he may have bought again)
    let bag_at = |e: usize| { let mut b = q.bag; for x in &a[lo..=e.min(a.len() - 1)] { if x.g == q.g && x.s >= q.s - 1 { b -= x.dt; } } b };
    let at = |sl: u32, iq: u32| -> Option<Fill> {
        let (mut e, mut v) = (dz, dv);
        while e + 1 < a.len() && (a[e + 1].s < sl || (a[e + 1].s == sl && a[e + 1].i <= iq)) {
            e += 1;
            if a[e].own { continue; }
            if a[e].ds > 0.0 { v += a[e].ds; } else if a[e].dt > 0.0 { v = KC / (KC / v + a[e].dt); }
        }
        if !ok(v, 1e-9) || (!q.fresh_only && bag_at(e) > q.b_max) { return None; }
        let (p, x) = hold(a, e, v, sl, iq, q.size, false);
        let (c, _) = hold(a, e, v, sl, iq, q.size, true);
        Some(Fill { v_in: v, pnl: p - q.cost, cautious: c - q.cost, exit: x })
    };
    r.at = at(q.s, di + q.place);
    let cl = if dfee > 400_000 { 2 } else if dfee > 80_000 { 1 } else { 0 };
    for (k, w) in h4[cl].iter().enumerate() {
        let (sl, iq) = if QQ[k] >= 0 { (q.s, di + QQ[k] as u32) } else { (q.s + 1, (-QQ[k]) as u32) };
        if let Some(f) = at(sl, iq) { addf64(&mut r.f, *w); r.pnl += w * f.pnl; r.cautious += w * f.cautious; }
    }
    r
}
/// buy `spend` lamports right behind trade e (state v), sold when 2 slots passed without a buy: (SOL made, the slot of the sale)
fn hold(a: &[Tx], e: usize, v: f64, sl: u32, iq: u32, spend: f64, absorb: bool) -> (f64, u32) {
    let xin = spend / 1.0125;
    let v1 = v + xin;
    let q = KC / v - KC / v1;
    let (mut cur, mut bud) = (v1, if absorb { xin } else { 0.0 });
    let mut xs = sl + 3;
    for x in &a[(e + 1).min(a.len())..] {
        if (x.s, x.i) >= (xs, iq) { break; }
        if x.own { continue; }
        if x.ds > 0.0 { let mut d = x.ds; if bud > 0.0 { let u = bud.min(d); bud -= u; d -= u; } cur += d; xs = (x.s + 3).min(sl + 25); } else if x.dt > 0.0 { cur = KC / (KC / cur + x.dt); }
    }
    (((cur - KC / (KC / cur + q)) * 0.9875 - spend) / 1e9, xs)
}
