// ===================================================================================================================
// dip60 tests: the BT holder skip per kind (--presend-live-bt1-max-holder-pct / -max-bundle-pct / -min-age-slots and bt2-, hot keys
// "bt1_max_holder_pct" ...; src/bt.rs `Hold` / `HCfg`). A child of dip57_tests (its helpers: Ctx, Tk, the flags).
//   the holder math (net balance clamped, our own wallet out, the create-slot bundle, the creator); the skip rule per kind; the
//   flags and the hot keys; the rule's skip on the paper (marked, not filtered; hskip counters); the live skip on the probe and the
//   records' holder fields; the study's D6HECqGX verdict from the tape (bund 47.3 %, top1 14.96 %); flags unset = dip59
// ===================================================================================================================
use super::*;

const H20: b1::HCfg = b1::HCfg { holder: 20.0, bundle: 30.0, min_age: 0, ..b1::HCfg::OFF };
fn near(a: f64, b: f64) -> bool { (a - b).abs() < 1e-9 }
fn btr(mint: Pk, slot: u64, idx: u32, user: Pk, buy: bool, tok: u64, own: bool) -> b1::Tr {
    // the curve does not matter for the holders; a standard one so the token is followed
    let v = 40 * S;
    b1::Tr { slot, idx, k: 0, mint, user, buy, sol: S / 10, tok, vsol: v, vtok: (b1::K_STD / v as f64) as u64, bt: 1_795_000_000, fr: b1::FEE, t_ns: 0, own }
}

// ---------------------------------------------------------------------------------------------------------------- the math

/// THE HOLDER MATH: net balance = buys - sells (a wallet that sold more than it bought from the curve = 0, not negative); our own
/// wallet left out; bund = the balances of wallets whose FIRST BUY was in the create slot (a sell first does not make one); dev =
/// the creator's; % of the 1e15 raw supply; top3 = the 3 largest; age = state slot - create slot
#[test]
fn dip60_holder_math() {
    let mint = [0x61u8; 32];
    let (cr, a, b, c, d, e, me) = ([0xC1u8; 32], [0xA1u8; 32], [0xA2u8; 32], [0xA3u8; 32], [0xA4u8; 32], [0xA5u8; 32], [0xEEu8; 32]);
    let p = |pct: f64| (pct * 1e13) as u64;
    let mut core = b1::Core::new(b1::P::V1, b1::Bt1::V1, None);
    core.create_by(mint, 1000, Some(cr));
    // the create slot: the creator 8 %, A 12 % (sells 4 % later), E sells 1 % first (tokens it got by a transfer) then buys 2 % in 1003
    core.trade(&btr(mint, 1000, 1, cr, true, p(8.0), false));
    core.trade(&btr(mint, 1000, 2, a, true, p(12.0), false));
    core.trade(&btr(mint, 1000, 3, e, false, p(1.0), false));
    // later: B 15 %, C 3 % then sells 5 % (net -2 % -> 0), D 6 %, ours 30 % (left out)
    core.trade(&btr(mint, 1001, 1, b, true, p(15.0), false));
    core.trade(&btr(mint, 1001, 2, c, true, p(3.0), false));
    core.trade(&btr(mint, 1002, 1, c, false, p(5.0), false));
    core.trade(&btr(mint, 1002, 2, a, false, p(4.0), false));
    core.trade(&btr(mint, 1002, 3, d, true, p(6.0), false));
    core.trade(&btr(mint, 1003, 1, e, true, p(2.0), false));
    core.trade(&btr(mint, 1003, 2, me, true, p(30.0), true));
    let h = core.hold(&mint).unwrap();
    // B 15, A 8, CR 8, D 6, E 2 - 1 = 1, C 0, ours out
    assert!(near(h.top1, 15.0) && near(h.top3, 31.0), "{h:?}");
    assert!(near(h.bund, 16.0), "the create slot's first buyers: CR 8 + A 8 (E's first buy was later): {h:?}");
    assert_eq!((h.dev.map(|x| (x * 1e6).round() / 1e6), h.age), (Some(8.0), 3));
    // the creator unknown: dev None; the creator sold out: 0
    let mut c2 = b1::Core::new(b1::P::V1, b1::Bt1::V1, None);
    c2.create(mint, 1000);
    c2.trade(&btr(mint, 1000, 1, cr, true, p(8.0), false));
    assert_eq!(c2.hold(&mint).unwrap().dev, None);
    core.trade(&btr(mint, 1004, 1, cr, false, p(8.0), false));
    let h = core.hold(&mint).unwrap();
    assert!(near(h.dev.unwrap(), 0.0) && near(h.bund, 8.0) && near(h.top3, 29.0), "{h:?}");
    // our own wallet stays out even after it sold (and a second own wallet)
    core.trade(&btr(mint, 1005, 1, [0xEF; 32], true, p(40.0), true));
    assert!(near(core.hold(&mint).unwrap().top1, 15.0));
    // the record form (4 decimals)
    let j = b1::Hold { top1: 14.961066744, top3: 39.00413915, bund: 47.3068992, dev: None, age: 27, ..Default::default() }.json();
    assert_eq!((j["top1"].as_f64(), j["bund"].as_f64(), j["dev"].is_null(), j["age"].as_u64()), (Some(14.9611), Some(47.3069), true, Some(27)));
}

/// THE SKIP RULE per kind: holder (top1 >= X), bundle (bund >= Y), age (age < M); 0 = that part off; the order holder, bundle, age;
/// a window is skipped for "either" / live only when every kind that armed it is (BT2's key first); would_skip = the study's values
#[test]
fn dip60_skip_rule() {
    let h = |top1: f64, bund: f64, age: u64| b1::Hold { top1, top3: top1, bund, dev: None, age, ..Default::default() };
    assert_eq!(b1::HCfg::OFF.skip(&h(99.0, 99.0, 0)), None, "off = dip59");
    assert!(!b1::HCfg::OFF.on() && H20.on());
    assert_eq!(H20.skip(&h(20.0, 0.0, 5)), Some("bt_holder"), ">= fires");
    assert_eq!(H20.skip(&h(19.999, 29.999, 5)), None);
    assert_eq!(H20.skip(&h(14.96, 47.3, 27)), Some("bt_bundle"), "D6HECqGX");
    assert_eq!(H20.skip(&h(25.0, 50.0, 27)), Some("bt_holder"), "holder first");
    let age = b1::HCfg { holder: 0.0, bundle: 0.0, min_age: 300, ..b1::HCfg::OFF };
    assert_eq!((age.skip(&h(90.0, 90.0, 299)), age.skip(&h(90.0, 90.0, 300))), (Some("bt_age"), None));
    let hb = b1::HCfg { holder: 0.0, bundle: 30.0, min_age: 0, ..b1::HCfg::OFF };
    assert_eq!((hb.skip(&h(90.0, 29.0, 0)), hb.skip(&h(1.0, 30.0, 0))), (None, Some("bt_bundle")));
    // per kind
    let hc = [H20, b1::HCfg::OFF];
    let x = h(25.0, 0.0, 10);
    assert_eq!(b1::skips_of(&hc, &[true, true], &x), [Some("bt_holder"), None]);
    assert_eq!(b1::skips_of(&hc, &[false, true], &x), [None, None], "a kind that did not arm is never skipped");
    assert_eq!(b1::skip_all(&[true, true], &[Some("bt_holder"), None]), None, "BT2 still arms it");
    assert_eq!(b1::skip_all(&[true, false], &[Some("bt_holder"), None]), Some("bt_holder"));
    assert_eq!(b1::skip_all(&[true, true], &[Some("bt_holder"), Some("bt_bundle")]), Some("bt_bundle"), "BT2's key first");
    assert_eq!(b1::skip_all(&[false, false], &[None, None]), None);
    assert_eq!((b1::would_skip(&[true, false], &x), b1::would_skip(&[false, true], &x), b1::would_skip(&[true, true], &x)), (Some("bt_holder"), None, None));
    assert_eq!(b1::HCfg::REC, [b1::HCfg { min_fpnb: 2, cr_n: 1, cr_sol: 0.02, ..H20 }, b1::HCfg { cr_n: 1, cr_sol: 0.02, ..b1::HCfg::OFF }]);
}

