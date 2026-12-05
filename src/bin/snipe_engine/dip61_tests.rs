// ===================================================================================================================
// dip61 tests: BT try timing (gap / lead), BT deadline + 1, per-kind tries (bt1_k / bt2_k / rearm_k), per-kind CU price
// (bt_cu_price / rearm_cu_price), the slot+1 shadow (ps61.rs). A child of dip57_tests (its helpers: Ctx, Tk, the flags); the
// re-arm window's k on the probe is in dip61_rearm_tests.rs (a child of dip26_tests).
//   the flags and the hot keys; the burst rule and the lead rule (pure); the shadow's verdict and counts (pure); the re-arm
//   CU price cell (pure); on the probe: the default (deadline = the armed slot, the shadow on the landing records), deadline + 1
//   (a fill one slot later: its state, its limit, the crossing sell it landed behind, the exit timer from the real fill slot, the
//   window's quiet slot), the hot keys; the sender thread, dry: a burst per armed slot, the deadline, the CU prices, the lead;
//   nothing set = dip60's records
// ===================================================================================================================
use super::*;
use super::ps61::{self, Due, PaceSt, V61};

const MS: u64 = 1_000_000;

/// THE FLAGS: off by default; ranges; the BT ones need a kind, the re-arm ones the re-arm, all of them --presend-live; known to
/// the start-up flag check. THE HOT KEYS: parse, ranges, absent = the start value, bad = the old value; the other readers of the
/// control file take them
#[test]
fn dip61_flags_and_keys() {
    let c0 = cfg(&[]).unwrap().unwrap();
    assert_eq!((c0.d61, c0.bt.t61), (V61::default(), V61::default()), "default = dip60");
    assert!(!c0.d61.bt_set() && !c0.d61.rearm_set());
    let c = cfg(&log_flags("d61flags", &["--presend-live-bt-gap-ms", "18", "--presend-live-bt-lead-ms", "25", "--presend-live-bt-deadline-slots", "1", "--presend-live-bt1-k", "3", "--presend-live-bt2-k", "7"])).unwrap().unwrap();
    assert_eq!(c.d61, V61 { gap_ms: 18, lead_ms: 25, dl: 1, k: [Some(3), Some(7)], bt_cu: None, rearm_k: None, rearm_cu: None });
    assert_eq!((c.bt.t61, c.d61.k_of(0, 5), c.d61.k_of(1, 5), V61::default().k_of(1, 5), c.d61.bt_set()), (c.d61, 3, 7, 5, true));
    // the dip57 CU price flag is the start value of "bt_cu_price"
    let c = cfg(&live_flags("d61flags2", &["--presend-live-bt-cu-price-micro", "20000"])).unwrap().unwrap();
    assert_eq!((c.d61.bt_cu, c.bt.cu_price, c.d61.bt_set()), (Some(20_000), Some(20_000), false));
    // the re-arm's
    let c = cfg(&["--presend-live-rearm", "on", "--presend-rearm-k", "8", "--presend-rearm-cu-price-micro", "20000"]).unwrap().unwrap();
    assert_eq!((c.d61.rearm_k, c.d61.rearm_cu, c.d61.rearm_set(), c.k), (Some(8), Some(20_000), true, 4));
    // zeros = not given
    let c = cfg(&log_flags("d61flags3", &["--presend-live-bt-gap-ms", "0", "--presend-live-bt-lead-ms", "0", "--presend-live-bt-deadline-slots", "0", "--presend-live-bt1-k", "0", "--presend-live-bt2-k", "0"])).unwrap().unwrap();
    assert_eq!(c.d61, V61::default());
    for (f, v) in [("--presend-live-bt-gap-ms", "201"), ("--presend-live-bt-gap-ms", "x"), ("--presend-live-bt-gap-ms", "1.5"), ("--presend-live-bt-lead-ms", "101"), ("--presend-live-bt-deadline-slots", "2"),
        ("--presend-live-bt1-k", "21"), ("--presend-live-bt2-k", "-1")] {
        assert!(cfg(&log_flags("d61bad", &[f, v])).is_err(), "{f} {v} must be refused");
    }
    for (f, v) in [("--presend-rearm-k", "21"), ("--presend-rearm-cu-price-micro", "1000001"), ("--presend-rearm-cu-price-micro", "x")] {
        assert!(cfg(&["--presend-live-rearm", "on", f, v]).is_err(), "{f} {v} must be refused");
    }
    assert!(cfg(&log_flags("d61nv", &["--presend-live-bt-gap-ms"])).is_err(), "needs a value");
    assert!(cfg(&["--presend-live-bt-gap-ms", "18"]).unwrap_err().to_string().contains("needs --presend-live-bt1 on or --presend-live-bt2 on"));
    assert!(cfg(&["--presend-live-bt2-k", "3"]).unwrap_err().to_string().contains("needs --presend-live-bt1 on or --presend-live-bt2 on"));
    assert!(cfg(&["--presend-rearm-k", "8"]).unwrap_err().to_string().contains("needs --presend-live-rearm on"));
    assert!(cfg(&["--presend-rearm-cu-price-micro", "5000"]).unwrap_err().to_string().contains("needs --presend-live-rearm on"));
    let no_live: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live-bt-deadline-slots", "1"].iter().map(|s| s.to_string()).collect();
    assert!(Cfg::from_argv(&no_live, &arbx::presend::Params::default(), true, S).unwrap_err().to_string().contains("needs --presend-live"));
    let f = toy("d61known");
    assert!(check_flags(&args(&["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", &f, "--presend-live-bt-gap-ms", "18", "--presend-live-bt-lead-ms", "20", "--presend-live-bt-deadline-slots", "1",
        "--presend-live-bt1-k", "3", "--presend-live-bt2-k", "3", "--presend-live-rearm", "on", "--presend-rearm-k", "8", "--presend-rearm-cu-price-micro", "20000"])).is_ok());
    for f in D61FLAGS { assert!(src_flags("\"").contains(f), "{f} unknown to check_flags"); }

    // THE HOT KEYS
    let p = |b: &[u8]| ps61::ctl_parse(b).unwrap();
    let c = p(br#"{"bt_gap_ms": 18, "bt_lead_ms": 30, "bt_deadline_slots": 1, "bt1_k": 3, "bt2_k": 0, "bt_cu_price": 0, "rearm_k": 8, "rearm_cu_price": 20000}"#);
    assert_eq!((c.kv, c.errs.len()), ([Kv::Val(Some(18)), Kv::Val(Some(30)), Kv::Val(Some(1)), Kv::Val(Some(3)), Kv::Val(None), Kv::Val(Some(0)), Kv::Val(Some(8)), Kv::Val(Some(20_000))], 0), "a k of 0 = the common k; a CU price of 0 is a price");
    let c = p(br#"{"bt_gap_ms": 201, "bt_lead_ms": "30", "bt_deadline_slots": 2, "bt1_k": 2.5, "bt2_k": null, "rearm_k": 21, "rearm_cu_price": -1, "bt_k": 5, "bt2": "live"}"#);
    assert_eq!((c.kv, c.errs.len()), ([Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Absent, Kv::Absent, Kv::Bad, Kv::Bad], 6));
    assert!(c.errs.iter().any(|e| e.0 == "bt_deadline_slots" && e.1.contains("0..1")) && c.errs.iter().any(|e| e.0 == "bt_gap_ms" && e.1.contains("0..200")), "{:?}", c.errs);
    assert!(ps61::ctl_parse(b"[1]").is_err() && ps61::ctl_parse(b"{").is_err());
    assert_eq!(p(b"{}").kv, [Kv::Absent; 8]);
    // absent = the start flag's value, bad = the value in force, a value = itself
    let start = V61 { gap_ms: 18, dl: 1, k: [Some(3), None], rearm_k: Some(8), ..V61::default() };
    let cur = V61 { gap_ms: 25, lead_ms: 10, dl: 0, k: [None, Some(4)], bt_cu: Some(9_000), rearm_k: Some(6), rearm_cu: Some(5_000) };
    assert_eq!(ps61::resolve(&p(b"{}"), &start, &cur), start);
    assert_eq!(ps61::resolve(&p(br#"{"bt_gap_ms": 999, "bt_lead_ms": 5, "bt2_k": 2, "rearm_cu_price": 0}"#), &start, &cur), V61 { gap_ms: 25, lead_ms: 5, dl: 1, k: [Some(3), Some(2)], bt_cu: None, rearm_k: Some(8), rearm_cu: Some(0) });
    // the record form
    let j = start.json();
    assert_eq!((j["bt_gap_ms"].as_u64(), j["bt1_k"].as_u64(), j["bt2_k"].is_null(), j["bt_cu_price"].is_null(), j["rearm_k"].as_u64()), (Some(18), Some(3), true, true, Some(8)));
    // the other readers of the same control file take the keys without an error
    let k = br#"{"bt_gap_ms": 18, "bt_lead_ms": 30, "bt_deadline_slots": 1, "bt1_k": 3, "bt2_k": 3, "bt_cu_price": 5000, "rearm_k": 8, "rearm_cu_price": 20000, "bt1": "live"}"#;
    assert!(psctl47::ctl47_parse(k).is_ok() && ps53_mh1::ctl_parse(k) == Ok(None) && ps56_wf1::ctl_parse(k) == Ok(None) && ps55_mh1::ctl_parse(k, S, 20).unwrap().errs.is_empty()
        && ps52_predl7::ctl_parse(k) == Ok(None) && ps58_pd7grp::ctl_parse(k) == Ok(None) && ctl_parse(k, S, 80).unwrap().errs.is_empty());
}

/// THE BURST RULE (gap mode): at most k tries per armed slot, the first the moment the stale-reference guard is open, the next ones
/// gap apart; a new slot / a new state starts a new burst; a wait at the guard burns no try and is said once; a late pass does not
/// burst to catch up
#[test]
fn dip61_burst_rule() {
    let (gap, t0) = (18 * MS, 1_000 * MS);
    let mut st = PaceSt::default();
    // slot 100, state 99, k 5: tries at 0, 18, 36, 54, 72 ms; nothing between; nothing after the fifth
    let mut sent = Vec::new();
    for step in 0..400u64 { let now = t0 + step * MS / 2; if ps61::slot_due(&mut st, 99, 100, now, gap, 5, true) == Due::Yes { sent.push(now - t0); } }
    assert_eq!(sent, vec![0, 18 * MS, 36 * MS, 54 * MS, 72 * MS], "5 tries, 18 ms apart, then silence for the rest of the slot");
    assert_eq!(st.n, 5);
    // the next armed slot: a new burst, held while the executed feed is not there (said once), then at once
    assert_eq!(ps61::slot_due(&mut st, 99, 101, t0 + 213 * MS, gap, 5, false), Due::RefWait);
    for i in 1..40 { assert_eq!(ps61::slot_due(&mut st, 99, 101, t0 + (213 + i) * MS, gap, 5, false), Due::No, "the wait is counted once and burns no try"); }
    assert_eq!((st.n, ps61::slot_due(&mut st, 99, 101, t0 + 260 * MS, gap, 5, true)), (0, Due::Yes));
    assert_eq!(ps61::slot_due(&mut st, 99, 101, t0 + 270 * MS, gap, 5, true), Due::No, "10 ms after the first: not yet");
    assert_eq!(ps61::slot_due(&mut st, 99, 101, t0 + 278 * MS, gap, 5, true), Due::Yes, "18 ms after the first");
    // a pass that comes late (60 ms): one try, the next one a gap after it (no burst to catch up)
    assert_eq!(ps61::slot_due(&mut st, 99, 101, t0 + 338 * MS, gap, 5, true), Due::Yes);
    assert_eq!(ps61::slot_due(&mut st, 99, 101, t0 + 339 * MS, gap, 5, true), Due::No);
    assert_eq!(ps61::slot_due(&mut st, 99, 101, t0 + 356 * MS, gap, 5, true), Due::Yes);
    assert_eq!(st.n, 4);
    // the window moved on to a new state in the same slot: a new burst
    assert_eq!((ps61::slot_due(&mut st, 100, 101, t0 + 357 * MS, gap, 5, true), st.n, st.state), (Due::Yes, 1, 100));
    // k 1: one try a slot; k 0 is read as 1
    let mut s1 = PaceSt::default();
    assert_eq!((ps61::slot_due(&mut s1, 1, 7, t0, gap, 1, true), ps61::slot_due(&mut s1, 1, 7, t0 + 100 * MS, gap, 1, true), ps61::slot_due(&mut s1, 1, 8, t0 + 101 * MS, gap, 0, true), ps61::slot_due(&mut s1, 1, 8, t0 + 300 * MS, gap, 0, true)),
        (Due::Yes, Due::No, Due::Yes, Due::No));
    // the sender's map: per window, the try's number in its slot
    let mut sp = ps61::SendPace::default();
    assert_eq!((sp.due(7, 99, 100, t0, gap, 3, true), sp.i(7), sp.due(8, 99, 100, t0, gap, 3, true), sp.due(7, 99, 100, t0 + gap, gap, 3, true), sp.i(7), sp.i(8), sp.i(9)), (Due::Yes, 1, Due::Yes, Due::Yes, 2, 1, 0));
}

/// THE LEAD RULE: off at 0; only for the slot right after the one the executed feed is in; from lead ms before (the feed's entry
/// into that slot + one slot length)
#[test]
fn dip61_lead_rule() {
    let (slot_ns, t_in) = (213 * MS, 5_000 * MS);
    // the executed feed entered slot 100 at t_in; our clock is in 101: its entry there is expected at t_in + 213 ms
    assert!(!ps61::lead_open(0, 100, t_in, 101, t_in + 212 * MS, slot_ns), "lead 0 = never (dip60)");
    assert!(!ps61::lead_open(30 * MS, 100, t_in, 101, t_in + 182 * MS, slot_ns), "31 ms before: not yet");
    assert!(ps61::lead_open(30 * MS, 100, t_in, 101, t_in + 183 * MS, slot_ns), "30 ms before: open");
    assert!(ps61::lead_open(30 * MS, 100, t_in, 101, t_in + 400 * MS, slot_ns), "and from then on (the feed is late)");
    assert!(!ps61::lead_open(30 * MS, 99, t_in, 101, t_in + 400 * MS, slot_ns), "two slots behind: never");
    assert!(!ps61::lead_open(30 * MS, 100, 0, 101, t_in + 400 * MS, slot_ns), "no entry time yet: never");
    // the shared cell: the values the sender reads; the kind's k falls back to bt_k
    let sh = ps61::Sh61::new(&V61 { gap_ms: 18, lead_ms: 30, dl: 1, k: [None, Some(3)], bt_cu: Some(7_000), ..V61::default() }, 5);
    assert_eq!((sh.gap_ns(), sh.lead_ns(), sh.dl(), sh.k(0), sh.k(1), sh.cu()), (18 * MS, 30 * MS, 1, 5, 3, Some(7_000)));
    sh.set_bt_k(9);
    assert_eq!((sh.k(0), sh.k(1)), (9, 3));
    sh.exec_t.store(t_in, Ordering::Relaxed);
    assert!(sh.lead_open(100, 101, t_in + 190 * MS, slot_ns) && !sh.lead_open(100, 101, t_in + 100 * MS, slot_ns));
    sh.store(&V61::default());
    assert_eq!((sh.gap_ns(), sh.lead_ns(), sh.dl(), sh.k(1), sh.cu()), (0, 0, 0, 9, None));
    assert!(!sh.lead_open(100, 101, t_in + 400 * MS, slot_ns));
    // BtSh: nothing set = the dip57 fee (the flag's CU price, else the run's); the hot cell over it
    let bs = BtSh::new(&BtCfg { on: [true, true], allow: true, cu_price: Some(4_000), ..BtCfg::off() });
    assert_eq!((bs.fee(110_000, 1_000, None, None), bs.t61.k(0), bs.t61.dl()), ((110_000, 4_000, None), 5, 0));
    bs.t61.store(&V61 { bt_cu: Some(50_000), ..V61::default() });
    assert_eq!(bs.fee(110_000, 1_000, None, None).1, 50_000);
    bs.t61.store(&V61::default());
    assert_eq!(bs.fee(110_000, 1_000, None, None).1, 1_000, "not set: the run's");
}

/// THE SLOT+1 SHADOW (pure): late = landing slot - the slot it was signed for; met = late <= 1; a try that died at a one-slot
/// deadline exactly one slot late gets would_fill from the curve just before its position; the counts
#[test]
fn dip61_shadow_verdict_and_counts() {
    let (v, t) = (35 * S, (b1::K_STD / (35.0 * S as f64)) as u64);
    let (min_out, _, _) = pl::limit_min_out(v, t, 350_000_000, 0.0125, b1::DROP_PRICE).unwrap();
    // on time (filled or failed at the limit): nothing to judge
    let j = ps61::dl1(100, 100, 100, "6042", None, 350_000_000, 0.0125, min_out, false);
    assert_eq!((j["late"].as_i64(), j["met"].as_bool(), j.get("would_fill").is_none(), j.get("dl").is_none()), (Some(0), Some(true), true, true));
    // one slot late at the deadline, the curve at 33 SOL (<= 0.96 x 35): the buy would have passed its limit
    let v2 = 33 * S;
    let t2 = (b1::K_STD / v2 as f64) as u64;
    let j = ps61::dl1(100, 100, 101, "deadline", Some((v2, t2)), 350_000_000, 0.0125, min_out, false);
    assert_eq!((j["late"].as_i64(), j["met"].as_bool(), j["would_fill"].as_bool(), j["vsol_pre"].as_u64(), j["moot"].as_bool()), (Some(1), Some(true), Some(true), Some(v2), Some(false)));
    assert_eq!(j["tokens"].as_u64(), Some(pl::buy_out(v2, t2, 350_000_000, 0.0125)));
    // the curve still at the close: it would not
    let j0 = ps61::dl1(100, 100, 101, "deadline", Some((v, t)), 350_000_000, 0.0125, min_out, false);
    assert_eq!(j0["would_fill"].as_bool(), Some(false));
    // just under / just over the limit state (0.96 x the close)
    let at = |f: f64| { let vl = (v as f64 * f) as u64; ps61::dl1(100, 100, 101, "deadline", Some((vl, (b1::K_STD / vl as f64) as u64)), 350_000_000, 0.0125, min_out, false)["would_fill"].as_bool() };
    assert_eq!((at(0.9599), at(0.9601)), (Some(true), Some(false)));
    // not on the tape: unknown; two slots late: no verdict (slot + 1 would not have saved it); the window already filled: moot
    let ju = ps61::dl1(100, 100, 101, "deadline", None, 350_000_000, 0.0125, min_out, false);
    assert!(ju["would_fill"].is_null() && ju.get("would_fill").is_some());
    let j2 = ps61::dl1(100, 100, 102, "deadline", Some((v2, t2)), 350_000_000, 0.0125, min_out, false);
    assert_eq!((j2["late"].as_i64(), j2["met"].as_bool(), j2.get("would_fill").is_none()), (Some(2), Some(false), true));
    let jm = ps61::dl1(100, 100, 101, "deadline", Some((v2, t2)), 350_000_000, 0.0125, min_out, true);
    assert_eq!((jm["would_fill"].as_bool(), jm["moot"].as_bool()), (Some(true), Some(true)));
    // a try that already carried slot + 1: "dl": 1, no verdict (it was really tried)
    let j1 = ps61::dl1(100, 101, 101, "6042", Some((v, t)), 350_000_000, 0.0125, min_out, false);
    assert_eq!((j1["dl"].as_u64(), j1["late"].as_i64(), j1.get("would_fill").is_none()), (Some(1), Some(1), true));
    // the counts
    let mut c = ps61::Dl1::default();
    assert!(!c.add(&ps61::dl1(100, 100, 100, "ok", None, 1, 0.0, 1, false), true));
    assert!(c.add(&j, true), "a would-fill, the window's first");
    assert!(c.add(&j, false));
    assert!(!c.add(&j0, true) && !c.add(&ju, true) && !c.add(&j2, true) && !c.add(&jm, true));
    assert_eq!(c, ps61::Dl1 { landed: 7, on_time: 1, late1: 5, later: 1, would_fill: 2, would_fill_windows: 1, would_no: 2, unknown: 1 });
    assert_eq!((c.json()["late1"].as_u64(), c.json()["would_fill_windows"].as_u64()), (Some(5), Some(1)));
}

/// THE RE-ARM CU PRICE CELL: 0 = not set (the price, the fee A/B's view untouched); price + 1 otherwise; never a window that is not
/// a re-arm's
#[test]
fn dip61_rearm_fee_cell() {
    let cell = AtomicU64::new(0);
    let fa = psfeeab::AttFee { arm: 1, grp: 0, b: true, cu_limit: 110_000, cu_price: 50_000 };
    assert_eq!(ps61::rearm_fee(&cell, true, 1_000, None), (1_000, None, false));
    assert_eq!(ps61::rearm_fee(&cell, true, 50_000, Some(fa)).0, 50_000);
    cell.store(20_001, Ordering::Relaxed);
    assert_eq!(ps61::rearm_fee(&cell, true, 1_000, None), (20_000, None, true));
    assert_eq!(ps61::rearm_fee(&cell, false, 1_000, None), (1_000, None, false), "a T2 window's try: never");
    let (p, f, over) = ps61::rearm_fee(&cell, true, 50_000, Some(fa));
    assert_eq!((p, f.map(|x| (x.cu_price, x.cu_limit, x.arm)), over), (20_000, Some((20_000, 110_000, 1)), true), "over the tier's / the fee arm's price; its failed fee follows the signed price");
    cell.store(1, Ordering::Relaxed);
    assert_eq!(ps61::rearm_fee(&cell, true, 1_000, None), (0, None, true), "a price of 0 is a price");
}

/// a try of window `id` registered as the sender does: signed in `slot`, its deadline `slot + dl`
fn att_dl(c: &mut Ctx, id: u64, m: Pk, slot: u64, n: u32, dl: u64) -> [u8; 64] {
    let sw = c.swin(id).expect("armed");
    let b = sw.bt.clone().expect("a BT window");
    let (min_out, lim, _) = pl::limit_min_out(b.rf.0, b.rf.1, b.size, b.fr, b1::DROP_PRICE).unwrap();
    let mut sg = c.sig(); sg[9] = 0xA7;
    c.atx.send(Att { sp: None, w: id, n, mint: m, sig: sg, tag: pl::PS_TAG | 0x61, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + dl, lim, min_out,
        p_sign: b.rf.0 as f64 / b.rf.1 as f64, sign_pos: sw.pos, t_send: c.t0 + slot * 400_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: None }, tip: 0, wst: "written",
        ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: b.size, fr: sw.fr, sv: sw.vsol, st: sw.vtok, min: min_out, ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
    c.p.drain_atts();
    c.pump();
    sg
}
fn key61(c: &mut Ctx, b: &[u8]) { c.p.d61_ctl_apply(ps61::ctl_parse(b), "test"); c.pump(); }
fn lands(c: &Ctx, w: u64) -> Vec<serde_json::Value> { c.ev("presend_attempt_land").into_iter().filter(|r| r["w"] == w).collect() }

/// ON THE PROBE, NOTHING SET (= dip60): a try signed for slot n dies at its deadline in n + 1; its landing record carries the
/// shadow (would it have filled at its position), the counts go to the status line, the dl1 record and run_end; no dip61 record,
/// line, arm field or filter-state key
#[test]
fn dip61_default_shadow_on_the_probe() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&live_flags("d61shadow", &[]));
    c.key(br#"{"bt2": "live"}"#);
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    assert_eq!((c.d().sh.t61.dl(), c.d().sh.t61.gap_ns(), c.d().sh.t61.k(1), c.p.d61.show), (0, 0, 5, false));
    let (s1, s2, s3) = (c.att(id, tk.mint, 1002, 1), c.att(id, tk.mint, 1002, 2), c.att(id, tk.mint, 1002, 3));
    // nothing trades in 1002; the executed feed enters 1003; a 2 SOL dump there at idx 10 (35 -> 33 SOL: under 0.96 x the close)
    c.clock(1003);
    let dumper = tk.wal();
    let e = tk.sell(dumper, 2 * S); c.tx(1003, 10, e);
    // try 2 lands in 1003 BEFORE the dump, try 1 behind it, try 3 two slots late: all three die at the one-slot deadline (ix 2)
    c.failed(1003, 5, s2, 2, 0x1900, 5_110);
    c.failed(1003, 14, s1, 2, 0x1900, 5_110);
    c.failed(1004, 3, s3, 2, 0x1900, 5_110);
    for s in [1004, 1005, 1006, 1007] { c.clock(s); c.tick(s); }
    let l = lands(&c, id);
    assert_eq!(l.len(), 3, "{l:?}");
    let by = |n: u64| l.iter().find(|r| r["n"] == n).cloned().unwrap();
    let (a, b, x) = (by(1), by(2), by(3));
    assert_eq!((a["res"].as_str(), a["kind"].as_str(), a["bt"]["armed_slot"].as_u64(), a["bt"]["dl1"]["late"].as_i64(), a["bt"]["dl1"]["met"].as_bool(), a["bt"]["dl1"]["would_fill"].as_bool(), a["bt"]["dl1"]["moot"].as_bool(), a["bt"]["dl1"]["vsol_pre"].as_u64()),
        (Some("deadline"), Some("bt2"), Some(1002), Some(1), Some(true), Some(true), Some(false), Some(33 * S)), "{a}");
    assert_eq!((b["bt"]["dl1"]["would_fill"].as_bool(), b["bt"]["dl1"]["late"].as_i64()), (Some(false), Some(1)), "before the dump the curve is at the close: {b}");
    assert_eq!((x["bt"]["dl1"]["late"].as_i64(), x["bt"]["dl1"]["met"].as_bool(), x["bt"]["dl1"].get("would_fill").is_none()), (Some(2), Some(false), true), "{x}");
    assert!(a["bt"].get("cross").is_none() && a["bt"]["dl1"].get("dl").is_none(), "a one-slot try belongs to its own slot's crossing only (dip60)");
    // the counts: the status line, the dl1 record (once; again only when the counts move), run_end
    assert!(c.p.bt_status().contains("BT DL+1 SHADOW BT2 landed 3: in its slot 0, one slot late 2 (would fill 1 in 1 windows, would not 1, unknown 0), later 1;"), "{}", c.p.bt_status());
    // (written when the counts first move, then at most every 10 min while they move, and at the end)
    let r = c.ev("presend_live_bt_dl1");
    assert_eq!((r.len(), r[0]["bt2"]["landed"].as_u64(), r[0]["bt2"]["late1"].as_u64(), r[0]["bt2"]["would_fill"].as_u64(), r[0]["bt2"]["would_fill_windows"].as_u64(), r[0]["bt1"]["landed"].as_u64(), r[0]["values"]["bt_deadline_slots"].as_u64()),
        (1, Some(2), Some(2), Some(1), Some(1), Some(0), Some(0)), "{r:?}");
    c.tick(1008);
    assert_eq!(c.ev("presend_live_bt_dl1").len(), 1);
    // nothing of dip61 is named while nothing is set
    assert!(c.ev("presend_live_d61_start").is_empty() && c.p.d61_status().is_empty() && c.p.d61_fs().is_none() && c.p.d61_finish().is_none());
    assert!(c.ev("presend_live_bt_arm")[0].get("d61").is_none() && !c.lines.iter().any(|l| l.contains("DIP61") || l.contains("dip61")));
    assert!(c.ev("presend_live_filter_state").iter().all(|r| r["state"].get("dip61").is_none()));
    // (the dump's slot closed as an armed state too: the window moved on to 1004..1005 and expired there)
    assert_eq!(c.p.quiet[&tk.mint], 1005, "no try of a one-slot BT window can land after its last armed slot (no + 1)");
    let fin = c.p.bt_finish().unwrap();
    c.pump();
    assert_eq!((fin["live"]["bt2"]["dl1_shadow"]["would_fill"].as_u64(), fin["live"]["bt2"]["dl1_shadow"]["landed"].as_u64(), fin["live"]["bt1"]["dl1_shadow"]["landed"].as_u64()), (Some(1), Some(3), Some(0)));
    let r = c.ev("presend_live_bt_dl1");
    assert_eq!((r.len(), r[1]["bt2"]["landed"].as_u64(), r[1]["bt2"]["later"].as_u64()), (2, Some(3), Some(1)), "the end's record has the final counts");
}

/// ON THE PROBE, "bt_deadline_slots": 1 (hot key): a try signed for slot n fills in n + 1 behind that slot's dump: accounted to the
/// state / reference it was signed on, its limit the state's, the crossing sell the one it landed behind, the exit timer from the
/// REAL fill slot; a window's quiet slot = its last armed slot + 1; the keys' records, lines, filter state; back to 0 by the key
#[test]
fn dip61_deadline_plus_one_on_the_probe() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&live_flags("d61dl", &[]));
    c.key(br#"{"bt2": "live"}"#);
    key61(&mut c, br#"{"bt_deadline_slots": 1, "bt2_k": 3, "bt_gap_ms": 18, "bt_cu_price": 7000}"#);
    assert_eq!((c.d().sh.t61.dl(), c.d().sh.t61.k(1), c.d().sh.t61.k(0), c.d().sh.t61.gap_ns(), c.d().sh.t61.cu(), c.p.d61.show, c.p.d61.ctl_changes), (1, 3, 5, 18 * MS, Some(7_000), true, 4));
    let m = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r.get("dip61").is_some()).collect::<Vec<_>>();
    assert_eq!((m.len(), m[0]["ok"].as_bool(), m[0]["dip61"]["bt_gap_ms"].as_u64(), m[0]["was"]["dip61"]["bt_gap_ms"].as_u64(), m[2]["dip61"]["bt2_k"].as_u64(), m[2]["was"]["dip61"]["bt2_k"].is_null()), (4, Some(true), Some(18), Some(0), Some(3), true), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE LEDGER MODES dip61: bt_deadline_slots 0 -> 1")), "{:?}", c.lines.iter().filter(|l| l.contains("dip61")).collect::<Vec<_>>());
    assert_eq!(c.p.bt_fail_fee(), psfeeab::fail_fee(c.p.cfg.cu_limit, 7_000), "a failed BT try's fallback fee follows the CU price in force");
    assert!(c.p.d61_status().contains("DIP61 BT gap 18 ms lead 0 ms deadline +1 k -/3 cu 7000"), "{}", c.p.d61_status());
    assert_eq!(c.p.d61_fs().unwrap()["bt_deadline_slots"].as_u64(), Some(1));
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    let a = c.ev("presend_live_bt_arm");
    assert_eq!((a[0]["k"].as_u64(), a[0]["d61"]["dl"].as_u64(), a[0]["d61"]["gap_ms"].as_u64(), a[0]["d61"]["cu_price"].as_u64()), (Some(3), Some(1), Some(18), Some(7_000)), "the kind's own k; the timing in the arm record: {}", a[0]);
    assert_eq!(c.swin(id).unwrap().pace.iv, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 3, "the window's own pace (unused in gap mode) on the kind's k");
    let rf = (35 * S, tk.t);
    let s1 = att_dl(&mut c, id, tk.mint, 1002, 1, 1);
    assert_eq!((c.p.wins[&id].last_deadline, c.p.quiet[&tk.mint]), (1003, 1003));
    // nothing trades in 1002; in 1003 a 2 SOL dump at idx 10, another wallet behind it, our try (signed for 1002) fills at idx 14
    c.clock(1003);
    let dumper = tk.wal();
    let e = tk.sell(dumper, 2 * S); c.tx(1003, 10, e);
    let u1 = tk.wal(); let e = tk.buy(u1, S / 10); c.tx(1003, 11, e);
    let v_pre = tk.v;
    let tok = c.fill(&mut tk, 1003, 14, 350_000_000, s1);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str(), f[0]["w"].as_u64(), f[0]["tokens"].as_u64()), (1, Some("bt2"), Some(id), Some(tok)), "{f:?}");
    let j = &f[0]["bt"];
    assert_eq!((j["state"].as_u64(), j["armed_slot"].as_u64(), j["slot"].as_u64(), j["dl"].as_u64(), j["late"].as_i64(), j["ref_vsol"].as_u64(), j["vsol_pre"].as_u64()), (Some(1001), Some(1002), Some(1003), Some(1), Some(1), Some(rf.0), Some(v_pre)), "{j}");
    assert_eq!((j["cross"]["slot"].as_u64(), j["cross"]["idx"].as_u64(), j["slots_after_cross"].as_i64(), j["pos_after_cross"].as_i64(), j["behind"]["n"].as_u64()), (Some(1003), Some(10), Some(0), Some(4), Some(1)), "the crossing sell of the slot it landed in: {j}");
    assert_eq!(j["min_out"].as_u64(), Some(pl::limit_min_out(rf.0, rf.1, 350_000_000, 0.0125, b1::DROP_PRICE).unwrap().0), "the entry limit is the state's (0.96 x the close of 1001)");
    assert!(tok >= j["min_out"].as_u64().unwrap());
    // THE EXIT TIMER COUNTS FROM THE REAL FILL SLOT (1003): nothing at 1008 (= armed slot + 6), the timer at 1009
    assert_eq!((c.p.pos[&tk.mint].land.0, c.p.bt_exit(id)), (1003, Some((6, 0))));
    for s in [1004, 1005, 1006, 1007, 1008] { c.clock(s); c.tick(s); }
    assert!(c.ev("presend_live_exit").is_empty(), "5 slots after the real fill: no exit: {:?}", c.ev("presend_live_exit"));
    c.clock(1009); c.tick(1009);
    let e = c.ev("presend_live_exit");
    assert_eq!((e.len(), e[0]["why"].as_str(), e[0]["slots_held"].as_i64(), e[0]["kind"].as_str()), (1, Some("time-limit"), Some(6), Some("bt2")));
    assert_eq!((c.d().fills(1), c.d().fills(0)), (1, 0));

    // A WINDOW THAT EXPIRES: its quiet slot = its last armed slot + 1 (a try signed for it can land there)
    let mut t2 = Tk::new(2);
    c.create(&t2, 1020);
    c.busy(&mut t2, 1021, 10, 6);
    // (BT2's one position is still open: the cap; close the book on it for this part)
    c.d().sh.max_pos.store(2, Ordering::Relaxed);
    c.d().v.max_positions = 2;
    c.clock(1022);
    let id2 = c.wid(&t2.mint);
    assert_eq!(c.p.bt_hi(id2), Some(1024), "the last armed slot 1023 + 1");
    for s in [1023, 1024, 1025, 1026] { c.clock(s); c.tick(s); }
    assert!(!c.p.armed.contains_key(&t2.mint));
    assert_eq!(c.p.quiet[&t2.mint], 1024);
    // THE KEY BACK TO ABSENT = the start value (0): a new window's last landing slot is its last armed slot again
    key61(&mut c, b"{}");
    assert_eq!((c.d().sh.t61.dl(), c.d().sh.t61.k(1), c.d().sh.t61.gap_ns(), c.d().sh.t61.cu(), c.p.d61.cur), (0, 5, 0, None, V61::default()));
    let mut t3 = Tk::new(3);
    c.create(&t3, 1040);
    c.busy(&mut t3, 1041, 10, 6);
    c.clock(1042);
    let id3 = c.wid(&t3.mint);
    assert_eq!((c.p.bt_hi(id3), c.ev("presend_live_bt_arm").last().unwrap()["k"].as_u64(), c.ev("presend_live_bt_arm").last().unwrap()["d61"]["dl"].as_u64()), (Some(1043), Some(5), Some(0)));
    // a bad value is refused with a record, the old value stays; a re-arm key without the re-arm is refused
    key61(&mut c, br#"{"bt_deadline_slots": 3, "bt_gap_ms": 25, "rearm_k": 8}"#);
    assert_eq!((c.p.d61.cur.dl, c.p.d61.cur.gap_ms, c.p.d61.cur.rearm_k, c.p.d61.ctl_errors), (0, 25, None, 2));
    let bad: Vec<serde_json::Value> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["dip61"] == true && r["ok"] == false).collect();
    assert_eq!((bad.len(), bad[0]["key"].as_str(), bad[1]["key"].as_str()), (2, Some("bt_deadline_slots"), Some("rearm_k")), "{bad:?}");
    assert!(bad[1]["err"].as_str().unwrap().contains("--presend-live-rearm on was not given"));
    let fin = c.p.d61_finish().unwrap();
    assert_eq!((fin["values"]["bt_gap_ms"].as_u64(), fin["start"]["bt_gap_ms"].as_u64(), fin["ctl_errors"].as_u64()), (Some(25), Some(0), Some(2)));
}

/// THE START FLAGS on the probe: the start record and line, the cells, the control keys line; a BT key with BT off is refused
#[test]
fn dip61_start_flags_on_the_probe() {
    let mut c = Ctx::new(&live_flags("d61start", &["--presend-live-bt-gap-ms", "18", "--presend-live-bt-deadline-slots", "1", "--presend-live-bt1-k", "3", "--presend-live-bt-cu-price-micro", "20000"]));
    let s = c.ev("presend_live_d61_start");
    assert_eq!((s.len(), s[0]["values"]["bt_gap_ms"].as_u64(), s[0]["values"]["bt_deadline_slots"].as_u64(), s[0]["values"]["bt1_k"].as_u64(), s[0]["values"]["bt_cu_price"].as_u64(), s[0]["bt_k"].as_u64()), (1, Some(18), Some(1), Some(3), Some(20_000), Some(5)));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP61 BT TIMING") && l.contains("BT gap 18 ms") && l.contains("deadline = armed slot + 1") && l.contains("k BT1 3 BT2 -")), "{:?}", c.lines.iter().filter(|l| l.contains("DIP61")).collect::<Vec<_>>());
    assert_eq!((c.d().sh.t61.gap_ns(), c.d().sh.t61.dl(), c.d().sh.t61.k(0), c.d().sh.t61.k(1), c.d().sh.t61.cu()), (18 * MS, 1, 3, 5, Some(20_000)));
    // "bt_k" moves the kind without its own k only
    c.key(br#"{"bt_k": 7}"#);
    assert_eq!((c.d().sh.t61.k(0), c.d().sh.t61.k(1)), (3, 7));
    // the hot key over the flags; absent = the flags again
    key61(&mut c, br#"{"bt_cu_price": 1000, "bt1_k": 0}"#);
    assert_eq!((c.d().sh.t61.cu(), c.d().sh.t61.k(0), c.d().sh.t61.gap_ns()), (Some(1_000), 7, 18 * MS));
    key61(&mut c, b"{}");
    assert_eq!((c.d().sh.t61.cu(), c.d().sh.t61.k(0)), (Some(20_000), 3));
    // a run without BT: its keys are refused, nothing changes, nothing else is said
    let mut c = Ctx::new(&[]);
    assert!(c.ev("presend_live_d61_start").is_empty() && !c.lines.iter().any(|l| l.contains("DIP61")));
    key61(&mut c, br#"{"bt_gap_ms": 18}"#);
    assert_eq!((c.p.d61.cur, c.p.d61.ctl_errors, c.p.d61.show), (V61::default(), 1, false));
    key61(&mut c, b"{}");
    assert_eq!((c.p.d61.ctl_errors, c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["dip61"] == true).count()), (1, 1));
}

/// THE SENDER THREAD, dry, in gap mode: a burst of the kind's k tries per armed slot, gap apart, the first when the window is armed;
/// each with the deadline armed slot + 1 and the BT CU price in force; no try while the executed feed is not in the slot (the wait
/// counted once); the second armed slot's burst the moment the feed enters it; THE LEAD: a try for the next armed slot before the
/// feed is there; a re-arm window's try on the re-arm CU price ("cu_over"), a T2-style window's untouched
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip61_sender_thread_gap_deadline_lead_fee() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const B: u64 = 20_000_000_000;
    let mut c = Ctx::new(&live_flags("d61sender", &["--presend-live-dry", "--presend-live-bt-max-per-sec", "20", "--presend-live-bt-gap-ms", "20", "--presend-live-bt-deadline-slots", "1", "--presend-live-bt2-k", "3"]));
    assert!(c.p.cfg.dry);
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let user = key.verifying_key().to_bytes();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(40.0, 10) }]);
    let sc = SCfg { cfg: c.p.cfg.clone(), user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    c.key(br#"{"bt2": "live"}"#);
    key61(&mut c, br#"{"bt_cu_price": 7000}"#);
    let (sh, out) = (c.p.sh.clone(), c.p.out.clone());
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let bsh = c.d().sh.clone();
    let wait = |c: &mut Ctx, what: &str, f: &dyn Fn(&Ctx) -> bool| { let t = Instant::now(); loop { c.pump(); if f(c) { return; } if t.elapsed() > Duration::from_secs(8) { panic!("timed out: {what}: skips {:?}", bsh.skips.lock().unwrap()); } std::thread::sleep(Duration::from_millis(5)); } };
    let tries = |c: &Ctx, id: u64, slot: u64| -> Vec<serde_json::Value> { c.ev("presend_attempt").into_iter().filter(|r| r["w"] == id && r["slot"] == slot).collect() };
    let ref_waits = || bsh.skips.lock().unwrap().get("bt_ref_wait").copied().unwrap_or(0);
    let mut tk = Tk::new(1);
    c.create(&tk, B + 10);
    c.busy(&mut tk, B + 11, 10, 6);
    c.clock(B + 12);
    let id = c.wid(&tk.mint);
    // THE BURST: exactly 3 tries (BT2's k) in the armed slot, about 20 ms apart, then silence for the rest of the slot
    wait(&mut c, "the burst", &|c| tries(c, id, B + 12).len() >= 3);
    std::thread::sleep(Duration::from_millis(250));
    c.pump();
    let t12 = tries(&c, id, B + 12);
    assert_eq!(t12.len(), 3, "k 3 per armed slot, not the slot / k pace's stream: {}", t12.len());
    for (i, r) in t12.iter().enumerate() {
        assert_eq!((r["kind"].as_str(), r["deadline"].as_u64(), r["cu_price"].as_u64(), r["bt"]["dl"].as_u64(), r["bt"]["gap_ms"].as_u64(), r["bt"]["i"].as_u64(), r["bt"]["armed_slot"].as_u64(), r["bt"].get("lead").is_none(), r["dry"].as_bool()),
            (Some("bt2"), Some(B + 13), Some(7_000), Some(1), Some(20), Some(i as u64 + 1), Some(B + 12), true, Some(true)), "{r}");
        assert!(r.get("cu_over").is_none() && r.get("tier").is_none());
    }
    let ts: Vec<u64> = t12.iter().map(|r| r["t"].as_u64().unwrap()).collect();
    let (g1, g2) = ((ts[1] - ts[0]) as f64 / 1e6, (ts[2] - ts[1]) as f64 / 1e6);
    assert!((19.0..80.0).contains(&g1) && (19.0..80.0).contains(&g2), "the tries of a burst are the gap apart: {g1} / {g2} ms");
    // OUR CLOCK ENTERS B + 13, the executed feed is still in B + 12: nothing is signed for B + 13; the wait is counted ONCE
    c.shred(B + 13);
    wait(&mut c, "the guard's count", &|_| ref_waits() >= 1);
    std::thread::sleep(Duration::from_millis(150));
    c.pump();
    assert!(tries(&c, id, B + 13).is_empty() && ref_waits() == 1, "no try, one count: {}", ref_waits());
    // the executed feed enters B + 13: that slot's burst goes at once (all 3: the wait burned none)
    let t_in = Instant::now();
    c.clock(B + 13);
    wait(&mut c, "the second slot's first try", &|c| !tries(c, id, B + 13).is_empty());
    assert!(t_in.elapsed() < Duration::from_millis(200), "the first try the moment the feed is in the slot: {:?}", t_in.elapsed());
    wait(&mut c, "the second slot's burst", &|c| tries(c, id, B + 13).len() >= 3);
    std::thread::sleep(Duration::from_millis(150));
    c.pump();
    let t13 = tries(&c, id, B + 13);
    assert_eq!((t13.len(), t13[0]["deadline"].as_u64(), t13[0]["bt"]["i"].as_u64(), t13[2]["bt"]["i"].as_u64(), t13[0]["bt"]["exec_slot"].as_u64()), (3, Some(B + 14), Some(1), Some(3), Some(B + 13)));
    assert_eq!(bsh.t61.lead_sent.load(Ordering::Relaxed), 0);

    // THE LEAD (100 ms; the slot length here is the default 400 ms): token 2 armed for B + 32 .. B + 33 when the feed enters B + 32;
    // our clock enters B + 33 at once; the feed stays in B + 32: the first try for B + 33 is signed about 300 ms after the feed's
    // entry into B + 32 (100 ms before it is expected in B + 33), marked "lead", on the same reference
    key61(&mut c, br#"{"bt_cu_price": 7000, "bt_lead_ms": 100}"#);
    assert_eq!(arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed), 400_000, "the tests' slot length");
    let mut t2 = Tk::new(2);
    c.create(&t2, B + 30);
    c.busy(&mut t2, B + 31, 10, 6);
    let t_e = Instant::now();
    c.clock(B + 32);
    let id2 = c.wid(&t2.mint);
    c.shred(B + 33);
    wait(&mut c, "a try inside the lead", &|c| !tries(c, id2, B + 33).is_empty());
    let el = t_e.elapsed();
    assert!(el >= Duration::from_millis(280) && el < Duration::from_millis(1500), "not before 100 ms ahead of the expected entry: {el:?}");
    let r = &tries(&c, id2, B + 33)[0];
    assert_eq!((r["bt"]["lead"].as_bool(), r["bt"]["exec_slot"].as_u64(), r["bt"]["armed_slot"].as_u64(), r["deadline"].as_u64(), r["bt"]["ref_vsol"].as_u64(), r["bt"]["state"].as_u64()), (Some(true), Some(B + 32), Some(B + 33), Some(B + 34), Some(35 * S), Some(B + 31)), "{r}");
    assert!(bsh.t61.lead_sent.load(Ordering::Relaxed) >= 1);
    // a trade of the token in B + 32 seen now: the window is cut to B + 32 at once: no more try for B + 33
    let u = t2.wal(); let e = t2.buy(u, S / 10); c.tx(B + 32, 30, e);
    let n33 = { c.pump(); tries(&c, id2, B + 33).len() };
    std::thread::sleep(Duration::from_millis(150));
    c.pump();
    assert!(tries(&c, id2, B + 33).len() <= n33 + 1, "cut the moment the main loop sees the trade (one try can be in the pass)");

    // THE RE-ARM CU PRICE in the sender: a re-arm window's try is signed at the cell's price and says so; a T2-style window's is not
    c.key(br#"{"bt2": "log"}"#);
    assert!(sh.wins.lock().unwrap().is_empty());
    let n0 = c.ev("presend_attempt").len();
    let launch = snipe_build::launch_from_target(tk.mint, CREATOR);
    let mk = |id: u64, rearm: bool| SWin { id, mint: tk.mint, launch: launch.clone(), st_ns: arbx::fast::mono_ns(), stop_ns: u64::MAX, en_slot: B + 500, vsol: 35 * S, vtok: tk.t, fr: 0.0125, pos: (B + 33, 1, 0),
        pace: pl::Pace::new(arbx::fast::mono_ns(), 4, 400_000_000), n: 0, done: false, spend: 300_000_000, rearm, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: Default::default(), p46: None,
        rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None };
    sh.f47.rearm_cu.store(20_001, Ordering::Relaxed);
    sh.wins.lock().unwrap().extend([mk(900_001, true), mk(900_002, false)]);
    let of = |c: &Ctx, w: u64| -> Vec<serde_json::Value> { c.ev("presend_attempt").into_iter().skip(n0).filter(|r| r["w"] == w).collect() };
    wait(&mut c, "a re-arm and a T2 try", &|c| !of(c, 900_001).is_empty() && !of(c, 900_002).is_empty());
    let (ra, t2r) = (of(&c, 900_001)[0].clone(), of(&c, 900_002)[0].clone());
    assert_eq!((ra["kind"].as_str(), ra["cu_price"].as_u64(), ra["cu_over"].as_str(), ra["deadline"].as_u64().map(|d| d - ra["slot"].as_u64().unwrap())), (Some("rearm"), Some(20_000), Some("rearm"), Some(1)), "{ra}");
    assert_eq!((t2r.get("kind").is_none(), t2r["cu_price"].as_u64(), t2r.get("cu_over").is_none()), (true, Some(1_000), true), "{t2r}");
    // the cell back to 0: the re-arm try is the run's again
    sh.f47.rearm_cu.store(0, Ordering::Relaxed);
    let n1 = of(&c, 900_001).len();
    wait(&mut c, "a re-arm try on the run's price", &|c| of(c, 900_001).len() > n1 + 1);
    let last = of(&c, 900_001).last().cloned().unwrap();
    assert_eq!((last["cu_price"].as_u64(), last.get("cu_over").is_none()), (Some(1_000), true), "{last}");
    sh.wins.lock().unwrap().clear();
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    assert!(sh.exited.load(Ordering::SeqCst));
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

fn no_t61(v: &mut serde_json::Value) {
    match v { serde_json::Value::Object(o) => { o.retain(|k, _| !(k == "t" || k == "t_arm" || k == "preload" || k == "model_age_h" || k.ends_with("_ms") || k.ends_with("_s") || k == "ms")); for x in o.values_mut() { no_t61(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(no_t61), _ => {} }
}

/// NOTHING SET = DIP60: the probe's live scenario (arm, tries, a failed try, a fill behind the dump, the next state, the exit) gives
/// the same records and lines with every dip61 flag at 0 and every hot key written at its "off" value as with none of them
#[test]
fn dip61_unset_is_dip60() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let run = |name: &str, extra: &[&str], keys: Option<&[u8]>| -> (Vec<serde_json::Value>, Vec<String>) {
        let mut c = Ctx::new(&live_flags(name, extra));
        c.key(br#"{"bt1": "live", "bt2": "live"}"#);
        if let Some(k) = keys { key61(&mut c, k); }
        let (mut tk, _id, _) = c.open(1, 1000, 14);
        let u = tk.wal(); let e = tk.buy(u, S / 10); c.tx(1002, 30, e);
        // a second token: two tries that die at the one-slot deadline a slot late (the shadow's counts), a window that expires
        c.d().sh.max_pos.store(2, Ordering::Relaxed);
        c.d().v.max_positions = 2;
        let mut t2 = Tk::new(2);
        c.create(&t2, 1002);
        c.busy(&mut t2, 1002, 40, 6);
        c.clock(1003);
        let id2 = c.wid(&t2.mint);
        let (a1, a2) = (c.att(id2, t2.mint, 1003, 1), c.att(id2, t2.mint, 1003, 2));
        c.clock(1004);
        let dumper = t2.wal(); let e = t2.sell(dumper, 2 * S); c.tx(1004, 10, e);
        c.failed(1004, 5, a1, 2, 0x1900, 5_110);
        c.failed(1004, 14, a2, 2, 0x1900, 5_110);
        for s in 1005..=1010 { c.clock(s); c.tick(s); }
        let fin = c.p.bt_finish().unwrap();
        c.pump();
        let mut recs = std::mem::take(&mut c.recs);
        recs.push(fin);
        recs.iter_mut().for_each(no_t61);
        // (the temp preload's name is the run's own)
        let lines = c.lines.iter().map(|l| l.replace(name, "X")).collect();
        (recs, lines)
    };
    let (r0, l0) = run("d61unset_a", &[], None);
    let (r1, l1) = run("d61unset_a", &["--presend-live-bt-gap-ms", "0", "--presend-live-bt-lead-ms", "0", "--presend-live-bt-deadline-slots", "0", "--presend-live-bt1-k", "0", "--presend-live-bt2-k", "0"],
        Some(br#"{"bt_gap_ms": 0, "bt_lead_ms": 0, "bt_deadline_slots": 0, "bt1_k": 0, "bt2_k": 0}"#));
    assert_eq!(r0.len(), r1.len());
    for (a, b) in r0.iter().zip(r1.iter()) { assert_eq!(a, b); }
    assert_eq!(l0, l1);
    assert!(!r0.iter().any(|r| r["ev"] == "presend_live_d61_start" || r.get("dip61").is_some()) && !l0.iter().any(|l| l.contains("DIP61") || l.contains("dip61")));
    // and the fill's record is dip60's shape: its armed slot = the slot it landed in, no "dl" / "late"
    let f = r0.iter().find(|r| r["ev"] == "presend_live_fill").unwrap();
    assert!(f["bt"].get("dl").is_none() && f["bt"].get("late").is_none() && f["bt"]["armed_slot"] == f["bt"]["slot"], "{}", f["bt"]);
}
