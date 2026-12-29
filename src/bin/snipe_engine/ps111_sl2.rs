// =====================================================================================================================
// dip111 SELLER2 ("sl2", 28 Dec 2026): THE SECOND SCORE. At the end of slot s-2 one model (trees over 156 inputs) says for each of the three biggest holders of every
// coin 3 to 300 slots old how likely a try behind HIS sale in slot s is filled and what a filled one is worth; the best coins over a bar are what the tries of slot s
// wait for on chain, as SELLER's. SELLER's own picks (both of its models) stand first in the ranking. This file scores, ranks and logs: it signs nothing and sends
// nothing. THE SENDING PART is ps112_sl2live.rs.
// The pure core (it runs in the tape tool too, src/bin/sl2_replay.rs): src/seller.rs (143 inputs, wallets' records), src/seller2.rs (the 13 of others' tries),
// src/seller2_model.rs (the model file), src/seller2_pick.rs (the table file, the ranking), src/seller2_book.rs (a slot's offers, the paper), src/seller2_pre.rs.
//
// ITS OWN THREAD ("sl2-core", below the main loop's priority). The feed comes over SELLER's thread ("sl1-core", there while either arm is on): SELLER works on a tx, a
// try, a slot first, then it is handed on, and SELLER never waits for this arm: a full queue loses the tx for this arm alone (counted; a hole). This arm judges a slot
// only once SELLER has closed it (its own picks come with that word). Each arm has its own coins, records, balances and clock state; either runs without the other.
// A panic in here ends this arm alone.
// Files are read by a thread of their own ("sl2-load") and taken over between two slots; the copies for a save are made right behind a slot and written there too.
//
// KEYS (the ledger control file; no "sl2" key = the engine without it, byte for byte). A value that is refused leaves the one in force; a file that is no JSON changes
// nothing; every change is one line old -> new:
//   sl2 off | log | live (ps112_sl2live.rs says what live needs)
//   sl2_model + sl2_model_sha256 (SL2M: trees and bin edges) · sl2_table + sl2_table_sha256 (JSON: which outputs, the bands, SELLER's own picks) ·
//   sl2_state + sl2_state_sha256 (SL2S: the wallets as triers) · sl2_state_y + sl2_state_y_sha256 (SL1S: the wallets as traders; or the word "seller": taken from the
//   running SELLER, no gap) · sl2_state_from newest | files (newest, the default: the arm's own save if it is newer than the control file's) · sl2_max_age_h 24 (of the
//   two start files; over 2 h old: a warning) · sl2_model_age_h 0 (0: not asked; else the model's head must say its last slot)
//     every file needs its sha256; one with another content, too old or with other inputs is refused aloud and THE OLD ONE STAYS; a model and a table that are changed
//     together are taken together or not at all; the start files count at the arm's next start
//   sl2_save (a path prefix: .sl1s and .sl2s are written every sl2_save_min 30 and at the end; absent = never) · sl2_grace_ms 10 · sl2_grace2_ms 25 · sl2_ours [..]
//   THE NUMBERS THAT MAY STAND OVER THE TABLE'S: sl2_bar · sl2_limit · sl2_share · sl2_size (each a number, or "table", the default) · sl2_size_max 0.49 (wins over all)
//   sl2_order seller | score: SELLER's own picks stand first (the default) or by their score beside the others
//   sl2_own leave | take | off: SELLER's own picks in the ranking: leave (the default) = they keep their place and SELLER buys them (on log: nobody does); take = this
//     arm buys them, with SELLER's settings, while SELLER is not live; off = they are not in the ranking
//   sl2_place 40 (the paper's place behind the sale) · sl2_log_bar 0.010 and sl2_log_share 0.0625: this share of the rows over that score which were not picked is
//     written with its inputs too · sl2_log_mb 120: MB a day of such inputs at most (0: none), the rest is counted
// RECORDS: sl2_file (a file loaded / refused / written, a hole), sl2_load (each minute: what a live arm wanted, would have sent, was held back by), sl2_pick (every offer: its 156 inputs as "x", base64 of f32 little endian, their hash, score, bar,
// limit, size, whether SELLER's own pick stands before it), sl2_row (the sample), sl2_would_fill (27 slots later), sl2_tries (each 256 slots: others' tries told in
// time, told after the slot was judged, by slot), sl2_status + "SL2 status:" each minute; run_end "dip111_seller2"; the filter state part "dip111_seller2".
// =====================================================================================================================
use super::ps100_sl1::{Ker, SIn, STx};
pub use super::ps111_keys::*;
use super::ps117_fcst::{AskF, Cl, FMode, Fcst, F};
use super::ps118_sl3::{self as p3, Cl3, Notes3, G, P3};
use super::ps55_mh1::{Kv, M3};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::feeds::TryTx;
use arbx::seller::two::book::{Desk, OwnPick, Pick2, Would2};
use arbx::seller::two::load::{Cap, Load};
use arbx::seller::two::{self, model::Model2, pick::{No, Table}, Two, Wts, NF2};
use arbx::seller::{self as sl, Core, Named, Wallets};
use arbx::seller_both::Real;
use arbx::seller_pre;
use std::collections::BTreeMap;

const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: u64 = 60_000_000_000;
const FILES_EVERY: u64 = 30_000_000_000;
const AHEAD: u32 = 150;
const SILENT: u32 = 25;
const SLOT_H: f64 = 0.216 / 3600.0;
/// a slot's length as the run's start read it from the chain (400 ms = the word it has before that: then 216)
pub fn slot_us() -> u64 { match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 | 400_000 => 216_000, u => u } }
/// start files older than this at the start: said aloud (REPLAY, 26 Dec: 20 minutes old 97 % of the picks are the same, 2 h 95 %, 11 h 88 %)
pub const START_OLD_H: f64 = 2.0;
/// a pick's inputs in the journal, a sampled row's record (bytes)
const X_BYTES: f64 = 840.0;
const ROW_BYTES: f64 = 1_100.0;
/// the coins of this many slots must have been seen from their birth before a pick is worth money (the inputs look that far back)
pub const WARM: u32 = 300;
/// the others' tries are told slot by slot in blocks of this many, this many slots after the block's last one
const BLOCK: u32 = 256;
const BLOCK_WAIT: u32 = 16;

// ---------------------------------------------------------------------------------------------------------------- the files
/// what the loader is asked for: the files that are to change, and the start files with (if "seller") the running SELLER's records and their last slot
struct Want { model: Option<Fl>, table: Option<Fl>, start: Option<(Fl, Fl, Option<(Wallets, u32)>)>, /// the arm's own save (its path prefix), if it may be a start file
    save: Option<String>, own: Vec<Pk>, at: u32, age_h: f64, model_age_h: f64 }
