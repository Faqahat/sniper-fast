// =====================================================================================================================
// dip64 MH2-R: the REACTIVE Mayhem arm, the RULE (pure: no clock, no I/O, no engine types). Study and spec:
// ~/sniper-studies/sniper-mh2plan-1205/FINDINGS.md (sections C, D.ii; the replay code src/v1_cands.py, sim.py, v5_mh2_final.py is
// the reference for every definition here). The engine wrapper is src/bin/snipe_engine/mh2arm.rs; src/bin/mh2_replay.rs runs THIS
// code over a collector tape day for the parity check against the study's picks.
//
// WHAT IT TRADES. pump.fun Mayhem tokens carry pump's own "agent" that buys or sells every 2-3 slots at random (src/mh1.rs has the
// agent's reserve rule: its instruction carries b, the trade is floor(R x (10000 - b) / 10000) SOL, so a SELL's effect on the price
// is known from the instruction BEFORE it executes). The frozen rule ("MH2-R v1", picked on 11-24..11-29, held out 11-30..12-05):
//   TRIGGER  an agent SELL seen before execution (shreds) on a token whose book we hold, whose PREDICTED price after the sell is a
//            new low of its slot and at least `drop` (40%) under the slot-start price (the price after the token's last trade before
//            the slot). [the study: 1 - p_after / p_slot_start >= D on the executed tape]
//   FILTER   virtual SOL after the predicted sell in [v_lo, v_hi) = [0.25, 2.4) SOL; real / virtual token reserve after it >= 0.30
//            (the graduation guard); >= 2 buys by OTHER wallets (not the agent, not us) in the token's trades of slots X-20 .. X
//            before the sell; token seen >= 60 slots; >= 10 agent trades; no position of ours on the token.
//   BUY      size by pool band: 0.02 SOL in [0.25, 0.7), 0.057 in [0.7, 1.6), 0.10 in [1.6, 2.4); min tokens out = what the size
//            buys at `limit` (0.60) x the slot-start price on the slot-start curve (pl::limit_min_out: pump's on-chain 6042 check
//            then fills the buy iff the price where it lands is at or under the limit).
//   EXIT     the first agent BUY, in a later slot than the trigger and after our fill, that leaves the pool's price (our tokens in
//            it) at or above `tp` (1.0) x our entry price -> sell at once; else `exit_slots` (23) slots after the fill; at once when
//            a trade leaves the reserve ratio under the guard.
//   PAPER    per landing row 5 / 10 / 30 / 60 / 110 tx behind the agent sell (same slot) and the next slot: filled iff the tokens
//            the size buys at that position's pool are >= the min-out; the sale goes INTO the curve with our own tokens in the pool
//            ((V + x) n / K, capped by the real SOL reserve), at the END of the exit's slot, pump's fee each way and the real fixed
//            costs of the send recipe (`cost_fill` / `cost_nofill`, lamports).
// A slot is ~0.2145 s (MEASURED 12-05): every timer here is in SLOTS.
// =====================================================================================================================
use crate::mh1::{self as m1, Pk, Res};
use crate::presend_live as pl;
use rustc_hash::FxHashMap;
use serde::Serialize;

/// paper landing rows: tx behind the agent sell in its slot (-1 = the next slot's first position = the pool at the slot's end)
pub const ROWS: [i32; 6] = [5, 10, 30, 60, 110, -1];
pub const NR: usize = 6;
/// the row whose (pseudo) position is the log mode's one-position-per-token chain (the study's `hold_tp1_L23` of row 60)
pub const CHAIN_ROW: usize = 3;
/// pump's fee each way when a token's own rate is not known
pub const FEE: f64 = m1::FEE;
/// a Token-2022 token account's rent (paid at the buy, back at the close)
pub const ATA_RENT: u64 = 2_074_080;
/// the landing histogram's edges (tx behind the agent sell, same slot): <= 5, 10, 30, 60, 110, more; then the next slot or later
pub const HIST_EDGES: [i64; 5] = [5, 10, 30, 60, 110];
pub const NH: usize = 7;
pub const HIST_NAMES: [&str; NH] = ["<=5", "<=10", "<=30", "<=60", "<=110", ">110", "next_slot"];

/// every setting of the rule (each a hot key of the engine wrapper; the defaults = the study's values)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Params {
    /// trigger: predicted drop from the slot-start price >= this
    pub drop: f64,
    /// trigger: the instruction's b <= this (10000 = no cap; FINDINGS D.ii writes "b <= 6500": see the parity note in BUILD.md)
    pub b_max: u16,
    /// buy limit: this x the slot-start price
    pub limit: f64,
    /// pool bands on the virtual SOL after the predicted sell (lamports): [v_lo, b1) size[0], [b1, b2) size[1], [b2, v_hi) size[2]
    pub v_lo: f64, pub b1: f64, pub b2: f64, pub v_hi: f64,
    /// lamports spent per band (pump's fee inside: size / (1 + fee) reaches the curve)
    pub size: [u64; 3],
    /// activity: at least `act_min` buys by other wallets in the token's trades of slots X - act_slots ..= X before the sell
    pub act_min: u32, pub act_slots: u64,
    /// the reserve guard: real / virtual token reserve >= this to buy; under it while we hold = sell at once (0 = off)
    pub reserve_min: f64,
    /// token seen for at least this many slots, with at least this many agent trades
    pub min_age: u64, pub min_agn: u32,
    /// exit: `tp` x entry on an agent buy; else this many slots after the fill
    pub exit_slots: u64, pub tp: f64,
    /// paper: the fixed cost (lamports) of a FILLED trip (the landing copy's fee and tip, the other copies' failed fees, the sell's
    /// fee and tip) and of a fire that did not fill (every copy's failed fee)
    pub cost_fill: f64, pub cost_nofill: f64,
    /// a book idle this many slots is forgotten
    pub idle_slots: u64,
}
impl Params {
    /// MH2-R v1 (FINDINGS D.ii; C3B: tier D, drop >= 40%, >= 2 recent buys). Paper costs: the lean recipe (buy copy 5,000 + 90,000 CU x
    /// 350,000 uL = 36,500; two failed copies 73,000; sell 50,000 = 159,500 lamports; no tips) / three failed copies 109,500
    pub const V1: Params = Params { drop: 0.40, b_max: 10_000, limit: 0.60, v_lo: 0.25e9, b1: 0.7e9, b2: 1.6e9, v_hi: 2.4e9, size: [20_000_000, 57_000_000, 100_000_000], act_min: 2, act_slots: 20,
        reserve_min: m1::RESERVE_MIN, min_age: 60, min_agn: 10, exit_slots: 23, tp: 1.0, cost_fill: 159_500.0, cost_nofill: 109_500.0, idle_slots: 100_000 };
    /// the band (0, 1, 2) of a pool with `v` lamports of virtual SOL after the sell; None outside [v_lo, v_hi)
    pub fn band(&self, v: f64) -> Option<usize> {
        if !(v >= self.v_lo && v < self.v_hi) { None } else if v < self.b1 { Some(0) } else if v < self.b2 { Some(1) } else { Some(2) }
    }
}

// ---------------------------------------------------------------------------------------------------------------- inputs

/// one executed pump trade of a Mayhem token (chain order). `ours`: by our own wallet (never counted as activity). `rsol`: the
/// event's real SOL reserve after the trade (TradeEvent offset 113; None = kept by the book). `fr`: pump's fee rate on this token
/// (0 = unknown: FEE)
#[derive(Clone, Copy, Debug)]
pub struct Tr { pub slot: u64, pub idx: u32, pub mint: Pk, pub agent: bool, pub ours: bool, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub rsol: Option<u64>, pub fr: f64 }

/// a token's book
#[derive(Clone, Debug)]
pub struct Book {
    pub res: Res, pub r_known: bool, pub first_slot: u64, pub last_slot: u64, pub agn: u32, pub last_ag_slot: u64,
    /// the slot-start state of slot `ss_slot` (the pool after the token's last trade before it) and the lowest price in that slot so far
    pub ss_slot: u64, pub ss: Res, pub slot_min: f64,
    /// buys by other wallets per recent slot (slot, count), oldest first
    pub act: Vec<(u64, u16)>,
    pub fr: f64,
    /// the curve is complete (no real token left): never traded again here
    pub complete: bool,
}
impl Book {
    pub fn new(res: Res, r_known: bool, first_slot: u64, last_slot: u64, agn: u32, last_ag_slot: u64) -> Book {
        Book { res, r_known, first_slot, last_slot, agn, last_ag_slot, ss_slot: 0, ss: res, slot_min: f64::INFINITY, act: Vec::new(), fr: 0.0, complete: res.k <= m1::TOK_FLOOR }
    }
    /// buys by other wallets in the token's trades of slots >= `slot` - `slots` so far
    pub fn activity(&self, slot: u64, slots: u64) -> u32 { self.act.iter().filter(|x| x.0 + slots >= slot).map(|x| x.1 as u32).sum() }
    /// the slot-start state and the slot's lowest price so far, for a trade of slot `slot` that has not executed yet
    pub fn slot_ref(&self, slot: u64) -> (Res, f64) { if self.ss_slot == slot { (self.ss, self.slot_min) } else { (self.res, f64::INFINITY) } }
    pub fn fee(&self) -> f64 { if self.fr > 0.0 { self.fr } else { FEE } }
}

