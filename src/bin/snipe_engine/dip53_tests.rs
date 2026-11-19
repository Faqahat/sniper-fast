// ===================================================================================================================
// dip53 tests: MH1 (src/mh1.rs = the rule, its own tests there; ps53_mh1.rs = the engine's log-only arm kind "mh1"). Declared in pslive.rs.
//   the flags (known to check_flags), the control key (off | log, live refused), what is fed (Mayhem tokens only: created with the
//   flag, preloaded, traded by the agent), the records (one per crossed window + the totals) against the rule's committed fixture, the
//   agent tx seen before execution, the bounded queue's drop-and-count, off = dip52b (nothing fed, no record), the main loop's cost
// ===================================================================================================================
use super::*;
use super::ps53_mh1::*;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::mh1 as m1;

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.35"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &arbx::presend::Params { whale_pct: 6.0, ..Default::default() }, true, S) }
const ON: [&str; 2] = ["--presend-live-mh1", "on"];
fn agent_user() -> Pk { m1::pk(m1::AGENT_USER).unwrap() }
fn agent_signer() -> Pk { m1::pk(m1::AGENT_SIGNER).unwrap() }

struct Ctx { p: PsLive, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String>, n: u64 }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx { let (p, _atx, orx) = PsLive::for_test(cfg(extra).unwrap().unwrap(), USER); let mut c = Ctx { p, orx, recs: Vec::new(), lines: Vec::new(), n: 0 }; c.pump(); c }
    fn pump(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn arrival(&mut self, slot: u64, idx: u64, payer: Pk, executed: Option<bool>, x: Option<&arbx::feeds::ExecInfo>, sig: Option<[u8; 64]>, tx_ixs: Vec<arbx::tx::Ix>, keys: Vec<Pk>) -> arbx::feeds::Arrival {
        self.n += 1;
        let sig = sig.unwrap_or_else(|| { let mut s = [0u8; 64]; s[..8].copy_from_slice(&self.n.to_be_bytes()); s[8] = 0x53; s });
        let mut k = vec![payer]; k.extend(keys);
        arbx::feeds::Arrival { feed: if executed == Some(true) { 0 } else { 7 }, slot, t_rx: 1_700_000_000_000_000_000 + slot * 400_000_000 + idx * 1_000_000, t_decoded: 0, executed,
            tx: arbx::tx::Tx { sig, keys: k, ixs: tx_ixs, ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: x.map(|x| Arc::new(x.clone())) }
    }
    /// one executed tx
    fn tx(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, mayhem: bool, sig: Option<[u8; 64]>) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem };
        let a = self.arrival(slot, idx, payer, Some(true), Some(&x), sig, Vec::new(), Vec::new());
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, |_: &Pk| None, &|_| false, None);
        self.pump();
    }
    fn m(&mut self) -> &mut Mh1 { self.p.mh1.as_mut().expect("mh1 on") }
}
fn ev(mint: Pk, user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64) -> TradeEvent { TradeEvent { mint, sol, tok, buy, user, vsol, vtok, fbps: 95, cbps: 30 } }

