// =====================================================================================================================
// dip94 engine tests: the SEND PLAN (ps94_sp1.rs; the pure core's own tests: src/sendplan.rs)
//  * the keys: ranges, refusals, misspelled keys; the first-read hold; a missing / bad / changed file; two plans ("sp1_ab": "ab")
//  * THE GOLDEN: no key and "off" = dip92's digest; log and a held live = the same digest once the part's own records / lines / fields are cut
//  * the clock: a slot the plan does not send is exactly Pace::due; a plan equal to today's pace = the same times; 14 a slot, evenly; never > 20
//  * THE SENDER THREAD (dry): a plan equal to today = the same transactions as without a plan (T2, RE-ARM, BOUNCER, RECON x six leader
//    clients); the recipe's transactions one by one against an independent composition (only the CU price differs); the pass rule and every
//    fall-back (no list, no record, unknown leader, no cell, send profile, a window armed before the key); odd / even and plan A / plan B;
//    lanes: order, a full lane falls through, never waits, "lanes_off"; "first_slots"; a mode change in the middle of a slot
//  * the money: the extra of each failed try against today's, the cap (back to log, held), savings apart; the landings by price step
//  * the added work (measured)
// =====================================================================================================================
use super::*;
use super::super::dip63_golden_tests as gold;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::rectap::{Book, Kind, List, VHist, WinIn};
type POut = pslive::Out;

pub const S: u64 = 1_000_000_000;
pub const SN: u64 = 400_000_000;
pub const TODAY: [&str; 13] = ["flashblock-ps", "speedlanding-ps", "flashblock-ps", "flashblock-ps", "speedlanding-ps", "flashblock-ps", "flashblock-ps", "speedlanding-ps", "flashblock-ps", "flashblock-ps", "speedlanding-ps", "flashblock-ps", "astralane-ps"];
pub const LANES: [&str; 3] = ["astralane-ps", "flashblock-ps", "speedlanding-ps"];
pub const TIER: &str = "1:50000:AgaveBam,HarmonicAgave,HarmonicFiredancer,Firedancer,Agave,FireBAM";
pub const BH: [u8; 32] = [0x5A; 32];
const R1: Pk = [0xB1; 32];