// ---------------------------------------------------------------------------------------------------------------- the decision

/// what the rule knew at the trigger
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Facts {
    pub slot: u64, pub b: u16,
    /// the slot-start price, the slot's lowest price before the sell (0 = none), the predicted price after it (x 1e9: lamports per raw token x 1e9)
    pub p0: f64, pub p_min: f64, pub p_pred: f64,
    /// the predicted drop from the slot-start price; the sell's predicted SOL
    pub drop: f64, pub ag_sol: f64,
    /// the pool before the sell and predicted after it (lamports / raw tokens)
    pub v0: f64, pub k0: f64, pub r0: f64, pub v1: f64, pub k1: f64, pub r1: f64,
    /// the slot-start pool the limit is set on
    pub vs: f64, pub ks: f64,
    /// real / virtual token reserve after the predicted sell
    pub rtv: f64,
    /// buys by other wallets in the last act_slots slots; slots since the token's first trade seen; agent trades so far
    pub act: u32, pub age: u64, pub agn: u32,
    /// the band (1..3; 0 = outside), the size (lamports), the min tokens out and the limit price x 1e9
    pub band: u8, pub size: u64, pub min_out: u64, pub limit_p: f64,
}

/// the rule's answer for one agent sell seen before execution
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decision {
    /// the trigger condition holds (b cap, drop from the slot start, a new low of the slot)
    pub trigger: bool,
    /// trigger AND every stateless filter (band, reserve, activity, age, agent trades): a buy would go out if nothing of ours blocks it
    pub pass: bool,
    /// why not (the first check that failed; "" = pass)
    pub why: &'static str,
    pub f: Facts,
}

/// THE RULE for an agent SELL with instruction value `b` on `bk`, seen in slot `slot` before it executes. `size_over`: a fixed size
/// (the probe mode's) instead of the band's
pub fn decide(bk: &Book, slot: u64, b: u16, p: &Params, size_over: Option<u64>) -> Decision {
    let mut f = Facts { slot, b, ..Default::default() };
    let no = |why: &'static str, trigger: bool, f: Facts| Decision { trigger, pass: false, why, f };
    if bk.complete { return no("complete", false, f); }
    if slot < bk.last_slot { return no("stale_slot", false, f); }
    let (ss, smin) = bk.slot_ref(slot);
    f.v0 = bk.res.v; f.k0 = bk.res.k; f.r0 = bk.res.r; f.vs = ss.v; f.ks = ss.k;
    f.p0 = ss.price() * 1e9; f.p_min = if smin.is_finite() { smin * 1e9 } else { 0.0 };
    f.age = slot.saturating_sub(bk.first_slot); f.agn = bk.agn; f.act = bk.activity(slot, p.act_slots);
    if !bk.r_known || !(bk.res.r > 0.0) { return no("r_unknown", false, f); }
    let Some((post, sol, _tok, _mv)) = m1::predict(&bk.res, false, b) else { return no("no_predict", false, f) };
    if !(ss.price() > 0.0) { return no("no_predict", false, f); }
    f.v1 = post.v; f.k1 = post.k; f.r1 = post.r; f.ag_sol = sol / 1e9;
    f.p_pred = post.price() * 1e9;
    f.drop = 1.0 - post.price() / ss.price();
    f.rtv = m1::reserve_ratio(post.k);
    let band = p.band(post.v);
    f.band = band.map_or(0, |x| x as u8 + 1);
    if b > p.b_max { return no("b_over", false, f); }
    if !(f.drop >= p.drop) { return no("drop", false, f); }
    if !(post.price() < smin) { return no("not_new_low", false, f); }
    // ---- a TRIGGER from here on
    let Some(bi) = band else { return no("band", true, f) };
    if p.reserve_min > 0.0 && f.rtv < p.reserve_min { return no("reserve", true, f); }
    if f.act < p.act_min { return no("activity", true, f); }
    if f.age < p.min_age { return no("young", true, f); }
    if f.agn < p.min_agn { return no("few_agent_trades", true, f); }
    f.size = size_over.unwrap_or(p.size[bi]);
    let Some((min_out, lim, _vl)) = pl::limit_min_out(ss.v as u64, ss.k as u64, f.size, bk.fee(), 1.0 - p.limit) else { return no("untradeable", true, f) };
    f.min_out = min_out; f.limit_p = lim * 1e9;
    Decision { trigger: true, pass: true, why: "", f }
}

// ---------------------------------------------------------------------------------------------------------------- the paper

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct RowRec {
    pub row: i32,
    pub fill: bool,
    /// tokens bought (raw)
    pub tok: f64,
    /// "tp" | "timer" | "reserve" | "graduated" | "" (no fill)
    pub exit: &'static str,
    pub exit_slot: u64,
    /// slots from the fill to the exit
    pub held: u64,
    /// the sale's SOL into our wallet before the fixed costs (after pump's fee), SOL
    pub out: f64,
    /// net SOL: the sale - the size - cost_fill; a row that did not fill: - cost_nofill
    pub pnl: f64,
    /// the sale of ALL the row's tokens was worth more than the real SOL in the pool: `out` is the part the real SOL pays.
    /// MEASURED by simulation (5 Dec, SIM.md): on chain such a FULL sale reverts with pump's 6024 Overflow, it is not paid capped;
    /// the engine sells the part the real SOL pays (mh2::sellable) and leaves the rest
    pub cap: bool,
}

/// one paper window = one trigger that passed every stateless filter (kind "mh2")
#[derive(Clone, Debug, Serialize)]
pub struct PaperRec {
    pub id: u64,
    #[serde(serialize_with = "ser_pk")] pub mint: Pk,
    pub x_slot: u64, pub x_idx: u32,
    /// the trigger was seen before execution ("shred") or only executed ("exec": the live arm would not have fired)
    pub src: &'static str,
    pub size: f64, pub min_out: f64,
    /// buys by other wallets after the sell in its slot / in the next slot (the study's contested / follower view)
    pub same_n: u32, pub next_n: u32,
    pub rows: [RowRec; NR],
    pub cost_fill: f64, pub cost_nofill: f64,
}
fn ser_pk<S: serde::Serializer>(k: &Pk, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&m1::b58(k)) }

#[derive(Clone, Copy, Debug, Default)]
struct PRow { v: f64, k: f64, fill: bool, tok: f64, pe: f64, fill_slot: u64, exit_at: u64, why: u8, done: bool }
struct PWin { mint: Pk, x_slot: u64, x_idx: u32, x: f64, fr: f64, min_out: f64, crossed: bool, rows: [PRow; NR], rec: PaperRec,
    /// the chain row's pseudo position (tracked whether it filled or not): (tokens, entry), its take-profit slot
    chain: (f64, f64), chain_tp: u64 }
const W_TP: u8 = 1; const W_RESERVE: u8 = 2; const W_GRAD: u8 = 3;

// ---------------------------------------------------------------------------------------------------------------- the core

/// an agent sell seen before execution, waiting for its execution
#[derive(Clone, Copy, Debug)]
pub struct Pending { pub id: u64, pub slot: u64, pub d: Decision, pub paper: bool }

/// what `trade` tells the wrapper
#[derive(Clone, Copy, Debug, Default)]
pub struct TradeOut {
    /// the token has a book (a Mayhem token we follow)
    pub known: bool,
    pub pre: Res, pub post: Res,
    /// this trade is the execution of the pending trigger `id` (its decision): (id, the decision, seen before execution)
    pub trig: Option<(u64, Decision, bool)>,
    /// the trade completed the curve
    pub completed: bool,
}

pub struct Core {
    pub p: Params,
    pub books: FxHashMap<Pk, Book>,
    pend: FxHashMap<Pk, Pending>,
    paper: Vec<PWin>,
    /// log mode's one position per token: blocked through this slot
    chain: FxHashMap<Pk, u64>,
    pub out: Vec<PaperRec>,
    pub cur_slot: u64,
    next_id: u64,
    last_retire: u64,
    pub n_trades: u64, pub n_agent: u64, pub n_sells_seen: u64, pub n_trig: u64, pub n_pass: u64, pub n_exec_only: u64,
    pub why: std::collections::BTreeMap<&'static str, u64>,
}

impl Core {
    pub fn new(p: Params) -> Core {
        Core { p, books: FxHashMap::default(), pend: FxHashMap::default(), paper: Vec::new(), chain: FxHashMap::default(), out: Vec::new(), cur_slot: 0, next_id: 0, last_retire: 0,
            n_trades: 0, n_agent: 0, n_sells_seen: 0, n_trig: 0, n_pass: 0, n_exec_only: 0, why: Default::default() }
    }
    pub fn take(&mut self) -> Vec<PaperRec> { std::mem::take(&mut self.out) }
    pub fn open_paper(&self) -> usize { self.paper.len() }
    /// log mode's one position per token: a paper position of `mint` is (still) open at `slot`
    pub fn chain_open(&self, mint: &Pk, slot: u64) -> bool { self.chain.get(mint).is_some_and(|until| slot <= *until) }
    /// a token known before its first trade seen (the preload; a Mayhem create: Res { v: 30e9, k: 1.073e15, r: 0 })
    pub fn preload(&mut self, mint: Pk, b: Book) { self.books.insert(mint, b); }
    /// the b an agent trade about to execute carries, from its SOL against the book's real SOL (the replay's stand-in for the instruction)
    pub fn implied_b(&self, mint: &Pk, sol: u64) -> Option<u16> { self.books.get(mint).filter(|b| b.r_known).and_then(|b| m1::implied_b(b.res.r, sol as f64)) }

