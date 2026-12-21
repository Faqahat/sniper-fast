// =====================================================================================================================
// dip88 MC3 PAPER: mc3_paper counts the dumps of MC3's OWN gate (the lowest "mc3_tiers" drop), not MC1's fixed 4.5%. A 4.2% dump in an
// MC3 window: papered with "mc3_tiers" [[0.0408, 1.0]] (at the core's start and after a hot change), not with the default tiers (0.045
// = dip87); MC1 with the same low "mc1_tiers" keeps its 4.5% definition (unchanged).
// =====================================================================================================================
use super::*;
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];

fn ctx() -> (PsLive, crossbeam_channel::Receiver<Out>) {
    let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    let (p, _atx, orx) = PsLive::for_test(cfg, USER);
    let _ = orx.try_iter().count();
    (p, orx)
}
fn recs(orx: &crossbeam_channel::Receiver<Out>) -> Vec<serde_json::Value> { orx.try_iter().filter_map(|o| match o { Out::Rec(v) => Some(v), _ => None }).collect() }
fn preload_file(tag: &str) -> String {
    let hosts: Vec<String> = arbx::mc1::Hist::frozen_hosts();
    let j = serde_json::json!({"v": 1, "built_unix": 1, "cutoff_slot": 999, "hosts": hosts, "creator_counts": {}, "payer_counts": {}, "ledger": {}});
    let p = std::env::temp_dir().join(format!("dip88_mc3p_pre_{}_{tag}.json", std::process::id()));
    std::fs::write(&p, j.to_string()).unwrap();
    p.display().to_string()
}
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
fn arrival(slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) -> (arbx::feeds::Arrival, arbx::feeds::ExecInfo) {
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x88;
    let t = arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], num_signers: 1, ..Default::default() };
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
    (arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None,
        exec: Some(Arc::new(x.clone())) }, x)
}
/// the scripted token: create + buys (every gate row fires: thr forced low), then ONE sell cutting vSOL by `cut` in slot b0 + 5, the
/// next slot complete. `ex` feeds an arrival to the arm under test
fn script(ex: &mut dyn FnMut(&arbx::feeds::Arrival, &arbx::feeds::ExecInfo), seed: u8, cut: f64) -> f64 {
    let mut tk = Tk { mint: [seed; 32], v: 30_000_000_000, t: 1_073_000_000_000_000 };
    let b0 = 5_000u64 + seed as u64 * 100;
    let mut go = |s: u64, i: u64, tr: Vec<TradeEvent>, cr: Vec<CreateEvent>| { let (a, x) = arrival(s, i, tr, cr); ex(&a, &x); };
    let dev = tk.buy([0xC1; 32], 2_000_000_000);
    go(b0, 1, vec![dev], vec![CreateEvent { mint: tk.mint, bonding_curve: [seed ^ 0xFF; 32], user: [0xC1; 32], creator: [0xC1; 32] }]);
    for s in 1..4u64 { let e = tk.buy([0x20 + s as u8; 32], 1_000_000_000); go(b0 + s, 10, vec![e], vec![]); }
    let big = tk.buy([0x40; 32], 4_000_000_000);
    go(b0 + 4, 5, vec![big.clone()], vec![]);
    // q / (t + q) = cut
    let q = ((tk.t as f64) * cut / (1.0 - cut)) as u64;
    assert!(q <= big.tok, "the holder has the tokens");
    let d = tk.sell([0x40; 32], q);
    let vdrop = q as f64 / tk.t as f64;
    go(b0 + 5, 20, vec![d], vec![]);
    for (s, i) in [(b0 + 5, 60u64), (b0 + 6, 3), (b0 + 7, 1), (b0 + 8, 1), (b0 + 9, 1)] { let e = tk.buy([0x50 + i as u8; 32], 300_000_000); go(s, i, vec![e], vec![]); }
    vdrop
}
fn launch_any(m: &Pk) -> Option<Launch> { Some(snipe_build::launch_from_target(*m, [0xC1; 32])) }

/// MC3 with `ctl` (the core started on it), optionally a hot `hot` after the load; the 4.2% dump's papers
fn mc3_papers(ctl: &str, hot: Option<&str>, tag: &str) -> (usize, Option<f64>) {
    let (mut p, orx) = ctx();
    let pre = preload_file(tag);
    p.mc3_apply(ps87_mc3::ctl_parse(ctl.replace("PRE", &pre).as_bytes(), 1_000_000_000), "t");
    for _ in 0..200 { p.mc3_tick(); if p.mc3.core.is_some() { break; } std::thread::sleep(Duration::from_millis(10)); }
    assert!(p.mc3.core.is_some(), "the preload loaded");
    if let Some(h) = hot { p.mc3_apply(ps87_mc3::ctl_parse(h.replace("PRE", &pre).as_bytes(), 1_000_000_000), "t"); }
    p.mc3.k.thr = -1.0;
    let _ = recs(&orx);
    let vd = script(&mut |a, x| p.mc3_exec(a, x, &launch_any), 0x61, 0.042);
    assert!((vd - 0.042).abs() < 1e-6 && vd > 0.0408 && vd < 0.045, "{vd}");
    let r = recs(&orx);
    assert!(r.iter().any(|x| x["ev"] == "mc3_arm"), "a window");
    let pap: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "mc3_paper").collect();
    let _ = std::fs::remove_file(&pre);
    (pap.len(), pap.first().and_then(|x| x["vdrop"].as_f64()))
}