// ---------------------------------------------------------------------------------------------------------------- flags / keys

#[test]
fn dip60_flags_and_keys() {
    let bt = |extra: &[&str]| cfg(&log_flags("d60flags", extra)).map(|c| c.unwrap().bt);
    let c = bt(&[]).unwrap();
    assert_eq!((c.h, c.h_set(), c.json().get("hold").is_none()), ([b1::HCfg::OFF; 2], false, true), "default = dip59");
    let c = bt(&["--presend-live-bt1-max-holder-pct", "20", "--presend-live-bt1-max-bundle-pct", "30", "--presend-live-bt2-min-age-slots", "150", "--presend-live-bt2-max-bundle-pct", "12.5"]).unwrap();
    assert_eq!((c.h, c.h_set()), ([H20, b1::HCfg { holder: 0.0, bundle: 12.5, min_age: 150, ..b1::HCfg::OFF }], true));
    assert_eq!((c.json()["hold"]["bt1"]["max_holder_pct"].as_f64(), c.json()["hold"]["bt2"]["min_age_slots"].as_u64()), (Some(20.0), Some(150)));
    // explicit zeros = not given
    let c = bt(&["--presend-live-bt1-max-holder-pct", "0", "--presend-live-bt1-max-bundle-pct", "0", "--presend-live-bt1-min-age-slots", "0", "--presend-live-bt2-max-holder-pct", "0", "--presend-live-bt2-max-bundle-pct", "0", "--presend-live-bt2-min-age-slots", "0"]).unwrap();
    assert_eq!((c.h, c.h_set()), ([b1::HCfg::OFF; 2], false));
    for (f, v) in [("--presend-live-bt1-max-holder-pct", "101"), ("--presend-live-bt1-max-holder-pct", "-1"), ("--presend-live-bt2-max-bundle-pct", "x"), ("--presend-live-bt2-max-bundle-pct", "nan"),
        ("--presend-live-bt1-min-age-slots", "7201"), ("--presend-live-bt1-min-age-slots", "1.5"), ("--presend-live-bt2-min-age-slots", "-3")] {
        assert!(bt(&[f, v]).is_err(), "{f} {v} must be refused");
    }
    assert!(cfg(&log_flags("d60flags2", &["--presend-live-bt1-max-holder-pct"])).is_err(), "needs a value");
    assert!(cfg(&["--presend-live-bt1-max-holder-pct", "20"]).unwrap_err().to_string().contains("needs --presend-live-bt1 on or --presend-live-bt2 on"));
    let no_live: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live-bt1-max-bundle-pct", "30"].iter().map(|s| s.to_string()).collect();
    assert!(Cfg::from_argv(&no_live, &arbx::presend::Params::default(), true, S).unwrap_err().to_string().contains("needs --presend-live"));
    let f = toy("d60known");
    assert!(check_flags(&args(&["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", &f, "--presend-live-bt1-max-holder-pct", "20", "--presend-live-bt1-max-bundle-pct", "30"])).is_ok());
    for f in D60FLAGS { assert!(src_flags("\"").contains(f), "{f} unknown to check_flags"); }
    // the hot keys
    let p = |b: &[u8]| ctl_parse(b, S, 80);
    let c = p(br#"{"bt1_max_holder_pct": 20, "bt1_max_bundle_pct": 30.5, "bt2_min_age_slots": 300}"#).unwrap();
    assert_eq!((c.h, c.errs.len()), ([[Kv::Val(20.0), Kv::Val(30.5), Kv::Absent, Kv::Absent], [Kv::Absent, Kv::Absent, Kv::Val(300.0), Kv::Absent]], 0));
    let c = p(br#"{"bt1_max_holder_pct": 120, "bt2_max_bundle_pct": "30", "bt1_min_age_slots": 2.5, "bt2_max_holder_pct": null, "bt_k": 5}"#).unwrap();
    assert_eq!((c.h[0][0], c.h[1][1], c.h[0][2], c.h[1][0], c.kv[1], c.errs.len()), (Kv::Bad, Kv::Bad, Kv::Bad, Kv::Absent, Kv::Val(5), 3));
    assert!(c.errs.iter().any(|e| e.0 == "bt1_max_holder_pct" && e.1.contains("0..100")), "{:?}", c.errs);
    assert_eq!(p(br#"{"bt2": "live"}"#).unwrap().h, [[Kv::Absent; 4]; 2]);
    // the other readers of the same control file take the keys without an error
    let k = br#"{"bt1_max_holder_pct": 20, "bt1_max_bundle_pct": 30, "bt1_min_age_slots": 0, "bt2_max_holder_pct": 0, "bt2_max_bundle_pct": 0, "bt2_min_age_slots": 0, "bt1": "live"}"#;
    assert!(psctl47::ctl47_parse(k).is_ok() && ps53_mh1::ctl_parse(k) == Ok(None) && ps56_wf1::ctl_parse(k) == Ok(None) && ps55_mh1::ctl_parse(k, S, 20).unwrap().errs.is_empty()
        && ps52_predl7::ctl_parse(k) == Ok(None) && ps58_pd7grp::ctl_parse(k) == Ok(None));
    assert!(p(k).unwrap().errs.is_empty());
}

// ---------------------------------------------------------------------------------------------------------------- the rule (Core)

/// the tests' toy model (BT2 arms a busy close with 6 or 7 buys in 3 slots; both rules arm the 6-buy close)
fn core_h(hc: [b1::HCfg; 2]) -> b1::Core {
    let model = b1::Model::from_parts(&serde_json::json!(b1::NAMES[..14]), &toy_model()).unwrap();
    let mut c = b1::Core::new(b1::P::V1, b1::Bt1::V1, Some(model));
    c.set_hold(hc, false);
    c
}
/// the token: created at 1000 by 0xC7.. with a create-slot buy of `cb` tok by wallet 0x51 (and the creator 2 %), a busy close in 1003
/// (6 x 1 SOL = 3 % each; the first one sells back), a 2 SOL dump in 1004 and a buy back; clocks to the paper. -> (every record, the plans)
fn run_h(c: &mut b1::Core, cb: u64) -> (Vec<serde_json::Value>, Vec<b1::Plan>) {
    let mint = [9u8; 32];
    c.create_by(mint, 1000, Some([0xC7; 32]));
    let (mut v, mut idx) = (30 * S, 0u32);
    let mut tr = |c: &mut b1::Core, slot: u64, buy: bool, sol: u64, tok: u64, user: Pk| {
        v = if buy { v + sol } else { v - sol };
        idx += 1;
        c.trade(&b1::Tr { slot, idx, k: 0, mint, user, buy, sol, tok, vsol: v, vtok: (b1::K_STD / v as f64) as u64, bt: 1_795_000_000, fr: b1::FEE, t_ns: 0, own: false });
    };
    let (mut out, mut plans) = (Vec::new(), Vec::new());
    c.clock(1000, 0, 0.0);
    tr(c, 1000, true, S / 10, 20_000_000_000_000, [0xC7; 32]);
    if cb > 0 { tr(c, 1000, true, S / 10, cb, [0x51; 32]); }
    for n in 1001..=1003 { c.clock(n, 0, 0.0); }
    for u in 1..=6 { tr(c, 1003, true, S, 30_000_000_000_000, [u; 32]); }
    tr(c, 1003, false, S, 30_000_000_000_000, [1; 32]);
    c.clock(1004, 0, 0.0);
    for u in c.take_ups() { if let b1::Up::Plan(p) = u { plans.push(p); } }
    tr(c, 1004, false, 2 * S, 60_000_000_000_000, [0x20; 32]);
    tr(c, 1004, true, S / 2, 15_000_000_000_000, [0x21; 32]);
    for n in 1005..=1014 { c.clock(n, 0, 0.0); out.extend(c.take()); }
    c.finish();
    out.extend(c.take());
    (out, plans)
}
fn strip_h(mut v: serde_json::Value) -> serde_json::Value { for k in ["hold", "would_skip", "skip", "skip_k"] { if let Some(o) = v.as_object_mut() { o.remove(k); } } v }

/// THE RULE'S SKIP: the plan carries the holders and the skip per kind; the window / paper records carry "hold" and "would_skip"
/// always, "skip" / "skip_k" once a value is set; the PAPER IS NOT FILTERED (cells and counters = an unfiltered core's) and each
/// sequence counts the skipped windows and their +20 cells (hskip; absent from the bodies while nothing was skipped)
#[test]
fn dip60_core_skip_marks_the_paper() {
    // a 35 % create-slot buyer: top1 35 %, bund 37 % (with the creator's 2 %)
    let big = 350_000_000_000_000u64;
    let (r0, p0) = run_h(&mut core_h([b1::HCfg::OFF; 2]), big);
    let mut c1 = core_h([H20, b1::HCfg::OFF]);
    let (r1, p1) = run_h(&mut c1, big);
    assert_eq!((p0.len(), p1.len()), (1, 1));
    let h = p1[0].h;
    assert!(near(h.top1, 35.0) && near(h.top3, 35.0 + 3.0 + 3.0) && near(h.bund, 37.0) && near(h.dev.unwrap(), 2.0) && h.age == 3, "{h:?}");
    assert_eq!((p0[0].skip, p1[0].skip, p1[0].arm), ([None, None], [Some("bt_holder"), None], [true, true]));
    // the records: the same but for the dip60 fields
    assert_eq!(r0.len(), r1.len());
    for (a, b) in r0.iter().zip(&r1) { assert_eq!(strip_h(a.clone()), strip_h(b.clone())); }
    let w0 = r0.iter().find(|r| r["ev"] == "presend_live_bt_win").unwrap();
    let w1 = r1.iter().find(|r| r["ev"] == "presend_live_bt_win").unwrap();
    assert_eq!((w0["hold"]["top1"].as_f64(), w0["hold"]["bund"].as_f64(), w0["hold"]["dev"].as_f64(), w0["hold"]["age"].as_u64(), w0["would_skip"].as_str()), (Some(35.0), Some(37.0), Some(2.0), Some(3), None),
        "both kinds armed: BT2 (off at the study's values) keeps it");
    assert!(w0.get("skip").is_none() && w0.get("skip_k").is_none(), "off: no skip fields");
    assert_eq!((w1["skip"].as_str(), w1["skip_k"]["bt1"].as_str(), w1["skip_k"]["bt2"].as_str()), (None, Some("bt_holder"), None));
    let pp = r1.iter().find(|r| r["ev"] == "presend_live_bt_paper").expect("the dump's paper");
    assert_eq!((pp["skip_k"]["bt1"].as_str(), pp["hold"]["top1"].as_f64()), (Some("bt_holder"), Some(35.0)));
    // the counters: BT1's sequence counts the skip; the cells unchanged
    let s1 = &c1.cnt.seq;
    assert_eq!((s1[0].hskip.windows, s1[0].hskip.dumps, s1[1].hskip.windows, s1[2].hskip.windows), ([1, 0, 0, 0, 0], 1, [0; 5], [0; 5]));
    assert!(s1[0].hskip.fills <= 1 && s1[0].fills[b1::ROW20][0] == s1[0].hskip.fills, "the skipped window's +20 cell: {:?}", s1[0].hskip);
    let mut c0 = core_h([b1::HCfg::OFF; 2]);
    let _ = run_h(&mut c0, big);
    for q in 0..3 { let mut a = c1.cnt.seq[q].clone(); a.hskip = Default::default(); assert_eq!(a, c0.cnt.seq[q], "seq {q}: the paper is not filtered"); }
    assert!(c0.cnt.seq.iter().all(|s| s.hskip.zero()));
    let j0 = cnt_json(&c0.cnt, &c0.p);
    let j1 = cnt_json(&c1.cnt, &c1.p);
    assert!(j0["bt1"].get("hskip").is_none() && j1["bt2"].get("hskip").is_none());
    assert_eq!((j1["bt1"]["hskip"]["windows"]["bt_holder"].as_u64(), j1["bt1"]["hskip"]["dumps"].as_u64()), (Some(1), Some(1)));
    // both kinds skipped -> "either" too; BT2's key first
    let mut c2 = core_h([H20, b1::HCfg { holder: 0.0, bundle: 30.0, min_age: 0, ..b1::HCfg::OFF }]);
    let (r2, p2) = run_h(&mut c2, big);
    assert_eq!(p2[0].skip, [Some("bt_holder"), Some("bt_bundle")]);
    let w2 = r2.iter().find(|r| r["ev"] == "presend_live_bt_win").unwrap();
    assert_eq!(w2["skip"].as_str(), Some("bt_bundle"));
    assert_eq!((c2.cnt.seq[2].hskip.windows, c2.cnt.seq[1].hskip.windows), ([0, 1, 0, 0, 0], [0, 1, 0, 0, 0]));
    // a quiet token (no big holder): nothing skipped, would_skip null
    let mut c3 = core_h([H20, H20]);
    let (_, p3) = run_h(&mut c3, 0);
    assert_eq!((p3[0].skip, b1::would_skip(&p3[0].arm, &p3[0].h)), ([None, None], None));
    assert!(near(p3[0].h.top1, 3.0) && near(p3[0].h.bund, 2.0));
    // the age rule
    let mut c4 = core_h([b1::HCfg { holder: 0.0, bundle: 0.0, min_age: 4, ..b1::HCfg::OFF }, b1::HCfg::OFF]);
    assert_eq!(run_h(&mut c4, 0).1[0].skip, [Some("bt_age"), None]);
    // set_hold: `show_h` stays once set; the open windows keep theirs
    let mut c5 = core_h([b1::HCfg::OFF; 2]);
    assert!(!c5.show_h);
    c5.set_hold([H20, b1::HCfg::OFF], false);
    c5.set_hold([b1::HCfg::OFF; 2], false);
    assert!(c5.show_h && c5.hc == [b1::HCfg::OFF; 2]);
}

/// THE STUDY'S D6HECqGX (sniper-btfilt REPORT, d6_check.py): the curve trades of the tape through the rule; at the r104 BT1 arm
/// (state slot 472561658) the create-slot buyers hold 47.3 %, the largest wallet 14.96 %: the bundle key skips it, holder alone not
#[test]
fn dip60_d6hecqgx_golden() {
    let p = format!("{}/testdata/bt/d6hecqgx.json", env!("CARGO_MANIFEST_DIR"));
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("testdata/bt/d6hecqgx.json")).unwrap();
    let (cs, st) = (j["create_slot"].as_u64().unwrap(), j["state_slot"].as_u64().unwrap());
    let mut mint = [0u8; 32];
    mint.copy_from_slice(&bs58::decode(j["mint"].as_str().unwrap()).into_vec().unwrap());
    let mut core = b1::Core::new(b1::P { on: [true, false], ..b1::P::V1 }, b1::Bt1::V1, None);
    core.set_hold(b1::HCfg::REC, false);
    core.create(mint, cs);
    let mut clock = cs;
    core.clock(cs, 0, 0.0);
    let mut plans = Vec::new();
    let mut at_state: Option<b1::Hold> = None;
    for e in j["trades"].as_array().unwrap() {
        let slot = e["slot"].as_u64().unwrap();
        if slot > st && at_state.is_none() { at_state = core.hold(&mint); }
        while clock < slot { clock += 1; core.clock(clock, 0, 0.0); for u in core.take_ups() { if let b1::Up::Plan(p) = u { plans.push(p); } } }
        let mut user = [0u8; 32];
        user.copy_from_slice(&bs58::decode(e["user"].as_str().unwrap()).into_vec().unwrap());
        let v = e["vsol"].as_u64().unwrap();
        core.trade(&b1::Tr { slot, idx: e["idx"].as_u64().unwrap() as u32, k: 0, mint, user, buy: e["buy"].as_bool().unwrap(), sol: e["sol"].as_u64().unwrap(), tok: e["tok"].as_u64().unwrap(), vsol: v,
            vtok: (b1::K_STD / v as f64).round() as u64, bt: e["bt"].as_u64().unwrap(), fr: b1::FEE, t_ns: 0, own: false });
    }
    let h = at_state.expect("trades after the state");
    let x = &j["expect"];
    eprintln!("dip60 D6HECqGX at state {st}: {h:?} (study {x})");
    assert!((h.top1 - x["top1"].as_f64().unwrap()).abs() < 1e-6 && (h.top3 - x["top3"].as_f64().unwrap()).abs() < 1e-6 && (h.bund - x["bund"].as_f64().unwrap()).abs() < 1e-6 && h.age == 27, "{h:?} vs {x}");
    assert!((h.bund - 47.3).abs() < 0.01 && (h.top1 - 14.96).abs() < 0.01);
    // the rule arms BT1 at that state (as r104 did) and the plan says: skip, bundle
    let p = plans.iter().find(|p| p.s == st).unwrap_or_else(|| panic!("BT1 armed state {st}: plans at {:?}", plans.iter().map(|p| p.s).collect::<Vec<_>>()));
    assert_eq!((p.arm, p.skip, b1::would_skip(&p.arm, &p.h)), ([true, false], [Some("bt_bundle"), None], Some("bt_bundle")));
    assert_eq!(p.h, h);
    assert_eq!(b1::HCfg { holder: 20.0, bundle: 0.0, min_age: 0, ..b1::HCfg::OFF }.skip(&h), None, "the holder key alone misses it");
}

// ---------------------------------------------------------------------------------------------------------------- the probe

/// a token with one big create-slot buyer (`cb` SOL by its own wallet) and the busy close (both rules arm)
fn big_token(c: &mut Ctx, k: u8, s0: u64, cb: u64) -> Tk {
    let mut tk = Tk::new(k);
    c.create(&tk, s0);
    if cb > 0 { let u = tk.wal(); let e = tk.buy(u, cb); c.tx(s0, 5, e); }
    c.busy(&mut tk, s0 + 1, 10, 6);
    c.clock(s0 + 2);
    tk
}

/// THE LIVE SKIP ON THE PROBE: hot keys -> record, line, the worker's values; BT2 skipped (bundle) while BT1 is not -> the window arms
/// as BT1; both skipped -> no window, live_skip = BT2's key, counted per kind; the arm / fill records carry the holders; a bad value
/// is refused, the old one stays; the key removed -> the start value; status, filter state, run_end
#[test]
fn dip60_probe_live_skip() {
    let mut c = Ctx::new(&live_flags("d60live", &[]));
    assert_eq!((c.d().h, c.d().show_h, c.core().hc, c.core().show_h), ([b1::HCfg::OFF; 2], false, [b1::HCfg::OFF; 2], false));
    c.key(br#"{"bt1": "live", "bt2": "live", "bt2_max_bundle_pct": 20}"#);
    let bt2b = b1::HCfg { holder: 0.0, bundle: 20.0, min_age: 0, ..b1::HCfg::OFF };
    assert_eq!((c.d().h, c.d().show_h, c.core().hc, c.core().show_h), ([b1::HCfg::OFF, bt2b], true, [b1::HCfg::OFF, bt2b], true));
    let m = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["dip60"]["bt2_max_bundle_pct"].is_number()).expect("the change record");
    assert_eq!((m["ok"].as_bool(), m["dip60"]["bt2_max_bundle_pct"].as_f64(), m["was"]["dip60"]["bt2_max_bundle_pct"].as_f64()), (Some(true), Some(20.0), Some(0.0)));
    assert!(c.lines.iter().any(|l| l.contains("dip60: bt2_max_bundle_pct 0 -> 20")), "{:?}", c.lines);
    // 10 SOL in the create slot by one wallet (~25 % of the supply): BT2 skipped, BT1 arms
    let tk = big_token(&mut c, 1, 1000, 10 * S);
    let id = c.wid(&tk.mint);
    let b = c.swin(id).unwrap().bt.unwrap();
    assert_eq!(b.kind, 0, "BT2 skipped by its bundle key: the window is BT1's");
    let a = c.ev("presend_live_bt_arm");
    assert_eq!((a[0]["kind"].as_str(), a[0]["skip_k"]["bt2"].as_str(), a[0]["skip_k"]["bt1"].as_str(), a[0]["would_skip"].as_str()), (Some("bt1"), Some("bt_bundle"), None, None));
    let top1 = a[0]["hold"]["top1"].as_f64().unwrap();
    assert!(top1 > 20.0 && a[0]["hold"]["bund"].as_f64().unwrap() >= top1 && a[0]["hold"]["age"].as_u64() == Some(1), "{}", a[0]);
    // both kinds skipped on the next token: no window, live_skip = BT2's key
    c.key(br#"{"bt1": "live", "bt2": "live", "bt2_max_bundle_pct": 20, "bt1_max_holder_pct": 20}"#);
    let tk2 = big_token(&mut c, 2, 1010, 10 * S);
    assert!(!c.p.armed.contains_key(&tk2.mint), "no window");
    // (the create-slot states 1000 / 1010 arm BT2 alone too: skipped by its bundle key as well)
    assert!(c.skip(1, "bt_bundle") >= 1 && c.skip(0, "bt_holder") == 0, "{} {}", c.skip(1, "bt_bundle"), c.skip(0, "bt_holder"));
    for s in 1013..=1020 { c.clock(s); c.tick(s); }
    let w = c.ev("presend_live_bt_win").into_iter().find(|r| r["slot"] == 1011).expect("the window record");
    assert_eq!((w["live_skip"].as_str(), w["skip"].as_str(), w["skip_k"]["bt1"].as_str(), w["w"].is_null()), (Some("bt_bundle"), Some("bt_bundle"), Some("bt_holder"), true));
    assert!(c.p.bt_status().contains(" | BT HOLD BT1 top1>=20 bund>=0 age<0: skipped holder 1 ") && c.p.bt_status().contains("BT2 top1>=0 bund>=20 age<0: skipped holder 0 bundle "), "{}", c.p.bt_status());
    assert_eq!((c.p.fs_map()["bt"]["bt1_hold"]["max_holder_pct"].as_f64(), c.p.fs_map()["bt"]["bt2_hold"]["max_bundle_pct"].as_f64()), (Some(20.0), Some(20.0)));
    // a bad value: refused, the old one stays
    c.key(br#"{"bt1": "live", "bt2": "live", "bt2_max_bundle_pct": 200, "bt1_max_holder_pct": 20}"#);
    assert_eq!(c.d().h[1].bundle, 20.0);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "bt2_max_bundle_pct"));
    // the keys removed: the start values (off); the records keep the skip fields
    c.key(br#"{"bt1": "live", "bt2": "live"}"#);
    assert_eq!((c.d().h, c.d().show_h, c.core().hc, c.core().show_h), ([b1::HCfg::OFF; 2], true, [b1::HCfg::OFF; 2], true));
    let fin = c.p.bt_finish().unwrap();
    assert_eq!((fin["hold"]["bt1"]["max_holder_pct"].as_f64(), fin["hold"]["start"]["bt2"]["max_bundle_pct"].as_f64(), fin["live"]["bt2"]["not_armed"]["bt_bundle"].as_u64()), (Some(0.0), Some(0.0), Some(c.skip(1, "bt_bundle"))));
    assert!(fin["totals"]["bt2"]["hskip"]["windows"]["bt_bundle"].as_u64() >= Some(2), "{}", fin["totals"]["bt2"]);
}

/// THE FILL RECORD carries the holders of the window's state (flags off: hold + would_skip, no skip fields)
#[test]
fn dip60_fill_record_holders() {
    let mut c = Ctx::new(&live_flags("d60fill", &[]));
    c.key(br#"{"bt2": "live"}"#);
    let (_tk, id, _) = c.open(3, 1000, 30);
    let f = c.ev("presend_live_fill").into_iter().find(|r| r["w"] == id).expect("the fill");
    let h = &f["bt"]["hold"];
    assert!(h["top1"].as_f64().is_some_and(|x| x > 0.0) && h["top3"].as_f64().is_some() && h["dev"].as_f64().is_some() && h["age"].as_u64() == Some(1) && h["bund"].as_f64() == Some(0.0) && f["bt"].get("would_skip").is_some(), "{}", f["bt"]);
    let a = c.ev("presend_live_bt_arm");
    assert!(a[0].get("skip_k").is_none() && a[0]["hold"].is_object());
}

// ---------------------------------------------------------------------------------------------------------------- unset = dip59

fn wall_free60(l: &str) -> String {
    let (tag, body) = l.split_at(2.min(l.len()));
    if tag != "R " && tag != "F " { return l.to_string(); }
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return l.to_string() };
    fn deep(v: &mut serde_json::Value) { match v { serde_json::Value::Object(o) => { o.remove("ref_wait_ms"); o.remove("model_age_h"); for x in o.values_mut() { deep(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(deep), _ => {} } }
    deep(&mut v);
    format!("{tag}{v}")
}
fn no_t60(v: &mut serde_json::Value) {
    match v { serde_json::Value::Object(o) => { o.retain(|k, _| !(k == "t" || k == "t_arm" || k == "preload" || k == "model_age_h" || k.ends_with("_ms") || k.ends_with("_s") || k == "ms")); for x in o.values_mut() { no_t60(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(no_t60), _ => {} }
}

/// FLAGS UNSET = DIP59 (but for the additive "hold" / "would_skip" of the BT window / paper / arm / fill records): (1) the recorded
/// tapes with BT on in LOG give the same lines with the six flags at 0 as without them, and no line names a skip; (2) the probe's
/// log + live scenario gives the same records and lines with the flags at 0 and the hot keys written 0 as with neither
#[test]
fn dip60_unset_is_dip59() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let f = toy("d60gold");
    let on = ["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", f.as_str()];
    let zeros = ["--presend-live-bt1-max-holder-pct", "0", "--presend-live-bt1-max-bundle-pct", "0", "--presend-live-bt1-min-age-slots", "0", "--presend-live-bt2-max-holder-pct", "0", "--presend-live-bt2-max-bundle-pct", "0", "--presend-live-bt2-min-age-slots", "0",
        "--presend-live-bt1-min-fpnb-bots", "0", "--presend-live-bt2-min-fpnb-bots", "0", "--presend-live-bt-fpnb-slots", "100", "--presend-live-bt1-cr-loss", "0", "--presend-live-bt2-cr-loss", "0"];
    let mut on0 = on.to_vec();
    on0.extend_from_slice(&zeros);
    let (mut n, mut nh) = (0, 0);
    for (tag, fe) in [(1u8, 7u64), (3, 0)] {
        let Some(a) = dip26_tests::golden_pass(tag, &on, arbx::presend::Params::default(), fe) else { panic!("testdata/presend_parity.json is missing") };
        let b = dip26_tests::golden_pass(tag, &on0, arbx::presend::Params::default(), fe).unwrap();
        assert_eq!(a.len(), b.len(), "pass {tag}");
        for (x, y) in a.iter().zip(&b) { assert_eq!(wall_free60(x), wall_free60(y), "pass {tag}"); }
        assert!(!a.iter().any(|l| l.contains("\"skip\"") || l.contains("skip_k") || l.contains("hskip") || l.contains("dip60") || l.contains("BT HOLD") || l.contains("bt1_hold")), "pass {tag}");
        nh += a.iter().filter(|l| l.contains("\"would_skip\"")).count();
        n += a.len();
    }
    assert!(n > 1000, "{n}");
    eprintln!("dip60 unset: {n} golden lines identical with the flags at 0; {nh} carry the additive hold / would_skip");
    let scen = |extra: &[&str], keys: bool| -> (Vec<serde_json::Value>, Vec<String>) {
        let mut c = Ctx::new(&live_flags("d60same", extra));
        let z = br#"{"bt2": "live", "bt1_max_holder_pct": 0, "bt1_max_bundle_pct": 0, "bt1_min_age_slots": 0, "bt2_max_holder_pct": 0, "bt2_max_bundle_pct": 0, "bt2_min_age_slots": 0, "bt1_min_fpnb_bots": 0, "bt2_min_fpnb_bots": 0, "bt1_cr_loss": 0, "bt2_cr_loss": "0", "bt_fpnb_slots": 100}"#;
        c.key(if keys { z.as_slice() } else { br#"{"bt2": "live"}"#.as_slice() });
        let mut tk = Tk::new(1);
        c.create(&tk, 1000);
        let u = tk.wal(); let e = tk.buy(u, 10 * S); c.tx(1000, 5, e);
        c.busy(&mut tk, 1001, 10, 6);
        c.clock(1002);
        let id = c.wid(&tk.mint);
        let _ = c.att(id, tk.mint, 1002, 1);
        let d1 = tk.wal(); let e = tk.sell(d1, 2 * S); c.tx(1002, 20, e);
        let b = tk.wal(); let e = tk.buy(b, S / 4); c.tx(1002, 25, e);
        for s in 1003..=1012 { c.clock(s); c.tick(s); }
        let _ = c.p.bt_finish();
        c.pump();
        let st = c.p.bt_status();
        let mut recs = c.recs.clone();
        for r in recs.iter_mut() { no_t60(r); }
        let mut lines = c.lines.clone();
        lines.push(st);
        (recs, lines)
    };
    let (ra, la) = scen(&[], false);
    let (rb, lb) = scen(&zeros, true);
    assert!(ra.iter().any(|r| r["ev"] == "presend_live_bt_paper") && ra.iter().any(|r| r["ev"] == "presend_live_bt_arm"), "the scenario arms, dumps and papers");
    assert_eq!(ra.len(), rb.len());
    for (x, y) in ra.iter().zip(&rb) { assert_eq!(x, y); }
    let digits = |v: &[String]| v.iter().map(|l| l.chars().map(|ch| if ch.is_ascii_digit() { '#' } else { ch }).collect::<String>()).collect::<Vec<_>>();
    assert_eq!(digits(&la), digits(&lb));
    let all = serde_json::to_string(&ra).unwrap();
    assert!(!all.contains("\"skip\"") && !all.contains("skip_k") && !all.contains("hskip") && !all.contains("dip60") && !all.contains("\"live_skip\":\"bt_"), "only would_skip may name a key");
    // the big create-slot buyer IS seen (the additive fields), and the study's values would skip nothing here (both kinds armed)
    let arm = ra.iter().find(|r| r["ev"] == "presend_live_bt_arm").unwrap();
    assert!(arm["hold"]["top1"].as_f64().unwrap() > 20.0 && arm["would_skip"].is_null(), "{arm}");
}

// ---------------------------------------------------------------------------------------------------------------- btfilt2: bot gate + creator ledger

fn bot(i: u8) -> Pk { let mut k = [i; 32]; k[0] = 0xB0; k }
/// a bot list file (cohort + named, as fpnb_bots.json) with `n` wallets bot(1..=n)
fn bots_file(name: &str, n: u8) -> String {
    let w: Vec<String> = (1..=n).map(|i| bs58::encode(bot(i)).into_string()).collect();
    let p = std::env::temp_dir().join(format!("dip60_bots_{}_{}.json", name, std::process::id())).to_string_lossy().to_string();
    std::fs::write(&p, serde_json::json!({"n": n, "cohort": w, "named": []}).to_string()).unwrap();
    p
}

/// THE BOT DEPTH: distinct cohort wallets that traded the token (buy or sell, any size) in slots [s - W, s]; our own trades out; a
/// wallet off the list never counts; no list = None; the window from set_fp_slots; the skip "bt_fpnb" when fewer than the minimum
#[test]
fn dip60_bot_depth_counting() {
    let mint = [0x62u8; 32];
    let mut core = b1::Core::new(b1::P::V1, b1::Bt1::V1, None);
    core.create(mint, 1000);
    core.trade(&btr(mint, 1000, 1, bot(1), true, 1, false));
    assert_eq!(core.hold(&mint).unwrap().nfp, None, "no list: not counted");
    let mut c = b1::Core::new(b1::P::V1, b1::Bt1::V1, None);
    c.set_bots([bot(1), bot(2), bot(3), bot(4), bot(5)].into_iter().collect());
    c.create(mint, 1000);
    c.trade(&btr(mint, 1000, 1, bot(1), true, 1_000, false));          // s - 200: out of the window
    c.trade(&btr(mint, 1100, 1, bot(2), true, 1_000, false));          // s - 100: in (the bound)
    c.trade(&btr(mint, 1150, 1, bot(2), false, 500, false));           // the same wallet again
    c.trade(&btr(mint, 1150, 2, bot(3), false, 5, false));             // a sell (no buy before) counts
    c.trade(&btr(mint, 1160, 1, bot(4), true, 1_000, true));           // OURS (own trade): out
    c.trade(&btr(mint, 1170, 1, [0x77; 32], true, 1_000, false));      // not a bot
    c.trade(&btr(mint, 1200, 1, bot(5), true, 1_000, false));          // the state's slot: in
    let h = c.hold(&mint).unwrap();
    assert_eq!((h.nfp, h.age), (Some(3), 200), "bot 2, 3, 5");
    c.set_fp_slots(40);
    assert_eq!(c.hold(&mint).unwrap().nfp, Some(1), "[1160, 1200]: bot 5 (bot 4's was ours)");
    c.set_fp_slots(0);
    assert_eq!(c.fp_slots, 1, "clamped to 1..500");
    c.set_fp_slots(100);
    let g = b1::HCfg { min_fpnb: 4, ..b1::HCfg::OFF };
    assert_eq!((g.skip(&h), b1::HCfg { min_fpnb: 3, ..b1::HCfg::OFF }.skip(&h)), (Some("bt_fpnb"), None));
    assert_eq!(g.skip(&b1::Hold { nfp: None, ..h }), None, "no list: the gate never skips");
    assert_eq!(c.hold(&mint).unwrap().json()["nfp100"].as_u64(), Some(3));
}

/// THE CREATOR LEDGER: "N:SOL" parsing; the skip when >= N positions sum to <= -SOL; the plan / records carry creator + ledger
#[test]
fn dip60_creator_ledger_rule() {
    let ok = |x: serde_json::Value| b1::cr_parse(&x);
    assert_eq!((ok("1:0.02".into()), ok(0.into()), ok("0".into()), ok("off".into()), ok(" 3 : 0.5".into())), (Ok((1, 0.02)), Ok((0, 0.0)), Ok((0, 0.0)), Ok((0, 0.0)), Ok((3, 0.5))));
    for bad in [serde_json::json!("21:0.1"), "0:0.1".into(), "1:0".into(), "1:6".into(), "x".into(), "1".into(), 1.into(), serde_json::json!(true)] { assert!(ok(bad.clone()).is_err(), "{bad}"); }
    let g = b1::HCfg { cr_n: 1, cr_sol: 0.02, ..b1::HCfg::OFF };
    let h = |n: u64, net: i64| b1::Hold { led: (n, net), age: 50, ..Default::default() };
    assert_eq!((g.skip(&h(1, -20_000_000)), g.skip(&h(1, -19_999_999)), g.skip(&h(0, 0)), g.skip(&h(4, -100_000_000))), (Some("bt_cr_loss"), None, None, Some("bt_cr_loss")));
    assert_eq!(b1::HCfg { cr_n: 3, cr_sol: 0.05, ..b1::HCfg::OFF }.skip(&h(2, -900_000_000)), None, "fewer than N");
    assert_eq!((g.cr_txt(), b1::HCfg::OFF.cr_txt()), ("1:0.02".to_string(), "0".to_string()));
    // the rule: the creator 0xC7.. lost 0.03 SOL with us before -> BT1 skipped (BT2 off), the records carry the ledger
    let mut c = core_h([g, b1::HCfg::OFF]);
    c.set_led([0xC7; 32], (1, -30_000_000));
    let (r, p) = run_h(&mut c, 0);
    assert_eq!((p[0].skip, p[0].h.creator, p[0].h.led), ([Some("bt_cr_loss"), None], Some([0xC7; 32]), (1, -30_000_000)));
    let w = r.iter().find(|x| x["ev"] == "presend_live_bt_win").unwrap();
    assert_eq!((w["skip_k"]["bt1"].as_str(), w["hold"]["ledger"]["n"].as_u64(), w["hold"]["ledger"]["net"].as_i64(), w["hold"]["creator"].as_str()), (Some("bt_cr_loss"), Some(1), Some(-30_000_000), Some(bs58::encode([0xC7u8; 32]).into_string().as_str())));
    assert!(w["hold"]["vsol"].as_f64().unwrap() > 30.0 && w["hold"]["hour"].is_u64());
    assert_eq!(c.cnt.seq[0].hskip.windows, [0, 0, 0, 0, 1]);
    // another creator: no history, no skip
    let mut c = core_h([g, g]);
    c.set_led([0xC8; 32], (5, -900_000_000));
    assert_eq!(run_h(&mut c, 0).1[0].skip, [None, None]);
}

/// THE LEDGER'S STATE FILE: led_json / led_parse round trip; a missing file = empty; a bad one = empty AND never written; the probe:
/// our closed BT position's realized result goes into its creator's entry (one position, the parts summed), to the bt thread and to the
/// file at the run's end; the next run loads it and the creator rule skips that creator's next token live ("bt_cr_loss")
#[test]
fn dip60_creator_ledger_state() {
    let mut m: FxHashMap<Pk, (u64, i64)> = FxHashMap::default();
    m.insert([3; 32], (2, -40_000_000)); m.insert([4; 32], (1, 7));
    let j = led_json(&m);
    assert_eq!(led_parse(j.to_string().as_bytes()).unwrap(), m);
    assert!(led_parse(b"{}").is_err() && led_parse(b"nope").is_err() && led_parse(br#"{"creators": {"zz0": {"n": 1, "net": 1}}}"#).is_err());
    let path = std::env::temp_dir().join(format!("dip60_led_{}.json", std::process::id())).to_string_lossy().to_string();
    let _ = std::fs::remove_file(&path);
    // run 1: missing file = empty; a filled BT2 position on CREATOR's token loses 0.0123 SOL (two realized parts)
    let mut c = Ctx::new(&live_flags("d60led1", &["--presend-live-bt-creator-state", &path]));
    assert!(c.d().led.is_empty() && c.d().cfg.cr_state.as_deref() == Some(path.as_str()));
    c.key(br#"{"bt2": "live"}"#);
    let (_tk, id, _) = c.open(5, 1000, 30);
    c.p.bt_rz(id).unwrap().send((id, -10_000_000)).unwrap();
    c.p.bt_rz(id).unwrap().send((id, -2_300_000)).unwrap();
    c.p.bt_tick(); c.pump();
    assert_eq!(c.d().led.get(&CREATOR).copied(), Some((1, -12_300_000)), "one position, its parts summed");
    assert_eq!(c.core().led.get(&CREATOR).copied(), Some((1, -12_300_000)), "the bt thread has it");
    let f = c.ev("presend_live_fill").into_iter().find(|r| r["w"] == id).unwrap();
    assert_eq!((f["bt"]["hold"]["creator"].as_str(), f["bt"]["hold"]["ledger"]["n"].as_u64()), (Some(bs58::encode(CREATOR).into_string().as_str()), Some(0)), "the ledger before this position");
    let fin = c.p.bt_finish().unwrap();
    assert_eq!((fin["creator_ledger"]["creators"].as_u64(), fin["creator_ledger"]["saves"].as_u64()), (Some(1), Some(1)));
    let saved = led_parse(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved.get(&CREATOR).copied(), Some((1, -12_300_000)));
    // run 2: loaded; the rule on BT2 (1:0.01) skips CREATOR's next token live
    let mut c = Ctx::new(&live_flags("d60led2", &["--presend-live-bt-creator-state", &path, "--presend-live-bt2-cr-loss", "1:0.01"]));
    assert_eq!((c.d().led.get(&CREATOR).copied(), c.core().led.get(&CREATOR).copied(), c.d().h[1].cr_n), (Some((1, -12_300_000)), Some((1, -12_300_000)), 1));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP60 BT BOT GATE + CREATOR LEDGER") && l.contains("BT2 1:0.01") && l.contains("ledger 1 creator(s)")), "{:?}", c.lines);
    c.key(br#"{"bt2": "live"}"#);
    let mut tk = Tk::new(6);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    assert!(!c.p.armed.contains_key(&tk.mint) && c.skip(1, "bt_cr_loss") >= 1);
    // the hot key off -> the next token arms; a bad value is refused
    c.key(br#"{"bt2": "live", "bt2_cr_loss": 0}"#);
    assert_eq!(c.d().h[1].cr_n, 0);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["dip60"]["bt2_cr_loss"] == "0"));
    let mut tk = Tk::new(7);
    c.create(&tk, 1010);
    c.busy(&mut tk, 1011, 10, 6);
    c.clock(1012);
    assert!(c.p.armed.contains_key(&tk.mint), "off: armed");
    c.key(br#"{"bt2": "live", "bt2_cr_loss": "1:9"}"#);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "bt2_cr_loss") && c.d().h[1].cr_n == 0);
    let _ = c.p.bt_finish();
    // a bad state file: empty, loud, never written
    std::fs::write(&path, b"garbage").unwrap();
    let mut c = Ctx::new(&live_flags("d60led3", &["--presend-live-bt-creator-state", &path]));
    assert!(c.d().led.is_empty() && c.lines.iter().any(|l| l.contains("STATE FILE UNREADABLE")), "{:?}", c.lines);
    c.key(br#"{"bt2": "live"}"#);
    let (_tk, id, _) = c.open(8, 1000, 30);
    c.p.bt_rz(id).unwrap().send((id, -1)).unwrap();
    c.p.bt_tick(); c.pump();
    let _ = c.p.bt_finish();
    assert_eq!(std::fs::read(&path).unwrap(), b"garbage", "never written over");
    let _ = std::fs::remove_file(&path);
}

/// THE BOT GATE: its flags (need --presend-fpnb-bots FILE; ranges), hot keys (refused without a list), and on the probe: BT2 live with
/// bt2_min_fpnb_bots 2: a token one cohort bot traded is skipped ("bt_fpnb"), one two bots traded arms; nfp100 on the arm record
#[test]
fn dip60_bot_gate_flags_keys_probe() {
    let bt = |extra: &[&str]| cfg(&log_flags("d60bg", extra)).map(|c| c.unwrap().bt);
    assert!(bt(&["--presend-live-bt1-min-fpnb-bots", "2"]).unwrap_err().to_string().contains("--presend-fpnb-bots"));
    let f = bots_file("flags", 3);
    let c = bt(&["--presend-live-bt1-min-fpnb-bots", "2", "--presend-fpnb-log", "on", "--presend-fpnb-bots", &f, "--presend-live-bt-fpnb-slots", "150", "--presend-live-bt1-cr-loss", "1:0.02", "--presend-live-bt2-cr-loss", "2:0.5"]).unwrap();
    assert_eq!((c.h[0].min_fpnb, c.fp_slots, c.h[0].cr_n, c.h[0].cr_sol, c.h[1].cr_n, c.h[1].cr_sol, c.bots.as_deref()), (2, 150, 1, 0.02, 2, 0.5, Some(f.as_str())));
    for (k, v) in [("--presend-live-bt-fpnb-slots", "0"), ("--presend-live-bt-fpnb-slots", "501"), ("--presend-live-bt1-cr-loss", "1:0"), ("--presend-live-bt2-cr-loss", "abc"), ("--presend-live-bt2-min-fpnb-bots", "-1")] {
        assert!(bt(&[k, v, "--presend-fpnb-log", "on", "--presend-fpnb-bots", &f]).is_err(), "{k} {v}");
    }
    assert!(bt(&["--presend-live-bt1-min-fpnb-bots", "2", "--presend-fpnb-log", "on", "--presend-fpnb-bots", "/nonexistent/bots.json"]).is_err());
    assert_eq!(bt(&[]).unwrap().fp_slots, 100);
    for fl in D60FLAGS { assert!(src_flags("\"").contains(fl), "{fl} unknown to check_flags"); }
    let p = |b: &[u8]| ctl_parse(b, S, 80);
    let k = p(br#"{"bt1_min_fpnb_bots": 2, "bt2_cr_loss": "1:0.02", "bt1_cr_loss": 0, "bt_fpnb_slots": 100}"#).unwrap();
    assert_eq!((k.h[0][3], k.cr, k.fps, k.errs.len()), (Kv::Val(2.0), [Kv::Val((0, 0.0)), Kv::Val((1, 0.02))], Kv::Val(100), 0));
    let k = p(br#"{"bt1_min_fpnb_bots": 2.5, "bt2_cr_loss": "1", "bt_fpnb_slots": 0}"#).unwrap();
    assert_eq!((k.h[0][3], k.cr[1], k.fps, k.errs.len()), (Kv::Bad, Kv::Bad, Kv::Bad, 3));
    let all = br#"{"bt1_min_fpnb_bots": 2, "bt2_min_fpnb_bots": 0, "bt1_cr_loss": "1:0.02", "bt2_cr_loss": "1:0.02", "bt_fpnb_slots": 100, "bt1": "live"}"#;
    assert!(psctl47::ctl47_parse(all).is_ok() && ps53_mh1::ctl_parse(all) == Ok(None) && ps56_wf1::ctl_parse(all) == Ok(None) && ps55_mh1::ctl_parse(all, S, 20).unwrap().errs.is_empty()
        && ps52_predl7::ctl_parse(all) == Ok(None) && ps58_pd7grp::ctl_parse(all) == Ok(None));
    // no list: the hot key is refused
    let mut c = Ctx::new(&live_flags("d60bg0", &[]));
    c.key(br#"{"bt2": "live", "bt2_min_fpnb_bots": 2}"#);
    assert_eq!(c.d().h[1].min_fpnb, 0);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "bt2_min_fpnb_bots"));
    // with a list of 2 bots
    let f2 = bots_file("probe", 2);
    let mut c = Ctx::new(&live_flags("d60bg1", &["--presend-fpnb-log", "on", "--presend-fpnb-bots", &f2]));
    assert_eq!(c.d().bots_n, 2);
    c.key(br#"{"bt2": "live", "bt2_min_fpnb_bots": 2}"#);
    assert_eq!((c.d().h[1].min_fpnb, c.core().hc[1].min_fpnb), (2, 2));
    let run = |c: &mut Ctx, k: u8, s0: u64, nb: u8| -> Tk {
        let mut tk = Tk::new(k);
        c.create(&tk, s0);
        // the cohort bots: small sells in the create slot (not in the 3-slot buy count)
        for i in 1..=nb { let e = tk.sell(bot(i), S / 100); c.tx(s0, 2 + i as u64, e); }
        c.busy(&mut tk, s0 + 1, 10, 6);
        c.clock(s0 + 2);
        tk
    };
    let t1 = run(&mut c, 1, 1000, 1);
    assert!(!c.p.armed.contains_key(&t1.mint) && c.skip(1, "bt_fpnb") >= 1, "one bot: skipped");
    let t2 = run(&mut c, 2, 1010, 2);
    assert!(c.p.armed.contains_key(&t2.mint), "two bots: armed");
    let a = c.ev("presend_live_bt_arm").into_iter().find(|r| r["mint"] == bs58::encode(t2.mint).into_string()).unwrap();
    assert_eq!((a["hold"]["nfp100"].as_u64(), a["skip_k"]["bt2"].is_null()), (Some(2), true));
    assert!(c.p.bt_status().contains("bots>=2 in 100 slots: skipped") && c.p.bt_status().contains("FP-NOBOT list 2 bot(s)"), "{}", c.p.bt_status());
    // the window key
    c.key(br#"{"bt2": "live", "bt2_min_fpnb_bots": 2, "bt_fpnb_slots": 50}"#);
    assert_eq!((c.d().fp_slots, c.core().fp_slots), (50, 50));
    let fin = c.p.bt_finish().unwrap();
    assert_eq!((fin["hold"]["fpnb_slots"].as_u64(), fin["fpnb_bots"].as_u64()), (Some(50), Some(2)));
}

/// THE FILL RECORD's crossing sell (log only): its wallet, SOL and % of the supply
#[test]
fn dip60_fill_cross_sell() {
    let mut c = Ctx::new(&live_flags("d60xs", &[]));
    c.key(br#"{"bt2": "live"}"#);
    let (_tk, id, _) = c.open(9, 1000, 30);
    let f = c.ev("presend_live_fill").into_iter().find(|r| r["w"] == id).unwrap();
    let x = &f["bt"]["cross_sell"];
    assert_eq!(x["sol"].as_f64(), Some(2.0), "{}", f["bt"]);
    assert!(x["user"].is_string() && x["pct"].as_f64().is_some_and(|p| p > 1.0 && p < 10.0), "{x}");
    assert!(f["bt"]["hold"]["hour"].is_u64() && f["bt"]["hold"]["vsol"].as_f64().is_some_and(|v| v > 30.0));
}
