// ===================================================================================================================
// dip62k tests (a child of dip52_tests: its helpers): the PD7 value-list arms "pd7v6" / "pd7v4": the rule (a listed wallet's own
// buy into a bag band; v1 first; once per token; the paper's exit), the flags, the list file, the hot keys (held "live"), the
// records by kind in log and live, and OFF = dip62j
// ===================================================================================================================
use super::*;
use super::super::ps62k::{self, ctl_parse as v_parse, list_parse, VCfg};
use super::super::ps55_mh1::Kv;

fn vsim(on: [bool; 2], listed: &[Pk]) -> Sim { let mut s = Sim::new(); s.c.von = on; s.c.vlist = listed.iter().copied().collect(); s }

#[test]
fn dip62k_v_arm_bands() {
    let on = [true, true];
    assert_eq!(p7::v_arm(&on, true, true, 6.0e13, 40e9), 1, "6% of supply: V6");
    assert_eq!(p7::v_arm(&on, true, true, 5.99e13, 40e9), 2, "under 6%: V4");
    assert_eq!(p7::v_arm(&on, true, true, 4.0e13, 40e9), 2);
    assert_eq!(p7::v_arm(&on, true, true, 3.99e13, 40e9), 0, "under 4%: nothing");
    assert_eq!((p7::v_arm(&on, false, true, 9e13, 40e9), p7::v_arm(&on, true, false, 9e13, 40e9)), (0, 0), "not listed / not its own buy");
    assert_eq!((p7::v_arm(&on, true, true, 9e13, 30.9e9), p7::v_arm(&on, true, true, 9e13, 110e9), p7::v_arm(&on, true, true, 9e13, 109.9e9)), (0, 0, 1), "the curve band 31..110 SOL");
    assert_eq!((p7::v_arm(&[false, true], true, true, 9e13, 40e9), p7::v_arm(&[true, false], true, true, 5e13, 40e9)), (0, 0), "a variant switched off does not arm (and its band is not the other's)");
    assert_eq!(p7::Params::of_var(0), &p7::Params::V1);
    assert_eq!((p7::Params::of_var(1).vref_min, p7::Params::of_var(2).f, p7::Params::of_var(2).r), (0.0, 0.5, 0.5), "a variant's try: v1's cap and holder test, no dump floor");
}

