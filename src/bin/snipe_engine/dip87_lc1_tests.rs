// =====================================================================================================================
// dip87 LC1 tests (a child of dip81_lc1_tests: its Ctx / helpers): the two new keys
//  * "lc1_catch_keep": parse / records (only while true); CATCH: a take-over keeps the window (lc1_catch_kept, kept_after_supersede at its
//    end, the tries it sent after); PROBE: superseded exactly as before
//  * "lc1_last_valid_next": the guard's last valid slot = T + 1 in the SIGNED BYTES of the real sender (the aim, T, the send times and
//    the price / size values unchanged); off = T
//  * the next run's LC1 catch keys are accepted
// The GOLDEN (both keys absent = dip82b) is dip87_golden_lc1 below (on the dip63 parity tapes) and every older golden passing unchanged.
// =====================================================================================================================
use super::*;

#[test]
fn dip87_lc1_keys_parse_records_and_the_next_run() {
    let p = |j: &str| ctl_parse(j.as_bytes(), CAP).unwrap();
    let d = Keys::defaults(CAP);
    assert!(!d.catch_keep && !d.lv_next);
    assert_eq!(d.json().as_object().unwrap().len(), c1::KEYS.len(), "false: not in the records (dip82b's key set)");
    let c = p(r#"{"lc1_catch_keep": true, "lc1_last_valid_next": true}"#);
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    let k = keys_after(&c, &d, CAP);
    assert!(k.catch_keep && k.lv_next);
    let j = k.json();
    assert!(j["lc1_catch_keep"] == true && j["lc1_last_valid_next"] == true && j.as_object().unwrap().len() == c1::KEYS.len() + 2);
    assert_eq!(keys_after(&p(&j.to_string()), &d, CAP), k, "json() -> parse -> the same keys");
    assert_eq!(keys_after(&p("{}"), &k, CAP), d);
    let c = p(r#"{"lc1_catch_keep": "yes", "lc1_last_valid_next": 1}"#);
    assert!(c.errs.iter().any(|e| e.0 == "lc1_catch_keep") && c.errs.iter().any(|e| e.0 == "lc1_last_valid_next"), "{:?}", c.errs);
    assert_eq!(keys_after(&c, &k, CAP), k, "a bad value keeps the old one");
    assert_eq!((c1::last_valid(100, false), c1::last_valid(100, true)), (100, 101));
    assert!(SKeys::of(&k, Mode::Catch).lv_next && !SKeys::of(&d, Mode::Catch).lv_next);
    // the planned next-run catch keys: every one accepted (at --max-sol 0.5)
    let next = r#"{"lc1":"catch","lc1_k":6,"lc1_stagger":"even","lc1_lead_ms":40,"lc1_max_tries_per_s":60,"lc1_win_from":3,"lc1_win_to":80,"lc1_cu_limit":110000,"lc1_cu_price":0,"lc1_tip_sol":0,"lc1_catch_keep":true,"lc1_last_valid_next":true,"lc1_catch_fee_budget_sol":0.8,"lc1_catch_max_hours":4}"#;
    let c = ctl_parse(next.as_bytes(), 500_000_000).unwrap();
    assert!(c.errs.is_empty() && c.mode == Kv::Val(Mode::Catch), "{:?}", c.errs);
    let k = keys_after(&c, &Keys::defaults(500_000_000), 500_000_000);
    assert_eq!((k.k, k.even, k.lead_ms, k.tps, k.win_from, k.win_to, k.cu_limit), (6, true, 40, 60, 3, 80, 110_000));
    assert_eq!((k.cu_price, k.tip, k.catch_keep, k.lv_next, k.catch_fee, k.catch_hours), (0, 0, true, true, 800_000_000, 4.0));
}

/// CATCH + lc1_catch_keep: a take-over keeps the catch window (still with the sender); journaled; its end says so. PROBE + keep: the live
/// window is superseded exactly as before. CATCH without the key: superseded (dip82b)
#[test]
fn dip87_lc1_catch_keep_vs_probe_supersede() {
    let _l = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new(&[]);
    c.keys(&format!(r#"{{"lc1": "log", {ON}}}"#));
    c.lists();
    // catch WITHOUT the key: superseded as dip82b
    c.keys(&format!(r#"{{"lc1": "catch", {ON}}}"#));
    assert_eq!(c.p.lc1.mode, Mode::Catch);
    let t0 = c.armed(1, 1000);
    let id0 = c.p.lc1.arms[&t0.mint].wid.unwrap();
    c.p.wf1l_take_over(&t0.mint);
    c.drain();
    assert!(c.p.sh.lc1.get(id0).is_none() && c.ev("lc1_window_end").iter().any(|r| r["w"] == id0 && r["why"] == "superseded" && r.get("kept_after_supersede").is_none()));
    assert!(c.ev("lc1_catch_kept").is_empty() && c.p.lc1.n.kept == 0 && c.p.lc1.n.superseded == 1);
    assert!(c.state(1001).get("kept_after_supersede").is_none(), "key off, none kept: the state is dip82b's");
    // catch WITH the key: kept
    c.keys(&format!(r#"{{"lc1": "catch", "lc1_catch_keep": true, {ON}}}"#));
    assert!(c.p.lc1.k.catch_keep && c.p.lc1.mode == Mode::Catch);
    let t1 = c.armed(2, 1010);
    let id1 = c.p.lc1.arms[&t1.mint].wid.unwrap();
    assert!(is_catch_id(id1));
    c.atx.send(att(id1, sg(0xE1, 0), 1013, t1.mint, u64::MAX, "flashblock-ps")).unwrap();
    c.p.tick(1013, None);
    c.failed(sg(0xE1, 0), 1013, 3, 5_000, 0, g1());
    c.drain();
    c.p.wf1l_take_over(&t1.mint);
    c.p.wf1l_take_over(&t1.mint);
    c.drain();
    assert!(c.p.sh.lc1.get(id1).is_some() && c.p.sh.wins.lock().unwrap().iter().any(|w| w.id == id1) && c.p.lc1.arms[&t1.mint].wid == Some(id1), "the catch window keeps sending");
    let kept = c.ev("lc1_catch_kept");
    assert!(kept.len() == 1 && kept[0]["w"] == id1 && kept[0]["sent"] == 1, "once per window: {kept:?}");
    assert_eq!((c.p.lc1.n.kept, c.p.lc1.n.superseded), (1, 1));
    assert!(!c.ev("lc1_window_end").iter().any(|r| r["w"] == id1));
    assert_eq!(c.state(1014)["kept_after_supersede"], 1);
    // two more tries after the keep; the window ends at its own end (here: the mode) and says so
    c.atx.send(att(id1, sg(0xE1, 1), 1015, t1.mint, u64::MAX, "flashblock-ps")).unwrap();
    c.atx.send(att(id1, sg(0xE1, 2), 1016, t1.mint, u64::MAX, "flashblock-ps")).unwrap();
    c.p.tick(1016, None);
    c.keys(&format!(r#"{{"lc1": "log", "lc1_catch_keep": true, {ON}}}"#));
    let e = c.ev("lc1_window_end").into_iter().find(|r| r["w"] == id1).expect("its end");
    assert!(e["kept_after_supersede"] == true && e["sent_after_keep"] == 2 && e["sent"] == 3 && e["why"] != "superseded", "{e}");
    // a kept window that EXPIRES is journaled too (dip82b writes no record for an expiry)
    c.keys(&format!(r#"{{"lc1": "catch", "lc1_catch_keep": true, {ON}}}"#));
    let t2 = c.armed(3, 1100);
    let id2 = c.p.lc1.arms[&t2.mint].wid.unwrap();
    c.p.wf1l_take_over(&t2.mint);
    c.clock(1200);
    c.p.tick(1200, None);
    c.drain();
    assert!(c.ev("lc1_window_end").iter().any(|r| r["w"] == id2 && r["why"] == "expired" && r["kept_after_supersede"] == true), "{:?}", c.ev("lc1_window_end"));
    // PROBE + keep: superseded exactly as before (the main wallet never holds two positions)
    c.keys(&format!(r#"{{"lc1": "probe", "lc1_catch_keep": true, {ON}}}"#));
    assert_eq!(c.p.lc1.mode, Mode::Probe, "a catch try of this run was seen land");
    let u = c.armed(4, 1300);
    let id3 = c.p.lc1.arms[&u.mint].wid.unwrap();
    assert!(!is_catch_id(id3) && c.p.armed.get(&u.mint) == Some(&id3));
    let kept0 = c.p.lc1.n.kept;
    c.p.wf1l_take_over(&u.mint);
    c.drain();
    assert!(!c.p.armed.contains_key(&u.mint) && c.p.sh.lc1.get(id3).is_none() && c.ev("lc1_window_end").iter().any(|r| r["w"] == id3 && r["why"] == "superseded"));
    assert_eq!(c.p.lc1.n.kept, kept0, "probe: never kept");
    c.keys("{}");
}

/// THE REAL SENDER (dry): "lc1_last_valid_next" true -> every try's guard 0x57 last valid slot in the signed bytes = its TARGET + 1; the
/// target, the send slot and the price / size values as without; false -> = the target
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip87_lc1_last_valid_next_in_the_signed_bytes() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const SLOT: u64 = 87_000_000_000;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"flashblock-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n")];
    let paths = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 400; cfg.path_max_per_sec = 200;
    let key = SigningKey::from_bytes(&[0x87; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(200.0, 50) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    lat::test_book(SLOT, Some(&["JitoLabs"; 20]));
    *test_raw::KEEP.lock().unwrap() = Some(Vec::new());
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    let mut k = Keys::defaults(CAP);
    k.slot_ms = 400; k.tps = 200; k.lv_next = true;
    sh.lc1.set_keys(SKeys::of(&k, Mode::Probe));
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let now = arbx::fast::mono_ns();
    let mk = |id: u64| { let mut w = gold::gold_win(id, false, None, 0); w.st_ns = now; w.en_slot = SLOT + 40; w.pace = pl::Pace::new(now, 8, 400_000_000); w };
    let launch = mk(1).launch.clone();
    let leaders: Arc<Vec<Pk>> = Arc::new((1..=4u8).map(|i| [i; 32]).collect());
    sh.lc1.seen_note("flashblock-ps");
    for (id, catch, seq) in [(L1C0 + 3, true, 1u64), (903, false, 2)] {
        sh.lc1.put(id, L1W { catch, lo: SLOT, hi: SLOT + 40, seq }, Dyn { vsol: 40 * S, vtok: 800_000_000_000_000, fr: 0.0125, hold: 0, atas: None, own: [0; 32] });
        ata_job(&sh.lc1, &AtaJob { id, mint: launch.mint, leaders: leaders.clone(), user });
        sh.wins.lock().unwrap().push(mk(id));
    }
    let run_slots = |from: u64, n: u64| { let t = Instant::now(); for s in 0..n { sh.slot.store(SLOT + from + s, Ordering::Relaxed); while t.elapsed() < Duration::from_millis(400 * (s + 1)) { std::thread::sleep(Duration::from_millis(1)); } } };
    run_slots(0, 3);
    let n_next = test_raw::KEEP.lock().unwrap().as_ref().unwrap().len();
    // the key off: the target again
    k.lv_next = false;
    sh.lc1.set_keys(SKeys::of(&k, Mode::Probe));
    run_slots(3, 3);
    sh.wins.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(40));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    lat::test_book(0, None);
    let raws = test_raw::KEEP.lock().unwrap().take().unwrap();
    assert!(n_next >= 6 && raws.len() >= n_next + 6, "{n_next} / {}", raws.len());
    let (mut on, mut off) = (0, 0);
    for (i, (w, tgt, send_slot, raw)) in raws.iter().enumerate() {
        let (tx, _) = arbx::tx::parse_wire(raw).unwrap();
        let g = &tx.ixs[0];
        assert_eq!(g.data[0], 0x57);
        let lv = u64::from_le_bytes(g.data[1..9].try_into().unwrap());
        assert!(*send_slot == *tgt || *send_slot + 1 == *tgt, "the aim is unchanged: sent {send_slot} target {tgt}");
        // (a try built in the pass that saw the key move may carry either: judge the clear ones)
        if i < n_next.saturating_sub(1) { assert_eq!(lv, tgt + 1, "w{w}: last valid = target + 1"); on += 1; }
        if *tgt > SLOT + 4 && *send_slot >= SLOT + 4 { assert_eq!(lv, *tgt, "w{w}: the key off: last valid = target"); off += 1; }
        let t_bytes = u64::from_le_bytes(g.data[9..17].try_into().unwrap());
        assert_eq!(is_catch_id(*w), t_bytes == u64::MAX, "the catch lock unchanged");
    }
    assert!(on >= 4 && off >= 4, "{on} / {off}");
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let lc: Vec<&serde_json::Value> = recs.iter().filter(|r| r["kind"] == "lc1" || r["ev"] == "lc1_try").collect();
    assert!(lc.iter().any(|r| r["lc1"]["last_valid"].as_u64() == r["lc1"]["target_slot"].as_u64().map(|t| t + 1)), "the record says last_valid T + 1");
    assert!(lc.iter().all(|r| r["lc1"]["last_valid"].as_u64().unwrap() <= r["lc1"]["target_slot"].as_u64().unwrap() + 1));
}
