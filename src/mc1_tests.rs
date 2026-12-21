// dip68 MC1: the scorer equals sklearn on the study's vectors; the windows' merge rule; the paper's gate / tier on a hand-made dump
use super::*;

#[test]
fn mc1_model_equals_sklearn_on_the_vectors() {
    let m = Model::embedded();
    assert_eq!(m.n_trees(), 80);
    let v: serde_json::Value = serde_json::from_str(include_str!("../testdata/dip68/mc1_gbm_vectors.json")).unwrap();
    let (mut n, mut worst) = (0usize, 0f64);
    for r in v["rows"].as_array().unwrap() {
        let mut x = [0f64; NF];
        for (k, xv) in r["x_raw"].as_array().unwrap().iter().enumerate() { x[k] = xv.as_f64().unwrap_or(f64::NAN); }
        let p = m.predict(&x);
        let want = r["p"].as_f64().unwrap();
        let raw = m.raw(&x);
        assert!((raw - r["raw"].as_f64().unwrap()).abs() < 1e-9, "row {n}: raw {raw} vs {}", r["raw"]);
        worst = worst.max((p - want).abs());
        n += 1;
    }
    assert_eq!(n, 2000);
    assert!(worst < 1e-12, "max |p - sklearn| {worst}");
}

#[test]
fn mc1_host_and_tiers() {
    assert_eq!(host_of("https://ipfs.io/ipfs/Qm"), "ipfs.io");
    assert_eq!(host_of("ipfs://QmABC"), "QmABC");
    assert_eq!(host_of("noslashes-at-all-here"), "noslashes-at");
    assert_eq!(host_of(""), "");
    let h = Hist::frozen_hosts();
    assert_eq!((h.len(), h[0].as_str(), h[4].as_str()), (60, "ipfs.io", ""));
    let p = Params::default();
    assert_eq!((p.size_at(0.03), p.size_at(0.045), p.size_at(0.079), p.size_at(0.08), p.size_at(0.2)), (0.5, 0.5, 0.5, 0.75, 1.0));
    assert_eq!(p.off.len(), 20);
    assert!((p.psome - 0.8827).abs() < 1e-3);
}

/// the windows (a3_eval.score): a fire at t opens t+1..t+6; a fire at t <= end extends; at end + 1 a new window from t + 2
#[test]
fn mc1_windows_merge_rule() {
    let mut c = Core::new(Model::embedded(), Hist { hosts: Hist::frozen_hosts(), ..Default::default() }, Params { thr: -1.0, ..Params::default() }, [9u8; 32]);
    let mint = [7u8; 32];
    c.create(mint, LaunchIn { slot: 100, creator: [1; 32], user: [1; 32], payer: [1; 32], uri: "https://ipfs.io/x".into(), name: "abc".into(), route_v2: true, mayhem: false });
    let mut out = Vec::new();
    let mut v = 40_000_000_000u64; let mut t = 800_000_000_000_000u64;
    let mut trade = |c: &mut Core, s: u64| { v += 100_000_000; t -= 1_000_000_000_000; c.trade(&mint, Row::of_event([2; 32], s, 5, 0, true, 100_000_000, 1_000_000_000_000, v, t)); };
    // thr -1: every gate row fires. fires at 101, 102 -> one window 102..108; a fire at 109 (end + 1) -> new window 110..115
    for s in [101u64, 102, 109] { trade(&mut c, s); c.clock(s + 1, &mut out); }
    let arms: Vec<(u64, u64, bool)> = out.iter().filter_map(|o| if let Out::Arm { w, new, .. } = o { Some((w.lo, w.hi, *new)) } else { None }).collect();
    assert_eq!(arms, vec![(102, 107, true), (102, 108, false), (110, 115, true)]);
    assert!(out.iter().any(|o| matches!(o, Out::End { w, .. } if w.hi == 108)));
}

/// dip87 MC3: the retrained model (81 trees) equals sklearn on its own 2,000 vectors (the same tolerance as MC1's); MC1's model unchanged
#[test]
fn mc3_model_equals_sklearn_on_its_vectors() {
    use sha2::Digest;
    let h: String = sha2::Sha256::digest(MC3_MODEL_JSON.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert!(h.starts_with("bf60f317"), "the MC3 model file: {h}");
    let m = Model::embedded_mc3();
    assert_eq!(m.n_trees(), 81);
    assert_eq!(Model::embedded().n_trees(), 80, "MC1 keeps its own model");
    let v: serde_json::Value = serde_json::from_str(include_str!("../testdata/dip87/mc3_gbm_vectors.json")).unwrap();
    let (mut n, mut worst, mut differ) = (0usize, 0f64, 0usize);
    let m1 = Model::embedded();
    for r in v["rows"].as_array().unwrap() {
        let mut x = [0f64; NF];
        for (k, xv) in r["x_raw"].as_array().unwrap().iter().enumerate() { x[k] = xv.as_f64().unwrap_or(f64::NAN); }
        let p = m.predict(&x);
        let raw = m.raw(&x);
        assert!((raw - r["raw"].as_f64().unwrap()).abs() < 1e-9, "row {n}: raw {raw} vs {}", r["raw"]);
        worst = worst.max((p - r["p"].as_f64().unwrap()).abs());
        if (m1.predict(&x) - p).abs() > 1e-6 { differ += 1; }
        n += 1;
    }
    assert_eq!(n, 2000);
    assert!(worst < 1e-12, "max |p - sklearn| {worst}");
    assert!(differ > 1000, "MC3 is a different model from MC1 ({differ} rows differ)");
}
