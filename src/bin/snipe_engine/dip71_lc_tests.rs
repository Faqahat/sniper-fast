// =====================================================================================================================
// dip71 LEADCOPY tests (ps71_lc.rs; the pure parts: src/lc.rs)
//  * the keys, refusals (a misspelled lc_* key, the per-buy cap), THE HOLD, a dry run refuses live, "off" / absent = nothing at all, the tables
//    file on its thread (a bad file keeps the old one)
//  * LOG end to end on scripted tokens: a precursor's first buy -> presend_lc_would_arm; a second precursor extends the window; a leader's
//    buy inside it = the would-fill; presend_lc_window_end once the 25-slot exit is known, its paper = the study's back-run on the same
//    trades; the skips (a leader holds, one trip per token, another window armed); a leader's buy before the first slot; an expired window;
//    the status line's stage-0 numbers
//  * LIVE end to end: going live waits for the guard check; a T2-path window tagged "lc" whose guard set = one 1-token floor on each
//    leader's ATA (max_viol n - 1); the fill behind the leader's buy (tx_behind); the 25-slot timer exit (no TP); budgets and stops back to
//    LOG (held); T2 / RA take the token over
//  * THE TRY: the sender's builder with the 6 on-chain leaders under the largest shapes <= 1,232 bytes; the guard instruction = the study's
//    layout [0x54, 0x05, deadline, n, n - 1, n x 1]; written for the LiteSVM test when LC_GUARD_IX_OUT is set
//  * the GOLDEN: "leadcopy" off = dip70's digest; "leadcopy" log with LC's records, lines and parts cut out = the same digest
//  * the TAPE REPLAY (#[ignore]: the parity run, BUILD.md 5)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps43_guard::{self as g43m, GTry};
use super::super::dip65_tests::{golden_ra_lines, ra_digest, cut_key, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::lc as lx;
use snipe_guard::logic as sgl;

const USER: Pk = [0x5Au8; 32];
static LC_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// the six on-chain leaders (3qWX's check accounts, 8 Dec)
const LEADERS6: [&str; 6] = ["CyaE1VxvBrahnPWkqm5VsdCvyS2QmNht2UFrKJHga54o", "ardinRsN1mNYVeoJWTBsWeYeXvuR9UUDGMsCDKpb6AT", "ACTbvbNm5qTLuofNRPxFPMtHAAtdH1CtzhCZatYHy831",
    "Bi4rd5FH5bYEN8scZ7wevxNZyNmKHdaBcvewdPFxYdLt", "4BdKaxN8G6ka4GYtQQWk4G4dZRUTX2vQH9GcXdBREFUk", "4vw54BmAogeRV3vPKWyFet5yf8DTLcREzdSzx4rw9Ud9"];
const L1: Pk = [0x31; 32];
const L2: Pk = [0x32; 32];
const P1: Pk = [0x41; 32];
const P2: Pk = [0x42; 32];

fn tmp(tag: &str, body: &str) -> String {
    let p = std::env::temp_dir().join(format!("dip71_lc_{}_{tag}", std::process::id()));
    std::fs::write(&p, body).unwrap();
    p.display().to_string()
}
fn tables_file(tag: &str, leaders: &[Pk], prec: &[Pk]) -> String {
    let pm: serde_json::Map<String, serde_json::Value> = prec.iter().map(|p| (b58(p), serde_json::json!({"n": 10, "hits": 3, "prec": 0.3, "value": 0.2}))).collect();
    tmp(&format!("tables_{tag}.json"), &serde_json::json!({"leaders": leaders.iter().map(b58).collect::<Vec<_>>(), "precursors": pm, "built": "test", "days": ["d1", "d2"]}).to_string())
}
/// the test probe with T2 OFF (whale_pct 101: no T2 window takes a token; precedence has its own test)
fn ctx(extra: &[&str]) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>) { ctx_w(extra, 101.0) }
fn ctx_w(extra: &[&str], whale_pct: f64) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.5", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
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
/// wait for the tables' loader thread, then the tick takes them
fn loaded(p: &mut PsLive) {
    for _ in 0..300 { p.lc71_tick(); if p.lc71.tab.is_some() && !p.lc71.tab_loading_now() { return; } std::thread::sleep(Duration::from_millis(10)); }
    panic!("the tables did not load");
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
fn sig_of(slot: u64, idx: u64) -> [u8; 64] { let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x71; sig }
fn exec(p: &mut PsLive, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
    let sig = sig_of(slot, idx);
    let t = arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], num_signers: 1, ..Default::default() };
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 400_000_000 + idx, t_decoded: slot * 400_000_000 + idx, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    let launch = |m: &Pk| -> Option<Launch> { Some(snipe_build::launch_from_target(*m, [0xC1; 32])) };
    p.on_arrival(&a, slot);
    p.on_exec(&a, &x, slot, launch, &|_| false, None);
}
/// a token created at b0 (a dev buy), two early buyers -> the curve
fn create(p: &mut PsLive, mint: Pk, b0: u64) -> Tk {
    let mut tk = Tk { mint, v: 30_000_000_000, t: 1_073_000_000_000_000 };
    let dev = tk.buy([0xC1; 32], 500_000_000);
    exec(p, b0, 1, vec![dev], vec![CreateEvent { mint, bonding_curve: [0x78; 32], user: [0xC1; 32], creator: [0xC1; 32] }]);
    for (k, u) in [[0x51u8; 32], [0x52; 32]].iter().enumerate() { let e = tk.buy(*u, 300_000_000); exec(p, b0 + 1, 3 + k as u64, vec![e], vec![]); }
    tk
}

