// =====================================================================================================================
// dip68 PF2 STAGE 1 tests (the 2BcZwC-copy send stack on the PF1 arm; DESIGN.md D1 / D3 / D4 of sniper-2bczland-1207): the per-profile
// reserve (absent = today's half, the same answers; 0.15), "lean_only" (nothing before the setup landed; the setup at the first sight on 2
// lanes at the top price; the main loop with 2 setups per window), the ladder's "alternate" order on the sender, the honest landing on
// pf1_window_end (land68 pure + a live window on the main loop), the dip68 profile file (parses against the r124 / r125 lanes; the r124
// profiles unchanged), and THE DRY SENDER on r125's budgets (pf1e20 alone, with a T2 window, T2 alone; the ignored comparison adds
// pf1e20 at the old reserve and pf1e40).
// =====================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use super::super::super::sendctl::{self as sct, ArmK, SendState};
use super::super::pssend63::{self as s63m, LeanCell, Snd63, SpTry, LEAN_OFF, LEAN_ON, LEAN_WAIT, SETUP_CU, SETUP_DL};
use arbx::sendprof::{self as spf, LaneInfo, Order, Shape};
use std::collections::BTreeMap;

const DIP68: &str = include_str!("../../../testdata/dip68/send_profiles.json");
const R124: &str = include_str!("../../../testdata/dip68/send_profiles_r124.json");
const USER: Pk = [0x5Au8; 32];
const BH: [u8; 32] = [0x5A; 32];
const SLOT: u64 = 68_000_000_000;

fn pk(s: &str) -> Pk { <[u8; 32]>::try_from(bs58::decode(s).into_vec().unwrap()).unwrap() }
fn recs(orx: &crossbeam_channel::Receiver<Out>) -> Vec<serde_json::Value> { orx.try_iter().filter_map(|o| o.rec()).collect() }
fn outs(orx: &crossbeam_channel::Receiver<Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { Out::Rec(v) => r.push(v), Out::Line(x) => l.push(x) } }
    (r, l)
}

/// the r124 / r125 [[send]] lanes as the run has them (kinds from lanes_r124.md), for the profile file's validation
fn run_lanes() -> Vec<LaneInfo> {
    use arbx::config::SendKind as K;
    [("flashblock-ps", K::FlashBlock), ("speedlanding-ps", K::SpeedLanding), ("helius-ps", K::Helius), ("bolt-ps", K::Bolt), ("0slot-ps", K::ZeroSlot),
     ("astralane-ps", K::Iris), ("staked-rpc", K::Rpc), ("astralane", K::Iris), ("0slot", K::ZeroSlot), ("nozomi", K::Nozomi)]
        .iter().map(|(n, k)| LaneInfo::of_kind(n, true, k.min_tip(), &sct::kind_name(*k))).collect()
}

/// r125's pre-send lanes in a test (127.0.0.1:1: never reached, the sender is dry) with each [[send]] budget in TRIES per second: an
/// async lane (flashblock, speedlanding: no FAST connection) takes 2 budget tokens per real try (take_rate + send_b), so its budget here
/// is half its max_per_sec (78 -> 39, 40 -> 20); the reserve rule is the same either way (free > share x per_sec, in tokens or in tries)
async fn r125_paths() -> Arc<send::Paths> {
    // flashblock / bolt take their key as a header (token_env; a test value, never sent: the sender is dry) over https
    std::env::set_var("ARB_TEST_DIP68_KEY", "t68-not-a-key");
    let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
    let pcs = vec![
        toml_of("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP68_KEY\"\ntip_lamports = 100000\nmax_per_sec = 39\n"),
        toml_of("name = \"speedlanding-ps\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t68\"\ntip_lamports = 1000000\nmax_per_sec = 20\n"),
        toml_of("name = \"helius-ps\"\nkind = \"helius\"\nurl = \"http://127.0.0.1:1/fast\"\ntip_lamports = 1000000\nmax_per_sec = 25\n"),
        toml_of("name = \"bolt-ps\"\nkind = \"bolt\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP68_KEY\"\ntip_lamports = 1000000\nmax_per_sec = 4\n"),
        toml_of("name = \"0slot-ps\"\nkind = \"0slot\"\nurl = \"http://127.0.0.1:1/?api-key=t68\"\ntip_lamports = 1000000\nmax_per_sec = 3\n"),
        toml_of("name = \"astralane-ps\"\nkind = \"iris\"\nurl = \"http://127.0.0.1:1/iris?api-key=t68\"\ntip_lamports = 10000\nmax_per_sec = 3\n"),
        toml_of("name = \"staked-rpc\"\nkind = \"rpc\"\nurl = \"http://127.0.0.1:1/\"\n"),
    ];
    send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap().0
}
fn lanes_of(paths: &send::Paths) -> Vec<LaneInfo> { paths.list.iter().map(|p| LaneInfo::of_kind(&p.name, true, p.kind.min_tip(), &sct::kind_name(p.kind))).collect() }
/// a snapshot: the dip68 file, PF1 on `prof` (None: base), the lean interlock open
fn snap68(lanes: &[LaneInfo], file: &str, prof: Option<&str>) -> Arc<SendState> {
    let f = spf::parse(file.as_bytes(), lanes).unwrap();
    let mut s = SendState::base();
    s.file = Arc::new(f);
    s.lean_ok = true;
    if let Some(n) = prof { s.assign[ArmK::Pf1 as usize] = sct::Assign::One(n.into()); }
    s.version = 1;
    Arc::new(s)
}

// ---------------------------------------------------------------------------------------------------------------- the reserve