    /// AN AGENT SELL SEEN BEFORE EXECUTION in slot `slot` with instruction value `b`: the rule's decision (counted; kept until the
    /// sell executes). `size_over`: the probe size. `paper`: start the paper when it executes (the wrapper's call: `pass` and the
    /// token's paper chain free)
    pub fn shred(&mut self, mint: &Pk, slot: u64, b: u16, size_over: Option<u64>) -> Option<Pending> {
        let bk = self.books.get(mint)?;
        let d = decide(bk, slot, b, &self.p, size_over);
        self.n_sells_seen += 1;
        *self.why.entry(if d.pass { "pass" } else { d.why }).or_default() += 1;
        if d.trigger { self.n_trig += 1; }
        if d.pass { self.n_pass += 1; }
        if !d.trigger { return None; }
        self.next_id += 1;
        let paper = d.pass && !self.chain_open(mint, slot);
        let pn = Pending { id: self.next_id, slot, d, paper };
        if self.pend.len() > 4_096 { let cur = self.cur_slot; self.pend.retain(|_, x| x.slot + 4 >= cur); }
        self.pend.insert(*mint, pn);
        // the chain is taken from the trigger on (a second sell of the slot cannot open another paper position)
        if paper { self.chain.insert(*mint, slot + self.p.exit_slots + 1); }
        Some(pn)
    }

    /// the slot clock (call it at least once per slot, before that slot's trades; `trade` calls it too)
    pub fn clock(&mut self, slot: u64) {
        if slot <= self.cur_slot { return; }
        let upto = slot - 1;
        self.cur_slot = slot;
        if !self.paper.is_empty() { self.roll(upto); }
        if slot >= self.last_retire + 5_000 {
            self.last_retire = slot;
            let idle = self.p.idle_slots;
            self.books.retain(|_, b| b.last_slot + idle >= slot);
            self.chain.retain(|_, until| *until + 2 >= slot);
            self.pend.retain(|_, x| x.slot + 4 >= slot);
        }
    }

    /// every slot <= `upto` is complete: the paper windows' fills and exits
    fn roll(&mut self, upto: u64) {
        let p = self.p;
        let mut i = 0;
        while i < self.paper.len() {
            let w = &mut self.paper[i];
            let Some(bk) = self.books.get(&w.mint) else { self.paper.swap_remove(i); continue };
            let res = bk.res;
            let r_known = bk.r_known;
            if !w.crossed && w.x_slot <= upto {
                // the trigger's slot is over: every row's fill at its position's pool (the next slot: the pool at the slot's end)
                w.crossed = true;
                let mut any = false;
                for (j, r) in w.rows.iter_mut().enumerate() {
                    if ROWS[j] < 0 { r.v = res.v; r.k = res.k; }
                    let tok = r.k * w.x / (r.v + w.x);
                    let rr = &mut w.rec.rows[j];
                    rr.row = ROWS[j];
                    if j == CHAIN_ROW { w.chain = (tok, w.x / tok); }
                    if tok >= w.min_out && tok < r.k { r.fill = true; r.tok = tok; r.pe = w.x / tok; r.fill_slot = if ROWS[j] < 0 { w.x_slot + 1 } else { w.x_slot }; rr.fill = true; rr.tok = tok; any = true; }
                    else { r.done = true; rr.pnl = -p.cost_nofill / 1e9; }
                }
                // no row filled: the study's chain does not keep the trigger: the token is free again
                if !any { self.chain.remove(&w.mint); }
            }
            if w.crossed {
                let mut open = false;
                for (j, r) in w.rows.iter_mut().enumerate() {
                    if r.done { continue; }
                    let due_x = r.exit_at != 0 && r.exit_at <= upto;
                    let due_tm = upto >= r.fill_slot + p.exit_slots;
                    if due_x || due_tm {
                        let (why, at) = if due_x { (match r.why { W_TP => "tp", W_RESERVE => "reserve", _ => "graduated" }, r.exit_at) } else { ("timer", r.fill_slot + p.exit_slots) };
                        // the sale INTO the curve with our own buy still in the pool: (V + x) n / K, never more than the real SOL there
                        let mut cap = false;
                        let gross = if why == "graduated" || res.k <= m1::TOK_FLOOR { 0.0 } else {
                            let g = (res.v + w.x) * r.tok / res.k;
                            if r_known { let c = (res.r + w.x).max(0.0); cap = g > c; g.min(c) } else { g }
                        };
                        let out = gross * (1.0 - w.fr);
                        let rr = &mut w.rec.rows[j];
                        rr.cap = cap;
                        rr.exit = why; rr.exit_slot = at; rr.held = at.saturating_sub(r.fill_slot); rr.out = out / 1e9;
                        rr.pnl = (out - w.rec.size - p.cost_fill) / 1e9;
                        r.done = true;
                    } else { open = true; }
                }
                if !open {
                    let w = self.paper.swap_remove(i);
                    self.out.push(w.rec);
                    continue;
                }
            }
            i += 1;
        }
    }

    /// one executed trade (chain order)
    pub fn trade(&mut self, t: &Tr) -> TradeOut {
        self.clock(t.slot);
        let (post_v, post_k, sol) = (t.vsol as f64, t.vtok as f64, t.sol as f64);
        if !self.books.contains_key(&t.mint) {
            // only the agent's trades open a book (a Mayhem token never seen: its first agent trade)
            if !t.agent { return TradeOut::default(); }
            let (v0, k0) = if t.buy { (post_v - sol, post_k + t.tok as f64) } else { (post_v + sol, post_k - t.tok as f64) };
            let fresh = (v0 * k0 / m1::K_FRESH - 1.0).abs() < 0.005;
            let (r0, known) = match t.rsol { Some(r) => (if t.buy { r as f64 - sol } else { r as f64 + sol }, true), None => (if fresh { v0 - m1::S_FRESH } else { 0.0 }, fresh) };
            self.books.insert(t.mint, Book::new(Res { v: v0, k: k0, r: r0 }, known, t.slot, t.slot.saturating_sub(1), 0, 0));
        }
        let Some(bk) = self.books.get_mut(&t.mint) else { return TradeOut::default() };
        self.n_trades += 1;
        let pre = bk.res;
        if t.slot > bk.ss_slot { bk.ss = pre; bk.ss_slot = t.slot; bk.slot_min = f64::INFINITY; }
        let post_r = match t.rsol { Some(r) => { bk.r_known = true; r as f64 } None => if t.buy { pre.r + sol } else { pre.r - sol } };
        let post = Res { v: post_v, k: post_k, r: post_r };
        bk.res = post; bk.last_slot = t.slot;
        bk.slot_min = bk.slot_min.min(post.price());
        if t.fr > 0.0 { bk.fr = t.fr; }
        if t.agent { bk.agn += 1; bk.last_ag_slot = t.slot; self.n_agent += 1; }
        let completed = !bk.complete && post_k <= m1::TOK_FLOOR;
        if completed { bk.complete = true; }
        if !t.agent && !t.ours && t.buy {
            match bk.act.last_mut() { Some(x) if x.0 == t.slot => x.1 = x.1.saturating_add(1), _ => bk.act.push((t.slot, 1)) }
            if bk.act.len() > 48 { let lo = t.slot.saturating_sub(64); bk.act.retain(|x| x.0 >= lo); }
        }
        let fr = bk.fee();
        let mut out = TradeOut { known: true, pre, post, trig: None, completed };
        // the pending trigger's execution: the agent's sell of that slot
        if t.agent && !t.buy {
            if let Some(pn) = self.pend.get(&t.mint).copied().filter(|x| x.slot == t.slot) {
                self.pend.remove(&t.mint);
                out.trig = Some((pn.id, pn.d, true));
                if pn.paper { self.paper_open(pn.id, t, &pn.d, fr, "shred"); }
            }
        }
        // the open paper windows of this token
        if !self.paper.is_empty() {
            let (p, mut tp_chain) = (self.p, None);
            for w in self.paper.iter_mut().filter(|w| w.mint == t.mint) {
                if (t.slot, t.idx) <= (w.x_slot, w.x_idx) { continue; }
                if !w.crossed {
                    // the trigger's slot: the rows' pools by position; who bought behind the sell
                    if t.slot == w.x_slot {
                        for (j, r) in w.rows.iter_mut().enumerate() { if ROWS[j] >= 0 && t.idx <= w.x_idx + ROWS[j] as u32 { r.v = post.v; r.k = post.k; } }
                        if t.buy && !t.agent && !t.ours { w.rec.same_n += 1; }
                    }
                    continue;
                }
                if t.slot == w.x_slot + 1 && t.buy && !t.agent && !t.ours { w.rec.next_n += 1; }
                // the chain row's take-profit frees the token for the next trigger (the study's hold)
                if w.chain_tp == 0 && t.agent && t.buy && t.slot > w.x_slot && w.chain.0 > 0.0 && post.k > w.chain.0 {
                    if ((post.v + w.x) / (post.k - w.chain.0)) / w.chain.1 >= p.tp && t.slot < w.x_slot + p.exit_slots { w.chain_tp = t.slot; tp_chain = Some((w.mint, t.slot)); }
                }
                for r in w.rows.iter_mut() {
                    if r.done || !r.fill || r.exit_at != 0 || (t.slot, 0) < (r.fill_slot, 0) { continue; }
                    // the pool with our own buy in it: (V + x, K - n)
                    let kk = post.k - r.tok;
                    if post.k <= m1::TOK_FLOOR { r.exit_at = t.slot; r.why = W_GRAD; }
                    else if p.reserve_min > 0.0 && m1::reserve_ratio(kk) < p.reserve_min { r.exit_at = t.slot; r.why = W_RESERVE; }
                    else if t.agent && t.buy && t.slot > w.x_slot && kk > 0.0 && ((post.v + w.x) / kk) / r.pe >= p.tp { r.exit_at = t.slot; r.why = W_TP; }
                }
            }
            if let Some((m, s)) = tp_chain { self.chain.insert(m, s); }
        }
        out
    }

