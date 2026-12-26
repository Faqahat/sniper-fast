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
//  * THE REVIEW OF 26 DEC (its own tests, made to assert): a copy that lands FAILED late (2 .. 300 slots after its slot); a fill nobody
//    saw (an orphan) and a fill shown after the sweep; no live after a probe that landed; the caps over slots with what is still out
//    (one window's place a window, one fee a copy, given back by the main loop alone); not beside FLAG SIZE / the record release; a
//    caps file that is gone while the run's journal has GBX records
//  * THE SECOND REVIEW (its own tests, made to assert): the feed silent or skipping ahead = a gap: the chain is asked before anything is
//    given back, and a failed landing it shows is the alarm; one wrong slot far ahead moves nothing; a restart: what was out is paid and
//    known, its failed landing is the alarm; an orphan does not mute the alarm of its copy; the room is lowered before a place is given
//    back; a refused live is held; the main loop waits for no write
// =====================================================================================================================
use super::dip105_gbx_tests::{handler, keys, lane, list, mock, reqs, skips, ONE};
use super::super::ps94_sp1::dip94_sp1_tests::{at, book, cfg_of, Th};
use super::*;
use ed25519_dalek::SigningKey;
use mock::{Reply, Seen};
use prost::Message;
use std::sync::atomic::AtomicU32;