/// THE RESERVE: a profile without "reserve" (None) answers exactly as today's reserve_ok (half of each burst and of the lane budget) on a
/// grid of bucket fills and budget rooms; "reserve": 0.5 gives the same answers; 0.15 keeps floor(burst x 0.15) / floor(budget x 0.15)
#[test]
fn dip68_reserve_rule() {
    for b in 0..300u32 { assert_eq!(ps55_mh1::reserve_at(b, None), ps55_mh1::reserve(b)); assert_eq!(ps55_mh1::reserve_at(b, Some(0.5)), b / 2); }
    assert_eq!((ps55_mh1::reserve_at(10, Some(0.15)), ps55_mh1::reserve_at(32, Some(0.15)), ps55_mh1::reserve_at(25, Some(0.15)), ps55_mh1::reserve_at(1, Some(0.15))), (1, 4, 3, 0));
    let now = 1_000_000_000u64;
    let bucket = |rate: f64, burst: u32, take: u32| { let mut b = send::TokenBucket::new(rate, burst); for _ in 0..take { b.try_take(now); } b };
    let mut n = 0;
    for (gb, lb) in [(32u32, 10u32), (20, 10), (8, 3), (1, 1), (50, 13)] {
        for gt in 0..=gb { for lt in 0..=lb { for room in [None, Some((0usize, 39usize)), Some((19, 39)), Some((20, 39)), Some((6, 39)), Some((5, 39)), Some((12, 25)), Some((13, 25))] {
            let (g, l) = (bucket(130.0, gb, gt), bucket(40.0, lb, lt));
            let old = s63m::reserve_ok(&g, &l, room, now);
            assert_eq!(s63m::reserve_ok_at(&g, &l, room, now, None), old);
            assert_eq!(s63m::reserve_ok_at(&g, &l, room, now, Some(0.5)), old, "gb {gb} gt {gt} lb {lb} lt {lt} room {room:?}");
            n += 1;
        } } }
    }
    assert!(n > 2_000);
    // 0.15: r125's buckets (global 130/s burst 32, a lane 40/s burst 10) and a flashblock budget of 39 tries/s (78 tokens, 2 per try)
    let s = Some(0.15);
    assert_eq!(s63m::reserve_ok_at(&bucket(130.0, 32, 0), &bucket(40.0, 10, 8), None, now, s), Ok(()), "2 left in the lane = 1 + floor(1.5)");
    assert_eq!(s63m::reserve_ok_at(&bucket(130.0, 32, 0), &bucket(40.0, 10, 9), None, now, s), Err("sp_reserve_lane"));
    assert_eq!(s63m::reserve_ok(&bucket(130.0, 32, 0), &bucket(40.0, 10, 5), None, now), Err("sp_reserve_lane"), "today: 5 left = half");
    assert_eq!(s63m::reserve_ok_at(&bucket(130.0, 32, 27), &bucket(40.0, 10, 0), None, now, s), Ok(()), "5 left in the global = 1 + floor(4.8)");
    assert_eq!(s63m::reserve_ok_at(&bucket(130.0, 32, 28), &bucket(40.0, 10, 0), None, now, s), Err("sp_reserve_global"));
    assert_eq!(s63m::reserve_ok(&bucket(130.0, 32, 16), &bucket(40.0, 10, 0), None, now), Err("sp_reserve_global"), "today: 16 left = half");
    let (g, l) = (bucket(130.0, 32, 0), bucket(40.0, 10, 0));
    assert_eq!(s63m::reserve_ok_at(&g, &l, Some((6, 39)), now, s), Ok(()), "budget: free 6 > floor(5.85)");
    assert_eq!(s63m::reserve_ok_at(&g, &l, Some((5, 39)), now, s), Err("sp_reserve_budget"));
    assert_eq!(s63m::reserve_ok(&g, &l, Some((19, 39)), now), Err("sp_reserve_budget"), "today: free 19 <= 39 / 2");
    assert_eq!(s63m::reserve_ok_at(&g, &l, Some((1, 4)), now, s), Ok(()), "bolt 4/s: floor(0.6) = 0 kept");
    // 0 = no reserve at all; 1 = the whole burst kept (never sends)
    assert_eq!(s63m::reserve_ok_at(&bucket(130.0, 32, 31), &bucket(40.0, 10, 9), Some((1, 39)), now, Some(0.0)), Ok(()));
    assert_eq!(s63m::reserve_ok_at(&g, &l, None, now, Some(1.0)), Err("sp_reserve_lane"));
}

// ---------------------------------------------------------------------------------------------------------------- the file

/// THE DIP68 PROFILE FILE (/home/it/sniper-handoff/dip68/send_profiles.json, a byte copy in testdata): parses against the run's lanes;
/// the r124 profiles are exactly r124's; pf1e20 / pf1e40 as specified; no key assigns them (a profile file assigns nothing)
#[test]
fn dip68_profile_file_parses() {
    let f = spf::parse(DIP68.as_bytes(), &run_lanes()).unwrap_or_else(|e| panic!("the dip68 file is refused: {e}"));
    assert_eq!(f.names(), vec!["carpet36", "lean12", "mc1cheap", "pf1_base", "pf1e20", "pf1e40"]);
    // dip68 MC1's cheap option: v3, 12 per slot, CU price 12,000, helius-ps alone with a 5,000-lamport tip (the Helius lane minimum)
    let m = f.get("mc1cheap").unwrap();
    assert_eq!((m.shape, m.intents, m.copies, m.deadline_slots, m.max_per_sec), (Shape::V3, 12, 1, 1, 25));
    assert_eq!(m.lanes.iter().map(|l| (l.lane.as_str(), l.w, l.tip)).collect::<Vec<_>>(), vec![("helius-ps", 1, Some(5_000))]);
    let old = spf::parse(R124.as_bytes(), &run_lanes()).unwrap();
    for n in old.names() { assert_eq!(**f.get(&n).unwrap(), **old.get(&n).unwrap(), "{n}: r124's profile unchanged"); assert_eq!(f.get(&n).unwrap().json(), old.get(&n).unwrap().json()); }
    for (n, k, rate) in [("pf1e20", 20u32, 100u32), ("pf1e40", 40, 200)] {
        let p = f.get(n).unwrap();
        assert_eq!((p.shape, p.lean_only, p.intents, p.copies, p.k(), p.front, p.deadline_slots, p.max_per_sec, p.reserve, p.order, p.cu_limit),
            (Shape::Lean, true, k, 1, k, 0, 2, rate, Some(0.15), Order::Alternate, 66_000), "{n}");
        assert_eq!(spf::levels(&p.cu_price), vec![10_000, 16_938, 28_690, 48_596, 82_312, 139_421, 236_153, 400_000], "{n}: ladder A");
        assert_eq!(p.top_price(), 400_000, "{n}: the setup's price");
        assert_eq!(p.setup_lanes(), vec!["staked-rpc", "flashblock-ps"], "{n}: the setup on 2 lanes");
        assert_eq!(p.lanes.iter().map(|l| (l.lane.as_str(), l.w, l.tip)).collect::<Vec<_>>(),
            vec![("flashblock-ps", 16, None), ("speedlanding-ps", 8, None), ("helius-ps", 9, Some(1_000_000)), ("bolt-ps", 1, None), ("0slot-ps", 1, None), ("astralane-ps", 1, None)], "{n}: carpet36's lanes");
        // the prices of a slot: every 2nd from the top half (82k..400k)
        let pr: Vec<u64> = (0..k).map(|j| p.copy_price(j, 0)).collect();
        assert!(pr.iter().enumerate().all(|(i, x)| (*x >= 82_312) == (i % 2 == 1)), "{n}: {pr:?}");
    }
    // a failed lean try at the ladder's mean price: ~12.9k lamports (the design's "~12k per failed try")
    let p = f.get("pf1e20").unwrap();
    let mean: f64 = (0..20u32).map(|j| s63m::fee_of(p.cu_limit, p.copy_price(j, 0)) as f64).sum::<f64>() / 20.0;
    assert!((12_000.0..14_000.0).contains(&mean), "{mean}");
}

// ---------------------------------------------------------------------------------------------------------------- lean_only on the sender

/// the parts of a deterministic sender pass (send_setup / send_intent driven directly; no thread, no clock in the plan)
struct Drv { p: PsLive, orx: crossbeam_channel::Receiver<Out>, sc: SCfg, s63: Snd63 }
async fn drv(file: &str, prof: Option<&str>, arm_pf1: bool) -> Drv {
    let paths = r125_paths().await;
    let lanes = lanes_of(&paths);
    let mut cfg = gold::gold_cfg();
    cfg.dry = true; cfg.max_per_sec = 1_000; cfg.path_max_per_sec = 1_000;
    let key = SigningKey::from_bytes(&[0x68; 32]);
    let user = key.verifying_key().to_bytes();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("zz_lanes".into(), paths.list.iter().map(|p| RouteP { path: p.clone(), fast: None, bucket: send::TokenBucket::new(1_000.0, 250) }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    let mut st = (*snap68(&lanes, file, None)).clone();
    if let Some(n) = prof { if arm_pf1 { st.assign[ArmK::Pf1 as usize] = sct::Assign::One(n.into()); } else { st.assign[ArmK::T2 as usize] = sct::Assign::One(n.into()); } }
    *p.sh.sp63.over.lock().unwrap() = Some(Arc::new(st));
    let mut s63 = Snd63::new(&sc);
    s63.sync(&p.sh);
    s63.begin();
    s63.end(&p.sh);
    Drv { p, orx, sc, s63 }
}
impl Drv {
    fn intent(&mut self, w: &SWin, slot: u64) {
        bh_keep();
        let (out, atx) = (self.p.out.clone(), crossbeam_channel::unbounded::<Att>().0);
        let mut global = send::TokenBucket::new(1_000.0, 250);
        let (mut body, mut req, mut warned) = (Vec::new(), Vec::new(), FxHashMap::default());
        let lim = self.p.sh.pf1.get(w.id).and_then(|p| att_limit(w, p.drop));
        let x = s63m::Ix63 { w, slot, now: arbx::fast::mono_ns(), t0: 0, leader: "L", client: "AgaveBam", lim, ab46: 0, leak43: None, bdv: None, rfv: None, rgv: None, rv7: None, lead61: false, p61_i: 0, f98: None };
        s63m::send_intent(&self.p.sh, &self.sc, &mut self.s63, &mut global, &out, &atx, x, &mut body, &mut req, &mut warned);
    }
    fn setup(&mut self, w: &SWin, slot: u64) {
        bh_keep();
        let (out, atx) = (self.p.out.clone(), crossbeam_channel::unbounded::<Att>().0);
        let (mut body, mut req, mut warned) = (Vec::new(), Vec::new(), FxHashMap::default());
        s63m::send_setup(&self.p.sh, &self.sc, &mut self.s63, &out, &atx, w, slot, &mut body, &mut req, &mut warned);
    }
}
/// the test blockhash in place (dip67_tests writes the global without BH_GLOBALS: a test beside this one may have cleared it)
fn bh_keep() { *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000)); }
fn pf1_win(id: u64) -> SWin {
    let now = arbx::fast::mono_ns();
    let mut w = gold::gold_win(id, false, None, 0);
    w.st_ns = now; w.stop_ns = now + 60_000_000_000; w.en_slot = SLOT + 100; w.spend = 50_000_000;
    w
}

