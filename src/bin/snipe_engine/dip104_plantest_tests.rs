// =====================================================================================================================
// dip104 PLANTEST (26 Dec 2026): the stage-1 SEND PLAN files of sniper-famcheck-1226/plan (beat1.json, beat1_free.json; copies in
// testdata/dip104_plans/, their sha256 checked here) through THE ENGINE'S OWN CODE as dip103 ships it: this tree is c586c1b2 plus test files, and no
// line of src/sendplan.rs, ps94_sp1.rs, ps96_tip.rs or the sender differs. Nothing is sent: the sender thread runs dry, as in dip94 / dip96's tests.
//  * THE READER: ps94_sp1::plan_of (the sha256, then every rule of sendplan::parse) with the engine's arms and the lanes of r148's own
//    --presend-live-routes; the whole key list of PLAN.md 2.3 through ctl_parse / sp1_apply and the loader thread
//  * THE EXACT TRANSACTIONS: one BAM, one Harmonic and one Jito coin-slot for t2 / ra / sr1 (and rec1): every try = a transaction composed here
//    from the public builders alone (signature = every byte); tries, CU limit, CU price, Jito tip, lane; the slot's fee if every try fails; the same
//    slot as today sends it (even windows) and as harmtip8 sends it (r147 / r148's plan); the floors at the real size
//  * THE KEYS: tip_cap 2,500,000, sp1_fee_cap 0.45, sp1_ab odd; a refused file; typos; a key left out; the cap reached
//  * THE LANES' RATE LIMITS: r148's caps (130 a second in all, 40 a lane entry) and the lanes' own [[send]] budgets against 12-13 tries a slot of 216 ms
// Every `PLANTEST` line this prints goes into /home/it/sniper-handoff/dip104/PLANTEST.md.
// =====================================================================================================================
use super::*;
use super::super::super::ps68_cx::CxLive;
use super::super::super::{ps43_guard as g43m, ps79_cx2};
use arbx::jitotip as jt;

const MB: u64 = 1_000_000;
/// the plan's own SHA256SUMS
const FILES: [(&str, &str, &str); 2] = [("beat1", "890bb9ebbd0d6ffa0536c84077978faf881c5a76ac9ba1d96b067fabcfda0a54", "beat1"), ("beat1_free", "82a1503d7a97a18c8eef8d4888befc625f6bce978428eacadf91a72f501d7a29", "beat1-free")];
/// today's plan (r147 / r148's control file)
const HARMTIP8: &str = "091f054c7ea44931ef7b6ba3b60e9236eb02df4af4479891babd618cbc47dbf5";
/// r148_cmd.txt (= r147's): --presend-live-routes, word for word
const ROUTES: &str = "default=flashblock-ps+speedlanding-ps+flashblock-ps+flashblock-ps+speedlanding-ps+flashblock-ps+flashblock-ps+speedlanding-ps+flashblock-ps+flashblock-ps+speedlanding-ps+flashblock-ps+astralane-ps;bam=flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+flashblock-ps+speedlanding-ps;harmonic=speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+astralane-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+astralane-ps+flashblock-ps;jito=speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+astralane-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+speedlanding-ps+astralane-ps+flashblock-ps";
/// the real slot time the engine paces with (r147 / r148's start line: "6 attempts per slot (36 ms apart)")
const SLOT216: u64 = 216_000_000;

fn dir() -> String { concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip104_plans/").to_string() }
fn bytes_of(n: &str) -> Vec<u8> { std::fs::read(dir() + n + ".json").unwrap() }
/// r148's start flags that shape a try and its sending (r148_cmd.txt; no key, no file of the server)
fn cfg148(extra: &[&str]) -> Cfg {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", ROUTES, "--presend-live-max-fills", "100", "--presend-live-fee-budget-sol", "2.0",
        "--presend-live-size-sol", "0.50", "--presend-live-cu-limit", "110000", "--presend-live-fee-tier", TIER, "--presend-live-k", "6", "--presend-live-front", "6:12", "--presend-live-front-kinds", "t2,rearm",
        "--presend-live-max-per-sec", "130", "--presend-live-path-max-per-sec", "40", "--presend-live-reroute", "on", "--presend-live-skip-clients", "Firedancer"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let mut c = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
    c.dry = true;
    assert_eq!((c.cu_limit, c.cu_price, c.k, c.path_max_per_sec), (110_000, 1_000, 6, 40));
    c
}
fn lanes148() -> Vec<String> { ps62g::names_of(&ps62g::routes_of(ROUTES)) }
fn file(n: &str) -> Plan { let f = FILES.iter().find(|f| f.0 == n).unwrap(); plan_of(&bytes_of(n), f.1, &lanes148()).unwrap().0 }
fn harmtip8() -> Plan { plan_of(&bytes_of("harmtip8"), HARMTIP8, &lanes148()).unwrap().0 }
fn key() -> SigningKey { SigningKey::from_bytes(&[0x63; 32]) }
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner())) }
fn st104(live: bool, ab: Ab, a: &Plan, cap: u64) -> State { State { tip: TipK { cap, ..TipK::default() }, ..state(live, ab, a, None) } }

