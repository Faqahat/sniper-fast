//! dip52 S-ARM (the frozen presend10 arm rule "A2-d12-s2-th30-W20"), the STANDALONE scorer. Nothing here is wired into the engine:
//! no `mod` line in pslive.rs names this file; it is compiled and tested through `src/bin/sarm_parity.rs`
//! (`cargo test --release --bin sarm_parity`). The integration plan is ops/strategies/sarm52/INTEGRATION.md.
//!
//! The rule (presend10/FROZEN.json, presend10_validate/core_arm.py, sniper-sarm-shadow/sarm_follow.py), at every slot start, per token:
//!   candidate  = a >= 3% single-trade price dump within the last 20 slots, curve reserve in (29, 117) SOL, a holder >= 3% of supply
//!                (on-curve net buys); the SCORED holder is the largest one; never one of the 16 frozen "mega" wallets
//!   score      = the frozen gradient-boosted model on 40 inputs (31 tape features of the token + top holder, the PKT hour,
//!                8 ledger priors of the holder / token / creator) = predicted mSOL per fill at 0.8 SOL
//!   armed slot = candidate AND score >= theta (th30 = 30.0)
//!   window     = consecutive armed slots; limit fixed at the window's first slot: price <= 0.88 x the slot-start price; a SELL
//!                that takes the price to the limit ends it (would-fill) and starts a 20-slot cooldown on the token
//!
//!   * `Model`    the exported trees (data/sarm52/sarm_a2s2.bin, embedded; sha256 pinned) and their walk: bit-exact vs sklearn
//!   * `Book`     one token's state from its trades in chain order: every wallet's net balance / first buy / buy count / buy SOL,
//!                the last 100 slots of trades, the last dump; `candidate`, `slot_feats` (the 31 tape features, the Python
//!                kernel `feats_slot` line by line), the dump events and their paper outcome for the ledger
//!   * `Ledger`   the causal priors (`prior_query`): mean outcome / log1p(count) / mean follow-up of the past dump events of a key
//!                (seller, token, creator) up to 10 slots before the query
//!   * `Env`      what the integrator supplies: wallet lists, the mint's failed fleet tries, the three ledgers, the clock
//!   * `Win52`    the window state machine of the shadow's `windows_k` (arm, stay armed, would-fill, cooldown)
//! Clock: the study's slot clock is 214 ms and a trade's time is slot x 214 + (index + 0.5) / (max pump index of the slot + 1) x 214.
//! Only three inputs see the position inside the slot (lastgap_s, dump_gap_s, and the 3-slot follow-up window); every count
//! window is whole slots. MEASURED on 2.81M candidate rows: with every trade at mid-slot the th30 decision agrees on 99.56%.
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::hash::Hash;

/// the study's slot length (ms) — NOT the engine's 212 (`arbx::presend::SMS`); the frozen features were built on 214
pub const SMS: f64 = 214.0;
/// pump's constant product (virtual SOL lamports x virtual raw tokens) of the standard curve
pub const KK: f64 = 30e9 * 1.073e15;
/// the replay's fixed cost of a round trip (lamports): 10,500 + 200,000 + 1,805,001 + 5,020
pub const C0: f64 = 2_020_521.0;
/// the replay's exit lag (ms)
pub const LAG_MS: f64 = 70.0;
/// model inputs
pub const NF: usize = 40;
/// tape features of `Book::slot_feats`
pub const NSLOT: usize = 31;
/// a holder counts from 3% of the 1e15 supply (raw units)
pub const HOLD_MIN: f64 = 3e13;
/// the dump gate: a >= 3% dump within this many slots
pub const GAP_W: i64 = 20;
/// reserve bounds (SOL), exclusive
pub const V_LO: f64 = 29.0;
pub const V_HI: f64 = 117.0;
/// the frozen threshold (mSOL per fill at 0.8 SOL)
pub const THETA: f64 = 30.0;
/// the limit: price <= (1 - 0.12) x the arm slot's start price
pub const LIMIT_DROP: f64 = 0.12;
/// per-token cooldown after a would-fill (slots)
pub const COOLDOWN: i64 = 20;
/// the ledger's causal lag (slots)
pub const LEDGER_LAG: i64 = 10;

