// =====================================================================================================================
// dip71 LEADCOPY (LC1), the LEADER BACK-RUN pre-send arm (owner 8 Dec 2026 ~6:10 PM PKT: "build leadcopy live,log (hot switch) in dip71").
// Study: ~/sniper-studies/sniper-3qwx-1208 (SPEC.md, FINDINGS.md 0 and 5; the reference code src/r1_arm.py / r2_walk.py / sim.py; the
// chosen config A_W20_t25). The pure parts (the tables file, the paper = the study's sim.backrun) are src/lc.rs.
//   THE TRIGGER   the FIRST buy of a precursor wallet (the tables) on a token the detector follows (a SOL-quoted, non-Mayhem pump curve seen
//                 from its create, < 100 vSOL) -> a would-window [slot + 1, slot + lc_window]; a precursor's first buy while the token's
//                 window is open extends it (the study's merge); one trip per token (no window after a would-fill / a fill)
//   THE GATES     at the trigger: no leader holds >= 1 token (the true-balance book; without it the detector's net-trade balance:
//                 "lc_leader_holds": the guard would pass at once, not behind a fresh leader buy); token age <= lc_max_age (0 = off);
//                 no other window armed on the token ("lc_blocked_armed": T2 / RA and every other kind win)
//   LOG           presend_lc_would_arm + the would-window: it ends at the FIRST buy of a leader inside it ("leader_bought" = the would-fill:
//                 the guard passes from there), at its last slot ("expired"), when a leader buys before its first slot ("leader_before_
//                 window"), when a T2 / RA / wide window arms on the token ("superseded"), or when the token leaves the detector ("gone");
//                 presend_lc_window_end once the paper is final (the leader's buy, how far into the window, the study's back-run at
//                 k = 1 / 5 / 9 / 27 / 60 tx behind it and at our measured landings ("ours"), 25-slot timer exit, the try bill lc_k x
//                 10,500 lamports per armed slot, at 1 SOL and at lc_size); presend_lc_skip per refusal; lc_status + "LC status:" every
//                 minute with stage 0's pass lines
//   LIVE          a would-arm opens a real window on THE T2 PATH (lc_k tries per slot, the deadline +1, the run's routes / senders / caps /
//                 fee budget / one position at a time / lanes_off, the dip63 profile arm "send_lc" (base = T2's)); EVERY try carries OUR
//                 snipe-guard ASSERT at index 2 in place of the Lighthouse deadline: the deadline + a floor of 1 whole token on each
//                 leader's token account (its ATA of the mint, the mint's token program), max_viol = n - 1 -> the buy runs only while a
//                 leader holds; a try that cannot carry every floor is not sent; the limit = (1 + lc_max_up) x the latest curve price
//                 (a leader's buy lifts the price: the study's fills sit at 1.26..1.82x the price before it); the window stops lc_after
//                 slots after the leader's buy; the exit = a timer of lc_exit slots after the fill (no TP / SL). Going live is VERIFIED
//                 FIRST by simulation (CROWDEXIT's check, fail closed: the program executable, a deadline-only ASSERT from our wallet
//                 passes, a late one fails "deadline", two empty floors fail "floors"; + the LC shape: n empty leader floors with max_viol
//                 n - 1 fail "floors"); until it passes no live window arms ("verifying"). Every record says "kind": "lc"
// HOT KEYS (the ledger control file, its own reader every ~10 s on its mtime). NO "leadcopy" KEY (or "off") = dip70: nothing runs.
//   "leadcopy": off | log | live (absent = off; a "live" at the run's FIRST read is HELD at log; a budget / stop sends it back to log, held;
//   live is refused in a dry run) | "lc_tables" /root/dip/lc_tables.json (re-read on its mtime, a stat every 60 s; a bad file keeps the old
//   one) | "lc_window" 20 | "lc_k" 12 | "lc_exit" 25 | "lc_size" 0.1 SOL | "lc_max_windows" 3 (live windows open at once) | "lc_max_up" 0.9
//   | "lc_after" 2 | "lc_max_age" 0 (off) | "lc_program" CYBER.. | BUDGETS (live; each -> back to LOG, held, "LC BUDGET REACHED"):
//   "lc_max_fills" 150, "lc_fee_cap" 0.3 SOL failed-try fees per PKT day, "lc_loss_cap" 0.15 SOL realized loss (run) | STAGE-1 STOPS
//   (-> back to LOG, held, "LC STOP"): "lc_stop_mean" -2 mSOL per fill ((realized - failed-try fees) / fills) once "lc_stop_after" 60
//   fills; "lc_stop_tx" 60: the median tx_behind the leader's buy of the fills of the last "lc_stop_hours" 2 h above it (>= 5 fills,
//   live >= that long; a fill in a later slot than the leader's buy counts as above)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::lc::{self as lx, Tables, Tape};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

pub const NAME: &str = "LEADCOPY";
pub const K_MODE: &str = "leadcopy";
pub const K_TABLES: &str = "lc_tables";
pub const K_WINDOW: &str = "lc_window";
pub const K_K: &str = "lc_k";
pub const K_EXIT: &str = "lc_exit";
pub const K_SIZE: &str = "lc_size";
pub const K_MAXW: &str = "lc_max_windows";
pub const K_UP: &str = "lc_max_up";
pub const K_AFTER: &str = "lc_after";
pub const K_AGE: &str = "lc_max_age";
pub const K_PROG: &str = "lc_program";
pub const K_FILLS: &str = "lc_max_fills";
pub const K_FEE: &str = "lc_fee_cap";
pub const K_LOSS: &str = "lc_loss_cap";
pub const K_SMEAN: &str = "lc_stop_mean";
pub const K_SAFTER: &str = "lc_stop_after";
pub const K_STX: &str = "lc_stop_tx";
pub const K_SHOURS: &str = "lc_stop_hours";
pub const KEYS: [&str; 20] = [K_MODE, K_TABLES, K_WINDOW, K_K, K_EXIT, K_SIZE, K_MAXW, K_UP, K_AFTER, K_AGE, K_PROG, K_FILLS, K_FEE, K_LOSS, K_SMEAN, K_SAFTER, K_STX, K_SHOURS,
    "lc_note", "lc_paper_k"];
