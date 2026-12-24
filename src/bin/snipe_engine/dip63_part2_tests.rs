// =====================================================================================================================
// dip63 PART 2 tests: the send profiles on the pre-send sender (the real sender thread, dry), the rate rule and its reserve, the A/B
// cell resolved once per window, the HELD rule seen by the sender, the lean window's lifecycle on the main loop (v3 + marker until the
// setup lands, lean after, the account closed only after the last deadline, the setup / close fees in the arm's budget), the records'
// fields and tx_behind, the reactive profile's fan and its one signature.
// =====================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use arbx::sendprof::LaneInfo;

const PROFILES: &str = r#"{"send_profiles": 1, "profiles": {
  "carp": {"cu_limit": 90000, "cu_price": {"ladder": {"min": 10000, "max": 1000000, "levels": 6, "dist": "log"}}, "intents": 3, "copies": 4,
           "lanes": [{"lane": "helius-ps", "w": 2}, {"lane": "nozomi-ps", "w": 1}, {"lane": "zslot-ps", "w": 1, "tip": 2000000}], "deadline_slots": 2, "max_per_sec": 200},
  "tight": {"cu_limit": 90000, "cu_price": {"fixed": 50000}, "intents": 3, "copies": 4, "lanes": [{"lane": "helius-ps", "w": 1}], "deadline_slots": 1, "max_per_sec": 2},
  "lean6": {"shape": "lean", "cu_limit": 60000, "cu_price": {"fixed": 90000}, "intents": 3, "copies": 2, "lanes": [{"lane": "helius-ps", "w": 1}, {"lane": "nozomi-ps", "w": 1}],
            "deadline_slots": 1, "max_per_sec": 200, "setup_lane": "staked-rpc"},
  "carp2": {"cu_limit": 80000, "cu_price": {"fixed": 7000}, "intents": 1, "copies": 1, "lanes": [{"lane": "nozomi-ps", "w": 1}], "deadline_slots": 1, "max_per_sec": 50},
  "react1": {"use": "reactive", "cu_limit": 77000, "cu_price": {"fixed": 2500000}, "intents": 1, "copies": 1,
             "lanes": [{"lane": "nozomi", "w": 1, "tip": 2000000}, {"lane": "helius-swqos", "w": 1}], "deadline_slots": 1, "max_per_sec": 10}}}"#;

const SLOT: u64 = 64_000_000_000;
const BH: [u8; 32] = [0x5A; 32];

async fn test_paths() -> Arc<send::Paths> {
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 100000\n"),
        toml_of("name = \"nozomi-ps\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t63\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"zslot-ps\"\nkind = \"0slot\"\nurl = \"http://127.0.0.1:1/?api-key=t63\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
        toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://127.0.0.1:1/?c=t63r\"\ntip_lamports = 1000000\n"),
        toml_of("name = \"helius-swqos\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast?swqos_only=true\"\ntip_lamports = 200000\n"),
    ];
    send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}
fn lanes_of(paths: &send::Paths) -> Vec<LaneInfo> { paths.list.iter().map(|p| LaneInfo::of_kind(&p.name, true, p.kind.min_tip(), &sct::kind_name(p.kind))).collect() }
/// a snapshot: the test profile file + these assignments
fn snap(lanes: &[LaneInfo], set: &[(ArmK, sct::Assign)], version: u64) -> Arc<SendState> {
    let f = arbx::sendprof::parse(PROFILES.as_bytes(), lanes).unwrap();
    let mut s = SendState::base();
    s.file = Arc::new(f);
    // dip63 part 3: the lean interlock open (these tests assume the lead's simulation of the lean shape passed)
    s.lean_ok = true;
    for (a, x) in set { s.assign[*a as usize] = x.clone(); }
    s.version = version;
    Arc::new(s)
}
fn one(n: &str) -> sct::Assign { sct::Assign::One(n.into()) }
fn rx_recs(orx: &crossbeam_channel::Receiver<Out>, into: &mut Vec<serde_json::Value>) { while let Ok(o) = orx.try_recv() { if let Some(r) = o.rec() { into.push(r); } } }