/// LEAN_ONLY: at the first sight ONE setup per lane of setup_lanes (staked-rpc, then the profile's first lane flashblock-ps), each at the
/// top ladder price, each its own signature; a second pass sends none; the window's intents send NOTHING while the setup has not landed
/// (WAIT: "sp_lean_wait") or failed (OFF: "sp_lean_failed"; never a v3 + marker try), lean tries once it landed (ON). The same profile
/// without lean_only (today's lean window): v3 + marker tries while WAIT, its one setup on the setup lane
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip68_lean_only_setup_on_two_lanes_and_nothing_before() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    let mut d = drv(DIP68, Some("pf1e20"), true).await;
    let w = pf1_win(681);
    d.p.sh.pf1.put(681, ps63_pf1::P1W { lo: SLOT, drop: 0.1 });
    d.s63.begin();
    assert!(d.s63.see(&w, &d.p.sh), "a lean window: its setup is due");
    d.setup(&w, SLOT);
    let r = recs(&d.orx);
    let su: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "presend_live_setup").collect();
    assert_eq!(su.len(), 2, "two setups: {su:?}");
    assert_eq!(su.iter().map(|x| x["path"].as_str().unwrap()).collect::<Vec<_>>(), vec!["staked-rpc", "flashblock-ps"]);
    for (i, x) in su.iter().enumerate() {
        assert_eq!((x["cu_price"].as_u64(), x["cu"].as_u64(), x["sp"].as_str(), x["setup"].as_bool(), x["kind"].as_str(), x["copy"].as_u64(), x["deadline"].as_u64()),
            (Some(400_000), Some(SETUP_CU as u64), Some("pf1e20"), Some(true), Some("pf1"), Some(i as u64), Some(SLOT + SETUP_DL)), "{x}");
    }
    assert!(su[0]["tip"] == 0 && su[1]["tip"].as_u64().is_some_and(|t| t >= 100_000), "staked-rpc no tip; flashblock its own: {} / {}", su[0]["tip"], su[1]["tip"]);
    assert_ne!(su[0]["sig"], su[1]["sig"]);
    assert_eq!(d.p.sh.sp63.cnt.get("pf1/pf1e20", s63m::C_SETUP), 2);
    d.s63.begin();
    assert!(!d.s63.see(&w, &d.p.sh), "both setups out: none due");
    d.setup(&w, SLOT);
    assert!(recs(&d.orx).iter().all(|x| x["ev"] != "presend_live_setup"), "never a second time");
    let cell = d.p.sh.sp63.lean.lock().unwrap().get(&681).cloned().unwrap();
    // WAIT: nothing; OFF: nothing; ON: lean tries
    for _ in 0..5 { d.intent(&w, SLOT); }
    cell.st.store(LEAN_OFF, Ordering::Release);
    for _ in 0..3 { d.intent(&w, SLOT + 1); }
    let r = recs(&d.orx);
    assert!(r.iter().all(|x| x["ev"] != "presend_attempt"), "no try before the setup landed / after it failed");
    let sk = d.p.sh.pf1.skips.lock().unwrap().clone();
    assert_eq!((sk.get("sp_lean_wait").copied(), sk.get("sp_lean_failed").copied()), (Some(5), Some(3)), "{sk:?}");
    cell.st.store(LEAN_ON, Ordering::Release);
    for _ in 0..4 { d.intent(&w, SLOT + 2); }
    let t: Vec<serde_json::Value> = recs(&d.orx).into_iter().filter(|x| x["ev"] == "presend_attempt").collect();
    assert_eq!(t.len(), 4);
    assert!(t.iter().all(|x| x["shape"] == "lean" && x.get("marker").is_none() && x["cu_limit"] == 66_000 && x["cu"] == 66_000 && x["kind"] == "pf1" && x["deadline"] == SLOT + 4), "{}", t[0]);
    assert_eq!(t.iter().map(|x| x["intent"].as_u64().unwrap()).collect::<Vec<_>>(), vec![0, 1, 2, 3], "the slot's intents from 0: the waiting intents took no index");
    // the window's own counts (pf1_window_end "not_sent")
    let (rate, ns) = d.p.sh.pf1.wsk_take(681);
    assert!(rate.is_empty());
    assert_eq!(ns, BTreeMap::from([("sp_lean_failed", 3), ("sp_lean_wait", 5)]));

    // ---- control: the same profile WITHOUT lean_only = a dip63 lean window (one setup; v3 + marker tries while WAIT)
    let nolo = DIP68.replace("\"shape\": \"lean\", \"lean_only\": true, \"cu_limit\": 66000,\n              \"cu_price\": {\"ladder\": {\"min\": 10000, \"max\": 400000, \"levels\": 8, \"dist\": \"log\", \"order\": \"alternate\"}},\n              \"k\": 20,",
        "\"shape\": \"lean\", \"cu_limit\": 66000,\n              \"cu_price\": {\"ladder\": {\"min\": 10000, \"max\": 400000, \"levels\": 8, \"dist\": \"log\", \"order\": \"alternate\"}},\n              \"k\": 20,");
    assert_ne!(nolo, DIP68);
    let mut d2 = drv(&nolo, Some("pf1e20"), true).await;
    let w2 = pf1_win(682);
    d2.p.sh.pf1.put(682, ps63_pf1::P1W { lo: SLOT, drop: 0.1 });
    d2.s63.begin();
    assert!(d2.s63.see(&w2, &d2.p.sh));
    d2.setup(&w2, SLOT);
    for _ in 0..3 { d2.intent(&w2, SLOT); }
    let r = recs(&d2.orx);
    assert_eq!(r.iter().filter(|x| x["ev"] == "presend_live_setup").map(|x| x["path"].as_str().unwrap()).collect::<Vec<_>>(), vec!["staked-rpc"], "one setup lane");
    let t: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "presend_attempt").collect();
    assert!(t.len() == 3 && t.iter().all(|x| x["shape"] == "v3" && x["marker"] == true && x["cu_limit"] == 110_000), "{t:?}");
    *BLOCKHASH_CACHE.lock().unwrap() = None;
}

