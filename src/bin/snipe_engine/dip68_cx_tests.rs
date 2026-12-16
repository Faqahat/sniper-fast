// =====================================================================================================================
// dip68 CROWDEXIT tests (ps68_cx.rs; the pure rule and the study's fixtures: src/crowdexit_tests.rs)
//  * the keys, refusals, THE HOLD, live only after the guard check (the check's answer through the test hook), back to log / off
//  * no key / "off" = nothing; the GOLDEN: the dip65 parity passes with "crowdexit" off = dip63's digest (= dip65 / dip67's);
//    with "crowdexit" log: the crowdexit fields / records / status part taken out = the same digest (no decision changed)
//  * the LIVE try: our snipe-guard ASSERT (deadline + the band floors, max_viol k - 1) in place of Lighthouse, its bytes for n 3..8
//    under the largest tip + the loaded-data limit, the floors dropped from the tail past 1,232 bytes; the program's own logic agrees
// =====================================================================================================================
use super::*;
use super::ps68_cx::*;
use super::ps43_guard::{self as g43m, HSet, GTry};
use super::super::dip65_tests::{golden_ra_lines, ra_digest, cut_key, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::ps55_mh1::{Kv, M3};
use arbx::crowdexit as cxr;
use snipe_guard::logic as sgl;

const S: u64 = 1_000_000_000;
const USER: Pk = [0x5Au8; 32];

pub(super) fn ctx(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<Out>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    let (mut p, _atx, orx) = PsLive::for_test(cfg, USER);
    if p.cfg.c43.tbal { p.d43_start(); }
    let _ = drain(&orx);
    (p, orx)
}
pub(super) fn drain(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}
pub(super) const BOOK: [&str; 5] = ["--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-cascade", "on"];

#[test]
fn dip68_cx_ctl_parse() {
    let c = ctl_parse(br#"{"toolmark": "log"}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let c = ctl_parse(br#"{"crowdexit": "live", "crowdexit_k": 2, "crowdexit_n": 6, "crowdexit_floor": 0.85, "crowdexit_band": [0.4, 2.5],
        "crowdexit_program": "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ", "crowdexit_allowlist": "GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp"}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!((c.mode, c.k, c.n, c.floor, c.band), (Kv::Val(M3::Live), Kv::Val(2), Kv::Val(6), Kv::Val(0.85), Kv::Val((0.4, 2.5))));
    assert_eq!(c.prog, Kv::Val(arbx::tx::pk(PROGRAM_DEF)));
    assert!(matches!(c.al, Kv::Val(Some(_))));
    assert_eq!(ctl_parse(br#"{"crowdexit_allowlist": null}"#).unwrap().al, Kv::Val(None), "null = no allowlist");
    for (b, k, why) in [(&br#"{"crowdexit": "on"}"#[..], K_CX, "off | log | live"), (br#"{"crowdexit_k": 0}"#, K_K, "1..12"), (br#"{"crowdexit_k": 13}"#, K_K, "1..12"),
        (br#"{"crowdexit_n": 2.5}"#, K_N, "1..12"), (br#"{"crowdexit_n": 13}"#, K_N, "1..12"), (br#"{"crowdexit_floor": 1.0}"#, K_FLOOR, "0.5..0.99"), (br#"{"crowdexit_band": [3.0, 0.5]}"#, K_BAND, "lo < hi"),
        (br#"{"crowdexit_band": [0.5]}"#, K_BAND, "[lo, hi]"), (br#"{"crowdexit_program": "xyz"}"#, K_PROG, "base58"), (br#"{"crowdexit_allowlist": 3}"#, K_AL, "base58")] {
        let c = ctl_parse(b).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{}: {:?}", String::from_utf8_lossy(b), c.errs);
    }
    assert!(ctl_parse(b"[1]").is_err() && ctl_parse(b"{").is_err());
}

/// no key / "off": nothing (no state, field, record, line, status / run_end / filter-state part; the sender sees nothing)
#[test]
fn dip68_cx_absent_is_off() {
    let (mut p, orx) = ctx(&BOOK);
    p.cx68_apply(ctl_parse(br#"{"toolmark": "log"}"#), "test");
    let (r, l) = drain(&orx);
    assert!(r.is_empty() && l.is_empty() && !p.cx68.used && !p.cx68.on());
    assert!(p.cx68_status().is_empty() && p.cx68_finish().is_none() && p.cx68_fs().is_none() && live_set(1).is_none());
    // "off" (and other keys with it) written: still silent (nothing used until the mode first leaves off)
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "off", "crowdexit_k": 4}"#), "test");
    let (r, l) = drain(&orx);
    assert!(r.is_empty() && l.is_empty() && !p.cx68.used && !p.cx68.on() && live_set(1).is_none() && p.cx68_fs().is_none());
    // a refused value is said even while off
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "off", "crowdexit_k": 40}"#), "test");
    let (r, _) = drain(&orx);
    assert!(p.cx68.used && r.iter().any(|x| x["ok"] == false && x["key"] == K_K));
    let mut rec = serde_json::json!({"ev": "presend_live_fill"});
    p.cx68_land(&mut rec, &[1u8; 64]);
    assert!(rec.get("crowdexit").is_none());
}

/// THE HOLD, the book, --presend-live-guard, live only after the check, a failed check keeps log, off ends live
#[test]
fn dip68_cx_held_verify_and_modes() {
    let _g = CX_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _own = super::Owner::take(); // dip79: other tests' PsLive::for_test leave CROWDEXIT's process-wide live state alone meanwhile
    // no true-balance book: refused, stays off
    let (mut p, orx) = ctx(&[]);
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "log"}"#), "t");
    let (r, l) = drain(&orx);
    assert!(!p.cx68.on() && r.iter().any(|x| x["ok"] == false && x["key"] == K_CX) && l.iter().any(|x| x.contains("needs the true-balance book")), "{l:?}");
    // the first read says live: HELD at log
    let (mut p, orx) = ctx(&BOOK);
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live"}"#), "t");
    let (r, l) = drain(&orx);
    assert!(p.cx68.held && p.cx68.mode == M3::Log && !p.cx68.want_live && p.cx68.live == LiveSt::No);
    assert!(r.iter().any(|x| x["err"] == "held") && l.iter().any(|x| x.contains("is HELD")));
    assert!(p.cx68_status().contains("CROWDEXIT LOG (live HELD)"), "{}", p.cx68_status());
    // a bad value does not release; log releases; then live = VERIFYING (still Lighthouse)
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "bogus"}"#), "t");
    assert!(p.cx68.held);
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "log"}"#), "t");
    assert!(!p.cx68.held && p.cx68.mode == M3::Log);
    let _ = drain(&orx);
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live", "crowdexit_k": 3}"#), "t");
    assert!(p.cx68.want_live && p.cx68.live == LiveSt::Verifying && p.cx68.mode == M3::Log && live_set(1).is_none());
    let (_, l) = drain(&orx);
    assert!(l.iter().any(|x| x.contains("checking the guard")), "{l:?}");
    // the check fails: REFUSED, stays log (no retry until a key changes)
    p.cx68_set_verified(Err("a deadline 50 slots ahead FAILED in simulation (auth)".into()));
    assert!(matches!(p.cx68.live, LiveSt::Refused(_)) && p.cx68.mode == M3::Log);
    let (r, l) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "crowdexit_live" && x["ok"] == false) && l.iter().any(|x| x.contains("live REFUSED")));
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live", "crowdexit_k": 3}"#), "t");
    assert!(matches!(p.cx68.live, LiveSt::Refused(_)), "the same keys: no new check");
    // a guard key changes: checked again; it passes: LIVE
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live", "crowdexit_k": 3, "crowdexit_allowlist": "GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp"}"#), "t");
    assert_eq!(p.cx68.live, LiveSt::Verifying);
    p.cx68_set_verified(Ok("checked".into()));
    assert!(p.cx68.is_live() && p.cx68.mode == M3::Live);
    assert!(p.cx68_status().contains("CROWDEXIT LIVE LIVE ON CHAIN"), "{}", p.cx68_status());
    let (r, _) = drain(&orx);
    assert!(r.iter().any(|x| x["ev"] == "crowdexit_live" && x["ok"] == true));
    // off: everything stops; the sender sees nothing
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "off"}"#), "t");
    assert!(!p.cx68.on() && p.cx68.live == LiveSt::No && live_set(1).is_none());
    let fin = p.cx68_finish().unwrap();
    assert_eq!(fin["verifies"], 2);
    // --presend-live-guard set: live refused (log kept)
    let (mut p, orx) = ctx(&["--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-guard", "holders", "--presend-live-guard-program", "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d"]);
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "log"}"#), "t");
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live"}"#), "t");
    let (_, l) = drain(&orx);
    assert!(p.cx68.mode == M3::Log && !p.cx68.want_live && l.iter().any(|x| x.contains("--presend-live-guard set")), "{l:?}");
}
/// the live tests share the sender's statics
pub(super) static CX_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// the sets: a window's set follows the book (its arm, the trades), the trigger and ours out; a try's set at its signing; the verdicts
/// at the fill / a later try's landing; live: the sender's floors (real accounts from the book, else the ATA of the mint's program)
#[test]
fn dip68_cx_sets_sign_fill_land_and_live_floors() {
    let _g = CX_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _own = super::Owner::take(); // dip79: other tests' PsLive::for_test leave CROWDEXIT's process-wide live state alone meanwhile
    let (mut p, orx) = ctx(&BOOK);
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "log"}"#), "t");
    let mint: Pk = [0x77; 32];
    let curve: Pk = [0x78; 32];
    let pct = |x: f64| (x / 100.0 * cxr::SUPPLY) as u64;
    let h = |b: u8| [b; 32];
    // the book: 10 band holders (0.6 .. 2.4%), a 5% whale = the trigger, ours 1%, one 3.5%
    let b = p.d43.book.as_mut().unwrap();
    b.create(mint, 1000, curve);
    let mut hold: Vec<(Pk, u64)> = (0..10u8).map(|i| (h(0x10 + i), pct(0.6 + 0.2 * i as f64))).collect();
    hold.extend([(h(0xAA), pct(5.0)), (USER, pct(1.0)), (h(0xBB), pct(3.5))]);
    b.snapshot(mint, curve, &hold, 1000, arbx::fast::mono_ns());
    // a window (id 9) armed on the mint with whale h(0xAA)
    p.test_win(9, mint, h(0xAA));
    p.cx68_wset(9, &mint);
    let q = p.cx68.sets.get(&9).unwrap();
    let set = q.back().unwrap().1.clone();
    assert_eq!(set.iter().map(|m| m.0).collect::<Vec<_>>(), (2..10u8).rev().map(|i| h(0x10 + i)).collect::<Vec<_>>(), "the top 8 of the band; trigger, ours, >= 3% out");
    // a try signed now
    let mut att = Att::test(9, mint, [0x31; 64]);
    att.t_send = arbx::feeds::clock::now_ns() + 1;
    p.cx68_sign(&att);
    // three of the set sell 20% before our buy: would_abort; two: not
    let b = p.d43.book.as_mut().unwrap();
    for i in [9u8, 8] { b.post(&arbx::feeds::TokBal { mint, owner: h(0x10 + i), acct: [0x90 + i; 32], amount: pct((0.6 + 0.2 * i as f64) * 0.8) }, 1001); }
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 9});
    p.cx68_fill(&mut rec, &att, &mint);
    assert_eq!((rec["crowdexit"]["n"].as_u64(), rec["crowdexit"]["below"].as_u64(), rec["crowdexit"]["would_abort"].as_bool()), (Some(8), Some(2), Some(false)), "{}", rec);
    assert_eq!(rec["crowdexit"]["name"], NAME);
    assert_eq!(rec["crowdexit"]["set"][0][0], bs58::encode(h(0x19)).into_string());
    let b = p.d43.book.as_mut().unwrap();
    b.post(&arbx::feeds::TokBal { mint, owner: h(0x17), acct: [0x97; 32], amount: 0 }, 1001);
    // a later try that failed ata_exists, at its own position: 3 below
    let mut att2 = Att::test(9, mint, [0x32; 64]);
    att2.t_send = arbx::feeds::clock::now_ns();
    p.cx68_sign(&att2);
    p.cx68_land_note(&att2.sig, &mint, "ata_exists", "");
    let mut land = serde_json::json!({"ev": "presend_attempt_land", "w": 9, "res": "ata_exists"});
    p.cx68_land(&mut land, &att2.sig);
    assert_eq!((land["crowdexit"]["below"].as_u64(), land["crowdexit"]["would_abort"].as_bool()), (Some(3), Some(true)), "{land}");
    assert_eq!((p.cx68.n.fills, p.cx68.n.fills_abort, p.cx68.n.lands, p.cx68.n.lands_abort), (1, 0, 1, 1));
    // a failed try for another reason: no verdict
    p.cx68_land_note(&att2.sig, &mint, "slippage", "");
    let mut land = serde_json::json!({"ev": "presend_attempt_land", "w": 9, "res": "slippage"});
    p.cx68_land(&mut land, &att2.sig);
    assert!(land.get("crowdexit").is_none());
    // LIVE: the sender's floors from the window's set (the real account when the book saw one)
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live"}"#), "t");
    p.cx68_set_verified(Ok("test".into()));
    let _ = drain(&orx);
    let c = live_set(9).expect("a live set for the window");
    assert_eq!((c.h.n, c.g.max_leavers, c.g.n, c.g.program), (8, 2, 8, arbx::tx::pk(PROGRAM_DEF)));
    let k9 = c.h.f.iter().take(8).position(|f| f.2 == h(0x19)).unwrap();
    assert_eq!(c.h.f[k9].0, [0x99; 32], "the book's real account");
    let k5 = c.h.f.iter().take(8).position(|f| f.2 == h(0x15)).unwrap();
    assert_eq!(c.h.f[k5].0, arbx::pda::ata(&h(0x15), &mint, &arbx::pda::TOKEN_2022), "no account seen: the Token-2022 ATA");
    assert_eq!(c.h.f[k5].1, cxr::floor_tokens(pct(1.6), 0.9));
    // a set that cannot fail (fewer than k members): no live set (today's try)
    let m2: Pk = [0x66; 32];
    let b = p.d43.book.as_mut().unwrap();
    b.create(m2, 1000, curve);
    b.snapshot(m2, curve, &[(h(0x21), pct(1.0)), (h(0x22), pct(1.1))], 1000, arbx::fast::mono_ns());
    p.test_win(10, m2, h(0xAA));
    p.cx68_wset(10, &m2);
    assert!(live_set(10).is_none());
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "off"}"#), "t");
    assert!(live_set(9).is_none());
}

