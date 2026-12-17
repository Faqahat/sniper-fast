// dip81 GOLDEN (a child of pslive, beside dip65 / dip77 / dip78's): the dip63 parity tapes through the probe with r124's flags
//  * every lc1 key ABSENT = the dip63 digest (dip80 byte for byte)
//  * "lc1": "off" with every other lc1 key = the same (nothing of LC1 is written)
//  * "lc1": "log" with every key (the lists' files do not exist: nothing is armed) = the same digest once LC1's own records (its
//    ledger-mode records, lc1_arm / lc1_event / lc1_state / lc1_lists), lines, its status part and its run_end key are cut: no other
//    record moved
//  * "lc1": "catch" / "probe" / "live" at the first read: HELD at log (its "held" record) = the same after the cut
use super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::{ACCT_TESTS, TAP_TESTS};

const ALL: &str = r#""lc1_hosts": "/nonexistent/dip81/lc1_hosts.json", "lc1_leaders": "/nonexistent/dip81/lc1_leaders.json", "lc1_guard_program": "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ",
    "lc1_min_dev_sol": 2.0, "lc1_win_from": 3, "lc1_win_to": 80, "lc1_max_vsol": 70, "lc1_max_open": 1, "lc1_leader_min_sol": 0.4, "lc1_k": 3, "lc1_cu_limit": 110000, "lc1_cu_price": 0, "lc1_tip_sol": 0,
    "lc1_max_tries_per_s": 20, "lc1_floor": "on", "lc1_stagger": "even", "lc1_slot_ms": 0, "lc1_lead_ms": 80, "lc1_size_sol": 0.49, "lc1_exit_slots": 2, "lc1_leader_exit": "log",
    "lc1_catch_fee_budget_sol": 0.85, "lc1_catch_max_hours": 6, "lc1_max_fills": 60, "lc1_loss_cap_sol": 1.0, "lc1_fail_fee_budget_sol": 2.6, "lc1_max_hours": 12, "lc1_stop_catch": 0.6"#;

/// the passes with LC1's own records / lines / parts cut (-> the passes, how many were cut)
fn cut(p: &[(u8, Vec<String>)]) -> (Vec<(u8, Vec<String>)>, usize) {
    let mut own = 0usize;
    let ps = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            if j.contains("\"dip81\":") || j.contains("\"ev\":\"lc1_") { own += 1; return None; }
            assert!(!j.contains("\"kind\":\"lc1\""), "log / held: no LC1 try: {j}");
            Some(l.clone())
        }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip81_lc1").unwrap_or_else(|| j.to_string()))) }
        else if l.starts_with("L ") && (l.contains("PRESEND LIVE LEDGER MODES dip81") || l.contains("  LC1 LIST ")) { own += 1; None }
        // LC1's status part is the last one of the status line
        else if l.starts_with("L ") { Some(match l.find(" | LC1 ") { Some(i) => l[..i].to_string(), None => l.clone() }) }
        else { Some(l.clone()) }
    }).collect())).collect();
    (ps, own)
}

#[test]
fn dip81_golden_lc1_absent_off_log_held() {
    let _t = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |extra: &str| { let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string(); c.push_str(", "); c.push_str(extra); c.push('}'); c };
    assert_eq!(ALL.matches("\"lc1_").count(), super::lc1ctl::KEYS.len(), "the golden names every LC1 key");
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every lc1 key absent: dip80 byte for byte");
    let p = golden_ra_lines(&with(&format!(r#""lc1": "off", {ALL}"#))).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip81 golden, lc1 off + every key: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"lc1\": \"off\" with every other key: nothing written");
    assert!(!arbx::dip::uri_tap_on(), "off: the create-URI tap stays off");
    for mode in ["log", "catch", "probe", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""lc1": "{mode}", {ALL}"#))).unwrap();
        let (ps, own) = cut(&p);
        let (d, n, ..) = ra_digest(&ps);
        eprintln!("dip81 golden, lc1 {mode}: {n} lines after the cut ({own} LC1 records / lines out), sha256 {d}");
        assert!(own >= 2, "{mode}: its change record and line at least");
        assert_eq!(d, DIP63_GOLDEN_RA, "\"lc1\": \"{mode}\" must not change any other record");
    }
    // the runs leave LC1 on: the process-wide tap goes off for the next test
    arbx::dip::uri_tap(false);
}