    /// an agent SELL that executes WITHOUT having been seen before execution: the rule on the book as it stands (the wrapper calls it
    /// right BEFORE `trade` for such a sell; the live arm never fires on it). Returns the trigger (id, decision) if it is one
    pub fn exec_only(&mut self, mint: &Pk, slot: u64, sol: u64, size_over: Option<u64>) -> Option<Pending> {
        if self.pend.get(mint).is_some_and(|x| x.slot == slot) { return None; }
        let b = self.implied_b(mint, sol)?;
        let bk = self.books.get(mint)?;
        let d = decide(bk, slot, b, &self.p, size_over);
        if !d.trigger { return None; }
        self.n_exec_only += 1;
        self.next_id += 1;
        Some(Pending { id: self.next_id, slot, d, paper: false })
    }

    fn paper_open(&mut self, id: u64, t: &Tr, d: &Decision, fr: f64, src: &'static str) {
        let x = d.f.size as f64 / (1.0 + fr);
        let rec = PaperRec { id, mint: t.mint, x_slot: t.slot, x_idx: t.idx, src, size: d.f.size as f64, min_out: d.f.min_out as f64, same_n: 0, next_n: 0, rows: [RowRec::default(); NR],
            cost_fill: self.p.cost_fill, cost_nofill: self.p.cost_nofill };
        let row = PRow { v: t.vsol as f64, k: t.vtok as f64, ..Default::default() };
        self.paper.push(PWin { mint: t.mint, x_slot: t.slot, x_idx: t.idx, x, fr, min_out: d.f.min_out as f64, crossed: false, rows: [row; NR], rec, chain: (0.0, 0.0), chain_tp: 0 });
    }

    /// the end of a replay: every slot seen is complete; open paper windows close on their timers
    pub fn finish(&mut self) {
        let s = self.cur_slot + self.p.exit_slots + 3;
        self.clock(s);
        self.roll(s);
    }
}

/// the preload file's entries (mh1_preload.py's format): {"mh1_books": 1, "slot": N, "books": {mint: [first_slot, last_slot, agn, last_ag_slot, v, k, r]}}
pub fn preload_json(core: &mut Core, text: &str) -> Result<(usize, u64), String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if v["mh1_books"].as_u64() != Some(1) { return Err("not a Mayhem books preload (mh1_books: 1)".into()); }
    let mut n = 0;
    for (m, a) in v["books"].as_object().ok_or("books")? {
        let (Some(mint), Some(a)) = (m1::pk(m), a.as_array()) else { continue };
        if a.len() < 7 { continue; }
        let f = |i: usize| a[i].as_f64().unwrap_or(0.0);
        // the preload's real SOL is only as fresh as the file: the first trade seen with the event's own reserve corrects it
        core.preload(mint, Book::new(Res { v: f(4), k: f(5), r: f(6) }, true, f(0) as u64, f(1) as u64, f(2) as u32, f(3) as u64));
        n += 1;
    }
    Ok((n, v["slot"].as_u64().unwrap_or(0)))
}

// ---------------------------------------------------------------------------------------------------------------- a live position

/// a real position (the wrapper's book of them)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pos { pub trig_slot: u64, pub fill_slot: u64, pub fill_idx: u32, pub tokens: u64, pub sol_in: u64 }
impl Pos {
    /// our entry price (the SOL that reached the curve per raw token)
    pub fn pe(&self) -> f64 { self.sol_in as f64 / (self.tokens as f64).max(1.0) }
}

/// THE EXIT RULE on a trade of the token at (`slot`, `idx`) that leaves (or, for an agent buy seen before execution, is predicted to
/// leave) the pool at (`v`, `k`) (our tokens in it): Some(why) = "graduated" (the curve is complete: nothing to sell here) |
/// "reserve" (the guard: sell at once) | "tp" (an agent buy, later than the trigger's slot and after our fill, at or above tp x entry)
pub fn exit_on_trade(pos: &Pos, p: &Params, slot: u64, idx: u32, agent_buy: bool, v: f64, k: f64) -> Option<&'static str> {
    if k <= m1::TOK_FLOOR { return Some("graduated"); }
    if p.reserve_min > 0.0 && m1::reserve_ratio(k) < p.reserve_min { return Some("reserve"); }
    if agent_buy && slot > pos.trig_slot && (slot, idx) > (pos.fill_slot, pos.fill_idx) && (v / k) / pos.pe() >= p.tp { return Some("tp"); }
    None
}
/// THE PART OF A POSITION A SALE CAN TAKE OUT NOW. Pump's sell pays n V / (K + n) lamports out of the curve's REAL SOL and REVERTS
/// (6024 Overflow) when that is more than the real SOL there: it is never paid capped. MEASURED by simulation on mainnet, 5 Dec
/// (SIM.md: two holders on two Mayhem tokens: the full sale 6024, the part below the real SOL fine). The tape day's paper has such an
/// exit on 3 of 3,390 fills, all at the agent's buy (our tokens then worth more than everything in the pool).
/// -> `tokens` when the whole sale fits (or the pool is not known: as before), else SELL_PART x the largest amount that fits
/// (R K / (V - R)); 0 = what fits is worth under `dust` lamports (not worth a sell's fee)
pub const SELL_PART: f64 = 0.97;
pub fn sellable(tokens: u64, v: f64, k: f64, r: Option<f64>, dust: f64) -> u64 {
    let Some(r) = r else { return tokens };
    if !(v > 0.0 && k > 0.0 && r >= 0.0 && v > r) { return tokens; }
    let n = tokens as f64;
    if n * v / (k + n) <= r { return tokens; }
    let part = (r * k / (v - r) * SELL_PART).floor().max(0.0).min(n);
    if part * v / (k + part) < dust { return 0; }
    part as u64
}

/// THE TIMER: `exit_slots` slots after the fill
pub fn exit_on_clock(pos: &Pos, p: &Params, slot_now: u64) -> bool { slot_now >= pos.fill_slot + p.exit_slots }

// ---------------------------------------------------------------------------------------------------------------- caps

/// the fires-per-second cap: a token bucket of `rate` per second, burst `rate` (pure: the caller gives the time)
#[derive(Clone, Copy, Debug)]
pub struct Bucket { rate: f64, cap: f64, tokens: f64, last_ns: u64 }
impl Bucket {
    pub fn new(rate: u32) -> Bucket { let r = rate.max(1) as f64; Bucket { rate: r, cap: r, tokens: r, last_ns: 0 } }
    fn fill(&mut self, now_ns: u64) {
        if now_ns > self.last_ns { self.tokens = (self.tokens + (now_ns - self.last_ns) as f64 / 1e9 * self.rate).min(self.cap); self.last_ns = now_ns; }
    }
    pub fn peek(&mut self, now_ns: u64) -> bool { self.fill(now_ns); self.tokens >= 1.0 }
    pub fn take(&mut self, now_ns: u64) -> bool { self.fill(now_ns); if self.tokens >= 1.0 { self.tokens -= 1.0; true } else { false } }
}

/// THE CAPS on a would-be fire (pure): `open` = our open positions and fires in flight, `on_mint` = one of them is on this token
pub fn cap_check(open: usize, on_mint: bool, max_pos: u32, fps: &mut Bucket, now_ns: u64) -> Result<(), &'static str> {
    if on_mint { return Err("open_position"); }
    if open >= max_pos as usize { return Err("cap_positions"); }
    if !fps.peek(now_ns) { return Err("cap_fps"); }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------- the wallet ledger

/// one UTC day of WALLET DELTAS (lamports, signed: what the wallet's balance moved by) of the arm's own transactions
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Day {
    /// days since the epoch (UTC)
    pub day: u64,
    /// settled positions: their buys (spend, pump fee, tx fee, tip, the token account's rent), their sells, their closes (rent back)
    pub buys: i64, pub sells: i64, pub closes: i64,
    /// landed failed buy copies (fee only), landed failed sells
    pub failed_tries: i64, pub failed_sells: i64,
    /// wallet deltas of lane probes (fees only)
    pub lane_probes: i64,
    pub fires: u64, pub fills: u64, pub settled: u64, pub abandoned: u64,
}
impl Day {
    /// the day's net of everything settled (open positions are not in it: `Ledger::open_cost`)
    pub fn net(&self) -> i64 { self.buys + self.sells + self.closes + self.failed_tries + self.failed_sells + self.lane_probes }
    /// the fees of landed failed transactions (a positive number)
    pub fn failed_fees(&self) -> u64 { (-(self.failed_tries + self.failed_sells)).max(0) as u64 }
}

