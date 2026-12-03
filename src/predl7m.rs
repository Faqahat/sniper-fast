// =====================================================================================================================
// dip62m (owner 12-01): THE RULES of two more arm kinds on the PD7 machinery, PURE (no clock, no I/O). The engine wrapper is
// src/bin/snipe_engine/ps62m.rs (log / live modes, the lists, the hot keys, the records).
//
// SPLIT (kind 3, "split"; studies ~/sniper-studies/sniper-newps-1201/SPLIT.md and sniper-splitcheck1201/FINDINGS.md): buy a listed
// seller's NEXT tranche.
//   ARM    (slot sa) a LISTED wallet sells >= 10% and < 70% of what it held before this sell; what it still holds (rem) >= 4% of
//          supply; token age >= 5 slots. Cancelled when the wallet is at <= rem / 2 in sa or sa + 1. One window per token.
//   SEND   slots sa+2 ..= sa+20, k tries per slot, until the wallet's qualifying sale (balance <= floor(rem / 2)).
//          per slot: ref = the curve at the end of the previous slot; send only if 35 <= ref <= 110 SOL; STOP FOR GOOD when
//          ref < 0.85 x the curve right after the arming sale; RIVAL GATE: send only if MORE than 2 other payers had failed buys
//          on the mint in slots s-21 ..= s-2 (the count is given by the caller; None = no rival tap: not sent).
//   FILL   on chain: the wallet's token account <= floor(rem / 2) or closed (PD7's two Lighthouse variants), and min tokens out so
//          that the curve AFTER our buy is <= ref - 0.4 x (ref - floor), floor = K / (K / ref + rem).
// DEVX (kind 4, "devx"; study ~/sniper-studies/sniper-3k4h1201/FINDINGS.md 2 and 8 "B1"): backrun a listed serial dev's full exit.
//   ARM    a LISTED wallet buys in the token's CREATE slot (creator or not) and then holds >= 2% of supply.
//   SEND   from create slot + the dev's delay, k tries per slot, until its full exit (balance <= floor(1.5% of what it bought))
//          or 150 slots after the create.
//   FILL   on chain: the dev's token account <= floor(0.015 x bought) or closed, and min tokens out = the stricter of 2/3 of the
//          tokens our size gets on the curve predicted after the dev sells everything it holds (ref = the curve at the end of the
//          previous slot) and the price cap: the curve after our buy <= ref - 0.4 x (ref - floor), floor = that predicted curve.
// Every number above is a parameter (MParams; the wrapper's hot keys); the values named are the defaults.
// THE PAPER of both: PD7's own (predl7::Core::paper_with: our buy at each position row behind the qualifying sale, every other trade
// left on the tape), priced with a 1-slot AND a 5-slot exit, one paper position at a time per kind and exit.
// Balances are the caller's (the PD7 rule's own per-token book): this file never tracks a wallet it does not watch.
// =====================================================================================================================
use crate::predl7 as p7;
use crate::predl7::{Cell, Tp, Tr};
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};

pub const SPLIT: u8 = 3;
pub const DEVX: u8 = 4;
pub const KINDS: [&str; 2] = ["split", "devx"];
/// a kind's index (0 SPLIT, 1 DEVX)
#[inline]
pub fn ix(kind: u8) -> usize { if kind == DEVX { 1 } else { 0 } }

// ---- THE PARAMETERS (dip62m hot keys: every number of both rules; DEFAULT = the studies' values) ---------------------------
/// SPLIT's parameters. ARM-TIME (a window keeps the ones of its arm): k, sold_lo / sold_hi, rem_min_pct, age_min, first / last, f,
/// half. PER-SLOT (the current ones decide each new slot's verdict of every armed window): ref_lo / ref_hi, stop, rivals_min,
/// rival_slots
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SParams {
    /// tries per sent slot
    pub k: u32,
    /// the arming sell: >= sold_lo and < sold_hi of the bag
    pub sold_lo: f64, pub sold_hi: f64,
    /// what it still holds: >= this % of supply
    pub rem_min_pct: f64,
    pub age_min: i64,
    /// send slots sa + first ..= sa + last
    pub first: u64, pub last: u64,
    /// the curve band (virtual SOL)
    pub ref_lo: f64, pub ref_hi: f64,
    /// stop for good under stop x the curve right after the arming sale
    pub stop: f64,
    /// send only with MORE than this many rival payers; -1 = the gate is OFF (sent with or without a rival tap)
    pub rivals_min: i32,
    /// the rival count's window: slots s - 1 - rival_slots ..= s - 2
    pub rival_slots: u64,
    /// the price cap: the curve after our buy <= ref - f x (ref - floor)
    pub f: f64,
    /// the holder check: its account <= floor(half x rem)
    pub half: f64,
}
/// DEVX's parameters, all ARM-TIME (a window keeps the ones of its arm)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DParams {
    pub k: u32,
    /// the create-slot buy leaves it >= this % of supply
    pub bal_min_pct: f64,
    /// the holder check: its account <= floor(out x bought)
    pub out: f64,
    /// the window: slots after the create
    pub window: u64,
    /// min tokens out >= minout x the tokens on the predicted post-exit curve
    pub minout: f64,
    /// THE PRICE CAP: the curve after our buy <= ref - f x (ref - floor), floor = the predicted post-exit curve. 0 = OFF (log only:
    /// a live window never arms without the cap)
    pub f: f64,
    /// slots added to every dev's listed delay (the result is clamped to 1 ..= window - 1)
    pub delay_add: i64,
    /// dip62p THE QUIET GATE's numbers (read NOW at each slot's verdict, never the arm's copy): A = trades of others in the last qn1
    /// slots >= qt1; B = rival payers with failed buys in the last qn2 slots >= qt2; C = distinct other buyers since the arm >= qt3 (0: off)
    pub qn1: u64, pub qt1: u32, pub qn2: u64, pub qt2: u32, pub qt3: u32,
    /// dip62p: a DEVX try's own CU price on fee-tier leaders (0: the run's)
    pub cu_price: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MParams { pub split: SParams, pub devx: DParams }
