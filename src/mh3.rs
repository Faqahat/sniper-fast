// =====================================================================================================================
// dip66 MH3-O: the Mayhem arm that buys right after ANOTHER WALLET's hard single-trade dump, the RULE and its PAPER (pure: no clock,
// no I/O, no engine types). Study and spec: ~/sniper-studies/sniper-mh3-1207/ (MH3_SPEC.md; FINDINGS.md; the reference code
// src/lib3.py, sim3.py, ev3lib.py, eval3.py is the reference for every definition here). The engine side is
// src/bin/snipe_engine/mh3arm.rs (inside the MH2-R arm: its books, fires, copies, positions, exits, sells, wallet ledger); the keys
// src/bin/snipe_engine/mh3ctl.rs.
//
//   TRIGGER  an EXECUTED pump TradeEvent, a SELL, by a wallet that is neither the Mayhem agent nor ours, on a Mayhem token whose
//            book we hold, with a single-trade drop 1 - p_after / p_before >= `drop` (0.35). p_before = the book's pool before the
//            trade (= the token's previous trade's pool: an agent trade moves the virtual SOL by more than its own SOL, so the pre-state
//            is never rebuilt from the event itself, MEASURED 12-07); p_after = the event's own virtual reserves after it.
//   GATES    virtual SOL after the dump in [v_lo, v_hi) = [0.25, 2.4) SOL; real / virtual token reserve after it >= 0.30; token seen
//            >= 60 slots with >= 10 agent trades; curve not complete; (the wrapper:) no open position on the token, the caps.
//   BUY      `size` (0.02 SOL in the test); min tokens out = what the size buys at `limit_post` (1.02) x p_after on the post-dump curve
//            (pl::limit_min_out with drop = 1 - 1.02): pump's 6042 then refuses the buy when anyone bought first.
//   EXIT     the first agent BUY in a later slot than the dump that leaves the price (our tokens in) >= `tp` (1.0) x entry; else
//            `exit_slots` (12) slots after the fill; the reserve guard.
//   PAPER    (kind "mh3", every passing trigger whose token's paper chain is free, and every fire): rows at landing 30 / 60 / 110 tx
//            behind the dump and the next slot's start, plus the study's 12-point landing grid (s20 .. n2100) weighted by the MEASURED
//            landing of one copy at CU price 1,000 (run 96 lane probe) = the probe-weighted expectation (PAPER and CAL). The sale uses
//            the study's sale model: our MEASURED stage-1 sell landing behind the exit decision (sim3.py LAG_AB / LAG_TM / LAG_EX),
//            into the curve with our own buy in the pool ((V + x) n / K, capped by the real SOL), pump's fee each way.
// A slot is ~0.2145 s (MEASURED 12-05): every timer here is in SLOTS.
// =====================================================================================================================
use crate::mh1::{self as m1, Pk, Res};
use crate::mh2::{Book, Tr};
use crate::presend_live as pl;
use rustc_hash::FxHashMap;
use serde::Serialize;

/// every setting of the rule (each a hot key: mh3ctl.rs; the defaults = the study's MH3-O)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Params {
    /// trigger: single-trade drop 1 - p_after / p_before >= this
    pub drop: f64,
    /// the buy's limit: this x the post-dump price on the post-dump curve
    pub limit_post: f64,
    /// lamports spent (pump's fee inside: size / (1 + fee) reaches the curve)
    pub size: u64,
    /// virtual SOL after the dump in [v_lo, v_hi) (lamports)
    pub v_lo: f64, pub v_hi: f64,
    /// real / virtual token reserve after the dump >= this (0 = off); a held position is sold at once under it
    pub reserve_min: f64,
    /// token seen for at least this many slots, with at least this many agent trades
    pub min_age: u64, pub min_agn: u32,
    /// exit: `tp` x entry on an agent buy in a later slot than the dump; else this many slots after the fill
    pub exit_slots: u64, pub tp: f64,
    /// the paper's fixed costs (lamports): a filled trip (the copy's fee + the sell's fee) / a fire that does not fill (the copy's fee)
    pub cost_fill: f64, pub cost_nofill: f64,
}
impl Params {
    /// MH3-O (MH3_SPEC.md; E2_DESIGNS.txt "MH3-O at test size 0.02"): costs of ONE copy at CU limit 100,000 x CU price 1,000
    /// (5,100 lamports) + the 50,000-lamport sell
    pub const O: Params = Params { drop: 0.35, limit_post: 1.02, size: 20_000_000, v_lo: 0.25e9, v_hi: 2.4e9, reserve_min: m1::RESERVE_MIN, min_age: 60, min_agn: 10,
        exit_slots: 12, tp: 1.0, cost_fill: 55_100.0, cost_nofill: 5_100.0 };
}

