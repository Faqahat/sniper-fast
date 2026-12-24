// =====================================================================================================================
// dip95 engine tests: THE POOL ARM "pp1" (ps95_pp1.rs; the pure core's own tests: src/pool.rs, the stream's decoder: src/feeds/grpc_pool.rs,
// the recorded tape: src/bin/pp1_replay.rs + ops/pp1/compare_pp1.py)
//  * the keys, the defaults, refusals, misspelled keys, the first-read hold, live refused in this build, change records
//  * THE GOLDEN: absent / off = dip92's digest; log and a held live = the same digest once its own records are cut
//  * the core thread's work without a thread: tries -> ON slots -> windows, their records, the split; the slot clock; fail closed (no list,
//    an old list, no model, a silent stream, a gap)
//  * NOTHING WAITS: with the arm's threads stuck and its queues full, on_exec's tap costs microseconds and only counts what it dropped
//  * the common paper: the pool's trades (GD's copy of one taken once) + the window's record -> a paper_window of the arm "pp1"
// =====================================================================================================================
use super::*;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::pool::synth;
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;
const P: Pk = [0xAA; 32];
const M: Pk = [0xBB; 32];
const T0: u64 = 1_798_100_000 * S;
fn w(k: u8) -> Pk { [k; 32] }
fn model() -> String { format!("{}/testdata/dip95/pp1_model.json", env!("CARGO_MANIFEST_DIR")) }
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), &Keys::default(), S) }
/// a list file whose tape ended `age_s` seconds before T0: wallets 1 and 2 on it
fn list_file(name: &str, age_s: u64) -> String {
    let p = std::env::temp_dir().join(format!("dip95_{name}_{}.json", std::process::id()));
    let j = serde_json::json!({"pp1_list": 1, "made": 1, "run": "t", "tape_end": T0 / S - age_s, "tape_end_slot": 1, "main": {"n": 2, "w": [[pool::id(&w(1)), 0.001], [pool::id(&w(2)), 0.0008]]},
        "b": {"n": 1, "w": [[pool::id(&w(1)), 0.002]]}, "experts": {"ids": []}});
    std::fs::write(&p, j.to_string()).unwrap();
    p.display().to_string()
}
fn st0() -> arbx::gd::PoolSt { arbx::gd::PoolSt { base: 206_900_000_000_000, quote: 85 * S, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 } }
fn tx(slot: u64, idx: u32, t: u64, who: Pk, ok: bool, evs: Vec<Vec<u8>>, keys: Vec<Pk>) -> PTx {
    PTx { slot, idx, t, sig: [0; 64], signer: who, ok, err: None, err_ix: None, fee: 5_000, evs: evs.into_iter().enumerate().map(|(j, e)| (j as u8, e)).collect(), keys, tmints: Vec::new() }
}
fn recs(rx: &crossbeam_channel::Receiver<POut>) -> Vec<serde_json::Value> { rx.try_iter().filter_map(|o| o.rec()).collect() }
fn evs<'a>(v: &'a [serde_json::Value], ev: &str) -> Vec<&'a serde_json::Value> { v.iter().filter(|r| r["ev"] == ev).collect() }

