// =====================================================================================================================
// dip69 SCH, the SCHEDULED-DUMPER pre-send arm (owner 8 Dec 2026 ~3:45 AM PKT: "build both log and live ready with hot switch"). Study:
// ~/sniper-studies/sniper-newarm-1207 (SPEC.md, FINDINGS.md 4; the reference code src/xhold.py, src/evalsch.py, src/replay_oos.py). The pure
// parts (the ledger file, the rule, the schedule, the first-crossing book, the paper) are src/sch.rs.
//   THE TRIGGER   a wallet W's FIRST crossing of 3% of the supply on a token the detector follows (any role: creators / create signers,
//                 create-slot insiders, everyone else), W in the ledger and passing the rule (sch_n_min / sch_q50_min / sch_iqr_max /
//                 sch_never_max) -> a candidate with its window a = cross + max(1, round(q25) - sch_pre), e = cross + round(q75) + sch_post
//   THE GATES     at the end of slot a - 1 (= the executed feed's first tx of a slot >= a, the re-arm's clock), in the study's order:
//                 W holds >= sch_keep_bag (0.5) of its crossing bag and >= sch_min_pct (1%) of the supply ("sch_bag"); sch_min_vsol (40) <=
//                 the curve < 100 vSOL ("sch_curve"); >= sch_min_bots (3) listed bots (the run's botdepth book) in slots [a - 101, a - 1]
//                 ("sch_bots"; no book: "sch_bots_unavailable"); >= sch_min_buyers (3) distinct buyers in [a - 21, a - 1] ("sch_buyers"); the
//                 live blocklist (W, a listed holder >= its threshold, a listed launcher: T2's bl_hit, "sch_blocklist"); one SCH window per
//                 token per 12 slots ("sch_dedupe"); no other window armed on the token ("sch_blocked_armed": T2 / RA win)
//   LOG           presend_sch_would_arm (every candidate passing the gates) + its would-window: it ends 30 ms after W's first sell (the rest
//                 of that slot still counts), on QUIET 5:2 (at the first slot >= arm + 5 fewer than 2 trades by others), at e, or when a
//                 T2 / RA window arms on the token ("superseded"); presend_sch_window_end once e passed and the paper is final: W's first
//                 sell after the arm (when, how much, in the window or not), W's first >= 50%-of-bag sell since the crossing (the study's
//                 label) in [a, e] or not, the would-fill (the first trade at or under (1 - drop) x the price 50 ms before it: the T2
//                 shadow's reference) and its paper at the T2 exit (the shadow's Path: TP / SL, the run's slot timer) after the tip +
//                 2 tx and the failed tries (presend.rs's cost formula), at sch_size and at the run's T2 size; the verdicts T2's other
//                 gates would have given; presend_sch_skip per gate refusal; sch_status + "SCH status:" every minute (stage 0's pass
//                 lines)
//   LIVE          a would-arm opens a real pre-send window on THE T2 PATH: sch_k tries per slot, limit (1 - drop) x the latest curve, the
//                 deadline +1, the run's routes / senders / caps / fee budget / one position at a time / blocklist per send / botdepth per
//                 try / lanes_off, the dip63 send profile "send_sch" (base = T2's); its window ends as above (whale_sold = W's sell);
//                 the exit = T2's (TP / SL, the run's timers). Every record of it says "kind": "sch". Not armed (the would-window still
//                 runs): stopped / breaker / pause window / our position, account or reactive buy on the token / its launch accounts
// HOT KEYS (the ledger control file, its own reader every ~10 s on its mtime). NO "sch" KEY (or "off") = dip68: nothing runs.
//   "sch": off | log | live (absent = off; a "live" at the run's FIRST read is HELD at log; a budget / stop sends it back to log, held;
//   live is refused in a dry run) | "sch_ledger" /root/dip/sch_ledger.json (re-read on its mtime, a stat every 60 s; a bad file keeps
//   the old one) | "sch_size" 0.1 SOL | "sch_k" 12 | "sch_n_min" 2 | "sch_q50_min" 2 | "sch_iqr_max" 20 | "sch_never_max" 0.3 | "sch_pre" 2 |
//   "sch_post" 2 | "sch_min_vsol" 40 | "sch_min_bots" 3 | "sch_min_buyers" 3 | "sch_keep_bag" 0.5 | "sch_min_pct" 1.0 | BUDGETS (live; each
//   -> back to LOG, held, "SCH BUDGET REACHED"): "sch_max_fills" 150, "sch_fee_cap" 0.3 SOL failed-try fees per PKT day, "sch_loss_cap"
//   0.15 SOL realized loss (run) | STAGE-1 STOPS (-> back to LOG, held, "SCH STAGE-1 STOP"): "sch_stop_mean" -2 mSOL per fill ((realized -
//   failed-try fees) / fills) once "sch_stop_after" 60 fills; "sch_stop_tx" 110: the median tx_behind of the fills of the last
//   "sch_stop_hours" 2 h above it (>= 5 fills, live >= that long; a fill in a later slot than its crossing trade counts as above)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::sch::{self as sx, Row, Rule};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

pub const NAME: &str = "SCH";
pub const K_MODE: &str = "sch";
pub const K_LEDGER: &str = "sch_ledger";
pub const K_SIZE: &str = "sch_size";
pub const K_K: &str = "sch_k";
pub const K_NMIN: &str = "sch_n_min";
pub const K_Q50: &str = "sch_q50_min";
pub const K_IQR: &str = "sch_iqr_max";
pub const K_NEVER: &str = "sch_never_max";
pub const K_PRE: &str = "sch_pre";
pub const K_POST: &str = "sch_post";
pub const K_VSOL: &str = "sch_min_vsol";
pub const K_BOTS: &str = "sch_min_bots";
pub const K_BUYERS: &str = "sch_min_buyers";
pub const K_BAG: &str = "sch_keep_bag";
pub const K_PCT: &str = "sch_min_pct";
pub const K_FILLS: &str = "sch_max_fills";
pub const K_FEE: &str = "sch_fee_cap";
pub const K_LOSS: &str = "sch_loss_cap";
pub const K_SMEAN: &str = "sch_stop_mean";
pub const K_SAFTER: &str = "sch_stop_after";
pub const K_STX: &str = "sch_stop_tx";
pub const K_SHOURS: &str = "sch_stop_hours";
pub const KEYS: [&str; 23] = [K_MODE, K_LEDGER, K_SIZE, K_K, K_NMIN, K_Q50, K_IQR, K_NEVER, K_PRE, K_POST, K_VSOL, K_BOTS, K_BUYERS, K_BAG, K_PCT, K_FILLS, K_FEE, K_LOSS,
    K_SMEAN, K_SAFTER, K_STX, K_SHOURS, "sch_note"];
pub const LEDGER_DEF: &str = "/root/dip/sch_ledger.json";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const LEDGER_STAT: Duration = Duration::from_secs(60);
/// the study's PAPER per would-fill (test add-on f1, FINDINGS 4): stage 0 wants >= half of it
pub const MODEL_MSOL: f64 = 24.8;
/// stage 0's would-arm band per day and W's in-window share
pub const STAGE0_ARMS: (f64, f64) = (300.0, 400.0);
pub const STAGE0_IN: f64 = 0.55;
pub const STAGE0_FILLS: u64 = 150;
/// the landing stop needs this many fills in its span
const STOP_TX_MIN_FILLS: usize = 5;

