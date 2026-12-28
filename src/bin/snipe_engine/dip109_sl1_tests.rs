// =====================================================================================================================
// dip109 engine tests: SELLER after the independent review of dip108 (review 108). The helpers are dip102_sl1live_tests.rs's and dip108_sl1_tests.rs's.
//  * "sl1_loss_from": absent = "sum" = dip108's record, file and refusals; "peak": the cap counts from the run's best point, also over a restart; what is not
//    known of it is said; the numbers at 0.49 / 0.70
//  * "sl1_inflight": "free": BOTH's window arms while SELLER's tries are out, registered or not, good for one slot or two; the default waits as before. What that
//    may never cost: a second position on the coin, our account closed while any try can land, a second SELLER window behind its own tries
//  * a try that becomes due in the slot after its own is never made (review 108 LOW 5), in the taking and in the last look
// =====================================================================================================================
use super::*;

fn gate(c: &mut Ctx, a: usize, t: &Tk, slot: u64) -> Option<&'static str> { let l = c.launches.clone(); let lo = move |m: &Pk| l.get(m).cloned(); c.p.x90_gate(a, &t.mint, slot, t.v, true, &lo, &|_| false).err().map(|e| e.0) }
/// BOTH's window, armed as its core arms it: the gate, then the window
fn both(c: &mut Ctx, t: &Tk, slot: u64) -> u64 {
    assert_eq!(gate(c, SR1, t, slot), None);
    let l = c.launches[&t.mint].clone(); let w = c.p.x90_arm_live(SR1, t.mint, l, 0, H, slot - 1, slot + 2, (t.v, t.t, arbx::presend::fee_rate(95, 30), (slot, 1, 0)), None, serde_json::json!({}), serde_json::json!({})).unwrap();
    c.drain(); assert_eq!(c.p.armed[&t.mint], w); w
}
/// a try of window `w` landed and failed: our own transaction in a block
fn land_failed(c: &mut Ctx, sig: [u8; 64], slot: u64, idx: u64, fee: u64) {
    let x = arbx::feeds::ExecInfo { index: idx, fee, ok: false, trades: vec![], creates: vec![], mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(false), tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x)) };
    c.p.on_arrival(&a, slot); c.drain();
}
fn closes(c: &Ctx, m: &Pk) -> usize { c.cmds.iter().filter(|x| matches!(x, Cmd::Read { mint, why: Why::Close, .. } | Cmd::Close { mint } if mint == m) && !matches!(x, Cmd::Read { why, .. } if !matches!(why, Why::Close))).count() }

/// "sl1_inflight": "free" MEANS IT (review 108 MEDIUM 2; dip108's test of the old behaviour stood here): a try of SELLER's that is out, known to the main loop
/// or not, good for one slot or two, holds neither BOTH nor RA. "wait" (the default, and the key absent) = as before, to the end of its last slot
#[test]
fn dip109_free_holds_nobody() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut k = 0u8;
    for dl in [0u64, 1] { for reg in [false, true] { for key in ["free", "wait", ""] {
        k += 1; let tag = format!("fr{k}");
        let mut c = live(&tag, &format!(r#"{}"sl1_deadline_slots": {dl}"#, if key.is_empty() { String::new() } else { format!(r#""sl1_inflight": "{key}", "#) }));
        let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, k, 1000, 5.0, &[]); let end = 1004 + dl;
        give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint];
        if reg { try_out(&mut c, w, t.mint, 1003, end); c.p.drain_atts(); } else { shots(&c, w).out.store(end, Ordering::SeqCst); }
        if key == "free" {
            assert_eq!(gate(&mut c, SR1, &t, 1003), None, "dl {dl} reg {reg}"); c.drain();
            assert_eq!((why(&c, w).as_str(), c.p.quiet.get(&t.mint).copied().unwrap_or(0), c.p.sl1.lv.out[&t.mint], c.p.rearm_block(&t.mint)), ("superseded", 0, end, None), "RA is not held either");
            // OUR ACCOUNT waits for them all the same, and so does SELLER's own next window on the coin
            assert_eq!((c.p.sl1_last_out(&t.mint), close_due(end + 2, c.p.sl1_last_out(&t.mint), false, false), close_due(end + 3, c.p.sl1_last_out(&t.mint), false, false)), (end, false, true));
            for s in 1004..=end { c.clock(&mut z, s, s); assert_eq!((gate(&mut c, SL1, &t, s), gate(&mut c, SR1, &t, s)), (Some("blocked_inflight"), None), "slot {s}"); }
            c.clock(&mut z, end + 1, end + 1); assert_eq!(gate(&mut c, SL1, &t, end + 1), None);
        } else {
            assert_eq!(gate(&mut c, SR1, &t, 1003), Some("blocked_inflight"), "dl {dl} reg {reg}"); c.drain();
            assert_eq!((why(&c, w).as_str(), c.p.quiet[&t.mint], c.p.sl1.lv.out.len(), c.p.rearm_block(&t.mint)), ("superseded", end, 0, Some("inflight")));
            for s in 1004..=end { c.clock(&mut z, s, s); assert_eq!((gate(&mut c, SR1, &t, s), gate(&mut c, SL1, &t, s)), (Some("blocked_inflight"), Some("blocked_inflight")), "slot {s}"); }
            c.clock(&mut z, end + 1, end + 1); assert_eq!(gate(&mut c, SR1, &t, end + 1), None);
        }
        let _ = std::fs::remove_file(caps_file(&tag));
    } } }
}

