// =====================================================================================================================
// dip87 MC3 = THE MC1 ARM (ps68_mc1.rs) WITH THE RETRAINED SCORER (study ~/sniper-studies/sniper-mc1retrain-1221, candidate A_trail:
// mc1_arm_gbm.json sha256 bf60f317.., 81 trees, the same 29 features in the same order; embedded as testdata/dip87/mc3_arm_gbm.json, parity
// on its 2,000 vectors: src/mc1_tests.rs). Its own keys (mc3*), records (mc3_*), status ("MC3 status:"), budgets, counters, cooldown and
// position rule; the same pure core (src/mc1.rs: features, windows, the PAPER) with MC3's model and keys, so log-mode MC3 papers are
// comparable with MC1's. Both on: one window per token in the engine (neither arms a token the other holds: "overlap_armed"); MC3's tries
// say "kind": "mc3", its realized lines [mc3]. NO "mc3" KEY (or "off") = dip82b + dip85 byte for byte.
//   THE ARM    as MC1's: score >= mc3_thr at the end of slot t arms t+1 ..= t+6 (a fire inside a window extends it)
//   LOG        mc3_arm, mc3_window_end, mc3_paper, mc3_status + "MC3 status:" every minute, mc3_preload
//   LIVE       a window = a live pre-send window on THE PF1 MACHINERY (tagged mc3); tiers by try number; no MC3 try while an MC3 position
//              is open nor mc3_cooldown slots after an MC3 fill; the sell mc3_exit slot(s) after the landing slot
//   OVERLAP    "mc3_overlap": skip (default) | first, as MC1's
// HOT KEYS (the ledger control file; own reader every ~10 s on its mtime). NO "mc3" KEY (or "off") = dip82b: nothing runs. Absent key = default.
//   "mc3": off | log | live (a "live" at the run's FIRST read is HELD at log; a budget sends it back to log and holds it)
//   "mc3_thr" 0.7 (0.05..0.99) | "mc3_size_base" 0.5 SOL (0.001..2, <= --max-sol when the run sends) | "mc3_tiers" [[0.045, 1.0], [0.08, 1.5],
//   [0.11, 2.0]] (1..3 [vSOL drop 0.01..0.5 ascending, x base 0.1..10]) | "mc3_k" 12 (1..64) | "mc3_max_windows" 1 (1..8 live at once) |
//   "mc3_exit" 1 (1..40) | "mc3_cooldown" 2 (0..20 slots) | "mc3_overlap" skip | first | "mc3_send" base | <profile name> | "mc3_preload"
//   /root/dip/mc1_preload.json (MC1's format and default) | BUDGETS (run; each hit -> back to LOG, held): "mc3_max_fills" 150, "mc3_fee_cap" 0.3 SOL (failed tries'
//   fees), "mc3_loss_cap" 0.1 SOL (realized loss)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::mc1;
use std::sync::atomic::AtomicUsize;

pub const NAME: &str = "MC3";
pub const K_MODE: &str = "mc3";
pub const K_THR: &str = "mc3_thr";
pub const K_BASE: &str = "mc3_size_base";
pub const K_TIERS: &str = "mc3_tiers";
pub const K_K: &str = "mc3_k";
pub const K_MAXW: &str = "mc3_max_windows";
pub const K_EXIT: &str = "mc3_exit";
pub const K_COOL: &str = "mc3_cooldown";
pub const K_OVER: &str = "mc3_overlap";
pub const K_SEND: &str = "mc3_send";
pub const K_PRE: &str = "mc3_preload";
pub const K_FILLS: &str = "mc3_max_fills";
pub const K_FEE: &str = "mc3_fee_cap";
pub const K_LOSS: &str = "mc3_loss_cap";
/// the sells' CU price (micro-lamports; absent = the run's sell): the "cheap sells" option (a send-path change the owner switches on)
pub const K_SELL: &str = "mc3_sell_cu_price";
pub const KEYS: [&str; 15] = [K_MODE, K_THR, K_BASE, K_TIERS, K_K, K_MAXW, K_EXIT, K_COOL, K_OVER, K_SEND, K_PRE, K_FILLS, K_FEE, K_LOSS, K_SELL];
/// dip90 part 4 THE CAPS (absent = no cap: every record, line and decision dip89's; a key is named in a record only once it is set):
/// no MC3 window on a token whose reserve (SOL, 30..120) / age (slots since its create, 10..100000) at the fire is above the cap:
/// its mc3_arm record says "not_armed": "max_vsol" | "max_age" (log and live alike; live: no window is armed)
pub const K_MAXV: &str = "mc3_max_vsol";
pub const K_MAXA: &str = "mc3_max_age";
pub const CAPS: [&str; 2] = [K_MAXV, K_MAXA];
/// the cap a fire runs into (pure): `vsol` the token's reserve (lamports; 0 = not known), `age` slots since its create (None: not known)
pub fn cap_why(k: &Keys, vsol: u64, age: Option<u64>) -> Option<&'static str> {
    if k.max_vsol.is_some_and(|m| vsol > m) { return Some("max_vsol"); }
    if let (Some(m), Some(a)) = (k.max_age, age) { if a > m { return Some("max_age"); } }
    None
}
/// the same preload format (and default file) as MC1: the trailing-ledger preload of the run serves both
pub const PRELOAD_DEF: &str = "/root/dip/mc1_preload.json";
/// the embedded scorer (status / run_end)
pub const MODEL_TAG: &str = "mc3_arm_gbm.json bf60f317 (81 trees)";
pub const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// a live MC3 window as the sender reads it: its tiers (spend lamports, the limit's PRICE drop)
#[derive(Clone, Debug)]
pub struct M3W { pub tiers: Vec<(u64, f64)> }
static X3_N: AtomicUsize = AtomicUsize::new(0);
static X3: std::sync::RwLock<Option<FxHashMap<u64, M3W>>> = std::sync::RwLock::new(None);
/// MC3's open positions and the slot of its last fill (the no-buy-while-holding / cooldown rule)
static X3_POS: AtomicU64 = AtomicU64::new(0);
static X3_FILL: AtomicU64 = AtomicU64::new(0);
static X3_COOL: AtomicU64 = AtomicU64::new(2);
/// the tier of window `id`'s try number `n` (None: not a live MC3 window; one relaxed load while MC3 has none)
/// (MC1's Tier type: the sender treats an MC1 / MC3 try's tier alike)
pub use super::ps68_mc1::Tier;
#[inline]
pub fn tier_of(id: u64, n: u32) -> Option<Tier> {
    if X3_N.load(Ordering::Relaxed) == 0 { return None; }
    let g = X3.read().unwrap_or_else(|e| e.into_inner());
    let w = g.as_ref()?.get(&id)?;
    let i = (n as usize) % w.tiers.len().max(1);
    w.tiers.get(i).map(|t| Tier { i, spend: t.0, drop: t.1 })
}
/// THE SENDER: an MC3 try may not go now (an MC3 position open / inside the cooldown after an MC3 fill)
pub fn blocked(slot: u64) -> Option<&'static str> { blocked_at(X3_POS.load(Ordering::Relaxed), X3_FILL.load(Ordering::Relaxed), X3_COOL.load(Ordering::Relaxed), slot) }
/// the rule (pure): an open MC3 position blocks; so does a slot within `cool` slots after the last MC3 fill (0: none yet)
pub fn blocked_at(open: u64, fill: u64, cool: u64, slot: u64) -> Option<&'static str> {
    if open > 0 { return Some("mc3_position_open"); }
    if fill > 0 && slot <= fill + cool { return Some("mc3_cooldown"); }
    None
}
fn x3_put(id: u64, w: M3W) { let mut g = X3.write().unwrap_or_else(|e| e.into_inner()); let m = g.get_or_insert_with(FxHashMap::default); m.insert(id, w); X3_N.store(m.len(), Ordering::Relaxed); }
fn x3_del(id: u64) { let mut g = X3.write().unwrap_or_else(|e| e.into_inner()); if let Some(m) = g.as_mut() { m.remove(&id); X3_N.store(m.len(), Ordering::Relaxed); } }
/// a vSOL drop -> the limit's price drop (price ~ vSOL^2 on the curve)
pub fn price_drop(vdrop: f64) -> f64 { 1.0 - (1.0 - vdrop) * (1.0 - vdrop) }
/// the profile an MC3 window sends with (None: not an MC3 window; Some(None): base)
static X3_SEND: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);
pub fn send_of(id: u64) -> Option<Option<String>> {
    if X3_N.load(Ordering::Relaxed) == 0 { return None; }
    if !X3.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(&id)) { return None; }
    Some(X3_SEND.read().unwrap_or_else(|e| e.into_inner()).clone().filter(|n| n != "base"))
}
pub fn is_win(id: u64) -> bool { X3_N.load(Ordering::Relaxed) > 0 && X3.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(&id)) }

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub thr: f64, pub base: u64, pub tiers: Vec<(f64, f64)>, pub k: u32, pub max_windows: u64, pub exit: u64, pub cool: u64, pub first: bool, pub send: String, pub preload: String,
    pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64, pub sell_cu: Option<u64>,
    /// dip90 part 4: the caps (None = none)
    pub max_vsol: Option<u64>, pub max_age: Option<u64> }
