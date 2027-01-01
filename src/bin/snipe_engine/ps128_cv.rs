// =====================================================================================================================
// dip121 CV, Coin Value ("cv_mode"): off (absent: nothing of this runs, the engine is dip120's) | log. "live" is REFUSED ALOUD: CV has no sending part. The model and its
// rules are src/cv.rs (the study sniper-cv-0101, form frozen 1 Jan 2027). NOTHING HERE CAN SEND: this file holds no lane, no key, no signer, no size and no budget; what
// leaves it are journal records and lines (`dip121_nothing_can_be_sent` reads the text).
//
// AN ARM OF ITS OWN  No score, pick or filter of any other arm comes in here and none of CV goes to them: its own thread ("cv-core", below the main loop's priority), its
//   own copy of each executed pump tx over its own bounded queue (one try_send at the very end of on_exec), its own PumpSwap stream ("cv-feed", its own subscription:
//   successful transactions only), its own coins, tables, files, keys and counts. The main loop never waits for it: a full queue is this arm's loss alone (counted, said
//   once); a panic in here ends this arm alone.
// THE FORECAST  at every trade of .15 SOL or more of a standard coin (V 32 or more; pool, or V at most 110): 137 inputs, 4 models, the largest. THE BOOK is paper: a
//   would-buy over .05 with no bag open in the coin, at one of the measured landings; a would-sale under -.031 at a later moment, or 1,000 slots; a full curve waits for
//   the pool. Every number of money is MODELLED and says so.
// THE DAY  one turn a day at "cv_turn_utc" (the study's tapes start then): coins, holders, launches, pools and the counts "earlier the same day" are forgotten, as each
//   tape knows nothing from before. A start in the middle of a day is a tape that begins then: every record says since which slot its tables run.
// FAIL CLOSED  No file, a wrong sha256, a sleeping record that cannot be read, a launch the side channel did not tell: no would-buy; said once. Trades lost at a full
//   queue, a silent feed, a pool stream that came back: the coins alive then give no would-buy until the day's turn; the next ones do.
// KEYS  cv_mode off | log · cv_pools on | off (off: curve trades only, no stream; every record says so) · cv_model + _sha256 (CVM: the 4 LightGBM texts) · cv_table +
//   _sha256 (CVT: the wallet tables, the measured landings, the tip accounts; they end with the tape of 29 Dec and age: every record says their age) · cv_turn_utc
//   "03:45" · cv_feed (a yellowstone-tx [[feed]]'s name; absent = the first) · cv_ours (more wallets of ours) · cv_by (who set it) · cv_tape, cv_dump (a replay only)
// RECORDS  cv_start · cv_switch · cv_file · cv_pick (a would-buy) · cv_land (its paper buy: bought or lost) · cv_after (what others did behind it) · cv_exit (a
//   would-sale and its paper result at the landing and at the trigger) · cv_grad (curve full, the pool's first trade) · cv_status 30 s after the first trade, then every
//   10 minutes, and at the end · run_end and the filter state: "dip121_cv".
// dip122  "live" exists only in a run started with `--presend-live-cv on`: the buying and selling part is ps129_cvlive.rs. This file still holds no lane, no key and no signer: what leaves it for that
//   part is a pick (only while it asks for them: `Tie::want`) and the trades of the coins it has. Without the option everything here is dip121's. Files that change while it runs: the old ones are
//   let go BEFORE the new ones are read (never two sets in memory).
// =====================================================================================================================
use super::ps129_cvlive as lv;
use super::*;
use arbx::cv::{self, Core, CurveEv, LaunchIn, Models, Mom, Out as Bk, Table, Tape};
use arbx::feeds::clock::now_ns;
use arbx::feeds::grpc::cv as feed;
use arbx::cv_live::PoolI;
use arbx::gd::PoolSt;
use std::collections::BTreeMap;

const CTL_EVERY: Duration = Duration::from_secs(10);
pub const Q_TAP: usize = 32_768;
const CORE_NICE: i32 = 10;
/// so many slots without a pump trade: the feed had a hole
const SILENT: u32 = 25;
const SLOT_S: f64 = 0.2163;
const STATUS_NS: u64 = 600_000_000_000;
const STATUS_FIRST_NS: u64 = 30_000_000_000;
/// a transaction whose feed time is so far off the clock comes from a replay of recorded slots
const REPLAY_NS: u64 = 600_000_000_000;
/// the pool stream is silent when it showed nothing for so long while pump trades come
const POOL_SILENT_NS: u64 = 20_000_000_000;
pub const NO_LIVE: &str = "REFUSED: CV has no sending part (nothing of it can buy or sell); the mode in force stays";

// ---------------------------------------------------------------------------------------------------------------- the keys
pub const K_MODE: &str = "cv_mode";
pub const KEYS: [&str; 11] = ["cv_pools", "cv_model", "cv_model_sha256", "cv_table", "cv_table_sha256", "cv_turn_utc", "cv_feed", "cv_ours", "cv_by", "cv_tape", "cv_dump"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlV { pub path: Option<String>, pub sha: Option<String> }
#[derive(Clone, Debug, PartialEq)]
pub struct KeysV { pub pools: bool, pub model: FlV, pub table: FlV, /// minutes after midnight UTC
    pub turn_utc: u32, pub feed: Option<String>, pub ours: Vec<String>, pub by: Option<String>, pub tape: Option<String>, /// a replay only: every moment's forecasts and inputs into PREFIX.moms.bin / PREFIX.inputs.f4 (the parity with the study)
    pub dump: Option<String> }
impl Default for KeysV { fn default() -> KeysV { KeysV { pools: true, model: FlV::default(), table: FlV::default(), turn_utc: 3 * 60 + 45, feed: None, ours: Vec::new(), by: None, tape: None, dump: None } } }
impl KeysV {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        KEYS.into_iter().zip([if self.pools { "on" } else { "off" }.into(), self.model.path.clone().into(), self.model.sha.clone().into(), self.table.path.clone().into(), self.table.sha.clone().into(), format!("{:02}:{:02}", self.turn_utc / 60, self.turn_utc % 60).into(), self.feed.clone().into(), serde_json::json!(self.ours), self.by.clone().into(), self.tape.clone().into(), self.dump.clone().into()]).collect()
    }
}
fn set_key(k: &mut KeysV, key: &str, x: &serde_json::Value) -> Result<(), String> {
    let txt = || x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".to_string());
    let sha = || txt().and_then(|s| { let s = s.to_ascii_lowercase(); if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(s) } else { Err("64 hex digits".into()) } });
    match key {
        "cv_pools" => k.pools = match x.as_str() { Some("on") => true, Some("off") => false, _ => return Err("on | off".into()) },
        "cv_model" => k.model.path = Some(txt()?), "cv_model_sha256" => k.model.sha = Some(sha()?), "cv_table" => k.table.path = Some(txt()?), "cv_table_sha256" => k.table.sha = Some(sha()?),
        "cv_turn_utc" => { let t = txt()?; let p: Vec<&str> = t.split(':').collect(); let (h, m) = (p.first().and_then(|s| s.parse::<u32>().ok()), p.get(1).and_then(|s| s.parse::<u32>().ok())); match (p.len(), h, m) { (2, Some(h), Some(m)) if h < 24 && m < 60 => k.turn_utc = h * 60 + m, _ => return Err("HH:MM".into()) } }
        "cv_feed" => k.feed = Some(txt()?), "cv_by" => k.by = Some(txt()?), "cv_tape" => k.tape = Some(txt()?), "cv_dump" => k.dump = Some(txt()?),
        "cv_ours" => { let a = x.as_array().ok_or("a list of wallets")?; let mut v = Vec::new(); for w in a { let s = w.as_str().ok_or("a list of wallets")?; if bs58::decode(s).into_vec().ok().is_none_or(|b| b.len() != 32) { return Err(format!("{s} is no wallet")); } v.push(s.to_string()); } k.ours = v; }
        _ => return Err("unknown cv key".into()),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct CtlV { /// None: refused, the mode in force stays
    pub on: Option<bool>, /// dip122: "live" is written, and its keys (only in a run started with the option)
    pub live: bool, pub l: lv::LKeysV, pub k: KeysV, pub errs: Vec<(String, String)>, pub any: bool }
/// the control file's cv keys (pure): absent = the default, refused = the value in force. Err: not a JSON object: nothing changes
pub fn ctl_parse(b: &[u8], cur: &KeysV) -> Result<CtlV, String> { ctl_parse_l(b, cur, &lv::LKeysV::default()) }
pub fn ctl_parse_l(b: &[u8], cur: &KeysV, curl: &lv::LKeysV) -> Result<CtlV, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?; let o = v.as_object().ok_or("not an object")?; let mut errs = Vec::new(); let word = |k: &str| o.get(k).filter(|x| !x.is_null()).map(|x| x.as_str().unwrap_or("?").to_string());
    let on = match word(K_MODE).as_deref() { None | Some("off") => Some(false), Some("log") => Some(true), Some("live") if lv::opened() => Some(true), Some("live") => { errs.push((K_MODE.into(), format!("\"{K_MODE}\": \"live\" {NO_LIVE}"))); None } Some(_) => { errs.push((K_MODE.into(), format!("\"{K_MODE}\": {} (off | log)", o[K_MODE]))); None } };
    let mut k = KeysV::default(); let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS { let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue }; if let Err(w) = set_key(&mut k, key, x) { errs.push((key.to_string(), format!("\"{key}\": {x} ({w})"))); if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v); } } }
    let (live, mut l) = (lv::opened() && word(K_MODE).as_deref() == Some("live"), lv::LKeysV::default()); if lv::opened() { let was: BTreeMap<&str, serde_json::Value> = curl.state().into_iter().collect(); for key in lv::KEYS_L { let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue }; if let Some(Err(w)) = l.set(key, x) { errs.push((key.to_string(), format!("\"{key}\": {x} ({w})"))); if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = l.set(key, v); } } } }
    for key in o.keys() { if key.starts_with("cv_") && key != K_MODE && !KEYS.contains(&key.as_str()) && !(lv::opened() && lv::KEYS_L.contains(&key.as_str())) { errs.push((key.clone(), format!("\"{key}\": unknown cv key"))); } }
    Ok(CtlV { on, live, l, k, errs, any: o.keys().any(|k| k.starts_with("cv_")) })
}