// ---------------------------------------------------------------------------------------------------------------- the decision

/// what the rule knew at the trigger
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Facts {
    pub slot: u64, pub idx: u32,
    /// the dump's SOL out and tokens in
    pub sol: u64, pub tok: u64,
    /// price before (the book) and after (the event), x 1e9 (lamports per raw token x 1e9); the single-trade drop
    pub p_before: f64, pub p_after: f64, pub drop: f64,
    /// the pool before (the book) and after (the event)
    pub v0: f64, pub k0: f64, pub v1: f64, pub k1: f64,
    /// real / virtual token reserve after the dump
    pub rtv: f64,
    /// slots since the token's first trade seen; agent trades seen; buys by other wallets in the 20 slots up to the dump (recorded only)
    pub age: u64, pub agn: u32, pub act20: u32,
    /// the size (lamports), the min tokens out and the limit price x 1e9
    pub size: u64, pub min_out: u64, pub limit_p: f64,
}

/// the rule's answer for one executed trade
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decision {
    /// another wallet's sell with drop >= `drop` on a book we hold (a TRIGGER: recorded)
    pub trigger: bool,
    /// trigger AND every stateless gate: a buy goes out unless something of ours blocks it
    pub pass: bool,
    /// why not (the first check that failed; "" = pass)
    pub why: &'static str,
    pub f: Facts,
}

/// THE RULE (`decide_o`) for the executed trade `t` on the token's book `bk` as it stood BEFORE `t` (the wrapper calls it before the
/// book takes the trade). `size_over`: a size other than p.size (the probe mode's cap)
pub fn decide_o(bk: &Book, t: &Tr, p: &Params, size_over: Option<u64>) -> Decision {
    let mut f = Facts { slot: t.slot, idx: t.idx, sol: t.sol, tok: t.tok, ..Default::default() };
    let no = |why: &'static str, trigger: bool, f: Facts| Decision { trigger, pass: false, why, f };
    if t.buy { return no("buy", false, f); }
    if t.agent { return no("agent_seller", false, f); }
    if t.ours { return no("our_wallet", false, f); }
    if bk.complete { return no("complete", false, f); }
    if t.slot < bk.last_slot { return no("stale_slot", false, f); }
    let (pre, post) = (bk.res, Res { v: t.vsol as f64, k: t.vtok as f64, r: 0.0 });
    f.v0 = pre.v; f.k0 = pre.k; f.v1 = post.v; f.k1 = post.k;
    f.age = t.slot.saturating_sub(bk.first_slot); f.agn = bk.agn; f.act20 = bk.activity(t.slot, 20);
    if !(pre.v > 0.0 && pre.k > 0.0 && post.v > 0.0 && post.k > 0.0) { return no("no_pool", false, f); }
    f.p_before = pre.price() * 1e9; f.p_after = post.price() * 1e9;
    f.drop = 1.0 - post.price() / pre.price();
    f.rtv = m1::reserve_ratio(post.k);
    if !(f.drop >= p.drop) { return no("drop", false, f); }
    // ---- a TRIGGER from here on
    if !(post.v >= p.v_lo && post.v < p.v_hi) { return no("band", true, f); }
    if p.reserve_min > 0.0 && f.rtv < p.reserve_min { return no("reserve", true, f); }
    if f.age < p.min_age { return no("young", true, f); }
    if f.agn < p.min_agn { return no("few_agent_trades", true, f); }
    f.size = size_over.unwrap_or(p.size);
    let Some((min_out, lim, _vl)) = pl::limit_min_out(t.vsol, t.vtok, f.size, bk.fee(), 1.0 - p.limit_post) else { return no("untradeable", true, f) };
    f.min_out = min_out; f.limit_p = lim * 1e9;
    Decision { trigger: true, pass: true, why: "", f }
}

// ---------------------------------------------------------------------------------------------------------------- the paper

