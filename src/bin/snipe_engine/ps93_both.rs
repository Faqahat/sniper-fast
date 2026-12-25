// =====================================================================================================================
// dip93 BOTH (24 Dec 2026): SEER GOES LIVE, ONLY WHERE THE RIVALS' RECORDS AGREE. Pre-sent limit buys on a token in the slots where the
// re-trained SEER model (dip90's arm "sr1": src/seer.rs, ps90_sr1.rs) says ON and the listed rivals' record strength is high (dip91's list,
// tap and book: ps91_rec.rs). The pure core is src/both.rs (the landing slots, the record rule and its count, the classes, the runs); the
// live window is BOUNCER's / RECON's machinery (ps90_x.rs: arm index SR1, kind "sr1", RA's send path, guards and exits). Nothing in the
// transaction is new.
//
// WHEN IT RUNS. "sr1" log | live AND ("sr1_need" or another key of this part present, or "sr1": "live" asked). "sr1": "log" with none of
//   these keys = dip92's SEER log byte for byte (its two would-window tracks run on beside this part, unchanged).
// THE RULE and THE CLASSES: src/both.rs. The record half is FAIL-CLOSED here (no list, a stale list, a silent feed: no window), unlike dip91's
//   skip rules, because this arm OPENS risk.
// THE CLOCK: at the end of sr1_exec (END of on_exec: behind the tx's T2 / RA decisions and sends): landing slot L is looked at once SEER has
//   decided the tokens that traded in slot L-2 (its clock is at L-1) and again when our slot clock reaches L (late tries).
// WHO GOES FIRST on a token: T2 / RA (their arm ends this arm's live window: x90_take_over; this arm never arms where one of theirs runs). Never
//   two windows.
// NEVER LIVE TOGETHER WITH RECON (dip92): both follow the same rivals. While "sr1": "live" is asked for, "rec1": "live" is refused aloud and held
//   at log (rec1_yield), whichever came first; RECON's running live windows end at once.
// THE KILL MARK (REDTEAM's): the common paper counts, over this arm's would-windows, the value per paper fill with our SOL in place of the first
//   buys behind us, and says "dead" / "passed" once on the first sr1_kill_fills fills (paper_online::Kill; its row's "kill"; record paper_kill).
// WHERE WE LANDED: every slot's numbers carry the slot clock they were decided at (dec_slot: a slot ahead or in the slot itself); a landed try's
//   slot against the slot it was sent for: sr1_both_land per live window, "late" on the fill and the result, the totals in the status.
// THE LIVE WINDOW stays with the sender sr1_cap (3) slots behind its last ON slot; THE SENDER SENDS ONLY IN APPROVED SLOTS (`Appr`: a
//   lock-free ring of slots with their numbers), and never once the window has ended.
// A TRY OF AN ENDED STATE-ARM WINDOW IS NEVER SENT (all three arms): the sender takes a pass's due tries first and asks the registry (ps90_x)
//   then; a window that ended in between was unknown there and its try went out as a plain re-arm try. dip92 closed that for RECON; the
//   ring of ended window ids here (`BothSh::ended_put`, written BEFORE the registry forgets the window) closes it for BOUNCER and SEER.
// THE MODEL FILE is read again when "sr1_model" / "sr1_model_sha256" change in the control file (every "sr1" log / live run, also without this
//   part's keys): on a loader thread; swapped in only when its sha256, input list and self test are right; else refused aloud and the old
//   model stays. sr1_thr / sr1_log_thr written with new model keys wait for that model (a threshold belongs to its model).
// THE MODEL'S AGE: live sends only while the model is younger than sr1_model_max_age_h; its date = "trained_to" in the file, else the oldest
//   of "made" (else the file's mtime) and the end of its newest training tape ("training": the run's start + 24 h). Older, no date (the
//   embedded model) or empty SEER tables = `hold`: the arm acts as log, said aloud (record sr1_model_state, a line, an alert); a fresh model
//   ends the hold.
//
// KEYS (the ledger control file; absent = default): sr1_need "both" | "seer" | "rec" · sr1_allow_single false (live with "seer" / "rec" is refused
//   without it) · sr1_rec_w2 2.0 · sr1_rec_min 0.026 · sr1_rec_max_slots 120 (record-on slots a token) · sr1_rec_idle_slots 150 ·
//   sr1_rec_max_vsol 114.5 · sr1_land_slots 3 · sr1_model_max_age_h 36 · sr1_kill_fills 60 · sr1_kill_avg 0.010 · sr1_kill_prev (the "carry" of an
//   earlier run's kill mark) · SEER's own: sr1_thr, sr1_model, ... · the state arms' common keys with
//   this part's defaults: sr1_size 0.49, sr1_limit 0.12, sr1_cap 3, sr1_k (the re-arm's), sr1_max_windows 4, sr1_cooldown 2, sr1_max_fills 80,
//   sr1_fee_cap 0.3, sr1_loss_cap 0.5, sr1_rivalgate off, sr1_botdepth off, sr1_exit_slots / sr1_exit_ms / sr1_max_vsol / sr1_max_age absent.
// RECORDS: sr1_both_land; sr1_both_arm / sr1_both_skip / sr1_both_window_end (with every used slot's numbers; the common paper's arm "both" reads it) /
//   sr1_both_status + "BOTH status:" each minute; run_end dip90_seer.both. On presend_attempt / _fill / _realized of a "kind": "sr1" window:
//   "sr1": {cls, st, score, r2, r5, str}: the numbers of the try's slot (a fill's and a result's: the filling try's).
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps90_x::{NoArm, XKeys, XW, REC1, SR1};
use arbx::both::{Cls, Core, Look, Need, No, Params, Run, CLS, NAME};
use arbx::recon as rc;
use arbx::seer as sr;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

pub const K_NEED: &str = "sr1_need";
pub const K_SINGLE: &str = "sr1_allow_single";
pub const K_W2: &str = "sr1_rec_w2";
pub const K_RMIN: &str = "sr1_rec_min";
pub const K_RMAX: &str = "sr1_rec_max_slots";
pub const K_IDLE: &str = "sr1_rec_idle_slots";
pub const K_RVS: &str = "sr1_rec_max_vsol";
pub const K_LAND: &str = "sr1_land_slots";
pub const K_AGE: &str = "sr1_model_max_age_h";
/// the paper's kill mark (REDTEAM): fills, the cautious average per fill (SOL) at or below which the arm is dead, earlier runs' sums
pub const K_KN: &str = "sr1_kill_fills";
pub const K_KM: &str = "sr1_kill_avg";
pub const K_KP: &str = "sr1_kill_prev";
pub const KEYS: [&str; 12] = [K_NEED, K_SINGLE, K_W2, K_RMIN, K_RMAX, K_IDLE, K_RVS, K_LAND, K_AGE, K_KN, K_KM, K_KP];
/// the reason of a live refused because the other rival-following arm is asked live
pub const ONE: &str = "one_rival_arm";
pub const SK_OFF: &str = "sr1_off";
pub const SK_ENDED: &str = "x90_ended";
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const RETIRE_SLOTS: u64 = 2048;
/// live windows whose slots' numbers are kept (for a late try, fill, result)
const KEEP_WS: usize = 512;