/// THE ALTERNATE LADDER ON THE SENDER: one full slot of pf1e20 (20 intents x 1 copy) signs levels 0, 4, 1, 5, 2, 6, 3, 7, 0, 4, ... of ladder A
/// + the window's running copy index; the lanes follow the 16:8:9:1:1:1 cycle; every copy its own signature
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip68_alternate_ladder_on_the_sender() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    let mut d = drv(DIP68, Some("pf1e20"), true).await;
    let w = pf1_win(683);
    d.p.sh.pf1.put(683, ps63_pf1::P1W { lo: SLOT, drop: 0.1 });
    d.s63.begin();
    assert!(d.s63.see(&w, &d.p.sh));
    d.p.sh.sp63.lean.lock().unwrap().get(&683).unwrap().st.store(LEAN_ON, Ordering::Release);
    for _ in 0..20 { d.intent(&w, SLOT); }
    for _ in 0..2 { d.intent(&w, SLOT + 1); }
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let t: Vec<serde_json::Value> = recs(&d.orx).into_iter().filter(|x| x["ev"] == "presend_attempt").collect();
    assert_eq!(t.len(), 22, "not sent: {:?}", d.p.sh.pf1.skips.lock().unwrap());
    let lv = [10_000u64, 16_938, 28_690, 48_596, 82_312, 139_421, 236_153, 400_000];
    let order = [0usize, 4, 1, 5, 2, 6, 3, 7, 0, 4, 1, 5, 2, 6, 3, 7, 0, 4, 1, 5, /* the next slot */ 0, 4];
    for (m, x) in t.iter().enumerate() {
        assert_eq!(x["cu_price"].as_u64(), Some(lv[order[m]] + m as u64), "copy {m}: {x}");
        assert_eq!(x["intent"].as_u64(), Some(if m < 20 { m as u64 } else { m as u64 - 20 }));
    }
    let f = spf::parse(DIP68.as_bytes(), &run_lanes()).unwrap();
    let p = f.get("pf1e20").unwrap();
    let cy = spf::lane_cycle(p);
    for (m, x) in t.iter().enumerate() { assert_eq!(x["lane"].as_str(), Some(p.lanes[cy[((683 + m as u64) % 36) as usize]].lane.as_str()), "copy {m}"); }
    let sigs: std::collections::HashSet<&str> = t.iter().map(|x| x["sig"].as_str().unwrap()).collect();
    assert_eq!(sigs.len(), 22);
}

// ---------------------------------------------------------------------------------------------------------------- 2 setups on the main loop

const MINT: [u8; 32] = [0x68; 32];
const N: u64 = 461_415_600;
fn arr(slot: u64, sig: [u8; 64], payer: Pk, ok: bool, exec: Option<arbx::feeds::ExecInfo>, t_rx: u64) -> arbx::feeds::Arrival {
    let tx = arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() };
    arbx::feeds::Arrival { feed: 0, slot, t_rx, t_decoded: t_rx, executed: Some(ok), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: exec.map(Arc::new) }
}
fn setup_att(w: u64, sig: [u8; 64], slot: u64, lane: &str, copy: u32) -> Att {
    let st = SpTry { arm: ArmK::T2, sp: Arc::from("pf1e20"), cell: None, file: 7, intent: 0, copy, shape: Shape::Lean, cu_limit: SETUP_CU, cu_price: 400_000, tip: 0, tip_acct: None,
        lane: lane.into(), base: false, setup: true, marker: false, lean: None };
    Att { sp: Some(Arc::new(st)), w, n: 0, mint: MINT, sig, tag: pl::PS_TAG | 0x6800 | copy as u64, path: lane.into(), client: "AgaveBam".into(), slot, deadline: slot + SETUP_DL, lim: 0.0,
        min_out: 0, p_sign: 0.0, sign_pos: (N - 1, 34, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ..Default::default() }, tip: 0, wst: "written", ob6: 0.0,
        grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: 0, ..Default::default() }, rf: None, rg: None, rv7: None }
}
/// a T2 window armed on MINT (the create, the whale's buy: dip63's lifecycle numbers) with its lean cell
fn t2_window() -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<Out>, Arc<LeanCell>) {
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
    let tx = arbx::feeds::ExecInfo { index: 34, fee: 5_000, ok: true, trades: vec![arbx::dip::TradeEvent { mint: MINT, sol: 2_666_666_666, tok: 61_580_021_739_287, buy: true,
        user: pk("DxvwmNvYTUAPUQBtioT1SS3iL2Jj22b8qyPBk4WnE34B"), vsol: 38_692_888_509, vtok: 831_935_821_811_615, fbps: 95, cbps: 30 }], creates: Vec::new(), mayhem: false };
    let at = arr(N - 1, [0x34; 64], pk("DxvwmNvYTUAPUQBtioT1SS3iL2Jj22b8qyPBk4WnE34B"), true, Some(tx.clone()), (N - 1) * 1_000_000 + 34);
    let l = launch.clone();
    p.on_arrival(&at, N - 1);
    p.on_exec(&at, &tx, N - 1, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
    assert_eq!(p.armed.get(&MINT), Some(&1), "the window is armed");
    let cell = Arc::new(LeanCell::default());
    p.sh.sp63.lean.lock().unwrap().insert(1, cell.clone());
    (p, atx, orx, cell)
}

/// TWO SETUPS OF ONE WINDOW on the main loop (a lean_only window sends its setup on 2 lanes): one failing while the other is in flight keeps
/// the window waiting; the other landing flips it lean ONCE; a later failure / a second landing changes nothing; both failing -> OFF
#[test]
fn dip68_two_setups_one_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // ---- A fails (the feed), B in flight: WAIT; B lands (the feed): ON, one flip; A's twin landing again changes nothing
    let (mut p, atx, orx, cell) = t2_window();
    atx.send(setup_att(1, [0xA1; 64], N - 1, "staked-rpc", 0)).unwrap();
    atx.send(setup_att(1, [0xB1; 64], N - 1, "flashblock-ps", 1)).unwrap();
    p.drain_atts();
    assert_eq!(p.sp63.st[0], 2, "two setups registered");
    arbx::feeds::own_fail_note(&[0xA1; 64], Some(&USER[..]), N, 12, 10_400, &[8, 0, 0, 0, 2, 25, 0, 0, 0, 0x70, 0x17, 0, 0]);
    p.on_arrival(&arr(N, [0xA1; 64], USER, false, None, N * 1_000_000 + 12), N);
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_WAIT, "the other setup is in flight");
    let (r, l) = outs(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_attempt_land" && x["kind"] == "setup" && x["res"] == "failed"));
    assert!(!l.iter().any(|x| x.contains("PRESEND LIVE SETUP")), "no 'stays v3' line while the twin is in flight: {l:?}");
    p.on_arrival(&arr(N, [0xB1; 64], USER, true, None, N * 1_000_000 + 40), N);
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_ON);
    assert_eq!(recs(&orx).iter().filter(|x| x["ev"] == "presend_live_setup_flip").count(), 1);
    assert_eq!((p.sp63.st[1], p.sp63.st[2], p.sp63.st[4]), (1, 1, 1), "ok 1, failed 1, flips 1");

    // ---- both land OK: one flip; a failure after a flip never turns the window off
    let (mut p, atx, orx, cell) = t2_window();
    atx.send(setup_att(1, [0xA2; 64], N - 1, "staked-rpc", 0)).unwrap();
    atx.send(setup_att(1, [0xB2; 64], N - 1, "flashblock-ps", 1)).unwrap();
    atx.send(setup_att(1, [0xC2; 64], N - 1, "flashblock-ps", 1)).unwrap();
    p.drain_atts();
    p.on_arrival(&arr(N, [0xA2; 64], USER, true, None, N * 1_000_000 + 20), N);
    p.on_arrival(&arr(N, [0xB2; 64], USER, true, None, N * 1_000_000 + 21), N);
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_ON);
    p.tick(N + 12, None);
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_ON, "the third (unseen) never turns a lean window off");
    let r = recs(&orx);
    assert_eq!(r.iter().filter(|x| x["ev"] == "presend_live_setup_flip").count(), 1, "one flip");
    assert_eq!((p.sp63.st[1], p.sp63.st[3], p.sp63.st[4]), (2, 1, 1));

    // ---- both fail: OFF after the second, with the lean_only line (the profile in the snapshot in force is lean_only)
    let (mut p, atx, orx, cell) = t2_window();
    let lanes = run_lanes();
    *p.sh.sp63.over.lock().unwrap() = Some(snap68(&lanes, DIP68, None));
    atx.send(setup_att(1, [0xA3; 64], N - 1, "staked-rpc", 0)).unwrap();
    atx.send(setup_att(1, [0xB3; 64], N - 1, "flashblock-ps", 1)).unwrap();
    p.drain_atts();
    arbx::feeds::own_fail_note(&[0xA3; 64], Some(&USER[..]), N, 12, 10_400, &[8, 0, 0, 0, 2, 25, 0, 0, 0, 0x70, 0x17, 0, 0]);
    p.on_arrival(&arr(N, [0xA3; 64], USER, false, None, N * 1_000_000 + 12), N);
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_WAIT);
    arbx::feeds::own_fail_note(&[0xB3; 64], Some(&USER[..]), N, 13, 10_400, &[8, 0, 0, 0, 2, 25, 0, 0, 0, 0x70, 0x17, 0, 0]);
    p.on_arrival(&arr(N, [0xB3; 64], USER, false, None, N * 1_000_000 + 13), N);
    assert_eq!(cell.st.load(Ordering::Acquire), LEAN_OFF, "both failed: off");
    let (_, l) = outs(&orx);
    assert_eq!(l.iter().filter(|x| x.contains("PRESEND LIVE SETUP")).count(), 1, "{l:?}");
    assert!(l.iter().any(|x| x.contains("PRESEND LIVE SETUP") && x.ends_with("failed: the window sends nothing (lean_only)")), "{l:?}");
}

