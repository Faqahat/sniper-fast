// =====================================================================================================================
// dip67 GRAD-DUMP (GD) (owner 7 Dec 2026: "create a build log, live prepare for PumpSwap pool"). Spec:
// ~/sniper-studies/sniper-sssss-1207/DESIGN.md. The pure parts (events, pool math, builders, the fleet bags, the trigger, the paper) are
// src/gd.rs; the tape replay src/bin/gd_replay.rs drives the same core.
//
// WHAT IT DOES: the fleet wallets (sssssDdM, ssssswdk; key gd_wallets) dump their curve bag on the new PumpSwap pool 0-3 slots after a
// graduation. GD follows each fleet-bag mint's pool from its CreatePool (a migration tx), and on a fleet wallet's pool SELL at most
// gd_max_ds slots after the pool's first trade (both wallets holding: the later sell), the bag >= gd_min_sell SOL, a standard curve:
// log: the trigger + its paper (rows pre / same slot +30, +110 / next slot 0, 100, 250; marks +10 / +50 / +100 / +400 slots);
// live: ONE buy (buy_exact_quote_in gd_size, min out = what the size buys at his post-sell price x gd_cap) in two copies (gd_lanes:
// a tipped one and a cheap one), each with the Lighthouse slot deadline his sell slot + gd_late_slots and the NON-idempotent create
// of our token account (the second copy to land fails: never two fills). Exit: sell everything at his sell slot + gd_exit_slots
// (no stop, no trail); the reserve guard sells at once when the pool's real quote reserve falls gd_reserve_drop below our entry.
//
// GD'S OWN FEED: the engine's executed feed follows pump only. GD opens ITS OWN transaction stream (the url / token of the run's first
// enabled yellowstone-tx [[feed]], account_include = PumpSwap, processed, failed txs too) on a thread of its own, the first time its
// mode leaves off; its filter forwards only our txs, the fleet's, migrations' CreatePools and trades on pools created by a migration in
// the last 3,000 slots (or holding a GD position). Nothing of it exists while "gd" is absent / off: a run without the key is dip65.
//
// HOT KEYS (the ledger control file, its own reader every ~10 s on the mtime; absent = the default; a bad value: the old one stays +
// presend_live_ledger_mode {ok: false, key, err, dip67: true} + "PRESEND LIVE LEDGER MODES dip67: "<key>" REFUSED (<why>)"):
//   "gd": off | log | live      absent = off. live at the run's FIRST read is HELD at log (write "log", then "live"). live is refused
//                               in a dry run. A budget sends live back to log by itself and holds it (released when "gd" reads
//                               something else, then "live" again)
//   gd_size 0.1 (SOL, 0.001..1.0)   gd_exit_slots 100 (1..2000)   gd_wallets [DdM, wdk] (1..16 base58)   gd_cap 1.05 (1.0..1.5)
//   gd_max_ds 6 (0..30)   gd_min_sell 1.0 (SOL)   gd_late_slots 1 (0..8)   gd_max_open 2 (1..8)   gd_reserve_drop 0.30 (0.05..0.95)
//   gd_lanes [{"lane": "speedlanding-ps", "cu_price": 100000}, {"lane": "helius-ps", "cu_price": 1000}] (1..4; "tip": lamports overrides
//   the path's tip, 0 = none)   gd_sell_lanes (absent = gd_lanes)   gd_cu_limit 180000   gd_sell_slip 0.25 (0.01..0.9)
//   BUDGETS: gd_max_fills 100   gd_fee_cap 0.05 (failed-tx fees, SOL, run)   gd_loss_cap 0.15 (realized loss, SOL, run)
//   gd_sell_fail_max 3 (sells not landed OK within 2 slots, run)   gd_day_fills 60   gd_day_loss 0.5   gd_day_fee 0.15 (PKT day)
// RECORDS: gd_ctl / presend_live_ledger_mode (dip67), gd_feed, gd_global, gd_arm, gd_grad, gd_trigger, gd_paper, gd_mark, gd_try_land,
// gd_fill, gd_exit, gd_sell_land, gd_position, gd_budget, gd_status (every minute, + the line "GD status: ..."), run_end.dip67.
// =====================================================================================================================
use super::*;
use super::ps52_predl7::Mode;
use super::ps55_mh1::Kv;
use arbx::feeds::grpc::GdTx;
use arbx::gd::{self, PoolSt};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// the run's executed-feed config GD borrows its url / token from (dipmode sets it: the first enabled yellowstone-tx [[feed]])
pub static GD_FEED: OnceLock<arbx::config::Feed> = OnceLock::new();

pub const K_MODE: &str = "gd";
pub const KEYS: [&str; 22] = ["gd", "gd_size", "gd_exit_slots", "gd_wallets", "gd_cap", "gd_max_ds", "gd_min_sell", "gd_late_slots", "gd_max_open", "gd_reserve_drop", "gd_lanes",
    "gd_sell_lanes", "gd_cu_limit", "gd_sell_slip", "gd_max_fills", "gd_fee_cap", "gd_loss_cap", "gd_sell_fail_max", "gd_day_fills", "gd_day_loss", "gd_day_fee", "gd_min_vsol"];
pub const CTL_EVERY: Duration = Duration::from_secs(10);
pub const STATUS_EVERY: Duration = Duration::from_secs(60);
/// pools a migration created are forwarded by the feed thread this long (slots)
pub const FEED_POOL_SLOTS: u64 = 3_000;
const SELL_CU: u32 = 140_000;
const MAX_SELL_TRIES: u32 = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Lane { pub lane: String, pub tip: Option<u64>, pub cu_price: u64 }
impl Lane {
    pub(super) fn json(&self) -> serde_json::Value { let mut j = serde_json::json!({"lane": self.lane, "cu_price": self.cu_price}); if let Some(t) = self.tip { j["tip"] = t.into(); } j }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub size: u64, pub exit_slots: u64, pub wallets: Vec<Pk>, pub cap: f64, pub max_ds: u64, pub min_sell: u64, pub late: u64, pub max_open: usize, pub reserve_drop: f64,
    pub lanes: Vec<Lane>, pub sell_lanes: Option<Vec<Lane>>, pub cu_limit: u32, pub slip: f64,
    pub max_fills: u64, pub fee_cap: u64, pub loss_cap: u64, pub sell_fail_max: u32, pub day_fills: u64, pub day_loss: u64, pub day_fee: u64, pub min_vsol: u64,
}
impl Default for Keys {
    fn default() -> Keys {
        Keys { size: 100_000_000, exit_slots: 100, wallets: gd::FLEET.iter().map(|s| arbx::tx::pk(s)).collect(), cap: 1.05, max_ds: 6, min_sell: 1_000_000_000, late: 1, max_open: 2,
            reserve_drop: 0.30, lanes: vec![Lane { lane: "speedlanding-ps".into(), tip: None, cu_price: 100_000 }, Lane { lane: "helius-ps".into(), tip: None, cu_price: 1_000 }],
            sell_lanes: None, cu_limit: 180_000, slip: 0.25, max_fills: 100, fee_cap: 50_000_000, loss_cap: 150_000_000, sell_fail_max: 3, day_fills: 60, day_loss: 500_000_000,
            day_fee: 150_000_000, min_vsol: 105_000_000_000 }
    }
}
fn sol_j(l: u64) -> serde_json::Value { serde_json::json!((l as f64 / 1e9 * 1e9).round() / 1e9) }
impl Keys {
    pub fn params(&self) -> gd::Params {
        gd::Params { fleet: self.wallets.clone(), max_ds: self.max_ds, min_sell: self.min_sell, min_vsol: self.min_vsol, cap: self.cap, size: self.size, exit_slots: self.exit_slots,
            reserve_drop: self.reserve_drop, ..gd::Params::default() }
    }
    pub fn sell_lanes(&self) -> &[Lane] { self.sell_lanes.as_deref().unwrap_or(&self.lanes) }
    /// every key's value in force (KEYS' order, "gd" left out)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        vec![("gd_size", sol_j(self.size)), ("gd_exit_slots", self.exit_slots.into()), ("gd_wallets", serde_json::json!(self.wallets.iter().map(b58).collect::<Vec<_>>())),
            ("gd_cap", self.cap.into()), ("gd_max_ds", self.max_ds.into()), ("gd_min_sell", sol_j(self.min_sell)), ("gd_late_slots", self.late.into()), ("gd_max_open", self.max_open.into()),
            ("gd_reserve_drop", self.reserve_drop.into()), ("gd_lanes", serde_json::json!(self.lanes.iter().map(Lane::json).collect::<Vec<_>>())),
            ("gd_sell_lanes", self.sell_lanes.as_ref().map_or(serde_json::Value::Null, |v| serde_json::json!(v.iter().map(Lane::json).collect::<Vec<_>>()))), ("gd_cu_limit", self.cu_limit.into()),
            ("gd_sell_slip", self.slip.into()), ("gd_max_fills", self.max_fills.into()), ("gd_fee_cap", sol_j(self.fee_cap)), ("gd_loss_cap", sol_j(self.loss_cap)),
            ("gd_sell_fail_max", self.sell_fail_max.into()), ("gd_day_fills", self.day_fills.into()), ("gd_day_loss", sol_j(self.day_loss)), ("gd_day_fee", sol_j(self.day_fee)),
            ("gd_min_vsol", sol_j(self.min_vsol))]
    }
}

