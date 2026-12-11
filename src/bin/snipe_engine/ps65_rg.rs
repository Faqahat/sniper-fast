// =====================================================================================================================
// dip65 RUG GUARD (owner 7 Dec 2026 ~4:10 AM PKT: "build rule a and rule b both live rule a we will do live and rule b we will log first
// few weeks"). The pure rule code is src/rugguard.rs (the parity replay src/bin/rugguard_replay.rs runs the same code). Spec:
// ~/sniper-studies/sniper-rugguard-1207/BUILD_NOTE.md, ~/sniper-studies/sniper-fleetrisk-1205/out/BUILD_NOTE.md.
//
// HOT KEYS of the ledger control file (--presend-live-ledger-control; its own reader, every ~10 s on the file's mtime). NO dip65 KEY IN
// THE FILE = dip63: nothing of it runs (no state, no record, no line, no filter-state part). Absent key = its default. A bad value: the
// old value stays + presend_live_ledger_mode {ok: false, key, err, dip65: true} + "PRESEND LIVE LEDGER MODES dip65: "<key>" REFUSED
// (<why>): the old value stays". A change: presend_live_ledger_mode {ok: true, dip65: {..new}, was: {dip65: {..old}}} + one line
// "PRESEND LIVE LEDGER MODES dip65: <key> <old> -> <new>, ... (<path>) | <meaning>".
//   "rearm_fleetra": "off" | "log" | "live"       RULE A, re-arm arms only (T2 untouched). absent = off.
//        log:  the state is kept (every followed mint from its create, bounded) and every re-arm arm / skip record gets
//              "fleetra" {fgn, fgp, key, dumper_launch, known_n, would_skip, mode, a1, a2, cov}; a would-skip arm gets a line.
//        live: log + a re-arm window whose verdict says skip (A1 or A2) is NOT armed: presend_live_skip {kind: rearm, why:
//              "rearm_fleet_fp", fleetra} + the line "PRESEND LIVE REARM FLEET SKIP"; no try is sent for that window.
//        A "live" in the file at the run's FIRST read is HELD at log until the key reads something else (write "log", then "live").
//   "rearm_fleetra_fgn_min": N                     A1's line (2..1000); absent 10
//   "rearm_fleetra_launch_fp": [[cu_price, cu_limit], ...]   A2's launch templates (0..16 pairs; [] = A2 off); absent [[35000, 260000]]
//   "rearm_fleetra_mass": [[cu|null, family|null, lamports|null], ...]   the mass fingerprints (0..64); absent = the tested five
//   "rearm_fleetra_tipmap": FILE                   the collector's tip map {account: family}; absent /root/dip/tipmap_collect.json.
//        Read when rule A is on (on the path / the file's mtime, a stat every 10 s); a bad file keeps the old one; none loaded = A1
//        NOT judged (fgn null, "a1_unjudged": "no_tipmap"), A2 still judged. Records rearm_fleetra_tipmap {ok, path, accounts, families, err}.
//   "small_floor": "off" | "log" | "live"          RULE B: T2 / re-arm fill records and presend_attempt_land records with a cascade
//        verdict get small_floor {n, below, would_abort, mode}.
//        live (dip74): log + the check ON CHAIN in the RE-ARM tries (our snipe-guard, no program change: ps74_hf.rs); T2 tries keep the
//              log verdict only. HELD at the run's first read; verified by simulation before it goes live (until then the tries are
//              unchanged); refused without --presend-live-cascade on and with --presend-live-guard set.
//   "rearm_nohist": "off" | "log" | "live"         RULE C: re-arm arm records get nohist {would_skip} (r5.wh_dumps == 0).
//        live (dip74): log + a re-arm window whose arm verdict nohist.would_skip is true is NOT armed: presend_live_skip {kind: rearm,
//              why: "rearm_nohist", nohist} + the line "PRESEND LIVE REARM FRESHWHALE SKIP"; no try is sent for that window (exactly
//              rule A's live path; decided after rule A). No r5 value (would_skip null) = armed. HELD at the run's first read.
//   dip74: "rearm_nohist" / "small_floor" absent, "off" or "log" = dip73 byte for byte (records, lines, status, run_end, tries).
// THE TIP A CPI PAYS: the engine reads a buy's tip from its TOP-LEVEL System transfers only; a tip paid through a program CPI is
// invisible before execution (that buy's fingerprint has no tip). Said in the change line; never guessed.
// A mint created before rule A was on (or while it was off) has no state: its verdict is "cov": false (never a skip).
// =====================================================================================================================
use super::*;
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use super::ps68_cx::LiveSt;
use super::ps74_hf as hf;
use arbx::rugguard as rg;

