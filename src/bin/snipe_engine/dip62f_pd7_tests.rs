// ===================================================================================================================
// dip62f tests, the PD7 half (a child of dip52_tests): the hot key "predl7_size": (0, 2] SOL and never above --max-sol; absent =
// the start value; windows ARMED after the change; the armed window / the open position keep their size; the paper keeps the
// start size; unused = dip62e's records
// ===================================================================================================================
use super::*;

#[test]
fn dip62f_predl7_size_key_parse() {
    assert_eq!(ctl_parse_size(br#"{"predl7": "live"}"#, S), Ok(None));
    assert_eq!(ctl_parse_size(br#"{"predl7_size": null}"#, S), Ok(None));
    assert_eq!(ctl_parse_size(br#"{"predl7_size": 0.7, "whale": "live"}"#, S), Ok(Some(700_000_000)));
    assert_eq!(ctl_parse_size(br#"{"predl7_size": 1}"#, S), Ok(Some(1_000_000_000)));
    assert_eq!(ctl_parse_size(br#"{"predl7_size": 2.0}"#, 5 * S), Ok(Some(2_000_000_000)), "the ceiling is 2 SOL");
    for bad in [&br#"{"predl7_size": 1.01}"#[..], br#"{"predl7_size": 0}"#, br#"{"predl7_size": -0.5}"#, br#"{"predl7_size": "0.5"}"#, br#"{"predl7_size": true}"#] {
        assert!(ctl_parse_size(bad, S).is_err(), "{}", String::from_utf8_lossy(bad));
    }
    assert!(ctl_parse_size(br#"{"predl7_size": 2.01}"#, 5 * S).is_err());
    assert!(ctl_parse_size(br#"{"predl7_size": 1.2}"#, S).unwrap_err().contains("--max-sol"));
}

/// the key on the probe: accepted / refused / absent; the next arm only; the fill's cost; the paper's size unchanged
#[test]
fn dip62f_predl7_size_applies_to_the_next_arm_only() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (h, h2) = (w(0x81), w(0x82));
    let mut c = Ctx::with(cfg_p(&["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on", "--presend-live-predl7-size-sol", "0.5", "--presend-live-predl7-k", "9"],
        arbx::presend::Params { whale_pct: 12.0, exit_slots: 6, tp: 0.10, sl: 0.20, ..Default::default() }).unwrap().unwrap());
    c.list(h); c.list(h2);
    c.mode(Mode::Live);
    assert_eq!((c.pd().size_live, c.pd().size_cap, c.pd().cfg.size), (500_000_000, 1_000_000_000, 500_000_000), "the start value; the ceiling = --max-sol");
    assert!(c.p.fs_map().get("predl7_size").is_none(), "unused: dip62e's filter state");
    // absent: nothing; a raise above the start: accepted
    c.p.pd7_size_apply(ctl_parse_size(br#"{"predl7": "live"}"#, S), "test"); c.pump();
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip62f").is_none()));
    c.p.pd7_size_apply(ctl_parse_size(br#"{"predl7_size": 0.7}"#, S), "test"); c.pump();
    assert_eq!(c.pd().size_live, 700_000_000);
    let m = c.ev("presend_live_ledger_mode");
    assert!(m.iter().any(|r| r["ok"] == true && r["dip62f"]["predl7_size"] == 0.7 && r["was"]["dip62f"]["predl7_size"] == 0.5), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("dip62f: predl7_size 0.5 -> 0.7 SOL")), "{:?}", c.lines);
    assert_eq!(c.p.fs_map().get("predl7_size").and_then(|v| v.as_f64()), Some(0.7));
    // refused (above --max-sol): stays
    c.p.pd7_size_apply(ctl_parse_size(br#"{"predl7_size": 1.5}"#, S), "test"); c.pump();
    assert_eq!(c.pd().size_live, 700_000_000);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "predl7_size" && r["kept"] == 0.7));
    // an arm at 0.7: the sender's window, the record ("size" stays the paper's 0.5)
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let a = c.ev("presend_live_predl7_arm");
    let id = a[0]["w"].as_u64().expect("armed live");
    assert_eq!((c.swin(id).unwrap().spend, c.p.pd7_spend(id), a[0]["size"].as_u64(), a[0]["size_live"].as_u64()), (700_000_000, Some(700_000_000), Some(500_000_000), Some(700_000_000)));
    // the key moves down: the armed window keeps 0.7; a window armed after it takes 0.3
    c.p.pd7_size_apply(ctl_parse_size(br#"{"predl7_size": 0.3}"#, S), "test"); c.pump();
    assert_eq!((c.pd().size_live, c.swin(id).unwrap().spend, c.p.pd7_spend(id)), (300_000_000, 700_000_000, Some(700_000_000)));
    let mut t2 = Tk::new(2);
    c.launches.push(t2.launch.clone());
    let dev = t2.buy(CREATOR, 3 * S / 10);
    c.tx(1011, 1, vec![dev], vec![t2.create()]);
    for i in 0..5u8 { let e = t2.buy(w(0xE0 + i), S); c.tx(1012, 2 + i as u64, vec![e], vec![]); }
    let e = t2.buy(h2, 33 * S / 10); c.tx(1021, 50, vec![e], vec![]);
    let a2 = c.ev("presend_live_predl7_arm").into_iter().find(|r| r["mint"] == b58(&t2.mint)).expect("the second arm");
    let id2 = a2["w"].as_u64().expect("armed live");
    assert_eq!((c.swin(id2).unwrap().spend, c.p.pd7_spend(id2), a2["size_live"].as_u64(), c.p.pd7_spend(id)), (300_000_000, Some(300_000_000), Some(300_000_000), Some(700_000_000)));
    // the first window fills: costed at ITS 0.7
    c.clock(1022);
    let e = tk.sell_tok(h, tok * 3 / 10); c.tx(1022, 5, vec![e], vec![]);
    let sg = c.att(id, tk.mint, 1022);
    c.clock(1023);
    let e = tk.buy(USER, 691_358_024);
    c.tx_as(1023, 40, sg, Some(USER), vec![e], vec![]);
    let f = c.ev("presend_live_fill").pop().expect("filled");
    assert_eq!((f["kind"].as_str(), f["spend"].as_u64(), c.p.pos[&tk.mint].spend, c.p.pos[&tk.mint].buys[0].cost), (Some("predl7"), Some(700_000_000), 700_000_000, 700_000_000 + 5_000 + 200_000 + T22_ATA_RENT));
    // absent: back to the start value; the filter state drops the key; the paper never moved
    c.p.pd7_size_apply(Ok(None), "test"); c.pump();
    assert_eq!((c.pd().size_live, c.pd().cfg.size), (500_000_000, 500_000_000));
    assert!(c.p.fs_map().get("predl7_size").is_none());
}
