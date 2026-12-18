// ===================================================================================================================
// dip82 KESTREL tests (ps82_kestrel.rs, kesctl.rs): the KESTREL-Lite launch-sniper arm
//  * the keys (every key round trip, every range, an unknown kestrel_* key, the size against --max-sol), THE MODE MACHINE (absent =
//    off, a sending mode at the first read HELD, refused in a dry run, refused while the state is loading / failed / too old, latch)
//  * the pure rules: the legs rule (skip / wait / buy x known / open / unreadable / not plain), the guard (2.25% create-slot fee in
//    min_out vs 1.25%, the bundle legs, the tolerance), the deadline = create + 1, every auto-stop at its edge, the paper value
//  * THE MODEL SHA REFUSAL and THE STATE-AGE REFUSAL through the engine's own load (the kes-score core)
//  * THE FEATURE PATH on RECORDED creates: 60 raw create_v2 txs of 17 Dec (getTransaction, the probe's rawcheck sample) as first
//    shreds through the engine's arm -> its 30 own-tx features == the study's feats_honest values (float32); the executed-feed
//    history through the engine's adapter == the probe's (Live::on_exec) byte for byte (the state's snapshot) and the same scores
//  * LOG end to end: nothing until a key; kestrel_load / kestrel_score / would_buy / kestrel_paper; nothing sent, nothing armed
//  * the legs_unknown modes end to end (skip / wait / buy; a not-plain bundle tx)
//  * PROBE end to end: held at the first read; the window on the PF1 machinery (armed, KESTREL's own registry), the gates (blocklist,
//    another arm's window, late, max open, one buy per mint), a revert's fee (KESTREL's own budget, kestrel_try), the fill (kind
//    kestrel, kestrel_fill, trades behind the create), the exit timer, kestrel_exit / kestrel_realized, a T2 take-over, every
//    budget / auto-stop (back to log, held, kestrel_stop, the alert, the line), run_end
//  * THE REAL SENDER THREAD (dry): kestrel_tries tries per pick on rotating lanes, the signed bytes (Lighthouse deadline = create + 1,
//    the buy's min tokens out = the guard's), never after the deadline, the mode / max open; A T2 WINDOW'S TRIES ARE NOT DELAYED OR
//    DROPPED BY KESTREL'S QUEUE
// The GOLDEN (every kestrel key absent / off / log / held = the dip63 digest) is dip82_golden_tests.rs (a child of pslive)
// ===================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use super::super::kesctl::{self as kc, ctl_parse, keys_after, Go, Keys, Legs, Lu, Mode, Modes, StopIn};
use super::super::ps55_mh1::Kv;
use super::super::TAP_TESTS;
use arbx::kestrel::{self as ks, KState};