pub struct Start { pub core: Core, pub two: Two, pub slot: (u32, u32), pub n: (usize, usize), pub mb: usize, /// where the two came from: (word, path); what of the own save was refused
    pub from: [(&'static str, String); 2], pub not: Vec<String> }
#[derive(Default)]
struct Got { model: Option<(Fl, Result<Model2, String>)>, table: Option<(Fl, Result<Table, String>)>, start: Option<(&'static str, Result<Box<Start>, String>)>, ms: f64 }
pub(super) fn gap_h(at: u32, slot: u32) -> f64 { (at.saturating_sub(slot) as f64 * SLOT_H * 1e4).round() / 1e4 }
pub(super) fn age_err(at: u32, slot: u32, max: f64, key: &str) -> Option<String> {
    if at == 0 { return Some("the chain's slot is not known yet".into()); }
    if slot > at { return Some(format!("its last slot {slot} is ahead of the chain's {at}")); }
    let g = gap_h(at, slot);
    (g > max).then(|| format!("{g:.1} h old ({key} {max})"))
}
/// a file's bytes, only with the sha256 the control file says
pub(super) fn read_sha(f: &Fl, key: &str) -> Result<(String, Vec<u8>), String> {
    let p = f.path.clone().ok_or_else(|| format!("no \"{key}\""))?;
    let want = f.sha.as_ref().ok_or_else(|| format!("no \"{key}_sha256\""))?;
    let b = std::fs::read(&p).map_err(|e| format!("{p}: {e}"))?;
    let h = two::model::sha_hex(&b);
    if h != *want { return Err(format!("{p}: sha256 {}.., the control file says {}..", &h[..12], &want[..12])); }
    Ok((p, b))
}
/// the last slot a start file says in its head (both kinds are laid out alike)
pub(super) fn head_slot(p: &str) -> Option<u32> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut b = [0u8; 12]; f.read_exact(&mut b).ok()?;
    let n = u32::from_le_bytes(b[8..].try_into().unwrap()) as usize;
    if n > 1 << 20 { return None; }
    let mut h = vec![0u8; n]; f.read_exact(&mut h).ok()?;
    serde_json::from_slice::<serde_json::Value>(&h).ok()?["slot"].as_u64().map(|s| s as u32)
}
/// THE ARM'S OWN SAVE: "<sl2_save>.json", written behind both files: [traders, triers] with their last slots. None: there is none
#[allow(clippy::type_complexity)]
fn own_save(p: &str) -> Result<Option<[(Fl, u32); 2]>, String> {
    let l = format!("{p}.json");
    let b = match std::fs::read(&l) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) => return Err(format!("{l}: {e}")) };
    let j: serde_json::Value = serde_json::from_slice(&b).map_err(|e| format!("{l}: {e}"))?;
    let g = |k: &str, e: &str| -> Result<(Fl, u32), String> { let x = &j[k]; Ok((Fl { path: Some(format!("{p}.{e}")), sha: Some(x["sha256"].as_str().ok_or(format!("{l}: no sha256 of {k}"))?.to_string()) }, x["slot"].as_u64().ok_or(format!("{l}: no slot of {k}"))? as u32)) };
    Ok(Some([g("traders", "sl1s")?, g("triers", "sl2s")?]))
}
fn load(w: Want) -> Got {
    let t0 = Instant::now();
    let model = w.model.map(|f| {
        let r = read_sha(&f, "sl2_model").and_then(|(p, b)| Model2::from_bytes(&b, f.sha.as_deref(), &two::input_names2()).map_err(|e| format!("{p}: {e}"))).and_then(|m| {
            if w.model_age_h > 0.0 { let s = m.head["slot"].as_u64().ok_or("its head does not say its last slot (\"sl2_model_age_h\" asks for it)")? as u32; if let Some(e) = age_err(w.at, s, w.model_age_h, "sl2_model_age_h") { return Err(e); } }
            Ok(m)
        });
        (f, r)
    });
    let table = w.table.map(|f| { let r = read_sha(&f, "sl2_table").and_then(|(p, b)| Table::from_bytes(&b, f.sha.as_deref()).map_err(|e| format!("{p}: {e}"))); (f, r) });
    let start = w.start.map(|(s, y, seller)| {
        let two = |what: &'static str, r: Result<Box<Start>, String>| (what, r);
        // THE NEWEST FILE OF EACH KIND: the control file's, or the arm's own save (its list says the slot and the sha256 of both)
        let mut not = Vec::new();
        let own = w.save.as_ref().and_then(|p| match own_save(p) { Ok(x) => x, Err(e) => { not.push(e); None } });
        let pick = |k: usize, f: &Fl| -> (&'static str, Fl) { match own.as_ref() { Some(o) if f.path.as_ref().and_then(|p| head_slot(p)).is_none_or(|s| o[k].1 > s) => ("own save", o[k].0.clone()), _ => ("control file", f.clone()) } };
        let get = |k: usize, f: &Fl, key: &str| { let (word, g) = pick(k, f); let r = read_sha(&g, key).map(|(p, _)| p); match (word, r) {
            // (its own save is damaged: the control file's)
            ("own save", Err(e)) => (Some(e), "control file", read_sha(f, key).map(|x| x.0)), (w, r) => (None, w, r) } };
        let (bad, word2, p2) = get(1, &s, "sl2_state"); not.extend(bad);
        let (wts, s2, p2) = match p2.and_then(|p| two::pre::load(&p, 1 << 18).map(|x| (x, p))).and_then(|((w2, slot, _), p)| match age_err(w.at, slot, w.age_h, "sl2_max_age_h") { Some(e) => Err(e), None => Ok((w2, slot, p)) }) { Ok(x) => x, Err(e) => return two("state", Err(e)) };
        let (wl, s1, from1) = match seller {
            Some(x) => (x.0, x.1, ("seller", "seller".to_string())),
            None => { let (bad, word1, p1) = get(0, &y, "sl2_state_y"); not.extend(bad);
                match p1.and_then(|p| seller_pre::load(&p, 1 << 20).map(|x| (x, p))).and_then(|((w1, h), p)| match age_err(w.at, h.slot, w.age_h, "sl2_max_age_h") { Some(e) => Err(e), None => Ok((w1, h.slot, (word1, p))) }) { Ok(x) => x, Err(e) => return two("state_y", Err(e)) } }
        };
        let (n, mb) = ((wl.len(), wts.len()), (wl.bytes() + wts.bytes()) >> 20);
        let mut core = Core::new(None, wl, &w.own, true);
        core.keep_x = Some(Vec::new());
        two("start", Ok(Box::new(Start { core, two: Two::new(wts, &w.own), slot: (s1, s2), n, mb, from: [from1, (word2, p2)], not })))
    });
    Got { model, table, start, ms: t0.elapsed().as_secs_f64() * 1e3 }
}

// ---------------------------------------------------------------------------------------------------------------- the thread's side
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said2 { pub live: bool, pub held: bool, pub why: Option<String> }
/// what the main loop and the arm's kernel share
#[derive(Default)]
pub struct Sh2 { pub tap_drop: AtomicU64, pub closed: AtomicU64, /// from this slot on the picks count (0: the files are not there yet)
    pub warm: AtomicU64, pub ready: AtomicBool, pub dead: AtomicBool, /// the sending part wants the offers; they wait here for the main loop: a slot's, best first
    pub want: AtomicBool, /// THE LOAD: what the sender has now (the main loop writes it); the slots in which another arm had an armed window; the others' tries by slot (slot << 16 | tries)
    /// (want_y: the arm waits for a copy of SELLER's records)
    pub want_y: AtomicBool, pub cap: Mutex<Option<Cap>>, pub cap_new: AtomicBool, pub armed: Ring64, pub others: Ring64, pub picks: Mutex<Vec<(Vec<Pick2>, u64)>>, pub n_picks: std::sync::atomic::AtomicUsize, pub state: Mutex<Said2>, /// dip112: what the live gate says of the offers' launches
    pub launch: super::ps115_launch::Ask, /// dip114: SELLER 3's notes: the launches they ask about, their state (nothing of the sending part is reachable from it)
    pub s3: Arc<p3::Sh3> }
/// 64 slots of numbers the main loop leaves for the arm's thread (slot << 16 | n; 27 slots later they are still there)
pub struct Ring64([AtomicU64; 64]);
impl Default for Ring64 { fn default() -> Ring64 { Ring64(std::array::from_fn(|_| AtomicU64::new(0))) } }
impl Ring64 {
    pub fn add(&self, slot: u64, n: u64) { let c = &self.0[slot as usize % 64]; let v = c.load(Ordering::Relaxed); c.store(if v >> 16 == slot { v + n } else { slot << 16 | n }, Ordering::Relaxed); }
    pub fn get(&self, slot: u64) -> u64 { let v = self.0[slot as usize % 64].load(Ordering::Relaxed); if v >> 16 == slot { v & 0xffff } else { 0 } }
}
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub tx: u64, pub trades: u64, pub creates: u64, pub tries: u64, pub tries_twice: u64, pub tries_other: u64, pub tries_many: u64, pub bad_slot: u64, pub forced: u64, pub holes: u64, pub saves: u64, pub save_errs: u64, pub closed: u64, pub closed_late: u64, pub swaps: u64, pub refused: u64, pub rows_logged: u64, pub no_room: u64,
    /// others' tries on a coin 0 to 300 slots old / on anything else: told in time, told after the slot was judged; those by how late (`LATE_MS`)
    pub in_time: [u64; 2], pub late: [u64; 2], pub late_ms: [[u64; 7]; 2] }
pub const LATE_MS: [u64; 6] = [10, 25, 50, 100, 200, 500];
fn r9(x: f64) -> f64 { (x * 1e9).round() / 1e9 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
pub const LEAD: [&str; 4] = ["bam", "harmonic", "jito", "rest"];
/// the study's four kinds of leader (its fees are by them)
pub fn lead_kind(slot: u64) -> u8 { match crate::lat::leader_of(slot).map(|l| crate::lat::class(&l.1)) { Some("bam") => 0, Some("harmonic") => 1, Some("jito") => 2, _ => 3 } }

/// SELLER AS SELLER2'S THREAD KNOWS IT: the last slot SELLER has closed, and SELLER's own picks by the slot they are for. None: SELLER does not run
#[derive(Clone, Debug, Default)]
pub struct Side { pub closed: u32, pub own: std::collections::VecDeque<(u32, Vec<OwnPick>)> }
pub type Told = (u32, Vec<(u32, Vec<OwnPick>)>);
impl Side {
    pub fn hear(&mut self, t: Told) { self.closed = t.0; self.own.extend(t.1); while self.own.front().is_some_and(|x| x.0 + 8 < t.0) { self.own.pop_front(); } }
}
/// what SELLER's thread tells once SELLER is done with slots: the picks of every slot closed since `was`
pub fn told(k: &Ker, was: u32) -> Told {
    let c = k.closed();
    let own = (was.max(c.saturating_sub(8)) + 1..=c).filter_map(|t| { let mut v = Vec::new(); k.own_of(t + 2, &mut v); (!v.is_empty()).then_some((t + 2, v)) }).collect();
    (c, own)
}
/// THE KERNEL (its tests drive it without a thread)
pub struct Ker2 {
    pub s: Option<Box<Start>>, pub m: Option<(Model2, Fl)>, pub t: Option<(Table, Fl)>, at_out: Vec<usize>, /// the table under the control file's numbers
    pub eff: Option<Table>, pub d: Desk, pub load: [Load; 2], mb: f64, mb_at: u64, start_at: u32, pub real: Real, pub k: Keys2, user: Pk, out: crossbeam_channel::Sender<Out>, pub sh: Arc<Sh2>,
    /// true: files are read where they are asked for (the tests)
    pub inline: bool, job: Option<crossbeam_channel::Receiver<Got>>, asked_at: u64, errs: BTreeMap<&'static str, String>,
    seen: u32, t_seen: BTreeMap<u32, u64>, t_seen2: BTreeMap<u32, u64>, pub closed: u32, pub clock: u32, drops: u64, t_clock: u64,
    born: FxHashMap<u64, u32>, txs: Vec<(u32, FxHashSet<u32>)>, ours: FxHashSet<u64>, t_closed: Vec<(u32, u64)>, by_slot: BTreeMap<u32, [u16; 4]>, block: u32, /// dip112: when a slot began, as the sending part counts; every tx with a sale: slot, place, when it was seen
    t_began: Vec<(u32, u64)>, sales: VecDeque<(u32, u32, u64)>, launch_open: u64, /// dip113 ("sl2_versions"): the versions side by side, notes only; how many txs a slot had
    vers: Option<Box<two::vers::Vers>>, ntx: two::vers::Ntx, vrows: Vec<two::vers::Row3>, /// dip113 ("sl2_forecast"): the buyer forecast's thread
    pub fc: Option<Box<Fcst>>, /// dip114 ("sl3_mode"): SELLER 3's notes, a thread of their own
    pub s3: Option<Box<Notes3>>,
    pub n: Cnt, us_tx: Ring, us_try: Ring, us_slot: Ring, us_max: f32, lag: Ring, last_status: u64, last_save: u64, save_step: Option<Wallets>, named: Vec<Named>, done: Vec<Would2>, own: Vec<OwnPick>, /// what was asked for and not taken: a file that is back in force is said once
    not_taken: std::collections::BTreeSet<&'static str>, /// SELLER's records for the start ("seller"): asked for with `Sh2::want_y`, they come from SELLER's thread. Some(None): it has none yet
    pub y: Option<Option<(Wallets, u32)>>,
    #[cfg(test)]
    pub panic_at: u32, /// the tests: (this slot, stands still for so many ms)
    #[cfg(test)]
    pub nap: (u32, u64),
}
impl Ker2 {
    pub fn new(k: Keys2, user: Pk, out: crossbeam_channel::Sender<Out>, sh: Arc<Sh2>) -> Ker2 {
        let mut s = Ker2 { s: None, m: None, t: None, at_out: Vec::new(), eff: None, d: Desk::default(), load: Default::default(), mb: 0.0, mb_at: 0, start_at: 0, real: Real::default(), k, user, out, sh, inline: false, job: None, asked_at: 0, errs: BTreeMap::new(), seen: 0, t_seen: BTreeMap::new(), t_seen2: BTreeMap::new(), closed: 0, clock: 0, drops: 0, t_clock: 0,
            born: FxHashMap::default(), txs: vec![(0, FxHashSet::default()); 64], ours: FxHashSet::default(), t_closed: vec![(0, 0); 64], by_slot: BTreeMap::new(), block: 0, t_began: vec![(0, 0); 64], sales: VecDeque::new(), launch_open: 0, vers: None, ntx: Default::default(), vrows: Vec::new(), fc: None, s3: None, n: Cnt::default(), us_tx: Ring::default(), us_try: Ring::default(), us_slot: Ring::default(), us_max: 0.0, lag: Ring::default(),
            last_status: 0, last_save: 0, save_step: None, named: Vec::new(), done: Vec::new(), own: Vec::new(),
            not_taken: Default::default(), y: None,
            #[cfg(test)]
            panic_at: 0,
            #[cfg(test)]
            nap: (0, 0) };
        s.ours = s.own_wallets().iter().map(sl::id8).collect();
        s
    }
    fn own_wallets(&self) -> Vec<Pk> { arbx::seller_tape::OWN.iter().map(|w| arbx::tx::pk(w)).chain([self.user]).chain(self.k.ours.iter().copied()).collect() }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    fn at(&self) -> u32 { self.clock.max(self.seen) }
    pub fn set(&mut self, k: Keys2) {
        if (&k.model, &k.table, k.model_age_h) != (&self.k.model, &self.k.table, self.k.model_age_h) || (self.s.is_none() && (&k.state, &k.state_y, k.age_h) != (&self.k.state, &self.k.state_y, self.k.age_h)) { self.asked_at = 0; }
        else if self.s.is_some() && (&k.state, &k.state_y) != (&self.k.state, &self.k.state_y) { self.line("  SL2: the start files changed: they count from the next start of the arm".into()); }
        if k.ours != self.k.ours { self.line("  SL2: sl2_ours changed: it counts from the next start of the arm".into()); }
        self.k = k;
        self.table_now();
        self.fc_sync();
        self.s3_sync();
    }
    /// dip114: SELLER 3's thread is there while its key says "log"
    fn s3_sync(&mut self) {
        // (off: it writes its last numbers and ends; nobody waits)
        if !self.k.s3.on { if let Some(mut z) = self.s3.take() { z.feed(G::Finish(crossbeam_channel::bounded(1).0)); } return; }
        match self.s3.as_mut() { Some(f) => f.feed(G::Set(Box::new(self.k.s3.clone()))), None => { let o = self.own_wallets(); self.s3 = Some(Box::new(Notes3::start(self.k.s3.clone(), o, self.out.clone(), self.sh.s3.clone(), self.inline))); } }
    }
    /// dip114: V3's list of the slot for SELLER 3 (bar 0, over 6 m, without SELLER's own picks), after this arm's own work. A fault in here ends SELLER 3's notes, never the arm
    fn s3_step(&mut self, t: u32, lead: u8, late: bool, now: u64, t_slot: u64) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (Some(s), Some(_), Some(_)) = (self.s.as_ref(), self.t.as_ref(), self.m.as_ref()) else { return (None, 0, None) };
            let v = self.d.offers_alt(3, &s.two, &s.core, &self.named, &[], &p3::RULES, lead, late, t + 2, Some(&self.real)); let n = v.iter().filter(|p| p.no.is_some()).count() as u32;
            (Some(v.iter().filter(|p| p.no.is_none()).map(|p| P3 { mint: p.mint, holder: p.holder_pk, m8: sl::id8(&p.mint), g8: p.holder, sc: p.sc as f32, limit: p.limit, real: p.real, v: p.v }).collect::<Vec<_>>()), n, self.d.alt3.as_ref().and_then(p3::not_v3))
        }));
        match r {
            Ok((picks, left_out, not_v3)) => if let Some(z) = self.s3.as_mut() { z.feed(G::Close(Box::new(Cl3 { t, lead, picks, left_out, not_v3, t_slot, late }))); },
            Err(e) => { let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(); self.rec(serde_json::json!({"ev": "sl3_file", "ok": false, "what": "list", "err": why, "slot": t}), now); self.line(format!("  SL3: SELLER 3's list DIED ({why}): its notes are off; SELLER2 goes on")); self.sh.s3.dead.store(true, Ordering::Release); self.sh.s3.ready.store(false, Ordering::Release); self.k.s3.on = false; self.s3 = None; self.d.alt3 = None; }
        }
    }
    /// dip113: the forecast's thread is there while its key is not "off"
    fn fc_sync(&mut self) {
        if self.k.fc.mode == FMode::Off { self.fc = None; return; }
        match self.fc.as_mut() { Some(f) => f.feed(F::Set(Box::new(self.k.fc.clone()))), None => { let o = self.own_wallets(); self.fc = Some(Box::new(Fcst::start(self.k.fc.clone(), o, self.out.clone(), self.sh.clone(), self.inline))); } }
    }
    /// the table in force under the control file's numbers
    fn table_now(&mut self) {
        let k = self.k.rules(); self.eff = self.t.as_ref().map(|t| t.0.with(&k));
        // dip113: CB and TB choose with bar 0 and cut at 13 m (the other numbers as in force)
        self.d.alt_t = self.t.as_ref().filter(|_| self.k.vers).map(|t| t.0.with(&two::book::Rules { bar: Some(0.0), cut: Some(two::vers::CUT), ..k }));
        self.d.alt6 = self.t.as_ref().filter(|_| self.k.vers && self.k.fc.mode != FMode::Off).map(|t| t.0.with(&two::book::Rules { bar: Some(0.0), cut: Some(two::vers::CUT_F), ..k }));
        self.d.alt3 = self.t.as_ref().filter(|_| self.k.s3.on).map(|t| p3::list_of(&t.0));
        if self.k.vers { self.vers.get_or_insert_with(Default::default); } else { self.vers = None; }
    }
    /// notes only: a fault in here ends the versions, never the arm
    fn vers_step(&mut self, t: u32, lead: u8, late: bool, now: u64, own_list: Option<&[Pick2]>) {
        let Some(mut z) = self.vers.take() else { return };
        let (slot, cost) = (t + 2, self.eff.as_ref().map_or(0.0023, |t| t.cost));
        let mut rows = std::mem::take(&mut self.vrows);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let Some(s) = self.s.as_ref() else { return };
            #[cfg(test)]
            if dip113_vers_tests::FAULT.with(|f| f.get()) == t { panic!("a fault of the test"); }
            for q in [t.saturating_sub(4), t.saturating_sub(12)] { if self.ntx.top(q) > 0 && !self.ntx.exact(q) { if let Some(x) = arbx::feeds::poh_index().slot_total(q as u64).filter(|x| x.valid && x.txs >= self.ntx.top(q) as u64 && x.txs < 4 * self.ntx.top(q) as u64 + 2_000) { self.ntx.count(q, x.txs as u32); } } }
            if let Some(l) = own_list {
                let b = self.d.offers_alt(1, &s.two, &s.core, &self.named, &self.own, &self.k.rules(), lead, late, slot, Some(&self.real));
                let c = self.d.offers_alt(2, &s.two, &s.core, &self.named, &self.own, &self.k.rules(), lead, late, slot, Some(&self.real));
                if let Some(f) = self.fc.as_mut() { let asks: Vec<AskF> = c.iter().filter(|p| p.no.is_none() && !p.own).map(AskF::of).collect(); if !asks.is_empty() { f.feed(F::Close(Box::new(Cl { t, lead, asks, push: None, again: true, at: now }))); } }
                if c.iter().any(|p| p.no.is_none()) { self.sh.launch.ask(slot, c.iter().filter(|p| p.no.is_none() && !l.iter().chain(&b).any(|q| q.no.is_none() && q.mint == p.mint)).map(|p| p.mint)); }
                if b.iter().any(|p| p.no.is_none()) { self.sh.launch.ask(slot, b.iter().filter(|p| p.no.is_none() && !l.iter().any(|q| q.no.is_none() && q.mint == p.mint)).map(|p| p.mint)); }
                let slim = |v: &[Pick2]| v.iter().map(|p| Pick2 { x: None, ..p.clone() }).collect::<Vec<_>>();
                z.put(slot, lead, [slim(l), slim(&b), slim(&c)]);
            }
            let (sh, fc, over) = (&self.sh, self.fc.as_ref(), self.k.fc.over); z.n = if fc.is_some() { 5 } else { 3 };
            z.done(t, &s.core, &mut self.ntx, cost, |p| sh.launch.get(&p.mint, p.slot).flatten(), |p| fc.and_then(|f| f.sh.get(p)).map(|f| f.is_some_and(|f| f as f64 > over)), &mut rows);
        }));
        if let Err(e) = r {
            let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            self.rec(serde_json::json!({"ev": "sl2_file", "ok": false, "what": "versions", "err": why, "slot": t}), now);
            self.line(format!("  SL2: the versions' notes DIED ({why}): they are off; the arm goes on"));
            self.k.vers = false; self.d.alt_t = None; return;
        }
        // one record a coin-slot whose check opened at all
        for r in rows.iter().filter(|r| !r.p.st.is_empty()) {
            let (p, m) = (&r.pick, |k: usize| if r.p.to[k].is_empty() { serde_json::Value::Null } else { let (f, a, b) = r.p.mean(k); serde_json::json!([r9(f), r9(a), r9(b)]) });
            let mut j = serde_json::json!({"ev": "sl2_vers", "slot": p.slot, "mint": b58(&p.mint), "holder": b58(&p.holder_pk), "own": p.own, "sc": if p.sc.is_finite() { Some(r9(p.sc)) } else { None }, "limit": p.limit, "share": p.share, "size": p.size, "lead": LEAD[p.lead.min(3) as usize],
                "lists": two::vers::VERS.iter().filter(|v| r.lists >> v.list & 1 == 1).map(|v| v.name).collect::<Vec<_>>(), "early": r.p.early, "f1": r9(r.p.f1), "txs": r.ntx, "now": m(0), "CB": m(1), "TB": m(2), "places": "9 to 26 MODELLED"});
            if let Some(w) = r.refused { j["launch"] = w.into(); }
            if let Some(f) = self.fc.as_ref() { j["forecast"] = f.sh.get(p).flatten().map(|f| r9(f as f64)).into(); }
            self.rec(j, now);
        }
        rows.clear(); self.vrows = rows; self.vers = Some(z);
    }
    pub fn ready(&self) -> bool { self.s.is_some() && self.m.is_some() && self.t.is_some() }

    /// THE FILES: what is missing or was changed is asked for; what came is taken over (called between two slots). `sel`: SELLER runs
    fn files(&mut self, now: u64, sel: bool) {
        if let Some(r) = self.job.as_ref() { match r.try_recv() { Ok(g) => { self.job = None; self.take(g, now); } Err(crossbeam_channel::TryRecvError::Empty) => return, Err(_) => { self.job = None; self.say("loader", None, "its thread died".into(), now); } } }
        if self.at() == 0 || (self.asked_at != 0 && now < self.asked_at + FILES_EVERY) { return; }
        let (m, t) = (self.m.as_ref().map(|x| &x.1) != Some(&self.k.model), self.t.as_ref().map(|x| &x.1) != Some(&self.k.table));
        for (what, here) in [("model", !m), ("table", !t)] { if here && self.not_taken.remove(what) { self.again(what, now); } }
        if !m && !t && self.s.is_some() { return; }
        // (SELLER's thread copies its records, right behind a slot's work)
        let seller = self.s.is_none() && self.k.state_y.path.as_deref() == Some("seller");
        if seller && sel && self.y.is_none() { self.sh.want_y.store(true, Ordering::Release); return; }
        self.asked_at = now.max(1);
        let start = if self.s.is_some() { None } else {
            let give = if seller {
                match self.y.take().flatten() { Some(x) => Some(x), None => { self.say("state_y", None, "\"seller\": SELLER does not run or has no records yet".into(), now); self.asked_at = now.saturating_sub(FILES_EVERY - 1_000_000_000).max(1); None } }
            } else { None };
            if give.is_none() && seller { None } else { Some((self.k.state.clone(), self.k.state_y.clone(), give)) }
        };
        let w = Want { model: m.then(|| self.k.model.clone()), table: t.then(|| self.k.table.clone()), start, save: self.k.save.clone().filter(|_| self.k.own_save), own: self.own_wallets(), at: self.at(), age_h: self.k.age_h, model_age_h: self.k.model_age_h };
        if self.inline { let g = load(w); self.take(g, now); return; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        match std::thread::Builder::new().name("sl2-load".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); let _ = tx.send(load(w)); }) { Ok(_) => self.job = Some(rx), Err(e) => self.say("loader", None, format!("no thread: {e}"), now) }
    }
    /// the control file asks for the file in force again after another one was refused (the switch script waits for this line)
    fn again(&mut self, what: &'static str, now: u64) {
        self.errs.remove(what);
        let Some((name, sh)) = (match what { "model" => self.m.as_ref().map(|m| (m.0.name.clone(), m.0.sha256.clone())), _ => self.t.as_ref().map(|t| (t.0.name.clone(), t.0.sha256.clone())) }) else { return };
        self.line(format!("  SL2 {what} {name} ({}..) is in force again: it never left, the one asked for after it was not taken", &sh[..8]));
        self.rec(serde_json::json!({"ev": "sl2_file", "what": what, "ok": true, "again": true, "name": name, "sha256": sh}), now);
    }
    fn say(&mut self, what: &'static str, f: Option<&Fl>, e: String, now: u64) {
        if self.errs.get(what) == Some(&e) { return; }
        self.n.refused += 1;
        self.rec(serde_json::json!({"ev": "sl2_file", "what": what, "ok": false, "path": f.and_then(|f| f.path.clone()), "sha256": f.and_then(|f| f.sha.clone()), "err": e}), now);
        let kept = match what { "model" => self.m.is_some(), "table" => self.t.is_some(), _ => false };
        self.line(format!("  SL2 {what} NOT loaded ({e}): {}", if kept { "the old one stays" } else { "nothing is scored until it is there" }));
        self.errs.insert(what, e);
    }
    /// what the loader brought: a model and a table only as a pair that fits
    fn take(&mut self, g: Got, now: u64) {
        let ms = r4(g.ms);
        if let Some((what, r)) = g.start { match r {
            Err(e) => { let f = if what == "state" { self.k.state.clone() } else { self.k.state_y.clone() }; self.say(what, Some(&f), e, now) }
            Ok(s) => {
                let (g1, g2) = (gap_h(self.at(), s.slot.0), gap_h(self.at(), s.slot.1));
                for e in &s.not { self.rec(serde_json::json!({"ev": "sl2_file", "what": "own save", "ok": false, "err": e}), now); self.line(format!("  SL2 its own save is NOT taken as a start file ({e}): the control file's")); }
                self.start_at = self.at();
                self.rec(serde_json::json!({"ev": "sl2_file", "what": "start", "ok": true, "from": [s.from[0].0, s.from[1].0], "state": s.from[1].1, "state_y": s.from[0].1, "wallets": s.n.0, "triers": s.n.1, "mb": s.mb, "slot_y": s.slot.0, "slot": s.slot.1, "gap_h_y": g1, "gap_h": g2, "ms": ms}), now);
                self.line(format!("  SL2 start files loaded: {} wallets as traders up to slot {} ({g1:.1} h ago, {}), {} as triers up to slot {} ({g2:.1} h ago, {}), {} MB in {ms:.0} ms", s.n.0, s.slot.0, s.from[0].0, s.n.1, s.slot.1, s.from[1].0, s.mb));
                if g1.max(g2) > START_OLD_H { self.line(format!("  SL2 WARNING: THE START FILES ARE {:.1} h OLD: what the wallets did since then is missing in their records, about 5 % of the picks differ at 2 h, 12 % at 11 h (REPLAY). Build them again right before a start, or let \"sl2_save\" write the arm's own", g1.max(g2))); }
                self.errs.remove("state"); self.errs.remove("state_y"); self.s = Some(s); self.warm_from(0);
            }
        } }
        let pair = g.model.is_some() && g.table.is_some();
        for (what, y) in [("model", g.model.is_some()), ("table", g.table.is_some())] { if y { self.not_taken.insert(what); } }
        let (mut nm, mut nt) = (None, None);
        if let Some((f, r)) = g.model { match r { Ok(m) => nm = Some((m, f)), Err(e) => self.say("model", Some(&f), e, now) } }
        if let Some((f, r)) = g.table { match r { Ok(t) => nt = Some((t, f)), Err(e) => self.say("table", Some(&f), e, now) } }
        // A PAIR: changed together, taken together: one of the two refused = the old pair goes on whole
        if pair && (nm.is_none() || nt.is_none()) && self.m.is_some() && self.t.is_some() {
            if let Some(what) = if nm.is_some() { Some("model") } else if nt.is_some() { Some("table") } else { None } { self.line(format!("  SL2 {what}: changed together with the one that was refused: not taken either, the old pair goes on")); }
            return;
        }
        let at = { let (Some(m), Some(t)) = (nm.as_ref().or(self.m.as_ref()), nt.as_ref().or(self.t.as_ref())) else { if nm.is_some() { self.m = nm; } if nt.is_some() { self.t = nt; self.table_now(); } return }; t.0.fit(&m.0) };
        let at = match at { Ok(x) => x, Err(e) => { if let Some((_, f)) = nm { self.say("model", Some(&f), e.clone(), now); } if let Some((_, f)) = nt { self.say("table", Some(&f), e, now); } return } };
        for (what, n) in [("model", nm.as_ref().map(|m| (m.0.name.clone(), m.0.sha256.clone(), m.1.path.clone(), serde_json::json!({"trees": m.0.trees(), "inputs": m.0.at.len(), "tries_inputs": m.0.tries_read(), "outputs": m.0.outs.iter().map(|o| o.name.clone()).collect::<Vec<_>>(), "slot": m.0.head["slot"], "train": m.0.head["train"]})))),
            ("table", nt.as_ref().map(|t| (t.0.name.clone(), t.0.sha256.clone(), t.1.path.clone(), serde_json::json!({"ways": t.0.ways(), "bar": t.0.bar(), "outputs": t.0.outs}))))] {
            let Some((name, sh, path, more)) = n else { continue };
            let old = match what { "model" => self.m.as_ref().map(|m| m.0.sha256.clone()), _ => self.t.as_ref().map(|t| t.0.sha256.clone()) };
            let mut j = serde_json::json!({"ev": "sl2_file", "what": what, "ok": true, "name": name, "sha256": sh, "was": old, "path": path, "ms": ms});
            for (k, v) in more.as_object().unwrap() { j[k] = v.clone(); }
            self.rec(j, now);
            self.line(format!("  SL2 {what} {} -> {name} ({}..), in force from the end of slot {} on", old.as_ref().map_or("none".into(), |o| format!("{}..", &o[..8])), &sh[..8], self.closed + 1));
            self.n.swaps += old.is_some() as u64; self.errs.remove(what); self.not_taken.remove(what);
        }
        if nm.is_some() { self.m = nm; } if nt.is_some() { self.t = nt; }
        self.at_out = at;
        self.table_now();
        self.sh.ready.store(self.ready(), Ordering::Release);
    }
    /// the picks count from WARM slots after the first slot that is seen whole
    fn warm_from(&mut self, slot: u32) { let s = if self.s.is_some() { self.closed.max(self.at()).max(slot) as u64 + WARM as u64 } else { 0 }; self.sh.warm.store(s, Ordering::Release); self.sh.ready.store(self.ready(), Ordering::Release); }
    /// something is missing in what this thread saw: the coins and what is open are forgotten, the wallets' records stay
    fn hole(&mut self, why: &'static str, slot: u32, now: u64) {
        self.n.holes += 1;
        if let Some(s) = self.s.as_mut() { s.core.forget(); s.two.forget(); }
        self.d.forget(); self.real = Real::default();
        if let Some(v) = self.vers.as_mut() { v.forget(); }
        if let Some(f) = self.fc.as_mut() { f.feed(F::Hole); }
        if let Some(f) = self.s3.as_mut() { f.feed(G::Hole); }
        self.warm_from(slot);
        self.rec(serde_json::json!({"ev": "sl2_file", "what": "hole", "ok": false, "why": why, "slot": self.seen}), now);
    }

    /// one executed tx of the main loop's tap
    pub fn tx(&mut self, x: &STx, now: u64) {
        let t0 = Instant::now();
        self.n.tx += 1;
        if self.clock > 0 && x.slot > self.clock + AHEAD { self.n.bad_slot += 1; return; }
        let d = self.sh.tap_drop.load(Ordering::Relaxed);
        if d != self.drops { self.drops = d; self.hole("txs dropped at a full queue", x.slot, now); }
        if self.seen != 0 && x.slot > self.seen + SILENT { self.hole("no trade for a while", x.slot, now); }
        if x.slot > self.seen { self.seen = x.slot; self.t_seen.insert(x.slot, now); if self.closed == 0 { self.closed = x.slot - 1; self.block = x.slot; self.warm_from(0); } }
        for (m, u, mh) in &x.cr {
            self.n.creates += 1;
            self.born.insert(sl::id8(m), x.slot);
            if let Some(f) = self.fc.as_mut() { f.feed(F::New(sl::id8(m), x.slot, *mh)); }
            if let Some(f) = self.s3.as_mut() { f.feed(G::New(sl::id8(m), x.slot, *mh)); }
            if let Some(s) = self.s.as_mut() { s.core.create(m, x.slot, u, *mh); }
        }
        if let Some(s) = self.s.as_mut() {
            for (t, r) in &x.tr { self.real.note(x.slot, &t.mint, &t.user, *r); }
            if x.tr.iter().any(|t| !t.0.buy) { self.sales.push_back((x.slot, x.idx, now)); while self.sales.front().is_some_and(|s| s.0 + 40 < x.slot) { self.sales.pop_front(); } }
            let n = &mut self.n.trades;
            sl::rows_of(x.slot, x.idx, x.fee, x.tr.iter().map(|t| t.0), &mut |r| { *n += 1; if self.vers.is_some() { self.ntx.seen(r.slot, r.idx); } if let Some(f) = self.fc.as_mut() { f.feed(F::Row(r)); } if let Some(f) = self.s3.as_mut() { f.feed(G::Row(r)); } s.core.trade(&r); });
        }
        self.us_tx.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// one try of anybody, from the feed thread's tap (several streams carry the same one)
    pub fn try_(&mut self, x: &TryTx, now: u64) {
        let t0 = Instant::now();
        let s = x.slot as u32;
        if self.clock > 0 && s > self.clock + AHEAD { self.n.bad_slot += 1; return; }
        if self.t_seen2.last_key_value().is_none_or(|l| s > *l.0) { self.t_seen2.insert(s, now); while self.t_seen2.len() > 64 { self.t_seen2.pop_first(); } }
        let k = s as usize % self.txs.len();
        if self.txs[k].0 != s { if self.txs[k].0 > s { return; } self.txs[k].0 = s; self.txs[k].1.clear(); }
        if !self.txs[k].1.insert(x.idx as u32) { self.n.tries_twice += 1; return; }
        let young = std::cell::Cell::new(false);
        match two::coins_of(&x.keys, |m| match self.born.get(&m) { Some(b) => { young.set(young.get() || s.saturating_sub(*b) <= WARM); true } None => false }) {
            Some((_, 0)) => self.n.tries_other += 1,
            Some((c, n)) => { self.n.tries += 1; if let Some(b) = self.s.as_mut().filter(|_| !self.ours.contains(&x.payer)) { for m in &c[..n] { b.two.try_(s, *m, x.payer); if let Some(f) = self.fc.as_mut() { f.feed(F::Try(s, *m, x.payer)); } if let Some(f) = self.s3.as_mut() { f.feed(G::Try(s, *m, x.payer)); } } } }
            None => self.n.tries_many += 1,
        }
        // told in time, or after its slot was judged?
        let kind = !young.get() as usize;
        let late = self.closed != 0 && s <= self.closed;
        if late {
            self.n.late[kind] += 1;
            if let Some((_, at)) = Some(self.t_closed[s as usize % 64]).filter(|c| c.0 == s) { let ms = now.saturating_sub(at) / 1_000_000; self.n.late_ms[kind][LATE_MS.iter().position(|m| ms < *m).unwrap_or(6)] += 1; } else { self.n.late_ms[kind][6] += 1; }
        } else { self.n.in_time[kind] += 1; }
        if s >= self.block && self.block != 0 { let e = &mut self.by_slot.entry(s).or_default()[kind + 2 * late as usize]; *e = e.saturating_add(1); }
        self.us_try.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }

    /// the clock: every slot that is over is scored, SELLER first (`ker`: it runs; only up to the slot it has closed)
    pub fn tick(&mut self, now: u64, clock: u64, ker: Option<&Side>) {
        if self.fc.is_none() && self.k.fc.mode != FMode::Off { self.fc_sync(); }
        if self.s3.is_none() && self.k.s3.on { self.s3_sync(); }
        let c = clock.min(u32::MAX as u64) as u32;
        if c > self.clock { self.clock = c; self.t_clock = now; }
        if self.closed != 0 {
            let top = ker.map_or(u32::MAX, |k| k.closed);
            while self.closed < top {
                let t = self.closed + 1;
                let first = |m: &BTreeMap<u32, u64>, g: u64| m.range(t + 1..).next().is_some_and(|x| now >= *x.1 + g * 1_000_000);
                let a = first(&self.t_seen, self.k.grace_ms) || first(&self.t_seen2, self.k.grace2_ms);
                if !a { if self.clock >= t + 2 { self.n.forced += 1; } else { break; } }
                self.close(t, now, ker);
            }
        }
        self.files(now, ker.is_some());
        if now > self.last_status + STATUS_EVERY { if self.last_status != 0 { self.status(now); } self.last_status = now; }
    }
    fn close(&mut self, t: u32, now: u64, ker: Option<&Side>) {
        #[cfg(test)]
        if self.panic_at == t { panic!("asked for by a test"); }
        #[cfg(test)]
        if self.nap.0 == t { std::thread::sleep(Duration::from_millis(self.nap.1)); }
        self.closed = t; self.n.closed += 1; self.t_closed[t as usize % 64] = (t, now_ns().max(now));
        if let Some(x) = self.t_seen.range(t + 1..).next().into_iter().chain(self.t_seen2.range(t + 1..).next()).map(|x| *x.1).min() { self.lag.add(now.saturating_sub(x) as f32 / 1e6); }
        // slot t + 1 began when our clock came to it, or when its first tx was seen if that was earlier
        let t_slot = { let c = if self.clock == t + 1 { self.t_clock } else { now }; self.t_seen.get(&(t + 1)).map_or(c, |x| c.min(*x)) };
        self.t_began[(t + 1) as usize % 64] = (t + 1, t_slot);
        while self.t_seen.first_key_value().is_some_and(|x| *x.0 <= t) { self.t_seen.pop_first(); }
        while self.t_seen2.first_key_value().is_some_and(|x| *x.0 <= t) { self.t_seen2.pop_first(); }
        let late = self.clock >= t + 2;
        self.n.closed_late += late as u64;
        self.block_out(t, now);
        let t0 = Instant::now();
        let Some(s) = self.s.as_mut() else { return };
        self.named.clear();
        if let Some(x) = s.core.keep_x.as_mut() { x.clear(); }
        s.core.close(t, &mut self.named);
        s.two.close(t, &s.core);
        self.real.upto(t);
        if t % 1024 == 0 { let c = &s.core; self.real.retain(|m| c.knows(m)); }
        self.done.clear();
        if let (Some(m), Some(tb)) = (self.m.as_ref(), self.eff.as_ref()) {
            let (slot, lead) = (t + 2, lead_kind(t as u64 + 2));
            self.own.clear();
            if let Some(v) = ker.and_then(|k| k.own.iter().find(|x| x.0 == slot)) { self.own.extend(v.1.iter().cloned()); }
            self.d.score_all(&s.two, &s.core, &self.named, &m.0, &self.at_out, tb, lead, &self.own);
            let v = self.d.offers(&s.two, &s.core, &self.named, &self.own, tb, &self.k.rules(), lead, late, slot, Some(&self.real));
            // dip113: the forecast gets the end of the slot with the arm's own questions; with "on" the offers go to it and only its yes comes to the sending part
            let on = self.k.fc.mode == FMode::On;
            if let Some(f) = self.fc.as_mut() {
                let ask = self.k.bar == Some(0.0); let live = on && self.sh.want.load(Ordering::Acquire) && !late && v.iter().any(|p| p.no.is_none());
                f.feed(F::Close(Box::new(Cl { t, lead, asks: if ask { v.iter().filter(|p| p.no.is_none() && !p.own).map(AskF::of).collect() } else { Vec::new() }, push: live.then(|| (v.iter().filter(|p| p.no.is_none()).map(|p| Pick2 { x: None, ..p.clone() }).collect(), t_slot)), again: false, at: now })));
            }
            if self.sh.want.load(Ordering::Acquire) && !on && !late && v.iter().any(|p| p.no.is_none()) {
                let mut g = self.sh.picks.lock().unwrap_or_else(|e| e.into_inner());
                // (a main loop that stands still: what is older than this slot is of no use any more)
                g.retain(|p| p.0[0].slot + 1 > t);
                g.push((v.iter().filter(|p| p.no.is_none()).map(|p| Pick2 { x: None, ..p.clone() }).collect(), t_slot));
                self.sh.n_picks.store(g.len(), Ordering::Release);
            }
            let us = t0.elapsed().as_nanos() as f32 / 1e3;
            self.us_slot.add(us); self.us_max = self.us_max.max(us);
            // ---- the offers are out: the records
            let bar = tb.bar();
            self.mb_now(now);
            for (i, p) in v.iter().enumerate() {
                let x = p.x.is_some() && self.room(X_BYTES);
                let j = self.pick_json(p, i, v.len(), v[0].own, bar, x, now); self.rec(j, now);
            }
            if self.k.log_share > 0.0 {
                let s = self.s.as_ref().unwrap();
                for q in self.d.scored().iter().filter(|q| q.score > self.k.log_bar) {
                    let n = &self.named[q.at as usize];
                    if v.iter().any(|p| p.mint == n.mint && p.holder == n.holder) { continue; }
                    let r = self.d.row_of(&s.two, &s.core, &self.named, q);
                    let h = two::row_hash(&r);
                    if (h % 1_000_000) as f64 >= self.k.log_share * 1e6 { continue; }
                    if self.mb < ROW_BYTES { self.n.no_room += 1; continue; }
                    self.mb -= ROW_BYTES;
                    self.n.rows_logged += 1;
                    let _ = self.out.send(Out::Rec(serde_json::json!({"ev": "sl2_row", "slot": slot, "mint": b58(&n.mint), "holder": b58(&n.holder_pk), "score": r9(q.score), "p": q.p, "money": q.money, "lead": LEAD[lead as usize], "h": format!("{h:016x}"), "x": b64(&r), "t": now})));
                }
            }
            let place = self.k.place;
            if v.iter().any(|p| p.no.is_none()) { self.sh.launch.ask(slot, v.iter().filter(|p| p.no.is_none()).map(|p| p.mint)); }
            if self.vers.is_some() { self.vers_step(t, lead, late, now, Some(&v)); }
            if self.s3.is_some() { self.s3_step(t, lead, late, now, t_slot); }
            self.d.put(v, place);
        }
        else { if let Some(f) = self.fc.as_mut() { f.feed(F::Close(Box::new(Cl { t, lead: 3, asks: Vec::new(), push: None, again: false, at: now }))); } if self.vers.is_some() { self.vers_step(t, 3, true, now, None); } if let Some(f) = self.s3.as_mut() { f.feed(G::Close(Box::new(Cl3 { t, lead: 3, late: true, ..Default::default() }))); } }
        let s = self.s.as_ref().unwrap();
        if let Some(tb) = self.eff.as_ref() {
            let mut w = std::mem::take(&mut self.done); let sh = &self.sh; let (fc, over) = (self.fc.as_ref().filter(|_| self.k.fc.mode == FMode::On), self.k.fc.over); self.d.done(t, &s.core, |l| tb.try_fee[l.min(3) as usize], tb.cost, |p| sh.launch.get(&p.mint, p.slot).flatten().or_else(|| fc.filter(|f| !p.own && !f.sh.get(p).flatten().is_some_and(|f| f as f64 > over)).map(|_| "no_forecast")), &mut w); self.done = w;
            // ---- what a live arm would have sent of it
            if self.sh.cap_new.swap(false, Ordering::AcqRel) { if let Some(c) = *self.sh.cap.lock().unwrap_or_else(|e| e.into_inner()) { for l in &mut self.load { l.cap(c); } } }
            let slot_s = slot_us() as f64 / 1e6;
            for w in self.d.went.drain(..) {
                let s = w.slot as u64;
                let (o, a) = (self.sh.others.get(s) as u32, self.sh.armed.get(s) + self.sh.armed.get(s - 1) > 0);
                for (y, l) in self.load.iter_mut().enumerate() { l.slot(w.slot, w.lead, w.no[y].map(|n| match n { No::Busy => 0, No::Tries => 1, No::Same => 2, No::Launch => 3 }), slot_s, o, a, tb.try_fee[w.lead.min(3) as usize]); }
            }
        }
        for w in self.done.iter().filter(|w| w.paper.f > 0.0 || w.next.is_some()) { let j = self.would_json(w); self.rec(j, now); }
        if t % 64 == 0 { self.sh.launch.upto(t); }
        if t % 8192 == 0 { self.born.retain(|_, s| *s + 1_200_000 > t); }
        self.sh.closed.store(t as u64, Ordering::Release);
        // the records' copies, right behind a slot's work: the traders first, the triers behind the next slot
        if let Some(w) = self.save_step.take() { let tr = self.s.as_ref().unwrap().two.w.clone(); self.save_files(w, t - 1, tr, t, now); }
        else if self.k.save.is_some() && self.last_save != 0 && now > self.last_save + self.k.save_min * 60_000_000_000 { self.last_save = now; self.save_step = Some(self.s.as_ref().unwrap().core.w.clone()); }
        if self.last_save == 0 { self.last_save = now; }
    }
    /// room in the journal for the inputs: "sl2_log_mb" a day, a tenth of it at once at most
    fn mb_now(&mut self, now: u64) {
        let d = self.k.log_mb * 1e6;
        self.mb = if self.mb_at == 0 { d / 10.0 } else { (self.mb + d * now.saturating_sub(self.mb_at) as f64 / 86_400e9).min(d / 10.0) };
        self.mb_at = now;
    }
    fn room(&mut self, b: f64) -> bool { if self.mb < b { self.n.no_room += 1; return false; } self.mb -= b; true }
    /// the others' tries slot by slot, a block behind the clock: [told in time on a coin 0-300 slots old, on others, told late on such a coin, on others]
    fn block_out(&mut self, t: u32, now: u64) {
        while self.block != 0 && t >= self.block + BLOCK - 1 + BLOCK_WAIT {
            let (a, b) = (self.block, self.block + BLOCK);
            let v: Vec<[u16; 4]> = (a..b).map(|s| self.by_slot.remove(&s).unwrap_or_default()).collect();
            let c = |i: usize| v.iter().map(|x| x[i]).collect::<Vec<_>>();
            self.rec(serde_json::json!({"ev": "sl2_tries", "from": a, "in": c(0), "in_other": v.iter().map(|x| x[1] as u64).sum::<u64>(), "late": c(2), "late_other": c(3)}), now);
            self.block = b;
        }
        let b = self.block; while self.by_slot.first_key_value().is_some_and(|x| *x.0 < b) { self.by_slot.pop_first(); }
    }
    fn pick_json(&self, p: &Pick2, nth: usize, of: usize, own_first: bool, bar: f64, x: bool, now: u64) -> serde_json::Value {
        let (m, t) = (self.m.as_ref(), self.t.as_ref());
        let f = |x: f64| if x.is_finite() { serde_json::json!(r9(x)) } else { serde_json::Value::Null };
        let mut j = serde_json::json!({"ev": "sl2_pick", "slot": p.slot, "mint": b58(&p.mint), "nth": nth, "of": of, "own": p.own, "own_before": own_first && !p.own, "score": r9(p.score), "sc": f(p.sc), "p": f(p.p as f64), "money": f(p.money as f64), "bar": bar, "limit": p.limit, "size": p.size, "share": p.share,
            "holder": b58(&p.holder_pk), "acct": p.real.map(|r| b58(&r.0)), "real": p.real.map(|r| r.1), "b": p.b_max(), "bag": p.bag, "vsol": p.v, "lim_vsol": (p.v * (1.0 - p.limit).sqrt()).floor(), "age": p.age, "drop": r4(p.xd), "lead": LEAD[p.lead.min(3) as usize], "late": p.late, "broken": p.broken, "no": p.no,
            "clock": self.clock, "warm": self.closed as u64 >= self.sh.warm.load(Ordering::Relaxed), "model": m.map(|m| m.0.sha256[..8].to_string()), "table": t.map(|t| t.0.sha256[..8].to_string()), "h": format!("{:016x}", p.hash)});
        if let Some(x) = p.x.as_ref().filter(|_| x) { j["x"] = b64(x).into(); }
        let _ = now;
        j
    }
    fn would_json(&self, w: &Would2) -> serde_json::Value {
        let (p, q) = (&w.pick, &w.paper);
        let at = |f: &arbx::seller_paper::Fill| { let mut j = serde_json::json!({"vsol": f.v_in, "plain": r9(f.pnl), "cautious": r9(f.cautious), "exit": f.exit}); if f.stuck { j["stuck"] = true.into(); } j };
        let net = |y: usize| { let m = &self.d.way[y].money; serde_json::json!({"plain": r4(m.all.plain - m.all.fees), "cautious": r4(m.all.cautious - m.all.fees), "fills": m.all.fills, "own_plain": r4(m.own.plain - m.own.fees), "own_fills": m.own.fills}) };
        let mut j = serde_json::json!({"ev": "sl2_would_fill", "slot": p.slot, "mint": b58(&p.mint), "holder": b58(&p.holder_pk), "own": p.own, "nth": w.nth, "of": w.of, "score": r9(p.score), "size": p.size, "limit": p.limit, "b": p.b_max(), "early": q.early, "h": format!("{:016x}", p.hash),
            "chain": {"f": r4(q.f), "plain": r9(q.pnl), "cautious": r9(q.cautious), "sold": r4(q.sold), "sold1": r4(q.sold1), "drop": r4(q.drop_end), "trig": q.trig.map(|t| (t.0, t.1, r4(t.2))), "at": q.at.as_ref().map(at)},
            // good for s + 1 too: nothing filled in s, this in s + 1
            "next": w.next.as_ref().map(|(open, i, f)| serde_json::json!({"open": open, "trig": i, "at": at(f)})), "tried_by": two::book::WAYS.iter().enumerate().filter(|x| w.ways >> x.0 & 1 == 1).map(|x| x.1).collect::<Vec<_>>(),
            "fee": r9(w.fee), "pays": {"s": w.fill(0).map(|f| [r9(f.pnl), r9(f.cautious)]), "s1": w.fill(1).map(|f| [r9(f.pnl), r9(f.cautious)])}, "net": {"s": net(0), "s1": net(1)}});
        // dip112: the live gate refuses this coin's launch (its word): nothing was tried, the money is in "refused" ("tried_by": the ways it is counted in there)
        if let Some(y) = w.launch { j["launch"] = y.into(); } else if self.sh.launch.get(&p.mint, p.slot).is_none() { j["launch_open"] = true.into(); }
        if let Some(f) = self.fc.as_ref() { j["forecast"] = f.sh.get(p).flatten().map(|f| r9(f as f64)).into(); }
        // his sale in s-1 opened the check: how far into s-1 our feed had it, and whether that was before the first try of a live arm leaves (then none goes out: his sale stops them)
        if q.early {
            let at = w.opened.and_then(|i| self.sales.iter().find(|x| (x.0, x.1) == (p.slot - 1, i)).map(|x| x.2));
            if let (Some(a), Some((_, b))) = (at, Some(self.t_began[(p.slot - 1) as usize % 64]).filter(|b| b.0 == p.slot - 1)) { let ms = (a as i64 - b as i64) as f64 / 1e6; j["early_ms"] = r4(ms).into(); j["early_before_tries"] = (ms < self.k.l.start_ms as f64).into(); }
        }
        j
    }
    /// the two record files, by a thread of their own (`inline`: here)
    fn save_files(&mut self, w: Wallets, tw: u32, tr: Wts, t: u32, now: u64) {
        let Some(p) = self.k.save.clone() else { return };
        self.n.saves += 1;
        let out = self.out.clone();
        let run = move || {
            let (t0, more) = (Instant::now(), serde_json::json!({"by": "engine"}));
            let a = seller_pre::save(&format!("{p}.sl1s"), &w, tw, now / 1_000_000_000, more.clone()).map_err(|e| e.to_string());
            let b = two::pre::save(&format!("{p}.sl2s"), &tr, t, now / 1_000_000_000, more).map_err(|e| e.to_string());
            // (the list goes last: a save that was cut short leaves the old list, whose sha256 then fit nothing)
            let l = if a.is_ok() && b.is_ok() { let h = |e: &str| std::fs::read(format!("{p}.{e}")).map(|b| two::model::sha_hex(&b)).map_err(|e| e.to_string());
                h("sl1s").and_then(|x| h("sl2s").map(|y| (x, y))).and_then(|(x, y)| { let q = format!("{p}.json.tmp"); std::fs::write(&q, serde_json::json!({"traders": {"slot": tw, "sha256": x}, "triers": {"slot": t, "sha256": y}, "t": now / 1_000_000_000}).to_string()).and_then(|_| std::fs::rename(&q, format!("{p}.json"))).map_err(|e| e.to_string()) }) } else { Ok(()) };
            let _ = out.send(Out::Rec(serde_json::json!({"ev": "sl2_file", "what": "saved", "ok": a.is_ok() && b.is_ok() && l.is_ok(), "path": p, "slot": t, "traders": a.as_ref().ok().map(|x| [x.0, x.1]), "triers": b.as_ref().ok().map(|x| [x.0, x.1]), "err": a.err().or(b.err()).or(l.err()), "ms": r4(t0.elapsed().as_secs_f64() * 1e3), "t": now_ns()})));
        };
        if self.inline { run(); } else if std::thread::Builder::new().name("sl2-save".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); run() }).is_err() { self.n.save_errs += 1; }
    }
    pub fn json(&self) -> serde_json::Value {
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) };
        let (n, o) = (&self.n, Ordering::Relaxed);
        let l = |a: &AtomicU64| a.load(o);
        let warm = l(&self.sh.warm);
        let mut j = serde_json::json!({"slot": self.closed, "clock": self.clock, "seen": self.seen, "ready": self.ready(), "warm_from": warm, "err": self.errs, "model": self.m.as_ref().map(|m| (&m.0.name, &m.0.sha256[..12])), "table": self.t.as_ref().map(|t| (&t.0.name, &t.0.sha256[..12])), "swaps": n.swaps, "refused": n.refused,
            "tx": n.tx, "trades": n.trades, "creates": n.creates, "closed": n.closed, "closed_late": n.closed_late, "forced": n.forced, "holes": n.holes, "bad_slot": n.bad_slot, "tap_drop": l(&self.sh.tap_drop),
            "tries": {"counted": n.tries, "twice": n.tries_twice, "other": n.tries_other, "many": n.tries_many, "in_time": n.in_time, "late": n.late, "late_ms": n.late_ms, "feed_seen": l(&arbx::feeds::TRY_TAP_SEEN), "feed_sent": l(&arbx::feeds::TRY_TAP_SENT), "feed_dropped": l(&arbx::feeds::TRY_TAP_DROPPED), "feed_nologs": l(&arbx::feeds::TRY_TAP_NOLOGS)},
            "us": {"tx": pc(&self.us_tx), "try": pc(&self.us_try), "slot": pc(&self.us_slot), "slot_max": self.us_max}, "ms_after_slot": pc(&self.lag), "saves": n.saves, "save_errs": n.save_errs, "rows_logged": n.rows_logged});
        if let Some(s) = &self.s {
            j["records"] = serde_json::json!({"traders": s.core.w.len(), "triers": s.two.w.len(), "mb": (s.core.w.bytes() + s.two.w.bytes()) >> 20, "slot_y": s.slot.0, "slot": s.slot.1, "coins": s.core.live_coins(), "in_memory": s.core.mem_coins(), "unborn": s.core.n.unborn, "late_trades": s.core.n.late, "breaks": s.core.n.breaks, "gaps": s.core.n.gaps, "balances": self.real.len(),
                "tries": s.two.n.tries, "tries_late": s.two.n.late, "tries_too_late": s.two.n.too_late, "tries_no_coin": s.two.n.no_coin, "written": s.two.n.written});
        }
        let c = &self.d.cnt;
        let q = |s: &two::book::Sum| serde_json::json!({"slots": s.slots, "fills": s.fills, "early": s.early, "wins": s.wins, "fees": r9(s.fees), "plain": r9(s.plain), "cautious": r9(s.cautious), "net": r9(s.plain - s.fees), "net_cautious": r9(s.cautious - s.fees)});
        j["picks"] = serde_json::json!({"slots": c.slots, "rows": c.rows, "over": c.over, "offers": c.offers, "own": c.own, "slots_with": c.slots_offer, "slots_more": c.slots_more, "not_tried": c.no, "bal_diff": c.bal_diff});
        // (two ways: tries good for their slot only, for the next one too; "main": what "sl2_deadline_slots" says)
        let mut z = serde_json::json!({"main": two::book::WAYS[self.main()], "waiting": self.d.waiting()});
        for (n, (w, l)) in two::book::WAYS.iter().zip(self.d.way.iter().zip(&self.load)) { z[*n] = serde_json::json!({"all": q(&w.money.all), "own": q(&w.money.own), "refused": q(&w.money.refused), "lost": w.money.lost, "not_tried": w.no, "load": l.sum.json()}); }
        j["paper"] = z;
        if let Some(v) = &self.vers { j["versions"] = v.json(); }
        if let Some(f) = &self.fc { j["forecast"] = f.json(); }
        if let Some(f) = &self.s3 { let z = f.json(); j["sl3"] = serde_json::json!({"notes_only": !f.sh.want.load(Ordering::Relaxed), "ready": z["ready"], "dead": z["dead"], "queue_lost": z["queue_lost"], "picks": z["picks"]}); }
        j["log_mb"] = serde_json::json!({"a_day": self.k.log_mb, "left_out": n.no_room});
        j
    }
    fn main(&self) -> usize { self.k.l.dl.min(1) as usize }
    /// how old the oldest of the two start files was at the arm's start, hours (None: not loaded)
    fn start_age(&self) -> Option<f64> { self.s.as_ref().map(|s| gap_h(self.start_at, s.slot.0.min(s.slot.1))) }
    fn status(&mut self, now: u64) {
        let mut j = self.json();
        let y = self.main();
        let part = [self.load[0].take(), self.load[1].take()];
        self.rec(serde_json::json!({"ev": "sl2_load", "s": part[0].json(), "s1": part[1].json(), "main": two::book::WAYS[y]}), now);
        if let Some(a) = self.start_age() { j["start_age_h"] = a.into(); }
        let z = self.sh.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        j["ev"] = "sl2_status".into(); j["mode"] = if z.live { "live" } else { "log" }.into();
        if z.held { j["held"] = true.into(); j["why"] = z.why.clone().into(); }
        let (c, m, n) = (&self.d.cnt, &self.d.way[y].money.all, &self.n);
        let warm = self.sh.warm.load(Ordering::Relaxed);
        self.line(format!("SL2 status: {} | {} | start files {} | slot {} | rows {} offers {} (SELLER's own {}) in {} slots | paper (tries good for {}) {} slots {} fills ({} early) net {:+.3} / {:+.3} ◎ | this minute wanted {} sent {}, held back: position open {} lanes {} fee cap {} gave way {} | dropped {} holes {} late {} | others' tries {} in time, {} late, no logs {} | slot {:.0} / {:.0} us, {:.0} ms after its end",
            if z.live { "LIVE" } else if z.held { "LOG (live HELD)" } else { "LOG" },
            if !self.ready() { format!("NOT READY: {}", self.errs.iter().map(|(k, e)| format!("{k}: {e}")).collect::<Vec<_>>().join("; ")) } else if (self.closed as u64) < warm { format!("warming up, {} slots left", warm - self.closed as u64) } else { format!("{} + {}", self.m.as_ref().unwrap().0.name, self.t.as_ref().unwrap().0.name) },
            self.start_age().map_or("not loaded".into(), |a| format!("{a:.1} h old at the start{}", if a > START_OLD_H { " (OVER 2 h: picks differ)" } else { "" })),
            self.closed, c.rows, c.offers, c.own, c.slots_offer, ["s", "s and s + 1"][y], m.slots, m.fills, m.early, m.plain - m.fees, m.cautious - m.fees, part[y].wanted, part[y].sent, part[y].open, part[y].lanes, part[y].fee_cap, part[y].give_way, self.sh.tap_drop.load(Ordering::Relaxed) + arbx::feeds::TRY_TAP_DROPPED.load(Ordering::Relaxed), n.holes, n.closed_late, n.in_time[0], n.late[0], arbx::feeds::TRY_TAP_NOLOGS.load(Ordering::Relaxed),
            self.us_slot.pct().0, self.us_slot.pct().1, self.lag.pct().0));
        if let Some(v) = &self.vers { let t = v.line(); self.line(t); }
        if let Some(f) = &self.fc { let j = f.json(); self.line(format!("SL2 buyer forecast ({}): ready {} | asked {} yes {} unknown {} no answer {} | {}", if self.k.fc.mode == FMode::On { "ON" } else { "log" }, j["ready"], j["asked"], j["yes"], j["unknown"], j["no_answer"], j["core"])); }
        self.rec(j, now);
    }
    pub fn finish(&mut self) -> serde_json::Value {
        let f = self.fc.as_mut().map(|f| f.finish()); let mut j = self.finish1(); if let Some(f) = f { j["forecast"] = f; } if let Some(z) = self.s3.as_mut() { j["sl3"] = z.finish(); } j
    }
    fn finish1(&mut self) -> serde_json::Value {
        if self.k.save.is_some() { if let Some(s) = self.s.take() { let (t, i) = (self.closed, std::mem::replace(&mut self.inline, true)); let j = { self.s = Some(s); self.json() }; let s = self.s.take().unwrap(); self.save_files(s.core.w, t, s.two.w, t, now_ns()); self.inline = i; return j; } }
        self.json()
    }
}
fn b64(x: &[f32; NF2]) -> String { let mut b = [0u8; NF2 * 4]; for (o, v) in b.chunks_exact_mut(4).zip(x) { o.copy_from_slice(&v.to_le_bytes()); } base64::engine::general_purpose::STANDARD_NO_PAD.encode(b) }

