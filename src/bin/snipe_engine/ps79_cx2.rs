// =====================================================================================================================
// dip79 CROWDEXIT2: the WIDE holder set next to CROWDEXIT (~/sniper-studies/sniper-bigloss-1216/FINDINGS.md 6.2 / 6.3, variant "E1":
// the sell waves that pass CROWDEXIT are made of smaller wallets than its 8 biggest 0.5-3% holders). Owner 16 Dec ~2 AM PKT "go";
// the lead's addition: a hot switch off | log | live. The pure rule is CROWDEXIT's (src/crowdexit.rs), with its own numbers.
//   the set      at a T2 / re-arm try's signing, from the SAME true-balance book CROWDEXIT reads; ours and the window's trigger wallet
//                out (the dev in); ONE ordered list of at most 16 members (arbx::crowdexit::select_wide):
//                  BASE    "crowdexit2_base": "cx" = CROWDEXIT's own set as it is now (its n and band); "band" (default) = nothing
//                  FILL    the biggest holders of crowdexit2_band (0.3 .. 3.0 %) not yet in, until BASE + FILL has crowdexit2_n (16)
//                  RECENT  the crowdexit2_recent (0) MOST RECENT BUYERS holding crowdexit2_recent_band (0.2 .. 3.0 %) not yet in: by
//                          their last buy of the token (the trade detector's book, arrival order made block order) AS OF THE SIGNING
//                          position; a holder that never bought on the curve ranks last
//                floor = crowdexit2_floor (0.9) x the signing balance, per member
//   the verdict  at landing: would_abort = crowdexit2_k (4) or more of ALL members below their floor, OR (crowdexit2_k_a > 0)
//                crowdexit2_k_a or more of the FIRST crowdexit2_n_a members (group A): the two thresholds the guard program v0.5
//                checks in one instruction (v0.4 checks one: going live with a group A is refused until the program takes it)
//   THE STUDY'S VARIANTS: "mixed" (6.4, fits the 12-floor program): "crowdexit2_base": "cx", "crowdexit2_n": 8, "crowdexit2_recent": 4,
//                "crowdexit2_recent_band": [0.2, 3.0], "crowdexit2_k": 3. E1 next to today's rule (needs v0.5): "crowdexit2_base": "cx",
//                "crowdexit2_n": 16, "crowdexit2_band": [0.3, 3.0], "crowdexit2_k": 4, "crowdexit2_k_a": 3, "crowdexit2_n_a": 8
// HOT KEYS (the ledger control file; own reader every ~10 s on the file's mtime). NO dip79 CROWDEXIT2 KEY IN THE FILE = dip78: nothing
// runs (no state, no record, no field, no line, no status / run_end / filter-state part; the sender reads one atomic). A bad value:
// presend_live_ledger_mode {ok: false, key, err, dip79: true} + "PRESEND LIVE LEDGER MODES dip79: "<key>" REFUSED (<why>): the old
// value stays". A change: one presend_live_ledger_mode {ok: true, dip79: {..}, was: {dip79: {..}}} + one line.
//   "crowdexit2": "off" | "log" | "live"     absent = off.
//      log:  T2 / re-arm fill records (presend_live_fill) and presend_attempt_land records with a verdict (a later try that failed
//            ata_exists; a try our guard aborted) get crowdexit2 {name, mode, n, below, would_abort, k, set: [[wallet, sign_pct,
//            land_pct]]} next to crowdexit. No transaction changes.
//      live: log + the check ON CHAIN: a T2 / re-arm try whose WIDE set can fail (>= k members) carries ONE snipe-guard instruction
//            (ASSERT: the slot deadline + the wide set's floors, max_viol k - 1) at index 2, INSTEAD of CROWDEXIT's set / the
//            Lighthouse deadline. The safety rules are CROWDEXIT's: a "live" at the run's FIRST read is HELD at log (write "log",
//            then "live"); going live is VERIFIED FIRST by simulation, nothing sent, fail closed (ps43_guard::verify + the program
//            takes the floors we would carry: `verify`); a try whose wide set has fewer than k members, or a mint with no book
//            snapshot ("crowdexit_nosnap" applies here too), is the try it would be without this key (CROWDEXIT's own set when that is
//            live, else Lighthouse); floors are dropped from the tail when the try would exceed 1,232 bytes, a check that can no
//            longer fail = our guard with the deadline only. Refused with --presend-live-guard set and without the book.
//            "log" / "off" take effect on the next try (the sender reads the switch per try): no restart.
//            WITH CROWDEXIT ALSO LIVE the wide set wins on the try; CROWDEXIT keeps its verdict on every fill in log form
//            (crowdexit.mode "log", crowdexit.guard "crowdexit2"): both stay comparable.
//      The records say what was carried: the try (presend_attempt) crowdexit2 {name, n_floors, max_viol, set, dropped?, cap?,
//      reason?}; the fill / landing verdict carries carried {n_floors, dropped} when the try had the wide set's guard.
//   "crowdexit2_n": 1..16 (16)   "crowdexit2_k": 1..16 (4)   "crowdexit2_floor": 0.5..0.99 (0.9)
//   "crowdexit2_band": [lo, hi] % (0 <= lo < hi <= 100; [0.3, 3.0])   "crowdexit2_base": "band" | "cx" ("band")
//   "crowdexit2_recent": 0..8 (0)   "crowdexit2_recent_band": [lo, hi] % ([0.2, 3.0])
//   "crowdexit2_k_a": 0..15 (0 = no group A)   "crowdexit2_n_a": 1..15 (8)
//   together: crowdexit2_n + crowdexit2_recent <= 16; k <= n + recent; k_a <= n_a (a combination that breaks one is refused whole)
//   "guard_max_floors": 1..16 (12)   THE MOST FLOORS THE GUARD PROGRAM ON CHAIN ACCEPTS (v0.4: 12; after the v0.5 upgrade: write 16,
//      ops/guard/UPGRADE_V05.md). Every CROWDEXIT / CROWDEXIT2 try carries at most this many (the biggest holders first; the rest
//      counted in `dropped`, never a failed try). Raising it above what the program takes cannot break CROWDEXIT (its n <= 12) and is
//      caught for CROWDEXIT2 by the going-live check, which simulates the floors it would carry.
//   The guard program and allowlist are CROWDEXIT's keys ("crowdexit_program", "crowdexit_allowlist"): one program, one answer.
// HOW MANY FLOORS FIT is a matter of BYTES (test dip79_buy_bytes_table): 8 without the buy's lookup table ("buy_alt"), 14 with it,
// 15 when the launch's buyback fee recipient is in the table too; 16 do not fit a v0 transaction next to our buy.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps68_cx::{CxLive, LiveSt};
use arbx::crowdexit as cxr;
use snipe_guard::client as sgc;
use snipe_guard::logic as sgl;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize};