#[test]
fn dip71_lc_ctl_parse() {
    let c = parse(r#"{"toolmark": "log"}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let c = parse(r#"{"leadcopy": "live", "lc_tables": "/x/t.json", "lc_window": 20, "lc_k": 12, "lc_exit": 25, "lc_size": 0.1, "lc_max_windows": 3, "lc_max_up": 0.9,
        "lc_after": 2, "lc_max_age": 0, "lc_program": "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ", "lc_max_fills": 150, "lc_fee_cap": 0.3, "lc_loss_cap": 0.15,
        "lc_stop_mean": -2, "lc_stop_after": 60, "lc_stop_tx": 60, "lc_stop_hours": 2, "lc_note": "x"}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!(c.mode, Kv::Val(M3::Live));
    for (j, k, why) in [(r#"{"leadcopy": "on"}"#, K_MODE, "off | log | live"), (r#"{"lc_size": 3}"#, K_SIZE, "0.001..2"), (r#"{"lc_size": 1.5}"#, K_SIZE, "per-buy cap"),
        (r#"{"lc_k": 0}"#, K_K, "1..64"), (r#"{"lc_window": 0}"#, K_WINDOW, "1..200"), (r#"{"lc_max_up": 1.0}"#, K_UP, "0.05..0.99"), (r#"{"lc_tables": ""}"#, K_TABLES, "a path"),
        (r#"{"lc_fee_cap": 0}"#, K_FEE, "0.001..10"), (r#"{"lc_stop_mean": 1}"#, K_SMEAN, "-1000..0"), (r#"{"lc_program": "xyz"}"#, K_PROG, "base58"),
        (r#"{"lc_windows": 3}"#, "lc_?", "unknown LEADCOPY key")] {
        let c = parse(j).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    // a refused key keeps the value in force; an absent key goes back to its default
    let _g = LC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _atx, orx) = ctx(&[]);
    p.lc71_apply(parse(r#"{"leadcopy": "log", "lc_k": 8, "lc_size": 0.2}"#), "t");
    assert_eq!((p.lc71.k.k, p.lc71.k.size), (8, 200_000_000));
    p.lc71_apply(parse(r#"{"leadcopy": "log", "lc_k": 0, "lc_size": 0.2}"#), "t");
    assert_eq!(p.lc71.k.k, 8, "the old value stays");
    p.lc71_apply(parse(r#"{"leadcopy": "log"}"#), "t");
    assert_eq!((p.lc71.k.k, p.lc71.k.size, p.lc71.k.window, p.lc71.k.exit), (12, 100_000_000, 20, 25));
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ok"] == false && x["key"] == K_K) && l.iter().any(|x| x.contains("\"lc_k\" REFUSED")), "{l:?}");
}

#[test]
fn dip71_lc_absent_off_held_dry() {
    let _g = LC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // absent / "off": nothing at all
    let (mut p, _atx, orx) = ctx(&[]);
    p.lc71_apply(parse(r#"{"note": "x"}"#), "t");
    p.lc71_apply(parse(r#"{"leadcopy": "off", "lc_k": 4}"#), "t");
    let (r, l) = drain(&orx);
    assert!(r.is_empty() && l.is_empty() && !p.lc71.used && !p.lc71.on() && p.lc71_status().is_empty() && p.lc71_finish().is_none() && p.lc71_fs().is_none());
    // the first read says live: HELD at log; log releases; live goes to the guard check first
    let tab = tables_file("held", &[L1, L2], &[P1]);
    let (mut p, _atx, orx) = ctx(&[]);
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "live", "lc_tables": "{tab}"}}"#)), "t");
    assert!(p.lc71.held && p.lc71.mode == M3::Log && p.lc71.live == LiveSt::No);
    loaded(&mut p);
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["err"] == "held") && r.iter().any(|x| x["ev"] == "lc_tables" && x["ok"] == true && x["precursors"] == 1), "{r:?}");
    assert!(l.iter().any(|x| x.contains("LEADCOPY TABLES loaded: 2 leaders")), "{l:?}");
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "live", "lc_tables": "{tab}"}}"#)), "t");
    assert_eq!(p.lc71.mode, M3::Log, "still held");
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"}}"#)), "t");
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "live", "lc_tables": "{tab}"}}"#)), "t");
    assert!(!p.lc71.held && p.lc71.mode == M3::Live && p.lc71.live != LiveSt::Live, "live waits for the guard check");
    // without an async runtime the check cannot run: refused, back to log (fail closed)
    p.lc71_tick();
    let (r, l) = drain(&orx);
    assert!(p.lc71.mode == M3::Log && matches!(p.lc71.live, LiveSt::Refused(_)) && r.iter().any(|x| x["ev"] == "lc_live" && x["ok"] == false), "{l:?}");
    assert!(l.iter().any(|x| x.contains("LEADCOPY live REFUSED")), "{l:?}");
    // a bad tables file: said, the old one stays
    let bad = tmp("bad_tables.json", r#"{"leaders": [], "precursors": {}}"#);
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{bad}"}}"#)), "t");
    for _ in 0..300 { p.lc71_tick(); if !p.lc71.tab_loading_now() { break; } std::thread::sleep(Duration::from_millis(10)); }
    p.lc71_tick();
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "lc_tables" && x["ok"] == false) && l.iter().any(|x| x.contains("TABLES NOT loaded") && x.contains("the old ones stay")), "{l:?}");
    assert_eq!(p.lc71.tab.as_ref().map(|t| t.leaders.len()), Some(2));
    // off: everything dropped
    p.lc71_apply(parse(r#"{"leadcopy": "off"}"#), "t");
    assert!(!p.lc71.on() && p.lc71.wins.is_empty());
    // a dry run refuses live
    let (mut p, _atx, orx) = ctx(&["--presend-live-dry"]);
    p.lc71_apply(parse(r#"{"leadcopy": "log"}"#), "t");
    p.lc71_apply(parse(r#"{"leadcopy": "live"}"#), "t");
    let (_, l) = drain(&orx);
    if p.cfg.dry { assert!(p.lc71.mode == M3::Log && l.iter().any(|x| x.contains("a dry run")), "{l:?}"); }
    for f in [tab, bad] { let _ = std::fs::remove_file(f); }
}

#[test]
fn dip71_lc_log_end_to_end() {
    let _g = LC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let tab = tables_file("log", &[L1, L2], &[P1, P2]);
    let (mut p, _atx, orx) = ctx(&[]);
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"}}"#)), "t");
    loaded(&mut p);
    let _ = drain(&orx);
    let b0 = 10_000u64;
    let mut tk = create(&mut p, [0x77; 32], b0);
    // the would-window's tape from its arm on (the paper's market), kept here the same way
    let mut tape = lx::Tape::default();
    let put = |t: &mut lx::Tape, s: u64, i: u32, e: &TradeEvent| t.push(lx::Row { s, i, j: 0, buy: e.buy, vsol: e.vsol, vtok: e.vtok });
    // the precursor's first buy at b0 + 2 -> a would-arm [b0 + 3, b0 + 22]
    let pb = tk.buy(P1, 1_500_000_000);
    put(&mut tape, b0 + 2, 5, &pb);
    exec(&mut p, b0 + 2, 5, vec![pb.clone()], vec![]);
    let (r, l) = drain(&orx);
    let wa = r.iter().find(|x| x["ev"] == "presend_lc_would_arm").unwrap_or_else(|| panic!("{r:?}"));
    assert!(wa["mode"] == "log" && wa["w"].is_null() && wa["precursor"] == b58(&P1) && wa["lo"] == b0 + 3 && wa["hi"] == b0 + 22 && wa["leaders"] == 2 && wa["age"] == 2, "{wa}");
    assert!(wa["leader_wallets"].as_array().unwrap().len() == 2 && wa["drop"] == -0.9 && wa["k"] == 12, "{wa}");
    assert!(l.iter().any(|x| x.contains("LC WOULD ARM s1")), "{l:?}");
    assert!(p.armed.is_empty() && p.sh.wins.lock().unwrap().is_empty(), "log: nothing armed");
    // the precursor's second buy is not a first buy; a second precursor's first buy at b0 + 10 extends the window to b0 + 30
    let pb2 = tk.buy(P1, 200_000_000);
    put(&mut tape, b0 + 4, 2, &pb2);
    exec(&mut p, b0 + 4, 2, vec![pb2], vec![]);
    let q = tk.buy(P2, 700_000_000);
    put(&mut tape, b0 + 10, 7, &q);
    exec(&mut p, b0 + 10, 7, vec![q], vec![]);
    assert_eq!((p.lc71.wins.len(), p.lc71.wins[0].hi, p.lc71.n.merged, p.lc71.n.would), (1, b0 + 30, 1, 1));
    // the leader's buy at b0 + 12 (index 20): the would-fill; followers pile in behind it
    let lb = tk.buy(L1, 3_000_000_000);
    put(&mut tape, b0 + 12, 20, &lb);
    exec(&mut p, b0 + 12, 20, vec![lb], vec![]);
    assert_eq!(p.lc71.wins[0].end, Some((b0 + 12, "leader_bought")));
    assert!(p.lc71.wins[0].lead.is_some_and(|l| l.first && l.w == L1));
    for (s, i, sol) in [(b0 + 12, 30u64, 1_000_000_000u64), (b0 + 12, 60, 800_000_000), (b0 + 13, 4, 2_000_000_000), (b0 + 20, 9, 500_000_000)] {
        let e = tk.buy([0x60 + (i as u8 % 32); 32], sol); put(&mut tape, s, i as u32, &e); exec(&mut p, s, i, vec![e], vec![]);
    }
    let sd = tk.sell([0x6E; 32], 1_000_000_000_000);
    put(&mut tape, b0 + 30, 3, &sd);
    exec(&mut p, b0 + 30, 3, vec![sd], vec![]);
    // nothing final before the exit slot (b0 + 12 + 25) passed
    assert!(drain(&orx).0.iter().all(|x| x["ev"] != "presend_lc_window_end"));
    let e = tk.buy([0x22; 32], 100_000_000);
    put(&mut tape, b0 + 37, 2, &e);
    exec(&mut p, b0 + 37, 2, vec![e], vec![]);
    p.lc71_slot(b0 + 40, (b0 + 40) * 400_000_000);
    let (r, _) = drain(&orx);
    let we = r.iter().find(|x| x["ev"] == "presend_lc_window_end").unwrap_or_else(|| panic!("{r:?}"));
    assert!(we["end"]["why"] == "leader_bought" && we["end"]["slot"] == b0 + 12 && we["leader_bought"] == true && we["leader"]["wallet"] == b58(&L1), "{we}");
    assert!(we["leader"]["slots_into_window"] == 9 && we["leader"]["first_buy"] == true && we["precursors"].as_array().unwrap().len() == 2 && we["hi"] == b0 + 30, "{we}");
    // the paper = the study's back-run on the same trades (k 27 tx behind the leader's buy: the state after the (b0 + 12, 20) buy)
    let (k27, _, xs) = lx::backrun(&tape, (b0 + 12, 20), Some(27), 1.0, 25);
    assert_eq!(xs, b0 + 37);
    assert!((we["paper"]["grid"]["k27"].as_f64().unwrap() - k27).abs() < 1e-6, "{we}");
    let ours = lx::backrun_ours(&tape, (b0 + 12, 20), 1.0, 25);
    assert!((we["paper"]["ours"].as_f64().unwrap() - ours).abs() < 1e-6, "{we}");
    // the bill: 12 tries x 10,500 lamports per armed slot, b0 + 3 .. b0 + 12 = 10 slots
    assert!(we["paper"]["armed_slots"] == 10 && we["paper"]["bill"] == 12 * 10 * 10_500 && we["would_fill"]["slot"] == b0 + 12, "{we}");
    assert!((we["paper"]["net_ours"].as_f64().unwrap() - (ours - 1_260_000.0 / 1e9)).abs() < 1e-6);
    assert_eq!((p.lc71.n.done, p.lc71.n.lead_in, p.lc71.n.fills), (1, 1, 1));
    // ONE TRIP: the token's trip is taken; a third precursor buy (P2 again is not first; the token is done anyway)
    let tab2 = tables_file("log2", &[L1, L2], &[P1, P2, [0x43; 32]]);
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab2}"}}"#)), "t");
    loaded(&mut p);
    let x = tk.buy([0x43; 32], 300_000_000);
    exec(&mut p, b0 + 41, 3, vec![x], vec![]);
    // A LEADER HOLDS: on a second token L2 bought before the precursor -> no arm
    let mut t2 = create(&mut p, [0x78; 32], b0 + 100);
    let l2 = t2.buy(L2, 2_000_000_000);
    exec(&mut p, b0 + 101, 9, vec![l2], vec![]);
    let pz = t2.buy(P1, 1_000_000_000);
    exec(&mut p, b0 + 102, 2, vec![pz], vec![]);
    // A LEADER BEFORE THE FIRST SLOT: a third token, the leader buys in the precursor's own slot after it
    let mut t3 = create(&mut p, [0x79; 32], b0 + 200);
    let pa = t3.buy(P1, 1_000_000_000);
    exec(&mut p, b0 + 202, 2, vec![pa], vec![]);
    let la = t3.buy(L1, 2_000_000_000);
    exec(&mut p, b0 + 202, 9, vec![la], vec![]);
    // EXPIRED: a fourth token, no leader
    let mut t4 = create(&mut p, [0x7A; 32], b0 + 300);
    let pc = t4.buy(P2, 1_000_000_000);
    exec(&mut p, b0 + 302, 2, vec![pc], vec![]);
    let e = t4.buy([0x22; 32], 100_000_000);
    exec(&mut p, b0 + 330, 1, vec![e], vec![]);
    let (r, _) = drain(&orx);
    let sk: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "presend_lc_skip").collect();
    assert!(sk.iter().any(|x| x["why"] == "lc_one_trip" && x["mint"] == b58(&tk.mint)), "{sk:?}");
    assert!(sk.iter().any(|x| x["why"] == "lc_leader_holds" && x["leader"]["wallet"] == b58(&L2) && x["leader"]["src"] == "trades"), "{sk:?}");
    let ends: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "presend_lc_window_end").collect();
    assert!(ends.iter().any(|x| x["end"]["why"] == "leader_before_window" && x["paper"]["armed_slots"] == 0 && x["leader_bought"] == false), "{ends:?}");
    assert!(ends.iter().any(|x| x["end"]["why"] == "expired" && x["paper"]["armed_slots"] == 20 && x["paper"]["bill"] == 12 * 20 * 10_500), "{ends:?}");
    // the status line (stage 0's numbers)
    p.lc71.last_status = None;
    p.lc71_tick();
    let (r, l) = drain(&orx);
    let st = r.iter().find(|x| x["ev"] == "lc_status").unwrap();
    assert!(st["would_arms"] == 3 && st["ended"] == 3 && st["leader_in"] == 1 && st["skips"]["lc_leader_holds"] == 1 && st["stage0"]["would_fills"] == 1, "{st}");
    assert!(l.iter().any(|x| x.starts_with("LC status: LOG | tables 2 leaders 3 precursors") && x.contains("STAGE-0")), "{l:?}");
    assert!(p.status().contains(" | LC LOG: would-arms 3"), "{}", p.status());
    assert!(p.lc71_fs().is_some() && p.lc71_finish().unwrap()["would_arms"] == 3);
    for f in [tab, tab2] { let _ = std::fs::remove_file(f); }
}

#[test]
fn dip71_lc_live_end_to_end() {
    // the lock order of every test here: ACCT_TESTS, then LC_TESTS (the golden takes both; never the other way round)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = LC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let tab = tables_file("live", &[L1, L2], &[P1, P2]);
    let (mut p, atx, orx) = ctx(&[]);
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"}}"#)), "t");
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "live", "lc_tables": "{tab}", "lc_size": 0.1}}"#)), "t");
    loaded(&mut p);
    assert!(p.lc71.mode == M3::Live && p.lc71.live == LiveSt::Verifying);
    // a would-arm before the guard is verified: no live window ("guard_verifying")
    let b0 = 20_000u64;
    let mut t0 = create(&mut p, [0x87; 32], b0 - 50);
    let e = t0.buy(P1, 1_000_000_000);
    exec(&mut p, b0 - 48, 2, vec![e], vec![]);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_lc_would_arm" && x["not_armed"] == "guard_verifying" && x["w"].is_null()), "{r:?}");
    p.lc71_set_verified(Ok("test: simulated".into()));
    let (r, l) = drain(&orx);
    assert!(p.lc71.live == LiveSt::Live && r.iter().any(|x| x["ev"] == "lc_live" && x["ok"] == true) && l.iter().any(|x| x.contains("LEADCOPY LIVE")), "{l:?}");
    let mut tk = create(&mut p, [0x88; 32], b0);
    let pb = tk.buy(P1, 1_000_000_000);
    exec(&mut p, b0 + 2, 5, vec![pb], vec![]);
    let (r, l) = drain(&orx);
    let arm = r.iter().find(|x| x["ev"] == "presend_live_arm").unwrap_or_else(|| panic!("{r:?}"));
    let id = arm["w"].as_u64().unwrap();
    assert!(arm["kind"] == "lc" && arm["spend"] == 100_000_000 && arm["en_slot"] == b0 + 22 && arm["drop"] == -0.9 && arm["lc"]["precursor"] == b58(&P1), "{arm}");
    assert!(arm["lc"]["leaders"].as_array().unwrap().len() == 2 && arm["lc"]["max_viol"] == 1 && arm["lc"]["floor_raw"] == 1_000_000, "{arm}");
    assert!(r.iter().any(|x| x["ev"] == "presend_lc_would_arm" && x["w"] == id && x["mode"] == "live"));
    assert!(l.iter().any(|x| x.contains(&format!("LC ARM w{id}"))), "{l:?}");
    assert!(p.lc71_w(id) && ps71_lc::is_win(id) && p.armed.get(&tk.mint) == Some(&id));
    // THE SENDER'S VIEW: the guard set = one 1-token floor on each leader's Token-2022 ATA of the mint, max_viol 1, the limit 1.9x
    let s = ps71_lc::live_set(id).expect("the live guard set");
    assert_eq!((s.n, s.h.n, s.g.max_leavers, s.g.mode, s.up), (2, 2, 1, g43m::Mode::Holders, 0.9));
    for (k, l) in [L1, L2].iter().enumerate() {
        assert_eq!(s.h.f[k], (arbx::pda::ata(l, &tk.mint, &arbx::pda::TOKEN_2022), 1u32, *l));
    }
    {
        let g = p.sh.wins.lock().unwrap();
        let sw = g.iter().find(|w| w.id == id).unwrap();
        assert!(sw.spend == 100_000_000 && !sw.rearm && sw.en_slot == b0 + 22 && sw.pace.iv > 0);
        assert_eq!(pssend63::arm_k(sw), Some(sendctl::ArmK::Lc), "send_lc picks its profile");
        // the limit above the latest price: (1 + 0.9) x
        let (_, lim, _) = att_limit(sw, -s.up).unwrap();
        assert!((lim / (sw.vsol as f64 / sw.vtok as f64) - 1.9).abs() < 1e-6);
    }
    assert_eq!(p.w_spend(id), 100_000_000);
    // a second precursor's first buy extends the live window
    let q = tk.buy(P2, 300_000_000);
    exec(&mut p, b0 + 8, 3, vec![q], vec![]);
    assert_eq!((p.wins.get(&id).unwrap().en_slot, p.sh.wins.lock().unwrap().iter().find(|w| w.id == id).unwrap().en_slot), (b0 + 28, b0 + 28));
    // a try (as the sender registers it), the leader's buy, then our fill 5 tx behind it
    let (wv, wt) = p.sh.wins.lock().unwrap().iter().find(|x| x.id == id).map(|x| (x.vsol, x.vtok)).unwrap();
    let sg = sig_of(b0 + 12, 77);
    let roles = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
    atx.send(Att { sp: None, w: id, n: 1, mint: tk.mint, sig: sg, tag: pl::PS_TAG | 0x71, path: "helius-ps".into(), client: "JitoLabs".into(), slot: b0 + 12, deadline: b0 + 13,
        lim: wv as f64 / wt as f64 * 1.9, min_out: 1, p_sign: wv as f64 / wt as f64, sign_pos: (b0 + 8, 3, 0), t_send: (b0 + 12) * 400_000_000, roles, tip: 200_000, wst: "written",
        ob6: 0.0, grd: Default::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
    let lb = tk.buy(L1, 3_000_000_000);
    exec(&mut p, b0 + 12, 20, vec![lb], vec![]);
    let ours = tk.buy(USER, (100_000_000f64 / 1.0125) as u64);
    let xf = arbx::feeds::ExecInfo { index: 26, fee: 5_090, ok: true, trades: vec![ours], creates: Vec::new(), mayhem: false };
    let af = arbx::feeds::Arrival { feed: 0, slot: b0 + 12, t_rx: (b0 + 12) * 400_000_000 + 26, t_decoded: (b0 + 12) * 400_000_000 + 26, executed: Some(true),
        tx: arbx::tx::Tx { sig: sg, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(xf.clone())) };
    p.on_arrival(&af, b0 + 12);
    p.on_exec(&af, &xf, b0 + 12, |m: &Pk| Some(snipe_build::launch_from_target(*m, [0xC1; 32])), &|_| false, None);
    let (r, l) = drain(&orx);
    let fill = r.iter().find(|x| x["ev"] == "presend_live_fill").unwrap_or_else(|| panic!("{r:?}"));
    assert!(fill["kind"] == "lc" && fill["spend"] == 100_000_000 && fill["lc"]["sid"] == 2 && fill["lc"]["leader"]["wallet"] == b58(&L1) && fill["lc"]["exit"] == 25, "{fill}");
    assert!(fill["lc"]["tx_behind"] == 5 && fill["lc"]["trig"]["src"] == "arm" && fill["lc"]["slots_after_leader"] == 0, "{fill}");
    assert!(r.iter().any(|x| x["ev"] == "presend_live_disarm" && x["kind"] == "lc" && x["why"] == "filled" && x["lc"]["sid"] == 2), "{r:?}");
    assert!(l.iter().any(|x| x.contains("PRESEND LIVE FILL") && x.ends_with("[lc]")), "{l:?}");
    assert_eq!((p.lc71.n.live_fills, p.st.fills), (1, 1), "LC's own count and the run's (T2-like)");
    assert!(ps71_lc::is_win(id) && ps71_lc::live_set(id).is_some(), "an ended LC window keeps its guard set: never a T2 try");
    // NO TP: a 3x pump right after the fill does not sell; the 25-slot timer does
    for (s, i) in [(b0 + 12, 40u64), (b0 + 13, 3)] { let e = tk.buy([0x61 + i as u8; 32], 20_000_000_000); exec(&mut p, s, i, vec![e], vec![]); }
    assert!(drain(&orx).0.iter().all(|x| x["ev"] != "presend_live_exit"), "no take-profit for an LC position");
    p.tick(b0 + 36, None);
    assert!(drain(&orx).0.iter().all(|x| x["ev"] != "presend_live_exit"), "not before land + 25");
    p.tick(b0 + 37, None);
    let (r, _) = drain(&orx);
    let ex = r.iter().find(|x| x["ev"] == "presend_live_exit").unwrap_or_else(|| panic!("{r:?}"));
    assert!(ex["kind"] == "lc" && ex["why"] == "time-limit" && ex["slots_held"] == 25, "{ex}");
    let cmds = p.take_cmds();
    let (pid, round) = cmds.iter().find_map(|c| if let Cmd::Sell { pid, round, .. } = c { Some((*pid, *round)) } else { None }).expect("a sell round");
    p.on_msg(PsMsg::Sold(tk.mint, pid, round, SellOut { sold_at: Some(b0 + 38), sigs: vec![("LCSELL".into(), true, 120_000_000)], last: None, attempts: 1, last_qty: (1, true),
        first_send_us: None }), &|_| false);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_close" && x["kind"] == "lc"), "{r:?}");
    let rz = p.take_cmds().into_iter().find(|c| matches!(c, Cmd::Realized { .. })).expect("realized");
    if let Cmd::Realized { wd, .. } = rz { assert_eq!(wd.as_ref().map(|x| (x.0, x.1)), Some(("lc", "lc"))); }
    assert!(p.lc71_rz(id).is_some());
    // the would-window's end record (live: its live_end and live_fill)
    p.lc71_slot(b0 + 60, (b0 + 60) * 400_000_000);
    let (r, _) = drain(&orx);
    let we = r.iter().find(|x| x["ev"] == "presend_lc_window_end" && x["w"] == id).unwrap_or_else(|| panic!("{r:?}"));
    assert!(we["live_end"] == "filled" && we["live_fill"]["slot"] == b0 + 12 && we["mode"] == "live" && we["leader_bought"] == true, "{we}");
    // T2 / RA take a live LC window's token over ("superseded")
    let mut t2 = create(&mut p, [0x99; 32], b0 + 100);
    let e = t2.buy(P1, 1_000_000_000);
    exec(&mut p, b0 + 102, 1, vec![e], vec![]);
    let id2 = p.armed.get(&t2.mint).copied().expect("a second live window");
    p.lc71_take_over(&t2.mint);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_disarm" && x["w"] == id2 && x["why"] == "superseded" && x["kind"] == "lc"), "{r:?}");
    assert!(!p.armed.contains_key(&t2.mint) && p.lc71.n.superseded == 1);
    // the window stops lc_after slots after the leader's buy
    let mut t3 = create(&mut p, [0x9A; 32], b0 + 200);
    let e = t3.buy(P1, 1_000_000_000);
    exec(&mut p, b0 + 202, 1, vec![e], vec![]);
    let id3 = p.armed.get(&t3.mint).copied().expect("a third live window");
    let lb = t3.buy(L2, 2_000_000_000);
    exec(&mut p, b0 + 205, 4, vec![lb], vec![]);
    let e = t3.buy([0x22; 32], 100_000_000);
    exec(&mut p, b0 + 208, 1, vec![e], vec![]);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_disarm" && x["w"] == id3 && x["why"] == "lc_after"), "{r:?}");
    // a budget: back to LOG, held until the key is written again
    p.lc71.n.live_fills = 150;
    p.lc71_fill_done();
    let (r, l) = drain(&orx);
    assert!(p.lc71.mode == M3::Log && p.lc71.budget == Some("lc_max_fills") && r.iter().any(|x| x["ev"] == "lc_budget") && l.iter().any(|x| x.contains("LC BUDGET REACHED")), "{l:?}");
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "live", "lc_tables": "{tab}"}}"#)), "t");
    assert_eq!(p.lc71.mode, M3::Log, "\"live\" alone stays held after a budget");
    // the stage-1 stop on the mean: (realized - failed-try fees) / fill < -2 mSOL after 60 fills
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"}}"#)), "t");
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "live", "lc_tables": "{tab}"}}"#)), "t");
    p.lc71_set_verified(Ok("test".into()));
    assert!(p.lc71.mode == M3::Live && p.lc71.live == LiveSt::Live);
    p.lc71.n.live_fills = 60; p.lc71.n.rz_n = 60; p.lc71.n.realized = -130_000_000;
    p.lc71_fill_done();
    let (_, l) = drain(&orx);
    assert!(p.lc71.mode == M3::Log && p.lc71.budget == Some("lc_stop_mean") && l.iter().any(|x| x.contains("LC STOP (lc_stop_mean")), "{l:?}");
    // the landing stop: >= 5 fills in the last 2 h, median tx_behind the leader > 60 (a later slot counts as above)
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"}}"#)), "t");
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "live", "lc_tables": "{tab}"}}"#)), "t");
    p.lc71_set_verified(Ok("test".into()));
    p.lc71.n = Default::default();
    let t0 = 1_000_000_000_000u64;
    p.lc71.t_live = Some(t0);
    for (k, tb) in [Some(200u64), None, Some(150), Some(20), Some(300)].iter().enumerate() { p.lc71.fill_tb.push_back((t0 + 7_000_000_000_000 + k as u64, *tb)); }
    p.lc71.clock = 0;
    p.lc71_slot(1, t0 + 7_300_000_000_000);
    p.lc71_budget();
    let (_, l) = drain(&orx);
    assert!(p.lc71.budget == Some("lc_stop_landing") && l.iter().any(|x| x.contains("LC STOP (lc_stop_landing")), "{l:?}");
    let _ = std::fs::remove_file(&tab);
}