/// what SELLER2's thread is told
pub enum X2 { Tx(STx, u64), Try(TryTx, u64), Set(Box<Keys2>), Side(Option<Told>), /// SELLER's records (None: it has none yet)
    Y(Option<Box<(Wallets, u32)>>), Finish(crossbeam_channel::Sender<serde_json::Value>) }
/// the queue to SELLER2's thread
pub const Q_TWO: usize = 65_536;
type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// ON SELLER2'S OWN THREAD: a panic in here ends this arm alone
struct Half { k: Option<Box<Ker2>>, /// None: SELLER's thread has not said yet whether SELLER runs: nothing is judged before
    side: Option<Option<Side>> }
impl Half {
    fn with<R>(&mut self, f: impl FnOnce(&mut Ker2, Option<&Side>) -> R) -> Option<R> {
        let (k, side) = (self.k.as_mut()?, self.side.as_ref().and_then(|s| s.as_ref()));
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(k, side))) {
            Ok(r) => Some(r),
            Err(e) => {
                let k = self.k.take().unwrap();
                let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                k.sh.dead.store(true, Ordering::Release); k.sh.ready.store(false, Ordering::Release);
                k.rec(serde_json::json!({"ev": "sl2_file", "ok": false, "what": "arm died", "err": why, "slot": k.closed}), now_ns());
                k.line(format!("  SL2: its thread DIED ({why}): SELLER2 is off for this run (SELLER goes on, nothing else is touched)"));
                std::mem::forget(k);
                None
            }
        }
    }
    /// -> false: the thread ends
    fn msg(&mut self, m: X2) -> bool {
        match m {
            X2::Tx(x, now) => { self.with(|z, _| z.tx(&x, now)); }
            X2::Try(x, now) => { self.with(|z, _| z.try_(&x, now)); }
            X2::Set(k) => { self.with(|z, _| z.set(*k)); }
            X2::Side(None) => self.side = Some(None),
            X2::Side(Some(t)) => self.side.get_or_insert_with(Default::default).get_or_insert_with(Side::default).hear(t),
            X2::Y(y) => { self.with(|z, _| if z.s.is_none() { z.y = Some(y.map(|y| *y)); }); }
            X2::Finish(r) => { let j = self.with(|z, _| z.finish()); let _ = r.send(j.unwrap_or_else(|| serde_json::json!({"err": "it died"}))); return false; }
        }
        self.k.is_some()
    }
}
fn two_thread(k: Box<Ker2>, q: crossbeam_channel::Receiver<X2>, clock: Clock) {
    arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE);
    let mut h = Half { k: Some(k), side: None };
    loop {
        match q.recv_timeout(Duration::from_millis(2)) {
            Ok(m) => if !h.msg(m) { return; },
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
        if h.side.is_none() { continue; }
        let c = clock();
        if h.with(|z, s| z.tick(now_ns(), c, s)).is_none() { return; }
    }
}
/// THE WAY FROM SELLER'S THREAD TO SELLER2'S: SELLER's thread never waits for it. A full queue: the tx is lost for SELLER2 and counted (it forgets the coins: a hole);
/// everything that is no tx and no try waits in `due` and is never lost
struct Fwd { q: crossbeam_channel::Sender<X2>, due: std::collections::VecDeque<X2>, sh: Arc<Sh2>, /// what it was told last: None: nothing yet; Some(None): SELLER does not run
    told: Option<Option<u32>> }
