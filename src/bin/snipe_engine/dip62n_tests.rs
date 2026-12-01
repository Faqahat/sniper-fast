// ===================================================================================================================
// dip62m part 3 tests (a child of dip52_tests: its helpers):
//   A  the "botdepth" key read by two readers: a spec there no longer stops the ledger reader's other keys; a bad key is
//      refused alone; "botdepth_mode" and the old spelling; the filter state shows the spec AND the mode
//   B  the older arms' new hot keys (psctl47 KEYS2): parse, ranges, apply, absent = start, bad = kept, the filter state only
//      when not the start's; the kill switch / profit lock keys (ps62n.rs): lower risk at once, a raise in two steps, the
//      cancel, the caps, no key = nothing
// ===================================================================================================================
use super::*;
use super::super::ps62n::{self, step, Step};
use super::super::psctl47::{ctl47_parse, sender_sync, KEYS2};

fn tmpf(name: &str, body: &str) -> String {
    let p = std::env::temp_dir().join(format!("dip62n-{}-{name}", std::process::id()));
    std::fs::write(&p, body).unwrap();
    p.to_string_lossy().to_string()
}

#[test]
fn dip62n_botdepth_key_two_readers() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // the ledger reader's parse: a spec is no mode (and no error); "botdepth_mode" is the mode's key; the old spelling works
    let p = |s: &str| psbd::ctl_parse_bd(s.as_bytes());
    assert_eq!((p(r#"{"botdepth": "3:100"}"#), p(r#"{"botdepth": "live"}"#), p(r#"{"botdepth": "log"}"#), p("{}")), (Ok(None), Ok(Some(true)), Ok(Some(false)), Ok(None)));
    assert_eq!((p(r#"{"botdepth": "3:100", "botdepth_mode": "log"}"#), p(r#"{"botdepth_mode": "live"}"#), p(r#"{"botdepth": "log", "botdepth_mode": "live"}"#)), (Ok(Some(false)), Ok(Some(true)), Ok(Some(true))));
    assert!(p(r#"{"botdepth": "maybe"}"#).is_err() && p(r#"{"botdepth_mode": "3:100"}"#).is_err() && p(r#"{"botdepth": 3}"#).is_err());
    // the other keys of the same reader parse on their own
    assert_eq!((pshl::ctl_parse_s2(br#"{"botdepth": "3:100", "skip2": "live", "whale": "log"}"#), pshl::ctl_parse(br#"{"botdepth": "3:100", "skip2": "live", "whale": "log"}"#)), (Ok(Some(true)), Ok([false, true])));
    // ON THE PROBE: production's file ("botdepth" = the spec) with other keys: they are applied (before: the whole read failed)
    let l = std::env::temp_dir().join(format!("dip62n-{}-nolist.json", std::process::id())).to_string_lossy().to_string();
    let bl = tmpf("bl.json", &serde_json::json!({"version": 3, "wallets": [{"w": b58(&w(0x4B)), "why": "test"}]}).to_string());
    let ctl = tmpf("ctl.json", r#"{"botdepth": "3:100", "blocklist_send": "log", "whale": "log"}"#);
    let mut c = Ctx::new(&["--presend-live-botdepth", "2:100", "--presend-live-botdepth-list", &l, "--presend-live-botdepth-allow-log", "--presend-live-blocklist", &bl, "--presend-live-ledger-control", &ctl]);
    c.p.sh.bd.live.store(true, Ordering::SeqCst);       // the gate's start mode in a run: live
    c.p.ledger_ctl_open(); c.pump();
    assert_eq!((c.p.hls.live, c.p.sh.bl_send_live.load(Ordering::SeqCst), c.p.sh.bd.live.load(Ordering::SeqCst)), ([false, true], false, true), "whale log and blocklist_send log applied; the bot depth mode untouched");
    assert!(!c.lines.iter().any(|l| l.contains("NOT read")) && c.ev("presend_live_ledger_mode").iter().all(|r| r["ok"] != false), "{:?}", c.lines);
    // the dip47 reader took the spec; the filter state shows the spec AND the mode
    let fs = c.p.fs_map();
    assert_eq!((fs.get("botdepth"), fs.get("botdepth_mode")), (Some(&serde_json::json!("3:100")), Some(&serde_json::json!("live"))));
    // a bad value of one key: refused alone (a record with its key), the others applied; the mode by its own key
    std::fs::write(&ctl, r#"{"botdepth": "3:100", "botdepth_mode": "log", "whale": "maybe", "blocklist_send": "live", "skip2": 7}"#).unwrap();
    c.p.ledger_ctl_check(true); c.pump();
    assert_eq!((c.p.hls.live, c.p.sh.bl_send_live.load(Ordering::SeqCst), c.p.sh.bd.live.load(Ordering::SeqCst)), ([false, true], true, false), "the bad whale / skip2 values block nothing else");
    let bad: Vec<String> = c.ev("presend_live_ledger_mode").iter().filter(|r| r["ok"] == false).map(|r| r["key"].as_str().unwrap_or("?").to_string()).collect();
    assert_eq!(bad, vec!["whale", "skip2"]);
    assert!(c.lines.iter().any(|l| l.contains("\"whale\" REFUSED") && l.contains("other keys are applied")));
    assert_eq!(c.p.fs_map().get("botdepth_mode"), Some(&serde_json::json!("log")));
    // the old spelling of the mode: the ledger reader takes it; the dip47 reader does NOT refuse it (the spec = the start's again)
    std::fs::write(&ctl, r#"{"botdepth": "live"}"#).unwrap();
    c.p.ledger_ctl_check(true);
    let e0 = c.p.f47.ctl_errors;
    c.p.ctl47_apply(&ctl47_parse(br#"{"botdepth": "live"}"#).unwrap(), "test"); c.pump();
    assert_eq!((c.p.sh.bd.live.load(Ordering::SeqCst), c.p.f47.ctl_errors, c.p.fs_map().get("botdepth").cloned(), c.p.fs_map().get("botdepth_mode").cloned()), (true, e0, Some(serde_json::json!("2:100")), Some(serde_json::json!("live"))));
    // a real bad spec is still refused by the dip47 reader
    c.p.ctl47_apply(&ctl47_parse(br#"{"botdepth": "0:0"}"#).unwrap(), "test");
    assert_eq!(c.p.f47.ctl_errors, e0 + 1);
    // without the gate: no "botdepth_mode" in the state (dip62l's state)
    assert!(Ctx::new(&UNG).p.fs_map().get("botdepth_mode").is_none());
    let _ = (std::fs::remove_file(&ctl), std::fs::remove_file(&bl));
}

#[test]
fn dip62n_older_arms_keys() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&UNG);
    let st = c.p.f47.start.unwrap();
    let ap = |c: &mut Ctx, body: &str| { c.p.ctl47_apply(&ctl47_parse(body.as_bytes()).unwrap(), "test"); c.pump(); };
    // NO KEY: none of them in the filter state, nothing written
    let fs0 = c.p.fs_map();
    for k in KEYS2.iter() { assert!(fs0.get(*k).is_none(), "{k}"); }
    ap(&mut c, "{}");
    assert!(c.p.fs_map() == fs0 && c.p.f47.cur == Some(st) && c.p.sh.f47.drops.lock().unwrap().is_none() && c.ev("presend_live_ledger_mode").is_empty());
    // EVERY KEY: its value into the engine
    ap(&mut c, r#"{"t2_k": 6, "t2_drop": 0.2, "t2_deep_drop": 0.3, "whale_pct": 9, "t2_window_slots": 5, "t2_exit_slots": 7, "fee_budget_sol": 0.5, "max_fills": 3, "predl7_k": 5, "lone_whale_slots": 12, "rival_gate_slots": 30}"#);
    assert_eq!((c.p.cfg.k, c.p.cfg.drop, c.p.cfg.deep_drop, c.p.cfg.whale_pct, c.p.det.whale_pct, c.p.cfg.window_slots, c.p.cfg.fee_budget, c.p.cfg.max_fills, c.p.cfg.lone_whale_slots, c.p.cfg.rival_slots),
        (6, 0.2, 0.3, 9.0, 9.0, 5, 500_000_000, 3, 12, 30));
    assert_eq!((c.pd().cfg.k, c.p.cfg.exit_slots), (5, st.exit_slots), "PD7's k; the run's exit slots stay (the key is per position)");
    // the sender's copy takes the drops at its next pass
    let mut sc = c.p.cfg.clone(); sc.drop = st.drop; sc.deep_drop = st.deep_drop;
    let mut seen = 0u64;
    sender_sync(&c.p.sh.f47, &mut seen, &mut sc);
    assert_eq!((sc.drop, sc.deep_drop), (0.2, 0.3));
    let r = c.ev("presend_live_ledger_mode");
    assert_eq!((r.len(), r[0]["ok"].as_bool(), r[0]["dip47"]["t2_k"].as_u64(), r[0]["was"]["dip47"]["t2_k"].as_u64(), r[0]["dip47"]["fee_budget_sol"].as_f64(), r[0]["dip47"]["rival_gate_slots"].as_u64()), (1, Some(true), Some(6), Some(st.t2_k), Some(0.5), Some(30)), "{r:?}");
    assert!(c.lines.iter().any(|l| l.contains("LEDGER MODES dip47: ") && l.contains("t2_k") && l.contains("windows armed from now on") && l.contains("positions opened from now on") && l.contains("at once")), "{:?}", c.lines.last());
    let fs = c.p.fs_map();
    assert_eq!((fs.get("t2_k"), fs.get("t2_drop"), fs.get("whale_pct"), fs.get("t2_exit_slots"), fs.get("predl7_k"), fs.get("k"), fs.get("drop")),
        (Some(&serde_json::json!(6)), Some(&serde_json::json!(0.2)), Some(&serde_json::json!(9.0)), Some(&serde_json::json!(7)), Some(&serde_json::json!(5)), Some(&serde_json::json!(6)), Some(&serde_json::json!(0.2))));
    // t2_exit_slots: a position OPENED now keeps 7; one opened after the key is gone has the run's
    c.p.f47_pos_open(77);
    assert_eq!(c.p.f47.pxs.get(&77), Some(&7));
    // BAD VALUES: each refused, the old value stays; a re-arm key without re-arm is ignored (refused)
    let n0 = c.ev("presend_live_ledger_mode").len();
    ap(&mut c, r#"{"t2_k": 0, "t2_drop": 0.6, "t2_deep_drop": 0.01, "whale_pct": 1, "t2_window_slots": 2.5, "t2_exit_slots": 65, "fee_budget_sol": 0, "max_fills": -1, "predl7_k": 51, "lone_whale_slots": 401, "rival_gate_slots": 4, "rearm_gap": 5, "rearm_quiet_stop": "6:2"}"#);
    assert_eq!((c.p.cfg.k, c.p.cfg.drop, c.p.cfg.deep_drop, c.p.cfg.whale_pct, c.p.cfg.window_slots, c.p.cfg.fee_budget, c.p.cfg.max_fills, c.pd().cfg.k, c.p.cfg.lone_whale_slots, c.p.cfg.rival_slots, c.p.f47.cur.unwrap().exit_slots),
        (6, 0.2, 0.3, 9.0, 5, 500_000_000, 3, 5, 12, 30, 7));
    let r = c.ev("presend_live_ledger_mode")[n0..].to_vec();
    assert_eq!(r.iter().filter(|x| x["ok"] == false).count(), 13, "{r:?}");
    assert!(r.iter().any(|x| x["key"] == "rearm_gap" && x["err"].as_str().unwrap().contains("--presend-live-rearm on")));
    // t2_deep_drop 0 = off is a value
    ap(&mut c, r#"{"t2_k": 6, "t2_deep_drop": 0}"#);
    assert_eq!((c.p.cfg.deep_drop, c.p.cfg.k, c.p.cfg.drop, c.p.cfg.whale_pct, c.p.det.whale_pct), (0.0, 6, st.drop, st.whale_pct, st.whale_pct), "the absent keys are back at the start values");
    // ABSENT = THE START VALUES; the state is the start's again
    ap(&mut c, "{}");
    assert_eq!((c.p.cfg.k, c.p.cfg.window_slots, c.p.cfg.fee_budget, c.p.cfg.max_fills, c.pd().cfg.k, c.p.cfg.lone_whale_slots, c.p.cfg.rival_slots), (st.t2_k, st.window_slots, st.fee_budget, st.max_fills, st.pd7_k.unwrap(), st.lone, st.rg_slots));
    assert!(c.p.f47.cur == Some(st) && c.p.fs_map() == fs0);
    c.p.f47_pos_open(78);
    assert_eq!((c.p.f47.pxs.get(&78), c.p.f47.pxs.get(&77)), (None, Some(&7)));
    // not in the start banner (a run without the keys writes dip62l's lines)
    assert!(!c.lines.iter().any(|l| l.contains("DIP47 CONTROL KEYS") && l.contains("t2_k")));
}

#[test]
fn dip62n_risk_keys() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // THE RULE, pure: the same / lower at once / a raise pending, waiting, confirmed by a later version >= 10 s after / cancelled
    assert_eq!(step(5.0, 5.0, None, 1, 0), (5.0, None, Step::Same));
    assert_eq!(step(5.0, 3.0, Some((9.0, 1, 0)), 2, 5), (3.0, None, Step::Lowered), "lower risk: at once (a pending raise is gone)");
    assert_eq!(step(5.0, 7.0, None, 1, 100), (5.0, Some((7.0, 1, 100)), Step::Pending));
    assert_eq!(step(5.0, 7.0, Some((7.0, 1, 100)), 1, 200), (5.0, Some((7.0, 1, 100)), Step::Waiting), "the same file version does not confirm");
    assert_eq!(step(5.0, 7.0, Some((7.0, 1, 100)), 2, 109), (5.0, Some((7.0, 1, 100)), Step::Waiting), "a later version, but under 10 s");
    assert_eq!(step(5.0, 7.0, Some((7.0, 1, 100)), 2, 110), (7.0, None, Step::Confirmed));
    assert_eq!(step(5.0, 8.0, Some((7.0, 1, 100)), 2, 200), (5.0, Some((8.0, 2, 200)), Step::Pending), "another value: the wait starts again");
    assert_eq!(step(5.0, 5.0, Some((7.0, 1, 100)), 2, 200), (5.0, None, Step::Cancelled));
    // the values: SOL -> lamports; never 0 / off / negative; max_loss_sol at most 3 x the start's
    let s = [0.5e9, 1e9, 0.3];
    assert_eq!((ps62n::parse(0, &serde_json::json!(0.3), &s), ps62n::parse(0, &serde_json::json!(1.5), &s), ps62n::parse(1, &serde_json::json!(2), &s), ps62n::parse(2, &serde_json::json!(1.0), &s)), (Ok(0.3e9), Ok(1.5e9), Ok(2e9), Ok(1.0)));
    for (i, bad) in [(0, serde_json::json!(1.51)), (0, serde_json::json!(0)), (0, serde_json::json!(-1)), (0, serde_json::json!("off")), (1, serde_json::json!(0)), (1, serde_json::json!(1001)), (2, serde_json::json!(0)), (2, serde_json::json!(1.01)), (2, serde_json::json!("off"))] {
        assert!(ps62n::parse(i, &bad, &s).is_err(), "{i} {bad}");
    }

    // ON THE PROBE (the start: kill switch 0.5 SOL, lock 1.0 SOL / 0.30)
    let mut c = Ctx::new(&UNG);
    let ap = |c: &mut Ctx, body: &str, t: u64| { c.p.r62.clock_s = Some(t); c.p.r62_apply(&serde_json::from_str(body).unwrap(), "test"); c.pump(); };
    let n = |c: &Ctx, f: &str| c.ev("presend_live_ledger_mode").iter().filter(|r| r.get(f).is_some()).count();
    // not a live run (no start values): a key is refused, nothing else
    ap(&mut c, r#"{"max_loss_sol": 0.3}"#, 0);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "max_loss_sol" && r["err"].as_str().unwrap().contains("not --live")) && c.p.r62_fs().is_empty());
    let mut c = Ctx::new(&UNG);
    c.p.r62_set_start(0.5e9, Some((1e9, 0.3)), false);
    // NO KEY: nothing changes, nothing is written
    ap(&mut c, r#"{"predl7": "log"}"#, 0);
    assert!(c.p.r62.cur == [0.5e9, 1e9, 0.3] && c.ev("presend_live_ledger_mode").is_empty() && c.p.r62_fs().is_empty() && c.p.r62_finish().is_none() && c.p.fs_map().get("max_loss_sol").is_none());
    // LOWER RISK: at once (all three)
    ap(&mut c, r#"{"max_loss_sol": 0.3, "profit_lock_min_sol": 0.5, "profit_lock_frac": 0.2}"#, 10);
    assert_eq!((c.p.r62.cur, n(&c, "dip62m_risk")), ([0.3e9, 0.5e9, 0.2], 3));
    let r = c.ev("presend_live_ledger_mode");
    assert_eq!((r[0]["dip62m_risk"]["max_loss_sol"].as_f64(), r[0]["was"]["dip62m_risk"]["max_loss_sol"].as_f64(), r[0]["how"].as_str()), (Some(0.3), Some(0.5), Some("lowered")));
    assert!(c.lines.iter().any(|l| l.contains("dip62m risk: max_loss_sol 0.5 -> 0.3 (lower risk: applied at once)")), "{:?}", c.lines);
    assert_eq!((c.p.fs_map().get("max_loss_sol"), c.p.fs_map().get("profit_lock_frac")), (Some(&serde_json::json!(0.3)), Some(&serde_json::json!(0.2))));
    // A RAISE: pending on the first read; not confirmed under 10 s; confirmed by a later version with the same value
    let keep = r#""profit_lock_min_sol": 0.5, "profit_lock_frac": 0.2"#;
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.4, {keep}}}"#), 100);
    assert_eq!((c.p.r62.cur[0], c.p.r62.pend[0].map(|p| p.0), n(&c, "dip62m_risk_pending")), (0.3e9, Some(0.4e9), 1));
    assert!(c.lines.iter().any(|l| l.contains("RAISES the risk: PENDING, NOT applied (stays 0.3)") && l.contains("write the same value again")));
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.4, {keep}}}"#), 105);
    assert_eq!((c.p.r62.cur[0], n(&c, "dip62m_risk_pending")), (0.3e9, 1), "too soon: still waiting, no new record");
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.4, {keep}}}"#), 111);
    assert_eq!((c.p.r62.cur[0], c.p.r62.pend[0], c.ev("presend_live_ledger_mode").last().unwrap()["how"].as_str()), (0.4e9, None, Some("confirmed")));
    // THE CANCEL: another value in between starts over; the value back at the current one cancels
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.45, {keep}}}"#), 200);
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.42, {keep}}}"#), 220);
    assert_eq!((c.p.r62.cur[0], c.p.r62.pend[0].map(|p| p.0), n(&c, "dip62m_risk_cancelled"), n(&c, "dip62m_risk_pending")), (0.4e9, Some(0.42e9), 1, 3));
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.45, {keep}}}"#), 240);
    assert_eq!((c.p.r62.cur[0], c.p.r62.pend[0].map(|p| p.0)), (0.4e9, Some(0.45e9)), "0.45 was seen before but 0.42 came in between: it waits again");
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.4, {keep}}}"#), 260);
    assert_eq!((c.p.r62.cur[0], c.p.r62.pend[0], n(&c, "dip62m_risk_cancelled")), (0.4e9, None, 3));
    // a bad value is refused AND cancels a pending raise
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0.45, {keep}}}"#), 300);
    ap(&mut c, &format!(r#"{{"max_loss_sol": 0, {keep}}}"#), 320);
    assert_eq!((c.p.r62.cur[0], c.p.r62.pend[0], c.p.r62.refused), (0.4e9, None, 1));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "max_loss_sol" && r["dip62m"] == true && r["kept"] == 0.4));
    // THE CAP: never above 3 x the start's (1.5 SOL): refused; exactly 1.5: a raise like any other
    ap(&mut c, &format!(r#"{{"max_loss_sol": 1.6, {keep}}}"#), 400);
    assert_eq!((c.p.r62.cur[0], c.p.r62.pend[0], c.p.r62.refused), (0.4e9, None, 2));
    ap(&mut c, &format!(r#"{{"max_loss_sol": 1.5, {keep}}}"#), 420);
    ap(&mut c, &format!(r#"{{"max_loss_sol": 1.5, {keep}}}"#), 440);
    assert_eq!(c.p.r62.cur[0], 1.5e9);
    // THE KEY REMOVED asks for the start value: from 1.5 down to 0.5 = lower risk, at once; the lock's keys removed: back UP to
    // 1.0 / 0.30 = a raise: two steps
    ap(&mut c, "{}", 500);
    assert_eq!((c.p.r62.cur, c.p.r62.pend[1].map(|p| p.0), c.p.r62.pend[2].map(|p| p.0)), ([0.5e9, 0.5e9, 0.2], Some(1e9), Some(0.3)));
    ap(&mut c, "{}", 520);
    assert_eq!((c.p.r62.cur, c.p.r62_fs().len()), ([0.5e9, 1e9, 0.3], 0));
    let fin = c.p.r62_finish().unwrap();
    assert_eq!((fin["now"]["max_loss_sol"].as_f64(), fin["start"]["profit_lock_min_sol"].as_f64(), fin["refused"].as_u64(), fin["lock"].as_bool()), (Some(0.5), Some(1.0), Some(2), Some(true)), "{fin}");
    // the profit lock's own raise and bounds
    ap(&mut c, r#"{"profit_lock_frac": 0.5}"#, 600);
    ap(&mut c, r#"{"profit_lock_frac": 0.5}"#, 620);
    assert_eq!(c.p.r62.cur[2], 0.5);
    ap(&mut c, r#"{"profit_lock_frac": 1.1, "profit_lock_min_sol": 0}"#, 640);
    assert_eq!((c.p.r62.cur[1], c.p.r62.cur[2]), (1e9, 0.5));
    // NO LOCK AT THE START: its keys are refused (a key never switches the lock on); the kill switch's key works
    let mut c = Ctx::new(&UNG);
    c.p.r62_set_start(0.5e9, None, false);
    ap(&mut c, r#"{"max_loss_sol": 0.2, "profit_lock_min_sol": 0.5, "profit_lock_frac": 0.2}"#, 0);
    assert_eq!((c.p.r62.cur[0], c.p.r62.refused), (0.2e9, 2));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "profit_lock_min_sol" && r["err"].as_str().unwrap().contains("never switches it on")));
    // THE BALANCE TASK'S ATOMICS: written only when the start values are the run's own (publish), and only on an applied change
    let (k0, m0, f0) = (KS_CAP.load(Ordering::SeqCst), PL_M.load(Ordering::SeqCst), PL_F.load(Ordering::SeqCst));
    assert_eq!((k0, m0), (0, 0), "the tests above never touched them");
    let mut c = Ctx::new(&UNG);
    c.p.r62_set_start(0.5e9, Some((1e9, 0.3)), true);
    ap(&mut c, r#"{"max_loss_sol": 0.9}"#, 0);
    assert_eq!(KS_CAP.load(Ordering::SeqCst), 0, "a pending raise writes nothing");
    ap(&mut c, r#"{"max_loss_sol": 0.25, "profit_lock_min_sol": 0.4, "profit_lock_frac": 0.1}"#, 20);
    assert_eq!((KS_CAP.load(Ordering::SeqCst), PL_M.load(Ordering::SeqCst), f64::from_bits(PL_F.load(Ordering::SeqCst))), (250_000_000, 400_000_000, 0.1));
    KS_CAP.store(k0, Ordering::SeqCst); PL_M.store(m0, Ordering::SeqCst); PL_F.store(f0, Ordering::SeqCst);
}