/// PRECEDENCE: T2 armed on the token (a 10% whale buy at the default 5% whale) -> no LC window ("lc_blocked_armed", the armed kind said)
#[test]
fn dip71_lc_t2_precedence() {
    let _g = LC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let tab = tables_file("prec", &[L1], &[P1]);
    let (mut p, _atx, orx) = ctx_w(&[], 5.0);
    p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"}}"#)), "t");
    loaded(&mut p);
    let _ = drain(&orx);
    let b0 = 30_000u64;
    let mut tk = create(&mut p, [0xAA; 32], b0);
    let w = tk.buy([0x33; 32], 4_000_000_000);
    exec(&mut p, b0 + 2, 2, vec![w], vec![]);
    let id = *p.armed.get(&tk.mint).expect("T2 armed on the whale's trigger");
    let e1 = tk.buy(P1, 200_000_000);
    exec(&mut p, b0 + 3, 1, vec![e1], vec![]);
    let (r, _) = drain(&orx);
    let sk = r.iter().find(|x| x["ev"] == "presend_lc_skip").unwrap_or_else(|| panic!("{r:?}"));
    assert!(sk["why"] == "lc_blocked_armed" && sk["armed"]["kind"] == "t2" && sk["armed"]["w"] == id, "{sk}");
    assert!(!r.iter().any(|x| x["ev"] == "presend_lc_would_arm") && p.lc71.n.blocked.get("t2") == Some(&1));
    let _ = std::fs::remove_file(&tab);
}

