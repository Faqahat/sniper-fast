// dip123 engine tests, THE NOTES' SIDE of SELLER 3's price limit ("sl3_limit_x", "sl3_limit_split"; ps118_sl3.rs, src/seller3.rs): keys, the split beside the send plan's windows, one factor from the pick to its paper result
use super::*;
use arbx::seller3::{split_new, SPLIT_SLOTS};
fn p(s: &str, k: &Keys2) -> super::super::super::ps111_keys::Ctl2 { ctl_parse(format!("{{\"sl2\": \"log\", \"sl3_mode\": \"log\"{s}}}").as_bytes(), k, 1_000_000_000).unwrap() }
fn lk(k: &Keys2) -> (f64, bool) { (k.s3.limit_x, k.s3.limit_half) }

/// THE KEYS: absent = 1.5 in every slot and no word in the state; 1.0 to 1.5 and off | half; anything else is refused aloud and what is in force stays
#[test]
fn dip123_keys() {
    let d = Keys2::default(); let c = p("", &d); assert!(c.errs.is_empty() && lk(&c.k) == (1.5, false) && c.k.state().iter().all(|x| !x.0.starts_with("sl3_limit")) && c.k.s3.lx_words().is_empty() && c.k.s3.lx(5) == Lx { x: 1.5, side: None });
    for (v, x) in [("1.0", 1.0), ("1", 1.0), ("1.275", 1.275), ("1.5", 1.5)] { let c = p(&format!(", \"sl3_limit_x\": {v}"), &d); assert!(c.errs.is_empty() && lk(&c.k) == (x, false), "{v}"); }
    let on = p(r#", "sl3_limit_x": 1.275, "sl3_limit_split": "half""#, &d); assert!(on.errs.is_empty() && lk(&on.k) == (1.275, true));
    assert_eq!(on.k.state().into_iter().filter(|x| x.0.starts_with("sl3_limit")).collect::<Vec<_>>(), [("sl3_limit_x", serde_json::json!(1.275)), ("sl3_limit_split", serde_json::json!("half"))]); let w = on.k.s3.lx_words(); assert!(w.contains("1.275") && w.contains("HALF") && w.contains("1.5 in the other half"), "{w}");
    for v in ["0.999", "1.5001", "0", "-1.2", "1e9", "\"1.275\"", "true", "[1.2]", "\"off\"", "127.5"] { for (k, was) in [(&d, (1.5, false)), (&on.k, (1.275, false))] { let c = p(&format!(", \"sl3_limit_x\": {v}"), k); assert!(c.errs.len() == 1 && c.errs[0].0 == "sl3_limit_x" && c.errs[0].1.contains("1..1.5") && lk(&c.k) == was && c.k.s3.on, "{v}: {:?} {:?}", c.errs, lk(&c.k)); } }
    for v in ["\"odd\"", "\"on\"", "true", "0.5", "\"Half\""] { for (k, was) in [(&d, (1.5, false)), (&on.k, (1.5, true))] { let c = p(&format!(", \"sl3_limit_split\": {v}"), k); assert!(c.errs.len() == 1 && c.errs[0].0 == "sl3_limit_split" && c.errs[0].1.contains("off | half") && lk(&c.k) == was, "{v}: {:?}", c.errs); } }
    // a name that is close to one is not passed over; out of the file: today's again
    let c = p(r#", "sl3_limit": 1.2"#, &d); assert!(c.errs.len() == 1 && c.errs[0].1.contains("unknown sl3 key") && lk(&c.k) == (1.5, false)); assert_eq!(lk(&p("", &on.k).k), (1.5, false));
    // THE ENGINE says a refusal, and its state keeps the old number
    let (mut e, rx) = t2::engine(&[]); let a = |e: &mut PsLive, s: &str| { let k = e.sl2.k.clone(); e.sl2_apply(ctl_parse(s.as_bytes(), &k, 1_000_000_000), "t"); };
    a(&mut e, r#"{"sl2": "log", "sl3_mode": "log", "sl3_limit_x": 1.275}"#); let r = t2::recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == true && r[0]["dip111"]["sl3_limit_x"] == 1.275, "{r:?}");
    a(&mut e, r#"{"sl2": "log", "sl3_mode": "log", "sl3_limit_x": 0.9}"#); let r = t2::recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && r[0]["key"] == "sl3_limit_x" && e.sl2.k.s3.limit_x == 1.275, "{r:?}");
}

/// THE SPLIT AND THE SEND PLAN'S ODD / EVEN WINDOWS: all four pairs equally often, whatever rhythm the windows' ids keep (the plan goes by a window's id, which grows by one a window of any arm). A plain
/// "every second block" would fall together with them in some rhythms: shown too
#[test]
fn dip123_the_split_beside_the_send_plans_windows() {
    use super::super::super::{ps125_sl3plan2::W, ps94_sp1::Ab};
    let (a, n) = (488_100_000u32, 1_600_000u32); // four to five days of slots
    let share = |ids: &mut dyn FnMut(u32) -> Option<u64>, side: &dyn Fn(u32) -> bool| { let mut c = [[0u32; 2]; 2]; for s in a..a + n { if let Some(w) = ids(s) { assert_eq!(Ab::Odd.of(w).1, W::Odd.of(w)); c[side(s) as usize][Ab::Odd.of(w).1 as usize] += 1; } } let t = c.iter().flatten().sum::<u32>() as f64; (t, c.map(|r| r.map(|x| x as f64 / t))) };
    let worst = |c: &[[f64; 2]; 2]| c.iter().flatten().map(|x| (x - 0.25).abs()).fold(0.0, f64::max); let (mut top, mut plain) = (0.0f64, 0.0f64);
    // one window every `k` slots
    for k in (1..=40).chain([48, 64, 96, 100, 127, 128, 129, 192, 255, 256, 257, 320, 384, 512, 640]) {
        let mut ids = |s: u32| (s % k == 0).then_some(s as u64 / k as u64); let (t, c) = share(&mut ids, &split_new); let w = worst(&c); top = top.max(w); assert!(w < 5.0 * (0.1875 / t).sqrt().max(0.0005), "a window every {k} slots: {c:?} of {t}");
        plain = plain.max(worst(&share(&mut ids, &|s| s / SPLIT_SLOTS & 1 == 0).1));
    }
    assert!(plain > 0.24, "the plain rule falls together with the ids in some rhythm: {plain}");
    // as in a run: several arms take ids, in no rhythm; ours are some of them
    let (mut x, mut id) = (7u64, 0u64); let mut r = move || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x }; let (t, c) = share(&mut |_| { let z = r(); if z % 5 == 0 { id += 1 + z / 5 % 3; (z / 15 % 4 == 0).then_some(id) } else { None } }, &split_new);
    assert!(t > 50_000.0 && worst(&c) < 0.01, "{c:?} of {t}"); eprintln!("split x odd / even windows: worst share off a quarter {:.4} over the rhythms, {:.4} in none ({t} windows); the plain rule {plain:.3}", top, worst(&c));
}

fn row(s: u32, i: u32, u: u8, a: f64, b: f64) -> G { G::Row(Row { slot: s, idx: i, mint: w(1), user: w(u), fee: 0, vsol: b as u64, vtok: (arbx::seller::KC / b) as u64, pre: a, std: true }) }
fn close(t: u32, v: Vec<P3>) -> G { G::Close(Box::new(Cl3 { t, lead: 0, picks: Some(v), left_out: 0, not_v3: None, t_slot: 1, ..Default::default() })) }
/// the test's model file with trees that LOOK AT THE LIMIT (input 80; over 0.105: 50, else 0): a factor that reached the forecast would show in f49, f98 and st1_v
fn looks_at_the_limit(slot: u32) -> Vec<u8> {
    let tree = { let mut v = 0u32.to_le_bytes().to_vec(); for (y, c, f, l, r, fl) in [(0.0f64, 0.105f64, NX as u16 + 2, 1u16, 2u16, 0u16), (0.0, 0.0, 0, 0, 0, 1), (50.0, 0.0, 0, 0, 0, 1)] { v.extend(y.to_le_bytes()); v.extend(c.to_le_bytes()); for z in [f, l, r, fl] { v.extend(z.to_le_bytes()); } } v };
    let put = |m: &[u8; 8], h: serde_json::Value, b: Vec<u8>| { let h = h.to_string(); let mut o = m.to_vec(); o.extend((h.len() as u32).to_le_bytes()); o.extend(h.as_bytes()); o.extend(b); o }; let one = serde_json::json!({"base": 0.0, "trees": 1, "nodes": 3});
    let st1 = put(&arbx::buyers::Model::MAGIC, serde_json::json!({"name": "s1", "inputs": arbx::buyers::NAMES.iter().chain(&arbx::buyers::MORE).collect::<Vec<_>>(), "base": one, "rec": one, "line": {"m": vec![0.0; 4], "sd": vec![1.0; 4], "b": [3.0, 1.0, 1.0, 1.0, 0.0]}, "slot": slot}), tree.repeat(2));
    let l = |x: f64| { let mut v = vec![1.0; 10]; v[0] = x; v[1] = 0.0; v[2] = 0.0; v };
    put(&Model3::MAGIC, serde_json::json!({"name": "t3l", "inputs": arbx::buyers::NAMES.iter().chain(&arbx::seller3::MORE3).collect::<Vec<_>>(), "targets": arbx::seller3::TARGETS, "forests": vec![one; 12], "line": {"m": vec![0.0; 9], "sd": vec![1.0; 9], "c49": l(1.0), "c98": l(3.0)}, "st1_bytes": st1.len(), "st1_sha256": sha(&st1), "slot": slot, "upto": "test"}), [tree.repeat(12), st1].concat())
}
/// one coin: holder 2 buys from 37.5 to 40 SOL, is V3's pick for slot `s` at a limit of 10 %, and sells all of it in `s`: a fall of 12.1 %. `turn`: the keys that come when the pick is made (slot s - 1 begins).
/// -> the records (clock off), the yes-list
fn one(f: &t2::Files, s: u32, keys0: &str, turn: Option<&str>) -> (Vec<serde_json::Value>, Vec<Yes3>, serde_json::Value) {
    let ks = { let k = keys(f, 1.0, 3.0, s - 1_000); let (p, h) = f.put("l.sl3m", &looks_at_the_limit(s - 1_000)); let mut j: serde_json::Value = serde_json::from_str(&format!("{{{k}}}")).unwrap(); j["sl3_model"] = p.into(); j["sl3_model_sha256"] = h.into(); let t = j.to_string(); t[1..t.len() - 1].to_string() };
    let get = |more: &str| ctl_parse(format!("{{\"sl2\": \"log\", {ks}{more}}}").as_bytes(), &Keys2::default(), 1_000_000_000).map(|c| { assert!(c.errs.is_empty(), "{:?}", c.errs); c.k.s3 }).unwrap();
    let (tx, rx) = crossbeam_channel::unbounded(); let sh: Arc<Sh3> = Default::default(); sh.want.store(true, Ordering::Relaxed); let mut z = Ker3::new(get(keys0), vec![], tx, sh.clone());
    let pick = P3 { mint: w(1), holder: w(2), m8: arbx::seller::id8(&w(1)), g8: arbx::seller::id8(&w(2)), sc: 0.02, limit: 0.1, real: Some((w(3), 7)), v: 40e9 };
    z.msg(row(s - 9, 1, 5, 30e9, 37.5e9)); z.msg(row(s - 8, 1, 2, 37.5e9, 40e9)); for t in s - 9..s - 2 { z.msg(close(t, vec![])); } z.msg(close(s - 2, vec![pick]));
    if let Some(k) = turn { z.msg(G::Set(Box::new(get(k)))); }
    sh.launch.answer(|_| None); z.msg(row(s - 1, 900, 6, 40e9, 40.001e9)); z.msg(close(s - 1, vec![])); z.msg(row(s, 60, 2, 40.001e9, 37.501e9)); z.msg(row(s, 999, 6, 37.501e9, 42e9)); for t in s..=s + 30 { z.msg(row(t, 999, 7, 42e9, 42e9)); z.msg(close(t, vec![])); }
    let j = z.json(); drop(z); let r = rx.try_iter().filter_map(|o| if let Out::Rec(mut r) = o { r.as_object_mut().unwrap().remove("t"); Some(r) } else { None }).filter(|r| ["sl3_pick", "sl3_settled"].iter().any(|e| r["ev"] == *e)).collect();
    let y = sh.yes.lock().unwrap().iter().flat_map(|x| x.1.clone()).collect(); (r, y, j)
}
fn but(r: &serde_json::Value, k: &[&str]) -> serde_json::Value { let mut r = r.clone(); for k in k { r.as_object_mut().unwrap().remove(*k); } r }

/// ONE FACTOR FROM THE PICK TO ITS PAPER RESULT: the price for the sender, the note and the paper check all take the key's, or all 1.5; the forecast, the score and V3's limit stay the same; a pick made before a
/// key changed keeps its factor. (The slots stand at the end of a block: the next slot is on the other side, and the LANDING slot decides)
#[test]
fn dip123_one_factor_from_the_pick_to_its_result() {
    let f = files("lx"); let sn = (1_000_000..).find(|s| split_new(*s) && !split_new(*s + 1)).unwrap(); let so = (1_000_000..).find(|s| !split_new(*s) && split_new(*s + 1)).unwrap();
    const N: [&str; 2] = ["limit_x", "limit_side"]; let (all, half) = (r#", "sl3_limit_x": 1.1"#, r#", "sl3_limit_x": 1.1, "sl3_limit_split": "half""#);
    for s in [sn, so] {
        // today: 15 % are asked for, he falls by 12.1 %: no buy; not a word of the new parts
        let (a, ya, ja) = one(&f, s, "", None); assert!(a.len() == 1 && a[0]["ev"] == "sl3_pick" && a[0]["limit"] == 0.1 && a[0]["limit_used"] == 0.15 && N.iter().all(|k| a[0].get(k).is_none()), "{a:?}"); assert!(["f49", "f98", "st1_v"].iter().all(|k| a[0][*k].as_f64().unwrap() < 20.0), "the forecast saw V3's limit, 0.1, without any factor: {}", a[0]); assert!(ya.len() == 1 && ya[0].limit == 0.1 * 1.5 && ya[0].lx == Lx { x: 1.5, side: None }); assert_eq!((&ja["opened"], &ja["not_priced"]), (&0.into(), &0.into()));
        for (k, x, side) in [(all, 1.1, "all"), (half, if s == sn { 1.1 } else { 1.5 }, if s == sn { "new" } else { "old" })] {
            let (b, yb, jb) = one(&f, s, k, None); let open = x < 1.2; assert_eq!((b.len(), jb["opened"].as_u64()), (1 + open as usize, Some(open as u64)), "{k} {side}: {b:?}");
            for r in &b { assert!(r["limit_x"] == x && r["limit_side"] == side && (r["limit_used"].as_f64().unwrap() - 0.1 * x).abs() < 1e-9, "{r}"); } if open { assert!(b[1]["ev"] == "sl3_settled" && b[1]["all"]["chance"].as_f64() > Some(0.3) && b[1]["all"]["bought_in"].as_u64() > Some(0), "{}", b[1]); }
            assert!(yb.len() == 1 && yb[0].limit == 0.1 * x && yb[0].lx == Lx { x, side: Some(side) }, "the price for the sender takes the same one");
            // all else the same: forecasts, score, V3's limit, size; the same holder, slot, price
            assert_eq!(but(&a[0], &["limit_used"]), but(&b[0], &["limit_used", N[0], N[1]])); assert_eq!(Yes3 { limit: ya[0].limit, lx: ya[0].lx, ..yb[0] }, ya[0]);
            // THE KEY COMES OR GOES BEHIND THE PICK: nothing of it changes, 29 slots later neither
            assert_eq!(one(&f, s, "", Some(k)).0, a, "came late"); let (c, yc, _) = one(&f, s, k, Some("")); assert_eq!((c, yc), (b, yb), "went late");
        }
        // the number changed in mid run: the old pick has the old one
        assert_eq!(one(&f, s, all, Some(r#", "sl3_limit_x": 1.4"#)).0, one(&f, s, all, None).0);
    }
}
/// THE WHOLE WAY through SELLER2's thread: SELLER2's records and offers are the same with and without the keys; SELLER 3's picks too but for the price asked for; with "half" both sides come by the slot
#[test]
fn dip123_beside_seller2() {
    let f = files("lxw"); let k = keys(&f, 1.0, 3.0, 999_000); let (a, ja, ga) = run(&f, &k, None, 1_000_110); let strip = |c: &t2::K, ev: &str| c.of(ev).into_iter().map(|r| but(r, &["t", "limit_used", "limit_x", "limit_side"])).collect::<Vec<_>>(); assert!(a.of("sl3_pick").iter().all(|r| r.get("limit_x").is_none()));
    for more in [r#""sl3_limit_x": 1.0"#, r#""sl3_limit_x": 1.275, "sl3_limit_split": "half""#] {
        let (b, jb, gb) = run(&f, &format!("{k}, {more}"), None, 1_000_110); assert_eq!(ga, gb); assert_eq!(own(&a), own(&b)); assert!(ja["picks"] == jb["picks"] && ja["paper"] == jb["paper"]); assert_eq!(strip(&a, "sl3_pick"), strip(&b, "sl3_pick")); assert!(jb["sl3"]["opened"].as_u64() >= ja["sl3"]["opened"].as_u64());
        for r in b.of("sl3_pick").iter().chain(&b.of("sl3_settled")) { let s = r["slot"].as_u64().unwrap() as u32; let (x, side) = if !more.contains("half") { (1.0, "all") } else if split_new(s) { (1.275, "new") } else { (1.5, "old") }; assert!(r["limit_x"] == x && r["limit_side"] == side && (r["limit_used"].as_f64().unwrap() - x * r["limit"].as_f64().unwrap()).abs() < 1e-6, "{r}"); }
    }
}
