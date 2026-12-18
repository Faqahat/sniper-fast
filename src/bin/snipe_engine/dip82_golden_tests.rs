// dip82 GOLDEN (a child of pslive, beside dip65 / dip77 / dip78 / dip81's): the dip63 parity tapes through the probe with r124's flags
//  * every kestrel key ABSENT = the dip63 digest (dip81 byte for byte)
//  * "kestrel": "off" with every other kestrel key = the same (nothing of KESTREL is written, nothing loaded)
//  * "kestrel": "log" with every key (the model / state files do not exist: the load fails, nothing is scored) = the same digest once
//    KESTREL's own records (its ledger-mode records, kestrel_*), lines, its status part and its run_end key are cut: no other record moved
//  * "kestrel": "probe" / "live" at the first read: HELD at log (its "held" record) = the same after the cut
//  * every LC1 key beside KESTREL's (lc1 log) = the dip81 golden's cut of both
use super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::{ACCT_TESTS, TAP_TESTS};

pub(super) const ALL: &str = r#""kestrel_model": "/nonexistent/dip82/kestrel_model_B_EVh_1217.txt", "kestrel_state": "/nonexistent/dip82/kestrel_state.kst", "kestrel_state_max_age_min": 30,
    "kestrel_thr": 0.0, "kestrel_log_x": "off", "kestrel_size_sol": 0.25, "kestrel_first_tol": 0.01, "kestrel_create_fee_bps": 225, "kestrel_legs_unknown": "skip", "kestrel_bundle_wait_us": 2000,
    "kestrel_tries": 2, "kestrel_cu_price": 0, "kestrel_exit_slots": 3, "kestrel_max_open": 2, "kestrel_max_fills": 100, "kestrel_loss_cap_sol": 0.5, "kestrel_revert_fee_budget_sol": 0.3, "kestrel_max_hours": 12"#;

/// the passes with KESTREL's own records / lines / parts cut (-> the passes, how many were cut)
pub(super) fn cut(p: &[(u8, Vec<String>)], lc1_too: bool) -> (Vec<(u8, Vec<String>)>, usize) {
    let mut own = 0usize;
    let ps = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            if j.contains("\"dip82\":") || j.contains("\"ev\":\"kestrel_") { own += 1; return None; }
            if lc1_too && (j.contains("\"dip81\":") || j.contains("\"ev\":\"lc1_")) { own += 1; return None; }
            assert!(!j.contains("\"kind\":\"kestrel\""), "log / held: no KESTREL try: {j}");
            Some(l.clone())
        }
        else if let Some(j) = l.strip_prefix("F ") {
            let j = cut_key(j, "dip82_kestrel").unwrap_or_else(|| j.to_string());
            let j = if lc1_too { cut_key(&j, "dip81_lc1").unwrap_or(j) } else { j };
            Some(format!("F {j}"))
        }
        else if l.starts_with("L ") && (l.contains("PRESEND LIVE LEDGER MODES dip82") || l.contains("  KESTREL ")) { own += 1; None }
        else if lc1_too && l.starts_with("L ") && (l.contains("PRESEND LIVE LEDGER MODES dip81") || l.contains("  LC1 LIST ")) { own += 1; None }
        // KESTREL's status part is the last one of the status line (LC1's the one before it)
        else if l.starts_with("L ") {
            let mut x = match l.find(" | KESTREL ") { Some(i) => l[..i].to_string(), None => l.clone() };
            if lc1_too { if let Some(i) = x.find(" | LC1 ") { x.truncate(i); } }
            Some(x)
        }
        else { Some(l.clone()) }
    }).collect())).collect();
    (ps, own)
}

#[test]
fn dip82_golden_kestrel_absent_off_log_held() {
    let _t = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |extra: &str| { let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string(); c.push_str(", "); c.push_str(extra); c.push('}'); c };
    assert_eq!(ALL.matches("\"kestrel_").count(), super::kesctl::KEYS.len(), "the golden names every KESTREL key");
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every kestrel key absent: dip81 byte for byte");
    let p = golden_ra_lines(&with(&format!(r#""kestrel": "off", {ALL}"#))).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip82 golden, kestrel off + every key: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"kestrel\": \"off\" with every other key: nothing written");
    for mode in ["log", "probe", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""kestrel": "{mode}", {ALL}"#))).unwrap();
        let (ps, own) = cut(&p, false);
        let (d, n, ..) = ra_digest(&ps);
        eprintln!("dip82 golden, kestrel {mode}: {n} lines after the cut ({own} KESTREL records / lines out), sha256 {d}");
        assert!(own >= 2, "{mode}: its change record and line at least");
        assert_eq!(d, DIP63_GOLDEN_RA, "\"kestrel\": \"{mode}\" must not change any other record");
    }
    // KESTREL log beside LC1 log (both arms' records cut) = the same digest
    let p = golden_ra_lines(&with(&format!(r#""kestrel": "log", {ALL}, "lc1": "log", "lc1_hosts": "/nonexistent/h.json", "lc1_leaders": "/nonexistent/l.json""#))).unwrap();
    let (ps, own) = cut(&p, true);
    let (d, ..) = ra_digest(&ps);
    assert!(own >= 4);
    assert_eq!(d, DIP63_GOLDEN_RA, "KESTREL log + LC1 log: no other record moved");
    arbx::dip::uri_tap(false);
}