// ---------------------------------------------------------------------------------------------------------------- the files
fn sha_file(p: &str) -> Result<String, String> {
    use sha2::Digest; use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| format!("{p}: {e}"))?; let (mut h, mut b) = (sha2::Sha256::new(), vec![0u8; 1 << 20]);
    loop { let n = f.read(&mut b).map_err(|e| format!("{p}: {e}"))?; if n == 0 { break; } h.update(&b[..n]); }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
fn checked(f: &FlV, key: &str) -> Result<String, String> {
    let p = f.path.clone().ok_or_else(|| format!("no \"{key}\""))?; let want = f.sha.as_ref().ok_or_else(|| format!("no \"{key}_sha256\""))?; let h = sha_file(&p)?;
    if h != *want { return Err(format!("{p}: sha256 {}.., the control file says {}..", &h[..12], &want[..12])); } Ok(p)
}
fn r2(x: f64) -> f64 { (x * 100.0).round() / 100.0 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }

// ---------------------------------------------------------------------------------------------------------------- its thread
#[derive(Clone, Copy)]
struct Lat { t_rx: u64, to_tap: f32, queue: f32, compute: f32 }
impl Lat { fn ready(&self) -> f32 { self.to_tap + self.queue + self.compute } fn json(&self) -> serde_json::Value { serde_json::json!({"to_tap": self.to_tap, "queue": self.queue, "compute": self.compute, "ready": self.ready(), "ms": (self.ready() as f64 / 10.0).round() / 100.0}) } }
#[derive(Default, Clone, Copy)]
struct NV { txs: u64, pool_txs: u64, tips_none: u64, launch_no_note: u64, launch_mayhem: u64, capped: u64, beyond: u64, holes: u64, status: u64, files: u64, pool_conns: u64 }
#[derive(Default, Clone)]
struct Paper { bags: u64, net: f64, trig: f64, up: u64, never: u64, to_pool: u64, by: BTreeMap<&'static str, (u64, f64)> }
pub struct KerV {
    k: KeysV, out: crossbeam_channel::Sender<Out>, pub sh: Arc<ShV>, pub core: Option<Box<Core>>, model_fl: FlV, table_fl: FlV, heads: serde_json::Value, tried: bool, said: Vec<String>, why_not: Option<String>,
    tape: Option<Tape>, tape_said: bool, mint_of: FxHashMap<u64, Pk>, picks: FxHashMap<u64, serde_json::Value>, sells: FxHashMap<u64, serde_json::Value>, top_slot: u32, feed_now: u64, virt: bool, first_slot: u32, t0: u64, lost: u64, plost: u64,
    us_tap: Ring, us_queue: Ring, us_compute: Ring, us_ready: Ring, us_tx: Ring, us_pool: Ring, n: NV, next_status: u64, next_turn: u64, paper: Paper, pool_quiet: bool, dump: Option<(std::io::BufWriter<std::fs::File>, std::io::BufWriter<std::fs::File>)>,
    /// dip122 (None: a run without the start option): the live thread; the coins it has; the coins' creators with the launch gate's word; the pools followed by their key, and each coin's; the last transaction's forecasts
    pub lv: Option<Box<LvT>>,
    #[cfg(test)]
    pub panic_at: u32,
}
/// what the notes' thread keeps for the live part
#[derive(Default)]
pub struct LvT { pub tie: Arc<lv::Tie>, pub watch: FxHashSet<u64>, pub makers: FxHashMap<u64, (Pk, bool)>, pub pools: FxHashMap<u64, (u64, PoolI, Option<u64>)>, pub decs: Vec<(u64, f64, bool, f64, u64)> }
impl KerV {
    pub fn new(k: KeysV, out: crossbeam_channel::Sender<Out>, sh: Arc<ShV>) -> KerV {
        KerV { k, out, sh, core: None, model_fl: FlV::default(), table_fl: FlV::default(), heads: serde_json::Value::Null, tried: false, said: Vec::new(), why_not: None, tape: None, tape_said: false, mint_of: FxHashMap::default(), picks: FxHashMap::default(), sells: FxHashMap::default(), top_slot: 0, feed_now: 0, virt: false, first_slot: 0, t0: 0, lost: 0, plost: 0,
            us_tap: Ring::default(), us_queue: Ring::default(), us_compute: Ring::default(), us_ready: Ring::default(), us_tx: Ring::default(), us_pool: Ring::default(), n: NV::default(), next_status: 0, next_turn: 0, paper: Paper::default(), pool_quiet: false, dump: None, lv: None,
            #[cfg(test)]
            panic_at: 0 }
    }
    /// what every record says: how old the tables are, whether pools are seen, since when the day's tables run
    fn about(&self) -> serde_json::Value {
        match self.core.as_ref() { Some(c) => { let (since, late) = c.since(); serde_json::json!({"tables_end": c.tab.head["last_tape"], "table_age_d": r2((self.top_slot.saturating_sub(c.tab.last_slot)) as f64 * SLOT_S / 86_400.0), "pools": if self.k.pools { "on" } else { "off: curve trades only" }, "since_slot": since, "late_start": late, "holes": c.n.holes}) }
            None => serde_json::json!({"pools": if self.k.pools { "on" } else { "off: curve trades only" }, "no_files": true}) }
    }
    fn rec(&self, ev: &str, mut v: serde_json::Value) { v["ev"] = ev.into(); v["t"] = now_ns().into(); v["cv"] = self.about(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    /// a file that is not taken, a stop: said once
    fn no(&mut self, what: &str, err: String) { self.why_not = Some(format!("{what}: {err}")); let key = format!("{what}|{err}"); if self.said.contains(&key) { return; } self.said.push(key); self.rec("cv_file", serde_json::json!({"what": what, "ok": false, "err": err})); self.line(format!("  CV {what} NOT taken ({err}): no forecast")); }
    /// both files, at the start and when a key of them changes
    fn load(&mut self) {
        self.tried = true; let t0 = Instant::now();
        if self.core.is_none() || self.k.table != self.table_fl {
            let f = self.k.table.clone();
            // (dip122: a good file first, then the old tables and coins go, then the new ones are read: never two sets in memory. The paper's open bags end there)
            let ok = checked(&f, "cv_table"); let model = if ok.is_ok() && self.core.is_some() { if let Some(c) = self.core.as_mut() { c.end_books("new_files"); } self.drain(None); self.picks.clear(); self.sells.clear(); self.mint_of = FxHashMap::default(); if let Some(l) = self.lv.as_mut() { l.makers = FxHashMap::default(); l.pools = FxHashMap::default(); } self.core.take().and_then(|c| c.model) } else { None };
            match ok.and_then(|p| { let dir = std::path::Path::new(&p).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")).to_path_buf(); Table::load(&p, &dir).map_err(|e| format!("{p}: {e}")) }) {
                Ok(tab) => {
                    let tips: Vec<Pk> = tab.head["tips"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok())).collect()).unwrap_or_default();
                    self.rec("cv_file", serde_json::json!({"what": "table", "ok": true, "path": f.path, "sha256": f.sha, "wallets": tab.n, "groups": tab.head["group_sizes"], "w_tapes": tab.head["w_tapes"], "roll_tapes": tab.head["roll_tapes"], "last_tape": tab.head["last_tape"], "last_slot": tab.last_slot, "landings": tab.land.len(), "tips": tips.len(), "ms": t0.elapsed().as_millis() as u64}));
                    self.line(format!("  CV tables taken: {} ({} wallets; they END WITH THE TAPE OF {} and get older every day; {} landings, {} tip accounts)", f.path.clone().unwrap_or_default(), tab.n, tab.head["last_tape"].as_str().unwrap_or("?"), tab.land.len(), tips.len()));
                    *self.sh.tips.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(tips.iter().copied().collect())); if !self.sh.stop.load(Ordering::Acquire) { feed::tap_set(true, Some(tips)); }
                    let model = model.or_else(|| self.core.take().and_then(|c| c.model)); let mut c = Box::new(Core::new(tab)); c.model = model; c.pools_on = self.k.pools; for w in &self.k.ours { if let Some(k) = bs58::decode(w).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()) { c.ours.push(cv::key(&k)); } }
                    // (dip122: our own wallet's trades are no rows of the study's, as those of the wallets before it)
                    if let Some(w) = self.lv.as_ref().and_then(|l| l.tie.user.get()) { let k = cv::key(w); if !c.ours.contains(&k) { c.ours.push(k); } }
                    self.table_fl = f; self.core = Some(c); self.why_not = None;
                }
                Err(e) => self.no("table", e),
            }
        }
        if self.core.as_ref().is_some_and(|c| c.model.is_none()) || self.k.model != self.model_fl {
            let f = self.k.model.clone();
            match checked(&f, "cv_model").and_then(|p| std::fs::read(&p).map_err(|e| format!("{p}: {e}")).and_then(|b| Models::read(&b).map_err(|e| format!("{p}: {e}")))) {
                Ok(m) => {
                    self.rec("cv_file", serde_json::json!({"what": "model", "ok": true, "path": f.path, "sha256": f.sha, "block": m.head["block"], "files": m.head["files"], "test_rows_the_same": m.tested, "trees": m.m.iter().map(|x| x.trees()).collect::<Vec<_>>()}));
                    self.line(format!("  CV model taken: {} (block {}; 4 x {} trees; {} test rows the same as LightGBM's; sha256 {})", f.path.clone().unwrap_or_default(), m.head["block"].as_str().unwrap_or("?"), m.m[0].trees(), m.tested, m.sha.iter().map(|s| &s[..16]).collect::<Vec<_>>().join(".. ")));
                    self.heads = serde_json::json!({"block": m.head["block"], "sha256": m.sha}); self.model_fl = f; if let Some(c) = self.core.as_mut() { c.model = Some(m); self.why_not = None; }
                }
                Err(e) => self.no("model", e),
            }
        }
        self.sh.ready.store(self.ready(), Ordering::Release); if self.ready() { let j = self.start_json(); self.rec("cv_start", j); }
    }
    fn start_json(&self) -> serde_json::Value { let c = self.core.as_ref(); serde_json::json!({"mode": "log", "by": self.k.by, "model": self.heads, "model_file": self.model_fl.path, "table_file": self.table_fl.path, "table_sha256": self.table_fl.sha, "w_tapes": c.map(|c| c.tab.head["w_tapes"].clone()), "roll_tapes": c.map(|c| c.tab.head["roll_tapes"].clone()), "turn_utc": format!("{:02}:{:02}", self.k.turn_utc / 60, self.k.turn_utc % 60), "bars": {"buy": cv::BAR_BUY, "sell": cv::BAR_SELL, "size": cv::SIZE, "max_slots": cv::TMAX}, "label": "MODELLED"}) }
    pub fn ready(&self) -> bool { self.core.as_ref().is_some_and(|c| c.model.is_some() && !c.sick()) }
    fn set(&mut self, k: KeysV) {
        let files = k.model != self.k.model || k.table != self.k.table; let pools = k.pools != self.k.pools; self.k = k;
        if pools { if let Some(c) = self.core.as_mut() { c.pools_on = self.k.pools; } self.hole(if self.k.pools { "cv_pools on: the pools opened before are not known" } else { "cv_pools off: pool trades are no longer seen" }, self.top_slot); }
        if files { self.said.clear(); self.load(); }
    }
    fn hole(&mut self, why: &str, slot: u32) {
        self.n.holes += 1; if let Some(c) = self.core.as_mut() { c.hole(); }
        self.rec("cv_file", serde_json::json!({"what": "hole", "ok": false, "err": why, "slot": slot})); self.line(format!("  CV: a hole at slot {slot} ({why}): the coins alive now give no would-buy until the day's turn, the next ones do"));
    }
    fn first(&mut self, slot: u32, t_rx: u64) {
        self.first_slot = slot; self.t0 = t_rx; self.next_status = t_rx + STATUS_FIRST_NS; let day = 86_400_000_000_000u64; self.next_turn = t_rx / day * day + self.k.turn_utc as u64 * 60_000_000_000; if self.next_turn <= t_rx { self.next_turn += day; }
    }

