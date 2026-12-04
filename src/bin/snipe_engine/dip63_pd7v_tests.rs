// ===================================================================================================================
// dip63 tests (a child of dip62k_tests: its helpers): "pd7v6_exit_slots" / "pd7v4_exit_slots" (1..=40): absent = the fixed exits
// (pd7v6 1, pd7v4 2); a value moves a LIVE variant position's slot timer (exit_of -> pd7_exit / the wall backstop), the paper keeps the
// fixed ones; a bad value is refused (dip63 line + record) and the old one stays; dip62k's own change record is untouched
// ===================================================================================================================
use super::*;

#[test]
fn dip63_pd7v_exit_keys_parse() {
    let c = v_parse(br#"{"pd7v4_exit_slots": 1, "pd7v6_exit_slots": 40}"#, S).unwrap();
    assert_eq!((c.exit.clone(), c.exit_errs.len(), c.errs.len()), ([Kv::Val(40), Kv::Val(1)], 0, 0));
    let c = v_parse(br#"{"pd7v4_exit_slots": 0, "pd7v6_exit_slots": 41}"#, S).unwrap();
    assert_eq!((c.exit.clone(), c.exit_errs.len(), c.errs.len()), ([Kv::Bad, Kv::Bad], 2, 0), "refusals of their own (dip63), not dip62k's");
    assert!(c.exit_errs[0].1.contains("1..40"), "{:?}", c.exit_errs);
    for bad in [r#"{"pd7v4_exit_slots": "1"}"#, r#"{"pd7v4_exit_slots": 1.5}"#, r#"{"pd7v4_exit_slots": -1}"#, r#"{"pd7v4_exit_slots": true}"#] {
        assert_eq!(v_parse(bad.as_bytes(), S).unwrap().exit[1], Kv::Bad, "{bad}");
    }
    assert_eq!(v_parse(br#"{"pd7v4_exit_slots": null}"#, S).unwrap().exit, [Kv::Absent, Kv::Absent]);
    assert_eq!(v_parse(b"{}", S).unwrap().exit, [Kv::Absent, Kv::Absent]);
    assert_eq!((ps62k::KEYS_EXIT, p7::V_EXIT), (["pd7v6_exit_slots", "pd7v4_exit_slots"], [1, 2]), "the order of KEYS: pd7v6 (var 1), pd7v4 (var 2)");
}

#[test]
fn dip63_pd7v_exit_keys_on_the_probe() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let lf = list_file("d63exit", &[w(0x61)]);
    let mut c = Ctx::with(cfg(&vflags(&lf, &[])).unwrap().unwrap());
    assert_eq!(c.pd().v.exit, p7::V_EXIT, "absent = today's fixed exits");
    // a pd7v4 (var 2) and a pd7v6 (var 1) window id, as an arm notes them; PD7 v1's own
    c.pd().note_id(9_001, w(0x61), 100, S, 2);
    c.pd().note_id(9_002, w(0x62), 100, S, 1);
    c.pd().note_id(9_003, w(0x63), 100, S, 0);
    assert_eq!((c.pd().exit_of(9_001), c.pd().exit_of(9_002), c.p.pd7_exit(9_001)), (2, 1, Some((2, 0))));
    let v1 = c.pd().exit_of(9_003);
    let wall0 = c.p.pd7_wall(9_001);
    // the owner's 1-slot hold on PD7V4
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v4_exit_slots": 1}"#, S), "test"); c.pump();
    assert_eq!((c.pd().v.exit, c.pd().exit_of(9_001), c.pd().exit_of(9_002), c.pd().exit_of(9_003), c.p.pd7_exit(9_001)), ([1, 1], 1, 1, v1, Some((1, 0))));
    let r = c.ev("presend_live_ledger_mode");
    assert!(r.iter().any(|r| r["ok"] == true && r["dip63"] == serde_json::json!({"pd7v4_exit_slots": 1}) && r["was"]["dip63"] == serde_json::json!({"pd7v4_exit_slots": 2})), "{r:?}");
    assert!(r.iter().all(|r| r.get("dip62k").is_none()), "the modes did not move: no dip62k record");
    assert!(c.lines.iter().any(|l| l == "  PRESEND LIVE LEDGER MODES dip63: pd7v4_exit_slots 2 -> 1 slots (test) | a LIVE pd7v4 position now sells 1 slot(s) after its fill (paper keeps the fixed 2)"),
        "{:?}", c.lines.iter().filter(|l| l.contains("dip63")).collect::<Vec<_>>());
    assert!(c.p.pd7_wall(9_001) <= wall0, "the wall backstop follows the hold");
    // the same again: nothing
    let n = c.ev("presend_live_ledger_mode").len();
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v4_exit_slots": 1}"#, S), "test"); c.pump();
    assert_eq!(c.ev("presend_live_ledger_mode").len(), n);
    // a bad value: refused, the old one stays
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v4_exit_slots": 0}"#, S), "test"); c.pump();
    assert_eq!(c.pd().v.exit, [1, 1]);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "pd7v4_exit_slots" && r["dip63"] == true));
    assert!(c.lines.iter().any(|l| l.starts_with("  PRESEND LIVE LEDGER MODES dip63: \"pd7v4_exit_slots\" REFUSED (") && l.ends_with("the old value stays")));
    // both, with a mode change in the same file: dip62k's record keeps its own keys only
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v6_exit_slots": 3, "pd7v4_exit_slots": 4, "pd7v6": "off"}"#, S), "test"); c.pump();
    assert_eq!((c.pd().v.exit, c.pd().exit_of(9_002), c.pd().exit_of(9_001)), ([3, 4], 3, 4));
    let k = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r.get("dip62k").is_some() && r["ok"] == true).collect::<Vec<_>>();
    assert!(!k.is_empty() && k.iter().all(|r| r["dip62k"].get("pd7v4_exit_slots").is_none() && r["dip62k"].as_object().unwrap().len() == 3), "{k:?}");
    assert!(c.p.status().contains("live exits pd7v6 3 / pd7v4 4 slots (dip63 keys)"), "{}", c.p.status());
    assert_eq!(c.p.v62_finish().unwrap()["exit_slots"], serde_json::json!({"pd7v6_exit_slots": 3, "pd7v4_exit_slots": 4}));
    // absent again: back to the fixed exits (and no run_end / status part)
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v6": "off"}"#, S), "test"); c.pump();
    assert_eq!((c.pd().v.exit, c.pd().exit_of(9_001), c.pd().exit_of(9_002)), (p7::V_EXIT, 2, 1));
    assert!(c.lines.iter().any(|l| l.contains("dip63: pd7v6_exit_slots 3 -> 1 slots, pd7v4_exit_slots 4 -> 2 slots (test)")));
    assert!(c.p.v62_finish().unwrap().get("exit_slots").is_none() && !c.p.status().contains("live exits"));
    let _ = std::fs::remove_file(&lf);
}