/// model input order (FROZEN.json primary.features = final_models.pkl 'G4')
pub const FEATURES: [&str; NF] = ["V_pre", "age", "bal_pct_s", "sfirst_age_s", "shold_s", "is_creator", "sn_buys_s", "n20_s", "sells20_s", "n100_s", "sells100_s",
    "buyers100_s", "bots100_s", "fleet100_s", "ndump_prior_s", "lastgap_s", "ppre_vs_hi_s", "dsell20_s", "hour", "sel_ev", "sel_n", "tok_ev", "tok_n", "fl_fail2", "fl_fail8",
    "fl_buy2_s", "n5_s", "buysol5_s", "buysol20_s", "sellsol20_s", "nonbot_b20_s", "nd12_s", "fol3_prior", "dump_gap_s", "fol3_ratio_prior", "sbuysol_s", "cre_ev", "cre_n",
    "selfol_ev", "crefol_ev"];
/// `slot_feats` order (core_arm.SLOT_NAMES)
pub const SLOT_NAMES: [&str; NSLOT] = ["V_pre", "bal_pct_s", "sfirst_age_s", "shold_s", "sn_buys_s", "sbuysol_s", "n20_s", "sells20_s", "buysol20_s", "sellsol20_s", "n100_s",
    "sells100_s", "buyers100_s", "bots100_s", "fleet100_s", "ndump_prior_s", "lastgap_s", "ppre_vs_hi_s", "n5_s", "buysol5_s", "fl_buy2_s", "nonbot_b20_s", "nd12_s", "fol3_prior",
    "dump_gap_s", "fol3_ratio_prior", "dsell20_s", "fl_fail2", "fl_fail8", "age", "is_creator"];
/// where each tape feature goes in the model input
pub const SLOT_TO_X: [usize; NSLOT] = [0, 2, 3, 4, 6, 35, 7, 8, 28, 29, 9, 10, 11, 12, 13, 14, 15, 16, 26, 27, 25, 30, 31, 32, 33, 34, 17, 23, 24, 1, 5];
const X_HOUR: usize = 18;
const X_SEL_EV: usize = 19;
const X_SEL_N: usize = 20;
const X_TOK_EV: usize = 21;
const X_TOK_N: usize = 22;
const X_CRE_EV: usize = 36;
const X_CRE_N: usize = 37;
const X_SELFOL: usize = 38;
const X_CREFOL: usize = 39;
/// tape feature indices the gate reads
const S_BAL: usize = 1;
const S_GAP: usize = 24;

// ---------------------------------------------------------------------------------------------------------------- the model

/// the export (ops/strategies/sarm52/export_model.py; its sha256 is checked against FROZEN.json's pickle there)
pub static MODEL_BYTES: &[u8] = include_bytes!("../../../data/sarm52/sarm_a2s2.bin");
/// sha256 of `MODEL_BYTES` (data/sarm52/sarm_a2s2.meta.json "export_sha256")
pub const MODEL_SHA256: &str = "34cf8d8f86322fe9e959cfcbadae45108e1fdcdb2b20bf5dbb68ae185a531dc4";

#[derive(Clone, Copy, Debug)]
struct Node { thr: f64, val: f64, left: u32, right: u32, feat: u16, miss_left: bool, leaf: bool }

/// sklearn HistGradientBoostingRegressor 'A2_s2': 250 trees (depth <= 5), 9,446 nodes, baseline + the sum of one leaf per tree
pub struct Model { pub baseline: f64, pub n_features: usize, nodes: Vec<Node>, roots: Vec<u32> }