const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const CAP: u64 = 1_000_000_000;

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn tmp_dir() -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("tmp-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn model_path() -> String { concat!(env!("CARGO_MANIFEST_DIR"), "/ops/apex_probe/kestrel_model_B_EVh_1217.txt").to_string() }
/// a warm-start state file: `st`'s snapshot whose last launch is `age_s` old
fn state_file(tag: &str, st: &KState, age_s: i64, last_slot: u64) -> String {
    let now = (arbx::feeds::clock::now_ns() / 1_000_000_000) as i64;
    let meta = serde_json::json!({"last_launch_slot": last_slot, "last_launch_bt": now - age_s, "test": tag});
    let p = tmp_dir().join(format!("dip82_{}_{tag}.kst", std::process::id()));
    std::fs::write(&p, st.save(&meta)).unwrap();
    p.display().to_string()
}
/// the recorded creates (raw create_v2 txs of 17 Dec + the study's own-tx feature values), in slot order
struct Rc { mint: Pk, slot: u64, idx: u64, fee: u64, tx: arbx::tx::Tx, logs: Vec<String>, study: serde_json::Value }
fn recorded() -> Vec<Rc> {
    let mut v: Vec<Rc> = include_str!("testdata/dip82_kestrel_creates.json.lines").lines().map(|l| {
        let j: serde_json::Value = serde_json::from_str(l).unwrap();
        let b = base64::engine::general_purpose::STANDARD.decode(j["tx"].as_str().unwrap()).unwrap();
        let (mut tx, _) = arbx::tx::parse_wire(&b).unwrap();
        let pks = |k: &str| -> Vec<Pk> { j["loaded"][k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).filter_map(arbx::kestrel::live::parse_pk).collect()).unwrap_or_default() };
        let (lw, lr) = (pks("writable"), pks("readonly"));
        if !lw.is_empty() || !lr.is_empty() { tx.loaded = Some((lw, lr)); }
        Rc { mint: arbx::kestrel::live::parse_pk(j["mint"].as_str().unwrap()).unwrap(), slot: j["slot"].as_u64().unwrap(), idx: j["idx"].as_u64().unwrap(), fee: j["fee"].as_u64().unwrap_or(5_000), tx,
            logs: j["logs"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(), study: j["study_own"].clone() }
    }).collect();
    v.sort_by_key(|r| (r.slot, r.idx));
    v
}
fn shred(slot: u64, feed: u16, tx: &arbx::tx::Tx) -> arbx::feeds::Arrival {
    let t = arbx::feeds::clock::now_ns();
    arbx::feeds::Arrival { feed, slot, t_rx: t, t_decoded: t, executed: None, tx: tx.clone(), poh: None, raw: arbx::feeds::RawTx::None, exec: None }
}
fn exec_of(r: &Rc, slot: u64) -> (arbx::feeds::Arrival, arbx::feeds::ExecInfo) {
    let x = arbx::feeds::ExecInfo { index: r.idx, fee: r.fee, ok: true, trades: arbx::dip::trade_events(&r.logs), creates: arbx::dip::create_events(&r.logs), mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: arbx::feeds::clock::now_ns(), t_decoded: 0, executed: Some(true), tx: r.tx.clone(), poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    (a, x)
}
/// a plain pump buy tx of `mint` (a bundle leg): exact quote in
fn buy_tx(signer: Pk, mint: Pk, sol: u64) -> arbx::tx::Tx {
    let mut d = snipe::BUY_EXACT_QUOTE_IN_V3_DISC.to_vec(); d.extend(sol.to_le_bytes()); d.extend(5u64.to_le_bytes()); d.push(0);
    let mut sig = [0u8; 64]; sig[..32].copy_from_slice(&signer); sig[32..40].copy_from_slice(&sol.to_le_bytes()); sig[40] = mint[0];
    arbx::tx::Tx { sig, keys: vec![signer, mint, *snipe::PUMP], num_signers: 1, ixs: vec![arbx::tx::Ix { program: 2, accounts: vec![0, 1, 0, 0, 0], data: d }], ..Default::default() }
}
/// a pump sell tx of `mint` (not a plain buy)
fn sell_tx(signer: Pk, mint: Pk) -> arbx::tx::Tx {
    let mut d = snipe_build::SELL_V3_DISC.to_vec(); d.extend(1u64.to_le_bytes()); d.extend(0u64.to_le_bytes());
    let mut sig = [0u8; 64]; sig[..32].copy_from_slice(&signer); sig[40] = 0x5E;
    arbx::tx::Tx { sig, keys: vec![signer, mint, *snipe::PUMP], num_signers: 1, ixs: vec![arbx::tx::Ix { program: 2, accounts: vec![0, 1], data: d }], ..Default::default() }
}

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, recs: Vec<serde_json::Value>, lines: Vec<String> }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let c = Cfg::from_argv(&args(extra), &arbx::presend::Params::default(), true, CAP).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(c, USER);
        let mut x = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new() };
        x.drain();
        x
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn last(&self, k: &str) -> serde_json::Value { self.ev(k).into_iter().last().unwrap_or_else(|| panic!("no {k} record")) }
    fn keys(&mut self, j: &str) { let cap = self.p.cfg.size_cap; self.p.kes_apply(ctl_parse(j.as_bytes(), cap), "test"); self.drain(); }
    fn arrive(&mut self, a: &arbx::feeds::Arrival) { self.p.sh.slot.store(a.slot, Ordering::Relaxed); self.p.on_arrival(a, a.slot); self.drain(); }
    fn exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        self.p.sh.slot.store(a.slot, Ordering::Relaxed);
        self.p.on_arrival(a, a.slot);
        self.p.on_exec(a, x, a.slot, |_: &Pk| None, &|_| false, None);
        self.drain();
    }
    /// an unrelated executed trade at `slot` (the executed clock) and a tick
    fn clock(&mut self, slot: u64) {
        let e = arbx::dip::TradeEvent { mint: [0xEE; 32], sol: S / 100, tok: 1_000, buy: true, user: [0x2B; 32], vsol: 31 * S, vtok: 1_000_000_000_000_000, fbps: 95, cbps: 30 };
        let x = arbx::feeds::ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![e], creates: vec![], mayhem: false };
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[9] = 0xC1;
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: arbx::feeds::clock::now_ns(), t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None,
            raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        self.exec(&a, &x);
        self.p.tick(slot, None);
        self.drain();
    }
    /// a create's first shred whose score comes back AFTER `then` arrived (the thread's latency), then the score
    fn create_then(&mut self, slot: u64, tx: &arbx::tx::Tx, then: &[arbx::feeds::Arrival]) {
        self.p.kes.hold = Some(Vec::new());
        self.arrive(&shred(slot, 1, tx));
        for a in then { self.arrive(a); }
        self.p.kes_release();
        self.p.kes.hold = None;
        self.drain();
    }
    /// the engine's kestrel_state now
    fn state(&mut self) -> serde_json::Value { self.p.kes.last_state = None; let s = self.p.sh.cur_slot(); self.p.tick(s, None); self.drain(); self.last("kestrel_state") }
}
/// the keys of a usable arm: the shipped model, `state`, every create picks (thr -100)
fn on_keys(mode: &str, state: &str, extra: &str) -> String {
    format!(r#"{{"kestrel": "{mode}", "kestrel_model": "{}", "kestrel_state": "{state}", "kestrel_thr": -100{}{extra}}}"#, model_path(), if extra.is_empty() { "" } else { ", " })
}

// ------------------------------------------------------------------------------------------------------------------- the keys
#[test]
fn dip82_kes_ctl_parse_every_key_round_trip() {
    let d = Keys::defaults(CAP);
    assert_eq!((d.model.as_str(), d.state.as_str(), d.max_age_min, d.thr, d.size, d.tol, d.fee_bps, d.lu), (kc::MODEL_DEF, kc::STATE_DEF, 30, 0.0, 250_000_000, 0.01, 225, Lu::Skip), "the spec's defaults");
    assert_eq!((d.wait_us, d.tries, d.exit, d.max_open, d.max_fills, d.loss_cap, d.revert_fee, d.max_hours), (2_000, 2, 3, 2, 100, 500_000_000, 300_000_000, 12.0), "the spec's defaults");
    // every key set -> in force -> the same value back
    let all = r#"{"kestrel": "log", "kestrel_model": "/x/m.txt", "kestrel_state": "/x/s.kst", "kestrel_state_max_age_min": 45, "kestrel_thr": 0.5, "kestrel_log_x": "on", "kestrel_size_sol": 0.5,
        "kestrel_first_tol": 0.02, "kestrel_create_fee_bps": 200, "kestrel_legs_unknown": "wait", "kestrel_bundle_wait_us": 3000, "kestrel_tries": 3, "kestrel_cu_price": 50000, "kestrel_exit_slots": 4,
        "kestrel_max_open": 3, "kestrel_max_fills": 50, "kestrel_loss_cap_sol": 0.7, "kestrel_revert_fee_budget_sol": 0.2, "kestrel_max_hours": 6}"#;
    let c = ctl_parse(all.as_bytes(), CAP).unwrap();
    assert!(c.errs.is_empty() && c.any && c.mode == Kv::Val(Mode::Log), "{:?}", c.errs);
    let k = keys_after(&c, &d, CAP);
    assert_eq!(c.vals.len(), kc::KEYS.len());
    let back: serde_json::Value = serde_json::from_str(all).unwrap();
    for key in kc::KEYS { let (a, b) = (k.get(key), back[key].clone()); assert!(a == b || (a.as_f64().is_some() && a.as_f64() == b.as_f64()), "{key}: {a} vs {b}"); }
    assert_eq!((k.lu, k.log_x, k.tries, k.size, k.fee_bps), (Lu::Wait, true, 3, 500_000_000, 200));
    // ranges: every bad value refused, the old value stays
    for (key, bad) in [("kestrel_state_max_age_min", "0"), ("kestrel_state_max_age_min", "1441"), ("kestrel_thr", "101"), ("kestrel_log_x", "\"yes\""), ("kestrel_size_sol", "0.001"), ("kestrel_size_sol", "1.5"),
        ("kestrel_first_tol", "0.3"), ("kestrel_create_fee_bps", "100"), ("kestrel_create_fee_bps", "600"), ("kestrel_legs_unknown", "\"maybe\""), ("kestrel_bundle_wait_us", "20001"), ("kestrel_tries", "0"),
        ("kestrel_tries", "5"), ("kestrel_cu_price", "6000000"), ("kestrel_exit_slots", "0"), ("kestrel_max_open", "9"), ("kestrel_max_fills", "0"), ("kestrel_loss_cap_sol", "0"),
        ("kestrel_revert_fee_budget_sol", "21"), ("kestrel_max_hours", "100"), ("kestrel_model", "\"\""), ("kestrel_state", "7")] {
        let c = ctl_parse(format!(r#"{{"{key}": {bad}}}"#).as_bytes(), CAP).unwrap();
        assert_eq!(c.errs.len(), 1, "{key} {bad}");
        let k2 = keys_after(&c, &k, CAP);
        assert_eq!(k2.get(key), k.get(key), "{key}: the old value stays");
    }
    // an unknown kestrel_* key is refused aloud; a bad mode; the size above --max-sol
    let c = ctl_parse(br#"{"kestrel_sizee": 1, "kestrel": "fly"}"#, CAP).unwrap();
    assert_eq!(c.errs.len(), 2);
    assert_eq!(c.mode, Kv::Bad);
    let c = ctl_parse(br#"{"kestrel_size_sol": 0.3}"#, 200_000_000).unwrap();
    assert!(c.errs[0].1.contains("--max-sol"), "{:?}", c.errs);
    assert_eq!(Keys::defaults(200_000_000).size, 200_000_000, "the default never above --max-sol");
    // no kestrel key at all: nothing (any = false)
    let c = ctl_parse(br#"{"lc1": "log", "pause_now": "off"}"#, CAP).unwrap();
    assert!(!c.any && c.mode == Kv::Absent);
}

#[test]
fn dip82_kes_mode_machine() {
    let mut m = Modes::default();
    assert_eq!(m.step(&Kv::Absent, false, Ok(())).mode, Mode::Off);
    // a sending mode at the FIRST read: held at log until the key reads log / off
    let mut m = Modes::default();
    let s = m.step(&Kv::Val(Mode::Probe), false, Ok(()));
    assert_eq!((s.mode, s.held), (Mode::Log, Some("start")));
    assert_eq!(m.step(&Kv::Val(Mode::Live), false, Ok(())).held, Some("start"), "still held");
    assert_eq!(m.step(&Kv::Val(Mode::Log), false, Ok(())).mode, Mode::Log);
    assert_eq!(m.step(&Kv::Val(Mode::Probe), false, Ok(())).mode, Mode::Probe, "released by a log read");
    // a bad value changes nothing
    assert_eq!(m.step(&Kv::Bad, false, Ok(())).mode, Mode::Probe);
    // the state rule: refused while loading / failed / old; a running probe is not stopped by a re-read
    for why in ["state_loading", "state_failed", "state_old"] {
        let mut m = Modes::default();
        m.step(&Kv::Val(Mode::Log), false, Ok(()));
        let s = m.step(&Kv::Val(Mode::Probe), false, Err(why));
        assert_eq!((s.mode, s.refused), (Mode::Log, Some(why)));
    }
    let mut m = Modes::default();
    m.step(&Kv::Val(Mode::Log), false, Ok(()));
    m.step(&Kv::Val(Mode::Live), false, Ok(()));
    assert_eq!(m.step(&Kv::Val(Mode::Live), false, Err("state_old")).mode, Mode::Live);
    // a dry run never sends
    let mut m = Modes::default();
    m.step(&Kv::Val(Mode::Log), true, Ok(()));
    let s = m.step(&Kv::Val(Mode::Probe), true, Ok(()));
    assert_eq!((s.mode, s.refused), (Mode::Log, Some("dry_run")));
    // the latch (an auto-stop): back to log, held until log
    let mut m = Modes::default();
    m.step(&Kv::Val(Mode::Log), false, Ok(()));
    m.step(&Kv::Val(Mode::Probe), false, Ok(()));
    m.latch("loss_cap");
    assert_eq!(m.step(&Kv::Val(Mode::Probe), false, Ok(())).held, Some("loss_cap"));
    m.step(&Kv::Val(Mode::Log), false, Ok(()));
    assert_eq!(m.step(&Kv::Val(Mode::Probe), false, Ok(())).mode, Mode::Probe);
    // the state-age rule itself
    assert_eq!(kc::state_ready(None, 30), Err("state_loading"));
    assert_eq!(kc::state_ready(Some(Err(())), 30), Err("state_failed"));
    assert_eq!(kc::state_ready(Some(Ok(1_800)), 30), Ok(()));
    assert_eq!(kc::state_ready(Some(Ok(1_801)), 30), Err("state_old"));
}

// ------------------------------------------------------------------------------------------------------------------- pure rules
#[test]
fn dip82_kes_legs_rule_guard_deadline_stops_paper() {
    // THE LEGS RULE
    assert_eq!(Legs::of(true, false, true), Legs::Known);
    assert_eq!(Legs::of(true, false, false), Legs::Open);
    assert_eq!(Legs::of(false, false, true), Legs::CreateUnknown);
    assert_eq!(Legs::of(true, true, true), Legs::NotPlain);
    for lu in [Lu::Skip, Lu::Wait, Lu::Buy] { assert_eq!(kc::legs_go(Legs::Known, lu, 0, 2_000), Go::Buy { exact: true }); }
    assert_eq!(kc::legs_go(Legs::Open, Lu::Skip, 100, 2_000), Go::Skip("legs_unknown"));
    assert_eq!(kc::legs_go(Legs::Open, Lu::Wait, 100, 2_000), Go::Wait);
    assert_eq!(kc::legs_go(Legs::Open, Lu::Wait, 2_000, 2_000), Go::Buy { exact: true }, "the wait ran out: the legs seen (the probe's always-2000-us)");
    assert_eq!(kc::legs_go(Legs::Open, Lu::Buy, 0, 2_000), Go::Buy { exact: false });
    for l in [Legs::CreateUnknown, Legs::NotPlain] {
        assert_eq!(kc::legs_go(l, Lu::Skip, 0, 2_000), Go::Skip("legs_unreadable"));
        assert_eq!(kc::legs_go(l, Lu::Wait, 5_000, 2_000), Go::Skip("legs_unreadable"), "waiting never makes them readable");
        assert_eq!(kc::legs_go(l, Lu::Buy, 0, 2_000), Go::Buy { exact: false });
    }
    // THE GUARD: the create's own leg (the creator: 95 + 30 bps) then a bundle leg and our buy at the create-slot fee
    let create = vec![(true, 2 * S, 0u64, arbx::kestrel::live::PROTO_FEE_CREATOR_BPS)];
    let bundle = vec![(true, S, 0u64)];
    let size = 250_000_000;
    let (vq, exp, min_out) = kc::guard(Some(&create), 0, &bundle, 225, size, 0.01).unwrap();
    // by hand: pump's exact-in on the fresh curve, rounding up each fee
    let (_, vq1, vt1) = arbx::kestrel::live::legs_on_curve(&[(true, 2 * S, 0, 95), (true, S, 0, 195)]).unwrap();
    assert_eq!(vq, vq1);
    let (t, _) = arbx::kestrel::live::leg_on_curve(vq1 as u128, vt1 as u128, true, size, 0, 195, 30).unwrap();
    assert_eq!(exp, t as u64);
    assert_eq!(min_out, ((exp as f64) * 0.99).floor() as u64);
    // the 2.25% create-slot fee in min_out: FEWER tokens than at 1.25% (the old probe guard's fee); the 1% tolerance cannot absorb it
    let (_, exp125, min125) = kc::guard(Some(&create), 0, &bundle, 125, size, 0.01).unwrap();
    assert!(exp < exp125 && min_out < min125, "{exp} {exp125}");
    let gap = 1.0 - exp as f64 / exp125 as f64;
    assert!(gap > 0.008 && gap < 0.0100, "~1% fewer tokens at the create-slot fee (our buy 1.0125 / 1.0225; the bundle leg's fee moves the curve too): {gap}");
    // VALIDATION_1218 issue 2a: a 1.25% min_out leaves almost nothing of the 1% tolerance at the real 2.25% (any later leg reverts the
    // buy); the 2.25% guard keeps the whole 1%
    let left_old = (exp as f64 - min125 as f64) / exp as f64;
    let left_new = (exp as f64 - min_out as f64) / exp as f64;
    assert!(left_old < 0.001 && (left_new - 0.01).abs() < 1e-6, "tolerance left: old guard {left_old}, new {left_new}");
    // unreadable create legs: the launch's dev buy as an estimate (buy mode)
    let est = kc::guard(None, 2 * S, &bundle, 225, size, 0.01).unwrap();
    assert_eq!(est.0, vq, "the same curve as the readable leg");
    // a leg that would fail on the fresh curve: no guard
    assert!(kc::guard(Some(&[(false, 2_000_000_000_000_000, 1, 95)]), 0, &[], 225, size, 0.01).is_none());
    // THE DEADLINE: create + 1
    assert_eq!(kc::deadline(1_000), 1_001);
    // THE STOPS at their edges (probe / live only)
    let k = Keys::defaults(CAP);
    let base = StopIn::default();
    assert_eq!(kc::stop_why(Mode::Log, &StopIn { fills: 1_000, ..base.clone() }, &k), None, "log never stops");
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { fills: 99, ..base.clone() }, &k), None);
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { fills: 100, ..base.clone() }, &k).unwrap().0, "max_fills");
    assert_eq!(kc::stop_why(Mode::Live, &StopIn { realized: -499_999_999, ..base.clone() }, &k), None);
    assert_eq!(kc::stop_why(Mode::Live, &StopIn { realized: -500_000_000, ..base.clone() }, &k).unwrap().0, "loss_cap");
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { revert_fee: 299_999_999, ..base.clone() }, &k), None);
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { revert_fee: 300_000_000, ..base.clone() }, &k).unwrap().0, "revert_fee_budget");
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { buy_secs: 12.0 * 3600.0 - 1.0, ..base.clone() }, &k), None);
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { buy_secs: 12.0 * 3600.0, ..base.clone() }, &k).unwrap().0, "max_hours");
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { realized_n: 59, realized: -1, ..base.clone() }, &k), None);
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { realized_n: 60, realized: 0, ..base.clone() }, &k).unwrap().0, "pnl_after_60");
    assert_eq!(kc::stop_why(Mode::Probe, &StopIn { realized_n: 60, realized: 1, ..base.clone() }, &k), None);
    // THE PAPER VALUE and trades between
    let v = kc::paper(1_000_000_000_000, (40 * S, 800_000_000_000_000), 250_000_000, 0.0125);
    let want = (arbx::dip::sell_sol_out(40 * S, 800_000_000_000_000, 1_000_000_000_000) as f64 * 0.9875) as i64 - 250_000_000;
    assert_eq!(v, want);
    assert_eq!(kc::trades_between(&[(10, 1), (10, 5), (10, 9), (11, 0)], (10, 1), (10, 9)), 1);
    assert_eq!(kc::trades_between(&[(10, 1), (10, 5), (10, 9), (11, 0)], (10, 1), (11, 3)), 3);
}

