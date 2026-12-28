// =====================================================================================================================
// dip112 engine tests: GBX COPIES OF SELLER'S AND SWEEP'S TRIES (ps105_gbx.rs `Own`, ps101_sl1live.rs `send_try`, `holds_check`)
//  * "gbx_sl1": absent / off = no copy of SELLER's, as before; log = built and recorded, never sent; live = as "gbx" says, from a running log only
//  * the copy goes for the slot the try is FOR, behind the normal try, one or "gbx_tries" a slot; SELLER's normal tries are the same bytes with and without it
//  * THE COPY CARRIES THE CHECK ON THE HOLDER'S BALANCE BEFORE ITS ONE BUY and no tip: it succeeds only by buying; a list without the check, behind the buy or with other numbers is refused
//  * SWEEP's copies by its own key "sw1_gbx" (0, 1, 2 a slot); SELLER2 has none
//  * live against a mock endpoint on this machine: registered before the bytes leave, under the run's caps; SELLER at log while GBX is live: never sent
//  * the main loop: a fill through a copy is SELLER's fill (its caps count one), counts in GBX's caps, one position; a dropped copy costs nothing
// =====================================================================================================================
use super::dip105_gbx_tests::{handler, keys, lane, list, mock, reqs, skips, ONE};
use super::dip107_gbxlive_tests::{att, dir, MONEY};
use super::super::ps101_sl1live::{guard, holds_check, Wn};
use super::super::ps90_x::{self as x90, SL1, SL2, SW1};
use super::super::ps94_sp1::dip94_sp1_tests::{at, book, cfg_of, Th};
use super::super::*;
use super::*;
use arbx::seller_live::{Shot, Shots};
use mock::Reply;
use prost::Message;