/// THE RULE on the state machine: a listed wallet's own buy arms the variant of its band; v1's holder is v1's; off = nothing
#[test]
fn dip62k_rule_arms_and_paper() {
    let (h6, h4, hn, hv1) = (w(0x61), w(0x41), w(0x71), w(0x11));
    // variants off: a value-list wallet's buy arms nothing (v1 has no history of it)
    let mut s = vsim([false, false], &[h6]);
    s.setup(1, 1000, 5.0, h6, 3.3, 10);
    assert!(s.arms().is_empty());
    // on: 3.3 SOL at ~35 SOL of curve = 7.8% of supply -> V6, at its own buy; v1 refused it first (not on v1's list)
    let mut s = vsim([true, true], &[h6, h4]);
    let tok6 = s.setup(1, 1000, 5.0, h6, 3.3, 10);
    let a = s.arms();
    assert_eq!((a.len(), a[0].0, a[0].1.var, a[0].1.arm_s, a[0].1.close), (1, h6, 1, 1010, 1030), "{a:?}");
    assert!((a[0].1.bal - tok6).abs() < 1.0 && a[0].1.n == 0 && a[0].1.rate.is_none());
    assert_eq!((s.c.n_arms, s.c.n_varms), (0, [1, 0]));
    // a second buy by the same holder: armed once per token
    s.buy(1, 1011, 3, h6, 1.0, true);
    assert_eq!(s.arms().len(), 1);
    // token 2: a 1.9 SOL buy (under v1's 1.5 SOL watch size it would still be watched; 1.9 is above) = 4.6% -> V4
    s.create(2, 2000);
    for i in 0..5u8 { s.buy(2, 2001, 1 + i as u32, pre_w(i), 1.0, true); }
    s.buy(2, 2005, 9, h4, 1.9, true);
    let a = s.arms();
    assert_eq!((a.len(), a[1].0, a[1].1.var), (2, h4, 2), "{:?}", a.last());
    // token 3: a listed wallet reaches 4.4% in two small buys (each under 1.5 SOL: v1 never watches it) -> V4 at the second
    s.create(3, 3000);
    for i in 0..5u8 { s.buy(3, 3001, 1 + i as u32, pre_w(i), 1.0, true); }
    s.buy(3, 3003, 5, h4, 0.9, true);
    assert_eq!(s.arms().len(), 2, "2.2%: under the band");
    s.buy(3, 3004, 5, h4, 0.9, true);
    let a = s.arms();
    assert_eq!((a.len(), a[2].1.var, a[2].1.arm_s), (3, 2, 3004));
    // not listed: nothing; the creator: never
    s.create(4, 4000);
    for i in 0..5u8 { s.buy(4, 4001, 1 + i as u32, pre_w(i), 1.0, true); }
    s.buy(4, 4005, 9, hn, 3.3, true);
    s.c.vlist.insert(CREATOR);
    s.buy(4, 4006, 9, CREATOR, 3.3, true);
    assert_eq!(s.arms().len(), 3);
    // v1 first: a wallet on BOTH lists arms as v1 (var 0), not as a variant
    let mut s = vsim([true, true], &[hv1]);
    s.hist(hv1, 3, 0);
    s.setup(5, 5000, 5.0, hv1, 3.3, 10);
    let a = s.arms();
    assert_eq!((a.len(), a[0].1.var, s.c.n_arms, s.c.n_varms), (1, 0, 1, [0, 0]));
    // THE PAPER of a V4 window: the holder dumps -> result "dump" with the variant named and the exit 2 slots after the fill
    let mut s = vsim([true, true], &[h4]);
    s.create(6, 6000);
    for i in 0..5u8 { s.buy(6, 6001, 1 + i as u32, pre_w(i), 1.0, true); }
    let tok = s.buy(6, 6005, 9, h4, 1.9, true);
    s.sell(6, 6008, 3, h4, tok);
    s.buy(6, 6009, 1, w(0x99), 0.5, true);
    s.to(6020);
    let r = s.results();
    assert_eq!((r.len(), r[0].result, r[0].arm.var), (1, "dump", 2), "a 1.5 SOL dump (under v1's 2 SOL floor) still counts for a variant");
    let j = r[0].engine_json(0.69, 0.5);
    assert_eq!(j["variant"], "pd7v4");
    let c = r[0].cells.iter().find(|c| c.row == 5 && c.fill).expect("a paper fill right behind the dump");
    assert_eq!(j["fills"]["5|0.69"]["exit_slot"].as_u64(), Some(c.fs + 2));
    // a V6 window with no dump: "no_dump" 20 slots after the arm, never "stops qualifying"
    let mut s = vsim([true, true], &[h6]);
    s.setup(7, 7000, 5.0, h6, 3.3, 10);
    s.buy(7, 7012, 1, w(0x98), 30.0, true);     // the curve leaves v1's range: a v1 window would get a close; a variant's does not
    assert!(!s.evs.iter().any(|e| matches!(e, p7::Ev::Window { .. })));
    s.to(7040);
    let r = s.results();
    assert_eq!((r.len(), r[0].result, r[0].last, r[0].arm.var), (1, "no_dump", 7030, 1));
    assert!(r[0].engine_json(0.69, 0.5)["variant"] == "pd7v6");
}

