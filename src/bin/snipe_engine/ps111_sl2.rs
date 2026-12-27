// =====================================================================================================================
// dip111 SELLER2 ("sl2", 28 Dec 2026): THE SECOND SCORE. At the end of slot s-2 one model (trees over 156 inputs) says for each of the three biggest holders of every
// coin 3 to 300 slots old how likely a try behind HIS sale in slot s is filled and what a filled one is worth; the best coins over a bar are what the tries of slot s
// wait for on chain, as SELLER's. SELLER's own picks (both of its models) stand first in the ranking. This file scores, ranks and logs: it signs nothing and sends
// nothing. THE SENDING PART is ps112_sl2live.rs.
// The pure core (it runs in the tape tool too, src/bin/sl2_replay.rs): src/seller.rs (143 inputs, wallets' records), src/seller2.rs (the 13 of others' tries),
// src/seller2_model.rs (the model file), src/seller2_pick.rs (the table file, the ranking), src/seller2_book.rs (a slot's offers, the paper), src/seller2_pre.rs.
//
// ONE THREAD WITH SELLER ("sl1-core", below the main loop's priority): SELLER's work on a tx, a try, a slot always comes first, its picks of the slot are out before
// this arm starts on it. Each arm has its own coins, records, balances and clock state; either runs without the other. A panic in here ends this arm alone.
// Files are read by a thread of their own ("sl2-load") and taken over between two slots; the copies for a save are made right behind a slot and written there too.
//
// KEYS (the ledger control file; no "sl2" key = the engine without it, byte for byte). A value that is refused leaves the one in force; a file that is no JSON changes
// nothing; every change is one line old -> new:
//   sl2 off | log | live (ps112_sl2live.rs says what live needs)
//   sl2_model + sl2_model_sha256 (SL2M: trees and bin edges) · sl2_table + sl2_table_sha256 (JSON: which outputs, the bands, SELLER's own picks) ·
//   sl2_state + sl2_state_sha256 (SL2S: the wallets as triers) · sl2_state_y + sl2_state_y_sha256 (SL1S: the wallets as traders; or the word "seller": taken from the
//   running SELLER, no gap) · sl2_max_age_h 24 (of the two start files) · sl2_model_age_h 0 (0: not asked; else the model's head must say its last slot)
//     every file needs its sha256; one with another content, too old or with other inputs is refused aloud and THE OLD ONE STAYS; a model and a table that are changed
//     together are taken together or not at all; the start files count at the arm's next start
//   sl2_save (a path prefix: .sl1s and .sl2s are written every sl2_save_min 30 and at the end; absent = never) · sl2_grace_ms 10 · sl2_grace2_ms 25 · sl2_ours [..]
//   THE NUMBERS THAT MAY STAND OVER THE TABLE'S: sl2_bar · sl2_limit · sl2_share · sl2_size (each a number, or "table", the default) · sl2_size_max 0.49 (wins over all)
//   sl2_own leave | take | off: SELLER's own picks in the ranking: leave (the default) = they keep their place and SELLER buys them (on log: nobody does); take = this
//     arm buys them, with SELLER's settings, while SELLER is not live; off = they are not in the ranking
//   sl2_place 40 (the paper's place behind the sale) · sl2_log_bar 0.010 and sl2_log_share 0.0625: this share of the rows over that score which were not picked is
//     written with its inputs too
// RECORDS: sl2_file (a file loaded / refused / written, a hole), sl2_pick (every offer: its 156 inputs as "x", base64 of f32 little endian, their hash, score, bar,
// limit, size, whether SELLER's own pick stands before it), sl2_row (the sample), sl2_would_fill (26 slots later), sl2_tries (each 256 slots: others' tries told in
// time, told after the slot was judged, by slot), sl2_status + "SL2 status:" each minute; run_end "dip111_seller2"; the filter state part "dip111_seller2".
// =====================================================================================================================
use super::ps100_sl1::{Ker, SIn, STx};
use super::ps55_mh1::{Kv, M3};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::feeds::TryTx;
use arbx::seller::two::book::{Desk, OwnPick, Pick2, Rules, Would2};
use arbx::seller::two::{self, model::Model2, pick::Table, Two, Wts, NF2};
use arbx::seller::{self as sl, Core, Named, Wallets};
use arbx::seller_both::Real;
use arbx::seller_pre;
use base64::Engine as _;
use std::collections::BTreeMap;

pub const K_MODE: &str = "sl2";
pub const KEYS: [&str; 24] = ["sl2_model", "sl2_model_sha256", "sl2_table", "sl2_table_sha256", "sl2_state", "sl2_state_sha256", "sl2_state_y", "sl2_state_y_sha256", "sl2_max_age_h", "sl2_model_age_h", "sl2_save", "sl2_save_min", "sl2_grace_ms", "sl2_grace2_ms", "sl2_ours",
    "sl2_bar", "sl2_limit", "sl2_share", "sl2_size", "sl2_size_max", "sl2_own", "sl2_place", "sl2_log_bar", "sl2_log_share"];
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: u64 = 60_000_000_000;
const FILES_EVERY: u64 = 30_000_000_000;
const AHEAD: u32 = 150;
const SILENT: u32 = 25;
const SLOT_H: f64 = 0.216 / 3600.0;
/// the coins of this many slots must have been seen from their birth before a pick is worth money (the inputs look that far back)
pub const WARM: u32 = 300;
/// the others' tries are told slot by slot in blocks of this many, this many slots after the block's last one
const BLOCK: u32 = 256;
const BLOCK_WAIT: u32 = 16;

