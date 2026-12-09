// ===================================================================================================================
// dip62s tests (12-04): the LR1 arm (lr1ctl.rs; the pure parts src/lr1.rs). Every hot key parsed / refused (the old value stays),
// absent keys = dip62r (no record, no line, no state), a first-read "probe" / "live" HELD at log, probe / live refused in a run that
// does not send, the budgets trip back to log by themselves, the model / frequent-wallet files (load, refuse, keep the old), the
// model's evaluator = sklearn on the study's rows, the 35 inputs = the study's on recorded create slots, the paper = the study's
// landing / exit prices, the L1 rule, the book's rules, the live checks' order (one position per token, the pre-send blocks, the
// blocklist), a probe's min_out u64::MAX and its landing record, --max-buys untouched, the CU price override inert when absent.
// ===================================================================================================================
use super::lr1ctl::*;
use super::pslive::ps55_mh1::Kv;
use arbx::lr1;
use arbx::tx::Pk;

const SOL: u64 = 1_000_000_000;
const USER: Pk = [0x5Au8; 32];

fn st(can_send: bool) -> Lr1 { Lr1::new(can_send, SOL, USER, None) }
fn put(l: &mut Lr1, j: &str) -> Vec<Out> { l.apply(ctl_parse(j.as_bytes(), SOL), "/ctl.json") }
fn evs(o: &[Out]) -> Vec<String> { o.iter().map(|x| format!("{}:{}", x.rec["ev"].as_str().unwrap_or(""), x.rec["ok"])).collect() }
fn td(name: &str) -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/lr1").join(name) }
fn tmp(tag: &str) -> String { std::env::temp_dir().join(format!("dip62s-{}-{tag}", std::process::id())).to_string_lossy().to_string() }
fn pk(s: &str) -> Pk { <[u8; 32]>::try_from(bs58::decode(s).into_vec().unwrap()).unwrap() }

