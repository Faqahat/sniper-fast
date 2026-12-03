// ===================================================================================================================
// dip62q DX1 tests (a child of dip62m_tests: its helpers): the scorer "devx_score" and "devx_keep_on_t2".
//   the core (src/dx1.rs): the model file (load, the self test, every refusal), the 65 inputs on a hand-computed tape, the tape's order
//   the keys (ps62q.rs): parse, a bad value refused, absent = off
//   the engine: no key = dip62p (no record part, no filter-state key, the same tries); refused without a model; a first-read "live"
//     held; LOG records the verdicts and sends as before; LIVE withholds a failing slot ("devx_score"), with the quiet gate live a try
//     goes only if both pass; a window armed while the scorer was off is not judged; a changed / bad model file
//   "devx_keep_on_t2": off = the T2 trigger ends the DEVX window "superseded" (dip62p); on = the T2 trigger does not arm, recorded
//   #[ignore] dip62q_dx1_agreement: the study's own windows through the engine-side inputs (dx1_fixture.py; BUILD.md)
// ===================================================================================================================
use super::*;
use super::super::ps62q::{self, dctl_parse};
use arbx::dx1;

fn qdir() -> std::path::PathBuf { let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("dip62q-tests"); let _ = std::fs::create_dir_all(&p); p }
fn fi(name: &str) -> usize { dx1::FEAT.iter().position(|f| *f == name).unwrap() }
/// THE TESTS' MODEL: one tree on "n_tr" (the others' trades before the slot): >= 2 -> +0.01 (pass at theta 0.001), fewer or missing -> -0.01
fn tmodel(dev: &Pk, bd: &[Pk]) -> serde_json::Value {
    let row = |n: Option<f64>, p: f64| { let mut x = vec![serde_json::Value::Null; dx1::NF]; if let Some(v) = n { x[fi("n_tr")] = v.into(); } serde_json::json!({"x": x, "p": p}) };
    serde_json::json!({"dx1_model": 1, "built_utc": "2026-12-03T00:00:00Z", "theta": 0.001, "features": dx1::FEAT.to_vec(), "base": 0.0,
        "trees": [{"f": [fi("n_tr"), 0, 0], "t": [1.5, 0.0, 0.0], "ml": [1, 0, 0], "l": [1, 0, 0], "r": [2, 0, 0], "v": [0.0, -0.01, 0.01], "leaf": [0, 1, 1]}],
        "hist": {"as_of_slot": 1, "as_of_t": 1_700_000_000.0, "half_life_s": 184_896.0, "shrink": 3.0, "devs": {b58(dev): {"n": 10, "m5": 0.001, "m10": 0.002, "m30": 0.003, "ew_num": 0.02, "ew_den": 5.0, "flat10": 0.4, "fol10": 2.5,
            "age10": 12.0, "age_sd10": 3.0, "t_last": 1_699_996_400.0, "delay": 3, "live": true}}},
        "market": {"y6": -0.004, "y24": -0.005, "fol6": 2.5, "fol24": 2.1, "n6": 670}, "lists": {"bd": bd.iter().map(b58).collect::<Vec<_>>(), "fp": [], "reg": []},
        "selftest": [row(Some(5.0), 0.01), row(Some(0.0), -0.01), row(None, -0.01)]})
}
fn mfile(name: &str, j: &serde_json::Value) -> String {
    let p = qdir().join(format!("dx1-{}-{name}.json", std::process::id())).to_string_lossy().into_owned();
    std::fs::write(&p, serde_json::to_vec(j).unwrap()).unwrap();
    p
}
/// the control file's keys through both readers (dip62m's and dip62q's), as a control read does
fn dq(c: &mut Ctx, s: &str) { c.p.m62_ctl_apply(m_parse(s.as_bytes(), S), "test"); c.p.m62q_ctl_apply(dctl_parse(s.as_bytes()), "test"); c.pump(); }

