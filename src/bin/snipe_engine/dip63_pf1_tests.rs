// =====================================================================================================================
// dip63 PART 3 tests (PF1 on the engine): nothing without a PF1 key; the decision through the engine's own create hook equals the data
// side's fixture (inputs and raw score, the failed creates in the live counts); log / paper / live; the paper rows; a live window
// (armed in `armed`, its first slot, the creator's first sell moving its last slot, its end "after_sell"), the fill (its tx_behind
// against the first sell, PF1's own position count, no one-position pause), the slot-timer exit, the budgets back to log, the failed
// try's fee into PF1's budget; THE REAL SENDER THREAD with PF1 windows (base: first slot, own limit, the run's CU price, no fee tier;
// a profile through ArmK::Pf1; the one-position rule; the lean interlock); the status line and run_end.pf1.
// =====================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use arbx::dip::{CreateEvent, TradeEvent};

const FIX: &str = include_str!("../../../testdata/pf1/payers_fixture.json");
const MODEL: &[u8] = include_bytes!("../../../testdata/pf1/pf1_model.json");
const USER: Pk = [0x5Au8; 32];

/// a test directory under target/ (never /tmp): the control file, the model, the payer table
struct Dir { d: std::path::PathBuf }
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("pf1t_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let fx: serde_json::Value = serde_json::from_str(FIX).unwrap();
        std::fs::write(d.join("m.json"), MODEL).unwrap();
        std::fs::write(d.join("p.json"), serde_json::to_vec(&fx["table"]).unwrap()).unwrap();
        Dir { d }
    }
    fn ctl(&self) -> String { self.d.join("ctl.json").to_str().unwrap().to_string() }
    fn files(&self) -> serde_json::Value { serde_json::json!({"pf1_model": self.d.join("m.json").to_str().unwrap(), "pf1_payers": self.d.join("p.json").to_str().unwrap()}) }
    /// the control file: `j` + the two file keys
    fn write(&self, j: serde_json::Value) {
        let mut o = self.files();
        if let (Some(a), Some(b)) = (o.as_object_mut(), j.as_object()) { for (k, v) in b { a.insert(k.clone(), v.clone()); } }
        std::fs::write(self.ctl(), serde_json::to_vec(&o).unwrap()).unwrap();
    }
}
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.d); } }

fn cfg_of(ctl: Option<String>) -> Cfg { let mut c = gold::gold_cfg(); c.ledger_ctl = ctl; c }
fn outs(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}
/// the control file re-read now (a run reads it every ~10 s on its mtime)
fn reread(p: &mut PsLive) { let o = p.pf1.c.check(true, day_of(unix_now())); p.pf1_emit(o); }

/// one create tx as the executed feed delivers it
#[derive(Clone)]
struct Cx { payer: Pk, creator: Pk, mint: Pk, slot: u64, idx: u64, unix: u64, dev: u64, cup: Option<u64>, nsig: u8, fee: u64, mayhem: bool, ok: bool }
impl Cx {
    fn new(payer: Pk, slot: u64, unix: u64) -> Cx { Cx { payer, creator: payer, mint: [0x71; 32], slot, idx: 40, unix, dev: 2_000_000_000, cup: None, nsig: 1, fee: 10_000, mayhem: false, ok: true } }
    fn arr(&self) -> (arbx::feeds::Arrival, arbx::feeds::ExecInfo) {
        let mut keys = vec![self.payer];
        for k in 1..self.nsig.max(1) { keys.push([0xE0 + k; 32]); }
        keys.push(arbx::tx::COMPUTE_BUDGET);
        let cb = (keys.len() - 1) as u8;
        let ixs = self.cup.map(|p| { let mut d = vec![3u8]; d.extend_from_slice(&p.to_le_bytes()); vec![arbx::tx::Ix { program: cb, accounts: vec![], data: d }] }).unwrap_or_default();
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&self.slot.to_le_bytes()); sig[8] = self.idx as u8; sig[9] = self.mint[0];
        let tx = arbx::tx::Tx { sig, num_signers: self.nsig, keys, ixs, ..Default::default() };
        let vs = 30_000_000_000 + self.dev * 10_000 / 10_125;
        let trades = if self.dev > 0 { vec![TradeEvent { mint: self.mint, sol: self.dev * 10_000 / 10_125, tok: 60_000_000_000_000, buy: true, user: self.creator, vsol: vs, vtok: (30e9 * 1.073e15 / vs as f64) as u64, fbps: 95, cbps: 30 }] } else { Vec::new() };
        let x = arbx::feeds::ExecInfo { index: self.idx, fee: self.fee, ok: self.ok, trades, creates: vec![CreateEvent { mint: self.mint, bonding_curve: [0x72; 32], user: self.creator, creator: self.creator }], mayhem: self.mayhem };
        let t = self.unix * 1_000_000_000 + self.idx;
        (arbx::feeds::Arrival { feed: 0, slot: self.slot, t_rx: t, t_decoded: t, executed: Some(self.ok), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) }, x)
    }
    /// fed as the engine does: every arrival, then (an executed OK tx) its pump events
    fn feed(&self, p: &mut PsLive) {
        let (a, x) = self.arr();
        p.on_arrival(&a, self.slot);
        if !self.ok { return; }
        let l = snipe_build::launch_from_target(self.mint, self.creator);
        p.on_exec(&a, &x, self.slot, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
    }
}
/// one trade of the token (another wallet's, or ours with `sig`)
#[allow(clippy::too_many_arguments)]
fn trade(p: &mut PsLive, mint: Pk, slot: u64, idx: u64, sig: [u8; 64], user: Pk, buy: bool, sol: u64, vsol: u64, unix: u64) {
    let vtok = (30e9 * 1.073e15 / vsol as f64) as u64;
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades: vec![TradeEvent { mint, sol, tok: 10_000_000_000_000, buy, user, vsol, vtok, fbps: 95, cbps: 30 }], creates: Vec::new(), mayhem: false };
    let tx = arbx::tx::Tx { sig, keys: vec![user], ..Default::default() };
    let t = unix * 1_000_000_000 + idx;
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: t, t_decoded: t, executed: Some(true), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    let l = snipe_build::launch_from_target(mint, [0; 32]);
    p.on_arrival(&a, slot);
    p.on_exec(&a, &x, slot, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
}
fn fx() -> serde_json::Value { serde_json::from_str(FIX).unwrap() }
/// a unix time inside the fixture table's age window (pf1_payers_max_age_s 86400) whose PKT hour is `hour`
fn unix_hour(hour: u64) -> u64 {
    let l = fx()["table"]["last_unix"].as_u64().unwrap() + 60;
    let h0 = arbx::pf1::hour_of(l as i64, 18_000) as u64;
    let u = l + ((hour + 24 - h0) % 24) * 3600;
    assert_eq!(arbx::pf1::hour_of(u as i64, 18_000) as u64, hour);
    u
}

