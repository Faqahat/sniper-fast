// =====================================================================================================================
// dip112 SWEEP (sw1): WHAT A TRY PAYS (REPLAY), the study's kernels to the bit (sellerup's gen.py `fire`, core.py `hold`): a coin-slot's landed tries stand where one of our
// real SELLER coin-slots had them (model.rs `Pats`); the first one that finds his bag <= `share` of what it was AND the price <= (1 - `drop`) x the price at the end of
// s-2 buys. Sold after `quiet` whole slots without a buy (it lands at place XI of the slot after that), `cap` slots after the buy at the latest; at 100 SOL on the curve
// a slot later; a curve that is full first: all lost. plain = the others trade on as they did, cautious = our SOL takes the place of the first buys behind us. Our own
// trades on the tape are left out of the price. `trip` = what a round trip costs. A sale of his that already stood open before slot s = no buy at all (the engine has seen it).
// =====================================================================================================================
use super::model::Pats;
use crate::seller::KC;

/// one tx on the coin: slot, place in the block, the wallet (its address' first 8 bytes), ours; the curve's SOL after it, by how much it rose, the tokens that came back (below 0: went out); `cb` / `cs`: SOL bought / sold on
/// the coin so far, this one in it; `new`: the wallet's first
#[derive(Clone, Copy, Debug, Default)]
pub struct Tx { pub s: u32, pub i: u32, pub g: u64, pub own: bool, pub new: bool, pub va: f64, pub ds: f64, pub dt: f64, pub cb: f64, pub cs: f64 }
/// where in its block a sale of ours stands
const XI: u32 = 120;
const TOP: f64 = 100e9;
const FULL: f64 = 115e9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask { pub s: u32, pub g: u64, pub bag: f64, pub vref: f64, pub share: f64, pub drop: f64, /// lamports
    pub spend: f64, pub late: u32, pub quiet: u32, pub cap: u32, /// SOL
    pub trip: f64 }
/// one pattern's result: SOL made after the round trip, the slots of the buy and of the sale
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Got { pub plain: f64, pub cautious: f64, pub buy: u32, pub exit: u32 }
#[inline]
fn step(x: &Tx, v: f64) -> f64 { if x.own { v } else if x.ds > 0.0 { v + x.ds } else if x.dt > 0.0 { KC / (KC / v + x.dt) } else { v } }

