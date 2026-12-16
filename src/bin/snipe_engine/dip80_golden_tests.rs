// dip80 GOLDEN (a child of pslive, beside dip65 / dip77 / dip78's): the dip63 parity tapes through the probe with r124's flags
//  * every rtwin key ABSENT = the dip63 digest (dip79 byte for byte)
//  * a control file holding EVERY rtwin key (off / log / live at the first read) = the same digest: the pre-send arms never read them
//    (the twin test lives in dipmode: its own records only; dip80_rtwin_tests.rs shows an absent / off test writes nothing there)
use super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::ACCT_TESTS;

const ALL: &str = r#""rtwin_size": 0.01, "rtwin_slippage": 0.15, "rtwin_cells": {"L": 70, "F": 15, "P": 15},
    "rtwin_lanes": {"JitoLabs": ["jito-tx-tt", "astralane-tt", "speedlanding-tt", "tpu-direct-tt"], "AgaveBam": ["jito-bundle-tt", "speedlanding-tt"], "other": ["tpu-direct-tt", "astralane-tt"]},
    "rtwin_drop": ["helius-swqos"], "rtwin_cu_limit": 100000, "rtwin_cu_price": 5000000, "rtwin_fee_total": 2005000, "rtwin_max_per_hour": 20, "rtwin_stop_pairs": 60,
    "rtwin_loss_cap": 0.4, "rtwin_max_open": 1, "rtwin_lane_gap_ms": 1000, "rtwin_yield": {"astralane-tt": "astralane-ps"}, "rtwin_yield_room": 2, "rtwin_exit": 1,
    "rtwin_wallet": "/x/rtwin_wallet.json", "rtwin_nonces": "/x/rtwin_nonces.txt", "rtwin_budget": "/x/rtwin_budget.json""#;

#[test]
fn dip80_golden_rtwin_keys_change_nothing_else() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |extra: &str| { let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string(); c.push_str(", "); c.push_str(extra); c.push('}'); c };
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every rtwin key absent: dip79 byte for byte");
    for mode in ["off", "log", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""rtwin": "{mode}", {ALL}"#))).unwrap();
        let (d, n, ..) = ra_digest(&p);
        eprintln!("dip80 golden, rtwin {mode} + every key: {n} lines, sha256 {d}");
        assert_eq!(d, DIP63_GOLDEN_RA, "\"rtwin\": \"{mode}\" with every rtwin key changes no pre-send record / line");
    }
    // the second watched payer of the failed-tx side channel is unset: the first one's records only (dip79's)
    assert!(arbx::feeds::OWN_FAIL_PAYER2.get().is_none());
}