/// PF1 ABSENT (a control file without a PF1 key): the creates go by, nothing of PF1 is written (no record, no line, no status, no run_end
/// part), no window
#[test]
fn dip63_pf1_absent_is_part2() {
    let d = Dir::new("absent");
    std::fs::write(d.ctl(), br#"{"t2_k": 4}"#).unwrap();
    let (mut p, _atx, orx) = PsLive::for_test(cfg_of(Some(d.ctl())), USER);
    let fxv = fx();
    let payer = arbx::pf1::pk_of(fxv["cases"][0]["payer"].as_str().unwrap()).unwrap();
    Cx::new(payer, fxv["table"]["last_slot"].as_u64().unwrap() + 100, unix_hour(5)).feed(&mut p);
    let st = p.status();
    let (r, l) = outs(&orx);
    assert!(!r.iter().any(|x| x["ev"].as_str().is_some_and(|e| e.starts_with("pf1")) || x["kind"] == "pf1"), "{r:?}");
    assert!(!l.iter().any(|x| x.contains("PF1")) && !st.contains("PF1"), "{l:?}");
    assert!(p.pf1_json().is_none() && !p.pf1.c.used && p.armed.is_empty());
    // and without any control file: nothing either (no seen book)
    let (mut q, _atx, orx) = PsLive::for_test(cfg_of(None), USER);
    Cx::new(payer, 500, unix_hour(5)).feed(&mut q);
    q.status();
    let (r, l) = outs(&orx);
    assert!(!r.iter().any(|x| x["ev"].as_str().is_some_and(|e| e.starts_with("pf1"))) && !l.iter().any(|x| x.contains("PF1")));
    assert_eq!(q.pf1.seen.n, 0);
}

/// THE ENGINE'S OWN CREATE HOOK = the data side's fixture: for 8 cases (distinct payers; those with creates seen after the table fed as
/// FAILED create txs), the create tx built with the case's facts (dev buy, payer == creator, the hour, the CU price, signers, fee) ->
/// pf1_decision's 54 inputs and raw score bit for bit
#[test]
fn dip63_pf1_engine_decision_equals_the_fixture() {
    let d = Dir::new("parity");
    let fxv = fx();
    let cases = fxv["cases"].as_array().unwrap();
    let mut done = 0;
    let mut payers = std::collections::HashSet::new();
    for (k, c) in cases.iter().enumerate() {
        let pay = c["payer"].as_str().unwrap();
        if !payers.insert(pay.to_string()) || (done >= 4 && c["seen_slots"].as_array().unwrap().is_empty()) { continue; }
        if done >= 8 { break; }
        d.write(serde_json::json!({"pf1": "log", "pf1_payers_max_age_s": 86_400}));
        let (mut p, _atx, orx) = PsLive::for_test(cfg_of(Some(d.ctl())), USER);
        let payer = arbx::pf1::pk_of(pay).unwrap();
        let cr = &c["create"];
        let slot = c["slot"].as_u64().unwrap();
        // the creates of this payer seen after the table's last slot: FAILED create txs (they count)
        for (i, s) in c["seen_slots"].as_array().unwrap().iter().enumerate() {
            let mut f = Cx::new(payer, s.as_u64().unwrap(), unix_hour(3));
            f.ok = false; f.idx = 3 + i as u64; f.mint = [0x30 + i as u8; 32];
            f.feed(&mut p);
        }
        let mut cx = Cx::new(payer, slot, unix_hour(cr["hour"].as_u64().unwrap()));
        if cr["payer_is_creator"].as_f64().unwrap() == 0.0 { cx.creator = [0xCC; 32]; }
        cx.cup = (cr["ct_cup"].as_f64().unwrap() >= 0.0).then(|| cr["ct_cup"].as_f64().unwrap() as u64);
        cx.nsig = cr["ct_nsig"].as_f64().unwrap() as u8;
        cx.fee = cr["ct_fee"].as_f64().unwrap() as u64;
        let (a, mut x) = cx.arr();
        // the dev buy's TradeEvent sol = the case's dev buy exactly
        x.trades[0].sol = (cr["dev_buy_sol"].as_f64().unwrap() * 1e9).round() as u64;
        p.on_arrival(&a, slot);
        let l = snipe_build::launch_from_target(cx.mint, cx.creator);
        p.on_exec(&a, &x, slot, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
        let (r, _l) = outs(&orx);
        let dr: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "pf1_decision").collect();
        assert_eq!(dr.len(), 1, "case {k}: one decision (the failed creates are not scored)");
        let dv = dr[0];
        assert_eq!(dv["raw_bits"].as_u64(), c["raw_bits"].as_u64(), "case {k}: raw {} vs {}", dv["raw"], c["raw"]);
        let (gx, wx) = (dv["x"].as_array().unwrap(), c["x"].as_array().unwrap());
        for i in 0..54 { assert_eq!(gx[i].as_f64().map(|v| (v as f32).to_bits()), wx[i].as_f64().map(|v| (v as f32).to_bits()), "case {k} input {i}"); }
        assert_eq!(dv["live"]["p_n"], c["live"]["p_n"], "case {k}");
        assert_eq!((dv["would_arm"].as_bool(), dv["mode"].as_str()), (Some(false), Some("log")), "{dv}");
        assert_eq!(p.pf1.st.failed_creates, c["seen_slots"].as_array().unwrap().len() as u64);
        done += 1;
    }
    assert_eq!(done, 8);
}

/// LOG: every create scored (the skip reasons on the records); PAPER: a would-arm opens a paper window (no try), the creator's first sell
/// and the trades after it -> pf1_paper with the rows; a "no_sell" window ends after pf1_window_slots
#[test]
fn dip63_pf1_log_and_paper() {
    let d = Dir::new("paper");
    let fxv = fx();
    let last = fxv["table"]["last_slot"].as_u64().unwrap();
    let payer = arbx::pf1::pk_of(fxv["cases"][0]["payer"].as_str().unwrap()).unwrap();
    let u = unix_hour(10);
    d.write(serde_json::json!({"pf1": "log", "pf1_payers_max_age_s": 86_400, "pf1_tau": -50}));
    let (mut p, _atx, orx) = PsLive::for_test(cfg_of(Some(d.ctl())), USER);
    let (_r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("pf1 \"off\" -> \"log\"")) && l.iter().any(|x| x.starts_with("  PF1 MODEL loaded:")) && l.iter().any(|x| x.starts_with("  PF1 PAYER TABLE loaded:")), "{l:?}");
    // LOG: a would-arm and the skips
    let mut c = Cx::new(payer, last + 10, u); c.mint = [0x41; 32];
    c.feed(&mut p);
    let mut m = Cx::new(payer, last + 11, u); m.mint = [0x42; 32]; m.mayhem = true; m.feed(&mut p);
    let mut s = Cx::new(payer, last + 12, u); s.mint = [0x43; 32]; s.dev = 500_000_000; s.feed(&mut p);
    let mut a = Cx::new([0x99; 32], last + 13, u); a.mint = [0x44; 32]; a.feed(&mut p);
    let (r, _) = outs(&orx);
    let dec: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "pf1_decision").collect();
    assert_eq!(dec.iter().map(|x| (x["would_arm"].as_bool().unwrap(), x["why"].as_str(), x["arm"].as_bool().unwrap())).collect::<Vec<_>>(),
        vec![(true, None, false), (false, Some("mayhem"), false), (false, Some("dev_buy"), false), (false, Some("payer_absent"), false)], "log never arms");
    assert!(dec[0]["raw"].is_number() && dec[1]["raw"].is_number() && dec[3]["raw"].is_null(), "a score whenever computable");
    assert_eq!(dec[0]["create"]["ct_cup"], -1);
    assert_eq!(dec[2]["live"]["p_n"].as_u64(), Some(dec[0]["live"]["p_n"].as_u64().unwrap() + 2), "the creates seen live count (the mayhem one too)");
    // PAPER
    d.write(serde_json::json!({"pf1": "paper", "pf1_payers_max_age_s": 86_400, "pf1_tau": -50, "pf1_size": 0.05}));
    reread(&mut p);
    let mut c = Cx::new(payer, last + 20, u); c.mint = [0x51; 32]; c.feed(&mut p);
    let (r, _) = outs(&orx);
    let arm = r.iter().find(|x| x["ev"] == "pf1_arm").expect("a paper arm");
    assert_eq!((arm["mode"].as_str(), arm["w"].is_null(), arm["first_slot"].as_u64(), arm["last_slot"].as_u64()), (Some("paper"), true, Some(last + 21), Some(last + 80)));
    assert!(p.armed.is_empty() && p.sh.wins.lock().unwrap().is_empty(), "paper: no real window");
    // the token's trades: a buy, the creator's first sell at +3 (40 -> 30 SOL), two buys behind it
    let mint = [0x51u8; 32];
    trade(&mut p, mint, last + 21, 5, [0xA1; 64], [0xB1; 32], true, 1_000_000_000, 40_000_000_000, u);
    trade(&mut p, mint, last + 23, 10, [0xA2; 64], payer, false, 10_000_000_000, 30_000_000_000, u);
    trade(&mut p, mint, last + 23, 22, [0xA3; 64], [0xB2; 32], true, 2_000_000_000, 32_000_000_000, u);
    trade(&mut p, mint, last + 24, 4, [0xA4; 64], [0xB3; 32], true, 1_000_000_000, 33_000_000_000, u);
    p.tick(last + 26, None);
    assert!(!outs(&orx).0.iter().any(|x| x["ev"] == "pf1_paper"), "the tape is not complete yet");
    p.tick(last + 27, None);
    let (r, _) = outs(&orx);
    let pp = r.iter().find(|x| x["ev"] == "pf1_paper").expect("the paper record");
    assert_eq!((pp["result"].as_str(), pp["first_sell"]["slot"].as_u64(), pp["first_sell"]["idx"].as_u64(), pp["age"].as_u64()), (Some("sell"), Some(last + 23), Some(10), Some(3)));
    assert_eq!(pp["ref_vsol"].as_f64(), Some(40.0));
    for row in ["5", "10", "20", "40", "80", "next"] { assert_eq!(pp["fills"][format!("{row}|0.05")]["fill"], true, "row {row}: {pp}"); }
    assert_eq!(pp["fills"]["5|0.05"]["pnl"].as_array().unwrap().len(), 3);
    assert!(pp["fills"]["10|1"]["pnl"][0].as_f64().unwrap() > 0.0, "{pp}");
    // a window whose creator never sells: "no_sell" after pf1_window_slots
    let mut n = Cx::new(payer, last + 30, u); n.mint = [0x52; 32]; n.feed(&mut p);
    p.tick(last + 90, None);
    assert!(!outs(&orx).0.iter().any(|x| x["ev"] == "pf1_paper"));
    p.tick(last + 91, None);
    let (r, _) = outs(&orx);
    assert_eq!(r.iter().find(|x| x["ev"] == "pf1_paper").map(|x| (x["result"].clone(), x["fills"].clone())), Some(("no_sell".into(), serde_json::json!({}))));
    // pf1_max_windows: paper windows open (before their sell) count
    d.write(serde_json::json!({"pf1": "paper", "pf1_payers_max_age_s": 86_400, "pf1_tau": -50, "pf1_max_windows": 1}));
    reread(&mut p);
    let mut w1 = Cx::new(payer, last + 100, u); w1.mint = [0x53; 32]; w1.feed(&mut p);
    let mut w2 = Cx::new(payer, last + 101, u); w2.mint = [0x54; 32]; w2.feed(&mut p);
    let (r, _) = outs(&orx);
    let dec: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "pf1_decision").collect();
    assert_eq!((dec[0]["arm"].as_bool(), dec[1]["arm"].as_bool(), dec[1]["gate"].as_str()), (Some(true), Some(false), Some("max_windows")));
    // the blocklisted launcher gate
    let bl = d.d.join("bl.json");
    std::fs::write(&bl, serde_json::to_vec(&serde_json::json!({"version": 1, "wallets": [{"w": arbx::pf1::b58(&payer), "why": "test"}]})).unwrap()).unwrap();
    p.bl = Some(psblock::Blocklist::load(bl.to_str().unwrap()).unwrap());
    let mut w3 = Cx::new(payer, last + 200, u); w3.mint = [0x55; 32]; w3.feed(&mut p);
    let (r, _) = outs(&orx);
    assert_eq!(r.iter().find(|x| x["ev"] == "pf1_decision").and_then(|x| x["gate"].as_str()), Some("blocklisted_launcher"));
    p.bl = None;
    // the status line and run_end
    p.status();
    let (_, l) = outs(&orx);
    let st = l.iter().find(|x| x.starts_with("PF1 status: mode paper")).expect("the status line");
    // (3 rows: the sold one, the no_sell one, w1's no_sell written when the clock passed its window at the blocklisted create's slot)
    assert!(st.contains("paper rows 3 (sold 1") && st.contains("payer table age") && st.contains("model "), "{st}");
    let j = p.pf1_json().unwrap();
    assert_eq!((j["mode"].as_str(), j["counts"]["paper"]["rows"].as_u64(), j["counts"]["arms_live"].as_u64()), (Some("paper"), Some(3), Some(0)));
}

