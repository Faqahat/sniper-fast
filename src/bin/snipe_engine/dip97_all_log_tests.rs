// =====================================================================================================================
// dip97 engine tests: THE THREE NEW PARTS TOGETHER in one engine: P32 ("pp1"), the send plan ("sp1", with Jito tips) and BOTH ("sr1"), all at log
//  * THE GOLDEN: all three at log, and all three "live" at the first read (held), read from ONE control file = dip92's digest once their own records are cut
//  * THE SENDER THREAD (dry) with the run's lane limits: T2's and RE-ARM's tries are the same transactions, none refused, whatever the three do beside
//    them; none of the three sends; the same while the pool stream is silent and while it floods
//  * the pool stream's memory (its queue full) and work per message, measured
// =====================================================================================================================
use super::dip65_tests::{ctl_file, cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::ps94_sp1::dip94_sp1_tests::{cfg_of, Th};
use super::*;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::feeds::clock::now_ns;
use arbx::pool::{self, synth, PTx};
use arbx::rectap::{self as rt, Kind, List};

const S: u64 = 1_000_000_000;
/// the pool P32 follows and its token; BOTH's token; two listed rivals of BOTH
const P: Pk = [0xAA; 32];
const M: Pk = [0xBB; 32];
const MB: Pk = [0xBC; 32];
const R1: Pk = [0xB1; 32];
const R2: Pk = [0xB2; 32];
fn w(k: u8) -> Pk { [k; 32] }

struct Files(std::path::PathBuf);
impl Files {
    fn new(tag: &str) -> Files { let d = std::env::temp_dir().join(format!("dip97_{}_{tag}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); Files(d) }
    fn put(&self, n: &str, b: &[u8]) -> String { let p = self.0.join(n); std::fs::write(&p, b).unwrap(); p.display().to_string() }
    /// every key of the three, all at `mode`; P32's threshold is -1 so that its model says yes to every slot the rivals' record allows
    fn keys(&self, mode: &str, plan: &str) -> String {
        let now = now_ns() / S;
        let list = self.put("list.json", serde_json::json!({"pp1_list": 1, "made": 1, "run": "t", "tape_end": now - 60, "tape_end_slot": 1, "main": {"n": 2, "w": [[pool::id(&w(1)), 0.001], [pool::id(&w(2)), 0.0008]]},
            "b": {"n": 1, "w": [[pool::id(&w(1)), 0.002]]}, "experts": {"ids": []}}).to_string().as_bytes());
        let pre = self.put("pre.bin", &arbx::seer_pre::Preload { t_ns: 1, slot: 500, day: 20802, t_slot: 20802.0 * 86400.0 + 24_600.0, days: vec![(20801, 200), (20802, 400)], events: vec![], dip: vec![], dip_today: vec![], creators: vec![], untraded: vec![], r83: vec![] }.to_bytes());
        let p = self.put("plan.json", plan.as_bytes());
        format!(r#""pp1": "{mode}", "pp1_model": "{}/testdata/dip95/pp1_model.json", "pp1_list": "{list}", "pp1_thr": -1.0, "pp1_grace_ms": 5, "pp1_stale_ms": 400, "pp1_gap_slots": 2,
            "sp1": "{mode}", "sp1_plan": "{p}", "sp1_plan_sha256": "{}", "tip_ab": "tries", "tip_cap": 400000, "sr1": "{mode}", "sr1_need": "both", "sr1_preload": "{pre}", "rec_preload": "/nonexistent/rec_list.json""#,
            env!("CARGO_MANIFEST_DIR"), arbx::sendplan::sha256_hex(plan.as_bytes()))
    }
}
impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// a golden pass without what the three parts write about themselves: the union of dip93's, dip94's and dip95's own cuts. -> (lines, cut)
fn cut(p: Vec<(u8, Vec<String>)>) -> (Vec<(u8, Vec<String>)>, [usize; 3]) {
    let mut own = [0usize; 3];
    let v = p.into_iter().map(|(t, lines)| (t, lines.into_iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") {
            let v: serde_json::Value = serde_json::from_str(j).unwrap();
            assert!(v["kind"] != "sr1" && v["kind"] != "rec1" && v["kind"] != "pp1", "nothing of the three on the machinery: {j}");
            let (e, has) = (v["ev"].as_str().unwrap_or(""), |k: &str| v.get(k).is_some());
            let i = if e.starts_with("pp1_") || has("dip95") { 0 } else if e.starts_with("sp1_") || has("dip94") { 1 }
                else if ["sr1_", "rec1_", "rec_"].iter().any(|k| e.starts_with(k)) || ["dip90", "dip91", "dip92", "dip93"].iter().any(|k| has(k)) { 2 } else { 3 };
            if i < 3 { own[i] += 1; return None; }
            let mut x = j.to_string();
            for k in ["rec", "rec_wh", "sp1"] { x = cut_key(&x, k).unwrap_or(x); }
            Some(format!("R {x}"))
        } else if let Some(j) = l.strip_prefix("F ") {
            let mut x = j.to_string();
            for k in ["dip91_rec", "dip92_recon", "dip90_seer", "dip94_sp1", "dip95_pool"] { x = cut_key(&x, k).unwrap_or(x); }
            Some(format!("F {x}"))
        } else if l.starts_with("L ") {
            let any = |v: &[&str]| v.iter().any(|k| l.contains(k));
            if any(&["LEDGER MODES dip95", "L PP1 status", "L   PP1 "]) { own[0] += 1; return None; }
            if any(&["LEDGER MODES dip94", "L SP1 status", "L   SEND PLAN"]) { own[1] += 1; return None; }
            if any(&["LEDGER MODES dip90", "LEDGER MODES dip91", "LEDGER MODES dip92", "LEDGER MODES dip93"]) || ["L SR1 status", "L BOTH status", "L REC1 status", "L REC status", "L   REC ", "L   SEER", "L   BOTH"].iter().any(|k| l.starts_with(k)) { own[2] += 1; return None; }
            let mut x = l.clone();
            if let Some(i) = x.find(" | SR1 ") { let rest = x[i + 3..].find(" | ").map(|k| x[i + 3 + k..].to_string()).unwrap_or_default(); x = format!("{}{rest}", &x[..i]); }
            Some(x)
        } else { Some(l) }
    }).collect())).collect();
    (v, own)
}

/// THE GOLDEN: the three together at log, and held at log, change no other record, line, shadow record or total of the parity tapes
#[test]
fn dip97_golden_the_three_at_log_and_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let f = Files::new("gold");
    let plan = r#"{"name": "g", "arms": {"t2": {"when": "all", "harmonic": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}], "jito_tip": 150000, "floors": 6}, "default": {"tries": 14, "prices": [{"cu_price": 420000, "n": 14}]}},
        "ra": {"when": "all", "default": {"tries": 14, "prices": [{"cu_price": 420000, "n": 14}]}}}}"#;
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let (d0, n0, arms0, fills0) = ra_digest(&golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json"));
    assert_eq!(d0, DIP63_GOLDEN_RA, "no key: dip92 byte for byte");
    let (d, n, ..) = ra_digest(&golden_ra_lines(&with(&f.keys("off", plan))).unwrap());
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "all three off with their other keys: nothing written");
    for mode in ["log", "live"] {
        let (ps, own) = cut(golden_ra_lines(&with(&f.keys(mode, plan))).unwrap());
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip97 golden, pp1 + sp1 + sr1 {mode}: {n} lines after the cut (own records and lines out: P32 {}, send plan {}, BOTH {}; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}", own[0], own[1], own[2]);
        assert!(own.iter().all(|n| *n >= 2) && (arms, fills) == (arms0, fills0), "{own:?}");
        assert_eq!(d, DIP63_GOLDEN_RA, "the three at {mode} must not change any other record");
    }
}

