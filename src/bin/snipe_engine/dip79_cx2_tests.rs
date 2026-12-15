// =====================================================================================================================
// dip79 CROWDEXIT2 tests (ps79_cx2.rs; the pure rule and the study's sets: src/crowdexit_tests.rs)
//  * the keys, every range, the refused combinations (old set stays), "guard_max_floors"
//  * no key / "off" = nothing; THE HOLD, live only after the guard check (the check's answer through the test hook), a key change
//    re-checks, "log" / "off" leave live at once
//  * the sets on the book: the default 16 biggest of 0.3 .. 3.0 %, the study's MIXED set (CROWDEXIT's 8 + the 4 most recent buyers by
//    the detector's last buys), the two thresholds; the verdicts on a fill / a landing; live floors; a try that carried the wide set
//    turns CROWDEXIT's own verdict into log form
//  * THE TRY BUILDER (ps43_guard::try_ixs_k79): the program's floor cap, floors dropped for size, group A in the instruction while it
//    is a real part of the floors carried, and the BUILT instruction checked by the guard program's own logic (snipe_guard::logic)
//  * GOLDEN: every dip79 key absent = the dip63 digest; "off" + every key = the same; "log" / "live" (held) = the same once the dip79
//    records / fields / status part are cut
// =====================================================================================================================
use super::*;
use super::super::ps43_guard::{self as g43m, HSet};
use super::super::ps68_cx::{self, CxLive, LiveSt};
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::crowdexit as cxr;
use snipe_guard::logic as sgl;

const USER: Pk = [0x5Au8; 32];

fn ctx(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<Out>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    let (mut p, _atx, orx) = PsLive::for_test(cfg, USER);
    if p.cfg.c43.tbal { p.d43_start(); }
    let _ = drain(&orx);
    (p, orx)
}
fn drain(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}
const BOOK: [&str; 5] = ["--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-cascade", "on"];
fn pct(x: f64) -> u64 { (x / 100.0 * cxr::SUPPLY) as u64 }
fn h(b: u8) -> Pk { [b; 32] }