pub(super) const USER: Pk = [0x5A; 32];
pub(super) const MONEY: &str = r#""gbx_fee": 2200000, "gbx_run_fee_cap": 0.005, "gbx_max_fills": 2"#;
pub(super) fn dir(tag: &str) -> std::path::PathBuf { let d = std::env::temp_dir().join(format!("dip107_{tag}_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
/// a main loop of its own with the given lanes and caps file; no helper task
pub(super) fn main_loop(lanes: Vec<Lane>, caps: &str) -> (PsLive, crossbeam_channel::Sender<Att>, crossbeam_channel::Receiver<pslive::Out>) {
    let (mut p, a, orx) = PsLive::for_test(cfg_of(&[]), USER);
    let _ = orx.try_iter().count();
    assert!(p.sh.f47.gbx.lanes.set(lanes).is_ok());
    p.bh90.gbx.helpers = true;
    p.bh90.gbx.caps_path = Some(caps.to_string());
    // (the chain as the tests play it, unless a test sets its own: it knows none of the signatures asked for)
    p.bh90.gbx.probe.reader = Some(Arc::new(|s, _| (Some(0), Some(vec![None; s.len()]))));
    (p, a, orx)
}
/// a copy as the real sender puts it out: among what is out (its window, its fee), its fee noted, registered
pub(super) fn book_copy(p: &mut PsLive, atx: &crossbeam_channel::Sender<Att>, w: u64, m: Pk, sg: [u8; 64], slot: u64, fee: u64) {
    { let mut o = p.sh.f47.gbx.open.lock().unwrap(); *o.wins.entry(w).or_insert(0) += 1; o.fees += fee; o.copies += 1; o.new.insert(sg, (w, fee)); }
    ps43_b::tier_fee_note(&sg, fee + 5_000);
    atx.send(att(w, 1, m, sg, "gbx-test", true, slot)).unwrap();
    p.drain_atts();
}
/// the main loop's passes until the chain has answered for every copy it was asked for
pub(super) fn settle(p: &mut PsLive) {
    let t0 = Instant::now();
    while p.bh90.gbx.copies.values().any(|c| c.ask > 0 && (c.st == C_OUT || c.st == C_DROPPED)) { p.gbx_tick(); assert!(t0.elapsed() < Duration::from_secs(4), "the chain did not answer"); std::thread::sleep(Duration::from_millis(2)); }
}
/// the executed feed walks from `from` to `to` without a gap (a transaction every few slots)
pub(super) fn walk(p: &mut PsLive, from: u64, to: u64) { let mut s = from; while s < to { s = (s + GAP).min(to); exec_at(p, s); } }
/// ... from where the book's feed clock stands
pub(super) fn walk_to(p: &mut PsLive, to: u64) { let from = p.bh90.gbx.exec; walk(p, from, to) }
/// an executed transaction of slot `slot` while the engine's own slot clock stands at `engine`
pub(super) fn exec_at2(p: &mut PsLive, slot: u64, engine: u64) {
    let x = arbx::feeds::ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![], creates: vec![], mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000, t_decoded: slot * 1_000_000, executed: Some(true), tx: arbx::tx::Tx { sig: [0xEF; 64], keys: vec![[0xEF; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    p.on_exec(&a, &x, engine, |_| None, &|_| false, None);
}
pub(super) fn out(orx: &crossbeam_channel::Receiver<pslive::Out>) -> (Vec<serde_json::Value>, Vec<String>) {
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for o in orx.try_iter() { match o { pslive::Out::Rec(v) => r.push(v), pslive::Out::Line(x) => l.push(x) } }
    (r, l)
}
pub(super) fn mode(p: &PsLive) -> u8 { p.sh.f47.gbx.mode.load(Ordering::Relaxed) }
pub(super) fn go_live(p: &mut PsLive) { keys(p, r#"{"gbx": "log"}"#); keys(p, &format!("{{\"gbx\": \"live\", {MONEY}}}")); assert_eq!(mode(p), 2); }
/// what is out and counts against the caps: (copies holding their fee, windows that could still fill, the fees held)
pub(super) fn open(p: &PsLive) -> (u64, usize, u64) { let o = p.sh.f47.gbx.open.lock().unwrap(); (o.copies, o.wins.len(), o.fees) }
pub(super) fn sig(b: u8) -> [u8; 64] { let mut s = [b; 64]; s[1] = 0x07; s }
/// a registered try of window `w`: a GBX copy on `path` (its mark and its own number) or a normal try
pub(super) fn att(w: u64, n: u32, mint: Pk, s: [u8; 64], path: &str, copy: bool, slot: u64) -> Att {
    Att { sp: None, w, n: if copy { n + N_BASE } else { n }, mint, sig: s, tag: pl::PS_TAG | (0xD107 << 32) | s[0] as u64, path: path.into(), client: "JitoLabs".into(), slot, deadline: slot + 1, lim: 1.0, min_out: 1, p_sign: 1.0,
        sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: if copy { None } else { Some(6) } }, tip: if copy { 0 } else { 1_000_000 }, wst: if copy { WST } else { "written" },
        ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }
}
pub(super) fn buy(mint: Pk, s: [u8; 64], slot: u64) -> pl::Trade { pl::Trade { mint, s: slot, i: 7, j: 0, sig: s, user: USER, buy: true, sol: 490_000_000, tok: 10_000_000_000_000, vsol: 40_490_000_000, vtok: 790_000_000_000_000, fbps: 95, cbps: 30, t_rx: slot * 1_000_000 + 7 } }
/// the executed feed shows a transaction of slot `slot` (somebody's, with nothing of ours in it): its own slot clock moves
pub(super) fn exec_at(p: &mut PsLive, slot: u64) {
    let x = arbx::feeds::ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![], creates: vec![], mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000, t_decoded: slot * 1_000_000, executed: Some(true), tx: arbx::tx::Tx { sig: [0xEE; 64], keys: vec![[0xEE; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
    p.on_exec(&a, &x, slot, |_| None, &|_| false, None);
}
pub(super) fn failed(p: &mut PsLive, s: [u8; 64], slot: u64, fee: u64) {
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
    // (2nd review, D) A REFUSED LIVE IS HELD, whatever it was refused for: the same file saved again with what was missing does NOT
    // switch it on by itself. It takes "log", then "live"
    keys(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000}"#);
    assert!(mode(&p) == 1 && p.bh90.gbx.held);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && p.bh90.gbx.held && l.iter().any(|x| x.contains("\"live\" is REFUSED (HELD")), "{l:?}");
    keys(&mut p, r#"{"gbx": "log"}"#);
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
    assert_eq!(gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap(), gbx::Caps { starts: 1, fills: 1, fees: 2_200_000, last: 500, ..Default::default() }, "in the file at once");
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
    // ---- A RESTART OF THE ENGINE IN THE MIDDLE OF THE RUN: the file's counts go on. "live" at the first read is held. The engine before
    // the restart sent its last copy for slot 700 (in the file): what it had out is not known to this one, so live waits until slot 1000
    // is over (HOLD = 300 slots); then, with room: live
    assert_eq!(gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap().last, 700);
    // (a slot far above any other test's clock, so that this one's own clock decides)
    const R: u64 = 40_000_000_000;
    { let mut c = gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap(); c.last = R; c.save(&caps).unwrap(); }
    let (mut p, atx, orx) = main_loop(l1(), &caps);
    let roomy = r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.02, "gbx_max_fills": 9}"#;
    keys(&mut p, roomy);
    assert!(mode(&p) == 1 && p.bh90.gbx.held);
    let (mut r, mut l) = (Vec::new(), Vec::new());
    for now in [R + 1, R + HOLD] {
        p.sh.slot.store(now, Ordering::Relaxed);
        keys(&mut p, r#"{"gbx": "log"}"#);
        keys(&mut p, roomy);
        let (r1, l1) = out(&orx);
        assert!(mode(&p) == 1 && l1.iter().any(|x| x.contains("the engine before this restart sent a copy for slot 40000000000") && x.contains(&format!("live only after slot {}", R + HOLD))), "{now}: {l1:?}");
        r.extend(r1); l.extend(l1);
    }
    // (the file was opened, and said, when live was first asked for from a running log)
    assert!(l.iter().any(|x| x.contains("caps of this run (engine start 2): 2 fills, 0.004400 SOL")) && r.iter().any(|x| x["ev"] == "gbx_caps" && x["start"] == 2 && x["fills"] == 2), "{l:?}");
    p.sh.slot.store(R + HOLD + 1, Ordering::Relaxed);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, roomy);
    let _ = out(&orx);
    assert_eq!((mode(&p), p.sh.f47.gbx.fills_left.load(Ordering::Relaxed), p.sh.f47.gbx.fee_room.load(Ordering::Relaxed)), (2, 7, 15_600_000));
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
    // (review 7) the failed landing's fee is paid: it counts against the run's fee cap like a fill's (3 fills + this one: 4 x 2,200,000)
    let c = gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap();
    assert_eq!((mode(&p), p.bh90.gbx.held, c.failed, c.fills, c.fees, x["fees"].as_u64(), p.sh.f47.gbx.fee_room.load(Ordering::Relaxed)), (1, true, 1, 3, 8_800_000, Some(8_800_000), 11_200_000));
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
    // REGISTERED BEFORE ITS BYTES LEAVE, looked at where it can be seen: the moment a bundle ARRIVES at the endpoint, the endpoint takes
    // every try the sender has registered so far and says whether this bundle's transaction is among them
    type Stash = Arc<Mutex<(Option<crossbeam_channel::Receiver<Att>>, Vec<Att>, Vec<bool>)>>;
    let stash: Stash = Default::default();
    let st2 = stash.clone();
    let m = mock::start(handler(move |s| {
        { let mut g = st2.lock().unwrap();
          let got: Vec<Att> = g.0.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default(); g.1.extend(got);
          let sig = gbx::SendBundleRequest::decode(&s.body[..]).ok().and_then(|r| r.bundle).and_then(|b| b.packets.first().map(|p| p.data[1..65].to_vec()));
          let known = sig.is_some_and(|sg| g.1.iter().any(|a| a.sig[..] == sg[..] && a.wst == WST)); g.2.push(known); }
        let k = n2.fetch_add(1, Ordering::Relaxed); let r = Reply::ok(arbx::send::jito::SendBundleResponse { uuid: format!("uuid-{k}") }.encode_to_vec()); if k == 0 { r.after(Duration::from_millis(700)) } else { r } })).await;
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
    stash.lock().unwrap().0 = Some(th.arx.clone());
    // ---- two copies of one window in a Frankfurt slot
    let a = th.alone(51, 0, s1, true, 8);
    let g = reqs(&th);
    assert_eq!(g.iter().map(|r| (r["mode"].as_str(), r["sent"].as_bool(), r["lane"].as_str(), r.get("why_not_sent").is_none())).collect::<Vec<_>>(), vec![(Some("live"), Some(true), Some("gbx-test"), true); 2], "{g:?}");
    // REGISTERED as tries of the window before their bytes left: their own signature, their own number, no tip, the lane's name
    let calls = m.wait_calls(gbx::SEND_BUNDLE, 2, 2_500).await;
    let atts: Vec<Att> = { let mut g = stash.lock().unwrap(); let mut v = std::mem::take(&mut g.1); v.extend(th.arx.try_iter()); v };
    assert_eq!(stash.lock().unwrap().2, vec![true, true], "each bundle's try was registered when the bundle arrived");
    let x: Vec<&Att> = atts.iter().filter(|x| x.wst == WST).collect();
    assert_eq!(x.iter().map(|x| (bs58::encode(&x.sig).into_string(), x.n, x.w, x.tip, x.path.as_str(), x.slot)).collect::<Vec<_>>(),
        g.iter().enumerate().map(|(i, r)| (r["sig"].as_str().unwrap().to_string(), a[i]["n"].as_u64().unwrap() as u32 + N_BASE * (i as u32 + 1), 51, 0, "gbx-test", s1)).collect::<Vec<_>>());
    assert!(atts.iter().filter(|x| x.wst != WST && x.w == 51).count() >= 8);
    // the sender did not wait for the first answer's 700 ms
    let t: Vec<u64> = a.iter().map(|r| r["t"].as_u64().unwrap()).collect();
    assert!(t.windows(2).map(|w| w[1] - w[0]).max().unwrap() < 150_000_000 && t[7] - t[0] < 600_000_000);
    // EACH COPY'S FEE IS NOTED for the main loop at its signing (what a landing without the feed's own fee is booked at), and each copy
    // is among what is out, with its window and its fee, from before it was registered
    for c in &x { assert_eq!(ps43_b::tier_fail_fee(&c.sig), Some(5_000 + g.iter().find(|r| r["sig"] == bs58::encode(&c.sig).into_string()).unwrap()["fee"].as_u64().unwrap())); }
    let fees51: u64 = g.iter().map(|r| r["fee"].as_u64().unwrap()).sum();
    { let o = sh.f47.gbx.open.lock().unwrap();
      assert_eq!((o.copies, o.wins.get(&51).copied(), o.wins.len(), o.fees, o.new.len(), x.iter().all(|c| o.new.get(&c.sig).is_some_and(|h| h.0 == 51))), (2, Some(2), 1, fees51, 2, true)); }
    // THE ENDPOINT GOT EXACTLY THE RECORDED BYTES, with the token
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
    // ---- THE CAPS AS THE SENDER SEES THEM (window 51's two copies are still out: 4.4 M held, one window that could fill): no fill left
    // beside it, or the fee does not fit on top = no copy
    std::thread::sleep(Duration::from_millis(1_050));
    for (fills_left, room) in [(1u64, 10_000_000u64), (3, fees51 + 2_199_000)] {
        sh.f47.gbx.fills_left.store(fills_left, Ordering::Relaxed); sh.f47.gbx.fee_room.store(room, Ordering::Relaxed);
        th.recs.clear();
        let k = skips(&sh, S_CAP);
        th.alone(53 + fills_left, 0, s3, true, 3);
        assert!(reqs(&th).is_empty() && skips(&sh, S_CAP) > k, "{fills_left} {room}");
    }
    assert_eq!(open(&th.p), (2, 1, fees51), "nothing was put out for a copy that was not made");
    // ---- ONE TRY, ONE SIGNATURE: with the bump taken away on purpose, the second copy of a window in a slot is the first one's bytes
    // again (the tips that tell the normal tries apart are not on a copy): it is NOT made a second time
    sh.f47.gbx.fills_left.store(9, Ordering::Relaxed); sh.f47.gbx.fee_room.store(100_000_000, Ordering::Relaxed);
    sh.f47.gbx.test_bump.store(0, Ordering::Relaxed);
    th.recs.clear();
    let (k, n) = (skips(&sh, S_SAME), m.calls(gbx::SEND_BUNDLE).len());
    th.alone(58, 0, s3, true, 6);
    let g2 = reqs(&th);
    assert_eq!((g2.len(), g2[0]["cu_price"].as_u64(), skips(&sh, S_SAME) > k), (1, Some(20_000_000), true), "{g2:?}");
    assert_eq!(m.wait_calls(gbx::SEND_BUNDLE, n + 1, 2_000).await.len(), n + 1);
    sh.f47.gbx.test_bump.store(u64::MAX, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(1_050));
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
        "\"bytes\": raw.len(),", "let raw = build::sign(&m, &self.key);", "txs.push((raw, sig));", "for (i, (raw, sig)) in txs.into_iter().enumerate() {", "let r = cl.send(gbx::request(&raw, slot, &[]), { let s = sh.clone(); move || s.cur_slot() }).await;",
        "let bytes = gbx::encode(&req);", "let sha = gbx::digest(&bytes);", "v.push(bytes.clone());", "\"req_bytes\": bytes.len(),", "let r = cl.send(req, move || shc.cur_slot()).await;"];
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

/// REVIEW 1 (HIGH): a copy the tries' sweep closed as dropped at its deadline + 3 and that lands FAILED later (it can, for as long as its
/// blockhash lives: a bundle's transaction that got out of its bundle fails at its slot check and pays its fee) must raise the alarm, be
/// booked and stop GBX, however late. GBX's own book knows a copy for HOLD = 300 slots
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_a_copy_that_lands_failed_late() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    for (k, late, by_status) in [(1u8, 2u64, false), (2, 5, false), (3, 6, false), (4, 20, false), (5, 100, false), (6, 299, false), (7, 40, true)] {
        // (a fresh main loop and caps file for each case: nothing of an earlier alarm)
        let d = dir(&format!("late{k}"));
        let caps = d.join("a.gbxcaps").display().to_string();
        let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x11)], &caps);
        go_live(&mut p);
        let (s0, sg, m) = (10_000 * k as u64, sig(0x40 + k), [0x40 + k; 32]);
        exec_at(&mut p, s0 - 1);
        atx.send(att(40 + k as u64, 1, m, sg, "gbx-test", true, s0)).unwrap();
        p.drain_atts();
        ps43_b::tier_fee_note(&sg, psfeeab::fail_fee(110_000, 20_000_000));
        for s in s0..=s0 + late { exec_at(&mut p, s); }
        // (from deadline + 4 on the tries' own book calls it done, and GBX counts it dropped; a blind episode's watchdog would still
        // ask the chain for it: to that watchdog a copy never seen landed is not resolved)
        assert_eq!((p.atts.get(&sg).unwrap().1, p.bh90.gbx.dropped, p.unresolved43(&sg)), (late > 4, (late > 4) as u64, true), "S+{late}");
        let fees0 = p.st.fees;
        let _ = out(&orx);
        if by_status { p.on_msg(PsMsg::Status(Box::new(ps43::StatusRes { req: ps43::StatusReq { sig: sg, w: 40 + k as u64, mint: m, first_ns: arbx::fast::mono_ns(), min_out: 1 }, st: Some((s0 + late, false)), tokens: None, ms: 1.0 })), &|_| false); }
        else { failed(&mut p, sg, s0 + late, 2_205_000); }
        let (r, l) = out(&orx);
        let c = gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap();
        assert_eq!((r.iter().filter(|x| x["ev"] == "gbx_failed").count(), c.failed, c.fees, mode(&p), p.bh90.gbx.held, p.bh90.gbx.dropped), (1, 1, 2_200_000, 1, true, 0), "a copy of slot S landing FAILED in S+{late}: {l:?}");
        assert!(l.iter().any(|x| x.contains("BACK TO LOG, HELD (failed_on_chain") && x.contains("paid 0.002205 SOL")), "S+{late}: {l:?}");
        // the fee is in the run's own books like any failed try's (the feed's landing; a status read has no fee to book: it is in GBX's)
        if !by_status { assert_eq!(p.st.fees - fees0, 2_205_000, "S+{late}"); }
        // delivered a second time: nothing more
        failed(&mut p, sg, s0 + late, 2_205_000);
        assert_eq!((p.bh90.gbx.caps.as_ref().unwrap().failed, p.st.fees - fees0 <= 2_205_000), (1, true));
        // and no live in this run
        keys(&mut p, r#"{"gbx": "log"}"#);
        keys(&mut p, &format!("{{\"gbx\": \"live\", {MONEY}}}"));
        assert_eq!(mode(&p), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
    // PAST HOLD (the blockhash is dead long before): the copy has left the book; nothing of it is held any more
    let d = dir("late9");
    let (mut p, atx, _orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x11)], &d.join("a.gbxcaps").display().to_string());
    go_live(&mut p);
    exec_at(&mut p, 89_999);
    atx.send(att(49, 1, [0x49; 32], sig(0x49), "gbx-test", true, 90_000)).unwrap();
    p.drain_atts();
    walk(&mut p, 89_999, 90_005);
    assert!(p.bh90.gbx.copies.len() == 1 && p.gbx_unlanded(&sig(0x49)) && p.bh90.gbx.dropped == 1 && p.bh90.gbx.gaps == 0);
    // at 300 slots it is still there; one slot later THE CHAIN IS ASKED for it (always, gap or no gap); the chain does not know it:
    // only then does it leave the book
    walk_to(&mut p, 90_000 + HOLD);
    assert!(p.bh90.gbx.copies.len() == 1 && !p.bh90.gbx.copies[&sig(0x49)].fin);
    exec_at(&mut p, 90_001 + HOLD);
    assert!(p.bh90.gbx.copies.len() == 1 && p.bh90.gbx.copies[&sig(0x49)].fin && p.bh90.gbx.copies[&sig(0x49)].ask > 0 && p.bh90.gbx.gaps == 0);
    settle(&mut p);
    exec_at(&mut p, 90_002 + HOLD);
    assert!(p.bh90.gbx.copies.is_empty() && !p.gbx_unlanded(&sig(0x49)) && p.bh90.gbx.asks.0 >= 1 && p.bh90.gbx.gaps == 0);
    // ---- A FEED THAT HIDES A FAILED LANDING WITHOUT ANY GAP: the feed never stops and never shows it. The copy's 300 slots pass; its
    // fee is NOT given back on the feed's silence: the chain is asked, says it landed FAILED: the alarm, the fee paid and counted
    let caps = d.join("b.gbxcaps").display().to_string();
    let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x11)], &caps);
    p.bh90.gbx.probe.reader = Some(Arc::new(|s, _| (Some(0), Some(s.iter().map(|x| (x[0] == 0x4A).then_some((95_040u64, false))).collect()))));
    go_live(&mut p);
    exec_at(&mut p, 94_999);
    book_copy(&mut p, &atx, 50, [0x4A; 32], sig(0x4A), 95_000, 2_200_000);
    walk_to(&mut p, 95_000 + HOLD);
    assert_eq!((open(&p), mode(&p), p.bh90.gbx.gaps, p.bh90.gbx.asks.0), ((1, 0, 2_200_000), 2, 0, 0), "300 slots of a feed without a gap: its fee is still held");
    let fees0 = p.st.fees;
    exec_at(&mut p, 95_001 + HOLD);
    let t0 = Instant::now();
    while mode(&p) == 2 { p.gbx_tick(); assert!(t0.elapsed() < Duration::from_secs(4)); std::thread::sleep(Duration::from_millis(2)); }
    let (r, l) = out(&orx);
    let c = gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap();
    assert!(r.iter().any(|x| x["ev"] == "gbx_failed" && x["res"] == "chain_read" && x["slot"] == 95_040) && l.iter().any(|x| x.contains("BACK TO LOG, HELD (failed_on_chain")), "{l:?}");
    assert_eq!((c.failed, c.fees, p.st.fees - fees0, p.bh90.gbx.gaps, open(&p)), (1, 2_200_000, 2_205_000, 0, (0, 0, 0)));
    let _ = std::fs::remove_dir_all(&d);
}

/// REVIEW 3: a GBX fill the feed never showed, found by the window's token read (an orphan), and a fill the feed shows after the tries'
/// sweep, are counted in "gbx_max_fills" and the fee cap
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_a_fill_nobody_saw_is_counted() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("orph");
    let caps = d.join("a.gbxcaps").display().to_string();
    let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x12)], &caps);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.02, "gbx_max_fills": 3}"#);
    assert_eq!(mode(&p), 2);
    // ---- AN ORPHAN: window 50's copy was swept as dropped; a token read then finds our account full with no position: its buy is not
    // known, a GBX copy of that window could have been it: COUNTED as a GBX fill at that copy's fee
    let (m0, s0) = ([0x50u8; 32], 2_000u64);
    atx.send(att(50, 1, m0, sig(0x50), "gbx-test", true, s0)).unwrap();
    ps43_b::tier_fee_note(&sig(0x50), psfeeab::fail_fee(110_000, 20_000_000));
    p.drain_atts();
    p.tick(s0 + 6, None);
    assert_eq!(p.bh90.gbx.dropped, 1);
    p.on_msg(PsMsg::Read(m0, Why::Window(50), s0 + 1, 1, crate::Tok::Amount(10_000_000_000_000, s0 + 6)), &|_| false);
    let (r, l) = out(&orx);
    assert!(r.iter().any(|x| x["ev"] == "presend_live_orphan" && x.get("dust").is_none()), "{r:?}");
    let g = r.iter().find(|x| x["ev"] == "gbx_fill").unwrap_or_else(|| panic!("{r:?}"));
    assert_eq!((g["assumed"].as_bool(), g["from"].as_str(), g["fee"].as_u64(), g["fills"].as_u64(), g["w"].as_u64()), (Some(true), Some("orphan"), Some(2_200_000), Some(1), Some(50)));
    let c = gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap();
    // (the copy itself stays what it was, never seen landed: a landing of it that comes later is still handled)
    assert_eq!((c.fills, c.fees, p.bh90.gbx.dropped, p.gbx_unlanded(&sig(0x50)), p.sh.f47.gbx.fills_left.load(Ordering::Relaxed), mode(&p)), (1, 2_200_000, 1, true, 2, 2), "{l:?}");
    // the feed shows that very fill later: the same fill, not a second one
    p.fill(&buy(m0, sig(0x50), s0), 2_205_000, false);
    assert_eq!((p.bh90.gbx.caps.as_ref().unwrap().fills, p.bh90.gbx.caps.as_ref().unwrap().fees, p.bh90.gbx.dropped, p.gbx_unlanded(&sig(0x50))), (1, 2_200_000, 0, false));
    let (r, _) = out(&orx);
    assert!(r.iter().any(|x| x["ev"] == "gbx_fill" && x["fills"] == 1 && x["fees"] == 2_200_000 && x.get("assumed").is_none()), "its record says the run's count as it stands: {r:?}");
    p.pos.clear();
    // an orphan of a window that had NO copy is not GBX's; dust (someone else's tokens) is nobody's fill
    atx.send(att(51, 1, [0x51; 32], sig(0x51), "flashblock-ps", false, 2_100)).unwrap();
    p.drain_atts();
    p.tick(2_106, None);
    p.on_msg(PsMsg::Read([0x51; 32], Why::Window(51), 2_101, 1, crate::Tok::Amount(10_000_000_000_000, 2_106)), &|_| false);
    atx.send(att(52, 1, [0x52; 32], sig(0x52), "gbx-test", true, 2_200)).unwrap();
    p.drain_atts();
    p.tick(2_206, None);
    p.on_msg(PsMsg::Read([0x52; 32], Why::Window(52), 2_201, 1, crate::Tok::Amount(1_000, 2_206)), &|_| false);
    let (r, _) = out(&orx);
    assert!(r.iter().filter(|x| x["ev"] == "presend_live_orphan").count() == 2 && r.iter().any(|x| x["dust"] == true) && !r.iter().any(|x| x["ev"] == "gbx_fill"), "{r:?}");
    assert_eq!(p.bh90.gbx.caps.as_ref().unwrap().fills, 1);
    p.pos.clear();
    // ---- A FILL SHOWN AFTER THE SWEEP (the feed was late): the tries' own book called the copy done; GBX counts the fill all the same
    let m3 = [0x5A; 32];
    atx.send(att(60, 1, m3, sig(0x5A), "gbx-test", true, 3_000)).unwrap();
    p.drain_atts();
    p.tick(3_006, None);
    assert_eq!((p.atts.get(&sig(0x5A)).unwrap().1, p.bh90.gbx.dropped), (true, 2));
    p.fill(&buy(m3, sig(0x5A), 3_000), 2_205_000, false);
    let (r, _) = out(&orx);
    assert!(r.iter().any(|x| x["ev"] == "gbx_fill" && x["fills"] == 2 && x.get("assumed").is_none()) && r.iter().any(|x| x["ev"] == "presend_live_fill" && x["gbx"]["n"] == 2), "{r:?}");
    assert_eq!((p.pos.len(), p.bh90.gbx.caps.as_ref().unwrap().fills, p.bh90.gbx.caps.as_ref().unwrap().fees, p.bh90.gbx.dropped, mode(&p)), (1, 2, 4_400_000, 1, 2));
    p.pos.clear();
    // ---- the third (an orphan again) reaches "gbx_max_fills": 3: back to log, held
    atx.send(att(61, 1, [0x61; 32], sig(0x61), "gbx-test", true, 3_100)).unwrap();
    p.drain_atts();
    p.tick(3_106, None);
    p.on_msg(PsMsg::Read([0x61; 32], Why::Window(61), 3_101, 1, crate::Tok::Amount(10_000_000_000_000, 3_106)), &|_| false);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && p.bh90.gbx.held && l.iter().any(|x| x.contains("BACK TO LOG, HELD (gbx_max_fills: 3 fills of 3)")), "{l:?}");
    let _ = std::fs::remove_dir_all(&d);
}