#[test]
fn dip62k_flags_list_and_keys() {
    assert_eq!(cfg(&ON).unwrap().unwrap().v62, VCfg::default());
    let mut on: Vec<&str> = ON.to_vec(); on.extend(["--presend-live-pd7v-list", "/x/list.json"]);
    let c = cfg(&on).unwrap().unwrap();
    assert_eq!(c.v62, VCfg { list: Some("/x/list.json".into()), size: None });
    assert_eq!(c.json()["pd7v"]["list"], "/x/list.json");
    let mut sz = on.clone(); sz.extend(["--presend-live-pd7v-size-sol", "0.2"]);
    assert_eq!(cfg(&sz).unwrap().unwrap().v62.size, Some(200_000_000));
    let e = |x: &[&str]| format!("{:#}", cfg(x).err().expect("refused"));
    assert!(e(&["--presend-live-pd7v-list", "/x/list.json"]).contains("--presend-live-predl7 on"));
    let mut b = ON.to_vec(); b.extend(["--presend-live-pd7v-size-sol", "0.2"]);
    assert!(e(&b).contains("needs --presend-live-pd7v-list"));
    let mut b = on.clone(); b.extend(["--presend-live-pd7v-size-sol", "2.5"]);
    assert!(e(&b).contains("(0, 2]"));
    let mut b = on.clone(); b.extend(["--presend-live-pd7v-size-sol", "1.5"]);
    assert!(e(&b).contains("--max-sol"));
    assert!(cfg(&ON).unwrap().unwrap().json().get("pd7v").is_none());
    // the list file
    let good = format!(r#"{{"pd7v_list": 1, "built_utc": "2026-11-30T05:00:00Z", "last_slot": 475600000, "strict": ["{}", "{}"], "wide": []}}"#, b58(&w(0x61)), b58(&w(0x41)));
    let (set, meta) = list_parse(good.as_bytes()).unwrap();
    assert!(set.len() == 2 && set.contains(&w(0x61)) && meta["n"] == 2 && meta["last_slot"] == 475600000u64);
    assert!(list_parse(br#"{"strict": []}"#).unwrap_err().contains("pd7v_list"));
    assert!(list_parse(br#"{"pd7v_list": 1}"#).unwrap_err().contains("strict"));
    assert!(list_parse(br#"{"pd7v_list": 1, "strict": ["notawallet"]}"#).unwrap_err().contains("not wallets"));
    assert!(list_parse(b"{").is_err());
    // the keys
    let c = v_parse(br#"{"predl7": "live"}"#, S).unwrap();
    assert_eq!((c.mode, c.size, c.errs.len()), ([Kv::Absent, Kv::Absent], Kv::Absent, 0));
    let c = v_parse(br#"{"pd7v6": "live", "pd7v4": "off", "pd7v_size": 0.2}"#, S).unwrap();
    assert_eq!((c.mode, c.size), ([Kv::Val(Mode::Live), Kv::Val(Mode::Off)], Kv::Val(200_000_000)));
    let c = v_parse(br#"{"pd7v6": "on", "pd7v4": 1, "pd7v_size": 1.5}"#, S).unwrap();
    assert_eq!((c.mode, c.size, c.errs.len()), ([Kv::Bad, Kv::Bad], Kv::Bad, 3));
    assert!(v_parse(b"[]", S).is_err());
}

fn list_file(name: &str, ws: &[Pk]) -> String {
    let p = std::env::temp_dir().join(format!("dip62k_{name}_{}.json", std::process::id()));
    let j = serde_json::json!({"pd7v_list": 1, "built_utc": "t", "last_slot": 1, "strict": ws.iter().map(b58).collect::<Vec<_>>(), "wide": []});
    std::fs::write(&p, serde_json::to_vec(&j).unwrap()).unwrap();
    p.to_string_lossy().into_owned()
}
fn vflags(list: &str, extra: &[&'static str]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = UNG.to_vec();
    v.push("--presend-live-pd7v-list"); v.push(Box::leak(list.to_string().into_boxed_str())); v.extend(extra); v
}

/// LOG then LIVE on the probe: the records by kind, the paper, the hot keys (held "live", size), a live window with the variant's
/// size / exit / kind, its fill and realized tags; PD7 v1's own records untouched
#[test]
fn dip62k_log_and_live_windows() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (h6, h4) = (w(0x61), w(0x41));
    let lf = list_file("live", &[h6, h4]);
    let mut c = Ctx::with(cfg(&vflags(&lf, &["--presend-live-pd7v-size-sol", "0.2"])).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.contains("DIP62K PD7 VALUE-LIST ARMS: list 2 wallets")), "{:?}", c.lines);
    for k in ["pd7v6", "pd7v4"] {
        let st = c.ev(&format!("presend_live_{k}_start"));
        assert_eq!((st.len(), st[0]["wallets"].as_u64(), st[0]["mode"].as_str(), st[0]["cfg"]["size"].as_u64(), st[0]["cfg"]["size_live"].as_u64()), (1, Some(2), Some("log"), Some(350_000_000), Some(200_000_000)));
    }
    assert_eq!((c.p.fs_map().get("pd7v6"), c.p.fs_map().get("pd7v4"), c.p.fs_map().get("pd7v_size")), (Some(&serde_json::json!("log")), Some(&serde_json::json!("log")), Some(&serde_json::json!(0.2))));
    assert_eq!(c.pd().core.von, [true, true]);
    c.mode(Mode::Live);       // PD7 itself live: the variants keep their own modes
    // LOG: the V6 arm is a record of its own kind, nothing is sent
    let (mut tk, tok) = c.token(1, h6, 33 * S / 10, 10);
    let a = c.ev("presend_live_pd7v6_arm");
    assert_eq!((a.len(), a[0]["mode"].as_str(), a[0].get("w").is_none(), a[0]["holder"].as_str(), a[0]["size"].as_u64()), (1, Some("log"), true, Some(b58(&h6).as_str()), Some(350_000_000)), "{a:?}");
    assert!(c.ev("presend_live_predl7_arm").is_empty() && c.p.armed.is_empty(), "not PD7's record, no window");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE PD7-V6 WOULD-ARM") && l.contains("value list")), "{:?}", c.lines);
    // its dump: the paper result under the variant's record name
    let e = tk.sell_tok(h6, tok); c.tx(1012, 5, vec![e], vec![]);
    let e = tk.buy(w(0xF2), S / 2); c.tx(1013, 3, vec![e], vec![]);
    c.clock(1024);
    let r = c.ev("presend_live_pd7v6_result");
    assert_eq!((r.len(), r[0]["result"].as_str(), r[0]["variant"].as_str(), r[0]["mode"].as_str()), (1, Some("dump"), Some("pd7v6"), Some("log")), "{r:?}");
    assert!(c.ev("presend_live_predl7_result").is_empty());
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE PD7-V6 RESULT")));
    // THE KEYS: "live" at the run's first read is held; "log" then "live" goes live; the size key
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v6": "live", "pd7v4": "live"}"#, S), "test"); c.pump();
    assert_eq!((c.pd().v.mode, c.pd().v.held), ([Mode::Log, Mode::Log], [true, true]));
    assert_eq!(c.lines.iter().filter(|l| l.contains("HELD at log")).count(), 2);
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v6": "log", "pd7v4": "log"}"#, S), "test");
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v6": "live", "pd7v4": "off", "pd7v_size": 0.25}"#, S), "test"); c.pump();
    assert_eq!((c.pd().v.mode, c.pd().v.size, c.pd().core.von), ([Mode::Live, Mode::Off], 250_000_000, [true, false]));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["dip62k"]["pd7v6"] == "live" && r["dip62k"]["pd7v4"] == "off" && r["dip62k"]["pd7v_size"] == 0.25));
    assert_eq!(c.p.fs_map().get("pd7v6"), Some(&serde_json::json!("live")));
    // LIVE: token 2, the listed wallet buys 7.8%: a real PD7-style window of kind "pd7v6" at the variant's size
    let mut t2 = Tk::new(2);
    c.launches.push(t2.launch.clone());
    let dev = t2.buy(CREATOR, 3 * S / 10);
    c.tx(1030, 1, vec![dev], vec![t2.create()]);
    for i in 0..5u8 { let e = t2.buy(w(0xE0 + i), S); c.tx(1031, 2 + i as u64, vec![e], vec![]); }
    let e = t2.buy(h6, 33 * S / 10); c.tx(1040, 50, vec![e], vec![]);
    let a = c.ev("presend_live_pd7v6_arm");
    let id = a[1]["w"].as_u64().expect("armed live");
    assert_eq!((a[1]["mode"].as_str(), a[1]["size_live"].as_u64()), (Some("live"), Some(250_000_000)));
    let sw = c.swin(id).unwrap();
    assert_eq!((sw.spend, sw.pd7.as_ref().unwrap().var, sw.en_slot), (250_000_000, 1, 1060));
    assert_eq!((c.p.pd7_kind(id), c.p.pd7_exit(id), c.p.pd7_w(id), c.p.pd7_spend(id)), ("pd7v6", Some((1, 0)), true, Some(250_000_000)));
    assert!(c.lines.iter().any(|l| l.contains(&format!("PRESEND LIVE PD7-V6 ARM w{id}"))));
    // a V4-size buy while "pd7v4" is off: nothing at all
    let mut t3 = Tk::new(3);
    c.launches.push(t3.launch.clone());
    let dev = t3.buy(CREATOR, 3 * S / 10);
    c.tx(1041, 1, vec![dev], vec![t3.create()]);
    for i in 0..5u8 { let e = t3.buy(w(0xE0 + i), S); c.tx(1042, 2 + i as u64, vec![e], vec![]); }
    let e = t3.buy(h4, 19 * S / 10); c.tx(1043, 50, vec![e], vec![]);
    assert!(c.ev("presend_live_pd7v4_arm").is_empty());
    // the fill of the live V6 window: the fill / realized records and the REALIZED line's tag carry the kind
    let sg = c.att(id, t2.mint, 1041);
    c.clock(1042);
    let e = t2.buy(USER, 246_913_580);
    c.tx_as(1042, 40, sg, Some(USER), vec![e], vec![]);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str(), f[0]["spend"].as_u64(), f[0]["predl7"]["variant"].as_str()), (1, Some("pd7v6"), Some(250_000_000), Some("pd7v6")), "{f:?}");
    let dz = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id).unwrap();
    assert_eq!((dz["why"].as_str(), dz["kind"].as_str()), (Some("filled"), Some("pd7v6")));
    c.clock(1043);
    let x = c.ev("presend_live_exit");
    assert_eq!((x.len(), x[0]["why"].as_str(), x[0]["slots_held"].as_i64()), (1, Some("time-limit"), Some(1)), "V6: 1 slot after the fill: {x:?}");
    // the status and run_end parts
    let st = c.p.status();
    assert!(st.contains("DIP62K list 2 wallets") && st.contains("PD7-V6 LIVE: arms 2") && st.contains("live windows 1 fills 1") && st.contains("PD7-V4 OFF"), "{st}");
    let fin = c.p.v62_finish().unwrap();
    assert_eq!((fin["pd7v6"]["arms"].as_u64(), fin["pd7v6"]["live_fills"].as_u64(), fin["pd7v6"]["paper_row10"]["fills"].as_u64().is_some(), fin["list_n"].as_u64()), (Some(2), Some(1), true, Some(2)));
    // PD7's own counters saw none of it
    assert!(c.p.status().contains("PD7 LIVE") && c.pd().core.n_arms == 0);
    // leaving live ends an armed live window of that variant
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v6": "live", "pd7v4": "off", "pd7v_size": 0.25}"#, S), "test");
    let _ = std::fs::remove_file(&lf);
}

/// the list file is re-read when it changes; a bad file keeps the old list
#[test]
fn dip62k_list_reload() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let lf = list_file("reload", &[w(0x61)]);
    let mut c = Ctx::with(cfg(&vflags(&lf, &[])).unwrap().unwrap());
    assert_eq!((c.pd().v.list_n, c.pd().core.vlist.len()), (1, 1));
    std::fs::write(&lf, serde_json::to_vec(&serde_json::json!({"pd7v_list": 1, "strict": [b58(&w(0x61)), b58(&w(0x62)), b58(&w(0x63))]})).unwrap()).unwrap();
    c.p.v62_list_check(true); c.pump();
    assert_eq!((c.pd().v.list_n, c.pd().core.vlist.len()), (3, 3));
    assert!(c.ev("presend_live_pd7v_list").iter().any(|r| r["ok"] == true && r["n"] == 3 && r["was"] == 1));
    std::fs::write(&lf, b"{not json").unwrap();
    c.p.v62_list_check(true); c.pump();
    assert_eq!((c.pd().v.list_n, c.pd().core.vlist.len(), c.pd().v.list_errs), (3, 3, 1), "a bad file: the old list stays");
    assert!(c.lines.iter().any(|l| l.contains("VALUE LIST NOT loaded")));
    let _ = std::fs::remove_file(&lf);
}

/// OFF (no list flag): no kind, no record, no key, no status part; the keys in the control file are ignored
#[test]
fn dip62k_off_is_dip62j() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&UNG);
    assert!(!c.lines.iter().any(|l| l.contains("DIP62K")));
    assert_eq!((c.pd().core.von, c.pd().v.on()), ([false, false], false));
    c.p.v62_ctl_apply(v_parse(br#"{"pd7v6": "live", "pd7v_size": 0.2}"#, S), "test"); c.pump();
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip62k").is_none()));
    c.mode(Mode::Live);
    let _ = c.token(1, w(0x61), 33 * S / 10, 10);
    assert!(c.recs.iter().all(|r| !r["ev"].as_str().unwrap_or("").contains("pd7v")));
    assert!(c.p.fs_map().get("pd7v6").is_none() && !c.p.status().contains("DIP62K") && c.p.v62_finish().is_none());
}

// dip63: the pd7v6 / pd7v4 live exit hot keys (a child of this one: its helpers)
#[path = "dip63_pd7v_tests.rs"]
mod dip63_pd7v;
