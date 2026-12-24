// =====================================================================================================================
// dip90 SEER (ticker / keys / journal kind sr1): THE PURE CORE (no clock, no I/O but the bytes of the model / preload files).
// Research: ARMHUNT round 2 part B, arm "MOD-Q" (~/sniper-studies/sniper-armhunt-1222/round2_mod/out/FROZEN_MODELS.json; the
// input spec /home/it/sniper-data/dip90-build/seer/FEATURES_SPEC.md and its Python oracle tools/spec_impl.py; the research code
// src/scan2.py, scan3.py, scan4.py, ledger2.py, ledger3.py, round2_mod/src/scan3b.py, b_data.py, b_data_extra.py).
// The offline tools (the preload builder, the parity replay) are src/bin/sr1_replay.rs; the preload file is src/seer_pre.rs.
//
// WHAT IT IS. A frozen tree model (400 trees, 137 f32 inputs, score = the raw sum) scores the state of a followed token at the END
// of every slot in which it traded, when at least one holder could drop the price >= 12% alone (input np12 >= 1: a CANDIDATE).
// score >= threshold = ON. The window rules are round 1's COMMON rules (src/slotarm.rs), cap 3, limit 0.12 (a PRICE drop).
//
// THE INPUTS (`FEATURES`, the model's order), by source:
//   (a) the token's own state: ONE forward pass over its trade events (`Core::tx`), sampled after the last tx of a traded slot
//       (`Tok::sample`, at `Core::clock`): the research's exact arithmetic (f64 with the f32 casts, the window sums' f32 residue,
//       the list caps 256 / 256 / 256 / 512, the tie orders).
//   (b) the 7-day dump ledger (src/dumpled.rs, SHARED WITH BOUNCER): this core never owns or writes it; it takes `&Ledger` at
//       `tx` (the status read at a buy that leaves the wallet >= 2%) and at `clock` (the top-3 holders' ledgers at the sample slot,
//       and their prior-7-PKT-day sums, which are slot ranges of the same events). The glue must feed that ledger (BOUNCER's core
//       does: `bouncer::Core::tx` / `clock`) and call ITS clock before this core's.
//   (c) `Tables`: the r83 bot list (static), the dip-buyer day counts and flags, the creator history, the first slot of each PKT
//       day: from the PRELOAD (src/seer_pre.rs) and then counted by this core from the feed.
//   (d) the clock: `Core::clock(slot, t)` takes the unix time of the slot (the engine: its wall clock at the slot's first tx).
// LOOK-AHEAD: the research's `cr_nprev` used whole-tape knowledge ("this launch / creator ever trades"). Built here: the causal
//   version (the creator's earlier launches that have traded BY NOW, counted only once the creator wallet itself was seen as a
//   trade's user): `Creators`.
// TWO WINDOW TRACKS per token, both by src/slotarm.rs: `LOG` (ON = score >= thr[LOG], the frozen WIDE threshold: the
//   would-windows) and `LIVE` (ON = score >= thr[LIVE], the frozen CORE threshold: the windows that would arm live). Every Out
//   says its track; the caller answers a `Cand` with `open` or `deny` per track, as BOUNCER's core.
// BOUNDS: MAX_TOKENS tokens, MAX_WAL wallet states in all (a create past either is not taken: counted), MAX_WAL_TOK wallets and
//   MAX_ROWS window rows per token (past them the token stops giving states: counted). A token whose reserve chain broke keeps
//   only its chain (for the dip-buy counts): its state is freed.
// =====================================================================================================================
use crate::behind::{Ring, Tag, Tr};
use crate::dumpled::{self as dl, Ledger};
use crate::gbt::Ensemble;
use crate::slotarm::{self as sa, Step, Win};
use crate::tx::Pk;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeMap, VecDeque};

/// one pump trade event of a tx: BOUNCER's row (the glue builds one list for both arms)
pub use crate::bouncer::Row;

pub const NAME: &str = "SEER";
pub const KIND: &str = "sr1";
/// the model's inputs
pub const NF: usize = 137;
/// the frozen thresholds (FROZEN_MODELS.json): WIDE = the top 5% of the tune week's candidate states, CORE = the top 2%
pub const THR_WIDE: f64 = 0.0003680669760263;
pub const THR_CORE: f64 = 0.0007987704455935;
/// the two window tracks
pub const LOG: usize = 0;
pub const LIVE: usize = 1;
pub const TRACKS: [&str; 2] = ["log", "live"];

pub const MODEL_JSON: &str = include_str!("../testdata/dip90/m2r_EVQ.json");
pub const MODEL_SHA256: &str = "4b4069d89b4c7fc5055264c011deefc02ad81e012a949421857d2a88cbd8a2a2";
pub const MODEL_TAG: &str = "m2r_EVQ.json 4b4069d8 (400 trees, 137 inputs)";

pub const SUP: f64 = 1e15;
pub const T0: f64 = 1.073e15;
pub const K: f64 = 30e9 * 1.073e15;
pub const BREAK: f64 = 2e6;
pub const INIT_TOL: f64 = 1e6;
const P05: i64 = 5_000_000_000_000;
const P2: i64 = 20_000_000_000_000;
const P3: i64 = 30_000_000_000_000;
const P6: i64 = 60_000_000_000_000;
pub const H05_CAP: usize = 256;
pub const H2_CAP: usize = 256;
pub const LST_CAP: usize = 256;
pub const DIP_CAP: usize = 512;
pub const DUMP_RING: usize = 256;
/// PKT = UTC + 5 h
pub const TZ: f64 = 18_000.0;
/// the dip-buyer rule (scan4.py): a dip buy follows a tx that dropped the price >= 8%; flag 1 = 20 dip buys on 5 tokens, flag 2 =
/// 50 on 10, over the 7 PKT days before the day
pub const DIP_DROP: f64 = 0.08;
pub const DIP_N: [u32; 2] = [20, 50];
pub const DIP_M: [u32; 2] = [5, 10];
pub const DAYS_BACK: i64 = 7;

pub const MAX_TOKENS: usize = 60_000;
pub const MAX_WAL: usize = 4_000_000;
pub const MAX_WAL_TOK: usize = 100_000;
pub const MAX_ROWS: usize = 65_536;
pub const MAX_CREATORS: usize = 3_000_000;
pub const MAX_UNTRADED: usize = 400_000;
/// an untraded launch older than this many slots is forgotten (about a day)
pub const UNTRADED_KEEP: u64 = 420_000;

pub const FEATURES: [&str; NF] = [
    "age", "vsol", "ntx", "gap_prev", "w5_nb", "w5_ns", "w5_sb", "w5_ss", "w20_nb", "w20_ns", "w20_sb", "w20_ss", "w100_nb", "w100_ns", "w100_sb", "w100_ss",
    "nw5", "nw20", "nw100", "vmax100", "v5ago", "v20ago", "v100ago", "top1", "top2", "top3", "n1", "n3", "n6", "sum1", "cr_bal", "ins_max", "ins_sum", "trig_max",
    "below_max", "other_max", "top1_cls", "top1_hold_last", "top1_hold_first", "top1_mult", "top1_ns", "top1_nb", "top2_cls", "top2_hold_last", "top2_mult", "top2_ns",
    "bd100", "listed_hold", "nd5", "nd12", "since_dump5", "last_drop", "last_ratio", "n_res", "n_bounced", "since_dump12", "since_trig", "since_below", "since_bb1",
    "since_bb2", "since_cr_sell", "since_ins_sell", "since_sell6", "age_at_sell6", "since_hsell", "since_bigsell", "slot_nb", "slot_ns", "slot_net", "n_hold05",
    "dipbuy100", "np12", "np8", "top1_trig_since", "top3_cls", "top3_mult", "gA", "gB", "bad", "thin", "gA_age", "gA_first", "gA_n", "gA_sh", "gA_cnt", "gB_age",
    "gB_first", "gB_n", "gB_sh", "dba100", "dbb100", "dba_hold", "g50_o2", "g65_o2", "g50f_o2", "gn_o2", "gsh_o2", "gbadmax_o2", "gunk_o2", "g50_o3f3", "g50f_o3f3",
    "gn_o3f3", "gsh_o3f3", "dev0", "nins", "ins0", "cr_nprev", "hour", "pl1_n", "pl1_sh", "pl1_mb", "pl1_one", "pl2_n", "pl2_sh", "pl2_mb", "pl2_one", "pl3_n",
    "pl3_sh", "pl3_mb", "pl3_one", "t1_n", "t1_sh", "t1_nf", "t1_shr", "t1_mhold", "t1_clock", "t2_n", "t2_sh", "t2_nf", "t2_shr", "t2_mhold", "t2_clock", "t3_n",
    "t3_sh", "t3_nf", "t3_shr", "t3_mhold"];
/// the input index of `cr_nprev` (the one LOOK-AHEAD input of the research)
pub const X_CR_NPREV: usize = 106;