    /// one executed pump tx from the main loop
    pub fn tx(&mut self, m: &VTx) {
        #[cfg(test)]
        if self.panic_at != 0 && m.slot >= self.panic_at { panic!("asked for by a test"); }
        let t_deq = Instant::now(); self.n.txs += 1; self.virt = m.virt; let queue = t_deq.saturating_duration_since(m.at).as_nanos() as f32 / 1e3;
        let l = self.sh.tap_drop.load(Ordering::Relaxed); if l != self.lost { self.lost = l; self.hole("trades lost at its full queue", m.slot); }
        if self.top_slot != 0 && m.slot > self.top_slot.saturating_add(SILENT) { self.hole("no pump trade for more than 25 slots", m.slot); }
        if self.first_slot == 0 { self.first(m.slot, m.t_rx); }
        self.feed_now = self.feed_now.max(m.t_rx);
        if !self.tried { self.load(); }
        if self.k.tape.is_some() && self.tape.is_none() && !self.tape_said { self.tape_said = true; if !m.virt { self.no("tape", "\"cv_tape\" is for a replay only".into()); } else { match Tape::open(self.k.tape.as_deref().unwrap()) { Ok(t) => { if let Some(c) = self.core.as_mut() { c.sizes.exact = Some(t.sizes.clone()); c.day_start(m.slot, false); } self.tape = Some(t); } Err(e) => self.no("tape", e) } } }
        if self.k.dump.is_some() && self.dump.is_none() && !self.said.iter().any(|s| s.starts_with("dump|")) { if !m.virt { self.no("dump", "\"cv_dump\" is for a replay only".into()); } else { let p = self.k.dump.clone().unwrap(); let f = |x: &str| std::fs::File::create(format!("{p}.{x}")).map(|f| std::io::BufWriter::with_capacity(1 << 22, f)); match (f("moms.bin"), f("inputs.f4")) { (Ok(a), Ok(b)) => { self.dump = Some((a, b)); if let Some(c) = self.core.as_mut() { c.all_inputs = true; } } _ => self.no("dump", format!("{p}: cannot be written")) } } }
        let Some(mut core) = self.core.take() else { return };
        // (a sleeping record of the tables that could not be read: nothing more is forecast in this run)
        if core.sick() { self.core = Some(core); self.no("tables", "a sleeping record could not be read".into()); return; }
        let (mut tip, mut cap) = (0u64, usize::MAX);
        if let Some(t) = self.tape.as_mut() {
            // a replay: the launch table, the pools and the tips come from the tape, in the order of the chain
            if t.turn_at.first().is_some_and(|s| *s <= m.slot) { t.turn_at.remove(0); core.turn(m.slot); }
            t.launches(m.slot, &mut |l| core.launch(&l)); let (n, on, lvt, mm) = (&mut self.n, self.k.pools, &mut self.lv, &self.mint_of); t.pools(m.slot, m.idx, &mut |s, i, fee, evs| { if on { n.pool_txs += 1; core.saw(s, i); core.pool_tx(s, i, fee, evs); } if let Some(l) = lvt.as_mut() { l.tape(s, i, evs, &core.moms, m.t_rx, mm); } }); tip = t.tip(m.slot, m.idx) as u64;
        } else {
            match m.note.as_ref() {
                Some(n) => { tip = n.tip; if n.n12 != 255 { cap = n.n12 as usize; if cap < m.tr.len() { self.n.capped += 1; } }
                    if let Some(c) = n.create.as_ref() { if c.mayhem || m.mayhem { self.n.launch_mayhem += m.cr.len() as u64; } else { for (mint, creator) in &m.cr { core.launch(&LaunchIn { coin: cv::key(mint), slot: m.slot, creator: cv::key(creator), name: c.names.iter().find(|x| x.0 == *mint).map_or(0, |x| x.1), cfee: (m.fee as f64 / 1e9) as f32, nix: c.nix, refused: c.refused, cre_in_day: true }); } } } else if !m.cr.is_empty() { self.n.launch_no_note += m.cr.len() as u64; } }
                // (no note: the side channel was not on yet when the feed decoded this tx. Its tips are not known; a launch in it stays unknown: never bought)
                None => { if !m.tr.is_empty() { self.n.tips_none += 1; } self.n.launch_no_note += m.cr.len() as u64; }
            }
        }
        // (a replay: what the tape's pool trades made is written without a time: they came with this pump tx only because the tape is read that way)
        let t_c = if self.tape.is_some() { self.core = Some(core); self.drain(None); core = self.core.take().unwrap(); Instant::now() } else { t_deq };
        if m.slot > self.top_slot { self.top_slot = m.slot; core.clock(m.slot); }
        core.saw(m.slot, m.idx);
        for (mint, _) in &m.cr { self.mint_of.entry(cv::key(mint)).or_insert(*mint); }
        if let Some(l) = self.lv.as_mut() { l.decs.clear(); for (i, (mint, creator)) in m.cr.iter().enumerate() { l.makers.entry(cv::key(mint)).or_insert((*creator, i < 64 && m.lok >> i & 1 == 1)); } }
        let evs: Vec<CurveEv> = m.tr.iter().take(cap).map(|e| { let coin = cv::key(&e.mint); self.mint_of.entry(coin).or_insert(e.mint); CurveEv { coin, user: cv::key(&e.user), buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok } }).collect();
        if !evs.is_empty() { core.curve_tx(m.slot, m.idx, m.fee + tip, cv::key(&m.payer), &evs); }
        let lat = Lat { t_rx: m.t_rx, to_tap: m.to_tap_us, queue, compute: t_c.elapsed().as_nanos() as f32 / 1e3 };
        self.core = Some(core); self.drain(Some(lat)); if self.lv.is_some() { self.lv_curve(m, lat); } self.us_tx.add(t_c.elapsed().as_nanos() as f32 / 1e3); self.after(m.slot);
    }
    /// one successful PumpSwap tx from its own stream
    pub fn pool(&mut self, x: &feed::PTx, at: Instant) {
        let t_deq = Instant::now(); self.n.pool_txs += 1; self.n.beyond += x.beyond as u64; let queue = t_deq.saturating_duration_since(at).as_nanos() as f32 / 1e3; self.feed_now = self.feed_now.max(x.t);
        let l = self.sh.pool_drop.load(Ordering::Relaxed); if l != self.plost { self.plost = l; self.hole("pool trades lost at its full queue", x.slot as u32); }
        if !self.k.pools { return; } let Some(mut core) = self.core.take() else { return }; let (s, i) = (x.slot as u32, x.idx); if core.sick() { self.core = Some(core); self.no("tables", "a sleeping record could not be read".into()); return; }
        for (k, m) in &x.mints { self.mint_of.entry(*k).or_insert(*m); } if let Some(l) = self.lv.as_mut() { l.decs.clear(); l.opened(&x.lv, &x.evs); }
        core.saw(s, i); core.pool_tx(s, i, x.fee + x.tip, &x.evs);
        let lat = Lat { t_rx: x.t, to_tap: 0.0, queue, compute: t_deq.elapsed().as_nanos() as f32 / 1e3 };
        self.core = Some(core); self.drain(Some(lat)); if let Some(l) = self.lv.as_mut() { l.pool(s as u64, i, &x.lv, x.t, &self.mint_of); } self.us_pool.add(t_deq.elapsed().as_nanos() as f32 / 1e3);
    }
    /// its stream connected: the first time nothing; again: what came in between is missing
    fn conn(&mut self) { self.n.pool_conns += 1; if self.n.pool_conns > 1 && self.k.pools { self.hole("its pool stream came back: pool trades in between are missing", self.top_slot); } }
    fn mint(&self, coin: u64) -> String { self.mint_of.get(&coin).map_or_else(|| format!("?{coin:016x}"), |m| b58(m)) }
    fn mom_json(m: &Mom, lat: Option<Lat>) -> serde_json::Value {
        let r = &m.row; let mut h = 0xcbf2_9ce4_8422_2325u64; for v in m.x.iter() { h ^= v.to_bits() as u64; h = h.wrapping_mul(0x0000_0100_0000_01b3); }
        serde_json::json!({"slot": r.s, "place": r.i, "venue": if r.pool { "pool" } else { "curve" }, "V": r.v, "K": r.k, "age": if m.age >= 1e6 { None } else { Some(m.age) }, "coin_rows": m.n, "side": if r.ds > 0.0 { "buy" } else { "sell" }, "size": r.ds.abs(), "events": r.nev, "fee": r.fee,
            "p4": m.p, "p": m.p.iter().cloned().fold(f64::MIN, f64::max), "p_book": m.dec, "holed": m.holed, "us": lat.map(|l| l.json()), "x": m.x.to_vec(), "x_hash": format!("{h:016x}")})
    }
    fn rowl(r: &cv::RowL) -> serde_json::Value { serde_json::json!({"slot": r.s, "place": r.i, "V": r.v, "venue": if r.pool { "pool" } else { "curve" }}) }
    /// what the core made of the last transaction: the moments' times, the book's words
    fn drain(&mut self, lat: Option<Lat>) {
        let Some(core) = self.core.as_mut() else { return }; if core.moms.is_empty() && core.out.is_empty() { return; } let (moms, outs) = (std::mem::take(&mut core.moms), std::mem::take(&mut core.out));
        if let Some((a, b)) = self.dump.as_mut() { use std::io::Write as _; for m in &moms { let mut r = [0u8; 72]; r[8..12].copy_from_slice(&m.row.s.to_le_bytes()); r[12..16].copy_from_slice(&m.row.i.to_le_bytes()); r[16..24].copy_from_slice(&m.dec.to_le_bytes()); for h in 0..4 { r[24 + 8 * h..32 + 8 * h].copy_from_slice(&m.p[h].to_le_bytes()); } r[56..64].copy_from_slice(&m.row.coin.to_le_bytes()); r[64] = m.no as u8; r[65] = m.row.pool as u8; r[68..72].copy_from_slice(&(m.id as u32).to_le_bytes()); let _ = a.write_all(&r); for v in m.x.iter() { let _ = b.write_all(&v.to_le_bytes()); } } }
        if let Some(l) = self.lv.as_mut() { for m in &moms { if !m.no { l.decs.push((m.row.coin, m.dec, m.holed, m.row.v as f64, m.id)); } } }
        if let Some(l) = lat { for _ in 0..moms.len() { self.us_tap.add(l.to_tap); self.us_queue.add(l.queue); self.us_compute.add(l.compute); self.us_ready.add(l.ready()); } }
        for o in outs {
            match o {
                Bk::Pick { id, coin, mom, land, open } => { let Some(m) = moms.iter().find(|m| m.id == mom) else { continue }; let mut j = Self::mom_json(m, lat); j["id"] = id.into(); j["mint"] = self.mint(coin).into(); j["landing_drawn"] = serde_json::json!([land.0, land.1]); j["bags_open"] = open.into(); j["label"] = "MODELLED".into();
                    self.picks.insert(id, serde_json::json!({"slot": m.row.s, "place": m.row.i, "V": m.row.v, "venue": if m.row.pool { "pool" } else { "curve" }, "p": m.dec})); self.rec("cv_pick", j); }
                Bk::Land { id, coin, j, rows_front, tok, lost } => self.rec("cv_land", serde_json::json!({"id": id, "mint": self.mint(coin), "bought": lost.is_none(), "lost": lost, "behind": Self::rowl(&j), "coin_rows_in_front": rows_front, "tokens_k": tok, "size": cv::SIZE, "label": "MODELLED"})),
                Bk::Sell { id, why, mom, .. } => { let m = mom.and_then(|q| moms.iter().find(|m| m.id == q)); self.sells.insert(id, match m { Some(m) => Self::mom_json(m, lat), None => serde_json::json!({"why": why}) }); }
                Bk::Exit { id, coin, why, bag, at, z, sold_at, net, trig_net, kq, never } => {
                    let mut j = self.sells.remove(&id).unwrap_or_else(|| serde_json::json!({})); let pick = self.picks.remove(&id); let (net, trig) = (net.unwrap_or(0.0), trig_net.unwrap_or(0.0)); let to_pool = !bag.j.pool && sold_at.is_some_and(|r| r.pool);
                    j["id"] = id.into(); j["mint"] = self.mint(coin).into(); j["why"] = why.into(); j["trigger_of_the_buy"] = pick.unwrap_or_default(); j["bought_behind"] = Self::rowl(&bag.j); j["landing_of_the_buy"] = serde_json::json!([bag.land.0, bag.land.1]); j["landing_of_the_sale"] = serde_json::json!([at.0, at.1]); j["sale_decided_at"] = kq.as_ref().map(Self::rowl).into(); j["last_row_in_front_of_the_sale"] = Self::rowl(&z); j["sold_at"] = sold_at.as_ref().map(Self::rowl).into();
                    j["never_sold"] = never.into(); j["curve_to_pool"] = to_pool.into(); j["slots_held"] = (at.0 as i64 - bag.land.0 as i64).into(); j["net_at_landing"] = r6(net).into(); j["net_at_trigger"] = r6(trig).into(); j["size"] = cv::SIZE.into(); j["costs"] = serde_json::json!({"each_way": cv::FEE, "round": cv::FIX}); j["label"] = "MODELLED".into();
                    let p = &mut self.paper; p.bags += 1; p.net += net; p.trig += trig; p.up += (net > 0.0) as u64; p.never += never as u64; p.to_pool += to_pool as u64; let e = p.by.entry(why).or_insert((0, 0.0)); e.0 += 1; e.1 += net; self.rec("cv_exit", j);
                    if to_pool || never { self.rec("cv_grad", serde_json::json!({"id": id, "mint": self.mint(coin), "what": if never { "no_pool_seen: never sold" } else { "sold_in_the_pool" }, "at": sold_at.as_ref().map(Self::rowl), "net_at_landing": r6(net), "label": "MODELLED"})); }
                }
                Bk::Grad { id, coin, what, at } => self.rec("cv_grad", serde_json::json!({"id": id, "mint": self.mint(coin), "what": what, "at": Self::rowl(&at), "label": "MODELLED"})),
                Bk::After { id, coin, marks, next_slot, rows } => { let mk = |m: Option<(f64, f64)>| m.map(|x| serde_json::json!({"sol_bought": r6(x.0), "sol_sold": r6(x.1)})); self.rec("cv_after", serde_json::json!({"id": id, "mint": self.mint(coin), "next_1_row": mk(marks[0]), "next_3_rows": mk(marks[1]), "next_10_rows": mk(marks[2]), "to_the_end_of_the_next_slot": {"rows": next_slot.0, "sol_bought": r6(next_slot.1), "sol_sold": r6(next_slot.2)}, "rows_seen": rows})); }
            }
        }
    }
    /// the status, the day's turn
    fn after(&mut self, slot: u32) {
        let now = self.feed_now;
        if now >= self.next_status && self.next_status != 0 { self.next_status = now + STATUS_NS; self.n.status += 1; let j = self.json(); if self.n.status % 6 == 1 { self.line(Self::say(&j)); } self.rec("cv_status", j); }
        if !self.virt && now >= self.next_turn && self.next_turn != 0 && self.core.is_some() { while self.next_turn <= now { self.next_turn += 86_400_000_000_000; } self.turn(slot); }
    }
    fn turn(&mut self, slot: u32) {
        let (coins, mb) = self.core.as_ref().map_or((0, 0), |c| (c.coins(), c.bytes() >> 20)); if let Some(c) = self.core.as_mut() { c.turn(slot); } self.drain(None); if let Some(l) = self.lv.as_mut() { l.tie.tell(lv::LIn::Turn); l.makers = FxHashMap::default(); l.pools = FxHashMap::default(); } self.mint_of.clear(); self.mint_of.shrink_to_fit(); self.picks.clear(); self.sells.clear();
        self.rec("cv_file", serde_json::json!({"what": "turn", "ok": true, "slot": slot, "coins_forgotten": coins, "mb_before": mb})); self.line(format!("  CV: the day's turn at slot {slot}: {coins} coins, their holders, the launches and the pools of the day are forgotten ({mb} MB), as a tape of the study starts anew"));
    }
    /// the caller's clock: the book's places go on when no pump trade comes; a silent pool stream is a hole
    pub fn tick(&mut self, slot: u64) {
        if !self.virt && self.feed_now != 0 { self.feed_now = self.feed_now.max(now_ns()); }
        let s = slot as u32; if !self.virt && s > self.top_slot && self.top_slot != 0 && s < self.top_slot + 100_000 { if let Some(c) = self.core.as_mut() { c.clock(s); } self.drain(None); }
        if !self.virt && self.k.pools && self.ready() && self.n.pool_conns > 0 { let last = self.sh.last_rx.load(Ordering::Relaxed); let quiet = last != 0 && now_ns().saturating_sub(last) > POOL_SILENT_NS; if quiet && !self.pool_quiet { self.hole("its pool stream is silent", self.top_slot); } self.pool_quiet = quiet; }
        if self.top_slot != 0 { self.after(self.top_slot); }
    }
    fn json(&self) -> serde_json::Value {
        let p = |r: &Ring| { let x = r.pct(); serde_json::json!([x.0, x.1]) }; let hours = (self.feed_now.saturating_sub(self.t0)) as f64 / 3.6e12; let c = self.core.as_ref(); let n = c.map(|c| c.n).unwrap_or_default(); let sh = &self.sh;
        let mins = sh.per_min.lock().unwrap_or_else(|e| e.into_inner()).clone(); let mut m: Vec<u32> = mins.iter().map(|x| x.0).collect(); m.sort_unstable(); let mut b: Vec<u64> = mins.iter().map(|x| x.1).collect(); b.sort_unstable(); let mid = |v: &[u32]| v.get(v.len() / 2).copied().unwrap_or(0) as f64 / 60.0; let midb = |v: &[u64]| v.get(v.len() / 2).copied().unwrap_or(0) as f64 / 60.0;
        serde_json::json!({"label": "MODELLED", "notes_only": true, "cv": self.about(), "ready": self.ready(), "why_not": self.why_not, "hours": r2(hours), "slot": self.top_slot, "model": self.heads,
            "seen": {"pump_txs": self.n.txs, "pool_txs": self.n.pool_txs, "rows": n.rows, "pool_rows": n.rows_pool, "launches": n.launches, "launches_refused": n.refused, "pools_followed": n.pools, "pools_not_followed": n.pool_other},
            "moments": n.moments, "moments_in_pools": n.moments_pool, "moments_without_a_known_launch": n.no_launch, "forecasts": n.forecasts,
            "decisions": {"would_buys": n.picks, "bought": n.bought, "lost_at_the_landing": n.lost, "would_sales": n.sells, "closed": n.exits, "never_sold": n.never, "bags_open": c.map_or(0, |c| c.open_bags), "would_buys_not_taken_after_a_hole": n.holed_buys},
            "paper": {"bags": self.paper.bags, "net_at_landing": r6(self.paper.net), "net_at_trigger": r6(self.paper.trig), "up": self.paper.up, "never_sold": self.paper.never, "curve_to_pool": self.paper.to_pool, "by_reason": self.paper.by.iter().map(|(k, v)| (k.to_string(), serde_json::json!([v.0, r6(v.1)]))).collect::<serde_json::Map<_, _>>(), "size": cv::SIZE},
            "drops": {"lost_at_the_queue": sh.tap_drop.load(Ordering::Relaxed), "pool_txs_lost_at_the_queue": sh.pool_drop.load(Ordering::Relaxed), "holes": self.n.holes, "rows_out_of_order": n.late, "curve_rows_behind_a_pool_row": n.curve_after_pool, "rows_dropped": n.dropped, "trades_of_ours_left_out": n.ours, "tips_not_told": self.n.tips_none, "launches_not_told": self.n.launch_no_note, "launches_mayhem": self.n.launch_mayhem, "launches_seen_late": n.launch_late, "txs_over_12_events": self.n.capped, "pool_events_beyond_12_lines": self.n.beyond, "slot_sizes_guessed": c.map_or(0, |c| c.sizes.guessed)},
            "us": {"to_tap": p(&self.us_tap), "queue": p(&self.us_queue), "compute": p(&self.us_compute), "ready": p(&self.us_ready), "a_pump_tx": p(&self.us_tx), "a_pool_tx": p(&self.us_pool), "what": "middle, 99 % over the last 4,096: ready = the feed shows the trade -> its forecast is there"},
            "memory": {"core_mb": c.map_or(0, |c| c.bytes()) as f64 / 1048576.0, "coins": c.map_or(0, |c| c.coins()), "wallets": c.map_or((0, 0), |c| c.wallets()).0, "wallets_with_a_score": c.map_or((0, 0), |c| c.wallets()).1, "launches": c.map_or(0, |c| c.launches()), "pools": c.map_or(0, |c| c.pools()), "process": arbx::memsay::now()},
            "asleep_us": c.map(|c| { let u = c.tab.us(); serde_json::json!({"looks": u.0, "middle": u.1, "p99": u.2, "longest": u.3}) }),
            "pool_stream": {"on": self.k.pools, "messages": sh.msgs.load(Ordering::Relaxed), "bytes": sh.bytes.load(Ordering::Relaxed), "connections": sh.conns.load(Ordering::Relaxed), "errors": sh.errs.load(Ordering::Relaxed), "last_error": sh.last_err.lock().unwrap_or_else(|e| e.into_inner()).clone(), "minutes": mins.len(), "messages_a_second": {"middle": r2(mid(&m)), "busiest_minute": r2(m.last().copied().unwrap_or(0) as f64 / 60.0)}, "bytes_a_second": {"middle": midb(&b).round(), "busiest_minute": (b.last().copied().unwrap_or(0) as f64 / 60.0).round()}}})
    }
    fn say(j: &serde_json::Value) -> String {
        format!("  CV notes (nothing is sent; MODELLED): {} h | moments {} | would-buys {} (lost {}) | closed {} | paper net {:+.3} at the landing, {:+.3} at the trigger | forecast us middle / 99 %: {} / {} | {} MB | tables {} d old | pools {}", j["hours"], j["moments"], j["decisions"]["would_buys"], j["decisions"]["lost_at_the_landing"], j["decisions"]["closed"], j["paper"]["net_at_landing"].as_f64().unwrap_or(0.0), j["paper"]["net_at_trigger"].as_f64().unwrap_or(0.0), j["us"]["ready"][0], j["us"]["ready"][1], j["memory"]["core_mb"].as_f64().unwrap_or(0.0).round(), j["cv"]["table_age_d"], if j["pool_stream"]["on"] == true { "on" } else { "OFF (curve trades only)" })
    }
    /// the end of the run, at the engine's slot `now` (a replay: the tape's pool trades up to two slots behind the last pump trade are still taken: a tape's last slots may hold pool trades only)
    pub fn finish(&mut self, now: u64) -> serde_json::Value {
        if let (Some(t), Some(c)) = (self.tape.as_mut(), self.core.as_mut()) { let (n, on) = (&mut self.n, self.k.pools); t.pools((now as u32).max(self.top_slot) + 3, 0, &mut |s, i, fee, evs| { if on { n.pool_txs += 1; c.saw(s, i); c.pool_tx(s, i, fee, evs); } }); }
        self.drain(None); if let Some(c) = self.core.as_mut() { c.end_books("run_end"); } self.drain(None); if let Some((mut a, mut b)) = self.dump.take() { use std::io::Write as _; let _ = a.flush(); let _ = b.flush(); }
        let j = self.json(); if self.n.txs > 0 { self.line(Self::say(&j)); let mut e = j.clone(); e["end"] = true.into(); self.rec("cv_status", e); } j
    }
}
impl LvT {
    /// pools that opened (the same rule as the core's: against SOL, more than 50 of it, a coin's first one)
    fn opened(&mut self, v: &[feed::PoolLv], evs: &[cv::PoolEv]) {
        for c in v.iter().filter(|c| c.mint.is_some()) { let (k, coin) = (cv::key(&c.pool), cv::key(&c.mint.unwrap())); if !evs.iter().any(|e| matches!(e, cv::PoolEv::Create { pool, wsol: true, base, quote, .. } if *pool == k && *quote > cv::MIN_OPEN && *base > cv::MIN_BASE)) || self.pools.values().any(|p| p.0 == coin) { continue; }
            let p = PoolI { pool: c.pool, creator: c.creator, prog: c.prog, fee_to: [0; 32] }; self.pools.insert(k, (coin, p, None)); if self.watch.contains(&coin) { self.tie.tell(lv::LIn::Pool(coin, p)); } }
    }
    /// what became of the coins the live part let go
    fn let_go(&mut self) { for c in self.tie.take_gone() { self.watch.remove(&c); } }
    /// a forecast of the coin behind this transaction: the number the book compares, its number, was the coin through a hole
    fn dec(&self, coin: u64) -> Option<(f64, bool, f64, u64)> { self.decs.iter().rev().find(|d| d.0 == coin).map(|d| (d.1, d.2, d.3, d.4)) }
    /// the pools' trades of one transaction: the state behind the last one of each pool
    fn pool(&mut self, s: u64, i: u32, v: &[feed::PoolLv], t_rx: u64, mints: &FxHashMap<u64, Pk>) {
        self.let_go(); for (j, c) in v.iter().enumerate().filter(|(_, c)| c.mint.is_none()) {
            if v[j + 1..].iter().any(|x| x.mint.is_none() && x.pool == c.pool) { continue; } let Some(e) = self.pools.get_mut(&cv::key(&c.pool)) else { continue }; e.1.creator = c.creator; if c.fee_to != [0; 32] { e.1.fee_to = c.fee_to; } let first = *e.2.get_or_insert(s); let (coin, p) = (e.0, e.1);
            self.tell(coin, s, i, c.st.qv(), None, 0, Some((p, c.st)), Some(first), c.user, t_rx, None, mints);
        }
    }
    /// one coin's trade to the live thread: the row when it has the coin, a pick when the forecast asks for one
    #[allow(clippy::too_many_arguments)]
    fn tell(&mut self, coin: u64, s: u64, i: u32, v: f64, curve: Option<(u64, u64)>, fbp: u64, pool: Option<(PoolI, PoolSt)>, first: Option<u64>, user: Pk, t_rx: u64, creator: Option<Pk>, mints: &FxHashMap<u64, Pk>) {
        let d = self.dec(coin); let t = now_ns();
        if self.watch.contains(&coin) { self.tie.tell(lv::LIn::Row(Box::new(lv::RowV { coin, slot: s, idx: i, v, dec: d.map(|d| d.0), curve, pool, t_ready: t }))); return; }
        let Some((p, holed, vm, id)) = d.filter(|d| d.0 > cv::BAR_BUY && !d.1) else { return }; let _ = holed; if !self.tie.want.load(Ordering::Acquire) { return; } let Some(mint) = mints.get(&coin).copied() else { return };
        self.watch.insert(coin); if !self.tie.tell(lv::LIn::Pick(Box::new(lv::Pick { coin, mint, slot: s, idx: i, p, v: if curve.is_some() { v } else { vm }, user, curve: curve.unwrap_or((0, 0)), fbp, creator, pool, first, t_rx, t_ready: t, cv_id: id }))) { self.watch.remove(&coin); }
    }
    /// A REPLAY: the tape knows a pool by 8 bytes of its address and no fee accounts: the rest is made up (nothing is ever sent from a replay)
    fn tape(&mut self, s: u32, i: u32, evs: &[cv::PoolEv], moms: &[Mom], t_rx: u64, mints: &FxHashMap<u64, Pk>) {
        let pk = |k: u64, n: u8| { let mut p = [n; 32]; p[..8].copy_from_slice(&k.to_le_bytes()); p }; self.decs.clear(); for m in moms.iter().rev().take_while(|m| (m.row.s, m.row.i) == (s, i)).filter(|m| !m.no) { self.decs.push((m.row.coin, m.dec, m.holed, m.row.v as f64, m.id)); } self.decs.reverse();
        let v: Vec<feed::PoolLv> = evs.iter().filter_map(|e| match *e { cv::PoolEv::Create { pool, coin, .. } => Some(feed::PoolLv { pool: pk(pool, 0xA0), mint: Some(pk(coin, 0)), prog: *pda::TOKEN_2022, st: PoolSt::default(), creator: pk(coin, 0xC0), fee_to: [0; 32], user: [0; 32] }),
            cv::PoolEv::Trade { pool, user, buy, base, q, y, x, virt, lp_bps } => { let (b, qq) = if buy { (y.saturating_sub(base), x + q) } else { (y + base, x.saturating_sub(q)) }; let (quote, vq) = if virt < 0 { (qq.saturating_sub(virt.unsigned_abs()), 0) } else { (qq, virt as u64) }; Some(feed::PoolLv { pool: pk(pool, 0xA0), mint: None, prog: [0; 32], st: PoolSt { base: b, quote, vq, lp: lp_bps, proto: 5, cr: 100 }, creator: [0; 32], fee_to: [0; 32], user: pk(user, 0xE0) }) } cv::PoolEv::Bad => None }).collect();
        self.opened(&v, evs); self.pool(s as u64, i, &v, t_rx, mints);
    }
}
/// our own transaction as the stream's decoder hands it over -> the coin trade in it
fn own_of(o: feed::Own) -> lv::OwnTx {
    let trade = o.evs.iter().find_map(|r| if let Some(e) = arbx::dip::trade_event_raw(r) { Some((e.mint, e.buy, e.tok, e.sol)) } else { match arbx::gd::decode(r) { Some(arbx::gd::Ev::Pool(p)) => Some((p.pool, p.buy, p.base, p.user_sol())), _ => None } });
    lv::OwnTx { sig: o.sig, slot: o.slot, idx: o.idx, ok: o.ok, err: o.err, err_ix: o.err_ix, fee: o.fee, delta: Some(o.delta), trade, t: o.t }
}
impl KerV {
    /// the live part's side of one pump transaction: the state behind each coin's last trade in it
    fn lv_curve(&mut self, m: &VTx, lat: Lat) {
        let Some(l) = self.lv.as_mut() else { return }; l.let_go(); let _ = lat;
        for (j, e) in m.tr.iter().enumerate() { if m.tr[j + 1..].iter().any(|x| x.mint == e.mint) { continue; } let coin = cv::key(&e.mint); let c = l.makers.get(&coin).copied().filter(|c| c.1).map(|c| c.0);
            l.tell(coin, m.slot as u64, m.idx, e.vsol as f64 / 1e9, Some((e.vsol, e.vtok)), e.fbp, None, None, e.user, m.t_rx, c, &self.mint_of); }
    }
}
/// what its thread is told
pub struct CT { pub mint: Pk, pub user: Pk, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, /// dip122: the trade's whole fee, basis points
    pub fbp: u64 }
