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
//          on the mint in slots s-21 ..= s-2 (the count is given by the caller; None = no rival tap).
//   FILL   on chain: the wallet's token account <= floor(rem / 2) or closed (PD7's two Lighthouse variants), and min tokens out so
//          that the curve AFTER our buy is <= ref - 0.4 x (ref - floor), floor = K / (K / ref + rem).
// DEVX (kind 4, "devx"; study ~/sniper-studies/sniper-3k4h1201/FINDINGS.md 2 and 8 "B1"): backrun a listed serial dev's full exit.
//   ARM    a LISTED wallet buys in the token's CREATE slot (creator or not) and then holds >= 2% of supply.
//   SEND   from create slot + the dev's delay, k tries per slot, until its full exit (balance <= floor(1.5% of what it bought))
//          or 150 slots after the create.
//   FILL   on chain: the dev's token account <= floor(0.015 x bought) or closed, and min tokens out = 2/3 of the tokens our size
//          gets on the curve predicted after the dev sells everything it holds (ref = the curve at the end of the previous slot).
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

// ---- SPLIT's numbers (the study's rule "P2"; nothing here is tuned) -----------------------------------------------------
pub const S_SOLD_LO: f64 = 0.10;
pub const S_SOLD_HI: f64 = 0.70;
/// raw tokens: 4% of supply
pub const S_REM_MIN: f64 = 4.0e13;
pub const S_AGE_MIN: i64 = 5;
pub const S_FIRST: u64 = 2;
pub const S_LAST: u64 = 20;
/// lamports
pub const S_VS_LO: f64 = 35e9;
pub const S_VS_HI: f64 = 110e9;
pub const S_STOP: f64 = 0.85;
/// send only with MORE than this many rival payers
pub const S_RIVALS: u32 = 2;
/// the rival count's window: slots s - 1 - S_RIVAL_SLOTS ..= s - 2
pub const S_RIVAL_SLOTS: u64 = 20;
pub const S_F: f64 = 0.4;
pub const S_HALF: f64 = 0.5;
// ---- DEVX's numbers ------------------------------------------------------------------------------------------------
/// raw tokens: 2% of supply
pub const D_BAL_MIN: f64 = 2.0e13;
pub const D_OUT: f64 = 0.015;
pub const D_WMAX: u64 = 150;
pub const D_MINOUT: f64 = 2.0 / 3.0;
pub const D_DELAY_MAX: u64 = 149;
/// the paper's exits (slots after the fill): [0] is the kind's own
pub const EXITS: [u64; 2] = [1, 5];
/// a sale's paper waits this many slots for the trades after it (the 5-slot exit of a next-slot fill)
pub const FINAL_SLOTS: u64 = 7;

// ---- SPLIT, pure ------------------------------------------------------------------------------------------------------