impl Model {
    pub fn from_bytes(b: &[u8]) -> Result<Model, String> {
        if b.len() < 28 || &b[..8] != b"SARMHGB1" { return Err("not a SARMHGB1 file".into()); }
        let u32at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let f64at = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let (nf, nt, nn) = (u32at(8) as usize, u32at(12) as usize, u32at(16) as usize);
        let baseline = f64at(20);
        // node = <ddIIHBB (28 bytes): value, threshold, left, right, feature, missing_go_to_left, is_leaf
        let (mut o, mut nodes, mut roots) = (28usize, Vec::with_capacity(nn), Vec::with_capacity(nt));
        for _ in 0..nt {
            if o + 4 > b.len() { return Err("truncated".into()); }
            let n = u32at(o) as usize; o += 4;
            if o + n * 28 > b.len() { return Err("truncated".into()); }
            let base = nodes.len() as u32;
            roots.push(base);
            for k in 0..n {
                let p = o + k * 28;
                let (l, r) = (u32at(p + 16) as usize, u32at(p + 20) as usize);
                let leaf = b[p + 27] != 0;
                if !leaf && (l >= n || r >= n) { return Err("child out of range".into()); }
                let feat = u16::from_le_bytes(b[p + 24..p + 26].try_into().unwrap());
                if !leaf && feat as usize >= nf { return Err("feature out of range".into()); }
                nodes.push(Node { val: f64at(p), thr: f64at(p + 8), left: base + l as u32, right: base + r as u32, feat, miss_left: b[p + 26] != 0, leaf });
            }
            o += n * 28;
        }
        if o != b.len() || nodes.len() != nn { return Err(format!("size mismatch: {} of {} bytes, {} of {} nodes", o, b.len(), nodes.len(), nn)); }
        Ok(Model { baseline, n_features: nf, nodes: nodes, roots: roots })
    }
    /// the embedded frozen model
    pub fn embedded() -> Model { Model::from_bytes(MODEL_BYTES).expect("embedded S-ARM model") }
    pub fn n_trees(&self) -> usize { self.roots.len() }
    pub fn n_nodes(&self) -> usize { self.nodes.len() }
    /// the score of one row: float32 inputs (NaN = missing), exactly sklearn's predict on the float32 row
    pub fn score(&self, x: &[f32; NF]) -> f64 {
        let mut s = self.baseline;
        for &r in &self.roots {
            let mut k = r as usize;
            loop {
                let n = &self.nodes[k];
                if n.leaf { s += n.val; break; }
                let v = x[n.feat as usize] as f64;
                k = if v.is_nan() { if n.miss_left { n.left } else { n.right } } else if v <= n.thr { n.left } else { n.right } as usize;
            }
        }
        s
    }
}

// ---------------------------------------------------------------------------------------------------------------- the book

/// one executed curve trade of a token, chain order. `tau` = the study clock (ms): `tau_of`. `vtok` = virtual token reserves AFTER the
/// trade (raw); `sol` lamports; `tok` raw tokens
#[derive(Clone, Copy, Debug)]
pub struct STrade<W> { pub slot: i64, pub tau: f64, pub user: W, pub buy: bool, pub sol: f64, pub tok: f64, pub vtok: f64 }

/// the study clock of a trade: its slot, its tx index and the largest tx index of a pump trade seen in that slot
pub fn tau_of(slot: i64, idx: u32, max_idx: u32) -> f64 { slot as f64 * SMS + (idx as f64 + 0.5) / (max_idx.max(idx) as f64 + 1.0) * SMS }
/// the clock when the position inside the slot is not known (mid-slot)
pub fn tau_mid(slot: i64) -> f64 { slot as f64 * SMS + 0.5 * SMS }

#[derive(Clone, Copy, Debug)]
struct Wal { bal: f64, fbuy: i64, nbuys: u32, buysol: f64, ord: u32 }
#[derive(Clone, Copy, Debug)]
struct Row<W> { slot: i64, tau: f64, user: W, buy: bool, sol: f64, t: f64, dd: f64 }

/// a dump event's paper outcome under way (the ledger's y: a 0.8 SOL buy 12 ms after the dump, sold 5 slots + 70 ms later)
#[derive(Clone, Copy, Debug)]
struct EvTrack<W> { row: u64, slot: i64, t0: f64, seller: W, t_land: f64, t_exit: f64, fol: f64 }

/// a finished dump event for the ledgers: `y` mSOL (clipped +-300), `fol` = buy SOL in the 3 slots after it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DumpEvent<W> { pub row: u64, pub slot: i64, pub seller: W, pub y: f64, pub fol: f64 }

