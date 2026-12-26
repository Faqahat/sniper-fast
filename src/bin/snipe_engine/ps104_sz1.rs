// =====================================================================================================================
// dip104 SIZER ("sz1", 26 Dec 2026): THE BUY'S SIZE DECIDED ON CHAIN AT THE LANDING, in this build AT LOG ONLY. The plan: sniper-famcheck-1226
// PLAN.md stage 3; the design and its numbers: sniper-handoff/dip104/DESIGN.md. The pure part (the table, the instruction's numbers, the paid-dumper
// list, the paper) is src/sizer.rs; the instruction is program/snipe-guard v0.6 (`logic::size_cell`: this log runs the program's own function).
//
// WHAT "sz1": "log" DOES. Nothing that is sent changes: every try is today's try. For T2, RE-ARM and BOTH (sr1) tries:
//   AT SIGNING (once per window and slot, when its first try is registered): the 16 biggest holders of the coin in the book of real balances, our own
//     wallet left out. THE TWO NAMES: "top" = the biggest of them; "paid" = the biggest one that is on the paid-dumper list and whose bag is worth
//     >= 1 SOL of push. HIS BAG = what he holds at that moment (the number the instruction's 75 % ceiling is made from). With it the instruction's 30
//     bytes are worked out exactly as a sending build would write them (the limit state's virtual SOL, the three sizes and their least tokens).
//   AT THE LANDING (when our own transaction comes back on the executed feed, filled or failed, in the feed's order: every transaction before ours in
//     the block is in the book, none behind it): what the instruction would have read: his balance now, the curve's virtual SOL right before our buy.
//     The program's own function then says the cell and the size. A fill's depth is ALSO worked out as the plan's table did (from the fill's own prices).
//   AT THE RESULT (the realized record): the real result, and the paper result at the table's size (the plan's replay, plain and cautious).
// "sz1": "live" IS REFUSED BY THIS BUILD (`RELEASED` false: there is no sending part); it is said aloud and the part runs as log.
//
// KEYS (the ledger control file; none of them = the engine without this part, byte for byte):
//   "sz1"                    off | log | live (refused: runs as log)     absent = off
//   "sz1_who"                top | paid   who the ONE name is for the cell on the records and in the counts. absent = top (the column the plan's
//                            table was computed with). The records carry BOTH names' verdicts whatever this says
//   "sz1_top"                SOL, the top size: 0.0001 .. the run's per-buy cap, a whole number of 0.0001. absent = 0.49. Middle (0.49), low (0.25),
//                            the 75 %, the 0.75 and 1.5 SOL lines and the 1 SOL of push are the plan's frozen numbers: no key
//   "sz1_ledger"             the paid-dumper list's file (sniper-mc3fix-1226 src/ledger_build.py). Without it, or when it is refused: no "paid" name
//   "sz1_ledger_max_age_h"   1 .. 168, absent 36: a list older than this (its own "built_unix") is REFUSED ALOUD, also when it grows old while running
//   "sz1_guard_sha256"       64 hex digits: THE GUARD PROGRAM'S CODE the owner expects on chain (the sha256 of its file; tool: guard_hash). WITHOUT IT, OR WHEN THE
//                            CHAIN SAYS ANOTHER HASH, EVERY MODE ABOVE LOG IS REFUSED ALOUD (beside the build's own lock). The check (src/guardhash.rs):
//                            the engine reads the program's two accounts through its read RPC, off the main loop (a task on the engine's runtime, as
//                            CROWDEXIT's check; the answer is taken in the tick), hashes the code, and says the program's upgrade authority, or that it
//                            has none. It then reads again every
//                            "sz1_guard_poll_s" seconds: a change of the code, of the upgrade authority, of the deployment slot or of the data account, or
//                            no good read for 3 polls (RPC down = never trusted) while live = back to LOG, HELD (write "log", then "live"), with a
//                            record, a line and an alert. A poll cannot see an upgrade before the next try (an upgrade works from the slot after it): it
//                            bounds the time a changed program can be used to the interval. Nothing is read at off, nor at log without this key
//   "sz1_guard_poll_s"       5 .. 600, absent 20 (one getMultipleAccounts of about 35 KB a poll; a read has 10 s in all)
// RECORDS (only with a key): "sz1" on presend_attempt_land (a landed try), presend_live_fill and presend_live_realized of a T2 / RE-ARM / BOTH window
//   (with "in_floors": his account is one of the window's live CROWDEXIT floors, so a SIZE try would need no new key: it decides a floor);
//   sz1_ledger (a list read or refused); sz1_status + a line each minute; run_end "dip104_sizer"; the filter state part "dip104_sizer".
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::guardhash as gh;
use arbx::sizer::{self as sz, Ledger, Sizes, Who};

pub const NAME: &str = "SIZER";
pub const K_MODE: &str = "sz1";
pub const K_WHO: &str = "sz1_who";
pub const K_TOP: &str = "sz1_top";
pub const K_LED: &str = "sz1_ledger";
pub const K_AGE: &str = "sz1_ledger_max_age_h";
pub const K_GSHA: &str = "sz1_guard_sha256";
pub const K_GPOLL: &str = "sz1_guard_poll_s";
pub const KEYS: [&str; 7] = [K_MODE, K_WHO, K_TOP, K_LED, K_AGE, K_GSHA, K_GPOLL];
pub const POLL_DEF: u64 = 20;
/// a good read older than this many polls is not trusted any more
pub const POLL_TRUST: u64 = 3;
/// one read of the program has this long in all
pub const READ_MAX: Duration = Duration::from_secs(10);
/// THE LOCK: false = "sz1": "live" is refused. This build has no sending part (a later release opens it, as dip102 -> dip103 did for SELLER)
pub const RELEASED: bool = false;
pub const AGE_DEF: f64 = 36.0;
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const KEEP: usize = 65_536;
const KEEP_W: usize = 8_192;

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub mode: M3, pub who: Who, pub top: u64, pub led: String, pub age: f64, /// the expected hash (64 hex, lower case; empty: none), the poll
    pub gsha: String, pub gpoll: u64 }