fn lam(x: &serde_json::Value, lo: f64, hi: f64) -> Result<u64, String> {
    x.as_f64().filter(|v| *v >= lo && *v <= hi).map(|v| (v * 1e9).round() as u64).ok_or_else(|| format!("SOL {lo}..{hi}"))
}
fn int(x: &serde_json::Value, lo: u64, hi: u64) -> Result<u64, String> { x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}")) }
fn flt(x: &serde_json::Value, lo: f64, hi: f64) -> Result<f64, String> { x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}")) }
pub(super) fn lanes_of(x: &serde_json::Value) -> Result<Vec<Lane>, String> {
    const W: &str = "a list of 1..4 {\"lane\": name, \"cu_price\": micro-lamports 0..10000000, \"tip\": lamports 0..10000000 (optional)}";
    let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= 4).ok_or(W)?;
    a.iter().map(|l| {
        let lane = l["lane"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or(W)?.to_string();
        let cu_price = match l.get("cu_price") { None => 1_000, Some(v) => v.as_u64().filter(|v| *v <= 10_000_000).ok_or(W)? };
        let tip = match l.get("tip") { None | Some(serde_json::Value::Null) => None, Some(v) => Some(v.as_u64().filter(|v| *v <= 10_000_000).ok_or(W)?) };
        Ok(Lane { lane, tip, cu_price })
    }).collect()
}
/// one key into `k` (Err: refused, `k` unchanged for it)
fn set_key(k: &mut Keys, key: &str, x: &serde_json::Value) -> Result<(), String> {
    match key {
        "gd_size" => k.size = lam(x, 0.001, 1.0)?,
        "gd_exit_slots" => k.exit_slots = int(x, 1, 2_000)?,
        "gd_wallets" => {
            const W: &str = "a list of 1..16 base58 wallets";
            let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= 16).ok_or(W)?;
            k.wallets = a.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect::<Result<_, _>>()?;
        }
        "gd_cap" => k.cap = flt(x, 1.0, 1.5)?,
        "gd_max_ds" => k.max_ds = int(x, 0, 30)?,
        "gd_min_sell" => k.min_sell = lam(x, 0.0, 100.0)?,
        "gd_late_slots" => k.late = int(x, 0, 8)?,
        "gd_max_open" => k.max_open = int(x, 1, 8)? as usize,
        "gd_reserve_drop" => k.reserve_drop = flt(x, 0.05, 0.95)?,
        "gd_lanes" => k.lanes = lanes_of(x)?,
        "gd_sell_lanes" => k.sell_lanes = Some(lanes_of(x)?),
        "gd_cu_limit" => k.cu_limit = int(x, 120_000, 400_000)? as u32,
        "gd_sell_slip" => k.slip = flt(x, 0.01, 0.9)?,
        "gd_max_fills" => k.max_fills = int(x, 1, 100_000)?,
        "gd_fee_cap" => k.fee_cap = lam(x, 0.001, 10.0)?,
        "gd_loss_cap" => k.loss_cap = lam(x, 0.001, 50.0)?,
        "gd_sell_fail_max" => k.sell_fail_max = int(x, 1, 50)? as u32,
        "gd_day_fills" => k.day_fills = int(x, 1, 100_000)?,
        "gd_day_loss" => k.day_loss = lam(x, 0.001, 50.0)?,
        "gd_day_fee" => k.day_fee = lam(x, 0.001, 10.0)?,
        "gd_min_vsol" => k.min_vsol = lam(x, 0.0, 200.0)?,
        _ => return Err("unknown gd key".into()),
    }
    Ok(())
}
/// one key's value copied from `src` (a refused key keeps the old value)
fn copy_key(dst: &mut Keys, src: &Keys, key: &str) {
    let mut d2 = dst.clone();
    let st = src.state();
    if let Some((_, v)) = st.iter().find(|(k, _)| *k == key) {
        if key == "gd_sell_lanes" { d2.sell_lanes = src.sell_lanes.clone(); }
        else if key == "gd_wallets" { d2.wallets = src.wallets.clone(); }
        else if key == "gd_lanes" { d2.lanes = src.lanes.clone(); }
        else if matches!(key, "gd_size" | "gd_min_sell" | "gd_fee_cap" | "gd_loss_cap" | "gd_day_loss" | "gd_day_fee" | "gd_min_vsol") {
            let l = match key { "gd_size" => src.size, "gd_min_sell" => src.min_sell, "gd_fee_cap" => src.fee_cap, "gd_loss_cap" => src.loss_cap, "gd_day_loss" => src.day_loss,
                "gd_day_fee" => src.day_fee, _ => src.min_vsol };
            match key { "gd_size" => d2.size = l, "gd_min_sell" => d2.min_sell = l, "gd_fee_cap" => d2.fee_cap = l, "gd_loss_cap" => d2.loss_cap = l, "gd_day_loss" => d2.day_loss = l,
                "gd_day_fee" => d2.day_fee = l, _ => d2.min_vsol = l }
        } else { let _ = set_key(&mut d2, key, v); }
    }
    *dst = d2;
}

/// the control file's dip67 keys (pure). Err: not a JSON object (nothing changes)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<Mode>, pub keys: Keys, pub errs: Vec<(String, String)>, pub any: bool, pub present: Vec<&'static str> }

/// parse the file into the keys it asks for, starting from `cur` for refused keys (absent = default, bad = `cur`'s)
pub fn ctl_parse(b: &[u8], cur: &Keys) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mut k = Keys::default();
    let mut present = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"gd\": {x} (off | log | live)"))); Kv::Bad } },
    };
    for key in KEYS.iter().skip(1) {
        let Some(x) = o.get(*key).filter(|x| !x.is_null()) else { continue };
        present.push(*key);
        if let Err(want) = set_key(&mut k, key, x) { errs.push((key.to_string(), format!("\"{key}\": {x} ({want})"))); copy_key(&mut k, cur, key); }
    }
    // a misspelled gd_* key is refused aloud
    for key in o.keys().filter(|k| k.starts_with("gd_") && !KEYS.contains(&k.as_str())) { errs.push((key.clone(), format!("\"{key}\": unknown gd key"))); }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("gd_"));
    Ok(Ctl { mode, keys: k, errs, any, present })
}