// ---------------------------------------------------------------------------------------------------------------- the honest landing

/// land68 (pure): the armed slots judged through the executed feed's last complete slot; empty slots; landed per slot; the first landed
/// try AFTER the creator's first sell by (slot, index) (a landing without its index counts only in a later slot); the sender's holes
#[test]
fn dip68_land68_pure() {
    use ps63_pf1::{land68, Land68};
    let mut l = Land68::default();
    for (s, n) in [(101u64, 2u32), (102, 1), (104, 1)] { l.sent.insert(s, n); }
    l.lands = vec![(101, Some(10), false), (102, Some(5), false), (102, Some(50), false), (104, Some(20), false), (104, Some(37), false), (104, None, false), (106, Some(3), true)];
    let j = land68(&l, 101, 106, 105, Some((104, 30)));
    assert_eq!(j, serde_json::json!({"armed": [101, 106], "judged_to": 105, "slots": 5, "empty": 2, "landed": 6, "per_slot": 1.2, "sent": 4, "sent_slots": 3, "unsent": 3,
        "first": {"slot": 104, "idx": 37, "tx_behind": 6, "slots_after": 0, "filled": false}, "first_judged": true}));
    // the first after the sell in a later slot: tx_behind null; the fill
    let j = land68(&l, 101, 106, 106, Some((104, 40)));
    assert_eq!((j["first"]["slot"].as_u64(), j["first"]["tx_behind"].clone(), j["first"]["slots_after"].as_u64(), j["first"]["filled"].as_bool(), j["slots"].as_u64(), j["landed"].as_u64()),
        (Some(106), serde_json::Value::Null, Some(2), Some(true), Some(6), Some(7)));
    // no sell: no first; the sell's slot not judged yet; nothing judged at all
    assert!(land68(&l, 101, 106, 105, None)["first"].is_null() && land68(&l, 101, 106, 105, None)["first_judged"].is_null());
    assert_eq!(land68(&l, 101, 106, 103, Some((104, 30)))["first_judged"], false);
    let z = land68(&Land68::default(), 101, 103, 100, Some((102, 1)));
    assert_eq!((z["slots"].as_u64(), z["empty"].as_u64(), z["per_slot"].as_f64(), z["unsent"].as_u64(), z["first"].is_null()), (Some(0), Some(0), Some(0.0), Some(3), true));
    // the sell at the very first index of its slot: the try right after it is 0 tx behind
    let mut l2 = Land68::default();
    l2.lands = vec![(200, Some(1), false), (200, Some(0), false)];
    assert_eq!(land68(&l2, 199, 201, 201, Some((200, 0)))["first"]["tx_behind"], 0);
}

/// PF1 on the engine for the window-end test (as dip63_pf1_tests: the control file under target/, the model and the payer table fixture)
const FIX: &str = include_str!("../../../testdata/pf1/payers_fixture.json");
const MODEL: &[u8] = include_bytes!("../../../testdata/pf1/pf1_model.json");
struct Dir { d: std::path::PathBuf }
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join(format!("pf2t_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let fx: serde_json::Value = serde_json::from_str(FIX).unwrap();
        std::fs::write(d.join("m.json"), MODEL).unwrap();
        std::fs::write(d.join("p.json"), serde_json::to_vec(&fx["table"]).unwrap()).unwrap();
        Dir { d }
    }
    fn ctl(&self) -> String { self.d.join("ctl.json").to_str().unwrap().to_string() }
    fn write(&self, j: serde_json::Value) {
        let mut o = serde_json::json!({"pf1_model": self.d.join("m.json").to_str().unwrap(), "pf1_payers": self.d.join("p.json").to_str().unwrap()});
        if let (Some(a), Some(b)) = (o.as_object_mut(), j.as_object()) { for (k, v) in b { a.insert(k.clone(), v.clone()); } }
        std::fs::write(self.ctl(), serde_json::to_vec(&o).unwrap()).unwrap();
    }
}
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.d); } }
fn unix_hour(hour: u64) -> u64 {
    let fx: serde_json::Value = serde_json::from_str(FIX).unwrap();
    let l = fx["table"]["last_unix"].as_u64().unwrap() + 60;
    let h0 = arbx::pf1::hour_of(l as i64, 18_000) as u64;
    l + ((hour + 24 - h0) % 24) * 3600
}
/// a create tx (the payer = the creator) as the executed feed delivers it
fn create(p: &mut PsLive, payer: Pk, mint: Pk, slot: u64, unix: u64) {
    use arbx::dip::{CreateEvent, TradeEvent};
    let keys = vec![payer, arbx::tx::COMPUTE_BUDGET];
    let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_le_bytes()); sig[8] = 40; sig[9] = mint[0];
    let tx = arbx::tx::Tx { sig, num_signers: 1, keys, ixs: Vec::new(), ..Default::default() };
    let dev = 2_000_000_000u64;
    let vs = 30_000_000_000 + dev * 10_000 / 10_125;
    let x = arbx::feeds::ExecInfo { index: 40, fee: 10_000, ok: true, trades: vec![TradeEvent { mint, sol: dev * 10_000 / 10_125, tok: 60_000_000_000_000, buy: true, user: payer, vsol: vs,
        vtok: (30e9 * 1.073e15 / vs as f64) as u64, fbps: 95, cbps: 30 }], creates: vec![CreateEvent { mint, bonding_curve: [0x72; 32], user: payer, creator: payer }], mayhem: false };
    let t = unix * 1_000_000_000 + 40;
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: t, t_decoded: t, executed: Some(true), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    p.on_arrival(&a, slot);
    let l = snipe_build::launch_from_target(mint, payer);
    p.on_exec(&a, &x, slot, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
}
#[allow(clippy::too_many_arguments)]
fn trade(p: &mut PsLive, mint: Pk, slot: u64, idx: u64, sig: [u8; 64], user: Pk, buy: bool, sol: u64, vsol: u64, unix: u64) {
    let vtok = (30e9 * 1.073e15 / vsol as f64) as u64;
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades: vec![arbx::dip::TradeEvent { mint, sol, tok: 10_000_000_000_000, buy, user, vsol, vtok, fbps: 95, cbps: 30 }], creates: Vec::new(), mayhem: false };
    let tx = arbx::tx::Tx { sig, keys: vec![user], ..Default::default() };
    let t = unix * 1_000_000_000 + idx;
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: t, t_decoded: t, executed: Some(true), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    let l = snipe_build::launch_from_target(mint, [0; 32]);
    p.on_arrival(&a, slot);
    p.on_exec(&a, &x, slot, move |m: &Pk| (*m == l.mint).then(|| l.clone()), &|_| false, None);
}

