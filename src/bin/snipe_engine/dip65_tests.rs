// =====================================================================================================================
// dip65 tests (owner 7 Dec 2026 ~4:10 AM PKT: "build rule a and rule b both live rule a we will do live and rule b we will log
// first few weeks"): the RUG GUARD. Spec: ~/sniper-studies/sniper-rugguard-1207/BUILD_NOTE.md (rules A, B, C) and
// ~/sniper-studies/sniper-fleetrisk-1205/out/BUILD_NOTE.md (FGN, A1).
//  * GOLDEN (this part was written on the dip63 tree 4be3ee44 BEFORE any dip65 change, and its digest measured there): the parity
//    tapes through the probe with r124's re-arm / cascade / annotation flags and a ledger control file WITHOUT any dip65 key: the
//    records, lines, chain work, shadow records and run totals. dip65 with every new key absent must give the same digest.
// =====================================================================================================================
use super::*;

/// golden_ra()'s digest and line count MEASURED on dip63 4be3ee44 (7 Dec 2026, before any dip65 change)
pub(super) const DIP63_GOLDEN_RA: &str = "471bd1ea157da45d40af6c7a99e1193c812730aff773362add03cc8bfa6cc16e";

/// r124's re-arm / cascade / annotation / whale-ledger flags (the ones the parity tapes can run without an RPC) + the control file
pub(super) fn ra_flags(ctl: &str) -> Vec<String> {
    ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3", "--presend-live-ann", "on", "--presend-live-fam-log", "--presend-live-cascade", "on",
        "--presend-live-wh-loss", "2:0.207", "--presend-live-wh-loss-mode", "sum", "--presend-live-ledger-control", ctl].iter().map(|s| s.to_string()).collect()
}

/// a control file in the temp dir with `json` -> its path
pub(super) fn ctl_file(tag: &str, json: &str) -> String {
    let p = std::env::temp_dir().join(format!("dip65_ctl_{}_{tag}.json", std::process::id()));
    std::fs::write(&p, json).unwrap();
    p.display().to_string()
}

/// THE dip65 GOLDEN PASSES: (1) a fill every 5th try, (2) no fill (every try a 6042: more windows run to their end), both with r124's
/// re-arm / cascade / annotation flags and the control file `ctl_json`. -> (every pass's lines, tagged)
pub(super) fn golden_ra_lines(ctl_json: &str) -> Option<Vec<(u8, Vec<String>)>> {
    let mut out = Vec::new();
    for (tag, fe) in [(65u8, 5u64), (66u8, 0u64)] {
        let ctl = ctl_file(&format!("g{tag}"), ctl_json);
        let fl = ra_flags(&ctl);
        let ex: Vec<&str> = fl.iter().map(|s| s.as_str()).collect();
        let lines = dip26_tests::golden_pass(tag, &ex, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, fe);
        let _ = std::fs::remove_file(&ctl);
        // the control file's path (it holds the process id) as a placeholder: the digest is the same in every process
        out.push((tag, lines?.into_iter().map(|l| norm_wall(&l.replace(&ctl, "<ctl>"))).collect()));
    }
    Some(out)
}

/// a line without the re-arm's wall-clock figures golden_pass keeps (measured on dip63: the only fields two passes in one process differ
/// in): "deferred_ms" (anywhere) and "arm_ms_after_dump" of the records; the "armed after waiting N ms" of the REARM ARM line
pub(super) fn norm_wall(l: &str) -> String {
    fn deep(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => { o.remove("deferred_ms"); o.remove("arm_ms_after_dump"); for x in o.values_mut() { deep(x); } }
            serde_json::Value::Array(a) => { for x in a.iter_mut() { deep(x); } }
            _ => {}
        }
    }
    for p in ["R ", "F "] {
        if let Some(j) = l.strip_prefix(p) {
            if !(j.contains("deferred_ms") || j.contains("arm_ms_after_dump")) { return l.to_string(); }
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(j) else { return l.to_string() };
            deep(&mut v);
            return format!("{p}{v}");
        }
    }
    const W: &str = "armed after waiting ";
    match l.find(W) {
        Some(i) => { let rest = &l[i + W.len()..]; let n = rest.find(" ms").unwrap_or(0); format!("{}{W}<ms>{}", &l[..i], &rest[n..]) }
        None => l.to_string(),
    }
}

/// the digest of the passes' lines (golden_digest's hashing) -> (sha256, lines, re-arm arm records, re-arm fill records)
pub(super) fn ra_digest(passes: &[(u8, Vec<String>)]) -> (String, usize, usize, usize) {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    let (mut n, mut arms, mut fills) = (0usize, 0usize, 0usize);
    for (tag, lines) in passes {
        h.update([*tag]);
        for l in lines {
            h.update(l.as_bytes()); h.update(b"\n"); n += 1;
            if l.starts_with("R ") && l.contains("\"kind\":\"rearm\"") {
                if l.contains("\"ev\":\"presend_live_arm\"") { arms += 1; }
                if l.contains("\"ev\":\"presend_live_fill\"") { fills += 1; }
            }
        }
    }
    (h.finalize().iter().map(|b| format!("{b:02x}")).collect(), n, arms, fills)
}

/// the control file of the golden: r124-like keys, none of dip65's
pub(super) const CTL_R124ISH: &str = r#"{"size_rearm": 0.29, "pause_now": "off", "note": "dip65 golden: r124-like keys, no dip65 key"}"#;