impl Fwd {
    fn start(k: Box<Ker2>, clock: Clock) -> Option<Fwd> {
        let (q, rx) = crossbeam_channel::bounded(Q_TWO);
        let (sh, out) = (k.sh.clone(), k.out.clone());
        match std::thread::Builder::new().name("sl2-core".into()).spawn(move || two_thread(k, rx, clock)) {
            Ok(_) => Some(Fwd { q, due: Default::default(), sh, told: None }),
            Err(e) => { sh.dead.store(true, Ordering::Release); let _ = out.send(Out::Line(format!("  SL2: no thread ({e}): SELLER2 is off"))); None }
        }
    }
    fn flush(&mut self) -> bool {
        while let Some(m) = self.due.pop_front() { if let Err(crossbeam_channel::TrySendError::Full(m)) = self.q.try_send(m) { self.due.push_front(m); return false; } }
        true
    }
    fn word(&mut self, m: X2) { self.due.push_back(m); self.flush(); }
    fn feed(&mut self, m: X2) { if !self.flush() || matches!(self.q.try_send(m), Err(crossbeam_channel::TrySendError::Full(_))) { self.sh.tap_drop.fetch_add(1, Ordering::Relaxed); } }
    /// the run's end: everything still in the queue is worked off first
    fn finish(mut self, r: crossbeam_channel::Sender<serde_json::Value>) {
        for m in self.due.drain(..).chain([X2::Finish(r)]) { if let Err(e) = self.q.send_timeout(m, Duration::from_secs(1)) { if let X2::Finish(r) = e.into_inner() { let _ = r.send(serde_json::json!({"err": "it died"})); } } }
    }
}