#[test]
fn dip79_cx2_ctl_parse() {
    let c = ctl_parse(b"{}").unwrap();
    assert!(!c.any && c.errs.is_empty() && c.mode == Kv::Absent && c.maxf == Kv::Absent);
    // the other arms' keys (CROWDEXIT's own among them) do not make CROWDEXIT2 speak
    assert!(!ctl_parse(br#"{"crowdexit": "live", "crowdexit_n": 12, "size_rearm": 0.3}"#).unwrap().any);
    let c = ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_n": 8, "crowdexit2_k": 3, "crowdexit2_floor": 0.85, "crowdexit2_band": [0.3, 3.0], "crowdexit2_base": "cx",
        "crowdexit2_recent": 4, "crowdexit2_recent_band": [0.2, 3.0], "crowdexit2_k_a": 3, "crowdexit2_n_a": 8, "guard_max_floors": 16, "crowdexit_allowlist": "GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp"}"#).unwrap();
    assert!(c.any && c.errs.is_empty());
    assert_eq!((c.mode, c.n, c.k, c.floor, c.band, c.base_cx, c.recent, c.rband, c.k_a, c.n_a, c.maxf),
        (Kv::Val(M3::Log), Kv::Val(8), Kv::Val(3), Kv::Val(0.85), Kv::Val((0.3, 3.0)), Kv::Val(true), Kv::Val(4), Kv::Val((0.2, 3.0)), Kv::Val(3), Kv::Val(8), Kv::Val(16)));
    assert_eq!(c.al, Kv::Val(Some(arbx::tx::pk("GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp"))), "CROWDEXIT's allowlist is the wide set's too");
    // every refused value: the key and what it wants
    for (b, k, why) in [(&br#"{"crowdexit2": "on"}"#[..], K_CX2, "off | log | live"), (br#"{"crowdexit2_n": 0}"#, K_N, "1..16"), (br#"{"crowdexit2_n": 17}"#, K_N, "1..16"),
        (br#"{"crowdexit2_k": 2.5}"#, K_K, "1..16"), (br#"{"crowdexit2_floor": 1.0}"#, K_FLOOR, "0.5..0.99"), (br#"{"crowdexit2_band": [3.0, 0.3]}"#, K_BAND, "lo < hi"),
        (br#"{"crowdexit2_base": "top"}"#, K_BASE, "band | cx"), (br#"{"crowdexit2_recent": 9}"#, K_RECENT, "0..8"), (br#"{"crowdexit2_recent_band": [0.2]}"#, K_RBAND, "lo < hi"),
        (br#"{"crowdexit2_k_a": 16}"#, K_KA, "0..15"), (br#"{"crowdexit2_n_a": 0}"#, K_NA, "1..15"), (br#"{"guard_max_floors": 17}"#, K_MAXF, "1..16"), (br#"{"guard_max_floors": 0}"#, K_MAXF, "1..16")] {
        let c = ctl_parse(b).unwrap();
        assert_eq!(c.errs.len(), 1, "{}", String::from_utf8_lossy(b));
        assert!(c.errs[0].0 == k && c.errs[0].1.contains(why), "{:?}", c.errs);
    }
    assert!(ctl_parse(b"[1]").is_err() && ctl_parse(b"{").is_err());
    assert_eq!(cxr::N2_MAX as usize, sgl::MAX_FLOORS, "the set's largest size is the guard program v0.5's limit");
    assert_eq!((cxr::PROGRAM_FLOORS, max_floors().min(12)), (12, 12));
}

/// no key / "off" (+ every other key) = nothing: no record, no line, no status / run_end / filter-state part
#[test]
fn dip79_cx2_absent_and_off_are_silent() {
    let (mut p, orx) = ctx(&BOOK);
    for b in [&b"{}"[..], br#"{"crowdexit2": "off"}"#, br#"{"crowdexit2": "off", "crowdexit2_n": 12, "crowdexit2_k": 3, "crowdexit2_base": "cx", "crowdexit2_recent": 4, "crowdexit2_k_a": 3}"#] {
        p.cx2_apply(ctl_parse(b), "t");
        assert!(!p.cx2.used && !p.cx2.on());
        let (r, l) = drain(&orx);
        assert!(r.is_empty() && l.is_empty(), "{r:?} {l:?}");
        assert!(p.cx2_status().is_empty() && p.cx2_finish().is_none() && p.cx2_fs().is_none());
    }
    // nothing of it on a window / a try / a fill
    let mint = h(0x70);
    p.test_win(3, mint, h(0xAA));
    p.cx2_wset(3, &mint);
    let att = Att::test(3, mint, [0x41; 64]);
    p.cx2_sign(&att);
    let mut rec = serde_json::json!({"ev": "presend_live_fill"});
    p.cx2_fill(&mut rec, &att, &mint);
    p.cx2_land(&mut rec, &att.sig);
    assert_eq!(rec, serde_json::json!({"ev": "presend_live_fill"}));
    assert!(p.cx2.sets.is_empty() && p.cx2.sig.is_empty());
}

/// THE MODES: log; a "live" at the first read is HELD; live only after the guard check; a key change checks again; "log" / "off" leave
/// live at once; the refusals keep the old set; "guard_max_floors"
#[test]
fn dip79_cx2_held_verify_modes_and_keys() {
    let _b = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = D79_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _e = rt.enter();
    // a "live" at the run's FIRST read: held at log
    let (mut p, orx) = ctx(&BOOK);
    let _h = Hold::take();
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "live"}"#), "t");
    let (r, l) = drain(&orx);
    assert!(p.cx2.held && p.cx2.mode == M3::Log && !p.cx2.want_live && p.cx2.live == LiveSt::No);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_ledger_mode" && x["ok"] == false && x["key"] == K_CX2 && x["err"] == "held" && x["dip79"] == true), "{r:?}");
    assert!(r.iter().any(|x| x["ok"] == true && x["dip79"][K_CX2] == "log" && x["was"]["dip79"][K_CX2] == "off"), "{r:?}");
    assert!(l.iter().any(|x| x.contains("PRESEND LIVE LEDGER MODES dip79") && x.contains("HELD")), "{l:?}");
    assert!(!CX2_ON.load(Ordering::Relaxed));
    // "log", then "live": the guard is checked first (the tries stay as they are), then live
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log"}"#), "t");
    assert!(!p.cx2.held);
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "live"}"#), "t");
    let (r, l) = drain(&orx);
    assert!(p.cx2.want_live && p.cx2.live == LiveSt::Verifying && p.cx2.mode == M3::Log && !CX2_ON.load(Ordering::Relaxed));
    assert!(r.iter().any(|x| x["ok"] == true && x["dip79"][K_CX2] == "live"), "{r:?}");
    assert!(l.iter().any(|x| x.contains("going live: checking the guard") && x.contains("12 floors")), "the default set has 16 members, the program's cap is 12: {l:?}");
    assert_eq!(p.cx2.carry_max(), 12, "min(16 members, guard_max_floors 12)");
    p.cx2_set_verified(Ok("test".into()));
    let (r, l) = drain(&orx);
    assert!(p.cx2.is_live() && p.cx2.mode == M3::Live && CX2_ON.load(Ordering::Relaxed));
    assert!(r.iter().any(|x| x["ev"] == "crowdexit2_live" && x["ok"] == true && x["n"] == 16 && x["k"] == 4 && x["max_floors"] == 12), "{r:?}");
    assert!(l.iter().any(|x| x.contains("CROWDEXIT2 LIVE")), "{l:?}");
    assert!(p.cx2_status().contains("CROWDEXIT2 LIVE LIVE ON CHAIN") && p.cx2_fs().unwrap()[K_CX2] == "live");
    // a set key changes while live: off the tries at once, checked again
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "live", "crowdexit2_k": 5}"#), "t");
    assert!(p.cx2.live == LiveSt::Verifying && !CX2_ON.load(Ordering::Relaxed) && p.cx2.w.p.k == 5);
    // the check fails (the program on chain does not take it): REFUSED, stays log
    p.cx2_set_verified(Err("the guard program REFUSES 16 floors".into()));
    let (r, l) = drain(&orx);
    assert!(matches!(p.cx2.live, LiveSt::Refused(_)) && p.cx2.mode == M3::Log && !CX2_ON.load(Ordering::Relaxed));
    assert!(r.iter().any(|x| x["ev"] == "crowdexit2_live" && x["ok"] == false), "{r:?}");
    assert!(l.iter().any(|x| x.contains("live REFUSED")), "{l:?}");
    // the same file again: nothing; "log": no longer wanted; "live" again: a new check; then "log" while live: off at once
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_k": 5}"#), "t");
    assert!(!p.cx2.want_live && p.cx2.live == LiveSt::No);
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "live", "crowdexit2_k": 5}"#), "t");
    p.cx2_set_verified(Ok("test".into()));
    assert!(p.cx2.is_live() && CX2_ON.load(Ordering::Relaxed));
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_k": 5}"#), "t");
    assert!(!p.cx2.is_live() && p.cx2.mode == M3::Log && !CX2_ON.load(Ordering::Relaxed), "\"log\" takes the guard off the next try");
    let _ = drain(&orx);
    // "guard_max_floors": the cap of every guard try, named in the state once it was in the file; live with 16 asks the program for 16
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "live", "crowdexit2_k": 5, "guard_max_floors": 16}"#), "t");
    let (r, l) = drain(&orx);
    assert_eq!((p.cx2.maxf, max_floors(), p.cx2.carry_max()), (16, 16, 16));
    assert!(r.iter().any(|x| x["ok"] == true && x["dip79"][K_MAXF] == 16 && x["was"]["dip79"][K_MAXF] == 12), "{r:?}");
    assert!(l.iter().any(|x| x.contains("checking the guard") && x.contains("16 floors")), "{l:?}");
    assert!(p.cx2.live == LiveSt::Verifying);
    // a refused value keeps the old one
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_k": 5, "guard_max_floors": 99}"#), "t");
    let (r, l) = drain(&orx);
    assert_eq!((p.cx2.maxf, max_floors()), (16, 16));
    assert!(r.iter().any(|x| x["ok"] == false && x["key"] == K_MAXF && x["dip79"] == true) && l.iter().any(|x| x.contains("\"guard_max_floors\" REFUSED") && x.contains("the old value stays")), "{r:?} {l:?}");
    // a combination that breaks a rule is refused WHOLE: the old set stays (n 16 + recent 4 = 20 members; k_a 9 > n_a 8)
    let before = p.cx2.w;
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_k": 5, "crowdexit2_recent": 4}"#), "t");
    let (r, _) = drain(&orx);
    assert_eq!(p.cx2.w, before);
    assert!(r.iter().any(|x| x["ok"] == false && x["err"].as_str().is_some_and(|e| e.contains("at most 16") && e.contains("the old set stays"))), "{r:?}");
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_k": 5, "crowdexit2_k_a": 9}"#), "t");
    assert_eq!(p.cx2.w, before);
    // the study's MIXED set and E1 next to today's rule: both are taken; the group keys are named in the state
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_base": "cx", "crowdexit2_n": 8, "crowdexit2_recent": 4, "crowdexit2_recent_band": [0.2, 3.0], "crowdexit2_k": 3}"#), "t");
    assert_eq!(p.cx2.w, cxr::Wide { p: cxr::Params { k: 3, n: 8, floor: 0.9, band: (0.3, 3.0) }, base_cx: true, recent: 4, recent_band: (0.2, 3.0), k_a: 0, n_a: 8 });
    assert_eq!((p.cx2.w.max_members(), p.cx2.ga(), p.cx2.guard().max_leavers), (12, None, 2));
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_base": "cx", "crowdexit2_n": 16, "crowdexit2_k": 4, "crowdexit2_k_a": 3, "crowdexit2_n_a": 8}"#), "t");
    assert_eq!((p.cx2.w.max_members(), p.cx2.ga(), p.cx2.guard().max_leavers), (16, Some((8, 2)), 3));
    let fs = p.cx2_fs().unwrap();
    assert_eq!((fs[K_BASE].as_str(), fs[K_KA].as_u64(), fs[K_NA].as_u64(), fs[K_RECENT].as_u64()), (Some("cx"), Some(3), Some(8), Some(0)), "{fs}");
    assert!(p.cx2.meaning().contains("OR 3 or more of the first 8 (group A)"), "{}", p.cx2.meaning());
    // off: everything forgotten, the cap back to 12 once its key is gone
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "off"}"#), "t");
    assert!(!p.cx2.on() && p.cx2.sets.is_empty() && max_floors() == 12 && !CX2_ON.load(Ordering::Relaxed));
    // without the true-balance book: refused, off; with --presend-live-guard: live refused, log
    let (mut p2, orx2) = ctx(&[]);
    p2.cx2_apply(ctl_parse(br#"{"crowdexit2": "log"}"#), "t");
    let (r, _) = drain(&orx2);
    assert!(!p2.cx2.on() && r.iter().any(|x| x["ok"] == false && x["err"].as_str().is_some_and(|e| e.contains("true-balance book"))), "{r:?}");
}

/// one buy of `user` at (slot, index) for the detector's last-buy book
fn buy(p: &mut PsLive, mint: Pk, user: Pk, s: u64, i: u32) {
    let mut out = Vec::new();
    p.det.trade(&pl::Trade { mint, s, i, j: 0, sig: [0; 64], user, buy: true, sol: 1_000_000, tok: 1_000_000, vsol: 40_000_000_000, vtok: 800_000_000_000_000, fbps: 95, cbps: 30, t_rx: 0 }, &mut out);
}

/// the sets follow the book; the verdicts on a fill / a later try's landing; the MIXED set by the detector's last buys; the two
/// thresholds; live: the sender's floors (up to 16), a try that carried the wide set
#[test]
fn dip79_cx2_sets_verdicts_mixed_group_and_live_floors() {
    let _b = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = D79_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, orx) = ctx(&BOOK);
    let _h = Hold::take();
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log"}"#), "t");
    p.cx68_apply(ps68_cx::ctl_parse(br#"{"crowdexit": "log"}"#), "t");
    let (mint, curve) = (h(0x77), h(0x78));
    // the book: 20 band holders 0.3 .. 2.2 % (wallet 0x10 + i holds 0.3 + 0.1 i), a 5% whale = the trigger, ours 1%, one 3.5%, two tiny
    let hold = |i: u8| pct(0.3 + 0.1 * i as f64);
    let b = p.d43.book.as_mut().unwrap();
    b.create(mint, 1000, curve);
    let mut v: Vec<(Pk, u64)> = (0..20u8).map(|i| (h(0x10 + i), hold(i))).collect();
    v.extend([(h(0xAA), pct(5.0)), (USER, pct(1.0)), (h(0xBB), pct(3.5)), (h(0xC1), pct(0.25)), (h(0xC2), pct(0.22))]);
    b.snapshot(mint, curve, &v, 1000, arbx::fast::mono_ns());
    p.det.create(mint, 1000, h(0xEE), h(0xEE), false);
    p.test_win(9, mint, h(0xAA));
    p.cx2_wset(9, &mint);
    p.cx68_wset(9, &mint);
    let set = p.cx2.sets.get(&9).unwrap().back().unwrap().1.clone();
    assert_eq!(set.m.iter().map(|m| m.0).collect::<Vec<_>>(), (4..20u8).rev().map(|i| h(0x10 + i)).collect::<Vec<_>>(), "the 16 biggest of 0.3 .. 3.0 %; trigger, ours, >= 3%, < 0.3% out");
    assert_eq!(set.parts, [0, 16, 0]);
    // a try signed now; 3 of the 16 sell 20% before our buy: no abort at k 4 (CROWDEXIT's own 8: 3 below = its abort)
    let mut att = Att::test(9, mint, [0x31; 64]);
    att.t_send = arbx::feeds::clock::now_ns() + 1;
    p.cx2_sign(&att);
    p.cx68_sign(&att);
    let sell = |p: &mut PsLive, i: u8| { let b = p.d43.book.as_mut().unwrap(); b.post(&arbx::feeds::TokBal { mint, owner: h(0x10 + i), acct: [0x90 + i; 32], amount: (hold(i) as f64 * 0.8) as u64 }, 1001); };
    for i in [19u8, 18, 17] { sell(&mut p, i); }
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 9});
    p.cx68_fill(&mut rec, &att, &mint);
    p.cx2_fill(&mut rec, &att, &mint);
    let c2 = &rec["crowdexit2"];
    assert_eq!((c2["name"].as_str(), c2["mode"].as_str(), c2["n"].as_u64(), c2["below"].as_u64(), c2["would_abort"].as_bool(), c2["k"].as_u64()), (Some(NAME), Some("log"), Some(16), Some(3), Some(false), Some(4)), "{rec}");
    assert_eq!(c2["set"].as_array().unwrap().len(), 16);
    assert_eq!(c2["set"][0][0], bs58::encode(h(0x23)).into_string());
    assert!(c2.get("parts").is_none() && c2.get("carried").is_none() && c2.get("k_a").is_none(), "the plain set: no composition / group fields: {c2}");
    assert_eq!((rec["crowdexit"]["below"].as_u64(), rec["crowdexit"]["would_abort"].as_bool(), rec["crowdexit"]["mode"].as_str()), (Some(3), Some(true), Some("log")), "CROWDEXIT's own verdict beside it, untouched");
    // a 4th one (a SMALL holder of the wide set only) sells: the wide set aborts
    sell(&mut p, 5);
    let mut att2 = Att::test(9, mint, [0x32; 64]);
    att2.t_send = arbx::feeds::clock::now_ns();
    p.cx2_sign(&att2);
    p.cx2_land_note(&att2.sig, &mint, "ata_exists", "");
    let mut land = serde_json::json!({"ev": "presend_attempt_land", "w": 9, "res": "ata_exists"});
    p.cx2_land(&mut land, &att2.sig);
    assert_eq!((land["crowdexit2"]["below"].as_u64(), land["crowdexit2"]["would_abort"].as_bool()), (Some(4), Some(true)), "{land}");
    assert_eq!((p.cx2.n.fills, p.cx2.n.fills_abort, p.cx2.n.lands, p.cx2.n.lands_abort), (1, 0, 1, 1));
    // a try that failed for another reason: no verdict
    p.cx2_land_note(&att2.sig, &mint, "slippage", "");
    let mut land = serde_json::json!({"ev": "presend_attempt_land", "res": "slippage"});
    p.cx2_land(&mut land, &att2.sig);
    assert!(land.get("crowdexit2").is_none());

    // THE STUDY'S MIXED SET on a second token: CROWDEXIT's 8 + the 4 most recent buyers of 0.2 .. 3.0 % (the detector's last buys)
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_base": "cx", "crowdexit2_n": 8, "crowdexit2_recent": 4, "crowdexit2_recent_band": [0.2, 3.0], "crowdexit2_k": 3}"#), "t");
    let (m2, c2k) = (h(0x66), h(0x67));
    let b = p.d43.book.as_mut().unwrap();
    b.create(m2, 2000, c2k);
    b.snapshot(m2, c2k, &v, 2000, arbx::fast::mono_ns());
    p.det.create(m2, 2000, h(0xEE), h(0xEE), false);
    // last buys: the two tiny wallets last of all, then wallets 0x10, 0x11 (0.3 / 0.4 %), then the big ones long ago; 0x12 never bought
    for i in (3..20u8).rev() { buy(&mut p, m2, h(0x10 + i), 2001, 100 - i as u32); }
    buy(&mut p, m2, h(0x11), 2005, 3);
    buy(&mut p, m2, h(0x10), 2005, 9);
    buy(&mut p, m2, h(0xC2), 2006, 0);
    buy(&mut p, m2, h(0xC1), 2006, 1);
    buy(&mut p, m2, h(0xBB), 2007, 0);
    p.test_win(11, m2, h(0xAA));
    p.cx2_wset(11, &m2);
    let s2 = p.cx2.sets.get(&11).unwrap().back().unwrap().1.clone();
    assert_eq!(s2.parts, [8, 0, 4]);
    assert_eq!(s2.m[..8].iter().map(|m| m.0).collect::<Vec<_>>(), (12..20u8).rev().map(|i| h(0x10 + i)).collect::<Vec<_>>(), "BASE = CROWDEXIT's own 8 biggest of 0.5 .. 3.0 %");
    assert_eq!(s2.m[8..].iter().map(|m| m.0).collect::<Vec<_>>(), vec![h(0xC1), h(0xC2), h(0x10), h(0x11)], "the 4 most recent buyers in 0.2 .. 3.0 %: not the 3.5% holder, never one of the 8");
    let mut a3 = Att::test(11, m2, [0x33; 64]);
    a3.t_send = arbx::feeds::clock::now_ns() + 1;
    p.cx2_sign(&a3);
    // a wave of the small recent buyers: 0xC1, 0xC2, 0x10 sell everything: 3 of the 12 -> abort (none of CROWDEXIT's 8 moved)
    let b = p.d43.book.as_mut().unwrap();
    for w in [h(0xC1), h(0xC2), h(0x10)] { b.post(&arbx::feeds::TokBal { mint: m2, owner: w, acct: [w[0] ^ 0xF0; 32], amount: 0 }, 2008); }
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 11});
    p.cx2_fill(&mut rec, &a3, &m2);
    let c2 = &rec["crowdexit2"];
    assert_eq!((c2["n"].as_u64(), c2["below"].as_u64(), c2["would_abort"].as_bool(), c2["k"].as_u64()), (Some(12), Some(3), Some(true), Some(3)), "{rec}");
    assert_eq!(c2["parts"], serde_json::json!([8, 0, 4]));

    // TWO THRESHOLDS (E1 next to today's rule): 3 of the first 8 OR 4 of all 16
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_base": "cx", "crowdexit2_n": 16, "crowdexit2_k": 4, "crowdexit2_k_a": 3, "crowdexit2_n_a": 8}"#), "t");
    p.cx2_wset(9, &mint);
    let mut a4 = Att::test(9, mint, [0x34; 64]);
    a4.t_send = arbx::feeds::clock::now_ns() + 1;
    p.cx2_sign(&a4);
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 9});
    p.cx2_fill(&mut rec, &a4, &mint);
    // (the set was taken AFTER the four sales: nobody is below its new floor yet)
    assert_eq!((rec["crowdexit2"]["n_a"].as_u64(), rec["crowdexit2"]["k_a"].as_u64(), rec["crowdexit2"]["below_a"].as_u64(), rec["crowdexit2"]["would_abort"].as_bool()), (Some(8), Some(3), Some(0), Some(false)), "{rec}");
    for i in [19u8, 18, 16] { let b = p.d43.book.as_mut().unwrap(); b.post(&arbx::feeds::TokBal { mint, owner: h(0x10 + i), acct: [0x90 + i; 32], amount: 0 }, 1002); }
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 9});
    p.cx2_fill(&mut rec, &a4, &mint);
    assert_eq!((rec["crowdexit2"]["below"].as_u64(), rec["crowdexit2"]["below_a"].as_u64(), rec["crowdexit2"]["would_abort"].as_bool(), rec["crowdexit2"]["by"].as_str()), (Some(3), Some(3), Some(true), Some("a")), "today's rule is kept inside the wide set: {rec}");

    // LIVE: the sender's floors from the window's wide set (the real account when the book saw one), up to 16, with group A
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "live", "crowdexit2_base": "cx", "crowdexit2_n": 16, "crowdexit2_k": 4, "crowdexit2_k_a": 3, "crowdexit2_n_a": 8}"#), "t");
    p.cx2_set_verified(Ok("test".into()));
    let _ = drain(&orx);
    let c = live_set(9).expect("a live wide set for the window");
    assert_eq!((c.h.n, c.g.max_leavers, c.ga, c.g.program), (16, 3, Some((8, 2)), arbx::tx::pk(ps68_cx::PROGRAM_DEF)));
    assert!(c.h.f.iter().take(16).any(|f| f.2 == h(0x1A) && f.0 == arbx::pda::ata(&h(0x1A), &mint, &arbx::pda::TOKEN_2022)), "no account seen: the Token-2022 ATA");
    let k17 = c.h.f.iter().take(16).position(|f| f.2 == h(0x21)).unwrap();
    assert_eq!(c.h.f[k17].0, [0x90 + 17; 32], "the book's real account");
    // a try that CARRIED the wide set: its fill says so, and CROWDEXIT's own verdict is in log form on it. (CROWDEXIT live in the main
    // loop's own state: its sender statics belong to the dip68 tests and stay untouched)
    p.cx68.live = LiveSt::Live; p.cx68.mode = M3::Live;
    let mut a5 = Att::test(9, mint, [0x35; 64]);
    a5.t_send = arbx::feeds::clock::now_ns() + 1;
    p.cx2_sign(&a5);
    p.cx68_sign(&a5);
    note_try(&a5.sig, 12, 4);
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 9});
    p.cx68_fill(&mut rec, &a5, &mint);
    assert_eq!(rec["crowdexit"]["mode"], "live");
    p.cx2_fill(&mut rec, &a5, &mint);
    assert_eq!(rec["crowdexit2"]["carried"], serde_json::json!({"n_floors": 12, "dropped": 4}), "{rec}");
    assert_eq!((rec["crowdexit2"]["mode"].as_str(), rec["crowdexit"]["mode"].as_str(), rec["crowdexit"]["guard"].as_str()), (Some("live"), Some("log"), Some("crowdexit2")), "{rec}");
    // a guard abort of that try at its landing: the wide verdict on the land record, counted for CROWDEXIT2 (not for CROWDEXIT)
    g43m::sg_l_note(&a5.sig);
    p.cx2_land_note(&a5.sig, &mint, "deadline", "ix2:custom:0x12345678");
    let mut land = serde_json::json!({"ev": "presend_attempt_land", "res": "guard_abort", "guard_abort": {"kind": "floors_a"}});
    p.cx2_land(&mut land, &a5.sig);
    assert!(land["crowdexit2"]["carried"].is_object() && p.cx2.n.guard_aborts == 1, "{land}");
    assert_eq!(tries_n(), [1, 1, 12, 1]);
    // a set that cannot fail (2 members, no threshold reachable): no live set (the try is what it would be without the key)
    let (m3, c3) = (h(0x55), h(0x56));
    let b = p.d43.book.as_mut().unwrap();
    b.create(m3, 1000, c3);
    b.snapshot(m3, c3, &[(h(0x21), pct(1.0)), (h(0x22), pct(1.1))], 1000, arbx::fast::mono_ns());
    p.test_win(10, m3, h(0xAA));
    p.cx2_wset(10, &m3);
    assert!(live_set(10).is_none());
    // "log": the sender's switch is off at once
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "log", "crowdexit2_base": "cx", "crowdexit2_n": 16, "crowdexit2_k": 4, "crowdexit2_k_a": 3, "crowdexit2_n_a": 8}"#), "t");
    assert!(live_set(9).is_none());
    let fin = p.cx2_finish().unwrap();
    assert_eq!((fin["fills_carried"].as_u64(), fin["guard_aborts"].as_u64(), fin["tries"].as_u64()), (Some(1), Some(1), Some(1)), "{fin}");
    p.cx2_apply(ctl_parse(br#"{"crowdexit2": "off"}"#), "t");
}

/// the tests' window, the sender's shape (the dip68 test's token)
fn swin(id: u64) -> SWin {
    let l = snipe_build::launch_from_target(arbx::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), arbx::tx::pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
    SWin { id, mint: l.mint, launch: l, st_ns: 0, stop_ns: u64::MAX, en_slot: 10, vsol: 40_000_000_000, vtok: 800_000_000_000_000, fr: 0.0125, pos: (1, 0, 0),
        pace: pl::Pace::new(0, 4, 400_000_000), n: 0, done: false, spend: 650_000_000, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: HSet::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None }
}
fn hset(n: u8) -> HSet {
    let mut hs = HSet::default();
    for i in 0..n { hs.f[i as usize] = ([0xA0 + i; 32], 9_000_000 + i as u32, [0xB0 + i; 32]); }
    hs.n = n; hs.why = g43m::WHY_OK; hs.t_snap = arbx::fast::mono_ns();
    hs
}

/// THE TRY BUILDER with a wide set: the program's floor cap (the rest counted, never a failed try), the floors dropped for size, group A
/// in the instruction while it is a real part of the floors carried, one smaller threshold when it is not; the BUILT instruction is
/// given to the guard program's own checks (snipe_guard::logic::assert_checks): the chain decides what the log verdict says
#[test]
fn dip79_cx2_try_builder_cap_size_and_group() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = key.verifying_key().to_bytes();
    let w = swin(5);
    let lh = GuardEnc { disc: 15, op: 4, acct: true };
    let tip = Some((arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), 1_000_000u64));
    let ll = Some(16_777_216u32);
    let al = Some(arbx::tx::pk("GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp"));
    // the wide set's guard: 16 members, k 4 (max_viol 3), our wallet through the allowlist (as today's AMS wallet)
    let x = Cx2 { w: cxr::Wide { base_cx: true, k_a: 3, n_a: 8, ..cxr::Wide::default() }, allowlist: al, ..Default::default() };
    let g = x.guard();
    let hs = hset(16);
    let build = |cap: usize, ga: Option<(u8, u8)>| g43m::try_ixs_k79(Some(&g), w.id, false, false, &hs, arbx::fast::mono_ns(), user, 461_000_123, [9; 32], None, cap, ga, &[], &[], |d| guard_ix_enc(lh, d),
        |gix| { let (mut i, r) = att_ixs_fee(user, &w, 1_234_567, 110_000, 50_000, gix, tip); speed16::add_ll(&mut i, ll); (i, r) });
    let bytes = |gt: &g43m::GTry| build::sign(&build::compile_v0(user, &gt.ixs, [9; 32], &[], &[]).unwrap(), &key).len();
    let gix = |gt: &g43m::GTry| gt.ixs[gt.roles.guard.unwrap_or(2) as usize].clone();
    // ONE threshold, no lookup table: the cap 12 takes 4 off, the size 4 more: 8 floors, 1,231 bytes (the size r134 / r135 measured)
    let gt = build(12, None);
    assert_eq!((gt.used, gt.nf, gt.dropped, bytes(&gt)), (true, 8, 8, 1231));
    let d = gix(&gt).data;
    assert_eq!((d[1], d[10], d[11], d.len()), (sgl::F_DEADLINE | sgl::F_FLOORS, 8, 3, 12 + 4 * 8));
    assert_eq!(gix(&gt).accounts.len(), 1 + 8 + 1, "the wallet, 8 floors, the allowlist last");
    // no cap (usize::MAX = the old builder): the same 8 by size alone; a cap of 6: 6 floors; a cap at max_viol: a check that cannot fail
    assert_eq!((build(usize::MAX, None).nf, build(usize::MAX, None).dropped), (8, 8));
    assert_eq!((build(6, None).nf, build(6, None).dropped), (6, 10));
    let none = build(3, None);
    assert_eq!((none.used, none.nf, none.dropped, gix(&none).data.len()), (true, 0, 13, 10), "our guard with the deadline only");
    // TWO thresholds: group A (the first 8, max_viol_a 2) is a real part only of MORE than 8 floors. With 8 carried the rule is ONE
    // threshold, the smaller (2): the v0.4 bytes, no flag
    let gt = build(12, Some((8, 2)));
    let d = gix(&gt).data;
    assert_eq!((gt.nf, d[1], d[11], d.len(), bytes(&gt)), (8, sgl::F_DEADLINE | sgl::F_FLOORS, 2, 12 + 32, 1231), "3 of 8: today's rule exactly");
    // 12 floors carried (they fit with the buy's lookup table: dip79_alt_tests): the group byte follows max_viol, one byte more
    let g12 = g.ix_ga(user, 461_000_123, &hs, 12, None, Some((8, 2)));
    assert_eq!((g12.data[1], g12.data[10], g12.data[11], g12.data[12], g12.data.len()), (sgl::F_DEADLINE | sgl::F_FLOORS | sgl::F_GROUP_A, 12, 3, 8 | 2 << 4, 13 + 4 * 12));
    assert_eq!(g.ix_ga(user, 461_000_123, &hs, 12, None, None).data.len(), 12 + 4 * 12);
    // the rule's helpers
    assert_eq!((g43m::ga_eff(12, 3, Some((8, 2))), g43m::ga_eff(8, 3, Some((8, 2))), g43m::ga_eff(5, 3, Some((8, 2))), g43m::ga_eff(5, 3, None)), ((3, Some((8, 2))), (2, None), (2, None), (3, None)));
    assert!(g43m::ga_can_fail(3, 3, Some((8, 2))) && !g43m::ga_can_fail(2, 3, Some((8, 2))) && !g43m::ga_can_fail(3, 3, None) && g43m::ga_can_fail(4, 3, None));
    assert_eq!((g.shrink_ga(4, Some((8, 2))), g.shrink_ga(3, Some((8, 2))), g.shrink_ga(5, None), g.shrink_ga(4, None), g.shrink(5), g.shrink(4)), (3, 0, 4, 0, 4, 0));
    // THE PROGRAM'S OWN CHECKS on the built instructions: the chain's answer = the log verdict (arbx::crowdexit::verdict_wide) for
    // every pattern of sellers tried
    let wide = x.w;
    let set: Vec<cxr::Member> = (0..16u8).map(|i| ([0xB0 + i; 32], (hs.f[i as usize].1 as u64) * cxr::UNIT * 10 / 9)).collect();
    let mut s = 0x5DEECE66Du64;
    let mut rnd = move || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    let (mut aborts_a, mut aborts_all, mut passes) = (0, 0, 0);
    for nf in [16usize, 12, 9, 8, 5] {
        let ix = g.ix_ga(user, 461_000_123, &hs, nf, None, Some((8, 2)));
        for _ in 0..2_000 {
            let sold: Vec<bool> = (0..nf).map(|_| rnd() % 5 == 0).collect();
            let amt = |i: usize| if sold[i] { 0 } else { set[i].1 };
            let chain = sgl::assert_checks(&ix.data, || Some(1), |i| (i < nf).then(|| amt(i)), nf);
            let v = cxr::verdict_wide(&set[..nf], |k| amt((k[0] - 0xB0) as usize), &wide);
            match (&chain, v.by) {
                (Err(f), 1) if f.kind == sgl::K_FLOORS_A => aborts_a += 1,
                (Err(f), 2) if f.kind == sgl::K_FLOORS => aborts_all += 1,
                (Ok(_), 0) => passes += 1,
                _ => panic!("{nf} floors, sold {sold:?}: chain {:?} vs the log verdict {v:?}", chain.as_ref().err().map(|f| (f.kind, f.idx, f.cnt))),
            }
        }
    }
    eprintln!("dip79 wide guard, the program's checks = the log verdict on 10,000 seller patterns: {aborts_a} group-A aborts, {aborts_all} aborts over all, {passes} passes");
    assert!(aborts_a > 500 && aborts_all > 500 && passes > 2_000);
}

