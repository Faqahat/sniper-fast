// =====================================================================================================================
// dip95 THE POOL ARM (P32), the pure core: no I/O, no clock, no send. The engine (src/bin/snipe_engine/ps95_pp1.rs) and the tape replay
// (src/bin/pp1_replay.rs) feed it the same decoded PumpSwap transactions (feeds/grpc_pool.rs) in the same way and get the same decisions.
//   Spec: ~/sniper-studies/sniper-program-1224/pools (SUMMARY.md, out/FROZEN_SPEC_P32.md, src/{pxp.cpp,ker,feat,recp,recml,small,arm2}.py)
//   POOLS     PumpSwap pools of a token whose pump launch was seen, opened with more than `min_open` WSOL (the first such pool per token)
//   TRIES     a tx without a trade on a known pool (failed, or landed doing nothing) that names the token: one per (wallet, pool, slot)
//   LIST      the wallets whose tries were followed by a paying dip the day before, with their value per try (make_pp1_list.py)
//   DECISION  for slot ca from what is known at the END of slot ca - 2: a listed try in ca - 6 .. ca - 2 with a value sum > `sum5` makes the
//             pool a candidate; 15 inputs from the tries + 17 of the pool's last significant event -> 3 tree models -> ON when the mean score
//             is over the threshold (the model file's own unless a key overrides it)
// The definitions of the 32 inputs (half-lives, the "significant" rule, lags) belong to the frozen model and are constants here; every
// decision threshold is a key of the engine.
// =====================================================================================================================
use crate::gbt::Ensemble;
use crate::{gd, pda};
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, VecDeque};

pub const NF: usize = 32;
/// the inputs, in the model's order: t_* from the listed rivals' tries (r = value sum, c = wallets, at lag 2..6 slots), then the pool's state
pub const FEATURES: [&str; NF] = ["t_r2", "t_r3", "t_r4", "t_r5", "t_r6", "t_c2", "t_c3", "t_c4", "t_c5", "t_c6", "t_sum5", "t_r20", "t_q2", "t_b", "t_dsl",
    "age", "ncurve", "lY", "lmc", "vol50", "b10", "s10", "b2", "s2", "r5", "r20", "dd_max", "ds_prev", "side", "imp", "xhold", "top5"];
const NS: usize = 17;
/// a decision looks at listed tries this many slots before its slot
pub const LAG_LO: u64 = 2;
pub const LAG_HI: u64 = 6;
const LONG: u64 = 21;
const HL: [f64; 2] = [2.0, 10.0];
const HL_VOL: f64 = 50.0;
/// "significant" event: own move >= 0.5 % or >= 0.3 SOL
const SIG_MOVE: f64 = 0.005;
const SIG_Q: f64 = 0.3e9;

pub type Id = u64;
/// the study's 64-bit wallet / mint id (the same in every run)
#[inline]
pub fn id(k: &Pk) -> Id { u64::from_le_bytes(k[8..16].try_into().unwrap()) }

/// one PumpSwap transaction as the pool stream's decoder hands it over
#[derive(Clone, Debug, PartialEq)]
pub struct PTx {
    pub slot: u64, pub idx: u32, pub t: u64, pub sig: [u8; 64], pub signer: Pk, pub ok: bool, pub err: Option<u32>, pub err_ix: Option<u8>, pub fee: u64,
    /// the PumpSwap events (payload with its discriminator first) with their order in the tx; empty on a failed tx
    pub evs: Vec<(u8, Vec<u8>)>,
    /// the accounts it names (static + loaded) and the mints of its token balances: only for a tx WITHOUT a buy / sell event or with a CreatePool
    pub keys: Vec<Pk>, pub tmints: Vec<Pk>,
}

