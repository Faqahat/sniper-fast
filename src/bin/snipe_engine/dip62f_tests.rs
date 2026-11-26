// ===================================================================================================================
// dip62f tests, the T2 / re-arm half (a child of dip26_tests: its helpers arm T2 and re-arm windows on the probe):
//   "size_t2" / "size_rearm" UP and DOWN ((0, 2] SOL, never above --max-sol), windows armed after the change, the armed window /
//   the open position keep their size; the re-arm positions' own exit (--presend-rearm-exit-slots / -ms, "rearm_exit_slots" /
//   "rearm_exit_ms"); unused = dip62e (nothing of it in the filter state / the records)
// ===================================================================================================================
use super::*;

fn key47(c: &mut Ctx, j: serde_json::Value) { let raw = psctl47::ctl47_parse(j.to_string().as_bytes()).unwrap(); c.p.ctl47_apply(&raw, "test"); c.drain(); }
fn keyx(c: &mut Ctx, b: &[u8]) { c.p.rx62_ctl_apply(ps62f::ctl_parse(b), "test"); c.drain(); }
fn swin(c: &Ctx, w: u64) -> SWin { c.p.sh.wins.lock().unwrap().iter().find(|s| s.id == w).cloned().unwrap() }
/// a T2 window on a fresh token `k`: the whale buys 6 % at s0 + 2 -> (the token, the window)
fn arm_t2(c: &mut Ctx, k: u8, s0: u64) -> (Tk, u64) {
    let mut tk = c.token(k, s0, &[]);
    let e = tk.buy_tok([0xE1u8; 32], pct(6.0)); c.tx(s0 + 2, 5, vec![e], vec![]);
    let w = *c.p.armed.get(&tk.mint).expect("a T2 window");
    assert!(!c.p.rearm_w(w));
    (tk, w)
}
/// a re-arm window on a fresh token `k`: A dumps 7 % at s0 + 5 with B (8 %) left; armed at s0 + 8 -> (the token, the window)
fn arm_re(c: &mut Ctx, k: u8, s0: u64) -> (Tk, u64) {
    let (a, b, x) = ([0xA1u8; 32], [0xB1u8; 32], [0x33u8; 32]);
    let mut tk = c.token(k, s0, &[(a, 7.0), (b, 8.0)]);
    let mut z = c.token(k + 100, s0, &[]);
    for s in s0 + 1..=s0 + 4 { let e = tk.buy(x, S / 10); c.tx(s, 5, vec![e], vec![]); }
    let d = tk.sell_tok(a, pct(7.0));
    c.tx(s0 + 5, 5, vec![d], vec![]);
    clock(c, &mut z, s0 + 6, s0 + 8);
    let w = *c.p.armed.get(&tk.mint).expect("armed at dump + 3");
    assert!(c.p.rearm_w(w));
    (tk, w)
}
fn close(c: &mut Ctx, tk: &Tk, slot: u64, tok: u64) {
    let pid = c.p.pos[&tk.mint].pid;
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(slot), &["S"], tok)), &|_| false);
    c.drain();
}

