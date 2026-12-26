// =====================================================================================================================
// dip107 engine tests: GBX LIVE and the PROBE (ps105_gbx.rs), every bundle against a mock endpoint on this machine
//  * THE GATE: live comes from a running log only (the first read and "off" are held); refused without all three money keys; a money
//    value out of range counts as not written; a key taken out while live = back to log; a dry run and a remote lane; no lane; no caps file
//  * THE MAIN LOOP: a fill through a GBX copy is a fill like any other (one position, its real fee in the record) and counts in the run's
//    caps; the window's normal try behind it fails at the account and nothing doubles; a copy that never shows = dropped, not unseen, no fee;
//    a reached cap = back to log, held, said; A RESTART goes on with the file's counts; THE ALARM: a copy seen failed = stop for the run
//  * THE SENDER, live against the mock: the copy is registered with its own try number before its bytes leave; the endpoint gets exactly
//    the recorded bytes; NO NORMAL LANE EVER GETS A GBX-PRICED TRANSACTION (every byte handed to the lanes' send function is looked at);
//    answers out of order; no token and an EXPIRED token = no bundle; a dead endpoint; the caps as the sender sees them, copies still out counted
//  * THE PROBE: exactly N bundles of a transaction that cannot buy; login right and refused; never seen = pass; seen = alarm; 5 a run
//  * THE SOURCE ITSELF: a GBX-priced transaction is made in one function and its bytes have one way out (a new use fails this test)
// =====================================================================================================================
use super::dip105_gbx_tests::{handler, keys, lane, list, mock, reqs, skips, ONE};
use super::super::ps94_sp1::dip94_sp1_tests::{at, book, cfg_of, Th};
use super::*;
use ed25519_dalek::SigningKey;
use mock::{Reply, Seen};
use prost::Message;
use std::sync::atomic::AtomicU32;

