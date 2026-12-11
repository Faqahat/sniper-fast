// =====================================================================================================================
// dip74 tests (owner 11 Dec 2026 ~6:10 AM PKT "Yes, both live": FRESHWHALE = rule C "rearm_nohist" live, HOLDFLOOR = rule B
// "small_floor" live on re-arm tries). The engine: ps65_rg.rs (keys, the hold, rule C's live skip), ps74_hf.rs (rule B on chain).
//  * GOLDEN (this part was written on the dip73 tree 6f9b2e16 BEFORE any dip74 change, and its digests measured there): the dip65
//    golden passes with the dip65 keys at "log" (their dip73 values), every line kept (the dip65 fields, records, lines and status parts
//    included): dip74 must give the same digests.
// =====================================================================================================================
use super::*;
use super::dip65_tests::{ctl_file, norm_wall, ra_digest, ra_flags, tipmap_path, CTL_R124ISH};

/// the dip65 golden passes (a fill every 5th try / no fill) with r124's flags + `extra` and the control file `ctl_json`; the control
/// file's and the tip map's paths as placeholders (the digest is the same in every process and every checkout)
fn passes74(ctl_json: &str, extra: &[&str], tags: (u8, u8)) -> Option<Vec<(u8, Vec<String>)>> {
    let tp = tipmap_path();
    let mut out = Vec::new();
    for (tag, fe) in [(tags.0, 5u64), (tags.1, 0u64)] {
        let ctl = ctl_file(&format!("g74_{tag}"), ctl_json);
        let mut fl = ra_flags(&ctl);
        fl.extend(extra.iter().map(|s| s.to_string()));
        let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let lines = dip26_tests::golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe);
        let _ = std::fs::remove_file(&ctl);
        out.push((tag, lines?.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>").replace(&tp, "<tipmap>"))).collect()));
    }
    Some(out)
}
/// r124-like keys + rules A / B / C at "log" (the dip73 values of the keys dip74 extends)
fn ctl_log() -> String {
    format!("{}, \"rearm_fleetra\": \"log\", \"small_floor\": \"log\", \"rearm_nohist\": \"log\", \"rearm_fleetra_tipmap\": \"{}\"}}", CTL_R124ISH.trim_end_matches('}'), tipmap_path())
}
/// R5's signals on the re-arm arm records (rule C reads r5.wh_dumps): the QUIET arm rule's flags
const R5: [&str; 6] = ["--presend-live-rearm-r5-skip", "on", "--presend-live-quiet-skip", "on", "--presend-live-fbots", "/unused-in-tests.json"];

/// MEASURED on dip73 6f9b2e16 (11 Dec 2026, before any dip74 change; ~/sniper-studies/sniper-dip74-build/logs/t0_measure.log): rules A / B /
/// C at log, r124's flags: 37,246 lines, 81 re-arm arms (nohist null: no r5 in that run), 27 re-arm fills, small_floor on 107 records
const DIP73_GOLDEN_LOG: &str = "e67501a8d6dce5d7aa1ddca2659d6bc838aabe452fd93fcf278c8117e34e7f52";
/// the same with R5's signals on: 30,065 lines, 34 re-arm arms (nohist false on all 34), 14 re-arm fills, small_floor on 86 records
const DIP73_GOLDEN_LOG_R5: &str = "5423e8163627bd205016d5e63b3e02e954a021dc09242ed30f47b9def4a03b2e";

/// GOLDEN: "rearm_nohist" / "small_floor" (and rule A) at log = dip73's lines byte for byte, without and with R5's signals
#[test]
fn dip74_golden_log_equals_dip73() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    for (name, extra, tags, want) in [("log", &[][..], (74u8, 75u8), DIP73_GOLDEN_LOG), ("log + R5", &R5[..], (76, 77), DIP73_GOLDEN_LOG_R5)] {
        let p = passes74(&ctl_log(), extra, tags).expect("testdata/presend_parity.json");
        let (d, n, arms, fills) = ra_digest(&p);
        let count = |pat: &str| p.iter().flat_map(|x| x.1.iter()).filter(|l| l.starts_with("R ") && l.contains(pat)).count();
        let (nh_t, nh_f, nh_n, sf, skips) = (count("\"nohist\":{\"name\":\"FRESHWHALE\",\"would_skip\":true}"), count("\"nohist\":{\"name\":\"FRESHWHALE\",\"would_skip\":false}"),
            count("\"nohist\":{\"name\":\"FRESHWHALE\",\"would_skip\":null}"), count("\"small_floor\":"), count("\"ev\":\"presend_live_skip\""));
        eprintln!("dip74 golden, {name}: {n} lines, {arms} re-arm arms, {fills} re-arm fills | nohist true {nh_t} false {nh_f} null {nh_n} | small_floor on {sf} records | skips {skips} | sha256 {d}");
        if let Ok(dir) = std::env::var("DIP74_GOLDEN_OUT") { for (t, l) in &p { let _ = std::fs::write(format!("{dir}/golden74_{t}.txt"), l.join("\n")); } }
        assert!(n > 3_000 && arms > 0 && nh_t + nh_f + nh_n == arms, "{n} lines, {arms} re-arm arms, nohist on {}", nh_t + nh_f + nh_n);
        let p2 = passes74(&ctl_log(), extra, tags).unwrap();
        assert_eq!(ra_digest(&p2).0, d, "{name}: the passes are deterministic");
        assert_eq!(d, want, "{name}: the dip65 keys at log must give dip73's lines ({n} lines)");
    }
}

