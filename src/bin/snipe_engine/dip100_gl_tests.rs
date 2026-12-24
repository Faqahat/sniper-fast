// =====================================================================================================================
// dip100 engine tests: the SECOND BOT-DEPTH LIST (ps100_gl.rs)
//  * the flags: ranges, what they need; no flag = no field
//  * the list file: refused without its dates, too old, too short, too long, with a bad wallet, from the future; our own wallet never counts
//  * the key: off | log | live, absent = off, a bad value keeps the old one, live at the first read is HELD at log, refused without the flags
//  * THE GOLDEN: the flags with the key absent / off = the same run without the flags, byte for byte; log and a held live = the same once this
//    part's own records / lines are cut (no decision moved)
//  * the count: distinct listed wallets of the last SLOTS slots, T2 and RE-ARM windows only; a new list; a list that gets too old in the run
//  * THE SENDER THREAD (dry): off and log send exactly the same tries; live sends a held slot only with enough wallets AND past the three rules
//    (a known whale; a dumper with a history, a listed rival, a bounce); nothing without a usable list or without the RECORD rules; the stop
//  * the attempt and fill records say it
// =====================================================================================================================
use super::*;
use super::super::dip26_tests;
use super::super::dip63_golden_tests as gold;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::super::ps91_rec::{Keys as RKeys, W91};
use super::super::ps93_both::dip93_both_tests as t93;
use arbx::rectap::{self as rt, Kind, List, VHist, WinIn};
use t93::Ctx;
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const BAD: Pk = [0xBDu8; 32];
const G: Pk = [0xA1u8; 32];
const X: Pk = [0xE1u8; 32];
const R1: Pk = [0xB1u8; 32];
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];
fn now_s() -> u64 { arbx::feeds::clock::now_ns() / 1_000_000_000 }
/// listed wallet number i
fn lw(i: u32) -> Pk { let mut k = [0x4Cu8; 32]; k[..4].copy_from_slice(&i.to_be_bytes()); k }
fn wallets(n: u32) -> Vec<String> { (0..n).map(|i| b58(&lw(i))).collect() }
fn body(made: u64, to_slot: u64, ws: &[String]) -> Vec<u8> { serde_json::json!({"made": made, "to_slot": to_slot, "wallets": ws}).to_string().into_bytes() }
fn file(tag: &str, b: &[u8]) -> String { let p = std::env::temp_dir().join(format!("dip100_{}_{tag}.json", std::process::id())); std::fs::write(&p, b).unwrap(); p.display().to_string() }
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "10", "--presend-live-fee-budget-sol", "0.02",
        "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    Cfg::from_argv(&a, &arbx::presend::Params::default(), true, S)
}
fn flags<'a>(l1: &'a str, l2: &'a str, ctl: &'a str) -> Vec<&'a str> {
    vec!["--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", l1, "--presend-live-botdepth-mode", "live", "--presend-live-ledger-control", ctl, "--presend-live-botdepth2", "8:100", "--presend-live-botdepth2-list", l2]
}