/// REVIEW 2, 9, 11, 12: no live after a probe that LANDED (also after a restart); no probe while a position is open; GBX live not
/// beside FLAG SIZE live or the record release live; a caps file that is gone while the run's journal has GBX records
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_what_live_and_probe_are_refused_for() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("refused");
    let caps = d.join("a.gbxcaps").display().to_string();
    let m = mock::start(handler(|_| Reply::ok(arbx::send::jito::SendBundleResponse { uuid: "u".into() }.encode_to_vec()))).await;
    let live = format!("{{\"gbx\": \"live\", {MONEY}}}");
    let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0x13)], &caps);
    p.bh90.gbx.probe.guard = Some(GuardEnc { disc: 15, op: 5, acct: false });
    p.bh90.gbx.probe.watch = Some(Duration::from_millis(50));
    // (the chain HAS the probe's signature)
    p.bh90.gbx.probe.reader = Some(Arc::new(|s, end| (Some(1), end.then(|| s.iter().map(|_| Some((9_900_002u64, false))).collect()))));
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    p.sh.slot.store(9_900_000, Ordering::Relaxed);
    list(&p.sh, 9_900_000, &[(9_900_002, "fra")], unix_ms(), None);
    // ---- NO PROBE WHILE A POSITION IS OPEN
    atx.send(att(70, 1, [0x70; 32], sig(0x70), "flashblock-ps", false, 9_900_000)).unwrap();
    p.drain_atts();
    p.fill(&buy([0x70; 32], sig(0x70), 9_900_000), 5_110, false);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && !p.bh90.gbx.probe.on && m.seen.lock().unwrap().is_empty() && l.iter().any(|x| x.contains("\"probe\" is REFUSED (1 position(s) are open")), "{l:?}");
    p.pos.clear();
    // ---- A PROBE THAT LANDED: counted as a failed landing in the caps file: no live afterwards, also after a restart
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let t0 = Instant::now();
    let mut verdict = String::new();
    while verdict.is_empty() { p.gbx_tick(); let (r, _) = out(&orx); if let Some(x) = r.iter().find(|x| x["ev"] == "gbx_probe_result") { verdict = x["verdict"].as_str().unwrap().to_string(); } assert!(t0.elapsed() < Duration::from_secs(6)); std::thread::sleep(Duration::from_millis(5)); }
    assert_eq!((verdict.as_str(), gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap().failed), ("LANDED", 1));
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("seen FAILED on chain in this run: no live in this run")), "{l:?}");
    drop(p);
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0x13)], &caps);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("no live in this run")), "{l:?}");
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    // ---- NOT BESIDE "flag_size" LIVE OR "rec_release" LIVE (their caps go by a try's number: a copy's fill would not be counted there):
    // refused aloud; and when one of them goes live under a running GBX live: back to log at once
    use super::super::ps55_mh1::M3;
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0x13)], &d.join("b.gbxcaps").display().to_string());
    p.bh90.fs98.k.mode = M3::Live;
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && l.iter().any(|x| x.contains("\"live\" is REFUSED (\"flag_size\" is asked live")), "{l:?}");
    p.bh90.fs98.k.mode = M3::Log;
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    assert_eq!(mode(&p), 2);
    p.bh90.rec.k.rel = M3::Live;
    p.gbx_tick();
    let (r, l) = out(&orx);
    assert!(mode(&p) == 1 && p.bh90.gbx.held && l.iter().any(|x| x.contains("BACK TO LOG, HELD (beside: \"rec_release\" is asked live")) && r.iter().any(|x| x["ev"] == "gbx_budget" && x["why"] == "beside"), "{l:?}");
    // ---- THE CAPS FILE IS GONE WHILE THE RUN'S JOURNAL HAS GBX RECORDS: the counts must not start from zero: no live, no probe
    let j = d.join("run.jsonl").display().to_string();
    let c3 = format!("{j}.gbxcaps");
    std::fs::write(&j, "{\"ev\":\"run_start\",\"t\":1}\n{\"ev\":\"gbx_request\",\"sent\":false,\"t\":2}\n").unwrap();
    let (mut p, _atx, _orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0x13)], &c3);
    p.bh90.gbx.journal = Some(j.clone());
    // (a journal without a caps record, and no file: the run's first use: the file is made)
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    assert!(mode(&p) == 2 && std::path::Path::new(&c3).exists());
    drop(p);
    // (the same run goes on: the journal has the record of that opening; then the file is deleted)
    std::fs::write(&j, "{\"ev\":\"run_start\",\"t\":1}\n{\"ev\":\"gbx_caps\",\"fills\":2,\"path\":\"x\",\"start\":1,\"t\":3}\n{\"ev\":\"gbx_fill\",\"t\":4}\n").unwrap();
    std::fs::remove_file(&c3).unwrap();
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0x13)], &c3);
    p.bh90.gbx.journal = Some(j.clone());
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, &live);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && !std::path::Path::new(&c3).exists() && l.iter().any(|x| x.contains("its caps file is GONE") && x.contains("would start from zero")), "{l:?}");
    p.bh90.gbx.probe.guard = Some(GuardEnc { disc: 15, op: 5, acct: false });
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    p.sh.slot.store(9_900_000, Ordering::Relaxed);
    list(&p.sh, 9_900_000, &[(9_900_002, "fra")], unix_ms(), None);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let (_, l) = out(&orx);
    assert!(mode(&p) == 1 && !p.bh90.gbx.probe.on && l.iter().any(|x| x.contains("its caps file is GONE")), "{l:?}");
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(&d);
}