/// WHAT SELLER'S THREAD RUNS: SELLER, and what SELLER2's thread needs is passed on to it (dip111: that thread is there only while SELLER2 is on)
pub struct Pair { pub k: Option<Box<Ker>>, two: Option<Fwd>, clock: Clock }
impl Pair {
    pub fn new(clock: Clock) -> Pair { Pair { k: None, two: None, clock } }
    /// one message of the main loop -> false: the thread ends
    pub fn msg(&mut self, m: SIn) -> bool {
        match m {
            SIn::Tx(x) => { let now = now_ns(); if let Some(k) = self.k.as_mut() { k.tx_ref(&x, now); } if let Some(z) = self.two.as_mut() { z.feed(X2::Tx(x, now)); } }
            SIn::Set(x) => if let Some(k) = self.k.as_mut() { k.set(*x); },
            SIn::Finish(r) => { let j = self.k.take().map(|mut k| k.finish()); let _ = r.send(j.unwrap_or_else(|| serde_json::json!({}))); return self.two.is_some(); }
            SIn::Stop => return false,
            SIn::On(k) => { self.off(); self.k = Some(k); }
            SIn::Off => self.off(),
            // (the old one's thread ends when its queue goes, and gives its memory back itself)
            SIn::On2(k) => self.two = Fwd::start(k, self.clock.clone()),
            SIn::Set2(x) => if let Some(z) = self.two.as_mut() { z.word(X2::Set(x)); },
            SIn::Off2 => self.two = None,
            SIn::Finish2(r) => { match self.two.take() { Some(z) => z.finish(r), None => { let _ = r.send(serde_json::json!({"err": "it died"})); } } return self.k.is_some(); }
        }
        true
    }
    fn off(&mut self) { if let Some(k) = self.k.take() { let _ = std::thread::Builder::new().name("sl1-drop".into()).spawn(move || drop(k)); } }
    pub fn try_(&mut self, x: TryTx) { let now = now_ns(); if let Some(k) = self.k.as_mut() { k.try_ref(&x, now); } if let Some(z) = self.two.as_mut() { z.feed(X2::Try(x, now)); } }
    pub fn tick(&mut self) {
        let Some(k) = self.k.as_mut() else {
            if let Some(z) = self.two.as_mut() { if z.told != Some(None) { z.told = Some(None); z.word(X2::Side(None)); } z.flush(); }
            return;
        };
        k.give(self.two.is_some()); k.tick(now_ns(), (self.clock)());
        let Some(z) = self.two.as_mut() else { return };
        let was = z.told.flatten();
        if was != Some(k.closed()) || z.told.is_none() {
            z.told = Some(Some(k.closed())); z.word(X2::Side(Some(told(k, was.unwrap_or(0)))));
            // (SELLER's records are copied right behind a slot's work: some 50 ms in which this thread does nothing else, once, when SELLER2 starts from them)
            if z.sh.want_y.swap(false, Ordering::AcqRel) { z.word(X2::Y(k.b.as_ref().map(|b| Box::new((b.y.w.clone(), k.closed()))))); }
        }
        z.flush();
    }
}
fn pair_thread(first: SIn, q: crossbeam_channel::Receiver<SIn>, tries: crossbeam_channel::Receiver<TryTx>, clock: Arc<Shared>) {
    arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE);
    let mut p = Pair::new(Arc::new(move || clock.cur_slot()));
    p.msg(first);
    loop {
        crossbeam_channel::select! {
            recv(q) -> m => match m { Ok(m) => if !p.msg(m) { return; }, Err(_) => return },
            recv(tries) -> m => if let Ok(x) = m { p.try_(x) },
            default(Duration::from_millis(2)) => {}
        }
        p.tick();
    }
}
/// SELLER's thread as the main loop holds it: there while either arm is on
#[derive(Default)]
pub struct Slt { q: Option<crossbeam_channel::Sender<SIn>>, h: Option<std::thread::JoinHandle<()>>, due: std::collections::VecDeque<SIn> }
impl Slt {
    pub fn ended(&self) -> bool { self.h.as_ref().is_some_and(|h| h.is_finished()) }
    /// a switch of an arm: kept in order; a full queue: again at the next tick
    pub fn put(&mut self, m: SIn) { self.due.push_back(m); self.flush(); }
    pub fn flush(&mut self) {
        while let Some(m) = self.due.pop_front() { match self.q.as_ref().map(|q| q.try_send(m)) { Some(Err(crossbeam_channel::TrySendError::Full(m))) => { self.due.push_front(m); return; } _ => {} } }
    }
    /// an arm goes on: onto the running thread, or onto a new one. -> its queue
    pub(super) fn on(&mut self, m: SIn, clock: &Arc<Shared>) -> std::result::Result<crossbeam_channel::Sender<SIn>, String> {
        if let (Some(q), false) = (self.q.clone(), self.ended()) { self.put(m); return Ok(q); }
        if !matches!(m, SIn::On(_) | SIn::On2(_)) { return Err("not a start".into()); }
        let (tx, rx) = crossbeam_channel::bounded::<SIn>(super::ps100_sl1::Q_TAP);
        let (tries, clock) = (arbx::feeds::try_tap_rx(), clock.clone());
        // what an earlier start left in there is old
        while tries.try_recv().is_ok() {}
        let h = std::thread::Builder::new().name("sl1-core".into()).spawn(move || pair_thread(m, rx, tries, clock)).map_err(|e| e.to_string())?;
        self.h = Some(h); self.q = Some(tx.clone()); self.due.clear();
        arbx::feeds::try_tap_set(true);
        Ok(tx)
    }
    /// an arm goes off (`last`: the other one is off too: the thread ends on the Stop, or when the queue's sender goes). Never waits
    pub fn off(&mut self, m: SIn, last: bool) {
        if !last { self.put(m); return; }
        arbx::feeds::try_tap_set(false);
        if let Some(q) = self.q.take() { let _ = q.try_send(SIn::Stop); }
        self.h = None; self.due.clear();
    }
    /// run_end: this arm's numbers (waits up to 5 s: it writes its records first)
    pub fn finish(&mut self, m: SIn, rx: crossbeam_channel::Receiver<serde_json::Value>, last: bool) -> serde_json::Value {
        self.flush();
        let sent = self.q.as_ref().is_some_and(|q| q.send_timeout(m, Duration::from_secs(1)).is_ok());
        let j = if sent { rx.recv_timeout(Duration::from_secs(4)).unwrap_or_else(|_| serde_json::json!({"err": "no answer from its thread"})) } else { serde_json::json!({"err": "its queue is full"}) };
        if last { self.q = None; self.h = None; self.due.clear(); }
        j
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Sl2 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>, pub used: bool, pub mode: M3, pub k: Keys2,
    /// the arm's queue: Some = it runs
    pub tap: Option<crossbeam_channel::Sender<SIn>>, pub sh: Arc<Sh2>, pub(super) dead: bool, set_due: bool, /// what the load is counted with; when it was last looked at; the slot the armed windows were last looked at for
    cap: Option<Cap>, cap_at: Option<Instant>, armed_at: u64, /// the sending part (ps112_sl2live.rs)
    pub lv: super::ps112_sl2live::Lv2, pub ctl_changes: u64, pub ctl_errors: u64, pub no_threads: bool,
    #[cfg(test)]
    pub parked: Option<(Box<Ker2>, crossbeam_channel::Receiver<SIn>)>,
}
impl Default for Sl2 {
    fn default() -> Sl2 { Sl2 { ctl: None, used: false, mode: M3::Off, k: Keys2::default(), tap: None, sh: Arc::new(Sh2::default()), dead: false, set_due: false, cap: None, cap_at: None, armed_at: 0, lv: Default::default(), ctl_changes: 0, ctl_errors: 0, no_threads: cfg!(test),
        #[cfg(test)]
        parked: None } }
}
impl PsLive {
    pub(super) fn sl2_start(&mut self) {
        self.sl2 = Sl2 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.sl2_ctl_check(true);
    }
    pub(super) fn sl2_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.sl2.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.sl2.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.sl2.ctl.as_mut() { c.1 = mt; }
        let (cur, cap) = (self.sl2.k.clone(), self.cfg.size_cap);
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, &cur, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", &cur, cap), Err(e) => Err(e.to_string()) };
        self.sl2_apply(got, &path);
    }
    pub(super) fn sl2_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip111").is_none() { r["dip111"] = true.into(); } r["t"] = now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn sl2_state(&self) -> serde_json::Value {
        let mut j = serde_json::json!({K_MODE: self.sl2.mode.s()});
        for (k, v) in self.sl2.k.state() { j[k] = v; }
        // dip114: SELLER 3's mode as it runs, not as it is asked for
        if self.sl2.k.s3.live && !self.sl3.lv.on { j["sl3_mode"] = "log".into(); }
        j
    }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn sl2_apply(&mut self, got: std::result::Result<Ctl2, String>, path: &str) {
        let c = match got { Ok(c) => c, Err(e) => { if self.sl2.used { self.sl2.ctl_errors += 1; self.sl2_out(false, serde_json::json!({"key": "the file", "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip111: the control file is not taken ({e}): nothing changes")); } return } };
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.sl2.used = true; }
        if !self.sl2.used { return; }
        for (k, e) in c.errs.clone() {
            self.sl2.ctl_errors += 1;
            self.sl2_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip111: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.sl2_state();
        let ch = self.sl2.k != c.k;
        self.sl2.k = c.k;
        if ch { self.sl2.cap_at = None; }
        // "live" is the sending part's word
        self.sl2.lv.unset = c.unset;
        let (want, no) = self.sl2_lv_want(match c.mode { Kv::Absent => Some(M3::Off), Kv::Val(m) => Some(m), Kv::Bad => None });
        // (said once for as long as the reason is the same)
        if let Some(e) = no { self.sl2_no(&e, path); }
        self.sl2.mode = want;
        if want == M3::Off { self.sl2_thread_stop(); } else if self.sl2.tap.is_none() { self.sl2_thread_start(); } else if ch { self.sl2.set_due = true; self.sl2_set(); }
        // dip114: SELLER 3's "live" (one branch until the file asked for it once)
        if self.sl2.k.s3.live || self.sl3.lv.any() { self.sl3_apply(path); } else { self.sl3.lv.log = self.sl2.mode != M3::Off && self.sl2.k.s3.on; }
        self.sl2_moved(was, path);
    }
    /// a "live" that does not run now, and why
pub(super) fn sl2_no(&mut self, e: &str, path: &str) {
        // (nobody has to write anything: it goes live by itself)
        let waits = e.starts_with("warming up") || e.starts_with("its files are not loaded");
        let mut j = serde_json::json!({"key": K_MODE, "err": e, "kept": self.sl2.mode.s(), "path": path}); if waits { j["waits"] = true.into(); }
        self.sl2_out(false, j, format!("  PRESEND LIVE LEDGER MODES dip111: \"{K_MODE}\" \"live\" {} ({e}): log", if waits { "WAITS and goes live by itself" } else { "REFUSED" }));
    }
    /// the mode and the keys are what they are now: to the sending part, and one line old -> new for every one that changed
    pub(super) fn sl2_moved(&mut self, was: serde_json::Value, path: &str) {
        // (one branch until it is live once)
        if self.sl2.lv.run || self.sl2.mode == M3::Live { self.sl2_lv_sync(); }
        self.sl2_lv_say();
        let now_s = self.sl2_state();
        if now_s == was { return; }
        self.sl2.ctl_changes += 1;
        let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
        for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
        // dip114: a key that stands in the state only when it is not the default (SELLER 3's, the forecast's) and is gone now: said too
        for (key, v) in was.as_object().into_iter().flatten() { if now_s.get(key).is_none() { ch[key] = serde_json::Value::Null; old[key] = v.clone(); txt.push(format!("{key} {v} -> null")); } }
        let m = match self.sl2.mode { M3::Off => "SELLER2 OFF: nothing".to_string(), M3::Live => self.sl2_lv_meaning(), _ => format!("SELLER2 LOG: scores the three largest holders of every young coin for slot s at the end of s-2, SELLER's own picks {}, one position; size at most {} SOL | paper only, nothing is sent", match self.sl2.k.own { OwnM::Off => "left out", _ => "first" }, self.sl2.k.size_max) };
        self.sl2_out(true, serde_json::json!({"dip111": ch, "was": {"dip111": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip111: {} ({path}) | {m}", txt.join(", ")));
    }
    /// the new keys to the thread; a full queue: again at the next tick
    fn sl2_set(&mut self) {
        if !std::mem::take(&mut self.sl2.set_due) { return; }
        let m = SIn::Set2(Box::new(self.sl2.k.clone()));
        if self.sl2.no_threads { if let Some(t) = self.sl2.tap.as_ref() { let _ = t.try_send(m); } } else { self.slt.put(m); }
    }
    fn sl2_thread_start(&mut self) {
        let sh = Arc::new(Sh2::default());
        let ker = Box::new(Ker2::new(self.sl2.k.clone(), self.user, self.out.clone(), sh.clone()));
        self.sl2.sh = sh; self.sl2.dead = false; self.sl2.cap = None; self.sl2.cap_at = None;
        #[cfg(test)]
        if self.sl2.no_threads { let (tx, rx) = crossbeam_channel::bounded::<SIn>(super::ps100_sl1::Q_TAP); self.sl2.tap = Some(tx); self.sl2.parked = Some((ker, rx)); return; }
        match self.slt.on(SIn::On2(ker), &self.sh) {
            Ok(t) => self.sl2.tap = Some(t),
            Err(e) => { self.rec(serde_json::json!({"ev": "sl2_file", "ok": false, "what": "no thread", "err": e.to_string(), "t": now_ns()})); self.line(format!("  SL2: no thread ({e}): off")); }
        }
    }
    fn sl2_thread_stop(&mut self) {
        if self.sl2.tap.take().is_none() || self.sl2.no_threads { return; }
        self.slt.off(SIn::Off2, self.sl1.tap.is_none());
    }
    /// THE LOAD (log only): what the sender could take now: tries and lanes by the leader's kind (the send plan's cell "sl2", else "sl1", else today's route), the rate
    /// limits, the arm's own fee cap; and once a slot whether T2, RA or BOTH has an armed window
    pub(super) fn sl2_cap(&self) -> Cap {
        let l = &self.sl2.k.l;
        let sp = &self.bh90.sp1;
        let arm = (sp.eff.0 == M3::Live && l.cell != 2).then_some(()).and_then(|_| sp.f[0].plan.as_ref()).and_then(|p| if l.cell == 0 { p.arm("sl2").or_else(|| p.arm("sl1")) } else { p.arm("sl1") });
        let routes = ps62g::routes_of(&self.cfg.routes);
        let route = |c: &str| routes.iter().find(|r| r.0 == c).or_else(|| routes.iter().find(|r| r.0 == "default")).map_or(1, |r| r.1.len() as u32);
        let mut c = Cap { rate: self.cfg.max_per_sec as f64, lane_rate: self.cfg.path_max_per_sec as f64, give_way: l.give_way, fee_cap: if l.fees == arbx::seller_live::OFF { f64::INFINITY } else { l.fees as f64 / 1e9 }, ..Cap::default() };
        for (i, (lt, class)) in [(0, "bam"), (1, "harmonic"), (2, "jito"), (4, "default")].into_iter().enumerate() {
            let cell = arm.and_then(|a| a.cells[lt].as_ref());
            c.k[i] = cell.and_then(|c| c.tries).unwrap_or(l.k).min(l.max_tries);
            c.lanes[i] = cell.and_then(|c| c.lanes.as_ref()).map_or_else(|| route(class), |v| { let mut v = v.clone(); v.sort(); v.dedup(); v.len() as u32 }).max(1);
        }
        c
    }
    fn sl2_load_feed(&mut self) {
        if self.sl2.tap.is_none() { return; }
        let s = self.sh.cur_slot();
        if s != self.sl2.armed_at {
            self.sl2.armed_at = s;
            if self.wins.values().any(|w| w.disarmed.is_none() && matches!(self.x90_kind_name(w.id), "t2" | "rearm" | "sr1")) { self.sl2.sh.armed.add(s, 1); }
        }
        if self.sl2.cap_at.is_some_and(|t| t.elapsed() < CTL_EVERY) { return; }
        self.sl2.cap_at = Some(Instant::now());
        let c = self.sl2_cap();
        if self.sl2.cap == Some(c) { return; }
        self.sl2.cap = Some(c);
        *self.sl2.sh.cap.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
        self.sl2.sh.cap_new.store(true, Ordering::Release);
    }
    /// a try of any other arm went out for `slot` (drain_atts)
    #[inline]
    pub(super) fn sl2_other_try(&self, w: u64, slot: u64) { if self.sl2.tap.is_some() && self.sh.f47.sl2.get(w).is_none() { self.sl2.sh.others.add(slot, 1); } }
    pub(super) fn sl2_tick(&mut self) {
        self.sl2_ctl_check(false);
        self.sl2_set();
        self.sl2_load_feed();
        self.slt.flush();
        if self.sl2.tap.is_some() && !self.sl2.dead && (self.slt.ended() || self.sl2.sh.dead.load(Ordering::Acquire)) {
            let whole = self.slt.ended();
            self.sl2.dead = true;
            self.sl2_thread_stop();
            self.rec(serde_json::json!({"ev": "sl2_file", "ok": false, "what": "thread died", "whole": whole, "t": now_ns()}));
            self.line("  SL2: its thread DIED: the SELLER2 arm is off for this run (nothing else is touched)".into());
            // (a coin it holds is sold by its rules all the same: they run on the main loop)
            if self.sl2.mode == M3::Live { let was = self.sl2_state(); self.sl2.mode = M3::Log; self.sl2.lv.held = true; self.sl2_moved(was, "its thread died"); }
        }
        // a "live" that waited for the files or for the coins of the last 300 slots
        if self.sl2.lv.asked && self.sl2.mode == M3::Log { let was = self.sl2_state(); let path = self.sl2.ctl.as_ref().map_or(String::new(), |c| c.0.clone()); if self.sl2_lv_again(&path) { self.sl2_moved(was, &path); } }
        if self.sl2.lv.run { self.sl2_lv_tick(); }
        if self.sl3.lv.any() { self.sl3_tick(); }
    }
    pub(super) fn sl2_fs(&self) -> Option<serde_json::Value> { self.sl2.used.then(|| self.sl2_state()) }
    /// run_end: the arm's numbers; None: "sl2" never on
    pub(super) fn sl2_finish(&mut self) -> Option<serde_json::Value> {
        if !self.sl2.used { return None; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let mut j = match self.sl2.tap.take() {
            #[cfg(test)]
            Some(_) if self.sl2.no_threads => self.sl2.parked.as_mut().map(|p| p.0.finish()).unwrap_or_else(|| serde_json::json!({})),
            Some(_) => { let last = self.sl1.tap.is_none(); if last { arbx::feeds::try_tap_set(false); } self.slt.finish(SIn::Finish2(tx), rx, last) }
            None => serde_json::json!({}),
        };
        j["mode"] = self.sl2.mode.s().into(); j["dead"] = self.sl2.dead.into(); j["ctl_changes"] = self.sl2.ctl_changes.into(); j["ctl_errors"] = self.sl2.ctl_errors.into(); if self.sl2.lv.run { j["live"] = self.sl2_lv_json(); } if self.sl3.lv.run { j["sl3_live"] = self.sl3_lv_json(); } j["keys"] = self.sl2_state();
        Some(j)
    }
}
#[cfg(test)]
#[path = "dip111_sl2_tests.rs"]
pub(super) mod dip111_sl2_tests;
#[cfg(test)]
#[path = "dip113_vers_tests.rs"]
mod dip113_vers_tests;
