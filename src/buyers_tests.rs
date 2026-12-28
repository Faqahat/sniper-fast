use super::*;
const SOL: f64 = 1e9;
fn pk(k: u8) -> crate::tx::Pk { let mut p = [0u8; 32]; p[0] = k; p[31] = 1; p }
fn g(k: u8) -> u64 { id8(&pk(k)) }
fn at(n: &str) -> usize { NAMES.iter().position(|x| *x == n).unwrap() }
struct T1 { c: Core, v: f64, s: u32 }
impl T1 {
    fn new(st: Start) -> T1 { T1 { c: Core::new(&[pk(99)], st), v: 30.0 * SOL, s: 0 } }
    fn tx(&mut self, s: u32, i: u32, w: u8, d: f64) { while self.s != 0 && self.s < s { self.c.close(self.s); self.s += 1; } self.s = s; let pre = self.v; self.v += d * SOL; self.c.trade(&Row { slot: s, idx: i, mint: pk(1), user: pk(w), fee: 0, vsol: self.v as u64, vtok: (KC / self.v) as u64, pre, std: true }); }
    fn to(&mut self, s: u32) { while self.s <= s { self.c.close(self.s); self.s += 1; } }
    fn ask(&mut self, w: u8) -> Option<[f32; NX]> { let mut x = [0.0; NX]; self.c.ask(g(1), g(w), &mut x).then_some(x) }
}
#[test]
fn bf_inputs_of_a_small_coin() {
    let mut t = T1::new(Start::default()); t.c.create(g(1), 100, false);
    t.tx(100, 5, 2, 5.0); t.tx(101, 9, 7, 6.0); t.c.tries_n(101, g(1), 555, 3); t.tx(103, 1, 3, 0.5); t.tx(104, 1, 7, -5.9); t.tx(104, 5, 99, 1.0); t.c.tries_n(104, g(1), 555, 2); t.c.tries_n(104, 77, 556, 4); t.c.tries_n(104, g(1), g(99), 9); t.to(104);
    let x = t.ask(2).unwrap(); let v = |n: &str| x[at(n)];
    // (5 + 6 + 0.5 SOL in, 5.9 out, 1 of our own on top: the curve moves, our trade is nobody's buy)
    assert_eq!((v("age"), v("n1"), v("n3"), v("n10"), v("w10"), v("s1"), v("b3"), v("lastb"), v("lasts")), (6.0, 0.0, 1.0, 3.0, 3.0, 5.9, 0.5, 1.0, 0.0)); assert!((v("v") - 36.6).abs() < 1e-5 && (v("b10") - 11.5).abs() < 1e-5);
    // a fall of more than 8 % in 104 (41.5 -> 35.6, ours behind it), its seller 7; tries: 3 of one wallet in 101, 2 in 104; ours do not count, those on another coin only for the market
    assert_eq!((v("nfall"), v("fage"), v("try1"), v("try5"), v("tryw5"), v("bag") > 4.0, v("held")), (1.0, 0.0, 2.0, 5.0, 2.0, true, 4.0)); assert!(v("fb1").is_nan() && v("fsize") > 0.2);
    assert!((v("mt50") as f64 - (3.0 / 50.0 * 0.98f64.powi(3) + 6.0 / 50.0)).abs() < 1e-6, "{}", v("mt50"));
    // our own buy of 1 SOL in 104 is in no record and not in the market's average; the largest others of holder 2 are not holder 2 himself
    assert_eq!(t.c.w[t.c.wx[&g(99)] as usize], [0.0; NW]); assert!((v("mk50") as f64 - (5.0 / 50.0 * 0.98f64.powi(4) + 6.0 / 50.0 * 0.98f64.powi(3) + 0.5 / 50.0 * 0.98)).abs() < 1e-6, "{}", v("mk50"));
    assert!((0.3..0.5).contains(&v("o1")) && (0.2..0.3).contains(&v("o2")) && (v("osum") - v("o1") - v("o2")).abs() < 1e-6 && v("onum") <= 1.0);
    // the holder who has sold nearly all: a bag of a quarter of a SOL is left, but his record says one sale, within 25 slots of his buy: a quick one
    let y = t.ask(7).unwrap(); assert!((0.2..0.3).contains(&y[at("bag")]) && y[at("hsold")] > 0.9 && y[at("hnb")] == 1.0); let w = t.c.w[t.c.wx[&g(7)] as usize]; assert_eq!((w[0], w[4], w[5], w[7]), (1.0, 1.0, 1.0, 1.0));
    // 8 slots later the fall is known: what came back, and it stands in the record of the one who made it
    t.tx(106, 1, 4, 3.0); t.to(111); let x = t.ask(2).unwrap(); assert!(x[at("fb1")].is_nan(), "7 slots are not 8"); t.to(112); let x = t.ask(2).unwrap(); assert!(x[at("fb1")] > 0.1 && x[at("fsol")] == 3.0 && x[at("mb100")] > 0.0); let w = t.c.w[t.c.wx[&g(7)] as usize]; assert_eq!((w[8], w[10]), (1.0, 3.0));
    // the buy of 106 stood behind a fall: wallet 4 has one such
    let w = t.c.w[t.c.wx[&g(4)] as usize]; assert_eq!((w[0], w[1]), (1.0, 1.0));
    assert!(t.ask(88).is_none()); let mut z = [0.0; NX]; assert!(!t.c.ask(4242, g(2), &mut z)); assert_eq!(t.c.n.unknown, 2);
}
#[test]
fn bf_what_it_does_not_trust_and_forgets() {
    let mut t = T1::new(Start::default()); t.v = 40.0 * SOL; t.tx(100, 5, 2, 5.0); t.to(101); assert!(t.ask(2).is_none(), "not seen from birth"); assert_eq!(t.c.n.unborn, 1);
    let mut t = T1::new(Start::default()); t.tx(100, 5, 2, 5.0); t.c.trade(&Row { slot: 101, idx: 1, mint: pk(1), user: pk(3), fee: 0, vsol: 50_000_000_000, vtok: 1, pre: 35e9, std: false }); t.to(102); assert!(t.ask(2).is_none(), "left the curve");
    // a Mayhem coin: nothing of it counts, not for the wallets and not for the market
    let mut t = T1::new(Start::default()); t.c.create(g(1), 100, true); t.tx(100, 5, 2, 5.0); t.tx(101, 5, 2, -4.0); t.to(101); assert!(t.ask(2).is_none(), "Mayhem"); assert_eq!((t.c.n.mayhem, t.c.wallets(), t.c.e[0], t.c.e[4]), (1, 0, 0.0, 0.0));
    let mut t = T1::new(Start::default()); t.tx(100, 5, 2, 5.0); t.to(100); let far = 100 + IDLE + 2_048; t.c.t = far - 1; t.c.close(far); while t.c.t % 1_024 != 0 { let n = t.c.t + 1; t.c.close(n); } assert_eq!((t.c.coins(), t.c.n.coins_gone), (0, 1)); assert!(t.c.wallets() > 0, "the wallets stay");
    let mut t = T1::new(Start::default()); t.tx(100, 5, 2, 5.0); t.to(100); t.c.forget_coins(); assert!(t.ask(2).is_none()); assert_eq!(t.c.wallets(), 1);
    // over the bound: the least known go, what a coin's trades point at stays and still means the same wallet
    let mut t = T1::new(Start::default()); t.c.wmax = 100; t.tx(1_000, 5, 2, 5.0); for i in 0..150u64 { t.c.tries_n(1_000, 9, 10_000 + i, if i < 30 { 9 } else { 1 }); } t.to(1_024);
    assert_eq!((t.c.wallets(), t.c.n.wallets_gone), (31, 120)); let x = t.ask(2).unwrap(); assert_eq!((x[at("hnb")], x[at("bag")] > 4.9), (1.0, true)); assert_eq!(t.c.w[t.c.wx[&10_003] as usize][6], 9.0);
}
#[test]
fn bf_start_file() {
    let mut t = T1::new(Start::default()); t.tx(100, 5, 2, 5.0); t.tx(101, 5, 3, 1.0); t.to(101); let s = t.c.start(); assert_eq!((s.key.len(), s.slot), (2, 101)); assert!(s.key[0] < s.key[1]);
    let b = s.to_bytes(); let sha = sha_hex(&b); let r = Start::from_bytes(&b, Some(&sha)).unwrap(); assert_eq!((&r.key, &r.w), (&s.key, &s.w)); let i = r.key.iter().position(|k| *k == g(2)).unwrap(); assert_eq!((r.w[i][0], r.w[i][2]), (0.75, 3.75));
    assert!(Start::from_bytes(&b, Some("00")).unwrap_err().contains("wanted")); assert!(Start::from_bytes(&b[..b.len() - 1], None).is_err() && Start::from_bytes(b"SL1S\0\0\0\0", None).is_err());
    // a save while the run goes on: the records as they are, nothing forgotten, wallets with an empty record left out
    t.c.wid(4_242); let n = Start::from_bytes(&t.c.save_now(), None).unwrap(); assert_eq!((n.key.len(), n.slot, n.forgot), (2, 101, 0)); let i = n.key.iter().position(|k| *k == g(2)).unwrap(); assert_eq!((n.w[i][0], n.w[i][2]), (1.0, 5.0)); assert!(n.key[0] < n.key[1]);
    // it carries the market's averages (a day's file does not): the engine that starts from it goes on with them
    let m = n.market.unwrap(); let is = [t.c.e[0], t.c.e[1], t.c.e[2], t.c.e[3], t.c.e[4], t.c.t50]; assert!(m[0] > 0.0 && m.iter().zip(is).all(|(a, b)| (a - b).abs() <= 1e-12 * b.abs()) && r.market.is_none()); let c2 = Core::new(&[], n); assert_eq!((c2.e, c2.t50), ([m[0], m[1], m[2], m[3], m[4], 0.0], m[5]));
    let mut q = s.clone(); q.market = Some([f64::NAN; 6]); assert!(Start::from_bytes(&q.to_bytes(), None).unwrap_err().contains("six numbers"));
    let mut c = b.clone(); let n = c.len(); c[n - 8..].copy_from_slice(&f64::NAN.to_le_bytes()); assert!(Start::from_bytes(&c, None).unwrap_err().contains("no number"));
    let mut z = s.clone(); z.key.swap(0, 1); assert!(Start::from_bytes(&z.to_bytes(), None).unwrap_err().contains("order"));
}
/// two forests of one tree on input `hn1`-like number 0 and on the score, a line; `edit` changes the head
pub fn file(edit: impl Fn(&mut serde_json::Value)) -> Vec<u8> {
    let tree = |f: u16, cut: f64, a: f64, b: f64, fl: u16| { let mut v = 0u32.to_le_bytes().to_vec(); for (y, c, f, l, r, fl) in [(0.0, cut, f, 1u16, 2u16, fl), (a, 0.0, 0, 0, 0, 1), (b, 0.0, 0, 0, 0, 1)] { v.extend(f64::to_le_bytes(y)); v.extend(f64::to_le_bytes(c)); for x in [f, l, r, fl] { v.extend(x.to_le_bytes()); } } v };
    let mut h = serde_json::json!({"name": "t", "inputs": NAMES.iter().chain(&MORE).collect::<Vec<_>>(), "base": {"base": 1.0, "trees": 1, "nodes": 3}, "rec": {"base": 0.0, "trees": 1, "nodes": 3}, "line": {"m": [10.0, 2.0, 0.0, 0.0], "sd": [10.0, 1.0, 1.0, 2.0], "b": [0.5, 1.0, 0.0, 1.0, 1.0]}, "slot": 9}); edit(&mut h);
    let h = h.to_string(); let mut b = Model::MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h.as_bytes()); b.extend(tree(0, 10.0, 2.0, -2.0, 0)); b.extend(tree(NX as u16 + 1, 0.0, 5.0, 6.0, 2)); b
}
#[test]
fn bf_model_file_and_its_answer() {
    let b = file(|_| {}); let m = Model::from_bytes(&b, Some(&sha_hex(&b))).unwrap(); assert_eq!((m.trees(), m.slot), (2, 9)); let mut x = [0f32; NX];
    // score 20 m: (20 - 10) / 10 = 1; ln 20 weighs nothing; base 1 + 2 at an age of 10 or less; rec: SELLER's score is no number, goes left: 5 / 2; + 0.5
    x[0] = 10.0; assert_eq!(m.say(&x, 0.020, 0.1, 2), 0.5 + 1.0 + 3.0 + 2.5); x[0] = 11.0; assert_eq!(m.say(&x, 0.020, 0.1, 2), 0.5 + 1.0 - 1.0 + 2.5); assert_eq!(m.say(&x, 0.5, 0.1, 2), 0.5 + 11.0 - 1.0 + 2.5, "the score counts up to 120 m");
    let bad = |f: &dyn Fn(&mut serde_json::Value), w: &str| { let e = Model::from_bytes(&file(f), None).unwrap_err(); assert!(e.contains(w), "{e}"); };
    bad(&|h| { h["inputs"].as_array_mut().unwrap().swap(3, 4); }, "in their order"); bad(&|h| h["line"]["sd"][1] = 0.0.into(), "a spread of 0"); bad(&|h| h["line"]["b"] = serde_json::json!([1.0]), "no 5 numbers"); bad(&|h| h["rec"]["trees"] = 0.into(), "0 trees"); bad(&|h| { h.as_object_mut().unwrap().remove("base"); }, "no base");
    assert!(Model::from_bytes(&b, Some("aa")).unwrap_err().contains("wanted")); assert!(Model::from_bytes(&b[..b.len() - 3], None).unwrap_err().contains("too early")); let mut c = b.clone(); c.push(0); assert!(Model::from_bytes(&c, None).unwrap_err().contains("left over"));
    // a branch that points back would never end: refused
    let n = b.len(); let mut c = b.clone(); c[n - 72 + 18] = 0; assert!(Model::from_bytes(&c, None).unwrap_err().contains("damaged"));
}
#[test]
fn bf_a_long_run_forgets_a_quarter_a_day() {
    let mut t = T1::new(Start { slot: 900, forgot: 900, ..Default::default() }); t.c.every = 1_000; t.tx(1_000, 5, 2, 5.0); t.c.tries_n(1_000, 9, 77, 1); t.to(1_023); let i = t.c.wx[&g(2)] as usize; assert_eq!(t.c.w[i][0], 1.0);
    t.to(2_048); let i = t.c.wx[&g(2)] as usize; assert_eq!((t.c.w[i][0], t.c.forgot), (0.75, 2_048), "looked at every 1,024 slots"); let r = Start::from_bytes(&t.c.save_now(), None).unwrap(); assert_eq!(r.slot, 2_048); assert_eq!((r.forgot, r.w[0][0] == 0.75 || r.w[1][0] == 0.75), (2_048, true));
}