/// THE SENDER THREAD (dry) with four windows: T2 on "carp" (3 intents x 4 copies per slot, a 6-level ladder, lanes 2:1:1, a lane tip
/// override, deadline + 2), a re-arm on "tight" (max_per_sec 2: copies beyond its bucket are rate_skip, never sent later), a PD7 window
/// with no key (its tries are the base path's: no profile field), a DEVX window on "lean6" (its setup once on the setup lane, v3 tries
/// with the marker until the main loop says the setup landed, lean tries after)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_sender_profile_plan_rate_and_lean() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let paths = test_paths().await;
    let lanes = lanes_of(&paths);
    let mut cfg = gold::gold_cfg();
    cfg.dry = true;
    cfg.max_per_sec = 1_000;
    cfg.path_max_per_sec = 1_000;
    let key = SigningKey::from_bytes(&[0x63; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().filter(|p| p.name.ends_with("-ps") || p.name == "staked-rpc")
        .map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    let s = snap(&lanes, &[(ArmK::T2, one("carp")), (ArmK::Rearm, one("tight")), (ArmK::Devx, one("lean6"))], 1);
    let carp = s.file.get("carp").unwrap().clone();
    *p.sh.sp63.over.lock().unwrap() = Some(s);
    let (sh, out) = (p.sh.clone(), p.out.clone());
    sh.slot.store(SLOT, Ordering::Relaxed);
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    // the sender's first pass takes the snapshot (windows armed before a snapshot leaves all-base are pinned on base)
    std::thread::sleep(Duration::from_millis(40));
    let now = arbx::fast::mono_ns();
    let mk = |id: u64, rearm: bool, pd7: Option<ps52_predl7::Pd7W>| {
        let mut w = gold::gold_win(id, rearm, pd7, 0);
        w.st_ns = now; w.stop_ns = now + 10_000_000_000; w.en_slot = SLOT + 10; w.pace = pl::Pace::new(now, 1, 400_000_000);
        w
    };
    {
        let mut g = sh.wins.lock().unwrap();
        g.push(mk(901, false, None));
        g.push(mk(902, true, None));
        g.push(mk(903, false, Some(gold::gold_pd7(0))));
        g.push(mk(904, false, Some(gold::gold_pd7(4))));
    }
    let mut recs: Vec<serde_json::Value> = Vec::new();
    let t = Instant::now();
    let mut flipped = false;
    while t.elapsed() < Duration::from_millis(1_300) {
        let ms = t.elapsed().as_millis() as u64;
        sh.slot.store(SLOT + ms / 400, Ordering::Relaxed);
        // the main loop's flip of the lean window (its setup "landed") half way
        if !flipped && ms >= 650 {
            let c = sh.sp63.lean.lock().unwrap().get(&904).cloned().expect("the lean window's cell, registered at its first sight");
            c.st.store(LEAN_ON, Ordering::Release);
            flipped = true;
        }
        rx_recs(&orx, &mut recs);
        std::thread::sleep(Duration::from_millis(2));
    }
    // the windows leave first (the sender's next pass lets their resolution and lean cells go), then the stop
    sh.wins.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(60));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    rx_recs(&orx, &mut recs);
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let tries = |w: u64| -> Vec<serde_json::Value> { recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == w).cloned().collect() };

    // ---- T2 on "carp": every copy's fields, the ladder, the deadline, the lane tips
    let t2 = tries(901);
    assert!(t2.len() >= 24, "about 3 intents x 4 copies per 400 ms for 1.3 s: {}", t2.len());
    assert_eq!(t2.len() as u64, sh.sp63.cnt.get("t2/carp", C_TRIES), "every try counted");
    let lv = arbx::sendprof::levels(&carp.cu_price);
    for (m, r) in t2.iter().enumerate() {
        let (j, c, slot) = (r["intent"].as_u64().unwrap() as u32, r["copy"].as_u64().unwrap() as u32, r["slot"].as_u64().unwrap());
        assert_eq!((r["sp"].as_str(), r["sp_cell"].is_null(), r["shape"].as_str(), r["cu_limit"].as_u64(), r["cu"].as_u64()), (Some("carp"), true, Some("v3"), Some(90_000), Some(90_000)), "{r}");
        // part 4: the ladder level (intent x copies + copy) % levels + the window's running copy index m (no rate_skip here)
        assert_eq!(r["cu_price"].as_u64(), Some(carp.signed_price(j, c, m as u64)), "ladder level + copy index: {r}");
        assert_eq!(r["cu_price"].as_u64(), Some(lv[((j * 4 + c) % 6) as usize] + m as u64));
        assert_eq!(r["deadline"].as_u64(), Some((slot + 2).min(SLOT + 10)), "slot + deadline_slots: {r}");
        let want_tip = match r["lane"].as_str().unwrap() { "helius-ps" => 100_000, "nozomi-ps" => 1_000_000, "zslot-ps" => 2_000_000, x => panic!("lane {x}") };
        assert_eq!((r["tip"].as_u64(), r["path"].as_str()), (Some(want_tip), r["lane"].as_str()), "the lane's tip / the profile's override: {r}");
        assert!(r["tip_acct"].as_str().is_some() && r["bytes"].as_u64().unwrap() <= 1232 && r.get("marker").is_none());
    }
    // the copies of one intent go back to back; the intents of a slot evenly (~133 ms apart), numbered from 0 in each slot
    let mut intents: Vec<(u64, u64, Vec<&serde_json::Value>)> = Vec::new();
    for r in &t2 {
        let k = (r["slot"].as_u64().unwrap(), r["intent"].as_u64().unwrap());
        match intents.last_mut() { Some(x) if (x.0, x.1) == k => x.2.push(r), _ => intents.push((k.0, k.1, vec![r])) }
    }
    for (s, j, v) in &intents[..intents.len() - 1] {
        assert_eq!(v.iter().map(|r| r["copy"].as_u64().unwrap()).collect::<Vec<_>>(), vec![0, 1, 2, 3], "slot {s} intent {j}: its 4 copies");
        let ts: Vec<u64> = v.iter().map(|r| r["t"].as_u64().unwrap()).collect();
        assert!(ts[3] - ts[0] < 60_000_000, "back to back: {:?} ms", (ts[3] - ts[0]) / 1_000_000);
    }
    for w in intents.windows(2) {
        let dt = (w[1].2[0]["t"].as_u64().unwrap() - w[0].2[0]["t"].as_u64().unwrap()) as f64 / 1e6;
        assert!((60.0..260.0).contains(&dt), "intents ~133 ms apart: {dt}");
        if w[1].0 == w[0].0 { assert_eq!(w[1].1, w[0].1 + 1, "numbered in their slot"); } else { assert_eq!(w[1].1, 0, "a new slot starts at intent 0"); }
    }
    // the lanes: exactly 2:1:1 over every 4 consecutive copies (the smooth weighted cycle, seeded by the window id)
    let ln: Vec<&str> = t2.iter().map(|r| r["lane"].as_str().unwrap()).collect();
    for w in ln.chunks_exact(4) { assert_eq!((w.iter().filter(|x| **x == "helius-ps").count(), w.iter().filter(|x| **x == "nozomi-ps").count(), w.iter().filter(|x| **x == "zslot-ps").count()), (2, 1, 1), "{ln:?}"); }
    let cy = arbx::sendprof::lane_cycle(&carp);
    for (m, l) in ln.iter().enumerate() { assert_eq!(*l, carp.lanes[cy[((901 + m as u64) % 4) as usize]].lane, "copy {m}: the cycle at seed = the window id"); }
    let sigs: std::collections::HashSet<&str> = t2.iter().map(|r| r["sig"].as_str().unwrap()).collect();
    assert_eq!(sigs.len(), t2.len(), "every copy signed separately");

    // ---- the re-arm on "tight": its own bucket (2/s, burst 1) lets ~1 + 2/s through; the rest are rate_skip (counted, never sent later)
    let ra = tries(902);
    let skip = sh.sp63.cnt.get("rearm/tight", C_SKIP);
    assert!((1..=5).contains(&ra.len()), "the profile's own cap: {} tries", ra.len());
    assert!(skip >= 15, "{skip} copies rate_skip");
    assert_eq!(ra.len() as u64, sh.sp63.cnt.get("rearm/tight", C_TRIES));
    assert!(sh.skips.lock().unwrap().get("sp_cap").copied().unwrap_or(0) >= skip, "the reason in the not-sent counts");
    // the fixed price + the window's running copy index (part 4: rate_skip copies count too, so the offsets are distinct, not 0..n)
    assert!(ra.iter().all(|r| r["kind"] == "rearm" && r["sp"] == "tight" && r["cu_price"].as_u64().is_some_and(|x| (50_000..50_000 + 1_000).contains(&x))), "{ra:?}");
    assert_eq!(ra.iter().map(|r| r["cu_price"].as_u64().unwrap()).collect::<std::collections::HashSet<u64>>().len(), ra.len());

    // ---- the PD7 window has no key: the base path's tries (no profile field), its own recipe
    let pd = tries(903);
    assert!(!pd.is_empty() && pd.iter().all(|r| r.get("sp").is_none() && r.get("intent").is_none() && r["kind"] == "predl7" && r["cu"] == 110_000), "{:?}", pd.first());

    // ---- the DEVX window on "lean6": ONE setup on staked-rpc at the top price; v3 + marker before the flip, lean after
    let su: Vec<&serde_json::Value> = recs.iter().filter(|r| r["ev"] == "presend_live_setup" && r["w"] == 904).collect();
    assert_eq!(su.len(), 1, "one setup per window");
    assert_eq!((su[0]["path"].as_str(), su[0]["cu"].as_u64(), su[0]["cu_price"].as_u64(), su[0]["sp"].as_str(), su[0]["setup"].as_bool(), su[0]["deadline"].as_u64(), su[0]["kind"].as_str()),
        (Some("staked-rpc"), Some(SETUP_CU as u64), Some(90_000), Some("lean6"), Some(true), Some(su[0]["slot"].as_u64().unwrap() + SETUP_DL), Some("devx")), "{}", su[0]);
    let dx = tries(904);
    let (before, after): (Vec<&serde_json::Value>, Vec<&serde_json::Value>) = dx.iter().partition(|r| r["shape"] == "v3");
    assert!(before.len() >= 4 && after.len() >= 4, "v3 then lean: {} / {}", before.len(), after.len());
    assert!(before.iter().all(|r| r["marker"] == true && r["kind"] == "devx" && r["predl7"]["check"].is_string()), "{}", before[0]);
    // dip63 part 5: the v3 + marker tries carry the ATA creates: the run's CU limit (110,000), never the lean profile's 60,000
    assert!(before.iter().all(|r| r["cu_limit"] == 110_000 && r["cu"] == 110_000), "{}", before[0]);
    assert!(after.iter().all(|r| r["shape"] == "lean" && r.get("marker").is_none() && r["cu_limit"] == 60_000 && r["cu"] == 60_000));
    let last_v3 = before.iter().map(|r| r["t"].as_u64().unwrap()).max().unwrap();
    assert!(after.iter().all(|r| r["t"].as_u64().unwrap() > last_v3), "no v3 try after the first lean one");
    assert!(after[0]["bytes"].as_u64() < before[0]["bytes"].as_u64(), "the lean try has no ATA creates: {} vs {}", after[0]["bytes"], before[0]["bytes"]);
    assert_eq!(sh.sp63.cnt.get("devx/lean6", C_SETUP), 1);
    // the windows left: their resolution and lean cells are gone
    assert!(sh.sp63.lean.lock().unwrap().is_empty());
}

