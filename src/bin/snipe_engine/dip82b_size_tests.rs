// ===================================================================================================================
// dip82b tests: KESTREL's SIZE BY SCORE ("kestrel_size_table" [[min_score, size_sol], ..]; a child of dip82_kestrel_tests: its Ctx,
// its recorded creates, its state files)
//  * the bands (every edge; below the lowest band = the lowest band; NaN = the lowest), the table's rules (sorted, 1..8 bands, sizes
//    0.01..1 and <= --max-sol; null = absent) and every refusal (aloud, the old table stays)
//  * ABSENT = dip82: the parsed keys, the key object, the flat size at every score, no band field in any record
//  * PROBE end to end at 0.25 / 0.5 / 1.0: the window's spend, the guard (min_out at the create-slot fee) at the pick's own size, the
//    records (kestrel_score / kestrel_try / kestrel_fill / kestrel_realized with the size and band), per-band totals in kestrel_state,
//    the budgets with mixed sizes (the loss cap on the sum; max fills, max open)
//  * THE REAL SENDER (dry): the signed buy bytes at each size
//  * THE GOLDEN with the table set (off + every key + the table; log + the table, KESTREL's records cut) = the dip63 digest
// ===================================================================================================================
use super::*;

const REC: &str = "[[-1.0, 0.25], [0.0, 0.5], [3.0, 1.0]]";