const HA: Pk = [0xA2u8; 32];
const B: u64 = 25_050_000_000_001;
fn acct_lock() -> std::sync::MutexGuard<'static, ()> { ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()) }
fn wide(dry: bool) -> Cfg { let mut c = cfg_of(&[]); c.path_max_per_sec = 400; c.max_per_sec = 1200; c.dry = dry; c }
/// one window of `arm`, its coin-slot for `s`: eight tries from the slot before on -> (its tries, its copies)
fn go(th: &mut Th, id: u64, arm: usize, s: u64) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    let sh = th.sh(); th.recs.clear();
    let mut w = th.win(id, arm as u8 + 2, s - 1, true); w.spend = 490_000_000;
    let x = Arc::new(Wn { shots: Shots::default(), g: guard(ps84_guardcfg::program(), None), out: AtomicU64::new(0) });
    match arm { SL1 => &sh.f47.sl1, SL2 => &sh.f47.sl2, _ => &sh.f47.sw1 }.put(id, x.clone());
    assert!(x.shots.put(Shot { slot: s, min_out: 7_000_000_000, acct: HA, b: B, lim: 3.1e-8, t0: arbx::fast::mono_ns() + 5_000_000, gap: 12_000_000, n: 8, sent: 0, stop: None, dl: 0 }));
    sh.slot.store(s - 1, Ordering::Relaxed); th.push(w); let t = Instant::now();
    while th.tries(id).len() < 8 { assert!(t.elapsed() < Duration::from_secs(5), "{:?}", sh.f47.sl1.skips.lock().unwrap()); th.run(2); } th.run(4);
    x.shots.close(); sh.wins.lock().unwrap().retain(|q| q.id != id); th.run(3); x90::del(id);
    (th.tries(id), reqs(th))
}
/// a try without its times: the signature stands for every byte
fn what(r: &serde_json::Value) -> (String, u64, u64, String, u64) { (r["sig"].as_str().unwrap().into(), r["cu_price"].as_u64().unwrap(), r["tip"].as_u64().unwrap(), r["path"].as_str().unwrap().into(), r["deadline"].as_u64().unwrap()) }
async fn sender(dry: bool, lanes: Vec<Lane>) -> Th { let mut th = Th::new(wide(dry), [None; 3]).await; let sh = th.sh(); assert!(sh.f47.gbx.lanes.set(lanes).is_ok()); th.p.bh90.gbx.helpers = true; *sh.f47.gbx.tap.lock().unwrap() = Some(Vec::new()); th }

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip112_gbx_copies_of_seller_and_sweep() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), acct_lock());
    const Z: u64 = 9_300_000;
    book(Z);
    let lanes = || vec![lane("gbx-fra", "http://127.0.0.1:9", "fra", 5, 0xB1)];
    let on_list = |sh: &Shared| list(sh, Z, &(10..90).map(|i| (at(Z, 2, i), "fra")).collect::<Vec<_>>(), unix_ms(), None);
    let pause = || std::thread::sleep(Duration::from_millis(1_050));
    // ---- WITHOUT THE KEY: GBX runs (a T2 window gets its copy), SELLER's and SELLER2's tries get none. SELLER's tries of a fresh sender are kept for the comparison
    let mut th = sender(true, lanes()).await; let sh = th.sh(); on_list(&sh);
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000}"#); assert_eq!((th.p.bh90.gbx.sl1, sh.f47.gbx.sl1.load(Ordering::Relaxed)), (Mode::Off, 0));
    let (a0, g) = go(&mut th, 31, SL1, at(Z, 2, 10)); assert!(a0.len() == 8 && g.is_empty(), "{g:?}");
    let (_, g) = go(&mut th, 32, SL2, at(Z, 2, 12)); assert!(g.is_empty()); let (_, g) = go(&mut th, 33, SW1, at(Z, 2, 14)); assert!(g.is_empty(), "\"sw1_gbx\" 0");
    th.recs.clear(); th.alone(34, 0, at(Z, 2, 16), true, 3); assert_eq!(reqs(&th).len(), 1); th.end();
    // ---- LOG: one copy a slot, for the slot the try is FOR, behind the first try; the eight normal tries are the same bytes
    let mut th = sender(true, lanes()).await; let sh = th.sh(); on_list(&sh);
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_sl1": "log"}"#); assert_eq!((th.p.bh90.gbx.sl1, sh.f47.gbx.sl1.load(Ordering::Relaxed)), (Mode::Log, 1));
    let s = at(Z, 2, 10); let (a1, g) = go(&mut th, 31, SL1, s);
    assert_eq!(a0.iter().map(what).collect::<Vec<_>>(), a1.iter().map(what).collect::<Vec<_>>(), "SELLER's normal tries do not move");
    assert_eq!(g.len(), 1, "{g:?} {}", sh.f47.gbx.skips_json()); let r = &g[0];
    assert_eq!((r["w"].as_u64(), r["slot"].as_u64(), r["leader"].as_str(), r["kind"].as_str(), r["sent"].as_bool(), r["why_not_sent"].as_str(), &r["twin_of"]), (Some(31), Some(s), Some("L210"), Some("sl1"), Some(false), Some("log"), &a1[0]["sig"]));
    // THE BYTES: one transaction for slot s; the guard with his account and B stands before the one buy; no transfer at all
    let tap = sh.f47.gbx.tap.lock().unwrap().clone().unwrap(); let b = gbx::SendBundleRequest::decode(&tap[0][..]).unwrap().bundle.unwrap(); assert_eq!((b.slot, b.packets.len()), (Some(s), 1));
    let (tx, _) = arbx::tx::parse_wire(&b.packets[0].data).unwrap();
    let g43 = guard(ps84_guardcfg::program(), None); let user = SigningKey::from_bytes(&[0x63; 32]).verifying_key().to_bytes(); let shot = Shot { slot: s, min_out: 7_000_000_000, acct: HA, b: B, lim: 3.1e-8, t0: 0, gap: 1, n: 8, sent: 0, stop: None, dl: 0 };
    let want = g43.ix(user, s, &ps43_guard::HSet::default(), 0, Some((HA, B)));
    let ig = tx.ixs.iter().position(|x| tx.keys[x.program as usize] == want.program && x.data == want.data).expect("the guard with the check"); let ib = tx.ixs.iter().position(|x| tx.keys[x.program as usize] == *arbx::snipe::PUMP).unwrap();
    assert!(ig < ib && tx.keys.contains(&HA) && tx.ixs.iter().filter(|x| tx.keys[x.program as usize] == *arbx::snipe::PUMP).count() == 1 && !tx.ixs.iter().any(|x| tx.keys[x.program as usize] == [0u8; 32] && x.data.len() == 12), "guard at {ig}, buy at {ib}");
    let buy = &tx.ixs[ib]; assert_eq!((u64::from_le_bytes(buy.data[8..16].try_into().unwrap()), u64::from_le_bytes(buy.data[16..24].try_into().unwrap())), (490_000_000, 7_000_000_000));
    // THE QUESTION ITSELF: the list as it is; without the guard; the guard behind the buy; another B, another account, another slot
    let to = |v: &arbx::tx::Tx| -> Vec<build::Ix> { v.ixs.iter().map(|x| build::Ix { program: v.keys[x.program as usize], accounts: x.accounts.iter().map(|a| build::Meta { key: v.keys[*a as usize], signer: v.keys[*a as usize] == user, writable: true }).collect(), data: x.data.clone() }).collect() };
    let l = to(&tx); let fix = |l: Vec<build::Ix>| -> Vec<build::Ix> { l.into_iter().map(|x| if x.data == want.data { want.clone() } else { x }).collect() }; let l = fix(l);
    assert!(holds_check(&l, &g43, user, &shot));
    let mut v = l.clone(); v.remove(ig); assert!(!holds_check(&v, &g43, user, &shot)); let mut v = l.clone(); v.swap(ig, ib); assert!(!holds_check(&v, &g43, user, &shot));
    for x in [Shot { b: B + 1, ..shot }, Shot { acct: [7; 32], ..shot }, Shot { slot: s + 1, ..shot }, Shot { dl: 1, ..shot }, Shot { b: 0, ..shot }] { assert!(!holds_check(&l, &g43, user, &x)); }
    // the last question is asked of the copy's own list: a list it says no to is not signed and not recorded, the same list with a yes is
    {
        let (o, _ox) = crossbeam_channel::unbounded(); let (x, _xx) = crossbeam_channel::unbounded(); let mut z = Snd105::default(); let mut w = th.win(39, SL1 as u8 + 2, at(Z, 2, 50) - 1, true); w.spend = 490_000_000;
        let sc = SCfg { cfg: th.cfg.clone(), user, key: SigningKey::from_bytes(&[0x63; 32]), guard: GuardEnc { disc: 15, op: 5, acct: false }, routes: Default::default(), handle: tokio::runtime::Handle::current(), fpg: None };
        for (i, yes) in [false, true].into_iter().enumerate() {
            pause(); let (s, a) = (at(Z, 2, 50 + 2 * i as u64), att(39, 1, w.mint, [9; 64], "p", false, 0)); let (n, k) = (sh.f47.gbx.built.load(Ordering::Relaxed), skips(&sh, S_SHAPE)); let check = move |_: &[build::Ix]| yes;
            z.twin(&sh, &sc, &o, &x, Try { w: &w, att: &a, slot: s, leader: "", ixs: &l, bh: [3; 32], alts: &[], keep: &[], own: Some(Own { arm: "sl1", most: 1, n: None, check: &check }) }, |_| None);
            assert_eq!((sh.f47.gbx.built.load(Ordering::Relaxed) - n, skips(&sh, S_SHAPE) - k), if yes { (1, 0) } else { (0, 1) }, "{yes} {}", sh.f47.gbx.skips_json());
        }
        x90::del(39);
    }
    // ---- "gbx_tries": 2 = two copies, each its own bytes; a slot that is not on the list: none
    pause(); keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_tries": 2, "gbx_sl1": "log"}"#);
    let (a, g) = go(&mut th, 35, SL1, at(Z, 2, 20)); assert_eq!(g.iter().map(|r| (r["i"].as_u64(), r["twin_of"].clone())).collect::<Vec<_>>(), [(Some(0), a[0]["sig"].clone()), (Some(1), a[1]["sig"].clone())]); assert_ne!(g[0]["sig"], g[1]["sig"]);
    let (_, g) = go(&mut th, 36, SL1, at(Z, 2, 95)); assert!(g.is_empty()); let (_, g) = go(&mut th, 37, SL1, at(Z, 0, 20)); assert!(g.is_empty());
    // ---- LIVE FROM OFF IS HELD at log, said once; from a running log it is live, but "gbx" itself is at log: nothing is sent
    let _ = out_of(&mut th); keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000}"#); assert_eq!(sh.f47.gbx.sl1.load(Ordering::Relaxed), 0);
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_sl1": "live"}"#); assert!(th.p.bh90.gbx.sl1 == Mode::Log && th.p.bh90.gbx.sl1_held); keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_sl1": "live"}"#); assert_eq!(th.p.bh90.gbx.sl1, Mode::Log);
    let r = out_of(&mut th); assert_eq!(r.iter().filter(|r| r["key"] == "gbx_sl1" && r["ok"] == false && r["err"] == "HELD").count(), 1, "{r:?}"); assert!(r.iter().any(|r| r["ok"] == true && r["dip105"]["gbx_sl1"] == "log" && r["was"]["dip105"]["gbx_sl1"] == "off"));
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_sl1": "log"}"#); keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_sl1": "live"}"#); assert_eq!((th.p.bh90.gbx.sl1, sh.f47.gbx.sl1.load(Ordering::Relaxed)), (Mode::Live, 2));
    pause(); let (_, g) = go(&mut th, 38, SL1, at(Z, 2, 24)); assert_eq!((g.len(), g[0]["sent"].as_bool(), g[0]["mode"].as_str()), (1, Some(false), Some("log")));
    // (a word that is no mode: what runs goes on)
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_sl1": "probe"}"#); assert_eq!(th.p.bh90.gbx.sl1, Mode::Live);
    // ---- SWEEP by its own key: 1, 2, 0 a slot, whatever "gbx_tries" and "gbx_sl1" say; SELLER2 none
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_tries": 1}"#);
    for (i, n) in [1u32, 2, 0].into_iter().enumerate() { pause(); sh.f47.sww.gbx.store(n, Ordering::Relaxed); let (a, g) = go(&mut th, 40 + i as u64, SW1, at(Z, 2, 30 + 2 * i as u64)); assert!(a.len() == 8 && g.len() == n as usize && g.iter().all(|r| r["kind"] == "sw1" && r["sent"] == false), "{n}: {g:?}"); }
    sh.f47.sww.gbx.store(2, Ordering::Relaxed); keys(&mut th.p, r#"{"gbx": "off"}"#); let (_, g) = go(&mut th, 44, SW1, at(Z, 2, 40)); assert!(g.is_empty(), "only while GBX itself runs");
    assert_eq!(sh.f47.gbx.sent.load(Ordering::Relaxed), 0); assert!(sh.f47.gbx.ev_rx.try_recv().is_err());
    th.end();
}
fn out_of(th: &mut Th) -> Vec<serde_json::Value> { th.drain(); std::mem::take(&mut th.recs) }