/// the feed thread's shared part
pub struct FeedSh {
    pub stop: AtomicBool, pub keep: Mutex<FxHashSet<Pk>>, pub fleet: Mutex<Vec<Pk>>, pub user: Pk,
    pub rx: AtomicU64, pub fwd: AtomicU64, pub drop: AtomicU64, pub conns: AtomicU64, pub errs: AtomicU64, pub last_rx: AtomicU64, pub last_err: Mutex<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyK { Buy, Sell }
#[derive(Clone, Debug)]
pub struct CopyT { pub id: u64, pub kind: CopyK, pub n: u32, pub copy: u8, pub lane: String, pub sig: [u8; 64], pub tip: u64, pub fee: u64, pub send_slot: u64, pub deadline: u64,
    pub pool: Pk, pub t_send: u64, pub roles: [Option<u8>; 3], pub done: bool, pub rpc_asked: bool }

#[derive(Clone, Debug)]
pub struct GPos {
    pub id: u64, pub mint: Pk, pub pool: Pk, pub keys: gd::PoolKeys, pub his: gd::Pos, pub exit_at: u64, pub t_fire: Instant,
    pub filled: bool, pub fill: Option<(u64, u32)>, pub tokens: u64, pub sol_in: u64, pub entry_quote: u64, pub entry_p: f64,
    pub costs: u64, pub failed_fees: u64, pub exit: Option<(&'static str, u64)>, pub sell_tries: u32, pub sell_fail: u32, pub sold: Option<(u64, u32, u64)>, pub base_closed: bool,
    pub copies_open: u32, pub last_sell_slot: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Cnt67 {
    pub triggers: u64, pub pass: u64, pub would: u64, pub fires: u64, pub copies: u64, pub landed: u64, pub fills: u64, pub not_sent: BTreeMap<&'static str, u64>,
    pub res: BTreeMap<String, u64>, pub same_slot: u64, pub tx_behind: Vec<u64>, pub slots_after: Vec<u64>,
    pub exits: BTreeMap<&'static str, u64>, pub sells: u64, pub sell_ok: u64, pub sell_fail: u64, pub positions: u64, pub wins: u64,
    pub realized: i64, pub fees_failed: u64, pub costs: u64, pub papers: u64,
    /// paper sums at 1 SOL / the size, row -> (fills, sum at +exit_slots mark (x100), sum at the size)
    pub paper: BTreeMap<String, (u64, f64, f64)>, pub recs: BTreeMap<String, u64>,
}

/// GD's state (PsLive's; nothing runs while "gd" was never in the control file)
pub struct Gd67 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub held: bool, pub mode: Mode, pub k: Keys, pub budget: Option<&'static str>,
    pub core: Option<gd::Core>,
    pub rx: Option<crossbeam_channel::Receiver<GdTx>>, pub feed: Option<Arc<FeedSh>>, pub feed_err: Option<String>,
    pub rc: gd::Recipients, pub rc_src: &'static str, rc_ans: Option<Arc<Mutex<Option<Result<gd::Recipients, String>>>>>,
    pub pend: FxHashMap<[u8; 64], CopyT>, pub pos: FxHashMap<Pk, GPos>, pub closed: Vec<GPos>,
    rpc_ans: Arc<Mutex<Vec<([u8; 64], Option<(u64, bool)>, Option<u64>)>>>,
    pub n: Cnt67, pub day: (u64, u64, i64, u64),
    last_status: Option<Instant>, last_slot: u64,
    pub ctl_changes: u64, pub ctl_errors: u64,
    /// tests: the signed copies instead of a send (lane, raw); the paths to resolve lanes from
    pub test_sent: Option<Vec<(String, Vec<u8>)>>, pub test_paths: Option<Arc<send::Paths>>, pub test_slot: Option<u64>,
}
impl Default for Gd67 {
    fn default() -> Gd67 {
        Gd67 { ctl: None, used: false, first_done: false, held: false, mode: Mode::Off, k: Keys::default(), budget: None, core: None, rx: None, feed: None, feed_err: None,
            rc: gd::Recipients::default(), rc_src: "builtin", rc_ans: None, pend: FxHashMap::default(), pos: FxHashMap::default(), closed: Vec::new(),
            rpc_ans: Arc::new(Mutex::new(Vec::new())), n: Cnt67::default(), day: (0, 0, 0, 0), last_status: None, last_slot: 0, ctl_changes: 0, ctl_errors: 0,
            test_sent: None, test_paths: None, test_slot: None }
    }
}
impl Gd67 {
    pub fn new(ctl: Option<String>) -> Gd67 { Gd67 { ctl: ctl.map(|p| (p, None, Instant::now())), ..Default::default() } }
    #[inline]
    pub fn on(&self) -> bool { self.core.is_some() }
    pub fn idle(&self) -> bool { self.pos.is_empty() && self.pend.values().all(|c| c.done) }
    /// the meaning of the modes now (a change line's end)
    pub fn meaning(&self) -> String {
        let l = |v: &[Lane]| v.iter().map(|x| format!("{}{}@{}", x.lane, x.tip.map(|t| format!(" tip {t}")).unwrap_or_default(), x.cu_price)).collect::<Vec<_>>().join(" + ");
        match self.mode {
            Mode::Off => "GD OFF: nothing followed, no feed".into(),
            m => format!("GD {}{}{}: fleet {} | trigger: a fleet pool sell <= {} slots after the pool's first trade, bag >= {:.2} SOL (both holding: the later sell) | {} | exit his sell slot + {} (reserve guard -{:.0}%) | budgets: fills {} fee {:.3} loss {:.3} sell fails {} | day fills {} loss {:.3} fee {:.3}",
                m.s().to_uppercase(), if self.held { " [live HELD]" } else { "" }, self.budget.map(|b| format!(" [BUDGET {b}: held at log]")).unwrap_or_default(),
                self.k.wallets.iter().map(|w| b58(w).chars().take(8).collect::<String>()).collect::<Vec<_>>().join(","), self.k.max_ds, self.k.min_sell as f64 / 1e9,
                if m == Mode::Live { format!("LIVE: buy {:.3} SOL at <= his post-sell price x {} landing by his slot + {}, copies {} (sells {})", self.k.size as f64 / 1e9, self.k.cap, self.k.late, l(&self.k.lanes), l(self.k.sell_lanes())) }
                else { "LOG: triggers + paper, nothing sent".into() },
                self.k.exit_slots, self.k.reserve_drop * 100.0, self.k.max_fills, self.k.fee_cap as f64 / 1e9, self.k.loss_cap as f64 / 1e9, self.k.sell_fail_max, self.k.day_fills,
                self.k.day_loss as f64 / 1e9, self.k.day_fee as f64 / 1e9),
        }
    }
}

fn pkt_day(ns: u64) -> u64 { (ns / 1_000_000_000 + 5 * 3600) / 86_400 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn med(v: &[u64]) -> Option<u64> { if v.is_empty() { None } else { let mut s = v.to_vec(); s.sort_unstable(); Some(s[s.len() / 2]) } }

impl PsLive {
    pub(super) fn gd67_start(&mut self) {
        self.gd67 = Gd67::new(self.cfg.ledger_ctl.clone());
        self.gd67_ctl_check(true);
    }

    fn gd67_rec(&mut self, r: serde_json::Value) {
        if let Some(e) = r["ev"].as_str() { *self.gd67.n.recs.entry(e.to_string()).or_default() += 1; }
        self.rec(r);
    }

    /// the control file (every ~10 s on its mtime; `force`: now)
    pub(super) fn gd67_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.gd67.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.gd67.ctl.as_mut() { c.2 = Instant::now(); }
        if !(force || mt != mt0) { return; }
        if let Some(c) = self.gd67.ctl.as_mut() { c.1 = mt; }
        let cur = self.gd67.k.clone();
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, &cur), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", &cur), Err(e) => Err(e.to_string()) };
        self.gd67_apply(got, &path);
    }

