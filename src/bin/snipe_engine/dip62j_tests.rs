// ===================================================================================================================
// dip62j tests (a child of dip52_tests: its helpers): the circuit breaker's PERCENT threshold ("2:14%:30:45": a loss counts when it
// is >= that share of the position's cost) and the hot key "breaker_spec"; a SOL rule with the key unused = dip62i
// ===================================================================================================================
use super::*;
use super::super::ps62j::{cost_of, ctl_parse as bk_parse};
use super::super::ps55_mh1::Kv;

const M: u64 = 60_000_000_000;

#[test]
fn dip62j_percent_spec_parse() {
    let b = Breaker::parse("2:14%:30:45").unwrap();
    assert_eq!(b, Breaker { n: 2, loss: 0, win_ns: 30 * M, pause_ns: 45 * M, bps: 1400 });
    assert_eq!((b.spec(), b.thr(), b.on()), ("2:14%:30:45".to_string(), "14%".to_string(), true));
    assert_eq!(b.desc(), "2 losses of >= 14% of the position's cost within 30 min -> no new buys for 45 min");
    let c = Breaker::parse("3:12.5%:10:15").unwrap();
    assert_eq!((c.bps, c.spec()), (1250, "3:12.5%:10:15".to_string()));
    assert_eq!(Breaker::parse("1:100%:1:1").unwrap().bps, 10_000);
    // the SOL rule is dip31's
    let s = Breaker::parse("2:0.069:30:60").unwrap();
    assert_eq!((s.bps, s.loss, s.spec()), (0, 69_000_000, "2:0.069:30:60".to_string()));
    assert_eq!(s.desc(), "2 losses of >= 0.069 SOL within 30 min -> no new buys for 60 min");
    assert_eq!(Breaker::default().desc(), "off");
    for bad in ["2:0%:30:45", "2:100.1%:30:45", "2:-5%:30:45", "2:%:30:45", "2:14%%:30:45", "2:x%:30:45", "0:14%:30:45", "2:14%:0:45", "2:14%:30:0", "2:14%:30", "2:0.001%:30:45", "2:14 %:30:45", "2:1.5:30:45"] {
        assert!(Breaker::parse(bad).is_err(), "{bad}");
    }
    // the start flag: the start record names the rule as given
    let c = cfg(&["--presend-live-breaker", "2:14%:30:45"]).unwrap().unwrap();
    assert!(c.breaker.on() && c.breaker.bps == 1400 && c.json()["breaker"] == "2:14%:30:45");
    assert!(cfg(&["--presend-live-breaker", "2:140%:30:45"]).is_err());
}

/// THE RULE: a loss counts against the position's COST (percent) or in SOL; the trip, its pause, the empty window after it
#[test]
fn dip62j_percent_hit_and_trip() {
    let b = Breaker::parse("2:14%:30:45").unwrap();
    let cost = 687_000_000u64;
    assert!(b.hit(-96_180_000, cost), "exactly 14%");
    assert!(!b.hit(-96_179_999, cost), "a hair under 14%");
    assert!(b.hit(-147_004_206, 652_000_000) && b.hit(-61_915_000, 346_000_000), "a PD7 loss of 18% counts as a T2 one does");
    assert!(!b.hit(-40_000_000, 346_000_000) && !b.hit(50_000_000, cost) && !b.hit(0, cost), "11.6% / a win / flat: never");
    assert!(!b.hit(-500_000_000, 0), "no cost known: a percent rule never counts");
    let s = Breaker::parse("2:0.069:30:60").unwrap();
    assert!(s.hit(-69_000_000, 0) && !s.hit(-68_999_999, 0) && s.hit(-69_000_000, cost), "the SOL rule ignores the cost");
    // the position's cost from its buys' tx answers
    assert_eq!(cost_of(&[(Some((-650_000_000, 5_000, true)), 700_000_000), (None, 300_000_000)]), 950_000_000, "a found buy: its payer delta; not found: the estimate");
    assert_eq!(cost_of(&[(Some((12, 0, true)), 5)]), 0);
    assert_eq!(cost_of(&[]), 0);
    // two 18% losses 12 min apart (a 13% one between them is not counted): trips; the pause; the window starts empty
    let c = Ctx::new(&["--presend-live-breaker", "2:14%:30:45"]);
    let sh = &c.p.sh;
    let t0 = 1_000 * M;
    assert_eq!(breaker_note_c(sh, &b, -118_000_000, 652_000_000, t0), None, "one: not yet");
    assert_eq!(breaker_note_c(sh, &b, -45_000_000, 346_000_000, t0 + 5 * M), None, "13%: not counted");
    assert_eq!(breaker_note_c(sh, &b, 300_000_000, cost, t0 + 6 * M), None, "a win neither counts nor resets");
    assert_eq!(breaker_note_c(sh, &b, -62_000_000, 346_000_000, t0 + 12 * M), Some(2), "the second >= 14% within 30 min: trips");
    assert_eq!((sh.brk_until.load(Ordering::SeqCst), sh.brk_trips.load(Ordering::SeqCst)), (t0 + 57 * M, 1));
    assert_eq!(breaker_note_c(sh, &b, -147_000_000, 652_000_000, t0 + 18 * M), None, "the window starts empty after a trip");
    // out of the window: 31 min apart never trips
    sh.brk_losses.lock().unwrap().clear();
    assert_eq!(breaker_note_c(sh, &b, -118_000_000, 652_000_000, t0 + 100 * M), None);
    assert_eq!(breaker_note_c(sh, &b, -118_000_000, 652_000_000, t0 + 131 * M), None);
    // dip31's entry point (no cost): a percent rule never counts through it; a SOL rule does as before
    assert_eq!(breaker_note(sh, &b, -900_000_000, t0 + 132 * M), None);
}