/// a file: where, its sha256 (each as the control file says it)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fl { pub path: Option<String>, pub sha: Option<String> }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OwnM { Leave, Take, Off }
impl OwnM { pub fn s(self) -> &'static str { match self { OwnM::Leave => "leave", OwnM::Take => "take", OwnM::Off => "off" } } }
#[derive(Clone, Debug, PartialEq)]
pub struct Keys2 {
    pub model: Fl, pub table: Fl, pub state: Fl, pub state_y: Fl, pub age_h: f64, pub model_age_h: f64, pub save: Option<String>, pub save_min: u64, pub grace_ms: u64, pub grace2_ms: u64, pub ours: Vec<Pk>,
    pub bar: Option<f64>, pub limit: Option<f64>, pub share: Option<f64>, pub size: Option<f64>, pub size_max: f64, pub own: OwnM, pub place: u32, pub log_bar: f64, pub log_share: f64,
}
impl Default for Keys2 {
    fn default() -> Keys2 {
        Keys2 { model: Fl::default(), table: Fl::default(), state: Fl::default(), state_y: Fl::default(), age_h: 24.0, model_age_h: 0.0, save: None, save_min: 30, grace_ms: 10, grace2_ms: 25, ours: Vec::new(),
            bar: None, limit: None, share: None, size: None, size_max: 0.49, own: OwnM::Leave, place: 40, log_bar: 0.010, log_share: 0.0625 }
    }
}
impl Keys2 {
    pub fn rules(&self) -> Rules { Rules { bar: self.bar, limit: self.limit, share: self.share, size: self.size, size_max: self.size_max, place: self.place, own: self.own != OwnM::Off } }
    /// every key's value in force
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let t = |x: Option<f64>| x.map_or_else(|| "table".into(), serde_json::Value::from);
        let f = |x: &Fl| [x.path.clone().into(), x.sha.clone().into()];
        let [a, b] = f(&self.model); let [c, d] = f(&self.table); let [e, g] = f(&self.state); let [h, i] = f(&self.state_y);
        KEYS.into_iter().zip([a, b, c, d, e, g, h, i, self.age_h.into(), self.model_age_h.into(), self.save.clone().into(), self.save_min.into(), self.grace_ms.into(), self.grace2_ms.into(), serde_json::json!(self.ours.iter().map(b58).collect::<Vec<_>>()),
            t(self.bar), t(self.limit), t(self.share), t(self.size), self.size_max.into(), self.own.s().into(), self.place.into(), self.log_bar.into(), self.log_share.into()]).collect()
    }
}
fn int(x: &serde_json::Value, lo: u64, hi: u64) -> Result<u64, String> { x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}")) }
fn flt(x: &serde_json::Value, lo: f64, hi: f64) -> Result<f64, String> { x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}")) }
fn tab(x: &serde_json::Value, lo: f64, hi: f64) -> Result<Option<f64>, String> { if x.as_str() == Some("table") { Ok(None) } else { flt(x, lo, hi).map(Some).map_err(|e| format!("{e}, or \"table\"")) } }
fn txt(x: &serde_json::Value) -> Result<String, String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".into()) }
fn sha(x: &serde_json::Value) -> Result<String, String> { txt(x)?.to_ascii_lowercase().parse::<String>().ok().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(|| "64 hex digits".into()) }
/// one key into `k` (Err: refused, `k` unchanged). `cap`: the run's per-buy cap (lamports)
fn set_key(k: &mut Keys2, key: &str, x: &serde_json::Value, cap: u64) -> Result<(), String> {
    let top = cap as f64 / 1e9;
    match key {
        "sl2_model" => k.model.path = Some(txt(x)?), "sl2_model_sha256" => k.model.sha = Some(sha(x)?), "sl2_table" => k.table.path = Some(txt(x)?), "sl2_table_sha256" => k.table.sha = Some(sha(x)?),
        "sl2_state" => k.state.path = Some(txt(x)?), "sl2_state_sha256" => k.state.sha = Some(sha(x)?), "sl2_state_y" => k.state_y.path = Some(txt(x)?), "sl2_state_y_sha256" => k.state_y.sha = Some(sha(x)?),
        "sl2_max_age_h" => k.age_h = flt(x, 0.1, 240.0)?, "sl2_model_age_h" => k.model_age_h = flt(x, 0.0, 2_400.0)?,
        "sl2_save" => k.save = Some(txt(x)?), "sl2_save_min" => k.save_min = int(x, 1, 1_440)?, "sl2_grace_ms" => k.grace_ms = int(x, 0, 200)?, "sl2_grace2_ms" => k.grace2_ms = int(x, 0, 200)?,
        "sl2_ours" => {
            const W: &str = "a list of up to 32 base58 addresses";
            k.ours = x.as_array().filter(|a| a.len() <= 32).ok_or(W)?.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect::<Result<_, _>>()?
        }
        "sl2_bar" => k.bar = tab(x, 0.0, 1.0)?, "sl2_limit" => k.limit = tab(x, 0.01, 0.9)?, "sl2_share" => k.share = tab(x, 0.01, 0.99)?, "sl2_size" => k.size = tab(x, 0.001, top)?, "sl2_size_max" => k.size_max = flt(x, 0.001, top)?,
        "sl2_own" => k.own = match x.as_str() { Some("leave") => OwnM::Leave, Some("take") => OwnM::Take, Some("off") => OwnM::Off, _ => return Err("leave | take | off".into()) },
        "sl2_place" => k.place = int(x, 0, 2_000)? as u32, "sl2_log_bar" => k.log_bar = flt(x, 0.0, 1.0)?, "sl2_log_share" => k.log_share = flt(x, 0.0, 1.0)?,
        _ => return Err("unknown sl2 key".into()),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct Ctl2 { pub mode: Kv<M3>, pub k: Keys2, pub errs: Vec<(String, String)>, pub any: bool }
/// the control file's sl2 keys (pure): absent = the default, refused = the value in force (`cur`'s). Err: not a JSON object: nothing changes
pub fn ctl_parse(b: &[u8], cur: &Keys2, cap: u64) -> std::result::Result<Ctl2, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut k = Keys2::default();
    if k.size_max * 1e9 > cap as f64 { k.size_max = cap as f64 / 1e9; }
    let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS {
        let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue };
        if let Err(w) = set_key(&mut k, key, x, cap) {
            errs.push((key.to_string(), format!("\"{key}\": {x} ({w})")));
            if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v, cap); }
        }
    }
    for key in o.keys() { if key.starts_with("sl2") && key != K_MODE && !KEYS.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown sl2 key"))); } }
    let any = o.keys().any(|k| k.starts_with("sl2"));
    Ok(Ctl2 { mode, k, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- the files
/// what the loader is asked for: the files that are to change, and the start files with (if "seller") the running SELLER's records and their last slot
struct Want { model: Option<Fl>, table: Option<Fl>, start: Option<(Fl, Fl, Option<(Wallets, u32)>)>, own: Vec<Pk>, at: u32, age_h: f64, model_age_h: f64 }
pub struct Start { pub core: Core, pub two: Two, pub slot: (u32, u32), pub n: (usize, usize), pub mb: usize }
#[derive(Default)]
struct Got { model: Option<(Fl, Result<Model2, String>)>, table: Option<(Fl, Result<Table, String>)>, start: Option<(&'static str, Result<Box<Start>, String>)>, ms: f64 }
fn gap_h(at: u32, slot: u32) -> f64 { (at.saturating_sub(slot) as f64 * SLOT_H * 1e4).round() / 1e4 }
fn age_err(at: u32, slot: u32, max: f64, key: &str) -> Option<String> {
    if at == 0 { return Some("the chain's slot is not known yet".into()); }
    if slot > at { return Some(format!("its last slot {slot} is ahead of the chain's {at}")); }
    let g = gap_h(at, slot);
    (g > max).then(|| format!("{g:.1} h old ({key} {max})"))
}
/// a file's bytes, only with the sha256 the control file says
fn read_sha(f: &Fl, key: &str) -> Result<(String, Vec<u8>), String> {
    let p = f.path.clone().ok_or_else(|| format!("no \"{key}\""))?;
    let want = f.sha.as_ref().ok_or_else(|| format!("no \"{key}_sha256\""))?;
    let b = std::fs::read(&p).map_err(|e| format!("{p}: {e}"))?;
    let h = two::model::sha_hex(&b);
    if h != *want { return Err(format!("{p}: sha256 {}.., the control file says {}..", &h[..12], &want[..12])); }
    Ok((p, b))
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
        let (wts, s2) = match read_sha(&s, "sl2_state").and_then(|(p, b)| { drop(b); two::pre::load(&p, 1 << 18) }).and_then(|(w2, slot, _)| match age_err(w.at, slot, w.age_h, "sl2_max_age_h") { Some(e) => Err(e), None => Ok((w2, slot)) }) { Ok(x) => x, Err(e) => return two("state", Err(e)) };
        let (wl, s1) = match seller {
            Some(x) => x,
            None => match read_sha(&y, "sl2_state_y").and_then(|(p, b)| { drop(b); seller_pre::load(&p, 1 << 20) }).and_then(|(w1, h)| match age_err(w.at, h.slot, w.age_h, "sl2_max_age_h") { Some(e) => Err(e), None => Ok((w1, h.slot)) }) { Ok(x) => x, Err(e) => return two("state_y", Err(e)) },
        };
        let (n, mb) = ((wl.len(), wts.len()), (wl.bytes() + wts.bytes()) >> 20);
        let mut core = Core::new(None, wl, &w.own, true);
        core.keep_x = Some(Vec::new());
        two("start", Ok(Box::new(Start { core, two: Two::new(wts, &w.own), slot: (s1, s2), n, mb })))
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
    pub want: AtomicBool, pub picks: Mutex<Vec<(Vec<Pick2>, u64)>>, pub n_picks: std::sync::atomic::AtomicUsize, pub state: Mutex<Said2> }
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub tx: u64, pub trades: u64, pub creates: u64, pub tries: u64, pub tries_twice: u64, pub tries_other: u64, pub tries_many: u64, pub bad_slot: u64, pub forced: u64, pub holes: u64, pub saves: u64, pub save_errs: u64, pub closed: u64, pub closed_late: u64, pub swaps: u64, pub refused: u64, pub rows_logged: u64,
    /// others' tries on a coin 0 to 300 slots old / on anything else: told in time, told after the slot was judged; those by how late (`LATE_MS`)
    pub in_time: [u64; 2], pub late: [u64; 2], pub late_ms: [[u64; 7]; 2] }
pub const LATE_MS: [u64; 6] = [10, 25, 50, 100, 200, 500];
fn r9(x: f64) -> f64 { (x * 1e9).round() / 1e9 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
pub const LEAD: [&str; 4] = ["bam", "harmonic", "jito", "rest"];
/// the study's four kinds of leader (its fees are by them)
pub fn lead_kind(slot: u64) -> u8 { match crate::lat::leader_of(slot).map(|l| crate::lat::class(&l.1)) { Some("bam") => 0, Some("harmonic") => 1, Some("jito") => 2, _ => 3 } }

/// THE KERNEL (its tests drive it without a thread)
pub struct Ker2 {
    pub s: Option<Box<Start>>, pub m: Option<(Model2, Fl)>, pub t: Option<(Table, Fl)>, at_out: (usize, usize), pub d: Desk, pub real: Real, pub k: Keys2, user: Pk, out: crossbeam_channel::Sender<Out>, pub sh: Arc<Sh2>,
    /// true: files are read where they are asked for (the tests)
    pub inline: bool, job: Option<crossbeam_channel::Receiver<Got>>, asked_at: u64, errs: BTreeMap<&'static str, String>,
    seen: u32, t_seen: BTreeMap<u32, u64>, t_seen2: BTreeMap<u32, u64>, pub closed: u32, pub clock: u32, drops: u64, t_clock: u64,
    born: FxHashMap<u64, u32>, txs: Vec<(u32, FxHashSet<u32>)>, ours: FxHashSet<u64>, t_closed: Vec<(u32, u64)>, by_slot: BTreeMap<u32, [u16; 4]>, block: u32,
    pub n: Cnt, us_tx: Ring, us_try: Ring, us_slot: Ring, us_max: f32, lag: Ring, last_status: u64, last_save: u64, save_step: Option<Wallets>, named: Vec<Named>, done: Vec<Would2>, own: Vec<OwnPick>,
    #[cfg(test)]
    pub panic_at: u32,
}
impl Ker2 {
    pub fn new(k: Keys2, user: Pk, out: crossbeam_channel::Sender<Out>, sh: Arc<Sh2>) -> Ker2 {
        let mut s = Ker2 { s: None, m: None, t: None, at_out: (0, 0), d: Desk::default(), real: Real::default(), k, user, out, sh, inline: false, job: None, asked_at: 0, errs: BTreeMap::new(), seen: 0, t_seen: BTreeMap::new(), t_seen2: BTreeMap::new(), closed: 0, clock: 0, drops: 0, t_clock: 0,
            born: FxHashMap::default(), txs: vec![(0, FxHashSet::default()); 64], ours: FxHashSet::default(), t_closed: vec![(0, 0); 64], by_slot: BTreeMap::new(), block: 0, n: Cnt::default(), us_tx: Ring::default(), us_try: Ring::default(), us_slot: Ring::default(), us_max: 0.0, lag: Ring::default(),
            last_status: 0, last_save: 0, save_step: None, named: Vec::new(), done: Vec::new(), own: Vec::new(),
            #[cfg(test)]
            panic_at: 0 };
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
    }
    pub fn ready(&self) -> bool { self.s.is_some() && self.m.is_some() && self.t.is_some() }

    /// THE FILES: what is missing or was changed is asked for; what came is taken over (called between two slots). `ker`: the running SELLER
    fn files(&mut self, now: u64, ker: Option<&Ker>, behind: bool) {
        if let Some(r) = self.job.as_ref() { match r.try_recv() { Ok(g) => { self.job = None; self.take(g, now); } Err(crossbeam_channel::TryRecvError::Empty) => return, Err(_) => { self.job = None; self.say("loader", None, "its thread died".into(), now); } } }
        if self.at() == 0 || (self.asked_at != 0 && now < self.asked_at + FILES_EVERY) { return; }
        let (m, t) = (self.m.as_ref().map(|x| &x.1) != Some(&self.k.model), self.t.as_ref().map(|x| &x.1) != Some(&self.k.table));
        if !m && !t && self.s.is_some() { return; }
        // (SELLER's records are copied right behind a slot's work: some 50 ms in which this thread does nothing else)
        if self.s.is_none() && self.k.state_y.path.as_deref() == Some("seller") && !behind && ker.is_some() { return; }
        self.asked_at = now.max(1);
        let start = if self.s.is_some() { None } else {
            let give = if self.k.state_y.path.as_deref() == Some("seller") {
                match ker.and_then(|k| k.b.as_ref().map(|b| (b.y.w.clone(), k.closed()))) { Some(x) => Some(x), None => { self.say("state_y", None, "\"seller\": SELLER does not run or has no records yet".into(), now); self.asked_at = now.saturating_sub(FILES_EVERY - 1_000_000_000).max(1); None } }
            } else { None };
            if give.is_none() && self.k.state_y.path.as_deref() == Some("seller") { None } else { Some((self.k.state.clone(), self.k.state_y.clone(), give)) }
        };
        let w = Want { model: m.then(|| self.k.model.clone()), table: t.then(|| self.k.table.clone()), start, own: self.own_wallets(), at: self.at(), age_h: self.k.age_h, model_age_h: self.k.model_age_h };
        if self.inline { let g = load(w); self.take(g, now); return; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        match std::thread::Builder::new().name("sl2-load".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); let _ = tx.send(load(w)); }) { Ok(_) => self.job = Some(rx), Err(e) => self.say("loader", None, format!("no thread: {e}"), now) }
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
                self.rec(serde_json::json!({"ev": "sl2_file", "what": "start", "ok": true, "state": self.k.state.path, "state_y": self.k.state_y.path, "wallets": s.n.0, "triers": s.n.1, "mb": s.mb, "slot_y": s.slot.0, "slot": s.slot.1, "gap_h_y": g1, "gap_h": g2, "ms": ms}), now);
                self.line(format!("  SL2 start files loaded: {} wallets as traders up to slot {} ({g1:.1} h ago), {} as triers up to slot {} ({g2:.1} h ago), {} MB in {ms:.0} ms", s.n.0, s.slot.0, s.n.1, s.slot.1, s.mb));
                self.errs.remove("state"); self.errs.remove("state_y"); self.s = Some(s); self.warm_from(0);
            }
        } }
        let (mut nm, mut nt) = (None, None);
        if let Some((f, r)) = g.model { match r { Ok(m) => nm = Some((m, f)), Err(e) => self.say("model", Some(&f), e, now) } }
        if let Some((f, r)) = g.table { match r { Ok(t) => nt = Some((t, f)), Err(e) => self.say("table", Some(&f), e, now) } }
        // (a pair that was asked for together and of which one failed: the other one waits for it, if the old partner does not fit)
        let at = { let (Some(m), Some(t)) = (nm.as_ref().or(self.m.as_ref()), nt.as_ref().or(self.t.as_ref())) else { if nm.is_some() { self.m = nm; } if nt.is_some() { self.t = nt; } return };
            match (m.0.out(&t.0.p), m.0.out(&t.0.money)) { (Some(a), Some(b)) => Ok((a, b)), (a, _) => Err(format!("the model {} has no output \"{}\" the table {} asks for", m.0.name, if a.is_none() { &t.0.p } else { &t.0.money }, t.0.name)) } };
        let at = match at { Ok(x) => x, Err(e) => { if let Some((_, f)) = nm { self.say("model", Some(&f), e.clone(), now); } if let Some((_, f)) = nt { self.say("table", Some(&f), e, now); } return } };
        for (what, n) in [("model", nm.as_ref().map(|m| (m.0.name.clone(), m.0.sha256.clone(), m.1.path.clone(), serde_json::json!({"trees": m.0.trees(), "inputs": m.0.at.len(), "outputs": m.0.outs.iter().map(|o| o.name.clone()).collect::<Vec<_>>(), "slot": m.0.head["slot"], "train": m.0.head["train"]})))),
            ("table", nt.as_ref().map(|t| (t.0.name.clone(), t.0.sha256.clone(), t.1.path.clone(), serde_json::json!({"bands": t.0.bands.len(), "p": t.0.p, "money": t.0.money}))))] {
            let Some((name, sh, path, more)) = n else { continue };
            let old = match what { "model" => self.m.as_ref().map(|m| m.0.sha256.clone()), _ => self.t.as_ref().map(|t| t.0.sha256.clone()) };
            let mut j = serde_json::json!({"ev": "sl2_file", "what": what, "ok": true, "name": name, "sha256": sh, "was": old, "path": path, "ms": ms});
            for (k, v) in more.as_object().unwrap() { j[k] = v.clone(); }
            self.rec(j, now);
            self.line(format!("  SL2 {what} {} -> {name} ({}..), in force from the end of slot {} on", old.as_ref().map_or("none".into(), |o| format!("{}..", &o[..8])), &sh[..8], self.closed + 1));
            self.n.swaps += old.is_some() as u64; self.errs.remove(what);
        }
        if nm.is_some() { self.m = nm; } if nt.is_some() { self.t = nt; }
        self.at_out = at;
        self.sh.ready.store(self.ready(), Ordering::Release);
    }
    /// the picks count from WARM slots after the first slot that is seen whole
    fn warm_from(&mut self, slot: u32) { let s = if self.s.is_some() { self.closed.max(self.at()).max(slot) as u64 + WARM as u64 } else { 0 }; self.sh.warm.store(s, Ordering::Release); self.sh.ready.store(self.ready(), Ordering::Release); }
    /// something is missing in what this thread saw: the coins and what is open are forgotten, the wallets' records stay
    fn hole(&mut self, why: &'static str, slot: u32, now: u64) {
        self.n.holes += 1;
        if let Some(s) = self.s.as_mut() { s.core.forget(); s.two.forget(); }
        self.d.forget(); self.real = Real::default();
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
            if let Some(s) = self.s.as_mut() { s.core.create(m, x.slot, u, *mh); }
        }
        if let Some(s) = self.s.as_mut() {
            for (t, r) in &x.tr { self.real.note(x.slot, &t.mint, &t.user, *r); }
            let n = &mut self.n.trades;
            sl::rows_of(x.slot, x.idx, x.fee, x.tr.iter().map(|t| t.0), &mut |r| { *n += 1; s.core.trade(&r); });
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
            Some((c, n)) => { self.n.tries += 1; if let Some(b) = self.s.as_mut().filter(|_| !self.ours.contains(&x.payer)) { for m in &c[..n] { b.two.try_(s, *m, x.payer); } } }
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
    pub fn tick(&mut self, now: u64, clock: u64, ker: Option<&Ker>) {
        let c = clock.min(u32::MAX as u64) as u32;
        if c > self.clock { self.clock = c; self.t_clock = now; }
        let was = self.closed;
        if self.closed != 0 {
            let top = ker.map_or(u32::MAX, |k| k.closed());
            while self.closed < top {
                let t = self.closed + 1;
                let first = |m: &BTreeMap<u32, u64>, g: u64| m.range(t + 1..).next().is_some_and(|x| now >= *x.1 + g * 1_000_000);
                let a = first(&self.t_seen, self.k.grace_ms) || first(&self.t_seen2, self.k.grace2_ms);
                if !a { if self.clock >= t + 2 { self.n.forced += 1; } else { break; } }
                self.close(t, now, ker);
            }
        }
        self.files(now, ker, self.closed != was);
        if now > self.last_status + STATUS_EVERY { if self.last_status != 0 { self.status(now); } self.last_status = now; }
    }
    fn close(&mut self, t: u32, now: u64, ker: Option<&Ker>) {
        #[cfg(test)]
        if self.panic_at == t { panic!("asked for by a test"); }
        self.closed = t; self.n.closed += 1; self.t_closed[t as usize % 64] = (t, now_ns().max(now));
        if let Some(x) = self.t_seen.range(t + 1..).next().into_iter().chain(self.t_seen2.range(t + 1..).next()).map(|x| *x.1).min() { self.lag.add(now.saturating_sub(x) as f32 / 1e6); }
        // slot t + 1 began when our clock came to it, or when its first tx was seen if that was earlier
        let t_slot = { let c = if self.clock == t + 1 { self.t_clock } else { now }; self.t_seen.get(&(t + 1)).map_or(c, |x| c.min(*x)) };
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
        if let (Some(m), Some(tb)) = (self.m.as_ref(), self.t.as_ref()) {
            let (slot, lead) = (t + 2, lead_kind(t as u64 + 2));
            self.d.score_all(&s.two, &s.core, &self.named, &m.0, self.at_out.0, self.at_out.1, &tb.0, lead);
            self.own.clear();
            if let Some(k) = ker { k.own_of(slot, &mut self.own); }
            let v = self.d.offers(&s.two, &s.core, &self.named, &self.own, &tb.0, &self.k.rules(), lead, late, slot, Some(&self.real));
            if self.sh.want.load(Ordering::Acquire) && !late && v.iter().any(|p| p.no.is_none()) {
                let mut g = self.sh.picks.lock().unwrap_or_else(|e| e.into_inner());
                // (a main loop that stands still: what is older than this slot is of no use any more)
                g.retain(|p| p.0[0].slot + 1 > t);
                g.push((v.iter().filter(|p| p.no.is_none()).map(|p| Pick2 { x: None, ..p.clone() }).collect(), t_slot));
                self.sh.n_picks.store(g.len(), Ordering::Release);
            }
            let us = t0.elapsed().as_nanos() as f32 / 1e3;
            self.us_slot.add(us); self.us_max = self.us_max.max(us);
            // ---- the offers are out: the records
            let bar = self.k.bar.unwrap_or(tb.0.bands[0].over);
            for (i, p) in v.iter().enumerate() { let j = self.pick_json(p, i, v.len(), v[0].own, bar, now); self.rec(j, now); }
            if self.k.log_share > 0.0 {
                let s = self.s.as_ref().unwrap();
                for q in self.d.scored().iter().filter(|q| q.score > self.k.log_bar) {
                    let n = &self.named[q.at as usize];
                    if v.iter().any(|p| p.mint == n.mint && p.holder == n.holder) { continue; }
                    let r = self.d.row_of(&s.two, &s.core, &self.named, q);
                    let h = two::row_hash(&r);
                    if (h % 1_000_000) as f64 >= self.k.log_share * 1e6 { continue; }
                    self.n.rows_logged += 1;
                    let _ = self.out.send(Out::Rec(serde_json::json!({"ev": "sl2_row", "slot": slot, "mint": b58(&n.mint), "holder": b58(&n.holder_pk), "score": r9(q.score), "p": q.p, "money": q.money, "lead": LEAD[lead as usize], "h": format!("{h:016x}"), "x": b64(&r), "t": now})));
                }
            }
            let place = self.k.place;
            self.d.put(v, place);
        }
        let s = self.s.as_ref().unwrap();
        if let Some((tb, _)) = self.t.as_ref() { let mut w = std::mem::take(&mut self.done); self.d.done(t, &s.core, |l| tb.try_fee[l.min(3) as usize], tb.cost, &mut w); self.done = w; }
        for w in self.done.iter().filter(|w| w.paper.f > 0.0) { let j = self.would_json(w); self.rec(j, now); }
        if t % 8192 == 0 { self.born.retain(|_, s| *s + 1_200_000 > t); }
        self.sh.closed.store(t as u64, Ordering::Release);
        // the records' copies, right behind a slot's work: the traders first, the triers behind the next slot
        if let Some(w) = self.save_step.take() { let tr = self.s.as_ref().unwrap().two.w.clone(); self.save_files(w, t - 1, tr, t, now); }
        else if self.k.save.is_some() && self.last_save != 0 && now > self.last_save + self.k.save_min * 60_000_000_000 { self.last_save = now; self.save_step = Some(self.s.as_ref().unwrap().core.w.clone()); }
        if self.last_save == 0 { self.last_save = now; }
    }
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
    fn pick_json(&self, p: &Pick2, nth: usize, of: usize, own_first: bool, bar: f64, now: u64) -> serde_json::Value {
        let (m, t) = (self.m.as_ref(), self.t.as_ref());
        let f = |x: f64| if x.is_finite() { serde_json::json!(r9(x)) } else { serde_json::Value::Null };
        let mut j = serde_json::json!({"ev": "sl2_pick", "slot": p.slot, "mint": b58(&p.mint), "nth": nth, "of": of, "own": p.own, "own_before": own_first && !p.own, "score": r9(p.score), "sc": f(p.sc), "p": f(p.p as f64), "money": f(p.money as f64), "bar": bar, "limit": p.limit, "size": p.size, "share": p.share,
            "holder": b58(&p.holder_pk), "acct": p.real.map(|r| b58(&r.0)), "real": p.real.map(|r| r.1), "b": p.b_max(), "bag": p.bag, "vsol": p.v, "lim_vsol": (p.v * (1.0 - p.limit).sqrt()).floor(), "age": p.age, "drop": r4(p.xd), "lead": LEAD[p.lead.min(3) as usize], "late": p.late, "broken": p.broken, "no": p.no,
            "clock": self.clock, "warm": self.closed as u64 >= self.sh.warm.load(Ordering::Relaxed), "model": m.map(|m| m.0.sha256[..8].to_string()), "table": t.map(|t| t.0.sha256[..8].to_string()), "h": format!("{:016x}", p.hash)});
        if let Some(x) = p.x.as_ref() { j["x"] = b64(x).into(); }
        let _ = now;
        j
    }
    fn would_json(&self, w: &Would2) -> serde_json::Value {
        let (p, q, m) = (&w.pick, &w.paper, &self.d.money);
        serde_json::json!({"ev": "sl2_would_fill", "slot": p.slot, "mint": b58(&p.mint), "holder": b58(&p.holder_pk), "own": p.own, "nth": w.nth, "of": w.of, "score": r9(p.score), "size": p.size, "limit": p.limit, "b": p.b_max(), "early": q.early, "h": format!("{:016x}", p.hash),
            "chain": {"f": r4(q.f), "plain": r9(q.pnl), "cautious": r9(q.cautious), "sold": r4(q.sold), "sold1": r4(q.sold1), "drop": r4(q.drop_end), "trig": q.trig.map(|t| (t.0, t.1, r4(t.2))),
                "at": q.at.map(|f| { let mut j = serde_json::json!({"vsol": f.v_in, "plain": r9(f.pnl), "cautious": r9(f.cautious), "exit": f.exit}); if f.stuck { j["stuck"] = true.into(); } j })},
            "fee": r9(w.fee), "plain": r9(w.plain), "cautious": r9(w.cautious), "net": {"plain": r4(m.all.plain - m.all.fees), "cautious": r4(m.all.cautious - m.all.fees), "fills": m.all.fills, "own_plain": r4(m.own.plain - m.own.fees), "own_fills": m.own.fills}})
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
            let _ = out.send(Out::Rec(serde_json::json!({"ev": "sl2_file", "what": "saved", "ok": a.is_ok() && b.is_ok(), "path": p, "slot": t, "traders": a.as_ref().ok().map(|x| [x.0, x.1]), "triers": b.as_ref().ok().map(|x| [x.0, x.1]), "err": a.err().or(b.err()), "ms": r4(t0.elapsed().as_secs_f64() * 1e3), "t": now_ns()})));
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
        let (c, m) = (&self.d.cnt, &self.d.money);
        let q = |s: &two::book::Sum| serde_json::json!({"slots": s.slots, "fills": s.fills, "early": s.early, "wins": s.wins, "fees": r9(s.fees), "plain": r9(s.plain), "cautious": r9(s.cautious), "net": r9(s.plain - s.fees), "net_cautious": r9(s.cautious - s.fees)});
        j["picks"] = serde_json::json!({"slots": c.slots, "rows": c.rows, "over": c.over, "offers": c.offers, "own": c.own, "slots_with": c.slots_offer, "slots_more": c.slots_more, "not_tried": c.no, "bal_diff": c.bal_diff});
        j["paper"] = q(&m.all); j["paper_own"] = q(&m.own); j["paper"]["lost"] = m.lost.into(); j["paper"]["waiting"] = self.d.waiting().into();
        j
    }
    fn status(&mut self, now: u64) {
        let mut j = self.json();
        let z = self.sh.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        j["ev"] = "sl2_status".into(); j["mode"] = if z.live { "live" } else { "log" }.into();
        if z.held { j["held"] = true.into(); j["why"] = z.why.clone().into(); }
        let (c, m, n) = (&self.d.cnt, &self.d.money.all, &self.n);
        let warm = self.sh.warm.load(Ordering::Relaxed);
        self.line(format!("SL2 status: {} | {} | slot {} | rows {} over 20 m {} offers {} (SELLER's own {}) in {} slots | paper {} slots {} fills ({} early) net {:+.3} / {:+.3} ◎ | dropped {} holes {} late {} | others' tries {} in time, {} late, no logs {} | slot {:.0} / {:.0} us, {:.0} ms after its end",
            if z.live { "LIVE" } else if z.held { "LOG (live HELD)" } else { "LOG" },
            if !self.ready() { format!("NOT READY: {}", self.errs.iter().map(|(k, e)| format!("{k}: {e}")).collect::<Vec<_>>().join("; ")) } else if (self.closed as u64) < warm { format!("warming up, {} slots left", warm - self.closed as u64) } else { format!("{} + {}", self.m.as_ref().unwrap().0.name, self.t.as_ref().unwrap().0.name) },
            self.closed, c.rows, c.over[2], c.offers, c.own, c.slots_offer, m.slots, m.fills, m.early, m.plain - m.fees, m.cautious - m.fees, self.sh.tap_drop.load(Ordering::Relaxed) + arbx::feeds::TRY_TAP_DROPPED.load(Ordering::Relaxed), n.holes, n.closed_late, n.in_time[0], n.late[0], arbx::feeds::TRY_TAP_NOLOGS.load(Ordering::Relaxed),
            self.us_slot.pct().0, self.us_slot.pct().1, self.lag.pct().0));
        self.rec(j, now);
    }
    pub fn finish(&mut self) -> serde_json::Value {
        if self.k.save.is_some() { if let Some(s) = self.s.take() { let (t, i) = (self.closed, std::mem::replace(&mut self.inline, true)); let j = { self.s = Some(s); self.json() }; let s = self.s.take().unwrap(); self.save_files(s.core.w, t, s.two.w, t, now_ns()); self.inline = i; return j; } }
        self.json()
    }
}
fn b64(x: &[f32; NF2]) -> String { let mut b = [0u8; NF2 * 4]; for (o, v) in b.chunks_exact_mut(4).zip(x) { o.copy_from_slice(&v.to_le_bytes()); } base64::engine::general_purpose::STANDARD_NO_PAD.encode(b) }

/// the arm's half of the common thread: a panic in here ends this arm alone (SELLER goes on)
pub struct Half { k: Option<Box<Ker2>> }
impl Half {
    pub fn new(k: Option<Box<Ker2>>) -> Half { Half { k } }
    pub fn on(&self) -> bool { self.k.is_some() }
    pub fn put(&mut self, k: Box<Ker2>) { self.off(); self.k = Some(k); }
    /// the memory goes back on a thread of its own: SELLER does not wait for it
    pub fn off(&mut self) { if let Some(k) = self.k.take() { let _ = std::thread::Builder::new().name("sl2-drop".into()).spawn(move || drop(k)); } }
    pub fn with<R>(&mut self, f: impl FnOnce(&mut Ker2) -> R) -> Option<R> {
        let k = self.k.as_mut()?;
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(k))) {
            Ok(r) => Some(r),
            Err(e) => {
                let k = self.k.take().unwrap();
                let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                k.sh.dead.store(true, Ordering::Release); k.sh.ready.store(false, Ordering::Release);
                k.rec(serde_json::json!({"ev": "sl2_file", "ok": false, "what": "arm died", "err": why, "slot": k.closed}), now_ns());
                k.line(format!("  SL2: its part of the thread DIED ({why}): SELLER2 is off for this run (SELLER goes on, nothing else is touched)"));
                std::mem::forget(k);
                None
            }
        }
    }
}

