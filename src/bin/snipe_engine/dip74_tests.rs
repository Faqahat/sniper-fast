// =====================================================================================================================
// dip74 tests (owner 11 Dec 2026 ~6:10 AM PKT "Yes, both live": FRESHWHALE = rule C "rearm_nohist" live, HOLDFLOOR = rule B
// "small_floor" live on re-arm tries). The engine: ps65_rg.rs (keys, the hold, rule C's live skip), ps74_hf.rs (rule B on chain).
//  * GOLDEN (this part was written on the dip73 tree 6f9b2e16 BEFORE any dip74 change, and its digests measured there): the dip65
//    golden passes with the dip65 keys at "log" (their dip73 values), every line kept (the dip65 fields, records, lines and status parts
//    included): dip74 must give the same digests.
// =====================================================================================================================
use super::*;
use super::dip65_tests::{ctl_file, norm_wall, ra_digest, ra_flags, tipmap_path, CTL_R124ISH};

/// the dip65 golden passes (a fill every 5th try / no fill) with r124's flags + `extra` and the control file `ctl_json`; the control
/// file's and the tip map's paths as placeholders (the digest is the same in every process and every checkout)
fn passes74(ctl_json: &str, extra: &[&str], tags: (u8, u8)) -> Option<Vec<(u8, Vec<String>)>> {
    let tp = tipmap_path();
    let mut out = Vec::new();
    for (tag, fe) in [(tags.0, 5u64), (tags.1, 0u64)] {
        let ctl = ctl_file(&format!("g74_{tag}"), ctl_json);
        let mut fl = ra_flags(&ctl);
        fl.extend(extra.iter().map(|s| s.to_string()));
        let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let lines = dip26_tests::golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe);
        let _ = std::fs::remove_file(&ctl);
        out.push((tag, lines?.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>").replace(&tp, "<tipmap>"))).collect()));
    }
    Some(out)
}
/// r124-like keys + rules A / B / C at "log" (the dip73 values of the keys dip74 extends)
fn ctl_log() -> String {
    format!("{}, \"rearm_fleetra\": \"log\", \"small_floor\": \"log\", \"rearm_nohist\": \"log\", \"rearm_fleetra_tipmap\": \"{}\"}}", CTL_R124ISH.trim_end_matches('}'), tipmap_path())
}
/// R5's signals on the re-arm arm records (rule C reads r5.wh_dumps): the QUIET arm rule's flags
const R5: [&str; 6] = ["--presend-live-rearm-r5-skip", "on", "--presend-live-quiet-skip", "on", "--presend-live-fbots", "/unused-in-tests.json"];

/// MEASURED on dip73 6f9b2e16 (11 Dec 2026, before any dip74 change; ~/sniper-studies/sniper-dip74-build/logs/t0_measure.log): rules A / B /
/// C at log, r124's flags: 37,246 lines, 81 re-arm arms (nohist null: no r5 in that run), 27 re-arm fills, small_floor on 107 records
const DIP73_GOLDEN_LOG: &str = "e67501a8d6dce5d7aa1ddca2659d6bc838aabe452fd93fcf278c8117e34e7f52";
/// the same with R5's signals on: 30,065 lines, 34 re-arm arms (nohist false on all 34), 14 re-arm fills, small_floor on 86 records
const DIP73_GOLDEN_LOG_R5: &str = "5423e8163627bd205016d5e63b3e02e954a021dc09242ed30f47b9def4a03b2e";

/// GOLDEN: "rearm_nohist" / "small_floor" (and rule A) at log = dip73's lines byte for byte, without and with R5's signals
#[test]
fn dip74_golden_log_equals_dip73() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    for (name, extra, tags, want) in [("log", &[][..], (74u8, 75u8), DIP73_GOLDEN_LOG), ("log + R5", &R5[..], (76, 77), DIP73_GOLDEN_LOG_R5)] {
        let p = passes74(&ctl_log(), extra, tags).expect("testdata/presend_parity.json");
        let (d, n, arms, fills) = ra_digest(&p);
        let count = |pat: &str| p.iter().flat_map(|x| x.1.iter()).filter(|l| l.starts_with("R ") && l.contains(pat)).count();
        let (nh_t, nh_f, nh_n, sf, skips) = (count("\"nohist\":{\"name\":\"FRESHWHALE\",\"would_skip\":true}"), count("\"nohist\":{\"name\":\"FRESHWHALE\",\"would_skip\":false}"),
            count("\"nohist\":{\"name\":\"FRESHWHALE\",\"would_skip\":null}"), count("\"small_floor\":"), count("\"ev\":\"presend_live_skip\""));
        eprintln!("dip74 golden, {name}: {n} lines, {arms} re-arm arms, {fills} re-arm fills | nohist true {nh_t} false {nh_f} null {nh_n} | small_floor on {sf} records | skips {skips} | sha256 {d}");
        if let Ok(dir) = std::env::var("DIP74_GOLDEN_OUT") { for (t, l) in &p { let _ = std::fs::write(format!("{dir}/golden74_{t}.txt"), l.join("\n")); } }
        assert!(n > 3_000 && arms > 0 && nh_t + nh_f + nh_n == arms, "{n} lines, {arms} re-arm arms, nohist on {}", nh_t + nh_f + nh_n);
        let p2 = passes74(&ctl_log(), extra, tags).unwrap();
        assert_eq!(ra_digest(&p2).0, d, "{name}: the passes are deterministic");
        assert_eq!(d, want, "{name}: the dip65 keys at log must give dip73's lines ({n} lines)");
    }
}