// ---------------------------------------------------------------------------------------------------------------------
// THE MODEL
// ---------------------------------------------------------------------------------------------------------------------
pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Clone, Debug)]
pub struct Model { ens: Ensemble, pub sha256: String, pub name: String, pub embedded: bool }
impl Model {
    /// THE EMBEDDED MODEL (its sha256 is checked: Err only if the build's file is not the frozen one)
    pub fn embedded() -> Result<Model, String> {
        let mut m = Model::from_bytes(MODEL_JSON.as_bytes(), MODEL_SHA256)?;
        m.embedded = true;
        Ok(m)
    }
    /// A MODEL FILE (`sr1_model` + `sr1_model_sha256`): refused unless its sha256 is `want_sha`, its feature list is the 137 names
    /// of `FEATURES` in this order, its trees load and its own self-test rows come out bit for bit
    pub fn from_bytes(b: &[u8], want_sha: &str) -> Result<Model, String> {
        let sha = sha256_hex(b);
        if !sha.eq_ignore_ascii_case(want_sha.trim()) { return Err(format!("sha256 is {sha} (wanted {})", want_sha.trim())); }
        let j: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
        if j["armhunt_model"].as_u64() != Some(2) { return Err("not an armhunt_model 2 file".into()); }
        let f = j["features"].as_array().ok_or("no \"features\"")?;
        if f.len() != NF || j["n_features"].as_u64() != Some(NF as u64) { return Err(format!("{} features (this engine computes {NF})", f.len())); }
        for (i, (a, b)) in f.iter().zip(FEATURES.iter()).enumerate() { if a.as_str() != Some(*b) { return Err(format!("feature {i} is {a} (this engine's input {i} is \"{b}\")")); } }
        if !j["kind"].as_str().is_some_and(|k| k.starts_with("regressor")) { return Err("not a regressor (prediction = raw)".into()); }
        let ens = Ensemble::from_json(&j, NF)?;
        let (rows, _, exact) = ens.selftest(&j["selftest"], 0.0, 1)?;
        if exact != rows { return Err(format!("the self test: {exact} of {rows} rows bit-identical")); }
        Ok(Model { ens, sha256: sha, name: j["name"].as_str().unwrap_or("").to_string(), embedded: false })
    }
    pub fn trees(&self) -> usize { self.ens.trees() }
    /// THE SCORE = the raw sum (f64)
    #[inline]
    pub fn score(&self, x: &[f32; NF]) -> f64 { self.ens.predict(x) }
}
/// ON, as the research applied a threshold: the score as f32 >= the threshold as f32
#[inline]
pub fn is_on(score: f64, thr: f64) -> bool { (score as f32) >= (thr as f32) }

// ---------------------------------------------------------------------------------------------------------------------
// THE CLOCK: PKT days and hours of a unix time (the research: floor((t + 18000) / 86400), floor(((t + 18000) mod 86400) / 3600))
// ---------------------------------------------------------------------------------------------------------------------
#[inline]
pub fn pkt_day(t: f64) -> i64 {
    let x = t + TZ;
    let mut d = (x / 86_400.0).floor();
    if d * 86_400.0 > x { d -= 1.0; } else if (d + 1.0) * 86_400.0 <= x { d += 1.0; }
    d as i64
}
#[inline]
pub fn pkt_hour(t: f64) -> i64 {
    let x = t + TZ;
    let m = x - pkt_day(t) as f64 * 86_400.0;
    let mut h = (m / 3_600.0).floor();
    if h * 3_600.0 > m { h -= 1.0; } else if (h + 1.0) * 3_600.0 <= m { h += 1.0; }
    (h as i64).clamp(0, 23)
}