/// Th::new with EVERY class of the start command's routes (Th::new has the default class alone). `lim`: the lanes' [[send]] budgets a second
async fn th148(cfg: Cfg, lim: [Option<u32>; 3]) -> Th {
    std::env::set_var("ARB_TEST_DIP94_KEY", "t94-not-a-key");
    let l = |i: usize| lim[i].map_or(String::new(), |x| format!("max_per_sec = {x}\n"));
    let pcs: Vec<arbx::config::SendPath> = [
        format!("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"https://127.0.0.1:1/\"\ntoken_env = \"ARB_TEST_DIP94_KEY\"\ntip_lamports = 1000000\n{}", l(0)),
        format!("name = \"speedlanding-ps\"\nkind = \"speed-landing\"\nurl = \"http://127.0.0.1:1/sendTx?apikey=t\"\ntip_lamports = 1000000\n{}", l(1)),
        format!("name = \"astralane-ps\"\nkind = \"iris\"\nurl = \"http://127.0.0.1:1/?api-key=t&method=sendTransaction\"\ntip_lamports = 1000000\n{}", l(2))].iter().map(|s| toml::from_str(s).unwrap()).collect();
    let (paths, _) = send::Paths::new(&pcs, send::PathsOpts::default(), arbx::rec::Rec::off(), false).await.unwrap();
    let by = |n: &str| paths.list.iter().find(|p| p.name == n).unwrap().clone();
    let tips = paths.list.iter().map(|p| (p.name.clone(), send::known_tip_accounts(p.kind).iter().map(|a| bs58::decode(a).into_vec().unwrap().try_into().unwrap()).collect())).collect();
    let mut routes: FxHashMap<String, Vec<RouteP>> = FxHashMap::default();
    for (class, names) in ps62g::routes_of(&cfg.routes) {
        routes.insert(class, names.iter().map(|n| RouteP { path: by(n), fast: None, bucket: send::TokenBucket::new(cfg.path_max_per_sec as f64, (cfg.path_max_per_sec as u32 / 4).max(1)) }).collect());
    }
    assert_eq!(routes.len(), 4, "default, bam, harmonic, jito");
    let key = key();
    let user = key.verifying_key().to_bytes();
    let (p, _atx, orx) = PsLive::for_test(cfg.clone(), user);
    let sc = SCfg { cfg: cfg.clone(), user, key, guard: GuardEnc { disc: 15, op: 5, acct: false }, routes, handle: tokio::runtime::Handle::current(), fpg: None };
    *BLOCKHASH_CACHE.lock().unwrap() = Some((BH, Instant::now(), 1_000));
    let (sh, out) = (p.sh.clone(), p.out.clone());
    let (atx, arx) = crossbeam_channel::unbounded::<Att>();
    sh.exited.store(false, Ordering::SeqCst);
    sh.f47.rec.set_on(&super::super::super::ps91_rec::Keys::default(), 490_000_000, true);
    sh.f47.rec.list_ok.store(true, Ordering::Relaxed);
    sh.f47.rec.last_ns.store(arbx::fast::mono_ns(), Ordering::Relaxed);
    let th = { let sh = sh.clone(); Some(std::thread::spawn(move || sender(sh, sc, out, atx))) };
    let bk = Book::new(Arc::new(List { m: [(arbx::rectap::head(&R1), 0.01)].into_iter().collect(), made: 1, to_slot: 1 }), &[]);
    Th { p, orx, arx, th, recs: Vec::new(), cfg, book: bk, tips }
}
/// the lane's tip account of the next try on it (each lane turns through its own)
#[derive(Default)]
struct Turn(FxHashMap<String, usize>);
impl Turn { fn next(&mut self, t: &Th, lane: &str) -> Pk { let u = self.0.entry(lane.into()).or_default(); let a = t.tips[lane][*u % t.tips[lane].len()]; *u += 1; a } }
/// THE TRANSACTION a try must be, composed here from the public builders alone: the plain try, one price, one limit, the lane's tip, and (`jito`)
/// one transfer behind everything else; `g`: the guard instruction. -> (signature, bytes)
fn want_g(w: &SWin, r: &serde_json::Value, cu: u32, price: u64, lane: Pk, jito: Option<(Pk, u64)>, g: build::Ix) -> (String, usize) {
    let user = key().verifying_key().to_bytes();
    let mut v = pl::attempt_ixs(user, &w.launch, w.spend, r["min_out"].as_u64().unwrap(), cu, price, g, Some((lane, MB))).0;
    if let Some((to, l)) = jito { v.push(build::transfer_ix(user, to, l)); }
    let raw = build::sign(&build::compile_v0(user, &v, BH, &[], &[]).unwrap(), &key());
    (bs58::encode(&raw[1..65]).into_string(), raw.len())
}
fn want(w: &SWin, r: &serde_json::Value, cu: u32, price: u64, lane: Pk, jito: Option<(Pk, u64)>) -> (String, usize) {
    want_g(w, r, cu, price, lane, jito, guard_ix_enc(GuardEnc { disc: 15, op: 5, acct: false }, r["deadline"].as_u64().unwrap()))
}
/// a failed try's whole fee: 5,000 + CU limit x CU price (micro-lamports), rounded up, as the chain charges it
fn fee(cu: u64, price: u64) -> u64 { 5_000 + (cu * price).div_ceil(1_000_000) }
/// the plan's own bid of a try on BAM (PLAN.md fact A's formula): (priority lamports + 2,500) / (CU limit + 5,725) x 1000
fn bid(cu: u64, price: u64) -> f64 { ((cu * price).div_ceil(1_000_000) as f64 + 2_500.0) / (cu as f64 + 5_725.0) * 1000.0 }
fn count<T: Ord + Clone>(v: impl Iterator<Item = T>) -> Vec<(T, usize)> { let mut m = std::collections::BTreeMap::new(); for x in v { *m.entry(x).or_insert(0usize) += 1; } m.into_iter().collect() }
fn arm_s(a: u8) -> &'static str { arm_name(a) }

// ---------------------------------------------------------------------------------------------------------------- 1. the reader
/// THE ENGINE'S OWN LOADER takes both files: their sha256, every name, every range, the lanes of r148's routes. What it read is printed as the engine
/// prints it. A changed byte, a wrong sha256, a lane the run does not have: refused
#[test]
fn dip104_plantest_reader() {
    let lanes = lanes148();
    assert_eq!(lanes, ["astralane-ps", "flashblock-ps", "speedlanding-ps"]);
    assert_eq!(arms().iter().map(|a| (a.name, a.pass)).collect::<Vec<_>>(), vec![("t2", true), ("ra", true), ("bn1", false), ("sr1", true), ("rec1", true), ("sl1", false), ("sl2", false), ("sw1", false)], "the arms dip103 knows, SELLER2 (dip111) and SWEEP (dip112) behind them");
    for (f, sha, name) in FILES {
        let b = bytes_of(f);
        assert_eq!(sp::sha256_hex(&b), sha, "{f}: the copy in testdata is the plan's file");
        let (p, id) = plan_of(&b, sha, &lanes).unwrap_or_else(|e| panic!("{f} REFUSED: {e}"));
        assert_eq!((p.name.as_str(), id.as_str()), (name, sha));
        println!("PLANTEST reader {f}.json: ACCEPTED, {} bytes, tag \"{}\"", b.len(), tag_of(&p, &id));
        println!("PLANTEST reader {f}.json: the engine's own words: {}", p.desc());
        // which fields: every arm, "when", "first_slots", every cell's parts
        for (n, a) in &p.arms {
            for (i, c) in a.cells.iter().enumerate() {
                let Some(c) = c else { continue };
                let l = c.lanes.as_ref().map(|l| count(l.iter().cloned()).into_iter().map(|x| format!("{} x {}", x.1, x.0)).collect::<Vec<_>>().join(" + "));
                println!("PLANTEST reader {f}.json: arm {n} [when {}, first_slots {}] cell {}: tries {:?} | prices {:?} | jito_tip {:?} | cu_limit {:?} | floors {:?} | allow_elsewhere {} | lanes {} ({} in the list)",
                    if a.pass { "pass" } else { "all" }, a.first_slots, LT[i], c.tries, c.prices, c.tips, c.cu_limit, c.floors, c.allow_elsewhere, l.unwrap_or("today's".into()), c.lanes.as_ref().map_or(0, |l| l.len()));
            }
        }
        // the arms and cells the plan's table names
        let names: Vec<&str> = p.arms.iter().map(|a| a.0.as_str()).collect();
        assert_eq!(names, ["ra", "rec1", "sr1", "t2"], "bn1 and sl1 are not in the file: their tries stay today's (\"no_arm\")");
        for (n, a) in &p.arms {
            assert!(a.pass && a.first_slots == 0, "{n}");
            let has: Vec<bool> = a.cells.iter().map(|c| c.is_some()).collect();
            let bam = f == "beat1" && n != "rec1";
            assert_eq!(has, [bam, true, true, false, false], "{f} {n}: Firedancer and every other client stay today's; RECON never gets the BAM cell");
            let h = a.cells[1].as_ref().unwrap();
            assert_eq!((h.tries, h.prices.clone(), h.floors, h.cu_limit), (Some(13), vec![(1_000, 13)], Some(6), None));
            assert_eq!(h.tips, vec![(0, 1), (20_000, 2), (110_000, 2), (250_000, 2), (500_000, 2), (1_000_000, 2), (2_500_000, 2)]);
            let j = a.cells[2].as_ref().unwrap();
            assert_eq!((j.tries, j.prices.clone(), j.floors, j.cu_limit, j.tips.len()), (Some(13), vec![(1_000, 13)], None, None, 0));
            for c in [h, j] { assert_eq!(count(c.lanes.as_ref().unwrap().iter().map(|s| s.as_str())), vec![("astralane-ps", 1), ("flashblock-ps", 8), ("speedlanding-ps", 4)]); }
            if bam {
                let b = a.cells[0].as_ref().unwrap();
                assert_eq!((b.tries, b.prices.clone(), b.floors, b.cu_limit, b.tips.len()), (Some(12), vec![(50_000, 3), (85_633, 3), (385_466, 3), (389_675, 3)], None, None, 0));
                assert_eq!(b.lanes.as_ref().unwrap(), &["flashblock-ps", "flashblock-ps", "speedlanding-ps"]);
            }
        }
        // no warning: the only one the reader has is a CU limit below the most a fill was seen to use
        assert!(!p.desc().contains("BELOW"), "{}", p.desc());
        // REFUSED: one byte changed (the sha256 says so); the right bytes with a wrong key; a run without one of its lanes
        let mut x = b.clone(); let i = x.iter().position(|c| *c == b'3').unwrap(); x[i] = b'4';
        let e = plan_of(&x, sha, &lanes).unwrap_err(); assert!(e.contains("its sha256 is"), "{e}");
        let e = plan_of(&b, &sha.replace('8', "9"), &lanes).unwrap_err(); assert!(e.contains("\"sp1_plan_sha256\" says"), "{e}");
        let e = plan_of(&b, sha, &["flashblock-ps".to_string(), "speedlanding-ps".to_string()]).unwrap_err(); assert!(e.contains("\"astralane-ps\" is not a lane of --presend-live-routes"), "{e}");
        println!("PLANTEST reader {f}.json: refused as it must be: a changed byte, a wrong sha256 key, a run without astralane-ps (\"{e}\")");
    }
    // the plan's own bids (its formula) from the prices in the file
    let b = file("beat1");
    for (p, n) in &b.arm("t2").unwrap().cells[0].as_ref().unwrap().prices { println!("PLANTEST bid BAM price {p}: {n} tries, priority fee {} lamports, a failed try {} lamports, bid {:.1}", fee(110_000, *p) - 5_000, fee(110_000, *p), bid(110_000, *p)); }
    assert_eq!([50_000u64, 85_633, 385_466, 389_675].map(|p| (fee(110_000, p), bid(110_000, p).round() as u64)), [(10_500, 69), (14_420, 103), (47_402, 388), (47_865, 392)]);
}

// ---------------------------------------------------------------------------------------------------------------- 2. the exact transactions
/// what one slot's tries were: (CU price, Jito tip carried) -> tries; lanes -> tries; the fees if all fail
fn slot_table(v: &[serde_json::Value]) -> (Vec<((u64, u64), usize)>, Vec<(String, usize)>, u64) {
    (count(v.iter().map(|r| (r["cu_price"].as_u64().unwrap(), r["sp1"]["tip"].as_u64().unwrap_or(0)))), count(v.iter().map(|r| r["path"].as_str().unwrap().to_string())),
     v.iter().map(|r| fee(r["cu"].as_u64().unwrap(), r["cu_price"].as_u64().unwrap())).sum())
}
/// ONE COIN-SLOT PER LEADER TYPE AND ARM, as the sender thread builds it with the plan live: every try is the transaction composed here, byte for byte
/// (its signature), with the plan's price and tip for its place in the slot, on the plan's lane; the engine's own slot record says the same. Then the same
/// slot in an EVEN window (the control: today's sending) and under harmtip8 (r147 / r148's plan)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip104_plantest_exact_transactions() {
    let _g = locks();
    const Z: u64 = 1_040_000;
    book(Z);
    for (f, _, _) in FILES {
        let p = file(f);
        let mut t = th148(cfg148(&[]), [None; 3]).await;
        put(&t.p.sh, Some(st104(true, Ab::Odd, &p, 2_500_000)));
        let mut turn = Turn::default();
        let mut id = 10_400_001u64 + if f == "beat1" { 0 } else { 1_000 };
        for (lt, cl) in [(0usize, "AgaveBam"), (1, "HarmonicFiredancer"), (2, "JitoLabs")] {
            for arm in [0u8, 1, 2 + x90::SR1 as u8, 2 + x90::REC1 as u8] {
                id += 2; // odd ids: the plan's windows
                let cell = p.arm(arm_s(arm)).and_then(|a| a.cells[lt].clone());
                let slot = at(Z, lt, 10 + arm as u64);
                let w0 = { let w = t.win(id, arm, slot, true); x90::del(id); w };
                let n = cell.as_ref().and_then(|c| c.tries).unwrap_or(12) as usize;
                let v = t.alone(id, arm, slot, true, n);
                assert!(v.iter().all(|r| r["client"] == cl && r["dry"] == true && r["slot"] == slot));
                let Some(c) = cell else {
                    // no cell for this arm and leader type (beat1_free on BAM; rec1 on BAM): today's transactions, and the record says why
                    for r in &v {
                        let lane = turn.next(&t, r["path"].as_str().unwrap());
                        assert_eq!(r["sig"].as_str().unwrap(), want(&w0, r, 110_000, 50_000, lane, None).0, "{f} {cl} {}: today's try", arm_s(arm));
                        assert!(r["sp1"]["why"] == "no_cell" && r["sp1"]["grp"] == "out" && r["tip"].as_u64() == Some(MB), "{r}");
                    }
                    let (pr, ln, fe) = slot_table(&v);
                    println!("PLANTEST tx {f} {:8} {:4}: NO CELL = today's sending ({} tries shown): CU limit 110000, (price, Jito tip) x tries {pr:?}, lanes {ln:?}, fees if all fail {fe}", LT[lt], arm_s(arm), v.len());
                    continue;
                };
                let mut seq = Vec::new();
                for (i, r) in v.iter().enumerate() {
                    let (_, price, tip) = c.step(i as u32, true).unwrap();
                    let price = price.unwrap();
                    let lane_name = r["path"].as_str().unwrap();
                    // the plan's lane for this try: its list, turned by the try's number and the window
                    let want_lane = &c.lanes.as_ref().unwrap()[(r["n"].as_u64().unwrap() as usize + id as usize) % c.lanes.as_ref().unwrap().len()];
                    assert_eq!(lane_name, want_lane, "{f} {cl} try {i}: the plan's lane");
                    let lane = turn.next(&t, lane_name);
                    let jito = (tip > 0).then(|| (jt::account(r["n"].as_u64().unwrap() + id * 3), tip));
                    let (sig, bytes) = want(&w0, r, 110_000, price, lane, jito);
                    assert_eq!((r["sig"].as_str().unwrap(), r["bytes"].as_u64()), (&sig[..], Some(bytes as u64)), "{f} {cl} {} try {i}: {r}", arm_s(arm));
                    assert_eq!((r["cu"].as_u64(), r["cu_price"].as_u64(), r["tip"].as_u64(), r["sp1"]["tip"].as_u64().unwrap_or(0), r["sp1"]["price"].as_u64(), r["sp1"]["on"].as_bool(), r["sp1"]["grp"].as_str(), r["sp1"]["ab"].as_str()),
                        (Some(110_000), Some(price), Some(MB + tip), tip, Some(price), Some(true), Some("plan"), Some("odd")), "{r}");
                    assert!(r["sp1"].get("tip_capped").is_none() && r["sp1"].get("tip_no").is_none() && r["sp1"].get("late").is_none(), "{r}");
                    // a tip is ONE transfer of 49 bytes behind everything else: without it the same try is 49 bytes shorter
                    if tip > 0 { assert_eq!(want(&w0, r, 110_000, price, lane, None).1 + 49, bytes); }
                    seq.push(format!("{}{}@{}", price, if tip > 0 { format!("+tip {tip}") } else { String::new() }, lane_name.trim_end_matches("-ps")));
                }
                let (pr, ln, fe) = slot_table(&v);
                // the plan's own table
                let (wp, wl): (Vec<((u64, u64), usize)>, Vec<(&str, usize)>) = match lt {
                    0 => (vec![((50_000, 0), 3), ((85_633, 0), 3), ((385_466, 0), 3), ((389_675, 0), 3)], vec![("flashblock-ps", 8), ("speedlanding-ps", 4)]),
                    1 => (vec![((1_000, 0), 1), ((1_000, 20_000), 2), ((1_000, 110_000), 2), ((1_000, 250_000), 2), ((1_000, 500_000), 2), ((1_000, 1_000_000), 2), ((1_000, 2_500_000), 2)], vec![("astralane-ps", 1), ("flashblock-ps", 8), ("speedlanding-ps", 4)]),
                    _ => (vec![((1_000, 0), 13)], vec![("astralane-ps", 1), ("flashblock-ps", 8), ("speedlanding-ps", 4)]),
                };
                assert_eq!((pr.clone(), ln.iter().map(|x| (x.0.as_str(), x.1)).collect::<Vec<_>>()), (wp, wl), "{f} {cl} {}", arm_s(arm));
                // the engine's own record of the slot
                let s = &t.ev("sp1_slot", id)[0];
                assert_eq!((s["tries"].as_u64(), s["fee"].as_u64(), s["mode"].as_str(), s["on"].as_bool(), s["grp"].as_str(), s["lt"].as_str(), s["arm"].as_str()), (Some(n as u64), Some(fe), Some("live"), Some(true), Some("plan"), Some(LT[lt]), Some(arm_s(arm))), "{s}");
                let lm: Vec<(String, usize)> = { let mut x: Vec<(String, usize)> = s["lanes"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_u64().unwrap() as usize)).collect(); x.sort(); x };
                assert_eq!(lm, ln);
                if lt == 1 { assert_eq!((s["tip_max"].as_u64(), s["floors"].as_u64(), s["tips"].as_array().unwrap().len()), (Some(2_500_000), Some(6), 7), "{s}"); } else { assert!(s.get("tips").is_none() && s.get("floors").is_none()); }
                println!("PLANTEST tx {f} {:8} {:4}: {} tries, CU limit 110000 | (price, Jito tip) x tries {pr:?} | lanes {ln:?} | fees if all {} fail {fe} lamports (sp1_slot: fee {}, fee_today {} for {} tries of today, extra {}) | bytes {:?}",
                    LT[lt], arm_s(arm), v.len(), v.len(), s["fee"], s["fee_today"], s["tries_today"], s["extra"], count(v.iter().map(|r| r["bytes"].as_u64().unwrap())));
                if arm == 0 { println!("PLANTEST order {f} {:8}: {}", LT[lt], seq.join(" | ")); }
            }
        }
        // THE CONTROL, an EVEN window under "sp1_ab": "odd": today's transactions, nothing of the plan but the record (grp "today"); the first 6 slots send 12 a slot
        for (lt, cl, price) in [(0usize, "AgaveBam", 50_000u64), (1, "HarmonicFiredancer", 50_000), (2, "JitoLabs", 1_000)] {
            id += 1; if id % 2 == 1 { id += 1; }
            let slot = at(Z, lt, 40);
            let w0 = t.win(id, 0, slot, true);
            let v = t.alone(id, 0, slot, true, 12);
            for r in &v {
                let lane = turn.next(&t, r["path"].as_str().unwrap());
                assert_eq!(r["sig"].as_str().unwrap(), want(&w0, r, 110_000, price, lane, None).0, "{f} {cl} even window: today's try");
                let covered = f == "beat1" || lt != 0;
                assert_eq!((r["sp1"]["grp"].as_str(), r["sp1"]["on"].as_bool(), r["sp1"].get("tip").is_none(), r["tip"].as_u64()), (Some(if covered { "today" } else { "out" }), Some(false), true, Some(MB)), "{r}");
            }
            let (pr, ln, fe) = slot_table(&v);
            println!("PLANTEST tx {f} {:8} EVEN window (today's sending, the control; 12 a slot in a window's first 6 slots, then 6): {} tries, CU limit 110000 | (price, Jito tip) x tries {pr:?} | lanes {ln:?} | fees if all fail {fe} (6 tries: {})", LT[lt], v.len(), fe / 2);
        }
        t.end();
    }
    // HARMTIP8, r147 / r148's plan, the same Harmonic slot (its odd windows): 8 tries at 1,000 with 8 tips to 1.0 M on today's Harmonic route
    let p = harmtip8();
    let mut t = th148(cfg148(&[]), [None; 3]).await;
    put(&t.p.sh, Some(st104(true, Ab::Odd, &p, 1_000_000)));
    let mut turn = Turn::default();
    let (id, slot) = (10_409_001u64, at(Z, 1, 60));
    let w0 = t.win(id, 0, slot, true);
    let v = t.alone(id, 0, slot, true, 8);
    for r in &v {
        let lane = turn.next(&t, r["path"].as_str().unwrap());
        let tip = r["sp1"]["tip"].as_u64().unwrap();
        assert_eq!(r["sig"].as_str().unwrap(), want(&w0, r, 110_000, 1_000, lane, Some((jt::account(r["n"].as_u64().unwrap() + id * 3), tip))).0);
    }
    let (pr, ln, fe) = slot_table(&v);
    println!("PLANTEST tx harmtip8 harmonic t2  (today's plan in odd windows): {} tries, CU limit 110000 | (price, Jito tip) x tries {pr:?} | lanes {ln:?} (today's Harmonic route) | fees if all fail {fe}", v.len());
    assert_eq!((v.len(), fe, pr.iter().map(|x| x.0.1).max()), (8, 8 * 5_110, Some(1_000_000)));
    t.end();
    lat::test_book(0, None);
}