/// THE WALLET LEDGER (FINDINGS D.i.4 / D.ii): the loss cap and the net come from wallet deltas, never from a journal estimate.
/// A position's buy delta waits in `open` until the position is settled (sold, or abandoned = the whole buy is a loss); failed
/// tries and failed sells count at once
#[derive(Clone, Debug, Default)]
pub struct Ledger {
    pub cur: Day, pub total: Day,
    /// open positions: (the buy's wallet delta, exact = read from the chain; else the estimate), the sells so far
    open: FxHashMap<u64, (i64, bool, i64)>,
}
impl Ledger {
    /// the UTC day of `unix_s`; Some(the finished day) when it rolled
    pub fn roll(&mut self, unix_s: u64) -> Option<Day> {
        let d = unix_s / 86_400;
        if self.cur.day == d { return None; }
        // the first call names the day: what was booked before it stays
        if self.cur.day == 0 { self.cur.day = d; return None; }
        let old = self.cur;
        self.cur = Day { day: d, ..Default::default() };
        Some(old)
    }
    pub fn fire(&mut self) { self.cur.fires += 1; self.total.fires += 1; }
    pub fn failed_try(&mut self, fee: u64) { self.cur.failed_tries -= fee as i64; self.total.failed_tries -= fee as i64; }
    pub fn failed_sell(&mut self, fee: u64) { self.cur.failed_sells -= fee as i64; self.total.failed_sells -= fee as i64; }
    pub fn lane_probe(&mut self, fee: u64) { self.cur.lane_probes -= fee as i64; self.total.lane_probes -= fee as i64; }
    /// a fill: the position `id` opens with its buy's wallet delta (negative; `exact`: read from the chain)
    pub fn open(&mut self, id: u64, buy_delta: i64, exact: bool) { self.cur.fills += 1; self.total.fills += 1; self.open.insert(id, (buy_delta, exact, 0)); }
    /// the buy's exact wallet delta arrived
    pub fn buy_exact(&mut self, id: u64, delta: i64) { if let Some(o) = self.open.get_mut(&id) { o.0 = delta; o.1 = true; } }
    /// a sell of the position landed OK: its wallet delta
    pub fn sell(&mut self, id: u64, delta: i64) { if let Some(o) = self.open.get_mut(&id) { o.2 += delta; } }
    /// the position is done: sold (`abandoned` false) or left (graduated / unsold: its buy is a loss). `close_delta`: the rent back of a
    /// separate close. Returns the position's net wallet delta
    pub fn settle(&mut self, id: u64, close_delta: i64, abandoned: bool) -> Option<(i64, bool)> {
        let (buy, exact, sells) = self.open.remove(&id)?;
        for d in [&mut self.cur, &mut self.total] { d.buys += buy; d.sells += sells; d.closes += close_delta; d.settled += 1; if abandoned { d.abandoned += 1; } }
        Some((buy + sells + close_delta, exact))
    }
    /// a wallet delta that arrives after the position was settled (a late close, a background sell)
    pub fn late(&mut self, delta: i64, close: bool) { for d in [&mut self.cur, &mut self.total] { if close { d.closes += delta; } else { d.sells += delta; } } }
    /// what the open positions cost so far (a positive number): not in the day's net
    pub fn open_cost(&self) -> u64 { (-self.open.values().map(|o| o.0 + o.2).sum::<i64>()).max(0) as u64 }
    pub fn open_n(&self) -> usize { self.open.len() }
    pub fn is_open(&self, id: u64) -> bool { self.open.contains_key(&id) }
}

/// the budgets (each a hot key)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Budgets {
    /// fills of the run (probe and live together)
    pub max_fills: u64,
    /// the wallet-delta loss of the UTC day (lamports)
    pub loss_cap_day: u64,
    /// the fees of landed failed transactions of the UTC day (lamports)
    pub fee_cap_day: u64,
    /// the probe mode's own cap on those fees over the run (lamports)
    pub probe_fee_cap: u64,
    /// failed sells of one position
    pub sell_fail_max: u32,
}
impl Budgets {
    pub const V1: Budgets = Budgets { max_fills: 300, loss_cap_day: 500_000_000, fee_cap_day: 300_000_000, probe_fee_cap: 300_000_000, sell_fail_max: 3 };
}

/// THE BUDGET reached now, if any (pure). `probe`: the mode is probe (its own fee cap on `probe_fees`); `fills`: the run's fills;
/// `sell_failed`: the most failed sells any one position has
pub fn budget_hit(b: &Budgets, probe: bool, fills: u64, led: &Ledger, probe_fees: u64, sell_failed: u32) -> Option<(&'static str, String)> {
    if fills >= b.max_fills { return Some(("max_fills", format!("{fills} fills >= {}", b.max_fills))); }
    let net = led.cur.net();
    if -net >= b.loss_cap_day as i64 {
        return Some(("loss_cap_day", format!("wallet deltas of the UTC day {:+.6} SOL (buys {:+.6}, sells {:+.6}, closes {:+.6}, failed tries {:+.6}, failed sells {:+.6}) <= -{:.6}",
            net as f64 / 1e9, led.cur.buys as f64 / 1e9, led.cur.sells as f64 / 1e9, led.cur.closes as f64 / 1e9, led.cur.failed_tries as f64 / 1e9, led.cur.failed_sells as f64 / 1e9, b.loss_cap_day as f64 / 1e9)));
    }
    if led.cur.failed_fees() >= b.fee_cap_day { return Some(("fee_cap_day", format!("failed-transaction fees of the UTC day {:.6} SOL >= {:.6}", led.cur.failed_fees() as f64 / 1e9, b.fee_cap_day as f64 / 1e9))); }
    if probe && probe_fees >= b.probe_fee_cap { return Some(("probe_fee_cap", format!("probe fees {:.6} SOL >= {:.6}", probe_fees as f64 / 1e9, b.probe_fee_cap as f64 / 1e9))); }
    if sell_failed >= b.sell_fail_max.max(1) { return Some(("sell_failed", format!("{sell_failed} failed sells on one position >= {}", b.sell_fail_max))); }
    None
}

// ---------------------------------------------------------------------------------------------------------------- landing

/// where a transaction of ours landed against the agent sell it reacted to: (same slot, tx between them; None when not the same slot)
pub fn landing(agent: (u64, u32), ours: (u64, u32)) -> (bool, Option<i64>) {
    if ours.0 != agent.0 { return (false, None); }
    (true, Some(ours.1 as i64 - agent.1 as i64 - 1))
}
/// the landing histogram's bucket (HIST_NAMES)
pub fn hist_bucket(same_slot: bool, behind: Option<i64>) -> usize {
    match (same_slot, behind) { (true, Some(b)) => HIST_EDGES.iter().position(|e| b <= *e).unwrap_or(5), _ => 6 }
}
/// the median of `v` (0 when empty)
pub fn median(v: &mut [i64]) -> i64 { if v.is_empty() { return 0; } v.sort_unstable(); v[v.len() / 2] }

#[cfg(test)]
mod tests {
    use super::*;
    fn m(n: u8) -> Pk { [n; 32] }
    const AG: u64 = 1_000;

    /// a hand-made Mayhem token: a book the rule accepts (2 buys by others, 20 agent trades, seen 900 slots)
    struct Sim { c: Core, mint: Pk }
    impl Sim {
        fn new(v: f64, r: f64) -> Sim {
            let mut c = Core::new(Params::V1);
            c.preload(m(1), Book::new(Res { v, k: 9e14, r }, true, 100, AG - 1, 20, AG - 3));
            Sim { c, mint: m(1) }
        }
        fn res(&self) -> Res { self.c.books[&self.mint].res }
        fn other(&mut self, slot: u64, idx: u32, buy: bool, amt: f64, ours: bool) -> TradeOut {
            let pre = self.res();
            let (post, x) = if buy { pre.after_buy(amt) } else { pre.after_sell(amt) };
            let (sol, tok) = if buy { (amt, x) } else { (x, amt) };
            self.c.trade(&Tr { slot, idx, mint: self.mint, agent: false, ours, buy, sol: sol as u64, tok: tok as u64, vsol: post.v as u64, vtok: post.k as u64, rsol: Some(post.r as u64), fr: 0.0125 })
        }
        fn agent(&mut self, slot: u64, idx: u32, buy: bool, b: u16) -> TradeOut {
            let (post, sol, tok, _) = m1::predict(&self.res(), buy, b).unwrap();
            self.c.trade(&Tr { slot, idx, mint: self.mint, agent: true, ours: false, buy, sol: sol as u64, tok: tok as u64, vsol: post.v as u64, vtok: post.k as u64, rsol: Some(post.r as u64), fr: 0.0125 })
        }
        /// two buys by others in slot `slot` (the activity filter's minimum)
        fn busy(&mut self, slot: u64) { self.other(slot, 1, true, 2e6, false); self.other(slot, 2, true, 2e6, false); }
    }