// ------------------------------------------------------------------------------------------------------------------- load refusals
#[test]
fn dip82_kes_model_sha_and_state_age_refusal() {
    // the shipped model loads; a changed one is REFUSED (sha256), through the engine's own load (the kes-score core)
    let st = state_file("fresh", &KState::new(), 60, 482_000_000);
    let mut core = ps82_kestrel::Core::default();
    let o = core.handle(ps82_kestrel::In::Load { model: model_path(), state: st.clone(), thr: 0.0 });
    let ps82_kestrel::KOut::Loaded(l) = &o[0] else { panic!() };
    assert!(l.ok.is_ok() && l.sha256 == ks::MODEL_SHA256 && l.gap_s.is_some_and(|g| (59..70).contains(&g)), "{:?}", l.ok);
    let bad = tmp_dir().join(format!("dip82_{}_bad_model.txt", std::process::id()));
    std::fs::write(&bad, std::fs::read_to_string(model_path()).unwrap().replacen("leaf_value=", "leaf_value=0 ", 1)).unwrap();
    let o = core.handle(ps82_kestrel::In::Load { model: bad.display().to_string(), state: st.clone(), thr: 0.0 });
    let ps82_kestrel::KOut::Loaded(l) = &o[0] else { panic!() };
    assert!(l.ok.as_ref().err().unwrap().contains("sha256"), "{:?}", l.ok);
    assert!(core.live.is_none(), "a refused model leaves nothing loaded");
    // a create while the load failed: not scored
    let r = &recorded()[0];
    let o = core.handle(ps82_kestrel::In::Create(Box::new(ps82_kestrel::CIn { mint: r.mint, slot: r.slot, t_rx: 0, tx: r.tx.clone(), launch: snipe::detect_launch(&r.tx).unwrap(), src: "shred" })));
    let ps82_kestrel::KOut::Scored(s) = &o[0] else { panic!() };
    assert_eq!(s.err, Some("state_failed"));
    // THE ENGINE: a bad model -> kestrel_load ok false, probe REFUSED (state_failed)
    let mut c = Ctx::new(&[]);
    c.keys(&format!(r#"{{"kestrel": "log", "kestrel_model": "{}", "kestrel_state": "{st}"}}"#, bad.display()));
    let l = c.last("kestrel_load");
    assert!(l["ok"] == false && l["err"].as_str().unwrap().contains("sha256"), "{l}");
    assert!(c.lines.iter().any(|x| x.contains("KESTREL LOAD FAILED")));
    c.keys(&format!(r#"{{"kestrel": "probe", "kestrel_model": "{}", "kestrel_state": "{st}"}}"#, bad.display()));
    assert_eq!(c.p.kes.mode, Mode::Log);
    assert!(c.recs.iter().any(|r| r["ev"] == "presend_live_ledger_mode" && r["err"] == "refused (state_failed)"), "probe refused on a refused model");
    // THE STATE AGE: a 45-min-old state: log works (the gap journaled), probe / live REFUSED (state_old)
    let old = state_file("old", &KState::new(), 45 * 60, 482_000_000);
    let mut c = Ctx::new(&[]);
    c.keys(&on_keys("log", &old, ""));
    let l = c.last("kestrel_load");
    assert!(l["ok"] == true && l["probe_live_ok"] == false && l["gap_min"].as_f64().unwrap() > 44.9, "{l}");
    assert!(c.lines.iter().any(|x| x.contains("probe / live REFUSED")));
    c.keys(&on_keys("probe", &old, ""));
    assert_eq!(c.p.kes.mode, Mode::Log);
    assert!(c.recs.iter().any(|r| r["ev"] == "presend_live_ledger_mode" && r["err"] == "refused (state_old)"));
    assert!(c.lines.iter().any(|x| x.contains("REFUSED") && x.contains("kestrel_state_max_age_min 30")), "{:?}", c.lines);
    // the key raised: the same state is young enough now
    c.keys(&on_keys("probe", &old, r#""kestrel_state_max_age_min": 60"#));
    assert_eq!(c.p.kes.mode, Mode::Probe);
    // a fresh state at the first read with probe: HELD (start), then log, then probe
    let mut c = Ctx::new(&[]);
    c.keys(&on_keys("probe", &st, ""));
    assert_eq!((c.p.kes.mode, c.p.kes.m.held), (Mode::Log, Some("start")));
    assert!(c.lines.iter().any(|x| x.contains("\"kestrel\" is HELD")));
    c.keys(&on_keys("log", &st, ""));
    c.keys(&on_keys("probe", &st, ""));
    assert_eq!(c.p.kes.mode, Mode::Probe);
    let _ = std::fs::remove_file(&bad);
}

// ------------------------------------------------------------------------------------------------------------------- the features
/// THE FEATURE PATH on RECORDED creates: the engine's first-shred path (kes_arrival -> the bundle window -> the core -> Live::score)
/// gives the study's own-tx features (feats_honest, float32) for 60 raw create_v2 txs of 17 Dec
#[test]
fn dip82_kes_own_tx_features_equal_the_study_on_recorded_creates() {
    let rs = recorded();
    assert_eq!(rs.len(), 60);
    let st = state_file("own", &KState::new(), 10, 482_000_000);
    let mut c = Ctx::new(&[]);
    c.keys(&on_keys("log", &st, r#""kestrel_log_x": "on""#));
    for r in &rs { c.arrive(&shred(r.slot, 1, &r.tx)); }
    let sc = c.ev("kestrel_score");
    // (every create waits for its bundle window to close or 2 ms: a later slot on the create's feed closes them)
    let mut last = rs.last().unwrap().slot + 1;
    if sc.len() < rs.len() { last += 1; c.arrive(&shred(last, 1, &buy_tx([0x99; 32], [0x98; 32], S))); }
    let sc = c.ev("kestrel_score");
    assert_eq!(sc.len(), rs.len(), "every recorded create scored once");
    let names = ["dev_sol", "dev_bought", "c_fee", "c_tip", "c_ns", "c_jito", "c_prio", "name_len", "sym_len", "sym_up", "name_nonascii", "name_dollar", "name_digit", "name_words", "name_eq_sym", "uri_len",
        "uri_host", "c_cul", "c_cup", "e_fee_per_cul", "ix_n", "ix_first", "ix_buy", "ix_extend", "ix_split", "ix_feeshare", "ix_migcre", "ix_getfees", "ix_xfer", "ix_setauth"];
    let (mut eq, mut n) = (0, 0);
    for r in &rs {
        let rec = sc.iter().find(|x| x["mint"] == b58(&r.mint)).unwrap();
        assert_eq!(rec["src"], "shred");
        let x = rec["x"].as_array().unwrap();
        assert_eq!(x.len(), ks::NF);
        for k in names {
            let got = x[ks::fi(k)].as_f64().map(|v| v as f32);
            let want = r.study[k].as_f64().map(|v| v as f32);
            n += 1;
            if got == want { eq += 1; } else { panic!("{} {k}: engine {got:?} study {want:?}", b58(&r.mint)); }
        }
    }
    eprintln!("dip82 own-tx features on {} recorded creates: {eq} / {n} equal to feats_honest", rs.len());
    assert_eq!(eq, 60 * 30);
}

/// THE HISTORY: the executed feed through the engine's adapter (kes_exec -> the thread's on_exec_with) == the probe's Live::on_exec,
/// byte for byte (the state's snapshot), and the same 122 features / score for a later create
#[test]
fn dip82_kes_exec_history_same_as_the_probe_path() {
    let rs = recorded();
    let st = state_file("hist", &KState::new(), 10, 482_000_000);
    // the probe's path: shred score, then the executed tx (Live::on_exec with the tx)
    let probe = arbx::kestrel::live::Live::open(&model_path(), &st, 0.0, 225).unwrap();
    // the engine's: the same txs as shreds then executed arrivals through PsLive
    let mut c = Ctx::new(&[]);
    c.keys(&on_keys("log", &st, ""));
    for (i, r) in rs.iter().enumerate() {
        if i + 1 == rs.len() { break; }
        let l = snipe::detect_launch(&r.tx).or_else(|| router_launch(&r.tx)).unwrap();
        let s = probe.score(&r.tx, &l, r.slot);
        probe.note_scored(r.mint, r.slot, &s.own.own);
        let (a, x) = exec_of(r, r.slot);
        let _ = probe.on_exec(r.slot, &r.tx, &x);
        c.arrive(&shred(r.slot, 1, &r.tx));
        c.exec(&a, &x);
    }
    let meta = serde_json::json!({"t": 1});
    let a = probe.st.lock().unwrap().save(&meta);
    let b = c.p.kes.core.as_ref().unwrap().live.as_ref().unwrap().st.lock().unwrap().save(&meta);
    assert_eq!(a.len(), b.len());
    assert!(a == b, "the engine's history == the probe's, byte for byte");
    // the last create scored by both
    let r = rs.last().unwrap();
    let l = snipe::detect_launch(&r.tx).or_else(|| router_launch(&r.tx)).unwrap();
    let s = probe.score(&r.tx, &l, r.slot);
    c.arrive(&shred(r.slot, 1, &r.tx));
    c.arrive(&shred(r.slot + 1, 1, &buy_tx([0x99; 32], [0x98; 32], S)));
    let rec = c.ev("kestrel_score").into_iter().find(|x| x["mint"] == b58(&r.mint)).unwrap();
    let x: Vec<Option<f32>> = rec["x"].as_array().unwrap().iter().map(|v| v.as_f64().map(|f| f as f32)).collect();
    let hour = [ks::fi("hour"), ks::fi("hour_s"), ks::fi("hour_c")];
    for i in 0..ks::NF { if hour.contains(&i) { continue; } assert_eq!(x[i], if s.x[i].is_nan() { None } else { Some(s.x[i] as f32) }, "feature {}", ks::FEATS[i]); }
    assert!((rec["score"].as_f64().unwrap() - s.score).abs() < 1e-6, "{} vs {}", rec["score"], s.score);
    // the live check of the first-shred own fields at the executed create (kestrel_create_exec): dev exact on the recorded creates
    let ce = c.ev("kestrel_create_exec");
    assert!(ce.len() >= 50 && ce.iter().all(|r| r["ok"] == true), "{}", ce.len());
    assert!(ce.iter().filter(|r| r["dev_exact"] == true).count() >= ce.len() - 2, "{:?}", ce.iter().filter(|r| r["dev_exact"] != true).collect::<Vec<_>>());
}

// ------------------------------------------------------------------------------------------------------------------- log
#[test]
fn dip82_kes_absent_off_is_silent_and_log_mode_records() {
    let rs = recorded();
    let st = state_file("log", &KState::new(), 10, 482_000_000);
    // NO KEY / OFF with every key: nothing at all
    for j in ["{}".to_string(), format!(r#"{{"kestrel": "off", {}}}"#, super::super::dip82_golden_tests::ALL)] {
        let mut c = Ctx::new(&[]);
        c.keys(&j);
        for r in rs.iter().take(5) { c.arrive(&shred(r.slot, 1, &r.tx)); let (a, x) = exec_of(r, r.slot); c.exec(&a, &x); }
        c.p.tick(rs[5].slot, None);
        c.drain();
        assert!(c.recs.iter().all(|r| !r["ev"].as_str().unwrap_or("").starts_with("kestrel") && r.get("dip82").is_none()), "nothing of KESTREL: {:?}", c.recs);
        assert!(c.lines.iter().all(|l| !l.contains("KESTREL") && !l.contains("dip82")));
        assert!(!c.p.kes.on && c.p.kes.core.is_none() && c.p.kes_status().is_empty() && c.p.kes_finish_run().is_none());
    }
    // LOG: loaded, every create scored at its first shred, picks journaled with the would-buy and the guard, the paper value; nothing sent
    let mut c = Ctx::new(&[]);
    c.keys(&on_keys("log", &st, ""));
    assert!(c.lines.iter().any(|l| l.contains("kestrel off -> log")));
    assert_eq!(c.last("kestrel_load")["ok"], true);
    let r = rs.iter().find(|r| psrearm::launch_refusal(snipe::detect_launch(&r.tx).as_ref(), false).is_none()).expect("a vanilla create in the sample");
    // the bundle window closes (the create's feed moves on to another mint) before the score is back: the legs are known
    let other = buy_tx([0x99; 32], [0x98; 32], S);
    c.create_then(r.slot, &r.tx, &[shred(r.slot, 1, &other)]);
    let s = c.last("kestrel_score");
    assert!(s["pick"] == true && s["src"] == "shred" && s["decision"] == "would_buy" && s["legs"]["at_decision"] == "known" && s["legs"]["closed"] == true && s["mode"] == "log", "{s}");
    assert!(s["guard"]["min_out"].as_u64().unwrap() > 0 && s["guard"]["create_slot_fee_bps"] == 225 && s["guard"]["deadline_slot"] == r.slot + 1, "{s}");
    assert!(s["x"].as_array().unwrap().len() == ks::NF && s["score"].is_number() && s["decision_us"].is_u64() && s["state_gap"]["snapshot_gap_slots"].is_i64());
    for k in ["mint", "slot", "signer", "score", "pick", "n_nan", "decision_us", "legs_known", "state_gap"] { assert!(s.get(k).is_some(), "kestrel_score.{k}"); }
    assert!(c.p.armed.is_empty() && c.p.kes.lw.is_empty() && c.p.sh.kes.n_wins() == 0, "log arms nothing");
    // the executed create, then the curve 3 slots later: kestrel_paper
    let (a, x) = exec_of(r, r.slot);
    c.exec(&a, &x);
    let tok = x.trades.iter().rev().find(|e| e.mint == r.mint).map(|e| (e.vsol, e.vtok)).unwrap_or((30 * S, 1_073_000_000_000_000));
    let e = arbx::dip::TradeEvent { mint: r.mint, sol: S, tok: 10_000_000_000_000, buy: true, user: [0x31; 32], vsol: tok.0 + S, vtok: tok.1 - 30_000_000_000_000, fbps: 95, cbps: 30 };
    let x2 = arbx::feeds::ExecInfo { index: 7, fee: 5_000, ok: true, trades: vec![e], creates: vec![], mayhem: false };
    let mut sig = [0u8; 64]; sig[0] = 0xB7;
    let a2 = arbx::feeds::Arrival { feed: 0, slot: r.slot + 2, t_rx: 0, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![[0x31; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x2.clone())) };
    c.exec(&a2, &x2);
    c.clock(r.slot + 6);
    let p = c.last("kestrel_paper");
    assert!(p["decision"] == "would_buy" && p["end_slot"] == r.slot + 2 && p["value"].is_number(), "{p}");
    // the state record, the status line part, the run_end key
    let st_rec = c.state();
    assert!(st_rec["mode"] == "log" && st_rec["creates"]["scored"] == 1 && st_rec["creates"]["picks"] == 1 && st_rec["decisions"]["would_buy"] == 1 && st_rec["legs"]["known_share"] == 1.0
        && st_rec["paper"]["n"] == 1 && st_rec["load"]["ok"] == true, "{st_rec}");
    assert!(c.p.kes_status().contains(" | KESTREL LOG"));
    let fin = c.p.finish(r.slot + 10, None);
    assert!(fin["dip82_kestrel"]["creates"]["picks"] == 1, "{}", fin["dip82_kestrel"]);
    assert!(c.ev("presend_attempt").is_empty() && c.p.sh.kes.sent.load(Ordering::Relaxed) == 0);
    // off again: the state leaves
    c.keys(r#"{"kestrel": "off"}"#);
    assert!(c.p.kes.core.is_none() && c.p.kes.load.asked.is_none());
}

// ------------------------------------------------------------------------------------------------------------------- the legs modes
#[test]
fn dip82_kes_legs_unknown_modes_end_to_end() {
    let rs = recorded();
    let st = state_file("legs", &KState::new(), 10, 482_000_000);
    let vanilla: Vec<&Rc> = rs.iter().filter(|r| psrearm::launch_refusal(snipe::detect_launch(&r.tx).as_ref(), false).is_none() && kl_known(&r.tx)).collect();
    assert!(vanilla.len() >= 4, "{}", vanilla.len());
    let r = vanilla[0];
    let leg = || shred(r.slot, 2, &buy_tx([0x41; 32], r.mint, S));
    let closed = || shred(r.slot, 1, &buy_tx([0x42; 32], [0x43; 32], S));
    let np = || shred(r.slot, 2, &sell_tx([0x44; 32], r.mint));
    // `before` = what the feeds showed before the score came back; `after` = after it; then the wait runs out (an unrelated tx on a
    // third feed in the slot says nothing about the create's feed: only the clock ends the window)
    let decide = |lu: &str, before: &[arbx::feeds::Arrival], after: &[arbx::feeds::Arrival]| -> serde_json::Value {
        let mut c = Ctx::new(&[]);
        c.keys(&on_keys("log", &st, &format!(r#""kestrel_legs_unknown": "{lu}", "kestrel_bundle_wait_us": 2000"#)));
        c.create_then(r.slot, &r.tx, before);
        for a in after { c.arrive(a); }
        if c.ev("kestrel_score").is_empty() {
            std::thread::sleep(Duration::from_micros(2_300));
            c.arrive(&shred(r.slot, 3, &buy_tx([0x45; 32], [0x46; 32], S)));
        }
        c.last("kestrel_score")
    };
    // the window OPEN at the score (a leg comes after it): skip -> legs_unknown; wait -> a buy when the wait ran out (the leg in the
    // guard); buy -> a buy on the legs seen (not exact)
    let s = decide("skip", &[], &[leg()]);
    assert!(s["decision"] == "legs_unknown" && s["legs"]["at_score"] == "bundle_open" && s["legs_known"] == false, "{s}");
    let s = decide("wait", &[], &[leg()]);
    assert!(s["decision"] == "would_buy" && s["guard"]["bundle_legs"] == 1 && s["legs"]["waited_us"].as_u64().unwrap() >= 2_000 && s["legs"]["at_decision"] == "bundle_open", "wait: the wait ran out with the leg seen: {s}");
    let s = decide("buy", &[], &[]);
    assert!(s["decision"] == "would_buy" && s["guard"]["exact"] == false, "buy: on the legs seen: {s}");
    // the window CLOSED before the score (the create's feed moved on): the legs are KNOWN: every rule buys, the bundle leg in the guard
    for lu in ["skip", "wait", "buy"] {
        let s1 = decide(lu, &[leg(), closed()], &[]);
        assert!(s1["decision"] == "would_buy" && s1["legs"]["at_score"] == "known" && s1["guard"]["bundle_legs"] == 1 && s1["guard"]["exact"] == true && s1["legs_known"] == true, "{lu}: {s1}");
    }
    let s1 = decide("skip", &[leg(), closed()], &[]);
    let s0 = decide("skip", &[closed()], &[]);
    assert!(s0["guard"]["expected_tokens"].as_u64().unwrap() > s1["guard"]["expected_tokens"].as_u64().unwrap(), "the guard is priced after the bundle leg");
    // a NOT-PLAIN bundle tx (a sell of the mint in the create slot): skip and wait never buy; buy does
    for lu in ["skip", "wait"] { let s = decide(lu, &[np(), closed()], &[]); assert!(s["decision"] == "legs_unreadable" && s["legs"]["not_plain"] == true, "{lu}: {s}"); }
    let s = decide("buy", &[np(), closed()], &[]);
    assert_eq!(s["decision"], "would_buy");
}
fn kl_known(tx: &arbx::tx::Tx) -> bool { snipe::detect_launch(tx).and_then(|l| arbx::kestrel::live::create_legs_fee(tx, &l)).is_some() }

// ------------------------------------------------------------------------------------------------------------------- probe
#[test]
fn dip82_kes_probe_end_to_end() {
    let _t = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rs = recorded();
    let st = state_file("probe", &KState::new(), 10, 482_000_000);
    let vanilla: Vec<&Rc> = rs.iter().filter(|r| psrearm::launch_refusal(snipe::detect_launch(&r.tx).as_ref(), false).is_none() && kl_known(&r.tx)).collect();
    let mut c = Ctx::new(&[]);
    c.keys(&on_keys("probe", &st, ""));
    assert_eq!((c.p.kes.mode, c.p.kes.m.held), (Mode::Log, Some("start")), "held at the first read");
    c.keys(&on_keys("log", &st, ""));
    c.keys(&on_keys("probe", &st, r#""kestrel_max_open": 1"#));
    assert_eq!(c.p.kes.mode, Mode::Probe);
    assert!(c.lines.iter().any(|l| l.contains("kestrel log -> probe") && l.contains("REAL BUYS")));
    let pick = |c: &mut Ctx, slot: u64, tx: &arbx::tx::Tx| c.create_then(slot, tx, &[shred(slot, 1, &buy_tx([0x42; 32], [0x43; 32], S))]);
    // A PICK -> a window: armed, KESTREL's own registry (min_out = the guard's, slots create .. create + 1), kind kestrel
    let r = vanilla[0];
    pick(&mut c, r.slot, &r.tx);
    let s = c.last("kestrel_score");
    assert!(s["decision"] == "buy" && s["w"].is_u64() && s["mode"] == "probe", "{s}");
    let w = s["w"].as_u64().unwrap();
    let kw = c.p.sh.kes.get(w).unwrap();
    assert_eq!((kw.lo, kw.hi, kw.min_out, kw.tries), (r.slot, r.slot + 1, s["guard"]["min_out"].as_u64().unwrap(), 2));
    assert_eq!(c.p.armed.get(&r.mint), Some(&w));
    assert!(c.p.pf1_ks(w) && c.p.kes_w(w) && c.p.pf1_kname(w) == "kestrel");
    assert!(c.lines.iter().any(|l| l.contains("KESTREL BUY w")));
    // max open 1: a second pick while the first window stands -> max_open
    let r2 = vanilla[1];
    pick(&mut c, r.slot, &r2.tx);
    assert_eq!(c.last("kestrel_score")["decision"], "max_open");
    // a try registered, REVERTED (6042: the guard's min tokens out): kestrel_try with the revert reason, KESTREL's own fee budget (not PF1's)
    let mk_att = |w: u64, sig: [u8; 64], slot: u64, mint: Pk, min_out: u64| Att { sp: None, w, n: 1, mint, sig, tag: pl::PS_TAG | (0x8200_0000 + sig[0] as u64), path: "helius-ps".into(), client: "JitoLabs".into(), slot,
        deadline: slot + 1, lim: 0.0, min_out, p_sign: 1e-8, sign_pos: (slot, 0, 0), t_send: 0, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 100_000, wst: "written", ob6: 0.0,
        grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { probe: None, ab: 0, spend: 250_000_000, fr: 0.0225, sv: 31 * S, st: 1_000_000_000_000_000, min: min_out }, rf: None, rg: None, rv7: None };
    let sig1 = { let mut s = [0x61u8; 64]; s[1] = 1; s };
    c.atx.send(mk_att(w, sig1, r.slot, r.mint, kw.min_out)).unwrap();
    let mut e = vec![8, 0, 0, 0, 5, 25, 0, 0, 0]; e.extend(6042u32.to_le_bytes());
    arbx::feeds::own_fail_note(&sig1, Some(&USER[..]), r.slot, 40, 105_000, &e);
    c.arrive(&arbx::feeds::Arrival { feed: 0, slot: r.slot, t_rx: 0, t_decoded: 0, executed: Some(false), tx: arbx::tx::Tx { sig: sig1, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None });
    let t = c.last("kestrel_try");
    assert!(t["res"] == "6042" && t["revert_reason"] == "6042" && t["fee"] == 105_000 && t["create_slot"] == r.slot, "{t}");
    assert_eq!(c.p.kes.n.revert_fee, 105_000);
    // the executed create (its block index for trades behind), two outside buys, then OUR FILL in the create slot + 1
    let (a, x) = exec_of(r, r.slot);
    c.exec(&a, &x);
    let cur = x.trades.iter().rev().find(|e| e.mint == r.mint).map(|e| (e.vsol, e.vtok)).unwrap_or((30 * S, 1_073_000_000_000_000));
    let trade = |slot: u64, idx: u64, user: Pk, sol: u64, buy: bool, sig: [u8; 64]| -> (arbx::feeds::Arrival, arbx::feeds::ExecInfo) {
        let e = arbx::dip::TradeEvent { mint: r.mint, sol, tok: 5_000_000_000_000, buy, user, vsol: cur.0 + sol, vtok: cur.1 - 5_000_000_000_000, fbps: 95, cbps: 30 };
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades: vec![e], creates: vec![], mayhem: false };
        (arbx::feeds::Arrival { feed: 0, slot, t_rx: 0, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![user], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) }, x)
    };
    for (i, u) in [(r.idx + 3, [0x71u8; 32]), (r.idx + 9, [0x72u8; 32])] { let mut sg = [0u8; 64]; sg[0] = u[0]; let (a, x) = trade(r.slot, i, u, S, true, sg); c.exec(&a, &x); }
    let sig2 = { let mut s = [0x62u8; 64]; s[1] = 2; s };
    c.atx.send(mk_att(w, sig2, r.slot, r.mint, kw.min_out)).unwrap();
    let (a, x) = trade(r.slot + 1, 4, USER, 250_000_000, true, sig2);
    c.exec(&a, &x);
    let f = c.last("kestrel_fill");
    assert!(f["w"] == w && f["create_slot"] == r.slot && f["trades_behind"] == 2 && f["slot"] == r.slot + 1, "trades behind the create = 2 outside buys: {f}");
    let pf = c.last("presend_live_fill");
    assert_eq!(pf["kind"], "kestrel");
    assert!(c.p.kes.bought.contains(&r.mint));
    assert_eq!(c.p.sh.kes.open_pos.load(Ordering::Relaxed), 1);
    // THE EXIT TIMER: kestrel_exit_slots (3) after the landing slot
    c.clock(r.slot + 3);
    assert!(c.ev("presend_live_exit").is_empty(), "not before landing + 3");
    c.clock(r.slot + 4);
    let x = c.last("presend_live_exit");
    assert!(x["kind"] == "kestrel" && x["slots_held"] == 3, "{x}");
    // the realized result -> kestrel_realized; KESTREL's counts
    c.p.kes.rz_tx.send((w, -10_000_000)).unwrap();
    c.p.tick(r.slot + 5, None); c.drain();
    let rz = c.last("kestrel_realized");
    assert!(rz["w"] == w && rz["realized"] == -0.01, "{rz}");
    assert_eq!((c.p.kes.n.fills, c.p.kes.n.rz_n, c.p.kes.n.realized), (1, 1, -10_000_000));
    // ONE BUY PER MINT: the same mint picked again (a re-sent create) -> "bought"
    c.p.kes.seen_clear_for_test(&r.mint);
    pick(&mut c, r.slot + 8, &r.tx);
    let s = c.last("kestrel_score");
    assert!(s["mint"] == b58(&r.mint) && (s["decision"] == "bought" || s["decision"] == "late"), "{s}");
    // LATE: a pick whose create slot + 1 has passed on the engine's slot clock when its score is back
    let r3 = vanilla[2];
    c.p.kes.hold = Some(Vec::new());
    c.arrive(&shred(r3.slot, 1, &r3.tx));
    c.arrive(&shred(r3.slot, 1, &buy_tx([0x42; 32], [0x43; 32], S)));
    c.p.sh.slot.store(r3.slot + 2, Ordering::Relaxed);
    c.p.kes_release(); c.p.kes.hold = None; c.drain();
    assert_eq!(c.last("kestrel_score")["decision"], "late");
    // ANOTHER ARM'S WINDOW on the mint: left alone; a BLOCKLISTED signer: no buy
    let r4 = vanilla[3];
    c.p.armed.insert(r4.mint, 77_777);
    pick(&mut c, r4.slot + 20, &r4.tx);
    assert_eq!(c.last("kestrel_score")["decision"], "blocked_armed");
    c.p.armed.remove(&r4.mint);
    if let Some(r5) = vanilla.get(4) {
        let bl = tmp_dir().join(format!("dip82_{}_bl.json", std::process::id()));
        std::fs::write(&bl, serde_json::to_vec(&serde_json::json!({"version": 1, "wallets": [{"w": b58(&r5.tx.keys[0]), "why": "test"}]})).unwrap()).unwrap();
        c.p.bl = Some(psblock::Blocklist::load(bl.to_str().unwrap()).unwrap());
        pick(&mut c, r5.slot + 30, &r5.tx);
        assert_eq!(c.last("kestrel_score")["decision"], "blocklist");
        c.p.bl = None;
    }
    // THE BUDGETS / AUTO-STOPS: each one -> back to log, held, kestrel_stop, the alert, the line; released by log then probe
    let stops: [(&str, Box<dyn Fn(&mut ps82_kestrel::Kes)>); 5] = [
        ("max_fills", Box::new(|k| k.n.fills = 100)),
        ("loss_cap", Box::new(|k| k.n.realized = -500_000_000)),
        ("revert_fee_budget", Box::new(|k| k.n.revert_fee = 300_000_000)),
        ("max_hours", Box::new(|k| k.test_secs = 12.0 * 3600.0)),
        ("pnl_after_60", Box::new(|k| { k.n.rz_n = 60; k.n.realized = 0; })),
    ];
    for (why, f) in stops.iter() {
        let n0 = c.ev("kestrel_stop").len();
        let saved = c.p.kes.n.clone();
        f(&mut c.p.kes);
        c.p.kes_stop_check(); c.drain();
        assert_eq!(c.ev("kestrel_stop").len(), n0 + 1, "{why}");
        let s = c.last("kestrel_stop");
        assert!(s["why"] == *why && s["mode_was"] == "probe", "{s}");
        assert_eq!((c.p.kes.mode, c.p.kes.m.held), (Mode::Log, Some(*why)));
        assert!(c.lines.iter().any(|l| l.contains("KESTREL STOPPED ITSELF") && l.contains(why) && l.contains("[STOP]")));
        assert!(c.p.q.as_ref().unwrap().iter().any(|x| matches!(x, Cmd::Alert { title, .. } if title.contains("KESTREL back to LOG"))));
        // held: probe refused until log
        c.keys(&on_keys("probe", &st, r#""kestrel_max_open": 1"#));
        assert_eq!(c.p.kes.mode, Mode::Log);
        c.p.kes.n = saved; c.p.kes.test_secs = 0.0; c.p.kes.buy_secs = 0.0;
        c.keys(&on_keys("log", &st, r#""kestrel_max_open": 1"#));
        c.keys(&on_keys("probe", &st, r#""kestrel_max_open": 1"#));
        assert_eq!(c.p.kes.mode, Mode::Probe, "{why}: released");
    }
    // the watchdog: 12 acked tries in a row never seen
    c.p.kes.unseen_run = ps82_kestrel::UNSEEN_RUN_MAX;
    c.p.kes_stop_check(); c.drain();
    assert_eq!(c.last("kestrel_stop")["why"], "tries_unseen");
    // a T2 take-over ends a standing KESTREL window "superseded"
    c.keys(&on_keys("log", &st, "")); c.keys(&on_keys("probe", &st, ""));
    let r6 = vanilla.last().unwrap();
    pick(&mut c, r6.slot + 40, &r6.tx);
    let s = c.last("kestrel_score");
    if s["decision"] == "buy" {
        let w6 = s["w"].as_u64().unwrap();
        c.p.wf1l_take_over(&r6.mint); c.drain();
        let e = c.last("kestrel_window_end");
        assert!(e["w"] == w6 && e["why"] == "superseded", "{e}");
        assert!(c.p.armed.get(&r6.mint).is_none() && c.p.sh.kes.get(w6).is_none());
    } else { panic!("the take-over pick was not bought: {s}"); }
    // the mode leaving probe ends the windows; run_end
    let st_rec = c.state();
    assert!(st_rec["fills"] == 1 && st_rec["tries"]["reverts"] == 1 && st_rec["tries"]["revert_fees"].as_f64().unwrap() > 0.0 && st_rec["trips"].as_u64().unwrap() >= 6, "{st_rec}");
    let fin = c.p.finish(r6.slot + 60, None);
    assert!(fin["dip82_kestrel"]["fills"] == 1, "{}", fin["dip82_kestrel"]);
}

// ------------------------------------------------------------------------------------------------------------------- the sender
/// THE REAL SENDER THREAD (dry) with a T2 window and KESTREL windows: kestrel_tries tries per pick on rotating lanes, the signed bytes
/// (the Lighthouse deadline = create + 1, the buy's min tokens out = the guard's), never after the deadline; THE T2 WINDOW'S TRIES
/// ARE NEITHER DELAYED NOR DROPPED BY KESTREL'S QUEUE
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip82_kes_sender_tries_bytes_and_never_delays_t2() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const SLOT: u64 = 82_000_000_000;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"flashblock-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"),
                   toml_of("name = \"speedlanding-ps\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t82\"\ntip_lamports = 1000000\n"),
                   toml_of("name = \"astralane-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast2?swqos_only=true\"\ntip_lamports = 200000\n")];
    let paths = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 400; cfg.path_max_per_sec = 200;
    let key = SigningKey::from_bytes(&[0x82; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(200.0, 50) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    lat::test_book(SLOT, Some(&["JitoLabs"; 30]));
    *ps82_kestrel::test_raw::KEEP.lock().unwrap() = Some(Vec::new());
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    let k = Keys::defaults(CAP);
    sh.kes.set_keys(ps82_kestrel::SKeys::of(&k, Mode::Probe));
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let now = arbx::fast::mono_ns();
    let mk = |id: u64, en: u64| { let mut w = gold::gold_win(id, false, None, 0); w.st_ns = now; w.en_slot = en; w.spend = 250_000_000; w.pace = pl::Pace::new(now, 8, 400_000_000); w };
    let launch = mk(1, 0).launch.clone();
    let kes_win = |id: u64, c: u64, min_out: u64, seq: u64| {
        // the registry FIRST, then the window (as the main loop does)
        sh.kes.put(id, ps82_kestrel::KW { lo: c, hi: c + 1, min_out, tries: 2, seq });
        let mut w = mk(id, c + 1); w.st_ns = arbx::fast::mono_ns(); sh.wins.lock().unwrap().push(w);
    };
    let run_slots = |from: u64, n: u64| { let t = Instant::now(); for s in 0..n { sh.slot.store(SLOT + from + s, Ordering::Relaxed); while t.elapsed() < Duration::from_millis(400 * (s + 1)) { std::thread::sleep(Duration::from_millis(1)); } } };
    // PHASE A (slots 0..2): the T2 window alone
    sh.wins.lock().unwrap().push(mk(900, SLOT + 40));
    run_slots(0, 3);
    // PHASE B (slots 3..8): a KESTREL pick in every slot (its create slot = the slot now), beside T2
    let t_b = Instant::now();
    for s in 3..9u64 {
        sh.slot.store(SLOT + s, Ordering::Relaxed);
        kes_win(1000 + s, SLOT + s, 1_000_000_000 + s, s);
        while t_b.elapsed() < Duration::from_millis(400 * (s - 2)) { std::thread::sleep(Duration::from_millis(1)); }
    }
    // PHASE C: a window whose deadline is already over (created at slot 7, the clock at 9): never sent
    sh.slot.store(SLOT + 9, Ordering::Relaxed);
    kes_win(2000, SLOT + 7, 7, 99);
    run_slots(9, 2);
    // PHASE D: max open reached; PHASE E: the mode left probe
    sh.kes.open_pos.store(2, Ordering::Relaxed);
    sh.slot.store(SLOT + 11, Ordering::Relaxed);
    kes_win(2001, SLOT + 11, 11, 100);
    run_slots(11, 2);
    sh.kes.open_pos.store(0, Ordering::Relaxed);
    sh.kes.set_keys(ps82_kestrel::SKeys::of(&k, Mode::Log));
    sh.slot.store(SLOT + 13, Ordering::Relaxed);
    kes_win(2002, SLOT + 13, 13, 101);
    run_slots(13, 2);
    sh.wins.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(40));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    lat::test_book(0, None);
    let raws = ps82_kestrel::test_raw::KEEP.lock().unwrap().take().unwrap();
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let t2: Vec<usize> = (0..15).map(|s| recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 900 && r["slot"] == SLOT + s).count()).collect();
    let kt: Vec<&serde_json::Value> = recs.iter().filter(|r| r["kind"] == "kestrel").collect();
    eprintln!("dip82 sender: T2 per slot {t2:?} | KESTREL tries {} | not sent {:?}", kt.len(), sh.kes.skips.lock().unwrap());
    // ---- THE T2 WINDOW: the same tries per slot beside KESTREL as alone; none refused for rate; its pace unbroken
    for s in 1..14 { assert!((7..=9).contains(&t2[s]), "T2 slot {s}: 8 tries per slot whatever KESTREL does: {t2:?}"); }
    let (a, b): (usize, usize) = (t2[1..3].iter().sum(), t2[3..9].iter().sum());
    // (the 2 slots alone are a small sample: 7 / 8 / 9 by where the slot edge falls; the pace is 8 per slot)
    assert!((b as f64 / 6.0 - 8.0).abs() <= 0.5, "T2's tries per slot alone {:.2} vs beside KESTREL {:.2} (its pace: 8)", a as f64 / 2.0, b as f64 / 6.0);
    let t2_skips: Vec<(String, u64)> = sh.skips.lock().unwrap().iter().filter(|(k, _)| k.starts_with("rate")).map(|(k, v)| (k.to_string(), *v)).collect();
    assert!(t2_skips.is_empty(), "no T2 try was refused a rate token: {t2_skips:?}");
    assert_eq!(sh.dry.load(Ordering::Relaxed) as usize, t2.iter().sum::<usize>(), "the T2 counts never see a KESTREL try");
    let gaps = |lo: u64, hi: u64| -> u64 { let mut ts: Vec<u64> = recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 900 && (SLOT + lo..SLOT + hi).contains(&r["slot"].as_u64().unwrap())).map(|r| r["t"].as_u64().unwrap()).collect();
        ts.sort_unstable(); ts.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(0) };
    let (g_alone, g_with) = (gaps(0, 3), gaps(3, 9));
    eprintln!("dip82 sender: T2's largest gap between two tries: alone {:.1} ms, beside KESTREL {:.1} ms (its step is 50 ms)", g_alone as f64 / 1e6, g_with as f64 / 1e6);
    assert!(g_with < 90_000_000, "T2's largest gap beside KESTREL: {:.1} ms", g_with as f64 / 1e6);
    // ---- PHASE B: exactly kestrel_tries (2) per pick, two different lanes, inside create .. create + 1, kind kestrel
    for s in 3..9u64 {
        let v: Vec<&&serde_json::Value> = kt.iter().filter(|r| r["w"] == 1000 + s).collect();
        assert_eq!(v.len(), 2, "pick of slot {s}: 2 tries");
        let lanes: FxHashSet<&str> = v.iter().map(|r| r["path"].as_str().unwrap()).collect();
        assert_eq!(lanes.len(), 2, "two lanes: {lanes:?}");
        for r in &v {
            assert!(r["deadline"] == SLOT + s + 1 && r["min_out"] == 1_000_000_000 + s && r["spend"] == 250_000_000 && r["kestrel"]["create_slot"] == SLOT + s, "{r}");
            assert!(r["slot"].as_u64().unwrap() <= SLOT + s + 1);
        }
    }
    // THE SIGNED BYTES: the Lighthouse deadline = create + 1; the buy's min tokens out = the guard's; the spend
    assert_eq!(raws.len(), kt.len());
    for (w, send_slot, raw) in &raws {
        let (tx, _) = arbx::tx::parse_wire(raw).unwrap();
        let kw_c = SLOT + (w - 1000);
        let lh = tx.ixs.iter().find(|ix| tx.keys.get(ix.program as usize) == Some(&*arbx::kestrel::live::LIGHTHOUSE)).expect("the Lighthouse slot guard");
        assert_eq!(u64::from_le_bytes(lh.data[3..11].try_into().unwrap()), kw_c + 1, "the deadline in the bytes = create + 1");
        let buy = tx.ixs.iter().find(|ix| tx.keys.get(ix.program as usize) == Some(&*snipe::PUMP)).unwrap();
        assert_eq!(buy.data, snipe_build::buy_ix(user, &launch, 250_000_000, 1_000_000_000 + (w - 1000), true).data, "the buy: spend + the guard's min tokens out");
        assert!(*send_slot <= kw_c + 1);
    }
    // ---- PHASES C / D / E: nothing
    assert!(kt.iter().all(|r| r["w"] != 2000 && r["w"] != 2001 && r["w"] != 2002), "never after the deadline, never at max open, never in log");
    let sk = sh.kes.skips.lock().unwrap().clone();
    assert!(sk.get("kes_max_open").copied().unwrap_or(0) > 0 && sk.get("kes_mode").copied().unwrap_or(0) > 0, "{sk:?}");
    assert!(arx.try_iter().next().is_none(), "a dry run registers nothing");
}

/// the sender registry's due rule
#[test]
fn dip82_kes_registry_due_rule() {
    let sh = ps82_kestrel::ShK::default();
    assert!(sh.get(5).is_none() && sh.n_wins() == 0 && sh.due(5, 0).is_none());
    sh.put(5, ps82_kestrel::KW { lo: 10, hi: 11, min_out: 9, tries: 3, seq: 1 });
    assert_eq!(sh.n_wins(), 1);
    assert_eq!(sh.due(5, 1_000), Some(0), "the first at once");
    assert_eq!(sh.due(5, 1_000 + ps82_kestrel::TRY_GAP_NS - 1), None, "the next one TRY_GAP_NS later");
    assert_eq!(sh.due(5, 1_000 + ps82_kestrel::TRY_GAP_NS), Some(1));
    assert_eq!(sh.due(5, 1_000 + 2 * ps82_kestrel::TRY_GAP_NS), Some(2));
    assert_eq!(sh.due(5, 1_000 + 9 * ps82_kestrel::TRY_GAP_NS), None, "at most `tries`");
    sh.del(5);
    assert!(sh.get(5).is_none() && sh.n_wins() == 0);
}

/// MEASURED on the tape host (ignored by default: it needs a real warm-start state, ~240 MB): the engine's own load of a real state +
/// the shipped model (the kes-score core), its time and peak RSS, and the 60 recorded creates scored on it.
///   KESTREL_STATE=/home/it/sniper-data/kestrel-1218/state/kestrel_state.kst cargo test --release --bin snipe_engine dip82_kes_real_state -- --ignored --nocapture
#[test]
#[ignore]
fn dip82_kes_real_state_load_measure() {
    let Ok(path) = std::env::var("KESTREL_STATE") else { eprintln!("KESTREL_STATE not set: skipped"); return };
    let hwm = || std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM:")).map(|l| l.split_whitespace().nth(1).unwrap_or("0").parse::<u64>().unwrap_or(0))).unwrap_or(0);
    let rss0 = hwm();
    let mut core = ps82_kestrel::Core::default();
    let t = Instant::now();
    let o = core.handle(ps82_kestrel::In::Load { model: model_path(), state: path.clone(), thr: 0.0 });
    let secs = t.elapsed().as_secs_f64();
    let ps82_kestrel::KOut::Loaded(l) = &o[0] else { panic!() };
    assert!(l.ok.is_ok(), "{:?}", l.ok);
    let rss1 = hwm();
    let mut us = Vec::new();
    let mut picks = 0;
    for r in recorded() {
        let launch = snipe::detect_launch(&r.tx).or_else(|| router_launch(&r.tx)).unwrap();
        let t = Instant::now();
        let o = core.handle(ps82_kestrel::In::Create(Box::new(ps82_kestrel::CIn { mint: r.mint, slot: r.slot, t_rx: 0, tx: r.tx.clone(), launch, src: "shred" })));
        us.push(t.elapsed().as_micros() as u64);
        if let ps82_kestrel::KOut::Scored(s) = &o[0] { if s.pick { picks += 1; } }
    }
    us.sort_unstable();
    eprintln!("dip82 REAL STATE {path}: {} bytes, loaded in {secs:.1} s, gap {:?} s, peak RSS {} MB before -> {} MB after the load; 60 recorded creates scored (picks {picks}), score us p50 {} max {}",
        l.bytes, l.gap_s, rss0 / 1024, rss1 / 1024, us[us.len() / 2], us[us.len() - 1]);
}

// dip82b: KESTREL's size by score (kestrel_size_table): a child of these tests (their Ctx, recorded creates, state files)
#[path = "dip82b_size_tests.rs"]
mod dip82b_size_tests;