impl Keys {
    pub fn defaults() -> Keys {
        Keys { thr: 0.7, base: 500_000_000, tiers: vec![(0.045, 1.0), (0.08, 1.5), (0.11, 2.0)], k: 12, max_windows: 1, exit: 1, cool: 2, first: false, send: "base".into(), preload: PRELOAD_DEF.into(),
            max_fills: 150, fee_cap: 300_000_000, loss_cap: 100_000_000, sell_cu: None, max_vsol: None, max_age: None }
    }
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({K_THR: self.thr, K_BASE: self.base as f64 / 1e9, K_TIERS: self.tiers.iter().map(|t| [t.0, t.1]).collect::<Vec<_>>(), K_K: self.k, K_MAXW: self.max_windows, K_EXIT: self.exit,
            K_COOL: self.cool, K_OVER: if self.first { "first" } else { "skip" }, K_SEND: self.send, K_PRE: self.preload, K_FILLS: self.max_fills, K_FEE: self.fee_cap as f64 / 1e9, K_LOSS: self.loss_cap as f64 / 1e9, K_SELL: self.sell_cu});
        // dip90 part 4: a cap is in the state only once it is set (no cap key: dip89's bytes)
        if let Some(v) = self.max_vsol { j[K_MAXV] = (v as f64 / 1e9).into(); }
        if let Some(a) = self.max_age { j[K_MAXA] = a.into(); }
        j
    }
    /// the live tiers: (spend lamports, the price drop of the limit)
    pub fn live_tiers(&self, cap: u64) -> Vec<(u64, f64)> { self.tiers.iter().map(|t| (((self.base as f64 * t.1).round() as u64).min(cap), price_drop(t.0))).collect() }
    /// the paper's tiers (vSOL drop, SOL)
    pub fn paper_tiers(&self) -> Vec<(f64, f64)> { self.tiers.iter().map(|t| (t.0, self.base as f64 / 1e9 * t.1)).collect() }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(&'static str, String)>, pub any: bool }

fn check(k: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && *v >= lo && *v <= hi).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let i = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("an integer {lo}..{hi}"));
    match k {
        K_THR => f(0.05, 0.99),
        K_BASE => { f(0.001, 2.0)?; if (x.as_f64().unwrap_or(0.0) * 1e9) as u64 > cap { return Err(format!("above the per-buy cap {:.3} SOL", cap as f64 / 1e9)); } Ok(()) }
        K_TIERS => {
            const W: &str = "1..3 [vSOL drop 0.01..0.5 (ascending), x base 0.1..10]";
            let a = x.as_array().filter(|a| (1..=3).contains(&a.len())).ok_or(W)?;
            let mut last = 0.0;
            for t in a {
                let t = t.as_array().filter(|t| t.len() == 2).ok_or(W)?;
                let (d, m) = (t[0].as_f64().ok_or(W)?, t[1].as_f64().ok_or(W)?);
                if !(0.01..=0.5).contains(&d) || !(0.1..=10.0).contains(&m) || d <= last { return Err(W.into()); }
                last = d;
            }
            Ok(())
        }
        K_K => i(1, 64), K_MAXW => i(1, 8), K_EXIT => i(1, 40), K_COOL => i(0, 20),
        K_OVER => match x.as_str() { Some("skip") | Some("first") => Ok(()), _ => Err("skip | first (one window per token: no share)".into()) },
        K_SEND | K_PRE => x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|_| ()).ok_or_else(|| "a name / path".into()),
        K_FILLS => i(1, 100_000), K_FEE => f(0.001, 100.0), K_LOSS => f(0.001, 100.0), K_SELL => i(0, 10_000_000),
        K_MAXV => f(30.0, 120.0), K_MAXA => i(10, 100_000),
        _ => Err("unknown".into()),
    }
}
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE, format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut vals = Vec::new();
    for k in KEYS.iter().skip(1).chain(CAPS.iter()) {
        let kv = match o.get(*k).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match check(k, x, cap) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((*k, format!("\"{k}\": {x} ({w})"))); Kv::Bad } } };
        vals.push((*k, kv));
    }
    // a misspelled mc3_* key is refused aloud
    for k in o.keys() { if k.starts_with("mc3_") && !KEYS.contains(&k.as_str()) && !CAPS.contains(&k.as_str()) { errs.push(("mc3_?", format!("\"{k}\": unknown MC3 key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("mc3_"));
    Ok(Ctl { mode, vals, errs, any })
}
fn apply_val(k: &mut Keys, key: &str, x: &serde_json::Value) {
    match key {
        K_THR => k.thr = x.as_f64().unwrap(), K_BASE => k.base = (x.as_f64().unwrap() * 1e9).round() as u64,
        K_TIERS => k.tiers = x.as_array().unwrap().iter().map(|t| (t[0].as_f64().unwrap(), t[1].as_f64().unwrap())).collect(),
        K_K => k.k = x.as_u64().unwrap() as u32, K_MAXW => k.max_windows = x.as_u64().unwrap(), K_EXIT => k.exit = x.as_u64().unwrap(), K_COOL => k.cool = x.as_u64().unwrap(),
        K_OVER => k.first = x.as_str() == Some("first"), K_SEND => k.send = x.as_str().unwrap().trim().into(), K_PRE => k.preload = x.as_str().unwrap().trim().into(),
        K_SELL => k.sell_cu = x.as_u64(),
        K_MAXV => k.max_vsol = x.as_f64().map(|v| (v * 1e9).round() as u64), K_MAXA => k.max_age = x.as_u64(),
        K_FILLS => k.max_fills = x.as_u64().unwrap(), K_FEE => k.fee_cap = (x.as_f64().unwrap() * 1e9).round() as u64, K_LOSS => k.loss_cap = (x.as_f64().unwrap() * 1e9).round() as u64,
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------------------------- the state
#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub creates: u64, pub trades: u64, pub windows: u64, pub ends: u64, pub papers: u64, pub paper_fills: f64, pub paper_gross: f64, pub paper_days: BTreeMap<String, (f64, f64, u64)>,
    pub live_arms: u64, pub not_armed: BTreeMap<&'static str, u64>, pub tries: u64, pub lands: u64, pub failed: u64, pub fee_failed: u64, pub fills: u64, pub exits: BTreeMap<&'static str, u64>,
    pub closed: u64, pub unsold: u64, pub realized: i64, pub rz_n: u64, pub superseded: u64,
}
/// a live MC3 window (by id; kept after its end for its fill / position)
#[derive(Clone, Debug)]
pub struct LW { pub mint: Pk, pub cw: u64, pub lo: u64, pub hi: u64, pub tiers: Vec<(u64, f64)>, pub sent: u64, pub fill: Option<serde_json::Value>, pub ended: Option<&'static str> }

pub struct Mc87 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub held: bool, pub budget: Option<&'static str>,
    pub mode: M3, pub k: Keys, cap: u64,
    pub core: Option<mc1::Core>,
    /// the preload: (path, its mtime, the loader's answer slot)
    pre_at: Option<(String, Option<std::time::SystemTime>)>, pre_rx: Arc<Mutex<Option<std::result::Result<mc1::Hist, String>>>>, pre_loading: bool, pub pre_info: Option<serde_json::Value>,
    pre_stat: Option<Instant>,
    last_slot: u64,
    pub live: FxHashMap<u64, LW>, by_mint: FxHashMap<Pk, u64>,
    /// live: the launches of the creates seen, every traded token's latest curve (vsol, vtok, fee rate)
    launches: FxHashMap<Pk, Launch>, curve: FxHashMap<Pk, (u64, u64, f64)>,
    rz_tx: crossbeam_channel::Sender<(u64, i64)>, rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    pub n: Cnt, last_status: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the creates' metas MC1 took for MC3 (cmeta87)
    meta: FxHashMap<Pk, (String, String, String)>,
}
impl Default for Mc87 {
    fn default() -> Mc87 {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Mc87 { ctl: None, used: false, first_done: false, held: false, budget: None, mode: M3::Off, k: Keys::defaults(), cap: u64::MAX, core: None, pre_at: None, pre_rx: Arc::new(Mutex::new(None)),
            pre_loading: false, pre_info: None, pre_stat: None, last_slot: 0, live: FxHashMap::default(), by_mint: FxHashMap::default(), launches: FxHashMap::default(), curve: FxHashMap::default(), rz_tx, rz_rx, n: Cnt::default(), last_status: None,
            ctl_changes: 0, ctl_errors: 0, meta: FxHashMap::default() }
    }
}
impl Mc87 {
    #[inline]
    pub fn on(&self) -> bool { self.mode != M3::Off }
    #[inline]
    pub fn is_w(&self, w: u64) -> bool { !self.live.is_empty() && self.live.contains_key(&w) }
    pub fn state(&self) -> serde_json::Value { let mut j = self.k.json(); j[K_MODE] = self.mode.s().into(); j }
}
fn pkt_day(ns: u64) -> String { let (mon, day, _, _) = ps56_wf1::pkt_parts(ns / 1_000_000_000); format!("{mon:02}-{day:02}") }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }

impl PsLive {
    #[inline]
    pub(super) fn mc3_w(&self, w: u64) -> bool { self.mc3.is_w(w) }

    pub(super) fn mc3_start(&mut self) {
        { let mut g = X3.write().unwrap_or_else(|e| e.into_inner()); *g = None; X3_N.store(0, Ordering::Relaxed); }
        X3_POS.store(0, Ordering::Relaxed); X3_FILL.store(0, Ordering::Relaxed);
        self.mc3 = Mc87 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), cap: self.cfg.size_cap, ..Default::default() };
        self.mc3_ctl_check(true);
    }
    fn mc3_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip87").is_none() { r["dip87"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn mc3_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.mc3.ctl.clone() else { return };
        if force || at.elapsed() >= CTL_EVERY {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if let Some(c) = self.mc3.ctl.as_mut() { c.2 = Instant::now(); }
            if force || mt != mt0 {
                if let Some(c) = self.mc3.ctl.as_mut() { c.1 = mt; }
                let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
                self.mc3_apply(got, &path);
            }
        }
    }
    pub(super) fn mc3_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.mc3.first_done;
        self.mc3.first_done = true;
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.mc3.used = true; }
        if !self.mc3.used { return; }
        for (k, e) in c.errs.clone() {
            self.mc3.ctl_errors += 1;
            self.mc3_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip87: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.mc3.state();
        let x = &mut self.mc3;
        let d = Keys::defaults();
        let mut k = d.clone();
        for (key, v) in &c.vals {
            match v { Kv::Val(j) => apply_val(&mut k, key, j), Kv::Bad => { let old = x.k.json(); apply_val(&mut k, key, &old[*key]); } Kv::Absent => {} }
        }
        // the base is read back from the old value's SOL (exact lamports kept)
        for (key, v) in &c.vals { if matches!(v, Kv::Bad) && (*key == K_BASE || *key == K_FEE || *key == K_LOSS) { match *key { K_BASE => k.base = x.k.base, K_FEE => k.fee_cap = x.k.fee_cap, _ => k.loss_cap = x.k.loss_cap } } }
        x.k = k;
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => x.mode };
        let mut held_now = false;
        match c.mode {
            Kv::Val(M3::Live) => { if first { x.held = true; held_now = true; } if x.held || x.budget.is_some() { want = M3::Log; } }
            Kv::Bad => {}
            _ => { x.held = false; x.budget = None; }
        }
        if want == M3::Live && self.cfg.dry { want = M3::Log; self.mc3_out(false, serde_json::json!({"key": K_MODE, "err": "live in a dry run", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip87: \"{K_MODE}\" live REFUSED (a dry run): stays log")); }
        let was_mode = self.mc3.mode;
        self.mc3.mode = want;
        X3_COOL.store(self.mc3.k.cool, Ordering::Relaxed);
        *X3_SEND.write().unwrap_or_else(|e| e.into_inner()) = Some(self.mc3.k.send.clone());
        if held_now {
            self.mc3_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip87: \"{K_MODE}\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        if want == M3::Off { self.mc3.core = None; } else { arbx::feeds::cmeta_on(); self.mc3_preload_check(true); }
        if was_mode == M3::Live && want != M3::Live { self.mc3_end_live("mc3_mode"); }
        let now_s = self.mc3.state();
        if now_s != was {
            self.mc3.ctl_changes += 1;
            let ch: Vec<String> = now_s.as_object().unwrap().iter().filter(|(k, v)| was.get(k.as_str()) != Some(v)).map(|(k, v)| format!("{k} {} -> {v}", was.get(k.as_str()).cloned().unwrap_or_default())).collect();
            let m = self.mc3_meaning();
            self.mc3_out(true, serde_json::json!({"dip87": {"mc3": now_s}, "was": {"dip87": {"mc3": was}}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip87: {} ({path}) | {m}", ch.join(", ")));
        }
    }
    fn mc3_meaning(&self) -> String {
        let x = &self.mc3;
        let k = &x.k;
        match x.mode {
            M3::Off => format!("{NAME} OFF: nothing"),
            m => format!("{NAME} {}{}{}: young curve tokens scored at the end of every slot (the retrained scorer, 81 trees), score >= {} arms the next 6 slots | tiers {} | {} | preload {}{}",
                m.s().to_uppercase(), if x.held { " [live HELD]" } else { "" }, x.budget.map(|b| format!(" [budget {b}: held at log]")).unwrap_or_default(), k.thr,
                k.paper_tiers().iter().map(|t| format!("{:.3} SOL at {:.1}%", t.1, t.0 * 100.0)).collect::<Vec<_>>().join(" / "),
                if m == M3::Live { format!("LIVE: limit tries (latest curve x (1 - vSOL drop)^2), {} per slot (base) or profile {}, exit {} slot(s), cooldown {}, <= {} window(s), overlap {}; budgets {} fills / {:.3} SOL fees / {:.3} SOL loss",
                    k.k, k.send, k.exit, k.cool, k.max_windows, if k.first { "first" } else { "skip" }, k.max_fills, k.fee_cap as f64 / 1e9, k.loss_cap as f64 / 1e9) } else { "LOG: paper only, nothing sent".into() },
                k.preload, if x.core.is_none() { " (loading)" } else { "" }),
        }
    }

    /// the preload (re)read on a loader thread when MC3 is on and the file is new (a stat every 60 s); the core starts / takes it
    fn mc3_preload_check(&mut self, force: bool) {
        if !self.mc3.on() || self.mc3.pre_loading { return; }
        if !force && self.mc3.pre_stat.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { return; }
        self.mc3.pre_stat = Some(Instant::now());
        let path = self.mc3.k.preload.clone();
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.mc3.pre_at.as_ref().is_some_and(|(p, m)| *p == path && *m == mt) { return; }
        self.mc3.pre_at = Some((path.clone(), mt));
        self.mc3.pre_loading = true;
        let slot = self.mc3.pre_rx.clone();
        let p2 = path.clone();
        let spawned = std::thread::Builder::new().name("mc3-preload".into()).spawn(move || {
            let r = std::fs::read(&p2).map_err(|e| format!("{p2}: {e}")).and_then(|b| mc1::Hist::from_json(&b).map_err(|e| format!("{p2}: {e}")));
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        if spawned.is_err() { self.mc3.pre_loading = false; }
    }
    fn mc3_preload_take(&mut self) {
        if !self.mc3.pre_loading { return; }
        let Some(r) = self.mc3.pre_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.mc3.pre_loading = false;
        let now = arbx::feeds::clock::now_ns();
        match r {
            Ok(h) => {
                let info = serde_json::json!({"ok": true, "path": self.mc3.k.preload, "cutoff_slot": h.cutoff_slot, "built_unix": h.built_unix, "creators": h.creator.len(), "payers": h.payer.len(), "ledger": h.ledger.len()});
                self.line(format!("  {NAME} PRELOAD loaded: {} creators, {} payers, {} ledger wallets, cutoff slot {} ({})", h.creator.len(), h.payer.len(), h.ledger.len(), h.cutoff_slot, self.mc3.k.preload));
                match self.mc3.core.as_mut() {
                    Some(c) => { c.hist = h; }
                    None => {
                        // dip88: MC3's paper counts the dumps of ITS gate (the lowest mc3_tiers drop; default 0.045 = MC1's definition = dip87)
                        let p = mc1::Params { thr: self.mc3.k.thr, drop: self.mc3.k.tiers[0].0, tiers: self.mc3.k.paper_tiers(), paper_dump: self.mc3.k.tiers[0].0, ..mc1::Params::default() };
                        self.mc3.core = Some(mc1::Core::new(mc1::Model::embedded_mc3(), h, p, self.user));
                    }
                }
                let mut r = info.clone(); r["ev"] = "mc3_preload".into(); r["t"] = now.into();
                self.rec(r);
                self.mc3.pre_info = Some(info);
            }
            Err(e) => {
                self.rec(serde_json::json!({"ev": "mc3_preload", "ok": false, "err": e, "in_use": self.mc3.core.is_some(), "t": now}));
                self.line(format!("  {NAME} PRELOAD NOT loaded ({e}): {}", if self.mc3.core.is_some() { "the old one stays" } else { "MC3 waits (nothing scored without the launch counts and the dumper ledger)" }));
            }
        }
    }

    /// ONE EXECUTED TX (on_exec, before the windows arm on it): the clock when the feed entered a new slot, the creates, the trades
    pub(super) fn mc3_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>) {
        if self.mc3.core.is_none() || !x.ok { return; }
        // live: the creates' launches (a window's buy needs them) and every followed token's latest curve (a window's first reference)
        if self.mc3.mode == M3::Live {
            for cr in &x.creates { if let Some(l) = launch_of(&cr.mint) { if self.mc3.launches.len() > 20_000 { self.mc3.launches.clear(); } self.mc3.launches.insert(cr.mint, l); } }
        }
        for e in &x.trades { if self.mc3.curve.len() > 50_000 { self.mc3.curve.clear(); } self.mc3.curve.insert(e.mint, (e.vsol, e.vtok, arbx::presend::fee_rate(e.fbps, e.cbps))); }
        if a.slot > self.mc3.last_slot {
            self.mc3.last_slot = a.slot;
            let mut out = Vec::new();
            // dip88: the paper follows a hot mc3_tiers change too (its dump definition = the lowest tier drop, the gate, the sizes)
            let (t0, pt) = (self.mc3.k.tiers[0].0, self.mc3.k.paper_tiers());
            if let Some(c) = self.mc3.core.as_mut() { c.p.thr = self.mc3.k.thr; c.p.drop = t0; c.p.paper_dump = t0; c.p.tiers = pt; c.clock(a.slot, &mut out); }
            self.mc3_outs(out);
        }
        // dip87: the creates' metas (the feed hands each out once: with MC1 and MC3 both on, the first keeps a copy for the other)
        let metas: Vec<(String, String, String)> = x.creates.iter().map(|cr| self.cmeta87(&cr.mint)).collect();
        let Some(c) = self.mc3.core.as_mut() else { return };
        for (cr, (name, uri, ixn0)) in x.creates.iter().zip(metas) {
            let payer = a.tx.keys.first().copied().unwrap_or(cr.user);
            c.create(cr.mint, mc1::LaunchIn { slot: a.slot, creator: cr.creator, user: cr.user, payer, uri, name, route_v2: ixn0 == "CreateV2", mayhem: x.mayhem });
            self.mc3.n.creates += 1;
        }
        for (j, e) in x.trades.iter().enumerate() {
            // the study's "fake" mints: a buy above 20 SOL while the curve was under 35 vSOL drops the token
            if e.buy && e.sol > 20_000_000_000 && e.vsol.saturating_sub(e.sol) < 35_000_000_000 { c.drop_mint(&e.mint); continue; }
            c.trade(&e.mint, mc1::Row::of_event(e.user, a.slot, x.index, j as u32, e.buy, e.sol, e.tok, e.vsol, e.vtok));
            self.mc3.n.trades += 1;
        }
    }

    /// the core's outputs: records; a new window in live mode opens a live window
    fn mc3_outs(&mut self, out: Vec<mc1::Out>) {
        let t = arbx::feeds::clock::now_ns();
        for o in out {
            match o {
                mc1::Out::Row { .. } => {}
                mc1::Out::Arm { mint, w, x, new } => {
                    if !new {
                        // an extension: a live window's last slot moves
                        if let Some(&id) = self.mc3.by_mint.get(&mint) { self.mc3_extend(id, w.hi); }
                        continue;
                    }
                    self.mc3.n.windows += 1;
                    let other = self.armed.get(&mint).copied();
                    let overlap = other.map(|id| if self.rearm_w(id) { "rearm" } else if self.pd7_w(id) { "pd7" } else if self.mc68_w(id) { "mc1" } else if self.pf1_w(id) && !self.mc3_w(id) { "pf1" } else if self.bt_w(id) { "bt" } else if self.mh1_w(id) { "mh1" } else { "t2" });
                    // dip90 part 4 THE CAPS (None without a cap key): the token's reserve / age at the fire above its cap: no MC3 window
                    let capw = if self.mc3.k.max_vsol.is_some() || self.mc3.k.max_age.is_some() {
                        cap_why(&self.mc3.k, self.mc3.curve.get(&mint).map_or(0, |c| c.0), self.det.create_slot(&mint).map(|s0| w.first_fire.saturating_sub(s0)))
                    } else { None };
                    if let Some(y) = capw { *self.mc3.n.not_armed.entry(y).or_default() += 1; }
                    let (live_id, why) = if capw.is_some() { (None, capw) } else if self.mc3.mode == M3::Live { self.mc3_arm_live(&mint, &w) } else { (None, None) };
                    let feats: serde_json::Map<String, serde_json::Value> = [0usize, 1, 2, 3, 4, 7, 9, 11, 13, 14, 15, 17, 24, 26, 28].iter().map(|&i| (mc1::NAMES[i].to_string(), serde_json::json!(r6(x[i])))).collect();
                    self.rec(serde_json::json!({"ev": "mc3_arm", "name": NAME, "mode": self.mc3.mode.s(), "mint": b58(&mint), "cw": w.id, "lo": w.lo, "hi": w.hi, "fire_slot": w.first_fire,
                        "score": r6(w.max_score), "x": feats, "overlap": overlap, "w": live_id, "not_armed": why, "t": t}));
                }
                mc1::Out::End { mint, w } => {
                    self.mc3.n.ends += 1;
                    self.rec(serde_json::json!({"ev": "mc3_window_end", "name": NAME, "mint": b58(&mint), "cw": w.id, "lo": w.lo, "hi": w.hi, "fires": w.fires, "max_score": r6(w.max_score),
                        "w": self.mc3.by_mint.get(&mint).copied(), "t": t}));
                }
                mc1::Out::Paper(p) => {
                    let n = &mut self.mc3.n;
                    n.papers += 1; n.paper_fills += p.fills; n.paper_gross += p.gross;
                    let e = n.paper_days.entry(pkt_day(t)).or_default(); e.0 += p.fills; e.1 += p.gross; e.2 += 1;
                    let mut r = serde_json::json!({"ev": "mc3_paper", "name": NAME, "mint": b58(&p.mint), "cw": p.w, "slot": p.s, "idx": p.i, "seller": b58(&p.seller), "sol": r6(p.amt),
                        "vdrop": r6(p.vdrop), "vpre": r6(p.vpre), "fills": r6(p.fills), "gross": r6(p.gross), "size": r6(p.size_mean),
                        "gate": p.cells.iter().filter(|c| c.1).count(), "offsets": p.cells.len(), "t": t});
                    // dip90 part 4 ("behind_tag": on): what a buy right behind this dump lands behind
                    if self.bh90.on { self.bh90_paper(&mut r, &p.mint, p.s, p.i as u32); }
                    self.rec(r);
                }
            }
        }
    }

    /// LIVE: a new MC3 window -> a live window on the PF1 machinery (None + why: not armed)
    fn mc3_arm_live(&mut self, mint: &Pk, w: &mc1::Window) -> (Option<u64>, Option<&'static str>) {
        let k = self.mc3.k.clone();
        let why = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
            else if self.mc3.live.values().filter(|x| x.ended.is_none()).count() as u64 >= k.max_windows { Some("max_windows") }
            else if self.armed.contains_key(mint) { Some("overlap_armed") }
            else if self.pos.contains_key(mint) || self.free_at.get(mint).is_some_and(|f| Instant::now() < *f) { Some("blocked_position") }
            else if self.atas.contains_key(mint) { Some("blocked_ata_open") }
            else if self.paused47_peek() { Some("pause_window") }
            else if !self.launches.contains_key(mint) && !self.mc3.launches.contains_key(mint) { Some("no_launch") }
            else { None };
        if let Some(y) = why { *self.mc3.n.not_armed.entry(y).or_default() += 1; return (None, Some(y)); }
        let launch = self.launches.get(mint).or_else(|| self.mc3.launches.get(mint)).cloned().unwrap();
        if let Some(y) = psrearm::launch_refusal(Some(&launch), self.allow_holder) { *self.mc3.n.not_armed.entry(y).or_default() += 1; return (None, Some(y)); }
        let (vsol, vtok, fr) = self.mc3.curve.get(mint).copied().unwrap_or((0, 0, 0.0125));
        if vsol == 0 { *self.mc3.n.not_armed.entry("no_curve").or_default() += 1; return (None, Some("no_curve")); }
        let tiers = k.live_tiers(self.cfg.size_cap);
        let id = self.pf1_arm_ext(*mint, w.lo, w.hi, vsol, vtok, fr, launch, tiers[0].0, tiers[0].1, k.k, k.exit);
        self.pf1_mark_m3(id);
        x3_put(id, M3W { tiers: tiers.clone() });
        self.mc3.live.insert(id, LW { mint: *mint, cw: w.id, lo: w.lo, hi: w.hi, tiers, sent: 0, fill: None, ended: None });
        self.mc3.by_mint.insert(*mint, id);
        self.mc3.n.live_arms += 1;
        self.line(format!("  MC3 ARM w{id} {} | slots {}..{} score {:.3} | tiers {} | {} tries/slot (or profile {}), exit {} slot(s)", b58(mint), w.lo, w.hi, w.max_score,
            k.paper_tiers().iter().map(|t| format!("{:.3}@{:.1}%", t.1, t.0 * 100.0)).collect::<Vec<_>>().join(" "), k.k, k.send, k.exit));
        (Some(id), None)
    }
    fn mc3_extend(&mut self, id: u64, hi: u64) {
        let Some(l) = self.mc3.live.get_mut(&id) else { return };
        if l.ended.is_some() { return; }
        l.hi = hi;
        self.pf1_ext_extend(id, hi);
    }
    /// every live MC3 window ends (mode left live / a budget)
    fn mc3_end_live(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.mc3.live.iter().filter(|(_, l)| l.ended.is_none()).map(|(id, _)| *id).collect();
        for id in ids { self.disarm(id, why); }
    }
    /// a T2 trigger / a re-arm check takes the token over (overlap "skip")
    pub(super) fn mc3_take_over(&mut self, mint: &Pk) {
        if self.mc3.live.is_empty() || self.mc3.k.first { return; }
        if let Some(&id) = self.mc3.by_mint.get(mint) { if self.armed.get(mint) == Some(&id) { self.mc3.n.superseded += 1; self.disarm(id, "superseded"); } }
    }
    /// overlap "first": an armed MC3 window blocks a T2 / re-arm trigger on its token
    pub(super) fn mc3_keeps(&self, id: u64) -> bool { self.mc3.k.first && self.mc3_w(id) }

    // ---- the PF1 machinery's callbacks for an MC3 window (ps63_pf1 routes them here) ----
    pub(super) fn mc3_end(&mut self, id: u64, why: &'static str, land: serde_json::Value) {
        x3_del(id);
        let Some(l) = self.mc3.live.get_mut(&id) else { return };
        l.ended = Some(why);
        let (mint, cw, lo, hi, sent) = (l.mint, l.cw, l.lo, l.hi, l.sent);
        if self.mc3.by_mint.get(&mint) == Some(&id) { self.mc3.by_mint.remove(&mint); }
        self.rec(serde_json::json!({"ev": "mc3_live_end", "name": NAME, "w": id, "cw": cw, "mint": b58(&mint), "why": why, "lo": lo, "hi": hi, "sent": sent, "land": land, "t": arbx::feeds::clock::now_ns()}));
    }
    pub(super) fn mc3_att(&mut self, a: &Att) { if let Some(l) = self.mc3.live.get_mut(&a.w) { l.sent += 1; self.mc3.n.tries += 1; } }
    pub(super) fn mc3_resolved(&mut self, res: &str) { if res != "ok" && res != "unseen" { self.mc3.n.failed += 1; } }
    pub(super) fn mc3_fee(&mut self, fee: u64) { self.mc3.n.fee_failed += fee; self.mc3_budget(); }
    pub(super) fn mc3_land(&mut self, r: &mut serde_json::Value, l: &Land) {
        if !self.mc3_w(l.att.w) { return; }
        r["kind"] = "mc3".into();
        self.mc3.n.lands += 1;
        let tier = self.mc3.live.get(&l.att.w).map_or(0, |x| (l.att.n as usize) % x.tiers.len().max(1));
        self.rec(serde_json::json!({"ev": "mc3_try_land", "name": NAME, "w": l.att.w, "n": l.att.n, "sig": bs58::encode(&l.att.sig).into_string(), "res": l.res, "slot": l.slot, "idx": l.idx,
            "send_slot": l.att.slot, "tier": tier, "min_out": l.att.min_out, "lim": l.att.lim, "path": l.att.path, "fee": l.fee, "t": arbx::feeds::clock::now_ns()}));
    }
    pub(super) fn mc3_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64) -> Option<serde_json::Value> {
        let l = self.mc3.live.get(&att.w)?.clone();
        self.mc3.n.fills += 1;
        X3_FILL.store(t.s, Ordering::Relaxed);
        let tier = (att.n as usize) % l.tiers.len().max(1);
        let j = serde_json::json!({"name": NAME, "cw": l.cw, "lo": l.lo, "hi": l.hi, "tier": tier, "spend": l.tiers.get(tier).map(|x| x.0), "drop": l.tiers.get(tier).map(|x| x.1), "slot": t.s, "idx": t.i,
            "slots_into_window": t.s.saturating_sub(l.lo), "lim": att.lim, "fee": fee, "tip": att.tip, "path": att.path});
        if let Some(x) = self.mc3.live.get_mut(&att.w) { x.fill = Some(j.clone()); }
        self.rec(serde_json::json!({"ev": "mc3_fill", "w": att.w, "mint": b58(&t.mint), "sig": bs58::encode(&att.sig).into_string(), "tokens": t.tok, "sol_in": t.sol, "mc3": j.clone(), "t": arbx::feeds::clock::now_ns()}));
        Some(j)
    }
    pub(super) fn mc3_fill_budget(&mut self) { self.mc3_budget(); }
    pub(super) fn mc3_pos_sync(&mut self) {
        let n = self.pos.values().filter(|p| self.mc3.is_w(p.w)).count() as u64;
        X3_POS.store(n, Ordering::Relaxed);
    }
    pub(super) fn mc3_exit_note(&mut self, w: u64, why: &'static str) {
        if !self.mc3_w(w) { return; }
        *self.mc3.n.exits.entry(why).or_default() += 1;
        self.rec(serde_json::json!({"ev": "mc3_exit", "name": NAME, "w": w, "why": why, "slot": self.sh.cur_slot(), "t": arbx::feeds::clock::now_ns()}));
    }
    pub(super) fn mc3_close(&mut self, sold: bool) { self.mc3.n.closed += 1; if !sold { self.mc3.n.unsold += 1; } self.mc3_pos_sync(); }
    pub(super) fn mc3_rz(&self) -> crossbeam_channel::Sender<(u64, i64)> { self.mc3.rz_tx.clone() }
    pub(super) fn mc3_exit_slots(&self) -> u64 { self.mc3.k.exit }
    /// an MC3 position's sell recipe: its own CU price when "mc3_sell_cu_price" is set (None: the run's plain sell)
    pub(super) fn mc3_sell_x(&self, w: u64) -> Option<SellX> { self.mc3_w(w).then_some(self.mc3.k.sell_cu).flatten().map(|p| SellX { keep: 0, cu_price: Some(p), lot: 0 }) }

    /// THE BUDGETS (live only): fills / failed-try fees / realized loss of the run -> back to LOG, held
    fn mc3_budget(&mut self) {
        if self.mc3.mode != M3::Live { return; }
        let (n, k) = (&self.mc3.n, &self.mc3.k);
        let hit = if n.fills >= k.max_fills { Some(("mc3_max_fills", format!("{} fills >= {}", n.fills, k.max_fills))) }
            else if n.fee_failed >= k.fee_cap { Some(("mc3_fee_cap", format!("failed-try fees {:.4} >= {:.4} SOL", n.fee_failed as f64 / 1e9, k.fee_cap as f64 / 1e9))) }
            else if -n.realized >= k.loss_cap as i64 { Some(("mc3_loss_cap", format!("realized {:+.4} SOL <= -{:.4}", n.realized as f64 / 1e9, k.loss_cap as f64 / 1e9))) }
            else { None };
        let Some((why, what)) = hit else { return };
        self.mc3.budget = Some(why);
        self.mc3.mode = M3::Log;
        let t = arbx::feeds::clock::now_ns();
        self.rec(serde_json::json!({"ev": "mc3_budget", "name": NAME, "why": why, "what": what, "fills": n_fills(&self.mc3.n), "t": t}));
        self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip87": {"mc3": {"mc3": "log"}}, "was": {"dip87": {"mc3": {"mc3": "live"}}}, "budget": why, "t": t}));
        self.line(format!("  MC3 BUDGET REACHED ({why}: {what}): back to LOG (open positions still exit); write \"mc3\": \"log\", then \"live\" to resume"));
        self.alert(arbx::alerts::Level::Warning, "dip_mc3_budget", why, "⏸️", "MC3 back to LOG: a budget was reached", arbx::alerts::format::Body::new().kv("budget", why.to_string()).kv("what", what));
        self.mc3_end_live("mc3_budget");
    }

    /// the clock (tick): the control file, the preload, the realized results, the status
    pub(super) fn mc3_tick(&mut self) {
        self.mc3_ctl_check(false);
        if !self.mc3.used { return; }
        self.mc3_preload_take();
        self.mc3_preload_check(false);
        while let Ok((_, pnl)) = self.mc3.rz_rx.try_recv() { self.mc3.n.realized += pnl; self.mc3.n.rz_n += 1; self.mc3_budget(); }
        if self.mc3.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.mc3.last_status = Some(Instant::now()); self.mc3_status_rec(); }
    }
    fn mc3_status_rec(&mut self) {
        let x = &self.mc3;
        let c = x.core.as_ref();
        let n = &x.n;
        let open = x.live.values().filter(|l| l.ended.is_none()).count();
        let j = serde_json::json!({"ev": "mc3_status", "name": NAME, "model": MODEL_TAG, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "preload": x.pre_info, "core": c.map(|c| serde_json::json!({"mints": c.mints(),
            "rows": c.n_rows, "gate_rows": c.n_ok, "fires": c.n_fires, "windows": c.n_windows, "open": c.windows_open(), "papers": c.n_papers})),
            "creates": n.creates, "trades": n.trades, "windows": n.windows, "paper": {"n": n.papers, "fills": r6(n.paper_fills), "gross": r6(n.paper_gross),
            "days": n.paper_days.iter().map(|(d, v)| (d.clone(), serde_json::json!({"fills": r6(v.0), "gross": r6(v.1), "n": v.2}))).collect::<serde_json::Map<_, _>>()},
            "live": {"arms": n.live_arms, "open": open, "not_armed": n.not_armed, "tries": n.tries, "lands": n.lands, "failed": n.failed, "fee_failed": n.fee_failed, "fills": n.fills, "exits": n.exits,
                "closed": n.closed, "unsold": n.unsold, "realized": n.realized, "realized_n": n.rz_n, "superseded": n.superseded}, "keys": x.k.json(), "t": arbx::feeds::clock::now_ns()});
        let line = format!("MC3 status: {}{}{} | tokens {} rows {} gate {} fires {} windows {} (open {}) | paper dumps {} expected fills {:.1} gross {:+.4} SOL{} | live arms {} open {} tries {} lands {} fills {} realized {:+.4} SOL fees {:.4} SOL{}",
            x.mode.s().to_uppercase(), if x.held { " (live HELD)" } else { "" }, x.budget.map(|b| format!(" (budget {b})")).unwrap_or_default(), c.map_or(0, |c| c.mints()), c.map_or(0, |c| c.n_rows),
            c.map_or(0, |c| c.n_ok), c.map_or(0, |c| c.n_fires), n.windows, c.map_or(0, |c| c.windows_open()), n.papers, n.paper_fills, n.paper_gross, if c.is_none() { " | PRELOAD not loaded: nothing scored" } else { "" },
            n.live_arms, open, n.tries, n.lands, n.fills, n.realized as f64 / 1e9, n.fee_failed as f64 / 1e9,
            if n.not_armed.is_empty() { String::new() } else { format!(" | not armed {:?}", n.not_armed) });
        self.rec(j);
        self.line(line);
    }
    pub(super) fn mc3_fs(&self) -> Option<serde_json::Value> { self.mc3.used.then(|| self.mc3.state()) }
    pub(super) fn mc3_status(&self) -> String {
        let x = &self.mc3;
        if !x.used { return String::new(); }
        format!(" | MC3 {}: windows {} papers {} live arms {} fills {}", x.mode.s().to_uppercase(), x.n.windows, x.n.papers, x.n.live_arms, x.n.fills)
    }
    pub(super) fn mc3_finish(&self) -> Option<serde_json::Value> {
        let x = &self.mc3;
        if !x.used { return None; }
        let n = &x.n;
        Some(serde_json::json!({"name": NAME, "model": MODEL_TAG, "mode": x.mode.s(), "held": x.held, "budget": x.budget, "keys": x.k.json(), "preload": x.pre_info,
            "core": x.core.as_ref().map(|c| serde_json::json!({"mints": c.mints(), "rows": c.n_rows, "gate_rows": c.n_ok, "fires": c.n_fires, "windows": c.n_windows, "papers": c.n_papers})),
            "windows": n.windows, "paper": {"n": n.papers, "fills": n.paper_fills, "gross": n.paper_gross}, "live_arms": n.live_arms, "not_armed": n.not_armed, "tries": n.tries, "lands": n.lands,
            "failed": n.failed, "fee_failed": n.fee_failed, "fills": n.fills, "exits": n.exits, "closed": n.closed, "unsold": n.unsold, "realized": n.realized, "realized_n": n.rz_n,
            "superseded": n.superseded, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}
impl PsLive {
    /// dip87: a create's (name, uri, first instruction) for MC1 / MC3: the feed's map hands it out once (cmeta_take); with both cores on the
    /// first taker keeps a copy for the other (MC1 runs first in on_exec). One core only: exactly cmeta_take (dip82b)
    pub(super) fn cmeta87(&mut self, mint: &Pk) -> (String, String, String) {
        if let Some(m) = self.mc3.meta.remove(mint) { return m; }
        let m = arbx::feeds::cmeta_take(mint).unwrap_or_default();
        if self.mc68.core.is_some() && self.mc3.core.is_some() {
            if self.mc3.meta.len() > 1_000 { self.mc3.meta.clear(); }
            self.mc3.meta.insert(*mint, m.clone());
        }
        m
    }
    #[cfg(test)]
    pub(super) fn mc3_meta_put(&mut self, m: Pk, v: (String, String, String)) { self.mc3.meta.insert(m, v); }
}
fn n_fills(n: &Cnt) -> u64 { n.fills }
use std::collections::BTreeMap;

#[cfg(test)]
#[path = "dip87_mc3_tests.rs"]
mod dip87_mc3_tests;
#[cfg(test)]
#[path = "dip88_mc3paper_tests.rs"]
mod dip88_mc3paper_tests;