/// THE LIVE TRY'S BYTES: the sender's builder (try_ixs_k46) with the CROWDEXIT guard: snipe-guard at index 2 (ASSERT, deadline + floors,
/// max_viol k - 1) in place of Lighthouse; <= 1,232 bytes; the floors dropped from the tail under the largest shapes. Printed for BUILD.md
#[test]
fn dip68_cx_live_try_bytes() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let user = key.verifying_key().to_bytes();
    let l = snipe_build::launch_from_target(arbx::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), arbx::tx::pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
    let w = SWin { id: 5, mint: l.mint, launch: l, st_ns: 0, stop_ns: u64::MAX, en_slot: 10, vsol: 40 * S, vtok: 800_000_000_000_000, fr: 0.0125, pos: (1, 0, 0),
        pace: pl::Pace::new(0, 4, 400_000_000), n: 0, done: false, spend: 650_000_000, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: HSet::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None };
    let lh = GuardEnc { disc: 15, op: 4, acct: true };
    let tips: Vec<Pk> = send::known_tip_accounts(config::SendKind::Helius).iter().map(|a| arbx::tx::pk(a)).collect();
    let cx = Cx68::default();
    let g = cx.guard();
    let mut rows = Vec::new();
    for (tip, ll, name) in [(Some((tips[0], 1_000_000u64)), Some(16_777_216u32), "tip + loaded-data limit (r125)"), (None, None, "no tip")] {
        let lh_try = g43m::try_ixs(None, w.id, &HSet::default(), 0, user, 461_000_123, [9; 32], |d| guard_ix_enc(lh, d), |gix| { let (mut i, r) = att_ixs_fee(user, &w, 1_234_567, 110_000, 50_000, gix, tip); speed16::add_ll(&mut i, ll); (i, r) });
        let lh_bytes = build::sign(&build::compile_v0(user, &lh_try.ixs, [9; 32], &[], &[]).unwrap(), &key).len();
        for n in 3..=8u8 {
            let mut h = HSet::default();
            for i in 0..n { h.f[i as usize] = ([0xA0 + i; 32], 9_000_000 + i as u32, [0xB0 + i; 32]); }
            h.n = n; h.why = g43m::WHY_OK; h.t_snap = arbx::fast::mono_ns();
            let gt: GTry = g43m::try_ixs_k46(Some(&g), w.id, w.rearm, false, &h, arbx::fast::mono_ns(), user, 461_000_123, [9; 32], None, |d| guard_ix_enc(lh, d), |gix| {
                let (mut i, r) = att_ixs_fee(user, &w, 1_234_567, 110_000, 50_000, gix, tip); speed16::add_ll(&mut i, ll); (i, r) });
            let raw = build::sign(&build::compile_v0(user, &gt.ixs, [9; 32], &[], &[]).unwrap(), &key);
            assert!(gt.used && raw.len() <= 1232, "{name} n {n}: {} bytes", raw.len());
            let gix = &gt.ixs[gt.roles.guard.unwrap_or(2) as usize];
            assert_eq!(gix.program, arbx::tx::pk(PROGRAM_DEF));
            assert_eq!(gix.data[0], sgl::OP_ASSERT);
            assert_eq!(gix.accounts[0].key, user);
            if gt.nf > 0 { assert_eq!(gix.accounts.len(), 1 + gt.nf); }
            rows.push(format!("{name}: n {n} -> {} bytes, floors carried {} (dropped {}), Lighthouse try {} bytes", raw.len(), gt.nf, gt.dropped, lh_bytes));
        }
    }
    for r in &rows { eprintln!("dip68 CROWDEXIT live try: {r}"); }
    // the program's own logic: 3 of 8 below aborts, 2 does not (max_viol = k - 1 = 2)
    assert_eq!(cxr::max_viol(3), 2);
}

