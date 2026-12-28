use super::*;
use crate::seller_both::Real;
const SMALL: &str = include_str!("sl2_tables/small.json");
const SIMPLE: &str = include_str!("sl2_tables/simple.json");
const H: Pk = [0x11; 32];
fn w(k: u8) -> Pk { [k; 32] }
fn table(s: &str) -> Table { Table::from_bytes(s.as_bytes(), None).unwrap() }
struct Coin { m: Pk, v: f64 }
impl Coin {
    fn row(&mut self, slot: u32, idx: u32, user: Pk, dv: f64) -> Row { let pre = self.v; self.v += dv; Row { slot, idx, mint: self.m, user, fee: 5_000, vsol: self.v as u64, vtok: (KC / self.v) as u64, pre, std: true } }
    fn sale(&mut self, slot: u32, idx: u32, user: Pk, tok: f64) -> Row { let d = KC / (KC / self.v + tok) - self.v; self.row(slot, idx, user, d.round()) }
}
struct Rig { c: Core, t: Two, d: Desk, named: Vec<Named>, out: Vec<Would2>, all: Vec<Would2>, offers: Vec<(u32, Vec<Pick2>)> }
/// `n` coins born in slot 100, H holds 8 SOL of each from slot 103 on and sells all of coin k in slot `sale[k]` (a 5 SOL buy behind it). In slot s the scores are
/// `score(s, coin)` for H (NaN: none); every slot up to `to`
fn play(sale: &[u32], to: u32, tb: &Table, k: &Rules, real: Option<&dyn Fn(u32, f64) -> Option<(Pk, u64)>>, own: &dyn Fn(u32, u8) -> bool, score: &dyn Fn(u32, u8) -> f64) -> Rig { play_r(sale, to, tb, k, real, own, score, &|_| None) }
/// `refused`: the live gate's word on an offer's launch
#[allow(clippy::too_many_arguments)]
fn play_r(sale: &[u32], to: u32, tb: &Table, k: &Rules, real: Option<&dyn Fn(u32, f64) -> Option<(Pk, u64)>>, own: &dyn Fn(u32, u8) -> bool, score: &dyn Fn(u32, u8) -> f64, refused: &dyn Fn(&Pick2) -> Option<&'static str>) -> Rig {
    let tb = &tb.with(k);
    let mut c = Core::new(None, Wallets::new(1 << 10), &[], true); c.keep_x = Some(Vec::new());
    let mut r = Rig { c, t: Two::new(Wts::default(), &[]), d: Desk::default(), named: vec![], out: vec![], all: vec![], offers: vec![] };
    let mut coins: Vec<Coin> = (0..sale.len()).map(|i| Coin { m: w(0x71 + i as u8), v: 30e9 }).collect();
    let mut bags = vec![0.0; sale.len()];
    let mut bal = Real::default();
    for s in 100..=to {
        for (i, k) in coins.iter_mut().enumerate() {
            let b = i as u32 * 200;
            if s == 100 { r.c.create(&k.m, s, &w(0xC0), false); let x = k.row(s, b + 1, w(0xC0), 1e9); r.c.trade(&x); }
            if s == 101 { for (z, v) in [(1, 4e9), (9, 3e9)] { let x = k.row(s, b + z, w(0xC1 + z as u8), v); r.c.trade(&x); } }
            if s == 103 { let t = KC / k.v; let x = k.row(s, b + 4, H, 8e9); r.c.trade(&x); bags[i] = t - KC / k.v; if let Some(f) = real { bal.note(s, &k.m, &H, f(i as u32, bags[i])); } }
            if s == sale[i] { let x = k.sale(s, b + 5, H, bags[i]); r.c.trade(&x); let x = k.row(s, b + 90, w(0xC5), 5e9); r.c.trade(&x); }
        }
        r.named.clear(); r.c.keep_x.as_mut().unwrap().clear();
        r.c.close(s, &mut r.named); r.t.close(s, &r.c); bal.upto(s);
        let ix = |m: &Pk| m[0] - 0x71;
        r.d.sc = r.named.iter().enumerate().filter(|(_, n)| n.holder_pk == H && !score(s, ix(&n.mint)).is_nan()).map(|(i, n)| { let z = score(s, ix(&n.mint)); Sc2 { at: i as u32, p: 0.2, money: 0.05, score: z, buy: tb.band(z).filter(|_| k.bar.is_none_or(|b| z > b)).map(|b| (b.limit, b.size, b.share)), big: false } }).collect();
        let o: Vec<OwnPick> = r.named.iter().filter(|n| n.holder_pk == H && own(s, ix(&n.mint))).map(|n| OwnPick { mint: n.mint, holder: n.holder, holder_pk: n.holder_pk, bag: n.bag, v: n.v, age: n.age, xd: n.xd, broken: n.broken }).collect();
        let v = r.d.offers(&r.t, &r.c, &r.named, &o, tb, k, 2, false, s + 2, real.map(|_| &bal));
        if !v.is_empty() { r.offers.push((s + 2, v.clone())); }
        r.d.put(v, k.place);
        r.d.done(s, &r.c, |l| tb.try_fee[l as usize], tb.cost, refused, &mut r.out);
        r.all.append(&mut r.out);
    }
    r
}
const NO: &dyn Fn(u32, u8) -> bool = &|_, _| false;