pub fn names() -> Vec<String> { LANES.iter().map(|s| s.to_string()).collect() }
pub fn plan(j: &str) -> Plan { sp::parse(j.as_bytes(), &arms(), &names()).unwrap() }
pub fn state(live: bool, ab: Ab, a: &Plan, b: Option<&Plan>) -> State {
    let t = |p: &Plan| (Arc::new(p.clone()), tag_of(p, &sp::sha256_hex(format!("{p:?}").as_bytes())));
    State { live, ab, plans: [Some(t(a)), b.map(t)], tip: TipK::default() }
}
pub fn put(sh: &Shared, s: Option<State>) { *sh.f47.sp1.st.lock().unwrap() = s; sh.f47.sp1.ver.fetch_add(1, Ordering::Release); }
/// today's settings of r145 (fee tier 50k, 6 tries a slot, 12 in the first 6 slots), dry
pub fn cfg_of(extra: &[&str]) -> Cfg {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", &format!("default={}", TODAY.join("+")), "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.49", "--presend-live-cu-limit", "110000", "--presend-live-fee-tier", TIER, "--presend-live-k", "6", "--presend-live-front", "6:12",
        "--presend-live-max-per-sec", "130", "--presend-live-path-max-per-sec", "40", "--presend-live-reroute", "on"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let mut c = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    c.dry = true;
    assert_eq!((c.cu_limit, c.cu_price, c.k), (110_000, 1_000, 6));
    c
}
pub const DENSE: &str = r#"{"name": "dense", "arms": {
  "t2": {"bam": {"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}], "lanes": ["flashblock-ps","speedlanding-ps","flashblock-ps","flashblock-ps","speedlanding-ps","flashblock-ps","flashblock-ps","speedlanding-ps","flashblock-ps","flashblock-ps","speedlanding-ps","flashblock-ps","flashblock-ps","astralane-ps"]},
         "harmonic": {"tries": 14, "prices": [{"cu_price": 50000, "n": 14}]}, "jito": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}]}},
  "ra": {"bam": {"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}]}, "harmonic": {"tries": 14, "prices": [{"cu_price": 50000, "n": 14}]}, "jito": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}]}},
  "rec1": {"bam": {"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}]}},
  "sr1": {"bam": {"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}]}},
  "bn1": {"when": "all", "bam": {"tries": 14, "prices": [{"cu_price": 420000, "n": 14}]}}}}"#;

/// the leader book of a test: every 1,000 slots another client, from slot `base`
pub const CLIENTS: [&str; 7] = ["AgaveBam", "HarmonicFiredancer", "JitoLabs", "Firedancer", "Agave", "Rakurai", ""];
pub fn at(base: u64, c: usize, k: u64) -> u64 { base + c as u64 * 100 + k }
pub fn book(base: u64) { let v: Vec<&str> = CLIENTS.iter().flat_map(|c| std::iter::repeat_n(*c, 100)).collect(); lat::test_book(base, Some(&v)); }

use arbx::both::{Cls, No};
fn b_no(slot: u64, cls: Cls) -> No { No { slot, st: slot - 2, score: 0.9, r2: 0.01, r5: 0.02, str_: 0.04, cls, dec: slot - 2 } }

// ---------------------------------------------------------------------------------------------------------------- the sender thread
pub struct Th { pub p: PsLive, pub orx: crossbeam_channel::Receiver<POut>, pub arx: crossbeam_channel::Receiver<Att>, th: Option<std::thread::JoinHandle<()>>, pub recs: Vec<serde_json::Value>, pub cfg: Cfg, pub book: Book, pub tips: FxHashMap<String, Vec<Pk>> }
impl Th {
    /// `lim`: the [[send]] limit a second of (flashblock-ps, speedlanding-ps, astralane-ps); None = no limit
    pub async fn new(cfg: Cfg, lim: [Option<u32>; 3]) -> Th {
        std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
        let l = |i: usize| lim[i].map_or(String::new(), |x| format!("max_per_sec = {x}\n"));
        let pcs: Vec<arbx::config::SendPath> = [
            format!("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP94_KEY\"\ntip_lamports = 1000000\n{}", l(0)),
            format!("name = \"speedlanding-ps\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t\"\ntip_lamports = 1000000\n{}", l(1)),
            format!("name = \"astralane-ps\"\nkind = \"iris\"\nurl = \"http://127.0.0.1:1/?api-key=t&method=sendTransaction\"\ntip_lamports = 1000000\n{}", l(2))].iter().map(|s| toml::from_str(s).unwrap()).collect();
        // (dip113: a lane that only extra tries may take, when its test opened one)
        let mut pcs = pcs;
        // (dip114: read ONCE: another test may open its lane between two looks, and the route then named a lane that was not made)
        let opened = ps116_more::opened();
        for n in opened { pcs.push(toml::from_str(&format!("name = \"{n}\"\nkind = \"0slot\"\nurl = \"http://127.0.0.1:1/?api-key=t\"\ntip_lamports = 1000000\n")).unwrap()); }
        let (paths, _) = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
        let by = |n: &str| paths.list.iter().find(|p| p.name == n).unwrap().clone();
        let tips = paths.list.iter().map(|p| (p.name.clone(), send::known_tip_accounts(p.kind).iter().map(|a| bs58::decode(a).into_vec().unwrap().try_into().unwrap()).collect())).collect();
        let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
        routes.insert("default".into(), TODAY.iter().map(|n| RouteP { path: by(n), fast: None, bucket: send::TokenBucket::new(cfg.path_max_per_sec as f64, (cfg.path_max_per_sec as u32 / 4).max(1)) }).collect());
        if !opened.is_empty() { routes.insert(ps116_more::CLASS.into(), opened.iter().map(|n| RouteP { path: by(n), fast: None, bucket: send::TokenBucket::new(cfg.path_max_per_sec as f64, (cfg.path_max_per_sec as u32 / 4).max(1)) }).collect()); }
        let key = SigningKey::from_bytes(&[0x63; 32]);
        let user = key.verifying_key().to_bytes();
        let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
        let sc = SCfg { cfg: cfg.clone(), user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
        *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
        let (sh, out) = (p.sh.clone(), p.out.clone());
        let (atx, arx) = crossbeam_channel::unbounded::<Att>();
        sh.exited.store(false, Ordering::SeqCst);
        // the RECORD part as the SEND PLAN makes it run: its rules off, its registration on, a usable list
        sh.f47.rec.set_on(&super::super::ps91_rec::Keys::default(), 490_000_000, true);
        sh.f47.rec.list_ok.store(true, Ordering::Relaxed);
        sh.f47.rec.last_ns.store(arbx::fast::mono_ns(), Ordering::Relaxed);
        let th = { let sh = sh.clone(); Some(std::thread::spawn(move || sender(sh, sc, out, atx))) };
        let bk = Book::new(Arc::new(List { m: [(arbx::rectap::head(&R1), 0.01)].into_iter().collect(), made: 1, to_slot: 1 }), &[]);
        Th { p, orx, arx, th, recs: Vec::new(), cfg, book: bk, tips }
    }
    pub fn sh(&self) -> Arc<Shared> { self.p.sh.clone() }
    /// a window of arm `arm` (0 T2, 1 RE-ARM, 2.. a state arm), registered as its own arm code registers it; `pass`: its slots pass stack A
    pub fn win(&mut self, id: u64, arm: u8, slot: u64, pass: bool) -> SWin {
        let now = arbx::fast::mono_ns();
        let mut w = gold::gold_win(id, arm > 0, None, 0);
        w.mint = [(id % 251) as u8 + 1; 32]; w.launch = snipe_build::launch_from_target(w.mint, [0xC1; 32]);
        w.st_ns = now; w.en_slot = slot + 50; w.spend = 490_000_000; w.pace = pl::Pace::with_front(now, 6, SN, Some((6, 12))); w.pos = (slot, 3, 0);
        let sh = self.sh();
        if arm < 2 {
            let ra = arm == 1;
            let v0 = 40 * S;
            let x = W91::test(id, w.mint, WinIn { ra, wh_ok: ra || pass, hist_ok: true }, v0, self.book.ensure(&w.mint, slot), VHist::new(slot.saturating_sub(5), v0 + v0 / 50));
            sh.f47.rec.wins.write().unwrap().insert(id, x);
            if ra && pass { self.rival(&w.mint, slot - 1); }
        } else {
            x90::put(id, x90::XW { arm: arm - 2, drop: 0.12, bd_run: false, rg_run: false });
            if arm as usize - 2 == x90::REC1 {
                let ap = Arc::new(Appr::default());
                for s in slot..slot + 6 { ap.approve(s); }
                sh.f47.rec1.wins.write().unwrap().insert(id, ap);
                sh.f47.rec1.n.store(1, Ordering::Release);
            }
            if arm as usize - 2 == x90::SR1 {
                // `pass`: both halves of BOTH said yes; else SEER alone ("sr1_need": "seer")
                let ap = Arc::new(ApprB::default());
                for s in slot..slot + 6 { ap.approve(&b_no(s, if pass { Cls::Both } else { Cls::Seer })); }
                sh.f47.both.wins.write().unwrap().insert(id, ap);
            }
        }
        w
    }
    pub fn rival(&mut self, m: &Pk, slot: u64) { self.book.add(slot, arbx::rectap::head(&R1), &[*m], 1, Kind::Early); self.sh().f47.rec.last_ns.store(arbx::fast::mono_ns(), Ordering::Relaxed); }
    pub fn push(&self, w: SWin) { self.p.sh.wins.lock().unwrap().push(w); }
    pub fn run(&mut self, ms: u64) { let t = Instant::now(); while t.elapsed() < Duration::from_millis(ms) { self.drain(); std::thread::sleep(Duration::from_millis(1)); } self.drain(); }
    pub fn drain(&mut self) { for o in self.orx.try_iter() { if let POut::Rec(v) = o { self.recs.push(v); } } }
    pub fn tries(&self, w: u64) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == "presend_attempt" && r["w"] == w).cloned().collect() }
    pub fn in_slot(&self, w: u64, s: u64) -> Vec<serde_json::Value> { self.tries(w).into_iter().filter(|r| r["slot"] == s).collect() }
    pub fn ev(&self, k: &str, w: u64) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k && r["w"] == w).cloned().collect() }
    /// one window alone in `slot` until it made `n` tries; -> its first n records
    pub fn alone(&mut self, id: u64, arm: u8, slot: u64, pass: bool, n: usize) -> Vec<serde_json::Value> {
        let w = self.win(id, arm, slot, pass);
        self.sh().slot.store(slot, Ordering::Relaxed);
        let w = SWin { st_ns: arbx::fast::mono_ns(), ..w };
        let w = SWin { pace: pl::Pace::with_front(w.st_ns, 6, SN, Some((6, 12))), ..w };
        self.push(w);
        let t = Instant::now();
        while self.tries(id).len() < n { assert!(t.elapsed() < Duration::from_secs(8), "window {id}: {} tries; skips {:?}", self.tries(id).len(), self.p.sh.skips.lock().unwrap()); self.run(2); }
        self.p.sh.wins.lock().unwrap().retain(|x| x.id != id);
        self.run(3);
        x90::del(id);
        let mut v = self.tries(id); v.truncate(n); v
    }
    /// THE TRANSACTION this try must be, composed without the sender: `price` as the run's only price (no fee tier). -> its signature
    pub fn want(&self, w: &SWin, r: &serde_json::Value, price: u64, tip: Pk) -> String {
        let mut c = self.cfg.clone();
        c.b43.tier = None; c.cu_price = price;
        let g = gold::mirror("x", &c, GuardEnc { disc: 15, op: 5, acct: false }, w, gold::Own::Run, r["client"].as_str().unwrap(), Some((tip, 1_000_000)), r["slot"].as_u64().unwrap(), r["min_out"].as_u64().unwrap(), None, &mut ps43_b::TierCtr::default(), &AtomicU64::new(0));
        assert_eq!((g["cu_limit"].as_u64(), g["cu_price"].as_u64(), g["deadline"].clone(), g["bytes"].clone()), (Some(110_000), Some(price), r["deadline"].clone(), r["bytes"].clone()));
        g["sig"].as_str().unwrap().to_string()
    }
    pub fn end(mut self) {
        self.p.sh.wins.lock().unwrap().clear();
        self.p.sh.stop.store(true, Ordering::SeqCst);
        self.th.take().unwrap().join().unwrap();
        *BLOCKHASH_CACHE.lock().unwrap() = None;
        assert!(self.arx.try_iter().next().is_none(), "dry: nothing registered, nothing sent");
    }
}
pub fn prices(v: &[serde_json::Value]) -> Vec<u64> { v.iter().map(|r| r["cu_price"].as_u64().unwrap()).collect() }

/// what a try IS, without its times: the signature stands for every byte of the transaction
fn what(r: &serde_json::Value) -> serde_json::Value {
    let mut o = r.as_object().unwrap().clone();
    for k in ["t", "build_us", "write_us", "bh_age_ms", "sp1", "rec", "tag"] { o.remove(k); }
    o.into()
}

/// A PLAN EQUAL TO TODAY'S SETTINGS SENDS THE SAME TRANSACTIONS: per arm and leader client the first 8 tries without a plan, with the plan at
/// log, and with the plan LIVE are the same records (signature = every byte, lane, tip account, price, limit, deadline)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip94_sp1_equal_plan_same_transactions() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // (a PsLive built by another test clears the state arms' global window list)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 700_000;
    book(Z);
    let l = serde_json::to_string(&TODAY).unwrap();
    // today, written out: every lane, every price (Agave has the tier's price, the other unknown kinds 1,000: "default" keeps today's price);
    // the number of tries stays today's pace (12 a slot in the first 6 slots, then 6)
    let arm = |w: &str| format!(r#"{{"when": "{w}", "bam": {{"prices": [{{"cu_price": 50000, "n": 1}}], "lanes": {l}}}, "harmonic": {{"prices": [{{"cu_price": 50000, "n": 6}}], "lanes": {l}}}, "jito": {{"prices": [{{"cu_price": 1000, "n": 1}}], "lanes": {l}}},
        "firedancer": {{"prices": [{{"cu_price": 50000, "n": 1}}]}}, "default": {{"lanes": {l}}}}}"#);
    let same = plan(&format!(r#"{{"name": "same", "arms": {{"t2": {}, "ra": {}, "rec1": {}, "sr1": {}, "bn1": {}}}}}"#, arm("pass"), arm("pass"), arm("pass"), arm("pass"), arm("all")));
    let mut runs: Vec<Vec<serde_json::Value>> = Vec::new();
    for st in [None, Some(state(false, Ab::Off, &same, None)), Some(state(true, Ab::Off, &same, None))] {
        let mut t = Th::new(cfg_of(&["--presend-live-max-per-sec", "1000", "--presend-live-path-max-per-sec", "1000"]), [None; 3]).await;
        let live = st.as_ref().is_some_and(|s| s.live);
        put(&t.p.sh, st);
        let mut out = Vec::new();
        for (a, arm) in [0u8, 1, 2, 2 + x90::REC1 as u8, 2 + x90::SR1 as u8].into_iter().enumerate() {
            for c in 0..CLIENTS.len() {
                let id = 9_400_000 + (a * 10 + c) as u64;
                let v = t.alone(id, arm, at(Z, c, 5 + a as u64), true, 8);
                assert!(v.iter().all(|r| r["client"] == CLIENTS[c] && r["dry"] == true));
                // (the unknown leader has no cell: today's sending, said on the record)
                if live { assert!(v.iter().all(|r| r["sp1"]["on"] == (c != 6) && (c != 6 || r["sp1"]["why"] == "no_leader")), "arm {arm} {}: {}", CLIENTS[c], v[0]); }
                out.extend(v.iter().map(what));
            }
        }
        t.end();
        runs.push(out);
    }
    assert_eq!(runs[0].len(), 5 * 7 * 8);
    for k in [1, 2] { for (a, b) in runs[0].iter().zip(&runs[k]) { assert_eq!(a, b, "run {k}"); } }
    let p: std::collections::BTreeSet<(String, u64)> = runs[0].iter().map(|r| (r["client"].as_str().unwrap().into(), r["cu_price"].as_u64().unwrap())).collect();
    assert_eq!(p.iter().map(|x| x.1).collect::<Vec<_>>(), vec![1_000, 50_000, 50_000, 50_000, 50_000, 1_000, 1_000], "{p:?}");
    lat::test_book(0, None);
}

/// THE RECIPE'S TRANSACTIONS, one by one: BAM 14 tries, the dear ones at places 1, 5, 8, 12, the lanes in the list's order; each try = the
/// transaction composed independently with that one price: NOTHING but the CU price differs from today's
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip94_sp1_recipe_exact_transactions() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // (a PsLive built by another test clears the state arms' global window list)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 710_000;
    book(Z);
    let d = plan(DENSE);
    let mut t = Th::new(cfg_of(&[]), [None; 3]).await;
    put(&t.p.sh, Some(state(true, Ab::Off, &d, None)));
    let mut used: FxHashMap<String, usize> = FxHashMap::default();
    let lanes: Vec<String> = d.arm("t2").unwrap().cells[0].as_ref().unwrap().lanes.clone().unwrap();
    for (id, arm, c, want) in [(9_410_001u64, 0u8, 0usize, vec![50_000u64, 420_000, 50_000, 50_000, 50_000, 420_000, 50_000, 50_000, 420_000, 50_000, 50_000, 50_000, 420_000, 50_000]),
        (9_410_002, 1, 0, vec![50_000, 420_000, 50_000, 50_000, 50_000, 420_000]), (9_410_003, 0, 1, vec![50_000; 14]), (9_410_004, 1, 2, vec![1_000; 14]), (9_410_005, 2, 0, vec![420_000; 14]), (9_410_006, 2 + x90::REC1 as u8, 0, vec![50_000, 420_000, 50_000]), (9_410_007, 2 + x90::SR1 as u8, 0, vec![50_000, 420_000, 50_000])] {
        let slot = at(Z, c, 10 + arm as u64);
        let w0 = { let w = t.win(id, arm, slot, true); x90::del(id); w };
        let v = t.alone(id, arm, slot, true, want.len());
        assert_eq!(prices(&v), want, "arm {arm} {}", CLIENTS[c]);
        for (i, r) in v.iter().enumerate() {
            let lane = r["path"].as_str().unwrap().to_string();
            // the lane: the plan's list (T2 on BAM) / today's route, both turned by window id + try number as today's
            let k = r["n"].as_u64().unwrap() as usize + id as usize;
            let list: Vec<&str> = if arm == 0 && c == 0 { lanes.iter().map(|s| s.as_str()).collect() } else { TODAY.to_vec() };
            assert_eq!(lane, list[k % list.len()], "try {i}");
            let u = used.entry(lane.clone()).or_default();
            let tip = t.tips[&lane][*u % t.tips[&lane].len()];
            *u += 1;
            assert_eq!(r["sig"].as_str().unwrap(), t.want(&w0, r, want[i], tip), "arm {arm} try {i}: {r}");
            assert_eq!((r["sp1"]["i"].as_u64(), r["sp1"]["price"].as_u64(), r["sp1"]["grp"].as_str(), r["sp1"]["price0"].as_u64()), (Some(i as u64), Some(want[i]), Some("plan"), Some(if c == 2 { 1_000 } else { 50_000 })));
            assert_eq!((r["cu"].as_u64(), r["spend"].as_u64(), r["tip"].as_u64()), (Some(110_000), Some(490_000_000), Some(1_000_000)));
        }
        // the tries stand evenly: 14 a slot = one every 28.6 ms
        let ts: Vec<u64> = v.iter().map(|r| r["t"].as_u64().unwrap()).collect();
        let (g, plan) = ((ts[ts.len() - 1] - ts[0]) as f64 / 1e6, (ts.len() - 1) as f64 * 400.0 / 14.0);
        assert!((g - plan).abs() < 12.0, "{} tries in {g:.1} ms, the plan's {plan:.1} (a busy machine moves single tries by some ms; dip94_sp1_clock has the exact clock)", ts.len());
        let s = t.ev("sp1_slot", id);
        assert_eq!((s.len(), s[0]["on"].as_bool(), s[0]["tries"].as_u64()), (1, Some(true), Some(14)));
        if arm == 0 && c == 0 {
            assert_eq!((s[0]["prices"].clone(), s[0]["fee"].as_u64(), s[0]["fee_today"].as_u64(), s[0]["extra"].as_i64()), (serde_json::json!([[50000, 10], [420000, 4]]), Some(309_800), Some(126_000), Some(183_800)), "{}", s[0]);
            assert_eq!(s[0]["lanes"], serde_json::json!({"flashblock-ps": 9, "speedlanding-ps": 4, "astralane-ps": 1}));
        }
    }
    t.end();
    lat::test_book(0, None);
}

