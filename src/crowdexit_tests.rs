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

// =====================================================================================================================
// dip79 CROWDEXIT2: the wide set's composition (BASE / FILL / RECENT) and the two thresholds
// =====================================================================================================================

#[test]
fn crowdexit2_wide_set_parts_and_order() {
    let w = |b: u8| { let mut k = [0u8; 32]; k[0] = b; k };
    // 20 band holders 0.30 .. 2.20 % (wallet i holds 0.2 + 0.1 i), a 5% whale, the trigger 2.5%, ours 1%
    let trig = w(200);
    let ours = [w(201)];
    let mut book: Vec<(Pk, u64)> = (1..=20u8).map(|i| (w(i), raw(0.2 + 0.1 * i as f64))).collect();
    book.extend([(w(100), raw(5.0)), (trig, raw(2.5)), (ours[0], raw(1.0)), (w(101), raw(0.25)), (w(102), raw(0.21)), (w(103), raw(0.1))]);
    let cx = Params::default();
    // THE DEFAULT (base "band", no recent, no group A) = the 16 biggest of 0.3 .. 3.0 %: exactly `select` with the wide params
    let d = Wide::default();
    let s = select_wide(&book, &ours, Some(&trig), &cx, &d, |_| 0);
    assert_eq!(s.m, select(&book, &ours, Some(&trig), &Params::wide()));
    assert_eq!((s.m.len(), s.parts), (16, [0, 16, 0]));
    assert_eq!(s.m[0].0, w(20));
    assert!(s.m.iter().all(|m| m.0 != trig && m.0 != ours[0] && m.0 != w(100)), "the trigger, ours and the 5% whale are never members");
    assert_eq!(s.m.last().unwrap().0, w(5), "0.7%: the 16th biggest; 0.3 .. 0.6% are left out");
    // BASE "cx" + FILL to 16: today's 8 (the 8 biggest of 0.5 .. 3.0 %) FIRST, then the next 8 of 0.3 .. 3.0 %: the same 16 holders
    let e1 = Wide { base_cx: true, k_a: 3, n_a: 8, ..Wide::default() };
    let s2 = select_wide(&book, &ours, Some(&trig), &cx, &e1, |_| 0);
    assert_eq!(s2.parts, [8, 8, 0]);
    assert_eq!(&s2.m[..8], &select(&book, &ours, Some(&trig), &cx)[..], "group A = CROWDEXIT's own set, in its order");
    assert_eq!(s2.m, s.m, "with the default bands the 16 are the same wallets in the same order");
    // a different CROWDEXIT band: its set leads, the fill skips its members
    let cx2 = Params { n: 3, band: (0.3, 0.75), ..Params::default() };
    let s3 = select_wide(&book, &ours, Some(&trig), &cx2, &Wide { base_cx: true, p: Params { n: 6, ..Params::wide() }, ..Wide::default() }, |_| 0);
    assert_eq!(s3.m.iter().map(|m| m.0[0]).collect::<Vec<_>>(), vec![5, 4, 3, 20, 19, 18]);
    assert_eq!(s3.parts, [3, 3, 0]);
    // THE STUDY'S MIXED SET (6.4): today's 8 + the 4 most recent buyers of 0.2 .. 3.0 % not already in. Last buys: wallet i bought at
    // position 1000 - i (the SMALL wallets are the recent ones); 101 / 102 (0.25 / 0.21 %) bought last of all; 103 (0.1%) is out of the band
    let lb = |k: &Pk| match k[0] { 101 => 5_000, 102 => 4_000, 103 => 9_000, 100 => 8_000, i => 1_000 - i as u64 };
    let mix = Wide { base_cx: true, p: Params { n: 8, k: 3, ..Params::wide() }, recent: 4, recent_band: (0.2, 3.0), ..Wide::default() };
    let s4 = select_wide(&book, &ours, Some(&trig), &cx, &mix, lb);
    assert_eq!(s4.parts, [8, 0, 4]);
    assert_eq!(&s4.m[..8], &select(&book, &ours, Some(&trig), &cx)[..]);
    assert_eq!(s4.m[8..].iter().map(|m| m.0[0]).collect::<Vec<_>>(), vec![101, 102, 1, 2], "newest first; not the whale, not 103, not a member of the 8");
    // the study's own code on the same book (s23_guard12.py: a8 + [x for x in rec if x not in a8][:4])
    let mut sb: Vec<(Pk, u64)> = book.iter().filter(|(k, b)| !ours.contains(k) && *k != trig && pct(*b) >= 0.2 && pct(*b) < 3.0).copied().collect();
    sb.sort_by(|a, b| b.1.cmp(&a.1));
    let a8: Vec<Pk> = sb.iter().filter(|x| pct(x.1) >= 0.5).take(8).map(|x| x.0).collect();
    let mut rec = sb.clone();
    rec.sort_by(|a, b| lb(&b.0).cmp(&lb(&a.0)).then(b.1.cmp(&a.1)));
    let want: Vec<Pk> = a8.iter().copied().chain(rec.iter().map(|x| x.0).filter(|k| !a8.contains(k)).take(4)).collect();
    assert_eq!(s4.m.iter().map(|m| m.0).collect::<Vec<_>>(), want);
    // equal last buys (the same block position): the larger balance first, then the key; no known buy (0) ranks last
    let s5 = select_wide(&book, &ours, Some(&trig), &cx, &mix, |k| match k[0] { 1 | 2 | 3 => 77, 101 => 0, _ => 1 });
    assert_eq!(s5.m[8..11].iter().map(|m| m.0[0]).collect::<Vec<_>>(), vec![3, 2, 1]);
    assert_ne!(s5.m[11].0[0], 101, "a holder that never bought on the curve is the last choice");
    // never more than 16 members; the keys' own rules
    let big = Wide { p: Params { n: 16, ..Params::wide() }, recent: 8, ..Wide::default() };
    assert!(big.check().unwrap().contains("at most 16"));
    assert!(Wide { p: Params { n: 8, k: 13, ..Params::wide() }, recent: 4, ..Wide::default() }.check().unwrap().contains("crowdexit2_k 13"));
    assert!(Wide { k_a: 9, n_a: 8, ..Wide::default() }.check().unwrap().contains("k_a 9"));
    assert_eq!((Wide::default().check(), mix.check(), e1.check()), (None, None, None));
    assert_eq!((mix.max_members(), Params::wide().scan()), (12, 52));
}