/// LIVE: HELD at the first read; then a real window: armed (T2 / re-arm see the token armed), its PF1 values for the sender (first slot
/// create + 1, pf1_drop), the creator's first sell moves its last slot (Win and SWin) and sets the tx_behind trigger; its end
/// "after_sell"; a second window: the fill (tx_behind against the sell, PF1's position count, no one-position pause, kind "pf1"), the
/// slot-timer exit, PF1's budget back to LOG; a failed try's fee into PF1's daily budget
#[test]
fn dip63_pf1_live_window_fill_exit_budget() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = Dir::new("live");
    let fxv = fx();
    let last = fxv["table"]["last_slot"].as_u64().unwrap();
    let payer = arbx::pf1::pk_of(fxv["cases"][0]["payer"].as_str().unwrap()).unwrap();
    let u = unix_hour(12);
    let keys = serde_json::json!({"pf1": "live", "pf1_payers_max_age_s": 86_400, "pf1_tau": -50, "pf1_k": 6, "pf1_drop": 0.1, "pf1_max_fills": 1, "pf1_exit": 2});
    d.write(keys.clone());
    let (mut p, atx, orx) = PsLive::for_test(cfg_of(Some(d.ctl())), USER);
    let (_r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("\"pf1\" is HELD (present at the first read)")), "{l:?}");
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Log);
    // log, then live
    let mut k2 = keys.clone(); k2["pf1"] = "log".into(); d.write(k2); reread(&mut p);
    d.write(keys.clone()); reread(&mut p);
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Live);
    let (_r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.contains("pf1 \"log\" -> \"live\"") && x.contains("PF1 LIVE:")), "{l:?}");
    // ---- window 1: armed at the create
    let mint = [0x61u8; 32];
    let mut c = Cx::new(payer, last + 10, u); c.mint = mint; c.feed(&mut p);
    let (r, l) = outs(&orx);
    let arm = r.iter().find(|x| x["ev"] == "pf1_arm").expect("a live arm");
    let w = arm["w"].as_u64().expect("a real window id");
    assert!(l.iter().any(|x| x.starts_with(&format!("  PF1 ARM w{w} "))), "{l:?}");
    assert_eq!(p.armed.get(&mint), Some(&w));
    assert_eq!(p.sh.pf1.get(w), Some(ps63_pf1::P1W { lo: last + 11, drop: 0.1 }));
    { let g = p.sh.wins.lock().unwrap(); let sw = g.iter().find(|s| s.id == w).unwrap(); assert_eq!((sw.en_slot, sw.spend, sw.pos.0), (last + 70, 50_000_000, last + 10)); }
    assert!(p.blocks_reactive(&mint) == Some("presend_armed"), "the reactive buys see the token armed");
    // the creator's first sell: the last slot = sell + pf1_after_sell; the tx_behind trigger
    trade(&mut p, mint, last + 14, 30, [0xA5; 64], payer, false, 5_000_000_000, 35_000_000_000, u);
    assert_eq!((p.wins[&w].en_slot, p.sp63.trig.get(&w).copied()), (last + 16, Some((last + 14, 30))));
    assert_eq!(p.sh.wins.lock().unwrap().iter().find(|s| s.id == w).unwrap().en_slot, last + 16);
    p.tick(last + 16, None);
    assert!(p.armed.contains_key(&mint), "still armed at its last slot");
    p.tick(last + 17, None);
    let (r, _) = outs(&orx);
    let end = r.iter().find(|x| x["ev"] == "pf1_window_end").expect("the window's end");
    assert_eq!((end["w"].as_u64(), end["why"].as_str(), end["first_sell"].clone()), (Some(w), Some("after_sell"), serde_json::json!([last + 14, 30])));
    let dis = r.iter().find(|x| x["ev"] == "presend_live_disarm").unwrap();
    assert_eq!((dis["kind"].as_str(), dis["pf1"]["end"].as_str()), (Some("pf1"), Some("after_sell")));
    assert!(p.sh.pf1.get(w).is_none() && !p.armed.contains_key(&mint));
    // ---- window 2: a try (as the sender registers it), the creator's sell, our fill 7 transactions behind it
    let mint2 = [0x62u8; 32];
    let mut c2 = Cx::new(payer, last + 40, u); c2.mint = mint2; c2.feed(&mut p);
    let w2 = *p.armed.get(&mint2).unwrap();
    let att = |sig: [u8; 64], n: u32, slot: u64| Att { sp: None, w: w2, n, mint: mint2, sig, tag: pl::PS_TAG | n as u64, path: "helius-ps".into(), client: "AgaveBam".into(), slot, deadline: slot + 1, lim: 3.0e-8,
        min_out: 1, p_sign: 3.3e-8, sign_pos: (last + 40, 40, 0), t_send: 0, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 100_000, wst: "written", ob6: 0.0,
        grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: 50_000_000, ..Default::default() }, rf: None, rg: None, rv7: None };
    atx.send(att([0x91; 64], 1, last + 42)).unwrap();
    atx.send(att([0x92; 64], 2, last + 42)).unwrap();
    p.drain_atts();
    assert_eq!(p.pf1.ids[&w2].sent, 2);
    // a FAILED try (its fee from the feed's side channel is not there: the run's failed fee): PF1's budget, not the run's 24 h budget
    let fees0 = (p.st.fees, p.fee_24h);
    let ft = arbx::tx::Tx { sig: [0x92; 64], keys: vec![USER], ..Default::default() };
    let fa = arbx::feeds::Arrival { feed: 0, slot: last + 42, t_rx: u * 1_000_000_000, t_decoded: 0, executed: Some(false), tx: ft, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
    p.on_arrival(&fa, last + 42);
    assert_eq!((p.st.fees, p.fee_24h), fees0, "never the run's fee budget");
    assert_eq!(p.pf1.c.fee_total, p.cfg.fail_fee());
    trade(&mut p, mint2, last + 43, 20, [0xA6; 64], payer, false, 5_000_000_000, 35_000_000_000, u);
    trade(&mut p, mint2, last + 43, 28, [0x91; 64], USER, true, 49_000_000, 35_049_000_000, u);
    let (r, l) = outs(&orx);
    let fill = r.iter().find(|x| x["ev"] == "presend_live_fill").expect("the fill");
    assert_eq!((fill["kind"].as_str(), fill["pf1"]["tx_behind_sell"].as_u64(), fill["tx_behind"].as_u64(), fill["trig"]["src"].as_str()), (Some("pf1"), Some(7), Some(7), Some("arm")), "{fill}");
    assert!(l.iter().any(|x| x.contains("PRESEND LIVE FILL") && x.ends_with("[pf1]")), "{l:?}");
    assert_eq!(r.iter().find(|x| x["ev"] == "pf1_window_end").map(|x| x["why"].clone()), Some("fill".into()));
    assert_eq!((p.sh.pf1.open_pos.load(Ordering::Relaxed), p.sh.pause_pos.load(Ordering::Relaxed), p.st.fills), (1, false, 0), "PF1's own position count; no one-position pause; not the run's fills");
    // the budget (pf1_max_fills 1): back to LOG, loudly
    assert!(l.iter().any(|x| x.starts_with("  PF1 BUDGET REACHED (max_fills: 1 fills >= 1)")), "{l:?}");
    assert!(r.iter().any(|x| x["ev"] == "pf1_budget" && x["budget"] == "max_fills"));
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Log);
    // the exit: pf1_exit (2) slots after the landing slot, the slot timer (no TP / SL on a price rise)
    trade(&mut p, mint2, last + 44, 3, [0xA7; 64], [0xB4; 32], true, 20_000_000_000, 60_000_000_000, u);
    assert!(p.pos[&mint2].exit.is_none(), "no take-profit on a PF1 position");
    p.tick(last + 44, None);
    assert!(p.pos[&mint2].exit.is_none());
    p.tick(last + 45, None);
    let (r, _) = outs(&orx);
    let mut lands: Vec<serde_json::Value> = r.iter().filter(|x| x["ev"] == "presend_attempt_land").cloned().collect();
    let ex = r.iter().find(|x| x["ev"] == "presend_live_exit").expect("the exit");
    assert_eq!((ex["kind"].as_str(), ex["why"].as_str(), ex["slots_held"].as_i64()), (Some("pf1"), Some("time-limit"), Some(2)));
    assert!(p.take_cmds().iter().any(|c| matches!(c, Cmd::Sell { .. })), "the plain sell round");
    // the land records say "pf1"
    p.tick(last + 50, None);
    let (r, _) = outs(&orx);
    lands.extend(r.iter().filter(|x| x["ev"] == "presend_attempt_land").cloned());
    assert_eq!(lands.len(), 2, "the failed try's and the fill's land records");
    assert!(lands.iter().all(|x| x["kind"] == "pf1"), "{lands:?}");
    let j = p.pf1_json().unwrap();
    assert_eq!((j["counts"]["fills"].as_u64(), j["counts"]["tx_behind"].clone(), j["budgets"]["latch"].as_str()), (Some(1), serde_json::json!([7]), Some("max_fills")));
    p.status();
    let (_, l) = outs(&orx);
    let st = l.iter().find(|x| x.starts_with("PF1 status: mode log (live HELD)")).expect("status");
    assert!(st.contains("fills 1 (late 0) landing tx_behind median 7 <=10 100% <=30 100%"), "{st}");
}