fn hset(n: u8) -> g43m::HSet {
    let mut hs = g43m::HSet::default();
    for i in 0..n { hs.f[i as usize] = ([0xA0 + i; 32], 9_000_000 + i as u32, [0xB0 + i; 32]); }
    hs.n = n; hs.why = g43m::WHY_OK; hs.t_snap = arbx::fast::mono_ns();
    hs
}
/// our guard program's floors as r148 carries them (CROWDEXIT live: max_viol 2, our wallet through the allowlist account)
fn g43(n: usize) -> g43m::G43 {
    g43m::G43 { mode: g43m::Mode::Holders, program: arbx::tx::pk(super::super::super::ps68_cx::PROGRAM_DEF), n, theta: 0.9, max_leavers: 2, min_pct: 0.3, ab: false, allowlist: Some(arbx::tx::pk("GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp")), max_age_ms: 600_000, curve_deep: None, floor_rearm: true }
}
/// THE REAL SIZE: a T2 try with CROWDEXIT's live set of 8 floors, as r148 sends it. BAM and Jito cells: 8 floors, today's bytes; the Harmonic cell ("floors": 6):
/// 6 floors on EVERY try of the slot, the untipped one too; the 2,500,000 tip is in the try and the try fits one packet
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip104_plantest_floors_at_the_real_size() {
    let _g = locks();
    let _h = ps79_cx2::Hold::take();
    const Z: u64 = 1_050_000;
    book(Z);
    let p = file("beat1");
    let mut t = th148(cfg148(&[]), [None; 3]).await;
    put(&t.p.sh, Some(st104(true, Ab::Odd, &p, 2_500_000)));
    let user = key().verifying_key().to_bytes();
    let mut turn = Turn::default();
    for (k, (lt, floors)) in [(0usize, 8u64), (1, 6), (2, 8)].into_iter().enumerate() {
        let (id, slot) = (10_410_001 + 2 * k as u64, at(Z, lt, 10));
        let c = p.arm("t2").unwrap().cells[lt].clone().unwrap();
        let n = c.tries.unwrap() as usize;
        let (g, h) = (g43(8), hset(8));
        ps79_cx2::test_live_set(id, Some(Arc::new(CxLive { g: g.clone(), h, nosnap: false, ga: None })));
        let w0 = t.win(id, 0, slot, true);
        let v = t.alone(id, 0, slot, true, n);
        ps79_cx2::test_live_set(id, None);
        for (i, r) in v.iter().enumerate() {
            let (_, price, tip) = c.step(i as u32, true).unwrap();
            let nf = r["crowdexit2"]["n_floors"].as_u64().unwrap();
            assert_eq!((nf, r["sp1"]["tip"].as_u64().unwrap_or(0)), (floors, tip), "{} try {i}: {r}", LT[lt]);
            assert!(r["bytes"].as_u64().unwrap() <= 1232 && r["sp1"].get("tip_no").is_none(), "{r}");
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            let gi = g.ix_ga(user, r["deadline"].as_u64().unwrap(), &h, nf as usize, None, None);
            let jito = (tip > 0).then(|| (jt::account(r["n"].as_u64().unwrap() + id * 3), tip));
            assert_eq!(r["sig"].as_str().unwrap(), want_g(&w0, r, 110_000, price.unwrap(), lane, jito, gi).0, "{} try {i}", LT[lt]);
        }
        println!("PLANTEST floors beat1 {:8} t2 with CROWDEXIT's 8 floors live: floors on the tries {:?}, bytes {:?} (test token; the lookup table off; the run's loaded-data-limit instruction is not in a test try)", LT[lt],
            count(v.iter().map(|r| (r["crowdexit2"]["n_floors"].as_u64().unwrap(), r["sp1"]["tip"].as_u64().unwrap_or(0) > 0))), count(v.iter().map(|r| r["bytes"].as_u64().unwrap())));
    }
    t.end();
    lat::test_book(0, None);
}