pub const NAME: &str = "CROWDEXIT2";
pub const K_CX2: &str = "crowdexit2";
pub const K_N: &str = "crowdexit2_n";
pub const K_K: &str = "crowdexit2_k";
pub const K_FLOOR: &str = "crowdexit2_floor";
pub const K_BAND: &str = "crowdexit2_band";
pub const K_BASE: &str = "crowdexit2_base";
pub const K_RECENT: &str = "crowdexit2_recent";
pub const K_RBAND: &str = "crowdexit2_recent_band";
pub const K_KA: &str = "crowdexit2_k_a";
pub const K_NA: &str = "crowdexit2_n_a";
pub const K_MAXF: &str = "guard_max_floors";
pub const KEYS: [&str; 11] = [K_CX2, K_N, K_K, K_FLOOR, K_BAND, K_BASE, K_RECENT, K_RBAND, K_KA, K_NA, K_MAXF];
pub const CTL_EVERY: Duration = Duration::from_secs(10);
const Q_MAX: usize = 8;
const SIG_MAX: usize = 50_000;

/// tests: the one test that owns the sender's statics of dip79 (this file's and ps79_alt's) holds this lock ...
#[cfg(test)]
pub static D79_TESTS: Mutex<()> = Mutex::new(());
/// ... and sets this: every PsLive another test builds meanwhile (its `cx2_start` / `alt79_start`) then leaves the statics alone
#[cfg(test)]
pub static TEST_HOLD: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
pub fn test_hold() -> bool { TEST_HOLD.load(Ordering::SeqCst) }
/// tests: the statics' owner for a scope: clean at the start, clean and free again at its end (a failed test included)
#[cfg(test)]
pub struct Hold;
#[cfg(test)]
impl Hold {
    pub fn take() -> Hold { reset_statics(); super::ps79_alt::test_reset(); TEST_HOLD.store(true, Ordering::SeqCst); Hold }
}
#[cfg(test)]
impl Drop for Hold {
    fn drop(&mut self) { reset_statics(); super::ps79_alt::test_reset(); TEST_HOLD.store(false, Ordering::SeqCst); }
}
#[cfg(test)]
fn reset_statics() {
    sets_clear();
    for c in &CX2_N { c.store(0, Ordering::Relaxed); }
    *CARRIED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    CX2_ON.store(false, Ordering::Relaxed);
    MAXF.store(cxr::PROGRAM_FLOORS as usize, Ordering::Relaxed);
}
/// tests (the real sender): window `id`'s live wide set as the main loop would publish it
#[cfg(test)]
pub fn test_live_set(id: u64, x: Option<Arc<CxLive>>) { CX2_ON.store(true, Ordering::Relaxed); sets_put(id, x); }
#[cfg(not(test))]
#[inline]
pub fn test_hold() -> bool { false }

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// one atomic for the sender while CROWDEXIT2 is not live (nothing else is read)
static CX2_ON: AtomicBool = AtomicBool::new(false);
static CX2_SETS: Mutex<Option<FxHashMap<u64, Arc<CxLive>>>> = Mutex::new(None);
/// THE SENDER: window `id`'s live WIDE set (None: CROWDEXIT2 not live, no set that can fail, or not a T2 / re-arm try)
#[inline]
pub fn live_set(id: u64) -> Option<Arc<CxLive>> {
    if !CX2_ON.load(Ordering::Relaxed) { return None; }
    CX2_SETS.lock().unwrap().as_ref().and_then(|m| m.get(&id).cloned())
}
fn sets_put(id: u64, x: Option<Arc<CxLive>>) {
    let mut g = CX2_SETS.lock().unwrap();
    let m = g.get_or_insert_with(FxHashMap::default);
    match x { Some(x) => { m.insert(id, x); } None => { m.remove(&id); } }
}
fn sets_retain(keep: impl Fn(u64) -> bool) { if let Some(m) = CX2_SETS.lock().unwrap().as_mut() { m.retain(|k, _| keep(*k)); } }
fn sets_clear() { *CX2_SETS.lock().unwrap() = None; }

/// "guard_max_floors": the most floors a CROWDEXIT / CROWDEXIT2 try carries (the guard program's own limit on chain)
static MAXF: AtomicUsize = AtomicUsize::new(cxr::PROGRAM_FLOORS as usize);
/// THE SENDER: the floor cap of a guard try (12 unless the key says otherwise)
#[inline]
pub fn max_floors() -> usize { MAXF.load(Ordering::Relaxed) }