fn table(j: &str, cap: u64) -> Keys {
    let c = ctl_parse(format!(r#"{{"kestrel_size_table": {j}}}"#).as_bytes(), cap).unwrap();
    assert!(c.errs.is_empty(), "{j}: {:?}", c.errs);
    keys_after(&c, &Keys::defaults(cap), cap)
}

#[test]
fn dip82b_size_table_bands_rules_refusals() {
    let k = table(REC, CAP);
    assert_eq!(k.table, Some(vec![(-1.0, 250_000_000), (0.0, 500_000_000), (3.0, 1_000_000_000)]));
    // THE BANDS: the highest band whose min_score <= score; at each edge, just under it; below the lowest band = the lowest band
    for (score, size, i) in [(-1.0, 250_000_000, 0), (-0.000001, 250_000_000, 0), (0.0, 500_000_000, 1), (1.5, 500_000_000, 1), (2.999999, 500_000_000, 1), (3.0, 1_000_000_000, 2),
        (55.0, 1_000_000_000, 2), (-1.000001, 250_000_000, 0), (-40.0, 250_000_000, 0), (f64::NAN, 250_000_000, 0)] {
        let (sz, b) = k.size_for(score);
        let b = b.unwrap();
        assert_eq!((sz, b.i, b.size), (size, i, size), "score {score}");
    }
    assert_eq!(k.size_for(0.0).1.unwrap().label(), "b1 >=0 0.5");
    assert_eq!(k.size_for(-3.0).1.unwrap().json(), serde_json::json!({"i": 0, "min_score": -1.0, "size": 0.25, "label": "b0 >=-1 0.25"}));
    assert_eq!(k.get(kc::K_TABLE), serde_json::json!([[-1.0, 0.25], [0.0, 0.5], [3.0, 1.0]]), "round trip");
    assert_eq!(k.json()[kc::K_TABLE], k.get(kc::K_TABLE));
    assert_eq!(k.table_s().unwrap(), "-1:0.25 0:0.5 3:1");
    // one band; eight bands
    let one = table("[[0, 0.3]]", CAP);
    assert_eq!((one.size_for(-9.0).0, one.size_for(9.0).0), (300_000_000, 300_000_000));
    let eight = table("[[-4,0.01],[-3,0.02],[-2,0.03],[-1,0.04],[0,0.05],[1,0.06],[2,0.07],[3,1]]", CAP);
    assert_eq!((eight.size_for(-2.5).0, eight.size_for(2.0).0, eight.size_for(99.0).0), (20_000_000, 70_000_000, 1_000_000_000));
    // REFUSED aloud, the old table stays (and the flat size is not touched)
    for bad in ["[]", "[[0,0.25],[1,0.5],[2,0.5],[3,0.5],[4,0.5],[5,0.5],[6,0.5],[7,0.5],[8,0.5]]", "[[0,0.25],[-1,0.5]]", "[[0,0.25],[0,0.5]]", "[[0,0.005]]", "[[0,1.5]]",
        "[[0]]", "[[0,0.25,1]]", "[[\"0\",0.25]]", "[[0,\"0.25\"]]", "[[101,0.25]]", "[[-100.5,0.25]]", "[[null,0.25]]", "\"[[0,0.25]]\"", "0.5", "{\"0\": 0.25}"] {
        let c = ctl_parse(format!(r#"{{"kestrel_size_table": {bad}}}"#).as_bytes(), CAP).unwrap_or_else(|e| panic!("{bad}: {e}"));
        assert_eq!(c.errs.len(), 1, "{bad}: one refusal");
        assert_eq!(c.errs[0].0, kc::K_TABLE, "{bad}");
        assert_eq!(c.table, Kv::Bad);
        let k2 = keys_after(&c, &k, CAP);
        assert_eq!((k2.table.clone(), k2.size), (k.table.clone(), k.size), "{bad}: the old value stays");
    }
    // the sizes never above --max-sol (0.5 here): a 1.0 band refused, a 0.5 band taken
    let c = ctl_parse(format!(r#"{{"kestrel_size_table": {REC}}}"#).as_bytes(), 500_000_000).unwrap();
    assert!(c.errs.len() == 1 && c.errs[0].1.contains("--max-sol"), "{:?}", c.errs);
    let c = ctl_parse(br#"{"kestrel_size_table": [[-1, 0.25], [0, 0.5]]}"#, 500_000_000).unwrap();
    assert!(c.errs.is_empty());
    // the table is a known key (not "unknown KESTREL key"); null = absent
    let c = ctl_parse(br#"{"kestrel_size_table": null, "kestrel_size_tables": 1}"#, CAP).unwrap();
    assert_eq!(c.errs.len(), 1);
    assert!(c.errs[0].1.contains("kestrel_size_tables"));
    assert_eq!(c.table, Kv::Absent);
    assert_eq!(keys_after(&c, &k, CAP).table, None, "null / absent = no table (the flat size)");
    // ABSENT = dip82: the parse of dip82's every-key file, the key object, the flat size at every score
    let all = format!("{{\"kestrel\": \"log\", {}}}", super::super::super::dip82_golden_tests::ALL);
    let c = ctl_parse(all.as_bytes(), CAP).unwrap();
    assert!(c.errs.is_empty() && c.table == Kv::Absent && c.vals.len() == kc::KEYS.len());
    let d = keys_after(&c, &Keys::defaults(CAP), CAP);
    assert_eq!(d.table, None);
    let obj = d.json();
    assert_eq!(obj.as_object().unwrap().len(), kc::KEYS.len(), "no kestrel_size_table in the key object while absent");
    assert!(obj.get(kc::K_TABLE).is_none());
    for s in [-100.0, -1.0, 0.0, 3.0, 100.0, f64::NAN] { assert_eq!(d.size_for(s), (d.size, None)); }
    let flat = keys_after(&ctl_parse(br#"{"kestrel_size_sol": 0.4}"#, CAP).unwrap(), &d, CAP);
    assert_eq!(flat.size_for(5.0), (400_000_000, None));
    // the table beside the flat size: the table decides; the table removed (key gone) -> the flat size again
    let both = keys_after(&ctl_parse(format!(r#"{{"kestrel_size_sol": 0.4, "kestrel_size_table": {REC}}}"#).as_bytes(), CAP).unwrap(), &d, CAP);
    assert_eq!((both.size_for(5.0).0, both.size_for(-0.5).0), (1_000_000_000, 250_000_000));
    let gone = keys_after(&ctl_parse(br#"{"kestrel_size_sol": 0.4}"#, CAP).unwrap(), &both, CAP);
    assert_eq!(gone.size_for(5.0), (400_000_000, None));
    // THE BUDGET RANGES the bigger sizes need (dip82's ranges already hold them: no change): loss cap 5, max fills 2000, max open 5, revert fees
    let r = keys_after(&ctl_parse(br#"{"kestrel_loss_cap_sol": 5.0, "kestrel_max_fills": 2000, "kestrel_max_open": 5, "kestrel_revert_fee_budget_sol": 0.5}"#, CAP).unwrap(), &d, CAP);
    assert_eq!((r.loss_cap, r.max_fills, r.max_open, r.revert_fee), (5_000_000_000, 2000, 5, 500_000_000));
    let r = keys_after(&ctl_parse(br#"{"kestrel_loss_cap_sol": 1.5, "kestrel_max_fills": 400, "kestrel_max_open": 3}"#, CAP).unwrap(), &d, CAP);
    assert_eq!((r.loss_cap, r.max_fills, r.max_open), (1_500_000_000, 400, 3));
    // THE STOPS with mixed sizes: the loss cap on the realized SUM (0.25 + 0.5 + 1.0 picks)
    let mut sk = Keys::defaults(CAP); sk.loss_cap = 1_500_000_000;
    let sum = |v: &[i64]| StopIn { fills: v.len() as u64, realized: v.iter().sum(), realized_n: v.len() as u64, revert_fee: 0, buy_secs: 0.0 };
    assert_eq!(kc::stop_why(Mode::Probe, &sum(&[-200_000_000, -400_000_000, -899_999_999]), &sk), None, "1.499999 lost < 1.5");
    assert_eq!(kc::stop_why(Mode::Probe, &sum(&[-200_000_000, -400_000_000, -900_000_000]), &sk).unwrap().0, "loss_cap");
    assert_eq!(kc::stop_why(Mode::Probe, &sum(&[-200_000_000, 900_000_000, -1_000_000_000]), &sk), None, "a 1.0 win counts against the losses");
}

#[test]
fn dip82b_guard_at_each_size() {
    // the guard (pump's exact-in at the create-slot fee, x (1 - tol)) at the pick's own size: the same function as dip82's, its size
    let rs = recorded();
    let r = rs.iter().find(|r| kl_known(&r.tx)).unwrap();
    let l = snipe::detect_launch(&r.tx).unwrap();
    let legs = arbx::kestrel::live::create_legs_fee(&r.tx, &l).unwrap();
    let bundle = [(true, 2 * S, 0u64)];
    let mut last = 0;
    for size in [250_000_000u64, 500_000_000, 1_000_000_000] {
        let (vq, exp, mo) = kc::guard(Some(&legs), l.dev_buy_lamports, &bundle, 225, size, 0.01).unwrap();
        assert_eq!(Some((vq, exp, mo)), arbx::kestrel::live::kestrel_guard(&legs, &bundle, 225, size, 0.01), "the lib's guard at {size}");
        // (dip82's test checks this guard by hand; here: the size is the pick's own and the 2.25% fee costs tokens at every size)
        assert_eq!(mo, ((exp as f64) * 0.99).floor() as u64, "{size}: min_out = expected x (1 - tol)");
        let (_, e125, _) = kc::guard(Some(&legs), l.dev_buy_lamports, &bundle, 125, size, 0.01).unwrap();
        assert!(e125 > exp, "{size}: the 2.25% create-slot fee gives fewer tokens than 1.25%");
        let _ = vq;
        assert!(mo > last, "a bigger size = more tokens out");
        last = mo;
    }
}

/// the recorded creates with readable legs on vanilla launches (as dip82's probe test)
fn vanilla(rs: &[Rc]) -> Vec<&Rc> { rs.iter().filter(|r| psrearm::launch_refusal(snipe::detect_launch(&r.tx).as_ref(), false).is_none() && kl_known(&r.tx)).collect() }

#[test]
fn dip82b_probe_sizes_by_score_records_budgets() {
    let _t = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rs = recorded();
    let st = state_file("sizes", &KState::new(), 10, 482_000_000);
    let v = vanilla(&rs);
    let mut c = Ctx::new(&[]);
    let budgets = r#""kestrel_max_open": 5, "kestrel_max_fills": 2000, "kestrel_loss_cap_sol": 0.6, "kestrel_revert_fee_budget_sol": 0.5"#;
    c.keys(&on_keys("log", &st, budgets));
    // ABSENT in log: no band anywhere (dip82's records)
    let pick = |c: &mut Ctx, slot: u64, tx: &arbx::tx::Tx| c.create_then(slot, tx, &[shred(slot, 1, &buy_tx([0x42; 32], [0x43; 32], S))]);
    pick(&mut c, v[0].slot, &v[0].tx);
    let s = c.last("kestrel_score");
    assert!(s["decision"] == "would_buy" && s.get("size_band").is_none() && s.get("size").is_none(), "{s}");
    assert!(c.state().get("by_size").is_none(), "no by_size without a table");
    // the table in log: the would-buy is sized and banded
    c.keys(&on_keys("log", &st, &format!("{budgets}, \"kestrel_size_table\": {REC}")));
    let lm = c.last("presend_live_ledger_mode");
    assert_eq!(lm["dip82"]["kestrel"]["kestrel_size_table"], serde_json::json!([[-1.0, 0.25], [0.0, 0.5], [3.0, 1.0]]), "{lm}");
    pick(&mut c, v[1].slot, &v[1].tx);
    let s = c.last("kestrel_score");
    let (sz, b) = c.p.kes.k.size_for(s["score"].as_f64().unwrap());
    assert!(s["decision"] == "would_buy" && s["size"].as_f64() == Some(sz as f64 / 1e9) && s["size_band"]["i"] == b.unwrap().i, "{s}");
    // PROBE: three picks, the table set before each so that the pick falls in band 0 / 1 / 2 (the model's score is what it is)
    c.keys(&on_keys("probe", &st, &format!("{budgets}, \"kestrel_size_table\": {REC}")));
    assert_eq!(c.p.kes.mode, Mode::Probe);
    assert!(c.lines.iter().any(|l| l.contains("sizes by score [-1:0.25 0:0.5 3:1]")), "the mode line names the table");
    let tables = ["[[-100, 0.25], [100, 1.0]]", "[[-100, 0.25], [-99.5, 0.5], [100, 1.0]]", "[[-100, 0.25], [-99.5, 0.5], [-99, 1.0]]"];
    let sizes = [250_000_000u64, 500_000_000, 1_000_000_000];
    let mut ws: Vec<(u64, Pk, u64, u64)> = Vec::new();
    let s0 = v[2].slot;
    for (j, r) in v[2..5].iter().enumerate() {
        c.keys(&on_keys("probe", &st, &format!("{budgets}, \"kestrel_size_table\": {}", tables[j])));
        assert_eq!(c.p.kes.mode, Mode::Probe, "a table change does not stop probe");
        pick(&mut c, s0, &r.tx);
        let s = c.last("kestrel_score");
        assert!(s["decision"] == "buy" && s["size_band"]["i"] == j && s["size"].as_f64() == Some(sizes[j] as f64 / 1e9), "pick {j}: {s}");
        let w = s["w"].as_u64().unwrap();
        // THE WINDOW'S SPEND and THE GUARD at the pick's own size
        let spend = c.p.sh.wins.lock().unwrap().iter().find(|x| x.id == w).map(|x| x.spend);
        assert_eq!(spend, Some(sizes[j]), "the window spends the band's size");
        let l = snipe::detect_launch(&r.tx).unwrap();
        let legs = arbx::kestrel::live::create_legs_fee(&r.tx, &l).unwrap();
        let g = kc::guard(Some(&legs), l.dev_buy_lamports, &[], 225, sizes[j], 0.01).unwrap();
        let kw = c.p.sh.kes.get(w).unwrap();
        assert_eq!((kw.min_out, s["guard"]["min_out"].as_u64().unwrap()), (g.2, g.2), "pick {j}: min_out = the guard at {} SOL", sizes[j] as f64 / 1e9);
        let g25 = kc::guard(Some(&legs), l.dev_buy_lamports, &[], 225, 250_000_000, 0.01).unwrap();
        assert!(j == 0 || g.2 > g25.2, "a bigger size has its own (bigger) min_out");
        assert!(c.lines.iter().any(|x| x.contains(&format!("KESTREL BUY w{w} ")) && x.contains(&format!("(band b{j} "))));
        ws.push((w, r.mint, s0, sizes[j]));
    }
    assert_eq!(c.p.kes.lw.len(), 3, "three windows at max open 5");
    // a try each (reverted for the first: its fee in KESTREL's budget), then THE FILLS at each size
    let mk_att = |w: u64, sig: [u8; 64], slot: u64, mint: Pk, min_out: u64, spend: u64| Att { sp: None, w, n: 1, mint, sig, tag: pl::PS_TAG | (0x8200_0000 + sig[0] as u64), path: "helius-ps".into(),
        client: "JitoLabs".into(), slot, deadline: slot + 1, lim: 0.0, min_out, p_sign: 1e-8, sign_pos: (slot, 0, 0), t_send: 0, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
        tip: 100_000, wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { probe: None, ab: 0, spend, fr: 0.0225, sv: 31 * S, st: 1_000_000_000_000_000, min: min_out },
        rf: None, rg: None, rv7: None };
    let (w0, m0, s0, z0) = ws[0];
    let sig_r = { let mut s = [0x91u8; 64]; s[1] = 9; s };
    c.atx.send(mk_att(w0, sig_r, s0, m0, c.p.sh.kes.get(w0).unwrap().min_out, z0)).unwrap();
    let mut e = vec![8, 0, 0, 0, 5, 25, 0, 0, 0]; e.extend(6042u32.to_le_bytes());
    arbx::feeds::own_fail_note(&sig_r, Some(&USER[..]), s0, 40, 105_000, &e);
    c.arrive(&arbx::feeds::Arrival { feed: 0, slot: s0, t_rx: 0, t_decoded: 0, executed: Some(false), tx: arbx::tx::Tx { sig: sig_r, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None });
    let t = c.last("kestrel_try");
    assert!(t["res"] == "6042" && t["size"] == 0.25 && t["size_band"]["i"] == 0, "kestrel_try carries the size and band: {t}");
    for (j, &(w, mint, slot, size)) in ws.iter().enumerate() {
        let sig = { let mut s = [0xA0u8 + j as u8; 64]; s[1] = 3; s };
        let kw = c.p.sh.kes.get(w).unwrap();
        c.atx.send(mk_att(w, sig, slot, mint, kw.min_out, size)).unwrap();
        let ev = arbx::dip::TradeEvent { mint, sol: size, tok: kw.min_out + 1, buy: true, user: USER, vsol: 31 * S + size, vtok: 1_000_000_000_000_000, fbps: 95, cbps: 30 };
        let x = arbx::feeds::ExecInfo { index: 4, fee: 5_000, ok: true, trades: vec![ev], creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot: slot + 1, t_rx: 0, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None,
            exec: Some(Arc::new(x.clone())) };
        c.exec(&a, &x);
        let f = c.last("kestrel_fill");
        assert!(f["w"] == w && f["size"].as_f64() == Some(size as f64 / 1e9) && f["spend"].as_f64() == Some(size as f64 / 1e9) && f["size_band"]["i"] == j, "fill {j}: {f}");
        let t = c.last("kestrel_try");
        assert!(t["res"] == "ok" && t["size_band"]["i"] == j, "{t}");
    }
    assert_eq!(c.p.kes.n.fills, 3);
    // REALIZED with mixed sizes: -0.2 on the 0.25 fill, +0.3 on the 0.5 one (not stopped: -0.2 + 0.3 > -0.6), then -0.75 on the 1.0 one
    // -> the sum -0.65 <= -0.6: the loss cap stops KESTREL (the sum of every size's result)
    for (k, pnl) in [(0usize, -200_000_000i64), (1, 300_000_000)] {
        c.p.kes.rz_tx.send((ws[k].0, pnl)).unwrap();
        c.p.tick(ws[2].2 + 2, None); c.drain();
        let rz = c.last("kestrel_realized");
        assert!(rz["w"] == ws[k].0 && rz["size_band"]["i"] == k && rz["band_total"]["n"] == 1 && rz["band_total"]["realized"].as_f64() == Some(pnl as f64 / 1e9), "{rz}");
        assert_eq!(c.p.kes.mode, Mode::Probe, "no stop yet");
    }
    c.p.kes.rz_tx.send((ws[2].0, -750_000_000)).unwrap();
    c.p.tick(ws[2].2 + 3, None); c.drain();
    let stop = c.last("kestrel_stop");
    assert!(stop["why"] == "loss_cap" && (stop["realized"].as_f64().unwrap() + 0.65).abs() < 1e-9, "{stop}");
    assert_eq!(stop["limits"][kc::K_TABLE], serde_json::json!([[-100.0, 0.25], [-99.5, 0.5], [-99.0, 1.0]]), "the stop names the table in force");
    assert_eq!((c.p.kes.mode, c.p.kes.m.held), (Mode::Log, Some("loss_cap")));
    // PER-SIZE totals in kestrel_state: buys, fills, wins, realized per band (the label = index, min score, size of the table AT THE PICK)
    let sj = c.state();
    let by = sj["by_size"].as_object().unwrap_or_else(|| panic!("{sj}"));
    let row = |label: &str| by.get(label).unwrap_or_else(|| panic!("{label} in {by:?}")).clone();
    let (a, b, d) = (row("b0 >=-100 0.25"), row("b1 >=-99.5 0.5"), row("b2 >=-99 1"));
    assert!(a["fills"] == 1 && a["wins"] == 0 && a["realized"].as_f64() == Some(-0.2) && a["buys"] == 1, "{a}");
    assert!(b["fills"] == 1 && b["wins"] == 1 && b["realized"].as_f64() == Some(0.3) && b["size"] == 0.5, "{b}");
    assert!(d["fills"] == 1 && d["wins"] == 0 && d["realized"].as_f64() == Some(-0.75) && d["size"] == 1.0, "{d}");
    let fin = c.p.finish(ws[2].2 + 60, None);
    assert!(fin["dip82_kestrel"]["by_size"].is_object() && fin["dip82_kestrel"]["fills"] == 3, "run_end has the per-size totals: {}", fin["dip82_kestrel"]);
}

/// THE REAL SENDER THREAD (dry): a KESTREL window at each size -> the signed buy = its spend and its guard's min tokens out
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip82b_sender_bytes_at_each_size() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const SLOT: u64 = 82_100_000_000;
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![toml_of("name = \"flashblock-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"),
                   toml_of("name = \"speedlanding-ps\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t82b\"\ntip_lamports = 1000000\n")];
    let paths = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0;
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 400; cfg.path_max_per_sec = 200;
    let key = SigningKey::from_bytes(&[0x83; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(200.0, 50) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5B; 32], Instant::now(), 1_000));
    lat::test_book(SLOT, Some(&["JitoLabs"; 30]));
    *ps82_kestrel::test_raw::KEEP.lock().unwrap() = Some(Vec::new());
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    let mut k = Keys::defaults(CAP); k.max_open = 5;
    sh.kes.set_keys(ps82_kestrel::SKeys::of(&k, Mode::Probe));
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let sizes = [(1u64, 250_000_000u64, 7_000_000_000_000u64), (2, 500_000_000, 13_000_000_000_000), (3, 1_000_000_000, 24_000_000_000_000)];
    let mut launch = None;
    for (id, spend, min_out) in sizes {
        sh.kes.put(id, ps82_kestrel::KW { lo: SLOT, hi: SLOT + 1, min_out, tries: 2, seq: id });
        let mut w = gold::gold_win(id, false, None, 0);
        let now = arbx::fast::mono_ns();
        w.st_ns = now; w.en_slot = SLOT + 1; w.spend = spend; w.pace = pl::Pace::new(now, 8, 400_000_000);
        launch = Some(w.launch.clone());
        sh.wins.lock().unwrap().push(w);
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(300) { std::thread::sleep(Duration::from_millis(2)); }
    sh.wins.lock().unwrap().clear();
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    lat::test_book(0, None);
    let raws = ps82_kestrel::test_raw::KEEP.lock().unwrap().take().unwrap();
    let recs: Vec<serde_json::Value> = orx.try_iter().filter_map(|o| o.rec()).collect();
    let launch = launch.unwrap();
    for (id, spend, min_out) in sizes {
        let v: Vec<&serde_json::Value> = recs.iter().filter(|r| r["kind"] == "kestrel" && r["w"] == id).collect();
        assert_eq!(v.len(), 2, "window {id}: 2 tries");
        assert!(v.iter().all(|r| r["spend"] == spend && r["min_out"] == min_out), "{v:?}");
        let mine: Vec<_> = raws.iter().filter(|x| x.0 == id).collect();
        assert_eq!(mine.len(), 2);
        for (_, _, raw) in mine {
            let (tx, _) = arbx::tx::parse_wire(raw).unwrap();
            let buy = tx.ixs.iter().find(|ix| tx.keys.get(ix.program as usize) == Some(&*snipe::PUMP)).unwrap();
            assert_eq!(buy.data, snipe_build::buy_ix(user, &launch, spend, min_out, true).data, "window {id}: the signed buy = {spend} lamports in, {min_out} tokens out at least");
            let lh = tx.ixs.iter().find(|ix| tx.keys.get(ix.program as usize) == Some(&*arbx::kestrel::live::LIGHTHOUSE)).unwrap();
            assert_eq!(u64::from_le_bytes(lh.data[3..11].try_into().unwrap()), SLOT + 1);
        }
    }
    eprintln!("dip82b sender: {} KESTREL tries at 0.25 / 0.5 / 1.0 SOL, bytes checked", raws.len());
}

/// THE GOLDEN with the table: "kestrel": "off" + every dip82 key + kestrel_size_table = the dip63 digest; log / probe (held) + the
/// table = the same once KESTREL's own records / lines are cut (the table changes nothing outside KESTREL)
#[test]
fn dip82b_golden_size_table_off_log_held() {
    use super::super::super::dip65_tests::{golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
    use super::super::super::dip82_golden_tests::{cut, ALL};
    let _t = TAP_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = super::super::super::ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |extra: &str| { let mut c = CTL_R124ISH.trim_end().trim_end_matches('}').to_string(); c.push_str(", "); c.push_str(extra); c.push('}'); c };
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "every kestrel key absent");
    let p = golden_ra_lines(&with(&format!(r#""kestrel": "off", {ALL}, "kestrel_size_table": {REC}"#))).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip82b golden, kestrel off + every key + the table: {n} lines, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA);
    for mode in ["log", "probe"] {
        let p = golden_ra_lines(&with(&format!(r#""kestrel": "{mode}", {ALL}, "kestrel_size_table": {REC}"#))).unwrap();
        let (ps, own) = cut(&p, false);
        let (d, n, ..) = ra_digest(&ps);
        eprintln!("dip82b golden, kestrel {mode} + the table: {n} lines after the cut ({own} out), sha256 {d}");
        assert!(own >= 2);
        assert_eq!(d, DIP63_GOLDEN_RA, "{mode} + the table must not change any other record");
    }
    arbx::dip::uri_tap(false);
}
