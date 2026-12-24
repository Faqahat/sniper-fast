// =====================================================================================================================
// dip91: TRADE ONLY WHERE A RIVAL WITH A GOOD RECENT RECORD IS TRYING. The pure core is src/rectap.rs (which rival txs count, the
// daily list, the per-token record sums REC, the rules); the feed's side is src/feeds (rec_tap_check / rec_tap_note, called from
// src/feeds/grpc.rs). Research, frozen: sniper-program-1224/keepskip SPEC_FROZEN_A (rules 1, 3, 4) and SPEC_FROZEN_B (the release).
//
// REC(token, slots a..b) = the records (the daily list: wallet -> q > 0) of the listed rivals that sent a failed / do-nothing try on
// the token, summed over the slots, each wallet once PER SLOT (rivald.py's sum: the numbers below were measured on it).
//
// KEYS (the ledger control file, read every ~10 s on its mtime; NO KEY OF THIS PART = dip90 byte for byte: the tap off, no record, no
// field, no line, no state, one branch / one relaxed load per hook). A rule's mode is off | log | live; a "live" at the run's FIRST read
// is HELD at log (write "log", then "live"):
//   "rec_preload"        /root/dip/rec_list.json   make_list.py's daily JSON (re-read on its mtime, on a loader thread)
//   "rec_max_age_h"      36 (1..240)   older than this (since it was made, or since the last slot it covers): the record rules fall back to
//                                      log (they fail OPEN: nothing withheld, nothing released, no bigger size) and say so
//   "t2_min_wh_n"        absent / 0 = off, 1..10; "t2_min_wh_n_mode": log (default) | live
//                        T2: a trigger whose whale has fewer than N positions in the whale ledger. live: skipped "wh_new" (decided LAST:
//                        only a trigger that would arm), and THE WHALE KEEPS LEARNING: the shadow's paper row c of that trigger goes into
//                        the ledger as a paper position, exactly as for a "wh_loss" skip (needs --presend-live-wh-learn paper: without it
//                        a new whale could never reach N, so live is REFUSED). (What the ledger learns from: every REALIZED position of a
//                        window whose arm wallet is known, T2 whales and re-arm dumpers; the shadow's row c of a skipped trigger. An armed
//                        window that never fills teaches it nothing.)
//   "ra_rec_gate"        off | log | live; "ra_rec_slots" 2 (1..5)
//                        a RE-ARM send slot s with REC(s-slots..s-1) == 0 sends nothing
//   "ra_nobounce"        off | log | live; "ra_nobounce_x" 1.005 (1.0..1.2)
//                        a RE-ARM send slot sends nothing while the curve SOL (after the last trade before the slot) is <= x times its
//                        value right after the arming dump
//   "rec_release"        off | log | live; "rec_release_min" 0.008 (0..1); "rec_release_fee_cap" 0.3, "rec_release_loss_cap" 0.3 (SOL)
//                        a slot held by BOT DEPTH (T2, RA), create_slot (T2) or the fresh-holders skip (RA) is sent anyway when
//                        REC(s-6..s-2) > min AND it passes the three rules above (whatever their mode: a known whale (t2_min_wh_n, else
//                        2) / a dumper with a dump history, a listed rival in s-1 or s-2, a bounce)
//   "rec_size_mult"      1.0 (1.0..2.0); "rec_size_min" 0.008 (0..1)
//                        a T2 / RA try signed while REC(s-6..s-2) > min spends size x mult, never above the per-buy cap. A value above
//                        1.0 at the first read is HELD at 1.0
// A bad value is refused (presend_live_ledger_mode {ok:false, key, err, dip91:true} + a REFUSED line) and the old value stays; a change
// writes {"dip91": {changed keys}} + one "PRESEND LIVE LEDGER MODES dip91: ..." line.
//
// WHERE: THE FEED THREAD hands over a listed payer's tries; THE MAIN LOOP puts them into the book (`rec91_drain`: when any executed tx
// arrives, before anything decides on it, a few hundred ns per try) and the book's sums sit in atomics the sender reads; THE SENDER
// judges every due try of a T2 / RA window (`judge`: no lock beyond one uncontended read lock, no wait, no RPC): what is KNOWN at that
// moment is used, slot s-1 included as far as its tries arrived (MEASURED r143-r145: 99.98% of the failed txs of slot s-1 are in before
// the first try of slot s).
//
// HELD WINDOWS. A window refused at its arm by create_slot / fresh-holders is not a window: nothing is armed, nothing is sent, the
// refusal's record is dip90's. While "rec_release" is on this part keeps it on a small list (`Held`) with its stops running (its last
// slot; T2: its whale sells, QUIET's verdict; RA: the next >= 6% sell, no >= 6% holder left, QUIET's count) and judges it once per slot.
// log: the slots it would have sent in go on its rec_held record. live: at the first slot that passes it is ARMED through the normal T2 /
// RA arm code (so every live gate decided there, the blocklist, the breaker, the one-position rule, the launch check, still applies; a
// refusal ends it), its own last slot unchanged, and the sender then sends only in slots that pass. At a create slot the whale is alone
// by definition: young_age, lone_whale and QUIET's arm rule (their inputs are the trades BEFORE the trigger) are part of the same
// refusal and are not asked again (MEASURED: 2,606 of 2,606 releasable slots of r134-r145 are lone-whale triggers).
//
// RECORDS: `rec_slot` once per (T2 / RA window, send slot): r1, r2, r5, vr, cls (the verdict), would {gate, nob, rel}, held (live: why
// nothing was sent); "rec" on presend_attempt, presend_live_fill, presend_live_realized (the filling try's), on
// presend_live_botdepth_withheld (would the release send it) and on the T2 / RA arm record; `rec_held` at a held window's end;
// `rec_list` at each list read; `rec_status` + a "REC status:" line each minute (slots, tries, fees, fills, realized P&L by verdict);
// run_end "dip91_rec"; the filter state part "dip91_rec".
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::feeds::RecTx;
use arbx::rectap::{self as rt, Book, Cells, List, Rec, Rules, VHist, WinIn, V};
use std::sync::atomic::{AtomicI64, AtomicU8};
use std::sync::RwLock;

pub const NAME: &str = "REC";
pub const K_PRE: &str = "rec_preload";
pub const K_AGE: &str = "rec_max_age_h";
pub const K_WH: &str = "t2_min_wh_n";
pub const K_WHM: &str = "t2_min_wh_n_mode";
pub const K_GATE: &str = "ra_rec_gate";
pub const K_SLOTS: &str = "ra_rec_slots";
pub const K_NOB: &str = "ra_nobounce";
pub const K_NOBX: &str = "ra_nobounce_x";
pub const K_REL: &str = "rec_release";
pub const K_RMIN: &str = "rec_release_min";
pub const K_RFEE: &str = "rec_release_fee_cap";
pub const K_RLOSS: &str = "rec_release_loss_cap";
pub const K_MULT: &str = "rec_size_mult";
pub const K_MMIN: &str = "rec_size_min";
pub const KEYS: [&str; 14] = [K_PRE, K_AGE, K_WH, K_WHM, K_GATE, K_SLOTS, K_NOB, K_NOBX, K_REL, K_RMIN, K_RFEE, K_RLOSS, K_MULT, K_MMIN];
/// the three rules with an off | log | live key of their own
const MODES: [&str; 3] = [K_GATE, K_NOB, K_REL];
pub const PRELOAD_DEF: &str = "/root/dip/rec_list.json";
pub const WHY_WH: &str = "wh_new";
pub const SK_GATE: &str = "rec_gate_withheld";
pub const SK_NOB: &str = "nobounce_withheld";
pub const SK_HELD: &str = "rec_held";
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
/// no listed try counted anywhere for this long = the tap is silent: a 0 means nothing. (On the tape of 20, 22 and 23 Dec about 130 come in
/// a second; the longest natural gap is 119-283 slots a day, 99% are <= 5 slots.)
pub const STALE_NS: u64 = 30_000_000_000;
const DRAIN_MAX: usize = 512;
const PRUNE_SLOTS: u64 = 64;
/// ended windows kept for their late landings / realized records
const KEEP: usize = 4096;
const HELD_MAX: usize = 256;
const END_KEEP: Duration = Duration::from_millis(1_000);
/// mints seen created (heads), for the tape's "a tx naming more than 2 tokens" rule
const KNOWN_MAX: usize = 400_000;

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub preload: String, pub max_age_h: f64, pub wh_n: u32, pub wh_mode: M3, pub gate: M3, pub slots: u64, pub nob: M3, pub nob_x: f64, pub rel: M3, pub rel_min: f64, pub rel_fee: u64, pub rel_loss: u64,
    pub mult: f64, pub mult_min: f64 }