/// PART 4: EVERY COPY A DISTINCT TRANSACTION (deterministic: send_intent driven directly, no sender thread, no clock in the plan): ONE
/// FULL SLOT of a 3 x 12 profile on ONE lane with a 5-level ladder (fewer levels than copies: each level 7 or 8 times in the slot, the
/// same lane, deadline, limit and blockhash for all) -> 36 copies, 36 distinct CU prices (the level kept + the window's running copy
/// index), 36 distinct signatures = 36 distinct messages (ed25519 is deterministic: one message, one signature). Before part 4 the slot
/// signed only the 5 ladder prices: two copies of a level on the same tip account were byte-identical (the flaky "every copy signed
/// separately" of dip63_sender_profile_plan_rate_and_lean)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_profile_copies_all_distinct() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let paths = test_paths().await;
    let lanes = lanes_of(&paths);
    let mut cfg = gold::gold_cfg();
    cfg.dry = true;
    cfg.max_per_sec = 1_000;
    cfg.path_max_per_sec = 1_000;
    let key = SigningKey::from_bytes(&[0x64; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().filter(|p| p.name.ends_with("-ps")).map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    const C312: &str = r#"{"send_profiles": 1, "profiles": {"c312": {"cu_limit": 90000, "cu_price": {"ladder": {"min": 10000, "max": 600000, "levels": 5, "dist": "log"}},
        "intents": 3, "copies": 12, "lanes": [{"lane": "nozomi-ps", "w": 1}], "deadline_slots": 2, "max_per_sec": 200}}}"#;
    let f = arbx::sendprof::parse(C312.as_bytes(), &lanes).unwrap();
    let prof = f.get("c312").unwrap().clone();
    let mut st = SendState::base();
    st.file = Arc::new(f);
    st.assign[ArmK::T2 as usize] = one("c312");
    st.version = 1;
    *p.sh.sp63.over.lock().unwrap() = Some(Arc::new(st));
    let sh = p.sh.clone();
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    let mut s63 = Snd63::new(&sc);
    // the sender's first pass takes the snapshot (windows armed while it leaves all-base stay on base), an empty pass ends the pin
    s63.sync(&sh);
    s63.begin();
    s63.end(&sh);
    let now = arbx::fast::mono_ns();
    let mut w = gold::gold_win(931, false, None, 0);
    w.st_ns = now; w.stop_ns = now + 10_000_000_000; w.en_slot = SLOT + 10;
    s63.begin();
    assert!(!s63.see(&w, &sh), "a v3 profile: no setup");
    assert!(s63.is_prof(931), "resolved to c312");
    let (out, atx) = (p.out.clone(), crossbeam_channel::unbounded::<Att>().0);
    let mut global = send::TokenBucket::new(1_000.0, 250);
    let (mut body, mut req, mut warned) = (Vec::new(), Vec::new(), FxHashMap::default());
    // the slot's three intents (the sender's pace would space them ~133 ms apart: nothing in the tx depends on when)
    for _ in 0..3 {
        let x = Ix63 { w: &w, slot: SLOT, now: arbx::fast::mono_ns(), t0: now, leader: "L", client: "AgaveBam", lim: None, ab46: 0, leak43: None, bdv: None, rfv: None, rgv: None, rv7: None,
            lead61: false, p61_i: 0, f98: None };
        send_intent(&sh, &sc, &mut s63, &mut global, &out, &atx, x, &mut body, &mut req, &mut warned);
    }
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let mut recs: Vec<serde_json::Value> = Vec::new();
    rx_recs(&orx, &mut recs);
    let t: Vec<&serde_json::Value> = recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 931).collect();
    assert_eq!(t.len(), 36, "a full slot: 3 intents x 12 copies, no rate_skip (not sent: {:?})", sh.skips.lock().unwrap());
    let lv = arbx::sendprof::levels(&prof.cu_price);
    assert_eq!(lv.len(), 5);
    let ladder_only: std::collections::HashSet<u64> = (0..36u32).map(|m| prof.copy_price(m / 12, m % 12)).collect();
    assert_eq!(ladder_only.len(), 5, "the ladder alone: 5 prices for the slot's 36 copies (each level 7 or 8 times)");
    for (m, r) in t.iter().enumerate() {
        let (j, c) = (r["intent"].as_u64().unwrap() as u32, r["copy"].as_u64().unwrap() as u32);
        assert_eq!((j, c), ((m / 12) as u32, (m % 12) as u32), "intent j's copies back to back");
        assert_eq!(r["cu_price"].as_u64(), Some(lv[m % 5] + m as u64), "the level kept + the running copy index: {r}");
        assert_eq!(r["cu_price"].as_u64(), Some(prof.signed_price(j, c, m as u64)));
        assert_eq!((r["lane"].as_str(), r["slot"].as_u64(), r["deadline"].as_u64(), r["lim"].as_f64(), r["cu_limit"].as_u64()),
            (Some("nozomi-ps"), Some(SLOT), Some(SLOT + 2), t[0]["lim"].as_f64(), Some(90_000)), "one lane, one deadline, one limit: {r}");
    }
    let prices: std::collections::HashSet<u64> = t.iter().map(|r| r["cu_price"].as_u64().unwrap()).collect();
    let sigs: std::collections::HashSet<&str> = t.iter().map(|r| r["sig"].as_str().unwrap()).collect();
    assert_eq!((prices.len(), sigs.len()), (36, 36), "every copy its own price and its own message");
    assert_eq!(sh.sp63.cnt.get("t2/c312", C_TRIES), 36);
}

/// PART 5 (THE SIMULATION, SIMULATION.md): A LEAN WINDOW'S V3-SHAPED TRIES TAKE THE RUN'S CU LIMIT. On mainnet a v3 try with the marker
/// set (the ATA creates inside) used 79,337 CU filled and ran out of compute at the buy under the lean profile's 60,000
/// (ProgramFailedToComplete): before the setup landed (v3 + marker) and after a failed / unseen setup (plain v3) a lean window's tries go
/// at max(the profile's cu_limit, --presend-live-cu-limit); its lean tries keep the profile's 60,000 (51.8k used filled). Deterministic:
/// send_intent driven directly in each lean-cell state; the tx's own SetComputeUnitLimit checked through copy_ixs, as send_intent calls it
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_lean_window_v3_tries_take_the_run_cu_limit() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let paths = test_paths().await;
    let lanes = lanes_of(&paths);
    let mut cfg = gold::gold_cfg();
    cfg.dry = true;
    cfg.max_per_sec = 1_000;
    cfg.path_max_per_sec = 1_000;
    assert_eq!(cfg.cu_limit, 110_000, "r123's --presend-live-cu-limit");
    let key = SigningKey::from_bytes(&[0x65; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), paths.list.iter().filter(|p| p.name.ends_with("-ps")).map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *p.sh.sp63.over.lock().unwrap() = Some(snap(&lanes, &[(ArmK::T2, one("lean6"))], 1));
    let sh = p.sh.clone();
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    let mut s63 = Snd63::new(&sc);
    s63.sync(&sh);
    s63.begin();
    s63.end(&sh);
    let now = arbx::fast::mono_ns();
    let mut w = gold::gold_win(941, false, None, 0);
    w.st_ns = now; w.stop_ns = now + 10_000_000_000; w.en_slot = SLOT + 10;
    s63.begin();
    assert!(s63.see(&w, &sh), "a lean window: its setup is due");
    let cell = sh.sp63.lean.lock().unwrap().get(&941).cloned().unwrap();
    let (out, atx) = (p.out.clone(), crossbeam_channel::unbounded::<Att>().0);
    let mut global = send::TokenBucket::new(1_000.0, 250);
    let (mut body, mut req, mut warned) = (Vec::new(), Vec::new(), FxHashMap::default());
    let mut recs: Vec<serde_json::Value> = Vec::new();
    // one intent (2 copies) per lean-cell state: WAIT (v3 + marker), OFF (plain v3: the setup failed / unseen), ON (lean)
    for (st, slot) in [(LEAN_WAIT, SLOT), (LEAN_OFF, SLOT + 1), (LEAN_ON, SLOT + 2)] {
        cell.st.store(st, Ordering::Release);
        let x = Ix63 { w: &w, slot, now: arbx::fast::mono_ns(), t0: now, leader: "L", client: "AgaveBam", lim: None, ab46: 0, leak43: None, bdv: None, rfv: None, rgv: None, rv7: None,
            lead61: false, p61_i: 0, f98: None };
        send_intent(&sh, &sc, &mut s63, &mut global, &out, &atx, x, &mut body, &mut req, &mut warned);
        rx_recs(&orx, &mut recs);
    }
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let t: Vec<&serde_json::Value> = recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 941).collect();
    assert_eq!(t.len(), 6, "2 copies x 3 states (not sent: {:?})", sh.skips.lock().unwrap());
    for r in &t[..2] { assert_eq!((r["shape"].as_str(), r["marker"].as_bool(), r["cu_limit"].as_u64(), r["cu"].as_u64()), (Some("v3"), Some(true), Some(110_000), Some(110_000)), "WAIT: {r}"); }
    for r in &t[2..4] { assert_eq!((r["shape"].as_str(), r.get("marker").is_none(), r["cu_limit"].as_u64(), r["cu"].as_u64()), (Some("v3"), true, Some(110_000), Some(110_000)), "OFF: {r}"); }
    for r in &t[4..] { assert_eq!((r["shape"].as_str(), r.get("marker").is_none(), r["cu_limit"].as_u64(), r["cu"].as_u64()), (Some("lean"), true, Some(60_000), Some(60_000)), "ON: {r}"); }
    // the pure rule, and the instruction itself: copy_ixs at v3_cu's value puts it in the tx's SetComputeUnitLimit
    let f = arbx::sendprof::parse(PROFILES.as_bytes(), &lanes).unwrap();
    let (lean6, carp) = (f.get("lean6").unwrap().clone(), f.get("carp2").unwrap().clone());
    assert_eq!((v3_cu(&lean6, 110_000), v3_cu(&lean6, 50_000), v3_cu(&carp, 110_000)), (110_000, 60_000, 80_000), "a lean profile: max(its own, the run's); a v3 profile: its own");
    let g = guard_ix_enc(GuardEnc { disc: 15, op: 5, acct: false }, SLOT + 1);
    let (vm, _, _) = copy_ixs(user, &w, 7, v3_cu(&lean6, 110_000), 90_000, g.clone(), None, None, false, true);
    assert_eq!(vm[0].data, build::cu_limit_ix(110_000).data);
    let (ln, _, _) = copy_ixs(user, &w, 7, lean6.cu_limit, 90_000, g, None, None, true, false);
    assert_eq!(ln[0].data, build::cu_limit_ix(60_000).data);
}