/// the scored holder of a candidate slot
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cand<W> { pub top: W, pub bal: f64, pub n_holders: u32, pub v_pre: f64, pub t_pre: f64, pub last_dump_slot: i64 }

/// one token's state (trades applied in chain order)
pub struct Book<W: Copy + Eq + Hash> {
    pub first_slot: i64,
    pub creator: Option<W>,
    pub rows: u64,
    last_t: f64,
    last_dump_slot: i64,
    wal: FxHashMap<W, Wal>,
    ring: VecDeque<Row<W>>,
    pend: Vec<EvTrack<W>>,
}

impl<W: Copy + Eq + Hash> Book<W> {
    /// `creator`: the create event's creator (the study: the first trade's wallet when that trade is a buy)
    pub fn new(creator: Option<W>) -> Book<W> {
        Book { first_slot: -1, creator, rows: 0, last_t: 0.0, last_dump_slot: i64::MIN / 2, wal: FxHashMap::default(), ring: VecDeque::new(), pend: Vec::new() }
    }
    pub fn wallets(&self) -> usize { self.wal.len() }
    pub fn ring_len(&self) -> usize { self.ring.len() }
    /// virtual token reserves after the newest trade (0: none yet)
    pub fn last_vtok(&self) -> f64 { self.last_t }
    pub fn balance(&self, w: &W) -> f64 { self.wal.get(w).map_or(0.0, |x| x.bal) }

    /// one trade; `out` takes the dump events whose outcome this trade completed
    pub fn push(&mut self, t: &STrade<W>, out: &mut Vec<DumpEvent<W>>) {
        if self.rows == 0 { self.first_slot = t.slot; }
        // outcomes under way: this trade is a later row of the token
        if !self.pend.is_empty() {
            let mut k = 0;
            while k < self.pend.len() {
                let e = &mut self.pend[k];
                let (tl, te) = (e.t0 + 12.0, e.t0 + 12.0 + 5.0 * SMS + LAG_MS);
                if t.tau > te { let e = self.pend.swap_remove(k); out.push(finish(&e)); continue; }
                if t.tau <= tl { e.t_land = t.vtok; }
                e.t_exit = t.vtok;
                if t.buy && t.tau <= e.t0 + 3.0 * SMS { e.fol += t.sol; }
                k += 1;
            }
        }
        let n = self.wal.len() as u32;
        let w = self.wal.entry(t.user).or_insert(Wal { bal: 0.0, fbuy: -1, nbuys: 0, buysol: 0.0, ord: n });
        if t.buy {
            w.bal += t.tok; w.buysol += t.sol; w.nbuys += 1;
            if w.fbuy < 0 { w.fbuy = t.slot; }
        } else { w.bal -= t.tok; }
        let dd = if self.rows > 0 { 1.0 - (self.last_t / t.vtok) * (self.last_t / t.vtok) } else { f64::NAN };
        if !t.buy && dd >= 0.03 {
            self.last_dump_slot = t.slot;
            let v = KK / t.vtok / 1e9;
            if v < 110.0 && v > 29.0 { self.pend.push(EvTrack { row: self.rows, slot: t.slot, t0: t.tau, seller: t.user, t_land: t.vtok, t_exit: t.vtok, fol: 0.0 }); }
        }
        self.ring.push_back(Row { slot: t.slot, tau: t.tau, user: t.user, buy: t.buy, sol: t.sol, t: t.vtok, dd });
        while self.ring.front().is_some_and(|f| f.slot + 101 < t.slot) { self.ring.pop_front(); }
        self.last_t = t.vtok;
        self.rows += 1;
    }

    /// the dump events old enough at `slot_now` (their exit time has passed on the slot clock) even when no later trade came
    pub fn drain_events(&mut self, slot_now: i64, out: &mut Vec<DumpEvent<W>>) {
        let mut k = 0;
        while k < self.pend.len() {
            if (slot_now as f64) * SMS > self.pend[k].t0 + 12.0 + 5.0 * SMS + LAG_MS { let e = self.pend.swap_remove(k); out.push(finish(&e)); } else { k += 1; }
        }
    }
    /// every event under way, finished on the tape so far (the end of a replay)
    pub fn flush_events(&mut self, out: &mut Vec<DumpEvent<W>>) { for e in self.pend.drain(..) { out.push(finish(&e)); } }

