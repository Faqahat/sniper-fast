// =====================================================================================================================
// dip95 THE POOL ARM ("pp1", P32, 24 Dec 2026): buys on PumpSwap pools of pump tokens while rivals with a good record of the day before are
// trying them. The pure core is src/pool.rs (pools, tries, the 32 inputs, the frozen model); the spec and the evidence:
// ~/sniper-studies/sniper-program-1224/pools (SUMMARY.md, out/FROZEN_SPEC_P32.md), the design ~/sniper-handoff/dip95/DESIGN.md.
//
// NOTHING OF IT RUNS ON THE ENGINE'S LOOP but a tap: on_exec hands over the launches and the curve trades of a tx (their mints) with one
// try_send into a bounded queue; the tick reads the control file and sends the new keys. Everything else is on the arm's OWN TWO THREADS:
//   pp1-feed  its own Yellowstone subscription: every tx that names PumpSwap, FAILED and DO-NOTHING ones included (feeds/grpc_pool.rs), into
//             a bounded queue (full: dropped and counted). It reconnects by itself; the engine's feeds never see it.
//   pp1-core  the pools' state, the decisions, the records (straight to the log writer) and the pool trades for the paper thread.
// A slow, silent or dead stream (or a dead thread) therefore only stops THIS arm: its queues fill, the tap's try_send fails, nothing waits.
//
// THE CLOCK: slot x is closed when the stream has shown a tx of a later slot for pp1_grace_ms, at the latest when the engine's slot clock
// reaches x + 2; closing x decides slot x + 2 (what the study armed from "the end of slot s - 2").
// FAIL CLOSED: no decision without the model (its sha256 must be the frozen one's), without a list younger than pp1_max_age_h (its age
// counts from the last second of tape it was made from), for pp1_gap_slots after a silent stream, a new connection or a dropped tx, or for a token whose launch
// this run did not see.
//
// KEYS (the ledger control file; no "pp1" key = the engine without it byte for byte): "pp1" off | log | live (stage 2: ps95_live.rs has the live path, its keys and its caps; a "live" at the run's first read is HELD at log) ·
// pp1_list /root/dip/pp1_list.json · pp1_model /root/dip/pp1_model.json · pp1_model_sha256 (absent = the frozen P32 export) · pp1_max_age_h 36
// · pp1_min5 0.0015 · pp1_thr (absent = the model file's) · pp1_min_open 50 SOL · pp1_need_launch true · pp1_ours [wallets whose tries never
// count] · pp1_feed (a yellowstone-tx [[feed]]'s name; absent = the first one) · pp1_include [more accounts whose txs the stream carries:
// a rival's program whose tries do not name PumpSwap] · pp1_grace_ms 60 · pp1_stale_ms 2000 · pp1_gap_slots 21 ·
// pp1_size 0.49 · pp1_limit 0.12 (price drop) · pp1_k 10 (tries a slot) · pp1_exit_slots 5 · pp1_split (absent = pp1_exit_slots + 1: a longer
// run of ON slots is cut into windows of this many slots, each can fill once) · pp1_xlog true (the 32 inputs in the window's record).
// RECORDS: pp1_feed, pp1_file (list / model), pp1_pool (a pool is followed), pp1_arm (a window opens), pp1_window_end (its end: the common
// paper's dry window), pp1_status + "PP1 status:" each minute; run_end "dip95_pool"; the filter state part "dip95_pool".
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::feeds::clock::now_ns;
use arbx::pool::{self, Core, Dec, List, Model, PTx, Run, Runs};
use std::collections::BTreeMap;
use ps95_live::{LIn, LSh, PoolId};

#[path = "ps95_live.rs"]
pub mod ps95_live;

pub const K_MODE: &str = "pp1";
pub const NAME: &str = "POOL";
pub const KEYS: [&str; 20] = ["pp1_list", "pp1_model", "pp1_model_sha256", "pp1_max_age_h", "pp1_min5", "pp1_thr", "pp1_min_open", "pp1_need_launch", "pp1_ours", "pp1_feed", "pp1_include", "pp1_grace_ms", "pp1_stale_ms",
    "pp1_gap_slots", "pp1_size", "pp1_limit", "pp1_k", "pp1_exit_slots", "pp1_split", "pp1_xlog"];
/// the frozen P32 model as ops/pp1/pp1_model_export.py wrote it (rm_s.pkl 7ee85e35...)
pub const MODEL_SHA256: &str = "63ae3cf57e76d5032cc5917cab9089cd625ce7824b999052fa9ddfb91c5f3ae4";
/// the study left these wallets' tries out (ours); the run's own wallet always is
pub const OURS: [&str; 3] = ["8dhWiET8JZY57gnUNcpfdQJGHHRxvtKteTP2LJR2VCEA", "EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x", "G27GWaRgSQ8z2VbHDyPxCNaoM4zdXCnJGEC9vV9vc1Pn"];
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
const FILES_EVERY: u64 = 30_000_000_000;
/// the queues: the stream's transactions (~100 s of a busy stream), the main loop's launches / curve trades
pub const Q_FEED: usize = 65_536;
pub const Q_TAP: usize = 65_536;

