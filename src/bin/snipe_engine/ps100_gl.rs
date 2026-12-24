// =====================================================================================================================
// dip100 (25 Dec 2026): A SECOND BOT-DEPTH LIST. Study: sniper-studies/sniper-gatelist-1225.
//
// BOT DEPTH (psbd.rs) sends a T2 / RE-ARM try only when at least MIN wallets of a list of 11 Nov traded the token in the last SLOTS slots. This
// part reads a second list, made new every day, with its own threshold: a try the first list HOLDS may go out when at least MIN2 wallets of the
// second list traded the token in the last SLOTS2 slots. It never holds a try the first list lets through.
//   --presend-live-botdepth2 MIN:SLOTS          (8:100) its threshold; needs --presend-live-botdepth (the list gate) and the ledger control file
//   --presend-live-botdepth2-list PATH          {"made": unix s, "to_slot": the last slot its trades cover, "wallets": [base58 ..]}
//   --presend-live-botdepth2-max-age-h H        (48) a list older than this is refused; the one in force stops counting when it gets that old
//   "botdepth2": off | log | live               the ledger control file (read every 10 s). ABSENT = off = nothing is read, counted or written: dip99
//                                               byte for byte. A "live" at the run's first read is HELD at log: write "log", then "live"
//   log:  never sends. Once per window and slot a `botdepth2_slot` record for a held slot it WOULD release; the gate's own withheld record says
//         the count and why not ("bd2")
//   live: such a try goes on to every later gate like any other try
// AN EXTRA TRY MUST PASS THE THREE RULES OF 24 Dec, whatever their keys' modes in the run: T2: the whale has at least t2_min_wh_n (else 2)
//   positions in the ledger; RE-ARM: the dumper has a history, a listed rival tried in the last slots, the price came back > 0.5 %. When the
//   RECORD rules cannot say (their part off, their list old, a silent stream): not released. Nor when a later gate would stop it anyway.
// Every doubt = the first list alone decides: no list, an old list, a window the part does not know (another arm's, armed before the key).
// It has NO budget of its own: the run's own stops cover its tries. After switching on, the counts need SLOTS slots to fill up.
// HOW: the main loop keeps the book (psbd::Book) and per open T2 / RE-ARM window a copy of the newest 16 wallets' slots; the sender reads the copy
//   only for a try the first list holds.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::psbd::{Book, Slots};
use std::sync::atomic::{AtomicU32, AtomicU8};
use std::sync::RwLock;

pub const NAME: &str = "BOT DEPTH 2";
pub const K_MODE: &str = "botdepth2";
const CTL_EVERY: Duration = Duration::from_secs(10);
/// a disarmed window stays known to the sender this long (a try taken just before), and to the main loop until this many newer ones (late fills)
const END_KEEP: Duration = Duration::from_secs(2);
const KEEP: usize = 4096;
/// a list with fewer / more wallets is not a day's list (14 days of tape give about 5,000)
pub const N_MIN: usize = 1_000;
pub const N_MAX: usize = 20_000;
/// a slot's length until the feeds have measured it (microseconds)
const SLOT_US0: u64 = 217_000;

/// the start flags
#[derive(Clone, Debug, PartialEq)]
pub struct Bd2 { pub min: u32, pub slots: u64, pub max_age_h: f64, pub path: String }
impl Bd2 {
    /// None: not asked for. `list_gate`: the first list's gate is on; `ctl`: there is a ledger control file
    pub fn from_flags(spec: Option<String>, path: Option<String>, age: Option<String>, list_gate: bool, ctl: bool) -> Result<Option<Bd2>> {
        let Some(s) = spec else {
            if path.is_some() || age.is_some() { bail!("--presend-live-botdepth2-list / -max-age-h needs --presend-live-botdepth2 MIN:SLOTS"); }
            return Ok(None);
        };
        let (min, slots) = psbd::spec_parse(&s).map_err(|e| anyhow::anyhow!("--presend-live-botdepth2: {e}"))?;
        let Some(path) = path else { bail!("--presend-live-botdepth2 needs --presend-live-botdepth2-list FILE (the day's bot wallets)") };
        let max_age_h = match age { None => 48.0, Some(a) => a.parse::<f64>().ok().filter(|x| (1.0..=240.0).contains(x)).with_context(|| format!("--presend-live-botdepth2-max-age-h {a}: hours 1..240"))? };
        if !list_gate { bail!("--presend-live-botdepth2 needs --presend-live-botdepth MIN:SLOTS (the first list's gate: it can only release what that one holds)"); }
        if !ctl { bail!("--presend-live-botdepth2 needs --presend-live-ledger-control PATH (its key \"{K_MODE}\" switches it on)"); }
        Ok(Some(Bd2 { min, slots, max_age_h, path }))
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"min": self.min, "slots": self.slots, "list": self.path, "max_age_h": self.max_age_h}) }
}