#[test]
fn crowdexit2_two_thresholds() {
    let w = |b: u8| { let mut k = [0u8; 32]; k[0] = b; k };
    let set: Vec<Member> = (0..16u8).map(|i| (w(i), 100 * UNIT)).collect();
    let now = |sold: &'static [u8]| move |k: &Pk| if sold.contains(&k[0]) { 50 * UNIT } else { 100 * UNIT };
    // one threshold (k 4 of 16): the v0.4 check
    let one = Wide::default();
    assert_eq!(verdict_wide(&set, now(&[0, 1, 2]), &one), Verdict2 { n: 16, below: 3, n_a: 0, below_a: 0, would_abort: false, by: 0 });
    assert_eq!(verdict_wide(&set, now(&[0, 1, 2, 9]), &one), Verdict2 { n: 16, below: 4, n_a: 0, below_a: 0, would_abort: true, by: 2 });
    // two thresholds: 3 of the first 8 OR 4 of all 16
    let two = Wide { k_a: 3, n_a: 8, ..Wide::default() };
    assert_eq!(verdict_wide(&set, now(&[0, 1, 2]), &two), Verdict2 { n: 16, below: 3, n_a: 8, below_a: 3, would_abort: true, by: 1 }, "today's rule: kept");
    assert_eq!(verdict_wide(&set, now(&[0, 1, 8]), &two).would_abort, false, "2 of group A, 3 of all");
    assert_eq!(verdict_wide(&set, now(&[8, 9, 10, 11]), &two), Verdict2 { n: 16, below: 4, n_a: 8, below_a: 0, would_abort: true, by: 2 });
    assert_eq!(verdict_wide(&set, now(&[0, 1, 8, 9]), &two).by, 2);
    assert_eq!(verdict_wide(&set, now(&[0, 1, 2, 9, 10]), &two).by, 1, "both: group A is checked first");
    // a set no larger than group A: ONE threshold, the smaller of the two (3 of the 6 that are there)
    assert_eq!((group_a(6, &two), k_all(6, &two), group_a(9, &two), k_all(9, &two)), (None, 3, Some((8, 3)), 4));
    assert_eq!(verdict_wide(&set[..6], now(&[0, 1, 2]), &two), Verdict2 { n: 6, below: 3, n_a: 0, below_a: 0, would_abort: true, by: 2 });
    // can the list fail at all: one threshold needs k members; with a group A, k_a of its members are enough
    assert!(!can_fail_wide(3, &one) && can_fail_wide(4, &one));
    assert!(!can_fail_wide(2, &two) && can_fail_wide(3, &two) && can_fail_wide(9, &two));
    assert!(!verdict_wide(&[], |_| 0, &one).would_abort && !verdict_wide(&[], |_| 0, &two).would_abort);
}
