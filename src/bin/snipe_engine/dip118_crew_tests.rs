// =====================================================================================================================
// dip118 engine tests: CREW's NOTES "crew_mode" (ps125_crew.rs; the pure core's own tests: src/crew_tests.rs; the tapes: src/bin/crew_replay.rs)
//  * the keys, the defaults, refusals: "live" is refused aloud; a half-written file changes nothing
//  * the kernel without a thread: files (sha256, age, missing: said once), a signal with its times, the block table, the launch gate's word, the paper of each landing delay, holes
//  * NOTHING CAN BE SENT: the text of its two files, who names it, the engine's word
//  * THE GOLDEN: absent / off = the engine without the key; log = the same once its own records are cut
//  * the threads: its own queue and thread; a full queue; a panic ends CREW alone
// =====================================================================================================================
use super::super::dip26_tests::golden_pass;
use super::super::dip65_tests::{ctl_file, cut_key, norm_wall, ra_digest, ra_flags, CTL_R124ISH};
use super::super::ps111_sl2::dip111_sl2_tests::{engine, recs, Files};
use super::*;
use arbx::dip::TradeEvent;
use arbx::feeds::ExecInfo;

type POut = pslive::Out;
/// the feed's tip tap is one switch for the whole process: the tests that turn it or look at it go one at a time
pub static TAP: Mutex<()> = Mutex::new(());
const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const T0: u64 = 1_800_000_000 * S;
pub fn pk(n: u32, kind: u8) -> Pk { let mut p = [kind; 32]; p[..4].copy_from_slice(&n.to_le_bytes()); p[8..12].copy_from_slice(&(n ^ 0x5bd1_e995).to_le_bytes()); p }
fn parse(j: &str) -> CtlC { ctl_parse(j.as_bytes(), &KeysC::default()).unwrap() }
/// a model that says 0.008 when the best pair met in 3 coins or more, else 0: one tree in each forest
fn model_file(slot: u32) -> Vec<u8> {
    let node = |v: f64, r: u32, f: u16| { let mut b = v.to_le_bytes().to_vec(); b.extend(r.to_le_bytes()); b.extend(f.to_le_bytes()); b.extend(0u16.to_le_bytes()); b }; let pn = crew::INPUTS.iter().position(|n| *n == "pn").unwrap() as u16;
    let forest = |div: u32| { let mut b = Vec::new(); for x in [1u32, 3, 60, div] { b.extend(x.to_le_bytes()); } b.extend(0f64.to_le_bytes()); b.extend(0u32.to_le_bytes()); for n in [node(2.5, 2, pn), node(0.0, 0, 65535), node(0.008, 0, 65535)] { b.extend(n); } b };
    let head = serde_json::to_vec(&serde_json::json!({"inputs": crew::INPUTS.to_vec(), "slot": slot, "test_rows": 120, "upto": "test", "tips": [bs58::encode(pk(7, 9)).into_string()]})).unwrap(); let mut b = crew::MODEL_MAGIC.to_vec(); b.extend((head.len() as u32).to_le_bytes()); b.extend(head); b.extend(forest(1)); b.extend(forest(1));
    for t in 0..120 { let mut x = [0f32; 60]; x[pn as usize] = (t % 6) as f32; for v in x { b.extend(v.to_le_bytes()); } let s: f64 = if t % 6 >= 3 { 0.008 } else { 0.0 }; b.extend(s.to_le_bytes()); b.extend(s.to_le_bytes()); } b
}
fn files(tag: &str, slot: u32) -> (Files, String) {
    let f = Files::new(&format!("crew{tag}")); let (m, ms) = f.put("a.crwm", &model_file(slot)); let st = f.p("a.crws"); let mut c = Core::new(); c.save(&st, slot, serde_json::json!({"upto": "test"})).unwrap(); let ss = sha_file(&st).unwrap();
    let k = format!(r#"{{"crew_mode": "log", "crew_model": "{m}", "crew_model_sha256": "{ms}", "crew_state": "{st}", "crew_state_sha256": "{ss}"}}"#); (f, k)
}
/// one trade as its thread gets it: at `ms` after T0, leaving the coin's reserve at `v` SOL
pub fn sig_of(slot: u32, idx: u32) -> [u8; 64] { let mut s = [0x5Cu8; 64]; s[..4].copy_from_slice(&slot.to_le_bytes()); s[4..8].copy_from_slice(&idx.to_le_bytes()); s }
pub fn ctx(slot: u32, idx: u32, ms: u64, coin: u32, user: u32, buy: bool, sol: f64, v: f64) -> CTx {
    let vsol = (v * 1e9) as u64; CTx { slot, idx, fee: 5_000, tip: 0, tip_none: false, t_rx: T0 + ms * MS, to_tap_us: 7.0, at: Instant::now(), virt: true, payer: pk(user, 2), sig: sig_of(slot, idx), tr: vec![CT { mint: pk(coin, 1), user: pk(user, 2), buy, sol: (sol * 1e9) as u64, tok: (sol * 3.0e13) as u64, vsol, vtok: (3.219e25 / vsol as f64) as u64, fbp: 125 }] }
}
pub struct K { pub k: KerC, pub rx: crossbeam_channel::Receiver<POut>, _f: Files }
impl K {
    pub fn new(tag: &str, slot: u32, more: &str) -> K { let (f, j) = files(tag, slot); let j = format!("{}{more}}}", j.trim_end_matches('}')); let (tx, rx) = crossbeam_channel::unbounded(); let mut k = KerC::new(parse(&j).k, tx, Arc::new(ShC::default())); k.silent = u32::MAX; K { k, rx, _f: f } }
    /// (the main loop's word on a launch comes at the end of each tx)
    pub fn tx(&mut self, m: CTx) { self.k.tx(&m); if self.k.sh.launch.due() { self.k.sh.launch.answer(|m| (m[0] == 66).then_some("mayhem")); } }
    /// (without the status records: one comes 30 s after the first trade, then every ten minutes)
    pub fn recs(&self) -> Vec<serde_json::Value> { recs(&self.rx).into_iter().filter(|r| r["ev"] != "crew_status").collect() }
    /// three coins in which wallets 1 and 2 bought together and the price rose behind them: their pair has a paid record from slot 1300 on
    pub fn warm(&mut self) {
        for c in 1..=3u32 { self.tx(ctx(1000 + c, 1, c as u64, c, 900 + c, true, 1.0, 31.0)); }
        for c in 1..=3u32 { let s = 1040 + 2 * c; let t = 10_000 + 400 * c as u64; self.tx(ctx(s, 300, t, c, 1, true, 0.5, 31.5)); self.tx(ctx(s, 301, t + 1, c, 2, true, 0.5, 32.0)); self.tx(ctx(s + 1, 200, t + 200, c, 5, true, 4.0, 36.0)); }
        self.tx(ctx(1300, 1, 60_000, 50, 950, true, 1.0, 31.0));
    }
}
#[test]
fn dip118_crew_keys_and_live_is_refused() {
    let c = parse("{}"); assert_eq!((c.on, c.any, c.errs.len()), (Some(false), false, 0)); assert_eq!(c.k, KeysC::default()); assert_eq!((c.k.model_age_h, c.k.state_age_h, c.k.own_save, c.k.save_min, c.k.turn_utc), (36.0, 24.0, true, 0, 225));
    let c = parse(r#"{"crew_mode": "log", "crew_model": " m ", "crew_model_sha256": "AB12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12", "crew_state": "s", "crew_state_from": "files", "crew_save": "p", "crew_save_min": 60, "crew_turn_utc": "04:10", "crew_model_age_h": 30, "sl3_mode": "live", "mk2_mode": "log"}"#);
    assert_eq!((c.on, c.any, c.errs.len()), (Some(true), true, 0)); assert_eq!((c.k.model.path.as_deref(), c.k.model.sha.as_deref().map(|s| &s[..4]), c.k.own_save, c.k.save.as_deref(), c.k.save_min, c.k.turn_utc, c.k.model_age_h), (Some("m"), Some("ab12"), false, Some("p"), 60, 250, 30.0));
    // "live": refused aloud, the mode in force stays; another word too
    for w in ["live", "on", "LOG"] { let c = parse(&format!(r#"{{"crew_mode": "{w}"}}"#)); assert_eq!(c.on, None, "{w}"); assert_eq!(c.errs.len(), 1); assert!(c.errs[0].1.contains(if w == "live" { "no sending part" } else { "off | log" }), "{:?}", c.errs); }
    // a bad value keeps the one in force; an unknown key of ours is said; a key of another arm is not ours
    let cur = parse(r#"{"crew_model_age_h": 12, "crew_turn_utc": "05:00"}"#).k; let c = ctl_parse(br#"{"crew_mode": "log", "crew_model_age_h": 0, "crew_turn_utc": "25:00", "crew_save_min": 5, "crew_model_sha256": "xyz", "crew_size": 1, "crewmate": 2}"#, &cur).unwrap();
    assert_eq!((c.k.model_age_h, c.k.turn_utc, c.k.save_min, c.k.model.sha.clone()), (12.0, 300, 0, None)); let mut e: Vec<&str> = c.errs.iter().map(|x| x.0.as_str()).collect(); e.sort(); assert_eq!(e, ["crew_model_age_h", "crew_model_sha256", "crew_save_min", "crew_size", "crew_turn_utc", "crewmate"]);
    assert!(ctl_parse(b"{\"crew_mode\": \"log\"", &cur).is_err() && ctl_parse(b"[1]", &cur).is_err(), "a half-written file changes nothing");
    assert_eq!(age_err(0, 5, 1.0, "k").as_deref(), Some("the chain's slot is not known yet")); assert!(age_err(100, 101, 1.0, "k").unwrap().contains("ahead")); assert!(age_err(1_000_000, 1_000_000 - 16_000, 1.0, "k").is_none()); assert!(age_err(1_000_000, 1_000_000 - 17_000, 1.0, "crew_model_age_h").unwrap().contains("1.0 h old (crew_model_age_h 1)"));
}
#[test]
fn dip118_crew_the_engine_takes_the_keys() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.crew.k.clone(); p.crew_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    // absent, or only "off": nothing of it is there, nothing is written
    a(&mut p, "{}"); a(&mut p, r#"{"crew_mode": "off"}"#); assert!(!p.crew.used && p.crew.tap.is_none() && p.crew_fs().is_none() && p.crew_finish().is_none() && recs(&rx).is_empty() && !arbx::feeds::crew_tap_is_on());
    a(&mut p, r#"{"crew_mode": "live"}"#); let r = recs(&rx); assert_eq!(r.len(), 1); assert!(r[0]["ev"] == "presend_live_ledger_mode" && r[0]["ok"] == false && r[0]["key"] == "crew_mode" && r[0]["err"].as_str().unwrap().contains("no sending part"), "{}", r[0]); assert!(p.crew.used && !p.crew.on && p.crew.tap.is_none());
    a(&mut p, r#"{"crew_mode": "log"}"#); let r = recs(&rx); assert!(r.len() == 1 && r[0]["ok"] == true && r[0]["dip118"]["crew_mode"] == "log" && r[0]["was"]["dip118"]["crew_mode"] == "off", "{r:?}"); assert!(p.crew.on && p.crew.tap.is_some() && arbx::feeds::crew_tap_is_on()); assert_eq!(p.crew_fs().unwrap()["crew_mode"], "log");
    a(&mut p, r#"{"crew_mode": "live"}"#); assert!(p.crew.on && p.crew.tap.is_some(), "a refused word changes nothing"); assert_eq!(recs(&rx).len(), 1);
    a(&mut p, r#"{"crew_mode": "log", "crew_model_age_h": 20}"#); assert!(matches!(p.crew.parked.as_ref().unwrap().1.try_iter().last(), Some(CIn::Set(k)) if k.model_age_h == 20.0), "the new keys go to its thread");
    a(&mut p, r#"{}"#); assert!(!p.crew.on && p.crew.tap.is_none() && !arbx::feeds::crew_tap_is_on()); let j = p.crew_finish().unwrap(); assert!(j["mode"] == "off" && j["dead"] == false && j["ctl_errors"] == 2, "{j}");
}
#[test]
fn dip118_crew_files_said_once() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    // no files: no pick, said once however many trades come
    let (tx, rx) = crossbeam_channel::unbounded(); let mut k = KerC::new(parse(r#"{"crew_mode": "log"}"#).k, tx, Arc::new(ShC::default())); for i in 0..50 { k.tx(&ctx(1000 + i, 1, i as u64, 1, 1, true, 1.0, 31.0 + i as f64 * 0.1)); }
    let r = recs(&rx); assert_eq!(r.iter().filter(|r| r["ev"] == "crew_file" && r["ok"] == false).count(), 1, "{r:?}"); assert!(r[0]["err"].as_str().unwrap().contains("no \"crew_state\"")); assert!(!k.ready() && k.core.is_none());
    // a wrong sha256; a start file that is too old; a model that is too old (the records are taken, no signal is made)
    let (f, j) = files("f1", 990); let bad = j.replace("\"crew_state_sha256\": \"", "\"crew_state_sha256\": \"00"); let bad = format!("{}{}", &bad[..bad.len() - 4], "\"}"); let (tx, rx) = crossbeam_channel::unbounded(); let mut k = KerC::new(parse(&bad).k, tx, Arc::new(ShC::default())); k.tx(&ctx(1000, 1, 0, 1, 1, true, 1.0, 31.0));
    let r = recs(&rx); assert!(r.len() == 1 && r[0]["err"].as_str().unwrap().contains("sha256"), "{r:?}"); assert!(k.core.is_none());
    let (tx, rx) = crossbeam_channel::unbounded(); let mut k = KerC::new(parse(&j).k, tx, Arc::new(ShC::default())); k.tx(&ctx(990 + 500_000, 1, 0, 1, 1, true, 1.0, 31.0)); let r = recs(&rx); assert!(r.len() == 1 && r[0]["err"].as_str().unwrap().contains("h old (crew_state_age_h 24)"), "{r:?}");
    let j2 = format!("{}, \"crew_state_age_h\": 240, \"crew_model_age_h\": 1}}", j.trim_end_matches('}')); let (tx, rx) = crossbeam_channel::unbounded(); let mut k = KerC::new(parse(&j2).k, tx, Arc::new(ShC::default())); k.tx(&ctx(990 + 100_000, 1, 0, 1, 1, true, 1.0, 31.0)); let r = recs(&rx);
    assert!(r.iter().any(|r| r["what"] == "state" && r["ok"] == true) && r.iter().any(|r| r["what"] == "model" && r["ok"] == false && r["err"].as_str().unwrap().contains("crew_model_age_h")), "{r:?}"); assert!(k.core.is_some() && !k.ready());
    // both right: ready; the model's tip accounts go to the feed's tap
    let (tx, rx) = crossbeam_channel::unbounded(); let mut k = KerC::new(parse(&j).k, tx, Arc::new(ShC::default())); k.tx(&ctx(1000, 1, 0, 1, 1, true, 1.0, 31.0)); let r = recs(&rx); assert!(r.iter().all(|r| r["ok"] == true) && r.iter().any(|r| r["what"] == "model" && r["tips"] == 1 && r["test_rows"] == 120), "{r:?}"); assert!(k.ready());
    assert!(arbx::feeds::crew_tips().is_some_and(|t| t.contains(&pk(7, 9)))); arbx::feeds::crew_tap_set(false, None); drop(f);
}
#[test]
fn dip118_crew_a_signal_its_times_and_its_paper() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let mut k = K::new("sig", 990, ""); k.warm(); let r = k.recs(); assert!(r.iter().all(|r| r["ev"] == "crew_file" && r["ok"] == true), "{r:?}"); assert_eq!((k.k.n.signals, k.k.n.events, k.k.core.as_ref().unwrap().pairs.len()), (0, 3, 1));
    // coin 4 is born, 60 slots later wallets 1, 2, 3, 4 buy it in one slot: a step at the 2nd, 3rd and 4th buy; a sale shows that the group is whole
    k.tx(ctx(1400, 1, 80_000, 4, 904, true, 1.0, 31.0)); let t = 100_000u64;
    for (i, u) in [1u32, 2, 3, 4].iter().enumerate() { k.tx(ctx(1460, 20 + i as u32, t + i as u64, 4, *u, true, 0.5, 31.5 + 0.5 * i as f64)); } assert_eq!(k.k.n.steps, 3); let r = k.recs(); assert!(r.is_empty(), "nothing is written before the group is whole: {r:?}"); assert_eq!(k.k.papers.len(), 1, "the watch row acts at the first buy over the bar");
    k.tx(ctx(1460, 40, t + 4, 4, 9, false, 0.1, 32.9)); let r = k.recs(); assert_eq!(r.len(), 1); let s = &r[0];
    assert!(s["ev"] == "crew_signal" && s["slot"] == 1460 && s["place"] == 23 && s["first_place"] == 20 && s["rows"] == 4 && s["blocked"] == false && s["starts_block"] == true && s["would_buy"] == true && s["whole"] == true && s["launch"].is_null() && s["reserve"] == 33.0, "{s}");
    assert!((s["score"].as_f64().unwrap() - 0.008).abs() < 1e-9 && s["boost"] == 0.008 && s["wallets"].as_array().unwrap().len() == 4 && s["x"].as_array().unwrap().len() == 60 && s["first_over_bar"]["rows"] == 2, "{s}");
    let u = &s["us"]; assert!(u["to_tap"] == 7.0 && u["ready"].as_f64().unwrap() >= 7.0 && u["ready"].as_f64().unwrap() < 5_000.0 && u["closed"].as_f64().unwrap() >= 1_000.0 + u["ready"].as_f64().unwrap() - 5_000.0, "{u}"); assert_eq!(k.k.papers.len(), 3);
    // what the feed shows behind it: +20 ms a small buy (place 60); +40 ms another coin (place 80); +50 ms a buy that lifts the reserve over 2 % (place 90); +100 ms the next slot
    k.tx(ctx(1460, 60, t + 23, 4, 11, true, 0.2, 33.1)); k.tx(ctx(1460, 80, t + 43, 51, 951, true, 1.0, 31.0)); k.tx(ctx(1460, 90, t + 53, 4, 12, true, 1.0, 34.1)); k.tx(ctx(1461, 5, t + 103, 52, 952, true, 1.0, 31.0));
    // a buy in slot 1462 moves the sale; slots 1463 and 1464 are quiet: decided when slot 1465 is seen, lands 90 ms later behind what the feed has shown by then
    k.tx(ctx(1462, 3, t + 500, 4, 13, true, 0.3, 34.4)); k.tx(ctx(1465, 0, t + 1_100, 53, 953, true, 1.0, 31.0)); let mut r = k.recs(); assert!(r.iter().all(|r| r["decided"] != "at_last_buy"), "the sale has not landed yet: {r:?}"); k.tx(ctx(1465, 50, t + 1_195, 54, 954, true, 1.0, 31.0));
    r.extend(k.recs()); let se: Vec<&serde_json::Value> = r.iter().filter(|r| r["ev"] == "crew_settled").collect(); assert_eq!(se.len(), 3, "{r:?}"); let a = se.iter().find(|r| r["decided"] == "at_last_buy").unwrap(); assert!(a["label"] == "MODELLED" && a["size"] == 0.49 && a["limit"] == 1.02 && a["sale_flight_ms"] == 90, "{a}");
    let rows = [crew::PRow { s: 1460, i: 23, j: 0, buy: true, v: 33.0 }, crew::PRow { s: 1460, i: 40, j: 0, buy: false, v: 32.9 }, crew::PRow { s: 1460, i: 60, j: 0, buy: true, v: 33.1 }, crew::PRow { s: 1460, i: 90, j: 0, buy: true, v: 34.1 }, crew::PRow { s: 1462, i: 3, j: 0, buy: true, v: 34.4 }];
    let (n, c) = crew::money(&rows, 2, 4, 0.49); let near = |x: &serde_json::Value, y: f64| (x.as_f64().unwrap() - y).abs() < 2e-6;
    for d in ["30ms", "46ms"] { let l = &a["lines"][d]; assert!(l["filled"] == true && l["trades_in_front"] == 2 && l["slots_behind"] == 0 && near(&l["normal"], n - 0.0035) && near(&l["cautious"], c - 0.0035) && l["slots_held"] == 5.0, "{d} {l}"); }
    assert_eq!(a["lines"]["30ms"]["landing"], serde_json::json!([1460, 60])); assert_eq!(a["lines"]["46ms"]["landing"], serde_json::json!([1460, 80]));
    for d in ["70ms", "110ms", "next_slot"] { let l = &a["lines"][d]; assert!(l["filled"] == false && l["trades_in_front"] == 3 && near(&l["normal"], -0.0006) && near(&l["cautious"], -0.0006), "{d} {l}"); } assert_eq!(a["lines"]["next_slot"]["slots_behind"], 1);
    // decided when the group was known to be whole (1 ms later): the same lines here; at the first crossing (the 2nd buy, reserve 32): the later buys of the group stand in front, +1 SOL is over 2 %
    let b = se.iter().find(|r| r["decided"] == "at_closed").unwrap(); assert_eq!(b["lines"]["30ms"]["landing"], serde_json::json!([1460, 60])); assert!(b["lines"]["30ms"]["filled"] == true);
    let w = se.iter().find(|r| r["decided"] == "at_first_crossing").unwrap(); assert!(w["rows_then"] == 2 && w["reserve"] == 32.0 && w["lines"]["30ms"]["filled"] == false && w["lines"]["30ms"]["trades_in_front"] == 4, "{w}");
    // a second group of the same coin 100 slots later: blocked. 200 slots later: a new block
    for (s, t2) in [(1560u32, 200_000u64), (1660, 300_000)] { for (i, u) in [1u32, 2].iter().enumerate() { k.tx(ctx(s, 20 + i as u32, t2 + i as u64, 4, *u, true, 0.2, 35.0 + 0.2 * i as f64 + (s - 1560) as f64 * 0.01)); } k.tx(ctx(s + 1, 0, t2 + 300, 55, 955, true, 1.0, 31.0)); }
    let r = k.recs(); let sg: Vec<&serde_json::Value> = r.iter().filter(|r| r["ev"] == "crew_signal").collect(); assert_eq!(sg.len(), 2, "{r:?}"); assert!(sg[0]["blocked"] == true && sg[0]["would_buy"] == false && sg[1]["blocked"] == false && sg[1]["starts_block"] == true && sg[1]["would_buy"] == true, "{sg:?}");
    // the sums
    let j = k.k.finish(); assert!(j["label"] == "MODELLED" && j["notes_only"] == true && j["signals_over_002"] == 3 && j["blocked"] == 1 && j["block_starts"] == 2 && j["would_buys"] == 2 && j["papers_settled"] == 3 && j["ready"] == true, "{j}");
    let m = &j["money"]["at_last_buy"]; assert!(m["30ms"]["tries"] == 1 && m["30ms"]["fills"] == 1 && m["70ms"]["refused"] == 1 && near(&m["70ms"]["normal"], -0.0006) && (m["30ms"]["cautious"].as_f64().unwrap() - (c - 0.0035)).abs() < 6e-6 && m["30ms"]["normal_without_5_best"].as_f64().unwrap().abs() < 1e-9, "{m}");
    assert!(j["unfinished_group_over_003"]["groups"] == 1 && j["unfinished_group_over_003"]["of_them_over_003_when_whole"] == 1 && j["us"]["ready"][0].as_f64().unwrap() >= 7.0, "{j}"); let r = k.recs(); assert!(r.iter().any(|r| r["ev"] == "crew_sum" && r["end"] == true));
}
#[test]
fn dip118_crew_fails_closed() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    // a launch the gate refuses (the test's gate refuses coins whose address starts with 66): a signal is written, it takes no part in the block table
    let mut k = K::new("fc", 990, ""); k.warm();
    let mut bad = ctx(1400, 1, 80_000, 4, 904, true, 1.0, 31.0); bad.tr[0].mint[0] = 66; let m66 = bad.tr[0].mint; k.tx(bad);
    for (i, u) in [1u32, 2].iter().enumerate() { let mut x = ctx(1460, 20 + i as u32, 100_000 + i as u64, 4, *u, true, 0.5, 31.5 + 0.5 * i as f64); x.tr[0].mint = m66; k.tx(x); } k.tx(ctx(1461, 0, 100_300, 55, 955, true, 1.0, 31.0));
    let r = k.recs(); let s = r.iter().find(|r| r["ev"] == "crew_signal").unwrap(); assert!(s["launch"] == "mayhem" && s["starts_block"] == false && s["would_buy"] == false && s["blocked"] == false, "{s}"); assert!(k.k.papers.is_empty() && k.k.n.refused == 1);
    // trades lost at the queue: a hole, said once; the coins alive then are not whole any more: a signal without a part in the block table; a coin born behind the hole counts again
    k.tx(ctx(1500, 1, 120_000, 5, 905, true, 1.0, 31.0)); k.k.sh.tap_drop.store(3, Ordering::Relaxed); k.tx(ctx(1510, 1, 121_000, 6, 906, true, 1.0, 31.0)); let r = k.recs(); assert_eq!(r.iter().filter(|r| r["ev"] == "crew_file" && r["what"] == "hole").count(), 1, "{r:?}");
    for (coin, s) in [(5u32, 1560u32), (6, 1570)] { for (i, u) in [1u32, 2].iter().enumerate() { k.tx(ctx(s, 20 + i as u32, 130_000 + s as u64 * 10 + i as u64, coin, *u, true, 0.5, 31.5 + 0.5 * i as f64)); } k.tx(ctx(s + 1, 0, 130_000 + s as u64 * 10 + 300, 56, 956, true, 1.0, 31.0)); }
    let r = k.recs(); let sg: Vec<&serde_json::Value> = r.iter().filter(|r| r["ev"] == "crew_signal").collect(); assert_eq!(sg.len(), 2); assert!(sg[0]["whole"] == false && sg[0]["would_buy"] == false && sg[0]["starts_block"] == false && sg[1]["whole"] == true && sg[1]["would_buy"] == true, "{sg:?}"); assert_eq!((k.k.n.not_whole, k.k.n.holes), (1, 1));
    // no trade for more than 25 slots: a hole too
    k.k.silent = 25; k.tx(ctx(1596, 0, 199_000, 57, 957, true, 1.0, 31.0)); assert_eq!(k.k.n.holes, 1); k.tx(ctx(1622, 0, 200_000, 57, 957, true, 1.0, 31.5)); assert_eq!(k.k.n.holes, 2);
    // the model in force grows too old: no signal, said once
    let mut k = K::new("old", 990, r#", "crew_model_age_h": 1"#); k.warm(); let far = 990 + 17_000; k.tx(ctx(far, 1, 4_000_000, 4, 904, true, 1.0, 31.0)); for (i, u) in [1u32, 2].iter().enumerate() { k.tx(ctx(far + 40, 20 + i as u32, 4_100_000 + i as u64, 4, *u, true, 0.5, 31.5 + 0.5 * i as f64)); } k.tx(ctx(far + 41, 0, 4_100_300, 58, 958, true, 1.0, 31.0)); k.tx(ctx(far + 42, 0, 4_100_600, 58, 958, true, 1.0, 32.0));
    let r = k.recs(); assert!(r.iter().all(|r| r["ev"] != "crew_signal") && r.iter().filter(|r| r["ev"] == "crew_file" && r["what"] == "model in force").count() == 1 && k.k.n.not_ready >= 1, "{r:?}");
}
#[test]
fn dip118_crew_the_days_turn_and_its_own_save() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let (f, j) = files("turn", 990); let save = f.p("own"); let j = format!("{}, \"crew_save\": \"{save}\", \"crew_turn_utc\": \"{:02}:{:02}\"}}", j.trim_end_matches('}'), (T0 / S % 86_400 + 7_200) / 3_600 % 24, (T0 / S % 86_400 + 7_200) % 3_600 / 60);
    let (tx, rx) = crossbeam_channel::unbounded(); let mut k = K { k: KerC::new(parse(&j).k, tx, Arc::new(ShC::default())), rx, _f: f }; k.k.silent = u32::MAX; k.warm(); assert!(k.k.core.as_ref().unwrap().wal.w.len() >= 5); let _ = k.recs();
    // two hours on the day turns: the tables a tape starts anew, its own save, everybody back to sleep
    k.tx(ctx(1300 + 33_400, 1, 7_260_000, 60, 960, true, 1.0, 31.0)); let r = k.recs(); assert!(r.iter().any(|r| r["what"] == "saved" && r["ok"] == true) && r.iter().any(|r| r["what"] == "turn" && r["asleep_again"] == true), "{r:?}"); assert!(k.k.core.as_ref().unwrap().wal.w.is_empty() && k.k.n.turns == 1);
    assert!(own_save(&save).unwrap().is_some_and(|x| x.1 == 1300 + 33_400)); let n = k.k.core.as_ref().unwrap().pairs.len(); assert_eq!(n, 1);
    // a start that finds its own save newer than the day's file takes it; "files" keeps to the day's file
    let (tx, rx2) = crossbeam_channel::unbounded(); let mut k2 = KerC::new(parse(&j).k, tx, Arc::new(ShC::default())); k2.tx(&ctx(1300 + 33_500, 1, 7_300_000, 61, 961, true, 1.0, 31.0)); let r = recs(&rx2); assert!(r.iter().any(|r| r["what"] == "state" && r["from"] == "crew_save" && r["slot"] == 1300 + 33_400), "{r:?}"); assert_eq!(k2.core.as_ref().unwrap().pairs.len(), 1);
    let jf = format!("{}, \"crew_state_from\": \"files\"}}", j.trim_end_matches('}')); let (tx, rx3) = crossbeam_channel::unbounded(); let mut k3 = KerC::new(parse(&jf).k, tx, Arc::new(ShC::default())); k3.tx(&ctx(1300 + 33_500, 1, 7_300_000, 61, 961, true, 1.0, 31.0)); let r = recs(&rx3); assert!(r.iter().any(|r| r["what"] == "state" && r["from"] == "crew_state"), "{r:?}"); assert!(k3.core.as_ref().unwrap().pairs.is_empty());
    arbx::feeds::crew_tap_set(false, None);
}
fn code(t: &str) -> String { t.lines().map(|l| match l.find("//") { Some(i) if !l[..i].ends_with(':') => &l[..i], _ => l }).collect::<Vec<_>>().join("\n") }
/// dip121 (a fault run found crew.rs `Tab::wake`'s error arm unguarded): a sleeping record of a table that cannot be read -> the core is sick -> its thread is NOT READY: no pick can leave
/// (the sending part takes a pick only while `ready`); before the read fails it is ready
#[test]
fn dip118_crew_a_table_that_cannot_be_read_gives_no_pick() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    // a start file with records in it: the warmed-up core of another thread, saved
    let mut a = K::new("sk0", 990, ""); a.warm(); for (i, u) in [1u32, 2].iter().enumerate() { a.tx(ctx(1400, 20 + i as u32, 80_000 + i as u64, 4, *u, true, 0.5, 31.5 + 0.5 * i as f64)); } a.tx(ctx(1500, 0, 90_000, 58, 958, true, 1.0, 31.0));
    let f = Files::new("crewsk1"); let st = f.p("w.crws"); a.k.core.as_mut().unwrap().save(&st, 1500, serde_json::json!({"upto": "test"})).unwrap(); let ss = sha_file(&st).unwrap();
    let mut k = K::new("sk2", 1500, &format!(r#", "crew_state": "{st}", "crew_state_sha256": "{ss}""#)); k.tx(ctx(1510, 1, 200_000, 60, 960, true, 1.0, 31.0));
    assert!(k.k.ready(), "{:?}", k.k.why_not); let c = k.k.core.as_mut().unwrap(); assert!(!c.sick());
    let t = if c.prints.asleep.as_ref().is_some_and(|x| !x.is_empty()) { &mut c.prints } else { &mut c.wrec }; assert!(t.asleep.as_ref().is_some_and(|x| !x.is_empty()), "the start file has sleeping records");
    t.asleep.as_ref().unwrap().cut_for_test(0); assert!(t.peek(u64::MAX).is_none()); assert!(c.sick()); assert!(!k.k.ready(), "a sick core is not ready: no pick");
    k.tx(ctx(1511, 1, 200_200, 60, 961, true, 1.0, 31.5)); assert!(!k.k.sh.lv.ready(), "what the sending part reads (a pick is taken only while ready) says no");
}
/// NOTHING CAN BE SENT, AND NOTHING OF ANOTHER ARM IS IN IT: the text of CREW's two files; who names it in the engine, and with which lines
#[test]
fn dip118_nothing_can_be_sent() {
    for (n, t) in [("ps125_crew.rs", include_str!("ps125_crew.rs")), ("crew.rs", include_str!("../../crew.rs"))] {
        let c = code(t).replace("crate::markhor_sleep::Sleep", "Sleep");
        for bad in ["Sh2", "Lv2", "ShM", "YesM", "ps100", "ps101", "ps102", "ps106", "ps111", "ps112", "ps113", "ps114", "ps116", "ps118", "ps119", "ps120", "ps121", "ps122", "ps124", "ps62", "crate::send", "arbx::send", "Paths", "ALL_PATHS", "SigningKey", "Keypair", "sign(", "BLOCKHASH", "TcpStream", "UdpSocket", "reqwest", "hyper", "tokio", "http", "send_tx", "sendTransaction", "Attempt", "atx", "n_picks", ".wins", "Command::new", ".yes", "unsafe",
            ".sl1.", ".sl2.", ".sl3.", ".sw1.", ".mk2.", ".mk2p.", ".pp1.", "seller", "markhor", "buyers::", "lwr3", "want.store", ".give(", "fn give(", "offers", "Fast", "fastfire", "prepare_", "Lane", "nonce", "rtwin", "bl_hit", "blocklist"] { assert!(!c.contains(bad), "{n} names {bad}"); }
    }
    // what its thread and the main loop share: two counters and the coins whose launch is asked about. No list of picks, no lock of its own
    // (stage 2: and the sending part's one handle, ps126_crewlive::ShL; what that can do: dip118_crewlive_tests.rs)
    let c = code(include_str!("ps125_crew.rs")); let i = c.find("pub struct ShC").unwrap(); let sh = &c[i..i + c[i..].find("}\n").unwrap()]; assert_eq!(sh.trim(), "pub struct ShC { pub tap_drop: AtomicU64, pub dead: AtomicBool, pub launch: super::ps115_launch::Ask, pub lv: lv::ShL"); assert_eq!(c.matches("Mutex").count(), 0);
    // (stage 2: a pick leaves this file at ONE place, through that handle, and only while `want`)
    assert_eq!(c.matches("sh.lv.tell(").count(), 1); assert_eq!(c.matches("self.pick(").count(), 2); assert!(c.contains("if self.sh.lv.want() && self.sh.lv.cross() { self.pick(") && c.contains("if v.would_buy && self.sh.lv.want() && !self.sh.lv.cross() && !st.sent { self.pick("));
    assert_eq!(c.matches("Sender<").count(), c.matches("Sender<Out>").count() + c.matches("Sender<CIn>").count() + c.matches("Sender<serde_json::Value>").count()); assert_eq!(c.matches("launch_refusal").count(), 1, "the gate's word is asked, never set");
    // every word of the mode but off | log is refused (stage 2: "live" unless the engine was started for it, `lv::asked`); the kit's "live" writes nothing
    assert!(c.contains(r#"Some("live") => { errs.push"#) && c.matches(r#"Some("log") => Some(true)"#).count() == 1 && !c.contains("\"live\" }"));
    // who names this arm at all, and with which lines
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/snipe_engine"); let (mut who, mut lines) = (Vec::new(), Vec::new());
    for e in std::fs::read_dir(&d).unwrap().flatten() { let n = e.file_name().into_string().unwrap(); if !n.ends_with(".rs") || n.contains("_tests") || n == "ps125_crew.rs" { continue; } let c = code(&std::fs::read_to_string(e.path()).unwrap()); if c.to_lowercase().contains("crew") { who.push(n.clone()); for l in c.lines().filter(|l| l.to_lowercase().contains("crew")) { lines.push(l.trim().to_string()); } } }
    // (stage 2: the main loop and the replay tool name it too; ps126_crewlive.rs is its own. Every such line, by file: dip118_hooks.txt)
    who.retain(|n| n != "ps126_crewlive.rs" && n != "ps127_crewdry.rs"); who.sort(); assert_eq!(who, ["dipmode.rs", "ps100_replay.rs", "psctl47.rs", "pslive.rs"]);
    let mut pl: Vec<String> = hooks_of(&["pslive.rs", "psctl47.rs"]); let mut want: Vec<String> = HOOKS.iter().map(|s| s.to_string()).chain(HOOKS2.iter().map(|s| s.to_string())).collect(); want.sort(); pl.sort(); assert_eq!(pl, want);
    let mut all = hooks_of(&["dipmode.rs", "ps100_replay.rs", "psctl47.rs", "pslive.rs"]); all.sort(); let fix: Vec<String> = include_str!("dip118_hooks.txt").lines().map(|l| l.split_once('\t').unwrap().1.to_string()).collect(); let mut fix2 = fix.clone(); fix2.sort(); assert_eq!(all, fix2, "a line of the shared engine that names CREW changed: dip118_hooks.txt is the list");
    let _ = lines;
    for f in ["src/feeds/mod.rs", "src/feeds/grpc.rs"] { let c = code(&std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(f)).unwrap()); let n = c.lines().filter(|l| l.contains("crew_tip_note(")).count(); assert_eq!(n, 1, "{f}"); }
    let g = code(&std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/feeds/grpc.rs")).unwrap()); assert!(g.contains("if !trades.is_empty() && crate::feeds::crew_tap_is_on() { crate::feeds::crew_tip_note(&info.signature, crew_tip(m, &pb, &lw, &lr)); }"), "the feed's side does nothing while the tap is off");
}
/// the lines of the named engine files that name CREW (comments cut), but the two constructors' defaults
fn hooks_of(files: &[&str]) -> Vec<String> {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/snipe_engine"); let mut v = Vec::new();
    for f in files { let c = code(&std::fs::read_to_string(d.join(f)).unwrap()); for l in c.lines().filter(|l| l.to_lowercase().contains("crew") && !l.contains("crew: Default::default()")) { v.push(l.trim().to_string()); } } v
}
/// stage 2's lines in pslive.rs: the module, the start option's name, its word at the start
const HOOKS2: [&str; 3] = ["pub mod ps126_crewlive;", r#"const BLSFLAGS: [&str; 6] = ["--presend-live-blocklist-send", "--presend-live-extra-lanes", "--presend-live-seller3", "--presend-live-markhor2-pools", "--presend-live-markhor2-curve", "--presend-live-crew"];"#,
    r#"if ps126_crewlive::open(crate::arg(ps126_crewlive::FLAG).as_deref()).map_err(anyhow::Error::msg)? { desc.push("CREW can be made live in this run".into()); }"#];
/// the engine's lines that name CREW (each runs nothing while "crew_mode" is absent)
const HOOKS: [&str; 8] = ["pub mod ps125_crew;", "crew: ps125_crew::Crew,", "p.crew_start();", "p.crew_start();", "if self.crew.tap.is_some() { self.crew_exec(a, x, &launch_of); }", "if self.crew.ctl.is_some() || self.crew.used { self.crew_tick(); }", r#"if let Some(j) = self.crew_finish() { fin["dip118_crew"] = j; }"#, r#"if let Some(j) = self.crew_fs() { put("dip118_crew", j); }"#];

fn passes(ctl_json: &str) -> Vec<(u8, Vec<String>)> {
    [(118u8, 5u64), (119, 0)].into_iter().map(|(tag, fe)| {
        let ctl = ctl_file(&format!("d118crew{tag}"), ctl_json); let fl = ra_flags(&ctl); let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let l = golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe).expect("testdata/presend_parity.json"); let _ = std::fs::remove_file(&ctl); (tag, l.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect())
    }).collect()
}
/// off: the bytes of an engine without a crew key; log: nothing but its own records and lines more: THE OTHER ARMS CHOOSE AND SEND THE SAME
#[test]
fn dip118_golden_crew_absent_off_and_log() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); arbx::feeds::own_fail_watch([0x5Au8; 32]); let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(); let _g = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let cut = |p: Vec<(u8, Vec<String>)>, own: &mut usize| -> Vec<(u8, Vec<String>)> { p.into_iter().map(|(t, l)| (t, l.into_iter().filter_map(|l| {
        if let Some(j) = l.strip_prefix("R ") { let v: serde_json::Value = serde_json::from_str(j).unwrap(); if v["ev"].as_str().is_some_and(|e| e.starts_with("crew_")) || v.get("dip118").is_some() { *own += 1; return None; } Some(l) }
        else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip118_crew").unwrap_or_else(|| j.to_string()))) } else if l.starts_with("L ") && (l.contains("LEDGER MODES dip118") || l.contains("CREW")) { *own += 1; None } else { Some(l) }
    }).collect())).collect() };
    let base = passes(CTL_R124ISH); let (d0, n0, arms, fills) = ra_digest(&base); assert!(n0 > 30_000 && arms > 0 && fills > 0); assert_eq!(ra_digest(&passes(&with(r#""crew_mode": "off""#))), ra_digest(&base), "off: nothing written"); assert_eq!(ra_digest(&passes(&with(r#""crew_mode": "off", "crew_model_age_h": 20, "crew_save": "/nowhere/x""#))), ra_digest(&base), "off with keys: nothing written");
    let mut own = 0; let p = cut(passes(&with(r#""crew_mode": "log""#)), &mut own); let d: Vec<_> = base.iter().zip(&p).flat_map(|(x, y)| x.1.iter().zip(&y.1)).filter(|(a, b)| a != b).take(3).collect(); assert!(own >= 2 && d.is_empty() && ra_digest(&p) == ra_digest(&base), "{own} {d:#?}"); eprintln!("dip118 golden: {n0} lines, sha256 {d0}, {own} own");
    arbx::feeds::crew_tap_set(false, None);
}

fn arrival(slot: u64, n: u8) -> arbx::feeds::Arrival { let mut sig = [n; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); let t = arbx::feeds::clock::now_ns(); arbx::feeds::Arrival { feed: 0, slot, t_rx: t, t_decoded: t, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![pk(4, 2)], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None } }
fn buy(s: u64) -> ExecInfo { ExecInfo { index: s, fee: 5_000, ok: true, trades: vec![TradeEvent { mint: pk(0x41, 1), user: pk(4, 2), buy: true, sol: S, tok: 1_000, vsol: 32 * S, vtok: (3.219e25 / 32e9) as u64, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false } }
fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(10), "{what}: not within 10 s"); std::thread::sleep(Duration::from_millis(3)); } }
fn threads(name: &str) -> usize { std::fs::read_dir("/proc/self/task").unwrap().filter_map(|t| t.ok()).filter(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|c| c.trim() == name)).count() }
/// its own queue: a failed tx is not told, the tips the feed noted go with the tx, a full queue costs this arm a count and nobody waits; off: nothing is built
#[test]
fn dip118_crew_its_queue_and_the_tips() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, _rx) = engine(&[]); let a = |p: &mut PsLive, j: &str| { let k = p.crew.k.clone(); p.crew_apply(ctl_parse(j.as_bytes(), &k), "t"); }; let none = |_: &Pk| None;
    arbx::feeds::crew_tip_note(&arrival(699, 1).tx.sig, 5); assert!(arbx::feeds::crew_tip_take(&arrival(699, 1).tx.sig).is_none(), "the tap is off: the feed's note is not even looked at");
    p.crew_exec(&arrival(699, 1), &buy(1), &none); a(&mut p, r#"{"crew_mode": "log"}"#); let ar = arrival(700, 1); arbx::feeds::crew_tip_note(&ar.tx.sig, 123_456); p.crew_exec(&ar, &buy(7), &none); let mut bad = buy(2); bad.ok = false; p.crew_exec(&arrival(700, 2), &bad, &none); p.crew_exec(&arrival(701, 3), &buy(3), &none);
    let q = p.crew.parked.take().unwrap().1; let got: Vec<CTx> = q.try_iter().filter_map(|m| match m { CIn::Tx(x) => Some(x), _ => None }).collect(); assert_eq!(got.len(), 2);
    assert!(got[0].slot == 700 && got[0].idx == 7 && got[0].tip == 123_456 && !got[0].tip_none && got[0].payer == pk(4, 2) && got[0].tr.len() == 1 && got[0].tr[0].fbp == 125 && got[0].fee == 5_000 && !got[0].virt && got[0].to_tap_us >= 0.0); assert!(got[1].tip == 0 && got[1].tip_none, "a tx the feed told no tips of is counted");
    // the launch gate's word on what its thread asked
    p.crew.sh.launch.ask(700, std::iter::once(pk(0x41, 1))); p.crew_exec(&arrival(702, 4), &buy(4), &none); assert_eq!(p.crew.sh.launch.get(&pk(0x41, 1), 700), Some(Some("no_launch_accounts")));
    let n = Q_TAP as u64; let t = Instant::now(); for i in 0..n + 100 { p.crew_exec(&arrival(800 + i, 5), &buy(1), &none); } assert!(p.crew.sh.tap_drop.load(Ordering::Relaxed) >= 100 && p.crew.sh.tap_drop.load(Ordering::Relaxed) <= 103); assert!(t.elapsed() < Duration::from_secs(5), "nobody waits");
    a(&mut p, r#"{"crew_mode": "off"}"#); p.crew_exec(&arrival(9_000_000, 6), &buy(1), &none); assert_eq!(q.try_iter().filter(|m| matches!(m, CIn::Tx(x) if x.slot == 9_000_000)).count(), 0); assert!(!arbx::feeds::crew_tap_is_on());
    // the feed's map is bounded and emptied when the tap goes off
    arbx::feeds::crew_tap_set(true, Some(vec![pk(1, 9)])); for i in 0..arbx::feeds::CREW_MAX as u64 + 10 { arbx::feeds::crew_tip_note(&arrival(i, 9).tx.sig, i); } assert!(arbx::feeds::crew_tip_take(&arrival(3, 9).tx.sig).is_none(), "the oldest left"); assert_eq!(arbx::feeds::crew_tip_take(&arrival(5_000, 9).tx.sig), Some(5_000)); assert_eq!(arbx::feeds::crew_tip_take(&arrival(5_000, 9).tx.sig), None, "taken once");
    arbx::feeds::crew_tap_set(false, None); arbx::feeds::crew_tap_set(true, None); assert!(arbx::feeds::crew_tip_take(&arrival(6_000, 9).tx.sig).is_none()); arbx::feeds::crew_tap_set(false, None);
}
/// on the real thread: on and off again, a thread of its own each time; the run's end; a panic ends CREW alone
#[test]
fn dip118_crew_its_thread() {
    let _tap = TAP.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner()); let (mut p, rx) = engine(&[]); p.crew.no_threads = false; let base = threads("crew-core"); let (f, kw) = files("thr", 600); let slot = std::cell::Cell::new(700u64); let none = |_: &Pk| None;
    let a = |p: &mut PsLive, j: &str| { let k = p.crew.k.clone(); p.crew_apply(ctl_parse(j.as_bytes(), &k), "t"); };
    let feed = |p: &mut PsLive, n: u64| { for _ in 0..n { slot.set(slot.get() + 1); p.sh.slot.store(slot.get(), Ordering::Relaxed); if p.crew.tap.is_some() { p.crew_exec(&arrival(slot.get(), 1), &buy(1), &none); } p.crew_tick(); std::thread::sleep(Duration::from_millis(3)); } };
    for _ in 0..3 { a(&mut p, &kw); feed(&mut p, 10); wait("its thread", || threads("crew-core") == base + 1); a(&mut p, r#"{"crew_mode": "off"}"#); feed(&mut p, 3); wait("its thread ends", || threads("crew-core") == base); }
    a(&mut p, &kw); feed(&mut p, 12); let j = p.crew_finish().unwrap(); assert!(j["ready"] == true && j["mode"] == "log" && j["txs"].as_u64().unwrap() >= 12 && j["dead"] == false && j["keys"]["crew_mode"] == "log" && j["tap_lost"] == 0, "{j}"); wait("its thread ends", || threads("crew-core") == base);
    let r = recs(&rx); assert!(r.iter().any(|r| r["ev"] == "crew_file" && r["what"] == "state" && r["ok"] == true) && r.iter().any(|r| r["ev"] == "crew_sum" && r["end"] == true), "{r:?}");
    // a panic
    a(&mut p, r#"{"crew_mode": "off"}"#); p.crew.no_threads = true; a(&mut p, &kw); let (mut k, q) = p.crew.parked.take().unwrap(); k.panic_at = slot.get() as u32 + 12; let (clock, sh) = (p.sh.clone(), p.crew.sh.clone()); let h = std::thread::Builder::new().name("crew-core".into()).spawn(move || core_thread(k, q, clock)).unwrap(); p.crew.no_threads = false; p.crew.h = Some(h);
    feed(&mut p, 40); wait("it died", || { p.crew_tick(); p.crew.dead }); let r = recs(&rx);
    assert_eq!((r.iter().filter(|r| r["ev"] == "crew_file" && r["what"] == "arm died" && r["err"] == "asked for by a test").count(), r.iter().filter(|r| r["ev"] == "crew_file" && r["what"] == "thread died").count()), (1, 1)); assert!(sh.dead.load(Ordering::Relaxed) && p.crew.tap.is_none() && !arbx::feeds::crew_tap_is_on());
    a(&mut p, r#"{"crew_mode": "off"}"#); a(&mut p, &kw); assert!(p.crew.tap.is_none(), "off for this run"); assert_eq!(p.crew_finish().unwrap()["dead"], true); drop(f);
}