impl SParams {
    pub const DEFAULT: SParams = SParams { k: 7, sold_lo: 0.10, sold_hi: 0.70, rem_min_pct: 4.0, age_min: 5, first: 2, last: 20, ref_lo: 35.0, ref_hi: 110.0, stop: 0.85, rivals_min: 2, rival_slots: 20, f: 0.4, half: 0.5 };
    /// raw tokens
    pub fn rem_min(&self) -> f64 { self.rem_min_pct * 1e13 }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"k": self.k, "sold_lo": self.sold_lo, "sold_hi": self.sold_hi, "rem_min_pct": self.rem_min_pct, "age_min": self.age_min, "first": self.first, "last": self.last, "ref_lo": self.ref_lo, "ref_hi": self.ref_hi,
            "stop": self.stop, "rivals_min": self.rivals_min, "rival_slots": self.rival_slots, "f": self.f, "half": self.half})
    }
}
impl DParams {
    pub const DEFAULT: DParams = DParams { k: 8, bal_min_pct: 2.0, out: 0.015, window: 150, minout: 2.0 / 3.0, f: 0.4, delay_add: 0, qn1: 5, qt1: 2, qn2: 20, qt2: 4, qt3: 0, cu_price: 0 };
    pub fn bal_min(&self) -> f64 { self.bal_min_pct * 1e13 }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"k": self.k, "bal_min_pct": self.bal_min_pct, "out": self.out, "window": self.window, "minout": self.minout, "f": self.f, "delay_add": self.delay_add})
    }
}
impl MParams {
    pub const DEFAULT: MParams = MParams { split: SParams::DEFAULT, devx: DParams::DEFAULT };
    /// the compact parameter set of a window of `kind` (its records' "p")
    pub fn json(&self, kind: u8) -> serde_json::Value { if kind == DEVX { self.devx.json() } else { self.split.json() } }
}
/// a list file's delay is 1 ..= this (the list builder's range; 150 is taken as 149)
pub const D_DELAY_MAX: u64 = 149;
/// the paper's exits (slots after the fill): [0] is the kind's own
pub const EXITS: [u64; 2] = [1, 5];
/// a sale's paper waits this many slots for the trades after it (the 5-slot exit of a next-slot fill)
pub const FINAL_SLOTS: u64 = 7;

// ---- SPLIT, pure ------------------------------------------------------------------------------------------------------

/// the ARM test of a listed wallet's sell from `b0` to `b1` raw tokens in a token `age` slots old: Err = why not
pub fn split_arm(b0: f64, b1: f64, age: i64, p: &SParams) -> Result<(), &'static str> {
    if !(b0 > 0.0 && b1 >= 0.0 && b1 < b0) { return Err("no_sale"); }
    let sold = (b0 - b1) / b0;
    if sold < p.sold_lo { return Err("sold_small"); }
    if sold >= p.sold_hi { return Err("sold_big"); }
    if b1 < p.rem_min() { return Err("rem_small"); }
    if age < p.age_min { return Err("young"); }
    Ok(())
}
/// the holder check's ceiling: floor(half x rem) raw tokens
#[inline]
pub fn split_half(rem: f64, half: f64) -> u64 { (half * rem.max(0.0)).floor() as u64 }
/// the curve after the wallet sold everything it still holds: k / (k / ref + rem)
#[inline]
pub fn split_floor(reference: f64, rem: f64, k: f64) -> f64 { k / (k / reference + rem.max(0.0)) }
/// the limit: the curve after our buy must be at or under ref - f x (ref - floor)
#[inline]
pub fn split_limit(reference: f64, floor: f64, f: f64) -> f64 { reference - f * (reference - floor) }
#[inline]
pub fn split_fills(vs0: f64, net: f64, reference: f64, floor: f64, f: f64) -> bool { vs0 + net <= split_limit(reference, floor, f) }
/// one slot's verdict, THE SAME for the paper and a live window: (send, why not, stop for good). `rivals`: the other payers with
/// failed buys in the rival window (None: no rival tap -> not sent "no_tap", unless the gate is off: rivals_min -1)
pub fn split_slot(reference: f64, vs_arm: f64, cap_open: bool, rivals: Option<u32>, p: &SParams) -> (bool, Option<&'static str>, bool) {
    if reference < p.stop * vs_arm { return (false, Some("stop"), true); }
    if cap_open { return (false, Some("cap"), false); }
    if !(p.ref_lo * 1e9..=p.ref_hi * 1e9).contains(&reference) { return (false, Some("band"), false); }
    if p.rivals_min < 0 { return (true, None, false); }
    match rivals { None => (false, Some("no_tap"), false), Some(n) if n as i64 <= p.rivals_min as i64 => (false, Some("rival_gate"), false), Some(_) => (true, None, false) }
}
/// A LIVE SPLIT try's limit on the token's own product `k` (vsol x vtok now): the pump buy's min tokens out that passes exactly when
/// the curve at execution is at or under limit - net, i.e. when the curve AFTER our buy is at or under the rule's limit.
/// -> (min tokens out, the limit as a pre-buy price, the limit state's virtual SOL); Err: why no try can be built
pub fn split_try_limit(ref_vsol: f64, k: f64, rem: f64, spend: u64, fr: f64, f: f64) -> Result<(u64, f64, u64), &'static str> {
    if !(ref_vsol > 0.0 && k > 0.0 && rem > 0.0 && spend > 0 && (0.0..1.0).contains(&fr)) { return Err("split_no_state"); }
    let floor = split_floor(ref_vsol, rem, k);
    let x = spend as f64 / (1.0 + fr);
    let vl = split_limit(ref_vsol, floor, f) - x;
    if !(vl > 0.0) || vl >= 400e9 { return Err("split_no_limit"); }
    let tl = k / vl;
    let q = (tl * x / (vl + x)).floor();
    if !(q >= 1.0) { return Err("split_no_limit"); }
    Ok((q as u64, vl / tl, vl as u64))
}

// ---- DEVX, pure -------------------------------------------------------------------------------------------------------

