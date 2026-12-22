// =====================================================================================================================
// dip89 tests: BUNDLEBAIT (owner pre-approved 22 Dec 2026), the bait-dump filters of the re-arm arm. The engine: ps89_bb.rs (keys, the
// holds, the records, the live skips), psrearm.rs (the checks right after rule C), src/bundlebait.rs (the pure state and rules, with
// its own unit tests: the run walker, both rules).
//  * GOLDEN: both mode keys absent, or "off" with every key = the dip63 digest (dip88 byte for byte); log = the same once its own
//    fields / records / lines are cut (no decision changed).
//  * the keys, each key's first-read HOLD, the reload, the refusals, the hot changes
//  * log: every re-arm arm record (and its fill) carries "bundlebait"; live: the window is not armed (the skip record, the line, the
//    shadow record, the counters); rule A before rule B; not covered = armed
//  * its place: after the fresh_holders skip and FLEETSHIELD, BEFORE FRESHWHALE (both live: a window both would skip is BUNDLEBAIT's);
//    FRESHWHALE's skip record carries "bundlebait"; a BUNDLEBAIT skip record carries "nohist" (and "fleetra")
//  * its state is its own: "rearm_fleetra" (FLEETSHIELD's per-wallet first buys) and TOOLMARK off
//  * PARITY: real re-arm windows (tape txs + the journals' dumps, testdata/dip89/parity_windows.json) through the probe: the arm
//    record's verdicts = the study's CSV columns J / M4E
// =====================================================================================================================
use super::*;
use super::dip65_tests::{ctl_file, cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use super::ps65_rg::ctl_parse as rg_parse;
use super::ps89_bb::{ctl_parse as bb_parse, KEYS, K_A, K_B, K_PCT, ON_SKIPS, WHY_A, WHY_B};
use arbx::bundlebait as bb;
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
/// x % of supply in raw tokens (exact for the halves used here: 8.5 -> 85_000_000_000_000)
fn pct(x: f64) -> u64 { (x * 1e13).round() as u64 }
fn w(k: u8) -> Pk { [k; 32] }
/// the fee settings of the scripted launches: the default fee, the 61oZ template, a third one
const DEF: bb::Fee = bb::Fee { fee: 5_000, cup: None, cul: None };
const F61: bb::Fee = bb::Fee { fee: 5_001, cup: Some(1), cul: Some(135_000) };
const FX: bb::Fee = bb::Fee { fee: 10_000, cup: None, cul: None };

#[test]
fn dip89_ctl_parse() {
    // no dip89 key: nothing
    let c = bb_parse(br#"{"rearm_nohist": "live", "toolmark": "log"}"#).unwrap();
    assert!(!c.any && c.a == Kv::Absent && c.b == Kv::Absent && c.pct == Kv::Absent && c.errs.is_empty());
    let c = bb_parse(br#"{"bundlebait": "live", "bundlebait_b": "log", "bundlebait_b_pct": 8.0}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!((c.a, c.b, c.pct), (Kv::Val(Mode::Live), Kv::Val(Mode::Log), Kv::Val(8.0)));
    let c = bb_parse(br#"{"bundlebait": "off", "bundlebait_b": null}"#).unwrap();
    assert_eq!((c.a, c.b, c.any), (Kv::Val(Mode::Off), Kv::Absent, true));
    // the threshold's range: 1.0..50.0 (an integer is a number too)
    for (j, want) in [("1.0", Some(1.0)), ("1", Some(1.0)), ("50", Some(50.0)), ("50.0", Some(50.0)), ("7.25", Some(7.25))] {
        assert_eq!(bb_parse(format!("{{\"bundlebait_b_pct\": {j}}}").as_bytes()).unwrap().pct, Kv::Val(want.unwrap()), "{j}");
    }
    for j in ["0.99", "50.01", "0", "-8", "\"8\"", "true", "[8]"] {
        let c = bb_parse(format!("{{\"bundlebait_b_pct\": {j}}}").as_bytes()).unwrap();
        assert!(c.pct == Kv::Bad && c.errs.len() == 1 && c.errs[0].0 == K_PCT && c.errs[0].1.contains("a number 1.0..50.0"), "{j}: {:?}", c.errs);
    }
    // bad modes: refused, with the reason; each key on its own
    for b in [&br#"{"bundlebait": "yes"}"#[..], br#"{"bundlebait": true}"#, br#"{"bundlebait": "LIVE"}"#, br#"{"bundlebait": 1}"#] {
        let c = bb_parse(b).unwrap();
        assert!(c.any && c.a == Kv::Bad && c.b == Kv::Absent && c.errs.len() == 1 && c.errs[0].0 == K_A && c.errs[0].1.contains("off | log | live"), "{}: {:?}", String::from_utf8_lossy(b), c.errs);
    }
    let c = bb_parse(br#"{"bundlebait": "log", "bundlebait_b": "on"}"#).unwrap();
    assert!(c.a == Kv::Val(Mode::Log) && c.b == Kv::Bad && c.errs.len() == 1 && c.errs[0].0 == K_B);
    assert!(bb_parse(b"[1]").is_err() && bb_parse(b"{").is_err());
    // the other readers of the control file do not know these keys (rule C's reader: no dip65 key here)
    let r = rg_parse(br#"{"bundlebait": "live", "bundlebait_b": "live", "bundlebait_b_pct": 8.0}"#).unwrap();
    assert!(!r.any && r.errs.is_empty());
    // the RA skip shadow writes both live skips in full (the paper scores what they skip)
    for why in [WHY_A, WHY_B] { assert!(ps73_rss::FULL.contains(&why) && ps73_rss::rate_of(why, 0.1) == 1.0, "{why}"); }
    assert_eq!((WHY_A, WHY_B, KEYS), ("rearm_bundlebait", "rearm_bundlebait_b", ["bundlebait", "bundlebait_b", "bundlebait_b_pct"]));
    assert_eq!(ON_SKIPS, ["fresh_holders", "rearm_fleet_fp", "rearm_nohist"]);
}

/// GOLDEN (the dip63 parity tapes through the probe, r124's flags):
///  * both mode keys absent = the dip63 digest (dip88 byte for byte)
///  * "bundlebait": "off", "bundlebait_b": "off" and the threshold = the same digest (nothing written, nothing tracked)
///  * both at "log" (and "live" at the first read: HELD at log) = the same digest once the "bundlebait" fields, the dip89 records and
///    lines are cut: no decision changed; every re-arm arm record carried the field
#[test]
fn dip89_golden_absent_off_and_log() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let p = golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json");
    let (d0, n0, arms0, _) = ra_digest(&p);
    assert_eq!(d0, DIP63_GOLDEN_RA, "both keys absent: dip88 byte for byte");
    let p = golden_ra_lines(&with(r#""bundlebait": "off", "bundlebait_b": "off", "bundlebait_b_pct": 8.0"#)).unwrap();
    let (d, n, ..) = ra_digest(&p);
    eprintln!("dip89 golden, both keys off + the threshold: {n} lines, sha256 {d}");
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "\"off\": nothing written");
    for (name, keys) in [("log", r#""bundlebait": "log", "bundlebait_b": "log""#), ("live at the first read (HELD)", r#""bundlebait": "live", "bundlebait_b": "live", "bundlebait_b_pct": 9.5"#)] {
        let p = golden_ra_lines(&with(keys)).unwrap();
        let (mut fields, mut own) = (0usize, 0usize);
        let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            // the field is cut out of the TEXT (a parse + print of the record would move float digits)
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"] == "presend_live_ledger_mode" && v.get("dip89").is_some() { own += 1; return None; }
                assert!(v["why"] != WHY_A && v["why"] != WHY_B, "log / held: never a BUNDLEBAIT skip: {j}");
                match cut_key(j, "bundlebait") { Some(x) => { fields += 1; Some(format!("R {x}")) } None => Some(l.clone()) }
            } else if let Some(j) = l.strip_prefix("F ") {
                Some(format!("F {}", cut_key(j, "dip89_bundlebait").unwrap_or_else(|| j.to_string())))
            } else if l.starts_with("L ") && (l.contains("dip89") || l.contains("DIP89") || l.contains("BUNDLEBAIT")) { own += 1; None } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        let arm_fields = p.iter().flat_map(|x| x.1.iter()).filter(|l| l.starts_with("R ") && l.contains("\"ev\":\"presend_live_arm\"") && l.contains("\"kind\":\"rearm\"") && l.contains("\"bundlebait\":{\"a\":{")).count();
        eprintln!("dip89 golden, {name}: {n} lines after the cut, {arms} re-arm arms, {fills} re-arm fills | bundlebait on {fields} records ({arm_fields} arm records), {own} dip89 records / lines out, sha256 {d}");
        assert!(own >= 2 && arms == arms0 && arm_fields == arms && fields >= arms + fills, "every re-arm arm record carries bundlebait: {arm_fields} of {arms}; {fields} fields, {fills} fills");
        assert_eq!(d, DIP63_GOLDEN_RA, "{name}: BUNDLEBAIT in log must not change a decision");
    }
}

// ---- the probe and the event loop around it (dip74_tests' Ctx, with the tx's fee payer / fee / ComputeBudget settings) ----------------
struct Ctx { p: PsLive, _atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: HashMap<Pk, Launch>, recs: Vec<serde_json::Value>, lines: Vec<String> }
struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(mint: Pk) -> Tk { Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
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
impl Ctx {
    fn with(extra: &[&str], sh: arbx::presend::Params) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &sh, true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(cfg, USER);
        let mut c = Ctx { p, _atx: atx, orx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new() };
        c.drain();
        c
    }
    fn new(extra: &[&str]) -> Ctx { Ctx::with(extra, arbx::presend::Params::default()) }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    /// one executed tx: its slot, block index, fee payer, fee fingerprint, events
    fn txf(&mut self, slot: u64, idx: u64, payer: Pk, fee: bb::Fee, mayhem: bool, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x89;
        if let Some(m) = trades.first().map(|t| t.mint).or_else(|| creates.first().map(|c| c.mint)) { sig[17..49].copy_from_slice(&m); }
        let x = arbx::feeds::ExecInfo { index: idx, fee: fee.fee, ok: true, trades, creates, mayhem };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], cu_price_micro: fee.cup, cu_limit: fee.cul, ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>) { let payer = trades.first().map_or([0x77; 32], |t| t.user); self.txf(slot, idx, payer, DEF, false, trades, vec![]); }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn apply(&mut self, j: &str) { self.p.bb89_apply(bb_parse(j.as_bytes()), "test"); self.drain(); }
    fn tick(&mut self, slot: u64) { self.p.tick(slot, None); self.drain(); }
    /// A LAUNCH: the create tx at (s0, block index 10) with the creator's own buy of `dev` % in it, then the create-slot buys
    /// (block index, wallet, % of supply, fee)
    fn launch(&mut self, k: u8, s0: u64, dev: f64, buys: &[(u64, Pk, f64, bb::Fee)]) -> Tk {
        let mut tk = Tk::new([k; 32]);
        self.launches.insert(tk.mint, tk.launch.clone());
        let d = tk.buy_tok(CREATOR, pct(dev));
        self.txf(s0, 10, CREATOR, DEF, false, vec![d], vec![tk.create()]);
        for (idx, who, x, fee) in buys { let e = tk.buy_tok(*who, pct(*x)); self.txf(s0, *idx, *who, *fee, false, vec![e], vec![]); }
        tk
    }
    fn arm_of(&self, m: &Pk) -> Option<serde_json::Value> { self.ev("presend_live_arm").into_iter().find(|r| r["mint"] == b58(m).as_str()) }
    fn skip_of(&self, m: &Pk, why: &str) -> Option<serde_json::Value> { self.ev("presend_live_skip").into_iter().find(|r| r["mint"] == b58(m).as_str() && r["why"] == why) }
    fn has_window(&self, m: &Pk) -> bool { self.p.armed.contains_key(m) || self.p.wins.values().any(|x| x.mint == *m) || self.p.sh.wins.lock().unwrap().iter().any(|x| x.mint == *m) }
}
/// the slot clock moves on any executed pump tx: a filler token's small buys, one per slot in [from, to]
fn clock(c: &mut Ctx, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); c.tx(s, 900, vec![e]); } }

const A: Pk = [0xA1; 32];
const B: Pk = [0xB1; 32];
const C: Pk = [0xC3; 32];
const D: Pk = [0xD1; 32];
/// THE SCENE (created at slot 1000, each dump in slot 1005, the holders checks at 1008):
///   BAIT   (mint 3): A 7%, B 8.5%, C 3% back-to-back on one fee; A dumps        -> rule A skip; rule B no (holder 8.5% > 8%)
///   SMALL  (mint 4): A 7%, B 7.5% back-to-back (a run of 2); A dumps             -> rule A no; rule B skip (holder 7.5%)
///   BOTH   (mint 5): A 7%, B 7.5%, C 3%, D 2% (A on another fee); A dumps        -> rule A skip (3 others match); rule B skip
///   CLEAN  (mint 6): A 7% right after the create, a gap, then B 8.5%, C 3%; A dumps -> neither (a run of 1; holder 8.5%)
///   DEVDUMP (mint 7): the creator bought 7% in the create tx, B 7.5% next; the creator dumps -> neither (the seller is the creator)
struct Scene { c: Ctx, bait: Tk, small: Tk, both: Tk, clean: Tk, dev: Tk }
fn scene(extra: &[&str], keys: &[&str], pre: impl Fn(&mut Ctx)) -> Scene {
    let mut c = Ctx::new(extra);
    pre(&mut c);
    for k in keys { c.apply(k); }
    c.p.rss73_apply(ps73_rss::ctl_parse(br#"{"rearm_skip_shadow": "log"}"#), "test");
    let mut z = c.launch(90, 999, 0.5, &[]);
    let mut bait = c.launch(3, 1000, 0.5, &[(11, A, 7.0, F61), (12, B, 8.5, F61), (13, C, 3.0, F61)]);
    let mut small = c.launch(4, 1000, 0.5, &[(11, A, 7.0, F61), (12, B, 7.5, F61)]);
    let mut both = c.launch(5, 1000, 0.5, &[(11, A, 7.0, FX), (12, B, 7.5, DEF), (13, C, 3.0, DEF), (14, D, 2.0, DEF)]);
    let mut clean = c.launch(6, 1000, 0.5, &[(11, A, 7.0, F61), (13, B, 8.5, F61), (14, C, 3.0, F61)]);
    let mut dev = c.launch(7, 1000, 7.0, &[(11, B, 7.5, F61)]);
    clock(&mut c, &mut z, 1001, 1004);
    for (i, (tk, seller)) in [(&mut bait, A), (&mut small, A), (&mut both, A), (&mut clean, A), (&mut dev, CREATOR)].into_iter().enumerate() {
        let d = tk.sell_tok(seller, pct(7.0));
        c.tx(1005, 20 + i as u64, vec![d]);
    }
    clock(&mut c, &mut z, 1006, 1008);
    Scene { c, bait, small, both, clean, dev }
}
fn bbj(a: Option<(bool, u64, u64, bool, bool, &str)>, b: Option<(bool, bool, bool, f64, f64, &str)>) -> serde_json::Value {
    let mut j = serde_json::json!({});
    if let Some((ws, run_n, same, si, hi, mode)) = a { j["a"] = serde_json::json!({"would_skip": ws, "cov": true, "run_n": run_n, "same": same, "seller_in": si, "holder_in": hi, "mode": mode}); }
    if let Some((ws, cs, own, hp, thr, mode)) = b { j["b"] = serde_json::json!({"would_skip": ws, "cov": true, "seller_cs": cs, "seller_own": own, "holder_pct": hp, "thr": thr, "mode": mode}); }
    j
}

/// LOG: nothing is skipped; every re-arm arm record carries both verdicts (only the part whose key is on); the fill record carries
/// its window's; the counters; the status / run_end / filter-state parts
#[test]
fn dip89_log_annotates_every_arm() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let s = scene(&[], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#], |_| {});
    let c = &s.c;
    assert_eq!((c.p.bb89.a, c.p.bb89.b, c.p.bb89.pct, c.p.bb89.held_a, c.p.bb89.held_b, c.p.bb89.used), (Mode::Log, Mode::Log, 8.0, false, false, true));
    for (tk, want) in [(&s.bait, bbj(Some((true, 3, 3, true, true, "log")), Some((false, true, false, 8.5, 8.0, "log")))),
        (&s.small, bbj(Some((false, 2, 2, true, true, "log")), Some((true, true, false, 7.5, 8.0, "log")))),
        (&s.both, bbj(Some((true, 4, 3, true, true, "log")), Some((true, true, false, 7.5, 8.0, "log")))),
        (&s.clean, bbj(Some((false, 1, 1, true, false, "log")), Some((false, true, false, 8.5, 8.0, "log")))),
        (&s.dev, bbj(Some((false, 1, 1, false, true, "log")), Some((false, true, true, 7.5, 8.0, "log"))))] {
        let a = c.arm_of(&tk.mint).unwrap_or_else(|| panic!("log: armed: mint {}", tk.mint[0]));
        assert_eq!(a["bundlebait"], want, "mint {}: {a}", tk.mint[0]);
        assert_eq!((a["kind"].as_str(), a["holders"][0]["pct"].as_f64()), (Some("rearm"), want["b"]["holder_pct"].as_f64()));
        assert!(c.has_window(&tk.mint), "log: the sender has the window");
    }
    assert!(!c.recs.iter().any(|r| r["why"] == WHY_A || r["why"] == WHY_B) && !c.lines.iter().any(|l| l.contains("BUNDLEBAIT SKIP")));
    let n = &c.p.bb89.n;
    assert_eq!((n.a, n.b), (ps89_bb::Rule89 { arms: 5, would: 2, skipped: 0, uncov: 0 }, ps89_bb::Rule89 { arms: 5, would: 2, skipped: 0, uncov: 0 }));
    // the filler token (mint 90) and the five launches are tracked; their create-slot trade events
    assert_eq!((c.p.bb89.core.mints(), c.p.bb89.core.events()), (6, 6 + 3 + 2 + 4 + 3 + 1));
    // the change record and line
    let ch = c.ev("presend_live_ledger_mode").into_iter().find(|r| r.get("dip89").is_some() && r["ok"] == true).expect("the change record");
    assert_eq!((ch["dip89"].clone(), ch["was"]["dip89"].clone()), (serde_json::json!({"bundlebait": "log", "bundlebait_b": "log"}), serde_json::json!({"bundlebait": "off", "bundlebait_b": "off"})), "{ch}");
    let l = c.lines.iter().find(|l| l.contains("PRESEND LIVE LEDGER MODES dip89: bundlebait \"off\" -> \"log\", bundlebait_b \"off\" -> \"log\" (test) | ")).expect("the change line");
    assert!(l.contains("BUNDLEBAIT A (launch run) LOG: re-arm arm records get bundlebait.a") && l.contains("BUNDLEBAIT B (create-slot seller) LOG: re-arm arm records get bundlebait.b") && l.contains("holds <= 8% of supply")
        && l.contains("| T2 untouched | mints created before now are not covered (cov false: never skipped)"), "{l}");
    // the status line's part, run_end's, the filter state's
    let st = c.p.bb89_status();
    assert_eq!(st, " | DIP89 BUNDLEBAIT A LOG: judged 5 would_skip 2 skipped live 0 not covered 0 | B LOG: judged 5 would_skip 2 skipped live 0 not covered 0 (holder <= 8%) | mints 6 create-slot trades 19 | on other filters' skips: fresh_holders 0 (A 0 B 0) fleet 0 (A 0 B 0) FRESHWHALE 0 (A 0 B 0)");
    // ITS STATE IS ITS OWN: FLEETSHIELD ("rearm_fleetra": its per-wallet first buys) is off and tracks nothing; TOOLMARK is off
    assert!(c.p.rg65.a == Mode::Off && !c.p.rg65.used && c.p.rg65.core.mints() == 0 && !c.p.cfg.toolmark, "rearm_fleetra / toolmark off");
    let fin = c.p.bb89_finish().unwrap();
    assert_eq!((fin["bundlebait"].as_str(), fin["bundlebait_b"].as_str(), fin["bundlebait_b_pct"].as_f64(), fin["a"]["would_skip"].as_u64(), fin["b"]["judged"].as_u64(), fin["state"]["mints"].as_u64(), fin["held_a"].as_bool()),
        (Some("log"), Some("log"), Some(8.0), Some(2), Some(5), Some(6), Some(false)), "{fin}");
    assert_eq!(c.p.fs_map().get("dip89_bundlebait").cloned(), Some(serde_json::json!({"bundlebait": "log", "bundlebait_b": "log", "bundlebait_b_pct": 8.0})));
    // a re-arm fill record carries its window's verdicts; a T2 fill never
    let mut c = s.c;
    let wid = c.arm_of(&s.bait.mint).unwrap()["w"].as_u64().unwrap();
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "kind": "rearm", "w": wid});
    c.p.bb89_fill(&mut rec, wid, true);
    assert_eq!(rec["bundlebait"], bbj(Some((true, 3, 3, true, true, "log")), Some((false, true, false, 8.5, 8.0, "log"))));
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": wid});
    c.p.bb89_fill(&mut rec, wid, false);
    assert!(rec.get("bundlebait").is_none());
    // only rule B on: only its part; only rule A on: only its part
    let s = scene(&[], &[r#"{"bundlebait_b": "log", "bundlebait_b_pct": 7.5}"#], |_| {});
    assert_eq!(s.c.arm_of(&s.small.mint).unwrap()["bundlebait"], bbj(None, Some((true, true, false, 7.5, 7.5, "log"))));
    assert_eq!((s.c.p.bb89.n.a.arms, s.c.p.bb89.n.b.arms), (0, 5));
    let s = scene(&[], &[r#"{"bundlebait": "log"}"#], |_| {});
    assert_eq!(s.c.arm_of(&s.bait.mint).unwrap()["bundlebait"], bbj(Some((true, 3, 3, true, true, "log")), None));
    assert!(s.c.p.bb89_status().contains(" | B OFF: judged 0 would_skip 0"));
}

/// RULE A LIVE: the bait launch is NOT armed: no window, no sender window (no try), the skip record (the verdicts, nohist, the
/// holders), its line, the shadow record with the reason; the others arm as usual (their records say the rule was live). Rule A is
/// decided before rule B. "off" again: nothing
#[test]
fn dip89_rule_a_live_skip() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let s = scene(&[], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "live", "bundlebait_b": "log"}"#], |_| {});
    let c = &s.c;
    assert_eq!((c.p.bb89.a, c.p.bb89.b, c.p.bb89.held_a), (Mode::Live, Mode::Log, false));
    // BAIT and BOTH: skipped by rule A
    for (tk, run_n, same, hp, b_would) in [(&s.bait, 3u64, 3u64, 8.5, false), (&s.both, 4, 3, 7.5, true)] {
        assert!(c.arm_of(&tk.mint).is_none() && !c.has_window(&tk.mint), "mint {}: no arm record, no window, no sender window", tk.mint[0]);
        assert!(!c.recs.iter().any(|r| r["ev"] == "presend_attempt" && r["mint"] == b58(&tk.mint).as_str()));
        let sk = c.skip_of(&tk.mint, WHY_A).expect("the skip record");
        assert_eq!((sk["kind"].as_str(), sk["why"].as_str(), sk["dump"]["seller"].as_str(), sk["dump"]["slot"].as_u64()), (Some("rearm"), Some("rearm_bundlebait"), Some(b58(&A).as_str()), Some(1005)), "{sk}");
        assert_eq!(sk["bundlebait"], bbj(Some((true, run_n, same, true, true, "live")), Some((b_would, true, false, hp, 8.0, "log"))), "{sk}");
        assert_eq!((sk["check_slot"].as_u64(), sk["arm_slot"].as_u64(), sk["en_slot"].as_u64(), sk["deferred"].is_null()), (Some(1008), Some(1008), Some(1005 + 3 + 20), true), "{sk}");
        assert_eq!((sk["holders"][0]["w"].as_str(), sk["holders"][0]["pct"].as_f64()), (Some(b58(&B).as_str()), Some(hp)));
        // rule C's verdict on the skipped window (no r5 here: null), its mode
        assert_eq!(sk["nohist"], serde_json::json!({"would_skip": null, "name": "FRESHWHALE", "mode": "off"}));
        assert!(sk.get("fleetra").is_none() && sk.get("r5").is_none());
        // the shadow record right after the skip record: the would-window in full, tagged with the reason
        let i = c.recs.iter().position(|r| r["ev"] == "presend_live_skip" && r["why"] == WHY_A && r["mint"] == b58(&tk.mint).as_str()).unwrap();
        let shd = &c.recs[i + 1];
        assert_eq!((shd["ev"].as_str(), shd["why"].as_str(), shd["mint"].as_str(), shd["sample"].as_f64(), shd["lo"].as_u64(), shd["hi"].as_u64()),
            (Some("presend_live_rearm_skip_shadow"), Some("rearm_bundlebait"), Some(b58(&tk.mint).as_str()), Some(1.0), Some(1008), Some(1028)), "{shd}");
    }
    let ln: Vec<&String> = c.lines.iter().filter(|l| l.contains("PRESEND LIVE REARM BUNDLEBAIT SKIP")).collect();
    assert_eq!(ln.len(), 2, "{:?}", c.lines);
    assert_eq!(*ln[0], format!("  PRESEND LIVE REARM BUNDLEBAIT SKIP {} | dump {} 7.0% slot 1005 | rule A (launch run): 3 wallets bought back-to-back right after the create, 3 of them on one fee setting, the seller and the largest holder {} are both among them | no window",
        b58(&s.bait.mint), &b58(&A)[..8], &b58(&B)[..8]));
    assert!(ln[1].contains(&b58(&s.both.mint)) && ln[1].contains("rule A (launch run): 4 wallets bought back-to-back right after the create, 3 of them on one fee setting"), "{}", ln[1]);
    // SMALL (rule B would skip, but rule B is log), CLEAN, DEVDUMP: armed; their records say rule A was live
    assert_eq!(c.arm_of(&s.small.mint).expect("armed")["bundlebait"], bbj(Some((false, 2, 2, true, true, "live")), Some((true, true, false, 7.5, 8.0, "log"))));
    assert_eq!(c.arm_of(&s.clean.mint).expect("armed")["bundlebait"]["a"]["mode"], "live");
    assert!(c.has_window(&s.small.mint) && c.has_window(&s.clean.mint) && c.has_window(&s.dev.mint));
    let n = &c.p.bb89.n;
    assert_eq!((n.a, n.b), (ps89_bb::Rule89 { arms: 5, would: 2, skipped: 2, uncov: 0 }, ps89_bb::Rule89 { arms: 5, would: 2, skipped: 0, uncov: 0 }));
    assert_eq!((c.p.rm.as_ref().unwrap().st.skips.get(WHY_A).copied(), c.p.rm.as_ref().unwrap().st.skips.get(WHY_B).copied(), c.p.rm.as_ref().unwrap().st.windows), (Some(2), None, 3));
    assert!(c.p.bb89_status().starts_with(" | DIP89 BUNDLEBAIT A LIVE: judged 5 would_skip 2 skipped live 2 not covered 0 | B LOG: judged 5 would_skip 2 skipped live 0"), "{}", c.p.bb89_status());
    let fin = c.p.bb89_finish().unwrap();
    assert_eq!((fin["a"]["skipped"].as_u64(), fin["b"]["skipped"].as_u64(), fin["bundlebait"].as_str()), (Some(2), Some(0), Some("live")), "{fin}");
    assert_eq!(c.p.rss73.n.by_why.get(WHY_A).copied(), Some(2));
    let l = c.lines.iter().rev().find(|l| l.contains("PRESEND LIVE LEDGER MODES dip89: bundlebait \"log\" -> \"live\"")).expect("the change line");
    assert!(l.contains("BUNDLEBAIT A (launch run) LIVE: a re-arm window whose arm verdict bundlebait.a.would_skip is true") && l.contains("is NOT armed (skip rearm_bundlebait); not covered = armed") && !l.contains("mints created before now"), "{l}");
    // both keys back to "off" (and absent): the same scene arms everything, no field, the state is gone
    for off in [r#"{"bundlebait": "off", "bundlebait_b": "off"}"#, r#"{"note": "no dip89 key"}"#] {
        let s = scene(&[], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "live", "bundlebait_b": "live"}"#, off], |_| {});
        assert_eq!((s.c.p.bb89.a, s.c.p.bb89.b, s.c.p.bb89.core.mints(), s.c.p.bb89.since), (Mode::Off, Mode::Off, 0, None));
        for tk in [&s.bait, &s.small, &s.both, &s.clean, &s.dev] { assert!(s.c.arm_of(&tk.mint).expect("off: armed").get("bundlebait").is_none()); }
        assert!(!s.c.recs.iter().any(|r| r["why"] == WHY_A || r["why"] == WHY_B));
    }
}

/// RULE B LIVE and its threshold (a hot key): the small-holder launches are not armed; rule A first when both are live; the
/// threshold moved under the holder's share lets the window arm
#[test]
fn dip89_rule_b_live_skip_and_threshold() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // rule B live, rule A log: SMALL and BOTH are skipped by rule B; BAIT (rule A's, in log) arms
    let s = scene(&[], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "log", "bundlebait_b": "live"}"#], |_| {});
    let c = &s.c;
    for (tk, a_would, run_n, same) in [(&s.small, false, 2u64, 2u64), (&s.both, true, 4, 3)] {
        assert!(c.arm_of(&tk.mint).is_none() && !c.has_window(&tk.mint));
        let sk = c.skip_of(&tk.mint, WHY_B).expect("the skip record");
        assert_eq!((sk["kind"].as_str(), sk["why"].as_str()), (Some("rearm"), Some("rearm_bundlebait_b")));
        assert_eq!(sk["bundlebait"], bbj(Some((a_would, run_n, same, true, true, "log")), Some((true, true, false, 7.5, 8.0, "live"))), "{sk}");
        assert!(sk["nohist"].is_object() && sk["holders"].as_array().is_some_and(|h| h.len() == 1));
    }
    let ln: Vec<&String> = c.lines.iter().filter(|l| l.contains("PRESEND LIVE REARM BUNDLEBAIT SKIP")).collect();
    assert_eq!(ln.len(), 2);
    assert_eq!(*ln[0], format!("  PRESEND LIVE REARM BUNDLEBAIT SKIP {} | dump {} 7.0% slot 1005 | rule B (create-slot seller): the seller first bought in the create slot (not the creator / payer), the largest holder {} holds 7.50% <= 8% | no window",
        b58(&s.small.mint), &b58(&A)[..8], &b58(&B)[..8]));
    assert_eq!(c.arm_of(&s.bait.mint).expect("rule A is log: armed")["bundlebait"], bbj(Some((true, 3, 3, true, true, "log")), Some((false, true, false, 8.5, 8.0, "live"))));
    assert!(c.arm_of(&s.clean.mint).is_some() && c.arm_of(&s.dev.mint).is_some(), "the creator's own dump is never rule B's");
    // rule B's first-buy state is BUNDLEBAIT's own: "rearm_fleetra" is off (FLEETSHIELD tracks no wallet)
    assert!(c.p.rg65.a == Mode::Off && c.p.rg65.core.mints() == 0 && c.p.rg65.core.wallets() == 0);
    assert_eq!((c.p.bb89.n.a.skipped, c.p.bb89.n.b.skipped, c.p.bb89.n.b.would, c.p.rm.as_ref().unwrap().st.skips.get(WHY_B).copied(), c.p.rss73.n.by_why.get(WHY_B).copied()), (0, 2, 2, Some(2), Some(2)));
    // BOTH LIVE: rule A is decided first (BAIT, BOTH: rearm_bundlebait), rule B takes SMALL
    let s = scene(&[], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "live", "bundlebait_b": "live"}"#], |_| {});
    let c = &s.c;
    assert!(c.skip_of(&s.bait.mint, WHY_A).is_some() && c.skip_of(&s.both.mint, WHY_A).is_some() && c.skip_of(&s.both.mint, WHY_B).is_none() && c.skip_of(&s.small.mint, WHY_B).is_some());
    assert_eq!(c.skip_of(&s.both.mint, WHY_A).unwrap()["bundlebait"], bbj(Some((true, 4, 3, true, true, "live")), Some((true, true, false, 7.5, 8.0, "live"))));
    assert_eq!((c.p.bb89.n.a.skipped, c.p.bb89.n.b.skipped, c.p.bb89.n.a.would, c.p.bb89.n.b.would, c.p.rm.as_ref().unwrap().st.windows), (2, 1, 2, 2, 2));
    // THE THRESHOLD: 7.0 -> a 7.5% holder is above it (armed); 8.5 -> the 8.5% holders are at it (skipped: <=); a bad value keeps the old one
    let s = scene(&[], &[r#"{"bundlebait_b": "log"}"#, r#"{"bundlebait_b": "live", "bundlebait_b_pct": 7.0}"#], |_| {});
    assert_eq!(s.c.p.bb89.pct, 7.0);
    assert_eq!(s.c.arm_of(&s.small.mint).expect("7.5% > 7.0%: armed")["bundlebait"], bbj(None, Some((false, true, false, 7.5, 7.0, "live"))));
    assert_eq!(s.c.p.bb89.n.b.skipped, 0);
    let s = scene(&[], &[r#"{"bundlebait_b": "log"}"#, r#"{"bundlebait_b": "live", "bundlebait_b_pct": 8.5}"#, r#"{"bundlebait_b": "live", "bundlebait_b_pct": 99}"#], |_| {});
    assert_eq!((s.c.p.bb89.pct, s.c.p.bb89.b, s.c.p.bb89.ctl_errors), (8.5, Mode::Live, 1), "a bad threshold: the old value stays");
    assert!(s.c.lines.iter().any(|l| l.contains("\"bundlebait_b_pct\" REFUSED") && l.contains("a number 1.0..50.0") && l.contains("the old value stays")), "{:?}", s.c.lines);
    for tk in [&s.bait, &s.small, &s.both, &s.clean] { assert!(s.c.skip_of(&tk.mint, WHY_B).is_some(), "mint {}: holder <= 8.5%", tk.mint[0]); }
    assert!(s.c.arm_of(&s.dev.mint).is_some());
    let l = s.c.lines.iter().find(|l| l.contains("bundlebait_b_pct 8.0 -> 8.5")).expect("the change line").clone();
    assert!(l.contains("BUNDLEBAIT B (create-slot seller) LIVE") && l.contains("holds <= 8.5% of supply) is NOT armed (skip rearm_bundlebait_b)"), "{l}");
}

/// THE FIRST-READ HOLD of each mode key through the control FILE, the release, THE RELOAD (the file rewritten, read again by the
/// clock on its mtime), bad values, the key removed
#[test]
fn dip89_hold_first_read_and_reload() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let ctl = ctl_file("hold89", r#"{"bundlebait": "live", "bundlebait_b": "log"}"#);
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    // the first read: rule A's "live" HELD at log (a record + a line); rule B (log) is not held
    assert_eq!((c.p.bb89.a, c.p.bb89.b, c.p.bb89.held_a, c.p.bb89.held_b, c.p.bb89.used), (Mode::Log, Mode::Log, true, false, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == K_A && r["err"] == "held" && r["kept"] == "log" && r["dip89"] == true), "{:?}", c.recs);
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE LEDGER MODES dip89: \"bundlebait\" is HELD (present at the first read): \"live\" stays at log until the key reads something else")), "{:?}", c.lines);
    assert!(c.lines.iter().any(|l| l.contains("BUNDLEBAIT A (launch run) LOG [live HELD]: re-arm arm records get bundlebait.a")), "{:?}", c.lines);
    assert!(c.p.bb89_status().starts_with(" | DIP89 BUNDLEBAIT A LOG (live HELD): judged 0"), "{}", c.p.bb89_status());
    assert_eq!(c.p.fs_map().get("dip89_bundlebait").map(|j| j["bundlebait"].clone()), Some(serde_json::json!("log")));
    assert_eq!(c.p.bb89_finish().unwrap()["held_a"], true);
    let reload = |c: &mut Ctx, json: &str| {
        std::thread::sleep(Duration::from_millis(15));
        std::fs::write(&ctl, json).unwrap();
        if let Some(x) = c.p.bb89.ctl.as_mut() { x.2 = Instant::now() - Duration::from_secs(11); }
        c.tick(10);
    };
    // "live" still in the file: still held; rule B going live now is a normal change (only a FIRST-read live is held)
    reload(&mut c, r#"{"bundlebait": "live", "bundlebait_b": "live", "note": "again"}"#);
    assert_eq!((c.p.bb89.a, c.p.bb89.held_a, c.p.bb89.b, c.p.bb89.held_b), (Mode::Log, true, Mode::Live, false));
    // a bad value does not release the hold and is refused
    let n0 = c.p.bb89.ctl_errors;
    reload(&mut c, r#"{"bundlebait": "yes", "bundlebait_b": "live"}"#);
    assert_eq!((c.p.bb89.a, c.p.bb89.held_a, c.p.bb89.ctl_errors), (Mode::Log, true, n0 + 1));
    assert!(c.lines.iter().any(|l| l.contains("\"bundlebait\" REFUSED") && l.contains("off | log | live") && l.contains("the old value stays")), "{:?}", c.lines);
    // "log" releases it; then "live" goes LIVE (the change record + line)
    reload(&mut c, r#"{"bundlebait": "log", "bundlebait_b": "live"}"#);
    assert_eq!((c.p.bb89.a, c.p.bb89.held_a), (Mode::Log, false));
    reload(&mut c, r#"{"bundlebait": "live", "bundlebait_b": "live"}"#);
    assert_eq!((c.p.bb89.a, c.p.bb89.held_a, c.p.bb89.b), (Mode::Live, false, Mode::Live));
    let ch = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == true && r.get("dip89").is_some()).next_back().unwrap();
    assert_eq!((ch["dip89"].clone(), ch["was"]["dip89"].clone()), (serde_json::json!({"bundlebait": "live"}), serde_json::json!({"bundlebait": "log"})), "{ch}");
    assert!(c.p.bb89_status().starts_with(" | DIP89 BUNDLEBAIT A LIVE: judged 0") && c.p.bb89_status().contains(" | B LIVE: judged 0"), "{}", c.p.bb89_status());
    // a bad value while live: stays live
    reload(&mut c, r#"{"bundlebait": 7, "bundlebait_b": "live"}"#);
    assert_eq!(c.p.bb89.a, Mode::Live);
    // the keys removed: off, the state dropped
    reload(&mut c, r#"{"note": "no dip89 key"}"#);
    assert_eq!((c.p.bb89.a, c.p.bb89.b, c.p.bb89.held_a, c.p.bb89.since), (Mode::Off, Mode::Off, false, None));
    let fin = c.p.bb89_finish().unwrap();
    assert_eq!((fin["bundlebait"].as_str(), fin["bundlebait_b"].as_str(), fin["held_a"].as_bool()), (Some("off"), Some("off"), Some(false)), "{fin}");
    let _ = std::fs::remove_file(&ctl);
    // BOTH keys "live" at the first read: both held; the scene arms everything (log)
    let ctl = ctl_file("hold89b", r#"{"bundlebait": "live", "bundlebait_b": "live"}"#);
    let s = scene(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl], &[], |_| {});
    assert_eq!((s.c.p.bb89.a, s.c.p.bb89.b, s.c.p.bb89.held_a, s.c.p.bb89.held_b), (Mode::Log, Mode::Log, true, true));
    assert_eq!(s.c.arm_of(&s.bait.mint).expect("held = log: armed")["bundlebait"]["a"], serde_json::json!({"would_skip": true, "cov": true, "run_n": 3, "same": 3, "seller_in": true, "holder_in": true, "mode": "log"}));
    assert!(s.c.arm_of(&s.small.mint).is_some() && !s.c.recs.iter().any(|r| r["why"] == WHY_A || r["why"] == WHY_B));
    let _ = std::fs::remove_file(&ctl);
    // a control file with both keys "off" (or none): nothing of dip89 exists
    for json in [r#"{"bundlebait": "off", "bundlebait_b": "off", "bundlebait_b_pct": 8.0}"#, r#"{"rearm_nohist": "log"}"#] {
        let ctl = ctl_file("off89", json);
        let s = scene(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl], &[], |_| {});
        assert!(!s.c.p.bb89.used && s.c.p.bb89_status().is_empty() && s.c.p.bb89_finish().is_none() && s.c.p.fs_map().get("dip89_bundlebait").is_none());
        assert!(!s.c.recs.iter().any(|r| r.get("dip89").is_some() || r.get("bundlebait").is_some()) && !s.c.lines.iter().any(|l| l.contains("dip89") || l.contains("BUNDLEBAIT")));
        assert_eq!(s.c.p.bb89.core.mints(), 0);
        let _ = std::fs::remove_file(&ctl);
    }
}

/// UNKNOWN = NEVER A SKIP: a mint created before the keys were on is not covered (cov false: armed, even live); a mint whose
/// create slot overflowed the bound; a mayhem launch is not tracked
#[test]
fn dip89_uncovered_is_never_skipped() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    let mut z = c.launch(90, 999, 0.5, &[]);
    // the bait launch BEFORE the keys are on
    let mut old = c.launch(3, 1000, 0.5, &[(11, A, 7.0, F61), (12, B, 7.5, F61), (13, C, 3.0, F61)]);
    assert_eq!(c.p.bb89.core.mints(), 0, "both off: nothing tracked");
    c.apply(r#"{"bundlebait": "log", "bundlebait_b": "log"}"#);
    c.apply(r#"{"bundlebait": "live", "bundlebait_b": "live"}"#);
    assert_eq!(c.p.bb89.since, Some(1000));
    // the same launch AFTER: covered
    let mut new = c.launch(4, 1001, 0.5, &[(11, A, 7.0, F61), (12, B, 7.5, F61), (13, C, 3.0, F61)]);
    // a launch whose create slot holds more trade events than the bound
    let mut big = c.launch(5, 1001, 0.5, &[(11, A, 7.0, F61), (12, B, 7.5, F61), (13, C, 3.0, F61)]);
    for i in 0..bb::MAX_CS as u64 { let e = big.buy([0x30 + (i % 64) as u8; 32], 1_000_000); c.tx(1001, 100 + i, vec![e]); }
    clock(&mut c, &mut z, 1002, 1004);
    for (i, tk) in [&mut old, &mut new, &mut big].into_iter().enumerate() { let d = tk.sell_tok(A, pct(7.0)); c.tx(1005, 20 + i as u64, vec![d]); }
    clock(&mut c, &mut z, 1006, 1008);
    let a = c.arm_of(&old.mint).expect("not covered: armed");
    assert_eq!(a["bundlebait"], serde_json::json!({
        "a": {"would_skip": false, "cov": false, "run_n": null, "same": null, "seller_in": null, "holder_in": null, "mode": "live", "unc": "no_create"},
        "b": {"would_skip": false, "cov": false, "seller_cs": null, "seller_own": null, "holder_pct": 7.5, "thr": 8.0, "mode": "live", "unc": "no_create"}}), "{a}");
    assert!(c.has_window(&old.mint));
    assert!(c.arm_of(&new.mint).is_none() && c.skip_of(&new.mint, WHY_A).is_some(), "the covered launch is skipped");
    let a = c.arm_of(&big.mint).expect("overflow: armed");
    assert_eq!((a["bundlebait"]["a"]["cov"].as_bool(), a["bundlebait"]["a"]["unc"].as_str(), a["bundlebait"]["b"]["unc"].as_str()), (Some(false), Some("overflow"), Some("overflow")), "{a}");
    assert_eq!((c.p.bb89.n.a, c.p.bb89.core.c.ovf_mints), (ps89_bb::Rule89 { arms: 3, would: 1, skipped: 1, uncov: 2 }, 1));
    assert!(c.p.bb89_status().contains("A LIVE: judged 3 would_skip 1 skipped live 1 not covered 2"), "{}", c.p.bb89_status());
    // a mayhem launch: not tracked (the detector does not follow it either)
    let mh = Tk::new([8; 32]);
    let n = c.p.bb89.core.mints();
    c.txf(1009, 10, CREATOR, DEF, true, vec![], vec![mh.create()]);
    assert_eq!(c.p.bb89.core.mints(), n);
    // a failed tx is never fed (ok false)
    let x = arbx::feeds::ExecInfo { index: 11, fee: 5_000, ok: false, trades: vec![], creates: vec![Tk::new([9; 32]).create()], mayhem: false };
    let a = arbx::feeds::Arrival { feed: 0, slot: 1009, t_rx: 1, t_decoded: 1, executed: Some(false), tx: arbx::tx::Tx { keys: vec![CREATOR], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
    c.p.bb89_exec(&a, &x);
    assert_eq!(c.p.bb89.core.mints(), n);
}

/// ITS PLACE AND FRESHWHALE (rule C live skips many of the same windows). BUNDLEBAIT is decided BEFORE rule C: with both live a window
/// both would skip is BUNDLEBAIT's (its skip record carries rule C's verdict "nohist"); the windows BUNDLEBAIT lets through and rule C
/// skips carry "bundlebait" on rule C's skip record; BUNDLEBAIT in log beside rule C live: every rule C skip record carries its verdicts
#[test]
fn dip89_before_freshwhale_and_on_its_skip_records() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // R5's signals on (rule C reads r5.wh_dumps); a cohort wallet holds every token (R5 itself does not skip)
    const R5F: [&str; 6] = ["--presend-live-rearm-r5-skip", "on", "--presend-live-quiet-skip", "on", "--presend-live-fbots", "/unused-in-tests.json"];
    let coh = [0xC0u8; 32];
    let run = |c65: &[&str], c89: &[&str]| -> Scene {
        let mut c = Ctx::new(&R5F);
        c.p.qt.as_mut().unwrap().coh = [coh].into_iter().collect();
        for k in c65 { c.p.rg65_apply(rg_parse(k.as_bytes()), "test"); }
        for k in c89 { c.apply(k); }
        c.p.rss73_apply(ps73_rss::ctl_parse(br#"{"rearm_skip_shadow": "log"}"#), "test");
        let mut z = c.launch(90, 999, 0.5, &[]);
        let mut bait = c.launch(3, 1000, 0.5, &[(11, A, 7.0, F61), (12, B, 8.5, F61), (13, C, 3.0, F61)]);
        let mut small = c.launch(4, 1000, 0.5, &[(11, A, 7.0, F61), (12, B, 7.5, F61)]);
        let mut clean = c.launch(6, 1000, 0.5, &[(11, A, 7.0, F61), (13, B, 8.5, F61), (14, C, 3.0, F61)]);
        for tk in [&mut bait, &mut small, &mut clean] { let e = tk.buy_tok(coh, pct(0.5)); c.tx(1001, 1 + tk.mint[0] as u64, vec![e]); }
        clock(&mut c, &mut z, 1002, 1004);
        for (i, tk) in [&mut bait, &mut small, &mut clean].into_iter().enumerate() { let d = tk.sell_tok(A, pct(7.0)); c.tx(1005, 20 + i as u64, vec![d]); }
        clock(&mut c, &mut z, 1006, 1008);
        let both = Tk::new([5; 32]); let dev = Tk::new([7; 32]);
        Scene { c, bait, small, both, clean, dev }
    };
    // FRESHWHALE LIVE + BUNDLEBAIT LOG: every window is rule C's (no holder has dump history); its skip records carry the verdicts
    let s = run(&[r#"{"rearm_nohist": "log"}"#, r#"{"rearm_nohist": "live"}"#], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#]);
    let c = &s.c;
    for (tk, want) in [(&s.bait, bbj(Some((true, 3, 3, true, true, "log")), Some((false, true, false, 8.5, 8.0, "log")))),
        (&s.small, bbj(Some((false, 2, 2, true, true, "log")), Some((true, true, false, 7.5, 8.0, "log")))),
        (&s.clean, bbj(Some((false, 1, 1, true, false, "log")), Some((false, true, false, 8.5, 8.0, "log"))))] {
        assert!(c.arm_of(&tk.mint).is_none());
        let sk = c.skip_of(&tk.mint, "rearm_nohist").expect("rule C's skip record");
        assert_eq!(sk["nohist"], serde_json::json!({"would_skip": true, "name": "FRESHWHALE", "mode": "live"}));
        assert_eq!(sk["bundlebait"], want, "mint {}: {sk}", tk.mint[0]);
        assert_eq!(sk["r5"]["wh_dumps"], 0);
    }
    // the three windows reached BUNDLEBAIT's place (judged), then rule C skipped them
    assert_eq!((c.p.bb89.n.on_skips, c.p.bb89.n.a, c.p.rg65.n.c_skipped), ([(0, 0, 0), (0, 0, 0), (3, 1, 1)], ps89_bb::Rule89 { arms: 3, would: 1, skipped: 0, uncov: 0 }, 3));
    assert!(c.p.bb89_status().ends_with("FRESHWHALE 3 (A 1 B 1)"), "{}", c.p.bb89_status());
    assert_eq!(c.p.bb89_finish().unwrap()["on_skips"]["rearm_nohist"], serde_json::json!({"records": 3, "a_would": 1, "b_would": 1}));
    // BOTH LIVE: BUNDLEBAIT is decided FIRST: BAIT is rule A's skip and SMALL rule B's (not rule C's, though rule C would skip them:
    // "nohist" says so); CLEAN, which BUNDLEBAIT lets through, is rule C's, with BUNDLEBAIT's verdicts on its record
    let s = run(&[r#"{"rearm_nohist": "log"}"#, r#"{"rearm_nohist": "live"}"#], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "live", "bundlebait_b": "live"}"#]);
    let c = &s.c;
    let sk = c.skip_of(&s.bait.mint, WHY_A).expect("BUNDLEBAIT first: rule A's skip");
    assert_eq!(sk["bundlebait"], bbj(Some((true, 3, 3, true, true, "live")), Some((false, true, false, 8.5, 8.0, "live"))));
    assert_eq!(sk["nohist"], serde_json::json!({"would_skip": true, "name": "FRESHWHALE", "mode": "live"}));
    assert_eq!((sk["r5"]["wh_dumps"].as_u64(), sk["r5"]["holder"].as_str()), (Some(0), Some(b58(&B).as_str())), "{sk}");
    assert!(c.skip_of(&s.bait.mint, "rearm_nohist").is_none() && c.skip_of(&s.small.mint, "rearm_nohist").is_none(), "one skip record per window");
    assert_eq!(c.skip_of(&s.small.mint, WHY_B).expect("rule B's skip")["nohist"]["would_skip"], true);
    let sk = c.skip_of(&s.clean.mint, "rearm_nohist").expect("rule C takes the window BUNDLEBAIT lets through");
    assert_eq!(sk["bundlebait"], bbj(Some((false, 1, 1, true, false, "live")), Some((false, true, false, 8.5, 8.0, "live"))));
    assert!(c.arm_of(&s.bait.mint).is_none() && c.arm_of(&s.small.mint).is_none() && c.arm_of(&s.clean.mint).is_none());
    assert_eq!((c.p.bb89.n.a.skipped, c.p.bb89.n.b.skipped, c.p.bb89.n.a.arms, c.p.bb89.n.on_skips[2], c.p.rg65.n.c_skipped, c.p.rg65.n.c_arms), (1, 1, 3, (1, 0, 0), 1, 1),
        "rule C counts only the window it skipped itself");
    assert_eq!(c.lines.iter().filter(|l| l.contains("PRESEND LIVE REARM BUNDLEBAIT SKIP")).count(), 2);
    assert_eq!(c.lines.iter().filter(|l| l.contains("PRESEND LIVE REARM FRESHWHALE SKIP")).count(), 1);
    // FRESHWHALE LOG + BUNDLEBAIT LIVE: BUNDLEBAIT's skip records carry rule C's verdict; the armed window carries both fields
    let s = run(&[r#"{"rearm_nohist": "log"}"#], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "live", "bundlebait_b": "live"}"#]);
    let c = &s.c;
    let sk = c.skip_of(&s.bait.mint, WHY_A).expect("rule A's skip");
    assert_eq!(sk["nohist"], serde_json::json!({"would_skip": true, "name": "FRESHWHALE", "mode": "log"}));
    let sk = c.skip_of(&s.small.mint, WHY_B).expect("rule B's skip");
    assert_eq!(sk["nohist"]["would_skip"], true);
    let a = c.arm_of(&s.clean.mint).expect("armed");
    assert_eq!((a["nohist"].clone(), a["bundlebait"]["a"]["would_skip"].as_bool()), (serde_json::json!({"would_skip": true, "name": "FRESHWHALE"}), Some(false)), "{a}");
    assert_eq!((c.p.rg65.n.c_arms, c.p.rg65.n.c_would, c.p.rg65.n.c_skipped), (1, 1, 0), "rule C's own counters count armed windows only");
    // FLEETSHIELD (rule A of dip65) in log beside it: BUNDLEBAIT's skip record carries its arm verdict too ("fleetra"); FLEETSHIELD's
    // log would-skip line ("armed as usual") is not written for a window BUNDLEBAIT skips
    let s = run(&[r#"{"rearm_fleetra": "log", "rearm_fleetra_tipmap": "/nonexistent-tipmap.json"}"#], &[r#"{"bundlebait": "log"}"#, r#"{"bundlebait": "live"}"#]);
    let sk = s.c.skip_of(&s.bait.mint, WHY_A).expect("rule A's skip");
    assert_eq!((sk["fleetra"]["name"].as_str(), sk["fleetra"]["cov"].as_bool(), sk["nohist"]["mode"].as_str()), (Some("FLEETSHIELD"), Some(true), Some("off")), "{sk}");
    assert!(s.c.arm_of(&s.clean.mint).is_some_and(|a| a.get("fleetra").is_some() && a.get("bundlebait").is_some()));
}

/// FLEETSHIELD LIVE (rule A of dip65) and the fresh_holders skip are decided BEFORE BUNDLEBAIT: their skip records carry its verdicts,
/// and those windows are not counted as judged
#[test]
fn dip89_after_fleetshield_and_fresh_holders() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // FLEETSHIELD live with the launch template A2 = the bait wallets' (CU price 1, CU limit 135000): the dumper's first buy in the
    // create slot on that template -> rearm_fleet_fp, decided before BUNDLEBAIT (both live)
    let pre = |c: &mut Ctx| {
        for k in [r#"{"rearm_fleetra": "log", "rearm_fleetra_launch_fp": [[1, 135000]], "rearm_fleetra_tipmap": "/nonexistent-tipmap.json"}"#,
            r#"{"rearm_fleetra": "live", "rearm_fleetra_launch_fp": [[1, 135000]], "rearm_fleetra_tipmap": "/nonexistent-tipmap.json"}"#] { c.p.rg65_apply(rg_parse(k.as_bytes()), "test"); }
    };
    let s = scene(&[], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "live", "bundlebait_b": "live"}"#], pre);
    let c = &s.c;
    assert_eq!((c.p.rg65.a, c.p.bb89.a, c.p.bb89.b), (Mode::Live, Mode::Live, Mode::Live));
    // BAIT, SMALL, CLEAN: A dumps, its first buy was in the create slot on the template -> FLEETSHIELD's skip, with BUNDLEBAIT's verdicts
    for (tk, want) in [(&s.bait, bbj(Some((true, 3, 3, true, true, "live")), Some((false, true, false, 8.5, 8.0, "live")))),
        (&s.small, bbj(Some((false, 2, 2, true, true, "live")), Some((true, true, false, 7.5, 8.0, "live")))),
        (&s.clean, bbj(Some((false, 1, 1, true, false, "live")), Some((false, true, false, 8.5, 8.0, "live"))))] {
        let sk = c.skip_of(&tk.mint, "rearm_fleet_fp").unwrap_or_else(|| panic!("mint {}: FLEETSHIELD first; skips {:?}", tk.mint[0], c.ev("presend_live_skip")));
        assert_eq!(sk["bundlebait"], want, "mint {}: {sk}", tk.mint[0]);
        assert!(c.skip_of(&tk.mint, WHY_A).is_none() && c.skip_of(&tk.mint, WHY_B).is_none());
    }
    // BOTH (A bought on another fee setting: not FLEETSHIELD's template): BUNDLEBAIT's; DEVDUMP: armed
    assert!(c.skip_of(&s.both.mint, WHY_A).is_some_and(|sk| sk["fleetra"]["would_skip"] == false && sk["fleetra"]["name"] == "FLEETSHIELD") && c.arm_of(&s.dev.mint).is_some());
    assert_eq!((c.p.bb89.n.on_skips, c.p.bb89.n.a, c.p.bb89.n.b.arms), ([(0, 0, 0), (3, 1, 1), (0, 0, 0)], ps89_bb::Rule89 { arms: 2, would: 1, skipped: 1, uncov: 0 }, 2));
    assert!(c.p.bb89_status().contains("fleet 3 (A 1 B 1)"), "{}", c.p.bb89_status());
    // the fresh_holders skip (dip48, the re-arm lane at 5%): decided first; its skip record carries the verdicts
    let s = scene(&["--presend-live-f3-log", "on", "--presend-live-fresh-skip", "0:5", "--presend-live-fresh-skip-mode", "live"], &[r#"{"bundlebait": "log", "bundlebait_b": "log"}"#, r#"{"bundlebait": "live", "bundlebait_b": "live"}"#], |_| {});
    let c = &s.c;
    let fr: Vec<serde_json::Value> = c.ev("presend_live_skip").into_iter().filter(|r| r["why"] == "fresh_holders").collect();
    assert!(!fr.is_empty(), "the scene's fresh holders pass 5%: {:?}", c.ev("presend_live_skip").iter().map(|r| r["why"].clone()).collect::<Vec<_>>());
    for sk in &fr { assert!(sk["bundlebait"]["a"]["mode"] == "live" && sk["bundlebait"]["b"]["cov"] == true, "{sk}"); }
    assert_eq!(c.p.bb89.n.on_skips[0].0 as usize, fr.len());
    assert_eq!(c.p.bb89.n.a.arms as usize + fr.len(), 5, "a window fresh_holders skipped is not judged at BUNDLEBAIT's place");
}

/// THE STATE IS BOUNDED: a mint's launch state goes when the engine drops the mint, and TRACK_SLOTS after its create
#[test]
fn dip89_state_follows_the_engines_mints() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let ctl = ctl_file("sweep89", r#"{"bundlebait": "log"}"#);
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    let mut t1 = c.launch(3, 1000, 0.5, &[(11, A, 7.0, F61)]);
    let _t2 = c.launch(4, 1000, 0.5, &[(11, A, 7.0, F61)]);
    assert_eq!((c.p.bb89.core.mints(), c.p.bb89.core.events()), (2, 4));
    // the engine drops mint 3 (a non-standard curve: the detector stops following it); the next sweep (every 32 slots) drops its state
    let mut e = t1.buy(w(0x44), 1_000_000);
    e.vsol = 20 * S;
    c.tx(1001, 1, vec![e]);
    assert!(!c.p.det.followed(&t1.mint));
    c.tick(1040);
    assert_eq!((c.p.bb89.core.mints(), c.p.bb89.core.tracked(&t1.mint), c.p.bb89.core.events(), c.p.bb89.core.c.evicted), (1, false, 2, 1));
    // TRACK_SLOTS after its create the other one goes too
    c.tick(1000 + bb::TRACK_SLOTS + 40);
    assert_eq!((c.p.bb89.core.mints(), c.p.bb89.core.events(), c.p.bb89.core.c.evicted), (0, 0, 2));
    let _ = std::fs::remove_file(&ctl);
}

// ---- PARITY ON REAL DATA ----------------------------------------------------------------------------------------------------------
/// testdata/dip89/parity_windows.json (built by ~/sniper-data/dip89-build/fixture.py from the collector tapes and the journals):
/// {"windows": [{run, w, mint, dump_slot, dump_idx, seller, holder, holder_pct, J, M4E, replay: {a, b}, rows: [[slot, index, fee, cup,
/// cul, first signer, mayhem, [the mint's pump "Program data:" strings, base64]], ...]}]}: every successful tape tx with an event of
/// the mint from its create to the window's dump slot + 2; "replay" = the offline parity replay's verdict (bundlebait_replay)
fn parity_fixture() -> serde_json::Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip89/parity_windows.json");
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).expect("json")
}
fn pk58(s: &str) -> Pk { bs58::decode(s).into_vec().unwrap().try_into().unwrap() }
fn b64(s: &str) -> Vec<u8> {
    use base64::Engine as _;
    let mut t = s.to_string(); while t.len() % 4 != 0 { t.push('='); }
    base64::engine::general_purpose::STANDARD.decode(t).unwrap()
}

/// PARITY: each real re-arm window's tape (the engine's own event decoders, the tape's fee / cup / cul, the first signer as the fee
/// payer) through the probe with both rules in log: the probe arms the window on the journal's dump with the journal's holder, and
/// the arm record's verdicts equal the study's CSV columns J (rule A) and M4E (rule B)
#[test]
fn dip89_parity_real_windows_equal_the_study() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let fx = parity_fixture();
    let wins = fx["windows"].as_array().unwrap();
    assert!(wins.len() >= 12, "{} windows", wins.len());
    let (mut n_a, mut n_b, mut n_both, mut n_none) = (0, 0, 0, 0);
    for x in wins {
        let tag = format!("{} w{} {}", x["run"].as_str().unwrap(), x["w"], x["mint"].as_str().unwrap());
        let mint = pk58(x["mint"].as_str().unwrap());
        // no T2 trigger in this replay (the whale line at 100%): the re-arm arm alone
        let mut c = Ctx::with(&[], arbx::presend::Params { whale_pct: 100.0, ..Default::default() });
        c.apply(r#"{"bundlebait": "log", "bundlebait_b": "log"}"#);
        let rows = x["rows"].as_array().unwrap();
        let s0 = rows[0][0].as_u64().unwrap();
        // the slot clock's filler token (created before the window's mint)
        let mut z = c.launch(0xEE, s0 - 1, 0.5, &[]);
        let (dump_slot, dump_idx) = (x["dump_slot"].as_u64().unwrap(), x["dump_idx"].as_u64().unwrap());
        let mut last = (0u64, 0u64);
        for r in rows {
            let (slot, idx) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
            assert!((slot, idx) > last && slot <= dump_slot + 2, "{tag}: rows in block order up to the dump slot + 2");
            last = (slot, idx);
            let fee = bb::Fee { fee: r[2].as_u64().unwrap(), cup: r[3].as_u64(), cul: r[4].as_u64().map(|v| v as u32) };
            let (mut creates, mut trades) = (Vec::new(), Vec::new());
            for e in r[7].as_array().unwrap() {
                let raw = b64(e.as_str().unwrap());
                if let Some(cr) = arbx::dip::create_event_raw(&raw) { creates.push(cr); } else if let Some(t) = arbx::dip::trade_event_raw(&raw) { trades.push(t); }
            }
            // only this mint's events (a tx may trade other tokens too)
            creates.retain(|e| e.mint == mint); trades.retain(|e| e.mint == mint);
            for cr in &creates { c.launches.insert(mint, snipe_build::launch_from_target(mint, cr.creator)); }
            c.txf(slot, idx, pk58(r[5].as_str().unwrap()), fee, r[6].as_u64() == Some(1), trades, creates);
        }
        // a window an EARLIER dump of the mint armed: this dump (a >= 6% sell) stopped it, the clock disarms it 30 ms later
        if c.p.armed.contains_key(&mint) { std::thread::sleep(Duration::from_millis(40)); c.tick(last.0); }
        clock(&mut c, &mut z, dump_slot + 3, dump_slot + 3);
        let find_arm = |c: &Ctx| c.ev("presend_live_arm").into_iter().find(|r| r["kind"] == "rearm" && r["mint"] == x["mint"] && r["dump"]["slot"] == dump_slot && r["dump"]["idx"] == dump_idx);
        let mut arm = find_arm(&c);
        // a window that WAITS at its check (the tries of the earlier window on the mint could still land: "inflight") arms on the clock
        // once that clears, with the check's holders (as the live engine did)
        let mut s = dump_slot + 3;
        while arm.is_none() && s < dump_slot + 12 { s += 1; clock(&mut c, &mut z, s, s); c.tick(s); arm = find_arm(&c); }
        let arm = arm.unwrap_or_else(|| panic!("{tag}: the probe did not arm on the journal's dump; skips {:?}, waits {:?}", c.ev("presend_live_skip").iter().filter(|r| r["mint"] == x["mint"]).map(|r| r["why"].clone()).collect::<Vec<_>>(),
                c.ev("presend_live_rearm_defer").iter().filter(|r| r["mint"] == x["mint"]).map(|r| r["why"].clone()).collect::<Vec<_>>()));
        // the replay reproduces the journal's arm: the same seller, the same largest holder at the same share
        assert_eq!((arm["dump"]["seller"].as_str(), arm["holders"][0]["w"].as_str()), (x["seller"].as_str(), x["holder"].as_str()), "{tag}");
        assert!((arm["holders"][0]["pct"].as_f64().unwrap() - x["holder_pct"].as_f64().unwrap()).abs() < 1e-9, "{tag}: holder {} vs the journal's {}", arm["holders"][0]["pct"], x["holder_pct"]);
        let (a, b) = (&arm["bundlebait"]["a"], &arm["bundlebait"]["b"]);
        assert_eq!((a["cov"].as_bool(), b["cov"].as_bool()), (Some(true), Some(true)), "{tag}: {}", arm["bundlebait"]);
        let (ja, jb) = (x["J"].as_u64() == Some(1), x["M4E"].as_u64() == Some(1));
        assert_eq!(a["would_skip"].as_bool(), Some(ja), "{tag}: rule A {} vs the study's J {}", a, x["J"]);
        assert_eq!(b["would_skip"].as_bool(), Some(jb), "{tag}: rule B {} vs the study's M4E {}", b, x["M4E"]);
        // the probe's facts = the offline replay's (bundlebait_replay over the whole tape pull: the same pure code, fed without the probe)
        let (ra, rb) = (&x["replay"]["a"], &x["replay"]["b"]);
        assert_eq!((&a["run_n"], &a["same"], &a["seller_in"], &a["holder_in"], &b["seller_cs"], &b["seller_own"]),
            (&ra["run_n"], &ra["same"], &ra["seller_in"], &ra["holder_in"], &rb["seller_cs"], &rb["seller_own"]), "{tag}: {} vs the replay's {}", arm["bundlebait"], x["replay"]);
        match (ja, jb) { (true, true) => n_both += 1, (true, false) => n_a += 1, (false, true) => n_b += 1, _ => n_none += 1 }
        eprintln!("dip89 parity {tag}: A {} (run {} same {} seller_in {} holder_in {}) B {} (seller_cs {} own {} holder {:.3}%) = the study's J {} M4E {}", a["would_skip"], a["run_n"], a["same"],
            a["seller_in"], a["holder_in"], b["would_skip"], b["seller_cs"], b["seller_own"], b["holder_pct"].as_f64().unwrap_or(0.0), x["J"], x["M4E"]);
    }
    eprintln!("dip89 parity: {} real windows: rule A only {n_a}, rule B only {n_b}, both {n_both}, neither {n_none}: every verdict = the study's", wins.len());
    assert!(n_a >= 2 && n_b >= 2 && n_both >= 2 && n_none >= 2, "a mix of verdicts: A {n_a} B {n_b} both {n_both} neither {n_none}");
    // the windows the brief names: the r140 attacks and the winner the rules must not skip
    for (m, ja, jb) in [("364iHgYy3JfpaYDRvUHPguFhX8uq56fooWzW54c1pump", 1, 1), ("8cvWXoBt7APC9fw1Ltgu9qSMs1skqMLJLdC8uVicpump", 1, 0), ("9SnNpgnKKQafvm6Rj5kCXje72RmzduWTmaHVqLUHpump", 1, 0),
        ("3mMcJ39SbzWfmdzPXtwkisZx437cnehn1HvD5vfQpump", 1, 0), ("HHbWfTWL4Kr2yvTCin3seswvJqZubKBjgUHy9UeGpump", 1, 0), ("HmfUnTEvLDZUeXY2hoTAeNAewcUcvEZkbQ6UDNzitgRa", 0, 0)] {
        assert!(wins.iter().any(|x| x["mint"] == m && x["J"] == ja && x["M4E"] == jb), "{m} is in the fixture with J {ja} M4E {jb}");
    }
}