/// a budget on fees: the failed tries' fees of the UTC day trip PF1 back to log; a mode change ends the live windows ("pf1_mode")
#[test]
fn dip63_pf1_fee_budget_and_mode_change_end_windows() {
    let d = Dir::new("fees");
    let fxv = fx();
    let last = fxv["table"]["last_slot"].as_u64().unwrap();
    let payer = arbx::pf1::pk_of(fxv["cases"][0]["payer"].as_str().unwrap()).unwrap();
    let u = unix_hour(12);
    let keys = serde_json::json!({"pf1": "log", "pf1_payers_max_age_s": 86_400, "pf1_tau": -50, "pf1_fee_cap_day": 0.001});
    d.write(keys.clone());
    let (mut p, _atx, orx) = PsLive::for_test(cfg_of(Some(d.ctl())), USER);
    let mut k = keys.clone(); k["pf1"] = "live".into(); d.write(k); reread(&mut p);
    let mut c = Cx::new(payer, last + 10, u); c.mint = [0x63; 32]; c.feed(&mut p);
    let w = *p.armed.get(&[0x63; 32]).unwrap();
    // paper -> the live window ends "pf1_mode"
    let mut k = keys.clone(); k["pf1"] = "paper".into(); d.write(k); reread(&mut p);
    let (r, _) = outs(&orx);
    assert_eq!(r.iter().find(|x| x["ev"] == "pf1_window_end").map(|x| (x["w"].as_u64(), x["why"].clone())), Some((Some(w), "pf1_mode".into())));
    assert!(p.armed.is_empty() && p.pf1.paper.len() == 1, "the paper window goes on");
    // live again; fees of the day over the cap -> log
    let mut k = keys.clone(); k["pf1"] = "live".into(); d.write(k); reread(&mut p);
    p.pf1_fee(600_000, u * 1_000_000_000);
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Live);
    p.pf1_fee(500_000, u * 1_000_000_000);
    let (r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.starts_with("  PF1 BUDGET REACHED (fee_cap_day:")), "{l:?}");
    assert_eq!((p.pf1.c.mode, r.iter().any(|x| x["ev"] == "pf1_budget" && x["budget"] == "fee_cap_day")), (pf1ctl::Mode::Log, true));
}