/// what the pool stream does in a run
#[derive(Clone, Copy, PartialEq, Debug)]
enum How { NoKeys, Tight, Normal, Silent, Flood }
/// a run's result: T2's and RE-ARM's tries (what each IS), the skips, ms from a window's first to its last try, the main loop's us per tx
struct Res { tries: Vec<serde_json::Value>, skips: std::collections::BTreeMap<&'static str, u64>, span: Vec<f64>, build: Vec<f64>, recs: Vec<serde_json::Value>, fed: u64, dropped: u64 }

/// a try without its times and the log-only notes: the signature stands for every byte of the transaction
fn what(r: &serde_json::Value) -> serde_json::Value {
    let mut o = r.as_object().unwrap().clone();
    for k in ["t", "build_us", "write_us", "bh_age_ms", "sp1", "rec", "tag"] { o.remove(k); }
    o.into()
}
const Z: u64 = 970_000;
/// 16 slots before the first window, then four slots of each leader client
const LEAD: [&str; 4] = ["AgaveBam", "HarmonicFiredancer", "JitoLabs", "Firedancer"];
const WARM: u64 = 16;

/// one executed tx of the engine's own feed
fn exec(p: &mut PsLive, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
    let mut sig = [0x97u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes());
    let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    p.on_arrival(&a, slot);
    p.on_exec(&a, &x, slot, |m: &Pk| Some(snipe_build::launch_from_target(*m, [0xC1; 32])), &|_| false, None);
}
fn ballast(slot: u64, i: u64) -> PTx {
    PTx { slot, idx: 100 + (i % 1000) as u32, t: now_ns(), sig: { let mut s = [0u8; 64]; s[..8].copy_from_slice(&i.to_le_bytes()); s }, signer: w(200 + (i % 50) as u8), ok: false, err: Some(6004), err_ix: Some(3), fee: 5_000, evs: Vec::new(), keys: (0..32u8).map(|k| w(k ^ (i % 7) as u8)).chain([M]).collect(), tmints: vec![M] }
}

async fn run(how: How) -> Res {
    let f = Files::new(&format!("{how:?}"));
    let plan = r#"{"name": "l", "arms": {"t2": {"bam": {"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}]}, "harmonic": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}], "jito_tip": [{"lamports": 20000, "tries": 7}, {"lamports": 500000, "tries": 7}], "floors": 6},
        "jito": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}]}}, "ra": {"harmonic": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}], "jito_tip": 150000, "floors": 6}, "bam": {"tries": 14, "prices": [{"cu_price": 420000, "n": 14}]}}}}"#;
    let on = !matches!(how, How::NoKeys | How::Tight);
    let ctl = ctl_file(&format!("t97_{how:?}"), &if on { format!("{{{}}}", f.keys("log", plan)) } else { "{}".into() });
    let v: Vec<&str> = std::iter::repeat_n("AgaveBam", WARM as usize).chain(LEAD.iter().flat_map(|c| std::iter::repeat_n(*c, 4))).collect();
    lat::test_book(Z, Some(&v));
    // the lanes' own limits as in the run (flashblock 40, speedlanding 20, astralane 5 a second); Tight: what another arm that took most of them would leave
    let lim = if how == How::Tight { [Some(10), Some(5), Some(1)] } else { [Some(40), Some(20), Some(5)] };
    let mut t = Th::new(cfg_of(&["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-ann", "on", "--presend-live-wh-loss", "2:0.207", "--presend-live-wh-loss-mode", "sum", "--presend-live-ledger-control", &ctl]), lim).await;
    let mut rtx = None;
    if on {
        // everything up: SEER's tables, the plan's file, P32's threads (the test is its stream)
        let t0 = Instant::now();
        while !(t.p.sr1.core.is_some() && t.p.sh.f47.sp1.st.lock().unwrap().is_some() && t.p.pp1.feed_tx.is_some()) { t.p.sr1_tick(0); t.p.sp1_tick(); t.p.pp1_tick(); std::thread::sleep(Duration::from_millis(5)); assert!(t0.elapsed() < Duration::from_secs(20), "the three did not come up"); }
        assert!(t.p.pp1.mode == super::ps55_mh1::M3::Log && t.p.sr1_mode() == super::ps55_mh1::M3::Log && !t.p.sh.f47.sp1.st.lock().unwrap().as_ref().unwrap().live);
        let (tx, rx) = crossbeam_channel::bounded(4096);
        t.p.bh90.rec.rx = Some(rx); rtx = Some(tx);
        t.p.rec91_list_set(Ok(List { m: [(rt::head(&R1), 0.010), (rt::head(&R2), 0.007)].into_iter().collect(), made: now_ns() / S, to_slot: Z }));
    }
    let (fed, dropped, quit) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
    // P32's stream: a trade and two listed wallets' tries in each slot of the sender's clock, on its own thread as in a run
    let feeder = t.p.pp1.feed_tx.clone().map(|q| {
        let (sh, fed, dropped, quit) = (t.p.sh.clone(), fed.clone(), dropped.clone(), quit.clone());
        std::thread::spawn(move || {
            let mut st = arbx::gd::PoolSt { base: 206_900_000_000_000, quote: 85 * S, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 };
            let (mut last, mut i) = (Z, 0u64);
            let put = |x: PTx| { fed.fetch_add(1, Ordering::Relaxed); if q.try_send(Some((x, None))).is_err() { dropped.fetch_add(1, Ordering::Relaxed); } };
            let mk = |slot: u64, idx: u32, who: Pk, ok: bool, evs: Vec<Vec<u8>>| PTx { slot, idx, t: now_ns(), sig: [0; 64], signer: who, ok, err: None, err_ix: None, fee: 5_000, evs: evs.into_iter().enumerate().map(|(j, e)| (j as u8, e)).collect(), keys: vec![M], tmints: Vec::new() };
            put(mk(Z, 0, w(50), true, vec![synth::create(&P, &M, &arbx::gd::WSOL, st.base, st.quote)]));
            while !quit.load(Ordering::SeqCst) {
                let now = sh.cur_slot();
                while last < now {
                    last += 1;
                    if how == How::Silent && last >= Z + WARM { continue; }
                    let (e, s2) = synth::buy(&P, &w(60), S, 0, &st); st = s2;
                    put(mk(last, 0, w(60), true, vec![e]));
                    put(mk(last, 5, w(1), false, vec![])); put(mk(last, 6, w(2), true, vec![]));
                }
                if how == How::Flood && now >= Z + WARM { for _ in 0..2_000 { i += 1; put(ballast(now, i)); } } else { std::thread::sleep(Duration::from_millis(2)); }
            }
        })
    });
    let ev = |v: &mut u64, m: Pk, sol: u64| { let k = 30_000_000_000u128 * 1_073_000_000_000_000u128; let t0 = (k / *v as u128) as u64; *v += sol; let t1 = (k / *v as u128) as u64; TradeEvent { mint: m, sol, tok: t0 - t1, buy: true, user: [0x2F; 32], vsol: *v, vtok: t1, fbps: 95, cbps: 30 } };
    let mut vs = 30 * S;
    // the launches of P32's and BOTH's tokens on the engine's own feed
    for (k, m) in [M, MB].into_iter().enumerate() { let mut v = 30 * S; let e = ev(&mut v, m, S / 2); exec(&mut t.p, Z, 1 + k as u64, vec![e], vec![CreateEvent { mint: m, bonding_curve: snipe_build::launch_from_target(m, [0xC1; 32]).bonding_curve, user: [0xC1; 32], creator: [0xC1; 32] }]); }
    let (mut tries, mut span, mut build) = (Vec::new(), Vec::new(), Vec::new());
    let mut ids = Vec::new();
    for s in Z + 1..Z + WARM + 4 * LEAD.len() as u64 {
        // the slot's first tx on the engine's feed; BOTH's rivals try its token in every slot and SEER says yes
        exec(&mut t.p, s, 1, vec![ev(&mut vs, MB, 1_000_000)], vec![]);
        if let Some(q) = &rtx {
            for r in [R1, R2] { q.send(arbx::feeds::RecTx { slot: s, idx: 2, t_rx: now_ns(), kind: Kind::Buy, payer: rt::head(&r), keys: vec![r, MB, [0x0C; 32]] }).unwrap(); }
            t.p.rec91_drain();
            t.p.sr1.b.t_say.push(arbx::seer::Dec { mint: MB, slot: s, score: 0.01 });
        }
        for _ in 0..2 { t.p.sr1_tick(0); t.p.sp1_tick(); t.p.pp1_tick(); }
        if s < Z + WARM { t.p.sh.slot.store(s, Ordering::Relaxed); t.run(40); continue; }
        let k = s - Z - WARM;
        let (id, arm) = (9_700_000 + k, (k % 2) as u8);
        let v = t.alone(id, arm, s, true, 8);
        assert!(v.iter().all(|r| r["client"] == LEAD[(k / 4) as usize] && r["dry"] == true && r["slot"] == s), "{}", v[0]);
        ids.push(id);
        span.push((v[7]["t"].as_u64().unwrap() - v[0]["t"].as_u64().unwrap()) as f64 / 1e6);
        build.extend(v.iter().map(|r| r["build_us"].as_f64().unwrap()));
        tries.extend(v.iter().map(what));
    }
    quit.store(true, Ordering::SeqCst);
    if let Some(h) = feeder { h.join().unwrap(); }
    // the parts' end, as a run's end asks for it: P32's numbers
    let fin = t.p.pp1_finish();
    t.run(20);
    let skips = t.p.sh.skips.lock().unwrap().iter().map(|(k, v)| (*k, *v)).collect();
    assert!(t.recs.iter().filter(|r| r["ev"] == "presend_attempt").all(|r| ids.contains(&r["w"].as_u64().unwrap())), "no try but T2's and RE-ARM's");
    assert!(t.p.pp1.l_tx.is_none() && t.p.pos.is_empty() && t.p.armed.is_empty(), "P32 at log has no send thread; nothing is armed or held");
    let mut recs = std::mem::take(&mut t.recs);
    if let Some(j) = fin { recs.push(serde_json::json!({"ev": "fin", "j": j})); }
    // (dry: nothing registered, nothing sent)
    t.end();
    lat::test_book(0, None);
    let _ = std::fs::remove_file(&ctl);
    Res { tries, skips, span, build, recs, fed: fed.load(Ordering::Relaxed), dropped: dropped.load(Ordering::Relaxed) }
}