// ---------------------------------------------------------------------------------------------------------------------- events
/// a BuyEvent / SellEvent as the study reads it (pxp.cpp): `q` = the quote that enters / leaves the curve
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trade {
    pub buy: bool, pub pool: Pk, pub user: Pk, pub base: u64, pub q: u64, pub user_base: u64, pub pool_base: u64, pub pool_quote: u64,
    /// the pool's virtual quote reserve, from the event's own field. It can be NEGATIVE (since 4 Dec 2026 the program keeps fees of its v2 trades
    /// in the vault and takes them off here; 4 of the 111 pools followed on 24 Dec, down to -59.6 SOL)
    pub virt: i64, pub lp_bps: u64, pub proto_bps: u64, pub cr_bps: u64,
    /// the pool vault's quote change (in on a buy, out on a sell)
    pub quote_lp: u64, pub user_quote: u64,
    /// the token's creator as the trade names it (it can change after the pool opened): a buy / sale must name the current one
    pub coin_creator: Pk,
    /// the protocol fee recipient the trade named (zero: a v2 trade names none)
    pub fee_to: Pk,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Ev { Trade(Trade), Create(gd::CreatePool), Bad }

pub fn is_trade(raw: &[u8]) -> bool { raw.len() >= 400 && (raw[..8] == gd::EV_BUY || raw[..8] == gd::EV_SELL) }
pub fn is_create(raw: &[u8]) -> bool { raw.len() >= 333 && raw[..8] == gd::EV_CREATE_POOL }

pub fn event(raw: &[u8]) -> Option<Ev> {
    if is_create(raw) { return match gd::decode(raw) { Some(gd::Ev::Create(c)) => Some(Ev::Create(c)), _ => None }; }
    if !is_trade(raw) { return None; }
    let v = |k: usize| u64::from_le_bytes(raw[8 + 8 * k..16 + 8 * k].try_into().unwrap());
    let buy = raw[..8] == gd::EV_BUY;
    // by its place in the program's published layout, counted from the front (a buy names its instruction, a string, before it): fields added at the
    // end (as between October and 4 Dec 2026) do not move it
    let Some(vq) = vq_at(raw, buy).and_then(|o| raw.get(o..o + 16)).map(|b| i128::from_le_bytes(b.try_into().unwrap())) else { return Some(Ev::Bad) };
    if vq > 1i128 << 62 || vq < -(1i128 << 62) { return Some(Ev::Bad); }
    let q = if buy && v(13) < v(7) { v(13) } else { v(7) };
    Some(Ev::Trade(Trade { buy, pool: raw[120..152].try_into().unwrap(), user: raw[152..184].try_into().unwrap(), base: v(1), q, user_base: v(3), pool_base: v(5), pool_quote: v(6),
        virt: vq as i64, lp_bps: v(8), proto_bps: v(10), cr_bps: u64::from_le_bytes(raw[344..352].try_into().unwrap()), quote_lp: v(12), user_quote: v(13),
        coin_creator: raw[312..344].try_into().unwrap(), fee_to: raw[248..280].try_into().unwrap() }))
}
/// where a trade event keeps the virtual quote reserve: after creator bps / fee come, on a buy, 41 bytes and the instruction's name; then cashback and
/// buyback bps / amount
fn vq_at(raw: &[u8], buy: bool) -> Option<usize> { if !buy { return Some(392); } let l = u32::from_le_bytes(raw.get(401..405)?.try_into().unwrap()) as usize; (l <= 64).then_some(437 + l) }
impl Trade {
    /// the pool right after it: the vaults it moved, its virtual quote, its fees
    pub fn after(&self) -> gd::PoolSt {
        let (base, quote) = if self.buy { (self.pool_base.saturating_sub(self.base), self.pool_quote.saturating_add(self.quote_lp)) }
            else { (self.pool_base.saturating_add(self.base), self.pool_quote.saturating_sub(self.quote_lp)) };
        self.st(base, quote)
    }
    pub fn before(&self) -> gd::PoolSt { self.st(self.pool_base, self.pool_quote) }
    /// a negative virtual reserve is taken off the quote (the state shared with GD holds none): what sets the price is their sum
    fn st(&self, base: u64, quote: u64) -> gd::PoolSt {
        let (quote, vq) = if self.virt < 0 { (quote.saturating_sub(self.virt.unsigned_abs()), 0) } else { (quote, self.virt as u64) };
        gd::PoolSt { base, quote, vq, lp: self.lp_bps, proto: self.proto_bps, cr: self.cr_bps }
    }
}

// ---------------------------------------------------------------------------------------------------------------------- the files
fn f64_bits(v: &serde_json::Value, b: &serde_json::Value) -> Option<f64> { match b.as_u64() { Some(b) => Some(f64::from_bits(b)), None => v.as_f64() }.filter(|x| x.is_finite()) }

/// THE FROZEN MODEL (pp1_model_export.py): the mean of its members' predictions; refused unless its input names are FEATURES in this order
/// and its own self-test rows come out bit for bit
#[derive(Clone, Debug)]
pub struct Model { members: Vec<Ensemble>, pub thr: f64, pub sha256: String, pub name: String, pub rows: usize }
impl Model {
    pub fn from_bytes(b: &[u8], want_sha: Option<&str>) -> Result<Model, String> {
        let sha = crate::seer::sha256_hex(b);
        if let Some(w) = want_sha { if !sha.eq_ignore_ascii_case(w.trim()) { return Err(format!("sha256 is {sha} (wanted {})", w.trim())); } }
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["pp1_model"].as_u64() != Some(1) { return Err("not a pp1_model 1 file".into()); }
        if j["agg"].as_str() != Some("mean") { return Err("\"agg\" is not mean".into()); }
        let f = j["features"].as_array().ok_or("no \"features\"")?;
        if f.len() != NF { return Err(format!("{} inputs (this engine computes {NF})", f.len())); }
        for (i, (a, b)) in f.iter().zip(FEATURES.iter()).enumerate() { if a.as_str() != Some(*b) { return Err(format!("input {i} is {a} (this engine's input {i} is \"{b}\")")); } }
        let thr = f64_bits(&j["thr"], &j["thr_bits"]).ok_or("no \"thr\"")?;
        let ms = j["members"].as_array().filter(|a| !a.is_empty()).ok_or("no \"members\"")?;
        let members = ms.iter().map(|m| Ensemble::from_json(m, NF)).collect::<Result<Vec<_>, _>>()?;
        let mut m = Model { members, thr, sha256: sha, name: j["name"].as_str().unwrap_or("").to_string(), rows: 0 };
        let st = j["selftest"].as_array().filter(|a| a.len() >= 50).ok_or("no \"selftest\" of 50 rows or more")?;
        for (i, r) in st.iter().enumerate() {
            let xs = r["x"].as_array().filter(|a| a.len() == NF).ok_or_else(|| format!("selftest row {i}: not {NF} inputs"))?;
            let mut x = [0f32; NF];
            for (k, v) in xs.iter().enumerate() { x[k] = if v.is_null() { f32::NAN } else { v.as_f64().ok_or_else(|| format!("selftest row {i}: input {k} is not a number"))? as f32 }; }
            let want = f64_bits(&r["raw"], &r["raw_bits"]).ok_or_else(|| format!("selftest row {i}: no \"raw\""))?;
            let got = m.score(&x);
            if got.to_bits() != want.to_bits() { return Err(format!("the self test FAILED at row {i}: {got:e} vs the file's {want:e}")); }
        }
        m.rows = st.len();
        Ok(m)
    }
    pub fn trees(&self) -> usize { self.members.iter().map(|m| m.trees()).sum() }
    #[inline]
    pub fn score(&self, x: &[f32; NF]) -> f64 { let mut s = 0.0; for m in &self.members { s += m.predict(x); } s / self.members.len() as f64 }
}

/// THE DAILY LIST (make_pp1_list.py)
#[derive(Clone, Debug, Default)]
pub struct List { pub main: FxHashMap<Id, f64>, pub b: FxHashMap<Id, f64>, pub experts: FxHashSet<Id>, pub tape_end: u64, pub tape_end_slot: u64, pub made: u64, pub run: String, pub sha256: String }
impl List {
    pub fn from_bytes(b: &[u8]) -> Result<List, String> {
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["pp1_list"].as_u64() != Some(1) { return Err("not a pp1_list 1 file".into()); }
        let tab = |k: &str| -> Result<FxHashMap<Id, f64>, String> {
            let a = j[k]["w"].as_array().filter(|a| !a.is_empty()).ok_or_else(|| format!("no \"{k}\" wallets"))?;
            if j[k]["n"].as_u64() != Some(a.len() as u64) { return Err(format!("\"{k}\": {} wallets, its own count says {}", a.len(), j[k]["n"])); }
            let m: FxHashMap<Id, f64> = a.iter().map(|w| { let u = w[0].as_u64()?; let q = f64_bits(&w[1], &w[2]).filter(|q| *q > 0.0)?; Some((u, q)) }).collect::<Option<_>>().ok_or_else(|| format!("a bad \"{k}\" row"))?;
            if m.len() != a.len() { return Err(format!("\"{k}\": a wallet twice")); }
            Ok(m)
        };
        let experts: FxHashSet<Id> = j["experts"]["ids"].as_array().ok_or("no \"experts\"")?.iter().map(|x| x.as_u64()).collect::<Option<_>>().ok_or("a bad expert id")?;
        let tape_end = j["tape_end"].as_u64().filter(|t| *t > 1_600_000_000).ok_or("no \"tape_end\"")?;
        Ok(List { main: tab("main")?, b: tab("b")?, experts, tape_end, tape_end_slot: j["tape_end_slot"].as_u64().unwrap_or(0), made: j["made"].as_u64().unwrap_or(0),
            run: j["run"].as_str().unwrap_or("").to_string(), sha256: crate::seer::sha256_hex(b) })
    }
}

// ---------------------------------------------------------------------------------------------------------------------- one pool
/// the listed tries of one slot on one pool
#[derive(Clone, Debug, Default)]
struct TrySlot { slot: u64, v: f64, c: u32, b: f64, who: Vec<Id> }

/// feat.py's running state of a pool and the 17 inputs of its last significant event
#[derive(Clone, Debug, Default)]
struct Feat {
    n: u64, eb: [f64; 2], es: [f64; 2], v1: f64, ls: u64, mx: f64, px00: f64, hist: VecDeque<(u64, f64)>, bal: FxHashMap<Id, f64>, xpos: FxHashMap<Id, f64>, xh: f64,
    t5: [f64; 6], t5p: [Option<Id>; 6], row: Option<(u64, [f32; NS])>,
}
impl Feat {
    fn px_at(&self, tg: i64) -> f64 { self.hist.iter().rev().find(|h| h.0 as i64 <= tg).map_or(self.px00, |h| h.1) }
    /// one event (block order), as feat.py `feats`
    fn event(&mut self, slot: u64, tr: &Trade, expert: bool, age: u64, ncurve: u32) {
        let (b, q) = (tr.base as f64, tr.q as f64);
        let (y0, yq0, lp) = (tr.pool_base as f64, tr.pool_quote as f64 + tr.virt as f64, tr.lp_bps.min(65_535) as f64 / 1e4);
        let (yq1, y1) = if tr.buy { (yq0 + q * (1.0 + lp), y0 - b) } else { (yq0 - q * (1.0 - lp), y0 + b) };
        let (px, px0) = (yq1 / y1 * 1e6, yq0 / y0 * 1e6);
        if self.n == 0 { self.ls = slot; self.mx = px0; self.px00 = px0; }
        self.n += 1;
        let ds = slot.saturating_sub(self.ls);
        if ds > 0 {
            for h in 0..2 { let d = (-std::f64::consts::LN_2 / HL[h]).exp().powi(ds.min(1 << 30) as i32); self.eb[h] *= d; self.es[h] *= d; }
            self.v1 *= 0.5f64.powf(ds as f64 / HL_VOL);
        }
        let sol = q / yq0;
        let u = id(&tr.user);
        let bal = self.bal.entry(u).or_insert(tr.user_base as f64);
        if tr.buy { *bal += b; } else { *bal = (*bal - b).max(0.0); }
        let bal = *bal;
        if tr.buy { for h in 0..2 { self.eb[h] += sol; } } else { for h in 0..2 { self.es[h] += sol; } }
        if expert {
            let x = self.xpos.entry(u).or_insert(0.0);
            let o = *x;
            *x = if tr.buy { *x + b } else { (*x - b).max(0.0) };
            self.xh += *x - o;
        }
        let im = (px / px0).ln();
        self.v1 += im * im;
        match (0..6).rev().find(|t| self.t5p[*t] == Some(u)) {
            Some(t) => self.t5[t] = bal,
            None => { let mut w = 0; for t in 0..6 { if self.t5[t] < self.t5[w] { w = t; } } if bal > self.t5[w] { self.t5[w] = bal; self.t5p[w] = Some(u); } }
        }
        if px > self.mx { self.mx = px; }
        // the last price of every slot, kept from the last one at or before slot - 20
        match self.hist.back_mut() { Some(h) if h.0 >= slot => h.1 = px, _ => self.hist.push_back((slot, px)) }
        while self.hist.len() >= 2 && self.hist[1].0 + 20 <= slot { self.hist.pop_front(); }
        let ok = yq0 > 1e9 && yq1 > 1e9 && y1 > 0.0;
        if ok && im.is_finite() && (im.abs() >= SIG_MOVE || q >= SIG_Q) {
            let ret = |lb: i64| (px / self.px_at(slot as i64 - lb)).ln();
            let mut tt = self.t5; tt.sort_by(|a, b| b.total_cmp(a));
            let x: [f64; NS] = [age as f64, ncurve as f64, (yq1 / 1e9).ln(), px.ln(), self.v1.sqrt(), self.eb[1], self.es[1], self.eb[0], self.es[0], ret(5), ret(20), (px / self.mx).ln(), ds as f64,
                if tr.buy { 1.0 } else { -1.0 }, im, self.xh / y1, tt.iter().sum::<f64>() / y1];
            let mut r = [0f32; NS];
            for (a, v) in r.iter_mut().zip(x) { *a = v as f32; }
            self.row = Some((slot, r));
        }
        self.ls = self.ls.max(slot);
    }
}

/// a followed pool
#[derive(Clone, Debug)]
pub struct Pool {
    pub pool: Pk, pub mint: Pk, pub coin_creator: Pk, pub creator: Pk, pub slot: u64, pub idx: u32, pub quote0: u64, pub base0: u64,
    /// the pool after its last trade (None: no trade yet) and that trade's place
    pub st: Option<gd::PoolSt>, pub at: (u64, u32), pub trades: u64,
    /// the chain test: trades that did not find what the trade before left (a deposit / withdrawal, or a trade not seen): the tokens, and the quote with
    /// its virtual part (the program itself moves fees from one to the other between trades)
    pub breaks: u64,
    /// the token's program, proven by the pool's own token vault being named in the creating tx (None: neither: no live trade there)
    pub base_prog: Option<Pk>,
    /// the protocol fee recipient its newest v1 trade named (None: none seen)
    pub fee_to: Option<Pk>,
    feat: Feat, tries: VecDeque<TrySlot>,
}
impl Pool {
    pub fn features_slot(&self) -> Option<u64> { self.feat.row.map(|r| r.0) }
    pub fn n_events(&self) -> u64 { self.feat.n }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// a pool must open with MORE than this many lamports of WSOL
    pub min_open: u64,
    /// a trade on a pool opened with more than this (or on a non-WSOL pool) makes a tx "a trade", not a try
    pub known_open: u64,
    pub min_base: u64,
    /// a candidate: the listed value sum of the 5 slots is OVER this
    pub sum5: f64,
    /// ON: score over this (None: the model file's threshold)
    pub thr: Option<f64>,
    /// only tokens whose pump launch was seen (the study's tape follows no other)
    pub need_launch: bool,
    /// wallets whose tries never count (ours)
    pub ours: FxHashSet<Id>,
}
impl Default for Keys { fn default() -> Keys { Keys { min_open: 50_000_000_000, known_open: 30_000_000_000, min_base: 100_000_000_000_000, sum5: 0.0015, thr: None, need_launch: true, ours: FxHashSet::default() } } }

/// one candidate's decision
#[derive(Clone, Debug)]
pub struct Dec { pub pool: u32, pub slot: u64, pub sum5: f64, pub x: [f32; NF], pub score: f64, pub on: bool }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
    pub tx: u64, pub trades: u64, pub tries: u64, pub tries_failed: u64, pub listed: u64, pub creates: u64, pub pools: u64, pub small: u64, pub unlaunched: u64, pub second: u64, pub bad_ev: u64,
    /// transactions delivered twice (taken once)
    pub dup: u64,
    /// transactions that came after their slot was closed: trades on followed pools, listed tries
    pub late_tx: u64, pub late_trades: u64, pub late_listed: u64, pub slots: u64, pub cands: u64, pub on: u64, pub breaks: u64,
}

