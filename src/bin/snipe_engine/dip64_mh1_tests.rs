// ===================================================================================================================
// dip64 tests, the MH1 SAFETY FIXES (FINDINGS D.i; a child of dip55_tests: its harness): the sell loop's stop on pump's 6005 /
// the failed-sell cap (engine-wide), the reserve guard of the Mayhem arms (no buy under the minimum, sold at once when the pool falls
// under it), MH1's loss cap from the wallet ledger (positions' wallet deltas, closes, late sells, failed tries; never the journal's
// estimate). The paper's wallet-true rows: src/mh1.rs (lib tests).
// ===================================================================================================================
use super::*;

/// THE SELL LOOP'S STOP (pure rule + the per-position registry the loop and the background retry share): 6005 = at once; else the
/// third failed sell, or 0.01 SOL of failed-sell fees; a mint's own caps; a completed curve stops before any send; sold = cleared
#[test]
fn dip64_sell_stops_on_6005_and_the_failed_cap() {
    // the rule
    assert_eq!(sell_fail_verdict(Some(6005), 1, 600_000, 3, 10_000_000), Some("graduated"));
    assert_eq!(sell_fail_verdict(Some(6003), 1, 600_000, 3, 10_000_000), None);
    assert_eq!(sell_fail_verdict(None, 2, 1_200_000, 3, 10_000_000), None);
    assert_eq!(sell_fail_verdict(None, 3, 1_800_000, 3, 10_000_000), Some("failed_cap"));
    assert_eq!(sell_fail_verdict(Some(6003), 2, 10_000_000, 3, 10_000_000), Some("failed_cap"), "0.01 SOL of failed-sell fees");
    assert_eq!((PUMP_CURVE_COMPLETE, SELL_FAIL_MAX, SELL_FAIL_FEE, PUMP_VTOK_FLOOR), (6005, 3, 10_000_000, 279_900_000_000_000));
    // r122's position: the FIRST sell that pump answers with 6005 ends the position's curve sells (158 were sent then)
    let m = [0xD1u8; 32];
    assert!(sell_stop_of(&m).is_none());
    let st = sell_fail_note(&m, 620_000, Some(6005)).expect("stopped");
    assert_eq!((st.why, st.failed, st.failed_fee, st.code), ("graduated", 1, 620_000, Some(6005)));
    assert_eq!(sell_stop_of(&m).map(|s| s.why), Some("graduated"), "kept: a later loop / the background retry of this mint sends nothing");
    // the record the dip loop writes
    let fresh = sell_stops_take();
    let j = fresh.iter().find(|x| x.0 == m).map(|x| sell_stop_json(&x.0, &x.1)).expect("its record");
    assert_eq!((j["ev"].as_str(), j["why"].as_str(), j["failed_sells"].as_u64(), j["failed_fee"].as_u64(), j["code"].as_u64(), j["mint"].as_str()), (Some("sell_stopped"), Some("graduated"), Some(1), Some(620_000), Some(6005), Some(b58(&m).as_str())));
    // any other failure: counted ACROSS the loops of the position; the third stops it
    let m2 = [0xD2u8; 32];
    assert!(sell_fail_note(&m2, 600_000, Some(6003)).is_none());
    assert!(sell_fail_note(&m2, 900_000, None).is_none());
    let st = sell_fail_note(&m2, 1_350_000, Some(6003)).expect("the cap");
    assert_eq!((st.why, st.failed, st.failed_fee), ("failed_cap", 3, 2_850_000));
    // a confirmed sale clears the mint (a later position starts from zero)
    let m3 = [0xD3u8; 32];
    assert!(sell_fail_note(&m3, 600_000, None).is_none() && sell_fail_note(&m3, 600_000, None).is_none());
    sell_fail_clear(&m3);
    assert!(sell_fail_note(&m3, 600_000, None).is_none() && sell_fail_note(&m3, 600_000, None).is_none() && sell_stop_of(&m3).is_none());
    // a mint's own caps (a Mayhem arm's hot key): 1 failed sell
    let m4 = [0xD4u8; 32];
    sell_cap_set(m4, Some((1, SELL_FAIL_FEE)));
    assert_eq!(sell_fail_note(&m4, 50_000, None).map(|s| s.why), Some("failed_cap"));
    // the fee cap alone
    let m5 = [0xD5u8; 32];
    assert_eq!(sell_fail_note(&m5, 10_000_000, None).map(|s| (s.why, s.failed)), Some(("failed_cap", 1)));
    // THE CURVE IS COMPLETE on the feed (a trade left the virtual token reserve at pump's floor): no sell is sent at all
    let m6 = [0xD6u8; 32];
    curve_complete_note(&m6, PUMP_VTOK_FLOOR + 1);
    assert!(!curve_is_complete(&m6));
    curve_complete_note(&m6, PUMP_VTOK_FLOOR);
    assert!(curve_is_complete(&m6) && !curve_is_complete(&[0xD7u8; 32]));
    let st = sell_stop_complete(&m6);
    assert_eq!((st.why, st.failed, st.failed_fee), ("graduated", 0, 0), "stopped before a fee was spent");
    assert!(sell_stop_of(&m6).is_some());
}