/// PART 4: A PF1 LEAN WINDOW's SETUP AND CLOSE FEES go to PF1's OWN failed-fee budgets (pf1_fee_cap_day / pf1_fee_cap; pssend63::fee63
/// ArmK::Pf1 -> pf1_fee), never the run's 24 h budget: the setup registered as the sender does it (SpTry arm Pf1, setup), its RPC
/// answer "landed" (its fee + its tip), the account closed by us (the close's fee at the run's CU price); the lifetime cap reached by
/// the close -> PF1 BUDGET REACHED (fee_cap) -> log
#[test]
fn dip63_pf1_lean_setup_and_close_fees_in_pf1_budget() {
    use super::super::super::sendctl::ArmK;
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = Dir::new("leanfee");
    let fxv = fx();
    let last = fxv["table"]["last_slot"].as_u64().unwrap();
    let payer = arbx::pf1::pk_of(fxv["cases"][0]["payer"].as_str().unwrap()).unwrap();
    let u = unix_hour(12);
    let keys = serde_json::json!({"pf1": "log", "pf1_payers_max_age_s": 86_400, "pf1_tau": -50, "pf1_fee_cap": 0.002, "pf1_fee_cap_day": 100});
    d.write(keys.clone());
    let (mut p, atx, orx) = PsLive::for_test(cfg_of(Some(d.ctl())), USER);
    let mut k = keys.clone(); k["pf1"] = "live".into(); d.write(k); reread(&mut p);
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Live);
    let mint = [0x64u8; 32];
    let mut c = Cx::new(payer, last + 10, u); c.mint = mint; c.feed(&mut p);
    let w = *p.armed.get(&mint).expect("a live PF1 window");
    assert!(p.sh.pf1.get(w).is_some());
    let _ = outs(&orx);
    // the numbers: the setup (fee + tip) leaves the lifetime cap 1 lamport short; the close's fee crosses it
    let price = 90_000u64;
    let close_fee = pssend63::fee_of(CLOSE_CU, p.cfg.cu_price);
    let tip = 2_000_000 - pssend63::fee_of(pssend63::SETUP_CU, price) - 1;
    let setup_fee = pssend63::fee_of(pssend63::SETUP_CU, price) + tip;
    let run0 = (p.st.fees, p.fee_24h);
    let pf0 = (p.pf1.c.fee_total, p.pf1.st.fee_failed);
    assert_eq!(pf0, (0, 0));
    // ---- the setup, as the sender hands it to the main loop (a lean profile on a PF1 window: ArmK::Pf1)
    let st = pssend63::SpTry { arm: ArmK::Pf1, sp: Arc::from("lean12"), cell: Some(1), file: 7, intent: 0, copy: 0, shape: arbx::sendprof::Shape::Lean, cu_limit: pssend63::SETUP_CU,
        cu_price: price, tip, tip_acct: None, lane: "staked-rpc".into(), base: false, setup: true, marker: false, lean: None };
    let sig = [0x5Eu8; 64];
    atx.send(Att { sp: Some(Arc::new(st)), w, n: 0, mint, sig, tag: pl::PS_TAG | 0x6304, path: "staked-rpc".into(), client: "AgaveBam".into(), slot: last + 11,
        deadline: last + 11 + pssend63::SETUP_DL, lim: 0.0, min_out: 0, p_sign: 0.0, sign_pos: (last + 10, 40, 0), t_send: 0, roles: pl::Roles { guard: Some(2), ..Default::default() }, tip,
        wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: 0, ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
    p.drain_atts();
    assert_eq!(p.sp63.lean_mints.get(&mint).copied(), Some((w, ArmK::Pf1)), "PF1 pays the account's close");
    assert_eq!(p.pf1.ids[&w].sent, 0, "a setup is not one of the window's tries");
    // ---- the RPC: the setup landed -> its fee + tip into PF1's budgets (lifetime and today), not the run's
    p.on_msg(PsMsg::Setup63(sig, Some((last + 11, true, String::new()))), &|_| false);
    assert_eq!((p.pf1.c.fee_total, p.pf1.st.fee_failed, p.pf1.c.fee_day.1), (setup_fee, setup_fee, setup_fee), "the setup's fee + tip in PF1's budgets");
    assert_eq!((p.st.fees, p.fee_24h), run0, "never the run's 24 h budget");
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Live, "1 lamport under the cap");
    let (r, _) = outs(&orx);
    let sl = r.iter().find(|x| x["ev"] == "presend_attempt_land" && x["kind"] == "setup").expect("the setup's land record");
    assert_eq!((sl["res"].as_str(), sl["fee"].as_u64(), sl["sp"].as_str(), sl["setup"].as_bool()), (Some("ok"), Some(setup_fee), Some("lean12"), Some(true)), "{sl}");
    // ---- the account closed by us (the dip19 close path's answer) -> the close's fee into PF1's budgets: the lifetime cap reached
    assert!(p.atas.contains_key(&mint), "the account is ours from the setup");
    p.on_msg(PsMsg::Closed(mint, "CLOSE64".into(), Some(last + 30), String::new()), &|_| false);
    assert_eq!((p.pf1.c.fee_total, p.pf1.st.fee_failed), (setup_fee + close_fee, setup_fee + close_fee), "the close's fee in PF1's budget");
    assert_eq!((p.st.fees, p.fee_24h), run0, "never the run's 24 h budget");
    assert!(p.sp63.lean_mints.is_empty());
    let (r, l) = outs(&orx);
    assert!(l.iter().any(|x| x.starts_with("  PF1 BUDGET REACHED (fee_cap: failed-try / setup fees 0.002")), "{l:?}");
    let b = r.iter().find(|x| x["ev"] == "pf1_budget").expect("the budget record");
    assert_eq!((b["budget"].as_str(), b["fee_total"].as_u64()), (Some("fee_cap"), Some(setup_fee + close_fee)));
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Log, "back to log by itself");
}

