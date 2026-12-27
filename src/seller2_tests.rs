use super::*;
fn w(k: u8) -> Pk { [k; 32] }
struct Coin { m: Pk, v: f64 }
impl Coin {
    fn row(&mut self, slot: u32, idx: u32, user: Pk, dv: f64) -> Row {
        let pre = self.v;
        self.v += dv;
        Row { slot, idx, mint: self.m, user, fee: 5_000, vsol: self.v as u64, vtok: (KC / self.v) as u64, pre, std: true }
    }
}
const M: Pk = [0x51; 32];
/// a coin born in slot 100 at 50 SOL, falling 30 % (in SOL 16 %) in slot 120 and bought back by 6 SOL in slot 121; the end of every slot up to `to`; `tr`: tries (slot told in, slot, wallet)
fn play(two: &mut Two, to: u32, tr: &[(u32, u32, u64)]) -> (Core, Vec<Named>, Vec<[f32; NF]>) {
    let mut c = Core::new(None, Wallets::new(1 << 10), &[w(0xEE)], true);
    c.keep_x = Some(Vec::new());
    let mut k = Coin { m: M, v: 30e9 };
    let (mut out, mut x) = (Vec::new(), Vec::new());
    for s in 100..=to {
        if s == 100 { c.create(&M, s, &w(1), false); c.trade(&k.row(s, 1, w(1), 12e9)); c.trade(&k.row(s, 2, w(2), 8e9)); }
        if s == 120 { c.trade(&k.row(s, 10, w(1), -8e9)); }
        if s == 121 { c.trade(&k.row(s, 30, w(3), 6e9)); }
        if s > 100 && s % 4 == 0 && s != 120 { c.trade(&k.row(s, 5, w(4), 1e7)); }
        for t in tr.iter().filter(|t| t.0 == s) { two.try_(t.1, id8(&M), t.2); }
        out.clear();
        c.keep_x.as_mut().unwrap().clear();
        c.close(s, &mut out);
        two.close(s, &c);
        x = c.keep_x.clone().unwrap();
    }
    (c, out, x)
}
fn row(two: &Two, c: &Core, n: &[Named], x: &[[f32; NF]]) -> [f32; NF2] { let mut o = [0f32; NF2]; two.row(c, &n[0], &x[0], &mut o); o }
fn t12(o: &[f32; NF2]) -> [f32; NT] { o[NC..NC + NT].try_into().unwrap() }