// ---------------------------------------------------------------------------------------------------------------- the sender's view
static SCH_N: AtomicUsize = AtomicUsize::new(0);
static SCH_W: std::sync::RwLock<Option<FxHashSet<u64>>> = std::sync::RwLock::new(None);
/// window `id` is a live SCH window (one relaxed load while SCH has none)
#[inline]
pub fn is_win(id: u64) -> bool {
    if SCH_N.load(Ordering::Relaxed) == 0 { return false; }
    SCH_W.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(&id))
}
fn w_put(id: u64) { let mut g = SCH_W.write().unwrap_or_else(|e| e.into_inner()); let s = g.get_or_insert_with(FxHashSet::default); s.insert(id); SCH_N.store(s.len(), Ordering::Relaxed); }
fn w_del(id: u64) { let mut g = SCH_W.write().unwrap_or_else(|e| e.into_inner()); if let Some(s) = g.as_mut() { s.remove(&id); SCH_N.store(s.len(), Ordering::Relaxed); } }

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub ledger: String, pub size: u64, pub k: u64, pub rule: Rule, pub min_vsol: u64, pub min_bots: u32, pub min_buyers: u32, pub keep_bag: f64, pub min_pct: f64,
    pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64, pub stop_mean: f64, pub stop_after: u64, pub stop_tx: u64, pub stop_hours: f64,
}
impl Keys {
    pub fn defaults() -> Keys {
        Keys { ledger: LEDGER_DEF.into(), size: 100_000_000, k: 12, rule: Rule::default(), min_vsol: 40_000_000_000, min_bots: 3, min_buyers: 3, keep_bag: 0.5, min_pct: 1.0,
            max_fills: 150, fee_cap: 300_000_000, loss_cap: 150_000_000, stop_mean: -2.0, stop_after: 60, stop_tx: 110, stop_hours: 2.0 }
    }
    pub fn json(&self) -> serde_json::Value {
        let r = &self.rule;
        serde_json::json!({K_LEDGER: self.ledger, K_SIZE: self.size as f64 / 1e9, K_K: self.k, K_NMIN: r.n_min, K_Q50: r.q50_min, K_IQR: r.iqr_max, K_NEVER: r.never_max,
            K_PRE: r.pre, K_POST: r.post, K_VSOL: self.min_vsol as f64 / 1e9, K_BOTS: self.min_bots, K_BUYERS: self.min_buyers, K_BAG: self.keep_bag, K_PCT: self.min_pct,
            K_FILLS: self.max_fills, K_FEE: self.fee_cap as f64 / 1e9, K_LOSS: self.loss_cap as f64 / 1e9, K_SMEAN: self.stop_mean, K_SAFTER: self.stop_after, K_STX: self.stop_tx,
            K_SHOURS: self.stop_hours})
    }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(&'static str, String)>, pub any: bool }

fn check(k: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match k {
        K_LEDGER => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a path".into()),
        K_SIZE => { f(0.001, 2.0)?; if (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64 > cap { return Err(format!("above the per-buy cap {:.3} SOL", cap as f64 / 1e9)); } Ok(()) }
        K_K => i(1, 64), K_NMIN => i(1, 1000), K_Q50 => f(0.0, 3000.0), K_IQR => f(0.0, 3000.0), K_NEVER => f(0.01, 1.0), K_PRE | K_POST => i(0, 100),
        K_VSOL => f(0.0, 99.0), K_BOTS => i(0, 16), K_BUYERS => i(0, 50), K_BAG => f(0.0, 1.0), K_PCT => f(0.0, 3.0),
        K_FILLS => i(1, 100_000), K_FEE => f(0.001, 10.0), K_LOSS => f(0.001, 50.0), K_SMEAN => f(-1000.0, 0.0), K_SAFTER => i(1, 100_000), K_STX => i(1, 100_000),
        K_SHOURS => f(0.1, 48.0), "sch_note" => Ok(()),
        _ => Err("unknown".into()),
    }
}
/// the control file's SCH keys (pure). Err: not a JSON object (nothing changes)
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
    // a misspelled sch_* key is refused aloud
    for k in o.keys() { if k.starts_with("sch_") && !KEYS.contains(&k.as_str()) { errs.push(("sch_?", format!("\"{k}\": unknown SCH key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("sch_"));
    Ok(Ctl { mode, vals, errs, any })
}
fn apply_val(k: &mut Keys, key: &str, x: &serde_json::Value) {
    let sol = |x: &serde_json::Value| (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64;
    match key {
        K_LEDGER => k.ledger = x.as_str().unwrap_or(LEDGER_DEF).trim().into(), K_SIZE => k.size = sol(x), K_K => k.k = x.as_u64().unwrap_or(12),
        K_NMIN => k.rule.n_min = x.as_u64().unwrap_or(2) as u32, K_Q50 => k.rule.q50_min = x.as_f64().unwrap_or(2.0), K_IQR => k.rule.iqr_max = x.as_f64().unwrap_or(20.0),
        K_NEVER => k.rule.never_max = x.as_f64().unwrap_or(0.3), K_PRE => k.rule.pre = x.as_u64().unwrap_or(2) as i64, K_POST => k.rule.post = x.as_u64().unwrap_or(2) as i64,
        K_VSOL => k.min_vsol = sol(x), K_BOTS => k.min_bots = x.as_u64().unwrap_or(3) as u32, K_BUYERS => k.min_buyers = x.as_u64().unwrap_or(3) as u32,
        K_BAG => k.keep_bag = x.as_f64().unwrap_or(0.5), K_PCT => k.min_pct = x.as_f64().unwrap_or(1.0), K_FILLS => k.max_fills = x.as_u64().unwrap_or(150),
        K_FEE => k.fee_cap = sol(x), K_LOSS => k.loss_cap = sol(x), K_SMEAN => k.stop_mean = x.as_f64().unwrap_or(-2.0), K_SAFTER => k.stop_after = x.as_u64().unwrap_or(60),
        K_STX => k.stop_tx = x.as_u64().unwrap_or(110), K_SHOURS => k.stop_hours = x.as_f64().unwrap_or(2.0),
        _ => {}
    }
}
/// a refused key keeps its value: copied from the keys in force
fn keep_old(k: &mut Keys, old: &Keys, key: &str) {
    match key {
        K_LEDGER => k.ledger = old.ledger.clone(), K_SIZE => k.size = old.size, K_K => k.k = old.k, K_NMIN => k.rule.n_min = old.rule.n_min, K_Q50 => k.rule.q50_min = old.rule.q50_min,
        K_IQR => k.rule.iqr_max = old.rule.iqr_max, K_NEVER => k.rule.never_max = old.rule.never_max, K_PRE => k.rule.pre = old.rule.pre, K_POST => k.rule.post = old.rule.post,
        K_VSOL => k.min_vsol = old.min_vsol, K_BOTS => k.min_bots = old.min_bots, K_BUYERS => k.min_buyers = old.min_buyers, K_BAG => k.keep_bag = old.keep_bag,
        K_PCT => k.min_pct = old.min_pct, K_FILLS => k.max_fills = old.max_fills, K_FEE => k.fee_cap = old.fee_cap, K_LOSS => k.loss_cap = old.loss_cap,
        K_SMEAN => k.stop_mean = old.stop_mean, K_SAFTER => k.stop_after = old.stop_after, K_STX => k.stop_tx = old.stop_tx, K_SHOURS => k.stop_hours = old.stop_hours,
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------------------------- the state
/// one sell by W: slot, index, tokens, its share of W's bag then, SOL, slots after the crossing
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WSell { pub s: u64, pub i: u32, pub tok: u64, pub pct_bag: f64, pub sol: u64, pub ds: u64 }
impl WSell {
    fn json(&self, a: u64, e: u64) -> serde_json::Value {
        serde_json::json!({"slot": self.s, "idx": self.i, "tok": self.tok, "pct_supply": self.tok as f64 / pl::SUPPLY * 100.0, "pct_bag": r4(self.pct_bag * 100.0), "sol": self.sol as f64 / 1e9,
            "slots_after_cross": self.ds, "in_window": self.s >= a && self.s <= e})
    }
}
/// a candidate: W's first crossing (waiting for its first slot a)
#[derive(Clone, Debug)]
pub struct Cand {
    pub mint: Pk, pub w: Pk, pub role: u8, pub cs: u64, pub ci: u32, pub cj: i32, pub sig: [u8; 64], pub t: u64, pub cbal: i64, pub row: Row, pub a: u64, pub e: u64,
    /// the token's latest curve (vsol, vtok, fee rate, position)
    pub cur: (u64, u64, f64, (u64, u32, i32)),
    /// W's balance since the crossing (the study's d50 bag: buys added, sells taken out), its first sell, its first sell of >= 50% of the bag then
    pub bal: i64, pub sell1: Option<WSell>, pub d50: Option<WSell>,
}
impl Cand {
    fn role_s(&self) -> &'static str { match self.role { 3 => "creator", 2 => "insider", _ => "normal" } }
    /// W's trade on the token (after the crossing)
    fn w_trade(&mut self, t: &pl::Trade) {
        if t.buy { self.bal += t.tok as i64; return; }
        let ws = WSell { s: t.s, i: t.i, tok: t.tok, pct_bag: t.tok as f64 / (self.bal.max(1) as f64), sol: t.sol, ds: t.s.saturating_sub(self.cs) };
        if self.sell1.is_none() { self.sell1 = Some(ws); }
        // >= 50% of the bag with one raw unit of slack: an exact half (bots split bags in equal parts) counts, as the study's float32 tape counts it
        if self.d50.is_none() && t.tok as f64 + 1.0 >= 0.5 * self.bal as f64 { self.d50 = Some(ws); }
        self.bal -= t.tok as i64;
    }
}
/// a would-window (log and live): its candidate, its arm, its end, W's first sell after the arm, the paper
#[derive(Debug)]
pub struct Wn {
    pub sid: u64, pub live: Option<u64>, pub c: Cand, pub arm_slot: u64, pub arm_t: u64, pub arm_p: f64, pub gates: serde_json::Value, pub t2g: serde_json::Value,
    pub others: u32, pub qdec: Option<bool>,
    /// (slot, why, inclusive: the rest of that slot still takes a would-fill)
    pub end: Option<(u64, &'static str, bool)>,
    pub wsell: Option<WSell>, pub paper: sx::Paper, pub overlap: Option<&'static str>, pub cx: Option<Vec<arbx::crowdexit::Member>>, pub cx_fill: Option<serde_json::Value>,
    pub live_end: Option<&'static str>, pub live_fill: Option<serde_json::Value>, pub done: bool,
}
impl Wn {
    fn open_for(&self, t: &pl::Trade) -> bool {
        match self.end { None => true, Some((s, _, incl)) => incl && t.s <= s }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub crossings: u64, pub ledger: u64, pub cands: u64, pub skips: BTreeMap<&'static str, u64>, pub would: u64, pub would_role: BTreeMap<&'static str, u64>, pub blocked: BTreeMap<&'static str, u64>,
    pub ends: BTreeMap<&'static str, u64>, pub done: u64, pub d50_in: u64, pub wsell_in: u64, pub fills: u64, pub paper: [f64; 2], pub paper_net: [f64; 2], pub paper_n: [u64; 2],
    pub paper_days: BTreeMap<String, (u64, u64, f64, f64)>,
    pub live_arms: u64, pub not_armed: BTreeMap<&'static str, u64>, pub tries: u64, pub lands: u64, pub failed: u64, pub fee_failed: u64, pub live_fills: u64, pub exits: BTreeMap<&'static str, u64>,
    pub closed: u64, pub unsold: u64, pub realized: i64, pub rz_n: u64, pub superseded: u64,
}

pub struct Sch69 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub held: bool, pub budget: Option<&'static str>, pub budget_what: Option<String>,
    pub mode: M3, pub k: Keys, cap: u64,
    pub led: Option<Arc<sx::Ledger>>, led_at: Option<(String, Option<std::time::SystemTime>)>, led_rx: Arc<Mutex<Option<std::result::Result<sx::Ledger, String>>>>, led_loading: bool,
    led_stat: Option<Instant>, pub led_info: Option<serde_json::Value>,
    pub cross: sx::Cross, pub cands: Vec<Cand>, cand_mints: FxHashMap<Pk, u32>, pub wins: Vec<Wn>, pub last_a: FxHashMap<Pk, u64>,
    /// the study's "fake" tokens (a buy > 20 SOL while the curve was under 35 vSOL: its prep drops the token): no SCH on them from then on
    pub fake: FxHashMap<Pk, u64>,
    /// live SCH windows (engine id -> would-window sid), kept after their end for the fill / position
    pub lw: FxHashMap<u64, u64>,
    pub clock: u64, sid: u64, pub t_on: Option<u64>, pub t_live: Option<u64>, last_t: u64, pruned: u64,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    /// live fills: (feed time ns, tx_behind) for the landing stop; the failed-try fees of the PKT day (day, lamports)
    pub fill_tb: VecDeque<(u64, Option<u64>)>, pub fee_day: (String, u64),
    pub n: Cnt, last_status: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
}
impl Default for Sch69 {
    fn default() -> Sch69 {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Sch69 { ctl: None, used: false, first_done: false, held: false, budget: None, budget_what: None, mode: M3::Off, k: Keys::defaults(), cap: u64::MAX, led: None, led_at: None,
            led_rx: Arc::new(Mutex::new(None)), led_loading: false, led_stat: None, led_info: None, cross: sx::Cross::default(), cands: Vec::new(), cand_mints: FxHashMap::default(),
            wins: Vec::new(), last_a: FxHashMap::default(), fake: FxHashMap::default(), lw: FxHashMap::default(), clock: 0, sid: 0, t_on: None, t_live: None, last_t: 0, pruned: 0, rz_tx, rz_rx,
            fill_tb: VecDeque::new(), fee_day: (String::new(), 0), n: Cnt::default(), last_status: None, ctl_changes: 0, ctl_errors: 0 }
    }
}
impl Sch69 {
    #[inline]
    pub fn on(&self) -> bool { self.mode != M3::Off }
    #[inline]
    pub fn is_w(&self, w: u64) -> bool { !self.lw.is_empty() && self.lw.contains_key(&w) }
    pub fn state(&self) -> serde_json::Value { let mut j = self.k.json(); j[K_MODE] = self.mode.s().into(); j }
    fn live_ok(&self) -> bool { self.mode == M3::Live && !self.held && self.budget.is_none() }
    fn win_mut(&mut self, sid: u64) -> Option<&mut Wn> { self.wins.iter_mut().find(|w| w.sid == sid) }
    /// the ledger's loader thread is reading a file
    pub fn led_loading_now(&self) -> bool { self.led_loading }
}
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn pkt_day(ns: u64) -> String { let (mon, day, _, _) = ps56_wf1::pkt_parts(ns / 1_000_000_000); format!("{mon:02}-{day:02}") }
fn kind_of(p: &PsLive, id: u64) -> &'static str {
    if p.sch69_w(id) { "sch" } else if p.rearm_w(id) { "rearm" } else if p.pd7_w(id) { p.pd7_kind(id) } else if p.mh1_w(id) { "mh1" } else if p.bt_w(id) { "bt" } else if p.wf1l_w(id) { "wf1" }
    else if p.mc68_w(id) { "mc1" } else if p.mc3_w(id) { "mc3" } else if p.pf1_w(id) { "pf1" } else if p.wd_win(id).is_some() { "wide" } else { "t2" }
}

impl PsLive {
    #[inline]
    pub(super) fn sch69_w(&self, w: u64) -> bool { self.sch69.is_w(w) }

    pub(super) fn sch69_start(&mut self) {
        { let mut g = SCH_W.write().unwrap_or_else(|e| e.into_inner()); *g = None; SCH_N.store(0, Ordering::Relaxed); }
        self.sch69 = Sch69 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), cap: self.cfg.size_cap, ..Default::default() };
        self.sch69_ctl_check(true);
    }
    fn sch69_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip69").is_none() { r["dip69"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn sch69_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.sch69.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.sch69.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.sch69.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
                self.sch69_apply(got, &path);
            }
        }
    }
    pub(super) fn sch69_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.sch69.first_done;
        self.sch69.first_done = true;
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.sch69.used = true; }
        if !self.sch69.used { return; }
        for (k, e) in c.errs.clone() {
            self.sch69.ctl_errors += 1;
            self.sch69_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip69: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.sch69.state();
        let old = self.sch69.k.clone();
        let mut k = Keys::defaults();
        for (key, v) in &c.vals {
            match v { Kv::Val(j) => apply_val(&mut k, key, j), Kv::Bad => keep_old(&mut k, &old, key), Kv::Absent => {} }
        }
        self.sch69.k = k;
        let x = &mut self.sch69;
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => x.mode };
        let mut held_now = false;
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held || x.budget.is_some() { want = M3::Log; } }
            Kv::Bad => {}
            _ => { x.held = false; x.budget = None; x.budget_what = None; }
        }
        if want == M3::Live && self.cfg.dry { want = M3::Log; self.sch69_out(false, serde_json::json!({"key": K_MODE, "err": "live in a dry run", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip69: \"{K_MODE}\" live REFUSED (a dry run): stays log")); }
        let was_mode = self.sch69.mode;
        self.sch69.mode = want;
        // the feed's clock starts the per-day rates / the landing stop's span at the next slot (sch69_slot)
        if want == M3::Live && was_mode != M3::Live { self.sch69.t_live = None; }
        if held_now {
            self.sch69_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip69: \"{K_MODE}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        if want == M3::Off { self.sch69_off(); } else { self.sch69_ledger_check(true); }
        if was_mode == M3::Live && want != M3::Live { self.sch69_end_live("sch_mode"); }
        let now_s = self.sch69.state();
        if now_s != was {
            self.sch69.ctl_changes += 1;
            let ch: Vec<String> = now_s.as_object().unwrap().iter().filter(|(k, v)| was.get(k.as_str()) != Some(v)).map(|(k, v)| format!("{k} {} -> {v}", was.get(k.as_str()).cloned().unwrap_or_default())).collect();
            let m = self.sch69_meaning();
            self.sch69_out(true, serde_json::json!({"dip69": {"sch": now_s}, "was": {"dip69": {"sch": was}}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip69: {} ({path}) | {m}", ch.join(", ")));
        }
    }
    /// "sch" off: the candidates and the would-windows are dropped (no records); live windows were ended by the mode change
    fn sch69_off(&mut self) {
        let x = &mut self.sch69;
        x.cands.clear(); x.cand_mints.clear(); x.wins.clear(); x.cross = sx::Cross::default(); x.last_a.clear(); x.fake.clear();
    }
    fn sch69_meaning(&self) -> String {
        let x = &self.sch69;
        let k = &x.k;
        match x.mode {
            M3::Off => format!("{NAME} OFF: nothing"),
            m => format!("{NAME} {}{}{}: a ledger wallet's first 3% crossing (any role, rule n >= {} q50 >= {} iqr <= {} never < {}) arms [cross + max(1, q25 - {}), cross + q75 + {}] if at its first slot - 1: bag kept >= {} and >= {}%, {} <= vSOL < 100, bots >= {} (100 slots), buyers >= {} (21 slots), blocklist clear, no other window | {} | ledger {}{}",
                m.s().to_uppercase(), if x.held { " [live HELD]" } else { "" }, x.budget.map(|b| format!(" [{b}: held at log]")).unwrap_or_default(), k.rule.n_min, k.rule.q50_min, k.rule.iqr_max,
                k.rule.never_max, k.rule.pre, k.rule.post, k.keep_bag, k.min_pct, k.min_vsol as f64 / 1e9, k.min_bots, k.min_buyers,
                if m == M3::Live { format!("LIVE: T2-path windows, {} tries/slot, limit {:.2}x, {:.3} SOL, T2's exit; budgets {} fills / {:.3} SOL fees per day / {:.3} SOL loss; stops mean < {} mSOL after {} fills, median tx_behind > {} over {} h",
                    k.k, 1.0 - self.cfg.drop, k.size as f64 / 1e9, k.max_fills, k.fee_cap as f64 / 1e9, k.loss_cap as f64 / 1e9, k.stop_mean, k.stop_after, k.stop_tx, k.stop_hours) } else { "LOG: would-arms, would-windows and their paper, nothing sent".into() },
                k.ledger, if x.led.is_none() { " (not loaded: nothing arms)" } else { "" }),
        }
    }

    // ---- the ledger file (a loader thread; re-read on its path / mtime, a stat every 60 s) ----
    fn sch69_ledger_check(&mut self, force: bool) {
        if !self.sch69.on() || self.sch69.led_loading { return; }
        if !force && self.sch69.led_stat.is_some_and(|t| t.elapsed() < LEDGER_STAT) { return; }
        self.sch69.led_stat = Some(Instant::now());
        let path = self.sch69.k.ledger.clone();
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.sch69.led_at.as_ref().is_some_and(|(p, m)| *p == path && *m == mt) { return; }
        self.sch69.led_at = Some((path.clone(), mt));
        self.sch69.led_loading = true;
        let slot = self.sch69.led_rx.clone();
        let spawned = std::thread::Builder::new().name("sch-ledger".into()).spawn(move || {
            let r = std::fs::read(&path).map_err(|e| format!("{path}: {e}")).and_then(|b| sx::Ledger::from_json(&b).map_err(|e| format!("{path}: {e}")));
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        if spawned.is_err() { self.sch69.led_loading = false; }
    }
    fn sch69_ledger_take(&mut self) {
        if !self.sch69.led_loading { return; }
        let Some(r) = self.sch69.led_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.sch69.led_loading = false;
        let now = arbx::feeds::clock::now_ns();
        match r {
            Ok(l) => {
                let pass = l.rows.values().filter(|r| self.sch69.k.rule.pass(r)).count();
                let m = &l.meta;
                let info = serde_json::json!({"ok": true, "path": self.sch69.k.ledger, "wallets": l.len(), "pass_rule": pass, "built": m["built"], "days": m["days"].as_array().map(|d| d.len()),
                    "first_day": m["days"][0], "last_day": m["days"].as_array().and_then(|d| d.last().cloned()), "rule": m["rule"], "rows_sha256": m["rows_sha256"]});
                self.line(format!("  {NAME} LEDGER loaded: {} wallets ({} pass the rule in force), built {}, {} days ({})", l.len(), pass, m["built"].as_str().unwrap_or("?"),
                    info["days"], self.sch69.k.ledger));
                self.sch69.led = Some(Arc::new(l));
                let mut r = info.clone(); r["ev"] = "sch_ledger".into(); r["t"] = now.into();
                self.rec(r);
                self.sch69.led_info = Some(info);
            }
            Err(e) => {
                self.rec(serde_json::json!({"ev": "sch_ledger", "ok": false, "err": e, "in_use": self.sch69.led.is_some(), "t": now}));
                self.line(format!("  {NAME} LEDGER NOT loaded ({e}): {}", if self.sch69.led.is_some() { "the old one stays" } else { "SCH waits (nothing arms without a ledger)" }));
            }
        }
    }

    // ---- the executed feed ----
    /// THE CLOCK (on_exec, before the tx's creates and trades): the executed feed reached `slot`: the candidates due (a <= slot) are
    /// judged at the end of slot a - 1; the would-windows' QUIET / last slot; the finished would-windows' end records
    pub(super) fn sch69_slot(&mut self, slot: u64, t_rx: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        if slot <= self.sch69.clock { return; }
        self.sch69.clock = slot;
        self.sch69.last_t = self.sch69.last_t.max(t_rx);
        if self.sch69.t_on.is_none() { self.sch69.t_on = Some(t_rx); }
        if self.sch69.mode == M3::Live && self.sch69.t_live.is_none() { self.sch69.t_live = Some(t_rx); }
        // the would-windows: QUIET (decided once, at the first slot >= arm + N), their last slot passed, their token gone
        let mut quiet: Vec<(u64, Option<u64>, u32)> = Vec::new();
        for w in self.sch69.wins.iter_mut().filter(|w| !w.done && w.end.is_none()) {
            if w.qdec.is_none() && slot >= w.arm_slot + sx::QUIET_N {
                let stop = w.others < sx::QUIET_M;
                w.qdec = Some(stop);
                if stop { w.end = Some((slot, "quiet", true)); quiet.push((w.sid, w.live, w.others)); continue; }
            }
            if slot > w.c.e { w.end = Some((w.c.e, "expired", true)); }
        }
        let gone: Vec<u64> = self.sch69.wins.iter().filter(|w| !w.done && w.end.is_none() && !self.det.followed(&w.c.mint)).map(|w| w.sid).collect();
        for sid in gone { if let Some(w) = self.sch69.win_mut(sid) { w.end = Some((slot, "gone", false)); } }
        for (sid, live, others) in quiet {
            if let Some(id) = live.filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())) {
                self.line(format!("  SCH QUIET STOP w{id} (s{sid}): {others} other trade(s) since the arm by slot +{} (needs {} by +{}): no more attempts", sx::QUIET_N, sx::QUIET_M, sx::QUIET_N));
                self.disarm(id, "quiet");
            }
        }
        // the candidates due, in crossing order
        if self.sch69.cands.iter().any(|c| c.a <= slot) {
            let (due, keep): (Vec<Cand>, Vec<Cand>) = std::mem::take(&mut self.sch69.cands).into_iter().partition(|c| c.a <= slot);
            self.sch69.cands = keep;
            for c in due {
                if let Some(n) = self.sch69.cand_mints.get_mut(&c.mint) { *n = n.saturating_sub(1); if *n == 0 { self.sch69.cand_mints.remove(&c.mint); } }
                self.sch69_judge(c, slot, t_rx, launch_of, reactive_open);
            }
        }
        self.sch69_finish_windows(slot);
        // the crossing book: tokens the detector left (every ~1500 slots)
        if slot >= self.sch69.pruned + 1500 {
            self.sch69.pruned = slot;
            let det = &self.det;
            self.sch69.cross.retain(|m, _| det.followed(m));
            let cm = &self.sch69.cand_mints;
            let wins = &self.sch69.wins;
            self.sch69.last_a.retain(|m, a| *a + 3000 > slot || cm.contains_key(m) || wins.iter().any(|w| w.c.mint == *m));
            let det = &self.det;
            self.sch69.fake.retain(|m, _| det.followed(m));
        }
    }

    /// ONE TRADE (on_exec, after the detector took it and T2 / RA decided on it)
    pub(super) fn sch69_trade(&mut self, t: &pl::Trade) {
        let mint = t.mint;
        if t.user == self.user { return; }
        // the study's "fake" token (its prep drops it: a buy > 20 SOL while the curve was under 35 vSOL): out of SCH from here
        if t.buy && t.sol > sx::FAKE_SOL && t.vsol.saturating_sub(t.sol) < sx::FAKE_VSOL && !self.sch69.fake.contains_key(&mint) { self.sch69_fake(t); return; }
        if !self.sch69.fake.is_empty() && self.sch69.fake.contains_key(&mint) { return; }
        // a first crossing of 3% (every wallet: the study's book); a ledger wallet passing the rule -> a candidate (taken in after this
        // trade went to the other candidates / windows of the token: the crossing buy is not its own later trade)
        let mut new_cand: Option<Cand> = None;
        if t.buy && self.det.followed(&mint) {
            let after = self.det.bal(&mint, &t.user);
            let before = after - t.tok as i64;
            if self.sch69.cross.buy(&mint, &t.user, before, after, t.s) {
                self.sch69.n.crossings += 1;
                let row = self.sch69.led.as_ref().and_then(|l| l.get(&t.user).copied());
                if let Some(r) = row.filter(|r| self.sch69.k.rule.pass(r)) {
                    self.sch69.n.ledger += 1;
                    match self.sch69.k.rule.window(t.s, &r) {
                        Some((a, e)) => {
                            let role = self.det.role_of(&mint, &t.user).unwrap_or(0);
                            new_cand = Some(Cand { mint, w: t.user, role, cs: t.s, ci: t.i, cj: t.j, sig: t.sig, t: t.t_rx, cbal: after, row: r, a, e, cur: (t.vsol, t.vtok, t.fr(), t.pos()),
                                bal: after, sell1: None, d50: None });
                        }
                        None => { *self.sch69.n.skips.entry("sch_empty_window").or_default() += 1; }
                    }
                }
            }
        }
        if self.sch69.cand_mints.contains_key(&mint) {
            for c in self.sch69.cands.iter_mut().filter(|c| c.mint == mint) {
                c.cur = (t.vsol, t.vtok, t.fr(), t.pos());
                if t.user == c.w { c.w_trade(t); }
            }
        }
        if let Some(c) = new_cand {
            self.sch69.n.cands += 1;
            *self.sch69.cand_mints.entry(mint).or_default() += 1;
            self.sch69.cands.push(c);
        }
        if self.sch69.wins.iter().all(|w| w.done || w.c.mint != mint) { return; }
        // the would-windows of the token: W's trades, the others' count, W's first sell after the arm (the end), the paper; a T2 / RA
        // (/ wide) window armed on the token meanwhile ends a would-window "superseded" (live: take_over disarmed the window already);
        // another kind is only noted ("overlap": live, the SCH window would have held the token)
        let other_kind = self.armed.get(&mint).copied().filter(|id| !self.sch69_w(*id)).map(|id| kind_of(self, id));
        let wins_t2ra = other_kind.is_some_and(|k| matches!(k, "t2" | "rearm" | "wide" | "qf2"));
        let mut stops: Vec<u64> = Vec::new();
        let mut cx_fill: Vec<u64> = Vec::new();
        for w in self.sch69.wins.iter_mut().filter(|w| !w.done && w.c.mint == mint) {
            if t.user == w.c.w {
                w.c.w_trade(t);
                if !t.buy && w.wsell.is_none() {
                    w.wsell = w.c.sell1.filter(|s| s.s == t.s && s.i == t.i).or(Some(WSell { s: t.s, i: t.i, tok: t.tok, pct_bag: 0.0, sol: t.sol, ds: t.s.saturating_sub(w.c.cs) }));
                    if w.end.is_none() { w.end = Some((t.s, "w_sold", true)); if let Some(id) = w.live { stops.push(id); } }
                }
            }
            if w.end.is_none_or(|e| e.2 && t.s <= e.0) { w.others += 1; }
            let open = w.open_for(t);
            if w.paper.trade(t, open) { cx_fill.push(w.sid); }
            if other_kind.is_some() && w.overlap.is_none() { w.overlap = other_kind; }
            if wins_t2ra && w.end.is_none() { w.end = Some((t.s, "superseded", false)); }
        }
        for sid in cx_fill { self.sch69_cx_fill(sid); }
        // live: the window stops trying 30 ms after W's sell (as T2's whale sell); tick disarms it then ("w_sold")
        for id in stops {
            if let Some(w) = self.wins.get_mut(&id) { if w.stop_at.is_none() { w.stop_at = Some(Instant::now() + Duration::from_millis(WHALE_SELL_MS)); } }
            let stop_ns = arbx::fast::mono_ns() + WHALE_SELL_MS * 1_000_000;
            if let Some(s) = self.sh.wins.lock().unwrap().iter_mut().find(|s| s.id == id) { s.stop_ns = s.stop_ns.min(stop_ns); }
        }
    }

    /// a fake token: its candidates end ("sch_fake" skips), its would-windows end "fake" (a live one is disarmed)
    fn sch69_fake(&mut self, t: &pl::Trade) {
        let mint = t.mint;
        self.sch69.fake.insert(mint, t.s);
        if self.sch69.cand_mints.remove(&mint).is_some() {
            let (gone, keep): (Vec<Cand>, Vec<Cand>) = std::mem::take(&mut self.sch69.cands).into_iter().partition(|c| c.mint == mint);
            self.sch69.cands = keep;
            for c in gone {
                *self.sch69.n.skips.entry("sch_fake").or_default() += 1;
                self.rec(serde_json::json!({"ev": "presend_sch_skip", "name": NAME, "mint": b58(&c.mint), "wallet": b58(&c.w), "role": c.role_s(), "why": "sch_fake",
                    "cross": {"slot": c.cs, "idx": c.ci, "j": c.cj, "bag_pct": r4(c.cbal as f64 / pl::SUPPLY * 100.0), "sig": bs58::encode(c.sig).into_string()},
                    "ledger": c.row.json(), "a": c.a, "e": c.e, "check_slot": t.s, "fake": {"slot": t.s, "idx": t.i, "sol": t.sol as f64 / 1e9, "vsol_pre": t.vsol.saturating_sub(t.sol) as f64 / 1e9}, "t": t.t_rx}));
            }
        }
        let mut live: Vec<u64> = Vec::new();
        for w in self.sch69.wins.iter_mut().filter(|w| !w.done && w.c.mint == mint && w.end.is_none()) { w.end = Some((t.s, "fake", false)); if let Some(id) = w.live { live.push(id); } }
        for id in live { if self.wins.get(&id).is_some_and(|w| w.disarmed.is_none()) { self.disarm(id, "sch_fake"); } }
    }

    /// THE GATES of a candidate at the end of slot a - 1 -> a skip record, or a would-arm (+ a live window when live)
    fn sch69_judge(&mut self, c: Cand, slot: u64, t_rx: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) {
        let k = self.sch69.k.clone();
        let mint = c.mint;
        let a1 = c.a.saturating_sub(1);
        let followed = self.det.followed(&mint);
        let bal = self.det.bal(&mint, &c.w);
        // one raw unit of slack: a bag sold down to exactly half is kept (the study's float32 balances decide such halves either way)
        let bag_ok = bal as f64 + 1.0 >= k.keep_bag * c.cbal as f64 && bal as f64 + 1.0 >= k.min_pct * sx::PCT_RAW;
        let vsol = c.cur.0;
        let curve_ok = vsol >= k.min_vsol && vsol < pl::UNTRADE_V;
        let bots = self.bd.as_ref().filter(|b| b.set.is_some() && matches!(b.gate, psbd::Gate::List { .. })).map(|b| b.book.depth(&mint, a1, sx::BOTS_SLOTS));
        let buyers = self.det.buyers_between(&mint, c.a.saturating_sub(sx::BUYERS_SPAN), a1, &self.user).unwrap_or(0);
        let blh = if self.bl.is_some() { self.bl_hit(&mint, &c.w, "wallet", Some(bal)) } else { None };
        let gates = serde_json::json!({"bag_pct": r4(bal as f64 / pl::SUPPLY * 100.0), "bag_kept": r4(bal as f64 / (c.cbal.max(1) as f64)), "vsol": r6(vsol as f64 / 1e9), "bots": bots,
            "buyers": buyers, "blocklist": blh.as_ref().map(|h| serde_json::json!({"wallet": b58(&h.0), "role": h.1, "pct": h.2, "why": h.3}))});
        let why: Option<&'static str> = if !followed { Some("sch_gone") }
            else if !bag_ok { Some("sch_bag") }
            else if !curve_ok { Some("sch_curve") }
            else if k.min_bots > 0 && bots.is_none() { Some("sch_bots_unavailable") }
            else if bots.is_some_and(|b| b < k.min_bots) { Some("sch_bots") }
            else if buyers < k.min_buyers { Some("sch_buyers") }
            else if blh.is_some() { Some("sch_blocklist") }
            else if self.sch69.last_a.get(&mint).is_some_and(|la| c.a <= la + sx::DEDUPE_SLOTS) { Some("sch_dedupe") }
            else { None };
        let base = |why: &str, c: &Cand| serde_json::json!({"name": NAME, "mint": b58(&c.mint), "wallet": b58(&c.w), "role": c.role_s(), "why": why,
            "cross": {"slot": c.cs, "idx": c.ci, "j": c.cj, "bag_pct": r4(c.cbal as f64 / pl::SUPPLY * 100.0), "sig": bs58::encode(c.sig).into_string()},
            "ledger": c.row.json(), "a": c.a, "e": c.e, "check_slot": slot});
        if let Some(y) = why {
            *self.sch69.n.skips.entry(y).or_default() += 1;
            let mut r = base(y, &c); r["ev"] = "presend_sch_skip".into(); r["gates"] = gates; r["t"] = t_rx.into();
            self.rec(r);
            return;
        }
        self.sch69.last_a.insert(mint, c.a);
        // precedence: one window per token; T2 / RA (any other window) win
        if let Some(id) = self.armed.get(&mint).copied() {
            let kd = kind_of(self, id);
            *self.sch69.n.skips.entry("sch_blocked_armed").or_default() += 1;
            *self.sch69.n.blocked.entry(kd).or_default() += 1;
            let mut r = base("sch_blocked_armed", &c); r["ev"] = "presend_sch_skip".into(); r["gates"] = gates; r["armed"] = serde_json::json!({"w": id, "kind": kd}); r["t"] = t_rx.into();
            self.rec(r);
            return;
        }
        // a would-arm
        self.sch69.n.would += 1;
        *self.sch69.n.would_role.entry(c.role_s()).or_default() += 1;
        self.sch69.sid += 1;
        let sid = self.sch69.sid;
        let t2g = self.sch69_t2_gates(&c, slot, t_rx);
        let (vs, vt) = (c.cur.0, c.cur.1);
        let arm_p = vs as f64 / (vt.max(1) as f64);
        let arm_a = arbx::dip_model::arrival(slot, 0);
        let c_exit = if self.cfg.exit_ms > 0 { (self.cfg.exit_ms as f64 / pl::SMS).ceil().max(1.0) as u64 } else { self.cfg.exit_slots.max(1) };
        let paper = sx::Paper::new(arm_a, arm_p, self.cfg.drop, [k.size as f64 / 1e9, self.size_t2_47() as f64 / 1e9], self.cfg.tp, self.cfg.sl, c_exit.min(self.cfg.exit_slots.max(1)));
        // CROWDEXIT's set at the arm (the true-balance book's 0.5..3% holders, W and ours out; None without the book)
        let cx = self.d43.book.as_ref().map(|b| arbx::crowdexit::select(&b.top_holders(&mint, arbx::crowdexit::SCAN), &[self.user], Some(&c.w), &self.cx68.p));
        // live: a real window on the T2 path (or why not)
        let (live, not_armed) = if self.sch69.live_ok() { self.sch69_arm_live(&c, sid, launch_of, reactive_open) } else { (None, None) };
        let mut r = base("would_arm", &c);
        r["ev"] = "presend_sch_would_arm".into(); r["mode"] = self.sch69.mode.s().into(); r["sid"] = sid.into(); r["arm_slot"] = slot.into(); r["gates"] = gates.clone();
        r["t2_gates"] = t2g.clone(); r["w"] = live.into(); r["not_armed"] = not_armed.into(); r["lim0"] = (arm_p * (1.0 - self.cfg.drop)).into(); r["t"] = t_rx.into();
        r.as_object_mut().map(|o| o.remove("why"));
        self.rec(r);
        if live.is_none() {
            self.line(format!("  SCH {} s{sid} {} | {} {} crossed {:.1}% at slot {} | clock n{} {:.0}/{:.0}/{:.0} -> slots {}..{} | vSOL {:.1} bots {} buyers {} bag kept {:.0}%{}",
                if self.sch69.mode == M3::Live { "WOULD ARM (live not armed)" } else { "WOULD ARM" }, b58(&mint), c.role_s(), &b58(&c.w)[..8], c.cbal as f64 / pl::SUPPLY * 100.0, c.cs,
                c.row.n, c.row.q25, c.row.q50, c.row.q75, c.a, c.e, vs as f64 / 1e9, bots.map_or("-".into(), |b| b.to_string()), buyers, bal as f64 / c.cbal.max(1) as f64 * 100.0,
                not_armed.map(|w| format!(" | live: {w}")).unwrap_or_default()));
        }
        self.sch69.wins.push(Wn { sid, live, c, arm_slot: slot, arm_t: t_rx, arm_p, gates, t2g, others: 0, qdec: None, end: None, wsell: None, paper, overlap: None, cx, cx_fill: None,
            live_end: None, live_fill: None, done: false });
    }

    /// the verdicts T2's other arm-time gates would give this window now (records only: SCH applies none of them)
    fn sch69_t2_gates(&self, c: &Cand, slot: u64, t_rx: u64) -> serde_json::Value {
        let age = slot.saturating_sub(self.det.create_slot(&c.mint).unwrap_or(slot));
        let lw = self.cfg.lone_whale_slots;
        let nb = if lw > 0 { self.det.buyers_since(&c.mint, slot.saturating_sub(lw), &self.user) } else { None };
        let (crw, _) = if self.cfg.cr_on() { cr_gate(&self.sh, &self.cfg, self.det.creator_bal(&c.mint).map(|x| x.0), t_rx) } else { (None, None) };
        let wh = pswh::wh_gate(&self.sh, &self.cfg, &c.w, false).map(|g| g.0);
        let hl = self.hl_gate(&c.mint, &c.w).map(|h| b58(&h.0));
        let ml = self.ml_view43(&c.mint).map(|v| v.2);
        let (fresh, fresh_n) = f3_fresh(&self.det, &c.mint, &self.user, &c.w, slot);
        let fthr = self.f47.cur.and_then(|v| v.fresh).map(|f| f.0).filter(|x| *x > 0.0);
        serde_json::json!({"young_age": age < self.cfg.min_age_slots, "age": age, "lone_whale": nb.map(|n| n <= 1), "buyers_lw": nb, "cr": crw, "wh_loss": wh, "holder_loss": hl,
            "mint_ledger": ml, "fresh": r4(fresh), "fresh_n": fresh_n, "fresh_skip": fthr.map(|t| fresh >= t), "breaker": breaker_paused(&self.sh), "reactive_or_position": self.pos.contains_key(&c.mint)})
    }

    /// CROWDEXIT's verdict at the would-fill (the set at the arm, the true-balance book now)
    fn sch69_cx_fill(&mut self, sid: u64) {
        let Some(b) = self.d43.book.as_ref() else { return };
        let Some(w) = self.sch69.wins.iter().find(|w| w.sid == sid) else { return };
        let Some(set) = w.cx.as_ref() else { return };
        let mint = w.c.mint;
        let now = |x: &Pk| b.true_balance(&mint, x).unwrap_or(0);
        let (n, below, ab) = arbx::crowdexit::verdict(set, now, &self.cx68.p);
        let j = serde_json::json!({"n": n, "below": below, "would_abort": ab, "k": self.cx68.p.k});
        if let Some(w) = self.sch69.win_mut(sid) { w.cx_fill = Some(j); }
    }

    /// LIVE: a would-arm -> a real window on the T2 path (None + why: not armed)
    fn sch69_arm_live(&mut self, c: &Cand, sid: u64, launch_of: &dyn Fn(&Pk) -> Option<Launch>, reactive_open: &dyn Fn(&Pk) -> bool) -> (Option<u64>, Option<&'static str>) {
        let mint = c.mint;
        let launch = launch_of(&mint).or_else(|| self.launches.get(&mint).cloned());
        let why = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
            else if breaker_paused(&self.sh) { Some("breaker") }
            else if self.paused47_peek() { Some("pause_window") }
            else if self.pos.contains_key(&mint) || self.free_at.get(&mint).is_some_and(|f| Instant::now() < *f) { Some("blocked_position") }
            else if self.atas.contains_key(&mint) { Some("blocked_ata_open") }
            else if reactive_open(&mint) { Some("reactive_position") }
            else { psrearm::launch_refusal(launch.as_ref(), self.allow_holder) };
        if let Some(y) = why { *self.sch69.n.not_armed.entry(y).or_default() += 1; return (None, Some(y)); }
        let launch = launch.expect("checked");
        let k = self.sch69.k.clone();
        self.wid += 1;
        let id = self.wid;
        let (vsol, vtok, fr, pos) = c.cur;
        let st_ns = arbx::fast::mono_ns();
        let slot_ns = arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000;
        self.launches.insert(mint, launch.clone());
        let sw = SWin { id, mint, launch, st_ns, stop_ns: u64::MAX, en_slot: c.e, vsol, vtok, fr, pos, pace: pl::Pace::with_front(st_ns, k.k, slot_ns, None), n: 0, done: false,
            spend: k.size, rearm: false, ob6: 0.0, grd: grd_set(&self.det, self.cfg.ann, &mint, &self.user, c.cs), fpg: None, fab: None, blk: self.bl_send_hit(&mint), bd: self.bd_snap(&mint),
            g43: Default::default(), p46: None, rfl: Default::default(), rg: Default::default(), pd7: None, mh1: None, bt: None, wf1: None };
        w_put(id);
        self.sch69.lw.insert(id, sid);
        self.sh.wins.lock().unwrap().push(sw);
        self.armed.insert(mint, id);
        self.f47_arm(id);
        // the token's tape from here (tx_behind of a fill, the landing records)
        self.tapes.entry(mint).or_insert_with(|| (VecDeque::new(), 0));
        self.wins.insert(id, Win { id, mint, whale: c.w, trig_slot: c.cs, en_slot: c.e, armed_at: Instant::now(), stop_at: None, sent: 0, resolved: 0, unseen: 0, last_deadline: 0,
            disarmed: None, filled: false, checked: false, quiet: 0, qj: None, qkey: None, q_others: None, dl: None, excl: Vec::new() });
        self.sch69.n.live_arms += 1;
        let lim0 = vsol as f64 / vtok.max(1) as f64 * (1.0 - self.cfg.drop);
        self.rec(serde_json::json!({"ev": "presend_live_arm", "kind": "sch", "w": id, "mint": b58(&mint), "en_slot": c.e, "k": k.k, "spend": k.size, "drop": self.cfg.drop, "lim0": lim0,
            "dry": self.cfg.dry, "sch": {"sid": sid, "wallet": b58(&c.w), "role": c.role_s(), "cross_slot": c.cs, "a": c.a, "e": c.e, "ledger": c.row.json()},
            "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  SCH ARM w{id} (s{sid}) {} | {} {} crossed {:.1}% at slot {} | clock n{} {:.0}/{:.0}/{:.0} | slots {}..{} | {} attempts/slot, limit {:.2}x, {:.3} SOL",
            b58(&mint), c.role_s(), &b58(&c.w)[..8], c.cbal as f64 / pl::SUPPLY * 100.0, c.cs, c.row.n, c.row.q25, c.row.q50, c.row.q75, c.a, c.e, k.k, 1.0 - self.cfg.drop, k.size as f64 / 1e9));
        (Some(id), None)
    }

    /// would-windows past their end and e whose paper is final -> presend_sch_window_end
    fn sch69_finish_windows(&mut self, slot: u64) {
        let h = slot as f64 * pl::SMS;
        let k_tries = self.sch69.k.k;
        let mode = self.sch69.mode;
        let mut out: Vec<serde_json::Value> = Vec::new();
        for w in self.sch69.wins.iter_mut().filter(|w| !w.done) {
            let Some((es, why, incl)) = w.end else { continue };
            if slot <= w.c.e.max(es) + 1 { continue; }
            // a would-fill: its paths final (forced 8 slots after the timer: every trade then is known)
            let mut settled = w.paper.settle(h);
            if !settled && w.paper.fill.as_ref().is_some_and(|f| slot > f.s + w.paper.c + 8) { w.paper.settle(f64::MAX); settled = true; }
            if !settled { continue; }
            w.done = true;
            let fill = w.paper.fill.clone();
            let last_active = if incl { es.min(w.c.e) } else { es.saturating_sub(1).min(w.c.e) };
            let slots = fill.as_ref().map_or(last_active, |f| f.s).saturating_sub(w.arm_slot) + 1;
            let mut pj = [serde_json::Value::Null, serde_json::Value::Null];
            let mut nets = [0.0f64; 2];
            let mut ok = [false; 2];
            for z in 0..2 {
                let g = if fill.is_some() { w.paper.gross(z) } else { None };
                let (net, bill) = sx::paper_net(g, k_tries, slots);
                let e = w.paper.exits[z].clone();
                nets[z] = net;
                ok[z] = fill.is_none() || g.is_some();
                pj[z] = serde_json::json!({"size": w.paper.sizes[z], "gross": if fill.is_none() { Some(0.0) } else { g.map(r6) }, "net": ok[z].then(|| r6(net)), "bill": r6(bill), "slots": slots,
                    "tries": k_tries * slots, "exit_slot": e.as_ref().map(|e| e.so), "hold": e.as_ref().map(|e| e.dd), "why": e.as_ref().map(|e| e.why), "pmin": e.as_ref().map(|e| r4(e.pmin)),
                    "untradeable": w.paper.untradeable});
            }
            let d50_in = w.c.d50.is_some_and(|d| d.s >= w.c.a && d.s <= w.c.e);
            let wsell_in = w.wsell.is_some_and(|d| d.s <= w.c.e);
            out.push(serde_json::json!({"ev": "presend_sch_window_end", "name": NAME, "mode": mode.s(), "sid": w.sid, "w": w.live, "mint": b58(&w.c.mint), "wallet": b58(&w.c.w), "role": w.c.role_s(),
                "cross_slot": w.c.cs, "a": w.c.a, "e": w.c.e, "arm_slot": w.arm_slot, "ledger": w.c.row.json(), "end": {"why": why, "slot": es}, "live_end": w.live_end,
                "others": w.others, "quiet_stop": w.qdec == Some(true),
                "w_sell": w.wsell.map(|s| s.json(w.c.a, w.c.e)), "w_sold_in_window": wsell_in,
                "w_d50": w.c.d50.map(|s| s.json(w.c.a, w.c.e)), "w_d50_in_window": d50_in, "w_first_sell": w.c.sell1.map(|s| s.json(w.c.a, w.c.e)),
                "would_fill": fill.as_ref().map(|f| f.json(&w.c.w)), "paper": pj[0], "paper_t2": pj[1], "overlap": w.overlap, "t2_gates": w.t2g, "gates": w.gates,
                "crowdexit": w.cx_fill.clone().or_else(|| w.cx.as_ref().map(|s| serde_json::json!({"n": s.len(), "at": "arm"}))), "live_fill": w.live_fill,
                "t": arbx::feeds::clock::now_ns()}));
            let n = &mut self.sch69.n;
            n.done += 1; *n.ends.entry(why).or_default() += 1;
            if d50_in { n.d50_in += 1; }
            if wsell_in { n.wsell_in += 1; }
            let d = n.paper_days.entry(pkt_day(w.arm_t)).or_default();
            d.0 += 1;
            if fill.is_some() { n.fills += 1; d.1 += 1; }
            for z in 0..2 { if ok[z] { n.paper_net[z] += nets[z]; n.paper_n[z] += fill.is_some() as u64; } }
            d.2 += if ok[0] { nets[0] } else { 0.0 };
            d.3 += if ok[1] { nets[1] } else { 0.0 };
        }
        for r in out { self.rec(r); }
        self.sch69.wins.retain(|w| !w.done);
    }

    // ---- the T2 machinery's callbacks for a live SCH window ----
    /// T2 / RA arm on `mint`: its live SCH window ends "superseded" (one window per token; T2 / RA win)
    pub(super) fn sch69_take_over(&mut self, mint: &Pk) {
        if self.sch69.lw.is_empty() { return; }
        if let Some(&id) = self.armed.get(mint) { if self.sch69_w(id) { self.sch69.n.superseded += 1; self.disarm(id, "superseded"); } }
    }
    /// every live SCH window ends (mode left live / a budget)
    fn sch69_end_live(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.sch69.lw.keys().copied().filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).collect();
        for id in ids { self.disarm(id, why); }
    }
    /// disarm(): a live SCH window's end -> its record's "sch" part (None: not an SCH window)
    pub(super) fn sch69_end(&mut self, id: u64, why: &'static str) -> Option<serde_json::Value> {
        let sid = *self.sch69.lw.get(&id)?;
        w_del(id);
        let clock = self.sch69.clock;
        let ws = self.sch69.win_mut(sid);
        let mut j = serde_json::json!({"sid": sid});
        if let Some(w) = ws {
            w.live_end = Some(why);
            if w.end.is_none() { w.end = Some((clock.max(w.arm_slot), match why { "superseded" => "superseded", "whale_sold" | "w_sold" => "w_sold", "quiet" => "quiet", "expired" => "expired", _ => "live_end" }, why != "superseded")); }
            j = serde_json::json!({"sid": sid, "wallet": b58(&w.c.w), "cross_slot": w.c.cs, "a": w.c.a, "e": w.c.e, "others": w.others});
        }
        Some(j)
    }
    /// an SCH window's 30 ms stop reason (W sold)
    pub(super) fn sch69_stop_why(&self, id: u64) -> Option<&'static str> { self.sch69_w(id).then_some("w_sold") }
    pub(super) fn sch69_spend(&self, w: u64) -> Option<u64> { self.sch69_w(w).then_some(self.sch69.k.size) }
    pub(super) fn sch69_att(&mut self, a: &Att) { if self.sch69_w(a.w) { self.sch69.n.tries += 1; } }
    pub(super) fn sch69_land(&mut self, r: &mut serde_json::Value, l: &Land) {
        if !self.sch69_w(l.att.w) { return; }
        r["kind"] = "sch".into();
        self.sch69.n.lands += 1;
        if l.res != "ok" && l.res != "unseen" { self.sch69.n.failed += 1; }
    }
    /// a failed SCH try's fee: SCH's own fee budget (the run's accounting is unchanged: it counts there too)
    pub(super) fn sch69_failed(&mut self, w: u64, fee: u64, t: u64) {
        if !self.sch69_w(w) { return; }
        self.sch69.n.fee_failed += fee;
        let d = pkt_day(t);
        if self.sch69.fee_day.0 != d { self.sch69.fee_day = (d, 0); }
        self.sch69.fee_day.1 += fee;
        self.sch69_budget();
    }
    /// a live SCH fill: its record part (where it stands behind the crossing trade)
    pub(super) fn sch69_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64) -> Option<serde_json::Value> {
        let sid = *self.sch69.lw.get(&att.w)?;
        let (tb, trig) = match self.tapes.get(&t.mint) {
            Some((tp, _)) => { let v: Vec<&pl::Trade> = tp.iter().collect(); pssend63::tx_behind(&v, (t.s, t.i), att.sign_pos, att.lim, None) }
            None => (None, None),
        };
        self.sch69.n.live_fills += 1;
        self.sch69.fill_tb.push_back((t.t_rx, tb));
        while self.sch69.fill_tb.len() > 4096 { self.sch69.fill_tb.pop_front(); }
        let w = self.sch69.wins.iter().find(|w| w.sid == sid);
        let j = serde_json::json!({"name": NAME, "sid": sid, "wallet": w.map(|w| b58(&w.c.w)), "cross_slot": w.map(|w| w.c.cs), "a": w.map(|w| w.c.a), "e": w.map(|w| w.c.e),
            "slots_into_window": w.map(|w| t.s.saturating_sub(w.c.a)), "tx_behind": tb, "trig": trig.map(|(s, i, src)| serde_json::json!({"slot": s, "idx": i, "src": src})),
            "w_sold_before": w.map(|w| w.wsell.is_some_and(|s| (s.s, s.i) < (t.s, t.i))), "lim": att.lim, "fee": fee, "tip": att.tip, "path": att.path, "spend": self.sch69.k.size});
        if let Some(w) = self.sch69.win_mut(sid) { w.live_fill = Some(serde_json::json!({"slot": t.s, "idx": t.i, "tx_behind": tb, "tokens": t.tok, "sol_in": t.sol})); }
        Some(j)
    }
    pub(super) fn sch69_fill_done(&mut self) { self.sch69_budget(); }
    pub(super) fn sch69_exit_note(&mut self, w: u64, why: &'static str) { if self.sch69_w(w) { *self.sch69.n.exits.entry(why).or_default() += 1; } }
    pub(super) fn sch69_close(&mut self, w: u64, sold: bool) { if self.sch69_w(w) { self.sch69.n.closed += 1; if !sold { self.sch69.n.unsold += 1; } } }
    pub(super) fn sch69_rz(&self, w: u64) -> Option<crossbeam_channel::Sender<(u64, i64)>> { self.sch69_w(w).then(|| self.sch69.rz_tx.clone()) }
    pub(super) fn sch69_tag(&self, w: u64) -> Option<(&'static str, &'static str, serde_json::Value)> {
        let sid = *self.sch69.lw.get(&w)?;
        Some(("sch", "sch", serde_json::json!({"sid": sid, "spend": self.sch69.k.size})))
    }

    /// THE BUDGETS and the STAGE-1 STOPS (live only) -> back to LOG, held
    fn sch69_budget(&mut self) {
        if self.sch69.mode != M3::Live { return; }
        let (n, k) = (&self.sch69.n, &self.sch69.k);
        let fills = n.live_fills;
        let mean = if fills > 0 { (n.realized - n.fee_failed as i64) as f64 / fills as f64 / 1e6 } else { 0.0 };
        let hit: Option<(&'static str, String, bool)> = if fills >= k.max_fills { Some(("sch_max_fills", format!("{fills} fills >= {}", k.max_fills), false)) }
            else if self.sch69.fee_day.1 >= k.fee_cap { Some(("sch_fee_cap", format!("failed-try fees today ({}) {:.4} >= {:.4} SOL", self.sch69.fee_day.0, self.sch69.fee_day.1 as f64 / 1e9, k.fee_cap as f64 / 1e9), false)) }
            else if -n.realized >= k.loss_cap as i64 { Some(("sch_loss_cap", format!("realized {:+.4} SOL <= -{:.4}", n.realized as f64 / 1e9, k.loss_cap as f64 / 1e9), false)) }
            else if fills >= k.stop_after && n.rz_n >= k.stop_after && mean < k.stop_mean { Some(("sch_stop_mean", format!("(realized - failed-try fees) / fill {mean:+.2} mSOL < {} after {fills} fills", k.stop_mean), true)) }
            else { self.sch69_tx_stop().map(|w| ("sch_stop_landing", w, true)) };
        let Some((why, what, stage)) = hit else { return };
        self.sch69.budget = Some(why);
        self.sch69.budget_what = Some(what.clone());
        self.sch69.mode = M3::Log;
        let t = arbx::feeds::clock::now_ns();
        self.rec(serde_json::json!({"ev": "sch_budget", "name": NAME, "why": why, "what": what, "stage1_stop": stage, "fills": fills, "t": t}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip69": {"sch": {"sch": "log"}}, "was": {"dip69": {"sch": {"sch": "live"}}}, "budget": why, "t": t}));
        if stage { self.line(format!("  SCH STAGE-1 STOP ({why}: {what}): back to LOG (open positions still exit); write \"sch\": \"log\", then \"live\" to resume")); }
        else { self.line(format!("  SCH BUDGET REACHED ({why}: {what}): back to LOG (open positions still exit); write \"sch\": \"log\", then \"live\" to resume")); }
        self.alert(arbx::alerts::Level::Warning, "dip_sch_budget", why, "⏸️", if stage { "SCH back to LOG: a stage-1 stop" } else { "SCH back to LOG: a budget was reached" },
            arbx::alerts::format::Body::new().kv("why", why.to_string()).kv("what", what));
        self.sch69_end_live(if stage { "sch_stop" } else { "sch_budget" });
    }
    /// the landing stop: live for >= stop_hours, >= 5 fills in the last stop_hours, their median tx_behind > stop_tx (None = a later slot)
    fn sch69_tx_stop(&self) -> Option<String> {
        let k = &self.sch69.k;
        let span = (k.stop_hours * 3.6e12) as u64;
        let now = self.sch69.last_t;
        let live_since = self.sch69.t_live?;
        if now < live_since + span { return None; }
        let mut v: Vec<u64> = self.sch69.fill_tb.iter().filter(|x| x.0 + span >= now).map(|x| x.1.unwrap_or(u64::MAX)).collect();
        if v.len() < STOP_TX_MIN_FILLS { return None; }
        v.sort_unstable();
        let med = v[v.len() / 2];
        (med > k.stop_tx).then(|| format!("median tx_behind of the last {} fills ({:.1} h) {} > {}", v.len(), k.stop_hours, if med == u64::MAX { "later slot".to_string() } else { med.to_string() }, k.stop_tx))
    }

    /// the clock (tick): the control file, the ledger, the realized results, the budgets, the status
    pub(super) fn sch69_tick(&mut self) {
        self.sch69_ctl_check(false);
        if !self.sch69.used { return; }
        self.sch69_ledger_take();
        self.sch69_ledger_check(false);
        while let Ok((_, pnl)) = self.sch69.rz_rx.try_recv() { self.sch69.n.realized += pnl; self.sch69.n.rz_n += 1; self.sch69_budget(); }
        if self.sch69.mode == M3::Live { self.sch69_budget(); }
        if self.sch69.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.sch69.last_status = Some(Instant::now()); self.sch69_status_rec(); }
    }
    /// stage 0's numbers: (would-arms per day, W's >= 50% sell in the window share, paper mSOL per would-fill at the T2 size, would-fills)
    pub(super) fn sch69_stage0(&self) -> (f64, f64, f64, u64) {
        let n = &self.sch69.n;
        let hours = match self.sch69.t_on { Some(t0) => (self.sch69.last_t.saturating_sub(t0)) as f64 / 3.6e12, None => 0.0 };
        let per_day = if hours > 0.05 { n.would as f64 / hours * 24.0 } else { 0.0 };
        let inw = if n.done > 0 { n.d50_in as f64 / n.done as f64 } else { 0.0 };
        let m = if n.paper_n[1] > 0 { n.paper_net[1] / n.paper_n[1] as f64 * 1e3 } else { 0.0 };
        (per_day, inw, m, n.paper_n[1])
    }
    fn sch69_status_rec(&mut self) {
        let (per_day, inw, m_t2, nf) = self.sch69_stage0();
        let x = &self.sch69;
        let n = &x.n;
        let open = x.wins.len();
        let live_open = x.lw.keys().filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).count();
        let pass = serde_json::json!({"arms_per_day": r4(per_day), "arms_ok": per_day >= STAGE0_ARMS.0 && per_day <= STAGE0_ARMS.1, "w_in_window": r4(inw), "w_in_ok": inw >= STAGE0_IN,
            "paper_msol_per_fill_t2": r4(m_t2), "paper_ok": nf >= STAGE0_FILLS && m_t2 >= 0.5 * MODEL_MSOL && n.paper_net[1] > 0.0, "would_fills": nf, "model_msol": MODEL_MSOL});
        let j = serde_json::json!({"ev": "sch_status", "name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "budget_what": x.budget_what, "ledger": x.led_info,
            "crossings": n.crossings, "ledger_crossings": n.ledger, "cands": n.cands, "pending": x.cands.len(), "would_arms": n.would, "would_role": n.would_role, "skips": n.skips,
            "blocked": n.blocked, "open": open, "ended": n.done, "ends": n.ends, "w_d50_in": n.d50_in, "w_sold_in": n.wsell_in, "would_fills": n.fills,
            "paper": {"net": r6(n.paper_net[0]), "n": n.paper_n[0], "size": x.k.size as f64 / 1e9}, "paper_t2": {"net": r6(n.paper_net[1]), "n": n.paper_n[1]},
            "days": n.paper_days.iter().map(|(d, v)| (d.clone(), serde_json::json!({"ended": v.0, "fills": v.1, "net": r6(v.2), "net_t2": r6(v.3)}))).collect::<serde_json::Map<_, _>>(),
            "stage0": pass, "live": {"arms": n.live_arms, "open": live_open, "not_armed": n.not_armed, "tries": n.tries, "lands": n.lands, "failed": n.failed, "fee_failed": n.fee_failed,
                "fee_today": x.fee_day.1, "fills": n.live_fills, "exits": n.exits, "closed": n.closed, "unsold": n.unsold, "realized": n.realized, "realized_n": n.rz_n, "superseded": n.superseded},
            "keys": x.k.json(), "t": arbx::feeds::clock::now_ns()});
        let sk: String = n.skips.iter().map(|(k, v)| format!("{} {v}", k.trim_start_matches("sch_"))).collect::<Vec<_>>().join(" ");
        let line = format!("SCH status: {}{}{} | ledger {} | crossings {} ledger {} | would-arms {} ({:.0}/day) skips {} | ended {}: W's >=50% sell in window {} ({:.0}%), W sold after arm in window {} | would-fills {} paper {:+.4} SOL at {:.2} ({:+.4} at T2 size, {:+.1} mSOL/fill) | STAGE-0 arms/day {:.0} [{}] W in window {:.0}% [{}] paper {:+.1} of {:.1} mSOL/fill n {} [{}]{}",
            x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" }, x.budget.map(|b| format!(" ({b})")).unwrap_or_default(),
            x.led.as_ref().map_or("NOT loaded".to_string(), |l| format!("{} wallets", l.len())), n.crossings, n.ledger, n.would, per_day, if sk.is_empty() { "-".into() } else { sk },
            n.done, n.d50_in, inw * 100.0, n.wsell_in, n.fills, n.paper_net[0], x.k.size as f64 / 1e9, n.paper_net[1], m_t2,
            per_day, if per_day >= STAGE0_ARMS.0 && per_day <= STAGE0_ARMS.1 { "ok" } else { "no" }, inw * 100.0, if inw >= STAGE0_IN { "ok" } else { "no" }, m_t2, 0.5 * MODEL_MSOL, nf,
            if nf >= STAGE0_FILLS && m_t2 >= 0.5 * MODEL_MSOL && n.paper_net[1] > 0.0 { "ok" } else if nf < STAGE0_FILLS { "wait" } else { "no" },
            if x.mode == M3::Live || n.live_arms > 0 { format!(" | LIVE arms {} open {} tries {} lands {} failed {} fees {:.4} SOL (today {:.4}) fills {} realized {:+.4} SOL ({} known){}", n.live_arms, live_open, n.tries, n.lands, n.failed,
                n.fee_failed as f64 / 1e9, x.fee_day.1 as f64 / 1e9, n.live_fills, n.realized as f64 / 1e9, n.rz_n, if n.not_armed.is_empty() { String::new() } else { format!(" not armed {:?}", n.not_armed) }) } else { String::new() });
        self.rec(j);
        self.line(line);
    }
    pub(super) fn sch69_fs(&self) -> Option<serde_json::Value> { self.sch69.used.then(|| self.sch69.state()) }
    pub(super) fn sch69_status(&self) -> String {
        let x = &self.sch69;
        if !x.used { return String::new(); }
        format!(" | SCH {}: would-arms {} ended {} would-fills {} live arms {} fills {}", x.mode.s().to_uppercase(), x.n.would, x.n.done, x.n.fills, x.n.live_arms, x.n.live_fills)
    }
    pub(super) fn sch69_finish(&self) -> Option<serde_json::Value> {
        let x = &self.sch69;
        if !x.used { return None; }
        let n = &x.n;
        let (per_day, inw, m_t2, nf) = self.sch69_stage0();
        Some(serde_json::json!({"name": NAME, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "keys": x.k.json(), "ledger": x.led_info, "crossings": n.crossings,
            "ledger_crossings": n.ledger, "cands": n.cands, "would_arms": n.would, "would_role": n.would_role, "skips": n.skips, "blocked": n.blocked, "ended": n.done, "ends": n.ends,
            "w_d50_in": n.d50_in, "w_sold_in": n.wsell_in, "would_fills": n.fills, "paper_net": n.paper_net, "paper_n": n.paper_n,
            "stage0": {"arms_per_day": per_day, "w_in_window": inw, "paper_msol_per_fill_t2": m_t2, "would_fills": nf},
            "live_arms": n.live_arms, "not_armed": n.not_armed, "tries": n.tries, "lands": n.lands, "failed": n.failed, "fee_failed": n.fee_failed, "fills": n.live_fills,
            "exits": n.exits, "closed": n.closed, "unsold": n.unsold, "realized": n.realized, "realized_n": n.rz_n, "superseded": n.superseded, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}

#[cfg(test)]
#[path = "dip69_sch_tests.rs"]
mod dip69_sch_tests;