/// the ARM test of a listed wallet's sell from `b0` to `b1` raw tokens in a token `age` slots old: Err = why not
pub fn split_arm(b0: f64, b1: f64, age: i64) -> Result<(), &'static str> {
    if !(b0 > 0.0 && b1 >= 0.0 && b1 < b0) { return Err("no_sale"); }
    let sold = (b0 - b1) / b0;
    if sold < S_SOLD_LO { return Err("sold_small"); }
    if sold >= S_SOLD_HI { return Err("sold_big"); }
    if b1 < S_REM_MIN { return Err("rem_small"); }
    if age < S_AGE_MIN { return Err("young"); }
    Ok(())
}
/// the holder check's ceiling: floor(0.5 x rem) raw tokens
#[inline]
pub fn split_half(rem: f64) -> u64 { (S_HALF * rem.max(0.0)).floor() as u64 }
/// the curve after the wallet sold everything it still holds: k / (k / ref + rem)
#[inline]
pub fn split_floor(reference: f64, rem: f64, k: f64) -> f64 { k / (k / reference + rem.max(0.0)) }
/// the limit: the curve after our buy must be at or under ref - 0.4 x (ref - floor)
#[inline]
pub fn split_limit(reference: f64, floor: f64) -> f64 { reference - S_F * (reference - floor) }
#[inline]
pub fn split_fills(vs0: f64, net: f64, reference: f64, floor: f64) -> bool { vs0 + net <= split_limit(reference, floor) }
/// one slot's verdict: (send, why not / a note, stop for good). `rivals`: the other payers with failed buys in s-21 ..= s-2 (None: no
/// rival tap: the paper counts the slot as sent, marked "no_tap"; a live window does not send)
pub fn split_slot(reference: f64, vs_arm: f64, cap_open: bool, rivals: Option<u32>) -> (bool, Option<&'static str>, bool) {
    if reference < S_STOP * vs_arm { return (false, Some("stop"), true); }
    if cap_open { return (false, Some("cap"), false); }
    if !(S_VS_LO..=S_VS_HI).contains(&reference) { return (false, Some("band"), false); }
    match rivals { None => (true, Some("no_tap"), false), Some(n) if n <= S_RIVALS => (false, Some("rival_gate"), false), Some(_) => (true, None, false) }
}
/// A LIVE SPLIT try's limit on the token's own product `k` (vsol x vtok now): the pump buy's min tokens out that passes exactly when
/// the curve at execution is at or under limit - net, i.e. when the curve AFTER our buy is at or under the rule's limit.
/// -> (min tokens out, the limit as a pre-buy price, the limit state's virtual SOL); Err: why no try can be built
pub fn split_try_limit(ref_vsol: f64, k: f64, rem: f64, spend: u64, fr: f64) -> Result<(u64, f64, u64), &'static str> {
    if !(ref_vsol > 0.0 && k > 0.0 && rem > 0.0 && spend > 0 && (0.0..1.0).contains(&fr)) { return Err("split_no_state"); }
    let floor = split_floor(ref_vsol, rem, k);
    let x = spend as f64 / (1.0 + fr);
    let vl = split_limit(ref_vsol, floor) - x;
    if !(vl > 0.0) || vl >= 2.0 * S_VS_HI { return Err("split_no_limit"); }
    let tl = k / vl;
    let q = (tl * x / (vl + x)).floor();
    if !(q >= 1.0) { return Err("split_no_limit"); }
    Ok((q as u64, vl / tl, vl as u64))
}

// ---- DEVX, pure -------------------------------------------------------------------------------------------------------

