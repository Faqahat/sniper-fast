// ===================================================================================================================
// dip62h tests: the BT creator-exit annotation "bt_crexit" (ps62h.rs; src/bt.rs `crexit`; LOG ONLY). A child of dip57_tests (its
// helpers: Ctx, Tk, the BT flags, toy_model). The flag and the key; the thread's verdict on a creator that sells out between two
// armed states (history from the earlier arm only); records equal to an annotation-off core but for "crexit"; the probe's line,
// counts, filter state / status / run_end only once on; off = dip62g (no field, no line)
// ===================================================================================================================
use super::*;
use super::ps55_mh1::Kv;

const DEV: Pk = [0xC7; 32];

fn core_cr(crx: Option<b1::CrX>) -> b1::Core {
    let model = b1::Model::from_parts(&serde_json::json!(b1::NAMES[..14]), &toy_model()).unwrap();
    let mut c = b1::Core::new(b1::P::V1, b1::Bt1::V1, Some(model));
    c.set_crx(crx);
    c
}
/// a token created at 1000 by DEV, who buys `dev_tok` in the create slot; a busy close in 1003 (armed); DEV sells `sell_tok` in 1005;
/// a busy close in 1006 (armed); clocks to the end -> (every record, the plans)
fn run_cr(c: &mut b1::Core, dev_tok: u64, sell_tok: u64) -> (Vec<serde_json::Value>, Vec<b1::Plan>) {
    let mint = [0x62; 32];
    c.create_by(mint, 1000, Some(DEV));
    let (mut v, mut idx) = (30 * S, 0u32);
    let mut tr = |c: &mut b1::Core, slot: u64, buy: bool, sol: u64, tok: u64, user: Pk| {
        v = if buy { v + sol } else { v - sol };
        idx += 1;
        c.trade(&b1::Tr { slot, idx, k: 0, mint, user, buy, sol, tok, vsol: v, vtok: (b1::K_STD / v as f64) as u64, bt: 1_795_000_000, fr: b1::FEE, t_ns: 0, own: false });
    };
    let (mut out, mut plans) = (Vec::new(), Vec::new());
    let take = |c: &mut b1::Core, out: &mut Vec<serde_json::Value>, plans: &mut Vec<b1::Plan>| { out.extend(c.take()); for u in c.take_ups() { if let b1::Up::Plan(p) = u { plans.push(p); } } };
    c.clock(1000, 0, 0.0);
    tr(c, 1000, true, S / 10, dev_tok, DEV);
    for n in 1001..=1003 { c.clock(n, 0, 0.0); }
    for u in 1..=6 { tr(c, 1003, true, S, 30_000_000_000_000, [u; 32]); }
    tr(c, 1003, false, S, 30_000_000_000_000, [1; 32]);
    c.clock(1004, 0, 0.0);
    take(c, &mut out, &mut plans);
    c.clock(1005, 0, 0.0);
    tr(c, 1005, false, S / 10, sell_tok, DEV);
    c.clock(1006, 0, 0.0);
    take(c, &mut out, &mut plans);
    for u in 11..=16 { tr(c, 1006, true, S, 30_000_000_000_000, [u; 32]); }
    tr(c, 1006, false, S, 30_000_000_000_000, [11; 32]);
    for n in 1007..=1020 { c.clock(n, 0, 0.0); take(c, &mut out, &mut plans); }
    c.finish();
    take(c, &mut out, &mut plans);
    (out, plans)
}
fn strip_cr(mut v: serde_json::Value) -> serde_json::Value { if let Some(o) = v.as_object_mut() { o.remove("crexit"); } v }