/// the ARM test: a listed wallet's buy in the create slot (`age` 0) after which it holds `bal`
#[inline]
pub fn devx_arm(listed: bool, buy: bool, age: i64, bal: f64, p: &DParams) -> bool { listed && buy && age == 0 && bal >= p.bal_min() }
/// the holder check's ceiling: floor(out x bought) raw tokens
#[inline]
pub fn devx_ceiling(bought: f64, out: f64) -> u64 { (out * bought.max(0.0)).floor() as u64 }
/// the first send slot: create + the dev's delay + delay_add, at least create + 1 and inside the window
#[inline]
pub fn devx_first(create_slot: u64, delay: u64, p: &DParams) -> u64 { create_slot + (delay as i64 + p.delay_add).clamp(1, (p.window as i64 - 1).max(1)) as u64 }
/// the tokens a buy of `net` lamports (after pump's fee) gets on a curve at `vs` with product `k`
#[inline]
pub fn tokens_at(vs: f64, net: f64, k: f64) -> f64 { k / vs - k / (vs + net) }
/// THE PRICE CAP's limit: the curve after our buy must be at or under ref - f x (ref - floor), floor = the curve after the dev
/// sold `bal` from `reference` (None: the cap is off, f = 0)
#[inline]
pub fn devx_cap(reference: f64, bal: f64, k: f64, f: f64) -> Option<f64> { (f > 0.0).then(|| { let floor = k / (k / reference + bal.max(0.0)); reference - f * (reference - floor) }) }
/// the paper's fill test, BOTH bounds: our buy at `vs0` gets at least minout x what it would get on the predicted post-exit curve,
/// AND (the cap on) the curve after it is at or under ref - f x (ref - floor)
#[inline]
pub fn devx_fills(vs0: f64, net: f64, reference: f64, bal: f64, p: &DParams) -> bool {
    tokens_at(vs0, net, p7::K) >= p.minout * tokens_at(p7::floor_of(reference, bal), net, p7::K) && devx_cap(reference, bal, p7::K, p.f).is_none_or(|l| vs0 + net <= l)
}
/// a DEVX try's two bounds on the token's own product `k`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DBounds {
    /// the predicted post-exit curve (the floor), the min-out of the minout rule there
    pub floor: f64, pub q_minout: u64,
    /// the cap: its limit (the curve after our buy), the pre-buy curve of that state, its min-out (None: the cap is off)
    pub cap: Option<(f64, f64, u64)>,
    /// the try's min tokens out = the larger of the two; which bound that is ("cap" | "minout")
    pub q: u64, pub binding: &'static str,
}
pub fn devx_bounds(ref_vsol: f64, k: f64, bal: f64, spend: u64, fr: f64, p: &DParams) -> Result<DBounds, &'static str> {
    if !(ref_vsol > 0.0 && k > 0.0 && bal > 0.0 && spend > 0 && (0.0..1.0).contains(&fr)) { return Err("devx_no_state"); }
    let floor = k / (k / ref_vsol + bal);
    let x = spend as f64 / (1.0 + fr);
    let qm = (p.minout * tokens_at(floor, x, k)).floor();
    if !(qm >= 1.0) || !(floor > 0.0) { return Err("devx_no_limit"); }
    let cap = match devx_cap(ref_vsol, bal, k, p.f) {
        None => None,
        Some(lim) => {
            // the cap cannot be met for this size: no try
            let vl = lim - x;
            if !(vl > 0.0) { return Err("devx_no_limit"); }
            let qc = ((k / vl) * x / (vl + x)).floor();
            if !(qc >= 1.0) { return Err("devx_no_limit"); }
            Some((lim, vl, qc as u64))
        }
    };
    let (q, binding) = match cap { Some((_, _, qc)) if qc >= qm as u64 => (qc, "cap"), _ => (qm as u64, "minout") };
    Ok(DBounds { floor, q_minout: qm as u64, cap, q, binding })
}
/// A LIVE DEVX try's limit: min tokens out = the STRICTER of (the price cap, minout x the post-exit tokens)
/// -> (min tokens out, that min-out as a price, the binding state's virtual SOL before our buy)
pub fn devx_try_limit(ref_vsol: f64, k: f64, bal: f64, spend: u64, fr: f64, p: &DParams) -> Result<(u64, f64, u64), &'static str> {
    let b = devx_bounds(ref_vsol, k, bal, spend, fr, p)?;
    let x = spend as f64 / (1.0 + fr);
    Ok((b.q, x / b.q as f64, match b.cap { Some((_, vl, _)) if b.binding == "cap" => vl as u64, _ => b.floor as u64 }))
}

/// dip62p THE QUIET GATE's verdict of one send slot. `a`: trades on the token by wallets other than the dev and us in the last qn1
/// slots; `b`: distinct rival payers with failed buys on the mint in the last qn2 slots (None: no rival tap = 0); `c`: distinct other
/// buyers since the arm. `logic`: 0 "or" (A or B), 1 "and", 2 "a", 3 "b". With qt3 > 0, C >= qt3 is asked as well
pub fn dq_pass(a: u32, b: Option<u32>, c: u32, p: &DParams, logic: u8) -> bool {
    let (ao, bo) = (a >= p.qt1, b.unwrap_or(0) >= p.qt2);
    (match logic { 1 => ao && bo, 2 => ao, 3 => bo, _ => ao || bo }) && (p.qt3 == 0 || c >= p.qt3)
}
pub const DQ_LOGIC: [&str; 4] = ["or", "and", "a", "b"];
/// dip62q: the scorer's verdicts in the records (-1 / 0 / 1), its modes
pub const SC_VERDICT: [&str; 3] = ["na", "fail", "pass"];
pub const SC_MODE: [&str; 3] = ["off", "log", "live"];
/// the paper rows by REAL transactions behind the sale (block index distance; -1: the next slot), record keys "t10" .. "next"
pub const T_ROWS: [i32; 5] = [10, 30, 60, 120, -1];

// ---- the state machine --------------------------------------------------------------------------------------------------

/// what an ARM knew
#[derive(Clone, Debug, PartialEq)]
pub struct MArm {
    pub kind: u8, pub mint: Pk, pub wallet: Pk,
    /// the arm's slot (SPLIT: sa; DEVX: the create slot), block index, block time, token age (slots)
    pub sa: u64, pub idx: u32, pub bt: u64, pub age: i64,
    /// SPLIT: the wallet's balance before the arming sell; DEVX: 0
    pub b0: f64,
    /// SPLIT: what it still holds (rem); DEVX: what it bought (raised when it buys more before its exit)
    pub rem: f64,
    /// the curve (lamports) before and right after the arming trade
    pub vs_pre: f64, pub vs: f64,
    /// the first and last send slots; DEVX: the dev's delay; the wallet is the token's creator
    pub first: u64, pub last: u64, pub delay: u64, pub creator: bool,
    /// the parameters this window was armed with (it keeps them)
    pub p: MParams,
}
impl MArm {
    /// the holder check's ceiling (raw tokens)
    pub fn ceiling(&self) -> u64 { if self.kind == DEVX { devx_ceiling(self.rem, self.p.devx.out) } else { split_half(self.rem, self.p.split.half) } }
    /// tries per sent slot
    pub fn k(&self) -> u32 { if self.kind == DEVX { self.p.devx.k } else { self.p.split.k } }
    pub fn sold(&self) -> f64 { if self.b0 > 0.0 { (self.b0 - self.rem) / self.b0 } else { 0.0 } }
}