pub const K_A: &str = "rearm_fleetra";
pub const K_FGN: &str = "rearm_fleetra_fgn_min";
pub const K_LFP: &str = "rearm_fleetra_launch_fp";
pub const K_MASS: &str = "rearm_fleetra_mass";
pub const K_TIPMAP: &str = "rearm_fleetra_tipmap";
pub const K_B: &str = "small_floor";
pub const K_C: &str = "rearm_nohist";
pub const KEYS: [&str; 7] = [K_A, K_FGN, K_LFP, K_MASS, K_TIPMAP, K_B, K_C];
pub const TIPMAP_DEF: &str = "/root/dip/tipmap_collect.json";
/// the live skip's reason
pub const WHY_A: &str = "rearm_fleet_fp";
/// dip74: rule C's live skip's reason
pub const WHY_C: &str = "rearm_nohist";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
/// arm verdicts kept for the windows' fills
const WV_MAX: usize = 8_192;

/// the control file's dip65 keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub a: Kv<Mode>, pub fgn: Kv<u32>, pub lfp: Kv<Vec<(u64, u32)>>, pub mass: Kv<Vec<rg::Key>>, pub tipmap: Kv<String>, pub b: Kv<Mode>, pub c: Kv<Mode>,
    pub errs: Vec<(&'static str, String)>, pub any: bool,
}
type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn get<'a>(o: O<'a>, k: &str) -> Option<&'a serde_json::Value> { o.get(k).filter(|x| !x.is_null()) }
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, f: impl Fn(&serde_json::Value) -> Result<T, String>) -> Kv<T> {
    match get(o, k) { None => Kv::Absent, Some(x) => match f(x) { Ok(v) => Kv::Val(v), Err(want) => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } } }
}
fn lfp_of(x: &serde_json::Value) -> Result<Vec<(u64, u32)>, String> {
    const W: &str = "a list of 0..16 [cu_price, cu_limit] pairs, cu_limit 1..1400000";
    let a = x.as_array().filter(|a| a.len() <= 16).ok_or(W)?;
    a.iter().map(|p| {
        let p = p.as_array().filter(|p| p.len() == 2).ok_or(W)?;
        let (cp, cl) = (p[0].as_u64().ok_or(W)?, p[1].as_u64().filter(|l| (1..=1_400_000).contains(l)).ok_or(W)?);
        Ok((cp, cl as u32))
    }).collect()
}
fn mass_of(x: &serde_json::Value) -> Result<Vec<rg::Key>, String> {
    const W: &str = "a list of 0..64 [cu_price | null, family | null, lamports | null], family and lamports both set or both null";
    let a = x.as_array().filter(|a| a.len() <= 64).ok_or(W)?;
    a.iter().map(|k| rg::Key::of_json(k).ok_or_else(|| W.to_string())).collect()
}

/// dip68 (owner: "new clever names"): the new key names, each an alias of its old key (the old names stay accepted). Both given and different:
/// the new one wins, the old one is refused aloud
pub const ALIASES: [(&str, &str); 7] = [("fleetshield", K_A), ("fleetshield_fgn_min", K_FGN), ("fleetshield_launch_fp", K_LFP), ("fleetshield_mass", K_MASS), ("fleetshield_tipmap", K_TIPMAP),
    ("holdfloor", K_B), ("freshwhale", K_C)];
/// the display names (lines, records' "name", the monitor)
pub const NAME_A: &str = "FLEETSHIELD";
pub const NAME_B: &str = "HOLDFLOOR";
pub const NAME_C: &str = "FRESHWHALE";
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let mut v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let mut e = Vec::new();
    if let Some(o) = v.as_object_mut() {
        for (new, old) in ALIASES {
            let Some(x) = o.get(new).filter(|x| !x.is_null()).cloned() else { continue };
            if o.get(old).is_some_and(|y| !y.is_null() && *y != x) { e.push((old, format!("\"{old}\": ignored: \"{new}\" (its new name) is given too and wins"))); }
            o.insert(old.to_string(), x);
        }
    }
    let o = v.as_object().ok_or("not an object")?;
    let a = kv(o, K_A, &mut e, |x| x.as_str().and_then(Mode::parse).ok_or_else(|| "off | log | live".to_string()));
    let fgn = kv(o, K_FGN, &mut e, |x| x.as_u64().filter(|n| (2..=1000).contains(n)).map(|n| n as u32).ok_or_else(|| "an integer 2..1000".to_string()));
    let lfp = kv(o, K_LFP, &mut e, lfp_of);
    let mass = kv(o, K_MASS, &mut e, mass_of);
    let tipmap = kv(o, K_TIPMAP, &mut e, |x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a file path".to_string()));
    // dip74: "live" is a value of both (rule B on chain in the re-arm tries, rule C a live re-arm skip)
    let b = kv(o, K_B, &mut e, |x| x.as_str().and_then(Mode::parse).ok_or_else(|| "off | log | live".to_string()));
    let c = kv(o, K_C, &mut e, |x| x.as_str().and_then(Mode::parse).ok_or_else(|| "off | log | live".to_string()));
    let any = KEYS.iter().any(|k| get(o, k).is_some());
    Ok(Ctl { a, fgn, lfp, mass, tipmap, b, c, errs: e, any })
}

