// =====================================================================================================================
// dip74 CROWDEXIT "crowdexit_nosnap" tests (ps68_cx.rs). THE LEAK it closes (r129, MEASURED: ~/sniper-handoff/dip74/BUILD.md): three
// re-arm fills whose fill record says crowdexit {mode: live, would_abort: true} were tries that carried NO guard (901 bytes, no
// "crowdexit" on their presend_attempt): at their signing the mint had no true-balance snapshot yet (the window's first try, 2-9 ms
// before the arm's read answered) or never got one (the read was rate-limited), and without a snapshot no live set is published.
//  * the key absent / "off" = dip73: no live set before a snapshot of the mint; the key is not named in any record or state
//  * "on": a window on a mint the book has tracked FROM ITS CREATE gets its live floors at once from the post balances (real token
//    accounts), its tries say crowdexit.nosnap; once the snapshot is in the set is an ordinary one; switching it while live moves the
//    armed windows' floors at once; a bad value is refused and the old one stays
// =====================================================================================================================
use super::*;
use super::dip68_cx_tests::{ctx, drain, BOOK, CX_TESTS};
use arbx::crowdexit as cxr;

fn pct(x: f64) -> u64 { (x / 100.0 * cxr::SUPPLY) as u64 }
fn h(b: u8) -> Pk { [b; 32] }