    /// apply the keys: the HOLD, the budget latch, refusals, the change record / line; then follow the mode (core + feed on / off)
    pub(super) fn gd67_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.gd67.first_done;
        self.gd67.first_done = true;
        // silent until a gd key is in the file; "used" (status, run_end part) once the mode first left off
        if !c.any && !self.gd67.used { return; }
        let now = arbx::feeds::clock::now_ns();
        for (k, e) in &c.errs {
            self.gd67.ctl_errors += 1;
            self.gd67_rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip67": true, "t": now}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip67: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was_mode = self.gd67.mode;
        let was = self.gd67.k.state();
        let mut mode = match c.mode { Kv::Absent => Mode::Off, Kv::Val(m) => m, Kv::Bad => self.gd67.mode };
        match c.mode {
            Kv::Val(Mode::Live) => { if first { self.gd67.held = true; } if self.gd67.held { mode = Mode::Log; } }
            Kv::Bad => {}
            _ => { self.gd67.held = false; self.gd67.budget = None; }
        }
        if first && c.mode == Kv::Val(Mode::Live) {
            self.gd67_rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "held", "kept": "log", "path": path, "dip67": true, "t": now}));
            self.line("  PRESEND LIVE LEDGER MODES dip67: \"gd\" is HELD (present at the first read): \"live\" stays at log until the key reads something else (write \"log\", then \"live\")".into());
        }
        if mode == Mode::Live && self.cfg.dry {
            mode = Mode::Log;
            self.gd67_rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": K_MODE, "err": "a dry run sends nothing", "kept": "log", "path": path, "dip67": true, "t": now}));
            self.line("  PRESEND LIVE LEDGER MODES dip67: \"gd\" \"live\" REFUSED (a dry run sends nothing): log".into());
        }
        if mode == Mode::Live && self.gd67.budget.is_some() { mode = Mode::Log; }
        self.gd67.mode = mode;
        if mode != Mode::Off { self.gd67.used = true; }
        self.gd67.k = c.keys;
        let now_s = self.gd67.k.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() || was_mode != mode {
            self.gd67.ctl_changes += 1;
            let mut obj: serde_json::Map<String, serde_json::Value> = ch.iter().map(|i| (now_s[*i].0.to_string(), now_s[*i].1.clone())).collect();
            let mut wobj: serde_json::Map<String, serde_json::Value> = ch.iter().map(|i| (was[*i].0.to_string(), was[*i].1.clone())).collect();
            let mut what: Vec<String> = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect();
            if was_mode != mode { obj.insert(K_MODE.into(), mode.s().into()); wobj.insert(K_MODE.into(), was_mode.s().into()); what.insert(0, format!("gd \"{}\" -> \"{}\"", was_mode.s(), mode.s())); }
            self.gd67_rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip67": obj, "was": {"dip67": wobj}, "path": path, "t": now}));
            let m = self.gd67.meaning();
            self.line(format!("  PRESEND LIVE LEDGER MODES dip67: {} ({path}) | {m}", what.join(", ")));
        }
        // follow the mode
        if mode != Mode::Off {
            match self.gd67.core.as_mut() { Some(c) => c.p = self.gd67.k.params(), None => { self.gd67.core = Some(gd::Core::new(self.gd67.k.params())); } }
            if let Some(f) = self.gd67.feed.as_ref() { *f.fleet.lock().unwrap_or_else(|e| e.into_inner()) = self.gd67.k.wallets.clone(); }
            if self.gd67.feed.is_none() { self.gd67_feed_start(); }
        } else if self.gd67.core.is_some() && self.gd67.pos.is_empty() {
            self.gd67.core = None;
            if let Some(f) = self.gd67.feed.take() { f.stop.store(true, Ordering::SeqCst); }
            self.gd67.rx = None;
            self.gd67_rec(serde_json::json!({"ev": "gd_feed", "ok": true, "what": "stopped", "t": now}));
        }
    }

    /// GD's own PumpSwap transaction stream (the first time the mode leaves off) and the GlobalConfig read (off the loop)
    fn gd67_feed_start(&mut self) {
        let now = arbx::feeds::clock::now_ns();
        let sh = Arc::new(FeedSh { stop: AtomicBool::new(false), keep: Mutex::new(FxHashSet::default()), fleet: Mutex::new(self.gd67.k.wallets.clone()), user: self.user,
            rx: AtomicU64::new(0), fwd: AtomicU64::new(0), drop: AtomicU64::new(0), conns: AtomicU64::new(0), errs: AtomicU64::new(0), last_rx: AtomicU64::new(0), last_err: Mutex::new(String::new()) });
        let (tx, rx) = crossbeam_channel::bounded::<GdTx>(65_536);
        self.gd67.rx = Some(rx);
        self.gd67.feed = Some(sh.clone());
        let Some(f) = GD_FEED.get().cloned() else {
            self.gd67.feed_err = Some("no yellowstone-tx feed in the run's config".into());
            self.gd67_rec(serde_json::json!({"ev": "gd_feed", "ok": false, "err": "no yellowstone-tx feed in the run's config: GD sees no PumpSwap trade", "t": now}));
            self.line("  GD FEED: NONE (no yellowstone-tx [[feed]] in the run's config): GD sees no PumpSwap trade".into());
            return;
        };
        let url = f.url.clone().unwrap_or_default();
        let token = match f.token() { Ok(t) => t, Err(e) => { self.gd67.feed_err = Some(redact(&format!("{e:#}"))); None } };
        let header = f.token_header.clone();
        let name = f.name.clone();
        let sh2 = sh.clone();
        let spawned = std::thread::Builder::new().name("gd-feed".into()).spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            let include = vec![b58(&gd::PUMPSWAP)];
            let mut recent: FxHashMap<Pk, u64> = FxHashMap::default();
            let mut swept = 0u64;
            while !sh2.stop.load(Ordering::SeqCst) {
                sh2.conns.fetch_add(1, Ordering::Relaxed);
                let r = rt.block_on(arbx::feeds::grpc::gd_once(&url, token.as_deref(), header.as_deref(), include.clone(), &mut |x: GdTx| {
                    if sh2.stop.load(Ordering::Relaxed) { return false; }
                    sh2.rx.fetch_add(1, Ordering::Relaxed);
                    sh2.last_rx.store(x.t, Ordering::Relaxed);
                    let mut fwd = x.signer == sh2.user || sh2.fleet.lock().unwrap_or_else(|e| e.into_inner()).contains(&x.signer);
                    for e in &x.evs {
                        if e.len() < 8 { continue; }
                        if e[..8] == gd::EV_CREATE_POOL {
                            if let (true, Some(gd::Ev::Create(c))) = (x.pump, gd::decode(e)) { if c.quote_mint == *gd::WSOL { recent.insert(c.pool, x.slot); fwd = true; } }
                        } else if (e[..8] == gd::EV_BUY || e[..8] == gd::EV_SELL) && e.len() >= 8 + 144 {
                            let pool: Pk = e[8 + 112..8 + 144].try_into().unwrap();
                            if recent.contains_key(&pool) || sh2.keep.lock().unwrap_or_else(|e| e.into_inner()).contains(&pool) { fwd = true; }
                        }
                    }
                    if x.slot > swept + 64 { swept = x.slot; recent.retain(|_, s| x.slot < *s + FEED_POOL_SLOTS); }
                    if fwd { if tx.try_send(x).is_ok() { sh2.fwd.fetch_add(1, Ordering::Relaxed); } else { sh2.drop.fetch_add(1, Ordering::Relaxed); } }
                    true
                }));
                if let Err(e) = r { sh2.errs.fetch_add(1, Ordering::Relaxed); *sh2.last_err.lock().unwrap_or_else(|e| e.into_inner()) = redact(&format!("{e:#}")).chars().take(200).collect(); }
                if sh2.stop.load(Ordering::SeqCst) { break; }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        let ok = spawned.is_ok();
        self.gd67_rec(serde_json::json!({"ev": "gd_feed", "ok": ok, "what": "started", "feed": name, "include": "PumpSwap", "err": self.gd67.feed_err, "t": now}));
        self.line(format!("  GD FEED: its own PumpSwap stream on {name}'s endpoint {} (our txs, the fleet's, migrations' pools for {FEED_POOL_SLOTS} slots)", if ok { "started" } else { "FAILED TO START" }));
        // GlobalConfig's fee recipients (one RPC read, off the loop; the built-in lists until it answers)
        if self.q.is_none() {
            let ans: Arc<Mutex<Option<Result<gd::Recipients, String>>>> = Arc::new(Mutex::new(None));
            self.gd67.rc_ans = Some(ans.clone());
            let rpc = self.rpc.clone();
            tokio::spawn(async move {
                let r = match rpc.accounts(&[*gd::GLOBAL_CONFIG]).await {
                    Ok((_, v)) => v.into_iter().next().flatten().and_then(|a| gd::Recipients::from_global(&a.data)).ok_or_else(|| "GlobalConfig unreadable".to_string()),
                    Err(e) => Err(redact(&format!("{e:#}")).chars().take(160).collect()),
                };
                *ans.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            });
        }
    }

    /// ONE EXECUTED PUMP TX (on_exec): its curve trades into the fleet bags (nothing with GD off: one branch)
    #[inline]
    pub(super) fn gd67_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo) {
        let Some(core) = self.gd67.core.as_mut() else { return };
        if !x.ok { return; }
        let mut outs = Vec::new();
        for e in &x.trades { let o = core.curve_trade(&e.mint, &e.user, e.buy, e.tok, e.vsol, e.vtok, a.slot); if !o.is_empty() { outs.extend(o); } }
        self.gd67_keep();
        if !outs.is_empty() { self.gd67_outs(outs, 0); }
        self.gd67_drain(a.slot);
    }

    /// the feed thread's transactions (every arrival / executed tx / tick; nothing with GD off)
    #[inline]
    pub(super) fn gd67_drain(&mut self, slot_now: u64) {
        if self.gd67.rx.is_none() { return; }
        for _ in 0..512 {
            let Some(x) = self.gd67.rx.as_ref().and_then(|r| r.try_recv().ok()) else { break };
            self.gd67_tx(x, slot_now);
        }
    }

    /// ONE PumpSwap TX from GD's feed (or a test): ours -> its landing; its events -> the core (graduations, pool state, triggers)
    pub(super) fn gd67_tx(&mut self, x: GdTx, slot_now: u64) {
        if self.gd67.core.is_none() { return; }
        if x.signer == self.user { self.gd67_own(&x); }
        if !x.ok { return; }
        let pos: gd::Pos = (x.slot, x.idx as u32);
        let mut outs = Vec::new();
        let mut guards: Vec<Pk> = Vec::new();
        // dip70a PAPER: the followed pools' trades for the paper thread (nothing while paper is off: one relaxed load)
        let paper = super::ps70_paper::on();
        let mut ptr: Vec<(Pk, Pk, bool, u64, u64, u64, u64)> = Vec::new();
        for raw in &x.evs {
            let Some(ev) = gd::decode(raw) else { continue };
            let core = self.gd67.core.as_mut().unwrap();
            match ev {
                gd::Ev::Create(cp) => {
                    let base_prog = if x.keys.contains(&pda::ata(&cp.pool, &cp.base_mint, &pda::TOKEN_2022)) { *pda::TOKEN_2022 } else if x.keys.contains(&pda::ata(&cp.pool, &cp.base_mint, &pda::TOKEN_PROGRAM)) { *pda::TOKEN_PROGRAM } else { *pda::TOKEN_2022 };
                    if core.mints.contains_key(&cp.base_mint) { outs.extend(core.create_pool(pos, &cp, x.pump, base_prog)); }
                }
                gd::Ev::Pool(e) => {
                    outs.extend(core.pool_event(pos, &x.sig, &e));
                    if paper { if let Some(g) = core.grads.get(&e.pool) {
                        let sol = if e.buy && e.exact_in() { e.user_quote } else { e.quote };
                        ptr.push((g.mint, e.user, e.buy, sol, e.base, g.st.quote.saturating_add(g.st.vq), g.st.base));
                    } }
                    if self.gd67.pos.contains_key(&e.pool) { guards.push(e.pool); }
                }
            }
        }
        self.gd67_keep();
        if paper { super::ps70_paper::pool_trades(x.slot, x.idx, x.t, ptr); }
        if !outs.is_empty() { self.gd67_outs(outs, x.t); }
        for pl in guards { self.gd67_guard(&pl, slot_now); }
    }

    /// the pools the core newly follows -> the feed thread's filter (a pool followed from its curve's completion has no CreatePool the
    /// thread saw); pools no longer followed nor held leave it (every 64 slots, gd67_tick)
    fn gd67_keep(&mut self) {
        let Some(core) = self.gd67.core.as_mut() else { return };
        if core.new_pools.is_empty() { return; }
        let v = std::mem::take(&mut core.new_pools);
        if let Some(f) = self.gd67.feed.as_ref() { f.keep.lock().unwrap_or_else(|e| e.into_inner()).extend(v); }
    }

    /// the core's outputs: records (paper sums, marks counted) and triggers
    fn gd67_outs(&mut self, outs: Vec<gd::Out>, t_rx: u64) {
        for o in outs {
            match o {
                gd::Out::Rec(r) => {
                    if r["ev"] == "gd_paper" { self.gd67_paper_sum(&r); }
                    if r["ev"] == "gd_trigger" { self.gd67.n.triggers += 1; }
                    self.gd67_rec(r);
                }
                gd::Out::Trig(t) => self.gd67_trigger(*t, t_rx),
            }
        }
    }

    fn gd67_paper_sum(&mut self, r: &serde_json::Value) {
        self.gd67.n.papers += 1;
        let h = format!("x{}", if gd::MARKS.contains(&self.gd67.k.exit_slots) { self.gd67.k.exit_slots } else { 100 });
        for row in r["rows"].as_array().into_iter().flatten() {
            if row["fill"] != true { continue; }
            let e = self.gd67.n.paper.entry(row["row"].as_str().unwrap_or("?").to_string()).or_default();
            e.0 += 1; e.1 += row["pnl1"][&h].as_f64().unwrap_or(0.0); e.2 += row["pnl"][&h].as_f64().unwrap_or(0.0);
        }
    }

    /// A TRIGGER: the record with the decision; live + every gate passed -> the buy's two copies
    fn gd67_trigger(&mut self, t: gd::Trig, t_rx: u64) {
        let mut rec = t.rec.clone();
        let mode = self.gd67.mode;
        rec["mode"] = mode.s().into();
        rec["t"] = t_rx.into();
        if !t.pass { self.gd67_rec(rec); return; }
        self.gd67.n.pass += 1;
        let cur = self.gd67.test_slot.unwrap_or_else(|| self.sh.cur_slot());
        let open = self.gd67.pos.len();
        // the arm's gates (log: would_fire = these pass); then live's own
        let why: Option<&'static str> = if self.gd67.pos.contains_key(&t.pool) { Some("pool_open") }
            else if self.pos.contains_key(&t.mint) || self.atas.contains_key(&t.mint) { Some("ours_open") }
            else if mode != Mode::Live { None }
            else if open >= self.gd67.k.max_open { Some("max_open") }
            else if matches!(self.stopped, Some("run_end") | Some("run_stopping") | Some("kill_switch")) || DIP_NO_FIRE.load(Ordering::Relaxed) || fires_paused() { Some("stopped") }
            else if self.gd67.k.size > arg("--max-sol").and_then(|s| s.parse::<f64>().ok()).map_or(u64::MAX, |m| (m * 1e9) as u64) { Some("size_cap") }
            else if cur > t.pos.0 + self.gd67.k.late { Some("late") }
            else if { let b = ACCT.bal.load(Ordering::SeqCst); b > 0 && b < self.gd67.k.size + 30_000_000 + ACCT.reserved.load(Ordering::SeqCst) } { Some("balance") }
            else if self.gd67.feed.as_ref().is_some_and(|f| f.last_rx.load(Ordering::Relaxed) > 0 && arbx::feeds::clock::now_ns().saturating_sub(f.last_rx.load(Ordering::Relaxed)) > 5_000_000_000) && self.gd67.test_sent.is_none() { Some("feed_stale") }
            else { None };
        rec["would_fire"] = (why.is_none()).into();
        rec["open"] = open.into();
        if why.is_none() { self.gd67.n.would += 1; }
        if mode != Mode::Live || why.is_some() {
            let w = why.unwrap_or(if self.gd67.budget.is_some() { "budget_log" } else if self.gd67.held { "held_log" } else { "log" });
            *self.gd67.n.not_sent.entry(w).or_default() += 1;
            rec["not_sent"] = w.into();
            rec["fired"] = false.into();
            self.gd67_rec(rec);
            return;
        }
        match self.gd67_fire(&t, cur) {
            Ok(copies) => {
                rec["fired"] = true.into();
                rec["copies"] = serde_json::json!(copies);
                rec["deadline"] = (t.pos.0 + self.gd67.k.late).into();
                rec["decision_us"] = ((arbx::feeds::clock::now_ns() as i64 - t_rx as i64) as f64 / 1e3).into();
                self.gd67.n.fires += 1;
                self.line(format!("  GD FIRE #{} {} | his {} sell {:.2} SOL slot {} idx {} (ds {}) | buy {:.3} SOL min out {} | {} copies", t.id, b58(&t.mint), rec["who"].as_str().unwrap_or("?"),
                    t.sell_sol as f64 / 1e9, t.pos.0, t.pos.1, t.ds, self.gd67.k.size as f64 / 1e9, rec["min_out"], copies.len()));
            }
            Err(w) => { *self.gd67.n.not_sent.entry(w).or_default() += 1; rec["fired"] = false.into(); rec["not_sent"] = w.into(); }
        }
        self.gd67_rec(rec);
    }

    /// the paths a lane names (a run: every built path; a test: its own)
    fn gd67_path(&self, lane: &str) -> Option<Arc<send::Path>> {
        let ps = self.gd67.test_paths.clone().or_else(|| ALL_PATHS.get().cloned())?;
        ps.index(lane).map(|i| ps.list[i].clone())
    }

    /// sign one copy for one lane and send it (a test keeps the bytes) -> (signature, tip, bytes)
    fn gd67_send(&mut self, ixs: &[build::Ix], lane: &Lane) -> std::result::Result<([u8; 64], u64, usize), &'static str> {
        let path = self.gd67_path(&lane.lane).ok_or("lane_missing")?;
        let bh = (*BLOCKHASH_CACHE.lock().unwrap()).filter(|(_, t, _)| t.elapsed() < Duration::from_secs(60)).map(|x| x.0).ok_or("no_blockhash")?;
        let mut fan = vec![path.clone()];
        let ovr: Vec<(String, u64)> = lane.tip.map(|t| vec![(lane.lane.clone(), t)]).unwrap_or_default();
        let (raw, tips) = if lane.tip == Some(0) {
            let msg = build::compile_v0(self.user, ixs, bh, &[], &[]).map_err(|_| "compile")?;
            (build::sign(&msg, &self.key), Vec::new())
        } else { lat::build_tx_o(&self.key, self.user, ixs, &mut fan, bh, &ovr).map_err(|_| "compile")? };
        if raw.len() > 1232 { return Err("tx_size"); }
        let sig: [u8; 64] = raw.get(1..65).and_then(|s| s.try_into().ok()).ok_or("sign")?;
        let tip: u64 = tips.iter().map(|t| t.1).sum();
        let n = raw.len();
        if let Some(v) = self.gd67.test_sent.as_mut() { v.push((lane.lane.clone(), raw)); }
        else {
            let meta = lat::Meta { route: "gd".into(), sig: bs58::encode(&sig).into_string(), bytes: n, tips: tip, ..Default::default() };
            tokio::spawn(async move { let _ = lat::send_one(&path, &raw, Instant::now(), &meta).await; });
        }
        Ok((sig, tip, n))
    }

    /// THE BUY: the instructions once, a copy per lane (its CU price, its tip), the copies registered, the position opened
    fn gd67_fire(&mut self, t: &gd::Trig, cur: u64) -> std::result::Result<Vec<serde_json::Value>, &'static str> {
        let k = self.gd67.k.clone();
        let min_out = gd::min_out_at_cap(&t.post, k.size, k.cap).ok_or("no_quote")?;
        let deadline = t.pos.0 + k.late;
        let g = SLOT_GUARD.get().map(|(g, _)| guard_ix_enc(*g, deadline)).ok_or("no_slot_guard")?;
        let mut copies = Vec::new();
        let now = arbx::feeds::clock::now_ns();
        for (ci, lane) in k.lanes.iter().enumerate() {
            let ixs = gd::buy_tx_ixs(&t.keys, self.user, &self.gd67.rc, k.size, min_out, k.cu_limit, lane.cu_price, Some(g.clone()));
            match self.gd67_send(&ixs, lane) {
                Ok((sig, tip, bytes)) => {
                    let nt = (tip > 0) as u8;
                    let fee = 5_000 + (k.cu_limit as u64 * lane.cu_price).div_ceil(1_000_000);
                    // roles: the guard, the create, the buy (the tip transfer goes first)
                    let roles = [Some(nt + 1 + (lane.cu_price > 0) as u8), Some(nt + 2 + (lane.cu_price > 0) as u8), Some(nt + 6 + (lane.cu_price > 0) as u8)];
                    self.gd67.pend.insert(sig, CopyT { id: t.id, kind: CopyK::Buy, n: 0, copy: ci as u8, lane: lane.lane.clone(), sig, tip, fee, send_slot: cur, deadline, pool: t.pool, t_send: now, roles, done: false, rpc_asked: false });
                    self.gd67.n.copies += 1;
                    copies.push(serde_json::json!({"copy": ci, "lane": lane.lane, "sig": bs58::encode(&sig).into_string(), "tip": tip, "cu_price": lane.cu_price, "cu_limit": k.cu_limit, "bytes": bytes, "fee_max": fee}));
                }
                Err(e) => copies.push(serde_json::json!({"copy": ci, "lane": lane.lane, "not_sent": e})),
            }
        }
        if !copies.iter().any(|c| c.get("sig").is_some()) { return Err(copies.first().and_then(|c| c["not_sent"].as_str()).map_or("no_copy", |s| if s == "lane_missing" { "lane_missing" } else if s == "no_blockhash" { "no_blockhash" } else { "send_failed" })); }
        let n_sent = copies.iter().filter(|c| c.get("sig").is_some()).count() as u32;
        self.gd67.pos.insert(t.pool, GPos { id: t.id, mint: t.mint, pool: t.pool, keys: t.keys.clone(), his: t.pos, exit_at: t.pos.0 + k.exit_slots, t_fire: Instant::now(), filled: false,
            fill: None, tokens: 0, sol_in: 0, entry_quote: 0, entry_p: 0.0, costs: 0, failed_fees: 0, exit: None, sell_tries: 0, sell_fail: 0, sold: None, base_closed: false,
            copies_open: n_sent, last_sell_slot: 0 });
        if let Some(f) = self.gd67.feed.as_ref() { f.keep.lock().unwrap_or_else(|e| e.into_inner()).insert(t.pool); }
        Ok(copies)
    }

    /// OUR TX on GD's feed (ok or failed): a buy copy's landing (fill / refused), a sell's landing
    fn gd67_own(&mut self, x: &GdTx) {
        let Some(mut c) = self.gd67.pend.get(&x.sig).cloned() else { return };
        if c.done { return; }
        c.done = true;
        self.gd67.pend.insert(x.sig, c.clone());
        self.gd67_land(&c, Some(x));
    }

    /// a copy resolved: `x` = its executed tx (None: never seen, the RPC said so / the sweep)
    fn gd67_land(&mut self, c: &CopyT, x: Option<&GdTx>) {
        let his = self.gd67.pos.get(&c.pool).map(|p| p.his).unwrap_or((0, 0));
        let ours: Option<gd::PoolEv> = x.and_then(|x| x.evs.iter().filter_map(|r| gd::decode(r)).find_map(|e| if let gd::Ev::Pool(p) = e { (p.user == self.user).then_some(p) } else { None }));
        let res: String = match x {
            None => "unseen".into(),
            Some(x) if x.ok => "ok".into(),
            Some(x) => match c.kind {
                CopyK::Buy if x.err == Some(gd::ERR_BUY_CAP) => "cap".into(),
                CopyK::Buy if x.err_ix.is_some() && x.err_ix == c.roles[0] => "deadline".into(),
                CopyK::Buy if x.err_ix.is_some() && x.err_ix == c.roles[1] => "ata_exists".into(),
                _ => format!("failed{}", x.err.map(|e| format!(":{e}")).unwrap_or_default()),
            },
        };
        *self.gd67.n.res.entry(format!("{}:{}", if c.kind == CopyK::Buy { "buy" } else { "sell" }, res.split(':').next().unwrap_or(""))).or_default() += 1;
        let fee = x.map_or(0, |x| x.fee);
        let paid = fee + if res == "ok" { c.tip } else { 0 };
        let mut r = serde_json::json!({"ev": "gd_try_land", "id": c.id, "kind": if c.kind == CopyK::Buy { "buy" } else { "sell" }, "n": c.n, "copy": c.copy, "lane": c.lane,
            "sig": bs58::encode(&c.sig).into_string(), "res": res, "err": x.and_then(|x| x.err), "err_ix": x.and_then(|x| x.err_ix), "fee": fee, "tip": if res == "ok" { c.tip } else { 0 },
            "send_slot": c.send_slot, "deadline": c.deadline, "his_slot": his.0, "his_idx": his.1, "t_send": c.t_send});
        if let Some(x) = x {
            self.gd67.n.landed += 1;
            r["slot"] = x.slot.into(); r["idx"] = x.idx.into(); r["t"] = x.t.into(); r["ms_send_to_seen"] = ((x.t as i64 - c.t_send as i64) as f64 / 1e6).into();
            if c.kind == CopyK::Buy {
                r["slots_after"] = x.slot.saturating_sub(his.0).into();
                r["same_slot"] = (x.slot == his.0).into();
                r["tx_behind"] = if x.slot == his.0 { serde_json::json!(x.idx.saturating_sub(his.1 as u64)) } else { serde_json::Value::Null };
            }
        }
        self.gd67_rec(r);
        let day = pkt_day(arbx::feeds::clock::now_ns());
        if self.gd67.day.0 != day { self.gd67.day = (day, 0, 0, 0); }
        if res != "ok" && fee > 0 { self.gd67.n.fees_failed += fee; self.gd67.day.3 += fee; }
        let Some(p) = self.gd67.pos.get_mut(&c.pool) else { return };
        p.costs += paid;
        if res != "ok" { p.failed_fees += fee; }
        match c.kind {
            CopyK::Buy => {
                p.copies_open = p.copies_open.saturating_sub(1);
                if let (true, Some(e)) = (res == "ok", ours.filter(|e| e.buy)) {
                    let x = x.unwrap();
                    let first = !p.filled;
                    p.filled = true;
                    p.tokens += e.base; p.sol_in += e.user_sol();
                    if first {
                        p.fill = Some((x.slot, x.idx as u32));
                        p.entry_quote = e.pool_quote.saturating_add(e.quote_lp);
                        p.entry_p = PoolSt::after(&e, gd::DEFAULT_VQ).price();
                    }
                    let (id, mint, pool, tokens, sol_in, his) = (p.id, p.mint, p.pool, p.tokens, p.sol_in, p.his);
                    self.gd67.n.fills += 1;
                    self.gd67.day.1 += 1;
                    if x.slot == his.0 { self.gd67.n.same_slot += 1; self.gd67.n.tx_behind.push((x.idx as u32).saturating_sub(his.1) as u64); }
                    self.gd67.n.slots_after.push(x.slot.saturating_sub(his.0));
                    self.gd67_rec(serde_json::json!({"ev": "gd_fill", "id": id, "mint": b58(&mint), "pool": b58(&pool), "sig": bs58::encode(&c.sig).into_string(), "lane": c.lane, "copy": c.copy,
                        "slot": x.slot, "idx": x.idx, "his_slot": his.0, "his_idx": his.1, "same_slot": x.slot == his.0, "tx_behind": if x.slot == his.0 { serde_json::json!(x.idx.saturating_sub(his.1 as u64)) } else { serde_json::Value::Null },
                        "tokens": tokens, "sol_in": sol_in, "fee": fee, "tip": c.tip, "double": !first, "mode": self.gd67.mode.s()}));
                    self.line(format!("  GD FILL #{id} {} | {:.4} SOL -> {} tokens | slot {} idx {} ({} after his sell{}) via {}", b58(&mint), sol_in as f64 / 1e9, tokens, x.slot, x.idx,
                        x.slot.saturating_sub(his.0), if x.slot == his.0 { format!(", {} tx behind", x.idx.saturating_sub(his.1 as u64)) } else { String::new() }, c.lane));
                }
                let p = self.gd67.pos.get(&c.pool).unwrap();
                if p.copies_open == 0 && !p.filled {
                    // no copy filled: the position is the failed fees only
                    let p = self.gd67.pos.remove(&c.pool).unwrap();
                    self.gd67_close(p, "no_fill");
                }
            }
            CopyK::Sell => {
                if let (true, Some(e)) = (res == "ok", ours.filter(|e| !e.buy)) {
                    let x = x.unwrap();
                    p.sold = Some((x.slot, x.idx as u32, e.user_sol()));
                    p.base_closed = c.roles[2] == Some(1);
                    self.gd67.n.sell_ok += 1;
                    let (id, ex) = (p.id, p.exit);
                    self.gd67_rec(serde_json::json!({"ev": "gd_sell_land", "id": id, "sig": bs58::encode(&c.sig).into_string(), "slot": x.slot, "idx": x.idx, "sol_out": e.user_sol(),
                        "exit": ex.map(|e| e.0), "slots_after_exit": ex.map(|e| x.slot.saturating_sub(e.1)), "lane": c.lane}));
                    let p = self.gd67.pos.remove(&c.pool).unwrap();
                    self.gd67_close(p, "sold");
                } else if res != "ok" || x.is_none() {
                    // a failed sell TRY = every copy of it resolved without a landing OK (the budget's "sells that fail to land")
                    let open_same = self.gd67.pend.values().any(|o| o.pool == c.pool && o.kind == CopyK::Sell && o.n == c.n && !o.done && o.sig != c.sig);
                    if !open_same { p.sell_fail += 1; self.gd67.n.sell_fail += 1; }
                }
            }
        }
        self.gd67_budgets();
    }

    /// a position's end: the realized result (the events' SOL in / out, every fee and tip paid), the budgets' sums
    fn gd67_close(&mut self, p: GPos, how: &'static str) {
        let out = p.sold.map_or(0, |s| s.2);
        let net = out as i64 - p.sol_in as i64 - p.costs as i64;
        self.gd67.n.positions += 1;
        self.gd67.n.realized += net;
        self.gd67.n.costs += p.costs;
        if net > 0 { self.gd67.n.wins += 1; }
        self.gd67.day.2 += net;
        if let Some(f) = self.gd67.feed.as_ref() { f.keep.lock().unwrap_or_else(|e| e.into_inner()).remove(&p.pool); }
        self.gd67_rec(serde_json::json!({"ev": "gd_position", "id": p.id, "mint": b58(&p.mint), "pool": b58(&p.pool), "result": how, "filled": p.filled, "tokens": p.tokens, "sol_in": p.sol_in,
            "sol_out": out, "costs": p.costs, "failed_fees": p.failed_fees, "net": net, "exit": p.exit.map(|e| e.0), "exit_slot": p.exit.map(|e| e.1), "sell_tries": p.sell_tries, "sell_fail": p.sell_fail,
            "sold_slot": p.sold.map(|s| s.0), "held_slots": p.sold.zip(p.fill).map(|(s, f)| s.0.saturating_sub(f.0)), "base_closed": p.base_closed, "run_net": self.gd67.n.realized}));
        if p.filled { self.line(format!("  GD POSITION #{} {} {how}: net {:+.6} SOL (in {:.4}, out {:.4}, fees {:.6}) | GD run {:+.6} SOL", p.id, b58(&p.mint), net as f64 / 1e9, p.sol_in as f64 / 1e9,
            out as f64 / 1e9, p.costs as f64 / 1e9, self.gd67.n.realized as f64 / 1e9)); }
        self.gd67.closed.push(p);
        if self.gd67.closed.len() > 256 { self.gd67.closed.remove(0); }
    }

    /// the budgets: any hit sends GD back to log by itself and holds it there
    fn gd67_budgets(&mut self) {
        if self.gd67.mode != Mode::Live || self.gd67.budget.is_some() { return; }
        let (n, k, d) = (&self.gd67.n, &self.gd67.k, self.gd67.day);
        let why: Option<&'static str> = if n.fills >= k.max_fills { Some("max_fills") }
            else if n.fees_failed >= k.fee_cap { Some("fee_cap") }
            else if n.realized <= -(k.loss_cap as i64) { Some("loss_cap") }
            else if n.sell_fail >= k.sell_fail_max as u64 { Some("sell_fail") }
            else if d.1 >= k.day_fills { Some("day_fills") }
            else if d.2 <= -(k.day_loss as i64) { Some("day_loss") }
            else if d.3 >= k.day_fee { Some("day_fee") }
            else { None };
        let Some(w) = why else { return };
        self.gd67.budget = Some(w);
        self.gd67.mode = Mode::Log;
        let n = &self.gd67.n;
        let r = serde_json::json!({"ev": "gd_budget", "why": w, "fills": n.fills, "fees_failed": n.fees_failed, "realized": n.realized, "sell_fail": n.sell_fail, "day": {"fills": self.gd67.day.1, "net": self.gd67.day.2, "fees": self.gd67.day.3},
            "open": self.gd67.pos.len(), "t": arbx::feeds::clock::now_ns()});
        self.gd67_rec(r);
        self.gd67_rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip67": {"gd": "log"}, "was": {"dip67": {"gd": "live"}}, "why": format!("budget {w}"), "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  GD BUDGET REACHED ({w}): GD back to LOG and held there (write \"gd\": \"log\", then \"live\" to resume) | fills {} realized {:+.6} SOL failed fees {:.6} SOL sell fails {} | open positions {} still exit",
            self.gd67.n.fills, self.gd67.n.realized as f64 / 1e9, self.gd67.n.fees_failed as f64 / 1e9, self.gd67.n.sell_fail, self.gd67.pos.len()));
        if !self.cfg.dry { tg::raise(arbx::alerts::Level::Info, "dip_gd_budget", w, "🧪", &format!("GD budget reached: {w}"), arbx::alerts::format::Body::new().kv("realized", format!("{:+.4} SOL", self.gd67.n.realized as f64 / 1e9)), false); }
    }

    /// the reserve guard after a pool event (a filled, not exiting position)
    fn gd67_guard(&mut self, pool: &Pk, slot_now: u64) {
        let Some(st) = self.gd67.core.as_ref().and_then(|c| c.state(pool)) else { return };
        let drop = self.gd67.k.reserve_drop;
        let hit = self.gd67.pos.get(pool).is_some_and(|p| p.filled && p.exit.is_none() && p.entry_quote > 0 && (st.quote as f64) < (1.0 - drop) * p.entry_quote as f64);
        if hit { self.gd67_exit(pool, "reserve", slot_now); }
    }

    /// THE EXIT: sell every token (a try per sell lane), the floor the pool's state x (1 - slip) (lower on later tries, none from the third)
    fn gd67_exit(&mut self, pool: &Pk, why: &'static str, slot_now: u64) {
        let Some(p) = self.gd67.pos.get_mut(pool) else { return };
        if !p.filled || p.sold.is_some() { return; }
        if p.exit.is_none() {
            p.exit = Some((why, slot_now));
            *self.gd67.n.exits.entry(why).or_default() += 1;
            let (id, mint, held) = (p.id, p.mint, p.fill.map(|f| slot_now.saturating_sub(f.0)));
            self.gd67_rec(serde_json::json!({"ev": "gd_exit", "id": id, "mint": b58(&mint), "why": why, "slot": slot_now, "slots_held": held, "t": arbx::feeds::clock::now_ns()}));
        }
        self.gd67_sell(pool, slot_now);
    }

    fn gd67_sell(&mut self, pool: &Pk, slot_now: u64) {
        let st = self.gd67.core.as_ref().and_then(|c| c.state(pool));
        let k = self.gd67.k.clone();
        let Some(p) = self.gd67.pos.get_mut(pool) else { return };
        if p.sell_tries >= MAX_SELL_TRIES || p.sold.is_some() { return; }
        p.sell_tries += 1;
        p.last_sell_slot = slot_now;
        let n = p.sell_tries;
        let slip = match n { 1 => k.slip, 2 => (k.slip * 2.0).min(0.9), _ => 1.0 };
        let est = st.and_then(|s| s.sell_out(p.tokens)).unwrap_or(0);
        let floor = ((est as f64) * (1.0 - slip)).floor().max(1.0) as u64;
        let close = n <= 2;
        let (keys, tokens, id) = (p.keys.clone(), p.tokens, p.id);
        let now = arbx::feeds::clock::now_ns();
        let mut sent = Vec::new();
        for (ci, lane) in k.sell_lanes().iter().enumerate() {
            let ixs = gd::sell_tx_ixs(&keys, self.user, &self.gd67.rc, tokens, floor, SELL_CU, lane.cu_price, close);
            match self.gd67_send(&ixs, lane) {
                Ok((sig, tip, _)) => {
                    let fee = 5_000 + (SELL_CU as u64 * lane.cu_price).div_ceil(1_000_000);
                    self.gd67.pend.insert(sig, CopyT { id, kind: CopyK::Sell, n, copy: ci as u8, lane: lane.lane.clone(), sig, tip, fee, send_slot: slot_now, deadline: slot_now + 2, pool: *pool, t_send: now,
                        roles: [None, None, Some(close as u8)], done: false, rpc_asked: false });
                    self.gd67.n.sells += 1;
                    sent.push(serde_json::json!({"lane": lane.lane, "sig": bs58::encode(&sig).into_string(), "tip": tip}));
                }
                Err(e) => sent.push(serde_json::json!({"lane": lane.lane, "not_sent": e})),
            }
        }
        self.gd67_rec(serde_json::json!({"ev": "gd_exit", "id": id, "what": "sell", "try": n, "tokens": tokens, "est": est, "floor": floor, "close_base": close, "slot": slot_now, "sends": sent}));
    }

    /// THE SLOT CLOCK / TICK: the control file, the feed, the core's slot (papers, waits), the exits due, unseen copies (RPC), the status
    pub(super) fn gd67_tick(&mut self, slot_now: u64) {
        self.gd67_ctl_check(false);
        if self.gd67.core.is_none() { return; }
        self.gd67_drain(slot_now);
        // GlobalConfig's answer
        let ans = self.gd67.rc_ans.as_ref().and_then(|a| a.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(a) = ans {
            self.gd67.rc_ans = None;
            match a {
                Ok(rc) => { let same = rc == gd::Recipients::default(); self.gd67.rc = rc; self.gd67.rc_src = "rpc";
                    self.gd67_rec(serde_json::json!({"ev": "gd_global", "ok": true, "same_as_builtin": same, "protocol": self.gd67.rc.protocol.iter().map(b58).collect::<Vec<_>>(), "buyback": self.gd67.rc.buyback.iter().map(b58).collect::<Vec<_>>()})); }
                Err(e) => { self.gd67_rec(serde_json::json!({"ev": "gd_global", "ok": false, "err": e, "kept": "builtin"})); }
            }
        }
        if slot_now > self.gd67.last_slot {
            self.gd67.last_slot = slot_now;
            let outs = self.gd67.core.as_mut().unwrap().slot(slot_now);
            if !outs.is_empty() { self.gd67_outs(outs, 0); }
            if slot_now % 64 == 0 {
                if let (Some(f), Some(c)) = (self.gd67.feed.as_ref(), self.gd67.core.as_ref()) {
                    let held: Vec<Pk> = self.gd67.pos.keys().copied().collect();
                    f.keep.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| c.follows(p) || held.contains(p));
                }
            }
            // the exits due (one slot before: the sell lands at his slot + exit), the wall-clock backstop, sells to retry
            let k = self.gd67.k.clone();
            let pools: Vec<(Pk, bool, bool, bool)> = self.gd67.pos.values().map(|p| (p.pool, p.filled && p.exit.is_none() && (slot_now + 1 >= p.exit_at || p.t_fire.elapsed() > Duration::from_millis(k.exit_slots * 450 + 3_000)),
                p.exit.is_some() && p.sold.is_none() && slot_now > p.last_sell_slot + 2 && !self.gd67.pend.values().any(|c| c.pool == p.pool && c.kind == CopyK::Sell && !c.done && c.n == p.sell_tries),
                matches!(self.stopped, Some("run_end") | Some("run_stopping") | Some("kill_switch")) && p.filled && p.exit.is_none())).collect();
            for (pl, due, retry, stop) in pools {
                if stop { self.gd67_exit(&pl, "run_end", slot_now); } else if due { let w = if slot_now + 1 >= self.gd67.pos[&pl].exit_at { "timer" } else { "timer_wall" }; self.gd67_exit(&pl, w, slot_now); } else if retry { self.gd67_sell(&pl, slot_now); }
            }
            // copies past their deadline + 3 slots, never seen on the feed: ask the RPC once (a landed buy must never be missed)
            let ask: Vec<CopyT> = self.gd67.pend.values().filter(|c| !c.done && !c.rpc_asked && slot_now > c.deadline + 3).cloned().collect();
            for c in ask {
                if let Some(x) = self.gd67.pend.get_mut(&c.sig) { x.rpc_asked = true; }
                if self.q.is_some() { continue; }
                let (rpc, ans, sig, ata) = (self.rpc.clone(), self.gd67.rpc_ans.clone(), c.sig, self.gd67.pos.get(&c.pool).map(|p| pda::ata(&self.user, &p.mint, &p.keys.base_prog)));
                tokio::spawn(async move {
                    let ss = [bs58::encode(&sig).into_string()];
                    let st = call2(&rpc, "getSignatureStatuses", serde_json::json!([ss, { "searchTransactionHistory": true }])).await.ok()
                        .and_then(|v| v["value"].get(0).filter(|x| !x.is_null()).map(|x| (x["slot"].as_u64().unwrap_or(0), x["err"].is_null())));
                    let tok = match (st, ata) { (Some((_, true)), Some(a)) => match crate::tok_read(&rpc, &a, "confirmed", 0).await { crate::Tok::Amount(n, _) => Some(n), _ => None }, _ => None };
                    ans.lock().unwrap_or_else(|e| e.into_inner()).push((sig, st, tok));
                });
            }
            let late: Vec<CopyT> = self.gd67.pend.values().filter(|c| !c.done && c.rpc_asked && (self.q.is_some() || slot_now > c.deadline + 40)).cloned().collect();
            for c in late { if let Some(x) = self.gd67.pend.get_mut(&c.sig) { x.done = true; } self.gd67_land(&c, None); }
            self.gd67.pend.retain(|_, c| !c.done || slot_now < c.deadline + 400);
        }
        // the RPC's answers on unseen copies
        let answers: Vec<_> = std::mem::take(&mut *self.gd67.rpc_ans.lock().unwrap_or_else(|e| e.into_inner()));
        for (sig, st, tok) in answers {
            let Some(c) = self.gd67.pend.get(&sig).cloned() else { continue };
            if c.done { continue; }
            if let Some(x) = self.gd67.pend.get_mut(&sig) { x.done = true; }
            match st {
                Some((slot, ok)) => {
                    // landed but the feed missed it: a synthetic tx (no event: a buy's tokens from the account read)
                    let ev = (ok && c.kind == CopyK::Buy).then_some(()).and(tok).map(|n| {
                        let p = gd::PoolEv { buy: true, pool: c.pool, user: self.user, base: n, limit: 0, user_base: 0, pool_base: 0, pool_quote: 0, quote: self.gd67.k.size, lp_bps: 0, lp_fee: 0,
                            proto_bps: 0, proto_fee: 0, quote_lp: 0, user_quote: 0, proto_recipient: [0; 32], coin_creator: [0; 32], cr_bps: 0, cr_fee: 0 };
                        let mut v = gd::EV_BUY.to_vec(); v.extend(vec![0u8; 360]);
                        let _ = p; v
                    });
                    let x = GdTx { slot, idx: 0, t: arbx::feeds::clock::now_ns(), sig, signer: self.user, ok, err: None, err_ix: None, fee: c.fee, evs: Vec::new(), pump: false, keys: Vec::new() };
                    if ok && c.kind == CopyK::Buy && ev.is_some() {
                        // the fill without its event: tokens from the account, SOL in = the size
                        if let Some(p) = self.gd67.pos.get_mut(&c.pool) { p.filled = true; p.tokens = tok.unwrap_or(0); p.sol_in = self.gd67.k.size; p.fill = Some((slot, 0)); p.costs += c.fee + c.tip; p.copies_open = p.copies_open.saturating_sub(1); }
                        self.gd67.n.fills += 1;
                        self.gd67_rec(serde_json::json!({"ev": "gd_fill", "id": c.id, "sig": bs58::encode(&sig).into_string(), "slot": slot, "tokens": tok, "sol_in": self.gd67.k.size, "via": "rpc", "lane": c.lane}));
                    } else { self.gd67_land(&c, Some(&x)); }
                }
                None => self.gd67_land(&c, None),
            }
        }
        // the status (every minute, once GD was used)
        if self.gd67.last_status.is_none_or(|t| t.elapsed() >= STATUS_EVERY) {
            self.gd67.last_status = Some(Instant::now());
            let (r, l) = self.gd67_status();
            self.gd67_rec(r);
            self.line(l);
        }
    }

    /// gd_status + the line "GD status: ..."
    pub(super) fn gd67_status(&self) -> (serde_json::Value, String) {
        let g = &self.gd67;
        let n = &g.n;
        let c = g.core.as_ref().map(|c| c.c.clone()).unwrap_or_default();
        let f = g.feed.as_ref();
        let ld = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let age = f.map(|f| ld(&f.last_rx)).filter(|t| *t > 0).map(|t| (arbx::feeds::clock::now_ns().saturating_sub(t) as f64 / 1e9 * 10.0).round() / 10.0);
        let paper: serde_json::Map<String, serde_json::Value> = n.paper.iter().map(|(k, v)| (k.clone(), serde_json::json!({"fills": v.0, "sum1": r6(v.1), "mean1": if v.0 > 0 { r6(v.1 / v.0 as f64) } else { 0.0 }, "sum": r6(v.2)}))).collect();
        let rec = serde_json::json!({"ev": "gd_status", "mode": g.mode.s(), "held": g.held, "budget": g.budget, "t": arbx::feeds::clock::now_ns(),
            "feed": {"up": f.is_some() && g.feed_err.is_none(), "rx": f.map(|f| ld(&f.rx)), "fwd": f.map(|f| ld(&f.fwd)), "drop": f.map(|f| ld(&f.drop)), "conns": f.map(|f| ld(&f.conns)), "errs": f.map(|f| ld(&f.errs)),
                "last_s": age, "err": f.map(|f| f.last_err.lock().unwrap_or_else(|e| e.into_inner()).clone()).filter(|s| !s.is_empty()).or(g.feed_err.clone())},
            "core": {"mints": g.core.as_ref().map(|c| c.mints.len()), "grads_followed": g.core.as_ref().map(|c| c.grads.len()), "arms": c.arms, "grads": c.grads, "pool_evs": c.pool_evs, "fleet_sells": c.fleet_sells,
                "late_sells": c.late_sells, "triggers": c.trigs, "pass": c.pass, "waits": c.waits, "wait_expired": c.wait_expired, "papers_open": g.core.as_ref().map(|c| c.open_papers())},
            "would": n.would, "fires": n.fires, "copies": n.copies, "landed": n.landed, "fills": n.fills, "res": n.res, "not_sent": n.not_sent, "same_slot": n.same_slot,
            "tx_behind_med": med(&n.tx_behind), "slots_after_med": med(&n.slots_after), "exits": n.exits, "sells": n.sells, "sell_ok": n.sell_ok, "sell_fail": n.sell_fail,
            "positions": n.positions, "wins": n.wins, "open": g.pos.len(), "realized": n.realized, "fees_failed": n.fees_failed, "costs": n.costs,
            "day": {"fills": g.day.1, "net": g.day.2, "fees": g.day.3}, "papers": n.papers, "paper": paper, "recipients": g.rc_src});
        let p = |k: &str| n.paper.get(k).map_or("-".to_string(), |v| format!("{} {:+.1}%", v.0, if v.0 > 0 { 100.0 * v.1 / v.0 as f64 } else { 0.0 }));
        let line = format!("  GD status: {}{}{} | feed {} rx {} fwd {}{} | grads {} (followed {}) fleet sells {} | triggers {} pass {} (waits {} expired {}) | would-fire {} fires {} copies {} landed {} fills {} same-slot {} tx behind med {} | open {} closed {} realized {:+.6} SOL failed fees {:.6} | paper (1 SOL, +{}): n0 {} n100 {} n250 {} pre {} ({} papers)",
            g.mode.s().to_uppercase(), if g.held { " (live HELD)" } else { "" }, g.budget.map(|b| format!(" BUDGET {b}")).unwrap_or_default(),
            if g.feed_err.is_some() { "DOWN".to_string() } else { age.map_or("waiting".into(), |a| format!("up (last {a:.1} s)")) }, f.map_or(0, |f| ld(&f.rx)), f.map_or(0, |f| ld(&f.fwd)),
            f.map(|f| ld(&f.drop)).filter(|d| *d > 0).map(|d| format!(" DROPPED {d}")).unwrap_or_default(), c.grads, g.core.as_ref().map_or(0, |c| c.grads.len()), c.fleet_sells, c.trigs, c.pass, c.waits, c.wait_expired,
            n.would, n.fires, n.copies, n.landed, n.fills, n.same_slot, med(&n.tx_behind).map_or("-".into(), |x| x.to_string()), g.pos.len(), n.positions, n.realized as f64 / 1e9,
            n.fees_failed as f64 / 1e9, if gd::MARKS.contains(&g.k.exit_slots) { g.k.exit_slots } else { 100 }, p("n0"), p("n100"), p("n250"), p("pre"), n.papers);
        (rec, line)
    }

    /// run_end's part (None until a dip67 key was in the control file)
    pub(super) fn gd67_finish(&self) -> Option<serde_json::Value> {
        let g = &self.gd67;
        if !g.used { return None; }
        let (mut st, _) = self.gd67_status();
        st["ev"] = "run_end_part".into();
        st["keys"] = serde_json::Value::Object(g.k.state().into_iter().map(|(k, v)| (k.to_string(), v)).collect());
        st["ctl_changes"] = g.ctl_changes.into();
        st["ctl_errors"] = g.ctl_errors.into();
        st["records"] = serde_json::json!(g.n.recs);
        st["open_positions"] = serde_json::json!(g.pos.values().map(|p| serde_json::json!({"id": p.id, "mint": b58(&p.mint), "tokens": p.tokens, "exit": p.exit.map(|e| e.0)})).collect::<Vec<_>>());
        Some(st)
    }
}

#[cfg(test)]
#[path = "dip67_tests.rs"]
mod dip67_tests;