/// the counters (status line, run_end)
#[derive(Clone, Debug, Default)]
pub struct Cnt65 {
    /// rule A: re-arm arm decisions judged; would-skip by leg (only A1, only A2, both); skipped live (the same split); not covered; A1 not
    /// judged (no tip map); skip records annotated
    pub arms: u64, pub would: [u64; 3], pub skipped: [u64; 3], pub uncov: u64, pub unjudged: u64, pub skip_recs: u64,
    /// rule B: fills / landings with a cascade verdict, their would_abort
    pub b_fills: u64, pub b_abort: u64, pub b_lands: u64, pub b_land_abort: u64,
    /// rule C: arm records, would_skip, without r5
    pub c_arms: u64, pub c_would: u64, pub c_none: u64,
    /// dip74: rule C's live skips; rule B live: guard checks started, landed tries its floors aborted
    pub c_skipped: u64, pub b_verifies: u64, pub b_guard_aborts: u64,
}
fn leg(v: &rg::Verdict) -> usize { if v.a1 && v.a2 { 2 } else if v.a2 { 1 } else { 0 } }

/// the rug guard's state (PsLive's; nothing happens while no dip65 key was ever in the control file)
pub struct Rg65 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub held: bool,
    pub a: Mode, pub b: Mode, pub c: Mode,
    pub p: rg::Params, pub tipmap: String,
    pub tips: Option<rg::TipMap>, tip_at: Option<(String, Option<std::time::SystemTime>)>, tip_stat: Option<Instant>, pub tip_err: Option<String>, pub tip_loads: u64, pub tip_errs: u64,
    pub core: rg::Core, pub since: Option<u64>, swept: u64,
    pub wv: FxHashMap<u64, serde_json::Value>, wq: VecDeque<u64>,
    pub n: Cnt65,
    pub ctl_changes: u64, pub ctl_errors: u64,
    /// dip74: rule C's HOLD; rule B's HOLD; rule B live WANTED (the key, not held, not refused; `b` is Live only once the guard check
    /// passed, Log until then); where live stands; (--presend-live-cascade on, --presend-live-guard set); a "live" of rule B / C was read
    pub held_c: bool, pub held_b: bool, pub b_want: bool, pub b_live: LiveSt, pub env: (bool, bool), pub u74: bool,
    /// rule B live: a guard check is due; its answer; the (program, allowlist) it checked; the windows with a live set
    pub b_due: bool, pub b_vres: Arc<Mutex<Option<std::result::Result<String, String>>>>, pub b_ver: Option<(Pk, Option<Pk>)>, pub b_ids: FxHashSet<u64>,
}
impl Default for Rg65 {
    fn default() -> Rg65 {
        Rg65 { ctl: None, used: false, first_done: false, held: false, a: Mode::Off, b: Mode::Off, c: Mode::Off, p: rg::Params::default(), tipmap: TIPMAP_DEF.into(),
            tips: None, tip_at: None, tip_stat: None, tip_err: None, tip_loads: 0, tip_errs: 0, core: rg::Core::default(), since: None, swept: 0,
            wv: FxHashMap::default(), wq: VecDeque::new(), n: Cnt65::default(), ctl_changes: 0, ctl_errors: 0,
            held_c: false, held_b: false, b_want: false, b_live: LiveSt::No, env: (false, false), u74: false, b_due: false, b_vres: Arc::new(Mutex::new(None)), b_ver: None, b_ids: FxHashSet::default() }
    }
}

