// ===================================================================================================================
// dip77 tests (owner 11 Dec 2026): the LWR3 arm (lwr3ctl.rs; the pure parts src/lwr3.rs). Every hot key parsed / refused (the old value
// stays), absent keys = dip76 (no record, no line, no state, no tap), a first-read "probe" / "live" HELD at log, probe / live refused in a
// run that does not send, the budgets back to log by themselves, the model / wallet files (load, refuse, keep the old), the 93 inputs and
// the scores = the Python reference (the study's code on the same x table) on recorded rows of run 12-09_2300, the trigger rule's edges,
// the per-token gap, the live checks (one position per token, LR1 stands down), the LWR3 id space / record names, --max-buys untouched,
// the golden (the parity tapes' records with every lwr3 key in the control file = the dip63 digest), the cost.
// ===================================================================================================================
use super::lwr3ctl::*;
use super::pslive::ps55_mh1::Kv;
use arbx::lwr3;
use arbx::tx::Pk;

const SOL: u64 = 1_000_000_000;

fn st(can_send: bool) -> Lwr3 { Lwr3::new(can_send, SOL, None) }
fn put(l: &mut Lwr3, j: &str) -> Vec<Out> { l.apply(ctl_parse(j.as_bytes(), SOL), "/ctl.json") }
fn evs(o: &[Out]) -> Vec<String> { o.iter().map(|x| format!("{}:{}", x.rec["ev"].as_str().unwrap_or(""), x.rec["ok"])).collect() }
fn td(name: &str) -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/lwr3").join(name) }
fn tmp(tag: &str) -> String { std::env::temp_dir().join(format!("dip77-{}-{tag}", std::process::id())).to_string_lossy().to_string() }