/// WHO GETS THE PLAN: only slots that pass; every other falls back to today's sending, with the reason
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip94_sp1_pass_and_fall_backs() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // (a PsLive built by another test clears the state arms' global window list)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 720_000;
    book(Z);
    let d = plan(DENSE);
    let mut t = Th::new(cfg_of(&["--presend-live-max-per-sec", "1000", "--presend-live-path-max-per-sec", "1000"]), [None; 3]).await;
    let sh = t.sh();
    put(&sh, Some(state(true, Ab::Off, &d, None)));
    let today = |v: &[serde_json::Value], why: &str| assert!(v.iter().all(|r| r["sp1"]["on"] == false && r["sp1"]["grp"] == "out" && r["sp1"]["why"] == why && r["cu_price"] == r["sp1"]["price0"]), "{why}: {}", v[0]);
    // a T2 whale that is new / an RA slot with no listed rival
    today(&t.alone(9_420_001, 0, at(Z, 0, 1), false, 4), "no_pass");
    today(&t.alone(9_420_002, 1, at(Z, 0, 2), false, 4), "no_pass");
    // no usable list: the RA slot is not judged (T2's verdict does not need the list)
    sh.f47.rec.list_ok.store(false, Ordering::Relaxed);
    today(&t.alone(9_420_003, 1, at(Z, 0, 3), true, 4), "no_record");
    assert_eq!(prices(&t.alone(9_420_004, 0, at(Z, 0, 4), true, 2)), vec![50_000, 420_000]);
    sh.f47.rec.list_ok.store(true, Ordering::Relaxed);
    // a leader type without a cell (plain Firedancer, Agave) / an unknown leader
    today(&t.alone(9_420_005, 0, at(Z, 3, 5), true, 3), "no_cell");
    today(&t.alone(9_420_006, 0, at(Z, 4, 6), true, 3), "no_cell");
    today(&t.alone(9_420_007, 0, at(Z, 6, 7), true, 3), "no_leader");
    // BOTH's arm in a slot that only ONE half said yes to ("sr1_need": "seer"): sent, but as today
    today(&t.alone(9_420_013, 2 + x90::SR1 as u8, at(Z, 0, 13), false, 4), "no_pass");
    // an arm the plan does not name; a window that was armed before the key (never registered): no field at all
    put(&sh, Some(state(true, Ab::Off, &plan(r#"{"name": "t2only", "arms": {"t2": {"bam": {"tries": 14}}}}"#), None)));
    today(&t.alone(9_420_008, 2 + x90::SR1 as u8, at(Z, 0, 8), true, 3), "no_arm");
    put(&sh, Some(state(true, Ab::Off, &d, None)));
    let mut w = t.win(9_420_009, 0, at(Z, 0, 9), true);
    sh.f47.rec.wins.write().unwrap().remove(&9_420_009);
    sh.slot.store(at(Z, 0, 9), Ordering::Relaxed);
    w.st_ns = arbx::fast::mono_ns();
    t.push(w);
    t.run(120);
    let v = t.tries(9_420_009);
    assert!(v.len() >= 3 && v.iter().all(|r| r.get("sp1").is_none() && r["cu_price"] == 50_000), "{v:?}");
    sh.wins.lock().unwrap().clear();
    // RECON: a slot it did not approve is not sent at all (its own gate), as before
    let w = t.win(9_420_010, 2 + x90::REC1 as u8, at(Z, 0, 10), true);
    sh.f47.rec1.wins.read().unwrap()[&9_420_010].close();
    t.push(w);
    t.run(100);
    assert!(t.tries(9_420_010).is_empty());
    sh.wins.lock().unwrap().clear();
    x90::del(9_420_010);
    // BOTH's window that has ended: not sent (dip93's own gate), whatever the plan says
    let w = t.win(9_420_014, 2 + x90::SR1 as u8, at(Z, 0, 14), true);
    sh.f47.both.wins.read().unwrap()[&9_420_014].close();
    sh.slot.store(at(Z, 0, 14), Ordering::Relaxed);
    t.push(w);
    t.run(100);
    assert!(t.tries(9_420_014).is_empty());
    sh.wins.lock().unwrap().clear();
    x90::del(9_420_014);
    // A RIVAL'S TRY THAT ARRIVES WHILE THE SLOT RUNS: today's tries until then, the plan's from the next try on, and it stays the plan's
    let slot = at(Z, 0, 20);
    sh.slot.store(slot, Ordering::Relaxed);
    let mut w = t.win(9_420_011, 1, slot, false);
    let m = w.mint;
    w.st_ns = arbx::fast::mono_ns(); w.pace = pl::Pace::with_front(w.st_ns, 6, SN, Some((6, 12)));
    t.push(w);
    t.run(110);
    t.rival(&m, slot - 1);
    t.run(200);
    sh.f47.rec.list_ok.store(false, Ordering::Relaxed);
    t.run(60);
    sh.f47.rec.list_ok.store(true, Ordering::Relaxed);
    let v = t.in_slot(9_420_011, slot);
    let on: Vec<bool> = v.iter().map(|r| r["sp1"]["on"] == true).collect();
    let k = on.iter().position(|x| *x).unwrap();
    assert!(k >= 2 && on[k..].iter().all(|x| *x) && v[..k].iter().all(|r| r["cu_price"] == 50_000 && r["sp1"]["why"] == "no_pass") && v[k..].iter().any(|r| r["cu_price"] == 420_000), "{on:?}");
    assert_eq!(v.iter().map(|r| r["sp1"]["i"].as_u64().unwrap()).collect::<Vec<_>>(), (0..v.len() as u64).collect::<Vec<_>>(), "the place in the slot runs on");
    sh.wins.lock().unwrap().clear();
    // THE PLAN IS TAKEN AWAY in the middle of a slot (back to log): the next try is today's; off: no field
    let slot = at(Z, 0, 30);
    sh.slot.store(slot, Ordering::Relaxed);
    let w = t.win(9_420_012, 0, slot, true);
    t.push(w);
    t.run(120);
    put(&sh, Some(state(false, Ab::Off, &d, None)));
    t.run(3);
    let n = t.tries(9_420_012).len();
    t.run(120);
    let v = t.tries(9_420_012);
    assert!(n >= 3 && v.len() > n + 1 && v[..n - 1].iter().all(|r| r["sp1"]["on"] == true) && v[n + 1..].iter().all(|r| r["sp1"]["grp"] == "today" && r["cu_price"] == 50_000), "{v:?}");
    put(&sh, None);
    t.run(3);
    let n = t.tries(9_420_012).len();
    t.run(100);
    let v = t.tries(9_420_012);
    assert!(v.len() > n + 1 && v[n + 1..].iter().all(|r| r.get("sp1").is_none()));
    t.end();
    lat::test_book(0, None);
}

/// THE LIVE TEST'S SPLIT: "odd": odd windows by the plan, even ones as today and marked as its control; "ab": odd = plan A, even = plan B; every
/// record says which plan; without a plan B the even ones are sent as today
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip94_sp1_odd_even_and_two_plans() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // (a PsLive built by another test clears the state arms' global window list)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 730_000;
    book(Z);
    // the ladder alone (today's pace), and more tries at one price: the two halves of the recipe, each a plan of its own
    let a = plan(r#"{"name": "ladder", "arms": {"t2": {"bam": {"prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}]}}}}"#);
    let b = plan(r#"{"name": "14tries", "arms": {"t2": {"bam": {"tries": 14, "lanes": ["speedlanding-ps", "astralane-ps"]}}}}"#);
    let mut t = Th::new(cfg_of(&["--presend-live-max-per-sec", "1000", "--presend-live-path-max-per-sec", "1000"]), [None; 3]).await;
    let sh = t.sh();
    let st = state(true, Ab::Odd, &a, None);
    let (ta, tb) = (st.plans[0].as_ref().unwrap().1, state(true, Ab::Two, &a, Some(&b)).plans[1].as_ref().unwrap().1);
    assert!(ta.starts_with("ladder@") && tb.starts_with("14tries@"));
    put(&sh, Some(st));
    let o = t.alone(9_430_001, 0, at(Z, 0, 1), true, 6);
    let e = t.alone(9_430_002, 0, at(Z, 0, 2), true, 6);
    assert_eq!((prices(&o), prices(&e)), (vec![50_000, 420_000, 50_000, 50_000, 50_000, 420_000], vec![50_000; 6]));
    assert!(o.iter().all(|r| r["sp1"]["ab"] == "odd" && r["sp1"]["grp"] == "plan" && r["sp1"]["plan"] == ta) && e.iter().all(|r| r["sp1"]["ab"] == "even" && r["sp1"]["grp"] == "today" && r["sp1"]["on"] == false && r["sp1"]["plan"] == ta));
    // the control's slot record says what the plan would have cost there
    let s = t.ev("sp1_slot", 9_430_002).pop().unwrap();
    assert_eq!((s["on"].as_bool(), s["ab"].as_str(), s["tries"].as_u64(), s["extra"].as_i64()), (Some(false), Some("even"), Some(12), Some(3 * 40_700)), "{s}");
    put(&sh, Some(state(true, Ab::Two, &a, Some(&b))));
    let o = t.alone(9_430_003, 0, at(Z, 0, 3), true, 6);
    let e = t.alone(9_430_004, 0, at(Z, 0, 4), true, 10);
    assert_eq!((prices(&o)[1], prices(&e)), (420_000, vec![50_000; 10]));
    assert!(o.iter().all(|r| r["sp1"]["plan"] == ta && r["sp1"]["on"] == true) && e.iter().all(|r| r["sp1"]["plan"] == tb && r["sp1"]["on"] == true && r["sp1"]["ab"] == "even" && r["path"] != "flashblock-ps"));
    let ts = |v: &[serde_json::Value]| (v[v.len() - 1]["t"].as_u64().unwrap() - v[0]["t"].as_u64().unwrap()) as f64 / 1e6 / (v.len() - 1) as f64;
    assert!((ts(&o) - 33.3).abs() < 1.5 && (ts(&e) - 28.6).abs() < 1.5, "the ladder alone keeps today's 12 a slot, plan B sends 14: {:.1} {:.1}", ts(&o), ts(&e));
    // no plan B: even windows are sent as today
    put(&sh, Some(state(true, Ab::Two, &a, None)));
    let e = t.alone(9_430_006, 0, at(Z, 0, 6), true, 3);
    assert!(e.iter().all(|r| r["sp1"]["on"] == false && r["sp1"]["grp"] == "today"));
    t.end();
    lat::test_book(0, None);
}

/// LANES: a full lane falls through to the next one of the plan's list at once; every lane full: not sent, never waited for; "lanes_off" holds
/// for the plan's lanes; all of a list off: today's route. FIRST SLOTS: the dear steps stop after N slots
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip94_sp1_lanes_caps_and_first_slots() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // (a PsLive built by another test clears the state arms' global window list)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 740_000;
    book(Z);
    let c = |l: &str, x: &str| plan(&format!(r#"{{"name": "l", "arms": {{"t2": {{{x} "bam": {{"tries": 20, "prices": [{{"cu_price": 60000, "n": 10}}, {{"cu_price": 300000, "n": 10}}], "lanes": {l}}}}}}}}}"#));
    // speedlanding-ps 3 a second, astralane-ps 2 a second, flashblock-ps without a limit
    let mut t = Th::new(cfg_of(&[]), [None, Some(3), Some(2)]).await;
    let sh = t.sh();
    put(&sh, Some(state(true, Ab::Off, &c(r#"["speedlanding-ps", "astralane-ps", "flashblock-ps"]"#, ""), None)));
    let slot = at(Z, 0, 1);
    sh.slot.store(slot, Ordering::Relaxed);
    let w = t.win(9_440_001, 0, slot, true);
    let t0 = arbx::feeds::clock::now_ns();
    t.push(SWin { st_ns: arbx::fast::mono_ns(), ..w });
    t.run(380);
    let v = t.tries(9_440_001);
    let n = |l: &str| v.iter().filter(|r| r["path"] == l).count();
    assert!(v.len() >= 18 && n("speedlanding-ps") <= 5 && n("speedlanding-ps") >= 3 && n("astralane-ps") <= 4 && n("astralane-ps") >= 2 && n("flashblock-ps") >= 10, "{} {} {}", n("speedlanding-ps"), n("astralane-ps"), n("flashblock-ps"));
    // the moved tries say which lane they were planned for, and none came late: one try every 20 ms from the start
    assert!(v.iter().any(|r| r["path"] == "flashblock-ps" && r["path_orig"] == "speedlanding-ps"));
    for (i, r) in v.iter().enumerate() { let d = (r["t"].as_u64().unwrap() - t0) as f64 / 1e6; assert!((d - 20.0 * i as f64).abs() < 12.0, "try {i} at {d:.1} ms"); }
    sh.wins.lock().unwrap().clear();
    // only the two limited lanes: nothing goes to another lane than the plan's, the rest is not sent
    put(&sh, Some(state(true, Ab::Off, &c(r#"["speedlanding-ps", "astralane-ps"]"#, ""), None)));
    let slot = at(Z, 0, 2);
    sh.slot.store(slot, Ordering::Relaxed);
    let w = t.win(9_440_002, 0, slot, true);
    t.push(w);
    t.run(380);
    let v = t.tries(9_440_002);
    assert!(v.len() <= 8 && v.iter().all(|r| r["path"] != "flashblock-ps"), "{}", v.len());
    assert!(sh.skips.lock().unwrap().get("rate_path_config").copied().unwrap_or(0) > 5, "{:?}", sh.skips.lock().unwrap());
    sh.wins.lock().unwrap().clear();
    // lanes_off: both of the list's lanes off -> today's route without them = flashblock-ps
    let nm = ps62g::names_of(&ps62g::routes_of(&t.cfg.routes));
    sh.f47.lanes_off.store(ps62g::bit(&nm, "speedlanding-ps") | ps62g::bit(&nm, "astralane-ps"), Ordering::Release);
    let v = t.alone(9_440_003, 0, at(Z, 0, 3), true, 8);
    assert!(v.iter().all(|r| r["path"] == "flashblock-ps" && r["sp1"]["on"] == true) && prices(&v)[..2] == [60_000, 300_000], "the lanes fall back, the price steps stay");
    sh.f47.lanes_off.store(0, Ordering::Release);
    // first_slots 1: the dear step only in the window's first slot (its time), then every try at the cell's lowest price; the number stays
    put(&sh, Some(state(true, Ab::Off, &c(r#"["flashblock-ps"]"#, r#""first_slots": 1,"#), None)));
    let slot = at(Z, 0, 4);
    sh.slot.store(slot, Ordering::Relaxed);
    let w = t.win(9_440_004, 0, slot, true);
    t.push(SWin { st_ns: arbx::fast::mono_ns(), pace: pl::Pace::with_front(arbx::fast::mono_ns(), 6, SN, Some((6, 12))), ..w });
    t.run(398);
    sh.slot.store(slot + 1, Ordering::Relaxed);
    t.run(300);
    let (a, b) = (t.in_slot(9_440_004, slot), t.in_slot(9_440_004, slot + 1));
    assert!(a.len() >= 18 && a.len() <= 20 && prices(&a).iter().filter(|p| **p == 300_000).count() >= 9 && a.iter().all(|r| r["sp1"].get("late").is_none()), "{:?}", prices(&a));
    assert!(b.len() >= 12 && b[1..].iter().all(|r| r["cu_price"] == 60_000 && r["sp1"]["late"] == true), "{:?}", prices(&b));
    let s = t.ev("sp1_slot", 9_440_004);
    assert_eq!((s.len(), s[0]["dear"].as_bool(), s[0]["prices"].clone()), (2, Some(true), serde_json::json!([[60000, 10], [300000, 10]])));
    t.end();
    lat::test_book(0, None);
}

// ---------------------------------------------------------------------------------------------------------------- the clock, without a thread
/// A RECON window reaches the sender a few us BEFORE its approvals are registered (ps92_rec1): a pass in that gap must not decide for the
/// window's whole life
#[test]
fn dip94_sp1_late_approvals() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 760_000;
    book(Z);
    let (p, _a, _o) = PsLive::for_test(cfg_of(&[]), [0x5A; 32]);
    let sh = p.sh.clone();
    put(&sh, Some(state(true, Ab::Off, &plan(r#"{"name": "c", "arms": {"rec1": {"bam": {"tries": 14}}, "sr1": {"bam": {"tries": 14}}}}"#), None)));
    let (mut s, mut lanes) = (Snd94::default(), Lanes::new());
    assert!(s.sync(&sh, &FxHashMap::default(), &[], 40, &mut lanes));
    let id = 9_401u64;
    x90::put(id, x90::XW { arm: x90::REC1 as u8, drop: 0.12, bd_run: false, rg_run: false });
    let w = gold::gold_win(id, true, None, 0);
    let mut see = |slot: u64| s.decide(&sh, &w, slot, 1).map(|d| (d.would, d.on, d.why));
    assert_eq!(see(Z), Some((false, false, "no_pass")), "not registered yet: as today");
    let ap = Arc::new(Appr::default());
    sh.f47.rec1.wins.write().unwrap().insert(id, ap.clone());
    assert_eq!(see(Z), Some((false, false, "no_pass")), "registered, no slot approved");
    ap.approve(Z);
    assert_eq!(see(Z), Some((true, true, "")), "the same slot, approved");
    assert_eq!(see(Z + 1), Some((false, false, "no_pass")), "the next slot is its own question");
    ap.approve(Z + 1);
    assert_eq!(see(Z + 1), Some((true, true, "")));
    x90::del(id);
    // BOTH's window: the same gap; and a slot only one half said yes to never passes
    let id = 9_402u64;
    x90::put(id, x90::XW { arm: x90::SR1 as u8, drop: 0.12, bd_run: false, rg_run: false });
    let w = gold::gold_win(id, true, None, 0);
    let mut see = |slot: u64| s.decide(&sh, &w, slot, 1).map(|d| (d.would, d.on, d.why));
    assert_eq!(see(Z), Some((false, false, "no_pass")), "not registered yet");
    let ap = Arc::new(ApprB::default());
    sh.f47.both.wins.write().unwrap().insert(id, ap.clone());
    assert_eq!(see(Z), Some((false, false, "no_pass")), "registered, no slot approved");
    ap.approve(&b_no(Z, Cls::Both));
    assert_eq!(see(Z), Some((true, true, "")));
    for (k, c) in [Cls::Seer, Cls::Rec].into_iter().enumerate() { let s1 = Z + 1 + k as u64; ap.approve(&b_no(s1, c)); assert_eq!(see(s1), Some((false, false, "no_pass")), "{c:?} alone"); }
    ap.approve(&b_no(Z + 3, Cls::Both)); ap.close();
    assert_eq!(see(Z + 3), Some((false, false, "no_pass")), "the window has ended");
    x90::del(id);
}

/// EVERY DUE TIME: a window the plan does not send = Pace::due to the nanosecond; a plan with today's number = the same times; 14 a slot = 14;
/// a slot that never ends: 20 tries, not one more
#[test]
fn dip94_sp1_clock() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // (a PsLive built by another test clears the state arms' global window list)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 750_000;
    book(Z);
    let (p, _a, _o) = PsLive::for_test(cfg_of(&[]), [0x5A; 32]);
    let sh = p.sh.clone();
    let mut bk = Book::new(Arc::new(List::default()), &[]);
    let mut reg = |id: u64| { sh.f47.rec.wins.write().unwrap().insert(id, W91::test(id, [1; 32], WinIn { ra: false, wh_ok: true, hist_ok: true }, S, bk.ensure(&[1; 32], Z), VHist::new(Z, S))); };
    let st0 = 1_000_000_007u64;
    // `len`: a slot's real length; -> the due times by slot, counted as the sender counts them
    let mut run = |id: u64, pl_: Option<State>, k: u64, front: Option<(u64, u64)>, slots: u64, len: u64| -> Vec<Vec<u64>> {
        reg(id);
        put(&sh, pl_);
        let (mut s, mut lanes) = (Snd94::default(), Lanes::new());
        let on = s.sync(&sh, &FxHashMap::default(), &[], 40, &mut lanes);
        let mut w = gold::gold_win(id, false, None, 0);
        w.st_ns = st0; w.pace = pl::Pace::with_front(st0, k, SN, front);
        let mut out = vec![Vec::new(); slots as usize];
        let mut now = st0;
        while now < st0 + slots * len {
            let sl = (now - st0) / len;
            let due = if on { s.due(&sh, &mut w, Z + sl, now) } else { w.pace.due(now) };
            if due { w.n += 1; out[sl as usize].push(now); if on { s.sign(&w, Z + sl, now, 50_000, 110_000); } }
            now += 500_000;
        }
        out
    };
    let pj = |c: &str| plan(&format!(r#"{{"name": "c", "arms": {{"t2": {{"bam": {c}}}}}}}"#));
    let live = |c: &str| Some(state(true, Ab::Off, &pj(c), None));
    let f = Some((6, 12));
    let base = run(1, None, 6, f, 20, SN);
    assert_eq!((base[0].len(), base[10].len()), (12, 6));
    // log; live without a number; an arm without a cell for this leader: the same times
    assert_eq!(run(3, Some(state(false, Ab::Off, &plan(DENSE), None)), 6, f, 20, SN), base);
    assert_eq!(run(5, live(r#"{"prices": [{"cu_price": 420000, "n": 1}]}"#), 6, f, 20, SN), base);
    assert_eq!(run(7, Some(state(true, Ab::Off, &plan(r#"{"name": "h", "arms": {"t2": {"harmonic": {"tries": 14}}}}"#), None)), 6, f, 20, SN), base);
    assert_eq!(run(8, Some(state(true, Ab::Odd, &plan(DENSE), None)), 6, f, 20, SN), base, "the control windows' clock");
    // the number written out, equal to today's: the same times
    assert_eq!(run(9, live(r#"{"tries": 12}"#), 12, None, 20, SN), run(11, None, 12, None, 20, SN));
    assert_eq!(run(13, live(r#"{"tries": 6}"#), 6, None, 20, SN), run(15, None, 6, None, 20, SN));
    // 14 a slot in every slot, one every 28.6 ms
    let v = run(17, live(r#"{"tries": 14}"#), 6, f, 20, SN);
    assert!(v.iter().all(|x| (13..=15).contains(&x.len())) && v.iter().map(|x| x.len()).sum::<usize>() == 280, "{:?}", v.iter().map(|x| x.len()).collect::<Vec<_>>());
    let all: Vec<u64> = v.concat();
    assert!(all.windows(2).all(|g| (27_500_000..=29_600_000).contains(&(g[1] - g[0]))));
    // fewer than today's
    assert_eq!(run(19, live(r#"{"tries": 2}"#), 6, f, 10, SN).iter().map(|x| x.len()).sum::<usize>(), 20);
    // a slot 4 times as long as the clock says: at most 20 tries in it; the next slot starts at once, without a burst
    let v = run(21, live(r#"{"tries": 14}"#), 6, f, 3, 4 * SN);
    assert_eq!(v.iter().map(|x| x.len()).collect::<Vec<_>>(), vec![20, 20, 20]);
    assert!(v[1][0] - (st0 + 4 * SN) <= 500_000 && v[1].windows(2).all(|g| g[1] - g[0] >= 27_500_000), "{:?}", &v[1][..4]);
    lat::test_book(0, None);
}

// ---------------------------------------------------------------------------------------------------------------- the main loop
pub struct Ctx { pub p: PsLive, pub atx: crossbeam_channel::Sender<Att>, pub orx: crossbeam_channel::Receiver<POut>, pub recs: Vec<serde_json::Value>, pub lines: Vec<String>, pub seq: u64, pub dir: std::path::PathBuf }
impl Ctx {
    pub fn new(tag: &str, extra: &[&str]) -> Ctx {
        let (p, atx, orx) = PsLive::for_test(cfg_of(extra), [0x5A; 32]);
        let dir = std::env::temp_dir().join(format!("dip94_{}_{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new(), seq: 0, dir };
        c.drain();
        c.recs.clear(); c.lines.clear(); // the constructor's own start records
        c
    }
    /// writes a plan file; -> the keys for it
    pub fn file(&self, name: &str, j: &str, b: bool) -> String {
        let f = self.dir.join(name);
        std::fs::write(&f, j).unwrap();
        let k = if b { ("sp1_plan_b", "sp1_plan_b_sha256") } else { ("sp1_plan", "sp1_plan_sha256") };
        format!("\"{}\": \"{}\", \"{}\": \"{}\"", k.0, f.display(), k.1, sp::sha256_hex(j.as_bytes()))
    }
    pub fn keys(&mut self, j: &str) {
        self.p.sp1_apply(ctl_parse(format!("{{{j}}}").as_bytes()), "t");
        // the loader threads
        let t = Instant::now();
        while self.p.bh90.sp1.f.iter().any(|f| f.loading) { self.p.sp1_tick(); std::thread::sleep(Duration::from_millis(1)); assert!(t.elapsed() < Duration::from_secs(5)); }
        self.drain();
    }
    pub fn drain(&mut self) { for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    pub fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    pub fn g(&self) -> &Sp1 { &self.p.bh90.sp1 }
    pub fn st(&self) -> Option<(bool, Ab, Vec<&'static str>)> { self.p.sh.f47.sp1.st.lock().unwrap().as_ref().map(|s| (s.live, s.ab, s.plans.iter().flatten().map(|p| p.1).collect())) }
    /// one registered try with its note, as the sender hands them over (note first). -> its signature
    pub fn tri(&mut self, t: T94) -> [u8; 64] {
        self.seq += 1;
        let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&self.seq.to_be_bytes()); sg[8] = 0x94; sg[9] = 0xA9;
        self.p.sh.f47.sp1.tx.send(t).unwrap();
        ps43_b::tier_fee_note(&sg, psfeeab::fail_fee(110_000, t.price));
        self.atx.send(Att { sp: None, w: t.w, n: t.n, mint: [0x33; 32], sig: sg, tag: pl::PS_TAG | (0xD94A << 32) | self.seq, path: "flashblock-ps".into(), client: "AgaveBam".into(), slot: t.slot, deadline: t.slot + 1,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (t.slot, 0, 0), t_send: t.slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
            tip: 1_000_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        sg
    }
    /// the try lands failed in `slot` at `idx`
    pub fn fails(&mut self, sig: [u8; 64], slot: u64, idx: u64) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: false, trades: vec![], creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(false), tx: arbx::tx::Tx { sig, keys: vec![[0x5A; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x)) };
        self.p.on_arrival(&a, slot);
        self.drain();
    }
}
impl Drop for Ctx { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
pub fn t94(w: u64, n: u32, slot: u64, grp: u8, plan: &'static str, price: u64, share: u64) -> T94 { T94 { w, n, slot, arm: 0, lt: 0, grp, plan, ab: 1, late: false, i: n - 1, first: n == 1, price, price0: 50_000, share, est: 0, why: "", x: Default::default() } }

#[test]
fn dip94_sp1_ctl_parse() {
    let sha = "a".repeat(64);
    let c = ctl_parse(format!(r#"{{"sp1": "log", "sp1_plan": "/x/p.json", "sp1_plan_sha256": "{sha}", "sp1_ab": "ab", "sp1_plan_b": "/x/q.json", "sp1_plan_b_sha256": "{sha}", "sp1_fee_cap": 0.3, "sp1_dump_pct": 8.5, "sp1_near_slots": 0.04, "sp1_max_tries": 20, "other": 1}}"#).as_bytes()).unwrap();
    assert!(c.any && c.errs.is_empty() && c.vals.iter().all(|v| matches!(v.1, Kv::Val(_)) != v.0.starts_with("tip_"))); // (dip96's own keys: absent)
    let c = ctl_parse(br#"{"other": 1}"#).unwrap();
    assert!(!c.any && c.vals.iter().all(|v| matches!(v.1, Kv::Absent)));
    for (k, v) in [("sp1", "\"on\""), ("sp1", "1"), ("sp1_plan", "\"\""), ("sp1_plan", "3"), ("sp1_plan_sha256", "\"abc\""), ("sp1_plan_sha256", &format!("\"{}\"", "g".repeat(64))), ("sp1_ab", "\"even\""), ("sp1_ab", "true"), ("sp1_fee_cap", "0"), ("sp1_fee_cap", "11"), ("sp1_fee_cap", "\"0.3\""),
        ("sp1_dump_pct", "0.5"), ("sp1_near_slots", "2"), ("sp1_fee", "0.1"), ("sp1_mode", "\"live\""), ("send_plan", "\"live\"")] {
        let c = ctl_parse(format!("{{\"{k}\": {v}}}").as_bytes()).unwrap();
        assert_eq!((c.any, c.errs.len(), c.errs[0].0.as_str()), (true, 1, k), "{k}: {v}");
    }
    assert!(ctl_parse(b"[1]").is_err() && ctl_parse(b"{").is_err());
    assert_eq!((Ab::Off.of(4), Ab::Off.of(5), Ab::Odd.of(4), Ab::Odd.of(5), Ab::Two.of(4), Ab::Two.of(5)), ((0, true), (0, true), (0, false), (0, true), (1, true), (0, true)));
    assert_eq!((arms()[0].name, arms()[1].name, arms().iter().map(|a| a.pass).collect::<Vec<_>>()), ("t2", "ra", vec![true, true, false, true, true, false, false, false]), "bn1 has no slot rule of its own; sr1 (dip93) and rec1 do; sl1 (dip102), sl2 (dip111) and sw1 (dip112) neither: their picks are their slots");
}

/// the hold, the files, the refusals, what the RECORD part must run
#[test]
fn dip94_sp1_keys_files_and_holds() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("keys", &[]);
    // no key: nothing at all
    c.keys("\"dip_x\": 1");
    assert!(!c.g().used && c.recs.is_empty() && c.lines.is_empty() && !c.p.bh90.rec.on && c.st().is_none(), "{} {:?} {:?} {} {:?}", c.g().used, c.recs, c.lines, c.p.bh90.rec.on, c.st());
    // "off" with a plan: nothing
    let fa = c.file("a.json", DENSE, false);
    c.keys(&format!("\"sp1\": \"off\", {fa}"));
    assert!(!c.g().used && c.recs.is_empty() && c.g().f[0].plan.is_none());
    // a live at the FIRST read of a run is held at log; the RECORD part registers windows, its rules stay off
    let mut c = Ctx::new("keys2", &[]);
    let fa = c.file("a.json", DENSE, false);
    c.keys(&format!("\"sp1\": \"live\", {fa}"));
    let tag = c.g().f[0].tag;
    assert!(tag.starts_with("dense@") && c.g().held);
    assert_eq!(c.st(), Some((false, Ab::Off, vec![tag])));
    assert!(c.p.bh90.rec.on && c.p.bh90.rec.tap && !c.p.bh90.rec.eff.on() && c.p.sh.f47.rec.on.load(Ordering::Relaxed), "the windows are registered, no record rule runs");
    assert!(c.lines.iter().any(|l| l.contains("HELD")) && c.lines.iter().any(|l| l.contains("SEND PLAN LOG: recorded, every try as today")), "{:?}", c.lines);
    c.keys(&format!("\"sp1\": \"live\", {fa}"));
    assert_eq!(c.st().unwrap().0, false, "still held");
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"odd\""));
    assert_eq!(c.st(), Some((true, Ab::Odd, vec![tag])));
    assert!(c.lines.iter().any(|l| l.contains("LIVE in ODD windows")));
    // a file whose sha is not the key's: refused, the plan in force stays; so do a bad file, a missing one and a lane that is not ours
    let n = c.g().ctl_errors;
    std::fs::write(c.dir.join("a.json"), DENSE.replace("420000", "430000")).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"odd\""));
    let r = c.ev("sp1_plan").pop().unwrap();
    assert!(r["ok"] == false && r["in_use"] == tag && r["err"].as_str().unwrap().contains("sha256") && c.g().ctl_errors == n + 1, "{r}");
    assert_eq!(c.st(), Some((true, Ab::Odd, vec![tag])));
    for (nm, j, why) in [("b1.json", "{", "bad JSON"), ("b2.json", &DENSE.replace("astralane-ps", "nozomi-ps"), "not a lane"), ("b3.json", &DENSE.replace("\"tries\": 14", "\"tries\": 21"), "1..20"), ("b4.json", &DENSE.replace("420000", "500001"), "0..500000")] {
        let f = c.file(nm, j, false);
        c.keys(&format!("\"sp1\": \"live\", {f}, \"sp1_ab\": \"odd\""));
        assert!(c.ev("sp1_plan").pop().unwrap()["err"].as_str().unwrap().contains(why), "{nm}");
        assert_eq!(c.st(), Some((true, Ab::Odd, vec![tag])), "{nm}: the plan in force stays");
    }
    // a misspelled key, a bad value: said, the old values stay
    let fa = c.file("a2.json", DENSE, false);
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"odd\", \"sp1_cap\": 1, \"sp1_fee_cap\": 99"));
    assert_eq!((c.g().k.cap, c.st().unwrap().0), (CAP_DEF, true));
    assert!(c.lines.iter().any(|l| l.contains("\"sp1_cap\" REFUSED")) && c.lines.iter().any(|l| l.contains("\"sp1_fee_cap\" REFUSED")));
    // TWO PLANS: without a plan B the even windows stay today's (said); with it both are in force
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"ab\""));
    assert_eq!(c.st(), Some((true, Ab::Two, vec![tag])));
    assert!(c.lines.iter().any(|l| l.contains("the even windows are sent as today")));
    let fb = c.file("b.json", r#"{"name": "one-price", "arms": {"t2": {"bam": {"tries": 14}}}}"#, true);
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"ab\", {fb}"));
    let st = c.st().unwrap();
    assert!(st.2.len() == 2 && st.2[1].starts_with("one-price@") && c.lines.last().is_some() && c.lines.iter().any(|l| l.contains("plan A in ODD windows, plan B in even ones")), "{st:?}");
    // off again: the sender's copy goes, the RECORD part stops
    c.keys("\"sp1\": \"off\"");
    assert!(c.st().is_none() && !c.p.bh90.rec.on && !c.p.bh90.rec.tap);
    assert!(c.lines.iter().any(|l| l.contains("SEND PLAN OFF")));
    // log without a file: said, nothing runs, the list and the windows' registration do
    let mut c = Ctx::new("keys3", &[]);
    c.keys("\"sp1\": \"log\"");
    assert!(c.st().is_none() && c.p.bh90.rec.on && c.lines.iter().any(|l| l.contains("needs \"sp1_plan\"")), "{:?}", c.lines);
}

/// THE MONEY: what each failed try cost above today's sending; the cap; savings apart; the groups and the price steps
#[test]
fn dip94_sp1_fees_cap_and_steps() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5A; 32]);
    let mut c = Ctx::new("fees", &[]);
    let fa = c.file("a.json", DENSE, false);
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.001"));
    let tag = c.g().f[0].tag;
    // one BAM slot of the recipe against today's 12 at 50k: 14 tries, all failed: 309,800 instead of 126,000 lamports
    let share = sp::today_share(10_500, sp::interval(SN, 14), sp::interval(SN, 12));
    assert_eq!(share, 9_000);
    let pat = [50_000u64, 420_000, 50_000, 50_000, 50_000, 420_000, 50_000, 50_000, 420_000, 50_000, 50_000, 50_000, 420_000, 50_000];
    let fees0 = c.p.st.fees;
    for (i, p) in pat.iter().enumerate() { let s = c.tri(t94(1, i as u32 + 1, 900, G_PLAN, tag, *p, share)); c.fails(s, 901, 100 + i as u64); }
    assert_eq!((c.p.st.fees - fees0, c.g().extra, c.g().saved), (309_800, 183_800, 0), "the run's own fee count and budget see every lamport too");
    // the control window: its fees are today's: never the plan's extra
    for i in 0..12u32 { let s = c.tri(t94(2, i + 1, 900, G_TODAY, tag, 50_000, 10_500)); c.fails(s, 901, 200 + i as u64); }
    assert_eq!((c.g().extra, c.p.sp1_grp(G_TODAY, Some(tag)).fee, c.p.sp1_grp(G_TODAY, None).failed), (183_800, 126_000, 12));
    // a plan's try that is cheaper than what it replaces is a saving, counted apart
    let s = c.tri(t94(3, 1, 902, G_PLAN, tag, 1_000, 9_000)); c.fails(s, 903, 5);
    assert_eq!((c.g().extra, c.g().saved), (183_800, 3_890));
    let k = |p: u64| c.g().steps.get(&(G_PLAN, tag, 0, p, false, 0)).copied().unwrap();
    assert_eq!((k(420_000).tries, k(420_000).failed, k(420_000).fee, k(50_000).tries, k(50_000).fee, k(1_000).fee), (4, 4, 204_800, 10, 105_000, 5_110));
    // a try that never landed costs nothing
    let _ = c.tri(t94(3, 2, 902, G_PLAN, tag, 420_000, 9_000));
    assert_eq!(c.g().extra, 183_800);
    // THE CAP, 0.001: 20 dear tries more (42,200 each above today's): the 20th passes it: back to LOG at once, held there, said, an alert's worth
    let mut n = 0u64;
    while c.g().eff.0 == M3::Live { n += 1; assert!(n < 100); let s = c.tri(t94(5, n as u32, 904, G_PLAN, tag, 420_000, share)); c.fails(s, 905, n); }
    assert_eq!((n, c.g().extra), (20, 183_800 + 20 * 42_200));
    assert_eq!((c.st().unwrap().0, c.ev("sp1_budget").len()), (false, 1));
    assert!(c.lines.iter().any(|l| l.contains("CAP REACHED")));
    // still live in the file: stays at log; log then live with the same cap: at log again at once; a higher cap: live
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.001"));
    assert!(!c.st().unwrap().0);
    c.keys(&format!("\"sp1\": \"log\", {fa}, \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.001"));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.001"));
    c.p.sp1_tick(); c.drain();
    assert!(!c.st().unwrap().0 && c.g().budget);
    c.keys(&format!("\"sp1\": \"log\", {fa}, \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.3"));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.3"));
    c.p.sp1_tick();
    assert!(c.st().unwrap().0 && !c.g().budget);
    // the status record / line, the run's end, the filter state
    c.p.bh90.sp1.status_at = None; c.p.sp1_tick(); c.drain();
    let s = c.ev("sp1_status").pop().unwrap();
    assert_eq!((s["ab"].as_str(), s["groups"]["today"]["tries"].as_u64(), s["by_plan"].as_array().unwrap().len(), s["fee_cap"].as_f64()), (Some("odd"), Some(12), 2, Some(0.3)), "{s}");
    let x = s["steps"].as_array().unwrap().iter().find(|x| x["price"] == 420_000 && x["grp"] == "plan").unwrap();
    assert_eq!((x["plan"].as_str(), x["lt"].as_str(), x["tries"].as_u64()), (Some(tag), Some("bam"), Some(25)));
    assert!(c.lines.iter().any(|l| l.starts_with("SP1 status: LIVE odd windows") && l.contains("bam 420000: 25/")), "{:?}", c.lines.last());
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip94_sp1"]["mode"].as_str(), fin["dip94_sp1"]["groups"]["plan"]["failed"].as_u64()), (Some("live"), Some(35)));
}

/// WHERE A TRY LANDED: behind the dump in its slot, right behind it, ahead of it, in the slot after; a small sell and our own sell do not count
#[test]
fn dip94_sp1_landings_by_step() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("land", &[]);
    let fa = c.file("a.json", DENSE, false);
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    let tag = c.g().f[0].tag;
    let tr = |s: u64, i: u32, buy: bool, user: u8, drop: f64| -> pl::Trade {
        let (v, t) = (40.0 * S as f64, 8e14);
        // (p = vsol / vtok after the trade; a sell that takes the price down by `drop`)
        let x = (1.0 - drop).sqrt();
        let (va, ta) = if buy { (v * 1.01, t / 1.01) } else { (v * x, t / x) };
        pl::Trade { s, i, j: 0, t_rx: s * 1_000_000 + i as u64, mint: [0x33; 32], buy, sol: (va - v).abs() as u64, tok: (ta - t).abs() as u64, user: [user; 32], vsol: va as u64, vtok: ta as u64, fbps: 95, cbps: 30, sig: [user; 64] }
    };
    let big = tr(1000, 100, false, 7, 0.12);
    let (small, ours, buy) = (tr(1000, 104, false, 8, 0.03), tr(1000, 105, false, 0x5A, 0.2), tr(1000, 101, true, 9, 0.0));
    assert!((1.0 - big.p() / big.p_pre() - 0.12).abs() < 0.002);
    let v = [&big, &buy, &small, &ours];
    // the slot has 400 places: the highest of 19 seen is 379
    for i in 1..=19u32 { c.p.sp1_seen(1000, i * 20 - 1); }
    for i in 1..=19u32 { c.p.sp1_seen(1003, i * 50 - 1); }
    let at = |s: u64, i: u32| c.p.sp1_land(&v, s, i);
    let j = at(1000, 108).unwrap();
    assert_eq!((j["behind"].as_f64(), j["slot"].as_bool(), j["near"].as_bool()), (Some(0.02), Some(true), Some(true)), "8 places of 400 = 0.02 slot: {j}");
    let j = at(1000, 180).unwrap();
    assert_eq!((j["behind"].as_f64(), j["slot"].as_bool(), j["near"].as_bool()), (Some(0.2), Some(true), Some(false)));
    assert_eq!(at(1000, 90).unwrap()["ahead"].as_f64(), Some(0.025));
    let j = at(1001, 0).unwrap();
    assert_eq!((j["behind"].is_null(), j["slot"].as_bool(), j["near"].as_bool()), (true, Some(false), Some(false)), "in the slot after: {j}");
    assert!(at(1002, 0).is_none() && at(999, 390).is_none());
    // right behind a sell at the end of the slot BEFORE: behind it, but neither in its slot nor "near" (DENSE's measure is the same slot)
    let end = tr(1000, 1199, false, 7, 0.12);
    let j = c.p.sp1_land(&[&end], 1001, 0).unwrap();
    assert_eq!((j["slot"].as_bool(), j["near"].as_bool()), (Some(false), Some(false)), "{j}");
    // a dump later in the try's OWN slot counts before one in the slot before
    assert!(c.p.sp1_land(&[&end, &tr(1001, 50, false, 7, 0.12)], 1001, 10).unwrap()["ahead"].is_number());
    // a slot of 1,000 places: 20 places behind = 0.02, 60 = 0.06 (a clock of 400 places a slot would call both near)
    let s7 = tr(1003, 700, false, 7, 0.12);
    let (a, b) = (c.p.sp1_land(&[&s7], 1003, 720).unwrap(), c.p.sp1_land(&[&s7], 1003, 760).unwrap());
    assert_eq!((a["behind"].as_f64(), a["near"].as_bool(), b["behind"].as_f64(), b["near"].as_bool(), b["places"].as_u64()), (Some(0.02), Some(true), Some(0.06), Some(false), Some(60)));
    // through the record: counted under its price step
    for (n, p, l) in [(1u32, 420_000u64, at(1000, 108)), (2, 420_000, at(1000, 180)), (3, 50_000, at(1000, 90)), (4, 50_000, None)] {
        c.p.sh.f47.sp1.tx.send(t94(8, n, 999, G_PLAN, tag, p, 9_000)).unwrap(); c.p.sp1_drain();
        let mut r = serde_json::json!({"ev": "presend_attempt_land", "w": 8, "n": n, "res": "6042", "sp1": c.p.sp1_try(8, n).unwrap().json()});
        if let Some(l) = l { r["sp1"]["land"] = l; }
        c.p.sp1_rec(&mut r);
    }
    let mut r = serde_json::json!({"ev": "presend_attempt_land", "w": 8, "n": 4, "res": "unseen", "sp1": {"on": true}}); c.p.sp1_rec(&mut r);
    let k = |p: u64| { let t = c.g().steps[&(G_PLAN, tag, 0, p, false, 0)]; (t.tries, t.landed, t.dslot, t.near, t.ahead) };
    assert_eq!((k(420_000), k(50_000)), ((2, 2, 2, 1, 0), (2, 2, 0, 0, 1)));
    // THE FILL: its try's part on the fill, the exit and the realized record; the result under the same step
    let mut f = serde_json::json!({"ev": "presend_live_fill", "w": 8, "n": 2}); c.p.sp1_rec(&mut f);
    assert_eq!((f["sp1"]["price"].as_u64(), f["sp1"]["plan"].as_str(), f["sp1"]["on"].as_bool()), (Some(420_000), Some(tag), Some(true)));
    let mut x = serde_json::json!({"ev": "presend_live_exit", "w": 8}); c.p.sp1_rec(&mut x);
    assert_eq!(x["sp1"], f["sp1"]);
    let d = c.p.sp1_done(8).unwrap();
    let mut rz = serde_json::json!({"ev": "presend_live_realized"});
    realized(&d, &mut rz, &c.p.sh.f47.sp1, 31_000_000);
    c.p.sp1_rz();
    let t = c.g().steps[&(G_PLAN, tag, 0, 420_000, false, 0)];
    assert_eq!((rz["sp1"].clone(), t.fills, t.rz_n, t.rz), (f["sp1"].clone(), 1, 1, 31_000_000));
    // the status record and its line (dipmon-go-94's test reads this record: the line "SAMPLE94" of the test's output)
    c.p.sp1_status_rec(); c.drain();
    let s = c.ev("sp1_status").pop().unwrap();
    assert!(s["steps"].as_array().unwrap().iter().any(|x| x["price"] == 420_000 && x["dump_tries"] == 2 && x["dump_slot"] == 2 && x["near"] == 1 && x["fills"] == 1 && x["lt"] == "bam" && x["plan"] == tag), "{s}");
    assert!(c.lines.last().unwrap().contains("bam 420000: 2/2/1/1/"), "{:?}", c.lines.last());
    eprintln!("SAMPLE94 {s}");
}

/// THE GOLDEN: no key of this part = dip92's (dip63's golden) digest; "off" with every other key = the same; log and a live (held at the first
/// read) = the same digest once this part's and the RECORD part's own records / lines / fields / state parts are cut
#[test]
fn dip94_golden_sp1_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let dir = std::env::temp_dir().join(format!("dip94_golden_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    // (the golden passes run on one helius lane)
    let j = r#"{"name": "g", "arms": {"t2": {"when": "all", "default": {"tries": 14, "prices": [{"cu_price": 420000, "n": 14}]}}, "ra": {"when": "all", "default": {"tries": 14, "prices": [{"cu_price": 420000, "n": 14}]}}}}"#;
    std::fs::write(&f, j).unwrap();
    let file = format!("\"sp1_plan\": \"{}\", \"sp1_plan_sha256\": \"{}\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.3", f.display(), sp::sha256_hex(j.as_bytes()));
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, fills0) = ra_digest(&p);
    assert_eq!(d0, DIP63_GOLDEN_RA, "no sp1 key: dip92 byte for byte");
    let (d, n, ..) = ra_digest(&golden_ra_lines(&with(&format!("\"sp1\": \"off\", {file}"))).unwrap());
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "\"sp1\": \"off\" with every other key: nothing written");
    for mode in ["log", "live"] {
        let p = golden_ra_lines(&with(&format!("\"sp1\": \"{mode}\", {file}, \"rec_preload\": \"/nonexistent/rec_list.json\""))).unwrap();
        let mut own = 0usize;
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().is_some_and(|e| e.starts_with("rec_") || e.starts_with("sp1_")) || v.get("dip91").is_some() || v.get("dip94").is_some() { own += 1; return None; }
                let mut x = j.to_string();
                for k in ["rec", "rec_wh", "sp1"] { if let Some(y) = cut_key(&x, k) { x = y; } }
                Some(format!("R {x}"))
            } else if let Some(j) = l.strip_prefix("F ") {
                let x = cut_key(j, "dip91_rec").unwrap_or_else(|| j.to_string());
                Some(format!("F {}", cut_key(&x, "dip94_sp1").unwrap_or(x)))
            } else if l.starts_with("L ") {
                if l.contains("LEDGER MODES dip91") || l.contains("LEDGER MODES dip94") || l.starts_with("L REC status") || l.starts_with("L   REC ") || l.starts_with("L SP1 status") || l.starts_with("L   SEND PLAN") { own += 1; return None; }
                Some(l.clone())
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip94 golden, sp1 {mode}: {n} lines after the cut ({own} own records / lines out; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 2 && (arms, fills) == (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "\"sp1\": \"{mode}\" must not change any other record");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// the added work (MEASURED here, printed with --nocapture): the sender's per scan and per try, 20 windows armed
#[test]
fn dip94_sp1_speed() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    // (a PsLive built by another test clears the state arms' global window list)
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 760_000;
    book(Z);
    let (mut p, _a, _o) = PsLive::for_test(cfg_of(&[]), [0x5A; 32]);
    let sh = p.sh.clone();
    sh.f47.rec.set_on(&super::super::ps91_rec::Keys::default(), 490_000_000, true);
    sh.f47.rec.list_ok.store(true, Ordering::Relaxed);
    let mut bk = Book::new(Arc::new(List { m: [(arbx::rectap::head(&R1), 0.01)].into_iter().collect(), made: 1, to_slot: 1 }), &[]);
    let mut ws: Vec<SWin> = (0..20u64).map(|i| {
        let id = 9_460_000 + i;
        let mut w = gold::gold_win(id, i % 2 == 1, None, 0);
        w.mint = [i as u8 + 1; 32];
        sh.f47.rec.wins.write().unwrap().insert(id, W91::test(id, w.mint, WinIn { ra: i % 2 == 1, wh_ok: true, hist_ok: true }, 40 * S, bk.ensure(&w.mint, Z), VHist::new(Z - 5, 41 * S)));
        w
    }).collect();
    let d = plan(DENSE);
    put(&sh, Some(state(true, Ab::Odd, &d, None)));
    let (mut s, mut lanes) = (Snd94::default(), Lanes::new());
    assert!(s.sync(&sh, &FxHashMap::default(), &names(), 40, &mut lanes));
    let now0 = arbx::fast::mono_ns();
    for w in ws.iter_mut() { w.st_ns = now0; w.pace = pl::Pace::with_front(now0, 6, SN, Some((6, 12))); }
    let (out, _orx) = crossbeam_channel::unbounded();
    let (mut scan, mut try_, mut note) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..20_000u64 {
        let (now, slot) = (now0 + k * 500_000, Z + (k * 500_000 / SN) % 90);
        if k % 800 == 0 { for w in &ws { bk.add(slot, arbx::rectap::head(&R1), &[w.mint], 1, Kind::Early); } sh.f47.rec.last_ns.store(now, Ordering::Relaxed); }
        let t0 = Instant::now();
        s.sync(&sh, &FxHashMap::default(), &[], 40, &mut lanes);
        let mut due = Vec::new();
        for (i, w) in ws.iter_mut().enumerate() { if s.due(&sh, w, slot, now) { w.n += 1; due.push(i); } }
        scan.push(t0.elapsed().as_nanos() as f64 / 1e3);
        for i in due {
            let t0 = Instant::now();
            let _ = s.lanes_of(ws[i].id, slot);
            let t = s.sign(&ws[i], slot, now, 50_000, 110_000).unwrap();
            let _ = sh.f47.sp1.tx.send(t.t);
            try_.push(t0.elapsed().as_nanos() as f64 / 1e3);
            let mut rec = serde_json::json!({"mint": "x"});
            let t0 = Instant::now();
            s.note(&out, &mut rec, &t, "AgaveBam", "T2");
            note.push(t0.elapsed().as_nanos() as f64 / 1e3);
        }
    }
    let q = |v: &mut Vec<f64>, p: f64| { v.sort_by(|a, b| a.total_cmp(b)); v[((v.len() - 1) as f64 * p) as usize] };
    let (a, b) = (q(&mut scan, 0.5), q(&mut scan, 0.99));
    let (c, d) = (q(&mut try_, 0.5), q(&mut try_, 0.99));
    let (e, f) = (q(&mut note, 0.5), q(&mut note, 0.99));
    p.bh90.sp1.used = true;
    let n = sh.f47.sp1.rx.len();
    let t0 = Instant::now(); p.sp1_drain(); let dr = t0.elapsed().as_nanos() as f64 / n as f64;
    let mut fl = Vec::new();
    for i in 0..20_000u64 { let t0 = Instant::now(); p.sp1_failed(9_460_000 + i % 20, (i / 20) as u32 + 1, 51_200); fl.push(t0.elapsed().as_nanos() as f64 / 1e3); }
    eprintln!("dip94 sp1, the sender: a pass over 20 windows p50 {a:.2} us p99 {b:.2} us; a try before its signature p50 {c:.2} us p99 {d:.2} us; its record behind the send p50 {e:.2} us p99 {f:.2} us; the main loop: a try's note {dr:.0} ns, a failed try p99 {:.2} us", q(&mut fl, 0.99));
    // (before the send < 50 us, a pass < 300 us, with room for a loaded machine)
    assert!(d < 50.0 && b < 300.0);
    lat::test_book(0, None);
}

/// THE HAND-OFF'S PLAN FILES parse on today's arms and lanes, and say what their names say
#[test]
fn dip94_sp1_plan_files() {
    let ln: Vec<String> = ["flashblock-ps", "speedlanding-ps", "astralane-ps"].iter().map(|s| s.to_string()).collect();
    let rd = |n: &str| -> Plan { let b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip94_plans/").to_string() + n + ".json").unwrap(); sp::parse(&b, &arms(), &ln).unwrap() };
    let step = |p: &Plan, a: &str, lt: usize| -> Vec<(u64, u32)> { p.arm(a).and_then(|x| x.cell(lt)).map(|c| c.1.prices.clone()).unwrap_or_default() };
    let good = |p: &Plan, lt: usize| { let l = p.arm("ra").unwrap().cell(lt).unwrap().1.lanes.clone().unwrap(); (l.iter().filter(|x| x.as_str() != "flashblock-ps").count(), l.len()) };
    let (d, t, l, n) = (rd("dense14"), rd("tries14"), rd("ladder"), rd("lanes"));
    for p in [&d, &t, &l, &n] {
        let want = [("ra", true, 0), ("rec1", true, 0), ("sr1", true, 0), ("t2", true, 0)]; // (the file's names in the order of the alphabet)
        assert_eq!(p.arms.iter().map(|a| (a.0.as_str(), a.1.pass, a.1.first_slots)).collect::<Vec<_>>(), if p.name == "ladder" { vec![want[0], want[2], want[3]] } else { want.to_vec() });
        // RECON's slots never get a dear try (REDTEAM T4: the ladder loses there)
        assert!((0..5).flat_map(|c| step(p, "rec1", c)).all(|s| s.0 <= 50_000), "{}", p.name);
        // BOTH's slots are sent as RE-ARM's
        for c in 0..5 { assert_eq!(p.arm("sr1").unwrap().cell(c).map(|x| x.1.clone()), p.arm("ra").unwrap().cell(c).map(|x| x.1.clone())); }
        assert!(p.arm("ra").unwrap().cell(3).is_none() && p.arm("ra").unwrap().cell(4).is_none(), "Firedancer and the rest: as today");
    }
    assert_eq!((d.name.as_str(), step(&d, "ra", 0), step(&d, "t2", 1), step(&d, "rec1", 2), good(&d, 0), good(&d, 2)), ("dense14", vec![(50_000, 10), (420_000, 4)], vec![(50_000, 14)], vec![(1_000, 14)], (5, 14), (5, 14)));
    // two plans that differ ONLY in the BAM ladder: the price test
    assert_eq!((step(&t, "ra", 0), step(&t, "ra", 1), step(&t, "ra", 2), good(&t, 0)), (vec![(50_000, 14)], vec![(50_000, 14)], vec![(1_000, 14)], (5, 14)));
    let c = |p: &Plan, lt: usize| p.arm("ra").unwrap().cell(lt).unwrap().1.clone();
    assert_eq!((c(&d, 1), c(&d, 2), c(&d, 0).lanes, c(&d, 0).tries), (c(&t, 1), c(&t, 2), c(&t, 0).lanes, c(&t, 0).tries));
    assert_eq!((c(&l, 0).tries, c(&l, 0).lanes, step(&l, "ra", 0), l.arm("ra").unwrap().cell(1).is_none()), (None, None, vec![(50_000, 10), (420_000, 4)], true));
    assert_eq!((c(&n, 1).tries, step(&n, "ra", 1), good(&n, 1), good(&n, 2), good(&n, 0)), (None, vec![], (12, 13), (12, 13), (1, 12)));
}

// dip104: the stage-1 plan files of sniper-famcheck-1226 through this code (a child module: it builds the sender thread with all of r148's route classes)
#[path = "dip104_plantest_tests.rs"]
mod dip104_plantest_tests;