impl Rg65 {
    pub fn new(ctl: Option<String>, user: Pk) -> Rg65 { Rg65 { ctl: ctl.map(|p| (p, None, Instant::now())), core: rg::Core::new(&[user]), ..Default::default() } }
    #[inline]
    pub fn a_on(&self) -> bool { self.a != Mode::Off }
    /// every key's value in force (the change records' order)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        vec![(K_A, self.a.s().into()), (K_FGN, self.p.fgn_min.into()), (K_LFP, serde_json::json!(self.p.launch_fp.iter().map(|(a, b)| [*a, *b as u64]).collect::<Vec<_>>())),
            (K_MASS, serde_json::json!(self.p.mass.iter().map(|k| k.json()).collect::<Vec<_>>())), (K_TIPMAP, self.tipmap.clone().into()), (K_B, (if self.b_want { "live" } else { self.b.s() }).into()), (K_C, self.c.s().into())]
    }

    /// the control file's dip65 keys (`got`: ctl_parse of the file; a missing file = "{}") -> (record, line) pairs
    pub fn apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) -> Vec<(serde_json::Value, String)> {
        let mut out = Vec::new();
        let Ok(c) = got else { return out };
        let first = !self.first_done;
        self.first_done = true;
        if c.any { self.used = true; }
        if !self.used { return out; }
        let now = arbx::feeds::clock::now_ns();
        for (k, e) in &c.errs {
            self.ctl_errors += 1;
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip65": true, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip65: \"{k}\" REFUSED ({e}): the old value stays")));
        }
        let was = self.state();
        let was_a = self.a;
        let mut a = match c.a { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.a };
        // THE HOLD: a "live" at the run's first read stays at log until the key reads something else (absent / off / log releases it;
        // a bad value does not)
        match c.a {
            Kv::Val(Mode::Live) => { if first { self.held = true; } if self.held { a = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held = false,
        }
        if first && c.a == Kv::Val(Mode::Live) {
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_A, "err": "held", "kept": "log", "path": path, "dip65": true, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip65: \"{K_A}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")")));
        }
        self.a = a;
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        let d = rg::Params::default();
        if c.b == Kv::Val(Mode::Live) || c.c == Kv::Val(Mode::Live) { self.u74 = true; }
        let held74 = |k: &'static str, out: &mut Vec<(serde_json::Value, String)>| {
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": "held", "kept": "log", "path": path, "dip65": true, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip65: \"{k}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")")));
        };
        // dip74 RULE B: "live" = on chain in the re-arm tries. THE HOLD as rule A's; live needs the cascade sets and no
        // --presend-live-guard; then the guard check (ps74_hf: `b` stays Log until it passed)
        let was_want = self.b_want;
        let mut bm = match c.b { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => if self.b_want { Mode::Live } else { self.b } };
        match c.b {
            Kv::Val(Mode::Live) => { if first { self.held_b = true; held74(K_B, &mut out); } if self.held_b { bm = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held_b = false,
        }
        if bm == Mode::Live {
            if let Some(why) = if !self.env.0 { Some(hf::WHY_NO_SETS) } else if self.env.1 { Some(hf::WHY_G43) } else { None } {
                bm = Mode::Log;
                self.ctl_errors += 1;
                out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_B, "err": why, "kept": "log", "path": path, "dip65": true, "t": now}),
                    format!("  PRESEND LIVE LEDGER MODES dip65: \"{K_B}\" REFUSED ({why})")));
            }
        }
        self.b_want = bm == Mode::Live;
        if self.b_want {
            if !was_want || self.b_live == LiveSt::No { self.b_live = LiveSt::Verifying; self.b_due = true; }
        } else {
            self.b_live = LiveSt::No;
            self.b_due = false;
        }
        self.b = if self.b_want { if self.b_live == LiveSt::Live { Mode::Live } else { Mode::Log } } else { bm };
        // dip74 RULE C: "live" as rule A, with its own HOLD
        let mut cm = pick(&c.c, Mode::Off, self.c);
        match c.c {
            Kv::Val(Mode::Live) => { if first { self.held_c = true; held74(K_C, &mut out); } if self.held_c { cm = Mode::Log; } }
            Kv::Bad => {}
            _ => self.held_c = false,
        }
        self.c = cm;
        self.p = rg::Params { fgn_min: pick(&c.fgn, d.fgn_min, self.p.fgn_min), launch_fp: pick(&c.lfp, d.launch_fp, self.p.launch_fp.clone()), mass: pick(&c.mass, d.mass, self.p.mass.clone()) };
        self.tipmap = pick(&c.tipmap, TIPMAP_DEF.to_string(), self.tipmap.clone());
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip65": obj(&now_s), "was": {"dip65": obj(&was)}, "path": path, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip65: {what} ({path}) | {}", self.meaning(was_a))));
        }
        out
    }

    /// what the modes now mean (a change line's end)
    pub fn meaning(&self, was_a: Mode) -> String {
        let lfp = self.p.launch_fp.iter().map(|(a, b)| format!("{a}/{b}")).collect::<Vec<_>>().join(", ");
        let a = match self.a {
            Mode::Off => "FLEETSHIELD (rule A) OFF: nothing tracked".to_string(),
            m => format!("FLEETSHIELD (rule A) {}{}: re-arm arms judged at the arm: A1 FGN >= {} (once-buyers sharing one non-mass (CU price, tip family, tip lamports); {} mass keys) or A2 the dumper's first buy in the create slot at CU price / limit {} -> {}; T2 untouched; tips read from top-level System transfers only (a tip paid through a CPI is invisible before execution: no tip in that fingerprint); tip map {}{}",
                m.s().to_uppercase(), if self.held { " [live HELD]" } else { "" }, self.p.fgn_min, self.p.mass.len(), if lfp.is_empty() { "(none: A2 off)".into() } else { lfp },
                if m == Mode::Live { "the window is NOT armed (skip rearm_fleet_fp)" } else { "annotated (fleetra), nothing skipped" }, self.tipmap,
                if was_a == Mode::Off { " | mints created before now are not covered (cov false: never skipped)" } else { "" }),
        };
        // dip74: the held marks and the live texts exist only with a "live" value (log / off: dip73's texts)
        let b = if self.b_want {
            format!("HOLDFLOOR (rule B) {}: RE-ARM tries carry the check ON CHAIN (our snipe-guard ASSERT, max_viol {}: the try fails when 2+ of the cascade set's 0.5..3% non-trigger holders are under 90% of their signing bag at execution; its own guard instruction in place of Lighthouse, or a second floors-only one behind CROWDEXIT's; no set that can fail / no snapshot = today's try) | T2 tries: UNCHANGED, the log verdict only | fills and landings get small_floor as in log",
                match &self.b_live { LiveSt::Live => "LIVE ON CHAIN".to_string(), LiveSt::Refused(e) => format!("LOG (live REFUSED: {e})"), _ => "LOG (live: verifying the guard)".to_string() }, hf::MAX_VIOL)
        } else if self.b == Mode::Log {
            format!("HOLDFLOOR (rule B) LOG{}: T2 / re-arm fills and landings with a cascade verdict get small_floor {{n, below, would_abort}} (2+ of the 0.5..3% non-trigger holders under 90% of their signing bag); no transaction changes", if self.held_b { " [live HELD]" } else { "" })
        } else { "HOLDFLOOR (rule B) OFF".to_string() };
        let c = match self.c {
            Mode::Live => "FRESHWHALE (rule C) LIVE: a re-arm window whose arm verdict nohist.would_skip is true (r5.wh_dumps == 0: its largest remaining holder has no dump history) is NOT armed (skip rearm_nohist); no r5 value = armed; the armed windows' records get nohist as in log".to_string(),
            Mode::Log => format!("FRESHWHALE (rule C) LOG{}: re-arm arm records get nohist {{would_skip}} (r5.wh_dumps == 0)", if self.held_c { " [live HELD]" } else { "" }),
            Mode::Off => "FRESHWHALE (rule C) OFF".to_string(),
        };
        format!("{a} | {b} | {c}")
    }

    /// the tip map (rule A on): (re)read on its path / mtime (a stat every 10 s; `force`: now). -> (record, line) on a load / a failure
    pub fn tip_check(&mut self, force: bool) -> Vec<(serde_json::Value, String)> {
        let mut out = Vec::new();
        if !self.a_on() { return out; }
        let p = self.tipmap.clone();
        let moved = self.tip_at.as_ref().is_none_or(|(q, _)| *q != p);
        if !force && !moved && self.tip_stat.is_some_and(|t| t.elapsed() < CTL_EVERY) { return out; }
        self.tip_stat = Some(Instant::now());
        let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if self.tip_at.as_ref().is_some_and(|(q, m)| *q == p && *m == mt) { return out; }
        self.tip_at = Some((p.clone(), mt));
        let now = arbx::feeds::clock::now_ns();
        match std::fs::read(&p).map_err(|e| format!("read: {e}")).and_then(|b| rg::TipMap::from_json(&b)) {
            Ok(t) => {
                let (n, f) = (t.len(), t.families);
                self.tips = Some(t); self.tip_err = None; self.tip_loads += 1;
                out.push((serde_json::json!({"ev": "rearm_fleetra_tipmap", "ok": true, "path": p, "accounts": n, "families": f, "t": now}),
                    format!("  DIP65 RULE A TIP MAP loaded: {p} ({n} accounts, {f} families)")));
            }
            Err(e) => {
                self.tip_err = Some(e.clone()); self.tip_errs += 1;
                let kept = self.tips.as_ref().map(|t| t.len());
                out.push((serde_json::json!({"ev": "rearm_fleetra_tipmap", "ok": false, "path": p, "err": e, "in_use": kept, "t": now}),
                    format!("  DIP65 RULE A TIP MAP NOT loaded ({p}: {e}): {}", match kept { Some(n) => format!("the old one stays ({n} accounts)"), None => "NONE in use: A1 is NOT judged (fgn null) until one loads; A2 is judged".into() })));
            }
        }
        out
    }

    /// the window's arm verdict, kept for its fill (bounded)
    fn keep(&mut self, w: u64, j: serde_json::Value) {
        self.wv.insert(w, j);
        self.wq.push_back(w);
        while self.wq.len() > WV_MAX { if let Some(o) = self.wq.pop_front() { self.wv.remove(&o); } }
    }
}

