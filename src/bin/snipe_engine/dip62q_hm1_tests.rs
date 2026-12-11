// ===================================================================================================================
// dip62q HM1 tests (a child of dip62n_hm1_tests: its helpers): "hm1_missing", "hm1_acct_fallback", "hm1_tier" (+ _spec, _max, _ab).
//   the keys (ps62q.rs): parse, every bad value refused, absent = off; the tier rule against the study's formulas, by hand
//   the engine: no key = dip62p (no record field, no filter-state key, a "missing" read blocks); "pass": a missing read arms only
//     with the holder's account in the book, moved / error still block; the fallback account from the read's own list; the tier in
//     log (records only) and live (the window's size, the skips, the ceiling, --max-sol, the A/B); a first-read "live" held; the
//     fill / realized / result records' read class and "sale seen first"
// ===================================================================================================================
use super::*;
use super::super::ps62q::{self, hctl_parse, tier_of, TierSpec};

/// the control file's keys through both readers (dip62n's and dip62q's), as a control read does
fn qctl(c: &mut Ctx, s: &str) { c.p.hm1_ctl_apply(h_parse(s.as_bytes(), S), "test"); c.p.hm1q_ctl_apply(hctl_parse(s.as_bytes(), S), "test"); c.pump(); }
fn asked(c: &mut Ctx, m: &Pk) -> usize { let n = c.cmds.iter().filter(|x| matches!(x, Cmd::Largest(q) if q.mint == *m)).count(); c.cmds.clear(); n }
/// the read's answer: (owner, amount) per listed account (each owner's test account)
fn answer(c: &mut Ctx, tk: &Tk, read: Vec<(Pk, u64)>) {
    let req = ps43::LargestReq { w: 0, mint: tk.mint, curve: tk.launch.bonding_curve, at: Instant::now() };
    c.p.largest_done(ps43::LargestRes { req, read: Ok((1, read.into_iter().map(|(o, a)| (o, tacct(&o, &tk.mint), a)).collect())), ms: 5.0, top: None }); c.pump();
}
fn go(c: &Ctx, tk: &Tk) -> Vec<serde_json::Value> { c.ev("presend_live_hm1_go").into_iter().filter(|g| g["mint"] == b58(&tk.mint)).collect() }
fn read_ctx(hf: &str) -> Ctx {
    let mut base = GUARDED.to_vec(); base.extend(["--presend-live-tbal-src", "largest"]);
    Ctx::with(cfg(&hflags(&base, hf, &[])).unwrap().unwrap())
}

