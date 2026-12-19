// dip83 GOLDEN (a child of pslive, beside dip80's): the dip63 parity tapes through the probe with r124's flags (the recorded control file +
// feed of the pre-send golden)
//  * every dip83 key ABSENT = the dip63 digest (dip82c byte for byte)
//  * a control file holding EVERY dip83 key (rtwin_* and lwr3_*), with the twin test off / log / live and LWR3 log = the same digest: no
//    pre-send arm (T2 / RA / ...) reads them
use super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::ACCT_TESTS;

const ALL83: &str = r#""rtwin_deadline_slack": 0, "rtwin_ps_deadline_slack": 0, "rtwin_slip_mode": "gate", "rtwin_gate_buys": 1, "rtwin_gate_buy_sol": 0.5,
    "rtwin_gate_tol": 0.005, "rtwin_parallel_writes": true, "rtwin_cell_x": 100,
    "rtwin_x": {"deadline_slack": 0, "slip_mode": "gate", "gate_buys": 1, "parallel_writes": true, "lanes": ["direct"]},
    "lwr3_slip_mode": "gate", "lwr3_gate_buys": 1, "lwr3_gate_buy_sol": 0.5, "lwr3_gate_tol": 0.005"#;

#[test]
fn dip83_golden_path0_keys_change_nothing_else() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |extra: &str| { let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string(); c.push_str(", "); c.push_str(extra); c.push('}'); c };
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every dip83 key absent: dip82c byte for byte");
    for mode in ["off", "log", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""rtwin": "{mode}", "lwr3": "log", {ALL83}"#))).unwrap();
        let (d, n, ..) = ra_digest(&p);
        eprintln!("dip83 golden, rtwin {mode} + every dip83 key: {n} lines, sha256 {d}");
        assert_eq!(d, DIP63_GOLDEN_RA, "\"rtwin\": \"{mode}\" with every dip83 key changes no pre-send record / line");
    }
}