/// THE THREAD: DEV holds 25 % at the first armed state (no history: no verdict), sells to 3 % before a later armed state (25 % was
/// within 20 slots before it) -> "would"; a DEV that keeps 10 % never fires; the records = the off core's but for "crexit"
#[test]
fn dip62h_core_verdict_and_records() {
    let (r0, p0) = run_cr(&mut core_cr(None), 250_000_000_000_000, 220_000_000_000_000);
    let mut c1 = core_cr(Some(b1::CrX::DEF));
    let (r1, p1) = run_cr(&mut c1, 250_000_000_000_000, 220_000_000_000_000);
    assert!(p0.len() >= 2 && p0.len() == p1.len(), "{} {}", p0.len(), p1.len());
    assert!(p0.iter().all(|p| p.cr.is_none()), "off: no verdict");
    let first = p1[0].cr.expect("on: a verdict");
    assert_eq!((p1[0].s, first.would, first.pts, first.max_dev), (1003, false, 0, None), "the first arm: no history");
    assert!((p1[0].h.dev.unwrap() - 25.0).abs() < 1e-9);
    let late: Vec<&b1::Plan> = p1.iter().filter(|p| p.s > 1004).collect();
    assert!(!late.is_empty());
    for p in &late {
        let c = p.cr.unwrap();
        assert!(c.would && c.by == Some("dev") && c.max_dev == Some(25.0) && (c.dev - 3.0).abs() < 1e-9, "{p:?}");
    }
    assert_eq!(c1.cr_hist(&[0x62; 32]).unwrap()[0].0, 1003);
    // the records: equal but for "crexit"; every window / paper record carries it when on, none when off
    assert_eq!(r0.len(), r1.len());
    for (a, b) in r0.iter().zip(&r1) { assert_eq!(a.clone(), strip_cr(b.clone())); assert!(a.get("crexit").is_none()); }
    let wins: Vec<&serde_json::Value> = r1.iter().filter(|r| r["ev"] == "presend_live_bt_win").collect();
    assert!(wins.len() >= 2 && wins.iter().all(|w| w.get("crexit").is_some()));
    let w = wins.iter().find(|w| w["slot"].as_u64() > Some(1004)).unwrap();
    assert_eq!((w["crexit"]["would"].as_bool(), w["crexit"]["max"].as_f64(), w["crexit"]["now"].as_f64(), w["crexit"]["n"].as_u64(), w["crexit"]["by"].as_str()), (Some(true), Some(25.0), Some(3.0), Some(20), Some("dev")));
    // a creator that keeps 10 %: no fire
    let (_, p2) = run_cr(&mut core_cr(Some(b1::CrX::DEF)), 250_000_000_000_000, 150_000_000_000_000);
    assert!(p2.iter().all(|p| !p.cr.unwrap().would), "{p2:?}");
    // switched on mid-run: the history was kept while off
    let mut c3 = core_cr(None);
    let mint = [0x62; 32];
    let _ = run_cr(&mut c3, 250_000_000_000_000, 220_000_000_000_000);
    assert!(c3.cr_hist(&mint).is_some_and(|h| !h.is_empty()), "kept while off");
}

