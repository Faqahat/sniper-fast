// dip68 CROWDEXIT: the study's five fixtures (testdata/dip68/fixtures_bdeep.json = sniper-coordattack-1207/out/fixtures_bdeep.json)
use super::*;

fn pk58(s: &str) -> Pk { <[u8; 32]>::try_from(bs58::decode(s).into_vec().unwrap()).unwrap() }
fn raw(p: f64) -> u64 { (p / 100.0 * SUPPLY).round() as u64 }

#[test]
fn crowdexit_fixtures_from_the_study() {
    let fx: serde_json::Value = serde_json::from_str(include_str!("../testdata/dip68/fixtures_bdeep.json")).unwrap();
    let p = Params::default();
    let ours = [pk58("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x")];
    let mut seen = Vec::new();
    for f in fx.as_array().unwrap() {
        let mint = f["mint"].as_str().unwrap();
        let rows: Vec<(Pk, u64, u64, bool)> = f["set"].as_array().unwrap().iter()
            .map(|h| (pk58(h["w"].as_str().unwrap()), raw(h["sign_pct"].as_f64().unwrap()), raw(h["land_pct"].as_f64().unwrap()), h["below"].as_bool().unwrap())).collect();
        // the book at signing: the fixture's 8 band holders + holders the set must NOT take (>= 3%, the trigger, ours, under 0.5%)
        let k = |b: u8| { let mut x = [0xeeu8; 32]; x[0] = b; x };
        let trig = k(1);
        let mut book: Vec<(Pk, u64)> = rows.iter().map(|r| (r.0, r.1)).collect();
        book.push((k(2), raw(3.0)));
        book.push((k(3), raw(12.5)));
        book.push((trig, raw(2.9)));
        book.push((ours[0], raw(2.95)));
        book.push((k(4), raw(0.4999)));
        book.reverse();
        let set = select(&book, &ours, Some(&trig), &p);
        assert_eq!(set.iter().map(|m| m.0).collect::<Vec<_>>(), rows.iter().map(|r| r.0).collect::<Vec<_>>(), "{mint}: the set = the study's top 8 band holders in order");
        let land = |w: &Pk| rows.iter().find(|r| r.0 == *w).map_or(0, |r| r.2);
        let (n, b, abort) = verdict(&set, land, &p);
        let want_b = rows.iter().filter(|r| r.3).count() as u32;
        assert_eq!((n, b), (8, want_b), "{mint}");
        assert_eq!(abort, f["expected"] == "abort", "{mint}");
        // each member's below = the study's
        for r in &rows { assert_eq!(below(r.1, r.2, p.floor), r.3, "{mint} {}", bs58::encode(r.0).into_string()); }
        seen.push((mint[..8].to_string(), abort, b));
    }
    seen.sort();
    assert_eq!(seen, vec![("28Ziu137".into(), true, 3), ("2kaEQASW".into(), false, 0), ("6jM9wUP6".into(), true, 3), ("9de5C3eg".into(), true, 3), ("HxV65vnh".into(), true, 3)]);
    // 28Ziu137: the three below are FBqH63Jv, DzXGF2Lf, 53cRXEoE (SPEC)
    let f = fx.as_array().unwrap().iter().find(|f| f["mint"].as_str().unwrap().starts_with("28Ziu137")).unwrap();
    let mut b: Vec<String> = f["set"].as_array().unwrap().iter().filter(|h| (h["land_pct"].as_f64().unwrap()) < 0.9 * h["sign_pct"].as_f64().unwrap()).map(|h| h["w"].as_str().unwrap()[..8].to_string()).collect();
    b.sort();
    assert_eq!(b, vec!["53cRXEoE", "DzXGF2Lf", "FBqH63Jv"]);
}

#[test]
fn crowdexit_select_band_k_floor() {
    let w = |b: u8| { let mut k = [0u8; 32]; k[0] = b; k };
    let p = Params::default();
    // 10 band holders: the top 8 by balance (ties by key)
    let book: Vec<(Pk, u64)> = (1..=10u8).map(|i| (w(i), raw(0.5 + i as f64 * 0.2))).chain([(w(11), raw(0.6))]).collect();
    let s = select(&book, &[], None, &p);
    assert_eq!(s.len(), 8);
    assert_eq!(s[0].0, w(10));
    assert!(s.iter().all(|m| m.0 != w(1) && m.0 != w(2)), "the two smallest left out");
    // the band's edges: 0.5 in, 3.0 out
    let e = select(&[(w(1), raw(0.5)), (w(2), raw(3.0)), (w(3), raw(2.9999))], &[], None, &p);
    assert_eq!(e.iter().map(|m| m.0).collect::<Vec<_>>(), vec![w(3), w(1)]);
    // ties by key
    let t = select(&[(w(9), raw(1.0)), (w(4), raw(1.0))], &[], None, &p);
    assert_eq!(t[0].0, w(4));
    // k: 2 below of 3 passes, 3 aborts; can_fail needs k members
    let set = vec![(w(1), 100 * UNIT), (w(2), 100 * UNIT), (w(3), 100 * UNIT)];
    assert_eq!(verdict(&set, |x| if *x == w(3) { 100 * UNIT } else { 0 }, &p), (3, 2, false));
    assert_eq!(verdict(&set, |_| 0, &p), (3, 3, true));
    assert!(can_fail(&set, &p) && !can_fail(&set[..2], &p));
    // the floor: exactly 90% is not below; one raw unit under is
    assert!(!below(1_000_000, 900_000, 0.9) && below(1_000_000, 899_999, 0.9));
    assert_eq!(floor_tokens(10_000_000 * UNIT + 999_999, 0.9), 9_000_000);
    assert_eq!(max_viol(3), 2);
    assert_eq!(set_json(&set[..1], |_| 50 * UNIT)[0][1].as_f64(), Some(0.0));
}
