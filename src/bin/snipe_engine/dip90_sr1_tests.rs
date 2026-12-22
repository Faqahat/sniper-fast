// =====================================================================================================================
// dip90 SEER engine tests (ps90_sr1.rs; the pure core's own tests: src/seer_tests.rs)
//  * the keys: ranges, refusals (a misspelled sr1_* key, sr1_log_thr above sr1_thr, the model keys after the start), "live" REFUSED
//    with its reason (a LOG-ONLY build), the change record {"dip90": {changed keys}}
//  * no key / "off": nothing at all; THE GOLDEN: absent and off = dip89's digest; log (also with BOUNCER in log beside it) = the same
//    digest once the arms' own records / lines / fields are cut; SEER alone writes NO BOUNCER record (the silent ledger feeder)
//  * LOG end to end through on_exec on a REAL token (testdata/dip90/sr1_fix_txs.json + sr1_fix_rows.json): the engine's candidate
//    states, their 137 inputs and scores = the offline driver's (bit for bit) = the research rows (the token's own inputs); the same
//    would-windows, ends and paper dumps on both tracks; the arm record's "x" reads back as the state's inputs
//  * a synthetic token: the two tracks' records, the paper dump, superseded, the caps, the status, run_end
//  * the shared ledger: the feeder mode (sr1 log, bn1 absent), BOUNCER coming on and going off beside it, "also"
//  * the preload: missing -> EMPTY tables and why; a late first load; the HOT RELOAD on a new mtime; a refused reload; the ledger's
//    adoption = src/seer_pre.rs apply_ledger
//  * the model file: refused (sha) -> the embedded one; accepted; a later change refused
// =====================================================================================================================
use super::*;
use super::ps90_x::{self as x90, SR1};
use super::ps55_mh1::{Kv, M3};
use super::super::dip65_tests::{golden_ra_lines, ra_digest, cut_key, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::dumpled::{Ev, Ledger, O0};
use arbx::seer as sr;
use arbx::seer_pre::Preload;
/// the probe's output (records / lines): not the core's `Out`
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
/// a good dumper (3 of 3 bounced in the preloads), a second one, a bad one (0 of 3), wallets without a ledger
const G: Pk = [0xA1u8; 32];
const G2: Pk = [0xA2u8; 32];
const BAD: Pk = [0xBDu8; 32];
const X: Pk = [0xE1u8; 32];
const Y: Pk = [0xE2u8; 32];
/// PKT day 20802, 12:00 (the pure core's test clock)
const DAY: i64 = 20802;
const T12: f64 = 20802.0 * 86400.0 - 18_000.0 + 12.0 * 3600.0;
static SR_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];

fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), 1_000_000_000) }
fn tmp(tag: &str, ext: &str) -> String { std::env::temp_dir().join(format!("dip90_sr1_{}_{tag}.{ext}", std::process::id())).display().to_string() }
fn ev3(w: Pk, bounced: bool) -> Vec<(Pk, Ev)> { [100u64, 200, 300].iter().map(|s| (w, Ev { slot: *s, fl: if bounced { O0 } else { 0 }, b32: if bounced { 0.05 } else { -0.05 }, hold: 3 })).collect() }
/// a tables file: the ledger events given (sorted as the seed tool writes them), the day, the bot list
fn pre_bytes(slot: u64, mut events: Vec<(Pk, Ev)>, r83: Vec<Pk>) -> Vec<u8> {
    events.sort_by(|a, b| (a.0, a.1.slot).cmp(&(b.0, b.1.slot)));
    Preload { t_ns: 1, slot, day: DAY, t_slot: T12 - 600.0, days: vec![(DAY - 1, slot.saturating_sub(300)), (DAY, slot.saturating_sub(100))], events, dip: vec![], dip_today: vec![], creators: vec![], untraded: vec![], r83 }.to_bytes()
}
fn std_events() -> Vec<(Pk, Ev)> { [ev3(G, true), ev3(G2, true), ev3(BAD, false)].concat() }
/// BOUNCER's ledger file with the same three wallets
fn bn_ledger_file(tag: &str) -> String {
    let mut l = Ledger::default();
    for (w, e) in std_events() { l.push(w, Ev { b32: 0.0, hold: -1, ..e }); }
    let p = tmp(tag, "json");
    std::fs::write(&p, l.to_json(1)).unwrap();
    p
}
fn set_mtime(path: &str, plus_s: u64) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(std::time::SystemTime::now() + Duration::from_secs(plus_s)).unwrap();
}

struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(k: u8) -> Tk { let mint = [k; 32]; Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn buy_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = ((self.v as u128 * q as u128).div_ceil((self.t - q) as u128)) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn sell_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = (self.v as u128 * q as u128 / (self.t + q) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}

struct Ctx { p: PsLive, orx: crossbeam_channel::Receiver<POut>, launches: HashMap<Pk, Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, pre: String, bn_pre: String, bn_state: String }
impl Ctx {
    fn new(tag: &str, extra: &[&str]) -> Ctx { Ctx::new_p(tag, extra, arbx::presend::Params::default()) }
    fn new_p(tag: &str, extra: &[&str], params: arbx::presend::Params) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &params, true, 1_000_000_000).unwrap().unwrap();
        let (p, _atx, orx) = PsLive::for_test(cfg, USER);
        let pre = tmp(&format!("{tag}_pre"), "bin");
        std::fs::write(&pre, pre_bytes(500, std_events(), vec![])).unwrap();
        let mut c = Ctx { p, orx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), pre, bn_pre: bn_ledger_file(&format!("{tag}_bnpre")), bn_state: tmp(&format!("{tag}_bnstate"), "json") };
        c.p.sr1.t_fix = Some(T12);
        c.drain();
        c
    }
    /// the control keys: `keys` (JSON members) + the test's files, through both arms' readers (as the engine's tick: BOUNCER's first)
    fn apply(&mut self, keys: &str) {
        let j = format!(r#"{{{keys}, "sr1_preload": "{}", "bn1_preload": "{}", "bn1_state": "{}"}}"#, self.pre, self.bn_pre, self.bn_state);
        self.p.bn1_apply(ps90_bn1::ctl_parse(j.as_bytes(), 1_000_000_000), "t");
        self.p.sr1_apply(parse(&j), "t");
        self.drain();
    }
    fn ticks(&mut self, done: impl Fn(&PsLive) -> bool, what: &str) {
        for _ in 0..600 { self.p.bn1_tick(0); self.p.sr1_tick(0); if done(&self.p) { self.drain(); return; } std::thread::sleep(Duration::from_millis(10)); }
        panic!("{what}");
    }
    /// the arm on (log), its core running
    fn on(&mut self, keys: &str) { self.apply(keys); self.ticks(|p| p.sr1.core.is_some(), "the core did not come up"); }
    /// the thresholds of the windows opened from now (the tests' tokens are not the model's)
    fn force(&mut self, log: f64, live: f64) { self.p.sr1.core.as_mut().expect("the core runs").p.thr = [log, live]; }
    /// look at the preload file now and take what the loader made
    fn reload(&mut self, done: impl Fn(&PsLive) -> bool, what: &str) { self.p.sr1.pre_looked = None; self.ticks(done, what); }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x91;
        if let Some(m) = trades.first().map(|t| t.mint).or_else(|| creates.first().map(|c| c.mint)) { sig[17..49].copy_from_slice(&m); }
        self.exec(slot, idx, sig, [0x77; 32], false, trades, creates);
    }
    #[allow(clippy::too_many_arguments)]
    fn exec(&mut self, slot: u64, idx: u64, sig: [u8; 64], payer: Pk, mayhem: bool, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    fn drain(&mut self) {
        for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } }
        let _ = self.p.take_cmds();
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn evm(&self, k: &str, m: &Pk) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k && r["mint"] == b58(m).as_str()).cloned().collect() }
    /// a token: its create (slot s0, the dev's 0.5 SOL buy), then the create-slot buys of `ins` ((wallet, % of supply))
    fn token(&mut self, k: u8, s0: u64, ins: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(s0, 1, vec![dev], vec![tk.create()]);
        for (n, (w, x)) in ins.iter().enumerate() { let e = tk.buy_tok(*w, pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    /// the slot clock moves on any executed pump tx: a filler token's small buys, one per slot in [from, to]
    fn clock(&mut self, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); self.tx(s, 900, vec![e], vec![]); } }
    fn core(&self) -> &sr::Core { self.p.sr1.core.as_ref().expect("the core runs") }
    fn led(&self) -> &Ledger { &self.p.bn1.core.as_ref().expect("the shared ledger's core").led }
    /// BOUNCER's own records, fields and lines
    fn bn_own(&self) -> usize {
        self.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("bn1_")) || r.get("bn1").is_some() || r.get("bn1_mult").is_some() || r["kind"] == "bn1"
            || r["dip90"].as_object().is_some_and(|o| o.keys().any(|k| k.starts_with("bn1")))).count()
            + self.lines.iter().filter(|l| l.contains("BOUNCER") || l.contains("BN1") || l.contains("bn1")).count()
    }
    /// SEER's own records and lines
    fn sr_own(&self) -> usize {
        self.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("sr1_")) || r.get("dip90").is_some()).count() + self.lines.iter().filter(|l| l.contains("dip90") || l.contains("SEER") || l.contains("SR1")).count()
    }
}
impl Drop for Ctx { fn drop(&mut self) { for f in [&self.pre, &self.bn_pre, &self.bn_state, &format!("{}.new", self.bn_state)] { let _ = std::fs::remove_file(f); } } }