/// A LIVE PF1 WINDOW'S END on the main loop: its tries as the sender registers them (send slots), failed landings with their block index
/// (the feed's side channel), the creator's first sell, a landing after it; the executed feed's newest slot; the end -> pf1_window_end with
/// its old fields unchanged and "land" / "rate_skip" / "not_sent"; no PF2 line without a lean_only profile; a window whose setup named a
/// lean_only profile (the snapshot's): "sp" + the "PF2 WINDOW END" line
#[test]
fn dip68_pf1_window_end_land_fields() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let d = Dir::new("land");
    let fx: serde_json::Value = serde_json::from_str(FIX).unwrap();
    let last = fx["table"]["last_slot"].as_u64().unwrap();
    let payer = arbx::pf1::pk_of(fx["cases"][0]["payer"].as_str().unwrap()).unwrap();
    let u = unix_hour(12);
    let keys = serde_json::json!({"pf1": "log", "pf1_payers_max_age_s": 86_400, "pf1_tau": -50, "pf1_k": 6, "pf1_drop": 0.1, "pf1_max_fills": 5, "pf1_exit": 2});
    d.write(keys.clone());
    let mut cfg = gold::gold_cfg();
    cfg.ledger_ctl = Some(d.ctl());
    let (mut p, atx, orx) = PsLive::for_test(cfg, USER);
    let mut k = keys.clone(); k["pf1"] = "live".into(); d.write(k);
    let o = p.pf1.c.check(true, u / 86_400); p.pf1_emit(o);
    assert_eq!(p.pf1.c.mode, pf1ctl::Mode::Live);
    let _ = outs(&orx);
    // ---- the window: create at C (index 40), armed C + 1 ..
    let c = last + 10;
    let mint = [0x81u8; 32];
    create(&mut p, payer, mint, c, u);
    let w = *p.armed.get(&mint).expect("a live PF1 window");
    let att = |sig: [u8; 64], n: u32, slot: u64| Att { sp: None, w, n, mint, sig, tag: pl::PS_TAG | n as u64, path: "helius-ps".into(), client: "AgaveBam".into(), slot, deadline: slot + 1, lim: 3.0e-8,
        min_out: 1, p_sign: 3.3e-8, sign_pos: (c, 40, 0), t_send: 0, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: 100_000, wst: "written", ob6: 0.0,
        grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: 50_000_000, ..Default::default() }, rf: None, rg: None, rv7: None };
    // tries sent in C+1 (2), C+2 (2), C+4 (2): C+3 a hole
    let sends = [(1u8, c + 1), (2, c + 1), (3, c + 2), (4, c + 2), (5, c + 4), (6, c + 4)];
    for (i, s) in sends { atx.send(att([0x90 + i; 64], i as u32, s)).unwrap(); }
    p.drain_atts();
    assert_eq!(p.pf1.ids[&w].sent, 6);
    // failed landings: C+1 #10, C+2 #5, C+2 #50 (the C+2 tries), C+4 #20 (before the sell), C+4 #37 (after it)
    let fail = |p: &mut PsLive, i: u8, slot: u64, idx: u64| {
        arbx::feeds::own_fail_note(&[0x90 + i; 64], Some(&USER[..]), slot, idx, 10_400, &[8, 0, 0, 0, 2, 25, 0, 0, 0, 0x70, 0x17, 0, 0]);
        let tx = arbx::tx::Tx { sig: [0x90 + i; 64], keys: vec![USER], ..Default::default() };
        p.on_arrival(&arbx::feeds::Arrival { feed: 0, slot, t_rx: u * 1_000_000_000, t_decoded: 0, executed: Some(false), tx, poh: None, raw: arbx::feeds::RawTx::None, exec: None }, slot);
    };
    fail(&mut p, 1, c + 1, 10);
    fail(&mut p, 3, c + 2, 5);
    fail(&mut p, 4, c + 2, 50);
    // the creator's first sell at C+4 #30 (the window's last slot: C+4 + pf1_after_sell 2 = C+6)
    trade(&mut p, mint, c + 4, 30, [0xA5; 64], payer, false, 5_000_000_000, 35_000_000_000, u);
    fail(&mut p, 5, c + 4, 20);
    fail(&mut p, 6, c + 4, 37);
    assert_eq!(p.wins[&w].en_slot, c + 6);
    // the window's own rate skips / not-sent intents (the sender's)
    p.sh.pf1.rate_skip(w, "sp_reserve_budget"); p.sh.pf1.rate_skip(w, "sp_reserve_budget"); p.sh.pf1.rate_skip(w, "rate_path");
    p.sh.pf1.not_sent(w, "sp_lean_wait");
    p.sh.pf1.rate_skip(999_999, "rate_path"); // not a PF1 window: nothing
    // the executed feed enters C+6 (another wallet): slots through C+5 are complete
    trade(&mut p, mint, c + 6, 3, [0xA6; 64], [0xB4; 32], true, 1_000_000_000, 36_000_000_000, u);
    p.tick(c + 7, None);
    let (r, l) = outs(&orx);
    let end = r.iter().find(|x| x["ev"] == "pf1_window_end").expect("the window's end");
    // the old fields, unchanged
    assert_eq!((end["w"].as_u64(), end["why"].as_str(), end["create_slot"].as_u64(), end["last_slot"].as_u64(), end["first_sell"].clone(), end["sent"].as_u64(), end["kind"].as_str()),
        (Some(w), Some("after_sell"), Some(c), Some(c + 6), serde_json::json!([c + 4, 30]), Some(6), Some("pf1")));
    // the new ones
    assert_eq!(end["land"], serde_json::json!({"armed": [c + 1, c + 6], "judged_to": c + 5, "slots": 5, "empty": 2, "landed": 5, "per_slot": 1.0, "sent": 6, "sent_slots": 3, "unsent": 3,
        "first": {"slot": c + 4, "idx": 37, "tx_behind": 6, "slots_after": 0, "filled": false}, "first_judged": true}), "{end}");
    assert_eq!((end["rate_skip"].clone(), end["not_sent"].clone()), (serde_json::json!({"rate_path": 1, "sp_reserve_budget": 2}), serde_json::json!({"sp_lean_wait": 1})));
    assert!(end.get("sp").is_none(), "base tries: no profile");
    assert!(!l.iter().any(|x| x.contains("PF2 WINDOW END")), "no PF2 line without a lean_only profile: {l:?}");
    assert!(p.sh.pf1.wsk_take(w).0.is_empty(), "taken at the end");

    // ---- a window whose setup named pf1e20 (lean_only in the snapshot in force): "sp" and the PF2 line
    *p.sh.sp63.over.lock().unwrap() = Some(snap68(&run_lanes(), DIP68, Some("pf1e20")));
    let mint2 = [0x82u8; 32];
    create(&mut p, payer, mint2, c + 20, u);
    let w2 = *p.armed.get(&mint2).expect("a second window");
    let st = SpTry { arm: ArmK::Pf1, sp: Arc::from("pf1e20"), cell: None, file: 7, intent: 0, copy: 0, shape: Shape::Lean, cu_limit: SETUP_CU, cu_price: 400_000, tip: 0, tip_acct: None,
        lane: "staked-rpc".into(), base: false, setup: true, marker: false, lean: None };
    atx.send(Att { sp: Some(Arc::new(st)), w: w2, n: 0, mint: mint2, sig: [0xE1; 64], tag: pl::PS_TAG | 0x6810, path: "staked-rpc".into(), client: "AgaveBam".into(), slot: c + 20,
        deadline: c + 20 + SETUP_DL, lim: 0.0, min_out: 0, p_sign: 0.0, sign_pos: (c + 20, 40, 0), t_send: 0, roles: pl::Roles { guard: Some(2), ..Default::default() }, tip: 0, wst: "written",
        ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: 0, ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
    p.drain_atts();
    assert_eq!(p.pf1.ids[&w2].sent, 0, "a setup is not a try");
    trade(&mut p, mint2, c + 23, 9, [0xA7; 64], payer, false, 5_000_000_000, 35_000_000_000, u);
    trade(&mut p, mint2, c + 26, 2, [0xA8; 64], [0xB4; 32], true, 1_000_000_000, 36_000_000_000, u);
    p.tick(c + 26, None);
    let (r, l) = outs(&orx);
    let end = r.iter().find(|x| x["ev"] == "pf1_window_end" && x["w"] == w2).expect("the second window's end");
    assert_eq!((end["sp"].as_str(), end["land"]["sent"].as_u64(), end["land"]["unsent"].as_u64(), end["land"]["first"].is_null(), end["land"]["first_judged"].as_bool()),
        (Some("pf1e20"), Some(0), Some(5), true, Some(true)), "{end}");
    let line = l.iter().find(|x| x.starts_with(&format!("  PF2 WINDOW END w{w2} "))).unwrap_or_else(|| panic!("the PF2 line: {l:?}"));
    assert!(line.contains("after_sell [pf1e20]") && line.contains("holes 5") && line.contains("none landed after the sell (judged)"), "{line}");
}

// ---------------------------------------------------------------------------------------------------------------- the dry sender

/// one dry run of the REAL SENDER THREAD on r125's budgets: a PF1 window on `prof` (its setup "lands" one slot after the arm: the lean
/// cell flips then; `prof` None: no PF1 window), a T2 base window at 12 tries per slot on r125's route F S F F S F F S F B S F (`t2`)
struct DryOut { slots: Vec<(u64, usize)>, gaps_ms: Vec<f64>, max_gap_ms: f64, holes: usize, tries: usize, rate: BTreeMap<&'static str, u64>, other: BTreeMap<String, u64>,
                t2_tries: usize, t2_skips: BTreeMap<String, u64>, lanes: BTreeMap<String, usize>, setups: usize, before_flip: usize, full: usize }
impl DryOut {
    fn per_slot(&self) -> Vec<usize> { self.slots.iter().map(|x| x.1).collect() }
    fn line(&self, name: &str) -> String {
        let v = self.per_slot();
        let mean = if v.is_empty() { 0.0 } else { v.iter().sum::<usize>() as f64 / v.len() as f64 };
        let mut g = self.gaps_ms.clone(); g.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let q = |f: f64| if g.is_empty() { 0.0 } else { g[((g.len() - 1) as f64 * f) as usize] };
        let rs: u64 = self.rate.values().sum();
        format!("{name}: tries/armed slot {v:?} mean {mean:.1} min {} | spacing ms p10 {:.1} median {:.1} p90 {:.1} max {:.1} | slots with 0 tries {} of {} | rate_skip {rs} ({:.1}% of planned) {:?} | lanes {:?} | setups {} tries before the flip {} | PF1 not sent (all reasons) {:?} | T2 tries {} T2 not sent {:?}",
            v.iter().min().copied().unwrap_or(0), q(0.1), q(0.5), q(0.9), self.max_gap_ms, self.holes, self.full, if self.tries as u64 + rs > 0 { 100.0 * rs as f64 / (self.tries as u64 + rs) as f64 } else { 0.0 },
            self.rate, self.lanes, self.setups, self.before_flip, self.other, self.t2_tries, self.t2_skips)
    }
}
async fn dry_run(file: &str, prof: Option<&str>, t2: bool, full_slots: u64) -> DryOut {
    let paths = r125_paths().await;
    let lanes = lanes_of(&paths);
    let a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=flashblock-ps+speedlanding-ps+bolt-ps", "--presend-live-size-sol", "0.65",
        "--presend-live-cu-limit", "110000", "--presend-live-max-per-sec", "130", "--presend-live-path-max-per-sec", "40", "--presend-live-reroute", "on", "--presend-live-k", "12"]
        .iter().map(|s| s.to_string()).collect();
    let mut cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    cfg.dry = true;
    assert_eq!((cfg.max_per_sec, cfg.path_max_per_sec), (130, 40));
    let key = SigningKey::from_bytes(&[0x68; 32]);
    let user = key.verifying_key().to_bytes();
    let route = ["flashblock-ps", "speedlanding-ps", "flashblock-ps", "flashblock-ps", "speedlanding-ps", "flashblock-ps", "flashblock-ps", "speedlanding-ps", "flashblock-ps", "bolt-ps", "speedlanding-ps", "flashblock-ps"];
    let path = |n: &str| paths.list.iter().find(|p| p.name == n).unwrap().clone();
    let bucket = || send::TokenBucket::new(40.0, 10);
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    routes.insert("default".into(), route.iter().map(|n| RouteP { path: path(n), fast: None, bucket: bucket() }).collect());
    // the profile lanes that are no T2 route lane (the run builds every [[send]] lane: ALL_PATHS); a class no leader has
    routes.insert("zz_lanes".into(), ["helius-ps", "0slot-ps", "astralane-ps", "staked-rpc"].iter().map(|n| RouteP { path: path(n), fast: None, bucket: bucket() }).collect());
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg, user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    *p.sh.sp63.over.lock().unwrap() = Some(snap68(&lanes, file, prof));
    let (sh, out) = (p.sh.clone(), p.out.clone());
    let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000u64, us => us * 1_000 };
    sh.slot.store(SLOT, Ordering::Relaxed);
    let (atx, _arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    let th = { let sh = sh.clone(); std::thread::spawn(move || sender(sh, sc, out, atx)) };
    std::thread::sleep(Duration::from_millis(30));
    let t = Instant::now();
    let now = arbx::fast::mono_ns();
    if prof.is_some() { sh.pf1.put(901, ps63_pf1::P1W { lo: SLOT, drop: 0.1 }); }
    {
        let mut g = sh.wins.lock().unwrap();
        if prof.is_some() { let mut w = gold::gold_win(901, false, None, 0); w.st_ns = now; w.stop_ns = u64::MAX; w.en_slot = SLOT + 1_000; w.spend = 50_000_000; g.push(w); }
        if t2 { let mut w = gold::gold_win(902, false, None, 0); w.st_ns = now; w.stop_ns = u64::MAX; w.en_slot = SLOT + 1_000; w.pace = pl::Pace::new(now, 12, slot_ns); g.push(w); }
    }
    let mut flip_slot: Option<u64> = None;
    let mut recs_all: Vec<serde_json::Value> = Vec::new();
    let total_slots = full_slots + 2;
    while t.elapsed() < Duration::from_nanos(slot_ns * total_slots) {
        let el = t.elapsed().as_nanos() as u64;
        let s = SLOT + el / slot_ns;
        sh.slot.store(s, Ordering::Relaxed);
        // the setup "lands" one slot after the arm (the main loop's flip)
        if prof.is_some() && flip_slot.is_none() && s >= SLOT + 1 {
            if let Some(c) = sh.sp63.lean.lock().unwrap().get(&901).cloned() { c.st.store(LEAN_ON, Ordering::Release); flip_slot = Some(s); }
        }
        recs_all.extend(orx.try_iter().filter_map(|o| o.rec()));
        // dip67_tests writes the global blockhash without BH_GLOBALS (a test running beside this one may clear it): keep ours in place
        { let mut g = BLOCKHASH_CACHE.lock().unwrap(); if g.is_none_or(|x| x.0 != BH) { *g = Some((BH, Instant::now(), 1_000)); } }
        std::thread::sleep(Duration::from_millis(1));
    }
    let rate = sh.pf1.wsk_take(901).0;
    sh.wins.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(40));
    sh.stop.store(true, Ordering::SeqCst);
    th.join().unwrap();
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    recs_all.extend(orx.try_iter().filter_map(|o| o.rec()));
    let tries: Vec<&serde_json::Value> = recs_all.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 901).collect();
    let t2t = recs_all.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == 902).count();
    let fs = flip_slot.unwrap_or(SLOT);
    let before_flip = tries.iter().filter(|r| r["slot"].as_u64().unwrap() < fs).count();
    // the full armed slots after the flip's slot, before the last (partial) one
    let last = SLOT + total_slots - 1;
    let mut slots = Vec::new();
    for s in fs + 1..last { slots.push((s, tries.iter().filter(|r| r["slot"].as_u64() == Some(s)).count())); }
    let ts: Vec<u64> = tries.iter().filter(|r| r["slot"].as_u64().is_some_and(|s| s > fs && s < last)).map(|r| r["t"].as_u64().unwrap()).collect();
    let gaps_ms: Vec<f64> = ts.windows(2).map(|w| (w[1] as f64 - w[0] as f64) / 1e6).collect();
    let max_gap_ms = gaps_ms.iter().cloned().fold(0.0, f64::max);
    let mut lanes_n: BTreeMap<String, usize> = BTreeMap::new();
    for r in &tries { *lanes_n.entry(r["lane"].as_str().unwrap_or("?").to_string()).or_default() += 1; }
    let mut other: BTreeMap<String, u64> = BTreeMap::new();
    for (k, v) in sh.pf1.skips.lock().unwrap().iter() { other.insert(k.to_string(), *v); }
    let t2_skips: BTreeMap<String, u64> = sh.skips.lock().unwrap().iter().map(|(k, v)| (k.to_string(), *v)).collect();
    let setups = recs_all.iter().filter(|r| r["ev"] == "presend_live_setup").count();
    DryOut { holes: slots.iter().filter(|x| x.1 == 0).count(), full: slots.len(), slots, gaps_ms, max_gap_ms, tries: tries.len(), rate, other, t2_tries: t2t, t2_skips, lanes: lanes_n, setups, before_flip }
}