/// the passes with CROWDEXIT2's own records / fields / lines / parts cut (-> the passes, records out, fields out)
fn cut(p: &[(u8, Vec<String>)]) -> (Vec<(u8, Vec<String>)>, usize, usize) {
    let (mut recs, mut fields) = (0usize, 0usize);
    let ps = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            if j.contains("\"dip79\":") || j.contains("\"ev\":\"crowdexit2_live\"") { recs += 1; return None; }
            let mut t = j.to_string();
            if let Some(x) = cut_key(&t, "crowdexit2") { t = x; fields += 1; }
            if let Some(x) = cut_key(&t, "dip79_crowdexit2") { t = x; }
            Some(format!("R {t}"))
        }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip79_crowdexit2").unwrap_or_else(|| j.to_string()))) }
        else if l.starts_with("L ") && (l.contains("PRESEND LIVE LEDGER MODES dip79") || l.contains("CROWDEXIT2: going live") || l.contains("CROWDEXIT2 live REFUSED")) { recs += 1; None }
        // the status part is behind every older one
        else if l.starts_with("L ") { Some(match l.find(" | CROWDEXIT2 ") { Some(i) => l[..i].to_string(), None => l.clone() }) }
        else { Some(l.clone()) }
    }).collect())).collect();
    (ps, recs, fields)
}