/// THE RANGE: (0, 2] SOL and never above --max-sol; above the START size is accepted now; refused values keep the old one
#[test]
fn dip62f_size_keys_range_up_and_down() {
    // --max-sol 1.0, start 0.4 / re-arm 0.3
    let mut c = Ctx::new(&["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"]);
    c.drain();
    let st = c.p.f47.start.unwrap();
    assert_eq!((st.size_t2, st.size_rearm, st.size_cap), (400_000_000, Some(300_000_000), 1_000_000_000));
    key47(&mut c, serde_json::json!({"size_t2": 0.6, "size_rearm": 0.8}));
    assert_eq!((c.p.size_t2_47(), c.rearm().cfg.spend), (600_000_000, 800_000_000), "above the start size: accepted");
    let m = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!((m["ok"].as_bool(), m["dip47"]["size_t2"].as_f64(), m["was"]["dip47"]["size_t2"].as_f64(), m["dip47"]["size_rearm"].as_f64(), m["was"]["dip47"]["size_rearm"].as_f64()), (Some(true), Some(0.6), Some(0.4), Some(0.8), Some(0.3)));
    assert!(c.lines.iter().any(|l| l.contains("dip47: size_t2 0.4 -> 0.6, size_rearm 0.3 -> 0.8")), "{:?}", c.lines);
    assert_eq!((c.p.fs_map()["size_t2"].as_f64(), c.p.fs_map()["size_rearm"].as_f64()), (Some(0.6), Some(0.8)));
    // at --max-sol: accepted; above it / 0 / negative / text: refused, the old value stays
    key47(&mut c, serde_json::json!({"size_t2": 1.0, "size_rearm": 1.0}));
    assert_eq!((c.p.size_t2_47(), c.rearm().cfg.spend), (1_000_000_000, 1_000_000_000));
    for bad in [serde_json::json!(1.01), serde_json::json!(2.0), serde_json::json!(0), serde_json::json!(-0.2), serde_json::json!("big")] {
        let n = c.ev("presend_live_ledger_mode").iter().filter(|r| r["ok"] == false).count();
        key47(&mut c, serde_json::json!({"size_t2": bad.clone(), "size_rearm": bad.clone()}));
        assert_eq!((c.p.size_t2_47(), c.rearm().cfg.spend), (1_000_000_000, 1_000_000_000), "{bad}: the old values stay");
        let r: Vec<serde_json::Value> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == false).skip(n).collect();
        assert_eq!((r.len(), r[0]["key"].as_str(), r[0]["kept"].as_f64(), r[1]["key"].as_str()), (2, Some("size_t2"), Some(1.0), Some("size_rearm")), "{r:?}");
    }
    // down still works; absent = the start values
    key47(&mut c, serde_json::json!({"size_t2": 0.1, "size_rearm": 0.05}));
    assert_eq!((c.p.size_t2_47(), c.rearm().cfg.spend), (100_000_000, 50_000_000));
    key47(&mut c, serde_json::json!({}));
    assert_eq!((c.p.size_t2_47(), c.rearm().cfg.spend, c.p.f47.cur.unwrap()), (400_000_000, 300_000_000, st));
    // --max-sol 3: the ceiling is 2 SOL
    let mut c = Ctx::with(Cfg::from_argv(&args(&RE_ON), &arbx::presend::Params::default(), true, 3_000_000_000).unwrap().unwrap());
    assert_eq!(c.p.f47.start.unwrap().size_cap, 2_000_000_000);
    key47(&mut c, serde_json::json!({"size_t2": 2.0, "size_rearm": 2.0}));
    assert_eq!((c.p.size_t2_47(), c.rearm().cfg.spend), (2_000_000_000, 2_000_000_000));
    key47(&mut c, serde_json::json!({"size_t2": 2.1, "size_rearm": 2.5}));
    assert_eq!((c.p.size_t2_47(), c.rearm().cfg.spend), (2_000_000_000, 2_000_000_000), "above 2 SOL refused");
    // without the re-arm its key is refused (dip47), the T2 key applies
    let mut c = Ctx::new(&[]);
    key47(&mut c, serde_json::json!({"size_t2": 0.9, "size_rearm": 0.9}));
    assert_eq!(c.p.size_t2_47(), 900_000_000);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "size_rearm"));
}

