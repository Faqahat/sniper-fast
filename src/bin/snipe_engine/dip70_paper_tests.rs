// =====================================================================================================================
// dip70 PAPER tests: the keys, the no-op golden ("paper" off = dip69 = DIP63_GOLDEN_RA; "paper" on = the same digest once paper's own
// records / lines / run_end part are cut out), paper running on the golden's windows, the dry sender never touching the sender's counts
// =====================================================================================================================
use super::*;
use super::super::dip65_tests::{golden_ra_lines, ra_digest, cut_key, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::TradeEvent;

static PAPER_TESTS: Mutex<()> = Mutex::new(());

/// the frozen LM-v2 (testdata/dip70/paper_model_v2.json; sha256 e3b351de..fb661b6684)
fn model_path() -> String { format!("{}/testdata/dip70/paper_model_v2.json", env!("CARGO_MANIFEST_DIR")) }

#[test]
fn dip70_paper_ctl_parse() {
    let c = ps70_paper::ctl_parse(br#"{"size_rearm": 0.29}"#).unwrap();
    assert_eq!((c.mode.is_none(), c.model.is_none(), c.any), (true, true, false), "no paper key: nothing");
    let c = ps70_paper::ctl_parse(br#"{"paper": "on", "paper_model": " /x/m.json "}"#).unwrap();
    assert_eq!(c.mode, Some(Ok(true)));
    assert_eq!(c.model, Some(Ok("/x/m.json".to_string())));
    let c = ps70_paper::ctl_parse(br#"{"paper": "live", "paper_model": 3}"#).unwrap();
    assert!(matches!(c.mode, Some(Err(_))) && matches!(c.model, Some(Err(_))), "refused values");
    assert!(ps70_paper::ctl_parse(b"[1]").is_err());
    assert!(ps70_paper::wanted("presend_attempt") && ps70_paper::wanted("presend_live_predl7_arm") && ps70_paper::wanted("presend_live_hm1_result"));
    assert!(!ps70_paper::wanted("paper_window") && !ps70_paper::wanted("presend_live_skip"), "paper never reads its own records");
    let m = arbx::paper_model::Model::load(&model_path()).unwrap();
    assert_eq!(m.sha256, "e3b351de2cad634dc19e5c24cfc5a3a30939c7d2d4ba0155ffe7eafb661b6684", "the frozen LM-v2");
}

/// the strip: paper's own records, the run_end part, its lines
fn strip(p: &[(u8, Vec<String>)]) -> (Vec<(u8, Vec<String>)>, usize, usize, usize) {
    let (mut n_rec, mut n_win, mut n_model) = (0usize, 0usize, 0usize);
    let out = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            let ev = v["ev"].as_str().unwrap_or("");
            if ev.starts_with("paper_") { n_rec += 1; if ev == "paper_window" { n_win += 1; } if ev == "paper_model" && v["ok"] == true { n_model += 1; } return None; }
            Some(l.clone())
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", cut_key(j, "dip70_paper").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && (l.contains("PAPER status:") || l.contains("PAPER DRIFT:") || l.starts_with("L   PAPER")) {
            None
        } else { Some(l.clone()) }
    }).collect())).collect();
    (out, n_rec, n_win, n_model)
}

