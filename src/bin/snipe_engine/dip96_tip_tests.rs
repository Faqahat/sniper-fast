// =====================================================================================================================
// dip96 engine tests: JITO TIP and CU LIMIT per plan cell (ps96_tip.rs; the pure parts' own tests: src/sendplan.rs, src/jitotip.rs)
//  * THE SENDER THREAD (dry): every tipped try = a transaction composed independently, byte for byte: today's try + ONE transfer at the very end; the
//    steps, the eight accounts, the lane's own tip beside it; no other leader type changes; "tip_ab"; the CU limit with the address steps
//  * THE FLOORS: a live CROWDEXIT set of 16: the tip costs exactly the floors its 49 bytes need, never under "tip_min_floors": then no tip
//  * NO TIP ON WHAT CAN SUCCEED WITHOUT A BUY: the lean set-up, the lock-only probe, the close, the sell, the min_out probe, a lean try: each through
//    the sender's own build step, refused and counted
//  * THE MONEY: a fill's cost / tip / caps; a failed try never pays one; the lane stop; the keys
//  * the added work (measured)
// =====================================================================================================================
use super::super::ps94_sp1::dip94_sp1_tests::*;
use super::super::ps94_sp1::{ctl_parse, tag_of, Ab, Snd94, State, G_TODAY};
use super::super::ps68_cx::CxLive;
use super::super::ps90_x as x90;
use super::super::{ps43_guard as g43m, ps55_mh1::Kv, ps79_cx2};
use super::super::dip63_golden_tests as gold;
use super::super::ps94_sp1::dip94_sp1_tests::put as put94;
use super::put;
use super::*;
use arbx::presend_lean as plean;
use ed25519_dalek::SigningKey;