/// one paper landing row: `ds` slots after the dump; `rel`: block index = the dump's + `d` (same slot), else `d` itself
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowDef { pub name: &'static str, pub ds: u64, pub rel: bool, pub d: u32 }
/// the display rows (landing 30 / 60 / 110 tx behind the dump: our block index = the dump's + 31 / 61 / 111, the engine's tx_behind
/// as mh2::landing counts it; the next slot's start) then the study's landing grid (ev3lib.GRID_MAIN: same slot at the dump's index
/// + 20 .. + 300, the next slot at index 15 .. 320, slot + 2 at index 100)
pub const ROWS: [RowDef; NR] = [
    RowDef { name: "30", ds: 0, rel: true, d: 31 }, RowDef { name: "60", ds: 0, rel: true, d: 61 }, RowDef { name: "110", ds: 0, rel: true, d: 111 }, RowDef { name: "next", ds: 1, rel: false, d: 0 },
    RowDef { name: "s20", ds: 0, rel: true, d: 20 }, RowDef { name: "s45", ds: 0, rel: true, d: 45 }, RowDef { name: "s85", ds: 0, rel: true, d: 85 }, RowDef { name: "s130", ds: 0, rel: true, d: 130 },
    RowDef { name: "s200", ds: 0, rel: true, d: 200 }, RowDef { name: "s300", ds: 0, rel: true, d: 300 }, RowDef { name: "n15", ds: 1, rel: false, d: 15 }, RowDef { name: "n50", ds: 1, rel: false, d: 50 },
    RowDef { name: "n110", ds: 1, rel: false, d: 110 }, RowDef { name: "n200", ds: 1, rel: false, d: 200 }, RowDef { name: "n320", ds: 1, rel: false, d: 320 }, RowDef { name: "n2100", ds: 2, rel: false, d: 100 }];
pub const ND: usize = 4;
pub const NG: usize = 12;
pub const NR: usize = ND + NG;
/// MEASURED: where ONE copy at CU price 1,000 lands behind the agent sell it answered (run 96's lane probe, 556 tries; ev3lib.profiles
/// "probe_1k" mapped onto the grid with ev3lib.grid_of), in ROWS[ND..] order. Same slot 55.8%
pub const PROBE_1K: [f64; NG] = [0.014388489208633094, 0.039568345323741004, 0.17086330935251798, 0.1366906474820144, 0.10431654676258993, 0.09172661870503597,
    0.025179856115107913, 0.12949640287769784, 0.09892086330935251, 0.10071942446043165, 0.05575539568345324, 0.03237410071942446];
/// the row whose (pseudo) position is log mode's one-position-per-token chain (ev3lib.load_main: HOLD at grid point n50, tracked
/// whether it fills or not; the token is free after its exit decision's slot)
pub const CHAIN_ROW: usize = 11;
/// CAL = the study's calibration of the paper on OUR stage-1 money (cal3.py, data/kappa_s1.json, MEASURED on 156 fires): gains x A,
/// losses x B, fills x KF; fixed costs exact
pub const CAL_A: f64 = 0.5493088218766978;
pub const CAL_B: f64 = 1.1271873205049798;
pub const CAL_KF: f64 = 0.7715541425098186;
/// the sale model: OUR MEASURED stage-1 sell landing (run 96, 77 sells at the 50,000-lamport fee; sim3.py): (slots after the
/// decision, block index relative to the decision's (agent-buy exits in the same slot) or absolute, weight)
pub const LAG_TP: [(u64, bool, u32, f64); 11] = [(0, true, 44, 0.092), (0, true, 80, 0.092), (0, true, 118, 0.092), (0, true, 128, 0.092), (0, true, 226, 0.092),
    (1, false, 11, 0.104), (1, false, 24, 0.104), (1, false, 44, 0.104), (1, false, 78, 0.104), (1, false, 159, 0.104), (2, false, 50, 0.02)];
pub const LAG_TIMER: [(u64, bool, u32, f64); 10] = [(0, false, 108, 0.158), (0, false, 125, 0.158), (0, false, 174, 0.158), (0, false, 246, 0.158), (0, false, 374, 0.158),
    (1, false, 15, 0.042), (1, false, 35, 0.042), (1, false, 74, 0.042), (1, false, 75, 0.042), (1, false, 188, 0.042)];
/// INFERRED (sim3.py): a decision on an executed trade (the reserve guard) sells in the next slot
pub const LAG_EX: [(u64, bool, u32, f64); 5] = [(1, false, 11, 0.2), (1, false, 24, 0.2), (1, false, 44, 0.2), (1, false, 78, 0.2), (1, false, 159, 0.2)];
const K_TIMER: u8 = 0;
const K_TP: u8 = 1;
const K_RESERVE: u8 = 4;
fn kind_s(k: u8) -> &'static str { match k { K_TIMER => "timer", K_TP => "tp", _ => "reserve" } }

/// one row's result (kind "mh3": mh3_paper)
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct RowRec {
    pub row: &'static str,
    pub fill: bool,
    /// tokens bought (raw)
    pub tok: f64,
    /// "tp" | "timer" | "reserve" | "" (no fill)
    pub exit: &'static str,
    pub exit_slot: u64,
    /// slots from the fill to the exit decision
    pub held: u64,
    /// the sale's SOL (after pump's fee; the lag mixture's mean), SOL
    pub out: f64,
    /// the curve result: out - size (SOL); 0 when it did not fill
    pub curve: f64,
    /// net SOL: curve - cost_fill; a row that did not fill: - cost_nofill
    pub pnl: f64,
}

/// the paper at OUR ACTUAL landing (probe / live: the fire's copy): where it landed, what the chain said, what the paper says there
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ActRec {
    pub slot: u64, pub idx: u32,
    /// "ok" (filled) | the failure ("6042", "deadline", ...)
    pub res: String,
    /// the paper's own fill test at that position (the tokens the size buys there >= min out)
    pub paper_fill: bool,
    /// the outcome with OUR REAL tokens and entry (a fill), sold by the paper's sale model; else the no-fill cost
    pub r: RowRec,
}

/// the probe-weighted expectation over the grid (PROBE_1K): fill probability, curve, net (PAPER) and CAL
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Exp { pub f: f64, pub curve: f64, pub net: f64, pub cal: f64, pub cal_f: f64 }

#[derive(Clone, Debug, Serialize)]
pub struct PaperRec {
    pub id: u64,
    #[serde(serialize_with = "ser_pk")] pub mint: Pk,
    pub x_slot: u64, pub x_idx: u32,
    /// the trigger fired (probe / live): the actual landing's row follows
    pub fired: bool,
    /// this window held the token's paper chain (log mode's one position per token)
    pub chain: bool,
    pub size: f64, pub min_out: f64,
    /// buys by other wallets after the dump in its slot / in the next slot
    pub same_n: u32, pub next_n: u32,
    pub rows: Vec<RowRec>,
    pub grid: Vec<RowRec>,
    pub exp: Exp,
    pub act: Option<ActRec>,
    pub cost_fill: f64, pub cost_nofill: f64,
}
fn ser_pk<S: serde::Serializer>(k: &Pk, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&m1::b58(k)) }