/// ONE ENGINE, ITS SENDER THREAD, ITS LANE LIMITS: P32, the send plan and BOTH at log change no T2 / RE-ARM try, refuse none and send nothing;
/// the same with P32's stream silent and with a flood on it
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip97_the_three_at_log_beside_t2_and_rearm() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let a = run(How::NoKeys).await;
    assert_eq!(a.tries.len(), 16 * 8);
    let med = |v: &[f64]| { let mut v = v.to_vec(); v.sort_by(f64::total_cmp); v[v.len() / 2] };
    let pct = |v: &[f64], q: f64| { let mut v = v.to_vec(); v.sort_by(f64::total_cmp); v[((v.len() - 1) as f64 * q) as usize] };
    let say = |n: &str, r: &Res| eprintln!("dip97 {n}: {} tries, skips {:?} | a window's 8 tries take {:.0} ms (median), building one {:.0} us (p50) {:.0} us (p95) | the pool stream: {} txs, {} dropped", r.tries.len(), r.skips, med(&r.span), pct(&r.build, 0.5), pct(&r.build, 0.95), r.fed, r.dropped);
    say("no key", &a);
    // the control: this test sees it when lanes are taken away
    let c = run(How::Tight).await;
    say("control: no key, lanes at a quarter", &c);
    assert!(c.skips != a.skips && c.tries != a.tries, "lanes with too little room must show here");
    for how in [How::Normal, How::Silent, How::Flood] {
        let b = run(how).await;
        say(&format!("three at log, stream {how:?}"), &b);
        for (k, (x, y)) in a.tries.iter().zip(&b.tries).enumerate() { assert_eq!(x, y, "{how:?}: try {k} is not the same transaction"); }
        assert_eq!((a.tries.len(), &a.skips), (b.tries.len(), &b.skips), "{how:?}: a refusal");
        assert!((med(&a.span) - med(&b.span)).abs() < 30.0, "{how:?}: the tries' pace");
        let n = |e: &str| b.recs.iter().filter(|r| r["ev"] == e).count();
        // each of the three worked, at log
        assert!(n("sr1_both_arm") >= 1 && b.recs.iter().filter(|r| r["ev"] == "sr1_both_arm").all(|r| r["mode"] == "log" && r["w"].is_null()), "BOTH decided, at log");
        // (the plan has a cell for BAM and Harmonic on both arms, for Jito on T2 only, none for Firedancer: 4 + 4 + 2 of the 16 windows)
        assert_eq!(n("sp1_slot"), 10, "the plan's slots");
        assert!(n("pp1_window_end") >= 1 && b.recs.iter().filter(|r| r["ev"] == "pp1_window_end").all(|r| r["mode"] == "log" && r["w"].is_null()), "P32 decided, at log: {}", n("pp1_window_end"));
        assert_eq!(["pp1_try", "pp1_land", "pp1_fill", "pp1_exit", "pp1_position"].iter().map(|e| n(e)).sum::<usize>(), 0, "P32 sends nothing");
        // what a silent or flooded stream does: P32 itself stops deciding, nothing else
        let j = &b.recs.iter().find(|r| r["ev"] == "fin").unwrap()["j"];
        eprintln!("   P32 {} windows, BOTH {} runs, plan {} slots | P32's own: silences {} breaks {} not used {}", n("pp1_window_end"), n("sr1_both_arm"), n("sp1_slot"), j["feed"]["silences"], j["feed"]["breaks"], j["not_used"]);
        match how {
            How::Silent => assert!(j["feed"]["silences"].as_u64() >= Some(1) && b.recs.iter().any(|r| r["ev"] == "pp1_window_end" && r["why"] == "stale"), "{j}"),
            How::Flood => assert!(b.fed > 200_000, "a flood: {}", b.fed),
            _ => assert_eq!(b.dropped, 0),
        }
    }
}