    /// the slot-start candidate test of `arm_slots` (state = every trade of slots < s0): a dump within GAP_W slots, the reserve in
    /// (29, 117) SOL, the largest holder >= 3% (ties: the wallet that traded first). The caller drops a mega top holder
    pub fn candidate(&self, s0: i64) -> Option<Cand<W>> {
        if self.rows == 0 || self.last_dump_slot >= s0 || s0 > self.last_dump_slot + GAP_W { return None; }
        let v_pre = KK / self.last_t / 1e9;
        if !(v_pre > V_LO && v_pre < V_HI) { return None; }
        let (mut best, mut bo, mut top, mut nh) = (-1.0f64, u32::MAX, None, 0u32);
        for (k, w) in &self.wal {
            if w.bal >= HOLD_MIN {
                nh += 1;
                if w.bal > best || (w.bal == best && w.ord < bo) { best = w.bal; bo = w.ord; top = Some(*k); }
            }
        }
        top.map(|top| Cand { top, bal: best, n_holders: nh, v_pre, t_pre: self.last_t, last_dump_slot: self.last_dump_slot })
    }

    /// the 31 tape features at the start of slot `s0` for holder `u` (core_arm.feats_slot; order SLOT_NAMES; NaN = missing).
    /// `fails(lo, hi)` = the mint's failed fleet tries in slots lo..=hi
    pub fn slot_feats<E: Env<W>>(&self, s0: i64, u: &W, env: &E) -> [f64; NSLOT] {
        let mut o = [f64::NAN; NSLOT];
        let ts = s0 as f64 * SMS;
        o[29] = (s0 - self.first_slot) as f64;
        o[30] = if self.creator.as_ref() == Some(u) { 1.0 } else { 0.0 };
        let w = self.wal.get(u).copied().unwrap_or(Wal { bal: 0.0, fbuy: -1, nbuys: 0, buysol: 0.0, ord: 0 });
        let have = self.rows > 0;
        if have { o[0] = KK / self.last_t / 1e9; }
        o[1] = w.bal / 1e13;
        if w.fbuy >= 0 { o[2] = (w.fbuy - self.first_slot) as f64; o[3] = (s0 - w.fbuy) as f64; }
        o[4] = w.nbuys as f64;
        o[5] = w.buysol / 1e9;
        let (mut c20, mut sl20, mut bs20, mut ss20, mut c100, mut nsell100) = (0u32, 0u32, 0.0f64, 0.0f64, 0u32, 0u32);
        let (mut pmax, mut ndump, mut nd12, mut lastgap, mut ld) = (0.0f64, 0u32, 0u32, 9999.0f64, usize::MAX);
        let (mut c5, mut bs5, mut fl_buy2, mut nonbot_b20) = (0u32, 0.0f64, 0u32, 0u32);
        let (mut nb_all, mut nb_b, mut nb_f) = (0u32, 0u32, 0u32);
        let mut buyers: FxHashSet<W> = FxHashSet::default();
        let mut sellers: FxHashSet<W> = FxHashSet::default();
        // the newest row of a slot < s0
        let mut end = self.ring.len();
        while end > 0 && self.ring[end - 1].slot >= s0 { end -= 1; }
        let mut q = end;
        while q > 0 {
            let r = &self.ring[q - 1];
            if !(r.tau > ts - 100.0 * SMS) { break; }
            let age = (ts - r.tau) / SMS;
            if lastgap == 9999.0 { lastgap = age; }
            if age <= 20.0 {
                c20 += 1;
                if r.buy { bs20 += r.sol; if !env.is_bot(&r.user) { nonbot_b20 += 1; } } else { ss20 += r.sol; sl20 += 1; }
            }
            if age <= 5.0 { c5 += 1; if r.buy { bs5 += r.sol; } }
            if age <= 2.0 && r.buy && env.is_fleet(&r.user) { fl_buy2 += 1; }
            c100 += 1;
            if !r.buy { nsell100 += 1; }
            let pp = 1.0 / (r.t * r.t);
            if pp > pmax { pmax = pp; }
            if r.buy && buyers.insert(r.user) {
                nb_all += 1;
                if env.is_bot(&r.user) { nb_b += 1; }
                if env.is_fleet(&r.user) { nb_f += 1; }
            }
            if !r.buy && r.dd >= 0.03 {
                ndump += 1;
                if ld == usize::MAX { ld = q - 1; }
                if r.dd >= 0.12 { nd12 += 1; }
            }
            if !r.buy && r.tau > ts - 20.0 * SMS { sellers.insert(r.user); }
            q -= 1;
        }
        o[6] = c20 as f64; o[7] = sl20 as f64; o[8] = bs20 / 1e9; o[9] = ss20 / 1e9;
        o[10] = c100 as f64; o[11] = nsell100 as f64; o[12] = nb_all as f64; o[13] = nb_b as f64; o[14] = nb_f as f64;
        o[15] = ndump as f64; o[16] = lastgap;
        if pmax > 0.0 && have { o[17] = 1.0 / (self.last_t_before(end) * self.last_t_before(end)) / pmax; }
        o[18] = c5 as f64; o[19] = bs5 / 1e9; o[20] = fl_buy2 as f64; o[21] = nonbot_b20 as f64; o[22] = nd12 as f64;
        if ld != usize::MAX {
            let d = self.ring[ld];
            let mut fol = 0.0;
            for q2 in ld + 1..end {
                let r = &self.ring[q2];
                if r.tau > d.tau + 3.0 * SMS { break; }
                if r.buy { fol += r.sol; }
            }
            o[23] = fol / 1e9; o[24] = (ts - d.tau) / SMS; o[25] = fol / d.sol.max(1.0);
        }
        o[26] = sellers.len() as f64;
        o[27] = env.fleet_fails(s0 - 2, s0 - 1) as f64;
        o[28] = env.fleet_fails(s0 - 8, s0 - 1) as f64;
        o
    }
    /// reserves after the newest row before ring index `end` (the whole ring: the book's newest)
    fn last_t_before(&self, end: usize) -> f64 { if end == self.ring.len() || end == 0 { self.last_t } else { self.ring[end - 1].t } }
}