/// THE CORE
#[derive(Default)]
pub struct Core {
    pub k: Keys,
    pub pools: Vec<Pool>, by_pool: FxHashMap<Pk, u32>, by_mint: FxHashMap<Pk, u32>, known: FxHashSet<Pk>,
    /// launches seen: the token -> its curve trades
    launch: FxHashMap<Pk, u32>,
    buf: BTreeMap<u64, Vec<PTx>>, pub closed: u64, active: Vec<u32>,
    pub n: Counts,
    /// trades of the followed pools since the caller last took them (the paper's feed): (slot, idx, t, pool, trade)
    pub out_trades: Vec<(u64, u32, u64, u32, Trade)>, pub keep_trades: bool,
}
impl Core {
    pub fn new(k: Keys) -> Core { Core { k, ..Default::default() } }
    pub fn n_launches(&self) -> usize { self.launch.len() }
    pub fn pool_of_mint(&self, m: &Pk) -> Option<u32> { self.by_mint.get(m).copied() }
    pub fn pool_of(&self, p: &Pk) -> Option<u32> { self.by_pool.get(p).copied() }
    pub fn buffered(&self) -> usize { self.buf.values().map(|v| v.len()).sum() }
    pub fn ncurve(&self, m: &Pk) -> Option<u32> { self.launch.get(m).copied() }

