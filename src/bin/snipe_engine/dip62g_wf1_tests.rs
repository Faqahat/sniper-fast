// ===================================================================================================================
// dip62g tests, the WF1 half (a child of dip62_tests): WF1's lane probe sends nothing on a lane switched off by "lanes_off" (a
// "lane_off" record instead, no fee); the lane that is on is probed as before
// ===================================================================================================================
use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip62g_wf1_probe_skips_an_off_lane() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let f = preload_file("d62gprobe", &list80());
    let a = ["--presend-live-wf1", "on", "--presend-live-wf1-preload", f.as_str(), "--presend-live-wf1-live-allow", "on", "--presend-live-wf1-guard-program", GUARD,
        "--presend-live-wf1-lane-probe", "1", "--presend-live-wf1-lane-probe-confirm", "fees-only"];
    let mut cf = cfg(&a).unwrap().unwrap();
    cf.routes = "default=lane-a+lane-b".into();
    let (p, atx, orx) = PsLive::for_test(cf, USER);
    let mut c = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), n: 0, t0: 1_700_000_000_000_000_000 };
    c.pump();
    let pcs: Vec<arbx::config::SendPath> = ["lane-a", "lane-b"].iter().map(|n| toml::from_str(&format!("name = \"{n}\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n")).unwrap()).collect();
    let (paths, _) = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    c.p.wf1l_probe_init(paths.list.clone());
    c.p.lo62_ctl_apply(ps62g::ctl_parse(br#"{"lanes_off": ["lane-b"]}"#), "test");
    c.pump();
    assert_eq!(c.p.sh.f47.lanes_off.load(Ordering::Relaxed), 2);
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    c.clock(1000); c.tick(1000);
    std::thread::sleep(Duration::from_millis(1600));
    c.tick(1001);
    std::thread::sleep(Duration::from_millis(1600));
    c.tick(1002);
    let r = c.ev("presend_live_wf1_lane_probe");
    let a: Vec<(String, String)> = r.iter().map(|x| (x["lane"].as_str().unwrap().to_string(), x["what"].as_str().unwrap().to_string())).collect();
    // (the test's runtime is the probe's: lane-a's try goes to 127.0.0.1:1, refused there)
    assert!(a.iter().any(|x| x.0 == "lane-a" && (x.1 == "sent" || x.1 == "dry")), "the lane that is on is probed: {a:?}");
    assert!(a.contains(&("lane-b".into(), "lane_off".into())), "{a:?}");
    assert!(!a.iter().any(|x| x.0 == "lane-b" && x.1 != "lane_off"), "nothing built or sent on the off lane: {a:?}");
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}