fn finish<W: Copy>(e: &EvTrack<W>) -> DumpEvent<W> {
    let spend = 0.8e9;
    let (tl, te) = (e.t_land, e.t_exit);
    let vl = KK / tl;
    let x = spend / 1.0125;
    let tokens = tl * x / (vl + x);
    let proceeds = if te > tokens * 1.01 { KK * tokens / ((te - tokens) * te) * 0.9875 } else { 0.0 };
    // the study keeps the outcome as float32 SOL, then mSOL clipped to +-300 (NaN -> 0)
    let p = ((proceeds - spend - C0) / 1e9) as f32;
    let y = (p as f64 * 1000.0).clamp(-300.0, 300.0);
    DumpEvent { row: e.row, slot: e.slot, seller: e.seller, y: if y.is_nan() { 0.0 } else { y }, fol: e.fol / 1e9 }
}

// ---------------------------------------------------------------------------------------------------------------- the ledger

/// a key's prior at a slot: mean outcome (NaN: none), log1p(count), mean follow-up SOL (NaN: none)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prior { pub ev: f32, pub n: f32, pub fol: f32 }
impl Prior { pub const NONE: Prior = Prior { ev: f32::NAN, n: 0.0, fol: f32::NAN }; }

/// past dump events by key, slot order, with running sums (`prior_query`: events with slot <= query slot - LEDGER_LAG)
pub struct Ledger<K: Copy + Eq + Hash> { m: FxHashMap<K, Vec<(i64, f64, f64)>> }
impl<K: Copy + Eq + Hash> Default for Ledger<K> { fn default() -> Self { Ledger { m: FxHashMap::default() } } }
impl<K: Copy + Eq + Hash> Ledger<K> {
    pub fn keys(&self) -> usize { self.m.len() }
    pub fn events(&self) -> usize { self.m.values().map(|v| v.len()).sum() }
    /// one event (any order; in slot order it is one push)
    pub fn add(&mut self, key: K, slot: i64, y: f64, fol: f64) {
        let v = self.m.entry(key).or_default();
        match v.last() {
            None => v.push((slot, y, fol)),
            Some(&(s, cy, cf)) if s <= slot => v.push((slot, cy + y, cf + fol)),
            _ => {
                // out of order: back to plain values, insert, sum again
                let mut plain: Vec<(i64, f64, f64)> = Vec::with_capacity(v.len() + 1);
                let (mut py, mut pf) = (0.0, 0.0);
                for &(s, cy, cf) in v.iter() { plain.push((s, cy - py, cf - pf)); py = cy; pf = cf; }
                let at = plain.partition_point(|e| e.0 <= slot);
                plain.insert(at, (slot, y, fol));
                let (mut cy, mut cf) = (0.0, 0.0);
                v.clear();
                for (s, a, b) in plain { cy += a; cf += b; v.push((s, cy, cf)); }
            }
        }
    }
    /// the prior of `key` for a query at `slot`
    pub fn prior(&self, key: &K, slot: i64) -> Prior {
        let Some(v) = self.m.get(key) else { return Prior::NONE };
        let n = v.partition_point(|e| e.0 <= slot - LEDGER_LAG);
        if n == 0 { return Prior::NONE; }
        let (_, cy, cf) = v[n - 1];
        Prior { ev: (cy / n as f64) as f32, n: (n as f64).ln_1p() as f32, fol: (cf / n as f64) as f32 }
    }
    /// forget events older than `slot` of keys idle since then (never needed for parity; the integrator's memory bound)
    pub fn prune_idle(&mut self, slot: i64) { self.m.retain(|_, v| v.last().is_some_and(|e| e.0 >= slot)); }
}

