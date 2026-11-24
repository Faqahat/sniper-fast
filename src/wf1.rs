// =====================================================================================================================
// dip56 WF1 (wallet follow 1): the RULE, pure (no clock, no I/O, no engine types). LOG / PAPER ONLY: nothing here sends.
// Spec: ~/sniper-studies/sniper-presend-rivals/wf1/SPEC.md (sections 3-8); reference: wf1lib.py (this file must agree with
// it: tests below on testdata/wf1/ref_synth.json, and the golden vectors when present). Questions and the readings taken:
// ops/strategies/wf1/QUESTIONS.md.
//
//   LIST      ~80 wallets in rank order (the daily preload). Nothing else of the preload is used.
//   STATE     per token from its create: src/toktrack.rs (curve, SOL bought per slot, last trade, last big buy) + the listed
//             wallets' holdings on it (tokens bought - sold, from the trades seen).
//   CANDIDATE a single buy that moves >= 0.9 SOL at token age 3..400 with the curve at the slot's start >= 33 SOL.
//   TRIGGER   a candidate by a LISTED wallet that is not the token's creator and whose holding CROSSES T with this buy:
//             held_before < T <= held_before + tokens bought; B = curve at slot start + 1 SOL, price = B^2 / K,
//             T = 0.989 SOL worth of tokens at that price.
//   ARM A1    at the start of every slot s, from the slots < s: age 3..130, curve 35..65 SOL, >= 10 SOL bought in the last
//             100 slots, last trade <= 3 slots ago, last single buy >= 1.5 SOL <= 30 slots ago. At most 5 tokens armed in
//             a slot (the 5 with the most SOL bought stay; the others are "capped" for that slot).
//   PAPER     our buy stands 5 / 15 / 30 / 60 block positions behind the trigger, or after position 14 of the next slot;
//             it fills only with the curve there inside [B, 1.135 B]; sold after position 99 of fill slot + 2; our buy and
//             sell move the curve, the other trades stay as recorded; pump fee 1.25% each side; sizes 0.35 and 0.5 SOL.
//   COVERAGE  the trigger wallet's place in the order "listed wallets with a candidate buy in the last 4,200 slots first (by
//             rank), then the rest (by rank)".
// One record per trigger (`TrigRec`): at once for a token that is not armed (no paper), else when the paper exit is on the
// tape (trigger slot + 4).
// =====================================================================================================================
use crate::toktrack::{Tracker, TrackCfg};
use rustc_hash::FxHashMap;
use serde::Serialize;

pub type Pk = [u8; 32];

/// the curve constant: virtual SOL x virtual tokens of a pump curve (30 SOL x 1,073,000,000 tokens)
pub const K0: f64 = 30e9 * 1073e12;
/// pump's fee per side
pub const FEE: f64 = 0.0125;
/// landing rows: block positions behind the trigger; -1 = the next slot (after block position NEXT_IDX)
pub const ROWS: [i32; 5] = [5, 15, 30, 60, -1];
pub const NR: usize = 5;
/// paper sizes (lamports) and follower scales (x1.0 is the record's; x0.8 is kept for the golden vectors)
pub const SIZES: [f64; 2] = [0.35e9, 0.5e9];
pub const FOLS: [f64; 2] = [1.0, 0.8];
/// the row the gates and the list score read: +15
pub const ROW15: usize = 1;

const B58: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
pub fn b58(k: &[u8]) -> String {
    let mut d: Vec<u8> = Vec::with_capacity(45);
    for &b in k {
        let mut c = b as u32;
        for x in d.iter_mut() { c += (*x as u32) << 8; *x = (c % 58) as u8; c /= 58; }
        while c > 0 { d.push((c % 58) as u8); c /= 58; }
    }
    let mut s: String = k.iter().take_while(|&&b| b == 0).map(|_| '1').collect();
    s.extend(d.iter().rev().map(|&x| B58[x as usize] as char));
    s
}
pub fn pk(s: &str) -> Option<Pk> {
    let mut out = [0u8; 32];
    for ch in s.bytes() {
        let mut c = B58.iter().position(|&x| x == ch)? as u32;
        for x in out.iter_mut().rev() { c += (*x as u32) * 58; *x = (c & 0xff) as u8; c >>= 8; }
        if c != 0 { return None; }
    }
    Some(out)
}
fn ser_pk<S: serde::Serializer>(k: &Pk, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&b58(k)) }

/// the arm rule (slots / lamports), wf1lib.armed
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Arm { pub age_lo: u64, pub age_hi: u64, pub vs_lo: u64, pub vs_hi: u64, pub buy100: u64, pub dt: u64, pub sb15: u64 }

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Params {
    /// a candidate: a buy that moves at least this (lamports)
    pub min_buy: u64,
    /// the holding threshold: this many lamports worth of tokens at level B
    pub t_sol: f64,
    /// B = the curve at the slot's start + this
    pub rise: u64,
    /// the entry band's cap: the curve at our position <= cap x B
    pub cap: f64,
    /// token age (slots) of a candidate; the curve at the slot's start at least ref_min
    pub age_min: u64, pub age_max: u64, pub ref_min: u64,
    pub arm: Arm,
    /// the window of "SOL bought" (slots); a big buy (lamports)
    pub win: u64, pub big_buy: u64,
    /// exit: sold `hold` slots after the fill slot, after block position sell_idx - 1; the "next" row lands after position next_idx
    pub hold: u64, pub sell_idx: u32, pub next_idx: u32,
    /// would-send tries per armed token-slot; tokens armed at once; a failed try's fee and a round trip's cost (lamports)
    pub tries: u64, pub max_armed: usize, pub fail_fee: u64, pub trip_fee: u64,
    /// "active": a candidate buy in this many slots before the trigger's slot
    pub active_slots: u64,
    /// list size; a token is followed to this age (age_max + 12: every paper exit is on the tape)
    pub max_list: usize, pub track_age: u64,
}
impl Params {
    /// SPEC.md 11-20 (frozen): trigger, band, arm rule A1, limits
    pub const V1: Params = Params { min_buy: 900_000_000, t_sol: 0.989e9, rise: 1_000_000_000, cap: 1.135, age_min: 3, age_max: 400, ref_min: 33_000_000_000,
        arm: Arm { age_lo: 3, age_hi: 130, vs_lo: 35_000_000_000, vs_hi: 65_000_000_000, buy100: 10_000_000_000, dt: 3, sb15: 30 },
        win: 100, big_buy: 1_500_000_000, hold: 2, sell_idx: 100, next_idx: 14, tries: 3, max_armed: 5, fail_fee: 5_110, trip_fee: 2_100_000, active_slots: 4_200, max_list: 80, track_age: 412 };
    pub fn track_cfg(&self) -> TrackCfg { TrackCfg { win: self.win, big_buy: self.big_buy, max_age: self.track_age, recent: self.arm.dt.max(1) } }
}

/// one landed curve trade (block order)
#[derive(Clone, Copy, Debug)]
pub struct Tr { pub slot: u64, pub idx: u32, pub mint: Pk, pub user: Pk, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64 }

/// a token's state at the start of a slot (wf1lib.Token.state)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct St { pub age: u64, pub curve: u64, pub dt: u64, pub buy100: u64, pub sb15: u64 }

/// wf1lib.armed
pub fn armed(st: &St, a: &Arm) -> bool {
    a.age_lo <= st.age && st.age <= a.age_hi && a.vs_lo <= st.curve && st.curve <= a.vs_hi && st.buy100 >= a.buy100 && st.dt <= a.dt && st.sb15 <= a.sb15
}