/// WHAT THE COMMON THREAD RUNS: SELLER first, SELLER2 behind it
pub struct Pair { pub k: Option<Box<Ker>>, pub h: Half }
impl Pair {
    /// one message of the main loop -> false: the thread ends
    pub fn msg(&mut self, m: SIn) -> bool {
        match m {
            SIn::Tx(x) => { if let Some(k) = self.k.as_mut() { k.tx_ref(&x, now_ns()); } self.h.with(|z| z.tx(&x, now_ns())); }
            SIn::Set(x) => if let Some(k) = self.k.as_mut() { k.set(*x); },
            SIn::Finish(r) => { let j = self.k.take().map(|mut k| k.finish()); let _ = r.send(j.unwrap_or_else(|| serde_json::json!({}))); return self.h.on(); }
            SIn::Stop => return false,
            SIn::On(k) => { self.off(); self.k = Some(k); }
            SIn::Off => self.off(),
            SIn::On2(k) => self.h.put(k),
            SIn::Set2(x) => { self.h.with(|z| z.set(*x)); }
            SIn::Off2 => self.h.off(),
            SIn::Finish2(r) => { let j = self.h.with(|z| z.finish()); let _ = r.send(j.unwrap_or_else(|| serde_json::json!({"err": "it died"}))); self.h.off(); return self.k.is_some(); }
        }
        true
    }
    fn off(&mut self) { if let Some(k) = self.k.take() { let _ = std::thread::Builder::new().name("sl1-drop".into()).spawn(move || drop(k)); } }
    pub fn try_(&mut self, x: TryTx) { if let Some(k) = self.k.as_mut() { k.try_ref(&x, now_ns()); } self.h.with(|z| z.try_(&x, now_ns())); }
    pub fn tick(&mut self, clock: u64) {
        if let Some(k) = self.k.as_mut() { k.give(self.h.on()); k.tick(now_ns(), clock); }
        let k = self.k.as_deref();
        self.h.with(|z| z.tick(now_ns(), clock, k));
    }
}
fn pair_thread(mut p: Pair, q: crossbeam_channel::Receiver<SIn>, tries: crossbeam_channel::Receiver<TryTx>, clock: Arc<Shared>) {
    arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE);
    loop {
        crossbeam_channel::select! {
            recv(q) -> m => match m { Ok(m) => if !p.msg(m) { return; }, Err(_) => return },
            recv(tries) -> m => if let Ok(x) = m { p.try_(x) },
            default(Duration::from_millis(2)) => {}
        }
        p.tick(clock.cur_slot());
    }
}
/// the common thread as the main loop holds it: there while either arm is on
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
        let p = match m { SIn::On(k) => Pair { k: Some(k), h: Half::new(None) }, SIn::On2(k) => Pair { k: None, h: Half::new(Some(k)) }, _ => return Err("not a start".into()) };
        let (tx, rx) = crossbeam_channel::bounded::<SIn>(super::ps100_sl1::Q_TAP);
        let (tries, clock) = (arbx::feeds::try_tap_rx(), clock.clone());
        // what an earlier start left in there is old
        while tries.try_recv().is_ok() {}
        let h = std::thread::Builder::new().name("sl1-core".into()).spawn(move || pair_thread(p, rx, tries, clock)).map_err(|e| e.to_string())?;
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
    pub tap: Option<crossbeam_channel::Sender<SIn>>, pub sh: Arc<Sh2>, dead: bool, set_due: bool, pub ctl_changes: u64, pub ctl_errors: u64, pub no_threads: bool,
    #[cfg(test)]
    pub parked: Option<(Box<Ker2>, crossbeam_channel::Receiver<SIn>)>,
}
impl Default for Sl2 {
    fn default() -> Sl2 { Sl2 { ctl: None, used: false, mode: M3::Off, k: Keys2::default(), tap: None, sh: Arc::new(Sh2::default()), dead: false, set_due: false, ctl_changes: 0, ctl_errors: 0, no_threads: cfg!(test),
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
    fn sl2_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip111").is_none() { r["dip111"] = true.into(); } r["t"] = now_ns().into();
        self.rec(r);
        self.line(l);
    }
    fn sl2_state(&self) -> serde_json::Value {
        let mut j = serde_json::json!({K_MODE: self.sl2.mode.s()});
        for (k, v) in self.sl2.k.state() { j[k] = v; }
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
        let want = match c.mode { Kv::Absent => M3::Off, Kv::Val(M3::Live) => { self.sl2_out(false, serde_json::json!({"key": K_MODE, "err": "no sending part in this build", "kept": "log", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip111: \"{K_MODE}\" \"live\" REFUSED: log")); M3::Log } Kv::Val(m) => m, Kv::Bad => self.sl2.mode };
        self.sl2.mode = want;
        if want == M3::Off { self.sl2_thread_stop(); } else if self.sl2.tap.is_none() { self.sl2_thread_start(); } else if ch { self.sl2.set_due = true; self.sl2_set(); }
        let now_s = self.sl2_state();
        if now_s != was {
            self.sl2.ctl_changes += 1;
            let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
            for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
            let m = match self.sl2.mode { M3::Off => "SELLER2 OFF: nothing".to_string(), _ => format!("SELLER2 LOG: scores the three largest holders of every young coin for slot s at the end of s-2, SELLER's own picks {}, one position; size at most {} SOL | paper only, nothing is sent", match self.sl2.k.own { OwnM::Off => "left out", _ => "first" }, self.sl2.k.size_max) };
            self.sl2_out(true, serde_json::json!({"dip111": ch, "was": {"dip111": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip111: {} ({path}) | {m}", txt.join(", ")));
        }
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
        self.sl2.sh = sh; self.sl2.dead = false;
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
    pub(super) fn sl2_tick(&mut self) {
        self.sl2_ctl_check(false);
        self.sl2_set();
        self.slt.flush();
        if self.sl2.tap.is_some() && !self.sl2.dead && (self.slt.ended() || self.sl2.sh.dead.load(Ordering::Acquire)) {
            let whole = self.slt.ended();
            self.sl2.dead = true;
            self.sl2_thread_stop();
            self.rec(serde_json::json!({"ev": "sl2_file", "ok": false, "what": "thread died", "whole": whole, "t": now_ns()}));
            self.line("  SL2: its thread DIED: the SELLER2 arm is off for this run (nothing else is touched)".into());
        }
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
        j["mode"] = self.sl2.mode.s().into(); j["dead"] = self.sl2.dead.into(); j["ctl_changes"] = self.sl2.ctl_changes.into(); j["ctl_errors"] = self.sl2.ctl_errors.into(); j["keys"] = self.sl2_state();
        Some(j)
    }
}
#[cfg(test)]
#[path = "dip111_sl2_tests.rs"]
mod dip111_sl2_tests;