#[test]
fn dip88_mc3_paper_threshold_follows_its_lowest_tier() {
    // the planned config: one tier at 4.08%: the 4.2% dump is MC3's (its gate would buy there)
    let (n, vd) = mc3_papers(r#"{"mc3": "log", "mc3_preload": "PRE", "mc3_tiers": [[0.0408, 1.0]]}"#, None, "a");
    assert_eq!(n, 1, "papered at MC3's tier");
    assert!(vd.unwrap() > 0.0408 && vd.unwrap() < 0.045);
    // default tiers (lowest 4.5% = MC1's definition = dip87): not a dump
    assert_eq!(mc3_papers(r#"{"mc3": "log", "mc3_preload": "PRE"}"#, None, "b").0, 0, "default = dip87");
    // tiers [[0.05, 1.0], ..]: above the cut: not a dump
    assert_eq!(mc3_papers(r#"{"mc3": "log", "mc3_preload": "PRE", "mc3_tiers": [[0.05, 1.0], [0.08, 1.5]]}"#, None, "c").0, 0);
    // a hot mc3_tiers change after the core started: the paper follows it
    assert_eq!(mc3_papers(r#"{"mc3": "log", "mc3_preload": "PRE"}"#, Some(r#"{"mc3": "log", "mc3_preload": "PRE", "mc3_tiers": [[0.0408, 1.0]]}"#), "d").0, 1);
}

#[test]
fn dip88_mc1_paper_keeps_its_four_and_a_half_percent() {
    let (mut p, orx) = ctx();
    let pre = preload_file("m1");
    p.mc68_apply(ps68_mc1::ctl_parse(format!(r#"{{"mc1": "log", "mc1_preload": "{pre}", "mc1_tiers": [[0.0408, 1.0]]}}"#).as_bytes(), 1_000_000_000), "t");
    for _ in 0..200 { p.mc68_tick(); if p.mc68.core.is_some() { break; } std::thread::sleep(Duration::from_millis(10)); }
    assert!(p.mc68.core.is_some());
    p.mc68.k.thr = -1.0;
    let _ = recs(&orx);
    script(&mut |a, x| p.mc68_exec(a, x, &launch_any), 0x62, 0.042);
    let r = recs(&orx);
    assert!(r.iter().any(|x| x["ev"] == "mc1_arm"));
    assert_eq!(r.iter().filter(|x| x["ev"] == "mc1_paper").count(), 0, "MC1's paper: a dump is a cut >= 4.5% (dip87)");
    assert_eq!(p.mc68.core.as_ref().unwrap().p.paper_dump, 0.045);
    // a bigger cut is MC1's dump as before
    script(&mut |a, x| p.mc68_exec(a, x, &launch_any), 0x63, 0.06);
    assert_eq!(recs(&orx).iter().filter(|x| x["ev"] == "mc1_paper").count(), 1);
    let _ = std::fs::remove_file(&pre);
}

/// dip88 PAPER DRIFT words by direction (the trigger unchanged): live below paper = stale model; live above = paper too pessimistic
/// (not a loss); P&L inside the bar with a fill check off = says which; back inside = as before
#[test]
fn dip88_paper_drift_words_follow_the_direction() {
    use super::super::ps70_paper::drift_words;
    let d = |alarm: bool, live: f64, paper: f64, z: f64, bar: serde_json::Value| serde_json::json!({"ev": "paper_drift", "arm": "mc3", "name": "MC3", "scope": "last_160",
        "alarm": alarm, "live_sol": live, "paper_sol": paper, "z": z, "bar": bar});
    let out = serde_json::json!({"total_ok": false, "sign_ok": true, "agree_ok": true, "rate_ok": true});
    let (t, tail, title) = drift_words("mc3", &d(true, -0.40, 0.10, 3.4, out.clone()));
    assert!(t.contains("live BELOW paper") && tail.contains("stale") && title.contains("live below paper"), "{t}{tail} | {title}");
    let (t, tail, title) = drift_words("mc3", &d(true, 0.60, 0.10, -3.4, out));
    assert!(t.contains("live ABOVE paper") && tail.contains("not a loss") && !tail.contains("stale") && title.contains("live beats paper") && !title.contains("stale"), "{t}{tail} | {title}");
    let fills = serde_json::json!({"total_ok": true, "sign_ok": true, "agree_ok": false, "rate_ok": false});
    let (t, tail, title) = drift_words("mc3", &d(true, 0.12, 0.10, -0.2, fills));
    assert!(t.contains("P&L inside the bar") && t.contains("fill / no-fill agreement + fill rate off") && !tail.contains("stale") && title.contains("inside the bar"), "{t}{tail} | {title}");
    let (t, tail, title) = drift_words("mc3", &d(false, 0.12, 0.10, -0.2, serde_json::json!({})));
    assert_eq!((t.as_str(), tail.as_str(), title.as_str()), ("MC3 is back inside the bar over last_160: live +0.120 paper +0.100 (z -0.2)", "", ""));
}