#[test]
fn dip95_pp1_keys() {
    let c = parse(r#"{"size_rearm": 0.3, "pp": 1}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty() && c.k == Keys::default());
    let d = Keys::default();
    assert_eq!((d.age_h, d.min5, d.thr, d.min_open, d.need_launch, d.xlog), (36.0, 0.0015, None, 50 * S, true, true));
    assert_eq!((d.grace_ms, d.stale_ms, d.gap_slots, d.size, d.limit, d.k, d.exit, d.split()), (60, 2000, 21, 490_000_000, 0.12, 10, 5, 6));
    assert_eq!(d.state().iter().map(|x| x.0).collect::<Vec<_>>(), KEYS.into_iter().chain(ps95_live::KEYS_L).collect::<Vec<_>>(), "every key has its value in the state");
    let c = parse(r#"{"pp1": "log", "pp1_list": " /a ", "pp1_model": "/b", "pp1_max_age_h": 30, "pp1_min5": 0.002, "pp1_thr": 0.0003, "pp1_min_open": 60, "pp1_need_launch": false, "pp1_ours": ["8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA"],
        "pp1_feed": "f", "pp1_include": ["8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA"], "pp1_grace_ms": 10, "pp1_stale_ms": 900, "pp1_gap_slots": 5, "pp1_size": 0.2, "pp1_limit": 0.1, "pp1_k": 4, "pp1_exit_slots": 3, "pp1_split": 9, "pp1_xlog": false}"#).unwrap();
    assert!(c.errs.is_empty() && c.mode == Kv::Val(M3::Log), "{:?}", c.errs);
    let k = &c.k;
    assert_eq!((k.list.as_str(), k.model.as_str(), k.age_h, k.min5, k.thr, k.min_open, k.need_launch, k.ours.len(), k.feed.as_deref()), ("/a", "/b", 30.0, 0.002, Some(0.0003), 60 * S, false, 1, Some("f")));
    assert_eq!((k.grace_ms, k.stale_ms, k.gap_slots, k.size, k.limit, k.k, k.exit, k.split(), k.xlog), (10, 900, 5, 200_000_000, 0.1, 4, 3, 9, false));
    assert_eq!(k.include, k.ours);
    // refused: the value in force stays, the rest is taken; a misspelled key is refused aloud
    let cur = c.k.clone();
    for (j, key) in [(r#""pp1": "on""#, "pp1"), (r#""pp1_size": 1.5"#, "pp1_size"), (r#""pp1_k": 0"#, "pp1_k"), (r#""pp1_limit": -1"#, "pp1_limit"), (r#""pp1_model_sha256": "abc""#, "pp1_model_sha256"), (r#""pp1_ours": ["x"]"#, "pp1_ours"), (r#""pp1_sise": 1"#, "pp1_sise"),
        (r#""pp1_need_launch": 1"#, "pp1_need_launch"), (r#""pp1_list": """#, "pp1_list")] {
        let c = ctl_parse(format!("{{{j}, \"pp1_exit_slots\": 7}}").as_bytes(), &cur, S).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == key && c.k.exit == 7, "{j}: {:?}", c.errs);
        if KEYS.contains(&key) { let v = |k: &Keys| k.state().into_iter().find(|x| x.0 == key).unwrap().1; assert_eq!(v(&c.k), v(&cur), "{key} keeps the value in force"); }
    }
    assert!(parse("[]").is_err() && parse("{").is_err());
}

pub(super) fn engine(extra: &[&str]) -> (PsLive, crossbeam_channel::Receiver<POut>) {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, S).unwrap().unwrap();
    let (mut p, _atx, orx) = PsLive::for_test(cfg, USER);
    p.pp1.no_threads = true;
    recs(&orx);
    (p, orx)
}

/// absent / off: nothing at all; the first-read hold; live refused in this build; changes and refusals written; the threads' life
#[test]
fn dip95_pp1_modes_hold_and_changes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.pp1_apply(parse(r#"{"rec1": "off"}"#), "t"); p.pp1_apply(parse(r#"{"pp1": "off", "pp1_size": 0.2}"#), "t");
    assert!(!p.pp1.used && p.pp1.tap.is_none() && recs(&rx).is_empty() && p.pp1_fs().is_none() && p.pp1_finish().is_none());
    p.pp1.first_done = false;
    p.pp1_apply(parse(r#"{"pp1": "live"}"#), "t");
    let r = recs(&rx);
    assert!(p.pp1.held && p.pp1.mode == M3::Log && p.pp1.tap.is_some() && r.iter().any(|r| r["err"] == "held" && r["dip95"] == true));
    p.pp1_apply(parse(r#"{"pp1": "log"}"#), "t");
    p.pp1_apply(parse(r#"{"pp1": "live", "pp1_size": 0.2}"#), "t");
    let r = recs(&rx);
    let ch = r.iter().find(|r| r["ok"] == true).unwrap();
    assert!(p.pp1.mode == M3::Log && ch["dip95"]["pp1_size"] == 0.2 && ch["was"]["dip95"]["pp1_size"] == 0.49, "{ch}");
    let no = |r: &[serde_json::Value]| r.iter().filter(|r| r["err"] == "pp1_lanes names no lane" && r["ok"] == false).count();
    assert_eq!(no(&r), 1, "log -> live: refused aloud, never ignored");
    p.pp1_apply(parse(r#"{"pp1": "live", "pp1_size": 0.3}"#), "t");
    assert_eq!(no(&recs(&rx)), 0, "the file still says live: said once");
    p.pp1_apply(parse(r#"{"pp1": "off"}"#), "t"); recs(&rx);
    p.pp1_apply(parse(r#"{"pp1": "live"}"#), "t");
    assert!(no(&recs(&rx)) == 1 && p.pp1.mode == M3::Log, "off -> live: refused again, log");
    p.pp1_apply(ctl_parse(br#"{"pp1": "log", "pp1_k": 99}"#, &p.pp1.k.clone(), S), "t");
    assert!(p.pp1.ctl_errors == 1 && p.pp1.k.k == 10);
    assert!(p.pp1_fs().unwrap()["pp1"] == "log");
    p.pp1_apply(parse("{}"), "t");
    assert!(p.pp1.mode == M3::Off && p.pp1.tap.is_none() && recs(&rx).iter().any(|r| r["ev"] == "pp1_feed" && r["what"] == "stopped"));
}

/// what differs between two golden runs (printed when a digest is not the golden's: which lines, not only that)
fn show_diff(a: &[(u8, Vec<String>)], b: &[(u8, Vec<String>)]) {
    for ((t, x), (_, y)) in a.iter().zip(b) {
        let i = x.iter().zip(y).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
        eprintln!("golden diff, pass {t}: {} / {} lines, first difference at {i}", x.len(), y.len());
        for k in i.saturating_sub(2)..i + 6 { eprintln!("  A {}\n  B {}", x.get(k).map_or("-", |l| &l[..l.len().min(600)]), y.get(k).map_or("-", |l| &l[..l.len().min(600)])); }
    }
}

/// THE GOLDEN: absent and off = dip92's digest; log and a held live = the same digest once its own records / lines / state parts are cut
#[test]
fn dip95_golden_pp1_absent_off_log_and_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, fills0) = ra_digest(&p);
    // DIP95_GOLD_OUT=file: the lines of the pass without any pp1 key, to compare two builds / two runs line by line
    if let Ok(f) = std::env::var("DIP95_GOLD_OUT") { let v: Vec<String> = p.iter().flat_map(|(t, l)| l.iter().map(move |l| format!("{t} {l}"))).collect(); std::fs::write(f, v.join("\n")).unwrap(); }
    assert_eq!(d0, DIP63_GOLDEN_RA, "no pp1 key: dip92 byte for byte");
    let p0 = p.clone();
    let p1 = golden_ra_lines(&with(r#""pp1": "off", "pp1_size": 0.25, "pp1_k": 5"#)).unwrap();
    let (d, n, ..) = ra_digest(&p1);
    if d != DIP63_GOLDEN_RA { show_diff(&p, &p1); }
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "off: nothing written");
    let l = list_file("golden", 3600);
    for mode in ["log", "live"] {
        let keys = format!(r#""pp1": "{mode}", "pp1_model": "{}", "pp1_list": "{l}""#, model());
        let p = golden_ra_lines(&with(&keys)).unwrap();
        let mut own = 0usize;
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().is_some_and(|e| e.starts_with("pp1_")) || v.get("dip95").is_some() { own += 1; return None; }
                Some(l.clone())
            } else if let Some(j) = l.strip_prefix("F ") { Some(format!("F {}", cut_key(j, "dip95_pool").unwrap_or_else(|| j.to_string()))) }
            else if l.starts_with("L ") && (l.contains("LEDGER MODES dip95") || l.starts_with("L PP1 status") || l.starts_with("L   PP1 ")) { own += 1; None }
            else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        if d != DIP63_GOLDEN_RA { show_diff(&p0, &ps); }
        eprintln!("dip95 golden, pp1 {mode}: {n} lines after the cut ({own} own records / lines out; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 4 && (arms, fills) == (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "pp1 {mode} must not change any other record");
    }
}

/// a core "thread" the test drives: slots of 214 ms from T0, a tick each 5 ms, a slot's txs from 30 ms after its start. The 30 ms is an
/// ASSUMPTION of the test (the recorded tape has no arrival times): how early a decision really is comes from a log run (pp1_status "ms")
struct K { k: Ker, rx: crossbeam_channel::Receiver<POut>, st: arbx::gd::PoolSt, r: Vec<serde_json::Value>, now: u64 }
const S0: u64 = 1000;
fn at(slot: u64, ms: u64) -> u64 { T0 + (slot - S0) * 214 * MS + ms * MS }
impl K {
    fn new(keys: &str) -> K { K::with(keys, vec![M]) }
    /// `named`: the accounts the pool's creating tx names
    fn with(keys: &str, named: Vec<Pk>) -> K {
        let (tx, rx) = crossbeam_channel::unbounded();
        let c = parse(&format!("{{\"pp1\": \"log\", \"pp1_thr\": -1.0, \"pp1_model\": \"{}\"{keys}}}", model())).unwrap();
        assert!(c.errs.is_empty(), "{:?}", c.errs);
        let mut k = K { k: Ker::new(c.k, USER, tx, Arc::new(FeedSh::default())), rx, st: st0(), r: Vec::new(), now: at(S0, 0) };
        k.k.curve(&[M], &[M, M, M]);
        k.k.tick(at(S0, 0), S0);
        k.adv(at(S0, 30));
        let t = k.now;
        k.k.feed(self::tx(S0, 1, t, w(50), true, vec![synth::create(&P, &M, &arbx::gd::WSOL, st0().base, st0().quote)], named), None, t);
        k
    }
    fn adv(&mut self, t: u64) {
        while self.now + 5 * MS <= t { self.now += 5 * MS; self.k.tick(self.now, S0 + (self.now - T0) / (214 * MS)); }
        self.r.extend(recs(&self.rx));
    }
    /// a tx of `slot`: 30 ms after the slot's start, or now if that is past
    fn tx(&mut self, slot: u64, idx: u32, who: Pk, ok: bool, evs: Vec<Vec<u8>>) { self.adv(at(slot, 30)); let t = self.now; self.k.feed(tx(slot, idx, t, who, ok, evs, vec![M]), None, t); }
    /// the time to `ms` into `slot`
    fn go(&mut self, slot: u64, ms: u64) { self.adv(at(slot, ms)); }
    fn buy(&mut self, slot: u64, idx: u32, who: Pk, q: u64) { let (e, s) = synth::buy(&P, &who, q, 0, &self.st); self.st = s; self.tx(slot, idx, who, true, vec![e]); }
    fn ev(&self, ev: &str) -> Vec<&serde_json::Value> { evs(&self.r, ev) }
}

/// tries of listed rivals -> ON slots -> windows of at most exit + 1 slots -> their records (what the common paper reads)
#[test]
fn dip95_pp1_log_end_to_end() {
    let l = list_file("e2e", 3600);
    let mut k = K::new(&format!(r#", "pp1_list": "{l}""#));
    // both listed wallets try in slots 1010 .. 1016 (0.0018 a slot): ON 1012 .. 1022, cut after 6 slots
    for s in S0 + 1..S0 + 40 {
        k.buy(s, 0, w(60), S / 2);
        if (S0 + 10..=S0 + 16).contains(&s) { k.tx(s, 5, w(1), false, vec![]); k.tx(s, 6, w(2), true, vec![]); }
        k.go(s, 200);
    }
    let v: Vec<(u64, u64, u64)> = k.ev("pp1_window_end").iter().map(|r| (r["lo"].as_u64().unwrap() - S0, r["hi"].as_u64().unwrap() - S0, r["part"].as_u64().unwrap())).collect();
    assert_eq!(v, vec![(12, 17, 0), (18, 22, 1)]);
    let e = k.ev("pp1_window_end")[0];
    assert_eq!((e["mint"].as_str(), e["pool"].as_str(), e["mode"].as_str(), e["k"].as_u64(), e["size"].as_u64(), e["drop"].as_f64(), e["exit"].as_u64(), e["fee_bps"].as_u64(), e["w"].is_null()),
        (Some(b58(&M).as_str()), Some(b58(&P).as_str()), Some("log"), Some(10), Some(490_000_000), Some(0.12), Some(5), Some(125), true));
    let x = e["x"].as_array().unwrap();
    assert_eq!((x.len(), x[0].as_f64().unwrap() as f32, x[5].as_f64(), x[13].as_f64().unwrap() as f32, x[16].as_f64()), (32, 0.0018f32, Some(2.0), 0.002f32, Some(3.0)));
    let a = k.ev("pp1_arm");
    assert_eq!((a.len(), a[0]["cw"].as_u64(), a[0]["lo"].as_u64(), a[1]["cw"].as_u64()), (2, Some(1), Some(S0 + 12), Some(2)));
    // the decision of slot s was there before slot s began: slot s - 2 closed 60 ms after the first tx of slot s - 1 was seen
    assert_eq!(a[0]["clock"].as_u64(), Some(S0 + 11));
    assert_eq!((k.ev("pp1_pool").len(), k.ev("pp1_pool")[0]["curve_trades"].as_u64()), (1, Some(3)));
    let j = k.k.json(at(S0 + 41, 0));
    assert_eq!((j["listed"].as_u64(), j["on"].as_u64(), j["windows"].as_u64(), j["late"]["tx"].as_u64(), j["chain_breaks"].as_u64()), (Some(14), Some(11), Some(2), Some(0), Some(0)));
    assert!(j["list"]["ok"] == true && j["model"]["ok"] == true && j["ms"]["before_decided_slot"][0].as_f64().unwrap() > 0.0);
}

/// the slot clock: a slot whose followers never come is closed when our clock reaches the slot it decides; a tx after that is late, counted
#[test]
fn dip95_pp1_forced_close_and_late() {
    let l = list_file("late", 3600);
    let mut k = K::new(&format!(r#", "pp1_list": "{l}""#));
    for s in S0 + 1..S0 + 10 { k.buy(s, 0, w(60), S / 2); k.go(s, 200); }
    k.tx(S0 + 10, 1, w(1), false, vec![]); k.tx(S0 + 10, 2, w(2), false, vec![]);
    k.go(S0 + 11, 200);
    assert_eq!(k.k.core.closed, S0 + 9, "slot 10 is still open: no later slot shown");
    k.go(S0 + 12, 6);
    assert_eq!((k.k.core.closed, k.k.n.forced), (S0 + 10, 1));
    assert_eq!(k.ev("pp1_arm").len(), 1);
    k.buy(S0 + 10, 0, w(61), S);
    assert_eq!((k.k.core.n.late_tx, k.k.core.n.late_trades), (1, 1));
}

/// FAIL CLOSED: no list, a list too old, no model, a wrong model hash: slots close, nothing opens; a silent stream ends what is open and
/// nothing opens until the tries of the gap are out of the window
#[test]
fn dip95_pp1_fails_closed() {
    let run = |keys: &str| { let mut k = K::new(keys); for s in S0 + 1..S0 + 30 { k.buy(s, 0, w(60), S / 2); k.tx(s, 5, w(1), false, vec![]); k.tx(s, 6, w(2), false, vec![]); k.go(s, 200); } k };
    let (fresh, old) = (list_file("fresh", 3600), list_file("old", 40 * 3600));
    assert!(!run(&format!(r#", "pp1_list": "{fresh}""#)).ev("pp1_arm").is_empty(), "the control");
    let k = run(r#", "pp1_list": "/nonexistent""#);
    assert!(k.ev("pp1_arm").is_empty() && k.ev("pp1_file").iter().any(|r| r["what"] == "list" && r["ok"] == false) && k.k.core.closed > S0 + 25);
    let k = run(&format!(r#", "pp1_list": "{old}""#));
    assert!(k.ev("pp1_arm").is_empty() && !k.k.list_ok && k.k.n.not_used["list"] > 20, "40 h > 36 h");
    assert!(!run(&format!(r#", "pp1_list": "{old}", "pp1_max_age_h": 48"#)).ev("pp1_arm").is_empty());
    let k = run(&format!(r#", "pp1_list": "{fresh}", "pp1_model_sha256": "{}""#, "0".repeat(64)));
    assert!(k.ev("pp1_arm").is_empty() && k.k.model.is_none() && k.ev("pp1_file").iter().any(|r| r["what"] == "model" && r["ok"] == false) && k.k.core.closed > S0 + 25);
    // the stream stops for 3 s (14 slots): the open window ends "stale"; after it: 21 slots without a decision, then again
    let mut k = run(&format!(r#", "pp1_list": "{fresh}""#));
    let n0 = k.ev("pp1_arm").len();
    for s in S0 + 31..S0 + 45 { k.go(s, 10); }
    assert!(k.k.is_stale && k.ev("pp1_window_end").last().unwrap()["why"] == "stale" && k.k.runs.open.is_empty());
    for s in S0 + 45..S0 + 90 { k.buy(s, 0, w(60), S / 2); k.tx(s, 5, w(1), false, vec![]); k.tx(s, 6, w(2), false, vec![]); k.go(s, 200); }
    let a = k.ev("pp1_arm");
    assert!(a.len() > n0 && a[n0]["lo"].as_u64().unwrap() > S0 + 45 + 21 && k.k.n.not_used["gap"] > 10, "{:?}", a[n0]);
}

/// a SHORT break loses tries without ever being silent for pp1_stale_ms: a new connection and a full queue are gaps too: the open window ends
/// ("gap"), the ON slots of the next pp1_gap_slots are not used; a tx delivered twice counts once
#[test]
fn dip95_pp1_short_breaks_are_gaps() {
    let l = list_file("gap", 3600);
    for what in ["connection", "drop"] {
        let mut k = K::new(&format!(r#", "pp1_list": "{l}""#));
        let step = |k: &mut K, s: u64| { k.buy(s, 0, w(60), S / 2); k.tx(s, 5, w(1), false, vec![]); k.tx(s, 6, w(2), false, vec![]); k.tx(s, 6, w(2), false, vec![]); k.go(s, 200); };
        for s in S0 + 1..S0 + 30 { step(&mut k, s); }
        let (n0, e0) = (k.ev("pp1_arm").len(), k.ev("pp1_window_end").len());
        assert!(n0 >= 4 && k.k.n.not_used.is_empty() && !k.k.runs.open.is_empty());
        if what == "drop" { k.k.sh.drop.fetch_add(3, Ordering::Relaxed); } else { k.k.broke(); }
        for s in S0 + 30..S0 + 70 { step(&mut k, s); }
        let j = k.k.json(k.now);
        assert!(!k.k.is_stale && j["feed"]["silences"].as_u64() == Some(0), "{what}: never silent");
        assert_eq!(k.ev("pp1_window_end")[e0]["why"], "gap", "{what}");
        let a = k.ev("pp1_arm");
        let next = a[n0]["lo"].as_u64().unwrap();
        assert!((S0 + 29 + 21..=S0 + 30 + 21 + 1).contains(&next), "{what}: the next window opens at {}", next - S0);
        assert!(k.k.n.not_used["gap"] >= 19, "{what}: {:?}", k.k.n.not_used);
        assert!(j["twice"].as_u64().unwrap() >= 60 && j["listed"].as_u64().unwrap() <= 2 * 69, "{what}: {j}");
    }
}

/// NOTHING WAITS: the arm's threads stuck (nobody reads its queues), both queues full: the tap of 200,000 txs only counts what it dropped;
/// and with the arm off nothing is done
#[test]
fn dip95_pp1_a_dead_arm_never_holds_the_engine() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, _rx) = engine(&[]);
    let ex = arbx::feeds::ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![arbx::dip::TradeEvent { mint: M, sol: 1, tok: 1, buy: true, user: w(1), vsol: 31 * S, vtok: 1, fbps: 95, cbps: 30 }; 2], creates: vec![], mayhem: false };
    p.pp1_exec(&ex);
    assert_eq!(p.pp1.us_tap.pct(), (0.0, 0.0), "off: one branch");
    p.pp1_apply(parse(r#"{"pp1": "log"}"#), "t");
    let mut v: Vec<u64> = Vec::with_capacity(200_000);
    for _ in 0..200_000 { let t = Instant::now(); p.pp1_exec(&ex); v.push(t.elapsed().as_nanos() as u64); }
    assert_eq!(p.pp1.sh.tap_drop.load(Ordering::Relaxed), 200_000 - Q_TAP as u64, "the queue took what it holds, the rest is counted");
    v.sort_unstable();
    eprintln!("dip95 the tap, a queue nobody reads: p50 {} ns, p99 {} ns, p99.9 {} ns, max {} us", v[100_000], v[198_000], v[199_800], v[199_999] / 1000);
    assert!(v[198_000] < 50_000, "p99 under 50 us (a debug build)");
    // the queue's other end is gone (the thread died between two ticks): the same, everything counted
    p.pp1.parked = None;
    for _ in 0..1_000 { p.pp1_exec(&ex); }
    assert_eq!(p.pp1.sh.tap_drop.load(Ordering::Relaxed), 201_000 - Q_TAP as u64);
    // the core thread dies: the tick says so once and takes the arm out; the engine goes on
    p.pp1.no_threads = false;
    p.pp1_threads_stop(); p.pp1.mode = M3::Off;
    p.pp1_apply(parse(r#"{"pp1": "log"}"#), "t");
    let h = std::thread::spawn(|| {});
    while !h.is_finished() { std::thread::sleep(Duration::from_millis(1)); }
    p.pp1.core_h = Some(h);
    p.pp1_tick();
    assert!(p.pp1.dead && p.pp1.tap.is_none());
    p.pp1_exec(&ex); p.pp1_tick();
    let j = p.pp1_finish().unwrap();
    assert_eq!(j["dead"], true);
}

/// the real threads: the tap, the queue, the records out, the numbers at the run's end
#[test]
fn dip95_pp1_threads() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut p, rx) = engine(&[]);
    p.pp1.no_threads = false;
    // the wall clock is the threads': a list of now
    let l = list_file("thr", 0);
    std::fs::write(&l, std::fs::read_to_string(&l).unwrap().replace(&format!("\"tape_end\":{}", T0 / S), &format!("\"tape_end\":{}", now_ns() / S - 60))).unwrap();
    p.pp1_apply(parse(&format!(r#"{{"pp1": "log", "pp1_thr": -1.0, "pp1_model": "{}", "pp1_list": "{l}", "pp1_grace_ms": 0}}"#, model())), "t");
    let f = p.pp1.feed_tx.clone().expect("no feed in the test's config: the test is the feed");
    let ex = arbx::feeds::ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![], creates: vec![arbx::dip::CreateEvent { mint: M, bonding_curve: w(9), user: w(9), creator: w(9) }], mayhem: false };
    p.pp1_exec(&ex);
    std::thread::sleep(Duration::from_millis(300));
    let mut st = st0();
    f.send(Some((tx(S0, 0, now_ns(), w(50), true, vec![synth::create(&P, &M, &arbx::gd::WSOL, st.base, st.quote)], vec![M]), None))).unwrap();
    for s in S0 + 1..S0 + 20 {
        let (e, s2) = synth::buy(&P, &w(60), S, 0, &st); st = s2;
        f.send(Some((tx(s, 0, now_ns(), w(60), true, vec![e], vec![M]), None))).unwrap();
        for x in [1u8, 2] { f.send(Some((tx(s, 5 + x as u32, now_ns(), w(x), false, vec![], vec![M]), None))).unwrap(); }
        std::thread::sleep(Duration::from_millis(12));
    }
    std::thread::sleep(Duration::from_millis(200));
    let j = p.pp1_finish().unwrap();
    let r = recs(&rx);
    // 18 closed slots x 2 listed tries: the 19th slot never showed a later one, so it is not closed and nothing is decided from it
    assert!(j["pools"] == 1 && j["windows"].as_u64().unwrap() >= 2 && j["listed"].as_u64() == Some(36) && j["feed"]["closed"].as_u64() == Some(S0 + 18), "{j}");
    assert!(evs(&r, "pp1_window_end").len() >= 2 && evs(&r, "pp1_file").iter().all(|r| r["ok"] == true) && evs(&r, "pp1_feed").iter().any(|r| r["what"] == "none"));
}

/// stage 2, THE HAND-OVER: while live the live thread gets exactly the ON slots (with the pool's state, its token program from the creating tx),
/// at once the trades of those pools and our own txs, and a gap; in log nothing but our own txs; a pool whose token program is not known: nothing
#[test]
fn dip95_live_core_hands_over() {
    let l = list_file("over", 3600);
    let vault = arbx::pda::ata(&P, &M, &arbx::pda::TOKEN_2022);
    let run = |live: bool, named: Vec<Pk>| {
        let mut k = K::with(&format!(r#", "pp1_list": "{l}""#), named);
        let (tx, rx) = crossbeam_channel::unbounded::<LIn>();
        let sh = Arc::new(LSh::default());
        sh.live.store(live, Ordering::SeqCst);
        k.k.lv = Some((tx, sh));
        for s in S0 + 1..S0 + 60 {
            k.buy(s, 0, w(60), S / 2);
            if (S0 + 10..=S0 + 16).contains(&s) { k.tx(s, 5, w(1), false, vec![]); k.tx(s, 6, w(2), true, vec![]); }
            if s == S0 + 14 { k.tx(s, 7, USER, false, vec![]); }
            k.go(s, 200);
        }
        k.k.broke();
        (k, rx.try_iter().collect::<Vec<_>>())
    };
    let (k, m) = run(true, vec![M, vault]);
    let on: Vec<(u64, bool, u64)> = m.iter().filter_map(|x| if let LIn::On { slot, new, cw, id, st } = x { assert!(id.pool == P && id.mint == M && id.base_prog == *arbx::pda::TOKEN_2022 && st.base > 0); Some((slot - S0, *new, *cw)) } else { None }).collect();
    // the windows of the log test: 12 .. 17 and 18 .. 22
    assert_eq!(on, (12..=22u64).map(|s| (s, s == 12 || s == 18, 1 + (s >= 18) as u64)).collect::<Vec<_>>());
    assert!(k.ev("pp1_arm").iter().chain(&k.ev("pp1_window_end")).all(|r| r["mode"] == "live") && k.ev("pp1_window_end").iter().all(|r| r["w"].is_null()));
    // the trades from the first ON decision (during slot 11) until 64 slots after the last ON slot: each one at once, each with the state after it
    let st: Vec<arbx::gd::PoolSt> = m.iter().filter_map(|x| if let LIn::St { st, pool, .. } = x { assert_eq!(*pool, P); Some(*st) } else { None }).collect();
    assert_eq!(st.len(), 59 - 11, "slots 12 .. 59");
    assert_eq!(*st.last().unwrap(), k.st);
    assert_eq!(m.iter().filter(|x| matches!(x, LIn::Own(x) if x.signer == USER && x.slot == S0 + 14)).count(), 1);
    assert_eq!(m.iter().filter(|x| matches!(x, LIn::Gap)).count(), 1);
    let (k, m) = run(false, vec![M, vault]);
    assert!(m.iter().all(|x| matches!(x, LIn::Own(_) | LIn::Gap)) && k.ev("pp1_arm").iter().all(|r| r["mode"] == "log"), "log: no ON slot, no trade goes over");
    let (k, m) = run(true, vec![M]);
    assert!(!m.iter().any(|x| matches!(x, LIn::On { .. })) && k.k.n.not_used["live_no_state"] == 11);
}