    /// a pump launch / `n` curve trades of a token (the engine's pump stream)
    pub fn on_launch(&mut self, mint: &Pk) { self.launch.entry(*mint).or_insert(0); }
    pub fn on_curve(&mut self, mint: &Pk, n: u32) { if let Some(x) = self.launch.get_mut(mint) { *x += n; } }

    /// one PumpSwap tx: held until its slot is closed (a later one is applied at once and counted)
    pub fn on_tx(&mut self, x: PTx, list: &List) {
        self.n.tx += 1;
        if self.closed != 0 && x.slot <= self.closed { self.n.late_tx += 1; self.apply(&x, list, true); return; }
        self.buf.entry(x.slot).or_default().push(x);
    }

    /// CLOSE every slot up to `slot` in block order; `out`: the candidates' decisions for the slots (closed + 2); no model: no decision
    pub fn close_to(&mut self, slot: u64, list: &List, model: Option<&Model>, out: &mut Vec<Dec>) {
        if self.closed == 0 { self.closed = self.buf.keys().next().map_or(slot, |s| (*s).min(slot + 1)) - 1; }
        while self.closed < slot {
            // nothing pending and no pool with fresh tries: jump
            let next = self.buf.keys().next().copied().unwrap_or(u64::MAX);
            if self.active.is_empty() && next > self.closed + 1 { self.closed = slot.min(next - 1); if self.closed >= slot { break; } }
            let s = self.closed + 1;
            if let Some(mut v) = self.buf.remove(&s) {
                v.sort_by_key(|x| x.idx);
                // a tx delivered twice (a feed change, a provider's repeat): once
                let n0 = v.len(); v.dedup_by(|a, b| a.idx == b.idx && a.sig == b.sig); self.n.dup += (n0 - v.len()) as u64;
                for x in &v { self.apply(x, list, false); } }
            self.closed = s;
            self.n.slots += 1;
            if let Some(m) = model { self.decide(s + LAG_LO, m, out); }
        }
    }

    fn apply(&mut self, x: &PTx, list: &List, late: bool) {
        let mut traded = false;
        if x.ok {
            for (_, raw) in &x.evs {
                match event(raw) {
                    Some(Ev::Create(c)) => self.create(x, &c),
                    Some(Ev::Trade(t)) => {
                        if !self.known.contains(&t.pool) { continue; }
                        traded = true;
                        self.trade(x, &t, list, late);
                    }
                    Some(Ev::Bad) => { let pool: Pk = raw[120..152].try_into().unwrap(); if self.known.contains(&pool) { traded = true; } self.n.bad_ev += 1; }
                    None => {}
                }
            }
        }
        if traded { return; }
        // A TRY: every followed pool whose token it names, once per (wallet, pool, slot)
        let who = id(&x.signer);
        if self.k.ours.contains(&who) || self.by_mint.is_empty() { return; }
        let mut hit: [u32; 16] = [u32::MAX; 16];
        let mut nh = 0;
        for k in x.keys.iter().chain(&x.tmints) {
            let Some(p) = self.by_mint.get(k).copied() else { continue };
            if hit[..nh].contains(&p) || nh == hit.len() || x.slot < self.pools[p as usize].slot { continue; }
            hit[nh] = p; nh += 1;
        }
        if nh == 0 { return; }
        self.n.tries += 1;
        if !x.ok { self.n.tries_failed += 1; }
        let (qm, qb) = (list.main.get(&who).copied(), list.b.get(&who).copied());
        if qm.is_none() && qb.is_none() { return; }
        self.n.listed += 1;
        if late { self.n.late_listed += 1; }
        for p in &hit[..nh] {
            let pl = &mut self.pools[*p as usize];
            let at = match pl.tries.iter().rposition(|t| t.slot <= x.slot) { Some(i) if pl.tries[i].slot == x.slot => i, Some(i) => { pl.tries.insert(i + 1, TrySlot { slot: x.slot, ..Default::default() }); i + 1 }
                None => { pl.tries.push_front(TrySlot { slot: x.slot, ..Default::default() }); 0 } };
            let t = &mut pl.tries[at];
            if t.who.contains(&who) { continue; }
            t.who.push(who);
            if let Some(q) = qm { t.v += q; t.c += 1; }
            if let Some(q) = qb { t.b += q; }
            if !self.active.contains(p) { self.active.push(*p); }
        }
    }

