// =====================================================================================================================
// dip68 MC1 tests (ps68_mc1.rs; the pure core and its parity: src/mc1_tests.rs, src/bin/mc1_replay.rs)
//  * the keys, refusals (a misspelled mc1_* key too), THE HOLD, a dry run refuses live, the budgets back to log (held)
//  * no key / "off": nothing; the preload on its loader thread; LOG end to end (creates + trades -> windows, paper, status)
//  * LIVE: a new window = a live window on the PF1 machinery (its tiers by try number, the limit's price drop), the cooldown / position
//    rule, a T2 trigger takes the token over (overlap skip), the budgets
//  * the GOLDEN: "mc1" log on the dip65 parity passes, MC1's records / lines / parts taken out = dip67's digest (no decision changed)
// =====================================================================================================================
use super::*;
use super::ps68_mc1::*;
use super::ps55_mh1::{Kv, M3};
use super::super::dip65_tests::{golden_ra_lines, ra_digest, cut_key, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
static MC_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn ctx(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<Out>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    let (p, _atx, orx) = PsLive::for_test(cfg, USER);
    let _ = drain(&orx);
    (p, orx)
}
fn drain(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), 1_000_000_000) }
/// a small preload file (the frozen hosts, a few counts)
fn preload_file(tag: &str) -> String {
    let hosts: Vec<String> = arbx::mc1::Hist::frozen_hosts();
    let j = serde_json::json!({"v": 1, "built_unix": 1, "cutoff_slot": 999, "hosts": hosts, "creator_counts": {bs58::encode([0xC1u8; 32]).into_string(): 3}, "payer_counts": {}, "ledger": {}});
    let p = std::env::temp_dir().join(format!("dip68_mc1_pre_{}_{tag}.json", std::process::id()));
    std::fs::write(&p, j.to_string()).unwrap();
    p.display().to_string()
}
/// wait for the preload thread, then the tick takes it
fn loaded(p: &mut PsLive) {
    for _ in 0..200 { p.mc68_tick(); if p.mc68.core.is_some() { return; } std::thread::sleep(Duration::from_millis(10)); }
    panic!("the preload did not load");
}

