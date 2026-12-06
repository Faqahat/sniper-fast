// =====================================================================================================================
// dip65 tests (owner 7 Dec 2026 ~4:10 AM PKT: "build rule a and rule b both live rule a we will do live and rule b we will log
// first few weeks"): the RUG GUARD. Spec: ~/sniper-studies/sniper-rugguard-1207/BUILD_NOTE.md (rules A, B, C) and
// ~/sniper-studies/sniper-fleetrisk-1205/out/BUILD_NOTE.md (FGN, A1).
//  * GOLDEN (this part was written on the dip63 tree 4be3ee44 BEFORE any dip65 change, and its digest measured there): the parity
//    tapes through the probe with r124's re-arm / cascade / annotation flags and a ledger control file WITHOUT any dip65 key: the
//    records, lines, chain work, shadow records and run totals. dip65 with every new key absent must give the same digest.
// =====================================================================================================================
use super::*;

/// golden_ra()'s digest and line count MEASURED on dip63 4be3ee44 (7 Dec 2026, before any dip65 change)
pub(super) const DIP63_GOLDEN_RA: &str = "471bd1ea157da45d40af6c7a99e1193c812730aff773362add03cc8bfa6cc16e";

/// r124's re-arm / cascade / annotation / whale-ledger flags (the ones the parity tapes can run without an RPC) + the control file
fn ra_flags(ctl: &str) -> Vec<String> {
    ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-ann", "on", "--presend-live-fam-log", "--presend-live-cascade", "on",
        "--presend-live-wh-loss", "2:0.207", "--presend-live-wh-loss-mode", "sum", "--presend-live-ledger-control", ctl].iter().map(|s| s.to_string()).collect()
}

/// a control file in the temp dir with `json` -> its path
pub(super) fn ctl_file(tag: &str, json: &str) -> String {
    let p = std::env::temp_dir().join(format!("dip65_ctl_{}_{tag}.json", std::process::id()));
    std::fs::write(&p, json).unwrap();
    p.display().to_string()
}

/// THE dip65 GOLDEN PASSES: (1) a fill every 5th try, (2) no fill (every try a 6042: more windows run to their end), both with r124's
/// re-arm / cascade / annotation flags and the control file `ctl_json`. -> (every pass's lines, tagged)
pub(super) fn golden_ra_lines(ctl_json: &str) -> Option<Vec<(u8, Vec<String>)>> {
    let mut out = Vec::new();
    for (tag, fe) in [(65u8, 5u64), (66u8, 0u64)] {
        let ctl = ctl_file(&format!("g{tag}"), ctl_json);
        let fl = ra_flags(&ctl);
        let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let lines = dip26_tests::golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe);
        let _ = std::fs::remove_file(&ctl);
        // the control file's path (it holds the process id) as a placeholder: the digest is the same in every process
        out.push((tag, lines?.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect()));
    }
    Some(out)
}

/// a line without the re-arm's wall-clock figures golden_pass keeps (measured on dip63: the only fields two passes in one process differ
/// in): "deferred_ms" (anywhere) and "arm_ms_after_dump" of the records; the "armed after waiting N ms" of the REARM ARM line
fn norm_wall(l: &str) -> String {
    fn deep(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => { o.remove("deferred_ms"); o.remove("arm_ms_after_dump"); for x in o.values_mut() { deep(x); } }
            serde_json::Value::Array(a) => { for x in a.iter_mut() { deep(x); } }
            _ => {}
        }
    }
    for p in ["R ", "F "] {
        if let Some(j) = l.strip_prefix(p) {
            if !(j.contains("deferred_ms") || j.contains("arm_ms_after_dump")) { return l.to_string(); }
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(j) else { return l.to_string() };
            deep(&mut v);
            return format!("{p}{v}");
        }
    }
    const W: &str = "armed after waiting ";
    match l.find(W) {
        Some(i) => { let rest = &l[i + W.len()..]; let n = rest.find(" ms").unwrap_or(0); format!("{}{W}<ms>{}", &l[..i], &rest[n..]) }
        None => l.to_string(),
    }
}

/// the digest of the passes' lines (golden_digest's hashing) -> (sha256, lines, re-arm arm records, re-arm fill records)
pub(super) fn ra_digest(passes: &[(u8, Vec<String>)]) -> (String, usize, usize, usize) {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    let (mut n, mut arms, mut fills) = (0usize, 0usize, 0usize);
    for (tag, lines) in passes {
        h.update([*tag]);
        for l in lines {
            h.update(l.as_bytes()); h.update(b"\n"); n += 1;
            if l.starts_with("R ") && l.contains("\"kind\":\"rearm\"") {
                if l.contains("\"ev\":\"presend_live_arm\"") { arms += 1; }
                if l.contains("\"ev\":\"presend_live_fill\"") { fills += 1; }
            }
        }
    }
    (h.finalize().iter().map(|b| format!("{b:02x}")).collect(), n, arms, fills)
}

/// the control file of the golden: r124-like keys, none of dip65's
pub(super) const CTL_R124ISH: &str = r#"{"size_rearm": 0.29, "pause_now": "off", "note": "dip65 golden: r124-like keys, no dip65 key"}"#;

/// GOLDEN: no dip65 key in the control file = dip63's records, lines, chain work, shadow records and totals byte for byte
#[test]
fn dip65_golden_absent_equals_dip63() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let Some(p) = golden_ra_lines(CTL_R124ISH) else { panic!("testdata/presend_parity.json is missing") };
    let (d, n, arms, fills) = ra_digest(&p);
    eprintln!("dip65 golden (re-arm / cascade / ann flags + control file): {n} lines, {arms} re-arm arm records, {fills} re-arm fills, sha256 {d}");
    if let Ok(dir) = std::env::var("DIP65_GOLDEN_OUT") { for (t, l) in &p { let _ = std::fs::write(format!("{dir}/golden65_{t}.txt"), l.join("\n")); } }
    assert!(n > 3_000 && arms > 0, "{n} lines, {arms} re-arm arms");
    let p2 = golden_ra_lines(CTL_R124ISH).unwrap();
    if let Ok(dir) = std::env::var("DIP65_GOLDEN_OUT") { for (t, l) in &p2 { let _ = std::fs::write(format!("{dir}/golden65_{t}_b.txt"), l.join("\n")); } }
    let (d2, ..) = ra_digest(&p2);
    assert_eq!(d, d2, "the passes are deterministic");
    assert_eq!(d, DIP63_GOLDEN_RA, "no dip65 key: the records must be dip63's ({n} lines)");
}