/// BOTH ARE OUT ON ONE COIN ("free"): SELLER's late try buys, or BOTH's does. ONE position, of the arm that bought; the other window is over and its landed
/// try costs its fee, in its own arm's caps; our account is not read for its close before the last slot EITHER arm's tries can land in
#[test]
fn dip109_free_one_position_whoever_buys() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut k = 0u8;
    for dl in [0u64, 1] { for seller_first in [true, false] {
        k += 1; let tag = format!("fo{k}");
        let mut c = live(&tag, &format!(r#""sl1_inflight": "free", "sl1_deadline_slots": {dl}"#));
        let mut z = c.token(90, 1000, &[]); let mut t = coin(&mut c, k, 1000, 5.0, &[]); let end = 1004 + dl;
        give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let ws = c.p.armed[&t.mint]; let ss = try_out(&mut c, ws, t.mint, 1003, end); c.p.drain_atts();
        let wb = both(&mut c, &t, 1003); assert_eq!(why(&c, ws), "superseded");
        let sb = c.attempt(wb, t.mint, 1003);     // (a try of BOTH's: good until 1004)
        assert_eq!((c.p.quiet[&t.mint], c.p.sl1.lv.out[&t.mint], c.p.sl1_last_out(&t.mint)), (1004, end, end));
        let (buys, fails, w) = if seller_first { (ss, sb, ws) } else { (sb, ss, wb) };
        c.fill(&mut t, buys, 1004, 9, 240_000_000);
        assert_eq!((c.p.pos.len(), c.p.pos[&t.mint].w, c.p.x90_arm_of(c.p.pos[&t.mint].w)), (1, w, Some(if seller_first { SL1 } else { SR1 })), "dl {dl}");
        let fees = |c: &Ctx| (c.p.sl1.lv.caps.as_ref().unwrap().fees, c.p.sl1.lv.caps.as_ref().unwrap().fills); let f0 = fees(&c);
        // the other arm's try lands behind it in the same slot: the account is there already: it fails, one fee, no second position
        land_failed(&mut c, fails, 1004, 10, 10_500);
        // (the fee booked is the one noted at the signing; a try made up here has none: 5,120)
        assert_eq!((c.p.pos.len(), c.p.pos[&t.mint].w, fees(&c)), (1, w, (f0.0 + if seller_first { 0 } else { 5_120 }, seller_first as u64)));
        c.p.tick(1004, None); c.drain();
        assert!(c.p.sh.pause_pos.load(Ordering::Relaxed), "nothing more of any arm leaves while it is open");
        assert!(gate(&mut c, SR1, &t, 1004).is_some() && gate(&mut c, SL1, &t, 1004).is_some(), "and no arm takes the coin");
        let _ = std::fs::remove_file(caps_file(&tag));
    } }
}

/// THE ACCOUNT ITSELF: an empty account of ours on the coin (a position sold, the account kept open) is read for its close only behind the last slot of every
/// try, SELLER's own mark included; not one slot earlier; and the run's end waits for it too
#[test]
fn dip109_free_never_closes_the_account_early() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    for dl in [0u64, 1] {
        let tag = format!("fc{dl}");
        let mut c = live(&tag, &format!(r#""sl1_inflight": "free", "sl1_deadline_slots": {dl}"#));
        let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]); let end = 1004 + dl;
        give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint]; try_out(&mut c, w, t.mint, 1003, end); c.p.drain_atts();
        c.p.disarm(w, "superseded"); c.drain();
        assert!(!c.p.quiet.contains_key(&t.mint) || c.p.quiet[&t.mint] == 0, "nothing in the engine's own marks says it");
        c.p.atas.insert(t.mint, Ata { st: AtaSt::Idle, not_before: None, min_slot: 1003, reads: 0, closes: 0 });
        assert_eq!(c.p.end_list().into_iter().find(|x| x.0 == t.mint).map(|x| x.1), Some(end), "the run's end reads it at a node that has seen the last try's slot");
        // (the same when the window itself is settled and forgotten: then only SELLER's own mark says it)
        { let k = c.p.wins.remove(&w).unwrap(); assert_eq!(c.p.end_list().into_iter().find(|x| x.0 == t.mint).map(|x| x.1), Some(end), "without the window"); c.p.wins.insert(w, k); }
        for s in 1004..=end + 2 { c.p.tick(s, None); c.drain(); assert_eq!(closes(&c, &t.mint), 0, "slot {s}: a try for {end} could still be told"); }
        c.p.tick(end + 3, None); c.drain(); assert_eq!(closes(&c, &t.mint), 1);
        assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Read { mint, min_slot, why: Why::Close, .. } if *mint == t.mint && *min_slot == end)), "and that read must have reached the last slot too");
        // the marks do not pile up: long gone ones go, the one of an open account stays
        let m: Pk = [0x44; 32]; c.p.sl1.lv.out.insert(m, 1_000); c.p.sl1_out_sweep(1_300); assert_eq!(c.p.sl1.lv.out.len(), 2);
        c.p.sl1_out_sweep(1_301); assert!(!c.p.sl1.lv.out.contains_key(&m) && c.p.sl1.lv.out.contains_key(&t.mint));
        c.p.sl1_out_sweep(9_000); assert!(c.p.sl1.lv.out.contains_key(&t.mint), "its account is open"); c.p.atas.remove(&t.mint); c.p.sl1_out_sweep(9_000); assert!(c.p.sl1.lv.out.is_empty());
        let _ = std::fs::remove_file(caps_file(&tag));
    }
}