/// a candidate buy (wf1lib.Token.add's record), kept only when `cand_log` is on (tests, the golden vectors)
#[derive(Clone, Debug, PartialEq)]
pub struct Cand {
    pub mint: Pk, pub slot: u64, pub idx: u32, pub user: Pk, pub sol: u64, pub reference: u64, pub age: u64, pub buy100: u64, pub dt: u64,
    pub creator: bool, pub listed: bool, pub held_before: f64, pub held_after: f64, pub t_tokens: f64, pub crossing: bool, pub trigger: bool, pub token_armed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct RowOut {
    /// block positions behind the trigger; -1 = the next slot
    pub row: i32,
    /// the curve (virtual SOL, lamports) right before our buy
    pub curve_at_row: u64,
    pub fillable: u8,
    /// paper result in lamports of 0.35 / 0.5 SOL sold 2 slots later (None: not fillable)
    pub paper_035: Option<i64>, pub paper_05: Option<i64>,
    /// the same with the later buys of other wallets scaled x0.8 (the golden vectors' second column; not in the record)
    #[serde(skip)]
    pub f08: [Option<i64>; 2],
}

/// one trigger (record `presend_live_wf1_trig`)
#[derive(Clone, Debug, Serialize)]
pub struct TrigRec {
    pub kind: &'static str,
    pub slot: u64, pub idx: u32,
    #[serde(serialize_with = "ser_pk")] pub mint: Pk,
    #[serde(serialize_with = "ser_pk")] pub wallet: Pk,
    pub rank: u32,
    pub sol: u64,
    /// the holding test, raw tokens
    pub held_before: i64, pub held_after: i64,
    #[serde(rename = "T")] pub t: u64,
    /// the token's state at the start of the trigger's slot
    pub age: u64, pub curve_slot_start: u64, #[serde(rename = "B")] pub b: u64, pub bought100: u64, pub dt: u64, pub sb15: u64,
    /// rule A1 held in this slot; 1 = A1 held but the cap of tokens armed at once cut this token (then not counted as armed)
    pub armed: u8, pub capped: u8,
    /// the first slot of the token's current armed stretch (0: not armed)
    pub armed_since: u64,
    /// the five landing rows (None on a token that is not armed)
    pub rows: Option<[RowOut; NR]>,
    /// where the curve stood at +15 against the band ("in" | "below" | "above"; None when not armed)
    pub band15: Option<&'static str>,
    /// the wallet's place in the try order "active first" and the top-N flags
    pub pos_active15: u32, pub cov3: u8, pub cov5: u8, pub cov10: u8,
    /// 0 while the engine has seen fewer than `active_slots` slots (the order is then short of buys it never saw)
    pub active_warm: u8,
    /// 1: a WF1 paper position was open on the token (an earlier counted trigger fillable at +15, at most `hold` slots before): not a fill
    pub open_pos: u8,
    /// the wallet's n-th trigger on this token (1 = its first crossing)
    pub wallet_n: u32,
    /// which of our kinds had a window armed or a position on the token when the trigger was seen (the engine fills it)
    pub other_kind: Option<&'static str>,
    /// SPEC 9.3: the buyer's associated Token-2022 account of the mint is among the trigger tx's account keys (the engine fills it:
    /// 1 = it is; 0 = it is not among the keys the feed gave; None: not checked)
    pub ata_ok: Option<u8>,
}

/// dip62 (WF1 live): one armed token of a slot (see `Core::live_plans`). `vsol` = the curve at the slot's start (the rule's
/// reference), `vtok` / `v_last` = the pool after the token's last trade (the same state: `v_last == vsol` unless the tracker's
/// window lost that trade)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LivePlan { pub mint: Pk, pub slot: u64, pub vsol: u64, pub vtok: u64, pub v_last: u64, pub creator: Pk, pub buy100: u64, pub excl: Mask, pub since: u64, pub age: u64 }

/// dip62: a set of listed wallets by 0-based rank index (up to 256)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mask(pub [u64; 4]);
impl Mask {
    pub fn set(&mut self, i: usize) { if i < 256 { self.0[i / 64] |= 1 << (i % 64); } }
    pub fn has(&self, i: usize) -> bool { i < 256 && self.0[i / 64] & (1 << (i % 64)) != 0 }
    pub fn count(&self) -> u32 { self.0.iter().map(|x| x.count_ones()).sum() }
}
/// dip62: the most wallets a LIVE build's list holds (the preload builder decides the size; the log build's 80 is `Params::V1.max_list`)
pub const LIVE_MAX_LIST: usize = 240;

#[derive(Clone, Copy, Debug, Default)]
struct Sim { vs: f64, vt: f64, kk: f64, mine: f64 }
#[derive(Clone, Copy, Debug, Default)]
struct RowSim { placed: bool, fill: bool, curve: f64, sims: [[Sim; 2]; 2] }
struct Pending { rec: TrigRec, b: f64, last: (f64, f64), rows: [RowSim; NR] }

impl Pending {
    fn place(&mut self, r: usize, cap: f64) {
        let (vs, vt) = self.last;
        let x = &mut self.rows[r];
        x.placed = true; x.curve = vs; x.fill = vs >= self.b && vs <= self.b * cap;
        if !x.fill { return; }
        for (si, size) in SIZES.iter().enumerate() {
            let kk = vs * vt; let net = size / (1.0 + FEE); let nvs = vs + net;
            let s = Sim { vs: nvs, vt: kk / nvs, kk, mine: vt - kk / nvs };
            x.sims[si] = [s, s];
        }
    }
    /// a later trade of the token (wf1lib.Token.kin + paper's replay)
    fn trade(&mut self, t: &Tr, p: &Params) {
        let (s, idx) = (self.rec.slot, self.rec.idx);
        for r in 0..NR {
            let row = ROWS[r];
            if !self.rows[r].placed {
                let before = if row >= 0 { t.slot == s && t.idx <= idx + row as u32 } else { t.slot == s || (t.slot == s + 1 && t.idx <= p.next_idx) };
                if !before { self.place(r, p.cap); }
            }
            let x = &mut self.rows[r];
            if !(x.placed && x.fill) { continue; }
            let xs = (if row >= 0 { s } else { s + 1 }) + p.hold;
            if !(t.slot < xs || (t.slot == xs && t.idx < p.sell_idx)) { continue; }
            for si in 0..2 { for (fi, fol) in FOLS.iter().enumerate() {
                let m = &mut x.sims[si][fi];
                if t.buy { m.vs += t.sol as f64 * fol; m.vt = m.kk / m.vs; } else { m.vt += t.tok as f64; m.vs = m.kk / m.vt; }
            } }
        }
        self.last = (t.vsol as f64, t.vtok as f64);
    }
    fn finish(&mut self, p: &Params) -> [RowOut; NR] {
        let mut out = [RowOut::default(); NR];
        for r in 0..NR {
            if !self.rows[r].placed { self.place(r, p.cap); }
            let x = &self.rows[r];
            let res = |si: usize, fi: usize| -> Option<i64> { x.fill.then(|| { let m = &x.sims[si][fi]; ((m.vs - m.kk / (m.vt + m.mine)) * (1.0 - FEE) - SIZES[si]).round() as i64 }) };
            out[r] = RowOut { row: ROWS[r], curve_at_row: x.curve as u64, fillable: x.fill as u8, paper_035: res(0, 0), paper_05: res(1, 0), f08: [res(0, 1), res(1, 1)] };
        }
        out
    }
}

#[derive(Default)]
struct Ext {
    /// tokens bought - sold per wallet (the listed ones; every wallet with `all_bal`)
    bal: FxHashMap<Pk, i64>,
    /// the slot rule A1 last held in (0: never), the slot the cap last cut the token in, the first slot of the armed stretch
    a1_slot: u64, capped_slot: u64, since: u64,
    pend: Vec<Pending>,
    /// the slot of the last counted paper fill at +15 (a paper position is open through that slot + hold)
    last_fill: Option<u64>,
    /// triggers per wallet on this token
    ntrig: FxHashMap<Pk, u32>,
}

/// the counters (the engine turns them into the hourly record and the run's totals)
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cnt {
    /// slots the clock moved over; slots with at least one armed token; armed token-slots (after the cap); A1 token-slots cut by the cap; slots with a cut
    pub slots: u64, pub slots_armed: u64, pub armed_slots: u64, pub capped_slots: u64, pub cap_cut_slots: u64, pub max_at_once: u64,
    /// would-send tries (tries x armed token-slots)
    pub tries: u64,
    pub trades: u64, pub cands: u64, pub cands_listed: u64,
    /// triggers: on armed tokens (counted), cut by the cap, on tokens not armed; of the counted ones: a paper position was open
    pub trig_armed: u64, pub trig_capped: u64, pub trig_unarmed: u64, pub trig_open: u64,
    /// the counted triggers without an open position: the curve at +15 inside / below / above the band
    pub band15: [u64; 3],
    /// paper fills and paper sums (lamports) per row x size (0.35, 0.5)
    pub fills: [[u64; 2]; NR], pub sum: [[i64; 2]; NR],
    /// counted triggers whose wallet stood in the first 3 / 5 / 10 of the active-first order
    pub cov: [u64; 3],
}
impl Cnt {
    /// the would-send bill (lamports)
    pub fn bill(&self, p: &Params) -> u64 { self.tries * p.fail_fee }
    /// paper net of a row x size: sum - the round trips' cost - the tries' bill
    pub fn net(&self, r: usize, si: usize, p: &Params) -> i64 { self.sum[r][si] - (p.trip_fee * self.fills[r][si]) as i64 - self.bill(p) as i64 }
    pub fn sub(&self, o: &Cnt) -> Cnt {
        let mut d = self.clone();
        macro_rules! s { ($($f:ident),*) => { $( d.$f -= o.$f; )* } }
        s!(slots, slots_armed, armed_slots, capped_slots, cap_cut_slots, tries, trades, cands, cands_listed, trig_armed, trig_capped, trig_unarmed, trig_open);
        for i in 0..3 { d.band15[i] -= o.band15[i]; d.cov[i] -= o.cov[i]; }
        for r in 0..NR { for i in 0..2 { d.fills[r][i] -= o.fills[r][i]; d.sum[r][i] -= o.sum[r][i]; } }
        d
    }
}

pub struct Core {
    pub p: Params,
    /// wallet -> rank (1 = best)
    pub list: FxHashMap<Pk, u32>,
    /// per rank (index rank - 1): the newest two slots with a candidate buy of that wallet
    act: Vec<[u64; 2]>,
    pub track: Tracker,
    ext: FxHashMap<Pk, Ext>,
    /// tokens with a paper under way
    pend_toks: Vec<Pk>,
    pub cur_slot: u64, first_slot: u64,
    pub out: Vec<TrigRec>,
    pub cnt: Cnt,
    scratch: Vec<Pk>, arm_now: Vec<(u64, Pk)>,
    /// dip62 (list reload): the wallets a reload ADDED -> the slot it happened in. Their holding on a token that existed then is
    /// not known, so on those tokens they are no trigger and no try carries them (a token is followed for `track_age` slots)
    added: FxHashMap<Pk, u64>,
    /// tests / golden vectors: every wallet's holding is kept, every candidate and every armed (token, slot) is logged, every trigger
    /// gets its paper (also on a token that is not armed)
    pub all_bal: bool, pub paper_all: bool,
    pub cand_log: Option<Vec<Cand>>, pub armed_log: Option<Vec<(Pk, u64)>>,
}

impl Core {
    /// `list`: the wallets in rank order (at most p.max_list are taken)
    pub fn new(p: Params, list: &[Pk]) -> Core {
        let mut m = FxHashMap::default();
        for (i, w) in list.iter().take(p.max_list).enumerate() { m.entry(*w).or_insert(i as u32 + 1); }
        let n = m.len();
        Core { p, list: m, act: vec![[0; 2]; n], track: Tracker::new(p.track_cfg()), ext: FxHashMap::default(), pend_toks: Vec::new(), cur_slot: 0, first_slot: 0, out: Vec::new(),
            cnt: Cnt::default(), scratch: Vec::new(), arm_now: Vec::new(), added: FxHashMap::default(), all_bal: false, paper_all: false, cand_log: None, armed_log: None }
    }
    pub fn take(&mut self) -> Vec<TrigRec> { std::mem::take(&mut self.out) }

