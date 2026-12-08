// =====================================================================================================================
// dip69 SCH tests (ps69_sch.rs; the pure parts: src/sch.rs)
//  * the keys, refusals (a misspelled sch_* key, the per-buy cap), THE HOLD, a dry run refuses live, "off" / absent = nothing at all
//  * the pure rule: Python's round (half to even), the window, the rule, the ledger file (a bad file refused), the first-crossing book
//  * LOG end to end on a scripted token: the crossing -> the candidate -> the gates at the end of slot a - 1 -> presend_sch_would_arm,
//    every gate refusal (presend_sch_skip), the would-window (W's sell ends it, the paper's would-fill at the 0.88 limit, its exit),
//    presend_sch_window_end, the status line's stage-0 numbers
//  * LIVE end to end: a T2-path window (kind "sch" on the arm / attempt / fill / disarm / exit / close / realized), T2 / RA take the token
//    over, the budgets and the stage-1 stops back to LOG (held)
//  * the GOLDEN: "sch" absent / "off" = dip68's digest; "sch" log (a ledger of the parity tapes' crossing wallets) with SCH's records,
//    lines and parts cut out = the same digest (SCH in log changes no decision)
//  * the TAPE REPLAY (#[ignore]: the parity run, sch_replay in BUILD.md 5)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::super::dip65_tests::{golden_ra_lines, ra_digest, cut_key, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::sch as sx;

const USER: Pk = [0x5Au8; 32];
static SCH_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn tmp(tag: &str, body: &str) -> String {
    let p = std::env::temp_dir().join(format!("dip69_sch_{}_{tag}", std::process::id()));
    std::fs::write(&p, body).unwrap();
    p.display().to_string()
}
fn bots_file() -> String { tmp("bots.json", &serde_json::json!([b58(&[0xB1; 32]), b58(&[0xB2; 32]), b58(&[0xB3; 32])]).to_string()) }
/// the test probe with T2 OFF (whale_pct 101: no T2 window takes a token; precedence has its own test)
fn ctx(extra: &[&str]) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>) { ctx_w(extra, 101.0) }
fn ctx_w(extra: &[&str], whale_pct: f64) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>) {
    let bots = bots_file();
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.5", "--presend-live-size-sol", "0.4", "--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", &bots].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params { whale_pct, ..Default::default() }, true, 1_000_000_000).unwrap().unwrap();
    let (p, atx, orx) = PsLive::for_test(cfg, USER);
    let _ = drain(&orx);
    (p, atx, orx)
}
fn drain(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), 1_000_000_000) }
fn ledger_file(tag: &str, rows: &[(Pk, [f64; 5])]) -> String {
    let mut m = serde_json::Map::new();
    for (w, r) in rows { m.insert(b58(w), serde_json::json!([r[0] as u64, r[1], r[2], r[3], r[4]])); }
    m.insert("_meta".into(), serde_json::json!({"built": "test", "days": ["d1", "d2"]}));
    tmp(&format!("ledger_{tag}.json"), &serde_json::Value::Object(m).to_string())
}
/// wait for the ledger's loader thread, then the tick takes it
fn loaded(p: &mut PsLive) {
    for _ in 0..300 { p.sch69_tick(); if p.sch69.led.is_some() && !p.sch69.led_loading_now() { return; } std::thread::sleep(Duration::from_millis(10)); }
    panic!("the ledger did not load");
}