    fn create(&mut self, x: &PTx, c: &gd::CreatePool) {
        self.n.creates += 1;
        let wsol = c.quote_mint == *gd::WSOL;
        if self.k.need_launch && !self.launch.contains_key(&c.base_mint) && !self.launch.contains_key(&c.quote_mint) { self.n.unlaunched += 1; return; }
        if !wsol || c.quote > self.k.known_open { self.known.insert(c.pool); }
        if !wsol || c.quote <= self.k.min_open || c.base <= self.k.min_base { self.n.small += 1; return; }
        if self.k.need_launch && !self.launch.contains_key(&c.base_mint) { self.n.unlaunched += 1; return; }
        if self.by_mint.contains_key(&c.base_mint) { self.n.second += 1; return; }
        let ix = self.pools.len() as u32;
        let base_prog = [*pda::TOKEN_2022, *pda::TOKEN_PROGRAM].into_iter().find(|p| x.keys.contains(&pda::ata(&c.pool, &c.base_mint, p)));
        self.known.insert(c.pool);
        self.by_pool.insert(c.pool, ix); self.by_mint.insert(c.base_mint, ix);
        self.pools.push(Pool { pool: c.pool, mint: c.base_mint, coin_creator: c.coin_creator, creator: c.creator, slot: x.slot, idx: x.idx, quote0: c.quote, base0: c.base, st: None, at: (x.slot, x.idx), trades: 0, breaks: 0, base_prog, fee_to: None,
            feat: Feat::default(), tries: VecDeque::new() });
        self.n.pools += 1;
    }

    fn trade(&mut self, x: &PTx, t: &Trade, list: &List, late: bool) {
        let Some(p) = self.by_pool.get(&t.pool).copied() else { return };
        self.n.trades += 1;
        if late { self.n.late_trades += 1; }
        let pl = &mut self.pools[p as usize];
        if let Some(st) = &pl.st { let b = t.before(); if st.base != b.base || st.quote + st.vq != b.quote + b.vq { pl.breaks += 1; self.n.breaks += 1; } }
        let nc = self.launch.get(&pl.mint).copied().unwrap_or(0);
        let late_older = (x.slot, x.idx) < pl.at;
        pl.feat.event(x.slot, t, list.experts.contains(&id(&t.user)), x.slot.saturating_sub(pl.slot), nc);
        if !late_older { pl.st = Some(t.after()); pl.at = (x.slot, x.idx); pl.coin_creator = t.coin_creator; if t.fee_to != [0; 32] { pl.fee_to = Some(t.fee_to); } }
        pl.trades += 1;
        if self.keep_trades { self.out_trades.push((x.slot, x.idx, x.t, p, *t)); }
    }