/// the sender's counts of tries that carried the WIDE set's guard: [tries, tries with floors, floors summed, tries with floors dropped]
static CX2_N: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
/// the tries that carried the wide set's guard, for the main loop's fill / landing records: signature -> (floors, dropped); bounded
type Carried = (FxHashMap<[u8; 64], (u8, u8)>, VecDeque<[u8; 64]>);
static CARRIED: Mutex<Option<Carried>> = Mutex::new(None);
/// THE SENDER: a try that carried the wide set's guard (nf floors, `dropped` floors dropped for the program's limit / the size)
pub fn note_try(sig: &[u8; 64], nf: usize, dropped: usize) {
    CX2_N[0].fetch_add(1, Ordering::Relaxed);
    if nf > 0 { CX2_N[1].fetch_add(1, Ordering::Relaxed); CX2_N[2].fetch_add(nf as u64, Ordering::Relaxed); }
    if dropped > 0 { CX2_N[3].fetch_add(1, Ordering::Relaxed); }
    let mut g = CARRIED.lock().unwrap();
    let (m, q) = g.get_or_insert_with(Default::default);
    if m.insert(*sig, (nf.min(255) as u8, dropped.min(255) as u8)).is_none() { q.push_back(*sig); }
    while q.len() > SIG_MAX { if let Some(k) = q.pop_front() { m.remove(&k); } }
}
/// did this try carry the wide set's guard -> (floors, dropped)
pub fn carried(sig: &[u8; 64]) -> Option<(u8, u8)> { CARRIED.lock().unwrap().as_ref().and_then(|c| c.0.get(sig).copied()) }
fn tries_n() -> [u64; 4] { [0, 1, 2, 3].map(|i| CX2_N[i].load(Ordering::Relaxed)) }
/// the try's record part (a try that carried the wide set's guard)
pub fn try_json(c: &CxLive, nf: usize, dropped: usize) -> serde_json::Value {
    let mut j = serde_json::json!({"name": NAME, "n_floors": nf, "max_viol": c.g.max_leavers, "set": c.h.n});
    if dropped > 0 { j["dropped"] = dropped.into(); j["cap"] = max_floors().into(); }
    if nf == 0 { j["reason"] = (if max_floors() <= c.g.max_leavers as usize { "cap" } else { "size" }).into(); }
    // the rule the carried floors encode: group A only while it is a real part of them
    let (mv, ga) = ps43_guard::ga_eff(nf, c.g.max_leavers, c.ga);
    if c.ga.is_some() && nf > 0 { j["max_viol"] = mv.into(); if let Some((na, mva)) = ga { j["group_a"] = serde_json::json!({"n": na, "max_viol": mva}); } }
    if c.nosnap { j["nosnap"] = true.into(); }
    j
}

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Debug, PartialEq)]
pub struct Ctl {
    pub mode: Kv<M3>, pub n: Kv<u8>, pub k: Kv<u8>, pub floor: Kv<f64>, pub band: Kv<(f64, f64)>, pub maxf: Kv<u8>,
    pub base_cx: Kv<bool>, pub recent: Kv<u8>, pub rband: Kv<(f64, f64)>, pub k_a: Kv<u8>, pub n_a: Kv<u8>,
    /// CROWDEXIT's own keys (its reader says their errors): the program and the allowlist the wide set's guard uses too
    pub prog: Kv<Pk>, pub al: Kv<Option<Pk>>,
    pub errs: Vec<(&'static str, String)>, pub any: bool,
}
type O<'a> = &'a serde_json::Map<String, serde_json::Value>;
fn kv<T>(o: O, k: &'static str, errs: &mut Vec<(&'static str, String)>, f: impl Fn(&serde_json::Value) -> Result<T, String>) -> Kv<T> {
    match o.get(k) {
        None => Kv::Absent,
        Some(x) if x.is_null() => Kv::Absent,
        Some(x) => match f(x) { Ok(v) => Kv::Val(v), Err(want) => { errs.push((k, format!("\"{k}\": {x} ({want})"))); Kv::Bad } },
    }
}
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut e = Vec::new();
    let n16 = |x: &serde_json::Value| x.as_u64().filter(|n| (1..=cxr::N2_MAX as u64).contains(n)).map(|n| n as u8).ok_or_else(|| format!("an integer 1..{}", cxr::N2_MAX));
    let mode = kv(o, K_CX2, &mut e, |x| x.as_str().and_then(M3::parse).ok_or_else(|| "off | log | live".to_string()));
    let n = kv(o, K_N, &mut e, n16);
    let k = kv(o, K_K, &mut e, n16);
    let floor = kv(o, K_FLOOR, &mut e, |x| x.as_f64().filter(|f| f.is_finite() && (0.5..=0.99).contains(f)).ok_or_else(|| "a fraction 0.5..0.99".to_string()));
    let band_of = |x: &serde_json::Value| {
        let a = x.as_array().filter(|a| a.len() == 2).ok_or("[lo, hi] in % of the supply, 0 <= lo < hi <= 100")?;
        let (lo, hi) = (a[0].as_f64().unwrap_or(-1.0), a[1].as_f64().unwrap_or(-1.0));
        if lo.is_finite() && hi.is_finite() && lo >= 0.0 && lo < hi && hi <= 100.0 { Ok((lo, hi)) } else { Err("[lo, hi] in % of the supply, 0 <= lo < hi <= 100".to_string()) }
    };
    let band = kv(o, K_BAND, &mut e, band_of);
    let rband = kv(o, K_RBAND, &mut e, band_of);
    let base_cx = kv(o, K_BASE, &mut e, |x| match x.as_str() { Some("cx") => Ok(true), Some("band") => Ok(false), _ => Err("band | cx (cx = the set starts with CROWDEXIT's own set)".to_string()) });
    let recent = kv(o, K_RECENT, &mut e, |x| x.as_u64().filter(|n| *n <= cxr::RECENT_MAX as u64).map(|n| n as u8).ok_or_else(|| format!("an integer 0..{}", cxr::RECENT_MAX)));
    let k_a = kv(o, K_KA, &mut e, |x| x.as_u64().filter(|n| *n <= 15).map(|n| n as u8).ok_or_else(|| "an integer 0..15 (0 = no group A)".to_string()));
    let n_a = kv(o, K_NA, &mut e, |x| x.as_u64().filter(|n| (1..=15).contains(n)).map(|n| n as u8).ok_or_else(|| "an integer 1..15".to_string()));
    let maxf = kv(o, K_MAXF, &mut e, |x| x.as_u64().filter(|n| (1..=sgl::MAX_FLOORS as u64).contains(n)).map(|n| n as u8)
        .ok_or_else(|| format!("an integer 1..{}: the floors the guard program on chain accepts (v0.4: 12, v0.5: 16)", sgl::MAX_FLOORS)));
    let any = KEYS.iter().any(|k| o.get(*k).is_some_and(|x| !x.is_null()));
    // CROWDEXIT's program / allowlist: read with its parser (a bad value is its reader's refusal; here: the old value stays)
    let (prog, al) = match ps68_cx::ctl_parse(b) { Ok(c) => (c.prog, c.al), Err(_) => (Kv::Bad, Kv::Bad) };
    Ok(Ctl { mode, n, k, floor, band, maxf, base_cx, recent, rband, k_a, n_a, prog, al, errs: e, any })
}

