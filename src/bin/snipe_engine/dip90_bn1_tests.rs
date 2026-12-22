// =====================================================================================================================
// dip90 BOUNCER engine tests (ps90_bn1.rs + ps90_x.rs; the pure core's own tests: src/bouncer.rs, src/dumpled.rs, src/slotarm.rs)
//  * the keys: ranges, refusals (a misspelled bn1_* key, bots_min without the run's list, ra_mult without the arm), THE HOLD, a dry
//    run / a run without the re-arm refuses live, the change record {"dip90": {changed keys}}
//  * no key / "off": nothing at all; THE GOLDEN: absent and off = dip89's digest; log (and a first-read live: HELD) = the same digest
//    once BOUNCER's own records / lines / fields are cut (no decision moved)
//  * LOG end to end through on_exec: the ledger's preload, a would-window (bn1_arm), its paper dump, its end, the status, the save;
//    the not-armed reasons; the ledger on the T2 / RA arm records; the RA size tier
//  * LIVE: a window = a re-arm-path window tagged bn1 (its own size / limit / k, the sender's registry); try -> fill -> position ->
//    exit -> sell -> close -> realized, all "kind": "bn1" / " [bn1]", the re-arm's own counters untouched; the budgets back to log;
//    superseded by T2 and by RA; the deferral (our position / token account: the state waits and arms when clear); max_windows;
//    lapsed; the own exit keys
//  * THE ENGINE ANCHOR on real data (testdata/dip90/anchor_r140.json: tape txs of tokens the real run r140 wrote dump records
//    on): the engine in log mode writes the SAME ledger as the offline replay's feed, and every journal dump of the fixture is in it
// =====================================================================================================================
use super::*;
use super::ps90_bn1::*;
use super::ps90_x::{self as x90, BN1};
use super::ps55_mh1::{Kv, M3};
use super::super::dip65_tests::{golden_ra_lines, ra_digest, cut_key, CTL_R124ISH, DIP63_GOLDEN_RA};
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::dumpled::{Ev, Ledger, O0};
/// the probe's output (records / lines): not the core's `Out`
type POut = pslive::Out;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
/// the good dumper (3 of 3 bounced in the preload), a second good one, a bad one (3 events, none bounced), wallets without a ledger
const G: Pk = [0xA1u8; 32];
const G2: Pk = [0xA2u8; 32];
const BAD: Pk = [0xBDu8; 32];
const X: Pk = [0xE1u8; 32];
const Y: Pk = [0xE2u8; 32];
static BN_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];

fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), 1_000_000_000) }
fn tmp(tag: &str) -> String { std::env::temp_dir().join(format!("dip90_bn1_{}_{tag}.json", std::process::id())).display().to_string() }
/// a ledger file: G and G2 good (3 of 3), BAD (0 of 3), at old slots
fn ledger_file(tag: &str) -> String {
    let mut l = Ledger::default();
    for (w, b) in [(G, true), (G2, true), (BAD, false)] { for s in [100u64, 200, 300] { l.push(w, Ev { slot: s, fl: if b { O0 } else { 0 }, b32: 0.0, hold: -1 }); } }
    let p = tmp(tag);
    std::fs::write(&p, l.to_json(1)).unwrap();
    p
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

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<POut>, launches: HashMap<Pk, Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, cmds: Vec<Cmd>, seq: u64,
    pre: String, state: String }