    #[test]
    fn mh2_bands_and_sizes() {
        let p = Params::V1;
        assert_eq!((p.band(0.2499e9), p.band(0.25e9), p.band(0.6999e9), p.band(0.7e9), p.band(1.5999e9), p.band(1.6e9), p.band(2.3999e9), p.band(2.4e9)), (None, Some(0), Some(0), Some(1), Some(1), Some(2), Some(2), None));
        assert_eq!(p.size, [20_000_000, 57_000_000, 100_000_000]);
        assert_eq!((p.drop, p.limit, p.act_min, p.act_slots, p.reserve_min, p.min_age, p.min_agn, p.exit_slots, p.tp), (0.40, 0.60, 2, 20, 0.30, 60, 10, 23, 1.0));
    }

    #[test]
    fn mh2_trigger_and_filters() {
        // a 1.2 SOL pool (R / V = 0.9): b = 6000 predicts a drop of ~53%: the trigger, the middle band
        let mut s = Sim::new(1.2e9, 1.08e9);
        s.busy(AG);
        let bk = s.c.books[&s.mint].clone();
        let d = decide(&bk, AG + 1, 6000, &Params::V1, None);
        assert!(d.trigger && d.pass && d.why.is_empty(), "{d:?}");
        // the drop is measured from the slot-start price: 1 - p_pred / p0, here the price after the two small buys
        let (post, ..) = m1::predict(&bk.res, false, 6000).unwrap();
        assert!((d.f.drop - (1.0 - post.price() / bk.res.price())).abs() < 1e-12 && d.f.drop > 0.58 && d.f.drop < 0.61, "{}", d.f.drop);
        // virtual SOL after the predicted sell ~0.76: the middle band, 0.057 SOL
        assert!((d.f.v1 - post.v).abs() < 1.0 && d.f.v1 > 0.74e9 && d.f.v1 < 0.78e9 && d.f.band == 2 && d.f.size == 57_000_000, "{:?}", d.f);
        assert_eq!((d.f.act, d.f.agn, d.f.age), (2, 20, AG + 1 - 100));
        // the limit: 0.60 x the slot-start price on the slot-start curve
        let (mo, lim, _) = pl::limit_min_out(bk.res.v as u64, bk.res.k as u64, 57_000_000, 0.0125, 0.40).unwrap();
        assert_eq!(d.f.min_out, mo);
        assert!((d.f.limit_p / 1e9 / (0.60 * bk.res.price()) - 1.0).abs() < 1e-9 && (lim / (0.60 * bk.res.price()) - 1.0).abs() < 1e-9);
        // b = 8000: a 20% sell of the real SOL -> under the drop: no trigger
        let d = decide(&bk, AG + 1, 8000, &Params::V1, None);
        assert_eq!((d.trigger, d.pass, d.why), (false, false, "drop"));
        // the b cap (off by default)
        let d = decide(&bk, AG + 1, 6000, &Params { b_max: 5000, ..Params::V1 }, None);
        assert_eq!((d.trigger, d.why), (false, "b_over"));
        // activity: one buy by others only
        let mut bk1 = bk.clone(); bk1.act = vec![(AG, 1)];
        assert_eq!(decide(&bk1, AG + 1, 6000, &Params::V1, None).why, "activity");
        // ... and buys older than 20 slots do not count (slots X-20 .. X)
        let d = decide(&bk, AG + 21, 6000, &Params::V1, None);
        assert_eq!((d.trigger, d.why, d.f.act), (true, "activity", 0));
        assert!(decide(&bk, AG + 20, 6000, &Params::V1, None).pass);
        // young token / too few agent trades
        let mut y = bk.clone(); y.first_slot = AG - 30;
        assert_eq!(decide(&y, AG + 1, 6000, &Params::V1, None).why, "young");
        let mut a = bk.clone(); a.agn = 9;
        assert_eq!(decide(&a, AG + 1, 6000, &Params::V1, None).why, "few_agent_trades");
        // the pool band: virtual SOL after the predicted sell outside 0.25 .. 2.4
        let deep = Book { res: Res { v: 9e9, k: 9e14, r: 8.1e9 }, ..bk.clone() };
        let d = decide(&deep, AG + 1, 6000, &Params::V1, None);
        assert_eq!((d.trigger, d.pass, d.why, d.f.band), (true, false, "band", 0));
        let thin = Book { res: Res { v: 0.3e9, k: 9e14, r: 0.27e9 }, ..bk.clone() };
        assert_eq!(decide(&thin, AG + 1, 6000, &Params::V1, None).why, "band");
        // the bands' sizes: 0.02 / 0.057 / 0.10 SOL by the pool after the sell
        for (v, band, size) in [(0.9e9, 1u8, 20_000_000u64), (2.0e9, 2, 57_000_000), (3.0e9, 3, 100_000_000)] {
            let b = Book { res: Res { v, k: 9e14, r: 0.9 * v }, ..bk.clone() };
            let d = decide(&b, AG + 1, 6000, &Params::V1, None);
            assert!(d.pass && d.f.band == band && d.f.size == size, "{v} {:?}", d);
        }
        // the probe size replaces the band's
        assert_eq!(decide(&bk, AG + 1, 6000, &Params::V1, Some(5_000_000)).f.size, 5_000_000);
        // no real SOL known: no prediction, no trigger
        let u = Book { r_known: false, ..bk.clone() };
        assert_eq!(decide(&u, AG + 1, 6000, &Params::V1, None).why, "r_unknown");
        // a sell seen for a slot older than the book's newest trade
        assert_eq!(decide(&bk, AG - 1, 6000, &Params::V1, None).why, "stale_slot");
    }

    #[test]
    fn mh2_reserve_guard_on_the_trigger() {
        // real / virtual token reserve after the predicted sell under 0.30: a trigger, not a buy
        // (a pool with little real SOL: the sell adds few tokens, so the ratio stays low: 0.20 before it, ~0.24 after)
        let k = m1::TOK_FLOOR / 0.80;
        let mut s = Sim::new(1.2e9, 0.12e9);
        s.c.books.get_mut(&m(1)).unwrap().res.k = k;
        s.busy(AG);
        let bk = s.c.books[&s.mint].clone();
        let d = decide(&bk, AG + 1, 5000, &Params::V1, None);
        assert!(d.trigger && !d.pass && d.why == "reserve" && d.f.rtv < 0.30 && d.f.rtv > 0.20, "{d:?}");
        // the hot key at 0 = the guard off
        assert!(decide(&bk, AG + 1, 5000, &Params { reserve_min: 0.0, ..Params::V1 }, None).pass);
        // a complete curve is never traded
        let c = Book { complete: true, ..bk.clone() };
        assert_eq!(decide(&c, AG + 1, 5000, &Params::V1, None).why, "complete");
    }

    #[test]
    fn mh2_slot_start_and_new_low() {
        let mut s = Sim::new(1.2e9, 1.08e9);
        s.busy(AG);
        let p0 = s.res().price();
        // in the trigger's slot another wallet sells first: the slot-start price stays the price BEFORE the slot
        s.other(AG + 1, 5, false, 3e13, false);
        let bk = s.c.books[&s.mint].clone();
        assert_eq!(bk.ss_slot, AG + 1);
        assert!((bk.ss.price() / p0 - 1.0).abs() < 1e-12 && bk.slot_min < p0);
        let d = decide(&bk, AG + 1, 7000, &Params::V1, None);
        let (post, ..) = m1::predict(&bk.res, false, 7000).unwrap();
        assert!((d.f.drop - (1.0 - post.price() / p0)).abs() < 1e-12, "{}", d.f.drop);
        // a slot whose low was deeper than the sell's predicted price: not a new low (the study's dhi > dlo)
        let mut lowb = bk.clone(); lowb.slot_min = post.price() * 0.99;
        let d2 = decide(&lowb, AG + 1, 6000, &Params::V1, None);
        let (post6, ..) = m1::predict(&bk.res, false, 6000).unwrap();
        assert!(post6.price() < lowb.slot_min && d2.trigger, "a deeper sell is a new low again");
        let mut lowc = bk.clone(); lowc.slot_min = post6.price() * 0.99;
        assert_eq!(decide(&lowc, AG + 1, 6000, &Params::V1, None).why, "not_new_low");
    }