/// the exit / sale settings the paper uses (the keys in force)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperP { pub tp: f64, pub exit_slots: u64, pub reserve_min: f64, pub cost_fill: f64, pub cost_nofill: f64 }
impl PaperP { pub fn of(p: &Params) -> PaperP { PaperP { tp: p.tp, exit_slots: p.exit_slots, reserve_min: p.reserve_min, cost_fill: p.cost_fill, cost_nofill: p.cost_nofill } } }

/// a pool with its real SOL known or not (NaN)
#[derive(Clone, Copy, Debug, Default)]
pub struct Pool { pub v: f64, pub k: f64, pub r: f64 }

#[derive(Clone, Copy, Debug, Default)]
struct Pt { slot: u64, idx: u32, w: f64, pool: Pool, done: bool }
#[derive(Clone, Debug, Default)]
struct PRow {
    slot: u64, idx: u32,
    /// the pool right before the landing position (tracked until the row is evaluated)
    pool: Pool,
    eval: bool, fill: bool, track: bool,
    /// our REAL buy is in the tape (the actual row of a real fill): the pool with us = the tape's pool
    real: bool,
    tok: f64, pe: f64,
    dec: Option<(u8, u64, u32)>,
    pts: Vec<Pt>, y: f64, done: bool,
}
struct Win { id: u64, mint: Pk, xs: u64, xi: u32, x: f64, size: f64, fr: f64, min_out: f64, cur: Pool, rows: Vec<PRow>, act: Option<(PRow, String, bool)>, await_act: bool,
    fired: bool, chain: bool, same_n: u32, next_n: u32 }

/// the pool tracking rule: a trade at `tp` moves every position after it
#[inline]
fn after(tp: (u64, u32), pos: (u64, u32)) -> bool { tp < pos }