/// THE DRY SENDER ON R125's BUDGETS (the real sender thread, real time; --presend-live-max-per-sec 130, --presend-live-path-max-per-sec 40,
/// [[send]] budgets flashblock 39 / speedlanding 20 / helius 25 / bolt 4 / 0slot 3 / astralane 3 tries per second): pf1e20 alone sends ~20
/// tries in every armed slot after its setup landed, evenly spaced (~20 ms), never a slot without a try, nothing before the setup; with a
/// T2 window (12 per slot on r125's route) the T2 window keeps its tries. The numbers are printed (--nocapture) for the report
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip68_pf1e20_dry_sender_r125() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let a = dry_run(DIP68, Some("pf1e20"), false, 10).await;
    eprintln!("DIP68 DRY {}", a.line("pf1e20 alone"));
    let b = dry_run(DIP68, Some("pf1e20"), true, 10).await;
    eprintln!("DIP68 DRY {}", b.line("pf1e20 + T2"));
    let c = dry_run(DIP68, None, true, 10).await;
    eprintln!("DIP68 DRY {}", c.line("T2 alone"));
    for (n, x) in [("alone", &a), ("with T2", &b)] {
        assert_eq!((x.setups, x.before_flip), (2, 0), "{n}: 2 setups, no try before the setup landed");
        assert!(x.full >= 8, "{n}: {} full slots", x.full);
        assert_eq!(x.holes, 0, "{n}: a slot without a try: {:?}", x.slots);
        let v = x.per_slot();
        let mean = v.iter().sum::<usize>() as f64 / v.len() as f64;
        if n == "alone" { assert!(mean >= 18.0 && v.iter().filter(|n| **n >= 17).count() + 1 >= v.len(), "{n}: about 20 per armed slot: {v:?}"); }
        else { assert!(mean >= 15.0, "{n}: {v:?}"); }
        assert!(x.max_gap_ms < 120.0, "{n}: evenly spaced (no burst / hole): max gap {} ms", x.max_gap_ms);
        let mut g = x.gaps_ms.clone(); g.sort_by(|p, q| p.partial_cmp(q).unwrap());
        assert!((14.0..26.0).contains(&g[g.len() / 2]), "{n}: the median spacing ~20 ms: {}", g[g.len() / 2]);
    }
    assert!(b.t2_tries + 6 >= c.t2_tries, "T2 keeps its tries with PF2 armed: {} vs {} alone", b.t2_tries, c.t2_tries);
}