/// GOLDEN: no dip65 key in the control file = dip63's records, lines, chain work, shadow records and totals byte for byte
#[test]
fn dip65_golden_absent_equals_dip63() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let Some(p) = golden_ra_lines(CTL_R124ISH) else { panic!("testdata/presend_parity.json is missing") };
    let (d, n, arms, fills) = ra_digest(&p);
    eprintln!("dip65 golden (re-arm / cascade / ann flags + control file): {n} lines, {arms} re-arm arm records, {fills} re-arm fills, sha256 {d}");
    if let Ok(dir) = std::env::var("DIP65_GOLDEN_OUT") { for (t, l) in &p { let _ = std::fs::write(format!("{dir}/golden65_{t}.txt"), l.join("\n")); } }
    assert!(n > 3_000 && arms > 0, "{n} lines, {arms} re-arm arms");
    let p2 = golden_ra_lines(CTL_R124ISH).unwrap();
    if let Ok(dir) = std::env::var("DIP65_GOLDEN_OUT") { for (t, l) in &p2 { let _ = std::fs::write(format!("{dir}/golden65_{t}_b.txt"), l.join("\n")); } }
    let (d2, ..) = ra_digest(&p2);
    assert_eq!(d, d2, "the passes are deterministic");
    assert_eq!(d, DIP63_GOLDEN_RA, "no dip65 key: the records must be dip63's ({n} lines)");
}