impl PsLive {
    /// the start (PsLive::start / the tests): the control file's first read (a "live" there is HELD)
    pub(super) fn rg65_start(&mut self) {
        self.rg65 = Rg65::new(self.cfg.ledger_ctl.clone(), self.user);
        self.hf74_start();
        self.rg65_ctl_check(true);
    }

    fn rg65_emit(&mut self, outs: Vec<(serde_json::Value, String)>) {
        for (r, l) in outs { if !r.is_null() { self.rec(r); } if !l.is_empty() { self.line(l); } }
    }

    /// the control file (every ~10 s on its mtime; `force`: now)
    pub(super) fn rg65_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.rg65.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.rg65.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.rg65.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
                self.rg65_apply(got, &path);
            }
        }
        let o = self.rg65.tip_check(force);
        self.rg65_emit(o);
    }

    /// apply the keys (`got`: ctl_parse) and follow the mode: rule A on = the state tracked from now; off = dropped
    pub(super) fn rg65_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        // dip74: what rule B live needs (the cascade sets) and what refuses it (--presend-live-guard's own floors)
        self.rg65.env = (self.cfg.c43.cascade, self.cfg.g43.is_some());
        let o = self.rg65.apply(got, path);
        self.rg65_emit(o);
        // dip74 rule B: live no longer wanted -> the sender sees nothing; newly wanted -> the guard check (nothing without a "live")
        if self.rg65.u74 { self.hf74_follow(); }
        if self.rg65.a_on() {
            if self.rg65.since.is_none() { self.rg65.since = Some(self.sh.slot.load(Ordering::Relaxed)); }
        } else if self.rg65.since.is_some() {
            self.rg65.since = None;
            self.rg65.core.clear();
        }
        let o = self.rg65.tip_check(false);
        self.rg65_emit(o);
    }

    /// the clock (PsLive::tick): the control file, the tip map, the state's sweep (every 32 slots)
    pub(super) fn rg65_tick(&mut self, slot_now: u64) {
        self.rg65_ctl_check(false);
        // dip74 rule B live: the guard check's answer, ended windows out (nothing unless live is wanted)
        if self.rg65.b_want { self.hf74_tick(); }
        if self.rg65.a_on() && slot_now >= self.rg65.swept + 32 {
            self.rg65.swept = slot_now;
            let det = &self.det;
            self.rg65.core.sweep(slot_now, &|k| !det.followed(k));
        }
    }

    /// ONE EXECUTED TX (on_exec, after the re-arm clock and the detector's creates, before anything arms on it): its creates and trades
    /// into rule A's state. Nothing with rule A off (one branch)
    #[inline]
    pub(super) fn rg65_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        if self.rg65.a == Mode::Off || !x.ok { return; }
        let r = &mut self.rg65;
        if !x.mayhem { for c in &x.creates { r.core.create(c.mint, a.slot, c.creator); } }
        if x.trades.is_empty() { return; }
        r.core.begin_tx();
        let tips = r.tips.as_ref();
        let mut fpc: Option<(rg::TxFp, bool)> = None;
        for e in &x.trades {
            r.core.trade(&e.mint, &e.user, e.buy, e.tok, a.slot, &mut || *fpc.get_or_insert_with(|| (rg::tx_fp(&a.tx, tips), tips.is_some())));
        }
    }

    /// rule A's verdict on `mint` now (None: rule A off)
    pub(super) fn rg65_verdict(&self, mint: &Pk, dumper: &Pk) -> Option<rg::Verdict> {
        if !self.rg65.a_on() { return None; }
        Some(self.rg65.core.judge(mint, dumper, &self.rg65.p, self.rg65.tips.is_some()))
    }

    /// a re-arm skip record (rearm_skip): rule A's verdict now ("fleetra"), unless it carries one already. Nothing with rule A off
    pub(super) fn rg65_skip(&mut self, r: &mut serde_json::Value, mint: &Pk, dumper: &Pk) {
        if r.get("fleetra").is_some() { return; }
        let Some(v) = self.rg65_verdict(mint, dumper) else { return };
        self.rg65.n.skip_recs += 1;
        r["fleetra"] = v.json(self.rg65.a.s());
        r["fleetra"]["name"] = NAME_A.into();
    }

    /// THE RE-ARM ARM DECISION (rearm_arm, before the window gets an id): the verdict (A3 learns its group). -> (the verdict, skip now)
    pub(super) fn rg65_arm(&mut self, mint: &Pk, dumper: &Pk) -> Option<(rg::Verdict, bool)> {
        let v = self.rg65_verdict(mint, dumper)?;
        let r = &mut self.rg65;
        r.n.arms += 1;
        if !v.cov { r.n.uncov += 1; }
        if v.cov && !v.a1_judged { r.n.unjudged += 1; }
        if v.would_skip() { r.n.would[leg(&v)] += 1; }
        r.core.learn(&v);
        let live = r.a == Mode::Live && v.would_skip();
        if live { r.n.skipped[leg(&v)] += 1; }
        Some((v, live))
    }

    /// the verdict's line (a live skip, or a would-skip in log)
    pub(super) fn rg65_line(&self, w: Option<u64>, mint: &Pk, dump: &psrearm::RDump, v: &rg::Verdict, live: bool) {
        let t = &dump.tr;
        let why: Vec<&str> = [(v.a1, "A1 fleet"), (v.a2, "A2 launch wallet")].iter().filter(|x| x.0).map(|x| x.1).collect();
        self.line(format!("  PRESEND LIVE REARM FLEET {} {}{} | dump {} {:.1}% slot {} | {}: FGN {} key {} ({:.2}% of supply), dumper launch wallet {}, known {} | {}",
            if live { "SKIP (FLEETSHIELD, live)" } else { "WOULD SKIP (FLEETSHIELD, log)" }, w.map(|w| format!("w{w} ")).unwrap_or_default(), b58(mint), &b58(&t.user)[..8],
            t.tok as f64 / pl::SUPPLY * 100.0, t.s, why.join(" + "), if v.a1_judged { v.fgn.to_string() } else { "unjudged (no tip map)".into() },
            v.key.map_or("-".to_string(), |k| k.json().to_string()), v.fgp, if v.dumper_launch { "yes" } else { "no" }, v.known_n,
            if live { "no window" } else { "armed as usual" }));
    }

    /// dip74 RULE C LIVE: is this arm one rule C skips now ("rearm_nohist": "live" and the arm verdict nohist.would_skip true, i.e.
    /// r5.wh_dumps == 0)? False at off / log, without an r5 value, for a holder with dump history. No count
    pub(super) fn rg65_c_live(&self, r5: Option<&serde_json::Value>) -> bool { self.rg65.c == Mode::Live && r5.and_then(rg::nohist) == Some(true) }
    /// rule C's live skip (rearm_arm, after rule A, before the window gets an id; counted) -> the skip record's "nohist"
    pub(super) fn rg65_arm_c(&mut self) -> serde_json::Value {
        let n = &mut self.rg65.n;
        n.c_arms += 1; n.c_would += 1; n.c_skipped += 1;
        serde_json::json!({"would_skip": true, "name": NAME_C, "mode": "live"})
    }
    /// rule C's live skip's line
    pub(super) fn rg65_line_c(&self, mint: &Pk, dump: &psrearm::RDump, r5: Option<&serde_json::Value>) {
        let t = &dump.tr;
        let h: String = r5.and_then(|j| j["holder"].as_str()).map_or_else(|| "?".to_string(), |s| s.chars().take(8).collect());
        self.line(format!("  PRESEND LIVE REARM FRESHWHALE SKIP {} | dump {} {:.1}% slot {} | the largest remaining holder {} has no dump history (r5.wh_dumps 0): rule C live | no window",
            b58(mint), &b58(&t.user)[..8], t.tok as f64 / pl::SUPPLY * 100.0, t.s, h));
    }

    /// the arm record (a window armed): "fleetra" (rule A on) and "nohist" (rule C log / live); the verdict kept for the window's fill
    pub(super) fn rg65_arm_rec(&mut self, r: &mut serde_json::Value, id: u64, v: Option<&rg::Verdict>) {
        if let Some(v) = v {
            let mut j = v.json(self.rg65.a.s());
            j["name"] = NAME_A.into();
            r["fleetra"] = j.clone();
            self.rg65.keep(id, j);
        }
        if self.rg65.c != Mode::Off {
            let nh = rg::nohist(&r["r5"]);
            self.rg65.n.c_arms += 1;
            match nh { Some(true) => self.rg65.n.c_would += 1, None => self.rg65.n.c_none += 1, _ => {} }
            r["nohist"] = serde_json::json!({"would_skip": nh, "name": NAME_C});
            // dip74: live says so (log: dip73's field)
            if self.rg65.c == Mode::Live { r["nohist"]["mode"] = "live".into(); }
        }
    }

    /// rule B's part of a fill / landing record (T2 / re-arm, with a cascade verdict) -> would_abort
    fn rg65_floor(&self, r: &mut serde_json::Value) -> Option<bool> {
        if self.rg65.b == Mode::Off { return None; }
        if !(r.get("kind").is_none() || r["kind"] == "rearm") { return None; }
        let (n, below) = rg::small_floor(r.get("cascade")?.get("set")?)?;
        let ab = below >= rg::B_MIN_BELOW;
        // dip74: "live" only on a re-arm record while rule B is live on chain (T2 keeps the log verdict)
        let mode = if self.rg65.b == Mode::Live && r["kind"] == "rearm" { "live" } else { "log" };
        r["small_floor"] = serde_json::json!({"n": n, "below": below, "would_abort": ab, "mode": mode, "name": NAME_B});
        Some(ab)
    }

    /// a fill record (fill_inner, after its cascade part): rule B; a re-arm fill also carries its window's arm verdict ("fleetra")
    pub(super) fn rg65_fill(&mut self, rec: &mut serde_json::Value, w: u64, rearm: bool) {
        if !self.rg65.used { return; }
        if let Some(ab) = self.rg65_floor(rec) { self.rg65.n.b_fills += 1; if ab { self.rg65.n.b_abort += 1; } }
        if rearm && self.rg65.a_on() { if let Some(j) = self.rg65.wv.get(&w) { rec["fleetra"] = j.clone(); } }
    }

    /// a presend_attempt_land record (it carries a cascade verdict when the try failed ata_exists): rule B
    pub(super) fn rg65_land(&mut self, r: &mut serde_json::Value) {
        if !self.rg65.used { return; }
        if let Some(ab) = self.rg65_floor(r) { self.rg65.n.b_lands += 1; if ab { self.rg65.n.b_land_abort += 1; } }
    }

    /// the filter state's part (None until a dip65 key was in the control file)
    pub(super) fn rg65_fs(&self) -> Option<serde_json::Value> {
        let r = &self.rg65;
        r.used.then(|| serde_json::Value::Object(r.state().into_iter().filter(|(k, _)| *k != K_MASS).map(|(k, v)| (k.to_string(), v)).collect()))
    }

    /// the 60 s status line's part ("" until a dip65 key was in the control file)
    pub(super) fn rg65_status(&self) -> String {
        let r = &self.rg65;
        if !r.used { return String::new(); }
        let n = &r.n;
        let tm = match (&r.tips, &r.tip_err) { (Some(t), None) => format!("{} accounts / {} families", t.len(), t.families), (Some(t), Some(e)) => format!("{} accounts (reload failed: {e})", t.len()), (None, e) => format!("NONE ({}): A1 not judged", e.clone().unwrap_or_default()) };
        format!(" | DIP65 FLEETSHIELD {}{}: mints {} wallets {} | arms judged {} would-skip A1 {} A2 {} both {} | skipped live A1 {} A2 {} both {} | not covered {} A1 unjudged {} | tip map {} | HOLDFLOOR {}: fills {} would_abort {} landings {} would_abort {} | FRESHWHALE {}: arms {} would_skip {}{}",
            r.a.s().to_uppercase(), if r.held { " (live HELD)" } else { "" }, r.core.mints(), r.core.wallets(), n.arms, n.would[0], n.would[1], n.would[2], n.skipped[0], n.skipped[1], n.skipped[2],
            n.uncov, n.unjudged, tm, r.b.s().to_uppercase(), n.b_fills, n.b_abort, n.b_lands, n.b_land_abort, r.c.s().to_uppercase(), n.c_arms, n.c_would,
            if r.ctl_errors > 0 { format!(" (control errors {})", r.ctl_errors) } else { String::new() })
            + &self.rg74_status()
    }
    /// dip74: the status line's part ("" until a "live" of rule B / C was read: dip73's line)
    fn rg74_status(&self) -> String {
        let r = &self.rg65;
        if !r.u74 { return String::new(); }
        let t = hf::tries_n();
        format!(" | DIP74 HOLDFLOOR {}{}: re-arm tries with its floors {} (own guard {}, second instruction {}, avg {:.1} floors, dropped {}), without (size / shape) {}, guard aborts {} | FRESHWHALE {}{}: skipped live {}",
            match &r.b_live { LiveSt::Live => "LIVE ON CHAIN".to_string(), LiveSt::Verifying => "live: verifying the guard".into(), LiveSt::Refused(e) => format!("live REFUSED ({e})"), LiveSt::No => r.b.s().to_uppercase() },
            if r.held_b { " (live HELD)" } else { "" }, t[0], t[1], t[2], t[3] as f64 / t[0].max(1) as f64, t[4], t[5], r.n.b_guard_aborts,
            r.c.s().to_uppercase(), if r.held_c { " (live HELD)" } else { "" }, r.n.c_skipped)
    }

    /// run_end's part (None until a dip65 key was in the control file)
    pub(super) fn rg65_finish(&self) -> Option<serde_json::Value> {
        let r = &self.rg65;
        if !r.used { return None; }
        let n = &r.n;
        let c = &r.core.c;
        let split = |v: &[u64; 3]| serde_json::json!({"a1": v[0], "a2": v[1], "both": v[2]});
        let mut fin = serde_json::json!({K_A: r.a.s(), K_B: r.b.s(), K_C: r.c.s(), "held": r.held, "keys": serde_json::Value::Object(r.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
            "a": {"arms": n.arms, "would": split(&n.would), "skipped": split(&n.skipped), "uncovered": n.uncov, "a1_unjudged": n.unjudged, "skip_records": n.skip_recs, "known": r.core.known.len(),
                "state": {"mints": r.core.mints(), "wallets": r.core.wallets(), "creates": c.creates, "trades": c.trades, "tracked_trades": c.tracked_trades, "first_buys": c.first_buys,
                    "evicted": c.evicted, "refused_creates": c.refused_creates, "ovf_wallets": c.ovf_wallets, "peak_mints": c.peak_mints, "peak_wallets": c.peak_wallets},
                "tipmap": {"path": r.tipmap, "accounts": r.tips.as_ref().map(|t| t.len()), "loads": r.tip_loads, "errors": r.tip_errs, "err": r.tip_err}},
            "b": {"fills": n.b_fills, "would_abort": n.b_abort, "lands": n.b_lands, "lands_would_abort": n.b_land_abort},
            "c": {"arms": n.c_arms, "would_skip": n.c_would, "no_r5": n.c_none},
            "ctl_changes": r.ctl_changes, "ctl_errors": r.ctl_errors});
        // dip74: only once a "live" of rule B / C was read (else dip73's run_end part)
        if r.u74 {
            let t = hf::tries_n();
            fin["dip74"] = serde_json::json!({"held_b": r.held_b, "held_c": r.held_c,
                "b": {"want_live": r.b_want, "live": match &r.b_live { LiveSt::No => "no".to_string(), LiveSt::Verifying => "verifying".into(), LiveSt::Live => "live".into(), LiveSt::Refused(e) => format!("refused: {e}") },
                    "verifies": n.b_verifies, "tries": t[0], "tries_own_guard": t[1], "tries_second_ix": t[2], "floors_avg": t[3] as f64 / t[0].max(1) as f64, "dropped": t[4], "tries_without": t[5], "guard_aborts": n.b_guard_aborts},
                "c": {"skipped": n.c_skipped}});
        }
        Some(fin)
    }
}