const MB: u64 = 1_000_000;
fn file(n: &str) -> sp::Plan { sp::parse(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip96_plans/").to_string() + n + ".json").unwrap(), &super::super::ps94_sp1::arms(), &names()).unwrap() }
fn st96(live: bool, a: &sp::Plan, tip: TipK) -> State { State { tip, ..state(live, Ab::Off, a, None) } }
fn key() -> SigningKey { SigningKey::from_bytes(&[0x63; 32]) }
/// THE TRANSACTION a try must be, composed here from the public builders alone: the plain Lighthouse try, one price, one limit, the lane's tip, and
/// (`jito`) one transfer behind everything else. -> (signature, bytes)
fn want(w: &SWin, r: &serde_json::Value, cu: u32, price: u64, lane: Pk, jito: Option<(Pk, u64)>) -> (String, usize) {
    let k = key();
    let user = k.verifying_key().to_bytes();
    let g = guard_ix_enc(GuardEnc { disc: 15, op: 5, acct: false }, r["deadline"].as_u64().unwrap());
    want_g(w, r, cu, price, lane, jito, g, user)
}
#[allow(clippy::too_many_arguments)]
fn want_g(w: &SWin, r: &serde_json::Value, cu: u32, price: u64, lane: Pk, jito: Option<(Pk, u64)>, g: build::Ix, user: Pk) -> (String, usize) {
    let mut v = pl::attempt_ixs(user, &w.launch, w.spend, r["min_out"].as_u64().unwrap(), cu, price, g, Some((lane, MB))).0;
    if let Some((to, l)) = jito { v.push(build::transfer_ix(user, to, l)); }
    let raw = build::sign(&build::compile_v0(user, &v, BH, &[], &[]).unwrap(), &key());
    (bs58::encode(&raw[1..65]).into_string(), raw.len())
}
fn locks() -> (std::sync::MutexGuard<'static, ()>, std::sync::MutexGuard<'static, ()>) { (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner())) }
/// the lane's tip account of the next try on it (each lane turns through its own)
#[derive(Default)]
struct Turn(FxHashMap<String, usize>);
impl Turn { fn next(&mut self, t: &Th, lane: &str) -> Pk { let u = self.0.entry(lane.into()).or_default(); let a = t.tips[lane][*u % t.tips[lane].len()]; *u += 1; a } }

/// THE LADDER'S TRANSACTIONS one by one, on every arm the plan names; on BAM, Jito and Firedancer leaders not one byte is touched
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip96_tip_exact_transactions() {
    let _g = locks();
    const Z: u64 = 780_000;
    book(Z);
    let p = file("harmtip");
    let mut t = Th::new(cfg_of(&[]), [None; 3]).await;
    put94(&t.p.sh, Some(st96(true, &p, TipK::default())));
    let c = p.arm("t2").unwrap().cells[sp::HARMONIC].clone().unwrap();
    let mut turn = Turn::default();
    let mut accts = std::collections::BTreeMap::<Pk, u32>::new();
    for (id, arm) in [(9_610_001u64, 0u8), (9_610_002, 1), (9_610_003, 2 + x90::REC1 as u8), (9_610_004, 2 + x90::SR1 as u8)] {
        let slot = at(Z, 1, 10 + arm as u64);
        let w0 = { let w = t.win(id, arm, slot, true); x90::del(id); w };
        let v = t.alone(id, arm, slot, true, 14);
        let mut by = std::collections::BTreeMap::<u64, Vec<usize>>::new();
        for (i, r) in v.iter().enumerate() {
            let tip = c.step(i as u32, true).unwrap().2;
            let acct = jt::account(r["n"].as_u64().unwrap() + id * 3);
            *accts.entry(acct).or_default() += 1;
            by.entry(tip).or_default().push(i);
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            let (sig, bytes) = want(&w0, r, 110_000, 1_000, lane, Some((acct, tip)));
            assert_eq!((r["sig"].as_str().unwrap(), r["bytes"].as_u64()), (&sig[..], Some(bytes as u64)), "arm {arm} try {i}: {r}");
            assert_eq!((r["tip"].as_u64(), r["cu_price"].as_u64(), r["cu"].as_u64(), r["sp1"]["tip"].as_u64(), r["sp1"]["tip_plan"].as_u64()), (Some(MB + tip), Some(1_000), Some(110_000), Some(tip), Some(tip)));
            // the tip costs 49 bytes and stands LAST
            assert_eq!(want(&w0, r, 110_000, 1_000, lane, None).1 + 49, bytes);
        }
        assert_eq!(by.iter().map(|x| (*x.0, x.1.len())).collect::<Vec<_>>(), vec![(20_000, 3), (80_000, 4), (200_000, 4), (500_000, 3)]);
        for x in by.values() { assert!(x.windows(2).all(|g| g[1] - g[0] >= 3), "{by:?}"); }
        let s = t.ev("sp1_slot", id);
        assert_eq!((s[0]["tips"].clone(), s[0]["tip_max"].as_u64(), s[0]["fee"].as_u64(), s[0]["floors"].as_u64()), (serde_json::json!([[1000, 20000, 3], [1000, 80000, 4], [1000, 200000, 4], [1000, 500000, 3]]), Some(500_000), Some(14 * 5_110), Some(6)), "{}", s[0]);
    }
    assert!(accts.len() == 8 && accts.values().all(|n| *n >= 4), "the eight accounts share the tries: {:?}", accts.values().collect::<Vec<_>>());
    // every other leader: today's transactions, nothing on the record but "no_cell"
    for (k, cl) in [0usize, 2, 3, 4].into_iter().enumerate() {
        let (id, slot) = (9_610_010 + k as u64, at(Z, cl, 40));
        let w0 = t.win(id, 0, slot, true);
        for r in t.alone(id, 0, slot, true, 6) {
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            let price = if cl == 2 { 1_000 } else { 50_000 };
            assert_eq!(r["sig"].as_str().unwrap(), want(&w0, &r, 110_000, price, lane, None).0, "{r}");
            assert!(r["sp1"]["why"] == "no_cell" && r["sp1"].get("tip").is_none() && r["tip"].as_u64() == Some(MB));
        }
    }
    t.end();
    lat::test_book(0, None);
}

/// LOG: what would be sent is on the slot's record, the tries are today's. The control plan: the same prices, no tip. "tip_cap" cuts a step.
/// "tip_ab": every second try without, the first of a slot in turn. The CU limit: the cell's + 1,500 a step of the token account's address
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip96_tip_log_cap_ab_and_limit() {
    let _g = locks();
    const Z: u64 = 790_000;
    book(Z);
    let mut t = Th::new(cfg_of(&[]), [None; 3]).await;
    let mut turn = Turn::default();
    let (slot, user) = (at(Z, 1, 10), key().verifying_key().to_bytes());
    // LOG
    put94(&t.p.sh, Some(st96(false, &file("harmtip"), TipK::default())));
    let w0 = t.win(9_620_001, 0, slot, true);
    for r in t.alone(9_620_001, 0, slot, true, 8) {
        let lane = turn.next(&t, r["path"].as_str().unwrap());
        assert_eq!(r["sig"].as_str().unwrap(), want(&w0, &r, 110_000, 50_000, lane, None).0);
        assert!(r["sp1"]["grp"] == "today" && r["sp1"].get("tip").is_none() && r["tip"].as_u64() == Some(MB));
    }
    let s = t.ev("sp1_slot", 9_620_001);
    assert_eq!((s[0]["mode"].as_str(), s[0]["tip_max"].as_u64(), s[0]["tips"].as_array().unwrap().len()), (Some("log"), Some(500_000), 4), "{}", s[0]);
    // THE CONTROL PLAN: 14 at 1,000, no transfer, no tip field
    put94(&t.p.sh, Some(st96(true, &file("harmtip_control"), TipK::default())));
    let w0 = t.win(9_620_002, 0, slot, true);
    for r in t.alone(9_620_002, 0, slot, true, 14) {
        let lane = turn.next(&t, r["path"].as_str().unwrap());
        assert_eq!(r["sig"].as_str().unwrap(), want(&w0, &r, 110_000, 1_000, lane, None).0);
        assert!(r["sp1"]["on"] == true && r["sp1"].get("tip").is_none() && r["tip"].as_u64() == Some(MB));
    }
    // "tip_cap" 200,000: the 500,000 step goes out with 200,000 and says so
    put94(&t.p.sh, Some(st96(true, &file("harmtip"), TipK { cap: 200_000, ..TipK::default() })));
    let v = t.alone(9_620_003, 0, slot, true, 14);
    for _ in &v { } for r in &v { turn.next(&t, r["path"].as_str().unwrap()); }
    assert_eq!((v.iter().filter(|r| r["sp1"]["tip"] == 200_000).count(), v.iter().filter(|r| r["sp1"]["tip_capped"] == true).count(), v.iter().map(|r| r["sp1"]["tip"].as_u64().unwrap()).max()), (7, 3, Some(200_000)));
    // THE RANK TEST, over two slots: halves in turn, the other half's first try in the next slot
    put94(&t.p.sh, Some(st96(true, &file("harmtip_one"), TipK { ab: true, ..TipK::default() })));
    for (id, slot) in [(9_620_004u64, slot), (9_620_005, slot + 1)] {
        let w0 = t.win(id, 0, slot, true);
        let v = t.alone(id, 0, slot, true, 14);
        for (i, r) in v.iter().enumerate() {
            let with = (i as u64 + slot) % 2 == 0;
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            let j = with.then(|| (jt::account(r["n"].as_u64().unwrap() + id * 3), 150_000));
            assert_eq!(r["sig"].as_str().unwrap(), want(&w0, r, 110_000, 1_000, lane, j).0, "{r}");
            assert_eq!((r["sp1"]["tip_ab"].as_str(), r["sp1"]["tip"].as_u64(), r["sp1"]["tip_plan"].as_u64()), (Some(if with { "with" } else { "without" }), Some(if with { 150_000 } else { 0 }), Some(150_000)));
        }
        assert_eq!(v.iter().filter(|r| r["sp1"]["tip_ab"] == "with").count(), 7);
        assert_eq!(t.ev("sp1_slot", id)[0]["tip_ab"], "tries");
    }
    // THE CU LIMIT 92,000 + 1,500 x the address steps, on every leader type that names it; the fees count it
    let j = |t: &str| format!(r#""{t}": {{"prices": [{{"cu_price": 50000, "n": 1}}], "cu_limit": 92000}}"#);
    put94(&t.p.sh, Some(st96(true, &plan(&format!(r#"{{"name": "cu", "arms": {{"t2": {{{}, {}}}}}}}"#, j("bam"), j("harmonic"))), TipK::default())));
    let mut seen = std::collections::BTreeSet::new();
    for id in 9_620_010..9_620_018u64 {
        let c = (id % 2) as usize;
        let slot = at(Z, c, 20);
        let w0 = t.win(id, 0, slot, true);
        let cu = 92_000 + 1_500 * (255 - arbx::pda::find_program_address(&[&user, &*arbx::pda::TOKEN_2022, &w0.mint], &arbx::pda::ATA_PROGRAM).1 as u32);
        seen.insert(cu);
        for r in t.alone(id, 0, slot, true, 3) {
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            assert_eq!(r["sig"].as_str().unwrap(), want(&w0, &r, cu, 50_000, lane, None).0, "{r}");
            assert_eq!((r["cu"].as_u64(), r["sp1"]["cu_limit"].as_u64()), (Some(cu as u64), Some(cu as u64)));
        }
        let s = &t.ev("sp1_slot", id)[0];
        assert_eq!((s["cu_limit"].as_u64(), s["cu_today"].as_u64(), s["fee"].as_u64()), (Some(cu as u64), Some(110_000), Some(12 * (5_000 + cu as u64 / 20))), "{s}");
    }
    assert!(seen.len() >= 2, "windows with different address steps: {seen:?}");
    t.end();
    lat::test_book(0, None);
}

fn hset(n: u8) -> g43m::HSet {
    let mut hs = g43m::HSet::default();
    for i in 0..n { hs.f[i as usize] = ([0xA0 + i; 32], 9_000_000 + i as u32, [0xB0 + i; 32]); }
    hs.n = n; hs.why = g43m::WHY_OK; hs.t_snap = arbx::fast::mono_ns();
    hs
}
/// our guard program's floors as r145 carries them (max_viol 2, our wallet through the allowlist account)
fn g43(n: usize) -> g43m::G43 {
    g43m::G43 { mode: g43m::Mode::Holders, program: arbx::tx::pk(ps68_cx::PROGRAM_DEF), n, theta: 0.9, max_leavers: 2, min_pct: 0.3, ab: false, allowlist: Some(arbx::tx::pk("GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp")), max_age_ms: 600_000, curve_deep: None, floor_rearm: true }
}
/// THE FLOORS in the sender: a live set: 8 floors on a try without the tip, 6 on one with it; both halves of the rank test 6; every other try 8
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip96_tip_floors_in_the_sender() {
    let _g = locks();
    let _h = ps79_cx2::Hold::take(); // the live sets are one per process: no other test's engine may switch them off
    const Z: u64 = 800_000;
    book(Z);
    let mut t = Th::new(cfg_of(&[]), [None; 3]).await;
    let user = key().verifying_key().to_bytes();
    let no_f = plan(r#"{"name": "lad", "arms": {"t2": {"harmonic": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}], "jito_tip": [{"lamports": 0, "tries": 7}, {"lamports": 80000, "tries": 7}]}}}}"#);
    let one = file("harmtip_one");
    let slot = at(Z, 1, 10);
    let lad = plan(r#"{"name": "lad2", "arms": {"t2": {"harmonic": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}], "jito_tip": [{"lamports": 20000, "tries": 6}, {"lamports": 80000, "tries": 8}]}}}}"#);
    // (plan, "tip_ab", the set's members) -> (floors of tries with a tip, without one)
    let tab = [(&no_f, false, 8u8, 6u64, 8u64), (&one, true, 8, 6, 6), (&lad, true, 8, 6, 6), (&no_f, false, 7, 6, 7), (&no_f, false, 5, 5, 5), (&one, false, 12, 6, 0)];
    let mut turn = Turn::default();
    for (k, (p, ab, n, with, without)) in tab.into_iter().enumerate() {
        put94(&t.p.sh, Some(st96(true, p, TipK { ab, ..TipK::default() })));
        let id = 9_630_001 + k as u64;
        let (g, h) = (g43(n as usize), hset(n));
        ps79_cx2::test_live_set(id, Some(Arc::new(CxLive { g: g.clone(), h, nosnap: false, ga: None })));
        let w0 = t.win(id, 0, slot, true);
        let v = t.alone(id, 0, slot, true, 14);
        ps79_cx2::test_live_set(id, None);
        let mut c = [0; 2];
        for r in &v {
            let tip = r["sp1"]["tip"].as_u64().unwrap_or(0);
            c[(tip > 0) as usize] += 1;
            let nf = r["crowdexit2"]["n_floors"].as_u64().unwrap();
            assert_eq!(nf, if tip > 0 { with } else { without }, "plan {k}: {r}");
            assert!(r["sp1"]["floors"].as_u64() == Some(nf) && r["sp1"]["floors_dropped"].as_u64() == Some(n as u64 - nf) && r["bytes"].as_u64().unwrap() <= 1232 && r["sp1"].get("tip_no").is_none(), "{r}");
            // byte for byte: the guard with exactly these floors, today's try, the tip last
            let lane = turn.next(&t, r["path"].as_str().unwrap());
            let gi = g.ix_ga(user, r["deadline"].as_u64().unwrap(), &h, nf as usize, None, None);
            let j = (tip > 0).then(|| (jt::account(r["n"].as_u64().unwrap() + id * 3), tip));
            assert_eq!(r["sig"].as_str().unwrap(), want_g(&w0, r, 110_000, 1_000, lane, j, gi, user).0, "plan {k}");
        }
        // (the ladder's rank test: each step halved by itself)
        if k == 2 { for (l, n) in [(20_000, 3), (80_000, 4)] { assert_eq!(v.iter().filter(|r| r["sp1"]["tip"] == l).count(), n); assert_eq!(v.iter().filter(|r| r["sp1"]["tip_plan"] == l).count(), 2 * n); } }
        assert_eq!(c, if ab || k != 5 { [7, 7] } else { [0, 14] }, "plan {k}");
    }
    t.end();
    lat::test_book(0, None);
}

fn swin(id: u64) -> SWin {
    let mut w = gold::gold_win(id, false, None, 0);
    w.launch = snipe_build::launch_from_target(arbx::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), arbx::tx::pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
    w.mint = w.launch.mint; w.spend = 490_000_000;
    w
}
fn tp(tip: u64, fmax: u8) -> Tp {
    let c = plan(&format!(r#"{{"name": "x", "arms": {{"t2": {{"harmonic": {{"jito_tip": {tip}}}}}}}}}"#)).arm("t2").unwrap().cells[1].clone().unwrap();
    let mut t = Tp::test(t94(5, 1, 900, G_PLAN, "p", 1_000, 5_110));
    t.t.x = T96 { fmax, ..of_step(&c, &TipK::default(), 0, true, 900, 0) };
    t
}
/// THE BUILD STEP at the real run's size (r145: 1,231 bytes with 8 floors): the tip takes 2 floors; with the bar at 7, or a list that has no floor to
/// give, the same try goes out WITHOUT the tip, byte for byte today's
#[test]
fn dip96_tip_build_step_and_fall_backs() {
    let k = key();
    let user = k.verifying_key().to_bytes();
    let (w, lh) = (swin(5), GuardEnc { disc: 15, op: 5, acct: false });
    let lane = Some((arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), MB));
    let j = Some((jt::account(1), 150_000u64));
    let bytes = |g: &GTry| build::sign(&build::compile_v0(user, &g.ixs, BH, &[], &[]).unwrap(), &k).len();
    let run = |set: u8, fmax: u8, floors: u8, tip: Option<(Pk, u64)>, extra: usize, min: u64| {
        let (g, h) = (g43(16), hset(set));
        let (no, memo) = (std::cell::Cell::new(""), Memo::default());
        let mut t = tp(tip.map_or(0, |t| t.1), fmax);
        let calls = std::cell::Cell::new(0);
        let gt = build(Some(&mut t), 12, tip, floors, &no, |g| build::compile_v0(user, &g.ixs, BH, &[], &[]).is_ok_and(|m| m.bytes.len() + 65 <= 1232), |cap, tip| {
            calls.set(calls.get() + 1);
            g43m::try_ixs_k79(if set > 0 { Some(&g) } else { None }, 5, false, false, &h, arbx::fast::mono_ns(), user, 461_000_123, BH, None, cap, None, &[], &[], |d| guard_ix_enc(lh, d), |gix| {
                let (mut i, r) = body(&memo, tip.is_some(), gix, |gix| {
                    let (mut i, r) = att_ixs_fee(user, &w, min, 110_000, 1_000, gix, lane);
                    if extra > 0 { i.push(build::Ix { program: [0x44; 32], accounts: vec![], data: vec![1; extra] }); }
                    speed16::add_ll(&mut i, Some(16 << 20));
                    (i, r)
                });
                put(&mut i, user, tip, &no);
                (i, r)
            })
        });
        (gt, t.t.x, calls.get())
    };
    let last_tip = |g: &GTry| g.ixs.last().unwrap().accounts.get(1).is_some_and(|a| jt::ACCOUNTS.contains(&a.key));
    // the size r145 measured, without and with the tip
    let (g0, x0, n) = run(16, 0, 6, None, 0, 5);
    assert_eq!((g0.nf, bytes(&g0), x0.tip, x0.nf, n), (8, 1231, 0, 8, 1), "the guard's cap 12, then the size");
    let (g1, x1, n) = run(16, 0, 6, j, 0, 5);
    assert_eq!((g1.nf, bytes(&g1), x1.tip, x1.nf, x1.drop, x1.no, n, last_tip(&g1)), (6, 1206, 150_000, 6, 10, "", 1, true));
    // the bar at 7: no tip, 8 floors again: exactly the try without it
    let (g2, x2, _) = run(16, 0, 7, j, 0, 5);
    assert_eq!((g2.nf, x2.tip, x2.no, last_tip(&g2), format!("{:?}", g2.ixs)), (8, 0, "few_floors", false, format!("{:?}", g0.ixs)));
    // the plan's own floor cap: 6 on a try without a tip; under a bar it cannot meet, today's 8
    assert_eq!((run(16, 6, 6, None, 0, 5).0.nf, run(16, 6, 7, None, 0, 5).0.nf), (6, 8));
    // a set of 4: nothing dropped, the tip goes on
    assert_eq!({ let x = run(4, 0, 6, j, 0, 5); (x.0.nf, x.1.tip, x.1.no) }, (4, 150_000, ""));
    // no guard with floors (the plain Lighthouse deadline) and a list with no room for 49 bytes more: no tip, the try goes out
    let (g3, x3, _) = run(0, 0, 6, j, 0, 5);
    assert!(x3.tip == 150_000 && last_tip(&g3) && x3.nf == -1);
    let (g4, x4, _) = run(0, 0, 6, j, 265, 5);
    assert_eq!((x4.tip, x4.no, last_tip(&g4), bytes(&g4) <= 1232), (0, "no_room", false, true), "{}", bytes(&g4));
    // a list that could end without a buy: never a tip, whatever the plan says
    assert_eq!({ let x = run(16, 0, 6, j, 0, u64::MAX); (x.1.tip, x.1.no, last_tip(&x.0)) }, (0, jt::PROBE, false));
}

/// THE SHAPES THAT CAN SUCCEED WITHOUT A BUY (and the ones that only fail), each handed to the sender's own build step with a planned tip: no tip, the
/// list unchanged, counted by its reason
#[test]
fn dip96_tip_never_without_a_buy() {
    let user = key().verifying_key().to_bytes();
    let w = swin(5);
    let g = || guard_ix_enc(GuardEnc { disc: 15, op: 5, acct: false }, 461_000_123);
    let lane = Some(([0x55; 32], MB));
    let mut probe2 = pl::attempt_ixs(user, &w.launch, w.spend, psprobe46::PROBE_MIN_OUT, 110_000, 1_000, g(), lane).0;
    speed16::add_ll(&mut probe2, Some(16 << 20));
    let (lp, _) = arbx::wf1_live::probe_ixs(user, [0x77; 32], 1, 40, 16, lane);
    let shapes: Vec<(&str, Vec<build::Ix>, &str)> = vec![
        ("the lean profile's set-up", plean::setup_tx_ixs(user, w.mint, 1_000, g(), lane), jt::NO_BUY),
        ("the lock-only probe", speed16::lock_probe_ixs(user, &w.launch, &[([0x55; 32], MB)], 1_000, 1_000, None), jt::NO_BUY),
        ("the close", close_ixs(user, &w.mint, 1_000), jt::NO_BUY),
        ("a sell", snipe_build::sell_message_ixs(user, &w.launch, 5_000_000, 1, 90_000, 1_000, true), jt::NOT_BUY),
        ("the min_out probe", probe2, jt::PROBE),
        ("the lane probe", lp, jt::NO_BUY),
        ("a lean try", plean::lean_attempt_ixs(user, &w.launch, w.spend, 5, 70_000, 1_000, g(), None, lane, None).0, jt::NO_CREATE),
    ];
    let mut c = Tip96 { has: true, ..Default::default() };
    for (nm, ixs, why) in shapes {
        let mut t = tp(150_000, 0);
        let tip = want_(&mut t);
        assert!(tip.is_some(), "the plan asks for one");
        let no = std::cell::Cell::new("");
        let gt = build(Some(&mut t), 12, tip, 6, &no, |_| true, |_, tip| { let mut v = ixs.clone(); put(&mut v, user, tip, &no); GTry { ixs: v, roles: pl::Roles::default(), used: false, nf: 0, dropped: 0, l_arm: false, curve_hi: None, rearm_nf: false, ab_nf: false } });
        assert_eq!((t.t.x.tip, t.t.x.no, format!("{:?}", gt.ixs)), (0, why, format!("{ixs:?}")), "{nm}");
        assert_eq!(t.t.json()["tip_no"], why);
        c.note(&t.t.x);
    }
    assert_eq!((c.no.clone().into_iter().collect::<Vec<_>>(), c.tried), (vec![(jt::NO_BUY, 4), (jt::NO_CREATE, 1), (jt::NOT_BUY, 1), (jt::PROBE, 1)], 0));
    // and no tip at all is asked for: outside the plan, for the "without" half, on a stopped lane, for a zero step
    let mut t = tp(150_000, 0); t.t.grp = G_TODAY; assert!(super::want(Some(&mut t), false).is_none());
    let mut t = tp(150_000, 0); t.t.x.ab = 2; assert!(super::want(Some(&mut t), false).is_none() && t.t.x.no.is_empty());
    let mut t = tp(150_000, 0); assert!(super::want(Some(&mut t), true).is_none() && t.t.x.no == "lane_stopped");
    let mut t = tp(0, 0); assert!(super::want(Some(&mut t), false).is_none());
    assert!(super::want(None, false).is_none());
    // the hard limit: a cap key above it cannot be written; a step above the cap is cut
    assert_eq!((tp(1_000_000, 0).t.x.plan, tp(1_000_000, 0).t.x.capped, tp(500_000, 0).t.x.capped), (500_000, true, false));
}
fn want_(t: &mut Tp) -> Option<(Pk, u64)> { super::want(Some(t), false) }

/// the keys: with the rest of "sp1", their ranges, the old value on a bad one, a misspelled one said
#[test]
fn dip96_tip_keys() {
    let c = ctl_parse(br#"{"tip_cap": 500000, "tip_ab": "tries", "tip_min_floors": 6, "tip_lane_min": 30, "tip_lane_gap": 0.1, "tip_lane_z": 3}"#).unwrap();
    assert!(c.any && c.errs.is_empty() && KEYS.iter().all(|k| c.vals.iter().any(|v| v.0 == *k && matches!(v.1, Kv::Val(_)))));
    for (k, v) in [("tip_cap", "999"), ("tip_cap", "2500001"), ("tip_cap", "0.0005"), ("tip_cap", "\"500000\""), ("tip_ab", "\"odd\""), ("tip_ab", "true"), ("tip_min_floors", "5"), ("tip_min_floors", "17"), ("tip_lane_min", "9"), ("tip_lane_gap", "0"), ("tip_lane_gap", "1.5"), ("tip_lane_z", "0.5"), ("tip_caps", "5"), ("tip_a_b", "\"tries\"")] {
        let c = ctl_parse(format!("{{\"{k}\": {v}}}").as_bytes()).unwrap();
        assert_eq!((c.any, c.errs.len(), c.errs[0].0.as_str()), (true, 1, k), "{k}: {v}");
    }
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("tipkeys", &[]);
    // the tip keys alone (no "sp1"): nothing runs, nothing is said
    c.keys("\"tip_cap\": 200000, \"tip_ab\": \"tries\"");
    assert!(!c.g().used && c.recs.is_empty() && c.lines.is_empty() && c.st().is_none());
    let fa = c.file("a.json", &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip96_plans/harmtip.json")).unwrap(), false);
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    let tip = |c: &Ctx| c.p.sh.f47.sp1.st.lock().unwrap().as_ref().unwrap().tip;
    assert!(tip(&c) == TipK::default() && c.lines.iter().any(|l| l.contains("Jito tip 3 x 20000 + 4 x 80000 + 4 x 200000 + 3 x 500000") && l.contains("Jito tips at most 500000 lamports a try, paid by fills only")), "{:?}", c.lines);
    // a changed tip key reaches the sender at once
    c.keys(&format!("\"sp1\": \"log\", {fa}, \"tip_cap\": 200000, \"tip_ab\": \"tries\", \"tip_min_floors\": 7"));
    assert_eq!(tip(&c), TipK { cap: 200_000, ab: true, floors: 7, ..TipK::default() });
    assert!(c.lines.iter().any(|l| l.contains("RANK TEST: every second try without")));
    c.keys(&format!("\"sp1\": \"log\", {fa}, \"tip_cap\": 2500001, \"tip_ab\": \"tries\", \"tip_min_floors\": 7"));
    assert!(tip(&c).cap == 200_000 && c.lines.iter().any(|l| l.contains("\"tip_cap\" REFUSED")), "the old value stays");
    // a plan without a tip: the tip keys change nothing, are said nowhere
    let mut c = Ctx::new("tipkeys2", &[]);
    let fa = c.file("a.json", DENSE, false);
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    let (n, r) = (c.lines.len(), c.recs.len());
    c.keys(&format!("\"sp1\": \"log\", {fa}, \"tip_cap\": 200000"));
    assert!(c.lines.len() == n && c.recs.len() == r && !c.lines.iter().any(|l| l.contains("Jito")));
    assert!(!c.p.sp1_json().to_string().contains("tip") && !c.p.sp1_fs().unwrap().to_string().contains("tip"));
}

fn t96(w: u64, n: u32, tag: &'static str, tip: u64) -> super::super::ps94_sp1::T94 {
    let mut t = t94(w, n, 900, G_PLAN, tag, 1_000, 9_000);
    t.lt = 1; t.x = T96 { on: true, plan: 150_000, tip, ab: if tip > 0 { 1 } else { 2 }, nf: 6, drop: 2, ..Default::default() };
    t
}
/// THE LANE STOP and the counts per lane
#[test]
fn dip96_tip_lane_stop() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let k = TipK::default();
    let ln = |n: u32, bad: u32| Ln { n, unseen: bad, bad, ..Default::default() };
    let of = |t: Ln, u: Ln| { let mut l = Lns::new(); l.insert(("a".into(), 1), [u, t]); l };
    // as lost as the untipped ones, or too few tries: goes on; 4 of 30 against 1 %: stops; without untipped tries: only a clear loss
    assert!(lost(&of(ln(500, 10), ln(500, 8)), "a", 1, &k).is_none() && lost(&of(ln(29, 29), ln(500, 5)), "a", 1, &k).is_none() && lost(&of(ln(30, 3), ln(300, 3)), "a", 1, &k).is_none());
    let x = lost(&of(ln(30, 4), ln(300, 3)), "a", 1, &k).unwrap();
    assert!((x.0 - 4.0 / 30.0).abs() < 1e-9 && (x.1 - 0.01).abs() < 1e-9 && x.2 > 4.0, "{x:?}");
    assert!(lost(&of(ln(30, 4), Ln::default()), "a", 1, &k).is_none() && lost(&of(ln(30, 10), Ln::default()), "a", 1, &k).is_some());
    // a lane that is bad for everybody is not the tip's fault
    assert!(lost(&of(ln(100, 40), ln(100, 35)), "a", 1, &k).is_none());
    // too few untipped tries at this leader type: the lane's others count
    let mut l = of(ln(30, 6), ln(3, 0)); l.insert(("a".into(), 0), [ln(200, 80), Ln::default()]);
    assert!(lost(&l, "a", 1, &k).is_none());

    // through the main loop: answers and "unseen" as the landing records carry them
    let mut c = Ctx::new("lanes", &[]);
    let fa = c.file("a.json", &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip96_plans/harmtip_one.json")).unwrap(), false);
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"tip_ab\": \"tries\""));
    assert!(c.g().tip.has);
    let tag = c.g().f[0].tag;
    let mut land = |c: &mut Ctx, w: u64, n: u32, tip: u64, lane: &str, ack: Option<u64>, res: &str| {
        c.tri(t96(w, n, tag, tip));
        let mut v = serde_json::json!({"ev": "presend_attempt_land", "w": w, "n": n, "path": lane, "res": res, "sp1": {}});
        if let Some(a) = ack { v["ack"] = a.into(); }
        c.p.sp1_rec(&mut v);
        c.drain();
    };
    for i in 0..200u32 { land(&mut c, 1, i + 1, 0, "flashblock-ps", Some(200), if i % 100 == 0 { "unseen" } else { "6042" }); land(&mut c, 1, 1_000 + i, 0, "speedlanding-ps", Some(200), "6042"); }
    // flashblock takes them, speedlanding refuses
    for i in 0..60u32 { land(&mut c, 2, i + 1, 150_000, "flashblock-ps", Some(200), "6042"); }
    assert!(c.g().tip.stopped.is_empty() && c.p.sh.f47.sp1.tip_off.load(Ordering::Relaxed) == 0);
    for i in 0..40u32 { land(&mut c, 3, i + 1, 150_000, "speedlanding-ps", Some(if i % 2 == 0 { 400 } else { 200 }), if i % 2 == 0 { "unseen" } else { "6042" }); }
    assert_eq!(c.g().tip.stopped, vec!["speedlanding-ps".to_string()]);
    let bit = ps62g::bit(&ps62g::names_of(&ps62g::routes_of(&c.p.cfg.routes)), "speedlanding-ps");
    assert_eq!(c.p.sh.f47.sp1.tip_off.load(Ordering::Relaxed), bit);
    let e = c.ev("sp1_tip_lane");
    assert_eq!((e.len(), e[0]["lane"].as_str(), e[0]["tipped"]["n"].as_u64(), e[0]["tipped"]["refused"].as_u64(), e[0]["untipped"]["n"].as_u64()), (1, Some("speedlanding-ps"), Some(30), Some(15), Some(200)), "{e:?}");
    assert!(c.lines.iter().any(|l| l.contains("NO JITO TIP on speedlanding-ps any more: 50 % of 30 tipped tries")), "{:?}", c.lines);
    let j = c.p.sp1_json();
    let l = j["tips"]["lanes"].as_array().unwrap().iter().find(|x| x["lane"] == "flashblock-ps").unwrap().clone();
    assert_eq!((l["lt"].as_str(), l["tipped"].clone(), l["untipped"]["unseen"].as_u64(), j["tips"]["stopped"].clone()), (Some("harmonic"), serde_json::json!({"n": 60, "accepted": 60, "refused": 0, "no_answer": 0, "unseen": 0}), Some(2), serde_json::json!(["speedlanding-ps"])));
    // log, then live: free again, counted from zero; the run's totals stay
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    assert!(c.g().tip.stopped.is_empty() && c.g().tip.now.is_empty() && c.g().tip.all[&("speedlanding-ps".to_string(), 1)][1].n == 40 && c.p.sh.f47.sp1.tip_off.load(Ordering::Relaxed) == 0);
}

/// THE MONEY. A failed tipped try: its fee, no tip anywhere. A fill: the Jito tip in the try's tip (the fill's cost), in the run's total, in the cap; the
/// cap reached by tips: back to log
#[test]
fn dip96_tip_money() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5A; 32]);
    let mut c = Ctx::new("tipmoney", &[]);
    let fa = c.file("a.json", &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip96_plans/harmtip.json")).unwrap(), false);
    c.keys(&format!("\"sp1\": \"log\", {fa}"));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"sp1_fee_cap\": 0.001"));
    let tag = c.g().f[0].tag;
    let fees0 = c.p.st.fees;
    for i in 0..14u32 { let s = c.tri(t96(1, i + 1, tag, 500_000)); c.fails(s, 901, 100 + i as u64); }
    assert_eq!((c.p.st.fees - fees0, c.p.st.tips, c.g().tip.paid, c.g().extra, c.g().saved), (14 * 5_110, 0, 0, 0, 14 * (9_000 - 5_110)), "a failed try pays its fee, never the tip");
    // the filling try's record
    let fill = |c: &mut Ctx, w: u64, tip: u64| { c.tri(t96(w, 1, tag, tip)); let mut v = serde_json::json!({"ev": "presend_live_fill", "w": w, "n": 1}); c.p.sp1_rec(&mut v); c.p.sp1_tick(); c.drain(); v };
    let v = fill(&mut c, 2, 500_000);
    assert_eq!((v["sp1"]["tip"].as_u64(), c.g().tip.paid, c.g().tip.fills, c.g().tip.max, c.g().extra), (Some(500_000), 500_000, 1, 500_000, 500_000));
    fill(&mut c, 3, 0);
    assert_eq!((c.g().tip.fills, c.g().extra), (1, 500_000), "a fill without a tip pays none");
    assert!(c.st().unwrap().0, "still live");
    fill(&mut c, 4, 500_000);
    assert_eq!((c.g().tip.paid, c.st().unwrap().0, c.ev("sp1_budget").len()), (1_000_000, false, 1), "the tips reached the cap: back to log");
    let k = c.g().steps.keys().filter(|k| k.0 == G_PLAN).map(|k| (k.3, k.5)).collect::<Vec<_>>();
    assert_eq!(k, vec![(1_000, 0), (1_000, 500_000)], "a step is its price and its tip");
    let j = c.p.sp1_json();
    assert_eq!((j["tips"]["paid"].as_f64(), j["tips"]["fills"].as_u64(), j["tips"]["floors"]["6"].as_u64(), j["tips"]["floors_dropped"].as_u64()), (Some(0.001), Some(2), Some(16), Some(32)), "{}", j["tips"]);
    c.p.bh90.sp1.status_at_zero(); c.p.sp1_tick(); c.drain();
    assert!(c.lines.iter().any(|l| l.starts_with("SP1 status:") && l.contains("Jito tips: paid 0.001000 SOL by 2 fill(s), 16 tries carried one") && l.contains("harmonic 1000 + tip 500000: 16/")), "{:?}", c.lines.last());
    assert_eq!(c.p.sp1_fs().unwrap()["tips"]["tip_cap"], 500_000);
    if let Ok(f) = std::env::var("DIP96_STATUS") { std::fs::write(f, c.ev("sp1_status").iter().map(|x| x.to_string() + "\n").collect::<String>()).unwrap(); } // for the monitor's test
}

/// THE ADDED WORK on one try before its signature: a plan with a tip against the same plan without, the real run's size (8 -> 6 floors)
#[test]
fn dip96_tip_speed() {
    let k = key();
    let user = k.verifying_key().to_bytes();
    let (w, lh, h, g) = (swin(5), GuardEnc { disc: 15, op: 5, acct: false }, hset(8), g43(16));
    let lane = Some((arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), MB));
    let one = |tip: bool| {
        let (no, memo) = (std::cell::Cell::new(""), Memo::default());
        let mut t = tp(if tip { 150_000 } else { 0 }, 0);
        t.t.x.on = tip;
        let t0 = Instant::now();
        let j = super::want(Some(&mut t), false);
        let gt = build(Some(&mut t), 12, j, 6, &no, |g| build::compile_v0(user, &g.ixs, BH, &[], &[]).is_ok_and(|m| m.bytes.len() + 65 <= 1232), |cap, tip| {
            g43m::try_ixs_k79(Some(&g), 5, false, false, &h, arbx::fast::mono_ns(), user, 461_000_123, BH, None, cap, None, &[], &[], |d| guard_ix_enc(lh, d), |gix| {
                let (mut i, r) = body(&memo, tip.is_some(), gix, |gix| { let (mut i, r) = att_ixs_fee(user, &w, 5, 110_000, 1_000, gix, lane); speed16::add_ll(&mut i, Some(16 << 20)); (i, r) });
                put(&mut i, user, tip, &no);
                (i, r)
            })
        });
        let x = t0.elapsed().as_nanos() as f64 / 1e3;
        assert_eq!((gt.nf, t.t.x.tip), if tip { (6, 150_000) } else { (8, 0) });
        x
    };
    let q = |v: &mut Vec<f64>, p: f64| { v.sort_by(|a, b| a.total_cmp(b)); v[((v.len() - 1) as f64 * p) as usize] };
    for i in 0..200 { one(i % 2 == 0); }
    let (mut a, mut b): (Vec<f64>, Vec<f64>) = (0..4_000).map(|_| (one(false), one(true))).unzip();
    let mut s: Vec<f64> = (0..2_000u32).map(|i| { let mut m = [7u8; 32]; m[..4].copy_from_slice(&i.to_le_bytes()); let t = Instant::now(); std::hint::black_box(jt::ata_steps(&user, &m)); t.elapsed().as_nanos() as f64 / 1e3 }).collect();
    let r = (q(&mut a, 0.5), q(&mut a, 0.99), q(&mut b, 0.5), q(&mut b, 0.99), q(&mut s, 0.5), q(&mut s, 0.99));
    eprintln!("dip96 tip, a try's instructions: without p50 {:.1} us p99 {:.1} us; with the tip (8 -> 6 floors) p50 {:.1} us p99 {:.1} us; the token account's address steps (once a window) p50 {:.1} us p99 {:.1} us", r.0, r.1, r.2, r.3, r.4, r.5);
    if !cfg!(debug_assertions) { assert!(r.2 - r.0 < 50.0 && r.3 - r.1 < 100.0 && r.5 < 300.0, "{r:?}"); }
}

/// THE HAND-OFF'S PLAN FILES: the ladder and its control differ in the tip alone; the rank test's plan
#[test]
fn dip96_tip_plan_files() {
    let (a, b, o) = (file("harmtip"), file("harmtip_control"), file("harmtip_one"));
    for p in [&a, &b, &o] {
        assert_eq!(p.arms.iter().map(|x| (x.0.as_str(), x.1.pass, x.1.first_slots)).collect::<Vec<_>>(), vec![("ra", true, 0), ("rec1", true, 0), ("sr1", true, 0), ("t2", true, 0)]);
        for (_, x) in &p.arms { assert!(x.cells.iter().enumerate().all(|(i, c)| c.is_some() == (i == sp::HARMONIC))); let c = x.cells[1].as_ref().unwrap(); assert_eq!((c.tries, c.prices.clone(), c.floors, c.cu_limit, c.lanes.is_none()), (Some(14), vec![(1_000, 14)], Some(6), None, true)); }
    }
    let c = |p: &sp::Plan| p.arm("ra").unwrap().cells[1].clone().unwrap();
    assert_eq!((c(&a).tips, c(&b).tips, c(&o).tips), (vec![(20_000, 3), (80_000, 4), (200_000, 4), (500_000, 3)], vec![], vec![(150_000, 0)]));
    assert_eq!((a.name.as_str(), b.name.as_str(), o.name.as_str()), ("harmtip", "harmtip-ctl", "harmtip-one"));
    let _ = tag_of(&a, &sp::sha256_hex(b"x"));
    let _ = Snd94::default();
}

/// THE SIMULATOR'S INPUT (not a test of its own; `--ignored`): the engine's exact transactions for a real token's recorded accounts, written to
/// $DIP96_SVM/tx.txt as "name hex" and the accounts as "acct key owner lamports hexdata". program/snipe-guard-svm/tests/tip96.rs runs them against the
/// real pump program, the real Lighthouse program and our guard program. The wallet is the recorded buyer's address (the simulator checks no signature);
/// nothing here is ever sent
#[test]
#[ignore]
fn dip96_dump_svm() {
    let dir = std::env::var("DIP96_SVM").expect("DIP96_SVM: the output folder");
    let fx = std::env::var("DIP96_FIX").expect("DIP96_FIX: pump_buy_accounts.json");
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(fx).unwrap()).unwrap();
    use base64::Engine as _;
    let d64 = |v: &serde_json::Value| base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap()).unwrap();
    let a: Vec<Pk> = j["accounts"].as_array().unwrap().iter().map(|x| arbx::tx::pk(x.as_str().unwrap())).collect();
    let curve = d64(&j["snap"][b58(&a[5])]["data_b64"]);
    let (user, mint) = (a[8], a[1]);
    let creator: Pk = curve[49..81].try_into().unwrap();
    let mut l = snipe_build::launch_from_target(mint, creator);
    l.buyback_fee_recipient = a[13];
    // the engine derives the recorded buy's accounts; [9], the buyer's token account, was one of his own making (not the derived address): ours is used
    let bx = snipe_build::buy_ix(user, &l, 1, 1, true);
    assert_eq!(bx.accounts.len(), a.len());
    for k in (0..a.len()).filter(|k| *k != 9) { assert_eq!(b58(&bx.accounts[k].key), b58(&a[k]), "account {k}"); }
    let ata = bx.accounts[9].key;
    let mut w = gold::gold_win(5, false, None, 0);
    (w.mint, w.launch, w.spend) = (mint, l, 490_000_000);
    let mut out = String::new();
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    for (k, v) in j["snap"].as_object().unwrap() { out += &format!("acct {k} {} {} {}\n", v["owner"].as_str().unwrap(), v["lamports"], hex(&d64(&v["data_b64"]))); }
    out += &format!("who {} {} {} {}\n", b58(&user), b58(&ata), b58(&a[10]), b58(&a[5]));
    let (g, h) = (g43(16), hset(8));
    for i in 0..8 { out += &format!("holder {} {}\n", b58(&h.f[i].0), h.f[i].1); }
    let lane = Some((arbx::tx::pk(send::known_tip_accounts(config::SendKind::Helius)[0]), MB));
    out += &format!("tips {} {}\n", b58(&lane.unwrap().0), b58(&jt::account(2)));
    // the encoding every engine start verifies on chain: "slot <= deadline"
    let lh = GuardEnc { disc: 15, op: 5, acct: false };
    let (slot, tip) = (1_000u64, 150_000u64);
    // `guard`: our program with 8 floors before the size loop, or the plain Lighthouse deadline; through the sender's own build step
    let one = |ours: bool, tipped: bool, min: u64, extra: &dyn Fn(&mut Vec<build::Ix>)| {
        let no = std::cell::Cell::new("");
        let mut t = tp(if tipped { tip } else { 0 }, 0);
        let j = tipped.then(|| (jt::account(2), tip));
        let gt = build(Some(&mut t), 12, j, 6, &no, |g| build::compile_v0(user, &g.ixs, BH, &[], &[]).is_ok_and(|m| m.bytes.len() + 65 <= 1232), |cap, tip| {
            g43m::try_ixs_k79(ours.then_some(&g), 5, false, false, &h, arbx::fast::mono_ns(), user, slot + 1, BH, None, cap, None, &[], &[], |d| guard_ix_enc(lh, d), |gix| {
                let (mut i, r) = att_ixs_fee(user, &w, min, 150_000, 1_000, gix, lane);
                speed16::add_ll(&mut i, Some(32 << 20));
                put(&mut i, user, tip, &no);
                (i, r)
            })
        });
        assert_eq!((t.t.x.tip, gt.nf), (if tipped { tip } else { 0 }, if !ours { 0 } else if tipped { 6 } else { 8 }), "{:?}", t.t.x);
        let mut v = gt.ixs; extra(&mut v);
        build::sign(&build::compile_v0(user, &v, BH, &[], &[]).unwrap(), &key())
    };
    for (g, ours) in [("guard", true), ("lighthouse", false)] { for (nt, tipped) in [("tip", true), ("plain", false)] {
        out += &format!("tx {g}.{nt}.ok {}\n", hex(&one(ours, tipped, 1, &|_| ())));
        // the price above the limit: more tokens asked for than the spend can buy
        out += &format!("tx {g}.{nt}.price {}\n", hex(&one(ours, tipped, 900_000_000_000_000, &|_| ())));
    } }
    // the shapes that succeed without a buy, as the engine builds them (no Jito tip can be on them); and, FOR THE SIMULATOR ONLY, the set-up with a Jito
    // transfer pushed on by hand: what the check in jitotip.rs prevents
    let sg = |mut v: Vec<build::Ix>, force: bool| { if force { v.push(build::transfer_ix(user, jt::account(2), tip)); } hex(&build::sign(&build::compile_v0(user, &v, BH, &[], &[]).unwrap(), &key())) };
    let su = plean::setup_tx_ixs(user, mint, 1_000, guard_ix_enc(lh, slot + 1), lane);
    { let mut v = su.clone(); assert_eq!(jt::add(&mut v, user, jt::account(2), tip), Err(jt::NO_BUY)); }
    out += &format!("tx setup.engine.ok {}\ntx setup.forced.ok {}\n", sg(su.clone(), false), sg(su, true));
    let lk = speed16::lock_probe_ixs(user, &w.launch, &[lane.unwrap()], 1_000, 1_000, None);
    { let mut v = lk.clone(); assert_eq!(jt::add(&mut v, user, jt::account(2), tip), Err(jt::NO_BUY)); }
    out += &format!("tx lock.engine.ok {}\n", sg(lk, false));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/tx.txt"), out).unwrap();
}

/// A FILL FROM END TO END: the tipped try's transaction lands with our buy on the feed: the Jito tip is in the fill's record, in its cost, in the
/// position's, in the run's tips and in "sp1_fee_cap"; the same fill without a tip costs exactly the tip less
#[test]
fn dip96_tip_fill_end_to_end() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const ME: Pk = [0x5A; 32];
    let one = |tip: u64, tag: &str| {
        let mut c = Ctx::new(tag, &[]);
        let fa = c.file("a.json", &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip96_plans/harmtip.json")).unwrap(), false);
        c.keys(&format!("\"sp1\": \"log\", {fa}"));
        c.keys(&format!("\"sp1\": \"live\", {fa}"));
        let mint: Pk = [0x33; 32];
        let l = snipe_build::launch_from_target(mint, [0x0C; 32]);
        // as the sender hands it over (its Att carries the lane's tip + the Jito tip: dip96_tip_exact_transactions)
        let ptag = c.g().f[0].tag;
        let t = t96(1, 1, ptag, tip);
        c.seq += 1;
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&c.seq.to_be_bytes()); sig[8] = 0x96;
        c.p.sh.f47.sp1.tx.send(t).unwrap();
        ps43_b::tier_fee_note(&sig, psfeeab::fail_fee(110_000, 1_000));
        c.atx.send(Att { sp: None, w: 1, n: 1, mint, sig, tag: pl::PS_TAG | (0xD96A << 32) | c.seq, path: "flashblock-ps".into(), client: "HarmonicFiredancer".into(), slot: 900, deadline: 901, lim: 1.0, min_out: 1, p_sign: 1.0,
            sign_pos: (900, 0, 0), t_send: 900_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, tip: MB + tip, wst: "written", ob6: 0.0, grd: Default::default(), fa: None, bd: None,
            x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        c.p.drain_atts();
        let buy = arbx::dip::TradeEvent { mint, sol: 480_000_000, tok: 10_000_000_000, buy: true, user: ME, vsol: 40_000_000_000, vtok: 800_000_000_000_000, fbps: 95, cbps: 30 };
        let x = arbx::feeds::ExecInfo { index: 7, fee: 5_110, ok: true, trades: vec![buy], creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot: 900, t_rx: 900_000_007, t_decoded: 900_000_007, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![ME], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        c.p.on_arrival(&a, 900);
        c.p.on_exec(&a, &x, 900, move |_: &Pk| Some(l.clone()), &|_| false, None);
        c.drain(); c.p.sp1_tick(); c.drain();
        let f = c.ev("presend_live_fill").pop().expect("a fill");
        let pos = c.p.pos.get(&mint).expect("a position");
        ((f["tip"].as_u64().unwrap(), f["fee"].as_u64().unwrap(), f["cost"].as_u64().unwrap_or(0), f["sp1"]["tip"].as_u64()), pos.buys[0].cost, c.p.st.tips, c.g().tip.paid, c.g().extra)
    };
    let (a, b) = (one(500_000, "fillwith"), one(0, "fillno"));
    assert_eq!((a.0.0, a.0.3, b.0.0, b.0.3), (MB + 500_000, Some(500_000), MB, Some(0)));
    assert_eq!((a.0.1, b.0.1), (5_110, 5_110), "the same fee");
    assert_eq!((a.1 - b.1, a.2, b.2, a.3, b.3), (500_000, MB + 500_000, MB, 500_000, 0), "the cost, the run's tips, the Jito tips paid");
    assert_eq!(a.4 - b.4, 500_000, "the fee cap counts it");
}

/// dip100: the hard limit is 2,500,000 lamports, and nothing changes until "tip_cap" says more than its 500,000: a step above the cap is cut. The cap's
/// range, what the sender is given, what the tip instruction takes; the tip is in the fill's cost and in "sp1_fee_cap"
#[test]
fn dip100_tip_limit() {
    let p = arbx::sendplan::parse(br#"{"name": "l", "arms": {"t2": {"harmonic": {"tries": 8, "floors": 6, "jito_tip": [{"lamports": 2400000, "tries": 4}, {"lamports": 20000, "tries": 4}]}}}}"#, &super::super::ps94_sp1::arms(), &["x".to_string()]).unwrap();
    let c = p.arm("t2").unwrap().cells[1].clone().unwrap();
    let top = |k: &TipK| (0..8).map(|i| of_step(&c, k, i, true, 900, 0)).max_by_key(|t| t.plan).unwrap();
    let k = TipK::default();
    assert_eq!((k.cap, top(&k).plan, top(&k).capped), (500_000, 500_000, true), "no key: as before the limit was raised");
    let k = TipK { cap: 2_500_000, ..k };
    assert_eq!((top(&k).plan, top(&k).capped), (2_400_000, false));
    let k = TipK { cap: 9_000_000, ..k };
    assert_eq!(k.cap.min(arbx::sendplan::MAX_TIP), 2_500_000, "a value past the check would still be cut");
    for (v, ok) in [("999", false), ("1000", true), ("1000001", true), ("2500000", true), ("2500001", false)] { assert_eq!(check(K_CAP, &serde_json::from_str(v).unwrap()).is_ok(), ok, "tip_cap {v}"); }
    let mut v = Vec::new();
    assert_eq!(jt::add(&mut v, [7; 32], jt::account(0), 2_500_001), Err(jt::BAD_AMOUNT));
    assert_ne!(jt::add(&mut v, [7; 32], jt::account(0), 2_500_000), Err(jt::BAD_AMOUNT), "the amount is right (this list has no buy: refused for that)");
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5A; 32]);
    let mut c = Ctx::new("tip100", &[]);
    let fa = c.file("a.json", r#"{"name": "l", "arms": {"t2": {"harmonic": {"tries": 8, "floors": 6, "jito_tip": 2400000}}}}"#, false);
    c.keys(&format!("\"sp1\": \"log\", {fa}, \"tip_cap\": 2500000"));
    c.keys(&format!("\"sp1\": \"live\", {fa}, \"tip_cap\": 2500000, \"sp1_fee_cap\": 0.004"));
    assert!(c.lines.iter().any(|l| l.contains("Jito tips at most 2500000 lamports a try, paid by fills only")), "{:?}", c.lines);
    let tag = c.g().f[0].tag;
    let s = c.tri(t96(1, 1, tag, 2_400_000)); c.fails(s, 901, 100);
    assert_eq!((c.p.st.tips, c.g().tip.paid), (0, 0), "a failed try never pays it");
    for (w, paid, live) in [(2u64, 2_400_000u64, true), (3, 4_800_000, false)] {
        c.tri(t96(w, 1, tag, 2_400_000)); let mut v = serde_json::json!({"ev": "presend_live_fill", "w": w, "n": 1}); c.p.sp1_rec(&mut v); c.p.sp1_tick(); c.drain();
        assert_eq!((c.g().tip.paid, c.st().unwrap().0), (paid, live), "the second fill's tip takes it over sp1_fee_cap: back to log");
    }
}