/// THE FLAG and THE KEY (pure)
#[test]
fn dip62h_flag_and_key_parse() {
    assert_eq!(cfg(&["--presend-live-bt1", "on"]).unwrap().unwrap().bt.crx, None, "default off");
    assert_eq!(cfg(&["--presend-live-bt1", "on", "--presend-live-bt-crexit", "20:5:20"]).unwrap().unwrap().bt.crx, Some(b1::CrX::DEF));
    assert_eq!(cfg(&["--presend-live-bt2", "on", "--presend-live-bt-crexit", "on"]).unwrap().unwrap().bt.crx, Some(b1::CrX::DEF));
    assert_eq!(cfg(&["--presend-live-bt2", "on", "--presend-live-bt-crexit", "off"]).unwrap().unwrap().bt.crx, None);
    assert_eq!(cfg(&["--presend-live-bt2", "on", "--presend-live-bt-crexit", "25:3:60"]).unwrap().unwrap().bt.crx, Some(b1::CrX { a: 25.0, b: 3.0, n: 60 }));
    assert!(cfg(&["--presend-live-bt1", "on", "--presend-live-bt-crexit", "20:5"]).unwrap_err().to_string().contains("refused"));
    assert!(cfg(&["--presend-live-bt-crexit", "20:5:20"]).unwrap_err().to_string().contains("needs"));
    assert!(cfg(&["--presend-live-bt1", "on", "--presend-live-bt-crexit"]).unwrap_err().to_string().contains("needs a value"));
    for f in D62HFLAGS { assert!(src_flags("\"").contains(f), "{f} unknown to check_flags"); }
    use ps62h::*;
    assert_eq!(ctl_parse(b"{}").unwrap(), (Kv::Absent, None));
    assert_eq!(ctl_parse(br#"{"bt_crexit": "log"}"#).unwrap(), (Kv::Val(true), None));
    assert_eq!(ctl_parse(br#"{"bt_crexit": "off"}"#).unwrap(), (Kv::Val(false), None));
    assert_eq!(ctl_parse(br#"{"bt_crexit": null}"#).unwrap(), (Kv::Absent, None));
    for bad in [&br#"{"bt_crexit": "live"}"#[..], br#"{"bt_crexit": true}"#, br#"{"bt_crexit": "on"}"#] { assert_eq!(ctl_parse(bad).unwrap().0, Kv::Bad); }
    assert!(ctl_parse(b"[1]").is_err());
}

fn ckey(c: &mut Ctx, b: &[u8]) { c.p.cx62_ctl_apply(ps62h::ctl_parse(b), "test"); c.pump(); }

/// THE PROBE: with the flag the line, the window record and the would-line; the key off / log; nothing changes on the live path
#[test]
fn dip62h_probe_flag_key_and_lines() {
    // OFF (no flag, no key): dip62g
    let mut c = Ctx::new(&log_flags("d62h0", &[]));
    assert!(c.p.cx62_fs().is_none() && c.p.cx62_finish().is_none() && c.p.cx62_status().is_empty());
    assert!(!c.lines.iter().any(|l| l.contains("DIP62H") || l.contains("CREXIT")));
    assert!(c.p.fs_map().get("bt_crexit").is_none());
    let mut tk = Tk::new(0x41);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    c.clock(1005);
    assert!(!c.ev("presend_live_bt_win").is_empty() && c.ev("presend_live_bt_win").iter().all(|w| w.get("crexit").is_none()));
    // the key "log" without the flag: on at 20:5:20
    ckey(&mut c, br#"{"bt_crexit": "log"}"#);
    assert!(c.p.d62h.on && c.p.d62h.show && c.core().crx == Some(b1::CrX::DEF));
    let m = c.ev("presend_live_ledger_mode");
    assert!(m.iter().any(|r| r["ok"] == true && r["dip62h"]["bt_crexit"] == "log" && r["was"]["dip62h"]["bt_crexit"] == "off"), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("dip62h: bt_crexit off -> log")));
    assert_eq!(c.p.fs_map()["bt_crexit"]["mode"].as_str(), Some("log"));
    ckey(&mut c, br#"{"bt_crexit": "live"}"#);
    assert!(c.p.d62h.on && c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "bt_crexit"), "live refused, log stays");
    ckey(&mut c, b"{}");
    assert!(!c.p.d62h.on && c.core().crx.is_none(), "absent = the start flag (none: off)");
    assert!(c.p.cx62_status().contains("DIP62H BT CREXIT off"), "named once it was on");

    // THE FLAG: on at the start; a creator that sells out between two armed states gets the line
    let mut c = Ctx::new(&live_flags("d62h1", &["--presend-live-bt-crexit", "20:5:20"]));
    assert!(c.p.d62h.on && c.core().crx == Some(b1::CrX::DEF));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP62H BT CREATOR-EXIT (LOG ONLY)")), "{:?}", c.lines);
    c.key(br#"{"bt2": "live"}"#);
    let mut tk = Tk::new(0x42);
    c.create(&tk, 1000);
    // CREATOR buys 25 % in the create slot
    let e = tk.buy(CREATOR, S / 10);
    let mut e25 = e; e25.tok = 250_000_000_000_000;
    c.tx(1000, 2, e25);
    c.busy(&mut tk, 1003, 10, 6);
    c.clock(1004);
    let a = c.ev("presend_live_bt_arm");
    assert_eq!(a.len(), 1, "BT2 live arms the first state");
    assert_eq!((a[0]["crexit"]["would"].as_bool(), a[0]["crexit"]["pts"].as_u64()), (Some(false), Some(0)), "{}", a[0]);
    // CREATOR sells to 3 %, then the next busy close
    let mut s = tk.sell(CREATOR, S / 10); s.tok = 220_000_000_000_000;
    c.tx(1006, 2, s);
    c.clock(1007);
    c.busy(&mut tk, 1008, 10, 6);
    c.clock(1009);
    let would: Vec<&String> = c.lines.iter().filter(|l| l.starts_with("  PRESEND LIVE BT CREXIT (log)")).collect();
    assert!(!would.is_empty() && would[0].contains("dev 25.0% in the last 20 slots") && would[0].contains("-> 3.0% now") && would[0].ends_with("-> would skip"), "{would:?}");
    let ws: Vec<serde_json::Value> = c.ev("presend_live_bt_win").into_iter().filter(|w| w["crexit"]["would"] == true).collect();
    assert!(!ws.is_empty());
    assert!(c.p.d62h.would[1] >= 1 && c.p.d62h.seen[1] >= 2, "{:?} {:?}", c.p.d62h.would, c.p.d62h.seen);
    assert!(c.p.cx62_status().contains(" | DIP62H BT CREXIT log 20:5:20 would skip BT1 "), "{}", c.p.cx62_status());
    let fin = c.p.cx62_finish().unwrap();
    assert_eq!((fin["bt_crexit"].as_str(), fin["start"].as_str(), fin["values"]["n"].as_u64()), (Some("log"), Some("20:5:20"), Some(20)));
    // log only: the would-skip state was still armed live (no skip of any kind)
    assert!(c.ev("presend_live_bt_arm").len() >= 2 || c.p.armed.contains_key(&tk.mint), "the live path is unchanged");
    // the key off: no more verdicts
    ckey(&mut c, br#"{"bt_crexit": "off"}"#);
    assert!(!c.p.d62h.on && c.core().crx.is_none());
}