#[derive(Clone, Debug, Default)]
pub struct Cnt79 {
    pub fills: u64, pub fills_abort: u64, pub lands: u64, pub lands_abort: u64, pub no_set: u64,
    pub guard_aborts: u64, pub verifies: u64,
    /// fills / landings whose try carried the wide set's guard
    pub fills_carried: u64, pub lands_carried: u64,
}

pub struct Cx2 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub held: bool,
    /// the mode in force (log while live is held / verifying / refused)
    pub mode: M3, pub want_live: bool, pub live: LiveSt,
    pub w: cxr::Wide, pub program: Pk, pub allowlist: Option<Pk>,
    /// the composition / group keys were ever in the file (only then they are named in the records / the state)
    pub wide_seen: bool,
    /// "guard_max_floors" in force; named in the records only once the key was in the file
    pub maxf: u8, pub maxf_seen: bool,
    /// window -> its sets (t_ns, set)
    pub sets: FxHashMap<u64, VecDeque<(u64, Arc<cxr::WideSet>)>>,
    /// a registered try -> (its window, its set at signing)
    pub sig: FxHashMap<[u8; 64], (u64, Arc<cxr::WideSet>)>,
    /// a later try's verdict at its own landing position (ata_exists / guard abort), for its land record
    pub land_v: FxHashMap<[u8; 64], serde_json::Value>,
    pub vres: Arc<Mutex<Option<std::result::Result<String, String>>>>,
    pub n: Cnt79, pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Default for Cx2 {
    fn default() -> Cx2 {
        Cx2 { ctl: None, used: false, first_done: false, held: false, mode: M3::Off, want_live: false, live: LiveSt::No, w: cxr::Wide::default(),
            program: arbx::tx::pk(ps68_cx::PROGRAM_DEF), allowlist: None, wide_seen: false, maxf: cxr::PROGRAM_FLOORS, maxf_seen: false, sets: FxHashMap::default(), sig: FxHashMap::default(),
            land_v: FxHashMap::default(), vres: Arc::new(Mutex::new(None)), n: Cnt79::default(), ctl_changes: 0, ctl_errors: 0 }
    }
}
impl Cx2 {
    #[inline]
    pub fn on(&self) -> bool { self.mode != M3::Off }
    pub fn is_live(&self) -> bool { self.live == LiveSt::Live }
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let (w, p) = (&self.w, &self.w.p);
        let mut v: Vec<(&'static str, serde_json::Value)> = vec![(K_CX2, (if self.want_live && self.mode != M3::Off { "live" } else { self.mode.s() }).into()), (K_N, p.n.into()), (K_K, p.k.into()),
            (K_FLOOR, p.floor.into()), (K_BAND, serde_json::json!([p.band.0, p.band.1]))];
        if self.wide_seen {
            v.extend([(K_BASE, (if w.base_cx { "cx" } else { "band" }).into()), (K_RECENT, w.recent.into()), (K_RBAND, serde_json::json!([w.recent_band.0, w.recent_band.1])),
                (K_KA, w.k_a.into()), (K_NA, w.n_a.into())]);
        }
        if self.maxf_seen { v.push((K_MAXF, self.maxf.into())); }
        v
    }
    /// the guard of the live WIDE sets (holders mode, CROWDEXIT2's params, CROWDEXIT's program / allowlist)
    pub fn guard(&self) -> ps43_guard::G43 {
        ps43_guard::G43 { mode: ps43_guard::Mode::Holders, program: self.program, n: self.w.max_members(), theta: self.w.p.floor, max_leavers: cxr::max_viol(self.w.p.k), min_pct: self.w.p.band.0,
            ab: false, allowlist: self.allowlist, max_age_ms: 600_000, curve_deep: None, floor_rearm: true }
    }
    /// group A as the guard instruction takes it: (n_a, max_viol_a); None: one threshold
    pub fn ga(&self) -> Option<(u8, u8)> { (self.w.k_a > 0).then(|| (self.w.n_a, self.w.k_a - 1)) }
    /// the floors a live try carries at most: the set's size under the program's limit
    pub fn carry_max(&self) -> usize { self.w.max_members().min(self.maxf as usize) }
    /// the set in words
    pub fn set_words(&self) -> String {
        let (w, p) = (&self.w, &self.w.p);
        let mut v: Vec<String> = Vec::new();
        if w.base_cx { v.push("CROWDEXIT's own set".into()); }
        v.push(format!("{} the biggest holders of {}%..{}% up to {} members", if w.base_cx { "then" } else { "the" }, p.band.0, p.band.1, p.n));
        if w.recent > 0 { v.push(format!("then the {} most recent buyers holding {}%..{}%", w.recent, w.recent_band.0, w.recent_band.1)); }
        format!("{} (ours and the trigger out, the dev in), floor {} x the signing bag; would_abort = {} or more of all below{}", v.join(", "), p.floor, p.k,
            if w.k_a > 0 { format!(" OR {} or more of the first {} (group A)", w.k_a, w.n_a) } else { String::new() })
    }
    fn live_word(&self) -> String {
        match &self.live { LiveSt::No => String::new(), LiveSt::Verifying => " (live: verifying the guard)".into(), LiveSt::Live => " LIVE ON CHAIN".into(), LiveSt::Refused(e) => format!(" (live REFUSED: {e})") }
    }
    pub fn meaning(&self) -> String {
        match self.mode {
            M3::Off => format!("{NAME} OFF: nothing{}", if self.maxf_seen { format!(" | guard_max_floors {}: a CROWDEXIT try carries at most that many floors", self.maxf) } else { String::new() }),
            m => format!("{NAME} {}{}{}: at each T2 / re-arm try's signing {} -> fill / landing records get crowdexit2 {{...}} next to crowdexit{}",
                m.s().to_uppercase(), if self.held { " [live HELD]" } else { "" }, self.live_word(), self.set_words(),
                if self.want_live { format!(" | live: snipe-guard {} at index 2 (deadline + up to {} floors = min(the set, guard_max_floors {}), max_viol {}{}) on tries whose WIDE set can fail, INSTEAD of CROWDEXIT's set (CROWDEXIT keeps its verdict in log form){}",
                    b58(&self.program), self.carry_max(), self.maxf, cxr::max_viol(self.w.p.k), self.ga().map(|(na, mva)| format!(", group A: the first {na}, max_viol {mva}: needs the guard program v0.5")).unwrap_or_default(),
                    self.allowlist.map(|a| format!(", allowlist {}", b58(&a))).unwrap_or_default()) } else { String::new() }),
        }
    }
}

