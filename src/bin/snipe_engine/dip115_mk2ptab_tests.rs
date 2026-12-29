// dip115 tests: the reads of the pools' lookup table (ps123_mk2ptab.rs), one by one. No network
use super::super::ps122_mk2plive::TEST_OPEN;
use super::*;
const T: Pk = [0xA7; 32];
fn good(p: &PsLive) -> Table { Table { key: T, deactivation_slot: u64::MAX, last_extended_slot: 100, last_extended_start: 47, authority: Some([3; 32]), addrs: markhor_alt::list(&p.user, p.cx68.allowlist).iter().map(|e| e.key).collect() } }
/// not read at all without the start option; no answer in 10 s is a failed read; the guard's wallet list changes: judged again at once; finality does not go back; an answer for another table counts for nothing
#[test]
fn dip115_mk2pt_small_print() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, _rx) = super::super::ps111_sl2::dip111_sl2_tests::engine(&[]); p.mk2p.on = true; p.mk2p.used = true; p.mk2p.k.l.table = Some(T); let tab = |p: &PsLive| p.mk2p.lv.sh.tab.lock().unwrap().is_some();
    TEST_OPEN.with(|t| t.set(false)); p.mk2pt_tick(); assert!(p.mk2p.tab.st == TSt::Off && p.mk2p.tab.reads == 0); TEST_OPEN.with(|t| t.set(true)); p.mk2pt_tick(); assert!(p.mk2p.tab.reads == 1);
    let g = good(&p); let mut o = g.clone(); o.key = [0xA8; 32]; p.mk2pt_got(Ok((o, 500))); assert!(!tab(&p) && p.mk2p.tab.st != TSt::On, "another table's answer");
    p.mk2pt_got(Ok((g.clone(), 500))); assert!(tab(&p) && p.mk2p.tab.st == TSt::On); p.mk2pt_got(Ok((g.clone(), 101))); assert!(tab(&p) && p.mk2p.tab.st == TSt::On, "an RPC that is behind does not make it young again");
    // the read hangs
    let Some(old) = Instant::now().checked_sub(SILENT + Duration::from_millis(5)) else { return }; p.mk2p.tab.next = None; p.mk2p.tab.res = Arc::default(); p.mk2p.tab.since = Some(old); p.mk2pt_tick(); assert!(!tab(&p) && matches!(&p.mk2p.tab.st, TSt::Blind(e) if e.contains("10 s")) && p.mk2p.tab.next.is_some());
    p.mk2pt_got(Ok((g, 500))); assert!(tab(&p)); let was = p.cx68.allowlist; p.cx68.allowlist = Some([0x5C; 32]); p.mk2pt_tick(); assert!(!tab(&p) && matches!(p.mk2p.tab.st, TSt::Bad(_)), "{:?}", p.mk2p.tab.st); p.cx68.allowlist = was; TEST_OPEN.with(|t| t.set(false));
}
