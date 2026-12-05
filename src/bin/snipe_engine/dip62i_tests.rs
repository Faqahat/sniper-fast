// ===================================================================================================================
// dip62i tests (a child of dip52_tests: its helpers): the PD7 rival gate "pd7_rival" - log at the start, live by the hot key only;
// the per-try verdict (rivals <= max in the slots before the signing slot), fail open, the window's copy at the arm and after a
// rival fails, the records, the held "live", the T2 rival gate untouched, off = dip62h's records
// ===================================================================================================================
use super::*;
use super::super::ps62i::{self, ctl_parse as rv_parse, gate as rv_gate, RMode, RvCfg, Rv7, ShRv};
use super::super::ps55_mh1::Kv;
use super::super::psrival49::{RgSnap, ShRg};

const RG: [&str; 2] = ["--presend-live-rival-gate", "0:2:1"];
fn flags(extra: &[&'static str]) -> Vec<&'static str> { let mut v: Vec<&'static str> = UNG.to_vec(); v.extend(RG); v.extend(extra); v }

#[test]
fn dip62i_flags() {
    // off by default (with and without the T2 rival gate)
    assert_eq!(cfg(&ON).unwrap().unwrap().rv62, RvCfg::off());
    assert_eq!(cfg(&flags(&[])).unwrap().unwrap().rv62, RvCfg::off());
    assert_eq!(cfg(&flags(&["--presend-live-pd7-rival", "off"])).unwrap().unwrap().rv62, RvCfg::off());
    // log: the study's threshold; its own
    assert_eq!(cfg(&flags(&["--presend-live-pd7-rival", "log"])).unwrap().unwrap().rv62, RvCfg { on: true, max: 4 });
    assert_eq!(cfg(&flags(&["--presend-live-pd7-rival", "log", "--presend-live-pd7-rival-max", "2"])).unwrap().unwrap().rv62, RvCfg { on: true, max: 2 });
    assert_eq!(cfg(&flags(&["--presend-live-pd7-rival", "log", "--presend-live-pd7-rival-max", "0"])).unwrap().unwrap().rv62.max, 0);
    // refused: live at the start; a bad mode / threshold; the threshold alone; without PD7; without the rival tap
    let e = |x: &[&str]| format!("{:#}", cfg(x).err().expect("refused"));
    assert!(e(&flags(&["--presend-live-pd7-rival", "live"])).contains("hot key"));
    assert!(e(&flags(&["--presend-live-pd7-rival", "on"])).contains("off | log"));
    assert!(e(&flags(&["--presend-live-pd7-rival", "log", "--presend-live-pd7-rival-max", "16"])).contains("0..15"));
    assert!(e(&flags(&["--presend-live-pd7-rival", "log", "--presend-live-pd7-rival-max", "x"])).contains("0..15"));
    assert!(e(&flags(&["--presend-live-pd7-rival-max", "3"])).contains("needs --presend-live-pd7-rival log"));
    assert!(e(&["--presend-live-rival-gate", "0:2:1", "--presend-live-pd7-rival", "log"]).contains("--presend-live-predl7 on"));
    let mut no_tap: Vec<&str> = UNG.to_vec(); no_tap.extend(["--presend-live-pd7-rival", "log"]);
    assert!(e(&no_tap).contains("--presend-live-rival-gate"));
    assert!(e(&flags(&["--presend-live-pd7-rival"])).contains("needs a value"));
    // the start record names it only when on
    assert!(cfg(&flags(&[])).unwrap().unwrap().json().get("pd7_rival").is_none());
    assert_eq!(cfg(&flags(&["--presend-live-pd7-rival", "log"])).unwrap().unwrap().json()["pd7_rival"], serde_json::json!({"mode": "log", "max": 4}));
}

#[test]
fn dip62i_control_key_parse() {
    let c = rv_parse(br#"{"predl7": "live"}"#).unwrap();
    assert_eq!((c.mode, c.max, c.errs.len()), (Kv::Absent, Kv::Absent, 0));
    let c = rv_parse(br#"{"pd7_rival": null, "pd7_rival_max": null}"#).unwrap();
    assert_eq!((c.mode, c.max), (Kv::Absent, Kv::Absent));
    for (s, m) in [("off", RMode::Off), ("log", RMode::Log), ("live", RMode::Live)] {
        assert_eq!(rv_parse(format!(r#"{{"pd7_rival": "{s}", "pd7_rival_max": 3}}"#).as_bytes()).unwrap(), ps62i::Ctl { mode: Kv::Val(m), max: Kv::Val(3), errs: vec![] });
    }
    assert_eq!(rv_parse(br#"{"pd7_rival_max": 0}"#).unwrap().max, Kv::Val(0));
    assert_eq!(rv_parse(br#"{"pd7_rival_max": 15}"#).unwrap().max, Kv::Val(15));
    for bad in [&br#"{"pd7_rival": "on"}"#[..], br#"{"pd7_rival": true}"#, br#"{"pd7_rival": 1}"#] {
        let c = rv_parse(bad).unwrap();
        assert_eq!((c.mode, c.errs.len(), c.errs[0].0), (Kv::Bad, 1, "pd7_rival"), "{}", String::from_utf8_lossy(bad));
    }
    for bad in [&br#"{"pd7_rival_max": 16}"#[..], br#"{"pd7_rival_max": -1}"#, br#"{"pd7_rival_max": 2.5}"#, br#"{"pd7_rival_max": "4"}"#] {
        let c = rv_parse(bad).unwrap();
        assert_eq!((c.max, c.errs.len(), c.errs[0].0), (Kv::Bad, 1, "pd7_rival_max"), "{}", String::from_utf8_lossy(bad));
    }
    assert!(rv_parse(b"[1]").is_err() && rv_parse(b"{").is_err());
}

fn snap(on: bool, payers: &[(u64, u64)]) -> RgSnap { let mut s = RgSnap::default(); s.on = on; for (p, slot) in payers { s.add(*p, *slot); } s }

/// THE RULE on the sender's values: rivals in [s - N, s - 1] <= max; log sends, live withholds; fail open; never a probe / an off window
#[test]
fn dip62i_gate_rule() {
    let (sh, rg) = (ShRv::default(), ShRg::default());
    let now = 100_000_000_000u64;
    rg.last_fail.store(now - 1_000_000_000, Ordering::Relaxed);
    // 5 payers failed in slots 990..=994; one of them again at 1000
    let s5 = snap(true, &[(1, 990), (2, 991), (3, 992), (4, 993), (5, 994), (5, 1000)]);
    // off (no flag / the key "off"): nothing
    assert_eq!(rv_gate(&sh, &rg, &s5, false, 1001, now), None);
    sh.set(RMode::Log, 4, 20);
    // a window armed with the gate off / a probe: nothing
    assert_eq!(rv_gate(&sh, &rg, &snap(false, &[(1, 990)]), false, 1001, now), None);
    assert_eq!(rv_gate(&sh, &rg, &s5, true, 1001, now), None);
    // signed at 1001: slots 981..=1000 -> 5 rivals > 4: passes
    assert_eq!(rv_gate(&sh, &rg, &s5, false, 1001, now), Some(Rv7 { rivals: 5, max: 4, live: false, would: false, open: None }));
    // signed at 1011: slots 991..=1010 -> payer 1 (990) is out: 4 rivals <= 4: blocked; log = sent
    let v = rv_gate(&sh, &rg, &s5, false, 1011, now).unwrap();
    assert_eq!((v.rivals, v.would, v.withhold()), (4, true, false));
    assert_eq!(v.json(), serde_json::json!({"rivals": 4, "max": 4, "on": "log", "blocked": true}));
    // a fail in the signing slot itself is not counted (the slots BEFORE it): payer 5's 1000 at s = 1000 falls back to its 994
    assert_eq!(rv_gate(&sh, &rg, &s5, false, 1000, now).unwrap().rivals, 5);
    assert_eq!(rv_gate(&sh, &rg, &snap(true, &[(9, 1000)]), false, 1000, now).unwrap().rivals, 0);
    // no rival at all: blocked at every threshold, 0 included
    sh.set(RMode::Log, 0, 20);
    assert!(rv_gate(&sh, &rg, &snap(true, &[]), false, 1001, now).unwrap().would);
    assert!(!rv_gate(&sh, &rg, &snap(true, &[(1, 1000)]), false, 1001, now).unwrap().would, "1 rival > 0");
    // live: the blocked try is withheld; a passing one is not
    sh.set(RMode::Live, 4, 20);
    let v = rv_gate(&sh, &rg, &s5, false, 1011, now).unwrap();
    assert!(v.live && v.would && v.withhold());
    assert_eq!(v.json()["on"], "live");
    assert!(!rv_gate(&sh, &rg, &s5, false, 1001, now).unwrap().withhold());
    // the window's slots: 5 slots back from 1001 = 996..=1000 -> payer 5 only
    sh.set(RMode::Live, 4, 5);
    assert_eq!(rv_gate(&sh, &rg, &s5, false, 1001, now).unwrap().rivals, 1);
    sh.set(RMode::Live, 4, 20);
    // fail open: a stale fail stream (none for > 60 s / none ever), a blind feed -> never withheld, the reason recorded
    rg.last_fail.store(now - 61_000_000_000, Ordering::Relaxed);
    let v = rv_gate(&sh, &rg, &s5, false, 1011, now).unwrap();
    assert_eq!((v.would, v.open, v.withhold()), (true, Some("stale"), false));
    assert_eq!(v.json()["open"], "stale");
    rg.last_fail.store(0, Ordering::Relaxed);
    assert_eq!(rv_gate(&sh, &rg, &s5, false, 1011, now).unwrap().open, Some("stale"));
    rg.last_fail.store(now - 1_000_000_000, Ordering::Relaxed);
    rg.blind.store(true, Ordering::Relaxed);
    let v = rv_gate(&sh, &rg, &s5, false, 1011, now).unwrap();
    assert_eq!((v.open, v.withhold()), (Some("blind"), false));
    rg.blind.store(false, Ordering::Relaxed);
    // the counters: [passed, withheld, would, open]
    let n: Vec<u64> = sh.n.iter().map(|x| x.load(Ordering::Relaxed)).collect();
    assert_eq!(n, vec![4, 2, 3, 3], "every judged try counted once");
    // off again: nothing
    sh.set(RMode::Off, 4, 20);
    assert_eq!(rv_gate(&sh, &rg, &s5, false, 1011, now), None);
}

/// the sender's per-window summary: only a window with a would / withheld / open try gets a record; no line
#[test]
fn dip62i_window_summary() {
    let (tx, rx) = crossbeam_channel::unbounded::<Out>();
    let mut s = ps62i::SendRv::default();
    let pass = Rv7 { rivals: 7, max: 4, live: false, would: false, open: None };
    let would = Rv7 { rivals: 2, max: 4, live: false, would: true, open: None };
    let held = Rv7 { rivals: 1, max: 4, live: true, would: true, open: None };
    let t0 = 10_000_000_000u64;
    for _ in 0..3 { s.note(1, [1u8; 32], &pass, t0); }
    s.note(2, [2u8; 32], &pass, t0); s.note(2, [2u8; 32], &would, t0); s.note(2, [2u8; 32], &would, t0);
    s.note(3, [3u8; 32], &held, t0);
    s.flush(&tx, t0 + 1_500_000_000, false);
    assert!(rx.try_iter().next().is_none(), "2 s after the window's last try");
    s.flush(&tx, t0 + 3_000_000_000, false);
    let r: Vec<serde_json::Value> = rx.try_iter().map(|o| match o { Out::Rec(v) => v, Out::Line(l) => panic!("no line: {l}") }).collect();
    assert_eq!(r.len(), 2, "the all-passed window says nothing: {r:?}");
    let w2 = r.iter().find(|x| x["w"] == 2).unwrap();
    assert_eq!((w2["ev"].as_str(), w2["kind"].as_str(), w2["mode"].as_str(), w2["tries"].as_u64(), w2["passed"].as_u64(), w2["would"].as_u64(), w2["withheld"].as_u64(), w2["rivals_min"].as_u64(), w2["rivals_max"].as_u64(), w2["max"].as_u64()),
        (Some("presend_live_pd7_rival"), Some("predl7"), Some("log"), Some(3), Some(1), Some(2), Some(0), Some(2), Some(7), Some(4)));
    let w3 = r.iter().find(|x| x["w"] == 3).unwrap();
    assert_eq!((w3["mode"].as_str(), w3["withheld"].as_u64(), w3["would"].as_u64()), (Some("live"), Some(1), Some(0)));
}

fn fail(c: &mut Ctx, slot: u64, payer: Pk, mint: Pk) {
    c.p.rg49.as_ref().unwrap().test_tx.clone().unwrap().send(arbx::feeds::RivalFail { slot, payer, keys: vec![payer, mint] }).unwrap();
}
/// the token of `Ctx::token` from slot `b` (created at b, 5 buyers at b + 1), with the rival fails `pre` (payer byte, slot) drained
/// BEFORE the holder's buy arms the window at b + 10
fn token_rivals_at(c: &mut Ctx, b: u64, k: u8, h: Pk, pre: &[(u8, u64)]) -> (Tk, u64) {
    let mut tk = Tk::new(k);
    c.launches.push(tk.launch.clone());
    let dev = tk.buy(CREATOR, 3 * S / 10);
    c.tx(b, 1, vec![dev], vec![tk.create()]);
    for i in 0..5u8 { let e = tk.buy(w(0xE0 + i), S); c.tx(b + 1, 2 + i as u64, vec![e], vec![]); }
    for (p, slot) in pre { fail(c, *slot, [*p; 32], tk.mint); }
    c.p.rg49_drain();
    let e = tk.buy(h, 33 * S / 10);
    let tok = e.tok;
    c.tx(b + 10, 50, vec![e], vec![]);
    (tk, tok)
}
fn token_rivals(c: &mut Ctx, k: u8, h: Pk, pre: &[(u8, u64)]) -> (Tk, u64) { token_rivals_at(c, 1000, k, h, pre) }

/// LOG on the probe: the copy at the arm, its refresh when a rival fails, the arm / fill / realized records, the hot keys, the held
/// "live", the T2 rival gate's own copy untouched
#[test]
fn dip62i_window_copy_records_and_keys() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x81);
    let mut c = Ctx::with(cfg(&flags(&["--presend-live-pd7-rival", "log"])).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.contains("DIP62I PD7 RIVAL GATE: LOG at the start")), "{:?}", c.lines);
    assert_eq!(c.p.fs_map().get("pd7_rival"), Some(&serde_json::json!({"mode": "log", "max": 4})));
    assert_eq!((c.p.d62i.mode, c.p.d62i.max, c.p.sh.rv7.live.load(Ordering::Relaxed)), (RMode::Log, 4, false));
    c.list(h);
    c.mode(Mode::Live);
    // two rivals (and our own fail: never counted; a fail on another mint) before the arm
    fail(&mut c, 1005, USER, [1u8; 32]);
    fail(&mut c, 1005, [0x71u8; 32], [0x99u8; 32]);
    let (mut tk, _tok) = token_rivals(&mut c, 1, h, &[(0x71, 1005), (0x72, 1009), (0x72, 1009)]);
    let a = c.ev("presend_live_predl7_arm");
    let id = a[0]["w"].as_u64().expect("armed live");
    assert_eq!(a[0]["pd7_rival"], serde_json::json!({"rivals": 2, "max": 4, "mode": "log", "blocked": true}), "the arm record: {:?}", a[0]);
    let sw = c.swin(id).unwrap();
    let x = sw.pd7.clone().unwrap();
    assert!(x.rv.on && x.rv.rivals(1011, 20) == 2, "the window's copy at the arm: {:?}", x.rv);
    assert!(!sw.rg.on, "the T2 rival gate's copy of a PD7 window is not set at the arm (dip62h)");
    let now = arbx::fast::mono_ns();
    let v = rv_gate(&c.p.sh.rv7, &c.p.sh.rg, &x.rv, false, 1011, now).unwrap();
    assert_eq!((v.rivals, v.would, v.withhold(), v.open), (2, true, false, None));
    // three more rivals fail on the mint while the window is armed: its copy follows -> 5 rivals: passes
    for p in [0x73u8, 0x74, 0x75] { fail(&mut c, 1011, [p; 32], tk.mint); }
    c.p.rg49_drain();
    let x2 = c.swin(id).unwrap().pd7.unwrap();
    assert_eq!(x2.rv.rivals(1012, 20), 5);
    let pass = rv_gate(&c.p.sh.rv7, &c.p.sh.rg, &x2.rv, false, 1012, now).unwrap();
    assert!(!pass.would);
    // the T2 gate's copy on the PD7 window after a rival failed: as dip62h (set by the T2 gate's own refresh, the gate configured)
    assert!(c.swin(id).unwrap().rg.on, "dip62h behaviour kept: the T2 gate's refresh still reaches the window");
    // the hot keys. "live" present at the run's FIRST read: held at log (said once); "log", then "live": live
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "live"}"#), "test"); c.pump();
    assert_eq!((c.p.d62i.mode, c.p.d62i.held, c.p.sh.rv7.live.load(Ordering::Relaxed)), (RMode::Log, true, false));
    assert!(c.lines.iter().any(|l| l.contains("\"pd7_rival\": \"live\" HELD at log")), "{:?}", c.lines);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "pd7_rival" && r["err"] == "held"));
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "live"}"#), "test"); c.pump();
    assert_eq!(c.p.d62i.mode, RMode::Log, "still held while the key keeps reading live");
    assert_eq!(c.lines.iter().filter(|l| l.contains("HELD at log")).count(), 1, "said once");
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "log", "pd7_rival_max": 6}"#), "test"); c.pump();
    assert_eq!((c.p.d62i.mode, c.p.d62i.max, c.p.d62i.held), (RMode::Log, 6, false));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == true && r["dip62i"]["pd7_rival_max"] == 6 && r["was"]["dip62i"]["pd7_rival_max"] == 4));
    assert_eq!(c.p.fs_map().get("pd7_rival"), Some(&serde_json::json!({"mode": "log", "max": 6})));
    // max 6 >= 5 rivals: blocked now (log: sent)
    let v6 = rv_gate(&c.p.sh.rv7, &c.p.sh.rg, &x2.rv, false, 1012, now).unwrap();
    assert_eq!((v6.rivals, v6.max, v6.would, v6.withhold()), (5, 6, true, false));
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "live", "pd7_rival_max": 6}"#), "test"); c.pump();
    assert_eq!((c.p.d62i.mode, c.p.sh.rv7.live.load(Ordering::Relaxed)), (RMode::Live, true));
    assert!(c.lines.iter().any(|l| l.contains("dip62i: pd7_rival log -> live") && l.contains("WITHHELD")), "{:?}", c.lines);
    assert!(rv_gate(&c.p.sh.rv7, &c.p.sh.rg, &x2.rv, false, 1012, now).unwrap().withhold(), "live: the blocked try is withheld");
    // a bad value: refused, the old one stays; the keys absent: back to the start values (log, 4)
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "on", "pd7_rival_max": 99}"#), "test"); c.pump();
    assert_eq!((c.p.d62i.mode, c.p.d62i.max, c.p.d62i.ctl_errors), (RMode::Live, 6, 2));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "pd7_rival_max"));
    c.p.rv62_ctl_apply(rv_parse(b"{}"), "test"); c.pump();
    assert_eq!((c.p.d62i.mode, c.p.d62i.max, c.p.sh.rv7.live.load(Ordering::Relaxed)), (RMode::Log, 4, false));
    // the fill: its try's verdict on the fill record and on the realized record
    let mut sg = [0u8; 64]; sg[0] = 0xD6; sg[1] = 0x62;
    c.atx.send(Att { sp: None, w: id, n: 2, mint: tk.mint, sig: sg, tag: pl::PS_TAG | 0x62, path: "helius-ps".into(), client: "JitoLabs".into(), slot: 1012, deadline: 1013,
        lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (1012, 0, 0), t_send: 1012 * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
        tip: 200_000, wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: Some(v) }).unwrap();
    c.p.drain_atts(); c.pump();
    c.clock(1013);
    let e = tk.buy(USER, 345_679_012);
    c.tx_as(1013, 40, sg, Some(USER), vec![e], vec![]);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str()), (1, Some("predl7")), "{f:?}");
    assert_eq!(f[0]["pd7_rival"], serde_json::json!({"rivals": 2, "max": 4, "on": "log", "blocked": true}));
    c.p.rec(serde_json::json!({"ev": "presend_live_realized", "w": id, "pnl": 1})); c.pump();
    assert_eq!(c.ev("presend_live_realized")[0]["pd7_rival"], serde_json::json!({"rivals": 2, "max": 4, "on": "log", "blocked": true}));
    c.p.rec(serde_json::json!({"ev": "presend_live_realized", "w": id + 77, "pnl": 1})); c.pump();
    assert!(c.ev("presend_live_realized")[1].get("pd7_rival").is_none(), "another window's realized record: nothing");
    // the status part and run_end
    let st = c.p.status();
    assert!(st.contains("DIP62I PD7 RIVAL LOG max 4: arms 1 (blocked 1)") && st.contains("fills 1 (blocked 1)"), "{st}");
    let fin = c.p.rv62_finish().unwrap();
    assert_eq!((fin["pd7_rival"].as_str(), fin["pd7_rival_max"].as_u64(), fin["arms"].as_u64(), fin["fills_blocked"].as_u64(), fin["slots"].as_u64()), (Some("log"), Some(4), Some(1), Some(1), Some(20)));
    // off by the key: a window armed now is not judged; back to log: the next arm is
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "off"}"#), "test"); c.pump();
    assert_eq!(rv_gate(&c.p.sh.rv7, &c.p.sh.rg, &x2.rv, false, 1012, now), None);
    assert!(!c.p.rv62_snap(&tk.mint).on && c.p.rv62_arm(&tk.mint, 1012).is_none());
}

