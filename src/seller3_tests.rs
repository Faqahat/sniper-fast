use super::*;
const SOL: f64 = 1e9;
/// the twelve forests of one tree each (they say `v`), the lines as given, dip113's test model behind them (it says 0.5 + ..)
pub fn file(slot: u32, line: serde_json::Value, v: [f64; 12], edit: impl Fn(&mut serde_json::Value)) -> Vec<u8> {
    let st1 = st1_file(slot); let mut h = serde_json::json!({"name": "t3", "inputs": NAMES.iter().chain(&MORE3).collect::<Vec<_>>(), "targets": TARGETS, "forests": vec![serde_json::json!({"base": 0.0, "trees": 1, "nodes": 3}); 12], "line": line, "st1_bytes": st1.len(), "slot": slot, "upto": "test"});
    edit(&mut h); let h = h.to_string(); let mut b = Model3::MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h.as_bytes());
    // the share is input 81, over 0.9: right. SELLER's score is no number: left (a 0 would go right). The last one looks at the limit: V3's own, 0.08, is left, x 1.5 would be right
    for (i, a) in v.iter().enumerate() { let (f, cut, l, r) = if i == 11 { (NX as u16 + 2, 0.1, *a, 1e6) } else if i % 2 == 0 { (NX as u16 + 3, 0.9, 1e6, *a) } else { (NX as u16 + 1, -1.0, *a, 1e6) }; b.extend(tree(f, cut, l, r)); }
    b.extend(st1); b
}
fn tree(f: u16, cut: f64, a: f64, b: f64) -> Vec<u8> { let mut v = 0u32.to_le_bytes().to_vec(); for (y, c, f, l, r, fl) in [(0.0, cut, f, 1u16, 2u16, 2u16), (a, 0.0, 0, 0, 0, 1), (b, 0.0, 0, 0, 0, 1)] { v.extend(f64::to_le_bytes(y)); v.extend(f64::to_le_bytes(c)); for x in [f, l, r, fl] { v.extend(x.to_le_bytes()); } } v }
/// st1_V: one tree on the limit (0.1 and under: 3, over: 7), nothing else
fn st1_file(slot: u32) -> Vec<u8> {
    let h = serde_json::json!({"name": "s1", "inputs": NAMES.iter().chain(&buyers::MORE).collect::<Vec<_>>(), "base": {"base": 0.0, "trees": 1, "nodes": 3}, "rec": {"base": 0.0, "trees": 1, "nodes": 3}, "line": {"m": [0.0, 0.0, 0.0, 0.0], "sd": [1.0, 1.0, 1.0, 1.0], "b": [0.0, 0.0, 0.0, 1.0, 0.0]}, "slot": slot}).to_string();
    let mut b = buyers::Model::MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h.as_bytes()); b.extend(tree(NX as u16 + 2, 0.12, 3.0, 7.0)); b.extend(tree(0, 0.0, 0.0, 0.0)); b
}
pub fn flat(b49: f64, b98: f64) -> serde_json::Value { let l = |x: f64| { let mut v = vec![0.0; 10]; v[0] = x; v }; serde_json::json!({"m": vec![0.0; 9], "sd": vec![1.0; 9], "c49": l(b49), "c98": l(b98)}) }
#[test]
fn sl3_the_choice() {
    // 0.49 x f49, 0.98 x f98, % of a SOL; over 1
    assert_eq!((choose(2.0, 1.0), choose(2.1, 1.0), choose(2.1, 1.05), choose(2.1, 1.06), choose(0.0, 1.03), choose(-5.0, 1.0), choose(-5.0, -5.0)), (None, Some(0), Some(0), Some(1), Some(1), None, None));
    let one = (0..64).map(|k| f32::from_bits((1.0f32 / 0.49).to_bits() - 32 + k)).find(|f| 0.49 * f == 1.0).unwrap(); assert_eq!((choose(one, 0.0), choose(one + 1e-5, 0.0)), (None, Some(0)), "1 itself is not over 1");
    assert_eq!((choose(f32::NAN, 1.0), choose(f32::NAN, f32::NAN)), (None, None), "no number, no buy");
}
#[test]
fn sl3_model_file_and_its_answer() {
    let mut l = flat(0.5, 0.0); l["m"][0] = 10.0.into(); l["sd"][0] = 10.0.into(); l["c49"][1] = 1.0.into(); l["c49"][3] = 1.0.into(); for (i, w) in [(4, 1.0), (5, 10.0), (6, 100.0), (7, 1e3), (8, 1e4), (9, 1e5)] { l["c98"][i] = w.into(); }
    let v = [1.0, 3.0, 0.0, 2.0, 2.0, 4.0, 4.0, 4.0, 0.0, 10.0, 7.0, 5.0]; let b = file(77, l, v, |_| {}); let m = Model3::from_bytes(&b, None).unwrap(); assert_eq!((m.slot, m.trees(), m.st1.slot), (77, 14, 77)); assert!(Model3::from_bytes(&b, Some(&m.sha256)).is_ok());
    let x = [0f32; NX]; let s = m.say(&x, 0.020, 0.08, 1);
    // c49: 0.5 + (20 - 10) / 10 + st1_V (3 at the limit as V3 gives it: the 1.5 is for the price alone); c98: the six means 2 1 3 4 5 6 in the order c49a .. m98b, the share 0.99 and the empty score seen
    assert_eq!((s.st1, s.f[0], s.f[1]), (3.0, 4.5, 654_312.0)); assert_eq!(s.size, Some(1)); assert_eq!(m.say(&x, 0.020, 0.15, 1).f[0], 8.5); assert_eq!(m.say(&x, 0.5, 0.08, 1).f[0], 0.5 + 11.0 + 3.0, "the score counts up to 120 m");
    let bad = |f: &dyn Fn(&mut serde_json::Value), w: &str| { let e = Model3::from_bytes(&file(77, flat(0.0, 0.0), v, f), None).unwrap_err(); assert!(e.contains(w), "{e}"); };
    bad(&|h| h["inputs"].as_array_mut().unwrap().swap(78, 79), "in their order"); bad(&|h| h["targets"].as_array_mut().unwrap().swap(0, 1), "six targets"); bad(&|h| { h["forests"].as_array_mut().unwrap().pop(); }, "twelve"); bad(&|h| h["line"]["sd"][8] = 0.0.into(), "a spread of 0"); bad(&|h| h["line"]["c98"] = serde_json::json!([1.0]), "no 10 numbers");
    bad(&|h| h["slot"] = 78.into(), "st1_V up to"); bad(&|h| h["slot"] = 0.into(), "taught up to slot 0"); bad(&|h| h["st1_bytes"] = 3.into(), "bytes behind the forests"); bad(&|h| h["st1_sha256"] = "00".into(), "wanted");
    assert!(Model3::from_bytes(&b, Some("aa")).unwrap_err().contains("wanted") && Model3::from_bytes(&b[..b.len() - 1], None).is_err() && Model3::from_bytes(b"BFM1\0\0\0\0", None).is_err()); let mut c = b.clone(); c.push(0); assert!(Model3::from_bytes(&c, None).is_err());
}
#[test]
fn sl3_places_are_the_studys() {
    let p = Places3::embedded(); let n = |s: usize, w: usize, l: usize| (0..PATS).map(|z| p.of(s, w, l, z).len()).sum::<usize>() as f64 / PATS as f64;
    // tools/sl3_places.py's own numbers: 13 tries in s and in s+1, BAM .. rest; the ones that leave are fewer, never others
    for (l, (a, b)) in [(7.61, 4.12), (9.87, 2.3), (9.41, 2.52), (10.25, 1.54)].into_iter().enumerate() { assert!((n(0, 0, l) - a).abs() < 0.01 && (n(0, 1, l) - b).abs() < 0.01, "{l} {} {}", n(0, 0, l), n(0, 1, l)); }
    for l in 0..4 { assert!((n(1, 0, l) / n(0, 0, l) - p.left[l]).abs() < 0.03, "{l}"); for w in 0..2 { for z in 0..PATS { assert!(p.of(1, w, l, z).iter().all(|x| p.of(0, w, l, z).contains(x)) && p.of(0, w, l, z).windows(2).all(|w| w[0] <= w[1])); } } }
    assert!((p.left[0] - 0.768).abs() < 1e-3 && (p.left[2] - 0.827).abs() < 1e-3); assert_eq!(p.fee(0, 0), FEE[0]); assert!((p.fee(1, 2) - FEE[2] * p.left[2]).abs() < 1e-15 && (FEE[1] - 1.0698e-4).abs() < 1e-12 && (FEE[2] - 6.5173e-5).abs() < 1e-12);
    let b = include_bytes!("sl3_tables/places.bin"); assert!(Places3::from_bytes(&b[..b.len() - 8], ).is_err()); let mut c = b.to_vec(); c.push(1); assert!(Places3::from_bytes(&c).is_err());
}
/// a coin: 30 SOL, holder 2 buys 10 in slot 100, others 5; `x`: (slot, place, who, SOL; 0 = holder 2 sells all he has)
fn coin(x: &[(u32, u32, u32, f64)]) -> Vec<T> {
    let mut a: Vec<T> = Vec::new(); let mut v = 30.0 * SOL; let mut bag = 0.0;
    for (s, i, u, d) in [(100, 5, 2, 10.0), (100, 50, 3, 5.0)].iter().chain(x) { let pv = v; v = if *d == 0.0 { KC / (KC / v + bag) } else { v + d * SOL }; let dt = KC / v - KC / pv; if *u == 2 { bag = if *d == 0.0 { 0.0 } else { bag - dt }; } a.push(T { s: *s, i: *i, u: *u, own: *u == 9, va: v, ds: v - pv, dt }); }
    a
}
fn one(places: &[f64], late: &[f64]) -> Places3 { let f = |x: &[f64]| (x.repeat(PATS), (1..=PATS as u32).map(|k| k * x.len() as u32).collect::<Vec<_>>()); Places3 { sha256: String::new(), head: serde_json::Value::Null, left: [0.5; 4], p: (0..16).map(|k| f(if k % 8 < 4 { places } else { late })).collect() } }
#[test]
fn sl3_price_in_s_and_in_the_next_slot() {
    let n = [1_000, 1_000, 1_000]; let p = |a: &[T], lim: f64, pl: &Places3| price3(a, 2, 110, lim, LIMIT_X, 0, n, pl);
    // he sells in slot 110 at place 300: a try at 0.2 stands before it, one at 0.4 behind it
    let a = coin(&[(110, 300, 2, 0.0), (111, 600, 4, 6.0)]); let r = p(&a, 0.08, &one(&[0.2, 0.4], &[0.1])); let s = *r.at(0, 7).unwrap(); assert!(!s.late && r.f1 == 9.0 && r.st.len() == 1 && r.opens(), "{r:?}");
    // cautious: the 6 SOL behind us are first what we put in. At twice the size a buy moves more; the end counts from the slot of the buy: 111 is traded, so 111 + 3
    assert!(s.plain[0] > s.cautious[0] && s.exit == 114 && s.plain[1] > s.plain[0], "{s:?}");
    // only late tries: he is seen in s+1, before the buyer, and it ends 3 slots behind ITS slot at the earliest
    let q = p(&a, 0.08, &one(&[0.2], &[0.1])); let l = *q.at(0, 0).unwrap(); assert!(l.late && l.exit == 114 && (l.plain[0] - s.plain[0]).abs() < 1e-12, "{l:?} {s:?}"); let q = p(&a, 0.08, &one(&[0.2], &[0.7])); assert!(q.at(0, 0).unwrap().plain[0] < -0.01 || q.at(0, 0).is_none());
    let b = coin(&[(110, 300, 2, 0.0)]); assert_eq!(p(&b, 0.08, &one(&[], &[0.1])).at(0, 0).unwrap().exit, 114, "a buy in 111 without anybody: 111 + 3"); assert_eq!(p(&b, 0.08, &one(&[0.5], &[])).at(0, 0).unwrap().exit, 113); assert_eq!(p(&b, 0.08, &one(&[0.1], &[])).at(0, 0), None);
    // a buy of S+1 is held to 111 + 3, on the normal line too: what is bought early in 114 still lifts it; a buy of S ends at 113
    let d = coin(&[(110, 300, 2, 0.0), (114, 1, 4, 6.0)]); let (l, s) = (p(&d, 0.08, &one(&[], &[0.1])), p(&d, 0.08, &one(&[0.5], &[]))); assert!(l.at(0, 0).unwrap().plain[0] > 0.05 && s.at(0, 0).unwrap().plain[0] < 0.0, "{l:?} {s:?}");
    // THE LIMIT x 1.5: 45 -> 32.7 SOL is a fall of 47.1 %; a limit of 31.4 % asks for just that
    let fall = 1.0 - (a[2].va / a[1].va).powi(2); assert!((0.47..0.472).contains(&fall), "{fall}"); assert!(p(&a, fall / 1.5 - 1e-6, &one(&[0.4], &[])).opens() && !p(&a, fall / 1.5 + 1e-6, &one(&[0.4], &[])).opens());
    // THE SHARE: a sale of less than 1 % of his bag is none, even when the price is low enough
    let c = coin(&[(110, 200, 5, -10.0), (110, 300, 2, -0.02)]); assert!(!p(&c, 0.08, &one(&[0.4], &[])).opens()); let c = coin(&[(110, 200, 5, -10.0), (110, 300, 2, -0.2)]); assert!(p(&c, 0.08, &one(&[0.4], &[])).opens());
    // he sold in s-1: from where on that was is said; the check stands open when s begins: the first try buys. A trade right behind his (2 places) is one bundle with it
    let e = coin(&[(109, 450, 2, 0.0), (110, 300, 4, 6.0)]); let r = p(&e, 0.08, &one(&[0.2, 0.4], &[])); assert_eq!(r.f1, 0.45); assert!(r.at(0, 0).unwrap().plain[0] > 0.0); let e = coin(&[(110, 300, 2, 0.0), (110, 302, 4, 6.0)]); let r = p(&e, 0.08, &one(&[0.3005], &[])); let u = coin(&[(110, 300, 2, 0.0), (110, 303, 4, 6.0)]); let r2 = p(&u, 0.08, &one(&[0.3005], &[])); assert!(r.at(0, 0).is_none_or(|s| s.plain[0] < 0.0) && r2.at(0, 0).unwrap().plain[0] > 0.0);
    // unknown: no trade before s-1, no bag of his, a coin that leaves the curve takes the whole stake
    assert!(!price3(&a, 77, 110, 0.08, LIMIT_X, 0, n, &one(&[0.4], &[])).opens() && !price3(&a, 2, 100, 0.08, LIMIT_X, 0, n, &one(&[0.4], &[])).opens()); let g = coin(&[(110, 300, 2, 0.0), (111, 5, 4, 85.0)]); assert_eq!(p(&g, 0.08, &one(&[0.4], &[])).at(0, 0).unwrap().plain, [-0.49 - COST, -0.98 - COST]);
    // THE LATEST END OF FOUR SIZES: with 1.96 SOL in it a coin reaches 100 SOL that it does not reach with less: that ends it sooner for that size, the later end counts
    let h = coin(&[(105, 5, 4, 53.5), (110, 300, 2, 0.0), (111, 5, 4, 14.0), (112, 5, 4, 0.5), (113, 5, 4, 0.5), (114, 5, 4, 0.5)]); let s = *p(&h, 0.08, &one(&[0.4], &[])).at(0, 0).unwrap(); assert!(s.exit >= 113, "{s:?}");
    let mut seen = 0; for k in 0..60 { let h = coin(&[(105, 5, 4, 53.5), (110, 300, 2, 0.0), (111, 5, 4, 43.6 + 0.04 * k as f64), (112, 5, 4, 0.5), (113, 5, 4, 0.5), (114, 5, 4, 0.5)]); let Some(s) = p(&h, 0.08, &one(&[0.4], &[])).at(0, 0).copied() else { continue };
        let e: Vec<u32> = ENDS.iter().flat_map(|z| [false, true].map(|c| walk(&h[4..], h[3].va, 110, z * 1e9, c).1)).collect(); assert_eq!(s.exit, *e.iter().max().unwrap(), "{e:?}"); seen += (e[6] < s.exit) as u32; } assert!(seen > 0, "the largest size ends sooner somewhere");
}
fn offer(s: u32, m: u64, score: f32, f1: f32, size: u8, st: Option<State3>) -> Offer { Offer { s, m8: m, g8: 1, score, lead: 0, size, p: Priced3 { f1, to: [vec![st.map_or(-1, |_| 0); PATS], vec![-1; PATS]], st: st.into_iter().collect() } } }
fn st(n: f64, c: f64, exit: u32, late: bool) -> Option<State3> { Some(State3 { plain: [n, 2.0 * n], cautious: [c, 2.0 * c], exit, late }) }
#[test]
fn sl3_the_book() {
    let pl = Places3::embedded(); let mut b = Books::new(1); let f = FEE[0]; let mut go = |b: &mut Books, s: u32, mut q: Vec<Offer>| b.slot(s, &mut q, pl)[0].clone();
    // the best score is tried, the other one is not (one position); money of the size that was chosen
    let r = go(&mut b, 10, vec![offer(10, 1, 0.01, 9.0, 0, st(5.0, 5.0, 13, false)), offer(10, 2, 0.02, 9.0, 1, st(1.0, 0.5, 13, false))]); assert_eq!(r, vec![Buy { at: 0, plain: 2.0, cautious: 1.0, exit: 13, late: false, air: false }]);
    // busy up to and with slot 13; the same coin not before 17; a coin that is not filled costs its fee and holds nothing
    assert!(go(&mut b, 13, vec![offer(13, 3, 0.02, 9.0, 0, st(1.0, 1.0, 16, false))]).is_empty()); assert!(go(&mut b, 16, vec![offer(16, 2, 0.02, 9.0, 0, st(1.0, 1.0, 19, false))]).is_empty()); let m = b.money_at(0, 1); assert_eq!((m.tried, m.fills), (1.0, 1.0));
    assert!(go(&mut b, 16, vec![offer(16, 2, 0.02, 9.0, 0, st(1.0, 1.0, 19, false)), offer(16, 3, 0.01, 9.0, 0, None)]).is_empty()); let m = b.money_at(0, 1); assert_eq!((m.tried, m.fees), (2.0, 2.0 * f)); assert_eq!(go(&mut b, 17, vec![offer(17, 2, 0.02, 9.0, 0, st(0.3, 0.1, 20, true))]).len(), 1);
    // that one was bought in slot 18: the first offer of 18 is in the air: tried though a position is open, cautious money on both lines; the second offer waits for the position
    let r = go(&mut b, 18, vec![offer(18, 5, 0.03, 9.0, 0, st(0.7, 0.2, 21, false)), offer(18, 6, 0.02, 9.0, 0, st(9.0, 9.0, 21, false))]); assert_eq!(r, vec![Buy { at: 0, plain: 0.2, cautious: 0.2, exit: 21, late: false, air: true }]);
    let m = b.money_at(0, 1); assert_eq!((m.tried, m.fills, m.late, m.air), (4.0, 3.0, 1.0, 1.0)); assert!((m.plain - (2.0 + 0.3 + 0.2 - 4.0 * f)).abs() < 1e-12 && (m.cautious - (1.0 + 0.1 + 0.2 - 4.0 * f)).abs() < 1e-12 && (m.sol - (0.98 + 0.49 + 0.49)).abs() < 1e-12);
    // the air is one slot's: 19 has none (both positions still open); the same coin in the air: its fee, no second buy
    assert!(go(&mut b, 19, vec![offer(19, 7, 0.03, 9.0, 0, st(1.0, 1.0, 22, false))]).is_empty()); assert_eq!(go(&mut b, 30, vec![offer(30, 8, 0.03, 9.0, 0, st(0.1, 0.1, 40, true))]).len(), 1); assert!(go(&mut b, 31, vec![offer(31, 8, 0.03, 9.0, 0, st(1.0, 1.0, 40, false))]).is_empty()); assert_eq!(b.money_at(0, 1).tried, 6.0);
    // a late buy in slot 41, nothing listed in 42: the air is gone in 43
    assert_eq!(go(&mut b, 44, vec![offer(44, 9, 0.03, 9.0, 0, st(0.1, 0.1, 50, true))]).len(), 1); assert!(go(&mut b, 46, vec![offer(46, 8, 0.03, 9.0, 0, st(1.0, 1.0, 50, false))]).is_empty());
    // a hole: what is open is forgotten, the money stays
    let was = b.money_at(0, 1); b.forget(); assert_eq!(b.money_at(0, 1), was); assert_eq!(go(&mut b, 47, vec![offer(47, 9, 0.03, 9.0, 0, st(0.1, 0.1, 50, false))]).len(), 1);
    // the set "left" had no place that buys: it paid its own, smaller fees and bought nothing
    let l = b.money_at(1, 1); assert_eq!((l.fills, l.sol), (0.0, 0.0)); assert!(l.tried > 6.0 && (l.fees - l.tried * f * pl.left[0]).abs() < 1e-12 && l.plain == -l.fees);
}
#[test]
fn sl3_the_worst_guess_and_the_best_coins() {
    let pl = Places3::embedded(); let mut b = Books::new(2);
    // he sold at 0.5 of slot s-1: seen in time under the guesses 0.6 and 0.75 (no try), not under 0.4
    b.slot(10, &mut vec![offer(10, 1, 0.01, 0.5, 0, st(-1.0, -1.0, 11, false))], pl); let k = |b: &Books, k: usize| b.money_at(0, k).tried; assert_eq!((k(&b, 0), k(&b, 1), k(&b, 2)), (1.0, 0.0, 0.0)); assert_eq!(b.money(0).known, 0.4);
    b.slot(20, &mut vec![offer(20, 2, 0.01, 0.75, 0, st(-3.0, -3.0, 21, false))], pl); assert_eq!((k(&b, 0), k(&b, 1), k(&b, 2)), (2.0, 1.0, 1.0), "0.75 itself counts");
    let mut b = Books::new(2); for i in 0..7u32 { let v = 1.0 + i as f64; b.slot(100 + 10 * i, &mut vec![offer(100 + 10 * i, i as u64, 0.01, 9.0, 0, st(v, -v, 101 + 10 * i, false))], pl); }
    // 1 .. 7: without 3 4 5 6 7 it is 3; by cautious money the best five are -1 .. -5
    let (m, f) = (b.money(0), 7.0 * FEE[0]); assert!((m.plain - (28.0 - f)).abs() < 1e-9 && (m.n5 - (3.0 - f)).abs() < 1e-9 && (m.cautious + 28.0 + f).abs() < 1e-9 && (m.c5 - (-13.0 - f)).abs() < 1e-9 && m.won == 1.0 && m.low == m.high);
}
#[test]
fn sl3_the_patterns_drawn_are_the_studys() {
    // bk.py `hsh`, worked out by the study's own function (numba) for these numbers
    for (s, m, z, w) in HSH { assert_eq!(draw(s, m, z), w, "{s} {m} {z}"); }
}
const HSH: [(u32, u64, usize, usize); 12] = [(486419566, 17532960557476522087, 6, 158), (485104557, 17499493567006797779, 1, 218), (485747685, 7808994663829368905, 3, 25), (485819508, 7548391743784893131, 9, 141), (486931486, 508375908893262435, 6, 59), (487596764, 9926991973934144677, 9, 19), (487452633, 14543942512510424331, 3, 117), (485371754, 8365559505216998447, 3, 169), (487930717, 7436122093778941277, 1, 237), (487711615, 4838827058250644973, 2, 30), (485059467, 5172628594595239749, 9, 206), (486494735, 18091408128300000845, 5, 63)];
/// THE BOUND of the sending part in the replay tool's book: absent it is the study's; with 0.49 the slot behind a try on another coin stays empty (two with tries good for the next slot), with 0.98 two buys of 0.49 or one of 0.98
#[test]
fn sl3_the_bound_in_the_book() {
    let pl = Places3::embedded(); let none = Priced3 { f1: 9.0, ..Default::default() }; let o = |s: u32, m: u64, size: u8| Offer { s, m8: m, g8: 1, score: 1.0, lead: 0, size, p: none.clone() };
    let tried = |most: Option<(f64, bool)>, sizes: [u8; 6]| { let mut b = Books::new(1); if let Some((x, n)) = most { b = b.most(x, n); } for i in 0..6u32 { b.slot(100 + i, &mut vec![o(100 + i, 10 + i as u64, sizes[i as usize])], pl); } b.money_at(0, 0).tried };
    let (a, z) = ([0u8; 6], [1u8; 6]); assert_eq!([tried(None, a), tried(Some((0.49, false)), a), tried(Some((0.49, true)), a), tried(Some((0.98, false)), a), tried(Some((0.98, true)), a)], [6.0, 3.0, 2.0, 6.0, 4.0]);
    assert_eq!([tried(None, z), tried(Some((0.98, false)), z), tried(Some((0.98, true)), z), tried(Some((0.49, false)), z)], [6.0, 3.0, 2.0, 3.0]);
    // the same coin slot after slot is one buy
    let mut b = Books::new(1).most(0.49, true); for s in 100..106 { b.slot(s, &mut vec![o(s, 7, 0)], pl); } assert_eq!(b.money_at(0, 0).tried, 6.0);
}
/// dip123 THE SPLIT, pure: half of the slots in every stretch of 64, whole blocks of 32 (whole turns of 4), both orders; and the factor of a slot
#[test]
fn sl3_the_split_of_the_price_limit() {
    let (n, a) = (SPLIT_SLOTS, 488_000_000 / (2 * SPLIT_SLOTS) * (2 * SPLIT_SLOTS)); let mut first = [0u32; 2];
    for k in 0..4_000 { let s = a + k * 2 * n; let f = split_new(s); first[f as usize] += 1; assert!((s..s + n).all(|x| split_new(x) == f) && (s + n..s + 2 * n).all(|x| split_new(x) != f), "{s}"); }
    assert!(n % 4 == 0 && first.iter().all(|x| (1_850..=2_150).contains(x)), "{first:?}"); assert!((1..3_000).any(|k| split_new(a + k * 2 * n) == split_new(a + (k - 1) * 2 * n)), "no plain alternation");
    let (new, old) = ((a..).find(|s| split_new(*s)).unwrap(), (a..).find(|s| !split_new(*s)).unwrap());
    assert_eq!(Lx::of(1.275, true, new), Lx { x: 1.275, side: Some("new") }); assert_eq!(Lx::of(1.275, true, old), Lx { x: 1.5, side: Some("old") }); assert_eq!(Lx::of(1.5, true, new), Lx { x: 1.5, side: Some("new") });
    for s in [new, old] { assert_eq!(Lx::of(1.275, false, s), Lx { x: 1.275, side: Some("all") }); assert_eq!(Lx::of(LIMIT_X, false, s), Lx { x: 1.5, side: None }, "no key"); }
}
/// dip123 THE PRICE with a factor: the fall it asks for is limit x factor, for every factor; the state it buys in and its money are the same ones
#[test]
fn sl3_the_price_with_another_factor() {
    let a = coin(&[(110, 300, 2, 0.0), (111, 600, 4, 6.0)]); let n = [1_000, 1_000, 1_000]; let pl = one(&[0.4], &[]); let p = |lim: f64, x: f64| price3(&a, 2, 110, lim, x, 0, n, &pl); let fall = 1.0 - (a[2].va / a[1].va).powi(2);
    for x in [1.0, 1.275, 1.4, 1.5] { assert!(p(fall / x - 1e-6, x).opens() && !p(fall / x + 1e-6, x).opens(), "{x}"); }
    let l = fall / 1.4; assert!(!p(l, 1.5).opens() && p(l, 1.275).opens()); assert_eq!(p(0.08, 1.275).at(0, 3), p(0.08, 1.5).at(0, 3));
}