pub fn check_own(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match k {
        K_NEED => x.as_str().and_then(Need::parse).map(|_| ()).ok_or_else(|| "both | seer | rec".into()),
        K_SINGLE => x.as_bool().map(|_| ()).ok_or_else(|| "true | false".into()),
        K_W2 => f(0.0, 100.0), K_RMIN => f(0.0, 10.0), K_RMAX => i(1, 100_000), K_IDLE => i(1, 1_000_000), K_RVS => f(30.0, 120.0), K_LAND => i(1, 10), K_AGE => f(0.1, 10_000.0),
        K_KN => i(1, 100_000), K_KM => f(-1.0, 1.0),
        K_KP => x.as_array().filter(|a| a.len() == 5 && a.iter().all(|y| y.as_f64().is_some_and(f64::is_finite)) && [0, 3, 4].iter().all(|i| a[*i].as_f64().unwrap() >= 0.0)).map(|_| ()).ok_or_else(|| "the \"carry\" list of an earlier run's kill mark: 5 numbers".into()),
        _ => Err("unknown".into()),
    }
}
/// this part's defaults of the state arms' common keys (dip92 RECON's caps, the frozen arm's size and limit)
pub fn xkeys() -> XKeys { XKeys { size: 490_000_000, rg_run: false, max_fills: 80, fee_cap: 300_000_000, loss_cap: 500_000_000, ..XKeys::defaults(3) } }

// ---------------------------------------------------------------------------------------------------------------- the sender's view
const APPR: usize = 8;
/// the slots the main loop approved for a live window, with their numbers; an ended window's is closed for good
#[derive(Debug, Default)]
pub struct Appr { s: [AtomicU64; APPR], v: [[AtomicU64; 7]; APPR], closed: AtomicBool }
impl Appr {
    pub fn approve(&self, n: &No) {
        let i = (n.slot % APPR as u64) as usize;
        self.s[i].store(0, Ordering::Release);
        for (c, x) in self.v[i].iter().zip([n.score.to_bits(), n.r2.to_bits(), n.r5.to_bits(), n.str_.to_bits(), n.st, n.cls as u64, n.dec]) { c.store(x, Ordering::Release); }
        self.s[i].store(n.slot, Ordering::Release);
    }
    pub fn close(&self) { self.closed.store(true, Ordering::Release); }
    #[inline]
    pub fn ok(&self, slot: u64) -> bool { slot != 0 && !self.closed.load(Ordering::Acquire) && self.s[(slot % APPR as u64) as usize].load(Ordering::Acquire) == slot }
    /// an approved slot's numbers (None: not approved, or overwritten while they were read)
    pub fn get(&self, slot: u64) -> Option<No> {
        let i = (slot % APPR as u64) as usize;
        if slot == 0 || self.s[i].load(Ordering::Acquire) != slot { return None; }
        let g = |j: usize| self.v[i][j].load(Ordering::Acquire);
        let n = No { slot, score: f64::from_bits(g(0)), r2: f64::from_bits(g(1)), r5: f64::from_bits(g(2)), str_: f64::from_bits(g(3)), st: g(4), cls: Cls::from_u(g(5))?, dec: g(6) };
        (self.s[i].load(Ordering::Acquire) == slot).then_some(n)
    }
}
/// ended state-arm windows the sender still refuses by name (ids only grow; a pass of the sender is a few ms)
const ENDED: usize = 64;
/// the sender <-> main loop part (psctl47::Sh47's field)
pub struct BothSh { /// SEER's live windows and the last ENDED ended ones (closed)
    pub wins: std::sync::RwLock<FxHashMap<u64, Arc<Appr>>>, /// due tries in slots that were not approved; of a state arm's ended window
    pub off: AtomicU64, pub late: AtomicU64, /// how many windows `wins` ever got (0: SEER had none, nothing is read)
    n: AtomicUsize, ended: [AtomicU64; ENDED], ei: AtomicUsize }
impl Default for BothSh { fn default() -> BothSh { BothSh { wins: Default::default(), off: AtomicU64::new(0), late: AtomicU64::new(0), n: AtomicUsize::new(0), ended: std::array::from_fn(|_| AtomicU64::new(0)), ei: AtomicUsize::new(0) } } }
impl BothSh {
    /// a state arm's window ended: written before the registry forgets it
    pub fn ended_put(&self, id: u64) { let i = self.ei.load(Ordering::Relaxed); self.ended[i % ENDED].store(id, Ordering::Release); self.ei.store(i + 1, Ordering::Release); }
    #[inline]
    pub fn has_ended(&self, id: u64) -> bool { self.ei.load(Ordering::Acquire) != 0 && self.ended.iter().any(|x| x.load(Ordering::Acquire) == id) }
    fn put(&self, id: u64) { self.wins.write().unwrap_or_else(|e| e.into_inner()).insert(id, Arc::new(Appr::default())); self.n.fetch_add(1, Ordering::Release); }
    fn close(&self, id: u64) {
        let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = g.get(&id) { a.close(); }
        while g.len() > ENDED { let Some(o) = g.iter().filter(|x| x.1.closed.load(Ordering::Relaxed)).map(|x| *x.0).min() else { break }; g.remove(&o); }
    }
    fn get(&self, id: u64) -> Option<Arc<Appr>> { self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).cloned() }
}
/// why a due try of the re-arm-path window `w` must not go out in `slot` (None: it may). `x`: the state arms' registry on it, asked just before
#[inline]
pub fn send_no(g: &BothSh, w: u64, slot: u64, x: Option<XW>) -> Option<&'static str> {
    let sx = x.is_some_and(|x| x.arm as usize == SR1);
    // SEER's windows are known here too, live and ended: one the registry no longer (or not yet) knows is judged by its approvals all the same
    if sx || g.n.load(Ordering::Acquire) != 0 {
        match g.wins.read().unwrap_or_else(|e| e.into_inner()).get(&w).map(|a| a.ok(slot)) { Some(true) => return None, None if !sx => {} _ => { g.off.fetch_add(1, Ordering::Relaxed); return Some(SK_OFF); } }
    }
    if x.is_none() && g.has_ended(w) { g.late.fetch_add(1, Ordering::Relaxed); return Some(SK_ENDED); }
    None
}
/// the attempt record of a state arm's try: SEER's gets its slot's numbers (nothing for the other arms)
pub fn att_rec(g: &BothSh, rec: &mut serde_json::Value, w: u64, slot: u64) { if let Some(n) = g.get(w).and_then(|a| a.get(slot)) { rec["sr1"] = no_json(&n); } }

fn r7(x: f64) -> serde_json::Value { if x.is_finite() { serde_json::json!((x * 1e7).round() / 1e7) } else { serde_json::Value::Null } }
fn r1(x: f64) -> f64 { (x * 10.0).round() / 10.0 }
pub fn no_json(n: &No) -> serde_json::Value {
    serde_json::json!({"cls": n.cls.s(), "slot": n.slot, "dec_slot": n.dec, "st": if n.st == 0 { None } else { Some(n.st) }, "score": if n.score.is_finite() { Some(n.score) } else { None }, "r2": r7(n.r2), "r5": r7(n.r5), "str": r7(n.str_)})
}