/// the ARM test: a listed wallet's buy in the create slot (`age` 0) after which it holds `bal`
#[inline]
pub fn devx_arm(listed: bool, buy: bool, age: i64, bal: f64) -> bool { listed && buy && age == 0 && bal >= D_BAL_MIN }
/// the holder check's ceiling: floor(0.015 x bought) raw tokens
#[inline]
pub fn devx_ceiling(bought: f64) -> u64 { (D_OUT * bought.max(0.0)).floor() as u64 }
/// the first send slot
#[inline]
pub fn devx_first(create_slot: u64, delay: u64) -> u64 { create_slot + delay.clamp(1, D_DELAY_MAX) }
/// the tokens a buy of `net` lamports (after pump's fee) gets on a curve at `vs` with product `k`
#[inline]
pub fn tokens_at(vs: f64, net: f64, k: f64) -> f64 { k / vs - k / (vs + net) }
/// the paper's fill test: our buy at `vs0` gets at least 2/3 of what it would get on the curve predicted after the dev's full exit
#[inline]
pub fn devx_fills(vs0: f64, net: f64, reference: f64, bal: f64) -> bool { tokens_at(vs0, net, p7::K) >= D_MINOUT * tokens_at(p7::floor_of(reference, bal), net, p7::K) }
/// A LIVE DEVX try's limit: min tokens out = floor(2/3 x the tokens `spend` gets on the curve after the dev sold `bal` from `ref_vsol`)
/// -> (min tokens out, that min-out as a price, the predicted post-exit virtual SOL)
pub fn devx_try_limit(ref_vsol: f64, k: f64, bal: f64, spend: u64, fr: f64) -> Result<(u64, f64, u64), &'static str> {
    if !(ref_vsol > 0.0 && k > 0.0 && bal > 0.0 && spend > 0 && (0.0..1.0).contains(&fr)) { return Err("devx_no_state"); }
    let vpost = k / (k / ref_vsol + bal);
    let x = spend as f64 / (1.0 + fr);
    let q = (D_MINOUT * tokens_at(vpost, x, k)).floor();
    if !(q >= 1.0) || !(vpost > 0.0) { return Err("devx_no_limit"); }
    Ok((q as u64, x / q, vpost as u64))
}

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
}
impl MArm {
    /// the holder check's ceiling (raw tokens)
    pub fn ceiling(&self) -> u64 { if self.kind == DEVX { devx_ceiling(self.rem) } else { split_half(self.rem) } }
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
            let lim = if a.kind == DEVX { p7::floor_of(d.reference, d.bal_ref) } else { split_limit(d.reference, d.floor) };
            let net = p7::net_of(self.size);
            let crossed = if a.kind == DEVX { devx_fills(d.vs_after, net, d.reference, d.bal_ref) } else { split_fills(d.vs_after, net, d.reference, d.floor) };
            let mut j = serde_json::json!({"slot": d.s, "idx": d.i, "bt": d.bt, "sol": (d.sol * 1e3).round() / 1e3, "sig": d.sig.chars().take(16).collect::<String>(), "age": d.age,
                "slots_after_arm": d.s.saturating_sub(a.sa), "holder_before": d.b_before, "holder_after": d.b_after, "pct_sold": if d.b_before > 0.0 { ((d.b_before - d.b_after) / d.b_before * 1e4).round() / 100.0 } else { 0.0 },
                "closed": d.closed, "curve_before": sol(d.vs_before), "curve_after": sol(d.vs_after), "ref": sol(d.reference), "floor": sol(d.floor), "limit": sol(lim), "crossed": crossed, "sent": d.why.is_none()});
            if let Some(w) = d.why { j["why"] = w.into(); }
            j
        });
        let mut j = serde_json::json!({"kind": KINDS[ix(a.kind)], "mint": p7::b58(&a.mint), "wallet": p7::b58(&a.wallet), "holder": p7::b58(&a.wallet), "arm_slot": a.sa, "age": a.age, "first_slot": a.first, "window_last": a.last,
            "went": self.went, "result": self.result, "last_slot": self.last, "armed_slots": self.sent_slots(), "window_slots": self.slots.len(), "slots": slots, "withheld": wh,
            "no_tap": self.slots.iter().any(|r| r.why == Some("no_tap")), "dump": dump, "fills": fills, "fills_x5": f5, "exits": EXITS, "curve": sol(a.vs)});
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
    /// tries per sent slot, the paper's size (SOL), per kind
    pub k: [u32; 2], pub size: [f64; 2],
    w: FxHashMap<(Pk, u8), Win>,
    pend: Vec<Win>,
    /// the paper's one-position books per kind and exit
    books: [[FxHashMap<(i32, usize), u64>; 2]; 2],
    pub cur: u64,
    pub ev: Vec<MEv>,
    pub n_arms: [u64; 2],
    /// SPLIT: a listed wallet's sells that did not arm, by reason
    pub refused: FxHashMap<&'static str, u64>,
}