/// THE COMPARISON (ignored: run it for the numbers): pf1e20 with today's reserve (the key removed: 0.5) next to a T2 window, pf1e40
/// (stage 2's profile) alone and with a T2 window on TODAY's budgets, and pf1e20 on the T2 route's lanes only (flashblock / speedlanding /
/// bolt 16:8:1: helius-ps, 0slot-ps, astralane-ps not in the run)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn dip68_pf1e20_dry_compare() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let half = DIP68.replace("\"max_per_sec\": 100, \"reserve\": 0.15,", "\"max_per_sec\": 100,");
    assert_ne!(half, DIP68);
    let fsb = DIP68.replacen("{\"lane\": \"helius-ps\", \"w\": 9, \"tip\": 1000000},\n                        {\"lane\": \"bolt-ps\", \"w\": 1}, {\"lane\": \"0slot-ps\", \"w\": 1}, {\"lane\": \"astralane-ps\", \"w\": 1}]",
        "{\"lane\": \"bolt-ps\", \"w\": 1}]", 1);
    assert_ne!(fsb, DIP68);
    for (name, file, prof, t2) in [("pf1e20 at reserve 0.5 (absent) alone", half.as_str(), "pf1e20", false), ("pf1e20 at reserve 0.5 (absent) + T2", half.as_str(), "pf1e20", true),
                                   ("pf1e40 alone", DIP68, "pf1e40", false), ("pf1e40 + T2", DIP68, "pf1e40", true),
                                   ("pf1e20 on F/S/B only alone", fsb.as_str(), "pf1e20", false), ("pf1e20 on F/S/B only + T2", fsb.as_str(), "pf1e20", true)] {
        let x = dry_run(file, Some(prof), t2, 10).await;
        eprintln!("DIP68 DRY {}", x.line(name));
    }
}