/// one armed slot's verdict: the tries a window sends in it (0: withheld), the rival count seen (None: no tap), why withheld (or the
/// note "no_tap"), the reference it signs on
#[derive(Clone, Debug, PartialEq)]
pub struct SlotRec { pub s: u64, pub tries: u32, pub rivals: Option<u32>, pub why: Option<&'static str>, pub reference: f64 }

/// the wallet's qualifying sale
#[derive(Clone, Debug, PartialEq)]
pub struct Sale {
    pub s: u64, pub i: u32, pub bt: u64, pub sol: f64, pub sig: String, pub age: i64,
    /// the wallet's balance before / after this tx; the curve before / after it
    pub b_before: f64, pub b_after: f64, pub vs_before: f64, pub vs_after: f64,
    /// the slot's reference (the curve at the end of the previous slot), the wallet's balance then, the rule's floor on them
    pub reference: f64, pub bal_ref: f64, pub floor: f64,
    /// the sale CLOSED its token account (None: not known - no balances of this tx)
    pub closed: Option<bool>,
    /// why the sale's slot was NOT a send slot (None: it was)
    pub why: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct MRes {
    /// dip62p: the quiet gate's mode at the end (0 off, 1 log, 2 live), its logic, per armed slot (slot, pass, A, B (-1: no tap), C); the paper by real tx rows
    pub dq_mode: u8, pub dq_logic: u8, pub dq: Vec<(u64, bool, u32, i32, u32)>, pub cells_t: Vec<Cell>,
    /// dip62q: the scorer's mode at the end (0 off, 1 log, 2 live), per armed slot (slot, 1 pass / 0 fail / -1 not judged, the prediction)
    pub sc_mode: u8, pub sc: Vec<(u64, i8, f32)>,
    pub arm: MArm, pub result: &'static str, pub last: u64, pub slots: Vec<SlotRec>, pub sale: Option<Sale>,
    /// the paper per exit (EXITS), the paper's size (SOL)
    pub cells: [Vec<Cell>; 2], pub size: f64,
    /// the first send slot was reached
    pub went: bool,
}

#[derive(Clone, Debug)]
pub enum MEv {
    Arm(Box<MArm>),
    /// the window's first send slot began (a live window arms now)
    Go { mint: Pk, kind: u8 },
    /// a new slot's verdict of an armed window: the reference and the wallet's balance the tries sign on; `why` withheld (or the
    /// note "no_tap"); `stop`: the window ends for good
    Slot { mint: Pk, kind: u8, s: u64, reference: f64, bal: f64, why: Option<&'static str>, stop: bool },
    /// DEVX: the dev bought more (the ceiling follows)
    Bought { mint: Pk, kind: u8, bought: f64 },
    /// the qualifying sale arrived: tries stop
    Sale { mint: Pk, kind: u8, s: u64, i: u32 },
    Result(Box<MRes>),
}

struct Win {
    arm: MArm, slots: Vec<SlotRec>, went: bool,
    /// the token's curve now and at the start of the current slot; the wallet's balance now and then
    vs: f64, ref_ss: f64, bal: f64, bal_ss: f64,
    /// the token's last trade as a live window needs it: (vsol, vtok, fee rate, slot, block index)
    cur: (u64, u64, f64, u64, u32),
    sale: Option<Sale>, tape: Vec<Tp>,
    /// dip62p (DEVX): the slots of the others' trades, the other buyers, the gate's verdict per armed slot
    act: std::collections::VecDeque<u64>, buyers: FxHashSet<Pk>, dq: Vec<(u64, bool, u32, i32, u32)>,
    /// dip62q (DEVX, only while the scorer is not off): the token's tape from its create (every wallet but ours), is it whole (armed
    /// with the create slot's rows), the scorer's verdict per armed slot
    rows: Vec<crate::dx1::Row>, rows_ok: bool, sc: Vec<(u64, i8, f32)>,
}

fn key_of(row: i32, size: f64) -> String { format!("{}|{}", row, if size.fract() == 0.0 { format!("{size:.1}") } else { format!("{size}") }) }

impl MRes {
    /// the tries the window sends at k per sent slot; the sent slots
    pub fn tries(&self) -> u64 { self.slots.iter().map(|r| r.tries as u64).sum() }
    pub fn sent_slots(&self) -> u64 { self.slots.iter().filter(|r| r.tries > 0).count() as u64 }
    pub fn cell(&self, exit: usize, row: i32) -> Option<&Cell> { self.cells[exit].iter().find(|c| c.row == row) }

