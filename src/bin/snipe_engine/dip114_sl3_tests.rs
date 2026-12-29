// dip114 engine tests: SELLER 3's NOTES (ps118_sl3.rs; the pure rule's own tests: src/seller3_tests.rs): keys, files, what it is told, its records, and the one way out of them (the sending part's own tests: dip114_sl3live_tests.rs)
use super::super::ps111_keys::{ctl_parse, Keys2};
use super::super::ps111_sl2::dip111_sl2_tests::{self as t2, Coin};
use super::super::ps55_mh1::{Kv, M3};
use super::*;
fn w(b: u8) -> Pk { t2::w(b) }
/// the slot in which the notes' thread dies (0: never)
pub static FAULT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn sha(b: &[u8]) -> String { arbx::seller::two::model::sha_hex(b) }
/// SELLER 3's file: twelve trees and two that say nothing; it says `f49` and `f98` of everybody, st1_V 3
fn model(f49: f64, f98: f64, slot: u32) -> Vec<u8> {
    let tree = { let mut v = 0u32.to_le_bytes().to_vec(); for (c, l, r, fl) in [(1.0f64, 1u16, 2u16, 0u16), (0.0, 0, 0, 1), (0.0, 0, 0, 1)] { v.extend(0f64.to_le_bytes()); v.extend(c.to_le_bytes()); for y in [0, l, r, fl] { v.extend(y.to_le_bytes()); } } v };
    let put = |m: &[u8; 8], h: serde_json::Value, b: Vec<u8>| { let h = h.to_string(); let mut o = m.to_vec(); o.extend((h.len() as u32).to_le_bytes()); o.extend(h.as_bytes()); o.extend(b); o }; let one = serde_json::json!({"base": 0.0, "trees": 1, "nodes": 3});
    let st1 = put(&arbx::buyers::Model::MAGIC, serde_json::json!({"name": "s1", "inputs": arbx::buyers::NAMES.iter().chain(&arbx::buyers::MORE).collect::<Vec<_>>(), "base": one, "rec": one, "line": {"m": vec![0.0; 4], "sd": vec![1.0; 4], "b": [3.0, 0.0, 0.0, 0.0, 0.0]}, "slot": slot}), tree.repeat(2));
    let l = |x: f64| { let mut v = vec![0.0; 10]; v[0] = x; v };
    put(&Model3::MAGIC, serde_json::json!({"name": "t3", "inputs": arbx::buyers::NAMES.iter().chain(&arbx::seller3::MORE3).collect::<Vec<_>>(), "targets": arbx::seller3::TARGETS, "forests": vec![one; 12], "line": {"m": vec![0.0; 9], "sd": vec![1.0; 9], "c49": l(f49), "c98": l(f98)}, "st1_bytes": st1.len(), "st1_sha256": sha(&st1), "slot": slot, "upto": "test"}), [tree.repeat(12), st1].concat())
}
fn files(tag: &str) -> t2::Files { let f = t2::files(tag); f.put("m12.sl2m", &t2::model12("P", [0.02, 0.03, 0.04, 0.05, 0.03, 0.09, 0.01, 0.02])); f.put("v3.json", t2::V3.as_bytes()); f }
/// the control keys of SELLER 3 with its two files
fn keys(f: &t2::Files, f49: f64, f98: f64, slot: u32) -> String {
    let ((pm, sm), (ps, ss)) = (f.put("a.sl3m", &model(f49, f98, slot)), f.put("a.bfs1", &Start { slot, forgot: slot, ..Default::default() }.to_bytes()));
    format!(r#""sl3_mode": "log", "sl3_model": "{pm}", "sl3_model_sha256": "{sm}", "sl3_state": "{ps}", "sl3_state_sha256": "{ss}""#)
}
#[test]
fn dip114_sl3_keys_and_live_is_refused() {
    let p = |s: &str, k: &Keys2| ctl_parse(s.as_bytes(), k, 1_000_000_000).unwrap(); let d = Keys2::default(); assert!(!d.s3.on && d.state().iter().all(|x| !x.0.starts_with("sl3")), "absent: nothing of it stands anywhere");
    let c = p(r#"{"sl2": "log", "sl3_mode": "log", "sl3_age_h": 30, "sl3_save": "/x"}"#, &d); assert!(c.errs.is_empty() && c.k.s3.on && c.k.s3.age_h == 30.0 && c.k.s3.save.as_deref() == Some("/x"), "{:?}", c.errs);
    assert_eq!(c.k.state().iter().filter(|x| x.0.starts_with("sl3")).map(|x| x.0).collect::<Vec<_>>(), ["sl3_mode", "sl3_age_h", "sl3_save"]);
    // LIVE, "on", anything else: refused aloud; what is in force stays: log stays log, off stays off
    for word in ["live", "on"] { let e = p(&format!(r#"{{"sl2": "live", "sl3_mode": "{word}"}}"#), &c.k); assert!(e.errs.len() == 1 && e.errs[0].0 == "sl3_mode" && e.errs[0].1.contains(if word == "live" { "cannot be live in this run" } else { "off | log | live" }) && e.k.s3.on && !e.k.s3.live, "{:?}", e.errs); let e = p(&format!(r#"{{"sl2": "log", "sl3_mode": "{word}"}}"#), &d); assert!(e.errs.len() == 1 && !e.k.s3.on && e.any); }
    let e = p(r#"{"sl2": "log", "sl3_mode": true, "sl3_size": 1, "sl3_age_h": 0, "sl3_model_sha256": "xy"}"#, &d); assert_eq!(e.errs.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["sl3_mode", "sl3_model_sha256", "sl3_age_h", "sl3_size"]); assert!(!e.k.s3.on && e.k.s3.age_h == 36.0);
    // it needs SELLER2; a file with SELLER 3's keys alone is answered, not passed over
    for s in [r#"{"sl3_mode": "log"}"#, r#"{"sl2": "off", "sl3_mode": "log"}"#] { let e = p(s, &d); assert!(e.any && e.errs.len() == 1 && e.errs[0].1.contains("need SELLER2") && !e.k.s3.on); } let e = p(r#"{"sl2": "yes", "sl3_mode": "log"}"#, &c.k); assert!(e.mode == Kv::Bad && e.errs.len() == 1 && e.k.s3.on, "SELLER2's mode stays, so does this"); assert!(p(r#"{"sl2": "live", "sl3_mode": "log"}"#, &d).errs.is_empty());
    assert_eq!(M3::Log.s(), "log"); let e = p(r#"{"sl2": "log"}"#, &c.k); assert!(!e.k.s3.on && e.k == d, "the keys are gone: off");
}
/// two coins, the sending part asking for SELLER2's offers; what came to it: (slot, coin, size, limit, share)
fn run(f: &t2::Files, more: &str, no: Option<Pk>, to: u32) -> (t2::K, serde_json::Value, Vec<String>) {
    let mut c = t2::K::new(&t2::keys_of(f, "m12.sl2m", "v3.json", more)); let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040), Coin::new(w(0x72), 1_000_006, 1_000_048)]; let mut got = Vec::new(); c.k.sh.want.store(true, Ordering::Release);
    for s in 1_000_000..=to { c.play(&mut coins, s, s); for a in [&c.k.sh.launch, &c.k.sh.s3.launch] { a.answer(|m| no.filter(|n| n == m).map(|_| "mayhem")); } for (v, _) in std::mem::take(&mut *c.k.sh.picks.lock().unwrap()) { got.extend(v.iter().map(|p| format!("{} {} {} {} {} {}", p.slot, p.mint[0], p.size, p.limit, p.share, p.score))); } c.k.sh.n_picks.store(0, Ordering::Release); }
    let j = c.k.finish(); c.pump(); (c, j, got)
}
/// SELLER2's own records (clock fields off), in order
fn own(c: &t2::K) -> Vec<String> { c.r.iter().filter(|r| !r["ev"].as_str().unwrap().starts_with("sl3") && r["ev"] != "sl2_status").map(|r| { let mut r = r.clone(); for k in ["t", "ms", "early_ms", "early_before_tries"] { r.as_object_mut().unwrap().remove(k); } r.to_string() }).collect() }
#[test]
fn dip114_sl3_notes_beside_seller2() {
    let f = files("sl3n"); let (a, ja, ga) = run(&f, "", None, 1_000_110); assert!(!ga.is_empty() && ja.get("sl3").is_none() && a.r.iter().all(|r| !r["ev"].as_str().unwrap().starts_with("sl3")) && a.l.iter().all(|l| !l.contains("SL3")));
    let (b, jb, gb) = run(&f, &keys(&f, 1.0, 3.0, 999_000), None, 1_000_110);
    // SELLER2: the same offers to the sending part, the same records, the same numbers
    assert_eq!(ga, gb); assert_eq!(own(&a), own(&b)); assert!(jb["picks"] == ja["picks"] && jb["paper"] == ja["paper"]);
    // ITS NOTES: V3's holders over 6 m, the limit as V3 has it and x 1.5, the larger size because its forecast is the larger one
    let z = &jb["sl3"]; let p = b.of("sl3_pick"); assert!(z["ready"] == true && z["notes_only"] == true && p.len() > 20 && z["picks"].as_u64() == Some(p.len() as u64) && z["at_098"] == z["picks"], "{z}");
    for r in &p { let l = r["limit"].as_f64().unwrap(); assert!(r["size"] == 0.98 && r["st1_v"] == 3.0 && r["f49"] == 1.0 && r["f98"] == 3.0 && r["score"].as_f64().unwrap() > 0.006 && (r["limit_used"].as_f64().unwrap() - 1.5 * l).abs() < 1e-6, "{r}"); }
    let s = b.of("sl3_settled"); assert!(!s.is_empty() && s.iter().all(|r| r["places"] == "MODELLED" && r["all"]["chance"].as_f64() >= r["left"]["chance"].as_f64() && r["all"]["normal"].as_f64() >= r["all"]["cautious"].as_f64()), "{s:?}");
    assert!(s.iter().any(|r| r["all"]["bought_in"].as_u64() > Some(0) && r["all"]["book_normal"].is_number()), "{s:?}"); assert!(s.iter().any(|r| r["left"]["chance_next_slot"].as_f64() > Some(0.0) || r["all"]["chance_next_slot"].as_f64() > Some(0.0)), "a try that lands one slot late can buy");
    for n in SETS { let m = &z[n]; assert!(m["buys"].as_f64() > Some(0.0) && m["try_fees"].as_f64() > Some(0.0) && m["tried"].as_f64() > m["buys"].as_f64() && m["normal"].as_f64() >= m["normal_without_5_best"].as_f64().map(|x| x - 1e9) && m["cautious_low"].as_f64() <= m["cautious"].as_f64(), "{m}"); } assert!(z["left"]["try_fees"].as_f64() < z["all"]["try_fees"].as_f64());
    assert!(b.n("sl3_end") == 1 && b.l.iter().any(|l| l.contains("model t3")) && b.of("sl3_status").len() == 0 || b.n("sl3_status") > 0);
    // the smaller size; under the bar: no pick
    let (c, j, g) = run(&f, &keys(&f, 2.1, 1.0, 999_000), None, 1_000_110); assert!(g == ga && c.of("sl3_pick").iter().all(|r| r["size"] == 0.49) && j["sl3"]["at_098"] == 0 && c.n("sl3_pick") == p.len()); let (c, j, g) = run(&f, &keys(&f, 2.0, 1.0, 999_000), None, 1_000_110); assert!(g == ga && c.n("sl3_pick") == 0 && j["sl3"]["asked"].as_u64() > Some(20));
    // whatever the control file makes of SELLER2's rule, SELLER 3's list is the same one
    for more in [r#""sl2_bar": 0.03"#, r#""sl2_limit": 0.05"#, r#""sl2_cut": 0.9"#, r#""sl2_size_max": 0.2"#, r#""sl2_bar": 0, "sl2_share": 0.5"#] { let (c, _, _) = run(&f, &format!("{more}, {}", keys(&f, 1.0, 3.0, 999_000)), None, 1_000_060); let q: Vec<_> = c.of("sl3_pick").iter().map(|r| (r["slot"].clone(), r["mint"].clone(), r["limit"].clone(), r["score"].clone())).collect();
        let q0: Vec<_> = p.iter().filter(|r| r["slot"].as_u64() <= Some(1_000_062)).map(|r| (r["slot"].clone(), r["mint"].clone(), r["limit"].clone(), r["score"].clone())).collect(); assert_eq!(q, q0, "{more}"); }
    // A REFUSED LAUNCH: a pick, never a buy
    let (c, j, _) = run(&f, &keys(&f, 1.0, 3.0, 999_000), Some(w(0x71)), 1_000_110); assert!(j["sl3"]["launch_refused"].as_u64() > Some(0) && c.of("sl3_settled").iter().all(|r| r["mint"] != b58(&w(0x71))) && c.of("sl3_pick").iter().any(|r| r["mint"] == b58(&w(0x71))));
}
#[test]
fn dip114_sl3_fails_closed() {
    let f = files("sl3c"); let good = keys(&f, 1.0, 3.0, 999_000); let (_, _, ga) = run(&f, "", None, 1_000_060);
    let no = |more: &str, table: &str, what: &str, word: &str| { let mut c = t2::K::new(&t2::keys_of(&f, if table == "small.json" { "a.sl2m" } else { "m12.sl2m" }, table, more)); let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040)]; for s in 1_000_000..=1_000_060 { c.play(&mut coins, s, s); } let j = c.k.finish(); c.pump();
        let e = c.of("sl3_file").into_iter().filter(|r| r["ok"] == false && r["what"] == what && r["err"].as_str().unwrap().contains(word)).count(); assert_eq!(e, 1, "{what}: said once: {:?}", c.of("sl3_file")); assert!(c.n("sl3_pick") == 0 && j["sl3"]["picks"] == 0 && j["sl3"]["ready"] == false && c.l.iter().any(|l| l.contains("SL3") && l.contains("SELLER 3 picks nothing")), "{more}"); };
    no(r#""sl3_mode": "log""#, "v3.json", "state", "sl3_state"); let i = good.find("\"sl3_state\"").unwrap(); no(&good[i..].to_string().replace("\"sl3_state\"", "\"sl3_mode\": \"log\", \"sl3_state\""), "v3.json", "model", "sl3_model");
    let j = good.find("sl3_model_sha256\": \"").unwrap() + 20; no(&format!("{}{}{}", &good[..j], "0".repeat(64), &good[j + 64..]), "v3.json", "model", "sha256"); no(&good, "small.json", "table", "not V3"); no(&format!("{}, \"sl3_age_h\": 0.5", keys(&f, 1.0, 3.0, 990_000)), "v3.json", "state", "h old");
    let k = keys(&f, 1.0, 3.0, 999_000); f.put("a.sl3m", b"BFM1\0\0\0\0rubbish"); no(&k, "v3.json", "model", "sha256");
    // a model that is refused leaves the one in force; SELLER2 never notices
    let k = keys(&f, 1.0, 3.0, 999_000); let (_, _, g) = run(&f, &k, None, 1_000_060); assert_eq!(g, ga);
    // a coin or a holder it does not know, a score that is no number, the bar itself: no pick. A model that grows old says nothing any more
    let (tx, rx) = crossbeam_channel::unbounded(); let c = ctl_parse(format!("{{\"sl2\": \"log\", {}, \"sl3_age_h\": 0.1}}", keys(&f, 1.0, 3.0, 1_000_000)).as_bytes(), &Keys2::default(), 1_000_000_000).unwrap(); let mut z = Ker3::new(c.k.s3, vec![], tx, Default::default());
    let row = |s: u32, i: u32, pre: f64, v: f64| Row { slot: s, idx: i, mint: w(1), user: w(2), fee: 0, vsol: v as u64, vtok: (arbx::seller::KC / v) as u64, pre, std: true }; let p = |m: u8, h: u8, sc: f32| P3 { mint: w(m), holder: w(h), m8: arbx::seller::id8(&w(m)), g8: arbx::seller::id8(&w(h)), sc, limit: 0.1, ..Default::default() };
    let close = |t: u32, v: Vec<P3>| G::Close(Box::new(Cl3 { t, lead: 0, picks: Some(v), left_out: 0, not_v3: None, ..Default::default() })); z.msg(G::Row(row(1_000_001, 1, 30e9, 35e9)));
    z.msg(close(1_000_001, vec![p(1, 2, 0.02), p(9, 2, 0.02), p(1, 9, 0.02), p(1, 2, f32::NAN), p(1, 2, 0.006)])); assert_eq!((z.n.picks, z.n.unknown, z.n.asked), (1, 2, 3));
    // a full queue: a hole: the coin is gone, what waited is lost, the book's position with it
    z.sh.lost.store(1, Ordering::Relaxed); z.msg(close(1_000_002, vec![p(1, 2, 0.02)])); assert_eq!((z.n.picks, z.n.unknown, z.n.lost, z.n.holes), (1, 3, 1, 1)); z.msg(G::Hole); assert_eq!(z.n.holes, 2);
    z.msg(G::Row(row(1_000_004, 1, 30e9, 35e9))); z.msg(close(1_001_600, vec![p(1, 2, 0.02)])); assert_eq!((z.n.picks, z.n.not_priced, z.wait.len()), (2, 0, 1), "what the hole took is not priced later"); z.msg(close(1_001_700, vec![p(1, 2, 0.02)])); z.msg(close(1_001_701, vec![p(1, 2, 0.02)])); assert_eq!((z.n.picks, z.n.no_answer), (2, 2)); assert!(!z.sh.ready.load(Ordering::Relaxed)); drop(z);
    assert_eq!(rx.try_iter().filter_map(|o| if let Out::Rec(r) = o { Some(r) } else { None }).filter(|r| r["what"] == "model in force").count(), 1);
}
/// the failed tries of others reach its forecast (they are inputs of it); a hole in what SELLER2's thread saw is one here too
#[test]
fn dip114_sl3_tries_and_holes_reach_it() {
    let f = files("sl3t"); let c = ctl_parse(format!("{{\"sl2\": \"log\", {}}}", keys(&f, 1.0, 3.0, 999_000)).as_bytes(), &Keys2::default(), 1_000_000_000).unwrap(); let id = |b: u8| arbx::seller::id8(&w(b));
    let ask = |tries: bool| { let mut z = Ker3::new(c.k.s3.clone(), vec![], crossbeam_channel::unbounded().0, Default::default()); let row = |s: u32, i: u32, u: u8, a: f64, b: f64| G::Row(Row { slot: s, idx: i, mint: w(1), user: w(u), fee: 0, vsol: b as u64, vtok: (arbx::seller::KC / b) as u64, pre: a, std: true }); let close = |t: u32| G::Close(Box::new(Cl3 { t, lead: 0, picks: None, left_out: 0, not_v3: None, ..Default::default() }));
        z.msg(row(1_000_001, 1, 2, 30e9, 35e9)); z.msg(close(1_000_001)); if tries { for k in 0..5 { z.msg(G::Try(1_000_002, id(1), id(30 + k))); } } z.msg(row(1_000_002, 9, 3, 35e9, 36e9)); z.msg(close(1_000_002)); let mut x = [0f32; NX]; assert!(z.core.as_mut().unwrap().ask(id(1), id(2), &mut x)); x };
    // (by their bits: an input that is no number is not equal to itself)
    let bits = |t: bool| ask(t).map(f32::to_bits); let (a, b) = (bits(false), bits(true)); assert_eq!(a, bits(false)); assert_ne!(a, b, "five wallets tried");
    let mut c = t2::K::new(&t2::keys_of(&f, "m12.sl2m", "v3.json", &keys(&f, 1.0, 3.0, 999_000))); let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040)]; c.play(&mut coins, 1_000_000, 1_000_039); assert!(c.n("sl3_pick") > 0 && run(&f, &keys(&f, 1.0, 3.0, 999_000), None, 1_000_050).1["sl3"]["holes"] == 0);
    c.k.sh.tap_drop.store(3, Ordering::Relaxed); c.play(&mut coins, 1_000_040, 1_000_042); assert_eq!(c.k.finish()["sl3"]["holes"], 1);
}
/// V3's list is made with bar 0 even where the table's own bar would have taken another limit: that is the study's
#[test]
fn dip114_sl3_the_limit_is_chosen_with_bar_0() {
    let f = files("sl3b"); let n: Vec<String> = [5, 8, 10, 15].iter().map(|l| format!("chance_limit{l}")).chain([5, 8, 10, 15].iter().flat_map(|l| ["0.49", "1"].map(|z| format!("cautious_limit{l}_size{z}")))).collect();
    // 5 %: a chance of 0.2 for 20 m; 15 %: 0.9 for 9.5 m. With bar 0 the second is worth more, with the table's 6 m the first
    let v: Vec<(&str, bool, f32, f32)> = n.iter().enumerate().map(|(i, n)| (n.as_str(), i < 4, [-1.386, -9.0, -9.0, 2.197, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0][i], [-1.386, -9.0, -9.0, 2.197, 0.020, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0095, 0.0][i])).collect(); f.put("m12.sl2m", &t2::model_of("P", 20.5, &v, "age"));
    let (c, _, _) = run(&f, &keys(&f, 1.0, 3.0, 999_000), None, 1_000_060); let p = c.of("sl3_pick"); assert!(p.len() > 5 && p.iter().all(|r| r["limit"] == 0.15), "{:?}", p.first()); assert!(c.of("sl2_pick").iter().any(|r| r["limit"] == 0.05), "{:?}", c.of("sl2_pick").first());
}
/// off again: its last numbers are written, SELLER2 goes on; its own save is a start file when it is the newer one
#[test]
fn dip114_sl3_on_and_off_and_its_save() {
    let f = files("sl3o"); let save = f.p("own"); let k = format!("{}, \"sl3_save\": \"{save}\"", keys(&f, 1.0, 3.0, 999_000)); let base = t2::keys_of(&f, "m12.sl2m", "v3.json", ""); let mut c = t2::K::new(&base); let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040), Coin::new(w(0x72), 1_000_006, 1_000_048)];
    c.play(&mut coins, 1_000_000, 1_000_001); assert!(c.k.s3.is_none() && c.k.d.alt3.is_none()); c.set(&t2::keys_of(&f, "m12.sl2m", "v3.json", &k)); c.play(&mut coins, 1_000_002, 1_000_060); assert!(c.k.s3.is_some() && c.n("sl3_pick") > 0 && c.n("sl3_end") == 0);
    c.set(&base); c.pump(); assert!(c.k.s3.is_none() && c.k.d.alt3.is_none() && c.n("sl3_end") == 1 && c.of("sl3_file").iter().any(|r| r["what"] == "saved" && r["ok"] == true)); let n = c.n("sl3_pick"); c.play(&mut coins, 1_000_061, 1_000_070); assert_eq!(c.n("sl3_pick"), n);
    c.set(&t2::keys_of(&f, "m12.sl2m", "v3.json", &k)); c.play(&mut coins, 1_000_071, 1_000_072); let s: Vec<_> = c.of("sl3_file").into_iter().filter(|r| r["what"] == "state").map(|r| (r["from"].as_str().unwrap().to_string(), r["slot"].as_u64().unwrap())).collect(); assert_eq!(s, [("control file".to_string(), 999_000), ("own save".to_string(), 1_000_059)]);
}
/// THE THREAD: a panic in it is said and ends the notes alone: whoever feeds it goes on, a full queue is counted, nobody waits
#[test]
fn dip114_sl3_the_thread_dies_alone() {
    let (tx, rx) = crossbeam_channel::unbounded(); let sh: Arc<Sh3> = Default::default(); let mut z = Notes3::start(Keys3 { on: true, ..Default::default() }, vec![], tx, sh.clone(), false); let close = |t: u32| G::Close(Box::new(Cl3 { t, lead: 0, picks: None, left_out: 0, not_v3: None, ..Default::default() }));
    z.feed(close(7_776)); assert_eq!(z.json()["dead"], false); FAULT.store(7_777, Ordering::Relaxed); z.feed(close(7_777)); let t0 = Instant::now(); while !sh.dead.load(Ordering::Acquire) { assert!(t0.elapsed().as_secs() < 20); std::thread::sleep(Duration::from_millis(2)); } FAULT.store(0, Ordering::Relaxed);
    let t0 = Instant::now(); for i in 0..200_000 { z.feed(close(7_778 + i)); } assert!(t0.elapsed().as_secs() < 5 && z.json()["dead"] == true && z.json()["ready"] == false); let j = z.finish(); assert_eq!(j["dead"], true); std::thread::sleep(Duration::from_millis(50));
    assert!(rx.try_iter().any(|o| matches!(o, Out::Rec(r) if r["ev"] == "sl3_file" && r["what"] == "thread died" && r["err"] == "a fault of the test")));
}
// ---------------------------------------------------------------------------------------------------------------- THE ONE WAY OUT
/// a source file without its comments and its test parts
fn code(t: &str) -> String { t.lines().map(|l| match l.find("//") { Some(i) if !l[..i].ends_with(':') => &l[..i], _ => l }).collect::<Vec<_>>().join("\n") }
/// THE TEXT: the notes' two files name nothing the sending part is made of; a yes-list leaves them in one place, asked for by one flag, and one file of the engine reads it and sets the flag
#[test]
fn dip114_the_one_way_out() {
    for (n, t) in [("ps118_sl3.rs", include_str!("ps118_sl3.rs")), ("seller3.rs", include_str!("../../seller3.rs"))] {
        let c = code(t); for bad in ["Sh2", "Lv2", "ps112", "ps114", "ps116", "ps119", "ps62", "crate::send", "Paths", "ALL_PATHS", "SigningKey", "Keypair", "sign(", "BLOCKHASH", "TcpStream", "UdpSocket", "reqwest", "hyper", "tokio", "http", "send_tx", "sendTransaction", "Attempt", "atx", ".picks.lock", "n_picks", "want.store", "PsLive", ".wins", "Command::new"] { assert!(!c.contains(bad), "{n} names {bad}"); }
    }
    let c = code(include_str!("ps118_sl3.rs")); assert_eq!((c.matches(".yes.lock()").count(), c.matches("n_yes.store").count(), c.matches(".give(").count(), c.matches("fn give(").count()), (1, 1, 1, 1));
    assert!(c.matches("Sender<").count() == c.matches("Sender<Out>").count() + c.matches("Sender<G>").count() + c.matches("Sender<serde_json::Value>").count());
    // who takes the list, who sets the flag
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/snipe_engine"); let (mut take, mut want) = (Vec::new(), Vec::new());
    for e in std::fs::read_dir(&d).unwrap().flatten() { let n = e.file_name().into_string().unwrap(); if !n.ends_with(".rs") || n.contains("_tests") || n == "ps118_sl3.rs" { continue; } let c = code(&std::fs::read_to_string(e.path()).unwrap()); if c.contains(".yes.lock") { take.push(n.clone()); } if c.contains("s3.want") || (c.contains("sh.s3;") && c.contains("want.store")) { want.push(n); } }
    assert_eq!((take, want), (vec!["ps119_sl3live.rs".to_string()], vec!["ps119_sl3live.rs".to_string()]));
    // in SELLER2's thread the notes' part only gives
    let c = code(include_str!("ps111_sl2.rs")); let i = c.find("fn s3_step").unwrap(); let part = &c[i..i + c[i..].find("\n    }\n").unwrap()]; assert!(!part.contains("picks.lock") && !part.contains("want") && !part.contains("n_picks")); assert_eq!(c.matches(".picks.lock()").count(), 1);
}
/// THE YES-LISTS: only while they are asked for, exactly the notes' picks, best score first, not when told too late; the notes themselves are the same
#[test]
fn dip114_sl3_the_yes_lists() {
    let f = files("sl3y"); let go = |want: bool| { let mut c = t2::K::new(&t2::keys_of(&f, "m12.sl2m", "v3.json", &keys(&f, 1.0, 3.0, 999_000))); let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040), Coin::new(w(0x72), 1_000_006, 1_000_048)]; c.k.sh.s3.want.store(want, Ordering::Release); let mut got = Vec::new();
        for s in 1_000_000..=1_000_060 { c.play(&mut coins, s, s); c.k.sh.launch.answer(|_| None); c.k.sh.s3.launch.answer(|_| None); let h = &c.k.sh.s3; let v = std::mem::take(&mut *h.yes.lock().unwrap()); assert_eq!(h.n_yes.swap(0, Ordering::Relaxed), v.len()); got.extend(v); } c.pump(); let k = c.of("sl3_pick").iter().map(|r| (r["slot"].as_u64().unwrap(), r["mint"].as_str().unwrap().to_string(), r["holder"].as_str().unwrap().to_string(), r["size"].as_f64().unwrap())).collect::<Vec<_>>(); (got, k) };
    let ((none, a), (got, b)) = (go(false), go(true)); assert!(none.is_empty() && !a.is_empty() && a == b);
    let mut flat: Vec<_> = got.iter().flat_map(|(s, v, t)| { assert!(*t > 0 && v.iter().all(|y| y.slot == *s) && v.windows(2).all(|w| w[0].p.sc >= w[1].p.sc)); v.iter().map(|y| { assert!(y.limit == y.p.limit * LIMIT_X && y.p.real.is_some() && y.p.v > 0.0 && y.size == 0.98 && y.f == [1.0, 3.0]); (y.slot as u64, b58(&y.p.mint), b58(&y.p.holder), y.size) }) }).collect();
    let mut a = a; flat.sort_by(|x, y| x.partial_cmp(y).unwrap()); a.sort_by(|x, y| x.partial_cmp(y).unwrap()); assert!(!flat.is_empty() && flat.iter().all(|x| a.contains(x)), "{} {}", flat.len(), a.len()); eprintln!("yes-lists {} of {} noted picks", flat.len(), a.len());
    // an older slot's list does not wait; told too late: nothing
    let h = Sh3::default(); h.want.store(true, Ordering::Relaxed); let y = |s: u32, sc: f32| Yes3 { p: P3 { sc, ..Default::default() }, slot: s, limit: 0.1, size: 0.49, f: [2.0, 0.0] }; h.give(5, vec![y(5, 0.1), y(5, 0.3)], 1); assert_eq!(h.yes.lock().unwrap()[0].1[0].p.sc, 0.3); h.give(6, vec![y(6, 0.1)], 1); assert_eq!(h.yes.lock().unwrap().iter().map(|x| x.0).collect::<Vec<_>>(), [6]); h.want.store(false, Ordering::Relaxed); h.give(7, vec![y(7, 0.1)], 1); assert_eq!(h.yes.lock().unwrap().len(), 1);
    let c = ctl_parse(format!("{{\"sl2\": \"log\", {}}}", keys(&f, 1.0, 3.0, 1_000_000)).as_bytes(), &Keys2::default(), 1_000_000_000).unwrap(); for (late, n) in [(false, 1usize), (true, 0)] { let (sh, tx) = (Arc::new(Sh3::default()), crossbeam_channel::unbounded().0); sh.want.store(true, Ordering::Relaxed); let mut z = Ker3::new(c.k.s3.clone(), vec![], tx, sh.clone());
        z.msg(G::Row(Row { slot: 1_000_001, idx: 1, mint: w(1), user: w(2), fee: 0, vsol: 35_000_000_000, vtok: (arbx::seller::KC / 35e9) as u64, pre: 30e9, std: true })); z.msg(G::Close(Box::new(Cl3 { t: 1_000_001, late, t_slot: 7, picks: Some(vec![P3 { mint: w(1), holder: w(2), m8: arbx::seller::id8(&w(1)), g8: arbx::seller::id8(&w(2)), sc: 0.02, limit: 0.1, ..Default::default() }]), ..Default::default() }))); assert_eq!((z.n.picks, sh.yes.lock().unwrap().len()), (1, n), "late {late}"); }
}
/// THE ENGINE: "live" for SELLER 3 beside a live SELLER2 changes nothing but the word that it is refused
#[test]
fn dip114_live_is_refused_by_the_engine() {
    let (mut p, rx) = t2::engine(&[]); let k0 = |p: &PsLive| p.sl2.k.clone(); let a = |p: &mut PsLive, s: &str| { let k = k0(p); p.sl2_apply(ctl_parse(s.as_bytes(), &k, 1_000_000_000), "t"); };
    a(&mut p, r#"{"sl3_mode": "live"}"#); let r = t2::recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && r[0]["key"] == "sl3_mode" && r[0]["err"].as_str().unwrap().contains("cannot be live in this run") && p.sl2.tap.is_none() && !p.sl2.k.s3.on, "{r:?}");
    a(&mut p, r#"{"sl2": "log", "sl3_mode": "live"}"#); let r = t2::recs(&rx); assert!(r.iter().any(|r| r["ok"] == false && r["key"] == "sl3_mode") && r.iter().all(|r| r["dip111"].get("sl3_mode").is_none()) && !p.sl2.k.s3.on);
    a(&mut p, r#"{"sl2": "log", "sl3_mode": "log"}"#); let r = t2::recs(&rx); assert!(r.len() == 1 && r[0]["dip111"]["sl3_mode"] == "log" && p.sl2.k.s3.on, "{r:?}"); a(&mut p, r#"{"sl2": "log", "sl3_mode": "live"}"#); let r = t2::recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == false && p.sl2.k.s3.on, "log stays log");
    // what the notes ask of a launch the main loop answers, with the live gate's own word: a coin nobody saw launch is refused
    p.sl2.sh.s3.launch.ask(1_000_010, [w(0x55)].into_iter()); p.launch115(&|_| None); assert_eq!(p.sl2.sh.s3.launch.get(&w(0x55), 1_000_010), Some(Some("no_launch_accounts")));
    // the keys taken out: off, and the engine says so by name (the kit waits for that word), in its line and in its record
    a(&mut p, r#"{"sl2": "log", "sl3_mode": "log", "sl3_save": "/x"}"#); t2::recs(&rx); a(&mut p, r#"{"sl2": "log"}"#); let r = t2::recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == true && r[0]["dip111"] == serde_json::json!({"sl3_mode": null, "sl3_save": null}) && r[0]["was"]["dip111"] == serde_json::json!({"sl3_mode": "log", "sl3_save": "/x"}) && !p.sl2.k.s3.on, "{r:?}");
    assert!(!p.sl2.lv.run && p.sl2.sh.n_picks.load(Ordering::Relaxed) == 0);
}