/// THE PAPER of the MH3-O arm (one window per trigger it follows)
pub struct Paper {
    wins: Vec<Win>,
    /// log mode's one position per token: blocked through this slot (u64::MAX: until the chain row's exit decision)
    chain: FxHashMap<Pk, u64>,
    pub out: Vec<PaperRec>,
    pub cur_slot: u64,
    pub p: PaperP,
    last_retire: u64,
}
impl Paper {
    pub fn new(p: PaperP) -> Paper { Paper { wins: Vec::new(), chain: FxHashMap::default(), out: Vec::new(), cur_slot: 0, p, last_retire: 0 } }
    pub fn take(&mut self) -> Vec<PaperRec> { std::mem::take(&mut self.out) }
    pub fn open_n(&self) -> usize { self.wins.len() }
    /// log mode's one position per token: a paper position of `mint` is (still) open at `slot`
    pub fn chain_open(&self, mint: &Pk, slot: u64) -> bool { self.chain.get(mint).is_some_and(|until| slot <= *until) }

    /// A WINDOW for the passing trigger `id` (the dump at (xs, xi) on `mint`, leaving the pool `post`). `fired`: the actual landing
    /// follows (land_*); `chain`: this window holds the token's paper chain
    #[allow(clippy::too_many_arguments)]
    pub fn open(&mut self, id: u64, mint: Pk, xs: u64, xi: u32, post: Pool, size: u64, fr: f64, min_out: u64, fired: bool, chain: bool) {
        let x = size as f64 / (1.0 + fr);
        let rows = ROWS.iter().map(|r| PRow { slot: xs + r.ds, idx: if r.rel { xi.saturating_add(r.d) } else { r.d }, pool: post, ..Default::default() }).collect();
        if chain { self.chain.insert(mint, u64::MAX); }
        self.wins.push(Win { id, mint, xs, xi, x, size: size as f64, fr, min_out: min_out as f64, cur: post, rows, act: None, await_act: fired, fired, chain, same_n: 0, next_n: 0 });
    }

    /// our copy of fire `id` FILLED at (slot, idx) with `tok` tokens for `sol` lamports into the curve (call it BEFORE `trade` of that
    /// buy: the pool before it is the window's current pool)
    pub fn land_fill(&mut self, id: u64, slot: u64, idx: u32, tok: u64, sol: u64) {
        let Some(w) = self.wins.iter_mut().find(|w| w.id == id && w.await_act) else { return };
        let pf = paper_fill(&w.cur, w.x, w.min_out);
        let tok = tok as f64;
        let r = PRow { slot, idx, pool: w.cur, eval: true, fill: true, track: true, real: true, tok, pe: sol as f64 / tok.max(1.0), ..Default::default() };
        w.act = Some((r, "ok".to_string(), pf)); w.await_act = false;
    }
    /// our copy of fire `id` landed FAILED at (slot, idx) (`res`: the failure)
    pub fn land_fail(&mut self, id: u64, slot: u64, idx: u32, res: &str) {
        let Some(w) = self.wins.iter_mut().find(|w| w.id == id && w.await_act) else { return };
        let pf = paper_fill(&w.cur, w.x, w.min_out);
        let r = PRow { slot, idx, pool: w.cur, eval: true, done: true, ..Default::default() };
        w.act = Some((r, res.to_string(), pf)); w.await_act = false;
    }
    /// fire `id` ended without a landing the feed showed (unseen / dropped): the window closes on its rows alone
    pub fn land_none(&mut self, id: u64) { if let Some(w) = self.wins.iter_mut().find(|w| w.id == id) { w.await_act = false; } }

    /// ONE EXECUTED TRADE of a token we hold a book of (chain order; `post` = the book after it, r NaN when not known)
    pub fn trade(&mut self, t: &Tr, post: Pool) {
        if self.wins.is_empty() { return; }
        let p = self.p;
        let tp = (t.slot, t.idx);
        let mut chain_set: Vec<(Pk, u64)> = Vec::new();
        for w in self.wins.iter_mut().filter(|w| w.mint == t.mint) {
            if tp <= (w.xs, w.xi) { continue; }
            if t.buy && !t.agent && !t.ours { if t.slot == w.xs { w.same_n += 1; } else if t.slot == w.xs + 1 { w.next_n += 1; } }
            let (cur, x, xs, min_out, fr) = (w.cur, w.x, w.xs, w.min_out, w.fr);
            for (j, r) in w.rows.iter_mut().enumerate() {
                if step(r, t, tp, post, cur, x, xs, min_out, fr, &p, j == CHAIN_ROW, false) && j == CHAIN_ROW && w.chain { chain_set.push((w.mint, r.dec.map_or(xs + 1 + p.exit_slots, |d| d.1))); }
            }
            // the actual row's sale points still open at OUR OWN real sell take the pool right before it (our sale is in the tape)
            if let Some((r, _, _)) = w.act.as_mut() { step(r, t, tp, post, cur, x, xs, min_out, fr, &p, false, t.ours && !t.buy); }
            w.cur = post;
        }
        for (m, s) in chain_set { self.chain.insert(m, s); }
    }