// ---------------------------------------------------------------------------------------------------------------- the inputs

/// what the integrator supplies for one token's score
pub trait Env<W> {
    /// the follower-bot list (botdepth_wallets.json)
    fn is_bot(&self, w: &W) -> bool;
    /// the rival fleet's wallets (fleet_wallets.csv)
    fn is_fleet(&self, w: &W) -> bool;
    /// this mint's FAILED txs signed by a fleet wallet in slots lo..=hi
    fn fleet_fails(&self, lo: i64, hi: i64) -> u32;
    /// the ledgers: the scored holder as a past dump SELLER, this token, this token's creator (None: no creator known)
    fn prior_seller(&self, w: &W, slot: i64) -> Prior;
    fn prior_token(&self, slot: i64) -> Prior;
    fn prior_creator(&self, slot: i64) -> Prior;
    /// the PKT hour (0..23) of the slot: floor(((unix + 5 h) mod 24 h) / 1 h)
    fn hour_pkt(&self, slot: i64) -> f32;
}

/// the PKT hour of a unix time
pub fn hour_pkt(unix: f64) -> f32 { (((unix + 5.0 * 3600.0).rem_euclid(86400.0)) / 3600.0).floor() as f32 }

/// the 40 model inputs from the tape features + the env's priors and hour
pub fn assemble<W, E: Env<W>>(sf: &[f64; NSLOT], top: &W, s0: i64, env: &E) -> [f32; NF] {
    let mut x = [f32::NAN; NF];
    for (k, &v) in sf.iter().enumerate() { x[SLOT_TO_X[k]] = v as f32; }
    x[X_HOUR] = env.hour_pkt(s0);
    let (s, t, c) = (env.prior_seller(top, s0), env.prior_token(s0), env.prior_creator(s0));
    x[X_SEL_EV] = s.ev; x[X_SEL_N] = s.n; x[X_SELFOL] = s.fol;
    x[X_TOK_EV] = t.ev; x[X_TOK_N] = t.n;
    x[X_CRE_EV] = c.ev; x[X_CRE_N] = c.n; x[X_CREFOL] = c.fol;
    x
}