/// THE RATE RULE's pure parts: the reserve (half of the lane's and the global bucket's burst, half of the lane's [[send]] budget) and
/// the lane walk (the planned lane, then the next with room; a global refusal ends it)
#[test]
fn dip63_rate_reserve_and_lane_walk() {
    let now = 1_000_000_000u64;
    let mut g = send::TokenBucket::new(40.0, 10);
    let mut l = send::TokenBucket::new(40.0, 10);
    assert_eq!(reserve_ok(&g, &l, None, now), Ok(()));
    for _ in 0..4 { g.try_take(now); }
    assert_eq!(reserve_ok(&g, &l, None, now), Ok(()), "6 left = 1 + the reserve of 5");
    g.try_take(now);
    assert_eq!(reserve_ok(&g, &l, None, now), Err("sp_reserve_global"), "5 left: the base windows' half");
    assert!(g.peek(now), "... which a base try may still take");
    let g2 = send::TokenBucket::new(40.0, 10);
    for _ in 0..5 { l.try_take(now); }
    assert_eq!(reserve_ok(&g2, &l, None, now), Err("sp_reserve_lane"));
    let l2 = send::TokenBucket::new(40.0, 10);
    assert_eq!(reserve_ok(&g2, &l2, Some((5, 10)), now), Err("sp_reserve_budget"), "half the [[send]] budget left");
    assert_eq!(reserve_ok(&g2, &l2, Some((6, 10)), now), Ok(()));
    // a 1-token bucket has no reserve to leave
    assert_eq!(reserve_ok(&send::TokenBucket::new(1.0, 1), &send::TokenBucket::new(1.0, 1), Some((1, 1)), now), Ok(()));
    // the walk
    assert_eq!(pick(3, 1, |i| if i == 1 { Err("rate_path") } else { Ok(()) }), Ok(2), "the planned lane full: the next");
    assert_eq!(pick(3, 2, |i| if i == 2 { Err("sp_reserve_lane") } else { Ok(()) }), Ok(0), "wraps around");
    let mut tried = Vec::new();
    assert_eq!(pick(3, 0, |i| { tried.push(i); Err("rate_global") }), Err("rate_global"));
    assert_eq!(tried, vec![0], "a global refusal ends the walk");
    assert_eq!(pick(3, 0, |i| { if i == 0 { Err("rate_path") } else { Err("sp_reserve_global") } }), Err("sp_reserve_global"));
    assert_eq!(pick(2, 0, |_| Err("rate_path_config")), Err("rate_path_config"), "no lane with room: a rate_skip");
    assert_eq!(pick(0, 0, |_| Ok(())), Err("sp_no_lane"));
}