pub struct VTx { pub slot: u32, pub idx: u32, pub fee: u64, pub t_rx: u64, pub to_tap_us: f32, pub at: Instant, pub virt: bool, pub payer: Pk, pub mayhem: bool, pub note: Option<feed::Note>, pub tr: Vec<CT>, pub cr: Vec<(Pk, Pk)>, /// dip122: bit i = the live gate lets the launch of cr[i] through (0 without the start option)
    pub lok: u64 }
pub enum VIn { Tx(Box<VTx>), Pool(Box<feed::PTx>, Instant), Conn, Set(Box<KeysV>), Finish(crossbeam_channel::Sender<serde_json::Value>), Stop }
#[derive(Default)]
pub struct ShV { pub tap_drop: AtomicU64, pub pool_drop: AtomicU64, pub dead: AtomicBool, /// the main loop has ended this thread ("cv_mode" off): it must not turn the feed's side channel on any more
    pub stop: AtomicBool, /// dip122: its files are read and it forecasts
    pub ready: AtomicBool, pub msgs: AtomicU64, pub bytes: AtomicU64, pub conns: AtomicU64, pub errs: AtomicU64, pub last_rx: AtomicU64, pub last_err: Mutex<String>, /// messages and bytes of each whole minute of its stream
    pub per_min: Mutex<Vec<(u32, u64)>>, pub tips: std::sync::RwLock<Option<Arc<std::collections::HashSet<Pk>>>> }