    #[test]
    fn mh2_paper_rows_fill_and_exit() {
        let mut s = Sim::new(1.2e9, 1.08e9);
        s.busy(AG);
        s.c.clock(AG + 1);
        let pn = s.c.shred(&m(1), AG + 1, 6000, None).unwrap();
        assert!(pn.d.pass && pn.paper && s.c.chain_open(&m(1), AG + 1));
        // a second sell of the slot cannot open another paper position
        let out = s.agent(AG + 1, 100, false, 6000);
        assert_eq!(out.trig.map(|x| (x.0, x.2)), Some((pn.id, true)));
        assert_eq!(s.c.open_paper(), 1);
        // a bot 4 tx behind buys a little (rows 5.. see its pool); a big buy 40 behind lifts 60 / 110 / next over the limit
        s.other(AG + 1, 104, true, 2e7, false);
        s.other(AG + 1, 140, true, 6e8, false);
        s.c.clock(AG + 2);
        assert!(s.c.take().is_empty(), "positions open");
        // an agent buy two slots later: the take-profit for the filled rows (the pool with our tokens in it >= our entry)
        s.agent(AG + 3, 20, true, 5000);
        s.c.clock(AG + 4);
        let recs = s.c.take();
        assert_eq!(recs.len(), 1);
        let r = &recs[0];
        assert_eq!((r.id, r.x_slot, r.x_idx, r.src, r.same_n, r.size), (pn.id, AG + 1, 100, "shred", 2, 57_000_000.0));
        assert_eq!(r.rows.iter().map(|x| x.fill).collect::<Vec<_>>(), [true, true, true, false, false, false]);
        for x in &r.rows[..3] { assert!(x.exit == "tp" && x.exit_slot == AG + 3 && x.held == 2 && x.pnl > 0.0 && x.out > 0.057, "{x:?}"); }
        // a row that did not fill costs the failed copies
        for x in &r.rows[3..] { assert!((x.pnl + 109_500e-9).abs() < 1e-15 && x.exit.is_empty(), "{x:?}"); }
        // by hand, row 5: n tokens at the pool after the bot's buy; sold into the pool at the end of slot AG + 3 with our buy in it
        let j = serde_json::to_value(r).unwrap();
        assert_eq!(j["mint"], m1::b58(&m(1))); assert_eq!(j["rows"][5]["row"], -1);
        // the chain was freed at the take-profit slot: the next trigger can open a paper position again
        assert!(!s.c.chain_open(&m(1), AG + 4) && s.c.chain_open(&m(1), AG + 3));
    }

    #[test]
    fn mh2_paper_by_hand_timer_and_own_impact() {
        // nothing trades after the sell: every row fills at the same pool; the timer sells 23 slots after the fill into the SAME pool:
        // the round trip returns exactly x, less pump's two fees and the fixed cost
        let mut s = Sim::new(1.2e9, 1.08e9);
        s.busy(AG);
        s.c.clock(AG + 1);
        let pn = s.c.shred(&m(1), AG + 1, 6000, None).unwrap();
        s.agent(AG + 1, 50, false, 6000);
        s.c.clock(AG + 1 + 23);
        assert!(s.c.take().is_empty());
        s.c.clock(AG + 1 + 25);
        let r = s.c.take().pop().unwrap();
        let size = pn.d.f.size as f64;
        let x = size / 1.0125;
        for (j, w) in r.rows.iter().enumerate() {
            let fs = if ROWS[j] < 0 { AG + 2 } else { AG + 1 };
            assert!(w.fill && w.exit == "timer" && w.exit_slot == fs + 23 && w.held == 23, "{w:?}");
            let want = (x * (1.0 - 0.0125) - size - 159_500.0) / 1e9;
            assert!((w.pnl - want).abs() < 1e-12, "{} {want}", w.pnl);
            assert!((w.out - x * 0.9875 / 1e9).abs() < 1e-12);
        }
        // the chain held the token for the whole timer (X + 24) and is free after it
        assert!(!s.c.chain_open(&m(1), AG + 1 + 25));
    }

    #[test]
    fn mh2_paper_reserve_exit_and_nofill_frees_the_chain() {
        let mut s = Sim::new(1.2e9, 1.08e9);
        s.busy(AG);
        s.c.clock(AG + 1);
        s.c.shred(&m(1), AG + 1, 6000, None).unwrap();
        s.agent(AG + 1, 50, false, 6000);
        // a huge buy right behind the sell: no row fills -> the record says so and the token is free at once
        s.other(AG + 1, 52, true, 3e9, false);
        s.c.clock(AG + 2);
        let r = s.c.take().pop().unwrap();
        assert!(r.rows.iter().all(|x| !x.fill && x.pnl < 0.0) && !s.c.chain_open(&m(1), AG + 2));
        // a held paper position whose pool falls under the guard is sold at the end of that slot ("reserve")
        let mut s = Sim::new(1.2e9, 1.08e9);
        s.busy(AG);
        s.c.clock(AG + 1);
        s.c.shred(&m(1), AG + 1, 6000, None).unwrap();
        s.agent(AG + 1, 50, false, 6000);
        s.c.clock(AG + 2);
        // someone buys most of the real tokens: K falls to a ratio under 0.30
        let k_now = s.res().k;
        let want_k = m1::TOK_FLOOR / 0.75;
        let sol = s.res().v * (k_now - want_k) / want_k;
        s.other(AG + 2, 9, true, sol, false);
        assert!(m1::reserve_ratio(s.res().k) < 0.30);
        s.c.clock(AG + 3);
        let r = s.c.take().pop().unwrap();
        assert!(r.rows.iter().all(|x| x.fill && x.exit == "reserve" && x.exit_slot == AG + 2), "{:?}", r.rows);
    }

    #[test]
    fn mh2_exec_only_and_pending() {
        let mut s = Sim::new(1.2e9, 1.08e9);
        s.busy(AG);
        s.c.clock(AG + 1);
        // an agent sell that executes without having been seen before: a trigger for the record, never a paper position
        let (_, sol, _, _) = m1::predict(&s.res(), false, 6000).unwrap();
        let pn = s.c.exec_only(&m(1), AG + 1, sol as u64, None).unwrap();
        assert!(pn.d.pass && !pn.paper && (pn.d.f.b as i32 - 6000).abs() <= 1);
        let out = s.agent(AG + 1, 9, false, 6000);
        assert!(out.trig.is_none() && s.c.open_paper() == 0 && s.c.n_exec_only == 1);
        // a pending trigger whose sell never executes in its slot is not matched by a later slot's sell
        s.busy(AG + 2);
        s.c.clock(AG + 3);
        let pn = s.c.shred(&m(1), AG + 3, 5000, None);
        assert!(pn.is_some());
        let out = s.agent(AG + 4, 3, false, 5000);
        assert!(out.trig.is_none());
        // exec_only says nothing while a pending trigger of that slot exists
        s.busy(AG + 5);
        s.c.clock(AG + 6);
        if s.c.shred(&m(1), AG + 6, 4000, None).is_some() { assert!(s.c.exec_only(&m(1), AG + 6, 1, None).is_none()); }
    }