/// REVIEW 6, 7: THE CAPS WITH WHAT IS STILL OUT, over slots. One fill allowed, none booked: window A's copy is out, so no other window
/// gets one, in the same slot or 4, 8, 9, 18, 27 slots on, until THE MAIN LOOP has seen A's deadline + 3 pass on the feed's slot clock (a
/// late feed gives nothing back). And every copy holds ITS OWN fee against the fee cap until it is HOLD slots old
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_caps_count_what_is_out() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 9_600_000;
    book(Z);
    let d = dir("capsout");
    let m = mock::start(handler(|_| Reply::ok(arbx::send::jito::SendBundleResponse { uuid: "u".into() }.encode_to_vec()))).await;
    let mut c = cfg_of(&[]);
    c.dry = false;
    let mut th = Th::new(c, [None; 3]).await;
    let sh = th.sh();
    let l = lane("gbx-test", &m.url, "fra", 50, 0x15);
    assert!(l.gbx.login(false).await.is_ok());
    assert!(sh.f47.gbx.lanes.set(vec![l]).is_ok());
    th.p.bh90.gbx.helpers = true;
    th.p.bh90.gbx.caps_path = Some(d.join("run.gbxcaps").display().to_string());
    th.p.bh90.gbx.probe.reader = Some(Arc::new(|s, _| (Some(0), Some(vec![None; s.len()]))));
    let s0 = at(Z, 2, 10);
    // (the executed feed stands at the slot before the first copy's)
    exec_at(&mut th.p, s0 - 1);
    let all: Vec<(u64, &str)> = (0..80).map(|i| (s0 + i, "fra")).collect();
    list(&sh, Z, &all, unix_ms(), None);
    keys(&mut th.p, r#"{"gbx": "log"}"#);
    keys(&mut th.p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.01, "gbx_max_fills": 1}"#);
    // one window in one slot -> how many copies were sent; the main loop's part played by hand: it registers what the sender registered
    let go = |th: &mut Th, w: u64, ds: u64| -> usize {
        th.recs.clear();
        th.alone(w, 0, s0 + ds, true, 2);
        let n = reqs(th).iter().filter(|r| r["sent"] == true).count();
        let got: Vec<Att> = th.arx.try_iter().filter(|a| a.wst == WST).collect();
        for a in &got { th.p.gbx_reg(a); }
        n
    };
    // ---- ONE FILL LEFT: window 91's copy is out; no other window gets one, however many slots later, while the main loop has not closed it
    assert_eq!(go(&mut th, 91, 0), 1);
    let fee = th.p.bh90.gbx.copies.values().next().unwrap().prio;
    assert_eq!((open(&th.p), (2_199_990..=2_200_000).contains(&fee)), ((1, 1, fee), true));
    let k = skips(&sh, S_CAP);
    assert_eq!([(92u64, 0u64), (93, 4), (94, 8), (95, 9), (96, 18), (97, 27)].map(|(w, ds)| go(&mut th, w, ds)), [0; 6], "the feed's clock has not moved: nothing is given back");
    assert!(skips(&sh, S_CAP) >= k + 6);
    // THE CLOCK THAT GIVES BACK is the executed feed's own newest slot. The engine's slot clock running far ahead (other sources move it)
    // gives nothing back; nor does the executed feed at 91's deadline + 3; one slot later its window's place is free (its fee stays held)
    let dl = th.p.bh90.gbx.copies.values().next().unwrap().deadline;
    th.p.tick(dl + 200, None);
    assert_eq!((open(&th.p), go(&mut th, 98, 29)), ((1, 1, fee), 0), "the feed that shows fills has not passed the deadline: nothing is given back");
    // (the feed that far behind the engine's clock is a GAP: the chain was asked for the copy; here it knows nothing of it)
    assert_eq!(th.p.bh90.gbx.gaps, 1);
    settle(&mut th.p);
    walk(&mut th.p, s0 - 1, dl + 3);
    assert_eq!((open(&th.p), go(&mut th, 98, 30)), ((1, 1, fee), 0));
    exec_at(&mut th.p, dl + 4);
    assert_eq!((open(&th.p), th.p.bh90.gbx.gaps), ((1, 0, fee), 1));
    assert_eq!(go(&mut th, 98, 31), 1);
    // ---- ONE FEE A COPY: 0.01 SOL holds four copies of 2.2 M. With the windows' places given back each time, the fifth does not fit
    // while the first four are under HOLD slots old
    for (i, w) in [(3u64, 99u64), (4, 100)] { let to = th.p.bh90.gbx.copies.values().map(|c| c.deadline).max().unwrap() + 4; walk_to(&mut th.p, to); assert_eq!(go(&mut th, w, 32 + i), 1, "copy {i}"); }
    let to = th.p.bh90.gbx.copies.values().map(|c| c.deadline).max().unwrap() + 4;
    walk_to(&mut th.p, to);
    let held = open(&th.p);
    assert_eq!((held.0, held.1, (8_799_900..=8_800_000).contains(&held.2)), (4, 0, true), "{held:?}");
    let k = skips(&sh, S_CAP);
    assert_eq!((go(&mut th, 101, 40), skips(&sh, S_CAP) > k), (0, true), "four fees are held: a fifth copy would make 11 M of 10 M");
    // 300 slots after the FIRST copy's slot it leaves the book and gives its fee back: now one more fits
    walk_to(&mut th.p, s0 + HOLD);
    assert_eq!(open(&th.p).0, 4);
    // (one slot later the chain is asked for it; it does not know it; then it goes)
    exec_at(&mut th.p, s0 + HOLD + 1);
    assert_eq!(open(&th.p).0, 4);
    settle(&mut th.p);
    exec_at(&mut th.p, s0 + HOLD + 2);
    assert_eq!((open(&th.p).0, th.p.bh90.gbx.copies.len(), th.p.bh90.gbx.gaps), (3, 3, 1));
    assert_eq!(go(&mut th, 102, 50), 1);
    // ---- a fill and a failed landing give back what the copy held, and their fees count as paid
    let (a_sig, f_sig) = { let mut v: Vec<[u8; 64]> = th.p.bh90.gbx.copies.iter().filter(|(_, c)| c.held).map(|(s, _)| *s).collect(); v.sort(); (v[0], v[1]) };
    let before = open(&th.p);
    let a = Att { sig: a_sig, ..att(900, 1, [9; 32], a_sig, "gbx-test", true, s0) };
    th.p.gbx_fill(&a, 2_205_000, s0);
    assert_eq!((open(&th.p).0, open(&th.p).2, th.p.bh90.gbx.caps.as_ref().unwrap().fees), (before.0 - 1, before.2 - th.p.bh90.gbx.copies[&a_sig].prio, 2_200_000));
    let f = Att { sig: f_sig, ..att(901, 1, [9; 32], f_sig, "gbx-test", true, s0) };
    th.p.gbx_failed(&f, 2_205_000, "deadline", s0 + 9);
    assert_eq!((open(&th.p).0, th.p.bh90.gbx.caps.as_ref().unwrap().fees, th.p.bh90.gbx.caps.as_ref().unwrap().failed, sh.f47.gbx.mode.load(Ordering::Relaxed)), (before.0 - 2, 4_400_000, 1, 1));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = th.arx.try_iter().count();
    th.end();
    let _ = std::fs::remove_dir_all(&d);
}