/// GOING LIVE, the wide set's part of the check (simulation only, nothing sent; fail closed): after ps43_guard::verify (the program is
/// executable, a deadline passes, a late one fails "deadline", two empty floors fail "floors"), an ASSERT with `n` floors of 0 tokens
/// on never-created accounts and max_viol k - 1 must PASS: nobody is below a floor of 0, so it fails only when the program on chain
/// does not take `n` floors (v0.4: "data / n" above 12) or, with a group A (`ga`), does not know the two-threshold form (v0.4: "data /
/// flags"). -> the line for the log
pub async fn verify(rpc: &rpc::Rpc, key: &SigningKey, user: Pk, g: &ps43_guard::G43, n: usize, ga: Option<(u8, u8)>) -> Result<String> {
    ps43_guard::verify(rpc, key, user, g).await?;
    let s = rpc.slot().await.context("getSlot")?;
    let gone = |b: u8| { let mut k = [0u8; 32]; k[0] = 0x5e; k[1] = b; k[31] = 0x02; k };
    let (mv, ga) = ps43_guard::ga_eff(n, g.max_leavers, ga);
    let gd = sgc::Guard { deadline: Some(s + 50), floors: (0..n as u8).map(|i| (gone(i), 0u32)).collect(), max_viol: mv.min(n.saturating_sub(1) as u8), group_a: ga, ..Default::default() };
    let ix = ps43_guard::guard_ix(g.program, &gd, user, g.allowlist);
    let bh = rpc.latest_blockhash().await.map(|x| x.0).unwrap_or([0u8; 32]);
    let msg = build::compile_v0(user, &[build::cu_limit_ix(40_000), ix], bh, &[], &[]).map_err(|e| anyhow::anyhow!(e))?;
    let raw = build::sign(&msg, key);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
    let v = rpc.call("simulateTransaction", serde_json::json!([b64, { "sigVerify": false, "replaceRecentBlockhash": true, "encoding": "base64", "commitment": "processed" }])).await?;
    let (err, cu) = (v["value"]["err"].clone(), v["value"]["unitsConsumed"].as_u64().unwrap_or(0));
    if !err.is_null() {
        let why = err.get("InstructionError").and_then(|x| x.get(1)).and_then(|x| x.get("Custom")).and_then(|c| c.as_u64()).and_then(|c| sgc::decode(c as u32))
            .map(|f| format!(" = {}", ps43_guard::abort_json(&f, 0))).unwrap_or_default();
        bail!("the guard program {} REFUSES {n} floors{} in simulation ({err}{why}): v0.4 takes 12 floors and one threshold; upgrade to v0.5 (ops/guard/UPGRADE_V05.md) or lower \"{K_MAXF}\" / \"{K_N}\"{}",
            b58(&g.program), if ga.is_some() { " with a group A" } else { "" }, if ga.is_some() { format!(" / set \"{K_KA}\" 0") } else { String::new() });
    }
    Ok(format!("snipe-guard {} answers our wallet {} (simulated: deadline pass / late / 2 empty floors / {n} floors{} accepted, {cu} CU incl. the CU-limit ix)", b58(&g.program), b58(&user),
        ga.map(|(na, mva)| format!(" with group A {na} / max_viol {mva}")).unwrap_or_default()))
}