#[test]
fn dip100_flags() {
    let c = cfg(&flags("/a", "/b", "/c")).unwrap().unwrap();
    assert_eq!(c.bd2, Some(Bd2 { min: 8, slots: 100, max_age_h: 48.0, path: "/b".into() }));
    assert_eq!(c.json()["botdepth2"], serde_json::json!({"min": 8, "slots": 100, "list": "/b", "max_age_h": 48.0}));
    let mut v = flags("/a", "/b", "/c"); v.extend(["--presend-live-botdepth2-max-age-h", "30"]);
    assert_eq!(cfg(&v).unwrap().unwrap().bd2.unwrap().max_age_h, 30.0);
    let c0 = cfg(&["--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", "/a"]).unwrap().unwrap();
    assert!(c0.bd2.is_none() && c0.json().get("botdepth2").is_none());
    let bd = ["--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", "/a", "--presend-live-ledger-control", "/c"];
    let w = |x: &[&'static str]| [&bd[..], x].concat();
    for (a, want) in [(w(&["--presend-live-botdepth2", "8:100"]), "needs --presend-live-botdepth2-list"), (w(&["--presend-live-botdepth2-list", "/b"]), "needs --presend-live-botdepth2 MIN:SLOTS"),
        (w(&["--presend-live-botdepth2-max-age-h", "9"]), "needs --presend-live-botdepth2 MIN:SLOTS"), (w(&["--presend-live-botdepth2", "17:100", "--presend-live-botdepth2-list", "/b"]), "MIN:SLOTS"),
        (w(&["--presend-live-botdepth2", "0:100", "--presend-live-botdepth2-list", "/b"]), "MIN:SLOTS"), (w(&["--presend-live-botdepth2", "8:100", "--presend-live-botdepth2-list", "/b", "--presend-live-botdepth2-max-age-h", "0"]), "1..240"),
        (w(&["--presend-live-botdepth2"]), "needs a value"), (vec!["--presend-live-botdepth2", "8:100", "--presend-live-botdepth2-list", "/b"], "needs --presend-live-botdepth MIN:SLOTS"),
        (vec!["--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", "/a", "--presend-live-botdepth2", "8:100", "--presend-live-botdepth2-list", "/b"], "needs --presend-live-ledger-control")] {
        let e = cfg(&a).unwrap_err().to_string();
        assert!(e.contains(want), "{a:?}: {e}");
    }
    let e = Cfg::from_argv(&["snipe_engine".to_string(), "--presend-live-botdepth2".into(), "8:100".into()], &arbx::presend::Params::default(), true, S).unwrap_err().to_string();
    assert!(e.contains("needs --presend-live"), "{e}");
}

#[test]
fn dip100_list_file() {
    let (t, w) = (1_900_000_000u64, wallets(1_200));
    let l = list_parse(&body(t, 5_000, &w), &lw(7), t).unwrap();
    assert_eq!((l.made, l.to_slot, l.set.len(), l.set.contains(&lw(7)), l.set.contains(&lw(8))), (t, 5_000, 1_199, false, true), "our own wallet never counts");
    // the age: the older of "since it was made" and "since the last slot its trades cover" (0.217 s a slot)
    assert!((l.age_h(t + 7_200, 5_000, 217_000) - 2.0).abs() < 1e-9 && (l.age_h(t, 5_000 + 331_797, 217_000) - 20.0).abs() < 1e-3);
    let e = |b: Vec<u8>| list_parse(&b, &USER, t).map(|_| ()).unwrap_err();
    assert!(e(b"nope".to_vec()).contains("bad JSON") && e(serde_json::json!(w).to_string().into_bytes()).contains("\"made\""), "a bare array (the old list's shape) has no date: refused");
    assert!(e(serde_json::json!({"made": t, "wallets": w}).to_string().into_bytes()).contains("\"to_slot\""));
    assert!(e(body(t, 5, &w[..999])).contains("999 wallets") && e(body(t, 5, &wallets(20_001))).contains("20001 wallets"));
    let mut b = w.clone(); b[3] = "xyz".into();
    assert!(e(body(t, 5, &b)).contains("bad wallet"));
    assert!(e(body(t + 601, 5, &w)).contains("future") && list_parse(&body(t + 599, 5, &w), &USER, t).is_ok());
}

#[test]
fn dip100_key() {
    let p = |j: &str| ctl_parse(j.as_bytes());
    assert_eq!(p(r#"{"botdepth": "live", "botdepth_mode": "log", "botdepth_rearm": "log", "bn1_botdepth": "off"}"#).unwrap(), Ctl { mode: Kv::Absent, errs: vec![] }, "the first list's keys are not this one's");
    for (j, m) in [(r#"{"botdepth2": "off"}"#, M3::Off), (r#"{"botdepth2": "log"}"#, M3::Log), (r#"{"botdepth2": "live"}"#, M3::Live)] { assert_eq!(p(j).unwrap().mode, Kv::Val(m)); }
    for j in [r#"{"botdepth2": "on"}"#, r#"{"botdepth2": true}"#, r#"{"botdepth2": 8}"#] { let c = p(j).unwrap(); assert!(c.mode == Kv::Bad && c.errs[0].0 == "botdepth2", "{j}"); }
    let c = p(r#"{"botdepth2_mode": "live"}"#).unwrap();
    assert!(c.mode == Kv::Absent && c.errs.len() == 1 && c.errs[0].0 == "botdepth2_mode", "a misspelled key is refused aloud");
    assert!(p("[1]").is_err() && p("{").is_err());
}

fn keys(c: &mut Ctx, j: &str) { let j = format!("{{{j}}}"); c.p.gl100_apply(ctl_parse(j.as_bytes()), "t"); c.drain(); }
/// the list as the loader thread hands it over
fn give(c: &mut Ctx, n: u32, old_h: f64) { let s = c.p.sh.cur_slot(); let r = list_parse(&body(now_s() - (old_h * 3600.0) as u64, s, &wallets(n)), &USER, now_s()); c.p.gl100_list_set(r); c.drain(); }
fn own(c: &Ctx) -> usize { c.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("botdepth2")) || r.get("dip100").is_some() || r.get("botdepth2").is_some()).count() + c.lines.iter().filter(|l| l.contains(NAME)).count() }
fn ctx(tag: &str, l2: &str) -> Ctx {
    let l1 = file(&format!("{tag}_l1"), serde_json::json!([b58(&G)]).to_string().as_bytes());
    let ctl = file(&format!("{tag}_ctl"), b"{}");
    let f = flags(&l1, l2, &ctl);
    let mut c = Ctx::new(tag, &[&RE_ON[..], &f[..]].concat());
    c.p.bh90.gl.ctl = None; // (the tests hand the keys over themselves; no file is read)
    c.drain(); c.recs.clear(); c.lines.clear();
    c
}
fn mode(c: &Ctx) -> M3 { c.p.bh90.gl.eff.0 }

#[test]
fn dip100_modes_hold_and_ages() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = ctx("d100m", "/nonexistent/l2.json");
    assert!(!c.p.bh90.gl.used && !c.p.sh.f47.gl.on() && c.p.gl100_fs().is_none() && c.p.gl100_finish().is_none() && c.p.gl100_status().is_empty());
    c.p.bh90.gl.first_done = false;
    keys(&mut c, ""); keys(&mut c, r#""botdepth2": "off""#);
    assert!(!c.p.bh90.gl.used && own(&c) == 0, "absent and off: nothing: {:?} {:?}", c.recs, c.lines);
    // live at the first read: held at log until the key reads something else
    c.p.bh90.gl.first_done = false;
    keys(&mut c, r#""botdepth2": "live""#);
    assert!(mode(&c) == M3::Log && c.p.bh90.gl.held && c.recs.iter().any(|r| r["err"] == "held") && c.p.sh.f47.gl.on());
    keys(&mut c, r#""botdepth2": "live""#); assert_eq!(mode(&c), M3::Log, "the same live again stays held");
    keys(&mut c, r#""botdepth2": "log""#); keys(&mut c, r#""botdepth2": "live""#);
    assert_eq!((mode(&c), c.p.bh90.gl.held), (M3::Live, false));
    // no list yet: live, and nothing can be released
    assert!(!c.p.sh.f47.gl.ok());
    keys(&mut c, r#""botdepth2": "yes""#); assert!(mode(&c) == M3::Live && c.recs.last().unwrap()["ok"] == false, "a bad value keeps the old one");
    give(&mut c, 1_200, 3.0);
    assert!(c.p.sh.f47.gl.ok());
    let r = c.ev("botdepth2_list").pop().unwrap();
    assert_eq!((r["ok"].as_bool(), r["n"].as_u64(), r["max_age_h"].as_f64()), (Some(true), Some(1_200), Some(48.0)));
    assert!((r["age_h"].as_f64().unwrap() - 3.0).abs() < 0.01);
    // a list that is refused: the last good one stays; one that is too old is refused; the one in force gets too old in the run
    c.p.gl100_list_set(Err("bad JSON: x".into())); c.drain();
    assert!(c.p.sh.f47.gl.ok() && c.ev("botdepth2_list").pop().unwrap()["in_use"] == 1_200);
    give(&mut c, 1_300, 48.5);
    assert!(c.p.sh.f47.gl.ok() && c.p.gl100_n() == 1_200 && c.ev("botdepth2_list").pop().unwrap()["err"].as_str().unwrap().contains("48.5 h old"), "{:?}", c.ev("botdepth2_list").pop());
    c.p.bh90.gl.list.as_mut().unwrap().made -= 46 * 3600;
    c.p.gl100_age(); c.drain();
    assert!(!c.p.sh.f47.gl.ok() && c.ev("botdepth2_state").pop().unwrap()["ok"] == false && c.lines.iter().any(|l| l.contains("NOT USABLE")));
    let n = c.ev("botdepth2_state").len(); c.p.gl100_age(); c.drain(); assert_eq!(c.ev("botdepth2_state").len(), n, "said once");
    give(&mut c, 1_300, 1.0);
    assert!(c.p.sh.f47.gl.ok() && c.p.gl100_n() == 1_300 && c.ev("botdepth2_state").pop().unwrap()["ok"] == true);
    // off: the list and the counts are gone
    keys(&mut c, "");
    assert!(mode(&c) == M3::Off && !c.p.sh.f47.gl.on() && !c.p.sh.f47.gl.ok() && c.p.gl100_n() == 0 && c.p.gl100_fs().is_some());
    // without the start flags the key is refused
    let mut c = Ctx::new("d100n", &RE_ON); c.recs.clear();
    keys(&mut c, r#""botdepth2": "log""#); keys(&mut c, r#""botdepth2": "live""#);
    assert!(mode(&c) == M3::Off && !c.p.sh.f47.gl.on() && c.recs.iter().any(|r| r["key"] == "botdepth2" && r["ok"] == false && r["err"].as_str().unwrap().contains("--presend-live-botdepth2")));
}

/// the file itself, through the loader thread and the tick
#[test]
fn dip100_reads_the_file() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let l2 = file("d100f_l2", &body(now_s(), 0, &wallets(1_100)));
    let mut c = ctx("d100f", &l2);
    keys(&mut c, r#""botdepth2": "log""#);
    for _ in 0..500 { c.p.gl100_tick(1_000); c.drain(); if c.p.sh.f47.gl.ok() { break; } std::thread::sleep(Duration::from_millis(4)); }
    assert!(c.p.sh.f47.gl.ok() && c.p.gl100_n() == 1_100, "{:?}", c.lines);
    // a changed file is read again (its time stamp moves)
    std::fs::write(&l2, body(now_s(), 0, &wallets(1_250))).unwrap();
    std::fs::File::options().write(true).open(&l2).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(5)).unwrap();
    for _ in 0..500 { c.p.bh90.gl.checked = None; c.p.gl100_tick(1_001); c.drain(); if c.p.gl100_n() == 1_250 { break; } std::thread::sleep(Duration::from_millis(4)); }
    assert_eq!(c.p.gl100_n(), 1_250);
    let _ = std::fs::remove_file(&l2);
}

/// THE GOLDEN: dip65's passes with the bot-depth list gate live, and this part on top
fn passes(l1: &str, extra: &[&str], ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    // (own tags: the harness makes a try's signature from them, and a failed try's note is taken from ONE process-wide table: two goldens with the same tag
    // running at once take each other's notes)
    [(0x64u8, 5u64), (0x65u8, 0u64)].iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d100g{tag}"), ctl_json);
        let mut fl = ra_flags(&ctl);
        fl.extend(["--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", l1, "--presend-live-botdepth-mode", "live"].iter().map(|s| s.to_string()));
        fl.extend(extra.iter().map(|s| s.to_string()));
        let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let lines = dip26_tests::golden_pass(*tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, *fe).expect("testdata/presend_parity.json");
        let _ = std::fs::remove_file(&ctl);
        (*tag, lines.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>").replace(l1, "<l1>"))).collect())
    }).collect()
}
/// a run says which start flags it had: the run-end record's "cfg" has this part's block, once a pass; nothing else may name it
fn cfg_cut(l2: &str, ps: Vec<(u8, Vec<String>)>) -> Vec<(u8, Vec<String>)> {
    let block = format!("\"botdepth2\":{},", Bd2 { min: 8, slots: 100, max_age_h: 48.0, path: l2.into() }.json());
    ps.into_iter().map(|(t, ls)| {
        let mut n = 0;
        let ls = ls.into_iter().map(|l| if l.starts_with("F ") { n += l.matches(&block).count(); l.replace(&block, "") } else { l }).collect();
        assert_eq!(n, 1, "the flags' block, once");
        (t, ls)
    }).collect()
}
/// the same lines, or the first ones that are not
fn same(a: &[(u8, Vec<String>)], b: &[(u8, Vec<String>)], what: &str) {
    let d: Vec<_> = a.iter().zip(b).flat_map(|(x, y)| x.1.iter().zip(&y.1).filter(|(p, q)| p != q)).map(|(p, q)| { let i = p.bytes().zip(q.bytes()).position(|(a, b)| a != b).unwrap_or(0); let c = |s: &str| String::from_utf8_lossy(&s.as_bytes()[i.saturating_sub(160).min(s.len())..(i + 160).min(s.len())]).into_owned(); (p.chars().take(80).collect::<String>(), c(p), c(q)) }).collect();
    assert!(d.is_empty(), "{what}: {} lines differ: {:#?}", d.len(), &d[..d.len().min(3)]);
    assert_eq!(ra_digest(b), ra_digest(a), "{what}");
}
#[test]
fn dip100_golden_absent_off_log_and_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    // list 1: some of the tape's own wallets; list 2: many of them
    let (txs, _) = dip26_tests::gtapes(312).expect("testdata/presend_parity.json");
    let mut us: Vec<Pk> = txs.iter().flat_map(|x| x.3.trades.iter().map(|t| t.user)).collect(); us.sort(); us.dedup();
    let l1 = file("d100gold_l1", serde_json::json!(us.iter().step_by(9).map(b58).collect::<Vec<_>>()).to_string().as_bytes());
    let mut w2: Vec<String> = us.iter().map(b58).collect(); w2.extend(wallets(1_000));
    let l2 = file("d100gold_l2", &body(now_s(), 0, &w2));
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let fl = ["--presend-live-botdepth2", "8:100", "--presend-live-botdepth2-list", l2.as_str()];
    let b0 = passes(&l1, &[], CTL_R124ISH);
    let base = ra_digest(&b0);
    assert!(base.2 > 0 && base.3 > 0, "{base:?}");
    let b1 = passes(&l1, &[], CTL_R124ISH);
    same(&b0, &b1, "two passes of the same run WITHOUT the part");
    same(&b0, &cfg_cut(&l2, passes(&l1, &fl, CTL_R124ISH)), "the flags, no key: the same bytes as without them");
    same(&b0, &cfg_cut(&l2, passes(&l1, &fl, &with(r#""botdepth2": "off""#))), "the flags, the key off: the same bytes");
    for k in ["log", "live"] {
        let mut n = 0;
        let ps: Vec<(u8, Vec<String>)> = cfg_cut(&l2, passes(&l1, &fl, &with(&format!(r#""botdepth2": "{k}""#)))).into_iter().map(|(t, ls)| (t, ls.into_iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().unwrap_or("").starts_with("botdepth2") || v.get("dip100").is_some() { n += 1; return None; }
                assert!(v.get("botdepth2").is_none(), "no other record is touched in log: {v}");
            }
            if let Some(j) = l.strip_prefix("F ") { return Some(format!("F {}", cut_key(j, "dip100_botdepth2").unwrap_or_else(|| j.to_string()))); }
            if l.starts_with("L ") { if l.contains("LEDGER MODES dip100") || l.contains(NAME) && !l.contains(" | ") { n += 1; return None; } if let Some(i) = l.find(" | BOT DEPTH 2 ") { let rest = l[i + 3..].find(" | ").map(|k| l[i + 3 + k..].to_string()).unwrap_or_default(); return Some(format!("{}{rest}", &l[..i])); } }
            Some(l)
        }).collect())).collect();
        eprintln!("dip100 golden, {k}: {n} own records / lines cut, {} lines left", ps.iter().map(|p| p.1.len()).sum::<usize>());
        if let Ok(dir) = std::env::var("DIP100_DUMP") { for (n, v) in [("base", passes(&l1, &[], CTL_R124ISH)), ("got", ps.clone())] { std::fs::write(format!("{dir}/{n}.txt"), v.iter().map(|(t, l)| format!("== {t}\n{}\n", l.join("\n"))).collect::<String>()).unwrap(); } }
        assert!(n >= 2);
        same(&b0, &ps, &format!("{k} (live is held at the first read) must not change any other record"));
    }
    for f in [l1, l2] { let _ = std::fs::remove_file(f); }
}

/// THE COUNT in a window's copy, as the executed feed brings it
#[test]
fn dip100_the_count() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = ctx("d100c", "/nonexistent/l2.json");
    keys(&mut c, r#""botdepth2": "log""#);
    give(&mut c, 1_200, 1.0);
    let mut z = c.token(90, 1000, &[]);
    let mut t = c.token(3, 1000, &[(BAD, 7.0), (X, 8.0)]);
    // six listed wallets, one of them twice, and one that is not listed; then the dump that arms a RE-ARM window
    for (i, u) in [lw(1), lw(2), lw(3), lw(4), lw(5), lw(6), lw(6), [0x99; 32]].iter().enumerate() { let e = t.buy(*u, 10_000_000); c.tx(1001, 10 + i as u64, vec![e], vec![]); }
    let d = t.sell_tok(BAD, t93::pct(7.0)); c.tx(1002, 5, vec![d], vec![]);
    c.clock(&mut z, 1003, 1005);
    let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("no window: {:?}", c.recs.iter().rev().take(5).collect::<Vec<_>>()));
    let n = |c: &Ctx, s: u64| c.p.sh.f47.gl.count(w, s);
    assert_eq!((n(&c, 1005), n(&c, 1101), n(&c, 1102)), (Some(6), Some(6), Some(0)), "distinct wallets of [slot - 100, slot]");
    // the window's copy follows the feed
    for i in 7..10 { let e = t.sell_tok(lw(1), 1_000_000); let _ = e; let e = t.buy(lw(i), 10_000_000); c.tx(1006, i as u64, vec![e], vec![]); }
    assert_eq!((n(&c, 1006), n(&c, 1106), n(&c, 1107)), (Some(9), Some(3), Some(0)));
    // a new list without wallets 4 and up: they leave; a trade of theirs no longer counts
    let r = list_parse(&body(now_s(), 0, &[wallets(4), (5_000..6_200).map(|i| b58(&lw(i))).collect()].concat()), &USER, now_s());
    c.p.gl100_list_set(r);
    assert_eq!(n(&c, 1006), Some(3));
    // another arm's window, a window that is not there: not known
    assert_eq!(c.p.sh.f47.gl.count(w + 77, 1006), None);
    // off and on again: nothing is left of before
    keys(&mut c, ""); assert_eq!(n(&c, 1006), None);
}

/// THE SENDER THREAD, dry: the real loop
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip100_sender_thread() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 1_000; cfg.path_max_per_sec = 1_000;
    cfg.bd = Some(psbd::Gate::List { min: 3, slots: 100 });
    let key = SigningKey::from_bytes(&[0x64; 32]);
    let user = key.verifying_key().to_bytes();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }]);
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.bd.live.store(true, Ordering::SeqCst);
    const Z: u64 = 600_000;
    let mk = |b: u8| -> Pk { [b; 32] };
    let (l, n) = (mk(1), mk(2)); // the listed rival tries token 1, nobody tries token 2
    let mut book = rt::Book::new(Arc::new(List { m: [(rt::head(&R1), 0.001)].into_iter().collect(), made: 1, to_slot: 1 }), &[]);
    let (g, r) = (&sh.f47.gl, &sh.f47.rec);
    let now = arbx::fast::mono_ns();
    // id, token, RE-ARM, wallets of list 1 / list 2, a known whale / a history, the curve's bounce, known to the RECORD rules
    let ws: [(u64, Pk, bool, u64, u32, bool, f64, bool); 12] = [
        (1, l, false, 5, 0, true, 1.0, true),    // enough of list 1: sent as always
        (2, l, false, 0, 8, true, 1.0, true),    // T2: held by list 1, enough of list 2
        (3, l, false, 0, 7, true, 1.0, true),    // one too few
        (4, l, true, 2, 9, true, 1.02, true),    // RA: a history, a rival, a bounce
        (5, n, true, 2, 9, true, 1.02, true),    // RA: no listed rival
        (6, l, true, 2, 9, true, 1.004, true),   // RA: no bounce
        (7, l, false, 0, 9, false, 1.0, true),   // T2: a new whale
        (8, l, true, 0, 9, false, 1.02, true),   // RA: a dumper without a history
        (9, l, false, 0, 9, true, 1.0, false),   // the RECORD rules do not know the window
        (10, l, false, 0, 255, true, 1.0, true), // not a window of this part (another arm's)
        (11, l, true, 0, 0, true, 1.02, true),   // nobody
        (12, l, true, 5, 9, true, 1.02, true)];  // both lists: sent as always
    for &(id, m, ra, _, n2, ok, vr, rec) in &ws {
        let v0 = 40_000_000_000u64;
        if rec { r.wins.write().unwrap().insert(id, W91::test(id, m, WinIn { ra, wh_ok: ra || ok, hist_ok: !ra || ok }, v0, book.ensure(&m, Z), VHist::new(Z - 5, (v0 as f64 * vr) as u64))); }
        if n2 != 255 { g.reg(id, m, psbd::Slots::from_iter((0..n2 as u64).map(|i| Z + i))); }
    }
    let feed = |book: &mut rt::Book, s: u64| { book.add(s, rt::head(&R1), &[l], 1, Kind::Early); r.last_ns.store(arbx::fast::mono_ns(), Ordering::Relaxed); };
    // the record rules live (as r146), their release off
    r.set(&RKeys { gate: M3::Live, nob: M3::Live, ..RKeys::default() }, 700_000_000);
    r.list_ok.store(true, Ordering::Relaxed);
    { let mut w = sh.wins.lock().unwrap(); for &(id, m, ra, n1, ..) in &ws {
        let mut x = gold::gold_win(id, ra, None, 0);
        x.mint = m; x.st_ns = now; x.en_slot = Z + 80; x.pace = pl::Pace::new(now, 12, 60_000_000); x.spend = 300_000_000;
        x.bd = Some(psbd::Snap { a: psbd::Slots::from_iter((0..n1).map(|i| Z + i)), b: Default::default(), warm: true });
        w.push(x);
    } }
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    feed(&mut book, Z + 11); feed(&mut book, Z + 12);
    sh.slot.store(Z + 13, Ordering::Relaxed);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let mut recs: Vec<serde_json::Value> = Vec::new();
    let run = |ms: u64, recs: &mut Vec<serde_json::Value>| { let t = Instant::now(); while t.elapsed() < Duration::from_millis(ms) { for o in orx.try_iter() { if let POut::Rec(v) = o { recs.push(v); } } std::thread::sleep(Duration::from_millis(2)); } };
    let sent = |recs: &[serde_json::Value], s: u64| -> Vec<u64> { (1..=12).filter(|w| recs.iter().any(|r| r["ev"] == "presend_attempt" && r["w"] == *w && r["slot"] == s)).collect() };
    let would = |recs: &[serde_json::Value], s: u64| -> Vec<(u64, bool)> { let mut v: Vec<(u64, bool)> = recs.iter().filter(|r| r["ev"] == "botdepth2_slot" && r["slot"] == s).map(|r| (r["w"].as_u64().unwrap(), r["released"].as_bool().unwrap())).collect(); v.sort(); v };
    let step = |s: u64, book: &mut rt::Book, recs: &mut Vec<serde_json::Value>| { feed(book, s - 2); feed(book, s - 1); sh.slot.store(s, Ordering::Relaxed); run(200, recs); };
    // OFF
    run(200, &mut recs);
    assert_eq!(sent(&recs, Z + 13), vec![1, 12], "off: list 1 alone decides: {:?}", sh.skips.lock().unwrap());
    assert!(!recs.iter().any(|r| r.to_string().contains("botdepth2")));
    // LOG: the same tries go out; what would be released is written down, once per window and slot, with why not on the withheld records
    g.set(M3::Log, 8, 100); g.ok_set(true);
    step(Z + 16, &mut book, &mut recs);
    assert_eq!(sent(&recs, Z + 16), vec![1, 12], "log never sends");
    assert_eq!(would(&recs, Z + 16), vec![(2, false), (4, false)]);
    let why = |recs: &[serde_json::Value], w: u64, s: u64| recs.iter().find(|r| r["ev"] == "presend_live_botdepth_withheld" && r["w"] == w && r["slot"] == s).map(|r| r["bd2"].clone()).unwrap_or_default();
    assert_eq!((3..=9).filter(|w| *w != 4).map(|w| why(&recs, w, Z + 16)["why"].as_str().unwrap_or("-").to_string()).collect::<Vec<_>>(), ["few", "no_rival", "no_bounce", "new_whale", "no_history", "no_rec"]);
    assert_eq!((why(&recs, 3, Z + 16)["n"].as_u64(), why(&recs, 2, Z + 16)["why"].as_str(), why(&recs, 10, Z + 16).is_null()), (Some(7), Some(""), true));
    // LIVE
    g.set(M3::Live, 8, 100);
    let held0 = sh.bd.withheld[0].load(Ordering::Relaxed) + sh.bd.withheld[1].load(Ordering::Relaxed);
    step(Z + 20, &mut book, &mut recs);
    assert_eq!(sent(&recs, Z + 20), vec![1, 2, 4, 12], "live: enough of list 2 and past every rule: {:?}", sh.skips.lock().unwrap());
    assert_eq!(would(&recs, Z + 20), vec![(2, true), (4, true)]);
    for w in [2u64, 4] { for a in recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == w) { assert!(a["botdepth"]["block"] == true && a["botdepth2"]["n"].as_u64() >= Some(8) && a["dry"] == true && a["spend"] == 300_000_000, "{a}"); } }
    assert!(recs.iter().filter(|r| r["ev"] == "presend_attempt" && (r["w"] == 1 || r["w"] == 12)).all(|r| r.get("botdepth2").is_none()));
    let sk = sh.skips.lock().unwrap().clone();
    let held1 = sh.bd.withheld[0].load(Ordering::Relaxed) + sh.bd.withheld[1].load(Ordering::Relaxed);
    assert!(held1 > held0 && held1 as usize == sk["botdepth_withheld"] as usize, "a released try is not in the gate's withheld count");
    // the count ages out of the window: slot Z + 110 sees none of the old trades (their window would be over; the count alone)
    assert_eq!((g.count(2, Z + 100), g.count(2, Z + 105)), (Some(8), Some(3)));
    // NO USABLE LIST while live; the rivals' record unusable: nothing is released (list 1 as ever)
    g.ok_set(false);
    step(Z + 24, &mut book, &mut recs);
    assert_eq!((sent(&recs, Z + 24), why(&recs, 2, Z + 24)["why"].as_str()), (vec![1, 12], Some("no_list")));
    g.ok_set(true); r.list_ok.store(false, Ordering::Relaxed);
    step(Z + 28, &mut book, &mut recs);
    assert_eq!((sent(&recs, Z + 28), why(&recs, 4, Z + 28)["why"].as_str()), (vec![1, 12], Some("rec_open")), "the rules cannot be read: not released");
    r.list_ok.store(true, Ordering::Relaxed);
    // the three rules at log in the run: the extra tries must pass them all the same
    r.set(&RKeys { gate: M3::Log, nob: M3::Log, ..RKeys::default() }, 700_000_000);
    step(Z + 32, &mut book, &mut recs);
    assert_eq!(sent(&recs, Z + 32), vec![1, 2, 4, 12]);
    // a position is open: nothing at all
    sh.pause_pos.store(true, Ordering::Relaxed);
    step(Z + 36, &mut book, &mut recs);
    assert!(sent(&recs, Z + 36).is_empty());
    sh.pause_pos.store(false, Ordering::Relaxed);
    // off again
    g.set(M3::Off, 8, 100);
    step(Z + 40, &mut book, &mut recs);
    assert_eq!(sent(&recs, Z + 40), vec![1, 12]);
    sh.wins.lock().unwrap().clear();
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    assert!(arx.try_iter().next().is_none(), "dry: nothing registered, nothing sent");
}

/// a released try that fills says so on the fill
#[test]
fn dip100_fill_record_and_status() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = ctx("d100r", "/nonexistent/l2.json");
    keys(&mut c, r#""botdepth2": "log""#); keys(&mut c, r#""botdepth2": "live""#);
    give(&mut c, 1_200, 1.0);
    let mut z = c.token(90, 1000, &[]);
    let mut t = c.token(3, 1000, &[(BAD, 7.0), (X, 8.0)]);
    for i in 1..=9 { let e = t.buy(lw(i), 10_000_000); c.tx(1001, 10 + i as u64, vec![e], vec![]); }
    let d = t.sell_tok(BAD, t93::pct(7.0)); c.tx(1002, 5, vec![d], vec![]);
    c.clock(&mut z, 1003, 1005);
    let w = c.p.armed[&t.mint];
    let g = &c.p.sh.f47.gl;
    // the sender's part of a released try, by hand (try 1 is not released, try 2 is)
    let sg1 = { let m = t.mint; c.attempt(w, m, 1005) };
    let _ = sg1;
    c.p.sh.f47.gl.note(w, c.seq as u32 + 1, 1005, 9);
    let sg = { let m = t.mint; c.attempt(w, m, 1005) };
    c.fill(&mut t, sg, 1006, 8, 290_000_000);
    let f = c.ev("presend_live_fill").pop().unwrap_or_else(|| panic!("no fill: {:?}", c.recs.iter().rev().take(4).collect::<Vec<_>>()));
    assert_eq!(f["botdepth2"], serde_json::json!({"n": 9, "min": 8, "slot": 1005}));
    assert!(c.p.gl100_status().contains("BOT DEPTH 2 LIVE") && c.p.gl100_finish().unwrap()["fills"] == 1);
}

/// the added work (printed with --nocapture)
#[test]
fn dip100_speed() {
    let g = GlSh::default();
    g.set(M3::Log, 8, 100); g.ok_set(true);
    for i in 0..60 { g.reg(i, [i as u8; 32], psbd::Slots::from_iter((0..16).map(|k| 1_000 + k))); }
    let t0 = Instant::now();
    let mut s = 0u64;
    for i in 0..1_000_000u64 { s += g.count(i % 60, 1_050).unwrap() as u64; }
    eprintln!("dip100: one count in the sender {:.0} ns ({s})", t0.elapsed().as_nanos() as f64 / 1e6);
}