impl Default for Keys { fn default() -> Keys { Keys { mode: M3::Off, who: Who::Top, top: sz::TOP_DEF, led: String::new(), age: AGE_DEF, gsha: String::new(), gpoll: POLL_DEF } } }
#[derive(Debug, PartialEq)]
pub struct Ctl { pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }
fn check(k: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<(), String> {
    match k {
        K_MODE => x.as_str().and_then(M3::parse).map(|_| ()).ok_or_else(|| "off | log | live".into()),
        K_WHO => x.as_str().and_then(Who::parse).map(|_| ()).ok_or_else(|| "top | paid".into()),
        K_TOP => x.as_f64().filter(|v| v.is_finite() && *v > 0.0).map(|v| (v * 1e9).round() as u64).filter(|l| Sizes::fits(*l) && *l <= cap).map(|_| ())
            .ok_or_else(|| format!("SOL, 0.0001 .. {} (the run's per-buy cap, at most 6.5535), a whole number of 0.0001", cap as f64 / 1e9)),
        K_LED => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a path".into()),
        K_GSHA => x.as_str().and_then(gh::unhex32).map(|_| ()).ok_or_else(|| "64 hex digits (the sha256 of the program's file)".into()),
        K_GPOLL => x.as_u64().filter(|v| (5..=600).contains(v)).map(|_| ()).ok_or_else(|| "seconds, a whole number 5..600".into()),
        _ => x.as_f64().filter(|v| v.is_finite() && (1.0..=168.0).contains(v)).map(|_| ()).ok_or_else(|| "hours, 1..168".into()),
    }
}
/// the control file's keys of this part (pure). `cap`: the run's per-buy cap. Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let vals = KEYS.iter().map(|k| (*k, match o.get(*k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match check(k, x, cap) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.to_string(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } },
    })).collect();
    for k in o.keys() { if (k.starts_with("sz1") || k.starts_with("sizer")) && !KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown SIZER key"))); } }
    let any = !errs.is_empty() || o.keys().any(|k| KEYS.contains(&k.as_str()));
    Ok(Ctl { vals, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- one try
/// one named holder at signing: his wallet, his ONE token account (None: several, or only a read's sum: a sending build could not name him), his bag
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nm { pub owner: Pk, pub acct: Option<Pk>, pub bag: u64 }
/// what a window's tries of one slot were signed with
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sig { pub mint: Pk, pub slot: u64, /// the curve the try was signed on, its limit state's virtual SOL
    pub vsol: u64, pub vtok: u64, pub vl: u64, pub fr: f64, pub spend: u64, /// the names: top, paid
    pub nm: [Option<Nm>; 2], pub pd_n: u32, /// holders seen (0 with `why`: no book / the coin is not in it)
    pub n_h: u32, pub why: &'static str, /// CROWDEXIT's live floor set of the window: how many floors; is the name's account one of them (then SIZE needs no new key)
    pub fl_n: u8, pub fl: [bool; 2] }
/// what the instruction would have read at a landing, for both names
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct At { pub held: [Option<u64>; 2], pub vsol: Option<u64> }
/// one name's verdict at a landing
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict { pub sold: bool, pub left: f64, pub cell: u8, pub pair: u8, pub size: u64 }
impl Sig {
    /// the instruction's numbers for name `i` (0 top, 1 paid) as a sending build would write them. None: no such name, or they do not fit
    pub fn args(&self, i: usize, sizes: &Sizes) -> Option<sz::SizeArgs> {
        let n = self.nm[i]?;
        sz::args(n.bag, self.vl, sizes, sz::min_outs(self.vl, self.vsol, self.vtok, sizes, self.fr))
    }
    /// THE PICK for name `i` at a landing (the program's own function on what it would have read)
    pub fn verdict(&self, i: usize, at: &At, sizes: &Sizes) -> Option<Verdict> {
        let (n, a) = (self.nm[i]?, self.args(i, sizes)?);
        let (held, vsol) = (at.held[i]?, at.vsol?);
        let (cell, pair) = sz::pick(&a, held, vsol);
        Some(Verdict { sold: cell >= 3, left: held as f64 / n.bag.max(1) as f64, cell, pair, size: sizes.0[pair.min(2) as usize] })
    }
}
fn nm_json(n: &Nm) -> serde_json::Value { serde_json::json!({"wallet": b58(&n.owner), "acct": n.acct.map(|a| b58(&a)), "bag": n.bag}) }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
/// the part of a record: both names' verdicts, the one "sz1_who" names on top
pub fn json_of(s: &Sig, at: &At, sizes: &Sizes, who: Who) -> serde_json::Value {
    let mut j = serde_json::json!({"who": who.s(), "vl": s.vl, "vsol": at.vsol, "sizes": sizes.0.map(|x| x as f64 / 1e9), "holders": s.n_h, "pd_n": s.pd_n});
    if let Some(v) = at.vsol { j["d"] = r6((s.vl as f64 - v as f64) / 1e9).into(); }
    if !s.why.is_empty() { j["why"] = s.why.into(); }
    for (i, k) in ["top", "paid"].into_iter().enumerate() {
        let Some(n) = &s.nm[i] else { continue };
        let mut x = nm_json(n);
        x["held"] = at.held[i].into();
        if s.fl_n > 0 { x["in_floors"] = s.fl[i].into(); }
        if let Some(v) = s.verdict(i, at, sizes) { x["left"] = r6(v.left).into(); x["sold"] = v.sold.into(); x["cell"] = sz::CELLS[v.pair.min(2) as usize].into(); x["c"] = v.cell.into(); x["size"] = (v.size as f64 / 1e9).into(); }
        j[k] = x;
    }
    // the cell that counts: the named holder's; no such name = "NONE" (the try is sent as today)
    let w = who as usize;
    match s.verdict(w, at, sizes) { Some(v) => { j["cell"] = sz::CELLS[v.pair.min(2) as usize].into(); j["size"] = (v.size as f64 / 1e9).into(); } None => { j["cell"] = "NONE".into(); j["size"] = (s.spend as f64 / 1e9).into(); } }
    j
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
/// a cell's count: landed tries, fills, results known, the real money, the paper at the table's size (plain, cautious)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt { pub tries: u64, pub fills: u64, pub rz: u64, pub pnl: f64, pub paper: [f64; 2] }
impl Cnt { fn json(&self) -> serde_json::Value { serde_json::json!({"tries": self.tries, "fills": self.fills, "results": self.rz, "pnl": r6(self.pnl), "paper": r6(self.paper[0]), "paper_cautious": r6(self.paper[1])}) } }
/// a fill that waits for its result
#[derive(Clone, Copy, Debug)]
pub struct Open { pub s: Sig, pub at: At, pub sol_in: u64, pub tok: u64, pub v: f64, pub sell: Option<u64>, pub one: bool }
type Loaded = (String, std::result::Result<Ledger, String>);
#[derive(Default)]
pub struct Sz1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, pub k: Keys, pub eff: M3x, /// "live" was asked for and refused
    pub refused: bool,
    /// the list in force, why the last file was refused, what was asked for
    pub led: Option<Arc<Ledger>>, pub led_err: Option<String>, asked: Option<(String, Option<std::time::SystemTime>, u64)>, loading: bool, rx: Arc<Mutex<Option<Loaded>>>,
    /// (window, slot) -> what its tries were signed with; (window, try) -> that key, and what a failed try's landing read
    sigs: FxHashMap<(u64, u64), Sig>, sig_q: VecDeque<(u64, u64)>, tries: FxHashMap<(u64, u32), (u64, Option<At>)>, try_q: VecDeque<(u64, u32)>,
    /// coin -> the curve's virtual SOL after its newest trade (only coins with a try of ours)
    cur: FxHashMap<Pk, u64>,
    /// window -> its fill
    open: FxHashMap<u64, Open>, open_q: VecDeque<u64>,
    /// [name: top, paid][TOP, MIDDLE, LOW, NONE]
    pub cnt: [[Cnt; 4]; 2], /// fills whose cell by the instruction's reading is the plan's own formula's / is not
    pub agree: [u64; 2], pub named: u64, pub no_name: u64, /// window-slots with a live floor set; of them the name's account is one of the floors: top, paid
    pub fl: [u64; 3],
    status_at: Option<Instant>, pub ctl_errors: u64, pub loads: u64,
    /// the guard program's check; what the last change line said
    pub gd: Gd, shown: Option<(M3, Who, u64, bool)>,
    /// the build's lock lifted: THE TEST BUILD ONLY (the field does not exist in an engine that runs)
    #[cfg(test)]
    pub unlocked: bool,
}
/// the program check's verdict on "live"
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gv { Yes, Wait, No(String) }
/// the check's reader: the accounts of these keys as (owner, data), None = no such account. Err: the read failed
pub type Reader = Arc<dyn Fn(&[Pk]) -> std::result::Result<Vec<Option<(Pk, Vec<u8>)>>, String> + Send + Sync>;
/// THE GUARD PROGRAM'S CHECK
#[derive(Default)]
pub struct Gd { /// the expected hash (the key), the poll in seconds
    pub want: Option<[u8; 32]>, pub poll: u64, /// the newest good read, when it came; the newest error
    pub info: Option<gh::Info>, pub ok_at: Option<Instant>, pub err: Option<String>, err_said: String,
    pub asked: Option<Instant>, pub loading: bool, rx: Arc<Mutex<Option<std::result::Result<gh::Info, String>>>>, pub eval: Option<Instant>, changed: bool,
    /// live was taken back and stays at log until the key reads something else; why live was refused, as last said
    pub held: bool, said: String, pub reads: u64, pub fails: u64, /// a real start: the engine's read RPC reads; a test's chain in its place
    pub rpc: bool, pub reader: Option<Reader> }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct M3x(pub M3);
impl Default for M3x { fn default() -> M3x { M3x(M3::Off) } }
#[cfg(test)]
impl Sz1 { pub fn status_at_zero(&mut self) { self.status_at = None; } }

fn unix_now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
/// the list's file: its rules, then its age
pub fn ledger_of(b: &[u8], max_age_h: f64, now_unix: u64) -> std::result::Result<Ledger, String> {
    let l = Ledger::parse(b)?;
    let a = l.age_h(now_unix);
    if a > max_age_h { return Err(format!("the list of {} is {a:.1} h old: older than \"{K_AGE}\" {max_age_h}", l.day)); }
    Ok(l)
}
/// the arm of a record this part looks at: T2 (no kind), RE-ARM, BOTH
fn arm_of(v: &serde_json::Value) -> Option<&'static str> { match v.get("kind").and_then(|k| k.as_str()) { None | Some("t2") | Some("T2") => Some("t2"), Some("rearm") => Some("ra"), Some("sr1") => Some("sr1"), _ => None } }

impl PsLive {
    pub(super) fn sz1_start(&mut self) {
        self.bh90.sz1 = Sz1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.sz1_ctl_check(true);
    }
    fn sz1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.sz1.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.sz1.ctl.as_mut() { c.2 = Instant::now(); }
        if force || mt != mt0 {
            if let Some(c) = self.bh90.sz1.ctl.as_mut() { c.1 = mt; }
            let cap = self.cfg.size_cap;
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", cap), Err(e) => Err(e.to_string()) };
            self.sz1_apply(got, &path);
        }
        self.sz1_load();
    }
    fn sz1_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip104").is_none() { r["dip104"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn sz1_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let old = self.bh90.sz1.k.clone();
        let mut k = Keys::default();
        for (key, v) in &c.vals {
            match (*key, v) {
                (_, Kv::Absent) => {}
                (K_MODE, Kv::Val(x)) => k.mode = M3::parse(x.as_str().unwrap()).unwrap(), (K_MODE, Kv::Bad) => k.mode = old.mode,
                (K_WHO, Kv::Val(x)) => k.who = Who::parse(x.as_str().unwrap()).unwrap(), (K_WHO, Kv::Bad) => k.who = old.who,
                (K_TOP, Kv::Val(x)) => k.top = (x.as_f64().unwrap() * 1e9).round() as u64, (K_TOP, Kv::Bad) => k.top = old.top,
                (K_LED, Kv::Val(x)) => k.led = x.as_str().unwrap().trim().into(), (K_LED, Kv::Bad) => k.led = old.led.clone(),
                (K_GSHA, Kv::Val(x)) => k.gsha = x.as_str().unwrap().trim().to_ascii_lowercase(), (K_GSHA, Kv::Bad) => k.gsha = old.gsha.clone(),
                (K_GPOLL, Kv::Val(x)) => k.gpoll = x.as_u64().unwrap(), (K_GPOLL, Kv::Bad) => k.gpoll = old.gpoll,
                (_, Kv::Val(x)) => k.age = x.as_f64().unwrap(), (_, Kv::Bad) => k.age = old.age,
            }
        }
        if c.any && (k.mode != M3::Off || !c.errs.is_empty()) { self.bh90.sz1.used = true; }
        if !self.bh90.sz1.used { self.bh90.sz1.k = k; return; }
        for (key, e) in &c.errs {
            self.bh90.sz1.ctl_errors += 1;
            self.sz1_out(false, serde_json::json!({"key": key, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip104: \"{key}\" REFUSED ({e}): the old value stays"));
        }
        if k.led != old.led || k.age != old.age || k.mode == M3::Off { self.bh90.sz1.asked = None; }
        if k.mode == M3::Off { self.bh90.sz1.led = None; self.bh90.sz1.led_err = None; }
        // the program check's keys; a hold ends when the key reads something else than live
        let (watched, want_was) = (self.sz1_guard_watch(), self.bh90.sz1.gd.want);
        { let g = &mut self.bh90.sz1.gd; g.want = gh::unhex32(&k.gsha); g.poll = k.gpoll; if k.mode != M3::Live { g.held = false; } }
        self.bh90.sz1.k = k;
        // another expected hash written: the program as last read, beside it
        if let (true, Some(i)) = (want_was != self.bh90.sz1.gd.want && self.bh90.sz1.gd.want.is_some(), self.bh90.sz1.gd.info.clone()) {
            if watched { self.line(format!("  {NAME} GUARD PROGRAM {}: {} (read {} s ago)", b58(&i.program), Self::sz1_guard_line(&i, self.bh90.sz1.gd.want), self.bh90.sz1.gd.ok_at.map_or(0, |t| t.elapsed().as_secs()))); }
        }
        // a watch that begins (again): an old read is not a fresh one, an old error is not this watch's
        if !watched && self.sz1_guard_watch() { let g = &mut self.bh90.sz1.gd; g.ok_at = None; g.err = None; g.err_said = String::new(); g.asked = None; }
        self.sz1_effect(path);
        self.sz1_load();
    }
    /// THE LOCK of this build (a test may lift it for its own engine: the lock itself is the constant)
    fn sz1_released(&self) -> bool {
        #[cfg(test)]
        if self.bh90.sz1.unlocked { return true; }
        RELEASED
    }
    /// WHAT IS IN FORCE: the key, less the build's lock and the program check; said when it changes
    pub(super) fn sz1_effect(&mut self, path: &str) {
        let k = self.bh90.sz1.k.clone();
        let lock = k.mode == M3::Live && !self.sz1_released();
        // THE PROGRAM CHECK (asked whenever the file says live, also behind the build's lock: the owner sees both answers)
        let gv = if k.mode == M3::Live { self.sz1_guard_v() } else { Gv::Yes };
        let gno = match &gv { Gv::No(s) => Some(s.clone()), _ => None };
        let was_live = self.bh90.sz1.eff.0 == M3::Live;
        // live and the check fails now = back to log, HELD
        if was_live && k.mode == M3::Live && gno.is_some() && !self.bh90.sz1.gd.held {
            self.bh90.sz1.gd.held = true;
            let why = gno.clone().unwrap_or_default();
            self.rec(serde_json::json!({"ev": "sz1_guard_hold", "why": why, "program": b58(&self.cx68.program), "t": arbx::feeds::clock::now_ns()}));
            self.line(format!("  {NAME} BACK TO LOG, HELD: the guard program is not what was verified ({why}); to go on: check the program, then write \"log\", then \"live\""));
            self.alert(arbx::alerts::Level::Critical, "dip_sz1_guard", "hold", "🛑", "SIZER back to LOG: the guard program changed or cannot be read", arbx::alerts::format::Body::new().kv("why", why));
        }
        let eff = if k.mode == M3::Live && (lock || gv != Gv::Yes) { M3::Log } else { k.mode };
        if lock && !self.bh90.sz1.refused {
            self.bh90.sz1.ctl_errors += 1;
            self.sz1_out(false, serde_json::json!({"key": K_MODE, "err": "live is refused by this build", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip104: \"{K_MODE}\": \"live\" is REFUSED: this build has no sending part for the size table (it logs only); it runs as LOG"));
        }
        let gs = gno.unwrap_or_default();
        if gs != self.bh90.sz1.gd.said {
            if !gs.is_empty() {
                self.bh90.sz1.ctl_errors += 1;
                self.sz1_out(false, serde_json::json!({"key": K_MODE, "err": "the guard program is not verified", "why": gs, "kept": "log", "path": path}),
                    format!("  PRESEND LIVE LEDGER MODES dip104: \"{K_MODE}\": \"live\" is REFUSED: THE GUARD PROGRAM IS NOT VERIFIED ({gs}); it runs as LOG"));
                self.alert(arbx::alerts::Level::Warning, "dip_sz1_guard", "refused", "⏸️", "SIZER: live refused, the guard program is not verified", arbx::alerts::format::Body::new().kv("why", gs.clone()));
            }
            self.bh90.sz1.gd.said = gs;
        }
        let now = (eff, k.who, k.top, lock);
        let was = self.bh90.sz1.shown.unwrap_or((M3::Off, Who::Top, sz::TOP_DEF, false));
        self.bh90.sz1.eff = M3x(eff);
        self.bh90.sz1.refused = lock;
        self.bh90.sz1.shown = Some(now);
        if now != was {
            let how = match eff { M3::Off => "OFF".to_string(), M3::Live => "LIVE (the build's lock is lifted: a test)".to_string(), M3::Log => format!("LOG{}: every try as today; the cell and the size the table would have bought are written on every landed try and fill of T2 / RE-ARM / BOTH", if lock { " (live REFUSED by this build)" } else if gv == Gv::Wait { " (live waits for the first read of the guard program)" } else if k.mode == M3::Live { " (live REFUSED: the guard program)" } else { "" }) };
            self.sz1_out(true, serde_json::json!({"dip104": {K_MODE: eff.s(), "asked": k.mode.s(), K_WHO: k.who.s(), K_TOP: k.top as f64 / 1e9, "sizes": [k.top as f64 / 1e9, sz::MID as f64 / 1e9, sz::LOW as f64 / 1e9]}, "was": {"dip104": {K_MODE: was.0.s()}}, "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip104: {NAME} {how} | the one name: {} | sizes top {:.4} / middle {:.2} / low {:.2} SOL ({path})", if k.who == Who::Top { "the biggest holder" } else { "the biggest paid dumper (>= 1 SOL of push)" }, k.top as f64 / 1e9, sz::MID as f64 / 1e9, sz::LOW as f64 / 1e9));
        }
    }

    // ---- the guard program's check ----
    /// A REAL START: the check reads through the engine's own read RPC (a test or a replay engine has none, and is then never trusted)
    pub(super) fn sz1_reader_rpc(&mut self) { self.bh90.sz1.gd.rpc = true; }
    /// does anything of the check run: never at off, never at log without the expected hash
    fn sz1_guard_need(&self) -> bool { self.bh90.sz1.used && self.sz1_guard_watch() }
    fn sz1_guard_watch(&self) -> bool { let g = &self.bh90.sz1; g.k.mode != M3::Off && (g.k.mode == M3::Live || g.gd.want.is_some()) }
    /// why the program check does not allow "live" (None: it does, or its first answer is on the way)
    pub(super) fn sz1_guard_no(&self) -> Option<String> { match self.sz1_guard_v() { Gv::No(s) => Some(s), _ => None } }
    /// THE CHECK'S VERDICT. Yes only with an expected hash, a reader, and a good read younger than 3 polls that says this hash. Wait: only before
    /// the first answer of a watch (never once a good read was there: then no fresh read = No)
    pub(super) fn sz1_guard_v(&self) -> Gv {
        let g = &self.bh90.sz1.gd;
        let trust = Duration::from_secs(POLL_TRUST * g.poll.max(1));
        let cut = |e: &str| e.chars().take(160).collect::<String>();
        if g.held { return Gv::No("held since the program changed or could not be read: write \"log\", then \"live\"".into()); }
        let Some(want) = g.want else { return Gv::No(format!("no expected hash: write \"{K_GSHA}\" (64 hex digits: the sha256 of the program's file)")) };
        if g.reader.is_none() && !g.rpc { return Gv::No("this run has no read RPC: the program cannot be read".into()); }
        match (&g.info, g.ok_at) {
            (Some(i), Some(t)) if t.elapsed() <= trust => if i.sha256 == want { Gv::Yes } else { Gv::No(format!("the program's code on chain is {}, \"{K_GSHA}\" says {}", i.hex(), gh::hex32(&want))) },
            (Some(_), Some(_)) => Gv::No(format!("no good read of the program for more than {} s{}", trust.as_secs(), g.err.as_ref().map_or(String::new(), |e| format!(" ({})", cut(e))))),
            _ => match &g.err {
                Some(e) => Gv::No(format!("the program could not be read: {}", cut(e))),
                None if g.asked.is_none_or(|t| t.elapsed() <= trust) => Gv::Wait,
                None => Gv::No(format!("no answer from the read RPC for more than {} s", trust.as_secs())),
            },
        }
    }
    /// the tick's part: a finished read is taken, the next one is asked for when it is due, the answer is looked at again once a second
    fn sz1_guard_tick(&mut self) {
        if !self.sz1_guard_need() { return; }
        if self.bh90.sz1.gd.loading {
            let got = self.bh90.sz1.gd.rx.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(r) = got { self.bh90.sz1.gd.loading = false; self.sz1_guard_set(r); }
        }
        // the program of the tries' guard instruction (the run's guard: --guard-program, the key "crowdexit_program")
        let program = self.cx68.program;
        let g = &mut self.bh90.sz1.gd;
        if !g.loading && (g.rpc || g.reader.is_some()) && g.asked.is_none_or(|t| t.elapsed() >= Duration::from_secs(g.poll.max(1))) {
            g.asked = Some(Instant::now());
            g.loading = true;
            let slot = g.rx.clone();
            let put = move |r: std::result::Result<Vec<Option<(Pk, Vec<u8>)>>, String>| {
                let r = r.and_then(|v| { let a = |i: usize| v.get(i).and_then(|x| x.as_ref()).map(|x| (&x.0, &x.1[..])); gh::info(program, a(0), a(1)) });
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            };
            match g.reader.clone() {
                // a test's chain: a thread of its own
                Some(read) => { if std::thread::Builder::new().name("sz1-guard".into()).spawn(move || put(read(&gh::keys(&program)))).is_err() { g.loading = false; g.err = Some("no thread for the read".into()); } }
                // THE ENGINE'S READ RPC, on its runtime (as CROWDEXIT's check: ps68_cx.rs cx68_verify); one read has READ_MAX in all
                None => {
                    let rpc = self.rpc.clone();
                    match tokio::runtime::Handle::try_current() {
                        Ok(h) => { h.spawn(async move {
                            let r = match tokio::time::timeout(READ_MAX, rpc.accounts(&gh::keys(&program))).await {
                                Ok(Ok((_, v))) => Ok(v.into_iter().map(|a| a.map(|a| (a.owner, a.data))).collect::<Vec<_>>()),
                                Ok(Err(e)) => Err(format!("{e:#}")),
                                Err(_) => Err(format!("no answer in {} s", READ_MAX.as_secs())),
                            };
                            put(r);
                        }); }
                        Err(_) => put(Err("no async runtime for the read".into())),
                    }
                }
            }
        }
        let g = &mut self.bh90.sz1.gd;
        if g.eval.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) { g.eval = Some(Instant::now()); self.sz1_effect("guard"); }
    }
    /// what a read says of the program: its code's hash, the deployment, WHO CAN UPGRADE IT, and the expected hash beside it
    fn sz1_guard_line(i: &gh::Info, want: Option<[u8; 32]>) -> String {
        let auth = match &i.authority { Some(a) => format!("UPGRADEABLE: its upgrade authority is {}", b58(a)), None => "NOT upgradeable (no upgrade authority: final)".to_string() };
        let exp = match want { Some(w) if w == i.sha256 => "the expected hash: MATCH".to_string(), Some(w) => format!("the expected hash {} : DIFFERENT", gh::hex32(&w)), None => format!("no expected hash written (\"{K_GSHA}\")") };
        format!("code sha256 {} ({} bytes), deployed in slot {}, {auth} | {exp}", i.hex(), i.code_len, i.slot)
    }
    /// one read's answer (the tests call it through the tick)
    fn sz1_guard_set(&mut self, r: std::result::Result<gh::Info, String>) {
        let t = arbx::feeds::clock::now_ns();
        let want = self.bh90.sz1.gd.want;
        match r {
            Ok(i) => {
                let old = self.bh90.sz1.gd.info.clone();
                let ch = old.as_ref().map(|o| gh::changed(o, &i)).unwrap_or_default();
                let g = &mut self.bh90.sz1.gd;
                g.reads += 1; g.ok_at = Some(Instant::now()); g.err = None; g.err_said = String::new();
                let m = want.map(|w| w == i.sha256);
                let said = Self::sz1_guard_line(&i, want);
                if old.is_none() || !ch.is_empty() {
                    self.rec(serde_json::json!({"ev": "sz1_guard", "ok": true, "first": old.is_none(), "changed": ch, "program": b58(&i.program), "programdata": b58(&i.programdata), "slot": i.slot, "authority": i.authority.map(|a| b58(&a)),
                        "upgradeable": i.upgradeable(), "code_len": i.code_len, "sha256": i.hex(), "want": want.map(|w| gh::hex32(&w)), "match": m, "t": t}));
                    if old.is_none() { self.line(format!("  {NAME} GUARD PROGRAM {}: {said}", b58(&i.program))); }
                    else {
                        self.line(format!("  {NAME} GUARD PROGRAM {} CHANGED ({}): {said}", b58(&i.program), ch.join(", ")));
                        self.alert(arbx::alerts::Level::Critical, "dip_sz1_guard", "changed", "🛑", "SIZER: the guard program CHANGED on chain", arbx::alerts::format::Body::new().kv("what", ch.join(", ")).kv("sha256", i.hex()));
                        // a change is never trusted by itself: live goes to log, held, whatever the new hash is
                        if self.bh90.sz1.eff.0 == M3::Live { self.bh90.sz1.gd.info = Some(i.clone()); self.bh90.sz1.gd.changed = true; }
                    }
                }
                self.bh90.sz1.gd.info = Some(i);
            }
            Err(e) => {
                let g = &mut self.bh90.sz1.gd;
                g.fails += 1;
                let said = g.err_said == e;
                g.err = Some(e.clone()); g.err_said = e.clone();
                if !said {
                    self.rec(serde_json::json!({"ev": "sz1_guard", "ok": false, "err": e, "program": b58(&self.cx68.program), "t": t}));
                    self.line(format!("  {NAME} GUARD PROGRAM {} COULD NOT BE READ ({}): not trusted until a good read", b58(&self.cx68.program), e.chars().take(200).collect::<String>()));
                }
            }
        }
        // a change while live: held at once
        if std::mem::take(&mut self.bh90.sz1.gd.changed) && !self.bh90.sz1.gd.held {
            self.bh90.sz1.gd.held = true;
            self.rec(serde_json::json!({"ev": "sz1_guard_hold", "why": "the program changed on chain", "program": b58(&self.cx68.program), "t": t}));
            self.line(format!("  {NAME} BACK TO LOG, HELD: the guard program changed on chain; to go on: check the program, then write \"log\", then \"live\""));
        }
        self.bh90.sz1.gd.eval = Some(Instant::now());
        self.sz1_effect("guard");
    }

    /// the list's file: a new path / a changed file: read on a loader thread
    fn sz1_load(&mut self) {
        let g = &mut self.bh90.sz1;
        if g.loading || g.eff.0 == M3::Off || g.k.led.is_empty() { return; }
        let path = g.k.led.clone();
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let ask = (path.clone(), mt, (g.k.age * 1000.0) as u64);
        if g.asked.as_ref() == Some(&ask) { return; }
        g.asked = Some(ask);
        g.loading = true;
        let (slot, age) = (g.rx.clone(), g.k.age);
        let run = move || {
            let r = std::fs::read(&path).map_err(|e| format!("{path}: {e}")).and_then(|b| ledger_of(&b, age, unix_now()).map_err(|e| format!("{path}: {e}")));
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, r));
        };
        if std::thread::Builder::new().name("sz1-list".into()).spawn(run).is_err() { let g = &mut self.bh90.sz1; g.loading = false; g.asked = None; }
    }
    fn sz1_load_take(&mut self) {
        if !self.bh90.sz1.loading { return; }
        let Some((path, r)) = self.bh90.sz1.rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.bh90.sz1.loading = false;
        self.sz1_ledger_set(&path, r);
    }
    /// a list, or why it was refused. A refused file leaves NO list in force (an old list is not better than none: the paid name is then not there)
    pub(super) fn sz1_ledger_set(&mut self, path: &str, r: std::result::Result<Ledger, String>) {
        let t = arbx::feeds::clock::now_ns();
        match r {
            Ok(l) => {
                self.bh90.sz1.loads += 1;
                let age = l.age_h(unix_now());
                self.rec(serde_json::json!({"ev": "sz1_ledger", "ok": true, "path": path, "day": l.day, "built_unix": l.built_unix, "built_from": l.from, "age_h": r6(age), "paid": l.paid.len(), "sellers": l.n_sellers, "t": t}));
                self.line(format!("  {NAME} LIST of {}: {} paid dumpers of {} sellers, built from {}..{}, {age:.1} h old ({path})", l.day, l.paid.len(), l.n_sellers, l.from.first().map_or("", |s| s), l.from.last().map_or("", |s| s)));
                (self.bh90.sz1.led, self.bh90.sz1.led_err) = (Some(Arc::new(l)), None);
            }
            Err(e) => {
                self.bh90.sz1.ctl_errors += 1;
                self.rec(serde_json::json!({"ev": "sz1_ledger", "ok": false, "path": path, "err": e, "t": t}));
                self.line(format!("  {NAME} LIST REFUSED ({e}): no paid-dumper name until a good list is there (the biggest-holder name does not need it)"));
                self.alert(arbx::alerts::Level::Warning, "dip_sz1_ledger", "list", "⏸️", "SIZER: the paid-dumper list was refused", arbx::alerts::format::Body::new().kv("why", e.clone()));
                (self.bh90.sz1.led, self.bh90.sz1.led_err) = (None, Some(e));
            }
        }
    }
    /// the list in force grew older than its limit while running: dropped aloud, once
    fn sz1_ledger_age(&mut self) {
        let Some(l) = self.bh90.sz1.led.clone() else { return };
        let (a, max) = (l.age_h(unix_now()), self.bh90.sz1.k.age);
        if a <= max { return; }
        let path = self.bh90.sz1.k.led.clone();
        self.sz1_ledger_set(&path, Err(format!("the list of {} is {a:.1} h old: older than \"{K_AGE}\" {max}", l.day)));
    }

    // ---- a try ----
    /// is it a window this part looks at (the record's own kind decides in the end; this only keeps the other arms' tries out of the maps)
    fn sz1_arm(&self, w: u64) -> bool { matches!(self.x90_kind_name(w), "t2" | "rearm" | "sr1") }
    /// A TRY IS REGISTERED: what its window's tries of this slot are signed with (once per window and slot)
    pub(super) fn sz1_att(&mut self, a: &Att) {
        if self.bh90.sz1.eff.0 == M3::Off || a.x46.probe.is_some() || !self.sz1_arm(a.w) { return; }
        let key = (a.w, a.slot);
        if !self.bh90.sz1.sigs.contains_key(&key) {
            let s = self.sz1_sig(a);
            let g = &mut self.bh90.sz1;
            if s.nm[0].is_some() { g.named += 1; } else { g.no_name += 1; }
            if s.fl_n > 0 { g.fl[0] += 1; g.fl[1] += s.fl[0] as u64; g.fl[2] += s.fl[1] as u64; }
            g.cur.entry(a.mint).or_insert(a.x46.sv);
            g.sigs.insert(key, s); g.sig_q.push_back(key);
            while g.sig_q.len() > KEEP_W { if let Some(o) = g.sig_q.pop_front() { g.sigs.remove(&o); } }
        }
        let g = &mut self.bh90.sz1;
        if g.tries.insert((a.w, a.n), (a.slot, None)).is_none() { g.try_q.push_back((a.w, a.n)); }
        while g.try_q.len() > KEEP { if let Some(o) = g.try_q.pop_front() { g.tries.remove(&o); } }
        if g.cur.len() > 4 * KEEP_W { let live: rustc_hash::FxHashSet<Pk> = g.sigs.values().map(|s| s.mint).collect(); g.cur.retain(|m, _| live.contains(m)); }
    }
    /// the names and the limit state of a try, from the book of real balances as it stands now
    fn sz1_sig(&self, a: &Att) -> Sig {
        let g = &self.bh90.sz1;
        let vl = sz::vl_of(a.lim, a.x46.sv, a.x46.st);
        let mut s = Sig { mint: a.mint, slot: a.slot, vsol: a.x46.sv, vtok: a.x46.st, vl, fr: a.x46.fr as f64, spend: a.x46.spend, nm: [None; 2], pd_n: 0, n_h: 0, why: "", fl_n: 0, fl: [false; 2] };
        let Some(bk) = self.d43.book.as_ref() else { s.why = "no_book"; return s };
        let h: Vec<(Pk, u64)> = bk.top_holders(&a.mint, sz::TOP_N + 1).into_iter().filter(|x| x.0 != self.user).take(sz::TOP_N).collect();
        if h.is_empty() { s.why = if bk.tracked(&a.mint) { "no_holder" } else { "not_in_book" }; return s; }
        let n = sz::name(&h, a.x46.sv, a.x46.st, g.led.as_deref(), sz::PUSH);
        let nm = |i: Option<usize>| i.map(|i| Nm { owner: h[i].0, acct: bk.one_account(&a.mint, &h[i].0).map(|x| x.0), bag: h[i].1 });
        (s.nm, s.pd_n, s.n_h) = ([nm(n.top), nm(n.paid)], n.pd_n, h.len() as u32);
        // the window's live floor set (the wide one first, as the sender takes it): one look, no lock held
        if let Some(c) = ps79_cx2::live_set(a.w).or_else(|| ps68_cx::live_set(a.w)) {
            s.fl_n = c.h.n;
            for i in 0..2 { s.fl[i] = s.nm[i].and_then(|n| n.acct).is_some_and(|k| c.h.f[..(c.h.n as usize).min(c.h.f.len())].iter().any(|f| f.0 == k)); }
        }
        s
    }
    /// what the instruction would read NOW (the book holds every transaction before the one being handled)
    fn sz1_read(&self, s: &Sig, vsol: Option<u64>) -> At {
        let bk = self.d43.book.as_ref();
        let held = |n: &Option<Nm>| n.and_then(|n| bk.map(|b| b.true_balance(&s.mint, &n.owner).unwrap_or(0)));
        At { held: [held(&s.nm[0]), held(&s.nm[1])], vsol }
    }
    /// every trade of a coin we have a try on: the curve after it
    #[inline]
    pub(super) fn sz1_trade(&mut self, t: &pl::Trade) { if let Some(v) = self.bh90.sz1.cur.get_mut(&t.mint) { *v = t.vsol; } }
    /// OUR OWN TRY CAME BACK FAILED (on_arrival, in the feed's order): what the instruction would have read there
    pub(super) fn sz1_failed(&mut self, w: u64, n: u32) {
        let g = &self.bh90.sz1;
        let Some((slot, _)) = g.tries.get(&(w, n)).copied() else { return };
        let Some(s) = g.sigs.get(&(w, slot)).copied() else { return };
        let at = self.sz1_read(&s, g.cur.get(&s.mint).copied());
        if let Some(x) = self.bh90.sz1.tries.get_mut(&(w, n)) { x.1 = Some(at); }
    }
    /// A RECORD OF THE MAIN LOOP (rec()): a landed try, a fill, a sale, a result
    pub(super) fn sz1_rec(&mut self, v: &mut serde_json::Value) {
        if self.bh90.sz1.eff.0 == M3::Off { return; }
        let Some(w) = v["w"].as_u64() else { return };
        let sizes = Sizes([self.bh90.sz1.k.top, sz::MID, sz::LOW]);
        let who = self.bh90.sz1.k.who;
        match v["ev"].as_str() {
            Some("presend_attempt_land") => {
                if v["res"] == "unseen" || v["res"] == "ok" || arm_of(v).is_none() { return; }
                let Some((slot, Some(at))) = v["n"].as_u64().and_then(|n| self.bh90.sz1.tries.get(&(w, n as u32)).copied()) else { return };
                let Some(s) = self.bh90.sz1.sigs.get(&(w, slot)).copied() else { return };
                v["sz1"] = json_of(&s, &at, &sizes, who);
                for i in 0..2 { let c = s.verdict(i, &at, &sizes).map_or(3, |x| x.pair.min(2) as usize); self.bh90.sz1.cnt[i][c].tries += 1; }
            }
            Some("presend_live_fill") => {
                if arm_of(v).is_none() { return; }
                let Some((slot, _)) = v["n"].as_u64().and_then(|n| self.bh90.sz1.tries.get(&(w, n as u32)).copied()) else { return };
                let Some(s) = self.bh90.sz1.sigs.get(&(w, slot)).copied() else { return };
                let (sol_in, tok) = (v["sol_in"].as_u64().unwrap_or(0), v["tokens"].as_u64().unwrap_or(0));
                // the reserve where we landed and the depth, as the plan's table took them (from the fill's own prices)
                let dp = sz::depth_of_fill(sol_in, v["p_entry_pre"].as_f64().unwrap_or(0.0), v["p_entry_post"].as_f64().unwrap_or(0.0), v["lim"].as_f64().unwrap_or(0.0));
                let at = self.sz1_read(&s, dp.map(|x| (x.0 * 1e9).round() as u64));
                let mut j = json_of(&s, &at, &sizes, who);
                if let Some((vv, d)) = dp {
                    j["v"] = r6(vv).into(); j["D"] = r6(d).into();
                    // the same cells by the plan's own formula (its D, the same sold flag): they must be the instruction's
                    for (i, k) in ["top", "paid"].into_iter().enumerate() {
                        let Some(x) = s.verdict(i, &at, &sizes) else { continue };
                        let p = sz::cell_of(x.sold, d);
                        j[k]["cell_plan"] = sz::CELLS[p as usize].into();
                        if i == who as usize { self.bh90.sz1.agree[(p != x.pair) as usize] += 1; }
                    }
                }
                v["sz1"] = j;
                let g = &mut self.bh90.sz1;
                for i in 0..2 { let c = s.verdict(i, &at, &sizes).map_or(3, |x| x.pair.min(2) as usize); g.cnt[i][c].tries += 1; g.cnt[i][c].fills += 1; }
                let first = !g.open.contains_key(&w);
                let o = Open { s, at, sol_in, tok, v: dp.map_or(0.0, |x| x.0), sell: None, one: first };
                if first { g.open.insert(w, o); g.open_q.push_back(w); } else if let Some(x) = g.open.get_mut(&w) { x.one = false; }
                while g.open_q.len() > KEEP_W { if let Some(q) = g.open_q.pop_front() { g.open.remove(&q); } }
            }
            // the position's first sale: what it brought
            Some("presend_live_sell_land") => if let Some(o) = self.bh90.sz1.open.get_mut(&w) { if o.sell.is_none() { o.sell = v["sol"].as_u64(); } },
            Some("presend_live_realized") => {
                let Some(o) = self.bh90.sz1.open.remove(&w) else { return };
                let Some(pnl) = v["pnl"].as_i64().map(|p| p as f64 / 1e9) else { return };
                let one = o.one && v["buys"].as_array().is_none_or(|b| b.len() == 1);
                let mut j = json_of(&o.s, &o.at, &sizes, who);
                j["pnl"] = r6(pnl).into();
                // the paper: only a position of one buy with its sale known (the plan's fill set)
                let f = match (o.sell, one, o.sol_in > 0 && o.tok > 0 && o.v > 0.0) { (Some(sell), true, true) => Some(sz::Fill { s: o.sol_in as f64 / 1e9, tok: o.tok as f64, v: o.v, sell: sell as f64 / 1e9, pnl }), _ => None };
                if f.is_none() { j["no_paper"] = (if !one { "more than one buy" } else if o.sell.is_none() { "no sale record" } else { "no entry prices" }).into(); }
                for (i, k) in ["top", "paid"].into_iter().enumerate() {
                    let x = o.s.verdict(i, &o.at, &sizes);
                    let c = x.map_or(3, |x| x.pair.min(2) as usize);
                    let size = x.map_or(o.s.spend, |x| x.size);
                    let p = f.as_ref().map(|f| sz::pnl_at(f, size as f64 / 1e9));
                    let n = &mut self.bh90.sz1.cnt[i][c];
                    n.rz += 1; n.pnl += pnl;
                    if let Some(p) = p { n.paper[0] += p.0; n.paper[1] += p.1; if j.get(k).is_some() { j[k]["paper"] = r6(p.0).into(); j[k]["paper_cautious"] = r6(p.1).into(); } if i == who as usize { j["paper"] = r6(p.0).into(); j["paper_cautious"] = r6(p.1).into(); } }
                }
                v["sz1"] = j;
            }
            _ => {}
        }
    }

    // ---- the tick, the status ----
    pub(super) fn sz1_tick(&mut self) {
        if self.bh90.sz1.ctl.is_some() { self.sz1_ctl_check(false); }
        if !self.bh90.sz1.used { return; }
        self.sz1_load_take();
        self.sz1_guard_tick();
        if self.bh90.sz1.eff.0 != M3::Off && self.bh90.sz1.status_at.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.bh90.sz1.status_at = Some(Instant::now()); self.sz1_ledger_age(); self.sz1_status_rec(); }
    }
    pub(super) fn sz1_json(&self) -> serde_json::Value {
        let g = &self.bh90.sz1;
        let cells = |i: usize| ["TOP", "MIDDLE", "LOW", "NONE"].into_iter().enumerate().map(|(c, n)| (n.to_string(), g.cnt[i][c].json())).collect::<serde_json::Map<_, _>>();
        let mut j = serde_json::json!({"name": NAME, "mode": g.eff.0.s(), "asked": g.k.mode.s(), "live_refused": g.refused, "who": g.k.who.s(), "sizes": [g.k.top as f64 / 1e9, sz::MID as f64 / 1e9, sz::LOW as f64 / 1e9],
            "rule": {"left": sz::LEFT, "d1": sz::D1 as f64 / 1e9, "d2": sz::D2 as f64 / 1e9, "push": sz::PUSH, "holders": sz::TOP_N},
            "ledger": {"path": g.k.led, "max_age_h": g.k.age, "day": g.led.as_ref().map(|l| l.day.clone()), "paid": g.led.as_ref().map(|l| l.paid.len()), "age_h": g.led.as_ref().map(|l| r6(l.age_h(unix_now()))), "err": g.led_err},
            "top": cells(0), "paid": cells(1), "plan_formula": {"same": g.agree[0], "other": g.agree[1]}, "window_slots": {"named": g.named, "no_name": g.no_name, "with_floors": g.fl[0], "top_is_a_floor": g.fl[1], "paid_is_a_floor": g.fl[2]}, "loads": g.loads, "ctl_errors": g.ctl_errors});
        // the program check: only when it runs (live asked for, or an expected hash written)
        if self.sz1_guard_need() {
            let d = &g.gd;
            j["guard"] = serde_json::json!({"program": b58(&self.cx68.program), "want": d.want.map(|w| gh::hex32(&w)), "sha256": d.info.as_ref().map(|i| i.hex()), "match": d.want.zip(d.info.as_ref()).map(|(w, i)| w == i.sha256),
                "authority": d.info.as_ref().and_then(|i| i.authority.map(|a| b58(&a))), "upgradeable": d.info.as_ref().map(|i| i.upgradeable()), "slot": d.info.as_ref().map(|i| i.slot), "age_s": d.ok_at.map(|t| t.elapsed().as_secs()),
                "poll_s": d.poll, "held": d.held, "reads": d.reads, "fails": d.fails, "err": d.err, "live_no": self.sz1_guard_no()});
        }
        j
    }
    fn sz1_status_rec(&mut self) {
        let mut j = self.sz1_json();
        let g = &self.bh90.sz1;
        let w = g.k.who as usize;
        let c = |n: usize| { let x = &g.cnt[w][n]; format!("{} fills {:+.4} (paper {:+.4} / {:+.4}), {} landed tries", x.fills, x.pnl, x.paper[0], x.paper[1], x.tries) };
        let l = format!("SZ1 status: {}{} | the name: {} | sizes {:.4} / {:.2} / {:.2} | TOP {} | MIDDLE {} | LOW {} | no name {} | list {}", g.eff.0.s().to_uppercase(), if g.refused { " (live REFUSED by this build)" } else { "" }, g.k.who.s(),
            g.k.top as f64 / 1e9, sz::MID as f64 / 1e9, sz::LOW as f64 / 1e9, c(0), c(1), c(2), c(3),
            match (&g.led, &g.led_err) { (Some(l), _) => format!("{}: {} paid, {:.1} h old", l.day, l.paid.len(), l.age_h(unix_now())), (None, Some(e)) => format!("REFUSED ({})", e.chars().take(120).collect::<String>()), _ => "none".into() });
        j["ev"] = "sz1_status".into();
        j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(l);
    }
    /// the filter state's part (None until a key of this part was used)
    pub(super) fn sz1_fs(&self) -> Option<serde_json::Value> {
        let g = &self.bh90.sz1;
        g.used.then(|| {
            let mut j = serde_json::json!({K_MODE: g.eff.0.s(), K_WHO: g.k.who.s(), K_TOP: g.k.top as f64 / 1e9, "ledger": g.led.as_ref().map(|l| l.day.clone())});
            // the expected guard program hash, when one is written (so a change of it moves the switches' fingerprint)
            if let Some(w) = g.gd.want { j[K_GSHA] = serde_json::json!(gh::hex32(&w)); }
            j
        })
    }
    pub(super) fn sz1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.bh90.sz1.used { return None; }
        Some(self.sz1_json())
    }
}

#[cfg(test)]
#[path = "dip104_sz1_tests.rs"]
mod dip104_sz1_tests;
