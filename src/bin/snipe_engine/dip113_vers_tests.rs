// dip113 engine tests: THE VERSIONS SIDE BY SIDE on SELLER2's own thread (src/seller2_vers.rs has the pure ones), "sl2_cut"
use super::super::ps111_sl2::dip111_sl2_tests::{self as t2, Coin};
use super::super::ps111_keys::Keys2;
use super::*;

fn w(b: u8) -> Pk { t2::w(b) }
thread_local! { /// the slot in which the versions' step dies (0: never)
    pub static FAULT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
#[test]
fn dip113_vers_keys_and_cut() {
    let p = |s: &str, k: &Keys2| super::super::ps111_keys::ctl_parse(s.as_bytes(), k, 1_000_000_000).unwrap();
    let d = Keys2::default(); assert!(!d.state().iter().any(|x| x.0 == "sl2_cut" || x.0 == "sl2_versions") && d.rules().cut.is_none());
    let c = p(r#"{"sl2": "log", "sl2_bar": 0, "sl2_cut": 0.013, "sl2_versions": "log"}"#, &d); assert!(c.errs.is_empty() && c.k.vers && c.k.rules().cut == Some(0.013) && c.k.rules().bar == Some(0.0), "{:?}", c.errs);
    assert!(c.k.state().iter().any(|x| x.0 == "sl2_cut" && x.1 == 0.013) && c.k.state().iter().any(|x| x.0 == "sl2_versions" && x.1 == "log"));
    let e = p(r#"{"sl2": "log", "sl2_cut": -1, "sl2_versions": "live"}"#, &c.k); assert!(e.errs.len() == 2 && e.k.cut == Some(0.013) && e.k.vers, "refused: what is in force stays");
    let e = p(r#"{"sl2": "log"}"#, &c.k); assert!(e.k.cut.is_none() && !e.k.vers);
}
#[test]
fn dip113_vers_on_the_thread() {
    let f = t2::files("vers");
    let go = |more: &str, no: Option<Pk>, first: usize| {
        let mut c = t2::K::new(&t2::keys_of(&f, "a.sl2m", "small.json", more));
        let mut coins = [Coin::new(w(0x71), 1_000_002, 1_000_040), Coin::new(w(0x72), 1_000_006, 1_000_048)];
        for s in 1_000_000..=1_000_110 { c.play(&mut coins[first..], s, s); c.k.sh.launch.answer(|m| no.filter(|n| n == m).map(|_| "mayhem")); }
        let j = c.k.json(); (c, j)
    };
    let run = |more: &str, no: Option<Pk>| go(more, no, 0);
    let (a, ja) = run("", None); let (b, jb) = run(r#""sl2_versions": "log""#, None);
    // WITHOUT THE KEY nothing of it; WITH it every record of before is there unchanged
    assert!(a.n("sl2_vers") == 0 && ja.get("versions").is_none());
    let was = |c: &t2::K| c.r.iter().filter(|r| r["ev"] != "sl2_vers" && r["ev"] != "sl2_status").map(|r| { let mut r = r.clone(); for k in ["t", "ms", "early_ms", "early_before_tries"] { r.as_object_mut().unwrap().remove(k); } r.to_string() }).collect::<Vec<_>>();
    assert_eq!(was(&a), was(&b)); let mut z = jb.clone(); z.as_object_mut().unwrap().remove("versions"); for (x, y) in [("picks", "picks"), ("paper", "paper")] { assert_eq!(z[x], ja[y]); }
    // his sale: every version tried it; one with more tries is filled at least as often
    let v = &jb["versions"]; let r = b.of("sl2_vers"); assert!(!r.is_empty() && r.iter().all(|r| r["places"] == "9 to 26 MODELLED"), "{v}");
    let g = |n: &str, k: &str| v[n][k].as_f64().unwrap();
    assert!(g("now", "fills") > 0.0 && g("CB", "fills") > 0.0 && g("TB", "fills") > 0.0 && v["now"]["modelled"] == false && v["TB"]["modelled"] == true && v["TB"]["tries"] == serde_json::json!([14, 26, 26]) && v["CB"]["cut"] == 0.013, "{v}");
    for x in &r { if x["now"].is_array() && x["TB"].is_array() { assert!(x["now"][0].as_f64() <= x["CB"][0].as_f64() && x["CB"][0].as_f64() <= x["TB"][0].as_f64(), "{x}"); } }
    for n in ["now", "CB", "TB"] { assert!((g(n, "net") - (g(n, "plain") - g(n, "fees"))).abs() < 2e-9 && v[n]["refused"] == 0 && g(n, "slots") > g(n, "fills")); }
    assert!((g("TB", "fees") / g("TB", "slots") - two::vers::FEES[2][lead_kind(1_000_042) as usize]).abs() < 1e-7);
    // A REFUSED LAUNCH: no version tries it, no position is held on it; the other coin stays
    let (c, jc) = run(r#""sl2_versions": "log""#, Some(w(0x71))); let v = &jc["versions"];
    assert!(c.of("sl2_vers").iter().filter(|r| r["mint"] == b58(&w(0x71))).all(|r| r["launch"] == "mayhem") && c.of("sl2_vers").iter().any(|r| r["mint"] == b58(&w(0x72)) && r["launch"].is_null()));
    // (its buys are gone from every sum: what is left is what the other coin makes when it is alone there)
    let (_, jo) = go(r#""sl2_versions": "log""#, None, 1); let o = &jo["versions"];
    for n in ["now", "CB", "TB"] { assert!(v[n]["refused"].as_u64().unwrap() > 0 && v[n]["fills"].as_f64().unwrap() > 0.0 && v[n]["fills"] == o[n]["fills"] && v[n]["plain"] == o[n]["plain"] && v[n]["plain"] != jb["versions"][n]["plain"], "{v} {o}"); }
    // THE CUT over every score: nothing is offered; under it: the same picks as without
    let (d, _) = run(r#""sl2_cut": 0.9"#, None); assert_eq!(d.n("sl2_pick"), 0); let (d, _) = run(r#""sl2_cut": 0.001"#, None); assert_eq!(d.n("sl2_pick"), a.n("sl2_pick"));
    // ONE POSITION: while a coin is held or another coin's tries are out nothing else is tried: fewer coin-slots than slots with an offer
    let offers = a.of("sl2_pick").iter().map(|r| r["slot"].as_u64().unwrap()).collect::<std::collections::BTreeSet<_>>().len() as f64;
    for n in ["now", "CB", "TB"] { assert!(g2(&jb, n) + 2.0 < offers, "{n} {} {offers}", g2(&jb, n)); }
    // THE LIST OF CB AND TB IS ITS OWN: nothing over the arm's bar, theirs is as before; a launch only they name is asked for too
    let (e, je) = run(r#""sl2_versions": "log", "sl2_bar": 0.9"#, None); assert_eq!((e.n("sl2_pick"), g2(&je, "now")), (0, 0.0)); for n in ["CB", "TB"] { assert_eq!(je["versions"][n], jb["versions"][n]); }
    assert!(e.of("sl2_vers").iter().all(|r| r["lists"] == serde_json::json!(["CB", "TB"])));
    let (e, je) = run(r#""sl2_versions": "log", "sl2_bar": 0.9"#, Some(w(0x71))); assert!(e.of("sl2_vers").iter().filter(|r| r["mint"] == b58(&w(0x71))).all(|r| r["launch"] == "mayhem") && je["versions"]["TB"]["plain"] == o["TB"]["plain"], "{je}");
    // ... and it is one slot's: under the same rule both lists are the same, slot by slot
    let (e, je) = run(r#""sl2_versions": "log", "sl2_bar": 0, "sl2_cut": 0.013"#, None); assert!(!e.of("sl2_vers").is_empty() && e.of("sl2_vers").iter().all(|r| r["lists"] == serde_json::json!(["now", "CB", "TB"])));
    for n in ["CB", "TB"] { assert_eq!(je["versions"][n], jb["versions"][n]); }
    // A FAULT IN THE NOTES ends the notes, aloud; the arm's own records are the same as without them
    FAULT.with(|f| f.set(1_000_045)); let (e, je) = run(r#""sl2_versions": "log""#, None); FAULT.with(|f| f.set(0));
    assert!(je.get("versions").is_none() && e.l.iter().any(|l| l.contains("the versions' notes DIED (a fault of the test)")) && e.of("sl2_file").iter().any(|r| r["what"] == "versions" && r["ok"] == false));
    let own = |c: &t2::K| was(c).into_iter().filter(|r| !r.contains("\"what\":\"versions\"")).collect::<Vec<_>>(); assert_eq!(own(&a), own(&e));
}
fn g2(j: &serde_json::Value, n: &str) -> f64 { j["versions"][n]["slots"].as_f64().unwrap() }