/// LIVE against a mock endpoint of this machine: SELLER's and SWEEP's copies are sent, registered as tries of their windows, under the run's caps; SELLER at log beside a live GBX: never
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn dip112_gbx_live_against_the_mock() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = (crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner()), acct_lock());
    const Z: u64 = 9_310_000;
    book(Z);
    let d = dir("sl1live");
    let m = mock::start(handler(|_| Reply::ok(arbx::send::jito::SendBundleResponse { uuid: "u".into() }.encode_to_vec()))).await;
    let l = lane("gbx-test", &m.url, "fra", 5, 0xB7); assert!(l.gbx.local && l.gbx.login(false).await.is_ok());
    let mut th = sender(false, vec![l]).await; let sh = th.sh(); th.p.bh90.gbx.caps_path = Some(d.join("run.gbxcaps").display().to_string());
    list(&sh, Z, &(10..90).map(|i| (at(Z, 2, i), "fra")).collect::<Vec<_>>(), unix_ms(), None);
    let k = |x: &str| format!("{{\"gbx\": \"live\", {MONEY}{x}}}"); let pause = || std::thread::sleep(Duration::from_millis(1_050));
    keys(&mut th.p, r#"{"gbx": "log", "gbx_sl1": "log"}"#); keys(&mut th.p, &k(r#", "gbx_sl1": "log""#)); assert_eq!((sh.f47.gbx.mode.load(Ordering::Relaxed), sh.f47.gbx.sl1.load(Ordering::Relaxed)), (2, 1));
    let _ = th.arx.try_iter().count();
    // SELLER's copies at log: built, recorded, not sent, not registered, nothing held
    let (_, g) = go(&mut th, 61, SL1, at(Z, 2, 10)); assert!(g.len() == 1 && g[0]["sent"] == false && g[0]["why_not_sent"] == "log" && m.calls(gbx::SEND_BUNDLE).is_empty() && th.arx.try_iter().all(|a| a.wst != WST) && sh.f47.gbx.open.lock().unwrap().copies == 0, "{g:?}");
    // live: the copy is sent and registered with its own number, its window and its fee stand among what is out
    pause(); keys(&mut th.p, &k(r#", "gbx_sl1": "live""#)); let (a, g) = go(&mut th, 62, SL1, at(Z, 2, 12)); assert!(g.len() == 1 && g[0]["sent"] == true && g[0]["mode"] == "live" && g[0]["kind"] == "sl1", "{g:?} {}", sh.f47.gbx.skips_json());
    let calls = m.wait_calls(gbx::SEND_BUNDLE, 1, 2_000).await; assert_eq!((calls.len(), gbx::digest(&calls[0].body)), (1, g[0]["req_sha256"].as_str().unwrap().to_string()));
    let c: Vec<Att> = th.arx.try_iter().filter(|a| a.wst == WST).collect(); assert_eq!((c.len(), c[0].w, c[0].n, c[0].tip, bs58::encode(&c[0].sig).into_string()), (1, 62, a[0]["n"].as_u64().unwrap() as u32 + N_BASE, 0, g[0]["sig"].as_str().unwrap().to_string()));
    { let o = sh.f47.gbx.open.lock().unwrap(); assert_eq!((o.copies, o.wins.get(&62).copied(), o.fees), (1, Some(1), g[0]["fee"].as_u64().unwrap())); }
    // SWEEP's, two a slot: the caps of the run hold for all of them: 0.005 of fees is two copies at 0.0022: one more, then no room
    pause(); sh.f47.sww.gbx.store(2, Ordering::Relaxed); let n = skips(&sh, S_CAP); let (_, g) = go(&mut th, 63, SW1, at(Z, 2, 14)); assert!(g.len() == 1 && g[0]["sent"] == true && g[0]["kind"] == "sw1" && skips(&sh, S_CAP) > n, "the run's fee cap counts SELLER's copy that is still out: {g:?}");
    assert_eq!((m.wait_calls(gbx::SEND_BUNDLE, 2, 2_000).await.len(), sh.f47.gbx.open.lock().unwrap().wins.len()), (2, 2));
    // a third window: both fills of the run could still be taken by the two that are out
    pause(); sh.f47.gbx.fee_room.store(1_000_000_000, Ordering::Relaxed); let n = skips(&sh, S_CAP); let (_, g) = go(&mut th, 64, SL1, at(Z, 2, 16)); assert!(g.is_empty() && skips(&sh, S_CAP) > n);
    // SELLER's key back to log, GBX still live: at once
    sh.f47.gbx.fills_left.store(9, Ordering::Relaxed); keys(&mut th.p, &k(r#", "gbx_sl1": "log""#)); sh.f47.gbx.fills_left.store(9, Ordering::Relaxed); sh.f47.gbx.fee_room.store(1_000_000_000, Ordering::Relaxed);
    pause(); let (_, g) = go(&mut th, 65, SL1, at(Z, 2, 18)); assert!(g.len() == 1 && g[0]["sent"] == false && m.calls(gbx::SEND_BUNDLE).len() == 2, "{g:?}");
    tokio::time::sleep(Duration::from_millis(50)).await; let _ = th.arx.try_iter().count(); th.end(); let _ = std::fs::remove_dir_all(&d);
}

/// THE MAIN LOOP: SELLER's window filled through its copy: one fill of SELLER's (its own caps count it once), one of GBX's; the normal try behind it fails at the account and nothing doubles
#[test]
fn dip112_gbx_a_fill_through_a_copy_is_sellers() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = acct_lock();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap(); let _in = rt.enter();
    let d = dir("sl1fill");
    let (mut c, w, m) = super::super::ps101_sl1live::dip102_sl1live_tests::seller_window("g112");
    let _ = c.p.sh.f47.gbx.lanes.set(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0xE7)]); c.p.bh90.gbx.helpers = true; c.p.bh90.gbx.caps_path = Some(d.join("run.gbxcaps").display().to_string());
    c.p.bh90.gbx.probe.reader = Some(Arc::new(|s, _| (Some(0), Some(vec![None; s.len()]))));
    keys(&mut c.p, r#"{"gbx": "log", "gbx_sl1": "log"}"#); keys(&mut c.p, &format!("{{\"gbx\": \"live\", {MONEY}, \"gbx_sl1\": \"live\"}}")); c.drain();
    let normal = c.attempt(w, m.mint, 1003); let mut s = [0x77u8; 64]; s[1] = 7;
    { let mut o = c.p.sh.f47.gbx.open.lock().unwrap(); *o.wins.entry(w).or_insert(0) += 1; o.fees += 2_200_000; o.copies += 1; o.new.insert(s, (w, 2_200_000)); } ps43_b::tier_fee_note(&s, 2_205_000);
    c.atx.send(att(w, 1, m.mint, s, "gbx-test", true, 1004)).unwrap(); c.p.drain_atts();
    let mut m = m; c.fill(&mut m, s, 1004, 9, 240_000_000);
    let p = &c.p.pos[&m.mint]; assert_eq!((p.w, c.p.sl1.lv.caps.as_ref().unwrap().fills, c.p.bh90.gbx.caps.as_ref().unwrap().fills), (w, 1, 1));
    let r = c.ev("presend_live_fill").pop().unwrap(); assert_eq!((r["kind"].as_str(), r["path"].as_str(), r["gbx"].is_object()), (Some("sl1"), Some("gbx-test"), true), "{r}");
    // the normal try lands behind it: failed, its small fee; one position, one fill
    super::dip107_gbxlive_tests::failed(&mut c.p, normal, 1004, 81_480); c.p.sl1_tick(); c.drain();
    assert_eq!((c.p.pos.len(), c.p.sl1.lv.caps.as_ref().unwrap().fills, c.p.bh90.gbx.caps.as_ref().unwrap().failed), (1, 1, 0), "a failed normal try is no alarm of GBX's");
    let _ = std::fs::remove_dir_all(&d);
}