impl Core {
    pub fn new(k: [u32; 2], size: [f64; 2]) -> Core {
        Core { on: [false; 2], slist: FxHashSet::default(), dlist: FxHashMap::default(), k, size, w: FxHashMap::default(), pend: Vec::new(), books: Default::default(), cur: 0, ev: Vec::new(),
            n_arms: [0; 2], refused: FxHashMap::default() }
    }
    pub fn take(&mut self) -> Vec<MEv> { std::mem::take(&mut self.ev) }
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
        self.ev.push(MEv::Result(Box::new(MRes { arm: w.arm, result, last, slots: w.slots, sale: w.sale, cells: [Vec::new(), Vec::new()], size, went: w.went })));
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
        for key in keys {
            let k = self.k[ix(key.1)];
            let Some(w) = self.w.get_mut(&key) else { continue };
            w.ref_ss = w.vs; w.bal_ss = w.bal;
            let (lo, hi) = ((prev + 1).max(w.arm.first), s.min(w.arm.last));
            let mut stop_at: Option<u64> = None;
            let mut last_why = None;
            for x in lo..=hi {
                let rv = rivals(&key.0, x);
                let (send, why, stop) = if key.1 == SPLIT { split_slot(w.ref_ss, w.arm.vs, cap_open, rv) } else if cap_open { (false, Some("cap"), false) } else { (true, None, false) };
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
        for p in self.pend.iter_mut().filter(|p| p.arm.mint == t.mint) { p.tape.push((t.s, t.i, t.user, t.buy, t.sol, t.tok, t.vsol)); }
        for kind in [SPLIT, DEVX] {
            let key = (t.mint, kind);
            let Some(w) = self.w.get_mut(&key) else { continue };
            let vs_before = w.vs;
            w.vs = t.vsol; w.cur = (t.vsol as u64, vtok, fr, t.s, t.i);
            if t.user != w.arm.wallet { continue; }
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
            match split_arm(b0, b1, age) {
                Err(why) => *self.refused.entry(why).or_default() += 1,
                Ok(()) if pd7_armed => *self.refused.entry("pd7_window").or_default() += 1,
                Ok(()) => {
                    let vs_pre = p7::K / (p7::K / t.vsol - t.tok).max(1.0);
                    let a = MArm { kind: SPLIT, mint: t.mint, wallet: t.user, sa: t.s, idx: t.i, bt: t.bt, age, b0, rem: b1, vs_pre, vs: t.vsol, first: t.s + S_FIRST, last: t.s + S_LAST, delay: 0, creator: t.user == launch.1 };
                    self.arm(a, t, vtok, fr, b1);
                }
            }
        }
        if self.on[1] && free(self, DEVX) {
            if let Some(&delay) = self.dlist.get(&t.user).filter(|_| devx_arm(true, t.buy, age, b1)) {
                let a = MArm { kind: DEVX, mint: t.mint, wallet: t.user, sa: launch.0, idx: t.i, bt: t.bt, age, b0: 0.0, rem: b1, vs_pre: t.vsol - t.sol, vs: t.vsol, first: devx_first(launch.0, delay), last: launch.0 + D_WMAX,
                    delay: delay.clamp(1, D_DELAY_MAX), creator: t.user == launch.1 };
                self.arm(a, t, vtok, fr, b1);
            }
        }
    }

    fn arm(&mut self, a: MArm, t: &Tr, vtok: u64, fr: f64, bal: f64) {
        self.n_arms[ix(a.kind)] += 1;
        self.ev.push(MEv::Arm(Box::new(a.clone())));
        self.w.insert((a.mint, a.kind), Win { arm: a, slots: Vec::new(), went: false, vs: t.vsol, ref_ss: t.vsol, bal, bal_ss: bal, cur: (t.vsol as u64, vtok, fr, t.s, t.i), sale: None, tape: Vec::new() });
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
                    if w.arm.kind == DEVX { p7::Core::paper_with(d.s, d.i, d.vs_after, &w.tape, &[size], Some(book), true, *exit, &|vs0, net| devx_fills(vs0, net, d.reference, d.bal_ref)) }
                    else { p7::Core::paper_with(d.s, d.i, d.vs_after, &w.tape, &[size], Some(book), true, *exit, &|vs0, net| split_fills(vs0, net, d.reference, d.floor)) }
                }
            };
        }
        self.ev.push(MEv::Result(Box::new(MRes { arm: w.arm, result: "sale", last: d.s, slots: w.slots, sale: w.sale, cells, size, went: w.went })));
    }

    /// the run's end: every sale's paper with the trades seen so far, every armed window closed where it stands
    pub fn finish(&mut self) {
        let keys: Vec<(Pk, u8)> = self.w.keys().copied().collect();
        let cur = self.cur;
        for key in keys { self.close(key, "run_end", cur); }
        for w in std::mem::take(&mut self.pend) { self.finalize(w); }
    }
}