/// A RAISED SIZE ON THE PROBE: windows armed after the change take it (the try's spend, min_out, the balance gate's spend); the
/// window armed before keeps its size; a fill is costed / valued at ITS window's size (the kill switch's open cost), also when the
/// key moved again while the position was open; a T2 fill of a non-start size says "spend"
#[test]
fn dip62f_raised_size_applies_to_the_next_arm_only() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let c0 = cfg(&["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"]).unwrap().unwrap();
    let mut c = Ctx::with(c0.clone());
    // armed at the start sizes
    let (mut t1, w1) = arm_t2(&mut c, 1, 1000);
    assert_eq!(swin(&c, w1).spend, 400_000_000);
    key47(&mut c, serde_json::json!({"size_t2": 0.75, "size_rearm": 0.9}));
    assert_eq!((swin(&c, w1).spend, c.p.w_spend(w1)), (400_000_000, 400_000_000), "the armed window keeps its size");
    // w1 (armed at the start size before the key) fills: the start size, no "spend" on its record (dip62e's record)
    let sg = c.attempt(w1, t1.mint, 1002);
    let f = c.fill(&mut t1, sg, 1003, 4, 395_061_728);
    assert_eq!((c.p.pos[&t1.mint].spend, c.p.pos[&t1.mint].buys[0].cost), (400_000_000, 400_000_000 + 5_000 + 200_000 + T22_ATA_RENT));
    assert!(c.ev("presend_live_fill").pop().unwrap().get("spend").is_none());
    close(&mut c, &t1, 1003, f.tok);
    // armed after the raise
    let (mut t2, w2) = arm_t2(&mut c, 2, 1010);
    let s2 = swin(&c, w2);
    assert_eq!((s2.spend, c.p.w_spend(w2), c.ev("presend_live_arm").pop().unwrap()["spend"].as_u64()), (750_000_000, 750_000_000, Some(750_000_000)));
    let (min_out, lim, _) = att_limit(&s2, c0.drop).unwrap();
    assert_eq!(Some((min_out, lim)), pl::limit_min_out(s2.vsol, s2.vtok, 750_000_000, s2.fr, c0.drop).map(|x| (x.0, x.1)), "the limit at the raised size");
    let user = pk("2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE");
    let (ixs, roles) = att_ixs(user, &s2, min_out, &c0, guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 1013), None);
    let bi = &ixs[roles.buy.unwrap() as usize];
    assert_eq!((u64::from_le_bytes(bi.data[8..16].try_into().unwrap()), u64::from_le_bytes(bi.data[16..24].try_into().unwrap())), (750_000_000, min_out), "the buy spends the raised size");
    // the T2 key moves DOWN while w2 is armed: w2 keeps its size; it fills: costed at 0.75 (dip62e booked every T2 fill at the
    // start size), its record says its size, also though the key is 0.2 now
    key47(&mut c, serde_json::json!({"size_t2": 0.2, "size_rearm": 0.9}));
    assert_eq!((swin(&c, w2).spend, c.p.w_spend(w2), c.p.size_t2_47()), (750_000_000, 750_000_000, 200_000_000));
    let sg = c.attempt(w2, t2.mint, 1012);
    let f = c.fill(&mut t2, sg, 1013, 4, 740_740_740);
    assert_eq!((c.p.pos[&t2.mint].spend, c.p.pos[&t2.mint].buys[0].cost), (750_000_000, 750_000_000 + 5_000 + 200_000 + T22_ATA_RENT));
    assert_eq!(ACCT.open_pos.lock().unwrap().get(&t2.mint).copied(), Some(750_000_000 + 5_000 + 200_000 + T22_ATA_RENT), "the kill switch values it at its real cost");
    assert_eq!(c.ev("presend_live_fill").pop().unwrap()["spend"].as_u64(), Some(750_000_000));
    close(&mut c, &t2, 1013, f.tok);
    // a re-arm window armed at the raised re-arm size; the key moves down: it keeps its size, its fill is costed at it
    let (mut tr, wr) = arm_re(&mut c, 3, 1020);
    assert_eq!((swin(&c, wr).spend, c.p.w_spend(wr), c.ev("presend_live_arm").pop().unwrap()["spend"].as_u64()), (900_000_000, 900_000_000, Some(900_000_000)));
    key47(&mut c, serde_json::json!({"size_t2": 0.2, "size_rearm": 0.1}));
    assert_eq!((swin(&c, wr).spend, c.p.w_spend(wr), c.rearm().cfg.spend), (900_000_000, 900_000_000, 100_000_000));
    let sg = c.attempt(wr, tr.mint, 1029);
    let f = c.fill(&mut tr, sg, 1030, 4, 888_888_888);
    assert_eq!((c.p.pos[&tr.mint].spend, c.p.pos[&tr.mint].buys[0].cost, c.ev("presend_live_fill").pop().unwrap()["spend"].as_u64()), (900_000_000, 900_000_000 + 5_000 + 200_000 + T22_ATA_RENT, Some(900_000_000)));
    close(&mut c, &tr, 1030, f.tok);
    // armed after the lowering: 0.2
    let (_t4, w4) = arm_t2(&mut c, 4, 1040);
    assert_eq!((swin(&c, w4).spend, c.p.w_spend(w4)), (200_000_000, 200_000_000));
}