/// every yellowstone-tx [[feed]] of the run's config (dipmode sets it; pp1_feed picks one, only used once "pp1" leaves off)
pub static PP1_FEEDS: std::sync::OnceLock<Vec<arbx::config::Feed>> = std::sync::OnceLock::new();

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub list: String, pub model: String, pub sha: String, pub age_h: f64, pub min5: f64, pub thr: Option<f64>, pub min_open: u64, pub need_launch: bool, pub ours: Vec<Pk>, pub feed: Option<String>, pub include: Vec<Pk>,
    pub grace_ms: u64, pub stale_ms: u64, pub gap_slots: u64, pub size: u64, pub limit: f64, pub k: u64, pub exit: u64, pub split: Option<u64>, pub xlog: bool,
    /// stage 2: the live path's keys (ps95_live.rs)
    pub l: ps95_live::LKeys,
}
impl Default for Keys {
    fn default() -> Keys {
        Keys { list: "/root/dip/pp1_list.json".into(), model: "/root/dip/pp1_model.json".into(), sha: MODEL_SHA256.into(), age_h: 36.0, min5: 0.0015, thr: None, min_open: 50_000_000_000, need_launch: true,
            ours: OURS.iter().map(|s| arbx::tx::pk(s)).collect(), feed: None, include: Vec::new(), grace_ms: 60, stale_ms: 2_000, gap_slots: 21, size: 490_000_000, limit: 0.12, k: 10, exit: 5, split: None, xlog: true, l: Default::default() }
    }
}
fn sol_j(l: u64) -> serde_json::Value { serde_json::json!(l as f64 / 1e9) }
impl Keys {
    pub fn split(&self) -> u64 { self.split.unwrap_or(self.exit + 1).max(1) }
    fn core(&self, user: &Pk) -> pool::Keys {
        pool::Keys { min_open: self.min_open, sum5: self.min5, thr: self.thr, need_launch: self.need_launch, ours: self.ours.iter().chain(std::iter::once(user)).map(pool::id).collect(), ..Default::default() }
    }
    /// every key's value in force (KEYS' order)
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let mut v = vec![("pp1_list", self.list.clone().into()), ("pp1_model", self.model.clone().into()), ("pp1_model_sha256", self.sha.clone().into()), ("pp1_max_age_h", self.age_h.into()), ("pp1_min5", self.min5.into()),
            ("pp1_thr", self.thr.into()), ("pp1_min_open", sol_j(self.min_open)), ("pp1_need_launch", self.need_launch.into()), ("pp1_ours", serde_json::json!(self.ours.iter().map(b58).collect::<Vec<_>>())),
            ("pp1_feed", self.feed.clone().into()), ("pp1_include", serde_json::json!(self.include.iter().map(b58).collect::<Vec<_>>())), ("pp1_grace_ms", self.grace_ms.into()), ("pp1_stale_ms", self.stale_ms.into()), ("pp1_gap_slots", self.gap_slots.into()), ("pp1_size", sol_j(self.size)),
            ("pp1_limit", self.limit.into()), ("pp1_k", self.k.into()), ("pp1_exit_slots", self.exit.into()), ("pp1_split", self.split.into()), ("pp1_xlog", self.xlog.into())];
        v.extend(self.l.state());
        v
    }
}
fn int(x: &serde_json::Value, lo: u64, hi: u64) -> Result<u64, String> { x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}")) }
fn flt(x: &serde_json::Value, lo: f64, hi: f64) -> Result<f64, String> { x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}")) }
fn lam(x: &serde_json::Value, lo: f64, hi: f64) -> Result<u64, String> { flt(x, lo, hi).map(|v| (v * 1e9).round() as u64).map_err(|_| format!("SOL {lo}..{hi}")) }
fn txt(x: &serde_json::Value) -> Result<String, String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".into()) }
fn yes(x: &serde_json::Value) -> Result<bool, String> { x.as_bool().ok_or_else(|| "true | false".into()) }
fn addrs(x: &serde_json::Value) -> Result<Vec<Pk>, String> {
    const W: &str = "a list of up to 32 base58 addresses";
    x.as_array().filter(|a| a.len() <= 32).ok_or(W)?.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect()
}
/// one key into `k` (Err: refused, `k` unchanged)
fn set_key(k: &mut Keys, key: &str, x: &serde_json::Value, cap: u64) -> Result<(), String> {
    match key {
        "pp1_list" => k.list = txt(x)?,
        "pp1_model" => k.model = txt(x)?,
        "pp1_model_sha256" => k.sha = txt(x).ok().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("64 hex digits")?.to_ascii_lowercase(),
        "pp1_max_age_h" => k.age_h = flt(x, 1.0, 240.0)?,
        "pp1_min5" => k.min5 = flt(x, 0.0, 1.0)?,
        "pp1_thr" => k.thr = Some(flt(x, -1.0, 1.0)?),
        "pp1_min_open" => k.min_open = lam(x, 1.0, 10_000.0)?,
        "pp1_need_launch" => k.need_launch = yes(x)?,
        "pp1_ours" => k.ours = addrs(x)?,
        "pp1_feed" => k.feed = Some(txt(x)?),
        "pp1_include" => k.include = addrs(x)?,
        "pp1_grace_ms" => k.grace_ms = int(x, 0, 1_000)?,
        "pp1_stale_ms" => k.stale_ms = int(x, 200, 60_000)?,
        "pp1_gap_slots" => k.gap_slots = int(x, 0, 10_000)?,
        "pp1_size" => k.size = lam(x, 0.001, cap as f64 / 1e9)?,
        "pp1_limit" => k.limit = flt(x, 0.0, 0.9)?,
        "pp1_k" => k.k = int(x, 1, 32)?,
        "pp1_exit_slots" => k.exit = int(x, 1, 200)?,
        "pp1_split" => k.split = Some(int(x, 1, 1_000)?),
        "pp1_xlog" => k.xlog = yes(x)?,
        _ => return k.l.set(key, x).unwrap_or_else(|| Err("unknown pp1 key".into())),
    }
    Ok(())
}
/// one key's value taken from `src` (a refused key keeps the value in force)
fn keep_key(d: &mut Keys, src: &Keys, key: &str) {
    let s = src.clone();
    match key {
        "pp1_list" => d.list = s.list, "pp1_model" => d.model = s.model, "pp1_model_sha256" => d.sha = s.sha, "pp1_max_age_h" => d.age_h = s.age_h, "pp1_min5" => d.min5 = s.min5, "pp1_thr" => d.thr = s.thr,
        "pp1_min_open" => d.min_open = s.min_open, "pp1_need_launch" => d.need_launch = s.need_launch, "pp1_ours" => d.ours = s.ours, "pp1_feed" => d.feed = s.feed, "pp1_include" => d.include = s.include, "pp1_grace_ms" => d.grace_ms = s.grace_ms,
        "pp1_stale_ms" => d.stale_ms = s.stale_ms, "pp1_gap_slots" => d.gap_slots = s.gap_slots, "pp1_size" => d.size = s.size, "pp1_limit" => d.limit = s.limit, "pp1_k" => d.k = s.k, "pp1_exit_slots" => d.exit = s.exit,
        "pp1_split" => d.split = s.split, "pp1_xlog" => d.xlog = s.xlog, _ => d.l.keep(&s.l, key)
    }
}
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub k: Keys, pub errs: Vec<(String, String)>, pub any: bool }
/// the control file's pp1 keys (pure: unit-tested), absent = the default, refused = `cur`'s. `cap`: the per-buy cap. Err: not a JSON object
pub fn ctl_parse(b: &[u8], cur: &Keys, cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut k = Keys::default();
    for key in KEYS.into_iter().chain(ps95_live::KEYS_L) {
        let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue };
        if let Err(w) = set_key(&mut k, key, x, cap) { errs.push((key.to_string(), format!("\"{key}\": {x} ({w})"))); keep_key(&mut k, cur, key); }
    }
    for key in o.keys() { if (key.starts_with("pp1_") || key.starts_with("pp1-")) && !KEYS.contains(&key.as_str()) && !ps95_live::KEYS_L.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown pp1 key"))); } }
    let any = o.keys().any(|k| k == K_MODE || k.starts_with("pp1_"));
    Ok(Ctl { mode, k, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- the threads' shared part
#[derive(Default)]
pub struct FeedSh {
    pub rx: AtomicU64, pub drop: AtomicU64, pub conns: AtomicU64, pub errs: AtomicU64, pub last_rx: AtomicU64, pub last_err: Mutex<String>,
    /// the main loop's launches / curve trades not handed over (the queue was full or the core thread is gone)
    pub tap_drop: AtomicU64,
}
/// the stream's queue: a transaction with the provider's lag, or None = a new connection begins (what came between is lost: a gap)
pub type FeedMsg = Option<(PTx, Option<i64>)>;
pub enum CIn { Curve(Vec<Pk>, Vec<Pk>), Set(Box<Keys>), Live(crossbeam_channel::Sender<LIn>, Arc<LSh>), Finish(crossbeam_channel::Sender<serde_json::Value>), Stop }

/// a file the core thread loads (the list, the model): re-read on its mtime
#[derive(Default)]
struct F { path: String, mt: Option<std::time::SystemTime>, err: Option<String> }
impl F { fn changed(&mut self, path: &str) -> bool { let mt = std::fs::metadata(path).and_then(|m| m.modified()).ok(); if self.path == path && self.mt == mt && (mt.is_some() || self.err.is_some()) { return false; } self.path = path.into(); self.mt = mt; true } }

#[derive(Clone, Debug, Default)]
pub struct Cnt { pub forced: u64, pub windows: u64, pub ends: BTreeMap<&'static str, u64>, pub not_used: BTreeMap<&'static str, u64>, pub on: u64, pub stale: u64, pub breaks: u64, pub after2: u64, pub pool_msgs: u64 }

/// THE CORE THREAD's state (its tests drive it without a thread)
pub struct Ker {
    pub core: Core, pub runs: Runs, pub k: Keys, user: Pk, pub list: List, pub list_ok: bool, pub model: Option<Model>, f_list: F, f_model: F, files_at: u64,
    /// the newest slot the stream has shown, when it first showed each slot; our slot clock and when it reached each slot
    pub seen: u64, t_seen: BTreeMap<u64, u64>, pub clock: u64, t_clock: BTreeMap<u64, u64>, pub last_rx: u64, pub gap_until: u64, pub is_stale: bool, broken: bool, drops: u64,
    cw: u64, ids: FxHashMap<u32, u64>, npools: usize,
    pub n: Cnt, us_tx: Ring, us_slot: Ring, lag_slot: Ring, lag_feed: Ring, lead: Ring, pend: Vec<(u64, u64)>, dec: Vec<Dec>,
    out: crossbeam_channel::Sender<Out>, pub sh: Arc<FeedSh>, last_status: u64,
    /// stage 2: the live thread's queue and flags (None: never live in this run); the pools whose trades it needs, until which slot
    pub lv: Option<(crossbeam_channel::Sender<LIn>, Arc<LSh>)>, watch: FxHashMap<Pk, u64>,
}
fn r7(x: f64) -> f64 { (x * 1e7).round() / 1e7 }
impl Ker {
    pub fn new(k: Keys, user: Pk, out: crossbeam_channel::Sender<Out>, sh: Arc<FeedSh>) -> Ker {
        let mut core = Core::new(k.core(&user));
        core.keep_trades = true;
        Ker { core, runs: Runs::default(), k, user, list: List::default(), list_ok: false, model: None, f_list: F::default(), f_model: F::default(), files_at: 0, seen: 0, t_seen: BTreeMap::new(), clock: 0, t_clock: BTreeMap::new(),
            last_rx: 0, gap_until: 0, is_stale: false, broken: false, drops: 0, cw: 0, ids: FxHashMap::default(), npools: 0, n: Cnt::default(), us_tx: Ring::default(), us_slot: Ring::default(), lag_slot: Ring::default(), lag_feed: Ring::default(),
            lead: Ring::default(), pend: Vec::new(), dec: Vec::new(), out, sh, last_status: 0, lv: None, watch: FxHashMap::default() }
    }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    pub fn set(&mut self, k: Keys) {
        self.core.k = k.core(&self.user);
        if k.list != self.k.list || k.model != self.k.model || k.sha != self.k.sha { self.files_at = 0; if k.model != self.k.model || k.sha != self.k.sha { self.f_model = F::default(); } }
        self.k = k;
    }
    /// the list and the model from their files (this thread: never the main loop)
    pub fn files(&mut self, now: u64) {
        if self.files_at != 0 && now < self.files_at + FILES_EVERY { return; }
        self.files_at = now.max(1);
        let (p, sha) = (self.k.model.clone(), self.k.sha.clone());
        if self.f_model.changed(&p) {
            let got = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| Model::from_bytes(&b, Some(&sha)));
            match got {
                Ok(m) => {
                    self.rec(serde_json::json!({"ev": "pp1_file", "what": "model", "ok": true, "path": p, "name": m.name, "sha256": m.sha256, "trees": m.trees(), "rows": m.rows, "thr": m.thr}), now);
                    self.line(format!("  PP1 MODEL loaded: {} sha256 {} ({} trees, {} self-test rows bit for bit, threshold {:e}) from {p}", m.name, &m.sha256[..12], m.trees(), m.rows, m.thr));
                    self.f_model.err = None; self.model = Some(m);
                }
                Err(e) => {
                    self.rec(serde_json::json!({"ev": "pp1_file", "what": "model", "ok": false, "path": p, "err": e, "in_use": self.model.as_ref().map(|m| m.sha256.clone())}), now);
                    self.line(format!("  PP1 MODEL NOT loaded ({e}): {}", if self.model.is_some() { "the one before stays" } else { "no decision until one loads" }));
                    self.f_model.err = Some(e);
                }
            }
        }
        let p = self.k.list.clone();
        if self.f_list.changed(&p) {
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| List::from_bytes(&b)) {
                Ok(l) => {
                    let age = (now / 1_000_000_000).saturating_sub(l.tape_end) as f64 / 3600.0;
                    self.rec(serde_json::json!({"ev": "pp1_file", "what": "list", "ok": true, "path": p, "sha256": l.sha256, "run": l.run, "wallets": l.main.len(), "wallets_b": l.b.len(), "experts": l.experts.len(), "age_h": (age * 100.0).round() / 100.0}), now);
                    self.line(format!("  PP1 LIST loaded: {} wallets (+ {}), {} experts, of tape {} ({age:.1} h old) sha256 {} from {p}", l.main.len(), l.b.len(), l.experts.len(), l.run, &l.sha256[..12]));
                    // the tries already counted have the old list's values: no decision until they are out of the window
                    if self.core.closed != 0 { self.gap_until = self.gap_until.max(self.core.closed + self.k.gap_slots); }
                    self.f_list.err = None; self.list = l;
                }
                Err(e) => {
                    self.rec(serde_json::json!({"ev": "pp1_file", "what": "list", "ok": false, "path": p, "err": e, "in_use": (!self.list.run.is_empty()).then(|| self.list.run.clone())}), now);
                    self.line(format!("  PP1 LIST NOT loaded ({e}): {}", if self.list.run.is_empty() { "no decision until one loads" } else { "the one before stays (until it is too old)" }));
                    self.f_list.err = Some(e);
                }
            }
        }
        let was = self.list_ok;
        self.list_ok = !self.list.run.is_empty() && self.age_h(now) <= self.k.age_h;
        if was && !self.list_ok { self.line(format!("  PP1 LIST TOO OLD ({:.1} h > {} h): no decision until a new one loads", self.age_h(now), self.k.age_h)); }
    }
    pub fn age_h(&self, now: u64) -> f64 { (now / 1_000_000_000).saturating_sub(self.list.tape_end) as f64 / 3600.0 }

    /// the main loop's tap: launches, curve trades
    pub fn curve(&mut self, launches: &[Pk], trades: &[Pk]) { for m in launches { self.core.on_launch(m); } for m in trades { self.core.on_curve(m, 1); } }
    /// a new connection: what the stream carried since the last tx is lost. No decision until pp1_gap_slots after its first tx
    pub fn broke(&mut self) { self.broken = true; self.n.breaks += 1; self.to_live(LIn::Gap); }
    fn live_on(&self) -> bool { self.lv.as_ref().is_some_and(|l| l.1.live.load(Ordering::SeqCst)) }
    fn mode_s(&self) -> &'static str { if self.live_on() { "live" } else { "log" } }
    fn to_live(&self, m: LIn) { if let Some((t, sh)) = &self.lv { if t.try_send(m).is_err() { sh.drop.fetch_add(1, Ordering::Relaxed); } } }
    /// what of a tx the live thread needs at once: our own txs, trades on the pools it sends for or holds
    fn live_tx(&self, x: &PTx) {
        if x.signer == self.user { self.to_live(LIn::Own(Box::new(x.clone()))); }
        if self.watch.is_empty() { return; }
        for (_, raw) in &x.evs {
            let Some(pool::Ev::Trade(t)) = pool::event(raw) else { continue };
            if self.watch.contains_key(&t.pool) { self.to_live(LIn::St { pool: t.pool, st: t.after(), coin_creator: t.coin_creator, fee_to: t.fee_to }); }
        }
    }
    /// one transaction of the stream
    pub fn feed(&mut self, x: PTx, lag: Option<i64>, now: u64) {
        let t0 = Instant::now();
        self.last_rx = now;
        if self.broken { self.broken = false; self.gap_until = self.gap_until.max(x.slot + self.k.gap_slots); }
        if x.slot > self.seen { self.seen = x.slot; self.t_seen.insert(x.slot, now); while self.t_seen.len() > 64 { self.t_seen.pop_first(); } }
        // when it came, against our slot clock: ms after the slot after its own began (negative: before); how many came after the slot they decide began
        if self.clock >= x.slot + 2 { self.n.after2 += 1; }
        if self.core.n.tx % 16 == 0 {
            if let Some(t1) = self.t_clock.get(&(x.slot + 1)) { self.lag_slot.add((x.t as f64 / 1e6 - *t1 as f64 / 1e6) as f32); }
            if let Some(l) = lag { self.lag_feed.add(l as f32 / 1e6); }
        }
        if self.lv.is_some() { self.live_tx(&x); }
        self.core.on_tx(x, &self.list);
        self.us_tx.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// the clock: our slot clock `clock` (0: none), close what is due, decide, the files, the status
    pub fn tick(&mut self, now: u64, clock: u64) {
        if clock > self.clock { self.clock = clock; self.t_clock.insert(clock, now); while self.t_clock.len() > 64 { self.t_clock.pop_first(); }
            let lead = &mut self.lead;
            self.pend.retain(|(ca, t)| if *ca <= clock { lead.add((now as f64 / 1e6 - *t as f64 / 1e6) as f32); false } else { true });
        }
        self.files(now);
        let stale = self.last_rx != 0 && now > self.last_rx + self.k.stale_ms * 1_000_000;
        if stale && !self.is_stale {
            self.is_stale = true; self.n.stale += 1;
            self.to_live(LIn::Gap);
            self.end_runs("stale", now);
            self.rec(serde_json::json!({"ev": "pp1_feed", "ok": false, "what": "silent", "ms": (now - self.last_rx) / 1_000_000, "slot": self.seen}), now);
            self.line(format!("  PP1 FEED: silent for {} ms: no decision until it runs again + {} slots", (now - self.last_rx) / 1_000_000, self.k.gap_slots));
        } else if !stale && self.is_stale { self.is_stale = false; self.gap_until = self.gap_until.max(self.seen + self.k.gap_slots); }
        // a full queue lost transactions: a gap too
        let d = self.sh.drop.load(Ordering::Relaxed);
        if d != self.drops { self.drops = d; self.gap_until = self.gap_until.max(self.seen + self.k.gap_slots); }
        loop {
            let x = if self.core.closed == 0 { if self.seen == 0 { break; } self.seen - 1 } else { self.core.closed + 1 };
            // a later slot shown for the grace time, or our clock already in the slot this one decides
            let shown = self.seen > x && self.t_seen.range(x + 1..).next().is_some_and(|(_, t)| now >= t + self.k.grace_ms * 1_000_000);
            let forced = !shown && self.clock >= x + 2 && self.seen >= x;
            if !(shown || forced) { break; }
            if forced { self.n.forced += 1; }
            self.close(x, now);
        }
        if now >= self.last_status + STATUS_EVERY.as_nanos() as u64 { if self.last_status != 0 { self.status(now); } self.last_status = now; }
    }
    /// close slot `x` and decide slot x + 2
    fn close(&mut self, x: u64, now: u64) {
        let t0 = Instant::now();
        let ca = x + pool::LAG_LO;
        self.dec.clear();
        let mut dec = std::mem::take(&mut self.dec);
        self.core.close_to(x, &self.list, self.model.as_ref(), &mut dec);
        let had = !dec.is_empty();
        let on = dec.iter().filter(|d| d.on).count() as u64;
        self.n.on += on;
        // fail closed: the decisions of these slots are not used
        let why = if !self.list_ok { Some("list") } else if self.is_stale { Some("stale") } else if self.broken || ca <= self.gap_until { Some("gap") } else { None };
        if let Some(w) = why { if on > 0 { *self.n.not_used.entry(w).or_default() += on; } dec.clear(); }
        let opened: Vec<u32> = dec.iter().filter(|d| d.on && !self.runs.open.iter().any(|r| r.pool == d.pool && r.hi + 1 == ca && ca - r.lo < self.k.split())).map(|d| d.pool).collect();
        let done = self.runs.slot(ca, &dec, self.k.split());
        for r in done { self.end_rec(r, why.unwrap_or("off"), now); }
        for p in &opened { self.arm_rec(*p, now); }
        if self.lv.is_some() { self.arm_live(ca, &dec, &opened); }
        self.new_pools(now);
        self.dec = dec;
        self.paper();
        // how long before the decided slot began (our clock) the decision was there: negative = after it began
        if had { match self.t_clock.get(&ca) { Some(t) => self.lead.add((*t as f64 / 1e6 - now as f64 / 1e6) as f32), None => self.pend.push((ca, now)) } }
        self.us_slot.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// the ON slots to the live thread (only while live), and whose trades it needs
    fn arm_live(&mut self, ca: u64, dec: &[Dec], opened: &[u32]) {
        let live = self.live_on();
        for d in dec.iter().filter(|d| d.on && live) {
            let p = &self.core.pools[d.pool as usize];
            let (Some(st), Some(prog)) = (p.st, p.base_prog) else { *self.n.not_used.entry("live_no_state").or_default() += 1; continue };
            self.watch.insert(p.pool, ca + 64);
            let id = PoolId { pool: p.pool, mint: p.mint, coin_creator: p.coin_creator, base_prog: prog, fee_to: p.fee_to.unwrap_or_default() };
            self.to_live(LIn::On { id, slot: ca, st, cw: self.ids.get(&d.pool).copied().unwrap_or(0), new: opened.contains(&d.pool) });
        }
        if ca % 16 == 0 || !self.watch.is_empty() && ca % 2 == 0 {
            if let Some((_, sh)) = &self.lv { for (p, ..) in sh.held.lock().unwrap_or_else(|e| e.into_inner()).iter() { self.watch.insert(*p, ca + 64); } }
            self.watch.retain(|_, u| *u >= ca);
        }
    }
    /// the followed pools' trades of the closed slot for the paper thread, one message per tx
    fn paper(&mut self) {
        if self.core.out_trades.is_empty() { return; }
        let v = std::mem::take(&mut self.core.out_trades);
        if super::ps70_paper::on() {
            let mut i = 0;
            while i < v.len() {
                let mut j = i;
                let mut tr = Vec::new();
                while j < v.len() && (v[j].0, v[j].1) == (v[i].0, v[i].1) { let (p, t) = (&self.core.pools[v[j].3 as usize], &v[j].4); let st = t.after(); tr.push((p.mint, t.user, t.buy, t.q, t.base, st.quote.saturating_add(st.vq), st.base)); j += 1; }
                super::ps70_paper::pool_trades(v[i].0, v[i].1 as u64, v[i].2, tr);
                self.n.pool_msgs += 1;
                i = j;
            }
        }
        self.core.out_trades = v; self.core.out_trades.clear();
    }
    fn new_pools(&mut self, now: u64) {
        while self.npools < self.core.pools.len() {
            let p = &self.core.pools[self.npools];
            let r = serde_json::json!({"ev": "pp1_pool", "name": NAME, "mint": b58(&p.mint), "pool": b58(&p.pool), "slot": p.slot, "idx": p.idx, "quote0": sol_j(p.quote0), "curve_trades": self.core.ncurve(&p.mint)});
            self.npools += 1;
            self.rec(r, now);
        }
    }
    fn arm_rec(&mut self, p: u32, now: u64) {
        let Some(r) = self.runs.open.iter().find(|r| r.pool == p) else { return };
        self.cw += 1; self.n.windows += 1;
        self.ids.insert(p, self.cw);
        let pl = &self.core.pools[p as usize];
        let j = serde_json::json!({"ev": "pp1_arm", "name": NAME, "mode": self.mode_s(), "mint": b58(&pl.mint), "pool": b58(&pl.pool), "cw": self.cw, "lo": r.lo, "part": r.part, "score": r7(r.score), "sum5": r7(r.sum5),
            "price": pl.st.map(|s| s.price()), "vsol": pl.st.map(|s| s.qv()), "fee_bps": pl.st.map(|s| s.fee_bps()), "age": r.lo - pl.slot, "clock": self.clock});
        self.rec(j, now);
    }
    fn end_rec(&mut self, r: Run, why: &'static str, now: u64) {
        *self.n.ends.entry(why).or_default() += 1;
        let pl = &self.core.pools[r.pool as usize];
        let mut j = serde_json::json!({"ev": "pp1_window_end", "name": NAME, "mode": self.mode_s(), "mint": b58(&pl.mint), "pool": b58(&pl.pool), "cw": self.ids.remove(&r.pool), "w": null, "why": why, "lo": r.lo, "hi": r.hi, "part": r.part,
            "score": r7(r.score), "best": r7(r.best), "sum5": r7(r.sum5), "k": self.k.k, "size": self.k.size, "drop": self.k.limit, "exit": self.k.exit, "fee_bps": pl.st.map(|s| s.fee_bps())});
        if self.k.xlog { j["x"] = r.first.iter().map(|v| if v.is_nan() { serde_json::Value::Null } else { serde_json::json!(*v) }).collect::<Vec<_>>().into(); }
        self.rec(j, now);
    }
    pub fn end_runs(&mut self, why: &'static str, now: u64) { for r in self.runs.finish() { self.end_rec(r, why, now); } }

    pub fn json(&self, now: u64) -> serde_json::Value {
        let (c, sh) = (&self.core.n, &self.sh);
        let o = Ordering::Relaxed;
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) };
        serde_json::json!({"name": NAME, "pools": self.core.pools.len(), "launches": self.core.n_launches(), "slots": c.slots, "tx": c.tx, "trades": c.trades, "tries": c.tries, "tries_failed": c.tries_failed, "listed": c.listed,
            "cands": c.cands, "on": self.n.on, "windows": self.n.windows, "open": self.runs.open.len(), "ends": self.n.ends, "not_used": self.n.not_used, "chain_breaks": c.breaks, "unlaunched": c.unlaunched, "small": c.small, "second": c.second,
            "bad_events": c.bad_ev, "twice": c.dup, "late": {"tx": c.late_tx, "trades": c.late_trades, "listed": c.late_listed, "after_decision_slot": self.n.after2, "forced_slots": self.n.forced},
            "list": {"ok": self.list_ok, "run": self.list.run, "wallets": self.list.main.len(), "age_h": if self.list.run.is_empty() { None } else { Some((self.age_h(now) * 100.0).round() / 100.0) }, "err": self.f_list.err},
            "model": {"ok": self.model.is_some(), "sha": self.model.as_ref().map(|m| m.sha256[..12].to_string()), "err": self.f_model.err},
            "feed": {"rx": sh.rx.load(o), "drop": sh.drop.load(o), "conns": sh.conns.load(o), "errs": sh.errs.load(o), "last_err": sh.last_err.lock().unwrap_or_else(|e| e.into_inner()).clone(), "silent": self.is_stale, "silences": self.n.stale, "new_connections": self.n.breaks,
                "tap_drop": sh.tap_drop.load(o), "slot": self.seen, "closed": self.core.closed, "clock": self.clock, "buffered": self.core.buffered()},
            "ms": {"after_slot_end": pc(&self.lag_slot), "provider_lag": pc(&self.lag_feed), "before_decided_slot": pc(&self.lead)},
            "speed_us": {"tx": pc(&self.us_tx), "slot": pc(&self.us_slot)}, "paper_msgs": self.n.pool_msgs})
    }
    fn status(&mut self, now: u64) {
        let mut j = self.json(now);
        j["ev"] = "pp1_status".into(); j["mode"] = self.mode_s().into();
        if let Some((_, sh)) = &self.lv { j["live"] = sh.stat.lock().unwrap_or_else(|e| e.into_inner()).clone(); }
        let c = &self.core.n;
        let (ls, ld) = (self.lag_slot.pct(), self.lead.pct());
        let lt = self.lv.as_ref().map(|(_, sh)| ps95_live::line(&sh.stat.lock().unwrap_or_else(|e| e.into_inner()))).unwrap_or_default();
        self.line(format!("PP1 status: {} | pools {} | listed tries {} ON slots {} in {} window(s) (open {}) | not used {:?} | list {} ({:.1} h) model {} | feed {} txs, {} dropped, {} errors{} | came {:.0} / {:.0} ms after the slot's end (p50 / p99), {} listed tries + {} trades late | decided {:.0} ms before the slot (p50) | per tx {:.1} / {:.1} us, per slot {:.0} / {:.0} us{lt}",
            self.mode_s().to_uppercase(), self.core.pools.len(), c.listed, self.n.on, self.n.windows, self.runs.open.len(), self.n.not_used, if self.list_ok { "ok" } else { "NOT USABLE" }, if self.list.run.is_empty() { 0.0 } else { self.age_h(now) }, if self.model.is_some() { "ok" } else { "MISSING" },
            self.sh.rx.load(Ordering::Relaxed), self.sh.drop.load(Ordering::Relaxed), self.sh.errs.load(Ordering::Relaxed), if self.is_stale { " SILENT" } else { "" }, ls.0, ls.1, c.late_listed, c.late_trades, ld.0,
            self.us_tx.pct().0, self.us_tx.pct().1, self.us_slot.pct().0, self.us_slot.pct().1));
        self.rec(j, now);
    }
}

/// THE CORE THREAD
fn core_thread(mut k: Ker, feed: crossbeam_channel::Receiver<FeedMsg>, ctl: crossbeam_channel::Receiver<CIn>, slot: Arc<Shared>) {
    let idle = Duration::from_millis(4);
    let mut last_tick = Instant::now();
    k.tick(now_ns(), slot.cur_slot());
    loop {
        crossbeam_channel::select! {
            recv(feed) -> m => match m { Ok(Some((x, lag))) => k.feed(x, lag, now_ns()), Ok(None) => k.broke(), Err(_) => std::thread::sleep(idle) },
            recv(ctl) -> m => match m {
                Ok(CIn::Curve(l, t)) => k.curve(&l, &t),
                Ok(CIn::Set(x)) => k.set(*x),
                Ok(CIn::Live(t, sh)) => k.lv = Some((t, sh)),
                Ok(CIn::Finish(r)) => { let now = now_ns(); k.end_runs("stopped", now); let _ = r.send(k.json(now)); return; }
                Ok(CIn::Stop) | Err(_) => { k.end_runs("stopped", now_ns()); return; }
            },
            default(idle) => {}
        }
        if last_tick.elapsed() >= Duration::from_millis(2) { last_tick = Instant::now(); k.tick(now_ns(), slot.cur_slot()); }
    }
}

/// THE FEED THREAD: its own connection, reconnecting until told to stop
pub(super) fn feed_thread(f: arbx::config::Feed, include: Vec<String>, stop: Arc<AtomicBool>, sh: Arc<FeedSh>, tx: crossbeam_channel::Sender<FeedMsg>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    let url = f.url.clone().unwrap_or_default();
    let token = f.token().ok().flatten();
    let err = |e: String| { sh.errs.fetch_add(1, Ordering::Relaxed); *sh.last_err.lock().unwrap_or_else(|x| x.into_inner()) = redact(&e).chars().take(200).collect(); };
    while !stop.load(Ordering::SeqCst) {
        sh.conns.fetch_add(1, Ordering::Relaxed);
        // in the queue's own order: everything before it came from the old connection (this thread may wait, nothing else does)
        while tx.send_timeout(None, Duration::from_millis(200)).is_err() { if stop.load(Ordering::SeqCst) { return; } }
        let r = rt.block_on(arbx::feeds::grpc::pool::pool_once(&url, token.as_deref(), f.token_header.as_deref(), include.clone(), &mut |x, lag| {
            if stop.load(Ordering::Relaxed) { return false; }
            sh.rx.fetch_add(1, Ordering::Relaxed);
            sh.last_rx.store(x.t, Ordering::Relaxed);
            if tx.try_send(Some((x, lag))).is_err() { sh.drop.fetch_add(1, Ordering::Relaxed); }
            true
        }));
        if let Err(e) = r { err(format!("{e:#}")); }
        if stop.load(Ordering::SeqCst) { break; }
        std::thread::sleep(Duration::from_secs(1));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Pp1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, first_done: bool, pub mode: M3, pub held: bool, live_said: bool, pub k: Keys,
    /// the core thread's control queue: Some = the arm runs (on_exec's one branch)
    pub tap: Option<crossbeam_channel::Sender<CIn>>, pub sh: Arc<FeedSh>, core_h: Option<std::thread::JoinHandle<()>>, dead: bool,
    /// the feed thread's stop flag; the stream's side of the queue (kept: a changed feed gets a new thread, the core thread keeps its pools)
    feed_stop: Option<Arc<AtomicBool>>,
    pub feed_tx: Option<crossbeam_channel::Sender<FeedMsg>>, pub no_threads: bool,
    pub ctl_changes: u64, pub ctl_errors: u64, us_tap: Ring,
    /// stage 2: the live thread's queue (Some: it was started in this run), its flags, its handle; it died; tests: its state driven by hand
    pub l_tx: Option<crossbeam_channel::Sender<LIn>>, pub l_sh: Arc<LSh>, l_h: Option<std::thread::JoinHandle<()>>, l_dead: bool,
    /// new keys a full queue did not take (sent again at the next tick); "off" waits until nothing of the live path is open
    set_due: bool, stop_due: bool,
    #[cfg(test)]
    pub test_paths: Option<Arc<send::Paths>>,
    #[cfg(test)]
    pub test_lv: Option<(ps95_live::Lv, crossbeam_channel::Receiver<LIn>)>,
    /// tests: the queues' other ends, read by nobody (threads that hang)
    #[cfg(test)]
    pub parked: Option<(crossbeam_channel::Receiver<FeedMsg>, crossbeam_channel::Receiver<CIn>)>,
}
impl Default for Pp1 {
    fn default() -> Pp1 { Pp1 { ctl: None, used: false, first_done: false, mode: M3::Off, held: false, live_said: false, k: Keys::default(), tap: None, sh: Arc::new(FeedSh::default()), core_h: None, dead: false, feed_stop: None, feed_tx: None, no_threads: false, ctl_changes: 0, ctl_errors: 0, us_tap: Ring::default(), l_tx: None, l_sh: Arc::new(LSh::default()), l_h: None, l_dead: false, set_due: false, stop_due: false, #[cfg(test)] test_paths: None, #[cfg(test)] test_lv: None, #[cfg(test)] parked: None } }
}

impl PsLive {
    pub(super) fn pp1_start(&mut self) {
        self.pp1 = Pp1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.pp1_ctl_check(true);
    }
    pub(super) fn pp1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.pp1.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.pp1.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.pp1.ctl.as_mut() { c.1 = mt; }
        let (cur, cap) = (self.pp1.k.clone(), self.cfg.size_cap);
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, &cur, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", &cur, cap), Err(e) => Err(e.to_string()) };
        self.pp1_apply(got, &path);
    }
    fn pp1_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip95").is_none() { r["dip95"] = true.into(); } r["t"] = now_ns().into();
        self.rec(r);
        self.line(l);
    }
    pub(super) fn pp1_state(&self) -> serde_json::Value {
        let mut j = serde_json::json!({K_MODE: self.pp1.mode.s()});
        for (k, v) in self.pp1.k.state() { j[k] = v; }
        j
    }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn pp1_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.pp1.first_done;
        self.pp1.first_done = true;
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.pp1.used = true; }
        if !self.pp1.used { return; }
        for (k, e) in c.errs.clone() {
            self.pp1.ctl_errors += 1;
            self.pp1_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip95: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.pp1_state();
        let mut want = match c.mode { Kv::Absent => M3::Off, Kv::Val(m) => m, Kv::Bad => self.pp1.mode };
        if want == M3::Live {
            if first { self.pp1.held = true; }
            let why = if self.pp1.held { Some("held".to_string()) } else { self.pp1_live_err(&c.k) };
            if let Some(e) = why {
                want = M3::Log;
                // said once for as long as the file says "live", never silently ignored
                if !std::mem::replace(&mut self.pp1.live_said, true) {
                    self.pp1_out(false, serde_json::json!({"key": K_MODE, "err": e, "kept": "log", "path": path}),
                        format!("  PRESEND LIVE LEDGER MODES dip95: \"{K_MODE}\" \"live\" {}: log", if self.pp1.held { "is HELD (write \"log\" first, then \"live\")".to_string() } else { format!("REFUSED ({e})") }));
                }
            } else { self.pp1.live_said = false; }
        } else {
            self.pp1.held = false; self.pp1.live_said = false;
            // a cap that was reached is forgotten with the "log": the next "live" counts on (its counters are the run's)
            *self.pp1.l_sh.budget.lock().unwrap_or_else(|e| e.into_inner()) = None;
            self.pp1.l_sh.cap.store(false, Ordering::SeqCst);
        }
        self.pp1.mode = want;
        let ch_k = self.pp1.k != c.k;
        let feed_was = (self.pp1.k.feed.clone(), self.pp1.k.include.clone());
        self.pp1.k = c.k;
        self.pp1.stop_due = want == M3::Off && !self.pp1_idle();
        if self.pp1.stop_due { self.line("  PP1 OFF: a position or a try is still open: no buy from here, its stream stays until that is over".into()); }
        else if want == M3::Off { self.pp1_threads_stop(); } else if self.pp1.tap.is_none() { self.pp1_threads_start(); }
        else if ch_k {
            self.pp1.set_due = true;
            // another stream: a new feed thread into the same queue; the silence between them is a gap like any other (no decision, pp1_gap_slots)
            if feed_was != (self.pp1.k.feed.clone(), self.pp1.k.include.clone()) { self.pp1_feed_stop(); self.pp1_feed_start(); }
        }
        if ch_k && self.pp1.l_tx.is_some() { self.pp1.set_due = true; }
        self.pp1_set();
        if want == M3::Live { self.pp1_live_start(); }
        self.pp1.l_sh.live.store(self.pp1.mode == M3::Live, Ordering::SeqCst);
        let now_s = self.pp1_state();
        if now_s != was {
            self.pp1.ctl_changes += 1;
            let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
            for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
            let m = self.pp1_meaning();
            self.pp1_out(true, serde_json::json!({"dip95": ch, "was": {"dip95": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip95: {} ({path}) | {m}", txt.join(", ")));
        }
    }
    /// the new keys to both threads; a full queue: again at the next tick
    fn pp1_set(&mut self) {
        if !std::mem::take(&mut self.pp1.set_due) { return; }
        let k = &self.pp1.k;
        let a = self.pp1.tap.as_ref().is_none_or(|t| !matches!(t.try_send(CIn::Set(Box::new(k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))));
        let b = self.pp1.l_tx.as_ref().is_none_or(|t| !matches!(t.try_send(LIn::Set(Box::new(k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))));
        self.pp1.set_due = !(a && b);
    }
    fn pp1_meaning(&self) -> String {
        let k = &self.pp1.k;
        match self.pp1.mode {
            M3::Off => format!("{NAME} OFF: nothing, no feed"),
            m => format!("{NAME} {}: PumpSwap pools of pump tokens opened with > {} SOL, slots with REC(s-6..s-2) > {} scored by the model{} | {} {} SOL, {} tries a slot, limit {:.0}% price drop, sold {} slots after the buy | {}",
                m.s().to_uppercase(), k.min_open as f64 / 1e9, k.min5, k.thr.map(|t| format!(" (threshold {t:e})")).unwrap_or_default(), if m == M3::Live { "BUYS" } else { "would buy" }, k.size as f64 / 1e9, k.k, k.limit * 100.0, k.exit,
                if m == M3::Live { format!("caps: {} fills, failed tries {} SOL, loss {} SOL, {} windows, {} pools at once", k.l.max_fills, k.l.fee_cap as f64 / 1e9, k.l.loss_cap as f64 / 1e9, k.l.max_windows, k.l.max_open) } else { "paper only, nothing sent".to_string() }),
        }
    }
    /// why "live" cannot be (None: it can)
    fn pp1_live_err(&self, k: &Keys) -> Option<String> {
        if self.cfg.dry { return Some("a dry run".into()); }
        if self.pp1.dead || self.pp1.l_dead { return Some("its thread died in this run".into()); }
        if k.l.lanes.is_empty() { return Some("pp1_lanes names no lane".into()); }
        if k.l.sell_lanes().is_empty() { return Some("pp1_sell_lanes names no lane".into()); }
        // both arms would use one token account per mint: a balance could not be told apart
        if self.gd67.mode == super::ps52_predl7::Mode::Live || !self.gd67.pos.is_empty() { return Some("the GD arm is live or holds a position (one token account per mint)".into()); }
        let Some(ps) = self.pp1_paths() else { return Some("no send paths".into()) };
        if let Some(l) = k.l.lanes.iter().chain(k.l.sell_lanes()).find(|l| ps.index(&l.lane).is_none()) { return Some(format!("lane {} is not one of this run's send paths", l.lane)); }
        if SLOT_GUARD.get().is_none() { return Some("no slot guard in this run".into()); }
        None
    }
    fn pp1_paths(&self) -> Option<Arc<send::Paths>> {
        #[cfg(test)]
        if let Some(p) = &self.pp1.test_paths { return Some(p.clone()); }
        ALL_PATHS.get().cloned()
    }
    /// the live thread (once per run, at the first "live"); the core thread gets its queue
    fn pp1_live_start(&mut self) {
        if self.pp1.l_tx.is_none() {
            let Some(paths) = self.pp1_paths() else { self.pp1.mode = M3::Log; return };
            let (tx, rx) = crossbeam_channel::bounded::<LIn>(ps95_live::Q_LIVE);
            #[cfg(test)]
            if self.pp1.no_threads {
                let l = ps95_live::Lv::new(self.pp1.k.clone(), self.user, self.key.clone(), self.rpc.clone(), self.out.clone(), self.pp1.l_sh.clone(), ps95_live::Wire::Test(paths, Vec::new()), true);
                self.pp1.test_lv = Some((l, rx)); self.pp1.l_tx = Some(tx);
                if let Some(t) = self.pp1.tap.as_ref() { let _ = t.try_send(CIn::Live(self.pp1.l_tx.clone().unwrap(), self.pp1.l_sh.clone())); }
                return;
            }
            let Ok(h) = tokio::runtime::Handle::try_current() else { self.pp1.mode = M3::Log; self.line("  PP1 LIVE: no async runtime here: log".into()); return };
            let l = ps95_live::Lv::new(self.pp1.k.clone(), self.user, self.key.clone(), self.rpc.clone(), self.out.clone(), self.pp1.l_sh.clone(), ps95_live::Wire::Paths(paths, h), self.cfg.dry);
            let clock = self.sh.clone();
            match std::thread::Builder::new().name("pp1-live".into()).spawn(move || ps95_live::live_thread(l, rx, clock)) {
                Ok(h) => { self.pp1.l_h = Some(h); self.pp1.l_tx = Some(tx); self.pp1.l_dead = false; }
                Err(e) => { self.pp1.mode = M3::Log; self.line(format!("  PP1 LIVE: no thread ({e}): log")); return; }
            }
        }
        if let (Some(t), Some(l)) = (self.pp1.tap.as_ref(), self.pp1.l_tx.clone()) { let _ = t.try_send(CIn::Live(l, self.pp1.l_sh.clone())); }
    }
    /// nothing of the live path is open (a dead thread holds the run no longer: its positions were called out)
    pub(super) fn pp1_idle(&self) -> bool { self.pp1.l_tx.is_none() || self.pp1.l_dead || ps95_live::idle(&self.pp1.l_sh) }
    pub(super) fn pp1_open(&self) -> u64 { if self.pp1.l_tx.is_none() || self.pp1.l_dead { 0 } else { self.pp1.l_sh.open.load(Ordering::SeqCst) } }
    pub(super) fn pp1_why(&self) -> String { format!("POOL: {} position(s) open, {} tries unresolved", self.pp1.l_sh.open.load(Ordering::SeqCst), self.pp1.l_sh.pend.load(Ordering::SeqCst)) }
    fn pp1_live_tick(&mut self) {
        if self.pp1.l_tx.is_none() { return; }
        // a stop of the run (or a kill switch) reaches the thread within one tick: no buy, everything sold
        self.pp1.l_sh.stop.store(matches!(self.stopped, Some("run_end") | Some("run_stopping") | Some("kill_switch")) || self.stopped.is_some() && DIP_NO_FIRE.load(Ordering::Relaxed), Ordering::SeqCst);
        if self.pp1.stop_due && self.pp1_idle() { self.pp1.stop_due = false; self.pp1_threads_stop(); }
        if self.pp1.mode == M3::Live && self.gd67.mode == super::ps52_predl7::Mode::Live {
            self.pp1.mode = M3::Log; self.pp1.held = true; self.pp1.l_sh.live.store(false, Ordering::SeqCst);
            self.pp1_out(true, serde_json::json!({"dip95": {K_MODE: "log"}, "was": {"dip95": {K_MODE: "live"}}, "why": "the GD arm went live"}), format!("  PRESEND LIVE LEDGER MODES dip95: {K_MODE} \"live\" -> \"log\" (the GD arm went live: one token account per mint)"));
        }
        if self.pp1.mode == M3::Live {
            let b = *self.pp1.l_sh.budget.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(w) = b {
                self.pp1.mode = M3::Log; self.pp1.held = true; self.pp1.live_said = false;
                self.pp1_out(true, serde_json::json!({"dip95": {K_MODE: "log"}, "was": {"dip95": {K_MODE: "live"}}, "why": format!("cap {w}")}), format!("  PRESEND LIVE LEDGER MODES dip95: {K_MODE} \"live\" -> \"log\" (cap {w})"));
            }
        }
        if !self.pp1.l_dead && self.pp1.l_h.as_ref().is_some_and(|h| h.is_finished()) {
            self.pp1.l_dead = true; self.pp1.l_sh.live.store(false, Ordering::SeqCst); if self.pp1.mode == M3::Live { self.pp1.mode = M3::Log; }
            let held: Vec<String> = self.pp1.l_sh.held.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(p, m, n)| format!("mint {} pool {} tokens {n}", b58(m), b58(p))).collect();
            let held = if self.pp1.l_sh.open.load(Ordering::SeqCst) == 0 { Vec::new() } else { held };
            self.rec(serde_json::json!({"ev": "pp1_feed", "ok": false, "what": "live thread died", "held": held, "t": now_ns()}));
            self.line(format!("  PP1: its live thread DIED: no more buys. {}", if held.is_empty() { "It held nothing.".into() } else { format!("SELL BY HAND: {}", held.join("; ")) }));
            if !self.cfg.dry { tg::raise(arbx::alerts::Level::Critical, "dip_pp1_dead", "dead", "🛑", "Pool arm: its live thread died", arbx::alerts::format::Body::new().txt(&if held.is_empty() { "it held nothing".to_string() } else { format!("sell by hand: {}", held.join("; ")) }), false); }
        }
    }
    fn pp1_threads_start(&mut self) {
        let sh = Arc::new(FeedSh::default());
        let (ftx, frx) = crossbeam_channel::bounded::<FeedMsg>(Q_FEED);
        let (ctx, crx) = crossbeam_channel::bounded::<CIn>(Q_TAP);
        let ker = Ker::new(self.pp1.k.clone(), self.user, self.out.clone(), sh.clone());
        self.pp1.sh = sh.clone(); self.pp1.dead = false;
        #[cfg(test)]
        if self.pp1.no_threads { self.pp1.tap = Some(ctx); self.pp1.feed_tx = Some(ftx); self.pp1.parked = Some((frx, crx)); return; }
        let clock = self.sh.clone();
        match std::thread::Builder::new().name("pp1-core".into()).spawn(move || core_thread(ker, frx, crx, clock)) {
            Ok(h) => { self.pp1.core_h = Some(h); self.pp1.tap = Some(ctx); }
            Err(e) => { self.rec(serde_json::json!({"ev": "pp1_feed", "ok": false, "what": "no core thread", "err": e.to_string(), "t": now_ns()})); return; }
        }
        self.pp1.feed_tx = Some(ftx);
        self.pp1_feed_start();
    }
    fn pp1_feed_stop(&mut self) { if let Some(s) = self.pp1.feed_stop.take() { s.store(true, Ordering::SeqCst); } }
    fn pp1_feed_start(&mut self) {
        if self.pp1.core_h.is_none() { return; }
        let Some(ftx) = self.pp1.feed_tx.clone() else { return };
        let want = self.pp1.k.feed.clone();
        let f = PP1_FEEDS.get().and_then(|v| match &want { Some(n) => v.iter().find(|f| f.name == *n).cloned(), None => v.first().cloned() });
        let Some(f) = f else {
            self.rec(serde_json::json!({"ev": "pp1_feed", "ok": false, "what": "none", "err": "no such yellowstone-tx feed in the run's config: the arm sees no pool", "want": want, "t": now_ns()}));
            self.line(format!("  PP1 FEED: NONE ({}): the arm sees no pool", want.map_or("no yellowstone-tx [[feed]] in the run's config".into(), |n| format!("no yellowstone-tx [[feed]] named {n}"))));
            return;
        };
        let (name, sh, stop) = (f.name.clone(), self.pp1.sh.clone(), Arc::new(AtomicBool::new(false)));
        self.pp1.feed_stop = Some(stop.clone());
        let include: Vec<String> = std::iter::once(&arbx::gd::PUMPSWAP as &Pk).chain(self.pp1.k.include.iter()).map(b58).collect();
        let more = include.len() - 1;
        let ok = std::thread::Builder::new().name("pp1-feed".into()).spawn(move || feed_thread(f, include, stop, sh, ftx)).is_ok();
        self.rec(serde_json::json!({"ev": "pp1_feed", "ok": ok, "what": "started", "feed": name, "include": "PumpSwap", "include_more": more, "failed": true, "t": now_ns()}));
        self.line(format!("  PP1 FEED: its own PumpSwap stream on {name}'s endpoint {} (failed and do-nothing txs included)", if ok { "started" } else { "FAILED TO START" }));
    }
    fn pp1_threads_stop(&mut self) {
        let Some(t) = self.pp1.tap.take() else { return };
        self.pp1_feed_stop();
        // never waits: the core ends by itself on the Stop, or when the queue's sender goes
        let _ = t.try_send(CIn::Stop);
        self.pp1.feed_tx = None; self.pp1.core_h = None;
        self.rec(serde_json::json!({"ev": "pp1_feed", "ok": true, "what": "stopped", "t": now_ns()}));
    }
    /// ONE EXECUTED TX, at the END of on_exec (one branch with the arm off): its launches and curve trades to the core thread. Never waits
    #[inline]
    pub(super) fn pp1_exec(&mut self, x: &arbx::feeds::ExecInfo) {
        let Some(t) = self.pp1.tap.as_ref() else { return };
        if !x.ok || (x.creates.is_empty() && x.trades.is_empty()) { return; }
        let t0 = Instant::now();
        let m = CIn::Curve(x.creates.iter().map(|c| c.mint).collect(), x.trades.iter().filter(|e| e.vsol > 0).map(|e| e.mint).collect());
        if t.try_send(m).is_err() { self.pp1.sh.tap_drop.fetch_add(1, Ordering::Relaxed); }
        self.pp1.us_tap.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    pub(super) fn pp1_tick(&mut self) {
        self.pp1_ctl_check(false);
        self.pp1_set();
        self.pp1_live_tick();
        if !self.pp1.dead && self.pp1.core_h.as_ref().is_some_and(|h| h.is_finished()) {
            self.pp1.dead = true; self.pp1.tap = None; self.pp1_feed_stop();
            // no decisions any more: no buys; what is open leaves on the live thread's clock
            self.pp1.l_sh.live.store(false, Ordering::SeqCst); if self.pp1.mode == M3::Live { self.pp1.mode = M3::Log; }
            self.rec(serde_json::json!({"ev": "pp1_feed", "ok": false, "what": "core thread died", "t": now_ns()}));
            self.line("  PP1: its core thread DIED: the pool arm is off for this run (nothing else is touched)".into());
        }
    }
    pub(super) fn pp1_fs(&self) -> Option<serde_json::Value> { self.pp1.used.then(|| self.pp1_state()) }
    /// run_end: the core thread's numbers (waits up to 3 s); None: "pp1" never on
    pub(super) fn pp1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.pp1.used { return None; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let mut j = match self.pp1.tap.take() {
            Some(t) if !self.pp1.no_threads => { let sent = t.send_timeout(CIn::Finish(tx), Duration::from_secs(1)).is_ok(); if sent { rx.recv_timeout(Duration::from_secs(2)).unwrap_or_else(|_| serde_json::json!({"err": "no answer from the core thread"})) } else { serde_json::json!({"err": "the core thread takes nothing"}) } }
            _ => serde_json::json!({}),
        };
        self.pp1_feed_stop();
        if let Some(t) = self.pp1.l_tx.take() {
            let (tx, rx) = crossbeam_channel::bounded(1);
            j["live"] = if self.pp1.l_dead || t.send_timeout(LIn::Finish(tx), Duration::from_secs(1)).is_err() { serde_json::json!({"err": "no live thread", "last": self.pp1.l_sh.stat.lock().unwrap_or_else(|e| e.into_inner()).clone()}) }
                else { rx.recv_timeout(Duration::from_secs(2)).unwrap_or_else(|_| self.pp1.l_sh.stat.lock().unwrap_or_else(|e| e.into_inner()).clone()) };
        }
        let p = self.pp1.us_tap.pct();
        j["mode"] = self.pp1.mode.s().into(); j["dead"] = self.pp1.dead.into(); j["ctl_changes"] = self.pp1.ctl_changes.into(); j["ctl_errors"] = self.pp1.ctl_errors.into(); j["tap_us"] = serde_json::json!([p.0, p.1]); j["keys"] = self.pp1_state();
        Some(j)
    }
}

#[cfg(test)]
#[path = "dip95_pp1_tests.rs"]
mod dip95_pp1_tests;
