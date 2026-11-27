// ===================================================================================================================
// dip62g tests: the "lanes_off" hot key (ps62g.rs). A child of dip57_tests (its helpers: Ctx, Tk, the BT flags); WF1's lane probe
// half is dip62g_wf1_tests.rs (a child of dip62_tests).
//   the key's parse and its checks (unknown lane, every lane of a route class off, every lane of a kind's own list off); the pick
//   of every kind (T2 / re-arm / PD7 / probes: ps43_b::pick_route with and without re-route; MH1, BT, WF1: their own pick) never
//   lands on a lane that is off, rotates over the lanes that are on, and is dip62f's pick exactly with none off; on the probe: the
//   record, the line, the sender's mask, the filter state / status / run_end only once set; the sender thread itself (dry, BT2
//   live, three lanes): no try on a lane while it is off, tries on it again once it is back on
// ===================================================================================================================
use super::*;
use super::ps55_mh1::Kv;

const LANES: &str = "default=astralane-ps+bolt-ps+flashblock-ps;jito=astralane-ps+bolt-ps";

fn ctx_routes(routes: &str, extra: &[&str]) -> Ctx {
    let mut cf = cfg(extra).unwrap().unwrap();
    cf.routes = routes.into();
    let (p, atx, orx) = PsLive::for_test(cf, USER);
    let mut c = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), n: 0, launch: true, t0: 1_700_000_000_000_000_000 };
    c.pump();
    c
}
fn lkey(c: &mut Ctx, b: &[u8]) { c.p.lo62_ctl_apply(ps62g::ctl_parse(b), "test"); c.pump(); }
fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }

/// the key's value and its checks (pure)
#[test]
fn dip62g_parse_and_check() {
    use ps62g::*;
    assert_eq!(ctl_parse(b"{}").unwrap(), (Kv::Absent, None));
    assert_eq!(ctl_parse(br#"{"lanes_off": null}"#).unwrap(), (Kv::Absent, None));
    assert_eq!(ctl_parse(br#"{"lanes_off": ["astralane-ps"]}"#).unwrap(), (Kv::Val(s(&["astralane-ps"])), None));
    assert_eq!(ctl_parse(br#"{"lanes_off": ["bolt-ps", "astralane-ps", "bolt-ps"]}"#).unwrap().0, Kv::Val(s(&["astralane-ps", "bolt-ps"])), "sorted, distinct");
    assert_eq!(ctl_parse(br#"{"lanes_off": "astralane-ps, bolt-ps"}"#).unwrap().0, Kv::Val(s(&["astralane-ps", "bolt-ps"])), "a string list");
    assert_eq!(ctl_parse(br#"{"lanes_off": ""}"#).unwrap().0, Kv::Val(vec![]));
    assert_eq!(ctl_parse(br#"{"lanes_off": []}"#).unwrap().0, Kv::Val(vec![]));
    for b in [&br#"{"lanes_off": 3}"#[..], br#"{"lanes_off": [1]}"#, br#"{"lanes_off": {"a": 1}}"#, br#"{"lanes_off": true}"#] {
        let (kv, e) = ctl_parse(b).unwrap();
        assert!(kv == Kv::Bad && e.is_some(), "{}", String::from_utf8_lossy(b));
    }
    assert!(ctl_parse(b"[1]").is_err() && ctl_parse(b"nope").is_err());
    // the routes
    let r = routes_of(LANES);
    assert_eq!(r, vec![("default".to_string(), s(&["astralane-ps", "bolt-ps", "flashblock-ps"])), ("jito".to_string(), s(&["astralane-ps", "bolt-ps"]))]);
    let names = names_of(&r);
    assert_eq!(names, s(&["astralane-ps", "bolt-ps", "flashblock-ps"]));
    assert_eq!((bit(&names, "astralane-ps"), bit(&names, "flashblock-ps"), bit(&names, "helius-swqos"), mask(&names, &s(&["bolt-ps", "flashblock-ps"]))), (1, 4, 0, 6));
    // the checks
    assert!(check(&s(&["astralane-ps"]), &r, &[]).is_ok());
    assert!(check(&[], &r, &[]).is_ok());
    let e = check(&s(&["astralane"]), &r, &[]).unwrap_err();
    assert!(e.contains("\"astralane\" is not a lane") && e.contains("astralane-ps, bolt-ps, flashblock-ps"), "{e}");
    let e = check(&s(&["astralane-ps", "bolt-ps"]), &r, &[]).unwrap_err();
    assert!(e.contains("every lane of route class jito"), "{e}");
    let e = check(&s(&["astralane-ps", "bolt-ps", "flashblock-ps"]), &r, &[]).unwrap_err();
    assert!(e.contains("route class default"), "{e}");
    let bt = s(&["bolt-ps"]);
    let e = check(&s(&["bolt-ps"]), &r, &[("BT", bt.as_slice())]).unwrap_err();
    assert!(e.contains("every lane BT may use (bolt-ps)"), "{e}");
    assert!(check(&s(&["astralane-ps"]), &r, &[("BT", bt.as_slice())]).is_ok());
}

/// one try's lane through the sender's mapping and kind `k`'s pick (0: pick_route no re-route, 1: with re-route, 2: MH1, 3: BT,
/// 4: WF1); `refuse`: lanes whose rate check refuses (a lane's own cap)
fn sim(route: &[&'static str], off: &[&str], seed: usize, k: u8, refuse: &[&str]) -> std::result::Result<&'static str, &'static str> {
    let rs: Vec<String> = s(route);
    let names = ps62g::names_of(&[("default".into(), rs.clone())]);
    let bits: Vec<u64> = rs.iter().map(|n| ps62g::bit(&names, n)).collect();
    let m = ps62g::mask(&names, &s(off));
    let act = if m == 0 { None } else { ps62g::active(m, &bits) };
    let (rn, rk0) = ps62g::plan(&act, rs.len(), seed);
    let take = |j: usize| -> std::result::Result<(), &'static str> { if refuse.contains(&rs[ps62g::at(&act, j)].as_str()) { Err("rate_path") } else { Ok(()) } };
    let i = match k { 0 => ps43_b::pick_route(rn, rk0, false, take).map(|x| x.0), 1 => ps43_b::pick_route(rn, rk0, true, take).map(|x| x.0), 2 => ps55_mh1::pick(rn, rk0, take), 3 => ps57_bt::pick(rn, rk0, take), _ => ps62_wf1::pick(rn, rk0, take) }?;
    Ok(route[ps62g::at(&act, i)])
}

/// EVERY KIND'S PICK: a lane that is off is never chosen (with or without lane refusals, re-route on or off); the rotation runs
/// over the lanes that are on in route order; none off = dip62f's pick (seed mod the route's lanes); back on = picked again
#[test]
fn dip62g_every_kind_never_picks_an_off_lane() {
    let route = ["astralane-ps", "bolt-ps", "flashblock-ps", "speedlanding-ps"];
    for k in 0..5u8 {
        for seed in 0..64usize {
            // none off: exactly the old pick (the planned lane = seed mod 4)
            assert_eq!(sim(&route, &[], seed, k, &[]), Ok(route[seed % 4]), "kind {k} seed {seed}");
            // astralane-ps off: never it; the rotation over the three left
            let on = ["bolt-ps", "flashblock-ps", "speedlanding-ps"];
            assert_eq!(sim(&route, &["astralane-ps"], seed, k, &[]), Ok(on[seed % 3]), "kind {k} seed {seed}");
            // with lane refusals too: never the off lane, whatever the kind does next
            for refuse in [&["bolt-ps"][..], &["flashblock-ps", "speedlanding-ps"], &["bolt-ps", "flashblock-ps", "speedlanding-ps"]] {
                let r = sim(&route, &["astralane-ps"], seed, k, refuse);
                assert!(r != Ok("astralane-ps") && !r.is_ok_and(|x| refuse.contains(&x)), "kind {k} seed {seed} refuse {refuse:?}: {r:?}");
                // every lane that is on refused: no try (never the off lane as a way out)
                if refuse.len() == 3 { assert!(r.is_err()); }
            }
            // two off
            let r = sim(&route, &["astralane-ps", "speedlanding-ps"], seed, k, &["bolt-ps"]);
            assert!(matches!(r, Ok("flashblock-ps")) || (k == 0 && r == Err("rate_path")), "kind {k}: {r:?}");
        }
    }
    // re-route off (dip42): the planned lane refused -> no try (as before), never a move to another lane
    assert_eq!(sim(&route, &["astralane-ps"], 0, 0, &["bolt-ps"]), Err("rate_path"));
    assert_eq!(sim(&route, &["astralane-ps"], 0, 1, &["bolt-ps"]), Ok("flashblock-ps"));
    // back on: picked again
    assert_eq!(sim(&route, &[], 0, 0, &[]), Ok("astralane-ps"));
    assert_eq!(sim(&route, &[], 4, 3, &[]), Ok("astralane-ps"));
    // none off: plan / at are the identity
    let none: Option<Vec<usize>> = None;
    assert_eq!((ps62g::plan(&none, 4, 7), ps62g::at(&none, 3), ps62g::active(0, &[1, 2])), ((4, 3), 3, None));
}

/// ON THE PROBE: absent = nothing (no record, line, filter-state key, status or run_end part; mask 0); a change = the record, the
/// line, the sender's mask; refused values keep the old one; absent again = every lane on (the state stays named)
#[test]
fn dip62g_key_on_the_probe() {
    let mut c = ctx_routes(LANES, &live_flags("d62g", &["--presend-live-bt-lanes", "bolt-ps+flashblock-ps"]));
    let fs0 = c.p.fs_map();
    assert!(fs0.get("lanes_off").is_none() && c.p.lo62_status().is_empty() && c.p.lo62_finish().is_none() && !c.p.d62g.show);
    assert_eq!(c.p.sh.f47.lanes_off.load(Ordering::Relaxed), 0);
    lkey(&mut c, b"{}");
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip62g").is_none()) && !c.p.d62g.show, "absent: nothing");
    assert_eq!(c.p.fs_map(), fs0, "absent: the filter state unchanged");
    // OFF
    lkey(&mut c, br#"{"lanes_off": ["astralane-ps"]}"#);
    assert_eq!((c.p.d62g.off.clone(), c.p.sh.f47.lanes_off.load(Ordering::Relaxed)), (s(&["astralane-ps"]), 1));
    let m: Vec<serde_json::Value> = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r.get("dip62g").is_some()).collect();
    assert_eq!((m.len(), m[0]["ok"].as_bool(), m[0]["dip62g"]["lanes_off"].clone(), m[0]["was"]["dip62g"]["lanes_off"].clone()), (1, Some(true), serde_json::json!(["astralane-ps"]), serde_json::json!([])), "{m:?}");
    assert!(c.lines.iter().any(|l| l.contains("dip62g: lanes_off [none] -> [astralane-ps]") && l.contains("use only lanes bolt-ps, flashblock-ps")), "{:?}", c.lines.last());
    assert_eq!(c.p.fs_map()["lanes_off"], serde_json::json!(["astralane-ps"]));
    assert!(c.p.lo62_status().contains(" | DIP62G LANES OFF astralane-ps"), "{}", c.p.lo62_status());
    // the same again: nothing new
    let n = c.recs.len();
    lkey(&mut c, br#"{"lanes_off": "astralane-ps"}"#);
    assert_eq!(c.recs.len(), n);
    // REFUSED: an unknown lane (the run's lanes listed), every lane of the jito class, every lane BT may use, a bad type
    for (b, want) in [(&br#"{"lanes_off": ["nope-ps"]}"#[..], "astralane-ps, bolt-ps, flashblock-ps"), (br#"{"lanes_off": ["astralane-ps", "bolt-ps"]}"#, "route class jito"),
        (br#"{"lanes_off": ["bolt-ps", "flashblock-ps"]}"#, "every lane BT (--presend-live-bt-lanes) may use"), (br#"{"lanes_off": 7}"#, "a list of lane names")] {
        lkey(&mut c, b);
        let r = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["dip62g"] == true).last().unwrap();
        assert!(r["ok"] == false && r["key"] == "lanes_off" && r["err"].as_str().unwrap().contains(want), "{r}");
        assert_eq!((c.p.d62g.off.clone(), c.p.sh.f47.lanes_off.load(Ordering::Relaxed)), (s(&["astralane-ps"]), 1), "the old value stays");
    }
    assert!(c.lines.iter().any(|l| l.contains("\"lanes_off\" REFUSED") && l.contains("the old value stays (off: astralane-ps)")));
    assert_eq!(c.p.d62g.ctl_errors, 4);
    // two lanes off
    lkey(&mut c, br#"{"lanes_off": ["flashblock-ps", "astralane-ps"]}"#);
    assert_eq!((c.p.d62g.off.clone(), c.p.sh.f47.lanes_off.load(Ordering::Relaxed)), (s(&["astralane-ps", "flashblock-ps"]), 5));
    // BACK ON: absent / [] = none off; the state stays named
    lkey(&mut c, b"{}");
    assert_eq!((c.p.d62g.off.len(), c.p.sh.f47.lanes_off.load(Ordering::Relaxed)), (0, 0));
    assert_eq!(c.p.fs_map()["lanes_off"], serde_json::json!([]));
    let fin = c.p.lo62_finish().unwrap();
    assert_eq!((fin["lanes_off"].clone(), fin["lanes"].clone(), fin["ctl_changes"].as_u64(), fin["ctl_errors"].as_u64()), (serde_json::json!([]), serde_json::json!(["astralane-ps", "bolt-ps", "flashblock-ps"]), Some(3), Some(4)));
    lkey(&mut c, br#"{"lanes_off": ["bolt-ps"]}"#);
    lkey(&mut c, br#"{"lanes_off": []}"#);
    assert_eq!(c.p.sh.f47.lanes_off.load(Ordering::Relaxed), 0);
    // a run without BT's own lanes: bolt-ps + flashblock-ps off is fine (astralane-ps stays on in both classes)
    let mut c = ctx_routes(LANES, &live_flags("d62g2", &[]));
    lkey(&mut c, br#"{"lanes_off": ["bolt-ps", "flashblock-ps"]}"#);
    assert_eq!(c.p.sh.f47.lanes_off.load(Ordering::Relaxed), 6);
    // the control-keys line names the key (only printed with a control file)
    let f = tmp("d62gctl");
    std::fs::write(&f, b"{}").unwrap();
    let c = Ctx::new(&live_flags("d62g3", &["--presend-live-wh-loss", "2:0.05", "--presend-live-ledger-control", f.as_str()]));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP47 CONTROL KEYS") && l.contains("lanes_off (dip62g:") && l.contains("of helius-ps;")), "{:?}", c.lines.iter().filter(|l| l.contains("CONTROL KEYS")).collect::<Vec<_>>());
    let _ = std::fs::remove_file(&f);
}

/// THE SENDER THREAD ITSELF, DRY, three lanes, a live BT2 window: while astralane-ps is off no try goes to it (the others take
/// them, in turn); back on, tries go to it again
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip62g_sender_thread_lane_off_and_on() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const B: u64 = 40_000_000_000;
    let names = ["astralane-ps", "bolt-ps", "flashblock-ps"];
    let mut c = ctx_routes(&format!("default={}", names.join("+")), &live_flags("d62gsender", &["--presend-live-dry", "--presend-live-bt-max-per-sec", "20"]));
    assert!(c.p.cfg.dry);
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let user = key.verifying_key().to_bytes();
    let pcs: Vec<arbx::config::SendPath> = names.iter().map(|n| toml::from_str(&format!("name = \"{n}\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n")).unwrap()).collect();
    let (paths, _) = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), names.iter().map(|n| RouteP { path: paths.list[paths.index(n).unwrap()].clone(), fast: None, bucket: send::TokenBucket::new(40.0, 10) }).collect());
    let sc = SCfg { cfg: c.p.cfg.clone(), user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([3u8; 32], Instant::now(), 1_000));
    c.key(br#"{"bt2": "live"}"#);
    lkey(&mut c, br#"{"lanes_off": ["astralane-ps"]}"#);
    let (sh, out) = (c.p.sh.clone(), c.p.out.clone());
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    let bsh = c.d().sh.clone();
    let wait = |c: &mut Ctx, what: &str, f: &dyn Fn(&Ctx) -> bool| { let t = Instant::now(); loop { c.pump(); if f(c) { return; } if t.elapsed() > Duration::from_secs(8) { panic!("timed out: {what}: skips {:?}", bsh.skips.lock().unwrap()); } std::thread::sleep(Duration::from_millis(5)); } };
    let tries = |c: &Ctx, id: u64, slot: u64| -> Vec<serde_json::Value> { c.ev("presend_attempt").into_iter().filter(|r| r["w"] == id && r["slot"] == slot).collect() };
    let mut tk = Tk::new(62);
    c.create(&tk, B + 10);
    c.busy(&mut tk, B + 11, 10, 6);
    c.clock(B + 12);
    let id = c.wid(&tk.mint);
    wait(&mut c, "five tries", &|c| tries(c, id, B + 12).len() >= 5);
    let t12 = tries(&c, id, B + 12);
    let p12: Vec<&str> = t12.iter().map(|r| r["path"].as_str().unwrap()).collect();
    assert!(!p12.contains(&"astralane-ps") && p12.contains(&"bolt-ps") && p12.contains(&"flashblock-ps"), "{p12:?}");
    assert!(t12.iter().all(|r| r["kind"] == "bt2" && r["dry"] == true));
    assert!(sh.f47.lanes_moved.load(Ordering::Relaxed) >= 1, "tries planned on the off lane were moved");
    // BACK ON: the next slot's tries rotate over all three again
    lkey(&mut c, b"{}");
    c.clock(B + 13);
    wait(&mut c, "tries on every lane", &|c| { let t = tries(c, id, B + 13); t.len() >= 4 && t.iter().any(|r| r["path"] == "astralane-ps") });
    // OFF AGAIN mid-window: no try on it from then on
    lkey(&mut c, br#"{"lanes_off": "astralane-ps"}"#);
    let n13 = tries(&c, id, B + 13).len();
    let u = tk.wal(); let e = tk.buy(u, S / 10); c.tx(B + 13, 30, e);
    wait(&mut c, "more tries", &|c| tries(c, id, B + 13).len() >= n13 + 2);
    // (a try being built at the switch may still carry the old lane: only those after the first two later ones are counted)
    assert!(tries(&c, id, B + 13)[n13 + 1..].iter().all(|r| r["path"] != "astralane-ps"), "{:?}", tries(&c, id, B + 13).iter().map(|r| r["path"].clone()).collect::<Vec<_>>());
    c.key(br#"{"bt2": "log"}"#);
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}