/// OFF (no flag): nothing of the gate - no field on the arm record, no copy, no filter-state key, no status part, no run_end part;
/// and the flag alone changes no try: the gate in LOG never withholds
#[test]
fn dip62i_off_is_dip62h() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x81);
    let mut c = Ctx::with(cfg(&flags(&[])).unwrap().unwrap());
    assert!(!c.lines.iter().any(|l| l.contains("DIP62I")));
    c.list(h);
    c.mode(Mode::Live);
    let (tk, _) = token_rivals(&mut c, 1, h, &[(0x71, 1005)]);
    let a = c.ev("presend_live_predl7_arm");
    let id = a[0]["w"].as_u64().expect("armed live");
    assert!(a[0].get("pd7_rival").is_none());
    let x = c.swin(id).unwrap().pd7.unwrap();
    assert!(!x.rv.on && x.rv.n == 0, "no copy without the flag");
    assert_eq!(rv_gate(&c.p.sh.rv7, &c.p.sh.rg, &x.rv, false, 1011, arbx::fast::mono_ns()), None);
    fail(&mut c, 1011, [0x73u8; 32], tk.mint);
    c.p.rg49_drain();
    assert!(!c.swin(id).unwrap().pd7.unwrap().rv.on, "a rival's fail does not start a copy");
    // the keys in the control file without the flag: ignored (no record, no line)
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "live", "pd7_rival_max": 2}"#), "test"); c.pump();
    assert_eq!((c.p.d62i.mode, c.p.sh.rv7.spec.load(Ordering::Relaxed)), (RMode::Off, 0));
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip62i").is_none()));
    assert!(c.p.fs_map().get("pd7_rival").is_none() && !c.p.status().contains("DIP62I") && c.p.rv62_finish().is_none());
}

