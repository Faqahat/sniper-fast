// =====================================================================================================================
// bestland (27 Dec 2026), part 1 of its patch: a plan file that changes under a coin-slot's tries (SELLER; SELLER2's: dip111_sl2live_tests.rs)
// =====================================================================================================================
use super::*;
use arbx::sendplan::Plan;
use super::super::super::ps94_sp1::Ab;

fn of(v: &[serde_json::Value], k: &str) -> Vec<String> { v.iter().map(|r| r["sp1"][k].as_str().unwrap_or("-").to_string()).collect() }

/// THE CRASH (r149's engine): plan with five arms, SELLER's tries of a coin-slot going out, then a plan with fewer arms: the kept place of SELLER's cell is
/// not in the new file: the sender thread ended there (every arm's tries with it). And its quiet sister: as many arms in another order = another arm's prices
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn bestland_a_plan_changes_under_the_tries() {
    let _g = locks();
    const Z: u64 = 1_150_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&[]), [None; 3]).await;
    let sh = t.sh();
    // (the arms stand in the file's order of names: ra, rec1, sl1, sr1, t2)
    let c = |p: u64, l: &str| format!(r#"{{"when": "all", "bam": {{"tries": 12, "prices": [{{"cu_price": {p}, "n": 12}}], "lanes": ["{l}"]}}}}"#);
    let mk = |n: &str, v: &[(&str, u64, &str)]| t94::plan(&format!(r#"{{"name": "{n}", "arms": {{{}}}}}"#, v.iter().map(|(a, p, l)| format!(r#""{a}": {}"#, c(*p, l))).collect::<Vec<_>>().join(", ")));
    let five = mk("five", &[("t2", 11_000, "flashblock-ps"), ("ra", 12_000, "flashblock-ps"), ("sr1", 13_000, "flashblock-ps"), ("rec1", 14_000, "flashblock-ps"), ("sl1", 60_000, "flashblock-ps")]);
    let one = mk("one", &[("sl1", 70_000, "speedlanding-ps")]);
    let other = mk("other", &[("bn1", 21_000, "astralane-ps"), ("ra", 22_000, "astralane-ps"), ("rec1", 23_000, "astralane-ps"), ("sl1", 80_000, "speedlanding-ps")]);
    let none = mk("none", &[("ra", 22_000, "astralane-ps"), ("t2", 23_000, "astralane-ps")]);
    let at = |p: &Plan| p.arms.iter().position(|a| a.0 == "sl1");
    assert_eq!((at(&five), at(&one), at(&other), at(&none)), (Some(2), Some(0), Some(3), None));
    // (window, what stands before, what comes, live, the price and lane of the tries after it, their group)
    let sl = |p: &Plan, live: bool| Some(t94::state(live, Ab::Off, p, None));
    let cases: Vec<(&str, Option<ps94_sp1::State>, u64, &str, &str)> = vec![
        ("fewer arms", sl(&one, true), 70_000, "speedlanding-ps", "plan"),
        ("another order", sl(&other, true), 80_000, "speedlanding-ps", "plan"),
        ("no SELLER in it", sl(&none, true), 50_000, "", "out"),
        ("back to log", sl(&five, false), 50_000, "", "today"),
        ("no plan any more", None, 50_000, "", "-"),
    ];
    for (i, (what, new, price, lane, grp)) in cases.into_iter().enumerate() {
        let id = 11_500_001 + i as u64;
        t94::put(&sh, sl(&five, true));
        let slot = t94::at(Z, 0, 10 + 3 * i as u64);
        let (w, x) = sl_win(&mut t, id, slot); let s = shot(slot + 1, 5, 40);
        x.shots.put(s); sh.slot.store(slot, Ordering::Relaxed); t.push(w.clone());
        while t.tries(id).len() < 4 { t.run(1); }
        t94::put(&sh, new);
        let n0 = t.tries(id).len();
        t.run(420);
        x.shots.close(); sh.wins.lock().unwrap().retain(|q| q.id != id); t.run(3); x90::del(id);
        let v = t.tries(id);
        assert!(v.len() == 12, "{what}: the coin-slot's 12 tries all go out, got {}: {:?}", v.len(), sh.f47.sl1.skips.lock().unwrap());
        assert_eq!((t94::prices(&v[..n0]), of(&v[..n0], "grp")), (vec![60_000; n0], vec!["plan".to_string(); n0]), "{what}: before");
        // (one try may have been signed while the new plan was put)
        let after = &v[n0 + 1..];
        assert!(after.len() >= 6 && t94::prices(after).iter().all(|p| *p == price), "{what}: after: {:?}", t94::prices(after));
        assert!(of(after, "grp").iter().all(|g| g == grp), "{what}: {:?}", of(after, "grp"));
        if !lane.is_empty() { assert!(after.iter().all(|r| r["path"] == lane), "{what}: lanes"); }
        for r in after { is_ours(&t, &w, &s, r, 110_000, price, None); }
    }
    // the windows of the other arms go on: the sender lives
    let id = 11_500_020u64; let slot = t94::at(Z, 0, 60);
    let v = t.alone(id, 0, slot, true, 3); assert_eq!(v.len(), 3);
    t94::put(&sh, None);
    t.end();
    lat::test_book(0, None);
}
