// dip77 GOLDEN (a child of pslive, beside dip65_tests): the dip63 parity tapes through the probe with r124's flags and a control file
// holding every lwr3 key = the dip63 digest; every lwr3 key absent = the same (dip76)
use super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::ACCT_TESTS;

/// GOLDEN: the dip63 parity tapes through the probe with r124's flags and a control file holding EVERY lwr3 key (log, every value set) =
/// the dip63 digest (the pre-send arms never read them); and every lwr3 key absent = the same (dip76)
#[test]
fn dip77_golden_lwr3_keys_change_nothing_else() {
    // the goldens' setup (dip65 / dip75): the account lock, our failed-tx side channel, a tokio runtime
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |extra: &str| { let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string(); c.push_str(", "); c.push_str(extra); c.push('}'); c };
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every lwr3 key absent: dip76 byte for byte");
    let all = r#""lwr3": "live", "lwr3_theta": 0.006, "lwr3_size": 0.2, "lwr3_guard": 1.05, "lwr3_exit": 1, "lwr3_max_fills": 30, "lwr3_loss_cap": 0.15, "lwr3_fee_cap": 0.1,
        "lwr3_probe_fee_cap": 0.05, "lwr3_cu_price": 3000000, "lwr3_min_buy": 0.1, "lwr3_max_vsol": 82, "lwr3_min_age": 3, "lwr3_gap_slots": 3, "lwr3_model": "/x.json", "lwr3_wallets": "/x.bin""#;
    let p = golden_ra_lines(&with(all)).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip77 golden with every lwr3 key: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "the lwr3 keys change no pre-send record / line");
    // the feed's tap is off until an lwr3 key turns it on: a taken tx is None
    assert!(arbx::feeds::lw3_take(&[0u8; 64]).is_none());
}