#[test]
fn dip69_sch_pure_rule_ledger_cross() {
    // Python's round(): half to even
    assert_eq!((sx::rte(2.5), sx::rte(3.5), sx::rte(4.25), sx::rte(4.75), sx::rte(0.5)), (2, 4, 4, 5, 0));
    let r = Rule::default();
    let row = |n, q25, q50, q75, nv| sx::Row { n, q25, q50, q75, never: nv };
    // the window: a = cs + max(1, round(q25) - 2), e = cs + round(q75) + 2
    assert_eq!(r.window(1000, &row(5, 6.0, 8.0, 10.0, 0.0)), Some((1004, 1012)));
    assert_eq!(r.window(1000, &row(5, 2.5, 3.0, 3.5, 0.0)), Some((1001, 1006)), "round(2.5) = 2 -> max(1, 0) = 1; round(3.5) = 4");
    assert_eq!(r.window(1000, &row(5, 67.0, 69.0, 70.0, 0.0)), Some((1065, 1072)), "the study's D1P1SDPx clock 67/69/70 -> +65..+72");
    // the rule: n >= 2, q50 >= 2, iqr <= 20, never < 0.3
    assert!(r.pass(&row(2, 1.0, 2.0, 21.0, 0.29)));
    assert!(!r.pass(&row(1, 1.0, 2.0, 3.0, 0.0)) && !r.pass(&row(5, 1.0, 1.75, 3.0, 0.0)) && !r.pass(&row(5, 1.0, 5.0, 21.5, 0.0)) && !r.pass(&row(10, 1.0, 5.0, 6.0, 0.3)));
    // the ledger file: "_meta" skipped, a bad row / a non-wallet key refuses the file
    let w = b58(&[0x33; 32]);
    let l = sx::Ledger::from_json(format!(r#"{{"{w}": [4, 1.0, 3.5, 7.25, 0.25], "_meta": {{"built": "x"}}}}"#).as_bytes()).unwrap();
    assert_eq!((l.len(), l.meta["built"].as_str()), (1, Some("x")));
    assert_eq!(l.get(&[0x33; 32]), Some(&row(4, 1.0, 3.5, 7.25, 0.25)));
    for bad in [format!(r#"{{"{w}": [4, 5.0, 3.5, 7.25, 0.25]}}"#), format!(r#"{{"{w}": [4, 1.0, 3.5]}}"#), format!(r#"{{"{w}": [0, 1.0, 3.5, 4.0, 0.0]}}"#),
        format!(r#"{{"{w}": [3, 1.0, 3.5, 4.0, 1.0]}}"#), r#"{"nope": [3, 1, 2, 3, 0]}"#.to_string(), "{}".to_string(), "[1]".to_string()] {
        assert!(sx::Ledger::from_json(bad.as_bytes()).is_err(), "{bad}");
    }
    // the first-crossing book: below -> at/above 3% once per wallet and token
    let mut c = sx::Cross::default();
    let (m, u) = ([1u8; 32], [2u8; 32]);
    assert!(!c.buy(&m, &u, 0, sx::CROSS_RAW - 1, 5));
    assert!(c.buy(&m, &u, sx::CROSS_RAW - 1, sx::CROSS_RAW, 6));
    assert!(!c.buy(&m, &u, 0, 2 * sx::CROSS_RAW, 9), "a second crossing of the same wallet is not a first one");
    assert!(c.buy(&[3u8; 32], &u, 0, 2 * sx::CROSS_RAW, 9), "another token: its own");
    // the shadow's cost formula: a fill pays the tip + 2 cheap tx, every failed try one cheap tx
    let (net, bill) = sx::paper_net(Some(0.01), 12, 3);
    assert!((bill - (arbx::presend::TIP + 2.0 * arbx::presend::FEE_CHEAP + 35.0 * arbx::presend::FEE_CHEAP)).abs() < 1e-12 && (net - (0.01 - bill)).abs() < 1e-12);
    assert!((sx::paper_net(None, 12, 2).1 - 24.0 * arbx::presend::FEE_CHEAP).abs() < 1e-12);
}

#[test]
fn dip69_sch_ctl_parse() {
    let c = parse(r#"{"toolmark": "log"}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let c = parse(r#"{"sch": "live", "sch_ledger": "/x/l.json", "sch_size": 0.1, "sch_k": 12, "sch_n_min": 2, "sch_q50_min": 2, "sch_iqr_max": 20, "sch_never_max": 0.3,
        "sch_pre": 2, "sch_post": 2, "sch_min_vsol": 40, "sch_min_bots": 3, "sch_min_buyers": 3, "sch_keep_bag": 0.5, "sch_min_pct": 1.0, "sch_max_fills": 150, "sch_fee_cap": 0.3,
        "sch_loss_cap": 0.15, "sch_stop_mean": -2, "sch_stop_after": 60, "sch_stop_tx": 110, "sch_stop_hours": 2}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!(c.mode, Kv::Val(M3::Live));
    for (j, k, why) in [(r#"{"sch": "on"}"#, K_MODE, "off | log | live"), (r#"{"sch_size": 3}"#, K_SIZE, "0.001..2"), (r#"{"sch_size": 1.5}"#, K_SIZE, "per-buy cap"),
        (r#"{"sch_k": 0}"#, K_K, "1..64"), (r#"{"sch_never_max": 0}"#, K_NEVER, "0.01..1"), (r#"{"sch_min_vsol": 100}"#, K_VSOL, "0..99"), (r#"{"sch_ledger": ""}"#, K_LEDGER, "a path"),
        (r#"{"sch_fee_cap": 0}"#, K_FEE, "0.001..10"), (r#"{"sch_stop_mean": 1}"#, K_SMEAN, "-1000..0"), (r#"{"sch_minbots": 3}"#, "sch_?", "unknown SCH key")] {
        let c = parse(j).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    // a refused key keeps the value in force; an absent key goes back to its default
    let (mut p, _atx, orx) = ctx(&[]);
    p.sch69_apply(parse(r#"{"sch": "log", "sch_k": 8, "sch_size": 0.2}"#), "t");
    assert_eq!((p.sch69.k.k, p.sch69.k.size), (8, 200_000_000));
    p.sch69_apply(parse(r#"{"sch": "log", "sch_k": 0, "sch_size": 0.2}"#), "t");
    assert_eq!(p.sch69.k.k, 8, "the old value stays");
    p.sch69_apply(parse(r#"{"sch": "log"}"#), "t");
    assert_eq!((p.sch69.k.k, p.sch69.k.size), (12, 100_000_000));
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ok"] == false && x["key"] == K_K) && l.iter().any(|x| x.contains("\"sch_k\" REFUSED")), "{l:?}");
}

#[test]
fn dip69_sch_absent_off_held_dry() {
    let _g = SCH_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // absent / "off": nothing at all
    let (mut p, _atx, orx) = ctx(&[]);
    p.sch69_apply(parse(r#"{"note": "x"}"#), "t");
    p.sch69_apply(parse(r#"{"sch": "off", "sch_k": 4}"#), "t");
    let (r, l) = drain(&orx);
    assert!(r.is_empty() && l.is_empty() && !p.sch69.used && !p.sch69.on() && p.sch69_status().is_empty() && p.sch69_finish().is_none() && p.sch69_fs().is_none());
    // the first read says live: HELD at log; log releases; live goes live
    let led = ledger_file("held", &[([0x33; 32], [5.0, 6.0, 8.0, 10.0, 0.0])]);
    let (mut p, _atx, orx) = ctx(&[]);
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{led}"}}"#)), "t");
    assert!(p.sch69.held && p.sch69.mode == M3::Log);
    loaded(&mut p);
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["err"] == "held") && r.iter().any(|x| x["ev"] == "sch_ledger" && x["ok"] == true && x["wallets"] == 1), "{r:?}");
    assert!(l.iter().any(|x| x.contains("SCH LEDGER loaded: 1 wallets")), "{l:?}");
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{led}"}}"#)), "t");
    assert_eq!(p.sch69.mode, M3::Log, "still held");
    p.sch69_apply(parse(&format!(r#"{{"sch": "log", "sch_ledger": "{led}"}}"#)), "t");
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{led}"}}"#)), "t");
    assert!(!p.sch69.held && p.sch69.mode == M3::Live);
    // a bad ledger file: said, the old one stays
    let bad = tmp("bad_ledger.json", "{\"x\": 1}");
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{bad}"}}"#)), "t");
    for _ in 0..300 { p.sch69_tick(); if !p.sch69.led_loading_now() { break; } std::thread::sleep(Duration::from_millis(10)); }
    p.sch69_tick();
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "sch_ledger" && x["ok"] == false) && l.iter().any(|x| x.contains("LEDGER NOT loaded") && x.contains("the old one stays")), "{l:?}");
    assert_eq!(p.sch69.led.as_ref().map(|l| l.len()), Some(1));
    // off: everything dropped
    p.sch69_apply(parse(r#"{"sch": "off"}"#), "t");
    assert!(!p.sch69.on() && p.sch69.cands.is_empty());
    // a dry run refuses live
    let (mut p, _atx, orx) = ctx(&["--presend-live-dry"]);
    p.sch69_apply(parse(r#"{"sch": "log"}"#), "t");
    p.sch69_apply(parse(r#"{"sch": "live"}"#), "t");
    let (_, l) = drain(&orx);
    if p.cfg.dry { assert!(p.sch69.mode == M3::Log && l.iter().any(|x| x.contains("a dry run")), "{l:?}"); }
    for f in [led, bad] { let _ = std::fs::remove_file(f); }
}

/// a token on its curve
struct Tk { mint: Pk, v: u64, t: u64 }
impl Tk {
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn sell(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = (self.v as u128 * q as u128 / (self.t + q) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
}
fn sig_of(slot: u64, idx: u64) -> [u8; 64] { let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x69; sig }
fn exec(p: &mut PsLive, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
    let sig = sig_of(slot, idx);
    let t = arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], num_signers: 1, ..Default::default() };
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 400_000_000 + idx, t_decoded: slot * 400_000_000 + idx, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    let launch = |m: &Pk| -> Option<Launch> { Some(snipe_build::launch_from_target(*m, [0xC1; 32])) };
    p.on_arrival(&a, slot);
    p.on_exec(&a, &x, slot, launch, &|_| false, None);
}
const W: Pk = [0x33; 32];
const H: Pk = [0x44; 32];
/// a scripted token: created at b0, W crosses 3% at cs = b0 + 1 (ledger 5 / 6 / 8 / 10 -> a = cs + 4, e = cs + 12), three listed bots and
/// buyers push the curve over 40 vSOL before a; returns the token
fn script_to_a(p: &mut PsLive, mint: Pk, b0: u64) -> Tk {
    let mut tk = Tk { mint, v: 30_000_000_000, t: 1_073_000_000_000_000 };
    let dev = tk.buy([0xC1; 32], 500_000_000);
    exec(p, b0, 1, vec![dev], vec![CreateEvent { mint, bonding_curve: [0x78; 32], user: [0xC1; 32], creator: [0xC1; 32] }]);
    let h = tk.buy(H, 3_000_000_000);
    exec(p, b0, 3, vec![h], vec![]);
    let w = tk.buy(W, 4_000_000_000);
    exec(p, b0 + 1, 2, vec![w], vec![]);
    for (k, bot) in [[0xB1u8; 32], [0xB2; 32], [0xB3; 32]].iter().enumerate() { let e = tk.buy(*bot, 1_500_000_000); exec(p, b0 + 2 + k as u64, 4, vec![e], vec![]); }
    tk
}

#[test]
fn dip69_sch_log_end_to_end() {
    let _g = SCH_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let led = ledger_file("log", &[(W, [5.0, 6.0, 8.0, 10.0, 0.0]), (H, [1.0, 6.0, 8.0, 10.0, 0.0])]);
    let (mut p, _atx, orx) = ctx(&[]);
    p.sch69_apply(parse(&format!(r#"{{"sch": "log", "sch_ledger": "{led}"}}"#)), "t");
    loaded(&mut p);
    let _ = drain(&orx);
    let b0 = 10_000u64;
    let mut tk = script_to_a(&mut p, [0x77; 32], b0);
    let cs = b0 + 1;
    assert_eq!(p.sch69.cands.len(), 1, "W's crossing is a candidate; H (n 1) fails the rule");
    assert_eq!((p.sch69.cands[0].a, p.sch69.cands[0].e, p.sch69.cands[0].role), (cs + 4, cs + 12, 0));
    // slot a: the gates at the end of slot a - 1 -> a would-arm (log: no window)
    let e1 = tk.buy([0x21; 32], 200_000_000);
    exec(&mut p, cs + 4, 1, vec![e1], vec![]);
    let (r, l) = drain(&orx);
    let wa = r.iter().find(|x| x["ev"] == "presend_sch_would_arm").unwrap_or_else(|| panic!("{r:?}"));
    assert!(wa["mode"] == "log" && wa["w"].is_null() && wa["wallet"] == b58(&W) && wa["a"] == cs + 4 && wa["e"] == cs + 12 && wa["arm_slot"] == cs + 4, "{wa}");
    assert!(wa["gates"]["bots"] == 3 && wa["gates"]["buyers"].as_u64().unwrap() >= 3 && wa["gates"]["vsol"].as_f64().unwrap() >= 40.0 && wa["gates"]["bag_kept"] == 1.0, "{wa}");
    assert!(wa["t2_gates"].is_object() && wa["role"] == "normal");
    assert!(l.iter().any(|x| x.contains("SCH WOULD ARM s1")), "{l:?}");
    assert!(p.armed.is_empty() && p.sh.wins.lock().unwrap().is_empty(), "log: nothing armed");
    // slot a + 1: H dumps (> 12% under the price 50 ms before) -> the would-fill; followers after it
    let hb = p.det.bal(&tk.mint, &H) as u64;
    let d = tk.sell(H, hb);
    exec(&mut p, cs + 5, 10, vec![d], vec![]);
    assert!(p.sch69.wins[0].paper.fill.is_some(), "the would-fill");
    for (s, i) in [(cs + 5, 30u64), (cs + 6, 2)] { let e = tk.buy([0x60 + i as u8; 32], 800_000_000); exec(&mut p, s, i, vec![e], vec![]); }
    // W sells 60% of its bag at cs + 7: the would-window ends (its d50 inside [a, e])
    let wb = p.det.bal(&tk.mint, &W) as u64;
    let ws = tk.sell(W, wb * 6 / 10);
    exec(&mut p, cs + 7, 5, vec![ws], vec![]);
    assert_eq!(p.sch69.wins[0].end, Some((cs + 7, "w_sold", true)));
    // the clock past e + 1: presend_sch_window_end
    for s in [cs + 9, cs + 14, cs + 15] { let e = tk.buy([0x22; 32], 100_000_000); exec(&mut p, s, 1, vec![e], vec![]); }
    p.sch69_slot(cs + 40, (cs + 40) * 400_000_000, &|_| None, &|_| false);
    let (r, _) = drain(&orx);
    let we = r.iter().find(|x| x["ev"] == "presend_sch_window_end").unwrap_or_else(|| panic!("{r:?}"));
    assert!(we["end"]["why"] == "w_sold" && we["end"]["slot"] == cs + 7 && we["w_d50_in_window"] == true && we["w_sold_in_window"] == true, "{we}");
    assert!(we["w_sell"]["pct_bag"].as_f64().unwrap() > 59.0 && we["w_sell"]["slots_after_cross"] == 7, "{we}");
    let f = &we["would_fill"];
    assert!(f["slot"] == cs + 5 && f["by_w"] == false && f["p"].as_f64().unwrap() <= f["lim"].as_f64().unwrap() && (f["lim"].as_f64().unwrap() / f["ref"].as_f64().unwrap() - 0.88).abs() < 1e-9, "{f}");
    let pa = &we["paper"];
    assert!(pa["size"] == 0.1 && pa["gross"].as_f64().is_some() && pa["exit_slot"].as_u64().is_some() && pa["slots"] == 2 && pa["tries"] == 24, "{pa}");
    assert!((pa["net"].as_f64().unwrap() - (pa["gross"].as_f64().unwrap() - pa["bill"].as_f64().unwrap())).abs() < 1e-6);
    assert!(we["paper_t2"]["size"] == 0.4, "the run's T2 size");
    assert_eq!((p.sch69.n.done, p.sch69.n.d50_in, p.sch69.n.fills, p.sch69.n.would), (1, 1, 1, 1));
    // a second crossing by another ledger wallet on the token within 12 slots of the kept one: "sch_dedupe"; a gate refusal is a skip record
    let led2 = ledger_file("log2", &[(W, [5.0, 6.0, 8.0, 10.0, 0.0]), ([0x45; 32], [5.0, 3.0, 4.0, 5.0, 0.0])]);
    p.sch69_apply(parse(&format!(r#"{{"sch": "log", "sch_ledger": "{led2}"}}"#)), "t");
    loaded(&mut p);
    let x = tk.buy([0x45; 32], 6_000_000_000);
    exec(&mut p, cs + 41, 3, vec![x], vec![]);
    let e = tk.buy([0x22; 32], 100_000_000);
    exec(&mut p, cs + 45, 1, vec![e], vec![]);
    let (r, _) = drain(&orx);
    let sk = r.iter().find(|x| x["ev"] == "presend_sch_skip").unwrap_or_else(|| panic!("{r:?}"));
    // no buyer but W2 itself in [a - 21, a - 1] -> the buyers gate
    assert!(sk["why"] == "sch_buyers" && sk["gates"]["buyers"] == 1 && sk["wallet"] == b58(&[0x45; 32]), "{sk}");
    // the status line (stage 0's numbers)
    p.sch69.last_status = None;
    p.sch69_tick();
    let (r, l) = drain(&orx);
    let st = r.iter().find(|x| x["ev"] == "sch_status").unwrap();
    assert!(st["would_arms"] == 1 && st["ended"] == 1 && st["w_d50_in"] == 1 && st["skips"]["sch_buyers"] == 1 && st["stage0"]["would_fills"] == 1, "{st}");
    assert!(l.iter().any(|x| x.starts_with("SCH status: LOG | ledger 2 wallets") && x.contains("STAGE-0")), "{l:?}");
    assert!(p.status().contains(" | SCH LOG: would-arms 1"), "{}", p.status());
    assert!(p.sch69_fs().is_some() && p.sch69_finish().unwrap()["would_arms"] == 1);
    for f in [led, led2] { let _ = std::fs::remove_file(f); }
}

#[test]
fn dip69_sch_live_end_to_end() {
    // the lock order of every test here: ACCT_TESTS, then SCH_TESTS (the golden takes both; never the other way round)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SCH_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let led = ledger_file("live", &[(W, [5.0, 6.0, 8.0, 10.0, 0.0])]);
    let (mut p, atx, orx) = ctx(&[]);
    p.sch69_apply(parse(&format!(r#"{{"sch": "log", "sch_ledger": "{led}"}}"#)), "t");
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{led}", "sch_size": 0.1}}"#)), "t");
    loaded(&mut p);
    assert_eq!(p.sch69.mode, M3::Live);
    let _ = drain(&orx);
    let b0 = 20_000u64;
    let mut tk = script_to_a(&mut p, [0x88; 32], b0);
    let cs = b0 + 1;
    let e1 = tk.buy([0x21; 32], 200_000_000);
    exec(&mut p, cs + 4, 1, vec![e1], vec![]);
    let (r, l) = drain(&orx);
    let arm = r.iter().find(|x| x["ev"] == "presend_live_arm").unwrap_or_else(|| panic!("{r:?}"));
    let id = arm["w"].as_u64().unwrap();
    assert!(arm["kind"] == "sch" && arm["spend"] == 100_000_000 && arm["en_slot"] == cs + 12 && arm["sch"]["wallet"] == b58(&W), "{arm}");
    assert!(r.iter().any(|x| x["ev"] == "presend_sch_would_arm" && x["w"] == id && x["mode"] == "live"));
    assert!(l.iter().any(|x| x.contains(&format!("SCH ARM w{id}"))), "{l:?}");
    assert!(p.sch69_w(id) && ps69_sch::is_win(id) && p.armed.get(&tk.mint) == Some(&id));
    {
        let g = p.sh.wins.lock().unwrap();
        let sw = g.iter().find(|w| w.id == id).unwrap();
        assert!(sw.spend == 100_000_000 && !sw.rearm && sw.en_slot == cs + 12 && sw.pace.iv > 0);
        assert_eq!(pssend63::arm_k(sw), Some(sendctl::ArmK::Sch), "send_sch picks its profile");
    }
    assert_eq!(p.w_spend(id), 100_000_000);
    // a try (as the sender registers it), then its fill
    let (wv, wt) = p.sh.wins.lock().unwrap().iter().find(|x| x.id == id).map(|x| (x.vsol, x.vtok)).unwrap();
    let sg = sig_of(cs + 5, 77);
    let roles = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
    atx.send(Att { sp: None, w: id, n: 1, mint: tk.mint, sig: sg, tag: pl::PS_TAG | 0x69, path: "helius-ps".into(), client: "JitoLabs".into(), slot: cs + 5, deadline: cs + 6,
        lim: wv as f64 / wt as f64 * 0.88, min_out: 1, p_sign: wv as f64 / wt as f64, sign_pos: (cs + 4, 1, 0), t_send: (cs + 5) * 400_000_000, roles, tip: 200_000, wst: "written",
        ob6: 0.0, grd: Default::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
    let hb = p.det.bal(&tk.mint, &H) as u64;
    let d = tk.sell(H, hb);
    exec(&mut p, cs + 5, 10, vec![d], vec![]);
    let ours = tk.buy(USER, (100_000_000f64 / 1.0125) as u64);
    let xf = arbx::feeds::ExecInfo { index: 11, fee: 5_090, ok: true, trades: vec![ours], creates: Vec::new(), mayhem: false };
    let af = arbx::feeds::Arrival { feed: 0, slot: cs + 5, t_rx: (cs + 5) * 400_000_000 + 11, t_decoded: (cs + 5) * 400_000_000 + 11, executed: Some(true),
        tx: arbx::tx::Tx { sig: sg, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(xf.clone())) };
    p.on_arrival(&af, cs + 5);
    p.on_exec(&af, &xf, cs + 5, |m: &Pk| Some(snipe_build::launch_from_target(*m, [0xC1; 32])), &|_| false, None);
    let (r, l) = drain(&orx);
    let fill = r.iter().find(|x| x["ev"] == "presend_live_fill").unwrap_or_else(|| panic!("{r:?}"));
    assert!(fill["kind"] == "sch" && fill["spend"] == 100_000_000 && fill["sch"]["sid"] == 1 && fill["sch"]["wallet"] == b58(&W) && fill["sch"]["a"] == cs + 4, "{fill}");
    assert!(fill["sch"].get("tx_behind").is_some(), "{fill}");
    assert!(r.iter().any(|x| x["ev"] == "presend_live_disarm" && x["kind"] == "sch" && x["why"] == "filled" && x["sch"]["sid"] == 1), "{r:?}");
    assert!(l.iter().any(|x| x.contains("PRESEND LIVE FILL") && x.ends_with("[sch]")), "{l:?}");
    assert_eq!((p.sch69.n.live_fills, p.st.fills), (1, 1), "SCH's own count and the run's (T2-like)");
    // the exit is T2's: a take-profit on the next buy, then the sell round's answer -> close + realized tagged sch
    for (s, i) in [(cs + 5, 40u64), (cs + 6, 3)] { let e = tk.buy([0x61 + i as u8; 32], 3_000_000_000); exec(&mut p, s, i, vec![e], vec![]); }
    let (r, _) = drain(&orx);
    let ex = r.iter().find(|x| x["ev"] == "presend_live_exit").unwrap_or_else(|| panic!("{r:?}"));
    assert!(ex["kind"] == "sch", "{ex}");
    let cmds = p.take_cmds();
    let (pid, round) = cmds.iter().find_map(|c| if let Cmd::Sell { pid, round, .. } = c { Some((*pid, *round)) } else { None }).expect("a sell round");
    p.on_msg(PsMsg::Sold(tk.mint, pid, round, SellOut { sold_at: Some(cs + 7), sigs: vec![("SCHSELL".into(), true, 120_000_000)], last: None, attempts: 1, last_qty: (1, true),
        first_send_us: None }), &|_| false);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_close" && x["kind"] == "sch"), "{r:?}");
    let rz = p.take_cmds().into_iter().find(|c| matches!(c, Cmd::Realized { .. })).expect("realized");
    if let Cmd::Realized { wd, .. } = rz { assert_eq!(wd.as_ref().map(|x| (x.0, x.1)), Some(("sch", "sch"))); }
    assert!(p.sch69_rz(id).is_some());
    // the window end record of the would-window (live: its live_end and live_fill)
    p.sch69_slot(cs + 40, (cs + 40) * 400_000_000, &|_| None, &|_| false);
    let (r, _) = drain(&orx);
    let we = r.iter().find(|x| x["ev"] == "presend_sch_window_end").unwrap_or_else(|| panic!("{r:?}"));
    assert!(we["w"] == id && we["live_end"] == "filled" && we["live_fill"]["slot"] == cs + 5 && we["mode"] == "live", "{we}");
    // T2 / RA take a live SCH window's token over ("superseded")
    let mut t2 = script_to_a(&mut p, [0x99; 32], b0 + 100);
    let e = t2.buy([0x21; 32], 200_000_000);
    exec(&mut p, b0 + 105, 1, vec![e], vec![]);
    let id2 = p.armed.get(&t2.mint).copied().expect("a second live window");
    p.sch69_take_over(&t2.mint);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_disarm" && x["w"] == id2 && x["why"] == "superseded" && x["kind"] == "sch"), "{r:?}");
    assert!(!p.armed.contains_key(&t2.mint) && !ps69_sch::is_win(id2) && p.sch69.n.superseded == 1);
    // a budget: back to LOG, held until the key is written again
    p.sch69.n.live_fills = 150;
    p.sch69_fill_done();
    let (r, l) = drain(&orx);
    assert!(p.sch69.mode == M3::Log && p.sch69.budget == Some("sch_max_fills") && r.iter().any(|x| x["ev"] == "sch_budget") && l.iter().any(|x| x.contains("SCH BUDGET REACHED")), "{l:?}");
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{led}"}}"#)), "t");
    assert_eq!(p.sch69.mode, M3::Log, "\"live\" alone stays held after a budget");
    // the stage-1 stop on the mean: (realized - failed-try fees) / fill < -2 mSOL after 60 fills
    p.sch69_apply(parse(&format!(r#"{{"sch": "log", "sch_ledger": "{led}"}}"#)), "t");
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{led}"}}"#)), "t");
    assert_eq!(p.sch69.mode, M3::Live);
    p.sch69.n.live_fills = 60; p.sch69.n.rz_n = 60; p.sch69.n.realized = -130_000_000;
    p.sch69_fill_done();
    let (_, l) = drain(&orx);
    assert!(p.sch69.mode == M3::Log && p.sch69.budget == Some("sch_stop_mean") && l.iter().any(|x| x.contains("SCH STAGE-1 STOP")), "{l:?}");
    // the landing stop: >= 5 fills in the last 2 h, median tx_behind > 110 (a later slot counts as above)
    p.sch69_apply(parse(&format!(r#"{{"sch": "log", "sch_ledger": "{led}"}}"#)), "t");
    p.sch69_apply(parse(&format!(r#"{{"sch": "live", "sch_ledger": "{led}"}}"#)), "t");
    p.sch69.n = Default::default();
    let t0 = 1_000_000_000_000u64;
    p.sch69.t_live = Some(t0);
    for (k, tb) in [Some(200u64), None, Some(150), Some(20), Some(300)].iter().enumerate() { p.sch69.fill_tb.push_back((t0 + 7_000_000_000_000 + k as u64, *tb)); }
    p.sch69.clock = 0;
    p.sch69_slot(1, t0 + 7_300_000_000_000, &|_| None, &|_| false);
    p.sch69_budget();
    let (_, l) = drain(&orx);
    assert!(p.sch69.budget == Some("sch_stop_landing") && l.iter().any(|x| x.contains("SCH STAGE-1 STOP (sch_stop_landing")), "{l:?}");
    let _ = std::fs::remove_file(&led);
}

/// PRECEDENCE: T2 armed on the token (W's 10% crossing is a T2 trigger at the default 5% whale) -> no SCH window ("sch_blocked_armed",
/// the armed kind said); the dedupe slot is taken all the same (the study's one-window-per-mint runs before the overlap)
#[test]
fn dip69_sch_t2_precedence() {
    let _g = SCH_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let led = ledger_file("prec", &[(W, [5.0, 6.0, 8.0, 10.0, 0.0])]);
    let (mut p, _atx, orx) = ctx_w(&[], 5.0);
    p.sch69_apply(parse(&format!(r#"{{"sch": "log", "sch_ledger": "{led}"}}"#)), "t");
    loaded(&mut p);
    let _ = drain(&orx);
    let b0 = 30_000u64;
    let mut tk = script_to_a(&mut p, [0xAA; 32], b0);
    let id = *p.armed.get(&tk.mint).expect("T2 armed on W's trigger");
    let e1 = tk.buy([0x21; 32], 200_000_000);
    exec(&mut p, b0 + 5, 1, vec![e1], vec![]);
    let (r, _) = drain(&orx);
    let sk = r.iter().find(|x| x["ev"] == "presend_sch_skip").unwrap_or_else(|| panic!("{r:?}"));
    assert!(sk["why"] == "sch_blocked_armed" && sk["armed"]["kind"] == "t2" && sk["armed"]["w"] == id && sk["gates"]["bots"] == 3, "{sk}");
    assert!(!r.iter().any(|x| x["ev"] == "presend_sch_would_arm") && p.sch69.n.blocked.get("t2") == Some(&1) && p.sch69.last_a.contains_key(&tk.mint));
    let _ = std::fs::remove_file(&led);
}

/// a ledger of every wallet that crosses 3% on the parity tapes (each with a short clock), so SCH in log has candidates on the golden passes
fn golden_ledger() -> String {
    let root = env!("CARGO_MANIFEST_DIR");
    let par: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{root}/testdata/presend_parity.json")).unwrap()).unwrap();
    let mut rows: Vec<(Pk, [f64; 5])> = Vec::new();
    for tk in par["tokens"].as_array().unwrap() {
        let users: Vec<String> = tk["users"].as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).collect();
        let mut bal: std::collections::HashMap<usize, i64> = Default::default();
        for r in tk["trades"].as_array().unwrap() {
            let (u, buy, tok) = (r[4].as_u64().unwrap() as usize, r[5].as_u64().unwrap() == 1, r[7].as_u64().unwrap() as i64);
            let b = bal.entry(u).or_default();
            let before = *b;
            *b += if buy { tok } else { -tok };
            if buy && before < sx::CROSS_RAW && *b >= sx::CROSS_RAW {
                let pk: Pk = bs58::decode(&users[u]).into_vec().unwrap().try_into().unwrap();
                if !rows.iter().any(|x| x.0 == pk) { rows.push((pk, [4.0, 3.0, 4.0, 8.0, 0.0])); }
            }
        }
    }
    assert!(rows.len() > 50, "{} crossing wallets", rows.len());
    ledger_file("golden", &rows)
}

/// GOLDEN: "sch" off = dip68 (= dip63's digest); "sch" log (a ledger of the tapes' crossing wallets, no bot list in the golden flags:
/// sch_min_bots 0) with SCH's records, lines and parts cut out = the same digest
#[test]
fn dip69_golden_sch_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SCH_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""sch": "off", "sch_k": 6"#)).expect("testdata/presend_parity.json");
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip69 golden, sch off: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"sch\": \"off\" must be dip68 byte for byte");
    let led = golden_ledger();
    let p = golden_ra_lines(&with(&format!(r#""sch": "log", "sch_ledger": "{led}", "sch_min_bots": 0, "sch_min_buyers": 1, "sch_min_vsol": 0"#))).unwrap();
    let (mut n_sch, mut n_arm, mut n_end) = (0usize, 0usize, 0usize);
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            let ev = v["ev"].as_str().unwrap_or("");
            if ev.starts_with("presend_sch_") || ev.starts_with("sch_") || v.get("dip69").is_some() {
                n_sch += 1;
                if ev == "presend_sch_would_arm" { n_arm += 1; }
                if ev == "presend_sch_window_end" { n_end += 1; }
                return None;
            }
            Some(format!("R {}", cut_key(j, "dip69_sch").unwrap_or_else(|| j.to_string())))
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", cut_key(j, "dip69_sch").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && (l.contains("dip69") || l.contains("SCH ")) {
            match l.find(" | SCH ") { Some(i) if !l.contains("PRESEND LIVE LEDGER MODES dip69") && !l.starts_with("L   SCH") && !l.starts_with("L SCH") => Some(l[..i].to_string()), _ => None }
        } else { Some(l.clone()) }
    }).collect())).collect();
    let (d2, n2, ..) = ra_digest(&ps);
    eprintln!("dip69 golden, sch log: {n2} lines after the strip ({n_sch} SCH records out: {n_arm} would-arms, {n_end} window ends), sha256 {d2}");
    assert!(n_arm > 0 && n_end > 0, "SCH must have would-armed on the tapes: {n_sch} records");
    assert_eq!(d2, DIP63_GOLDEN_RA, "SCH in log must not change any other record");
    let _ = std::fs::remove_file(&led);
}

// ---------------------------------------------------------------------------------------------------------------- the tape replay
/// THE PARITY RUN (not a unit test: `SCH_REPLAY_IN=... SCH_REPLAY_OUT=... SCH_REPLAY_LEDGER=... SCH_REPLAY_BOTS=... cargo test --release --bin
/// snipe_engine dip69_sch_replay -- --ignored --nocapture`): the engine in LOG mode (no send path, no RPC: the test probe) over a recorder
/// day (mk_replay_input.py: every executed curve trade and every create in chain order), T2 off (whale_pct 101: no T2 window can take a token),
/// the bot list = the run's botdepth list (SCH_REPLAY_BOTS), optional blocklist (SCH_REPLAY_BLOCKLIST); every SCH record to SCH_REPLAY_OUT
#[test]
#[ignore]
fn dip69_sch_replay() {
    use std::io::{Read, Write};
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let (inp, outp, led, bots) = (env("SCH_REPLAY_IN"), env("SCH_REPLAY_OUT"), env("SCH_REPLAY_LEDGER"), env("SCH_REPLAY_BOTS"));
    let extra = std::env::var("SCH_REPLAY_CTL").unwrap_or_default();
    let ctl = tmp("replay_ctl.json", &format!(r#"{{"sch": "log", "sch_ledger": "{led}"{}{extra}}}"#, if extra.is_empty() { "" } else { ", " }));
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.85",
        "--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", &bots, "--presend-live-ledger-control", &ctl, "--presend-live-ms", "50"].iter().map(|s| s.to_string()).collect();
    if let Ok(bl) = std::env::var("SCH_REPLAY_BLOCKLIST") { a.extend(["--presend-live-blocklist".to_string(), bl]); }
    let ps = arbx::presend::Params { whale_pct: 101.0, tp: 0.20, sl: 0.20, ..Default::default() };
    let cfg = Cfg::from_argv(&a, &ps, true, 1_000_000_000).unwrap().unwrap();
    let (mut p, _atx, orx) = PsLive::for_test(cfg, USER);
    loaded(&mut p);
    let f = std::fs::File::open(&inp).unwrap();
    let mut rd = std::io::BufReader::with_capacity(1 << 24, f);
    let mut hdr = [0u8; 24];
    rd.read_exact(&mut hdr).unwrap();
    assert_eq!(&hdr[..8], b"SCHR1\0\0\0");
    let nk = u64::from_le_bytes(hdr[8..16].try_into().unwrap()) as usize;
    let nr = u64::from_le_bytes(hdr[16..24].try_into().unwrap());
    let mut keys = vec![[0u8; 32]; nk];
    for k in keys.iter_mut() { rd.read_exact(k).unwrap(); }
    let mut out = std::io::BufWriter::new(std::fs::File::create(&outp).unwrap());
    let mut keep = |orx: &crossbeam_channel::Receiver<Out>, out: &mut std::io::BufWriter<std::fs::File>| -> usize {
        let mut n = 0;
        for o in orx.try_iter() { if let Out::Rec(v) = o { let ev = v["ev"].as_str().unwrap_or(""); if ev.starts_with("presend_sch_") || ev.starts_with("sch_") { writeln!(out, "{v}").unwrap(); n += 1; } } }
        n
    };
    let launch = |m: &Pk| -> Option<Launch> { Some(snipe_build::launch_from_target(*m, *m)) };
    let (mut cur, mut trades, mut creates, mut mayhem): ((u64, u32, u32), Vec<TradeEvent>, Vec<CreateEvent>, bool) = ((0, 0, 0), Vec::new(), Vec::new(), false);
    let (mut n_tx, mut n_out, mut last_slot) = (0u64, 0usize, 0u64);
    let t0 = Instant::now();
    let mut flush = |p: &mut PsLive, cur: (u64, u32, u32), trades: &mut Vec<TradeEvent>, creates: &mut Vec<CreateEvent>, mayhem: bool| {
        if trades.is_empty() && creates.is_empty() { return; }
        let (s, i, bt) = cur;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&s.to_be_bytes()); sig[8..12].copy_from_slice(&i.to_be_bytes()); sig[12] = 0x69;
        let x = arbx::feeds::ExecInfo { index: i as u64, fee: 5_000, ok: true, trades: std::mem::take(trades), creates: std::mem::take(creates), mayhem };
        let t = bt as u64 * 1_000_000_000 + i as u64 * 1_000;
        let a = arbx::feeds::Arrival { feed: 0, slot: s, t_rx: t, t_decoded: t, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], ..Default::default() }, poh: None,
            raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        p.on_exec(&a, &x, s, launch, &|_| false, None);
    };
    let mut rec = [0u8; 80];
    for _ in 0..nr {
        rd.read_exact(&mut rec).unwrap();
        let s = u64::from_le_bytes(rec[0..8].try_into().unwrap());
        let i = u32::from_le_bytes(rec[8..12].try_into().unwrap());
        let kind = rec[16];
        let buy = rec[17] == 1;
        let bt = u32::from_le_bytes(rec[20..24].try_into().unwrap());
        let (mi, ui, xi) = (u32::from_le_bytes(rec[24..28].try_into().unwrap()) as usize, u32::from_le_bytes(rec[28..32].try_into().unwrap()) as usize, u32::from_le_bytes(rec[32..36].try_into().unwrap()) as usize);
        let q = |o: usize| u64::from_le_bytes(rec[o..o + 8].try_into().unwrap());
        if (s, i) != (cur.0, cur.1) {
            flush(&mut p, cur, &mut trades, &mut creates, mayhem);
            mayhem = false;
            n_tx += 1;
            if s > last_slot { if last_slot > 0 && s / 50 != last_slot / 50 { p.tick(s, None); let _ = p.take_cmds(); n_out += keep(&orx, &mut out); } last_slot = s; }
            cur = (s, i, bt);
        }
        if cur.2 == 0 { cur.2 = bt; }
        if kind == 0 {
            trades.push(TradeEvent { mint: keys[mi], sol: q(40), tok: q(48), buy, user: keys[ui], vsol: q(56), vtok: q(64), fbps: 95, cbps: 30 });
        } else {
            creates.push(CreateEvent { mint: keys[mi], bonding_curve: [0; 32], user: keys[ui], creator: keys[xi] });
            if kind == 2 { mayhem = true; }
        }
    }
    flush(&mut p, cur, &mut trades, &mut creates, mayhem);
    p.sch69_slot(last_slot + 3_000, 0, &|_| None, &|_| false);
    p.sch69.last_status = None;
    p.sch69_tick();
    n_out += keep(&orx, &mut out);
    out.flush().unwrap();
    eprintln!("dip69 SCH replay: {nr} records, {n_tx} txs, {n_out} SCH records -> {outp} in {:.0} s | {}", t0.elapsed().as_secs_f64(), p.sch69_status());
    let _ = std::fs::remove_file(&ctl);
}