    /// the result record's rule part (the wrapper adds the mode, the live window, the tries' bill)
    pub fn json(&self) -> serde_json::Value {
        let a = &self.arm;
        let sol = |x: f64| (x / 1e9 * 1e6).round() / 1e6;
        let mut fills = serde_json::Map::new();
        for c in &self.cells[0] {
            fills.insert(key_of(c.row, c.size), if c.fill {
                let tk = p7::K / c.vs0 - p7::K / (c.vs0 + c.net);
                serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "followers_sol": (c.followers_sol * 1e3).round() / 1e3, "slot": c.fs, "exit_slot": c.fs + EXITS[0],
                    "curve_pre": sol(c.vs0), "curve_post": sol(c.vs0 + c.net), "price": c.size * 1e9 / tk / 1e3, "price_post": (c.vs0 + c.net) * (c.vs0 + c.net) / p7::K / 1e3})
            } else { serde_json::json!({"fill": false, "why": c.why}) });
        }
        let mut f5 = serde_json::Map::new();
        for c in &self.cells[1] {
            f5.insert(key_of(c.row, c.size), if c.fill { serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "slot": c.fs, "exit_slot": c.fs + EXITS[1]}) }
                else { serde_json::json!({"fill": false, "why": c.why}) });
        }
        let mut wh = serde_json::Map::new();
        for r in self.slots.iter().filter(|r| r.tries == 0) { let k = r.why.unwrap_or("?"); let n = wh.get(k).and_then(|x| x.as_u64()).unwrap_or(0); wh.insert(k.to_string(), (n + 1).into()); }
        let slots: Vec<serde_json::Value> = self.slots.iter().map(|r| serde_json::json!([r.s, r.tries, r.rivals, r.why, sol(r.reference)])).collect();
        let dump = self.sale.as_ref().map(|d| {
            // the limit = the curve our buy may end at: SPLIT's cap; DEVX's cap (off: none, the minout rule alone)
            let lim = if a.kind == DEVX { devx_cap(d.reference, d.bal_ref, p7::K, a.p.devx.f) } else { Some(split_limit(d.reference, d.floor, a.p.split.f)) };
            let net = p7::net_of(self.size);
            let crossed = if a.kind == DEVX { devx_fills(d.vs_after, net, d.reference, d.bal_ref, &a.p.devx) } else { split_fills(d.vs_after, net, d.reference, d.floor, a.p.split.f) };
            let mut j = serde_json::json!({"slot": d.s, "idx": d.i, "bt": d.bt, "sol": (d.sol * 1e3).round() / 1e3, "sig": d.sig.chars().take(16).collect::<String>(), "age": d.age,
                "slots_after_arm": d.s.saturating_sub(a.sa), "holder_before": d.b_before, "holder_after": d.b_after, "pct_sold": if d.b_before > 0.0 { ((d.b_before - d.b_after) / d.b_before * 1e4).round() / 100.0 } else { 0.0 },
                "closed": d.closed, "curve_before": sol(d.vs_before), "curve_after": sol(d.vs_after), "ref": sol(d.reference), "floor": sol(d.floor), "limit": lim.map(sol), "crossed": crossed, "sent": d.why.is_none()});
            if let Some(w) = d.why { j["why"] = w.into(); }
            // DEVX: which of its two bounds decides at the paper's size on this reference ("cap" | "minout")
            if a.kind == DEVX { if let Ok(b) = devx_bounds(d.reference, p7::K, d.bal_ref, (self.size * 1e9) as u64, p7::FEE, &a.p.devx) { j["binding"] = b.binding.into(); j["min_out"] = b.q.into(); } }
            j
        });
        let mut j = serde_json::json!({"kind": KINDS[ix(a.kind)], "mint": p7::b58(&a.mint), "wallet": p7::b58(&a.wallet), "holder": p7::b58(&a.wallet), "arm_slot": a.sa, "age": a.age, "first_slot": a.first, "window_last": a.last,
            "went": self.went, "result": self.result, "last_slot": self.last, "armed_slots": self.sent_slots(), "window_slots": self.slots.len(), "slots": slots, "withheld": wh,
            "no_tap": self.slots.iter().any(|r| r.why == Some("no_tap")), "dump": dump, "fills": fills, "fills_x5": f5, "exits": EXITS, "curve": sol(a.vs), "p": a.p.json(a.kind)});
        if a.kind == DEVX && self.dq_mode != 0 {
            // dip62p: the quiet gate: per armed slot its verdict; the exit slot's and the slot before's [pass, A, B, C]
            let at = |s: u64| self.dq.iter().find(|q| q.0 == s).map(|q| serde_json::json!([q.1, q.2, q.3, q.4]));
            let (pass, fail) = (self.dq.iter().filter(|q| q.1).count(), self.dq.iter().filter(|q| !q.1).count());
            let k = a.p.devx.k as usize;
            let es = self.sale.as_ref().map(|d| d.s);
            let qm = ["off", "log", "live"][self.dq_mode as usize];
            j["quiet"] = serde_json::json!({"mode": qm, "logic": DQ_LOGIC[self.dq_logic as usize], "slots": self.dq.len(), "pass": pass, "fail": fail,
                "withheld": self.slots.iter().filter(|r| r.why == Some("devx_quiet")).count(), "tries_saved": fail * k, "exit": es.and_then(at), "prev": es.and_then(|s| at(s.saturating_sub(1))),
                "first_pass": self.dq.iter().find(|q| q.1).map(|q| q.0)});
        }
        if a.kind == DEVX && self.sc_mode != 0 {
            // dip62q: the scorer: per armed slot its verdict; the exit slot's and the slot before's [verdict, prediction]. A slot counts
            // as saved when it failed and nothing else withheld it (log: its tries were sent; live: they were not)
            let at = |s: u64| self.sc.iter().find(|q| q.0 == s).map(|q| { let (v, p): (&str, serde_json::Value) = (SC_VERDICT[(q.1 + 1) as usize], if q.2.is_nan() { serde_json::Value::Null } else { ((q.2 as f64 * 1e6).round() / 1e6).into() }); serde_json::json!([v, p]) });
            let cnt = |v: i8| self.sc.iter().filter(|q| q.1 == v).count();
            let es = self.sale.as_ref().map(|d| d.s);
            let saved = self.sc.iter().filter(|q| q.1 == 0 && self.slots.iter().any(|r| r.s == q.0 && (r.tries > 0 || r.why == Some("devx_score")))).count();
            let ps: Vec<f32> = self.sc.iter().filter(|q| !q.2.is_nan()).map(|q| q.2).collect();
            let r6 = |x: f32| (x as f64 * 1e6).round() / 1e6;
            let scm = SC_MODE[self.sc_mode as usize];
            j["score"] = serde_json::json!({"mode": scm, "slots": self.sc.len(), "pass": cnt(1), "fail": cnt(0), "na": cnt(-1),
                "withheld": self.slots.iter().filter(|r| r.why == Some("devx_score")).count(), "saved_slots": saved, "tries_saved": saved * a.p.devx.k as usize, "exit": es.and_then(at), "prev": es.and_then(|s| at(s.saturating_sub(1))),
                "first_pass": self.sc.iter().find(|q| q.1 == 1).map(|q| q.0), "pred_min": ps.iter().cloned().fold(None, |m: Option<f32>, x| Some(m.map_or(x, |y| y.min(x)))).map(r6),
                "pred_max": ps.iter().cloned().fold(None, |m: Option<f32>, x| Some(m.map_or(x, |y| y.max(x)))).map(r6)});
        }
        if !self.cells_t.is_empty() {
            let mut ft = serde_json::Map::new();
            for c in &self.cells_t {
                ft.insert(if c.row < 0 { "next".to_string() } else { format!("t{}", c.row) }, if c.fill { serde_json::json!({"fill": true, "place": c.place, "pnl": c.pnl, "followers": c.followers, "slot": c.fs}) } else { serde_json::json!({"fill": false, "why": c.why}) });
            }
            j["fills_t"] = ft.into();
        }
        if a.kind == DEVX { j["create_slot"] = a.sa.into(); j["bought"] = a.rem.into(); j["delay"] = a.delay.into(); j["creator"] = a.creator.into(); }
        else { j["rem"] = a.rem.into(); j["holder_before"] = a.b0.into(); j["sold"] = ((a.sold() * 1e4).round() / 1e4).into(); }
        j
    }
}

