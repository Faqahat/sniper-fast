// ===================================================================================================================
// dip59 tests: the BT entry limit per kind (--presend-live-bt1-limit / -bt2-limit, hot keys "bt1_limit" / "bt2_limit"; src/bt.rs
// takes a window's limit at the arm). A child of dip57_tests (its helpers: Ctx, Tk, the flags).
//   the flags and their ranges; the hot keys' parse (and the other control readers take them); the try's min_out at 0.95; the
//   rule's dump detection at 0.95 and the dual paper (the reference 0.96's cells against a 0.96 run of the same tape); the hot keys
//   on the probe and the live records; at 0.96 everything is dip58's (the golden passes, the probe's records)
// ===================================================================================================================
use super::*;

const L95: f64 = 0.95;

// ---------------------------------------------------------------------------------------------------------------- flags / keys

#[test]
fn dip59_flags() {
    let bt = |extra: &[&str]| cfg(&log_flags("d59flags", extra)).map(|c| c.unwrap().bt);
    let c = bt(&[]).unwrap();
    assert_eq!((c.lim, c.lim_set(), c.json().get("limits").is_none()), ([0.96, 0.96], false, true), "default = dip58: the start record carries no limits");
    let c = bt(&["--presend-live-bt1-limit", "0.95", "--presend-live-bt2-limit", "0.93"]).unwrap();
    assert_eq!((c.lim, c.lim_set()), ([0.95, 0.93], true));
    assert_eq!((c.json()["limits"]["bt1"].as_f64(), c.json()["limits"]["bt2"].as_f64()), (Some(0.95), Some(0.93)));
    assert!((c.json()["limits"]["drop_price_bt1"].as_f64().unwrap() - 0.0975).abs() < 1e-12);
    // 0.96 given explicitly: the same as not given
    let c = bt(&["--presend-live-bt1-limit", "0.96", "--presend-live-bt2-limit", "0.96"]).unwrap();
    assert_eq!((c.lim, c.lim_set()), ([0.96, 0.96], false));
    assert_eq!(bt(&["--presend-live-bt2-limit", "0.85"]).unwrap().lim, [0.96, 0.85]);
    assert_eq!(bt(&["--presend-live-bt1-limit", "0.99"]).unwrap().lim, [0.99, 0.96]);
    for v in ["0.84", "0.991", "1", "0", "-0.95", "x", "nan", "inf"] { assert!(bt(&["--presend-live-bt1-limit", v]).is_err(), "{v} must be refused"); }
    assert!(bt(&["--presend-live-bt2-limit", "0.5"]).unwrap_err().to_string().contains("0.85 .. 0.99"));
    // no value; no BT kind on
    assert!(cfg(&log_flags("d59flags2", &["--presend-live-bt2-limit"])).is_err());
    assert!(cfg(&["--presend-live-bt1-limit", "0.95"]).unwrap_err().to_string().contains("needs --presend-live-bt1 on or --presend-live-bt2 on"));
    let no_live: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live-bt2-limit", "0.95"].iter().map(|s| s.to_string()).collect();
    assert!(Cfg::from_argv(&no_live, &arbx::presend::Params::default(), true, S).unwrap_err().to_string().contains("needs --presend-live"));
    // known to the start-up flag check
    let f = toy("d59known");
    assert!(check_flags(&args(&["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", &f, "--presend-live-bt1-limit", "0.95", "--presend-live-bt2-limit", "0.95"])).is_ok());
    for f in D59FLAGS { assert!(src_flags("\"").contains(f), "{f} unknown to check_flags"); }
}