/// SECOND REVIEW 3, A: THE EXECUTED FEED HAS A GAP. Nothing is given back while it is silent; before a copy's fee is given back the
/// chain is asked for its signature; a failed landing the chain shows (the feed never did) is the alarm, with its fee in the run's
/// books and against the cap. And one wrong slot far ahead on the feed moves nothing in the book
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_a_gap_of_the_feed_asks_the_chain() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let d = dir("gap");
    let caps = d.join("a.gbxcaps").display().to_string();
    let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x23)], &caps);
    // the chain as this test plays it: None = it cannot be read; else what it says of each signature (by its first byte)
    type Ch = Arc<Mutex<Option<FxHashMap<u8, (u64, bool)>>>>;
    let ch: Ch = Arc::new(Mutex::new(None));
    let c2 = ch.clone();
    p.bh90.gbx.probe.reader = Some(Arc::new(move |s, _| (Some(0), c2.lock().unwrap().as_ref().map(|m| s.iter().map(|x| m.get(&x[0]).copied()).collect()))));
    go_live(&mut p);
    let s0 = 7_000_000u64;
    exec_at(&mut p, s0 - 1);
    book_copy(&mut p, &atx, 71, [0x71; 32], sig(0x71), s0, 2_200_000);
    book_copy(&mut p, &atx, 72, [0x72; 32], sig(0x72), s0, 2_200_000);
    assert_eq!((open(&p), p.bh90.gbx.gaps), ((2, 2, 4_400_000), 0));
    // ---- THE FEED IS SILENT for 2,000 slots of the engine's clock: nothing is given back, no other window gets a copy; it is a gap, the
    // chain is asked, and cannot be read
    for s in (s0..s0 + 2_000).step_by(10) { p.tick(s, None); }
    let room = |p: &PsLive| Snd105::fits(&p.sh.f47.gbx, &p.sh.f47.gbx.open.lock().unwrap(), 99, 2_200_000);
    assert_eq!((open(&p), room(&p), mode(&p), p.bh90.gbx.gaps >= 1, p.bh90.gbx.copies.values().filter(|c| c.ask > 0).count()), ((2, 2, 4_400_000), false, 2, true, 2));
    // ---- THE FEED IS BACK, 2,000 slots on (both copies are long past their 300 slots): NOTHING is given back while the chain has not
    // answered for them. Said aloud
    exec_at(&mut p, s0 + 2_000);
    let t0 = Instant::now();
    // (three reads that fail, one after the other: a read that fails is never taken for "the chain does not know it")
    while p.bh90.gbx.asks.1 < 3 && !p.bh90.gbx.copies.is_empty() { p.bh90.gbx.ask_next = None; p.tick(s0 + 2_000, None); assert!(t0.elapsed() < Duration::from_secs(6)); std::thread::sleep(Duration::from_millis(2)); }
    for _ in 0..3 { p.tick(s0 + 2_000, None); }
    let (r, l) = out(&orx);
    assert_eq!((open(&p), room(&p), p.bh90.gbx.copies.len(), mode(&p)), ((2, 2, 4_400_000), false, 2, 2), "after reads that failed: {l:?}");
    assert!(l.iter().any(|x| x.contains("the chain could NOT be asked") && x.contains("their fees stay held")) && r.iter().any(|x| x["ev"] == "gbx_gap") && r.iter().any(|x| x["ev"] == "gbx_chain" && x["read_ok"] == false), "{l:?}");
    // ---- THE CHAIN ANSWERS: one of the two landed FAILED in the gap (the feed never showed it and does not replay), the other it does
    // not know. The alarm; the failed one's fee in the run's books and against the cap; the other one's fee given back
    let fees0 = p.st.fees;
    *ch.lock().unwrap() = Some([(0x71u8, (s0 + 40, false))].into_iter().collect());
    p.bh90.gbx.ask_next = None;
    let t0 = Instant::now();
    // (the one the chain does not know is asked for once more, as every copy at its end; then it leaves the book)
    while mode(&p) == 2 || !p.bh90.gbx.copies.is_empty() { p.tick(s0 + 2_000, None); assert!(t0.elapsed() < Duration::from_secs(8)); std::thread::sleep(Duration::from_millis(2)); }
    let (r, l) = out(&orx);
    let x = r.iter().find(|x| x["ev"] == "gbx_failed").unwrap_or_else(|| panic!("{r:?}"));
    assert_eq!((x["res"].as_str(), x["slot"].as_u64(), x["tx_fee"].as_u64(), x["sent_for_slot"].as_u64(), x["lane"].as_str()), (Some("chain_read"), Some(s0 + 40), Some(2_205_000), Some(s0), Some("gbx-test")));
    let c = gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap();
    assert_eq!((c.failed, c.fees, p.st.fees - fees0, mode(&p), p.bh90.gbx.held, open(&p)), (1, 2_200_000, 2_205_000, 1, true, (0, 0, 0)), "{l:?}");
    assert!(l.iter().any(|x| x.contains("BACK TO LOG, HELD (failed_on_chain") && x.contains("chain_read")), "{l:?}");
    // ---- A FILL ONLY THE CHAIN SHOWS (a new run): counted in the caps
    let caps2 = d.join("b.gbxcaps").display().to_string();
    let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x23)], &caps2);
    p.bh90.gbx.probe.reader = Some(Arc::new(move |s, _| (Some(0), Some(s.iter().map(|x| (x[0] == 0x74).then_some((s0 + 3_001, true))).collect()))));
    go_live(&mut p);
    exec_at(&mut p, s0 + 2_999);
    book_copy(&mut p, &atx, 74, [0x74; 32], sig(0x74), s0 + 3_000, 2_200_000);
    exec_at(&mut p, s0 + 3_100);                                              // (the feed skipped 100 slots: a gap)
    let t0 = Instant::now();
    while p.bh90.gbx.caps.as_ref().unwrap().fills == 0 { p.tick(s0 + 3_100, None); assert!(t0.elapsed() < Duration::from_secs(4)); std::thread::sleep(Duration::from_millis(2)); }
    let (r, _) = out(&orx);
    assert!(r.iter().any(|x| x["ev"] == "gbx_fill" && x["from"] == "chain_read" && x["fills"] == 1 && x["fee"] == 2_200_000) && r.iter().any(|x| x["ev"] == "gbx_gap" && x["why"] == "the executed feed skipped ahead"), "{r:?}");
    assert_eq!((p.bh90.gbx.caps.as_ref().unwrap().fees, open(&p), p.sh.f47.gbx.fills_left.load(Ordering::Relaxed), mode(&p)), (2_200_000, (0, 0, 0), 1, 2));
    // ---- ONE WRONG SLOT FAR AHEAD ON THE FEED (the reviewer's order: the wrong slot first, then a copy): the book does not move
    let s1 = s0 + 5_000;
    walk(&mut p, s0 + 3_100, s0 + 3_420);
    settle(&mut p);
    exec_at(&mut p, s0 + 3_421);
    assert!(p.bh90.gbx.copies.is_empty());
    walk(&mut p, s0 + 3_421, s1 - 1);
    p.tick(s1 - 1, None);
    exec_at2(&mut p, s1 + 5_000, s1 - 1);
    book_copy(&mut p, &atx, 73, [0x73; 32], sig(0x73), s1, 2_200_000);
    p.tick(s1, None);
    assert_eq!((p.bh90.gbx.exec, open(&p), p.bh90.gbx.copies.len()), (s1 - 1, (1, 1, 2_200_000), 1), "a slot 5,000 ahead of the engine's clock is not the feed's");
    // (and after the copy: the same)
    exec_at2(&mut p, s1 + 6_000, s1);
    for s in s1..s1 + 10 { p.tick(s, None); }
    assert_eq!((p.bh90.gbx.exec, open(&p), p.bh90.gbx.copies.len(), p.gbx_unlanded(&sig(0x73))), (s1 - 1, (1, 1, 2_200_000), 1, true));
    // ---- THE WATCHDOG calls the executed feed blind, and later back: each is a gap for the book: the chain is asked for the copy
    let g0 = p.bh90.gbx.gaps;
    p.stall43(true, 5);
    assert!(p.bh90.gbx.gaps == g0 + 1 && p.bh90.gbx.copies[&sig(0x73)].ask > 0);
    settle(&mut p);
    p.stall43(false, 6);
    assert!(p.bh90.gbx.gaps == g0 + 2 && p.bh90.gbx.copies[&sig(0x73)].ask > 0);
    settle(&mut p);
    // ---- BOTH SLOT CLOCKS WRONG (in the real engine the engine's clock is the newest slot of any arrival: the same wrong slot moves
    // both, for good). What is left is the book's floor in real time (here 5 ms a slot: 1.5 s for the 300 slots): nothing leaves the
    // book and no fee is given back before it, whatever the slot clocks and the chain say
    p.bh90.gbx.slot_wall = Duration::from_millis(5);
    book_copy(&mut p, &atx, 76, [0x76; 32], sig(0x76), s1 + 1, 2_200_000);
    let born = Instant::now();
    exec_at(&mut p, s1 + 9_000);
    for k in 0..5 { p.tick(s1 + 9_000 + k, None); }
    settle(&mut p);
    for k in 5..10 { p.tick(s1 + 9_000 + k, None); }
    assert!(born.elapsed() < Duration::from_millis(1_400), "the machine was too slow for this part: {:?}", born.elapsed());
    assert_eq!((open(&p).0, open(&p).2, p.bh90.gbx.copies.len(), p.gbx_unlanded(&sig(0x73)), p.gbx_unlanded(&sig(0x76))), (2, 4_400_000, 2, true, true), "both slot clocks 9,000 slots ahead: the book is not emptied, both fees are held");
    let _ = out(&orx);
    // that copy landing FAILED 10 slots after its slot is still the alarm
    failed(&mut p, sig(0x73), s1 + 10, 2_205_000);
    assert_eq!((p.bh90.gbx.caps.as_ref().unwrap().failed, mode(&p), open(&p).0, open(&p).2), (1, 1, 1, 2_200_000));
    // and when the real time of 300 slots is over, the other one is asked for on chain (not known) and leaves
    let t0 = Instant::now();
    while !p.bh90.gbx.copies.is_empty() { p.tick(s1 + 9_100, None); assert!(t0.elapsed() < Duration::from_secs(6)); std::thread::sleep(Duration::from_millis(5)); }
    assert!(born.elapsed() >= Duration::from_millis(1_500) && open(&p) == (0, 0, 0), "{:?}", born.elapsed());
    let _ = std::fs::remove_dir_all(&d);
}