/// the wallet side channel of the Mayhem arms: only watched mints, each arm takes its own
#[test]
fn dip64_mayhem_wallet_side_channel() {
    let (a, b, c) = ([0xE1u8; 32], [0xE2u8; 32], [0xE3u8; 32]);
    mayhem_wallet_note(&a, 5, "close");                 // not watched: dropped
    mayhem_wallet_watch(a); mayhem_wallet_watch(b);
    mayhem_wallet_note(&a, 2_039_280, "close");
    mayhem_wallet_note(&b, -620_000, "unsold_retry");
    mayhem_wallet_note(&c, 7, "close");
    mayhem_wallet_note(&a, 0, "close");                 // nothing moved
    let mine = mayhem_wallet_take(|m| *m == a);
    assert_eq!(mine, vec![(a, 2_039_280, "close")]);
    assert_eq!(mayhem_wallet_take(|m| *m == b), vec![(b, -620_000, "unsold_retry")]);
    assert!(mayhem_wallet_take(|m| *m == a || *m == b || *m == c).is_empty());
}

/// THE RESERVE GUARD, MH1's buy side: no try while the slot-start pool's real / virtual token reserve is under "mh_reserve_min"
/// (default 0.30); the key (0 = off, bad values refused)
#[test]
fn dip64_mh1_reserve_guard_no_buy() {
    let sh = Arc::new(Mh1Sh::new(&LiveCfg { allow: true, ..LiveCfg::off() }));
    sh.live.store(true, Ordering::SeqCst);
    assert_eq!(sh.reserve_bps.load(Ordering::Relaxed), 3_000);
    let fr = 0.0125;
    // a pool at 5.7% real tokens (r122's graduated buy), at 29.9%, at 30.1%
    let k_of = |ratio: f64| (m1::TOK_FLOOR / (1.0 - ratio)) as u64;
    let mut m = Mh1W { lo: 1065, hi: 1066, refs: [(V0, K0); NREF], stop_slot: 0, size: 57_000_000, limit: 0.7, v_lo: 150_000_000, v_hi: 7 * S, sh: sh.clone() };
    assert!(att_plan(&m, 1065, fr, 0).is_ok(), "a healthy pool (72% real tokens)");
    for (ratio, ok) in [(0.057, false), (0.299, false), (0.301, true), (0.5, true)] {
        m.refs[0] = (V0, k_of(ratio));
        assert_eq!(att_plan(&m, 1065, fr, 0).is_ok(), ok, "{ratio}");
        if !ok { assert_eq!(att_plan(&m, 1065, fr, 0), Err("mh1_reserve")); }
    }
    // the key moved to 0.05 / off
    sh.reserve_bps.store(500, Ordering::Relaxed);
    m.refs[0] = (V0, k_of(0.057));
    assert!(att_plan(&m, 1065, fr, 0).is_ok());
    sh.reserve_bps.store(0, Ordering::Relaxed);
    m.refs[0] = (V0, k_of(0.01));
    assert!(att_plan(&m, 1065, fr, 0).is_ok(), "0 = the guard off");
    // the key's parse
    assert_eq!(reserve_parse(br#"{}"#), Kv::Absent);
    assert_eq!(reserve_parse(br#"{"mh_reserve_min": 0.3}"#), Kv::Val(3_000));
    assert_eq!(reserve_parse(br#"{"mh_reserve_min": 0}"#), Kv::Val(0));
    assert_eq!(reserve_parse(br#"{"mh_reserve_min": 0.96}"#), Kv::Bad);
    assert_eq!(reserve_parse(br#"{"mh_reserve_min": "x"}"#), Kv::Bad);
    // on the probe: absent = 0.30; a change = a record + a line; a bad value keeps the old one
    let mut c = Ctx::new(&LIVE);
    c.p.mh1_reserve_ctl(reserve_parse(br#"{"mh_reserve_min": 0.4}"#), "test"); c.pump();
    assert_eq!(c.l().sh.reserve_bps.load(Ordering::Relaxed), 4_000);
    let r = c.ev("presend_live_ledger_mode");
    let last = r.last().unwrap();
    assert_eq!((last["ok"].as_bool(), last["dip64"]["mh_reserve_min"].as_f64(), last["was"]["dip64"]["mh_reserve_min"].as_f64()), (Some(true), Some(0.4), Some(0.3)));
    c.p.mh1_reserve_ctl(Kv::Bad, "test"); c.pump();
    assert_eq!(c.l().sh.reserve_bps.load(Ordering::Relaxed), 4_000);
    assert!(c.lines.iter().any(|l| l.contains("\"mh_reserve_min\" REFUSED")));
    c.p.mh1_reserve_ctl(Kv::Absent, "test"); c.pump();
    assert_eq!(c.l().sh.reserve_bps.load(Ordering::Relaxed), 3_000);
}

/// THE RESERVE GUARD while we hold: a trade that leaves the pool under the minimum sells the MH1 position AT ONCE (no RPC)
#[test]
fn dip64_mh1_reserve_guard_sells_at_once() {
    let mut c = Ctx::new(&LIVE);
    let (m, _id, tok) = c.open(1, 14);
    assert!(c.ev("presend_live_exit").is_empty());
    // another wallet buys the curve down to 25% real tokens (one agent buy could now complete it)
    let k_low = (m1::TOK_FLOOR / 0.75) as u64;
    c.tx(1066, 30, [0x45; 32], vec![ev(m, [0x45; 32], true, 3 * S, 700_000_000_000_000, 5 * S, k_low)]);
    let e = c.ev("presend_live_exit");
    assert_eq!((e.len(), e[0]["why"].as_str(), e[0]["kind"].as_str(), e[0]["tokens"].as_u64()), (1, Some("mh1-reserve"), Some("mh1"), Some(tok)), "{e:?}");
    assert!((e[0]["value"].as_f64().unwrap() - 0.25).abs() < 1e-6, "the record's value = the ratio");
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Sell { mint, read_first: false, .. } if *mint == m)), "the sell starts in the same call, no read first");
    assert_eq!(c.l().reserve_exits(), 1);
    let st = c.p.status();
    assert!(st.contains("reserve guard 0.30: not-sent 0 exits 1") && st.contains("exits {mh1-reserve 1}"), "{st}");
    // with the guard off nothing sells
    let mut c = Ctx::new(&LIVE);
    c.p.mh1_reserve_ctl(Kv::Val(0), "test");
    let (m, _, _) = c.open(1, 14);
    c.tx(1066, 30, [0x45; 32], vec![ev(m, [0x45; 32], true, 3 * S, 700_000_000_000_000, 5 * S, k_low)]);
    assert!(c.ev("presend_live_exit").is_empty());
}

/// MH1's LOSS CAP FROM THE WALLET LEDGER: the closed positions' wallet deltas + the closes / late sells - the failed tries' fees,
/// with a placeholder for a position whose deltas are not read yet (never the journal's estimate once they are)
#[test]
fn dip64_mh1_loss_cap_from_wallet_deltas() {
    // r122's shape: the journal's estimate says -0.0880, the wallet says -0.342: only the wallet trips a 0.3 SOL cap
    let mut c = Ctx::new(&with(&["--presend-live-mh1-loss-cap-sol", "0.3", "--presend-live-mh1-max-positions", "2"]));
    // (mints of this test alone: the side channel is the process's)
    let (m, id, tok) = c.open(0xA1, 14);
    c.clock(1088);
    let pid = c.p.pos[&m].pid;
    // the position closes UNSOLD (its sells failed): its WHOLE cost is the placeholder (0.0563 + fees), not a feed estimate
    c.p.on_msg(PsMsg::Sold(m, pid, 1, sold(None, &["F1", "F2"])), &|_| false); c.pump();
    let (rz, extra, ff, pend) = c.l().wallet_parts();
    assert_eq!((rz, extra, ff), (0, 0, 0));
    assert!(pend <= -56_000_000 && pend > -70_000_000, "{pend}");
    assert!(c.l().live, "0.06 SOL is under the cap");
    let _ = tok;
    // its wallet deltas arrive (the buy and two failed sells): the placeholder goes, the real number stays
    c.l().rz().send((id, -59_500_000)).unwrap();
    c.p.mh1_tick(); c.pump();
    assert_eq!(c.l().wallet_parts(), (-59_500_000, 0, 0, 0));
    assert_eq!(c.l().wallet_net(), -59_500_000);
    // the background retry's failed sells reach the ledger through the side channel (the journal never saw them: r122's -0.28 SOL)
    mayhem_wallet_note(&m, -282_100_000, "unsold_retry");
    c.p.mh1_tick(); c.pump();
    assert_eq!(c.l().wallet_net(), -341_600_000);
    assert_eq!((c.l().live, c.l().latch), (false, Some("loss_cap")), "the wallet ledger tripped the cap");
    let b = c.ev("presend_live_mh1_budget");
    assert_eq!((b[0]["budget"].as_str(), b[0]["wallet_net"].as_i64(), b[0]["wallet"]["extra"].as_i64(), b[0]["wallet"]["positions"].as_i64()), (Some("loss_cap"), Some(-341_600_000), Some(-282_100_000), Some(-59_500_000)));
    assert!(b[0]["what"].as_str().unwrap().starts_with("wallet deltas -0.341600 SOL"), "{}", b[0]["what"]);
    let w = c.ev("presend_live_mh1_wallet");
    assert_eq!((w.len(), w[0]["what"].as_str(), w[0]["delta"].as_i64()), (1, Some("unsold_retry"), Some(-282_100_000)));
    // the failed tries' fees are in the wallet loss too (they have their own budget besides)
    let mut c = Ctx::new(&with(&["--presend-live-mh1-loss-cap-sol", "0.02"]));
    c.live();
    c.l().rz().send((77, -15_000_000)).unwrap();
    c.p.mh1_tick(); c.pump();
    assert!(c.l().live);
    c.p.mh1_failed(5_100_000);
    c.pump();
    assert_eq!((c.l().live, c.l().latch, c.l().wallet_net()), (false, Some("loss_cap"), -20_100_000));
    // a close's rent back is a wallet gain of the arm: with it the same run stays under the cap
    let mut c = Ctx::new(&with(&["--presend-live-mh1-loss-cap-sol", "0.02"]));
    let (m, _, _) = c.open(0xA2, 14);
    c.l().rz().send((77, -19_000_000)).unwrap();
    mayhem_wallet_note(&m, 2_039_280, "close");
    c.p.mh1_tick(); c.pump();
    c.p.mh1_failed(2_000_000);
    c.pump();
    assert!(c.l().live, "-0.019 + 0.00204 - 0.002 = -0.01896: under 0.02");
    assert_eq!(c.l().wallet_parts().1, 2_039_280);
    let st = c.p.status();
    assert!(st.contains("wallet ledger -0.01"), "{st}");
}

/// --mh2-only: THE PRE-SEND SENDER'S GATE refuses every try and setup of every pre-send arm (T2, re-arm, the PD7 family, SPLIT, DX1,
/// HM1, MH1, BT, WF1, PF1 and the send profiles all pass send_gate before any rate token)
#[test]
fn dip64_mh2_only_blocks_the_presend_sender() {
    let mut c = Ctx::new(&LIVE);
    let _ = &mut c;
    assert_ne!(send_gate(&c.p.sh, true, 350_000_000), Some("mh2_only"));
    super::super::super::mh2arm::MH2_ONLY_TEST.with(|x| x.set(Some(true)));
    assert_eq!(send_gate(&c.p.sh, true, 350_000_000), Some("mh2_only"));
    assert_eq!(send_gate(&c.p.sh, false, 1), Some("mh2_only"));
    super::super::super::mh2arm::MH2_ONLY_TEST.with(|x| x.set(None));
    assert_ne!(send_gate(&c.p.sh, true, 350_000_000), Some("mh2_only"));
}