// ---------------------------------------------------------------------------------------------------------------- 3. the keys
fn ctx148(tag: &str) -> Ctx {
    let (p, atx, orx) = PsLive::for_test(cfg148(&[]), [0x5A; 32]);
    let dir = std::env::temp_dir().join(format!("dip104_{}_{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = Ctx { p, atx, orx, recs: Vec::new(), lines: Vec::new(), seq: 0, dir };
    c.drain();
    c.recs.clear(); c.lines.clear();
    c
}
/// the real file's bytes into the test's folder (as it would be copied to /root/dip/plans); -> its path
fn copy(c: &Ctx, n: &str) -> String { let f = c.dir.join(format!("{n}.json")); std::fs::write(&f, bytes_of(n)).unwrap(); f.display().to_string() }
fn say(c: &Ctx, from: usize, what: &str) { for l in &c.lines[from..] { println!("PLANTEST keys [{what}] {}", l.trim()); } }

/// THE SWITCH as PLAN.md 2.3 writes it, on an engine that runs harmtip8 live in odd windows (r148 now): log first, the new file, the caps, then live.
/// What each key does; what a refused file, a typo and a key left out do
#[test]
fn dip104_plantest_keys_and_the_switch() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = ctx148("keys");
    let (h8, b1, b1f) = (copy(&c, "harmtip8"), copy(&c, "beat1"), copy(&c, "beat1_free"));
    let now148 = format!("\"sp1_plan\": \"{h8}\", \"sp1_plan_sha256\": \"{HARMTIP8}\", \"tip_cap\": 1000000, \"tip_ab\": \"off\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.3");
    // r148 as it runs: log at the start, then live
    c.keys(&format!("\"sp1\": \"log\", {now148}"));
    c.keys(&format!("\"sp1\": \"live\", {now148}"));
    let t8 = c.g().f[0].tag;
    assert_eq!((c.st(), c.g().k.cap, c.g().k.tip.cap), (Some((true, Ab::Odd, vec![t8])), 300_000_000, 1_000_000));
    assert!(t8.starts_with("harmtip8@091f054c"));
    // STEP 1 of the plan: "sp1": "log"
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"log\", {now148}"));
    assert_eq!(c.st(), Some((false, Ab::Odd, vec![t8])));
    say(&c, n, "1: sp1 log");
    // STEP 2: the new file, its sha256, odd, the two caps, still log: the engine names beat1
    let new = format!("\"sp1_plan\": \"{b1}\", \"sp1_plan_sha256\": \"{}\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.45, \"tip_cap\": 2500000, \"tip_ab\": \"off\"", FILES[0].1);
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"log\", {new}"));
    let tb = c.g().f[0].tag;
    assert_eq!((tb, c.st(), c.g().k.cap, c.g().k.tip.cap, c.g().k.tip.ab), ("beat1@890bb9eb", Some((false, Ab::Odd, vec!["beat1@890bb9eb"])), 450_000_000, 2_500_000, false));
    let r = c.ev("sp1_plan").pop().unwrap();
    assert!(r["ok"] == true && r["tag"] == "beat1@890bb9eb" && r["sha256"] == FILES[0].1, "{r}");
    assert!(c.lines[n..].iter().any(|l| l.contains("SEND PLAN FILE A \"beat1@890bb9eb\"")) && c.lines[n..].iter().any(|l| l.contains("SEND PLAN LOG: recorded, every try as today") && l.contains("Jito tips at most 2500000 lamports a try, paid by fills only") && l.contains("cap 0.450 SOL")), "{:?}", &c.lines[n..]);
    say(&c, n, "2: the file and the caps, log");
    // STEP 3: live. Not held: the run's first read was long ago
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"live\", {new}"));
    assert_eq!((c.st(), c.g().held, c.g().budget, c.g().eff.0), (Some((true, Ab::Odd, vec![tb])), false, false, M3::Live));
    assert!(c.lines[n..].iter().any(|l| l.contains("SEND PLAN LIVE in ODD windows (even ones as today: the control)") && l.contains("plan A \"beat1@890bb9eb\"")), "{:?}", &c.lines[n..]);
    say(&c, n, "3: live");
    // what the sender is given: live, odd, the plan, tips cut at 2,500,000; odd windows the plan, even windows today
    let st = c.p.sh.f47.sp1.st.lock().unwrap().clone().unwrap();
    assert_eq!((st.live, st.ab, st.tip.cap, st.tip.ab, st.tip.floors, st.ab.of(7), st.ab.of(8)), (true, Ab::Odd, 2_500_000, false, 6, (0, true), (0, false)));
    // THE STATUS RECORD AND LINE (each minute)
    c.p.bh90.sp1.status_at_zero(); c.p.sp1_tick(); c.drain();
    let s = c.ev("sp1_status").pop().unwrap();
    assert_eq!((s["mode"].as_str(), s["asked"].as_str(), s["ab"].as_str(), s["fee_cap"].as_f64(), s["plans"][0]["tag"].as_str(), s["tips"]["keys"]["tip_cap"].as_u64()), (Some("live"), Some("live"), Some("odd"), Some(0.45), Some("beat1@890bb9eb"), Some(2_500_000)), "{s}");
    println!("PLANTEST keys [status] {}", c.lines.last().unwrap().trim());

    // ---- A REFUSED FILE KEEPS THE OLD PLAN, in the mode the key says. Back to harmtip8 live, then every way the switch can go wrong
    c.keys(&format!("\"sp1\": \"log\", {now148}")); c.keys(&format!("\"sp1\": \"live\", {now148}"));
    assert_eq!(c.st(), Some((true, Ab::Odd, vec![t8])));
    let bad_sha = FILES[0].1.replace("890b", "890c");
    for (what, keys, why) in [
        ("the new path with the OLD sha256 (one line forgotten)", format!("\"sp1\": \"live\", \"sp1_plan\": \"{b1}\", \"sp1_plan_sha256\": \"{HARMTIP8}\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.45, \"tip_cap\": 2500000, \"tip_ab\": \"off\""), "its sha256 is 890bb9eb"),
        ("a sha256 with one wrong digit", format!("\"sp1\": \"live\", \"sp1_plan\": \"{b1}\", \"sp1_plan_sha256\": \"{bad_sha}\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.45, \"tip_cap\": 2500000, \"tip_ab\": \"off\""), "its sha256 is 890bb9eb"),
        ("a path that is not there (the file was not copied)", format!("\"sp1\": \"live\", \"sp1_plan\": \"{b1}.missing\", \"sp1_plan_sha256\": \"{}\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.45, \"tip_cap\": 2500000, \"tip_ab\": \"off\"", FILES[0].1), "No such file"),
    ] {
        let (n, e0) = (c.lines.len(), c.g().ctl_errors);
        c.keys(&keys);
        let r = c.ev("sp1_plan").pop().unwrap();
        assert!(r["ok"] == false && r["in_use"] == t8 && r["err"].as_str().unwrap().contains(why) && c.g().ctl_errors == e0 + 1, "{what}: {r}");
        // harmtip8 stays IN FORCE and LIVE, now with the new caps (they are keys of their own: read before the file)
        assert_eq!((c.st(), c.g().k.cap, c.g().k.tip.cap), (Some((true, Ab::Odd, vec![t8])), 450_000_000, 2_500_000), "{what}");
        assert!(c.lines[n..].iter().any(|l| l.contains("SEND PLAN FILE A REFUSED") && l.contains("the plan \"harmtip8@091f054c\" stays")), "{:?}", &c.lines[n..]);
        say(&c, n, &format!("refused: {what}"));
        c.p.bh90.sp1.status_at_zero(); c.p.sp1_tick(); c.drain();
        let s = c.ev("sp1_status").pop().unwrap();
        assert!(s["plans"][0]["tag"] == t8 && s["plans"][0]["err"].as_str().unwrap().contains(why) && s["mode"] == "live", "the status keeps saying which plan runs, and the file's error: {s}");
        c.keys(&format!("\"sp1\": \"live\", {now148}"));
    }
    // ---- TYPOS
    // a misspelled key that starts with sp1 / tip_ / send_plan: refused aloud, the old value stays
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"live\", {now148}, \"sp1_feecap\": 0.45, \"tip_cap_lamports\": 2500000"));
    assert!(c.lines[n..].iter().any(|l| l.contains("\"sp1_feecap\" REFUSED")) && c.lines[n..].iter().any(|l| l.contains("\"tip_cap_lamports\" REFUSED")) && c.g().k.cap == 300_000_000 && c.g().k.tip.cap == 1_000_000, "{:?}", &c.lines[n..]);
    say(&c, n, "typo: sp1_feecap, tip_cap_lamports");
    // a value out of its range: refused aloud, the old value stays
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"live\", {}", now148.replace("\"tip_cap\": 1000000", "\"tip_cap\": 2500001").replace("0.3", "45")));
    assert!(c.lines[n..].iter().any(|l| l.contains("\"tip_cap\" REFUSED")) && c.lines[n..].iter().any(|l| l.contains("\"sp1_fee_cap\" REFUSED")) && c.g().k.cap == 300_000_000 && c.g().k.tip.cap == 1_000_000, "{:?}", &c.lines[n..]);
    say(&c, n, "out of range: tip_cap 2500001, sp1_fee_cap 45");
    // a misspelled MODE or A/B value: refused, the old one stays (live stays live, odd stays odd)
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"lvie\", {}", now148.replace("\"odd\"", "\"Odd\"")));
    assert_eq!(c.st(), Some((true, Ab::Odd, vec![t8])));
    say(&c, n, "typo: sp1 lvie, sp1_ab Odd");
    // A KEY WHOSE NAME DOES NOT START WITH sp1 / tip_ / send_plan IS NOT SEEN BY THIS PART: "tipcap" changes nothing and nothing is said here
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"live\", {now148}, \"tipcap\": 2500000, \"sp_ab\": \"off\""));
    assert!(c.lines.len() == n && c.g().k.tip.cap == 1_000_000 && c.st().unwrap().1 == Ab::Odd, "{:?}", &c.lines[n..]);
    println!("PLANTEST keys [typo: tipcap, sp_ab] NOTHING is said by the send plan and nothing changes: the key is not one of its names");
    // ---- A KEY LEFT OUT IS ITS DEFAULT, NOT ITS OLD VALUE: without "sp1_ab" the plan runs in EVERY window; without "tip_cap" a tip is cut at 500,000; without
    // "sp1_fee_cap" the cap is 0.3
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"live\", \"sp1_plan\": \"{b1}\", \"sp1_plan_sha256\": \"{}\"", FILES[0].1));
    assert_eq!((c.st(), c.g().k.cap, c.g().k.tip.cap), (Some((true, Ab::Off, vec![tb])), 300_000_000, 500_000));
    assert!(c.lines[n..].iter().any(|l| l.contains("SEND PLAN LIVE in every window") && l.contains("Jito tips at most 500000 lamports")), "{:?}", &c.lines[n..]);
    say(&c, n, "keys left out: sp1_ab, tip_cap, sp1_fee_cap");
    // ---- the second plan of PLAN.md 2.7: odd = beat1, even = beat1_free
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"live\", {}, \"sp1_plan_b\": \"{b1f}\", \"sp1_plan_b_sha256\": \"{}\"", new.replace("\"odd\"", "\"ab\""), FILES[1].1));
    let st = c.st().unwrap();
    assert_eq!((st.0, st.1, st.2.clone()), (true, Ab::Two, vec!["beat1@890bb9eb", "beat1-free@82a1503d"]));
    say(&c, n, "2.7: sp1_ab ab with beat1_free as plan B");
    // ---- THE STOP LINE: "sp1": "log"
    let n = c.lines.len();
    c.keys(&format!("\"sp1\": \"log\", {new}"));
    assert_eq!(c.st().unwrap().0, false);
    say(&c, n, "the stop line: sp1 log");
    // ---- A LIVE AT A RUN'S FIRST READ IS HELD (a restart with the file still saying live)
    let mut c = ctx148("keys2");
    let b1 = copy(&c, "beat1");
    let new = format!("\"sp1_plan\": \"{b1}\", \"sp1_plan_sha256\": \"{}\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.45, \"tip_cap\": 2500000, \"tip_ab\": \"off\"", FILES[0].1);
    c.keys(&format!("\"sp1\": \"live\", {new}"));
    assert!(c.g().held && !c.st().unwrap().0 && c.lines.iter().any(|l| l.contains("HELD (live at the first read)")));
    say(&c, 0, "a new run that starts with live in the file");
}