/// the list file
#[derive(Clone, Debug)]
pub struct L2 { pub made: u64, pub to_slot: u64, pub set: Arc<FxHashSet<Pk>> }
impl L2 {
    /// hours: the older of "since it was made" and "since the last slot its trades cover"
    pub fn age_h(&self, now_s: u64, slot_now: u64, slot_us: u64) -> f64 {
        (now_s.saturating_sub(self.made) as f64 / 3600.0).max(slot_now.saturating_sub(self.to_slot) as f64 * slot_us as f64 / 3.6e9)
    }
}
/// `user` (our own wallet) is left out
pub fn list_parse(b: &[u8], user: &Pk, now_s: u64) -> std::result::Result<L2, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let made = v["made"].as_u64().ok_or("no \"made\" (unix seconds): a list without a date is refused")?;
    let to_slot = v["to_slot"].as_u64().ok_or("no \"to_slot\" (the last slot its trades cover)")?;
    if made > now_s + 600 { return Err(format!("\"made\" {made} is in the future")); }
    let ws = v["wallets"].as_array().ok_or("no \"wallets\"")?;
    if !(N_MIN..=N_MAX).contains(&ws.len()) { return Err(format!("{} wallets (a day's list has {N_MIN}..{N_MAX})", ws.len())); }
    let mut set = FxHashSet::default();
    for w in ws {
        let s = w.as_str().unwrap_or("");
        let Some(k) = bs58::decode(s).into_vec().ok().and_then(|x| <Pk>::try_from(x.as_slice()).ok()) else { return Err(format!("bad wallet {s:?}")) };
        if k != *user { set.insert(k); }
    }
    Ok(L2 { made, to_slot, set: Arc::new(set) })
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub errs: Vec<(String, String)> }
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("{x} (off | log | live)"))); Kv::Bad } },
    };
    for k in o.keys().filter(|k| k.starts_with(K_MODE) && k.as_str() != K_MODE) { errs.push((k.clone(), format!("unknown key (the only one is \"{K_MODE}\")"))); }
    Ok(Ctl { mode, errs })
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// why a held try is not released ("": it is / would be)
pub const WHY: [&str; 13] = ["", "no_list", "few", "no_rec", "rec_open", "rec_held", "new_whale", "no_history", "no_rival", "no_bounce", "rearm_fleet", "rival_gate", "skip_client"];
/// an open T2 / RE-ARM window: the newest listed wallets' slots, the slots counted / released last, the released tries (number, slot, count)
#[derive(Debug)]
pub struct GW { pub id: u64, pub mint: Pk, cp: Mutex<Slots>, last: AtomicU64, rel: AtomicU64, tries: Mutex<Vec<(u32, u64, u32)>> }
impl GW { fn try_of(&self, n: u32) -> Option<(u32, u64, u32)> { self.tries.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|t| t.0 == n).copied() } }
#[derive(Default)]
pub struct GlSh {
    mode: AtomicU8, ok: AtomicBool, min: AtomicU32, slots: AtomicU64,
    wins: RwLock<FxHashMap<u64, Arc<GW>>>,
    /// [T2, RE-ARM]: held slots by the first verdict in them, slots it would release (log) / released (live), the tries in them
    pub by: [[AtomicU64; WHY.len()]; 2], pub would: [AtomicU64; 2], pub released: [AtomicU64; 2], pub tries: [AtomicU64; 2],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V2 { pub n: u32, pub why: &'static str, pub live: bool }
impl V2 {
    #[inline]
    pub fn release(&self) -> bool { self.live && self.why.is_empty() }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"n": self.n, "why": self.why}) }
}
impl GlSh {
    #[inline]
    pub fn on(&self) -> bool { self.mode.load(Ordering::Relaxed) != 0 }
    pub fn ok(&self) -> bool { self.ok.load(Ordering::Relaxed) }
    pub fn set(&self, m: M3, min: u32, slots: u64) { self.min.store(min, Ordering::Relaxed); self.slots.store(slots, Ordering::Relaxed); self.mode.store(match m { M3::Off => 0, M3::Log => 1, M3::Live => 2 }, Ordering::Release); }
    pub fn ok_set(&self, x: bool) { self.ok.store(x, Ordering::Release); }
    fn get(&self, id: u64) -> Option<Arc<GW>> { self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).cloned() }
    pub fn reg(&self, id: u64, mint: Pk, s: Slots) -> Arc<GW> {
        let w = Arc::new(GW { id, mint, cp: Mutex::new(s), last: AtomicU64::new(0), rel: AtomicU64::new(0), tries: Mutex::new(Vec::new()) });
        self.wins.write().unwrap_or_else(|e| e.into_inner()).insert(id, w.clone());
        w
    }
    /// the distinct listed wallets of window `id` at `slot` (at most 16; None: not a window of this part)
    pub fn count(&self, id: u64, slot: u64) -> Option<u32> { let _ = (id, slot); None }
    pub fn note(&self, id: u64, n: u32, slot: u64, cnt: u32) { let _ = (id, n, slot, cnt); }
}
/// ONE TRY THE FIRST LIST HOLDS (None: the part does not know the window)
pub fn judge(_sh: &Shared, _cfg: &Cfg, _w: &SWin, _j: Option<&ps91_rec::Judged>, _old: u32, _slot: u64, _now: u64, _out: &crossbeam_channel::Sender<Out>) -> Option<V2> { None }
/// the presend_attempt record of a released try
pub fn att_rec(_g: &GlSh, _rec: &mut serde_json::Value, _w: u64, _n: u32) {}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3x(pub M3);
impl Default for M3x { fn default() -> M3x { M3x(M3::Off) } }
type Loaded = std::result::Result<L2, String>;
#[derive(Default)]
pub struct Gl {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the key as the file says it; held at log since the first read; what is in force
    pub k: M3x, pub held: bool, pub eff: M3x, pub first_done: bool, pub used: bool,
    pub list: Option<L2>, list_mt: Option<Option<std::time::SystemTime>>, pub checked: Option<Instant>, loading: bool, load_rx: Arc<Mutex<Option<Loaded>>>, list_err: Option<String>, bad: Option<String>, said: Option<bool>,
    pub feed: bool, book: Book, pruned: u64, open: Vec<Arc<GW>>, known: FxHashMap<u64, Arc<GW>>, known_q: VecDeque<u64>, ended: VecDeque<(u64, Instant)>,
    pub fills: u64, pub ctl_changes: u64, pub ctl_errors: u64, reads: u64, read_errs: u64,
}
impl PsLive {
    pub(super) fn gl100_start(&mut self) {}
    pub(super) fn gl100_apply(&mut self, _got: std::result::Result<Ctl, String>, _path: &str) {}
    pub(super) fn gl100_n(&self) -> usize { self.bh90.gl.list.as_ref().map_or(0, |l| l.set.len()) }
    pub(super) fn gl100_list_set(&mut self, _r: Loaded) {}
    pub(super) fn gl100_age(&mut self) {}
    pub(super) fn gl100_tick(&mut self, _slot_now: u64) {}
    pub(super) fn gl100_trade(&mut self, _mint: &Pk, _user: &Pk, _slot: u64) {}
    pub(super) fn gl100_reg(&mut self, _id: u64, _mint: Pk) {}
    pub(super) fn gl100_end(&mut self, _id: u64) {}
    pub(super) fn gl100_rec(&mut self, _v: &mut serde_json::Value) {}
    pub(super) fn gl100_fs(&self) -> Option<serde_json::Value> { None }
    pub(super) fn gl100_status(&self) -> String { String::new() }
    pub(super) fn gl100_finish(&mut self) -> Option<serde_json::Value> { None }
}

#[cfg(test)]
#[path = "dip100_gl_tests.rs"]
mod dip100_gl_tests;