/// with "free" the other arms' own tries still hold everybody, SELLER too; a window of another arm never marks SELLER's side
#[test]
fn dip109_free_only_sellers_own_marks() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("fm", r#""sl1_inflight": "free""#);
    let mut z = c.token(90, 1000, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]); c.clock(&mut z, 1001, 1003);
    let wb = both(&mut c, &t, 1003); c.attempt(wb, t.mint, 1003); c.p.disarm(wb, "ended"); c.drain();
    assert!(c.p.quiet[&t.mint] >= 1004 && c.p.sl1.lv.out.is_empty());
    let q = c.p.quiet[&t.mint];
    c.clock(&mut z, q, q); assert_eq!((gate(&mut c, SL1, &t, q), gate(&mut c, SR1, &t, q)), (Some("blocked_inflight"), Some("blocked_inflight")));
    c.clock(&mut z, q + 1, q + 1); assert_eq!((gate(&mut c, SL1, &t, q + 1), gate(&mut c, SR1, &t, q + 1)), (None, None));
    let _ = std::fs::remove_file(caps_file("fm"));
}

// ------------------------------------------------------------------------------------------------------------ the loss cap
#[test]
fn dip109_loss_from_keys() {
    let d = LKeys::default(); assert!(!d.peak && !d.caps().peak);
    let c = parse(r#"{"sl1": "live", "sl1_loss_from": "peak"}"#).unwrap(); assert!(c.errs.is_empty() && c.k.l.peak && c.k.l.caps().peak);
    assert!(!parse(r#"{"sl1": "live", "sl1_loss_from": "sum"}"#).unwrap().k.l.peak && !parse(r#"{"sl1": "live"}"#).unwrap().k.l.peak);
    // a bad value: refused aloud, the one in force stays (peak stays peak: the cap never gets looser by a slip of the pen)
    for b in [r#""top""#, "true", "1", "0.7", r#""Peak""#, r#""""#] {
        let e = ctl_parse(format!(r#"{{"sl1": "live", "sl1_loss_from": {b}, "sl1_place": 7}}"#).as_bytes(), &c.k, S).unwrap();
        assert!(e.errs.len() == 1 && e.errs[0].0 == "sl1_loss_from" && e.k.l.peak && e.k.b.place == 7, "{b}: {:?}", e.errs);
    }
    // null = absent = "sum", as for every key
    let e = ctl_parse(br#"{"sl1": "live", "sl1_loss_from": null}"#, &c.k, S).unwrap(); assert!(e.errs.is_empty() && !e.k.l.peak);
    // in the state only while it is not at the default
    let has = |k: &LKeys| k.state2().iter().find(|x| x.0 == "sl1_loss_from").unwrap().1.clone();
    assert_eq!((has(&d), has(&c.k.l)), ("sum".into(), "peak".into()));
    let st = |j: &str| parse(j).unwrap().k.state().into_iter().map(|x| x.0).collect::<Vec<_>>();
    assert!(!st(r#"{"sl1": "live"}"#).contains(&"sl1_loss_from") && !st(r#"{"sl1": "live", "sl1_loss_from": "sum"}"#).contains(&"sl1_loss_from") && st(r#"{"sl1": "live", "sl1_loss_from": "peak"}"#).contains(&"sl1_loss_from"));
}

/// ABSENT OR "sum": every record, line and the caps file are what they were; and the same walk of results with "peak"
#[test]
fn dip109_loss_from_in_the_engine() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const M: i64 = 1_000_000;
    // the run's result walks: +450, then down; -> where the arm went back to log (thousandths), the records, the file
    let walk = |tag: &str, more: &str, steps: &[i64]| -> (Vec<(i64, M3)>, Vec<String>, String, Vec<String>) {
        let mut c = live(tag, &format!(r#""sl1_size": 0.49, "sl1_loss_cap": 0.7{more}"#));
        let mut v = Vec::new(); let m: Pk = [0x77; 32];
        for s in steps { { let k = c.p.sl1.lv.caps.as_mut().unwrap(); k.fill(&m, 490_000_000); k.result(&m, s * M); } c.p.sl1_lv_save(); c.p.sl1_tick(); c.drain(); v.push((c.p.sl1.lv.caps.as_ref().unwrap().realized / M, c.p.sl1.mode)); }
        let f = std::fs::read_to_string(caps_file(tag)).unwrap(); let r = plain(&c); let l = c.lines.clone(); let _ = std::fs::remove_file(caps_file(tag)); (v, r, f, l)
    };
    const DOWN: [i64; 8] = [450, -100, -100, -10, -1, -390, -59, -1];
    let (v, r0, f0, l0) = walk("lfs", "", &DOWN);
    assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), vec![450, 350, 250, 240, 239, -151, -210, -211]);
    assert!(v.iter().take(7).all(|x| x.1 == M3::Live) && v[7].1 == M3::Log, "\"sum\": on until 0.21 under the start, 0.66 under the peak: {v:?}");
    let (v2, r1, f1, l1) = walk("lfs", r#", "sl1_loss_from": "sum""#, &DOWN);
    assert_eq!((v2, r1, f1, l1), (v, r0.clone(), f0.clone(), l0.clone()), "\"sum\" said = not said, to the letter");
    assert!(!f0.contains("best") && !r0.iter().any(|x| x.contains("loss_from") || x.contains("best")) && !l0.iter().any(|x| x.contains("best point")), "the file and the records know nothing of the key: {f0}");
    let (v, r, f, l) = walk("lfp", r#", "sl1_loss_from": "peak""#, &DOWN);
    assert!(v[..4].iter().all(|x| x.1 == M3::Live) && v[4..].iter().all(|x| x.1 == M3::Log), "\"peak\": over at +0.239: 0.211 given back, a further 0.49 does not fit under 0.70: {v:?}");
    assert!(f.contains("\nbest 450000000\n") && r.iter().any(|x| x.contains(r#""sl1_loss_from":"peak""#)) && r.iter().any(|x| x.contains(r#""ev":"sl1_loss_from""#) && x.contains(r#""known":true"#)), "{f}");
    // what the monitor reads each minute (dipmon: d100sl1.go)
    let j = |more: &str| { let mut c = live("lfj", &format!(r#""sl1_size": 0.49, "sl1_loss_cap": 0.7{more}"#)); { let k = c.p.sl1.lv.caps.as_mut().unwrap(); k.fill(&[1; 32], 1); k.result(&[1; 32], 300 * M); k.result(&[1; 32], -50 * M); } let j = c.p.sl1_lv_json(); let _ = std::fs::remove_file(caps_file("lfj")); j };
    let (a, b) = (j(""), j(r#", "sl1_loss_from": "peak""#));
    assert!(a["limits"].get("loss_from").is_none() && a["caps"].get("best").is_none() && b["limits"]["loss_from"] == "peak" && b["caps"]["best"] == 300 * M && b["caps"]["realized"] == 250 * M, "{a} {b}");
    assert!(l.iter().any(|x| x.contains("lost 0.2110 from the run's best point +0.4500 of 0.7000 SOL: a further buy of 0.4900 does not fit under it")) && l.iter().any(|x| x.contains("0.700 SOL loss from the run's best point")), "{l:?}");
    // from the start on, never above zero: both rules are the same cap
    const FLAT: [i64; 3] = [-100, -110, -1];
    let (a, b) = (walk("lfa", "", &FLAT).0, walk("lfb", r#", "sl1_loss_from": "peak""#, &FLAT).0);
    assert_eq!((a.clone(), b), (vec![(-100, M3::Live), (-210, M3::Live), (-211, M3::Log)], a));
}

/// A RESTART goes on from the same best point; one that was never written down is said, and is not a reason to count from nothing
#[test]
fn dip109_the_best_point_over_a_restart() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const M: i64 = 1_000_000; let m: Pk = [0x77; 32];
    let peak = r#""sl1_size": 0.49, "sl1_loss_cap": 0.7, "sl1_loss_from": "peak""#; let sum = r#""sl1_size": 0.49, "sl1_loss_cap": 0.7"#;
    let step = |c: &mut Ctx, s: i64| { { let k = c.p.sl1.lv.caps.as_mut().unwrap(); k.fill(&m, 490_000_000); k.result(&m, s * M); } c.p.sl1_lv_save(); c.p.sl1_tick(); c.drain(); c.p.sl1.mode };
    // (a second engine on the same caps file: `live` takes a fresh one)
    let again = |tag: &str, j: &str| { let mut c = Ctx::new(&format!("d109{tag}"), &FLAGS); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.sl1.lv.caps_path = Some(caps_file(tag)); key(&mut c, &format!(r#""sl1": "log", {j}"#)); key(&mut c, &format!(r#""sl1": "live", {j}"#)); c };
    let said = |c: &Ctx| c.ev("sl1_loss_from").pop().map(|r| (r["best"].as_i64().unwrap() / M, r["known"].as_bool().unwrap(), r["start"].as_u64().unwrap()));
    { let mut c = live("br", peak); assert_eq!(said(&c), Some((0, true, 1))); assert_eq!((step(&mut c, 450), step(&mut c, -150)), (M3::Live, M3::Live)); }
    let mut c = again("br", peak);
    assert_eq!((c.p.sl1.mode, said(&c), c.p.sl1.lv.caps.as_ref().unwrap().best), (M3::Live, Some((450, true, 2)), 450 * M), "it stands at +0.30 and knows of +0.45");
    assert_eq!((step(&mut c, -60), step(&mut c, -1)), (M3::Live, M3::Log), "over at +0.239 as without the restart");
    // the peak rule first asked for by a later engine: the best point before is not known: said, and the result at that start is the best known
    let _ = std::fs::remove_file(caps_file("br"));
    { let mut c = live("br", sum); step(&mut c, 450); step(&mut c, -150); }
    assert!(!std::fs::read_to_string(caps_file("br")).unwrap().contains("best"));
    let mut c = again("br", peak);
    assert_eq!((c.p.sl1.mode, said(&c)), (M3::Live, Some((300, false, 2)))); assert!(c.lines.iter().any(|l| l.contains("NOT KNOWN before this engine start")), "{:?}", c.lines);
    assert_eq!((step(&mut c, -210), step(&mut c, -1)), (M3::Live, M3::Log), "0.21 under +0.30");
    // changed while it is live: the engine has kept the best point all along
    let _ = std::fs::remove_file(caps_file("br"));
    let mut c = live("br", sum); step(&mut c, 450); assert_eq!(step(&mut c, -240), M3::Live);
    key(&mut c, &format!(r#""sl1": "live", {peak}"#)); c.p.sl1_tick(); c.drain();
    assert_eq!((said(&c), c.p.sl1.mode), (Some((450, true, 1)), M3::Log), "0.24 given back: no further 0.49 under 0.70: {:?}", c.lines.last());
    // asked for while it is back at log: in the file from then on, an engine that ends there leaves it to the next one
    let _ = std::fs::remove_file(caps_file("br"));
    let mut c = live("br", sum); step(&mut c, 450); step(&mut c, -100); key(&mut c, &format!(r#""sl1": "log", {sum}"#)); assert!(!std::fs::read_to_string(caps_file("br")).unwrap().contains("best"));
    key(&mut c, &format!(r#""sl1": "log", {peak}"#)); assert_eq!((c.p.sl1.mode, said(&c)), (M3::Log, Some((450, true, 1))));
    assert!(std::fs::read_to_string(caps_file("br")).unwrap().contains("\nbest 450000000\n"));
    let _ = std::fs::remove_file(caps_file("br"));
}

// ------------------------------------------------------------------------------------------------------------ review 108 LOW 5
/// A TRY THAT BECOMES DUE IN THE SLOT AFTER ITS OWN is never made, though it would still be good there: not taken from the coin-slot's queue (the sender's clock
/// passes into S + 1 in the middle of the eight), and a try taken in S whose slot goes by before the last look is refused ("sl1_slot_over")
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip109_no_try_in_the_slot_after() {
    let _g = locks();
    const Z: u64 = 1_140_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await;
    let sh = t.sh();
    let slot = t94::at(Z, 0, 10);
    // ---- the sender's thread: 8 tries 30 ms apart for slot + 1, each good until slot + 2; the clock enters slot + 2 after some of them
    let id = 10_900_010u64;
    let (w, x) = sl_win(&mut t, id, slot + 4);
    let s = Shot { dl: 1, ..shot(slot + 1, 5, 30) };
    assert!(x.shots.put(s) && s.end() == slot + 2);
    sh.slot.store(slot, Ordering::Relaxed);
    t.push(w.clone());
    t.run(40); sh.slot.store(slot + 1, Ordering::Relaxed); t.run(60); sh.slot.store(slot + 2, Ordering::Relaxed);
    let n = t.tries(id).len(); assert!((2..7).contains(&n), "some have left, some are not due yet: {n}");
    t.run(260);
    let v = t.tries(id);
    assert!(v.len() <= n + 1 && v.iter().all(|r| r["slot"].as_u64().unwrap() <= slot + 1 && r["deadline"] == slot + 2), "{n} before, {} after: {:?}", v.len(), v.iter().map(|r| r["slot"].as_u64()).collect::<Vec<_>>());
    x90::del(id); sh.wins.lock().unwrap().retain(|q| q.id != id); x.shots.close();
    // ---- the last look: the same try, taken while its slot was on, looked at in slot + 2
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 1000000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(400.0, 100) }]);
    let mut sc = SCfg { cfg: t.cfg.clone(), user: sk().verifying_key().to_bytes(), key: sk(), guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    let mut id = 10_900_100u64;
    for (clock, want, no) in [(slot, 1usize, 0u64), (slot + 1, 1, 0), (slot + 2, 0, 1), (slot + 3, 0, 1)] {
        id += 1;
        let (w, x) = sl_win(&mut t, id, slot + 4);
        let s = Shot { dl: 1, sent: 1, ..shot(slot + 1, 0, 1) };
        assert!(x.shots.put(s));
        sh.f47.sl1.skips.lock().unwrap().clear();
        sh.slot.store(clock, Ordering::Relaxed);
        let ((out, orx), (atx, _arx)) = (crossbeam_channel::unbounded(), crossbeam_channel::unbounded());
        let (mut q, mut global) = (vec![Job { w, x: x.clone(), s, arm: SL1 }], send::TokenBucket::new(400.0, 100));
        send_pass(&sh, &mut Default::default(), &mut sc, &mut global, &out, &atx, &mut q, None, &FxHashMap::default(), &mut Vec::new(), &mut Vec::new(), &mut FxHashMap::default());
        x90::del(id);
        let made = orx.try_iter().filter_map(POut::rec).filter(|r| r["ev"] == "presend_attempt").count();
        assert_eq!((made, sh.f47.sl1.skips.lock().unwrap().get("sl1_slot_over").copied().unwrap_or(0)), (want, no), "the clock at slot + {}", clock - slot);
        // (one that is refused there leaves no mark either: nothing of it can land)
        assert_eq!(x.out.load(Ordering::SeqCst), if want == 1 { slot + 2 } else { 0 });
    }
    t.end();
    lat::test_book(0, None);
}

/// FOR THE SIMULATOR (by hand; program/snipe-guard-svm/tests/sl1_live102.rs, `sl1_free109_two_arms_one_account`): the tries of TWO ARMS on one coin at the same
/// time ("sl1_inflight": "free"). SELLER's stand in dip108's file; here BOTH's own, built by the function the shared sender builds every state-arm try with:
/// "b_dl" = our guard with the slot alone, "b_fl" = with 8 holder floors, for the slots 1,001 and 1,002 (each good a slot longer, as the run's deadline)
#[test]
#[ignore]
fn dip109_dump_svm() {
    let dir = std::env::var("DIP96_SVM").expect("DIP96_SVM: the output folder");
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(std::env::var("DIP96_FIX").expect("DIP96_FIX")).unwrap()).unwrap();
    use base64::Engine as _;
    let a: Vec<Pk> = j["accounts"].as_array().unwrap().iter().map(|x| arbx::tx::pk(x.as_str().unwrap())).collect();
    let curve = base64::engine::general_purpose::STANDARD.decode(j["snap"][b58(&a[5])]["data_b64"].as_str().unwrap()).unwrap();
    let u = |i: usize| u64::from_le_bytes(curve[i..i + 8].try_into().unwrap());
    let (vtok, vsol, user, mint) = (u(8), u(16), a[8], a[1]);
    let mut l = snipe_build::launch_from_target(mint, curve[49..81].try_into().unwrap()); l.buyback_fee_recipient = a[13];
    let mut w = gold::gold_win(6, true, None, 0);
    (w.mint, w.launch, w.spend) = (mint, l, 490_000_000);
    let mut g = guard(ps84_guardcfg::program(), Some(arbx::fast::find_pda_fast(&[&[0xce, 0xb5, 0xc3, 0xbb, 0x6e, 0x5a, 0x49, 0x90]], &ps84_guardcfg::program()).0));
    let mut h = ps43_guard::HSet { t_snap: arbx::fast::mono_ns(), ..Default::default() };
    let mut out = String::new();
    for i in 0..8u8 { h.f[i as usize] = ([0xC0 + i; 32], 5_000_000 + i as u32, [0xD0 + i; 32]); h.n = i + 1; out += &format!("holder {} {}\n", b58(&[0xC0 + i; 32]), 5_000_000 + i as u64); }
    let lane = (arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), 1_000_000);
    let (min_out, _, _) = pl::limit_min_out(vsol, vtok, w.spend, arbx::presend::fee_rate(95, 30), 0.12).unwrap();
    for (n, floors, slot) in [("b1_dl", false, 1_001u64), ("b2_dl", false, 1_002), ("b1_fl", true, 1_001), ("b2_fl", true, 1_002)] {
        g.mode = if floors { ps43_guard::Mode::Holders } else { ps43_guard::Mode::Deadline };
        (g.n, g.theta, g.max_leavers, g.min_pct) = if floors { (8, 0.9, 2, 0.3) } else { (1, 1.0, 0, 0.0) };
        let gt = ps43_guard::try_ixs_k79(Some(&g), w.id, w.rearm, false, &h, arbx::fast::mono_ns(), user, slot + 1, t94::BH, None, usize::MAX, None, &[], &[], |_| unreachable!("our own guard"), |gix| {
            let (mut i, r) = att_ixs_fee(user, &w, min_out, 150_000, 50_000, gix, Some(lane)); speed16::add_ll(&mut i, speed16::loaded_limit()); (i, r) });
        assert!(gt.used && gt.nf == if floors { 8 } else { 0 }, "{n}: {}", gt.nf);
        let raw = build::sign(&build::compile_v0(user, &gt.ixs, t94::BH, &[], &[]).unwrap(), &sk());
        assert!(raw.len() <= 1232);
        out += &format!("tx {n} {min_out} {}\n", raw.iter().map(|x| format!("{x:02x}")).collect::<String>());
    }
    std::fs::write(format!("{dir}/free109.txt"), out).unwrap();
}

/// dip110: SELLER without its own caps ("off"), and the run's limits that then hold it alone
#[path = "dip110_sl1_tests.rs"]
mod dip110_sl1_tests;
/// dip110: the per-order blocklist for RE-ARM alone ("blocklist_send_ra")
#[path = "dip110_blocklist_tests.rs"]
mod dip110_blocklist_tests;
