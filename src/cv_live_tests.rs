// dip122: the pure parts of CV live. Every number here is made up but the pool's account (a real one of 6 Dec 2026, testdata/dip67).
use super::*;
use crate::gd::PoolSt;
const W: Pk = [7; 32];
fn m(n: u8) -> Pk { [n; 32] }
fn file(tag: &str) -> String { let d = std::env::temp_dir().join(format!("cvbook-{tag}-{}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); let p = d.join("x.cvbook"); let _ = std::fs::remove_file(&p); p.to_str().unwrap().to_string() }
fn bag(n: u64, pool: bool) -> BagF { BagF { n, mint: m(n as u8), in_pool: pool, size: 500_000_000, dl: 102, slot: 100, creator: m(0xC), bb: m(0xB), fill: None, tokens: 0, sol: 0, cost: 0, pool: pool.then_some(PoolI { pool: m(0xA0), creator: m(0xA1), prog: m(0xA2), fee_to: m(0) }), first: None, exit: None } }
fn j(s: &str) -> serde_json::Value { serde_json::from_str(s).unwrap() }

#[test]
fn cvlive_where_a_sale_goes() {
    // on the curve while it is not full; full: waits, whatever the time
    assert_eq!(way(false, 80.0, None, 500, false), Way::Curve); assert_eq!(way(false, V_FULL, None, 500, false), Way::Curve, "114.5 itself is not full"); assert_eq!(way(false, V_FULL + 0.01, None, 500, false), Way::Wait); assert_eq!(way(false, 115.0, None, 9_999, true), Way::Wait, "nobody can sell on a full curve, also at the run's end");
    // decided while the curve was full: 15 slots from the pool's first trade on
    assert_eq!(way(false, 115.0, Some(1_000), 1_000, false), Way::Wait); assert_eq!(way(false, 115.0, Some(1_000), 1_014, false), Way::Wait); assert_eq!(way(false, 115.0, Some(1_000), 1_015, false), Way::Pool);
    // decided behind a pool trade, or everything must go: at once
    assert_eq!(way(true, 90.0, Some(1_000), 1_000, false), Way::Pool); assert_eq!(way(false, 115.0, Some(1_000), 1_000, true), Way::Pool);
}
#[test]
fn cvlive_the_fewest_tokens() {
    let (v, t) = (60_000_000_000u64, 536_500_000_000_000u64); let s = 500_000_000; let now = curve_out(v as f64, t as f64, s, 125);
    // off: the bound of 3 x the price, never looser than where V + size reaches 114.9
    let off = least_curve(v, t, s, 125, None).unwrap() as f64; let r = 3f64.sqrt(); let want = curve_out(v as f64 * r, t as f64 / r, s, 125); assert!((off / want - 1.0).abs() < 1e-5 && off < now / 2.9, "{off} {want} {now}");
    let near = least_curve(112_000_000_000, 287_000_000_000_000, s, 125, None).unwrap() as f64; let vs = 114.4e9; let at = curve_out(vs, 112e9 * 287e12 / vs, s, 125); assert!((near / at - 1.0).abs() < 1e-5, "the frozen rule: no buy where V + .5 is over 114.9"); assert_eq!(least_curve(114_500_000_000, 280_000_000_000_000, s, 125, None), None);
    // a cap of 5 %: fewer tokens than at 1.05 x the price are refused, and the price at the trigger itself passes
    let c = least_curve(v, t, s, 125, Some(1.05)).unwrap() as f64; let r = 1.05f64.sqrt(); assert!((c / curve_out(v as f64 * r, t as f64 / r, s, 125) - 1.0).abs() < 1e-5 && c < now && c > now / 1.06); assert!(c > off); assert_eq!(least_curve(0, t, s, 125, None), None); assert_eq!(least_curve(v, t, 0, 125, None), None);
    let st = PoolSt { base: 200_000_000_000_000, quote: 84_000_000_000, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 }; let now = st.buy_out(s).unwrap(); let off = least_pool(&st, s, None).unwrap(); let c = least_pool(&st, s, Some(1.02)).unwrap(); assert!(off < c && c < now && (now as f64 / off as f64) > 2.9 && (now as f64 / c as f64) < 1.021); assert_eq!(least_pool(&PoolSt::default(), s, None), None);
}
#[test]
fn cvlive_the_bags_file() {
    let p = file("a"); assert!(Book::look(&p).unwrap().is_none()); let mut b = Book::open(&p, &W, 50).unwrap(); assert_eq!((b.c.starts, b.bags.len()), (1, 0));
    // three buys: one fills, one fails on chain, one is on its way when the engine dies
    b.buy(&bag(1, false), 60); b.buy(&bag(2, true), 61); b.step(j(r#"{"e": "fill", "n": 1, "slot": 101, "idx": 40, "tokens": 777, "sol": 499000000, "cost": 503574080, "t": 62}"#)); b.step(j(r#"{"e": "nofill", "n": 2, "fee": 505000}"#)); b.buy(&bag(3, false), 63); b.pool(1, &PoolI { pool: m(0xA0), creator: m(0xA1), prog: m(0xA2), fee_to: m(0xA3) }, Some(140)); b.step(j(r#"{"e": "exit", "n": 1, "why": "forecast", "slot": 150, "behind_pool": true}"#)); assert!(b.err.is_none()); let (c, bags) = (b.c.clone(), b.bags.clone()); drop(b);
    let b = Book::open(&p, &W, 70).unwrap(); assert_eq!(b.bags, bags, "every bag as it was, to the last field"); assert_eq!((b.c.starts, b.c.buys, b.c.fills, b.c.fees, b.c.net, b.c.last_n), (2, 3, 1, 505_000, -505_000, 3)); assert_eq!(b.c.day, c.day); assert!(!b.torn && b.damaged == 0);
    let x = &b.bags[&1]; assert_eq!((x.fill, x.tokens, x.cost, x.first, x.exit.clone()), (Some((101, 40)), 777, 503_574_080, Some(140), Some(("forecast".into(), 150, true)))); assert_eq!(x.pool.unwrap().fee_to, m(0xA3)); assert_eq!(b.bags[&3].fill, None, "a buy that was on its way is not forgotten"); drop(b);
    // the buys of a day: 24 rolling hours over every start
    let mut b = Book::open(&p, &W, 80).unwrap(); assert_eq!((b.c.day(100), b.c.day(62 + DAY_S - 1), b.c.day(62 + DAY_S)), (1, 1, 0)); b.step(j(r#"{"e": "sold", "n": 1, "net": 12000000}"#)); assert_eq!(b.c.net, 12_000_000 - 505_000); b.step(j(r#"{"e": "money", "net": -5000}"#)); b.step(j(r#"{"e": "fee", "fee": 7}"#)); assert_eq!((b.c.net, b.c.fees, b.c.lost()), (11_489_993, 505_007, -11_489_993)); drop(b);
    // another wallet's file is not taken
    assert!(Book::open(&p, &m(9), 90).err().unwrap().contains("another wallet"));
    // a last line cut off while it was written: left out and said; the file goes on behind the last whole line
    let whole = std::fs::read(&p).unwrap(); let n = Book::read(&whole).c.clone(); std::fs::write(&p, [&whole[..], br#"{"e":"buy","n":9,"mint":"#].concat()).unwrap(); let b = Book::open(&p, &W, 95).unwrap(); assert!(b.torn && b.damaged == 0 && !b.bags.contains_key(&9)); assert_eq!(b.c.net, n.net); drop(b); let b = Book::look(&p).unwrap().unwrap(); assert!(!b.torn && b.damaged == 0, "nothing of the cut line stands in it any more"); assert_eq!(b.c.starts, 4, "the other wallet wrote nothing");
    // a damaged line in the middle: counted (no live), and the bags that can be read are still there
    let t = String::from_utf8(std::fs::read(&p).unwrap()).unwrap(); let t2 = t.replacen("\"tokens\":777", "\"tokens\":778", 1); assert_ne!(t, t2); let b = Book::read(t2.as_bytes()); assert!(b.damaged >= 1); assert!(b.bags.contains_key(&3)); assert!(Book::read(b"rubbish\n").damaged == 1); assert_eq!(Book::read(b"").damaged, 0);
}
#[test]
fn cvlive_what_accounts_say() {
    use base64::Engine as _; let f: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip67/pool_fixture.json")).unwrap()).unwrap(); let d = base64::engine::general_purpose::STANDARD.decode(f["accounts"]["A9WLF4eLopk5Cv9P41LgcrznMEgHKqicbsBiTSgyHPXt"].as_str().unwrap()).unwrap();
    let (mint, creator, vq) = pool_account(&d).unwrap(); let pk = crate::tx::pk; let want = pk(f["mint"].as_str().unwrap()); assert_eq!(mint, want); assert_eq!(crate::gd::canonical_pool(&want), pk("A9WLF4eLopk5Cv9P41LgcrznMEgHKqicbsBiTSgyHPXt"), "the pool's address follows from the coin"); assert!((17_000_000_000..18_000_000_000).contains(&vq), "{vq}");
    // the same creator as the pool's own opening event names
    let c = f["create_pool"]["logs"].as_array().unwrap().iter().filter_map(|l| l.as_str().and_then(|l| l.strip_prefix("Program data: ")).and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())).find_map(|r| match crate::gd::decode(&r) { Some(crate::gd::Ev::Create(c)) => Some(c), _ => None }); if let Some(c) = c { assert_eq!((c.base_mint, c.coin_creator), (mint, creator)); }
    let mut a = vec![0u8; 151]; a[8..16].copy_from_slice(&5u64.to_le_bytes()); a[16..24].copy_from_slice(&6u64.to_le_bytes()); assert_eq!(curve_account(&a), Some((6, 5, false))); a[48] = 1; assert_eq!(curve_account(&a), Some((6, 5, true))); assert_eq!(curve_account(&a[..20]), None); let mut t = vec![0u8; 170]; t[64..72].copy_from_slice(&9u64.to_le_bytes()); assert_eq!((token_account(&t), token_account(&t[..60])), (Some(9), None));
}