    /// dip62 LIST RELOAD: a new list (rank order) replaces the old one DURING a run. Kept: every token's state, the papers under way
    /// (their records keep the rank they were made with), the holdings and trigger counts per wallet, the activity of the wallets
    /// that stay. A wallet that is new on the list has no holding history on the tokens alive now: on those it is no trigger and
    /// no live try carries it. -> (wallets new on the list, wallets dropped)
    pub fn set_list(&mut self, list: &[Pk]) -> (usize, usize) {
        let mut old: FxHashMap<Pk, [u64; 2]> = self.list.iter().filter_map(|(w, r)| self.act.get(*r as usize - 1).map(|a| (*w, *a))).collect();
        let mut m: FxHashMap<Pk, u32> = FxHashMap::default();
        for (i, w) in list.iter().take(self.p.max_list).enumerate() { m.entry(*w).or_insert(i as u32 + 1); }
        let mut act = vec![[0u64; 2]; m.len()];
        let (slot, age) = (self.cur_slot, self.p.track_age);
        self.added.retain(|w, s| *s + age >= slot && m.contains_key(w));
        let mut new = 0;
        for (w, r) in &m {
            match old.remove(w) { Some(a) => act[*r as usize - 1] = a, None => { new += 1; self.added.insert(*w, slot); } }
        }
        let dropped = old.len();
        self.list = m; self.act = act;
        (new, dropped)
    }

    pub fn tokens(&self) -> usize { self.track.toks.len() }
    pub fn papers_open(&self) -> usize { self.pend_toks.len() }

    pub fn create(&mut self, mint: Pk, slot: u64, creator: Pk) { self.track.create(mint, slot, creator); }

    /// a token's state at the start of `slot` (None before its first trade), wf1lib.Token.state
    pub fn state(&self, mint: &Pk, slot: u64) -> Option<St> {
        let t = self.track.toks.get(mint)?;
        let last = t.last_trade(slot)?;
        Some(St { age: slot.saturating_sub(t.s0), curve: t.curve_start(slot), dt: slot - last, buy100: t.bought(slot, self.p.win), sb15: t.last_big(slot).map_or(9999, |b| slot - b) })
    }
    /// armed in `slot` (after the cap)? Valid for the clock's slot
    pub fn is_armed(&self, mint: &Pk, slot: u64) -> bool { self.ext.get(mint).is_some_and(|e| e.a1_slot == slot && e.capped_slot != slot) }

    /// the slot clock: every slot from the last one to `slot` starts (call before that slot's trades; `trade` calls it too)
    pub fn clock(&mut self, slot: u64) {
        if slot <= self.cur_slot { return; }
        if self.cur_slot == 0 { self.first_slot = slot; }
        // a long gap (a start, a stalled feed): the slots in between had no trade we saw; only the newest can arm
        let from = if self.cur_slot == 0 || slot - self.cur_slot > 2_000 { slot } else { self.cur_slot + 1 };
        for s in from..=slot { self.start_slot(s); }
        self.cur_slot = slot;
        let ext = &mut self.ext;
        self.track.sweep(slot, |m| { ext.remove(m); });
    }

    fn start_slot(&mut self, s: u64) {
        let p = self.p;
        self.cnt.slots += 1;
        // the papers whose last exit slot (trigger slot + 1 + hold) is over
        if !self.pend_toks.is_empty() {
            let toks = std::mem::take(&mut self.pend_toks);
            for m in toks {
                let Some(e) = self.ext.get_mut(&m) else { continue };
                let mut i = 0;
                while i < e.pend.len() {
                    if s > e.pend[i].rec.slot + 1 + p.hold {
                        let mut pd = e.pend.remove(i);
                        let rows = pd.finish(&p);
                        let mut rec = pd.rec;
                        rec.band15 = Some(if rows[ROW15].fillable == 1 { "in" } else if (rows[ROW15].curve_at_row as f64) < pd.b { "below" } else { "above" });
                        rec.rows = Some(rows);
                        let counted = rec.armed == 1 && rec.capped == 0;
                        if counted {
                            rec.open_pos = e.last_fill.is_some_and(|f| rec.slot <= f + p.hold) as u8;
                            if rec.open_pos == 1 { self.cnt.trig_open += 1; } else {
                                let b = if rows[ROW15].fillable == 1 { 0 } else if (rows[ROW15].curve_at_row as f64) < pd.b { 1 } else { 2 };
                                self.cnt.band15[b] += 1;
                                for r in 0..NR { if rows[r].fillable == 1 { for (si, v) in [rows[r].paper_035, rows[r].paper_05].iter().enumerate() { self.cnt.fills[r][si] += 1; self.cnt.sum[r][si] += v.unwrap_or(0); } } }
                                if rows[ROW15].fillable == 1 { e.last_fill = Some(rec.slot); }
                            }
                        }
                        self.out.push(rec);
                    } else { i += 1; }
                }
                if !e.pend.is_empty() { self.pend_toks.push(m); }
            }
        }
        // rule A1 for slot s: only a token traded in the last `dt` slots can hold it
        let mut cand = std::mem::take(&mut self.scratch);
        self.track.recent(s, p.arm.dt, &mut cand);
        self.arm_now.clear();
        for m in &cand {
            let Some(st) = self.state(m, s) else { continue };
            if armed(&st, &p.arm) { self.arm_now.push((st.buy100, *m)); }
        }
        self.scratch = cand;
        if self.arm_now.is_empty() { return; }
        // at most max_armed at once: the ones with the most SOL bought stay (ties: the mint's bytes, so a replay gives the same)
        self.arm_now.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let n = self.arm_now.len();
        let kept = n.min(p.max_armed);
        for (i, (_, m)) in self.arm_now.iter().enumerate() {
            let e = self.ext.entry(*m).or_default();
            if e.a1_slot + 1 != s { e.since = s; }
            e.a1_slot = s;
            if i >= kept { e.capped_slot = s; }
            if let Some(l) = self.armed_log.as_mut() { l.push((*m, s)); }
        }
        self.cnt.slots_armed += 1;
        self.cnt.armed_slots += kept as u64;
        self.cnt.tries += p.tries * kept as u64;
        self.cnt.max_at_once = self.cnt.max_at_once.max(n as u64);
        if n > kept { self.cnt.capped_slots += (n - kept) as u64; self.cnt.cap_cut_slots += 1; }
    }