#[test]
fn dip77_ctl_parse_every_key() {
    let c = ctl_parse(br#"{"lwr3": "probe", "lwr3_theta": 0.006, "lwr3_size": 0.25, "lwr3_guard": 1.1, "lwr3_exit": "hold 2", "lwr3_max_fills": 12, "lwr3_loss_cap": 0.05,
        "lwr3_fee_cap": 0.02, "lwr3_probe_fee_cap": 0.03, "lwr3_cu_price": 500000, "lwr3_min_buy": 0.2, "lwr3_max_vsol": 80, "lwr3_min_age": 10, "lwr3_gap_slots": 5,
        "lwr3_model": "/m.json", "lwr3_wallets": "/w.bin"}"#, SOL).unwrap();
    assert!(c.errs.is_empty() && c.any, "{:?}", c.errs);
    assert_eq!(c.mode, Kv::Val(Mode::Probe));
    assert_eq!((c.theta, c.size, c.guard, c.exit), (Kv::Val(0.006), Kv::Val(250_000_000), Kv::Val(1.1), Kv::Val(2)));
    assert_eq!((c.fills, c.loss, c.fee, c.pfee, c.cu), (Kv::Val(12), Kv::Val(50_000_000), Kv::Val(20_000_000), Kv::Val(30_000_000), Kv::Val(500_000)));
    assert_eq!((c.minbuy, c.maxvsol, c.minage, c.gap), (Kv::Val(0.2), Kv::Val(80.0), Kv::Val(10), Kv::Val(5)));
    assert_eq!((c.model, c.wal), (Kv::Val("/m.json".to_string()), Kv::Val("/w.bin".to_string())));
    for (m, want) in [("off", Mode::Off), ("log", Mode::Log), ("probe", Mode::Probe), ("live", Mode::Live)] {
        assert_eq!(ctl_parse(format!("{{\"lwr3\": \"{m}\"}}").as_bytes(), SOL).unwrap().mode, Kv::Val(want));
    }
    // refusals: out of range / wrong type; the study's event set bounds (min_buy >= 0.1, max_vsol <= 82); size above --max-sol
    for bad in [r#"{"lwr3": "on"}"#, r#"{"lwr3_theta": 2}"#, r#"{"lwr3_size": 0}"#, r#"{"lwr3_size": 1.5}"#, r#"{"lwr3_guard": 0.9}"#, r#"{"lwr3_exit": 41}"#,
        r#"{"lwr3_max_fills": 0}"#, r#"{"lwr3_loss_cap": 11}"#, r#"{"lwr3_min_buy": 0.09}"#, r#"{"lwr3_max_vsol": 82.5}"#, r#"{"lwr3_gap_slots": 0}"#, r#"{"lwr3_model": ""}"#,
        r#"{"lwr3_cu_price": -1}"#] {
        let c = ctl_parse(bad.as_bytes(), SOL).unwrap();
        assert_eq!(c.errs.len(), 1, "{bad}");
    }
    assert_eq!(ctl_parse(br#"{"lwr3_size": 0.6}"#, 500_000_000).unwrap().errs.len(), 1, "above --max-sol");
    // absent / null = absent; every other key (LR1's too) does not count
    let c = ctl_parse(br#"{"lr1": "live", "regular": "live", "lwr3": null}"#, SOL).unwrap();
    assert!(!c.any && c.errs.is_empty());
    assert!(ctl_parse(b"[1]", SOL).is_err() && ctl_parse(b"not json", SOL).is_err());
    assert_eq!(KEYS.len(), 16);
}

#[test]
fn dip77_absent_is_dip76_and_held_at_first_read() {
    // absent: nothing (no record, no line, no run_end part, no tap)
    let mut l = st(true);
    let o = put(&mut l, r#"{"lr1": "log", "regular": "paper"}"#);
    assert!(o.is_empty(), "{:?}", evs(&o));
    assert!(!l.used && l.line().is_empty() && l.json().is_none() && !l.on() && !l.tap);
    // the check() of a run without a control file: nothing
    let mut l0 = Lwr3::new(true, SOL, None);
    assert!(l0.check(true).is_empty());
    // a first-read "live" is HELD at log
    let mut l = st(true);
    let o = put(&mut l, r#"{"lwr3": "live"}"#);
    assert_eq!(l.mode, Mode::Log);
    assert!(l.held && o.iter().any(|x| x.rec["err"] == "held"), "{:?}", evs(&o));
    put(&mut l, r#"{"lwr3": "live"}"#);
    assert_eq!(l.mode, Mode::Log, "still held while the key reads live");
    put(&mut l, r#"{"lwr3": "log"}"#);
    put(&mut l, r#"{"lwr3": "probe"}"#);
    assert_eq!(l.mode, Mode::Probe, "released by log, then probe");
    // a run that does not send: probe / live refused -> log
    let mut l = st(false);
    put(&mut l, r#"{"lwr3": "log"}"#);
    let o = put(&mut l, r#"{"lwr3": "live"}"#);
    assert_eq!(l.mode, Mode::Log);
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["err"].as_str().unwrap_or("").contains("does not send")));
    // a bad value keeps the old; a removed key returns to its default
    let mut l = st(true);
    put(&mut l, r#"{"lwr3": "log", "lwr3_theta": 0.02}"#);
    let o = put(&mut l, r#"{"lwr3": "log", "lwr3_theta": 5}"#);
    assert_eq!(l.k.rule.theta, 0.02);
    assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["key"] == "lwr3_theta"));
    put(&mut l, r#"{"lwr3": "log"}"#);
    assert_eq!(l.k.rule.theta, 0.010);
    assert_eq!(l.k.rule, lwr3::Rule::default(), "the study's rule by default");
    // off: the book goes
    put(&mut l, r#"{"lwr3": "off"}"#);
    assert!(!l.on() && l.book.is_empty());
}

#[test]
fn dip77_budgets_back_to_log() {
    let mut l = st(true);
    put(&mut l, r#"{"lwr3": "log", "lwr3_max_fills": 2, "lwr3_fee_cap": 0.001, "lwr3_loss_cap": 0.01}"#);
    put(&mut l, r#"{"lwr3": "live", "lwr3_max_fills": 2, "lwr3_fee_cap": 0.001, "lwr3_loss_cap": 0.01}"#);
    assert_eq!(l.mode, Mode::Live);
    assert!(l.on_fill().is_empty());
    let o = l.on_fill();
    assert_eq!(l.mode, Mode::Log);
    assert!(l.held && l.latch == Some("max_fills") && o[0].rec["ev"] == "lwr3_budget" && o[0].alert.is_some());
    // raise it, log, live again: the fee cap
    put(&mut l, r#"{"lwr3": "log", "lwr3_max_fills": 20, "lwr3_fee_cap": 0.001, "lwr3_loss_cap": 0.01}"#);
    put(&mut l, r#"{"lwr3": "live", "lwr3_max_fills": 20, "lwr3_fee_cap": 0.001, "lwr3_loss_cap": 0.01}"#);
    assert_eq!(l.mode, Mode::Live);
    l.on_failed(1_000_000);
    assert_eq!((l.mode, l.latch), (Mode::Log, Some("fee_cap")));
    put(&mut l, r#"{"lwr3": "log", "lwr3_max_fills": 20, "lwr3_fee_cap": 1, "lwr3_loss_cap": 0.01}"#);
    put(&mut l, r#"{"lwr3": "live", "lwr3_max_fills": 20, "lwr3_fee_cap": 1, "lwr3_loss_cap": 0.01}"#);
    l.on_realized(-10_000_000);
    assert_eq!((l.mode, l.latch), (Mode::Log, Some("loss_cap")));
    // probes: their fee cap
    let mut l = st(true);
    put(&mut l, r#"{"lwr3": "log", "lwr3_probe_fee_cap": 0.001}"#);
    put(&mut l, r#"{"lwr3": "probe", "lwr3_probe_fee_cap": 0.001}"#);
    l.on_probe_land(600_000, Some(30), false);
    assert_eq!(l.mode, Mode::Probe);
    l.on_probe_land(600_000, None, true);
    assert_eq!((l.mode, l.latch, l.p_pos.clone(), l.p_next), (Mode::Log, Some("probe_fee_cap"), vec![30], 1));
}

#[test]
fn dip77_files_model_and_wallets() {
    let mut l = Lwr3::new(true, SOL, Some(tmp("ctl")));
    let (mp, wp) = (td("lwr3_model.json"), td("sub_wal.bin"));
    std::fs::write(tmp("ctl"), format!(r#"{{"lwr3": "log", "lwr3_model": "{}", "lwr3_wallets": "{}"}}"#, mp.display(), wp.display())).unwrap();
    let o = l.check(true);
    assert!(o.iter().any(|x| x.rec["ev"] == "lwr3_model" && x.rec["ok"] == true), "{:?}", evs(&o));
    let m = l.model.as_ref().unwrap();
    assert_eq!((m.meta["trees"].as_u64(), m.meta["selftest"]["max_diff"].as_f64()), (Some(156), Some(0.0)));
    // the wallets load on their thread
    let t0 = std::time::Instant::now();
    let mut got = Vec::new();
    while got.is_empty() && t0.elapsed() < std::time::Duration::from_secs(20) { std::thread::sleep(std::time::Duration::from_millis(20)); got = l.wal_take(); }
    assert!(got.iter().any(|x| x.rec["ev"] == "lwr3_wallets" && x.rec["ok"] == true), "{:?}", evs(&got));
    assert!(l.book.led.is_some() && l.tap, "the preload turned the feed's tap on");
    let id = l.book.led.as_ref().unwrap().id.clone();
    // a bad model / a bad preload: refused, the old ones stay
    let (bm, bw) = (tmp("bad_model.json"), tmp("bad_wal.bin"));
    std::fs::write(&bm, br#"{"lwr3_model": 1, "features": []}"#).unwrap();
    std::fs::write(&bw, b"LWR3WAL1junk").unwrap();
    std::fs::write(tmp("ctl"), format!(r#"{{"lwr3": "log", "lwr3_model": "{bm}", "lwr3_wallets": "{bw}"}}"#)).unwrap();
    let o = l.check(true);
    assert!(o.iter().any(|x| x.rec["ev"] == "lwr3_model" && x.rec["ok"] == false));
    let t0 = std::time::Instant::now();
    let mut got = Vec::new();
    while got.is_empty() && t0.elapsed() < std::time::Duration::from_secs(20) { std::thread::sleep(std::time::Duration::from_millis(20)); got = l.wal_take(); }
    assert!(got.iter().any(|x| x.rec["ev"] == "lwr3_wallets" && x.rec["ok"] == false));
    assert!(l.model.is_some() && l.book.led.as_ref().unwrap().id == id, "the old model / wallets stay");
    for p in [tmp("ctl"), bm, bw] { let _ = std::fs::remove_file(p); }
}

/// THE PARITY IN THE REPO: 34 tokens of run 12-09_2300 (all rows before PKT midnight), the engine's book over their tape records with the
/// preload restricted to their wallets -> every event's 93 inputs and raw score BIT-IDENTICAL to the Python reference (the study's code
/// on the same x table, sklearn's raw prediction). The whole run (458,228 events, the midnight roll included): lwr3_parity.py.
#[test]
fn dip77_features_and_scores_vs_python() {
    let model = lwr3::Model::from_bytes(&std::fs::read(td("lwr3_model.json")).unwrap()).unwrap();
    let mut book = lwr3::Book::new();
    let mut led = lwr3::Ledger::from_bytes(&std::fs::read(td("sub_wal.bin")).unwrap()).unwrap();
    led.cutoff = 0;
    book.set_ledger(led);
    let rule = lwr3::Rule::default();
    let mut got: std::collections::HashMap<(u64, u64, u32, u64), ([f32; 93], f64)> = Default::default();
    let mut trigs = Vec::new();
    let mut ns = Vec::new();
    lwr3::tape_for_each(&std::fs::read(td("sub_tape.bin")).unwrap(), |r| match r {
        lwr3::TapeRec::Create { mint, slot, idx, mayhem } => book.create(&mint, slot, idx, mayhem),
        lwr3::TapeRec::Tx { slot, idx, bt, tx } => {
            book.tick(slot);
            trigs.clear();
            book.on_tx(slot, idx, bt, &tx, Some(&model), &rule, true, &mut trigs);
            for t in &trigs { ns.push(t.ns); got.insert((t.s, t.i, t.j, lwr3::h64(&t.mint)), (t.x, t.score.unwrap())); }
        }
    }).unwrap();
    let rb = std::fs::read(td("sub_ref.bin")).unwrap();
    const RS: usize = 8 + 8 + 4 + 8 + 93 * 4 + 8;
    assert_eq!(rb.len() % RS, 0);
    let n = rb.len() / RS;
    let (mut xbad, mut sbad, mut missing, mut picks) = (0, 0, 0, 0);
    for k in 0..n {
        let r = &rb[k * RS..(k + 1) * RS];
        let u = |o: usize| u64::from_le_bytes(r[o..o + 8].try_into().unwrap());
        let key = (u(0), u(8), u32::from_le_bytes(r[16..20].try_into().unwrap()), u(20));
        let mut x = [0f32; 93];
        for (c, v) in x.iter_mut().enumerate() { *v = f32::from_le_bytes(r[28 + c * 4..32 + c * 4].try_into().unwrap()); }
        let raw = f64::from_le_bytes(r[400..408].try_into().unwrap());
        let Some((gx, gs)) = got.get(&key) else { missing += 1; continue };
        if gx.iter().zip(x.iter()).any(|(a, b)| a.to_bits() != b.to_bits()) {
            xbad += 1;
            if xbad <= 3 { let c: Vec<_> = (0..93).filter(|c| gx[*c].to_bits() != x[*c].to_bits()).map(|c| (lwr3::FEATS[c], gx[c], x[c])).collect(); eprintln!("{key:?}: {c:?}"); }
        }
        if gs.to_bits() != raw.to_bits() { sbad += 1; }
        if lwr3::fires(raw, 0.010) && x[1] >= 3.0 { picks += 1; }
    }
    ns.sort_unstable();
    eprintln!("dip77 parity fixture: {n} events, {picks} picks at theta .010; feature + score ns p50 {} p99 {} max {}", ns[ns.len() / 2], ns[ns.len() * 99 / 100], ns[ns.len() - 1]);
    assert!(n > 3000 && picks > 50, "the fixture has events and picks");
    assert_eq!((missing, xbad, sbad), (0, 0, 0), "every event: the 93 inputs and the score bit-identical to the Python reference");
    assert_eq!(got.len(), n, "no extra event");
}

/// the trigger rule's per-token gap (lw_eval.dedupe: the last ACCEPTED pick's slot, filled or not) with a model that always picks
#[test]
fn dip77_gap_and_fail_closed() {
    let one = serde_json::json!({"lwr3_model": 1, "features": lwr3::FEATS.to_vec(), "base": 1.0, "trees": [{"f": [-1], "t": [0.0], "ml": [0], "l": [0], "r": [0], "v": [0.0], "leaf": [1]}],
        "selftest": (0..50).map(|_| serde_json::json!({"x": vec![0.0; 93], "raw": 1.0})).collect::<Vec<_>>(), "theta": {"S30": 0.01}});
    let model = lwr3::Model::from_bytes(serde_json::to_string(&one).unwrap().as_bytes()).unwrap();
    let mint = { let mut p = [0u8; 32]; p[0] = 9; p };
    let user = [3u8; 32];
    let row = |j| lwr3::LwRow { j, mint, user, buy: true, creator: false, qa: 300_000_000, vsol: 40_000_000_000, vtok: 800_000_000_000_000, ubal: Some(5), fbps: 95, cbps: 30 };
    let tx = |rows| lwr3::LwTx { fee: 5000, cup: None, tip: 0, nev: 1, rows };
    let mut b = lwr3::Book::new();
    b.create(&mint, 1000, 3, false);
    let r = lwr3::Rule::default();
    let mut out = Vec::new();
    // no ledger: fail closed
    b.on_tx(1003, 9, 1.8e9, &tx(vec![row(0)]), Some(&model), &r, false, &mut out);
    assert_eq!((out[0].why, out[0].score), (Some("no_wallets"), None));
    let mut l = lwr3::Ledger::default();
    l.day = lwr3::pday(1.8e9);
    b.set_ledger(l);
    out.clear();
    // 1004 pick, 1005 + 1006 in the gap (one tx with two buys: the second is in the gap too), 1007 pick (gap 3), 1009 gap
    for s in [1004u64, 1005, 1006, 1007, 1009] { b.on_tx(s, 9, 1.8e9, &tx(if s == 1004 { vec![row(0), row(1)] } else { vec![row(0)] }), Some(&model), &r, false, &mut out); }
    let acc: Vec<(u64, bool, Option<&str>)> = out.iter().map(|t| (t.s, t.accepted, t.why)).collect();
    assert_eq!(acc, vec![(1004, true, None), (1004, false, Some("gap")), (1005, false, Some("gap")), (1006, false, Some("gap")), (1007, true, None), (1009, false, Some("gap"))]);
    assert!(out.iter().all(|t| t.selected && t.score == Some(1.0)));
    // theta above the score: below_theta; the float32 compare (1.0 >= 1.0 picks)
    let r2 = lwr3::Rule { theta: 1.0000001, ..r };
    out.clear();
    b.on_tx(1020, 9, 1.8e9, &tx(vec![row(0)]), Some(&model), &r2, false, &mut out);
    assert_eq!(out[0].why, Some("below_theta"));
    assert!(lwr3::fires(1.0, 1.0) && !lwr3::fires(0.0099999, 0.010) && lwr3::fires(0.010000000001, 0.010) && lwr3::fires(0.00999999999, 0.010), "float32 >= float32");
}

/// LR1's live checks for a pick (the same order; LWR3's names), the gap as a verdict, one position per token, LR1 stands down
#[test]
fn dip77_live_checks_and_positions() {
    use super::lr1ctl::{live_why, Chk};
    let ok = Chk { launch: Some((true, true)), near: true, open_n: 0, max_inflight: 3, size: 200_000_000, cap: SOL, can_fire: true, max_fills: 30, ..Default::default() };
    assert_eq!(live_why(&ok), None);
    let w = |f: &dyn Fn(&mut Chk)| { let mut c = ok.clone(); f(&mut c); live_why(&c).map(why_name) };
    assert_eq!(w(&|c| c.verdict = Some("gap")), Some("gap"));
    assert_eq!(w(&|c| c.open_on_token = true), Some("open_on_token"), "a position of any arm on the token (T2 / RA / LR1 / LWR3)");
    assert_eq!(w(&|c| c.blocks = Some("reactive_open")), Some("reactive_open"), "the pre-send arms' block");
    assert_eq!(w(&|c| c.blocklisted = true), Some("lwr3_blocklist"));
    assert_eq!(w(&|c| { c.live = true; c.fills = 29; c.inflight = 1; }), Some("lwr3_fills_pending"));
    assert_eq!(w(&|c| c.size = 2 * SOL), Some("lwr3_size_cap"));
    assert_eq!(w(&|c| c.launch = None), Some("no_launch_accounts"));
    assert_eq!(w(&|c| { c.sends = true; c.can_fire = false; }), Some("run_not_live"));
    // the near-leader rule is LR1's only (LWR3: near_on false)
    assert_eq!(w(&|c| { c.near_on = false; c.near = false; }), None);
}

fn pos(probe: bool, id: u64) -> super::LivePos {
    let mint = [0x44u8; 32];
    super::LivePos { mint, launch: arbx::snipe_build::launch_from_target(mint, [0xC1; 32]), dump_sig: "TRIG".into(), dump_slot: 500, dump_idx: 120, t_dump_rx: 1_000_000_000,
        dump_vsol: 0, dump_vtok: 0, score: 0.0, t_fire_ns: 1_002_000_000, buy_sig: "BUY".into(), buy_sig_b: [1; 64], route: "route:jito".into(), leader: "L".into(), client: "C".into(),
        tips: 1000, spend: 200_000_000, min_out: u64::MAX, send_slot: 500, land: None, tokens: 0, sol_in: 0, buy_ok: None, exit: None, sell_land: None, pos: None,
        fired_at: std::time::Instant::now(), vars: Vec::new(), reg: false, lr1: Some(super::Lr1Pos { probe, id, hold: 1, cu: None, logged: false, land: None, mid: None }) }
}

/// the LWR3 id space: an LWR3 buy's records say lwr3 / lwr3probe / lwr3_probe; LR1's are unchanged; its budget gets its landings
#[test]
fn dip77_ids_records_and_budgets() {
    assert!(!is_lw(7) && !is_lw(LW_ID_BASE - 1) && is_lw(LW_ID_BASE + 1));
    let mut l = st(true);
    assert!(is_lw(l.next_id()));
    assert_eq!((pos(true, 7).kind(), pos(false, 7).kind()), (Some("lr1probe"), Some("lr1")), "LR1 unchanged");
    let id = LW_ID_BASE + 5;
    assert_eq!((pos(true, id).kind(), pos(false, id).kind()), (Some("lwr3probe"), Some("lwr3")));
    let r = super::lr1_probe_rec(&pos(true, 7), 7, Some(500), Some(185), None, None, None, "exec");
    assert_eq!((r["ev"].as_str(), r["kind"].as_str()), (Some("lr1_probe"), Some("lr1probe")));
    let r = super::lr1_probe_rec(&pos(true, id), id, Some(500), Some(185), None, None, None, "exec");
    assert_eq!((r["ev"].as_str(), r["kind"].as_str(), r["pos_after_trigger"].as_i64()), (Some("lwr3_probe"), Some("lwr3probe"), Some(65)));
    // its landings into ITS budget (never LR1's)
    put(&mut l, r#"{"lwr3": "log"}"#);
    put(&mut l, r#"{"lwr3": "probe"}"#);
    let mut q = pos(true, id);
    super::lr1_probe_land(&mut q, 500, Some(160), Some(100_000), None, 1_030_000_000, "exec", &super::DipLog(None));
    super::lwr3_resolve(&mut l, &q, q.lr1.unwrap(), Some(500), 365_000, None, &super::DipLog(None));
    assert_eq!((l.p_landed, l.fee_probe, l.p_pos.clone()), (1, 100_000, vec![40]));
    let q = pos(true, id);
    super::lwr3_resolve(&mut l, &q, q.lr1.unwrap(), None, 365_000, None, &super::DipLog(None));
    assert_eq!(l.p_not_landed, 1);
    put(&mut l, r#"{"lwr3": "live"}"#);
    let q = pos(false, id);
    super::lwr3_resolve(&mut l, &q, q.lr1.unwrap(), Some(500), 365_000, None, &super::DipLog(None));
    super::lwr3_fill(&mut l, q.lr1.unwrap(), &q.mint, 500, "exec", &super::DipLog(None));
    assert_eq!((l.failed, l.fee_failed, l.fills), (1, 365_000, 1));
    // the realized hook: an LWR3 mint watched by LWR3 only
    let m = [0x77u8; 32];
    rz_watch(m);
    assert!(!super::lr1ctl::rz_hook(&m, -5, "t"), "not LR1's");
    assert!(rz_hook(&m, -5, "t"));
    assert_eq!(rz_drain(), vec![(m, -5, "t")]);
    // --max-buys: LWR3 fills are taken off like LR1's
    assert!(!super::regctl::max_buys_hit(1, 3, 3) && super::regctl::max_buys_hit(1, 4, 3));
}

// the GOLDEN (every lwr3 key in the control file = the dip63 digest) is in dip77_golden_tests.rs (a child of pslive, beside dip65's)