/// the flags and the control key: off by default; log only; "live" refused everywhere; known to the start-up flag check
#[test]
fn dip53_flags_and_key() {
    assert_eq!(cfg(&[]).unwrap().unwrap().mh1, Mh1Cfg::off());
    assert!(cfg(&[]).unwrap().unwrap().json().get("mh1").is_none());
    assert_eq!(cfg(&ON).unwrap().unwrap().mh1, Mh1Cfg { on: true, preload: None });
    assert_eq!(cfg(&["--presend-live-mh1", "on", "--presend-live-mh1-preload", "/root/dip/mh1_preload.json"]).unwrap().unwrap().mh1.preload.as_deref(), Some("/root/dip/mh1_preload.json"));
    for bad in [vec!["--presend-live-mh1", "live"], vec!["--presend-live-mh1"], vec!["--presend-live-mh1-preload", "/x"], vec!["--presend-live-mh1", "off", "--presend-live-mh1-preload", "/x"]] { assert!(cfg(&bad).is_err(), "{bad:?}"); }
    let known = src_flags("\"");
    for f in D53FLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
    assert!(check_flags(&args(&["--presend-live-mh1", "on", "--presend-live-mh1-preload", "/root/dip/mh1_preload.json", "--presend-live-predl7", "on"])).is_ok());
    // the key
    assert_eq!((ctl_parse(br#"{"predl7": "live"}"#), ctl_parse(br#"{"mh1": "off"}"#), ctl_parse(br#"{"mh1": "log"}"#)), (Ok(None), Ok(Some(Mode::Off)), Ok(Some(Mode::Log))));
    assert!(ctl_parse(br#"{"mh1": "live"}"#).unwrap_err().contains("log-only"));
    assert!(ctl_parse(br#"{"mh1": 1}"#).is_err() && ctl_parse(b"[").is_err());
    // on the probe: log at the start, off and back, live refused with a record; the filter state and the key line only with the flag
    let mut c = Ctx::new(&[]);
    assert!(c.p.mh1.is_none() && !c.p.fs_map().contains_key("mh1") && c.ev("presend_live_mh1_start").is_empty());
    let mut c = Ctx::new(&ON);
    assert_eq!((c.m().mode, c.p.fs_map()["mh1"].as_str()), (Mode::Log, Some("log")));
    assert_eq!(c.ev("presend_live_mh1_start").len(), 1);
    assert!(c.lines.iter().any(|l| l.starts_with("DIP53 MH1") && l.contains("LOG ONLY")));
    c.p.mh1_ctl_apply(ctl_parse(br#"{"mh1": "live"}"#), "test"); c.pump();
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((c.m().mode, m.len(), m[0]["ok"].as_bool(), m[0]["key"].as_str()), (Mode::Log, 1, Some(false), Some("mh1")));
    c.p.mh1_ctl_apply(ctl_parse(br#"{"mh1": "off"}"#), "test"); c.pump();
    assert_eq!((c.m().mode, c.p.fs_map()["mh1"].as_str()), (Mode::Off, Some("off")));
    c.p.mh1_ctl_apply(ctl_parse(br#"{}"#), "test"); c.pump();
    assert_eq!(c.m().mode, Mode::Log, "absent = log");
    assert_eq!(c.ev("presend_live_ledger_mode").len(), 3);
}

/// what is fed: only Mayhem tokens (a create with the Mayhem flag, an agent trade); everything else costs a set lookup; off feeds nothing
#[test]
fn dip53_feed_filter_and_off() {
    let mut c = Ctx::new(&ON);
    let (may, plain, late) = ([0x31u8; 32], [0x32u8; 32], [0x33u8; 32]);
    let cr = |m: Pk| CreateEvent { mint: m, bonding_curve: [0x99; 32], user: [0xC1; 32], creator: [0xC1; 32] };
    c.tx(1000, 1, [0xC1; 32], vec![], vec![cr(may)], true, None);
    c.tx(1000, 2, [0xC1; 32], vec![], vec![cr(plain)], false, None);
    assert_eq!(c.m().tokens(), 1, "the Mayhem create only");
    c.tx(1001, 1, [0xB1; 32], vec![ev(may, [0xB1; 32], true, S, 30_000_000_000_000, 31 * S, 1_040_000_000_000_000)], vec![], false, None);
    c.tx(1001, 2, [0xB2; 32], vec![ev(plain, [0xB2; 32], true, S, 30_000_000_000_000, 31 * S, 1_040_000_000_000_000)], vec![], false, None);
    assert_eq!(c.m().fed, 1, "the plain token's trade is not fed");
    // a Mayhem token never seen created: the agent's trade on it makes it one (by the agent user, or by the agent's signature)
    c.tx(1002, 1, agent_signer(), vec![ev(late, agent_user(), false, S / 10, 3_000_000_000_000, 2 * S, 16_000_000_000_000_000)], vec![], false, None);
    c.tx(1002, 2, [0xB3; 32], vec![ev(late, [0xB3; 32], true, S / 100, 80_000_000_000_000, 2 * S + S / 100, 15_900_000_000_000_000)], vec![], false, None);
    assert_eq!((c.m().fed, c.m().tokens(), c.m().dropped), (3, 2, 0));
    let w = c.m().inline.as_ref().unwrap();
    assert_eq!((w.core.n_trades, w.core.n_agent, w.core.books.len()), (3, 1, 2));
    assert!(c.p.status().contains("MH1 LOG (paper only)"));
    assert!(c.p.armed.is_empty() && c.p.sh.wins.lock().unwrap().is_empty(), "MH1 never arms a window");
    // off: nothing is fed, nothing recorded
    c.p.mh1_ctl_apply(ctl_parse(br#"{"mh1": "off"}"#), "test");
    c.tx(1003, 1, [0xB1; 32], vec![ev(may, [0xB1; 32], true, S, 29_000_000_000_000, 32 * S, 1_011_000_000_000_000)], vec![], false, None);
    assert_eq!(c.m().fed, 3);
    // the bounded queue: full = dropped and counted, never a wait
    c.p.mh1_ctl_apply(ctl_parse(br#"{"mh1": "log"}"#), "test");
    let _rx = c.m().test_stuck_queue(2);
    let t0 = Instant::now();
    for i in 0..10u64 { c.tx(1004, 1 + i, [0xB1; 32], vec![ev(may, [0xB1; 32], true, S / 100, 290_000_000_000, 32 * S, 1_011_000_000_000_000)], vec![], false, None); }
    assert!(c.m().dropped >= 9 && t0.elapsed() < Duration::from_secs(2), "dropped {} (1 clock + 10 trades into a queue of 2)", c.m().dropped);
}

/// THE RECORDS on the rule's committed fixture (testdata/mh1: 14 tokens, 9,000 slots, the Python reference's windows), fed through the
/// probe (on_exec -> the queue -> the rule): every window is counted by its end, every crossed window is one presend_live_mh1 record
/// with the reference's paper (both conventions), tries and the send-budget block; the agent's tx seen before execution gives "seen"
#[test]
fn dip53_records_on_the_fixture() {
    let dir = format!("{}/testdata/mh1", env!("CARGO_MANIFEST_DIR"));
    let mut c = Ctx::new(&ON);
    let mut exp: Vec<serde_json::Value> = std::fs::read_to_string(format!("{dir}/expect_v1.mh1")).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let crossed_exp: Vec<&serde_json::Value> = exp.iter().filter(|e| e[5].as_str().is_some_and(|s| s.starts_with("cross"))).collect();
    let first_cross = crossed_exp.first().map(|e| (e[0].as_str().unwrap().to_string(), e[8].as_u64().unwrap(), e[9].as_u64().unwrap()));
    // the fixture's tokens are known Mayhem tokens from the start, as preloaded ones are (else a token's trades before the agent's first
    // one would not be fed and its book would start later than the reference's)
    for l in std::fs::read_to_string(format!("{dir}/tape.mh1")).unwrap().lines() { if let Ok(v) = serde_json::from_str::<serde_json::Value>(l) { c.m().test_mark(m1::pk(v[2].as_str().unwrap()).unwrap()); } }
    let mut cur: Option<(u64, u64, Pk, Vec<TradeEvent>, bool)> = None;
    let mut flush = |c: &mut Ctx, cur: &mut Option<(u64, u64, Pk, Vec<TradeEvent>, bool)>| {
        let Some((s, i, payer, trades, pre)) = cur.take() else { return };
        // the reference's first crossing agent sell is also seen 30 ms before execution on a shred feed, with its instruction (b 6000)
        let mut sig = None;
        if pre {
            let mut sg = [0x77u8; 64]; sg[1] = 0x53;
            let mut data = m1::IX_SELL.to_vec(); data.extend([0u8; 16]); data.extend(2400u16.to_le_bytes()); data.extend(6000u16.to_le_bytes());
            let mut keys = vec![[1u8; 32]; 10];
            keys[m1::SELL_ACC_MINT - 1] = trades[0].mint;                          // account 4 of the instruction (key index 0 is the payer)
            keys.push(m1::pk(m1::MAYHEM_PROGRAM).unwrap());
            let ix = arbx::tx::Ix { program: 11, accounts: (0..10u8).collect(), data };
            let mut a = c.arrival(s, i, payer, None, None, Some(sg), vec![ix], keys);
            a.t_rx -= 30_000_000;
            c.p.on_arrival(&a, s);
            sig = Some(sg);
        }
        c.tx(s, i, payer, trades, vec![], false, sig);
    };
    for l in std::fs::read_to_string(format!("{dir}/tape.mh1")).unwrap().lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else { continue };
        let u = |i: usize| v[i].as_u64().unwrap();
        let (mint, user) = (m1::pk(v[2].as_str().unwrap()).unwrap(), m1::pk(v[3].as_str().unwrap()).unwrap());
        let agent = u(4) == 1;
        let e = ev(mint, user, u(5) == 1, u(6), u(7), u(8), u(9));
        let pre = first_cross.as_ref().is_some_and(|f| f.0 == v[2].as_str().unwrap() && f.1 == u(0) && f.2 == u(1)) && agent;
        match cur.as_mut() {
            Some(x) if x.0 == u(0) && x.1 == u(1) && x.2 == (if agent { agent_signer() } else { user }) && !pre => x.3.push(e),
            _ => { flush(&mut c, &mut cur); cur = Some((u(0), u(1), if agent { agent_signer() } else { user }, vec![e], pre)); }
        }
    }
    flush(&mut c, &mut cur);
    let fin = c.p.finish(c.p.mh1.as_ref().unwrap().inline.as_ref().unwrap().core.cur_slot + 10, None);
    c.pump();
    let tot = &fin["mh1"]["totals"];
    // every window of the reference, by its end (the run's end closes the open ones as the reference's last lines)
    let mut by_end = std::collections::BTreeMap::new();
    for e in &exp { *by_end.entry(e[5].as_str().unwrap().to_string()).or_insert(0u64) += 1; }
    assert_eq!(tot["windows"].as_u64(), Some(exp.len() as u64), "{tot}");
    for (k, n) in &by_end { assert_eq!(tot["ends"][k].as_u64(), Some(*n), "end {k}"); }
    // the crossed windows: one record each, the reference's rows
    let recs = c.ev("presend_live_mh1");
    assert_eq!(recs.len(), crossed_exp.len());
    assert!(recs.len() >= 5, "the fixture has crossed windows: {}", recs.len());
    let mut sums = [[0.0f64; 2]; m1::NR];
    for (r, e) in recs.iter().zip(&crossed_exp) {
        assert_eq!((r["kind"].as_str(), r["mint"].as_str(), r["ag_slot"].as_u64(), r["ag_idx"].as_u64(), r["end"].as_str(), r["x_slot"].as_u64(), r["x_idx"].as_u64()),
            (Some("mh1"), e[0].as_str(), e[1].as_u64(), e[2].as_u64(), e[5].as_str(), e[8].as_u64(), e[9].as_u64()));
        for j in 0..m1::NR {
            let (a, b) = (&r["rows"][j], &e[18][j]);
            assert_eq!(a["fill"], b[0], "row {j} of {}", r["mint"]);
            assert!((a["pnl"].as_f64().unwrap() - b[3].as_f64().unwrap()).abs() < 1e-9 && (a["pnl_c"].as_f64().unwrap() - b[4].as_f64().unwrap()).abs() < 1e-9, "row {j}: {a} vs {b}");
            sums[j][0] += a["pnl"].as_f64().unwrap(); sums[j][1] += a["pnl_c"].as_f64().unwrap();
        }
        assert!(r["budget"]["arm_free"].as_f64().is_some() && r["budget"]["need"][0].as_f64().unwrap() > 7.0, "{}", r["budget"]);
        assert!(r["tries"][0].as_u64().unwrap() > 0 && r["try_bill"][0][0].as_f64().unwrap() > 0.0);
    }
    for j in 0..m1::NR {
        assert!((tot["rows"][j]["pnl"].as_f64().unwrap() - sums[j][0]).abs() < 1e-9 && (tot["rows"][j]["pnl_c"].as_f64().unwrap() - sums[j][1]).abs() < 1e-9, "the totals carry BOTH conventions");
    }
    // the send budget: no try was sent in this test, so the whole global cap was free in every slot: cap x slot length tries per slot
    // (20/s x 0.4 s = 8) serve 2 open windows at 3 tries per slot and 1 at 5; the rest of the open windows of a slot are NOT served
    let b = &tot["budget"];
    let (slots, ws, s3, s5) = (b["slots"].as_u64().unwrap(), b["window_slots"].as_u64().unwrap(), b["served"][0].as_u64().unwrap(), b["served"][1].as_u64().unwrap());
    let per_slot = c.p.cfg.max_per_sec as f64 * arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) as f64 / 1e6;
    assert!(slots > 1000 && ws > 0 && s5 <= s3 && s3 <= ws, "{b}");
    assert!(s3 <= slots * (per_slot / 3.0).floor() as u64 && s5 <= slots * (per_slot / 5.0).floor() as u64, "{b}");
    assert!((b["served_share"][0].as_f64().unwrap() - s3 as f64 / ws as f64).abs() < 1e-12);
    assert_eq!(b["free_avg"].as_f64(), Some(c.p.cfg.max_per_sec as f64));
    // the crossing tx we also saw before execution: its first sighting, the lead, the instruction's b, the check against the limit
    let s = &recs[0]["seen"];
    assert_eq!((s["lead_ms"].as_f64(), s["feed_first"].as_u64(), s["b_ix"].as_u64()), (Some(30.0), Some(7), Some(6000)), "{s}");
    assert!(s["shred_check"].as_f64().is_some_and(|x| x < 1.0), "b 6000 = a 40% drop: under the 0.7x limit: {s}");
    assert_eq!(recs[0]["x_b_fed"], true);
    // the others: an agent's crossing trade has the executed feed's time only; a cross by another wallet has no "seen"
    assert!(recs.iter().skip(1).all(|r| r["seen"]["t_first"].is_null() && (r["seen"]["t_exec"].as_u64().is_some() == (r["x_agent"] == true))));
    assert!(recs.iter().all(|r| r["ag_seen"]["t_exec"].as_u64().is_some()), "the arming agent trade's sighting on every record");
    assert_eq!(tot["crosses_seen_before_exec"].as_u64(), Some(1));
    // the hourly record (written at the end here: one hour) and nothing else of MH1; no window, no try
    let h = c.ev("presend_live_mh1_hour");
    assert_eq!((h.len(), h[0]["windows"].as_u64(), h[0]["kind"].as_str()), (1, Some(exp.len() as u64), Some("mh1")));
    assert!(c.p.armed.is_empty() && c.p.pos.is_empty());
    assert_eq!(c.p.sh.sent.load(Ordering::Relaxed), 0);
    exp.clear();
}

/// THE MAIN LOOP'S COST: on_exec over the same stream with MH1 off and on (the rule itself runs on its thread in a run; inline here, so
/// this is an UPPER bound of what the main loop pays). Printed; the bound is loose (a shared test host)
#[test]
fn dip53_main_loop_cost() {
    let run = |on: bool, mayhem_share: u64| -> f64 {
        let mut c = Ctx::new(if on { &ON } else { &[] });
        if on { let _rx = c.m().test_stuck_queue(1_000_000); std::mem::forget(_rx); }
        let cr = |m: Pk| CreateEvent { mint: m, bonding_curve: [0x99; 32], user: [0xC1; 32], creator: [0xC1; 32] };
        for k in 0..8u8 { c.tx(999, k as u64, [0xC1; 32], vec![], vec![cr([0x40 + k; 32])], k < 2, None); }
        let x: Vec<(arbx::feeds::Arrival, arbx::feeds::ExecInfo)> = (0..40_000u64).map(|i| {
            let m = if i % 100 < mayhem_share { [0x40 + (i % 2) as u8; 32] } else { [0x42 + (i % 6) as u8; 32] };
            let xi = arbx::feeds::ExecInfo { index: i % 900, fee: 5_000, ok: true, trades: vec![ev(m, [0xB0 + (i % 7) as u8; 32], i % 3 != 0, S / 100, 300_000_000_000, 31 * S, 1_040_000_000_000_000)], creates: vec![], mayhem: false };
            (c.arrival(1000 + i / 300, i % 900, [0xB0; 32], Some(true), Some(&xi), None, Vec::new(), Vec::new()), xi)
        }).collect();
        let t0 = Instant::now();
        for (a, xi) in &x { c.p.on_arrival(a, a.slot); c.p.on_exec(a, xi, a.slot, |_: &Pk| None, &|_| false, None); }
        t0.elapsed().as_nanos() as f64 / x.len() as f64
    };
    // 4% of the trades on Mayhem tokens (the day's share is about that: ~22 of ~500 pump trades a second)
    let (mut off, mut on) = (f64::MAX, f64::MAX);
    for _ in 0..5 { off = off.min(run(false, 4)); on = on.min(run(true, 4)); }
    eprintln!("dip53 MH1 main-loop cost: on_arrival + on_exec per tx {off:.0} ns with MH1 off, {on:.0} ns with MH1 on (queue send incl.) = {:+.0} ns per tx", on - off);
    assert!(on - off < 2_000.0, "MH1 adds {:.0} ns per executed tx to the main loop", on - off);
}

/// T2 / RA / PD7 are untouched by MH1 on the recorded tapes: the goldens' three passes with MH1 on give the no-flag run's records and
/// lines once MH1's own are taken out (the tapes hold no Mayhem token: the feed filter passes nothing)
#[test]
fn dip53_goldens_with_mh1_on() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let strip = |l: &str| -> Option<String> {
        if l.contains(" MH1 ") || l.contains("DIP53") { return None; }
        let (tag, body) = l.split_at(2);
        if tag != "R " && tag != "F " { return Some(l.to_string()); }
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
        if v["ev"].as_str().is_some_and(|e| e.starts_with("presend_live_mh1")) { return None; }
        fn deep(v: &mut serde_json::Value) {
            match v { serde_json::Value::Object(o) => { o.remove("mh1"); o.remove("fh"); for x in o.values_mut() { deep(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(deep), _ => {} }
        }
        deep(&mut v);
        Some(format!("{tag}{v}"))
    };
    for (tag, fe) in [(1u8, 7u64), (3, 0)] {
        let Some(base) = dip26_tests::golden_pass(tag, &[], arbx::presend::Params::default(), fe) else { eprintln!("presend_parity.json missing: skipped"); return };
        let with = dip26_tests::golden_pass(tag, &ON, arbx::presend::Params::default(), fe).unwrap();
        let (a, b): (Vec<String>, Vec<String>) = (base.iter().filter_map(|l| strip(l)).collect(), with.iter().filter_map(|l| strip(l)).collect());
        assert_eq!(a.len(), b.len(), "pass {tag}");
        for (x, y) in a.iter().zip(&b) { assert_eq!(x, y, "pass {tag}"); }
    }
}