    #[test]
    fn mh2_book_from_the_first_agent_trade_and_rsol() {
        let mut c = Core::new(Params::V1);
        // a non-agent trade of an unknown token opens nothing
        let t = Tr { slot: 10, idx: 1, mint: m(9), agent: false, ours: false, buy: true, sol: 1_000_000, tok: 1, vsol: 2_000_000_000, vtok: 900_000_000_000_000, rsol: Some(1_500_000_000), fr: 0.0 };
        assert!(!c.trade(&t).known && c.books.is_empty());
        // the agent's trade does; the real SOL comes from the event, the slot start is the pool before it
        let out = c.trade(&Tr { agent: true, ..t });
        let b = &c.books[&m(9)];
        assert!(out.known && b.r_known && b.res.r == 1.5e9 && b.agn == 1 && b.first_slot == 10 && b.ss_slot == 10 && (b.ss.v - 1.999e9).abs() < 1.0);
        // without the event's reserve the book keeps R by the trades' SOL
        c.trade(&Tr { slot: 11, idx: 1, agent: false, buy: false, sol: 500_000_000, tok: 5, vsol: 1_500_000_000, vtok: 900_000_000_000_005, rsol: None, ..t });
        assert_eq!(c.books[&m(9)].res.r, 1.0e9);
        // our own buy is never activity; another wallet's is
        c.trade(&Tr { slot: 12, idx: 1, ours: true, rsol: None, ..t });
        assert_eq!(c.books[&m(9)].activity(12, 20), 0);
        c.trade(&Tr { slot: 12, idx: 2, rsol: None, ..t });
        assert_eq!(c.books[&m(9)].activity(12, 20), 1);
        // a trade that leaves the curve at the floor completes it
        let out = c.trade(&Tr { slot: 13, idx: 1, agent: true, vtok: m1::TOK_FLOOR as u64, rsol: None, ..t });
        assert!(out.completed && c.books[&m(9)].complete);
        // the preload
        let text = format!(r#"{{"mh1_books":1,"slot":77,"books":{{"{}":[10,70,33,69,2000000000,900000000000000,1000000000]}}}}"#, m1::b58(&m(5)));
        assert_eq!(preload_json(&mut c, &text), Ok((1, 77)));
        assert_eq!((c.books[&m(5)].agn, c.books[&m(5)].first_slot, c.books[&m(5)].res.r), (33, 10, 1e9));
        assert!(preload_json(&mut c, "{}").is_err());
    }

    #[test]
    fn mh2_exit_rules() {
        let p = Params::V1;
        let pos = Pos { trig_slot: 500, fill_slot: 500, fill_idx: 80, tokens: 1_000_000_000_000, sol_in: 20_000_000 };
        let pe = pos.pe();
        let k = 9e14;
        // an agent buy in a later slot that leaves the price at or above our entry: sell
        assert_eq!(exit_on_trade(&pos, &p, 502, 3, true, pe * k * 1.0001, k), Some("tp"));
        // ... just under the entry: hold
        assert_eq!(exit_on_trade(&pos, &p, 502, 3, true, pe * k * 0.9999, k), None);
        // ... by another wallet, or in the trigger's own slot: hold
        assert_eq!(exit_on_trade(&pos, &p, 502, 3, false, pe * k * 2.0, k), None);
        assert_eq!(exit_on_trade(&pos, &p, 500, 90, true, pe * k * 2.0, k), None);
        // a next-slot fill: an agent buy of that slot BEFORE our fill does not count, one after it does
        let late = Pos { fill_slot: 501, fill_idx: 40, ..pos };
        assert_eq!(exit_on_trade(&late, &p, 501, 39, true, pe * k * 2.0, k), None);
        assert_eq!(exit_on_trade(&late, &p, 501, 41, true, pe * k * 2.0, k), Some("tp"));
        // the reserve guard: any trade that leaves the ratio under 0.30 sells at once; a complete curve is "graduated"
        let k_low = m1::TOK_FLOOR / 0.75;
        assert_eq!(exit_on_trade(&pos, &p, 500, 81, false, 1e9, k_low), Some("reserve"));
        assert_eq!(exit_on_trade(&pos, &Params { reserve_min: 0.0, ..p }, 500, 81, false, 1e9, k_low), None);
        assert_eq!(exit_on_trade(&pos, &p, 501, 1, true, 1e9, m1::TOK_FLOOR), Some("graduated"));
        // the timer: 23 slots after the fill
        assert!(!exit_on_clock(&pos, &p, 522) && exit_on_clock(&pos, &p, 523));
        assert!(!exit_on_clock(&late, &p, 523) && exit_on_clock(&late, &p, 524));
        // a higher target is a hot key
        assert_eq!(exit_on_trade(&pos, &Params { tp: 1.3, ..p }, 502, 3, true, pe * k * 1.2, k), None);
    }

    /// a sale worth more than the pool's real SOL: only the part that fits (the numbers of the simulated case, SIM.md: token 5M7M8uSZ)
    #[test]
    fn mh2_sellable_part_at_the_real_sol() {
        // the simulated pool: virtual SOL 1.7515..., the holder's 5,967,137,442,028 tokens worth 10,452,911 lamports, real SOL 6,830,816
        let (r, n) = (6_830_816.0f64, 5_967_137_442_028u64);
        // a pool that prices n at 10,452,911: V / (K + n) = 10,452,911 / n
        let k = 1.0e15f64;
        let v = 10_452_911.0 * (k + n as f64) / n as f64;
        assert!((n as f64 * v / (k + n as f64) - 10_452_911.0).abs() < 1.0);
        let part = sellable(n, v, k, Some(r), 150_000.0);
        assert!(part > 0 && part < n, "a part only: {part}");
        let out = part as f64 * v / (k + part as f64);
        assert!(out <= r && out >= r * 0.96, "the part's SOL {out} is just under the real SOL {r}");
        // the whole sale fits: all of it; exactly at the real SOL: all of it
        assert_eq!(sellable(n, v, k, Some(10_452_911.5), 150_000.0), n);
        assert_eq!(sellable(n, v, k, Some(20_000_000.0), 150_000.0), n);
        // the pool's real SOL is not known: as before (all of it)
        assert_eq!(sellable(n, v, k, None, 150_000.0), n);
        assert_eq!(sellable(n, 0.0, k, Some(r), 150_000.0), n);
        // what fits is dust: nothing is sold
        assert_eq!(sellable(n, v, k, Some(100_000.0), 150_000.0), 0);
        assert_eq!(sellable(n, v, k, Some(0.0), 150_000.0), 0);
        // a real SOL reserve at / above the virtual one cannot be (unknown pool): all
        assert_eq!(sellable(n, 1_000.0, k, Some(2_000.0), 0.0), n);
    }

    #[test]
    fn mh2_caps() {
        // 12 positions, 1 per token, 6 fires per second
        let mut b = Bucket::new(6);
        let t0 = 1_000_000_000u64;
        assert_eq!(cap_check(0, true, 12, &mut b, t0), Err("open_position"));
        assert_eq!(cap_check(12, false, 12, &mut b, t0), Err("cap_positions"));
        assert_eq!(cap_check(11, false, 12, &mut b, t0), Ok(()));
        // six fires at once, the seventh waits for its token (1/6 s)
        for _ in 0..6 { assert!(b.take(t0)); }
        assert_eq!(cap_check(0, false, 12, &mut b, t0), Err("cap_fps"));
        assert!(!b.take(t0 + 100_000_000) && b.take(t0 + 170_000_000));
        // a second later the bucket is full again, never above its burst
        for _ in 0..6 { assert!(b.take(t0 + 2_000_000_000)); }
        assert!(!b.take(t0 + 2_000_000_000));
    }

    #[test]
    fn mh2_ledger_and_budgets_from_wallet_deltas() {
        let b = Budgets::V1;
        // what is booked before the first roll (the engine's first tick) stays in that day
        let mut l0 = Ledger::default();
        l0.failed_try(36_500);
        assert!(l0.roll(20_000 * 86_400 + 5).is_none());
        assert_eq!((l0.cur.day, l0.cur.failed_tries), (20_000, -36_500));
        let mut l = Ledger::default();
        assert!(l.roll(20_000 * 86_400 + 5).is_none());
        // a fill: the buy's delta waits in `open` (not a loss yet)
        l.fire(); l.open(1, -22_400_000, false);
        assert_eq!((l.cur.net(), l.open_cost(), l.open_n(), l.cur.fills), (0, 22_400_000, 1, 1));
        l.buy_exact(1, -22_380_000);
        l.sell(1, 23_500_000);
        // sold with the account closed in the sell tx: settled at its wallet deltas
        assert_eq!(l.settle(1, 0, false), Some((1_120_000, true)));
        assert_eq!((l.cur.net(), l.cur.buys, l.cur.sells, l.open_n()), (1_120_000, -22_380_000, 23_500_000, 0));
        // failed copies and failed sells count at once
        l.failed_try(36_500); l.failed_try(36_500); l.failed_sell(50_000);
        assert_eq!((l.cur.failed_fees(), l.cur.net()), (123_000, 1_120_000 - 123_000));
        assert!(budget_hit(&b, false, 1, &l, 0, 0).is_none());
        // an abandoned (graduated) position: its whole buy is the loss; a late close brings the rent back
        l.open(2, -102_100_000, true);
        assert_eq!(l.settle(2, 0, true), Some((-102_100_000, true)));
        l.late(2_039_280, true);
        assert_eq!((l.cur.abandoned, l.cur.closes), (1, 2_039_280));
        // THE LOSS CAP: the UTC day's wallet deltas (not an estimate): -0.5 SOL trips it
        let mut l2 = l.clone();
        l2.open(3, -410_000_000, true); l2.settle(3, 0, true);
        let hit = budget_hit(&b, false, 3, &l2, 0, 0).unwrap();
        assert!(hit.0 == "loss_cap_day" && hit.1.contains("wallet deltas"), "{hit:?}");
        // an OPEN position is not in the day's loss
        let mut l3 = l.clone();
        l3.open(4, -400_000_000, true);
        assert!(budget_hit(&b, false, 3, &l3, 0, 0).is_none());
        // the failed-fee budget of the day
        let mut l4 = Ledger::default(); l4.roll(20_000 * 86_400);
        for _ in 0..8_220 { l4.failed_try(36_500); }
        assert_eq!(budget_hit(&b, false, 0, &l4, 0, 0).map(|x| x.0), Some("fee_cap_day"));
        // max fills; the probe mode's own fee cap; three failed sells on one position
        assert_eq!(budget_hit(&b, false, 300, &Ledger::default(), 0, 0).map(|x| x.0), Some("max_fills"));
        assert_eq!(budget_hit(&b, true, 0, &Ledger::default(), 300_000_000, 0).map(|x| x.0), Some("probe_fee_cap"));
        assert!(budget_hit(&b, false, 0, &Ledger::default(), 300_000_000, 0).is_none());
        assert_eq!(budget_hit(&b, false, 0, &Ledger::default(), 0, 3).map(|x| x.0), Some("sell_failed"));
        assert!(budget_hit(&b, false, 0, &Ledger::default(), 0, 2).is_none());
        // a new UTC day starts from zero (the run's totals stay)
        let old = l.roll(20_001 * 86_400).unwrap();
        assert_eq!((old.day, l.cur.day, l.cur.net(), l.total.buys), (20_000, 20_001, 0, -22_380_000 - 102_100_000));
    }

    #[test]
    fn mh2_landing_histogram() {
        assert_eq!(landing((10, 100), (10, 101)), (true, Some(0)));
        assert_eq!(landing((10, 100), (10, 131)), (true, Some(30)));
        assert_eq!(landing((10, 100), (11, 3)), (false, None));
        assert_eq!([0, 5, 6, 10, 30, 31, 60, 110, 111].map(|b| hist_bucket(true, Some(b))), [0, 0, 1, 1, 2, 3, 3, 4, 5]);
        assert_eq!(hist_bucket(false, None), 6);
        assert_eq!(median(&mut [9, 1, 5]), 5);
        assert_eq!(HIST_NAMES.len(), NH);
    }
}
