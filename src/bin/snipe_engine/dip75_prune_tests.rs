// =====================================================================================================================
// dip75 "tbal_prune" tests (ps75_prune.rs; the rule itself: src/ps43_book.rs tests dip75_prune_full_list /
// dip75_prune_short_list_and_skips: listed / unlisted / updated after the list's slot / fewer than 20 / equal amounts / an owner with
// several accounts / pseudo entries / the reads never judged)
//  * the key: off | log | on, absent = off, a bad value refused (the old value stays), through the control FILE and its reload
//  * the reader's list facts (top_of) from getTokenLargestAccounts' answer
//  * absent / off = dip74: no plan, no record field, no line, no status / run_end part; the GOLDEN: "tbal_prune": "off" = the dip63
//    digest (= dip65 .. dip74's); "log" = the same digest once its own records / lines / parts are cut out
//  * "log": the read's record carries the plan, the counters move, THE BOOK IS NOT CHANGED (the ghosts stay in the cascade set)
//  * "on": the ghosts are cleared before the armed window's sets are rebuilt: gone from the book, the cascade set, CROWDEXIT's set
// =====================================================================================================================
use super::*;
use super::super::dip65_tests::{ctl_file, cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::ps43_book::TopList;

const USER: Pk = [0x5Au8; 32];
fn pct_raw(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY).round() as u64 }
fn h(b: u8) -> Pk { [b; 32] }

