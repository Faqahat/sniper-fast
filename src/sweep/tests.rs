use super::book::{Book, Fact, Set};
use super::model::tests::{file, rule};
use super::*;
const SOL: u64 = 1_000_000_000;
fn pk(k: u8) -> Pk { let mut p = [0u8; 32]; p[0] = k; p[31] = 1; p }
/// a stream of one coin after another: (slot, place, coin, wallet, SOL in / out)
pub struct Tape { v: FxHashMap<u8, u64>, pub rows: Vec<Row> }
impl Tape {
    pub fn new() -> Tape { Tape { v: FxHashMap::default(), rows: Vec::new() } }
    pub fn tx(&mut self, s: u32, i: u32, m: u8, w: u8, d: f64) { let v = self.v.entry(m).or_insert(30 * SOL); let pre = *v; *v = (pre as f64 + d * SOL as f64) as u64; self.rows.push(Row { slot: s, idx: i, mint: pk(m), user: pk(w), fee: 5_000, vsol: *v, vtok: (KC / *v as f64) as u64, pre: pre as f64, std: true }); }
}
fn run(c: &mut Core, t: &Tape, a: u32, b: u32) -> Vec<RowS> { let (mut all, mut o) = (Vec::new(), Vec::new()); for s in a..=b { for r in t.rows.iter().filter(|r| r.slot == s) { c.trade(r); } c.close(s, &mut o); all.append(&mut o); } all }
fn m() -> Model { Model::from_bytes(&file(rule(), |_| {}), None).unwrap() }
/// a coin born in 100: 5 SOL of the creator, 6 SOL of holder 7 in 101, small buys behind them
fn young() -> Tape { let mut t = Tape::new(); t.tx(100, 5, 1, 2, 5.0); t.tx(101, 9, 1, 7, 6.0); t.tx(103, 2, 1, 3, 0.5); t }
#[test]
fn sw1_core_the_rows_and_what_is_in_them() {
    let (mut c, t) = (Core::new(Recs::default(), m().sub, &[]), young());
    let v = run(&mut c, &t, 99, 120);
    // the first row is for slot 103 (3 slots old), the last one 10 slots after its last trade; two holders each, the larger bag first
    assert_eq!((v[0].s, v.last().unwrap().s, v.len()), (103, 115, 26));
    let x = |r: &RowS, n: &str| r.x[model::INPUTS.iter().position(|a| *a == n).unwrap()];
    let r = &v[0]; assert_eq!((r.holder, x(r, "rank"), x(r, "creator"), x(r, "v"), x(r, "age"), x(r, "ntr"), x(r, "dtr"), x(r, "n3"), x(r, "nw30"), x(r, "nhold")), (pk(2), 0.0, 1.0, 41.0, 3.0, 2.0, 0.0, 2.0, 2.0, 2.0));
    let r = &v[1]; assert_eq!((r.holder, x(r, "creator"), x(r, "dbuy"), x(r, "dsell"), x(r, "dfirst"), x(r, "fbage"), x(r, "cin"), x(r, "lbs"), x(r, "rlast")), (pk(7), 0.0, 2.0, -1.0, 2.0, 1.0, 6.0, 6.0, -1.0));
    assert!(x(r, "cr1").is_nan() && x(r, "dbig") == -1.0 && (x(r, "worth") - 6.0).abs() < 1e-5);
    assert_eq!((c.n.births, c.coins(), c.wallets()), (1, 1, 3));
}
#[test]
fn sw1_core_a_sale_becomes_his_record() {
    let mut c = Core::new(Recs::default(), m().sub, &[]); c.evs = Some(Vec::new());
    let mut t = young(); t.tx(105, 300, 1, 7, -5.9); t.tx(106, 20, 1, 4, 1.0); for s in 107..160 { t.tx(s, 1, 1, 5, 0.1); }
    run(&mut c, &t, 99, 130); assert_eq!((c.n.sales, c.recs.len()), (1, 0), "not told before slot 105 + 26"); c.count(105, 2_000); let mut z = Vec::new(); c.close(131, &mut z); assert_eq!(c.recs.len(), 1);
    let e = c.evs.as_ref().unwrap()[0]; assert_eq!((e.g, e.s, e.kind, e.gap), (id8(&pk(7)), 105, 0, 4)); assert!(e.q > 0.9 && e.f == 0.5 && e.a <= e.p, "{e:?}");
    // (known 26 slots later, used 30 slots later)
    let mut o = Vec::new(); c.recs.row(e.g, 134, 0, 9, { o.resize(15, 0.0); &mut o }); assert_eq!(o[0], 0.0); c.recs.row(e.g, 135, 0, 9, &mut o); assert_eq!((o[0], o[9]), (1.0, 30.0));
}
/// a coin that is not known from birth, one with a hole, one that leaves the curve: no row; a trade that comes late, twice, out of order
#[test]
fn sw1_core_what_it_does_not_trust() {
    let go = |f: &dyn Fn(&mut Tape)| { let mut t = young(); f(&mut t); let mut c = Core::new(Recs::default(), m().sub, &[]); let v = run(&mut c, &t, 99, 112); (v.iter().map(|r| r.s).max().unwrap_or(0), c.n.clone()) };
    let (a, n) = go(&|_| {}); assert_eq!((a, n.breaks, n.unborn), (114, 0, 0));
    let (a, n) = go(&|t| t.rows[0].pre += 2e6); assert_eq!((a, n.unborn, n.births), (0, 1, 0));
    let (a, n) = go(&|t| { t.tx(106, 1, 1, 4, 1.0); let l = t.rows.len() - 1; t.rows[l].pre += 2e5; }); assert_eq!((a, n.breaks), (107, 1), "rows up to the end of 105 only");
    let (a, n) = go(&|t| { t.tx(106, 1, 1, 4, 1.0); let l = t.rows.len() - 1; t.rows[l].std = false; }); assert_eq!((a, n.off_curve), (107, 1));
    let (a, n) = go(&|t| { let r = t.rows[2]; t.rows.push(r); }); assert_eq!((a, n.twice, n.breaks), (114, 1, 0));
    // ours is never named, its trades count
    let mut c = Core::new(Recs::default(), m().sub, &[pk(7)]); let v = run(&mut c, &young(), 99, 112); assert!(!v.is_empty() && v.iter().all(|r| r.holder == pk(2)));
    // a trade told a slot late: counted from then on, at its own slot
    let mut c = Core::new(Recs::default(), m().sub, &[]); let (t, mut o) = (young(), Vec::new()); c.trade(&t.rows[0]); c.trade(&t.rows[1]); for s in 100..104 { c.close(s, &mut o); } c.trade(&t.rows[2]); c.close(104, &mut o);
    assert_eq!((c.n.late, o[0].x[2], o[0].x[3]), (1, 3.0, 1.0));
}
#[test]
fn sw1_core_forgets_and_sweeps() {
    let (mut c, t) = (Core::new(Recs::default(), m().sub, &[]), young()); let mut o = Vec::new();
    run(&mut c, &t, 99, 130); assert_eq!(c.coins(), 1); c.recs.add(Ev { g: 1, m: 1, s: 90, ..Default::default() });
    c.sweep(112 + IDLE - 20); assert_eq!(c.coins(), 1); c.sweep(104 + IDLE); assert_eq!((c.coins(), c.n.idle), (0, 1));
    c.trade(&t.rows[0]); c.close(131, &mut o); assert_eq!(c.coins(), 1); c.forget(); assert_eq!((c.coins(), c.recs.len(), c.t), (0, 1, 131));
}
fn set() -> Set { Set { h: 0.02, v: 5.0, size: 490_000_000, drop: 0.08, share: 0.501, late: 1, quiet: 1, cap: 6 } }
/// the best holder of each coin over both bars, coins by worth; a slot's paper: the first one that is free, no second choice
#[test]
fn sw1_book_names_and_tells_later() {
    let m = m();
    let row = |mint: u8, s: u32, v: f32, age: f32| { let mut x = [0f32; NF]; x[0] = v; x[1] = age; RowS { c: 0, mint: pk(mint), m: mint as u64, s, g: 7, holder: pk(7), bag: 1e14, vref: 41e9, kind: 0, gap: 1, x } };
    let mut b = Book::default();
    // (the test file's forests: chance 0.5 at an age of 10 or less, worth 7.75 at v <= 2, else -4.25)
    let mut r = vec![row(1, 50, 2.0, 5.0), row(1, 50, 3.0, 5.0), row(2, 50, 1.0, 5.0), row(3, 50, 1.0, 11.0), row(4, 50, 3.0, 5.0)];
    let v = b.name(&m, &mut r, set(), false); assert!(r.is_empty());
    assert_eq!(v.iter().map(|x| (x.r.m, x.nth, x.of)).collect::<Vec<_>>(), [(1, 0, 2), (2, 1, 2)]); assert_eq!((v[0].h, v[0].v, v[0].b_max()), (0.5, 7.75, 0));
    assert_eq!((b.named, b.slots), (2, 1));
    // (a bar under both worths: the better holder of a coin whichever row comes first, the better coin first)
    let mut r = vec![row(5, 50, 3.0, 5.0), row(1, 50, 3.0, 5.0), row(1, 50, 2.0, 5.0), row(2, 50, 2.0, 5.0), row(2, 50, 3.0, 5.0)];
    let v = b.name(&m, &mut r, Set { v: -300.0, ..set() }, false); assert_eq!(v.iter().map(|x| (x.r.m, x.v)).collect::<Vec<_>>(), [(1, 7.75), (2, 7.75), (5, -4.25)]);
}
/// the refused launches keep one position among themselves: coin 2 in 106 stands inside the one coin 1's refused buy of 105 would have held, and is counted only when coin 1 is not
#[test]
fn sw1_book_refused_launches_overlap_once() {
    let m = m(); let mut t = young(); t.tx(100, 6, 2, 2, 5.0); t.tx(101, 10, 2, 7, 6.0); t.tx(105, 300, 1, 7, -5.9); t.tx(106, 300, 2, 7, -5.9); t.tx(107, 200, 1, 4, 3.0); t.tx(108, 200, 2, 4, 3.0); t.tx(118, 1, 1, 4, 0.1); t.tx(120, 1, 2, 4, 0.1);
    let go = |first: bool| {
        let mut c = Core::new(Recs::default(), m.sub.clone(), &[]); let (mut b, mut w, mut all, mut o) = (Book::default(), Vec::new(), Vec::new(), Vec::new());
        for s in 99..145 {
            for r in t.rows.iter().filter(|r| r.slot == s) { c.trade(r); }
            c.seen(s, 999); c.close(s, &mut o);
            // coin 1 is named for 105, coin 2 for 106
            let k = match s { 103 => 1, 104 => 2, _ => 0 };
            b.put(o.iter().filter(|r| k > 0 && r.holder == pk(7) && r.m == id8(&pk(k))).map(|r| super::book::Named { r: Box::new(r.clone()), h: 0.5, v: 9.0, nth: 0, of: 1, set: set(), real: None, late: false }).collect());
            b.done(s, &c, &m, |s, _| Fact { win: s == 105 && !first, launch: Some("mayhem"), ..Fact::default() }, &mut w); all.append(&mut w);
        }
        (all.iter().map(|w| (w.n.r.s, w.why, w.apart)).collect::<Vec<_>>(), all[0].draw.map(|g| g.exit), b.refused.slots)
    };
    let (y, exit, n) = go(true); assert!(exit.is_some_and(|e| e >= 106), "{exit:?}"); assert_eq!((y, n), (vec![(105, Some("launch"), true), (106, Some("launch"), false)], 1));
    let (y, _, n) = go(false); assert_eq!((y, n), (vec![(105, Some("window"), false), (106, Some("launch"), true)], 1));
}
#[test]
fn sw1_book_what_would_have_been_tried() {
    let m = m();
    // holder 7 sells in 105; both coins are named for 105 by hand
    let mut t = young(); t.tx(100, 6, 2, 2, 5.0); t.tx(101, 10, 2, 7, 6.0); t.tx(105, 300, 1, 7, -5.9); t.tx(105, 301, 2, 7, -5.9); t.tx(106, 200, 1, 4, 3.0); t.tx(117, 1, 1, 4, 0.1); t.tx(119, 1, 1, 4, 0.1);
    let go = |fact: &dyn Fn(u32, u64) -> Fact, late: bool, also: &[u32]| {
        let mut c = Core::new(Recs::default(), m.sub.clone(), &[]); let (mut b, mut w, mut all, mut o) = (Book::default(), Vec::new(), Vec::new(), Vec::new());
        for s in 99..140 {
            for r in t.rows.iter().filter(|r| r.slot == s) { c.trade(r); }
            c.seen(s, 999);
            c.close(s, &mut o);
            if s == 103 || also.contains(&s) { let mut v: Vec<_> = o.iter().filter(|r| r.holder == pk(7)).map(|r| super::book::Named { r: Box::new(r.clone()), h: 0.5, v: 9.0, nth: 0, of: 1, set: set(), real: None, late }).collect(); v.sort_by_key(|x| x.r.m); b.put(v); }
            b.done(s, &c, &m, |s, n| fact(s, n.r.m), &mut w); if s < 113 - also.contains(&102) as u32 { assert!(w.is_empty()); } all.append(&mut w);
        }
        (all.iter().map(|w| (w.n.r.s, w.why)).collect::<Vec<_>>(), all, b.sum)
    };
    let none = Fact::default();
    let (y, all, s) = go(&|_, _| none, false, &[]); assert_eq!(y, [(105, None), (105, Some("other coin"))]); assert!(all[0].f > 0.0 && all[0].sold[1] > 0.9 && all[0].sold[0] == 0.0, "{:?}", all[0]); assert_eq!((s.slots, s.fees()), (1, book::FEE));
    // a window of ours on the first: the second takes the slot; SELLER's slot: nobody
    let win = |_: u32, m: u64| Fact { win: m == id8(&pk(1)), ..none }; assert_eq!(go(&win, false, &[]).0, [(105, Some("window")), (105, None)]);
    let sl = |live: bool| move |_: u32, _: u64| Fact { sl1: true, sl1_live: live, ..none };
    assert_eq!(go(&sl(true), false, &[]).0, [(105, Some("seller")), (105, Some("other coin"))]); assert_eq!(go(&sl(false), false, &[]).0[0], (105, None), "SELLER at log: the slot is free");
    assert_eq!((go(&|_, _| Fact { pos: true, ..none }, false, &[]).0[0].1, go(&|_, _| none, true, &[]).0[0].1), (Some("position"), Some("late")));
    // A LAUNCH THE LIVE GATE REFUSES: the slot is used up as live, nothing in the paper, its money apart, and NO POSITION: slot 106 is not kept out by it (it was, when the coin
    // counted as bought); two of them that overlap count once among the refused
    let (y, all, s) = go(&|_, m| Fact { launch: (m == id8(&pk(1))).then_some("mayhem"), ..none }, false, &[]);
    assert_eq!(y, [(105, Some("launch")), (105, Some("other coin"))]); assert!(all[0].apart && !all[1].apart && all[0].f > 0.0 && s == super::book::Sum::default(), "{s:?}");
    let q = go(&|_, _| none, false, &[104]).0; let r = go(&|s, _| Fact { launch: (s == 105).then_some("mayhem"), ..none }, false, &[104]);
    assert_eq!((q[0], q[2]), ((105, None), (106, Some("position")))); assert_eq!((r.0[0], r.0[2]), ((105, Some("launch")), (106, Some("sale seen")))); assert!(r.1[0].draw.is_some());
    let r = go(&|_, _| Fact { launch: Some("mayhem"), ..none }, false, &[102, 104]); assert_eq!(r.0.iter().step_by(2).map(|x| x.1).collect::<Vec<_>>(), [Some("launch"), Some("launch"), Some("sale seen")]); assert_eq!(r.2.slots, 0);
    // every other reason comes first: what is refused anyway is not counted among the refused
    let r = go(&|_, _| Fact { launch: Some("mayhem"), pos: true, ..none }, false, &[]); assert!(r.0[0].1 == Some("position") && !r.1[0].apart);
    // his sale in s-1: named for 106 too
    let y = go(&|s, _| Fact { win: s == 105, ..none }, false, &[104]).0; assert_eq!(y, [(105, Some("window")), (105, Some("window")), (106, Some("sale seen")), (106, Some("other coin"))]);
}