/// THE A/B CELL: by a stable hash of the window id; resolved ONCE at the window's first sight (a later snapshot never moves an armed
/// window); windows armed while every arm was on base stay base; a window gone leaves; the HELD rule keeps the sender on base
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_ab_cell_resolved_once_and_held() {
    let paths = test_paths().await;
    let lanes = lanes_of(&paths);
    let (p, _atx, _orx) = PsLive::for_test(gold::gold_cfg(), [0x5A; 32]);
    let key = SigningKey::from_bytes(&[0x63; 32]);
    let sc = SCfg { cfg: gold::gold_cfg(), user: key.verifying_key().to_bytes(), key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes: FxHashMap::default(),
        handle: tokio::runtime::Handle::current(), fpg: None };
    let sh = &p.sh;
    let mut s = Snd63::new(&sc);
    let w = |id: u64| gold::gold_win(id, false, None, 0);
    // all base: nothing to do (the base path's sender does one version load)
    s.sync(sh);
    assert!(!s.active());
    // windows 1..3 armed while all base, then an A/B on T2: they are pinned on base, new windows take their cell
    let ab = snap(&lanes, &[(ArmK::T2, sct::Assign::Ab(vec!["base".into(), "carp".into()]))], 1);
    *sh.sp63.over.lock().unwrap() = Some(ab.clone());
    s.sync(sh);
    assert!(s.active());
    s.begin();
    for id in 1..=3 { s.see(&w(id), sh); }
    s.end(sh);
    assert!((1..=3).all(|id| !s.is_prof(id) && s.base_tag(id).is_none()), "pinned on base (no A/B tag either)");
    s.begin();
    for id in 1..=400u64 { s.see(&w(id), sh); }
    s.end(sh);
    let mut n = [0u32; 2];
    for id in 4..=400u64 {
        let c = arbx::sendprof::ab_cell(&id.to_le_bytes(), 2);
        n[c] += 1;
        assert_eq!(s.is_prof(id), c == 1, "window {id}");
        assert_eq!(s.wins[&id].cell, Some(c));
        if c == 0 { assert_eq!(s.base_tag(id).map(|t| (t.sp.to_string(), t.cell, t.base)), Some(("base".into(), Some(0), true))); }
        else { assert_eq!(s.wins[&id].prof.as_ref().map(|p| p.name.as_str()), Some("carp")); }
    }
    assert!(n.iter().all(|x| *x > 150), "{n:?}");
    // a new snapshot (another profile for every T2 window): the armed windows keep theirs, new windows take the new one
    *sh.sp63.over.lock().unwrap() = Some(snap(&lanes, &[(ArmK::T2, one("carp2"))], 2));
    s.sync(sh);
    s.begin();
    for id in 1..=401u64 { s.see(&w(id), sh); }
    s.end(sh);
    for id in 4..=400u64 { assert_eq!(s.is_prof(id), arbx::sendprof::ab_cell(&id.to_le_bytes(), 2) == 1, "resolved once: {id}"); }
    assert_eq!(s.wins[&401].prof.as_ref().map(|p| p.name.as_str()), Some("carp2"));
    // windows gone leave the map
    s.begin();
    s.see(&w(401), sh);
    s.end(sh);
    assert_eq!(s.wins.keys().copied().collect::<Vec<_>>(), vec![401]);
    // arm_k: the window kinds
    let mut wr = w(7); wr.rearm = true;
    assert_eq!((arm_k(&w(7)), arm_k(&wr), arm_k(&gold::gold_win(7, false, Some(gold::gold_pd7(1)), 0)), arm_k(&gold::gold_win(7, false, Some(gold::gold_pd7(3)), 0)),
        arm_k(&gold::gold_win(7, false, Some(gold::gold_pd7(4)), 0)), arm_k(&gold::gold_win(7, false, Some(gold::gold_pd7(5)), 0))),
        (Some(ArmK::T2), Some(ArmK::Rearm), Some(ArmK::Pd7), Some(ArmK::Split), Some(ArmK::Devx), Some(ArmK::Hm1)));
    let mut wp = w(7); wp.p46 = Some("probe");
    assert_eq!(arm_k(&wp), None, "an arm-time probe window is always base");
    // HELD: a non-base key at the run's FIRST read leaves the published snapshot all-base, so the sender keeps every window on base
    let mut ctl = sct::SendCtl::new(Some("ctl.json".into()), lanes.clone(), false);
    let _ = ctl.tick(Some(sct::ctl_parse(br#"{"send_t2": "carp", "send_devx_ab": ["base", "lean6"], "send_lean_ok": true}"#)), "ctl.json", &mut |_p: &str| {
        (Some(std::time::UNIX_EPOCH + Duration::from_secs(1)), move |_p: &str| sct::FileRead::Bytes(PROFILES.as_bytes().to_vec()))
    });
    assert!(ctl.held_one[ArmK::T2 as usize] && ctl.held_ab[ArmK::Devx as usize] && ctl.snap.all_base());
    *sh.sp63.over.lock().unwrap() = Some(ctl.snap.clone());
    let mut s2 = Snd63::new(&sc);
    s2.sync(sh);
    assert!(!s2.active(), "HELD = base: the sender resolves nothing");
}

/// the per-copy instructions: v3 (+ the marker set after the buy in a lean window waiting for its setup) and lean
#[test]
fn dip63_copy_shapes() {
    let w = gold::gold_win(5, false, Some(gold::gold_pd7(4)), 1);
    let user = SigningKey::from_bytes(&[0x63; 32]).verifying_key().to_bytes();
    let g = guard_ix_enc(GuardEnc { disc: 15, op: 5, acct: false }, SLOT + 1);
    let tip = Some((pk("96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5"), 1_000_000));
    let ata = pda::ata(&user, &w.mint, &pda::TOKEN_2022);
    // v3: the base try's layout (attempt_ixs + the holder check after the guard + the limit)
    let (v3, r3, l3) = copy_ixs(user, &w, 7, 90_000, 25_000, g.clone(), tip, Some(16 << 20), false, false);
    let (mut base, mut rb) = att_ixs_fee(user, &w, 7, 90_000, 25_000, g.clone(), tip);
    ps52_predl7::add_holder(w.pd7.as_ref(), w.n, &mut base, &mut rb);
    speed16::add_ll(&mut base, Some(16 << 20));
    assert_eq!((gold::ixs_json(&v3), r3, l3), (gold::ixs_json(&base), rb, None), "a v3 copy = the base composition at the profile's values");
    // v3 + marker: the Approve to MARKER right after the buy, the tip after it
    let (vm, rm, _) = copy_ixs(user, &w, 7, 90_000, 25_000, g.clone(), tip, Some(16 << 20), false, true);
    assert_eq!(vm.len(), v3.len() + 1);
    let b = rm.buy.unwrap() as usize;
    assert_eq!(gold::ixs_json(&vm[b + 1..b + 2]), gold::ixs_json(&[arbx::presend_lean::marker_set_ix(ata, user, *pda::TOKEN_2022)]));
    assert_eq!((rm.guard, rm.ata, rm.buy, rm.tip), (r3.guard, r3.ata, r3.buy, r3.tip.map(|t| t + 1)));
    assert_eq!(gold::ixs_json(&vm[rm.tip.unwrap() as usize..rm.tip.unwrap() as usize + 1]), gold::ixs_json(&[build::transfer_ix(user, tip.unwrap().0, 1_000_000)]));
    // lean: presend_lean's layout with the window's holder check
    let (ln, rl, ll) = copy_ixs(user, &w, 7, 60_000, 90_000, g.clone(), tip, Some(16 << 20), true, false);
    let (want, wl) = arbx::presend_lean::lean_attempt_ixs(user, &w.launch, w.spend, 7, 60_000, 90_000, g, ps52_predl7::holder_ix(w.pd7.as_ref(), w.n), tip, Some(16 << 20));
    assert_eq!((gold::ixs_json(&ln), rl, ll), (gold::ixs_json(&want), wl.roles(), Some(wl)));
    assert!(!ln.iter().any(|i| i.program == *pda::ATA_PROGRAM));
    // the lean result in the base words
    assert_eq!(lean_res(&format!("ix{}:custom:0x1771", wl.marker), &wl), "ata_exists");
    assert_eq!(lean_res(&format!("ix{}:custom:0x1771", wl.hold.unwrap()), &wl), "predl7_holder");
    assert_eq!(lean_res(&format!("ix{}:custom:0x179a", wl.buy), &wl), "6042");
    assert_eq!(lean_res(&format!("ix{}:custom:0x1", wl.set), &wl), "lean_marker_set");
    assert_eq!(lean_res("", &wl), "ok");
    // the setup tx: CU, price, the guard, the two idempotent creates, the tip last; its fee
    let su = setup_tx_ixs(user, w.mint, 90_000, guard_ix_enc(GuardEnc { disc: 15, op: 5, acct: false }, SLOT + 8), None);
    assert_eq!(su.len(), 5);
    assert_eq!(gold::ixs_json(&su[3..]), gold::ixs_json(&arbx::presend_lean::setup_ixs(user, w.mint, *pda::TOKEN_2022)));
    assert_eq!(fee_of(SETUP_CU, 90_000), 5_000 + 5_400);
    assert_eq!(fee_of(20_000, 1_000), 5_020);
}

/// tx_behind: the transactions BETWEEN the trigger and our fill in the same slot (null: the trigger an earlier slot); the trigger = an
/// arm's own (PF1), else the first trade at or below the try's limit after its signing, else the biggest dump in the 2 slots before
#[test]
fn dip63_tx_behind() {
    let tr = |s: u64, i: u32, buy: bool, vsol: u64, vtok: u64, sol: u64, tok: u64| pl::Trade { mint: [1; 32], s, i, j: 0, sig: [i as u8; 64], user: [2; 32], buy, sol, tok, vsol, vtok, fbps: 95, cbps: 30, t_rx: s * 1_000 + i as u64 };
    let a = tr(100, 5, true, 40_000_000_000, 800_000_000_000_000, 1, 1);              // p 5.0e-5
    let b = tr(101, 10, false, 36_000_000_000, 880_000_000_000_000, 4_000_000_000, 80_000_000_000_000); // a sell: p 4.09e-5 (crosses 4.1e-5), -18%
    let c = tr(101, 20, true, 36_500_000_000, 870_000_000_000_000, 1, 1);
    let tape = [&a, &b, &c];
    let (tb, tg) = tx_behind(&tape, (101, 31), (100, 5, 0), 4.1e-5, None);
    assert_eq!((tb, tg), (Some(20), Some((101, 10, "cross"))), "idx 31 - 10 - 1 = 20 transactions between");
    assert_eq!(tx_behind(&tape, (101, 11), (100, 5, 0), 4.1e-5, None).0, Some(0), "the very next transaction");
    assert_eq!(tx_behind(&tape, (102, 3), (100, 5, 0), 4.1e-5, None), (None, Some((101, 10, "cross"))), "a later slot: null");
    assert_eq!(tx_behind(&tape, (101, 31), (100, 5, 0), 4.1e-5, Some((101, 2))), (Some(28), Some((101, 2, "arm"))), "the arm's own trigger");
    // no crossing trade after the signing (signed after it; c at 4.2e-5 is above the limit): the biggest dump of the 2 slots before
    assert_eq!(tx_behind(&tape, (101, 31), (101, 15, 0), 4.1e-5, None), (Some(20), Some((101, 10, "dump"))));
    assert_eq!(tx_behind(&[&a], (101, 31), (101, 15, 0), 4.1e-5, None), (None, None));
}

/// a BASE fill's record: unchanged (no tx_behind) while no profile file is loaded and every arm is on base (the older parts' goldens);
/// tx_behind / trig on every fill once a profile file with profiles is loaded (the monitor's base rows)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_tx_behind_on_base_fills_once_profiles_load() {
    let paths = test_paths().await;
    let (mut p, _atx, _orx) = PsLive::for_test(gold::gold_cfg(), USER);
    let mut att = sp_att(1, [0x91; 64], N, N + 1, SpTry { arm: ArmK::T2, sp: Arc::from("x"), cell: None, file: 0, intent: 0, copy: 0, shape: Shape::V3, cu_limit: 0, cu_price: 0, tip: 0,
        tip_acct: None, lane: String::new(), base: false, setup: false, marker: false, lean: None }, pl::Roles::default(), 0.000041);
    att.sp = None;
    let t = pl::Trade { mint: MINT, s: N, i: 50, j: 0, sig: [0x91; 64], user: USER, buy: true, sol: 1, tok: 1, vsol: 1, vtok: 1, fbps: 95, cbps: 30, t_rx: 0 };
    let mut r = serde_json::json!({});
    p.fill63(&mut r, &att, &t);
    assert_eq!(r, serde_json::json!({}), "no profiles: dip62s's fill record");
    *p.sh.sp63.over.lock().unwrap() = Some(snap(&lanes_of(&paths), &[], 1));
    p.fill63(&mut r, &att, &t);
    assert!(r.get("tx_behind").is_some() && r.get("trig").is_some() && r.get("sp").is_none(), "{r}");
}