/// THE REAL SENDER THREAD (dry) with PF1 windows: a base window (silent before its first slot; the run's CU limit / price even on a
/// fee-tier leader; min_out = limit_min_out with pf1_drop; the plain Lighthouse deadline; kind "pf1"; PF1's own counts), a window on a
/// profile (ArmK::Pf1 -> "pf1/carp"), then a PF1 position open: no more PF1 try; a lean profile with the interlock closed: nothing
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_pf1_sender_base_profile_position_and_lean_interlock() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const SLOT: u64 = 65_000_000_000;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"),
        toml_of("name = \"nozomi-ps\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t63\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
    ];
    let paths = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let lanes: Vec<arbx::sendprof::LaneInfo> = paths.list.iter().map(|p| arbx::sendprof::LaneInfo::of_kind(&p.name, true, p.kind.min_tip(), &super::super::super::sendctl::kind_name(p.kind))).collect();
    let prof = r#"{"send_profiles": 1, "profiles": {
      "carp": {"cu_limit": 90000, "cu_price": {"fixed": 70000}, "intents": 2, "copies": 2, "lanes": [{"lane": "helius-ps", "w": 1}, {"lane": "nozomi-ps", "w": 1}], "deadline_slots": 1, "max_per_sec": 200},
      "lean4": {"shape": "lean", "cu_limit": 60000, "cu_price": {"fixed": 90000}, "intents": 2, "copies": 2, "lanes": [{"lane": "helius-ps", "w": 1}], "deadline_slots": 1, "max_per_sec": 200, "setup_lane": "staked-rpc"}}}"#;
    let f = Arc::new(arbx::sendprof::parse(prof.as_bytes(), &lanes).unwrap());
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 1_000; cfg.path_max_per_sec = 1_000;
    let key = SigningKey::from_bytes(&[0x63; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().filter(|p| p.name.ends_with("-ps")).map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    // the snapshot: send_pf1 = "carp" for window ids by the A/B? no: one profile for PF1 windows 802; window 801 resolves while all base
    let mut s = super::super::super::sendctl::SendState::base();
    s.file = f.clone();
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    std::thread::sleep(Duration::from_millis(30));
    let now = arbx::fast::mono_ns();
    let mk = |id: u64| { let mut w = gold::gold_win(id, false, None, 0); w.st_ns = now; w.stop_ns = now + 10_000_000_000; w.en_slot = SLOT + 10; w.pace = pl::Pace::new(now, 4, 400_000_000); w.spend = 50_000_000; w };
    // 801: base PF1, first slot SLOT + 1 (the clock is at SLOT for 300 ms)
    sh.pf1.put(801, P1W { lo: SLOT + 1, drop: 0.1 });
    sh.wins.lock().unwrap().push(mk(801));
    std::thread::sleep(Duration::from_millis(300));
    let early: usize = { let mut v = Vec::new(); for o in orx.try_iter() { if let Some(r) = o.rec() { v.push(r); } } v.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 801).count() };
    assert_eq!(early, 0, "silent before create + 1");
    // the profile snapshot (PF1 on "carp"), then 802 (PF1 on carp) and 803 (PF1 on lean4 with the interlock closed)
    s.assign[super::super::super::sendctl::ArmK::Pf1 as usize] = super::super::super::sendctl::Assign::One("carp".into());
    s.version = 1;
    *sh.sp63.over.lock().unwrap() = Some(Arc::new(s.clone()));
    std::thread::sleep(Duration::from_millis(20));
    sh.pf1.put(802, P1W { lo: SLOT, drop: 0.1 });
    sh.wins.lock().unwrap().push(mk(802));
    std::thread::sleep(Duration::from_millis(20));
    let mut s2 = s.clone();
    s2.assign[super::super::super::sendctl::ArmK::Pf1 as usize] = super::super::super::sendctl::Assign::One("lean4".into());
    s2.version = 2;
    *sh.sp63.over.lock().unwrap() = Some(Arc::new(s2));
    std::thread::sleep(Duration::from_millis(20));
    sh.pf1.put(803, P1W { lo: SLOT, drop: 0.1 });
    sh.wins.lock().unwrap().push(mk(803));
    let t = Instant::now();
    let mut pos_at: Option<u64> = None;
    while t.elapsed() < Duration::from_millis(1_100) {
        let ms = t.elapsed().as_millis() as u64;
        sh.slot.store(SLOT + 1 + ms / 400, Ordering::Relaxed);
        // a PF1 position opens at 750 ms: no PF1 try after it
        if ms >= 750 && pos_at.is_none() { sh.pf1.open_pos.store(1, Ordering::Relaxed); pos_at = Some(arbx::feeds::clock::now_ns()); }
        std::thread::sleep(Duration::from_millis(2));
    }
    sh.wins.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(40));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let tries = |w: u64| -> Vec<&serde_json::Value> { recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == w).collect() };
    // 801: base
    let b = tries(801);
    assert!(b.len() >= 3, "{}", b.len());
    let (vsol, vtok) = (40_000_000_000u64, 800_000_000_000_000u64);
    let (mo, lim, _) = pl::limit_min_out(vsol, vtok, 50_000_000, 0.0125, 0.1).unwrap();
    for r in &b {
        assert_eq!((r["kind"].as_str(), r["pf1"]["drop"].as_f64(), r["pf1"]["first_slot"].as_u64()), (Some("pf1"), Some(0.1), Some(SLOT + 1)), "{r}");
        assert!(r["slot"].as_u64().unwrap() >= SLOT + 1);
        assert_eq!(r["min_out"].as_u64(), Some(mo), "limit_min_out with pf1_drop");
        assert!((r["lim"].as_f64().unwrap() - lim).abs() <= lim * 1e-12);
        assert_eq!((r["cu"].as_u64(), r["cu_price"].as_u64(), r.get("tier").is_none(), r.get("guard").is_none(), r.get("sp").is_none()), (Some(110_000), Some(1_000), true, true, true),
            "the run's CU values on any leader (no fee tier), the plain deadline: {r}");
        assert_eq!(r["deadline"].as_u64(), Some(r["slot"].as_u64().unwrap() + 1));
    }
    // 802: the profile through ArmK::Pf1
    let pr = tries(802);
    // part 4: the fixed 70,000 + the window's running copy index (distinct per copy)
    assert!(pr.len() >= 4 && pr.iter().all(|r| r["kind"] == "pf1" && r["sp"] == "carp" && r["cu_price"].as_u64().is_some_and(|x| (70_000..71_000).contains(&x)) && r["shape"] == "v3"), "{:?}", pr.first());
    assert_eq!(pr.iter().map(|r| r["cu_price"].as_u64().unwrap()).collect::<std::collections::HashSet<u64>>().len(), pr.len(), "every copy its own price");
    assert_eq!(pr.len() as u64, sh.sp63.cnt.get("pf1/carp", pssend63::C_TRIES));
    // 803: the lean profile with the interlock closed: no setup, no try
    assert!(tries(803).is_empty() && !recs.iter().any(|r| r["ev"] == "presend_live_setup"), "the lean interlock");
    assert!(sh.pf1.skips.lock().unwrap().get("sp_lean_off").copied().unwrap_or(0) > 0);
    // the PF1 position: no PF1 try after it (the base window's and the profile window's alike)
    let pa = pos_at.unwrap();
    assert!(b.iter().chain(pr.iter()).all(|r| r["t"].as_u64().unwrap() <= pa + 5_000_000), "no PF1 try once a PF1 position is open");
    assert!(sh.pf1.skips.lock().unwrap().get("pf1_position_open").copied().unwrap_or(0) > 0);
    // PF1's own counts (never the T2 sent / dry counts)
    assert_eq!(sh.pf1.dry.load(Ordering::Relaxed), (b.len() + pr.len()) as u64);
    assert_eq!(sh.dry.load(Ordering::Relaxed), 0);
}

/// the base PF1 try's rate rule: room ABOVE the reserve in its lane's and the global bucket (nothing taken); the lane walk
#[test]
fn dip63_pf1_rate_reserve() {
    let (g, l) = (send::TokenBucket::new(80.0, 20), send::TokenBucket::new(40.0, 10));
    assert_eq!(rate_ok(&g, &l, 0), Ok(()));
    let mut l2 = send::TokenBucket::new(40.0, 10);
    for _ in 0..5 { l2.try_take(0); }
    assert_eq!(rate_ok(&g, &l2, 0), Err("pf1_reserve_lane"), "5 left of 10: the reserve is half the burst");
    let mut g2 = send::TokenBucket::new(80.0, 20);
    for _ in 0..10 { g2.try_take(0); }
    assert_eq!(rate_ok(&g2, &l, 0), Err("pf1_reserve_global"));
    assert_eq!(pick(3, 1, |j| if j == 2 { Ok(()) } else { Err("pf1_reserve_lane") }), Ok(2));
    assert_eq!(pick(3, 0, |_| Err("pf1_reserve_global")), Err("pf1_reserve_global"));
    assert_eq!(pick(2, 0, |_| Err("rate_path")), Err("rate_path"));
}