/// the two kinds' state: the lists, the armed windows, the sales waiting for their paper
pub struct Core {
    /// the kind runs (its list is given and its key is not off)
    pub on: [bool; 2],
    pub slist: FxHashSet<Pk>,
    /// dev -> its delay (slots after the create)
    pub dlist: FxHashMap<Pk, u64>,
    /// THE PARAMETERS NOW (the hot keys'): a new arm takes a copy; each slot's verdict reads the per-slot ones
    pub p: MParams,
    /// the paper's size (SOL), per kind
    pub size: [f64; 2],
    w: FxHashMap<(Pk, u8), Win>,
    pend: Vec<Win>,
    /// the paper's one-position books per kind and exit
    books: [[FxHashMap<(i32, usize), u64>; 2]; 2],
    pub cur: u64,
    pub ev: Vec<MEv>,
    pub n_arms: [u64; 2],
    /// SPLIT: a listed wallet's sells that did not arm, by reason
    pub refused: FxHashMap<&'static str, u64>,
    /// dip62p: DEVX's quiet gate: mode (0 off, 1 log, 2 live), logic (DQ_LOGIC), the rival payers of each armed DEVX mint for the slot
    /// about to be judged (the wrapper fills it before `clock`)
    pub dq_mode: u8, pub dq_logic: u8, pub dq_b: FxHashMap<Pk, Option<u32>>,
    /// dip62q: DEVX's scorer: mode (0 off, 1 log, 2 live; never above 0 without a model), the frozen model, the create-slot rows of
    /// the tokens created in the last slots (a DEVX arm takes its token's)
    pub sc_mode: u8, pub sc: Option<std::sync::Arc<crate::dx1::Model>>, cs: FxHashMap<Pk, (u64, Vec<crate::dx1::Row>)>,
}

impl Core {
    pub fn new(p: MParams, size: [f64; 2]) -> Core {
        Core { on: [false; 2], slist: FxHashSet::default(), dlist: FxHashMap::default(), p, size, w: FxHashMap::default(), pend: Vec::new(), books: Default::default(), cur: 0, ev: Vec::new(),
            n_arms: [0; 2], refused: FxHashMap::default(), dq_mode: 1, dq_logic: 0, dq_b: FxHashMap::default(), sc_mode: 0, sc: None, cs: FxHashMap::default() }
    }
    pub fn take(&mut self) -> Vec<MEv> { std::mem::take(&mut self.ev) }
    /// the mints with an armed DEVX window
    pub fn devx_mints(&self) -> Vec<Pk> { self.w.keys().filter(|k| k.1 == DEVX).map(|k| k.0).collect() }
    pub fn armed_now(&self, kind: u8) -> usize { self.w.keys().filter(|k| k.1 == kind).count() }
    pub fn pending(&self) -> usize { self.pend.len() }
    /// `user` is the wallet of an armed window on `mint`
    pub fn watching(&self, mint: &Pk, user: &Pk) -> bool { [SPLIT, DEVX].iter().any(|k| self.w.get(&(*mint, *k)).is_some_and(|w| w.arm.wallet == *user)) }
    /// an armed window's arm and what a live window starts on: (the arm, the reference now, the wallet's balance now, the token's last trade)
    #[allow(clippy::type_complexity)]
    pub fn window(&self, mint: &Pk, kind: u8) -> Option<(&MArm, f64, f64, (u64, u64, f64, u64, u32))> { self.w.get(&(*mint, kind)).map(|w| (&w.arm, w.ref_ss, w.bal, w.cur)) }

    fn close(&mut self, key: (Pk, u8), result: &'static str, last: u64) {
        let Some(w) = self.w.remove(&key) else { return };
        let size = self.size[ix(key.1)];
        self.ev.push(MEv::Result(Box::new(MRes { dq_mode: self.dq_mode, dq_logic: self.dq_logic, dq: w.dq, cells_t: Vec::new(), sc_mode: self.sc_mode, sc: w.sc, arm: w.arm, result, last, slots: w.slots, sale: w.sale, cells: [Vec::new(), Vec::new()], size, went: w.went })));
    }

    /// a kind switched off: its windows and waiting papers go without a record
    pub fn drop_kind(&mut self, kind: u8) {
        self.w.retain(|k, _| k.1 != kind);
        self.pend.retain(|w| w.arm.kind != kind);
    }