/// THE LIVE TRY'S BYTES: the sender's builder (try_ixs_k46) with an LC window's guard set built by the engine (the six on-chain leaders):
/// snipe-guard at index 2 = the study's ASSERT [0x54, 0x05 (deadline | floors), deadline u64, n 6, max_viol 5, 6 x floor u32 1], accounts
/// [our wallet (signer)] + the six leaders' Token-2022 ATAs of the mint; <= 1,232 bytes under the largest tip + the loaded-data limit and
/// with 8 leaders. LC_GUARD_IX_OUT=<file>: the instruction written as JSON for the LiteSVM test (program/snipe-guard-svm/tests/v04_lc.rs)
#[test]
fn dip71_lc_live_try_bytes() {
    let _g = LC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // our AMS wallet as the fee payer / the guard's signer (compiled into v0.4); signed with a stand-in key (the size is the same)
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = arbx::tx::pk("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x");
    let l = snipe_build::launch_from_target(arbx::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), arbx::tx::pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
    let mint = l.mint;
    let lh = GuardEnc { disc: 15, op: 4, acct: true };
    let tips: Vec<Pk> = send::known_tip_accounts(config::SendKind::Helius).iter().map(|a| arbx::tx::pk(a)).collect();
    let mut rows = Vec::new();
    let mut out_ix: Option<String> = None;
    for nl in [6usize, 8] {
        let mut ls: Vec<Pk> = LEADERS6.iter().map(|s| arbx::tx::pk(s)).collect();
        for x in 6..nl { ls.push([0xE0 + x as u8; 32]); }
        let tab = tables_file(&format!("bytes{nl}"), &ls, &[P1]);
        let (mut p, _atx, orx) = ctx(&[]);
        p.lc71_apply(parse(&format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"}}"#)), "t");
        loaded(&mut p);
        let _ = drain(&orx);
        p.launches.insert(mint, l.clone());
        p.lc71_set(900 + nl as u64, &mint);
        let s = ps71_lc::live_set(900 + nl as u64).expect("the set");
        assert_eq!((s.h.n as usize, s.g.max_leavers as usize), (nl, nl - 1));
        let w = SWin { id: 900 + nl as u64, mint, launch: l.clone(), st_ns: 0, stop_ns: u64::MAX, en_slot: 10, vsol: 40_000_000_000, vtok: 800_000_000_000_000, fr: 0.0125, pos: (1, 0, 0),
            pace: pl::Pace::new(0, 12, 400_000_000), n: 0, done: false, spend: 1_000_000_000, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None,
            g43: g43m::HSet::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None };
        let (min_out, _, _) = att_limit(&w, -s.up).unwrap();
        for (tip, ll, name) in [(Some((tips[0], 1_000_000u64)), Some(16_777_216u32), "tip + loaded-data limit"), (None, None, "no tip")] {
            let gt: GTry = g43m::try_ixs_k46(Some(&s.g), w.id, false, false, &s.h, arbx::fast::mono_ns(), user, 461_000_123, [9; 32], None, |d| guard_ix_enc(lh, d), |gix| {
                let (mut i, r) = att_ixs_fee(user, &w, min_out, 110_000, 1_850_000, gix, tip); speed16::add_ll(&mut i, ll); (i, r) });
            let raw = build::sign(&build::compile_v0(user, &gt.ixs, [9; 32], &[], &[]).unwrap(), &key);
            assert!(gt.used && gt.nf == nl && gt.dropped == 0 && raw.len() <= 1232, "{name} n {nl}: {} bytes, floors {} dropped {}", raw.len(), gt.nf, gt.dropped);
            let gix = &gt.ixs[gt.roles.guard.unwrap_or(2) as usize];
            assert_eq!(gt.roles.guard, Some(2));
            assert_eq!(gix.program, arbx::tx::pk(ps71_lc::PROGRAM_DEF));
            let mut want = vec![sgl::OP_ASSERT, 0x05];
            want.extend(461_000_123u64.to_le_bytes());
            want.push(nl as u8); want.push(nl as u8 - 1);
            for _ in 0..nl { want.extend(1u32.to_le_bytes()); }
            assert_eq!(gix.data, want, "the study's layout");
            assert!(gix.accounts[0].key == user && gix.accounts[0].signer && !gix.accounts[0].writable && gix.accounts.len() == 1 + nl);
            for (k, a) in gix.accounts[1..].iter().enumerate() { assert!(a.key == arbx::pda::ata(&ls[k], &mint, &arbx::pda::TOKEN_2022) && !a.signer && !a.writable); }
            let gbytes = 3 + gix.accounts.len() + gix.data.len() + 32 * (gix.accounts.len() - 1) + 32;
            rows.push(format!("{name}: {nl} leaders -> {} bytes (guard ix {} bytes incl. its keys)", raw.len(), gbytes));
            if nl == 6 && tip.is_some() {
                // the LiteSVM test's fixture (plain text, hex: the test crate has no JSON / base58 parser)
                let hx = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
                let mut t = format!("# dip71 LC guard instruction (the engine's sender builder, dip71_lc_live_try_bytes); try {} bytes\nprogram {}\ndata {}\ndeadline 461000123\nmint {}\n",
                    raw.len(), hx(&gix.program), hx(&gix.data), hx(&mint));
                for a in &gix.accounts { t.push_str(&format!("account {} {} {}\n", hx(&a.key), a.signer as u8, a.writable as u8)); }
                for x in &ls { t.push_str(&format!("leader {}\n", hx(x))); }
                out_ix = Some(t);
            }
        }
        let _ = std::fs::remove_file(&tab);
    }
    for r in &rows { eprintln!("dip71 LC live try: {r}"); }
    if let (Ok(p), Some(t)) = (std::env::var("LC_GUARD_IX_OUT"), out_ix) { std::fs::write(p, t).unwrap(); }
}

/// a tables file from the parity tapes: every wallet that buys a token on them is a precursor, the two most frequent buyers the leaders
fn golden_tables() -> String {
    let root = env!("CARGO_MANIFEST_DIR");
    let par: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{root}/testdata/presend_parity.json")).unwrap()).unwrap();
    let mut buys: std::collections::BTreeMap<String, u64> = Default::default();
    for tk in par["tokens"].as_array().unwrap() {
        let users: Vec<String> = tk["users"].as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).collect();
        for r in tk["trades"].as_array().unwrap() { if r[5].as_u64().unwrap() == 1 { *buys.entry(users[r[4].as_u64().unwrap() as usize].clone()).or_default() += 1; } }
    }
    let mut v: Vec<(u64, String)> = buys.iter().map(|(k, n)| (*n, k.clone())).collect();
    v.sort_by(|a, b| b.cmp(a));
    let leaders: Vec<Pk> = v.iter().take(2).map(|x| arbx::tx::pk(&x.1)).collect();
    let prec: Vec<Pk> = v.iter().skip(2).map(|x| arbx::tx::pk(&x.1)).collect();
    assert!(prec.len() > 50, "{} buyers", prec.len());
    tables_file("golden", &leaders, &prec)
}

/// GOLDEN: "leadcopy" off = dip70 (= dip63's digest); "leadcopy" log (a tables file of the parity tapes' buyers) with LC's records, lines
/// and parts cut out = the same digest (LC in log changes no decision)
#[test]
fn dip71_golden_lc_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = LC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""leadcopy": "off", "lc_k": 6"#)).expect("testdata/presend_parity.json");
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip71 golden, leadcopy off: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"leadcopy\": \"off\" must be dip70 byte for byte");
    let tab = golden_tables();
    let p = golden_ra_lines(&with(&format!(r#""leadcopy": "log", "lc_tables": "{tab}""#))).unwrap();
    let (mut n_lc, mut n_arm, mut n_end) = (0usize, 0usize, 0usize);
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            let ev = v["ev"].as_str().unwrap_or("");
            if ev.starts_with("presend_lc_") || ev.starts_with("lc_") || v.get("dip71").is_some() {
                n_lc += 1;
                if ev == "presend_lc_would_arm" { n_arm += 1; }
                if ev == "presend_lc_window_end" { n_end += 1; }
                return None;
            }
            Some(format!("R {}", cut_key(j, "dip71_lc").unwrap_or_else(|| j.to_string())))
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", cut_key(j, "dip71_lc").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && (l.contains("dip71") || l.contains("LC ") || l.contains("LEADCOPY")) {
            match l.find(" | LC ") { Some(i) if !l.contains("PRESEND LIVE LEDGER MODES dip71") && !l.starts_with("L   LC") && !l.starts_with("L LC") && !l.starts_with("L   LEADCOPY") => Some(l[..i].to_string()), _ => None }
        } else { Some(l.clone()) }
    }).collect())).collect();
    let (d2, n2, ..) = ra_digest(&ps);
    eprintln!("dip71 golden, leadcopy log: {n2} lines after the strip ({n_lc} LC records out: {n_arm} would-arms, {n_end} window ends), sha256 {d2}");
    assert!(n_arm > 0 && n_end > 0, "LC must have would-armed on the tapes: {n_lc} records");
    assert_eq!(d2, DIP63_GOLDEN_RA, "LC in log must not change any other record");
    let _ = std::fs::remove_file(&tab);
}