#[test]
fn dip62s_parse_every_key() {
    let c = ctl_parse(br#"{"lr1": "probe", "lr1_size": 0.25, "lr1_selector": "rule", "lr1_tau": 2.5, "lr1_rule_min_buy": 2.2, "lr1_rule_ntr": [4, 10], "lr1_rule_no_sell": "off",
        "lr1_rule_curve_max": 50, "lr1_guard": 1.1, "lr1_exit": "hold 3", "lr1_near": "off", "lr1_model": "/m.json", "lr1_freq": "/f.json", "lr1_max_fills": 12,
        "lr1_loss_cap": 0.05, "lr1_fee_cap": 0.02, "lr1_probe_fee_cap": 0.03, "lr1_cu_price": 500000}"#, SOL).unwrap();
    assert!(c.errs.is_empty() && c.any, "{:?}", c.errs);
    assert_eq!(c.mode, Kv::Val(Mode::Probe));
    assert_eq!(c.size, Kv::Val(250_000_000));
    assert_eq!(c.sel, Kv::Val(Sel::Rule));
    assert_eq!(c.tau, Kv::Val(2.5));
    assert_eq!(c.rmin, Kv::Val(2.2));
    assert_eq!(c.rntr, Kv::Val((4, 10)));
    assert_eq!(c.rnosell, Kv::Val(false));
    assert_eq!(c.rcurve, Kv::Val(50.0));
    assert_eq!(c.guard, Kv::Val(1.1));
    assert_eq!(c.exit, Kv::Val(3));
    assert_eq!(c.near, Kv::Val(false));
    assert_eq!(c.model, Kv::Val("/m.json".to_string()));
    assert_eq!(c.freq, Kv::Val("/f.json".to_string()));
    assert_eq!((c.fills, c.loss, c.fee, c.pfee, c.cu), (Kv::Val(12), Kv::Val(50_000_000), Kv::Val(20_000_000), Kv::Val(30_000_000), Kv::Val(500_000)));
    for (m, want) in [("off", Mode::Off), ("log", Mode::Log), ("probe", Mode::Probe), ("live", Mode::Live)] {
        assert_eq!(ctl_parse(format!("{{\"lr1\": \"{m}\"}}").as_bytes(), SOL).unwrap().mode, Kv::Val(want));
    }
    // the other spellings: exit N / "N", ntr "lo-hi", switches as booleans
    let c = ctl_parse(br#"{"lr1_exit": 2, "lr1_rule_ntr": "5-12", "lr1_near": true, "lr1_rule_no_sell": true}"#, SOL).unwrap();
    assert_eq!((c.exit, c.rntr, c.near, c.rnosell), (Kv::Val(2), Kv::Val((5, 12)), Kv::Val(true), Kv::Val(true)));
    assert_eq!(ctl_parse(br#"{"lr1_exit": "4"}"#, SOL).unwrap().exit, Kv::Val(4));
    // absent / null = absent; every other key does not count
    let c = ctl_parse(br#"{"regular": "live", "hm1": "live", "lr1": null}"#, SOL).unwrap();
    assert!(!c.any && c.errs.is_empty());
    assert_eq!((c.mode, c.size, c.cu), (Kv::Absent, Kv::Absent, Kv::Absent));
    assert!(ctl_parse(b"[1]", SOL).is_err() && ctl_parse(b"not json", SOL).is_err());
    // dip71: + lr1_family, lr1_mid_min_buy, lr1_mid_rate, lr1_mid_max_per_hour (the mid family; absent = create = dip62s)
    // dip72: + lr1_mid_wallets, lr1_mid_min_score, lr1_mid_max_vsol, lr1_mid_gap_slots (absent = dip71)
    assert_eq!(KEYS.len(), 26);
}

#[test]
fn dip62s_parse_refuses_bad_values() {
    for (j, k) in [(r#"{"lr1": "LIVE"}"#, K_MODE), (r#"{"lr1": 1}"#, K_MODE), (r#"{"lr1": "paper"}"#, K_MODE),
                   (r#"{"lr1_size": 0}"#, K_SIZE), (r#"{"lr1_size": -0.2}"#, K_SIZE), (r#"{"lr1_size": 1.01}"#, K_SIZE), (r#"{"lr1_size": "0.2"}"#, K_SIZE),
                   (r#"{"lr1_selector": "gbt"}"#, K_SEL), (r#"{"lr1_tau": "1"}"#, K_TAU), (r#"{"lr1_tau": 5000}"#, K_TAU),
                   (r#"{"lr1_rule_min_buy": 0.1}"#, K_RMIN), (r#"{"lr1_rule_ntr": [12, 5]}"#, K_RNTR), (r#"{"lr1_rule_ntr": [0, 5]}"#, K_RNTR), (r#"{"lr1_rule_ntr": 5}"#, K_RNTR),
                   (r#"{"lr1_rule_no_sell": "yes"}"#, K_RNOSELL), (r#"{"lr1_rule_curve_max": 20}"#, K_RCURVE), (r#"{"lr1_guard": 0.99}"#, K_GUARD), (r#"{"lr1_guard": 3}"#, K_GUARD),
                   (r#"{"lr1_exit": 0}"#, K_EXIT), (r#"{"lr1_exit": 41}"#, K_EXIT), (r#"{"lr1_exit": "hold"}"#, K_EXIT), (r#"{"lr1_exit": 1.5}"#, K_EXIT),
                   (r#"{"lr1_near": 1}"#, K_NEAR), (r#"{"lr1_model": ""}"#, K_MODEL), (r#"{"lr1_freq": 3}"#, K_FREQ),
                   (r#"{"lr1_max_fills": 0}"#, K_FILLS), (r#"{"lr1_max_fills": 2.5}"#, K_FILLS), (r#"{"lr1_loss_cap": 0}"#, K_LOSS), (r#"{"lr1_fee_cap": 11}"#, K_FEE),
                   (r#"{"lr1_probe_fee_cap": 0.0001}"#, K_PFEE), (r#"{"lr1_cu_price": -1}"#, K_CU), (r#"{"lr1_cu_price": 100000001}"#, K_CU), (r#"{"lr1_cu_price": "5"}"#, K_CU)] {
        let c = ctl_parse(j.as_bytes(), SOL).unwrap();
        assert_eq!(c.errs.len(), 1, "{j}");
        assert_eq!(c.errs[0].0, k, "{j}");
    }
    // the size is capped by --max-sol when the run sends
    let c = ctl_parse(br#"{"lr1_size": 0.3}"#, 250_000_000).unwrap();
    assert_eq!(c.size, Kv::Bad);
    assert!(c.errs[0].1.contains("--max-sol"), "{:?}", c.errs);
    assert_eq!(ctl_parse(br#"{"lr1_size": 0.25}"#, 250_000_000).unwrap().size, Kv::Val(250_000_000));
}

#[test]
fn dip62s_absent_keys_are_dip62r() {
    for can in [true, false] {
        let mut l = st(can);
        assert!(put(&mut l, "{}").is_empty());
        assert!(put(&mut l, r#"{"regular": "live", "hm1": "live", "devx": "log", "predl7": "live"}"#).is_empty());
        assert!(!l.on() && !l.used && l.mode == Mode::Off);
        assert_eq!(l.line(), "");
        assert!(l.json().is_none());
        assert!(l.apply(ctl_parse(b"{oops", SOL), "/ctl.json").is_empty(), "a bad file: the other readers say so");
        assert!(l.book.is_empty() && l.paper.is_empty());
    }
    // the defaults = the study's frozen values
    let k = Keys::defaults(SOL);
    assert_eq!((k.size, k.sel, k.tau, k.guard, k.exit, k.near), (200_000_000, Sel::Model, 1.0, 1.05, 1, true));
    assert_eq!(k.rule, lr1::Rule { min_buy: 2.0, ntr_lo: 5, ntr_hi: 12, no_sell: true, curve_max: 45.0 });
    assert_eq!((k.model.as_str(), k.freq.as_str()), ("/root/dip/lr1_model.json", "/root/dip/lr1_freq.json"));
    assert_eq!((k.max_fills, k.loss_cap, k.fee_cap, k.probe_fee_cap, k.cu, k.probe_cap()), (30, 150_000_000, 100_000_000, None, None, 100_000_000));
    // no control file: nothing is ever read
    let mut l = st(true);
    assert!(l.check(true).is_empty() && l.check(false).is_empty());
}

#[test]
fn dip62s_first_read_probe_or_live_is_held_at_log() {
    for m in ["probe", "live"] {
        let mut l = st(true);
        let o = put(&mut l, &format!(r#"{{"lr1": "{m}"}}"#));
        assert_eq!(evs(&o)[0], "presend_live_ledger_mode:false");
        assert_eq!(o[0].rec["err"], "held");
        assert_eq!(o[0].rec["kept"], "log");
        assert_eq!(o[0].rec["dip62s"], true);
        assert!(o[0].line.contains("HELD at log") && o[0].line.contains("write \"log\", then"), "{}", o[0].line);
        // held = log (the arm runs, nothing is sent)
        assert_eq!(l.mode, Mode::Log);
        assert!(l.held && l.used && l.on());
        assert_eq!(o.len(), 2, "the held record + the change off -> log");
        assert_eq!(o[1].rec["dip62s"]["lr1"], "log");
        // the same file again: nothing; a bad value does not release it
        assert!(put(&mut l, &format!(r#"{{"lr1": "{m}"}}"#)).is_empty());
        assert_eq!(evs(&put(&mut l, r#"{"lr1": "yes"}"#)), vec!["presend_live_ledger_mode:false"]);
        assert!(put(&mut l, &format!(r#"{{"lr1": "{m}"}}"#)).is_empty());
        assert_eq!(l.mode, Mode::Log);
        // "log", then the mode: it acts
        assert!(put(&mut l, r#"{"lr1": "log"}"#).is_empty(), "log -> log: no change");
        let o = put(&mut l, &format!(r#"{{"lr1": "{m}"}}"#));
        assert_eq!(evs(&o), vec!["presend_live_ledger_mode:true"]);
        assert_eq!(o[0].rec["dip62s"]["lr1"], m);
        assert_eq!(o[0].rec["was"]["dip62s"]["lr1"], "log");
        assert!(o[0].line.starts_with(&format!("  PRESEND LIVE LEDGER MODES dip62s: lr1 \"log\" -> \"{m}\"")), "{}", o[0].line);
        assert_eq!(l.mode.s(), m);
    }
    // a first read without the key, then live: live at once (only a FIRST-read probe / live is held)
    let mut l = st(true);
    assert!(put(&mut l, "{}").is_empty());
    put(&mut l, r#"{"lr1": "live"}"#);
    assert!(l.live());
    // an absent key releases the hold too (as dip62r's): off, then live acts
    let mut l = st(true);
    put(&mut l, r#"{"lr1": "live"}"#);
    put(&mut l, "{}");
    assert_eq!(l.mode, Mode::Off);
    put(&mut l, r#"{"lr1": "live"}"#);
    assert!(l.live());
}

#[test]
fn dip62s_probe_and_live_refused_in_a_run_that_does_not_send() {
    let mut l = st(false);
    assert!(put(&mut l, "{}").is_empty());
    for m in ["probe", "live"] {
        let o = put(&mut l, &format!(r#"{{"lr1": "{m}"}}"#));
        assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["err"].as_str().is_some_and(|e| e.contains("does not send"))), "{m}: {:?}", evs(&o));
        assert_eq!(l.mode, Mode::Log, "{m}");
        put(&mut l, "{}");
    }
    // log works in it
    put(&mut l, r#"{"lr1": "log"}"#);
    assert_eq!(l.mode, Mode::Log);
}

#[test]
fn dip62s_bad_value_keeps_the_old_and_absent_goes_back_to_default() {
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "live", "lr1_size": 0.3, "lr1_tau": 2, "lr1_exit": 2, "lr1_cu_price": 400000, "lr1_rule_ntr": [3, 9]}"#);
    assert!(l.live());
    assert_eq!((l.k.size, l.k.tau, l.k.exit, l.k.cu, l.k.rule.ntr_lo, l.k.rule.ntr_hi), (300_000_000, 2.0, 2, Some(400_000), 3, 9));
    let o = put(&mut l, r#"{"lr1": "on", "lr1_size": 3, "lr1_tau": 2, "lr1_exit": 99, "lr1_cu_price": -5, "lr1_rule_ntr": [3, 9]}"#);
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:false"; 4]);
    assert!(o.iter().all(|x| x.line.contains("REFUSED") && x.line.contains("the old value stays")));
    assert!(l.live());
    assert_eq!((l.k.size, l.k.exit, l.k.cu), (300_000_000, 2, Some(400_000)));
    // absent keys: back to the defaults (off, the study's values)
    let o = put(&mut l, "{}");
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:true"]);
    assert!(o[0].line.contains("LR1 OFF"), "{}", o[0].line);
    assert_eq!(l.k, Keys::defaults(SOL));
    assert_eq!(l.mode, Mode::Off);
    // the change history
    assert!(l.hist.iter().any(|h| h.contains("lr1_size 0.3 -> 0.2")), "{:?}", l.hist);
}

#[test]
fn dip62s_budgets_trip_back_to_log() {
    // max fills (live)
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "live", "lr1_max_fills": 2}"#);
    assert!(l.on_fill().is_empty());
    let o = l.on_fill();
    assert_eq!(evs(&o), vec!["lr1_budget:null", "presend_live_ledger_mode:true"]);
    assert_eq!(o[0].rec["budget"], "max_fills");
    assert_eq!(o[0].rec["mode"], "live");
    assert_eq!(o[0].rec["limits"]["lr1_max_fills"], 2);
    assert!(o[0].alert.is_some());
    assert!(o[0].line.starts_with("  LR1 BUDGET REACHED (max_fills: 2 fills >= 2): LR1 goes back to LOG by itself"), "{}", o[0].line);
    assert_eq!(o[1].rec["budget"], "max_fills");
    assert_eq!(o[1].rec["dip62s"]["lr1"], "log");
    assert_eq!((l.mode, l.held, l.latch, l.trips), (Mode::Log, true, Some("max_fills"), 1));
    // the file still says live: held; log then live with the budget still reached: straight back
    assert!(put(&mut l, r#"{"lr1": "live", "lr1_max_fills": 2}"#).is_empty());
    assert_eq!(l.mode, Mode::Log);
    put(&mut l, r#"{"lr1": "log", "lr1_max_fills": 2}"#);
    let o = put(&mut l, r#"{"lr1": "live", "lr1_max_fills": 2}"#);
    assert!(evs(&o).contains(&"lr1_budget:null".to_string()), "{:?}", evs(&o));
    assert_eq!(l.mode, Mode::Log);
    // raised: live again
    put(&mut l, r#"{"lr1": "log", "lr1_max_fills": 3}"#);
    put(&mut l, r#"{"lr1": "live", "lr1_max_fills": 3}"#);
    assert!(l.live());
    // fee cap (failed live buys) and loss cap (realized)
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "live", "lr1_fee_cap": 0.001}"#);
    assert!(l.on_failed(500_000).is_empty());
    assert_eq!(l.on_failed(500_000)[0].rec["budget"], "fee_cap");
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "live", "lr1_loss_cap": 0.01}"#);
    assert!(l.on_realized(-6_000_000).is_empty() && l.on_realized(1_000_000).is_empty());
    assert_eq!(l.on_realized(-5_000_000)[0].rec["budget"], "loss_cap");
    assert_eq!(l.realized, -10_000_000);
    // probe fees: their own budget, by default = lr1_fee_cap's value
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "probe", "lr1_fee_cap": 0.002}"#);
    assert_eq!(l.k.probe_cap(), 2_000_000);
    assert!(l.on_probe_land(1_000_000, Some(40), false).is_empty());
    let o = l.on_probe_land(1_000_000, None, true);
    assert_eq!(o[0].rec["budget"], "probe_fee_cap");
    assert_eq!(o[0].rec["mode"], "probe");
    assert!(o[0].line.contains("then \"probe\""), "{}", o[0].line);
    assert_eq!((l.mode, l.p_landed, l.p_next, l.p_pos.clone()), (Mode::Log, 2, 1, vec![40]));
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "probe", "lr1_fee_cap": 0.002, "lr1_probe_fee_cap": 0.005}"#);
    assert!(l.on_probe_land(4_000_000, Some(1), false).is_empty());
    assert_eq!(l.on_probe_land(1_000_000, Some(2), false)[0].rec["budget"], "probe_fee_cap");
    // the live budgets do not trip a probe, the probe budget not a live run
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "probe", "lr1_max_fills": 1}"#);
    assert!(l.on_fill().is_empty() && l.probe());
}

#[test]
fn dip62s_model_and_frequent_wallet_files() {
    let (m1, m2, bad, f1) = (tmp("m1.json"), tmp("m2.json"), tmp("bad.json"), tmp("f1.json"));
    std::fs::copy(td("lr1_model.json"), &m1).unwrap();
    let mut j: serde_json::Value = serde_json::from_slice(&std::fs::read(td("lr1_model.json")).unwrap()).unwrap();
    std::fs::write(&m2, j.to_string()).unwrap();
    // a file whose trees do not reproduce its own self test is refused (one leaf's value changed)
    let leaf = j["trees"][0]["leaf"].as_array().unwrap().iter().position(|x| x.as_u64() == Some(1)).unwrap();
    j["trees"][0]["vb"][leaf] = serde_json::json!(f64::to_bits(0.5));
    j["trees"][0]["v"][leaf] = serde_json::json!(0.5);
    std::fs::write(&bad, j.to_string()).unwrap();
    std::fs::write(&f1, serde_json::json!({"lr1_freq": 1, "run": "t", "min_trades": 300, "wallets": [bs58::encode([7u8; 32]).into_string(), bs58::encode([8u8; 32]).into_string()]}).to_string()).unwrap();
    let mut l = st(true);
    put(&mut l, "{}");
    let o = put(&mut l, &format!(r#"{{"lr1": "log", "lr1_model": "{m1}", "lr1_freq": "{f1}"}}"#));
    assert_eq!(evs(&o), vec!["presend_live_ledger_mode:true"]);
    let o = l.files();
    assert_eq!(evs(&o), vec!["lr1_model:true", "lr1_freq:true"]);
    let id = l.model.as_ref().unwrap().id.clone();
    assert_eq!(l.model.as_ref().unwrap().gbt.trees(), 61);
    assert_eq!(l.freq.as_ref().unwrap().set.len(), 2);
    assert!(l.files().is_empty(), "unchanged files: not read again");
    // a bad file: refused, the old model stays
    put(&mut l, &format!(r#"{{"lr1": "log", "lr1_model": "{bad}", "lr1_freq": "{f1}"}}"#));
    let o = l.files();
    assert_eq!(evs(&o), vec!["lr1_model:false"]);
    assert!(o[0].rec["err"].as_str().unwrap().contains("self test FAILED"), "{}", o[0].rec);
    assert!(o[0].line.contains("the old one stays"), "{}", o[0].line);
    assert_eq!(l.model.as_ref().unwrap().id, id);
    // a good one again (another path): loaded
    put(&mut l, &format!(r#"{{"lr1": "log", "lr1_model": "{m2}", "lr1_freq": "{f1}"}}"#));
    assert_eq!(evs(&l.files()), vec!["lr1_model:true"]);
    // none at all: the model selector can not fire
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, &format!(r#"{{"lr1": "log", "lr1_model": "{}", "lr1_freq": "{}"}}"#, tmp("none1"), tmp("none2")));
    let o = l.files();
    assert_eq!(evs(&o), vec!["lr1_model:false", "lr1_freq:false"]);
    assert!(o[0].line.contains("NONE in use"), "{}", o[0].line);
    assert!(l.model.is_none() && l.freq.is_none());
    // the frequent-wallet file's own refusals
    assert!(lr1::Freq::from_bytes(br#"{"lr1_freq": 1, "wallets": []}"#).is_err());
    assert!(lr1::Freq::from_bytes(br#"{"lr1_freq": 1, "wallets": ["xx"]}"#).is_err());
    assert!(lr1::Freq::from_bytes(br#"{"wallets": ["11111111111111111111111111111111"]}"#).is_err());
    for p in [m1, m2, bad, f1] { let _ = std::fs::remove_file(p); }
}

/// THE MODEL'S EVALUATOR = SKLEARN: the frozen RB-lchnoi on 1,184 rows of the study's held-out create-slot events (sklearn's own float64
/// predictions, written by lr1_model_export.py)
#[test]
fn dip62s_model_evaluator_equals_sklearn() {
    let m = lr1::Model::from_bytes(&std::fs::read(td("lr1_model.json")).unwrap()).unwrap();
    assert_eq!((m.gbt.trees(), m.selftest_max), (61, 0.0));
    let fx: serde_json::Value = serde_json::from_slice(&std::fs::read(td("model_fixture.json")).unwrap()).unwrap();
    let rows = fx["rows"].as_array().unwrap();
    assert!(rows.len() > 1000);
    let (mut worst, mut fires) = (0f64, 0);
    for r in rows {
        let mut x = [0f32; lr1::NF];
        for (k, v) in r["x"].as_array().unwrap().iter().enumerate() { x[k] = v.as_f64().unwrap() as f32; }
        let want = f64::from_bits(r["pb"].as_u64().unwrap());
        let got = m.gbt.predict(&x);
        worst = worst.max((got - want).abs());
        assert_eq!(lr1::model_fires(got, 1.0), r["fire"].as_bool().unwrap());
        if lr1::model_fires(got, 1.0) { fires += 1; }
    }
    assert!(worst <= 1e-9, "max |diff| {worst:e}");
    assert_eq!(worst, 0.0, "bit for bit");
    assert!(fires > 500);
    // the study's fire rule compares in float32: a prediction a hair above 0.001 in f64 but equal in f32 does not fire
    assert!(!lr1::model_fires(0.001_000_000_01, 1.0) && lr1::model_fires(0.0011, 1.0));
}

struct Fx { v: serde_json::Value, freq: rustc_hash::FxHashSet<Pk> }
fn fixture() -> Fx {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(td("feature_fixture.json")).unwrap()).unwrap();
    let freq = v["freq"].as_array().unwrap().iter().map(|w| pk(w.as_str().unwrap())).collect();
    Fx { v, freq }
}
/// one fixture token through the book: (its triggers, the fixture's events by (s, i, j))
fn run_tok(t: &serde_json::Value, bot: &dyn Fn(&Pk) -> bool) -> Vec<lr1::Trig> {
    let mut b = lr1::Book::new(&[USER]);
    let c = &t["create"];
    let mint = pk(t["mint"].as_str().unwrap());
    b.create(mint, c["slot"].as_u64().unwrap(), pk(c["creator"].as_str().unwrap()), pk(c["signer"].as_str().unwrap()), false);
    let mut out = Vec::new();
    for r in t["rows"].as_array().unwrap() {
        let u = |k: usize| r[k].as_u64().unwrap();
        if let Some(tr) = b.trade(&mint, u(0), u(1) as u32, u(2) as u32, pk(r[3].as_str().unwrap()), u(4) == 1, u(5), u(6), u(7), u(8), bot) { out.push(tr); }
    }
    out
}

/// THE 35 INPUTS = THE STUDY'S: every create-slot event of 70 recorded tokens (12-03, the study's held-out day) through the engine's book
#[test]
fn dip62s_features_equal_the_study() {
    let fx = fixture();
    let m = lr1::Model::from_bytes(&std::fs::read(td("lr1_model.json")).unwrap()).unwrap();
    let bot = |u: &Pk| fx.freq.contains(u);
    let (mut n, mut same, mut fires) = (0, 0, 0);
    for t in fx.v["tokens"].as_array().unwrap() {
        let trig = run_tok(t, &bot);
        let evs = t["events"].as_array().unwrap();
        assert_eq!(trig.len(), evs.len(), "{}: every study event is a trigger and nothing else", t["mint"]);
        for (tr, ev) in trig.iter().zip(evs) {
            assert_eq!((tr.row.s, tr.row.i as u64, tr.row.j as u64), (ev["s"].as_u64().unwrap(), ev["i"].as_u64().unwrap(), ev["j"].as_u64().unwrap()));
            let want: Vec<f32> = ev["x"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
            n += 1;
            let diff: Vec<usize> = (0..lr1::NF).filter(|&c| !lr1::DROPPED.contains(&c) && tr.x[c].to_bits() != want[c].to_bits()).collect();
            // the only difference that can not be removed: the study's window sums are differences of whole-day float cumulative sums
            for &c in &diff {
                assert!(["bs5", "bs25", "net100"].contains(&lr1::FEAT[c]), "{} {}: {} engine {} study {}", t["mint"], ev["s"], lr1::FEAT[c], tr.x[c], want[c]);
                assert!((tr.x[c] - want[c]).abs() <= 1e-6 * want[c].abs().max(1.0), "{}: {} vs {}", lr1::FEAT[c], tr.x[c], want[c]);
            }
            if diff.is_empty() { same += 1; }
            let p = m.gbt.predict(&tr.x);
            assert_eq!(lr1::model_fires(p, 1.0), ev["fire"].as_bool().unwrap(), "{} fire", t["mint"]);
            // sklearn's prediction on the study's own inputs (the JSON's decimal: within an ULP)
            if diff.is_empty() { assert!((p - ev["pred"].as_f64().unwrap()).abs() <= 1e-15, "{} pred {p} vs {}", t["mint"], ev["pred"]); }
            assert_eq!(lr1::Rule::L1.check(&tr.x).is_none(), ev["l1"].as_bool().unwrap());
            if lr1::model_fires(p, 1.0) { fires += 1; }
        }
    }
    assert!(n >= 400 && fires >= 50, "{n} events, {fires} fires");
    assert!(same as f64 >= 0.99 * n as f64, "{same} of {n} identical");
}

/// THE PAPER = THE STUDY'S: the landing / exit prices of the 10 landing rows (spill rule, exit 1 slot after landing) and the M0 fol8 net
#[test]
fn dip62s_paper_equals_the_study() {
    let fx = fixture();
    let m = lr1::Model::from_bytes(&std::fs::read(td("lr1_model.json")).unwrap()).unwrap();
    let bot = |u: &Pk| fx.freq.contains(u);
    let mut n = 0;
    for t in fx.v["tokens"].as_array().unwrap() {
        let mint = pk(t["mint"].as_str().unwrap());
        for (tr, ev) in run_tok(t, &bot).iter().zip(t["events"].as_array().unwrap()) {
            if !lr1::model_fires(m.gbt.predict(&tr.x), 1.0) { continue; }
            let mut p = lr1::Paper::default();
            for (s, i) in t["maxi"].as_object().unwrap() { p.note_idx(s.parse().unwrap(), i.as_u64().unwrap()); }
            p.open(1, tr, 0.2, lr1::GUARD, 1, serde_json::Value::Null);
            for r in t["rows"].as_array().unwrap() {
                let u = |k: usize| r[k].as_u64().unwrap();
                p.trade(&mint, u(0), u(1) as u32, u(2) as u32, u(4) == 1, false, u(5), u(7), u(8));
            }
            let out = p.due(u64::MAX / 4, 0);
            assert_eq!(out.len(), 1);
            let rows = out[0].rec["rows"].as_array().unwrap();
            let pp = &ev["paper"];
            for l in 0..10 {
                let (a, b) = (rows[l]["p_land"].as_f64().unwrap(), pp["p_land"][l].as_f64().unwrap());
                assert!((a - b).abs() <= 1e-12 * b.abs(), "{} row {l} land {a} vs {b}", t["mint"]);
                let (a, b) = (rows[l]["p_exit"].as_f64().unwrap(), pp["p_exit"][l].as_f64().unwrap());
                assert!((a - b).abs() <= 1e-12 * b.abs(), "{} row {l} exit {a} vs {b}", t["mint"]);
            }
            assert!((out[0].m0[1] - pp["m0_fol8"].as_f64().unwrap()).abs() <= 1e-12, "{} m0 fol8 {} vs {}", t["mint"], out[0].m0[1], pp["m0_fol8"]);
            assert!((out[0].rec["groups"]["M0"]["fill"].as_f64().unwrap() - pp["fill"].as_f64().unwrap()).abs() < 1e-9);
            n += 1;
        }
    }
    assert!(n >= 50, "{n} papers");
}

#[test]
fn dip62s_rule_l1_and_its_keys() {
    let mut x = [0f32; lr1::NF];
    x[0] = 1.0; x[1] = 2.5; x[11] = 6.0; x[19] = 0.0; x[3] = 44.0;
    assert_eq!(lr1::Rule::L1.check(&x), None);
    let mut y = x; y[1] = 1.9; assert_eq!(lr1::Rule::L1.check(&y), Some("rule_min_buy"));
    let mut y = x; y[11] = 13.0; assert_eq!(lr1::Rule::L1.check(&y), Some("rule_ntr"));
    let mut y = x; y[11] = 4.0; assert_eq!(lr1::Rule::L1.check(&y), Some("rule_ntr"));
    let mut y = x; y[19] = 1.0; assert_eq!(lr1::Rule::L1.check(&y), Some("rule_sold"));
    assert_eq!(lr1::Rule { no_sell: false, ..lr1::Rule::L1 }.check(&y), None);
    let mut y = x; y[3] = 45.5; assert_eq!(lr1::Rule::L1.check(&y), Some("rule_curve"));
    assert_eq!(lr1::Rule { curve_max: 50.0, ..lr1::Rule::L1 }.check(&y), None);
    let mut y = x; y[0] = 0.0; assert_eq!(lr1::Rule::L1.check(&y), Some("rule_not_buy"));
    let mut y = x; y[4] = 1.0; assert_eq!(lr1::Rule::L1.check(&y), Some("rule_age"));
    // the keys reach the rule
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "log", "lr1_selector": "rule", "lr1_rule_min_buy": 3, "lr1_rule_ntr": [2, 6], "lr1_rule_no_sell": "off", "lr1_rule_curve_max": 60}"#);
    assert_eq!((l.k.sel, l.k.rule), (Sel::Rule, lr1::Rule { min_buy: 3.0, ntr_lo: 2, ntr_hi: 6, no_sell: false, curve_max: 60.0 }));
    assert_eq!(l.k.rule.check(&x), Some("rule_min_buy"));
}

#[test]
fn dip62s_book_rules() {
    let (mint, cr) = ([0x31u8; 32], [0xC1u8; 32]);
    let no = |_: &Pk| false;
    let s0 = 1000u64;
    let v0 = 30 * SOL; let t0 = 1_073_000_000_000_000u64;
    // a constant-product curve: (vsol, vtok) after buying `sol`
    let after = |v: u64, t: u64, sol: u64| -> (u64, u64, u64) { let q = (t as u128 * sol as u128 / (v + sol) as u128) as u64; (v + sol, t - q, q) };
    // a Mayhem launch is not followed
    let mut b = lr1::Book::new(&[USER]);
    b.create(mint, s0, cr, cr, true);
    let (v, t, q) = after(v0, t0, SOL);
    assert!(b.trade(&mint, s0, 5, 0, [1; 32], true, SOL, q, v, t, &no).is_none());
    assert_eq!(b.st.mayhem, 1);
    // followed: a buy >= 0.5 SOL in the create slot is a trigger; < 0.5 is not; a later slot is not; ours never
    let mut b = lr1::Book::new(&[USER]);
    b.create(mint, s0, cr, cr, false);
    // (the study's amounts are float32: 0.499999999 SOL IS 0.5 there, so the test's small buy is 0.49)
    let (v1, t1, q1) = after(v0, t0, 490_000_000);
    assert!(b.trade(&mint, s0, 3, 0, cr, true, 490_000_000, q1, v1, t1, &no).is_none());
    assert!(lr1::is_event(&lr1::Row::raw(s0, 1, 0, [1; 32], true, false, SOL / 2 - 1, 1, v0, t0)), "f32(0.499999999) = 0.5: an event, as in the study");
    let (v2, t2, q2) = after(v1, t1, 2 * SOL);
    let tr = b.trade(&mint, s0, 9, 0, [2; 32], true, 2 * SOL, q2, v2, t2, &no).expect("a trigger");
    assert_eq!((tr.prior, tr.x[11], tr.x[12], tr.x[30], tr.vsol, tr.taken), (1, 2.0, 1.0, 1.0, v2, false));
    let (v3, t3, q3) = after(v2, t2, SOL);
    assert!(b.trade(&mint, s0, 10, 0, USER, true, SOL, q3, v3, t3, &no).is_none(), "ours: never a trigger");
    let (v4, t4, q4) = after(v3, t3, SOL);
    assert!(b.trade(&mint, s0 + 1, 1, 0, [3; 32], true, SOL, q4, v4, t4, &no).is_none(), "after the create slot");
    // out of order: a trade arriving late with an EARLIER index is in the next trigger's past; one with a later index is not
    let mut b = lr1::Book::new(&[USER]);
    b.create(mint, s0, cr, cr, false);
    let (va, ta, qa) = after(v0, t0, SOL);
    let (vb, tb, qb) = after(va, ta, SOL);
    let (vc, tc, qc) = after(vb, tb, SOL);
    assert!(b.trade(&mint, s0, 30, 0, [5; 32], true, SOL, qc, vc, tc, &no).is_some());
    let late = b.trade(&mint, s0, 10, 0, [4; 32], true, SOL, qa, va, ta, &no).expect("a trigger");
    assert_eq!(late.prior, 0, "the index-30 trade is after it: not in its inputs");
    let mid = b.trade(&mint, s0, 20, 0, [6; 32], true, SOL, qb, vb, tb, &no).expect("a trigger");
    assert_eq!((mid.prior, mid.x[11]), (1, 2.0));
    assert_eq!(b.st.late_rows, 2);
    // one LR1 buy per token
    b.take(&mint);
    let (vd, td_, qd) = after(vc, tc, SOL);
    assert!(b.trade(&mint, s0, 40, 0, [7; 32], true, SOL, qd, vd, td_, &no).unwrap().taken);
    // a curve that breaks the constant product: the token is no longer followed
    let mut b = lr1::Book::new(&[USER]);
    b.create(mint, s0, cr, cr, false);
    assert!(b.trade(&mint, s0, 1, 0, [8; 32], true, SOL, qa, va, ta, &no).is_some());
    assert!(b.trade(&mint, s0, 2, 0, [9; 32], true, SOL, qb, vb + 5 * SOL, tb, &no).is_none());
    assert_eq!(b.st.not_cp, 1);
    assert!(b.trade(&mint, s0, 3, 0, [9; 32], true, SOL, qc, vc, tc, &no).is_none());
    // prep_c.py's fake mint (a buy > 20 SOL on a curve under 35 SOL before it)
    let mut b = lr1::Book::new(&[USER]);
    b.create(mint, s0, cr, cr, false);
    let (vf, tf, qf) = after(v0, t0, 21 * SOL);
    assert!(b.trade(&mint, s0, 1, 0, [9; 32], true, 21 * SOL, qf, vf, tf, &no).is_none());
    assert_eq!(b.st.fake, 1);
    // pruned two slots after its create slot
    let mut b = lr1::Book::new(&[USER]);
    b.create(mint, s0, cr, cr, false);
    b.prune(s0 + 2);
    assert_eq!(b.len(), 1);
    b.prune(s0 + 3);
    assert!(b.is_empty());
    // the study's own wallets are ours too
    assert!(lr1::Book::new(&[]).ours.contains(&pk(lr1::STUDY_OURS[0])));
}

/// THE LIVE CHECKS: the regular hot buy's order; one position per token across every arm (an open position on the token in the regular
/// book, a pre-send position / armed window, our token account / cool-down), the blocklist, near leaders
#[test]
fn dip62s_live_checks_one_position_and_blocklist() {
    let ok = Chk { launch: Some((true, true)), near_on: true, near: true, max_inflight: 1, size: 200_000_000, max_fills: 30, cap: SOL, sends: true, can_fire: true, live: true, ..Default::default() };
    assert_eq!(live_why(&ok), None);
    let w = |f: &dyn Fn(&mut Chk)| { let mut c = ok.clone(); f(&mut c); live_why(&c) };
    assert_eq!(w(&|c| c.verdict = Some("below_tau")), Some("below_tau"));
    assert_eq!(w(&|c| c.taken = true), Some("token_taken"));
    assert_eq!(w(&|c| c.launch = None), Some("no_launch_accounts"));
    assert_eq!(w(&|c| c.launch = Some((false, true))), Some("legacy_create"));
    assert_eq!(w(&|c| c.launch = Some((true, false))), Some("non_vanilla"));
    assert_eq!(w(&|c| c.near = false), Some("far_leader"));
    assert_eq!(w(&|c| { c.near = false; c.near_on = false; }), None, "lr1_near off");
    assert_eq!(w(&|c| c.skip_client = true), Some("skip_client"));
    assert_eq!(w(&|c| c.no_fire = true), Some("no_new_buys"));
    // one position per token: any arm's position on the token in the regular book (regular, LR1) / --max-inflight
    assert_eq!(w(&|c| { c.open_on_token = true; c.open_n = 1; }), Some("open_on_token"));
    assert_eq!(w(&|c| c.open_n = 1), Some("max_open"));
    // ... a pre-send / PD7 / HM1 / DEVX / SPLIT / MH1 / WF1 / BT position or armed window (pslive blocks_reactive), our account / cool-down
    for b in ["presend_position", "presend_position_open", "presend_armed"] { assert_eq!(w(&|c| c.blocks = Some(b)), Some(b)); }
    for b in ["presend_ata_open", "presend_cooldown"] { assert_eq!(w(&|c| c.more = Some(b)), Some(b)); }
    assert_eq!(w(&|c| c.blocklisted = true), Some("lr1_blocklist"));
    assert_eq!(w(&|c| c.paused = true), Some("paused"));
    assert_eq!(w(&|c| { c.bal = 200_000_000; }), Some("balance"));
    assert_eq!(w(&|c| { c.bal = 300_000_000; }), None);
    assert_eq!(w(&|c| { c.fills = 29; c.inflight = 1; }), Some("lr1_fills_pending"));
    assert_eq!(w(&|c| { c.fills = 29; c.inflight = 1; c.live = false; }), None, "a probe has no fills budget");
    assert_eq!(w(&|c| c.cap = 100_000_000), Some("lr1_size_cap"));
    assert_eq!(w(&|c| c.can_fire = false), Some("run_not_live"));
    assert_eq!(w(&|c| { c.can_fire = false; c.sends = false; }), None, "log mode: the checks only");
}

/// a probe can NEVER fill: min_out u64::MAX (pump's buy fails it on chain); live = the regular hot buy's guard on the post-trigger curve
#[test]
fn dip62s_probe_min_out_is_max_live_is_the_regular_guard() {
    let (v, t) = (36_000_000_000u64, 894_000_000_000_000u64);
    assert_eq!(min_out(true, 200_000_000, v, t, 95, 30, 1.05), u64::MAX);
    // the regular hot path's own formula (dipmode: rq / r_min)
    let fr = (95u64 + 30).max(1) as f64 / 1e4;
    let rq = (t as u128 * (200_000_000f64 / (1.0 + fr)) as u128 / (v as u128 + (200_000_000f64 / (1.0 + fr)) as u128)) as f64;
    assert_eq!(min_out(false, 200_000_000, v, t, 95, 30, 1.05), ((rq / 1.05).floor() as u64).max(1));
    assert!(min_out(false, 200_000_000, v, t, 95, 30, 1.05) < min_out(false, 200_000_000, v, t, 95, 30, 1.0));
}

fn pos(probe: bool) -> super::LivePos {
    let mint = [0x44u8; 32];
    super::LivePos { mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC1; 32]), dump_sig: "TRIG".into(), dump_slot: 500, dump_idx: 120, t_dump_rx: 1_000_000_000,
        dump_vsol: 0, dump_vtok: 0, score: 0.0, t_fire_ns: 1_002_000_000, buy_sig: "BUY".into(), buy_sig_b: [1; 64], route: "route:jito".into(), leader: "L".into(), client: "C".into(),
        tips: 1000, spend: 200_000_000, min_out: u64::MAX, send_slot: 500, land: None, tokens: 0, sol_in: 0, buy_ok: None, exit: None, sell_land: None, pos: None,
        fired_at: std::time::Instant::now(), vars: Vec::new(), reg: false, lr1: Some(super::Lr1Pos { probe, id: 7, hold: 1, cu: None, logged: false, land: None, mid: None }) }
}

#[test]
fn dip62s_probe_landing_record_and_kinds() {
    let p = pos(true);
    assert_eq!(p.kind(), Some("lr1probe"));
    assert_eq!(pos(false).kind(), Some("lr1"));
    let r = super::lr1_probe_rec(&p, 7, Some(500), Some(185), Some(105_000), Some("6042".into()), Some(1_040_000_000), "exec");
    assert_eq!((r["ev"].as_str(), r["kind"].as_str(), r["result"].as_str()), (Some("lr1_probe"), Some("lr1probe"), Some("landed_failed")));
    assert_eq!((r["pos_after_trigger"].as_i64(), r["slots_after"].as_i64(), r["next_slot"].as_bool()), (Some(65), Some(0), Some(false)));
    assert_eq!((r["ms_after_trigger"].as_f64(), r["ms_fire_to_seen"].as_f64()), (Some(40.0), Some(38.0)));
    assert_eq!((r["trigger"]["idx"].as_u64(), r["landed"]["idx"].as_u64(), r["fee"].as_u64(), r["leader"].as_str()), (Some(120), Some(185), Some(105_000), Some("L")));
    let r = super::lr1_probe_rec(&p, 7, Some(501), Some(12), None, None, None, "rpc_poll");
    assert_eq!((r["pos_after_trigger"].is_null(), r["slots_after"].as_i64(), r["next_slot"].as_bool()), (true, Some(1), Some(true)));
    let r = super::lr1_probe_rec(&p, 7, None, None, None, None, None, "rpc_poll");
    assert_eq!((r["result"].as_str(), r["landed"].is_null()), (Some("not_landed"), true));
    // the landing into its budget: the position counts (same slot), a later slot counts as "next slot"
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "log"}"#);
    put(&mut l, r#"{"lr1": "probe"}"#);
    let mut q = pos(true);
    super::lr1_probe_land(&mut q, 500, Some(160), Some(100_000), None, 1_030_000_000, "exec", &super::DipLog(None));
    assert!(q.lr1.unwrap().logged && q.lr1.unwrap().land == Some((500, Some(160), Some(100_000))));
    super::lr1_resolve(&mut l, &q, q.lr1.unwrap(), Some(500), 365_000, None, &super::DipLog(None));
    assert_eq!((l.p_landed, l.fee_probe, l.p_pos.clone()), (1, 100_000, vec![40]));
    let q = pos(true);
    super::lr1_resolve(&mut l, &q, q.lr1.unwrap(), Some(502), 365_000, None, &super::DipLog(None));
    assert_eq!((l.p_landed, l.p_next, l.fee_probe), (2, 1, 465_000));
    super::lr1_resolve(&mut l, &q, q.lr1.unwrap(), None, 365_000, None, &super::DipLog(None));
    assert_eq!(l.p_not_landed, 1);
    assert_eq!(l.probe_q(), Some((40, 40, 40)));
    // a live buy that failed / did not land: its budget
    let q = pos(false);
    put(&mut l, r#"{"lr1": "live"}"#);
    super::lr1_resolve(&mut l, &q, q.lr1.unwrap(), Some(500), 365_000, None, &super::DipLog(None));
    super::lr1_resolve(&mut l, &q, q.lr1.unwrap(), None, 365_000, None, &super::DipLog(None));
    assert_eq!((l.failed, l.fee_failed, l.not_landed), (1, 365_000, 1));
}

/// LR1 fills never count toward --max-buys (as dip62r's regular fills)
#[test]
fn dip62s_max_buys_untouched() {
    use super::regctl::max_buys_hit;
    // 3 landed buys of which 1 regular-hot and 2 LR1: the run's own count is 0
    assert!(!max_buys_hit(1, 3, 1 + 2));
    assert!(max_buys_hit(1, 4, 1 + 2));
    assert!(!max_buys_hit(0, 100, 0), "0 = unlimited");
}

/// the CU price override: inert without a scope (the build is dip62r's), inside a scope the buy carries it, restored after
#[test]
fn dip62s_cu_price_override_is_scoped() {
    let l = arbx::snipe_build::launch_from_target([0x55; 32], [0xC1; 32]);
    let key = |v: Vec<arbx::build::Ix>| -> Vec<(Pk, Vec<u8>, Vec<(Pk, bool, bool)>)> { v.into_iter().map(|x| (x.program, x.data, x.accounts.iter().map(|m| (m.key, m.signer, m.writable)).collect())).collect() };
    let base = key(crate::build_buy_spend(USER, &l, None, 200_000_000, 1).0);
    assert_eq!(crate::cu_ovr(), None);
    {
        let _s = crate::cu_scope(None);
        assert_eq!(key(crate::build_buy_spend(USER, &l, None, 200_000_000, 1).0), base, "no override: nothing changes");
    }
    let over = { let _s = crate::cu_scope(Some(777_000)); assert_eq!(crate::cu_ovr(), Some(777_000)); key(crate::build_buy_spend(USER, &l, None, 200_000_000, 1).0) };
    assert_ne!(over, base);
    assert_eq!(over.len(), base.len());
    let diff: Vec<usize> = (0..base.len()).filter(|&i| over[i] != base[i]).collect();
    assert_eq!(diff.len(), 1, "only the CU price instruction");
    assert_eq!(over[diff[0]].1, arbx::build::cu_price_ix(777_000).data);
    assert_eq!(crate::cu_ovr(), None, "restored");
    assert_eq!(key(crate::build_buy_spend(USER, &l, None, 200_000_000, 1).0), base);
}

#[test]
fn dip62s_greedy_paper_sums_status_and_run_end() {
    let mut l = st(true);
    put(&mut l, "{}");
    put(&mut l, r#"{"lr1": "log", "lr1_size": 0.2}"#);
    // the study's one-position greedy: a pass within 2 slots of the last accepted one is not counted
    assert_eq!(l.greedy(100, true), (true, true));
    assert_eq!(l.greedy(102, false), (false, false));
    assert_eq!(l.greedy(103, true), (true, true));
    assert_eq!(l.greedy(104, true), (false, false));
    l.paper_done([0.01, 0.008, 0.006, 0.005], true, true);
    l.paper_done([-0.01, -0.008, -0.006, -0.007], true, false);
    l.paper_done([0.5, 0.5, 0.5, 0.5], false, false);
    assert_eq!((l.pap_n, l.pap_all_n, l.pap_near_n), (3, 2, 1));
    assert!((l.pap_all[1] - 0.0).abs() < 1e-12 && (l.pap_near[3] - 0.005).abs() < 1e-12);
    let s = l.line();
    assert!(s.starts_with(" | LR1 LOG: triggers 0 passes 0 would-fire 0 | paper 3 done: M0 fol8 +0.0000 cal -0.0020 SOL (2 greedy), near fol8 +0.0080 cal +0.0050 SOL (1 greedy)"), "{s}");
    assert!(s.contains("| keys size 0.200 sel model tau 1 rule 2/5-12/nosell/45 guard 1.05 exit 1 near on cu - | model none freq none"), "{s}");
    let j = l.json().unwrap();
    assert_eq!(j["mode"], "log");
    assert_eq!(j["keys"]["lr1_size"], 0.2);
    assert_eq!(j["keys"]["lr1_rule_ntr"], serde_json::json!([5, 12]));
    assert_eq!(j["paper"]["done"], 3);
    assert!(j["hist"].as_array().unwrap().iter().any(|h| h.as_str().unwrap().contains("lr1 \"off\" -> \"log\"")));
}
