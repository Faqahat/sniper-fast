// =====================================================================================================================
// dip110 engine tests: SELLER WITHOUT ITS OWN CAPS ("sl1_max_fills" / "sl1_fee_cap" / "sl1_loss_cap": "off"). The helpers are dip102's, dip108's and dip109's.
//  * the keys: "off" beside the numbers of today, nothing else; the two of MONEY must still be WRITTEN for a live, "off" is written
//  * "off" never stops it: past 60 fills, 0.30 fees, 1.00 loss, in the engine's own fills and results; each number alone still does, at the same totals
//  * it counts on: a number put back while it runs counts from the true totals, over a restart too; a caps file that cannot be written still ends the live
//  * no record, line or state ever carries the number that stands for "off"
//  * THE RUN'S OWN LIMITS are its only money stop then: the kill switch, the profit lock, the breaker and the fee budget each stop it (`dip110_the_run_stops_it`,
//    in a process of its own: the engine's stop is one flag a process)
// =====================================================================================================================
use super::*;

const NONE: &str = r#""sl1_max_fills": "off", "sl1_fee_cap": "off", "sl1_loss_cap": "off""#;
const M: i64 = 1_000_000;
fn caps(c: &Ctx) -> Caps { c.p.sl1.lv.caps.clone().unwrap() }
fn disk(tag: &str) -> Caps { Caps::parse(&std::fs::read_to_string(caps_file(tag)).unwrap()).unwrap() }
/// another engine on the caps file of `tag` (a restart within the run): its control file says log, then live
fn again(tag: &str, j: &str) -> Ctx {
    let mut c = Ctx::new(&format!("d110{tag}"), &FLAGS); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.sl1.lv.caps_path = Some(caps_file(tag));
    key(&mut c, &format!(r#""sl1": "log", {j}"#)); key(&mut c, &format!(r#""sl1": "live", {j}"#)); c
}
/// ONE WHOLE BUY OF SELLER'S through the engine: the pick, the window, a try that fails and costs `fee`, the fill, the sale, its result `pnl`. -> the spend of
/// the position, or why there was no buy
fn buy(c: &mut Ctx, z: &mut Tk, k: u8, s0: u64, pnl: i64, fee: u64) -> std::result::Result<u64, String> {
    let mut t = coin(c, k, s0, 5.0, &[]);
    give(c, z, s0 + 3, vec![pick(&t, s0 + 4)]);
    let Some(&w) = c.p.armed.get(&t.mint) else { return Err(skip(c, &t.mint)) };
    assert_eq!(c.p.x90_arm_of(w), Some(SL1));
    let sig = c.attempt(w, t.mint, s0 + 3);
    let e = t.sell_tok(H, pct(5.0)); tb(c, s0 + 4, 5, e, HA, 0);
    c.fill(&mut t, sig, s0 + 4, 9, 240_000_000);
    let (pid, spend, tokens) = { let p = &c.p.pos[&t.mint]; (p.pid, p.spend, p.tokens) };
    c.clock(z, s0 + 5, s0 + 8);
    c.p.on_msg(PsMsg::Sold(t.mint, pid, 1, super::super::ps93_both::dip93_both_tests::sold(Some(s0 + 8), &["S1"], tokens)), &|_| false);
    if fee > 0 { assert!(c.p.x90_failed(w, fee)); }
    c.p.x90_rz(w).unwrap().send((w, pnl)).unwrap();
    c.p.sl1_tick(); c.drain();
    assert!(c.p.pos.is_empty());
    Ok(spend)
}
/// buys until there is none any more, 90 at most (the run these tests start has its own limit of 100 fills for all arms): -> how many, why it ended
fn run_on(c: &mut Ctx, z: &mut Tk, from: u8, pnl: i64, fee: u64) -> (u64, String) {
    let mut n = 0;
    for k in from..from + 90 { match buy(c, z, k, 1000 + k as u64 * 12, pnl, fee) { Ok(_) => n += 1, Err(e) => return (n, e) } }
    (n, "went on".into())
}
/// nothing the engine wrote shows the number that stands for "off"
fn no_big_number(c: &Ctx) {
    for x in c.recs.iter().map(|r| r.to_string()).chain(c.lines.iter().cloned()) { assert!(!x.contains("9223372") && !x.contains("18446744") && !x.contains("9.22"), "{x}"); }
}

#[test]
fn dip110_the_keys() {
    let st = |j: &str| parse(j).unwrap().k.state().into_iter().filter(|x| ["sl1_max_fills", "sl1_fee_cap", "sl1_loss_cap"].contains(&x.0)).map(|x| x.1).collect::<Vec<_>>();
    let sj = |v: serde_json::Value| v.as_array().unwrap().clone();
    // absent: the numbers of dip109
    assert_eq!(st(r#"{"sl1": "live"}"#), sj(serde_json::json!([60, 0.3, 0.5])));
    // "off" for each alone and for all
    for (k, i) in [("sl1_max_fills", 0usize), ("sl1_fee_cap", 1), ("sl1_loss_cap", 2)] {
        let c = parse(&format!(r#"{{"sl1": "live", "{k}": "off"}}"#)).unwrap();
        assert!(c.errs.is_empty(), "{k}: {:?}", c.errs);
        let mut w = sj(serde_json::json!([60, 0.3, 0.5])); w[i] = "off".into();
        assert_eq!(c.k.state().into_iter().filter(|x| ["sl1_max_fills", "sl1_fee_cap", "sl1_loss_cap"].contains(&x.0)).map(|x| x.1).collect::<Vec<_>>(), w, "{k}");
        // THE WORD AND NOTHING LIKE IT; what dip109 refused is refused in dip109's words, a word that only looks like "off" is told the word
        for bad in [r#""OFF""#, r#""Off""#, r#"" off""#, r#""none""#, r#""0""#, r#""60""#, r#""""#, "true", "false", "[]", "{}", "0", "-1", "61.5", "1000000"] {
            let c = parse(&format!(r#"{{"sl1": "live", "{k}": {bad}}}"#)).unwrap();
            assert!(c.errs.len() == 1 && c.errs[0].0 == k, "{k} {bad}: {:?}", c.errs);
            let old = ["an integer 1..60", "a number 0.001..0.3", "a number 0.001..1"][i];
            assert_eq!(c.errs[0].1, format!("\"{k}\": {bad} ({})", if bad.to_lowercase().contains("off") { format!("{old}, or \"off\"") } else { old.to_string() }), "{k} {bad}");
            assert_eq!(st(&format!(r#"{{"sl1": "live", "{k}": {bad}}}"#)), sj(serde_json::json!([60, 0.3, 0.5])), "{k} {bad}: refused: what was in force stays");
        }
        // null = not there, as for every key
        assert_eq!(st(&format!(r#"{{"sl1": "live", "{k}": null}}"#)), sj(serde_json::json!([60, 0.3, 0.5])));
    }
    assert_eq!(st(&format!(r#"{{"sl1": "live", {NONE}}}"#)), sj(serde_json::json!(["off", "off", "off"])));
    // no other key takes the word
    for k in LKEYS.iter().chain(LKEYS2.iter()).filter(|k| !["sl1_max_fills", "sl1_fee_cap", "sl1_loss_cap", "sl1_group_log"].contains(k)) { assert_eq!(parse(&format!(r#"{{"sl1": "live", "{k}": "off"}}"#)).unwrap().errs.len(), 1, "{k}"); }
    assert_eq!(parse(r#"{"sl1": "live", "sl1_size": "off"}"#).unwrap().errs.len(), 1);
    // a value that is refused while "off" is in force leaves "off" in force, and a number puts the cap back
    let k = parse(&format!(r#"{{"sl1": "live", {NONE}}}"#)).unwrap().k;
    let c = ctl_parse(br#"{"sl1": "live", "sl1_max_fills": 61, "sl1_fee_cap": 0.31, "sl1_loss_cap": 1.01}"#, &k, S).unwrap();
    assert_eq!((c.errs.len(), c.k.l.state()[4].1.clone(), c.k.l.state()[5].1.clone(), c.k.l.state()[6].1.clone()), (3, "off".into(), "off".into(), "off".into()));
    let c = ctl_parse(br#"{"sl1": "live", "sl1_max_fills": 60, "sl1_fee_cap": 0.3, "sl1_loss_cap": 1.0}"#, &k, S).unwrap();
    assert_eq!((c.errs.len(), c.k.l.fills, c.k.l.fees, c.k.l.loss), (0, 60, 300_000_000, 1_000_000_000));
}

/// "live" with its money written: "off" is written, absent, null and a refused value are not
#[test]
fn dip110_live_wants_its_money_written() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let go = |tag: &str, j: &str| { let mut c = ctx(tag); raw(&mut c, &format!(r#""sl1": "log", {j}"#)); raw(&mut c, &format!(r#""sl1": "live", {j}"#)); let _ = std::fs::remove_file(caps_file(tag)); (c.p.sl1.mode, c.lines.iter().rev().find(|l| l.contains("needs its money")).cloned().unwrap_or_default()) };
    assert_eq!(go("mw0", &format!(r#""sl1_size": 0.25, {NONE}"#)).0, M3::Live);
    assert_eq!(go("mw1", r#""sl1_size": 0.25, "sl1_loss_cap": "off", "sl1_fee_cap": "off""#).0, M3::Live, "the number of fills has a default, as before");
    assert_eq!(go("mw2", r#""sl1_size": 0.25, "sl1_loss_cap": 0.5, "sl1_fee_cap": "off""#).0, M3::Live);
    for (i, (j, miss, not)) in [(r#""sl1_size": 0.25, "sl1_fee_cap": "off""#, "\"sl1_loss_cap\"", "\"sl1_fee_cap\""), (r#""sl1_size": 0.25, "sl1_loss_cap": "off""#, "\"sl1_fee_cap\"", "\"sl1_loss_cap\""), (r#""sl1_loss_cap": "off", "sl1_fee_cap": "off""#, "\"sl1_size\"", "\"sl1_fee_cap\""),
        (r#""sl1_size": 0.25, "sl1_loss_cap": null, "sl1_fee_cap": "off""#, "\"sl1_loss_cap\"", "\"sl1_fee_cap\""), (r#""sl1_size": 0.25, "sl1_loss_cap": "OFF", "sl1_fee_cap": "off""#, "\"sl1_loss_cap\"", "\"sl1_fee_cap\""), (r#""sl1_size": 0.25, "sl1_loss_cap": "off", "sl1_fee_cap": "none""#, "\"sl1_fee_cap\"", "\"sl1_loss_cap\"")].into_iter().enumerate() {
        let (m, l) = go(&format!("mx{i}"), j);
        assert!(m == M3::Log && l.contains(miss) && !l.contains(not), "{j}: {m:?} {l}");
    }
}

/// THE OWNER'S WISH: past 60 fills, 0.30 in fees and 1.00 lost SELLER still buys; and the same buys with today's largest numbers stop it, each cap by itself
#[test]
fn dip110_off_buys_on_numbers_stop() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // 90 buys of 0.25, each loses 0.0151 and costs 0.0041 in failed tries: 1.359 lost, 0.369 fees at the end
    const L: i64 = -15_100_000; const F: u64 = 4_100_000;
    let go = |tag: &str, j: &str| { let mut c = live(tag, j); let mut z = c.token(200, 990, &[]); let r = run_on(&mut c, &mut z, 1, L, F); no_big_number(&c); (r, c) };
    let (r, mut c) = go("of", NONE);
    assert_eq!(r, (90, "went on".into()), "{:?}", c.lines.last());
    let k = caps(&c);
    assert_eq!((c.p.sl1.mode, k.fills, k.fees, k.realized, k.open.len(), k.lost()), (M3::Live, 90, 90 * F, 90 * L, 0, 1_359_000_000), "every count goes on");
    assert!(k.fills > 60 && k.fees > 300_000_000 && k.lost() > 1_000_000_000 && c.ev("sl1_budget").is_empty() && c.p.x90.arms[SL1].budget.is_none());
    assert_eq!(disk("of"), k, "on disk too");
    // ---- A NUMBER PUT BACK WHILE IT RUNS counts from those totals: over at once, held, no buy (each cap)
    for (j, what) in [(r#""sl1_max_fills": 60, "sl1_fee_cap": "off", "sl1_loss_cap": "off""#, "90 fills >= 60"), (r#""sl1_max_fills": "off", "sl1_fee_cap": 0.3, "sl1_loss_cap": "off""#, "fees of failed tries 0.3690 >= 0.3000 SOL"),
        (r#""sl1_max_fills": "off", "sl1_fee_cap": "off", "sl1_loss_cap": 1.0"#, "lost 1.3590 >= 1.0000 SOL")] {
        key(&mut c, &format!(r#""sl1": "live", {j}"#));
        assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, c.p.sl1.lv.on), (M3::Log, true, false), "{j}");
        assert!(c.lines.iter().rev().take(4).any(|l| l.contains("a cap of the run is reached") && l.contains(what)), "{what}: {:?}", c.lines.iter().rev().take(4).collect::<Vec<_>>());
        // "off" again: the hold is lifted by "log" alone, as ever
        key(&mut c, &format!(r#""sl1": "live", {NONE}"#)); assert_eq!(c.p.sl1.mode, M3::Log, "held until the file says log once");
        key(&mut c, &format!(r#""sl1": "log", {NONE}"#)); key(&mut c, &format!(r#""sl1": "live", {NONE}"#)); assert_eq!(c.p.sl1.mode, M3::Live);
    }
    assert_eq!((caps(&c).fills, caps(&c).fees, caps(&c).realized), (90, 90 * F, 90 * L), "switching changes no count");
    let mut z = c.token(201, 2990, &[]); assert_eq!(buy(&mut c, &mut z, 150, 3000, L, F), Ok(250_000_000));
    no_big_number(&c);
    // ---- THE NUMBERS, one cap at a time, the other two off: over at the first buy that reaches it
    let over = |c: &Ctx| c.ev("sl1_budget").pop().map(|r| (r["why"].as_str().unwrap().to_string(), r["fills"].as_u64().unwrap())).unwrap_or_default();
    let (r, c) = go("n1", r#""sl1_max_fills": 60, "sl1_fee_cap": "off", "sl1_loss_cap": "off""#);
    assert_eq!((r.0, over(&c), c.p.sl1.mode), (60, ("sl1_max_fills".into(), 60), M3::Log), "{r:?}");
    let (r, c) = go("n2", r#""sl1_max_fills": "off", "sl1_fee_cap": 0.3, "sl1_loss_cap": "off""#);
    assert_eq!((r.0, over(&c), c.p.sl1.mode), (74, ("sl1_fee_cap".into(), 74), M3::Log), "74 x 0.0041 = 0.3034");
    let (r, c) = go("n3", r#""sl1_max_fills": "off", "sl1_fee_cap": "off", "sl1_loss_cap": 1.0"#);
    assert_eq!((r.0, over(&c), c.p.sl1.mode), (50, ("sl1_loss_cap".into(), 50), M3::Log), "50 x 0.0151 = 0.755: a further 0.25 does not fit under 1.00");
    // ---- all three as numbers = dip109's rule: the first that is reached
    let (r, c) = go("n4", r#""sl1_max_fills": 60, "sl1_fee_cap": 0.3, "sl1_loss_cap": 1.0"#);
    assert_eq!((r.0, over(&c)), (50, ("sl1_loss_cap".into(), 50)));
    for t in ["of", "n1", "n2", "n3", "n4"] { let _ = std::fs::remove_file(caps_file(t)); }
}

/// one buy bigger than the loss cap's largest number: with "off" there is no such check at all, with the number there is
#[test]
fn dip110_a_single_loss_over_every_number() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("sg", &format!(r#""sl1_size": 0.9, {NONE}"#)); let mut z = c.token(200, 990, &[]);
    for (k, pnl) in [(1u8, -900 * M), (2, -900 * M), (3, 50 * M)] { assert_eq!(buy(&mut c, &mut z, k, 1000 + k as u64 * 12, pnl, 0), Ok(900_000_000)); }
    assert_eq!((c.p.sl1.mode, caps(&c).lost()), (M3::Live, 1_750_000_000));
    let mut c = live("sg", r#""sl1_size": 0.9, "sl1_max_fills": "off", "sl1_fee_cap": "off", "sl1_loss_cap": 1.0"#); let mut z = c.token(200, 990, &[]);
    assert_eq!(buy(&mut c, &mut z, 1, 1000, -900 * M, 0), Ok(900_000_000));
    assert_eq!((c.p.sl1.mode, buy(&mut c, &mut z, 2, 1012, 0, 0).is_err()), (M3::Log, true));
    let _ = std::fs::remove_file(caps_file("sg"));
}

/// A RESTART within the run goes on with the same counts, "off" or not; a position left open counts as lost in the count; a number then stops it
#[test]
fn dip110_over_a_restart() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    { let mut c = live("rr", NONE); let mut z = c.token(200, 990, &[]); for k in 1..=70u8 { assert!(buy(&mut c, &mut z, k, 1000 + k as u64 * 12, -20 * M, 5_000_000).is_ok()); }
      // dead with one open
      let mut t = coin(&mut c, 80, 2000, 5.0, &[]); fill(&mut c, &mut z, &mut t, 2004); assert_eq!(c.p.pos.len(), 1); }
    let mut c = again("rr", NONE);
    let k = caps(&c); assert_eq!((c.p.sl1.mode, k.starts, k.fills, k.fees, k.realized, k.orphan, k.lost()), (M3::Live, 2, 71, 350_000_000, -1_400 * M, 250_000_000, 1_650_000_000));
    let mut z = c.token(200, 990, &[]); assert!(buy(&mut c, &mut z, 1, 1000, 0, 0).is_ok(), "it buys on"); assert_eq!(caps(&c).fills, 72); no_big_number(&c);
    drop(c);
    let c = again("rr", r#""sl1_max_fills": "off", "sl1_fee_cap": "off", "sl1_loss_cap": 1.0"#);
    assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held, caps(&c).fills), (M3::Log, true, 72)); assert!(c.lines.iter().any(|l| l.contains("a cap of the run is reached: lost 1.6500 >= 1.0000 SOL")), "{:?}", c.lines);
    drop(c);
    // THE HOLD IS NOT A CAP: a live at the first read is held with "off" too
    let mut c = Ctx::new("d110rrh", &FLAGS); c.p.d43_start(); c.p.cx68.live = ps68_cx::LiveSt::Live; c.p.sl1.lv.caps_path = Some(caps_file("rr"));
    key(&mut c, &format!(r#""sl1": "live", {NONE}"#)); assert_eq!((c.p.sl1.mode, c.p.sl1.lv.held), (M3::Log, true));
    key(&mut c, &format!(r#""sl1": "live", {NONE}"#)); assert_eq!(c.p.sl1.mode, M3::Log);
    let _ = std::fs::remove_file(caps_file("rr"));
}

/// EVERYTHING ELSE THAT PUTS IT TO LOG STAYS with all three off: the caps file cannot be written / read, another rule is missing
#[test]
fn dip110_the_other_refusals_stay() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("wr", NONE); let mut z = c.token(200, 990, &[]);
    assert!(buy(&mut c, &mut z, 1, 1000, -M, 100).is_ok());
    c.p.sl1.lv.caps_path = Some("/nonexistent/x.sl1caps".into()); c.p.sl1_lv_failed(5); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.sl1.mode, c.p.x90.arms[SL1].budget, c.p.sl1.lv.held), (M3::Log, Some("sl1_caps_file"), true));
    assert_eq!(c.ev("sl1_budget").pop().unwrap()["why"], "sl1_caps_file");
    assert!(buy(&mut c, &mut z, 2, 1012, 0, 0).is_err());
    let f = caps_file("wr"); std::fs::write(&f, "sl1caps 1\nfills 3\n").unwrap();
    let c = again("wr", NONE); assert_eq!(c.p.sl1.mode, M3::Log); assert!(c.lines.iter().any(|l| l.contains("its caps file")), "{:?}", c.lines);
    let _ = std::fs::remove_file(&f);
    let mut c = ctx("wr"); c.p.cx68.live = ps68_cx::LiveSt::No;
    key(&mut c, &format!(r#""sl1": "log", {NONE}"#)); key(&mut c, &format!(r#""sl1": "live", {NONE}"#)); assert_eq!(c.p.sl1.mode, M3::Log); assert!(c.lines.iter().any(|l| l.contains("CROWDEXIT live first")), "{:?}", c.lines);
    let mut c = ctx("wr"); key(&mut c, &format!(r#""sl1": "log", "sl1_rule": "young", {NONE}"#)); key(&mut c, &format!(r#""sl1": "live", "sl1_rule": "young", {NONE}"#)); assert_eq!(c.p.sl1.mode, M3::Log);
    let _ = std::fs::remove_file(&f);
}

/// WHAT IS SAID: the mode line, the minute's record, the filter state, the run's end: "off" / "no ... cap", never a number for it; the "peak" rule's own
/// record goes on being kept. With numbers every text is dip109's
#[test]
fn dip110_what_is_said() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let say = |tag: &str, j: &str| { let mut c = live(tag, j); let l = c.p.sl1_lv_json(); let m = c.p.sl1_lv_meaning(); c.p.fs_refresh("control"); c.drain(); let fs = c.ev("presend_live_filter_state").pop().unwrap()["state"]["dip100_seller"].clone(); no_big_number(&c); assert!(!l.to_string().contains("922337") && !m.contains("9223")); let _ = std::fs::remove_file(caps_file(tag)); (l, m, fs.to_string()) };
    let (l, m, fs) = say("s1", r#""sl1_max_fills": 60, "sl1_fee_cap": 0.3, "sl1_loss_cap": 0.7"#);
    assert_eq!(l["limits"], serde_json::json!({"size": 250_000_000, "fills": 60, "fees": 300_000_000, "loss": 700_000_000}));
    assert!(m.ends_with("; caps 60 fills / 0.300 SOL fees / 0.700 SOL loss") && !fs.contains("\"off\",\"sl1_max"), "{m}");
    let (l, m, fs) = say("s2", NONE);
    assert_eq!(l["limits"], serde_json::json!({"size": 250_000_000, "fills": "off", "fees": "off", "loss": "off"}));
    assert!(m.contains("caps none: ") && m.contains("kill switch") && m.contains("profit lock"), "{m}");
    for k in ["sl1_max_fills", "sl1_fee_cap", "sl1_loss_cap"] { assert!(fs.contains(&format!(r#""{k}":"off""#)), "{k}: {fs}"); }
    let (l, m, _) = say("s3", r#""sl1_max_fills": "off", "sl1_fee_cap": 0.3, "sl1_loss_cap": 0.7, "sl1_loss_from": "peak""#);
    assert_eq!((l["limits"]["fills"].as_str(), l["limits"]["fees"].as_u64(), l["limits"]["loss_from"].as_str()), (Some("off"), Some(300_000_000), Some("peak")));
    assert!(m.ends_with("; caps no fill cap / 0.300 SOL fees / 0.700 SOL loss from the run's best point"), "{m}");
    let (l, m, _) = say("s4", r#""sl1_max_fills": 60, "sl1_fee_cap": "off", "sl1_loss_cap": "off", "sl1_loss_from": "peak""#);
    assert_eq!((l["limits"]["loss"].as_str(), l["caps"]["best"].as_i64()), (Some("off"), Some(0)));
    assert!(m.contains("; caps 60 fills / no fee cap / no loss cap") && !m.contains("best point"), "{m}");
    // the best point is kept on with the loss cap off: put back, it counts from the true one
    let mut c = live("s5", &format!(r#"{NONE}, "sl1_loss_from": "peak""#)); let mut z = c.token(200, 990, &[]);
    for (k, p) in [(1u8, 900 * M), (2, -300 * M)] { assert!(buy(&mut c, &mut z, k, 1000 + k as u64 * 12, p, 0).is_ok()); }
    assert_eq!((caps(&c).best, disk("s5").best, disk("s5").keep), (900 * M, 900 * M, true));
    key(&mut c, r#""sl1": "live", "sl1_loss_cap": 0.5, "sl1_fee_cap": "off", "sl1_loss_from": "peak""#);
    assert_eq!(c.p.sl1.mode, M3::Log, "0.30 given back, a further 0.25 does not fit under 0.50"); no_big_number(&c);
    // the minute's record and the run's end
    let mut c = live("s6", NONE); c.p.sl1_tick(); c.p.sl1.lv.status_at = Some(Instant::now() - Duration::from_secs(61)); c.p.sl1_tick(); c.drain();
    assert_eq!(c.ev("sl1_live_status").pop().unwrap()["limits"]["loss"], "off");
    let e = c.p.finish(1010, None); let e = e["dip100_seller"].to_string(); assert!(e.contains(r#""sl1_loss_cap":"off""#) && !e.contains("922337"), "{e}");
    for t in ["s5", "s6"] { let _ = std::fs::remove_file(caps_file(t)); }
}

/// a cap switched while a window is open ends that window, as a change of any cap does today; the same word again changes nothing
#[test]
fn dip110_a_switch_ends_the_open_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = live("sw", r#""sl1_max_fills": 60"#); let mut z = c.token(200, 990, &[]);
    let t = coin(&mut c, 1, 1000, 5.0, &[]); give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint];
    key(&mut c, r#""sl1": "live", "sl1_max_fills": "off""#); assert_eq!((c.p.sl1.mode, why(&c, w).as_str()), (M3::Live, "keys"));
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); let w2 = c.p.armed[&t.mint]; assert_ne!(w, w2);
    key(&mut c, r#""sl1": "live", "sl1_max_fills": "off""#); assert_eq!((c.p.armed.get(&t.mint), why(&c, w2).as_str()), (Some(&w2), ""));
    let _ = std::fs::remove_file(caps_file("sw"));
}

// ---------------------------------------------------------------------------------------------------------------- the run's own limits
/// what the engine's balance task does every 2 s (dipmode.rs, unchanged since dip109), with its own deciders on the run's own money accounts: the balance is the
/// chain's, the rest is read from ACCT. -> why the run stops now
struct Poll { start: i64, bal: i64, cap: i64, lock: Option<(i64, f64)>, st: KsState, peak: i64, lprev: bool }
impl Poll {
    fn new(cap: i64, lock: Option<(i64, f64)>) -> Poll { Poll { start: 10_000 * M, bal: 10_000 * M, cap, lock, st: KsState::default(), peak: 0, lprev: false } }
    fn pnl(&self) -> i64 { self.bal + ACCT.open.load(Ordering::SeqCst) as i64 - self.start }
    fn at(&mut self) -> Option<&'static str> {
        let (pnl, inflight) = (self.pnl(), ACCT.inflight.load(Ordering::SeqCst));
        match ks_eval(&mut self.st, pnl, ACCT.realized.load(Ordering::SeqCst), 0, inflight, self.cap, &[]).0 { KsVerdict::Go => {} KsVerdict::KillRealized => return Some("kill_realized"), _ => return Some("kill") }
        let (m, f) = self.lock?;
        if inflight == 0 { self.peak = self.peak.max(pnl); }
        let (_, below) = lock_floor(self.peak, m, f, self.cap, pnl);
        let trip = below && self.lprev; self.lprev = below;
        trip.then_some("lock")
    }
}
/// SELLER with all three off buys until the run's own limit says stop. -> (buys, why, the run's P&L then). `at_once`: the realized result is known to the run
/// before its next balance read
fn until_the_run_stops(tag: &str, cap: i64, lock: Option<(i64, f64)>, pnls: &[i64], at_once: bool) -> (Ctx, Tk, u64, &'static str, i64) {
    ACCT.realized.store(0, Ordering::SeqCst); DIP_NO_FIRE.store(false, Ordering::SeqCst);
    let mut c = live(tag, NONE); let mut z = c.token(200, 990, &[]); let mut p = Poll::new(cap, lock);
    for (i, pnl) in pnls.iter().enumerate() {
        let k = i as u8 + 1;
        assert!(buy(&mut c, &mut z, k, 1000 + k as u64 * 12, *pnl, 0).is_ok(), "SELLER's own caps are off: it buys on ({k})");
        p.bal += pnl; if at_once { ACCT.realized.fetch_add(*pnl, Ordering::SeqCst); }
        for _ in 0..2 { if let Some(w) = p.at() { DIP_NO_FIRE.store(true, Ordering::SeqCst); return (c, z, k as u64, w, p.pnl()); } }
    }
    (c, z, pnls.len() as u64, "never", p.pnl())
}

/// by `dip110_the_run_stops_it` alone, in its own process
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
#[allow(clippy::await_holding_lock)]
async fn dip110_run_stops_inner() {
    let _g = locks();
    let after = |c: &mut Ctx, z: &mut Tk, k: u8| {
        // the flag alone, before the loop has said stop(): no pick becomes a window, no coin-slot is added to an open one, the sender refuses
        assert_eq!((c.p.sl1.mode, c.p.sl1.lv.on), (M3::Live, true), "SELLER itself knows of no cap");
        assert_eq!(send_gate(&c.p.sh, true, 250_000_000), Some("stopped"));
        let e = buy(c, z, k, 3000 + k as u64 * 12, 0, 0).unwrap_err(); assert!(e.contains("stopped"), "{e}");
    };
    // ---- THE KILL SWITCH 0.50 (r149's): losses of 0.06: the 9th takes the run to -0.54, two reads of the balance later it stops
    let (mut c, mut z, n, w, p) = until_the_run_stops("ks", 500 * M, None, &[-60 * M; 100], false);
    assert_eq!((n, w, p), (9, "kill", -540 * M)); after(&mut c, &mut z, 101);
    // ... with the results known first: the same buy
    let (mut c, mut z, n, w, _) = until_the_run_stops("ks", 500 * M, None, &[-60 * M; 100], true);
    assert_eq!((n, w), (9, "kill_realized")); after(&mut c, &mut z, 101);
    // ... a larger limit, past every number SELLER's own loss cap could take
    let (mut c, mut z, n, w, p) = until_the_run_stops("ks", 2_000 * M, None, &[-60 * M; 100], false);
    assert_eq!((n, w, p), (34, "kill", -2_040 * M)); after(&mut c, &mut z, 101);
    // ---- THE PROFIT LOCK 1.0,0.30 (r149's): up to +1.50, floor +0.50: the 17th loss of 0.06 takes it to +0.48
    let mut v = vec![100 * M; 15]; v.extend([-60 * M; 60]);
    let (mut c, mut z, n, w, p) = until_the_run_stops("pl", 500 * M, Some((1_000 * M, 0.30)), &v, true);
    assert_eq!((n, w, p), (15 + 17, "lock", 480 * M)); after(&mut c, &mut z, 101);
    // (without either: it would have bought on to the end)
    let (_, _, n, w, _) = until_the_run_stops("pl", 50_000 * M, None, &v, true); assert_eq!((n, w), (75, "never"));
    // ---- AN OPEN WINDOW when the run stops: no further coin-slot, no try; the loop's stop() ends it and SELLER opens none
    DIP_NO_FIRE.store(false, Ordering::SeqCst); ACCT.realized.store(0, Ordering::SeqCst);
    let mut c = live("ow", NONE); let mut z = c.token(200, 990, &[]); let t = coin(&mut c, 1, 1000, 5.0, &[]);
    give(&mut c, &mut z, 1003, vec![pick(&t, 1004)]); let w = c.p.armed[&t.mint];
    DIP_NO_FIRE.store(true, Ordering::SeqCst);
    give(&mut c, &mut z, 1004, vec![pick(&t, 1005)]); assert_eq!(skip(&c, &t.mint), "stopped");
    c.p.stop("run_end"); c.drain();
    assert_eq!((why(&c, w).as_str(), shots(&c, w).shots.alive(1005)), ("stopped", Some("sl1_ended")));
    DIP_NO_FIRE.store(false, Ordering::SeqCst);
    let t = coin(&mut c, 2, 1010, 5.0, &[]); give(&mut c, &mut z, 1013, vec![pick(&t, 1014)]); assert!(!c.p.armed.contains_key(&t.mint), "stopped for good");
    // ---- THE BREAKER 2:14%:30:45 (r149's): two losses of 14 % of the position: a pause for SELLER too, over when its time is
    let mut c = live("br", NONE); let mut z = c.token(200, 990, &[]); let b = Breaker::parse("2:14%:30:45").unwrap();
    for (k, tr) in [(1u8, None), (2, Some(2))] { let x = buy(&mut c, &mut z, k, 1000 + k as u64 * 12, -40 * M, 0).unwrap(); assert_eq!(breaker_note_c(&c.p.sh, &b, -40 * M, x, arbx::fast::mono_ns()), tr); }
    assert_eq!(send_gate(&c.p.sh, true, 250_000_000), Some("paused_breaker"));
    let e = buy(&mut c, &mut z, 3, 1036, 0, 0).unwrap_err(); assert!(e.contains("breaker"), "{e}");
    c.p.sh.brk_until.store(0, Ordering::SeqCst); assert!(buy(&mut c, &mut z, 4, 1048, 0, 0).is_ok());
    // ---- THE RUN'S FEE BUDGET (0.1 in this test's flags): SELLER's own failed tries count in it (they are the wallet's), and it stops the sender for every arm
    c.p.test_fee(1_800_000_000 * S, 100_000_000); assert_eq!(send_gate(&c.p.sh, true, 250_000_000), Some("paused_fee_budget"));
    for t in ["ks", "pl", "ow", "br"] { let _ = std::fs::remove_file(caps_file(t)); }
    drop(c);

    // ---- THE SENDER'S THREAD (dry): a SELLER window's tries under each of the four: none; without them: 8
    const Z: u64 = 1_100_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await;
    let sh = t.sh(); let slot = t94::at(Z, 0, 10); let id = 11_000_010u64; let (w, x) = sl_win(&mut t, id, slot); t.push(w);
    let mut s = slot;
    let mut eight = |t: &mut t94::Th| { s += 2; sh.f47.sl1.skips.lock().unwrap().clear(); assert!(x.shots.put(shot(s + 1, 1, 5))); sh.slot.store(s, Ordering::Relaxed); t.run(90); (t.tries(id).iter().filter(|r| r["sl1"]["for"] == s + 1).count(), sh.f47.sl1.skips.lock().unwrap().clone().into_iter().map(|x| (x.0, x.1)).collect::<Vec<_>>()) };
    assert_eq!(eight(&mut t), (8, vec![]));
    DIP_NO_FIRE.store(true, Ordering::SeqCst); assert_eq!(eight(&mut t), (0, vec![("stopped", 8)])); DIP_NO_FIRE.store(false, Ordering::SeqCst);
    assert_eq!(eight(&mut t), (8, vec![]));
    sh.brk_until.store(u64::MAX, Ordering::SeqCst); assert_eq!(eight(&mut t), (0, vec![("paused_breaker", 8)])); sh.brk_until.store(0, Ordering::SeqCst);
    sh.pause_fee.store(true, Ordering::SeqCst); assert_eq!(eight(&mut t), (0, vec![("paused_fee_budget", 8)])); sh.pause_fee.store(false, Ordering::SeqCst);
    assert_eq!(eight(&mut t), (8, vec![]));
    sh.stop.store(true, Ordering::SeqCst); t.run(5); drop(sh);
    t.end();
    lat::test_book(0, None);
    println!("dip110 inner: all of it ran");
}

/// THE RUN'S LIMITS ARE SELLER'S ONLY MONEY STOP with "off": the kill switch, the profit lock, the breaker and the fee budget stop it. In its own process (the
/// flag that stops the engine is one a process: the other tests would stop with it)
#[test]
fn dip110_the_run_stops_it() {
    let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--nocapture", "--test-threads", "1", "dip110_run_stops_inner"]).output().unwrap();
    let t = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success() && t.contains("dip110 inner: all of it ran") && t.contains("1 passed"), "{}", &t[t.len().saturating_sub(4000)..]);
}