#[test]
fn dip59_hot_key_parse() {
    let p = |b: &[u8]| ctl_parse(b, S, 80);
    let c = p(br#"{"bt1_limit": 0.95, "bt2_limit": 0.9}"#).unwrap();
    assert_eq!((c.lim, c.errs.len(), c.mode, c.cut), ([Kv::Val(0.95), Kv::Val(0.9)], 0, [Kv::Absent; 2], Kv::Absent));
    assert_eq!(p(br#"{"bt2_limit": 0.96, "bt1_limit": null}"#).unwrap().lim, [Kv::Absent, Kv::Val(0.96)]);
    let c = p(br#"{"bt1_limit": 0.5, "bt2_limit": "0.95", "bt_k": 5}"#).unwrap();
    assert_eq!((c.lim, c.kv[1], c.errs.len()), ([Kv::Bad, Kv::Bad], Kv::Val(5), 2));
    assert!(c.errs.iter().any(|e| e.0 == "bt1_limit" && e.1.contains("0.85 .. 0.99")), "{:?}", c.errs);
    for bad in [br#"{"bt1_limit": 1.0}"#.as_slice(), br#"{"bt1_limit": 0.849}"#, br#"{"bt1_limit": true}"#, br#"{"bt1_limit": -0.95}"#] { assert_eq!(p(bad).unwrap().lim[0], Kv::Bad); }
    // dip57's keys alone: the limits absent
    assert_eq!(p(br#"{"bt2": "live", "bt_cut": 0.02}"#).unwrap().lim, [Kv::Absent; 2]);
    // the other readers of the same control file take the keys without an error
    let k = br#"{"bt1_limit": 0.95, "bt2_limit": 0.95, "bt2": "live"}"#;
    assert!(psctl47::ctl47_parse(k).is_ok() && ps53_mh1::ctl_parse(k) == Ok(None) && ps56_wf1::ctl_parse(k) == Ok(None) && ps55_mh1::ctl_parse(k, S, 20).unwrap().errs.is_empty()
        && ps52_predl7::ctl_parse(k) == Ok(None) && ps58_pd7grp::ctl_parse(k) == Ok(None));
}

// ---------------------------------------------------------------------------------------------------------------- the try's limit

#[test]
fn dip59_min_out_at_095() {
    assert_eq!(b1::drop_of(0.96), b1::DROP_PRICE, "0.96 = dip58's constant exactly");
    assert_eq!(b1::curve_of(0.96), 1.0 - b1::DROP_CURVE);
    assert_eq!(1.0 - b1::DROP_CURVE, 0.96, "dip58's two spellings of 0.96 are the same number");
    assert!((b1::drop_of(L95) - 0.0975).abs() < 1e-15 && b1::curve_of(L95) == L95);
    // the worked example of bt.rs (45 SOL, 715.33M tokens) at 0.95: the level is 0.95 x the close; more tokens than at 0.96
    let (v, t) = (45_000_000_000u64, 715_333_333_333_333u64);
    let a96 = pl::limit_min_out(v, t, 350_000_000, b1::FEE, b1::drop_of(0.96)).unwrap();
    let a95 = pl::limit_min_out(v, t, 350_000_000, b1::FEE, b1::drop_of(L95)).unwrap();
    assert_eq!((a96.0, a96.2), (5_915_142_007_509, 43_200_000_000), "0.96 unchanged");
    assert!(a95.2.abs_diff(42_750_000_000) <= 1, "level {}", a95.2);
    // the tokens out at the 0.95 level, by hand: x = spend / (1 + fee); q = floor(T_L x / (V_L + x)), V_L = 0.95 V, T_L = V T / V_L
    let (vl, x) = (v as f64 * 0.95, 350_000_000f64 / (1.0 + b1::FEE));
    let q = ((v as f64 * t as f64 / vl) * x / (vl + x)).floor() as u64;
    assert!(a95.0.abs_diff(q) <= 1 && a95.0 > a96.0, "min_out {} vs {q} (0.96: {})", a95.0, a96.0);
    // the sender's decision with a 0.95 window
    let sh = Arc::new(BtSh::new(&BtCfg { on: [true, true], allow: true, ..BtCfg::off() }));
    sh.live[1].store(true, Ordering::Relaxed); sh.exec_slot.store(11, Ordering::Relaxed);
    let bw = |drop: f64| BtW { kind: 1, s: 10, lo: 11, hi: 12, rf: (v, t), fr: b1::FEE, size: 350_000_000, drop, prio: (true, 0), sh: sh.clone() };
    assert_eq!(att_plan(&bw(b1::drop_of(L95)), 11, 0), Ok((350_000_000, a95.0, a95.1, a95.2)));
    assert_eq!(att_plan(&bw(b1::DROP_PRICE), 11, 0), Ok((350_000_000, a96.0, a96.1, a96.2)));
}

// ---------------------------------------------------------------------------------------------------------------- the rule (Core)

/// one tree: score 0.02 when nb2 <= 7.5 (both rules arm the 6-buy close), else -0.02
fn core_at(lim: [f64; 2]) -> b1::Core {
    let model = b1::Model::from_parts(&serde_json::json!(b1::NAMES[..14]), &serde_json::json!({"base": 0.0, "trees": [{"f": [8, -1, -1], "t": [7.5, 0.0, 0.0], "l": [1, 0, 0], "r": [2, 0, 0], "v": [0.0, 0.02, -0.02]}]})).unwrap();
    let mut c = b1::Core::new(b1::P::V1, b1::Bt1::V1, Some(model));
    c.set_lim(lim, false);
    c
}

/// the token: a busy close at 35 SOL (slot 1001), then in 1002 a small buy and the `sells` (SOL each), a buy back; the clocks to
/// the paper records. -> (every record, the tape from the first sell on as the paper replays it)
fn run_core(c: &mut b1::Core, sells: &[u64]) -> (Vec<serde_json::Value>, Vec<b1::Ev>) {
    let mint = [9u8; 32];
    c.create(mint, 1000);
    let (mut v, mut idx) = (30 * S, 0u32);
    let mut tape = Vec::new();
    let mut tr = |c: &mut b1::Core, slot: u64, buy: bool, sol: u64, user: u8, keep: bool| {
        v = if buy { v + sol } else { v - sol };
        idx += 1;
        let t = b1::Tr { slot, idx, k: 0, mint, user: [user; 32], buy, sol, tok: sol * 30_000, vsol: v, vtok: (b1::K_STD / v as f64) as u64, bt: 1_795_000_000, fr: b1::FEE, t_ns: 0, own: false };
        c.trade(&t);
        if keep { tape.push(b1::Ev { slot, idx, k: 0, buy, sol, tok: t.tok, vsol: v }); }
    };
    let mut out = Vec::new();
    c.clock(1001, 0, 0.0);
    for u in 1..=6 { tr(c, 1001, true, S, u, false); }
    tr(c, 1001, false, S, 1, false);
    c.clock(1002, 0, 0.0);
    tr(c, 1002, true, S / 10, 7, false);
    for (i, s) in sells.iter().enumerate() { tr(c, 1002, false, *s, 20 + i as u8, true); }
    tr(c, 1002, true, S / 2, 8, true);
    for n in 1003..=1012 { c.clock(n, 0, 0.0); out.extend(c.take()); }
    c.finish();
    out.extend(c.take());
    (out, tape)
}
fn one<'a>(r: &'a [serde_json::Value], ev: &str, slot: u64) -> Option<&'a serde_json::Value> { r.iter().find(|x| x["ev"] == ev && x["slot"] == slot) }

/// DUMP DETECTION AT 0.95 AND THE DUAL PAPER. The close is 35 SOL: 0.96 x = 33.6, 0.95 x = 33.25. Three tapes through a core at
/// 0.96 (= dip58) and one at 0.95: (1) one deep sell (33.0 SOL after it) = both limits' dump; (2) a sell to 33.5 (0.96 only),
/// then one to 33.1 (0.95): two dumps; (3) only the sell to 33.5: the 0.95 window "traded", its 0.96 paper alone. In every case
/// the 0.95 run's reference cells are the 0.96 run's cells exactly, and its own cells are the paper formula at 0.95 from its dump
#[test]
fn dip59_dump_detection_and_dual_paper() {
    let cases: [(&str, Vec<u64>); 3] = [("deep", vec![2_100_000_000]), ("two", vec![1_600_000_000, 400_000_000]), ("0.96 only", vec![1_600_000_000])];
    for (name, sells) in cases.iter() {
        let (mut a, mut b) = (core_at([0.96; 2]), core_at([L95; 2]));
        let (ra, tape) = run_core(&mut a, sells);
        let (rb, _) = run_core(&mut b, sells);
        assert!(!a.show && b.show, "{name}");
        // the 0.96 run = dip58: no limit fields anywhere, its reference counters are its own
        assert!(ra.iter().all(|r| r.get("limit").is_none() && r.get("alt").is_none() && r.get("dump_096").is_none() && r["ev"] != "presend_live_bt_paper_alt"), "{name}");
        for q in 0..3 { let s = &a.cnt.seq[q]; assert_eq!((s.r96.fills, s.r96.pnl, s.r96.stress, s.r96.dumps), (s.fills, s.pnl, s.stress, s.dumps), "{name} seq {q}"); }
        let (wa, wb) = (one(&ra, "presend_live_bt_win", 1001).unwrap(), one(&rb, "presend_live_bt_win", 1001).unwrap());
        assert_eq!((wa["kind"].as_str(), wa["end"].as_str(), wa["lim_vsol"].as_u64()), (Some("bt2"), Some("dump"), Some(33_600_000_000)), "{name}");
        assert_eq!((wb["limit"].as_f64(), wb["lim_vsol"].as_u64().map(|x| x.abs_diff(33_250_000_000) <= 1)), (Some(L95), Some(true)), "{name}");
        assert!((wb["drop_price"].as_f64().unwrap() - 0.0975).abs() < 1e-15);
        assert_eq!(wb["min_out"].as_u64(), Some(pl::limit_min_out(35 * S, wb["ref_vtok"].as_u64().unwrap(), 350_000_000, b1::FEE, b1::drop_of(L95)).unwrap().0), "{name}");
        // the 0.96 run's dump = the first sell; the 0.95 run's reference dump = the same trade
        let pa = one(&ra, "presend_live_bt_paper", 1001).expect("0.96 paper");
        assert_eq!(pa["dump"]["idx"], tape[0].idx, "{name}");
        assert_eq!(wb["dump_096"]["idx"], tape[0].idx, "{name}");
        let refcells = match *name {
            "0.96 only" => {
                assert_eq!((wb["end"].as_str(), wb["dump"].is_null()), (Some("traded"), true), "the 0.95 limit was not reached");
                assert!(one(&rb, "presend_live_bt_paper", 1001).is_none());
                let alt = one(&rb, "presend_live_bt_paper_alt", 1001).expect("the reference-only paper");
                assert_eq!((alt["limit"].as_f64(), alt["alt"]["limit"].as_f64(), alt["alt"]["dump"]["idx"].as_u64(), alt["kind"].as_str()), (Some(L95), Some(0.96), Some(tape[0].idx as u64), Some("bt2")));
                for q in 0..3 { assert_eq!((b.cnt.seq[q].fills, b.cnt.seq[q].dumps), ([[0; 2]; 4], 0), "{name}: nothing at 0.95"); }
                alt["alt"]["cells"].clone()
            }
            _ => {
                let pb = one(&rb, "presend_live_bt_paper", 1001).expect("0.95 paper");
                let g = if *name == "two" { 1 } else { 0 };
                assert_eq!((wb["end"].as_str(), pb["dump"]["idx"].as_u64(), pb["limit"].as_f64(), pb["alt"]["limit"].as_f64()), (Some("dump"), Some(tape[g].idx as u64), Some(L95), Some(0.96)), "{name}");
                // its own cells = the formula at 0.95 from its own dump (the tape from the first sell: its dump is tape[g])
                for (row, rs) in b1::ROWS.iter().zip(["10", "20", "40", "-1"]) {
                    for (size, zs) in b1::SIZES.iter().zip(["0.35", "0.50"]) {
                        let (x, y) = (b1::paper_fill_at(&tape, g, 35 * S, *size as f64, b1::row_of(*row), 6, false, L95), b1::paper_fill_at(&tape, g, 35 * S, *size as f64, b1::row_of(*row), 6, true, L95));
                        let cl = &pb["cells"][format!("{rs}|{zs}")];
                        assert_eq!((cl["fill"].as_bool(), cl["fill_slot"].as_u64(), cl["vsol"].as_f64()), (Some(x.fill), Some(x.fill_slot), Some(x.vsol)), "{name} {rs}|{zs}");
                        if x.fill { assert_eq!((cl["pnl"].as_f64(), cl["pnl_stress"].as_f64(), cl["tokens"].as_u64()), (Some(x.pnl), Some(y.pnl), Some(x.tokens)), "{name} {rs}|{zs}"); }
                    }
                }
                if *name == "two" { assert_ne!(pb["dump"]["idx"], pa["dump"]["idx"], "two different dumps"); }
                pb["alt"]["cells"].clone()
            }
        };
        // THE DUAL PAPER: the 0.95 run's reference cells = the 0.96 run's cells, bit for bit; its reference counters = the 0.96 run's
        assert_eq!(refcells, pa["cells"], "{name}");
        for q in 0..3 {
            let (x, y) = (&b.cnt.seq[q].r96, &a.cnt.seq[q]);
            assert_eq!((x.fills, x.pnl, x.stress, x.dumps), (y.fills, y.pnl, y.stress, y.dumps), "{name} seq {q}");
        }
        // the counters' body: "at_096" and "limits" only for the 0.95 run
        let (ja, jb) = (cnt_json_at(&a.cnt, &a.p, a.show.then_some(a.lim)), cnt_json_at(&b.cnt, &b.p, b.show.then_some(b.lim)));
        assert_eq!(ja, cnt_json(&a.cnt, &a.p));
        assert!(ja["bt2"].get("at_096").is_none() && ja.get("limits").is_none());
        assert_eq!((jb["limits"]["bt2"].as_f64(), jb["bt2"]["at_096"]["rows"][1]["fills_035"].as_u64(), jb["bt2"]["at_096"]["rows"][1]["net_035"].as_f64()),
            (Some(L95), ja["bt2"]["rows"][1]["fills_035"].as_u64(), ja["bt2"]["rows"][1]["net_035"].as_f64()), "{name}: the 0.96 column of the 0.95 run = the 0.96 run");
    }
    // a limit change during the run: the open window keeps its own; the next one takes the new one
    let mut c = core_at([0.96; 2]);
    let mint = [9u8; 32];
    c.create(mint, 1000);
    let mut v = 30 * S;
    for u in 1..=6u8 { v += S; c.trade(&b1::Tr { slot: 1001, idx: u as u32, k: 0, mint, user: [u; 32], buy: true, sol: S, tok: 1, vsol: v, vtok: (b1::K_STD / v as f64) as u64, bt: 1_795_000_000, fr: b1::FEE, t_ns: 0, own: false }); }
    c.clock(1002, 0, 0.0);
    c.set_lim([L95; 2], false);
    c.clock(1005, 0, 0.0);
    let w = c.take().into_iter().find(|r| r["ev"] == "presend_live_bt_win").expect("expired");
    assert_eq!((w["limit"].as_f64(), w["lim_vsol"].as_u64(), c.show), (Some(0.96), Some((36.0 * 0.96 * 1e9) as u64), true), "armed at 0.96: stays 0.96 (and the records name it now)");
}

// ---------------------------------------------------------------------------------------------------------------- the probe

/// THE HOT KEYS ON THE PROBE AND THE LIVE RECORDS: "bt2_limit" 0.95 -> a record, a line, the worker's limit; a live BT2 window takes
/// it (the sender's drop, its min_out, the arm record); a trade between 0.95 and 0.96 is no crossing; a bad value is refused and
/// the old one stays; the key removed -> the start value (and the records keep naming the limits)
#[test]
fn dip59_probe_hot_keys_and_live_records() {
    let mut c = Ctx::new(&live_flags("d59live", &[]));
    assert_eq!((c.d().lim, c.d().show_lim, c.core().lim, c.core().show), ([0.96; 2], false, [0.96; 2], false));
    c.key(br#"{"bt2": "live", "bt2_limit": 0.95}"#);
    assert_eq!((c.d().lim, c.d().show_lim, c.core().lim, c.core().show), ([0.96, L95], true, [0.96, L95], true));
    let m = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["dip59"]["bt2_limit"].is_number()).expect("the change record");
    assert_eq!((m["ok"].as_bool(), m["dip59"]["bt2_limit"].as_f64(), m["was"]["dip59"]["bt2_limit"].as_f64()), (Some(true), Some(L95), Some(0.96)));
    assert!(c.lines.iter().any(|l| l.contains("dip59: bt2_limit 0.96 -> 0.95") && l.contains("price drop 0.0975")), "{:?}", c.lines);
    assert_eq!((c.p.fs_map()["bt"]["bt2_limit"].as_f64(), c.p.fs_map()["bt"]["bt1_limit"].as_f64()), (Some(L95), Some(0.96)));
    // a live BT2 window at 0.95
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    let b = c.swin(id).unwrap().bt.unwrap();
    assert_eq!((b.kind, b.drop, b.rf.0), (1, b1::drop_of(L95), 35 * S));
    let want = pl::limit_min_out(b.rf.0, b.rf.1, 350_000_000, 0.0125, b1::drop_of(L95)).unwrap();
    assert_eq!(att_plan(&b, 1002, 0), Ok((350_000_000, want.0, want.1, want.2)));
    let a = c.ev("presend_live_bt_arm");
    assert_eq!((a[0]["limit"].as_f64(), a[0]["lim_vsol"].as_u64()), (Some(L95), Some(33_250_000_000)));
    // a sell to 33.5 SOL (under 0.96 x 35, over 0.95 x 35) in the armed slot: the window ends with the slot, no crossing
    let u = tk.wal(); let e = tk.sell(u, 1_500_000_000); c.tx(1002, 30, e);
    assert!(c.p.bt_status().contains("crossed 0") && c.p.bt_status().contains(" | BT LIMIT BT1 0.96: +20 net") && c.p.bt_status().contains("BT2 0.95: +20 net"), "{}", c.p.bt_status());
    c.clock(1003);
    let w = c.ev("presend_live_bt_win").into_iter().find(|r| r["slot"] == 1001).unwrap();
    assert_eq!((w["end"].as_str(), w["limit"].as_f64(), w["dump"].is_null(), w["dump_096"]["idx"].as_u64(), w["w"].as_u64()), (Some("traded"), Some(L95), true, Some(30), Some(id)));
    for s in 1004..=1010 { c.clock(s); c.tick(s); }
    assert_eq!(c.ev("presend_live_bt_paper_alt").len(), 1, "its 0.96 paper alone");
    let d = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id).expect("disarmed");
    assert_eq!(d["bt"]["limit"].as_f64(), Some(L95));
    // a bad value: refused, the old one stays
    c.key(br#"{"bt2": "live", "bt2_limit": 0.5}"#);
    assert_eq!(c.d().lim[1], L95);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "bt2_limit"));
    // the key removed: the start flag's value; the records still name the limits
    c.key(br#"{"bt2": "live"}"#);
    assert_eq!((c.d().lim, c.d().show_lim, c.core().lim, c.core().show), ([0.96; 2], true, [0.96; 2], true));
    // run_end carries the limits
    let fin = c.p.bt_finish().unwrap();
    assert_eq!((fin["limits"]["bt2"].as_f64(), fin["limits"]["start"]["bt2"].as_f64(), fin["totals"]["limits"]["bt2"].as_f64(), fin["totals"]["bt2"]["at_096"]["dumps"].as_u64()), (Some(0.96), Some(0.96), Some(0.96), Some(1)));
}

/// THE START FLAGS on the probe, log mode: the start record and line name both limits; the window and paper records carry the limit
/// and the 0.96 cells; the hour / run_end bodies the 0.96 column
#[test]
fn dip59_flags_on_the_probe_log() {
    let mut c = Ctx::new(&log_flags("d59log", &["--presend-live-bt1-limit", "0.95", "--presend-live-bt2-limit", "0.95"]));
    let st = c.ev("presend_live_bt_start");
    assert_eq!((st[0]["cfg"]["limits"]["bt1"].as_f64(), st[0]["cfg"]["limits"]["bt2"].as_f64()), (Some(L95), Some(L95)));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP57 BT1 / BT2") && l.contains("fills at curve <= BT1 0.95 / BT2 0.95 x the close (dip59; price drop 0.0975 / 0.0975; paper also at 0.96)")), "{:?}", c.lines);
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    // a 2 SOL dump: 35 -> 33 SOL (under both limits)
    let d1 = tk.wal(); let e = tk.sell(d1, 2 * S); c.tx(1002, 20, e);
    let b = tk.wal(); let e = tk.buy(b, S / 4); c.tx(1002, 25, e);
    for s in 1003..=1010 { c.clock(s); }
    let w = c.ev("presend_live_bt_win").into_iter().find(|r| r["slot"] == 1001).unwrap();
    assert_eq!((w["kind"].as_str(), w["limit"].as_f64(), w["end"].as_str(), w["dump"]["idx"].as_u64(), w["dump_096"]["idx"].as_u64()), (Some("bt2"), Some(L95), Some("dump"), Some(20), Some(20)));
    let p = c.ev("presend_live_bt_paper");
    assert_eq!((p.len(), p[0]["limit"].as_f64(), p[0]["alt"]["limit"].as_f64(), p[0]["alt"]["dump"]["idx"].as_u64(), p[0]["alt"]["cells"].as_object().map(|o| o.len())), (1, Some(L95), Some(0.96), Some(20), Some(8)));
    let fin = c.p.bt_finish().unwrap();
    assert_eq!((fin["totals"]["either"]["at_096"]["dumps"].as_u64(), fin["totals"]["either"]["dumps"].as_u64(), fin["totals"]["limits"]["bt1"].as_f64()), (Some(1), Some(1), Some(L95)));
}

// ---------------------------------------------------------------------------------------------------------------- 0.96 = dip58

/// a golden line without its wall-clock field (ref_wait_ms: the bt clock's wait on our own mono clock)
fn wall_free(l: &str) -> String {
    let (tag, body) = l.split_at(2.min(l.len()));
    if tag != "R " && tag != "F " { return l.to_string(); }
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return l.to_string() };
    fn deep(v: &mut serde_json::Value) { match v { serde_json::Value::Object(o) => { o.remove("ref_wait_ms"); o.remove("model_age_h"); for x in o.values_mut() { deep(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(deep), _ => {} } }
    deep(&mut v);
    format!("{tag}{v}")
}
/// the probe's records without their wall-clock fields (times, *_ms / *_s durations, the model's age, the temp preload's path)
fn no_t(v: &mut serde_json::Value) {
    match v { serde_json::Value::Object(o) => { o.retain(|k, _| !(k == "t" || k == "t_arm" || k == "preload" || k == "model_age_h" || k.ends_with("_ms") || k.ends_with("_s") || k == "ms")); for x in o.values_mut() { no_t(x); } } serde_json::Value::Array(a) => a.iter_mut().for_each(no_t), _ => {} }
}

/// AT 0.96 EVERYTHING IS DIP58'S: (1) the recorded tapes with BT on in LOG give the same lines with the two flags at 0.96 as without
/// them (every record, line, try and filter-state hash); (2) on the probe, the dip57 log and live scenarios give the same records
/// and lines with the flags at 0.96 and the hot keys written 0.96 as with neither (wall-clock fields aside), and none of them
/// names a limit. (The BT-off goldens: dip57_off_is_dip56 holds the recorded passes against the dip56 build, unchanged.)
#[test]
fn dip59_default_is_dip58() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let f = toy("d59gold");
    let on = ["--presend-live-bt1", "on", "--presend-live-bt2", "on", "--presend-live-bt-preload", f.as_str()];
    let mut on96 = on.to_vec();
    on96.extend_from_slice(&["--presend-live-bt1-limit", "0.96", "--presend-live-bt2-limit", "0.96"]);
    let mut n = 0;
    for (tag, fe) in [(1u8, 7u64), (3, 0)] {
        let Some(a) = dip26_tests::golden_pass(tag, &on, arbx::presend::Params::default(), fe) else { panic!("testdata/presend_parity.json is missing") };
        let b = dip26_tests::golden_pass(tag, &on96, arbx::presend::Params::default(), fe).unwrap();
        assert_eq!(a.len(), b.len(), "pass {tag}");
        for (x, y) in a.iter().zip(&b) { assert_eq!(wall_free(x), wall_free(y), "pass {tag}"); }
        assert!(!a.iter().any(|l| l.contains("\"limit\"") || l.contains("dip59") || l.contains("at_096") || l.contains("bt2_limit")), "pass {tag}");
        n += a.len();
    }
    assert!(n > 1000, "{n}");
    // the probe: a log scenario (window, dump, paper, hour, run_end) and a live one (arm, cut, move on, fill path not needed)
    let scen = |extra: &[&str], keys: bool| -> (Vec<serde_json::Value>, Vec<String>) {
        let mut c = Ctx::new(&live_flags("d59same", extra));
        if keys { c.key(br#"{"bt1_limit": 0.96, "bt2_limit": 0.96}"#); }
        c.key(if keys { br#"{"bt2": "live", "bt1_limit": 0.96, "bt2_limit": 0.96}"#.as_slice() } else { br#"{"bt2": "live"}"#.as_slice() });
        let mut tk = Tk::new(1);
        c.create(&tk, 1000);
        c.busy(&mut tk, 1001, 10, 6);
        c.clock(1002);
        let id = c.wid(&tk.mint);
        let sg = c.att(id, tk.mint, 1002, 1);
        let d1 = tk.wal(); let e = tk.sell(d1, 2 * S); c.tx(1002, 20, e);
        let _ = sg;
        let b = tk.wal(); let e = tk.buy(b, S / 4); c.tx(1002, 25, e);
        for s in 1003..=1012 { c.clock(s); c.tick(s); }
        let _ = c.p.bt_finish();
        c.pump();
        let st = c.p.bt_status();
        let mut recs = c.recs.clone();
        for r in recs.iter_mut() { no_t(r); }
        let mut lines = c.lines.clone();
        lines.push(st);
        (recs, lines)
    };
    let (ra, la) = scen(&[], false);
    let (rb, lb) = scen(&["--presend-live-bt1-limit", "0.96", "--presend-live-bt2-limit", "0.96"], true);
    assert!(ra.iter().any(|r| r["ev"] == "presend_live_bt_paper") && ra.iter().any(|r| r["ev"] == "presend_live_bt_arm"), "the scenario arms, dumps and papers");
    assert_eq!(ra.len(), rb.len());
    for (x, y) in ra.iter().zip(&rb) { assert_eq!(x, y); }
    // the lines: equal but for their numbers (wall-clock durations in them)
    let digits = |v: &[String]| v.iter().map(|l| l.chars().map(|ch| if ch.is_ascii_digit() { '#' } else { ch }).collect::<String>()).collect::<Vec<_>>();
    assert_eq!(digits(&la), digits(&lb));
    let all = serde_json::to_string(&ra).unwrap();
    assert!(!all.contains("\"limit\"") && !all.contains("dip59") && !all.contains("at_096") && !all.contains("bt1_limit") && !all.contains("bt2_limit") && !all.contains("bt_exit_shadow") && !all.contains("\"exit_cfg\"") && !all.contains("presend_live_bt_paper_alt"));
}

// ---------------------------------------------------------------------------------------------------------------- the exit

/// THE QUIET RULE (pure): held >= min hold, the last q complete slots without a buy, all after the fill slot
#[test]
fn dip59_quiet_rule() {
    let x = XCfg { quiet: true, q: 1, min_hold: 3, cap: 50 };
    // filled in 100; a buy in every slot up to 102, none in 103: slot 103 is complete when the feed enters 104 -> held 3: fires
    assert!(!quiet_due(&x, 101, 100, 100) && !quiet_due(&x, 102, 100, 100) && !quiet_due(&x, 103, 100, 102));
    assert!(quiet_due(&x, 104, 100, 102), "103 quiet, held 3");
    assert!(!quiet_due(&x, 104, 100, 103), "a buy in 103");
    // min hold: quiet from the first slot on, but not before 3 slots are held
    assert!(!quiet_due(&x, 102, 100, 100) && !quiet_due(&x, 103, 100, 100) && quiet_due(&x, 104, 100, 100));
    let x1 = XCfg { min_hold: 1, ..x };
    assert!(!quiet_due(&x1, 101, 100, 100), "the fill slot itself is never a quiet slot") ;
    assert!(quiet_due(&x1, 102, 100, 100), "101 quiet, held 1");
    // two quiet slots
    let x2 = XCfg { q: 2, ..x };
    assert!(!quiet_due(&x2, 104, 100, 102) && quiet_due(&x2, 105, 100, 102) && !quiet_due(&x2, 105, 100, 103));
    let x3 = XCfg { q: 3, min_hold: 1, ..x };
    assert!(!quiet_due(&x3, 103, 100, 100) && quiet_due(&x3, 104, 100, 100), "the q slots must all be after the fill slot");
    // ranges of the keys / flags
    for (j, ok, bad) in [(1usize, 10u64, 11u64), (2, 40, 0), (3, 150, 1)] { assert!(check_x(j, "k", &ok.into()).is_ok() && check_x(j, "k", &bad.into()).is_err()); }
    assert_eq!((check_x(0, "k", &"quiet".into()), check_x(0, "k", &"timer".into())), (Ok(1), Ok(0)));
    assert!(check_x(0, "k", &"on".into()).is_err());
}

#[test]
fn dip59_exit_flags_and_keys() {
    let bt = |extra: &[&str]| cfg(&log_flags("d59xf", extra)).map(|c| c.unwrap().bt);
    let c = bt(&[]).unwrap();
    assert_eq!((c.x, c.x_set(), c.json().get("exits").is_none()), ([XCfg::DEF; 2], false, true));
    let c = bt(&["--presend-live-bt1-exit", "quiet", "--presend-live-bt1-quiet-slots", "2", "--presend-live-bt1-min-hold", "4", "--presend-live-bt1-exit-cap", "60"]).unwrap();
    assert_eq!((c.x[0], c.x[1], c.x_set()), (XCfg { quiet: true, q: 2, min_hold: 4, cap: 60 }, XCfg::DEF, true));
    assert_eq!(c.json()["exits"]["bt1"]["mode"].as_str(), Some("quiet"));
    assert_eq!(bt(&["--presend-live-bt2-exit", "timer"]).unwrap().x_set(), false, "timer given = the default");
    for b in [vec!["--presend-live-bt1-exit", "fast"], vec!["--presend-live-bt2-quiet-slots", "0"], vec!["--presend-live-bt2-min-hold", "x"], vec!["--presend-live-bt1-exit-cap", "151"], vec!["--presend-live-bt2-exit"]] {
        assert!(bt(&b).is_err(), "{b:?}");
    }
    assert!(cfg(&["--presend-live-bt1-exit", "quiet"]).is_err(), "needs a BT kind on");
    let f = toy("d59xknown");
    assert!(check_flags(&args(&["--presend-live-bt1", "on", "--presend-live-bt-preload", &f, "--presend-live-bt1-exit", "quiet", "--presend-live-bt2-exit-cap", "40", "--presend-live-bt1-min-hold", "3", "--presend-live-bt2-quiet-slots", "1"])).is_ok());
    let p = |b: &[u8]| ctl_parse(b, S, 80);
    let c = p(br#"{"bt1_exit": "quiet", "bt1_quiet_slots": 2, "bt2_min_hold": 5, "bt2_exit_cap": 30}"#).unwrap();
    assert_eq!((c.x[0], c.x[1], c.errs.len()), ([Kv::Val(1), Kv::Val(2), Kv::Absent, Kv::Absent], [Kv::Absent, Kv::Absent, Kv::Val(5), Kv::Val(30)], 0));
    let c = p(br#"{"bt1_exit": "on", "bt2_exit_cap": 1, "bt2_quiet_slots": 1.5}"#).unwrap();
    assert_eq!((c.x[0][0], c.x[1][3], c.x[1][1], c.errs.len()), (Kv::Bad, Kv::Bad, Kv::Bad, 3));
    let k = br#"{"bt1_exit": "quiet", "bt2_exit_cap": 30, "bt2": "live"}"#;
    assert!(psctl47::ctl47_parse(k).is_ok() && ps53_mh1::ctl_parse(k) == Ok(None) && ps56_wf1::ctl_parse(k) == Ok(None) && ps55_mh1::ctl_parse(k, S, 20).unwrap().errs.is_empty()
        && ps52_predl7::ctl_parse(k) == Ok(None) && ps58_pd7grp::ctl_parse(k) == Ok(None));
}

/// a live BT2 position on the probe (dip57's `open`: fill at s0 + 2) and the token's trades after it: `buys[i]` = buys (not ours)
/// in slot s0 + 3 + i; the executed feed's clock every slot. -> (ctx, window, the exit record if any, the slot it was decided in)
fn quiet_run(keys: &[u8], buys: &[u32], own_in: Option<u64>) -> (Ctx, u64, Tk) {
    let mut c = Ctx::new(&live_flags("d59q", &[]));
    c.key(keys);
    let (mut tk, id, _) = c.open(1, 1000, 14);
    let s0 = 1000;
    for (i, nb) in buys.iter().enumerate() {
        let s = s0 + 3 + i as u64;
        c.clock(s);
        c.tick(s);
        if c.p.pos.get(&tk.mint).is_some_and(|p| p.exit.is_some()) { break; }
        for b in 0..*nb { let u = tk.wal(); let e = tk.buy(u, S / 20); c.tx(s, 30 + b as u64, e); }
        if own_in == Some(s) { let e = tk.buy(USER, S / 20); c.tx(s, 60, e); }
    }
    (c, id, tk)
}

/// THE QUIET EXIT LIVE: BT2 quiet (min hold 3, 1 quiet slot): a buy in 1003, 1004, none in 1005 -> the sell when the executed feed
/// enters 1006 (held 3 complete slots), the plain sell round; our own buy never counts; a buy every slot -> the cap; the timer
/// mode = dip58's 6 slots; the shadow record of every position says what both exits do; a hot-key switch changes the next window
#[test]
fn dip59_quiet_exit_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // quiet: buys in 1003, 1004, none in 1005
    let (mut c, id, tk) = quiet_run(br#"{"bt2": "live", "bt2_exit": "quiet"}"#, &[1, 1, 0, 0, 0, 0, 0, 0], None);
    let x = c.ev("presend_live_exit");
    assert_eq!((x.len(), x[0]["why"].as_str(), x[0]["slot"].as_u64(), x[0]["kind"].as_str(), x[0]["w"].as_u64()), (1, Some("bt-quiet"), Some(1006), Some("bt2"), Some(id)), "{x:?}");
    assert!(c.cmds.iter().any(|m| matches!(m, Cmd::Sell { mint, .. } if *mint == tk.mint)), "the plain sell round went out");
    assert_eq!((c.p.bt_exit(id), c.d().x_quiet_sells), (Some((50, 0)), [0, 1]), "its slot timer is the cap");
    assert!(c.p.bt_status().contains("BT EXIT BT1 timer BT2 quiet"));
    let a = c.ev("presend_live_bt_arm");
    assert_eq!(a[0]["exit"]["mode"].as_str(), Some("quiet"));
    // OUR OWN buy in the quiet slot does not count
    let (mut c, _, _) = quiet_run(br#"{"bt2": "live", "bt2_exit": "quiet"}"#, &[1, 1, 0, 0, 0], Some(1005));
    assert_eq!(c.ev("presend_live_exit")[0]["slot"].as_u64(), Some(1006));
    let _ = c.d();
    // min hold: quiet from 1003 on -> not before held 3 (the feed enters 1006)
    let (c2, _, _) = quiet_run(br#"{"bt2": "live", "bt2_exit": "quiet"}"#, &[0, 0, 0, 0], None);
    assert_eq!(c2.ev("presend_live_exit")[0]["slot"].as_u64(), Some(1006));
    // min hold 1: 1003 quiet -> the sell at 1004
    let (c3, _, _) = quiet_run(br#"{"bt2": "live", "bt2_exit": "quiet", "bt2_min_hold": 1}"#, &[0, 0, 0], None);
    assert_eq!(c3.ev("presend_live_exit")[0]["slot"].as_u64(), Some(1004));
    // a buy in every slot: the cap (5 here: fill 1002 + 5 = 1007, the slot timer "time-limit")
    let (c4, _, _) = quiet_run(br#"{"bt2": "live", "bt2_exit": "quiet", "bt2_exit_cap": 5}"#, &[1; 8], None);
    let x = c4.ev("presend_live_exit");
    assert_eq!((x[0]["why"].as_str(), x[0]["slot"].as_u64()), (Some("time-limit"), Some(1007)));
    // THE TIMER (default) = dip58's: 6 slots, whatever the quiet slots; the shadow says the quiet rule would have sold at 1006
    let (mut c5, id5, _) = quiet_run(br#"{"bt2": "live"}"#, &[1, 1, 0, 0, 0, 0, 0, 0, 0, 0], None);
    let x = c5.ev("presend_live_exit");
    assert_eq!((x[0]["why"].as_str(), x[0]["slot"].as_u64(), c5.p.bt_exit(id5)), (Some("time-limit"), Some(1008), Some((6, 0))));
    assert!(c5.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip59").is_none()) && !c5.p.bt_status().contains("BT EXIT"));
    let _ = c5.p.bt_finish();
    c5.pump();
    let sh = c5.ev("presend_live_bt_exit_shadow");
    assert_eq!(sh.len(), 1);
    assert_eq!((sh[0]["mode"].as_str(), sh[0]["timer"]["slot"].as_u64(), sh[0]["quiet"]["slot"].as_u64(), sh[0]["quiet"]["by"].as_str(), sh[0]["land_slot"].as_u64(), sh[0]["w"].as_u64()),
        (Some("timer"), Some(1008), Some(1006), Some("quiet"), Some(1002), Some(id5)), "{}", sh[0]);
    // the quiet run's shadow (at the end: the timer's slot came after the sell)
    let _ = c.p.bt_finish();
    c.pump();
    let sh = c.ev("presend_live_bt_exit_shadow");
    assert_eq!((sh.len(), sh[0]["mode"].as_str(), sh[0]["quiet"]["slot"].as_u64(), sh[0]["timer"]["slot"].as_u64(), sh[0]["real"]["why"].as_str()), (1, Some("quiet"), Some(1006), None, None), "{}", sh[0]);
    // A HOT-KEY SWITCH: timer -> quiet: a record and a line; back (the key removed): the start's timer
    let mut c6 = Ctx::new(&live_flags("d59qk", &[]));
    c6.key(br#"{"bt2": "live", "bt2_exit": "quiet", "bt2_exit_cap": 40}"#);
    assert_eq!((c6.d().x[1], c6.d().show_x), (XCfg { quiet: true, q: 1, min_hold: 3, cap: 40 }, true));
    assert!(c6.ev("presend_live_ledger_mode").iter().any(|r| r["dip59"]["bt2_exit"] == "quiet") && c6.lines.iter().any(|l| l.contains("dip59: bt2_exit timer -> quiet")),
        "{:?} {:?}", c6.ev("presend_live_ledger_mode"), c6.lines.iter().filter(|l| l.contains("dip59")).collect::<Vec<_>>());
    c6.key(br#"{"bt2": "live", "bt2_exit": "slow"}"#);
    assert!(c6.d().x[1].quiet && c6.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "bt2_exit"));
    c6.key(br#"{"bt2": "live"}"#);
    assert_eq!((c6.d().x[1], c6.d().show_x), (XCfg::DEF, true));
    assert!(c6.p.fs_map()["bt"]["bt2_exit"]["mode"] == "timer");
    // the start flag on BT1 only: a BT2 position keeps the timer (a shared position takes BT2's exit)
    let mut c7 = Ctx::new(&live_flags("d59q7", &["--presend-live-bt1-exit", "quiet"]));
    c7.key(br#"{"bt1": "live", "bt2": "live"}"#);
    let (_, id7, _) = c7.open(1, 1000, 14);
    assert_eq!((c7.p.bt_kind(id7), c7.p.bt_exit(id7)), (Some("bt2"), Some((6, 0))), "both rules armed it: BT2's exit");
}