    /// every slot <= `upto` is complete: fills, timer decisions, sales; finished windows -> `out`
    pub fn clock(&mut self, slot: u64) {
        if slot <= self.cur_slot { return; }
        let upto = slot - 1;
        self.cur_slot = slot;
        let p = self.p;
        let mut chain_set: Vec<(Pk, u64)> = Vec::new();
        let mut i = 0;
        while i < self.wins.len() {
            let w = &mut self.wins[i];
            let (cur, x, xs, min_out, fr) = (w.cur, w.x, w.xs, w.min_out, w.fr);
            let mut open = false;
            for (j, r) in w.rows.iter_mut().enumerate() {
                let decided = tick(r, upto, cur, x, min_out, fr, &p, j == CHAIN_ROW);
                if decided && j == CHAIN_ROW && w.chain { chain_set.push((w.mint, r.dec.map_or(xs + 1 + p.exit_slots, |d| d.1))); }
                if !r.done { open = true; }
            }
            if let Some((r, _, _)) = w.act.as_mut() { tick(r, upto, cur, x, min_out, fr, &p, false); if !r.done { open = true; } }
            // a fired window whose landing never came: given up 64 slots after the dump
            if w.await_act && upto > xs + 64 { w.await_act = false; }
            if !open && !w.await_act {
                let w = self.wins.swap_remove(i);
                // a chain row that never reached a decision (no pool to buy into): the token is free after the timer's length
                if w.chain && self.chain.get(&w.mint) == Some(&u64::MAX) { chain_set.push((w.mint, w.xs + 1 + p.exit_slots)); }
                let rec = finish(&w, &p);
                self.out.push(rec);
                continue;
            }
            i += 1;
        }
        for (m, s) in chain_set { self.chain.insert(m, s); }
        if slot >= self.last_retire + 5_000 {
            self.last_retire = slot;
            self.chain.retain(|_, until| *until == u64::MAX || *until + 2 >= slot);
        }
    }

    /// the end of a run / replay: every open window closes as if its slots were over
    pub fn finish(&mut self) {
        let s = self.cur_slot.max(self.wins.iter().map(|w| w.xs).max().unwrap_or(0)) + self.p.exit_slots + 8;
        for w in self.wins.iter_mut() { w.await_act = false; }
        self.clock(s);
        self.clock(s + 2);
    }
}

/// the paper's own fill test at the pool `c`: the tokens x buys there >= min out
fn paper_fill(c: &Pool, x: f64, min_out: f64) -> bool { let n = c.k * x / (c.v + x); n >= min_out && n < c.k && c.k > m1::TOK_FLOOR }

/// evaluate a row's fill at its tracked pool (the pool right before its position)
fn evaluate(r: &mut PRow, x: f64, min_out: f64, chain_row: bool) {
    r.eval = true;
    let n = if r.pool.v + x > 0.0 { r.pool.k * x / (r.pool.v + x) } else { 0.0 };
    r.fill = n >= min_out && n < r.pool.k && r.pool.k > m1::TOK_FLOOR;
    // the chain row is followed to its exit decision whether it filled or not (the study's HOLD)
    r.track = r.fill || (chain_row && n > 0.0 && n < r.pool.k);
    if r.track { r.tok = n; r.pe = x / n; }
    if !r.track { r.done = true; }
}

/// the exit decision `k` at (slot, idx): the sale points of the lag model, their pools starting at `pool`
fn decide(r: &mut PRow, k: u8, slot: u64, idx: u32, pool: Pool) {
    r.dec = Some((k, slot, idx));
    if !r.fill { r.done = true; return; }
    let lag: &[(u64, bool, u32, f64)] = match k { K_TP => &LAG_TP, K_TIMER => &LAG_TIMER, _ => &LAG_EX };
    r.pts = lag.iter().map(|(ds, rel, d, w)| Pt { slot: slot + ds, idx: if *rel { idx.saturating_add(*d) } else { *d }, w: *w, pool, done: false }).collect();
}

/// the sale's SOL at the pool before a sale point: (V + x) n / K capped by the real SOL + x (our buy not in the tape) or V n / (K + n)
/// capped by the real SOL (our real buy in it), pump's fee; 0 on a completed curve
fn value(n: f64, real: bool, c: &Pool, x: f64, fr: f64) -> f64 {
    if c.k <= m1::TOK_FLOOR { return 0.0; }
    let (g, cap) = if real { (c.v * n / (c.k + n), c.r) } else { ((c.v + x) * n / c.k, c.r + x) };
    let g = if cap.is_finite() { g.min(cap.max(0.0)) } else { g };
    g * (1.0 - fr)
}

