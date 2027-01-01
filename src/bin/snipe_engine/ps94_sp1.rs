// =====================================================================================================================
// dip94 SEND PLAN ("sp1", 24 Dec 2026): prices, number of tries and lanes per arm and per leader type, from a plan file. The pure core
// (the file's rules, the spread of the price steps, the money of a slot) is src/sendplan.rs.
//
// WHAT IT CHANGES: while "sp1" is live, in a slot the plan covers, a window's tries of that slot come at the plan's number a slot (the
// window's own clock with another interval), each at the plan's CU price for its place in the slot, on the plan's lanes in their order.
// NOTHING ELSE of a try moves: one buy account a window (only one try can fill), guard, floors, deadline, limit, size, CU limit, tip, blockhash,
// every gate in front of a try, the send profiles (a window on a send profile keeps it), the exits.
//
// WHICH TRIES: T2 and RE-ARM windows (exactly those the RECORD part registered: never wide, SCH, LC, PF2, MC, LC1, KESTREL, PD7, probes) and the
// state arms' windows (bn1, sr1, rec1). "when": "pass" = the slot passes stack A, judged by dip91's code on dip91's data, whatever its
// own keys say: T2 the whale has enough ledger positions; RA a dumper with a history, a listed rival trying in the last slots, the curve
// above the post-dump level; rec1: the slot RECON approved. NO USABLE LIST = the slot does not pass = today's sending (the plan costs
// more, so it fails closed). A slot that passed once stays passed until it ends; one that does not is asked again at every pass.
// While "sp1" is log or live the RECORD part's list, tap and slot records run (all its rules stay as their own keys say).
//
// KEYS (the ledger control file; none of them = the engine without this part byte for byte):
//   "sp1"              off | log | live   absent = off. A live at the run's FIRST read is HELD at log. log: every record, no change
//   "sp1_plan"         the plan file's path;  "sp1_plan_sha256"  its sha256 (64 hex digits). Both needed. A file that does not match or does
//                      not parse is refused aloud: the plan in force stays (none yet: nothing runs)
//   "sp1_plan_b"       a SECOND plan file, with "sp1_plan_b_sha256": only for "sp1_ab": "ab"
//   "sp1_ab"           off | odd | ab   by the window's id. odd: only windows with an ODD id take the plan, the even ones are sent as today and
//                      are its control. ab: the odd ones take plan A ("sp1_plan"), the even ones plan B (no usable plan B: sent as today, said)
//   "sp1_fee_cap"      SOL 0.001..10, absent 0.3: the EXTRA failed-try fees of planned tries over the run, both plans together (each failed
//                      try's fee less what today's sending would have paid in its place; savings are counted apart and never raise the
//                      cap). Reached: back to log, until the key reads something else, then live, AND the cap is above what was spent
//   "tip_cap", "tip_ab", "tip_min_floors", "tip_lane_*"  dip96: the cells' Jito tips (ps96_tip.rs)
//   "sp1_max_tries"    dip105: 1..48, absent 20: the most tries a slot a plan file may name and the sender sends for one window (before: the
//                      fixed 20). A file that names more than the key allows is refused; the key lowered under a plan in force: the sender's
//                      limit is the key's at once. More tries need the lanes' room (PATHS_FOR_PRESEND.md): over a lane's budget a try is not sent
//   "sp1_dump_pct"     1..90, absent 8.5; "sp1_near_slots" 0.001..1, absent 0.04: THE REPORT ONLY: which sells count as "the dump" (their price
//                      drop in %) and how close behind it, in its own slot, a landing counts as "near" (parts of the slot: places in the block / the slot's places)
//
// HARD LIMITS whatever the file says: CU price <= 500,000 micro-lamports, tries <= 20 a slot and window (sendplan.rs, and once more here).
// LANES: only lanes of --presend-live-routes; the plan's lanes use the same connections and the same [[send]] budgets as today's tries; a try
// over a lane's budget takes the next lane of the list with room; none has room: not sent ("rate_path"), never waited for. "lanes_off" holds
// for them too (all of a list off: today's route).
//
// RECORDS (only while a key is there): presend_attempt / presend_attempt_land / presend_live_fill / _exit / _realized + "sp1" {on, grp, plan, ab, lt,
// i, price, price0, late, why}; presend_attempt_land's also "land" {sell_drop, behind | ahead, places, slot, near}; sp1_slot: once per window and slot the plan
// covers (what the plan sends or would send, what today's sending costs there, the extra if every try lands and fails); sp1_status + the
// "SP1 status:" line each minute; sp1_plan (a file read), sp1_budget; run_end "dip94_sp1"; the filter state part "dip94_sp1".
//   grp: "plan" = sent by the plan; "today" = a slot the plan covers that was sent as today (even windows / log mode): the control of the
//   test; "out" = a slot the plan does not cover (why: no_pass, no_record, no_cell, no_arm, no_leader, fee_ab).
//   plan: "<the file's name>@<first 8 digits of its sha256>": which plan the window belongs to (two plans are told apart by it)
//   late: a cheap try that only stands for a dear one after "first_slots" / any try of a ladder cell's slots after them (counted apart: the
//   dear and the cheap step are compared in the SAME slots)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::ps90_x as x90;
use super::ps91_rec::{RecSh, W91};
use super::ps92_rec1::Appr;
use super::ps93_both::Appr as ApprB;
use super::ps96_tip::{self as t96, T96, Tip96, TipK};
use arbx::sendplan::{self as sp, ArmDef, Plan, LT};
use std::collections::BTreeMap;

pub const NAME: &str = "SEND PLAN";
pub const K_MODE: &str = "sp1";
pub const K_PLAN: &str = "sp1_plan";
pub const K_SHA: &str = "sp1_plan_sha256";
pub const K_AB: &str = "sp1_ab";
pub const K_CAP: &str = "sp1_fee_cap";
pub const K_PLANB: &str = "sp1_plan_b";
pub const K_SHAB: &str = "sp1_plan_b_sha256";
pub const K_DUMP: &str = "sp1_dump_pct";
pub const K_NEAR: &str = "sp1_near_slots";
/// dip105: the limit of tries a slot (default sendplan::MAX_TRIES = 20, at most sendplan::MAX_TRIES_HARD = 48)
pub const K_MAXT: &str = "sp1_max_tries";
pub const KEYS: [&str; 10] = [K_MODE, K_PLAN, K_SHA, K_PLANB, K_SHAB, K_AB, K_CAP, K_DUMP, K_NEAR, K_MAXT];
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
/// tries kept for their landings, windows' fills kept for their exits / realized results
const KEEP_TRIES: usize = 65_536;
const KEEP_DONE: usize = 4_096;
/// slots whose places are kept (a landing is looked up a few seconds later)
const SEEN: usize = 128;
pub const CAP_DEF: u64 = 300_000_000;

/// the plan's arms: t2, ra, then the state arms (ps90_x::KINDS). "pass" exists for the arms whose slots a record rule picks
pub fn arms() -> Vec<ArmDef> {
    let mut v = vec![ArmDef { name: "t2", pass: true }, ArmDef { name: "ra", pass: true }];
    // (dip114: SELLER 3 has no cell of its own: SELLER2's; the names a plan file may hold stay the eight they were)
    v.extend(x90::KINDS.iter().enumerate().filter(|(i, _)| *i != x90::SL3 && *i != x90::MK2).map(|(i, k)| ArmDef { name: k, pass: i == x90::REC1 || i == x90::SR1 }));
    v
}
pub fn arm_name(a: u8) -> &'static str { match a { 0 => "t2", 1 => "ra", x => x90::KINDS.get(x as usize - 2).copied().unwrap_or("?") } }