/// THE MONEY OF THE CAP: every failed planned try's fee above what today's sending would have paid in its place counts; a fill's Jito tip counts too; savings
/// never count back. 0.45 reached: back to log at once, said, an alert's worth. How many BAM slots that is
#[test]
fn dip104_plantest_fee_cap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5A; 32]);
    let mut c = ctx148("cap");
    let b1 = copy(&c, "beat1");
    let new = format!("\"sp1_plan\": \"{b1}\", \"sp1_plan_sha256\": \"{}\", \"sp1_ab\": \"odd\", \"sp1_fee_cap\": 0.45, \"tip_cap\": 2500000, \"tip_ab\": \"off\"", FILES[0].1);
    c.keys(&format!("\"sp1\": \"log\", {new}")); c.keys(&format!("\"sp1\": \"live\", {new}"));
    let tag = c.g().f[0].tag;
    // one BAM slot of beat1, all 12 landed and failed, in the place of today's 6 tries at 50,000 (a window after its first 6 slots) and of today's 12 (its first 6 slots)
    let pat = [50_000u64, 85_633, 385_466, 389_675, 50_000, 85_633, 385_466, 389_675, 50_000, 85_633, 385_466, 389_675];
    let plan_fee: u64 = pat.iter().map(|p| fee(110_000, *p)).sum();
    assert_eq!(plan_fee, 3 * (10_500 + 14_420 + 47_402 + 47_865));
    let mut w = 1u64;
    for (today, want_extra) in [(6u32, plan_fee - 63_000), (12, plan_fee - 126_000)] {
        let share = sp::today_share(10_500, sp::interval(SLOT216, 12), sp::interval(SLOT216, today));
        let (e0, s0) = (c.g().extra, c.g().saved);
        for (i, p) in pat.iter().enumerate() { let s = c.tri(t94(w, i as u32 + 1, 900 + w, G_PLAN, tag, *p, share)); c.fails(s, 901 + w, 100 + i as u64); }
        // (the cheap step's three tries cost less than their share of today's 6: a saving, counted apart)
        let (extra, saved) = (c.g().extra - e0, c.g().saved - s0);
        assert_eq!(extra as i64 - saved as i64, want_extra as i64, "today {today} tries");
        println!("PLANTEST cap one BAM slot of beat1, every try landed and failed: {plan_fee} lamports; today's {today} tries: {}; the cap counts {extra} (and {saved} saved, never counted back); 0.45 SOL = {} such slots", today as u64 * 10_500, 450_000_000 / extra.max(1));
        w += 2;
    }
    // a Harmonic slot: 13 x 5,110 in the place of today's 8.4 tries at 50,000: nothing into the cap; a FILL's Jito tip goes into it
    // a Harmonic try stands for 6/13 of one of today's 10,500-lamport tries (4,846): its 5,110 fee is 264 above that
    let e0 = c.g().extra;
    let sh_h = sp::today_share(10_500, sp::interval(SLOT216, 13), sp::interval(SLOT216, 6));
    let mut t = t94(w, 1, 950, G_PLAN, tag, 1_000, sh_h);
    (t.lt, t.x) = (1, T96 { on: true, plan: 2_500_000, tip: 2_500_000, nf: 6, ..Default::default() });
    let s = c.tri(t); c.fails(s, 951, 5);
    assert_eq!((c.g().extra - e0, c.p.st.tips, c.g().tip.paid), (5_110 - sh_h, 0, 0), "a failed try with the 2.5 M tip: its 5,110-lamport fee, no tip");
    let e1 = c.g().extra;
    t.w = w + 2; c.tri(t);
    let mut v = serde_json::json!({"ev": "presend_live_fill", "w": w + 2, "n": 1}); c.p.sp1_rec(&mut v); c.p.sp1_tick(); c.drain();
    assert_eq!((c.g().extra - e1, c.g().tip.paid, v["sp1"]["tip"].as_u64()), (2_500_000, 2_500_000, Some(2_500_000)), "a fill's Jito tip is counted INTO sp1_fee_cap");
    println!("PLANTEST cap a failed Harmonic try with the 2,500,000 tip costs its 5,110-lamport fee and no tip (the cap counts {} of it: today's share of a try there is {sh_h}); a FILL's tip (2,500,000) is counted into sp1_fee_cap", 5_110 - sh_h);
    // the cap: dear BAM tries until 0.45 is reached
    let share = sp::today_share(10_500, sp::interval(SLOT216, 12), sp::interval(SLOT216, 6));
    let (mut n, e1) = (0u64, c.g().extra);
    while c.g().eff.0 == M3::Live { n += 1; assert!(n < 100_000); let s = c.tri(t94(1_001, n as u32, 2_000 + n / 12, G_PLAN, tag, 389_675, share)); c.fails(s, 2_001 + n / 12, n % 1_000); }
    assert!(c.g().extra >= 450_000_000 && c.g().extra - (47_865 - share) < 450_000_000 && c.g().budget && !c.st().unwrap().0);
    assert!(c.lines.iter().any(|l| l.contains("SEND PLAN CAP REACHED") && l.contains("back to LOG")) && c.ev("sp1_budget").len() == 1);
    println!("PLANTEST cap reached after {n} more failed tries at 389,675 ({} lamports each above today's share {share}; before them {:.6} SOL was counted): {}", 47_865 - share, e1 as f64 / 1e9, c.lines.iter().rev().find(|l| l.contains("CAP REACHED")).unwrap().trim());
    // "live" in the file again: stays at log until the key reads log, then live, with a HIGHER cap
    c.keys(&format!("\"sp1\": \"live\", {new}")); assert!(!c.st().unwrap().0);
    c.keys(&format!("\"sp1\": \"log\", {new}")); c.keys(&format!("\"sp1\": \"live\", {new}")); c.p.sp1_tick(); c.drain();
    assert!(!c.st().unwrap().0 && c.g().budget, "the same cap: at log again at once");
    c.p.bh90.sp1.status_at_zero(); c.p.sp1_tick(); c.drain();
    println!("PLANTEST cap [status after the cap] {}", c.lines.iter().rev().find(|l| l.starts_with("SP1 status")).unwrap().chars().take(260).collect::<String>());
    if let Ok(f) = std::env::var("DIP104_STATUS") { std::fs::write(f, c.ev("sp1_status").iter().map(|x| x.to_string() + "\n").collect::<String>()).unwrap(); }
}