#[test]
fn sl2_names() {
    let n = input_names2();
    assert_eq!((n.len(), NF2, n[0], n[NC], n[NC + NT], n[155]), (156, 156, "age", "t0n", "u_rank", "u_try"));
    let mut s = n.clone(); s.sort(); s.dedup(); assert_eq!(s.len(), 156);
}
/// tries are counted by slot and wallet; five slots back; a wallet twice in a slot is one wallet, two tries; ours and other coins' never
#[test]
fn sl2_tries_of_a_coin() {
    let mut t = Two::new(Wts::default(), &[w(0xEE)]);
    let (c, n, x) = play(&mut t, 110, &[(110, 110, 7), (110, 110, 7), (110, 110, 8), (107, 107, 7), (106, 106, 9), (105, 105, 9), (110, 110, id8(&w(0xEE)))]);
    assert_eq!(t12(&row(&t, &c, &n, &x)), [3.0, 2.0, 0.0, 0.0, 0.0, 0.0, 5.0, 4.0, 0.0, 0.0, 0.0, 0.0]);
    // no try at all: the best record is "none" (-1), as in the study
    let mut t = Two::new(Wts::default(), &[]);
    let (c, n, x) = play(&mut t, 110, &[]);
    assert_eq!(t12(&row(&t, &c, &n, &x)), [0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0]);
    t.try_(110, 12345, 7); t.close(111, &c);
    assert_eq!((t.n.no_coin, t.n.rows), (1, 0));
}
/// a try told late is put into its own slot; one more than 12 slots late counts nowhere
#[test]
fn sl2_a_late_try() {
    let mut t = Two::new(Wts::default(), &[]);
    let (c, n, x) = play(&mut t, 113, &[(112, 110, 7), (113, 101, 8), (113, 100, 8)]);
    let o = t12(&row(&t, &c, &n, &x));
    assert_eq!((o[0], o[6], o[7]), (0.0, 1.0, 1.0));
    assert_eq!((t.n.late, t.n.too_late, t.n.rows), (2, 1, 2));
}
/// a try before the fall of slot 120: the wallet's record is written 3 and 13 slots later and carried into his next tries' inputs; nothing of it is known before
#[test]
fn sl2_the_triers_record() {
    let tr = [(120, 120, 7), (116, 116, 8), (131, 131, 7), (134, 134, 7), (134, 134, 8)];
    for (to, tn7, one, ten) in [(122, 0.0, false, false), (123, 1.0, true, false), (132, 1.0, true, false), (133, 1.0, true, true)] {
        let mut t = Two::new(Wts::default(), &[]);
        play(&mut t, to, &tr);
        let a = t.w.get(7);
        assert_eq!((a.tn >= 0.99 * tn7 && a.tn <= tn7, a.tv1 != 0.0, a.tv10 != 0.0), (true, one, ten), "slot {to}: {a:?}");
        assert_eq!(t.w.get(8).tv1, 0.0, "his try stood 4 slots before the fall");
    }
    let mut t = Two::new(Wts::default(), &[]);
    let (c, n, x) = play(&mut t, 134, &tr);
    let a = t.w.get(7);
    assert!(a.tv1 > 0.0 && a.tv10 > 0.0, "6 SOL came in behind the fall: {a:?}");
    let o = t12(&row(&t, &c, &n, &x));
    // (the record as it was when the try of slot 134 was counted: before slot 131's was written)
    assert!((o[2] - 1000.0 * a.tv1 / 201.0).abs() < 1e-3 * o[2] && o[4] == o[2].max(0.0) && o[5] == (o[2] > 0.02) as u8 as f32 && (o[0], o[1]) == (2.0, 2.0), "{o:?} {a:?}");
}
/// no record in the first 13 slots of a stream (the study's rule at a tape's start); the holder's own tries are the last input
#[test]
fn sl2_the_first_slots_and_the_holders_tries() {
    let mut t = Two::new(Wts::default(), &[]);
    play(&mut t, 125, &[(104, 104, 7), (109, 109, 7), (110, 110, 8)]);
    assert_eq!((t.w.get(7).tn, t.w.get(8).tn), (0.0, 1.0));
    let mut ws = Wts::default();
    ws.put(id8(&w(1)), Wt { tn: 55.0, ..Default::default() });
    let mut t = Two::new(ws, &[]);
    let (c, n, x) = play(&mut t, 110, &[]);
    assert_eq!(n[0].holder_pk, w(1));
    assert_eq!(row(&t, &c, &n, &x)[NF2 - 1], 55.0);
}
#[test]
fn sl2_a_record_fades_only_when_written() {
    let mut a = Wt { tn: 100.0, tv1: 1.0, tv10: 2.0, slot: 1_000 };
    assert_eq!(a.r(), (1.0f32 / 300.0 * 1000.0, 2.0f32 / 300.0 * 1000.0));
    a.fade(1_000 + (2.0 * 86400.0 / 0.2165) as u32);
    assert!((a.tn - 50.0).abs() < 1e-3 && (a.tv1 - 0.5).abs() < 1e-5 && (a.tv10 - 1.0).abs() < 1e-5);
}
/// a hole: open slots are gone, records stay
#[test]
fn sl2_forget() {
    let mut t = Two::new(Wts::default(), &[]);
    let (c, n, x) = play(&mut t, 125, &[(120, 120, 7), (125, 125, 8)]);
    let a = t.w.get(7); assert!(a.tn > 0.9);
    t.forget();
    t.close(126, &c);
    let o = t12(&row(&t, &c, &n, &x)); assert_eq!((o[0], o[6]), (0.0, 0.0));
    assert_eq!(t.w.get(7), a);
}
/// one or two coins: each; three: nowhere; named twice is once; a Mayhem coin counts in the number (the core then knows nothing of it)
#[test]
fn sl2_coins_of_a_try() {
    let b = |k: u64| (10..20).contains(&k);
    assert_eq!(coins_of(&[1, 2, 3], b), Some(([0, 0], 0)));
    assert_eq!(coins_of(&[1, 11, 2, 11], b), Some(([11, 0], 1)));
    assert_eq!(coins_of(&[1, 11, 12, 11, 12], b), Some(([11, 12], 2)));
    assert_eq!(coins_of(&[13, 11, 12], b), None);
}