    /// dip62 (WF1 live): the tokens armed for the clock's slot `s` (after the cap), each with what a try needs: the curve at the slot's
    /// start, the creator, and the listed wallets a try must NOT carry (rank bit set: the token's creator, or a holding of at least T
    /// at level B = curve + rise: not a first crossing). Reads only; the log mode's results are untouched.
    pub fn live_plans(&self, s: u64, out: &mut Vec<LivePlan>) {
        out.clear();
        let kept = self.arm_now.len().min(self.p.max_armed);
        for (buy100, m) in self.arm_now.iter().take(kept) {
            let (Some(t), Some(e)) = (self.track.toks.get(m), self.ext.get(m)) else { continue };
            if e.a1_slot != s || t.v == 0 || t.k == 0 { continue; }
            let b = (t.curve_start(s) + self.p.rise) as f64;
            let t_tok = self.p.t_sol / (b * b / K0);
            let mut excl = Mask::default();
            if let Some(r) = self.list.get(&t.creator) { excl.set(*r as usize - 1); }
            for (w, bal) in e.bal.iter() { if (*bal as f64) >= t_tok { if let Some(r) = self.list.get(w) { excl.set(*r as usize - 1); } } }
            for (w, s) in self.added.iter() { if t.s0 <= *s { if let Some(r) = self.list.get(w) { excl.set(*r as usize - 1); } } }
            out.push(LivePlan { mint: *m, slot: s, vsol: t.curve_start(s), vtok: t.k, v_last: t.v, creator: t.creator, buy100: *buy100, excl, since: e.since, age: s.saturating_sub(t.s0) });
        }
    }

    /// dip62: the listed wallets (0-based rank index) in the order "a candidate buy in the `active_slots` slots before slot s first (by
    /// rank), then the rest (by rank)": the order `pos_active` counts in
    pub fn active_order(&self, s: u64) -> Vec<u8> {
        let lo = s.saturating_sub(self.p.active_slots);
        let act = |a: &[u64; 2]| a.iter().any(|c| *c > 0 && *c < s && *c >= lo);
        let mut v: Vec<u8> = (0..self.act.len()).filter(|i| act(&self.act[*i])).map(|i| i as u8).collect();
        v.extend((0..self.act.len()).filter(|i| !act(&self.act[*i])).map(|i| i as u8));
        v
    }

    /// the wallet's place in the order "listed wallets with a candidate buy in the `active_slots` slots before slot s first (by rank),
    /// then the rest (by rank)" (w2_armrule.positions)
    pub fn pos_active(&self, rank: u32, s: u64) -> u32 {
        let lo = s.saturating_sub(self.p.active_slots);
        let act = |a: &[u64; 2]| a.iter().any(|c| *c > 0 && *c < s && *c >= lo);
        let (mut n_act, mut ahead, mut me) = (0u32, 0u32, false);
        for (i, a) in self.act.iter().enumerate() {
            if !act(a) { continue; }
            n_act += 1;
            if (i as u32) < rank - 1 { ahead += 1; } else if i as u32 == rank - 1 { me = true; }
        }
        if me { ahead + 1 } else { n_act + (rank - 1 - ahead) + 1 }
    }

    /// one landed curve trade (block order). -> Some(the trigger's key) when it is a trigger: its record comes out of `take` now (not armed)
    /// or when its paper is done; `other` / `ata` are stored on it by `note`
    pub fn trade(&mut self, t: &Tr) -> Option<(Pk, u64, u32)> {
        self.clock(t.slot);
        let p = self.p;
        if !self.track.trade(&t.mint, t.slot, t.buy, t.sol, t.vsol, t.vtok) { return None; }
        self.cnt.trades += 1;
        let rank = self.list.get(&t.user).copied();
        let big = t.buy && t.sol >= p.min_buy;
        // nothing of ours on this token and not a listed wallet: done (the usual trade)
        let has_ext = self.ext.contains_key(&t.mint);
        if !has_ext && rank.is_none() && !self.all_bal && !big { return None; }
        let e = self.ext.entry(t.mint).or_default();
        // the papers under way on this token see every later trade
        for pd in e.pend.iter_mut() { pd.trade(t, &p); }
        // the holding before this trade (listed wallets; every wallet with all_bal)
        let held = if rank.is_some() || self.all_bal {
            let b = e.bal.entry(t.user).or_insert(0);
            let h = *b;
            *b += if t.buy { t.tok as i64 } else { -(t.tok as i64) };
            h
        } else { 0 };
        if !big { return None; }
        let tok = self.track.toks.get(&t.mint)?;
        let age = t.slot.saturating_sub(tok.s0);
        if age < p.age_min || age > p.age_max { return None; }
        let reference = tok.curve_start(t.slot);
        if reference < p.ref_min { return None; }
        let buy100 = tok.bought(t.slot, p.win);
        let dt = tok.last_trade(t.slot).map_or(9999, |l| t.slot - l);
        let sb15 = tok.last_big(t.slot).map_or(9999, |b| t.slot - b);
        let creator = tok.creator == t.user;
        let b = (reference + p.rise) as f64;
        let price = b * b / K0;
        let (hb, ha) = (held as f64 * price, (held + t.tok as i64) as f64 * price);
        let crossing = hb < p.t_sol && ha >= p.t_sol;
        // dip62: a wallet a reload added on a token that existed then is no trigger (nothing without a reload)
        let trigger = rank.is_some() && !creator && crossing && !self.added.get(&t.user).is_some_and(|s| tok.s0 <= *s);
        self.cnt.cands += 1;
        let a1 = e.a1_slot == t.slot;
        let capped = a1 && e.capped_slot == t.slot;
        if let Some(l) = self.cand_log.as_mut() {
            l.push(Cand { mint: t.mint, slot: t.slot, idx: t.idx, user: t.user, sol: t.sol, reference, age, buy100, dt, creator, listed: rank.is_some(), held_before: hb, held_after: ha, t_tokens: p.t_sol / price,
                crossing, trigger, token_armed: a1 });
        }
        let Some(rank) = rank else { return None };
        self.cnt.cands_listed += 1;
        // the order BEFORE this buy counts as activity (buys of earlier slots only)
        let pos = if trigger { self.pos_active(rank, t.slot) } else { 0 };
        if let Some(a) = self.act.get_mut(rank as usize - 1) { if a[0] != t.slot { *a = [t.slot, a[0]]; } }
        if !trigger { return None; }
        let e = self.ext.get_mut(&t.mint)?;
        let n = e.ntrig.entry(t.user).or_insert(0);
        *n += 1;
        let rec = TrigRec { kind: "wf1", slot: t.slot, idx: t.idx, mint: t.mint, wallet: t.user, rank, sol: t.sol, held_before: held, held_after: held + t.tok as i64, t: (p.t_sol / price) as u64, age,
            curve_slot_start: reference, b: b as u64, bought100: buy100, dt, sb15, armed: a1 as u8, capped: capped as u8, armed_since: if a1 { e.since } else { 0 }, rows: None, band15: None,
            pos_active15: pos, cov3: (pos <= 3) as u8, cov5: (pos <= 5) as u8, cov10: (pos <= 10) as u8, active_warm: (self.first_slot > 0 && t.slot >= self.first_slot + p.active_slots) as u8, open_pos: 0, wallet_n: *n,
            other_kind: None, ata_ok: None };
        if a1 && !capped { self.cnt.trig_armed += 1; for (i, n) in [3u32, 5, 10].iter().enumerate() { if pos <= *n { self.cnt.cov[i] += 1; } } }
        else if capped { self.cnt.trig_capped += 1; } else { self.cnt.trig_unarmed += 1; }
        if a1 || self.paper_all {
            if e.pend.is_empty() { self.pend_toks.push(t.mint); }
            e.pend.push(Pending { rec, b, last: (t.vsol as f64, t.vtok as f64), rows: [RowSim::default(); NR] });
        } else { self.out.push(rec); }
        Some((t.mint, t.slot, t.idx))
    }

    /// dip62: OUR OWN trade (a live WF1 fill, its sell): in the token's state as any trade (the curve, the SOL bought, the last
    /// trade), NEVER in a paper tape, never a candidate
    pub fn trade_own(&mut self, t: &Tr) {
        self.clock(t.slot);
        if self.track.trade(&t.mint, t.slot, t.buy, t.sol, t.vsol, t.vtok) { self.cnt.trades += 1; }
        // the papers under way keep their last seen pool (the next row placed after our trade stands on the curve as it is)
        if let Some(e) = self.ext.get_mut(&t.mint) { for pd in e.pend.iter_mut() { pd.last = (t.vsol as f64, t.vtok as f64); } }
    }