/// THE HOT KEY "breaker_spec": the rule in force; a bad value refused; absent = the start flag; refused on a run without a breaker
#[test]
fn dip62j_hot_spec_key() {
    assert_eq!(bk_parse(br#"{"breaker": "log"}"#).unwrap(), (Kv::Absent, None));
    assert_eq!(bk_parse(br#"{"breaker_spec": null}"#).unwrap(), (Kv::Absent, None));
    assert_eq!(bk_parse(br#"{"breaker_spec": "2:14%:30:45"}"#).unwrap().0, Kv::Val(Breaker::parse("2:14%:30:45").unwrap()));
    for bad in [&br#"{"breaker_spec": "2:14:30"}"#[..], br#"{"breaker_spec": 5}"#, br#"{"breaker_spec": "live"}"#, br#"{"breaker_spec": "2:0%:30:45"}"#] {
        let (kv, e) = bk_parse(bad).unwrap();
        assert!(kv == Kv::Bad && e.is_some(), "{}", String::from_utf8_lossy(bad));
    }
    assert!(bk_parse(b"[]").is_err());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&["--presend-live-breaker", "2:0.069:30:60"]);
    let start = Breaker::parse("2:0.069:30:60").unwrap();
    assert_eq!(c.p.bk62_cur(), start);
    assert!(c.p.fs_map().get("breaker_spec").is_none() && c.p.bk62_finish().is_none(), "unused: dip62i's filter state and run_end");
    assert!(c.p.status().contains("BREAKER 2:0.069:30:60: trips 0"), "{}", c.p.status());
    // the key absent / the same rule: nothing
    c.p.bk62_ctl_apply(bk_parse(br#"{"breaker": "log"}"#), "test"); c.p.bk62_ctl_apply(bk_parse(br#"{"breaker_spec": "2:0.069:30:60"}"#), "test"); c.pump();
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip62j").is_none()));
    // a counted loss under the old rule, then the percent rule by the key: in force at once, the counted losses start again
    assert_eq!(breaker_note_c(&c.p.sh, &start, -80_000_000, 650_000_000, 1_000 * M), None);
    assert_eq!(c.p.sh.brk_losses.lock().unwrap().len(), 1);
    c.p.bk62_ctl_apply(bk_parse(br#"{"breaker_spec": "2:14%:30:45"}"#), "test"); c.pump();
    let pct = Breaker::parse("2:14%:30:45").unwrap();
    assert_eq!((c.p.bk62_cur(), c.p.sh.brk_losses.lock().unwrap().len()), (pct, 0));
    let m = c.ev("presend_live_ledger_mode");
    assert!(m.iter().any(|r| r["ok"] == true && r["dip62j"]["breaker_spec"] == "2:14%:30:45" && r["was"]["dip62j"]["breaker_spec"] == "2:0.069:30:60"), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("dip62j: breaker_spec 2:0.069:30:60 -> 2:14%:30:45") && l.contains("14% of the position's cost")), "{:?}", c.lines);
    assert_eq!(c.p.fs_map().get("breaker_spec"), Some(&serde_json::json!("2:14%:30:45")));
    assert!(c.p.status().contains("BREAKER 2:14%:30:45: trips 0"), "{}", c.p.status());
    // a bad value: refused, the rule stays
    c.p.bk62_ctl_apply(bk_parse(br#"{"breaker_spec": "2:14:30"}"#), "test"); c.pump();
    assert_eq!((c.p.bk62_cur(), c.p.d62j.ctl_errors), (pct, 1));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "breaker_spec" && r["kept"] == "2:14%:30:45"));
    // the key gone: back to the start flag's rule
    c.p.bk62_ctl_apply(bk_parse(b"{}"), "test"); c.pump();
    assert_eq!(c.p.bk62_cur(), start);
    assert_eq!(c.p.bk62_finish().unwrap()["ctl_changes"], 2);
    // a run WITHOUT the breaker: the key cannot create one
    let mut c0 = Ctx::new(&[]);
    assert!(!c0.p.bk62_cur().on());
    c0.p.bk62_ctl_apply(bk_parse(br#"{"breaker_spec": "2:14%:30:45"}"#), "test"); c0.pump();
    assert!(!c0.p.bk62_cur().on() && c0.p.d62j.ctl_errors == 1);
    assert!(c0.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "breaker_spec"));
    assert!(c0.p.fs_map().get("breaker_spec").is_none() && !c0.p.status().contains("BREAKER"));
}