/// GOLDEN: "crowdexit" off = dip63's digest (= dip65 / dip67's); "log" = the same digest once its own fields / records / status part are
/// taken out (no decision changed); the fills carry the verdict
#[test]
fn dip68_golden_cx_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = CX_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _own = super::Owner::take(); // dip79: other tests' PsLive::for_test leave CROWDEXIT's process-wide live state alone meanwhile
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end_matches('}'));
    let p = golden_ra_lines(&with(r#""crowdexit": "off", "mc1": "off""#)).expect("testdata/presend_parity.json");
    let (d, n, arms, fills) = ra_digest(&p);
    eprintln!("dip68 golden, crowdexit / mc1 off: {n} lines, {arms} re-arm arms, {fills} re-arm fills, sha256 {d}");
    assert_eq!(d, DIP63_GOLDEN_RA, "\"crowdexit\" / \"mc1\" off: the records must be dip67's");
    let p = golden_ra_lines(&with(r#""crowdexit": "log""#)).unwrap();
    let (mut cx_fields, mut cx_recs, mut aborts) = (0usize, 0usize, 0usize);
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            if v.get("dip68").is_some() || v["ev"] == "crowdexit_live" { cx_recs += 1; return None; }
            let mut t = j.to_string();
            if let Some(x) = cut_key(&t, "crowdexit") { t = x; cx_fields += 1; if v["crowdexit"]["would_abort"] == true { aborts += 1; } }
            if let Some(x) = cut_key(&t, "dip68_crowdexit") { t = x; }
            Some(format!("R {t}"))
        } else if let Some(j) = l.strip_prefix("F ") {
            Some(format!("F {}", cut_key(j, "dip68_crowdexit").unwrap_or_else(|| j.to_string())))
        } else if l.starts_with("L ") && (l.contains("dip68") || l.contains("CROWDEXIT")) {
            match l.find(" | CROWDEXIT ") { Some(i) if !l.contains("PRESEND LIVE LEDGER MODES dip68") => Some(l[..i].to_string()), _ => None }
        } else { Some(l.clone()) }
    }).collect())).collect();
    let (d2, n2, ..) = ra_digest(&ps);
    eprintln!("dip68 golden, crowdexit log: {n2} lines after the strip; crowdexit on {cx_fields} records ({aborts} would_abort), {cx_recs} dip68 records out; sha256 {d2}");
    // the harness runs without the true-balance book (no RPC snapshot, no post balances): every T2 / re-arm fill says "no_book"
    assert!(cx_fields >= fills && cx_recs > 0, "the verdicts ran: {cx_fields} of {fills}");
    assert_eq!(d2, DIP63_GOLDEN_RA, "CROWDEXIT in log must not change any other record");
}
