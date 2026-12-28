use super::*;
const SOL: f64 = 1e9;
/// (slot, place, wallet, SOL in / out) behind a coin at `v`; wallet 7 the holder, 99 ours
fn txs(mut v: f64, l: &[(u32, u32, u32, f64)]) -> Vec<Tx> {
    let mut o = vec![Tx { s: 90, i: 1, g: 1, fee: 0, own: false, va: v, ds: 1.0, dt: -1.0 }];
    for &(s, i, g, d) in l { let w = v; v += d * SOL; o.push(Tx { s, i, g, fee: 0, own: g == 99, va: v, ds: v - w, dt: KC / v - KC / w }); }
    o
}
/// places where every pattern of every kind of leader is `f` (up to as many as its set has)
fn same(f: &[f64]) -> Places { Places { sha256: String::new(), head: serde_json::Value::Null, p: TRIES.iter().flatten().map(|t| { let k = f.len().min(*t as usize); (f[..k].repeat(PATS), (1..=PATS as u32).map(|z| z * k as u32).collect()) }).collect() } }
fn ask(a: &[Tx], share: f64) -> Ask3 { let bag = a.iter().find(|x| x.g == 7).unwrap().dt; Ask3 { s: 102, g: 7, bag, b_max: (bag * share).floor(), v_ref: 50.0 * SOL, drop: 0.08, size: 0.49 * SOL, cost: 0.0023 } }
fn go(l: &[(u32, u32, u32, f64)], f: &[f64]) -> Option<Priced> { let a = txs(50.0 * SOL, l); price(&a, &ask(&a, 0.501), 1, [1_000, 1_000], [true; 3], &same(f)) }