/// SECOND REVIEW 2: A RESTART WITH COPIES OUT. Every copy that is out is in the caps file with its fee. The engine started next counts
/// those fees as PAID (the cap cannot be spent a second time), knows those signatures, asks the chain for them at once (it was not
/// watching while it was down), and one of them landing FAILED later is the alarm, with its fee in the run's books
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_a_restart_with_copies_out() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let d = dir("rst");
    let caps = d.join("a.gbxcaps").display().to_string();
    let l1 = || vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x24)];
    let s0 = 60_000_000_000u64;
    let roomy = r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.02, "gbx_max_fills": 9}"#;
    { let (mut p, atx, _o) = main_loop(l1(), &caps);
      keys(&mut p, r#"{"gbx": "log"}"#); keys(&mut p, roomy);
      book_copy(&mut p, &atx, 81, [0x81; 32], sig(0x81), s0, 2_200_000);
      book_copy(&mut p, &atx, 82, [0x82; 32], sig(0x82), s0 + 1, 2_200_000);
      book_copy(&mut p, &atx, 83, [0x83; 32], sig(0x83), s0 + 1, 2_200_000); }
    // THE FILE has the three copies that are out, each with its fee
    let c = gbx::Caps::parse(&std::fs::read_to_string(&caps).unwrap()).unwrap();
    assert_eq!((c.fees, c.out.iter().map(|o| (o.sig[0], o.prio, o.slot, o.w)).collect::<Vec<_>>(), c.last), (0, vec![(0x81, 2_200_000, s0, 81), (0x82, 2_200_000, s0 + 1, 82), (0x83, 2_200_000, s0 + 1, 83)], s0 + 1));
    // ---- THE NEXT ENGINE. The chain (asked at once for what the old one had out) says: 0x83 landed FAILED while nobody watched, and
    // 0x82 FILLED
    let (mut p, _a, orx) = main_loop(l1(), &caps);
    p.bh90.gbx.probe.reader = Some(Arc::new(move |s, _| (Some(0), Some(s.iter().map(|x| match x[0] { 0x83 => Some((s0 + 9, false)), 0x82 => Some((s0 + 1, true)), _ => None }).collect()))));
    p.sh.slot.store(s0 + 50, Ordering::Relaxed);
    keys(&mut p, r#"{"gbx": "log"}"#); keys(&mut p, roomy);
    let (_, l) = out(&orx);
    let c = p.bh90.gbx.caps.clone().unwrap();
    assert_eq!((c.starts, c.fees, c.out.len(), p.bh90.gbx.copies.len(), p.bh90.gbx.copies.values().all(|x| x.ghost && x.ask > 0), mode(&p), p.bh90.gbx.held), (2, 6_600_000, 0, 3, true, 1, true), "{l:?}");
    assert!(l.iter().any(|x| x.contains("3 copies were still out when the engine before this start ended") && x.contains("0.006600 SOL) are COUNTED AS PAID")) && l.iter().any(|x| x.contains("the engine before this restart sent a copy")), "{l:?}");
    assert_eq!(p.sh.f47.gbx.fee_room.load(Ordering::Relaxed), 13_400_000, "what was out is no longer room");
    let fees0 = p.st.fees;
    let t0 = Instant::now();
    while p.bh90.gbx.caps.as_ref().unwrap().failed == 0 || p.bh90.gbx.caps.as_ref().unwrap().fills == 0 { p.gbx_tick(); assert!(t0.elapsed() < Duration::from_secs(4)); std::thread::sleep(Duration::from_millis(2)); }
    let (r, l) = out(&orx);
    assert!(r.iter().any(|x| x["ev"] == "gbx_failed" && x["ghost"] == true && x["res"] == "chain_read" && x["slot"] == s0 + 9) && l.iter().any(|x| x.contains("failed_on_chain") && x.contains("sent by the engine before the restart")), "{l:?}");
    // (the old engine's copy that FILLED is one fill more of the run; its fee was counted at the start)
    assert!(r.iter().any(|x| x["ev"] == "gbx_fill" && x["from"] == "chain_read" && x["ghost"] == true && x["fills"] == 1 && x["fees"] == 6_600_000) && p.sh.f47.gbx.fills_left.load(Ordering::Relaxed) == 8, "{r:?}");
    // ---- 0x81 lands FAILED now, on the feed: this engine has no try of that signature, and it is the alarm all the same
    failed(&mut p, sig(0x81), s0 + 60, 2_205_000);
    failed(&mut p, sig(0x81), s0 + 60, 2_205_000);
    let (r, _) = out(&orx);
    let c = p.bh90.gbx.caps.clone().unwrap();
    assert_eq!((r.iter().filter(|x| x["ev"] == "gbx_failed" && x["ghost"] == true).count(), c.failed, c.fees, p.st.fees - fees0, mode(&p)), (1, 2, 6_600_000, 4_410_000, 1), "each fee was counted once (as paid, at the start); both are in the run's books");
    // ---- and no live in this run: not after the 300 slots, not by a file saved again without "log" between (a refused live is held)
    p.sh.slot.store(s0 + 302, Ordering::Relaxed);
    keys(&mut p, roomy);
    assert_eq!((mode(&p), p.bh90.gbx.held), (1, true));
    // ---- THE SAME WITHOUT A FAILED LANDING: live is refused for 300 slots, and stays HELD when the file is saved again after them
    let caps2 = d.join("b.gbxcaps").display().to_string();
    { let (mut p, atx, _o) = main_loop(l1(), &caps2);
      keys(&mut p, r#"{"gbx": "log"}"#); keys(&mut p, roomy);
      book_copy(&mut p, &atx, 85, [0x85; 32], sig(0x85), s0, 2_200_000); }
    let (mut p, _a, orx) = main_loop(l1(), &caps2);
    p.sh.slot.store(s0 + 50, Ordering::Relaxed);
    keys(&mut p, r#"{"gbx": "log"}"#); keys(&mut p, roomy);
    p.sh.slot.store(s0 + 302, Ordering::Relaxed);
    keys(&mut p, roomy);                                                       // (the file written again for any other reason: no "log" between)
    let (_, l) = out(&orx);
    assert_eq!((mode(&p), p.bh90.gbx.held, p.bh90.gbx.caps.as_ref().unwrap().fees), (1, true, 2_200_000), "{l:?}");
    keys(&mut p, r#"{"gbx": "log"}"#); keys(&mut p, roomy);
    assert_eq!((mode(&p), p.sh.f47.gbx.fee_room.load(Ordering::Relaxed)), (2, 17_800_000));
    let _ = std::fs::remove_dir_all(&d);
}

/// SECOND REVIEW B, C: whose landing it is, and the order of the books.
///  * a normal try failing or filling beside a copy is not GBX's; the copy's own fill, delivered twice, is counted once;
///  * AN ORPHAN DOES NOT MUTE ITS COPY'S ALARM: counted as GBX's fill, and when that copy itself then lands FAILED, GBX stops;
///  * THE ROOM IS LOWERED BEFORE A PLACE IS GIVEN BACK: while a fill is being booked the sender never finds room for another window
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_whose_landing_and_the_order_of_the_books() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let d = dir("who");
    let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x25)], &d.join("a.gbxcaps").display().to_string());
    go_live(&mut p);
    let s0 = 8_000_000u64;
    exec_at(&mut p, s0 - 1);
    for (i, sb) in [(1u32, 0x91u8), (2, 0x92)] { atx.send(att(91, i, [0x91; 32], sig(sb), "flashblock-ps", false, s0)).unwrap(); }
    book_copy(&mut p, &atx, 91, [0x91; 32], sig(0x93), s0, 2_200_000);
    failed(&mut p, sig(0x91), s0, 5_110);
    p.fill(&buy([0x91; 32], sig(0x92), s0), 5_110, false);
    let c = p.bh90.gbx.caps.clone().unwrap();
    assert_eq!((c.fills, c.failed, c.fees, mode(&p), p.pos.len(), open(&p)), (0, 0, 0, 2, 1, (1, 1, 2_200_000)), "a normal try's landings are not GBX's");
    p.pos.clear();
    book_copy(&mut p, &atx, 95, [0x95; 32], sig(0x95), s0 + 2, 2_200_000);
    for _ in 0..2 { p.fill(&buy([0x95; 32], sig(0x95), s0 + 2), 2_205_000, false); }
    let c = p.bh90.gbx.caps.clone().unwrap();
    assert_eq!((c.fills, c.fees, open(&p)), (1, 2_200_000, (1, 1, 2_200_000)), "the copy's fill, delivered twice, once");
    p.pos.clear();
    let _ = out(&orx);
    // ---- the orphan, then its copy lands FAILED
    let d2 = dir("who2");
    let caps2 = d2.join("a.gbxcaps").display().to_string();
    let (mut p, atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x26)], &caps2);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.02, "gbx_max_fills": 5}"#);
    exec_at(&mut p, s0 + 99);
    book_copy(&mut p, &atx, 97, [0x97; 32], sig(0x97), s0 + 100, 2_200_000);
    walk(&mut p, s0 + 99, s0 + 106);
    p.on_msg(PsMsg::Read([0x97; 32], Why::Window(97), s0 + 101, 1, crate::Tok::Amount(10_000_000_000_000, s0 + 106)), &|_| false);
    let c = p.bh90.gbx.caps.clone().unwrap();
    // (counted as GBX's fill; the copy keeps its fee held: it could still land and pay)
    assert_eq!((c.fills, c.fees, p.gbx_unlanded(&sig(0x97)), open(&p), mode(&p)), (1, 2_200_000, true, (1, 0, 2_200_000), 2));
    p.pos.clear();
    let _ = out(&orx);
    failed(&mut p, sig(0x97), s0 + 110, 2_205_000);
    let (r, l) = out(&orx);
    let c = gbx::Caps::parse(&std::fs::read_to_string(&caps2).unwrap()).unwrap();
    assert_eq!((r.iter().filter(|x| x["ev"] == "gbx_failed").count(), c.failed, c.fees, mode(&p), p.bh90.gbx.held, open(&p)), (1, 1, 4_400_000, 1, true, (0, 0, 0)), "the alarm is not muted by the orphan: {l:?}");
    // ---- THE ORDER: cap = one fill and one fee, one copy out. Its fill is booked 4,000 times while another thread asks the sender's own
    // question for ANOTHER window: the answer is never yes
    let d3 = dir("who3");
    let caps3 = d3.join("a.gbxcaps").display().to_string();
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test", "http://127.0.0.1:9", "fra", 5, 0x21)], &caps3);
    keys(&mut p, r#"{"gbx": "log"}"#);
    keys(&mut p, r#"{"gbx": "live", "gbx_fee": 2200000, "gbx_run_fee_cap": 0.0022, "gbx_max_fills": 1}"#);
    assert_eq!(mode(&p), 2);
    p.bh90.gbx.wr = gbx::caps_writer(caps3.clone()).ok();                      // (as a real run: the file is written by its thread)
    let (armed, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
    let (sh, a2, s2) = (p.sh.clone(), armed.clone(), stop.clone());
    let ob = std::thread::spawn(move || { let mut hit = std::collections::HashSet::new(); let mut asked = 0u64;
        while !s2.load(Ordering::Relaxed) { let k = a2.load(Ordering::SeqCst); if k == 0 { std::hint::spin_loop(); continue; }
            let y = sh.f47.gbx.open.try_lock().is_ok_and(|o| Snd105::fits(&sh.f47.gbx, &o, u64::MAX, 2_200_000)); asked += 1;
            if y && a2.load(Ordering::SeqCst) == k { hit.insert(k); } } (hit.len(), asked) });
    const N: u64 = 4_000;
    for k in 1..=N {
        let mut sg = [0x33u8; 64]; sg[..8].copy_from_slice(&k.to_le_bytes());
        { let mut o = p.sh.f47.gbx.open.lock().unwrap(); o.wins.insert(k, 1); o.fees += 2_200_000; o.copies += 1; o.new.insert(sg, (k, 2_200_000)); }
        let a = att(k, 1, [0x33; 32], sg, "gbx-test", true, 5_000);
        p.gbx_reg(&a);
        armed.store(k, Ordering::SeqCst);
        for _ in 0..200 { std::hint::spin_loop(); }
        p.gbx_fill(&a, 2_205_000, 5_000);
        for _ in 0..200 { std::hint::spin_loop(); }
        armed.store(0, Ordering::SeqCst);
        if let Some(c) = p.bh90.gbx.caps.as_mut() { c.fills = 0; c.fees = 0; }
        p.gbx_room();
        p.bh90.gbx.wfill.clear(); p.bh90.gbx.eff = Mode::Live; p.sh.f47.gbx.mode.store(2, Ordering::Relaxed);
        let _ = out(&orx);
    }
    stop.store(true, Ordering::Relaxed);
    let (hits, asked) = ob.join().unwrap();
    assert!(asked > 1_000, "{asked}");
    assert_eq!(hits, 0, "while a fill was being booked, the sender's question for another window was answered YES in {hits} of {N} ({asked} questions)");
    let _ = std::fs::remove_dir_all(&d); let _ = std::fs::remove_dir_all(&d2); let _ = std::fs::remove_dir_all(&d3);
}

/// SECOND REVIEW 9: THE MAIN LOOP WAITS FOR NO WRITE. A probe's count must be in the caps file before a bundle leaves; with the file's
/// writer stuck (its temporary file is a pipe nobody reads), the main loop goes on at once, the probe's own task waits for the write,
/// gets none within 2 s, and sends NOTHING: no login, no bundle
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip107_gbx_the_main_loop_waits_for_no_write() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("nowait");
    let caps = d.join("a.gbxcaps").display().to_string();
    let m = mock::start(handler(|_| Reply::ok(arbx::send::jito::SendBundleResponse { uuid: "u".into() }.encode_to_vec()))).await;
    let (mut p, _atx, orx) = main_loop(vec![lane("gbx-test", &m.url, "fra", 5, 0x27)], &caps);
    p.bh90.gbx.probe.guard = Some(GuardEnc { disc: 15, op: 5, acct: false });
    p.bh90.gbx.probe.watch = Some(Duration::from_millis(50));
    *BLOCKHASH_CACHE.lock().unwrap() = Some(([0x5A; 32], Instant::now(), 1_000));
    p.sh.slot.store(9_950_000, Ordering::Relaxed);
    list(&p.sh, 9_950_000, &[(9_950_002, "fra")], unix_ms(), None);
    keys(&mut p, r#"{"gbx": "log"}"#);
    p.gbx_caps_open().unwrap();
    // the writer's thread, and a write it cannot finish
    assert!(std::process::Command::new("mkfifo").arg(format!("{caps}.tmp")).status().unwrap().success());
    p.bh90.gbx.wr = gbx::caps_writer(caps.clone()).ok();
    let t0 = Instant::now();
    keys(&mut p, r#"{"gbx": "probe"}"#);
    let took = t0.elapsed();
    assert!(p.bh90.gbx.probe.on && took < Duration::from_millis(400), "the main loop waited {took:?} for the caps file");
    // (a fill's and a failed landing's writes do not hold the main loop either)
    let t0 = Instant::now();
    p.gbx_room(); assert!(p.gbx_caps_save() && t0.elapsed() < Duration::from_millis(100));
    let (mut r, mut l) = (Vec::new(), Vec::new());
    let t0 = Instant::now();
    while !r.iter().any(|x: &serde_json::Value| x["ev"] == "gbx_probe_result") { p.gbx_tick(); let (a, b) = out(&orx); r.extend(a); l.extend(b); assert!(t0.elapsed() < Duration::from_secs(8), "{l:?}"); std::thread::sleep(Duration::from_millis(5)); }
    let lg = r.iter().find(|x| x["ev"] == "gbx_probe_login").unwrap();
    assert!(lg["ok"] == false && lg["err"].as_str().is_some_and(|e| e.contains("could not be written into the caps file")), "{lg}");
    assert!(r.iter().any(|x| x["ev"] == "gbx_probe_result" && x["verdict"] == "not_sent" && x["accepted"] == 0) && t0.elapsed() > Duration::from_millis(1_500));
    assert_eq!((m.calls(gbx::AUTH_CHALLENGE).len(), m.calls(gbx::SEND_BUNDLE).len()), (0, 0), "nothing left before the count was written");
    // (the stuck write is let go, so that its thread ends)
    let f = format!("{caps}.tmp");
    std::thread::spawn(move || { let _ = std::fs::read(&f); });
    std::thread::sleep(Duration::from_millis(100));
    *BLOCKHASH_CACHE.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(&d);
}