/// GOLDEN: every dip79 key absent = dip78 byte for byte (the dip63 digest); "crowdexit2": "off" with every other key = the same;
/// "log" (plain, the mixed set, two thresholds) and "live" at the first read (HELD) = the same once CROWDEXIT2's own records, fields,
/// lines and parts are cut: no other record moved
#[test]
fn dip79_golden_cx2_absent_off_log_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = D79_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _e = rt.enter();
    let _h = Hold::take();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d, n, arms, fills) = ra_digest(&p);
    eprintln!("dip79 golden, every dip79 key absent: {n} lines, {arms} re-arm arms, {fills} re-arm fills, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "every dip79 key absent: dip78 byte for byte");
    const ALL: &str = r#""crowdexit2_n": 12, "crowdexit2_k": 3, "crowdexit2_floor": 0.9, "crowdexit2_band": [0.3, 3.0], "crowdexit2_base": "cx", "crowdexit2_recent": 4,
        "crowdexit2_recent_band": [0.2, 3.0], "crowdexit2_k_a": 3, "crowdexit2_n_a": 8"#;
    let p = golden_ra_lines(&with(&format!(r#""crowdexit2": "off", {ALL}"#))).unwrap();
    assert_eq!(ra_digest(&p).0, DIP63_GOLDEN_RA, "\"crowdexit2\": \"off\" with every other key: nothing written");
    for (name, keys) in [("log", r#""crowdexit2": "log""#.to_string()), ("log, the mixed set", r#""crowdexit2": "log", "crowdexit2_base": "cx", "crowdexit2_n": 8, "crowdexit2_recent": 4, "crowdexit2_k": 3"#.to_string()),
        ("log, two thresholds + the floor cap", format!(r#""crowdexit2": "log", {ALL}, "guard_max_floors": 16"#)), ("live at the first read (held)", r#""crowdexit2": "live""#.to_string())] {
        let p = golden_ra_lines(&with(&keys)).unwrap();
        let (ps, recs, fields) = cut(&p);
        let (d2, n2, _, fills2) = ra_digest(&ps);
        eprintln!("dip79 golden, crowdexit2 {name}: {n2} lines after the cut ({recs} dip79 records / lines out, crowdexit2 on {fields} records), sha256 {d2}");
        assert!(recs >= 2, "{name}: its change record and line at least");
        // the harness runs without the true-balance book (no RPC snapshot): the key is refused there aloud ("needs the true-balance
        // book") and nothing else moves; with it the fills carry the verdict (dip79_cx2_sets_verdicts_mixed_group_and_live_floors)
        assert!(fields == 0 || fields >= fills2, "{name}: {fields} of {fills2}");
        assert_eq!(d2, DIP63_GOLDEN_RA, "CROWDEXIT2 {name} must not change any other record");
    }
    assert!(!CX2_ON.load(Ordering::Relaxed) && max_floors() == 12);
}