    /// THE FEED'S SLOT CLOCK, before the slot's first trade: every armed window's verdict for the new slot (and for slots the feed
    /// skipped), the windows past their last slot, the papers due. `cap_open`: a position of the PD7 family is open (no try);
    /// `rivals(mint, s)`: the other payers with failed buys on `mint` in s-21 ..= s-2 (None: no rival tap)
    pub fn clock(&mut self, s: u64, cap_open: bool, rivals: &dyn Fn(&Pk, u64) -> Option<u32>) {
        if s <= self.cur { return; }
        let prev = self.cur;
        self.cur = s;
        let mut keys: Vec<(Pk, u8)> = self.w.keys().copied().collect();
        keys.sort_unstable();
        let ps = self.p.split;
        let (pd, dqm, dql) = (self.p.devx, self.dq_mode, self.dq_logic);
        let dqb = std::mem::take(&mut self.dq_b);
        // dip62q: the scorer (off, or no model: nothing below runs); the create-slot rows of tokens no DEVX arm took
        let scm = if self.sc.is_some() { self.sc_mode } else { 0 };
        let scmodel = self.sc.clone();
        if !self.cs.is_empty() { self.cs.retain(|_, v| v.0 + 2 > s); }
        for key in keys {
            let Some(w) = self.w.get_mut(&key) else { continue };
            let k = w.arm.k();
            w.ref_ss = w.vs; w.bal_ss = w.bal;
            let (lo, hi) = ((prev + 1).max(w.arm.first), s.min(w.arm.last));
            let mut stop_at: Option<u64> = None;
            let mut last_why = None;
            for x in lo..=hi {
                let rv = rivals(&key.0, x);
                let (send, why, stop) = if key.1 == SPLIT { split_slot(w.ref_ss, w.arm.vs, cap_open, rv, &ps) } else {
                    // dip62p THE QUIET GATE (DEVX): what the engine knows as slot x starts: the others' trades of slots x - qn1 ..= x - 1, the
                    // rival payers of x - qn2 ..= x - 1, the other buyers so far. log: recorded; live: a failing slot's tries are withheld
                    let mut quiet = false;
                    if dqm != 0 {
                        let a = w.act.iter().filter(|s| **s + pd.qn1 >= x && **s < x).count() as u32;
                        let b = dqb.get(&key.0).copied().flatten();
                        let c = w.buyers.len() as u32;
                        let pass = dq_pass(a, b, c, &pd, dql);
                        w.dq.push((x, pass, a, b.map_or(-1, |v| v as i32), c));
                        quiet = dqm == 2 && !pass;
                    }
                    // dip62q THE SCORER (DEVX): the study's frozen model on the token's state as slot x starts. log: recorded; live: a
                    // failing slot's tries are withheld (a slot that is not judged is sent). Both gates on: a try goes only if both pass
                    let mut scored_out = false;
                    if scm != 0 {
                        let v = scmodel.as_ref().and_then(|m| crate::dx1::verdict(&w.rows, w.rows_ok, w.arm.sa, &w.arm.wallet, w.arm.creator, w.arm.bt as f64, w.arm.delay, x, m));
                        w.sc.push((x, match v { Some((true, _)) => 1, Some((false, _)) => 0, None => -1 }, v.map_or(f32::NAN, |v| v.1 as f32)));
                        scored_out = scm == 2 && matches!(v, Some((false, _)));
                    }
                    if cap_open { (false, Some("cap"), false) } else if quiet { (false, Some("devx_quiet"), false) } else if scored_out { (false, Some("devx_score"), false) } else { (true, None, false) }
                };
                w.slots.push(SlotRec { s: x, tries: if send { k } else { 0 }, rivals: rv, why, reference: w.ref_ss });
                last_why = why;
                if stop { stop_at = Some(x); break; }
            }
            if let Some(x) = stop_at {
                if w.went { self.ev.push(MEv::Slot { mint: key.0, kind: key.1, s: x, reference: w.ref_ss, bal: w.bal, why: Some("stop"), stop: true }); }
                self.close(key, "stop", x);
                continue;
            }
            if lo <= hi && !w.went { w.went = true; self.ev.push(MEv::Go { mint: key.0, kind: key.1 }); }
            if s > w.arm.last { let last = w.arm.last; self.close(key, "no_sale", last); continue; }
            if s >= w.arm.first { self.ev.push(MEv::Slot { mint: key.0, kind: key.1, s, reference: w.ref_ss, bal: w.bal, why: last_why, stop: false }); }
        }
        let mut i = 0;
        while i < self.pend.len() {
            if s >= self.pend[i].sale.as_ref().map_or(0, |d| d.s) + FINAL_SLOTS { let w = self.pend.remove(i); self.finalize(w); } else { i += 1; }
        }
    }

    /// a trade the rule must not learn from (our own): the token's curve only
    pub fn curve(&mut self, mint: &Pk, vsol: f64, vtok: u64, fr: f64, s: u64, i: u32) {
        for kind in [SPLIT, DEVX] { if let Some(w) = self.w.get_mut(&(*mint, kind)) { w.vs = vsol; w.cur = (vsol as u64, vtok, fr, s, i); } }
    }

    /// ONE TRADE of a token followed from its create (`launch` = its create slot and creator), after the caller's own book took it:
    /// `b0` / `b1` = the trading wallet's balance before / after it; `vtok` / `fr`: the curve's tokens and fee rate after it;
    /// `pd7_armed`: that wallet has an armed PD7 / value-list window on the token (it keeps that one); `closed`: this tx closed the
    /// wallet's token account (None: not known)
    #[allow(clippy::too_many_arguments)]
    pub fn trade(&mut self, t: &Tr, vtok: u64, fr: f64, b0: f64, b1: f64, launch: (u64, Pk), pd7_armed: bool, closed: Option<bool>) {
        if !(self.on[0] || self.on[1]) && self.w.is_empty() && self.pend.is_empty() { return; }
        let age = t.s as i64 - launch.0 as i64;
        // dip62q: the scorer's tape (nothing while it is off): a token's create-slot rows wait for a DEVX arm; an armed window's own tape
        let row = (self.sc_mode != 0 && self.on[1]).then(|| crate::dx1::Row::raw(t.s, t.i, t.user, t.buy, t.sol, t.tok, t.vsol, vtok as f64));
        if let (Some(r), true) = (row, age == 0) { let e = self.cs.entry(t.mint).or_insert_with(|| (launch.0, Vec::new())); if e.1.len() < 1024 { crate::dx1::push(&mut e.1, r); } }
        for p in self.pend.iter_mut().filter(|p| p.arm.mint == t.mint) { p.tape.push((t.s, t.i, t.user, t.buy, t.sol, t.tok, t.vsol)); }
        for kind in [SPLIT, DEVX] {
            let key = (t.mint, kind);
            let Some(w) = self.w.get_mut(&key) else { continue };
            let vs_before = w.vs;
            w.vs = t.vsol; w.cur = (t.vsol as u64, vtok, fr, t.s, t.i);
            if let (Some(r), true) = (row, kind == DEVX && w.rows_ok) { if w.rows.len() <= crate::dx1::ROWS_MAX { crate::dx1::push(&mut w.rows, r); } }
            if t.user != w.arm.wallet {
                // dip62p: the others' activity (our own trades never come here)
                if kind == DEVX { w.act.push_back(t.s); while w.act.len() > 4096 { w.act.pop_front(); } if t.buy { w.buyers.insert(t.user); } }
                continue;
            }
            w.bal = b1;
            if t.buy {
                if kind == DEVX && b1 > w.arm.rem { w.arm.rem = b1; self.ev.push(MEv::Bought { mint: t.mint, kind, bought: b1 }); }
                continue;
            }
            if b1 > w.arm.ceiling() as f64 { continue; }
            // the qualifying sale
            if kind == SPLIT && t.s <= w.arm.sa + 1 { self.close(key, "cancel_fast", t.s); continue; }
            let rec = w.slots.last().filter(|r| r.s == t.s);
            let why = if t.s < w.arm.first { Some("before_first") } else { match rec { None => Some("no_slot"), Some(r) if r.tries == 0 => r.why.or(Some("withheld")), Some(_) => None } };
            let floor = if kind == DEVX { p7::floor_of(w.ref_ss, w.bal_ss) } else { split_floor(w.ref_ss, w.arm.rem, p7::K) };
            w.sale = Some(Sale { s: t.s, i: t.i, bt: t.bt, sol: t.sol / 1e9, sig: t.sig.text(), age, b_before: b0, b_after: b1, vs_before, vs_after: t.vsol, reference: w.ref_ss, bal_ref: w.bal_ss, floor, closed, why });
            self.ev.push(MEv::Sale { mint: t.mint, kind, s: t.s, i: t.i });
            if t.s < w.arm.first { self.close(key, "early_exit", t.s); continue; }
            if let Some(w) = self.w.remove(&key) { self.pend.push(w); }
        }
        // the arms (one window per token and kind; a sale's paper still waiting counts as that window)
        let free = |c: &Core, kind: u8| !c.w.contains_key(&(t.mint, kind)) && !c.pend.iter().any(|p| p.arm.mint == t.mint && p.arm.kind == kind);
        if self.on[0] && !t.buy && self.slist.contains(&t.user) && free(self, SPLIT) {
            match split_arm(b0, b1, age, &self.p.split) {
                Err(why) => *self.refused.entry(why).or_default() += 1,
                Ok(()) if pd7_armed => *self.refused.entry("pd7_window").or_default() += 1,
                Ok(()) => {
                    let vs_pre = p7::K / (p7::K / t.vsol - t.tok).max(1.0);
                    let a = MArm { kind: SPLIT, mint: t.mint, wallet: t.user, sa: t.s, idx: t.i, bt: t.bt, age, b0, rem: b1, vs_pre, vs: t.vsol, first: t.s + self.p.split.first, last: t.s + self.p.split.last, delay: 0, creator: t.user == launch.1, p: self.p };
                    self.arm(a, t, vtok, fr, b1);
                }
            }
        }
        if self.on[1] && free(self, DEVX) {
            let pd = self.p.devx;
            if let Some(&delay) = self.dlist.get(&t.user).filter(|_| devx_arm(true, t.buy, age, b1, &pd)) {
                let first = devx_first(launch.0, delay, &pd);
                let a = MArm { kind: DEVX, mint: t.mint, wallet: t.user, sa: launch.0, idx: t.i, bt: t.bt, age, b0: 0.0, rem: b1, vs_pre: t.vsol - t.sol, vs: t.vsol, first, last: launch.0 + pd.window,
                    delay: first - launch.0, creator: t.user == launch.1, p: self.p };
                self.arm(a, t, vtok, fr, b1);
            }
        }
    }

