// =====================================================================================================================
// dip108 engine tests: SELLER's three new keys (ps101_sl1live.rs). The helpers are dip102_sl1live_tests.rs's.
//  * THE KEYS: absent = their default = what dip106 says and does (state, records, coin-slot, window, bytes); a bad value is refused aloud, the old one
//    stays; a "live" at the first read is held with them too; "sl1_loss_cap" up to 1.00
//  * "sl1_deadline_slots": 1: the guard, the check before the lane, the records and the marks all carry the slot after; the window, who waits and who does
//    not; no try into a slot where RA looks; a fill in the slot after; what is found later is booked to the right arm
//  * the loss cap with a size of 0.30 and 0.49, in numbers
//  * "sl1_group_log": "log": the records, and that nothing else happens
// =====================================================================================================================
use super::*;

/// the shape of every record one after the other, without the clocks
fn plain(c: &Ctx) -> Vec<String> {
    fn strip(v: &mut serde_json::Value) {
        if let Some(o) = v.as_object_mut() { for k in ["t", "ms_left", "armed_ms", "path", "err", "deferred_ms", "t_fill", "hold_ms"] { o.remove(k); } for x in o.values_mut() { strip(x); } }
    }
    c.recs.iter().map(|r| { let mut r = r.clone(); strip(&mut r); r.to_string() }).collect()
}
/// a try of window `w` that left in `slot` and is good until `dl` reaches the main loop
fn try_out(c: &mut Ctx, w: u64, mint: Pk, slot: u64, dl: u64) -> [u8; 64] {
    c.seq += 1;
    let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&c.seq.to_be_bytes()); sg[8] = 0x93; sg[9] = 0xA8;
    // (the sender's mark goes first)
    if let Some(x) = c.p.sh.f47.sl1.get(w) { x.out.fetch_max(dl, Ordering::SeqCst); }
    c.atx.send(Att { sp: None, w, n: c.seq as u32, mint, sig: sg, tag: pl::PS_TAG | (0xD93A << 32) | c.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: dl, lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000,
        roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
    sg
}
const DL: &str = r#""sl1_deadline_slots": 1"#;

#[test]
fn dip108_keys() {
    let d = LKeys::default();
    assert_eq!((d.dl, d.grp, d.loss), (0, false, 500_000_000));
    assert_eq!(d.state().iter().map(|x| x.0).collect::<Vec<_>>(), LKEYS.to_vec(), "at their default they are not in the state");
    let same = parse(r#"{"sl1_deadline_slots": 0, "sl1_group_log": "off"}"#).unwrap();
    assert!(same.errs.is_empty() && same.k == Keys::default() && same.k.state() == Keys::default().state());
    let on = parse(r#"{"sl1_deadline_slots": 1, "sl1_group_log": "log", "sl1_loss_cap": 1.0}"#).unwrap();
    assert!(on.errs.is_empty(), "{:?}", on.errs);
    assert_eq!(on.k.l, LKeys { dl: 1, grp: true, loss: 1_000_000_000, ..d });
    assert_eq!(on.k.state()[on.k.state().len() - 2..], [("sl1_deadline_slots", serde_json::json!(1)), ("sl1_group_log", serde_json::json!("log"))]);
    // refused, each by its name; the value in force stays: from the default and from the new value alike; the keys beside it are taken
    for (bad, key) in [("2", LKEYS2[0]), ("-1", LKEYS2[0]), ("\"1\"", LKEYS2[0]), ("true", LKEYS2[0]), ("0.5", LKEYS2[0]), ("1.0", LKEYS2[0]), ("[1]", LKEYS2[0]), ("\"live\"", LKEYS2[1]), ("true", LKEYS2[1]), ("1", LKEYS2[1]), ("\"LOG\"", LKEYS2[1]),
        ("1.000001", "sl1_loss_cap"), ("1.01", "sl1_loss_cap"), ("49", "sl1_loss_cap"), ("0", "sl1_loss_cap"), ("-0.5", "sl1_loss_cap"), ("\"1.0\"", "sl1_loss_cap")] {
        for cur in [Keys::default(), on.k.clone()] {
            let e = ctl_parse(format!("{{\"{key}\": {bad}, \"sl1_place\": 7}}").as_bytes(), &cur, S).unwrap();
            assert!(e.errs.len() == 1 && e.errs[0].0 == key && e.k.b.place == 7, "{key} {bad}: {:?}", e.errs);
            let v = |k: &LKeys| match key { "sl1_deadline_slots" => k.dl, "sl1_group_log" => k.grp as u64, _ => k.loss };
            assert_eq!(v(&e.k.l), v(&cur.l), "{key} {bad}");
        }
    }
    // the fee cap's limit has not moved; a name that is nearly one of them is no key
    assert_eq!(parse(r#"{"sl1_fee_cap": 0.31}"#).unwrap().errs.len(), 1);
    assert_eq!(parse(r#"{"sl1_deadline_slot": 1}"#).unwrap().errs.len(), 1);
    // absent again = the default, whatever was in force
    assert_eq!(ctl_parse(b"{}", &on.k, S).unwrap().k, Keys::default());
}

/// THE KEYS ABSENT, OR WRITTEN WITH THEIR DEFAULT: one scene (a pick, a second slot, his sale, a fill, the exit) gives the same records and the same
/// coin-slots; the change of a key is said both ways; a "live" at the first read is held with them
#[test]
fn dip108_absent_is_as_before() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let scene = |more: &str| -> (Vec<String>, Vec<(u64, u64, u64)>, Vec<String>) {
        let mut c = live("same", more); let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, 1, 1000, 5.0, &[(X, 3.0)]);
        c.p.bb89_apply(super::super::super::ps89_bb::ctl_parse(br#"{"bundlebait": "log"}"#), "t"); c.drain();
        give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint]; let g = shots(&c, w);
        give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]);
        let s = g.shots.last().unwrap(); assert_eq!((s.dl, s.end(), g.shots.dl(), c.p.sl1_dl(w)), (0, 1005, 0, 0));
        let sig = try_out(&mut c, w, t.mint, 1004, s.end()); c.p.drain_atts();
        let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1005, 5, e, HA, 0);
        c.fill(&mut t, sig, 1005, 9, 240_000_000);
        let e = t.sell_tok(X, pct(1.0)); c.tx(1006, 5, vec![e], vec![]);
        c.clock(&mut z, 1006, 1009);
        assert_eq!(c.ev("presend_live_exit").len(), 1);
        let r = (plain(&c), c.ev("sl1_slot").iter().map(|r| (r["slot"].as_u64().unwrap(), r["b"].as_u64().unwrap(), r["min_out"].as_u64().unwrap())).collect(), c.lines.clone());
        let _ = std::fs::remove_file(caps_file("same")); r
    };
    let a = scene(""); let b = scene(r#""sl1_deadline_slots": 0, "sl1_group_log": "off""#);
    assert_eq!(a.0.len(), b.0.len());
    for (x, y) in a.0.iter().zip(&b.0) { assert_eq!(x, y); }
    assert_eq!(a.1, b.1);
    let all = a.0.join("\n") + &a.2.join("\n");
    for w in ["sl1_deadline_slots", "sl1_group", "\"dl\":", "good for the next slot"] { assert!(!all.contains(w), "{w}"); }
    // on, off by leaving it out: each change is one record that names it
    let mut c = live("said", "");
    key(&mut c, &format!(r#""sl1": "live", {DL}, "sl1_group_log": "log""#));
    let m = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!((&m["dip100"], &m["was"]["dip100"]), (&serde_json::json!({"sl1_deadline_slots": 1, "sl1_group_log": "log"}), &serde_json::json!({"sl1_deadline_slots": null, "sl1_group_log": null})), "{m}");
    assert!(c.p.sl1.mode == M3::Live && c.lines.last().unwrap().contains("and the slot, good for the next slot too; one coin at a time"), "{:?}", c.lines.last());
    key(&mut c, r#""sl1": "live", "sl1_deadline_slots": 2, "sl1_group_log": "log""#);
    assert!(c.p.sl1.k.l.dl == 1 && c.lines.iter().any(|l| l.contains("\"sl1_deadline_slots\" REFUSED")) && c.p.sl1.mode == M3::Live);
    key(&mut c, r#""sl1": "live""#);
    let m = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!((&m["dip100"], &m["was"]["dip100"]), (&serde_json::json!({"sl1_deadline_slots": 0, "sl1_group_log": "off"}), &serde_json::json!({"sl1_deadline_slots": 1, "sl1_group_log": "log"})), "{m}");
    assert!(c.p.sl1.k.l == LKeys::default() && c.p.sl1_fs().unwrap().get("sl1_deadline_slots").is_none());
    // "live" at the first read: held at log, with everything a live needs written and the new keys on
    let mut c = ctx("held");
    key(&mut c, &format!(r#""sl1": "live", "sl1_size": 0.49, "sl1_loss_cap": 1.0, {DL}, "sl1_group_log": "log""#));
    assert!(c.p.sl1.mode == M3::Log && c.p.sl1.lv.held && !c.p.sl1.lv.on && c.p.sl1.k.l.dl == 1 && c.lines.iter().any(|l| l.contains("is HELD")), "{:?}", c.lines);
    key(&mut c, &format!(r#""sl1": "log", {DL}"#)); key(&mut c, &format!(r#""sl1": "live", {DL}"#)); assert_eq!(c.p.sl1.mode, M3::Live);
    for f in ["said", "held"] { let _ = std::fs::remove_file(caps_file(f)); }
}

/// A SLOT LONGER: the coin-slot, its window (open one slot more, joined by the next picks, a gap of a slot too), what waits for it, its end
#[test]
fn dip108_a_slot_longer_its_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("long", DL);
    let mut z = c.token(90, 1000, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]);
    let w = c.p.armed[&t.mint]; let g = shots(&c, w); let s = g.shots.last().unwrap();
    assert_eq!((s.slot, s.dl, s.end(), g.shots.dl(), c.p.sl1_dl(w), c.p.wins[&w].en_slot, c.p.x90.arms[SL1].live[&w].en_slot), (1004, 1, 1005, 1, 1, 1005, 1005));
    { let l = c.p.sh.wins.lock().unwrap(); assert_eq!(l.iter().find(|q| q.id == w).unwrap().en_slot, 1005); }
    let q = c.last("sl1_slot", &t.mint); assert_eq!((q["slot"].as_u64(), q["dl"].as_u64()), (Some(1004), Some(1)));
    // when the tries leave has not moved: in 1003 and 1004, none in 1005
    let mut n = |clock: u64| g.shots.take(clock, s.t0 + 10 * s.gap).is_some();
    assert!(!n(1002) && n(1003) && !n(1005) && !n(1006));
    // the tries are out; no pick for 1005: the window is still there in 1005 and takes the pick for 1006 (with today's deadline it opens a new one there)
    try_out(&mut c, w, t.mint, 1003, 1005); c.p.drain_atts();
    c.clock(&mut z, 1004, 1004);
    give(&mut c, &mut z, 1005, vec![pick(&t, 1006)]);
    assert_eq!((c.p.armed.get(&t.mint), c.p.wins[&w].en_slot, c.p.sl1.lv.n.slots, g.shots.last().unwrap().end()), (Some(&w), 1007, 2, 1007), "{}", skip(&c, &t.mint));
    // another coin waits for the last slot a try can land in (one slot longer than before)
    let t2 = coin(&mut c, 2, 1005, 5.0, &[]);
    give(&mut c, &mut z, 1007, vec![pick(&t2, 1008)]); assert_eq!(skip(&c, &t2.mint), "other_coin");
    try_out(&mut c, w, t.mint, 1006, 1007); c.p.drain_atts();
    c.clock(&mut z, 1008, 1008); c.p.tick(1008, None); c.drain();
    assert!(!c.p.armed.contains_key(&t.mint) && why(&c, w) == "lapsed" && c.p.sl1.lv.last == Some((t.mint, 1007)), "{}", why(&c, w));
    assert!(c.p.quiet[&t.mint] == 1007 && c.p.rearm_block(&t.mint).is_none(), "the window's end keeps nobody waiting: its last try was good for a slot that is over");
    assert_eq!(c.p.sl1_lv_whose(&t.mint), w, "what a read finds on it now is SELLER's");
    give(&mut c, &mut z, 1008, vec![pick(&t2, 1009)]); assert!(c.p.armed.contains_key(&t2.mint), "{}", skip(&c, &t2.mint));
    // the key leaves the file while the window is open: what is given out stays as it was given, the next coin-slot is good for its own slot only
    key(&mut c, r#""sl1": "live""#); assert!(c.p.armed.contains_key(&t2.mint));
    let w2 = c.p.armed[&t2.mint]; assert_eq!(c.p.wins[&w2].en_slot, 1010);
    give(&mut c, &mut z, 1009, vec![pick(&t2, 1010)]); let s = shots(&c, w2).shots.last().unwrap(); assert_eq!((s.slot, s.end(), c.p.wins[&w2].en_slot), (1010, 1010, 1010));
    let _ = std::fs::remove_file(caps_file("long"));
}

/// RA NEVER FINDS A SELLER TRY IN ITS WAY: where it looks at the coin in s + 1 the tries for s stay s's own; RA arms in its slot. A dump a slot earlier: no try
/// (as before); a slot later: a slot longer is free. BOTH waits for a try that is out, to the end of ITS last slot; T2 does not wait
#[test]
fn dip108_who_waits() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("who", DL);
    let mut z = c.token(90, 1000, &[]);
    // a dump of 1012 is looked at in 1015. The pick for 1014
    let mut t = coin(&mut c, 2, 1010, 5.0, &[(G, 8.0), (BAD, 7.0)]);
    let d = t.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    c.clock(&mut z, 1012, 1012);
    give(&mut c, &mut z, 1013, vec![pick(&t, 1014)]);
    let w = c.p.armed[&t.mint]; let g = shots(&c, w); let s = g.shots.last().unwrap();
    assert_eq!((s.slot, s.end(), c.p.wins[&w].en_slot, c.last("sl1_slot", &t.mint)["dl"].as_u64()), (1014, 1014, 1014, Some(0)), "RA looks in 1015: these tries are good for 1014 only");
    try_out(&mut c, w, t.mint, 1013, s.end()); c.p.drain_atts();
    give(&mut c, &mut z, 1014, vec![pick(&t, 1015)]); assert_eq!(skip(&c, &t.mint), "ra_looks");
    c.clock(&mut z, 1015, 1015);
    let wr = c.p.armed[&t.mint]; assert!(c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none() && c.p.rm.as_ref().unwrap().defer.is_empty(), "RA armed at once: {:?}", c.ev("presend_live_skip").last());
    // the dump of 1022, the pick for 1023 (RA looks in 1025): a slot longer is still before RA's slot
    let mut t = coin(&mut c, 3, 1020, 5.0, &[(G, 8.0), (BAD, 7.0)]);
    let d = t.sell_tok(BAD, pct(7.0)); c.tx(1022, 5, vec![d], vec![]);
    give(&mut c, &mut z, 1022, vec![pick(&t, 1023)]);
    let w = c.p.armed[&t.mint]; let e = shots(&c, w).shots.last().unwrap().end(); assert_eq!(e, 1024);
    try_out(&mut c, w, t.mint, 1022, e); c.p.drain_atts();
    c.clock(&mut z, 1023, 1025); assert!(c.p.rearm_w(c.p.armed[&t.mint]) && c.p.x90_arm_of(c.p.armed[&t.mint]).is_none(), "RA armed at once");
    // BOTH: a try for 1034 is on its way (good until 1035) and the main loop has not heard of it yet: the mark alone says it
    let ls = |c: &Ctx| { let l = c.launches.clone(); move |m: &Pk| l.get(m).cloned() };
    for (k, s0, reg) in [(4u8, 1030u64, false), (5, 1040, true)] {
        let t = coin(&mut c, k, s0, 5.0, &[]);
        give(&mut c, &mut z, s0 + 3, vec![pick(&t, s0 + 4)]);
        let w = c.p.armed[&t.mint];
        shots(&c, w).out.store(s0 + 5, Ordering::SeqCst);
        if reg { try_out(&mut c, w, t.mint, s0 + 3, s0 + 5); c.p.drain_atts(); }
        let lo = ls(&c);
        let mut gate = |c: &mut Ctx| c.p.x90_gate(SR1, &t.mint, s0 + 3, t.v, true, &lo, &|_| false).err().map(|e| (e.0, e.1));
        assert_eq!(gate(&mut c), Some(("blocked_inflight", true))); c.drain();
        assert_eq!((c.p.quiet[&t.mint], why(&c, w).as_str()), (s0 + 5, "superseded"), "asked in {}: the slot before its own", s0 + 3);
        for s in [s0 + 4, s0 + 5] { c.clock(&mut z, s, s); assert_eq!(gate(&mut c), Some(("blocked_inflight", true)), "slot {s}"); }
        c.clock(&mut z, s0 + 6, s0 + 6); assert_eq!(gate(&mut c), None);
    }
    // T2 arms in the slot after, while a try is still good there: at once; SELLER's window ends; what is found later is not SELLER's
    let mut t = coin(&mut c, 6, 1050, 5.0, &[(G, 3.0)]);
    give(&mut c, &mut z, 1053, vec![pick(&t, 1054)]); let w = c.p.armed[&t.mint]; try_out(&mut c, w, t.mint, 1053, 1055); c.p.drain_atts();
    c.clock(&mut z, 1054, 1054); assert_eq!(c.p.armed[&t.mint], w);
    let e = t.buy_tok(X, pct(6.0)); c.tx(1055, 905, vec![e], vec![]);
    assert!(c.p.armed[&t.mint] != w && why(&c, w) == "superseded" && c.p.sl1_lv_whose(&t.mint) == 0);
    let _ = std::fs::remove_file(caps_file("who"));
}

/// THE FILL A SLOT LATE: he sold behind our coin-slot, a try of 1004 buys in 1005: one position with its money in the caps, its exit counted from 1005; the
/// tries of the neighbour slot fail and their fee is counted; our account is not read for its close before the last slot any of them is good for is over
#[test]
fn dip108_a_fill_in_the_slot_after() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("late", DL);
    let mut z = c.token(90, 1000, &[]);
    let mut t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]);
    let w = c.p.armed[&t.mint];
    let sig = try_out(&mut c, w, t.mint, 1003, 1005); c.p.drain_atts();
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]);
    try_out(&mut c, w, t.mint, 1004, 1006); c.p.drain_atts();
    let e = t.sell_tok(H, pct(5.0)); tb(&mut c, 1005, 5, e, HA, 0);
    assert_eq!(shots(&c, w).shots.alive(1005), Some("sl1_sale_seen"), "nothing more leaves for the slot of his sale");
    c.fill(&mut t, sig, 1005, 9, 240_000_000);
    let p = &c.p.pos[&t.mint];
    assert_eq!((c.p.pos.len(), p.land.0, p.spend, p.w), (1, 1005, 250_000_000, w));
    let k = c.p.sl1.lv.caps.clone().unwrap(); assert_eq!((k.fills, k.open.len(), k.open[0].1), (1, 1, 250_000_000));
    assert!(c.p.x90_failed(w, 10_500)); assert_eq!(c.p.sl1.lv.caps.as_ref().unwrap().fees, 10_500);
    // the last try could land until 1006: the account's quiet slot, whatever the window's own slot was
    assert_eq!(c.p.quiet[&t.mint], 1006);
    assert!(!close_due(1008, 1006, false, false) && close_due(1009, 1006, false, false));
    c.clock(&mut z, 1006, 1007); assert!(c.p.pos[&t.mint].exit.is_none(), "1006 is the first quiet slot, 1007 the second");
    c.clock(&mut z, 1008, 1008); assert_eq!(c.ev("presend_live_exit").pop().unwrap()["why"], "sl1-quiet");
    let _ = std::fs::remove_file(caps_file("late"));
}

/// THE CHECK BEFORE THE LANE knows the longer deadline: only the guard with exactly the coin-slot's last valid slot leaves
#[test]
fn dip108_the_check_and_the_deadline() {
    let g = guard(ps84_guardcfg::program(), None);
    let s = Shot { slot: 1004, min_out: 9, acct: HA, b: 5_010, lim: 1.0, t0: 0, gap: 1, n: 8, sent: 0, stop: None, dl: 1 };
    let mk = |slot: u64| vec![g.ix(USER, slot, &ps43_guard::HSet::default(), 0, Some((HA, 5_010))), build::Ix { program: [9; 32], accounts: vec![meta(HA)], data: vec![1] }];
    let r = pl::Roles { guard: Some(0), ata: None, buy: Some(1), tip: None };
    for (dl, slot, ok) in [(1, 1003, false), (1, 1004, false), (1, 1005, true), (1, 1006, false), (0, 1004, true), (0, 1005, false)] { assert_eq!(has_check(&mk(slot), &r, &g, USER, &Shot { dl, ..s }), ok, "dl {dl}, deadline {slot}"); }
}

/// THE SENDER THREAD (dry): the tries of a coin-slot that is good for a slot longer are byte for byte the ones composed here with that deadline; they leave
/// when the others do; the mark the main loop reads is that slot; a coin-slot beside it with 0 is as before
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip108_sender_thread() {
    let _g = locks();
    const Z: u64 = 1_120_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&["--presend-live-skip-clients", "Rakurai"]), [None; 3]).await;
    let sh = t.sh();
    let slot = t94::at(Z, 0, 10);
    let id = 10_800_010u64;
    let (w, x) = sl_win(&mut t, id, slot + 4);
    sh.slot.store(slot, Ordering::Relaxed);
    t.push(w.clone());
    // the same coin-slot twice over: 1 for slot + 1, 0 for slot + 2
    for (k, dl) in [(1u64, 1u64), (2, 0)] {
        let s = Shot { dl, ..shot(slot + k, 5, 10) };
        assert!(x.shots.put(s));
        sh.slot.store(slot + k - 1, Ordering::Relaxed); t.run(40); sh.slot.store(slot + k, Ordering::Relaxed); t.run(90);
        let v: Vec<_> = t.tries(id).into_iter().filter(|r| r["sl1"]["for"] == slot + k).collect();
        assert_eq!(v.len(), 8, "{:?}", sh.f47.sl1.skips.lock().unwrap());
        for r in &v { assert_eq!((r["deadline"].as_u64(), r["min_out"].as_u64()), (Some(s.end()), Some(s.min_out))); is_ours(&t, &w, &s, r, 110_000, 50_000, None); }
        assert!(v.iter().any(|r| r["slot"] == slot + k - 1) && v.iter().all(|r| r["slot"].as_u64().unwrap() <= slot + k), "none leaves in the slot after");
        assert_eq!(x.out.load(Ordering::SeqCst), slot + 2);
        // and they are not the other deadline's
        let o = Shot { dl: 1 - dl, ..s }; let sig = v[0]["sig"].as_str().unwrap();
        assert!(!t.tips[v[0]["path"].as_str().unwrap()].iter().any(|l| want(&w, &o, 110_000, 50_000, *l, None) == sig));
    }
    x90::del(id);
    t.end();
    lat::test_book(0, None);
}

/// THE CAPS IN NUMBERS (BUILD.md): what is left before the arm goes back to log, for a size of 0.30 and 0.49 under a loss cap of 0.50 and 1.00
#[test]
fn dip108_the_caps_in_numbers() {
    let k = |loss: u64| CapKeys { fills: 60, fees: 300_000_000, loss };
    const M: i64 = 1_000_000;
    for (size, loss, most) in [(300_000_000u64, 500_000_000u64, 200i64), (490_000_000, 500_000_000, 10), (300_000_000, 1_000_000_000, 700), (490_000_000, 1_000_000_000, 510)] {
        let k = k(loss); let m: Pk = [7; 32];
        // a net loss up to `most` thousandths leaves room for one more buy; one lamport more: over, with nothing open
        let mut c = Caps { realized: -most * M, ..Default::default() }; assert!(c.room(&k, size) && c.over(&k, size).is_none(), "{size} {loss}");
        c.realized -= 1; assert!(!c.room(&k, size) && c.over(&k, size).unwrap().0 == "sl1_loss_cap");
        // the buy that still fits is lost whole: exactly the cap, never more
        let mut c = Caps { realized: -most * M, ..Default::default() }; c.fill(&m, size);
        assert!(!c.room(&k, 1_000_000) && c.over(&k, size).is_none(), "while it is open its result is waited for");
        c.result(&m, -(size as i64)); assert_eq!((c.lost(), c.over(&k, size).unwrap().0), (loss as i64, "sl1_loss_cap"));
        // a win makes room for as much
        let mut c = Caps { realized: 100 * M, ..Default::default() }; assert!(c.room(&k, size)); c.realized = (100 - 100 - most) * M; assert!(c.room(&k, size));
        // the fees of failed tries never touch the loss cap, nor the other way round
        let mut c = Caps { realized: -most * M, fees: 299_999_999, ..Default::default() }; assert!(c.over(&k, size).is_none()); c.failed(1); assert_eq!(c.over(&k, size).unwrap().0, "sl1_fee_cap");
        // a position an earlier engine left open is lost whole
        let c = Caps { orphan: size, ..Default::default() }; assert_eq!(c.room(&k, size), size * 2 <= loss);
    }
    // in the engine: 0.49 with a cap of 1.00 goes on behind a loss of 0.10; with 0.50 it is over
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    for (cap, mode) in [("1.0", M3::Live), ("0.5", M3::Log)] {
        let mut c = live("num", &format!(r#""sl1_size": 0.49, "sl1_loss_cap": {cap}"#));
        assert_eq!((c.p.x90.arms[SL1].k.size, c.p.x90.arms[SL1].k.loss_cap), (490_000_000, (cap.parse::<f64>().unwrap() * 1e9) as u64));
        c.p.sl1.lv.caps.as_mut().unwrap().realized = -100_000_000; c.p.sl1_tick(); c.drain();
        assert_eq!(c.p.sl1.mode, mode); let _ = std::fs::remove_file(caps_file("num"));
    }
}

/// THE LAUNCH RUN'S FIRST SALE WHILE WE HOLD: two records at the most a position; nothing without the key; nothing happens because of it
#[test]
fn dip108_group_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (r1, r2, r3): (Pk, Pk, Pk) = ([0xD1; 32], [0xD2; 32], [0xD3; 32]);
    let run = |on: bool, bb: bool| -> Ctx {
        let mut c = live("grp", if on { r#""sl1_group_log": "log""# } else { "" });
        if bb { c.p.bb89_apply(super::super::super::ps89_bb::ctl_parse(br#"{"bundlebait": "log"}"#), "t"); c.drain(); }
        let mut z = c.token(90, 1000, &[]);
        // the create and three buys right behind it, each its own payer; then a hole and the named holder
        let mut t = Tk::new(7); c.launches.insert(t.mint, t.launch.clone());
        let dev = t.buy([0x11; 32], S / 2); let cr = t.create(); let mk = |i: u64, m: &Pk| { let mut s = [0u8; 64]; s[..8].copy_from_slice(&i.to_be_bytes()); s[8] = 0xC0; s[17..49].copy_from_slice(m); s };
        c.tx_sig(1001, 10, mk(1, &t.mint), cr.creator, vec![dev], vec![cr.clone()]);
        for (i, k) in [r1, r2, r3].into_iter().enumerate() { let e = t.buy_tok(k, pct(2.0)); c.tx_sig(1001, 11 + i as u64, mk(2 + i as u64, &t.mint), k, vec![e], vec![]); }
        let e = t.buy_tok(H, pct(5.0)); tb(&mut c, 1001, 50, e, HA, pct(5.0));
        let e = t.buy_tok(X, pct(3.0)); c.tx(1002, 5, vec![e], vec![]);
        // a member's sale before we hold: not counted
        let e = t.sell_tok(r3, pct(0.7)); c.tx(1002, 6, vec![e], vec![]);
        fill(&mut c, &mut z, &mut t, 1005);
        let n = c.cmds.len();
        // while we hold: a stranger, the named holder: nothing; r1 a little: the first; r2 a little: nothing more; r2 0.6 %: the first big one; r3: nothing
        for (i, (k, p)) in [(X, 1.0), (r1, 0.1), (r2, 0.2), (r2, 0.6), (r3, 1.0), (cr.creator, 0.01)].into_iter().enumerate() { let e = t.sell_tok(k, pct(p)); c.tx(1006, 5 + i as u64, vec![e], vec![]); }
        assert!(c.p.pos[&t.mint].exit.is_none() && c.cmds.len() == n, "nothing is done about it");
        c
    };
    let c = run(true, true);
    let g = c.ev("sl1_group"); assert_eq!(g.len(), 1);
    assert_eq!((g[0]["known"].as_bool(), g[0]["whole"].as_bool(), &g[0]["run"], &g[0]["named"], g[0]["land"].as_u64()), (Some(true), Some(true), &serde_json::json!([b58(&r1), b58(&r2), b58(&r3)]), &serde_json::json!([b58(&H)]), Some(1005)), "{}", g[0]);
    let v = c.ev("sl1_group_sale"); assert_eq!(v.len(), 2, "{v:?}");
    assert_eq!((v[0]["user"].as_str(), v[0]["first"].as_bool(), v[0]["held"].as_u64(), v[0]["idx"].as_u64(), v[0]["launcher"].as_bool()), (Some(b58(&r1).as_str()), Some(true), Some(1), Some(6), Some(false)), "{}", v[0]);
    assert_eq!((v[1]["user"].as_str(), v[1]["first"].as_bool(), v[1]["idx"].as_u64(), v[1]["pct"].as_f64()), (Some(b58(&r2).as_str()), Some(false), Some(8), Some(0.6)));
    // our result at that moment, worked out by hand from the record's own curve
    let f = |k: &str| v[0][k].as_u64().unwrap() as f64; let p = &c.p.pos.values().next().unwrap();
    assert_eq!((f("tokens") as u64, f("spend") as u64), (p.tokens, 250_000_000));
    let by_hand = (f("tokens") * f("vsol") / (f("vtok") + f("tokens")) * 0.9875 - f("spend")) / 1e9;
    assert!((v[0]["open"].as_f64().unwrap() - by_hand).abs() < 1e-6, "{by_hand} {}", v[0]);
    // no key: not one record; the launch run is not kept (BUNDLEBAIT off): said, and nothing is guessed
    let c = run(false, true); assert!(c.ev("sl1_group").is_empty() && c.ev("sl1_group_sale").is_empty() && c.p.sl1.lv.grp.is_empty());
    let c = run(true, false); let g = c.ev("sl1_group"); assert_eq!((g.len(), g[0]["known"].as_bool(), g[0]["bundlebait"].as_bool(), c.ev("sl1_group_sale").len()), (1, Some(false), Some(false), 0));
    let _ = std::fs::remove_file(caps_file("grp"));
}

/// "sl1_inflight": "free" AS IT IS SINCE dip102 (found here, not changed): it frees BOTH only from a try the main loop has not heard of; one that is registered still
/// holds the coin to the end of its last slot. No way around the longer wait of BOTH with "sl1_deadline_slots": 1
#[test]
fn dip108_free_does_not_free_a_registered_try() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    for dl in [0u64, 1] {
        let mut c = live("free", &format!(r#""sl1_inflight": "free", "sl1_deadline_slots": {dl}"#));
        let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]);
        give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint]; try_out(&mut c, w, t.mint, 1003, 1004 + dl); c.p.drain_atts();
        let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned();
        assert_eq!(c.p.x90_gate(SR1, &t.mint, 1003, t.v, true, &lo, &|_| false).err().map(|e| e.0), Some("blocked_inflight"));
        let _ = std::fs::remove_file(caps_file("free"));
    }
}

/// FOR THE SIMULATOR (by hand; program/snipe-guard-svm/tests/sl1_late108.rs): tries of the neighbouring coin-slots 1,001 and 1,002, each good for a slot longer
/// and not, built by the sender's own `try_tx`. DIP96_SVM = the folder with dip102_dump_svm's tx.txt, DIP96_FIX as there
#[test]
#[ignore]
fn dip108_dump_svm() {
    let dir = std::env::var("DIP96_SVM").expect("DIP96_SVM: the output folder");
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(std::env::var("DIP96_FIX").expect("DIP96_FIX")).unwrap()).unwrap();
    use base64::Engine as _;
    let a: Vec<Pk> = j["accounts"].as_array().unwrap().iter().map(|x| arbx::tx::pk(x.as_str().unwrap())).collect();
    let curve = base64::engine::general_purpose::STANDARD.decode(j["snap"][b58(&a[5])]["data_b64"].as_str().unwrap()).unwrap();
    let u = |i: usize| u64::from_le_bytes(curve[i..i + 8].try_into().unwrap());
    let (vtok, vsol, user, mint) = (u(8), u(16), a[8], a[1]);
    let mut l = snipe_build::launch_from_target(mint, curve[49..81].try_into().unwrap()); l.buyback_fee_recipient = a[13];
    let mut w = gold::gold_win(5, true, None, 0);
    (w.mint, w.launch, w.spend) = (mint, l, 250_000_000);
    let b = (29_629_431_818_181f64 * 0.501).floor() as u64;
    let g = guard(ps84_guardcfg::program(), Some(arbx::fast::find_pda_fast(&[&[0xce, 0xb5, 0xc3, 0xbb, 0x6e, 0x5a, 0x49, 0x90]], &ps84_guardcfg::program()).0));
    let lane = (arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), 1_000_000);
    let mut out = String::new();
    // (name, coin-slot, slots longer, the price at the end of its s-2 against the recorded one: its limit is 8 % under that)
    for (n, slot, dl, p) in [("s1_dl0", 1_001u64, 0u64, 1.0f64), ("s1_dl1", 1_001, 1, 1.0), ("s2_dl0", 1_002, 0, 1.0), ("s2_dl1", 1_002, 1, 1.0), ("s2_dl1_low", 1_002, 1, 0.90)] {
        let vs = (vsol as f64 * p.sqrt()) as u64; let vt = (vtok as u128 * vsol as u128 / vs as u128) as u64;
        let (min_out, lim, _) = pl::limit_min_out(vs, vt, w.spend, arbx::presend::fee_rate(95, 30), 0.08).unwrap();
        let s = Shot { slot, min_out, acct: HA, b, lim, t0: 0, gap: 1, n: 8, sent: 1, stop: None, dl };
        let gt = try_tx(user, GuardEnc { disc: 15, op: 5, acct: false }, &w, &g, &s, t94::BH, (110_000, 50_000, Some(lane)), None, None, 0);
        assert!(gt.used && has_check(&gt.ixs, &gt.roles, &g, user, &s));
        let raw = build::sign(&build::compile_v0(user, &gt.ixs, t94::BH, &[], &[]).unwrap(), &sk());
        out += &format!("tx {n} {min_out} {}\n", raw.iter().map(|x| format!("{x:02x}")).collect::<String>());
    }
    std::fs::write(format!("{dir}/late108.txt"), out).unwrap();
}