#[test]
fn dip68_mc1_ctl_parse() {
    let c = parse(r#"{"toolmark": "log"}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let c = parse(r#"{"mc1": "live", "mc1_thr": 0.8, "mc1_size_base": 0.1, "mc1_tiers": [[0.045, 1], [0.08, 1.5], [0.11, 2]], "mc1_k": 8, "mc1_max_windows": 2, "mc1_exit": 1,
        "mc1_cooldown": 2, "mc1_overlap": "first", "mc1_send": "mc1cheap", "mc1_preload": "/x/p.json", "mc1_max_fills": 150, "mc1_fee_cap": 0.3, "mc1_loss_cap": 0.1}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!(c.mode, Kv::Val(M3::Live));
    for (j, k, why) in [(r#"{"mc1": "on"}"#, K_MODE, "off | log | live"), (r#"{"mc1_thr": 1.5}"#, K_THR, "0.05..0.99"), (r#"{"mc1_size_base": 3}"#, K_BASE, "0.001..2"),
        (r#"{"mc1_size_base": 1.5}"#, K_BASE, "per-buy cap"), (r#"{"mc1_tiers": [[0.08, 1], [0.045, 2]]}"#, K_TIERS, "ascending"), (r#"{"mc1_tiers": []}"#, K_TIERS, "1..3"),
        (r#"{"mc1_k": 0}"#, K_K, "1..64"), (r#"{"mc1_overlap": "share"}"#, K_OVER, "no share"), (r#"{"mc1_fee_cap": 0}"#, K_FEE, "0.001..100"), (r#"{"mc1_tresh": 0.5}"#, "mc1_?", "unknown MC1 key")] {
        let c = parse(j).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    // the tiers: base x multiplier, the limit's price drop = 1 - (1 - vSOL drop)^2
    let k = Keys::defaults();
    let t = k.live_tiers(u64::MAX);
    assert_eq!(t.iter().map(|x| x.0).collect::<Vec<_>>(), vec![500_000_000, 750_000_000, 1_000_000_000]);
    assert!((t[0].1 - 0.087975).abs() < 1e-12 && (price_drop(0.11) - 0.2079).abs() < 1e-12);
    assert_eq!(k.live_tiers(600_000_000)[2].0, 600_000_000, "capped at the per-buy cap");
    // no buy while holding; 2-slot cooldown after a buy (the fill's slot + 1, + 2 blocked; + 3 free)
    assert_eq!(blocked_at(1, 0, 2, 100), Some("mc1_position_open"));
    assert_eq!((blocked_at(0, 100, 2, 101), blocked_at(0, 100, 2, 102), blocked_at(0, 100, 2, 103), blocked_at(0, 0, 2, 5)), (Some("mc1_cooldown"), Some("mc1_cooldown"), None, None));
    assert_eq!(blocked_at(0, 100, 0, 101), None, "cooldown 0");
}

#[test]
fn dip68_mc1_absent_off_held_dry_and_preload() {
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, orx) = ctx(&[]);
    p.mc68_apply(parse(r#"{"mc1": "off", "mc1_thr": 0.6}"#), "t");
    let (r, l) = drain(&orx);
    assert!(r.is_empty() && l.is_empty() && !p.mc68.used && p.mc68_status().is_empty() && p.mc68_finish().is_none() && p.mc68_fs().is_none());
    // the first read says live: HELD at log; the preload loads on its thread
    let (mut p, orx) = ctx(&[]);
    let pre = preload_file("a");
    p.mc68_apply(parse(&format!(r#"{{"mc1": "live", "mc1_preload": "{pre}"}}"#)), "t");
    assert!(p.mc68.held && p.mc68.mode == M3::Log);
    loaded(&mut p);
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["err"] == "held") && r.iter().any(|x| x["ev"] == "mc1_preload" && x["ok"] == true), "{r:?}");
    assert!(l.iter().any(|x| x.contains("MC1 PRELOAD loaded")));
    // log releases; live goes live
    p.mc68_apply(parse(&format!(r#"{{"mc1": "log", "mc1_preload": "{pre}"}}"#)), "t");
    p.mc68_apply(parse(&format!(r#"{{"mc1": "live", "mc1_preload": "{pre}"}}"#)), "t");
    assert!(!p.mc68.held && p.mc68.mode == M3::Live);
    // a missing preload: said, the old one stays
    p.mc68_apply(parse(r#"{"mc1": "live", "mc1_preload": "/nonexistent/mc1.json"}"#), "t");
    for _ in 0..200 { p.mc68_tick(); if !drain_has(&orx, "mc1_preload") { std::thread::sleep(Duration::from_millis(10)); } else { break; } }
    assert!(p.mc68.core.is_some(), "the old preload stays");
    // off: the core is dropped
    p.mc68_apply(parse(r#"{"mc1": "off"}"#), "t");
    assert!(p.mc68.core.is_none() && p.mc68.mode == M3::Off);
    // a dry run refuses live
    let (mut p, orx) = ctx(&["--presend-live-dry"]);
    p.mc68_apply(parse(r#"{"mc1": "log"}"#), "t");
    p.mc68_apply(parse(r#"{"mc1": "live"}"#), "t");
    let (_, l) = drain(&orx);
    if p.cfg.dry { assert!(p.mc68.mode == M3::Log && l.iter().any(|x| x.contains("a dry run")), "{l:?}"); }
    let _ = std::fs::remove_file(&pre);
}
fn drain_has(orx: &crossbeam_channel::Receiver<Out>, ev: &str) -> bool { orx.try_iter().any(|o| matches!(o, Out::Rec(v) if v["ev"] == ev)) }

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
fn exec(p: &mut PsLive, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x68;
    let t = arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], num_signers: 1, ..Default::default() };
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    let mint = x.creates.first().map(|c| c.mint);
    let launch = move |m: &Pk| -> Option<Launch> { (Some(*m) == mint || true).then(|| snipe_build::launch_from_target(*m, [0xC1; 32])) };
    p.mc68_exec(&a, &x, &launch);
}

/// LOG and LIVE end to end on a scripted token (the threshold forced low so every gate row fires): windows, a dump's paper, the status;
/// live: the window on the PF1 machinery, its tiers, the cooldown, the take-over, the budget
#[test]
fn dip68_mc1_log_and_live_end_to_end() {
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, orx) = ctx(&[]);
    let pre = preload_file("b");
    p.mc68_apply(parse(&format!(r#"{{"mc1": "log", "mc1_preload": "{pre}", "mc1_size_base": 0.1}}"#)), "t");
    loaded(&mut p);
    p.mc68.k.thr = -1.0; // every gate row fires (the trees' answers are tested on the study's vectors)
    let _ = drain(&orx);
    let mut tk = Tk { mint: [0x77; 32], v: 30_000_000_000, t: 1_073_000_000_000_000 };
    let b0 = 5_000u64;
    let dev = tk.buy([0xC1; 32], 2_000_000_000);
    exec(&mut p, b0, 1, vec![dev], vec![CreateEvent { mint: tk.mint, bonding_curve: [0x78; 32], user: [0xC1; 32], creator: [0xC1; 32] }]);
    for s in 1..4u64 { let e = tk.buy([0x20 + s as u8; 32], 1_000_000_000); exec(&mut p, b0 + s, 10, vec![e], vec![]); }
    // a holder dumps 30M tokens in slot b0 + 4 (a > 4.5% vSOL drop), followers after it; the next slot complete -> the paper
    let big = tk.buy([0x40; 32], 3_000_000_000);
    exec(&mut p, b0 + 4, 5, vec![big.clone()], vec![]);
    let d = tk.sell([0x40; 32], big.tok);
    exec(&mut p, b0 + 5, 20, vec![d], vec![]);
    for (s, i) in [(b0 + 5, 60u64), (b0 + 6, 3), (b0 + 7, 1), (b0 + 8, 1), (b0 + 9, 1)] { let e = tk.buy([0x50 + i as u8; 32], 300_000_000); exec(&mut p, s, i, vec![e], vec![]); }
    p.mc68.last_status = None;
    p.mc68_tick();
    let (r, l) = drain(&orx);
    let arms: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "mc1_arm").collect();
    assert!(!arms.is_empty() && arms[0]["mode"] == "log" && arms[0]["w"].is_null(), "{r:?}");
    assert_eq!(arms[0]["lo"].as_u64(), Some(b0 + 1), "fire at the create slot arms the next 6");
    let pap: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "mc1_paper").collect();
    assert_eq!(pap.len(), 1, "{r:?}");
    assert!(pap[0]["vdrop"].as_f64().unwrap() >= 0.045 && pap[0]["slot"].as_u64() == Some(b0 + 5));
    assert!(r.iter().any(|x| x["ev"] == "mc1_status") && l.iter().any(|x| x.starts_with("MC1 status: LOG")), "{l:?}");
    // LIVE: a new window opens a live window (the token is not armed by anything else)
    p.mc68_apply(parse(&format!(r#"{{"mc1": "live", "mc1_preload": "{pre}", "mc1_size_base": 0.1}}"#)), "t");
    p.mc68.k.thr = -1.0;
    let mut t2 = Tk { mint: [0x88; 32], v: 30_000_000_000, t: 1_073_000_000_000_000 };
    let b1 = 6_000u64;
    let dev = t2.buy([0xC2; 32], 1_000_000_000);
    exec(&mut p, b1, 1, vec![dev], vec![CreateEvent { mint: t2.mint, bonding_curve: [0x89; 32], user: [0xC2; 32], creator: [0xC2; 32] }]);
    let e = t2.buy([0x31; 32], 1_000_000_000);
    exec(&mut p, b1 + 1, 2, vec![e], vec![]);
    let (r, l) = drain(&orx);
    let arm = r.iter().find(|x| x["ev"] == "mc1_arm" && x["mint"] == b58(&t2.mint)).expect("an arm");
    let id = arm["w"].as_u64().expect("a live window");
    assert!(l.iter().any(|x| x.contains(&format!("MC1 ARM w{id}"))));
    assert!(p.mc68_w(id) && p.pf1_w(id) && p.armed.get(&t2.mint) == Some(&id) && p.sh.pf1.get(id).is_some());
    // the tiers by try number; the limit's price drop
    let ts: Vec<Tier> = (0..4).map(|n| tier_of(id, n).unwrap()).collect();
    assert_eq!(ts.iter().map(|t| (t.i, t.spend)).collect::<Vec<_>>(), vec![(0, 100_000_000), (1, 150_000_000), (2, 200_000_000), (0, 100_000_000)]);
    assert!((ts[1].drop - price_drop(0.08)).abs() < 1e-12);
    // the profile: base (none)
    assert_eq!(send_of(id), Some(None));
    // the cooldown after an MC1 fill: 2 slots
    assert_eq!(blocked(b1 + 2), None);
    // a T2 trigger takes the token over (overlap skip)
    p.mc68_take_over(&t2.mint);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "mc1_live_end" && x["why"] == "superseded"), "{r:?}");
    assert!(!p.armed.contains_key(&t2.mint) && tier_of(id, 0).is_none() && p.mc68.n.superseded == 1);
    // a budget: back to LOG, held until the key is written again
    p.mc68.n.fills = 150;
    p.mc68_fill_budget();
    let (r, l) = drain(&orx);
    assert!(p.mc68.mode == M3::Log && p.mc68.budget == Some("mc1_max_fills") && r.iter().any(|x| x["ev"] == "mc1_budget") && l.iter().any(|x| x.contains("MC1 BUDGET REACHED")));
    p.mc68_apply(parse(&format!(r#"{{"mc1": "live", "mc1_preload": "{pre}"}}"#)), "t");
    assert_eq!(p.mc68.mode, M3::Log, "\"live\" alone stays held after a budget");
    p.mc68_apply(parse(&format!(r#"{{"mc1": "log", "mc1_preload": "{pre}"}}"#)), "t");
    p.mc68_apply(parse(&format!(r#"{{"mc1": "live", "mc1_preload": "{pre}"}}"#)), "t");
    assert_eq!(p.mc68.mode, M3::Live);
    let fin = p.mc68_finish().unwrap();
    assert!(fin["windows"].as_u64().unwrap() >= 2 && fin["paper"]["n"] == 1);
    p.mc68_apply(parse(r#"{"mc1": "off"}"#), "t");
    let _ = std::fs::remove_file(&pre);
}

/// GOLDEN: "mc1" log (its preload in) on the dip65 parity passes: with MC1's records, lines and parts taken out, the passes are dip67's byte for
/// byte (MC1 in log changes no decision)
#[test]
fn dip68_golden_mc1_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let pre = preload_file("g");
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(&format!(r#""mc1": "log", "mc1_preload": "{pre}""#))).unwrap();
    let mut n_mc = 0usize;
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            if v["ev"].as_str().is_some_and(|e| e.starts_with("mc1_")) || v.get("dip68").is_some() { n_mc += 1; return None; }
            Some(format!("R {}", cut_key(j, "dip68_mc1").unwrap_or_else(|| j.to_string())))
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", cut_key(j, "dip68_mc1").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && (l.contains("dip68") || l.contains("MC1 ")) {
            match l.find(" | MC1 ") { Some(i) if !l.contains("PRESEND LIVE LEDGER MODES dip68") && !l.starts_with("L   MC1") => Some(l[..i].to_string()), _ => None }
        } else { Some(l.clone()) }
    }).collect())).collect();
    let (d2, n2, ..) = ra_digest(&ps);
    eprintln!("dip68 golden, mc1 log: {n2} lines after the strip ({n_mc} MC1 records out), sha256 {d2}");
    assert!(n_mc > 0);
    assert_eq!(d2, DIP63_GOLDEN_RA, "MC1 in log must not change any other record");
    let _ = std::fs::remove_file(&pre);
}
