// ===================================================================================================================
// dip62r tests (12-03): the regular arm's hot keys (regctl.rs): "regular" paper | live | off, "regular_size", the budgets
// "regular_max_fills" / "regular_loss_cap" / "regular_fee_cap"; the first-read "live" held at paper; a budget sends it back to paper;
// absent keys = dip62q (no record, no line, no state); the run's --max-buys does not count these fills; the realized hook.
// ===================================================================================================================
use super::regctl::*;
use super::pslive::ps55_mh1::Kv;

const SOL: u64 = 1_000_000_000;
const SPEND: u64 = 696_000_000;

fn reg(start: &'static str) -> Reg { Reg::new(start, SPEND, SOL, None) }
fn put(r: &mut Reg, j: &str) -> Vec<Out> { r.apply(ctl_parse(j.as_bytes(), SOL), "/ctl.json") }
fn evs(o: &[Out]) -> Vec<String> { o.iter().map(|x| format!("{}:{}", x.rec["ev"].as_str().unwrap_or(""), x.rec["ok"])).collect() }

#[test]
fn dip62r_parse_every_key() {
    let c = ctl_parse(br#"{"regular": "live", "regular_size": 0.2, "regular_max_fills": 12, "regular_loss_cap": 0.05, "regular_fee_cap": 0.02}"#, SOL).unwrap();
    assert_eq!(c.mode, Kv::Val(RMode::Live));
    assert_eq!(c.size, Kv::Val(200_000_000));
    assert_eq!(c.fills, Kv::Val(12));
    assert_eq!(c.loss, Kv::Val(50_000_000));
    assert_eq!(c.fee, Kv::Val(20_000_000));
    assert!(c.errs.is_empty() && c.any);
    for (m, want) in [("paper", RMode::Paper), ("off", RMode::Off), ("live", RMode::Live)] {
        assert_eq!(ctl_parse(format!("{{\"regular\": \"{m}\"}}").as_bytes(), SOL).unwrap().mode, Kv::Val(want));
    }
    // absent / null = absent; other keys do not count
    let c = ctl_parse(br#"{"hm1": "live", "regular": null}"#, SOL).unwrap();
    assert_eq!((c.mode, c.size, c.fills, c.loss, c.fee, c.any), (Kv::Absent, Kv::Absent, Kv::Absent, Kv::Absent, Kv::Absent, false));
    assert!(ctl_parse(b"[1]", SOL).is_err() && ctl_parse(b"not json", SOL).is_err());
}

#[test]
fn dip62r_parse_refuses_bad_values() {
    for (j, k) in [(r#"{"regular": "LIVE"}"#, K_MODE), (r#"{"regular": 1}"#, K_MODE), (r#"{"regular": "log"}"#, K_MODE),
                   (r#"{"regular_size": 0}"#, K_SIZE), (r#"{"regular_size": -0.1}"#, K_SIZE), (r#"{"regular_size": 1.01}"#, K_SIZE), (r#"{"regular_size": "0.2"}"#, K_SIZE),
                   (r#"{"regular_max_fills": 0}"#, K_FILLS), (r#"{"regular_max_fills": 2.5}"#, K_FILLS), (r#"{"regular_max_fills": 100001}"#, K_FILLS),
                   (r#"{"regular_loss_cap": 0}"#, K_LOSS), (r#"{"regular_loss_cap": 11}"#, K_LOSS), (r#"{"regular_fee_cap": "x"}"#, K_FEE), (r#"{"regular_fee_cap": 0.0001}"#, K_FEE)] {
        let c = ctl_parse(j.as_bytes(), SOL).unwrap();
        assert_eq!(c.errs.len(), 1, "{j}");
        assert_eq!(c.errs[0].0, k, "{j}");
    }
    // the size is capped by --max-sol when the run sends
    let c = ctl_parse(br#"{"regular_size": 0.3}"#, 250_000_000).unwrap();
    assert_eq!(c.size, Kv::Bad);
    assert!(c.errs[0].1.contains("--max-sol"), "{:?}", c.errs);
    assert_eq!(ctl_parse(br#"{"regular_size": 0.25}"#, 250_000_000).unwrap().size, Kv::Val(250_000_000));
}

#[test]
fn dip62r_absent_keys_are_dip62q() {
    for start in ["paper", "live", "off"] {
        let mut r = reg(start);
        assert!(put(&mut r, "{}").is_empty(), "{start}");
        assert!(put(&mut r, r#"{"hm1": "live", "devx": "log", "predl7": "live"}"#).is_empty(), "{start}");
        assert!(!r.live() && !r.off() && !r.used);
        assert_eq!(r.mode, RMode::Paper);
        assert_eq!((r.size, r.max_fills, r.loss_cap, r.fee_cap), (SPEND, FILLS_DEF, LOSS_DEF, FEE_DEF));
        assert_eq!((FILLS_DEF, LOSS_DEF, FEE_DEF), (30, 150_000_000, 100_000_000));
        assert_eq!(r.line(), "");
        assert!(r.json().is_none());
        // a bad file changes nothing and says nothing here (the other readers report it)
        assert!(r.apply(ctl_parse(b"{oops", SOL), "/ctl.json").is_empty());
    }
    // no control file: nothing is ever read
    let mut r = reg("paper");
    assert!(r.check(true).is_empty() && r.check(false).is_empty());
}

#[test]
fn dip62r_first_read_live_is_held_at_paper() {
    let mut r = reg("paper");
    let o = put(&mut r, r#"{"regular": "live"}"#);
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:false"]);
    assert_eq!(o[0].rec["err"], "held");
    assert_eq!(o[0].rec["kept"], "paper");
    assert_eq!(o[0].rec["dip62r"], true);
    assert!(o[0].line.contains("HELD at paper") && o[0].line.contains("write \"paper\", then \"live\""), "{}", o[0].line);
    assert!(!r.live() && r.held && r.used);
    // the same file again: still paper, nothing said
    assert!(put(&mut r, r#"{"regular": "live"}"#).is_empty());
    assert!(!r.live());
    // a bad value does not release it
    let o = put(&mut r, r#"{"regular": "yes"}"#);
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:false"]);
    assert!(put(&mut r, r#"{"regular": "live"}"#).is_empty());
    assert!(!r.live());
    // "paper", then "live": live
    assert!(put(&mut r, r#"{"regular": "paper"}"#).is_empty(), "paper -> paper is no change");
    let o = put(&mut r, r#"{"regular": "live"}"#);
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:true"]);
    assert_eq!(o[0].rec["dip62r"]["regular"], "live");
    assert_eq!(o[0].rec["was"]["dip62r"]["regular"], "paper");
    assert!(o[0].line.starts_with("  PRESEND LIVE LEDGER MODES dip62r: regular \"paper\" -> \"live\""), "{}", o[0].line);
    assert!(r.live());
    // a live run's first read without the key, then live: live at once (only a FIRST-read live is held)
    let mut r = reg("paper");
    assert!(put(&mut r, "{}").is_empty());
    put(&mut r, r#"{"regular": "live"}"#);
    assert!(r.live());
}

#[test]
fn dip62r_bad_value_keeps_the_old_and_absent_goes_back_to_default() {
    let mut r = reg("paper");
    put(&mut r, "{}");
    put(&mut r, r#"{"regular": "live", "regular_size": 0.2, "regular_max_fills": 5}"#);
    assert!(r.live());
    assert_eq!((r.size, r.max_fills), (200_000_000, 5));
    let o = put(&mut r, r#"{"regular": "on", "regular_size": 3, "regular_max_fills": 5}"#);
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:false", "presend_live_ledger_mode:false"]);
    assert!(o.iter().all(|x| x.line.contains("REFUSED") && x.line.contains("the old value stays")));
    assert!(r.live());
    assert_eq!(r.size, 200_000_000);
    // absent keys: back to the defaults (paper, the start size, the default budgets)
    let o = put(&mut r, "{}");
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:true"]);
    assert!(o[0].line.contains("no new real regular buy"), "{}", o[0].line);
    assert!(!r.live());
    assert_eq!((r.size, r.max_fills), (SPEND, FILLS_DEF));
    // off
    put(&mut r, r#"{"regular": "off"}"#);
    assert!(r.off() && !r.live());
}

#[test]
fn dip62r_keys_refused_unless_the_run_started_paper() {
    for start in ["live", "off"] {
        let mut r = reg(start);
        let o = put(&mut r, r#"{"regular": "live", "regular_size": 0.2}"#);
        assert_eq!(evs(&o), vec!["presend_live_ledger_mode:false"]);
        let e = o[0].rec["err"].as_str().unwrap();
        assert!(e.contains(&format!("--dip-regular {start}")) && e.contains("--dip-regular paper"), "{e}");
        assert!(!r.live() && !r.off());
        put(&mut r, r#"{"regular": "paper"}"#);
        put(&mut r, r#"{"regular": "live"}"#);
        assert!(!r.live(), "never live in a run started {start}");
        let o = put(&mut r, r#"{"regular": "off"}"#);
        assert!(!r.off() && o.len() == 1);
    }
}

#[test]
fn dip62r_size_default_and_cap() {
    let mut r = reg("paper");
    put(&mut r, r#"{"regular_size": 0.2}"#);
    assert_eq!(r.size, 200_000_000);
    put(&mut r, "{}");
    assert_eq!(r.size, SPEND, "absent = the start's --spend-lamports");
    // a start size above the arm's 1 SOL ceiling / --max-sol is cut to it
    assert_eq!(Reg::new("paper", 1_500_000_000, 2 * SOL, None).size, SOL);
    assert_eq!(Reg::new("paper", 700_000_000, 500_000_000, None).size, 500_000_000);
}

fn live_with(budgets: &str) -> Reg {
    let mut r = reg("paper");
    put(&mut r, "{}");
    put(&mut r, &format!(r#"{{"regular": "live"{budgets}}}"#));
    assert!(r.live());
    r
}

#[test]
fn dip62r_fill_budget_trips_back_to_paper() {
    let mut r = live_with(r#", "regular_max_fills": 2"#);
    assert!(r.on_fill().is_empty());
    let o = r.on_fill();
    assert_eq!(evs(&o), vec!["regular_live_budget:null", "presend_live_ledger_mode:true"]);
    assert_eq!(o[0].rec["budget"], "max_fills");
    assert_eq!(o[0].alert.as_ref().map(|a| a.0), Some("max_fills"));
    assert!(o[0].line.starts_with("  REGULAR LIVE BUDGET REACHED (max_fills: 2 fills >= 2): REGULAR goes back to PAPER by itself; an open regular position finishes its exit. To continue: raise that budget's key, write \"regular\": \"paper\", then \"live\""), "{}", o[0].line);
    assert_eq!(o[1].rec["budget"], "max_fills");
    assert_eq!(o[1].rec["dip62r"]["regular"], "paper");
    assert!(!r.live() && r.held && r.latch == Some("max_fills") && r.trips == 1);
    // the file still says live: held
    assert!(put(&mut r, r#"{"regular": "live", "regular_max_fills": 2}"#).is_empty());
    assert!(!r.live());
    // paper, then live WITHOUT raising the budget: straight back to paper
    put(&mut r, r#"{"regular": "paper", "regular_max_fills": 2}"#);
    let o = put(&mut r, r#"{"regular": "live", "regular_max_fills": 2}"#);
    assert!(evs(&o).contains(&"regular_live_budget:null".to_string()), "{:?}", evs(&o));
    assert!(!r.live() && r.trips == 2);
    // raise it, paper, then live: live (the counters are lifetime: 2 of 3 used)
    put(&mut r, r#"{"regular": "paper", "regular_max_fills": 3}"#);
    put(&mut r, r#"{"regular": "live", "regular_max_fills": 3}"#);
    assert!(r.live() && r.latch.is_none());
    assert_eq!(r.fills, 2);
    assert_eq!(evs(&r.on_fill())[0], "regular_live_budget:null");
    // in paper the counters move but nothing trips
    let mut p = reg("paper");
    put(&mut p, "{}");
    for _ in 0..40 { assert!(p.on_fill().is_empty()); }
}

#[test]
fn dip62r_loss_and_fee_budgets_trip() {
    let mut r = live_with("");
    assert!(r.on_realized(-100_000_000).is_empty());
    assert!(r.on_realized(20_000_000).is_empty());
    let o = r.on_realized(-70_000_000);
    assert_eq!(o[0].rec["budget"], "loss_cap");
    assert!(!r.live());
    let mut r = live_with(r#", "regular_fee_cap": 0.001"#);
    assert!(r.on_failed(500_000).is_empty());
    assert!(r.on_failed(400_000).is_empty());
    let o = r.on_failed(100_000);
    assert_eq!(o[0].rec["budget"], "fee_cap");
    assert_eq!((r.failed, r.fee_failed), (3, 1_000_000));
    assert!(!r.live());
    r.on_not_landed();
    assert_eq!(r.not_landed, 1);
    let j = r.json().unwrap();
    assert_eq!(j["latch"], "fee_cap");
    assert!(r.line().contains("BUDGET REACHED: fee_cap"), "{}", r.line());
}

#[test]
fn dip62r_max_buys_does_not_count_regular_fills() {
    // --max-buys 0 = unlimited
    assert!(!max_buys_hit(0, 1_000, 0));
    // 3 landed buys, all hot regular fills: --max-buys 3 is not reached
    assert!(!max_buys_hit(3, 3, 3));
    assert!(!max_buys_hit(3, 5, 3));
    assert!(max_buys_hit(3, 6, 3));
    // without the arm (REG_LANDED 0) = dip62q
    assert!(max_buys_hit(3, 3, 0) && !max_buys_hit(3, 2, 0));
    assert_eq!(buys_for_max(2, 5), 0);
}

#[test]
fn dip62r_realized_hook() {
    let (a, b) = ([0xA7u8; 32], [0xB8u8; 32]);
    assert!(!rz_hook(&b, -5, "tx"), "not watched");
    rz_watch(a);
    assert!(!rz_hook(&b, -5, "tx"), "another mint");
    assert!(rz_hook(&a, -7, "tx"));
    assert!(!rz_hook(&a, -7, "tx"), "once");
    let d = rz_drain();
    assert!(d.contains(&(a, -7, "tx")), "{d:?}");
    assert!(!rz_drain().contains(&(a, -7, "tx")));
}

#[test]
fn dip62r_control_file_read() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("dip62r_test_ctl");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join("ctl.json");
    let _ = std::fs::remove_file(&f);
    let mut r = Reg::new("paper", SPEND, SOL, Some(f.to_string_lossy().into_owned()));
    // missing file = no keys
    assert!(r.check(true).is_empty());
    std::fs::write(&f, br#"{"regular": "live", "regular_size": 0.2}"#).unwrap();
    let o = r.check(true);
    assert!(r.live(), "{:?}", evs(&o));
    assert_eq!(r.size, 200_000_000);
    // within 10 s: not re-read
    std::fs::write(&f, br#"{"regular": "paper"}"#).unwrap();
    assert!(r.check(false).is_empty());
    assert!(r.live());
    assert!(!r.check(true).is_empty());
    assert!(!r.live());
    let _ = std::fs::remove_dir_all(&dir);
}
