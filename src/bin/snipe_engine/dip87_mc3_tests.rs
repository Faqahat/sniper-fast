// =====================================================================================================================
// dip87 MC3 tests (ps87_mc3.rs = dip68_mc1_tests.rs for MC3; the pure core: src/mc1.rs, MC3's model parity: src/mc1_tests.rs)
//  * the keys, refusals (a misspelled mc3_* key too), THE HOLD, a dry run refuses live, the budgets back to log (held)
//  * no key / "off": nothing; the preload on its loader thread; LOG end to end (creates + trades -> windows, paper, status)
//  * LIVE: a new window = a live window on the PF1 machinery (its tiers by try number, the limit's price drop), the cooldown / position
//    rule, a T2 trigger takes the token over (overlap skip), the budgets
//  * the GOLDEN: "mc3" log on the dip65 parity passes, MC3's records / lines / parts taken out = dip67's digest (no decision changed)
// =====================================================================================================================
use super::*;
use super::ps87_mc3::*;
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
    let p = std::env::temp_dir().join(format!("dip87_mc3_pre_{}_{tag}.json", std::process::id()));
    std::fs::write(&p, j.to_string()).unwrap();
    p.display().to_string()
}
/// wait for the preload thread, then the tick takes it
fn loaded(p: &mut PsLive) {
    for _ in 0..200 { p.mc3_tick(); if p.mc3.core.is_some() { return; } std::thread::sleep(Duration::from_millis(10)); }
    panic!("the preload did not load");
}

