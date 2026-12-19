// dip83 GOLDEN (a child of pslive, beside dip80's): the dip63 parity tapes through the probe with r124's flags
//  * every PATH0 key ABSENT = the dip63 digest; a control file holding EVERY PATH0 key (rtwin_* and lwr3_*) = the same digest: the pre-send
//    arms (T2 / RA and the rest the parity tapes drive) never read them
use super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::ACCT_TESTS;

const ALL: &str = r#""rtwin": "live", "rtwin_deadline_slack": 0, "rtwin_ps_deadline_slack": 0, "rtwin_slip_mode": "none", "rtwin_lane_map": "fpnm",
    "rtwin_parallel_writes": true, "rtwin_cell_x": 1000, "rtwin_contest": true, "lwr3_deadline_slack": 0, "lwr3_ps_deadline_slack": 0, "lwr3_slip_mode": "none",
    "lwr3_lane_map": {"JitoLabs": ["nozomi", "direct"], "other": ["nozomi"]}, "lwr3_parallel_writes": true"#;

#[test]
fn dip83_golden_path0_keys_change_no_presend_record() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every PATH0 key absent");
    let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string();
    c.push_str(", "); c.push_str(ALL); c.push('}');
    let (d, n, ..) = ra_digest(&golden_ra_lines(&c).unwrap());
    eprintln!("dip83 golden, every PATH0 key: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "every PATH0 key present changes no pre-send record / line");
}
