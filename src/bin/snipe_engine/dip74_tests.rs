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
use super::ps43_guard::{self as g43m, GTry};
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use super::ps65_rg::{ctl_parse as rg_parse, K_B, K_C, WHY_C};
use super::ps68_cx::{self, CxLive, LiveSt};
use super::ps74_hf::{self as hf, HfLive, HfTry};
use arbx::crowdexit as cxr;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::rugguard as rg;
use snipe_guard::logic as sgl;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
fn h(b: u8) -> Pk { [b; 32] }
const BOOK: [&str; 5] = ["--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-cascade", "on"];

#[test]
fn dip74_ctl_parse() {
    // "live" is a value of both keys (their dip68 names too); off / log as before
    let c = rg_parse(br#"{"small_floor": "live", "rearm_nohist": "live"}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!((c.b, c.c), (Kv::Val(Mode::Live), Kv::Val(Mode::Live)));
    let c = rg_parse(br#"{"holdfloor": "live", "freshwhale": "live"}"#).unwrap();
    assert_eq!((c.b, c.c, c.errs.len()), (Kv::Val(Mode::Live), Kv::Val(Mode::Live), 0));
    let c = rg_parse(br#"{"small_floor": "log", "rearm_nohist": "off"}"#).unwrap();
    assert_eq!((c.b, c.c), (Kv::Val(Mode::Log), Kv::Val(Mode::Off)));
    assert_eq!(rg_parse(br#"{"small_floor": null}"#).unwrap().b, Kv::Absent);
    // bad values: refused, each with its reason
    for (b, k) in [(&br#"{"small_floor": "on"}"#[..], K_B), (br#"{"small_floor": 1}"#, K_B), (br#"{"small_floor": "LIVE"}"#, K_B), (br#"{"rearm_nohist": "yes"}"#, K_C), (br#"{"rearm_nohist": true}"#, K_C)] {
        let c = rg_parse(b).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains("off | log | live"), "{}: {:?}", String::from_utf8_lossy(b), c.errs);
        assert!(if k == K_B { c.b == Kv::Bad } else { c.c == Kv::Bad });
    }
    // the shadow's full-skip reasons name rule C's live skip
    assert!(ps73_rss::FULL.contains(&WHY_C) && ps73_rss::rate_of(WHY_C, 0.1) == 1.0);
}

/// the probe and the event loop around it (dip26_tests' Ctx)
struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: HashMap<Pk, Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, seq: u64 }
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
        let (mut p, atx, orx) = PsLive::for_test(cfg, USER);
        if p.cfg.c43.tbal { p.d43_start(); }
        let mut c = Ctx { p, atx, orx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new(), seq: 0 };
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
    /// an attempt of window `w`, as the sender registers it (before its write) -> its signature
    fn attempt(&mut self, w: u64, mint: Pk, slot: u64, roles: pl::Roles) -> [u8; 64] {
        self.seq += 1;
        let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&self.seq.to_be_bytes()); sg[8] = 0x74; sg[9] = 0xA7;
        self.atx.send(Att { sp: None, w, n: self.seq as u32, mint, sig: sg, tag: pl::PS_TAG | (0xD74A << 32) | self.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: arbx::feeds::clock::now_ns(), roles, tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None,
            x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        sg
    }
    /// that attempt landed and FAILED at instruction `ix` with the custom code `code` (the failed-tx side channel, then its arrival)
    fn fail(&mut self, sig: [u8; 64], slot: u64, ix: u8, code: u32) {
        let mut err = vec![8u8, 0, 0, 0, ix, 25, 0, 0, 0];
        err.extend(code.to_le_bytes());
        arbx::feeds::own_fail_note(&sig, Some(&USER[..]), slot, 60, 5_555, &err);
        let af = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + 30_000_000, t_decoded: slot * 1_000_000 + 30_000_000, executed: Some(false),
            tx: arbx::tx::Tx { sig, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        self.p.on_arrival(&af, slot);
        self.drain();
    }
    fn tick(&mut self, slot: u64) { self.p.tick(slot, None); self.drain(); }
}
/// the slot clock moves on any executed pump tx: a filler token's small buys, one per slot in [from, to]
fn clock(c: &mut Ctx, z: &mut Tk, from: u64, to: u64) { for s in from..=to { let e = z.buy([0x2F; 32], 1_000_000); c.tx(s, 900, vec![e], vec![]); } }
/// R5's signals on (rule C reads r5.wh_dumps), no cohort file
const R5F: [&str; 6] = ["--presend-live-rearm-r5-skip", "on", "--presend-live-quiet-skip", "on", "--presend-live-fbots", "/unused-in-tests.json"];

/// THE FIRST-READ HOLD of both keys through the control FILE, the release, and THE RELOAD (the file rewritten, read again by the
/// clock on its mtime): rule C live; rule B's "live" wanted -> the guard check (verifying: log in force); bad values keep the old ones
#[test]
fn dip74_hold_first_read_and_reload() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rt = rt();
    let _g = rt.enter();
    let ctl = ctl_file("hold74", r#"{"small_floor": "live", "rearm_nohist": "live"}"#);
    let mut fl: Vec<&str> = BOOK.to_vec();
    fl.extend(["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    let mut c = Ctx::new(&fl);
    // the first read: both "live" HELD at log (a record + a line each); nothing verified, nothing skipped
    assert_eq!((c.p.rg65.b, c.p.rg65.c, c.p.rg65.held_b, c.p.rg65.held_c, c.p.rg65.b_want, c.p.rg65.held), (Mode::Log, Mode::Log, true, true, false, false));
    assert_eq!(c.p.rg65.b_live, LiveSt::No);
    for k in [K_B, K_C] {
        assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == k && r["err"] == "held" && r["kept"] == "log" && r["dip65"] == true), "{k}: {:?}", c.recs);
        assert!(c.lines.iter().any(|l| l.contains(&format!("\"{k}\" is HELD (present at the first read)"))), "{k}: {:?}", c.lines);
    }
    let ch = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == true).unwrap();
    assert_eq!((ch["dip65"]["small_floor"].as_str(), ch["dip65"]["rearm_nohist"].as_str()), (Some("log"), Some("log")), "{ch}");
    assert!(c.lines.iter().any(|l| l.contains("HOLDFLOOR (rule B) LOG [live HELD]") && l.contains("FRESHWHALE (rule C) LOG [live HELD]")), "{:?}", c.lines);
    let st = c.p.rg65_status();
    assert!(st.contains("HOLDFLOOR LOG: fills") && st.contains("FRESHWHALE LOG: arms") && st.contains("DIP74 HOLDFLOOR LOG (live HELD)") && st.contains("FRESHWHALE LOG (live HELD): skipped live 0"), "{st}");
    assert!(hf::live_set(1).is_none());
    // THE RELOAD: the file rewritten; the clock reads it again (its 10 s check is due, the mtime moved)
    let reload = |c: &mut Ctx, json: &str| {
        std::thread::sleep(Duration::from_millis(15));
        std::fs::write(&ctl, json).unwrap();
        if let Some(x) = c.p.rg65.ctl.as_mut() { x.2 = Instant::now() - Duration::from_secs(11); }
        c.tick(10);
    };
    // "live" still in the file: still held (a re-read does not release it); a bad value does not release it either, and is refused
    reload(&mut c, r#"{"small_floor": "live", "rearm_nohist": "live", "note": "again"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.c, c.p.rg65.held_b, c.p.rg65.held_c), (Mode::Log, Mode::Log, true, true));
    let n0 = c.p.rg65.ctl_errors;
    reload(&mut c, r#"{"small_floor": "on", "rearm_nohist": "yes"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.c, c.p.rg65.held_b, c.p.rg65.held_c, c.p.rg65.ctl_errors), (Mode::Log, Mode::Log, true, true, n0 + 2), "bad values: the old values stay, still held");
    assert!(c.lines.iter().any(|l| l.contains("\"small_floor\" REFUSED") && l.contains("off | log | live")) && c.lines.iter().any(|l| l.contains("\"rearm_nohist\" REFUSED")), "{:?}", c.lines);
    // "log" releases both
    reload(&mut c, r#"{"small_floor": "log", "rearm_nohist": "log"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.c, c.p.rg65.held_b, c.p.rg65.held_c), (Mode::Log, Mode::Log, false, false));
    // "live" now: rule C LIVE at once; rule B: live WANTED, the guard check started, log in force until it passes
    reload(&mut c, r#"{"small_floor": "live", "rearm_nohist": "live"}"#);
    assert_eq!((c.p.rg65.c, c.p.rg65.b, c.p.rg65.b_want, c.p.rg65.b_live.clone(), c.p.rg65.n.b_verifies), (Mode::Live, Mode::Log, true, LiveSt::Verifying, 1));
    let ch = c.ev("presend_live_ledger_mode").into_iter().filter(|r| r["ok"] == true).next_back().unwrap();
    assert_eq!((ch["dip65"]["small_floor"].as_str(), ch["dip65"]["rearm_nohist"].as_str(), ch["was"]["dip65"]["small_floor"].as_str()), (Some("live"), Some("live"), Some("log")), "{ch}");
    let l = c.lines.iter().rev().find(|l| l.contains("PRESEND LIVE LEDGER MODES dip65: small_floor")).unwrap().clone();
    assert!(l.contains("HOLDFLOOR (rule B) LOG (live: verifying the guard): RE-ARM tries carry the check ON CHAIN") && l.contains("T2 tries: UNCHANGED, the log verdict only")
        && l.contains("FRESHWHALE (rule C) LIVE") && l.contains("is NOT armed (skip rearm_nohist)"), "{l}");
    assert!(c.lines.iter().any(|l| l.contains("HOLDFLOOR: going live: checking the guard CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ")), "{:?}", c.lines);
    // a bad value while live is wanted / rule C is live: both stay
    reload(&mut c, r#"{"small_floor": "x", "rearm_nohist": 7}"#);
    assert_eq!((c.p.rg65.c, c.p.rg65.b_want, c.p.rg65.b_live.clone()), (Mode::Live, true, LiveSt::Verifying));
    // the keys removed: both off (rule B's check forgotten)
    reload(&mut c, r#"{"note": "no dip65 key"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.c, c.p.rg65.b_want, c.p.rg65.b_live.clone()), (Mode::Off, Mode::Off, false, LiveSt::No));
    let fin = c.p.rg65_finish().unwrap();
    assert_eq!((fin["small_floor"].as_str(), fin["rearm_nohist"].as_str(), fin["dip74"]["b"]["verifies"].as_u64(), fin["dip74"]["c"]["skipped"].as_u64()), (Some("off"), Some("off"), Some(1), Some(0)), "{fin}");
    let _ = std::fs::remove_file(&ctl);
}

/// log / off never show a dip74 part: the status line, run_end and the change line of rule B / C at log are dip73's texts
#[test]
fn dip74_log_and_off_have_no_dip74_part() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&BOOK);
    c.apply(r#"{"small_floor": "log", "rearm_nohist": "log"}"#);
    assert!(!c.p.rg65.u74 && !c.p.rg65.b_want && c.p.rg65.b_live == LiveSt::No);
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
    assert!(c.p.rg65_status().contains("FRESHWHALE LIVE: skipped live 1"), "{}", c.p.rg65_status());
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

// ---- rule B live: the modes, the sets, the try's bytes, the landing ------------------------------------------------------------------
/// a current-thread runtime that is never driven: the guard check's task is spawned and never answers (the tests give the answer
/// through hf74_set_verified, as dip68's)
fn rt() -> tokio::runtime::Runtime { tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap() }

/// RULE B LIVE's modes: refused without the cascade sets and with --presend-live-guard; THE HOLD; live only after the guard check (its
/// answer through the test hook); a failed check keeps log until the key changes; off / log end live (the sender sees nothing)
#[test]
fn dip74_rule_b_held_verify_and_modes() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rt = rt();
    let _g = rt.enter();
    // no cascade sets: "live" refused, log kept (rule C's key is not touched by it)
    let mut c = Ctx::new(&[]);
    c.apply(r#"{"small_floor": "log"}"#);
    c.apply(r#"{"small_floor": "live"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.b_want, c.p.rg65.b_live.clone()), (Mode::Log, false, LiveSt::No));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == K_B && r["err"] == hf::WHY_NO_SETS && r["kept"] == "log"), "{:?}", c.recs);
    assert!(c.lines.iter().any(|l| l.contains("\"small_floor\" REFUSED") && l.contains("--presend-live-cascade on")), "{:?}", c.lines);
    // --presend-live-guard set (its own holder floors): refused, log kept
    let mut c = Ctx::new(&["--presend-live-tbal", "on", "--presend-live-fam-log", "--presend-live-cascade", "on", "--presend-live-guard", "holders", "--presend-live-guard-program", "75hbt6uvDqjPZ9WgFtMhBnTeyHw7cinoHiz4FD2vEz2d"]);
    c.apply(r#"{"small_floor": "log"}"#);
    c.apply(r#"{"small_floor": "live"}"#);
    assert!(c.p.rg65.b == Mode::Log && !c.p.rg65.b_want && c.lines.iter().any(|l| l.contains("\"small_floor\" REFUSED") && l.contains("--presend-live-guard set")), "{:?}", c.lines);
    // the first read says live: HELD at log; a bad value does not release; log releases
    let mut c = Ctx::new(&BOOK);
    c.apply(r#"{"small_floor": "live"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.held_b, c.p.rg65.b_want, c.p.rg65.b_live.clone()), (Mode::Log, true, false, LiveSt::No));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == K_B && r["err"] == "held"));
    c.apply(r#"{"small_floor": "bogus"}"#);
    assert!(c.p.rg65.held_b && c.p.rg65.b == Mode::Log);
    c.apply(r#"{"small_floor": "log"}"#);
    assert!(!c.p.rg65.held_b && c.p.rg65.b == Mode::Log);
    // live: VERIFYING (log in force, the sender sees nothing)
    c.apply(r#"{"small_floor": "live"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.b_want, c.p.rg65.b_live.clone(), c.p.rg65.n.b_verifies), (Mode::Log, true, LiveSt::Verifying, 1));
    assert!(c.lines.iter().any(|l| l.contains("HOLDFLOOR: going live: checking the guard")) && hf::live_set(7_400_001).is_none());
    assert_eq!(c.p.fs_map().get("dip65").map(|j| j["small_floor"].clone()), Some(serde_json::json!("live")), "the key's value; the status says where live stands");
    assert!(c.p.rg65_status().contains("DIP74 HOLDFLOOR live: verifying the guard"), "{}", c.p.rg65_status());
    // the check fails: REFUSED, stays log; the same key: no new check
    c.p.hf74_set_verified(Err("a deadline 50 slots ahead FAILED in simulation (auth)".into()));
    c.drain();
    assert!(matches!(c.p.rg65.b_live, LiveSt::Refused(_)) && c.p.rg65.b == Mode::Log && c.p.rg65.b_want);
    assert!(c.ev("holdfloor_live").iter().any(|r| r["ok"] == false) && c.lines.iter().any(|l| l.contains("HOLDFLOOR live REFUSED")), "{:?}", c.lines);
    c.apply(r#"{"small_floor": "live", "note": 1}"#);
    assert!(matches!(c.p.rg65.b_live, LiveSt::Refused(_)) && c.p.rg65.n.b_verifies == 1, "the same key: no new check");
    // log, then live: checked again; it passes: LIVE ON CHAIN
    c.apply(r#"{"small_floor": "log"}"#);
    assert_eq!((c.p.rg65.b_live.clone(), c.p.rg65.b_want), (LiveSt::No, false));
    c.apply(r#"{"small_floor": "live"}"#);
    assert_eq!((c.p.rg65.b_live.clone(), c.p.rg65.n.b_verifies), (LiveSt::Verifying, 2));
    c.p.hf74_set_verified(Ok("checked".into()));
    c.drain();
    assert_eq!((c.p.rg65.b, c.p.rg65.b_live.clone()), (Mode::Live, LiveSt::Live));
    let lv = c.ev("holdfloor_live").into_iter().find(|r| r["ok"] == true).expect("holdfloor_live ok");
    assert_eq!((lv["name"].as_str(), lv["program"].as_str(), lv["max_viol"].as_u64()), (Some("HOLDFLOOR"), Some(ps68_cx::PROGRAM_DEF), Some(1)));
    assert!(c.lines.iter().any(|l| l.contains("HOLDFLOOR LIVE: checked") && l.contains("T2 tries unchanged")), "{:?}", c.lines);
    let st = c.p.rg65_status();
    assert!(st.contains("HOLDFLOOR LIVE: fills") && st.contains("DIP74 HOLDFLOOR LIVE ON CHAIN"), "{st}");
    // a bad value while live: stays live; the guard program changes (CROWDEXIT's key): checked again
    c.apply(r#"{"small_floor": "x"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.b_live.clone()), (Mode::Live, LiveSt::Live));
    c.p.cx68.allowlist = Some([0x33; 32]);
    c.p.hf74_tick();
    assert_eq!((c.p.rg65.b, c.p.rg65.b_live.clone(), c.p.rg65.n.b_verifies), (Mode::Log, LiveSt::Verifying, 3), "another allowlist: verified again before it is used");
    c.p.hf74_set_verified(Ok("checked again".into()));
    assert_eq!(c.p.rg65.b_live, LiveSt::Live);
    // log: live ends, the fills keep the log verdict; off: nothing
    c.apply(r#"{"small_floor": "log"}"#);
    assert_eq!((c.p.rg65.b, c.p.rg65.b_want, c.p.rg65.b_live.clone()), (Mode::Log, false, LiveSt::No));
    c.apply(r#"{"small_floor": "off"}"#);
    assert_eq!(c.p.rg65.b, Mode::Off);
    let fin = c.p.rg65_finish().unwrap();
    assert_eq!((fin["dip74"]["b"]["verifies"].as_u64(), fin["dip74"]["b"]["live"].as_str()), (Some(3), Some("no")), "{fin}");
}

/// the book of the set tests: the dumper 9% (the window's trigger), 6.5%, exactly 3.0% (out: >= 3), then 2.9 / 1.8 / 1.6 / 0.9 / 0.6 (rule
/// B's five: the top 8 overall after ours), ours 1.0%, and 0.55 / 0.5 / 0.45 (below the top 8: CROWDEXIT's band set takes 0.55 and 0.5)
fn book74(p: &mut PsLive, mint: Pk, curve: Pk) -> Vec<(Pk, u64)> {
    let hold: Vec<(Pk, u64)> = vec![(h(0xA0), pct(9.0)), (h(0xA1), pct(6.5)), (h(0xA2), pct(3.0)), (h(0xA3), pct(2.9)), (h(0xA4), pct(1.8)), (h(0xA5), pct(1.6)), (h(0xA6), pct(0.9)),
        (USER, pct(1.0)), (h(0xA7), pct(0.6)), (h(0xA8), pct(0.55)), (h(0xA9), pct(0.5)), (h(0xAA), pct(0.45))];
    let b = p.d43.book.as_mut().unwrap();
    b.create(mint, 1000, curve);
    b.snapshot(mint, curve, &hold, 1000, arbx::fast::mono_ns());
    hold
}
/// rule B live, the guard check passed (the tests' hook)
fn b_live(c: &mut Ctx) {
    c.apply(r#"{"small_floor": "log"}"#);
    c.apply(r#"{"small_floor": "live"}"#);
    c.p.hf74_set_verified(Ok("test".into()));
    c.drain();
    assert_eq!(c.p.rg65.b_live, LiveSt::Live);
}

/// THE LIVE SETS: a RE-ARM window's floors = the cascade set's 0.5..3% non-trigger holders (= what rugguard::small_floor floors on the
/// record), floor 0.9 x the signing bag in whole tokens, the book's real account else the Token-2022 ATA; they follow the cascade
/// set; a T2 window never has one; fewer than 2 members / no snapshot = none; with CROWDEXIT live too, rule B's accounts are the head
/// of CROWDEXIT's; off / log: the sender sees nothing
#[test]
fn dip74_rule_b_live_sets() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let rt = rt();
    let _g = rt.enter();
    let mut c = Ctx::new(&BOOK);
    let (mint, curve) = ([0x77u8; 32], [0x78u8; 32]);
    let hold = book74(&mut c.p, mint, curve);
    // window 7_400_001: a RE-ARM window on the mint, its dumper h(0xA0); window 7_400_002: a T2 window on another mint, the same book
    let (wr, wt) = (7_400_001u64, 7_400_002u64);
    c.p.test_win(wr, mint, h(0xA0));
    c.p.rm.as_mut().unwrap().ids.insert(wr, 300_000_000);
    let m2: Pk = [0x66; 32];
    let _ = book74(&mut c.p, m2, curve);
    c.p.test_win(wt, m2, h(0xA0));
    // LOG: the cascade sets are taken, the sender sees nothing
    c.apply(r#"{"small_floor": "log"}"#);
    c.p.wset43(wr, &mint);
    c.p.wset43(wt, &m2);
    assert!(hf::live_set(wr).is_none() && c.p.rg65.b_ids.is_empty());
    // LIVE (verified): the armed re-arm window gets its floors at once (from its latest cascade set); the T2 window none
    c.apply(r#"{"small_floor": "live"}"#);
    assert!(hf::live_set(wr).is_none(), "verifying: nothing yet");
    c.p.hf74_set_verified(Ok("test".into()));
    let s = hf::live_set(wr).expect("the re-arm window's live set");
    assert!(hf::live_set(wt).is_none(), "a T2 window: never (the log verdict only)");
    assert_eq!((s.h.n, s.g.max_leavers, s.g.program, s.g.allowlist, s.g.mode), (5, 1, arbx::tx::pk(ps68_cx::PROGRAM_DEF), None, g43m::Mode::Holders));
    let want: Vec<(Pk, u64)> = [0xA3u8, 0xA4, 0xA5, 0xA6, 0xA7].iter().map(|b| (h(*b), hold.iter().find(|x| x.0 == h(*b)).unwrap().1)).collect();
    for (i, (w, bal)) in want.iter().enumerate() {
        assert_eq!(s.h.f[i], (arbx::pda::ata(w, &mint, &arbx::pda::TOKEN_2022), cxr::floor_tokens(*bal, 0.9), *w), "member {i}: no account seen = the Token-2022 ATA; floor 0.9 x in whole tokens");
    }
    assert!((26_099_999..=26_100_000).contains(&s.h.f[0].1), "2.9% of 1e9 tokens x 0.9: {}", s.h.f[0].1);
    // = the members rugguard::small_floor floors on the record's cascade.set (the log verdict's own set)
    let mut att = Att::test(wr, mint, [0x41; 64]);
    att.t_send = arbx::feeds::clock::now_ns() + 1;
    c.p.sign43(&att);
    let casc = c.p.cascade_sig43(&att.sig, &mint).expect("the try's cascade verdict");
    assert_eq!(rg::small_floor(&casc["set"]), Some((5, 0)));
    let floored: Vec<String> = casc["set"].as_array().unwrap().iter().filter(|x| x["trig"] == false && (0.5..3.0).contains(&x["sign_pct"].as_f64().unwrap())).map(|x| x["w"].as_str().unwrap().to_string()).collect();
    assert_eq!(floored, want.iter().map(|x| b58(&x.0)).collect::<Vec<_>>());
    // the set follows the book: 0xA4 sells out (its real account seen), 0xA7 buys up to 2.0% -> the new order, the real account
    let b = c.p.d43.book.as_mut().unwrap();
    b.post(&arbx::feeds::TokBal { mint, owner: h(0xA4), acct: [0xE4; 32], amount: 0 }, 1001);
    b.post(&arbx::feeds::TokBal { mint, owner: h(0xA7), acct: [0xE7; 32], amount: pct(2.0) }, 1001);
    c.p.wset43(wr, &mint);
    let s = hf::live_set(wr).unwrap();
    assert_eq!(s.h.f[..s.h.n as usize].iter().map(|f| f.2).collect::<Vec<_>>(), vec![h(0xA3), h(0xA7), h(0xA5), h(0xA6), h(0xA8)], "0xA4 gone, 0xA7 up, 0.55% now in the top 8");
    assert_eq!(s.h.f[1].0, [0xE7; 32], "the book's real account");
    // CROWDEXIT's set of the same book (the band's top 8, ours and the trigger out): rule B's members are its head, in its order (a try
    // that carries both guards needs no new account key for rule B)
    let cxs = cxr::select(&c.p.d43.book.as_ref().unwrap().top_holders(&mint, cxr::SCAN), &[USER], Some(&h(0xA0)), &cxr::Params::default());
    assert_eq!(cxs.iter().map(|m| m.0).collect::<Vec<_>>(), vec![h(0xA3), h(0xA7), h(0xA5), h(0xA6), h(0xA8), h(0xA9)]);
    assert_eq!(cxs[..s.h.n as usize].iter().map(|m| m.0).collect::<Vec<_>>(), s.h.f[..s.h.n as usize].iter().map(|f| f.2).collect::<Vec<_>>());
    // fewer than 2 members: no live set (the check could not fail); no snapshot of the mint: none
    let m3: Pk = [0x55; 32];
    let b = c.p.d43.book.as_mut().unwrap();
    b.create(m3, 1000, curve);
    b.snapshot(m3, curve, &[(h(0xA0), pct(9.0)), (h(0xB1), pct(1.0)), (h(0xB2), pct(4.0))], 1000, arbx::fast::mono_ns());
    c.p.test_win(7_400_003, m3, h(0xA0));
    c.p.rm.as_mut().unwrap().ids.insert(7_400_003, 300_000_000);
    c.p.wset43(7_400_003, &m3);
    assert!(hf::live_set(7_400_003).is_none(), "one floored holder: no check");
    let m4: Pk = [0x44; 32];
    let b = c.p.d43.book.as_mut().unwrap();
    b.create(m4, 1000, curve);
    for k in [0xB1u8, 0xB2, 0xB3] { b.post(&arbx::feeds::TokBal { mint: m4, owner: h(k), acct: [k ^ 0xFF; 32], amount: pct(1.0) }, 1001); }
    c.p.test_win(7_400_004, m4, h(0xA0));
    c.p.rm.as_mut().unwrap().ids.insert(7_400_004, 300_000_000);
    c.p.wset43(7_400_004, &m4);
    assert!(c.p.d43.wsets.get(&7_400_004).is_some_and(|q| q.back().is_some_and(|x| x.1.len() == 3)) && hf::live_set(7_400_004).is_none(), "no true-balance snapshot of the mint: today's try");
    // the window ends: its set leaves at the next tick
    if let Some(w) = c.p.wins.get_mut(&wr) { w.disarmed = Some("expired"); }
    c.p.hf74_tick();
    assert!(hf::live_set(wr).is_none() && c.p.rg65.b_ids.is_empty());
    // log: the sender sees nothing any more
    c.p.test_win(7_400_005, mint, h(0xA0));
    c.p.rm.as_mut().unwrap().ids.insert(7_400_005, 300_000_000);
    c.p.wset43(7_400_005, &mint);
    assert!(hf::live_set(7_400_005).is_some());
    c.apply(r#"{"small_floor": "log"}"#);
    assert!(hf::live_set(7_400_005).is_none());
}

/// the pure parts: the members (the trigger, >= 3%, < 0.5% out; the record's 4-decimal rounding), the size rule
#[test]
fn dip74_members_and_shrink() {
    let raw = |x: f64| (x / 100.0 * pl::SUPPLY).round() as u64;
    let set: Vec<(Pk, u64, bool)> = vec![(h(1), raw(6.5), false), (h(2), raw(2.9), true), (h(3), raw(2.99996), false), (h(4), raw(2.99994), false), (h(5), raw(1.6), false),
        (h(6), raw(0.5), false), (h(7), raw(0.49996), false), (h(8), raw(0.49994), false)];
    // 2.99996% prints 3.0 (out, as on the record), 2.99994% prints 2.9999 (in); 0.49996% prints 0.5 (in), 0.49994% prints 0.4999 (out)
    assert_eq!(hf::members(&set).iter().map(|x| x.0).collect::<Vec<_>>(), vec![h(4), h(5), h(6), h(7)]);
    let rec: Vec<serde_json::Value> = set.iter().map(|(w, b, t)| serde_json::json!({"w": b58(w), "sign_pct": ((*b as f64 / pl::SUPPLY * 100.0) * 1e4).round() / 1e4, "land_pct": 0.0, "trig": t})).collect();
    assert_eq!(rg::small_floor(&serde_json::Value::Array(rec)).map(|x| x.0 as usize), Some(hf::members(&set).len()), "= rugguard::small_floor's floored members");
    assert_eq!((hf::MAX_VIOL, hf::can_fail(1), hf::can_fail(2)), (1, false, true));
    assert_eq!((hf::shrink(8), hf::shrink(3), hf::shrink(2), hf::shrink(1)), (7, 2, 0, 0));
}

/// an instruction as comparable parts
fn ixk(ix: &build::Ix) -> (Pk, Vec<u8>, Vec<(Pk, bool, bool)>) { (ix.program, ix.data.clone(), ix.accounts.iter().map(|a| (a.key, a.signer, a.writable)).collect()) }
/// a guard set of `n` floors: account [0xA0 + i], floor 9,000,000 + i whole tokens, wallet [0xB0 + i] (`base`: another account range)
fn hset74(n: u8, base: u8) -> g43m::HSet {
    let mut s = g43m::HSet::default();
    for i in 0..n { s.f[i as usize] = ([base + i; 32], 9_000_000 + i as u32, [0xB0 + i; 32]); }
    s.n = n; s.why = g43m::WHY_OK; s.t_snap = arbx::fast::mono_ns();
    s
}
fn hexs(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// THE LIVE TRY'S BYTES (the sender's builder ps74_hf::try_ixs, a re-arm window, under the largest tip + the loaded-data limit and
/// without a tip). Printed for BUILD.md; HF_GUARD_IX_OUT=<file>: the instructions written for the LiteSVM test
/// (program/snipe-guard-svm/tests/v04_hf.rs runs them on the BUILT v0.4 program)
///  (1) no CROWDEXIT guard: OUR snipe-guard at index 2 in place of Lighthouse = [0x54, 0x05, deadline, n, 1, n x floor], accounts
///      [our wallet (signer)] + the n floor accounts; every other instruction and role as the Lighthouse try's
///  (2) CROWDEXIT's guard on the try: its instruction byte for byte as without rule B + rule B's floors-only ASSERT at index 3 =
///      [0x54, 0x04, n, 1, n x floor]; the ATA / buy / tip roles one up; 8 + 5 n bytes more when its accounts are CROWDEXIT's; past
///      1,232 bytes rule B's floors are dropped from the tail (fewer than 2: no second instruction = CROWDEXIT's try exactly)
///  (3) the program's own logic on rule B's data: 0 / 1 below pass, 2 below abort "floors"; the landing's classification
#[test]
fn dip74_hf_live_try_bytes() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    // our AMS wallet as the fee payer / the guards' signer (compiled into v0.4); signed with a stand-in key (the size is the same)
    let user = arbx::tx::pk("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x");
    assert!(sgl::is_compiled(&user));
    let l = snipe_build::launch_from_target(arbx::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), arbx::tx::pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
    let w = SWin { id: 7_400_021, mint: l.mint, launch: l, st_ns: 0, stop_ns: u64::MAX, en_slot: 10, vsol: 40 * S, vtok: 800_000_000_000_000, fr: 0.0125, pos: (1, 0, 0),
        pace: pl::Pace::new(0, 4, 400_000_000), n: 0, done: false, spend: 300_000_000, rearm: true, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: None, bd: None, g43: g43m::HSet::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None };
    let lh = GuardEnc { disc: 15, op: 4, acct: true };
    let tips: Vec<Pk> = send::known_tip_accounts(config::SendKind::Helius).iter().map(|a| arbx::tx::pk(a)).collect();
    let prog = arbx::tx::pk(ps68_cx::PROGRAM_DEF);
    let cxg = ps68_cx::Cx68::default().guard();
    let hfg = hf::guard(prog, None);
    assert_eq!((hfg.max_leavers, hfg.theta, hfg.floor_rearm, cxg.max_leavers), (1, 0.9, true, 2));
    const DL: u64 = 461_000_123;
    let bh = [9u8; 32];
    let size = |ixs: &[build::Ix]| build::sign(&build::compile_v0(user, ixs, bh, &[], &[]).unwrap(), &key).len();
    let mut rows: Vec<String> = Vec::new();
    let mut fixture: Option<String> = None;
    for (tip, ll, name) in [(Some((tips[0], 1_000_000u64)), Some(16_777_216u32), "tip + loaded-data limit (r125)"), (None, None, "no tip")] {
        let body = |gix: build::Ix| { let (mut i, r) = att_ixs_fee(user, &w, 1_234_567, 110_000, 50_000, gix, tip); speed16::add_ll(&mut i, ll); (i, r) };
        let lh_try = g43m::try_ixs(None, w.id, &g43m::HSet::default(), 0, user, DL, bh, |d| guard_ix_enc(lh, d), body);
        let lh_bytes = size(&lh_try.ixs);
        // (1) rule B's own guard instruction
        let mut own = Vec::new();
        for nb in 2..=8u8 {
            let hfl = HfLive { g: hfg.clone(), h: hset74(nb, 0xA0) };
            let (gt, t): (GTry, HfTry) = hf::try_ixs(None, &hfl, true, w.id, arbx::fast::mono_ns(), user, DL, bh, |d| guard_ix_enc(lh, d), body);
            let bytes = size(&gt.ixs);
            assert!(gt.used && bytes <= 1232 && t == HfTry { nf: nb as usize, dropped: 0, how: 1, why: None }, "{name} own n {nb}: {bytes} bytes, {t:?}");
            assert_eq!((gt.roles, gt.ixs.len()), (lh_try.roles, lh_try.ixs.len()), "the roles and the instruction count are the Lighthouse try's");
            let g = gt.roles.guard.unwrap() as usize;
            assert_eq!(g, 2);
            let mut want = vec![sgl::OP_ASSERT, sgl::F_DEADLINE | sgl::F_FLOORS];
            want.extend(DL.to_le_bytes());
            want.push(nb); want.push(1);
            for i in 0..nb { want.extend((9_000_000 + i as u32).to_le_bytes()); }
            let mut accts = vec![(user, true, false)];
            accts.extend((0..nb).map(|i| ([0xA0 + i; 32], false, false)));
            assert_eq!(ixk(&gt.ixs[g]), (prog, want, accts), "{name} own n {nb}: [0x54, 0x05, deadline, n, max_viol 1, floors], our wallet signs, the floor accounts read-only");
            for (k, ix) in gt.ixs.iter().enumerate() { if k != g { assert_eq!(ixk(ix), ixk(&lh_try.ixs[k]), "instruction {k} is the Lighthouse try's"); } }
            own.push(format!("{nb}: {bytes}"));
            if tip.is_some() && nb == 5 {
                let mut f = format!("own_data {}\n", hexs(&gt.ixs[g].data));
                for a in &gt.ixs[g].accounts { f.push_str(&format!("own_account {} {} {}\n", hexs(&a.key), a.signer as u8, a.writable as u8)); }
                fixture = Some(f);
            }
        }
        rows.push(format!("{name}: rule B's own guard (deadline + n floors, max_viol 1), n: bytes = {} | Lighthouse try {lh_bytes}", own.join(", ")));
        // (2) behind CROWDEXIT's guard: rule B's members = the head of CROWDEXIT's (the same token accounts)
        for nc in 3..=8u8 {
            let cx = CxLive { g: cxg.clone(), h: hset74(nc, 0xA0) };
            let gt0 = g43m::try_ixs_k46(Some(&cx.g), w.id, true, false, &cx.h, arbx::fast::mono_ns(), user, DL, bh, None, |d| guard_ix_enc(lh, d), body);
            let b0 = size(&gt0.ixs);
            assert!(gt0.used && gt0.nf == nc as usize && b0 <= 1232);
            let mut cells = Vec::new();
            for nb in 2..=nc {
                let hfl = HfLive { g: hfg.clone(), h: hset74(nb, 0xA0) };
                let (gt, t) = hf::try_ixs(Some(&cx), &hfl, true, w.id, arbx::fast::mono_ns(), user, DL, bh, |d| guard_ix_enc(lh, d), body);
                let bytes = size(&gt.ixs);
                assert!(bytes <= 1232 && gt.nf == gt0.nf && gt.dropped == gt0.dropped, "CROWDEXIT's floors are never dropped for rule B");
                assert_eq!(ixk(&gt.ixs[2]), ixk(&gt0.ixs[2]), "CROWDEXIT's guard instruction: byte for byte as without rule B");
                if t.how == 0 {
                    // no room for 2 floors: CROWDEXIT's try exactly
                    assert_eq!((t.nf, t.why, gt.roles, bytes), (0, Some("size"), gt0.roles, b0));
                    assert!(gt.ixs.len() == gt0.ixs.len() && gt.ixs.iter().zip(&gt0.ixs).all(|(a, b)| ixk(a) == ixk(b)) && b0 + 8 + 5 * 2 > 1232);
                    cells.push(format!("{nb}: none"));
                    continue;
                }
                assert_eq!((t.how, t.why, t.nf + t.dropped, t.nf >= 2), (2, None, nb as usize, true), "{t:?}");
                assert_eq!(bytes, b0 + 8 + 5 * t.nf, "{name} cx {nc} b {nb}: 8 bytes + 5 per floor (no new account key)");
                if t.dropped > 0 { assert!(b0 + 8 + 5 * (t.nf + 1) > 1232, "the most floors that fit"); }
                let mut want = vec![sgl::OP_ASSERT, sgl::F_FLOORS, t.nf as u8, 1];
                for i in 0..t.nf { want.extend((9_000_000 + i as u32).to_le_bytes()); }
                let mut accts = vec![(user, true, false)];
                accts.extend((0..t.nf as u8).map(|i| ([0xA0 + i; 32], false, false)));
                assert_eq!(ixk(&gt.ixs[3]), (prog, want, accts), "{name} cx {nc} b {nb}: [0x54, 0x04, n, max_viol 1, floors] right behind the guard");
                let up = |r: Option<u8>| r.map(|x| x + 1);
                assert_eq!(gt.roles, pl::Roles { guard: Some(2), ata: up(gt0.roles.ata), buy: up(gt0.roles.buy), tip: up(gt0.roles.tip) });
                assert_eq!(gt.ixs.len(), gt0.ixs.len() + 1);
                for k in 0..gt0.ixs.len() { assert_eq!(ixk(&gt.ixs[if k <= 2 { k } else { k + 1 }]), ixk(&gt0.ixs[k]), "every other instruction is CROWDEXIT's try's, in its order"); }
                cells.push(if t.dropped > 0 { format!("{nb}: {bytes} ({} carried)", t.nf) } else { format!("{nb}: {bytes}") });
                if tip.is_some() && nc == 8 && nb == 5 {
                    let mut f = format!("# dip74 HOLDFLOOR guard instructions (the engine's sender builder, dip74_hf_live_try_bytes): a re-arm try with CROWDEXIT's guard (8 floors, max_viol 2)\n# + rule B's floors-only ASSERT (5 floors, max_viol 1) = {bytes} bytes; and rule B's own guard instruction (deadline + 5 floors, max_viol 1)\nprogram {}\ndeadline {DL}\nuser {}\n", hexs(&prog), hexs(&user));
                    f.push_str(&format!("cx_data {}\n", hexs(&gt.ixs[2].data)));
                    for a in &gt.ixs[2].accounts { f.push_str(&format!("cx_account {} {} {}\n", hexs(&a.key), a.signer as u8, a.writable as u8)); }
                    f.push_str(&format!("b2_data {}\n", hexs(&gt.ixs[3].data)));
                    for a in &gt.ixs[3].accounts { f.push_str(&format!("b2_account {} {} {}\n", hexs(&a.key), a.signer as u8, a.writable as u8)); }
                    for i in 0..8u8 { f.push_str(&format!("floor {} {}\n", hexs(&[0xA0 + i; 32]), 9_000_000 + i as u32)); }
                    fixture = Some(format!("{f}{}", fixture.take().expect("the own guard's part")));
                }
            }
            rows.push(format!("{name}: CROWDEXIT {nc} floors alone {b0} bytes; + rule B's second ASSERT, n: bytes = {}", cells.join(", ")));
        }
        // rule B's members NOT among CROWDEXIT's floor accounts (a tie at the 8th place / another moment): 37 bytes a floor
        for (nc, nb) in [(5u8, 3u8), (5, 4), (8, 2)] {
            let cx = CxLive { g: cxg.clone(), h: hset74(nc, 0xA0) };
            let b0 = size(&g43m::try_ixs_k46(Some(&cx.g), w.id, true, false, &cx.h, arbx::fast::mono_ns(), user, DL, bh, None, |d| guard_ix_enc(lh, d), body).ixs);
            let (gt, t) = hf::try_ixs(Some(&cx), &HfLive { g: hfg.clone(), h: hset74(nb, 0xC0) }, true, w.id, arbx::fast::mono_ns(), user, DL, bh, |d| guard_ix_enc(lh, d), body);
            let bytes = size(&gt.ixs);
            assert!(bytes <= 1232 && bytes == if t.nf > 0 { b0 + 8 + 37 * t.nf } else { b0 }, "{name} cx {nc} b {nb} other accounts: {bytes} vs {b0}, {t:?}");
            rows.push(format!("{name}: CROWDEXIT {nc} floors ({b0} bytes) + rule B {nb} floors on OTHER accounts: {bytes} bytes, {} carried", t.nf));
        }
        // a send profile's lean / marker shape: never a second instruction (CROWDEXIT's try exactly)
        let cx = CxLive { g: cxg.clone(), h: hset74(4, 0xA0) };
        let gt0 = g43m::try_ixs_k46(Some(&cx.g), w.id, true, false, &cx.h, arbx::fast::mono_ns(), user, DL, bh, None, |d| guard_ix_enc(lh, d), body);
        let (gt, t) = hf::try_ixs(Some(&cx), &HfLive { g: hfg.clone(), h: hset74(3, 0xA0) }, false, w.id, arbx::fast::mono_ns(), user, DL, bh, |d| guard_ix_enc(lh, d), body);
        assert!(t == HfTry { nf: 0, dropped: 0, how: 0, why: Some("lean_shape") } && gt.roles == gt0.roles && gt.ixs.len() == gt0.ixs.len() && gt.ixs.iter().zip(&gt0.ixs).all(|(a, b)| ixk(a) == ixk(b)));
    }
    for r in &rows { eprintln!("dip74 HOLDFLOOR live try: {r}"); }
    // the hand-off's numbers at r125's shape: CROWDEXIT's 8 floors (1,198 bytes) leave room for 5 of rule B's
    assert!(rows.iter().any(|r| r.starts_with("tip + loaded-data limit (r125): CROWDEXIT 8 floors alone 1198 bytes") && r.contains("5: 1231,") && r.contains("6: 1231 (5 carried)") && r.contains("8: 1231 (5 carried)")), "{rows:?}");
    // (3) the program's own logic (snipe_guard::logic, the code the built program runs) on rule B's floors-only data: AUTH passes for our
    // compiled wallet without a list; 0 / 1 below pass, 2 below abort "floors" with 2 counted; no clock is read
    let hfl = HfLive { g: hfg.clone(), h: hset74(5, 0xA0) };
    let ix2 = hf::ix2(&hfl, user, 5);
    assert_eq!(sgl::auth(ix2.accounts.len(), ix2.accounts[0].signer, &ix2.accounts[0].key, || Err(0)).ok(), Some(5), "5 balance accounts after the wallet");
    let run = |amts: [u64; 5]| sgl::assert_checks(&ix2.data, || -> Option<u64> { panic!("no deadline in the second instruction") }, |i| amts.get(i).copied(), 5);
    let fl = |i: u64| (9_000_000 + i) * 1_000_000;
    assert!(run([fl(0), fl(1), fl(2), fl(3), fl(4)]).is_ok() && run([fl(0), fl(1) - 1, fl(2), fl(3), fl(4)]).is_ok(), "0 / 1 below: pass");
    let f = run([fl(0), fl(1) - 1, fl(2), 0, fl(4)]).unwrap_err();
    assert_eq!((f.kind, f.cnt, f.idx), (sgl::K_FLOORS, 2, 3), "2 below: abort; the worst holder's index");
    // the landing: a failure at index 3 of a try that carried the second instruction = "guard_abort" (pl::classify alone: "other")
    let roles = pl::Roles { guard: Some(2), ata: Some(4), buy: Some(6), tip: Some(7) };
    let (s2, s1, s0) = ([0x74u8; 64], [0x75u8; 64], [0x76u8; 64]);
    hf::note_try(&s2, &HfTry { nf: 5, dropped: 0, how: 2, why: None });
    hf::note_try(&s1, &HfTry { nf: 5, dropped: 0, how: 1, why: None });
    let e_fl = |ix: u8| format!("ix{ix}:custom:0x{:x}", sgl::code(f));
    let e_dl = format!("ix2:custom:0x{:x}", sgl::code(sgl::Fail { kind: sgl::K_DEADLINE, idx: 0, cnt: 0, gap: 1 }));
    assert_eq!((pl::classify(&e_fl(3), &roles), hf::second_res(&s2, &roles, &e_fl(3)).as_deref(), hf::aborted_by(&s2, &roles, &e_fl(3))), ("other".to_string(), Some("guard_abort"), true));
    assert_eq!((hf::second_res(&s2, &roles, &e_fl(2)), hf::aborted_by(&s2, &roles, &e_fl(2))), (None, false), "a failure at CROWDEXIT's guard (index 2) is CROWDEXIT's");
    assert_eq!((hf::second_res(&s2, &roles, "ix3:ie7").as_deref(), hf::second_res(&s2, &roles, "ix6:custom:0x179a")), (Some("guard_other"), None));
    let r1 = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
    assert!(hf::aborted_by(&s1, &r1, &e_fl(2)) && !hf::aborted_by(&s1, &r1, &e_dl) && hf::second_res(&s1, &r1, &e_fl(3)).is_none(), "rule B's own guard: floors = its abort, a late try = deadline");
    assert!(!hf::aborted_by(&s0, &roles, &e_fl(3)) && hf::second_res(&s0, &roles, &e_fl(3)).is_none() && hf::carried(&s0).is_none(), "a try that carried nothing of rule B");
    assert_eq!(hf::try_json(&hfl, &HfTry { nf: 5, dropped: 1, how: 2, why: None }), serde_json::json!({"name": "HOLDFLOOR", "n_floors": 5, "max_viol": 1, "set": 5, "ix": "second", "dropped": 1}));
    // the fixture of the LiteSVM test: written on request, and the committed one is this build's
    let fx = fixture.expect("the fixture's case ran");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip74/hf_guard_ix.txt");
    if let Ok(out) = std::env::var("HF_GUARD_IX_OUT") { std::fs::write(&out, &fx).unwrap(); eprintln!("dip74: the guard instructions written to {out}"); }
    assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), Some(fx.as_str()), "testdata/dip74/hf_guard_ix.txt is this builder's output (HF_GUARD_IX_OUT=<that file> rewrites it)");
}

/// THE LANDING of a live rule B try (a re-arm window): it carried CROWDEXIT-shaped roles + rule B's second instruction, two of its
/// floored holders sold before it executed, the guard failed it at index 3 with the floors code: res "guard_abort", guard_abort
/// {kind: floors, cnt: 2, by: holdfloor}, its own cascade verdict + small_floor {would_abort: true, mode: live} at its position; the
/// counts; a try that failed at the BUY (6042) is not rule B's
#[test]
fn dip74_hf_landing() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = rt();
    let _g = rt.enter();
    let mut c = Ctx::new(&BOOK);
    let (mint, curve, wr) = ([0x79u8; 32], [0x78u8; 32], 7_400_011u64);
    let hold = book74(&mut c.p, mint, curve);
    c.p.test_win(wr, mint, h(0xA0));
    c.p.rm.as_mut().unwrap().ids.insert(wr, 300_000_000);
    b_live(&mut c);
    c.p.wset43(wr, &mint);
    assert_eq!(hf::live_set(wr).map(|s| s.h.n), Some(5));
    let aborts0 = c.p.rg65.n.b_guard_aborts;
    // two tries as the sender registers them (each signed on the window's set): the second instruction at index 3
    let roles = pl::Roles { guard: Some(2), ata: Some(4), buy: Some(6), tip: Some(7) };
    let (sa, sb) = (c.attempt(wr, mint, 1002, roles), c.attempt(wr, mint, 1002, roles));
    for s in [&sa, &sb] { ps43_guard::sg_l_note(s); hf::note_try(s, &HfTry { nf: 5, dropped: 0, how: 2, why: None }); }
    // 0xA5 sells out and 0xA6 keeps 10% of its bag before our tries execute
    let bal = |k: u8| hold.iter().find(|x| x.0 == h(k)).unwrap().1;
    let b = c.p.d43.book.as_mut().unwrap();
    b.post(&arbx::feeds::TokBal { mint, owner: h(0xA5), acct: [0xE5; 32], amount: 0 }, 1002);
    b.post(&arbx::feeds::TokBal { mint, owner: h(0xA6), acct: [0xE6; 32], amount: bal(0xA6) / 10 }, 1002);
    // try A: the guard's floors code at index 3 (2 below, the worst holds nothing); try B: 6042 at the buy (index 6)
    let code = sgl::code(sgl::Fail { kind: sgl::K_FLOORS, idx: 2, cnt: 2, gap: 0 });
    c.fail(sa, 1002, 3, code);
    c.fail(sb, 1002, 6, 0x179a);
    c.tick(1005);
    let land = |c: &Ctx, s: &[u8; 64]| c.ev("presend_attempt_land").into_iter().find(|r| r["sig"] == bs58::encode(s).into_string().as_str()).expect("its landing record");
    let la = land(&c, &sa);
    assert_eq!((la["res"].as_str(), la["kind"].as_str(), la["err"].as_str()), (Some("guard_abort"), Some("rearm"), Some(format!("ix3:custom:0x{code:x}").as_str())), "{la}");
    assert_eq!((la["guard_abort"]["kind"].as_str(), la["guard_abort"]["cnt"].as_u64(), la["guard_abort"]["idx"].as_u64(), la["guard_abort"]["by"].as_str()), (Some("floors"), Some(2), Some(2), Some("holdfloor")), "{la}");
    assert_eq!(la["small_floor"], serde_json::json!({"n": 5, "below": 2, "would_abort": true, "mode": "live", "name": "HOLDFLOOR"}), "{la}");
    assert!(la["cascade"]["set"].as_array().is_some_and(|s| s.len() == 8), "its own cascade verdict at its position: {la}");
    let lb = land(&c, &sb);
    assert_eq!((lb["res"].as_str(), lb.get("guard_abort").is_none(), lb.get("small_floor").is_none()), (Some("6042"), true, true), "{lb}");
    assert_eq!((c.p.rg65.n.b_guard_aborts - aborts0, c.p.rg65.n.b_lands, c.p.rg65.n.b_land_abort), (1, 1, 1));
    assert!(hf::carried(&sa).is_none() && hf::carried(&sb).is_none(), "forgotten once their records are written");
    assert!(c.p.rg65_status().contains("guard aborts 1") || aborts0 > 0);
    c.apply(r#"{"small_floor": "off"}"#);
}