/// one token-slot's verdict
#[derive(Clone, Debug)]
pub struct Verdict<W> { pub cand: Cand<W>, pub x: [f32; NF], pub score: f64, pub gate: bool, pub arm: bool }

/// the whole slot-start decision of one token: None = not a candidate (no recent dump / reserve out of range / no >= 3% holder /
/// a mega top holder). `gate` is the frozen rule's own (holder >= 3% and dump_gap_s <= 20); `arm` = gate and score >= theta
pub fn decide<W: Copy + Eq + Hash, E: Env<W>>(book: &Book<W>, s0: i64, model: &Model, theta: f64, is_mega: impl Fn(&W) -> bool, env: &E) -> Option<Verdict<W>> {
    let cand = book.candidate(s0)?;
    if is_mega(&cand.top) { return None; }
    let sf = book.slot_feats(s0, &cand.top, env);
    let x = assemble(&sf, &cand.top, s0, env);
    let score = model.score(&x);
    let gate = sf[S_BAL] >= 3.0 && sf[S_GAP] <= 20.0;
    Some(Verdict { cand, x, score, gate, arm: gate && score >= theta })
}

// ---------------------------------------------------------------------------------------------------------------- the window

/// what a token's window did on an input
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WinEv {
    /// a window opened at this slot: the limit = virtual token reserves at which the price is 0.88 x the slot-start price
    Armed { slot: i64, limit_vtok: f64 },
    /// the armed run ended without a crossing (the slot was not armed / not scored)
    Ended { slot: i64, armed_slots: u32 },
    /// a sell took the price to the limit inside an armed slot: the would-fill; the token cools down for COOLDOWN slots
    Cross { slot: i64, armed_slots: u32, vtok: f64 },
}

/// the shadow's `windows_k` as a per-token state machine. Call `slot_start` once per slot (in order) with the verdict's `arm` and the
/// slot-start reserves, and `trade` for every trade of the token
#[derive(Clone, Copy, Debug, Default)]
pub struct Win52 { open: bool, first: i64, last: i64, limit_vtok: f64, cool: i64 }

impl Win52 {
    pub fn armed(&self) -> bool { self.open }
    /// the armed window's limit (None: not armed)
    pub fn limit_vtok(&self) -> Option<f64> { self.open.then_some(self.limit_vtok) }
    /// `arm` = this slot's verdict (false: not a candidate too); `t_pre` = reserves at the slot start. At most two events (an old
    /// window's end and a new one's start cannot both happen: a broken run ends, the next armed slot opens a new window)
    pub fn slot_start(&mut self, slot: i64, arm: bool, t_pre: f64) -> Option<WinEv> {
        if self.open {
            if arm && slot == self.last + 1 { self.last = slot; return None; }
            self.open = false;
            let ended = WinEv::Ended { slot: self.last, armed_slots: (self.last - self.first + 1) as u32 };
            if !arm || slot < self.cool { return Some(ended); }
            // a gap in the slots with this slot armed: the old run ends and a new window opens at once (the caller sees the new arm;
            // the end is implied by the Armed event's slot)
            self.open = true; self.first = slot; self.last = slot; self.limit_vtok = t_pre / (1.0 - LIMIT_DROP).sqrt();
            return Some(WinEv::Armed { slot, limit_vtok: self.limit_vtok });
        }
        if !arm || slot < self.cool { return None; }
        self.open = true; self.first = slot; self.last = slot; self.limit_vtok = t_pre / (1.0 - LIMIT_DROP).sqrt();
        Some(WinEv::Armed { slot, limit_vtok: self.limit_vtok })
    }
    /// a trade of the token (reserves after it); only a SELL in the window's current armed slot can cross
    pub fn trade(&mut self, slot: i64, buy: bool, vtok: f64) -> Option<WinEv> {
        if !self.open || buy || slot != self.last || vtok < self.limit_vtok { return None; }
        self.open = false;
        self.cool = slot + COOLDOWN;
        Some(WinEv::Cross { slot, armed_slots: (self.last - self.first + 1) as u32, vtok })
    }
}