/// UNUSED = dip62e: no key, no flag -> nothing of dip62f in the filter state, the records, the status line, run_end; no per-window size
#[test]
fn dip62f_unused_is_dip62e() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&RE_ON);
    c.drain();
    let (mut tk, w) = arm_re(&mut c, 1, 1000);
    let (_t2, _w2) = arm_t2(&mut c, 2, 1010);
    key47(&mut c, serde_json::json!({}));
    keyx(&mut c, b"{}");
    let sg = c.attempt(w, tk.mint, 1012);
    let f = c.fill(&mut tk, sg, 1013, 4, 395_061_728);
    c.tick(1015);
    let ex = c.ev("presend_live_exit").pop().unwrap();
    assert_eq!((ex["why"].as_str(), ex.get("rearm_exit").is_none()), (Some("time-limit"), true), "the run's slot timer (2), as dip62e");
    close(&mut c, &tk, 1015, f.tok);
    let fs = c.p.fs_map();
    assert!(fs.get("dip62f").is_none() && fs.get("predl7_size").is_none(), "{fs:?}");
    assert!(c.p.f47.ws.is_empty() && c.p.d62f.px.is_empty() && !c.p.d62f.show && c.p.rx62_finish().is_none() && c.p.rx62_status().is_empty());
    assert!(c.recs.iter().all(|r| r.get("dip62f").is_none() && r["ev"] != "presend_live_rearm_exit_start"), "no dip62f record");
    assert!(c.lines.iter().all(|l| !l.contains("dip62f") && !l.contains("DIP62F")));
    assert!(c.p.next_exit_in().is_none(), "no ms timer anywhere: no wake-up");
}