/// GOLDEN: "paper" absent / "off" = dip69 = DIP63_GOLDEN_RA byte for byte; "paper" on = the same digest once paper's own records, its run_end
/// part and its lines are cut out (paper reads copies: no decision, send, size, filter or budget changed), and paper did run (its model
/// loaded, windows settled)
#[test]
fn dip70_golden_paper_off_and_on() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = PAPER_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""paper": "off""#)).expect("testdata/presend_parity.json");
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip70 golden, paper off: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"paper\": \"off\" must be dip69 byte for byte");
    let p = golden_ra_lines(&with(&format!(r#""paper": "on", "paper_model": "{}""#, model_path()))).unwrap();
    let (ps, n_rec, n_win, n_model) = strip(&p);
    let (d2, n2, ..) = ra_digest(&ps);
    eprintln!("dip70 golden, paper on: {n2} lines after the strip ({n_rec} paper records out: {n_win} paper_window, model loaded {n_model}x), sha256 {d2}");
    assert!(n_model >= 2, "the model loaded in both passes");
    assert!(n_win > 0, "paper settled windows on the golden's tapes");
    assert_eq!(d2, DIP63_GOLDEN_RA, "paper on must not change any other record, line, command or total");
}

/// THE DRY SENDER NEVER SENDS: a log arm's would-window (a BT1 window record) with paper on -> its paper_window from the dry sender
/// (mode log, src dry_sender, its tries = its schedule: 5 per armed slot); the engine's sender counts, its registered attempts and its
/// chain work stay empty, no presend_attempt record is written
#[test]
fn dip70_paper_dry_sender_never_sends() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = PAPER_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let ctl = std::env::temp_dir().join(format!("dip70_ctl_{}.json", std::process::id()));
    std::fs::write(&ctl, format!(r#"{{"paper": "on", "paper_model": "{}"}}"#, model_path())).unwrap();
    let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.85",
        "--presend-live-wh-loss", "2:0.207", "--presend-live-wh-loss-mode", "sum", "--presend-live-ledger-control", &ctl.display().to_string()].iter().map(|s| s.to_string()).collect();
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params { whale_pct: 101.0, ..Default::default() }, true, 1_000_000_000).unwrap().unwrap();
    let (mut p, _atx, orx) = PsLive::for_test(cfg, [0x5Au8; 32]);
    assert!(p.pp70.on(), "paper on from the control file");
    let mint: Pk = [0x31; 32];
    let launch = |m: &Pk| -> Option<Launch> { Some(snipe_build::launch_from_target(*m, *m)) };
    let (mut vs, mut vt) = (40_000_000_000u64, 800_000_000_000_000u64);
    for s in 1000u64..1012 {
        for (j, i) in [100u64, 400, 800].iter().enumerate() {
            // a seller pushes the curve down in slot 1004 (the window's slots 1003-1004 with a 0.94 limit at the curve then: a crossing)
            let buy = !(s == 1004 && j == 1);
            let (sol, tok) = if buy { (200_000_000u64, vt - (vs as u128 * vt as u128 / (vs as u128 + 200_000_000)) as u64) } else { (0u64, 60_000_000_000_000u64) };
            if buy { vs += sol; vt -= tok; } else { let so = (vs as u128 * tok as u128 / (vt as u128 + tok as u128)) as u64; vs -= so; vt += tok; }
            let ev = TradeEvent { mint, sol: if buy { sol } else { 1 }, tok, buy, user: [0x44 + j as u8; 32], vsol: vs, vtok: vt, fbps: 95, cbps: 30 };
            let x = arbx::feeds::ExecInfo { index: *i, fee: 5_000, ok: true, trades: vec![ev], creates: Vec::new(), mayhem: false };
            let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&s.to_be_bytes()); sig[8] = j as u8;
            let ar = arbx::feeds::Arrival { feed: 0, slot: s, t_rx: s * 400_000_000 + i * 300_000, t_decoded: s * 400_000_000 + i * 300_000, executed: Some(true),
                tx: arbx::tx::Tx { sig, keys: vec![[0xC1; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
            p.on_exec(&ar, &x, s, launch, &|_| false, None);
        }
        if s == 1002 {
            // BT1's would-window record (log mode: "skip" null = it would have armed): slots 1003-1004, 5 tries per slot, the vSOL ceiling
            p.rec(serde_json::json!({"ev": "presend_live_bt_win", "kind": "bt1", "mint": b58(&mint), "first_slot": 1003, "last_slot": 1004, "lim_vsol": vs, "tries": 5,
                "spend": 200_000_000u64, "skip": null, "mode": {"bt1": "log"}}));
        }
        p.tick(s, None);
    }
    let fin = p.finish(1200, None);
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let w: Vec<&serde_json::Value> = recs.iter().filter(|r| r["ev"] == "paper_window").collect();
    let _ = std::fs::remove_file(&ctl);
    assert_eq!(w.len(), 1, "one would-window settled: {recs:?}");
    assert_eq!((w[0]["arm"].as_str(), w[0]["mode"].as_str(), w[0]["src"].as_str()), (Some("bt1"), Some("log"), Some("dry_sender")));
    assert_eq!(w[0]["tries"], 10, "5 tries x 2 armed slots");
    assert!(w[0]["f"].as_f64().unwrap() > 0.0, "the window crossed its limit: some paths fill: {}", w[0]);
    assert_eq!(w[0]["landing"].as_str(), Some("borrowed:*|*|*"), "LM-v2 has no BT1 landing of its own");
    // nothing reached the engine's send path
    assert_eq!((p.sh.sent.load(Ordering::Relaxed), p.sh.dry.load(Ordering::Relaxed), p.sh.seq.load(Ordering::Relaxed)), (0, 0, 0), "no try built or sent");
    assert!(p.atts.is_empty() && p.wins.is_empty(), "no attempt registered, no engine window");
    assert!(!recs.iter().any(|r| r["ev"] == "presend_attempt"), "no presend_attempt record");
    assert!(p.take_cmds().iter().all(|c| !matches!(c, Cmd::Sell { .. } | Cmd::Close { .. })), "no chain work");
    assert!(fin["dip70_paper"]["arms"].as_array().unwrap().iter().any(|a| a["kind"] == "bt1" && a["mode"] == "log"), "the common status lists BT1: {}", fin["dip70_paper"]);
}