// ---------------------------------------------------------------------------------------------------------------- the keys
/// who gets which plan, by the window's id
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ab { #[default] Off, Odd, Two }
impl Ab {
    pub fn s(self) -> &'static str { match self { Ab::Off => "off", Ab::Odd => "odd", Ab::Two => "ab" } }
    pub fn parse(s: &str) -> Option<Ab> { match s { "off" => Some(Ab::Off), "odd" => Some(Ab::Odd), "ab" => Some(Ab::Two), _ => None } }
    /// window -> (its plan: 0 = A, 1 = B; it is sent by it while the part is live)
    #[inline]
    pub fn of(self, w: u64) -> (usize, bool) { match (self, w & 1 == 1) { (Ab::Off, _) | (Ab::Odd, true) | (Ab::Two, true) => (0, true), (Ab::Odd, false) => (0, false), (Ab::Two, false) => (1, true) } }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub mode: M3, /// (path, sha256) of plan A / B
    pub plan: [(String, String); 2], pub ab: Ab, pub cap: u64, pub dump: f64, pub near: f64, /// dip96
    pub tip: TipK, /// dip105
    pub max_tries: u32 }
impl Default for Keys { fn default() -> Keys { Keys { mode: M3::Off, plan: Default::default(), ab: Ab::Off, cap: CAP_DEF, dump: 8.5, near: 0.04, tip: TipK::default(), max_tries: sp::MAX_TRIES } } }
#[derive(Debug, PartialEq)]
pub struct Ctl { pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }
fn check(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    match k {
        k if t96::KEYS.contains(&k) => t96::check(k, x),
        K_MODE => x.as_str().and_then(M3::parse).map(|_| ()).ok_or_else(|| "off | log | live".into()),
        K_PLAN | K_PLANB => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a path".into()),
        K_SHA | K_SHAB => x.as_str().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(|_| ()).ok_or_else(|| "64 hex digits".into()),
        K_AB => x.as_str().and_then(Ab::parse).map(|_| ()).ok_or_else(|| "off | odd | ab".into()),
        K_DUMP => x.as_f64().filter(|v| v.is_finite() && (1.0..=90.0).contains(v)).map(|_| ()).ok_or_else(|| "a number 1..90".into()),
        K_NEAR => x.as_f64().filter(|v| v.is_finite() && (0.001..=1.0).contains(v)).map(|_| ()).ok_or_else(|| "a number 0.001..1".into()),
        K_MAXT => x.as_u64().filter(|v| (1..=sp::MAX_TRIES_HARD as u64).contains(v)).map(|_| ()).ok_or_else(|| format!("a whole number 1..{}", sp::MAX_TRIES_HARD)),
        _ => x.as_f64().filter(|v| v.is_finite() && (0.001..=10.0).contains(v)).map(|_| ()).ok_or_else(|| "a number 0.001..10".into()),
    }
}
/// the control file's keys of this part (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let vals = KEYS.iter().chain(&t96::KEYS).map(|k| (*k, match o.get(*k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match check(k, x) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.to_string(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } },
    })).collect();
    for k in o.keys() { if (k.starts_with("sp1") || k.starts_with("send_plan") || k.starts_with("tip_")) && !KEYS.contains(&k.as_str()) && !t96::KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown SEND PLAN key"))); } }
    let any = !errs.is_empty() || o.keys().any(|k| KEYS.contains(&k.as_str()) || t96::KEYS.contains(&k.as_str()));
    Ok(Ctl { vals, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- what is shared
/// the groups a try / a slot is counted under
pub const GRP: [&str; 3] = ["plan", "today", "out"];
pub const G_PLAN: u8 = 0; pub const G_TODAY: u8 = 1; pub const G_OUT: u8 = 2;
/// one try of a window this part knows (the sender -> the main loop, before the try is registered)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct T94 { pub w: u64, pub n: u32, pub slot: u64, pub arm: u8, /// the slot leader's type (sendplan::LT; 4 = every other client)
    pub lt: u8, pub grp: u8, /// the window's plan ("name@sha8")
    pub plan: &'static str, /// the A/B's side: 0 no A/B, 1 odd, 2 even
    pub ab: u8, /// a ladder cell's try after "first_slots" (every step at the cheapest price)
    pub late: bool, /// the try's number in its slot (from 0); the first of its slot in its group
    pub i: u32, pub first: bool, /// the CU price signed / today's
    pub price: u64, pub price0: u64, /// today's failed fee this try stands for (lamports)
    pub share: u64, /// first of a covered slot: the slot's extra fee if every try of it lands and fails (lamports)
    pub est: i64, pub why: &'static str, /// dip96: its Jito tip, CU limit, floors (all zero: none of them)
    pub x: T96 }
impl T94 {
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"on": self.grp == G_PLAN, "grp": GRP[self.grp as usize], "plan": self.plan, "arm": arm_name(self.arm), "lt": LT[self.lt as usize], "i": self.i, "price": self.price, "price0": self.price0});
        if self.ab > 0 { j["ab"] = (if self.ab == 1 { "odd" } else { "even" }).into(); }
        if self.late { j["late"] = true.into(); }
        if !self.why.is_empty() { j["why"] = self.why.into(); }
        self.x.put(&mut j);
        j
    }
}
/// a plan's tag on every record: "<name>@<first 8 digits of its sha256>" (kept for the whole run: a run sees a handful)
pub fn tag_of(p: &Plan, id: &str) -> &'static str {
    static TAGS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let s = format!("{}@{}", p.name, &id[..8.min(id.len())]);
    let mut g = TAGS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = g.iter().find(|x| **x == s) { return x; }
    let x: &'static str = Box::leak(s.into_boxed_str());
    g.push(x);
    x
}
/// what is in force, as the sender reads it
#[derive(Clone)]
pub struct State { pub live: bool, pub ab: Ab, /// plan A, plan B (only with "ab"), each with its tag
    pub plans: [Option<(Arc<Plan>, &'static str)>; 2], /// dip96
    pub tip: TipK }
pub struct Sp1Sh { /// moved at every change (the sender re-reads `st` then; one load per pass otherwise)
    pub ver: AtomicU64, pub st: Mutex<Option<State>>, pub tx: crossbeam_channel::Sender<T94>, pub rx: crossbeam_channel::Receiver<T94>,
    /// a planned / control window's result (the realized task -> the main loop)
    pub rz_tx: crossbeam_channel::Sender<(T94, i64)>, pub rz_rx: crossbeam_channel::Receiver<(T94, i64)>,
    /// dip96: the lanes that get no Jito tip any more (ps62g's bits)
    pub tip_off: AtomicU64,
    /// dip105: "sp1_max_tries" as the sender reads it (20 without the key)
    pub max_tries: std::sync::atomic::AtomicU32 }
impl Default for Sp1Sh { fn default() -> Sp1Sh { let (tx, rx) = crossbeam_channel::unbounded(); let (rz_tx, rz_rx) = crossbeam_channel::unbounded(); Sp1Sh { ver: AtomicU64::new(0), st: Mutex::new(None), tx, rx, rz_tx, rz_rx, tip_off: AtomicU64::new(0), max_tries: std::sync::atomic::AtomicU32::new(sp::MAX_TRIES) } } }

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// who a window belongs to
#[derive(Clone, Default)]
enum Reg { #[default] None, Rec(Arc<W91>), X(u8, Yes) }
/// where a state arm's slots are approved (No: an arm without approvals, or a window whose approvals are not registered yet)
#[derive(Clone)]
enum Yes { No, Rec1(Arc<Appr>), Both(Arc<ApprB>) }
impl Yes {
    /// RECON: the slot is approved. SEER's arm: approved AND both halves said yes (a slot of SEER alone or of the record alone is not a pass)
    fn ok(&self, slot: u64) -> bool { match self { Yes::No => false, Yes::Rec1(a) => a.ok(slot), Yes::Both(a) => a.ok(slot) && a.get(slot).is_some_and(|n| n.cls == arbx::both::Cls::Both) } }
}
/// the decision on one window's slot
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dec { arm: u8, lt: u8, /// the window's plan (0 A, 1 B), the plan's arm / cell (covered slots)
    p: u8, pa: u8, cell: u8, would: bool, on: bool, why: &'static str }
#[derive(Default)]
struct SW { slot: u64, ver: u64, dec: Option<Dec>, reg: Reg, /// signed tries in the slot
    cnt: u32, /// the interval the clock's next time was set with (0: not by this part yet)
    iv: u64, /// the slots whose first try was noted: covered, not covered
    in_slot: u64, out_slot: u64, /// dip96: our token account's address steps (once a window)
    steps: Option<u32> }
/// one try's part of the plan, from the pricing on
#[derive(Clone, Copy)]
pub struct Tp { /// the CU price to sign (None: today's)
    pub price: Option<u64>, pub t: T94, p: u8, pa: u8, cell: u8, dear: bool, n0: f64, seed: usize, cu_limit: u32, /// dip96: the limit of the plan's tries (today's without "cu_limit")
    cu_plan: u32 }

#[cfg(test)]
impl Tp { pub fn test(t: T94) -> Tp { Tp { price: Some(t.price), t, p: 0, pa: 0, cell: 1, dear: true, n0: 12.0, seed: 0, cu_limit: 110_000, cu_plan: 110_000 } } }
#[cfg(test)]
impl Sp1 { pub fn status_at_zero(&mut self) { self.status_at = None; } }

/// the RECORD verdict "this slot passes stack A" on a T2 / RA window: (passes, the record is unknown)
#[inline]
pub fn pass_a(g: &RecSh, x: &W91, slot: u64, now: u64) -> (bool, bool) {
    if !x.wi.ra { return (x.wi.wh_ok, false); }
    let vr = x.vh.lock().unwrap_or_else(|e| e.into_inner()).before(slot) as f64 / x.v0.max(1) as f64;
    let v = arbx::rectap::judge(&g.rules(), &x.wi, Some(&x.cells), slot, vr, g.open(now));
    (x.wi.hist_ok && !v.open && v.rg > 0.0 && !v.nob, v.open)
}
/// the price a try is signed with: the plan's, else what today's rules gave (also in the fee A/B's cell, which a planned window never has)
#[inline]
pub fn price_of(t: Option<&Tp>, price: u64, fa: Option<psfeeab::AttFee>) -> (u64, Option<psfeeab::AttFee>) {
    let Some(p) = t.and_then(|t| t.price) else { return (price, fa) };
    (p, fa.map(|mut f| { f.cu_price = p; f }))
}
/// a leader client's type in the plan (None: not known)
pub fn lt_of(client: &str) -> Option<u8> { match lat::class(client) { "bam" => Some(0), "harmonic" => Some(1), "jito" => Some(2), "fd" => Some(3), "unknown" => None, _ => Some(4) } }
fn slot_ns() -> u64 { match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 } }

/// the plan's lanes, built once per plan: a list of its own per cell (its own per-try buckets, the lanes' shared connections and budgets)
pub type Lanes = Vec<(Vec<RouteP>, Vec<u64>)>;
/// a list with at least one lane that is on
#[inline]
pub fn usable(l: &Lanes, i: usize, off: u64) -> bool { l.get(i).is_some_and(|x| !x.0.is_empty() && (off == 0 || x.1.iter().any(|b| b & off == 0))) }

#[derive(Default)]
pub struct Snd94 { ver: u64, st: Option<State>, /// engine arm -> the plan's arm (255: none)
    pa: [Vec<u8>; 2], /// (the plan's arm, cell) -> its list in `Lanes`; both by plan
    lix: [Vec<[Option<usize>; 5]>; 2], w: FxHashMap<u64, SW>, /// the slot leader's type, read once per slot
    lslot: u64, lt: Option<u8>, /// dip96: our wallet (the token account's address)
    pub user: Pk }
impl Snd94 {
    /// top of every pass: what is in force (one load while nothing changed). -> this part runs (log or live)
    #[inline]
    pub fn sync(&mut self, sh: &Shared, routes: &FxHashMap<String, Vec<RouteP>>, names: &[String], rate: u64, lanes: &mut Lanes) -> bool {
        let v = sh.f47.sp1.ver.load(Ordering::Acquire);
        if v != self.ver { self.take(v, sh, routes, names, rate, lanes); }
        self.st.is_some()
    }
    fn take(&mut self, v: u64, sh: &Shared, routes: &FxHashMap<String, Vec<RouteP>>, names: &[String], rate: u64, lanes: &mut Lanes) {
        self.ver = v;
        self.st = sh.f47.sp1.st.lock().unwrap_or_else(|e| e.into_inner()).clone();
        lanes.clear(); self.lix = Default::default(); self.pa = Default::default();
        let Some(st) = &self.st else { self.w.clear(); return };
        for (p, (plan, _)) in st.plans.iter().enumerate().filter_map(|(i, x)| x.as_ref().map(|x| (i, x))) {
            self.pa[p] = arms().iter().map(|d| plan.arms.iter().position(|a| a.0 == d.name).map_or(255, |i| i as u8)).collect();
            for (_, a) in &plan.arms {
                let mut ix = [None; 5];
                for (c, cell) in a.cells.iter().enumerate() {
                    let Some(l) = cell.as_ref().and_then(|c| c.lanes.as_ref()) else { continue };
                    let v: Vec<RouteP> = l.iter().filter_map(|n| routes.values().flatten().find(|r| r.path.name == *n))
                        .map(|r| RouteP { path: r.path.clone(), fast: r.fast.clone(), bucket: send::TokenBucket::new(rate as f64, (rate as u32 / 4).max(1)) }).collect();
                    // (a name that is no lane of this sender cannot pass the file's check; if one did: today's route)
                    if v.len() != l.len() { continue; }
                    ix[c] = Some(lanes.len());
                    lanes.push((v, l.iter().map(|n| ps62g::bit(names, n)).collect()));
                }
                self.lix[p].push(ix);
            }
        }
    }
    /// the decision on window `w` in `slot` (kept until the slot ends once it is "covered"). None: not a window of this part
    fn decide(&mut self, sh: &Shared, w: &SWin, slot: u64, now: u64) -> Option<Dec> {
        let st = self.st.as_ref()?;
        if self.lslot != slot || self.lt.is_none() { self.lslot = slot; self.lt = lat::leader_of(slot).and_then(|x| lt_of(&x.1)); }
        if self.w.len() > 4096 && !self.w.contains_key(&w.id) { self.w.retain(|_, x| x.slot + 256 >= slot); }
        let e = self.w.entry(w.id).or_default();
        if e.slot != slot || e.ver != self.ver {
            if e.slot != slot { e.cnt = 0; }
            e.slot = slot; e.ver = self.ver; e.dec = None;
            if matches!(e.reg, Reg::None) { e.reg = Self::reg_of(sh, w); }
        }
        if let Some(d) = e.dec.filter(|d| d.would) { return Some(d); }
        // (a RECON / BOTH window reaches the sender a few us before its approvals are registered, ps92_rec1, ps93_both: asked again until they are there)
        if matches!(&e.reg, Reg::X(a, Yes::No) if *a as usize == x90::REC1 || *a as usize == x90::SR1) { e.reg = Self::reg_of(sh, w); }
        let arm = match &e.reg { Reg::None => return None, Reg::Rec(x) => x.wi.ra as u8, Reg::X(a, _) => 2 + a };
        let lt = self.lt.unwrap_or(4);
        // (an even window of "ab" without a plan B: plan A's, sent as today: never by a plan that is not there)
        let (p, on) = match st.ab.of(w.id) { (1, _) if st.plans[1].is_none() => (0, false), x => x };
        let mut d = Dec { arm, lt, p: p as u8, pa: 255, cell: 255, would: false, on: false, why: "" };
        let Some((plan, _)) = st.plans[p].as_ref() else { return None };
        let mut pa = self.pa[p].get(arm as usize).copied().unwrap_or(255);
        // dip111 SELLER2: the plan's cell "sl2" for this kind of leader, else "sl1", else today's ("sl2_plan_cell": auto; "sl1": never its own; "off": today's)
        // dip112 SWEEP: likewise, its own cell "sw1" and key "sw1_plan_cell"
        // dip114 SELLER 3: SELLER2's cell, by SELLER2's key
        if arm as usize == 2 + x90::SL3 || arm as usize == 2 + x90::MK2 { pa = self.pa[p].get(2 + x90::SL2).copied().unwrap_or(255); }
        if arm as usize == 2 + x90::SL2 || arm as usize == 2 + x90::SW1 || arm as usize == 2 + x90::SL3 || arm as usize == 2 + x90::MK2 {
            let key = if arm as usize == 2 + x90::SL2 { &sh.f47.sw2.cell } else if arm as usize == 2 + x90::SL3 { &sh.f47.sw3.cell } else if arm as usize == 2 + x90::MK2 { &sh.f47.swm.cell } else { &sh.f47.sww.k.cell };
            let has = |i: u8| i != 255 && plan.arms[i as usize].1.cell(lt as usize).is_some();
            let one = self.pa[p].get(2 + x90::SL1).copied().unwrap_or(255);
            pa = match key.load(Ordering::Relaxed) { 2 => 255, 0 if has(pa) => pa, _ if has(one) => one, 0 => pa, _ => 255 };
        }
        // dip119 (ps125_sl3plan2.rs, "sl3_plan_bam" / "sl3_plan_harmonic"; one relaxed load without them): SELLER 3's OWN arm of the plan, and only its cell of this very kind of leader
        if arm as usize == 2 + x90::SL3 && sh.f47.p2.own_cell(w.id, lt) { if let Some(i) = plan.arms.iter().position(|a| a.0 == super::ps125_sl3plan2::ARM).filter(|i| plan.arms[*i].1.cells.get(lt as usize).is_some_and(|c| c.is_some())) { pa = i as u8; } }
        d.why = if pa == 255 { "no_arm" } else if self.lt.is_none() { "no_leader" } else if w.fab.is_some() { "fee_ab" } else {
            let a = &plan.arms[pa as usize].1;
            match a.cell(lt as usize) {
                None => "no_cell",
                Some((c, _)) => {
                    let (pass, open) = if !a.pass { (true, false) } else { match &e.reg { Reg::Rec(x) => pass_a(&sh.f47.rec, x, slot, now), Reg::X(_, y) => (y.ok(slot), false), Reg::None => (false, false) } };
                    if pass { d.pa = pa; d.cell = c as u8; d.would = true; d.on = st.live && on; "" } else if open { "no_record" } else { "no_pass" }
                }
            }
        };
        e.dec = Some(d);
        Some(d)
    }
    fn reg_of(sh: &Shared, w: &SWin) -> Reg {
        if let Some(x) = if w.rearm { x90::get(w.id) } else { None } {
            let y = match x.arm as usize {
                x90::REC1 => sh.f47.rec1.wins.read().unwrap_or_else(|e| e.into_inner()).get(&w.id).cloned().map(Yes::Rec1),
                x90::SR1 => sh.f47.both.wins.read().unwrap_or_else(|e| e.into_inner()).get(&w.id).cloned().map(Yes::Both),
                _ => None,
            };
            return Reg::X(x.arm, y.unwrap_or(Yes::No));
        }
        match sh.f47.rec.get(w.id) { Some(x) if w.p46.is_none() => Reg::Rec(x), _ => Reg::None }
    }
    /// THE WINDOW'S CLOCK: is a try due now? A slot the plan sends: its tries a slot; every other: exactly today's clock (`Pace::due`)
    #[inline]
    pub fn due(&mut self, sh: &Shared, w: &mut SWin, slot: u64, now: u64) -> bool {
        let Some(d) = self.decide(sh, w, slot, now) else { return w.pace.due(now) };
        let n = if d.on { self.st.as_ref().and_then(|s| s.plans[d.p as usize].as_ref()).and_then(|p| p.0.arms[d.pa as usize].1.cells[d.cell as usize].as_ref()).and_then(|c| c.tries) } else { None };
        let Some(e) = self.w.get_mut(&w.id) else { return w.pace.due(now) };
        let Some(n) = n else {
            let iv = w.pace.iv_at(now);
            let y = w.pace.due(now);
            if y { e.iv = iv; }
            return y;
        };
        // the hard limit, whatever the file or a long slot says (dip105: the key "sp1_max_tries", 20 without it, never above 48)
        let mt = sh.f47.sp1.max_tries.load(Ordering::Relaxed).clamp(1, sp::MAX_TRIES_HARD);
        if e.cnt >= mt { return false; }
        let iv = sp::interval(slot_ns(), n.min(mt));
        // the next time was set with a longer interval (the slot before was not the plan's): brought forward, once
        if e.iv > iv { w.pace.next = w.pace.next.saturating_sub(e.iv - iv); }
        e.iv = iv;
        if now < w.pace.next { return false; }
        w.pace.next = if now - w.pace.next >= iv { now + iv } else { w.pace.next + iv };
        true
    }
    /// dip102 SELLER (its own sender function's): the decision for the slot its tries are FOR (`lanes_of` / `sign` with that slot after it).
    /// -> the plan's tries a slot (None: SELLER's own number)
    pub fn look(&mut self, sh: &Shared, w: &SWin, slot: u64, now: u64) -> Option<u32> {
        let d = self.decide(sh, w, slot, now).filter(|d| d.on)?;
        let mt = sh.f47.sp1.max_tries.load(Ordering::Relaxed).clamp(1, sp::MAX_TRIES_HARD);
        self.st.as_ref()?.plans[d.p as usize].as_ref()?.0.arms[d.pa as usize].1.cells[d.cell as usize].as_ref()?.tries.map(|n| n.min(mt))
    }
    /// bestland (27 Dec): A DECISION IS GOOD FOR ONE SLOT AND ONE PLAN. SELLER and SELLER2 ask for it once, before a coin-slot's first try; a plan file that comes while
    /// that slot's tries are still going out has other arms and cells: the kept place in the OLD file named another arm's prices in the new one, or no arm
    /// at all (the sender thread ended there). Asked again for the tries that are left, by the plan in force now (their number and times stay the slot's)
    #[inline]
    pub fn renew(&mut self, sh: &Shared, w: &SWin, slot: u64, now: u64) {
        if self.w.get(&w.id).is_some_and(|e| e.slot == slot && e.ver != self.ver) { self.decide(sh, w, slot, now); }
    }
    /// dip105: the GBX fee (lamports) the plan gives the `i`-th GBX try of this try's slot (None: the plan does not send this slot, or its
    /// cell names no "gbx_fee": the key "gbx_fee" decides)
    pub fn gbx_fee(&self, tp: &Tp, i: u32) -> Option<u64> {
        if tp.t.grp != G_PLAN { return None; }
        let c = self.st.as_ref()?.plans[tp.p as usize].as_ref()?.0.arms.get(tp.pa as usize)?.1.cells.get(tp.cell as usize)?.as_ref()?;
        if c.gbx_fee.is_empty() { None } else { Some(c.gbx_fee[i as usize % c.gbx_fee.len()]) }
    }
    /// dip119: this try was priced by the plan's arm "sl3" (SELLER 3's own)
    pub fn own3(&self, tp: &Tp) -> bool { tp.t.grp == G_PLAN && self.st.as_ref().and_then(|s| s.plans[tp.p as usize].as_ref()).and_then(|p| p.0.arms.get(tp.pa as usize)).is_some_and(|a| a.0 == super::ps125_sl3plan2::ARM) }
    /// dip96: "tip_min_floors"
    #[inline]
    pub fn min_floors(&self) -> u8 { self.st.as_ref().map_or(sp::MIN_FLOORS as u8, |s| s.tip.floors) }
    /// the plan's lane list for this try (None: today's route)
    #[inline]
    pub fn lanes_of(&self, w: u64, slot: u64) -> Option<usize> {
        let d = self.w.get(&w).filter(|e| e.slot == slot && e.ver == self.ver)?.dec.filter(|d| d.on)?;
        self.lix[d.p as usize].get(d.pa as usize)?[d.cell as usize]
    }
    /// THE TRY'S PRICE (after every price rule of today: `price0`), counted as the slot's next. None: not a window of this part
    #[inline]
    pub fn sign(&mut self, w: &SWin, slot: u64, now: u64, price0: u64, cu_limit: u32) -> Option<Tp> {
        let st = self.st.as_ref()?;
        let e = self.w.get_mut(&w.id).filter(|e| e.slot == slot && e.ver == self.ver)?;
        let d = e.dec?;
        let (plan, tag) = st.plans[d.p as usize].as_ref()?;
        let i = e.cnt;
        e.cnt += 1;
        let ab = if st.ab != Ab::Off { if w.id & 1 == 1 { 1 } else { 2 } } else { 0 };
        let grp = if d.on { G_PLAN } else if d.would { G_TODAY } else { G_OUT };
        let last = if d.would { &mut e.in_slot } else { &mut e.out_slot };
        let first = *last != slot;
        *last = slot;
        let sl = slot_ns();
        let iv0 = w.pace.iv_at(now);
        let n0 = sl as f64 / iv0.max(1) as f64;
        let fee0 = psfeeab::fail_fee(cu_limit, price0);
        let mut t = T94 { w: w.id, n: w.n, slot, arm: d.arm, lt: d.lt, grp, plan: tag, ab, late: false, i, first, price: price0, price0, share: fee0, est: 0, why: d.why, x: T96::default() };
        let mut tp = Tp { price: None, t, p: d.p, pa: d.pa, cell: d.cell, dear: true, n0, seed: w.n as usize + w.id as usize, cu_limit, cu_plan: cu_limit };
        if d.would {
            let a = &plan.arms[d.pa as usize].1;
            let c = a.cells[d.cell as usize].as_ref()?;
            tp.dear = a.first_slots == 0 || now < w.st_ns.saturating_add(a.first_slots as u64 * sl);
            t.late = !tp.dear && (c.prices.len() > 1 || c.steps.len() > 1);
            // dip96: the cell's CU limit + the token account's address steps; its tip (only a cell with one of the new fields)
            let mut x = T96::default();
            if c.new96() {
                let n = if c.cu_limit.is_some() { *e.steps.get_or_insert_with(|| arbx::jitotip::ata_steps(&self.user, &w.mint)) } else { 0 };
                x = t96::of_step(c, &st.tip, i, tp.dear, slot, n);
                if x.cu > 0 { tp.cu_plan = x.cu; }
            }
            if first {
                let n = c.tries.unwrap_or(n0.round() as u32);
                let fee: u64 = c.slot(n, tp.dear, price0).iter().map(|x| psfeeab::fail_fee(tp.cu_plan, x.0) * x.1 as u64).sum();
                t.est = fee as i64 - (fee0 as f64 * n0).round() as i64;
            }
            if d.on {
                if let Some((_, p)) = c.price(i, tp.dear) { let p = p.min(sp::MAX_PRICE); tp.price = Some(p); t.price = p; }
                t.x = x;
                if let Some(n) = c.tries { t.share = sp::today_share(fee0, sp::interval(sl, n), iv0); }
            }
        }
        tp.t = t;
        Some(tp)
    }
    /// after the try went to its lane: its record's part, and once per covered slot what the plan sends / would send there
    pub fn note(&self, out: &crossbeam_channel::Sender<Out>, rec: &mut serde_json::Value, tp: &Tp, client: &str, kind: &str) {
        rec["sp1"] = tp.t.json();
        if !tp.t.first || tp.t.grp == G_OUT { return; }
        let Some(st) = &self.st else { return };
        let Some(c) = st.plans[tp.p as usize].as_ref().and_then(|p| p.0.arms.get(tp.pa as usize)).and_then(|a| a.1.cells.get(tp.cell as usize)).and_then(|c| c.as_ref()) else { return };
        let n = c.tries.unwrap_or(tp.n0.round() as u32);
        let ff = |p: u64| psfeeab::fail_fee(tp.cu_limit, p);
        let v = c.slot(n, tp.dear, tp.t.price0);
        let fee: u64 = v.iter().map(|x| psfeeab::fail_fee(tp.cu_plan, x.0) * x.1 as u64).sum();
        let mut r = serde_json::json!({"ev": "sp1_slot", "w": tp.t.w, "n": tp.t.n, "kind": kind, "arm": arm_name(tp.t.arm), "mint": rec["mint"], "slot": tp.t.slot, "client": client, "lt": LT[tp.t.lt as usize],
            "mode": if st.live { "live" } else { "log" }, "on": tp.t.grp == G_PLAN, "grp": GRP[tp.t.grp as usize], "plan": tp.t.plan, "tries": n, "tries_today": (tp.n0 * 100.0).round() / 100.0,
            "prices": v.iter().map(|x| serde_json::json!([x.0, x.1])).collect::<Vec<_>>(), "price_today": tp.t.price0, "dear": tp.dear, "fee": fee, "fee_today": (ff(tp.t.price0) as f64 * tp.n0).round() as u64, "extra": tp.t.est,
            "t": arbx::feeds::clock::now_ns()});
        if c.lanes.is_some() { r["lanes"] = c.lane_mix(tp.seed, n).into_iter().map(|x| (x.0, x.1.into())).collect::<serde_json::Map<String, serde_json::Value>>().into(); }
        if tp.t.ab > 0 { r["ab"] = (if tp.t.ab == 1 { "odd" } else { "even" }).into(); }
        // dip96: what the slot's tries carry beyond the price: [CU price, Jito tip, tries]; the most a fill pays; the CU limit; the floor cap
        if !c.tips.is_empty() {
            let cap = st.tip.cap.min(sp::MAX_TIP);
            let s = c.slot_tips(n, tp.dear, tp.t.price0);
            r["tips"] = s.iter().map(|x| serde_json::json!([x.0, x.1.min(cap), x.2])).collect::<Vec<_>>().into(); r["tip_max"] = s.iter().map(|x| x.1.min(cap)).max().into();
            if st.tip.ab { r["tip_ab"] = "tries".into(); }
        }
        if c.cu_limit.is_some() { r["cu_limit"] = tp.cu_plan.into(); r["cu_today"] = tp.cu_limit.into(); }
        if let Some(f) = c.floors { r["floors"] = f.into(); }
        let _ = out.send(Out::Rec(r));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tot { pub slots: u64, pub tries: u64, /// seen on chain (filled or failed); behind a dump in the dump's own slot, of those
    /// at most "sp1_near_slots" behind it; in its slot but AHEAD of it (dslot + ahead = "dump_tries": tries in a slot that had a dump)
    pub landed: u64, pub dslot: u64, pub near: u64, pub ahead: u64, pub failed: u64, pub fee: u64, /// the plan's extra / saved fees (failed planned tries)
    pub extra: u64, pub saved: u64, pub fills: u64, pub rz_n: u64, pub rz: i64 }
impl Tot {
    fn json(&self) -> serde_json::Value {
        let s = |x: u64| x as f64 / 1e9;
        serde_json::json!({"slots": self.slots, "tries": self.tries, "landed": self.landed, "dump_tries": self.dslot + self.ahead, "dump_slot": self.dslot, "near": self.near, "ahead": self.ahead, "failed": self.failed, "fee": s(self.fee), "extra": s(self.extra), "saved": s(self.saved), "fills": self.fills, "realized_n": self.rz_n, "realized": self.rz as f64 / 1e9})
    }
    fn add(&mut self, o: &Tot) { self.slots += o.slots; self.tries += o.tries; self.landed += o.landed; self.dslot += o.dslot; self.near += o.near; self.ahead += o.ahead; self.failed += o.failed; self.fee += o.fee; self.extra += o.extra; self.saved += o.saved; self.fills += o.fills; self.rz_n += o.rz_n; self.rz += o.rz; }
}
type Loaded = (String, std::result::Result<(Plan, String), String>);
/// one plan file: what was asked for, what is in force
#[derive(Default)]
pub struct PF { pub plan: Option<Arc<Plan>>, pub id: String, pub tag: &'static str, pub err: Option<String>, asked: Option<(String, String, Option<std::time::SystemTime>)>, pub(super) loading: bool, rx: Arc<Mutex<Option<Loaded>>> }
/// a price step's key: (group, plan, leader type, CU price, late, dip96: the Jito tip carried)
pub type StepKey = (u8, &'static str, u8, u64, bool, u64);
#[derive(Default)]
pub struct Sp1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    first_done: bool, pub used: bool,
    pub k: Keys, /// a live at the first read / the cap was reached: log until the key reads something else
    pub held: bool, pub budget: bool, pub eff: M3x,
    /// plan A, plan B
    pub f: [PF; 2],
    tries: FxHashMap<(u64, u32), T94>, tries_q: VecDeque<(u64, u32)>,
    /// a window's filling try
    pub done: FxHashMap<u64, T94>, done_q: VecDeque<u64>,
    /// by (group, plan, arm, leader type) and by price step
    pub by: BTreeMap<(u8, &'static str, u8, u8), Tot>, pub steps: BTreeMap<StepKey, Tot>,
    /// lamports: extra failed fees against today's sending, savings; covered slots' extra if every try lands and fails, by group
    pub extra: u64, pub saved: u64, pub est: [i64; 3],
    /// by slot % SEEN: (the slot, the highest place seen in it, how many)
    seen: Vec<(u64, u32, u32)>,
    status_at: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64, pub loads: u64,
    /// dip96
    pub tip: Tip96,
}
/// M3 with a default (off)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct M3x(pub M3);
impl Default for M3x { fn default() -> M3x { M3x(M3::Off) } }

impl PsLive {
    pub(super) fn sp1_start(&mut self) {
        self.bh90.sp1 = Sp1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.sp1_ctl_check(true);
    }
    pub(super) fn sp1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.sp1.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.sp1.ctl.as_mut() { c.2 = Instant::now(); }
        if force || mt != mt0 {
            if let Some(c) = self.bh90.sp1.ctl.as_mut() { c.1 = mt; }
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
            self.sp1_apply(got, &path);
        }
        self.sp1_load();
    }
    fn sp1_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip94").is_none() { r["dip94"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn sp1_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.bh90.sp1.first_done;
        self.bh90.sp1.first_done = true;
        let old = self.bh90.sp1.k.clone();
        let mut k = Keys::default();
        for (key, v) in &c.vals {
            match (*key, v) {
                (_, Kv::Absent) => {}
                (K_MODE, Kv::Val(x)) => k.mode = M3::parse(x.as_str().unwrap()).unwrap(), (K_MODE, Kv::Bad) => k.mode = old.mode,
                (K_PLAN | K_PLANB, v) => { let i = (*key == K_PLANB) as usize; k.plan[i].0 = match v { Kv::Val(x) => x.as_str().unwrap().trim().into(), _ => old.plan[i].0.clone() } }
                (K_SHA | K_SHAB, v) => { let i = (*key == K_SHAB) as usize; k.plan[i].1 = match v { Kv::Val(x) => x.as_str().unwrap().to_ascii_lowercase(), _ => old.plan[i].1.clone() } }
                (K_AB, Kv::Val(x)) => k.ab = Ab::parse(x.as_str().unwrap()).unwrap(), (K_AB, Kv::Bad) => k.ab = old.ab,
                (K_DUMP, Kv::Val(x)) => k.dump = x.as_f64().unwrap(), (K_DUMP, Kv::Bad) => k.dump = old.dump,
                (t, Kv::Val(x)) if t96::KEYS.contains(&t) => k.tip.put(t, x), (t, Kv::Bad) if t96::KEYS.contains(&t) => k.tip.keep(t, &old.tip),
                (K_NEAR, Kv::Val(x)) => k.near = x.as_f64().unwrap(), (K_NEAR, Kv::Bad) => k.near = old.near,
                (K_MAXT, Kv::Val(x)) => k.max_tries = x.as_u64().unwrap() as u32, (K_MAXT, Kv::Bad) => k.max_tries = old.max_tries,
                (_, Kv::Val(x)) => k.cap = (x.as_f64().unwrap() * 1e9).round() as u64, (_, Kv::Bad) => k.cap = old.cap,
            }
        }
        if c.any && (k.mode != M3::Off || !c.errs.is_empty()) { self.bh90.sp1.used = true; }
        if !self.bh90.sp1.used { self.bh90.sp1.k = k; return; }
        for (key, e) in &c.errs {
            self.bh90.sp1.ctl_errors += 1;
            self.sp1_out(false, serde_json::json!({"key": key, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip94: \"{key}\" REFUSED ({e}): the old value stays"));
        }
        // THE FIRST-READ HOLD
        if first && k.mode == M3::Live { self.bh90.sp1.held = true; }
        if k.mode != M3::Live { self.bh90.sp1.held = false; self.bh90.sp1.budget = false; self.tip96_reset(); }
        let lack = |k: &Keys, i: usize| k.mode != M3::Off && (i == 0 || k.ab == Ab::Two) && (k.plan[i].0.is_empty() || k.plan[i].1.is_empty());
        for (i, (a, b)) in [(K_PLAN, K_SHA), (K_PLANB, K_SHAB)].into_iter().enumerate() {
            if !lack(&k, i) || (lack(&old, i) && old.plan[i] == k.plan[i]) { continue; }
            self.bh90.sp1.ctl_errors += 1;
            let (key, how) = if i == 0 { (K_MODE, "every try stays today's") } else { (K_AB, "the even windows are sent as today") };
            self.sp1_out(false, serde_json::json!({"key": key, "err": if i == 0 { "no plan" } else { "no plan B" }, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip94: \"{key}\" needs \"{a}\" and \"{b}\": {how}"));
        }
        // dip105: the limit of tries a slot: the sender's at once; the plan files are read again under it (a file over it: refused, the plan
        // in force stays, held to the key by the sender)
        let was_mt = self.sh.f47.sp1.max_tries.load(Ordering::Relaxed);
        if k.max_tries != was_mt {
            self.sh.f47.sp1.max_tries.store(k.max_tries, Ordering::Relaxed);
            for f in self.bh90.sp1.f.iter_mut() { f.asked = None; }
            self.sp1_out(true, serde_json::json!({"dip94": {K_MAXT: k.max_tries}, "was": {"dip94": {K_MAXT: was_mt}}, "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip94: {NAME} at most {} tries a slot for one window (was {was_mt}; plan files are read again) ({path})", k.max_tries));
        }
        self.bh90.sp1.k = k;
        if first && self.bh90.sp1.held {
            self.sp1_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip94: \"{K_MODE}\" is HELD (live at the first read): it stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        self.sp1_effect(path);
        self.sp1_load();
    }
    /// what is in force: the keys, less the hold, the budget and a missing plan; the sender's copy; the RECORD part it needs
    pub(super) fn sp1_effect(&mut self, path: &str) {
        let g = &self.bh90.sp1;
        // (the tip keys are part of what is in force only while a plan in force has a tip)
        let sig = |s: &State| (s.live, s.ab, s.plans.each_ref().map(|p| p.as_ref().map(|p| p.1)), tips_in(s).then_some(s.tip));
        let was = self.sh.f47.sp1.st.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(sig);
        let mut m = g.k.mode;
        if m == M3::Live && (g.held || g.budget) { m = M3::Log; }
        let need = m != M3::Off;
        let pl = |i: usize| g.f[i].plan.as_ref().map(|p| (p.clone(), g.f[i].tag));
        if g.f[0].plan.is_none() { m = M3::Off; }
        let (was_m, ab, cap) = (g.eff.0, g.k.ab, g.k.cap);
        let st = (m != M3::Off).then(|| State { live: m == M3::Live, ab, plans: [pl(0), if ab == Ab::Two { pl(1) } else { None }], tip: g.k.tip });
        let now = st.as_ref().map(sig);
        let has96 = st.as_ref().is_some_and(tips_in);
        let tipk = g.k.tip;
        // (what the change line and record say)
        let plans: Vec<(&'static str, &'static str, serde_json::Value, String)> = st.iter().flat_map(|s| s.plans.iter().enumerate()).filter_map(|(i, p)| p.as_ref().map(|p| (["A", "B"][i], p.1, p.0.json(), p.0.desc()))).collect();
        self.bh90.sp1.eff = M3x(m);
        self.bh90.sp1.tip.has |= has96;
        // the windows' registration, the list and the tap run before the first window needs a verdict
        self.rec91_need_w(need, path);
        if now == was { return; }
        *self.sh.f47.sp1.st.lock().unwrap_or_else(|e| e.into_inner()) = st;
        self.sh.f47.sp1.ver.fetch_add(1, Ordering::Release);
        self.bh90.sp1.ctl_changes += 1;
        let what = if plans.is_empty() { "no plan".to_string() } else { plans.iter().map(|p| format!("plan {} \"{}\": {}", p.0, p.1, p.3)).collect::<Vec<_>>().join(" | ") };
        let how = match (m, ab) { (M3::Off, _) => "OFF: every try as today".to_string(), (M3::Log, _) => "LOG: recorded, every try as today".to_string(), (M3::Live, Ab::Off) => "LIVE in every window".to_string(),
            (M3::Live, Ab::Two) if plans.len() == 2 => "LIVE: plan A in ODD windows, plan B in even ones".to_string(), (M3::Live, _) => "LIVE in ODD windows (even ones as today: the control)".to_string() };
        let how = if has96 { format!("{how}; Jito tips at most {} lamports a try, paid by fills only{}", tipk.cap.min(sp::MAX_TIP), if tipk.ab { ", RANK TEST: every second try without" } else { "" }) } else { how };
        let mut j = serde_json::json!({"dip94": {K_MODE: m.s(), K_AB: ab.s(), K_CAP: cap as f64 / 1e9, "plans": plans.iter().map(|p| serde_json::json!({"side": p.0, "tag": p.1, "plan": p.2})).collect::<Vec<_>>()},
            "was": {"dip94": {K_MODE: was_m.s(), "plans": was.map(|w| w.2.into_iter().flatten().collect::<Vec<_>>())}}, "path": path});
        if has96 { j["dip94"]["tips"] = tipk.json(); }
        self.sp1_out(true, j, format!("  PRESEND LIVE LEDGER MODES dip94: {NAME} {how} | {what} | cap {:.3} SOL of extra failed-try fees (spent {:.4}) ({path})", cap as f64 / 1e9, self.bh90.sp1.extra as f64 / 1e9));
    }

    // ---- the plan file ----
    /// a new path / sha / file: read on a loader thread
    fn sp1_load(&mut self) {
        for i in 0..2 {
            let g = &mut self.bh90.sp1;
            let (path, sha) = g.k.plan[i].clone();
            let f = &mut g.f[i];
            if f.loading || g.k.mode == M3::Off || (i == 1 && g.k.ab != Ab::Two) || path.is_empty() || sha.is_empty() { continue; }
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let ask = (path.clone(), sha.clone(), mt);
            if f.asked.as_ref() == Some(&ask) { continue; }
            f.asked = Some(ask);
            f.loading = true;
            let slot = f.rx.clone();
            let lanes = ps62g::names_of(&ps62g::routes_of(&self.cfg.routes));
            let maxt = g.k.max_tries;
            let run = move || {
                let r = std::fs::read(&path).map_err(|e| format!("{path}: {e}")).and_then(|b| plan_of_max(&b, &sha, &lanes, maxt).map_err(|e| format!("{path}: {e}")));
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, r));
            };
            if std::thread::Builder::new().name("sp1-plan".into()).spawn(run).is_err() { let f = &mut self.bh90.sp1.f[i]; f.loading = false; f.asked = None; }
        }
    }
    fn sp1_load_take(&mut self) {
        for i in 0..2 {
            if !self.bh90.sp1.f[i].loading { continue; }
            let Some((path, r)) = self.bh90.sp1.f[i].rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { continue };
            self.bh90.sp1.f[i].loading = false;
            self.sp1_plan_set(i, &path, r);
        }
    }
    /// a plan (0 = A, 1 = B), or why it was refused: the one in force stays
    pub(super) fn sp1_plan_set(&mut self, i: usize, path: &str, r: std::result::Result<(Plan, String), String>) {
        let t = arbx::feeds::clock::now_ns();
        let side = ["A", "B"][i];
        match r {
            Ok((p, id)) => {
                self.bh90.sp1.loads += 1;
                let tag = tag_of(&p, &id);
                self.rec(serde_json::json!({"ev": "sp1_plan", "ok": true, "side": side, "tag": tag, "path": path, "sha256": id, "plan": p.json(), "t": t}));
                self.line(format!("  {NAME} FILE {side} \"{tag}\": {} ({path})", p.desc()));
                let f = &mut self.bh90.sp1.f[i];
                (f.plan, f.id, f.tag, f.err) = (Some(Arc::new(p)), id, tag, None);
            }
            Err(e) => {
                self.bh90.sp1.ctl_errors += 1;
                let kept = self.bh90.sp1.f[i].plan.as_ref().map(|_| self.bh90.sp1.f[i].tag);
                self.rec(serde_json::json!({"ev": "sp1_plan", "ok": false, "side": side, "path": path, "err": e, "in_use": kept, "t": t}));
                self.line(format!("  {NAME} FILE {side} REFUSED ({e}): {}", match &kept { Some(n) => format!("the plan \"{n}\" stays"), None => "no such plan: its tries stay today's".into() }));
                self.alert(arbx::alerts::Level::Warning, "dip_sp1_plan", side, "⏸️", "SEND PLAN file refused", arbx::alerts::format::Body::new().kv("why", e.clone()));
                self.bh90.sp1.f[i].err = Some(e);
            }
        }
        self.sp1_effect(path);
    }

    // ---- the accounting ----
    /// the sender's notes (sent before each try is registered: a registered try's note is here)
    pub(super) fn sp1_drain(&mut self) {
        while let Ok(t) = self.sh.f47.sp1.rx.try_recv() {
            let g = &mut self.bh90.sp1;
            { let x = g.by.entry(by_key(&t)).or_default(); x.tries += 1; x.slots += t.first as u64; }
            { let x = g.steps.entry(step_key(&t)).or_default(); x.tries += 1; x.slots += t.first as u64; }
            if t.first { g.est[t.grp as usize] += t.est; }
            g.tip.note(&t.x);
            if g.tries.insert((t.w, t.n), t).is_none() { g.tries_q.push_back((t.w, t.n)); }
            while g.tries_q.len() > KEEP_TRIES { if let Some(o) = g.tries_q.pop_front() { g.tries.remove(&o); } }
        }
    }
    pub(super) fn sp1_try(&self, w: u64, n: u32) -> Option<T94> { self.bh90.sp1.tries.get(&(w, n)).copied() }
    /// a failed try's fee: its group's and price step's; a planned try's part above today's sending into the cap
    pub(super) fn sp1_failed(&mut self, w: u64, n: u32, fee: u64) {
        let Some(t) = self.sp1_try(w, n) else { return };
        let d = if t.grp == G_PLAN { fee as i64 - t.share as i64 } else { 0 };
        let g = &mut self.bh90.sp1;
        let add = |x: &mut Tot| { x.failed += 1; x.fee += fee; if d > 0 { x.extra += d as u64; } else { x.saved += (-d) as u64; } };
        add(g.by.entry(by_key(&t)).or_default());
        add(g.steps.entry(step_key(&t)).or_default());
        if d > 0 { g.extra += d as u64; } else { g.saved += (-d) as u64; }
        if d > 0 { self.sp1_budget(); }
    }
    /// THE CAP (live only): reached = back to log, held there
    fn sp1_budget(&mut self) {
        let g = &self.bh90.sp1;
        if g.eff.0 != M3::Live || g.extra < g.k.cap { return; }
        let (x, cap) = (g.extra as f64 / 1e9, g.k.cap as f64 / 1e9);
        self.bh90.sp1.budget = true;
        self.rec(serde_json::json!({"ev": "sp1_budget", "why": K_CAP, "extra": x, "cap": cap, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  {NAME} CAP REACHED: extra failed-try fees {x:.4} >= {cap:.4} SOL: \"{K_MODE}\" back to LOG, every try as today again; to resume write \"log\", a higher \"{K_CAP}\", then \"live\""));
        self.alert(arbx::alerts::Level::Warning, "dip_sp1_budget", "cap", "⏸️", "SEND PLAN back to LOG: its fee cap was reached", arbx::alerts::format::Body::new().kv("extra fees", format!("{x:.4} SOL")).kv("cap", format!("{cap:.4} SOL")));
        self.sp1_effect("budget");
    }
    /// A RECORD OF THE MAIN LOOP (rec()): fill = the filling try's part (kept for the window's exit / realized records)
    pub(super) fn sp1_rec(&mut self, v: &mut serde_json::Value) {
        let Some(w) = v["w"].as_u64() else { return };
        match v["ev"].as_str() {
            Some("presend_live_fill") => {
                let Some(t) = v["n"].as_u64().and_then(|n| self.sp1_try(w, n as u32)) else { return };
                v["sp1"] = t.json();
                let g = &mut self.bh90.sp1;
                g.by.entry(by_key(&t)).or_default().fills += 1;
                g.steps.entry(step_key(&t)).or_default().fills += 1;
                if g.done.insert(w, t).is_none() { g.done_q.push_back(w); }
                while g.done_q.len() > KEEP_DONE { if let Some(o) = g.done_q.pop_front() { g.done.remove(&o); } }
                // dip96: this fill paid its Jito tip
                self.tip96_paid(t.x.tip);
            }
            // a try's landing (land_rec wrote where it landed): counted under its group and price step
            Some("presend_attempt_land") => {
                if !v["sp1"].is_object() || (v["res"] == "unseen" && !self.bh90.sp1.tip.has) { return; }
                let Some(t) = v["n"].as_u64().and_then(|n| self.sp1_try(w, n as u32)) else { return };
                if self.bh90.sp1.tip.has { self.tip96_land(&t, v); if v["res"] == "unseen" { return; } }
                let l = &v["sp1"]["land"];
                let (dslot, near, ahead) = (l["slot"] == true, l["near"] == true, l["ahead"].is_number());
                let g = &mut self.bh90.sp1;
                for x in [g.by.entry(by_key(&t)).or_default(), g.steps.entry(step_key(&t)).or_default()] { x.landed += 1; x.dslot += dslot as u64; x.near += near as u64; x.ahead += ahead as u64; }
            }
            Some("presend_live_exit") | Some("presend_live_close") => if let Some(t) = self.bh90.sp1.done.get(&w) { v["sp1"] = t.json(); },
            _ => {}
        }
    }
    /// an executed transaction's place in its block (on_exec; one branch without this part's keys): how many places the slot has is taken from the
    /// places seen: the highest x (n + 1) / n
    #[inline]
    pub(super) fn sp1_seen(&mut self, slot: u64, idx: u32) {
        let g = &mut self.bh90.sp1;
        if g.seen.is_empty() { g.seen = vec![(0, 0, 0); SEEN]; }
        let x = &mut g.seen[slot as usize % SEEN];
        if x.0 != slot { *x = (slot, 0, 0); }
        x.1 = x.1.max(idx); x.2 += 1;
    }
    fn sp1_places(&self, slot: u64) -> f64 {
        let g = &self.bh90.sp1;
        match g.seen.get(slot as usize % SEEN) { Some(&(s, m, n)) if s == slot && n > 0 => (m as f64 + 1.0) * (n as f64 + 1.0) / n as f64, _ => 0.0 }
    }
    /// WHERE A TRY LANDED against the dump: the nearest sell of the token by others with a price drop of "sp1_dump_pct" or more. "behind" / "ahead":
    /// parts of the slot = places in the block between them / the slot's places (DENSE's clock; the engine's own clock of 400 places a slot
    /// would press everything behind place 400 together). "slot": behind that sell in the SAME slot. None: no such sell in this slot or the one before
    pub(super) fn sp1_land(&self, v: &[&pl::Trade], slot: u64, idx: u32) -> Option<serde_json::Value> {
        let k = &self.bh90.sp1.k;
        let big = |t: &&&pl::Trade| !t.buy && t.user != self.user && (t.s == slot || t.s + 1 == slot) && (1.0 - t.p() / t.p_pre()) * 100.0 >= k.dump;
        let r4 = |x: f64| (x * 1e4).round() / 1e4;
        let drop = |t: &pl::Trade| r4((1.0 - t.p() / t.p_pre()) * 100.0);
        let part = |t: &pl::Trade| idx.abs_diff(t.i) as f64 / self.sp1_places(slot).max(idx.max(t.i) as f64 + 1.0);
        // (the nearest behind which it stands; "near" in the sell's OWN slot only, as DENSE counted: near / (behind + ahead in a dump's slot) is
        // its "share of tries right behind the sell": 420k v 50k expected about 11 v 5 %)
        if let Some(t) = v.iter().filter(big).filter(|t| (t.s, t.i) < (slot, idx)).max_by_key(|t| t.pos()) {
            if t.s == slot { let b = part(t); return Some(serde_json::json!({"sell_drop": drop(t), "behind": r4(b), "places": idx - t.i, "slot": true, "near": b <= k.near})); }
            // a dump later in its own slot counts before one in the slot before
            if !v.iter().filter(big).any(|t| t.s == slot && t.i > idx) { return Some(serde_json::json!({"sell_drop": drop(t), "slot": false, "near": false})); }
        }
        let t = v.iter().filter(big).filter(|t| t.s == slot && t.i > idx).min_by_key(|t| t.pos())?;
        Some(serde_json::json!({"sell_drop": drop(t), "ahead": r4(part(t)), "places": t.i - idx}))
    }
    pub(super) fn sp1_done(&self, w: u64) -> Option<T94> { self.bh90.sp1.done.get(&w).copied() }

    // ---- the tick, the status ----
    pub(super) fn sp1_tick(&mut self) {
        if self.bh90.sp1.ctl.is_some() { self.sp1_ctl_check(false); }
        if !self.bh90.sp1.used { return; }
        self.sp1_load_take();
        self.sp1_drain();
        self.sp1_rz();
        self.sp1_budget();
        if self.bh90.sp1.eff.0 != M3::Off && self.bh90.sp1.status_at.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.bh90.sp1.status_at = Some(Instant::now()); self.sp1_status_rec(); }
    }
    fn sp1_rz(&mut self) {
        while let Ok((t, pnl)) = self.sh.f47.sp1.rz_rx.try_recv() {
            let g = &mut self.bh90.sp1;
            for x in [g.by.entry(by_key(&t)).or_default(), g.steps.entry(step_key(&t)).or_default()] { x.rz_n += 1; x.rz += pnl; }
        }
    }
    /// a group's sum (of one plan, or of all)
    pub(super) fn sp1_grp(&self, g: u8, plan: Option<&str>) -> Tot { let mut s = Tot::default(); for (k, v) in &self.bh90.sp1.by { if k.0 == g && plan.is_none_or(|p| p == k.1) { s.add(v); } } s }
    /// the plans that have tries, by group: (group, tag)
    fn sp1_tags(&self) -> Vec<(u8, &'static str)> { let mut v: Vec<(u8, &'static str)> = self.bh90.sp1.by.keys().filter(|k| k.0 != G_OUT).map(|k| (k.0, k.1)).collect(); v.dedup(); v }
    pub(super) fn sp1_json(&self) -> serde_json::Value {
        let g = &self.bh90.sp1;
        let s = |x: u64| x as f64 / 1e9;
        let mut j = serde_json::json!({"name": NAME, "mode": g.eff.0.s(), "asked": g.k.mode.s(), "held": g.held, "budget": g.budget, "ab": g.k.ab.s(), "fee_cap": s(g.k.cap), "extra": s(g.extra), "saved": s(g.saved), "dump_pct": g.k.dump, "near_slots": g.k.near,
            "plans": g.f.iter().enumerate().filter(|(i, f)| f.plan.is_some() || f.err.is_some() || *i == 0).map(|(i, f)| serde_json::json!({"side": (["A", "B"][i]), "tag": f.tag, "sha256": f.id, "err": f.err, "plan": f.plan.as_ref().map(|p| p.json())})).collect::<Vec<_>>(),
            "groups": GRP.iter().enumerate().map(|(i, n)| (n.to_string(), self.sp1_grp(i as u8, None).json())).collect::<serde_json::Map<_, _>>(),
            "by_plan": self.sp1_tags().into_iter().map(|(i, p)| { let mut j = self.sp1_grp(i, Some(p)).json(); j["grp"] = GRP[i as usize].into(); j["plan"] = p.into(); j }).collect::<Vec<_>>(),
            "slot_extra_if_all_fail": {"plan": g.est[0] as f64 / 1e9, "today": g.est[1] as f64 / 1e9},
            "by": g.by.iter().map(|(k, v)| { let mut j = v.json(); j["grp"] = GRP[k.0 as usize].into(); j["plan"] = k.1.into(); j["arm"] = arm_name(k.2).into(); j["lt"] = LT[k.3 as usize].into(); j }).collect::<Vec<_>>(),
            "steps": g.steps.iter().map(|(k, v)| { let mut j = v.json(); j["grp"] = GRP[k.0 as usize].into(); j["plan"] = k.1.into(); j["lt"] = LT[k.2 as usize].into(); j["price"] = k.3.into(); j["late"] = k.4.into(); if k.5 > 0 { j["tip"] = k.5.into(); } j }).collect::<Vec<_>>(),
            "loads": g.loads, "ctl": {"changes": g.ctl_changes, "errors": g.ctl_errors}});
        if g.tip.has { j["tips"] = g.tip.json(&g.k.tip); }
        j
    }
    fn sp1_status_rec(&mut self) {
        let mut j = self.sp1_json();
        let g = &self.bh90.sp1;
        let tips = if g.tip.has { format!(" | {}", g.tip.text()) } else { String::new() };
        let part = |t: Tot| { format!("{} slot(s), {} tries, {} in a dump's slot ({} right behind it), {} fills, fees {:.4}, realized {:+.4}", t.slots, t.tries, t.dslot + t.ahead, t.near, t.fills, t.fee as f64 / 1e9, t.rz as f64 / 1e9) };
        let gr: Vec<String> = self.sp1_tags().into_iter().map(|(i, p)| format!("{} {}: {}", if i == G_PLAN { "PLAN" } else { "as TODAY, slots of" }, p, part(self.sp1_grp(i, Some(p))))).collect();
        let st: Vec<String> = g.steps.iter().filter(|(k, _)| k.0 == G_PLAN).map(|(k, v)| format!("{} {}{}{}: {}/{}/{}/{}/{:.4}", LT[k.2 as usize], k.3, if k.5 > 0 { format!(" + tip {}", k.5) } else { String::new() }, if k.4 { " late" } else { "" }, v.tries, v.dslot + v.ahead, v.near, v.fills, v.fee as f64 / 1e9)).collect();
        let l = format!("SP1 status: {} {}{} | extra fees {:.4} of {:.3} SOL (saved {:.4}) | {} | not covered {} tries | the plan's steps (tries/in a dump's slot/right behind it/fills/fees): {}{tips}", g.eff.0.s().to_uppercase(),
            match g.k.ab { Ab::Off => "every window", Ab::Odd => "odd windows", Ab::Two => "plan A odd, plan B even" }, if g.held { " (HELD)" } else if g.budget { " (CAP REACHED)" } else { "" }, g.extra as f64 / 1e9, g.k.cap as f64 / 1e9, g.saved as f64 / 1e9,
            if gr.is_empty() { "no covered slot yet".to_string() } else { gr.join(" | ") }, self.sp1_grp(G_OUT, None).tries, if st.is_empty() { "none".to_string() } else { st.join(", ") });
        j["ev"] = "sp1_status".into();
        j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(l);
    }
    /// the filter state's part (None until a key of this part was used)
    pub(super) fn sp1_fs(&self) -> Option<serde_json::Value> {
        let g = &self.bh90.sp1;
        g.used.then(|| { let mut j = serde_json::json!({K_MODE: g.eff.0.s(), K_AB: g.k.ab.s(), K_CAP: g.k.cap as f64 / 1e9, "sha256": g.f[0].id, "sha256_b": g.f[1].id}); if g.tip.has { j["tips"] = g.k.tip.json(); } j })
    }
    pub(super) fn sp1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.bh90.sp1.used { return None; }
        self.sp1_drain();
        self.sp1_rz();
        Some(self.sp1_json())
    }
    /// the RECORD list matters to a live plan ("when": "pass" on t2 / ra)
    pub(super) fn sp1_needs_list(&self) -> bool { let g = &self.bh90.sp1; g.eff.0 == M3::Live && g.f.iter().enumerate().any(|(i, f)| (i == 0 || g.k.ab == Ab::Two) && f.plan.as_ref().is_some_and(|p| p.arm("ra").is_some_and(|a| a.pass))) }
}
fn by_key(t: &T94) -> (u8, &'static str, u8, u8) { (t.grp, t.plan, t.arm, t.lt) }
fn step_key(t: &T94) -> StepKey { (t.grp, t.plan, t.lt, t.price, t.late, t.x.tip) }
/// dip96: a plan in force has a Jito tip step
fn tips_in(s: &State) -> bool { s.plans.iter().flatten().any(|p| p.0.arms.iter().any(|a| a.1.cells.iter().flatten().any(|c| c.tips.iter().any(|t| t.0 > 0)))) }
/// the file's bytes against its sha256, then its rules
pub fn plan_of(b: &[u8], sha: &str, lanes: &[String]) -> std::result::Result<(Plan, String), String> { plan_of_max(b, sha, lanes, sp::MAX_TRIES) }
/// dip105: `plan_of` under the key "sp1_max_tries"
pub fn plan_of_max(b: &[u8], sha: &str, lanes: &[String], max_tries: u32) -> std::result::Result<(Plan, String), String> {
    let got = sp::sha256_hex(b);
    if got != sha { return Err(format!("its sha256 is {got}, \"{K_SHA}\" says {sha}")); }
    // dip119: a file may name SELLER 3's own arm "sl3" too (cells "bam" and "harmonic" only); nobody takes it without SELLER 3's keys
    sp::parse_max(b, &super::ps125_sl3plan2::file_arms(), lanes, max_tries).and_then(|p| super::ps125_sl3plan2::plan_ok(&p).map(|_| (p, got)))
}
/// THE REALIZED TASK's side: the filling try's part on the realized record, the result back to the main loop
pub fn realized(t: &T94, rec: &mut serde_json::Value, sh: &Sp1Sh, pnl: i64) { rec["sp1"] = t.json(); let _ = sh.rz_tx.send((*t, pnl)); }

#[cfg(test)]
#[path = "dip94_sp1_tests.rs"]
pub mod dip94_sp1_tests;