#[test]
fn dip87_mc3_ctl_parse() {
    let c = parse(r#"{"toolmark": "log"}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let c = parse(r#"{"mc3": "live", "mc3_thr": 0.8, "mc3_size_base": 0.1, "mc3_tiers": [[0.045, 1], [0.08, 1.5], [0.11, 2]], "mc3_k": 8, "mc3_max_windows": 2, "mc3_exit": 1,
        "mc3_cooldown": 2, "mc3_overlap": "first", "mc3_send": "mc1cheap", "mc3_preload": "/x/p.json", "mc3_max_fills": 150, "mc3_fee_cap": 0.3, "mc3_loss_cap": 0.1}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!(c.mode, Kv::Val(M3::Live));
    for (j, k, why) in [(r#"{"mc3": "on"}"#, K_MODE, "off | log | live"), (r#"{"mc3_thr": 1.5}"#, K_THR, "0.05..0.99"), (r#"{"mc3_size_base": 3}"#, K_BASE, "0.001..2"),
        (r#"{"mc3_size_base": 1.5}"#, K_BASE, "per-buy cap"), (r#"{"mc3_tiers": [[0.08, 1], [0.045, 2]]}"#, K_TIERS, "ascending"), (r#"{"mc3_tiers": []}"#, K_TIERS, "1..3"),
        (r#"{"mc3_k": 0}"#, K_K, "1..64"), (r#"{"mc3_overlap": "share"}"#, K_OVER, "no share"), (r#"{"mc3_fee_cap": 0}"#, K_FEE, "0.001..100"), (r#"{"mc3_tresh": 0.5}"#, "mc3_?", "unknown MC3 key")] {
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
    assert_eq!(blocked_at(1, 0, 2, 100), Some("mc3_position_open"));
    assert_eq!((blocked_at(0, 100, 2, 101), blocked_at(0, 100, 2, 102), blocked_at(0, 100, 2, 103), blocked_at(0, 0, 2, 5)), (Some("mc3_cooldown"), Some("mc3_cooldown"), None, None));
    assert_eq!(blocked_at(0, 100, 0, 101), None, "cooldown 0");
}

#[test]
fn dip87_mc3_absent_off_held_dry_and_preload() {
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, orx) = ctx(&[]);
    p.mc3_apply(parse(r#"{"mc3": "off", "mc3_thr": 0.6}"#), "t");
    let (r, l) = drain(&orx);
    assert!(r.is_empty() && l.is_empty() && !p.mc3.used && p.mc3_status().is_empty() && p.mc3_finish().is_none() && p.mc3_fs().is_none());
    // the first read says live: HELD at log; the preload loads on its thread
    let (mut p, orx) = ctx(&[]);
    let pre = preload_file("a");
    p.mc3_apply(parse(&format!(r#"{{"mc3": "live", "mc3_preload": "{pre}"}}"#)), "t");
    assert!(p.mc3.held && p.mc3.mode == M3::Log);
    loaded(&mut p);
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["err"] == "held") && r.iter().any(|x| x["ev"] == "mc3_preload" && x["ok"] == true), "{r:?}");
    assert!(l.iter().any(|x| x.contains("MC3 PRELOAD loaded")));
    // log releases; live goes live
    p.mc3_apply(parse(&format!(r#"{{"mc3": "log", "mc3_preload": "{pre}"}}"#)), "t");
    p.mc3_apply(parse(&format!(r#"{{"mc3": "live", "mc3_preload": "{pre}"}}"#)), "t");
    assert!(!p.mc3.held && p.mc3.mode == M3::Live);
    // a missing preload: said, the old one stays
    p.mc3_apply(parse(r#"{"mc3": "live", "mc3_preload": "/nonexistent/mc1.json"}"#), "t");
    for _ in 0..200 { p.mc3_tick(); if !drain_has(&orx, "mc3_preload") { std::thread::sleep(Duration::from_millis(10)); } else { break; } }
    assert!(p.mc3.core.is_some(), "the old preload stays");
    // off: the core is dropped
    p.mc3_apply(parse(r#"{"mc3": "off"}"#), "t");
    assert!(p.mc3.core.is_none() && p.mc3.mode == M3::Off);
    // a dry run refuses live
    let (mut p, orx) = ctx(&["--presend-live-dry"]);
    p.mc3_apply(parse(r#"{"mc3": "log"}"#), "t");
    p.mc3_apply(parse(r#"{"mc3": "live"}"#), "t");
    let (_, l) = drain(&orx);
    if p.cfg.dry { assert!(p.mc3.mode == M3::Log && l.iter().any(|x| x.contains("a dry run")), "{l:?}"); }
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
    p.mc3_exec(&a, &x, &launch);
}

/// LOG and LIVE end to end on a scripted token (the threshold forced low so every gate row fires): windows, a dump's paper, the status;
/// live: the window on the PF1 machinery, its tiers, the cooldown, the take-over, the budget
#[test]
fn dip87_mc3_log_and_live_end_to_end() {
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, orx) = ctx(&[]);
    let pre = preload_file("b");
    p.mc3_apply(parse(&format!(r#"{{"mc3": "log", "mc3_preload": "{pre}", "mc3_size_base": 0.1}}"#)), "t");
    loaded(&mut p);
    p.mc3.k.thr = -1.0; // every gate row fires (the trees' answers are tested on the study's vectors)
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
    p.mc3.last_status = None;
    p.mc3_tick();
    let (r, l) = drain(&orx);
    let arms: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "mc3_arm").collect();
    assert!(!arms.is_empty() && arms[0]["mode"] == "log" && arms[0]["w"].is_null(), "{r:?}");
    assert_eq!(arms[0]["lo"].as_u64(), Some(b0 + 1), "fire at the create slot arms the next 6");
    let pap: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "mc3_paper").collect();
    assert_eq!(pap.len(), 1, "{r:?}");
    assert!(pap[0]["vdrop"].as_f64().unwrap() >= 0.045 && pap[0]["slot"].as_u64() == Some(b0 + 5));
    assert!(r.iter().any(|x| x["ev"] == "mc3_status") && l.iter().any(|x| x.starts_with("MC3 status: LOG")), "{l:?}");
    // LIVE: a new window opens a live window (the token is not armed by anything else)
    p.mc3_apply(parse(&format!(r#"{{"mc3": "live", "mc3_preload": "{pre}", "mc3_size_base": 0.1}}"#)), "t");
    p.mc3.k.thr = -1.0;
    let mut t2 = Tk { mint: [0x88; 32], v: 30_000_000_000, t: 1_073_000_000_000_000 };
    let b1 = 6_000u64;
    let dev = t2.buy([0xC2; 32], 1_000_000_000);
    exec(&mut p, b1, 1, vec![dev], vec![CreateEvent { mint: t2.mint, bonding_curve: [0x89; 32], user: [0xC2; 32], creator: [0xC2; 32] }]);
    let e = t2.buy([0x31; 32], 1_000_000_000);
    exec(&mut p, b1 + 1, 2, vec![e], vec![]);
    let (r, l) = drain(&orx);
    let arm = r.iter().find(|x| x["ev"] == "mc3_arm" && x["mint"] == b58(&t2.mint)).expect("an arm");
    let id = arm["w"].as_u64().expect("a live window");
    assert!(l.iter().any(|x| x.contains(&format!("MC3 ARM w{id}"))));
    assert!(p.mc3_w(id) && p.pf1_w(id) && p.armed.get(&t2.mint) == Some(&id) && p.sh.pf1.get(id).is_some());
    // the tiers by try number; the limit's price drop
    let ts: Vec<Tier> = (0..4).map(|n| tier_of(id, n).unwrap()).collect();
    assert_eq!(ts.iter().map(|t| (t.i, t.spend)).collect::<Vec<_>>(), vec![(0, 100_000_000), (1, 150_000_000), (2, 200_000_000), (0, 100_000_000)]);
    assert!((ts[1].drop - price_drop(0.08)).abs() < 1e-12);
    // the profile: base (none)
    assert_eq!(send_of(id), Some(None));
    // the cooldown after an MC3 fill: 2 slots
    assert_eq!(blocked(b1 + 2), None);
    // a T2 trigger takes the token over (overlap skip)
    p.mc3_take_over(&t2.mint);
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "mc3_live_end" && x["why"] == "superseded"), "{r:?}");
    assert!(!p.armed.contains_key(&t2.mint) && tier_of(id, 0).is_none() && p.mc3.n.superseded == 1);
    // a budget: back to LOG, held until the key is written again
    p.mc3.n.fills = 150;
    p.mc3_fill_budget();
    let (r, l) = drain(&orx);
    assert!(p.mc3.mode == M3::Log && p.mc3.budget == Some("mc3_max_fills") && r.iter().any(|x| x["ev"] == "mc3_budget") && l.iter().any(|x| x.contains("MC3 BUDGET REACHED")));
    p.mc3_apply(parse(&format!(r#"{{"mc3": "live", "mc3_preload": "{pre}"}}"#)), "t");
    assert_eq!(p.mc3.mode, M3::Log, "\"live\" alone stays held after a budget");
    p.mc3_apply(parse(&format!(r#"{{"mc3": "log", "mc3_preload": "{pre}"}}"#)), "t");
    p.mc3_apply(parse(&format!(r#"{{"mc3": "live", "mc3_preload": "{pre}"}}"#)), "t");
    assert_eq!(p.mc3.mode, M3::Live);
    let fin = p.mc3_finish().unwrap();
    assert!(fin["windows"].as_u64().unwrap() >= 2 && fin["paper"]["n"] == 1);
    p.mc3_apply(parse(r#"{"mc3": "off"}"#), "t");
    let _ = std::fs::remove_file(&pre);
}

/// every MC3 key (the golden's "off" pass names them all)
pub(super) const ALL: &str = r#""mc3_thr": 0.5, "mc3_size_base": 0.25, "mc3_tiers": [[0.0408, 1.0]], "mc3_k": 12, "mc3_max_windows": 1, "mc3_exit": 1, "mc3_cooldown": 2,
    "mc3_overlap": "skip", "mc3_send": "base", "mc3_preload": "PRE", "mc3_max_fills": 100, "mc3_fee_cap": 0.4, "mc3_loss_cap": 0.5, "mc3_sell_cu_price": 0"#;

/// the passes with one arm's own records / lines / parts cut (arm "mc3": dip87 / mc3_* / "MC3"; arm "mc1": dip68 / mc1_* / "MC1")
fn cut_arm(p: &[(u8, Vec<String>)], arms: &[(&str, &str, &str)]) -> (Vec<(u8, Vec<String>)>, usize) {
    let mut own = 0usize;
    let ps = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            for (dip, ev, _) in arms {
                if v["ev"].as_str().is_some_and(|e| e.starts_with(ev)) || v.get(*dip).is_some() { own += 1; return None; }
            }
            assert!(v["kind"] != "mc3" && v["kind"] != "mc1", "log: no MC1 / MC3 try: {j}");
            let mut j = j.to_string();
            for (dip, ev, _) in arms { j = cut_key(&j, &format!("{dip}_{}", ev.trim_end_matches('_'))).unwrap_or(j); }
            Some(format!("R {j}"))
        } else if let Some(j) = l.strip_prefix("F ") {
            let mut j = j.to_string();
            for (dip, ev, _) in arms { j = cut_key(&j, &format!("{dip}_{}", ev.trim_end_matches('_'))).unwrap_or(j); }
            Some(format!("F {j}"))
        } else if l.starts_with("L ") {
            let mut x = l.clone();
            for (dip, _, name) in arms {
                if x.contains(&format!("PRESEND LIVE LEDGER MODES {dip}")) || x.starts_with(&format!("L   {name}")) || x.starts_with(&format!("L {name} status")) { own += 1; return None; }
            }
            // the status parts: MC3's after MC1's
            for (_, _, name) in arms { if let Some(i) = x.find(&format!(" | {name} ")) { let rest = x[i + 3..].find(" | ").map(|k| x[i + 3 + k..].to_string()).unwrap_or_default(); x = format!("{}{rest}", &x[..i]); } }
            Some(x)
        } else { Some(l.clone()) }
    }).collect())).collect();
    (ps, own)
}

/// GOLDEN (the dip63 parity tapes through the probe, r124's flags):
///  * every mc3 key absent (and every rtwin key absent, dip85) = the dip63 digest (dip82b byte for byte)
///  * "mc3": "off" with every other mc3 key = the same digest (nothing written, nothing loaded)
///  * "mc3": "log" (its preload in) / "live" at the first read (HELD at log) = the same digest once MC3's own records / lines / status part /
///    run_end key are cut (MC3 in log changes no decision)
///  * MC3 log beside MC1 log (both cut) = the same digest
#[test]
fn dip87_golden_mc3_absent_off_log_held_and_beside_mc1() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let pre = preload_file("g");
    let all = ALL.replace("PRE", &pre);
    assert_eq!(all.matches("\"mc3_").count(), KEYS.len() - 1, "the golden names every MC3 key");
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every mc3 / rtwin key absent: dip82b byte for byte");
    let p = golden_ra_lines(&with(&format!(r#""mc3": "off", {all}"#))).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip87 golden, mc3 off + every key: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"mc3\": \"off\" with every other key: nothing written");
    for mode in ["log", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""mc3": "{mode}", {all}"#))).unwrap();
        let (ps, own) = cut_arm(&p, &[("dip87", "mc3_", "MC3")]);
        let (d, n, ..) = ra_digest(&ps);
        eprintln!("dip87 golden, mc3 {mode}: {n} lines after the cut ({own} MC3 records / lines out), sha256 {d}");
        assert!(own >= 2, "{mode}: its change record and line at least");
        assert_eq!(d, DIP63_GOLDEN_RA, "\"mc3\": \"{mode}\" must not change any other record");
    }
    let p = golden_ra_lines(&with(&format!(r#""mc3": "log", {all}, "mc1": "log", "mc1_preload": "{pre}""#))).unwrap();
    let (ps, own) = cut_arm(&p, &[("dip87", "mc3_", "MC3"), ("dip68", "mc1_", "MC1")]);
    let (d, ..) = ra_digest(&ps);
    eprintln!("dip87 golden, mc3 log + mc1 log: {own} records / lines out, sha256 {d}");
    assert!(own >= 4);
    assert_eq!(d, DIP63_GOLDEN_RA, "MC3 log + MC1 log: no other record moved");
    let _ = std::fs::remove_file(&pre);
}

/// the next run's keys are accepted (START: thr 0.50, 0.25 flat, the single tier; recommended: 0.45, 0.50) at --max-sol 0.5 and above;
/// 0.50 is refused under a 0.4 cap
#[test]
fn dip87_mc3_next_run_keys_accepted() {
    let start = r#"{"mc3": "live", "mc3_thr": 0.50, "mc3_size_base": 0.25, "mc3_tiers": [[0.0408, 1.0]], "mc3_exit": 1, "mc3_max_windows": 1, "mc3_cooldown": 2, "mc3_k": 12,
        "mc3_overlap": "skip", "mc3_send": "base", "mc3_preload": "/root/dip/mc1_preload_r138.json", "mc3_max_fills": 100, "mc3_fee_cap": 0.40, "mc3_loss_cap": 0.50}"#;
    let c = ctl_parse(start.as_bytes(), 500_000_000).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    let rec = start.replace("\"mc3_thr\": 0.50", "\"mc3_thr\": 0.45").replace("\"mc3_size_base\": 0.25", "\"mc3_size_base\": 0.50");
    assert!(ctl_parse(rec.as_bytes(), 500_000_000).unwrap().errs.is_empty(), "0.50 at --max-sol 0.5");
    let c = ctl_parse(rec.as_bytes(), 400_000_000).unwrap();
    assert!(c.errs.len() == 1 && c.errs[0].0 == K_BASE, "{:?}", c.errs);
    // the single tier: every try is the base at a 4.08% vSOL drop (price drop 1 - 0.9592^2)
    let mut k = Keys::defaults();
    k.tiers = vec![(0.0408, 1.0)]; k.base = 250_000_000;
    let t = k.live_tiers(500_000_000);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].0, 250_000_000);
    assert!((t[0].1 - (1.0 - 0.9592f64 * 0.9592)).abs() < 1e-12);
    assert_eq!(k.paper_tiers(), vec![(0.0408, 0.25)]);
    // a drop below 0.01 is refused; the MC1 keys are not MC3's (and vice versa)
    assert!(ctl_parse(br#"{"mc3_tiers": [[0.005, 1.0]]}"#, 500_000_000).unwrap().errs.len() == 1);
    let c = ctl_parse(br#"{"mc1": "live", "mc1_thr": 0.3}"#, 500_000_000).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let c = super::ps68_mc1::ctl_parse(br#"{"mc3": "live", "mc3_thr": 0.3}"#, 500_000_000).unwrap();
    assert!(!c.any && c.errs.is_empty(), "MC1's reader ignores mc3 keys");
}

/// MC1 and MC3 side by side: separate modes, cores, models, budgets, counters, registries; one window per token (neither arms a token the
/// other holds); the sender's view (tier / profile / block rule) per arm; MC3's own budgets (fees, loss) back to log
#[test]
fn dip87_mc3_beside_mc1_one_window_per_token_and_budgets() {
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, orx) = ctx(&[]);
    let pre = preload_file("c");
    let j = |m1: &str, m3: &str| format!(r#"{{"mc1": "{m1}", "mc1_preload": "{pre}", "mc1_size_base": 0.1, "mc3": "{m3}", "mc3_preload": "{pre}", "mc3_size_base": 0.2, "mc3_tiers": [[0.0408, 1.0]], "mc3_cooldown": 3}}"#);
    for (a, b) in [("log", "log"), ("live", "live")] {
        let c = j(a, b);
        p.mc68_apply(super::ps68_mc1::ctl_parse(c.as_bytes(), 1_000_000_000), "t");
        p.mc3_apply(parse(&c), "t");
    }
    for _ in 0..200 { p.mc68_tick(); p.mc3_tick(); if p.mc68.core.is_some() && p.mc3.core.is_some() { break; } std::thread::sleep(Duration::from_millis(10)); }
    assert!(p.mc68.core.is_some() && p.mc3.core.is_some());
    assert_eq!((p.mc68.mode, p.mc3.mode), (M3::Live, M3::Live));
    assert_eq!((p.mc68.core.as_ref().unwrap().model.n_trees(), p.mc3.core.as_ref().unwrap().model.n_trees()), (80, 81), "each arm its own model");
    p.mc68.k.thr = -1.0; p.mc3.k.thr = -1.0;
    let _ = drain(&orx);
    // a token both score: MC1 runs first in on_exec -> MC1 arms it; MC3 is "overlap_armed"
    let mut tk = Tk { mint: [0x91; 32], v: 30_000_000_000, t: 1_073_000_000_000_000 };
    let b = 7_000u64;
    let dev = tk.buy([0xC3; 32], 1_000_000_000);
    let cr = CreateEvent { mint: tk.mint, bonding_curve: [0x92; 32], user: [0xC3; 32], creator: [0xC3; 32] };
    let e1 = tk.buy([0x33; 32], 1_000_000_000);
    exec2(&mut p, b, 1, vec![dev], vec![cr]);
    exec2(&mut p, b + 1, 2, vec![e1], vec![]);
    let (r, _) = drain(&orx);
    let a1 = r.iter().find(|x| x["ev"] == "mc1_arm" && x["mint"] == b58(&tk.mint)).expect("MC1 arm");
    let a3 = r.iter().find(|x| x["ev"] == "mc3_arm" && x["mint"] == b58(&tk.mint)).expect("MC3 arm record");
    let id1 = a1["w"].as_u64().expect("MC1 live window");
    assert!(a3["w"].is_null() && a3["not_armed"] == "overlap_armed" && a3["overlap"] == "mc1", "{a3}");
    assert!(p.mc68_w(id1) && !p.mc3_w(id1) && !p.pf1_m3(id1) && p.pf1_kname(id1) == "mc1");
    assert!(super::ps68_mc1::tier_of(id1, 0).is_some() && tier_of(id1, 0).is_none() && !is_win(id1));
    // MC1 lets go (a take-over): the next MC3 fire on a fresh token arms MC3's window
    p.mc68_take_over(&tk.mint);
    let mut t2 = Tk { mint: [0x93; 32], v: 30_000_000_000, t: 1_073_000_000_000_000 };
    p.mc68_apply(super::ps68_mc1::ctl_parse(j("log", "live").as_bytes(), 1_000_000_000), "t");
    p.mc68.k.thr = -1.0;
    let dev = t2.buy([0xC4; 32], 1_000_000_000);
    let cr = CreateEvent { mint: t2.mint, bonding_curve: [0x94; 32], user: [0xC4; 32], creator: [0xC4; 32] };
    exec2(&mut p, b + 10, 1, vec![dev], vec![cr]);
    let e = t2.buy([0x34; 32], 1_000_000_000);
    exec2(&mut p, b + 11, 2, vec![e], vec![]);
    let (r, l) = drain(&orx);
    let a3 = r.iter().find(|x| x["ev"] == "mc3_arm" && x["mint"] == b58(&t2.mint)).expect("MC3 arm");
    let id3 = a3["w"].as_u64().expect("MC3 live window");
    assert!(r.iter().any(|x| x["ev"] == "mc1_arm" && x["mint"] == b58(&t2.mint) && x["mode"] == "log"), "MC1 in log papers it too");
    assert!(l.iter().any(|x| x.contains(&format!("MC3 ARM w{id3}"))));
    assert!(p.mc3_w(id3) && !p.mc68_w(id3) && p.pf1_m3(id3) && p.pf1_kname(id3) == "mc3" && p.armed.get(&t2.mint) == Some(&id3));
    assert!(is_win(id3) && super::ps68_mc1::tier_of(id3, 0).is_none());
    let t = tier_of(id3, 5).unwrap();
    assert_eq!((t.i, t.spend), (0, 200_000_000), "the single tier on every try");
    assert_eq!(send_of(id3), Some(None));
    assert_eq!(super::ps68_mc1::send_of(id3), None);
    // the realized tag
    assert_eq!(p.pf1_tag(id3).map(|x| x.0), Some("mc3"));
    // MC3's own cooldown / position rule (MC1's untouched)
    assert_eq!(blocked_at(0, 100, 3, 103), Some("mc3_cooldown"));
    assert_eq!(blocked_at(1, 0, 3, 5), Some("mc3_position_open"));
    // MC3's fee budget: back to log, held; MC1's counters untouched
    p.mc3.k.fee_cap = 1_000;
    p.mc3_fee(5_000);
    let (r, l) = drain(&orx);
    assert!(p.mc3.mode == M3::Log && p.mc3.budget == Some("mc3_fee_cap") && r.iter().any(|x| x["ev"] == "mc3_budget") && l.iter().any(|x| x.contains("MC3 BUDGET REACHED")));
    assert!(r.iter().any(|x| x["ev"] == "mc3_live_end" && x["why"] == "mc3_budget"), "its live window ended");
    assert_eq!((p.mc68.n.fee_failed, p.mc68.budget), (0, None));
    assert!(!r.iter().any(|x| x["ev"] == "mc1_budget"));
    // the loss budget
    let c = j("log", "log"); p.mc3_apply(parse(&c), "t");
    let c = j("log", "live"); p.mc3_apply(parse(&c), "t");
    assert_eq!(p.mc3.mode, M3::Live);
    p.mc3.k.loss_cap = 1_000_000;
    let tx = p.mc3_rz();
    tx.send((1, -2_000_000)).unwrap();
    p.mc3_tick();
    assert!(p.mc3.mode == M3::Log && p.mc3.budget == Some("mc3_loss_cap"));
    assert_eq!(p.mc68.n.realized, 0);
    // status + run_end + control state
    p.mc3.last_status = None; p.mc3_tick();
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "mc3_status" && x["model"] == MODEL_TAG) && l.iter().any(|x| x.starts_with("MC3 status: LOG (budget mc3_loss_cap)")), "{l:?}");
    assert!(p.mc3_status().starts_with(" | MC3 LOG") && p.mc3_finish().unwrap()["model"] == MODEL_TAG && p.mc3_fs().is_some());
    p.mc3_apply(parse(r#"{"mc3": "off"}"#), "t");
    p.mc68_apply(super::ps68_mc1::ctl_parse(br#"{"mc1": "off"}"#, 1_000_000_000), "t");
    let _ = std::fs::remove_file(&pre);
}

/// both cores on: the creates' metas reach both (the feed's map hands each out once); MC3 alone: exactly cmeta_take
#[test]
fn dip87_cmeta_shared_by_mc1_and_mc3() {
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _orx) = ctx(&[]);
    let pre = preload_file("m");
    p.mc68_apply(super::ps68_mc1::ctl_parse(format!(r#"{{"mc1": "log", "mc1_preload": "{pre}"}}"#).as_bytes(), 1_000_000_000), "t");
    p.mc3_apply(parse(&format!(r#"{{"mc3": "log", "mc3_preload": "{pre}"}}"#)), "t");
    for _ in 0..200 { p.mc68_tick(); p.mc3_tick(); if p.mc68.core.is_some() && p.mc3.core.is_some() { break; } std::thread::sleep(Duration::from_millis(10)); }
    let m = [0xA7u8; 32];
    // nothing noted: both get the default; no copy kept
    assert_eq!(p.cmeta87(&m), Default::default());
    assert_eq!(p.cmeta87(&m), Default::default());
    // a stashed copy is handed out once
    p.mc3_meta_put(m, ("n".into(), "u".into(), "CreateV2".into()));
    assert_eq!(p.cmeta87(&m).2, "CreateV2");
    assert_eq!(p.cmeta87(&m), Default::default());
    let _ = std::fs::remove_file(&pre);
}

/// exec for both arms, as on_exec (MC1 first, then MC3)
fn exec2(p: &mut PsLive, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x87;
    let t = arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], num_signers: 1, ..Default::default() };
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    let launch = move |m: &Pk| -> Option<Launch> { Some(snipe_build::launch_from_target(*m, [0xC1; 32])) };
    if p.mc68.core.is_some() { p.mc68_exec(&a, &x, &launch); }
    if p.mc3.core.is_some() { p.mc3_exec(&a, &x, &launch); }
}

/// dip85 (cherry-picked): the twin test's control keys of the next run are ACCEPTED (none refused) at --max-sol 0.5, with the tip floor at
/// its largest possible value (1,000,000 lamports: Bolt / Lunar / Nozomi / .. kinds); then "live" (held at the first read, as always), and
/// rtwin_stop_pairs raised to 30 later
#[test]
fn dip87_rtwin_tip_cell_keys_of_the_next_run_accepted() {
    use crate::dipmode::rtwinctl::ctl_parse as rt_parse;
    let keys = r#"{"rtwin":"log","rtwin_cells":{"L":0,"F":0,"P":0,"T":100},"rtwin_tip_a":1000000,"rtwin_tip_b":5000000,
       "rtwin_size":0.01,"rtwin_slippage":0.4,"rtwin_cu_price":5000000,"rtwin_cu_limit":100000,
       "rtwin_max_per_hour":15,"rtwin_max_open":1,"rtwin_stop_pairs":14,"rtwin_loss_cap":0.30,"rtwin_exit":1,
       "rtwin_budget":"/root/dip/rtwin_budget_t1.json"}"#;
    let c = rt_parse(keys.as_bytes(), 500_000_000).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    let mut r = crate::dipmode::rtwin::Rtwin::new(true, 500_000_000, [9u8; 32], None);
    assert_eq!(r.c.tip_floor, crate::dipmode::rtwinctl::TIP_FLOOR_DEF);
    r.c.tip_floor = 1_000_000;
    let o = r.c.apply(rt_parse(keys.as_bytes(), 500_000_000), "ctl");
    assert!(o.iter().all(|x| x.rec["ok"] != false), "{:?}", o.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
    assert_eq!((r.c.k.cell_t, r.c.k.tip_a, r.c.k.tip_b, r.c.k.stop_pairs, r.c.k.budget.as_str()), (100, Some(1_000_000), Some(5_000_000), 14, "/root/dip/rtwin_budget_t1.json"));
    let live = keys.replace(r#""rtwin":"log""#, r#""rtwin":"live""#);
    let o = r.c.apply(rt_parse(live.as_bytes(), 500_000_000), "ctl");
    assert!(o.iter().all(|x| x.rec["ok"] != false || x.rec["err"] == "held"), "{:?}", o.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
    let l30 = live.replace(r#""rtwin_stop_pairs":14"#, r#""rtwin_stop_pairs":30"#);
    let o = r.c.apply(rt_parse(l30.as_bytes(), 500_000_000), "ctl");
    assert!(o.iter().all(|x| x.rec["ok"] != false), "{:?}", o.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
    assert_eq!(r.c.k.stop_pairs, 30);
}

/// GOLDEN (dip87 LC1 keys): "lc1": "off" with both new keys true = the dip63 digest (nothing written); "lc1": "log" with both = the dip81
/// golden's cut (LC1's own records / lines / parts out) = the same digest
#[test]
fn dip87_golden_lc1_new_keys() {
    let _t = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = MC_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""lc1": "off", "lc1_catch_keep": true, "lc1_last_valid_next": true"#)).unwrap();
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "lc1 off + the new keys: nothing written");
    let p = golden_ra_lines(&with(r#""lc1": "log", "lc1_hosts": "/nonexistent/h.json", "lc1_leaders": "/nonexistent/l.json", "lc1_catch_keep": true, "lc1_last_valid_next": true"#)).unwrap();
    let (ps, own) = super::super::dip82_golden_tests::cut(&p, true);
    let (d, ..) = ra_digest(&ps);
    eprintln!("dip87 golden, lc1 log + the new keys: {own} LC1 records / lines out, sha256 {d}");
    assert!(own >= 2);
    assert_eq!(d, DIP63_GOLDEN_RA, "LC1 log with the new keys: no other record moved");
    arbx::dip::uri_tap(false);
}