    fn arm(&mut self, a: MArm, t: &Tr, vtok: u64, fr: f64, bal: f64) {
        self.n_arms[ix(a.kind)] += 1;
        self.ev.push(MEv::Arm(Box::new(a.clone())));
        // dip62q: a DEVX window armed while the scorer runs starts with its token's create-slot rows (this trade is the last of them);
        // armed while it was off: no whole tape, its slots are not judged
        let (rows, rows_ok) = match (a.kind == DEVX && self.sc_mode != 0).then(|| self.cs.remove(&a.mint)).flatten() { Some((_, r)) => (r, true), None => (Vec::new(), false) };
        self.w.insert((a.mint, a.kind), Win { arm: a, slots: Vec::new(), went: false, vs: t.vsol, ref_ss: t.vsol, bal, bal_ss: bal, cur: (t.vsol as u64, vtok, fr, t.s, t.i), sale: None, tape: Vec::new(), act: Default::default(), buyers: FxHashSet::default(), dq: Vec::new(),
            rows, rows_ok, sc: Vec::new() });
    }

    /// a sale's paper is due: the window's record
    fn finalize(&mut self, w: Win) {
        let i = ix(w.arm.kind);
        let size = self.size[i];
        let Some(d) = w.sale.clone() else { return };
        let mut cells: [Vec<Cell>; 2] = [Vec::new(), Vec::new()];
        for (xi, exit) in EXITS.iter().enumerate() {
            cells[xi] = match d.why {
                // the sale's slot was not a send slot: no try of ours was there
                Some(why) => p7::ROWS.iter().map(|&row| Cell { row, size, fill: false, why, place: 0, fs: if row < 0 { d.s + 1 } else { d.s }, vs0: d.vs_after, net: p7::net_of(size), pnl: [0.0; 3], followers: 0, followers_sol: 0.0 }).collect(),
                None => {
                    let book = &mut self.books[i][xi];
                    if w.arm.kind == DEVX { p7::Core::paper_with(d.s, d.i, d.vs_after, &w.tape, &[size], Some(book), true, *exit, &|vs0, net| devx_fills(vs0, net, d.reference, d.bal_ref, &w.arm.p.devx)) }
                    else { p7::Core::paper_with(d.s, d.i, d.vs_after, &w.tape, &[size], Some(book), true, *exit, &|vs0, net| split_fills(vs0, net, d.reference, d.floor, w.arm.p.split.f)) }
                }
            };
        }
        // dip62p: the same paper at rows of REAL transactions behind the sale (no position book: every row on its own)
        let cells_t = if w.arm.kind == DEVX && d.why.is_none() { p7::Core::paper_rows(&T_ROWS, d.s, d.i, d.vs_after, &w.tape, &[size], None, false, EXITS[0], &|vs0, net| devx_fills(vs0, net, d.reference, d.bal_ref, &w.arm.p.devx)) } else { Vec::new() };
        self.ev.push(MEv::Result(Box::new(MRes { dq_mode: self.dq_mode, dq_logic: self.dq_logic, dq: w.dq, cells_t, sc_mode: self.sc_mode, sc: w.sc, arm: w.arm, result: "sale", last: d.s, slots: w.slots, sale: w.sale, cells, size, went: w.went })));
    }

    /// the run's end: every sale's paper with the trades seen so far, every armed window closed where it stands
    pub fn finish(&mut self) {
        let keys: Vec<(Pk, u8)> = self.w.keys().copied().collect();
        let cur = self.cur;
        for key in keys { self.close(key, "run_end", cur); }
        for w in std::mem::take(&mut self.pend) { self.finalize(w); }
    }
}