// ---------------------------------------------------------------------------------------------------------------- the model's date
/// days since 1970-01-01 of a civil date
fn civil(y: i64, m: i64, d: i64) -> i64 { let y = if m <= 2 { y - 1 } else { y }; let era = y.div_euclid(400); let yoe = y - era * 400; let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468 }
fn hms(y: &str, mo: &str, d: &str, h: &str, mi: &str, s: &str) -> Option<f64> {
    let n = |x: &str| x.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(y)?, n(mo)?, n(d)?, n(h)?, n(mi)?, n(s)?);
    ((2020..2100).contains(&y) && (1..=12).contains(&mo) && (1..=31).contains(&d) && (0..24).contains(&h) && (0..60).contains(&mi) && (0..=60).contains(&s)).then(|| (civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s) as f64)
}
/// a time as the model files write it: unix seconds | a tape run "run_YYYYMMDD_HHMM" (UTC) | "YYYY-MM-DD[T ]HH:MM[:SS][Z]" (UTC). None: not a time
pub fn when(v: &serde_json::Value) -> Option<f64> {
    if let Some(x) = v.as_f64() { return (x > 1.6e9 && x < 4.0e9).then_some(x); }
    let s = v.as_str()?.trim();
    if let Some(r) = s.strip_prefix("run_") { if r.len() == 13 && r.is_ascii() && r.as_bytes()[8] == b'_' { return hms(&r[..4], &r[4..6], &r[6..8], &r[9..11], &r[11..13], "0"); } return None; }
    let s = s.strip_suffix('Z').unwrap_or(s);
    if !s.is_ascii() || s.len() < 16 || !matches!(s.as_bytes()[10], b'T' | b' ') { return None; }
    let sec = if s.len() >= 19 { &s[17..19] } else { "0" };
    if s.len() > 16 && (s.len() < 19 || s.as_bytes()[16] != b':' || !(s.len() == 19 || s.as_bytes()[19] == b'.')) { return None; }
    if s.as_bytes()[4] != b'-' || s.as_bytes()[7] != b'-' || s.as_bytes()[13] != b':' { return None; }
    hms(&s[..4], &s[5..7], &s[8..10], &s[11..13], &s[14..16], sec)
}
/// the hours of data one tape run holds at most (a new one starts every day)
const RUN_S: f64 = 86_400.0;
/// THE DATE OF A MODEL FILE: up to when its training data goes: "trained_to"; else the OLDEST of "made" (else the file's mtime) and the end of
/// the newest training tape ("training": "run_A .. run_B": B + 24 h): a copy or a re-made file does not make old data young. A "trained_to" /
/// "made" that is there and is no time: no date (the live arm is held)
pub fn model_date(j: &serde_json::Value, mtime: Option<f64>) -> Option<(f64, &'static str)> {
    let has = |k: &str| j.get(k).filter(|x| !x.is_null());
    if let Some(x) = has("trained_to") { return when(x).map(|t| (t, "trained_to")); }
    let made = match has("made") { Some(x) => Some((when(x)?, "made")), None => mtime.map(|t| (t, "mtime")) };
    let tape = j["training"].as_str().and_then(|s| s.rsplit("..").next()).and_then(|s| when(&serde_json::json!(s.trim()))).map(|t| (t + RUN_S, "training"));
    match (made, tape) { (Some(a), Some(b)) => Some(if b.0 < a.0 { b } else { a }), (a, b) => a.or(b) }
}
fn unix(t: std::time::SystemTime) -> Option<f64> { t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs_f64()) }
/// a model file read, checked and dated (on a loader thread)
pub struct Fresh { pub model: sr::Model, pub date: Option<(f64, &'static str)> }
pub fn read_model(path: &str, sha: &str) -> std::result::Result<Fresh, String> {
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let model = sr::Model::from_bytes(&b, sha).map_err(|e| format!("{path}: {e}"))?;
    let mt = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(unix);
    let date = serde_json::from_slice::<serde_json::Value>(&b).ok().and_then(|j| model_date(&j, mt));
    Ok(Fresh { model, date })
}
/// the loader's answer to a changed model key: the model for the records and the one for the core
pub struct Swap { keys: (String, String), res: std::result::Result<(Fresh, sr::Model), String>, ms: f64 }

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
/// the paper's kill mark (the paper counts: paper_online::Kill; these are its keys)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kill { pub n: u64, pub mark: f64, pub prev: [f64; 5] }
impl Default for Kill { fn default() -> Kill { Kill { n: 60, mark: 0.010, prev: [0.0; 5] } } }
impl Kill { pub fn json(&self) -> serde_json::Value { serde_json::json!({"n": self.n, "mark": self.mark, "prev": self.prev}) } }
/// WHERE WE LANDED against where we wanted: a live window's tries (each was sent for its slot: the wanted one)
#[derive(Clone, Debug)]
pub struct Ld { pub mint: Pk, pub tries: u32, /// the first try's slot; (wanted, landed, index, filled) of the landed ones
    pub t0: u64, pub lands: Vec<(u64, u64, Option<u64>, bool)>, /// the clock when the window ended
    pub end: Option<u64> }
/// landed - wanted, as counted: 0, 1, 2, 3 or more slots late
fn late_i(want: u64, at: u64) -> usize { at.saturating_sub(want).min(3) as usize }
/// slots behind a window's end until its landings are complete (a try is dead long before)
const LAND_WAIT: u64 = 40;
/// one class's totals of the run
#[derive(Clone, Debug, Default)]
pub struct CCnt { pub used: u64, pub tries: u64, pub failed: u64, pub fee_failed: u64, pub fills: u64, pub realized: i64, pub realized_n: u64 }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub arms: u64, pub skips: BTreeMap<&'static str, u64>, pub ends: BTreeMap<&'static str, u64>, pub c: [CCnt; 3], pub no_curve: u64, pub slots: u64, pub open_loop: u64, pub retired: u64,
    /// used slots decided a slot ahead / in the slot itself; landed tries (failed, filled) by slots late; windows by their first landed try's slots
    /// behind the first wanted slot; landed tries whose landing slot was itself approved
    pub lead: [u64; 2], pub late: [[u64; 4]; 2], pub first: [u64; 4], pub land_on: u64 }
#[derive(Default)]
pub struct Bo {
    /// the part runs (see WHEN IT RUNS); it ran in this run
    pub on: bool, pub used: bool,
    pub p: Params, pub single: bool, pub max_age_h: f64, pub kill: Kill,
    pub core: Option<Core>,
    /// (SEER's clock, our slot clock) at the last look
    pub(super) clock: (u64, u64), toks: Vec<Pk>, dbuf: Vec<sr::Dec>, ends: Vec<(Pk, Run)>, last_retire: u64, last_status: Option<Instant>,
    /// run -> its live window; a live window's used slots; its class (its first slot's, then its filling try's)
    lw: FxHashMap<u64, u64>, ws: FxHashMap<u64, Vec<No>>, wq: VecDeque<u64>, wcls: FxHashMap<u64, Cls>, ld: BTreeMap<u64, Ld>,
    /// the model in use: its date; why live acts as log (None: nothing); what was said last
    pub date: Option<(f64, &'static str)>, pub hold: Option<&'static str>, hold_said: Option<(Option<&'static str>, bool)>, hold_at: Option<Instant>,
    /// a model asked for in the control file that is not the one in use, the thresholds written with it, the loader
    pub want: Option<(String, String)>, pub want_thr: Option<(f64, f64)>, busy: bool, rx: Arc<Mutex<Option<Swap>>>, tried: Option<(String, String, Option<std::time::SystemTime>)>, pub swaps: u64, pub swap_errs: u64,
    pub n: Cnt, pub us_slot: Ring,
    /// THE TESTS ONLY: the unix time the model's age is measured at
    pub t_fix: Option<f64>,
    /// THE TESTS ONLY: decisions applied after SEER's own at the next slot end
    #[cfg(test)]
    pub t_say: Vec<sr::Dec>,
    /// THE TESTS ONLY: every decision of SEER's core, kept for the replay's comparison
    #[cfg(test)]
    pub t_decs: Option<Vec<sr::Dec>>,
}
impl Bo { pub fn new() -> Bo { Bo { max_age_h: MAX_AGE_H, ..Bo::default() } } }
pub const MAX_AGE_H: f64 = 36.0;

/// does the control file name a key of this part
pub fn any_key(vals: &[(String, Kv<serde_json::Value>)]) -> bool { vals.iter().any(|v| KEYS.contains(&v.0.as_str()) && v.1 != Kv::Absent) }

impl PsLive {
    // ---- the keys (called from sr1_apply) ----
    /// the part's own keys into the state: absent = default, a value = it, a refused one = the old value
    pub(super) fn b93_keys(&mut self, vals: &[(String, Kv<serde_json::Value>)]) {
        let old = (self.sr1.b.p, self.sr1.b.single, self.sr1.b.max_age_h, self.sr1.b.kill);
        let (mut p, mut single, mut age, mut kill) = (Params::default(), false, MAX_AGE_H, Kill::default());
        for (k, v) in vals {
            match (k.as_str(), v) {
                (_, Kv::Absent) => {}
                (K_NEED, Kv::Val(j)) => p.need = j.as_str().and_then(Need::parse).unwrap(), (K_NEED, Kv::Bad) => p.need = old.0.need,
                (K_SINGLE, Kv::Val(j)) => single = j.as_bool().unwrap(), (K_SINGLE, Kv::Bad) => single = old.1,
                (K_W2, Kv::Val(j)) => p.w2 = j.as_f64().unwrap(), (K_W2, Kv::Bad) => p.w2 = old.0.w2,
                (K_RMIN, Kv::Val(j)) => p.rec_min = j.as_f64().unwrap(), (K_RMIN, Kv::Bad) => p.rec_min = old.0.rec_min,
                (K_RMAX, Kv::Val(j)) => p.max_slots = j.as_u64().unwrap() as u32, (K_RMAX, Kv::Bad) => p.max_slots = old.0.max_slots,
                (K_IDLE, Kv::Val(j)) => p.idle = j.as_u64().unwrap(), (K_IDLE, Kv::Bad) => p.idle = old.0.idle,
                (K_RVS, Kv::Val(j)) => p.vmax = (j.as_f64().unwrap() * 1e9).round() as u64, (K_RVS, Kv::Bad) => p.vmax = old.0.vmax,
                (K_LAND, Kv::Val(j)) => p.land = j.as_u64().unwrap(), (K_LAND, Kv::Bad) => p.land = old.0.land,
                (K_AGE, Kv::Val(j)) => age = j.as_f64().unwrap(), (K_AGE, Kv::Bad) => age = old.2,
                (K_KN, Kv::Val(j)) => kill.n = j.as_u64().unwrap(), (K_KN, Kv::Bad) => kill.n = old.3.n,
                (K_KM, Kv::Val(j)) => kill.mark = j.as_f64().unwrap(), (K_KM, Kv::Bad) => kill.mark = old.3.mark,
                (K_KP, Kv::Val(j)) => kill.prev = std::array::from_fn(|i| j[i].as_f64().unwrap()), (K_KP, Kv::Bad) => kill.prev = old.3.prev,
                _ => {}
            }
        }
        let b = &mut self.sr1.b;
        b.p = p; b.single = single; b.max_age_h = age; b.kill = kill;
        if let Some(c) = b.core.as_mut() { c.p = p; }
    }
    pub(super) fn b93_put(&self, j: &mut serde_json::Value) {
        let (b, p) = (&self.sr1.b, &self.sr1.b.p);
        j[K_NEED] = p.need.s().into(); j[K_SINGLE] = b.single.into(); j[K_W2] = p.w2.into(); j[K_RMIN] = p.rec_min.into(); j[K_RMAX] = p.max_slots.into(); j[K_IDLE] = p.idle.into();
        j[K_RVS] = (p.vmax as f64 / 1e9).into(); j[K_LAND] = p.land.into(); j[K_AGE] = b.max_age_h.into();
        j[K_KN] = b.kill.n.into(); j[K_KM] = b.kill.mark.into(); j[K_KP] = b.kill.prev.to_vec().into();
    }
    /// why "sr1": "live" cannot be in this run / with these keys: (the reason, short)
    pub(super) fn b93_live_no(&self) -> Option<(String, &'static str)> {
        if self.cfg.dry && !self.x90.dry_live { return Some(("live in a dry run".into(), "a dry run")); }
        if !self.cfg.rearm.on { return Some(("live needs --presend-live-rearm on".into(), "its window is a re-arm-path window: --presend-live-rearm on was not given")); }
        if self.sr1.b.p.need != Need::Both && !self.sr1.b.single {
            return Some((format!("live with \"{K_NEED}\": \"{}\" needs \"{K_SINGLE}\": true (the evidence is for both rules together)", self.sr1.b.p.need.s()), "one rule alone is not the tested arm"));
        }
        None
    }
    /// ONE RIVAL-FOLLOWING ARM: is BOTH's live asked for? `ask`: by the control file RECON's keys come from (else by what runs; SEER's keys are
    /// read again first: one edit may switch BOTH off and RECON on)
    pub(super) fn b93_one(&mut self, ask: bool) -> bool {
        if !ask && self.sr1_mode() == M3::Live { self.sr1_ctl_check(true); }
        ask || self.sr1_mode() == M3::Live
    }
    /// RECON and BOTH follow the same rivals: never both live. BOTH is the one that runs; RECON acts as log, HELD: "rec1" must read something
    /// else first (a later edit of "sr1" alone never starts RECON). `ran`: RECON was live until now
    pub(super) fn rec1_yield(&mut self, path: &str, ran: bool) {
        let x = &mut self.x90.arms[REC1];
        let new = ran || !x.held;
        x.held = true; x.mode = M3::Log;
        if ran { self.x90_end_live(REC1, ONE); }
        if ran { self.rec1_out(true, serde_json::json!({"dip92": {"rec1": "log"}, "was": {"dip92": {"rec1": "live"}}, "why": ONE, "path": path}), "  *** RECON WAS LIVE AND GOES TO LOG: BOTH (\"sr1\") is asked live ***".into()); }
        self.rec1_out(false, serde_json::json!({"key": "rec1", "err": ONE, "kept": "log", "path": path}),
            "  *** PRESEND LIVE LEDGER MODES dip93: \"rec1\" live REFUSED: RECON AND BOTH ARE NEVER LIVE TOGETHER (they follow the same rivals; \"sr1\" is asked live): BOTH is the one, RECON stays log until \"rec1\" reads \"log\" and then \"live\" with \"sr1\" not live ***".into());
        if new { self.alert(arbx::alerts::Level::Warning, "dip_one_rival_arm", "rec1", "✋", "RECON stays log: BOTH is asked live, never both", arbx::alerts::format::Body::new().kv("rec1", "log (held)".to_string()).kv("sr1", self.sr1_mode().s().to_string())); }
    }
    /// the mode and the keys are set: the core, SEER's decision output and the record sums follow
    pub(super) fn b93_sync(&mut self, path: &str) {
        let on = self.sr1.b.on && self.sr1_mode() != M3::Off;
        if on && self.sr1.b.core.is_none() { self.sr1.b.core = Some(Core::new(self.sr1.b.p)); self.sr1.b.used = true; self.sr1.b.clock = (0, 0); }
        if !on && self.sr1.b.core.is_some() { self.b93_end_all("stopped"); self.sr1.b.core = None; }
        if let Some(c) = self.sr1.core.as_mut() { if on != c.decs.is_some() { c.decs = on.then(Vec::new); } }
        self.recs_need(path);
        self.b93_hold(true);
    }
    /// the record sums (dip91's list, tap and book) and the "behind" rings run while RECON or this part does
    pub(super) fn recs_need(&mut self, path: &str) {
        let need = self.rec1_mode() != M3::Off || self.sr1.b.core.is_some();
        self.bh90.force = need;
        self.rec91_need(need, path);
    }
    /// the start: SEER's keys were read before dip91's part was made: say again what it must run
    pub(super) fn b93_start(&mut self) { if self.sr1.b.core.is_some() { let p = self.sr1.ctl.as_ref().map(|c| c.0.clone()).unwrap_or_default(); self.recs_need(&p); } }
    pub(super) fn b93_meaning(&self) -> String {
        let (x, b) = (&self.x90.arms[SR1], &self.sr1.b);
        let p = &b.p;
        let what = match p.need { Need::Both => "the model AND the record rule agree", Need::Seer => "the model says ON (records not asked)", Need::Rec => "the record rule says ON (the model not asked)" };
        format!("{NAME} {}{}{}{}: slots where {what}: score >= {} (landing slots +2 .. +{}), REC5 + {} x REC2 >= {} with REC2 > 0 in a token's first {} such slots | {}", x.mode.s().to_uppercase(), if x.held { " [live HELD]" } else { "" },
            x.budget.map(|b| format!(" [budget {b}: held at log]")).unwrap_or_default(), b.hold.filter(|_| x.mode == M3::Live).map(|h| format!(" [HELD BACK: {h}: acts as log]")).unwrap_or_default(),
            self.sr1.k.thr, 1 + p.land, p.w2, p.rec_min, p.max_slots,
            if x.mode == M3::Live { format!("LIVE: a re-arm-path window, {:.3} SOL, {} tries per slot, limit {:.0}%, <= {} window(s); budgets {} fills / {:.3} SOL fees / {:.3} SOL loss; the model at most {} h old", x.k.size as f64 / 1e9,
                x.k.k.map_or_else(|| "the re-arm's".to_string(), |k| k.to_string()), x.k.limit * 100.0, x.k.max_windows, x.k.max_fills, x.k.fee_cap as f64 / 1e9, x.k.loss_cap as f64 / 1e9, b.max_age_h) }
            else { "LOG: would-windows and the common paper only, nothing sent".into() })
    }

    // ---- the model file: a changed key, the loader thread, the swap, the age ----
    /// the control file asks for another model: it is loaded on its own thread; until it is in (or for good, when it is refused) the running
    /// model AND the running thresholds stay
    pub(super) fn b93_swap_check(&mut self) {
        self.b93_swap_take();
        let b = &mut self.sr1.b;
        let Some((p, s)) = b.want.clone() else { return };
        // (the run's first model must be in first)
        if b.busy || self.sr1.model_info.is_none() { return; }
        let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if b.tried.as_ref().is_some_and(|t| t.0 == p && t.1 == s && t.2 == mt) { return; }
        b.tried = Some((p.clone(), s.clone(), mt));
        let rx = b.rx.clone();
        let job = move || {
            let t0 = Instant::now();
            let res = read_model(&p, &s).map(|f| { let m = f.model.clone(); (f, m) });
            *rx.lock().unwrap_or_else(|e| e.into_inner()) = Some(Swap { keys: (p, s), res, ms: t0.elapsed().as_secs_f64() * 1e3 });
        };
        if std::thread::Builder::new().name("sr1-model".into()).spawn(job).is_ok() { b.busy = true; } else { b.tried = None; }
    }
    fn b93_swap_take(&mut self) {
        if !self.sr1.b.busy { return; }
        let Some(sw) = self.sr1.b.rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.sr1.b.busy = false;
        // asked for something else meanwhile (or SEER went off): the next look loads that
        if self.sr1.b.want.as_ref() != Some(&sw.keys) || self.sr1_mode() == M3::Off { return; }
        let now = arbx::feeds::clock::now_ns();
        match sw.res {
            Err(e) => {
                self.sr1.b.swap_errs += 1; self.sr1.ctl_errors += 1;
                self.sr1_out(false, serde_json::json!({"key": ps90_sr1::K_SHA, "err": e, "kept": "this run's model and its thresholds", "path": sw.keys.0}),
                    format!("  *** PRESEND LIVE LEDGER MODES dip93: THE NEW SEER MODEL IS REFUSED ({e}): this run's model and its thresholds stay (tried again when the file or the keys change) ***"));
                self.alert(arbx::alerts::Level::Warning, "dip_sr1_model", "refused", "⚠️", "SEER: the new model file is REFUSED, the old model stays", arbx::alerts::format::Body::new().kv("file", sw.keys.0).txt(&e));
            }
            Ok((f, m)) => {
                let was = self.sr1_state();
                let old_sha = self.sr1.model.as_ref().map(|m| m.sha256.clone());
                self.sr1.b.want = None; self.sr1.b.swaps += 1; self.sr1.b.date = f.date;
                self.sr1.model_keys = (Some(sw.keys.0.clone()), Some(sw.keys.1));
                if let Some((t, l)) = self.sr1.b.want_thr.take() { self.sr1.k.thr = t; self.sr1.k.log_thr = l; }
                let info = serde_json::json!({"ok": true, "embedded": false, "name": f.model.name, "sha256": f.model.sha256, "trees": f.model.trees(), "inputs": sr::NF, "path": sw.keys.0, "refused": null});
                self.line(format!("  SEER MODEL SWAPPED: the file {} ({}, {} trees, sha256 {}; {}) with sr1_thr {} / sr1_log_thr {} | was {}", sw.keys.0, f.model.name, f.model.trees(), f.model.sha256, self.b93_date_txt(), self.sr1.k.thr, self.sr1.k.log_thr,
                    old_sha.clone().unwrap_or_default()));
                let mut r = info.clone(); r["ev"] = "sr1_model".into(); r["name"] = "SEER".into(); r["swap"] = true.into(); r["was_sha256"] = old_sha.into(); r["load_ms"] = r1(sw.ms).into(); r["trained"] = self.b93_date_json(); r["t"] = now.into();
                self.rec(r);
                self.sr1.model_info = Some(info);
                self.sr1.model = Some(f.model);
                let p = self.sr1_params();
                if let Some(c) = self.sr1.core.as_mut() { c.model = m; c.p = p; }
                self.sr1_said(was, "the model file");
                self.b93_hold(true);
            }
        }
    }
    fn b93_now(&self) -> f64 { self.sr1.b.t_fix.unwrap_or_else(|| arbx::feeds::clock::now_ns() as f64 / 1e9) }
    pub(super) fn b93_age_h(&self) -> Option<f64> { self.sr1.b.date.map(|d| (self.b93_now() - d.0) / 3600.0) }
    fn b93_date_txt(&self) -> String { match (self.b93_age_h(), self.sr1.b.date) { (Some(a), Some(d)) => format!("data to {:.1} h ago by its {}", a, d.1), _ => "no date".into() } }
    fn b93_date_json(&self) -> serde_json::Value { match (self.b93_age_h(), self.sr1.b.date) { (Some(a), Some(d)) => serde_json::json!({"t": d.0.round(), "by": d.1, "age_h": r1(a)}), _ => serde_json::Value::Null } }
    /// may live act: the model's age (looked at every ~10 s) and SEER's tables. A change is said aloud; live windows end when it stops being so
    pub(super) fn b93_hold(&mut self, force: bool) {
        if self.sr1.b.core.is_none() { self.sr1.b.hold = None; self.sr1.b.hold_said = None; return; }
        if !force && self.sr1.b.hold_at.is_some_and(|t| t.elapsed() < CTL_EVERY) { return; }
        self.sr1.b.hold_at = Some(Instant::now());
        let max = self.sr1.b.max_age_h;
        let hold = match self.sr1.core.as_ref() {
            None => Some("loading"),
            Some(c) if !c.tables.loaded => Some("no_tables"),
            // (a date more than an hour ahead of the clock is no date)
            Some(_) => match self.b93_age_h() { None => Some("model_no_date"), Some(a) if a < -1.0 => Some("model_no_date"), Some(a) if a > max => Some("model_old"), Some(_) => None },
        };
        self.sr1.b.hold = hold;
        let live = self.sr1_mode() == M3::Live;
        // (the moments until the first tables are in are not a state to talk about: nothing is armed live in them)
        if hold == Some("loading") { return; }
        if self.sr1.b.hold_said == Some((hold, live)) { return; }
        let was = self.sr1.b.hold_said.replace((hold, live));
        if was.is_some_and(|w| w.0 == hold) && !(live && hold.is_some()) { return; }
        let (txt, dj) = (self.b93_date_txt(), self.b93_date_json());
        self.rec(serde_json::json!({"ev": "sr1_model_state", "name": NAME, "mode": self.sr1_mode().s(), "hold": hold, "was": was.map(|w| w.0), "trained": dj, "max_age_h": max, "t": arbx::feeds::clock::now_ns()}));
        match hold {
            None => self.line(format!("  {NAME}: the SEER model is fresh enough for live ({txt}; at most {max} h)")),
            Some(h) if live => {
                self.line(format!("  *** {NAME} LIVE IS HELD BACK ({h}: {txt}; at most {max} h): LOG ONLY until a fresh model is loaded (new \"sr1_model\" + \"sr1_model_sha256\") ***"));
                self.alert(arbx::alerts::Level::Warning, "dip_sr1_hold", h, "⏸️", "BOTH: live is held back, log only", arbx::alerts::format::Body::new().kv("why", h.to_string()).kv("model", txt));
                self.x90_end_live(SR1, if h == "model_old" { "sr1_model_old" } else { "sr1_hold" });
            }
            Some(h) => self.line(format!("  {NAME}: \"live\" would be held back now ({h}: {txt}; at most {max} h)")),
        }
    }

    // ---- the feed ----
    /// AT THE END OF sr1_exec: SEER's new decisions; when SEER's clock or ours moved: the looks of our slot and the next one
    pub(super) fn b93_exec(&mut self, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let Some(sc) = self.sr1.core.as_ref().map(|c| c.clock) else { return };
        let c = self.sh.cur_slot().max(sc);
        if (sc, c) == self.sr1.b.clock { return; }
        let t0 = Instant::now();
        let moved = c != self.sr1.b.clock.1;
        if sc != self.sr1.b.clock.0 {
            let thr = self.sr1.k.thr;
            let mut ds = std::mem::take(&mut self.sr1.b.dbuf);
            if let Some(v) = self.sr1.core.as_mut().and_then(|x| x.decs.as_mut()) { std::mem::swap(v, &mut ds); }
            if let Some(core) = self.sr1.b.core.as_mut() { for d in &ds { core.decide(&d.mint, d.slot, d.score, sr::is_on(d.score, thr)); } }
            #[cfg(test)]
            { if let Some(v) = self.sr1.b.t_decs.as_mut() { v.extend(ds.iter().filter(|d| d.score >= 5e-5).cloned()); }
              let v = std::mem::take(&mut self.sr1.b.t_say); if let Some(core) = self.sr1.b.core.as_mut() { for d in &v { core.decide(&d.mint, d.slot, d.score, sr::is_on(d.score, thr)); } } }
            ds.clear();
            self.sr1.b.dbuf = ds;
        }
        self.sr1.b.clock = (sc, c);
        self.sr1.b.n.slots += moved as u64;
        // (what the feed handed over up to this tx is in the book: the drain runs at every executed arrival)
        let open = self.sh.f47.rec.open(arbx::fast::mono_ns());
        if open && moved { self.sr1.b.n.open_loop += 1; }
        let mut toks = std::mem::take(&mut self.sr1.b.toks);
        for l in [c, c + 1] {
            // SEER must have decided slot l-2 (its clock behind it)
            if sc + 1 < l { continue; }
            toks.clear();
            if !open { if let Some(b) = self.bh90.rec.book.as_ref() { toks.extend_from_slice(b.touched(l - 2)); } }
            if let Some(core) = self.sr1.b.core.as_mut() { core.cands(l, &mut toks); }
            toks.sort_unstable(); toks.dedup();
            for i in 0..toks.len() { let m = toks[i]; self.b93_look(&m, l, c, open, launch_of, reactive_open); }
        }
        self.sr1.b.toks = toks;
        let mut out = std::mem::take(&mut self.sr1.b.ends);
        if let Some(core) = self.sr1.b.core.as_mut() { core.sweep(c, &mut out); }
        for (m, r) in out.drain(..) { self.b93_end_rec(&m, r, "off"); }
        self.sr1.b.ends = out;
        if c >= self.sr1.b.last_retire + RETIRE_SLOTS {
            self.sr1.b.last_retire = c;
            let (b, det) = (&mut self.sr1.b, &self.det);
            if let Some(core) = b.core.as_mut() { b.n.retired += core.retire(|m| det.followed(m)) as u64; }
        }
        self.sr1.b.us_slot.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// the state arms' gate as if arm `over`'s live window on the token was not there. Ok: the launch accounts, that window
    pub(super) fn x90_gate_over(&mut self, over: usize, m: &Pk, slot: u64, vsol: u64, live: bool, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> std::result::Result<(Launch, Option<u64>), NoArm> {
        let o = self.x90.arms[over].by_mint.get(m).copied().filter(|id| self.armed.get(m) == Some(id));
        if o.is_some() { self.armed.remove(m); }
        let r = self.x90_gate(SR1, m, slot, vsol, live, launch_of, reactive_open);
        if let Some(id) = o { self.armed.insert(*m, id); }
        r.map(|l| (l, o))
    }
    /// token `m` for landing slot `l` (`c` = the slot clock now)
    fn b93_look(&mut self, m: &Pk, l: u64, c: u64, open: bool, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let r = if open { None } else { Some(self.bh90.rec.book.as_ref().map(|b| b.read(m, l)).unwrap_or_default()) };
        let tail = self.sr1.core.as_ref().and_then(|x| x.tail(m));
        let p = self.sr1.b.p;
        let alive = tail.is_some_and(|t| l.saturating_sub(t.slot) <= p.idle && t.vsol < p.vmax);
        let Some((look, mut no)) = self.sr1.b.core.as_mut().map(|x| x.look(m, l, r.as_ref(), alive)) else { return };
        no.dec = c;
        match look {
            Look::Off | Look::Used => return,
            Look::Closed => return self.b93_deny(m, &no, "rec_closed", None),
            Look::Full => return self.b93_deny(m, &no, "rec_max_slots", None),
            Look::Cool => return self.b93_deny(m, &no, "cooldown", None),
            Look::Cand => {}
        }
        let Some(cv) = tail else { self.sr1.b.n.no_curve += 1; return };
        if !rc::standard(cv.vsol, cv.vtok) { return self.b93_deny(m, &no, "non_standard", None); }
        // its live window runs already: this slot joins it
        if let Some(&id) = self.x90.arms[SR1].by_mint.get(m) {
            if self.rearm_halted() || breaker_paused(&self.sh) { return self.b93_deny(m, &no, "stopped", None); }
            self.b93_use(m, no, Some(id), &cv);
            self.b93_approve(id, &no);
            let cap = self.x90.arms[SR1].k.cap;
            self.x90_extend(SR1, id, l + cap);
            return;
        }
        let live = self.sr1_mode() == M3::Live && self.sr1.b.hold.is_none();
        let launch = match self.x90_gate(SR1, m, l.saturating_sub(1), cv.vsol, live, launch_of, reactive_open) { Ok(x) => x, Err((why, _, det)) => return self.b93_deny(m, &no, why, det) };
        if !live { self.b93_use(m, no, None, &cv); return; }
        let mut rec = no_json(&no);
        rec["name"] = NAME.into(); rec["vsol"] = cv.vsol.into(); rec["rec_slots"] = self.sr1.b.core.as_ref().map_or(0, |x| x.rec_slots(m)).into();
        let tag = no_json(&no);
        let cap = self.x90.arms[SR1].k.cap;
        let cw = self.sr1.b.n.arms + 1;
        let curve = (cv.vsol, cv.vtok, arbx::presend::fee_rate(cv.fbps as u64, cv.cbps as u64), (cv.slot, cv.idx, i32::MAX));
        // (it waits behind nobody: a zero key, as RECON's)
        let Some(id) = self.x90_arm_live(SR1, *m, launch, cw, [0u8; 32], l.saturating_sub(1), l + cap, curve, None, tag, rec) else { return };
        self.sh.f47.both.put(id);
        self.sr1.b.ld.insert(id, Ld { mint: *m, tries: 0, t0: 0, lands: Vec::new(), end: None });
        self.b93_use(m, no, Some(id), &cv);
        self.b93_approve(id, &no);
    }
    fn b93_approve(&self, id: u64, n: &No) { if let Some(a) = self.sh.f47.both.get(id) { a.approve(n); } }
    /// a slot is used: the run's record when it opens
    fn b93_use(&mut self, m: &Pk, no: No, w: Option<u64>, cv: &sr::Tail) {
        let Some((old, new)) = self.sr1.b.core.as_mut().map(|c| c.take(m, no)) else { return };
        self.sr1.b.n.c[no.cls as usize].used += 1;
        self.sr1.b.n.lead[(no.dec >= no.slot) as usize] += 1;
        if let Some(w) = w {
            let b = &mut self.sr1.b;
            if !b.ws.contains_key(&w) { b.wq.push_back(w); b.wcls.insert(w, no.cls); if b.wq.len() > KEEP_WS { if let Some(o) = b.wq.pop_front() { b.ws.remove(&o); b.wcls.remove(&o); } } }
            b.ws.entry(w).or_default().push(no);
        }
        if let Some(o) = old { self.b93_end_rec(m, o, "off"); }
        if !new { return; }
        let Some((id, n0, rs)) = self.sr1.b.core.as_ref().and_then(|c| c.run(m).map(|r| (r.id, r.n0, c.rec_slots(m)))) else { return };
        self.sr1.b.n.arms += 1;
        if let Some(w) = w { self.sr1.b.lw.insert(id, w); }
        let xk = &self.x90.arms[SR1].k;
        let (k, size, limit) = (xk.k.unwrap_or_else(|| self.d61_rearm_k()), xk.size, xk.limit);
        let mut rec = no_json(&no);
        rec["ev"] = "sr1_both_arm".into(); rec["name"] = NAME.into(); rec["mode"] = self.sr1_mode().s().into(); rec["hold"] = self.sr1.b.hold.into(); rec["need"] = self.sr1.b.p.need.s().into(); rec["mint"] = b58(m).into();
        rec["cw"] = id.into(); rec["lo"] = no.slot.into(); rec["thr"] = self.sr1.k.thr.into(); rec["rec_min"] = self.sr1.b.p.rec_min.into(); rec["rec_slots"] = rs.into(); rec["used"] = n0.into();
        rec["vsol"] = cv.vsol.into(); rec["vtok"] = cv.vtok.into(); rec["age"] = no.slot.saturating_sub(cv.created).into(); rec["limit"] = limit.into(); rec["size"] = size.into(); rec["k"] = k.into(); rec["w"] = w.into();
        rec["t"] = arbx::feeds::clock::now_ns().into();
        if let Some(j) = self.bd_json_ra(m, no.slot) { rec["botdepth"] = j; }
        self.rec(rec);
    }
    /// something kept a slot from being used (a record once per streak of the same reason)
    fn b93_deny(&mut self, m: &Pk, no: &No, why: &'static str, det: Option<&'static str>) {
        if !self.sr1.b.core.as_mut().is_some_and(|c| c.deny(m, why)) { return; }
        *self.sr1.b.n.skips.entry(why).or_default() += 1;
        if self.sr1_mode() == M3::Live { *self.x90.arms[SR1].n.not_armed.entry(why).or_default() += 1; }
        let mut rec = no_json(no);
        rec["ev"] = "sr1_both_skip".into(); rec["name"] = NAME.into(); rec["mode"] = self.sr1_mode().s().into(); rec["mint"] = b58(m).into(); rec["why"] = why.into(); rec["detail"] = det.into(); rec["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(rec);
    }
    /// a run ended: the common paper's record, with every used slot's numbers
    fn b93_end_rec(&mut self, m: &Pk, r: Run, why: &'static str) {
        *self.sr1.b.n.ends.entry(why).or_default() += 1;
        let w = self.sr1.b.lw.remove(&r.id);
        let xk = &self.x90.arms[SR1].k;
        let (k, size, limit) = (xk.k.unwrap_or_else(|| self.d61_rearm_k()), xk.size, xk.limit);
        let mut cls = [0u32; 3];
        for s in &r.slots { cls[s.cls as usize] += 1; }
        let slots: Vec<serde_json::Value> = r.slots.iter().map(|n| serde_json::json!([n.slot, if n.score.is_finite() { Some(n.score) } else { None }, r7(n.r2), r7(n.r5), n.cls.s(), n.dec])).collect();
        let first = r.slots.first().map(no_json).unwrap_or_default();
        self.rec(serde_json::json!({"ev": "sr1_both_window_end", "name": NAME, "mode": self.sr1_mode().s(), "mint": b58(m), "cw": r.id, "w": w, "why": why, "lo": r.lo, "hi": r.hi, "n": r.n, "used": r.n0,
            "cls": {"both": cls[0], "seer": cls[1], "rec": cls[2]}, "first": first, "slots": slots, "k": k, "size": size, "drop": limit, "kill": self.sr1.b.kill.json(), "t": arbx::feeds::clock::now_ns()}));
    }
    pub(super) fn b93_end_all(&mut self, why: &'static str) {
        let c = self.sr1.b.clock.1;
        let mut out = Vec::new();
        if let Some(core) = self.sr1.b.core.as_mut() { core.end_all(c, &mut out); }
        for (m, r) in out { self.b93_end_rec(&m, r, why); }
    }
    /// a T2 / re-arm window armed on `mint`: the would-run on it ends (a live window was disarmed before the arm)
    pub(super) fn b93_superseded(&mut self, mint: &Pk) {
        let c = self.sr1.b.clock.1;
        if let Some(r) = self.sr1.b.core.as_mut().and_then(|x| x.end(mint, c)) { self.b93_end_rec(mint, r, "superseded"); }
    }

    // ---- the machinery's callbacks ----
    /// disarm(): the machinery ended a live window of this arm: the sender's approvals go, its run ends with it; a fill starts the cooldown
    pub(super) fn sr1_live_ended(&mut self, mint: &Pk, id: u64, why: &'static str) {
        self.sh.f47.both.close(id);
        let now = self.sh.cur_slot();
        if let Some(l) = self.sr1.b.ld.get_mut(&id) { l.end = Some(now); }
        let (c, cool) = (self.sr1.b.clock.1, self.x90.arms[SR1].k.cooldown);
        let Some(core) = self.sr1.b.core.as_mut() else { return };
        if why == "filled" { core.cooldown(mint, c, cool); }
        if let Some(r) = core.end(mint, c) { self.b93_end_rec(mint, r, if why == "expired" { "lapsed" } else { why }); }
    }
    /// the numbers of window `w`'s slot `slot` (else its newest slot before it, else its first)
    fn b93_no(&self, w: u64, slot: u64) -> Option<No> { let v = self.sr1.b.ws.get(&w)?; v.iter().rev().find(|n| n.slot <= slot).or(v.first()).copied() }
    /// a try of a state arm's window was handed over / failed on chain (nothing unless it is this arm's)
    pub(super) fn b93_att(&mut self, w: u64, slot: u64) {
        let Some(n) = self.b93_no(w, slot) else { return };
        self.sr1.b.n.c[n.cls as usize].tries += 1;
        if let Some(l) = self.sr1.b.ld.get_mut(&w) { l.tries += 1; if l.t0 == 0 || slot < l.t0 { l.t0 = slot; } }
    }
    pub(super) fn b93_failed(&mut self, w: u64, slot: u64, fee: u64, at: (u64, Option<u64>)) {
        let Some(n) = self.b93_no(w, slot) else { return };
        let c = &mut self.sr1.b.n.c[n.cls as usize]; c.failed += 1; c.fee_failed += fee;
        self.b93_landed(w, slot, at, false);
    }
    /// a try sent for slot `want` landed at `at` (slot, index)
    fn b93_landed(&mut self, w: u64, want: u64, at: (u64, Option<u64>), filled: bool) {
        let on = self.sr1.b.ws.get(&w).is_some_and(|v| v.iter().any(|n| n.slot == at.0));
        let b = &mut self.sr1.b;
        b.n.late[filled as usize][late_i(want, at.0)] += 1;
        b.n.land_on += on as u64;
        if let Some(l) = b.ld.get_mut(&w) { l.lands.push((want, at.0, at.1, filled)); }
    }
    /// a state arm's fill, BEFORE its record is made: the filling try's numbers become the window's (its fill and its result say them, and how
    /// many slots behind the wanted one it landed). Another arm's late fill on a token where a window of ours is open: ours ends (a position)
    pub(super) fn b93_fill(&mut self, w: u64, slot: u64, mint: &Pk, at: (u64, Option<u64>)) {
        if let Some(n) = self.b93_no(w, slot) {
            self.sr1.b.n.c[n.cls as usize].fills += 1;
            self.sr1.b.wcls.insert(w, n.cls);
            if let Some(l) = self.x90.arms[SR1].live.get_mut(&w) { l.tag = no_json(&n); l.tag["late"] = at.0.saturating_sub(slot).into(); }
            self.b93_landed(w, slot, at, true);
        } else if let Some(id) = self.x90.arms[SR1].by_mint.get(mint).copied().filter(|id| *id != w) { self.disarm(id, "position"); }
    }
    /// THE LANDING RECORD of each live window whose landings are complete (`all`: every one, at the end)
    pub(super) fn b93_lands(&mut self, all: bool) {
        let now = self.sh.cur_slot();
        let due: Vec<u64> = self.sr1.b.ld.iter().filter(|(_, l)| all || l.end.is_some_and(|e| now >= e + LAND_WAIT)).map(|x| *x.0).collect();
        for w in due {
            let Some(mut l) = self.sr1.b.ld.remove(&w) else { continue };
            let want = self.sr1.b.ws.get(&w).and_then(|v| Some((v.first()?.slot, v.last()?.slot, v.len())));
            l.lands.sort_unstable_by_key(|x| (x.1, x.2));
            let first = l.lands.first().map(|x| x.1);
            if let (Some(f), Some(x)) = (first, want) { self.sr1.b.n.first[late_i(x.0, f)] += 1; }
            let mut late = [0u32; 4];
            for x in &l.lands { late[late_i(x.0, x.1)] += 1; }
            let fill = l.lands.iter().find(|x| x.3).map(|x| serde_json::json!({"want": x.0, "slot": x.1, "idx": x.2, "late": x.1.saturating_sub(x.0)}));
            let rows: Vec<serde_json::Value> = l.lands.iter().take(60).map(|x| serde_json::json!([x.0, x.1, x.2, if x.3 { "fill" } else { "fail" }])).collect();
            self.rec(serde_json::json!({"ev": "sr1_both_land", "name": NAME, "w": w, "mint": b58(&l.mint), "want": want.map(|x| [x.0, x.1]), "want_n": want.map(|x| x.2), "tries": l.tries, "first_try": (l.t0 != 0).then_some(l.t0),
                "first_land": first, "first_late": first.zip(want).map(|(f, x)| f.saturating_sub(x.0)), "landed": l.lands.len(), "late": late, "fill": fill, "lands": rows, "t": arbx::feeds::clock::now_ns()}));
        }
    }
    /// a position's result
    pub(super) fn b93_realized(&mut self, w: u64, pnl: i64) { let k = self.sr1.b.wcls.get(&w).copied().unwrap_or(Cls::Both); let c = &mut self.sr1.b.n.c[k as usize]; c.realized += pnl; c.realized_n += 1; }

    // ---- the clock, the status ----
    pub(super) fn b93_tick(&mut self) {
        self.b93_swap_check();
        if !self.sr1.b.used { return; }
        self.x90_drain(SR1);
        self.b93_hold(false);
        self.b93_lands(false);
        if self.sr1.b.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.sr1.b.last_status = Some(Instant::now()); self.b93_status_rec(); }
    }
    pub(super) fn b93_json(&self) -> serde_json::Value {
        let (b, x) = (&self.sr1.b, &self.x90.arms[SR1]);
        let c = b.core.as_ref();
        let sl = b.us_slot.pct();
        let by: serde_json::Map<String, serde_json::Value> = (0..3).map(|i| { let k = &b.n.c[i]; (CLS[i].to_string(), serde_json::json!({"slots": c.map_or(0, |c| c.n.slots[i]), "used": k.used, "tries": k.tries, "failed": k.failed, "fee_failed": k.fee_failed,
            "fills": k.fills, "realized": k.realized, "realized_n": k.realized_n})) }).collect();
        serde_json::json!({"name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "hold": b.hold, "need": b.p.need.s(), "allow_single": b.single, "model": {"sha256": self.sr1.model.as_ref().map(|m| m.sha256.clone()), "trained": self.b93_date_json(),
                "max_age_h": b.max_age_h, "swaps": b.swaps, "swap_errs": b.swap_errs, "asked": b.want.as_ref().map(|w| w.1.clone())},
            "core": c.map(|c| serde_json::json!({"tokens": c.tokens(), "decisions": c.n.decs, "on": c.n.decs_on, "looks": c.n.looks, "used": c.n.used, "windows": c.n.runs, "full": c.n.full, "cool": c.n.cool, "closed": c.n.closed, "slots": b.n.slots,
                "no_curve": b.n.no_curve, "list_open_slots": b.n.open_loop, "retired": b.n.retired})),
            "windows": b.n.arms, "open": c.map_or(0, |c| c.open_runs()), "not_armed": b.n.skips, "ends": b.n.ends, "by": by, "kill": b.kill.json(),
            "slots_decided": {"ahead": b.n.lead[0], "in_slot": b.n.lead[1]}, "late": {"failed": b.n.late[0], "fills": b.n.late[1], "first": b.n.first, "on": b.n.land_on}, "live": x.live_json(),
            "sender_off": self.sh.f47.both.off.load(Ordering::Relaxed), "sender_late": self.sh.f47.both.late.load(Ordering::Relaxed), "speed_us": {"slot_end_p50": r1(sl.0 as f64), "slot_end_p99": r1(sl.1 as f64)}})
    }
    fn b93_status_rec(&mut self) {
        let mut j = self.b93_json();
        j["ev"] = "sr1_both_status".into(); j["t"] = arbx::feeds::clock::now_ns().into(); j["keys"] = self.sr1_state();
        let (b, x) = (&self.sr1.b, &self.x90.arms[SR1]);
        let c = b.core.as_ref();
        let k = |i: usize| { let k = &b.n.c[i]; format!("{} slots {} used {} tries {} fills {} realized {:+.4} SOL fees {:.4}", CLS[i], c.map_or(0, |c| c.n.slots[i]), k.used, k.tries, k.fills, k.realized as f64 / 1e9, k.fee_failed as f64 / 1e9) };
        let line = format!("BOTH status: {}{}{}{} need {} | {} | {} | {} | windows {} (open {}) live arms {} open {} | decided a slot ahead {} / in the slot {} | landed 0 / 1 / 2 / 3+ slots late: tries {:?} fills {:?} | not used {:?} | model {} | added work per slot end {:.1} / {:.1} us", x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" },
            x.budget.map(|b| format!(" (budget {b})")).unwrap_or_default(), b.hold.map(|h| format!(" (held back: {h})")).unwrap_or_default(), b.p.need.s(), k(0), k(1), k(2), b.n.arms, c.map_or(0, |c| c.open_runs()), x.n.live_arms, x.open_live(),
            b.n.lead[0], b.n.lead[1], b.n.late[0], b.n.late[1], b.n.skips, self.b93_date_txt(), b.us_slot.pct().0, b.us_slot.pct().1);
        self.rec(j);
        self.line(line);
    }
}

#[cfg(test)]
#[path = "dip93_both_tests.rs"]
pub mod dip93_both_tests;