/// THE SENDER THREAD (dry): a live PD7 window's tries carry the gate's verdict; LOG sends every try (blocked or not); LIVE withholds
/// the blocked ones (counted "pd7_rival_withheld", no attempt record) and sends again once enough rivals fail on the mint
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip62i_sender_thread_log_then_live() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // slots far above any real one (the sender's clock is max(the feed's slot, a process-wide one other tests may move))
    const B: u64 = 30_000_000_000;
    let h = w(0x81);
    let mut c = Ctx::with(cfg(&flags(&["--presend-live-pd7-rival", "log", "--presend-live-dry"])).unwrap().unwrap());
    assert!(c.p.cfg.dry);
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let user = key.verifying_key().to_bytes();
    let pc: arbx::config::SendPath = toml::from_str("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n").unwrap();
    let (paths, _) = send::Paths::new(&[pc], send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), vec![RouteP { path: paths.list[0].clone(), fast: None, bucket: send::TokenBucket::new(40.0, 10) }]);
    let sc = SCfg { cfg: c.p.cfg.clone(), user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    c.list(h);
    c.mode(Mode::Live);
    let (sh, out) = (c.p.sh.clone(), c.p.out.clone());
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let skips = |sh: &Shared, why: &str| sh.skips.lock().unwrap().get(why).copied().unwrap_or(0);
    let wait = |c: &mut Ctx, what: &str, f: &dyn Fn(&Ctx) -> bool| { let t = Instant::now(); loop { c.pump(); if f(c) { return; } if t.elapsed() > Duration::from_secs(8) { panic!("timed out: {what}: skips {:?}", c.p.sh.skips.lock().unwrap()); } std::thread::sleep(Duration::from_millis(5)); } };
    // LOG: two rivals before the arm -> every try is sent and says "blocked"
    let (tk, _) = token_rivals_at(&mut c, B, 1, h, &[(0x71, B + 5), (0x72, B + 9)]);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().expect("armed live");
    let tries = |c: &Ctx| -> Vec<serde_json::Value> { c.ev("presend_attempt").into_iter().filter(|r| r["w"] == id).collect() };
    wait(&mut c, "three tries in log", &|c| tries(c).len() >= 3);
    for r in tries(&c).iter().take(3) {
        assert_eq!((r["kind"].as_str(), r["dry"].as_bool()), (Some("predl7"), Some(true)), "{r}");
        assert_eq!(r["pd7_rival"], serde_json::json!({"rivals": 2, "max": 4, "on": "log", "blocked": true}), "{r}");
    }
    assert_eq!(skips(&sh, ps62i::SKIP), 0, "log withholds nothing");
    // LIVE by the hot key (the first read says "log", then "live"): the blocked tries stop, each counted
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "log"}"#), "test");
    c.p.rv62_ctl_apply(rv_parse(br#"{"pd7_rival": "live"}"#), "test");
    c.pump();
    assert_eq!(c.p.d62i.mode, RMode::Live);
    wait(&mut c, "withheld tries", &|c| skips(&c.p.sh, ps62i::SKIP) >= 3);
    c.pump();
    let n_live0 = tries(&c).len();
    std::thread::sleep(Duration::from_millis(200));
    c.pump();
    assert!(tries(&c).len() <= n_live0 + 1, "no attempt while blocked in live (one could be in the pass): {} -> {}", n_live0, tries(&c).len());
    assert!(tries(&c).iter().all(|r| r["pd7_rival"]["on"] == "log" || r["pd7_rival"]["blocked"] == false), "a blocked live try is never an attempt");
    // five rivals now (three more fail): the window's copy follows and the tries go again, in live, not blocked
    for p in [0x73u8, 0x74, 0x75] { fail(&mut c, B + 9, [p; 32], tk.mint); }
    c.p.rg49_drain();
    wait(&mut c, "a passing live try", &|c| tries(c).iter().any(|r| r["pd7_rival"]["on"] == "live"));
    let r = tries(&c).into_iter().find(|r| r["pd7_rival"]["on"] == "live").unwrap();
    assert_eq!(r["pd7_rival"], serde_json::json!({"rivals": 5, "max": 4, "on": "live", "blocked": false}), "{r}");
    // the window's summary record (no line): it had would / withheld tries
    sh.wins.lock().unwrap().clear();
    wait(&mut c, "the window's summary", &|c| c.ev("presend_live_pd7_rival").iter().any(|r| r["w"] == id));
    let s = c.ev("presend_live_pd7_rival").into_iter().find(|r| r["w"] == id).unwrap();
    assert!(s["would"].as_u64().unwrap() >= 3 && s["withheld"].as_u64().unwrap() >= 3 && s["passed"].as_u64().unwrap() >= 1 && s["rivals_min"] == 2 && s["rivals_max"] == 5, "{s}");
    assert!(!c.lines.iter().any(|l| l.contains("PRESEND LIVE PD7 RIVAL")), "a record only");
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    assert!(sh.exited.load(Ordering::SeqCst));
    let st = c.p.status();
    assert!(st.contains("DIP62I PD7 RIVAL LIVE max 4"), "{st}");
}