/// THE RE-ARM EXIT, the flags and the keys' ranges (pure)
#[test]
fn dip62f_rearm_exit_flags_and_parse() {
    let c0 = cfg(&["--presend-live-rearm", "on", "--presend-rearm-exit-slots", "5", "--presend-rearm-exit-ms", "900"]).unwrap().unwrap();
    assert_eq!(c0.rx62, ps62f::Rx { slots: Some(5), ms: Some(900) });
    assert_eq!(cfg(&RE_ON).unwrap().unwrap().rx62, ps62f::Rx::default());
    for (f, v) in [("--presend-rearm-exit-slots", "0"), ("--presend-rearm-exit-slots", "65"), ("--presend-rearm-exit-slots", "x"), ("--presend-rearm-exit-ms", "24"), ("--presend-rearm-exit-ms", "60001")] {
        assert!(cfg(&["--presend-live-rearm", "on", f, v]).unwrap_err().to_string().contains("refused"), "{f} {v}");
    }
    assert!(cfg(&["--presend-rearm-exit-slots", "3"]).unwrap_err().to_string().contains("needs --presend-live-rearm on"));
    for f in D62FFLAGS { assert!(src_flags("\"").contains(f), "{f} unknown to check_flags"); }
    use ps55_mh1::Kv;
    assert_eq!(ps62f::ctl_parse(br#"{"whale": "live"}"#).unwrap().kv, [Kv::Absent, Kv::Absent]);
    assert_eq!(ps62f::ctl_parse(br#"{"rearm_exit_slots": 1, "rearm_exit_ms": 60000}"#).unwrap().kv, [Kv::Val(1), Kv::Val(60_000)]);
    assert_eq!(ps62f::ctl_parse(br#"{"rearm_exit_slots": 64, "rearm_exit_ms": 25}"#).unwrap().kv, [Kv::Val(64), Kv::Val(25)]);
    let c = ps62f::ctl_parse(br#"{"rearm_exit_slots": 0, "rearm_exit_ms": 24.5}"#).unwrap();
    assert_eq!((c.kv, c.errs.len()), ([Kv::Bad, Kv::Bad], 2));
    assert_eq!(ps62f::ctl_parse(br#"{"rearm_exit_slots": "4", "rearm_exit_ms": 70000}"#).unwrap().kv, [Kv::Bad, Kv::Bad]);
    assert_eq!(ps62f::ctl_parse(br#"{"rearm_exit_slots": null}"#).unwrap().kv, [Kv::Absent, Kv::Absent]);
    assert!(ps62f::ctl_parse(b"{not json").is_err());
}

/// THE RE-ARM SLOT TIMER: a re-arm position sells at fill slot + its own N (the run's 2 for T2); a key change applies to positions
/// FILLED after it (the open one keeps its exit); absent = the start flag; refused values keep the old one
#[test]
fn dip62f_rearm_exit_slots_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&["--presend-live-rearm", "on", "--presend-rearm-exit-slots", "5"]);
    c.drain();
    let s = c.ev("presend_live_rearm_exit_start");
    assert_eq!((s.len(), s[0]["values"]["rearm_exit_slots"].as_u64(), s[0]["values"]["rearm_exit_ms"].is_null(), s[0]["run"]["exit_slots"].as_u64()), (1, Some(5), true, Some(2)));
    assert_eq!(c.p.fs_map()["dip62f"]["rearm_exit_slots"].as_u64(), Some(5));
    let (mut tk, w) = arm_re(&mut c, 1, 1000);
    let sg = c.attempt(w, tk.mint, 1009);
    let f = c.fill(&mut tk, sg, 1010, 4, 395_061_728);
    let pid = c.p.pos[&tk.mint].pid;
    assert_eq!((c.p.rx62_exit(pid), c.p.exit47(pid).1, c.p.exit47(pid).2), (Some((5, 0)), c.p.cfg.tp, c.p.cfg.sl), "its own slot timer, no ms timer; TP / SL the run's");
    assert!(c.p.rx62_wall(pid).unwrap() >= c.p.wall43(), "the wall-clock backstop never under the run's");
    // the key moves to 1 while it is open: this position keeps 5
    keyx(&mut c, br#"{"rearm_exit_slots": 1}"#);
    let m: Vec<serde_json::Value> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r.get("dip62f").is_some()).collect();
    assert_eq!((m.len(), m[0]["ok"].as_bool(), m[0]["dip62f"]["rearm_exit_slots"].as_u64(), m[0]["was"]["dip62f"]["rearm_exit_slots"].as_u64()), (1, Some(true), Some(1), Some(5)), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("dip62f: rearm_exit_slots 5 -> 1")), "{:?}", c.lines);
    for s in 1011..=1014 { c.tick(s); }
    assert!(c.ev("presend_live_exit").is_empty(), "held past the run's 2 slots and the new key's 1: its own 5");
    c.tick(1015);
    let ex = c.ev("presend_live_exit").pop().unwrap();
    assert_eq!((ex["kind"].as_str(), ex["why"].as_str(), ex["slots_held"].as_i64(), ex["rearm_exit"]["rearm_exit_slots"].as_u64(), ex["rearm_exit"]["rearm_exit_ms"].is_null()), (Some("rearm"), Some("time-limit"), Some(5), Some(5), true), "{ex}");
    close(&mut c, &tk, 1015, f.tok);
    // a re-arm position filled after the change: 1 slot
    let (mut t2, w2) = arm_re(&mut c, 2, 1020);
    let sg = c.attempt(w2, t2.mint, 1029);
    let f2 = c.fill(&mut t2, sg, 1030, 4, 395_061_728);
    c.tick(1030);
    assert_eq!(c.ev("presend_live_exit").len(), 1, "not in its fill slot");
    c.tick(1031);
    let ex = c.ev("presend_live_exit").pop().unwrap();
    assert_eq!((ex["why"].as_str(), ex["slots_held"].as_i64(), ex["rearm_exit"]["rearm_exit_slots"].as_u64()), (Some("time-limit"), Some(1), Some(1)));
    close(&mut c, &t2, 1031, f2.tok);
    // a T2 position in the same run: the run's 2 slots, no "rearm_exit"
    let (mut t3, w3) = arm_t2(&mut c, 3, 1040);
    let sg = c.attempt(w3, t3.mint, 1042);
    let f3 = c.fill(&mut t3, sg, 1043, 4, 395_061_728);
    let p3 = c.p.pos[&t3.mint].pid;
    assert_eq!(c.p.rx62_exit(p3), None);
    c.tick(1044);
    assert_eq!(c.ev("presend_live_exit").len(), 2);
    c.tick(1045);
    let ex = c.ev("presend_live_exit").pop().unwrap();
    assert_eq!((ex["why"].as_str(), ex["slots_held"].as_i64(), ex.get("rearm_exit").is_none(), ex.get("kind").is_none()), (Some("time-limit"), Some(2), true, true));
    close(&mut c, &t3, 1045, f3.tok);
    // refused: the old value stays; absent: the start flag again
    keyx(&mut c, br#"{"rearm_exit_slots": 65, "rearm_exit_ms": 10}"#);
    assert_eq!((c.p.d62f.cur, c.p.d62f.ctl_errors), (ps62f::Rx { slots: Some(1), ms: None }, 2));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "rearm_exit_slots" && r["dip62f"] == true));
    keyx(&mut c, b"{}");
    assert_eq!(c.p.d62f.cur, ps62f::Rx { slots: Some(5), ms: None });
    assert!(c.p.rx62_status().contains("re-arm exit slots 5 ms -"), "{}", c.p.rx62_status());
    assert_eq!(c.p.rx62_finish().unwrap()["rearm_exit"]["values"]["rearm_exit_slots"].as_u64(), Some(5));
    // the keys without the re-arm: refused
    let mut c = Ctx::new(&[]);
    keyx(&mut c, br#"{"rearm_exit_slots": 3}"#);
    assert_eq!((c.p.d62f.cur, c.p.d62f.ctl_errors, c.p.d62f.show), (ps62f::Rx::default(), 1, false));
}

/// THE RE-ARM MS TIMER by hot key, in a run WITHOUT the run's ms timer: the first of the two fires ("time-ms" before the slot
/// timer); the exact-exit wake-up follows it; T2 positions have no ms timer (the run's is off); TP still fires first when it is due
#[test]
fn dip62f_rearm_exit_ms_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.25"]);
    c.drain();
    assert_eq!(c.p.cfg.exit_ms, 0);
    keyx(&mut c, br#"{"rearm_exit_slots": 40, "rearm_exit_ms": 60}"#);
    assert_eq!((c.p.d62f.cur, c.p.d62f.show), (ps62f::Rx { slots: Some(40), ms: Some(60) }, true));
    assert_eq!(c.p.fs_map()["dip62f"], serde_json::json!({"rearm_exit_slots": 40, "rearm_exit_ms": 60}));
    assert!(c.p.next_exit_in().is_none(), "no position yet");
    let (mut tk, w) = arm_re(&mut c, 1, 1000);
    let sg = c.attempt(w, tk.mint, 1009);
    let f = c.fill(&mut tk, sg, 1010, 4, 246_913_580);
    let pid = c.p.pos[&tk.mint].pid;
    assert_eq!(c.p.rx62_exit(pid), Some((40, 60)));
    let wait = c.p.next_exit_in().expect("the wake-up follows the re-arm position's own ms timer");
    assert!(wait <= Duration::from_millis(60), "{wait:?}");
    c.tick(1010);
    assert!(c.ev("presend_live_exit").is_empty(), "not yet 60 ms");
    std::thread::sleep(Duration::from_millis(70));
    assert_eq!(c.p.next_exit_in(), Some(Duration::ZERO));
    c.tick(1010);
    let ex = c.ev("presend_live_exit").pop().unwrap();
    assert_eq!((ex["kind"].as_str(), ex["why"].as_str(), ex["slots_held"].as_i64(), ex["rearm_exit"]["rearm_exit_ms"].as_u64()), (Some("rearm"), Some("time-ms"), Some(0), Some(60)), "{ex}");
    assert!(c.p.next_exit_in().is_none(), "its exit is decided: no spin");
    close(&mut c, &tk, 1010, f.tok);
    // the slot timer first when it is the earlier one: slots 1, ms 60000
    keyx(&mut c, br#"{"rearm_exit_slots": 1, "rearm_exit_ms": 60000}"#);
    let (mut t2, w2) = arm_re(&mut c, 2, 1020);
    let sg = c.attempt(w2, t2.mint, 1029);
    let f2 = c.fill(&mut t2, sg, 1030, 4, 246_913_580);
    c.tick(1031);
    assert_eq!(c.ev("presend_live_exit").pop().unwrap()["why"].as_str(), Some("time-limit"));
    close(&mut c, &t2, 1031, f2.tok);
    // TP unchanged: a +25 % move sells a re-arm position at once, whatever its timers
    keyx(&mut c, br#"{"rearm_exit_slots": 40, "rearm_exit_ms": 60000}"#);
    let (mut t3, w3) = arm_re(&mut c, 3, 1040);
    let sg = c.attempt(w3, t3.mint, 1049);
    let f3 = c.fill(&mut t3, sg, 1050, 4, 246_913_580);
    let e = t3.buy([0x44; 32], 8 * S); c.tx(1050, 9, vec![e], vec![]);
    assert_eq!(c.ev("presend_live_exit").pop().unwrap()["why"].as_str(), Some("take-profit"));
    close(&mut c, &t3, 1050, f3.tok);
    // a T2 position: no ms timer (the run's is off), the run's slot timer
    let (mut t4, w4) = arm_t2(&mut c, 4, 1060);
    let sg = c.attempt(w4, t4.mint, 1062);
    let _f4 = c.fill(&mut t4, sg, 1063, 4, 395_061_728);
    assert!(c.p.next_exit_in().is_none());
    c.tick(1065);
    assert_eq!(c.ev("presend_live_exit").pop().unwrap()["why"].as_str(), Some("time-limit"));
}
