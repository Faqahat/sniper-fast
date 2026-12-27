// =====================================================================================================================
// dip110 engine tests: THE PER-ORDER BLOCKLIST FOR RE-ARM ALONE (control key "blocklist_send_ra": live | log; absent = as "blocklist_send" says, dip109).
//  * the real sender's thread, a window of every arm with a listed holder in it: the key moves RE-ARM's tries and no other's: not T2's, not BOTH's (SEER's window
//    is a re-arm window to that thread and in its records), not BOUNCER's / RECON's, not SELLER's (its own check reads "blocklist_send")
//  * the control file: absent, live, log, a bad word, gone again; the records, the filter state, the status and the run's end name it only once it is there
//  * what tells RE-ARM's window from BOTH's is so in the windows the engine itself makes
// =====================================================================================================================
use super::*;

const LISTED: Pk = [0x5Du8; 32];
fn files(tag: &str) -> (String, String) {
    let p = std::env::temp_dir().join(format!("dip110-bl-{}-{tag}.json", std::process::id())).display().to_string();
    std::fs::write(&p, serde_json::json!({"version": 3, "wallets": [{"w": b58(&LISTED), "why": "test"}]}).to_string()).unwrap();
    (p, std::env::temp_dir().join(format!("dip110-ctl-{}-{tag}.json", std::process::id())).display().to_string())
}
fn body(send: Option<&str>, ra: Option<&str>) -> String { let v: Vec<String> = [("blocklist_send", send), ("blocklist_send_ra", ra)].iter().filter_map(|(k, v)| v.map(|v| format!(r#""{k}": {v}"#))).collect(); format!("{{{}}}", v.join(", ")) }
const LIVE: Option<&str> = Some("\"live\"");
const LOG: Option<&str> = Some("\"log\"");

/// THE SENDER'S THREAD (dry): a window of each arm, all with a listed holder; every pair of the two keys
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip110_ra_alone_in_the_sender() {
    let _g = locks();
    const Z: u64 = 1_180_000;
    t94::book(Z);
    let (bl, ctl) = files("snd");
    std::fs::write(&ctl, body(LIVE, None)).unwrap();
    let mut t = t94::Th::new(t94::cfg_of(&["--presend-live-blocklist", &bl, "--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]), [None; 3]).await;
    assert!(t.cfg.blocklist_send);
    t.p.ledger_ctl_open();
    let sh = t.sh();
    let (mut id, mut k) = (11_100_000u64, 0u64);
    for (send, ra) in [(LIVE, None), (LOG, None), (LIVE, LOG), (LOG, LIVE), (LIVE, LIVE), (LOG, LOG), (LIVE, None), (LOG, LIVE), (LOG, None)] {
        std::fs::write(&ctl, body(send, ra)).unwrap(); t.p.ledger_ctl_check(true);
        k += 1; let slot = t94::at(Z, 0, 10 * k); sh.slot.store(slot, Ordering::Relaxed);
        let mut w = Vec::new();
        for (name, arm) in [("T2", 0u8), ("RA", 1), ("BOUNCER", x90::BN1 as u8 + 2), ("BOTH", SR1 as u8 + 2), ("RECON", x90::REC1 as u8 + 2)] {
            id += 1; let mut q = t.win(id, arm, slot, true); q.blk = Some((LISTED, 4.0)); t.push(q); w.push((name, id));
        }
        id += 1; let (mut q, x) = sl_win(&mut t, id, slot); q.blk = Some((LISTED, 4.0)); sh.f47.sl1.skips.lock().unwrap().clear(); assert!(x.shots.put(shot(slot + 1, 1, 4))); t.push(q);
        t.run(110);
        let what = format!("blocklist_send {send:?}, blocklist_send_ra {ra:?}");
        for (name, i) in &w {
            let live = (if *name == "RA" { ra.or(send) } else { send }) == LIVE;
            let held = t.ev("presend_live_blocklist_withheld", *i);
            assert!(!held.is_empty(), "{what}: {name}: its due tries are looked at");
            assert!(held.iter().all(|r| r["wallet"] == b58(&LISTED).as_str() && (r["log"] == true) != live && r["kind"] == if *name == "T2" { "T2" } else { "rearm" }), "{what}: {name}: {:?}", held.first());
            assert_eq!(t.tries(*i).is_empty(), live, "{what}: {name}: {} tries, {} records", t.tries(*i).len(), held.len());
            // the key is named on the records it decided, on no other
            assert!(held.iter().all(|r| (r["key"] == "blocklist_send_ra") == (*name == "RA" && ra.is_some())), "{what}: {name}: {:?}", held.first());
        }
        // (not every one of the 8 leaves beside five other windows: a lane keeps its reserve for them)
        let n = t.tries(id).len(); let no = sh.f47.sl1.skips.lock().unwrap().get("blocklist_withheld").copied().unwrap_or(0);
        assert!(if send == LIVE { n == 0 && no == 8 } else { n > 0 && no == 0 }, "{what}: SELLER follows \"blocklist_send\" alone: {n} tries, {no} withheld");
        sh.wins.lock().unwrap().clear(); t.run(3); x.shots.close();
        for (_, i) in &w { x90::del(*i); } x90::del(id);
    }
    // nobody listed on the coin: no key holds anything
    std::fs::write(&ctl, body(LIVE, LIVE)).unwrap(); t.p.ledger_ctl_check(true); let slot = t94::at(Z, 1, 10);
    assert_eq!(t.alone(id + 1, 1, slot, true, 3).len(), 3); assert!(t.ev("presend_live_blocklist_withheld", id + 1).is_empty());
    drop(sh); t.end(); lat::test_book(0, None);
    for f in [bl, ctl] { let _ = std::fs::remove_file(f); }
}

/// the control file, in the engine's loop
#[test]
fn dip110_the_control_key() {
    let _g = locks();
    let (bl, ctl) = files("ctl");
    let mk = |b: &str, more: &[&str]| { std::fs::write(&ctl, b).unwrap(); let mut f = vec!["--presend-live-blocklist", bl.as_str(), "--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", ctl.as_str()]; f.extend(FLAGS); f.extend(more); let mut c = Ctx::new("d110ctl", &f); c.p.ledger_ctl_open(); c.p.fs_refresh("control"); c.drain(); c };
    let set = |c: &mut Ctx, b: &str| { (c.recs, c.lines) = (vec![], vec![]); std::fs::write(&ctl, b).unwrap(); c.p.ledger_ctl_check(true); c.p.fs_refresh("control"); c.drain(); };
    let fs = |c: &Ctx| c.ev("presend_live_filter_state").last().map(|r| r["state"]["blocklist_send_ra"].clone());
    let mode = |c: &Ctx| c.ev("presend_live_ledger_mode").into_iter().find(|r| r.get("blocklist_send_ra").is_some()).map(|r| (r["was"]["blocklist_send_ra"].as_str().unwrap().to_string(), r["blocklist_send_ra"].as_str().unwrap().to_string()));
    let trace = |c: &mut Ctx| c.recs.iter().any(|r| r.to_string().contains("blocklist_send_ra")) || c.lines.iter().any(|l| l.contains("blocklist_send_ra")) || c.p.status().contains("blocklist_send_ra") || c.p.finish(1010, None).to_string().contains("blocklist_send_ra");
    // ABSENT, null: not one word of it anywhere
    for b in [body(LOG, None), body(LOG, Some("null")), body(LIVE, None)] { let mut c = mk(&b, &[]); assert!(!trace(&mut c), "{b}"); }
    // there from the start; in the file's own words
    let mut c = mk(&body(LOG, LIVE), &[]);
    assert_eq!((mode(&c), fs(&c)), (Some(("blocklist_send".into(), "live".into())), Some("live".into())));
    assert!(c.lines.iter().any(|l| l.contains("RA per-send blocklist blocklist_send -> live")), "{:?}", c.lines);
    assert!(!c.p.sh.bl_send_live.load(Ordering::SeqCst), "\"blocklist_send\" itself (T2, the state arms, SELLER, BT) is not touched");
    assert!(c.p.status().contains("BLOCKLIST PER-SEND LOG T2/re-arm") && c.p.status().contains("RE-ARM alone live"), "{}", c.p.status());
    // hot: to log, gone (follows again), a bad word (refused aloud, the old one stays, the other keys are applied)
    set(&mut c, &body(LIVE, LOG)); assert_eq!((mode(&c), fs(&c), c.p.sh.bl_send_live.load(Ordering::SeqCst)), (Some(("live".into(), "log".into())), Some("log".into()), true));
    set(&mut c, &body(LIVE, LOG)); assert!(c.ev("presend_live_ledger_mode").is_empty(), "nothing changed: nothing said");
    for bad in ["\"LIVE\"", "\"off\"", "true", "1", "\"\""] {
        set(&mut c, &body(LOG, LIVE)); set(&mut c, &body(LIVE, Some(bad)));
        let e: Vec<_> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == false).collect();
        assert!(e.len() == 1 && e[0]["key"] == "blocklist_send_ra" && c.lines.iter().any(|l| l.contains("\"blocklist_send_ra\" REFUSED")), "{bad}: {e:?}");
        assert_eq!((fs(&c), c.p.sh.bl_send_live.load(Ordering::SeqCst)), (Some("live".into()), true), "{bad}: it stays, the other key is applied");
    }
    set(&mut c, &body(LIVE, None)); assert_eq!((mode(&c), fs(&c)), (Some(("live".into(), "blocklist_send".into())), Some(serde_json::Value::Null)));
    set(&mut c, &body(LOG, None)); assert!(!trace(&mut c), "gone: not a word of it any more");
    // the run's end
    let mut c = mk(&body(LIVE, LOG), &[]); assert_eq!(c.p.finish(1010, None)["blocklist"]["send"]["ra"], "log");
    let mut c = mk(&body(LIVE, None), &[]); assert!(c.p.finish(1010, None)["blocklist"]["send"].get("ra").is_none());
    // the per-order check off at the start: the key does nothing, and says so
    let c = mk(&body(None, LIVE), &["--presend-live-blocklist-send", "off"]);
    assert_eq!((c.ev("presend_live_ledger_mode").into_iter().find_map(|r| r.get("blocklist_send_ra_ignored").cloned()), fs(&c)), (Some("needs --presend-live-blocklist-send".into()), Some(serde_json::Value::Null)));
    for f in [bl, ctl] { let _ = std::fs::remove_file(f); }
}

/// THE WINDOWS THE ENGINE MAKES: RE-ARM's own has `rearm` and no state arm behind its id; BOTH's and SELLER's have `rearm` too, and their arm. A listed wallet
/// that buys 3 % while they are open is written into each of them
#[test]
fn dip110_what_tells_them_apart() {
    let _g = locks();
    let (bl, _) = files("win");
    let mut f = vec!["--presend-live-blocklist", bl.as_str()]; f.extend(FLAGS);
    let mut c = Ctx::new("d110win", &f); c.p.d43_start();
    let mut z = c.token(200, 990, &[]);
    let sw = |c: &Ctx, m: &Pk| { let id = c.p.armed[m]; c.p.sh.wins.lock().unwrap().iter().find(|w| w.id == id).cloned().unwrap() };
    let listed = |c: &mut Ctx, t: &mut Tk, s: u64| { let e = t.buy_tok(LISTED, pct(4.0)); c.tx(s, 7, vec![e], vec![]); sw(c, &t.mint) };
    // RE-ARM: a holder of 7 % sells
    let mut t = c.token(1, 1000, &[(G, 8.0), (BAD, 7.0)]);
    let d = t.sell_tok(BAD, pct(7.0)); c.tx(1002, 5, vec![d], vec![]); c.clock(&mut z, 1003, 1005);
    let w = listed(&mut c, &mut t, 1005);
    assert!(w.rearm && c.p.rearm_w(w.id) && x90::get(w.id).is_none() && w.blk.is_some_and(|b| b.0 == LISTED), "RE-ARM's");
    // BOTH
    let mut t = c.token(2, 1010, &[(G, 8.0)]);
    let id = both(&mut c, &t, 1012); let w = listed(&mut c, &mut t, 1012);
    assert!(w.id == id && w.rearm && x90::get(id).is_some_and(|x| x.arm as usize == SR1) && w.blk.is_some_and(|b| b.0 == LISTED), "BOTH's");
    // (as in dip109: a listed wallet that held BEFORE BOTH's window opened and sits still is not in it: only his next trade, or the list read again, writes it)
    let mut t = c.token(3, 1020, &[(G, 8.0), (LISTED, 4.0)]); assert!(c.p.bl_send_hit(&t.mint).is_some_and(|b| b.0 == LISTED), "he holds it");
    let id = both(&mut c, &t, 1022); let w = sw(&c, &t.mint); assert!(w.id == id && w.blk.is_none(), "{:?}", w.blk);
    let e = t.buy_tok(LISTED, pct(0.1)); c.tx(1022, 7, vec![e], vec![]); assert!(sw(&c, &t.mint).blk.is_some_and(|b| b.0 == LISTED), "his next trade");
    let _ = std::fs::remove_file(bl);
}