/// the sale points due now (`upto_pos`: a trade at that position; `upto_slot`: every slot <= it is over) take their pool's value;
/// the others follow the trade's pool `post`
fn resolve_pts(r: &mut PRow, upto_pos: Option<(u64, u32)>, upto_slot: Option<u64>, post: Option<Pool>, x: f64, fr: f64) {
    let (n, real) = (r.tok, r.real);
    let mut all = true;
    let mut add = 0.0;
    for pt in r.pts.iter_mut() {
        if pt.done { continue; }
        let due = upto_pos.is_some_and(|tp| !after(tp, (pt.slot, pt.idx))) || upto_slot.is_some_and(|u| pt.slot <= u);
        if due { pt.done = true; add += pt.w * value(n, real, &pt.pool, x, fr); }
        else { if let Some(pp) = post { pt.pool = pp; } all = false; }
    }
    r.y += add;
    if all { r.done = true; }
}

/// one row on one trade; true = the row's exit was decided now
#[allow(clippy::too_many_arguments)]
fn step(r: &mut PRow, t: &Tr, tp: (u64, u32), post: Pool, cur: Pool, x: f64, xs: u64, min_out: f64, fr: f64, p: &PaperP, chain_row: bool, freeze: bool) -> bool {
    if r.done { return false; }
    if !r.eval {
        if after(tp, (r.slot, r.idx)) { r.pool = post; return false; }
        evaluate(r, x, min_out, chain_row);
        if r.done { return false; }
    }
    let mut decided = false;
    if r.track && r.dec.is_none() {
        let t_slot = r.slot + p.exit_slots;
        if t.slot >= t_slot {
            // the timer came first: the decision at the start of its slot, with the pool before this trade
            decide(r, K_TIMER, t_slot, 0, cur);
            decided = true;
        } else {
            let (kk, ratio) = if r.real { (post.k, if post.k > 0.0 { (post.v / post.k) / r.pe } else { 0.0 }) } else {
                let kk = post.k - r.tok;
                (kk, if kk > 0.0 { ((post.v + x) / kk) / r.pe } else { 0.0 })
            };
            if p.reserve_min > 0.0 && m1::reserve_ratio(kk) < p.reserve_min { decide(r, K_RESERVE, t.slot, t.idx, post); return true; }
            if t.agent && t.buy && t.slot > xs && kk > 0.0 && ratio >= p.tp { decide(r, K_TP, t.slot, t.idx, post); return true; }
        }
    }
    if r.dec.is_some() && !r.done {
        if freeze { resolve_pts(r, None, Some(u64::MAX), None, x, fr); } else { resolve_pts(r, Some(tp), None, Some(post), x, fr); }
    }
    decided
}

/// one row at the slot clock; true = the row's exit was decided now
#[allow(clippy::too_many_arguments)]
fn tick(r: &mut PRow, upto: u64, cur: Pool, x: f64, min_out: f64, fr: f64, p: &PaperP, chain_row: bool) -> bool {
    if r.done { return false; }
    if !r.eval {
        if r.slot > upto { return false; }
        evaluate(r, x, min_out, chain_row);
        if r.done { return false; }
    }
    let mut decided = false;
    if r.track && r.dec.is_none() && r.slot + p.exit_slots <= upto + 1 { decide(r, K_TIMER, r.slot + p.exit_slots, 0, cur); decided = true; }
    if r.dec.is_some() && !r.done { resolve_pts(r, None, Some(upto), None, x, fr); }
    decided
}

fn row_rec(name: &'static str, r: &PRow, size: f64, p: &PaperP) -> RowRec {
    if !r.fill { return RowRec { row: name, pnl: -p.cost_nofill / 1e9, ..Default::default() }; }
    let (k, s) = r.dec.map_or((K_TIMER, 0), |d| (d.0, d.1));
    let curve = (r.y - size) / 1e9;
    RowRec { row: name, fill: true, tok: r.tok, exit: kind_s(k), exit_slot: s, held: s.saturating_sub(r.slot), out: r.y / 1e9, curve, pnl: curve - p.cost_fill / 1e9 }
}

