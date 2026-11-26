// ===================================================================================================================
// dip62f tests, the BT half (a child of dip57_tests): the hot keys "bt1_size" / "bt2_size": a kind's size = its own key, else
// "bt_size", else the start flag; a live window takes its LIVE kind's size at the arm (BT2 first when both armed it); removing a
// per-kind key falls back to bt_size; the paper keeps bt_size; unused = dip62e
// ===================================================================================================================
use super::*;

/// the keys' range (bt_size's) and the parse (pure)
#[test]
fn dip62f_bt_size_key_parse() {
    use ps55_mh1::Kv;
    let c = ctl_parse(br#"{"bt_size": 0.2}"#, S, 20).unwrap();
    assert_eq!((c.size, c.kv[0]), ([Kv::Absent, Kv::Absent], Kv::Val(200_000_000)));
    let c = ctl_parse(br#"{"bt1_size": 0.25, "bt2_size": 1.0}"#, S, 20).unwrap();
    assert_eq!((c.size, c.kv[0], c.errs.len()), ([Kv::Val(250_000_000), Kv::Val(1_000_000_000)], Kv::Absent, 0));
    // above --max-sol (1.0) / under 0.01 / text / null
    let c = ctl_parse(br#"{"bt1_size": 1.2, "bt2_size": 0.001}"#, S, 20).unwrap();
    assert_eq!((c.size, c.errs.len(), c.errs[0].0, c.errs[1].0), ([Kv::Bad, Kv::Bad], 2, "bt1_size", "bt2_size"));
    assert_eq!(ctl_parse(br#"{"bt1_size": "0.3", "bt2_size": null}"#, S, 20).unwrap().size, [Kv::Bad, Kv::Absent]);
    // the ceiling is 2 SOL whatever --max-sol
    assert_eq!(ctl_parse(br#"{"bt1_size": 2.0, "bt2_size": 2.01}"#, 5 * S, 20).unwrap().size, [Kv::Val(2_000_000_000), Kv::Bad]);
    assert_eq!((check_size("bt1_size", &serde_json::json!(0.01), S), check_size("bt2_size", &serde_json::json!(0.5), 400_000_000).is_err()), (Ok(10_000_000), true));
}

/// PRECEDENCE on the probe: own key > bt_size > the start flag; removal falls back; refused keeps the old; the records and the
/// filter state name the sizes only once a per-kind key is or was set; the paper's size stays bt_size
#[test]
fn dip62f_bt_size_precedence_and_fallback() {
    let mut c = Ctx::new(&live_flags("d62fsz", &["--presend-live-bt-size-sol", "0.3"]));
    assert_eq!((c.d().size_of(0), c.d().size_of(1), c.d().show_size), (300_000_000, 300_000_000, false), "the start flag");
    assert!(c.p.fs_map()["bt"].get("bt1_size").is_none() && c.p.bt_finish().unwrap().get("sizes").is_none() && !c.p.bt_status().contains("BT SIZE"));
    // bt_size alone: both kinds (dip62e)
    c.key(br#"{"bt_size": 0.2}"#);
    assert_eq!((c.d().size_of(0), c.d().size_of(1), c.d().show_size, c.core().p.size), (200_000_000, 200_000_000, false, 200_000_000));
    assert!(c.p.fs_map()["bt"].get("bt1_size").is_none(), "bt_size alone: dip62e's filter state");
    // the per-kind keys over bt_size
    c.key(br#"{"bt_size": 0.2, "bt1_size": 0.25, "bt2_size": 0.6}"#);
    assert_eq!((c.d().size_of(0), c.d().size_of(1), c.d().show_size, c.d().v.size, c.core().p.size), (250_000_000, 600_000_000, true, 200_000_000, 200_000_000), "the paper keeps bt_size");
    let m: Vec<serde_json::Value> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r.get("dip62f").is_some()).collect();
    assert_eq!((m.len(), m[0]["ok"].as_bool(), m[0]["dip62f"]["bt1_size"].as_f64(), m[0]["was"]["dip62f"]["bt1_size"].is_null(), m[0]["size"].as_f64(), m[1]["dip62f"]["bt2_size"].as_f64(), m[1]["bt_size"].as_f64()),
        (2, Some(true), Some(0.25), true, Some(0.25), Some(0.6), Some(0.2)), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("dip62f: bt1_size - (bt_size 0.2) -> 0.25") && l.contains("BT1")), "{:?}", c.lines);
    assert_eq!((c.p.fs_map()["bt"]["bt1_size"].as_u64(), c.p.fs_map()["bt"]["bt2_size"].as_u64(), c.p.fs_map()["bt"]["size"].as_u64()), (Some(250_000_000), Some(600_000_000), Some(200_000_000)));
    assert!(c.p.bt_status().contains(" | BT SIZE BT1 0.25 BT2 0.6 SOL"), "{}", c.p.bt_status());
    // bt_size moves: only a kind without its own key follows
    c.key(br#"{"bt_size": 0.4, "bt2_size": 0.6}"#);
    assert_eq!((c.d().size_of(0), c.d().size_of(1)), (400_000_000, 600_000_000), "bt1_size removed: BT1 falls back to bt_size");
    // a bad per-kind value (above --max-sol 1.0): refused, the old one stays
    c.key(br#"{"bt_size": 0.4, "bt2_size": 1.5}"#);
    assert_eq!((c.d().size_of(0), c.d().size_of(1)), (400_000_000, 600_000_000));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "bt2_size"));
    // every key removed: the start flag for both; the sizes stay named
    c.key(b"{}");
    assert_eq!((c.d().size_of(0), c.d().size_of(1), c.d().size_k, c.d().show_size), (300_000_000, 300_000_000, [None, None], true));
    let fin = c.p.bt_finish().unwrap();
    assert_eq!((fin["sizes"]["bt1"].as_u64(), fin["sizes"]["bt2"].as_u64(), fin["sizes"]["keys"]["bt1"].is_null()), (Some(300_000_000), Some(300_000_000), true));
}

/// A LIVE WINDOW TAKES ITS LIVE KIND'S SIZE AT THE ARM: both rules arm a busy token; with both kinds live the window is BT2's
/// (its size); with only BT1 live it is BT1's; the try spends it, the fill is costed at it; a later key change leaves it
#[test]
fn dip62f_bt_window_takes_its_kinds_size() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    // both live: BT2 first
    let mut c = Ctx::new(&live_flags("d62fw2", &[]));
    c.key(br#"{"bt1": "live", "bt2": "live", "bt1_size": 0.2, "bt2_size": 0.5}"#);
    let mut tk = Tk::new(1);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    let (sw, b) = (c.swin(id).unwrap(), c.swin(id).unwrap().bt.unwrap());
    assert_eq!((b.kind, b.size, sw.spend, c.p.bt_spend(id)), (1, 500_000_000, 500_000_000, Some(500_000_000)), "both armed it: BT2's size");
    let a = c.ev("presend_live_bt_arm");
    assert_eq!((a[0]["kind"].as_str(), a[0]["size"].as_u64(), a[0]["arm"]["bt1"].as_bool(), a[0]["arm"]["bt2"].as_bool()), (Some("bt2"), Some(500_000_000), Some(true), Some(true)));
    let want = pl::limit_min_out(b.rf.0, b.rf.1, 500_000_000, b.fr, b1::DROP_PRICE).unwrap();
    assert_eq!(att_plan(&b, 1002, 0), Ok((500_000_000, want.0, want.1, want.2)), "the try spends the kind's size");
    // the key moves while the window is armed: the window keeps its size (until its next armed state)
    c.key(br#"{"bt1": "live", "bt2": "live", "bt1_size": 0.2, "bt2_size": 0.9}"#);
    assert_eq!((c.swin(id).unwrap().spend, c.p.bt_spend(id), c.d().size_of(1)), (500_000_000, Some(500_000_000), 900_000_000));
    let sg = c.att(id, tk.mint, 1002, 1);
    let dumper = tk.wal();
    let e = tk.sell(dumper, 2 * S); c.tx(1002, 10, e);
    c.fill(&mut tk, 1002, 11, 500_000_000, sg);
    let p = &c.p.pos[&tk.mint];
    assert_eq!((p.spend, p.buys[0].cost), (500_000_000, 500_000_000 + 5_000 + T22_ATA_RENT), "costed at the window's size");
    let f = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((f["kind"].as_str(), f["spend"].as_u64()), (Some("bt2"), Some(500_000_000)));
    // only BT1 live: BT1's size (BT2's key is another kind's)
    let mut c = Ctx::new(&live_flags("d62fw1", &[]));
    c.key(br#"{"bt1": "live", "bt1_size": 0.2, "bt2_size": 0.5}"#);
    let mut tk = Tk::new(2);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    let b = c.swin(id).unwrap().bt.unwrap();
    assert_eq!((b.kind, b.size, c.swin(id).unwrap().spend, c.ev("presend_live_bt_arm")[0]["size"].as_u64()), (0, 200_000_000, 200_000_000, Some(200_000_000)));
    // bt2_size removed and only BT2 live: bt_size
    let mut c = Ctx::new(&live_flags("d62fw3", &[]));
    c.key(br#"{"bt2": "live", "bt_size": 0.3, "bt1_size": 0.2}"#);
    let mut tk = Tk::new(3);
    c.create(&tk, 1000);
    c.busy(&mut tk, 1001, 10, 6);
    c.clock(1002);
    let id = c.wid(&tk.mint);
    assert_eq!((c.swin(id).unwrap().bt.unwrap().kind, c.swin(id).unwrap().spend), (1, 300_000_000), "BT2 without its own key: bt_size");
}