/// THE MODEL FILE and THE INPUTS, pure
#[test]
fn dip62q_dx1_model_and_features_pure() {
    let (d, a, b) = (w(0x41), w(0xA1), w(0xB1));
    let j = tmodel(&d, &[a]);
    let m = dx1::Model::from_bytes(&serde_json::to_vec(&j).unwrap()).unwrap();
    assert_eq!((m.gbt.trees(), m.theta, m.devs.len(), m.bd.len(), m.selftest_n, m.selftest_max, m.id.len()), (1, 0.001, 1, 1, 3, 0.0, 8));
    let mut x = [f64::NAN; dx1::NF];
    assert_eq!((m.gbt.predict(&x), m.pass(m.gbt.predict(&x))), (-0.01, false), "a missing input goes the node's own way");
    x[fi("n_tr")] = 2.0;
    assert_eq!((m.gbt.predict(&x), m.pass(0.01), m.pass(0.001)), (0.01, true, false), "a slot passes ABOVE theta");
    // every refusal: not a model file, other inputs, a split that walks back, a self test the trees do not reproduce, a bad list entry
    let bad = |f: &dyn Fn(&mut serde_json::Value)| { let mut k = j.clone(); f(&mut k); dx1::Model::from_bytes(&serde_json::to_vec(&k).unwrap()).err().unwrap_or_default() };
    assert!(bad(&|k| k["dx1_model"] = 2.into()).contains("not a DX1 scorer file"));
    assert!(bad(&|k| k["features"][3] = "other".into()).contains("not the engine's 65 inputs"));
    assert!(bad(&|k| k["trees"][0]["l"][0] = 0.into()).contains("a bad split"));
    assert!(bad(&|k| k["trees"][0]["f"][0] = 65.into()).contains("a bad split"));
    assert!(bad(&|k| k["selftest"][0]["p"] = 0.02.into()).contains("self test FAILED"));
    assert!(bad(&|k| k["lists"]["bd"][0] = "x".into()).contains("not wallets"));
    assert!(bad(&|k| k["theta"] = serde_json::Value::Null).contains("theta"));
    assert!(dx1::Model::from_bytes(b"{").is_err());
    // THE TAPE: create slot 100: the dev buys 150M tokens for 5 SOL, then A (a botdepth wallet) 25M for 1 SOL; B buys 45M at 101; A sells
    // all at 103; the dev sells 50M + 10M in ONE tx at 104. A late row goes to its place
    let r = |s: u64, i: u32, w: Pk, buy: bool, sol: f64, tok: f64, vs: f64, vt: f64| dx1::Row { s, i, w, buy, sol, tok, vs, vt };
    let mut rows = Vec::new();
    for x in [r(100, 1, d, true, 5.0, 150e6, 35.0, 923e6), r(100, 2, a, true, 1.0, 25e6, 36.0, 898e6), r(103, 1, a, false, 0.9, 25e6, 37.1, 878e6), r(104, 3, d, false, 2.0, 50e6, 35.1, 928e6), r(104, 3, d, false, 0.3, 10e6, 34.8, 938e6),
        r(101, 5, b, true, 2.0, 45e6, 38.0, 853e6)] { dx1::push(&mut rows, x); }
    assert_eq!(rows.iter().map(|x| (x.s, x.i)).collect::<Vec<_>>(), vec![(100, 1), (100, 2), (101, 5), (103, 1), (104, 3), (104, 3)]);
    assert_eq!(rows[5].tok, 10e6, "rows of one tx keep their order");
    let bt = 1_700_000_000.0;
    let x = dx1::features(&rows, 100, &d, true, bt, 7, 106, &m).unwrap();
    let g = |n: &str| x[fi(n)];
    assert_eq!((g("ct"), g("delay"), g("a_ncs"), g("cs_sol"), g("a_nd_buy_sol"), g("a_bd"), g("a_fp"), g("a_reg"), g("a_curve"), g("a_first"), g("creator"), g("hour_pkt")), (0.15, 3.0, 2.0, 5.0, 1.0, 1.0, 0.0, 0.0, 36.0, 1.0, 1.0, 3.0),
        "the create slot's facts; the delay is the file's; 1.7e9 s + 6 slots = 03:13 PKT");
    assert!(g("a_riv").is_nan() && g("a_fleet").is_nan(), "never filled");
    assert_eq!((g("age"), g("n_tr"), g("n_buy"), g("n_sell"), g("nbuyers"), g("nsellers"), g("buy_sol"), g("sell_sol"), g("max_buy")), (6.0, 3.0, 2.0, 1.0, 2.0, 1.0, 3.0, 0.9, 2.0));
    assert_eq!((g("tr5"), g("tr20"), g("tr100"), g("tr280"), g("tr560"), g("buyers100"), g("bsol100"), g("bsol20"), g("ssol20"), g("last_gap"), g("last_any_gap")), (2.0, 3.0, 3.0, 3.0, 3.0, 2.0, 3.0, 3.0, 0.9, 3.0, 2.0));
    assert_eq!((g("bd100"), g("fp100"), g("reg100"), g("bd_hold"), g("fp_hold"), g("holders"), g("hold_pct"), g("top1"), g("lone50"), g("pieces"), g("hb"), g("ref")), (1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.045, 0.045, 0.0, 2.0, 0.09, 34.8),
        "A sold out: not a holder; the dev's two sell events of one tx are one piece");
    let floor = dx1::K / (dx1::K / 34.8 + 90e6);
    let (pmax, pnow) = (38.0 / 853e6, 34.8 / 938e6);
    assert!((g("dev_share") - 90.0 / 135.0).abs() < 1e-12 && (g("dd560") - (pmax - pnow) / pmax).abs() < 1e-12 && (g("pred_drop") - (1.0 - floor / 34.8)).abs() < 1e-12 && (g("cap_room") + 0.4 * g("pred_drop")).abs() < 1e-12);
    // the history: frozen numbers; the decayed mean and the gap move with the window's time
    let t = bt + 6.0 * dx1::SLOT_S;
    let f = 0.5f64.powf((t - 1_700_000_000.0) / 184_896.0);
    assert_eq!([g("dh_n"), g("dh_m5"), g("dh_m10"), g("dh_m30"), g("dh_flat10"), g("dh_fol10"), g("dh_age10"), g("dh_age_sd10"), g("mk_y6"), g("mk_y24"), g("mk_fol6"), g("mk_fol24"), g("mk_n6")],
        [10.0, 0.001, 0.002, 0.003, 0.4, 2.5, 12.0, 3.0, -0.004, -0.005, 2.5, 2.1, 670.0]);
    assert!((g("dh_ew") - 0.02 * f / (5.0 * f + 3.0)).abs() < 1e-15 && (g("dh_gap_h") - (t - 1_699_996_400.0) / 3600.0).abs() < 1e-9);
    // the state as slot 104 starts: the dev's sells of slot 104 are not in it; before any row / without the dev's create-slot buy: none
    let x4 = dx1::features(&rows, 100, &d, true, bt, 7, 104, &m).unwrap();
    assert_eq!((x4[fi("pieces")], x4[fi("hb")], x4[fi("ref")], x4[fi("last_any_gap")], x4[fi("n_tr")]), (1.0, 0.15, 37.1, 1.0, 3.0));
    assert!(dx1::features(&rows, 100, &d, true, bt, 7, 100, &m).is_none() && dx1::features(&rows[1..], 100, &d, true, bt, 7, 106, &m).is_none());
    // a dev the file does not know: no history (dh_n 0, the rest missing), the arm's delay
    let xb = dx1::features(&rows, 100, &d, false, bt, 7, 106, &dx1::Model::from_bytes(&serde_json::to_vec(&tmodel(&b, &[])).unwrap()).unwrap()).unwrap();
    assert!(xb[fi("dh_n")] == 0.0 && xb[fi("dh_m5")].is_nan() && xb[fi("dh_gap_h")].is_nan() && xb[fi("delay")] == 7.0 && xb[fi("creator")] == 0.0 && xb[fi("a_bd")] == 0.0);
    // the verdict: n_tr 3 -> pass; a tape that is not whole / too long: not judged
    assert_eq!(dx1::verdict(&rows, true, 100, &d, true, bt, 7, 106, &m), Some((true, 0.01)));
    assert_eq!(dx1::verdict(&rows[..2], true, 100, &d, true, bt, 7, 101, &m), Some((false, -0.01)));
    assert_eq!(dx1::verdict(&rows, false, 100, &d, true, bt, 7, 106, &m), None);
    // the feed's units: lamports and raw tokens
    assert_eq!(dx1::Row::raw(7, 1, d, true, 2e9, 3e12, 31e9, 1e15), r(7, 1, d, true, 2.0, 3e6, 31.0, 1e9));
}