// ---------------------------------------------------------------------------------------------------------------- the tape replay
/// THE PARITY RUN (not a unit test: `LC_REPLAY_IN=... LC_REPLAY_OUT=... LC_REPLAY_TABLES=... cargo test --release --bin snipe_engine dip71_lc_replay
/// -- --ignored --nocapture`): the engine in LOG mode (no send path, no RPC: the test probe) over a recorder day (SCHR1: mk_replay_input.py,
/// every executed curve trade and every create in chain order), T2 off (whale_pct 101: no T2 window can take a token); every LC record to
/// LC_REPLAY_OUT
#[test]
#[ignore]
fn dip71_lc_replay() {
    use std::io::{Read, Write};
    let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let (inp, outp, tab) = (env("LC_REPLAY_IN"), env("LC_REPLAY_OUT"), env("LC_REPLAY_TABLES"));
    let extra = std::env::var("LC_REPLAY_CTL").unwrap_or_default();
    let ctl = tmp("replay_ctl.json", &format!(r#"{{"leadcopy": "log", "lc_tables": "{tab}"{}{extra}}}"#, if extra.is_empty() { "" } else { ", " }));
    let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.85",
        "--presend-live-ledger-control", &ctl, "--presend-live-wh-loss", "2:0.207", "--presend-live-ms", "50"].iter().map(|s| s.to_string()).collect();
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
    let keep = |orx: &crossbeam_channel::Receiver<Out>, out: &mut std::io::BufWriter<std::fs::File>| -> usize {
        let mut n = 0;
        for o in orx.try_iter() { if let Out::Rec(v) = o { let ev = v["ev"].as_str().unwrap_or(""); if ev.starts_with("presend_lc_") || ev.starts_with("lc_") { writeln!(out, "{v}").unwrap(); n += 1; } } }
        n
    };
    let launch = |m: &Pk| -> Option<Launch> { Some(snipe_build::launch_from_target(*m, *m)) };
    let (mut cur, mut trades, mut creates, mut mayhem): ((u64, u32, u32), Vec<TradeEvent>, Vec<CreateEvent>, bool) = ((0, 0, 0), Vec::new(), Vec::new(), false);
    let (mut n_tx, mut n_out, mut last_slot) = (0u64, 0usize, 0u64);
    let t0 = Instant::now();
    let flush = |p: &mut PsLive, cur: (u64, u32, u32), trades: &mut Vec<TradeEvent>, creates: &mut Vec<CreateEvent>, mayhem: bool| {
        if trades.is_empty() && creates.is_empty() { return; }
        let (s, i, bt) = cur;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&s.to_be_bytes()); sig[8..12].copy_from_slice(&i.to_be_bytes()); sig[12] = 0x71;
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
    p.lc71_slot(last_slot + 3_000, 0);
    p.lc71.last_status = None;
    p.lc71_tick();
    n_out += keep(&orx, &mut out);
    out.flush().unwrap();
    eprintln!("dip71 LC replay: {nr} records, {n_tx} txs, {n_out} LC records -> {outp} in {:.0} s | {}", t0.elapsed().as_secs_f64(), p.lc71_status());
    let _ = std::fs::remove_file(&ctl);
}