fn finish(w: &Win, p: &PaperP) -> PaperRec {
    let rows: Vec<RowRec> = (0..ND).map(|j| row_rec(ROWS[j].name, &w.rows[j], w.size, p)).collect();
    let grid: Vec<RowRec> = (ND..NR).map(|j| row_rec(ROWS[j].name, &w.rows[j], w.size, p)).collect();
    let exp = expect(&grid, p);
    let act = w.act.as_ref().map(|(r, res, pf)| ActRec { slot: r.slot, idx: r.idx, res: res.clone(), paper_fill: *pf, r: row_rec("act", r, w.size, p) });
    PaperRec { id: w.id, mint: w.mint, x_slot: w.xs, x_idx: w.xi, fired: w.fired, chain: w.chain, size: w.size, min_out: w.min_out, same_n: w.same_n, next_n: w.next_n, rows, grid, exp, act,
        cost_fill: p.cost_fill, cost_nofill: p.cost_nofill }
}

/// THE PROBE-WEIGHTED EXPECTATION (eval3.outcome / calib): f = sum w_g 1[fill_g], curve = sum w_g 1[fill_g] curve_g,
/// net = curve - f x cost_fill - (1 - f) x cost_nofill; CAL = A max(curve, 0) + B min(curve, 0) - KF f x cost_fill - (1 - KF f) x cost_nofill
pub fn expect(grid: &[RowRec], p: &PaperP) -> Exp {
    let (fc, nc) = (p.cost_fill / 1e9, p.cost_nofill / 1e9);
    let f: f64 = grid.iter().zip(PROBE_1K).map(|(r, w)| if r.fill { w } else { 0.0 }).sum();
    let g: f64 = grid.iter().zip(PROBE_1K).map(|(r, w)| if r.fill { w * r.curve } else { 0.0 }).sum();
    let net = g - f * fc - (1.0 - f) * nc;
    let cal = CAL_A * g.max(0.0) + CAL_B * g.min(0.0) - CAL_KF * f * fc - (1.0 - CAL_KF * f) * nc;
    Exp { f, curve: g, net, cal, cal_f: CAL_KF * f }
}

// ---------------------------------------------------------------------------------------------------------------- budgets

/// MH3's own budgets (each a hot key; RUN totals of MH3's own wallet ledger: MH2 keeps its own)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Budgets {
    /// fills of the run (probe and live together)
    pub max_fills: u64,
    /// the run's wallet-delta loss of MH3's settled positions, failed copies and failed sells (lamports)
    pub loss_cap: u64,
    /// the run's fees of MH3's landed failed transactions (failed copies + failed sells, lamports)
    pub fee_cap: u64,
    /// failed sells on one position
    pub sell_fail_max: u32,
}
impl Budgets {
    /// the Frankfurt probe (MH3_SPEC.md: 300 fills, fee cap 0.1 SOL, loss cap 0.10 SOL by wallet, 3 failed sells per position)
    pub const PROBE: Budgets = Budgets { max_fills: 300, loss_cap: 100_000_000, fee_cap: 100_000_000, sell_fail_max: 3 };
}

/// THE BUDGET reached now, if any (pure): `fills` = MH3's fills of the run; `led` = MH3's own wallet ledger; `sell_failed` = the most
/// failed sells any one MH3 position has
pub fn budget_hit(b: &Budgets, fills: u64, led: &crate::mh2::Ledger, sell_failed: u32) -> Option<(&'static str, String)> {
    if fills >= b.max_fills { return Some(("max_fills", format!("{fills} fills >= {}", b.max_fills))); }
    let net = led.total.net();
    if -net >= b.loss_cap as i64 {
        return Some(("loss_cap", format!("MH3 wallet deltas of the run {:+.6} SOL (buys {:+.6}, sells {:+.6}, closes {:+.6}, failed tries {:+.6}, failed sells {:+.6}) <= -{:.6}",
            net as f64 / 1e9, led.total.buys as f64 / 1e9, led.total.sells as f64 / 1e9, led.total.closes as f64 / 1e9, led.total.failed_tries as f64 / 1e9, led.total.failed_sells as f64 / 1e9, b.loss_cap as f64 / 1e9)));
    }
    if led.total.failed_fees() >= b.fee_cap { return Some(("fee_cap", format!("MH3 failed-transaction fees of the run {:.6} SOL >= {:.6}", led.total.failed_fees() as f64 / 1e9, b.fee_cap as f64 / 1e9))); }
    if sell_failed >= b.sell_fail_max.max(1) { return Some(("sell_failed", format!("{sell_failed} failed sells on one position >= {}", b.sell_fail_max))); }
    None
}

#[cfg(test)]
#[path = "mh3_tests.rs"]
mod tests;