/// a pick over the bar is tried in its slot and pays its tries whether it fills or not; the holder's sale fills it and the position blocks what comes until it is sold
#[test]
fn sl2_paper_of_one_coin() {
    let t = table(SMALL);
    let r = play(&[112], 160, &t, &Rules::default(), None, NO, &|s, _| if s >= 104 { 0.030 } else { f64::NAN });
    assert_eq!(r.offers[0].0, 106);
    let o = &r.offers[0].1[0];
    assert_eq!((o.own, o.limit, o.size, o.share, o.score, o.sc, o.lead, o.no), (false, 0.05, 0.49, 0.99, 0.030, 0.030, 2, None));
    assert_eq!((o.x.as_ref().unwrap()[0], o.hash), (6.0, row_hash(o.x.as_ref().unwrap())), "the row stands beside the pick (the age counts to the landing slot)");
    let f: Vec<_> = r.all.iter().filter(|w| w.paper.at.is_some()).collect();
    assert_eq!(f.len(), 1); assert_eq!((f[0].pick.slot, f[0].paper.trig.unwrap().0), (112, 5)); assert!(f[0].fill(0).unwrap().pnl > 0.0 && f[0].ways == 1);
    // (good for s + 1 too: the tries of slot 111 had it, at the same place)
    let g: Vec<_> = r.all.iter().filter(|w| w.next.is_some()).collect(); assert_eq!((g.len(), g[0].pick.slot, g[0].fill(1), r.d.way[1].money.all.fills), (1, 111, f[0].fill(0), 1));
    // (a slot is settled when its 27 slots are over, not before: a coin still held has no price yet)
    let q = |to: u32| play(&[112], to, &t, &Rules::default(), None, NO, &|s, _| if s >= 104 { 0.030 } else { f64::NAN }).all.iter().filter(|w| w.pick.slot == 112).count();
    assert_eq!((q(112 + 26), q(112 + 27)), (0, 1));
    let (e, m) = (f[0].paper.at.unwrap().exit, &r.d.way[0].money);
    assert!(r.all.iter().all(|w| w.pick.slot <= 112 || w.pick.slot > e + 12), "nothing while it is held, and not the same coin for 12 slots");
    assert!((m.all.fees - m.all.slots as f64 * 3.9673e-05).abs() < 1e-12 && m.all.slots == r.all.len() as u64 && m.all.fills == 1 && m.own == Sum::default());
// (he is no holder any more after his sale: no offer of his coin from slot 114 on; the rule for a coin that was just sold: the book)
    assert_eq!((&r.d.way[0].no, e, r.offers.last().unwrap().0), (&[("position_open", 1)].into_iter().collect(), 115, 113));
    let b = &r.d.way[0].book; assert_eq!([113, 115, 116, 127, 128].map(|s| b.why(s, &w(0x71))), [Some(No::Busy), Some(No::Busy), Some(No::Same), Some(No::Same), None]);
    assert_eq!(r.d.waiting(), 0);
}
/// two coins: the better score first; another coin only when the last one's tries cannot land any more
#[test]
fn sl2_paper_of_two_coins() {
    let t = table(SMALL);
    let r = play(&[150, 150], 145, &t, &Rules::default(), None, NO, &|s, c| match (s, c) { (108, 0) => 0.030, (108, 1) => 0.040, (109, 0) | (110, 0) | (111, 0) => 0.025, _ => f64::NAN });
    assert_eq!(r.offers[0].1.iter().map(|p| (p.mint[0], p.score)).collect::<Vec<_>>(), vec![(0x72, 0.040), (0x71, 0.030)]);
    assert_eq!(r.all.iter().map(|w| (w.pick.slot, w.pick.mint[0], w.of, w.nth)).collect::<Vec<_>>(), vec![(110, 0x72, 2, 0), (113, 0x71, 1, 0)]);
    assert_eq!((r.d.way[0].no["tries_on_another_coin"], r.d.cnt.slots_offer, r.d.cnt.slots_more), (2, 4, 1));
}
/// A LAUNCH THE LIVE GATE REFUSES: the slot goes to its next offer, as live; the coin is never tried, holds no position and keeps no other coin out; what it would have
/// paid stands apart
#[test]
fn sl2_a_refused_launch() {
    let t = table(SMALL);
    let bad = |c: u8| move |p: &Pick2| (p.mint[0] == c).then_some("mayhem");
    // both coins offered for slot 110, the refused one first: the other one is tried; nothing of the refused one keeps the coin's next slot
    let sc = |s: u32, c: u8| match (s, c) { (108, 0) => 0.030, (108, 1) => 0.040, _ => f64::NAN };
    let r = play_r(&[150, 150], 145, &t, &Rules::default(), None, NO, &sc, &bad(0x72));
    assert_eq!(r.all.iter().map(|w| (w.pick.mint[0], w.nth, w.ways, w.launch)).collect::<Vec<_>>(), vec![(0x72, 0, 3, Some("mayhem")), (0x71, 1, 3, None)]);
    let m = &r.d.way[0].money; assert_eq!((m.all.slots, m.refused.slots, r.d.way[0].no["launch_refused"], r.d.went[0].no), (1, 1, 1, [None, None]));
    // it "fills" in slot 112 and would be held to 115: the other coin's slots go on being tried; without the refusal they stood still
    let sc = |s: u32, c: u8| match (s, c) { (110, 0) => 0.040, (111..=113, 1) => 0.030, _ => f64::NAN };
    let n = |r: &Rig| r.all.iter().filter(|w| w.launch.is_none() && w.pick.mint[0] == 0x72).map(|w| w.pick.slot).collect::<Vec<_>>();
    let a = play(&[112, 200], 170, &t, &Rules::default(), None, NO, &sc); assert_eq!((a.d.way[0].money.all.fills, n(&a)), (1, vec![])); assert!(a.d.way[0].no["position_open"] > 0);
    let r = play_r(&[112, 200], 170, &t, &Rules::default(), None, NO, &sc, &bad(0x71)); assert_eq!(n(&r), [113, 114, 115]);
    let (x, y) = (&a.d.way[0].money, &r.d.way[0].money);
    assert_eq!((y.all.fills, y.all.plain, y.refused.fills, y.refused.plain), (0, 0.0, 1, x.all.plain)); assert!(r.d.way[0].book.pos.is_none() && x.refused == Sum::default());
    // a slot with nothing else says so
    assert_eq!(r.d.went.iter().find(|w| w.slot == 112).unwrap().no, [Some(No::Launch); 2]);
    // overlapping refused ones count once
    let r = play_r(&[112], 170, &t, &Rules::default(), None, NO, &|s, _| if s >= 104 { 0.030 } else { f64::NAN }, &bad(0x71)); let m = &r.d.way[0].money; assert_eq!((m.refused.fills, m.all.slots), (1, 0)); assert!(r.d.way[0].no["launch_refused"] > m.refused.slots);
    // SELLER's own pick that is refused is not SELLER's own money either
    let r = play_r(&[112], 140, &t, &Rules::default(), None, &|s, _| s == 110, &|_, _| f64::NAN, &bad(0x71)); let m = &r.d.way[0].money; assert_eq!((m.own.slots, m.all.slots, m.refused.slots), (0, 0, 1));
}
/// SELLER's own pick stands first with its own settings, whatever its score; off in the ranking it does not
#[test]
fn sl2_own_picks_first() {
    let t = table(SMALL);
    let go = |k: &Rules| play(&[112, 150], 140, &t, k, None, &|s, c| s == 110 && c == 0, &|s, c| match (s, c) { (110, 0) => -0.2, (110, 1) => 0.045, _ => f64::NAN });
    let r = go(&Rules::default());
    let v = &r.offers[0].1;
    assert_eq!(v.iter().map(|p| (p.mint[0], p.own, p.limit, p.share, p.score, p.sc)).collect::<Vec<_>>(), vec![(0x71, true, 0.08, 0.501, 0.015, -0.2), (0x72, false, 0.05, 0.99, 0.045, 0.045)]);
    assert_eq!((r.d.way[0].money.own.slots, r.d.way[0].money.own.fills, r.d.way[0].money.all.fills, r.d.cnt.own), (1, 1, 1, 1));
    let r = go(&Rules { own: false, ..Rules::default() });
    assert_eq!((r.offers[0].1.len(), r.offers[0].1[0].mint[0], r.d.cnt.own), (1, 0x72, 0));
    // an own pick this arm has no row of still stands there: no score, no row
    let r = play(&[112], 140, &t, &Rules::default(), None, &|s, _| s == 110, &|_, _| f64::NAN);
    let p = &r.offers[0].1[0]; assert!(p.own && p.sc.is_nan() && p.x.is_none() && p.hash == 0 && p.score == 0.015 && p.bag > 0.0 && r.d.way[0].money.own.fills == 1);
}
/// the control file's numbers: a higher bar cuts, a lower one opens the lowest band, one limit / share / size for all, and the upper bound of the size wins over all
#[test]
fn sl2_the_control_files_numbers() {
    let s = |x: f64| move |s: u32, _: u8| if s == 110 { x } else { f64::NAN };
    let one = |tb: &str, k: Rules, x: f64| { let r = play(&[150], 112, &table(tb), &k, None, NO, &s(x)); r.offers.first().map(|o| { let p = &o.1[0]; (p.limit, p.share, p.size) }) };
    let d = Rules::default();
    assert_eq!((one(SMALL, d, 0.020), one(SMALL, d, 0.021)), (None, Some((0.05, 0.99, 0.49))));
    assert_eq!((one(SMALL, Rules { bar: Some(0.030), ..d }, 0.030), one(SMALL, Rules { bar: Some(0.030), ..d }, 0.031)), (None, Some((0.05, 0.99, 0.49))));
    assert_eq!((one(SMALL, Rules { bar: Some(0.010), ..d }, 0.010), one(SMALL, Rules { bar: Some(0.010), ..d }, 0.011)), (None, Some((0.05, 0.99, 0.49))));
    assert_eq!(one(SMALL, Rules { limit: Some(0.07), share: Some(0.5), size: Some(0.1), ..d }, 0.021), Some((0.07, 0.5, 0.1)));
    assert_eq!(one(SMALL, Rules { size: Some(0.9), size_max: 0.3, ..d }, 0.021), Some((0.05, 0.99, 0.3)));
    assert_eq!((one(SIMPLE, d, 0.06), one(SIMPLE, Rules { size_max: 2.0, ..d }, 0.06)), (Some((0.05, 0.99, 0.49)), Some((0.05, 0.99, 1.0))));
    // the bar never cuts SELLER's own; its limit and share stay its own, a size for all is its size too
    let r = play(&[150], 112, &table(SMALL), &Rules { bar: Some(0.5), limit: Some(0.03), share: Some(0.9), size: Some(0.2), ..d }, None, &|s, _| s == 110, &s(0.1));
    let p = &r.offers[0].1[0]; assert_eq!((p.own, p.limit, p.share, p.size), (true, 0.08, 0.501, 0.2));
}
/// what keeps an offer from being tried, counted by its name: no real balance, the landing slot had begun, near the curve's end
#[test]
fn sl2_not_tried() {
    let t = table(SMALL);
    let s = |s: u32, _: u8| if s >= 104 { 0.030 } else { f64::NAN };
    let r = play(&[112], 150, &t, &Rules::default(), Some(&|_, _| None), NO, &s);
    assert!(r.all.is_empty() && r.offers.iter().all(|o| o.1[0].no == Some("no_balance")) && r.d.cnt.no["no_balance"] == r.offers.len() as u64);
    // his real balance is what the check reads: half of what the inputs say, sold whole -> it fills, B from the real one
    let r = play(&[112], 150, &t, &Rules::default(), Some(&|_, b| Some((w(0xAA), (b * 1.01) as u64))), NO, &s);
    let p = &r.offers[0].1[0]; let q = p.real.unwrap(); assert_eq!((q.0, p.b_max(), p.no), (w(0xAA), (q.1 as f64 * 0.99).floor(), None)); assert!(r.d.cnt.bal_diff > 0 && r.d.way[0].money.all.fills == 1);
    let mut d = Desk::default(); d.sc = r.d.sc.clone();
    let mut rr = play(&[150], 110, &t, &Rules::default(), None, NO, &s);
    let v = rr.d.offers(&rr.t, &rr.c, &rr.named, &[], &t, &Rules::default(), 3, true, 112, None); assert_eq!(v[0].no, Some("late"));
    for n in rr.named.iter_mut() { n.v = START_MAX; }
    let v = rr.d.offers(&rr.t, &rr.c, &rr.named, &[], &t, &Rules::default(), 3, false, 112, None); assert_eq!(v[0].no, Some("near_end"));
}
/// a hole in the stream: what waits is lost and said so, no position is remembered
#[test]
fn sl2_a_hole_in_the_paper() {
    let mut r = play(&[150], 120, &table(SMALL), &Rules::default(), None, NO, &|s, _| if s >= 110 { 0.03 } else { f64::NAN });
    let n = r.d.waiting(); assert!(n > 5); r.d.way[1].book.pos = Some((w(1), u32::MAX));
    r.d.forget(); assert_eq!((r.d.waiting(), r.d.way[0].money.lost, r.d.way[1].money.lost, r.d.way[1].book.pos), (0, n as u64, n as u64, None));
}
/// THE TWO WAYS, each with its own position: a sale one slot behind the last picked one fills only the tries that are good for s + 1 too; while that way holds, the other
/// one goes on trying
#[test]
fn sl2_two_ways_of_the_paper() {
    let t = table(SMALL);
    // picked for slots 106 to 111, he sells in 112
    let r = play(&[112, 200], 170, &t, &Rules::default(), None, NO, &|s, c| match (s, c) { (104..=109, 0) => 0.030, (113, 1) => 0.030, _ => f64::NAN });
    let (a, b) = (&r.d.way[0], &r.d.way[1]);
    assert_eq!((a.money.all.slots, a.money.all.fills, b.money.all.fills), (7, 0, 1), "{:?} {:?}", a.money, b.money);
    let w: Vec<_> = r.all.iter().filter(|w| w.next.is_some()).collect();
    assert_eq!(w.len(), 1); assert_eq!((w[0].pick.slot, w[0].ways, w[0].next.unwrap().0, w[0].next.unwrap().1), (111, 3, false, 5));
    let f = w[0].fill(1).unwrap(); assert!(w[0].fill(0).is_none() && f.pnl > 0.0 && f.exit > 112 && (b.money.all.plain - f.pnl).abs() < 1e-12);
    // (the second coin's slot 115: tried by the way that holds nothing, not by the other)
    let q: Vec<_> = r.all.iter().filter(|w| w.pick.slot == 115).map(|w| (w.ways, w.pick.mint[0])).collect();
    assert!(f.exit >= 115 && q == vec![(1, 0x72)], "{q:?} {}", f.exit); assert_eq!(b.no["position_open"], 1);
    let g = |s: u32| r.d.went.iter().find(|w| w.slot == s).unwrap().no; assert_eq!((g(115), g(111)), ([None, Some(No::Busy)], [None, None]));
}
/// EVERY HOLDER SCORED with the outputs the table names, and no others: the scores of `Table::answer` on the model's own answers, one row at a time
#[test]
fn sl2_scores_of_a_slot() {
    use super::super::model::{pack, Model2};
    let names = super::super::input_names2();
    // twelve outputs, each a tree over the coin's age with its own leaves
    let outs: Vec<String> = [5, 8, 10, 15].iter().map(|l| format!("chance_limit{l}")).chain([5, 8, 10, 15].iter().flat_map(|l| ["0.49", "1"].map(|s| format!("cautious_limit{l}_size{s}")))).collect();
    let e: Vec<u8> = names.iter().flat_map(|_| [7.5f32, 1e9]).flat_map(|x| x.to_le_bytes()).collect();
    let mut m = (outs.len() as i32).to_le_bytes().to_vec();
    for i in 0..outs.len() {
        let ch = i < 4;
        for x in [ch as i32, 2, 3] { m.extend(x.to_le_bytes()); }
        m.extend((if ch { -2.0f32 } else { 0.0 }).to_le_bytes());
        for a in [[0i16, -1, -1], [1, 0, 0], [2, 0, 0]] { for _ in 0..2 { for x in a { m.extend(x.to_le_bytes()); } } }
        m.extend([0u8; 6]);
        for q in 0..2 { for x in [0f32, if ch { -4.0 } else { 0.001 } * (i + q) as f32, if ch { 0.1 } else { 0.004 } * (12 - i + q) as f32] { m.extend(x.to_le_bytes()); } }
    }
    let m = Model2::from_bytes(&pack(&e, &m, &names.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &outs, serde_json::json!({})).unwrap(), None, &names).unwrap();
    for tb in [include_str!("sl2_tables/v3.json"), include_str!("sl2_tables/v1.json")] {
        let k = Rules { size_max: 2.0, ..Rules::default() };
        let tb = table(tb).with(&k);
        let at: Vec<usize> = tb.outs.iter().map(|n| m.out(n).unwrap()).collect();
        let mut r = play(&[150, 150, 150], 112, &tb, &k, None, NO, &|_, _| f64::NAN);
        let own: Vec<OwnPick> = r.named.iter().take(1).map(|n| OwnPick { mint: n.mint, holder: n.holder, holder_pk: n.holder_pk, bag: n.bag, v: n.v, age: n.age, xd: n.xd, broken: n.broken }).collect();
        // (dip113: the same holders under another rule, a list of its own; of this slot only, however often it is asked)
        let other = tb.with(&Rules { bar: Some(0.0), cut: Some(0.013), ..k }); r.d.alt_t = Some(other.clone()); r.d.score_all(&r.t, &r.c, &r.named, &m, &at, &tb, 1, &own);
        r.d.score_all(&r.t, &r.c, &r.named, &m, &at, &tb, 1, &own); assert_eq!(r.d.alt.len(), r.named.len());
        assert!(r.named.len() >= 9 && r.d.sc.len() == r.named.len());
        for (i, s) in r.d.sc.iter().enumerate() {
            let (mut x, mut b) = ([0f32; NF2], [0u8; NF2]); r.t.row(&r.c, &r.named[i], &r.c.keep_x.as_ref().unwrap()[i], &mut x); m.bins(&x, &mut b);
            let mut v = [f32::NAN; OUTS]; for (o, a) in at.iter().enumerate() { v[o] = m.outs[*a].eval(&b); }
            let a = tb.answer(&v, 1); assert_eq!((s.p, s.money, s.score, s.buy), (a.p, a.money, a.score, a.at)); assert!(a.at.is_some());
            let (s, a) = (&r.d.alt[i], other.answer(&v, 1)); assert_eq!((s.at, s.p, s.money, s.score, s.buy), (i as u32, a.p, a.money, a.score, a.at));
            if i == 0 { assert_eq!(s.big, tb.big(&v)); }
        }
        let v = r.d.offers(&r.t, &r.c, &r.named, &own, &tb, &k, 1, false, 114, None);
        assert!(v.len() == 3 && v[0].own && v[0].limit == 0.08 && v[1].limit == r.d.sc.iter().filter(|s| r.named[s.at as usize].mint == v[1].mint).max_by(|a, b| a.score.total_cmp(&b.score)).unwrap().buy.unwrap().0);
    }
}
/// "sl2_cut" on V3, a table that CHOOSES: the choice is made with the bar alone, the cut only says yes or no to it; the same number as the bar chooses another limit
#[test]
fn sl2_the_cut_is_not_the_bar() {
    let t = table(include_str!("sl2_tables/v3.json")); let d = Rules::default();
    let crate::seller::two::pick::Rule::Best { c, .. } = &t.rule else { panic!() }; let mut v = [f32::NAN; OUTS]; let n = c.len();
    // 5 %: often, a little; 15 %: seldom, more; the others: nothing
    for (i, q) in c.iter().enumerate() { let (p, m) = if i == 0 { (0.50, 0.0163) } else if i == n - 1 { (0.20, 0.0300) } else { (0.01, 0.0) }; v[q.p] = p; v[q.money] = m; }
    let (lo, hi) = (c[0].limit, c[n - 1].limit); let at = |k: Rules| t.with(&k).answer(&v, 1).at.map(|a| a.0);
    let s = t.with(&Rules { bar: Some(0.0), ..d }).answer(&v, 1).score; assert!(s > 0.013 && s < 0.014, "{s}");
    assert_eq!((at(Rules { bar: Some(0.0), ..d }), at(Rules { bar: Some(0.0), cut: Some(0.013), ..d }), at(Rules { bar: Some(0.013), ..d })), (Some(lo), Some(lo), Some(hi)));
    assert_eq!((at(Rules { bar: Some(0.0), cut: Some(s), ..d }), at(Rules { bar: Some(0.0), cut: Some(s - 1e-9), ..d })), (None, Some(lo)), "over it, not at it");
}
/// dip113, the versions' books (seller2_vers.rs): one position each. Coin 1 is offered in every slot; while coin 0, bought in 112, is held, no version tries it
#[test]
fn sl2v_one_position_in_every_book() {
    use super::super::vers::{Ntx, Vers, DRAWS};
    let r = play(&[112, 200], 139, &table(SMALL), &Rules::default(), None, NO, &|s, c| match (s, c) { (104..=110, 0) => 0.040, (111..=123, 1) => 0.030, _ => f64::NAN });
    let run = |skip: u32| { let (mut z, mut n, mut o) = (Vers::default(), Ntx::default(), Vec::new()); for s in 100..=139 { n.count(s, 1_000); } let mut k = 0; for (s, l) in r.offers.iter().filter(|o| o.0 > skip) { z.put(*s, 2, [l.clone(), vec![], vec![]]); k += 1; } z.done(170, &r.c, &mut n, 0.0023, |_| None, |_| None, &mut o); (z.side[0].sum, k * DRAWS as u64, o.len()) };
    // coin 1 alone: tried in every slot, 12 times; he does not sell
    let (m, all, rows) = run(112); assert_eq!((m.slots, m.fills, all, rows, m.lost), (13 * 12, 0, 13 * 12, 13, 0));
    // with coin 0 before it: every draw that bought it lets its coin-slots pass until it is sold, three at least
    let (m, all, rows) = run(0); assert!(rows == 20 && all == 20 * 12 && m.fills > 0 && m.fills <= 12, "{m:?}"); assert!(m.slots + 3 * m.fills <= all && m.slots >= all - 14 * m.fills, "{m:?} {all}");
}