/// the records' fields (INTERFACES 4): a profile try's and a base A/B cell's
#[test]
fn dip63_record_fields() {
    let st = SpTry { arm: ArmK::Pf1, sp: Arc::from("carpet36"), cell: Some(2), file: 0xABCD, intent: 1, copy: 7, shape: Shape::Lean, cu_limit: 60_000, cu_price: 280_000, tip: 1_000_000,
        tip_acct: Some([9; 32]), lane: "flashblock-ps".into(), base: false, setup: false, marker: false, lean: None };
    let j = st.json();
    let mut keys: Vec<&str> = j.as_object().unwrap().keys().map(|k| k.as_str()).collect();
    keys.sort();
    assert_eq!(keys, vec!["copy", "cu_limit", "cu_price", "intent", "lane", "shape", "sp", "sp_cell", "sp_file", "tip", "tip_acct"]);
    assert_eq!((j["sp"].as_str(), j["sp_cell"].as_u64(), j["shape"].as_str(), j["sp_file"].as_str(), j["tip_acct"].as_str()), (Some("carpet36"), Some(2), Some("lean"), Some("000000000000abcd"), Some(b58(&[9; 32]).as_str())));
    assert_eq!(st.key(), "pf1/carpet36#2");
    let b = SpTry { base: true, sp: Arc::from("base"), cell: Some(0), ..st.clone() };
    assert_eq!(b.json(), serde_json::json!({"sp": "base", "sp_cell": 0}), "a base cell: the cell only");
    assert_eq!(b.key(), "pf1/base#0");
    assert_eq!(cnt_key(ArmK::T2, "lean12", None), "t2/lean12");
    let c = Cnt63::default();
    c.add("t2/lean12", C_TRIES, 3); c.add("t2/lean12", C_SKIP, 1); c.add("t2/lean12", C_FILLS, 1);
    assert_eq!(c.line(), "t2/lean12 3/1/0/1");
    assert_eq!(c.json()["t2/lean12"], serde_json::json!({"tries": 3, "rate_skip": 1, "landed": 0, "fills": 1, "setups": 0}));
}

// ---------------------------------------------------------------------------------------------------------------- the main loop

/// the w51 token (dip19_tests): its create and the whale's 6.16% buy arm a T2 window
const MINT: [u8; 32] = [0x63; 32];
const USER: Pk = [0x5Au8; 32];
fn arr(slot: u64, sig: [u8; 64], payer: Pk, ok: bool, exec: Option<arbx::feeds::ExecInfo>, t_rx: u64) -> arbx::feeds::Arrival {
    let tx = arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() };
    arbx::feeds::Arrival { feed: 0, slot, t_rx, t_decoded: t_rx, executed: Some(ok), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: exec.map(Arc::new) }
}
#[allow(clippy::too_many_arguments)]
fn trade(p: &mut PsLive, slot: u64, idx: u64, sig: [u8; 64], user: Pk, buy: bool, sol: u64, tok: u64, vsol: u64, vtok: u64, launch: &Launch) {
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades: vec![arbx::dip::TradeEvent { mint: launch.mint, sol, tok, buy, user, vsol, vtok, fbps: 95, cbps: 30 }],
        creates: Vec::new(), mayhem: false };
    let a = arr(slot, sig, user, true, Some(x.clone()), slot * 1_000_000 + idx);
    let l = launch.clone();
    p.on_arrival(&a, slot);
    p.on_exec(&a, &x, slot, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
}
fn recs(orx: &crossbeam_channel::Receiver<Out>) -> Vec<serde_json::Value> { orx.try_iter().filter_map(|o| o.rec()).collect() }
const N: u64 = 461_415_576;

/// a profile try / setup as the sender registers it
#[allow(clippy::too_many_arguments)]
fn sp_att(n: u32, sig: [u8; 64], slot: u64, deadline: u64, st: SpTry, roles: pl::Roles, lim: f64) -> Att {
    Att { sp: Some(Arc::new(st)), w: 1, n, mint: MINT, sig, tag: pl::PS_TAG | 0x6302 | n as u64, path: "helius-ps".into(), client: "AgaveBam".into(), slot, deadline, lim, min_out: 1,
        p_sign: 0.0000466, sign_pos: (N - 1, 34, 0), t_send: slot * 1_000_000, roles, tip: 100_000, wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None,
        x46: psprobe46::X46 { spend: 400_000_000, ..Default::default() }, rf: None, rg: None, rv7: None }
}