// ---------------------------------------------------------------------------------------------------------------- 4. the lanes' rate limits
/// `wins`: (id, leader type) T2 windows that send for `slots` slots of 216 ms from now, all at once. -> per window: tries per slot; and the tries by lane;
/// what was not sent, by reason; the most tries any lane had in one second
struct Rate { per_slot: Vec<Vec<usize>>, lanes: Vec<(String, usize)>, moved: usize, not_sent: Vec<(String, u64)>, peak: Vec<(String, usize)>, due: u64 }
fn rate_run(t: &mut Th, base: u64, wins: &[(u64, usize)], slots: u64) -> Rate {
    let sh = t.sh();
    // (the test's blockhash stays fresh: the sender refuses one older than 20 s)
    if let Some(b) = BLOCKHASH_CACHE.lock().unwrap().as_mut() { b.1 = Instant::now(); }
    let skips0 = sh.skips.lock().unwrap().clone();
    let s0 = wins.iter().map(|w| at(base, w.1, 10)).collect::<Vec<_>>();
    for ((id, lt), s) in wins.iter().zip(&s0) {
        let w = t.win(*id, 0, *s, true);
        let _ = lt;
        let now = arbx::fast::mono_ns();
        t.push(SWin { st_ns: now, en_slot: *s + slots + 5, pace: pl::Pace::with_front(now, 6, SLOT216, Some((6, 12))), ..w });
    }
    let t0 = Instant::now();
    for k in 0..slots {
        // (all the windows of a run stand on leaders of one type here, so one slot counter serves them)
        sh.slot.store(s0[0] + k, Ordering::Relaxed);
        while t0.elapsed() < Duration::from_nanos((k + 1) * SLOT216) { t.drain(); std::thread::sleep(Duration::from_micros(500)); }
    }
    sh.wins.lock().unwrap().clear();
    t.run(5);
    let mut all = Vec::new();
    let per_slot = wins.iter().map(|(id, _)| { let v = t.tries(*id); let r = (0..slots).map(|k| v.iter().filter(|r| r["slot"] == s0[0] + k).count()).collect(); all.extend(v); r }).collect();
    let skips = sh.skips.lock().unwrap().clone();
    let mut not_sent: Vec<(String, u64)> = skips.iter().map(|(k, v)| (k.to_string(), v - skips0.get(k).copied().unwrap_or(0))).filter(|x| x.1 > 0).collect();
    not_sent.sort();
    let lanes = count(all.iter().map(|r| r["path"].as_str().unwrap().to_string()));
    let moved = all.iter().filter(|r| r.get("path_orig").is_some()).count();
    // the busiest second of each lane (a window of 1 s moved over the tries' own times)
    let mut peak = Vec::new();
    for (l, _) in &lanes {
        let mut ts: Vec<u64> = all.iter().filter(|r| r["path"] == l.as_str()).map(|r| r["t"].as_u64().unwrap()).collect();
        ts.sort();
        let m = (0..ts.len()).map(|i| ts[i..].iter().take_while(|x| **x < ts[i] + 1_000_000_000).count()).max().unwrap_or(0);
        peak.push((l.clone(), m));
    }
    for (id, _) in wins { x90::del(*id); }
    let due = not_sent.iter().map(|x| x.1).sum::<u64>() + all.len() as u64;
    Rate { per_slot, lanes, moved, not_sent, peak, due }
}
/// THE LANES: r148's caps (130 a second in all, 40 a lane entry) and the lanes' own budgets. The budgets are in the server's config file, which this
/// test cannot read: taken from what the journals show the lanes carry at most in one second (r145 - r148: flashblock 39, speedlanding 20, astralane 5),
/// and once one lower. One plan window alone for 10 slots on each leader type; two windows at once; and today's sending for the same count
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip104_plantest_lane_rates() {
    let _g = locks();
    let was = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed);
    arbx::feeds::entries::set_slot_us(SLOT216 / 1_000);
    const Z: u64 = 1_060_000;
    book(Z);
    let p = file("beat1");
    let mut id = 10_420_001u64;
    for lim in [[Some(39u32), Some(20), Some(5)], [Some(38), Some(19), Some(4)], [None, None, None]] {
        let mut t = th148(cfg148(&[]), lim).await;
        put(&t.p.sh, Some(st104(true, Ab::Odd, &p, 2_500_000)));
        let name = |l: [Option<u32>; 3]| l.map(|x| x.map_or("none".to_string(), |v| v.to_string())).join(" / ");
        for (lt, cl) in [(0usize, "BAM"), (1, "Harmonic"), (2, "Jito")] {
            let want = if lt == 0 { 12 } else { 13 };
            // ---- one plan window alone, 10 slots
            id += 2;
            let r = rate_run(&mut t, Z, &[(id, lt)], 10);
            let sent: usize = r.per_slot[0].iter().sum();
            println!("PLANTEST rate budgets {} | {cl:8} ONE plan window, 10 slots: planned {} tries, sent {sent} ({:?} a slot) | by lane {:?}, moved to the next lane of the list {} | NOT SENT {:?} | most in one second {:?}",
                name(lim), 10 * want, r.per_slot[0], r.lanes, r.moved, r.not_sent, r.peak);
            if lim == [Some(39), Some(20), Some(5)] || lim == [None; 3] {
                // (a slot's first or last try can fall a moment to either side of the slot's edge: one more or one less in ten slots)
                assert!(sent + 1 >= 10 * want && sent <= 10 * want + 1 && r.not_sent.is_empty(), "{cl}: {sent} of {} | {:?}", 10 * want, r.not_sent);
            }
            std::thread::sleep(Duration::from_millis(1_100)); // the lanes' second runs out
            // ---- two plan windows on two coins at once (1 % of r146 / r147's sending slots had two windows)
            id += 2;
            let r = rate_run(&mut t, Z, &[(id, lt), (id + 2, lt)], 10);
            id += 2;
            let sent: usize = r.per_slot.iter().flatten().sum();
            println!("PLANTEST rate budgets {} | {cl:8} TWO plan windows at once, 10 slots: planned {} tries, sent {sent} ({:?} and {:?} a slot) | by lane {:?}, moved {} | NOT SENT {:?} (of {} due) | most in one second {:?}",
                name(lim), 20 * want, r.per_slot[0], r.per_slot[1], r.lanes, r.moved, r.not_sent, r.due, r.peak);
            std::thread::sleep(Duration::from_millis(1_100));
            // ---- a plan window and a control window (even: today's sending, 12 a slot in its first 6 slots) at once
            id += 2;
            let r = rate_run(&mut t, Z, &[(id, lt), (id + 1, lt)], 10);
            id += 2;
            let sent: usize = r.per_slot.iter().flatten().sum();
            println!("PLANTEST rate budgets {} | {cl:8} a plan window AND a control window at once, 10 slots: sent {sent} (plan {:?}, control {:?} a slot) | by lane {:?}, moved {} | NOT SENT {:?} (of {} due) | most in one second {:?}",
                name(lim), r.per_slot[0], r.per_slot[1], r.lanes, r.moved, r.not_sent, r.due, r.peak);
            std::thread::sleep(Duration::from_millis(1_100));
        }
        // ---- today: one window without any plan (an even id), 10 slots, on each leader type: what the lanes carry today
        for (lt, cl) in [(0usize, "BAM"), (1, "Harmonic"), (2, "Jito")] {
            id += 2;
            let r = rate_run(&mut t, Z, &[(id + 1, lt)], 10);
            let sent: usize = r.per_slot[0].iter().sum();
            println!("PLANTEST rate budgets {} | {cl:8} TODAY, one window (no plan), 10 slots: sent {sent} ({:?} a slot) | by lane {:?}, moved {} | NOT SENT {:?} | most in one second {:?}", name(lim), r.per_slot[0], r.lanes, r.moved, r.not_sent, r.peak);
            std::thread::sleep(Duration::from_millis(1_100));
        }
        t.end();
    }
    arbx::feeds::entries::set_slot_us(was);
    lat::test_book(0, None);
}

#[path = "dip104_best13_tests.rs"]
mod dip104_best13_tests;