    /// the engine's own fields on the trigger just returned by `trade` (it is the newest one: in `out`, or the token's last paper)
    pub fn note(&mut self, key: (Pk, u64, u32), other: Option<&'static str>, ata: Option<u8>) {
        let hit = |r: &TrigRec| r.mint == key.0 && r.slot == key.1 && r.idx == key.2;
        if let Some(r) = self.ext.get_mut(&key.0).and_then(|e| e.pend.last_mut()).map(|p| &mut p.rec).filter(|r| hit(r)) { r.other_kind = other; r.ata_ok = ata; return; }
        if let Some(r) = self.out.last_mut().filter(|r| hit(r)) { r.other_kind = other; r.ata_ok = ata; }
    }

    /// the run's end: every paper under way is closed on what the tape holds
    pub fn finish(&mut self) {
        let s = self.cur_slot + self.p.hold + 2;
        let from = self.cur_slot + 1;
        for x in from..=s { self.start_slot(x); }
        self.cnt.slots -= s + 1 - from;
    }
}

/// THE PRELOAD (wf1_preload.py's JSON): the list in rank order and what the acceptance line needs. `hist` is only counted.
#[derive(Clone, Debug, PartialEq)]
pub struct Preload { pub list: Vec<Pk>, pub built_unix: u64, pub slot: u64, pub slot_unix: u64, pub hist_hours: f64, pub dropped: usize, pub scored: usize, pub hist_wallets: usize, pub built_pkt: String }

#[derive(serde::Deserialize)]
struct PreOn { wallet: String, #[serde(default)] rank: Option<u64> }
#[derive(serde::Deserialize)]
struct PreFile {
    wf1_list: Option<u64>, built_unix: Option<u64>, #[serde(default)] built_pkt: String, slot: Option<u64>, #[serde(default)] slot_unix: u64, #[serde(default)] hist_hours: f64,
    on: Option<Vec<PreOn>>, #[serde(default)] off: Vec<serde::de::IgnoredAny>, #[serde(default)] hist: std::collections::HashMap<String, Vec<serde::de::IgnoredAny>>,
}

/// parse a preload. Err: not a WF1 preload (no tag, no list, no build time, a wallet that is not a key, ranks out of order)
pub fn preload_json(txt: &str) -> Result<Preload, String> {
    let f: PreFile = serde_json::from_str(txt).map_err(|e| format!("bad JSON: {e}"))?;
    if f.wf1_list != Some(1) { return Err("no \"wf1_list\": 1 tag (not a WF1 preload)".into()); }
    let on = f.on.ok_or("no \"on\" list")?;
    let built_unix = f.built_unix.ok_or("no \"built_unix\"")?;
    let slot = f.slot.ok_or("no \"slot\"")?;
    let mut list = Vec::with_capacity(on.len());
    for (i, x) in on.iter().enumerate() {
        let k = pk(&x.wallet).filter(|_| (32..=44).contains(&x.wallet.len())).ok_or_else(|| format!("\"on\"[{i}]: {} is not a wallet address", x.wallet))?;
        if x.rank.is_some_and(|r| r != i as u64 + 1) { return Err(format!("\"on\"[{i}]: rank {} (the list must be in rank order)", x.rank.unwrap_or(0))); }
        if list.contains(&k) { return Err(format!("\"on\"[{i}]: {} is listed twice", x.wallet)); }
        list.push(k);
    }
    Ok(Preload { list, built_unix, slot, slot_unix: f.slot_unix, hist_hours: f.hist_hours, dropped: f.off.len(), scored: f.hist.values().map(|v| v.len()).sum(), hist_wallets: f.hist.len(), built_pkt: f.built_pkt })
}

/// SPEC 2 on a parsed preload at `now_unix`: (may arm, accepted, what is short). May arm: a list, built within 30 hours. Accepted
/// (section 2.2): >= 60 wallets, >= 120 h of history, the last slot within 30 minutes. ("new <= 30" is not in the file: QUESTIONS.md)
pub fn preload_verdict(p: &Preload, now_unix: u64) -> (bool, bool, Vec<String>) {
    let mut why = Vec::new();
    let mut arm = true;
    if p.list.is_empty() { arm = false; why.push("the list is empty".to_string()); }
    let age_h = now_unix.saturating_sub(p.built_unix) as f64 / 3600.0;
    if age_h > 30.0 { arm = false; why.push(format!("built {age_h:.1} h ago (limit 30 h)")); }
    let mut ok = arm;
    if p.list.len() < 60 { ok = false; why.push(format!("{} wallets on (accept >= 60)", p.list.len())); }
    if p.hist_hours < 120.0 { ok = false; why.push(format!("history {:.0} h (accept >= 120)", p.hist_hours)); }
    let slot_min = now_unix.saturating_sub(p.slot_unix) as f64 / 60.0;
    if p.slot_unix == 0 || slot_min > 30.0 { ok = false; why.push(if p.slot_unix == 0 { "no \"slot_unix\"".to_string() } else { format!("last slot {slot_min:.0} min before the start (accept <= 30)") }); }
    (arm, ok, why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn feed_vector(v: &Value, list: &[Pk], arm: Arm) -> Core {
        let mut c = Core::new(Params { arm, max_list: usize::MAX, ..Params::V1 }, list);
        c.all_bal = true; c.paper_all = true; c.cand_log = Some(Vec::new()); c.armed_log = Some(Vec::new());
        // one token per file ("mint") or many ("tokens": {mint: [create slot, creator]})
        if let Some(m) = v["mint"].as_str() { c.create(pk(m).unwrap(), v["create_slot"].as_u64().unwrap(), pk(v["creator"].as_str().unwrap()).unwrap()); }
        if let Some(o) = v["tokens"].as_object() { for (m, x) in o { c.create(pk(m).unwrap(), x[0].as_u64().unwrap(), pk(x[1].as_str().unwrap()).unwrap()); } }
        let one = v["mint"].as_str().map(|m| pk(m).unwrap());
        let mut last = 0;
        for t in v["trades"].as_array().unwrap() {
            // [slot, idx, is_buy, sol, tok, vsol, vtok, wallet] (+ mint in a many-token file)
            let mint = one.unwrap_or_else(|| pk(t[8].as_str().unwrap()).unwrap());
            let tr = Tr { slot: t[0].as_u64().unwrap(), idx: t[1].as_u64().unwrap() as u32, mint, user: pk(t[7].as_str().unwrap()).unwrap(), buy: t[2].as_u64().unwrap() == 1,
                sol: t[3].as_u64().unwrap(), tok: t[4].as_u64().unwrap(), vsol: t[5].as_u64().unwrap(), vtok: t[6].as_u64().unwrap() };
            last = tr.slot;
            c.trade(&tr);
        }
        // the slots after the last trade (the reference lists armed slots up to last + 10), then every paper closed
        for s in last + 1..=last + 10 { c.clock(s); }
        c.finish();
        c
    }
    fn arm_of(v: &Value) -> Arm {
        let a = &v["arm_rule"]; let u = |k: &str| a[k].as_f64().unwrap() as u64;
        Arm { age_lo: u("age_lo"), age_hi: u("age_hi"), vs_lo: u("vs_lo"), vs_hi: u("vs_hi"), buy100: u("buy100"), dt: u("dt"), sb15: u("sb15") }
    }

    /// one vector (the golden format, README.md): armed slots, every candidate's flags, every trigger's rows and paper results
    /// (within 1,000 lamports). -> (candidates, triggers, fillable at +15)
    fn check_vector(name: &str, v: &Value) -> (usize, usize, usize) {
        let list: Vec<Pk> = v["list"].as_array().unwrap().iter().map(|w| pk(w.as_str().unwrap()).unwrap()).collect();
        let mut c = feed_vector(v, &list, arm_of(v));
        let exp = &v["expected"];
        // armed slots (a one-token file: a list of slots; a many-token file: [[mint, slot], ...])
        let mut got: Vec<(String, u64)> = c.armed_log.take().unwrap().iter().map(|(m, s)| (b58(m), *s)).collect();
        let last_ok = |m: &str, s: u64| -> bool { let _ = m; s > 0 };
        got.retain(|(m, s)| last_ok(m, *s));
        got.sort();
        let mut want: Vec<(String, u64)> = match v["mint"].as_str() {
            Some(m) => exp["armed_slots"].as_array().unwrap().iter().map(|s| (m.to_string(), s.as_u64().unwrap())).collect(),
            None => exp["armed_slots"].as_array().unwrap().iter().map(|x| (x[0].as_str().unwrap().to_string(), x[1].as_u64().unwrap())).collect(),
        };
        want.sort();
        assert_eq!(got, want, "{name}: armed slots");
        // candidates
        let cands = c.cand_log.take().unwrap();
        let ec = exp["candidates"].as_array().unwrap();
        assert_eq!(cands.len(), ec.len(), "{name}: candidates");
        let mut ntrig = 0;
        for (a, e) in cands.iter().zip(ec) {
            let what = format!("{name}: candidate slot {} idx {}", a.slot, a.idx);
            assert_eq!((a.slot, a.idx as u64, b58(&a.user).as_str(), a.sol), (e["slot"].as_u64().unwrap(), e["idx"].as_u64().unwrap(), e["wallet"].as_str().unwrap(), e["sol_lamports"].as_u64().unwrap()), "{what}");
            assert_eq!((a.reference, (a.reference + 1_000_000_000)), (e["curve_slot_start"].as_u64().unwrap(), e["B"].as_u64().unwrap()), "{what}");
            assert!((a.t_tokens - e["T_tokens"].as_f64().unwrap()).abs() <= 1.0, "{what}: T {} vs {}", a.t_tokens, e["T_tokens"]);
            let price = (a.reference as f64 + 1e9).powi(2) / K0;
            assert!(((a.held_before / price).round() - e["held_before_tokens"].as_f64().unwrap()).abs() <= 1.0 && ((a.held_after / price).round() - e["held_after_tokens"].as_f64().unwrap()).abs() <= 1.0, "{what}: holdings");
            assert_eq!((a.creator as u64, a.listed as u64, a.token_armed as u64, a.crossing as u64, a.trigger as u64),
                (e["is_creator"].as_u64().unwrap(), e["listed"].as_u64().unwrap(), e["token_armed"].as_u64().unwrap(), e["first_crossing"].as_u64().unwrap(), e["trigger"].as_u64().unwrap()), "{what}: flags");
            ntrig += a.trigger as usize;
        }
        // fills: per trigger the five rows
        let recs = c.take();
        let ef = exp["fills"].as_array().unwrap();
        assert_eq!(recs.len(), ntrig, "{name}: one record per trigger");
        assert_eq!(ef.len(), ntrig * NR, "{name}: fills");
        let mut f15 = 0;
        let mut rs: Vec<&TrigRec> = recs.iter().collect();
        rs.sort_by_key(|r| (r.slot, r.idx));
        for f in ef {
            let (slot, idx) = (f["slot"].as_u64().unwrap(), f["idx"].as_u64().unwrap() as u32);
            let row = f["row"].as_i64().unwrap_or(-1) as i32;
            let r = rs.iter().find(|r| r.slot == slot && r.idx == idx && f["mint"].as_str().is_none_or(|m| m == b58(&r.mint))).unwrap_or_else(|| panic!("{name}: no record for the trigger at {slot} / {idx}"));
            let x = r.rows.as_ref().unwrap().iter().find(|x| x.row == row).unwrap();
            let what = format!("{name}: trigger {slot} / {idx} row {row}");
            assert_eq!((x.curve_at_row, x.fillable as u64), (f["curve_at_row"].as_u64().unwrap(), f["fillable"].as_u64().unwrap()), "{what}");
            for (got, key) in [(x.paper_035, "result_lamports_0.35"), (x.paper_05, "result_lamports_0.5"), (x.f08[0], "result_lamports_0.35_followers08"), (x.f08[1], "result_lamports_0.5_followers08")] {
                match (got, f[key].as_i64()) {
                    (None, None) => {}
                    (Some(a), Some(b)) => assert!((a - b).abs() <= 1_000, "{what} {key}: {a} vs {b}"),
                    (a, b) => panic!("{what} {key}: {a:?} vs {b:?}"),
                }
            }
            if row == 15 && x.fillable == 1 { f15 += 1; }
        }
        (cands.len(), ntrig, f15)
    }

    /// AGAINST wf1lib.py: testdata/wf1/ref_synth.json = a pseudo-random stream of 40 tokens run through the reference
    /// (ops/strategies/wf1/wf1_ref_fixture.py): armed slots, candidates, triggers, the paper at every row / size / follower scale
    #[test]
    fn agrees_with_wf1lib_on_the_synthetic_stream() {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/testdata/wf1/ref_synth.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
        let (c, t, f) = check_vector("ref_synth", &v);
        eprintln!("wf1 vs wf1lib.py (synthetic stream): {c} candidates, {t} triggers, {f} fillable at +15, {} armed token-slots", v["expected"]["armed_slots"].as_array().unwrap().len());
        assert!(c >= 200 && t >= 40 && f >= 10 && v["expected"]["armed_slots"].as_array().unwrap().len() >= 200, "the fixture exercises the rule: {c} / {t} / {f}");
    }

    /// THE GOLDEN VECTORS of the study (one JSON per real token, cases A..F): every file of testdata/wf1/golden/ (the study's 20 of
    /// 11-20, copied), of $WF1_GOLDEN_DIR and of the study's own folder when it is there (a file name is run once). A mismatch fails
    #[test]
    fn golden_vectors() {
        let dirs = [std::env::var("WF1_GOLDEN_DIR").unwrap_or_default(), format!("{}/testdata/wf1/golden", env!("CARGO_MANIFEST_DIR")), "/home/it/sniper-studies/sniper-presend-rivals/wf1/golden".to_string()];
        let mut seen = std::collections::BTreeSet::new();
        let (mut n, mut cands, mut trigs, mut f15) = (0, 0, 0, 0);
        for d in dirs.iter().filter(|d| !d.is_empty()) {
            let Ok(rd) = std::fs::read_dir(d) else { continue };
            let mut files: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json") && p.file_name().is_some_and(|f| f != "index.json")).collect();
            files.sort();
            for f in files {
                let name = f.file_name().unwrap().to_string_lossy().to_string();
                if !seen.insert(name.clone()) { continue; }
                let Ok(txt) = std::fs::read_to_string(&f) else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&txt) else { panic!("{name}: not JSON") };
                if v.get("trades").is_none() || v.get("expected").is_none() { continue; }
                let (c, t, x) = check_vector(&name, &v);
                n += 1; cands += c; trigs += t; f15 += x;
            }
        }
        assert!(n >= 20, "wf1 golden vectors: {n} found (the study delivered 20 on 11-20: testdata/wf1/golden)");
        eprintln!("wf1 golden vectors: {n} files, {cands} candidates, {trigs} triggers, {f15} fillable at +15: all equal to the reference");
    }

    fn w(i: u8) -> Pk { let mut k = [i; 32]; k[0] = 0xA0; k }
    const S: u64 = 1_000_000_000;
    /// a token at `v` SOL with the pump product; a buy of `sol` -> (tokens, v after, k after)
    fn buy(v: u64, sol: u64) -> (u64, u64, u64) { let k = (K0 / v as f64) as u64; let nv = v + sol; let nk = (K0 / nv as f64) as u64; (k - nk, nv, nk) }

    /// THE TRIGGER, by hand: 0.9 SOL minimum, the age window, the curve floor, the creator, the first crossing (a re-buy while holding
    /// >= T is none; a buy after selling down crosses again), an unlisted wallet; the holding threshold T = 0.989 SOL worth at B
    #[test]
    fn trigger_rules() {
        let (m, cr) = ([9u8; 32], w(99));
        let list = [w(1), w(2), cr];
        let mut c = Core::new(Params::V1, &list);
        c.cand_log = Some(Vec::new());
        c.create(m, 1000, cr);
        let mut v = 30 * S;
        let mut tr = |c: &mut Core, slot: u64, idx: u32, user: Pk, is_buy: bool, sol: u64, tok_sell: u64| -> (Option<(Pk, u64, u32)>, u64) {
            if is_buy { let (tok, nv, nk) = buy(v, sol); v = nv; (c.trade(&Tr { slot, idx, mint: m, user, buy: true, sol, tok, vsol: nv, vtok: nk }), tok) }
            else { let k = (K0 / v as f64) as u64; let nk = k + tok_sell; let nv = (K0 / nk as f64) as u64; let out = v - nv; v = nv; (c.trade(&Tr { slot, idx, mint: m, user, buy: false, sol: out, tok: tok_sell, vsol: nv, vtok: nk }), 0) }
        };
        // the curve up to 36 SOL by an unlisted wallet (age 1: no candidate; unlisted: never a trigger)
        assert!(tr(&mut c, 1001, 1, w(50), true, 6 * S, 0).0.is_none());
        assert!(c.cand_log.as_ref().unwrap().is_empty(), "age 1: not a candidate");
        // slot 1002 (age 2): a listed 1 SOL buy is not a candidate yet; it holds from here
        assert!(tr(&mut c, 1002, 1, w(2), true, S, 0).0.is_none());
        // slot 1003 (age 3): w1 buys 0.89 SOL (under the minimum), then 0.95 SOL: the trigger (held 0.89 SOL worth < T <= after)
        assert!(tr(&mut c, 1003, 1, w(1), true, 890_000_000, 0).0.is_none());
        let (k, tok1) = tr(&mut c, 1003, 2, w(1), true, 950_000_000, 0);
        assert_eq!(k, Some((m, 1003, 2)));
        let cd = c.cand_log.as_ref().unwrap().last().unwrap().clone();
        // the curve at the start of slot 1003 = after slot 1002 = 37 SOL; B = 38 SOL; T = 0.989e9 / (B^2 / K0)
        assert_eq!((cd.reference, cd.age, cd.dt, cd.listed, cd.creator, cd.crossing, cd.trigger), (37 * S, 3, 1, true, false, true, true));
        assert!((cd.t_tokens - 0.989e9 / ((38e9f64).powi(2) / K0)).abs() < 1.0);
        assert_eq!(cd.buy100, 7 * S, "bought in the 100 slots before 1003: 6 + 1 SOL");
        // w2, holding 1 SOL worth since slot 1002 (>= T at this level), buys 1 SOL more: a candidate, NOT a trigger (no crossing)
        assert!(tr(&mut c, 1003, 3, w(2), true, S, 0).0.is_none());
        let cd = c.cand_log.as_ref().unwrap().last().unwrap().clone();
        assert_eq!((cd.listed, cd.crossing, cd.trigger), (true, false, false));
        assert!(cd.held_before >= 0.989e9, "it held {} lamports worth", cd.held_before);
        // the creator, listed, buys 2 SOL: never a trigger
        assert!(tr(&mut c, 1004, 1, cr, true, 2 * S, 0).0.is_none());
        let cd = c.cand_log.as_ref().unwrap().last().unwrap().clone();
        assert_eq!((cd.creator, cd.crossing, cd.trigger), (true, true, false));
        // w1 sells everything, then buys 1 SOL again: its holding crosses T again -> a trigger again (its 2nd on this token)
        let held1 = c.ext[&m].bal[&w(1)];
        assert!(held1 > tok1 as i64);
        tr(&mut c, 1005, 1, w(1), false, 0, held1 as u64);
        assert_eq!(c.ext[&m].bal[&w(1)], 0);
        assert_eq!(tr(&mut c, 1006, 1, w(1), true, S, 0).0, Some((m, 1006, 1)));
        // slot 1003: the token was not armed (7 SOL bought so far): that trigger came out at once, without paper. Slot 1006: armed by now
        // (11.84 SOL bought, a big buy 2 slots ago): its record waits for the paper's exit
        let r = c.take();
        assert_eq!((r.len(), r[0].armed, r[0].rows.is_none(), r[0].rank, r[0].wallet_n, r[0].slot), (1, 0, true, 1, 1, 1003));
        assert_eq!((r[0].held_before as u64, r[0].t), (buy(37 * S, 890_000_000).0, (0.989e9 / ((38e9f64).powi(2) / K0)) as u64));
        c.clock(1010);
        let r = c.take();
        assert_eq!((r.len(), r[0].armed, r[0].rows.is_some(), r[0].wallet_n, r[0].slot, r[0].held_before), (1, 1, true, 2, 1006, 0));
        assert_eq!((c.cnt.trig_unarmed, c.cnt.trig_armed, c.cnt.cands_listed), (1, 1, 4));
        // past age 400: no candidate
        for s in [1399u64, 1400, 1401] { let _ = tr(&mut c, s, 1, w(60 + (s - 1399) as u8), true, S, 0); }
        let ages: Vec<u64> = c.cand_log.as_ref().unwrap().iter().map(|x| x.age).filter(|a| *a > 300).collect();
        assert_eq!(ages, vec![399, 400]);
    }

    /// ARM A1, THE CAP AND THE PAPER on a hand-made stream: a token is armed only in the slots the five conditions hold; six armed
    /// tokens -> the one with the least SOL bought is cut; a trigger on an armed token gets its rows when the exit is on the tape; the
    /// band; a second trigger while the paper position is open is not a fill; the would-send counters
    #[test]
    fn arm_cap_paper_counters() {
        let list = [w(1), w(2), w(3)];
        let mut c = Core::new(Params::V1, &list);
        c.armed_log = Some(Vec::new());
        let mut vs: FxHashMap<Pk, u64> = FxHashMap::default();
        let mut go = |c: &mut Core, slot: u64, idx: u32, m: Pk, user: Pk, sol: u64| -> Option<(Pk, u64, u32)> {
            let v = vs.entry(m).or_insert(30 * S);
            let (tok, nv, nk) = buy(*v, sol); *v = nv;
            c.trade(&Tr { slot, idx, mint: m, user, buy: true, sol, tok, vsol: nv, vtok: nk })
        };
        let mints: Vec<Pk> = (0..6u8).map(|i| [0x10 + i; 32]).collect();
        for m in &mints { c.create(*m, 1000, w(90)); }
        // slot 1001: every token to 36+ SOL with one big buy; token i gets 10 + i SOL in all (bought100)
        for (i, m) in mints.iter().enumerate() { go(&mut c, 1001, i as u32 * 2, *m, w(50), 6 * S); go(&mut c, 1001, i as u32 * 2 + 1, *m, w(51), (4 + i as u64) * S); }
        assert!(c.armed_log.as_ref().unwrap().is_empty(), "nothing is armed in the slot of the first trades");
        // slot 1002: age 2 -> not armed (age >= 3)
        c.clock(1002);
        assert!(c.armed_log.as_ref().unwrap().is_empty());
        // slot 1003: age 3, curve 40..45, bought >= 10, last trade 2 slots ago, big buy 2 slots ago: all six hold A1; the cap keeps 5
        c.clock(1003);
        let l = c.armed_log.as_ref().unwrap().clone();
        assert_eq!(l.len(), 6);
        assert!(!c.is_armed(&mints[0], 1003) && mints[1..].iter().all(|m| c.is_armed(m, 1003)), "the token with the least SOL bought (10) is cut");
        assert_eq!((c.cnt.armed_slots, c.cnt.capped_slots, c.cnt.cap_cut_slots, c.cnt.max_at_once, c.cnt.tries, c.cnt.slots_armed), (5, 1, 1, 6, 15, 1));
        // a trigger on the capped token: recorded armed + capped, with its paper, never counted as armed
        assert!(go(&mut c, 1003, 3, mints[0], w(3), S).is_some());
        // THE trigger on an armed token (mints[5], curve 45 SOL at the slot start, B = 46): w1 buys 1 SOL at idx 10
        let v0 = 45 * S;
        assert_eq!(c.state(&mints[5], 1003), Some(St { age: 3, curve: v0, dt: 2, buy100: 15 * S, sb15: 2 }));
        let key = go(&mut c, 1003, 10, mints[5], w(1), S).unwrap();
        c.note(key, Some("t2"), Some(1));
        // two followers behind it inside +5 (0.2 SOL each), one at +20 (3 SOL: lifts the curve to 49.4), then w2 buys 1 SOL twice:
        // the first is under 0.989 SOL worth at level B up there, the second crosses (a trigger at +40, while w1's paper position is open)
        go(&mut c, 1003, 12, mints[5], w(52), S / 5);
        go(&mut c, 1003, 14, mints[5], w(53), S / 5);
        go(&mut c, 1003, 30, mints[5], w(54), 3 * S);
        assert!(go(&mut c, 1003, 49, mints[5], w(2), S).is_none(), "1 SOL at 49.4 SOL is 0.85 SOL worth at B: no crossing");
        assert!(go(&mut c, 1003, 50, mints[5], w(2), S).is_some(), "its second 1 SOL crosses T");
        // slot 1004: a 6 SOL buy at idx 20 (after the "next" row's position 14): the curve leaves the band for nobody (already placed)
        go(&mut c, 1004, 20, mints[5], w(55), 6 * S);
        // the exit: after idx 99 of slot 1005; a buy at idx 99 counts, one at idx 100 does not
        go(&mut c, 1005, 99, mints[5], w(56), S);
        go(&mut c, 1005, 100, mints[5], w(57), 5 * S);
        assert!(c.take().is_empty(), "the papers are still open (the next row exits in slot 1006)");
        c.clock(1007);
        let recs = c.take();
        assert_eq!(recs.len(), 3);
        let r = recs.iter().find(|r| r.wallet == w(1)).unwrap();
        assert_eq!((r.armed, r.capped, r.armed_since, r.b, r.curve_slot_start, r.bought100, r.dt, r.sb15, r.age), (1, 0, 1003, 46 * S, v0, 15 * S, 2, 2, 3));
        assert_eq!((r.other_kind, r.ata_ok, r.open_pos, r.band15), (Some("t2"), Some(1), 0, Some("in")));
        let rows = r.rows.unwrap();
        // curve at each row: +5 after the trigger + 2 followers (46.4); +15 the same; +30 after the 3 SOL buy (49.4); +60 after w2's two
        // buys (51.4); next: 51.4
        assert_eq!(rows.map(|x| x.curve_at_row), [46_400_000_000, 46_400_000_000, 49_400_000_000, 51_400_000_000, 51_400_000_000]);
        // the band [46, 52.21]: every row fillable
        assert_eq!(rows.map(|x| x.fillable), [1, 1, 1, 1, 1]);
        // the paper at +15, 0.5 SOL, by hand: the reference's formulas
        let by_hand = |vs0: f64, later_buys: &[f64], size: f64| -> i64 {
            let vt0 = K0 / vs0; let kk = vs0 * vt0; let net = size / 1.0125; let mut vs = vs0 + net; let mine = vt0 - kk / vs; let mut vt = kk / vs;
            for b in later_buys { vs += b; vt = kk / vs; }
            ((vs - kk / (vt + mine)) * 0.9875 - size).round() as i64
        };
        // behind us at +15: the 3 SOL buy, w2's 2 SOL, the 6 SOL of slot 1004, the 1 SOL at idx 99 of slot 1005 (not the one at idx 100)
        let want = by_hand(46.4e9, &[3e9, 2e9, 6e9, 1e9], 0.5e9);
        assert!((rows[1].paper_05.unwrap() - want).abs() <= 2_000, "{:?} vs {want}", rows[1].paper_05);
        assert!((rows[1].paper_035.unwrap() - by_hand(46.4e9, &[3e9, 2e9, 6e9, 1e9], 0.35e9)).abs() <= 2_000);
        assert!(rows[1].paper_05.unwrap() > 0 && rows[1].f08[1].unwrap() < rows[1].paper_05.unwrap(), "fewer followers, less");
        // the next row: lands after idx 14 of slot 1004 (before the 6 SOL buy), exits in slot 1006: the 6 SOL, the two buys of slot 1005
        assert!((rows[4].paper_05.unwrap() - by_hand(51.4e9, &[6e9, 1e9, 5e9], 0.5e9)).abs() <= 2_000);
        // w2's trigger: armed, but w1's paper position (filled at +15 in this slot) is open: not a fill
        let r2 = recs.iter().find(|r| r.wallet == w(2)).unwrap();
        assert_eq!((r2.armed, r2.open_pos, r2.rank, r2.idx), (1, 1, 2, 50));
        // the capped token's trigger: armed 1, capped 1
        let r0 = recs.iter().find(|r| r.wallet == w(3)).unwrap();
        assert_eq!((r0.armed, r0.capped, r0.rows.is_some()), (1, 1, true));
        assert_eq!((c.cnt.trig_armed, c.cnt.trig_capped, c.cnt.trig_open, c.cnt.band15, c.cnt.fills.map(|x| x[1]), c.cnt.sum[1][1]), (2, 1, 1, [1, 0, 0], [1, 1, 1, 1, 1], rows[1].paper_05.unwrap()));
        // the net of row +15 at 0.5: the sum - one round trip - the would-send bill so far
        assert_eq!(c.cnt.net(ROW15, 1, &c.p), rows[1].paper_05.unwrap() - 2_100_000 - c.cnt.tries as i64 * 5_110);
        // above the cap / below the floor: a trigger whose followers push the curve past 1.135 B at +5; one sold into
        let m7 = [0x77u8; 32];
        c.create(m7, 1100, w(90));
        go(&mut c, 1101, 1, m7, w(50), 6 * S); go(&mut c, 1101, 2, m7, w(51), 6 * S);
        c.clock(1104);
        assert!(c.is_armed(&m7, 1104));
        go(&mut c, 1104, 1, m7, w(3), S).unwrap();              // B = 43, cap 48.805
        go(&mut c, 1104, 3, m7, w(58), 6 * S);                 // 49 SOL at +5
        c.clock(1109);
        let r = c.take();
        assert_eq!((r.len(), r[0].rows.unwrap().map(|x| x.fillable), r[0].band15, r[0].rows.unwrap()[1].paper_05), (1, [0, 0, 0, 0, 0], Some("above"), None));
        assert_eq!(c.cnt.band15, [1, 0, 1]);
    }

    /// THE ACTIVE-FIRST ORDER (w2_armrule.positions): wallets with a candidate buy in the 4,200 slots before the trigger's slot first
    #[test]
    fn active_first_order() {
        let list: Vec<Pk> = (1..=10u8).map(w).collect();
        let mut c = Core::new(Params::V1, &list);
        assert_eq!((c.pos_active(1, 5000), c.pos_active(7, 5000), c.pos_active(10, 5000)), (1, 7, 10), "nobody active: the rank");
        // ranks 4 and 9 were active at slot 1000, rank 6 at slot 3000
        c.act[3] = [1000, 0]; c.act[8] = [1000, 0]; c.act[5] = [3000, 900];
        // at slot 3001: active = 4, 6, 9 -> 4 is 1st, 6 2nd, 9 3rd; rank 1 is 4th, rank 5 is 7th (3 active + 4 inactive ahead), rank 10 is 10th
        assert_eq!([4u32, 6, 9, 1, 5, 10].map(|r| c.pos_active(r, 3001)), [1, 2, 3, 4, 7, 10]);
        // at slot 3000 rank 6's buy of slot 3000 does not count (earlier slots only), its one of slot 900 is within 4,200 slots
        assert_eq!(c.pos_active(6, 3000), 2);
        // at slot 5201 the buys of slot 1000 are 4,201 slots back: only rank 6 is active
        assert_eq!([4u32, 6, 9, 1].map(|r| c.pos_active(r, 5201)), [5, 1, 9, 2]);
    }

    /// THE PRELOAD: the builder's JSON; what is refused; the arm and acceptance verdicts
    #[test]
    fn preload_parse_and_verdict() {
        let (a, b) = (b58(&w(1)), b58(&w(2)));
        let good = format!(r#"{{"wf1_list":1,"rule":{{}},"built_unix":1795175556,"built_pkt":"11-20 04:52:36 PM PKT","slot":471726540,"slot_unix":1795175395,"hist_hours":287.5,
            "on":[{{"wallet":"{a}","rank":1,"t":15.3}},{{"wallet":"{b}","rank":2}}],"off":[{{"wallet":"x"}}],"ata":"...","hist":{{"{a}":[[1,2,0.5,"m",3],[4,5,0.1,"m",6]],"{b}":[[7,8,0.0,"n",9]]}},"src":[]}}"#);
        let p = preload_json(&good).unwrap();
        assert_eq!((p.list.clone(), p.built_unix, p.slot, p.slot_unix, p.hist_hours, p.dropped, p.scored, p.hist_wallets), (vec![w(1), w(2)], 1_795_175_556, 471_726_540, 1_795_175_395, 287.5, 1, 3, 2));
        for (bad, why) in [(good.replace("\"wf1_list\":1,", ""), "wf1_list"), (good.replace("\"wf1_list\":1", "\"wf1_list\":2"), "wf1_list"), (good.replace("\"on\":[", "\"onx\":["), "\"on\""),
            (good.replace("\"built_unix\":1795175556,", ""), "built_unix"), (good.replace(&a, "notakey"), "not a wallet"), (good.replace("\"rank\":2", "\"rank\":3"), "rank order"),
            (good.replace(&format!("{{\"wallet\":\"{b}\",\"rank\":2}}"), &format!("{{\"wallet\":\"{a}\",\"rank\":2}}")), "twice"), ("[1,2]".to_string(), "JSON"), ("{".to_string(), "JSON")] {
            let e = preload_json(&bad).unwrap_err();
            assert!(e.contains(why), "{why}: {e}");
        }
        // the verdicts: 2 wallets arm (the list is there, fresh) but are not accepted (< 60); a stale build does not arm
        let now = 1_795_175_556 + 600;
        let (arm, ok, why) = preload_verdict(&p, now);
        assert!(arm && !ok && why.len() == 1 && why[0].contains("2 wallets on"), "{why:?}");
        let full = Preload { list: (0..80u8).map(w).collect(), ..p.clone() };
        assert_eq!(preload_verdict(&full, now), (true, true, vec![]));
        assert_eq!(preload_verdict(&full, now + 31 * 60).1, false, "the last slot more than 30 min before the start");
        let (arm, ok, why) = preload_verdict(&full, 1_795_175_556 + 31 * 3600);
        assert!(!arm && !ok && why[0].contains("limit 30 h"));
        assert_eq!(preload_verdict(&Preload { list: vec![], ..full.clone() }, now).0, false);
        assert_eq!(preload_verdict(&Preload { hist_hours: 100.0, ..full.clone() }, now), (true, false, vec!["history 100 h (accept >= 120)".to_string()]));
        // the engine takes at most 80 wallets
        let c = Core::new(Params::V1, &(0..120u8).map(w).collect::<Vec<_>>());
        assert_eq!((c.list.len(), c.list[&w(79)], c.list.get(&w(80))), (80, 80, None));
    }
}