impl Default for Keys {
    fn default() -> Keys { Keys { preload: PRELOAD_DEF.into(), max_age_h: 36.0, wh_n: 0, wh_mode: M3::Log, gate: M3::Off, slots: rt::RA_SLOTS, nob: M3::Off, nob_x: rt::NOB_X, rel: M3::Off, rel_min: rt::REL_MIN,
        rel_fee: 300_000_000, rel_loss: 300_000_000, mult: 1.0, mult_min: rt::REL_MIN } }
}
impl Keys {
    /// a rule of this part runs (log or live): the tap, the book, the records
    pub fn on(&self) -> bool { self.wh_n > 0 || self.gate != M3::Off || self.nob != M3::Off || self.rel != M3::Off || self.mult > 1.0 }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({K_PRE: self.preload, K_AGE: self.max_age_h, K_WH: self.wh_n, K_WHM: self.wh_mode.s(), K_GATE: self.gate.s(), K_SLOTS: self.slots, K_NOB: self.nob.s(), K_NOBX: self.nob_x,
            K_REL: self.rel.s(), K_RMIN: self.rel_min, K_RFEE: self.rel_fee as f64 / 1e9, K_RLOSS: self.rel_loss as f64 / 1e9, K_MULT: self.mult, K_MMIN: self.mult_min})
    }
    /// the whale count the release asks for: the key's N, else the frozen 2
    pub fn wh_need(&self) -> u32 { if self.wh_n > 0 { self.wh_n } else { rt::WH_MIN } }
}
#[derive(Debug, PartialEq)]
pub struct Ctl { pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }

fn check(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match k {
        K_PRE => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a path".into()),
        K_AGE => f(1.0, 240.0), K_WH => i(0, 10), K_SLOTS => i(1, 5), K_NOBX => f(1.0, 1.2), K_RMIN | K_MMIN => f(0.0, 1.0), K_RFEE | K_RLOSS => f(0.001, 100.0), K_MULT => f(1.0, 2.0),
        K_WHM => match x.as_str() { Some("log") | Some("live") => Ok(()), _ => Err("log | live".into()) },
        _ => x.as_str().and_then(M3::parse).map(|_| ()).ok_or_else(|| "off | log | live".into()),
    }
}
/// the control file's keys of this part (pure: unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let vals = KEYS.iter().map(|k| (*k, match o.get(*k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match check(k, x) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.to_string(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } },
    })).collect();
    // a misspelled key of this part is refused aloud (stage 2's "rec1*" keys are not this part's)
    for k in o.keys() {
        let mine = ["rec_", "ra_rec_", "ra_nobounce", "t2_min_wh"].iter().any(|p| k.starts_with(p));
        if mine && !KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown REC key"))); }
    }
    let any = !errs.is_empty() || o.keys().any(|k| KEYS.contains(&k.as_str()));
    Ok(Ctl { vals, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- the verdict classes
/// what a send slot of a T2 / RA window is counted under
pub const CLS: [&str; 9] = ["pass", "new_whale", "no_rival", "no_bounce", "no_rival+no_bounce", "unknown", "rel_bot_depth", "rel_create_slot", "rel_fresh_holders"];
const C_PASS: u8 = 0; const C_WH: u8 = 1; const C_GATE: u8 = 2; const C_NOB: u8 = 3; const C_BOTH: u8 = 4; const C_UNK: u8 = 5; const C_REL: u8 = 6;
pub const HELD: [&str; 3] = ["", "create_slot", "fresh_holders"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tot { /// send slots / of them live-withheld by this part
    pub slots: u64, pub withheld: u64, pub tries: u64, pub failed: u64, pub fee: u64, pub fills: u64, pub rz_n: u64, pub rz: i64 }
impl Tot {
    fn json(&self) -> serde_json::Value { serde_json::json!({"slots": self.slots, "withheld": self.withheld, "tries": self.tries, "failed": self.failed, "fee_failed": self.fee as f64 / 1e9, "fills": self.fills, "realized_n": self.rz_n, "realized": self.rz as f64 / 1e9}) }
}

/// one try's verdict, kept for its fill / failed-fee / realized accounting and its records
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct T91 { pub n: u32, pub slot: u64, pub v: V, pub cls: u8, pub sized: bool }
impl T91 {
    pub fn json(&self) -> serde_json::Value {
        let r = &self.v.r;
        let mut j = serde_json::json!({"r1": r7(r.r1), "r2": r7(r.r2), "r5": r7(r.r5), "cls": CLS[self.cls as usize]});
        if self.v.open { j["open"] = true.into(); }
        if self.sized { j["sized"] = true.into(); }
        j
    }
}
fn r7(x: f64) -> f64 { (x * 1e7).round() / 1e7 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }

/// a T2 / RA window as the sender and the main loop share it
#[derive(Debug)]
pub struct W91 { pub id: u64, pub mint: Pk, pub wi: WinIn, /// curve SOL right after the arming dump (RA) / the trigger's buy (T2)
    pub v0: u64, /// 0 | 1 create_slot | 2 fresh_holders: armed by the release rule: it sends only in slots that pass
    pub held: u8, pub cells: Arc<Cells>, pub vh: Mutex<VHist>,
    /// the slot judged last (its rec_slot record is written once), the tries
    last: AtomicU64, bd_last: AtomicU64, tries: Mutex<Vec<T91>> }
impl W91 {
    /// dip94's tests: a window as rec91_reg registers it
    #[cfg(test)]
    pub fn test(id: u64, mint: Pk, wi: WinIn, v0: u64, cells: Arc<Cells>, vh: VHist) -> Arc<W91> { Arc::new(W91 { id, mint, wi, v0, held: 0, cells, vh: Mutex::new(vh), last: AtomicU64::new(0), bd_last: AtomicU64::new(0), tries: Mutex::new(Vec::new()) }) }
    pub fn try_of(&self, n: u32) -> Option<T91> { self.tries.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|t| t.n == n).copied() }
}

/// what the main loop and the sender share (psctl47::Sh47's field: one per engine, no global)
#[derive(Default)]
pub struct RecSh {
    /// a rule runs: the sender judges its T2 / RA tries (one relaxed load per try with it off)
    pub on: AtomicBool,
    gate: AtomicU8, nob: AtomicU8, rel: AtomicU8,
    slots: AtomicU64, nob_x: AtomicU64, rel_min: AtomicU64, mult: AtomicU64, mult_min: AtomicU64, cap: AtomicU64,
    /// a usable list is in force; mono ns of the newest counted try (0: none yet)
    pub list_ok: AtomicBool, pub last_ns: AtomicU64,
    pub wins: RwLock<FxHashMap<u64, Arc<W91>>>,
    /// by kind [T2, RA] and verdict class
    pub tot: Mutex<[[Tot; 9]; 2]>,
    /// slots BOT DEPTH held [T2, RA] / of them the release would have sent (log) / released (live)
    pub bd_held: [AtomicU64; 2], pub bd_would: [AtomicU64; 2], pub bd_rel: [AtomicU64; 2],
    pub n_sized: AtomicU64,
    /// failed-try fees / realized P&L of released tries (the release's own budgets)
    pub rel_fee: AtomicU64, pub rel_rz: AtomicI64,
    /// the sender's work per judged try (nanoseconds)
    pub ns: Mutex<Ring>,
}
fn f(a: &AtomicU64) -> f64 { f64::from_bits(a.load(Ordering::Relaxed)) }
fn m3(a: &AtomicU8) -> M3 { match a.load(Ordering::Relaxed) { 1 => M3::Log, 2 => M3::Live, _ => M3::Off } }
fn m3_u(m: M3) -> u8 { match m { M3::Off => 0, M3::Log => 1, M3::Live => 2 } }
impl RecSh {
    #[inline]
    pub fn get(&self, id: u64) -> Option<Arc<W91>> { self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).cloned() }
    #[inline]
    pub fn open(&self, now_ns: u64) -> bool { let l = self.last_ns.load(Ordering::Relaxed); !self.list_ok.load(Ordering::Relaxed) || l == 0 || now_ns.saturating_sub(l) > STALE_NS }
    pub fn rules(&self) -> Rules { Rules { ra_slots: self.slots.load(Ordering::Relaxed), nob_x: f(&self.nob_x), rel_min: f(&self.rel_min) } }
    pub fn set(&self, k: &Keys, cap: u64) { self.set_on(k, cap, k.on()); }
    /// dip94: `on` = a rule of this part, or the SEND PLAN, which needs the windows' registration and the slots' verdicts
    pub fn set_on(&self, k: &Keys, cap: u64, on: bool) {
        self.slots.store(k.slots, Ordering::Relaxed); self.nob_x.store(k.nob_x.to_bits(), Ordering::Relaxed); self.rel_min.store(k.rel_min.to_bits(), Ordering::Relaxed);
        self.mult.store(k.mult.to_bits(), Ordering::Relaxed); self.mult_min.store(k.mult_min.to_bits(), Ordering::Relaxed); self.cap.store(cap, Ordering::Relaxed);
        self.gate.store(m3_u(k.gate), Ordering::Relaxed); self.nob.store(m3_u(k.nob), Ordering::Relaxed); self.rel.store(m3_u(k.rel), Ordering::Relaxed);
        self.on.store(on, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// the verdict on one due try of a T2 / RA window (None: the part off, another arm's window, a probe, a window armed before the keys)
pub struct Judged { pub w: Arc<W91>, pub v: V, pub slot: u64, /// what the try spends (the window's size, or x "rec_size_mult")
    pub spend: u64, pub sized: bool, released: bool, gate: bool, nob: bool, rel: bool }
impl Judged {
    fn cls(&self) -> u8 {
        if self.w.held > 0 { return C_REL + self.w.held; }
        if self.released { return C_REL; }
        if !self.w.wi.ra { return if self.w.wi.wh_ok { C_PASS } else { C_WH }; }
        match (self.v.gate, self.v.nob) { (true, true) => C_BOTH, (true, false) => C_GATE, (false, true) => C_NOB, _ => if self.v.open { C_UNK } else { C_PASS } }
    }
    /// BOT DEPTH would hold this slot: "rec_release" live and the slot passes -> true: it is sent (the caller skips the withhold)
    pub fn release_bd(&mut self, g: &RecSh) -> bool {
        // (a window the release armed is judged by its own slot rule below)
        if self.w.held > 0 { return self.rel; }
        let k = self.w.wi.ra as usize;
        let first = self.w.bd_last.swap(self.slot, Ordering::Relaxed) != self.slot;
        if first { g.bd_held[k].fetch_add(1, Ordering::Relaxed); if self.v.rel { (if self.rel { &g.bd_rel } else { &g.bd_would })[k].fetch_add(1, Ordering::Relaxed); } }
        self.released = self.rel;
        self.rel
    }
    /// the record part of a slot BOT DEPTH withheld
    pub fn bd_json(&self) -> serde_json::Value {
        let r = &self.v.r;
        serde_json::json!({"r1": r7(r.r1), "r2": r7(r.r2), "r5": r7(r.r5), "vr": r4(self.v.vr), "rel": self.v.rel})
    }
}

/// JUDGE one due try (before any gate: nothing is withheld here). `now`: mono ns
#[inline]
pub fn judge(sh: &Shared, w: &SWin, slot: u64, now: u64) -> Option<Judged> {
    let g = &sh.f47.rec;
    let x = g.get(w.id)?;
    let vr = x.vh.lock().unwrap_or_else(|e| e.into_inner()).before(slot) as f64 / x.v0.max(1) as f64;
    let v = rt::judge(&g.rules(), &x.wi, Some(&x.cells), slot, vr, g.open(now));
    let mult = f(&g.mult);
    let sized = mult > 1.0 && !v.open && v.r.r5 > f(&g.mult_min);
    let spend = if sized { ((w.spend as f64 * mult).round() as u64).min(g.cap.load(Ordering::Relaxed)).max(w.spend) } else { w.spend };
    Some(Judged { slot, sized: spend > w.spend, spend, released: false, gate: m3(&g.gate) == M3::Live && v.gate, nob: m3(&g.nob) == M3::Live && v.nob, rel: m3(&g.rel) == M3::Live && v.rel, v, w: x })
}

/// THE SLOT GATE of a try every other gate let through: the slot's record (once per window and slot), its count, and the live verdict:
/// Some(skip name) = nothing is sent. The try's verdict is kept for its records and accounting (before it can land)
pub fn slot_gate(g: &RecSh, j: &Judged, out: &crossbeam_channel::Sender<Out>, n: u32, now: u64) -> Option<&'static str> {
    let (w, v, slot) = (&j.w, &j.v, j.slot);
    let k = w.wi.ra as usize;
    let why = if w.held > 0 && !j.rel { Some(SK_HELD) } else if j.released || w.held > 0 { None } else if j.gate { Some(SK_GATE) } else if j.nob { Some(SK_NOB) } else { None };
    let cls = j.cls();
    let first = w.last.swap(slot, Ordering::Relaxed) != slot;
    if first {
        // (a held window's slot that does not pass is no send slot: not counted, no record)
        if why != Some(SK_HELD) {
            { let mut t = g.tot.lock().unwrap_or_else(|e| e.into_inner()); let t = &mut t[k][cls as usize]; t.slots += 1; if why.is_some() { t.withheld += 1; } }
            let r = &v.r;
            let mut rec = serde_json::json!({"ev": "rec_slot", "w": w.id, "kind": if w.wi.ra { "rearm" } else { "T2" }, "mint": b58(&w.mint), "slot": slot, "n": n, "r1": r7(r.r1), "r2": r7(r.r2), "r5": r7(r.r5),
                "vr": r4(v.vr), "cls": CLS[cls as usize], "would": {"gate": v.gate, "nob": v.nob, "rel": v.rel, "wh": !w.wi.wh_ok}, "t": arbx::feeds::clock::now_ns()});
            if v.open { rec["open"] = true.into(); }
            if let Some(y) = why { rec["held"] = y.into(); }
            if j.sized { rec["sized"] = j.spend.into(); }
            let _ = out.send(Out::Rec(rec));
        }
    }
    if why.is_none() {
        let mut t = w.tries.lock().unwrap_or_else(|e| e.into_inner());
        if t.len() >= 4096 { t.drain(..2048); }
        t.push(T91 { n, slot, v: *v, cls, sized: j.sized });
        if j.sized { g.n_sized.fetch_add(1, Ordering::Relaxed); }
    }
    g.ns.lock().unwrap_or_else(|e| e.into_inner()).add(arbx::fast::mono_ns().saturating_sub(now) as f32);
    why
}
/// the presend_attempt record of a T2 / RA try (base path and profile path; the try is already with its lane)
pub fn att_rec(g: &RecSh, rec: &mut serde_json::Value, w: u64, n: u32) {
    let Some(x) = g.get(w) else { return };
    let Some(t) = x.try_of(n) else { return };
    rec["rec"] = t.json();
    g.tot.lock().unwrap_or_else(|e| e.into_inner())[x.wi.ra as usize][t.cls as usize].tries += 1;
}

// ---------------------------------------------------------------------------------------------------------------- held windows
pub struct HT2 { pub t: pl::Trade, pub whale: Pk, pub pct: f64, pub bal: i64, pub age: u64, pub qkey: Option<u64>, pub qj: Option<serde_json::Value> }
pub struct HRa { pub dump: psrearm::RDump, pub holders: Vec<(Pk, i64)>, pub launch: Launch, pub chk_slot: u64, pub chk_t: u64, pub deferred: Option<(f64, &'static str)>, pub r5: Option<serde_json::Value>, pub s1: Option<super::pss1::S1V> }
pub enum HWin { T2(Box<HT2>), Ra(Box<HRa>) }
/// a window refused by create_slot (T2) / the fresh-holders skip (RA), kept while the release rule may still send it
pub struct Held { pub id: u64, pub mint: Pk, /// 1 create_slot (T2), 2 fresh_holders (RA)
    pub kind: u8, pub win: Option<HWin>, pub wi: WinIn, pub v0: u64, pub vh: VHist, pub cells: Arc<Cells>, /// the newest curve (vsol, vtok, fee rate, position)
    pub cur: (u64, u64, f64, (u64, u32, i32)), /// the first / last slot a try could be sent in; the slot judged last
    pub lo: u64, pub en: u64, at: u64, /// trades by others since `lo` (RA: QUIET's count)
    pub others: u32, /// RA: QUIET decided (it goes on)
    pub qdec: bool, pub end: Option<&'static str>, /// the slots judged: (slot, r1, r2, r5, vr) of those the rule would send
    pub pass: Vec<(u64, Rec, f64)>, pub judged: u32, /// a slot that passed but something blocked the arm (another window, our position)
    pub blocked: u32 }
/// an arm made by the release (read by trigger_kind0 / rearm_arm while they run)
pub struct RelNow { pub qkey: Option<u64>, pub qj: Option<serde_json::Value>, pub cur: (u64, u64, f64, (u64, u32, i32)), pub vh: VHist, pub others: u32, pub qdec: bool, pub lo: u64, pub kind: u8, pub rec: serde_json::Value }

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
type Loaded = std::result::Result<List, String>;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt { pub taps: u64, pub drain_cut: u64, pub lag_max_us: u64, /// T2 triggers whose whale is new: would skip (log) / skipped (live); their paper results credited
    pub wh_would: u64, pub wh_skip: u64, /// held windows kept / with a slot that passed / armed / refused at the arm / ended
    pub held: u64, pub held_pass: u64, pub held_armed: u64, pub held_refused: u64, pub held_ended: u64, pub held_slots: u64, pub held_ovf: u64, pub lists: u64, pub list_errs: u64, pub known_ovf: u64 }
#[derive(Default)]
pub struct Rec91 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    first_done: bool,
    /// what the file asks for / what is in force
    pub k: Keys, pub eff: Keys,
    /// a mode key read live at the first read: held at log until it reads something else ("rec_size_mult" likewise)
    pub held_keys: Vec<&'static str>, pub budget: Option<&'static str>,
    pub used: bool, /// a rule of this part runs
    pub on: bool, /// the tap, the list and the book run (a rule, or dip92's RECON needs them)
    pub tap: bool, pub need: bool,
    /// dip94: the SEND PLAN runs: the windows are registered and their slots judged too (as with every rule at "log")
    pub need_w: bool,
    pub book: Option<Book>, pub rx: Option<crossbeam_channel::Receiver<RecTx>>,
    known: FxHashSet<u64>,
    pub list: Option<Arc<List>>, list_path: Option<String>, list_mt: Option<std::time::SystemTime>, list_at: Option<Instant>, pub(super) loading: bool, load_rx: Arc<Mutex<Option<Loaded>>>,
    pub list_err: Option<String>, pub fallback: Option<String>,
    /// every window of this part (kept after its end for its landings); the armed ones are the sender's
    pub wins: FxHashMap<u64, Arc<W91>>, wins_q: VecDeque<u64>, ended: VecDeque<(u64, Instant)>,
    /// the largest spend signed for a window ("rec_size_mult")
    pub spend: FxHashMap<u64, u64>,
    pub held: Vec<Held>, hid: u64, pub rel_now: Option<RelNow>,
    /// a filled window's try, for its realized record
    pub done: FxHashMap<u64, (T91, bool)>,
    pub clock: u64, pruned: u64, status_at: Option<Instant>, on_at: Option<Instant>, feed0: [u64; 5],
    pub n: Cnt, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the main loop's added work per executed tx that had something to do / per slot (held windows), microseconds
    pub us: Ring, pub us_slot: Ring,
}
fn feed_n() -> [u64; 5] { let l = |a: &AtomicU64| a.load(Ordering::Relaxed); [l(&arbx::feeds::REC_TAP_SEEN), l(&arbx::feeds::REC_TAP_LISTED), l(&arbx::feeds::REC_TAP_SENT), l(&arbx::feeds::REC_TAP_DROPPED), l(&arbx::feeds::REC_TAP_NOLOGS)] }

impl PsLive {
    pub(super) fn rec91_start(&mut self) {
        self.bh90.rec = Rec91 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.rec91_ctl_check(true);
    }
    pub(super) fn rec91_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.rec.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.rec.ctl.as_mut() { c.2 = Instant::now(); }
        if force || mt != mt0 {
            if let Some(c) = self.bh90.rec.ctl.as_mut() { c.1 = mt; }
            // dip98: the size keys of the same edit first ("flag_size" live switches "rec_size_mult" off before it is read here)
            self.fs98_ctl_now();
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
            self.rec91_apply(got, &path);
        }
        self.rec91_list_check();
    }
    fn rec91_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip91").is_none() { r["dip91"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    fn rec91_refuse(&mut self, key: &str, err: String, path: &str, what: &str) {
        self.bh90.rec.ctl_errors += 1;
        self.rec91_out(false, serde_json::json!({"key": key, "err": err, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip91: \"{key}\" REFUSED ({err}): {what}"));
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn rec91_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.bh90.rec.first_done;
        self.bh90.rec.first_done = true;
        // the keys as the file says them: absent = default, a value = it, bad = the old value stays
        let old = self.bh90.rec.k.clone();
        let mut k = Keys::default();
        for (key, v) in &c.vals {
            let sol = |x: &serde_json::Value| (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64;
            match (*key, v) {
                (_, Kv::Absent) => {}
                (K_PRE, Kv::Val(x)) => k.preload = x.as_str().unwrap().trim().into(), (K_PRE, Kv::Bad) => k.preload = old.preload.clone(),
                (K_AGE, Kv::Val(x)) => k.max_age_h = x.as_f64().unwrap(), (K_AGE, Kv::Bad) => k.max_age_h = old.max_age_h,
                (K_WH, Kv::Val(x)) => k.wh_n = x.as_u64().unwrap() as u32, (K_WH, Kv::Bad) => k.wh_n = old.wh_n,
                (K_WHM, Kv::Val(x)) => k.wh_mode = M3::parse(x.as_str().unwrap()).unwrap(), (K_WHM, Kv::Bad) => k.wh_mode = old.wh_mode,
                (K_GATE, Kv::Val(x)) => k.gate = M3::parse(x.as_str().unwrap()).unwrap(), (K_GATE, Kv::Bad) => k.gate = old.gate,
                (K_SLOTS, Kv::Val(x)) => k.slots = x.as_u64().unwrap(), (K_SLOTS, Kv::Bad) => k.slots = old.slots,
                (K_NOB, Kv::Val(x)) => k.nob = M3::parse(x.as_str().unwrap()).unwrap(), (K_NOB, Kv::Bad) => k.nob = old.nob,
                (K_NOBX, Kv::Val(x)) => k.nob_x = x.as_f64().unwrap(), (K_NOBX, Kv::Bad) => k.nob_x = old.nob_x,
                (K_REL, Kv::Val(x)) => k.rel = M3::parse(x.as_str().unwrap()).unwrap(), (K_REL, Kv::Bad) => k.rel = old.rel,
                (K_RMIN, Kv::Val(x)) => k.rel_min = x.as_f64().unwrap(), (K_RMIN, Kv::Bad) => k.rel_min = old.rel_min,
                (K_RFEE, Kv::Val(x)) => k.rel_fee = sol(x), (K_RFEE, Kv::Bad) => k.rel_fee = old.rel_fee,
                (K_RLOSS, Kv::Val(x)) => k.rel_loss = sol(x), (K_RLOSS, Kv::Bad) => k.rel_loss = old.rel_loss,
                (K_MULT, Kv::Val(x)) => k.mult = x.as_f64().unwrap(), (K_MULT, Kv::Bad) => k.mult = old.mult,
                (K_MMIN, Kv::Val(x)) => k.mult_min = x.as_f64().unwrap(), (_, Kv::Bad) => k.mult_min = old.mult_min,
                _ => {}
            }
        }
        if c.any && (k.on() || !c.errs.is_empty()) { self.bh90.rec.used = true; }
        if !self.bh90.rec.used { return; }
        for (key, e) in &c.errs { self.rec91_refuse(key, e.clone(), path, "the old value stays"); }
        // THE FIRST-READ HOLD: a "live" (a size above 1.0) that the run's first read finds stays at log (1.0) until the key reads something else
        let live = |k: &Keys, key: &str| match key { K_WHM => k.wh_n > 0 && k.wh_mode == M3::Live, K_GATE => k.gate == M3::Live, K_NOB => k.nob == M3::Live, K_REL => k.rel == M3::Live, _ => k.mult > 1.0 };
        const RISK: [&str; 5] = [K_WHM, K_GATE, K_NOB, K_REL, K_MULT];
        if first { self.bh90.rec.held_keys = RISK.into_iter().filter(|x| live(&k, x)).collect(); } else { self.bh90.rec.held_keys.retain(|x| live(&k, x)); }
        if k.rel != M3::Live { self.bh90.rec.budget = None; }
        self.bh90.rec.k = k;
        if first {
            for key in self.bh90.rec.held_keys.clone() {
                let (kept, how) = if key == K_MULT { ("1.0", "write 1.0, then the value") } else { ("log", "write \"log\", then \"live\"") };
                self.rec91_out(false, serde_json::json!({"key": key, "err": "held", "kept": kept, "path": path}),
                    format!("  PRESEND LIVE LEDGER MODES dip91: \"{key}\" is HELD (present at the first read): it stays at {kept} until the key reads something else ({how})"));
            }
        }
        // what this run cannot do live
        if live(&self.bh90.rec.k.clone(), K_WHM) && !(self.cfg.wh_on() && self.cfg.wh_learn) && !live(&old, K_WHM) {
            self.rec91_refuse(K_WHM, "live needs --presend-live-wh-loss and --presend-live-wh-learn paper: without the paper learning a new whale never reaches the count".into(), path, "it runs as log, nothing is skipped");
        }
        self.rec91_effect(path);
        self.rec91_list_check();
    }
    /// what is in force now: the file's keys, less the first-read holds, the budget, what the run cannot do, and the list's state
    pub(super) fn rec91_effect(&mut self, path: &str) {
        // dip98: "flag_size" asked live: no "rec_size_mult" (the two are never multiplied)
        let no_mult = self.fs98_no_mult();
        let was = self.bh90.rec.eff.clone();
        let was_tap = self.bh90.rec.tap;
        let wh_can = self.cfg.wh_on() && self.cfg.wh_learn;
        let g = &mut self.bh90.rec;
        let mut e = g.k.clone();
        let log = |m: &mut M3| if *m == M3::Live { *m = M3::Log; };
        for h in &g.held_keys { match *h { K_WHM => log(&mut e.wh_mode), K_GATE => log(&mut e.gate), K_NOB => log(&mut e.nob), K_REL => log(&mut e.rel), _ => e.mult = 1.0 } }
        if g.budget.is_some() { log(&mut e.rel); }
        if !wh_can { log(&mut e.wh_mode); }
        if no_mult { e.mult = 1.0; }
        g.eff = e.clone();
        let on = e.on() || g.need_w;
        let tap = on || g.need;
        g.tap = tap;
        g.on = on;
        self.sh.f47.rec.set_on(&e, self.cfg.size_cap, on);
        if tap && !was_tap {
            let g = &mut self.bh90.rec;
            g.on_at = Some(Instant::now()); g.feed0 = feed_n(); g.status_at = Some(Instant::now());
            g.rx = Some(arbx::feeds::rec_tap_rx());
            g.book = Some(Book::new(g.list.clone().unwrap_or_default(), &[self.user]));
            self.rec91_tap();
        } else if !tap && was_tap {
            arbx::feeds::rec_tap_set(None);
            let g = &mut self.bh90.rec;
            g.rx = None; g.book = None; g.known.clear(); g.ended.clear();
        }
        if !on {
            for h in std::mem::take(&mut self.bh90.rec.held) { self.rec91_held_end(h, "off"); }
            self.sh.f47.rec.wins.write().unwrap_or_else(|e| e.into_inner()).clear();
        }
        // the release leaves live: the windows only it armed end
        if was.rel == M3::Live && e.rel != M3::Live { self.rec91_end_released(if self.bh90.rec.budget.is_some() { "rec_release_budget" } else { "rec_release_mode" }); }
        let (a, b) = (e.json(), was.json());
        if a != b {
            self.bh90.rec.ctl_changes += 1;
            let (mut ch, mut od, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
            for (key, v) in a.as_object().unwrap() { if b.get(key) != Some(v) { ch[key] = v.clone(); od[key] = b[key].clone(); txt.push(format!("{key} {} -> {v}", b[key])); } }
            let m = self.rec91_meaning();
            self.rec91_out(true, serde_json::json!({"dip91": ch, "was": {"dip91": od}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip91: {} ({path}) | {m}", txt.join(", ")));
            if e.mult != was.mult {
                self.line(format!("  *** REC SIZE: T2 / RE-ARM tries signed while REC(s-6..s-2) > {} now spend {:.2} x the window's size (cap {:.3} SOL a buy; was {:.2} x) ***", e.mult_min, e.mult, self.cfg.size_cap as f64 / 1e9, was.mult));
            }
        }
    }
    /// dip92 RECON needs the tap, the list and the book (or no longer): they run without any rule of this part
    pub(super) fn rec91_need(&mut self, need: bool, path: &str) {
        if self.bh90.rec.need == need { return; }
        self.bh90.rec.need = need;
        if need {
            // its records (rec_list, rec_list_state, rec_status, run_end dip91_rec) say the list's and the tap's state; the file's
            // "rec_preload" / "rec_max_age_h" count from now on (they were not read while no part used them)
            self.bh90.rec.used = true;
            self.rec91_ctl_check(true);
        }
        self.rec91_effect(path);
        self.rec91_list_check();
    }
    /// dip94: the SEND PLAN needs the windows' registration and the slots' verdicts (or no longer), on top of the tap, the list and the book
    pub(super) fn rec91_need_w(&mut self, need: bool, path: &str) {
        if self.bh90.rec.need_w == need { return; }
        self.bh90.rec.need_w = need;
        if need { self.bh90.rec.used = true; self.rec91_ctl_check(true); }
        self.rec91_effect(path);
        self.rec91_list_check();
    }
    fn rec91_meaning(&self) -> String {
        let e = &self.bh90.rec.eff;
        if !e.on() { return format!("{NAME} OFF: nothing"); }
        let mut v = Vec::new();
        if e.wh_n > 0 { v.push(format!("T2 whales with < {} ledger positions {}", e.wh_n, if e.wh_mode == M3::Live { "are SKIPPED (their paper result still teaches the ledger)" } else { "logged" })); }
        if e.gate != M3::Off { v.push(format!("RA slots with no listed rival in the last {} slot(s) {}", e.slots, if e.gate == M3::Live { "send NOTHING" } else { "logged" })); }
        if e.nob != M3::Off { v.push(format!("RA slots at <= {} x the post-dump curve {}", e.nob_x, if e.nob == M3::Live { "send NOTHING" } else { "logged" })); }
        if e.rel != M3::Off { v.push(format!("slots held by bot depth / create_slot / fresh holders with REC5 > {} that pass the rules {}", e.rel_min,
            if e.rel == M3::Live { format!("are SENT (caps {:.3} SOL fees, {:.3} SOL loss)", e.rel_fee as f64 / 1e9, e.rel_loss as f64 / 1e9) } else { "logged".into() })); }
        if e.mult > 1.0 { v.push(format!("SIZE x {} at REC5 > {}", e.mult, e.mult_min)); }
        format!("{NAME}: {}", v.join(" | "))
    }

    // ---- the list ----
    /// the preload's mtime check and its age (every control-file check): a new file is read on a loader thread
    fn rec91_list_check(&mut self) {
        if !self.bh90.rec.tap { return; }
        let g = &mut self.bh90.rec;
        if !g.loading {
            let path = g.k.preload.clone();
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let missing_said = mt.is_none() && g.list_path.as_deref() == Some(path.as_str());
            if (g.list_path.as_deref() != Some(path.as_str()) || mt != g.list_mt) && !missing_said {
                g.list_path = Some(path.clone()); g.list_mt = mt; g.loading = true;
                let slot = g.load_rx.clone();
                let run = move || { let r = std::fs::read(&path).map_err(|e| format!("{path}: {e}")).and_then(|b| rt::parse_list(&b).map_err(|e| format!("{path}: {e}"))); *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r); };
                if std::thread::Builder::new().name("rec-list".into()).spawn(run).is_err() { *g.load_rx.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("no loader thread".into())); }
            }
        }
        self.rec91_age();
    }
    /// the loader's answer
    fn rec91_list_take(&mut self) {
        if !self.bh90.rec.loading { return; }
        let Some(r) = self.bh90.rec.load_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.bh90.rec.loading = false;
        self.rec91_list_set(r);
    }
    /// a list (or why it was refused: the list in force stays)
    pub(super) fn rec91_list_set(&mut self, r: Loaded) {
        if !self.bh90.rec.tap { return; }
        let path = self.bh90.rec.k.preload.clone();
        let t = arbx::feeds::clock::now_ns();
        match r {
            Ok(l) => {
                let l = Arc::new(l);
                let age = self.rec91_age_h(&l);
                self.bh90.rec.n.lists += 1;
                self.bh90.rec.list_err = None;
                self.bh90.rec.list_at = Some(Instant::now());
                self.rec(serde_json::json!({"ev": "rec_list", "name": NAME, "ok": true, "path": path, "wallets": l.m.len(), "made": l.made, "to_slot": l.to_slot, "age_h": r4(age), "max_age_h": self.bh90.rec.eff.max_age_h, "t": t}));
                self.line(format!("  {NAME} LIST loaded: {} rivals with a good record, {age:.1} h old, covers slots to {} ({path})", l.m.len(), l.to_slot));
                if let Some(b) = self.bh90.rec.book.as_mut() { b.set_list(l.clone()); }
                self.bh90.rec.list = Some(l);
                self.rec91_tap();
            }
            Err(e) => {
                self.bh90.rec.n.list_errs += 1;
                self.rec(serde_json::json!({"ev": "rec_list", "name": NAME, "ok": false, "path": path, "err": e, "in_use": self.bh90.rec.list.as_ref().map(|l| l.m.len()), "t": t}));
                self.line(format!("  {NAME} LIST NOT loaded ({e}): {}", if self.bh90.rec.list.is_some() { "the last good list stays" } else { "NO LIST: the record rules only log and fail open" }));
                self.bh90.rec.list_err = Some(e);
            }
        }
        self.rec91_age();
    }
    fn rec91_age_h(&self, l: &List) -> f64 {
        let us = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000, x => x };
        l.age_h(arbx::feeds::clock::now_ns() / 1_000_000_000, self.sh.cur_slot(), us)
    }
    /// the feed tap follows the list
    fn rec91_tap(&mut self) {
        let g = &self.bh90.rec;
        if !g.tap { return; }
        arbx::feeds::rec_tap_set(Some(Arc::new(g.list.as_ref().map(|l| l.m.keys().copied().collect()).unwrap_or_default())));
    }
    /// a usable list is in force? (loud at each change; without one the record rules fail open: what live would hold is logged only)
    fn rec91_age(&mut self) {
        let bad = match &self.bh90.rec.list {
            None => if self.bh90.rec.loading { return } else { Some("no list".to_string()) },
            Some(l) => { let (a, m) = (self.rec91_age_h(l), self.bh90.rec.eff.max_age_h); (a > m).then(|| format!("the list is {a:.1} h old (max {m} h)")) }
        };
        self.sh.f47.rec.list_ok.store(bad.is_none(), Ordering::Relaxed);
        if let (Some(b), Some(old)) = (&bad, &self.bh90.rec.fallback) {
            // (said once; said again when it is another reason: "no list" -> a list that is too old)
            if (old == "no list") == (b == "no list") { self.bh90.rec.fallback = bad; return; }
        } else if bad.is_none() && self.bh90.rec.fallback.is_none() { return; }
        let e = &self.bh90.rec.eff;
        let live: Vec<&str> = [(K_GATE, e.gate == M3::Live), (K_REL, e.rel == M3::Live), (K_MULT, e.mult > 1.0), ("rec1", self.x90.arms[super::ps90_x::REC1].mode == M3::Live), (super::ps94_sp1::K_MODE, self.sp1_needs_list())].iter().filter(|x| x.1).map(|x| x.0).collect();
        let t = arbx::feeds::clock::now_ns();
        match &bad {
            Some(w) => {
                self.line(format!("  {NAME} LIST NOT USABLE ({w}): {} log only: nothing is withheld, released or sized on a record", if live.is_empty() { "the record rules".to_string() } else { format!("{} fall back to", live.join(", ")) }));
                if !live.is_empty() { self.alert(arbx::alerts::Level::Warning, "dip_rec_list", "list", "⏸️", "REC rules back to log: the rival list is not usable", arbx::alerts::format::Body::new().kv("why", w.clone())); }
            }
            None => self.line(format!("  {NAME} LIST usable again{}", if live.is_empty() { String::new() } else { format!(": {} live", live.join(", ")) })),
        }
        self.rec(serde_json::json!({"ev": "rec_list_state", "name": NAME, "ok": bad.is_none(), "why": bad, "live_keys": live, "t": t}));
        self.bh90.rec.fallback = bad;
    }

    // ---- the tap -> the book ----
    /// an executed tx arrived: the listed rivals' tries the feed handed over (they came before it) go into the book, BEFORE anything
    /// decides on this tx (nothing queued: one length read)
    #[inline]
    pub(super) fn rec91_drain(&mut self) {
        let g = &mut self.bh90.rec;
        if g.rx.as_ref().is_none_or(|r| r.is_empty()) { return; }
        let t0 = Instant::now();
        let (Some(rx), Some(book)) = (g.rx.take(), g.book.as_mut()) else { return };
        let det = &self.det;
        let now = arbx::feeds::clock::now_ns();
        let mut n = 0usize;
        let mut hit = false;
        let mut ms: Vec<Pk> = Vec::with_capacity(4);
        while let Ok(x) = rx.try_recv() {
            n += 1;
            g.n.taps += 1;
            ms.clear();
            let mut named = 0usize;
            for (i, k) in x.keys.iter().enumerate() {
                let f = det.followed(k);
                if (f || g.known.contains(&rt::head(k))) && !x.keys[..i].contains(k) { named += 1; if f { ms.push(*k); } }
            }
            book.add(x.slot, x.payer, &ms, named, x.kind);
            hit = true;
            g.n.lag_max_us = g.n.lag_max_us.max(now.saturating_sub(x.t_rx) / 1_000);
            if n >= DRAIN_MAX { g.n.drain_cut += 1; break; }
        }
        g.rx = Some(rx);
        // the tap is alive when tries of listed payers come in at all (whatever they name)
        if hit { self.sh.f47.rec.last_ns.store(arbx::fast::mono_ns().max(1), Ordering::Relaxed); }
        g.us.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// ONE EXECUTED TX with pump events, before its trades: the tokens it creates (for the "> 2 tokens" rule), the held windows' slot
    pub(super) fn rec91_exec(&mut self, x: &arbx::feeds::ExecInfo, launch_of: &impl Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        for c in &x.creates {
            let g = &mut self.bh90.rec;
            if g.known.len() < KNOWN_MAX { g.known.insert(rt::head(&c.mint)); } else { g.n.known_ovf += 1; }
        }
        let s = self.sh.cur_slot();
        if s > self.bh90.rec.clock { self.rec91_slot(s, launch_of, reactive_open); }
    }
    fn rec91_slot(&mut self, s: u64, launch_of: &impl Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        self.bh90.rec.clock = s;
        if s >= self.bh90.rec.pruned + PRUNE_SLOTS { self.bh90.rec.pruned = s; if let Some(b) = self.bh90.rec.book.as_mut() { b.prune(s); } }
        if self.bh90.rec.held.is_empty() { return; }
        let t0 = Instant::now();
        let mut i = 0;
        while i < self.bh90.rec.held.len() {
            if let Some(why) = self.rec91_held_why(i, s) { let h = self.bh90.rec.held.remove(i); self.rec91_held_end(h, why); continue; }
            if !self.rec91_held_judge(i, s, launch_of, reactive_open) { i += 1; }
        }
        self.bh90.rec.us_slot.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }

    // ---- the arm hooks ----
    /// a T2 / RE-ARM window is about to be handed to the sender: its shared state (nothing with the part off). T2: `wh` = the whale's ledger
    /// count; RA: `hist` = its dumper has a dump history
    #[allow(clippy::too_many_arguments)]
    pub(super) fn rec91_reg(&mut self, id: u64, ra: bool, mint: Pk, slot0: u64, v0: u64, cur: (u64, u64), wh: Option<u32>, hist: bool) {
        if !self.bh90.rec.on { return; }
        let need = self.bh90.rec.k.wh_need();
        let slot = self.sh.cur_slot();
        let g = &mut self.bh90.rec;
        let Some(b) = g.book.as_mut() else { return };
        let mut vh = VHist::new(slot0, v0);
        // (a trade behind the dump in the dump's own slot too: the end-to-end replay's catch)
        if cur.0 >= slot0 { vh.push(cur.0, cur.1); }
        let (held, vh) = match &g.rel_now { Some(r) => (r.kind, r.vh), None => (0, vh) };
        let w = Arc::new(W91 { id, mint, wi: WinIn { ra, wh_ok: ra || wh.is_some_and(|n| n >= need), hist_ok: !ra || hist }, v0, held, cells: b.ensure(&mint, slot), vh: Mutex::new(vh), last: AtomicU64::new(0), bd_last: AtomicU64::new(0), tries: Mutex::new(Vec::new()) });
        g.wins.insert(id, w.clone());
        g.wins_q.push_back(id);
        while g.wins_q.len() > KEEP { if let Some(o) = g.wins_q.pop_front() { g.wins.remove(&o); g.done.remove(&o); g.spend.remove(&o); } }
        self.sh.f47.rec.wins.write().unwrap_or_else(|e| e.into_inner()).insert(id, w);
    }
    /// disarm(): the sender's copy goes END_KEEP later, never at once: a pass that took the window's due try just before must still judge it
    /// (a landing finds the window here for longer)
    pub(super) fn rec91_end(&mut self, id: u64) { if self.bh90.rec.wins.contains_key(&id) { self.bh90.rec.ended.push_back((id, Instant::now())); } }
    fn rec91_end_sweep(&mut self) {
        if self.bh90.rec.ended.front().is_none_or(|e| e.1.elapsed() < END_KEEP) { return; }
        let mut g = self.sh.f47.rec.wins.write().unwrap_or_else(|e| e.into_inner());
        while let Some((id, _)) = self.bh90.rec.ended.front().filter(|e| e.1.elapsed() >= END_KEEP).copied() { g.remove(&id); self.bh90.rec.ended.pop_front(); }
    }
    /// ONE TRADE: the armed window's and the held windows' curve
    pub(super) fn rec91_trade(&mut self, t: &pl::Trade) {
        if let Some(w) = self.armed.get(&t.mint).and_then(|id| self.bh90.rec.wins.get(id)) { w.vh.lock().unwrap_or_else(|e| e.into_inner()).push(t.s, t.vsol); }
        if self.bh90.rec.held.is_empty() || !self.bh90.rec.held.iter().any(|h| h.mint == t.mint) { return; }
        let ours = t.user == self.user;
        let big = !t.buy && !ours && t.tok as i64 >= psrearm::RE_BIG;
        // (asked after the detector took the trade: rec91_trade runs behind det.trade)
        let none_left = !t.buy && !self.det.any_holder(&t.mint, psrearm::RE_BIG, &self.user);
        for h in self.bh90.rec.held.iter_mut().filter(|h| h.mint == t.mint) {
            h.vh.push(t.s, t.vsol);
            h.cur = (t.vsol, t.vtok, t.fr(), t.pos());
            match &h.win {
                None => {}
                Some(HWin::T2(x)) => if !t.buy && t.user == x.whale && h.end.is_none() { h.end = Some("whale_sold"); },
                Some(HWin::Ra(_)) => {
                    if !ours && t.s >= h.lo { h.others += 1; }
                    if h.end.is_none() { if big { h.end = Some("whale_dump"); } else if none_left { h.end = Some("no_holder"); } }
                }
            }
        }
    }

    // ---- T2: a new whale ----
    /// the "t2_min_wh_n" verdict on a T2 trigger: Some((its ledger count, N, live)) when the count is below N (None: the rule off / passed)
    pub(super) fn rec91_wh(&self, n: Option<u32>) -> Option<(u32, u32, bool)> {
        let e = &self.bh90.rec.eff;
        if !self.bh90.rec.on || e.wh_n == 0 { return None; }
        let n = n?;
        (n < e.wh_n).then_some((n, e.wh_n, e.wh_mode == M3::Live))
    }

    // ---- held windows ----
    /// the release rule keeps refused windows now (log or live)
    pub(super) fn rec91_holding(&self) -> bool { self.bh90.rec.on && self.bh90.rec.eff.rel != M3::Off && self.bh90.rec.rel_now.is_none() }
    /// a window refused by create_slot / the fresh-holders skip, after its (unchanged) skip record: kept when the rule could ever send it
    #[allow(clippy::too_many_arguments)]
    pub(super) fn rec91_hold(&mut self, mint: Pk, win: HWin, wi: WinIn, slot0: u64, v0: u64, cur: (u64, u64, f64, (u64, u32, i32)), lo: u64, en: u64) {
        if !self.rec91_holding() || !(wi.wh_ok && wi.hist_ok) { return; }
        let g = &mut self.bh90.rec;
        if g.held.len() >= HELD_MAX { g.n.held_ovf += 1; return; }
        let Some(b) = g.book.as_mut() else { return };
        g.hid += 1;
        g.n.held += 1;
        let mut vh = VHist::new(slot0, v0);
        if cur.3 .0 >= slot0 { vh.push(cur.3 .0, cur.0); }
        let cells = b.ensure(&mint, g.clock);
        let kind = match &win { HWin::T2(_) => 1, HWin::Ra(_) => 2 };
        g.held.push(Held { id: g.hid, mint, kind, win: Some(win), wi, v0, vh, cells, cur, lo, en, at: 0, others: 0, qdec: false, end: None, pass: Vec::new(), judged: 0, blocked: 0 });
    }
    /// why held window `i` ends now (at slot `s`)
    fn rec91_held_why(&mut self, i: usize, s: u64) -> Option<&'static str> {
        let h = &self.bh90.rec.held[i];
        if self.rearm_halted() { return Some("stopped"); }
        if let Some(w) = h.end { return Some(w); }
        if s > h.en { return Some("expired"); }
        if !self.det.followed(&h.mint) { return Some("token_gone"); }
        // QUIET's own verdict on a T2 trigger (its watch counts from the trigger, window or not)
        if let Some(HWin::T2(x)) = &h.win { return x.qkey.and_then(|k| self.qt.as_ref().and_then(|q| q.trigs.get(&k))).and_then(|t| t.stop).is_some_and(|x| x.0).then_some("quiet"); }
        // RA: the re-arm's QUIET rule on the same clock (once: at the first slot >= the arm slot + N, fewer than M trades by anyone but us)
        let q = self.rm.as_ref().map(|r| r.cfg.stop)?;
        let h = &mut self.bh90.rec.held[i];
        if h.qdec || s < h.lo + q.n { return None; }
        h.qdec = true;
        (h.others < q.m).then_some("quiet")
    }
    /// judge held window `i` for send slot `s` (once per slot). live and it passes: armed now. -> true: it left the list
    fn rec91_held_judge(&mut self, i: usize, s: u64, launch_of: &impl Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> bool {
        let open = self.sh.f47.rec.open(arbx::fast::mono_ns());
        let rules = self.sh.f47.rec.rules();
        let live = self.bh90.rec.eff.rel == M3::Live;
        let h = &mut self.bh90.rec.held[i];
        if s < h.lo || h.at >= s { return false; }
        h.at = s;
        let vr = h.vh.before(s) as f64 / h.v0.max(1) as f64;
        let v = rt::judge(&rules, &h.wi, Some(&h.cells), s, vr, open);
        h.judged += 1;
        if !v.rel { return false; }
        if h.pass.is_empty() { self.bh90.rec.n.held_pass += 1; }
        h.pass.push((s, v.r, vr));
        self.bh90.rec.n.held_slots += 1;
        if !live { return false; }
        // LIVE: nothing else may hold the token (one window per token, never two fills): the window waits, as a deferred re-arm does
        let mint = self.bh90.rec.held[i].mint;
        if self.armed.contains_key(&mint) || self.rearm_block(&mint).is_some() || reactive_open(&mint) || self.paused47_peek() || breaker_paused(&self.sh) { self.bh90.rec.held[i].blocked += 1; return false; }
        self.rec91_arm(i, s, v, launch_of, reactive_open);
        true
    }
    /// ARM held window `i` through the normal T2 / RA arm code (every gate decided there still applies)
    fn rec91_arm(&mut self, i: usize, s: u64, v: V, launch_of: &impl Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let mut h = self.bh90.rec.held.remove(i);
        let (mint, wid0) = (h.mint, self.wid);
        let Some(win) = h.win.take() else { return };
        let kind = h.kind;
        let rec = serde_json::json!({"held": HELD[kind as usize], "hid": h.id, "slot": s, "waited_slots": s.saturating_sub(h.lo), "r1": r7(v.r.r1), "r2": r7(v.r.r2), "r5": r7(v.r.r5), "vr": r4(v.vr)});
        let (qkey, qj) = match &win { HWin::T2(x) => (x.qkey, x.qj.clone()), HWin::Ra(_) => (None, None) };
        self.bh90.rec.rel_now = Some(RelNow { qkey, qj, cur: h.cur, vh: h.vh, others: h.others, qdec: h.qdec, lo: h.lo, kind, rec });
        match win {
            HWin::T2(x) => self.trigger_kind0(&x.t, x.whale, x.pct, x.bal, x.age, launch_of, reactive_open, None),
            HWin::Ra(x) => { let x = *x; if let Some(rm) = self.rm.as_mut() { rm.cur.insert(mint, h.cur); } self.rearm_arm(mint, x.dump, x.holders, x.launch, x.chk_slot, x.chk_t, x.deferred, x.r5, x.s1); }
        }
        self.bh90.rec.rel_now = None;
        let armed = self.armed.get(&mint).copied().filter(|id| *id > wid0);
        match armed { Some(_) => self.bh90.rec.n.held_armed += 1, None => self.bh90.rec.n.held_refused += 1 }
        self.rec91_held_rec(&h, if armed.is_some() { "armed" } else { "refused" }, armed);
    }
    fn rec91_held_end(&mut self, h: Held, why: &'static str) {
        self.bh90.rec.n.held_ended += 1;
        self.rec91_held_rec(&h, why, None);
    }
    /// a held window's record at its end: the slots the release would have sent in (nothing written for a window with none)
    fn rec91_held_rec(&mut self, h: &Held, why: &'static str, w: Option<u64>) {
        if h.pass.is_empty() { return; }
        let kind = h.kind;
        let p: Vec<serde_json::Value> = h.pass.iter().map(|(s, r, vr)| serde_json::json!([s, r7(r.r1), r7(r.r2), r7(r.r5), r4(*vr)])).collect();
        let mut r = serde_json::json!({"ev": "rec_held", "name": NAME, "hid": h.id, "held": HELD[kind as usize], "kind": if kind == 1 { "T2" } else { "rearm" }, "mint": b58(&h.mint), "lo": h.lo, "en_slot": h.en, "end": why,
            "judged": h.judged, "pass": p, "blocked": h.blocked, "mode": self.bh90.rec.eff.rel.s(), "t": arbx::feeds::clock::now_ns()});
        if let Some(w) = w { r["w"] = w.into(); }
        self.rec(r);
    }
    /// the windows only the release armed end (its budget / its mode left live)
    fn rec91_end_released(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.sh.f47.rec.wins.read().unwrap_or_else(|e| e.into_inner()).values().filter(|w| w.held > 0).map(|w| w.id).collect();
        for id in ids { self.disarm(id, why); }
    }

    // ---- the accounting ----
    /// a try of window `w` registered: a bigger spend ("rec_size_mult") is what its fill costs
    pub(super) fn rec91_att(&mut self, a: &Att) {
        if !self.bh90.rec.wins.contains_key(&a.w) || a.x46.spend <= self.w_spend(a.w) { return; }
        self.bh90.rec.spend.insert(a.w, a.x46.spend);
    }
    /// the largest spend signed for window `w` (None: the window's own size)
    #[inline]
    pub(super) fn rec91_spend(&self, w: u64) -> Option<u64> { self.bh90.rec.spend.get(&w).copied() }
    fn rec91_of(&self, w: u64, n: u32) -> Option<(Arc<W91>, T91)> { let x = self.bh90.rec.wins.get(&w)?; Some((x.clone(), x.try_of(n)?)) }
    /// a failed try's fee, by its verdict; a released try's into the release's own budget
    pub(super) fn rec91_failed(&mut self, w: u64, n: u32, fee: u64) {
        let Some((x, t)) = self.rec91_of(w, n) else { return };
        let g = &self.sh.f47.rec;
        { let mut m = g.tot.lock().unwrap_or_else(|e| e.into_inner()); let c = &mut m[x.wi.ra as usize][t.cls as usize]; c.failed += 1; c.fee += fee; }
        if t.cls >= C_REL { g.rel_fee.fetch_add(fee, Ordering::Relaxed); self.rec91_budget(); }
    }
    /// THE RELEASE'S BUDGETS (live only): a hit sends it back to log and holds it there
    fn rec91_budget(&mut self) {
        let (e, g) = (&self.bh90.rec.eff, &self.sh.f47.rec);
        if e.rel != M3::Live { return; }
        let (fee, rz) = (g.rel_fee.load(Ordering::Relaxed), g.rel_rz.load(Ordering::Relaxed));
        let (why, what) = if fee >= e.rel_fee { (K_RFEE, format!("failed-try fees of released slots {:.4} >= {:.4} SOL", fee as f64 / 1e9, e.rel_fee as f64 / 1e9)) }
            else if -rz >= e.rel_loss as i64 { (K_RLOSS, format!("realized on released slots {:+.4} <= -{:.4} SOL", rz as f64 / 1e9, e.rel_loss as f64 / 1e9)) } else { return };
        self.bh90.rec.budget = Some(why);
        self.rec(serde_json::json!({"ev": "rec_budget", "name": NAME, "why": why, "what": what, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  {NAME} RELEASE BUDGET REACHED ({why}: {what}): \"{K_REL}\" back to LOG (open positions still exit); write \"{K_REL}\": \"log\", then \"live\" to resume"));
        self.alert(arbx::alerts::Level::Warning, "dip_rec_budget", why, "⏸️", "REC release back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what));
        self.rec91_effect("budget");
    }
    /// A RECORD OF THE MAIN LOOP (rec()): a T2 / RA arm record gets the token's REC at its first send slot, a fill the filling try's
    /// verdict; the fill is kept for its realized record
    pub(super) fn rec91_rec(&mut self, v: &mut serde_json::Value) {
        let arm = match v["ev"].as_str() { Some("presend_live_arm") => true, Some("presend_live_fill") => false, _ => return };
        let Some(w) = v["w"].as_u64() else { return };
        let Some(x) = self.bh90.rec.wins.get(&w).cloned() else { return };
        if arm {
            let s = v["arm_slot"].as_u64().or_else(|| v["trig"]["slot"].as_u64().map(|s| s + 1)).unwrap_or(0);
            let r = x.cells.read(s);
            v["rec"] = serde_json::json!({"r1": r7(r.r1), "r2": r7(r.r2), "r5": r7(r.r5), "wh_ok": x.wi.wh_ok, "hist_ok": x.wi.hist_ok});
            if let Some(r) = &self.bh90.rec.rel_now { v["rec_release"] = r.rec.clone(); }
            return;
        }
        let Some(t) = v["n"].as_u64().and_then(|n| x.try_of(n as u32)) else { v["rec"] = serde_json::Value::Null; return };
        v["rec"] = t.json();
        if t.sized { v["spend"] = self.w_spend(w).into(); }
        self.sh.f47.rec.tot.lock().unwrap_or_else(|e| e.into_inner())[x.wi.ra as usize][t.cls as usize].fills += 1;
        self.bh90.rec.done.insert(w, (t, x.wi.ra));
    }
    pub(super) fn rec91_done(&self, w: u64) -> Option<(T91, bool)> { self.bh90.rec.done.get(&w).copied() }

    // ---- the tick, the status ----
    pub(super) fn rec91_tick(&mut self) {
        if self.bh90.rec.ctl.is_some() { self.rec91_ctl_check(false); }
        if !self.bh90.rec.tap { return; }
        self.rec91_list_take();
        self.rec91_end_sweep();
        self.rec91_drain();
        self.rec91_budget();
        if self.bh90.rec.status_at.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.bh90.rec.status_at = Some(Instant::now()); self.rec91_status_rec(); }
    }
    fn rec91_json(&self) -> serde_json::Value {
        let (g, sh) = (&self.bh90.rec, &self.sh.f47.rec);
        let ld = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let mut j = g.eff.json();
        j["name"] = NAME.into();
        j["on_s"] = g.on_at.map(|t| t.elapsed().as_secs()).into();
        j["asked"] = g.k.json();
        j["held_keys"] = serde_json::json!(g.held_keys);
        j["budget"] = g.budget.into();
        let now = arbx::fast::mono_ns();
        let last = ld(&sh.last_ns);
        j["open"] = sh.open(now).into();
        j["idle_s"] = (last != 0).then(|| r4(now.saturating_sub(last) as f64 / 1e9)).into();
        j["list"] = serde_json::json!({"ok": ld_ok(sh), "why": g.fallback, "wallets": g.list.as_ref().map(|l| l.m.len()), "made": g.list.as_ref().map(|l| l.made), "to_slot": g.list.as_ref().map(|l| l.to_slot),
            "age_h": g.list.as_ref().map(|l| r4(self.rec91_age_h(l))), "err": g.list_err, "reads": g.n.lists, "errors": g.n.list_errs});
        let f1 = feed_n();
        let d = |i: usize| f1[i].saturating_sub(g.feed0[i]);
        j["feed"] = serde_json::json!({"seen": d(0), "listed": d(1), "sent": d(2), "dropped": d(3), "no_logs": d(4), "queue": g.rx.as_ref().map(|r| r.len()), "taken": g.n.taps, "drain_cut": g.n.drain_cut, "lag_max_us": g.n.lag_max_us});
        if let Some(b) = &g.book { let c = &b.n; j["book"] = serde_json::json!({"tokens": b.len(), "newest": b.newest, "noop": c.noop, "early": c.early, "buy": c.buy, "new": c.new, "no_tok": c.no_tok, "multi": c.multi, "late": c.late, "own": c.own, "tok_ovf": c.tok_ovf, "max_w": c.max_w}); }
        let t = *sh.tot.lock().unwrap_or_else(|e| e.into_inner());
        for (k, nm) in ["t2", "ra"].iter().enumerate() {
            let mut o = serde_json::json!({});
            for (i, c) in CLS.iter().enumerate() { if t[k][i] != Tot::default() { o[*c] = t[k][i].json(); } }
            j["by"][*nm] = o;
        }
        let two = |a: &[AtomicU64; 2]| serde_json::json!([ld(&a[0]), ld(&a[1])]);
        j["bot_depth"] = serde_json::json!({"held": two(&sh.bd_held), "would_release": two(&sh.bd_would), "released": two(&sh.bd_rel)});
        j["held"] = serde_json::json!({"now": g.held.len(), "kept": g.n.held, "with_pass": g.n.held_pass, "slots": g.n.held_slots, "armed": g.n.held_armed, "refused": g.n.held_refused, "ended": g.n.held_ended, "overflow": g.n.held_ovf});
        j["wh_new"] = serde_json::json!({"would": g.n.wh_would, "skipped": g.n.wh_skip, "ledger": self.whs.paper.credits});
        j["release_budget"] = serde_json::json!({"fees": ld(&sh.rel_fee) as f64 / 1e9, "realized": sh.rel_rz.load(Ordering::Relaxed) as f64 / 1e9});
        j["sized_tries"] = ld(&sh.n_sized).into();
        let ((a, b), (c, e), (p, q)) = (g.us.pct(), g.us_slot.pct(), sh.ns.lock().unwrap_or_else(|e| e.into_inner()).pct());
        j["speed_us"] = serde_json::json!({"drain_p50": r4(a as f64), "drain_p99": r4(b as f64), "slot_p50": r4(c as f64), "slot_p99": r4(e as f64), "try_p50": r4(p as f64 / 1e3), "try_p99": r4(q as f64 / 1e3)});
        j["ctl"] = serde_json::json!({"changes": g.ctl_changes, "errors": g.ctl_errors});
        j
    }
    fn rec91_status_rec(&mut self) {
        let mut j = self.rec91_json();
        let t = *self.sh.f47.rec.tot.lock().unwrap_or_else(|e| e.into_inner());
        let part = |k: usize| -> String {
            let v: Vec<String> = CLS.iter().enumerate().filter(|(i, _)| t[k][*i].slots + t[k][*i].tries > 0).map(|(i, c)| { let x = &t[k][i]; format!("{c} {}{}/{}/{} {:+.3}", x.slots, if x.withheld > 0 { format!(" ({} held)", x.withheld) } else { String::new() }, x.tries, x.fills, x.rz as f64 / 1e9 - x.fee as f64 / 1e9) }).collect();
            if v.is_empty() { "none".into() } else { v.join(", ") }
        };
        let e = &self.bh90.rec.eff;
        let l = format!("REC status: new whale {} | RA rival gate {} | RA no-bounce {} | release {} | size x {} | list {} | tap: {} tries of listed rivals on {} token(s){} | slots/tries/fills net SOL by verdict: T2 {} ; RA {} | bot depth held T2 {} RA {}, release would send {} / {}, sent {} / {} | held windows now {} kept {} would send {} slot(s) armed {} | new whales would {} skipped {}",
            if e.wh_n > 0 { format!("{} (< {})", e.wh_mode.s(), e.wh_n) } else { "off".into() }, e.gate.s(), e.nob.s(), e.rel.s(), e.mult,
            match &self.bh90.rec.fallback { Some(w) => format!("NOT USABLE ({w})"), None => format!("{} rivals, {} h old", j["list"]["wallets"], j["list"]["age_h"]) },
            self.bh90.rec.n.taps, self.bh90.rec.book.as_ref().map_or(0, |b| b.len()), if j["open"] == true { " (SILENT: the rules fail open)" } else { "" }, part(0), part(1),
            j["bot_depth"]["held"][0], j["bot_depth"]["held"][1], j["bot_depth"]["would_release"][0], j["bot_depth"]["would_release"][1], j["bot_depth"]["released"][0], j["bot_depth"]["released"][1],
            self.bh90.rec.held.len(), self.bh90.rec.n.held, self.bh90.rec.n.held_slots, self.bh90.rec.n.held_armed, self.bh90.rec.n.wh_would, self.bh90.rec.n.wh_skip);
        j["ev"] = "rec_status".into();
        j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(l);
    }
    /// the filter state's part (None until a rule of this part was on / a key refused)
    pub(super) fn rec91_fs(&self) -> Option<serde_json::Value> { self.bh90.rec.used.then(|| { let mut j = self.bh90.rec.eff.json(); if let Some(o) = j.as_object_mut() { o.remove(K_PRE); } j["list_ok"] = ld_ok(&self.sh.f47.rec).into(); j }) }
    pub(super) fn rec91_finish(&mut self) -> Option<serde_json::Value> {
        if !self.bh90.rec.used { return None; }
        for h in std::mem::take(&mut self.bh90.rec.held) { self.rec91_held_end(h, "run_end"); }
        Some(self.rec91_json())
    }
}
fn ld_ok(sh: &RecSh) -> bool { sh.list_ok.load(Ordering::Relaxed) }

/// the re-arm's dumper has a dump history (FRESHWHALE's input; unknown = yes, as the research)
pub fn ra_hist(r5: Option<&serde_json::Value>) -> bool { r5.and_then(|j| j["wh_dumps"].as_u64()) != Some(0) }

/// THE REALIZED TASK's side: the filling try's verdict on the realized record; the result into its class (a released one into the
/// release's budget)
pub fn realized(d: &(T91, bool), rec: &mut serde_json::Value, sh: &RecSh, pnl: i64) {
    rec["rec"] = d.0.json();
    { let mut m = sh.tot.lock().unwrap_or_else(|e| e.into_inner()); let c = &mut m[d.1 as usize][d.0.cls as usize]; c.rz_n += 1; c.rz += pnl; }
    if d.0.cls >= C_REL { sh.rel_rz.fetch_add(pnl, Ordering::Relaxed); }
}

#[cfg(test)]
#[path = "dip91_rec_tests.rs"]
mod dip91_rec_tests;