/// MEASURED (printed with --nocapture): the pool stream's queue when nobody empties it, full of failed tries with 33 accounts, and one message's decoding
#[test]
fn dip97_pool_stream_memory_and_work() {
    let rss = || std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1).and_then(|x| x.parse::<u64>().ok())).unwrap_or(0) * 4096;
    let (tx, rx) = crossbeam_channel::bounded::<super::ps95_pp1::FeedMsg>(super::ps95_pp1::Q_FEED);
    let r0 = rss();
    let mut n = 0u64;
    while tx.try_send(Some((ballast(1, n), None))).is_ok() { n += 1; }
    let mb = rss().saturating_sub(r0) as f64 / 1e6;
    assert_eq!(n, super::ps95_pp1::Q_FEED as u64, "the queue takes that many and no more: then a tx is dropped and counted");
    drop(rx);
    // the engine's decoder from an update of a swap's shape: 30 accounts, 9 inner instructions with one event
    let st = arbx::gd::PoolSt { base: 206_900_000_000_000, quote: 85 * S, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 };
    let keys: Vec<Pk> = (0..30u8).map(w).collect();
    let (e, _) = synth::buy(&P, &w(60), S, 0, &st);
    let us: Vec<_> = (0..20_000u64).map(|i| arbx::feeds::grpc::pool::synth(9, i, w(1), true, None, 5_000, &keys, &[e.clone()])).collect();
    let mut v: Vec<u64> = us.into_iter().map(|u| { let t = Instant::now(); let x = arbx::feeds::grpc::pool::pool_tx(u, 1); let d = t.elapsed().as_nanos() as u64; assert!(x.is_some()); d }).collect();
    v.sort_unstable();
    eprintln!("dip97 the pool stream's queue full: {n} txs, +{mb:.0} MB; one update to the arm's tx: p50 {:.1} us p99 {:.1} us", v[10_000] as f64 / 1e3, v[19_800] as f64 / 1e3);
    assert!(mb < 400.0);
}