#[test]
fn dip75_ctl_parse_and_top_of() {
    assert_eq!(ctl_parse(br#"{"toolmark": "log"}"#), Ok(None));
    assert_eq!(ctl_parse(br#"{"tbal_prune": null}"#), Ok(None));
    for (j, m) in [("off", PMode::Off), ("log", PMode::Log), ("on", PMode::On)] {
        assert_eq!(ctl_parse(format!(r#"{{"tbal_prune": "{j}"}}"#).as_bytes()), Ok(Some(Ok(m))));
    }
    for j in [r#"{"tbal_prune": "live"}"#, r#"{"tbal_prune": true}"#, r#"{"tbal_prune": 1}"#, r#"{"tbal_prune": "ON"}"#] {
        let e = ctl_parse(j.as_bytes()).unwrap().unwrap().unwrap_err();
        assert!(e.contains("off | log | on"), "{j}: {e}");
    }
    assert!(ctl_parse(b"[1]").is_err() && ctl_parse(b"{").is_err());
    // the reader's list facts: the answer's own context slot, how many accounts, the smallest amount, the addresses
    let a = |i: u8| bs58::encode([i; 32]).into_string();
    let v = serde_json::json!({"context": {"slot": 4242}, "value": [
        {"address": a(1), "amount": "793100000000000", "decimals": 6, "uiAmount": 793100000.0, "uiAmountString": "793100000"},
        {"address": a(2), "amount": "25000000000000", "decimals": 6}, {"address": a(3), "amount": "0", "decimals": 6}]});
    assert_eq!(ps43::top_of(&v), Some(TopList { slot: 4242, n: 3, min: 0, accts: vec![[1; 32], [2; 32], [3; 32]] }));
    let v2 = serde_json::json!({"context": {"slot": 7}, "value": [{"address": a(1), "amount": "500"}, {"address": a(2), "amount": "77"}]});
    assert_eq!(ps43::top_of(&v2).map(|t| (t.n, t.min)), Some((2, 77)));
    assert_eq!(ps43::top_of(&serde_json::json!({"context": {"slot": 7}, "value": []})), Some(TopList { slot: 7, n: 0, min: 0, accts: vec![] }));
    // never guessed: an entry without its raw amount / address, no context slot
    assert_eq!(ps43::top_of(&serde_json::json!({"context": {"slot": 7}, "value": [{"address": a(1), "uiAmount": 5.0}]})), None);
    assert_eq!(ps43::top_of(&serde_json::json!({"context": {"slot": 7}, "value": [{"amount": "5"}]})), None);
    assert_eq!(ps43::top_of(&serde_json::json!({"value": [{"address": a(1), "amount": "5"}]})), None);
}

struct Ctx { p: PsLive, _atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String> }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3",
            "--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-cascade", "on"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (mut p, atx, orx) = PsLive::for_test(cfg, USER);
        if p.cfg.c43.tbal { p.d43_start(); }
        let mut c = Ctx { p, _atx: atx, orx, recs: Vec::new(), lines: Vec::new() };
        c.drain();
        c
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    fn key(&mut self, j: &str) { self.p.pr75_apply(ctl_parse(j.as_bytes()), "test"); self.drain(); }
    /// the last presend_live_tbal_snap record
    fn snap_rec(&self) -> serde_json::Value { self.recs.iter().rev().find(|r| r["ev"] == "presend_live_tbal_snap").cloned().expect("a tbal_snap record") }
}

/// THE SHAPE of r128 w437: a mint whose book holds three holders of 1.1 .. 1.45% that left unseen (ghosts), a holder that is really
/// there (2.86%, listed), one the read does not list but that sits under the line (0.2%), the window's trigger (6.2%, listed). The read:
/// `n_list` accounts (20 = a full list whose smallest holds 0.3%; fewer = short), at list slot `ls`, answered at slot `ls + 1`
fn world(c: &mut Ctx, mint: Pk, w: u64) -> Pk {
    let launch = snipe_build::launch_from_target(mint, [0xC1; 32]);
    let curve = launch.bonding_curve;
    c.p.launches.insert(mint, launch);
    let b = c.p.d43.book.as_mut().unwrap();
    b.create(mint, 1000, curve);
    for (o, x) in [(0xA0u8, 6.2), (0xA1, 2.86), (0xB1, 1.45), (0xB2, 1.363), (0xB3, 1.12), (0xC1, 0.2)] {
        b.post(&arbx::feeds::TokBal { mint, owner: h(o), acct: [o ^ 0xFF; 32], amount: pct_raw(x) }, 1001);
    }
    c.p.test_win(w, mint, h(0xA0));
    c.p.wset43(w, &mint);
    curve
}
fn read(mint: Pk, curve: Pk, n_list: usize, ls: u64) -> ps43::LargestRes {
    // the curve's own account, the trigger, the real holder, then fillers down to 0.3%
    let mut hold: Vec<(Pk, Pk, u64)> = vec![(curve, [0xEE; 32], pct_raw(70.0)), (h(0xA0), [0xA0 ^ 0xFF; 32], pct_raw(6.2)), (h(0xA1), [0xA1 ^ 0xFF; 32], pct_raw(2.86))];
    for i in 0..n_list.saturating_sub(3) as u8 { hold.push(([0x40 + i; 32], [0x60 + i; 32], pct_raw(0.3) + (20 - i as u64))); }
    let top = TopList { slot: ls, n: hold.len(), min: hold.iter().map(|x| x.2).min().unwrap(), accts: hold.iter().map(|x| x.1).collect() };
    ps43::LargestRes { req: ps43::LargestReq { w: 0, mint, curve, at: Instant::now() }, read: Ok((ls + 1, hold)), ms: 4.2, top: Some(top) }
}
fn set_of(c: &Ctx, w: u64) -> Vec<Pk> { c.p.d43.wsets.get(&w).and_then(|q| q.back()).map(|x| x.1.iter().map(|m| m.0).collect()).unwrap_or_default() }

/// absent = dip74 (nothing at all); LOG = the plan on the record, the counters, the book NOT changed; ON = the ghosts cleared before
/// the window's sets are rebuilt; a bad value keeps the old one; off again = nothing
#[test]
fn dip75_prune_absent_log_on() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    let (mint, w) = ([0x77u8; 32], 7_500_001u64);
    let curve = world(&mut c, mint, w);
    let ghosts = [h(0xB1), h(0xB2), h(0xB3)];
    let bal = |c: &Ctx, o: &Pk| c.p.d43.book.as_ref().unwrap().true_balance(&mint, o);
    assert_eq!(set_of(&c, w), vec![h(0xA0), h(0xA1), h(0xB1), h(0xB2), h(0xB3)], "the cascade set before any read: the ghosts are in it");
    // ABSENT: the read goes into the book as dip74's: no plan, no record field, no line, no status / run_end part; the ghosts stay
    c.p.largest_done(read(mint, curve, 20, 1010));
    c.drain();
    let r = c.snap_rec();
    assert!(r.get("prune").is_none() && r["n"] == 20 && r["slot"] == 1011, "{r}");
    assert!(!c.p.pr75.used && c.p.pr75_status().is_empty() && c.p.pr75_finish().is_none());
    assert!(!c.lines.iter().any(|l| l.contains("dip75") || l.contains("TBAL PRUNE")) && !c.recs.iter().any(|r| r.get("dip75").is_some()));
    assert!(ghosts.iter().all(|g| bal(&c, g).is_some_and(|x| x > 0)) && set_of(&c, w).len() == 5);
    // "off" written: still nothing (silent until the key first leaves off)
    c.key(r#"{"tbal_prune": "off"}"#);
    assert!(!c.p.pr75.used && c.recs.iter().all(|r| r.get("dip75").is_none()));
    // LOG: the plan on the read's record; THE BOOK IS NOT CHANGED
    c.key(r#"{"tbal_prune": "log"}"#);
    assert_eq!((c.p.pr75.mode, c.p.pr75.used), (PMode::Log, true));
    let ch = c.recs.iter().rev().find(|r| r["ev"] == "presend_live_ledger_mode").unwrap();
    assert_eq!((ch["ok"].as_bool(), ch["dip75"]["tbal_prune"].as_str(), ch["was"]["dip75"]["tbal_prune"].as_str()), (Some(true), Some("log"), Some("off")), "{ch}");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE LEDGER MODES dip75: tbal_prune \"off\" -> \"log\"") && l.contains("TBAL PRUNE LOG") && l.contains("the book is not changed")), "{:?}", c.lines);
    c.p.largest_done(read(mint, curve, 20, 1020));
    c.drain();
    let r = c.snap_rec();
    let p = &r["prune"];
    assert_eq!((p["mode"].as_str(), p["list_slot"].as_u64(), p["list_n"].as_u64(), p["short"].as_bool(), p["owners"].as_u64(), p["accts"].as_u64()), (Some("log"), Some(1020), Some(20), Some(false), Some(3), Some(3)), "{r}");
    assert!((p["pct"].as_f64().unwrap() - (1.45 + 1.363 + 1.12)).abs() < 1e-3 && (p["min_pct"].as_f64().unwrap() - 0.3).abs() < 1e-3 && p.get("cleared").is_none(), "{p}");
    assert_eq!(p["cut"].as_array().unwrap().iter().map(|x| x[0].as_str().unwrap().to_string()).collect::<Vec<_>>(), ghosts.iter().map(b58).collect::<Vec<_>>(), "the largest first: {p}");
    assert_eq!(p["cut"][0][1], b58(&[0xB1 ^ 0xFF; 32]).as_str(), "the booked account");
    let listed = p["listed"].as_array().unwrap();
    assert!(listed.len() == 19 && listed[0][0] == b58(&h(0xA0)).as_str() && !listed.iter().any(|x| x[0] == b58(&curve).as_str()), "the read's holders, the curve left out: {p}");
    assert!(ghosts.iter().all(|g| bal(&c, g).is_some_and(|x| x > 0)), "log: the book is not changed");
    assert_eq!(set_of(&c, w), vec![h(0xA0), h(0xA1), h(0xB1), h(0xB2), h(0xB3)], "log: the cascade set still holds the ghosts");
    assert_eq!(bal(&c, &h(0xC1)), Some(pct_raw(0.2)), "under the line: never named");
    let st = c.p.pr75_status();
    assert!(st.contains("TBAL PRUNE LOG: reads judged 1 (short lists 0, not judged 0) | with ghosts 1: owners 3 accounts 3 = 3.93% of supply summed"), "{st}");
    // a read that cannot be judged says why (here: no list facts)
    let mut r0 = read(mint, curve, 20, 1021);
    r0.top = None;
    c.p.largest_done(r0);
    c.drain();
    assert_eq!(c.snap_rec()["prune"], serde_json::json!({"mode": "log", "skip": "no_list"}));
    // ON: the ghosts are cleared BEFORE the window's sets are rebuilt from the book
    c.key(r#"{"tbal_prune": "on"}"#);
    assert!(c.lines.iter().any(|l| l.contains("tbal_prune \"log\" -> \"on\"") && l.contains("TBAL PRUNE ON") && l.contains("CLEARED from the true-balance book")), "{:?}", c.lines);
    assert!(ghosts.iter().all(|g| bal(&c, g).is_some_and(|x| x > 0)), "a switch acts from the next read on");
    c.p.largest_done(read(mint, curve, 20, 1030));
    c.drain();
    let r = c.snap_rec();
    assert_eq!((r["prune"]["mode"].as_str(), r["prune"]["owners"].as_u64(), r["prune"]["cleared"].as_u64()), (Some("on"), Some(3), Some(3)), "{r}");
    assert!(ghosts.iter().all(|g| bal(&c, g) == Some(0)), "gone from the book");
    assert_eq!(set_of(&c, w), vec![h(0xA0), h(0xA1)], "the armed window's cascade set was rebuilt without them");
    assert_eq!(arbx::crowdexit::select(&c.p.d43.book.as_ref().unwrap().top_holders(&mint, arbx::crowdexit::SCAN), &[USER], Some(&h(0xA0)), &Default::default()).iter().map(|m| m.0).collect::<Vec<_>>(),
        vec![h(0xA1)], "CROWDEXIT's band set of this book: one holder, it cannot fail: no floors on empty accounts");
    assert_eq!((bal(&c, &h(0xA1)), bal(&c, &h(0xC1))), (Some(pct_raw(2.86)), Some(pct_raw(0.2))), "the listed holder and the one under the line stay");
    // the next read finds nothing more; a ghost that comes back by a post is a holder again
    c.p.largest_done(read(mint, curve, 20, 1040));
    c.drain();
    assert_eq!((c.snap_rec()["prune"]["owners"].as_u64(), c.snap_rec()["prune"].get("cleared").is_none()), (Some(0), true));
    c.p.d43.book.as_mut().unwrap().post(&arbx::feeds::TokBal { mint, owner: h(0xB1), acct: [0xB1 ^ 0xFF; 32], amount: pct_raw(1.0) }, 1050);
    assert_eq!(bal(&c, &h(0xB1)), Some(pct_raw(1.0)));
    let fin = c.p.pr75_finish().unwrap();
    assert_eq!((fin["tbal_prune"].as_str(), fin["reads"].as_u64(), fin["reads_with_ghosts"].as_u64(), fin["owners"].as_u64(), fin["cleared"].as_u64(), fin["skipped"]["no_list"].as_u64()),
        (Some("on"), Some(3), Some(2), Some(6), Some(3), Some(1)), "{fin}");
    assert!(c.p.pr75_status().contains("TBAL PRUNE ON: reads judged 3") && c.p.pr75_status().contains(", cleared 3"), "{}", c.p.pr75_status());
    // a bad value: refused, "on" stays; the key removed: off (no prune field any more)
    c.key(r#"{"tbal_prune": "live"}"#);
    assert_eq!((c.p.pr75.mode, c.p.pr75.ctl_errors), (PMode::On, 1));
    assert!(c.lines.iter().any(|l| l.contains("\"tbal_prune\" REFUSED") && l.contains("off | log | on") && l.contains("the old value stays")));
    c.key(r#"{"note": "no key"}"#);
    assert_eq!(c.p.pr75.mode, PMode::Off);
    c.p.largest_done(read(mint, curve, 20, 1060));
    c.drain();
    assert!(c.snap_rec().get("prune").is_none() && bal(&c, &h(0xB1)) == Some(pct_raw(1.0)), "off: the unlisted 1.0% holder is left as it is");
}

/// a SHORT list (18 accounts: every token account of the mint): with "on" every unlisted holder goes, the one under the line too
#[test]
fn dip75_prune_short_list_on() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    let (mint, w) = ([0x78u8; 32], 7_500_002u64);
    let curve = world(&mut c, mint, w);
    c.key(r#"{"tbal_prune": "on"}"#);
    c.p.largest_done(read(mint, curve, 18, 1010));
    c.drain();
    let p = c.snap_rec()["prune"].clone();
    assert_eq!((p["short"].as_bool(), p["list_n"].as_u64(), p["owners"].as_u64(), p["cleared"].as_u64(), p["min_pct"].as_f64()), (Some(true), Some(18), Some(4), Some(4), Some(0.0)), "{p}");
    let b = c.p.d43.book.as_ref().unwrap();
    assert!([0xB1u8, 0xB2, 0xB3, 0xC1].iter().all(|o| b.true_balance(&mint, &h(*o)) == Some(0)) && b.true_balance(&mint, &h(0xA1)) == Some(pct_raw(2.86)));
    assert!(c.p.pr75_status().contains("short lists 1"));
}

/// THE CONTROL FILE and its reload by the clock: the first read takes the value AT ONCE (no hold: the lead's word); a bad value keeps
/// the old one; the key removed = off
#[test]
fn dip75_prune_control_file() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let ctl = ctl_file("prune75", r#"{"tbal_prune": "on"}"#);
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    assert_eq!((c.p.pr75.mode, c.p.pr75.used), (PMode::On, true), "no first-read hold");
    assert!(c.recs.iter().any(|r| r["ev"] == "presend_live_ledger_mode" && r["dip75"]["tbal_prune"] == "on"));
    let reload = |c: &mut Ctx, json: &str| {
        std::thread::sleep(Duration::from_millis(15));
        std::fs::write(&ctl, json).unwrap();
        if let Some(x) = c.p.pr75.ctl.as_mut() { x.2 = Instant::now() - Duration::from_secs(11); }
        c.p.tick(10, None);
        c.drain();
    };
    reload(&mut c, r#"{"tbal_prune": "log"}"#);
    assert_eq!(c.p.pr75.mode, PMode::Log);
    reload(&mut c, r#"{"tbal_prune": "yes"}"#);
    assert_eq!((c.p.pr75.mode, c.p.pr75.ctl_errors), (PMode::Log, 1), "a bad value: the old value stays");
    reload(&mut c, r#"{"tbal_prune": "off"}"#);
    assert_eq!(c.p.pr75.mode, PMode::Off);
    reload(&mut c, r#"{"tbal_prune": "on"}"#);
    assert_eq!(c.p.pr75.mode, PMode::On);
    reload(&mut c, r#"{"other": 1}"#);
    assert_eq!((c.p.pr75.mode, c.p.pr75.ctl_changes), (PMode::Off, 5));
    let _ = std::fs::remove_file(&ctl);
}

/// GOLDEN: "tbal_prune": "off" = the dip63 digest (= dip65 .. dip74's: no record, line or part); "log" = the same digest once its own
/// change record / line and its status / run_end parts are cut out (the harness has no largest-accounts read: nothing else can differ)
#[test]
fn dip75_golden_prune_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""tbal_prune": "off""#)).expect("testdata/presend_parity.json");
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip75 golden, tbal_prune off: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"tbal_prune\": \"off\" must be dip74 byte for byte");
    let p = golden_ra_lines(&with(r#""tbal_prune": "log""#)).unwrap();
    let mut own = 0usize;
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            if v.get("dip75").is_some() { own += 1; return None; }
            Some(l.clone())
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", cut_key(j, "dip75_prune").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && l.contains("PRESEND LIVE LEDGER MODES dip75") { own += 1; None }
        else if l.starts_with("L ") { Some(match l.find(" | TBAL PRUNE ") { Some(i) => l[..i].to_string(), None => l.clone() }) }
        else { Some(l.clone()) }
    }).collect())).collect();
    let (d2, n2, ..) = ra_digest(&ps);
    eprintln!("dip75 golden, tbal_prune log: {n2} lines after the strip ({own} dip75 records / lines out), sha256 {d2}");
    assert!(own >= 4, "the change record + line of both passes: {own}");
    assert_eq!(d2, DIP63_GOLDEN_RA, "\"tbal_prune\": \"log\" must not change any other record");
}