#[test]
fn dip74_cx_nosnap_parse() {
    let c = ctl_parse(br#"{"crowdexit": "live"}"#).unwrap();
    assert_eq!(c.nosnap, Kv::Absent);
    assert_eq!(ctl_parse(br#"{"crowdexit_nosnap": "on"}"#).unwrap().nosnap, Kv::Val(true));
    assert_eq!(ctl_parse(br#"{"crowdexit_nosnap": "off"}"#).unwrap().nosnap, Kv::Val(false));
    assert_eq!(ctl_parse(br#"{"crowdexit_nosnap": null}"#).unwrap().nosnap, Kv::Absent);
    for b in [&br#"{"crowdexit_nosnap": true}"#[..], br#"{"crowdexit_nosnap": "live"}"#, br#"{"crowdexit_nosnap": 1}"#] {
        let c = ctl_parse(b).unwrap();
        assert!(c.nosnap == Kv::Bad && c.errs.len() == 1 && c.errs[0].0 == K_NS && c.errs[0].1.contains("on | off"), "{}: {:?}", String::from_utf8_lossy(b), c.errs);
    }
}

/// the six band holders of a mint as the feed's post balances give them (owner h(0x10 + i), its real token account [0x90 + i], 0.8% ..
/// 1.8% of the supply), in slot 1001
fn posts(p: &mut PsLive, mint: Pk) {
    let b = p.d43.book.as_mut().unwrap();
    for i in 0..6u8 { b.post(&arbx::feeds::TokBal { mint, owner: h(0x10 + i), acct: [0x90 + i; 32], amount: pct(0.8 + 0.2 * i as f64) }, 1001); }
}

#[test]
fn dip74_cx_nosnap_floors() {
    let _g = CX_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _own = super::Owner::take(); // dip79: other tests' PsLive::for_test leave CROWDEXIT's process-wide live state alone meanwhile
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _e = rt.enter();
    let (mut p, orx) = ctx(&BOOK);
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "log"}"#), "t");
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live"}"#), "t");
    p.cx68_set_verified(Ok("test".into()));
    assert!(p.cx68.is_live() && !p.cx68.nosnap && !p.cx68.ns_seen);
    // the key was never in the file: it is not named anywhere (dip73's records and state)
    assert!(p.cx68_fs().unwrap().get(K_NS).is_none() && p.cx68_finish().unwrap()["keys"].get(K_NS).is_none());
    let (r, l) = drain(&orx);
    assert!(!r.iter().any(|x| x.to_string().contains(K_NS)) && !l.iter().any(|x| x.contains(K_NS)));
    // MINT A: tracked from its create, its holders known from the post balances only: NO snapshot yet (the arm's read is on its way)
    let (ma, curve, wa) = ([0x71u8; 32], [0x78u8; 32], 7_400_101u64);
    p.d43.book.as_mut().unwrap().create(ma, 1000, curve);
    posts(&mut p, ma);
    p.test_win(wa, ma, h(0xAA));
    p.cx68_wset(wa, &ma);
    // dip73 (the key absent): the LOG set has its six members, but no live set: the try goes out as a Lighthouse try (the leak)
    assert_eq!(p.cx68.sets.get(&wa).unwrap().back().unwrap().1.len(), 6);
    assert!(live_set(wa).is_none(), "no snapshot of the mint: no guard on the try");
    // "crowdexit_nosnap": "on" while live: the armed window gets its floors at once, on the holders' REAL token accounts
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live", "crowdexit_nosnap": "on"}"#), "t");
    assert!(p.cx68.nosnap && p.cx68.ns_seen && p.cx68.is_live(), "no new guard check for this key");
    let c = live_set(wa).expect("floors without a snapshot");
    assert!(c.nosnap && c.h.n == 6 && c.g.max_leavers == 2);
    for i in 0..6u8 {
        let k = c.h.f.iter().take(6).position(|f| f.2 == h(0x10 + i)).unwrap();
        assert_eq!((c.h.f[k].0, c.h.f[k].1), ([0x90 + i; 32], cxr::floor_tokens(pct(0.8 + 0.2 * i as f64), 0.9)));
    }
    assert_eq!(try_json(&c, 6, 0), serde_json::json!({"name": "CROWDEXIT", "n_floors": 6, "max_viol": 2, "set": 6, "nosnap": true}));
    let (r, l) = drain(&orx);
    let ch = r.iter().find(|x| x["ev"] == "presend_live_ledger_mode" && x["ok"] == true).expect("the change record");
    assert_eq!((ch["dip68"][K_NS].as_str(), ch["was"]["dip68"][K_NS].as_str()), (Some("on"), Some("off")), "{ch}");
    assert!(l.iter().any(|x| x.contains("crowdexit_nosnap \"off\" -> \"on\"") && x.contains("crowdexit_nosnap ON: a mint tracked from its create gets its floors without waiting for a snapshot")), "{l:?}");
    assert_eq!(p.cx68_fs().unwrap()[K_NS], "on");
    // a holder sells before the next try: the set follows the book as always (still no snapshot)
    p.d43.book.as_mut().unwrap().post(&arbx::feeds::TokBal { mint: ma, owner: h(0x15), acct: [0x95; 32], amount: 0 }, 1002);
    p.cx68_wset(wa, &ma);
    let c = live_set(wa).unwrap();
    assert!(c.nosnap && c.h.n == 5 && !c.h.f.iter().take(5).any(|f| f.2 == h(0x15)));
    // THE SNAPSHOT ARRIVES (the arm's read): an ordinary set from then on (no "nosnap")
    let hold: Vec<(Pk, u64)> = (0..5u8).map(|i| (h(0x10 + i), pct(0.8 + 0.2 * i as f64))).collect();
    p.d43.book.as_mut().unwrap().snapshot(ma, curve, &hold, 1002, arbx::fast::mono_ns());
    p.cx68_mint(&ma);
    let c = live_set(wa).unwrap();
    assert!(!c.nosnap && c.h.n == 5 && try_json(&c, 5, 0).get("nosnap").is_none());
    // a set that cannot fail (2 band holders) has no floors with or without a snapshot
    let (mb, wb) = ([0x72u8; 32], 7_400_102u64);
    let b = p.d43.book.as_mut().unwrap();
    b.create(mb, 1000, curve);
    for i in 0..2u8 { b.post(&arbx::feeds::TokBal { mint: mb, owner: h(0x20 + i), acct: [0xA0 + i; 32], amount: pct(1.0) }, 1001); }
    p.test_win(wb, mb, h(0xAA));
    p.cx68_wset(wb, &mb);
    assert!(live_set(wb).is_none());
    // a bad value: refused, the old value ("on") stays
    let n0 = p.cx68.ctl_errors;
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live", "crowdexit_nosnap": "yes"}"#), "t");
    assert!(p.cx68.nosnap && p.cx68.ctl_errors == n0 + 1);
    // "off" (or the key removed) while live: a window on a mint without a snapshot loses its floors at once = dip73 again
    let (mc, wc) = ([0x73u8; 32], 7_400_103u64);
    p.d43.book.as_mut().unwrap().create(mc, 1000, curve);
    posts(&mut p, mc);
    p.test_win(wc, mc, h(0xAA));
    p.cx68_wset(wc, &mc);
    assert!(live_set(wc).is_some_and(|c| c.nosnap));
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "live"}"#), "t");
    assert!(!p.cx68.nosnap && live_set(wc).is_none() && live_set(wa).is_some_and(|c| !c.nosnap), "the snapshot-backed set stays");
    assert_eq!(p.cx68_fs().unwrap()[K_NS], "off");
    // the key with CROWDEXIT in log: nothing is published (floors only when live)
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "log", "crowdexit_nosnap": "on"}"#), "t");
    p.cx68_wset(wc, &mc);
    assert!(p.cx68.nosnap && live_set(wc).is_none() && live_set(wa).is_none());
    p.cx68_apply(ctl_parse(br#"{"crowdexit": "off"}"#), "t");
    let _ = drain(&orx);
}