/// ON ITS OWN THREAD: a panic in here ends this arm alone
fn core_thread(mut k: Box<KerV>, q: crossbeam_channel::Receiver<VIn>, clock: Arc<Shared>) {
    arbx::runtime::nice_this_thread(CORE_NICE); let (sh, out) = (k.sh.clone(), k.out.clone());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loop {
        let mut n = 0;
        loop {
            let m = if n == 0 { match q.recv_timeout(Duration::from_millis(2)) { Ok(m) => m, Err(crossbeam_channel::RecvTimeoutError::Timeout) => break, Err(_) => return } } else { match q.try_recv() { Ok(m) => m, Err(crossbeam_channel::TryRecvError::Disconnected) => return, Err(_) => break } };
            match m { VIn::Tx(x) => k.tx(&x), VIn::Pool(x, at) => k.pool(&x, at), VIn::Conn => k.conn(), VIn::Set(x) => k.set(*x), VIn::Finish(r) => { let _ = r.send(k.finish(clock.cur_slot())); return; } VIn::Stop => { let _ = k.finish(clock.cur_slot()); return; } }
            n += 1; if n >= 64 { break; }
        }
        k.tick(clock.cur_slot());
    }));
    // (the feed's side channel is turned off by the main loop, at the switch; here only when this thread dies by itself)
    if let Err(e) = r {
        feed::tap_set(false, None);
        let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(); sh.dead.store(true, Ordering::Release);
        let _ = out.send(Out::Rec(serde_json::json!({"ev": "cv_file", "ok": false, "what": "arm died", "err": why, "t": now_ns()}))); let _ = out.send(Out::Line(format!("  CV: its thread DIED ({why}): CV's notes are off for this run (nothing else is touched)")));
    }
}
/// ITS POOL STREAM'S THREAD: its own connection, reconnecting until told to stop. It waits for the tables (the tip accounts are in them)
fn feed_thread(f: arbx::config::Feed, stop: Arc<AtomicBool>, sh: Arc<ShV>, tx: crossbeam_channel::Sender<VIn>, tie: Option<Arc<lv::Tie>>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return }; let url = f.url.clone().unwrap_or_default(); let token = f.token().ok().flatten();
    let err = |e: String| { sh.errs.fetch_add(1, Ordering::Relaxed); *sh.last_err.lock().unwrap_or_else(|x| x.into_inner()) = redact(&e).chars().take(200).collect(); };
    let (mut min, mut nm, mut nb) = (0u64, 0u32, 0u64);
    while !stop.load(Ordering::SeqCst) {
        let Some(tips) = sh.tips.read().unwrap_or_else(|e| e.into_inner()).clone() else { std::thread::sleep(Duration::from_millis(200)); continue };
        sh.conns.fetch_add(1, Ordering::Relaxed); while tx.send_timeout(VIn::Conn, Duration::from_millis(200)).is_err() { if stop.load(Ordering::SeqCst) { return; } }
        let r = rt.block_on(feed::pool_once(&url, token.as_deref(), f.token_header.as_deref(), Some(tips), tie.as_ref().and_then(|t| t.user.get().copied()), &mut |bytes, x, own, _lag| {
            if stop.load(Ordering::Relaxed) { return false; }
            let t = now_ns(); sh.msgs.fetch_add(1, Ordering::Relaxed); sh.bytes.fetch_add(bytes as u64, Ordering::Relaxed); sh.last_rx.store(t, Ordering::Relaxed);
            let m = t / 60_000_000_000; if m != min { if min != 0 { let mut g = sh.per_min.lock().unwrap_or_else(|e| e.into_inner()); if g.len() >= 2_880 { g.remove(0); } g.push((nm, nb)); } min = m; nm = 0; nb = 0; } nm += 1; nb += bytes as u64;
            if let (Some(o), Some(t)) = (own, tie.as_ref()) { t.tell(lv::LIn::Own(Box::new(own_of(o)))); }
            if let Some(x) = x { if tx.try_send(VIn::Pool(Box::new(x), Instant::now())).is_err() { sh.pool_drop.fetch_add(1, Ordering::Relaxed); } }
            true
        }));
        if let Err(e) = r { err(format!("{e:#}")); }
        if stop.load(Ordering::SeqCst) { break; }
        std::thread::sleep(Duration::from_secs(1));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Cv { pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>, pub used: bool, pub on: bool, pub k: KeysV, /// its queue: Some = it runs (on_exec's one branch)
    pub tap: Option<crossbeam_channel::Sender<VIn>>, h: Option<std::thread::JoinHandle<()>>, feed_stop: Option<Arc<AtomicBool>>, pub sh: Arc<ShV>, pub dead: bool, set_due: bool, pub us_tap: Ring, pub ctl_changes: u64, pub ctl_errors: u64, pub no_threads: bool, /// dip122: the buying and selling part
    pub lv: lv::Lm,
    #[cfg(test)]
    pub parked: Option<(Box<KerV>, crossbeam_channel::Receiver<VIn>)> }
impl Default for Cv { fn default() -> Cv { Cv { ctl: None, used: false, on: false, k: KeysV::default(), tap: None, h: None, feed_stop: None, sh: Arc::new(ShV::default()), dead: false, set_due: false, us_tap: Ring::default(), ctl_changes: 0, ctl_errors: 0, no_threads: cfg!(test), lv: lv::Lm::default(),
    #[cfg(test)]
    parked: None } } }
impl PsLive {
    pub(super) fn cv_start(&mut self) { let bags = self.cv.lv.path.take(); self.cv = Cv { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() }; self.cv.lv.path = bags; self.cvl_start(); self.cv_ctl_check(true); }
    pub(super) fn cv_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.cv.ctl.clone() else { return }; if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok(); if let Some(c) = self.cv.ctl.as_mut() { c.2 = Instant::now(); } if !force && mt == mt0 { return; } if let Some(c) = self.cv.ctl.as_mut() { c.1 = mt; }
        let (cur, curl) = (self.cv.k.clone(), self.cv.lv.k.clone()); let got = match std::fs::read(&path) { Ok(b) => ctl_parse_l(&b, &cur, &curl), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse_l(b"{}", &cur, &curl), Err(e) => Err(e.to_string()) }; self.cv_apply(got, &path);
    }
    pub(super) fn cv_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) { let mut s = r.clone(); s["ev"] = "cv_switch".into(); s["ok"] = ok.into(); s["t"] = now_ns().into(); self.rec(s); r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); r["t"] = now_ns().into(); self.rec(r); self.line(l); }
    pub(super) fn cv_state(&self) -> serde_json::Value { let mut j = serde_json::json!({K_MODE: if self.cv.on { "log" } else { "off" }}); for (k, v) in self.cv.k.state() { j[k] = v; } if lv::opened() { for (k, v) in self.cv.lv.k.state() { j[k] = v; } } j }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn cv_apply(&mut self, got: Result<CtlV, String>, path: &str) {
        let c = match got { Ok(c) => c, Err(e) => { if self.cv.used { self.cv.ctl_errors += 1; self.cv_out(false, serde_json::json!({"dip121": true, "key": "the file", "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip121: the control file is not taken ({e}): nothing changes")); } return } };
        if c.any && (c.on == Some(true) || !c.errs.is_empty()) { self.cv.used = true; } if !self.cv.used { return; }
        let mut c = c; for (k, e) in std::mem::take(&mut c.errs) { self.cv.ctl_errors += 1; self.cv_out(false, serde_json::json!({"dip121": true, "key": k, "err": e, "path": path, "by": c.k.by}), format!("  PRESEND LIVE LEDGER MODES dip121: \"{k}\" REFUSED ({e}): the old value stays")); }
        // (dip122: a bag may need its pool: "cv_pools" off waits until CV is not live and has none)
        if self.cv.k.pools && !c.k.pools && (self.cv.lv.on || !self.cvl_idle()) { c.k.pools = true; self.cv_out(false, serde_json::json!({"dip122": true, "key": "cv_pools", "err": "CV is live or has bags: write \"cv_mode\" log and wait for its last sale", "path": path}), "  PRESEND LIVE LEDGER MODES dip122: \"cv_pools\" off is NOT taken: CV is live or has bags".into()); }
        let was = self.cv_state(); let ch = self.cv.k != c.k; let files = self.cv.k.model != c.k.model || self.cv.k.table != c.k.table; let pools = self.cv.k.pools != c.k.pools || self.cv.k.feed != c.k.feed; self.cv.k = c.k; self.cv.on = c.on.unwrap_or(self.cv.on); self.cv.lv.k = c.l; if c.on.is_some() { self.cv.lv.asked = c.live; }
        if files && self.cv.on && self.cv.tap.is_some() && !self.cvl_idle() && !self.cv.lv.files_wait { self.cv.lv.files_wait = true; self.line("  CV: the new files WAIT until its last bag is gone (its forecasts are what sells the bags); no new buy until then".into()); } if self.cv.on { self.cv.lv.off_due = false; }
        // (dip122: "off" with bags open: no buy, everything sold now; the notes end when the last one is gone)
        if !self.cv.on && self.cv.tap.is_some() && !self.cvl_idle() { if !std::mem::replace(&mut self.cv.lv.off_due, true) { self.line("  CV OFF: its bags are sold now; the notes end when the last one is gone".into()); } }
        else if !self.cv.on { self.cv_thread_stop(); } else if self.cv.tap.is_none() && !self.cv.dead { self.cv_thread_start(); } else { if ch { self.cv.set_due = true; self.cv_set(); } if pools { self.cv_feed_stop(); self.cv_feed_start(); } }
        self.cvl_apply(path); let now_s = self.cv_state(); if now_s == was { return; } self.cv.ctl_changes += 1; let (mut chg, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
        for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { chg[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
        let m = if self.cv.on && self.cv.lv.on { format!("CV IS LIVE{}: its limits and levers hold from now on", if self.cfg.dry { " IN A DRY RUN (nothing is sent)" } else { "" }) } else if self.cv.on { format!("CV LOG: a model of its own; its forecasts, would-buys and their paper money are noted (MODELLED), NOTHING IS SENT{}", if self.cv.k.pools { "" } else { "; cv_pools off: curve trades only" }) } else { "CV OFF: nothing".to_string() };
        self.cv_out(true, serde_json::json!({"dip121": chg, "was": {"dip121": old}, "path": path, "by": self.cv.k.by}), format!("  PRESEND LIVE LEDGER MODES dip121: {} ({path}) | {m}", txt.join(", ")));
    }
    /// the new keys to the thread; a full queue: again at the next tick
    pub(super) fn cv_set_again(&mut self) { self.cv.set_due = true; self.cv_set(); }
    fn cv_set(&mut self) { if self.cv.lv.files_wait || !std::mem::take(&mut self.cv.set_due) { return; } if let Some(t) = self.cv.tap.as_ref() { self.cv.set_due = matches!(t.try_send(VIn::Set(Box::new(self.cv.k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); } }
    pub(super) fn cv_thread_start(&mut self) {
        let sh = Arc::new(ShV::default()); let mut ker = Box::new(KerV::new(self.cv.k.clone(), self.out.clone(), sh.clone())); if lv::opened() { ker.lv = Some(Box::new(LvT { tie: self.cv.lv.tie.clone(), ..Default::default() })); } self.cv.sh = sh; let (tx, rx) = crossbeam_channel::bounded::<VIn>(Q_TAP);
        #[cfg(test)]
        if self.cv.no_threads { self.cv.tap = Some(tx); self.cv.parked = Some((ker, rx)); return; }
        let clock = self.sh.clone();
        match std::thread::Builder::new().name("cv-core".into()).spawn(move || core_thread(ker, rx, clock)) {
            Ok(h) => { self.cv.tap = Some(tx); self.cv.h = Some(h); self.cv_feed_start(); }
            Err(e) => { self.rec(serde_json::json!({"ev": "cv_file", "ok": false, "what": "no thread", "err": e.to_string(), "t": now_ns()})); self.line(format!("  CV: no thread ({e}): off")); }
        }
    }
    fn cv_feed_stop(&mut self) { if let Some(s) = self.cv.feed_stop.take() { s.store(true, Ordering::SeqCst); } }
    /// its own PumpSwap stream ("cv_pools" on), on the endpoint of one of the run's yellowstone-tx feeds
    fn cv_feed_start(&mut self) {
        let Some(tx) = self.cv.tap.clone() else { return }; if !self.cv.k.pools || self.cv.no_threads { return; } let want = self.cv.k.feed.clone();
        let f = super::ps95_pp1::PP1_FEEDS.get().and_then(|v| match &want { Some(n) => v.iter().find(|f| f.name == *n).cloned(), None => v.first().cloned() });
        let Some(f) = f else { self.rec(serde_json::json!({"ev": "cv_file", "ok": false, "what": "pool stream", "err": "no such yellowstone-tx feed in the run's config: no pool is seen (curve trades only)", "want": want, "t": now_ns()})); self.line(format!("  CV pool STREAM: NONE ({}): no pool is seen, curve trades only", want.map_or("no yellowstone-tx [[feed]] in the run's config".into(), |n| format!("no yellowstone-tx [[feed]] named {n}")))); return };
        let (name, sh, stop, tie) = (f.name.clone(), self.cv.sh.clone(), Arc::new(AtomicBool::new(false)), lv::opened().then(|| self.cv.lv.tie.clone())); self.cv.feed_stop = Some(stop.clone()); let ok = std::thread::Builder::new().name("cv-feed".into()).spawn(move || feed_thread(f, stop, sh, tx, tie)).is_ok();
        self.rec(serde_json::json!({"ev": "cv_file", "ok": ok, "what": "pool stream", "feed": name, "include": "PumpSwap", "failed": false, "t": now_ns()})); self.line(format!("  CV pool STREAM: its own PumpSwap stream on {name}'s endpoint {} (successful transactions only)", if ok { "started" } else { "FAILED TO START" }));
    }
    /// (never waits: the threads end by themselves and give their memory back)
    pub(super) fn cv_thread_stop(&mut self) { self.cv_feed_stop(); if let Some(t) = self.cv.tap.take() { self.cv.sh.stop.store(true, Ordering::Release); feed::tap_set(false, None); if !self.cv.no_threads { let _ = t.try_send(VIn::Stop); } } self.cv.h = None; }
    /// ONE EXECUTED TX to its thread: a copy over its own queue, never a wait; a full queue loses it for this arm alone
    pub(super) fn cv_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>) {
        if self.cv.lv.tx.is_some() { self.cvl_trade(a, x); }
        let Some(t) = self.cv.tap.as_ref() else { return }; if !x.ok || (x.trades.is_empty() && x.creates.is_empty()) { return; } let t0 = Instant::now();
        // (a feed time more than ten minutes off the clock: not a run but a replay of recorded slots)
        let now = now_ns(); let virt = arbx::feeds::clock::virtual_time().is_some() || now.abs_diff(a.t_rx) > REPLAY_NS;
        let m = VTx { slot: a.slot as u32, idx: x.index.min(u32::MAX as u64) as u32, fee: x.fee, t_rx: a.t_rx, to_tap_us: if virt { 0.0 } else { now.saturating_sub(a.t_rx) as f32 / 1e3 }, at: t0, virt, payer: a.tx.keys.first().copied().unwrap_or_default(), mayhem: x.mayhem, note: feed::take(&a.tx.sig),
            tr: x.trades.iter().map(|e| CT { mint: e.mint, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, fbp: e.fbps + e.cbps }).collect(), cr: x.creates.iter().map(|c| (c.mint, c.creator)).collect(),
            lok: if lv::opened() { x.creates.iter().take(64).enumerate().filter(|(_, c)| launch_of(&c.mint).is_some_and(|l| psrearm::launch_refusal(Some(&l), self.allow_holder).is_none())).fold(0u64, |a, (i, _)| a | 1 << i) } else { 0 } };
        // (a replay is not real time: there, and only there, a full queue is waited for; a run never waits)
        let lost = if m.virt && !self.cv.no_threads { t.send_timeout(VIn::Tx(Box::new(m)), Duration::from_secs(30)).is_err() } else { t.try_send(VIn::Tx(Box::new(m))).is_err() };
        if lost { self.cv.sh.tap_drop.fetch_add(1, Ordering::Relaxed); } self.cv.us_tap.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    pub(super) fn cv_tick(&mut self) {
        self.cv_ctl_check(false); self.cv_set(); self.cvl_tick();
        // (a thread that was ended in the moment it read its files may have turned the side channel on behind the switch: off)
        if self.cv.tap.is_none() && feed::tap_is_on() { feed::tap_set(false, None); }
        if self.cv.tap.is_some() && !self.cv.dead && (self.cv.sh.dead.load(Ordering::Acquire) || self.cv.h.as_ref().is_some_and(|h| h.is_finished())) {
            self.cv.dead = true; self.cvl_notes_gone(); self.cv_thread_stop(); self.rec(serde_json::json!({"ev": "cv_file", "ok": false, "what": "thread died", "t": now_ns()})); self.line("  CV: its thread DIED: CV's notes are off for this run (nothing else is touched)".into());
        }
    }
    pub(super) fn cv_fs(&self) -> Option<serde_json::Value> { self.cv.used.then(|| self.cv_state()) }
    /// run_end: the arm's numbers (waits up to 30 s: it writes its last records first); None: "cv_mode" never on
    pub(super) fn cv_finish(&mut self) -> Option<serde_json::Value> {
        let live = self.cvl_finish(); if !self.cv.used { return live.map(|l| serde_json::json!({"live": l})); } let (tx, rx) = crossbeam_channel::bounded(1); self.cv_feed_stop();
        let mut j = match self.cv.tap.take() {
            #[cfg(test)]
            Some(_) if self.cv.no_threads => { let s = self.sh.cur_slot(); self.cv.parked.as_mut().map(|p| p.0.finish(s)).unwrap_or_else(|| serde_json::json!({})) }
            Some(t) => { if t.send_timeout(VIn::Finish(tx), Duration::from_secs(2)).is_ok() { rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| serde_json::json!({"err": "no answer from its thread"})) } else { serde_json::json!({"err": "its queue is full"}) } }
            None => serde_json::json!({}),
        };
        feed::tap_set(false, None);
        let p = self.cv.us_tap.pct(); j["mode"] = self.cv_state()[K_MODE].clone(); j["dead"] = self.cv.dead.into(); j["ctl_changes"] = self.cv.ctl_changes.into(); j["ctl_errors"] = self.cv.ctl_errors.into(); j["tap_us"] = serde_json::json!([p.0, p.1]); j["tap_lost"] = self.cv.sh.tap_drop.load(Ordering::Relaxed).into(); j["keys"] = self.cv_state(); if let Some(l) = live { j["live"] = l; } Some(j)
    }
}
#[cfg(test)]
#[path = "dip121_cv_tests.rs"]
pub mod dip121_cv_tests;