/// the buy stands right behind trade `e` (the coin at `v`), at place `iq` of slot `sl`: (SOL made, the sale's slot)
#[allow(clippy::too_many_arguments)]
fn hold(a: &[Tx], e: usize, v: f64, sl: u32, spend: f64, absorb: bool, quiet: u32, cap: u32) -> (f64, u32) {
    let xin = spend / 1.0125;
    let v1 = v + xin;
    let q = KC / v - KC / v1;
    let (mut cur, mut bud) = (v1, if absorb { xin } else { 0.0 });
    let mut xs = (sl + quiet + 1).min(sl + cap);
    let mut top = cur >= TOP;
    if top { xs = sl + 1; }
    for x in &a[e + 1..] {
        if x.s > xs || (x.s == xs && x.i >= XI) { break; }
        if x.va >= FULL || cur >= FULL { return (-spend / 1e9, x.s); }
        if x.own { continue; }
        if x.ds > 0.0 {
            let mut d = x.ds;
            if bud > 0.0 { let z = bud.min(d); bud -= z; d -= z; }
            cur += d;
            if !top && x.s != xs { xs = xs.max((x.s + quiet + 1).min(sl + cap)); }
        } else if x.dt > 0.0 { cur = KC / (KC / cur + x.dt); }
        if !top && x.va.max(cur) >= TOP { top = true; xs = (sl + 1).max(xs.min(x.s + 1)); }
    }
    if cur >= FULL { return (-spend / 1e9, xs); }
    (((cur - KC / (KC / cur + q)) * 0.9875 - spend) / 1e9, xs)
}
/// every pattern's result into `out` (None: it did not buy) -> did any buy. `a`: the coin's trades, among them the last one before slot s-1; `ntx`: how many txs slot s and slot s+1 had
pub fn fire(a: &[Tx], q: &Ask, p: &Pats, ntx: [u32; 2], out: &mut Vec<Option<Got>>) -> bool {
    out.clear();
    let (lo, e2) = (a.partition_point(|x| x.s < q.s - 1), a.partition_point(|x| x.s <= q.s + q.late));
    if lo == 0 || ntx[0] == 0 { return false; }
    let lim = q.vref * (1.0 - q.drop).sqrt() * (1.0 + 1e-9);
    let b = (q.bag * q.share).floor();
    // his bag and the price without our own trades behind every trade of s-1 .. s+late
    let mut rows = Vec::with_capacity(e2 - lo + 1);
    let (mut v, mut bal) = (a[lo - 1].va, q.bag);
    rows.push((bal, v));
    let mut open = false;
    for x in &a[lo..e2] {
        v = step(x, v);
        if x.g == q.g { bal -= x.dt; }
        rows.push((bal, v));
        open |= x.s >= q.s && v <= lim && bal <= b;
    }
    let p0 = a.partition_point(|x| x.s < q.s) - lo;
    // his sale stood open a slot early: the engine has seen it and sends nothing
    if rows[p0].0 <= b || !open { return false; }
    let mut any = false;
    for z in 0..p.n {
        let mut got = None;
        for (o, f) in p.of(z) {
            if o < 0 || o as u32 > q.late { continue; }
            let (sl, ix) = (q.s + o as u32, (f * ntx[o as usize] as f64) as u32);
            let mut r = p0;
            while lo + r < e2 && (a[lo + r].s < sl || (a[lo + r].s == sl && a[lo + r].i <= ix)) { r += 1; }
            let (bal, v) = rows[r];
            if v > lim || bal > b { continue; }
            let e = lo + r - 1;
            let (x, c) = (hold(a, e, v, sl, q.spend, false, q.quiet, q.cap), hold(a, e, v, sl, q.spend, true, q.quiet, q.cap));
            got = Some(Got { plain: x.0 - q.trip, cautious: c.0 - q.trip, buy: sl, exit: x.1 });
            break;
        }
        any |= got.is_some();
        out.push(got);
    }
    any
}
/// a coin-slot's average over all patterns: (part of them that buys, plain, cautious; a pattern that does not buy counts as 0)
pub fn mean(o: &[Option<Got>], n: usize) -> (f64, f64, f64) {
    let (mut f, mut p, mut c) = (0.0, 0.0, 0.0);
    for g in o.iter().flatten() { f += 1.0; p += g.plain; c += g.cautious; }
    (f / n as f64, p / n as f64, c / n as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOL: f64 = 1e9;
    /// (slot, place, wallet, SOL in / out of the curve) behind a coin that stands at `v`; wallet 7 is the holder, 1 the one before, 99 ours
    pub fn txs(mut v: f64, l: &[(u32, u32, u64, f64)]) -> Vec<Tx> {
        let mut o = vec![Tx { s: 90, i: 1, g: 1, va: v, ds: 1.0, dt: -1.0, ..Default::default() }];
        for &(s, i, g, d) in l { let w = v; v += d * SOL; o.push(Tx { s, i, g, own: g == 99, va: v, ds: v - w, dt: KC / v - KC / w, ..Default::default() }); }
        o
    }
    fn ask(a: &[Tx], late: u32) -> Ask { Ask { s: 102, g: 7, bag: a.iter().find(|x| x.g == 7).unwrap().dt, vref: 50.0 * SOL, share: 0.501, drop: 0.08, spend: 0.49 * SOL, late, quiet: 1, cap: 6, trip: 0.0 } }
    fn pat(o: &[(i8, f64)]) -> Pats { Pats::new(vec![o.len() as u8], o.iter().map(|x| x.0).collect(), o.iter().map(|x| x.1).collect()).unwrap() }
    fn go(v: f64, l: &[(u32, u32, u64, f64)], p: &[(i8, f64)], late: u32) -> Option<Got> { let a = txs(v * SOL, l); let mut o = Vec::new(); fire(&a, &ask(&a, late), &pat(p), [1_000, 1_000], &mut o); o.first().copied().flatten() }
    #[test]
    fn sw1_walk_the_place_and_the_deadline() {
        // he sells all (6 SOL) at place 300 of slot 102
        let s = [(102, 300, 7, -6.0), (103, 200, 9, 2.0)];
        assert_eq!(go(50.0, &s, &[(0, 0.2)], 1), None, "a try before his sale fails");
        let g = go(50.0, &s, &[(0, 0.2), (0, 0.4)], 1).unwrap(); assert_eq!(g.buy, 102, "the second one stands behind it"); assert!(g.plain > 0.0);
        // the buy of 103 is seen: one quiet slot more. Sold in 105 (its last buy 103, 104 quiet)
        assert_eq!(g.exit, 105);
        assert_eq!(go(50.0, &[(102, 300, 7, -6.0)], &[(0, 0.4)], 1).unwrap().exit, 104, "no buy at all: 103 quiet");
        assert_eq!((go(50.0, &s, &[(1, 0.1)], 0), go(50.0, &s, &[(1, 0.1)], 1).map(|g| g.buy)), (None, Some(103)), "a try that lands a slot late counts only with the longer deadline");
        assert_eq!(go(50.0, &s, &[(-1, 0.9)], 1), None, "one that lands a slot early finds nothing");
    }
    #[test]
    fn sw1_walk_what_the_check_asks() {
        // half of his bag is not enough, half and a bit is; the price must have fallen by 8 % as well; a sale already in 101 = nothing is sent
        let part = |x: f64| { let a = txs(50.0 * SOL, &[(102, 300, 7, -6.0)]); let full = a[1].dt; let mut b = txs(50.0 * SOL, &[(102, 300, 7, -6.0)]); b[1].dt = full * x; let mut o = Vec::new(); let q = Ask { bag: full, ..ask(&a, 1) }; fire(&b, &q, &pat(&[(0, 0.4)]), [1_000, 1_000], &mut o); o.first().copied().flatten() };
        assert!(part(0.49).is_none() && part(0.4995).is_some());
        assert_eq!(go(50.0, &[(102, 300, 7, -1.0)], &[(0, 0.4)], 1), None, "all of a small bag: the price has not fallen enough");
        assert_eq!(go(50.0, &[(101, 300, 7, -6.0)], &[(0, 0.4)], 1), None);
        assert_eq!(go(50.0, &[(101, 300, 7, -6.0), (102, 10, 9, -0.1)], &[(0, 0.4)], 1), None, "a sale in 101 = nothing is sent, though a try of 102 would find it all as asked");
        assert_eq!(go(50.0, &[(102, 300, 7, -6.0), (102, 350, 9, 5.0)], &[(0, 0.4)], 1), None, "somebody was faster: the price is back up");
    }
    #[test]
    fn sw1_walk_the_exit() {
        let b = |s: u32| (s, 50, 9, 0.5);
        // a buy in every slot: 6 slots at most
        let l: Vec<_> = std::iter::once((102, 300, 7, -6.0)).chain((103..112).map(b)).collect();
        let g = go(50.0, &l, &[(0, 0.4)], 1).unwrap(); assert_eq!(g.exit, 108); assert!(g.cautious < g.plain, "our SOL takes the place of the first buys");
        // the sale stands at place 120 of its slot: a buy before it counts for the price but does not put it off
        let early = go(50.0, &[(102, 300, 7, -6.0), (104, 119, 9, 5.0)], &[(0, 0.4)], 1).unwrap(); let late = go(50.0, &[(102, 300, 7, -6.0), (104, 120, 9, 5.0)], &[(0, 0.4)], 1).unwrap();
        assert!(early.exit == 104 && late.exit == 104 && early.plain > late.plain + 0.01);
        // the curve's end: over 100 SOL sold a slot later; full before that: all lost
        let g = go(79.0, &[(102, 300, 7, -20.0), (103, 60, 9, 42.0), (104, 60, 9, 1.0), (105, 60, 9, 1.0)], &[(0, 0.4)], 1); assert_eq!(g, None, "the limit counts from 50 SOL here");
        let a = txs(50.0 * SOL, &[(102, 300, 7, -6.0), (103, 60, 9, 57.0), (104, 60, 9, 1.0), (105, 60, 9, 1.0)]); let mut o = Vec::new(); fire(&a, &ask(&a, 1), &pat(&[(0, 0.4)]), [1_000; 2], &mut o); assert_eq!(o[0].unwrap().exit, 104);
        let a = txs(50.0 * SOL, &[(102, 300, 7, -6.0), (103, 60, 9, 71.5), (103, 61, 9, 1.0)]); fire(&a, &ask(&a, 1), &pat(&[(0, 0.4)]), [1_000; 2], &mut o); assert_eq!((o[0].unwrap().plain, o[0].unwrap().exit), (-0.49, 103));
        // a trade of ours on the tape moves nothing
        let with = go(50.0, &[(102, 300, 7, -6.0), (102, 310, 99, 3.0), (103, 200, 9, 2.0)], &[(0, 0.4)], 1).unwrap(); let without = go(50.0, &[(102, 300, 7, -6.0), (103, 200, 9, 2.0)], &[(0, 0.4)], 1).unwrap(); assert!((with.plain - without.plain).abs() < 1e-3 && with.exit == without.exit);
        assert_eq!(mean(&[None, Some(Got { plain: 1.0, cautious: -1.0, buy: 1, exit: 2 })], 4), (0.25, 0.25, -0.25));
    }
}