// ---- the keys, the HOLD, the reload, rule C's live skip -----------------------------------------------------------------------------
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use super::ps65_rg::{ctl_parse as rg_parse, K_B, K_C, WHY_C};
use arbx::dip::{CreateEvent, TradeEvent};

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }

#[test]
fn dip74_ctl_parse() {
    // "live" is a value of rule C's key (its dip68 name too); off / log as before
    let c = rg_parse(br#"{"rearm_nohist": "live"}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!((c.c, c.b), (Kv::Val(Mode::Live), Kv::Absent));
    assert_eq!(rg_parse(br#"{"freshwhale": "live"}"#).unwrap().c, Kv::Val(Mode::Live));
    let c = rg_parse(br#"{"small_floor": "log", "rearm_nohist": "off"}"#).unwrap();
    assert_eq!((c.b, c.c, c.errs.len()), (Kv::Val(Mode::Log), Kv::Val(Mode::Off), 0));
    assert_eq!(rg_parse(br#"{"rearm_nohist": null}"#).unwrap().c, Kv::Absent);
    // bad values: refused, with the reason
    for b in [&br#"{"rearm_nohist": "yes"}"#[..], br#"{"rearm_nohist": true}"#, br#"{"rearm_nohist": "LIVE"}"#, br#"{"rearm_nohist": 1}"#] {
        let c = rg_parse(b).unwrap();
        assert!(c.any && c.c == Kv::Bad && c.errs.len() == 1 && c.errs[0].0 == K_C && c.errs[0].1.contains("off | log | live"), "{}: {:?}", String::from_utf8_lossy(b), c.errs);
    }
    // rule B (HOLDFLOOR) is NOT live in this build: its "live" is refused as in dip73 (the old value stays)
    let c = rg_parse(br#"{"small_floor": "live"}"#).unwrap();
    assert!(c.b == Kv::Bad && c.errs.len() == 1 && c.errs[0].0 == K_B && c.errs[0].1.contains("live needs the on-chain guard: not built"), "{:?}", c.errs);
    // the shadow's full-skip reasons name rule C's live skip
    assert!(ps73_rss::FULL.contains(&WHY_C) && ps73_rss::rate_of(WHY_C, 0.1) == 1.0);
}

/// the probe and the event loop around it (dip26_tests' Ctx)
struct Ctx { p: PsLive, _atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: HashMap<Pk, Launch>, recs: Vec<serde_json::Value>, lines: Vec<String> }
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
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, atx, orx) = PsLive::for_test(cfg, USER);
        let mut c = Ctx { p, _atx: atx, orx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new() };
        c.drain();
        c
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x74;
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![[0x77; 32]], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn apply(&mut self, j: &str) { self.p.rg65_apply(rg_parse(j.as_bytes()), "test"); self.drain(); }
    /// the token's creation (slot s0, the dev buy) and the create-slot buys of `whales` ((wallet, % of supply))
    fn token(&mut self, k: u8, s0: u64, whales: &[(Pk, f64)]) -> Tk {
        let mut tk = Tk::new(k);
        self.launches.insert(tk.mint, tk.launch.clone());
        let dev = tk.buy(CREATOR, S / 2);
        self.tx(s0, 1, vec![dev], vec![tk.create()]);
        for (n, (w, x)) in whales.iter().enumerate() { let e = tk.buy_tok(*w, pct(*x)); self.tx(s0, 2 + n as u64, vec![e], vec![]); }
        tk
    }
    fn tick(&mut self, slot: u64) { self.p.tick(slot, None); self.drain(); }
}
/// the slot clock moves on any executed pump tx: a filler token's small buys, one per slot in [from, to]
fn clock(c: &mut Ctx, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); c.tx(s, 900, vec![e], vec![]); } }
/// R5's signals on (rule C reads r5.wh_dumps), no cohort file
const R5F: [&str; 6] = ["--presend-live-rearm-r5-skip", "on", "--presend-live-quiet-skip", "on", "--presend-live-fbots", "/unused-in-tests.json"];

/// THE FIRST-READ HOLD through the control FILE, the release, and THE RELOAD (the file rewritten, read again by the clock on its mtime):
/// rule C live; bad values keep the old one; rule B's "live" stays refused; the key removed = off
#[test]
fn dip74_hold_first_read_and_reload() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let ctl = ctl_file("hold74", r#"{"small_floor": "log", "rearm_nohist": "live"}"#);
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    // the first read: "live" HELD at log (a record + a line); nothing is skipped
    assert_eq!((c.p.rg65.b, c.p.rg65.c, c.p.rg65.held_c, c.p.rg65.held, c.p.rg65.u74), (Mode::Log, Mode::Log, true, false, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == K_C && r["err"] == "held" && r["kept"] == "log" && r["dip65"] == true), "{:?}", c.recs);
    assert!(c.lines.iter().any(|l| l.contains("\"rearm_nohist\" is HELD (present at the first read): \"live\" stays at log until the key reads something else")), "{:?}", c.lines);
    let ch = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == true).unwrap();
    assert_eq!((ch["dip65"]["small_floor"].as_str(), ch["dip65"]["rearm_nohist"].as_str(), ch["was"]["dip65"]["rearm_nohist"].as_str()), (Some("log"), Some("log"), Some("off")), "{ch}");
    assert!(c.lines.iter().any(|l| l.contains("FRESHWHALE (rule C) LOG [live HELD]: re-arm arm records get nohist")), "{:?}", c.lines);
    let st = c.p.rg65_status();
    assert!(st.contains("FRESHWHALE LOG: arms 0 would_skip 0") && st.ends_with(" | DIP74 FRESHWHALE LOG (live HELD): skipped live 0"), "{st}");
    assert_eq!(c.p.fs_map().get("dip65").map(|j| j["rearm_nohist"].clone()), Some(serde_json::json!("log")));
    // THE RELOAD: the file rewritten; the clock reads it again (its 10 s check is due, the mtime moved)
    let reload = |c: &mut Ctx, json: &str| {
        std::thread::sleep(Duration::from_millis(15));
        std::fs::write(&ctl, json).unwrap();
        if let Some(x) = c.p.rg65.ctl.as_mut() { x.2 = Instant::now() - Duration::from_secs(11); }
        c.tick(10);
    };
    // "live" still in the file: still held (a re-read does not release it); a bad value does not release it either, and is refused
    reload(&mut c, r#"{"small_floor": "log", "rearm_nohist": "live", "note": "again"}"#);
    assert_eq!((c.p.rg65.c, c.p.rg65.held_c), (Mode::Log, true));
    let n0 = c.p.rg65.ctl_errors;
    reload(&mut c, r#"{"small_floor": "log", "rearm_nohist": "yes"}"#);
    assert_eq!((c.p.rg65.c, c.p.rg65.held_c, c.p.rg65.ctl_errors), (Mode::Log, true, n0 + 1), "a bad value: the old value stays, still held");
    assert!(c.lines.iter().any(|l| l.contains("\"rearm_nohist\" REFUSED") && l.contains("off | log | live") && l.contains("the old value stays")), "{:?}", c.lines);
    // "log" releases it; then "live" goes LIVE (the change record + line)
    reload(&mut c, r#"{"small_floor": "log", "rearm_nohist": "log"}"#);
    assert_eq!((c.p.rg65.c, c.p.rg65.held_c), (Mode::Log, false));
    reload(&mut c, r#"{"small_floor": "log", "rearm_nohist": "live"}"#);
    assert_eq!((c.p.rg65.c, c.p.rg65.held_c, c.p.rg65.b), (Mode::Live, false, Mode::Log));
    let ch = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == true).next_back().unwrap();
    assert_eq!((ch["dip65"]["rearm_nohist"].as_str(), ch["was"]["dip65"]["rearm_nohist"].as_str(), ch["dip65"].get("small_floor").is_none()), (Some("live"), Some("log"), true), "{ch}");
    let l = c.lines.iter().rev().find(|l| l.contains("PRESEND LIVE LEDGER MODES dip65: rearm_nohist \"log\" -> \"live\"")).expect("the change line").clone();
    assert!(l.contains("FRESHWHALE (rule C) LIVE: a re-arm window whose arm verdict nohist.would_skip is true") && l.contains("is NOT armed (skip rearm_nohist)") && l.contains("HOLDFLOOR (rule B) LOG: T2 / re-arm fills"), "{l}");
    assert!(c.p.rg65_status().ends_with(" | DIP74 FRESHWHALE LIVE: skipped live 0"), "{}", c.p.rg65_status());
    assert_eq!(c.p.fs_map().get("dip65").map(|j| j["rearm_nohist"].clone()), Some(serde_json::json!("live")));
    // a bad value while live: stays live; rule B's "live" is refused (not in this build) and rule C is not touched by it
    let n0 = c.p.rg65.ctl_errors;
    reload(&mut c, r#"{"small_floor": "live", "rearm_nohist": 7}"#);
    assert_eq!((c.p.rg65.c, c.p.rg65.b, c.p.rg65.ctl_errors), (Mode::Live, Mode::Log, n0 + 2));
    assert!(c.lines.iter().any(|l| l.contains("\"small_floor\" REFUSED") && l.contains("live needs the on-chain guard: not built")), "{:?}", c.lines);
    // back to log by the file, and the key removed: off
    reload(&mut c, r#"{"small_floor": "log", "rearm_nohist": "log"}"#);
    assert_eq!(c.p.rg65.c, Mode::Log);
    reload(&mut c, r#"{"note": "no dip65 key"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.c, c.p.rg65.held_c), (Mode::Off, Mode::Off, false));
    let fin = c.p.rg65_finish().unwrap();
    assert_eq!((fin["rearm_nohist"].as_str(), fin["dip74"]["held_c"].as_bool(), fin["dip74"]["c"]["skipped"].as_u64()), (Some("off"), Some(false), Some(0)), "{fin}");
    let _ = std::fs::remove_file(&ctl);
}

/// log / off never show a dip74 part: the status line, run_end and the change line of rule B / C at log are dip73's texts
#[test]
fn dip74_log_and_off_have_no_dip74_part() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    c.apply(r#"{"small_floor": "log", "rearm_nohist": "log"}"#);
    assert!(!c.p.rg65.u74 && !c.p.rg65.held_c);
    let st = c.p.rg65_status();
    assert!(st.ends_with(" | HOLDFLOOR LOG: fills 0 would_abort 0 landings 0 would_abort 0 | FRESHWHALE LOG: arms 0 would_skip 0") && !st.contains("DIP74"), "{st}");
    assert!(c.p.rg65_finish().unwrap().get("dip74").is_none());
    let l = c.lines.iter().find(|l| l.contains("PRESEND LIVE LEDGER MODES dip65: small_floor")).unwrap();
    assert!(l.ends_with("HOLDFLOOR (rule B) LOG: T2 / re-arm fills and landings with a cascade verdict get small_floor {n, below, would_abort} (2+ of the 0.5..3% non-trigger holders under 90% of their signing bag); no transaction changes | FRESHWHALE (rule C) LOG: re-arm arm records get nohist {would_skip} (r5.wh_dumps == 0)"), "{l}");
    c.apply(r#"{"small_floor": "off", "rearm_nohist": "off"}"#);
    assert!(!c.p.rg65.u74 && c.p.rg65_status().ends_with(" | HOLDFLOOR OFF: fills 0 would_abort 0 landings 0 would_abort 0 | FRESHWHALE OFF: arms 0 would_skip 0"));
}

/// RULE C LIVE on scripted tokens (R5's signals on): the largest remaining holder has no dump history -> log: armed with nohist
/// {would_skip: true}; LIVE: NOT armed: no window, no sender window (no try), the skip record + its line, the shadow record with the
/// reason; a holder WITH history -> armed as usual (nohist false, mode live); without r5 (null) -> armed
#[test]
fn dip74_rule_c_live_skip() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b, w2, coh) = ([0xA1u8; 32], [0xB1u8; 32], [0xB2u8; 32], [0xC0u8; 32]);
    // one scenario: token 3 (B 8% the largest holder, never dumped; a cohort wallet holds: R5 itself does not skip) and token 2 (W2 8%
    // the largest holder, one earlier dump that drew 3 buyers); A dumps 7% on both in slot 1011
    let run = |keys: &[&str]| -> (Ctx, Tk, Tk) {
        let mut c = Ctx::new(&R5F);
        c.p.qt.as_mut().unwrap().coh = [coh].into_iter().collect();
        for k in keys { c.apply(k); }
        c.p.rss73_apply(ps73_rss::ctl_parse(br#"{"rearm_skip_shadow": "log"}"#), "test");
        let mut z = c.token(90, 1000, &[]);
        let mut tx_ = c.token(60, 1000, &[]);
        let e = tx_.buy_tok(w2, pct(4.5)); c.tx(1001, 1, vec![e], vec![]);
        let e = tx_.sell_tok(w2, pct(4.5)); c.tx(1002, 1, vec![e], vec![]);
        for (s, i, u) in [(1002u64, 2u64, [0x41u8; 32]), (1003, 1, [0x42; 32]), (1003, 2, [0x43; 32])] { let e = tx_.buy(u, S / 10); c.tx(s, i, vec![e], vec![]); }
        clock(&mut c, &mut z, 1004, 1010);
        let mut t3 = c.token(3, 1000, &[(a, 7.0), (b, 8.0), (coh, 0.5)]);
        let d = t3.sell_tok(a, pct(7.0)); c.tx(1011, 5, vec![d], vec![]);
        let mut t2 = c.token(2, 1000, &[(a, 7.0), (w2, 8.0), (b, 6.5)]);
        let d = t2.sell_tok(a, pct(7.0)); c.tx(1011, 6, vec![d], vec![]);
        clock(&mut c, &mut z, 1012, 1014);
        (c, t3, t2)
    };
    let arm_of = |c: &Ctx, m: &Pk| c.ev("presend_live_arm").into_iter().find(|r| r["mint"] == b58(m).as_str());
    // LOG: both armed; token 3's arm record says would_skip true (what live skips), token 2's false
    let (c, t3, t2) = run(&[r#"{"rearm_nohist": "log"}"#]);
    let a3 = arm_of(&c, &t3.mint).expect("log: armed");
    assert_eq!((a3["r5"]["wh_dumps"].as_u64(), a3["r5"]["holder"].as_str()), (Some(0), Some(b58(&b).as_str())), "{a3}");
    assert_eq!(a3["nohist"], serde_json::json!({"would_skip": true, "name": "FRESHWHALE"}));
    assert_eq!(arm_of(&c, &t2.mint).expect("armed")["nohist"], serde_json::json!({"would_skip": false, "name": "FRESHWHALE"}));
    assert!(c.p.armed.contains_key(&t3.mint) && c.p.sh.wins.lock().unwrap().iter().any(|w| w.mint == t3.mint && w.rearm), "log: the sender has the window");
    assert_eq!((c.p.rg65.n.c_arms, c.p.rg65.n.c_would, c.p.rg65.n.c_skipped), (2, 1, 0));
    assert!(!c.recs.iter().any(|r| r["why"] == WHY_C) && !c.lines.iter().any(|l| l.contains("FRESHWHALE SKIP")));
    // LIVE (written after the first read): token 3 is NOT armed
    let (c, t3, t2) = run(&[r#"{"rearm_nohist": "log"}"#, r#"{"rearm_nohist": "live"}"#]);
    assert_eq!((c.p.rg65.c, c.p.rg65.held_c), (Mode::Live, false));
    assert!(arm_of(&c, &t3.mint).is_none(), "no arm record");
    assert!(!c.p.armed.contains_key(&t3.mint) && !c.p.wins.values().any(|w| w.mint == t3.mint), "no window");
    assert!(!c.p.sh.wins.lock().unwrap().iter().any(|w| w.mint == t3.mint), "no sender window: no try is ever built for it");
    assert!(!c.recs.iter().any(|r| r["ev"] == "presend_attempt" && r["mint"] == b58(&t3.mint).as_str()));
    let sk: Vec<serde_json::Value> = c.ev("presend_live_skip").into_iter().filter(|r| r["why"] == WHY_C).collect();
    assert_eq!(sk.len(), 1, "{:?}", c.ev("presend_live_skip"));
    let sk = &sk[0];
    assert_eq!((sk["kind"].as_str(), sk["mint"].as_str(), sk["why"].as_str()), (Some("rearm"), Some(b58(&t3.mint).as_str()), Some("rearm_nohist")), "{sk}");
    assert_eq!(sk["nohist"], serde_json::json!({"would_skip": true, "name": "FRESHWHALE", "mode": "live"}));
    assert_eq!((sk["r5"]["wh_dumps"].as_u64(), sk["dump"]["seller"].as_str(), sk["arm_slot"].as_u64(), sk["check_slot"].as_u64(), sk["en_slot"].as_u64()),
        (Some(0), Some(b58(&a).as_str()), Some(1014), Some(1014), Some(1011 + 3 + 20)), "{sk}");
    assert!(sk["holders"].as_array().is_some_and(|x| x.len() == 1) && sk.get("fleetra").is_none(), "rule A off: no fleetra");
    let ln: Vec<&String> = c.lines.iter().filter(|l| l.contains("PRESEND LIVE REARM FRESHWHALE SKIP")).collect();
    assert_eq!(ln.len(), 1, "{:?}", c.lines);
    assert!(ln[0].starts_with(&format!("  PRESEND LIVE REARM FRESHWHALE SKIP {} | dump {} 7.0% slot 1011 | ", b58(&t3.mint), &b58(&a)[..8])) && ln[0].contains(&b58(&b)[..8]) && ln[0].ends_with("| no window"), "{}", ln[0]);
    // THE SHADOW: the skipped window's would-window, in full, tagged with the reason, right after its skip record
    let i_sk = c.recs.iter().position(|r| r["ev"] == "presend_live_skip" && r["why"] == WHY_C).unwrap();
    let shd = &c.recs[i_sk + 1];
    assert_eq!((shd["ev"].as_str(), shd["why"].as_str(), shd["mint"].as_str(), shd["sample"].as_f64(), shd["lo"].as_u64(), shd["hi"].as_u64()),
        (Some("presend_live_rearm_skip_shadow"), Some("rearm_nohist"), Some(b58(&t3.mint).as_str()), Some(1.0), Some(1014), Some(1034)), "{shd}");
    // token 2 (a holder with history): armed as usual, its record says the rule was live
    let a2 = arm_of(&c, &t2.mint).expect("armed live");
    assert_eq!(a2["nohist"], serde_json::json!({"would_skip": false, "name": "FRESHWHALE", "mode": "live"}));
    assert!(c.p.armed.contains_key(&t2.mint) && c.p.sh.wins.lock().unwrap().iter().any(|w| w.mint == t2.mint && w.rearm));
    assert_eq!((c.p.rg65.n.c_arms, c.p.rg65.n.c_would, c.p.rg65.n.c_skipped, c.p.rm.as_ref().unwrap().st.skips.get(WHY_C).copied()), (2, 1, 1, Some(1)));
    assert!(c.p.rg65_status().contains("FRESHWHALE LIVE: arms 2 would_skip 1") && c.p.rg65_status().ends_with(" | DIP74 FRESHWHALE LIVE: skipped live 1"), "{}", c.p.rg65_status());
    assert_eq!(c.p.rg65_finish().unwrap()["dip74"]["c"]["skipped"], 1);
    // "live" at the FIRST read is HELD: the same scenario arms token 3 (log)
    let (c, t3, _) = run(&[r#"{"rearm_nohist": "live"}"#]);
    assert_eq!((c.p.rg65.c, c.p.rg65.held_c), (Mode::Log, true));
    assert_eq!(arm_of(&c, &t3.mint).expect("held = log: armed")["nohist"], serde_json::json!({"would_skip": true, "name": "FRESHWHALE"}));
    // no r5 value (R5's signals off): never a skip, live or not
    let mut c = Ctx::new(&[]);
    c.apply(r#"{"rearm_nohist": "log"}"#);
    c.apply(r#"{"rearm_nohist": "live"}"#);
    let mut z = c.token(90, 1000, &[]);
    let mut t1 = c.token(1, 1000, &[(a, 7.0), (b, 8.0)]);
    let d = t1.sell_tok(a, pct(7.0)); c.tx(1002, 5, vec![d], vec![]);
    clock(&mut c, &mut z, 1003, 1005);
    assert_eq!(arm_of(&c, &t1.mint).expect("no r5: armed")["nohist"], serde_json::json!({"would_skip": null, "name": "FRESHWHALE", "mode": "live"}));
    assert_eq!((c.p.rg65.n.c_none, c.p.rg65.n.c_skipped), (1, 0));
}