#[test]
fn dip90_sr1_ctl_parse() {
    let c = parse(r#"{"toolmark": "log", "mc3": "live", "bn1": "log", "bn1_cap": 3}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let sha = "ab".repeat(32);
    let c = parse(&format!(r#"{{"sr1": "live", "sr1_thr": 0.001, "sr1_log_thr": 0.0004, "sr1_preload": "/x/t.bin", "sr1_model": "/x/m.json", "sr1_model_sha256": "{sha}", "sr1_cap": 3, "sr1_limit": 0.12,
        "sr1_size": 0.25, "sr1_k": 6, "sr1_max_windows": 4, "sr1_cooldown": 2, "sr1_exit_slots": 2, "sr1_exit_ms": 125, "sr1_botdepth": "run", "sr1_rivalgate": "off", "sr1_max_fills": 100, "sr1_fee_cap": 0.3,
        "sr1_loss_cap": 0.3, "sr1_max_vsol": 85, "sr1_max_age": 400}}"#)).unwrap();
    assert!(c.any && c.errs.is_empty() && c.mode == Kv::Val(M3::Live), "{:?}", c.errs);
    assert_eq!(c.vals.iter().filter(|v| matches!(v.1, Kv::Val(_))).count(), OWN.len() + x90::XSUF.len(), "the test names every SEER key");
    for (j, k, why) in [(r#"{"sr1": "on"}"#, "sr1", "off | log | live"), (r#"{"sr1_thr": 0.000001}"#, K_THR, "0.00001..0.1"), (r#"{"sr1_thr": 0.2}"#, K_THR, "0.00001..0.1"), (r#"{"sr1_log_thr": 0}"#, K_LOG, "0.00001..0.1"),
        (r#"{"sr1_preload": ""}"#, K_PRE, "a path"), (r#"{"sr1_model": 5}"#, K_MODEL, "a path"), (r#"{"sr1_model_sha256": "abc"}"#, K_SHA, "64 hex"), (r#"{"sr1_cap": 41}"#, "sr1_cap", "1..40"),
        (r#"{"sr1_limit": 0.51}"#, "sr1_limit", "0.03..0.5"), (r#"{"sr1_size": 1.5}"#, "sr1_size", "per-buy cap"), (r#"{"sr1_k": 0}"#, "sr1_k", "1..64"), (r#"{"sr1_max_windows": 17}"#, "sr1_max_windows", "1..16"),
        (r#"{"sr1_cooldown": 21}"#, "sr1_cooldown", "0..20"), (r#"{"sr1_botdepth": "live"}"#, "sr1_botdepth", "off | run"), (r#"{"sr1_rivalgate": "log"}"#, "sr1_rivalgate", "run | off"),
        (r#"{"sr1_max_vsol": 20}"#, "sr1_max_vsol", "30..120"), (r#"{"sr1_max_age": 5}"#, "sr1_max_age", "10..100000"), (r#"{"sr1_treshold": 0.001}"#, "sr1_treshold", "unknown SEER key")] {
        let c = parse(j).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    assert!(parse("[1]").is_err() && parse("{").is_err());
    // the defaults are the design's: the frozen CORE and WIDE thresholds, cap 3
    let (k, x) = (Keys::defaults(), x90::XKeys::defaults(3));
    assert_eq!((k.thr, k.log_thr, k.preload.as_str()), (0.0007987704455935, 0.0003680669760263, "/root/dip/sr1_tables.bin"));
    assert_eq!((x.cap, x.limit, x.size, x.k, x.max_windows, x.cooldown, x.max_fills, x.fee_cap, x.loss_cap), (3, 0.12, 250_000_000, None, 4, 2, 100, 300_000_000, 300_000_000));
    assert_eq!(X90::default().arms[SR1].k, x, "the frame's SEER keys start at these");
    // an input in a record: the shortest decimal that reads back as the same f32
    for v in [0.1f32, -1.0, 0.0, 3.0, 1.0e-7, 0.33333334, 123456.79, f32::MIN_POSITIVE, 16777216.0, -0.000123] {
        let j = f32j(v);
        assert_eq!(j.as_f64().map(|x| x as f32), Some(v), "{v} -> {j}");
        assert!(j.to_string().len() <= 24, "{j}");
    }
    assert!(f32j(f32::NAN).is_null());
}
use super::ps90_x::X90;

/// no key / "off": nothing; "live" is REFUSED in this build (the arm goes to / stays at log, with the reason); values that cannot be
/// used are refused and the old value stays; a change writes {"dip90": {changed keys}}; off drops the core and its ledger feeder
#[test]
fn dip90_sr1_absent_off_live_refused_and_changes() {
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // off with every other key: nothing written, nothing loaded, no BOUNCER core
    let mut c = Ctx::new("a1", &RE_ON);
    c.apply(r#""sr1": "off", "sr1_thr": 0.001, "sr1_cap": 4"#);
    assert_eq!(c.sr_own() + c.bn_own(), 0, "{:?} {:?}", c.recs, c.lines);
    assert!(!c.p.sr1.used && c.p.sr1.core.is_none() && c.p.bn1.core.is_none() && c.p.sr1_status().is_empty() && c.p.sr1_fs().is_none() && c.p.sr1_finish().is_none());
    c.p.sr1_apply(parse(r#"{"mc3": "off", "bn1": "off"}"#), "t");
    c.drain();
    assert!(c.sr_own() == 0 && !c.p.sr1.used);
    // "live": REFUSED aloud with the reason; the arm is at LOG
    c.apply(r#""sr1": "live""#);
    assert!(c.p.sr1_mode() == M3::Log && c.p.sr1.used && c.p.sr1.live_refused == 1 && !c.p.x90.arms[SR1].held);
    let rf = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == false).expect("the refusal");
    assert_eq!((rf["key"].as_str(), rf["kept"].as_str(), rf["dip90"].as_bool()), (Some("sr1"), Some("log"), Some(true)));
    assert!(rf["err"].as_str().unwrap().contains("LOG-ONLY") && rf["err"].as_str().unwrap().contains("38 of 137 inputs"), "{rf}");
    assert!(c.lines.iter().any(|l| l.contains("dip90: \"sr1\" live REFUSED") && l.contains("stays log")), "{:?}", c.lines);
    let ch = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == true).expect("the change record");
    assert_eq!((ch["dip90"]["sr1"].as_str(), ch["was"]["dip90"]["sr1"].as_str()), (Some("log"), Some("off")));
    assert!(c.lines.iter().any(|l| l.starts_with("  PRESEND LIVE LEDGER MODES dip90: sr1 \"off\" -> \"log\"") && l.contains("SEER LOG (a LOG-ONLY build: live is refused)")), "{:?}", c.lines);
    // again live: refused again, nothing else changes; nothing of it ever reaches the machinery
    c.recs.clear();
    c.apply(r#""sr1": "live""#);
    assert!(c.p.sr1_mode() == M3::Log && c.p.sr1.live_refused == 2 && c.ev("presend_live_ledger_mode").iter().all(|r| r["ok"] == false));
    assert!(!c.p.x90.any && c.p.armed.is_empty());
    // a change of values: one record with the changed keys only; a bad value is refused and the old one stays
    c.recs.clear();
    c.apply(r#""sr1": "log", "sr1_thr": 0.001, "sr1_cap": 4, "sr1_size": 0.3"#);
    let ch = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!(ch["dip90"], serde_json::json!({"sr1_thr": 0.001, "sr1_cap": 4, "sr1_size": 0.3}));
    assert_eq!(ch["was"]["dip90"], serde_json::json!({"sr1_thr": 0.0007987704455935, "sr1_cap": 3, "sr1_size": 0.25}));
    c.recs.clear();
    c.apply(r#""sr1": "log", "sr1_thr": 0.5, "sr1_cap": 4, "sr1_size": 0.3, "sr1_limit": 0.9"#);
    assert_eq!((c.p.sr1.k.thr, c.p.x90.arms[SR1].k.cap, c.p.x90.arms[SR1].k.size, c.p.x90.arms[SR1].k.limit), (0.001, 4, 300_000_000, 0.12), "the refused values keep the old ones");
    assert_eq!(c.ev("presend_live_ledger_mode").iter().filter(|r| r["ok"] == false).count(), 2);
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r["ok"] == false), "nothing changed: no change record");
    // the would-window's threshold is the lower one: sr1_log_thr above sr1_thr is refused
    c.recs.clear();
    c.apply(r#""sr1": "log", "sr1_thr": 0.0002"#);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == K_LOG && r["err"].as_str().unwrap().contains("above \"sr1_thr\"")), "{:?}", c.recs);
    assert_eq!((c.p.sr1.k.thr, c.p.sr1.k.log_thr), (0.0002, 0.0002));
    c.apply(r#""sr1": "log", "sr1_thr": 0.002, "sr1_log_thr": 0.001, "sr1_cap": 5, "sr1_limit": 0.1, "sr1_cooldown": 3"#);
    // the core takes the keys (windows opened from now)
    c.ticks(|p| p.sr1.core.is_some(), "the core did not come up");
    assert_eq!(c.core().p, sr::Params { thr: [0.001, 0.002], cap: 5, limit: 0.1, cooldown: 3 });
    assert!(c.p.bn1.core.is_some() && c.p.bn1.feeder, "the shared ledger's silent feeder");
    // an absent key goes back to its default
    c.apply(r#""sr1": "log""#);
    assert_eq!(c.core().p, sr::Params::default());
    assert_eq!(c.p.sr1_state()["sr1_thr"], 0.0007987704455935);
    // off: the core goes, and the feeder with it; nothing more is said but the change
    c.apply(r#""sr1": "off""#);
    assert!(c.p.sr1.core.is_none() && c.p.sr1_mode() == M3::Off && c.p.bn1.core.is_none() && !c.p.bn1.feeder);
    assert_eq!(c.bn_own(), 0, "BOUNCER never said a word");
}

/// GOLDEN (the dip63 parity tapes through the probe, r124's flags):
///  * no sr1 key = the dip63 digest (dip89 byte for byte)
///  * "sr1": "off" with every other sr1 key = the same digest
///  * "sr1": "log" = the same digest once SEER's own records / lines / status part / run_end key are cut: SEER in log changes no
///    decision AND its ledger feeder writes no BOUNCER record, field or line
///  * "sr1": "live" (refused: log) = the same
///  * "bn1": "log" + "sr1": "log" = the same digest once both arms' own parts are cut
#[test]
fn dip90_golden_sr1_absent_off_log_and_both_arms() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let (pre, bn_pre, bn_state) = (tmp("gold_pre", "bin"), bn_ledger_file("gold_bnpre"), tmp("gold_bnstate", "json"));
    std::fs::write(&pre, pre_bytes(500, std_events(), vec![])).unwrap();
    let all = format!(r#""sr1_thr": 0.0007987704455935, "sr1_log_thr": 0.0003680669760263, "sr1_cap": 3, "sr1_limit": 0.12, "sr1_size": 0.25, "sr1_k": 6, "sr1_max_windows": 4, "sr1_cooldown": 2,
        "sr1_exit_slots": 2, "sr1_exit_ms": 125, "sr1_botdepth": "off", "sr1_rivalgate": "run", "sr1_max_fills": 100, "sr1_fee_cap": 0.3, "sr1_loss_cap": 0.3, "sr1_max_vsol": 85, "sr1_max_age": 400,
        "sr1_preload": "{pre}""#);
    assert_eq!(all.matches("\"sr1_").count(), OWN.len() + x90::XSUF.len() - 2, "the golden names every SEER key but the two model keys");
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, fills0) = ra_digest(&p);
    assert_eq!(d0, DIP63_GOLDEN_RA, "no sr1 key: dip89 byte for byte");
    let p = golden_ra_lines(&with(&format!(r#""sr1": "off", {all}"#))).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip90 golden, sr1 off + every key: {n} lines, sha256 {d}");
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "\"sr1\": \"off\" with every other key: nothing written");
    let bn = format!(r#""bn1": "log", "bn1_preload": "{bn_pre}", "bn1_state": "{bn_state}""#);
    for (tag, keys, both) in [("log", format!(r#""sr1": "log", {all}"#), false), ("live (refused: log)", format!(r#""sr1": "live", {all}"#), false), ("log + bn1 log", format!(r#""sr1": "log", {all}, {bn}"#), true)] {
        let p = golden_ra_lines(&with(&keys)).unwrap();
        let (mut own, mut own_bn, mut notes) = (0usize, 0usize, 0usize);
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                let e = v["ev"].as_str().unwrap_or("");
                if e.starts_with("sr1_") || v["dip90"].as_object().is_some_and(|o| o.keys().all(|k| k.starts_with("sr1"))) || (v["dip90"] == true && v["key"].as_str().is_some_and(|k| k.starts_with("sr1"))) { own += 1; return None; }
                if both && (e.starts_with("bn1_") || v.get("dip90").is_some()) { own_bn += 1; return None; }
                assert!(!e.starts_with("bn1_") && v.get("dip90").is_none(), "{tag}: a BOUNCER / dip90 record that is not SEER's: {j}");
                assert!(v["kind"] != "sr1" && v["kind"] != "bn1", "{tag}: never a state arm's try or window on the machinery: {j}");
                if !both { assert!(v.get("bn1").is_none() && !j.contains("\"bn1"), "{tag}: the ledger feeder is silent: {j}"); return Some(l.clone()); }
                // (the field is cut out of the TEXT: a parse + print of the record would move float digits)
                match cut_key(j, "bn1") { Some(x) => { notes += 1; Some(format!("R {x}")) } None => Some(l.clone()) }
            } else if let Some(j) = l.strip_prefix("F ") {
                let mut x = cut_key(j, "dip90_seer").unwrap_or_else(|| j.to_string());
                if both { x = cut_key(&x, "dip90_bouncer").unwrap_or(x); } else { assert!(!x.contains("dip90_bouncer"), "{tag}: no BOUNCER part in run_end"); }
                Some(format!("F {x}"))
            } else if l.starts_with("L ") {
                if l.contains("PRESEND LIVE LEDGER MODES dip90") || l.starts_with("L   SEER") || l.starts_with("L SR1 status") { own += 1; return None; }
                if both && (l.starts_with("L   BOUNCER") || l.starts_with("L BN1 status")) { own_bn += 1; return None; }
                assert!(both || !(l.contains("BOUNCER") || l.contains("BN1")), "{tag}: the ledger feeder is silent: {l}");
                let mut x = l.clone();
                for part in [" | BN1 ", " | SR1 "] { if let Some(i) = x.find(part) { let rest = x[i + 3..].find(" | ").map(|k| x[i + 3 + k..].to_string()).unwrap_or_default(); x = format!("{}{rest}", &x[..i]); } }
                Some(x)
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip90 golden, sr1 {tag}: {n} lines after the cut ({own} SEER records / lines out, {own_bn} BOUNCER ones, the \"bn1\" field cut from {notes} arm records; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 2, "{tag}: its change record and line at least ({own})");
        assert!(!both || (own_bn >= 2 && notes >= 1), "{tag}: BOUNCER's own beside it ({own_bn}, {notes})");
        assert_eq!((arms, fills), (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "\"sr1\": {tag} must not change any other record");
    }
    for f in [&pre, &bn_pre, &bn_state, &format!("{bn_state}.new")] { let _ = std::fs::remove_file(f); }
}

/// LOG END TO END ON A REAL TOKEN (testdata/dip90/sr1_fix_txs.json: its 373 tape txs; sr1_fix_rows.json: the research's rows of its
/// candidate states). The engine in log mode, every tx through on_exec, against
///  (1) the offline driver (src/seer_run.rs: the parity replay's feed) on the same txs: the same candidate states, all 137 inputs and
///      the score BIT FOR BIT, the same would-windows / ends / paper dumps on both tracks;
///  (2) the research rows: the same candidate states and the token's own inputs (the 77 class (a) inputs) bit for bit.
/// (No preload: both sides run on empty tables, so the day-table / creator / bot-list inputs are equal and empty. Those are the tape
/// parity replay's proof.)
#[test]
fn dip90_sr1_log_end_to_end_on_the_real_token_fixture() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let fx: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip90/sr1_fix_txs.json")).expect("testdata/dip90/sr1_fix_txs.json")).unwrap();
    let want: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip90/sr1_fix_rows.json")).expect("testdata/dip90/sr1_fix_rows.json")).unwrap();
    let pk = |v: &serde_json::Value| -> Pk { bs58::decode(v.as_str().unwrap()).into_vec().unwrap().try_into().unwrap() };
    let mint = pk(&want["mint"]);
    struct T { slot: u64, idx: u64, mayhem: bool, payer: Pk, creates: Vec<CreateEvent>, rows: Vec<TradeEvent> }
    let txs: Vec<T> = fx.as_array().unwrap().iter().map(|t| T { slot: t["s"].as_u64().unwrap(), idx: t["i"].as_u64().unwrap(), mayhem: t["mh"] == 1, payer: pk(&t["p"]),
        creates: t["c"].as_array().unwrap().iter().map(|c| CreateEvent { mint: pk(&c[0]), bonding_curve: [0u8; 32], creator: pk(&c[1]), user: pk(&c[2]) }).collect(),
        rows: t["r"].as_array().unwrap().iter().map(|r| TradeEvent { mint: pk(&r[0]), user: pk(&r[1]), buy: r[2] == 1, sol: r[3].as_u64().unwrap(), tok: r[4].as_u64().unwrap(), vsol: r[5].as_u64().unwrap(), vtok: r[6].as_u64().unwrap(), fbps: 0, cbps: 0 }).collect() }).collect();
    assert!(txs.len() > 300 && txs.windows(2).all(|w| (w[0].slot, w[0].idx) <= (w[1].slot, w[1].idx)), "block order");
    let last = txs.last().unwrap().slot;
    // ---- (0) the engine: log mode, no preload file (EMPTY tables, an empty ledger), no T2 trigger (the whale threshold out of reach)
    let mut c = Ctx::new_p("fix", &[], arbx::presend::Params { whale_pct: 99.0, ..Default::default() });
    std::fs::remove_file(&c.pre).unwrap();
    c.on(r#""sr1": "log""#);
    assert!(!c.core().tables.loaded && c.p.bn1.feeder && c.led().events() == 0);
    c.p.sr1.core.as_mut().unwrap().trace = Some(Vec::new());
    let creator = txs[0].creates[0].creator;
    c.launches.insert(mint, snipe_build::launch_from_target(mint, creator));
    for t in &txs {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&t.slot.to_be_bytes()); sig[8..16].copy_from_slice(&t.idx.to_be_bytes()); sig[16] = 0x9B;
        c.exec(t.slot, t.idx, sig, t.payer, t.mayhem, t.rows.clone(), t.creates.clone());
    }
    c.exec(last + 1, 0, [0x9Cu8; 64], [0x77; 32], false, vec![], vec![]);
    assert!(c.ev("presend_live_arm").is_empty() && c.p.armed.is_empty(), "no T2 / RA window in this test: SEER's gate is never held by one");
    let eng: Vec<sr::Sample> = c.p.sr1.core.as_mut().unwrap().trace.take().unwrap();
    let (tx_us, slot_us) = (c.p.sr1.us_tx.pct(), c.p.sr1.us_slot.pct());
    // ---- (1) the offline driver on the same txs; a candidate opens its window unless the engine's gate would not (>= 100 SOL)
    let mut run = arbx::seer_run::Driver::new(sr::Core::new([0u8; 32], sr::Params::default(), sr::Model::embedded().unwrap(), sr::Tables::default()));
    run.sr.trace = Some(Vec::new());
    let (mut off, mut arms, mut ends, mut papers, mut skips): (Vec<sr::Sample>, Vec<(usize, u64, u64)>, Vec<(usize, u64, String, u64)>, Vec<(usize, u64, u64, bool)>, Vec<(usize, u64)>) = Default::default();
    let mut drain = |run: &mut arbx::seer_run::Driver, off: &mut Vec<sr::Sample>| {
        for o in std::mem::take(&mut run.out) {
            match o {
                sr::Out::Cand { mint, tr, st } => {
                    if st.vsol >= psrearm::RE_UNTRADE { if run.sr.deny(&mint, tr, "untradeable", false) { skips.push((tr, st.slot)); } }
                    else if let Some(w) = run.sr.open(&mint, tr) { arms.push((tr, w.id, st.slot)); }
                }
                sr::Out::End { tr, win, why, slot, .. } => ends.push((tr, win.id, why.to_string(), slot)),
                sr::Out::Paper(p) => papers.push((p.tr, p.slot, p.idx as u64, p.single)),
                sr::Out::Stay { .. } => {}
            }
        }
        off.append(run.sr.trace.as_mut().unwrap());
    };
    for t in &txs {
        let ct = arbx::tape90::CTx { slot: t.slot, idx: t.idx as u32, bt: 0, fee: 0, mayhem: t.mayhem, payer: t.payer,
            creates: t.creates.iter().map(|c| arbx::tape90::CCreate { mint: c.mint, creator: c.creator, user: c.user }).collect(),
            rows: t.rows.iter().map(|r| arbx::tape90::CRow { mint: r.mint, user: r.user, buy: r.buy, sol: r.sol, tok: r.tok, vsol: r.vsol, vtok: r.vtok }).collect() };
        run.tx(&ct, T12);
        drain(&mut run, &mut off);
    }
    run.tx(&arbx::tape90::CTx { slot: last + 1, idx: 0, bt: 0, fee: 0, mayhem: false, payer: [0x77; 32], creates: vec![], rows: vec![] }, T12);
    drain(&mut run, &mut off);
    // the same candidate states, inputs and scores: BIT FOR BIT
    assert_eq!(eng.len(), off.len(), "the same candidate states");
    let mut cells = 0usize;
    for (a, b) in eng.iter().zip(off.iter()) {
        assert_eq!((a.mint, a.slot, a.idx, a.np12, a.top), (b.mint, b.slot, b.idx, b.np12, b.top));
        for j in 0..sr::NF { assert!(a.x[j].to_bits() == b.x[j].to_bits(), "slot {} input {j} ({}): engine {} vs the offline driver {}", a.slot, sr::FEATURES[j], a.x[j], b.x[j]); cells += 1; }
        assert!(a.score.to_bits() == b.score.to_bits(), "slot {}: score {} vs {}", a.slot, a.score, b.score);
    }
    let (ec, oc) = (c.core(), &run.sr);
    assert_eq!((ec.n.states, ec.n.cands, ec.n.on, ec.n.windows, ec.n.papers, ec.n.papers_single, ec.n.txs, ec.n.rows), (oc.n.states, oc.n.cands, oc.n.on, oc.n.windows, oc.n.papers, oc.n.papers_single, oc.n.txs, oc.n.rows));
    assert_eq!(c.led().to_json(0), run.bn.led.to_json(0), "the feeder's ledger = the driver's");
    // the same would-windows, ends and paper dumps, per track, in the records
    let recs = |c: &Ctx, ev: [&str; 2]| -> Vec<Vec<serde_json::Value>> { (0..2).map(|tr| c.evm(ev[tr], &mint)).collect() };
    let (ra, re, rp, rs) = (recs(&c, ["sr1_arm", "sr1_thr_arm"]), recs(&c, ["sr1_window_end", "sr1_thr_window_end"]), recs(&c, ["sr1_paper", "sr1_thr_paper"]), recs(&c, ["sr1_skip", "sr1_thr_skip"]));
    for tr in 0..2 {
        assert_eq!(ra[tr].iter().map(|r| (r["cw"].as_u64().unwrap(), r["dec_slot"].as_u64().unwrap())).collect::<Vec<_>>(), arms.iter().filter(|a| a.0 == tr).map(|a| (a.1, a.2)).collect::<Vec<_>>(), "track {tr}: the windows");
        assert_eq!(re[tr].iter().map(|r| (r["cw"].as_u64().unwrap(), r["why"].as_str().unwrap().to_string(), r["slot"].as_u64().unwrap())).collect::<Vec<_>>(),
            ends.iter().filter(|a| a.0 == tr).map(|a| (a.1, a.2.clone(), a.3)).collect::<Vec<_>>(), "track {tr}: the ends");
        assert_eq!(rp[tr].iter().map(|r| (r["slot"].as_u64().unwrap(), r["idx"].as_u64().unwrap(), r["kind"] == "single")).collect::<Vec<_>>(), papers.iter().filter(|a| a.0 == tr).map(|a| (a.1, a.2, a.3)).collect::<Vec<_>>(), "track {tr}: the paper dumps");
        assert_eq!(rs[tr].iter().map(|r| r["slot"].as_u64().unwrap()).collect::<Vec<_>>(), skips.iter().filter(|a| a.0 == tr).map(|a| a.1).collect::<Vec<_>>(), "track {tr}: not armed (>= 100 SOL)");
        assert!(ra[tr].iter().all(|r| r["track"] == sr::TRACKS[tr] && r["mode"] == "log" && r["w"].is_null() && r["also"] == serde_json::json!([])));
    }
    assert!(!ra[0].is_empty() && !re[0].is_empty(), "the real token has would-windows at the frozen wide threshold");
    // an arm record's score, thresholds and inputs are the state's: "x" reads back as the same 137 f32 values
    let mut xs = 0usize;
    for r in ra[0].iter().chain(ra[1].iter()) {
        let s = eng.iter().find(|s| s.slot == r["dec_slot"].as_u64().unwrap()).expect("the arm's state");
        assert_eq!((r["score"].as_f64(), r["np12"].as_u64(), r["dec_idx"].as_u64()), (Some(s.score), Some(s.np12 as u64), Some(s.idx as u64)));
        assert_eq!((r["thr_log"].as_f64(), r["thr_live"].as_f64(), r["on"]["log"].as_bool()), (Some(sr::THR_WIDE), Some(sr::THR_CORE), Some(sr::is_on(s.score, sr::THR_WIDE))));
        assert_eq!(r["on"]["live"].as_bool(), Some(sr::is_on(s.score, sr::THR_CORE)));
        let x = r["x"].as_array().unwrap();
        assert_eq!(x.len(), sr::NF);
        for j in 0..sr::NF { assert!(x[j].as_f64().map(|v| v as f32) == Some(s.x[j]), "the record's x[{j}] {} vs {}", x[j], s.x[j]); xs += 1; }
    }
    // ---- (2) the research rows: the same candidate states (slot, block index of the slot's last tx) and the token's own inputs
    let rows = want["rows"].as_array().unwrap();
    assert_eq!(eng.iter().filter(|s| s.mint == mint).count(), eng.len());
    assert_eq!(eng.iter().map(|s| (s.slot, s.idx)).collect::<Vec<_>>(), rows.iter().map(|r| (r["slot"].as_u64().unwrap(), r["idx"].as_u64().unwrap() as u32)).collect::<Vec<_>>(), "the research's candidate states");
    assert_eq!(ec.n.states, want["state_samples_up_to"].as_u64().unwrap());
    let own: Vec<usize> = (0..=45).chain(48..=75).chain(103..=105).collect();
    let mut own_cells = 0usize;
    for (s, r) in eng.iter().zip(rows.iter()) {
        let x = r["x"].as_array().unwrap();
        for j in &own { let w = x[*j].as_f64().unwrap() as f32; assert!(s.x[*j] == w, "slot {} input {} ({}): {} vs the research's {}", s.slot, j, sr::FEATURES[*j], s.x[*j], w); own_cells += 1; }
    }
    eprintln!("dip90 SEER fixture (one real token, {} txs through on_exec): {} candidate states | engine = offline driver: {} input cells + {} scores bit-equal | engine = research rows: {} own-state input cells bit-equal | would-windows log / at sr1_thr: {} / {}, ends {} / {}, paper dumps {} / {}, not armed {} / {} | {} record inputs read back | added work p50 / p99: {:.1} / {:.1} us per tx, {:.1} / {:.1} us per slot end",
        txs.len(), eng.len(), cells, eng.len(), own_cells, ra[0].len(), ra[1].len(), re[0].len(), re[1].len(), rp[0].len(), rp[1].len(), rs[0].len(), rs[1].len(), xs, tx_us.0, tx_us.1, slot_us.0, slot_us.1);
    assert!(eng.len() >= 100 && cells == eng.len() * sr::NF && own_cells == eng.len() * 77);
    // nothing on the machinery; the status says the tables are empty and why
    assert!(!c.p.x90.any && c.p.sh.wins.lock().unwrap().is_empty());
    c.p.sr1.last_status = None;
    c.p.sr1_tick(0);
    c.drain();
    let st = c.ev("sr1_status").pop().unwrap();
    assert!(st["note"].as_str().unwrap().starts_with("EMPTY TABLES") && st["preload"]["ok"] == false && st["windows"].as_u64() == Some(ra[0].len() as u64) && st["at_thr"]["windows"].as_u64() == Some(ra[1].len() as u64), "{st}");
    assert_eq!(c.bn_own(), 0, "the ledger feeder is silent");
}

/// A synthetic token, the thresholds forced (its states are not the model's world): the two tracks' records, the paper dump with its
/// tag, superseded, the caps, the status, run_end
#[test]
fn dip90_sr1_log_windows_two_tracks_paper_superseded_caps_status() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("syn", &RE_ON);
    c.on(r#""sr1": "log""#);
    let pl_ = c.ev("sr1_preload").pop().expect("sr1_preload");
    assert_eq!((pl_["ok"].as_bool(), pl_["first"].as_bool(), pl_["day"].as_i64(), pl_["slot"].as_u64(), pl_["events"].as_u64(), pl_["wallets"].as_u64(), pl_["good"].as_u64(), pl_["ledger"]["taken"].as_u64(), pl_["ledger"]["feeder_made"].as_bool()),
        (Some(true), Some(true), Some(DAY), Some(500), Some(9), Some(3), Some(2), Some(9), Some(true)));
    assert!(c.lines.iter().any(|l| l.contains("SEER TABLES loaded: PKT day 20802 slot 500 (9 ledger events of 3 wallets, 2 good")), "{:?}", c.lines);
    let md = c.ev("sr1_model").pop().expect("sr1_model");
    assert_eq!((md["ok"].as_bool(), md["embedded"].as_bool(), md["sha256"].as_str(), md["trees"].as_u64(), md["inputs"].as_u64()), (Some(true), Some(true), Some(sr::MODEL_SHA256), Some(400), Some(137)));
    assert!(c.lines.iter().any(|l| l.contains("SEER MODEL: embedded")));
    // the would-window's track only: every candidate state is ON at "sr1_log_thr"
    c.force(-1.0, 1.0e9);
    let mut z = c.token(90, 1000, &[]);
    let mut tk = c.token(1, 1000, &[(X, 8.0), (Y, 3.0)]);
    assert!(c.ev("sr1_arm").is_empty(), "the decision is the END of the slot");
    c.clock(&mut z, 1001, 1001);
    assert!(c.evm("sr1_arm", &z.mint).is_empty(), "no holder of the filler token can drop its price 12%: never a candidate");
    let arm = c.evm("sr1_arm", &tk.mint).pop().expect("a would-window at the first tx of the next slot");
    assert_eq!((arm["mode"].as_str(), arm["track"].as_str(), arm["w"].is_null(), arm["cw"].as_u64(), arm["dec_slot"].as_u64(), arm["armed_slot"].as_u64(), arm["en_slot"].as_u64(), arm["cap"].as_u64(), arm["limit"].as_f64(), arm["size"].as_u64()),
        (Some("log"), Some("log"), true, Some(1), Some(1000), Some(1001), Some(1003), Some(3), Some(0.12), Some(250_000_000)));
    assert_eq!((arm["on"]["log"].as_bool(), arm["on"]["live"].as_bool(), arm["top"][0].as_str(), arm["x"].as_array().map(|x| x.len()), arm["also"].clone()), (Some(true), Some(false), Some(b58(&X).as_str()), Some(137), serde_json::json!([])));
    assert!(arm["np12"].as_u64().unwrap() >= 1 && arm["score"].as_f64().is_some() && arm["x"][107] == 12, "np12, the score, the PKT hour of the test clock: {}", arm["x"][107]);
    assert_eq!((arm["would"]["create_slot"].as_bool(), arm["would"]["age_slots"].as_u64()), (Some(true), Some(0)));
    assert!(arm["caps"]["max_vsol"].is_null() && arm["caps"]["max_age"].is_null(), "no cap key: none in force");
    assert!(c.evm("sr1_thr_arm", &tk.mint).is_empty() && c.p.armed.is_empty() && c.p.sh.wins.lock().unwrap().is_empty() && c.ev("presend_live_arm").is_empty() && !c.p.x90.any, "nothing on the machinery");
    // from now both thresholds pass: the open would-window stays (its own values), the window live would arm opens at the next ON state
    c.force(-1.0, -1.0);
    let e = tk.sell_tok(Y, pct(1.0)); c.tx(1002, 4, vec![e], vec![]);
    c.clock(&mut z, 1003, 1003);
    assert_eq!(c.core().window(&tk.mint, sr::LOG).map(|w| (w.states, w.en_slot())), Some((2, 1005)));
    let ta = c.evm("sr1_thr_arm", &tk.mint).pop().expect("sr1_thr_arm");
    assert_eq!((ta["track"].as_str(), ta["dec_slot"].as_u64(), ta["armed_slot"].as_u64(), ta["on"]["live"].as_bool()), (Some("live"), Some(1002), Some(1003), Some(true)));
    assert_eq!(c.evm("sr1_arm", &tk.mint).len(), 1);
    // X dumps its 8% at slot 1004: a paper dump on both tracks (one sell tx >= 12%: "single"), by one of the three largest holders
    let d = tk.sell_tok(X, pct(8.0)); c.tx(1004, 7, vec![d.clone()], vec![]);
    for (ev, cw, lag2) in [("sr1_paper", 1u64, true), ("sr1_thr_paper", 2, true)] {
        let pp = c.evm(ev, &tk.mint).pop().unwrap_or_else(|| panic!("{ev}"));
        assert_eq!((pp["cw"].as_u64(), pp["w"].is_null(), pp["slot"].as_u64(), pp["idx"].as_u64(), pp["seller"].as_str(), pp["kind"].as_str(), pp["seller_is_holder"].as_bool(), pp["vpost"].as_u64(), pp["nth"].as_u64()),
            (Some(cw), true, Some(1004), Some(7), Some(b58(&X).as_str()), Some("single"), Some(true), Some(d.vsol), Some(1)), "{ev}");
        assert!(pp["drop"].as_f64().unwrap() >= 0.12 && pp["behind"]["sellers2"].as_u64() == Some(1) && pp["lag2"].as_bool() == Some(lag2) && pp["score"].as_f64().is_some(), "{pp}");
    }
    // the end of slot 1004: nobody can drop the price 12% any more: no candidate = OFF: both windows end; the would-window's record
    // carries the armed slots for the common paper
    c.clock(&mut z, 1005, 1005);
    let we = c.evm("sr1_window_end", &tk.mint).pop().expect("sr1_window_end");
    assert_eq!((we["why"].as_str(), we["track"].as_str(), we["cw"].as_u64(), we["w"].is_null(), we["lo"].as_u64(), we["hi"].as_u64(), we["dec_slot"].as_u64(), we["states"].as_u64(), we["papers"].as_u64(), we["drop"].as_f64(), we["size"].as_u64()),
        (Some("off"), Some("log"), Some(1), true, Some(1001), Some(1004), Some(1000), Some(2), Some(1), Some(0.12), Some(250_000_000)));
    assert!(we["score0"].as_f64().is_some() && we["score_max"].as_f64() >= we["score0"].as_f64() && we["core_states"].as_u64().is_some());
    let wt = c.evm("sr1_thr_window_end", &tk.mint).pop().expect("sr1_thr_window_end");
    assert_eq!((wt["why"].as_str(), wt["track"].as_str(), wt["cw"].as_u64(), wt["lo"].as_u64(), wt["hi"].as_u64(), wt["papers"].as_u64()), (Some("off"), Some("live"), Some(2), Some(1003), Some(1004), Some(1)));
    assert!(ps70_paper::wanted("sr1_window_end") && !ps70_paper::wanted("sr1_thr_window_end"), "the common paper reads the would-window only");
    // the dump is an event of the SHARED ledger (BOUNCER's core feeds it silently): resolved two slots later
    c.clock(&mut z, 1006, 1006);
    assert_eq!(c.led().look0(&X, 1006).0, 1);
    assert_eq!(c.led().look0(&G, 1006), (3, 3), "the preload's events are in the shared ledger");
    // the status record and line; the 60 s line's part; the filter state
    c.p.sr1.last_status = None;
    c.p.sr1_tick(1006);
    c.drain();
    let st = c.ev("sr1_status").pop().unwrap();
    assert_eq!((st["mode"].as_str(), st["windows"].as_u64(), st["open"].as_u64(), st["paper"]["dumps"].as_u64(), st["paper"]["single"].as_u64(), st["paper"]["by_holder"].as_u64(), st["ends"]["off"].as_u64(), st["at_thr"]["windows"].as_u64(), st["at_thr"]["papers"].as_u64()),
        (Some("log"), Some(1), Some(0), Some(1), Some(1), Some(1), Some(1), Some(1), Some(1)));
    assert!(st["live_refused"].as_str().unwrap().contains("LOG-ONLY") && st["note"].is_null() && st["preload"]["ok"] == true && st["preload"]["day"] == DAY && st["model"]["embedded"] == true, "{st}");
    assert!(st["preload_age_slots"].as_u64().is_some() && st["preload_loads"] == 1);
    assert!(st["speed_us"]["tx_p99"].as_f64().is_some() && st["speed_us"]["slot_end_p99"].as_f64().is_some() && st["ledger_feed_us"]["tx_p99"].as_f64().is_some() && st["keys"]["sr1_cap"] == 3 && st["keys"]["sr1"] == "log");
    assert!(st["core"]["tokens"].as_u64() == Some(2) && st["core"]["cands"].as_u64().unwrap() >= 2 && st["core"]["on"].as_u64().unwrap() >= 2 && st["evictions"]["ovf_tokens"] == 0 && st["ledger"]["feeder"] == true, "{st}");
    assert!(st["live"]["arms"] == 0 && st["live"]["tries"] == 0 && st["live"]["fills"] == 0);
    assert!(c.lines.iter().any(|l| l.starts_with("SR1 status: LOG (live refused: a LOG-ONLY build) | tables day 20802 slot 500")), "{:?}", c.lines.last());
    assert!(c.p.status().contains(" | SR1 LOG: windows 1 papers 1 at thr 1 / 1") && c.p.sr1_fs().unwrap()["sr1"] == "log", "{}", c.p.status());
    // a T2 / re-arm window arming on a token ends SEER's would-windows on it "superseded"
    let t2 = c.token(2, 1010, &[(X, 8.0)]);
    c.clock(&mut z, 1011, 1011);
    assert!(c.evm("sr1_arm", &t2.mint).len() == 1 && c.evm("sr1_thr_arm", &t2.mint).len() == 1);
    c.p.sr1_superseded(&t2.mint);
    c.drain();
    assert_eq!((c.evm("sr1_window_end", &t2.mint).pop().unwrap()["why"].as_str(), c.evm("sr1_thr_window_end", &t2.mint).pop().unwrap()["why"].as_str()), (Some("superseded"), Some("superseded")));
    assert!(c.core().window(&t2.mint, sr::LOG).is_none() && c.core().window(&t2.mint, sr::LIVE).is_none());
    // a token without launch accounts: not armed, ONE sr1_skip per track for its run of ON states
    let mut t3 = Tk::new(3);
    let dev = t3.buy(CREATOR, S / 2); c.tx(1012, 1, vec![dev], vec![t3.create()]);
    let e = t3.buy_tok(X, pct(8.0)); c.tx(1012, 2, vec![e], vec![]);
    c.clock(&mut z, 1013, 1013);
    let e = t3.buy(Y, S / 100); c.tx(1013, 3, vec![e], vec![]);
    c.clock(&mut z, 1014, 1014);
    let sk = c.evm("sr1_skip", &t3.mint);
    assert_eq!(sk.len(), 1, "one record per reason per run of ON states: {sk:?}");
    assert_eq!((sk[0]["why"].as_str(), sk[0]["detail"].as_str(), sk[0]["waits"].as_bool(), sk[0]["track"].as_str()), (Some("blocked_launch"), Some("no_launch_accounts"), Some(false), Some("log")));
    assert!(c.evm("sr1_thr_skip", &t3.mint).len() == 1 && c.evm("sr1_arm", &t3.mint).is_empty());
    // part 4, the caps (sr1_max_age / sr1_max_vsol): a token above one is not armed
    c.apply(r#""sr1": "log", "sr1_max_age": 10"#);
    c.force(-1.0, 1.0e9);
    let mut t4 = c.token(4, 1020, &[(X, 8.0)]);
    c.clock(&mut z, 1021, 1021);
    assert_eq!(c.evm("sr1_arm", &t4.mint).len(), 1, "age 0: armed");
    assert_eq!(c.evm("sr1_arm", &t4.mint)[0]["caps"]["max_age"], 10);
    c.clock(&mut z, 1022, 1030);
    assert_eq!(c.evm("sr1_window_end", &t4.mint).pop().map(|r| (r["why"].as_str().map(String::from), r["hi"].as_u64())), Some((Some("lapsed".into()), Some(1023))), "no trade for sr1_cap slots: lapsed");
    let e = t4.buy(Y, S / 100); c.tx(1040, 3, vec![e], vec![]);
    c.clock(&mut z, 1041, 1041);
    assert_eq!(c.evm("sr1_skip", &t4.mint).pop().map(|r| r["why"].as_str().map(String::from)), Some(Some("max_age".into())), "age 20 > 10");
    c.apply(r#""sr1": "log", "sr1_max_vsol": 30"#);
    c.force(-1.0, 1.0e9);
    let e = t4.buy(Y, S / 100); c.tx(1042, 3, vec![e], vec![]);
    c.clock(&mut z, 1043, 1043);
    assert_eq!(c.evm("sr1_skip", &t4.mint).pop().map(|r| r["why"].as_str().map(String::from)), Some(Some("max_vsol".into())), "a reserve above 30 SOL");
    // the run's end: the open windows end "stopped"; run_end's part
    c.apply(r#""sr1": "log""#);
    c.force(-1.0, 1.0e9);
    let t5 = c.token(5, 1050, &[(X, 8.0)]);
    c.clock(&mut z, 1051, 1051);
    assert_eq!(c.core().open_windows(sr::LOG), 1);
    let fin = c.p.finish(1100, None);
    c.drain();
    let f = &fin["dip90_seer"];
    assert_eq!((f["mode"].as_str(), f["windows"].as_u64(), f["not_armed"]["blocked_launch"].as_u64(), f["not_armed"]["max_age"].as_u64(), f["ends"]["stopped"].as_u64(), f["paper"]["dumps"].as_u64(), f["at_thr"]["windows"].as_u64(), f["feeder"].as_bool()),
        (Some("log"), Some(4), Some(1), Some(1), Some(1), Some(1), Some(2), Some(true)), "{f}");
    assert_eq!(c.evm("sr1_window_end", &t5.mint).pop().unwrap()["why"], "stopped");
    assert!(fin.get("dip90_bouncer").is_none() && c.bn_own() == 0, "the ledger feeder is silent to the end");
    // by hand: the test's records as a journal file for the monitor (DIP90_SR1_JOURNAL=<file>)
    if let Ok(p) = std::env::var("DIP90_SR1_JOURNAL") {
        let mut s = String::new();
        for r in &c.recs { s.push_str(&r.to_string()); s.push('\n'); }
        s.push_str(&serde_json::json!({"ev": "run_end", "dip90_seer": fin["dip90_seer"], "t": arbx::feeds::clock::now_ns()}).to_string()); s.push('\n');
        std::fs::write(&p, s).unwrap();
    }
}

/// THE SHARED LEDGER: with "bn1" absent a BOUNCER core feeds it silently for SEER; BOUNCER coming on beside SEER takes the SAME core
/// (its own file merges in: nothing doubled) and going off leaves it as the feeder again; "also" on the two arms' arm records
#[test]
fn dip90_sr1_feeder_and_both_arms() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // (no T2 trigger in this test: a 7% buy after the create slot would be one, and its window would take the token from both arms)
    let mut c = Ctx::new_p("fd", &RE_ON, arbx::presend::Params { whale_pct: 99.0, ..Default::default() });
    c.on(r#""sr1": "log""#);
    assert!(c.p.bn1.core.is_some() && c.p.bn1.feeder && !c.p.bn1.used && c.p.bn1_mode() == M3::Off && c.p.bn1.fed_from == 0);
    c.force(-1.0, 1.0e9);
    let mut z = c.token(90, 1000, &[]);
    assert_eq!(c.p.bn1.fed_from, 1000, "the first slot the feeder was fed");
    // G is GOOD in the shared ledger (SEER's preload carries its events); it holds 8%: BOUNCER's rule is ON, but BOUNCER is off: silent
    let mut tk = c.token(1, 1000, &[(G, 8.0)]);
    c.clock(&mut z, 1001, 1001);
    assert_eq!(c.evm("sr1_arm", &tk.mint).pop().expect("sr1_arm")["also"], serde_json::json!([]));
    let d = tk.sell_tok(G, pct(8.0)); c.tx(1002, 7, vec![d], vec![]);
    c.clock(&mut z, 1003, 1005);
    assert_eq!(c.led().look0(&G, 1005).0, 4, "the feeder resolved G's dump into the shared ledger");
    assert_eq!(c.bn_own(), 0, "no BOUNCER record, field or line: {:?}", c.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("bn1"))).collect::<Vec<_>>());
    assert!(c.p.bn1_status().is_empty() && c.p.bn1_fs().is_none());
    // BOUNCER comes on (log) beside SEER: the same core, no longer a feeder; its own ledger file merges in (the same events: not doubled)
    c.apply(r#""sr1": "log", "bn1": "log""#);
    c.ticks(|p| p.bn1.pre_info.is_some(), "BOUNCER's ledger file was not taken");
    assert!(!c.p.bn1.feeder && c.p.bn1.used && c.p.bn1_mode() == M3::Log);
    let bp = c.ev("bn1_preload").pop().expect("bn1_preload");
    assert_eq!((bp["ok"].as_bool(), bp["merged"].as_u64()), (Some(true), Some(0)), "its 9 events were in the shared ledger already: {bp}");
    assert_eq!((c.led().look0(&G, 1005).0, c.led().look0(&G2, 1005), c.led().look0(&BAD, 1005)), (4, (3, 3), (3, 0)));
    c.force(-1.0, 1.0e9);
    // both arms would-arm the same token at the same slot end: BOUNCER's hook runs first: SEER's record says "also": ["bn1"]
    let t2 = c.token(2, 1010, &[(G2, 8.0)]);
    c.clock(&mut z, 1011, 1011);
    let (ba, sa) = (c.evm("bn1_arm", &t2.mint).pop().expect("bn1_arm"), c.evm("sr1_arm", &t2.mint).pop().expect("sr1_arm"));
    assert_eq!((ba["also"].clone(), sa["also"].clone(), ba["dec_slot"].as_u64(), sa["dec_slot"].as_u64()), (serde_json::json!([]), serde_json::json!(["bn1"]), Some(1010), Some(1010)));
    // SEER has its window first (X is no good dumper); then G2 buys 7%: BOUNCER's window opens: its record says "also": ["sr1"]
    let mut t3 = c.token(3, 1020, &[(X, 8.0)]);
    c.clock(&mut z, 1021, 1021);
    assert!(c.evm("sr1_arm", &t3.mint).len() == 1 && c.evm("bn1_arm", &t3.mint).is_empty());
    let e = t3.buy_tok(G2, pct(7.0)); c.tx(1021, 5, vec![e], vec![]);
    c.clock(&mut z, 1022, 1022);
    assert!(c.ev("presend_live_arm").is_empty(), "no T2 window: {:?}", c.ev("presend_live_arm"));
    assert_eq!(c.evm("bn1_arm", &t3.mint).pop().expect("bn1_arm")["also"], serde_json::json!(["sr1"]));
    // BOUNCER goes off: its windows end, its ledger is saved, and the core STAYS as SEER's feeder (the ledger is not lost)
    c.recs.clear();
    c.apply(r#""sr1": "log""#);
    assert!(c.p.bn1_mode() == M3::Off && c.p.bn1.core.is_some() && c.p.bn1.feeder, "the feeder again");
    assert!(c.ev("bn1_window_end").iter().any(|r| r["why"] == "stopped") && c.ev("bn1_save").iter().any(|r| r["ok"] == true));
    assert_eq!((c.led().look0(&G, 1022).0, c.led().look0(&G2, 1022)), (4, (3, 3)));
    c.force(-1.0, 1.0e9);
    c.recs.clear(); c.lines.clear();
    let t4 = c.token(4, 1030, &[(G2, 8.0)]);
    c.clock(&mut z, 1031, 1031);
    assert!(c.evm("sr1_arm", &t4.mint).len() == 1 && c.ev("bn1_arm").is_empty() && c.ev("bn1_save").is_empty(), "silent again");
    // SEER off: its core goes, and the feeder with it
    c.apply(r#""sr1": "off""#);
    assert!(c.p.sr1.core.is_none() && c.p.bn1.core.is_none() && !c.p.bn1.feeder && c.p.bn1.fed_from == 0);
    assert!(c.ev("sr1_window_end").iter().any(|r| r["why"] == "stopped"));
}

/// THE PRELOAD: a missing file = EMPTY tables + why (SEER stays in LOG); the file arriving = a first load (the core starts again with
/// it); a new mtime = the HOT RELOAD (tables merged, the ledger takes the file's events before the engine's own first slot); a refused
/// reload leaves everything in memory
#[test]
fn dip90_sr1_preload_missing_late_reload_and_refused() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("pl", &RE_ON);
    std::fs::remove_file(&c.pre).unwrap();
    c.on(r#""sr1": "log""#);
    let p0 = c.ev("sr1_preload").pop().expect("sr1_preload");
    assert_eq!((p0["ok"].as_bool(), p0["first"].as_bool(), p0["in_use"].as_bool(), p0["ledger"]["feeder_made"].as_bool()), (Some(false), Some(true), Some(false), Some(true)), "{p0}");
    assert!(c.lines.iter().any(|l| l.contains("SEER TABLES NOT loaded") && l.contains("EMPTY tables")), "{:?}", c.lines);
    assert!(!c.core().tables.loaded && c.p.sr1_mode() == M3::Log && c.p.sr1.pre_errs == 1);
    c.p.sr1.last_status = None; c.p.sr1_tick(0); c.drain();
    let st = c.ev("sr1_status").pop().unwrap();
    assert!(st["note"].as_str().unwrap().starts_with("EMPTY TABLES") && st["preload"]["ok"] == false, "{st}");
    // the engine runs on meanwhile (a window on the empty tables)
    c.force(-1.0, 1.0e9);
    let mut z = c.token(90, 1000, &[]);
    let t1 = c.token(1, 1000, &[(X, 8.0)]);
    c.clock(&mut z, 1001, 1001);
    assert_eq!(c.evm("sr1_arm", &t1.mint).len(), 1);
    // THE FILE ARRIVES: a first load: the core starts again with its tables (its open windows end "stopped"); the ledger takes the
    // file's events and keeps its own newer ones
    std::fs::write(&c.pre, pre_bytes(500, std_events(), vec![[0x83u8; 32]])).unwrap();
    c.reload(|p| p.sr1.core.as_ref().is_some_and(|k| k.tables.loaded), "the arrived file was not loaded");
    let p1 = c.ev("sr1_preload").pop().unwrap();
    assert_eq!((p1["ok"].as_bool(), p1["first"].as_bool(), p1["slot"].as_u64(), p1["ledger"]["taken"].as_u64(), p1["ledger"]["feeder_made"].as_bool(), p1["loads"].as_u64()), (Some(true), Some(true), Some(500), Some(9), Some(false), Some(2)), "{p1}");
    assert_eq!(c.evm("sr1_window_end", &t1.mint).pop().unwrap()["why"], "stopped");
    assert!(c.core().tables.r83.contains(&[0x83u8; 32]) && c.core().tables.wm_slot == 500 && c.core().tokens() == 0, "a new core on the file's tables");
    assert_eq!((c.led().look0(&G, 2000), c.led().look0(&BAD, 2000)), ((3, 3), (3, 0)));
    assert!(c.p.sr1.model_info.as_ref().unwrap()["embedded"] == true && c.ev("sr1_model").len() == 1, "the model is resolved once");
    // the engine's own events from now: Y dumps 8% of a new token at slot 1012 (after the file's slot, at / after the feeder's first slot)
    c.force(-1.0, 1.0e9);
    let mut t2 = c.token(2, 1010, &[(Y, 8.0)]);
    c.clock(&mut z, 1011, 1011);
    let d = t2.sell_tok(Y, pct(8.0)); c.tx(1012, 3, vec![d], vec![]);
    c.clock(&mut z, 1013, 1015);
    assert_eq!(c.led().look0(&Y, 1015).0, 1);
    let own = c.p.bn1.fed_from;
    assert_eq!(own, 1000);
    // THE HOT RELOAD (a new mtime): G2's events gone from the file, X's three old ones new, one of Y AFTER the engine's own first slot
    // (not taken: the engine's own feed is the truth from there), a new bot list
    let mut evs = [ev3(G, true), ev3(BAD, false), ev3(X, true)].concat();
    evs.push((Y, Ev { slot: 1005, fl: O0, b32: 0.05, hold: 3 }));
    std::fs::write(&c.pre, pre_bytes(1008, evs, vec![[0x84u8; 32]])).unwrap();
    set_mtime(&c.pre, 10);
    c.reload(|p| p.sr1.pre_loads == 3, "the new file was not reloaded");
    let p2 = c.ev("sr1_preload").pop().unwrap();
    assert_eq!((p2["ok"].as_bool(), p2["first"].as_bool(), p2["slot"].as_u64(), p2["ledger"]["taken"].as_u64(), p2["ledger"]["kept"].as_u64()), (Some(true), Some(false), Some(1008), Some(9), Some(1)), "{p2}");
    assert!(p2["apply_ms"].as_f64().is_some() && c.lines.iter().any(|l| l.contains("SEER TABLES RELOADED: PKT day 20802 slot 1008")), "{:?}", c.lines);
    assert!(c.core().tables.r83.contains(&[0x84u8; 32]) && !c.core().tables.r83.contains(&[0x83u8; 32]) && c.core().tables.wm_slot == 1008);
    assert!(c.core().tracked(&t2.mint), "a reload keeps the core and its tokens");
    assert_eq!((c.led().look0(&G, 2000), c.led().look0(&X, 2000), c.led().look0(&G2, 2000).0, c.led().look0(&Y, 2000).0), ((3, 3), (3, 3), 0, 1), "the file's older events in, the engine's own kept");
    // A REFUSED RELOAD (a cut file): the tables and the ledger in memory stay; the status keeps saying the tables in use
    let good = std::fs::read(&c.pre).unwrap();
    std::fs::write(&c.pre, &good[..good.len() - 7]).unwrap();
    set_mtime(&c.pre, 20);
    c.reload(|p| p.sr1.pre_loads == 4, "the cut file was not looked at");
    let p3 = c.ev("sr1_preload").pop().unwrap();
    assert_eq!((p3["ok"].as_bool(), p3["first"].as_bool(), p3["in_use"].as_bool()), (Some(false), Some(false), Some(true)), "{p3}");
    assert!(c.lines.iter().any(|l| l.contains("SEER TABLES NOT reloaded") && l.contains("the tables in memory stay")));
    assert!(c.core().tables.wm_slot == 1008 && c.core().tables.loaded && c.led().look0(&X, 2000) == (3, 3) && c.p.sr1.pre_info.as_ref().unwrap()["slot"] == 1008 && c.p.sr1.pre_errs == 2);
    // the same file looked at again: nothing is read (the mtime is the one taken)
    c.p.sr1.pre_looked = None; c.p.sr1_tick(0); c.p.sr1_tick(0);
    assert!(c.p.sr1.pre_loads == 4);
}

/// the ledger's adoption on the main loop (the file's part prebuilt on the loader thread) = src/seer_pre.rs apply_ledger
#[test]
fn dip90_sr1_adopt_equals_apply_ledger() {
    let live = || {
        let mut l = Ledger::default();
        for (w, e) in [ev3(G, true), ev3(Y, false)].concat() { l.push(w, e); }
        for s in [900u64, 1100, 1200] { l.push(Y, Ev { slot: s, fl: O0, b32: 0.03, hold: 2 }); }
        l.st.events = 77; l.st.pruned = 3;
        l
    };
    let mut evs = [ev3(G, true), ev3(G2, true)].concat();
    evs.push((X, Ev { slot: 950, fl: 0, b32: -0.1, hold: 1 }));
    evs.push((X, Ev { slot: 990, fl: O0, b32: 0.1, hold: 1 }));
    let pre = Preload::from_bytes(&pre_bytes(1000, evs, vec![])).unwrap();
    for own_from in [u64::MAX, 1000, 940] {
        let mut a = live();
        let (taken, kept) = pre.apply_ledger(&mut a, own_from);
        let mut b = live();
        let mut file = Ledger::default();
        let t2 = pre.apply_ledger(&mut file, own_from).0;
        let k2 = adopt(&mut b, file, |e| e.slot >= own_from || e.slot > pre.slot);
        assert_eq!((taken, kept), (t2, k2), "own_from {own_from}");
        assert_eq!(a.to_json(0), b.to_json(0), "own_from {own_from}");
        assert_eq!((a.st.events, a.st.pruned, a.st.resolved, a.newest, a.wallets(), a.events()), (b.st.events, b.st.pruned, b.st.resolved, b.newest, b.wallets(), b.events()));
        for w in [G, G2, X, Y] { assert_eq!(a.get(&w).cloned().unwrap_or_default(), b.get(&w).cloned().unwrap_or_default()); }
    }
}

/// THE MODEL FILE ("sr1_model" + "sr1_model_sha256", read at the start only): a wrong sha256 -> refused aloud, the embedded model
/// stays; the right one -> the file is the run's model; a later change of either key is refused; one key without the other is refused
#[test]
fn dip90_sr1_model_file() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mf = tmp("model", "json");
    std::fs::write(&mf, sr::MODEL_JSON).unwrap();
    let bad = "0".repeat(64);
    // a wrong sha256
    let mut c = Ctx::new("m1", &RE_ON);
    c.on(&format!(r#""sr1": "log", "sr1_model": "{mf}", "sr1_model_sha256": "{bad}""#));
    let rf = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["key"] == K_MODEL).expect("the refusal");
    assert!(rf["ok"] == false && rf["err"].as_str().unwrap().contains("sha256 is") && rf["kept"] == "the embedded model", "{rf}");
    assert!(c.lines.iter().any(|l| l.contains("\"sr1_model\" REFUSED") && l.contains("the embedded model stays")) && c.lines.iter().any(|l| l.contains("SEER MODEL: embedded")));
    let md = c.ev("sr1_model").pop().unwrap();
    assert!(md["ok"] == true && md["embedded"] == true && md["refused"].as_str().is_some() && md["path"].is_null() && c.core().model.embedded, "{md}");
    assert_eq!(c.p.sr1_state()["sr1_model"], mf.as_str(), "the keys as the start read them");
    // the right sha256: the file is the run's model
    let mut c = Ctx::new("m2", &RE_ON);
    c.on(&format!(r#""sr1": "log", "sr1_model": "{mf}", "sr1_model_sha256": "{}""#, sr::MODEL_SHA256));
    let md = c.ev("sr1_model").pop().unwrap();
    assert!(md["ok"] == true && md["embedded"] == false && md["path"] == mf.as_str() && md["sha256"] == sr::MODEL_SHA256 && md["refused"].is_null() && !c.core().model.embedded, "{md}");
    assert!(c.lines.iter().any(|l| l.contains("SEER MODEL: the file")) && c.ev("presend_live_ledger_mode").iter().all(|r| r["ok"] == true));
    // a later change of a model key: refused (read at the start only); the keys' state stays the start's
    c.recs.clear();
    c.apply(&format!(r#""sr1": "log", "sr1_model": "{mf}", "sr1_model_sha256": "{bad}""#));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == K_SHA && r["err"].as_str().unwrap().contains("read at the start only")), "{:?}", c.recs);
    assert_eq!(c.p.sr1_state()["sr1_model_sha256"], sr::MODEL_SHA256);
    c.recs.clear();
    c.apply(r#""sr1": "log""#);
    assert_eq!(c.ev("presend_live_ledger_mode").iter().filter(|r| r["ok"] == false).count(), 2, "both keys gone: both refused: {:?}", c.recs);
    assert!(!c.core().model.embedded);
    // one key without the other
    let mut c = Ctx::new("m3", &RE_ON);
    c.on(&format!(r#""sr1": "log", "sr1_model": "{mf}""#));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == K_MODEL && r["err"].as_str().unwrap().contains("needs \"sr1_model_sha256\"")) && c.core().model.embedded);
    let _ = std::fs::remove_file(&mf);
}

/// THE REAL FILES, by hand on the build host (never in the suite: #[ignore]):
///   DIP90_SR1_PRE=<an sr1_tables.bin> [DIP90_SR1_PRE2=<a newer one>] cargo test --release --bin snipe_engine dip90_sr1_real_files -- --ignored --nocapture
/// (1) the FIRST LOAD of a real tables file: what the loader thread takes and what the main loop takes; (2) BOUNCER's real fixture
/// (testdata/dip90/anchor_r140.json: 4,567 tape txs of 21 tokens of r140) through on_exec with SEER in log on those tables: the added
/// work per tx / per slot end, SEER's own and the ledger feeder's; (3) the HOT RELOAD of the newer file: its time on the main loop
#[test]
#[ignore]
fn dip90_sr1_real_files_timing() {
    let Ok(p1) = std::env::var("DIP90_SR1_PRE") else { eprintln!("dip90 SEER real files: DIP90_SR1_PRE is not set: nothing run"); return };
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = SR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new_p("real", &[], arbx::presend::Params { whale_pct: 99.0, ..Default::default() });
    std::fs::copy(&p1, &c.pre).unwrap();
    c.on(r#""sr1": "log""#);
    let p = c.ev("sr1_preload").pop().unwrap();
    assert!(p["ok"] == true && c.core().tables.loaded, "{p}");
    eprintln!("dip90 SEER real files (1) FIRST LOAD {p1}: {} bytes, PKT day {} slot {}, counts {} | the loader thread {} ms | THE MAIN LOOP {} ms | shared ledger: {} wallets {} events",
        p["bytes"], p["day"], p["slot"], p["counts"], p["load_ms"], p["apply_ms"], c.led().wallets(), c.led().events());
    assert_eq!(c.led().events() as u64, p["events"].as_u64().unwrap());
    // the clock: two PKT days after the file's own (the fixture's slots are later than the file's)
    c.p.sr1.t_fix = Some((p["day"].as_i64().unwrap() + 2) as f64 * 86400.0 - 18_000.0 + 12.0 * 3600.0);
    let fx: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip90/anchor_r140.json")).expect("testdata/dip90/anchor_r140.json")).unwrap();
    let pk = |v: &serde_json::Value| -> Pk { bs58::decode(v.as_str().unwrap()).into_vec().unwrap().try_into().unwrap() };
    let txs = fx["txs"].as_array().unwrap();
    let t0 = Instant::now();
    for t in txs {
        let (slot, idx) = (t["s"].as_u64().unwrap(), t["i"].as_u64().unwrap());
        let creates: Vec<CreateEvent> = t["c"].as_array().unwrap().iter().map(|c| CreateEvent { mint: pk(&c[0]), bonding_curve: [0u8; 32], creator: pk(&c[1]), user: pk(&c[2]) }).collect();
        for cr in &creates { c.launches.insert(cr.mint, snipe_build::launch_from_target(cr.mint, cr.creator)); }
        let rows: Vec<TradeEvent> = t["r"].as_array().unwrap().iter().map(|r| TradeEvent { mint: pk(&r[0]), user: pk(&r[1]), buy: r[2] == 1, sol: r[3].as_u64().unwrap(), tok: r[4].as_u64().unwrap(), vsol: r[5].as_u64().unwrap(), vtok: r[6].as_u64().unwrap(), fbps: 95, cbps: 30 }).collect();
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x9D;
        c.exec(slot, idx, sig, pk(&t["p"]), t["mh"] == 1, rows, creates);
        c.recs.retain(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("sr1_")));
        c.lines.clear();
    }
    let wall = t0.elapsed().as_secs_f64();
    c.p.sr1.last_status = None; c.p.sr1_tick(0); c.drain();
    let st = c.ev("sr1_status").pop().unwrap();
    eprintln!("dip90 SEER real files (2) {} real txs through on_exec in {:.2} s (the whole probe, records and all): SEER's added work {} | the ledger feeder's {} | core {} | would-windows {} (at sr1_thr {}), not armed {}, paper dumps {} | bounds {}",
        txs.len(), wall, st["speed_us"], st["ledger_feed_us"], st["core"], st["windows"], st["at_thr"]["windows"], st["not_armed"], st["paper"]["dumps"], st["evictions"]);
    assert!(st["core"]["states"].as_u64().unwrap() > 0 && st["note"].is_null());
    if let Ok(p2) = std::env::var("DIP90_SR1_PRE2") {
        std::fs::copy(&p2, &c.pre).unwrap();
        set_mtime(&c.pre, 10);
        c.reload(|p| p.sr1.pre_loads == 2, "the newer file was not reloaded");
        let r = c.ev("sr1_preload").pop().unwrap();
        assert!(r["ok"] == true && r["first"] == false, "{r}");
        eprintln!("dip90 SEER real files (3) HOT RELOAD {p2}: {} bytes, PKT day {} slot {} | the loader thread {} ms | THE MAIN LOOP {} ms (the tables' merge + the ledger's adoption: taken {}, kept {}) | shared ledger now: {} wallets {} events",
            r["bytes"], r["day"], r["slot"], r["load_ms"], r["apply_ms"], r["ledger"]["taken"], r["ledger"]["kept"], c.led().wallets(), c.led().events());
    }
}