// ---- the keys, the HOLD, the refusals, the modes back and forth -----------------------------------------------------------------
use super::ps65_rg::ctl_parse as rg_parse;
use super::ps55_mh1::Kv;
use super::ps52_predl7::Mode;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::rugguard as rg;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
fn pct(x: f64) -> u64 { (x / 100.0 * pl::SUPPLY) as u64 }
fn w(k: u8) -> Pk { [k; 32] }
pub(super) fn tipmap_path() -> String { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/dip65/tipmap_collect.json").display().to_string() }
/// an Astralane tip account of the collector's tip map
fn astra() -> Pk { bs58::decode("astrazznxsGUhWShqgNtAdfrzP2G83DzcWVJDxwV9bF").into_vec().unwrap().try_into().unwrap() }

#[test]
fn dip65_ctl_parse() {
    let c = rg_parse(br#"{"toolmark": "log"}"#).unwrap();
    assert!(!c.any && c.a == Kv::Absent && c.b == Kv::Absent && c.errs.is_empty());
    let c = rg_parse(br#"{"rearm_fleetra": "live", "rearm_fleetra_fgn_min": 12, "rearm_fleetra_launch_fp": [[35000, 260000], [1, 2]], "small_floor": "log", "rearm_nohist": "off",
        "rearm_fleetra_mass": [[null, "helius", 10000]], "rearm_fleetra_tipmap": " /x/t.json "}"#).unwrap();
    assert!(c.any && c.errs.is_empty(), "{:?}", c.errs);
    assert_eq!((c.a, c.fgn, c.b, c.c), (Kv::Val(Mode::Live), Kv::Val(12), Kv::Val(Mode::Log), Kv::Val(Mode::Off)));
    assert_eq!(c.lfp, Kv::Val(vec![(35_000, 260_000), (1, 2)]));
    assert_eq!(c.tipmap, Kv::Val("/x/t.json".to_string()));
    assert!(matches!(&c.mass, Kv::Val(v) if v.len() == 1));
    assert_eq!(rg_parse(br#"{"rearm_fleetra_launch_fp": []}"#).unwrap().lfp, Kv::Val(vec![]), "[] = A2 off");
    // bad values: refused one by one, each with its reason
    for (b, k, why) in [(&br#"{"rearm_fleetra": "on"}"#[..], "rearm_fleetra", "off | log | live"), (br#"{"rearm_fleetra_fgn_min": 1}"#, "rearm_fleetra_fgn_min", "2..1000"),
        (br#"{"rearm_fleetra_fgn_min": 10.5}"#, "rearm_fleetra_fgn_min", "2..1000"), (br#"{"rearm_fleetra_launch_fp": [[35000]]}"#, "rearm_fleetra_launch_fp", "pairs"),
        (br#"{"rearm_fleetra_launch_fp": [[35000, 0]]}"#, "rearm_fleetra_launch_fp", "pairs"), (br#"{"rearm_fleetra_mass": [[1, "jito", null]]}"#, "rearm_fleetra_mass", "both set"),
        (br#"{"rearm_fleetra_tipmap": ""}"#, "rearm_fleetra_tipmap", "path"),
        // dip74: "live" is a value of both keys now (dip74_tests.rs); anything else is refused as before
        (br#"{"small_floor": "on"}"#, "small_floor", "off | log | live"), (br#"{"rearm_nohist": "yes"}"#, "rearm_nohist", "off | log | live")] {
        let c = rg_parse(b).unwrap();
        assert!(c.any && c.errs.len() == 1 && c.errs[0].0 == k && c.errs[0].1.contains(why), "{}: {:?}", String::from_utf8_lossy(b), c.errs);
    }
    assert!(rg_parse(b"[1]").is_err() && rg_parse(b"{").is_err());
    assert_eq!(rg_parse(br#"{"rearm_fleetra": null}"#).unwrap().a, Kv::Absent);
}

/// the probe and the event loop around it (dip26_tests' Ctx, with transactions that carry ComputeBudget settings and a tip transfer)
struct Ctx { p: PsLive, orx: crossbeam_channel::Receiver<Out>, launches: HashMap<Pk, Launch>, recs: Vec<serde_json::Value>, lines: Vec<String> }
impl Ctx {
    fn new(extra: &[&str]) -> Ctx {
        let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
            "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.4", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"].iter().map(|s| s.to_string()).collect();
        a.extend(extra.iter().map(|s| s.to_string()));
        let cfg = Cfg::from_argv(&a, &arbx::presend::Params::default(), true, 1_000_000_000).unwrap().unwrap();
        let (p, _atx, orx) = PsLive::for_test(cfg, USER);
        let mut c = Ctx { p, orx, launches: HashMap::new(), recs: Vec::new(), lines: Vec::new() };
        c.drain();
        c
    }
    fn drain(&mut self) { for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } } let _ = self.p.take_cmds(); }
    /// one executed tx: `cu` = (CU price, CU limit), `tip` = a top-level System transfer to that account
    fn tx(&mut self, slot: u64, idx: u64, payer: Pk, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>, cu: Option<(u64, u32)>, tip: Option<(Pk, u64)>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x65;
        let mut t = arbx::tx::Tx { sig, keys: vec![payer, [0u8; 32]], cu_price_micro: cu.map(|c| c.0), cu_limit: cu.map(|c| c.1), num_signers: 1, ..Default::default() };
        if let Some((to, lam)) = tip {
            t.keys.push(to);
            let mut d = vec![2u8, 0, 0, 0]; d.extend(lam.to_le_bytes());
            t.ixs.push(arbx::tx::Ix { program: 1, accounts: vec![0, 2], data: d });
        }
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: slot * 1_000_000 + idx, t_decoded: slot * 1_000_000 + idx, executed: Some(true), tx: t, poh: None,
            raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.get(m).cloned(), &|_| false, None);
        self.drain();
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn apply(&mut self, j: &str) { self.p.rg65_apply(rg_parse(j.as_bytes()), "test"); self.drain(); }
}

/// a token on its curve (pump's constant product)
struct Tk { mint: Pk, v: u64, t: u64 }
impl Tk {
    fn new(k: u8) -> Tk { Tk { mint: [k; 32], v: 30 * S, t: 1_073_000_000_000_000 } }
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
}

/// a RUG SHAPE: created at s0 (dev buy); the dumper D buys 8% in the create slot with CU price / limit `d_cu`; holder H 7% (create
/// slot); `fleet` once-buyers of 0.5% each with CU 50,000 + an Astralane tip of 1,000,000; D dumps its 8% at s0 + 5 -> the re-arm
/// check at the first tx of slot s0 + 8 (a filler token moves the clock)
fn rug(c: &mut Ctx, k: u8, s0: u64, d_cu: (u64, u32), d_in_create_slot: bool, fleet: u8) -> Tk {
    let mut tk = Tk::new(k);
    c.launches.insert(tk.mint, snipe_build::launch_from_target(tk.mint, CREATOR));
    let (d, h) = (w(k.wrapping_add(0x40)), w(k.wrapping_add(0x80)));
    let dev = tk.buy_tok(CREATOR, pct(1.0));
    c.tx(s0, 1, CREATOR, vec![dev], vec![CreateEvent { mint: tk.mint, bonding_curve: [0; 32], user: CREATOR, creator: CREATOR }], Some((1_000_000, 300_000)), None);
    let e = tk.buy_tok(d, pct(8.0));
    c.tx(if d_in_create_slot { s0 } else { s0 + 1 }, 2, d, vec![e], vec![], Some(d_cu), None);
    let e = tk.buy_tok(h, pct(7.0));
    c.tx(s0, 3, h, vec![e], vec![], None, None);
    for i in 0..fleet {
        let f = [k, 0xF0, i, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        let e = tk.buy_tok(f, pct(0.5));
        c.tx(s0 + 1 + (i as u64 % 3), 10 + i as u64, f, vec![e], vec![], Some((50_000, 120_000 + i as u32)), Some((astra(), 1_000_000)));
    }
    let e = tk.sell_tok(d, pct(8.0));
    c.tx(s0 + 5, 7, d, vec![e], vec![], None, None);
    let mut z = Tk::new(k.wrapping_add(1));
    for s in s0 + 6..=s0 + 8 { let e = z.buy_tok([0x2F; 32], 1_000_000); c.tx(s, 900, [0x2F; 32], vec![e], vec![], None, None); }
    tk
}

/// NO dip65 KEY: nothing of it (no state, no field, no line, no status / run_end / filter-state part)
#[test]
fn dip65_absent_is_off() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    let tk = rug(&mut c, 1, 1_000, (35_000, 260_000), true, 12);
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["mint"] == b58(&tk.mint).as_str()).expect("armed");
    assert!(arm.get("fleetra").is_none() && arm.get("nohist").is_none(), "{arm}");
    assert!(!c.p.rg65.used && c.p.rg65.core.mints() == 0 && c.p.rg65.core.c.trades == 0, "nothing tracked");
    assert_eq!(c.p.rg65_status(), "");
    assert!(c.p.rg65_finish().is_none() && c.p.rg65_fs().is_none() && c.p.fs_map().get("dip65").is_none());
    assert!(!c.lines.iter().any(|l| l.contains("dip65") || l.contains("DIP65") || l.contains("REARM FLEET")), "{:?}", c.lines);
    // an unrelated key changes nothing
    c.apply(r#"{"toolmark": "log"}"#);
    assert!(!c.p.rg65.used && c.recs.iter().all(|r| r.get("dip65").is_none()));
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 1, "cascade": {"set": [{"w": "a", "sign_pct": 1.0, "land_pct": 0.0, "trig": false}]}});
    c.p.rg65_fill(&mut rec, 1, true);
    assert!(rec.get("small_floor").is_none() && rec.get("fleetra").is_none());
}

/// THE HOLD and the refusals through the control FILE (the run's first read at the start), then the modes back and forth (no restart)
#[test]
fn dip65_held_refused_and_modes_back_and_forth() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let ctl = ctl_file("held", &format!(r#"{{"rearm_fleetra": "live", "small_floor": "log", "rearm_fleetra_tipmap": "{}"}}"#, tipmap_path()));
    let mut c = Ctx::new(&["--presend-live-wh-loss", "2:0.207", "--presend-live-ledger-control", &ctl]);
    // the first read: "live" HELD at log (record + line), small_floor log, the tip map loaded
    assert_eq!((c.p.rg65.a, c.p.rg65.held, c.p.rg65.b, c.p.rg65.c), (Mode::Log, true, Mode::Log, Mode::Off));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "rearm_fleetra" && r["err"] == "held" && r["kept"] == "log" && r["dip65"] == true));
    assert!(c.lines.iter().any(|l| l.contains("\"rearm_fleetra\" is HELD (present at the first read)")), "{:?}", c.lines);
    let ch = c.ev("presend_live_ledger_mode").into_iter().find(|r| r["ok"] == true).unwrap();
    assert_eq!((ch["dip65"]["rearm_fleetra"].as_str(), ch["dip65"]["small_floor"].as_str(), ch["was"]["dip65"]["rearm_fleetra"].as_str()), (Some("log"), Some("log"), Some("off")));
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE LEDGER MODES dip65: rearm_fleetra \"off\" -> \"log\"") && l.contains("[live HELD]") && l.contains("a tip paid through a CPI is invisible")), "{:?}", c.lines);
    let tm = c.ev("rearm_fleetra_tipmap");
    assert_eq!((tm.len(), tm[0]["ok"].as_bool(), tm[0]["accounts"].as_u64(), tm[0]["families"].as_u64()), (1, Some(true), Some(300), Some(29)));
    assert!(c.lines.iter().any(|l| l.contains("DIP65 RULE A TIP MAP loaded") && l.contains("300 accounts, 29 families")));
    assert_eq!(c.p.fs_map().get("dip65").map(|j| j["rearm_fleetra"].clone()), Some(serde_json::json!("log")));
    let tp = tipmap_path();
    let with = |x: &str| format!(r#"{{{x}, "rearm_fleetra_tipmap": "{tp}"}}"#);
    // "live" again: still held; a bad value of the key does not release it
    c.apply(&with(r#""rearm_fleetra": "live", "small_floor": "log""#));
    assert_eq!((c.p.rg65.a, c.p.rg65.held), (Mode::Log, true));
    c.apply(&with(r#""rearm_fleetra": "on", "small_floor": "log""#));
    assert_eq!((c.p.rg65.a, c.p.rg65.held), (Mode::Log, true));
    assert!(c.lines.iter().any(|l| l.contains("dip65: \"rearm_fleetra\" REFUSED") && l.contains("the old value stays")));
    // "log" releases it; then "live" goes live
    c.apply(&with(r#""rearm_fleetra": "log", "small_floor": "log""#));
    assert_eq!((c.p.rg65.a, c.p.rg65.held), (Mode::Log, false));
    c.apply(&with(r#""rearm_fleetra": "live", "small_floor": "log""#));
    assert_eq!(c.p.rg65.a, Mode::Live);
    assert!(c.lines.iter().any(|l| l.contains("dip65: rearm_fleetra \"log\" -> \"live\"") && l.contains("FLEETSHIELD (rule A) LIVE") && l.contains("NOT armed")), "{:?}", c.lines);
    // refusals keep the old values: a bad small_floor, fgn_min 1, a bad nohist, a bad launch_fp (dip74: "live" is a value of both rule B's
    // and rule C's key now: dip74_tests.rs; here rule B's "live" is refused for another reason: this run has no cascade sets)
    let n0 = c.p.rg65.ctl_errors;
    c.apply(&with(r#""rearm_fleetra": "live", "small_floor": "on", "rearm_fleetra_fgn_min": 1, "rearm_nohist": "yes", "rearm_fleetra_launch_fp": "35000/260000""#));
    assert_eq!((c.p.rg65.a, c.p.rg65.b, c.p.rg65.c, c.p.rg65.p.fgn_min, c.p.rg65.p.launch_fp.clone(), c.p.rg65.ctl_errors), (Mode::Live, Mode::Log, Mode::Off, 10, vec![(35_000, 260_000)], n0 + 4));
    assert!(c.lines.iter().any(|l| l.contains("\"small_floor\" REFUSED") && l.contains("off | log | live")), "{:?}", c.lines);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "rearm_nohist" && r["err"].as_str().unwrap().contains("off | log | live")));
    c.apply(&with(r#""rearm_fleetra": "live", "small_floor": "live""#));
    assert_eq!((c.p.rg65.b, c.p.rg65.b_want, c.p.rg65.ctl_errors), (Mode::Log, false, n0 + 5), "rule B live without --presend-live-cascade on: refused, stays log");
    assert!(c.lines.iter().any(|l| l.contains("\"small_floor\" REFUSED") && l.contains("--presend-live-cascade on")), "{:?}", c.lines);
    // the numbers: fgn_min 12, A2 off, back
    c.apply(&with(r#""rearm_fleetra": "live", "small_floor": "log", "rearm_fleetra_fgn_min": 12, "rearm_fleetra_launch_fp": []"#));
    assert_eq!((c.p.rg65.p.fgn_min, c.p.rg65.p.launch_fp.len()), (12, 0));
    c.apply(&with(r#""rearm_fleetra": "live", "small_floor": "log""#));
    assert_eq!((c.p.rg65.p.fgn_min, c.p.rg65.p.launch_fp.clone()), (10, vec![(35_000, 260_000)]));
    // the state follows the mode: tracked while on; off drops it; log again tracks from now (no restart)
    let _ = rug(&mut c, 0x11, 2_000, (35_000, 260_000), true, 3);
    assert!(c.p.rg65.core.mints() == 1 && c.p.rg65.core.c.tracked_trades > 0, "{} {}", c.p.rg65.core.mints(), c.p.rg65.core.c.tracked_trades);
    c.apply(&with(r#""rearm_fleetra": "off", "small_floor": "log""#));
    assert_eq!((c.p.rg65.a, c.p.rg65.core.mints(), c.p.rg65.core.wallets()), (Mode::Off, 0, 0));
    let _ = rug(&mut c, 0x21, 3_000, (35_000, 260_000), true, 3);
    assert_eq!(c.p.rg65.core.mints(), 0, "off: nothing tracked");
    c.apply(&with(r#""rearm_fleetra": "log", "small_floor": "off", "rearm_nohist": "log""#));
    assert_eq!((c.p.rg65.a, c.p.rg65.b, c.p.rg65.c), (Mode::Log, Mode::Off, Mode::Log));
    let _ = rug(&mut c, 0x31, 4_000, (35_000, 260_000), true, 3);
    assert_eq!(c.p.rg65.core.mints(), 1, "tracked again from now (the filler tokens of these tests have no create: never tracked)");
    // every key out: rule A off, B off, C off (the status / run_end parts stay: a key was used)
    c.apply("{}");
    assert_eq!((c.p.rg65.a, c.p.rg65.b, c.p.rg65.c, c.p.rg65.core.mints()), (Mode::Off, Mode::Off, Mode::Off, 0));
    assert!(c.p.rg65_status().contains("DIP65 FLEETSHIELD OFF") && c.p.rg65_finish().is_some());
    let _ = std::fs::remove_file(&ctl);
}

/// RULE A in LOG then LIVE on the rug shape: A1 + A2 (both), A2 alone, neither; a mint created before the rule was on; skip records
#[test]
fn dip65_rule_a_log_then_live() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    let tp = tipmap_path();
    // a token created while the rule is off: not covered later
    let mut old = Tk::new(0x70);
    c.launches.insert(old.mint, snipe_build::launch_from_target(old.mint, CREATOR));
    let dev = old.buy_tok(CREATOR, pct(1.0));
    c.tx(900, 1, CREATOR, vec![dev], vec![CreateEvent { mint: old.mint, bonding_curve: [0; 32], user: CREATOR, creator: CREATOR }], None, None);
    c.apply(&format!(r#"{{"rearm_fleetra": "log", "rearm_nohist": "log", "rearm_fleetra_tipmap": "{tp}"}}"#));
    assert_eq!(c.p.rg65.a, Mode::Log);
    // LOG: 10 fleet wallets + the launch-wallet dumper: armed, the verdict on the arm record (both legs), a would-skip line
    let t1 = rug(&mut c, 1, 1_000, (35_000, 260_000), true, 10);
    let arm = c.ev("presend_live_arm").into_iter().find(|r| r["mint"] == b58(&t1.mint).as_str()).expect("armed in log");
    let f = &arm["fleetra"];
    assert_eq!((f["fgn"].as_u64(), f["a1"].as_bool(), f["a2"].as_bool(), f["dumper_launch"].as_bool(), f["would_skip"].as_bool(), f["mode"].as_str(), f["cov"].as_bool()),
        (Some(10), Some(true), Some(true), Some(true), Some(true), Some("log"), Some(true)), "{arm}");
    assert_eq!(f["key"], serde_json::json!([50000, "astralane", 1000000]));
    assert!((f["fgp"].as_f64().unwrap() - 5.0).abs() < 1e-6, "{f}");
    assert_eq!(arm["nohist"], serde_json::json!({"would_skip": null, "name": "FRESHWHALE"}), "no r5 in this run: null");
    let id1 = arm["w"].as_u64().unwrap();
    assert!(c.lines.iter().any(|l| l.contains(&format!("PRESEND LIVE REARM FLEET WOULD SKIP (FLEETSHIELD, log) w{id1} {}", b58(&t1.mint))) && l.contains("A1 fleet + A2 launch wallet") && l.contains("armed as usual")), "{:?}", c.lines);
    assert_eq!((c.p.rg65.n.arms, c.p.rg65.n.would, c.p.rg65.n.skipped), (1, [0, 0, 1], [0, 0, 0]));
    // its fill would carry the arm's verdict (the window's map)
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": id1, "kind": "rearm"});
    c.p.rg65_fill(&mut rec, id1, true);
    assert_eq!(rec["fleetra"], *f);
    // LIVE: the same shape -> NOT armed, the skip record + its line; A3 knows last arm's group (the same fleet keys are new wallets here)
    c.apply(&format!(r#"{{"rearm_fleetra": "live", "rearm_nohist": "log", "rearm_fleetra_tipmap": "{tp}"}}"#));
    assert_eq!(c.p.rg65.a, Mode::Live);
    let n_arm = c.ev("presend_live_arm").len();
    let t2 = rug(&mut c, 2, 2_000, (35_000, 260_000), true, 11);
    assert_eq!(c.ev("presend_live_arm").len(), n_arm, "no window");
    assert!(c.p.armed.get(&t2.mint).is_none());
    let sk = c.ev("presend_live_skip").into_iter().find(|r| r["why"] == "rearm_fleet_fp").expect("the live skip");
    assert_eq!((sk["kind"].as_str(), sk["mint"].as_str(), sk["fleetra"]["fgn"].as_u64(), sk["fleetra"]["mode"].as_str(), sk["fleetra"]["would_skip"].as_bool(), sk["arm_slot"].as_u64()),
        (Some("rearm"), Some(b58(&t2.mint).as_str()), Some(11), Some("live"), Some(true), Some(2_008)), "{sk}");
    assert!(sk["holders"].as_array().is_some_and(|h| h.len() == 1) && sk["dump"]["seller"].as_str() == Some(b58(&w(0x42)).as_str()));
    assert_eq!(c.lines.iter().filter(|l| l.contains("PRESEND LIVE REARM FLEET SKIP (FLEETSHIELD, live)") && l.contains(&b58(&t2.mint)) && l.contains("no window")).count(), 1, "{:?}", c.lines);
    // A2 alone (3 fleet wallets): skipped live, leg a2
    let t3 = rug(&mut c, 3, 3_000, (35_000, 260_000), true, 3);
    let sk3 = c.ev("presend_live_skip").into_iter().find(|r| r["why"] == "rearm_fleet_fp" && r["mint"] == b58(&t3.mint).as_str()).expect("A2 skip");
    assert_eq!((sk3["fleetra"]["a1"].as_bool(), sk3["fleetra"]["a2"].as_bool(), sk3["fleetra"]["fgn"].as_u64()), (Some(false), Some(true), Some(3)));
    // neither: another CU limit + 9 fleet wallets / another CU price, no fleet -> armed live as usual, its verdict on the record (a first
    // buy after the create slot: rugguard::tests::rugguard_a2_launch_wallet; here such an 8% buy would be a T2 trigger)
    for (k, cu, cs, fl) in [(4u8, (35_000u64, 250_000u32), true, 9u8), (5, (1_000, 260_000), true, 0)] {
        let tk = rug(&mut c, k, 1_000 * k as u64, cu, cs, fl);
        let a = c.ev("presend_live_arm").into_iter().find(|r| r["mint"] == b58(&tk.mint).as_str()).unwrap_or_else(|| panic!("token {k} armed"));
        assert_eq!((a["fleetra"]["would_skip"].as_bool(), a["fleetra"]["mode"].as_str(), a["fleetra"]["fgn"].as_u64()), (Some(false), Some("live"), Some(fl as u64)), "{a}");
    }
    assert_eq!((c.p.rg65.n.arms, c.p.rg65.n.skipped), (5, [0, 1, 1]));
    // the token created before the rule was on: a dump on it -> armed, "cov": false (never skipped)
    let (d, h) = (w(0x71), w(0x72));
    let e = old.buy_tok(d, pct(8.0)); c.tx(901, 2, d, vec![e], vec![], Some((35_000, 260_000)), None);
    let e = old.buy_tok(h, pct(7.0)); c.tx(901, 3, h, vec![e], vec![], None, None);
    let e = old.sell_tok(d, pct(8.0)); c.tx(10_000, 2, d, vec![e], vec![], None, None);
    let mut z = Tk::new(0x7F);
    for s in 10_001..=10_003 { let e = z.buy_tok([0x2F; 32], 1_000_000); c.tx(s, 900, [0x2F; 32], vec![e], vec![], None, None); }
    // (age 9100 slots: a skip "rearm_age" at the dump; its record carries the verdict: not covered)
    let sk0 = c.ev("presend_live_skip").into_iter().find(|r| r["mint"] == b58(&old.mint).as_str()).expect("old token's skip");
    assert_eq!((sk0["why"].as_str(), sk0["fleetra"]["cov"].as_bool(), sk0["fleetra"]["would_skip"].as_bool()), (Some("rearm_age"), Some(false), Some(false)), "{sk0}");
    // every re-arm skip record carries the verdict
    assert!(c.ev("presend_live_skip").iter().filter(|r| r["kind"] == "rearm").all(|r| r.get("fleetra").is_some()));
    // status / run_end / the filter state
    let st = c.p.rg65_status();
    assert!(st.contains("DIP65 FLEETSHIELD LIVE") && st.contains("skipped live A1 0 A2 1 both 1") && st.contains("tip map 300 accounts / 29 families"), "{st}");
    let fin = c.p.rg65_finish().unwrap();
    assert_eq!((fin["rearm_fleetra"].as_str(), fin["a"]["arms"].as_u64(), fin["a"]["skipped"]["both"].as_u64(), fin["c"]["arms"].as_u64()), (Some("live"), Some(5), Some(1), Some(3)));
    assert_eq!(c.p.fs_map().get("dip65").map(|j| j["rearm_fleetra"].clone()), Some(serde_json::json!("live")));
}

/// RULE B on fill / landing records (the cascade verdict the engine wrote: T2 and re-arm only; never another kind), RULE C from r5
#[test]
fn dip65_rule_b_and_c_records() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    c.apply(r#"{"small_floor": "log", "rearm_nohist": "log"}"#);
    assert_eq!((c.p.rg65.a, c.p.rg65.b, c.p.rg65.c), (Mode::Off, Mode::Log, Mode::Log));
    let set = serde_json::json!([{"w": "a", "sign_pct": 6.5, "land_pct": 0.0, "trig": false}, {"w": "b", "sign_pct": 2.9, "land_pct": 0.0, "trig": true},
        {"w": "c", "sign_pct": 1.84, "land_pct": 0.0, "trig": false}, {"w": "d", "sign_pct": 1.67, "land_pct": 1.67, "trig": false}, {"w": "e", "sign_pct": 1.6, "land_pct": 0.0, "trig": false}]);
    for (kind, want) in [(None, true), (Some("rearm"), true), (Some("predl7"), false), (Some("bt1"), false), (Some("wide6"), false)] {
        let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 3, "cascade": {"set": set.clone()}});
        if let Some(k) = kind { rec["kind"] = k.into(); }
        c.p.rg65_fill(&mut rec, 3, kind == Some("rearm"));
        assert_eq!(rec.get("small_floor").is_some(), want, "{kind:?}");
        if want { assert_eq!(rec["small_floor"], serde_json::json!({"n": 3, "below": 2, "would_abort": true, "mode": "log", "name": "HOLDFLOOR"})); }
        assert!(rec.get("fleetra").is_none(), "rule A off");
    }
    // a fill without a cascade verdict: nothing; an empty set: n 0
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 4});
    c.p.rg65_fill(&mut rec, 4, false);
    assert!(rec.get("small_floor").is_none());
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 4, "cascade": {"set": []}});
    c.p.rg65_fill(&mut rec, 4, false);
    assert_eq!(rec["small_floor"]["would_abort"], false);
    // a failed try's landing with its own verdict
    let mut land = serde_json::json!({"ev": "presend_attempt_land", "w": 5, "res": "ata_exists", "kind": "rearm", "cascade": {"set": [{"w": "x", "sign_pct": 1.0, "land_pct": 0.5, "trig": false}]}});
    c.p.rg65_land(&mut land);
    assert_eq!(land["small_floor"], serde_json::json!({"n": 1, "below": 1, "would_abort": false, "mode": "log", "name": "HOLDFLOOR"}));
    assert_eq!((c.p.rg65.n.b_fills, c.p.rg65.n.b_abort, c.p.rg65.n.b_lands), (3, 2, 1));
    // C: the arm record's r5
    for (r5, want) in [(serde_json::json!({"wh_dumps": 0}), serde_json::json!(true)), (serde_json::json!({"wh_dumps": 4}), serde_json::json!(false)), (serde_json::Value::Null, serde_json::Value::Null)] {
        let mut r = serde_json::json!({"ev": "presend_live_arm", "kind": "rearm", "w": 9});
        if !r5.is_null() { r["r5"] = r5; }
        c.p.rg65_arm_rec(&mut r, 9, None);
        assert_eq!(r["nohist"], serde_json::json!({"would_skip": want, "name": "FRESHWHALE"}));
        assert!(r.get("fleetra").is_none());
    }
    assert_eq!((c.p.rg65.n.c_arms, c.p.rg65.n.c_would, c.p.rg65.n.c_none), (3, 1, 1));
    // B off: nothing
    c.apply(r#"{"small_floor": "off", "rearm_nohist": "log"}"#);
    let mut rec = serde_json::json!({"ev": "presend_live_fill", "w": 3, "cascade": {"set": set}});
    c.p.rg65_fill(&mut rec, 3, false);
    assert!(rec.get("small_floor").is_none());
}

/// GOLDEN, keys ON in log: rule A / B / C annotate only. With their fields, records and lines taken out, the passes are dip63's byte for
/// byte (no decision changed)
#[test]
fn dip65_golden_log_changes_no_decision() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    let ctl = format!(r#"{{"size_rearm": 0.29, "pause_now": "off", "note": "dip65 golden: r124-like keys, no dip65 key", "rearm_fleetra": "log", "small_floor": "log", "rearm_nohist": "log", "rearm_fleetra_tipmap": "{}"}}"#, tipmap_path());
    let p = golden_ra_lines(&ctl).expect("testdata/presend_parity.json");
    let (mut fra, mut sf, mut nh) = (0usize, 0usize, 0usize);
    let strip = |lines: &Vec<String>, fra: &mut usize, sf: &mut usize, nh: &mut usize| -> Vec<String> {
        let mut out = Vec::new();
        for l in lines {
            // the fields are cut out of the TEXT (a parse + print of the record would move float digits: serde_json's parse is not
            // round-trip exact)
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                if v["ev"] == "rearm_fleetra_tipmap" || (v["ev"] == "presend_live_ledger_mode" && v.get("dip65").is_some()) { continue; }
                let mut t = j.to_string();
                for (k, n) in [("fleetra", &mut *fra), ("small_floor", &mut *sf), ("nohist", &mut *nh)] { if let Some(x) = cut_key(&t, k) { t = x; *n += 1; } }
                out.push(format!("R {t}"));
            } else if let Some(j) = l.strip_prefix("F ") {
                out.push(format!("F {}", cut_key(j, "dip65").unwrap_or_else(|| j.to_string())));
            } else if l.starts_with("L ") && (l.contains("dip65") || l.contains("DIP65") || l.contains("PRESEND LIVE REARM FLEET")) {
                continue;
            } else { out.push(l.clone()); }
        }
        out
    };
    let ps: Vec<(u8, Vec<String>)> = p.iter().map(|(t, l)| (*t, strip(l, &mut fra, &mut sf, &mut nh))).collect();
    if let Ok(dir) = std::env::var("DIP65_GOLDEN_OUT") { for (t, l) in &ps { let _ = std::fs::write(format!("{dir}/golden65log_{t}.txt"), l.join("\n")); } }
    let (d, n, arms, fills) = ra_digest(&ps);
    eprintln!("dip65 golden, keys in log: {n} lines after the strip, {arms} re-arm arms, {fills} re-arm fills | fleetra on {fra} records, small_floor on {sf}, nohist on {nh}");
    assert!(fra >= arms && nh == arms && arms > 0, "every re-arm arm record carries fleetra and nohist: {fra} / {nh} of {arms}");
    assert_eq!(d, DIP63_GOLDEN_RA, "rule A / B / C in log must not change a decision");
}

/// a compact JSON object's TOP-LEVEL key and its value cut out of the text (the comma before or after it too); None: not there
pub(super) fn cut_key(j: &str, key: &str) -> Option<String> {
    let b = j.as_bytes();
    let pat = format!("\"{key}\":");
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if esc { esc = false; } else if c == b'\\' { esc = true; } else if c == b'"' { in_str = false; }
            i += 1; continue;
        }
        if c == b'"' && depth == 1 && j[i..].starts_with(&pat) && (b[i - 1] == b'{' || b[i - 1] == b',') {
            // the value's end: back at depth 1 on a ',' or the closing '}'
            let (mut d, mut s2, mut e2) = (0i32, false, false);
            let mut k = i + pat.len();
            while k < b.len() {
                let x = b[k];
                if s2 { if e2 { e2 = false; } else if x == b'\\' { e2 = true; } else if x == b'"' { s2 = false; } k += 1; continue; }
                match x { b'"' => s2 = true, b'{' | b'[' => d += 1, b'}' | b']' => { if d == 0 { break; } d -= 1; } b',' if d == 0 => break, _ => {} }
                k += 1;
            }
            let (from, to) = if b[i - 1] == b',' { (i - 1, k) } else if k < b.len() && b[k] == b',' { (i, k + 1) } else { (i, k) };
            return Some(format!("{}{}", &j[..from], &j[to..]));
        }
        match c { b'"' => in_str = true, b'{' | b'[' => depth += 1, b'}' | b']' => depth -= 1, _ => {} }
        i += 1;
    }
    None
}

#[test]
fn dip65_cut_key() {
    let j = r#"{"a":1,"fleetra":{"key":[50000,"astralane",1000000],"s":"x,}"},"z":{"fleetra":2}}"#;
    assert_eq!(cut_key(j, "fleetra").as_deref(), Some(r#"{"a":1,"z":{"fleetra":2}}"#));
    assert_eq!(cut_key(r#"{"fleetra":{"b":[1]},"c":3}"#, "fleetra").as_deref(), Some(r#"{"c":3}"#));
    assert_eq!(cut_key(r#"{"c":3,"nohist":{"would_skip":null}}"#, "nohist").as_deref(), Some(r#"{"c":3}"#));
    assert_eq!(cut_key(r#"{"c":"\"fleetra\":1"}"#, "fleetra"), None);
    assert_eq!(cut_key(r#"{"only":1}"#, "x"), None);
}

/// THE PER-TRADE COST of rule A's state on the engine's own path (rg65_exec: the tx's fingerprint once per tx with a first buy, the
/// per-mint / per-wallet update): MEASURED here on synthetic txs (1 trade each; new wallets = the first-buy path, then repeat wallets),
/// printed for BUILD.md. The bound is loose (a shared CI host): < 2 us per trade
#[test]
fn dip65_cost_per_trade() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&[]);
    c.apply(&format!(r#"{{"rearm_fleetra": "log", "rearm_fleetra_tipmap": "{}"}}"#, tipmap_path()));
    let mints: Vec<Pk> = (0..200u32).map(|i| { let mut k = [0x33u8; 32]; k[..4].copy_from_slice(&i.to_le_bytes()); k }).collect();
    let mk = |slot: u64, mint: Pk, user: Pk, buy: bool, tip: bool| {
        let mut t = arbx::tx::Tx { keys: vec![user, [0u8; 32], astra(), [0x44u8; 32]], cu_price_micro: Some(50_000), cu_limit: Some(200_000), num_signers: 1, ..Default::default() };
        let mut d = vec![2u8, 0, 0, 0]; d.extend(1_000_000u64.to_le_bytes());
        if tip { t.ixs.push(arbx::tx::Ix { program: 1, accounts: vec![0, 2], data: d.clone() }); }
        t.ixs.push(arbx::tx::Ix { program: 1, accounts: vec![0, 3], data: d });
        let x = arbx::feeds::ExecInfo { index: 1, fee: 5_000, ok: true, trades: vec![TradeEvent { mint, sol: 1, tok: 1_000_000, buy, user, vsol: 30 * S, vtok: 1, fbps: 95, cbps: 30 }], creates: vec![], mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: 0, t_decoded: 0, executed: Some(true), tx: t, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
        (a, x)
    };
    for (i, m) in mints.iter().enumerate() { c.p.rg65.core.create(*m, 100 + i as u64, CREATOR); }
    // 100,000 txs: 200 mints x 250 new wallets (first buys), then the same wallets again (sells)
    let mut txs = Vec::new();
    for round in 0..2 { for u in 0..250u32 { for m in &mints { let mut k = [0x77u8; 32]; k[..4].copy_from_slice(&u.to_le_bytes()); k[4] = m[0]; k[5] = m[1]; txs.push(mk(500, *m, k, round == 0, u % 2 == 0)); } } }
    let t0 = Instant::now();
    for (a, x) in &txs { c.p.rg65_exec(a, x); }
    let ns = t0.elapsed().as_nanos() as f64 / txs.len() as f64;
    let (nf, nr) = (txs.len() / 2, txs.len() / 2);
    eprintln!("dip65 rule A cost: {:.0} ns per trade over {} txs ({nf} first buys incl. the tx's fingerprint, {nr} repeat wallets) | {} mints, {} wallets | sizes: Wal {} B, (key + Wal) {} B per wallet entry before the map's overhead",
        ns, txs.len(), c.p.rg65.core.mints(), c.p.rg65.core.wallets(), std::mem::size_of::<rg::Wal>(), std::mem::size_of::<(Pk, rg::Wal)>());
    assert_eq!(c.p.rg65.core.wallets(), 50_000);
    assert!(ns < 2_000.0, "{ns} ns per trade");
    // and off: one branch
    c.apply(r#"{"rearm_fleetra": "off"}"#);
    let t0 = Instant::now();
    for (a, x) in &txs { c.p.rg65_exec(a, x); }
    eprintln!("dip65 rule A off: {:.1} ns per trade", t0.elapsed().as_nanos() as f64 / txs.len() as f64);
}