/// the first slot of each PKT day the tables know (ascending); `cur` = the day of the newest clock
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Days { pub starts: Vec<(i64, u64)>, pub cur: i64 }
impl Days {
    pub fn start(&self, day: i64) -> Option<u64> { self.starts.iter().rev().find(|x| x.0 == day).map(|x| x.1) }
    /// a new day began at `slot`
    pub fn roll(&mut self, day: i64, slot: u64) {
        if self.starts.last().is_some_and(|l| l.0 >= day) { return; }
        self.starts.push((day, slot));
        self.cur = day;
        if self.starts.len() > 16 { let n = self.starts.len() - 16; self.starts.drain(..n); }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// THE TABLES (class c): the r83 list, the dip buyers, the creators, the days
// ---------------------------------------------------------------------------------------------------------------------
/// (wallet, token) -> one number (the "distinct tokens of a day" set)
#[inline]
pub fn pair_fp(w: &Pk, m: &Pk) -> u64 {
    use std::hash::Hasher;
    let mut h = rustc_hash::FxHasher::default();
    h.write(w); h.write(m);
    h.finish()
}

/// THE DIP BUYERS (scan4.py). A dip buy = a BUY event inside a tx that is not itself an 8% dump tx, on a token whose newest 8% dump
/// tx was in the same slot (before it) or the slot before. Per (wallet, PKT day): n = its dip buys, nm = the distinct tokens among
/// them that day. THE FLAG of a wallet for day D, from the days D-7 .. D-1 only: 2 if n7 >= 50 and m7 >= 10, else 1 if n7 >= 20
/// and m7 >= 5 (m7 = the sum of the daily distinct counts, as the research).
#[derive(Clone, Debug, Default)]
pub struct Dip {
    /// per wallet its (day, n, nm) cells, ascending days
    pub cells: FxHashMap<Pk, Vec<(i32, u32, u32)>>,
    /// the (wallet, token) pairs of the current day's dip buys
    pub today: FxHashSet<u64>,
    /// the flags of the current day
    pub flags: FxHashMap<Pk, u8>,
    pub day: i64,
    pub n_buys: u64,
    /// the wallets whose kept cells hold >= 20 dip buys: the only ones a day roll has to look at (a flag needs 20 in 7 days), so
    /// that the roll at PKT midnight is not a walk over every wallet (that walk was a 2 ms stall on the tape)
    pub heavy: FxHashSet<Pk>,
    /// per day the wallets that got a cell that day (oldest first), and the wallets whose oldest day left the 7-day window: their
    /// old cells are dropped a few wallets per clock call (`tick`), so that the table stays bounded without a walk at the roll
    pub by_day: VecDeque<(i64, Vec<Pk>)>,
    pub stale: Vec<Pk>,
}
impl Dip {
    /// one dip buy of `w` on `mint` on the current day
    pub fn add(&mut self, w: &Pk, mint: &Pk) {
        self.n_buys += 1;
        let d = self.day as i32;
        let lo = self.day - DAYS_BACK;
        let c = self.cells.entry(*w).or_default();
        if c.first().is_some_and(|f| (f.0 as i64) < lo) { c.retain(|x| (x.0 as i64) >= lo); }
        if c.last().is_none_or(|l| l.0 != d) {
            c.push((d, 0, 0));
            if self.by_day.back().is_none_or(|b| b.0 != self.day) { self.by_day.push_back((self.day, Vec::new())); }
            self.by_day.back_mut().unwrap().1.push(*w);
        }
        let l = c.last_mut().unwrap();
        l.1 += 1;
        if self.today.insert(pair_fp(w, mint)) { l.2 += 1; }
        if c.iter().map(|x| x.1).sum::<u32>() >= DIP_N[0] && !self.heavy.contains(w) { self.heavy.insert(*w); }
    }
    /// the flag of a wallet's cells for day `d`
    pub fn flag_of(c: &[(i32, u32, u32)], d: i64) -> u8 {
        let (mut n7, mut m7) = (0u32, 0u32);
        for x in c { if (x.0 as i64) < d && (x.0 as i64) >= d - DAYS_BACK { n7 += x.1; m7 += x.2; } }
        if n7 >= DIP_N[1] && m7 >= DIP_M[1] { 2 } else if n7 >= DIP_N[0] && m7 >= DIP_M[0] { 1 } else { 0 }
    }
    /// THE DAY ROLLS to `d`: the flags of day d from the cells of d-7 .. d-1 (only the `heavy` wallets can have one); the day's
    /// pair set starts empty. A wallet's cells older than d-7 leave at its next dip buy, or at the next `reflag`
    pub fn roll(&mut self, d: i64) {
        self.day = d;
        self.today.clear();
        self.flags.clear();
        let (cells, flags) = (&self.cells, &mut self.flags);
        self.heavy.retain(|w| {
            let Some(c) = cells.get(w) else { return false };
            let f = Dip::flag_of(c, d);
            if f > 0 { flags.insert(*w, f); }
            c.iter().filter(|x| (x.0 as i64) >= d - DAYS_BACK).map(|x| x.1).sum::<u32>() >= DIP_N[0]
        });
        while self.by_day.front().is_some_and(|f| f.0 < d - DAYS_BACK) { let (_, v) = self.by_day.pop_front().unwrap(); self.stale.extend(v); }
    }
    /// up to `n` wallets of the stale list lose their cells older than 7 days (a wallet with no cell left leaves the table)
    #[inline]
    pub fn tick(&mut self, n: usize) {
        if self.stale.is_empty() { return; }
        let lo = self.day - DAYS_BACK;
        for _ in 0..n {
            let Some(w) = self.stale.pop() else { break };
            if let Some(c) = self.cells.get_mut(&w) { c.retain(|x| (x.0 as i64) >= lo); if c.is_empty() { self.cells.remove(&w); } }
        }
    }
    /// the whole table again (after a preload changed the cells; a walk over every wallet: not for the hot path): the old cells
    /// leave, the heavy set and the flags of the current day are made anew
    pub fn reflag(&mut self) {
        let d = self.day;
        self.flags.clear();
        self.heavy.clear();
        self.stale.clear();
        let mut days: BTreeMap<i64, Vec<Pk>> = BTreeMap::new();
        let (flags, heavy) = (&mut self.flags, &mut self.heavy);
        self.cells.retain(|w, c| {
            c.retain(|x| (x.0 as i64) >= d - DAYS_BACK);
            let f = Dip::flag_of(c, d);
            if f > 0 { flags.insert(*w, f); }
            if c.iter().map(|x| x.1).sum::<u32>() >= DIP_N[0] { heavy.insert(*w); }
            for x in c.iter() { days.entry(x.0 as i64).or_default().push(*w); }
            !c.is_empty()
        });
        self.by_day = days.into_iter().collect();
    }
    #[inline]
    pub fn flag(&self, w: &Pk) -> u8 { if self.flags.is_empty() { 0 } else { self.flags.get(w).copied().unwrap_or(0) } }
}

/// one creator: `base` = its launches that had traded when the preload was made; `own` = the block positions of its launches
/// that traded since (ascending); `key` = the wallet itself was seen as a trade's user
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cr { pub base: u32, pub own: Vec<u64>, pub key: bool }
/// THE CREATOR HISTORY, causal (`cr_nprev`): a launch counts for its creator from its FIRST TRADE on; the count is read only when
/// the creator wallet was seen trading. (The research counted a launch if its mint traded anywhere on the whole tape.)
#[derive(Clone, Debug, Default)]
pub struct Creators {
    pub m: FxHashMap<Pk, Cr>,
    /// launches with no trade yet: mint -> (creator, position)
    pub untraded: FxHashMap<Pk, (Pk, u64)>,
    pub launches: u64, pub traded: u64, pub ovf: u64,
    /// the seed tool: the history was taken from an older file made at this slot; launches / first trades at or before it are
    /// already inside (0: everything counts)
    pub from: u64,
    /// the clock is past `from`
    pub on: bool,
}
/// a launch's block position as one number
#[inline]
pub fn pos_of(slot: u64, idx: u32) -> u64 { (slot << 20) | (idx.min(0xF_FFFF) as u64) }
impl Creators {
    /// EVERY pump create of the feed (a mayhem launch too)
    pub fn launch(&mut self, mint: &Pk, creator: &Pk, slot: u64, idx: u32) {
        if slot <= self.from { return; }
        if self.untraded.len() >= MAX_UNTRADED || (self.m.len() >= MAX_CREATORS && !self.m.contains_key(creator)) { self.ovf += 1; return; }
        self.launches += 1;
        self.m.entry(*creator).or_default();
        self.untraded.entry(*mint).or_insert((*creator, pos_of(slot, idx)));
    }
    /// the first trade of a launch (a call for a mint that is not waiting does nothing)
    #[inline]
    pub fn first_trade(&mut self, mint: &Pk) {
        if self.untraded.is_empty() || !self.on { return; }
        let Some((c, p)) = self.untraded.remove(mint) else { return };
        self.traded += 1;
        let v = &mut self.m.entry(c).or_default().own;
        match v.last() { Some(l) if *l > p => { let i = v.partition_point(|x| *x <= p); v.insert(i, p); } _ => v.push(p) }
    }
    /// a trade's user: a creator that trades has its key
    #[inline]
    pub fn seen(&mut self, user: &Pk) { if let Some(c) = self.m.get_mut(user) { c.key = true; } }
    /// the creator's launches before position `pos` that have traded by now (0 while the creator wallet was never seen trading)
    pub fn nprev(&self, creator: &Pk, pos: u64) -> u32 {
        let Some(c) = self.m.get(creator) else { return 0 };
        if !c.key { return 0; }
        c.base + c.own.partition_point(|x| *x < pos) as u32
    }
    /// untraded launches older than UNTRADED_KEEP leave
    pub fn prune(&mut self, slot: u64) {
        let lo = pos_of(slot.saturating_sub(UNTRADED_KEEP), 0);
        self.untraded.retain(|_, v| v.1 >= lo);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Tables {
    /// the r83 bot list (static)
    pub r83: FxHashSet<Pk>,
    pub days: Days,
    pub dip: Dip,
    pub cr: Creators,
    /// the preload's newest slot (0: no preload) and whether a preload was taken at all
    pub wm_slot: u64, pub loaded: bool,
    /// THE OFFLINE TOOLS ONLY (never the engine). The research's `pl*_mb` arithmetic: per wallet its f32 running sum of clipped
    /// bounces at the end of each PKT day it had an event (ascending); `sb` of days D-7 .. D-1 = running[<= D-1] - running[<= D-8]
    pub p7_cum: Option<FxHashMap<Pk, Vec<(i64, f32)>>>,
    /// THE OFFLINE TOOLS ONLY: the research's own `cr_nprev` per mint (its whole-tape rule), to measure the look-ahead's effect
    pub cr_over: Option<FxHashMap<Pk, u32>>,
}
impl Tables {
    /// room for `extra` more entries in every growing table, so that no table re-hashes (a stall of milliseconds on a big table)
    /// while the engine runs; called after a preload was taken
    pub fn reserve(&mut self, extra: usize) {
        self.cr.m.reserve(extra);
        self.cr.untraded.reserve(extra.min(1 << 16));
        self.dip.cells.reserve(extra.min(1 << 16));
        self.dip.today.reserve(extra.min(1 << 17));
        self.dip.flags.reserve(1 << 12);
    }
    /// the clock entered PKT day `d` at `slot`
    pub fn roll(&mut self, d: i64, slot: u64) {
        self.days.roll(d, slot);
        self.dip.roll(d);
    }
}

/// a wallet's dump events of the PKT days D-7 .. D-1 (the research's prior-day table P7), from the shared ledger
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct P7 { pub n: u32, pub b2: u32, pub one: u32, pub sb: f64, pub sh: f64 }
/// `short`: the day table does not reach back 7 days (the range then starts 7 days of slots before the day's first slot)
pub fn p7(led: &Ledger, days: &Days, cum: Option<&FxHashMap<Pk, Vec<(i64, f32)>>>, w: &Pk, day: i64, short: &mut u64) -> P7 {
    let Some(v) = led.get(w) else { return P7::default() };
    let Some(hi) = days.start(day) else { return P7::default() };
    let lo = match days.start(day - DAYS_BACK) { Some(s) => s, None => { *short += 1; hi.saturating_sub(dl::LOOK_BACK) } };
    let a = v.partition_point(|x| x.slot < lo);
    let b = v.partition_point(|x| x.slot < hi);
    let mut p = P7::default();
    for e in &v[a..b.max(a)] {
        p.n += 1;
        if e.fl & dl::O0 != 0 { p.b2 += 1; }
        if e.fl & dl::ONE != 0 { p.one += 1; }
        p.sb += (e.b32 as f64).clamp(-0.5, 0.5);
        p.sh += (e.hold.clamp(0, 2000)) as f64;
    }
    // the research's own arithmetic for the mean bounce (the tools): a difference of two f32 running sums
    if let Some(c) = cum.and_then(|c| c.get(w)) {
        let at = |d: i64| -> f64 { let i = c.partition_point(|x| x.0 <= d); if i == 0 { 0.0 } else { c[i - 1].1 as f64 } };
        p.sb = at(day - 1) - at(day - 1 - DAYS_BACK);
    }
    p
}

/// the three ledger statuses read at a buy (n as f32, share as f32): L1 all events / bounced, L2 all events / clean bounce
/// (bounced and not glued), L3 the fillable events / seat-26 bounce
#[inline]
pub fn stat3(led: &Ledger, w: &Pk, q: u64) -> [(f32, f32); 3] {
    let r = led.range(w, q);
    if r.is_empty() { return [(0.0, 0.0); 3]; }
    let (n, n3, o0, o2, o3) = counts(r);
    let sh = |g: u32, n: u32| if n > 0 { (g as f64 / n as f64) as f32 } else { 0.0 };
    [(n as f32, sh(o0, n)), (n as f32, sh(o2, n)), (n3 as f32, sh(o3, n3))]
}
/// (events, fillable events, bounced, clean bounced, seat-26 bounced) of a range of events
#[inline]
pub fn counts(r: &[dl::Ev]) -> (u32, u32, u32, u32, u32) {
    let (mut n3, mut o0, mut o2, mut o3) = (0u32, 0u32, 0u32, 0u32);
    for e in r {
        if e.fl & dl::O0 != 0 { o0 += 1; if e.fl & dl::GLUED == 0 { o2 += 1; } }
        if e.fl & dl::F3 != 0 { n3 += 1; if e.fl & dl::O3 != 0 { o3 += 1; } }
    }
    (r.len() as u32, n3, o0, o2, o3)
}

// ---------------------------------------------------------------------------------------------------------------------
// THE TOKEN STATE
// ---------------------------------------------------------------------------------------------------------------------
const F_CRE: u16 = 1;
const F_INS: u16 = 2;
const F_CLS: u16 = 4;
const F_TRIG: u16 = 8;
const F_BELOW: u16 = 16;
const F_LISTED: u16 = 32;
const F_H05: u16 = 64;
const F_H2: u16 = 128;
const F_LST: u16 = 256;
const F_DIP: u16 = 512;

/// one wallet on one token
#[derive(Clone, Copy, Debug)]
struct W {
    k: Pk,
    bal: i64, tok_in: i64, sol_in: f64,
    fb: u64, lb: u64, lt: u64, trig_s: u64,
    nbuy: u32, nsell: u32,
    /// the ledger statuses read at its last buy that left it >= 2%
    st: [(f32, f32); 3],
    fl: u16, dipflag: u8,
}
impl W {
    #[inline]
    fn cls(&self) -> f32 { if self.fl & F_CRE != 0 { 1.0 } else if self.fl & F_INS != 0 { 2.0 } else if self.fl & F_TRIG != 0 { 3.0 } else if self.fl & F_BELOW != 0 { 4.0 } else { 5.0 } }
}
const R_BUY: u8 = 1;
const R_NEW: u8 = 2;
const R_DIP: u8 = 4;
/// one event inside the 100-slot window
#[derive(Clone, Copy, Debug)]
struct RowW { slot: u64, vsol: u64, d32: f32, fl: u8 }
#[derive(Clone, Copy, Debug, Default)]
struct Acc { nb: i64, ns: i64, sb: f64, ss: f64, nw: i64 }
impl Acc {
    #[inline]
    fn leave(&mut self, r: &RowW) {
        if r.fl & R_BUY != 0 { self.nb -= 1; self.sb -= r.d32 as f64; } else { self.ns -= 1; self.ss += r.d32 as f64; }
        if r.fl & R_NEW != 0 { self.nw -= 1; }
    }
}
#[derive(Clone, Copy, Debug)]
struct DumpR { slot: u64, drop: f64, va: f64, vend: f64 }

/// what a sample hands back besides the inputs
#[derive(Clone, Copy, Debug, Default)]
struct Samp { cand: bool, np12: u32, top: [Option<Pk>; 3] }

struct Tok {
    cs: u64, pos: u64, cre: Pk,
    /// the reserve chain: unbroken from the initial curve
    full: bool,
    vb: f64, tb: f64, ntx: u32, prev_slot: i64,
    sl_nb: u32, sl_ns: u32, sl_v0: f64,
    c_trig: u64, c_below: u64, c_bb1: u64, c_bb2: u64, c_crs: u64, c_inss: u64, c_d5: u64, c_d12: u64, c_s6: u64, c_hs: u64, c_bs: u64, a_s6: i64,
    /// the newest 8% dump tx (the dip-buyer rule)
    c_d8: u64,
    nd5t: u32, nd12t: u32,
    ring: VecDeque<DumpR>,
    rows: VecDeque<RowW>, i5: usize, i20: usize,
    w5: Acc, w20: Acc, w100: Acc, ndip: i64,
    ago: [Option<u64>; 3],
    ix: FxHashMap<Pk, u32>, ws: Vec<W>,
    h05: Vec<u32>, h2: Vec<u32>, lst: Vec<u32>, dip: Vec<u32>,
    dev0: f32, nins: i32, ins0: f32,
    // the slot's last tx
    last: u64, last_idx: u32, vsol: u64, vtok: u64, fee: (u32, u32), dirty: bool,
    // the windows (per track), the paper's trades
    tring: Ring,
    win: [Option<SWin>; 2], cool: [u64; 2], skip: [Option<&'static str>; 2], pend: [bool; 2], pend_st: Option<Box<State>>,
}
impl Tok {
    fn new(cs: u64, idx: u32, cre: Pk) -> Tok {
        Tok { cs, pos: pos_of(cs, idx), cre, full: true, vb: 0.0, tb: 0.0, ntx: 0, prev_slot: -1, sl_nb: 0, sl_ns: 0, sl_v0: 0.0,
            c_trig: 0, c_below: 0, c_bb1: 0, c_bb2: 0, c_crs: 0, c_inss: 0, c_d5: 0, c_d12: 0, c_s6: 0, c_hs: 0, c_bs: 0, a_s6: 0, c_d8: 0, nd5t: 0, nd12t: 0,
            ring: VecDeque::new(), rows: VecDeque::new(), i5: 0, i20: 0, w5: Acc::default(), w20: Acc::default(), w100: Acc::default(), ndip: 0, ago: [None; 3],
            ix: FxHashMap::default(), ws: Vec::new(), h05: Vec::new(), h2: Vec::new(), lst: Vec::new(), dip: Vec::new(), dev0: 0.0, nins: 0, ins0: 0.0,
            last: 0, last_idx: 0, vsol: 0, vtok: 0, fee: (0, 0), dirty: false, tring: Ring::default(), win: [None, None], cool: [0; 2], skip: [None; 2], pend: [false; 2], pend_st: None }
    }
    /// the chain broke: no state any more; everything but the chain is freed. -> the wallet states freed
    fn shed(&mut self) -> usize {
        let n = self.ws.len();
        self.full = false;
        self.ix = FxHashMap::default(); self.ws = Vec::new(); self.h05 = Vec::new(); self.h2 = Vec::new(); self.lst = Vec::new(); self.dip = Vec::new();
        self.rows = VecDeque::new(); self.ring = VecDeque::new(); self.i5 = 0; self.i20 = 0;
        n
    }
    /// rows older than the windows leave (the window of W = the slots [sk - W, sk])
    #[inline]
    fn expire(&mut self, sk: u64) {
        while self.i5 < self.rows.len() && self.rows[self.i5].slot + 5 < sk { let r = self.rows[self.i5]; self.w5.leave(&r); self.ago[0] = Some(r.vsol); self.i5 += 1; }
        while self.i20 < self.rows.len() && self.rows[self.i20].slot + 20 < sk { let r = self.rows[self.i20]; self.w20.leave(&r); self.ago[1] = Some(r.vsol); self.i20 += 1; }
        while self.rows.front().is_some_and(|r| r.slot + 100 < sk) { self.pop100(); }
    }
    #[inline]
    fn pop100(&mut self) {
        let r = self.rows.pop_front().unwrap();
        // a row forced out early (the row cap) leaves the shorter windows too
        if self.i5 == 0 { self.w5.leave(&r); self.ago[0] = Some(r.vsol); } else { self.i5 -= 1; }
        if self.i20 == 0 { self.w20.leave(&r); self.ago[1] = Some(r.vsol); } else { self.i20 -= 1; }
        self.w100.leave(&r);
        if r.fl & R_DIP != 0 { self.ndip -= 1; }
        self.ago[2] = Some(r.vsol);
    }

    /// THE SAMPLE: the state after the last tx of slot `sk` (spec sections 3.4 - 3.6, 4, 5). The holder lists are compacted on
    /// every sample; the 137 inputs are written only for a candidate (np12 >= 1). `t`: the unix time of slot sk
    fn sample(&mut self, mint: &Pk, sk: u64, t: f64, led: &Ledger, tb: &Tables, x: &mut [f32; NF], p7_short: &mut u64) -> Samp {
        let (va, ta) = (self.vb, self.tb);
        // ---- the >= 0.5% holders
        let (mut t1, mut t2, mut t3) = (0f64, 0f64, 0f64);
        let (mut h1, mut h2, mut h3): (Option<u32>, Option<u32>, Option<u32>) = (None, None, None);
        let (mut n1, mut n3, mut n6, mut np12, mut np8) = (0u32, 0u32, 0u32, 0u32, 0u32);
        let (mut sum1, mut crb, mut insm, mut inss, mut trm, mut blm, mut otm, mut lhp) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
        let mut keep = 0usize;
        for q in 0..self.h05.len() {
            let h = self.h05[q];
            let w = &mut self.ws[h as usize];
            if w.bal < P05 { w.fl &= !F_H05; continue; }
            self.h05[keep] = h; keep += 1;
            let pc = (w.bal as f64 / SUP) * 100.0;
            if w.fl & F_CRE != 0 { crb = pc; }
            else if w.fl & F_INS != 0 { inss += pc; if pc > insm { insm = pc; } }
            else if w.fl & F_TRIG != 0 { if pc > trm { trm = pc; } }
            else if w.fl & F_BELOW != 0 { if pc > blm { blm = pc; } }
            else if pc > otm { otm = pc; }
            if w.fl & F_LISTED != 0 { lhp += pc; }
            if pc > t1 { t3 = t2; h3 = h2; t2 = t1; h2 = h1; t1 = pc; h1 = Some(h); }
            else if pc > t2 { t3 = t2; h3 = h2; t2 = pc; h2 = Some(h); }
            else if pc > t3 { t3 = pc; h3 = Some(h); }
            if pc >= 1.0 { n1 += 1; sum1 += pc; }
            if pc >= 3.0 { n3 += 1; }
            if pc >= 6.0 { n6 += 1; }
            let qq = ta / (ta + w.bal as f64);
            let pot = 1.0 - qq * qq;
            if pot >= 0.12 { np12 += 1; }
            if pot >= 0.08 { np8 += 1; }
        }
        self.h05.truncate(keep);
        // ---- the >= 2% holders with their ledger statuses
        let (mut ga, mut gb, mut bad, mut thin) = (0f32, 0f32, 0f32, 0f32);
        let mut ga_cnt = 0u32;
        let (mut ha, mut hb): (Option<u32>, Option<u32>) = (None, None);
        // per ledger tag (o2, o3f3): g50, g65, g50f, gn, gsh, gbad, gunk, the f64 top
        let mut g50 = [0f32; 2]; let mut g65 = [0f32; 2]; let mut g50f = [-1f32; 2]; let mut gn = [0f32; 2]; let mut gsh = [0f32; 2]; let mut gbd = [0f32; 2]; let mut gunk = [0f32; 2];
        let mut top = [0f64; 2];
        keep = 0;
        for q in 0..self.h2.len() {
            let h = self.h2[q];
            let w = &mut self.ws[h as usize];
            if w.bal < P2 { w.fl &= !F_H2; continue; }
            self.h2[keep] = h; keep += 1;
            let pc = (w.bal as f64 / SUP) * 100.0;
            let (n, sh) = (w.st[0].0 as f64, w.st[0].1 as f64);
            if n >= 3.0 && sh >= 0.5 {
                if pc > ga as f64 { ga = pc as f32; ha = Some(h); }
                if pc >= 3.0 { ga_cnt += 1; }
            }
            if n >= 3.0 && sh >= 0.65 && pc > gb as f64 { gb = pc as f32; hb = Some(h); }
            if n >= 3.0 && sh < 0.2 && pc > bad as f64 { bad = pc as f32; }
            if n < 3.0 && pc > thin as f64 { thin = pc as f32; }
            for k in 0..2 {
                let (n, sh) = (w.st[k + 1].0 as f64, w.st[k + 1].1 as f64);
                if n >= 3.0 {
                    if sh >= 0.50 && pc > g50[k] as f64 { g50[k] = pc as f32; g50f[k] = (sk as i64 - w.fb as i64) as f32; }
                    if sh >= 0.65 && pc > g65[k] as f64 { g65[k] = pc as f32; }
                    if pc > top[k] { top[k] = pc; gn[k] = w.st[k + 1].0; gsh[k] = w.st[k + 1].1; }
                    // the STORED research column (the one the model was trained and tested on) is share < 0.2
                    if sh < 0.2 && pc > gbd[k] as f64 { gbd[k] = pc as f32; }
                } else if pc > gunk[k] as f64 { gunk[k] = pc as f32; }
            }
        }
        self.h2.truncate(keep);
        let top3 = [h1, h2, h3];
        let mut out = Samp { cand: np12 >= 1, np12, top: [None; 3] };
        if !out.cand { return out; }
        for (q, h) in top3.iter().enumerate() { out.top[q] = h.map(|h| self.ws[h as usize].k); }

        // ---- the 137 inputs
        let sl = |c: u64| -> f32 { if c > 0 { (sk as i64 - c as i64) as f32 } else { -1.0 } };
        x[0] = (sk as i64 - self.cs as i64) as f32;
        x[1] = (va / 1e9) as f32;
        x[2] = self.ntx as f32;
        x[3] = if self.prev_slot >= 0 { (sk as i64 - self.prev_slot) as f32 } else { -1.0 };
        for (o, a) in [(4usize, &self.w5), (8, &self.w20), (12, &self.w100)] { x[o] = a.nb as f32; x[o + 1] = a.ns as f32; x[o + 2] = (a.sb / 1e9) as f32; x[o + 3] = (a.ss / 1e9) as f32; }
        x[16] = self.w5.nw as f32; x[17] = self.w20.nw as f32; x[18] = self.w100.nw as f32;
        let mut vmax = va;
        for r in &self.rows { let v = r.vsol as f64; if v > vmax { vmax = v; } }
        x[19] = (vmax / 1e9) as f32;
        for q in 0..3 { x[20 + q] = (self.ago[q].map_or(30e9, |v| v as f64) / 1e9) as f32; }
        x[23] = t1 as f32; x[24] = t2 as f32; x[25] = t3 as f32; x[26] = n1 as f32; x[27] = n3 as f32; x[28] = n6 as f32; x[29] = sum1 as f32;
        x[30] = crb as f32; x[31] = insm as f32; x[32] = inss as f32; x[33] = trm as f32; x[34] = blm as f32; x[35] = otm as f32;
        let pr = va / ta;
        let mult = |w: &W| -> f32 { if w.tok_in > 0 && w.sol_in > 0.0 { (pr / (w.sol_in / w.tok_in as f64)) as f32 } else { 0.0 } };
        match h1 {
            Some(h) => { let w = &self.ws[h as usize]; x[36] = w.cls(); x[37] = sl(w.lb); x[38] = sl(w.fb); x[39] = mult(w); x[40] = w.nsell as f32; x[41] = w.nbuy as f32; x[73] = if w.fl & F_TRIG != 0 { (sk as i64 - w.trig_s as i64) as f32 } else { -1.0 }; }
            None => { x[36] = 0.0; x[37] = -1.0; x[38] = 0.0; x[39] = 0.0; x[40] = 0.0; x[41] = 0.0; x[73] = -1.0; }
        }
        match h2 {
            Some(h) => { let w = &self.ws[h as usize]; x[42] = w.cls(); x[43] = sl(w.lb); x[44] = mult(w); x[45] = w.nsell as f32; }
            None => { x[42] = 0.0; x[43] = -1.0; x[44] = 0.0; x[45] = 0.0; }
        }
        match h3 { Some(h) => { let w = &self.ws[h as usize]; x[74] = w.cls(); x[75] = mult(w); } None => { x[74] = 0.0; x[75] = 0.0; } }
        let lo100 = sk.saturating_sub(100);
        x[46] = self.lst.iter().filter(|h| self.ws[**h as usize].lt >= lo100).count() as f32;
        x[47] = lhp as f32;
        let (mut nres, mut nbo) = (0u32, 0u32);
        for d in &self.ring { if sk >= d.slot + 2 { nres += 1; if d.vend / d.va - 1.0 >= 0.016 { nbo += 1; } } }
        x[48] = self.nd5t as f32; x[49] = self.nd12t as f32; x[50] = sl(self.c_d5);
        match self.ring.back() { Some(d) => { x[51] = d.drop as f32; x[52] = if sk >= d.slot + 2 { (d.vend / d.va - 1.0) as f32 } else { -9.0 }; } None => { x[51] = 0.0; x[52] = -9.0; } }
        x[53] = nres as f32; x[54] = nbo as f32; x[55] = sl(self.c_d12);
        x[56] = sl(self.c_trig); x[57] = sl(self.c_below); x[58] = sl(self.c_bb1); x[59] = sl(self.c_bb2); x[60] = sl(self.c_crs); x[61] = sl(self.c_inss);
        x[62] = sl(self.c_s6); x[63] = if self.c_s6 > 0 { self.a_s6 as f32 } else { -1.0 }; x[64] = sl(self.c_hs); x[65] = sl(self.c_bs);
        x[66] = self.sl_nb as f32; x[67] = self.sl_ns as f32; x[68] = ((va - self.sl_v0) / 1e9) as f32; x[69] = self.h05.len() as f32; x[70] = self.ndip as f32;
        x[71] = np12 as f32; x[72] = np8 as f32;
        x[76] = ga; x[77] = gb; x[78] = bad; x[79] = thin;
        match ha { Some(h) => { let w = &self.ws[h as usize]; x[80] = (sk as i64 - w.lb as i64) as f32; x[81] = (sk as i64 - w.fb as i64) as f32; x[82] = w.st[0].0; x[83] = w.st[0].1; } None => { x[80] = -1.0; x[81] = -1.0; x[82] = 0.0; x[83] = 0.0; } }
        x[84] = ga_cnt as f32;
        match hb { Some(h) => { let w = &self.ws[h as usize]; x[85] = (sk as i64 - w.lb as i64) as f32; x[86] = (sk as i64 - w.fb as i64) as f32; x[87] = w.st[0].0; x[88] = w.st[0].1; } None => { x[85] = -1.0; x[86] = -1.0; x[87] = 0.0; x[88] = 0.0; } }
        // the own dip-buyer list
        let (mut da, mut db, mut dh) = (0u32, 0u32, 0f32);
        for h in &self.dip {
            let w = &self.ws[*h as usize];
            if w.lt >= lo100 { da += 1; if w.dipflag >= 2 { db += 1; } }
            if w.bal > 0 { dh = (dh as f64 + w.bal as f64 / 1e13) as f32; }
        }
        x[89] = da as f32; x[90] = db as f32; x[91] = dh;
        x[92] = g50[0]; x[93] = g65[0]; x[94] = g50f[0]; x[95] = gn[0]; x[96] = gsh[0]; x[97] = gbd[0]; x[98] = gunk[0];
        x[99] = g50[1]; x[100] = g50f[1]; x[101] = gn[1]; x[102] = gsh[1];
        x[103] = self.dev0; x[104] = self.nins as f32; x[105] = self.ins0;
        x[X_CR_NPREV] = match tb.cr_over.as_ref() { Some(o) => o.get(mint).copied().unwrap_or(0), None => tb.cr.nprev(&self.cre, self.pos) } as f32;
        x[107] = pkt_hour(t) as f32;
        let day = pkt_day(t);
        for q in 0..3 {
            let (bq, eq) = (108 + 4 * q, 120 + 6 * q);
            let mut mh = -1f64;
            match top3[q] {
                None => { x[bq] = 0.0; x[bq + 1] = -1.0; x[bq + 2] = -1.0; x[bq + 3] = -1.0; x[eq] = 0.0; x[eq + 1] = -1.0; x[eq + 2] = 0.0; x[eq + 3] = -1.0; x[eq + 4] = -1.0; }
                Some(h) => {
                    let k = self.ws[h as usize].k;
                    let p = p7(led, &tb.days, tb.p7_cum.as_ref(), &k, day, p7_short);
                    let n = p.n as f64;
                    x[bq] = p.n as f32;
                    if p.n > 0 { x[bq + 1] = (p.b2 as f64 / n) as f32; x[bq + 2] = (p.sb / n) as f32; x[bq + 3] = (p.one as f64 / n) as f32; mh = p.sh / n; }
                    else { x[bq + 1] = -1.0; x[bq + 2] = -1.0; x[bq + 3] = -1.0; }
                    let (n1_, n3_, o0, _, o3) = counts(led.range(&k, sk));
                    x[eq] = n1_ as f32; x[eq + 1] = if n1_ > 0 { (o0 as f64 / n1_ as f64) as f32 } else { -1.0 };
                    x[eq + 2] = n3_ as f32; x[eq + 3] = if n3_ > 0 { (o3 as f64 / n3_ as f64) as f32 } else { -1.0 };
                    x[eq + 4] = mh as f32;
                }
            }
            if q < 2 {
                let hold = x[if q == 0 { 37 } else { 43 }] as f64;
                x[eq + 5] = if mh > 0.0 && hold >= 0.0 { (hold / mh.max(1.0)) as f32 } else { -1.0 };
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// THE ARM
// ---------------------------------------------------------------------------------------------------------------------
/// the arm's values (the engine's hot keys): thr[LOG] = sr1_log_thr, thr[LIVE] = sr1_thr
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params { pub thr: [f64; 2], pub cap: u64, pub limit: f64, pub cooldown: u64 }
impl Default for Params { fn default() -> Params { Params { thr: [THR_WIDE, THR_CORE], cap: 3, limit: 0.12, cooldown: 2 } } }

/// a candidate state that is ON on at least one track
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// the traded slot and the block index of its last tx
    pub slot: u64, pub idx: u32,
    pub score: f64,
    /// ON per track (the thresholds in force: an open window's own, else the arm's)
    pub on: [bool; 2],
    pub np12: u32,
    /// the token's age (slots) and the three largest holders (None: none)
    pub age: u64, pub top: [Option<Pk>; 3],
    /// the curve after the slot's last tx, its last event's fee bps
    pub vsol: u64, pub vtok: u64, pub fbps: u32, pub cbps: u32,
    /// the 137 inputs
    pub x: [f32; NF],
}

/// a window's own part: its track, the values it was opened with, its first and best score, its states at / above thr[LIVE] (a
/// LOG window that would have armed live has core_states > 0), where its paper's reference starts
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WX { pub tr: usize, pub p: Params, pub score0: f64, pub score_max: f64, pub score_last: f64, pub core_states: u32, pub reset: (u64, u32) }
pub type SWin = Win<WX>;

/// a would-fill inside a window (BOUNCER's paper, dip90 part 4): a sell tx after which the price is <= (1 - limit) x the highest
/// price a try that can still land was signed at. `single`: this one tx dropped the price >= limit (the research's dip); else a slide
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub mint: Pk, pub tr: usize, pub w: u64, pub slot: u64, pub idx: u32, pub seller: Pk, pub drop: f64, pub cum_drop: f64, pub single: bool, pub sold_pct: f32,
    pub behind: Tag,
    pub vpre: u64, pub vpost: u64,
    /// the seller's ledger (events, bounced) at the dump's slot
    pub seller_n: u32, pub seller_b: u32,
    /// the window's decision slot, its newest ON state, the newest ON state at or before slot - 2, the research's lag-2 "caught"
    pub open_slot: u64, pub st1: u64, pub st2: Option<u64>, pub lag2: bool,
    pub nth: u32,
    /// the window's newest state's score
    pub score: f64,
}

#[derive(Debug)]
pub enum Out {
    /// an ON state with no window on this track: answer `open` or `deny`
    Cand { mint: Pk, tr: usize, st: Box<State> },
    /// an open window's state is ON again
    Stay { mint: Pk, tr: usize, id: u64, st: Box<State>, en_slot: u64 },
    End { mint: Pk, tr: usize, win: SWin, why: &'static str, slot: u64 },
    Paper(Paper),
}

/// dip93 (BOTH): what the core decided at the end of one traded slot of a token, whatever it was: `score` NaN = not a candidate state (nobody
/// can drop the price 12% alone) or no whole chain from the create: OFF, but it decides (it ends the ON state before it)
#[derive(Clone, Copy, Debug)]
pub struct Dec { pub mint: Pk, pub slot: u64, pub score: f64 }
/// a tracked token's curve after its newest trade (dip93)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tail { pub slot: u64, pub idx: u32, pub vsol: u64, pub vtok: u64, pub fbps: u32, pub cbps: u32, pub full: bool, pub created: u64 }

/// the offline tools: every candidate state
#[derive(Clone, Debug)]
pub struct Sample { pub mint: Pk, pub slot: u64, pub idx: u32, pub score: f64, pub np12: u32, pub top: [Option<Pk>; 3], pub x: [f32; NF] }

#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub creates: u64, pub txs: u64, pub rows: u64, pub states: u64, pub cands: u64, pub on: [u64; 2], pub pend: [u64; 2], pub windows: [u64; 2], pub stays: [u64; 2],
    pub ends: [BTreeMap<&'static str, u64>; 2], pub papers: [u64; 2], pub papers_single: [u64; 2], pub papers_lag2: [u64; 2], pub cool: [u64; 2],
    pub breaks: u64, pub init_bad: u64, pub late: u64, pub untracked: u64, pub reads: u64, pub dip_buys: u64, pub day_rolls: u64, pub p7_short: u64,
    /// bounds (max_wal_tok: the most wallets one token held)
    pub max_wal_tok: u64, pub ovf_tokens: u64, pub ovf_wal_tok: u64, pub ovf_rows: u64, pub ovf_h05: u64, pub ovf_h2: u64, pub ovf_lst: u64, pub ovf_dip: u64,
}

pub struct Core {
    pub p: Params,
    pub model: Model,
    pub tables: Tables,
    pub user: Pk,
    /// the newest slot of the clock and its unix time
    pub clock: u64, pub clock_t: f64,
    /// boxed, and the map sized for MAX_TOKENS at the start: the map never re-hashes and never moves a token's state (a re-hash
    /// of 14,000 tokens of 1 KB each was a 14 ms stall on the tape)
    toks: FxHashMap<Pk, Box<Tok>>,
    dirty: Vec<Pk>,
    open: [FxHashSet<Pk>; 2],
    wid: u64,
    wal_total: usize,
    pub n: Cnt,
    /// the offline tools: every candidate state (None: not kept; the engine never keeps it)
    pub trace: Option<Vec<Sample>>,
    /// the offline tools: what became of a token (mint, code, slot): 1 tracked from its create, 2 its first trade is not at the
    /// initial curve, 3 its reserve chain broke, 4 the wallet cap, 7 dropped (the detector left it), 8 forgotten at `retire` (the
    /// caller no longer follows it); the driver adds 5 (a mayhem launch), 6 (a create the detector does not follow) and 9 (the
    /// detector's non-standard-curve rule excluded it)
    pub fate: Option<Vec<(Pk, u8, u64)>>,
    /// dip93: every traded slot's decision since the caller took them last (None, the default: not kept)
    pub decs: Option<Vec<Dec>>,
}

impl Core {
    pub fn new(user: Pk, p: Params, model: Model, tables: Tables) -> Core {
        let mut toks: FxHashMap<Pk, Box<Tok>> = FxHashMap::default();
        toks.reserve(MAX_TOKENS + 1);
        // room in the growing tables: none of them re-hashes while the engine runs (a re-hash of the creator table was a 15 ms stall)
        let mut tables = tables;
        tables.reserve(1 << 18);
        Core { p, model, tables, user, clock: 0, clock_t: 0.0, toks, dirty: Vec::with_capacity(4096), open: [FxHashSet::default(), FxHashSet::default()], wid: 0, wal_total: 0, n: Cnt::default(), trace: None, fate: None, decs: None }
    }
    pub fn tokens(&self) -> usize { self.toks.len() }
    /// the wallet states held in all (the bound's count)
    pub fn wallets(&self) -> usize { self.wal_total }
    pub fn open_windows(&self, tr: usize) -> usize { self.open[tr].len() }
    pub fn tracked(&self, mint: &Pk) -> bool { self.toks.contains_key(mint) }
    /// dip93: the token's curve after its newest trade (None: not tracked, or no trade yet)
    pub fn tail(&self, mint: &Pk) -> Option<Tail> { self.toks.get(mint).filter(|t| t.ntx > 0).map(|t| Tail { slot: t.last, idx: t.last_idx, vsol: t.vsol, vtok: t.vtok, fbps: t.fee.0, cbps: t.fee.1, full: t.full, created: t.cs }) }
    pub fn window(&self, mint: &Pk, tr: usize) -> Option<&SWin> { self.toks.get(mint).and_then(|t| t.win[tr].as_ref()) }
    /// the token's chain is unbroken from the initial curve
    pub fn full(&self, mint: &Pk) -> Option<bool> { self.toks.get(mint).map(|t| t.full) }
    /// a wallet's balance and first-buy slot on a token (the tests)
    pub fn bal(&self, mint: &Pk, w: &Pk) -> (i64, u64) { self.toks.get(mint).and_then(|t| t.ix.get(w).map(|i| &t.ws[*i as usize])).map_or((0, 0), |x| (x.bal, x.fb)) }

    /// EVERY PUMP CREATE of the feed (a mayhem launch too: the creator history counts it). `followed`: the detector follows the
    /// token from here (never a mayhem launch): its state is kept
    pub fn create(&mut self, mint: Pk, slot: u64, idx: u32, creator: Pk, followed: bool) {
        self.tables.cr.launch(&mint, &creator, slot, idx);
        if !followed || self.toks.contains_key(&mint) { return; }
        if self.toks.len() >= MAX_TOKENS || self.wal_total >= MAX_WAL { self.n.ovf_tokens += 1; return; }
        self.n.creates += 1;
        if let Some(f) = self.fate.as_mut() { f.push((mint, 1, slot)); }
        self.toks.insert(mint, Box::new(Tok::new(slot, idx, creator)));
    }
    /// A TRADE EVENT on a token that is NOT tracked (a mayhem launch, a token the detector does not follow): the creator history only
    #[inline]
    pub fn other(&mut self, mint: &Pk, user: &Pk) {
        self.tables.cr.first_trade(mint);
        self.tables.cr.seen(user);
    }

    /// ONE TX's trade events on one tracked token (`rows` in the tx's order), at (slot, block index). `led`: the shared dump
    /// ledger (read only: the status of a buyer that this buy leaves at >= 2% of supply)
    pub fn tx(&mut self, mint: &Pk, slot: u64, idx: u32, rows: &[Row], led: &Ledger, out: &mut Vec<Out>) {
        if rows.is_empty() { return; }
        let Core { toks, tables, n, dirty, clock, user, wal_total, fate, .. } = self;
        let Some(t) = toks.get_mut(mint) else { n.untracked += 1; for r in rows { tables.cr.first_trade(mint); tables.cr.seen(&r.user); } return };
        n.txs += 1; n.rows += rows.len() as u64;
        if slot < *clock { n.late += 1; }
        let sk = slot;
        let (r0, re) = (&rows[0], &rows[rows.len() - 1]);
        let tb0 = if r0.buy { r0.vtok as f64 + r0.tok as f64 } else { r0.vtok as f64 - r0.tok as f64 };
        if t.ntx == 0 {
            tables.cr.first_trade(mint);
            t.tb = tb0; t.vb = K / tb0; t.sl_v0 = t.vb;
            if (tb0 - T0).abs() >= INIT_TOL { n.init_bad += 1; *wal_total -= t.shed(); if let Some(f) = fate.as_mut() { f.push((*mint, 2, slot)); } }
        } else if (tb0 - t.tb).abs() > BREAK && t.full {
            n.breaks += 1;
            *wal_total -= t.shed();
            if let Some(f) = fate.as_mut() { f.push((*mint, 3, slot)); }
        }
        let (va, ta) = (re.vsol as f64, re.vtok as f64);
        let dtok = ta - t.tb;
        let drop = 1.0 - (va / ta) / (t.vb / t.tb);
        // the dip-buyer rule (every followed token, a broken chain too): an 8% dump tx; else its buys within a slot of the last one
        let isd8 = drop >= DIP_DROP && ta > t.tb;
        if isd8 { t.c_d8 = sk; }
        let dip8 = !isd8 && t.c_d8 > 0 && sk <= t.c_d8 + 1;
        if !t.full {
            // only the chain and the dip buys
            for r in rows { if dip8 && r.buy { tables.dip.add(&r.user, mint); n.dip_buys += 1; } tables.cr.seen(&r.user); }
            t.vb = va; t.tb = ta; t.ntx += 1;
            if slot >= t.last { t.last = slot; t.last_idx = idx; t.vsol = re.vsol; t.vtok = re.vtok; t.fee = (re.fbps, re.cbps); }
            if !t.dirty { t.dirty = true; dirty.push(*mint); }
            return;
        }
        t.expire(sk);
        let isd = drop >= 0.05 && dtok > 0.0;
        if isd {
            if t.ring.len() == DUMP_RING { t.ring.pop_front(); }
            t.ring.push_back(DumpR { slot: sk, drop, va, vend: va });
            t.nd5t += 1; t.c_d5 = sk;
            if drop >= 0.12 { t.nd12t += 1; t.c_d12 = sk; }
        }
        // THE PAPER (as BOUNCER's): the price this tx leaves against the highest price a try that can still land was signed at
        let (p_pre, p_post) = (t.vb / t.tb, va / ta);
        let mut paper: [Option<f64>; 2] = [None, None];
        if dtok > 0.0 && p_pre > 0.0 {
            for tr in 0..2 {
                if let Some(w) = t.win[tr].as_ref() {
                    let from = w.x.reset.max((w.armed_slot, 0));
                    let hi = t.tring.max_since(from, slot, idx).map_or(p_pre, |h| h.max(p_pre));
                    let cum = 1.0 - p_post / hi;
                    if cum >= w.limit { paper[tr] = Some(cum); }
                }
            }
        }
        // the tx's events: the paper's ring, then the state
        let (mut pv, mut pt) = (t.vb, t.tb);
        for r in rows {
            let (v1, t1) = (r.vsol as f64, r.vtok as f64);
            if pt > 0.0 && t1 > 0.0 { t.tring.push(Tr { slot, idx, user: r.user, buy: r.buy, sol: (pv - v1).abs() as u64, p0: pv / pt, p1: v1 / t1 }); }
            pv = v1; pt = t1;
        }
        for tr in 0..2 {
            let (Some(cum), Some(w)) = (paper[tr], t.win[tr].as_mut()) else { continue };
            w.papers += 1;
            w.x.reset = (slot, idx);
            let single = drop >= w.limit;
            let (st1, st2, lag2) = w.caught(slot);
            let (sn, sb) = led.look0(&re.user, slot);
            n.papers[tr] += 1; if single { n.papers_single[tr] += 1; if lag2 { n.papers_lag2[tr] += 1; } }
            out.push(Out::Paper(Paper { mint: *mint, tr, w: w.id, slot, idx, seller: re.user, drop, cum_drop: cum, single, sold_pct: (dtok / SUP * 100.0) as f32,
                behind: t.tring.tag(slot, idx + 1, p_post, user), vpre: t.vb as u64, vpost: re.vsol, seller_n: sn, seller_b: sb, open_slot: w.open_slot, st1, st2, lag2, nth: w.papers, score: w.x.score_last }));
        }
        let day_flags = !tables.dip.flags.is_empty();
        let mut pv = t.vb;
        for r in rows {
            let h = match t.ix.get(&r.user) {
                Some(h) => *h,
                None => {
                    if t.ws.len() >= MAX_WAL_TOK { n.ovf_wal_tok += 1; *wal_total -= t.shed(); if let Some(f) = fate.as_mut() { f.push((*mint, 4, slot)); } break; }
                    let h = t.ws.len() as u32;
                    t.ws.push(W { k: r.user, bal: 0, tok_in: 0, sol_in: 0.0, fb: 0, lb: 0, lt: 0, trig_s: 0, nbuy: 0, nsell: 0, st: [(0.0, 0.0); 3], fl: if tables.r83.contains(&r.user) { F_LISTED } else { 0 }, dipflag: 0 });
                    t.ix.insert(r.user, h);
                    *wal_total += 1;
                    if t.ws.len() as u64 > n.max_wal_tok { n.max_wal_tok = t.ws.len() as u64; }
                    tables.cr.seen(&r.user);
                    h
                }
            };
            let w = &mut t.ws[h as usize];
            let xv = r.vsol as f64;
            let d = xv - pv;
            let a = r.tok as i64;
            let mut rf = 0u8;
            if r.buy {
                rf |= R_BUY;
                let new_wallet = w.nbuy == 0 && w.nsell == 0;
                let dipbuy = t.c_d5 > 0 && sk <= t.c_d5 + 1 && !isd;
                if new_wallet { rf |= R_NEW; }
                if dipbuy { rf |= R_DIP; }
                w.bal += a; w.tok_in += a; w.sol_in += d; w.nbuy += 1; w.lb = sk;
                if w.fb == 0 { w.fb = sk; }
                if r.user == t.cre { w.fl |= F_CRE; } else if sk == t.cs { w.fl |= F_INS; }
                if sk == t.cs {
                    if w.fl & F_CRE != 0 { t.dev0 = ((w.bal as f64 / SUP) * 100.0) as f32; }
                    else { t.nins += 1; t.ins0 = (t.ins0 as f64 + (a as f64 / SUP) * 100.0) as f32; }
                }
                if w.fl & F_CLS == 0 && xv < 100e9 {
                    if w.fl & (F_CRE | F_INS) != 0 { w.fl |= F_CLS; }
                    else if w.bal >= P3 {
                        w.fl |= F_CLS;
                        if w.bal >= P6 { w.fl |= F_TRIG; w.trig_s = sk; t.c_trig = sk; } else { w.fl |= F_BELOW; t.c_below = sk; }
                    }
                }
                if d >= 1e9 { t.c_bb1 = sk; }
                if d >= 2e9 { t.c_bb2 = sk; }
                for acc in [&mut t.w5, &mut t.w20, &mut t.w100] { acc.nb += 1; acc.sb += d; if new_wallet { acc.nw += 1; } }
                if dipbuy { t.ndip += 1; }
                t.sl_nb += 1;
                if w.bal >= P2 { w.st = stat3(led, &r.user, sk); n.reads += 1; }
                if dip8 { tables.dip.add(&r.user, mint); n.dip_buys += 1; }
            } else {
                if w.bal >= P3 { t.c_hs = sk; }
                if w.fl & F_CRE != 0 { t.c_crs = sk; } else if w.fl & F_INS != 0 { t.c_inss = sk; }
                if a >= P6 { t.c_s6 = sk; t.a_s6 = sk as i64 - t.cs as i64; }
                if pv - xv >= 0.5e9 { t.c_bs = sk; }
                w.bal -= a; w.nsell += 1;
                for acc in [&mut t.w5, &mut t.w20, &mut t.w100] { acc.ns += 1; acc.ss += pv - xv; }
                t.sl_ns += 1;
            }
            w.lt = sk;
            if w.bal >= P05 && w.fl & F_H05 == 0 { if t.h05.len() < H05_CAP { t.h05.push(h); w.fl |= F_H05; } else { n.ovf_h05 += 1; } }
            if w.bal >= P2 && w.fl & F_H2 == 0 { if t.h2.len() < H2_CAP { t.h2.push(h); w.fl |= F_H2; } else { n.ovf_h2 += 1; } }
            if w.fl & F_LISTED != 0 && w.fl & F_LST == 0 { if t.lst.len() < LST_CAP { t.lst.push(h); w.fl |= F_LST; } else { n.ovf_lst += 1; } }
            if day_flags {
                let f = tables.dip.flag(&r.user);
                if f > 0 { w.dipflag = f; if w.fl & F_DIP == 0 { if t.dip.len() < DIP_CAP { t.dip.push(h); w.fl |= F_DIP; } else { n.ovf_dip += 1; } } }
            }
            if t.rows.len() >= MAX_ROWS { n.ovf_rows += 1; t.pop100(); }
            t.rows.push_back(RowW { slot: sk, vsol: r.vsol, d32: d as f32, fl: rf });
            pv = xv;
        }
        if t.full {
            // the newest dumps' reserve at the end of their slot + 1
            let nr = t.ring.len();
            for q in (0..nr).rev() {
                if t.ring[q].slot + 1 < sk { break; }
                if !(isd && q == nr - 1) { t.ring[q].vend = va; }
            }
        }
        t.vb = va; t.tb = ta; t.ntx += 1;
        if slot >= t.last { t.last = slot; t.last_idx = idx; t.vsol = re.vsol; t.vtok = re.vtok; t.fee = (re.fbps, re.cbps); }
        if !t.dirty { t.dirty = true; dirty.push(*mint); }
    }

    /// THE SLOT CLOCK reached `slot` (the first executed pump tx of a newer slot, BEFORE its own events are fed; AFTER the shared
    /// ledger's own clock): every token that traded since the last call gets its state (its inputs, its score, its windows); the
    /// windows past their last slot lapse; a new PKT day rolls the day tables. `t` = the unix time of `slot` (seconds)
    pub fn clock(&mut self, slot: u64, t: f64, led: &Ledger, out: &mut Vec<Out>) {
        if slot <= self.clock { return; }
        let t_prev = if self.clock == 0 { t } else { self.clock_t };
        if self.clock == 0 && self.tables.days.cur < pkt_day(t) { self.tables.roll(pkt_day(t), slot); self.n.day_rolls += 1; }
        self.clock = slot;
        self.tables.cr.on = slot > self.tables.cr.from;
        let dirty = std::mem::take(&mut self.dirty);
        for m in &dirty { self.eval(m, t_prev, led, out); }
        self.clock_t = t;
        let d = pkt_day(t);
        if d > self.tables.days.cur { self.tables.roll(d, slot); self.n.day_rolls += 1; }
        self.tables.dip.tick(16);
        for tr in 0..2 {
            if self.open[tr].is_empty() { continue; }
            let mut lapsed: Vec<(u64, Pk)> = self.open[tr].iter().filter_map(|m| self.toks.get(m).and_then(|t| t.win[tr].as_ref()).filter(|w| slot > w.en_slot()).map(|w| (w.en_slot(), *m))).collect();
            lapsed.sort();
            for (en, m) in lapsed { self.end_at(&m, tr, sa::END_LAPSED, en, out); }
        }
    }

    /// the state of a token at the end of its last traded slot (time `t`), and what it means for its windows
    fn eval(&mut self, m: &Pk, t: f64, led: &Ledger, out: &mut Vec<Out>) {
        let (clock, def) = (self.clock, self.p);
        let Core { toks, tables, model, n, open, trace, decs, .. } = self;
        let Some(tk) = toks.get_mut(m) else { return };
        tk.dirty = false;
        let l = tk.last;
        let mut dec = f64::NAN;
        let mut st: Option<Box<State>> = None;
        let mut on = [false; 2];
        if tk.full {
            n.states += 1;
            let mut x = [0f32; NF];
            let s = tk.sample(m, l, t, led, tables, &mut x, &mut n.p7_short);
            if s.cand {
                n.cands += 1;
                let score = model.score(&x);
                dec = score;
                for tr in 0..2 { on[tr] = is_on(score, tk.win[tr].as_ref().map_or(def.thr[tr], |w| w.x.p.thr[tr])); if on[tr] { n.on[tr] += 1; } }
                if let Some(tv) = trace.as_mut() { tv.push(Sample { mint: *m, slot: l, idx: tk.last_idx, score, np12: s.np12, top: s.top, x }); }
                if on[0] || on[1] {
                    st = Some(Box::new(State { slot: l, idx: tk.last_idx, score, on, np12: s.np12, age: l.saturating_sub(tk.cs), top: s.top, vsol: tk.vsol, vtok: tk.vtok, fbps: tk.fee.0, cbps: tk.fee.1, x }));
                }
            }
        }
        if let Some(d) = decs.as_mut() { d.push(Dec { mint: *m, slot: l, score: dec }); }
        // the slot is over
        tk.prev_slot = l as i64; tk.sl_nb = 0; tk.sl_ns = 0; tk.sl_v0 = tk.vb;
        tk.pend_st = None;
        for tr in 0..2 {
            let p = tk.win[tr].as_ref().map_or(def, |w| w.x.p);
            let step = sa::step(&mut tk.win[tr], tk.cool[tr], l, on[tr]);
            let mut cand = false;
            match step {
                Step::Idle => { tk.skip[tr] = None; tk.pend[tr] = false; }
                Step::Cool => { n.cool[tr] += 1; tk.pend[tr] = false; }
                Step::Cand => cand = true,
                Step::Stay => {
                    let (w, s) = (tk.win[tr].as_mut().unwrap(), st.as_ref().unwrap());
                    w.x.score_last = s.score; if s.score > w.x.score_max { w.x.score_max = s.score; }
                    if is_on(s.score, w.x.p.thr[LIVE]) { w.x.core_states += 1; }
                    n.stays[tr] += 1;
                    out.push(Out::Stay { mint: *m, tr, id: w.id, st: s.clone(), en_slot: w.en_slot() });
                }
                Step::End { win, why, slot, then_cand, then_cool } => {
                    open[tr].remove(m);
                    *n.ends[tr].entry(why).or_default() += 1;
                    tk.skip[tr] = None; tk.pend[tr] = false;
                    out.push(Out::End { mint: *m, tr, win, why, slot });
                    if then_cool { n.cool[tr] += 1; }
                    // a state after a lapse is judged by the arm's own threshold again
                    cand = then_cand && st.as_ref().is_some_and(|s| is_on(s.score, def.thr[tr]));
                }
            }
            // a candidate only while a window opened now would still be armed
            if cand {
                let s = st.as_ref().unwrap();
                if clock <= s.slot + p.cap { n.pend[tr] += 1; tk.pend[tr] = true; out.push(Out::Cand { mint: *m, tr, st: s.clone() }); } else { tk.pend[tr] = false; }
            }
        }
        if tk.pend[0] || tk.pend[1] { tk.pend_st = st; }
    }

    /// the token's ON state that waits for the caller's answer on a track (None: none, or a window opened now would be past its
    /// last slot)
    pub fn pending(&self, mint: &Pk, tr: usize) -> Option<&State> {
        let t = self.toks.get(mint)?;
        if t.win[tr].is_some() || !t.pend[tr] { return None; }
        t.pend_st.as_deref().filter(|s| self.clock <= s.slot + self.p.cap)
    }
    /// OPEN a window of a track on the token's waiting ON state (the values in force now)
    pub fn open(&mut self, mint: &Pk, tr: usize) -> Option<SWin> {
        let (p, clock) = (self.p, self.clock);
        let t = self.toks.get_mut(mint)?;
        if t.win[tr].is_some() || !t.pend[tr] { return None; }
        t.pend[tr] = false;
        let s = t.pend_st.as_deref()?;
        if clock > s.slot + p.cap { return None; }
        self.wid += 1;
        let w = sa::open(self.wid, s.slot, s.idx, clock, p.cap, p.limit, WX { tr, p, score0: s.score, score_max: s.score, score_last: s.score, core_states: is_on(s.score, p.thr[LIVE]) as u32, reset: (clock, 0) });
        t.win[tr] = Some(w.clone()); t.skip[tr] = None;
        self.open[tr].insert(*mint);
        self.n.windows[tr] += 1;
        Some(w)
    }
    /// NOT opened, why. `keep`: the state keeps waiting (the caller asks again). -> true when this reason is new for the token's
    /// present run of ON states on this track (one skip record per reason)
    pub fn deny(&mut self, mint: &Pk, tr: usize, why: &'static str, keep: bool) -> bool {
        let Some(t) = self.toks.get_mut(mint) else { return false };
        if !keep { t.pend[tr] = false; }
        if t.skip[tr] == Some(why) { return false; }
        t.skip[tr] = Some(why);
        true
    }
    fn end_at(&mut self, mint: &Pk, tr: usize, why: &'static str, slot: u64, out: &mut Vec<Out>) -> bool {
        let Some(t) = self.toks.get_mut(mint) else { return false };
        let Some(win) = t.win[tr].take() else { return false };
        t.skip[tr] = None; t.pend[tr] = false;
        self.open[tr].remove(mint);
        *self.n.ends[tr].entry(why).or_default() += 1;
        out.push(Out::End { mint: *mint, tr, win, why, slot });
        true
    }
    /// the caller ends the token's window of a track now ("superseded", "stopped", ...)
    pub fn end(&mut self, mint: &Pk, tr: usize, why: &'static str, out: &mut Vec<Out>) -> bool { let c = self.clock; self.end_at(mint, tr, why, c, out) }
    /// A FILL at `slot` ends the track's window; no new window of that track on a state at or before slot + cooldown
    pub fn filled(&mut self, mint: &Pk, tr: usize, slot: u64, out: &mut Vec<Out>) -> bool {
        let cd = self.toks.get(mint).and_then(|t| t.win[tr].as_ref()).map_or(self.p.cooldown, |w| w.x.p.cooldown);
        let r = self.end_at(mint, tr, sa::END_FILLED, slot, out);
        if let Some(t) = self.toks.get_mut(mint) { t.cool[tr] = t.cool[tr].max(slot + cd); }
        r
    }
    /// every open window of a track ends (the stop, the mode leaving)
    pub fn end_all(&mut self, tr: usize, why: &'static str, out: &mut Vec<Out>) {
        let mut ms: Vec<Pk> = self.open[tr].iter().copied().collect();
        ms.sort();
        for m in ms { self.end(&m, tr, why, out); }
    }
    /// the token left the detector: its windows end "token_gone", its state goes
    pub fn drop_mint(&mut self, mint: &Pk, out: &mut Vec<Out>) {
        if !self.toks.contains_key(mint) { return; }
        for tr in 0..2 { self.end(mint, tr, sa::END_GONE, out); }
        if let Some(t) = self.toks.remove(mint) { self.wal_total -= t.ws.len(); }
        let c = self.clock;
        if let Some(f) = self.fate.as_mut() { f.push((*mint, 7, c)); }
    }
    /// forget the tokens the caller no longer follows (a token with a window or an unread slot is kept); the creator history's
    /// old untraded launches leave. -> the tokens forgotten
    pub fn retire(&mut self, keep: impl Fn(&Pk) -> bool) -> usize {
        let n0 = self.toks.len();
        let mut freed = 0usize;
        let (clock, fate) = (self.clock, &mut self.fate);
        self.toks.retain(|m, t| { let k = t.win[0].is_some() || t.win[1].is_some() || t.dirty || keep(m); if !k { freed += t.ws.len(); if let Some(f) = fate.as_mut() { f.push((*m, 8, clock)); } } k });
        self.wal_total -= freed;
        self.tables.cr.prune(self.clock);
        n0 - self.toks.len()
    }
}

#[cfg(test)]
#[path = "seer_tests.rs"]
mod seer_tests;