pub const TABLES_DEF: &str = "/root/dip/lc_tables.json";
/// dip84: the default is ps84_guardcfg::program() (--guard-program, else this id); kept for the record / tests
#[allow(dead_code)]
pub const PROGRAM_DEF: &str = "CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const TABLES_STAT: Duration = Duration::from_secs(60);
/// STAGE 0 (the study's replay, A W20 t25, 6 on-chain leaders, 28 Nov - 6 Dec: 155.6 windows / day, 13.9 % with a leader buy inside,
/// +98.4 mSOL per would-fill at 1 SOL at our landing before the try bill): the would-arm band per day, half the study's share, half its
/// per-fill paper, after >= 40 would-fills (about 2 days)
pub const STAGE0_ARMS: (f64, f64) = (75.0, 320.0);
pub const STAGE0_SHARE: f64 = 0.07;
pub const MODEL_MSOL: f64 = 98.4;
pub const STAGE0_FILLS: u64 = 40;
/// the landing stop needs this many fills in its span
const STOP_TX_MIN_FILLS: usize = 5;
/// a would-window's paper is final this many slots after its exit slot
const SETTLE_AFTER: u64 = 1;

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// a live LC window as the SENDER reads it: its guard (holders mode: one floor of 1 token per leader, max_viol n - 1) and the limit's up
pub struct LcLive { pub g: ps43_guard::G43, pub h: ps43_guard::HSet, pub up: f64, pub n: u8 }
/// every live LC window of the run keeps its guard set here until the run ends (a try the sender took just before the window's end still
/// carries the guard: an LC window id is NEVER sent as a T2 try)
static LC_N: AtomicUsize = AtomicUsize::new(0);
static LC_SETS: std::sync::RwLock<Option<FxHashMap<u64, Arc<LcLive>>>> = std::sync::RwLock::new(None);
/// window `id` is a live LC window (one relaxed load while the run has had none)
#[inline]
pub fn is_win(id: u64) -> bool {
    if LC_N.load(Ordering::Relaxed) == 0 { return false; }
    LC_SETS.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains_key(&id))
}
/// THE SENDER: window `id`'s guard (None: not an LC window; one relaxed load while the run has had none)
#[inline]
pub fn live_set(id: u64) -> Option<Arc<LcLive>> {
    if LC_N.load(Ordering::Relaxed) == 0 { return None; }
    LC_SETS.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|s| s.get(&id).cloned())
}
fn w_put(id: u64, x: Arc<LcLive>) { let mut g = LC_SETS.write().unwrap_or_else(|e| e.into_inner()); let s = g.get_or_insert_with(FxHashMap::default); s.insert(id, x); LC_N.store(s.len(), Ordering::Relaxed); }
fn w_clear() { *LC_SETS.write().unwrap_or_else(|e| e.into_inner()) = None; LC_N.store(0, Ordering::Relaxed); }
/// the try's record part (the sender's): the guard it carried
pub fn try_json(c: &LcLive, nf: usize, bytes: usize) -> serde_json::Value {
    serde_json::json!({"name": NAME, "leaders": c.n, "n_floors": nf, "floor_tokens": lx::FLOOR_TOKENS, "max_viol": c.g.max_leavers, "up": c.up, "bytes": bytes})
}

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub tables: String, pub window: u64, pub k: u64, pub exit: u64, pub size: u64, pub max_windows: u64, pub up: f64, pub after: u64, pub max_age: u64, pub program: Pk,
    pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64, pub stop_mean: f64, pub stop_after: u64, pub stop_tx: u64, pub stop_hours: f64,
}
impl Keys {
    pub fn defaults() -> Keys {
        Keys { tables: TABLES_DEF.into(), window: 20, k: 12, exit: 25, size: 100_000_000, max_windows: 3, up: 0.9, after: 2, max_age: 0, program: ps84_guardcfg::program(),
            max_fills: 150, fee_cap: 300_000_000, loss_cap: 150_000_000, stop_mean: -2.0, stop_after: 60, stop_tx: 60, stop_hours: 2.0 }
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({K_TABLES: self.tables, K_WINDOW: self.window, K_K: self.k, K_EXIT: self.exit, K_SIZE: self.size as f64 / 1e9, K_MAXW: self.max_windows, K_UP: self.up,
            K_AFTER: self.after, K_AGE: self.max_age, K_PROG: b58(&self.program), K_FILLS: self.max_fills, K_FEE: self.fee_cap as f64 / 1e9, K_LOSS: self.loss_cap as f64 / 1e9,
            K_SMEAN: self.stop_mean, K_SAFTER: self.stop_after, K_STX: self.stop_tx, K_SHOURS: self.stop_hours})
    }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(&'static str, String)>, pub any: bool }

fn pk_ok(x: &serde_json::Value) -> bool {
    x.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).is_some_and(|k| k != [0u8; 32])
}
fn check(k: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match k {
        K_TABLES => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a path".into()),
        K_WINDOW => i(1, 200), K_K => i(1, 64), K_EXIT => i(1, 400),
        K_SIZE => { f(0.001, 2.0)?; if (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64 > cap { return Err(format!("above the per-buy cap {:.3} SOL", cap as f64 / 1e9)); } Ok(()) }
        K_MAXW => i(1, 20), K_UP => f(0.05, 0.99), K_AFTER => i(0, 50), K_AGE => i(0, 10_000_000),
        K_PROG => if !pk_ok(x) { Err("a base58 public key".into()) } else if !x.as_str().map(arbx::tx::pk).is_some_and(|p| ps84_guardcfg::hot_ok(&p)) { Err(ps84_guardcfg::hot_err()) } else { Ok(()) },
        K_FILLS => i(1, 100_000), K_FEE => f(0.001, 10.0), K_LOSS => f(0.001, 50.0), K_SMEAN => f(-1000.0, 0.0), K_SAFTER => i(1, 100_000), K_STX => i(1, 100_000),
        K_SHOURS => f(0.1, 48.0), "lc_note" => Ok(()), "lc_paper_k" => Err("not a key (the paper's landing grid is fixed: 1 / 5 / 9 / 27 / 60 and ours)".into()),
        _ => Err("unknown".into()),
    }
}
/// the control file's LC keys (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE, format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut vals = Vec::new();
    for k in KEYS.iter().skip(1) {
        let kv = match o.get(*k).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match check(k, x, cap) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((*k, format!("\"{k}\": {x} ({w})"))); Kv::Bad } } };
        vals.push((*k, kv));
    }
    // a misspelled lc_* key is refused aloud
    for k in o.keys() { if k.starts_with("lc_") && !KEYS.contains(&k.as_str()) { errs.push(("lc_?", format!("\"{k}\": unknown LEADCOPY key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("lc_"));
    Ok(Ctl { mode, vals, errs, any })
}
fn apply_val(k: &mut Keys, key: &str, x: &serde_json::Value) {
    let sol = |x: &serde_json::Value| (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64;
    let d = Keys::defaults();
    match key {
        K_TABLES => k.tables = x.as_str().unwrap_or(TABLES_DEF).trim().into(), K_WINDOW => k.window = x.as_u64().unwrap_or(d.window), K_K => k.k = x.as_u64().unwrap_or(d.k),
        K_EXIT => k.exit = x.as_u64().unwrap_or(d.exit), K_SIZE => k.size = sol(x), K_MAXW => k.max_windows = x.as_u64().unwrap_or(d.max_windows), K_UP => k.up = x.as_f64().unwrap_or(d.up),
        K_AFTER => k.after = x.as_u64().unwrap_or(d.after), K_AGE => k.max_age = x.as_u64().unwrap_or(0), K_PROG => k.program = x.as_str().map(arbx::tx::pk).unwrap_or(d.program),
        K_FILLS => k.max_fills = x.as_u64().unwrap_or(d.max_fills), K_FEE => k.fee_cap = sol(x), K_LOSS => k.loss_cap = sol(x), K_SMEAN => k.stop_mean = x.as_f64().unwrap_or(d.stop_mean),
        K_SAFTER => k.stop_after = x.as_u64().unwrap_or(d.stop_after), K_STX => k.stop_tx = x.as_u64().unwrap_or(d.stop_tx), K_SHOURS => k.stop_hours = x.as_f64().unwrap_or(d.stop_hours),
        _ => {}
    }
}
/// a refused key keeps its value: copied from the keys in force
fn keep_old(k: &mut Keys, old: &Keys, key: &str) {
    match key {
        K_TABLES => k.tables = old.tables.clone(), K_WINDOW => k.window = old.window, K_K => k.k = old.k, K_EXIT => k.exit = old.exit, K_SIZE => k.size = old.size,
        K_MAXW => k.max_windows = old.max_windows, K_UP => k.up = old.up, K_AFTER => k.after = old.after, K_AGE => k.max_age = old.max_age, K_PROG => k.program = old.program,
        K_FILLS => k.max_fills = old.max_fills, K_FEE => k.fee_cap = old.fee_cap, K_LOSS => k.loss_cap = old.loss_cap, K_SMEAN => k.stop_mean = old.stop_mean,
        K_SAFTER => k.stop_after = old.stop_after, K_STX => k.stop_tx = old.stop_tx, K_SHOURS => k.stop_hours = old.stop_hours,
        _ => {}
    }
}

/// where live stands (CROWDEXIT's: the guard is checked by simulation before any live window)
#[derive(Clone, Debug, PartialEq)]
pub enum LiveSt { No, Verifying, Live, Refused(String) }

// ---------------------------------------------------------------------------------------------------------------- the state
/// a leader's buy (the would-fill's trigger)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LBuy { pub w: Pk, pub s: u64, pub i: u32, pub j: i32, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub first: bool, pub t: u64 }
impl LBuy {
    fn json(&self, lo: u64, arm: u64) -> serde_json::Value {
        serde_json::json!({"wallet": b58(&self.w), "slot": self.s, "idx": self.i, "j": self.j, "sol": self.sol as f64 / 1e9, "tok": self.tok, "vsol_post": self.vsol as f64 / 1e9,
            "first_buy": self.first, "slots_into_window": self.s as i64 - lo as i64, "slots_after_arm": self.s as i64 - arm as i64})
    }
}
/// a would-window (log and live)
#[derive(Debug)]
pub struct Wn {
    pub sid: u64, pub live: Option<u64>, pub mint: Pk, pub lo: u64, pub hi: u64, pub arm_slot: u64, pub arm_t: u64, pub exit: u64,
    /// the precursors' first buys that opened / extended it: (wallet, slot, index)
    pub precs: Vec<(Pk, u64, u32)>,
    /// the mint's trades from the arm on (ours out): the paper's market
    pub tape: Tape,
    /// the leaders that bought the token in this window's life (their first buy seen by the engine counts as "first")
    pub lead: Option<LBuy>,
    pub end: Option<(u64, &'static str)>,
    pub overlap: Option<&'static str>, pub live_end: Option<&'static str>, pub live_fill: Option<serde_json::Value>, pub done: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub prec_buys: u64, pub not_followed: u64, pub would: u64, pub merged: u64, pub skips: BTreeMap<&'static str, u64>, pub blocked: BTreeMap<&'static str, u64>,
    pub ends: BTreeMap<&'static str, u64>, pub done: u64, pub lead_in: u64, pub armed_slots: u64,
    /// the paper: at 1 SOL (ours, k27), at lc_size (ours); its bill (lamports); per PKT day: (ended, would-fills, net ours 1 SOL incl. the bill)
    pub paper1: f64, pub paper1_k27: f64, pub paper_sz: f64, pub bill: u64, pub fills: u64, pub paper_days: BTreeMap<String, (u64, u64, f64)>,
    pub live_arms: u64, pub not_armed: BTreeMap<&'static str, u64>, pub tries: u64, pub lands: u64, pub failed: u64, pub guard_aborts: u64, pub fee_failed: u64, pub live_fills: u64,
    pub exits: BTreeMap<&'static str, u64>, pub closed: u64, pub unsold: u64, pub realized: i64, pub rz_n: u64, pub superseded: u64,
}

pub struct Lc71 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub held: bool, pub budget: Option<&'static str>, pub budget_what: Option<String>,
    pub mode: M3, pub k: Keys,
    pub live: LiveSt, pub vres: Arc<Mutex<Option<std::result::Result<String, String>>>>, pub verifies: u64,
    pub tab: Option<Arc<Tables>>, tab_at: Option<(String, Option<std::time::SystemTime>)>, tab_rx: Arc<Mutex<Option<std::result::Result<Tables, String>>>>, tab_loading: bool,
    tab_stat: Option<Instant>, pub tab_info: Option<serde_json::Value>,
    /// the precursors' first buys seen per token; the open would-window per token (sid); tokens with their one trip taken (slot)
    pub pfb: FxHashMap<Pk, Vec<Pk>>, pub open: FxHashMap<Pk, u64>, pub done: FxHashMap<Pk, u64>,
    pub wins: Vec<Wn>,
    /// live LC windows (engine id -> (would-window sid, the exit timer at the arm)), kept after their end for the fill / position
    pub lw: FxHashMap<u64, (u64, u64)>,
    pub clock: u64, sid: u64, pub t_on: Option<u64>, pub t_live: Option<u64>, last_t: u64, pruned: u64,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    /// live fills: (feed time ns, tx_behind the leader's buy) for the landing stop; the failed-try fees of the PKT day (day, lamports)
    pub fill_tb: VecDeque<(u64, Option<u64>)>, pub fee_day: (String, u64),
    pub n: Cnt, pub last_status: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Default for Lc71 {
    fn default() -> Lc71 {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Lc71 { ctl: None, used: false, first_done: false, held: false, budget: None, budget_what: None, mode: M3::Off, k: Keys::defaults(), live: LiveSt::No,
            vres: Arc::new(Mutex::new(None)), verifies: 0, tab: None, tab_at: None, tab_rx: Arc::new(Mutex::new(None)), tab_loading: false, tab_stat: None, tab_info: None,
            pfb: FxHashMap::default(), open: FxHashMap::default(), done: FxHashMap::default(), wins: Vec::new(), lw: FxHashMap::default(), clock: 0, sid: 0, t_on: None, t_live: None,
            last_t: 0, pruned: 0, rz_tx, rz_rx, fill_tb: VecDeque::new(), fee_day: (String::new(), 0), n: Cnt::default(), last_status: None, ctl_changes: 0, ctl_errors: 0 }
    }
}
impl Lc71 {
    #[inline]
    pub fn on(&self) -> bool { self.mode != M3::Off }
    #[inline]
    pub fn is_w(&self, w: u64) -> bool { !self.lw.is_empty() && self.lw.contains_key(&w) }
    pub fn state(&self) -> serde_json::Value { let mut j = self.k.json(); j[K_MODE] = self.mode.s().into(); j }
    fn win_mut(&mut self, sid: u64) -> Option<&mut Wn> { self.wins.iter_mut().find(|w| w.sid == sid) }
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn tab_loading_now(&self) -> bool { self.tab_loading }
    fn live_word(&self) -> &'static str {
        match &self.live { LiveSt::No => "", LiveSt::Verifying => " (guard: verifying)", LiveSt::Live => " (guard verified)", LiveSt::Refused(_) => " (guard REFUSED)" }
    }
}
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn pkt_day(ns: u64) -> String { let (mon, day, _, _) = ps56_wf1::pkt_parts(ns / 1_000_000_000); format!("{mon:02}-{day:02}") }
fn kind_of(p: &PsLive, id: u64) -> &'static str {
    if p.lc71_w(id) { "lc" } else if p.sch69_w(id) { "sch" } else if p.rearm_w(id) { "rearm" } else if p.pd7_w(id) { p.pd7_kind(id) } else if p.mh1_w(id) { "mh1" } else if p.bt_w(id) { "bt" }
    else if p.wf1l_w(id) { "wf1" } else if p.mc68_w(id) { "mc1" } else if p.mc3_w(id) { "mc3" } else if p.pf1_w(id) { "pf1" } else if p.wd_win(id).is_some() { "wide" } else { "t2" }
}

impl PsLive {
    #[inline]
    pub(super) fn lc71_w(&self, w: u64) -> bool { self.lc71.is_w(w) }

    pub(super) fn lc71_start(&mut self) {
        w_clear();
        self.lc71 = Lc71 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.lc71_ctl_check(true);
    }
    fn lc71_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip71").is_none() { r["dip71"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn lc71_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.lc71.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.lc71.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.lc71.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
                self.lc71_apply(got, &path);
            }
        }
    }
    pub(super) fn lc71_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.lc71.first_done;
        self.lc71.first_done = true;
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.lc71.used = true; }
        if !self.lc71.used { return; }
        for (k, e) in c.errs.clone() {
            self.lc71.ctl_errors += 1;
            self.lc71_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip71: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.lc71.state();
        let old = self.lc71.k.clone();
        let mut k = Keys::defaults();
        for (key, v) in &c.vals {
            match v { Kv::Val(j) => apply_val(&mut k, key, j), Kv::Bad => keep_old(&mut k, &old, key), Kv::Absent => {} }
        }
        let prog_changed = k.program != old.program;
        self.lc71.k = k;
        let x = &mut self.lc71;
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => x.mode };
        let mut held_now = false;
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held || x.budget.is_some() { want = M3::Log; } }
            Kv::Bad => {}
            _ => { x.held = false; x.budget = None; x.budget_what = None; }
        }
        if want == M3::Live && self.cfg.dry { want = M3::Log; self.lc71_out(false, serde_json::json!({"key": K_MODE, "err": "live in a dry run", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip71: \"{K_MODE}\" live REFUSED (a dry run): stays log")); }
        let was_mode = self.lc71.mode;
        self.lc71.mode = want;
        if want == M3::Live && was_mode != M3::Live { self.lc71.t_live = None; }
        // live: (re)verify the guard when live is newly wanted or the program changed; leaving live forgets the verification
        let verify = want == M3::Live && (was_mode != M3::Live || prog_changed || matches!(self.lc71.live, LiveSt::No | LiveSt::Refused(_)));
        if want != M3::Live { self.lc71.live = LiveSt::No; }
        if held_now {
            self.lc71_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip71: \"{K_MODE}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        if want == M3::Off { self.lc71_off(); } else { self.lc71_tables_check(true); }
        if was_mode == M3::Live && want != M3::Live { self.lc71_end_live("lc_mode"); }
        let now_s = self.lc71.state();
        if now_s != was {
            self.lc71.ctl_changes += 1;
            let ch: Vec<String> = now_s.as_object().unwrap().iter().filter(|(k, v)| was.get(k.as_str()) != Some(v)).map(|(k, v)| format!("{k} {} -> {v}", was.get(k.as_str()).cloned().unwrap_or_default())).collect();
            let m = self.lc71_meaning();
            self.lc71_out(true, serde_json::json!({"dip71": {"leadcopy": now_s}, "was": {"dip71": {"leadcopy": was}}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip71: {} ({path}) | {m}", ch.join(", ")));
        }
        if verify { self.lc71_verify(); }
    }
    /// "leadcopy" off: the windows are dropped (no records); live windows were ended by the mode change
    fn lc71_off(&mut self) {
        let x = &mut self.lc71;
        x.pfb.clear(); x.open.clear(); x.done.clear(); x.wins.clear(); x.live = LiveSt::No;
    }
    fn lc71_meaning(&self) -> String {
        let x = &self.lc71;
        let k = &x.k;
        match x.mode {
            M3::Off => format!("{NAME} OFF: nothing"),
            m => format!("{NAME} {}{}{}: a precursor's first buy (SOL curve, non-Mayhem) arms [slot + 1, slot + {}] unless a leader holds{}; one trip per token, other windows win | {} | tables {}{}",
                m.s().to_uppercase(), if x.held { " [live HELD]" } else { "" }, x.budget.map(|b| format!(" [{b}: held at log]")).unwrap_or_default(), k.window,
                if k.max_age > 0 { format!(", token age <= {} slots", k.max_age) } else { String::new() },
                if m == M3::Live { format!("LIVE{}: T2-path windows, {} tries/slot, every try our snipe-guard {} (deadline + 1-token floors on the leaders' token accounts, max_viol n - 1), limit {:.2}x, {:.3} SOL, the window stops {} slots after the leader's buy, exit {} slots after the fill; at most {} windows; budgets {} fills / {:.3} SOL fees per day / {:.3} SOL loss; stops mean < {} mSOL after {} fills, median tx_behind the leader > {} over {} h",
                    x.live_word(), k.k, b58(&k.program), 1.0 + k.up, k.size as f64 / 1e9, k.after, k.exit, k.max_windows, k.max_fills, k.fee_cap as f64 / 1e9, k.loss_cap as f64 / 1e9, k.stop_mean, k.stop_after, k.stop_tx, k.stop_hours) }
                else { "LOG: would-arms, would-windows and their paper, nothing sent".into() },
                k.tables, if x.tab.is_none() { " (not loaded: nothing arms)" } else { "" }),
        }
    }

    // ---- GOING LIVE: the guard checked by simulation (fail closed); the answer is taken in the tick ----
    fn lc71_guard(&self, n: usize) -> ps43_guard::G43 {
        ps43_guard::G43 { mode: ps43_guard::Mode::Holders, program: self.lc71.k.program, n: n.max(1), theta: 1.0, max_leavers: n.saturating_sub(1) as u8, min_pct: 0.0, ab: false,
            allowlist: None, max_age_ms: u64::MAX / 4, curve_deep: None, floor_rearm: true }
    }
    fn lc71_verify(&mut self) {
        self.lc71.verifies += 1;
        self.lc71.live = LiveSt::Verifying;
        *self.lc71.vres.lock().unwrap() = None;
        let n = self.lc71.tab.as_ref().map_or(6, |t| t.leaders.len());
        let (rpc, key, user, g, res) = (self.rpc.clone(), self.key.clone(), self.user, self.lc71_guard(n), self.lc71.vres.clone());
        match tokio::runtime::Handle::try_current() {
            Ok(h) => { h.spawn(async move {
                let r = verify_lc(&rpc, &key, user, &g, n).await.map(|cu| format!("snipe-guard {} answers our wallet {} (simulated: deadline pass / late / 2 empty floors / {n} empty leader floors with max_viol {} -> floors; {cu} CU)",
                    b58(&g.program), b58(&user), n.saturating_sub(1))).map_err(|e| format!("{e:#}"));
                *res.lock().unwrap() = Some(r);
            }); }
            Err(_) => { *res.lock().unwrap() = Some(Err("no async runtime for the check".into())); }
        }
        self.line(format!("  {NAME}: going live: checking the guard {} for our wallet by simulation (nothing sent); no live window arms until it passes", b58(&self.lc71.k.program)));
    }
    fn lc71_verified(&mut self) {
        if self.lc71.live != LiveSt::Verifying { return; }
        let Some(r) = self.lc71.vres.lock().unwrap().take() else { return };
        self.lc71_set_verified(r);
    }
    /// (also the tests' hook) the guard check's answer
    pub(super) fn lc71_set_verified(&mut self, r: std::result::Result<String, String>) {
        let now = arbx::feeds::clock::now_ns();
        match r {
            Ok(what) => {
                self.lc71.live = LiveSt::Live;
                self.rec(serde_json::json!({"ev": "lc_live", "ok": true, "name": NAME, "what": what, "program": b58(&self.lc71.k.program), "t": now}));
                self.line(format!("  {NAME} LIVE: {what} | every LC try carries it (deadline + one 1-token floor per leader, max_viol n - 1)"));
            }
            Err(e) => {
                self.lc71.live = LiveSt::Refused(e.chars().take(300).collect());
                self.lc71.mode = M3::Log;
                self.rec(serde_json::json!({"ev": "lc_live", "ok": false, "name": NAME, "err": e, "program": b58(&self.lc71.k.program), "t": now}));
                self.line(format!("  {NAME} live REFUSED: the guard check failed ({e}): stays LOG; write \"leadcopy\": \"log\" then \"live\" (or change lc_program) to check again"));
            }
        }
    }

    // ---- the tables file (a loader thread; re-read on its path / mtime, a stat every 60 s) ----
    fn lc71_tables_check(&mut self, force: bool) {
        if !self.lc71.on() || self.lc71.tab_loading { return; }
        if !force && self.lc71.tab_stat.is_some_and(|t| t.elapsed() < TABLES_STAT) { return; }
        self.lc71.tab_stat = Some(Instant::now());
        let path = self.lc71.k.tables.clone();
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.lc71.tab_at.as_ref().is_some_and(|(p, m)| *p == path && *m == mt) { return; }
        self.lc71.tab_at = Some((path.clone(), mt));
        self.lc71.tab_loading = true;
        let slot = self.lc71.tab_rx.clone();
        let spawned = std::thread::Builder::new().name("lc-tables".into()).spawn(move || {
            let r = std::fs::read(&path).map_err(|e| format!("{path}: {e}")).and_then(|b| Tables::from_json(&b).map_err(|e| format!("{path}: {e}")));
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        if spawned.is_err() { self.lc71.tab_loading = false; }
    }
    fn lc71_tables_take(&mut self) {
        if !self.lc71.tab_loading { return; }
        let Some(r) = self.lc71.tab_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.lc71.tab_loading = false;
        let now = arbx::feeds::clock::now_ns();
        match r {
            Ok(t) => {
                let changed = self.lc71.tab.as_ref().is_some_and(|o| o.leaders != t.leaders);
                let info = serde_json::json!({"ok": true, "path": self.lc71.k.tables, "leaders": t.leaders_b58(), "precursors": t.prec.len(), "meta": t.meta});
                self.line(format!("  {NAME} TABLES loaded: {} leaders ({}), {} precursors, built {}, {} days ({})", t.leaders.len(),
                    t.leaders_b58().iter().map(|s| s[..8].to_string()).collect::<Vec<_>>().join(" "), t.prec.len(), t.meta["built"].as_str().unwrap_or("?"), t.meta["days"], self.lc71.k.tables));
                self.lc71.tab = Some(Arc::new(t));
                let mut r = info.clone(); r["ev"] = "lc_tables".into(); r["t"] = now.into();
                self.rec(r);
                self.lc71.tab_info = Some(info);
                // a new leader list: the live windows' guard sets follow it (their next tries); a guard of another size is checked again
                if changed && !self.lc71.lw.is_empty() {
                    let ids: Vec<(u64, Pk)> = self.lc71.lw.keys().filter_map(|id| self.wins.get(id).filter(|w| w.disarmed.is_none()).map(|w| (*id, w.mint))).collect();
                    for (id, m) in ids { self.lc71_set(id, &m); }
                }
            }
            Err(e) => {
                self.rec(serde_json::json!({"ev": "lc_tables", "ok": false, "err": e, "in_use": self.lc71.tab.is_some(), "t": now}));
                self.line(format!("  {NAME} TABLES NOT loaded ({e}): {}", if self.lc71.tab.is_some() { "the old ones stay" } else { "LEADCOPY waits (nothing arms without tables)" }));
            }
        }
    }

    // ---- the executed feed ----
    /// THE CLOCK (on_exec, before the tx's creates and trades): the would-windows' last slots, the live windows' stop after the leader's buy,
    /// the finished would-windows' end records
    pub(super) fn lc71_slot(&mut self, slot: u64, t_rx: u64) {
        if slot <= self.lc71.clock { return; }
        self.lc71.clock = slot;
        self.lc71.last_t = self.lc71.last_t.max(t_rx);
        if self.lc71.t_on.is_none() { self.lc71.t_on = Some(t_rx); }
        if self.lc71.mode == M3::Live && self.lc71.t_live.is_none() { self.lc71.t_live = Some(t_rx); }
        let after = self.lc71.k.after;
        let mut stop_live: Vec<u64> = Vec::new();
        let mut ended: Vec<Pk> = Vec::new();
        for w in self.lc71.wins.iter_mut().filter(|w| !w.done) {
            if w.end.is_none() && slot > w.hi { w.end = Some((w.hi, "expired")); ended.push(w.mint); }
            // live: the window stops lc_after slots after the leader's buy (a later try would buy far behind it)
            if let (Some(l), Some(id)) = (w.lead, w.live) { if slot > l.s + after && w.live_end.is_none() { stop_live.push(id); } }
        }
        for m in ended { self.lc71.open.remove(&m); }
        let gone: Vec<(u64, Pk)> = self.lc71.wins.iter().filter(|w| !w.done && w.end.is_none() && !self.det.followed(&w.mint)).map(|w| (w.sid, w.mint)).collect();
        for (sid, m) in gone { if let Some(w) = self.lc71.win_mut(sid) { w.end = Some((slot, "gone")); } self.lc71.open.remove(&m); }
        for id in stop_live { if self.wins.get(&id).is_some_and(|w| w.disarmed.is_none()) { self.disarm(id, "lc_after"); } }
        self.lc71_finish_windows(slot);
        // the books: tokens the detector left (every ~1500 slots)
        if slot >= self.lc71.pruned + 1500 {
            self.lc71.pruned = slot;
            let det = &self.det;
            self.lc71.pfb.retain(|m, _| det.followed(m));
            let det = &self.det;
            self.lc71.done.retain(|m, s| det.followed(m) || *s + 3000 > slot);
        }
    }

    /// does a leader hold >= 1 token of `mint` now (the true-balance book; without a snapshot / post of it: the detector's net-trade balance)
    fn lc71_holder(&self, mint: &Pk, t: &Tables) -> Option<(Pk, u64, &'static str)> {
        for l in &t.leaders {
            let tb = self.d43.book.as_ref().and_then(|b| b.true_balance(mint, l));
            let (bal, src) = match tb { Some(b) => (b, "book"), None => (self.det.bal(mint, l).max(0) as u64, "trades") };
            if bal >= lx::FLOOR_RAW { return Some((*l, bal, src)); }
        }
        None
    }

    /// ONE TRADE (on_exec, after the detector took it and T2 / RA / SCH decided on it)
    pub(super) fn lc71_trade(&mut self, t: &pl::Trade, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        if t.user == self.user { return; }
        let Some(tab) = self.lc71.tab.clone() else { return };
        let mint = t.mint;
        // the windows of the token: the tape, a leader's buy (the would-fill), another kind armed meanwhile
        if !self.lc71.wins.is_empty() && self.lc71.wins.iter().any(|w| !w.done && w.mint == mint) {
            let other_kind = self.armed.get(&mint).copied().filter(|id| !self.lc71_w(*id)).map(|id| kind_of(self, id));
            let wins_t2ra = other_kind.is_some_and(|k| matches!(k, "t2" | "rearm" | "wide" | "qf2"));
            let lead = t.buy && tab.is_leader(&t.user);
            // the leader's FIRST buy on the token as the engine saw it (the study counts only first buys; the guard passes on any)
            let lead_first = lead && self.det.first_buy(&mint, &t.user) == Some(t.s.max(1));
            let mut close: Vec<(u64, &'static str)> = Vec::new();
            for w in self.lc71.wins.iter_mut().filter(|w| !w.done && w.mint == mint) {
                w.tape.push(lx::Row { s: t.s, i: t.i, j: t.j, buy: t.buy, vsol: t.vsol, vtok: t.vtok });
                if w.end.is_some() { continue; }
                if other_kind.is_some() && w.overlap.is_none() { w.overlap = other_kind; }
                if wins_t2ra { w.end = Some((t.s, "superseded")); close.push((w.sid, "superseded")); continue; }
                if lead {
                    if t.s < w.lo { w.end = Some((t.s, "leader_before_window")); close.push((w.sid, "leader_before_window")); }
                    else {
                        w.lead = Some(LBuy { w: t.user, s: t.s, i: t.i, j: t.j, sol: t.sol, tok: t.tok, vsol: t.vsol, vtok: t.vtok, first: lead_first, t: t.t_rx });
                        w.end = Some((t.s, "leader_bought"));
                        close.push((w.sid, "leader_bought"));
                    }
                }
            }
            for (sid, why) in close {
                self.lc71.open.remove(&mint);
                if why == "leader_bought" { self.lc71.done.insert(mint, t.s); }
                let live = self.lc71.wins.iter().find(|w| w.sid == sid).and_then(|w| w.live);
                // live: a leader's buy before the window = a stale price at the first try (disarmed); superseded = T2 / RA took it (disarmed there)
                if why == "leader_before_window" { if let Some(id) = live.filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())) { self.disarm(id, "leader_before_window"); } }
            }
        }
        // THE TRIGGER: a precursor's first buy on a followed token
        if !t.buy || !tab.is_prec(&t.user) { return; }
        let seen = self.lc71.pfb.entry(mint).or_default();
        if seen.contains(&t.user) { return; }
        seen.push(t.user);
        self.lc71.n.prec_buys += 1;
        if !self.det.followed(&mint) || t.vsol >= pl::UNTRADE_V { self.lc71.n.not_followed += 1; return; }
        let k = self.lc71.k.clone();
        // the token's open window: extended (the study's merge of overlapping windows)
        if let Some(&sid) = self.lc71.open.get(&mint) {
            let hi = t.s + k.window;
            let mut ext: Option<(u64, u64)> = None;
            if let Some(w) = self.lc71.win_mut(sid) {
                w.precs.push((t.user, t.s, t.i));
                if hi > w.hi { w.hi = hi; ext = w.live.map(|id| (id, hi)); }
            }
            self.lc71.n.merged += 1;
            if let Some((id, hi)) = ext { self.lc71_extend(id, hi); }
            return;
        }
        let base = |why: &str| serde_json::json!({"ev": "presend_lc_skip", "name": NAME, "why": why, "mint": b58(&mint), "precursor": b58(&t.user), "slot": t.s, "idx": t.i,
            "sol": t.sol as f64 / 1e9, "vsol": t.vsol as f64 / 1e9, "t": t.t_rx});
        let skip = |p: &mut PsLive, why: &'static str, extra: Option<(&str, serde_json::Value)>| {
            *p.lc71.n.skips.entry(why).or_default() += 1;
            let mut r = base(why);
            if let Some((k, v)) = extra { r[k] = v; }
            p.rec(r);
        };
        if self.lc71.done.contains_key(&mint) { skip(self, "lc_one_trip", Some(("trip_slot", self.lc71.done[&mint].into()))); return; }
        let age = t.s.saturating_sub(self.det.create_slot(&mint).unwrap_or(t.s));
        if k.max_age > 0 && age > k.max_age { skip(self, "lc_age", Some(("age", age.into()))); return; }
        if let Some((l, bal, src)) = self.lc71_holder(&mint, &tab) {
            skip(self, "lc_leader_holds", Some(("leader", serde_json::json!({"wallet": b58(&l), "tok": bal, "src": src})))); return;
        }
        if let Some(id) = self.armed.get(&mint).copied() {
            let kd = kind_of(self, id);
            *self.lc71.n.blocked.entry(kd).or_default() += 1;
            skip(self, "lc_blocked_armed", Some(("armed", serde_json::json!({"w": id, "kind": kd})))); return;
        }
        // a would-arm
        self.lc71.n.would += 1;
        self.lc71.sid += 1;
        let sid = self.lc71.sid;
        let (lo, hi) = (t.s + 1, t.s + k.window);
        let (live, not_armed) = if self.lc71.mode == M3::Live { self.lc71_arm_live(t, sid, lo, hi, launch_of, reactive_open) } else { (None, None) };
        let ps = tab.prec.get(&t.user).map(|p| p.json());
        let arm = serde_json::json!({"ev": "presend_lc_would_arm", "name": NAME, "mode": self.lc71.mode.s(), "sid": sid, "mint": b58(&mint), "precursor": b58(&t.user), "prec": ps,
            "buy": {"slot": t.s, "idx": t.i, "j": t.j, "sol": t.sol as f64 / 1e9, "tok": t.tok, "vsol": t.vsol as f64 / 1e9}, "lo": lo, "hi": hi, "age": age,
            "leaders": tab.leaders.len(), "leader_wallets": tab.leaders_b58(), "floor_raw": lx::FLOOR_RAW, "after": k.after, "exit": k.exit, "w": live, "not_armed": not_armed,
            "lim_x": 1.0 + k.up, "k": k.k, "size": k.size, "drop": -k.up, "t": t.t_rx});
        self.rec(arm);
        if live.is_none() {
            self.line(format!("  LC WOULD ARM s{sid} {} | precursor {} bought {:.3} SOL at slot {} (age {age}) | slots {lo}..{hi} | vSOL {:.1}{}", b58(&mint), &b58(&t.user)[..8],
                t.sol as f64 / 1e9, t.s, t.vsol as f64 / 1e9, not_armed.map(|w| format!(" | live: {w}")).unwrap_or_default()));
        }
        let mut tape = Tape::default();
        tape.push(lx::Row { s: t.s, i: t.i, j: t.j, buy: t.buy, vsol: t.vsol, vtok: t.vtok });
        self.lc71.open.insert(mint, sid);
        self.lc71.wins.push(Wn { sid, live, mint, lo, hi, arm_slot: t.s, arm_t: t.t_rx, exit: k.exit, precs: vec![(t.user, t.s, t.i)], tape, lead: None, end: None, overlap: None,
            live_end: None, live_fill: None, done: false });
    }

    /// LIVE: a would-arm -> a real window on the T2 path whose every try carries the leader-floor guard (None + why: not armed)
    fn lc71_arm_live(&mut self, t: &pl::Trade, sid: u64, lo: u64, hi: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> (Option<u64>, Option<&'static str>) {
        let mint = t.mint;
        let launch = launch_of(&mint).or_else(|| self.launches.get(&mint).cloned());
        let open_live = self.lc71.lw.keys().filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).count() as u64;
        let why = if self.lc71.held || self.lc71.budget.is_some() { Some("held") }
            else if self.lc71.live != LiveSt::Live { Some(match self.lc71.live { LiveSt::Verifying => "guard_verifying", _ => "guard_not_live" }) }
            else if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
            else if breaker_paused(&self.sh) { Some("breaker") }
            else if self.paused47_peek() { Some("pause_window") }
            else if self.pos.contains_key(&mint) || self.free_at.get(&mint).is_some_and(|f| Instant::now() < *f) { Some("blocked_position") }
            else if self.atas.contains_key(&mint) { Some("blocked_ata_open") }
            else if reactive_open(&mint) { Some("reactive_position") }
            else if open_live >= self.lc71.k.max_windows { Some("lc_max_windows") }
            else { psrearm::launch_refusal(launch.as_ref(), self.allow_holder) };
        if let Some(y) = why { *self.lc71.n.not_armed.entry(y).or_default() += 1; return (None, Some(y)); }
        let launch = launch.expect("checked");
        let k = self.lc71.k.clone();
        self.wid += 1;
        let id = self.wid;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        self.launches.insert(mint, launch.clone());
        let sw = SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot: hi, vsol: t.vsol, vtok: t.vtok, fr: t.fr(), pos: t.pos(), pace: pl::Pace::with_front(st_ns, k.k, slot_ns, None), n: 0,
            done: false, spend: k.size, rearm: false, ob6: 0.0, grd: Grd::default(), fpg: None, fab: None, blk: self.bl_send_hit(&mint), bd: self.bd_snap(&mint),
            g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None };
        self.lc71.lw.insert(id, (sid, k.exit));
        self.lc71_set(id, &mint);
        self.sh.wins.lock().unwrap().push(sw);
        self.armed.insert(mint, id);
        self.f47_arm(id);
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        self.wins.insert(id, Win { id, mint, whale: t.user, trig_slot: t.s, en_slot: hi, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0, last_deadline: 0,
            disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        self.lc71.n.live_arms += 1;
        let tl = self.lc71.tab.clone();
        let lim0 = t.vsol as f64 / t.vtok.max(1) as f64 * (1.0 + k.up);
        self.rec(serde_json::json!({"ev": "presend_live_arm", "kind": "lc", "w": id, "mint": b58(&mint), "en_slot": hi, "k": k.k, "spend": k.size, "drop": -k.up, "lim0": lim0, "arm_slot": t.s,
            "dry": self.cfg.dry, "lc": {"sid": sid, "precursor": b58(&t.user), "lo": lo, "hi": hi, "exit": k.exit, "after": k.after, "leaders": tl.as_ref().map(|t| t.leaders_b58()),
                "floor_raw": lx::FLOOR_RAW, "max_viol": tl.as_ref().map(|t| t.max_viol()), "program": b58(&k.program)}, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  LC ARM w{id} (s{sid}) {} | precursor {} bought {:.3} SOL at slot {} | slots {lo}..{hi} | {} tries/slot, guard: {} leader floors, limit {:.2}x, {:.3} SOL, exit {} slots",
            b58(&mint), &b58(&t.user)[..8], t.sol as f64 / 1e9, t.s, k.k, tl.as_ref().map_or(0, |t| t.leaders.len()), 1.0 + k.up, k.size as f64 / 1e9, k.exit));
        (Some(id), None)
    }
    /// a live window's guard set (the sender's): one floor of 1 token per leader on its ATA of the mint (the mint's token program)
    fn lc71_set(&self, id: u64, mint: &Pk) {
        let Some(tab) = self.lc71.tab.as_ref() else { return };
        let prog = if self.launches.get(mint).is_some_and(|l| !l.is_create_v2) { *arbx::pda::TOKEN_PROGRAM } else { *arbx::pda::TOKEN_2022 };
        let mut h = ps43_guard::HSet::default();
        for l in tab.leaders.iter().take(ps43_guard::MAXN.min(lx::MAX_LEADERS)) {
            h.f[h.n as usize] = (arbx::pda::ata(l, mint, &prog), lx::FLOOR_TOKENS, *l);
            h.n += 1;
        }
        h.why = ps43_guard::WHY_OK;
        h.t_snap = arbx::fast::mono_ns();
        let n = h.n;
        w_put(id, Arc::new(LcLive { g: self.lc71_guard(n as usize), h, up: self.lc71.k.up, n }));
    }
    /// a live window extended by a later precursor's first buy (its last slot moves)
    fn lc71_extend(&mut self, id: u64, hi: u64) {
        if let Some(w) = self.wins.get_mut(&id) { if w.disarmed.is_none() { w.en_slot = w.en_slot.max(hi); } else { return; } }
        if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.en_slot = s.en_slot.max(hi); }
    }

    /// would-windows past their end whose paper is final -> presend_lc_window_end
    fn lc71_finish_windows(&mut self, slot: u64) {
        let (kk, size) = (self.lc71.k.k, self.lc71.k.size as f64 / 1e9);
        let mode = self.lc71.mode;
        let mut out: Vec<serde_json::Value> = Vec::new();
        for w in self.lc71.wins.iter_mut().filter(|w| !w.done) {
            let Some((es, why)) = w.end else { continue };
            let due = match w.lead { Some(l) => slot > l.s + w.exit + SETTLE_AFTER, None => slot > es.max(w.lo) };
            if !due { continue; }
            w.done = true;
            // armed slots (the bill): the first slot .. the leader's buy slot (a would-fill) or the last active slot
            let last = match (w.lead, why) { (Some(l), _) => l.s, (None, "expired") => w.hi, (None, _) => es.min(w.hi) };
            let armed = if why == "leader_before_window" { 0 } else { (last + 1).saturating_sub(w.lo) };
            let bill = lx::bill(kk, armed);
            let paper: serde_json::Value;
            let mut fill = serde_json::Value::Null;
            let (mut p1, mut p27, mut psz) = (0.0, 0.0, 0.0);
            if let Some(l) = w.lead {
                let trig = (l.s, l.i);
                let ours = lx::backrun_ours(&w.tape, trig, 1.0, w.exit);
                let grid: serde_json::Map<String, serde_json::Value> = lx::PAPER_K.iter().map(|k| (format!("k{k}"), r6(lx::backrun(&w.tape, trig, Some(*k), 1.0, w.exit).0).into())).collect();
                let (pk, fv, xs) = lx::backrun(&w.tape, trig, Some(lx::MAIN_K), 1.0, w.exit);
                let sz = lx::backrun_ours(&w.tape, trig, size, w.exit);
                // the price at the would-fill (k 27) vs the price before the leader's buy: within the try's limit (1 + lc_max_up)?
                let (v0, t0) = w.tape.state_before(l.s, l.i as u64);
                let (v1, t1) = w.tape.state_before(l.s, l.i as u64 + lx::MAIN_K);
                let up = (v1 / t1) / (v0 / t0);
                p1 = ours; p27 = pk; psz = sz;
                fill = serde_json::json!({"k": lx::MAIN_K, "slot": l.s, "idx": l.i as u64 + lx::MAIN_K, "vsol": fv, "x_pre_leader": r4(up), "exit_slot": xs});
                paper = serde_json::json!({"size": 1.0, "ours": r6(ours), "grid": grid, "at_size": {"size": size, "ours": r6(sz)}, "bill": bill, "armed_slots": armed, "tries": kk * armed,
                    "net_ours": r6(ours - bill as f64 / 1e9), "net_at_size": r6(sz - bill as f64 / 1e9)});
            } else {
                paper = serde_json::json!({"bill": bill, "armed_slots": armed, "tries": kk * armed, "net_ours": r6(-(bill as f64) / 1e9), "net_at_size": r6(-(bill as f64) / 1e9)});
            }
            out.push(serde_json::json!({"ev": "presend_lc_window_end", "name": NAME, "mode": mode.s(), "sid": w.sid, "w": w.live, "mint": b58(&w.mint),
                "precursors": w.precs.iter().map(|(p, s, i)| serde_json::json!([b58(p), s, i])).collect::<Vec<_>>(), "lo": w.lo, "hi": w.hi, "arm_slot": w.arm_slot,
                "end": {"why": why, "slot": es}, "live_end": w.live_end, "leader_bought": w.lead.is_some(), "leader": w.lead.map(|l| l.json(w.lo, w.arm_slot)),
                "would_fill": fill, "paper": paper, "exit": w.exit, "overlap": w.overlap, "live_fill": w.live_fill, "t": arbx::feeds::clock::now_ns()}));
            let n = &mut self.lc71.n;
            n.done += 1; *n.ends.entry(why).or_default() += 1; n.armed_slots += armed; n.bill += bill;
            let d = n.paper_days.entry(pkt_day(w.arm_t)).or_default();
            d.0 += 1;
            d.2 += p1 - bill as f64 / 1e9;
            if w.lead.is_some() { n.lead_in += 1; n.fills += 1; n.paper1 += p1; n.paper1_k27 += p27; n.paper_sz += psz; d.1 += 1; }
        }
        for r in out { self.rec(r); }
        self.lc71.wins.retain(|w| !w.done);
    }

    // ---- the T2 machinery's callbacks for a live LC window ----
    /// T2 / RA arm on `mint`: its live LC window ends "superseded" (one window per token; T2 / RA win)
    pub(super) fn lc71_take_over(&mut self, mint: &Pk) {
        if self.lc71.lw.is_empty() { return; }
        if let Some(&id) = self.armed.get(mint) { if self.lc71_w(id) { self.lc71.n.superseded += 1; self.disarm(id, "superseded"); } }
    }
    /// every live LC window ends (mode left live / a budget)
    fn lc71_end_live(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.lc71.lw.keys().copied().filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).collect();
        for id in ids { self.disarm(id, why); }
    }
    /// disarm(): a live LC window's end -> its record's "lc" part (None: not an LC window)
    pub(super) fn lc71_end(&mut self, id: u64, why: &'static str) -> Option<serde_json::Value> {
        let (sid, _) = *self.lc71.lw.get(&id)?;
        let clock = self.lc71.clock;
        let mut j = serde_json::json!({"sid": sid});
        if let Some(w) = self.lc71.win_mut(sid) {
            w.live_end = Some(why);
            if w.end.is_none() { w.end = Some((clock.max(w.arm_slot), match why { "superseded" => "superseded", "expired" => "expired", _ => "live_end" })); }
            j = serde_json::json!({"sid": sid, "precursors": w.precs.len(), "lo": w.lo, "hi": w.hi, "leader": w.lead.map(|l| serde_json::json!({"wallet": b58(&l.w), "slot": l.s, "idx": l.i}))});
            let m = w.mint;
            if w.end.is_some_and(|e| e.1 != "leader_bought") && self.lc71.open.get(&m) == Some(&sid) { self.lc71.open.remove(&m); }
        }
        Some(j)
    }
    pub(super) fn lc71_spend(&self, w: u64) -> Option<u64> { self.lc71_w(w).then_some(self.lc71.k.size) }
    pub(super) fn lc71_att(&mut self, a: &Att) { if self.lc71_w(a.w) { self.lc71.n.tries += 1; } }
    pub(super) fn lc71_land(&mut self, r: &mut serde_json::Value, l: &Land) {
        if !self.lc71_w(l.att.w) { return; }
        r["kind"] = "lc".into();
        self.lc71.n.lands += 1;
        if l.res != "ok" && l.res != "unseen" { self.lc71.n.failed += 1; }
        if r.get("guard_abort").is_some_and(|g| g["kind"] == "floors") { self.lc71.n.guard_aborts += 1; }
    }
    /// a failed LC try's fee: LC's own per-day fee budget (the run's accounting is unchanged: it counts there too)
    pub(super) fn lc71_failed(&mut self, w: u64, fee: u64, t: u64) {
        if !self.lc71_w(w) { return; }
        self.lc71.n.fee_failed += fee;
        let d = pkt_day(t);
        if self.lc71.fee_day.0 != d { self.lc71.fee_day = (d, 0); }
        self.lc71.fee_day.1 += fee;
        self.lc71_budget();
    }
    /// a live LC fill: its record part (where it stands behind the leader's buy)
    pub(super) fn lc71_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64) -> Option<serde_json::Value> {
        let (sid, exit) = *self.lc71.lw.get(&att.w)?;
        self.lc71.done.insert(t.mint, t.s);
        let lead = self.lc71.wins.iter().find(|w| w.sid == sid).and_then(|w| w.lead);
        let (tb, trig) = match self.tapes.get(&t.mint) {
            Some((tp, _)) => { let v: Vec<&pl::Trade> = tp.iter().collect(); pssend63::tx_behind(&v, (t.s, t.i), att.sign_pos, att.lim, lead.map(|l| (l.s, l.i))) }
            None => (None, None),
        };
        self.lc71.n.live_fills += 1;
        self.lc71.fill_tb.push_back((t.t_rx, tb));
        while self.lc71.fill_tb.len() > 4096 { self.lc71.fill_tb.pop_front(); }
        let w = self.lc71.wins.iter().find(|w| w.sid == sid);
        let j = serde_json::json!({"name": NAME, "sid": sid, "precursor": w.and_then(|w| w.precs.first()).map(|p| b58(&p.0)), "lo": w.map(|w| w.lo), "hi": w.map(|w| w.hi),
            "leader": lead.map(|l| serde_json::json!({"wallet": b58(&l.w), "slot": l.s, "idx": l.i, "sol": l.sol as f64 / 1e9, "first_buy": l.first})),
            "tx_behind": tb, "trig": trig.map(|(s, i, src)| serde_json::json!({"slot": s, "idx": i, "src": src})), "slots_after_leader": lead.map(|l| t.s as i64 - l.s as i64),
            "lim": att.lim, "fee": fee, "tip": att.tip, "path": att.path, "spend": self.lc71.k.size, "exit": exit});
        if let Some(w) = self.lc71.win_mut(sid) { w.live_fill = Some(serde_json::json!({"slot": t.s, "idx": t.i, "tx_behind": tb, "tokens": t.tok, "sol_in": t.sol})); }
        Some(j)
    }
    pub(super) fn lc71_fill_done(&mut self) { self.lc71_budget(); }
    pub(super) fn lc71_exit_note(&mut self, w: u64, why: &'static str) { if self.lc71_w(w) { *self.lc71.n.exits.entry(why).or_default() += 1; } }
    pub(super) fn lc71_close(&mut self, w: u64, sold: bool) { if self.lc71_w(w) { self.lc71.n.closed += 1; if !sold { self.lc71.n.unsold += 1; } } }
    pub(super) fn lc71_rz(&self, w: u64) -> Option<crossbeam_channel::Sender<(u64, i64)>> { self.lc71_w(w).then(|| self.lc71.rz_tx.clone()) }
    pub(super) fn lc71_tag(&self, w: u64) -> Option<(&'static str, &'static str, serde_json::Value)> {
        let (sid, exit) = *self.lc71.lw.get(&w)?;
        Some(("lc", "lc", serde_json::json!({"sid": sid, "spend": self.lc71.k.size, "exit": exit})))
    }
    /// an LC position's exit: its own slot timer (no ms timer, no TP / SL) and its wall-clock backstop
    pub(super) fn lc71_exit(&self, w: u64) -> Option<(u64, u64)> { self.lc71.lw.get(&w).map(|x| (x.1, 0)) }
    pub(super) fn lc71_wall(&self, w: u64) -> Option<u64> { self.lc71.lw.get(&w).map(|x| ps43::st::wall_ms(x.1, self.d43.deadman_live)) }

    /// THE BUDGETS and the STAGE-1 STOPS (live only) -> back to LOG, held
    fn lc71_budget(&mut self) {
        if self.lc71.mode != M3::Live { return; }
        let (n, k) = (&self.lc71.n, &self.lc71.k);
        let fills = n.live_fills;
        let mean = if fills > 0 { (n.realized - n.fee_failed as i64) as f64 / fills as f64 / 1e6 } else { 0.0 };
        let hit: Option<(&'static str, String, bool)> = if fills >= k.max_fills { Some(("lc_max_fills", format!("{fills} fills >= {}", k.max_fills), false)) }
            else if self.lc71.fee_day.1 >= k.fee_cap { Some(("lc_fee_cap", format!("failed-try fees today ({}) {:.4} >= {:.4} SOL", self.lc71.fee_day.0, self.lc71.fee_day.1 as f64 / 1e9, k.fee_cap as f64 / 1e9), false)) }
            else if -n.realized >= k.loss_cap as i64 { Some(("lc_loss_cap", format!("realized {:+.4} SOL <= -{:.4}", n.realized as f64 / 1e9, k.loss_cap as f64 / 1e9), false)) }
            else if fills >= k.stop_after && n.rz_n >= k.stop_after && mean < k.stop_mean { Some(("lc_stop_mean", format!("(realized - failed-try fees) / fill {mean:+.2} mSOL < {} after {fills} fills", k.stop_mean), true)) }
            else { self.lc71_tx_stop().map(|w| ("lc_stop_landing", w, true)) };
        let Some((why, what, stage)) = hit else { return };
        self.lc71.budget = Some(why);
        self.lc71.budget_what = Some(what.clone());
        self.lc71.mode = M3::Log;
        self.lc71.live = LiveSt::No;
        let t = arbx::feeds::clock::now_ns();
        self.rec(serde_json::json!({"ev": "lc_budget", "name": NAME, "why": why, "what": what, "stage1_stop": stage, "fills": fills, "t": t}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip71": {"leadcopy": {"leadcopy": "log"}}, "was": {"dip71": {"leadcopy": {"leadcopy": "live"}}}, "budget": why, "t": t}));
        if stage { self.line(format!("  LC STOP ({why}: {what}): back to LOG (open positions still exit); write \"leadcopy\": \"log\", then \"live\" to resume")); }
        else { self.line(format!("  LC BUDGET REACHED ({why}: {what}): back to LOG (open positions still exit); write \"leadcopy\": \"log\", then \"live\" to resume")); }
        self.alert(arbx::alerts::Level::Warning, "dip_lc_budget", why, "⏸️", if stage { "LEADCOPY back to LOG: a stage-1 stop" } else { "LEADCOPY back to LOG: a budget was reached" },
            arbx::alerts::format::Body::new().kv("why", why.to_string()).kv("what", what));
        self.lc71_end_live(if stage { "lc_stop" } else { "lc_budget" });
    }
    /// the landing stop: live for >= stop_hours, >= 5 fills in the last stop_hours, their median tx_behind the leader > stop_tx (None = a later slot)
    fn lc71_tx_stop(&self) -> Option<String> {
        let k = &self.lc71.k;
        let span = (k.stop_hours * 3.6e12) as u64;
        let now = self.lc71.last_t;
        let live_since = self.lc71.t_live?;
        if now < live_since + span { return None; }
        let mut v: Vec<u64> = self.lc71.fill_tb.iter().filter(|x| x.0 + span >= now).map(|x| x.1.unwrap_or(u64::MAX)).collect();
        if v.len() < STOP_TX_MIN_FILLS { return None; }
        v.sort_unstable();
        let med = v[v.len() / 2];
        (med > k.stop_tx).then(|| format!("median tx_behind the leader's buy of the last {} fills ({:.1} h) {} > {}", v.len(), k.stop_hours, if med == u64::MAX { "later slot".to_string() } else { med.to_string() }, k.stop_tx))
    }

    /// the clock (tick): the control file, the tables, the guard check, the realized results, the budgets, the status
    pub(super) fn lc71_tick(&mut self) {
        self.lc71_ctl_check(false);
        if !self.lc71.used { return; }
        self.lc71_tables_take();
        self.lc71_tables_check(false);
        self.lc71_verified();
        while let Ok((_, pnl)) = self.lc71.rz_rx.try_recv() { self.lc71.n.realized += pnl; self.lc71.n.rz_n += 1; self.lc71_budget(); }
        if self.lc71.mode == M3::Live { self.lc71_budget(); }
        if self.lc71.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.lc71.last_status = Some(Instant::now()); self.lc71_status_rec(); }
    }
    /// stage 0's numbers: (would-arms per day, leader-bought-in-window share, paper mSOL per would-fill at 1 SOL (ours), would-fills, net SOL incl. the bill)
    pub(super) fn lc71_stage0(&self) -> (f64, f64, f64, u64, f64) {
        let n = &self.lc71.n;
        let hours = match self.lc71.t_on { Some(t0) => (self.lc71.last_t.saturating_sub(t0)) as f64 / 3.6e12, None => 0.0 };
        let per_day = if hours > 0.05 { n.would as f64 / hours * 24.0 } else { 0.0 };
        let share = if n.done > 0 { n.lead_in as f64 / n.done as f64 } else { 0.0 };
        let m = if n.fills > 0 { n.paper1 / n.fills as f64 * 1e3 } else { 0.0 };
        (per_day, share, m, n.fills, n.paper1 - n.bill as f64 / 1e9)
    }
    fn lc71_status_rec(&mut self) {
        let (per_day, share, m1, nf, net1) = self.lc71_stage0();
        let x = &self.lc71;
        let n = &x.n;
        let open = x.open.len();
        let live_open = x.lw.keys().filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).count();
        let arms_ok = per_day >= STAGE0_ARMS.0 && per_day <= STAGE0_ARMS.1;
        let share_ok = share >= STAGE0_SHARE;
        let paper_ok = nf >= STAGE0_FILLS && m1 >= 0.5 * MODEL_MSOL && net1 > 0.0;
        let pass = serde_json::json!({"arms_per_day": r4(per_day), "arms_ok": arms_ok, "leader_share": r4(share), "share_ok": share_ok, "paper_msol_per_fill": r4(m1),
            "paper_ok": paper_ok, "would_fills": nf, "net_sol": r6(net1), "model_msol": MODEL_MSOL, "model_share": 0.139, "model_arms_per_day": 155.6});
        let tabj = x.tab.as_ref().map(|t| serde_json::json!({"leaders": t.leaders.len(), "precursors": t.prec.len(), "built": t.meta["built"], "days": t.meta["days"]}));
        let guard: serde_json::Value = match &x.live { LiveSt::No => serde_json::Value::Null, LiveSt::Verifying => "verifying".into(), LiveSt::Live => "live".into(), LiveSt::Refused(e) => format!("refused: {e}").into() };
        let live = serde_json::json!({"arms": n.live_arms, "open": live_open, "not_armed": n.not_armed, "tries": n.tries, "lands": n.lands, "failed": n.failed,
            "guard_aborts": n.guard_aborts, "fee_failed": n.fee_failed, "fee_today": x.fee_day.1, "fills": n.live_fills, "exits": n.exits, "closed": n.closed, "unsold": n.unsold,
            "realized": n.realized, "realized_n": n.rz_n, "superseded": n.superseded});
        let paper = serde_json::json!({"size": 1.0, "ours": r6(n.paper1), "k27": r6(n.paper1_k27), "net": r6(net1)});
        let paper_sz = serde_json::json!({"size": x.k.size as f64 / 1e9, "ours": r6(n.paper_sz), "net": r6(n.paper_sz - n.bill as f64 / 1e9)});
        let days: serde_json::Map<_, _> = n.paper_days.iter().map(|(d, v)| (d.clone(), serde_json::json!({"ended": v.0, "fills": v.1, "net": r6(v.2)}))).collect();
        let mut j = serde_json::json!({"ev": "lc_status", "name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "budget_what": x.budget_what, "guard": guard,
            "tables": tabj, "prec_buys": n.prec_buys, "not_followed": n.not_followed, "would_arms": n.would, "merged": n.merged, "skips": n.skips, "blocked": n.blocked, "open": open,
            "ended": n.done, "ends": n.ends, "leader_in": n.lead_in, "would_fills": n.fills, "armed_slots": n.armed_slots, "bill": n.bill});
        j["paper"] = paper; j["paper_at_size"] = paper_sz; j["days"] = days.into(); j["stage0"] = pass; j["live"] = live; j["keys"] = x.k.json(); j["t"] = arbx::feeds::clock::now_ns().into();
        let sk: String = n.skips.iter().map(|(k, v)| format!("{} {v}", k.trim_start_matches("lc_"))).collect::<Vec<_>>().join(" ");
        let line = format!("LC status: {}{}{}{} | tables {} | precursor buys {} | would-arms {} ({:.0}/day) merged {} skips {} | ended {}: leader bought {} ({:.1}%) | would-fills {} paper {:+.4} SOL at 1 SOL ({:+.1} mSOL/fill) bill {:.4} net {:+.4} ({:+.4} at {:.2}) | STAGE-0 arms/day {:.0} [{}] leader in window {:.1}% [{}] paper {:+.1} of {:.1} mSOL/fill n {} [{}]{}",
            x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" }, x.budget.map(|b| format!(" ({b})")).unwrap_or_default(), x.live_word(),
            x.tab.as_ref().map_or("NOT loaded".to_string(), |t| format!("{} leaders {} precursors", t.leaders.len(), t.prec.len())), n.prec_buys, n.would, per_day, n.merged,
            if sk.is_empty() { "-".into() } else { sk }, n.done, n.lead_in, share * 100.0, n.fills, n.paper1, m1, n.bill as f64 / 1e9, net1, n.paper_sz - n.bill as f64 / 1e9, x.k.size as f64 / 1e9,
            per_day, if arms_ok { "ok" } else { "no" }, share * 100.0, if share_ok { "ok" } else { "no" }, m1, 0.5 * MODEL_MSOL, nf,
            if paper_ok { "ok" } else if nf < STAGE0_FILLS { "wait" } else { "no" },
            if x.mode == M3::Live || n.live_arms > 0 { format!(" | LIVE arms {} open {} tries {} lands {} failed {} (guard {}) fees {:.4} SOL (today {:.4}) fills {} realized {:+.4} SOL ({} known){}", n.live_arms, live_open, n.tries, n.lands,
                n.failed, n.guard_aborts, n.fee_failed as f64 / 1e9, x.fee_day.1 as f64 / 1e9, n.live_fills, n.realized as f64 / 1e9, n.rz_n, if n.not_armed.is_empty() { String::new() } else { format!(" not armed {:?}", n.not_armed) }) } else { String::new() });
        self.rec(j);
        self.line(line);
    }
    pub(super) fn lc71_fs(&self) -> Option<serde_json::Value> { self.lc71.used.then(|| self.lc71.state()) }
    pub(super) fn lc71_status(&self) -> String {
        let x = &self.lc71;
        if !x.used { return String::new(); }
        format!(" | LC {}: would-arms {} ended {} would-fills {} live arms {} fills {}", x.mode.s().to_uppercase(), x.n.would, x.n.done, x.n.fills, x.n.live_arms, x.n.live_fills)
    }
    pub(super) fn lc71_finish(&self) -> Option<serde_json::Value> {
        let x = &self.lc71;
        if !x.used { return None; }
        let n = &x.n;
        let (per_day, share, m1, nf, net1) = self.lc71_stage0();
        let mut j = serde_json::json!({"name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "keys": x.k.json(), "tables": x.tab_info, "prec_buys": n.prec_buys,
            "would_arms": n.would, "merged": n.merged, "skips": n.skips, "blocked": n.blocked, "ended": n.done, "ends": n.ends, "leader_in": n.lead_in, "would_fills": n.fills,
            "paper_ours": n.paper1, "paper_k27": n.paper1_k27, "paper_at_size": n.paper_sz, "bill": n.bill, "armed_slots": n.armed_slots});
        j["stage0"] = serde_json::json!({"arms_per_day": per_day, "leader_share": share, "paper_msol_per_fill": m1, "would_fills": nf, "net_sol": net1});
        j["live"] = serde_json::json!({"arms": n.live_arms, "not_armed": n.not_armed, "tries": n.tries, "lands": n.lands, "failed": n.failed, "guard_aborts": n.guard_aborts,
            "fee_failed": n.fee_failed, "fills": n.live_fills, "exits": n.exits, "closed": n.closed, "unsold": n.unsold, "realized": n.realized, "realized_n": n.rz_n,
            "superseded": n.superseded, "verifies": x.verifies});
        j["ctl_changes"] = x.ctl_changes.into(); j["ctl_errors"] = x.ctl_errors.into();
        Some(j)
    }
}

/// GOING LIVE (fail closed; simulation only, nothing sent): CROWDEXIT's check (ps43_guard::verify: the program executable, a deadline-only
/// ASSERT from our wallet passes, a late one fails "deadline", two empty floors fail "floors") + the LC shape: `n` never-created leader
/// token accounts with max_viol n - 1 fail "floors" (no leader holds -> the buy never runs). -> the pass's CU
pub async fn verify_lc(rpc: &rpc::Rpc, key: &SigningKey, user: Pk, g: &ps43_guard::G43, n: usize) -> Result<u64> {
    use snipe_guard::client as sgc;
    use snipe_guard::logic as sgl;
    ps43_guard::verify(rpc, key, user, g).await?;
    let gone = |b: u8| { let mut k = [0u8; 32]; k[0] = 0x71; k[1] = b; k[31] = 0x01; k };
    let s = rpc.slot().await.context("getSlot")?;
    let gd = sgc::Guard { deadline: Some(s + 50), floors: (0..n.max(1) as u8).map(|i| (gone(i), lx::FLOOR_TOKENS)).collect(), max_viol: n.saturating_sub(1) as u8, ..Default::default() };
    let ix = ps43_guard::guard_ix(g.program, &gd, user, None);
    let bh = rpc.latest_blockhash().await.map(|x| x.0).unwrap_or([0u8; 32]);
    let msg = build::compile_v0(user, &[build::cu_limit_ix(20_000), ix], bh, &[], &[]).map_err(|e| anyhow::anyhow!(e))?;
    let raw = build::sign(&msg, key);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
    let v = rpc.call("simulateTransaction", serde_json::json!([b64, { "sigVerify": false, "replaceRecentBlockhash": true, "encoding": "base64", "commitment": "processed" }])).await?;
    let e = &v["value"]["err"];
    let code = e.get("InstructionError").and_then(|x| (x.get(0)?.as_u64()? == 1).then(|| x.get(1)?.get("Custom")?.as_u64()).flatten());
    if code.and_then(|c| sgc::decode(c as u32)).map(|f| f.kind) != Some(sgl::K_FLOORS) {
        bail!("{n} empty leader floors with max_viol {} did not fail with the floors code ({e}) — LC stays log (fail closed)", n.saturating_sub(1));
    }
    Ok(v["value"]["unitsConsumed"].as_u64().unwrap_or(0))
}

#[cfg(test)]
#[path = "dip71_lc_tests.rs"]
mod dip71_lc_tests;
