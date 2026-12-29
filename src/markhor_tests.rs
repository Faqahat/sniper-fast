// dip115: MARKHOR 2's core by hand-made numbers (the study's own numbers: tools/mk2_par.py over src/bin/mk2_replay.rs)
use super::*;
include!("markhor_test_file.rs");
fn model(p: f32, v: [f32; 2]) -> Model { Model::from_bytes(&mk2_file(&input_names2(), "T", 7, 0.5, p, v, (0, 200)), None).unwrap() }
fn near(a: f64, b: f64) -> bool { (a - b).abs() < 1e-6 }
fn tx(s: u32, i: u32, g: u32, va: f64, ds: f64) -> Tx { let v = va - ds; Tx { s, i, g, fee: 5_000, own: false, va, ds, dt: if ds < 0.0 { KC / va - KC / v } else { KC / va - KC / v } } }

#[test]
fn mk2_the_file_and_what_is_refused() {
    let n = input_names2(); let b = mk2_file(&n, "T", 7, 0.5, 0.01, [0.05, 0.04], (0, 200)); let m = Model::from_bytes(&b, None).unwrap(); assert_eq!((m.name.as_str(), m.slot, m.trees()), ("T", 7, 12)); assert!(Model::from_bytes(&b, Some(&m.sha256)).is_ok() && m.bytes() > 0);
    let no = |b: &[u8], sha: Option<&str>, w: &str| { let e = Model::from_bytes(b, sha).unwrap_err(); assert!(e.contains(w), "{e} / {w}"); };
    no(&b, Some(&"0".repeat(64)), "wanted"); no(&b[..b.len() - 8], None, "step 2"); no(&b[..b.len() - 3000], None, "too early"); let mut c = b.clone(); c.extend([0; 8]); no(&c, None, "step 2"); c = b.clone(); c[0] = b'X'; no(&c, None, "not a MK2M");
    let mut z = n.clone(); z.swap(3, 4); no(&mk2_file(&z, "T", 7, 0.5, 0.01, [0.05, 0.04], (0, 200)), None, "inputs"); no(&mk2_file(&n[..155], "T", 7, 0.5, 0.01, [0.05, 0.04], (0, 200)), None, "155 inputs"); no(&mk2_file(&n, "T", 0, 0.5, 0.01, [0.05, 0.04], (0, 200)), None, "last slot");
    no(&mk2_file(&n, "T", 7, 0.5, 0.01, [f32::NAN, 0.04], (0, 200)), None, "base"); no(&mk2_file(&n, "T", 7, 0.5, 0.01, [0.05, 0.04], (157, 200)), None, "bad split");
    // the body's first edges fall; a value of step 2 is no number
    let at = b.len() - (156 * 253 * 4 + 22 + 10 * (3 * 9) + 5 * (2 * 4 + 2 * 8) * 4 + 18 * 12 * 8); let mut c = b.clone(); c[at..at + 4].copy_from_slice(&9f32.to_le_bytes()); no(&c, None, "input 0: its edges do not rise"); let k = b.len() - 8; let mut c = b.clone(); c[k..].copy_from_slice(&f64::NAN.to_le_bytes()); no(&c, None, "step 2");
}
/// the bins: how many edges lie below a value; no number = 255
#[test]
fn mk2_bins() { let m = model(0.01, [0.05, 0.04]); let mut x = [0f32; NF2]; x[0] = 0.5; x[1] = 3.0; x[2] = f32::NAN; x[3] = f32::INFINITY; x[4] = 9e9; x[5] = -1.0; assert_eq!(&m.bins(&x)[..6], &[1, 3, 255, 255, 253, 0]); }
/// step 1: the plain mean of the five over the four kinds of leader by their share, the money weighed by the chance; how far they are apart; the gate
#[test]
fn mk2_step_one() {
    let n = input_names2(); let x = [1f32; NF2]; let s = model(0.02, [0.05, 0.03]).say(&x).unwrap();
    for i in 0..4 { assert!(near(s.p[i] as f64, 0.02) && near(s.v[2 * i] as f64, 0.052) && near(s.v[2 * i + 1] as f64, 0.032) && near(s.sd[2 * i] as f64, 0.001 * 2f64.sqrt()), "{s:?}"); }
    // split by the kind of leader (input 156, kinds 0 and 1 below): 0.41 + 0.30 of the chance, the money of those alone
    let m = Model::from_bytes(&mk2_file(&n, "T", 7, 0.5, 0.02, [0.05, 0.03], (156, 1)), None).unwrap(); let s = m.say(&x).unwrap(); assert!(near(s.p[2] as f64, 0.02 * 0.71) && near(s.v[4] as f64, 0.052), "{s:?}");
    assert!(Model::from_bytes(&mk2_file(&n, "T", 7, 1.9e-4, 0.02, [0.05, 0.03], (0, 200)), None).unwrap().say(&x).is_none()); assert!(Model::from_bytes(&mk2_file(&n, "T", 7, 2.7e-4, 0.02, [0.05, 0.03], (0, 200)), None).unwrap().say(&x).is_some()); assert!(Model::from_bytes(&mk2_file(&n, "T", 7, 2.6e-4, 0.02, [0.05, 0.03], (0, 200)), None).unwrap().say(&x).is_none());
}
/// step 2 with a line that says the promise itself; the value 0.75 cautious + 0.25 normal; the fee over the chance; the size and the limit with the most expected money
#[test]
fn mk2_step_two_and_the_choice() {
    let m = model(0.02, [0.05, 0.03]); let s = m.say(&[1f32; NF2]).unwrap(); let f = Facts { v0: 40.0, xd: 0.2, age: 10.0, rank: 0 }; let q = m.step2(&s, &f);
    for i in 0..5 { for z in 0..6 { let k = SIZES6[z] / 0.49; assert!(near(q[i][z][0] as f64, (0.052 - COST) * k) && near(q[i][z][1] as f64, (0.032 - COST) * k), "{i} {z} {:?}", q[i][z]); } }
    // (all limits the same: the first; the money grows with the size: 1.0, never 1.5 or 2)
    let c = m.judge(&s, &f, 0).unwrap(); let u = (0.75 * (0.032 - COST) + 0.25 * (0.052 - COST)) / 0.49; assert!(c.lim == 0 && SIZES6[c.size as usize] == 1.0 && near(c.u as f64, u) && near(c.e, 0.02 * u - FEE[0]) && near(c.p as f64, 0.02), "{c:?}");
    // the fifth limit has 0.6 of the fourth's chance
    let mut q2: Q = Default::default(); q2[4][1] = [0.1, 0.1]; let c = Model::choose(&s.p, &q2, 0).unwrap(); assert!(c.lim == 4 && c.size == 1 && near(c.p as f64, 0.012));
    // the bar: value over fee / chance, Jito's fee is smaller; exactly at it: no; 0.25 1.5 2.0 are never bought
    let bar = (FEE[0] / 0.02f32 as f64) as f32; let p = [0.02f32; 4]; let one = |x: f32, z: usize| { let mut q: Q = Default::default(); q[1][z] = [x, x]; q };
    assert!(Model::choose(&p, &one(bar * 0.99, 1), 0).is_none() && Model::choose(&p, &one(bar * 1.01, 1), 0).is_some() && Model::choose(&p, &one(bar * 0.99, 1), 2).is_some() && Model::choose(&p, &Q::default(), 0).is_none()); for z in [0, 4, 5] { assert!(Model::choose(&p, &one(9.0, z), 0).is_none()); }
    assert!(Model::choose(&p, &one(bar * 1.01, 1), 9).is_some(), "an unknown kind pays like the rest");
    // not worth a look: a promise under - 0.01 after cost and fee
    let mut t = s; t.v = [-0.0076 + 0.0040; 8]; assert!(Model::worth_a_look(&t, 0)); t.v = [-0.0083 + 0.0040; 8]; assert!(!Model::worth_a_look(&t, 0)); assert!(m.judge(&t, &f, 0).is_none());
    // facts that are missing change nothing here and break nothing
    assert!(m.step2(&s, &Facts { v0: 0.0, xd: f32::NAN, age: -1.0, rank: 2 }).iter().flatten().flatten().all(|x| x.is_finite()));
}
#[test]
fn mk2_places() {
    let p = Places::embedded(); for l in 0..4 { let n = |s: usize| (0..PATS).map(|z| p.of(s, l, z).len()).sum::<usize>(); assert!(n(1) < n(0) && n(1) > 0 && p.left[l] > 0.0 && p.fee(1, l) < p.fee(0, l) && p.fee(0, l) == FEE[l]); for z in 0..PATS { assert!(p.of(0, l, z).windows(2).all(|w| w[0] <= w[1])); } }
    let mut b = include_bytes!("mk2_tables/places.bin").to_vec(); assert!(Places::from_bytes(&b[..b.len() - 1]).is_err()); b.push(0); assert!(Places::from_bytes(&b).is_err());
    let mut n = vec![0u32; PATS]; for s in 0..24_000u32 { n[draw(s, 77, 3)] += 1; } assert!(n.iter().all(|x| (50..160).contains(x)) && draw(5, 6, 7) == draw(5, 6, 7) && (0..40).any(|z| draw(5, 6, z) != draw(5, 6, 0)));
}
/// THE PRICE of a sale in slot 100: whoever stands behind it buys, the ones before it do not; what a buy makes, by hand
#[test]
fn mk2_the_price() {
    let pl = Places::embedded(); let v0 = 50e9; let bag = KC / 40e9 - KC / v0; // his whole bag takes 50 SOL to 40
    let buy = Tx { s: 90, i: 3, g: 1, fee: 0, own: false, va: v0, ds: 10e9, dt: -bag }; let sale = |s: u32, i: u32| Tx { s, i, g: 1, fee: 0, own: false, va: 40e9, ds: -10e9, dt: bag };
    assert_eq!(v_then(&[buy], 1, 100), (v0, bag)); assert_eq!(v_then(&[buy], 2, 100), (0.0, 0.0)); assert_eq!(v_then(&[buy], 1, 91), (0.0, 0.0));
    let up = tx(101, 7, 9, 45e9, 5e9); let a = [buy, sale(100, 500), up]; let p = price(&a, 1, 100, 0.10, 0.49, 0, [1000, 1000], pl); assert_eq!((p.f1, p.st.len()), (-1.0, 1));
    let behind = |set: usize, i: f64| (0..PATS).filter(|z| pl.of(set, 0, *z).iter().any(|f| (f * 1000.0) as u32 >= i as u32)).count(); for set in 0..2 { assert_eq!((0..PATS).filter(|z| p.at(set, *z).is_some()).count(), behind(set, 500.0)); }
    // bought at 40, sold two quiet slots behind the last buyer (slot 101): 104; cautious: our own SOL is taken off the others' buy first
    let hand = |push: f64| { let x = 0.49e9 / 1.0125; let q = KC / 40e9 - KC / (40e9 + x); let v = 40e9 + x + push; ((v - KC / (KC / v + q)) * 0.9875 - 0.49e9) / 1e9 }; let x = 0.49 / 1.0125 * 1e9; let s = p.st[0];
    assert!(near(s.plain as f64, hand(5e9)) && near(s.cautious as f64, hand(5e9 - x)) && s.exit == 104 && s.plain > 0.0, "{s:?} {}", hand(5e9)); assert!(near(p.mean(0)[1], hand(5e9) - COST));
    // the limit: the fall 1 - (40/50)^2 = 0.36 is needed; half his bag is not him; nobody sells: nothing
    assert!(price(&a, 1, 100, 0.37, 0.49, 0, [1000, 1000], pl).st.is_empty()); assert!(price(&[buy, up], 1, 100, 0.05, 0.49, 0, [1000, 1000], pl).to[0].iter().all(|x| *x < 0)); let mut few = sale(100, 500); few.dt = bag * 0.005; assert!(price(&[buy, few], 1, 100, 0.05, 0.49, 0, [1000, 1000], pl).st.is_empty()); assert!(price(&a, 2, 100, 0.05, 0.49, 0, [1000, 1000], pl).st.is_empty());
    // somebody buys the coin back at once: only the tries between the two are good
    let back = tx(100, 600, 8, 50e9, 10e9); let p = price(&[buy, sale(100, 500), back], 1, 100, 0.10, 0.49, 0, [1000, 1000], pl); let n = (0..PATS).filter(|z| pl.of(0, 0, *z).iter().any(|f| (500..600).contains(&((f * 1000.0) as u32)))).count(); assert_eq!((0..PATS).filter(|z| p.at(0, *z).is_some()).count(), n); assert!(n > 0);
    // two places behind the sale is one bundle with it: nobody lands between
    let near2 = tx(100, 502, 8, 50e9, 10e9); assert!(price(&[buy, sale(100, 500), near2], 1, 100, 0.10, 0.49, 0, [1000, 1000], pl).st.is_empty()); let three = tx(100, 503, 8, 50e9, 10e9); let _ = price(&[buy, sale(100, 500), three], 1, 100, 0.10, 0.49, 0, [1000, 1000], pl);
    // he sold in the slot before: every try is good, and the part of that slot is told
    let p = price(&[buy, sale(99, 250), up], 1, 100, 0.10, 0.49, 0, [1000, 1000], pl); let none = (0..PATS).filter(|z| pl.of(0, 0, *z).is_empty()).count(); assert!(near(p.f1, 0.25), "{}", p.f1);
    // (a pattern none of whose tries reached the slot buys nothing)
    for z in 0..PATS { assert_eq!(p.to[0][z], if pl.of(0, 0, z).is_empty() { -1 } else { 0 }, "pattern {z}"); } assert!(none < PATS / 4, "{none}");
    // the curve is full behind us: all of it is lost
    let full = tx(101, 2, 9, 116e9, 76e9); let p = price(&[buy, sale(100, 500), full], 1, 100, 0.10, 0.49, 0, [1000, 1000], pl); assert!(near(p.st[0].plain as f64, -0.49) && p.st[0].exit == 101, "{:?}", p.st[0]);
    // (also when what comes behind it would bring the price down again)
    let down = Tx { s: 102, i: 1, g: 8, fee: 0, own: false, va: 60e9, ds: -56e9, dt: KC / 60e9 - KC / 116e9 }; let p = price(&[buy, sale(100, 500), full, down], 1, 100, 0.10, 0.49, 0, [1000, 1000], pl); assert!(near(p.st[0].plain as f64, -0.49) && p.st[0].exit == 101, "{:?}", p.st[0]);
}
fn offer(s: u32, m8: u64, g8: u64, e: f64, plain: f64, exit: u32, f1: f64) -> Offer { Offer { s, m8, g8, la: 1_000 + m8, lead: 0, c: Choice { e, u: 0.1, p: 0.01, lim: 0, size: 1, q: [0.1, 0.1] }, p: Priced { f1, to: [vec![0; PATS], vec![0; PATS]], st: vec![State { plain: (plain + COST) as f32, cautious: (plain / 2.0 + COST) as f32, exit }] } } }
/// THE BOOK: two positions, a coin again 3 slots behind its sale, 0.8 SOL lost by a holder or a launcher, the sale that was seen, the fees, the five best coins
#[test]
fn mk2_the_book() {
    let pl = Places::embedded(); let go = |b: &mut Books, s: u32, v: Vec<Offer>| { let mut v = v; let o: Vec<u64> = b.slot(s, &mut v, pl)[0].iter().map(|x| x.at as u64).collect(); (o, v.iter().map(|x| x.m8).collect::<Vec<_>>()) };
    let mut b = Books::new(1); let (o, order) = go(&mut b, 100, vec![offer(100, 1, 11, 0.1, 0.05, 110, -1.0), offer(100, 2, 12, 0.3, 0.05, 105, -1.0), offer(100, 3, 13, 0.2, 0.05, 110, -1.0)]); assert_eq!((o, order), (vec![0, 1], vec![2, 3, 1]), "the two best");
    let l = b.line(0, 0, 0); assert!(l.tried == 2 && l.fills == 2 && l.won == 2 && near(l.fees, 2.0 * FEE[0]) && near(l.sol, 0.98)); assert!(near(b.line(1, 0, 0).fees, 2.0 * pl.fee(1, 0)));
    // coin 2 is sold in 105: its place is free from 106 on, the coin itself from 109 on
    assert!(go(&mut b, 105, vec![offer(105, 4, 14, 0.1, 0.05, 120, -1.0)]).0.is_empty()); assert!(go(&mut b, 108, vec![offer(108, 2, 12, 0.1, 0.05, 112, -1.0)]).0.is_empty()); assert_eq!(go(&mut b, 109, vec![offer(109, 2, 12, 0.1, 0.05, 112, -1.0)]).0, vec![0]);
    // a holder who cost 0.9: known 5 slots behind the sale, left alone from then on; with another day's models he counts anew
    let mut b = Books::new(1); go(&mut b, 200, vec![offer(200, 1, 11, 0.1, -0.9, 202, -1.0)]); assert_eq!(go(&mut b, 207, vec![offer(207, 5, 11, 0.1, 0.1, 208, -1.0)]).0, vec![0]); assert!(go(&mut b, 220, vec![offer(220, 6, 11, 0.1, 0.1, 221, -1.0)]).0.is_empty());
    let mut z = offer(221, 7, 99, 0.1, 0.1, 222, -1.0); z.la = 1_001; assert!(go(&mut b, 221, vec![z.clone()]).0.is_empty(), "the launcher of coin 1"); b.new_day(); z.s = 230; assert_eq!(go(&mut b, 230, vec![z]).0, vec![0]);
    // his sale in the slot before, at half of it: seen when 60 or 75 % is known, not at 40 %; nothing is sent then and the place is used
    let mut b = Books::new(1); go(&mut b, 300, vec![offer(300, 1, 11, 0.3, 0.1, 302, 0.5), offer(300, 2, 12, 0.2, 0.1, 302, 0.1), offer(300, 3, 13, 0.1, 0.1, 302, -1.0)]); let t = |k: usize| (b.line(0, k, 0).tried, b.line(0, k, 0).fills); assert_eq!((t(0), t(1), t(2)), ((1, 1), (0, 0), (0, 0)));
    // the money: the mean of the draws, fees off; the worst of the three guesses; without the five best coins
    let mut b = Books::new(3); for i in 0..7u32 { go(&mut b, 400 + 20 * i, vec![offer(400 + 20 * i, i as u64, 50 + i as u64, 0.1, 0.01 * (i + 1) as f64, 402 + 20 * i, -1.0)]); } let m = b.money(0); let fee = 7.0 * FEE[0]; assert!(m.known == 0.4 && near(m.fills, 7.0) && near(m.plain, 0.28 - fee) && near(m.cautious, 0.14 - fee) && near(m.n5, 0.03 - fee) && near(m.c5, 0.015 - fee) && near(m.low, m.high) && b.offers == 7, "{m:?}");
    // a hole: what is open is forgotten, the money stays
    let mut b = Books::new(1); go(&mut b, 500, vec![offer(500, 1, 11, 0.1, 0.1, 525, -1.0), offer(500, 2, 12, 0.1, 0.1, 525, -1.0)]); assert!(go(&mut b, 501, vec![offer(501, 3, 13, 0.1, 0.1, 525, -1.0)]).0.is_empty()); b.forget(); assert_eq!(go(&mut b, 502, vec![offer(502, 3, 13, 0.1, 0.1, 525, -1.0)]).0, vec![0]); assert_eq!(b.line(0, 0, 0).fills, 3);
}
#[test]
fn mk2_one_holder_a_coin() { let mut v = vec![(1u64, 0.1), (2, 0.5), (1, 0.3), (2, 0.5), (3, 0.0)]; one_a_coin(&mut v, |x| *x); assert_eq!(v, vec![(2, 0.5), (1, 0.3), (3, 0.0)]); }
