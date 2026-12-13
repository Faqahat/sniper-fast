// dip78 GOLDEN (a child of pslive, beside dip65 / dip77's): the dip63 parity tapes through the probe with r124's flags
//  * every mc2 key ABSENT = the dip63 digest (dip77 byte for byte)
//  * "mc2": "off" with every other mc2 key = the same (nothing of MC2 is written)
//  * "mc2": "log" with every key (the tapes hold no source try) = the same digest once MC2's own records (its ledger-mode records,
//    mc2_status), lines, its status part and its run_end key are cut: no other record moved
//  * "mc2": "probe" / "live" at the first read: HELD at log (its "held" record) = the same after the cut
use super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::{ACCT_TESTS, TAP_TESTS};

const ALL: &str = r#""mc2_sources": [["E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq", "F2USdvPt8T4yexQpHUp5CDr4EQe359z2bN1oos3yLYFN", 6], ["MCmCLWLusVm1xKeomM2LeqG8ujw6WXKmK9SmNM9MCmC", "4LfgsxT5fuY7nfV5FdgRdnzMXRtm3wQvMn1uLE5YMCMC"]],
    "mc2_any_signer_on_program": true, "mc2_types": [5, 6, 7, 8], "mc2_vsol": [31.5, 90], "mc2_min_age": 8, "mc2_max_age": 3000, "mc2_same_slot_idx": 150, "mc2_tail": 2,
    "mc2_cooldown": 2, "mc2_arm_max": 4, "mc2_gate": "t07", "mc2_size": 0.25, "mc2_exit": 1, "mc2_tries_jito": 24, "mc2_tries_batched": 8, "mc2_tail_rate": 0.5, "mc2_tail_from": 6,
    "mc2_max_tps": 30, "mc2_cu_limit": 95000, "mc2_max_open": 2, "mc2_max_fills": 150, "mc2_loss_cap": 0.15, "mc2_fee_cap": 0.1, "mc2_probe_rate": 0.1, "mc2_probe_fee_cap": 0.3,
    "mc2_slot_txs": 1080, "mc2_filters_live": []"#;

/// the passes with MC2's own records / lines / parts cut (-> the passes, how many were cut)
fn cut(p: &[(u8, Vec<String>)]) -> (Vec<(u8, Vec<String>)>, usize) {
    let mut own = 0usize;
    let ps = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            if j.contains("\"dip78\":") || j.contains("\"ev\":\"mc2_status\"") { own += 1; return None; }
            assert!(!j.contains("\"ev\":\"mc2_window\"") && !j.contains("\"kind\":\"mc2\""), "no source try on the tapes: {j}");
            Some(l.clone())
        }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip78_mc2").unwrap_or_else(|| j.to_string()))) }
        else if l.starts_with("L ") && l.contains("PRESEND LIVE LEDGER MODES dip78") { own += 1; None }
        // MC2's status part is the last one of the status line
        else if l.starts_with("L ") { Some(match l.find(" | MC2 ") { Some(i) => l[..i].to_string(), None => l.clone() }) }
        else { Some(l.clone()) }
    }).collect())).collect();
    (ps, own)
}

#[test]
fn dip78_golden_mc2_absent_off_log_held() {
    let _t = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |extra: &str| { let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string(); c.push_str(", "); c.push_str(extra); c.push('}'); c };
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every mc2 key absent: dip77 byte for byte");
    let p = golden_ra_lines(&with(&format!(r#""mc2": "off", {ALL}"#))).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip78 golden, mc2 off + every key: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"mc2\": \"off\" with every other key: nothing written");
    for mode in ["log", "probe", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""mc2": "{mode}", {ALL}"#))).unwrap();
        let (ps, own) = cut(&p);
        let (d, n, ..) = ra_digest(&ps);
        eprintln!("dip78 golden, mc2 {mode}: {n} lines after the cut ({own} MC2 records / lines out), sha256 {d}");
        assert!(own >= 2, "{mode}: its change record and line at least");
        assert_eq!(d, DIP63_GOLDEN_RA, "\"mc2\": \"{mode}\" must not change any other record");
    }
    // the runs leave MC2 on: the process-wide tap goes off for the next test
    arbx::feeds::e5f_watch(&[]);
}