#[test]
fn sl2v_places_file() {
    let p = Places::embedded();
    assert_eq!(p.sha256, "9929011cc608fe5c30aa955ee9728059790fa1d0fdbcd4334b114d61b760b254");
    assert_eq!(p.head["from_sha256"], "4ad7fc07130d747b45508b37d046e203b41bccbafe960abcea282459195c46c0", "the frozen file of the clean day");
    for (k, t) in TRIES.iter().enumerate() { for (l, n) in t.iter().enumerate() { for z in 0..PATS { let v = p.of(k, l, z); assert!(v.len() <= *n as usize && v.windows(2).all(|w| w[0] <= w[1])); } } }
    // the 8 of today are in the larger sets: where a set has no more tries it is the same file; the mean numbers are the study's (out/)
    for z in 0..PATS { assert_eq!(p.of(0, 0, z), p.of(1, 0, z)); assert_eq!(p.of(0, 3, z), p.of(1, 3, z)); for x in p.of(0, 1, z) { assert!(p.of(1, 1, z).contains(x) && p.of(2, 1, z).contains(x)); } }
    let m = |s: usize, l: usize| (0..PATS).map(|z| p.of(s, l, z).len()).sum::<usize>() as f64 / PATS as f64;
    assert!((m(0, 1) - 6.1).abs() < 0.05 && (m(1, 1) - 15.2).abs() < 0.05 && (m(2, 1) - 19.75).abs() < 0.05 && (m(2, 0) - 8.1).abs() < 0.05);
    let b = include_bytes!("sl2_tables/places.bin"); assert!(Places::from_bytes(&b[..b.len() - 1]).is_err()); let mut c = b.to_vec(); c.push(0); assert!(Places::from_bytes(&c).is_err()); assert!(Places::from_bytes(b"SW1M").is_err());
}
#[test]
fn sl2v_the_first_good_try_buys() {
    // he sells all at place 300 of slot 102
    let s = [(102, 300, 7, -6.0), (103, 200, 9, 2.0)];
    let r = go(&s, &[0.1, 0.2]).unwrap(); assert!(r.mean(0).0 == 0.0 && r.f1 == 9.0 && !r.early && r.st.is_empty(), "every try before his sale fails");
    let r = go(&s, &[0.1, 0.4, 0.5]).unwrap(); assert_eq!((r.mean(0).0, r.st.len()), (1.0, 1)); let g = r.at(0, 5).unwrap();
    // bought at 44, the buy of 103 is seen, two quiet slots, lands in 106: x + 2 SOL
    assert_eq!(g.exit, 106); let (v, x) = (44.0 * SOL, 0.49 * SOL / 1.0125); let tok = KC / v - KC / (v + x); let end = v + x + 2.0 * SOL; let want = ((end - KC / (KC / end + tok)) * 0.9875 - 0.49 * SOL) / 1e9 - 0.0023; assert!((g.plain - want).abs() < 1e-12);
    assert!(g.cautious < g.plain && g.plain > 0.0);
    // somebody pushes the price back between two tries: the try behind it finds nothing, the one before it bought
    assert_eq!(go(&[(102, 300, 7, -6.0), (102, 350, 9, 5.0)], &[0.4]).unwrap().mean(0).0, 0.0); assert_eq!(go(&[(102, 300, 7, -6.0), (102, 350, 9, 5.0)], &[0.32, 0.4]).unwrap().mean(0).0, 1.0);
    // half his bag is not enough at 0.501
    let a = txs(50.0 * SOL, &[(102, 300, 7, -6.0)]); let q = Ask3 { b_max: 0.0, bag: a[1].dt * 1.5, ..ask(&a, 0.501) }; assert_eq!(price(&a, &q, 0, [1_000; 2], [true; 3], &same(&[0.9])).unwrap().mean(0).0, 0.0);
    // a buyer in the same bundle (places 301, 302, 304: chained): no try stands between him and the sale; three places behind it there is room
    assert_eq!(go(&[(102, 300, 7, -6.0), (102, 301, 9, 1.0), (102, 302, 9, 1.0), (102, 304, 9, 4.0)], &[0.3005, 0.303]).unwrap().mean(0).0, 0.0); assert_eq!(go(&[(102, 300, 7, -6.0), (102, 303, 9, 6.0)], &[0.3005]).unwrap().mean(0).0, 1.0);
    // our own trades move no price of the paper
    let g2 = go(&[(102, 300, 7, -6.0), (102, 310, 99, 3.0), (103, 200, 9, 2.0)], &[0.4]).unwrap(); assert_eq!(g2.mean(0).0, 1.0);
    // more tries reach further: the ninth stands behind him
    let mut f = vec![0.1; 8]; f.push(0.4); let r = go(&s, &f).unwrap(); assert_eq!((r.mean(0).0, r.mean(1).0, r.mean(2).0), (0.0, 1.0, 1.0));
    let a = txs(50.0 * SOL, &s); assert!(price(&a, &ask(&a, 0.501), 1, [1_000, 0], [true; 3], &same(&[0.4])).is_none(), "nobody knows how many txs the slot had");
}
#[test]
fn sl2v_a_sale_in_the_slot_before() {
    let r = go(&[(101, 600, 7, -6.0)], &[0.0, 0.5]).unwrap(); assert!(r.early && r.f1 == 0.6 && r.mean(0).0 == 1.0, "the first try buys");
    let r = go(&[(101, 600, 7, -1.0), (102, 300, 7, -5.0)], &[0.1, 0.5]).unwrap(); assert!(!r.early && r.f1 == 0.6 && r.mean(0).0 == 1.0);
}
#[test]
fn sl2v_the_way_out() {
    let ex = |l: &[(u32, u32, u32, f64)]| { let mut v = vec![(102, 300, 7, -6.0)]; v.extend(l); go(&v, &[0.4]).unwrap().st[0] };
    assert_eq!(ex(&[]).exit, 105); assert!(ex(&[]).plain < 0.0);
    let every: Vec<_> = (103..140).map(|s| (s, 50, 9, 0.1)).collect(); assert_eq!(ex(&every).exit, 127, "25 at most");
    // 100 SOL on the curve: a slot later; a full curve: all lost
    assert_eq!(ex(&[(103, 50, 9, 57.0), (104, 500, 9, 0.5)]).exit, 104); let g = ex(&[(103, 50, 9, 72.0)]); assert!((g.plain + 0.4923).abs() < 1e-9);
}
/// `fire` / `walk` of SWEEP (checked against the study to the bit) and this one agree where they ask the same: no sale in s-1, tries of slot s only, 2 quiet slots, 25 at most
#[test]
fn sl2v_same_as_sweeps_paper() {
    use crate::sweep::{model::Pats, walk};
    let mut z = 7u64; let mut r = move || { z ^= z << 13; z ^= z >> 7; z ^= z << 17; (z >> 11) as f64 / (1u64 << 53) as f64 };
    let (mut hit, mut n) = (0, 0);
    for _ in 0..400 {
        let mut l: Vec<(u32, u32, u32, f64)> = vec![(102, (r() * 300.0) as u32 * 3, 7, -2.0 - 6.0 * r())];
        for _ in 0..(r() * 30.0) as usize { l.push((101 + (r() * 14.0) as u32, (r() * 333.0) as u32 * 3, if r() < 0.1 { 99 } else { 9 }, if r() < 0.6 { 3.0 * r() } else { -1.5 * r() })); }
        l.sort_by_key(|x| (x.0, x.1)); l.dedup_by_key(|x| (x.0, x.1));
        let a = txs(50.0 * SOL, &l); if !a.iter().any(|x| x.g == 7) { continue; }
        let f: Vec<f64> = { let mut f: Vec<f64> = (0..8).map(|_| r()).collect(); f.sort_by(f64::total_cmp); f };
        let q = ask(&a, 0.501); let b = price(&a, &q, 1, [1_000; 2], [true, false, false], &same(&f)).unwrap();
        let t: Vec<walk::Tx> = a.iter().map(|x| walk::Tx { s: x.s, i: x.i, g: x.g as u64, own: x.own, va: x.va, ds: x.ds, dt: x.dt, ..Default::default() }).collect();
        let k = walk::Ask { s: 102, g: 7, bag: q.bag, vref: q.v_ref, share: 0.501, drop: q.drop, spend: q.size, late: 0, quiet: 2, cap: 25, trip: q.cost }; let p = Pats::new(vec![8], vec![0; 8], f.clone()).unwrap();
        let mut o = Vec::new(); walk::fire(&t, &k, &p, [1_000; 2], &mut o); let w = o.first().copied().flatten(); n += 1;
        match (b.at(0, 0), w) { (None, None) => {} (Some(x), Some(y)) => { hit += 1; assert_eq!((x.plain.to_bits(), x.cautious.to_bits()), (y.plain.to_bits(), y.cautious.to_bits())); } (x, y) => panic!("{x:?} {y:?} {l:?}") }
    }
    assert!(n > 300 && hit > 50, "{n} {hit}");
}
#[test]
fn sl2v_the_draw_and_the_size_of_a_slot() {
    let mut c = [0u32; PATS]; for s in 0..20_000 { c[draw(s, 3)] += 1; } assert!(c.iter().all(|x| (45..130).contains(x)), "{c:?}"); assert_ne!((0..12).map(|z| draw(5, z)).collect::<Vec<_>>(), (0..12).map(|z| draw(6, z)).collect::<Vec<_>>());
    let mut n = Ntx::default(); assert_eq!(n.txs(5), 0); for i in [10, 500, 799] { n.seen(5, i); } assert_eq!((n.top(5), n.txs(5), n.exact(5)), (800, 1_000, false)); n.count(5, 1_100); n.seen(5, 1_500); assert_eq!((n.txs(5), n.exact(5)), (1_100, true)); n.seen(69, 3); assert_eq!((n.txs(5), n.txs(69)), (0, 5)); n.seen(5, 3); assert_eq!(n.txs(5), 0);
}