const USER: Pk = [0x5A; 32];
const MONEY: &str = r#""gbx_fee": 2200000, "gbx_run_fee_cap": 0.005, "gbx_max_fills": 2"#;
fn dir(tag: &str) -> std::path::PathBuf { let d = std::env::temp_dir().join(format!("dip107_{tag}_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
/// a main loop of its own with the given lanes and caps file; no helper task
fn main_loop(lanes: Vec<Lane>, caps: &str) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<pslive::Out>) {
    let (mut p, a, orx) = PsLive::for_test(cfg_of(&[]), USER);
    let _ = orx.try_iter().count();
    assert!(p.sh.f47.gbx.lanes.set(lanes).is_ok());
    p.bh90.gbx.helpers = true;
    p.bh90.gbx.caps_path = Some(caps.to_string());
    (p, a, orx)
}
fn out(orx: &crossbeam_channel::Receiver<pslive::Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { pslive::Out::Rec(v) => r.push(v), pslive::Out::Line(x) => l.push(x) } }
    (r, l)
}
fn mode(p: &PsLive) -> u8 { p.sh.f47.gbx.mode.load(Ordering::Relaxed) }
fn sig(b: u8) -> [u8; 64] { let mut s = [b; 64]; s[1] = 0x07; s }
/// a registered try of window `w`: a GBX copy on `path` (its mark and its own number) or a normal try
fn att(w: u64, n: u32, mint: Pk, s: [u8; 64], path: &str, copy: bool, slot: u64) -> Att {
    Att { sp: None, w, n: if copy { n + N_BASE } else { n }, mint, sig: s, tag: pl::PS_TAG | (0xD107 << 32) | s[0] as u64, path: path.into(), client: "JitoLabs".into(), slot, deadline: slot + 1, lim: 1.0, min_out: 1, p_sign: 1.0,
        sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: if copy { None } else { Some(6) } }, tip: if copy { 0 } else { 1_000_000 }, wst: if copy { WST } else { "written" },
        ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }
}
fn buy(mint: Pk, s: [u8; 64], slot: u64) -> pl::Trade { pl::Trade { mint, s: slot, i: 7, j: 0, sig: s, user: USER, buy: true, sol: 490_000_000, tok: 10_000_000_000_000, vsol: 40_490_000_000, vtok: 790_000_000_000_000, fbps: 95, cbps: 30, t_rx: slot * 1_000_000 + 7 } }
fn failed(p: &mut PsLive, s: [u8; 64], slot: u64, fee: u64) {
    let x = arbx::feeds::ExecInfo { index: 9, fee, ok: false, trades: vec![], creates: vec![], mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + 9, t_decoded: slot * 1_000_000 + 9, executed: Some(false), tx: arbx::tx::Tx { sig: s, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x)) };
    p.on_arrival(&a, slot);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_live_comes_from_a_running_log_with_its_money() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("gate");
    let caps = d.join("run.jsonl.gbxcaps").display().to_string();
    let (mut p, _a, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0xE1)], &caps);
    let live = format!("{{\"gbx\": \"live\", {MONEY}}}");
    // A LIVE AT THE RUN'S FIRST READ IS HELD, with every money key there; said once
    keys(&mut p, &live);
    let (r, l) = out(&orx);
    assert!(mode(&p) == 1 && p.bh90.gbx.held && p.bh90.gbx.eff == Mode::Log && l.iter().any(|x| x.contains("\"live\" is REFUSED (HELD")), "{l:?}");
    assert!(r.iter().any(|x| x["ok"] == false && x["kept"] == "log" && x["held"] == true && x["asked"] == "live"));
    assert!(!std::path::Path::new(&caps).exists(), "a held live opens no caps file");
    keys(&mut p, &live);
    let (r, l) = out(&orx);
    assert!(mode(&p) == 1 && r.iter().all(|x| x["ok"] != false) && !l.iter().any(|x| x.contains("REFUSED")), "said once: {l:?}");
    // from a running log: REFUSED WITHOUT ITS MONEY, naming what is missing; a value out of range counts as not written (SOL, not lamports)
    keys(&mut p, r#"{"gbx": "log"}"#);
    assert!(!p.bh90.gbx.held);
    for (j, missing) in [(r#"{"gbx": "live"}"#.to_string(), vec!["gbx_fee", "gbx_run_fee_cap", "gbx_max_fills"]), (r#"{"gbx": "live", "gbx_fee": 2200000}"#.to_string(), vec!["gbx_run_fee_cap", "gbx_max_fills"]),
        (r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 5000000, "gbx_max_fills": 2}"#.to_string(), vec!["gbx_run_fee_cap"]), (r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.005, "gbx_max_fills": 0}"#.to_string(), vec!["gbx_max_fills"])] {
        keys(&mut p, &j);
        let (_, l) = out(&orx);
        let x = l.iter().find(|x| x.contains("live needs its money written")).unwrap_or_else(|| panic!("{j}: {l:?}"));
        assert!(mode(&p) == 1 && missing.iter().all(|k| x.contains(&format!("\"{k}\""))) && x.matches("\"gbx_").count() == missing.len(), "{j}: {x}");
        keys(&mut p, r#"{"gbx": "log"}"#);
    }
    let _ = out(&orx);
    // ALL THREE WRITTEN, FROM LOG: LIVE. The caps file is opened (engine start 1), the sender's room is the caps'
    keys(&mut p, &live);
    let (r, l) = out(&orx);
    assert_eq!((mode(&p), p.bh90.gbx.eff, p.bh90.gbx.held, p.sh.f47.gbx.fills_left.load(Ordering::Relaxed), p.sh.f47.gbx.fee_room.load(Ordering::Relaxed)), (2, Mode::Live, false, 2, 5_000_000));
    assert!(l.iter().any(|x| x.contains("GBX LIVE: copies are SENT | at most 2 fills (0 so far) and 0.005000 SOL")) && l.iter().any(|x| x.contains("caps of this run (engine start 1)")), "{l:?}");
    assert!(r.iter().any(|x| x["ev"] == "gbx_caps" && x["start"] == 1) && r.iter().any(|x| x["ok"] == true && x["dip105"]["gbx"] == "live" && x["dip105"]["gbx_max_fills"] == 2));
    assert_eq!(gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap(), gbx::Caps { starts: 1, ..Default::default() });
    // a cap raised while live: taken, still live
    keys(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.005, "gbx_max_fills": 3}"#);
    assert_eq!((mode(&p), p.sh.f47.gbx.fills_left.load(Ordering::Relaxed)), (2, 3));
    // A MONEY KEY TAKEN OUT WHILE LIVE: back to log at once, held
    keys(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_max_fills": 3}"#);
    let (r, l) = out(&orx);
    assert!(mode(&p) == 1 && p.bh90.gbx.held && l.iter().any(|x| x.contains("BACK TO LOG, HELD (keys")) && r.iter().any(|x| x["ev"] == "gbx_budget" && x["why"] == "keys"), "{l:?}");
    keys(&mut p, &live);
    assert_eq!(mode(&p), 1, "held until the key reads log");
    // FROM OFF: held too
    keys(&mut p, r#"{"gbx": "off"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("HELD")));
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    assert_eq!(mode(&p), 2);
    // FROM LIVE STRAIGHT TO PROBE: held too (each of the two comes from a running log only); live is over
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && p.bh90.gbx.eff == Mode::Log && !p.bh90.gbx.probe.on && l.iter().any(|x| x.contains("\"probe\" is REFUSED (HELD")), "{l:?}");
    // A DRY RUN AND A LANE THAT IS NOT ON THIS MACHINE: refused (these tests' engines are dry ones; the name resolves nowhere)
    let (mut p, _a, orx) = main_loop(vec![lane("gbx-far", "http://fra-gbx.invalid:5064", "fra", 5, 0xE2)], &d.join("b.gbxcaps").display().to_string());
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("a dry run sends bundles only to an endpoint on this machine")), "{l:?}");
    // NO LANE; A CAPS FILE THAT CANNOT BE WRITTEN: no live
    let (mut p, _a, orx) = main_loop(Vec::new(), &d.join("c.gbxcaps").display().to_string());
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("\"live\" is REFUSED (no enabled [[send]] entry of kind gbx-bundle")), "{l:?}");
    let (mut p, _a, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0xE3)], &d.join("no/such/dir/x.gbxcaps").display().to_string());
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("its caps file")), "{l:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_fills_caps_a_restart_and_the_alarm() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let d = dir("fills");
    let caps = d.join("run.jsonl.gbxcaps").display().to_string();
    let live = format!("{{\"gbx\": \"live\", {MONEY}}}");
    let l1 = || vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0xF1)];
    let (mut p, atx, orx) = main_loop(l1(), &caps);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    assert_eq!(mode(&p), 2);
    let _ = out(&orx);
    let (m1, m2, m3) = ([0x31u8; 32], [0x32u8; 32], [0x33u8; 32]);
    // ---- WINDOW 7: a normal try and its GBX copy are out. THE COPY FILLS: a fill like any other, on the lane "gbx-test", with the chain's fee of
    // that transaction (5,000 + 2,200,000 of priority) and no tip; GBX's caps count it
    atx.send(att(7, 3, m1, sig(1), "flashblock-ps", false, 500)).unwrap();
    atx.send(att(7, 3, m1, sig(2), "gbx-test", true, 500)).unwrap();
    p.drain_atts();
    ps43_b::tier_fee_note(&sig(2), psfeeab::fail_fee(110_000, 20_000_000));
    p.fill(&buy(m1, sig(2), 500), 2_205_000, false);
    let (r, l) = out(&orx);
    let f = r.iter().find(|x| x["ev"] == "presend_live_fill").unwrap_or_else(|| panic!("{r:?}"));
    assert_eq!((f["path"].as_str(), f["fee"].as_u64(), f["tip"].as_u64(), f["n"].as_u64(), f["w"].as_u64(), f["sol_in"].as_u64()), (Some("gbx-test"), Some(2_205_000), Some(0), Some(3 + N_BASE as u64), Some(7), Some(490_000_000)));
    assert_eq!((f["gbx"]["lane"].as_str(), f["gbx"]["fee"].as_u64(), f["gbx"]["n"].as_u64(), f["gbx"]["fees"].as_u64()), (Some("gbx-test"), Some(2_200_000), Some(1), Some(2_200_000)));
    let g = r.iter().find(|x| x["ev"] == "gbx_fill").unwrap();
    assert_eq!((g["fee"].as_u64(), g["tx_fee"].as_u64(), g["fills"].as_u64(), g["lane"].as_str()), (Some(2_200_000), Some(2_205_000), Some(1), Some("gbx-test")));
    assert!(l.iter().any(|x| x.contains("GBX FILL") && x.contains("this run 1 of 2 fills, 0.002200 of 0.005000 SOL")), "{l:?}");
    assert_eq!((p.pos.len(), p.pos.contains_key(&m1), mode(&p), p.sh.f47.gbx.fills_left.load(Ordering::Relaxed), p.sh.f47.gbx.fee_room.load(Ordering::Relaxed)), (1, true, 2, 1, 2_800_000));
    assert_eq!(gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap(), gbx::Caps { starts: 1, fills: 1, fees: 2_200_000, ..Default::default() }, "in the file at once");
    // the same landing delivered a second time by the feed: booked once (the engine's own rule), GBX's caps too
    p.fill(&buy(m1, sig(2), 500), 2_205_000, false);
    assert_eq!(p.bh90.gbx.caps.as_ref().unwrap().fills, 1);
    // THE WINDOW'S NORMAL TRY LANDS BEHIND IT AND FAILS (our account exists already): its own small fee, still ONE position, GBX not touched
    failed(&mut p, sig(1), 500, 5_110);
    let (r, _) = out(&orx);
    assert!(!r.iter().any(|x| x["ev"] == "gbx_failed") && p.pos.len() == 1 && mode(&p) == 2 && p.bh90.gbx.caps.as_ref().unwrap().failed == 0);
    // ---- WINDOW 8: the other way round: THE NORMAL TRY FILLS, the copy never shows (its bundle was dropped): no GBX fill, no fee, and the
    // copy is not an "unseen" try of its window or lane
    p.pos.clear();
    atx.send(att(8, 1, m2, sig(3), "flashblock-ps", false, 600)).unwrap();
    atx.send(att(8, 1, m2, sig(4), "gbx-test", true, 600)).unwrap();
    p.drain_atts();
    p.fill(&buy(m2, sig(3), 600), 5_110, false);
    let unseen0 = p.st.landed.get("unseen").copied().unwrap_or(0);
    p.tick(606, None);
    let (r, _) = out(&orx);
    let f = r.iter().find(|x| x["ev"] == "presend_live_fill").unwrap();
    assert_eq!((f["path"].as_str(), f.get("gbx"), f["fee"].as_u64()), (Some("flashblock-ps"), None, Some(5_110)));
    assert_eq!((p.bh90.gbx.dropped, p.st.landed.get("unseen").copied().unwrap_or(0), p.bh90.gbx.caps.as_ref().unwrap().fills, p.pos.len()), (1, unseen0, 1, 1));
    assert!(!r.iter().any(|x| x["ev"] == "gbx_fill"));
    // ---- A SECOND GBX FILL = "gbx_max_fills": 2 REACHED: back to log, held, with a record, a line and the sender's switch at once
    p.pos.clear();
    atx.send(att(9, 1, m3, sig(5), "gbx-test", true, 700)).unwrap();
    p.drain_atts();
    p.fill(&buy(m3, sig(5), 700), 2_205_000, false);
    let (r, l) = out(&orx);
    assert!(l.iter().any(|x| x.contains("GBX BACK TO LOG, HELD (gbx_max_fills: 2 fills of 2)")), "{l:?}");
    assert!(r.iter().any(|x| x["ev"] == "gbx_budget" && x["why"] == "gbx_max_fills" && x["fills"] == 2 && x["fees"] == 4_400_000));
    assert_eq!((mode(&p), p.bh90.gbx.eff, p.bh90.gbx.held, p.sh.f47.gbx.fills_left.load(Ordering::Relaxed), p.pos.len()), (1, Mode::Log, true, 0, 1));
    // written "live" again: held; log, then live: refused, the cap is reached; with a higher fill cap the FEE cap stops it (4.4 + 2.2 > 5.0 M)
    keys(&mut p, &live);
    assert_eq!(mode(&p), 1);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("a cap of the run is reached: 2 fills of 2")), "{l:?}");
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.005, "gbx_max_fills": 9}"#);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("one more fill of 0.002200 does not fit under 0.005000")), "{l:?}");
    drop(p);
    // ---- A RESTART OF THE ENGINE IN THE MIDDLE OF THE RUN: the file's counts go on. "live" at the first read is held; then with room: live
    let (mut p, atx, orx) = main_loop(l1(), &caps);
    let roomy = r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.02, "gbx_max_fills": 9}"#;
    keys(&mut p, roomy);
    assert!(mode(&p) == 1 && p.bh90.gbx.held);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, roomy);
    let (r, l) = out(&orx);
    assert_eq!((mode(&p), p.sh.f47.gbx.fills_left.load(Ordering::Relaxed), p.sh.f47.gbx.fee_room.load(Ordering::Relaxed)), (2, 7, 15_600_000));
    assert!(l.iter().any(|x| x.contains("caps of this run (engine start 2): 2 fills, 0.004400 SOL")) && r.iter().any(|x| x["ev"] == "gbx_caps" && x["start"] == 2 && x["fills"] == 2), "{l:?}");
    // ---- A GBX FILL THE FEED DID NOT SHOW (a status read opens the position): the copy's own fee, noted at its signing, is in the cost and
    // in GBX's caps, and the record names the lane
    let m4 = [0x34u8; 32];
    atx.send(att(11, 1, m4, sig(7), "gbx-test", true, 750)).unwrap();
    p.drain_atts();
    ps43_b::tier_fee_note(&sig(7), psfeeab::fail_fee(110_000, 20_000_000));
    assert_eq!(psfeeab::fail_fee(110_000, 20_000_000), 2_205_000);
    p.on_msg(PsMsg::Status(Box::new(ps43::StatusRes { req: ps43::StatusReq { sig: sig(7), w: 11, mint: m4, first_ns: arbx::fast::mono_ns(), min_out: 1 }, st: Some((750, true)), tokens: Some(9_000), ms: 1.0 })), &|_| false);
    let (r, _) = out(&orx);
    let f = r.iter().find(|x| x["ev"] == "presend_live_fill").unwrap_or_else(|| panic!("{r:?}"));
    assert_eq!((f["via"].as_str(), f["path"].as_str(), f["gbx"]["fee"].as_u64(), f["gbx"]["n"].as_u64()), (Some("status"), Some("gbx-test"), Some(2_200_000), Some(3)));
    let b = &p.pos[&m4].buys[0];
    assert_eq!((b.cost - b.sol_in - T22_ATA_RENT, p.bh90.gbx.caps.as_ref().unwrap().fills, p.bh90.gbx.caps.as_ref().unwrap().fees, mode(&p)), (2_205_000, 3, 6_600_000, 2));
    p.pos.clear();
    // ---- THE ALARM: A GBX COPY IS SEEN FAILED IN A BLOCK (it landed outside its bundle and paid its fee): back to log AT ONCE, a critical
    // alert's line, in the caps file, and NO LIVE FOR THE REST OF THE RUN, whatever the keys say, also after another restart
    atx.send(att(10, 2, m1, sig(6), "gbx-test", true, 800)).unwrap();
    p.drain_atts();
    ps43_b::tier_fee_note(&sig(6), psfeeab::fail_fee(110_000, 20_000_000));
    failed(&mut p, sig(6), 801, 2_205_000);
    let (r, l) = out(&orx);
    let x = r.iter().find(|x| x["ev"] == "gbx_failed").unwrap_or_else(|| panic!("{r:?}"));
    assert_eq!((x["lane"].as_str(), x["tx_fee"].as_u64(), x["slot"].as_u64(), x["failed"].as_u64()), (Some("gbx-test"), Some(2_205_000), Some(801), Some(1)));
    assert!(l.iter().any(|x| x.contains("GBX BACK TO LOG, HELD (failed_on_chain") && x.contains("paid 0.002205 SOL")), "{l:?}");
    assert_eq!((mode(&p), p.bh90.gbx.held, gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap().failed), (1, true, 1));
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, roomy);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("seen FAILED on chain in this run: no live in this run")), "{l:?}");
    drop(p);
    let (mut p, _atx, orx) = main_loop(l1(), &caps);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, roomy);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("no live in this run")) && l.iter().any(|x| x.contains("engine start 3") && x.contains("SEEN FAILED")), "{l:?}");
    // ---- THE ALARM BY A STATUS READ (the feed is blind and shows nothing): a fresh run, live, a copy out; the status read says it FAILED
    let caps2 = d.join("run2.jsonl.gbxcaps").display().to_string();
    let (mut p, atx, orx) = main_loop(l1(), &caps2);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, roomy);
    assert_eq!(mode(&p), 2);
    atx.send(att(12, 1, m2, sig(8), "gbx-test", true, 900)).unwrap();
    p.drain_atts();
    ps43_b::tier_fee_note(&sig(8), psfeeab::fail_fee(110_000, 20_000_000));
    p.on_msg(PsMsg::Status(Box::new(ps43::StatusRes { req: ps43::StatusReq { sig: sig(8), w: 12, mint: m2, first_ns: arbx::fast::mono_ns(), min_out: 1 }, st: Some((901, false)), tokens: None, ms: 1.0 })), &|_| false);
    let (r, l) = out(&orx);
    assert!(r.iter().any(|x| x["ev"] == "gbx_failed" && x["res"] == "status_read" && x["tx_fee"] == 2_205_000 && x["slot"] == 901), "{r:?}");
    assert!(mode(&p) == 1 && p.bh90.gbx.held && p.pos.is_empty() && l.iter().any(|x| x.contains("GBX BACK TO LOG, HELD (failed_on_chain")), "{l:?}");
    assert_eq!(gbx::Caps::parse(&std::fs::read_to_string(&caps2).unwrap()).unwrap().failed, 1);
    drop(p);
    // a damaged caps file: no live (never a fresh count)
    std::fs::write(&caps, "gbxcaps 1\nfills 0\n").unwrap();
    let (mut p, _atx, orx) = main_loop(l1(), &caps);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, roomy);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("its caps file")), "{l:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_live_sender_against_the_mock() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 9_700_000;
    book(Z);
    let d = dir("sender");
    // the endpoint answers its FIRST bundle after 700 ms and every later one at once (answers out of order)
    let nth = Arc::new(AtomicU32::new(0));
    let n2 = nth.clone();
    let m = mock::start(handler(move |_| { let k = n2.fetch_add(1, Ordering::Relaxed); let r = Reply::ok(arbx::send::jito::SendBundleResponse { uuid: format!("uuid-{k}") }.encode_to_vec()); if k == 0 { r.after(Duration::from_millis(700)) } else { r } })).await;
    let mut c = cfg_of(&[]);
    c.dry = false;                                                             // (the normal tries go to closed ports of this machine)
    let mut th = Th::new(c, [None; 3]).await;
    let sh = th.sh();
    let good = lane("gbx-test", &m.url, "fra", 5, 0xC7);
    assert!(good.gbx.local && good.gbx.login(false).await.is_ok());
    // (a second lane, Amsterdam: never logged in = no token)
    assert!(sh.f47.gbx.lanes.set(vec![good, lane("gbx-notoken", &m.url, "ams", 5, 0xC8)]).is_ok());
    th.p.bh90.gbx.helpers = true;
    th.p.bh90.gbx.caps_path = Some(d.join("run.gbxcaps").display().to_string());
    *sh.f47.gbx.tap.lock().unwrap() = Some(Vec::new());
    *SEND_TAP.lock().unwrap() = Some(Vec::new());
    let (s1, s2, s3, s4) = (at(Z, 2, 10), at(Z, 2, 20), at(Z, 2, 30), at(Z, 2, 40));
    list(&sh, Z, &[(s1, "fra"), (s2, "ams"), (s3, "fra"), (s4, "fra")], unix_ms(), None);
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000, "gbx_tries": 2, "gbx_cross": "off"}"#);
    keys(&mut th.p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.01, "gbx_max_fills": 3, "gbx_tries": 2, "gbx_cross": "off"}"#);
    assert_eq!((sh.f47.gbx.mode.load(Ordering::Relaxed), th.p.bh90.gbx.eff), (2, Mode::Live));
    let _ = th.arx.try_iter().count();
    // ---- two copies of one window in a Frankfurt slot
    let a = th.alone(51, 0, s1, true, 8);
    let g = reqs(&th);
    assert_eq!(g.iter().map(|r| (r["mode"].as_str(), r["sent"].as_bool(), r["lane"].as_str(), r.get("why_not_sent").is_none())).collect::<Vec<_>>(), vec![(Some("live"), Some(true), Some("gbx-test"), true); 2], "{g:?}");
    // REGISTERED as tries of the window before their bytes left: their own signature, their own number, no tip, the lane's name
    let atts: Vec<Att> = th.arx.try_iter().collect();
    let x: Vec<&Att> = atts.iter().filter(|x| x.wst == WST).collect();
    assert_eq!(x.iter().map(|x| (bs58::encode(&x.sig).into_string(), x.n, x.w, x.tip, x.path.as_str(), x.slot)).collect::<Vec<_>>(),
        g.iter().enumerate().map(|(i, r)| (r["sig"].as_str().unwrap().to_string(), a[i]["n"].as_u64().unwrap() as u32 + N_BASE * (i as u32 + 1), 51, 0, "gbx-test", s1)).collect::<Vec<_>>());
    assert!(atts.iter().filter(|x| x.wst != WST && x.w == 51).count() >= 8);
    // the sender did not wait for the first answer's 700 ms
    let t: Vec<u64> = a.iter().map(|r| r["t"].as_u64().unwrap()).collect();
    assert!(t.windows(2).map(|w| w[1] - w[0]).max().unwrap() < 150_000_000 && t[7] - t[0] < 600_000_000);
    // THE ENDPOINT GOT EXACTLY THE RECORDED BYTES, with the token
    let calls = m.wait_calls(gbx::SEND_BUNDLE, 2, 2_500).await;
    let tap = sh.f47.gbx.tap.lock().unwrap().clone().unwrap();
    assert_eq!(calls.iter().map(|c| (c.body.clone(), c.bearer.clone())).collect::<Vec<_>>(), tap.iter().map(|b| (b.clone(), Some("access-1".to_string()))).collect::<Vec<_>>());
    assert_eq!(calls.iter().map(|c| gbx::digest(&c.body)).collect::<Vec<_>>(), g.iter().map(|r| r["req_sha256"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    // ANSWERS OUT OF ORDER: the second bundle's answer comes first; each answer names its own signature and its own bundle id
    let mut ans = Vec::new();
    let t0 = Instant::now();
    while ans.len() < 2 { if let Ok(j) = sh.f47.gbx.ev_rx.try_recv() { if j["ev"] == "gbx_answer" { ans.push(j); } } assert!(t0.elapsed() < Duration::from_secs(4)); tokio::time::sleep(Duration::from_millis(5)).await; }
    assert_eq!(ans.iter().map(|j| (j["sig"].clone(), j["uuid"].as_str().unwrap().to_string(), j["ok"].as_bool())).collect::<Vec<_>>(), vec![(g[1]["sig"].clone(), "uuid-1".to_string(), Some(true)), (g[0]["sig"].clone(), "uuid-0".to_string(), Some(true))]);
    assert!(ans[1]["ms"].as_f64().unwrap() >= 650.0 && ans[0]["ms"].as_f64().unwrap() < 400.0);
    // ---- NO NORMAL LANE EVER GOT A GBX-PRICED TRANSACTION: every transaction handed to the lanes' send function in this run is looked at
    let sent = SEND_TAP.lock().unwrap().clone().unwrap();
    let copies: std::collections::HashSet<String> = g.iter().map(|r| r["sig"].as_str().unwrap().to_string()).collect();
    assert!(sent.len() >= 8);
    for (lane_, raw) in &sent {
        let (tx, _) = arbx::tx::parse_wire(raw).unwrap();
        assert!(lane_ != "gbx-test" && lane_ != "gbx-notoken" && !copies.contains(&bs58::encode(&tx.sig).into_string()), "a copy on the lane {lane_}");
        assert!(tx.cu_price_micro.is_some_and(|p| p <= arbx::sendplan::MAX_PRICE), "a GBX price on the lane {lane_}: {:?}", tx.cu_price_micro);
    }
    for b in &tap { let raw = &gbx::SendBundleRequest::decode(&b[..]).unwrap().bundle.unwrap().packets[0].data; assert!(arbx::tx::parse_wire(raw).unwrap().0.cu_price_micro.is_some_and(|p| p >= 19_999_900)); }
    // ---- NO TOKEN = NO BUNDLE: an Amsterdam slot, whose only lane never logged in (an expired token is the same to the sender: none cached)
    th.recs.clear();
    let k = (skips(&sh, S_AUTH), m.calls(gbx::SEND_BUNDLE).len());
    th.alone(52, 0, s2, true, 3);
    assert!(reqs(&th).is_empty() && skips(&sh, S_AUTH) > k.0 && m.calls(gbx::SEND_BUNDLE).len() == k.1 && m.calls(gbx::AUTH_CHALLENGE).len() == 1, "the sender never logs in by itself");
    // ---- THE CAPS AS THE SENDER SEES THEM: no fill left, or the fee does not fit = no copy
    std::thread::sleep(Duration::from_millis(1_050));
    for (fills_left, room) in [(0u64, 10_000_000u64), (3, 2_199_900)] {
        sh.f47.gbx.fills_left.store(fills_left, Ordering::Relaxed); sh.f47.gbx.fee_room.store(room, Ordering::Relaxed);
        th.recs.clear();
        let k = skips(&sh, S_CAP);
        th.alone(53 + fills_left, 0, s3, true, 3);
        assert!(reqs(&th).is_empty() && skips(&sh, S_CAP) > k);
    }
    // ---- THE CAPS COUNT WHAT IS STILL OUT: with ONE fill left, a second window of the same slots gets no copy while the first one's may still
    // fill; with two left, the second window's fee must fit on top of the first one's
    sh.f47.gbx.fills_left.store(1, Ordering::Relaxed); sh.f47.gbx.fee_room.store(10_000_000, Ordering::Relaxed);
    th.recs.clear();
    th.alone(71, 0, s3, true, 3);
    assert_eq!(reqs(&th).iter().filter(|r| r["sent"] == true).count(), 2, "(two copies of ONE window: one fill at most)");
    th.recs.clear();
    let k = skips(&sh, S_CAP);
    th.alone(72, 0, s3, true, 3);
    assert!(reqs(&th).is_empty() && skips(&sh, S_CAP) > k, "a second window while one fill is left and one copy is out");
    sh.f47.gbx.fills_left.store(2, Ordering::Relaxed); sh.f47.gbx.fee_room.store(4_399_900, Ordering::Relaxed);
    th.recs.clear();
    th.alone(73, 0, s3, true, 3);
    assert!(reqs(&th).is_empty(), "2.2 M out + 2.2 M more do not fit under 4,399,900 (a copy pays its fee less a few lamports)");
    std::thread::sleep(Duration::from_millis(1_050));
    sh.f47.gbx.fee_room.store(4_400_000, Ordering::Relaxed);
    th.recs.clear();
    th.alone(74, 0, s3, true, 3);
    assert_eq!(reqs(&th).iter().filter(|r| r["sent"] == true).count(), 2);
    // ---- back at log by the key: built, recorded, not sent
    keys(&mut th.p, r#"{"gbx": "log", "gbx_fee": 2200000}"#);
    th.recs.clear();
    let n = m.calls(gbx::SEND_BUNDLE).len();
    th.alone(57, 0, s4, true, 3);
    assert!(reqs(&th).pop().is_some_and(|r| r["sent"] == false && r["why_not_sent"] == "log") && m.calls(gbx::SEND_BUNDLE).len() == n);
    *SEND_TAP.lock().unwrap() = None;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = th.arx.try_iter().count();
    th.end();
    let _ = std::fs::remove_dir_all(&d);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_a_dead_endpoint_costs_nothing() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 9_800_000;
    book(Z);
    let d = dir("dead");
    // the endpoint takes the login and then goes away: every bundle ends as "no answer"; the sender keeps its pace and nothing is booked
    let down = Arc::new(AtomicBool::new(false));
    let d2 = down.clone();
    let m = mock::start(handler(move |_| if d2.load(Ordering::Relaxed) { Reply::err(14, "gone").after(Duration::from_millis(300)) } else { Reply::err(8, "5 rps") })).await;
    let mut c = cfg_of(&[]);
    c.dry = false;
    let mut th = Th::new(c, [None; 3]).await;
    let sh = th.sh();
    let l = lane("gbx-test", &m.url, "fra", 5, 0xC9);
    assert!(l.gbx.login(false).await.is_ok());
    assert!(sh.f47.gbx.lanes.set(vec![l]).is_ok());
    th.p.bh90.gbx.helpers = true;
    th.p.bh90.gbx.caps_path = Some(d.join("run.gbxcaps").display().to_string());
    list(&sh, Z, &[(at(Z, 2, 10), "fra"), (at(Z, 2, 20), "fra")], unix_ms(), None);
    keys(&mut th.p, r#"{"gbx": "log"}"#);
    keys(&mut th.p, &format!("{{\"gbx\": \"live\", {MONEY}}}"));
    let wait = |sh: &Arc<Shared>| { let t0 = Instant::now(); loop { if let Ok(j) = sh.f47.gbx.ev_rx.try_recv() { if j["ev"] == "gbx_answer" { return j; } } assert!(t0.elapsed() < Duration::from_secs(4)); std::thread::sleep(Duration::from_millis(5)); } };
    // over the rate at the endpoint: refused, said in the answer's record
    th.alone(61, 0, at(Z, 2, 10), true, 4);
    let j = wait(&sh);
    assert_eq!((j["ok"].as_bool(), j["code"].as_str()), (Some(false), Some("rate_limited")));
    assert_eq!(m.calls(gbx::SEND_BUNDLE).len(), 1, "a refused bundle is not sent again");
    // the endpoint gone: no answer; the tries of the window kept their pace
    down.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(1_050));
    th.recs.clear();
    let a = th.alone(62, 0, at(Z, 2, 20), true, 8);
    let t: Vec<u64> = a.iter().map(|r| r["t"].as_u64().unwrap()).collect();
    assert!(t.windows(2).map(|w| w[1] - w[0]).max().unwrap() < 150_000_000);
    let j = wait(&sh);
    assert_eq!((j["ok"].as_bool(), j["code"].as_str()), (Some(false), Some("no_answer")));
    assert_eq!(m.calls(gbx::SEND_BUNDLE).len(), 2, "a bundle without an answer is not sent again");
    th.p.gbx_tick();
    assert_eq!((th.p.bh90.gbx.answers, sh.f47.gbx.mode.load(Ordering::Relaxed)), ((0, 0), 2), "(the two answers were taken by the test itself; live goes on: a refused bundle is no alarm)");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = th.arx.try_iter().count();
    th.end();
    let _ = std::fs::remove_dir_all(&d);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_an_expired_token_sends_nothing() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 9_850_000;
    book(Z);
    let d = dir("expired");
    // the endpoint's FIRST token lives 6 s (usable for 1 s: 5 s of life are kept back), its second 600 s
    let logins = Arc::new(AtomicU32::new(0));
    let l2 = logins.clone();
    let m = mock::start(Arc::new(move |s: &Seen| {
        use arbx::send::jito;
        match s.path.as_str() {
            gbx::AUTH_CHALLENGE => Reply::ok(jito::GenerateAuthChallengeResponse { challenge: "c-1".into() }.encode_to_vec()),
            gbx::AUTH_TOKENS => {
                let k = l2.fetch_add(1, Ordering::Relaxed) + 1;
                let exp = Some(jito::Timestamp { seconds: (arbx::feeds::clock::now_ns() / 1_000_000_000) as i64 + if k == 1 { 6 } else { 600 }, nanos: 0 });
                Reply::ok(jito::GenerateAuthTokensResponse { access_token: Some(jito::Token { value: format!("access-{k}"), expires_at_utc: exp.clone() }), refresh_token: Some(jito::Token { value: "r".into(), expires_at_utc: exp }) }.encode_to_vec())
            }
            gbx::SEND_BUNDLE => Reply::ok(jito::SendBundleResponse { uuid: "u".into() }.encode_to_vec()),
            _ => Reply::err(12, "unimplemented"),
        }
    })).await;
    let mut c = cfg_of(&[]);
    c.dry = false;
    let mut th = Th::new(c, [None; 3]).await;
    let sh = th.sh();
    let l = lane("gbx-test", &m.url, "fra", 5, 0xCA);
    let cl = l.gbx.clone();
    assert!(cl.login(false).await.is_ok());
    assert!(sh.f47.gbx.lanes.set(vec![l]).is_ok());
    th.p.bh90.gbx.helpers = true;                                              // (no keeper in this test: the test logs in again itself)
    th.p.bh90.gbx.caps_path = Some(d.join("run.gbxcaps").display().to_string());
    list(&sh, Z, &[(at(Z, 2, 10), "fra"), (at(Z, 2, 20), "fra"), (at(Z, 2, 30), "fra")], unix_ms(), None);
    keys(&mut th.p, r#"{"gbx": "log"}"#);
    keys(&mut th.p, &format!("{{\"gbx\": \"live\", {MONEY}}}"));
    // fresh: the copy goes out with the first token
    th.alone(81, 0, at(Z, 2, 10), true, 3);
    assert!(reqs(&th).iter().any(|r| r["sent"] == true));
    assert_eq!(m.wait_calls(gbx::SEND_BUNDLE, 1, 2_000).await.iter().map(|c| c.bearer.clone()).collect::<Vec<_>>(), vec![Some("access-1".to_string())]);
    // 1.3 s later the token has under 5 s to live: to the sender it is expired. NO COPY IS BUILT FOR SENDING, nothing reaches the endpoint,
    // the sender itself never logs in; the tries of the window go on as always
    std::thread::sleep(Duration::from_millis(1_300));
    th.recs.clear();
    let k = skips(&sh, S_AUTH);
    let a = th.alone(82, 0, at(Z, 2, 20), true, 4);
    assert!(a.len() == 4 && reqs(&th).is_empty() && skips(&sh, S_AUTH) > k);
    assert_eq!((m.calls(gbx::SEND_BUNDLE).len(), logins.load(Ordering::Relaxed)), (1, 1));
    // the keeper's login (here by hand): the next copy goes out with the new token
    assert!(cl.login(true).await.is_ok());
    th.recs.clear();
    th.alone(83, 0, at(Z, 2, 30), true, 3);
    assert!(reqs(&th).iter().any(|r| r["sent"] == true));
    assert_eq!(m.wait_calls(gbx::SEND_BUNDLE, 2, 2_000).await.last().unwrap().bearer.as_deref(), Some("access-2"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = th.arx.try_iter().count();
    th.end();
    let _ = std::fs::remove_dir_all(&d);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_probe() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("probe");
    let m = mock::start(handler(|s| Reply::ok(arbx::send::jito::SendBundleResponse { uuid: format!("probe-{}", s.body.len()) }.encode_to_vec()))).await;
    let caps = d.join("run.jsonl.gbxcaps").display().to_string();
    // THE CHAIN as the test plays it: (the wallet's balance before, after; which probe is on chain (its slot); the status read works)
    type Chain = Arc<Mutex<(u64, u64, Option<(usize, u64)>, bool)>>;
    let chain: Chain = Arc::new(Mutex::new((4_597_200_000, 4_597_200_000, None, true)));
    let reader = |c: &Chain| -> Arc<dyn Fn(&[[u8; 64]], bool) -> ChainRead + Send + Sync> {
        let c = c.clone();
        Arc::new(move |sigs, end| { let c = c.lock().unwrap(); (Some(if end { c.1 } else { c.0 }), (end && c.3).then(|| (0..sigs.len()).map(|i| c.2.filter(|x| x.0 == i).map(|x| (x.1, false))).collect())) })
    };
    let prep = |p: &mut PsLive, c: &Chain, watch_ms: u64| { p.bh90.gbx.probe.guard = Some(GuardEnc { disc: 15, op: 5, acct: false }); p.bh90.gbx.probe.watch = Some(Duration::from_millis(watch_ms)); p.bh90.gbx.probe.reader = Some(reader(c)); };
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0xD7)], &caps);
    let key = p.key.clone();
    prep(&mut p, &chain, 300);
    let run = |p: &mut PsLive, orx: &crossbeam_channel::Receiver<pslive::Out>, until: &str| -> (Vec<serde_json::Value>, Vec<String>) {
        let (mut r, mut l) = (Vec::new(), Vec::new());
        let t0 = Instant::now();
        loop {
            p.gbx_tick();
            let (a, b) = out(orx); r.extend(a); l.extend(b);
            if r.iter().any(|x| x["ev"] == until) { return (r, l); }
            assert!(t0.elapsed() < Duration::from_secs(6), "no {until}: {l:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // what a probe needs, one after the other: a running log, a fresh blockhash, a fresh connected list
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("\"probe\" is REFUSED (HELD")), "{l:?}");
    keys(&mut p, r#"{"gbx": "log"}"#);
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (_, l) = out(&orx);
    assert!(l.iter().any(|x| x.contains("no fresh blockhash")), "{l:?}");
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (_, l) = out(&orx);
    assert!(l.iter().any(|x| x.contains("no fresh connected list")) && m.seen.lock().unwrap().is_empty(), "{l:?}");
    // ---- THE PROBE: 2 bundles, each for the next connected slot (Frankfurt), each a transaction that cannot buy
    const Z: u64 = 9_900_000;
    p.sh.slot.store(Z, Ordering::Relaxed);
    list(&p.sh, Z, &[(Z + 2, "fra"), (Z + 3, "fra")], unix_ms(), None);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe", "gbx_probe_n": 2}"#);
    assert!(p.bh90.gbx.eff == Mode::Probe && p.bh90.gbx.probe.on && mode(&p) == 1, "the sender's switch stays at log during a probe");
    let (r, l) = run(&mut p, &orx, "gbx_probe_result");
    let lg = r.iter().find(|x| x["ev"] == "gbx_probe_login").unwrap();
    assert_eq!((lg["ok"].as_bool(), lg["how"].as_str(), lg["token_left_s"].as_i64().is_some_and(|s| s > 500), lg["lane"].as_str(), lg["balance_before"].as_u64()), (Some(true), Some("challenge"), true, Some("gbx-test"), Some(4_597_200_000)));
    let pr: Vec<&serde_json::Value> = r.iter().filter(|x| x["ev"] == "gbx_probe").collect();
    assert_eq!(pr.iter().map(|x| (x["ok"].as_bool(), x["slot"].as_u64(), x["region"].as_str(), x["uuid"].as_str().is_some_and(|u| u.starts_with("probe-")), x["ms"].as_f64().is_some())).collect::<Vec<_>>(), vec![(Some(true), Some(Z + 2), Some("fra"), true, true); 2]);
    let res = r.iter().find(|x| x["ev"] == "gbx_probe_result").unwrap();
    assert_eq!((res["verdict"].as_str(), res["n"].as_u64(), res["accepted"].as_u64(), res["on_chain"].as_u64(), res["chain_read"].as_bool(), res["balance_before"].as_u64(), res["balance_after"].as_u64(), res["balance_delta"].as_i64()),
        (Some("pass"), Some(2), Some(2), Some(0), Some(true), Some(4_597_200_000), Some(4_597_200_000), Some(0)));
    assert!(res["status"].as_array().is_some_and(|a| a.len() == 2 && a.iter().all(|x| x["slot"].is_null() && x["sig"].is_string())));
    assert!(l.iter().any(|x| x.contains("PROBE login at 127.0.0.1: OK (challenge")) && l.iter().any(|x| x.contains("PROBE 2 of 2: accepted for slot"))
        && l.iter().any(|x| x.contains("PROBE RESULT: pass | 2 of 2 bundle(s) accepted | the chain knows none of the 2 signature(s)") && x.contains("4.597200000 -> 4.597200000")), "{l:?}");
    assert_eq!((p.bh90.gbx.eff, p.bh90.gbx.held, mode(&p), gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap().probes), (Mode::Log, true, 1, 2));
    // EXACTLY TWO BUNDLES REACHED THE ENDPOINT, AND NEITHER CAN BUY: compute budget + the deadline guard and nothing else; no pump program,
    // no token program, no transfer among its accounts; GBX's smallest fee; its own slot; signed by our wallet; two different transactions
    let calls = m.calls(gbx::SEND_BUNDLE);
    assert_eq!(calls.len(), 2);
    let mut sigs = Vec::new();
    for (i, c) in calls.iter().enumerate() {
        let b = gbx::SendBundleRequest::decode(&c.body[..]).unwrap().bundle.unwrap();
        assert_eq!((b.packets.len(), b.slot, b.target_accounts.len(), b.dropping_indices.len(), c.bearer.as_deref()), (1, Some(Z + 2), 0, 0, Some("access-1")));
        let raw = &b.packets[0].data;
        assert!(key.verifying_key().verify_strict(&raw[65..], &ed25519_dalek::Signature::from_slice(&raw[1..65]).unwrap()).is_ok());
        let (tx, _) = arbx::tx::parse_wire(raw).unwrap();
        assert_eq!((tx.ixs.len(), tx.cu_price_micro, tx.keys.len() <= 4), (3, Some(gbx::min_price(100_000 + i as u32)), true), "{:?}", tx.keys.len());
        assert!(tx.ixs.iter().filter(|x| tx.keys[x.program as usize] == arbx::tx::COMPUTE_BUDGET).count() == 2 && tx.keys[tx.ixs[2].program as usize] == *arbx::presend_lean::LIGHTHOUSE);
        for bad in [*arbx::snipe::PUMP, *arbx::pda::TOKEN_2022, *arbx::pda::TOKEN_PROGRAM, *arbx::pda::ATA_PROGRAM] { assert!(!tx.keys.contains(&bad), "a probe names a program that can move something"); }
        assert!(!tx.ixs.iter().any(|x| tx.keys[x.program as usize] == [0u8; 32]), "a transfer in a probe");
        sigs.push(tx.sig);
    }
    assert_ne!(sigs[0], sigs[1]);
    assert_eq!((m.calls(gbx::AUTH_CHALLENGE).len(), m.calls(gbx::AUTH_TOKENS).len()), (1, 1));
    // ---- held after a probe; from log again: 5 more would be 7: refused (5 a run)
    keys(&mut p, r#"{"gbx": "probe", "gbx_probe_n": 2}"#);
    assert!(!p.bh90.gbx.probe.on && mode(&p) == 1);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe", "gbx_probe_n": 5}"#);
    let (_, l) = out(&orx);
    assert!(l.iter().any(|x| x.contains("this run has sent 2 probes: at most 5 a run")) && m.calls(gbx::SEND_BUNDLE).len() == 2, "{l:?}");
    // ---- A PROBE THE CHAIN HAS (a failing bundle was not dropped): verdict LANDED, the alarm; the balance fell by its fee. The feed showing
    // it (if the feed carries it) is recorded too
    keys(&mut p, r#"{"gbx": "log"}"#);
    list(&p.sh, Z, &[(Z + 2, "fra")], unix_ms(), None);
    *chain.lock().unwrap() = (4_597_200_000, 4_597_190_000, Some((1, Z + 2)), true);
    keys(&mut p, r#"{"gbx": "probe", "gbx_probe_n": 3}"#);
    let t0 = Instant::now();
    while m.calls(gbx::SEND_BUNDLE).len() < 5 { p.gbx_tick(); assert!(t0.elapsed() < Duration::from_secs(5)); std::thread::sleep(Duration::from_millis(5)); }
    let s = p.bh90.gbx.probe.sigs[1].0;
    failed(&mut p, s, Z + 2, 10_000);
    let (r, l) = run(&mut p, &orx, "gbx_probe_result");
    let res = r.iter().find(|x| x["ev"] == "gbx_probe_result").unwrap();
    assert_eq!((res["verdict"].as_str(), res["on_chain"].as_u64(), res["seen_by_feed"].as_u64(), res["accepted"].as_u64(), res["balance_delta"].as_i64(), res["status"][1]["slot"].as_u64(), res["status"][1]["succeeded"].as_bool(), res["status"][0]["slot"].as_u64()),
        (Some("LANDED"), Some(1), Some(1), Some(3), Some(-10_000), Some(Z + 2), Some(false), None));
    assert!(r.iter().any(|x| x["ev"] == "gbx_probe_seen" && x["executed"] == false && x["tx_fee"] == 10_000) && l.iter().any(|x| x.contains("PROBE SEEN IN A BLOCK")) && l.iter().any(|x| x.contains("PROBE RESULT: LANDED") && x.contains("the chain HAS 1 of them")), "{l:?}");
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (_, l) = out(&orx);
    assert!(l.iter().any(|x| x.contains("this run has sent 5 probes")) && m.calls(gbx::SEND_BUNDLE).len() == 5, "{l:?}");
    // ---- THE CHAIN CANNOT BE ASKED at the end: the bundle was accepted, the verdict says "unconfirmed" (never "pass")
    let c2: Chain = Arc::new(Mutex::new((1_000_000_000, 1_000_000_000, None, false)));
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test2", &m.url, "fra", 5, 0xD9)], &d.join("c2.gbxcaps").display().to_string());
    prep(&mut p, &c2, 50);
    p.sh.slot.store(Z, Ordering::Relaxed);
    list(&p.sh, Z, &[(Z + 2, "fra")], unix_ms(), None);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (r, l) = run(&mut p, &orx, "gbx_probe_result");
    assert!(r.iter().any(|x| x["ev"] == "gbx_probe_result" && x["verdict"] == "unconfirmed" && x["accepted"] == 1 && x["chain_read"] == false) && l.iter().any(|x| x.contains("the chain could NOT be asked")), "{l:?}");
    assert_eq!(m.calls(gbx::SEND_BUNDLE).len(), 6);
    // ---- STOPPED BY THE KEY: no connected slot is near, the probe waits for one; the key goes to "log": no bundle of it is sent any more
    *chain.lock().unwrap() = (4_597_190_000, 4_597_190_000, None, true);
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test3", &m.url, "fra", 5, 0xDA)], &d.join("c3.gbxcaps").display().to_string());
    prep(&mut p, &chain, 50);
    p.sh.slot.store(Z, Ordering::Relaxed);
    list(&p.sh, Z, &[(Z + 5_000, "fra")], unix_ms(), None);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe", "gbx_probe_n": 3}"#);
    let (_, _) = run(&mut p, &orx, "gbx_probe_login");
    std::thread::sleep(Duration::from_millis(150));
    keys(&mut p, r#"{"gbx": "off"}"#);
    let (r, _) = run(&mut p, &orx, "gbx_probe_result");
    assert_eq!(r.iter().filter(|x| x["ev"] == "gbx_probe" && x["ok"] == false && x["code"] == "stopped").count(), 3);
    assert!(r.iter().any(|x| x["ev"] == "gbx_probe_result" && x["verdict"] == "not_sent" && x["accepted"] == 0));
    assert_eq!((m.calls(gbx::SEND_BUNDLE).len(), p.bh90.gbx.eff, mode(&p), p.bh90.gbx.probe.on), (6, Mode::Off, 0, false), "the key's own mode stays after a stopped probe");
    // ---- A REFUSED LOGIN: recorded with the endpoint's answer; no bundle is sent; verdict not_sent
    let bad = mock::start(Arc::new(|s: &Seen| if s.path == gbx::AUTH_CHALLENGE { Reply::err(7, "pubkey not allowed") } else { Reply::err(12, "") })).await;
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-bad", &bad.url, "fra", 5, 0xD8)], &d.join("bad.gbxcaps").display().to_string());
    prep(&mut p, &chain, 100);
    p.sh.slot.store(Z, Ordering::Relaxed);
    list(&p.sh, Z, &[(Z + 2, "fra")], unix_ms(), None);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (r, l) = run(&mut p, &orx, "gbx_probe_result");
    let lg = r.iter().find(|x| x["ev"] == "gbx_probe_login").unwrap();
    assert!(lg["ok"] == false && lg["err"].as_str().is_some_and(|e| e.contains("PermissionDenied") && e.contains("pubkey not allowed")), "{lg}");
    assert!(r.iter().any(|x| x["ev"] == "gbx_probe" && x["ok"] == false && x["code"] == "no_login") && r.iter().any(|x| x["ev"] == "gbx_probe_result" && x["verdict"] == "not_sent" && x["accepted"] == 0));
    assert!(l.iter().any(|x| x.contains("PROBE login at 127.0.0.1: REFUSED")) && bad.calls(gbx::SEND_BUNDLE).is_empty(), "{l:?}");
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(&d);
}

/// THE EXPENSIVE MISTAKE, READ FROM THE SOURCE. A GBX-priced transaction (a copy) and a probe are each made in ONE function of
/// ps105_gbx.rs; their signed bytes are a local value there, are in no try, no record and no channel, and leave through
/// `send::gbx::Gbx::send` alone, which calls the endpoint once. This test reads the source and fails on any new use of those bytes, any
/// other sender named in that file, and any other place that makes a GBX-priced instruction list or a bundle request
#[test]
fn dip107_gbx_the_copys_bytes_have_one_way_out() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() { let p = e.path(); if p.is_dir() { walk(&p, out); } else if p.extension().is_some_and(|x| x == "rs") { out.push(p); } }
    }
    let mut files = Vec::new();
    walk(&src, &mut files);
    files.sort();
    assert!(files.len() > 100);
    // the code of a file: no comment lines; the test files are out
    let code = |p: &std::path::Path| -> String { std::fs::read_to_string(p).unwrap().lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n") };
    let hits = |needle: &str| -> Vec<(String, usize)> {
        files.iter().filter(|p| { let n = p.file_name().unwrap().to_string_lossy(); !n.ends_with("_tests.rs") && n != "gbx_mock.rs" && n != "tests.rs" })
            .filter_map(|p| { let c = code(p).matches(needle).count(); (c > 0).then(|| (p.strip_prefix(&src).unwrap().display().to_string(), c)) }).collect()
    };
    let (m, lib) = ("bin/snipe_engine/ps105_gbx.rs".to_string(), "send/gbx.rs".to_string());
    // (1) the GBX price is worked out in the library and put on an instruction list by twin_ixs / probe_ixs, each called once, in this module
    assert_eq!(hits("twin_ixs("), vec![(m.clone(), 1), (lib.clone(), 1)]);
    assert_eq!((hits("gbx::probe_ixs("), hits("gbx::probe_ok(")), (vec![(m.clone(), 1)], vec![(m.clone(), 1)]), "(other parts have probes of their own: this is GBX's)");
    assert_eq!((hits("gbx::price_for("), code(&src.join(&lib)).matches("price_for(").count()), (vec![], 2), "(its definition and twin_ixs)");
    // (2) a bundle request is made in two places (the copy, the probe); the endpoint's SendBundle is called from Gbx::send alone
    assert_eq!(hits("gbx::request("), vec![(m.clone(), 2)]);
    assert_eq!((hits("gbx::SEND_BUNDLE"), code(&src.join(&lib)).matches("SEND_BUNDLE").count()), (vec![], 3), "(its definition, the request counter's line, Gbx::send)");
    assert_eq!(hits("gbx::SendBundleRequest"), vec![], "(the engine never makes the message by hand: gbx::request() alone does)");
    // (3) this module names no other sender, and calls Gbx::send twice (the copy, the probe) and a login once (the probe's)
    let c = code(&src.join(&m));
    for bad in ["send_one", "send_one_prepaid", "lat::", ".send(&raw", "send_bundle(", "sendTransaction", "sendBundle", "path.send(", "paths.", ".send_tx(", "json_send_body", "write_req(", "frame(", "RouteP", "retry"] {
        assert!(!c.contains(bad), "ps105_gbx.rs names another sender or a retry: {bad}");
    }
    assert_eq!((c.matches("cl.send(").count(), c.matches(".login(").count()), (2, 1));
    // (its two RPC calls are reads: the probe's balance and signature statuses)
    assert_eq!((c.matches("rpc.call(").count(), c.matches("rpc.call(\"getBalance\"").count(), c.matches("rpc.call(\"getSignatureStatuses\"").count()), (2, 1, 1));
    // (4) every line that touches the signed bytes (`raw`), the request (`req`) or its encoding (`bytes`) is one of these and nothing else
    let ok_raw = ["let raw = match build::compile_v0(sc.user, &ixs, t.bh, t.alts, t.keep) { Ok(m) => build::sign(&m, &sc.key),", "if raw.len() > 1232 {", "sig.copy_from_slice(&raw[1..65]);", "let req = gbx::request(&raw, t.slot,",
        "\"bytes\": raw.len(),", "let raw = build::sign(&m, &self.key);", "txs.push((raw, sig));", "for (i, (raw, sig)) in txs.into_iter().enumerate() {", "let r = cl.send(gbx::request(&raw, slot, &[])).await;",
        "let bytes = gbx::encode(&req);", "let sha = gbx::digest(&bytes);", "v.push(bytes.clone());", "\"req_bytes\": bytes.len(),", "let r = cl.send(req).await;"];
    let word = |l: &str, w: &str| l.match_indices(w).any(|(i, _)| { let b = l.as_bytes(); (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'"')) && b.get(i + w.len()).is_none_or(|x| !(x.is_ascii_alphanumeric() || *x == b'_')) });
    let mut seen = 0;
    for l in c.lines() {
        let mut rest = l.to_string();
        for o in ok_raw { rest = rest.replace(o, ""); }
        for w in ["raw", "req", "bytes"] { assert!(!word(&rest, w), "a new use of the copy's `{w}` in ps105_gbx.rs: {}", l.trim()); }
        if rest != l { seen += 1; }
    }
    assert!(seen >= 9, "{seen}");
    // (5) a try (`Att`) has no field that could hold a transaction's bytes
    let pl = code(&src.join("bin/snipe_engine/pslive.rs"));
    let a = pl.find("pub struct Att {").expect("Att");
    let att = &pl[a..a + pl[a..].find("\n}").unwrap()];
    assert!(!att.contains("Vec<u8>") && !att.contains("raw"), "{att}");
}