/// THE KEYS, pure: every value, a bad value, absent
#[test]
fn dip62q_dx1_keys_parse() {
    let c = dctl_parse(br#"{"devx_score": "live", "devx_score_model": "/x/m.json", "devx_keep_on_t2": "on"}"#).unwrap();
    assert_eq!((c.score, c.model.clone(), c.keep_t2, c.errs.len(), c.any), (Kv::Val(Mode::Live), Kv::Val("/x/m.json".to_string()), Kv::Val(true), 0, true));
    let c = dctl_parse(br#"{"devx_score": "log", "devx_keep_on_t2": "off"}"#).unwrap();
    assert_eq!((c.score, c.model.clone(), c.keep_t2, c.any), (Kv::Val(Mode::Log), Kv::Absent, Kv::Val(false), true));
    let c = dctl_parse(br#"{"devx_score": "on", "devx_score_model": 7, "devx_keep_on_t2": true}"#).unwrap();
    assert_eq!((c.score, c.model.clone(), c.keep_t2, c.errs.iter().map(|e| e.0).collect::<Vec<_>>(), c.any), (Kv::Bad, Kv::Bad, Kv::Bad, vec!["devx_score", "devx_keep_on_t2", "devx_score_model"], true));
    let c = dctl_parse(br#"{"devx": "live", "devx_score": null}"#).unwrap();
    assert_eq!((c.score, c.model.clone(), c.keep_t2, c.errs.len(), c.any), (Kv::Absent, Kv::Absent, Kv::Absent, 0, false), "absent / null = the default (off)");
    assert!(dctl_parse(b"[1]").is_err() && dctl_parse(b"{").is_err());
}

/// THE SCORER ON THE PROBE
#[test]
fn dip62q_dx1_score_engine() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (d, o1) = (w(0x41), w(0xF1));
    let df = dfile("q-score", &[(d, 3)]);
    let mf = mfile("score", &tmodel(&d, &[]));
    /// token `k`: `first` buys 1 SOL in the CREATE tx, the dev 5 SOL in the same slot behind it (not the creator)
    fn token2(c: &mut Ctx, k: u8, b: u64, first: Pk, dev: Pk) -> (Tk, u64) {
        let mut tk = Tk::new(k);
        c.launches.push(tk.launch.clone());
        let e = tk.buy(first, S); c.tx(b, 1, vec![e], vec![tk.create()]);
        let e = tk.buy(dev, 5 * S); let tok = e.tok; c.tx(b, 2, vec![e], vec![]);
        (tk, tok)
    }
    // NO KEY = dip62p: the scorer is off, no key in the filter state, no "score" in the result, nothing in the status / run_end
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), None, Some(&df), &[])).unwrap().unwrap());
    let fs0 = c.p.fs_map();
    dq(&mut c, r#"{"devx": "log"}"#);
    assert_eq!((mst(&mut c).q.used, mst(&mut c).q.score, mst(&mut c).core.sc_mode, mst(&mut c).core.sc.is_some(), mst(&mut c).q.keep_t2), (false, Mode::Off, 0, false, false));
    assert!(ps62q::DKEYS.iter().all(|k| !c.p.fs_map().contains_key(*k)) && c.p.fs_map().len() == fs0.len() && !c.p.status().contains("DIP62Q") && c.p.q62_finish().is_none());
    let (mut tk, tok) = devx_token(&mut c, 1, 2000, d, 5 * S);
    c.clock(2004);
    let e = tk.sell_tok(d, tok); c.tx(2004, 5, vec![e], vec![]);
    c.clock(2012);
    let r0 = c.ev("presend_live_devx_result");
    assert!(r0[0].get("score").is_none() && r0[0]["tries"].as_u64() == Some(16), "{}", r0[0]);
    assert!(!c.recs.iter().any(|r| r.get("dip62q").is_some()));
    // "devx_score" without a model: REFUSED, the scorer stays off (the key was used: the filter state shows it from now on)
    dq(&mut c, r#"{"devx": "log", "devx_score": "log"}"#);
    assert_eq!((mst(&mut c).q.score, mst(&mut c).core.sc_mode, mst(&mut c).q.used), (Mode::Off, 0, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "devx_score" && r["ok"] == false && r["dip62q"] == true && r["err"].as_str().unwrap().contains("needs a loaded model")));
    assert_eq!((c.p.fs_map().get("devx_score"), c.p.fs_map().get("devx_keep_on_t2")), (Some(&serde_json::json!("off")), Some(&serde_json::json!("off"))));
    // a bad model file / a bad value: refused, nothing changes
    let badf = mfile("bad", &serde_json::json!({"dx1_model": 1}));
    dq(&mut c, &format!(r#"{{"devx": "log", "devx_score": "log", "devx_score_model": "{badf}", "devx_keep_on_t2": "yes"}}"#));
    assert_eq!((mst(&mut c).q.score, mst(&mut c).core.sc.is_some(), mst(&mut c).q.load_errs, mst(&mut c).q.keep_t2), (Mode::Off, false, 1, false));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "devx_score_model" && r["ok"] == false) && c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "devx_keep_on_t2" && r["ok"] == false));
    // LOG with the model: a window armed BEFORE the scorer ran is not judged ("na"); the next one is, and is sent exactly as before
    let (mut t2, tok2) = devx_token(&mut c, 2, 2100, d, 5 * S);
    dq(&mut c, &format!(r#"{{"devx": "log", "devx_score": "log", "devx_score_model": "{mf}"}}"#));
    assert_eq!((mst(&mut c).q.score, mst(&mut c).core.sc_mode, mst(&mut c).q.loads), (Mode::Log, 1, 1));
    let lm = c.ev("presend_live_devx_score_model");
    assert_eq!((lm.len(), lm[0]["ok"].as_bool(), lm[0]["meta"]["trees"].as_u64(), lm[0]["meta"]["theta"].as_f64()), (1, Some(true), Some(1), Some(0.001)));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["dip62q"]["devx_score"] == "log" && r["was"]["dip62q"]["devx_score"] == "off"));
    let (mut t3, tok3) = token2(&mut c, 3, 2101, o1, d);
    c.clock(2104);
    let e = t2.sell_tok(d, tok2); c.tx(2104, 5, vec![e], vec![]);
    // token 3: one other trade so far (the create-slot buy BEFORE the dev's): slot 2104 fails; a second one at 2104: 2105 passes
    let e = t3.buy(w(0xF2), S / 4); c.tx(2104, 9, vec![e], vec![]);
    c.clock(2106);
    let e = t3.sell_tok(d, tok3); c.tx(2106, 5, vec![e], vec![]);
    c.clock(2114);
    let r = c.ev("presend_live_devx_result");
    let (r2, r3) = (r.iter().find(|x| x["mint"] == b58(&t2.mint)).unwrap(), r.iter().find(|x| x["mint"] == b58(&t3.mint)).unwrap());
    assert_eq!((r2["score"]["mode"].as_str(), r2["score"]["na"].as_u64(), r2["score"]["pass"].as_u64(), r2["score"]["fail"].as_u64(), r2["score"]["exit"].clone(), r2["tries"].as_u64()), (Some("log"), Some(2), Some(0), Some(0), serde_json::json!(["na", null]), Some(16)), "{}", r2["score"]);
    let s3 = &r3["score"];
    assert_eq!((s3["mode"].as_str(), s3["slots"].as_u64(), s3["pass"].as_u64(), s3["fail"].as_u64(), s3["na"].as_u64(), s3["withheld"].as_u64(), s3["saved_slots"].as_u64(), s3["tries_saved"].as_u64(), s3["first_pass"].as_u64()),
        (Some("log"), Some(3), Some(2), Some(1), Some(0), Some(0), Some(1), Some(8), Some(2105)), "{s3}");
    assert_eq!((s3["exit"].clone(), s3["prev"].clone(), s3["pred_min"].as_f64(), s3["pred_max"].as_f64(), s3["theta"].as_f64(), s3["model"].as_str().map(|x| x.len())), (serde_json::json!(["pass", 0.01]), serde_json::json!(["pass", 0.01]), Some(-0.01), Some(0.01), Some(0.001), Some(8)));
    assert_eq!((r3["tries"].as_u64(), r3["armed_slots"].as_u64(), r3["withheld"].get("devx_score").is_none()), (Some(24), Some(3), true), "log: every slot sent as dip62p");
    let st = c.p.status();
    assert!(st.contains("DIP62Q DX1 SCORER LOG") && st.contains("windows 2, slots passed 2 / failed 1 / not judged 2 (withheld 0), would-skip slots 1 = 8 tries"), "{st}");
    // LIVE (devx live, the quiet gate off): a failing slot is withheld, the window stays armed; a passing one is sent
    dq(&mut c, &format!(r#"{{"devx": "live", "devx_quiet": "off", "devx_score": "live", "devx_score_model": "{mf}"}}"#));
    assert_eq!((mst(&mut c).mode[1], mst(&mut c).q.score, mst(&mut c).core.sc_mode), (Mode::Live, Mode::Live, 2), "the run's first read was long ago: not held");
    let (mut t4, tok4) = devx_token(&mut c, 4, 2200, d, 5 * S);
    c.clock(2203);
    let id = c.ev("presend_live_devx_go").iter().find(|g| g["mint"] == b58(&t4.mint)).and_then(|g| g["w"].as_u64()).expect("armed live");
    let wh = |c: &Ctx| c.swin(id).expect("the window stays armed").pd7.unwrap().m.unwrap().wh;
    assert_eq!(wh(&c), Some("devx_score"), "nobody else traded");
    let sw = c.swin(id).unwrap(); let x = sw.pd7.clone().unwrap();
    assert_eq!(ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr), Err("devx_score"), "the sender builds no try");
    for (i, u) in [0xF4u8, 0xF5].iter().enumerate() { let e = t4.buy(w(*u), S / 4); c.tx(2203, 5 + i as u64, vec![e], vec![]); }
    c.clock(2204);
    assert_eq!(wh(&c), None, "two trades of others: the slot passes");
    // BOTH GATES LIVE: at 2209 the quiet gate fails (no trade of others in 5 slots) while the scorer passes: withheld by the quiet gate
    dq(&mut c, &format!(r#"{{"devx": "live", "devx_quiet": "live", "devx_score": "live", "devx_score_model": "{mf}"}}"#));
    c.clock(2209);
    assert_eq!(wh(&c), Some("devx_quiet"), "a try goes only if every live gate passes");
    dq(&mut c, &format!(r#"{{"devx": "live", "devx_quiet": "off", "devx_score": "live", "devx_score_model": "{mf}"}}"#));
    c.clock(2210);
    assert_eq!(wh(&c), None);
    // the model file changes on disk to one the engine refuses: the old model stays; then to a stricter one (n_tr >= 100): read again
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&mf, b"{").unwrap();
    let t0 = std::fs::metadata(&mf).unwrap().modified().unwrap();
    c.p.m62q_model_check(); c.pump();
    assert!(mst(&mut c).core.sc.is_some() && c.ev("presend_live_devx_score_model").iter().any(|r| r["ok"] == false && r["kept"] == true));
    let mut strict = tmodel(&d, &[]); strict["trees"][0]["t"][0] = 99.5.into(); strict["selftest"][0]["p"] = (-0.01).into();
    let mut n = 0; loop { std::fs::write(&mf, serde_json::to_vec(&strict).unwrap()).unwrap(); if std::fs::metadata(&mf).unwrap().modified().unwrap() != t0 || n > 200 { break; } n += 1; std::thread::sleep(Duration::from_millis(5)); }
    c.p.m62q_model_check(); c.pump();
    assert_eq!(mst(&mut c).q.loads, 2);
    c.clock(2211);
    assert_eq!(wh(&c), Some("devx_score"));
    let e = t4.sell_tok(d, tok4); c.tx(2211, 5, vec![e], vec![]);
    c.clock(2219);
    let r4 = c.ev("presend_live_devx_result").into_iter().find(|x| x["mint"] == b58(&t4.mint)).unwrap();
    assert_eq!((r4["score"]["mode"].as_str(), r4["score"]["withheld"].as_u64(), r4["withheld"]["devx_score"].as_u64(), r4["withheld"]["devx_quiet"].as_u64(), r4["score"]["exit"][0].as_str(), r4["dump"]["why"].as_str()),
        (Some("live"), Some(2), Some(2), Some(1), Some("fail"), Some("devx_score")), "{}", r4["score"]);
    let fin = c.p.q62_finish().unwrap();
    assert_eq!((fin["devx"]["keys"]["devx_score"].as_str(), fin["devx"]["slots_withheld"].as_u64(), fin["devx"]["model_loads"].as_u64(), fin["devx"]["model_load_errs"].as_u64()), (Some("live"), Some(2), Some(2), Some(2)), "{fin}");
    // the key gone again: the scorer is off, the model is dropped; the filter state keeps showing the keys (they were used)
    dq(&mut c, r#"{"devx": "log"}"#);
    assert_eq!((mst(&mut c).q.score, mst(&mut c).core.sc_mode, mst(&mut c).core.sc.is_some(), c.p.fs_map().get("devx_score")), (Mode::Off, 0, false, Some(&serde_json::json!("off"))));
    // A "live" IN THE FILE AT THE RUN'S FIRST READ is held at log
    let mf2 = mfile("held", &tmodel(&d, &[]));
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), None, Some(&df), &[])).unwrap().unwrap());
    dq(&mut c, &format!(r#"{{"devx_score": "live", "devx_score_model": "{mf2}"}}"#));
    assert_eq!((mst(&mut c).q.score, mst(&mut c).q.score_held, mst(&mut c).core.sc_mode), (Mode::Log, true, 1));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "devx_score" && r["err"] == "held" && r["dip62q"] == true));
    dq(&mut c, &format!(r#"{{"devx_score": "log", "devx_score_model": "{mf2}"}}"#));
    dq(&mut c, &format!(r#"{{"devx_score": "live", "devx_score_model": "{mf2}"}}"#));
    assert_eq!((mst(&mut c).q.score, mst(&mut c).q.score_held, mst(&mut c).core.sc_mode), (Mode::Live, false, 2));
    for f in [&df, &mf, &mf2, &badf] { let _ = std::fs::remove_file(f); }
}

/// "devx_keep_on_t2": off (the default) = a T2 trigger on the token ends the live DEVX window "superseded" and arms (dip62p); on = the
/// T2 trigger does not arm (presend_live_skip "devx_keep_on_t2") and the DEVX window goes on: never two windows on one token
#[test]
fn dip62q_keep_on_t2() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = w(0x41);
    let df = dfile("q-keep", &[(d, 3)]);
    for keep in [false, true] {
        let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), None, Some(&df), &[])).unwrap().unwrap());
        let k = if keep { r#", "devx_keep_on_t2": "on""# } else { "" };
        dq(&mut c, r#"{"devx": "log"}"#);
        dq(&mut c, &format!(r#"{{"devx": "live", "devx_quiet": "off"{k}}}"#));
        assert_eq!((mst(&mut c).q.keep_t2, mst(&mut c).q.used, c.p.fs_map().contains_key("devx_keep_on_t2")), (keep, keep, keep));
        let (mut tk, _) = devx_token(&mut c, 2, 2100, d, 5 * S);
        c.clock(2103);
        let id = c.ev("presend_live_devx_go")[0]["w"].as_u64().expect("armed live");
        // a few small buyers, then a whale buys 6 SOL (12.8% of supply) at 2120: a T2 trigger on the token
        for i in 0..4u8 { let e = tk.buy(w(0xE0 + i), S / 4); c.tx(2118, 2 + i as u64, vec![e], vec![]); }
        let e = tk.buy(w(0xA7), 6 * S); c.tx(2120, 9, vec![e], vec![]);
        let (t2, skips, dz) = (c.ev("presend_live_arm"), c.ev("presend_live_skip"), c.ev("presend_live_disarm"));
        if keep {
            assert_eq!((t2.len(), skips.len(), skips.first().and_then(|s| s["why"].as_str()), skips.first().and_then(|s| s["trig"]["wallet"].as_str()), dz.len(), c.p.armed.get(&tk.mint).copied(), c.swin(id).is_some(), mst(&mut c).q.t2_kept, mst(&mut c).q_sup),
                (0, 1, Some("devx_keep_on_t2"), Some(b58(&w(0xA7)).as_str()), 0, Some(id), true, 1, 0), "the T2 window is the one that does not arm; the choice is recorded");
            assert_eq!(c.p.sh.wins.lock().unwrap().iter().filter(|s| s.mint == tk.mint).count(), 1, "one window on the token");
            assert!(c.p.status().contains("keep_on_t2 on (T2 triggers not armed 1)"));
        } else {
            assert_eq!((t2.len(), skips.len(), dz.len(), dz.first().and_then(|d| d["w"].as_u64()), dz.first().and_then(|d| d["why"].as_str()), c.swin(id).is_none(), mst(&mut c).q.t2_kept, mst(&mut c).q_sup), (1, 0, 1, Some(id), Some("superseded"), true, 0, 1),
                "off: as dip62p (skips {:?}; detector triggers {} below {} excluded {} no_hist {} trades {}; last records {:?})", skips.iter().map(|s| s["why"].clone()).collect::<Vec<_>>(),
                c.p.det.st.triggers, c.p.det.st.below, c.p.det.st.excluded, c.p.det.st.no_hist, c.p.det.st.trades, c.recs.iter().rev().take(10).map(|r| r["ev"].as_str().unwrap_or("?").to_string()).collect::<Vec<_>>());
            assert!(c.p.armed[&tk.mint] != id);
        }
    }
    let _ = std::fs::remove_file(&df);
}

/// THE ENGINE-SIDE AGREEMENT with the study (needs DX1_FIXTURE = dx1_fixture.py's file and DX1_MODEL = a model file whose history was
/// frozen BEFORE the fixture's last run; see ~/sniper-handoff/dip62q/BUILD.md): every study window's tape through dx1::features at
/// its exit slot, the verdict against the study's own
#[test]
#[ignore]
fn dip62q_dx1_agreement() {
    let (Ok(fx), Ok(mp)) = (std::env::var("DX1_FIXTURE"), std::env::var("DX1_MODEL")) else { panic!("set DX1_FIXTURE and DX1_MODEL") };
    let m = dx1::Model::from_bytes(&std::fs::read(&mp).unwrap()).unwrap();
    let pk = |s: &str| -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() };
    let hist: Vec<usize> = (fi("dh_n")..=fi("mk_n6")).collect();
    // per run: windows, engine verdict = study verdict (the file's own history / the study's history columns put in), not judged
    let mut per: std::collections::BTreeMap<String, [u64; 6]> = Default::default();
    let mut fdiff = vec![(0u64, 0.0f64); dx1::NF];
    for line in std::fs::read_to_string(&fx).unwrap().lines() {
        let j: serde_json::Value = serde_json::from_str(line).unwrap();
        let ws: Vec<Pk> = j["wallets"].as_array().unwrap().iter().map(|x| pk(x.as_str().unwrap())).collect();
        let dev = ws[j["dev"].as_u64().unwrap() as usize];
        let mut rows = Vec::new();
        for r in j["rows"].as_array().unwrap() { dx1::push(&mut rows, dx1::Row { s: r[0].as_u64().unwrap(), i: r[1].as_u64().unwrap() as u32, w: ws[r[2].as_u64().unwrap() as usize], buy: r[3] == 1, sol: r[4].as_f64().unwrap(), tok: r[5].as_f64().unwrap(), vs: r[6].as_f64().unwrap(), vt: r[7].as_f64().unwrap() }); }
        let (ls, ds, study) = (j["ls"].as_u64().unwrap(), j["ds"].as_u64().unwrap(), j["p"].as_f64().unwrap() > m.theta);
        let c = per.entry(j["run"].as_str().unwrap().to_string()).or_default();
        c[0] += 1;
        let Some(x) = dx1::features(&rows, ls, &dev, j["creator"] == true, j["bt"].as_f64().unwrap(), 0, ds, &m) else { c[5] += 1; continue };
        let sx: Vec<f64> = j["x"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
        for k in 0..dx1::NF {
            if hist.contains(&k) { continue; }
            let (a, b) = (x[k], sx[k]);
            let dd = if a.is_nan() && b.is_nan() { 0.0 } else if a.is_nan() != b.is_nan() { f64::INFINITY } else { (a - b).abs() / b.abs().max(1.0) };
            if dd > 1e-6 { fdiff[k].0 += 1; } if dd.is_finite() && dd > fdiff[k].1 { fdiff[k].1 = dd; }
        }
        if m.pass(m.gbt.predict(&x)) == study { c[1] += 1; }
        if m.pass(m.gbt.predict(&x)) { c[3] += 1; }
        if study { c[4] += 1; }
        let mut y = x; for k in &hist { y[*k] = sx[*k]; }
        if m.pass(m.gbt.predict(&y)) == study { c[2] += 1; }
    }
    eprintln!("DX1 AGREEMENT model {} (history as of slot {}, id {})", mp, m.meta["as_of_slot"], m.id);
    for (run, c) in &per { eprintln!("  {run}: windows {} | engine verdict = study verdict: {} ({:.2}%) with the file's history, {} ({:.2}%) with the study's history columns | kept by the engine {} / by the study {} | not judged {}", c[0], c[1], 100.0 * c[1] as f64 / c[0] as f64, c[2], 100.0 * c[2] as f64 / c[0] as f64, c[3], c[4], c[5]); }
    let n: u64 = per.values().map(|c| c[0] - c[5]).sum();
    eprintln!("  inputs computed by the engine (not the frozen history) that differ from the study's by more than 1e-6 (relative), of {n} windows:");
    for (k, (cnt, mx)) in fdiff.iter().enumerate() { if *cnt > 0 { eprintln!("    {:<14} {} windows ({:.2}%), largest {:.4}", dx1::FEAT[k], cnt, 100.0 * *cnt as f64 / n as f64, mx); } }
}