impl PsLive {
    pub(super) fn cx2_start(&mut self) {
        if !test_hold() {
            sets_clear();
            for c in &CX2_N { c.store(0, Ordering::Relaxed); }
            *CARRIED.lock().unwrap() = None;
            CX2_ON.store(false, Ordering::Relaxed);
            MAXF.store(cxr::PROGRAM_FLOORS as usize, Ordering::Relaxed);
        }
        self.cx2 = Cx2 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.cx2_ctl_check(true);
    }
    fn cx2_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); r["dip79"] = r.get("dip79").cloned().unwrap_or(true.into()); r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn cx2_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.cx2.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.cx2.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.cx2.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
                self.cx2_apply(got, &path);
            }
        }
    }
    /// apply the keys
    pub(super) fn cx2_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.cx2.first_done;
        self.cx2.first_done = true;
        // silent until the mode first leaves off, the floor cap is named, or a value is refused: "crowdexit2": "off" alone = dip78
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty() || c.maxf != Kv::Absent) { self.cx2.used = true; }
        if !self.cx2.used { return; }
        for (k, e) in c.errs.clone() {
            self.cx2.ctl_errors += 1;
            self.cx2_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip79: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        if c.maxf != Kv::Absent { self.cx2.maxf_seen = true; }
        if c.base_cx != Kv::Absent || c.recent != Kv::Absent || c.rband != Kv::Absent || c.k_a != Kv::Absent || c.n_a != Kv::Absent { self.cx2.wide_seen = true; }
        let was = self.cx2.state();
        let x = &mut self.cx2;
        fn pick<T: Clone>(v: &Kv<T>, def: T, old: T) -> T { match v { Kv::Absent => def, Kv::Val(x) => x.clone(), Kv::Bad => old } }
        let d = cxr::Wide::default();
        let mut refuse: Vec<(&'static str, String)> = Vec::new();
        let nw = cxr::Wide { p: cxr::Params { k: pick(&c.k, d.p.k, x.w.p.k), n: pick(&c.n, d.p.n, x.w.p.n), floor: pick(&c.floor, d.p.floor, x.w.p.floor), band: pick(&c.band, d.p.band, x.w.p.band) },
            base_cx: pick(&c.base_cx, d.base_cx, x.w.base_cx), recent: pick(&c.recent, d.recent, x.w.recent), recent_band: pick(&c.rband, d.recent_band, x.w.recent_band),
            k_a: pick(&c.k_a, d.k_a, x.w.k_a), n_a: pick(&c.n_a, d.n_a, x.w.n_a) };
        // a combination that breaks a rule is refused WHOLE: the old set stays
        let nw = match nw.check() { Some(why) => { refuse.push((K_N, format!("{why}: the old set stays"))); x.w } None => nw };
        let prog = pick(&c.prog, arbx::tx::pk(ps68_cx::PROGRAM_DEF), x.program);
        let al = pick(&c.al, None, x.allowlist);
        let maxf = pick(&c.maxf, cxr::PROGRAM_FLOORS, x.maxf);
        let key_changed = nw != x.w || prog != x.program || al != x.allowlist || maxf != x.maxf;
        x.w = nw; x.program = prog; x.allowlist = al; x.maxf = maxf;
        MAXF.store(maxf as usize, Ordering::Relaxed);
        // the mode: THE HOLD as the other arms; live needs the book, no --presend-live-guard, then the guard verified
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => if x.want_live { M3::Live } else { x.mode } };
        let mut held_now = false;
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held { want = M3::Log; } }
            Kv::Bad => {}
            _ => x.held = false,
        }
        let no_book = want != M3::Off && self.d43.book.is_none() && !self.cfg.c43.tbal;
        if no_book { refuse.push((K_CX2, "needs the true-balance book (--presend-live-tbal on, or --presend-live-cascade on): CROWDEXIT2 stays off".into())); want = M3::Off; }
        if want == M3::Live && self.cfg.g43.is_some() { refuse.push((K_CX2, "live with --presend-live-guard set (its own holder floors): stays log".into())); want = M3::Log; }
        let x = &mut self.cx2;
        let was_live = x.want_live;
        x.want_live = want == M3::Live;
        x.mode = if want == M3::Live { M3::Log } else { want };
        if x.mode == M3::Off { x.sets.clear(); x.sig.clear(); x.land_v.clear(); }
        // live: (re)verify when it is newly wanted or a guard key changed; anything else leaves live AT ONCE (the next try)
        if x.want_live && (!was_live || key_changed || matches!(x.live, LiveSt::No)) {
            x.live = LiveSt::Verifying;
            CX2_ON.store(false, Ordering::Relaxed);
            sets_clear();
        } else if !x.want_live && x.live != LiveSt::No {
            x.live = LiveSt::No;
            CX2_ON.store(false, Ordering::Relaxed);
            sets_clear();
        }
        if held_now {
            self.cx2_out(false, serde_json::json!({"key": K_CX2, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip79: \"{K_CX2}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        for (k, e) in refuse {
            self.cx2.ctl_errors += 1;
            self.cx2_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip79: \"{k}\" REFUSED ({e})"));
        }
        let now_s = self.cx2.state();
        // "guard_max_floors" joins the state when first named: compare by key
        let old = |k: &str| was.iter().find(|x| x.0 == k).map(|x| x.1.clone()).unwrap_or(serde_json::Value::Null);
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| old(now_s[*i].0) != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.cx2.ctl_changes += 1;
            let obj = |s: &dyn Fn(usize) -> serde_json::Value| serde_json::Value::Object(ch.iter().map(|i| (now_s[*i].0.to_string(), s(*i))).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", now_s[*i].0, old(now_s[*i].0), now_s[*i].1)).collect::<Vec<_>>().join(", ");
            let m = self.cx2.meaning();
            self.cx2_out(true, serde_json::json!({"dip79": obj(&|i| now_s[i].1.clone()), "was": {"dip79": obj(&|i| old(now_s[i].0))}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip79: {what} ({path}) | {m}"));
        }
        if self.cx2.live == LiveSt::Verifying { self.cx2_verify(); }
    }

    /// GOING LIVE: the guard checked by simulation (`verify`: fail closed). The answer is taken in the tick
    fn cx2_verify(&mut self) {
        self.cx2.n.verifies += 1;
        *self.cx2.vres.lock().unwrap() = None;
        let (rpc, key, user, g, res, n, ga) = (self.rpc.clone(), self.key.clone(), self.user, self.cx2.guard(), self.cx2.vres.clone(), self.cx2.carry_max(), self.cx2.ga());
        match tokio::runtime::Handle::try_current() {
            Ok(h) => { h.spawn(async move {
                let r = verify(&rpc, &key, user, &g, n, ga).await.map_err(|e| format!("{e:#}"));
                *res.lock().unwrap() = Some(r);
            }); }
            Err(_) => { *res.lock().unwrap() = Some(Err("no async runtime for the check".into())); }
        }
        self.line(format!("  {NAME}: going live: checking the guard {} for our wallet by simulation (nothing sent; {n} floors); the tries stay as they are until it passes", b58(&self.cx2.program)));
    }
    fn cx2_verified(&mut self) {
        if self.cx2.live != LiveSt::Verifying { return; }
        let Some(r) = self.cx2.vres.lock().unwrap().take() else { return };
        self.cx2_set_verified(r);
    }
    /// (also the tests' hook) the guard check's answer
    pub(super) fn cx2_set_verified(&mut self, r: std::result::Result<String, String>) {
        let now = arbx::feeds::clock::now_ns();
        match r {
            Ok(what) => {
                self.cx2.live = LiveSt::Live;
                self.cx2.mode = M3::Live;
                CX2_ON.store(true, Ordering::Relaxed);
                let ids: Vec<(u64, Pk)> = self.cx2.sets.keys().filter_map(|id| self.wins.get(id).map(|w| (*id, w.mint))).collect();
                for (id, m) in ids { self.cx2_wset(id, &m); }
                self.rec(serde_json::json!({"ev": "crowdexit2_live", "ok": true, "name": NAME, "what": what, "program": b58(&self.cx2.program), "k": self.cx2.w.p.k, "n": self.cx2.w.max_members(),
                    "k_a": self.cx2.w.k_a, "n_a": self.cx2.w.n_a, "max_floors": self.cx2.maxf, "t": now}));
                self.line(format!("  {NAME} LIVE: {what} | T2 / re-arm tries whose wide set can fail carry it (deadline + up to {} floors, abort at {} below{}) instead of CROWDEXIT's set", self.cx2.carry_max(), self.cx2.w.p.k,
                    if self.cx2.w.k_a > 0 { format!(" or {} of the first {}", self.cx2.w.k_a, self.cx2.w.n_a) } else { String::new() }));
            }
            Err(e) => {
                self.cx2.live = LiveSt::Refused(e.chars().take(300).collect());
                self.cx2.mode = M3::Log;
                CX2_ON.store(false, Ordering::Relaxed);
                sets_clear();
                self.rec(serde_json::json!({"ev": "crowdexit2_live", "ok": false, "name": NAME, "err": e, "program": b58(&self.cx2.program), "max_floors": self.cx2.maxf, "t": now}));
                self.line(format!("  {NAME} live REFUSED: the guard check failed ({e}): stays LOG; write \"log\" then \"live\" (or change a crowdexit2 / guard key) to check again"));
            }
        }
    }

    /// the clock: the control file, the live check's answer, forgotten windows out
    pub(super) fn cx2_tick(&mut self) {
        self.cx2_ctl_check(false);
        if !self.cx2.used { return; }
        self.cx2_verified();
        if !self.cx2.sets.is_empty() {
            let gone: Vec<u64> = self.cx2.sets.keys().copied().filter(|id| !self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).collect();
            for id in &gone { self.cx2.sets.remove(id); }
            if !gone.is_empty() && self.cx2.is_live() { let wins = &self.wins; sets_retain(|id| wins.contains_key(&id)); }
        }
    }

    /// A WINDOW'S WIDE SET NOW (its arm, every trade of its mint, every snapshot): the log queue; in live the sender's floors
    pub(super) fn cx2_wset(&mut self, id: u64, mint: &Pk) {
        if !self.cx2.on() || !self.cx68_kind_ok(id) { return; }
        let Some(b) = self.d43.book.as_ref() else { return };
        let trig = self.wins.get(&id).map(|w| w.whale);
        // every holder of the book (the recent part ranks holders down to its band's lower edge); the last buys as the detector has them now
        let det = &self.det;
        let set = cxr::select_wide(&b.top_holders(mint, usize::MAX), &[self.user], trig.as_ref(), &self.cx68.p, &self.cx2.w, |k| det.last_buy_pos(mint, k));
        let t = arbx::feeds::clock::now_ns();
        let q = self.cx2.sets.entry(id).or_default();
        if q.back().is_none_or(|x| *x.1 != set) {
            q.push_back((t, Arc::new(set.clone())));
            while q.len() > Q_MAX { q.pop_front(); }
        }
        if self.cx2.is_live() {
            // as CROWDEXIT's live sets: a snapshot of the mint, or ("crowdexit_nosnap": "on") a mint the book tracked from its create
            let snap = b.snap(mint).is_some();
            let nosnap = !snap && self.cx68.nosnap && b.create_slot(mint).is_some_and(|s| s > 0);
            let live = ((snap || nosnap) && cxr::can_fail_wide(set.m.len(), &self.cx2.w)).then(|| {
                let prog = if self.launches.get(mint).is_some_and(|l| !l.is_create_v2) { *arbx::pda::TOKEN_PROGRAM } else { *arbx::pda::TOKEN_2022 };
                let mut h = ps43_guard::HSet::default();
                for (w, s) in set.m.iter().take(ps43_guard::HCAP) {
                    let acct = b.acct_of(mint, w).unwrap_or_else(|| arbx::pda::ata(w, mint, &prog));
                    h.f[h.n as usize] = (acct, cxr::floor_tokens(*s, self.cx2.w.p.floor), *w);
                    h.n += 1;
                }
                h.why = ps43_guard::WHY_OK;
                h.t_snap = arbx::fast::mono_ns();
                Arc::new(CxLive { g: self.cx2.guard(), h, nosnap, ga: self.cx2.ga() })
            });
            sets_put(id, live);
        }
    }
    /// the armed windows of this tx's mints (after the tx's balances) and a snapshot's mint
    pub(super) fn cx2_exec(&mut self, x: &arbx::feeds::ExecInfo) {
        if !self.cx2.on() { return; }
        let ms: Vec<(u64, Pk)> = x.trades.iter().filter_map(|e| self.armed.get(&e.mint).map(|id| (*id, e.mint))).collect();
        for (id, m) in ms { self.cx2_wset(id, &m); }
    }
    pub(super) fn cx2_mint(&mut self, mint: &Pk) {
        if !self.cx2.on() { return; }
        if let Some(&id) = self.armed.get(mint) { self.cx2_wset(id, mint); }
    }

    /// a registered try: its wide set at its signing (the window's set valid at its send time)
    pub(super) fn cx2_sign(&mut self, a: &Att) {
        if !self.cx2.on() { return; }
        let Some(q) = self.cx2.sets.get(&a.w) else { return };
        let s = q.iter().rev().find(|x| x.0 <= a.t_send).or(q.front()).map(|x| x.1.clone());
        if let Some(s) = s { self.cx2.sig.insert(a.sig, (a.w, s)); }
        if self.cx2.sig.len() > SIG_MAX { self.cx2.sig.clear(); }
    }
    fn cx2_mode_s(&self) -> &'static str { if self.cx2.is_live() { "live" } else { "log" } }
    /// a try's verdict against the book now
    fn cx2_json(&self, sig: &[u8; 64], mint: &Pk) -> Option<(serde_json::Value, bool)> {
        let (_, s) = self.cx2.sig.get(sig)?;
        let b = self.d43.book.as_ref();
        let now = |w: &Pk| b.and_then(|b| b.true_balance(mint, w)).unwrap_or(0);
        let w = &self.cx2.w;
        let v = cxr::verdict_wide(&s.m, now, w);
        let mut j = serde_json::json!({"name": NAME, "mode": self.cx2_mode_s(), "n": v.n, "below": v.below, "would_abort": v.would_abort, "k": cxr::k_all(s.m.len(), w), "set": cxr::set_json(&s.m, now)});
        // the set's parts [BASE, FILL, RECENT] and the group-A threshold, only when the composition keys are in use
        if self.cx2.wide_seen { j["parts"] = serde_json::json!(s.parts); }
        if v.n_a > 0 { j["n_a"] = v.n_a.into(); j["k_a"] = w.k_a.into(); j["below_a"] = v.below_a.into(); }
        if v.would_abort && w.k_a > 0 { j["by"] = (if v.by == 1 { "a" } else { "all" }).into(); }
        if let Some((nf, dropped)) = carried(sig) { j["carried"] = serde_json::json!({"n_floors": nf, "dropped": dropped}); }
        Some((j, v.would_abort))
    }
    /// CROWDEXIT's own verdict on a try that carried the WIDE set's guard: in log form, and it says whose set the guard had
    fn cx2_mark_cx(rec: &mut serde_json::Value, sig: &[u8; 64]) {
        if carried(sig).is_none() { return; }
        if let Some(c) = rec.get_mut("crowdexit").filter(|c| c.is_object()) { c["mode"] = "log".into(); c["guard"] = K_CX2.into(); }
    }
    /// a fill record (T2 / re-arm): the wide verdict at our buy's position (after CROWDEXIT's own field)
    pub(super) fn cx2_fill(&mut self, rec: &mut serde_json::Value, att: &Att, mint: &Pk) {
        if !self.cx2.on() || !self.cx68_kind_ok(att.w) { return; }
        match self.cx2_json(&att.sig, mint) {
            Some((j, ab)) => { self.cx2.n.fills += 1; if ab { self.cx2.n.fills_abort += 1; } if j.get("carried").is_some() { self.cx2.n.fills_carried += 1; } rec["crowdexit2"] = j; }
            // no set at its signing (no true-balance book / no window set yet): said, never a would_abort
            None => { self.cx2.n.no_set += 1; rec["crowdexit2"] = serde_json::json!({"name": NAME, "mode": self.cx2_mode_s(), "n": 0, "below": 0, "would_abort": false,
                "k": self.cx2.w.p.k, "set": [], "why": if self.d43.book.is_none() { "no_book" } else { "no_set" }}); }
        }
        Self::cx2_mark_cx(rec, &att.sig);
    }
    /// a later try that failed ata_exists, or a try OUR guard aborted (either set's): its wide verdict at its own position
    pub(super) fn cx2_land_note(&mut self, sig: &[u8; 64], mint: &Pk, res: &str, err: &str) {
        if !self.cx2.on() { return; }
        let guard = err.contains(":custom:0x") && ps43_guard::sg_l_has(sig);
        if res != "ata_exists" && !guard { return; }
        if let Some((j, _)) = self.cx2_json(sig, mint) { self.cx2.land_v.insert(*sig, j); }
        if self.cx2.land_v.len() > SIG_MAX { self.cx2.land_v.clear(); }
    }
    pub(super) fn cx2_land(&mut self, r: &mut serde_json::Value, sig: &[u8; 64]) {
        if !self.cx2.used { return; }
        if let Some(j) = self.cx2.land_v.remove(sig) {
            self.cx2.n.lands += 1;
            if j["would_abort"] == true { self.cx2.n.lands_abort += 1; }
            if j.get("carried").is_some() {
                self.cx2.n.lands_carried += 1;
                // "floors" = the threshold over all, "floors_a" = group A's (guard v0.5)
                if r.get("guard_abort").is_some_and(|g| g["kind"].as_str().is_some_and(|k| k.starts_with("floors"))) { self.cx2.n.guard_aborts += 1; }
            }
            r["crowdexit2"] = j;
        }
        Self::cx2_mark_cx(r, sig);
        self.cx2.sig.remove(sig);
    }
    pub(super) fn cx2_fs(&self) -> Option<serde_json::Value> {
        self.cx2.used.then(|| serde_json::Value::Object(self.cx2.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()))
    }
    pub(super) fn cx2_status(&self) -> String {
        let x = &self.cx2;
        if !x.used { return String::new(); }
        let n = &x.n;
        let t = tries_n();
        let p = &x.w.p;
        let comp = format!("{}{}{}", if x.w.base_cx { "cx + " } else { "" }, format_args!("top {} in {}..{}%", p.n, p.band.0, p.band.1), if x.w.recent > 0 { format!(" + {} recent in {}..{}%", x.w.recent, x.w.recent_band.0, x.w.recent_band.1) } else { String::new() });
        format!(" | {NAME} {}{}{}: k {}{} of {} floor {} | fills {} would_abort {} | landings {} would_abort {}{}{}",
            x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" }, x.live_word(), p.k, if x.w.k_a > 0 { format!(" (or {} of the first {})", x.w.k_a, x.w.n_a) } else { String::new() }, comp, p.floor, n.fills, n.fills_abort, n.lands, n.lands_abort,
            if x.want_live || t[0] > 0 { format!(" | tries with the wide guard {} (floors on {}, avg {:.1}, dropped {}) guard aborts {}", t[0], t[1], t[2] as f64 / t[1].max(1) as f64, t[3], n.guard_aborts) } else { String::new() },
            if x.maxf_seen { format!(" | guard_max_floors {}", x.maxf) } else { String::new() })
    }
    pub(super) fn cx2_finish(&self) -> Option<serde_json::Value> {
        let x = &self.cx2;
        if !x.used { return None; }
        let n = &x.n;
        let t = tries_n();
        Some(serde_json::json!({"name": NAME, "mode": x.mode.s(), "want_live": x.want_live, "live": match &x.live { LiveSt::No => "no".to_string(), LiveSt::Verifying => "verifying".into(), LiveSt::Live => "live".into(), LiveSt::Refused(e) => format!("refused: {e}") },
            "held": x.held, "keys": serde_json::Value::Object(x.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect()), "guard_max_floors": x.maxf,
            "fills": n.fills, "fills_would_abort": n.fills_abort, "fills_carried": n.fills_carried, "lands": n.lands, "lands_would_abort": n.lands_abort, "lands_carried": n.lands_carried, "no_set": n.no_set,
            "tries": t[0], "tries_with_floors": t[1], "floors_avg": t[2] as f64 / t[1].max(1) as f64, "dropped": t[3], "guard_aborts": n.guard_aborts, "verifies": n.verifies,
            "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}

#[cfg(test)]
#[path = "dip79_cx2_tests.rs"]
mod dip79_cx2_tests;