/// THE LEAN WINDOW'S LIFECYCLE on the main loop (a T2 window on "lean6"): the setup registered (the account kept open at once: other arms
/// see it; the RPC poll queued), v3 tries until it lands; its RPC answer books its fee to the arm and flips the window only once the
/// executed feed passed its slot; a lean copy failing at the marker = "ata_exists" (lean_res "filled"); the fill carries the profile's
/// fields and tx_behind; the realized record gets them; the account is closed only after the LAST copy's deadline + 2, its close fee
/// booked to the arm
#[test]
fn dip63_lean_window_lifecycle_and_records() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    let (mut p, atx, orx) = PsLive::for_test(cfg, USER);
    let launch = snipe_build::launch_from_target(MINT, [0xC1u8; 32]);
    // the window: the create, the whale's buy (dip19's w51 numbers)
    let creator = [0xC1u8; 32];
    let x = arbx::feeds::ExecInfo { index: 7, fee: 5_000, ok: true, trades: Vec::new(), mayhem: false,
        creates: vec![arbx::dip::CreateEvent { mint: launch.mint, bonding_curve: launch.bonding_curve, user: creator, creator }] };
    let ac = arr(N - 2, [0xC7u8; 64], creator, true, Some(x.clone()), (N - 2) * 1_000_000);
    let l = launch.clone();
    p.on_exec(&ac, &x, N - 2, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
    trade(&mut p, N - 1, 34, [0x34; 64], pk("DxvwmNvYTUAPUQBtioT1SS3iL2Jj22b8qyPBk4WnE34B"), true, 2_666_666_666, 61_580_021_739_287, 38_692_888_509, 831_935_821_811_615, &launch);
    assert_eq!(p.armed.get(&MINT), Some(&1), "the window is armed");
    // the sender's view: the lean cell at its first sight
    let cell = Arc::new(LeanCell::default());
    p.sh.sp63.lean.lock().unwrap().insert(1, cell.clone());
    let base = SpTry { arm: ArmK::T2, sp: Arc::from("lean6"), cell: None, file: 7, intent: 0, copy: 0, shape: Shape::V3, cu_limit: 60_000, cu_price: 90_000, tip: 100_000,
        tip_acct: Some([4; 32]), lane: "helius-ps".into(), base: false, setup: false, marker: true, lean: None };
    let v3r = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(7) };
    // ---- the setup (slot N - 1, deadline N + 7) and a v3 + marker try
    let setup = SpTry { setup: true, shape: Shape::Lean, cu_limit: SETUP_CU, marker: false, tip: 0, tip_acct: None, lane: "staked-rpc".into(), ..base.clone() };
    atx.send(sp_att(0, [0x50; 64], N - 1, N - 1 + SETUP_DL, setup, pl::Roles { guard: Some(2), ..Default::default() }, 0.0)).unwrap();
    atx.send(sp_att(1, [0x51; 64], N - 1, N, base.clone(), v3r, 0.000041)).unwrap();
    p.drain_atts();
    assert_eq!((p.atas.get(&MINT).map(|a| a.st), p.sp63.lean_mints.get(&MINT).copied(), p.quiet[&MINT], p.wins[&1].sent), (Some(AtaSt::Idle), Some((1, ArmK::T2)), N + 7, 1),
        "the account counts as ours at once; the setup is not one of the window's tries");
    let c = p.take_cmds();
    assert!(c.iter().any(|c| matches!(c, Cmd::Setup63 { w: 1, deadline, .. } if *deadline == N + 7)), "the RPC poll: {c:?}");
    // ---- the RPC says the setup landed in N - 1: its fee (+ tip) to the arm's failed-fee budget; NOT lean yet (the feed is in N - 1)
    let fees0 = p.st.fees;
    p.on_msg(PsMsg::Setup63([0x50; 64], Some((N - 1, true, String::new()))), &|_| false);
    let setup_fee = fee_of(SETUP_CU, 90_000);
    assert_eq!((p.st.fees - fees0, p.fee_24h), (setup_fee, setup_fee));
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_WAIT, "the executed feed has not passed the setup's slot");
    let r = recs(&orx);
    let sl = r.iter().find(|x| x["ev"] == "presend_attempt_land" && x["kind"] == "setup").expect("the setup's land record");
    assert_eq!((sl["res"].as_str(), sl["fee"].as_u64(), sl["via"].as_str(), sl["sp"].as_str(), sl["setup"].as_bool(), sl["slot"].as_u64()), (Some("ok"), Some(setup_fee), Some("rpc"), Some("lean6"), Some(true), Some(N - 1)));
    // a repeated answer (the feed) changes nothing
    p.on_arrival(&arr(N - 1, [0x50; 64], USER, true, None, (N - 1) * 1_000_000 + 99), N - 1);
    assert_eq!(p.st.fees - fees0, setup_fee);
    // ---- the executed feed enters N (another wallet's dump, crossing the tries' limit): the window turns lean
    trade(&mut p, N, 100, [0x64; 64], pk("747LPjmjoW2ACQ4ZuHToixEq46JQ1tsK23GqVTbHt7zX"), false, 2_500_000_000, 61_000_000_000_000, 35_800_000_000, 898_000_000_000_000, &launch);
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_ON);
    assert!(recs(&orx).iter().any(|x| x["ev"] == "presend_live_setup_flip" && x["w"] == 1 && x["via"] == "rpc"));
    // ---- lean copies: one fails at the marker (another copy filled), one fills, one in flight with a far deadline (N + 12)
    let lr = arbx::presend_lean::LeanRoles { guard: 2, marker: 3, hold: None, buy: 4, set: 5, tip: Some(6), ll: Some(7) };
    let lean = |i: u32, c: u32| SpTry { shape: Shape::Lean, marker: false, lean: Some(lr), intent: i, copy: c, ..base.clone() };
    atx.send(sp_att(2, [0x52; 64], N, N + 1, lean(0, 0), lr.roles(), 0.000041)).unwrap();
    atx.send(sp_att(3, [0x53; 64], N, N + 1, lean(0, 1), lr.roles(), 0.000041)).unwrap();
    atx.send(sp_att(4, [0x54; 64], N, N + 12, lean(1, 0), lr.roles(), 0.000041)).unwrap();
    p.drain_atts();
    arbx::feeds::own_fail_note(&[0x53; 64], Some(&USER[..]), N, 150, 10_400, &[8, 0, 0, 0, 3, 25, 0, 0, 0, 0x71, 0x17, 0, 0]);
    p.on_arrival(&arr(N, [0x53; 64], USER, false, None, N * 1_000_000 + 150), N);
    trade(&mut p, N, 192, [0x52; 64], USER, true, 395_061_727, 9_803_077_983_112, 36_215_421_019, 888_847_874_680_162, &launch);
    assert!(p.pos.contains_key(&MINT), "the fill opens the position");
    let r = recs(&orx);
    let fill = r.iter().find(|x| x["ev"] == "presend_live_fill").expect("the fill record");
    assert_eq!((fill["sp"].as_str(), fill["shape"].as_str(), fill["intent"].as_u64(), fill["copy"].as_u64(), fill["cu_limit"].as_u64(), fill["cu_price"].as_u64(), fill["lane"].as_str()),
        (Some("lean6"), Some("lean"), Some(0), Some(0), Some(60_000), Some(90_000), Some("helius-ps")), "{fill}");
    assert_eq!((fill["tx_behind"].as_u64(), fill["trig"]["idx"].as_u64(), fill["trig"]["src"].as_str()), (Some(91), Some(100), Some("cross")), "192 - 100 - 1: {fill}");
    assert_eq!(p.sh.sp63.cnt.get("t2/lean6", C_FILLS), 1);
    // ---- the tick writes the land records: the marker failure in base words, its lean result, the fields; landed counted
    p.tick(N + 2, None);
    let r = recs(&orx);
    let fl = r.iter().find(|x| x["ev"] == "presend_attempt_land" && x["n"] == 3).expect("the failed copy's land record");
    assert_eq!((fl["res"].as_str(), fl["lean_res"].as_str(), fl["sp"].as_str(), fl["copy"].as_u64(), fl["fee"].as_u64()), (Some("ata_exists"), Some("filled"), Some("lean6"), Some(1), Some(10_400)), "{fl}");
    assert!(p.sh.sp63.cnt.get("t2/lean6", C_LANDED) >= 3, "the setup, the failed copy and the fill landed");
    // ---- the exit (the time limit), the sell keeps the account; the realized record gets the profile's fields
    let c = p.take_cmds();
    let Some(Cmd::Sell { pid, keep_ata: true, .. }) = c.iter().find(|c| matches!(c, Cmd::Sell { .. })).cloned() else { panic!("{c:?}") };
    p.on_msg(PsMsg::Sold(MINT, pid, 1, SellOut { sold_at: Some(N + 2), sigs: vec![("SELL63".into(), true, 1_200_000)], last: None, attempts: 1, last_qty: (9_803_077_983_112, true), first_send_us: None }), &|_| false);
    let c = p.take_cmds();
    let Some(Cmd::Realized { sp: Some(rz), .. }) = c.iter().find(|c| matches!(c, Cmd::Realized { .. })).cloned() else { panic!("{c:?}") };
    assert_eq!((rz["sp"].as_str(), rz["shape"].as_str(), rz["lane"].as_str()), (Some("lean6"), Some("lean"), Some("helius-ps")));
    assert_eq!(p.atas.get(&MINT).map(|a| a.st), Some(AtaSt::Idle), "kept open after the sell");
    // ---- the close: not before the LAST copy's deadline (N + 12) + 2, then a confirmed 0 -> the close; its fee to the arm
    for s in [N + 3, N + 9, N + 14] { p.tick(s, None); assert!(!p.take_cmds().iter().any(|c| matches!(c, Cmd::Read { why: Why::Close, .. })), "no close read at {s}"); }
    p.tick(N + 15, None);
    let c = p.take_cmds();
    assert!(c.iter().any(|c| matches!(c, Cmd::Read { mint: MINT, why: Why::Close, min_slot, .. } if *min_slot >= N + 12)), "{c:?}");
    p.on_msg(PsMsg::Read(MINT, Why::Close, N + 12, 1, crate::Tok::Amount(0, N + 15)), &|_| false);
    assert!(p.take_cmds().iter().any(|c| matches!(c, Cmd::Close { mint: MINT })));
    let fees1 = p.st.fees;
    p.on_msg(PsMsg::Closed(MINT, "CLOSE63".into(), Some(N + 16), String::new()), &|_| false);
    assert_eq!(p.st.fees - fees1, fee_of(CLOSE_CU, p.cfg.cu_price), "the close's fee to the arm's budget");
    assert!(p.atas.is_empty() && p.sp63.lean_mints.is_empty());
    let end = p.json63().unwrap();
    assert_eq!((end["setups"].as_u64(), end["setup_ok"].as_u64(), end["flips"].as_u64(), end["setup_fees"].as_u64(), end["close_fees"].as_u64()),
        (Some(1), Some(1), Some(1), Some(setup_fee), Some(fee_of(CLOSE_CU, p.cfg.cu_price))));
    assert!(p.status63().contains("SEND63 setups 1 ok 1 failed 0 unseen 0 lean 1"));
}