/// THE KEYS and THE TIER RULE, pure
#[test]
fn dip62q_hm1_keys_and_tier_pure() {
    let c = hctl_parse(br#"{"hm1_missing": "pass", "hm1_acct_fallback": "on", "hm1_tier": "live", "hm1_tier_spec": [[0.003, 0.1], [0.005, 0.1], [0.009, 0.75]], "hm1_tier_max": 0.75, "hm1_tier_ab": "on"}"#, S).unwrap();
    assert_eq!((c.missing, c.fb, c.tier, c.spec.clone(), c.tmax, c.ab, c.errs.len(), c.any),
        (Kv::Val(true), Kv::Val(true), Kv::Val(Mode::Live), Kv::Val(TierSpec { rows: vec![(0.003, 100_000_000), (0.005, 100_000_000), (0.009, 750_000_000)] }), Kv::Val(750_000_000), Kv::Val(true), 0, true));
    let c = hctl_parse(br#"{"hm1_missing": "block", "hm1_acct_fallback": "off", "hm1_tier": "off", "hm1_tier_ab": "off"}"#, S).unwrap();
    assert_eq!((c.missing, c.fb, c.tier, c.spec.clone(), c.tmax, c.ab, c.any), (Kv::Val(false), Kv::Val(false), Kv::Val(Mode::Off), Kv::Absent, Kv::Absent, Kv::Val(false), true));
    let c = hctl_parse(br#"{"hm1": "live", "hm1_tier": null}"#, S).unwrap();
    assert_eq!((c.missing, c.fb, c.tier, c.tmax, c.ab, c.errs.len(), c.any), (Kv::Absent, Kv::Absent, Kv::Absent, Kv::Absent, Kv::Absent, 0, false), "absent / null = the default");
    // every bad value: refused (the old value stays), named
    let c = hctl_parse(br#"{"hm1_missing": "on", "hm1_acct_fallback": true, "hm1_tier": "on", "hm1_tier_spec": [[0.004, 0.2], [0.002, 0.35]], "hm1_tier_max": 1.5, "hm1_tier_ab": 1}"#, S).unwrap();
    assert_eq!((c.missing, c.fb, c.tier, c.spec.clone(), c.tmax, c.ab, c.errs.len()), (Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, 6), "{:?}", c.errs);
    assert!(c.errs.iter().any(|e| e.0 == "hm1_tier_max" && e.1.contains("<= 1 = --max-sol")));
    for bad in [r#"[]"#, r#"[[0.002]]"#, r#"[[0, 0.2]]"#, r#"[[0.002, 0]]"#, r#"[[0.002, 2.5]]"#, r#"[[0.002, 0.35], [0.004, 0.2]]"#, r#"[[0.002, 0.2], [0.002, 0.3]]"#, r#""vt50""#, r#"[[1,1],[2,1],[3,1],[4,1],[5,1],[6,1],[7,1]]"#] {
        assert!(TierSpec::parse(&serde_json::from_str(bad).unwrap()).is_err(), "{bad}");
    }
    assert_eq!(hctl_parse(br#"{"hm1_tier_max": 2}"#, 3 * S).unwrap().tmax, Kv::Val(2_000_000_000));
    assert!(hctl_parse(b"[]", S).is_err());
    // THE STUDY'S VT50 (pol.py tier / evcorr): size 0 under 2 mSOL; 0.2 for 2..4; 0.35 for 4..6; 0.5 from 6; kept only if
    // EV05 - p x (V + 0.0023) x (1 - size / 0.5) > 0, EV05 = the 0.5-scale EV = ev(0.2) + p x V x (1 - 0.2 / 0.5)
    let vt = TierSpec::vt50();
    assert_eq!(vt.json(), serde_json::json!([[0.002, 0.2], [0.004, 0.35], [0.006, 0.5]]));
    let cl = |a: f64, b: f64| (a - b).abs() < 1e-12;
    let t = tier_of(&vt, 500_000_000, 0.001, 0.5, 0.0005, 0.2);
    assert_eq!((t.tier, t.size, t.skip), (None, 0, Some("hm1_tier_v")));
    let t = tier_of(&vt, 500_000_000, 0.003, 0.5, 0.0005, 0.2);
    assert!(cl(t.ev05, 0.0005 + 0.5 * 0.003 * 0.6) && cl(t.evc, 0.0014 - 0.5 * 0.0053 * 0.6));
    assert_eq!((t.tier, t.size, t.skip), (Some(0), 0, Some("hm1_tier_ev")), "0.2 SOL: the fixed cost is not earned back");
    let t = tier_of(&vt, 500_000_000, 0.003, 0.5, 0.0008, 0.2);
    assert_eq!((t.tier, t.size, t.skip, cl(t.evc, 0.0017 - 0.00159)), (Some(0), 200_000_000, None, true));
    let t = tier_of(&vt, 500_000_000, 0.005, 0.5, 0.001, 0.2);
    assert_eq!((t.tier, t.size, t.skip, cl(t.ev05, 0.0025), cl(t.evc, 0.0025 - 0.5 * 0.0073 * 0.3)), (Some(1), 350_000_000, None, true, true));
    let t = tier_of(&vt, 500_000_000, 0.006, 0.4, 0.0001, 0.2);
    assert_eq!((t.tier, t.size, t.skip, cl(t.evc, t.ev05)), (Some(2), 500_000_000, None, true), "at 0.5 SOL the corrected EV is the 0.5-scale EV");
    // a decision made at the 0.5 scale: its EV is EV05 already; the ceiling cuts the size (and the corrected EV is the cut size's)
    let t = tier_of(&vt, 300_000_000, 0.02, 0.5, 0.009, 0.5);
    assert_eq!((t.tier, t.size, t.skip, cl(t.ev05, 0.009), cl(t.evc, 0.009 - 0.5 * 0.0223 * 0.4)), (Some(2), 300_000_000, None, true, true));
    assert!(ps62q::ab_tier(&[2u8; 32]) && !ps62q::ab_tier(&[3u8; 32]));
}

/// NO KEY = dip62p; "hm1_missing": "pass"; "hm1_acct_fallback": "on"; the fill / realized / result records
#[test]
fn dip62q_hm1_missing_and_fallback() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let hf = hfile("q-miss", &[]);
    let mut c = read_ctx(&hf);
    let fs0 = c.p.fs_map().len();
    qctl(&mut c, r#"{"hm1": "log", "hm1_read_rps": 20}"#);
    qctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 20}"#);
    // NO dip62q KEY: the keys' defaults, nothing in the filter state / status / run_end; a "missing" read blocks as dip62p and no
    // record carries a dip62q field
    assert_eq!((hst(&mut c).q.used, hst(&mut c).q.missing_pass, hst(&mut c).q.acct_fb, hst(&mut c).q.tier, hst(&mut c).q.ab, hst(&mut c).q.tier_max), (false, false, false, Mode::Off, false, 500_000_000));
    assert!(ps62q::HKEYS.iter().all(|k| !c.p.fs_map().contains_key(*k)) && !c.p.status().contains("DIP62Q") && c.p.q62_finish().is_none());
    let (t1, _) = htoken(&mut c, 1, 1000, w(0x61));
    c.clock(1011);
    assert_eq!(asked(&mut c, &t1.mint), 1);
    answer(&mut c, &t1, vec![(w(0xE1), 9)]);
    c.clock(1012);
    let g = go(&c, &t1);
    assert_eq!((g[0]["live_skip"].as_str(), g[0]["read"]["result"].as_str(), g[0].get("read_class").is_none(), g[0].get("acct_fb").is_none(), g[0].get("tier").is_none(), g[0]["read"].get("missing_pass").is_none()), (Some("hm1_moved"), Some("missing"), true, true, true, true), "{}", g[0]);
    assert!(c.ev("presend_live_hm1_arm")[0].get("read_class").is_none() && c.ev("presend_live_hm1_arm")[0].get("tier").is_none());
    assert!(!c.recs.iter().any(|r| r.get("dip62q").is_some()) && c.p.fs_map().len() == fs0);
    // "hm1_missing": "pass" (the first dip62q key: from now on the records carry the fields, the filter state the keys)
    let on = r#"{"hm1": "live", "hm1_read_rps": 20, "hm1_missing": "pass"}"#;
    qctl(&mut c, on);
    assert_eq!((hst(&mut c).q.used, hst(&mut c).q.missing_pass, c.p.fs_map().get("hm1_missing"), c.p.fs_map().get("hm1_acct_fallback"), c.p.fs_map().get("hm1_tier")), (true, true, Some(&serde_json::json!("pass")), Some(&serde_json::json!("off")), Some(&serde_json::json!("off"))));
    let lm = c.ev("presend_live_ledger_mode").into_iter().rfind(|r| r.get("dip62q").is_some()).unwrap();
    assert_eq!((lm["ok"].as_bool(), lm["dip62q"]["hm1_missing"].as_str(), lm["was"]["dip62q"]["hm1_missing"].as_str(), lm["dip62q"]["hm1_tier_spec"].clone()), (Some(true), Some("pass"), Some("block"), serde_json::json!([[0.002, 0.2], [0.004, 0.35], [0.006, 0.5]])));
    // a MISSING read, the book holds the holder's account with its bag (the feed's post): the window ARMS; its records say "missing"
    let h2 = w(0x62);
    let (t2, tok2) = htoken(&mut c, 2, 2000, h2);
    c.clock(2011);
    assert_eq!((asked(&mut c, &t2.mint), c.ev("presend_live_hm1_arm").last().unwrap()["read_class"].as_str()), (1, Some("pending")));
    answer(&mut c, &t2, vec![(w(0xE1), 9)]);
    c.clock(2012);
    let g = go(&c, &t2);
    let id = g[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", g[0]));
    assert_eq!((g[0]["read_class"].as_str(), g[0]["read"]["result"].as_str(), g[0]["read"]["missing_pass"].as_bool(), g[0]["acct_fb"].as_bool(), g[0]["size"].as_u64(), g[0].get("tier").is_none()), (Some("missing"), Some("missing"), Some(true), Some(false), Some(200_000_000), true));
    assert_eq!(c.swin(id).unwrap().pd7.unwrap().hold, Some((tacct(&h2, &t2.mint), tok2 / 2)), "the on-chain check is on the book's account");
    assert!(c.lines.iter().any(|l| l.contains("missing (5 ms): PASSED")));
    // a MISSING read and NO account of the holder in the book: no live window ("hm1_missing_no_acct")
    let h4 = w(0x64);
    c.tb_skip.push(h4);
    let (t4, _) = htoken(&mut c, 4, 4000, h4);
    c.tb_skip.clear();
    c.clock(4011);
    answer(&mut c, &t4, vec![(w(0xE1), 9)]);
    c.clock(4012);
    assert_eq!((go(&c, &t4)[0]["live_skip"].as_str(), go(&c, &t4)[0]["read_class"].as_str(), go(&c, &t4)[0]["read"]["missing_pass"].as_bool(), c.p.armed.contains_key(&t4.mint)), (Some("hm1_missing_no_acct"), Some("missing"), Some(false), false));
    // MOVED and a read ERROR block exactly as before
    let h5 = w(0x65);
    let (t5, tok5) = htoken(&mut c, 5, 5000, h5);
    c.clock(5011);
    answer(&mut c, &t5, vec![(h5, tok5 / 10)]);
    c.clock(5012);
    assert_eq!((go(&c, &t5)[0]["live_skip"].as_str(), go(&c, &t5)[0]["read_class"].as_str()), (Some("hm1_moved"), Some("moved")));
    let (t6, _) = htoken(&mut c, 6, 6000, w(0x66));
    c.clock(6011);
    let req = ps43::LargestReq { w: 0, mint: t6.mint, curve: t6.launch.bonding_curve, at: Instant::now() };
    c.p.largest_done(ps43::LargestRes { req, read: Err("rpc 429".into()), ms: 7.0, top: None }); c.pump();
    c.clock(6012);
    assert_eq!((go(&c, &t6)[0]["live_skip"].as_str(), go(&c, &t6)[0]["read_class"].as_str()), (Some("hm1_read_error"), Some("error")));

    // THE ACCOUNT FALLBACK. The book knows the holder only by an entry WITHOUT an account (newer than the read's slot, so the read's
    // list does not replace it): every rule passes but the account -> "predl7_no_account" (off = dip62p) ...
    let no_acct = |c: &mut Ctx, k: u8, hk: Pk| -> (Tk, u64) {
        c.tb_skip.push(hk);
        let (tk, tok) = htoken(c, k, 1000 * k as u64, hk);
        c.tb_skip.clear();
        c.p.d43.book.as_mut().unwrap().post(&arbx::feeds::TokBal { mint: tk.mint, owner: hk, acct: [0u8; 32], amount: tok }, 1000 * k as u64 + 10);
        c.clock(1000 * k as u64 + 11);
        (tk, tok)
    };
    let h7 = w(0x67);
    let (t7, tok7) = no_acct(&mut c, 7, h7);
    answer(&mut c, &t7, vec![(h7, tok7)]);
    c.clock(7012);
    assert_eq!((go(&c, &t7)[0]["live_skip"].as_str(), go(&c, &t7)[0]["read_class"].as_str(), go(&c, &t7)[0]["acct_fb"].as_bool()), (Some("predl7_no_account"), Some("whole"), Some(false)));
    // ... on: the read's own account of the holder is used for the on-chain check
    qctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 20, "hm1_missing": "pass", "hm1_acct_fallback": "on"}"#);
    let h8 = w(0x68);
    let (t8, tok8) = no_acct(&mut c, 8, h8);
    answer(&mut c, &t8, vec![(w(0xE1), 9), (h8, tok8)]);
    c.clock(8012);
    let g = go(&c, &t8);
    let id8 = g[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", g[0]));
    assert_eq!((g[0]["acct_fb"].as_bool(), g[0]["read_class"].as_str(), c.swin(id8).unwrap().pd7.unwrap().hold, hst(&mut c).q.n_fb), (Some(true), Some("whole"), Some((tacct(&h8, &t8.mint), tok8 / 2)), 1));
    assert!(c.lines.iter().any(|l| l.contains(&format!("HM1 ARM w{id8}")) && l.contains("the holder's account is the READ's")));
    let dz = { c.p.disarm(id8, "expired"); c.pump(); c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id8).unwrap() };
    assert_eq!(dz["predl7"]["holder_acct"].as_str(), Some(b58(&tacct(&h8, &t8.mint)).as_str()));
    // the read's account holding under 90% of the bag is not used; a missing read gives no account at all
    let h9 = w(0x69);
    let (t9, tok9) = no_acct(&mut c, 9, h9);
    qctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 20, "hm1_missing": "pass", "hm1_acct_fallback": "on", "hm1_bag_share": 0.5}"#);
    answer(&mut c, &t9, vec![(h9, tok9 * 6 / 10)]);
    c.clock(9012);
    assert_eq!((go(&c, &t9)[0]["live_skip"].as_str(), go(&c, &t9)[0]["acct_fb"].as_bool()), (Some("predl7_no_account"), Some(false)));
    // OUR FILL BEHIND THE HOLDER'S SALE (last in this run: a filled position keeps the PD7 family's one-position cap): a missing read
    // passes, the window arms, the holder sells, our try fills 35 txs behind it
    let ha = w(0x6A);
    let (mut ta, toka) = htoken(&mut c, 10, 10_000, ha);
    c.clock(10_011);
    answer(&mut c, &ta, vec![(w(0xE1), 9)]);
    c.clock(10_012);
    let ida = go(&c, &ta)[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", go(&c, &ta)[0]));
    // the fill, realized and result records carry the class and "sale seen first"
    let sg = c.att(ida, ta.mint, 10_012);
    let e = ta.sell_tok(ha, toka); c.tx(10_013, 5, vec![e], vec![]);
    let e = ta.buy(USER, 197_530_864); c.tx_as(10_013, 40, sg, Some(USER), vec![e], vec![]);
    let f = c.ev("presend_live_fill").into_iter().find(|f| f["w"] == ida).unwrap();
    assert_eq!((f["kind"].as_str(), f["hm1"]["read_class"].as_str(), f["hm1"]["acct_fb"].as_bool(), f["hm1"]["sale_seen"].as_bool(), f["hm1"]["sale"].clone(), f["hm1"]["tx_behind"].as_u64(), f["hm1"]["size"].as_u64()),
        (Some("hm1"), Some("missing"), Some(false), Some(true), serde_json::json!([10013, 5]), Some(35), Some(200_000_000)), "{}", f["hm1"]);
    c.p.rec(serde_json::json!({"ev": "presend_live_realized", "w": ida, "kind": "hm1", "pnl": 1_000i64})); c.pump();
    let rz = c.ev("presend_live_realized").into_iter().rfind(|r| r["w"] == ida).unwrap();
    assert_eq!((rz["hm1"]["read_class"].as_str(), rz["hm1"]["sale_seen"].as_bool()), (Some("missing"), Some(true)));
    c.clock(10_023); c.clock(10_024);
    let r = c.ev("presend_live_hm1_result").into_iter().find(|r| r["mint"] == b58(&ta.mint)).unwrap();
    assert_eq!((r["read_class"].as_str(), r["acct_fb"].as_bool(), r["live_fill"]["sale_seen"].as_bool(), r["live_fill"]["sale_before_fill"].as_bool(), r["live_fill"]["slot"].as_u64()), (Some("missing"), Some(false), Some(true), Some(true), Some(10_013)), "{r}");
    let st = c.p.status();
    assert!(st.contains("DIP62Q HM1: missing PASS (passed 2, no account 1)") && st.contains("acct_fallback on (used 1)") && st.contains("live fills by read class {missing 1 (sale seen first 1)}"), "{st}");
    let fin = c.p.q62_finish().unwrap();
    assert_eq!((fin["hm1"]["keys"]["hm1_acct_fallback"].as_str(), fin["hm1"]["missing_passed"].as_u64(), fin["hm1"]["missing_no_acct"].as_u64(), fin["hm1"]["acct_fallback_used"].as_u64(), fin["hm1"]["live_fills"]["missing"]["fills"].as_u64(), fin["hm1"]["live_fills"]["missing"]["sale_seen"].as_u64()),
        (Some("on"), Some(2), Some(1), Some(1), Some(1), Some(1)), "{fin}");
    // a bad value: refused, the old one stays; the keys gone: the defaults again
    qctl(&mut c, r#"{"hm1": "live", "hm1_missing": "yes", "hm1_acct_fallback": "on"}"#);
    assert_eq!((hst(&mut c).q.missing_pass, hst(&mut c).q.acct_fb), (true, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "hm1_missing" && r["ok"] == false && r["dip62q"] == true));
    qctl(&mut c, r#"{"hm1": "live"}"#);
    assert_eq!((hst(&mut c).q.missing_pass, hst(&mut c).q.acct_fb, c.p.fs_map().get("hm1_missing")), (false, false, Some(&serde_json::json!("block"))));
    // a fresh run for the next fill (a filled position keeps the PD7 family's one-position cap)
    let mut c = read_ctx(&hf);
    qctl(&mut c, r#"{"hm1": "log", "hm1_read_rps": 20, "hm1_missing": "block"}"#);
    qctl(&mut c, r#"{"hm1": "live", "hm1_read_rps": 20, "hm1_missing": "block"}"#);
    assert_eq!((hst(&mut c).q.used, hst(&mut c).q.missing_pass), (true, false), "\"block\" written out: dip62p's behaviour with the dip62q record fields");
    // A FILL WITHOUT A SALE ON THE FEED (the holder moved its tokens away off-feed): "sale_seen": false = the study's spurious fill
    let h3 = w(0x63);
    let (mut t3, tok3) = htoken(&mut c, 3, 3000, h3);
    c.clock(3011);
    answer(&mut c, &t3, vec![(h3, tok3)]);
    c.clock(3012);
    let id3 = go(&c, &t3)[0]["w"].as_u64().expect("a whole read arms as before");
    assert_eq!(go(&c, &t3)[0]["read_class"].as_str(), Some("whole"));
    let sg = c.att(id3, t3.mint, 3012);
    let e = t3.buy(USER, 197_530_864); c.tx_as(3013, 40, sg, Some(USER), vec![e], vec![]);
    let f = c.ev("presend_live_fill").into_iter().find(|f| f["w"] == id3).unwrap();
    assert_eq!((f["hm1"]["read_class"].as_str(), f["hm1"]["sale_seen"].as_bool(), f["hm1"]["sale"].is_null()), (Some("whole"), Some(false), true));
    let st = c.p.status();
    assert!(st.contains("DIP62Q HM1: missing block (passed 0, no account 0)") && st.contains("live fills by read class {whole 1 (sale seen first 0)}"), "{st}");
    rm(&hf);
}

/// THE VALUE TIER: log = the arm record's would-tier, the sizes as before; live = the window's size, the skips, the ceiling, --max-sol,
/// the A/B by the mint; a first-read "live" held
#[test]
fn dip62q_hm1_tier_log_and_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let hf = hfile("q-tier", &[]);
    // a "live" in the file at the run's first read: HELD at log
    let mut c = Ctx::with(cfg(&hflags(&GUARDED, &hf, &[])).unwrap().unwrap());
    qctl(&mut c, r#"{"hm1": "log", "hm1_verify": "off", "hm1_tier": "live"}"#);
    assert_eq!((hst(&mut c).q.tier, hst(&mut c).q.tier_held, hst(&mut c).q.used), (Mode::Log, true, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "hm1_tier" && r["err"] == "held" && r["dip62q"] == true));
    let live = |c: &mut Ctx, extra: &str| qctl(c, &format!(r#"{{"hm1": "live", "hm1_verify": "off"{extra}}}"#));
    // LOG while HM1 is live: the tests' model gives V 0.010 SOL at the chosen level and p8 0.953: tier 2 (>= 6 mSOL) = 0.5 SOL would be
    // the size; the window is armed at "hm1_size" as before
    live(&mut c, r#", "hm1_tier": "log""#);
    assert_eq!((hst(&mut c).q.tier, hst(&mut c).q.tier_held, c.p.fs_map().get("hm1_tier"), c.p.fs_map().get("hm1_tier_max")), (Mode::Log, false, Some(&serde_json::json!("log")), Some(&serde_json::json!(0.5))));
    let (t1, _) = htoken(&mut c, 1, 1000, w(0x61));
    c.clock(1011);
    let a = c.ev("presend_live_hm1_arm");
    let (ev, p8, v) = (a[0]["score"]["ev"].as_f64().unwrap(), a[0]["score"]["p8"].as_f64().unwrap(), 0.010f32 as f64);
    let ev05 = ev + p8 * v * 0.6;
    let t = &a[0]["tier"];
    assert_eq!((t["mode"].as_str(), t["tier"].as_u64(), t["size"].as_u64(), t["skip"].is_null(), t.get("arm").is_none(), a[0]["read_class"].as_str()), (Some("log"), Some(2), Some(500_000_000), true, true, Some("none")), "{t}");
    assert!((t["v"].as_f64().unwrap() - v).abs() < 1e-6 && (t["p"].as_f64().unwrap() - p8).abs() < 1e-5 && (t["ev05"].as_f64().unwrap() - ev05).abs() < 2e-6 && (t["evc"].as_f64().unwrap() - ev05).abs() < 2e-6, "{t} vs ev {ev} p {p8}");
    let id1 = go(&c, &t1)[0]["w"].as_u64().expect("armed live");
    assert_eq!((c.swin(id1).unwrap().spend, go(&c, &t1)[0]["size"].as_u64(), go(&c, &t1)[0]["tier"]["mode"].as_str()), (200_000_000, Some(200_000_000), Some("log")), "log: the size is hm1_size");
    c.p.disarm(id1, "expired"); c.pump();
    // LIVE: the window's size is the tier's
    live(&mut c, r#", "hm1_tier": "live""#);
    assert_eq!(hst(&mut c).q.tier, Mode::Live);
    assert!(c.lines.iter().any(|l| l.contains("dip62q (HM1): hm1_tier \"log\" -> \"live\"") && l.contains("TIER LIVE")));
    let (t2, _) = htoken(&mut c, 2, 2000, w(0x62));
    c.clock(2011);
    let g = go(&c, &t2);
    let id2 = g[0]["w"].as_u64().expect("armed live");
    assert_eq!((c.swin(id2).unwrap().spend, c.p.pd7_spend(id2), g[0]["size"].as_u64(), g[0]["tier"]["tier"].as_u64(), g[0]["tier"]["mode"].as_str()), (500_000_000, Some(500_000_000), Some(500_000_000), Some(2), Some("live")));
    assert!(c.lines.iter().any(|l| l.contains(&format!("HM1 ARM w{id2}")) && l.contains("value tier 2: 0.500 SOL")));
    c.p.disarm(id2, "expired"); c.pump();
    // "hm1_tier_max" 0.3: never above it; then --max-sol under it: never above that either
    live(&mut c, r#", "hm1_tier": "live", "hm1_tier_max": 0.3"#);
    let (t3, _) = htoken(&mut c, 3, 3000, w(0x63));
    c.clock(3011);
    let id3 = go(&c, &t3)[0]["w"].as_u64().expect("armed live");
    assert_eq!((c.swin(id3).unwrap().spend, go(&c, &t3)[0]["tier"]["size"].as_u64()), (300_000_000, Some(300_000_000)));
    c.p.disarm(id3, "expired"); c.pump();
    c.pd().size_cap = 250_000_000;
    let (t4, _) = htoken(&mut c, 4, 4000, w(0x64));
    c.clock(4011);
    let id4 = go(&c, &t4)[0]["w"].as_u64().expect("armed live");
    assert_eq!(c.swin(id4).unwrap().spend, 250_000_000, "the per-buy cap of the run");
    c.p.disarm(id4, "expired"); c.pump();
    c.pd().size_cap = pshm1::SIZE_MAX;
    // a spec whose first row is above the model's value: no trade (live_skip "hm1_tier_v"); the shadow's chain goes on
    live(&mut c, r#", "hm1_tier": "live", "hm1_tier_spec": [[0.02, 0.2]]"#);
    let (t5, _) = htoken(&mut c, 5, 5000, w(0x65));
    c.clock(5011);
    assert_eq!((go(&c, &t5)[0]["live_skip"].as_str(), go(&c, &t5)[0]["tier"]["skip"].as_str(), go(&c, &t5)[0]["tier"]["size"].as_u64(), c.p.armed.contains_key(&t5.mint), hst(&mut c).q.tier_skips), (Some("hm1_tier_v"), Some("hm1_tier_v"), Some(0), false, 1));
    // a bad spec: refused, the old one stays
    live(&mut c, r#", "hm1_tier": "live", "hm1_tier_spec": [[0.02, 0.2], [0.01, 0.3]]"#);
    assert_eq!(hst(&mut c).q.spec, TierSpec { rows: vec![(0.02, 200_000_000)] });
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "hm1_tier_spec" && r["ok"] == false));
    // THE A/B: the tier acts on even mints; an odd one stays at the flat hm1_size (0.25 here); both say their arm
    live(&mut c, r#", "hm1_tier": "live", "hm1_tier_ab": "on", "hm1_size": 0.25"#);
    let (t6, _) = htoken(&mut c, 6, 6000, w(0x66));
    c.clock(6011);
    let id6 = go(&c, &t6)[0]["w"].as_u64().expect("armed live");
    assert_eq!((c.swin(id6).unwrap().spend, go(&c, &t6)[0]["tier"]["arm"].as_str(), c.ev("presend_live_hm1_arm").last().unwrap()["tier"]["arm"].as_str()), (500_000_000, Some("tier"), Some("tier")));
    c.p.disarm(id6, "expired"); c.pump();
    let (t7, _) = htoken(&mut c, 7, 7000, w(0x67));
    c.clock(7011);
    let g = go(&c, &t7);
    let id7 = g[0]["w"].as_u64().expect("armed live");
    assert_eq!((c.swin(id7).unwrap().spend, g[0]["tier"]["arm"].as_str(), g[0]["tier"]["acts"].as_bool(), g[0]["tier"]["tier"].as_u64(), g[0]["size"].as_u64()), (250_000_000, Some("flat"), Some(false), Some(2), Some(250_000_000)), "the flat arm: its would-tier is recorded, its size is hm1_size");
    // its fill says the arm
    let sg = c.att(id7, t7.mint, 7011);
    let mut tk7 = t7; let e = tk7.buy(USER, 246_913_580); c.tx_as(7012, 40, sg, Some(USER), vec![e], vec![]);
    let f = c.ev("presend_live_fill").into_iter().find(|f| f["w"] == id7).unwrap();
    assert_eq!((f["hm1"]["tier_arm"].as_str(), f["hm1"]["size"].as_u64(), f["hm1"]["read_class"].as_str(), f["hm1"]["sale_seen"].as_bool()), (Some("flat"), Some(250_000_000), Some("none"), Some(false)), "{}", f["hm1"]);
    let st = c.p.status();
    assert!(st.contains("tier LIVE") && st.contains("A/B on") && st.contains("live skips 1"), "{st}");
    let fin = c.p.q62_finish().unwrap();
    assert_eq!((fin["hm1"]["keys"]["hm1_tier"].as_str(), fin["hm1"]["tier_arms"]["t2"].as_u64(), fin["hm1"]["tier_arms"]["skip_v"].as_u64(), fin["hm1"]["tier_arms"]["flat"].as_u64(), fin["hm1"]["tier_live_skips"].as_u64()), (Some("live"), Some(5), Some(1), Some(1), Some(1)), "{fin}");
    // "hm1_tier" gone from the file: off again, the next window is flat
    live(&mut c, "");
    assert_eq!((hst(&mut c).q.tier, hst(&mut c).q.ab, c.p.fs_map().get("hm1_tier")), (Mode::Off, false, Some(&serde_json::json!("off"))));
    rm(&hf);
}