impl Ctx {
    fn new(tag: &str, extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(cfg, USER);
        let mut c = Ctx { p, atx, orx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), seq: 0, pre: ledger_file(&format!("{tag}_pre")), state: tmp(&format!("{tag}_state")) };
        c.drain();
        c
    }
    /// the control keys: `keys` (JSON members) + the test's ledger files
    fn apply(&mut self, keys: &str) {
        let j = format!(r#"{{{keys}, "bn1_preload": "{}", "bn1_state": "{}"}}"#, self.pre, self.state);
        self.p.bn1_apply(parse(&j), "t");
        self.drain();
    }
    /// the arm on (log), its ledger loaded
    fn on(&mut self, keys: &str) {
        self.apply(keys);
        for _ in 0..300 { self.p.bn1_tick(0); if self.p.bn1.core.is_some() { self.drain(); return; } std::thread::sleep(Duration::from_millis(10)); }
        panic!("the ledger did not load");
    }
    /// log first (the first read), then live: not held
    fn live(&mut self, keys: &str) { self.on(&format!(r#""bn1": "log"{}{keys}"#, if keys.is_empty() { "" } else { ", " })); self.apply(&format!(r#""bn1": "live"{}{keys}"#, if keys.is_empty() { "" } else { ", " })); assert_eq!(self.p.bn1_mode(), M3::Live); }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x90;
        if let Some(m) = trades.first().map(|t| t.mint).or_else(|| creates.first().map(|c| c.mint)) { sig[17..49].copy_from_slice(&m); }
        self.tx_sig(slot, idx, sig, [0x77; 32], trades, creates);
    }
    fn tx_sig(&mut self, slot: u64, idx: u64, sig: [u8; 64], payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    fn attempt(&mut self, w: u64, mint: Pk, slot: u64) -> [u8; 64] {
        self.seq += 1;
        let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&self.seq.to_be_bytes()); sg[8] = 0x90; sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w, n: self.seq as u32, mint, sig: sg, tag: pl::PS_TAG | (0xD90A << 32) | self.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
            tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        sg
    }
    fn fill(&mut self, tk: &mut Tk, sig: [u8; 64], slot: u64, idx: u64, sol: u64) -> TradeEvent {
        let e = tk.buy(USER, sol);
        self.tx_sig(slot, idx, sig, USER, vec![e.clone()], vec![]);
        e
    }
    fn drain(&mut self) {
        for o in self.orx.try_iter() { match o { POut::Rec(v) => self.recs.push(v), POut::Line(l) => self.lines.push(l) } }
        self.cmds.extend(self.p.take_cmds());
    }
    fn tick(&mut self, slot: u64) { self.p.tick(slot, None); self.drain(); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn evm(&self, k: &str, m: &Pk) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k && r["mint"] == b58(m).as_str()).cloned().collect() }
    /// a token: its create (slot s0, the dev's 0.5 SOL buy), then the create-slot buys of `ins` ((wallet, % of supply): create-slot
    /// insiders, never T2 triggers)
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
    fn core(&self) -> &arbx::bouncer::Core { self.p.bn1.core.as_ref().expect("the core runs") }
    fn x(&self) -> &x90::XArm { &self.p.x90.arms[BN1] }
}
impl Drop for Ctx { fn drop(&mut self) { let _ = std::fs::remove_file(&self.pre); let _ = std::fs::remove_file(&self.state); let _ = std::fs::remove_file(format!("{}.new", self.state)); } }
fn sold(c: Option<u64>, sigs: &[&str], qty: u64) -> SellOut {
    SellOut { sold_at: c, sigs: sigs.iter().map(|s| (s.to_string(), true, 1_200_000)).collect(), last: None, attempts: sigs.len() as u32, last_qty: (qty, true), first_send_us: None }
}

#[test]
fn dip90_bn1_ctl_parse() {
    let c = parse(r#"{"toolmark": "log", "mc3": "live"}"#).unwrap();
    assert!(!c.any && c.mode == Kv::Absent && c.errs.is_empty());
    let c = parse(r#"{"bn1": "live", "bn1_hold_pct": 8.0, "bn1_first_slots": 60, "bn1_bots_min": 1, "bn1_cap": 3, "bn1_limit": 0.12, "bn1_size": 0.25, "bn1_k": 6, "bn1_max_windows": 4,
        "bn1_cooldown": 2, "bn1_exit_slots": 2, "bn1_exit_ms": 125, "bn1_preload": "/x/l.json", "bn1_state": "/x/s.json", "bn1_botdepth": "run", "bn1_rivalgate": "off", "bn1_max_fills": 100,
        "bn1_fee_cap": 0.3, "bn1_loss_cap": 0.3, "bn1_ra_mult": 2.0, "bn1_max_vsol": 85, "bn1_max_age": 400}"#).unwrap();
    assert!(c.any && c.errs.is_empty() && c.mode == Kv::Val(M3::Live), "{:?}", c.errs);
    assert_eq!(c.vals.iter().filter(|v| matches!(v.1, Kv::Val(_))).count(), OWN.len() + x90::XSUF.len(), "the test names every BOUNCER key");
    for (j, k, why) in [(r#"{"bn1": "on"}"#, "bn1", "off | log | live"), (r#"{"bn1_hold_pct": 1.9}"#, K_HOLD, "2..50"), (r#"{"bn1_hold_pct": 51}"#, K_HOLD, "2..50"), (r#"{"bn1_first_slots": 0}"#, K_FIRST, "1..1000"),
        (r#"{"bn1_bots_min": 21}"#, K_BOTS, "0..20"), (r#"{"bn1_cap": 41}"#, "bn1_cap", "1..40"), (r#"{"bn1_limit": 0.02}"#, "bn1_limit", "0.03..0.5"), (r#"{"bn1_limit": 0.51}"#, "bn1_limit", "0.03..0.5"),
        (r#"{"bn1_size": 3}"#, "bn1_size", "0.001..2"), (r#"{"bn1_size": 1.5}"#, "bn1_size", "per-buy cap"), (r#"{"bn1_k": 0}"#, "bn1_k", "1..64"), (r#"{"bn1_max_windows": 17}"#, "bn1_max_windows", "1..16"),
        (r#"{"bn1_cooldown": 21}"#, "bn1_cooldown", "0..20"), (r#"{"bn1_exit_slots": 0}"#, "bn1_exit_slots", "1..64"), (r#"{"bn1_exit_ms": 10}"#, "bn1_exit_ms", "25..60000"),
        (r#"{"bn1_botdepth": "live"}"#, "bn1_botdepth", "off | run"), (r#"{"bn1_rivalgate": "log"}"#, "bn1_rivalgate", "run | off"), (r#"{"bn1_max_fills": 0}"#, "bn1_max_fills", "1..100000"),
        (r#"{"bn1_fee_cap": 0}"#, "bn1_fee_cap", "0.001..100"), (r#"{"bn1_ra_mult": 3.5}"#, K_MULT, "1..3"), (r#"{"bn1_ra_mult": 0.5}"#, K_MULT, "1..3"), (r#"{"bn1_preload": ""}"#, K_PRE, "a path"),
        (r#"{"bn1_max_vsol": 20}"#, "bn1_max_vsol", "30..120"), (r#"{"bn1_max_age": 5}"#, "bn1_max_age", "10..100000"),
        (r#"{"bn1_holdpct": 6}"#, "bn1_holdpct", "unknown BOUNCER key")] {
        let c = parse(j).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    assert!(parse("[1]").is_err() && parse("{").is_err());
    // the defaults are the design's
    let (k, x) = (Keys::defaults(), x90::XKeys::defaults(10));
    assert_eq!((k.hold_pct, k.first_slots, k.bots_min, k.preload.as_str(), k.state.as_str(), k.ra_mult), (6.0, 60, 0, "/root/dip/bn1_ledger.json", "/root/dip/bn1_state.json", None));
    assert_eq!((x.cap, x.limit, x.size, x.k, x.max_windows, x.cooldown, x.exit_slots, x.exit_ms), (10, 0.12, 250_000_000, None, 4, 2, None, None));
    assert_eq!((x.bd_run, x.rg_run, x.max_fills, x.fee_cap, x.loss_cap, x.max_vsol, x.max_age), (false, true, 100, 300_000_000, 300_000_000, None, None));
}

/// no key / "off": nothing; the first-read live is HELD; a dry run and a run without the re-arm refuse live; values that cannot be used
/// are refused and the old value stays; a change writes {"dip90": {changed keys}}
#[test]
fn dip90_bn1_absent_off_held_refusals_and_changes() {
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // off with every other key: nothing written, nothing loaded
    let mut c = Ctx::new("a1", &RE_ON);
    c.apply(r#""bn1": "off", "bn1_hold_pct": 8.0, "bn1_cap": 3"#);
    let own = |c: &Ctx| c.recs.iter().filter(|r| r["ev"].as_str().is_some_and(|e| e.starts_with("bn1_")) || r.get("dip90").is_some()).count() + c.lines.iter().filter(|l| l.contains("dip90") || l.contains("BOUNCER") || l.contains("BN1")).count();
    assert_eq!(own(&c), 0, "{:?} {:?}", c.recs, c.lines);
    assert!(!c.p.bn1.used && c.p.bn1.core.is_none() && c.p.bn1_status().is_empty() && c.p.bn1_fs().is_none() && c.p.bn1_finish().is_none());
    c.p.bn1_apply(parse(r#"{"mc3": "off"}"#), "t");
    c.drain();
    assert!(own(&c) == 0 && !c.p.bn1.used);
    // bn1_ra_mult without the arm: refused aloud (it needs the ledger)
    c.p.bn1_apply(parse(r#"{"bn1_ra_mult": 2.0}"#), "t");
    c.drain();
    assert!(c.p.bn1.used && c.p.bn1.k.ra_mult.is_none());
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == K_MULT && r["dip90"] == true) && c.lines.iter().any(|l| l.contains("dip90: \"bn1_ra_mult\" REFUSED")), "{:?}", c.lines);
    // the first read says live: HELD at log; log releases; live goes live
    let mut c = Ctx::new("a2", &RE_ON);
    c.apply(r#""bn1": "live""#);
    assert!(c.x().held && c.p.bn1_mode() == M3::Log);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["err"] == "held") && c.lines.iter().any(|l| l.contains("is HELD")));
    let ch = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == true).expect("the change record");
    assert_eq!((ch["dip90"]["bn1"].as_str(), ch["was"]["dip90"]["bn1"].as_str()), (Some("log"), Some("off")));
    assert!(c.lines.iter().any(|l| l.starts_with("  PRESEND LIVE LEDGER MODES dip90: bn1 \"off\" -> \"log\"") && l.contains("BOUNCER LOG [live HELD]")), "{:?}", c.lines);
    c.apply(r#""bn1": "log""#);
    c.apply(r#""bn1": "live""#);
    assert!(!c.x().held && c.p.bn1_mode() == M3::Live);
    // a change of values: one record with the changed keys only; a bad value is refused and the old one stays
    c.recs.clear();
    c.apply(r#""bn1": "live", "bn1_hold_pct": 8.0, "bn1_cap": 3, "bn1_size": 0.3"#);
    let ch = c.ev("presend_live_ledger_mode").pop().unwrap();
    assert_eq!(ch["dip90"], serde_json::json!({"bn1_hold_pct": 8.0, "bn1_cap": 3, "bn1_size": 0.3}));
    assert_eq!(ch["was"]["dip90"], serde_json::json!({"bn1_hold_pct": 6.0, "bn1_cap": 10, "bn1_size": 0.25}));
    c.recs.clear();
    c.apply(r#""bn1": "live", "bn1_hold_pct": 80, "bn1_cap": 3, "bn1_size": 0.3, "bn1_limit": 0.9"#);
    assert_eq!((c.p.bn1.k.hold_pct, c.x().k.cap, c.x().k.size, c.x().k.limit), (8.0, 3, 300_000_000, 0.12), "the refused values keep the old ones");
    assert_eq!(c.ev("presend_live_ledger_mode").iter().filter(|r| r["ok"] == false).count(), 2);
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r["ok"] == false), "nothing changed: no change record");
    // bots_min > 0 needs the run's BOT DEPTH list
    c.apply(r#""bn1": "live", "bn1_bots_min": 1"#);
    assert!(c.p.bn1.k.bots_min == 0 && c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == K_BOTS && r["ok"] == false));
    // an absent key goes back to its default; off drops the core and says nothing more
    c.apply(r#""bn1": "log""#);
    assert_eq!((c.p.bn1.k.hold_pct, c.x().k.cap, c.x().k.size), (6.0, 10, 250_000_000));
    c.apply(r#""bn1": "off""#);
    assert!(c.p.bn1.core.is_none() && c.p.bn1_mode() == M3::Off);
    // a dry run refuses live; so does a run without the re-arm
    let mut c = Ctx::new("a3", &["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-dry"]);
    c.apply(r#""bn1": "log""#);
    c.apply(r#""bn1": "live""#);
    if c.p.cfg.dry { assert!(c.p.bn1_mode() == M3::Log && c.lines.iter().any(|l| l.contains("a dry run")), "{:?}", c.lines); }
    let mut c = Ctx::new("a4", &[]);
    c.apply(r#""bn1": "log""#);
    c.apply(r#""bn1": "live""#);
    assert!(c.p.bn1_mode() == M3::Log && c.lines.iter().any(|l| l.contains("--presend-live-rearm on was not given")), "{:?}", c.lines);
}

/// GOLDEN (the dip63 parity tapes through the probe, r124's flags):
///  * no bn1 key = the dip63 digest (dip89 byte for byte)
///  * "bn1": "off" with every other bn1 key = the same digest (nothing written, nothing loaded, no ledger work)
///  * "bn1": "log", and "live" at the first read (HELD at log) = the same digest once BOUNCER's own records / lines / status part /
///    run_end key and the "bn1" field of the T2 / RA arm records are cut: BOUNCER in log changes no decision
#[test]
fn dip90_golden_bn1_absent_off_log_and_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let (pre, state) = (ledger_file("gold_pre"), tmp("gold_state"));
    let all = format!(r#""bn1_hold_pct": 6.0, "bn1_first_slots": 60, "bn1_bots_min": 0, "bn1_cap": 10, "bn1_limit": 0.12, "bn1_size": 0.25, "bn1_k": 6, "bn1_max_windows": 4, "bn1_cooldown": 2,
        "bn1_exit_slots": 2, "bn1_exit_ms": 125, "bn1_botdepth": "off", "bn1_rivalgate": "run", "bn1_max_fills": 100, "bn1_fee_cap": 0.3, "bn1_loss_cap": 0.3, "bn1_max_vsol": 85, "bn1_max_age": 400,
        "bn1_preload": "{pre}", "bn1_state": "{state}""#);
    assert_eq!(all.matches("\"bn1_").count(), OWN.len() + x90::XSUF.len() - 1, "the golden names every BOUNCER key but bn1_ra_mult");
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, fills0) = ra_digest(&p);
    assert_eq!(d0, DIP63_GOLDEN_RA, "no bn1 key: dip89 byte for byte");
    let p = golden_ra_lines(&with(&format!(r#""bn1": "off", {all}"#))).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip90 golden, bn1 off + every key: {n} lines, sha256 {d}");
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "\"bn1\": \"off\" with every other key: nothing written");
    for mode in ["log", "live"] {
        let p = golden_ra_lines(&with(&format!(r#""bn1": "{mode}", {all}"#))).unwrap();
        let (mut own, mut notes) = (0usize, 0usize);
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"].as_str().is_some_and(|e| e.starts_with("bn1_")) || v.get("dip90").is_some() { own += 1; return None; }
                assert!(v["kind"] != "bn1", "log / held: never a BOUNCER try or window on the machinery: {j}");
                // the field is cut out of the TEXT (a parse + print of the record would move float digits)
                match cut_key(j, "bn1") { Some(x) => { notes += 1; Some(format!("R {x}")) } None => Some(l.clone()) }
            } else if let Some(j) = l.strip_prefix("F ") {
                Some(format!("F {}", cut_key(j, "dip90_bouncer").unwrap_or_else(|| j.to_string())))
            } else if l.starts_with("L ") {
                if l.contains("PRESEND LIVE LEDGER MODES dip90") || l.starts_with("L   BOUNCER") || l.starts_with("L BN1 status") { own += 1; return None; }
                let mut x = l.clone();
                if let Some(i) = x.find(" | BN1 ") { let rest = x[i + 3..].find(" | ").map(|k| x[i + 3 + k..].to_string()).unwrap_or_default(); x = format!("{}{rest}", &x[..i]); }
                Some(x)
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip90 golden, bn1 {mode}: {n} lines after the cut ({own} BOUNCER records / lines out, the \"bn1\" field cut from {notes} arm records; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}");
        assert!(own >= 2 && notes >= 1, "{mode}: its change record and line at least, its ledger field on the arm records ({own}, {notes})");
        assert_eq!((arms, fills), (arms0, fills0));
        assert_eq!(d, DIP63_GOLDEN_RA, "\"bn1\": \"{mode}\" must not change any other record");
    }
    for f in [&pre, &state, &format!("{state}.new")] { let _ = std::fs::remove_file(f); }
}

/// LOG end to end through on_exec: the preload, a would-window on a good holder's bag, its paper dump, its end, the status, the save
#[test]
fn dip90_bn1_log_end_to_end() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("log", &RE_ON);
    c.on(r#""bn1": "log""#);
    let pl_ = c.ev("bn1_preload").pop().expect("bn1_preload");
    assert_eq!((pl_["ok"].as_bool(), pl_["wallets"].as_u64(), pl_["events"].as_u64(), pl_["good"].as_u64(), pl_["slot"].as_u64()), (Some(true), Some(3), Some(9), Some(2), Some(300)));
    assert!(c.lines.iter().any(|l| l.contains("BOUNCER LEDGER loaded: 3 wallets, 9 events, 2 good wallets")), "{:?}", c.lines);
    let mut z = c.token(90, 1000, &[]);
    // G (good) holds 8% from the create slot; BAD holds 9% (not good: never the holder); X has no ledger
    let mut tk = c.token(1, 1000, &[(G, 8.0), (BAD, 9.0), (X, 3.0)]);
    assert!(c.ev("bn1_arm").is_empty(), "the decision is the END of the slot");
    c.clock(&mut z, 1001, 1001);
    let arm = c.evm("bn1_arm", &tk.mint).pop().expect("a would-window at the first tx of the next slot");
    assert_eq!((arm["mode"].as_str(), arm["w"].is_null(), arm["cw"].as_u64(), arm["dec_slot"].as_u64(), arm["armed_slot"].as_u64(), arm["en_slot"].as_u64()), (Some("log"), true, Some(1), Some(1000), Some(1001), Some(1010)));
    assert_eq!((arm["holder"]["w"].as_str(), arm["holder"]["led"].clone(), arm["holder"]["first"].as_u64(), arm["cap"].as_u64(), arm["limit"].as_f64(), arm["size"].as_u64(), arm["n_hold"].as_u64()),
        (Some(b58(&G).as_str()), serde_json::json!([3, 3]), Some(0), Some(10), Some(0.12), Some(250_000_000), Some(1)));
    assert!((arm["holder"]["pct"].as_f64().unwrap() - 8.0).abs() < 1e-3);
    assert_eq!((arm["would"]["create_slot"].as_bool(), arm["would"]["age_slots"].as_u64()), (Some(true), Some(0)), "the T2 rules' verdicts are on the record, never a decision");
    // nothing on the machinery: no sender window, nothing armed, no presend_live_arm
    assert!(c.p.armed.is_empty() && c.p.sh.wins.lock().unwrap().is_empty() && c.ev("presend_live_arm").is_empty() && !c.p.x90.any);
    // it stays ON through a small trade (the window's last slot moves); X's 3% sell is no paper dump
    let e = tk.sell_tok(X, pct(3.0)); c.tx(1002, 4, vec![e], vec![]);
    c.clock(&mut z, 1003, 1003);
    assert_eq!(c.core().window(&tk.mint).map(|w| (w.states, w.en_slot())), Some((2, 1012)));
    assert!(c.ev("bn1_paper").is_empty());
    // G dumps its 8% at slot 1004: a paper dump (>= 12% price drop) by the holder, 2 slots after the last state: lag-2
    let d = tk.sell_tok(G, pct(8.0)); c.tx(1004, 7, vec![d.clone()], vec![]);
    let pp = c.evm("bn1_paper", &tk.mint).pop().expect("bn1_paper");
    assert_eq!((pp["cw"].as_u64(), pp["w"].is_null(), pp["slot"].as_u64(), pp["idx"].as_u64(), pp["seller"].as_str(), pp["seller_is_holder"].as_bool(), pp["seller_led"].clone(), pp["vpost"].as_u64()),
        (Some(1), true, Some(1004), Some(7), Some(b58(&G).as_str()), Some(true), serde_json::json!([3, 3]), Some(d.vsol)));
    assert!(pp["drop"].as_f64().unwrap() >= 0.12 && pp["vpre"].as_u64().unwrap() > d.vsol);
    assert_eq!((pp["kind"].as_str(), pp["behind"]["sellers2"].as_u64()), (Some("single"), Some(1)));
    assert!((pp["behind"]["sell_drop"].as_f64().unwrap() - pp["drop"].as_f64().unwrap() * 100.0).abs() < 1e-2 && pp["cum_drop"].as_f64().unwrap() >= pp["drop"].as_f64().unwrap());
    assert_eq!((pp["dec_slot"].as_u64(), pp["st1"].as_u64(), pp["st2"].as_u64(), pp["lag2"].as_bool(), pp["nth"].as_u64()), (Some(1000), Some(1002), Some(1002), Some(true), Some(1)));
    // the end of slot 1004: G holds nothing: OFF -> the window ends; its record carries the armed slots for the common paper
    c.clock(&mut z, 1005, 1005);
    let we = c.evm("bn1_window_end", &tk.mint).pop().expect("bn1_window_end");
    assert_eq!((we["why"].as_str(), we["cw"].as_u64(), we["w"].is_null(), we["lo"].as_u64(), we["hi"].as_u64(), we["dec_slot"].as_u64(), we["states"].as_u64(), we["papers"].as_u64(), we["drop"].as_f64(), we["size"].as_u64()),
        (Some("off"), Some(1), true, Some(1001), Some(1004), Some(1000), Some(2), Some(1), Some(0.12), Some(250_000_000)));
    assert!(arbx_paper_wanted("bn1_window_end"), "the common paper's tee lets it through");
    // the dump is a ledger event of G: resolved two slots later (no buy-back: not bounced), so G is 3 of 4 now
    c.clock(&mut z, 1006, 1006);
    assert_eq!(c.core().led.look0(&G, 1006), (4, 3));
    // the status record and line; the 60 s line's part; the filter state
    c.p.bn1.last_status = None;
    c.p.bn1_tick(1006);
    c.drain();
    let st = c.ev("bn1_status").pop().unwrap();
    assert_eq!((st["mode"].as_str(), st["windows"].as_u64(), st["paper"]["dumps"].as_u64(), st["paper"]["lag2"].as_u64(), st["paper"]["by_holder"].as_u64(), st["ends"]["off"].as_u64(), st["core"]["events"].as_u64()),
        (Some("log"), Some(1), Some(1), Some(1), Some(1), Some(1), Some(1)));
    assert!(st["speed_us"]["tx_p99"].as_f64().is_some() && st["ledger"]["wallets"].as_u64() == Some(3) && st["keys"]["bn1_cap"] == 10);
    assert!(c.lines.iter().any(|l| l.starts_with("BN1 status: LOG | ledger 3 wallets 10 events")), "{:?}", c.lines.last());
    assert!(c.p.status().contains(" | BN1 LOG: windows 1 papers 1 live arms 0 fills 0") && c.p.bn1_fs().unwrap()["bn1"] == "log");
    // a token without launch accounts: not armed, one bn1_skip for its run of ON states
    let mut t2 = Tk::new(2);
    let dev = t2.buy(CREATOR, S / 2); c.tx(1010, 1, vec![dev], vec![t2.create()]);
    let e = t2.buy_tok(G2, pct(7.0)); c.tx(1010, 2, vec![e], vec![]);
    c.clock(&mut z, 1011, 1011);
    let e = t2.buy(Y, S / 100); c.tx(1011, 3, vec![e], vec![]);
    c.clock(&mut z, 1012, 1012);
    let sk = c.evm("bn1_skip", &t2.mint);
    assert_eq!(sk.len(), 1, "one record per reason per run of ON states: {sk:?}");
    assert_eq!((sk[0]["why"].as_str(), sk[0]["detail"].as_str(), sk[0]["waits"].as_bool(), sk[0]["holder"].as_str()), (Some("blocked_launch"), Some("no_launch_accounts"), Some(false), Some(b58(&G2).as_str())));
    assert!(c.evm("bn1_arm", &t2.mint).is_empty());
    // part 4, the caps: a token older than bn1_max_age / with a reserve above bn1_max_vsol at the state is not armed
    c.apply(r#""bn1": "log", "bn1_max_age": 10, "bn1_first_slots": 500"#);
    let mut t3 = c.token(3, 1020, &[(G, 8.0)]);
    c.clock(&mut z, 1021, 1021);
    assert_eq!(c.evm("bn1_arm", &t3.mint).len(), 1, "age 0: armed");
    let d = t3.sell_tok(G, pct(3.0)); c.tx(1022, 3, vec![d], vec![]);
    c.clock(&mut z, 1023, 1023);
    assert_eq!(c.evm("bn1_window_end", &t3.mint).pop().map(|r| r["why"].as_str().map(String::from)), Some(Some("off".into())));
    let e = t3.buy_tok(G, pct(3.0)); c.tx(1040, 3, vec![e], vec![]);
    c.clock(&mut z, 1041, 1041);
    assert_eq!(c.evm("bn1_skip", &t3.mint).pop().map(|r| r["why"].as_str().map(String::from)), Some(Some("max_age".into())), "age 20 > 10");
    c.apply(r#""bn1": "log", "bn1_max_vsol": 30, "bn1_first_slots": 500"#);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "bn1_max_vsol" && r["ok"] == false) || c.x().k.max_vsol == Some(30_000_000_000));
    let e = t3.buy(Y, S / 100); c.tx(1042, 3, vec![e], vec![]);
    c.clock(&mut z, 1043, 1043);
    assert_eq!(c.evm("bn1_skip", &t3.mint).pop().map(|r| r["why"].as_str().map(String::from)), Some(Some("max_vsol".into())), "a reserve above 30 SOL");
    c.apply(r#""bn1": "log""#);
    // the run's end: the open windows end, the ledger is saved in the file's format and loads again
    let fin = c.p.finish(1100, None);
    c.drain();
    assert_eq!((fin["dip90_bouncer"]["mode"].as_str(), fin["dip90_bouncer"]["windows"].as_u64(), fin["dip90_bouncer"]["saves"].as_u64(), fin["dip90_bouncer"]["not_armed"]["blocked_launch"].as_u64()), (Some("log"), Some(2), Some(1), Some(1)));
    let back = Ledger::from_json(&std::fs::read(&c.state).expect("the state file")).expect("the saved ledger loads");
    assert_eq!((back.wallets(), back.look0(&G, 2000), back.look0(&BAD, 2000)), (3, (4, 3), (3, 0)));
    assert!(c.ev("bn1_save").iter().any(|r| r["ok"] == true && r["wallets"] == 3 && r["good"] == 2));
}
fn arbx_paper_wanted(ev: &str) -> bool { ps70_paper::wanted(ev) }

/// the ledger on the arms we already run (log only) and the RA size tier
#[test]
fn dip90_bn1_ledger_on_t2_and_ra_arms_and_the_size_tier() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("note", &RE_ON);
    c.on(r#""bn1": "log", "bn1_ra_mult": 2.0"#);
    assert_eq!(c.p.bn1.k.ra_mult, Some(2.0));
    let mut z = c.token(90, 1000, &[]);
    // token 1: G (good) and Y hold >= 6% from the create slot; X (no ledger) triggers T2 with a 6% buy: its arm record says trig: null
    let mut t1 = c.token(1, 1000, &[(BAD, 3.0)]);
    let e = t1.buy_tok(X, pct(6.0)); c.tx(1002, 5, vec![e], vec![]);
    let w1 = c.p.armed[&t1.mint];
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w1).unwrap();
    assert!(arm.get("kind").is_none() && arm["bn1"] == serde_json::json!({"trig": null}), "{arm}");
    // token 2: G triggers T2 itself (a 6% buy after the create slot): trig [3, 3]
    let mut t2 = c.token(2, 1000, &[]);
    let e = t2.buy_tok(G, pct(6.0)); c.tx(1003, 5, vec![e], vec![]);
    let w2 = c.p.armed[&t2.mint];
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w2).unwrap();
    assert_eq!(arm["bn1"], serde_json::json!({"trig": [3, 3]}));
    // token 3: BAD dumps 7% -> an RA window; its largest armed holder is G (good): the size tier x2 (0.3 -> 0.6 SOL), "bn1_mult": 2; the
    // seller's ledger at the arm (dump + 3) already holds the dump that opened the window (4 events, none bounced)
    let mut t3 = c.token(3, 1010, &[(BAD, 7.0), (G, 8.0)]);
    let d = t3.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    c.clock(&mut z, 1013, 1015);
    let w3 = c.p.armed[&t3.mint];
    assert!(c.p.rearm_w(w3) && c.p.x90_arm_of(w3).is_none());
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w3).unwrap();
    assert_eq!((arm["kind"].as_str(), arm["bn1"].clone(), arm["bn1_mult"].as_f64(), arm["spend"].as_u64()), (Some("rearm"), serde_json::json!({"h0": [3, 3], "seller": [4, 0]}), Some(2.0), Some(600_000_000)));
    assert_eq!((c.p.w_spend(w3), c.p.sh.wins.lock().unwrap().iter().find(|s| s.id == w3).map(|s| s.spend)), (600_000_000, Some(600_000_000)));
    // token 4: the largest armed holder (Y) has no ledger: the re-arm's own size, no bn1_mult
    let mut t4 = c.token(4, 1020, &[(BAD, 7.0), (Y, 8.0)]);
    let d = t4.sell_tok(BAD, pct(7.0)); c.tx(1022, 5, vec![d], vec![]);
    c.clock(&mut z, 1023, 1025);
    let w4 = c.p.armed[&t4.mint];
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == w4).unwrap();
    assert_eq!((arm["bn1"].clone(), arm.get("bn1_mult").is_none(), arm["spend"].as_u64()), (serde_json::json!({"h0": null, "seller": [5, 0]}), true, Some(300_000_000)));
    assert_eq!((c.p.bn1.n.note_t2, c.p.bn1.n.note_ra, c.p.bn1.n.ra_mult), (2, 2, 1));
    // x3 of 0.3 = 0.9 SOL (under the 1 SOL per-buy cap); with the key gone the size is the re-arm's again
    c.apply(r#""bn1": "log", "bn1_ra_mult": 3.0"#);
    let mut t5 = c.token(5, 1030, &[(BAD, 7.0), (G, 8.0)]);
    let d = t5.sell_tok(BAD, pct(7.0)); c.tx(1032, 5, vec![d], vec![]);
    c.clock(&mut z, 1033, 1035);
    assert_eq!(c.p.w_spend(c.p.armed[&t5.mint]), 900_000_000);
    c.apply(r#""bn1": "log""#);
    let mut t6 = c.token(6, 1040, &[(BAD, 7.0), (G, 8.0)]);
    let d = t6.sell_tok(BAD, pct(7.0)); c.tx(1042, 5, vec![d], vec![]);
    c.clock(&mut z, 1043, 1045);
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == c.p.armed[&t6.mint]).unwrap();
    assert!(arm.get("bn1_mult").is_none() && arm["spend"] == 300_000_000 && arm["bn1"]["h0"] == serde_json::json!([3, 3]));
}

/// LIVE: a window is a re-arm-path window tagged bn1; try -> fill -> position -> exit -> sell -> close -> realized; the re-arm's own
/// counters stay untouched; the cooldown; the loss budget sends it back to log (held)
#[test]
fn dip90_bn1_live_window_fill_exit_realized_tagged_and_budget() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let inflight0 = ACCT.inflight.load(Ordering::SeqCst);
    let mut c = Ctx::new("live", &RE_ON);
    c.live(r#""bn1_exit_slots": 3, "bn1_loss_cap": 0.05"#);
    let mut z = c.token(90, 1000, &[]);
    // G (good) holds 8% and X 7% from the create slot
    let mut tk = c.token(1, 1000, &[(G, 8.0), (X, 7.0)]);
    c.clock(&mut z, 1001, 1001);
    let w = *c.p.armed.get(&tk.mint).expect("a live window at the first tx of the next slot");
    assert!(c.p.rearm_w(w) && c.p.x90_arm_of(w) == Some(BN1) && c.p.x90.any, "a re-arm window to the machinery, BOUNCER's by its registry");
    {
        let g = c.p.sh.wins.lock().unwrap();
        let sw = g.iter().find(|s| s.id == w).unwrap();
        assert_eq!((sw.spend, sw.rearm, sw.en_slot, sw.stop_ns, sw.fpg.is_none(), sw.blk.is_none()), (250_000_000, true, 1010, u64::MAX, true, true), "bn1_size, the re-arm path, the window's last slot; no RA filter cell");
        // the sender's view: its own limit in place of the run's drop; an RA window keeps the run's
        assert_eq!(x90::get(w), Some(x90::XW { arm: 0, drop: 0.12, bd_run: false, rg_run: true }));
        assert_eq!((att_drop(sw, &c.p.cfg), x90::kind_of(w)), (0.12, Some("bn1")));
        let mut ra = sw.clone(); ra.id = w + 1000;
        assert_eq!((att_drop(&ra, &c.p.cfg), x90::kind_of(ra.id)), (c.p.cfg.drop, None));
    }
    assert_eq!(c.p.w_spend(w), 250_000_000);
    let arm = c.ev("presend_live_arm").pop().unwrap();
    assert_eq!((arm["kind"].as_str(), arm["w"].as_u64(), arm["cw"].as_u64(), arm["spend"].as_u64(), arm["drop"].as_f64(), arm["arm_slot"].as_u64(), arm["en_slot"].as_u64(), arm["k"].as_u64()),
        (Some("bn1"), Some(w), Some(1), Some(250_000_000), Some(0.12), Some(1001), Some(1010), Some(c.p.cfg.k)));
    assert_eq!((arm["holder"]["w"].as_str(), arm["gates"].clone()), (Some(b58(&G).as_str()), serde_json::json!({"botdepth": "off", "rivalgate": "run"})));
    assert!(arm.get("trig").is_none() && arm.get("dump").is_none());
    let ba = c.evm("bn1_arm", &tk.mint).pop().unwrap();
    assert_eq!((ba["mode"].as_str(), ba["w"].as_u64()), (Some("live"), Some(w)));
    assert!(c.lines.iter().any(|l| l.starts_with(&format!("  PRESEND LIVE BOUNCER ARM w{w} {} | behind {}", b58(&tk.mint), &b58(&G)[..8])) && l.contains("until slot 1010") && l.contains("limit 0.88x, 0.250 SOL")), "{:?}", c.lines);
    // an ON state moves its last slot (the sender's window too); the latest curve on every trade
    let e = tk.buy(Y, S / 20); c.tx(1002, 3, vec![e.clone()], vec![]);
    c.clock(&mut z, 1003, 1003);
    assert_eq!(c.p.sh.wins.lock().unwrap().iter().find(|s| s.id == w).map(|s| (s.en_slot, s.vsol, s.vtok)), Some((1012, e.vsol, e.vtok)));
    assert_eq!(c.p.wins[&w].en_slot, 1012);
    // a try (the sender's), then X dumps its 7% at slot 1004 and our try fills right behind it
    let sig = c.attempt(w, tk.mint, 1003);
    assert_eq!((c.x().n.tries, c.p.rm.as_ref().unwrap().st.sent), (1, 0), "the try counts for BOUNCER, not for the re-arm");
    let d = tk.sell_tok(X, pct(7.0)); c.tx(1004, 7, vec![d], vec![]);
    let pp = c.evm("bn1_paper", &tk.mint).pop().unwrap();
    assert_eq!((pp["w"].as_u64(), pp["seller_is_holder"].as_bool()), (Some(w), Some(false)), "any seller's dump that meets the limit");
    let f = c.fill(&mut tk, sig, 1004, 8, 246_913_580);
    let pos = &c.p.pos[&tk.mint];
    assert_eq!((pos.spend, pos.rearm, pos.tokens, pos.w), (250_000_000, true, f.tok, w), "a re-arm-path position at bn1_size");
    assert!(c.p.sh.pause_pos.load(Ordering::Relaxed), "one position: every window pauses");
    let fill = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((fill["kind"].as_str(), fill["spend"].as_u64(), fill["window_open"].as_bool(), fill["bn1"]["cw"].as_u64(), fill["bn1"]["holder"].as_str(), fill["bn1"]["name"].as_str()),
        (Some("bn1"), Some(250_000_000), Some(true), Some(1), Some(b58(&G).as_str()), Some("BOUNCER")));
    assert!(fill.get("behind").is_none(), "no \"behind_tag\" key: no field");
    let dis = c.ev("presend_live_disarm").pop().unwrap();
    assert_eq!((dis["kind"].as_str(), dis["why"].as_str(), dis["bn1"]["sent"].as_u64(), dis.get("rearm").is_none(), dis.get("quiet").is_none()), (Some("bn1"), Some("filled"), Some(1), true, true));
    let we = c.evm("bn1_window_end", &tk.mint).pop().unwrap();
    assert_eq!((we["why"].as_str(), we["w"].as_u64()), (Some("filled"), Some(w)));
    assert!(c.lines.iter().any(|l| l.starts_with(&format!("  PRESEND LIVE FILL w{w} {}", b58(&tk.mint))) && l.ends_with(" [bn1]")), "{:?}", c.lines);
    assert_eq!((c.x().n.fills, c.p.st.fills, c.p.rm.as_ref().unwrap().st.fills, c.p.f47.rfills.get(&tk.mint)), (1, 1, 0, None), "BOUNCER's fill and the run's; never the re-arm's count or its per-mint cap");
    assert!(x90::get(w).is_none() && c.p.sh.wins.lock().unwrap().iter().all(|s| s.id != w), "the window left the sender");
    // the cooldown: G still holds 8%, but no window on a state at or before fill + 2
    let e = tk.buy(Y, S / 100); c.tx(1005, 3, vec![e], vec![]);
    let e = tk.buy(Y, S / 100); c.tx(1006, 3, vec![e], vec![]);
    // the exit: BOUNCER's own slot timer (bn1_exit_slots 3: fill slot + 3), not the run's (+ 2 = slot 1006)
    assert!(c.ev("presend_live_exit").is_empty(), "the run's timer (+2) did not fire: the position took bn1_exit_slots");
    c.clock(&mut z, 1007, 1007);
    assert!(!c.p.armed.contains_key(&tk.mint) && c.core().n.cool >= 2 && c.evm("bn1_arm", &tk.mint).len() == 1);
    let ex = c.ev("presend_live_exit").pop().expect("the exit at fill + 3");
    assert_eq!((ex["kind"].as_str(), ex["why"].as_str(), ex["w"].as_u64(), ex["rearm_exit"]["rearm_exit_slots"].as_u64()), (Some("bn1"), Some("time-limit"), Some(w), Some(3)));
    assert!(c.lines.iter().any(|l| l.starts_with(&format!("  PRESEND LIVE EXIT {} time-limit", b58(&tk.mint))) && l.ends_with(" [bn1]")), "{:?}", c.lines);
    let Some(Cmd::Sell { pid, round: 1, known, keep_ata: true, .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Sell { .. })).cloned() else { panic!("{:?}", c.cmds) };
    assert_eq!(known, Some(f.tok));
    // our sell lands; the position closes; its realized lookup carries BOUNCER's tag (never "rearm")
    let sg2 = { let mut s = [0u8; 64]; s[0] = 0x5E; s[1] = 0x90; s };
    let es = tk.sell_tok(USER, f.tok);
    c.tx_sig(1007, 950, sg2, USER, vec![es], vec![]);
    let sl = c.ev("presend_live_sell_land").pop().unwrap();
    assert_eq!((sl["kind"].as_str(), sl["pid"].as_u64()), (Some("bn1"), Some(pid)));
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(1007), &["BSELL1"], f.tok)), &|_| false);
    c.drain();
    assert!(c.p.pos.is_empty());
    let cl = c.ev("presend_live_close").pop().unwrap();
    assert_eq!((cl["kind"].as_str(), cl["result"].as_str(), cl["spend"].as_u64()), (Some("bn1"), Some("sold"), Some(250_000_000)));
    assert!(c.lines.iter().any(|l| l.starts_with(&format!("  PRESEND LIVE CLOSED {} sold via time-limit", b58(&tk.mint))) && l.ends_with(" [bn1]")), "{:?}", c.lines);
    assert_eq!((c.x().n.closed, c.x().n.exits.get("time-limit"), c.p.rm.as_ref().unwrap().st.closed), (1, Some(&1), 0));
    let Some(Cmd::Realized { pid: rp, w: rw, rearm: false, wd: Some((kind, field, tag)), cr: None, hl, wh: None, .. }) = c.cmds.iter().find(|x| matches!(x, Cmd::Realized { .. })).cloned() else { panic!("{:?}", c.cmds) };
    assert_eq!((rp, rw, kind, field, tag["cw"].as_u64(), tag["holder"].as_str(), hl.len()), (pid, w, "bn1", "bn1", Some(1), Some(b58(&G).as_str()), 0), "kind bn1; no T2 / RA ledger learns from it");
    // the realized task's record and line as it writes them for this tag
    let (rec, line) = realized_out(w, pid, &tk.mint, -60_000_000, &[("B".into(), 1)], &[(Some((-250_280_000i64, 5_000u64, true)), 1)], 1, 1, 1, false);
    let line = ps52_predl7::kind_line(line, Some(kind));
    assert!(rec.get("kind").is_none() && line.ends_with(" [bn1]"), "{line}");
    // its result goes back to BOUNCER (the async lookups' channel): a loss past bn1_loss_cap -> back to LOG, held
    assert!(c.p.rz().is_some() && c.p.x90_rz(w).is_some());
    c.p.x90_rz(w).unwrap().send((w, -60_000_000)).unwrap();
    c.p.bn1_tick(1009);
    c.drain();
    assert_eq!((c.x().n.realized, c.x().n.rz_n, c.p.bn1_mode(), c.x().budget), (-60_000_000, 1, M3::Log, Some("bn1_loss_cap")));
    let bg = c.ev("bn1_budget").pop().unwrap();
    assert_eq!((bg["why"].as_str(), bg["fills"].as_u64()), (Some("bn1_loss_cap"), Some(1)));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["budget"] == "bn1_loss_cap" && r["dip90"]["bn1"] == "log") && c.lines.iter().any(|l| l.contains("BOUNCER BUDGET REACHED (bn1_loss_cap")));
    // still "live" in the file: held at log; "log" then "live" resumes
    c.apply(r#""bn1": "live", "bn1_exit_slots": 3, "bn1_loss_cap": 0.05"#);
    assert_eq!(c.p.bn1_mode(), M3::Log);
    c.apply(r#""bn1": "log""#);
    c.apply(r#""bn1": "live", "bn1_loss_cap": 1.0"#);
    assert_eq!((c.p.bn1_mode(), c.x().budget), (M3::Live, None));
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip90_bouncer"]["live"]["fills"].as_u64(), fin["dip90_bouncer"]["live"]["arms"].as_u64(), fin["dip90_bouncer"]["live"]["ends"]["filled"].as_u64(), fin["rearm"]["windows"].as_u64(), fin["rearm"]["fills"].as_u64()),
        (Some(1), Some(1), Some(1), Some(0), Some(0)));
    assert_eq!(fin["fills"].as_u64(), Some(1), "the run's fills count every live arm");
    drop(c);
    assert_eq!(ACCT.inflight.load(Ordering::SeqCst), inflight0);
}

/// LIVE: a T2 trigger and a re-arm window ARMING on the token take it over ("superseded"); a T2 window already armed keeps BOUNCER out
/// ("overlap_armed"); the fill and fee budgets; max_windows; a window past its last slot "lapsed"; the mode leaving live ends the windows
#[test]
fn dip90_bn1_live_superseded_overlap_caps_lapse_and_mode() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new("sup", &RE_ON);
    c.live(r#""bn1_max_windows": 2, "bn1_fee_cap": 0.001"#);
    let mut z = c.token(90, 1000, &[]);
    // (a) a T2 trigger on the token (Y buys 6% after the create slot): the T2 window takes it over
    let mut t1 = c.token(1, 1000, &[(G, 8.0)]);
    c.clock(&mut z, 1001, 1001);
    let w1 = c.p.armed[&t1.mint];
    assert_eq!(c.p.x90_arm_of(w1), Some(BN1));
    let e = t1.buy_tok(Y, pct(6.0)); c.tx(1002, 5, vec![e], vec![]);
    let wt = c.p.armed[&t1.mint];
    assert!(wt != w1 && !c.p.rearm_w(wt), "the T2 window holds the token");
    let dis = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w1).unwrap();
    assert_eq!((dis["why"].as_str(), dis["kind"].as_str()), (Some("superseded"), Some("bn1")));
    assert_eq!(c.evm("bn1_window_end", &t1.mint).pop().map(|r| (r["why"].as_str().map(String::from), r["w"].as_u64())), Some((Some("superseded".into()), Some(w1))));
    assert!(x90::get(w1).is_none() && c.core().window(&t1.mint).is_none());
    assert_eq!((c.p.st.skips.get("blocked_armed"), c.p.st.disarms.get("superseded"), c.p.rm.as_ref().unwrap().st.ends.get("superseded")), (None, None, None), "neither T2's nor the re-arm's counters");
    // while the T2 window is armed BOUNCER stays out: overlap_armed (t2), one record
    let e = t1.buy(X, S / 100); c.tx(1003, 3, vec![e], vec![]);
    c.clock(&mut z, 1004, 1004);
    let sk = c.evm("bn1_skip", &t1.mint).pop().unwrap();
    assert_eq!((sk["why"].as_str(), sk["detail"].as_str(), sk["waits"].as_bool()), (Some("overlap_armed"), Some("t2"), Some(false)));
    assert_eq!(c.p.armed[&t1.mint], wt);
    // (b) a re-arm window ARMING on the token takes it over: BAD dumps 7% (G still holds 8%); the RA check at dump + 3 arms
    let mut t2 = c.token(2, 1010, &[(G2, 8.0), (BAD, 7.0)]);
    c.clock(&mut z, 1011, 1011);
    let w2 = c.p.armed[&t2.mint];
    assert_eq!(c.p.x90_arm_of(w2), Some(BN1));
    let d = t2.sell_tok(BAD, pct(7.0)); c.tx(1012, 5, vec![d], vec![]);
    c.clock(&mut z, 1013, 1014);
    assert_eq!(c.p.armed[&t2.mint], w2, "BOUNCER keeps the token until the re-arm window really arms");
    c.clock(&mut z, 1015, 1015);
    let wr = c.p.armed[&t2.mint];
    assert!(wr != w2 && c.p.rearm_w(wr) && c.p.x90_arm_of(wr).is_none(), "the re-arm window holds the token");
    let dis = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w2).unwrap();
    assert_eq!((dis["why"].as_str(), dis["kind"].as_str()), (Some("superseded"), Some("bn1")));
    let ra = c.ev("presend_live_arm").into_iter().find(|r| r["w"] == wr).unwrap();
    assert_eq!((ra["kind"].as_str(), ra["bn1"]["h0"].clone()), (Some("rearm"), serde_json::json!([3, 3])));
    assert!(c.ev("presend_live_skip").iter().all(|r| r["why"] != "rearm_blocked_rearm_armed" && r["why"] != "rearm_blocked_live_armed"), "a BOUNCER window never blocks a re-arm check");
    // (c) max_windows 2: two live windows open, the third token is not armed
    let t3 = c.token(3, 1020, &[(G, 8.0)]);
    let t4 = c.token(4, 1020, &[(G2, 8.0)]);
    let t5 = c.token(5, 1020, &[(G, 9.0)]);
    c.clock(&mut z, 1021, 1021);
    assert!(c.p.armed.contains_key(&t3.mint) && c.p.armed.contains_key(&t4.mint) && !c.p.armed.contains_key(&t5.mint));
    assert_eq!(c.evm("bn1_skip", &t5.mint).pop().map(|r| r["why"].as_str().map(String::from)), Some(Some("max_windows".into())));
    assert_eq!(c.x().n.not_armed.get("max_windows"), Some(&1));
    // (d) "lapsed": no trade for cap slots: the machinery's last-slot end is BOUNCER's lapse
    let (w3, w4) = (c.p.armed[&t3.mint], c.p.armed[&t4.mint]);
    c.clock(&mut z, 1022, 1031);
    assert!(!c.p.armed.contains_key(&t3.mint) && !c.p.armed.contains_key(&t4.mint));
    let dis = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w3).unwrap();
    assert_eq!((dis["why"].as_str(), dis["kind"].as_str(), dis["bn1"]["why"].as_str()), (Some("lapsed"), Some("bn1"), Some("lapsed")));
    assert_eq!(c.evm("bn1_window_end", &t4.mint).pop().map(|r| (r["why"].as_str().map(String::from), r["w"].as_u64(), r["hi"].as_u64())), Some((Some("lapsed".into()), Some(w4), Some(1030))));
    // (e) the fee budget: failed tries' fees past bn1_fee_cap (0.001 SOL) -> back to log, the live windows end
    let t6 = c.token(6, 1040, &[(G, 8.0)]);
    c.clock(&mut z, 1041, 1041);
    let w6 = c.p.armed[&t6.mint];
    assert!(c.p.x90_failed(w6, 600_000) && c.p.bn1_mode() == M3::Live);
    assert!(c.p.x90_failed(w6, 600_000));
    c.drain();
    assert_eq!((c.p.bn1_mode(), c.x().budget, c.p.armed.contains_key(&t6.mint)), (M3::Log, Some("bn1_fee_cap"), false));
    assert_eq!(c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w6).map(|r| r["why"].as_str().map(String::from)), Some(Some("bn1_budget".into())));
    // (f) live again; the mode going to log ends the live windows (their would-windows end with them)
    c.apply(r#""bn1": "log""#);
    c.apply(r#""bn1": "live", "bn1_max_fills": 1"#);
    let t7 = c.token(7, 1050, &[(G, 8.0)]);
    c.clock(&mut z, 1051, 1051);
    let w7 = c.p.armed[&t7.mint];
    c.apply(r#""bn1": "log""#);
    assert!(!c.p.armed.contains_key(&t7.mint) && c.core().window(&t7.mint).is_none());
    assert_eq!(c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == w7).map(|r| r["why"].as_str().map(String::from)), Some(Some("bn1_mode".into())));
    // (g) the stop: no new window (bn1_skip stopped)
    c.p.stop("test_stop");
    c.drain();
    let t8 = c.token(8, 1060, &[(G, 8.0)]);
    c.clock(&mut z, 1061, 1061);
    assert_eq!(c.evm("bn1_skip", &t8.mint).pop().map(|r| r["why"].as_str().map(String::from)), Some(Some("stopped".into())));
}

/// LIVE: the RA deferral rules (never two fills on a token): our position / its margin / our open token account on the token: the
/// state WAITS (one bn1_skip, "waits": true) and the window arms when that clears, if the state is still inside its cap
#[test]
fn dip90_bn1_live_deferral_waits_and_arms_when_clear() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new("defer", &RE_ON);
    c.live(r#""bn1_cooldown": 0, "bn1_first_slots": 200"#);
    let mut z = c.token(90, 1000, &[]);
    // (X's sell is 5.9% of supply: a >= 12% price drop with this much of the supply out, yet no re-arm candidate)
    let mut tk = c.token(1, 1000, &[(G, 8.0), (X, 5.9), (BAD, 5.0)]);
    c.clock(&mut z, 1001, 1001);
    let w = c.p.armed[&tk.mint];
    // X dumps, our try fills: a position; G still holds 8%
    let sig = c.attempt(w, tk.mint, 1001);
    let d = tk.sell_tok(X, pct(5.9)); c.tx(1002, 5, vec![d], vec![]);
    assert_eq!(c.evm("bn1_paper", &tk.mint).len(), 1, "a paper dump under 6% of supply");
    assert_eq!(c.p.rm.as_ref().unwrap().st.cands, 0);
    let f = c.fill(&mut tk, sig, 1002, 6, 246_913_580);
    assert!(c.p.pos.contains_key(&tk.mint) && !c.p.armed.contains_key(&tk.mint));
    // the next ON state (cooldown 0): our position is open: not armed, the state waits
    let e = tk.buy(Y, S / 100); c.tx(1003, 3, vec![e], vec![]);
    c.clock(&mut z, 1004, 1004);
    let sk = c.evm("bn1_skip", &tk.mint).pop().expect("bn1_skip");
    assert_eq!((sk["why"].as_str(), sk["waits"].as_bool(), sk["detail"].as_str()), (Some("blocked_position"), Some(true), Some("position")));
    assert!(!c.p.armed.contains_key(&tk.mint) && c.core().pending(&tk.mint).is_some());
    // the position is sold; its 300 ms margin, then the kept-open token account: still waiting (never armed while it is open)
    let pid = c.p.pos[&tk.mint].pid;
    c.p.on_msg(PsMsg::Sold(tk.mint, pid, 1, sold(Some(1004), &["S1"], f.tok)), &|_| false);
    c.drain();
    assert!(c.p.pos.is_empty() && c.p.atas.contains_key(&tk.mint));
    c.p.free_at.remove(&tk.mint);
    let e = tk.buy(Y, S / 100); c.tx(1005, 3, vec![e], vec![]);
    c.clock(&mut z, 1006, 1007);
    assert!(!c.p.armed.contains_key(&tk.mint));
    assert!(c.evm("bn1_skip", &tk.mint).iter().any(|r| r["why"] == "blocked_ata_open" && r["waits"] == true), "{:?}", c.evm("bn1_skip", &tk.mint));
    // no attempt can land any more: the confirmed read (0) and the close; then the window arms at the next executed tx
    let e = tk.buy(Y, S / 100); c.tx(1008, 3, vec![e], vec![]);
    c.clock(&mut z, 1009, 1009);
    let rd = c.cmds.iter().rev().find_map(|x| match x { Cmd::Read { mint, min_slot, why: Why::Close, n } if *mint == tk.mint => Some((*min_slot, *n)), _ => None }).expect("the close read");
    c.p.on_msg(PsMsg::Read(tk.mint, Why::Close, rd.0, rd.1, crate::Tok::Amount(0, 1009)), &|_| false);
    c.drain();
    assert!(c.cmds.iter().any(|x| matches!(x, Cmd::Close { mint } if *mint == tk.mint)) && !c.p.armed.contains_key(&tk.mint));
    c.p.on_msg(PsMsg::Closed(tk.mint, "CL".into(), Some(1010), String::new()), &|_| false);
    let e = tk.buy(Y, S / 100); c.tx(1010, 3, vec![e], vec![]);
    c.clock(&mut z, 1011, 1011);
    let w2 = *c.p.armed.get(&tk.mint).expect("armed once clear");
    assert!(w2 != w && c.p.x90_arm_of(w2) == Some(BN1));
    assert!(c.x().n.live_arms == 2 && c.p.bn1.n.arms == 2);
    let n_pos = c.evm("bn1_skip", &tk.mint).iter().filter(|r| r["why"] == "blocked_position").count();
    assert_eq!(n_pos, 1, "one record per reason per run of ON states");
}

/// LIVE, the sender's gates of a BOUNCER window: BOT DEPTH off = the verdict only (no counter, never withheld), run = the re-arm
/// lane's gate; the rival gate's verdict without the T2 counters
#[test]
fn dip90_x_sender_gate_verdicts() {
    // bot depth: a list gate MIN 3 over 100 slots; the window's copy holds 1 listed wallet's trade at slot 995
    let g = psbd::Gate::List { min: 3, slots: 100 };
    let snap = psbd::Snap { a: psbd::Slots::from_iter([995u64].into_iter()), b: psbd::Slots::default(), warm: true };
    let bs = psbd::BdShared { live: AtomicBool::new(true), rearm: std::sync::atomic::AtomicU8::new(0), withheld: Default::default(), would: Default::default(), passed: Default::default(), open: Default::default(),
        wins_held: AtomicU64::new(0), wins_would: AtomicU64::new(0) };
    let v = psbd::peek(&g, Some(&snap), 1000);
    assert_eq!((v.n, v.block, v.live, v.ok, v.withhold()), (1, true, false, true, false), "off: the verdict for the record, never a withhold");
    assert_eq!(bs.withheld[1].load(Ordering::Relaxed) + bs.would[1].load(Ordering::Relaxed) + bs.passed[1].load(Ordering::Relaxed), 0, "no counter of the gate moved");
    let v = psbd::check(&bs, &g, Some(&snap), 1000, true);
    assert_eq!((v.n, v.withhold(), bs.withheld[1].load(Ordering::Relaxed)), (1, true, 1), "run: the re-arm lane's gate (live here)");
    assert!(!psbd::peek(&g, None, 1000).ok, "no good list: fail open, said");
    // the rival gate: spec 0:0:1 (withhold at 0 rivals), live; no rival failing on the mint
    let sh = psrival49::ShRg::default();
    sh.set(Some((0, 0, 1.0)), 20, true);
    sh.last_fail.store(arbx::fast::mono_ns().max(1), Ordering::Relaxed);
    let mut snap = psrival49::RgSnap { on: true, ..Default::default() };
    let v = psrival49::peek(&sh, &snap, 1000, arbx::fast::mono_ns()).unwrap();
    assert_eq!((v.rivals, v.would, v.live, v.withhold()), (0, true, true, true));
    assert_eq!(sh.n.iter().map(|x| x.load(Ordering::Relaxed)).sum::<u64>(), 0, "the T2 gate's counters did not move");
    snap.add(7, 995);
    assert!(!psrival49::peek(&sh, &snap, 1000, arbx::fast::mono_ns()).unwrap().would, "a rival failed on the mint in the last 20 slots: passes");
    assert!(psrival49::peek(&sh, &psrival49::RgSnap::default(), 1000, 0).is_none(), "the run's gate off at the arm: no verdict");
    // the keys' values reach the sender's registry (covered live in dip90_bn1_live_window_fill_exit_realized_tagged_and_budget)
    let mut k = x90::XKeys::defaults(10);
    x90::xapply(&mut k, "botdepth", &serde_json::json!("run"));
    x90::xapply(&mut k, "rivalgate", &serde_json::json!("off"));
    assert!(k.bd_run && !k.rg_run);
}

/// THE ENGINE ANCHOR ON REAL DATA (testdata/dip90/anchor_r140.json: 4,567 collector-tape txs of 21 tokens on which the real run r140
/// wrote 52 dump records with drop_pct >= 12, the events decoded by the engine's decoders): the engine in LOG mode, fed through
/// on_exec, resolves exactly the events the offline replay's feed resolves (the same sellers, slots, block indexes, bounced bits; the
/// same ledger file), and every one of the journal's dump records is among them
#[test]
fn dip90_anchor_engine_log_writes_the_replays_ledger() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let fx: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/dip90/anchor_r140.json")).expect("testdata/dip90/anchor_r140.json")).unwrap();
    let pk = |v: &serde_json::Value| -> Pk { bs58::decode(v.as_str().unwrap()).into_vec().unwrap().try_into().unwrap() };
    struct T { slot: u64, idx: u64, mayhem: bool, payer: Pk, creates: Vec<CreateEvent>, rows: Vec<TradeEvent> }
    let txs: Vec<T> = fx["txs"].as_array().unwrap().iter().map(|t| T { slot: t["s"].as_u64().unwrap(), idx: t["i"].as_u64().unwrap(), mayhem: t["mh"] == 1, payer: pk(&t["p"]),
        creates: t["c"].as_array().unwrap().iter().map(|c| CreateEvent { mint: pk(&c[0]), bonding_curve: [0u8; 32], creator: pk(&c[1]), user: pk(&c[2]) }).collect(),
        rows: t["r"].as_array().unwrap().iter().map(|r| TradeEvent { mint: pk(&r[0]), user: pk(&r[1]), buy: r[2] == 1, sol: r[3].as_u64().unwrap(), tok: r[4].as_u64().unwrap(), vsol: r[5].as_u64().unwrap(), vtok: r[6].as_u64().unwrap(), fbps: 0, cbps: 0 }).collect() }).collect();
    assert!(txs.len() > 4_000 && txs.windows(2).all(|w| (w[0].slot, w[0].idx) <= (w[1].slot, w[1].idx)), "block order");
    let last = txs.last().unwrap().slot;
    type EvKey = (String, u64, u32, String, bool);
    let key = |x: &(arbx::dumpled::Pend, u8, f32)| -> EvKey { (b58(&x.0.d.mint), x.0.d.slot, x.0.d.idx, b58(&x.0.d.seller), x.1 & O0 != 0) };
    // (1) THE ENGINE in log mode (an empty ledger file), every tx through on_exec
    let mut c = Ctx::new("anchor", &RE_ON);
    std::fs::write(&c.pre, Ledger::default().to_json(0)).unwrap();
    c.on(r#""bn1": "log""#);
    c.p.bn1.core.as_mut().unwrap().led.log = Some(Vec::new());
    let exec = |c: &mut Ctx, t: &T| {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&t.slot.to_be_bytes()); sig[8..16].copy_from_slice(&t.idx.to_be_bytes()); sig[16] = 0x9A;
        let x = arbx::feeds::ExecInfo { index: t.idx, fee: 5_000, ok: true, trades: t.rows.clone(), creates: t.creates.clone(), mayhem: t.mayhem };
        let a = arbx::feeds::Arrival { feed: 0, slot: t.slot, t_rx: t.slot * 1_000_000 + t.idx, t_decoded: t.slot * 1_000_000 + t.idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![t.payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        c.p.on_arrival(&a, t.slot);
        c.p.on_exec(&a, &x, t.slot, |_: &Pk| None, &|_| false, None);
        c.recs.clear(); c.lines.clear();
        for _ in c.orx.try_iter() {}
        let _ = c.p.take_cmds();
    };
    for t in &txs { exec(&mut c, t); }
    exec(&mut c, &T { slot: last + 3, idx: 0, mayhem: false, payer: [0x77; 32], creates: vec![], rows: vec![] });
    let core = c.p.bn1.core.as_mut().unwrap();
    let mut eng: Vec<EvKey> = core.led.log.take().unwrap().iter().map(key).collect();
    let (eng_json, eng_seen, eng_states, eng_windows) = (core.led.to_json(0), core.n.events, core.n.states, core.n.windows);
    let (tx_us, slot_us) = (c.p.bn1.us_tx.pct(), c.p.bn1.us_slot.pct());
    // (2) THE OFFLINE REPLAY's feed (src/bin/bn1_replay.rs Run::tx): the detector + the pure core, no engine
    let mut det = pl::Detector::new(6.0);
    let mut led = Ledger::default();
    led.log = Some(Vec::new());
    let mut core = arbx::bouncer::Core::new([0u8; 32], arbx::bouncer::Params::default(), led);
    let (mut clock, mut outs) = (0u64, Vec::new());
    let mut step = |det: &mut pl::Detector, core: &mut arbx::bouncer::Core, t: &T| {
        if t.slot > clock {
            clock = t.slot;
            core.clock(t.slot, &mut |_, _| None, &mut outs);
            for o in outs.drain(..) { if let arbx::bouncer::Out::Cand { mint, .. } = o { core.open(&mint); } }
            det.retire(t.slot, |_| false);
        }
        for cr in &t.creates { det.create(cr.mint, t.slot, cr.creator, cr.user, t.mayhem); if det.followed(&cr.mint) { core.create(cr.mint); } }
        let mut evs = Vec::new();
        for (j, r) in t.rows.iter().enumerate() {
            det.trade(&pl::Trade { mint: r.mint, s: t.slot, i: t.idx as u32, j: j as i32, sig: [0u8; 64], user: r.user, buy: r.buy, sol: r.sol, tok: r.tok, vsol: r.vsol, vtok: r.vtok, fbps: 0, cbps: 0, t_rx: 0 }, &mut evs);
        }
        let mut done: Vec<Pk> = Vec::new();
        for r in &t.rows {
            if done.contains(&r.mint) { continue; }
            done.push(r.mint);
            if !det.followed(&r.mint) { core.drop_mint(&r.mint, &mut outs); continue; }
            let rows: Vec<arbx::bouncer::Row> = t.rows.iter().filter(|x| x.mint == r.mint).map(|x| arbx::bouncer::Row { user: x.user, buy: x.buy, tok: x.tok, vsol: x.vsol, vtok: x.vtok, fbps: 0, cbps: 0 }).collect();
            core.tx(&r.mint, t.slot, t.idx as u32, &rows, &mut outs);
        }
        outs.clear();
    };
    for t in &txs { step(&mut det, &mut core, t); }
    step(&mut det, &mut core, &T { slot: last + 3, idx: 0, mayhem: false, payer: [0x77; 32], creates: vec![], rows: vec![] });
    let mut rep: Vec<EvKey> = core.led.log.take().unwrap().iter().map(key).collect();
    eng.sort(); rep.sort();
    eprintln!("dip90 anchor: {} txs | engine (log mode, on_exec): {} events resolved ({} seen), {} states, {} would-windows | replay feed: {} events ({} seen), {} states, {} windows | added work in the engine p50 / p99: {:.1} / {:.1} us per tx, {:.1} / {:.1} us per slot end",
        txs.len(), eng.len(), eng_seen, eng_states, eng_windows, rep.len(), core.n.events, core.n.states, core.n.windows, tx_us.0, tx_us.1, slot_us.0, slot_us.1);
    assert!(eng.len() >= 52 && eng == rep, "the engine in log mode writes the replay's events: {} vs {}", eng.len(), rep.len());
    assert_eq!((eng_seen, eng_states), (core.n.events, core.n.states));
    assert_eq!(eng_json, core.led.to_json(0), "the same ledger file");
    // (3) every dump record the real run r140 wrote on these tokens (drop_pct >= 12) is an event
    let dumps = fx["dumps"].as_array().unwrap();
    let have: std::collections::HashSet<(String, u64, u32)> = eng.iter().map(|e| (e.0.clone(), e.1, e.2)).collect();
    let miss: Vec<&serde_json::Value> = dumps.iter().filter(|d| !have.contains(&(d[0].as_str().unwrap().to_string(), d[1].as_u64().unwrap(), d[2].as_u64().unwrap() as u32))).collect();
    eprintln!("dip90 anchor: journal dump records (r140, drop_pct >= 12) in the fixture: {} | events of the engine's ledger: {} | missing {}", dumps.len(), dumps.len() - miss.len(), miss.len());
    assert!(dumps.len() == 52 && miss.is_empty(), "{miss:?}");
}

/// PART 4, THE "BEHIND" TAG ("behind_tag": on; absent = nothing: the goldens run without it): a live fill's record says what our buy
/// landed behind; with the key off no fill record carries the field
#[test]
fn dip90_behind_tag_on_a_live_fill() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let _g = BN_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    assert_eq!((ps90_bh::ctl_parse(b"{}"), ps90_bh::ctl_parse(br#"{"behind_tag": "on"}"#), ps90_bh::ctl_parse(br#"{"behind_tag": "off"}"#)), (Ok(None), Ok(Some(true)), Ok(Some(false))));
    assert!(ps90_bh::ctl_parse(br#"{"behind_tag": "live"}"#).is_err());
    let mut c = Ctx::new("bh", &RE_ON);
    c.live("");
    assert!(!c.p.bh90.on && !c.p.bh90.used && c.p.bh90_fs().is_none() && c.p.bh90_finish().is_none());
    c.p.bh90_apply(ps90_bh::ctl_parse(br#"{"behind_tag": "on"}"#), "t");
    c.drain();
    assert!(c.p.bh90.on && c.ev("presend_live_ledger_mode").iter().any(|r| r["dip90"]["behind_tag"] == "on") && c.lines.iter().any(|l| l.contains("dip90: behind_tag \"off\" -> \"on\"")));
    let mut z = c.token(90, 1000, &[]);
    let mut tk = c.token(1, 1000, &[(G, 8.0), (X, 3.0), (Y, 3.0), (BAD, 6.0)]);
    c.clock(&mut z, 1001, 1001);
    let w = c.p.armed[&tk.mint];
    let sig = c.attempt(w, tk.mint, 1001);
    // a slide: X, Y and BAD sell 2% of supply each, one after another (slots 1001 / 1002: ~4.5% of price each, 12.7% together); our
    // try fills behind the third
    let p_top = tk.v as f64 / tk.t as f64;
    let e = tk.sell_tok(X, pct(2.0)); c.tx(1001, 5, vec![e], vec![]);
    let e = tk.sell_tok(Y, pct(2.0)); c.tx(1002, 2, vec![e], vec![]);
    assert!(c.evm("bn1_paper", &tk.mint).is_empty(), "two sells: 8.7%, no would-fill yet");
    let p_before_last = tk.v as f64 / tk.t as f64;
    let e = tk.sell_tok(BAD, pct(2.0)); c.tx(1002, 4, vec![e.clone()], vec![]);
    let p_met = e.vsol as f64 / e.vtok as f64;
    let pp = c.evm("bn1_paper", &tk.mint).pop().expect("the slide is a paper would-fill");
    assert_eq!((pp["kind"].as_str(), pp["behind"]["sells2"].as_u64(), pp["behind"]["sellers2"].as_u64()), (Some("slide"), Some(3), Some(3)));
    c.fill(&mut tk, sig, 1002, 5, 246_913_580);
    let fill = c.ev("presend_live_fill").pop().unwrap();
    let b = &fill["behind"];
    assert_eq!((fill["kind"].as_str(), b["sells2"].as_u64(), b["sellers2"].as_u64(), b["sold2"].as_u64().is_some_and(|s| s > 2 * S)), (Some("bn1"), Some(3), Some(3), true), "{b}");
    assert!((b["sell_drop"].as_f64().unwrap() - (1.0 - p_met / p_before_last) * 100.0).abs() < 2e-3, "the single sell we landed behind: {b}");
    assert!((b["cum_drop"].as_f64().unwrap() - (1.0 - p_met / p_top) * 100.0).abs() < 2e-3 && b["cum_drop"].as_f64().unwrap() > 12.0 && b["sell_drop"].as_f64().unwrap() < 7.0, "{b}");
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["dip90_behind"]["behind_tag"].as_str(), fin["dip90_behind"]["fills_tagged"].as_u64()), (Some("on"), Some(1)));
    // off: no field (a second probe, the same fill)
    let mut c = Ctx::new("bh2", &RE_ON);
    c.live("");
    let mut z = c.token(90, 1000, &[]);
    let mut tk = c.token(1, 1000, &[(G, 8.0), (X, 5.9), (BAD, 5.0)]);
    c.clock(&mut z, 1001, 1001);
    let w = c.p.armed[&tk.mint];
    let sig = c.attempt(w, tk.mint, 1001);
    let e = tk.sell_tok(X, pct(5.9)); c.tx(1002, 5, vec![e], vec![]);
    c.fill(&mut tk, sig, 1002, 6, 246_913_580);
    assert!(c.ev("presend_live_fill").pop().unwrap().get("behind").is_none() && c.p.bh90.book.tokens() == 0);
}

/// PART 4, MC3's CAPS: the two keys' ranges; absent = not even named in MC3's state (dip89's bytes); the cap a fire runs into
#[test]
fn dip90_mc3_cap_keys() {
    use super::super::ps87_mc3 as m3;
    let c = m3::ctl_parse(br#"{"mc3": "log", "mc3_max_vsol": 85, "mc3_max_age": 400}"#, 1_000_000_000).unwrap();
    assert!(c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!(c.vals.iter().filter(|v| matches!(v.1, Kv::Val(_))).map(|v| v.0).collect::<Vec<_>>(), vec![m3::K_MAXV, m3::K_MAXA]);
    for (j, k, why) in [(r#"{"mc3_max_vsol": 20}"#, m3::K_MAXV, "30..120"), (r#"{"mc3_max_vsol": 130}"#, m3::K_MAXV, "30..120"), (r#"{"mc3_max_age": 5}"#, m3::K_MAXA, "10..100000")] {
        let c = m3::ctl_parse(j.as_bytes(), 1_000_000_000).unwrap();
        assert!(c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{j}: {:?}", c.errs);
    }
    assert!(m3::ctl_parse(br#"{"mc3_max_sol": 85}"#, 1_000_000_000).unwrap().errs.iter().any(|e| e.1.contains("unknown MC3 key")));
    let mut k = m3::Keys::defaults();
    let j0 = k.json();
    assert!(j0.get(m3::K_MAXV).is_none() && j0.get(m3::K_MAXA).is_none(), "no cap key: the state is dip89's");
    assert_eq!(m3::cap_why(&k, 110_000_000_000, Some(5_000)), None);
    k.max_vsol = Some(85_000_000_000); k.max_age = Some(300);
    assert_eq!((k.json()[m3::K_MAXV].as_f64(), k.json()[m3::K_MAXA].as_u64()), (Some(85.0), Some(300)));
    assert_eq!((m3::cap_why(&k, 106_000_000_000, Some(377)), m3::cap_why(&k, 60_000_000_000, Some(377)), m3::cap_why(&k, 60_000_000_000, Some(300)), m3::cap_why(&k, 85_000_000_000, None), m3::cap_why(&k, 0, None)),
        (Some("max_vsol"), Some("max_age"), None, None, None), "the r142 fill D8jbmzwd (106 SOL reserve, 377 slots old) is above both");
}