    /// the decisions for slot `ca` (everything up to ca - 2 is applied)
    fn decide(&mut self, ca: u64, model: &Model, out: &mut Vec<Dec>) {
        if self.active.is_empty() { return; }
        let thr = self.k.thr.unwrap_or(model.thr);
        let pools = &mut self.pools;
        self.active.retain(|p| {
            let t = &mut pools[*p as usize].tries;
            while t.front().is_some_and(|x| x.slot + LONG < ca) { t.pop_front(); }
            t.back().is_some_and(|x| x.slot + LAG_HI >= ca)
        });
        for i in 0..self.active.len() {
            let p = self.active[i];
            let pl = &self.pools[p as usize];
            let (mut r, mut c, mut b, mut r20) = ([0f64; 5], [0u32; 5], [0f64; 5], 0f64);
            for t in &pl.tries {
                if t.slot + LAG_LO > ca { continue; }
                let lag = ca - t.slot;
                if lag <= LONG { r20 += t.v; }
                if (LAG_LO..=LAG_HI).contains(&lag) { let k = (lag - LAG_LO) as usize; r[k] = t.v; c[k] = t.c; b[k] = t.b; }
            }
            let sum5 = r[0] + r[1] + r[2] + r[3] + r[4];
            if !(sum5 > self.k.sum5) { continue; }
            let tb = b[0] + b[1] + b[2] + b[3] + b[4];
            let (dsl, row) = match &pl.feat.row { Some((s, row)) => ((ca - LAG_LO).saturating_sub(*s) as f64, *row), None => (9999.0, [f32::NAN; NS]) };
            let mut x = [0f32; NF];
            for k in 0..5 { x[k] = r[k] as f32; x[5 + k] = c[k] as f32; }
            x[10] = sum5 as f32; x[11] = r20 as f32; x[12] = (r[0] / (c[0].max(1) as f64)) as f32; x[13] = tb as f32; x[14] = dsl as f32;
            x[15..].copy_from_slice(&row);
            for v in x.iter_mut() { if v.is_infinite() { *v = f32::NAN; } }
            let score = model.score(&x);
            let on = score > thr;
            self.n.cands += 1;
            if on { self.n.on += 1; }
            out.push(Dec { pool: p, slot: ca, sum5, x, score, on });
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------- windows
/// a run of consecutive ON slots of one pool, cut every `max` slots (one position per pool: a fill holds it for the exit's slots, so a
/// window no longer than exit + 1 slots can fill once at most)
#[derive(Clone, Debug, PartialEq)]
pub struct Run { pub pool: u32, pub lo: u64, pub hi: u64, pub first: Vec<f32>, pub score: f64, pub best: f64, pub sum5: f64, pub part: u32 }
#[derive(Default, Debug)]
pub struct Runs { pub open: Vec<Run> }
impl Runs {
    /// the decisions of ONE slot `ca` -> the runs that ended before it
    pub fn slot(&mut self, ca: u64, d: &[Dec], max: u64) -> Vec<Run> {
        let mut done = Vec::new();
        for x in d.iter().filter(|x| x.on && x.slot == ca) {
            let new = |part: u32| Run { pool: x.pool, lo: ca, hi: ca, first: x.x.to_vec(), score: x.score, best: x.score, sum5: x.sum5, part };
            match self.open.iter().position(|r| r.pool == x.pool) {
                Some(i) if self.open[i].hi + 1 == ca && ca - self.open[i].lo < max.max(1) => { let r = &mut self.open[i]; r.hi = ca; r.best = r.best.max(x.score); }
                Some(i) => { let part = if self.open[i].hi + 1 == ca { self.open[i].part + 1 } else { 0 }; done.push(std::mem::replace(&mut self.open[i], new(part))); }
                None => self.open.push(new(0)),
            }
        }
        self.open.retain(|r| if r.hi < ca { done.push(r.clone()); false } else { true });
        done
    }
    pub fn finish(&mut self) -> Vec<Run> { std::mem::take(&mut self.open) }
}

/// raw event bytes as PumpSwap emits them (the tests of this file, of the decoder and of the engine)
#[doc(hidden)]
pub mod synth {
    use super::*;
    pub const EV_LEN: usize = 456;
    #[allow(clippy::too_many_arguments)]
    pub fn trade(buy: bool, pool: &Pk, user: &Pk, base: u64, q: u64, user_base: u64, st: &gd::PoolSt) -> Vec<u8> {
        let mut r = vec![0u8; EV_LEN];
        r[..8].copy_from_slice(if buy { &gd::EV_BUY } else { &gd::EV_SELL });
        let lp = (q as u128 * st.lp as u128).div_ceil(10_000) as u64;
        let fee = (q as u128 * st.fee_bps() as u128).div_ceil(10_000) as u64;
        let mut p = |k: usize, v: u64| r[8 + 8 * k..16 + 8 * k].copy_from_slice(&v.to_le_bytes());
        p(1, base); p(3, user_base); p(5, st.base); p(6, st.quote); p(7, q); p(8, st.lp); p(9, lp); p(10, st.proto);
        p(12, if buy { q + lp } else { q - lp }); p(13, if buy { q + fee } else { q - fee });
        r[120..152].copy_from_slice(pool); r[152..184].copy_from_slice(user);
        r[344..352].copy_from_slice(&st.cr.to_le_bytes());
        let o = vq_at(&r, buy).unwrap();
        r[o..o + 16].copy_from_slice(&(st.vq as i128).to_le_bytes());
        r
    }
    pub fn create(pool: &Pk, mint: &Pk, quote_mint: &Pk, base: u64, quote: u64) -> Vec<u8> {
        let mut r = vec![0u8; 340];
        r[..8].copy_from_slice(&gd::EV_CREATE_POOL);
        r[50..82].copy_from_slice(mint); r[82..114].copy_from_slice(quote_mint);
        r[8 + 108..8 + 116].copy_from_slice(&base.to_le_bytes()); r[8 + 116..8 + 124].copy_from_slice(&quote.to_le_bytes());
        r[173..205].copy_from_slice(pool);
        r
    }
    /// `q` SOL (lamports, into the curve) for tokens at `st`: the event and the pool after it
    pub fn buy(pool: &Pk, user: &Pk, q: u64, user_base: u64, st: &gd::PoolSt) -> (Vec<u8>, gd::PoolSt) {
        let y = st.quote as u128 + st.vq as u128;
        let out = (st.base as u128 * q as u128 / (y + q as u128)) as u64;
        let e = trade(true, pool, user, out, q, user_base, st);
        let Some(Ev::Trade(t)) = event(&e) else { unreachable!() };
        (e, t.after())
    }
    pub fn sell(pool: &Pk, user: &Pk, base: u64, user_base: u64, st: &gd::PoolSt) -> (Vec<u8>, gd::PoolSt) {
        let y = st.quote as u128 + st.vq as u128;
        let q = (y * base as u128 / (st.base as u128 + base as u128)) as u64;
        let e = trade(false, pool, user, base, q, user_base, st);
        let Some(Ev::Trade(t)) = event(&e) else { unreachable!() };
        (e, t.after())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub const MODEL: &[u8] = include_bytes!("../testdata/dip95/pp1_model.json");
    const P: Pk = [0xAA; 32];
    const M: Pk = [0xBB; 32];
    fn st0() -> gd::PoolSt { gd::PoolSt { base: 206_900_000_000_000, quote: 85_000_000_000, vq: 17_560_000_000, lp: 20, proto: 5, cr: 100 } }
    fn w(k: u8) -> Pk { [k; 32] }
    fn tx(slot: u64, idx: u32, who: Pk, ok: bool, evs: Vec<Vec<u8>>, keys: Vec<Pk>) -> PTx {
        PTx { slot, idx, t: 0, sig: [0; 64], signer: who, ok, err: None, err_ix: None, fee: 5_000, evs: evs.into_iter().enumerate().map(|(j, e)| (j as u8, e)).collect(), keys, tmints: Vec::new() }
    }
    fn list(v: &[(Pk, f64, f64)], ex: &[Pk]) -> List {
        List { main: v.iter().filter(|x| x.1 > 0.0).map(|x| (id(&x.0), x.1)).collect(), b: v.iter().filter(|x| x.2 > 0.0).map(|x| (id(&x.0), x.2)).collect(), experts: ex.iter().map(id).collect(), run: "t".into(), ..Default::default() }
    }

    /// THE FROZEN MODEL: 3 x 200 trees, its own 398 rows (scored by sklearn) bit for bit; any change of the file is refused
    #[test]
    fn pool_model_bit_identical_and_refusals() {
        let m = Model::from_bytes(MODEL, None).unwrap();
        assert_eq!((m.trees(), m.rows, m.name.as_str()), (600, 398, "P32"));
        assert_eq!(m.thr.to_bits(), 0.0001913939564605544f64.to_bits());
        assert!(Model::from_bytes(MODEL, Some(&m.sha256)).is_ok());
        assert!(Model::from_bytes(MODEL, Some("00")).unwrap_err().contains("sha256"));
        let mut j: serde_json::Value = serde_json::from_slice(MODEL).unwrap();
        j["features"][3] = "x".into();
        assert!(Model::from_bytes(j.to_string().as_bytes(), None).unwrap_err().contains("input 3"));
        let mut j: serde_json::Value = serde_json::from_slice(MODEL).unwrap();
        j["selftest"][7]["raw_bits"] = 1u64.into();
        assert!(Model::from_bytes(j.to_string().as_bytes(), None).unwrap_err().contains("self test FAILED at row 7"));
        let mut j: serde_json::Value = serde_json::from_slice(MODEL).unwrap();
        j["selftest"] = serde_json::json!([]);
        assert!(Model::from_bytes(j.to_string().as_bytes(), None).is_err(), "a file without its self test");
    }
    #[test]
    fn pool_list_file_and_refusals() {
        let ok = r#"{"pp1_list":1,"made":1,"run":"r","tape_end":1798000000,"tape_end_slot":5,"main":{"n":2,"w":[[5,0.25,4598175219545276416],[18446744073709551615,0.5,null]]},"b":{"n":1,"w":[[5,0.1]]},"experts":{"ids":[7]}}"#;
        let l = List::from_bytes(ok.as_bytes()).unwrap();
        assert_eq!((l.main[&5], l.main[&u64::MAX], l.b[&5], l.experts.contains(&7), l.tape_end, l.run.as_str()), (0.25, 0.5, 0.1, true, 1798000000, "r"));
        for (a, b) in [("\"pp1_list\":1", "\"pp1_list\":2"), ("\"n\":2", "\"n\":3"), ("[5,0.1]", "[5,-0.1]"), ("[5,0.1]", "[\"x\",0.1]"), ("\"tape_end\":1798000000,", ""), ("\"ids\":[7]", "\"ids\":[\"7\"]"), ("18446744073709551615", "5")] {
            assert!(ok.contains(a) && List::from_bytes(ok.replacen(a, b, 1).as_bytes()).is_err(), "{a} -> {b}");
        }
    }
    /// which pools are followed, what is a try, once per (wallet, pool, slot), ours never
    #[test]
    fn pool_tries_and_pools() {
        let m = Model::from_bytes(MODEL, None).unwrap();
        let l = list(&[(w(1), 0.001, 0.002), (w(2), 0.0008, 0.0), (w(3), 0.0, 0.01), (w(9), 1.0, 1.0)], &[]);
        let mut c = Core::new(Keys { ours: [id(&w(9))].into_iter().collect(), thr: Some(-1.0), ..Default::default() });
        c.on_launch(&M); c.on_curve(&M, 40); c.on_curve(&[1; 32], 3);
        let mk = |p: u8, mint: Pk, q: Pk, quote: u64| tx(100, if p == 4 { 200 } else { p as u32 }, w(50), true, vec![synth::create(&[p; 32], &mint, &q, 206_900_000_000_000, quote)], vec![mint]);
        c.on_tx(mk(1, [0x77; 32], *gd::WSOL, 85_000_000_000), &l);       // its launch was not seen
        c.on_tx(mk(2, M, *gd::WSOL, 50_000_000_000), &l);                // not MORE than 50 SOL
        c.on_tx(mk(0xAA, M, *gd::WSOL, 85_000_000_000), &l);
        c.on_tx(mk(4, M, *gd::WSOL, 90_000_000_000), &l);                // a second pool of the token
        let mut out = Vec::new();
        c.close_to(100, &l, Some(&m), &mut out);
        assert_eq!((c.pools.len(), c.pools[0].pool, c.n.unlaunched, c.n.small, c.n.second), (1, P, 1, 1, 1));
        // slot 101: wallet 1 three times (once counts), wallet 2 failed, ours, an unlisted one, and a tx that TRADES a known pool (no try)
        let (e, _) = synth::buy(&P, &w(1), 1_000_000_000, 0, &st0());
        for (i, (who, ok, evs)) in [(w(1), true, vec![]), (w(1), false, vec![]), (w(2), false, vec![]), (w(9), true, vec![]), (w(7), true, vec![]), (w(1), true, vec![e])].into_iter().enumerate() { c.on_tx(tx(101, i as u32, who, ok, evs, vec![P, M]), &l); }
        // a token balance names it too
        let mut t = tx(102, 0, w(3), false, vec![], vec![P]); t.tmints = vec![M]; c.on_tx(t, &l);
        for s in 101..=109 { c.close_to(s, &l, Some(&m), &mut out); }
        assert_eq!((c.n.listed, c.n.trades, c.ncurve(&M)), (4, 1, Some(40)));
        let d: Vec<(u64, f64, f32, f32, f32)> = out.iter().map(|d| (d.slot, (d.sum5 * 1e7).round() / 1e7, d.x[5], d.x[13], d.x[0])).collect();
        // wallets 1 + 2 at slot 101 (0.0018 > 0.0015): slots 103..107; wallet 3 only has a "b" value
        assert_eq!(d.iter().map(|x| x.0).collect::<Vec<_>>(), vec![103, 104, 105, 106, 107]);
        assert!(d.iter().all(|x| x.1 == 0.0018) && d[0].2 == 2.0 && d[1].2 == 0.0 && d[0].3 == 0.002 && d[1].3 == 0.012 && d[0].4 == 0.0018f64 as f32);
        assert!(out.iter().all(|d| d.on) && out[0].x[16] == 40.0 && out[0].x[15] == 1.0, "curve trades, the age at the last significant event");
        assert_eq!((out[0].x[14], out[4].x[14]), (0.0, 4.0), "slots since that event at the end of slot ca - 2");
    }
    /// a pool nobody traded: the state inputs are missing (NaN), dsl 9999
    #[test]
    fn pool_no_event_is_missing() {
        let m = Model::from_bytes(MODEL, None).unwrap();
        let l = list(&[(w(1), 0.002, 0.0)], &[]);
        let mut c = Core::new(Keys { need_launch: false, ..Default::default() });
        c.on_tx(tx(100, 0, w(1), true, vec![synth::create(&P, &M, &gd::WSOL, 206_900_000_000_000, 85_000_000_000)], vec![M]), &l);
        let mut out = Vec::new();
        c.close_to(101, &l, Some(&m), &mut out);
        assert_eq!(out.len(), 2, "the pool's own creation names the token: a try of its signer, as the study counts it");
        assert!(out[0].x[15..].iter().all(|v| v.is_nan()) && out[0].x[14] == 9999.0);
        // no model: the slots close, nothing is decided
        let mut c = Core::new(Keys { need_launch: false, ..Default::default() });
        c.on_tx(tx(100, 0, w(1), true, vec![synth::create(&P, &M, &gd::WSOL, 206_900_000_000_000, 85_000_000_000)], vec![M]), &l);
        out.clear(); c.close_to(103, &l, None, &mut out);
        assert!(out.is_empty() && c.closed == 103 && c.pools.len() == 1);
    }
    /// the order inside a slot is the block's, whatever order the stream has; a late tx is applied and counted; the state after a trade
    #[test]
    fn pool_order_late_and_state() {
        let m = Model::from_bytes(MODEL, None).unwrap();
        let l = list(&[(w(1), 0.01, 0.0)], &[w(5)]);
        let run = |rev: bool, late: bool| {
            let mut c = Core::new(Keys { need_launch: false, thr: Some(-1.0), ..Default::default() });
            c.keep_trades = true;
            let (e1, s1) = synth::buy(&P, &w(5), 3_000_000_000, 0, &st0());
            let (e2, s2) = synth::sell(&P, &w(6), 1_000_000_000_000, 5_000_000_000_000, &s1);
            let (e3, s3) = synth::buy(&P, &w(6), 500_000_000, 4_000_000_000_000, &s2);
            let mut v = vec![tx(100, 0, w(50), true, vec![synth::create(&P, &M, &gd::WSOL, st0().base, st0().quote)], vec![M]), tx(100, 5, w(5), true, vec![e1], vec![]), tx(100, 9, w(6), true, vec![e2, e3], vec![]), tx(100, 11, w(1), false, vec![], vec![M])];
            if rev { v.reverse(); }
            let last = if late { Some(v.remove(if rev { 1 } else { 2 })) } else { None };
            for x in v { c.on_tx(x, &l); }
            let mut out = Vec::new();
            c.close_to(100, &l, Some(&m), &mut out);
            if let Some(x) = last { c.on_tx(x, &l); }
            c.close_to(101, &l, Some(&m), &mut out);
            (c, out, s3)
        };
        let ((a, da, s3), (b, db, _)) = (run(false, false), run(true, false));
        assert_eq!(a.pools[0].st, Some(s3)); assert_eq!(b.pools[0].st, Some(s3));
        assert_eq!((a.n.breaks, b.n.breaks, a.n.late_tx, a.out_trades.len()), (0, 0, 0, 3));
        assert!(da.len() == 2 && da.iter().zip(&db).all(|(x, y)| x.x.iter().zip(&y.x).all(|(a, b)| a.to_bits() == b.to_bits())));
        // the expert's bag over the pool's base after the last event; the top bags; the last event's side
        let k = |n: &str| FEATURES.iter().rposition(|f| *f == n).unwrap();
        assert!(da[0].x[k("xhold")] > 0.0 && da[0].x[k("side")] == 1.0 && da[0].x[k("ds_prev")] == 0.0 && da[0].x[k("dd_max")] <= 0.0);
        let (c, _, _) = run(false, true);
        assert_eq!((c.n.late_tx, c.n.late_trades, c.pools[0].st, c.n.breaks), (1, 2, Some(s3), 0));
    }
    #[test]
    fn pool_runs_and_the_split() {
        let d = |pool: u32, slot: u64, on: bool| Dec { pool, slot, sum5: 0.01, x: [0.0; NF], score: slot as f64, on };
        let mut r = Runs::default();
        let mut done = Vec::new();
        for s in 10..=30u64 { let v: Vec<Dec> = [(1u32, (10..=22).contains(&s)), (2, s == 12 || s == 14)].iter().map(|(p, on)| d(*p, s, *on)).collect(); done.extend(r.slot(s, &v, 6)); }
        done.extend(r.finish());
        let mut v: Vec<(u32, u64, u64, u32)> = done.iter().map(|r| (r.pool, r.lo, r.hi, r.part)).collect();
        v.sort();
        assert_eq!(v, vec![(1, 10, 15, 0), (1, 16, 21, 1), (1, 22, 22, 2), (2, 12, 12, 0), (2, 14, 14, 0)]);
        assert_eq!(done.iter().find(|r| r.lo == 16).unwrap().best, 21.0);
    }
    /// the event's own numbers: an exact-in buy (whole debit first) takes the curve's input; a foreign virtual quote is refused
    #[test]
    fn pool_event_fields() {
        let (mut e, s) = synth::buy(&P, &w(5), 2_000_000_000, 7, &st0());
        let Some(Ev::Trade(t)) = event(&e) else { panic!() };
        assert_eq!((t.buy, t.pool, t.user, t.q, t.user_base, t.pool_quote, t.virt, t.lp_bps, t.cr_bps), (true, P, w(5), 2_000_000_000, 7, st0().quote, 17_560_000_000, 20, 100));
        assert_eq!((s.quote, s.vq), (st0().quote + 2_000_000_000 + 4_000_000, st0().vq));
        // buy_exact_quote_in: v7 = the debit, v13 = the curve's input
        let (a, b): ([u8; 8], [u8; 8]) = (e[64..72].try_into().unwrap(), e[112..120].try_into().unwrap());
        e[64..72].copy_from_slice(&b); e[112..120].copy_from_slice(&a);
        let Some(Ev::Trade(t2)) = event(&e) else { panic!() };
        assert_eq!((t2.q, t2.after()), (t.q, t.after()));
        // a negative virtual reserve: off the quote; the state prices as the program does (qv = quote + virtual)
        let o = vq_at(&e, true).unwrap();
        e[o..o + 16].copy_from_slice(&(-3_000_000_000i128).to_le_bytes());
        let Some(Ev::Trade(t3)) = event(&e) else { panic!() };
        assert_eq!((t3.virt, t3.before().quote, t3.before().vq, t3.after().quote), (-3_000_000_000, st0().quote - 3_000_000_000, 0, t.after().quote - 3_000_000_000));
        // the instruction's name moves it; fields added at the end do not
        let mut g = e.clone(); g.splice(401..405, [vec![6, 0, 0, 0], b"buy_v2".to_vec()].concat()); g.extend([9u8; 24]);
        assert_eq!(event(&g), Some(Ev::Trade(t3)));
        g[401..405].copy_from_slice(&900u32.to_le_bytes());
        assert_eq!(event(&g), Some(Ev::Bad));
        e[248..280].copy_from_slice(&[7; 32]);
        assert!(matches!(event(&e), Some(Ev::Trade(t)) if t.fee_to == [7; 32]));
        e[o + 12] = 0x7f;
        assert_eq!(event(&e), Some(Ev::Bad));
        assert_eq!(event(&e[..300]), None);
    }
}
