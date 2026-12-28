// dip113 stage 2 engine tests: THE BUYER FORECAST as a yes / no (ps117_fcst.rs): keys, files, nothing bought without an answer, the versions CF and TF
use super::super::ps111_keys::Keys2;
use super::super::ps111_sl2::dip111_sl2_tests::{self as t2, Coin};
use super::*;
fn w(b: u8) -> Pk { t2::w(b) }
fn sha(b: &[u8]) -> String { arbx::seller::two::model::sha_hex(b) }
/// a forecast that says `x` % of everything (its two trees say 0)
fn model(x: f64, slot: u32) -> Vec<u8> {
    let tree = { let mut v = 0u32.to_le_bytes().to_vec(); for (c, l, r, fl) in [(1.0f64, 1u16, 2u16, 0u16), (0.0, 0, 0, 1), (0.0, 0, 0, 1)] { v.extend(0f64.to_le_bytes()); v.extend(c.to_le_bytes()); for y in [0, l, r, fl] { v.extend(y.to_le_bytes()); } } v };
    let h = serde_json::json!({"name": "t", "inputs": arbx::buyers::NAMES.iter().chain(&arbx::buyers::MORE).collect::<Vec<_>>(), "base": {"base": 0.0, "trees": 1, "nodes": 3}, "rec": {"base": 0.0, "trees": 1, "nodes": 3}, "line": {"m": [0.0, 0.0, 0.0, 0.0], "sd": [1.0, 1.0, 1.0, 1.0], "b": [x, 0.0, 0.0, 0.0, 0.0]}, "slot": slot}).to_string();
    let mut b = Model::MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h.as_bytes()); b.extend(&tree); b.extend(&tree); b
}
fn put(tag: &str, b: &[u8]) -> String { let p = std::env::temp_dir().join(format!("dip113_fcst_{}_{tag}", std::process::id())).display().to_string(); std::fs::write(&p, b).unwrap(); p }
fn keys(mode: &str, tag: &str, x: f64, slot: u32) -> String {
    let (m, s) = (model(x, slot), Start { slot, forgot: slot, ..Default::default() }.to_bytes()); let (pm, ps) = (put(&format!("{tag}.bfm1"), &m), put(&format!("{tag}.bfs1"), &s));
    format!(r#""sl2_bar": 0, "sl2_cut": 0.006, "sl2_versions": "log", "sl2_forecast": "{mode}", "sl2_buyers_model": "{pm}", "sl2_buyers_model_sha256": "{}", "sl2_buyers_state": "{ps}", "sl2_buyers_state_sha256": "{}""#, sha(&m), sha(&s))
}
#[test]
fn dip113_fcst_keys() {
    let p = |s: &str, k: &Keys2| super::super::ps111_keys::ctl_parse(s.as_bytes(), k, 1_000_000_000).unwrap();
    let d = Keys2::default(); assert!(!d.state().iter().any(|x| KEYS4.contains(&x.0)) && d.fc.mode == FMode::Off);
    let c = p(r#"{"sl2": "log", "sl2_forecast": "log"}"#, &d); assert!(c.errs.is_empty() && c.k.fc.mode == FMode::Log && c.k.state().iter().filter(|x| KEYS4.contains(&x.0)).count() == 1);
    let e = p(r#"{"sl2": "log", "sl2_forecast": "on"}"#, &c.k); assert!(e.errs.len() == 1 && e.errs[0].1.contains("sl2_bar") && e.k.fc.mode == FMode::Log, "{:?}", e.errs);
    let c = p(r#"{"sl2": "log", "sl2_forecast": "on", "sl2_bar": 0, "sl2_cut": 0.006, "sl2_forecast_over": 2, "sl2_buyers_age_h": 30}"#, &d); assert!(c.errs.is_empty() && c.k.fc.mode == FMode::On && c.k.fc.over == 2.0 && c.k.fc.age_h == 30.0, "{:?}", c.errs);
    let e = p(r#"{"sl2": "log", "sl2_forecast": "on", "sl2_bar": 0.006}"#, &c.k); assert!(e.errs.len() == 1 && e.k.fc.mode == FMode::On && e.k.bar == Some(0.0) && e.k.cut == Some(0.006), "on stays, and so do the numbers it needs");
    let e = p(r#"{"sl2": "log", "sl2_forecast": "live", "sl2_buyers_model_sha256": "xyz"}"#, &d); assert_eq!(e.errs.len(), 2);
}
/// the two coins of the versions' test, the sending part asking for the offers; what came to it: (slot, coin, own)
fn run(more: &str, tag: &str) -> (t2::K, serde_json::Value, Vec<(u32, u8, bool)>) {
    let f = t2::files(tag); let mut c = t2::K::new(&t2::keys_of(&f, "a.sl2m", "small.json", more)); let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040), Coin::new(w(0x72), 1_000_006, 1_000_048)]; let mut got = Vec::new();
    c.k.sh.want.store(true, Ordering::Release);
    for s in 1_000_000..=1_000_110 { c.play(&mut coins, s, s); c.k.sh.launch.answer(|_| None); for (v, _) in std::mem::take(&mut *c.k.sh.picks.lock().unwrap()) { got.extend(v.iter().map(|p| (p.slot, p.mint[0], p.own))); } c.k.sh.n_picks.store(0, Ordering::Release); }
    let j = c.k.json(); (c, j, got)
}
#[test]
fn dip113_fcst_yes_no_and_no_answer() {
    const S: u32 = 999_000; let base = r#""sl2_bar": 0, "sl2_cut": 0.006, "sl2_versions": "log""#;
    let (_, j0, all) = run(base, "f0"); assert!(!all.is_empty() && j0.get("forecast").is_none() && j0["versions"].get("CF").is_none());
    // LOG: the same offers go out; its answers stand in the records; CF and TF are there beside the others, which are as before
    let (c, j, got) = run(&keys("log", "log", 5.0, S), "f1"); assert_eq!(got, all); let f = &j["forecast"]; assert!(f["ready"] == true || c.k.fc.is_some(), "{f}"); let v = &j["versions"];
    for n in ["now", "CB", "TB"] { assert_eq!(v[n], j0["versions"][n], "{n}"); }
    assert!(v["CF"]["fills"].as_f64().unwrap() > 0.0 && v["TF"]["fills"].as_f64() >= v["CF"]["fills"].as_f64() && v["CF"]["cut"] == 0.006 && v["forecast_no_answer"] == 0, "{v}");
    assert!(c.of("sl2_would_fill").iter().any(|r| r["forecast"] == 5.0) && c.of("sl2_vers").iter().any(|r| r["forecast"] == 5.0 && r["lists"].as_array().unwrap().iter().any(|x| x == "TF")));
    // ON, it says yes: the same offers; it says no: none, and the arm's own paper has none either; its bar is a bar
    let (_, _, got) = run(&keys("on", "yes", 5.0, S), "f2"); assert_eq!(got, all);
    let (c, j, got) = run(&keys("on", "no", 0.5, S), "f3"); assert!(got.is_empty()); assert!(j["versions"]["CF"]["slots"] == 0.0 && j["versions"]["CB"] == j0["versions"]["CB"]); assert!(j["paper"]["s"]["all"]["fills"] == 0 && c.of("sl2_would_fill").iter().all(|r| r["own"] == true || r["launch"] == "no_forecast"), "{}", j["paper"]);
    let (_, _, got) = run(&format!(r#"{}, "sl2_forecast_over": 0.4"#, keys("on", "low", 0.5, S)), "f4"); assert_eq!(got, all);
    // FAIL CLOSED: no file, another sha256, a model that is too old, a start file that is too old: nothing goes out, said aloud
    let none = r#""sl2_bar": 0, "sl2_cut": 0.006, "sl2_forecast": "on", "sl2_versions": "log""#; let (c, j, got) = run(none, "f5"); assert!(got.is_empty() && c.of("sl2_file").iter().any(|r| r["what"] == "buyers state" && r["ok"] == false) && j["versions"]["forecast_no_answer"].as_u64().unwrap() > 0);
    let bad = keys("on", "bad", 5.0, S).replace("\"sl2_buyers_model_sha256\": \"", "\"sl2_buyers_model_sha256\": \"00").replacen("\", \"sl2_buyers_state\"", "\", \"sl2_buyers_state\"", 1); let i = bad.find("model_sha256\": \"").unwrap() + 15; let bad = format!("{}{}", &bad[..i + 64], &bad[i + 66..]);
    let (c, _, got) = run(&bad, "f6"); assert!(got.is_empty() && c.of("sl2_file").iter().any(|r| r["what"] == "buyers model" && r["ok"] == false && r["err"].as_str().unwrap().contains("sha256")), "{:?}", c.of("sl2_file"));
    let (c, _, got) = run(&format!(r#"{}, "sl2_buyers_age_h": 0.1"#, keys("on", "old", 5.0, 990_000)), "f7"); assert!(got.is_empty() && c.of("sl2_file").iter().any(|r| r["ok"] == false && r["err"].as_str().unwrap().contains("h old")));
}
#[test]
fn dip113_fcst_grows_old_and_has_holes() {
    let (tx, rx) = crossbeam_channel::unbounded(); let j = format!("{{\"sl2\": \"log\", {}, \"sl2_buyers_age_h\": 0.1}}", keys("on", "age", 5.0, 1_000_000)); let k = super::super::ps111_keys::ctl_parse(j.as_bytes(), &Keys2::default(), 1_000_000_000).unwrap(); assert!(k.errs.is_empty()); let two = Arc::new(Sh2::default());
    let mut z = KerF::new(k.k.fc.clone(), vec![], tx, two.clone()); let row = |s: u32, i: u32, pre: f64, v: f64| Row { slot: s, idx: i, mint: w(1), user: w(2), fee: 0, vsol: v as u64, vtok: (arbx::seller::KC / v) as u64, pre, std: true };
    let ask = |t: u32, sc: f32| F::Close(Box::new(Cl { t, lead: 0, asks: vec![AskF { m: arbx::seller::id8(&w(1)), g: arbx::seller::id8(&w(2)), sc, limit: 0.1 }], push: None, again: false, at: now_ns() })); let said = |z: &KerF, t: u32| z.sh.said.lock().unwrap().iter().find(|k| k.0 .0 == t + 2).map(|k| *k.1);
    z.msg(F::Row(row(1_000_001, 1, 30e9, 35e9))); z.msg(ask(1_000_001, 0.02)); assert_eq!(said(&z, 1_000_001), Some(Some(5.0))); assert!(z.sh.ready.load(Ordering::Relaxed)); z.msg(ask(1_000_002, f32::NAN)); assert_eq!(said(&z, 1_000_002), None, "no score, no question");
    // the queue was full: a hole, the coin is not known any more: no answer in number, so no buy
    z.sh.lost.store(1, Ordering::Relaxed); z.msg(ask(1_000_003, 0.02)); assert_eq!(said(&z, 1_000_003), Some(None)); assert_eq!(z.json()["holes"], 1);
    // 0.1 hours = 1,666 slots behind the model's last slot it does not answer any more
    z.msg(F::Row(row(1_000_004, 1, 30e9, 35e9))); z.msg(ask(1_001_600, 0.02)); assert_eq!(said(&z, 1_001_600), Some(Some(5.0))); z.msg(ask(1_001_700, 0.02)); assert_eq!(said(&z, 1_001_700), None); assert!(!z.sh.ready.load(Ordering::Relaxed)); drop(z);
    assert!(rx.try_iter().filter_map(|o| if let Out::Rec(r) = o { Some(r) } else { None }).any(|r| r["what"] == "buyers model in force" && r["err"].as_str().unwrap().contains("h old")));
}
/// what SELLER2's thread passes on: a Mayhem launch as one, a hole as a hole. The start file: the engine's own save only where it is newer than the control file's, a bad one not at all
#[test]
fn dip113_fcst_what_it_is_told_and_starts_from() {
    let more = keys("log", "told", 5.0, 999_000); let f = t2::files("f8"); let mut c = t2::K::new(&t2::keys_of(&f, "a.sl2m", "small.json", &more)); let mut k = [Coin::new(w(0x71), 1_000_002, 1_000_040), Coin::new(w(0x72), 1_000_006, 1_000_048)];
    let mut slot = |c: &mut t2::K, s: u32| { let v: Vec<_> = k.iter_mut().flat_map(|x| x.slot(s)).collect(); for (i, mut x) in v.into_iter().enumerate() { for q in &mut x.cr { q.2 = q.0 == w(0x72); } c.k.tx(&x, t2::at(s, 5 + i as u64)); } c.k.tick(t2::at(s, 60), s as u64, None); };
    for s in 1_000_000..=1_000_012 { slot(&mut c, s); }
    let core = |c: &t2::K| { let k = c.k.fc.as_ref().unwrap().ker.as_ref().unwrap(); let x = k.core.as_ref().unwrap(); (x.n.mayhem > 0, x.coins()) }; assert_eq!(core(&c), (true, 2));
    c.k.sh.tap_drop.store(3, Ordering::Relaxed); slot(&mut c, 1_000_014); assert_eq!((c.k.n.holes, core(&c).1 < 2), (1, true), "a hole: the coins are forgotten here too");
    let tag = |slot: u32, own: u32, good: bool| {
        let (tx, rx) = crossbeam_channel::unbounded(); let b = Start { slot: own, forgot: own, ..Default::default() }.to_bytes(); let p = put("own.bfs1", &b); let p = p.strip_suffix(".bfs1").unwrap().to_string(); std::fs::write(format!("{p}.json"), serde_json::json!({"slot": own, "sha256": if good { sha(&b) } else { "00".repeat(32) }}).to_string()).unwrap();
        let j = format!("{{\"sl2\": \"log\", {}, \"sl2_buyers_save\": \"{p}\"}}", keys("log", "from", 5.0, slot)); let k = super::super::ps111_keys::ctl_parse(j.as_bytes(), &Keys2::default(), 1_000_000_000).unwrap(); assert!(k.errs.is_empty(), "{:?}", k.errs);
        let mut z = KerF::new(k.k.fc.clone(), vec![], tx, Arc::new(Sh2::default())); z.start(1_000_000); let r = (z.from["from"].as_str().unwrap().to_string(), z.from["slot"].as_u64().unwrap() as u32); z.core = None; drop(z); (r, rx.try_iter().any(|o| matches!(o, Out::Rec(r) if r["what"] == "buyers own save" && r["ok"] == false)))
    };
    assert_eq!(tag(999_000, 999_500, true), (("own save".into(), 999_500), false)); assert_eq!(tag(999_000, 998_500, true), (("control file".into(), 999_000), false)); assert_eq!(tag(999_000, 999_500, false), (("control file".into(), 999_000), true));
}