/// the FEED path: a setup seen executed on the feed flips at once (one ordered stream: a fill before it was seen first); a failed setup
/// keeps the window v3 to its end (its fee booked, no tip); never seen = "unseen" (no fee), v3 too
#[test]
fn dip63_setup_feed_failed_unseen() {
    arbx::feeds::own_fail_watch(USER);
    let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps"].iter().map(|s| s.to_string()).collect();
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    let (mut p, atx, orx) = PsLive::for_test(cfg, USER);
    let launch = snipe_build::launch_from_target(MINT, [0xC1u8; 32]);
    let creator = [0xC1u8; 32];
    let x = arbx::feeds::ExecInfo { index: 7, fee: 5_000, ok: true, trades: Vec::new(), mayhem: false,
        creates: vec![arbx::dip::CreateEvent { mint: launch.mint, bonding_curve: launch.bonding_curve, user: creator, creator }] };
    let ac = arr(N - 2, [0xC7u8; 64], creator, true, Some(x.clone()), (N - 2) * 1_000_000);
    let l = launch.clone();
    p.on_exec(&ac, &x, N - 2, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
    trade(&mut p, N - 1, 34, [0x34; 64], pk("DxvwmNvYTUAPUQBtioT1SS3iL2Jj22b8qyPBk4WnE34B"), true, 2_666_666_666, 61_580_021_739_287, 38_692_888_509, 831_935_821_811_615, &launch);
    assert_eq!(p.armed.get(&MINT), Some(&1));
    let cell = Arc::new(LeanCell::default());
    p.sh.sp63.lean.lock().unwrap().insert(1, cell.clone());
    let st = SpTry { arm: ArmK::Rearm, sp: Arc::from("lean6"), cell: Some(1), file: 7, intent: 0, copy: 0, shape: Shape::Lean, cu_limit: SETUP_CU, cu_price: 90_000, tip: 50_000,
        tip_acct: None, lane: "staked-rpc".into(), base: false, setup: true, marker: false, lean: None };
    // the feed: executed OK -> lean at once; the RPC's later answer changes nothing
    atx.send(sp_att(0, [0x70; 64], N - 1, N + 7, st.clone(), pl::Roles { guard: Some(2), ..Default::default() }, 0.0)).unwrap();
    p.drain_atts();
    let f0 = p.st.fees;
    p.on_arrival(&arr(N - 1, [0x70; 64], USER, true, None, (N - 1) * 1_000_000 + 40), N - 1);
    assert_eq!((cell.st.load(Ordering::Acquire), p.st.fees - f0), (LEAN_ON, fee_of(SETUP_CU, 90_000) + 50_000), "landed OK: its fee and tip");
    p.on_msg(PsMsg::Setup63([0x70; 64], Some((N - 1, true, String::new()))), &|_| false);
    assert_eq!(p.st.fees - f0, fee_of(SETUP_CU, 90_000) + 50_000);
    let r = recs(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_setup_flip" && x["via"] == "feed"));
    assert!(r.iter().any(|x| x["ev"] == "presend_attempt_land" && x["kind"] == "setup" && x["sp_cell"] == 1 && x["via"] == "feed"));
    // a failed setup (its fee, no tip): the window stays v3
    cell.st.store(LEAN_WAIT, Ordering::Release);
    atx.send(sp_att(0, [0x71; 64], N, N + 8, st.clone(), pl::Roles { guard: Some(2), ..Default::default() }, 0.0)).unwrap();
    p.drain_atts();
    arbx::feeds::own_fail_note(&[0x71; 64], Some(&USER[..]), N, 12, 10_400, &[8, 0, 0, 0, 2, 25, 0, 0, 0, 0x70, 0x17, 0, 0]);
    let f1 = p.st.fees;
    p.on_arrival(&arr(N, [0x71; 64], USER, false, None, N * 1_000_000 + 12), N);
    assert_eq!((cell.st.load(Ordering::Acquire), p.st.fees - f1), (LEAN_OFF, 10_400));
    assert!(recs(&orx).iter().any(|x| x["ev"] == "presend_attempt_land" && x["kind"] == "setup" && x["res"] == "failed" && x["err"].as_str().is_some_and(|e| e.starts_with("ix2"))));
    // never seen: the unseen sweep (deadline + 3): no fee, v3
    cell.st.store(LEAN_WAIT, Ordering::Release);
    atx.send(sp_att(0, [0x72; 64], N, N + 8, st, pl::Roles { guard: Some(2), ..Default::default() }, 0.0)).unwrap();
    p.drain_atts();
    let f2 = p.st.fees;
    p.tick(N + 12, None);
    assert_eq!((cell.st.load(Ordering::Acquire), p.st.fees - f2), (LEAN_OFF, 0));
    assert_eq!(p.sp63.st[3], 1, "one unseen");
}

// ---------------------------------------------------------------------------------------------------------------- reactive

/// A REACTIVE PROFILE: its lanes (in its order) replace the fan; ONE signed tx to all of them, the tips first (one per lane, the profile's
/// override where given); its CU limit / price inside the scopes; a base A/B cell = today's buy (prof None, the cell tagged); every arm on
/// base or a lane not built = None (today's buy)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip63_reactive_profile_fan_and_one_signature() {
    let paths = test_paths().await;
    let lanes = lanes_of(&paths);
    let s = snap(&lanes, &[(ArmK::Regular, one("react1")), (ArmK::Lr1, sct::Assign::Ab(vec!["base".into(), "react1".into()]))], 1);
    let mint = [0x77u8; 32];
    let r = sct::reactive_in(&s, ArmK::Regular, &mint, &paths.list).expect("regular on react1");
    let fan = r.fan.clone().unwrap();
    assert_eq!(fan.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["nozomi", "helius-swqos"], "the profile's lanes, in its order");
    assert_eq!((r.prof.as_ref().map(|p| p.name.as_str()), r.cell, r.key()), (Some("react1"), None, "regular/react1".to_string()));
    // LR1's A/B by the mint: cell 0 = base (today's buy, tagged), cell 1 = the profile
    let mut seen = [false; 2];
    for i in 0..64u8 {
        // (dip63 part 3: splitmix64 over FNV-1a: cells mixed, not the parity of the key's odd bytes)
        let mut m = [0x22u8; 32]; m[0] = i;
        let x = sct::reactive_in(&s, ArmK::Lr1, &m, &paths.list).unwrap();
        let c = arbx::sendprof::ab_cell(&m, 2);
        assert_eq!((x.cell, x.prof.is_some(), x.fan.is_some()), (Some(c), c == 1, c == 1));
        seen[c] = true;
    }
    assert!(seen[0] && seen[1]);
    assert!(sct::reactive_in(&SendState::base(), ArmK::Regular, &mint, &paths.list).is_none(), "all base: today's buy");
    let only_nozomi: Vec<Arc<send::Path>> = paths.list.iter().filter(|p| p.name == "nozomi").cloned().collect();
    assert!(sct::reactive_in(&s, ArmK::Regular, &mint, &only_nozomi).is_none(), "a lane not built: today's buy, never a part fan");
    // ONE signed tx to the whole fan: the tips first (nozomi's override 2,000,000; helius-swqos its own 200,000), every lane's check passes
    let key = SigningKey::from_bytes(&[0x63; 32]);
    let user = key.verifying_key().to_bytes();
    let l = snipe_build::launch_from_target(pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
    let ovr: Vec<(String, u64)> = r.prof.as_ref().unwrap().lanes.iter().filter_map(|x| x.tip.map(|t| (x.lane.clone(), t))).collect();
    assert_eq!(ovr, vec![("nozomi".to_string(), 2_000_000)]);
    let (ixs, _) = { let _g = sp_scope(Some(77_000), None); build_buy_spend_ll(user, &l, None, 100_000_000, 1, None) };
    assert_eq!(ixs[0].data, build::cu_limit_ix(77_000).data, "the profile's CU limit inside its scope");
    let (ixs0, _) = build_buy_spend_ll(user, &l, None, 100_000_000, 1, None);
    assert_ne!(ixs0[0].data, ixs[0].data, "outside the scope: the run's --cu-limit");
    let mut f = fan.clone();
    let (raw, tips) = lat::build_tx_o(&key, user, &ixs, &mut f, BH, &ovr).unwrap();
    assert_eq!(raw[0], 1, "one signature");
    assert_eq!(tips.iter().map(|t| t.1).collect::<Vec<_>>(), vec![2_000_000, 200_000]);
    for p in &fan { p.check(&raw).unwrap_or_else(|e| panic!("{}: {e:#}", p.name)); }
    let (tx, _) = arbx::tx::parse_wire(&raw).unwrap();
    assert_eq!(tx.ixs.len(), ixs.len() + 2, "the two tips placed before the buy");
    // no override: tips_for_o = tips_for (the amounts: each call rotates the lanes' tip accounts)
    assert_eq!(lat::tips_for_o(&fan, &[]).iter().map(|t| t.1).collect::<Vec<_>>(), lat::tips_for(&fan).iter().map(|t| t.1).collect::<Vec<_>>());
}
