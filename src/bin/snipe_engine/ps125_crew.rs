// =====================================================================================================================
// dip118 CREW ("crew_mode"), THE NOTES: off (absent: nothing of this runs, the engine is dip116's) | log. "live" is refused aloud unless the engine was started for it; what "live"
// does is ps126_crewlive.rs (stage 2). The rule is src/crew.rs (the frozen CREWMODEL in the frozen form of sniper-crewopt-1231). NOTHING HERE CAN SEND: this file holds no lane, no key
// and no socket; what leaves it are journal records, lines, and (only while ps126's `want` is set) a pick or a sale's word through ps126's one handle (`dip118_nothing_can_be_sent`
// reads the text).
//
// AN ARM OF ITS OWN  No score, pick or filter of any other arm comes in here and none of CREW goes to them: its own thread ("crew-core", below the main loop's priority), its own
//   copy of each executed pump tx over its own queue, its own coins, records, files, keys and counts. The main loop never waits for it: a full queue is this arm's loss alone;
//   a panic in here ends this arm alone. What it asks of the main loop: the live gate's word on a coin's launch (ps115_launch.rs), asked at the coin's first trade and kept.
// THE SIGNAL  2-12 wallets buy one standard curve coin in one slot, neighbours at most 3 places apart. Every buy that makes or lengthens a group is scored at once, as if it were
//   the last ("step"); the frozen signal is the whole group, fixed when a row that does not belong to it or a later slot is seen ("closed"). Both times are written.
// FAIL CLOSED  No file, a wrong sha256, a model or records that are too old, trades lost at a full queue, a hole in the feed, a coin not seen from its first trade, a launch the
//   gate did not judge: no pick; said once.
// KEYS  crew_mode off | log · crew_model + _sha256 (CRWM, taught every morning) · crew_model_age_h 36 · crew_state + _sha256 (CRWS: the records) · crew_state_age_h 24 (asked at a
//   start) · crew_state_from newest | files · crew_save (a path prefix: its own records at the day's turn, at the end, and every crew_save_min minutes if not 0) ·
//   crew_turn_utc "03:45" (the day's turn: the tables a tape starts anew) · crew_tape (a replay only: the tape's tips, block sizes and times, tools/crew_tape.py)
// RECORDS (every number of money is MODELLED and says so)  crew_file · crew_signal (every signal over .002) · crew_settled (a would-buy's paper, per landing delay) ·
//   crew_sum each hour and at the end (also when the key goes off) · crew_status 30 s after the first trade, then every 10 minutes · run_end and the filter state: "dip118_crew".
// =====================================================================================================================
use super::*;
use arbx::crew::{self, Blocks, Core, Eval, Model, PRow, Tr, BAR_BLOCK, BAR_BUY, GAP, LIMIT, SIZE};
use arbx::feeds::clock::now_ns;
use super::ps126_crewlive::{self as lv, LKeys, LvIn, ThL};
use std::collections::{BTreeMap, VecDeque};

const CTL_EVERY: Duration = Duration::from_secs(10);
pub const Q_TAP: usize = 65_536;
const CORE_NICE: i32 = 10;
/// so many slots without a trade: the feed had a hole
const SILENT: u32 = 25;
const SLOT_H: f64 = 0.216 / 3600.0;
/// landing delays of the paper (ms behind the decision); the fifth line is "the next slot"
pub const DELAYS: [u64; 4] = [30, 46, 70, 110];
pub const DNAMES: [&str; 5] = ["30ms", "46ms", "70ms", "110ms", "next_slot"];
const FLIGHT_NS: u64 = 90_000_000;
const KINDS: [&str; 3] = ["at_last_buy", "at_closed", "at_first_crossing"];
const SUM_NS: u64 = 3_600_000_000_000;
const STATUS_NS: u64 = 600_000_000_000;
/// the first status record comes so long after the first trade (a check soon after a start has something to read)
const STATUS_FIRST_NS: u64 = 30_000_000_000;
/// a transaction whose feed time is so far off the clock comes from a replay
const REPLAY_NS: u64 = 600_000_000_000;

// ---------------------------------------------------------------------------------------------------------------- the keys
pub const K_MODE: &str = "crew_mode";
pub const KEYS: [&str; 11] = ["crew_model", "crew_model_sha256", "crew_model_age_h", "crew_state", "crew_state_sha256", "crew_state_age_h", "crew_state_from", "crew_save", "crew_save_min", "crew_turn_utc", "crew_tape"];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlC { pub path: Option<String>, pub sha: Option<String> }
#[derive(Clone, Debug, PartialEq)]
pub struct KeysC { pub model: FlC, pub model_age_h: f64, pub state: FlC, pub state_age_h: f64, pub own_save: bool, pub save: Option<String>, pub save_min: u64, /// minutes after midnight UTC
    pub turn_utc: u32, pub tape: Option<String> }
impl Default for KeysC { fn default() -> KeysC { KeysC { model: FlC::default(), model_age_h: 36.0, state: FlC::default(), state_age_h: 24.0, own_save: true, save: None, save_min: 0, turn_utc: 3 * 60 + 45, tape: None } } }
impl KeysC {
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        KEYS.into_iter().zip([self.model.path.clone().into(), self.model.sha.clone().into(), self.model_age_h.into(), self.state.path.clone().into(), self.state.sha.clone().into(), self.state_age_h.into(), if self.own_save { "newest" } else { "files" }.into(),
            self.save.clone().into(), self.save_min.into(), format!("{:02}:{:02}", self.turn_utc / 60, self.turn_utc % 60).into(), self.tape.clone().into()]).collect()
    }
}
fn set_key(k: &mut KeysC, key: &str, x: &serde_json::Value) -> Result<(), String> {
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}"));
    let txt = || x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".to_string());
    let sha = || txt().and_then(|s| { let s = s.to_ascii_lowercase(); if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) { Ok(s) } else { Err("64 hex digits".into()) } });
    match key {
        "crew_model" => k.model.path = Some(txt()?), "crew_model_sha256" => k.model.sha = Some(sha()?), "crew_state" => k.state.path = Some(txt()?), "crew_state_sha256" => k.state.sha = Some(sha()?),
        "crew_model_age_h" => k.model_age_h = f(0.1, 240.0)?, "crew_state_age_h" => k.state_age_h = f(0.1, 240.0)?, "crew_state_from" => k.own_save = match x.as_str() { Some("newest") => true, Some("files") => false, _ => return Err("newest | files".into()) },
        "crew_save" => k.save = Some(txt()?), "crew_save_min" => k.save_min = x.as_u64().filter(|v| *v == 0 || (30..=1_440).contains(v)).ok_or("0 or an integer 30..1440")?,
        "crew_turn_utc" => { let t = txt()?; let p: Vec<&str> = t.split(':').collect(); let (h, m) = (p.first().and_then(|s| s.parse::<u32>().ok()), p.get(1).and_then(|s| s.parse::<u32>().ok())); match (p.len(), h, m) { (2, Some(h), Some(m)) if h < 24 && m < 60 => k.turn_utc = h * 60 + m, _ => return Err("HH:MM".into()) } }
        "crew_tape" => k.tape = Some(txt()?),
        _ => return Err("unknown crew key".into()),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct CtlC { /// None: refused, the mode in force stays
    pub on: Option<bool>, pub k: KeysC, pub errs: Vec<(String, String)>, pub any: bool, /// stage 2: the sending part's keys (ps126)
    pub lk: LKeys }
/// the control file's crew keys (pure): absent = the default, refused = the value in force. Err: not a JSON object: nothing changes
pub fn ctl_parse(b: &[u8], cur: &KeysC) -> Result<CtlC, String> { ctl_parse2(b, cur, &LKeys::default()) }
/// `ctl_parse` with the sending part's keys in force (`cur_l`)
pub fn ctl_parse2(b: &[u8], cur: &KeysC, cur_l: &LKeys) -> Result<CtlC, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?; let o = v.as_object().ok_or("not an object")?; let mut errs = Vec::new(); let word = |k: &str| o.get(k).filter(|x| !x.is_null()).map(|x| x.as_str().unwrap_or("?").to_string());
    let asked = lv::asked(word(K_MODE).as_deref());
    let on = match word(K_MODE).as_deref() { None | Some("off") => Some(false), Some("log") => Some(true), Some(_) if asked => Some(true), Some("live") => { errs.push((K_MODE.into(), format!("\"{K_MODE}\": {}", lv::NO_LIVE))); None } Some(_) => { errs.push((K_MODE.into(), format!("\"{K_MODE}\": {} (off | log)", o[K_MODE]))); None } };
    let mut k = KeysC::default(); let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS { let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue }; if let Err(w) = set_key(&mut k, key, x) { errs.push((key.to_string(), format!("\"{key}\": {x} ({w})"))); if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v); } } }
    // stage 2: the sending part's keys (absent = its default, refused = the value in force)
    let mut lk = LKeys { live: asked, ..LKeys::default() }; let lwas: BTreeMap<&str, serde_json::Value> = cur_l.state().into_iter().collect();
    for key in lv::LKEYS { let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue }; if let Err(w) = lv::set_key(&mut lk, key, x) { errs.push((key.to_string(), format!("\"{key}\": {x} ({w})"))); if let Some(v) = lwas.get(key) { let _ = lv::set_key(&mut lk, key, v); } } }
    for key in o.keys() { if key.starts_with("crew") && key != K_MODE && !KEYS.contains(&key.as_str()) && !lv::LKEYS.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown crew key"))); } }
    Ok(CtlC { on, k, errs, any: o.keys().any(|k| k.starts_with("crew")), lk })
}

// ---------------------------------------------------------------------------------------------------------------- the files
fn sha_file(p: &str) -> Result<String, String> {
    use sha2::Digest; use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| format!("{p}: {e}"))?; let (mut h, mut b) = (sha2::Sha256::new(), vec![0u8; 1 << 20]);
    loop { let n = f.read(&mut b).map_err(|e| format!("{p}: {e}"))?; if n == 0 { break; } h.update(&b[..n]); }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
fn checked(f: &FlC, key: &str) -> Result<String, String> {
    let p = f.path.clone().ok_or_else(|| format!("no \"{key}\""))?; let want = f.sha.as_ref().ok_or_else(|| format!("no \"{key}_sha256\""))?; let h = sha_file(&p)?;
    if h != *want { return Err(format!("{p}: sha256 {}.., the control file says {}..", &h[..12], &want[..12])); } Ok(p)
}
fn gap_h(at: u32, slot: u32) -> f64 { (at.saturating_sub(slot) as f64 * SLOT_H * 1e4).round() / 1e4 }
/// a file whose last slot is `slot`, at the chain's slot `at`: too old, or from the future?
pub fn age_err(at: u32, slot: u32, max: f64, key: &str) -> Option<String> {
    if at == 0 { return Some("the chain's slot is not known yet".into()); } if slot > at { return Some(format!("its last slot {slot} is ahead of the chain's {at}")); }
    let g = gap_h(at, slot); (g > max).then(|| format!("{g:.1} h old ({key} {max})"))
}
/// the last slot a start file says in its head
fn head_slot(p: &str) -> Result<u32, String> {
    use std::io::Read; let mut f = std::fs::File::open(p).map_err(|e| format!("{p}: {e}"))?; let mut b = [0u8; 12]; f.read_exact(&mut b).map_err(|e| format!("{p}: {e}"))?; if &b[..8] != crew::STATE_MAGIC { return Err(format!("{p}: not a CREW start file")); }
    let n = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize; if n > 1 << 20 { return Err(format!("{p}: its head")); } let mut h = vec![0u8; n]; f.read_exact(&mut h).map_err(|e| format!("{p}: {e}"))?;
    serde_json::from_slice::<serde_json::Value>(&h).ok().and_then(|j| j["slot"].as_u64()).map(|s| s as u32).ok_or_else(|| format!("{p}: no slot in its head"))
}
/// THE ARM'S OWN SAVE: "<crew_save>.crws" and beside it "<crew_save>.json" (sha256, slot), written behind the records. None: there is none
fn own_save(p: &str) -> Result<Option<(FlC, u32)>, String> {
    let l = format!("{p}.json"); let b = match std::fs::read(&l) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) => return Err(format!("{l}: {e}")) }; let j: serde_json::Value = serde_json::from_slice(&b).map_err(|e| format!("{l}: {e}"))?;
    Ok(Some((FlC { path: Some(format!("{p}.crws")), sha: Some(j["sha256"].as_str().ok_or(format!("{l}: no sha256"))?.to_string()) }, j["slot"].as_u64().ok_or(format!("{l}: no slot"))? as u32)))
}
/// a replay's tape: tips, block sizes, block times (tools/crew_tape.py), read forward as the replay goes
struct Tape { f: std::io::BufReader<std::fs::File>, bt: Vec<(u32, f64)>, next: Option<(u32, u32, u32)>, slot: u32, tips: FxHashMap<u32, u32> }
impl Tape {
    fn open(p: &str) -> Result<Tape, String> {
        use std::io::Read; let mut f = std::io::BufReader::new(std::fs::File::open(p).map_err(|e| format!("{p}: {e}"))?); let mut b = [0u8; 12]; f.read_exact(&mut b).map_err(|e| format!("{p}: {e}"))?; if &b[..8] != b"CRWX\x01\0\0\0" { return Err(format!("{p}: not a CREW tape file")); }
        let n = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize; let mut h = vec![0u8; n.min(1 << 24)]; f.read_exact(&mut h).map_err(|e| format!("{p}: {e}"))?; let j: serde_json::Value = serde_json::from_slice(&h).map_err(|e| format!("{p}: {e}"))?;
        let bt = j["bt"].as_array().map(|a| a.iter().filter_map(|x| Some((x[0].as_u64()? as u32, x[1].as_f64()?))).collect()).unwrap_or_default();
        let mut t = Tape { f, bt, next: None, slot: 0, tips: FxHashMap::default() }; t.read(); Ok(t)
    }
    fn read(&mut self) { use std::io::Read; let mut b = [0u8; 12]; self.next = self.f.read_exact(&mut b).ok().map(|_| (u32::from_le_bytes(b[0..4].try_into().unwrap()), u32::from_le_bytes(b[4..8].try_into().unwrap()), u32::from_le_bytes(b[8..12].try_into().unwrap()))); }
    /// the tape up to `slot`: block sizes into the core, the slot's tips at hand
    fn to(&mut self, slot: u32, core: &mut Core) {
        if slot <= self.slot { return; } self.tips.clear(); self.slot = slot;
        while let Some((s, i, v)) = self.next { if s > slot { break; } if i == u32::MAX { core.size_exact(s, v); } else if s == slot { self.tips.insert(i, v); } self.read(); }
    }
    /// the builder's time of a slot
    fn secs(&self, s: u32) -> f64 { if self.bt.is_empty() { return 0.0; } let mut q = self.bt.partition_point(|x| x.0 <= s); if q > 0 { q -= 1; } (s as f64 - self.bt[q].0 as f64).mul_add(0.2163, self.bt[q].1) }
}

// ---------------------------------------------------------------------------------------------------------------- the paper
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Var { land: Option<(u32, u32)>, t_sale: Option<u64>, done: bool, filled: bool, ratio: f32, front: u32, s_land: u32, normal: f64, cautious: f64, held: f32 }
/// a would-buy on paper. kind 0: decided when the group's last buy was scored; 1: when the group was known to be whole; 2 (a watch row): at the first buy whose score was over the bar
struct Paper { kind: usize, mint: Pk, coin: u64, slot: u32, score: f32, v_ref: f64, td: u64, rows: Vec<PRow>, sorted: usize, var: [Var; 5], rows_then: u32 }
#[derive(Clone, Default)]
struct Line { tries: u32, fills: u32, n: Vec<f32>, c: Vec<f32> }
impl Line {
    fn json(&self) -> serde_json::Value { let s = |v: &[f32]| v.iter().map(|x| *x as f64).sum::<f64>(); let w5 = |v: &[f32]| { let mut z = v.to_vec(); z.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal)); s(&z[z.len().min(5)..]) }; let r = |x: f64| (x * 1e5).round() / 1e5;
        serde_json::json!({"tries": self.tries, "fills": self.fills, "refused": self.tries - self.fills, "normal": r(s(&self.n)), "cautious": r(s(&self.c)), "normal_without_5_best": r(w5(&self.n)), "cautious_without_5_best": r(w5(&self.c))}) }
}
#[derive(Clone, Copy)]
struct Lat { t_rx: u64, to_tap: f32, queue: f32, compute: f32 }
impl Lat { fn ready(&self) -> f32 { self.to_tap + self.queue + self.compute } fn td(&self) -> u64 { self.t_rx + (self.ready() as f64 * 1e3) as u64 } }
struct Step { slot: u32, last: Lat, rows: u32, /// the first buy of this group whose score was over the bar: (rows then, score, time, reserve, its place)
    cross: Option<(u32, f32, Lat)>, /// stage 2: the group's last buy as the feed gave it; a pick of this group left already
    at: At, sent: bool }
/// a buy as the feed gave it: its place, signature, buyer, the curve right behind it, pump's fee
#[derive(Clone, Copy)]
pub struct At { pub idx: u32, pub sig: [u8; 64], pub user: Pk, pub vsol: u64, pub vtok: u64, pub fbp: u16 }
enum Vd { Asked, Ok, No(&'static str) }
#[derive(Default, Clone, Copy)]
struct NC { txs: u64, trades: u64, steps: u64, events: u64, ground: u64, signals: u64, blocked: u64, starts: u64, would: u64, refused: u64, not_whole: u64, not_ready: u64, early: u64, early_whole_ok: u64, early_never: u64, settled: u64, holes: u64, tips_none: u64, saves: u64, turns: u64, sizes_told: u64 }

pub struct KerC {
    k: KeysC, out: crossbeam_channel::Sender<Out>, pub sh: Arc<ShC>, core: Option<Box<Core>>, model_fl: FlC, model_slot: u32, state_from: String, tried: bool, said: Vec<String>, why_not: Option<String>,
    blocks: Blocks, blocks_c: Blocks, verdict: FxHashMap<u64, Vd>, asks: VecDeque<(Pk, u64, u32)>, steps: FxHashMap<u64, Step>, papers: Vec<Paper>, book: [[Line; 5]; 3],
    tip: (u32, u32), tiplog: VecDeque<(u64, u32, u32)>, first_rx: Vec<(u32, u64)>, top_slot: u32, feed_now: u64, virt: bool, tape: Option<Tape>, tape_said: bool, lost: u64, first_slot: u32, t0: u64,
    us_tap: Ring, us_queue: Ring, us_compute: Ring, us_ready: Ring, us_closed: Ring, us_tx: Ring, n: NC, size_slot: u32, next_sum: u64, next_status: u64, next_turn: u64, next_save: u64, last_lat: Option<Lat>, /// stage 2: its side of a live position (empty unless a pick left)
    pub lv: ThL, /// so many slots without a trade are a hole
    pub silent: u32,
    #[cfg(test)]
    pub panic_at: u32,
}
impl KerC {
    pub fn new(k: KeysC, out: crossbeam_channel::Sender<Out>, sh: Arc<ShC>) -> KerC {
        KerC { k, out, sh, core: None, model_fl: FlC::default(), model_slot: 0, state_from: String::new(), tried: false, said: Vec::new(), why_not: None, blocks: Blocks::default(), blocks_c: Blocks::default(), verdict: FxHashMap::default(), asks: VecDeque::new(), steps: FxHashMap::default(), papers: Vec::new(), book: Default::default(),
            tip: (0, 0), tiplog: VecDeque::new(), first_rx: vec![(0, 0); 1024], top_slot: 0, feed_now: 0, virt: false, tape: None, tape_said: false, lost: 0, first_slot: 0, t0: 0, us_tap: Ring::default(), us_queue: Ring::default(), us_compute: Ring::default(), us_ready: Ring::default(), us_closed: Ring::default(), us_tx: Ring::default(), n: NC::default(), size_slot: 0, next_sum: 0, next_status: 0, next_turn: 0, next_save: 0, last_lat: None, lv: ThL::default(), silent: SILENT,
            #[cfg(test)]
            panic_at: 0 }
    }
    fn rec(&self, ev: &str, mut v: serde_json::Value) { v["ev"] = ev.into(); v["t"] = now_ns().into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    /// a file that is not taken, a hole, a stop: said once
    fn no(&mut self, what: &str, err: String) { self.why_not = Some(format!("{what}: {err}")); let key = format!("{what}|{err}"); if self.said.contains(&key) { return; } self.said.push(key); self.rec("crew_file", serde_json::json!({"what": what, "ok": false, "err": err})); self.line(format!("  CREW {what} NOT taken ({err}): no pick")); }
    fn load_model(&mut self, at: u32) {
        if self.k.model == self.model_fl && self.core.as_ref().is_some_and(|c| c.model.is_some()) { return; }
        let f = self.k.model.clone(); let r = checked(&f, "crew_model").and_then(|p| std::fs::read(&p).map_err(|e| format!("{p}: {e}")).and_then(|b| Model::read(&b).map_err(|e| format!("{p}: {e}")))).and_then(|m| age_err(at, m.slot, self.k.model_age_h, "crew_model_age_h").map_or(Ok(m), Err));
        match r { Ok(m) => {
            let tips: Vec<Pk> = m.head["tips"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().and_then(|s| bs58::decode(s).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok())).collect()).unwrap_or_default();
            self.rec("crew_file", serde_json::json!({"what": "model", "ok": true, "path": f.path, "sha256": f.sha, "slot": m.slot, "gap_h": gap_h(at, m.slot), "upto": m.head["upto"], "trees": [m.boost.trees(), m.rand.trees()], "nodes": [m.boost.nodes(), m.rand.nodes()], "test_rows": m.tested, "tips": tips.len(), "mb": m.bytes() >> 20}));
            self.line(format!("  CREW model taken: {} (last slot {}, {:.1} h old; {} + {} trees, {} test rows the same; {} tip accounts)", f.path.clone().unwrap_or_default(), m.slot, gap_h(at, m.slot), m.boost.trees(), m.rand.trees(), m.tested, tips.len()));
            arbx::feeds::crew_tap_set(true, Some(tips)); self.model_slot = m.slot; self.model_fl = f; if let Some(c) = self.core.as_mut() { c.model = Some(m); } }
            Err(e) => self.no("model", e) }
    }
    /// the records at a start: the newer of the control file's and the arm's own save
    fn load_state(&mut self, at: u32) {
        self.tried = true; let mut pick: Option<(FlC, u32, &'static str)> = None;
        match self.k.state.path.clone().ok_or_else(|| "no \"crew_state\"".to_string()).and_then(|p| head_slot(&p)) { Ok(s) => pick = Some((self.k.state.clone(), s, "crew_state")), Err(e) => self.no("start file", e) }
        if self.k.own_save { if let Some(p) = self.k.save.clone() { match own_save(&p) { Ok(Some((f, s))) => if pick.as_ref().is_none_or(|x| s > x.1) && s <= at { pick = Some((f, s, "crew_save")); }, Ok(None) => {}, Err(e) => self.no("own save", e) } } }
        let Some((f, slot, key)) = pick else { return };
        let t0 = Instant::now();
        let r = age_err(at, slot, self.k.state_age_h, "crew_state_age_h").map_or(Ok(()), Err).and_then(|_| checked(&f, key)).and_then(|p| { let dir = std::path::Path::new(&p).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")).to_path_buf(); Core::load(&p, &dir).map_err(|e| format!("{p}: {e}")) });
        match r { Ok((mut c, head)) => { c.steps = true; c.live_bad = true; c.hole_at(at);
            self.rec("crew_file", serde_json::json!({"what": "state", "ok": true, "from": key, "path": f.path, "sha256": f.sha, "slot": slot, "gap_h": gap_h(at, slot), "head": head, "ms": t0.elapsed().as_millis() as u64, "mb": c.bytes() >> 20}));
            self.line(format!("  CREW records taken from {key}: {} (last slot {slot}, {:.1} h old; {} wallets, {} fee prints, {} pairs; {} ms). What happened between that slot and now is not in them", f.path.clone().unwrap_or_default(), gap_h(at, slot), c.wal.len(), c.prints.len(), c.pairs.len(), t0.elapsed().as_millis()));
            self.state_from = key.into(); self.core = Some(Box::new(c)); self.why_not = None; }
            Err(e) => self.no("start file", e) }
    }
    fn ready(&self) -> bool { self.core.as_ref().is_some_and(|c| c.model.is_some() && !c.sick()) }
    fn set(&mut self, k: KeysC) { let ch = k.model != self.k.model; if self.core.is_none() && (k.state != self.k.state || k.save != self.k.save) { self.tried = false; self.said.clear(); } self.k = k; if ch && self.core.is_some() { let at = self.top_slot; self.said.retain(|s| !s.starts_with("model|")); self.load_model(at); } }
    fn hole(&mut self, why: &str, slot: u32) {
        self.n.holes += 1; if let Some(c) = self.core.as_mut() { c.hole_at(slot); } self.steps.clear();
        self.rec("crew_file", serde_json::json!({"what": "hole", "ok": false, "err": why, "slot": slot})); self.line(format!("  CREW: a hole at slot {slot} ({why}): the coins alive now give no pick, the next ones do"));
    }
    fn tip_at(&self, t: u64) -> (u32, u32) { for x in self.tiplog.iter().rev() { if x.0 <= t { return (x.1, x.2); } } self.tiplog.front().map_or(self.tip, |x| (x.1, x.2)) }
    fn first_rx_of(&self, slot: u32) -> Option<u64> { if slot > self.top_slot { return None; } let e = self.first_rx[slot as usize % 1024]; if e.0 == slot { Some(e.1) } else if self.top_slot.saturating_sub(slot) >= 1024 { Some(0) } else { None } }

    /// one executed pump tx from the main loop
    pub fn tx(&mut self, m: &CTx) {
        #[cfg(test)]
        if self.panic_at != 0 && m.slot >= self.panic_at { panic!("asked for by a test"); }
        let t_deq = Instant::now(); self.n.txs += 1; self.virt = m.virt; let queue = t_deq.saturating_duration_since(m.at).as_nanos() as f32 / 1e3;
        let l = self.sh.tap_drop.load(Ordering::Relaxed); if l != self.lost { self.lost = l; self.hole("trades lost at a full queue", m.slot); }
        if self.top_slot != 0 && m.slot > self.top_slot.saturating_add(self.silent) { self.hole("no trade for more than 25 slots", m.slot); }
        if self.first_slot == 0 { self.first_slot = m.slot; self.t0 = m.t_rx; self.next_sum = m.t_rx + SUM_NS; self.next_status = m.t_rx + STATUS_FIRST_NS; self.next_save = m.t_rx + self.k.save_min * 60_000_000_000; let day = 86_400_000_000_000u64; let at = self.k.turn_utc as u64 * 60_000_000_000; self.next_turn = m.t_rx / day * day + at; if self.next_turn <= m.t_rx + 3_600_000_000_000 { self.next_turn += day; } }
        // what the feed has shown by now: the furthest place, when each slot was first seen
        self.feed_now = self.feed_now.max(m.t_rx);
        if m.slot > self.top_slot { let from = if self.top_slot == 0 { m.slot } else { self.top_slot + 1 }; for s in from.max(m.slot.saturating_sub(1023))..=m.slot { self.first_rx[s as usize % 1024] = (s, m.t_rx); } self.top_slot = m.slot; }
        if (m.slot, m.idx) > self.tip { self.tip = (m.slot, m.idx); self.tiplog.push_back((m.t_rx, m.slot, m.idx)); while self.tiplog.len() > 2 && self.tiplog[1].0 + 2_000_000_000 < self.feed_now { self.tiplog.pop_front(); } }
        if self.core.is_none() && !self.tried { self.load_state(m.slot); if self.core.is_some() { self.load_model(m.slot); } }
        if self.k.tape.is_some() && self.tape.is_none() && !self.tape_said { self.tape_said = true; if !m.virt { self.no("tape", "\"crew_tape\" is for a replay only".into()); } else { match Tape::open(self.k.tape.as_deref().unwrap()) { Ok(t) => self.tape = Some(t), Err(e) => self.no("tape", e) } } }
        let Some(mut core) = self.core.take() else { return };
        let mut tip = m.tip; let mut secs = m.t_rx as f64 / 1e9;
        if let Some(t) = self.tape.as_mut() { t.to(m.slot, &mut core); tip = t.tips.get(&m.idx).copied().unwrap_or(0); secs = t.secs(m.slot); } else if m.tip_none { self.n.tips_none += 1; }
        // the entries feed's count of a block where it has one (taken with the same care as elsewhere in the engine), once a new slot
        if self.tape.is_none() && m.slot != self.size_slot { self.size_slot = m.slot; for s in [4u32, 12, 24].map(|k| m.slot.saturating_sub(k)) { let (top, exact) = core.seen(s); if top > 0 && !exact { if let Some(x) = arbx::feeds::poh_index().slot_total(s as u64).filter(|x| x.valid && x.txs >= top as u64 && x.txs < 4 * top as u64 + 2_000) { core.size_exact(s, x.txs as u32); self.n.sizes_told += 1; } } } }
        core.saw(m.slot, m.idx);
        for (j, e) in m.tr.iter().enumerate() {
            self.n.trades += 1; let ck = crew::key(&e.mint);
            if !self.verdict.contains_key(&ck) { self.verdict.insert(ck, Vd::Asked); self.sh.launch.ask(m.slot, std::iter::once(e.mint)); self.asks.push_back((e.mint, ck, m.slot)); }
            let tr = Tr { s: m.slot, i: m.idx, j: j.min(255) as u8, buy: e.buy, mint: e.mint, user: e.user, payer: m.payer, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, fee: m.fee, tip, fbp: e.fbp, nev: m.tr.len().min(65535) as u16 };
            core.row(&tr, true, secs);
            let lat = Lat { t_rx: m.t_rx, to_tap: m.to_tap_us, queue, compute: t_deq.elapsed().as_nanos() as f32 / 1e3 }; self.last_lat = Some(lat);
            let row = PRow { s: m.slot, i: m.idx, j: j.min(255) as u8, buy: e.buy, v: e.vsol as f64 / 1e9 };
            for p in self.papers.iter_mut() { if p.coin == ck { p.rows.push(row); } }
            if !self.lv.idle() { self.lv.trade(&e.mint, e.buy, m.slot as u64); }
            let at = At { idx: m.idx, sig: m.sig, user: e.user, vsol: e.vsol, vtok: e.vtok, fbp: e.fbp };
            if !core.out.is_empty() { let outs: Vec<crew::Out> = core.out.drain(..).collect(); for o in outs { match o { crew::Out::Step(e) => self.on_step(&e, lat, at), crew::Out::Final(e) => self.on_final(&e, lat, Some((ck, row))) } } }
        }
        // the launch gate's answers
        while let Some((mint, ck, s)) = self.asks.front().copied() { match self.sh.launch.get(&mint, s) { Some(r) => { self.verdict.insert(ck, r.map_or(Vd::Ok, Vd::No)); self.asks.pop_front(); } None => if s + 90 < m.slot { self.verdict.insert(ck, Vd::No("not judged")); self.asks.pop_front(); } else { break } } }
        if m.slot % 64 == 0 { self.sh.launch.upto(m.slot); }
        self.core = Some(core); self.us_tx.add(t_deq.elapsed().as_nanos() as f32 / 1e3);
        self.after(m.slot);
    }
    /// a group grew by a buy and stands on the ground
    fn on_step(&mut self, e: &Eval, lat: Lat, at: At) {
        self.n.steps += 1; if e.score.is_nan() { return; }
        let st = self.steps.entry(e.seqx).or_insert(Step { slot: e.slot, last: lat, rows: 0, cross: None, at, sent: false }); st.last = lat; st.rows = e.rows; st.at = at;
        if e.score > BAR_BUY && st.cross.is_none() { st.cross = Some((e.rows, e.score, lat));
            // the watch row: acting at this buy, not knowing whether the group goes on
            let ok = e.whole && matches!(self.verdict.get(&e.coin), Some(Vd::Ok)) && self.ready_now();
            if ok && self.blocks_c.signal(e.coin, e.slot, e.score).would_buy { self.papers.push(Paper { kind: 2, mint: e.mint, coin: e.coin, slot: e.slot, score: e.score, v_ref: e.v1, td: lat.td(), rows: vec![PRow { s: e.slot, i: e.y_i as u32, j: e.y_j, buy: true, v: e.v1 }], sorted: 1, var: Default::default(), rows_then: e.rows });
                // stage 2, "crew_at" cross (a test row, not the frozen rule): the pick leaves at this buy
                if self.sh.lv.want() && self.sh.lv.cross() { self.pick(e, lat, at, true); if let Some(s) = self.steps.get_mut(&e.seqx) { s.sent = true; } } } }
    }
    fn ready_now(&self) -> bool { self.model_slot != 0 && age_err(self.top_slot, self.model_slot, self.k.model_age_h, "crew_model_age_h").is_none() }
    /// the group is whole: the frozen event. `row`: the trade that ended it, if it is one of a coin (it stands behind the group)
    fn on_final(&mut self, e: &Eval, now: Lat, row: Option<(u64, PRow)>) {
        self.n.events += 1; let st = self.steps.remove(&e.seqx); if !e.ground { return; } self.n.ground += 1;
        if e.score.is_nan() || !self.ready_now() { self.n.not_ready += 1; if self.model_slot != 0 { if let Some(er) = age_err(self.top_slot, self.model_slot, self.k.model_age_h, "crew_model_age_h") { self.no("model in force", er); } } return; }
        let Some(st) = st else { return }; let last = st.last;
        self.us_tap.add(last.to_tap); self.us_queue.add(last.queue); self.us_compute.add(last.compute); self.us_ready.add(last.ready()); let closed = (now.t_rx.saturating_sub(last.t_rx)) as f32 / 1e3 + now.ready(); self.us_closed.add(closed);
        let early = st.cross.filter(|c| c.0 < e.rows);
        if let Some(c) = st.cross { if c.0 < e.rows { self.n.early += 1; if e.score > BAR_BUY { self.n.early_whole_ok += 1; } } }
        if !(e.score > BAR_BLOCK) { if early.is_some() { self.n.early_never += 1; } return; }
        self.n.signals += 1;
        let refused: Option<&'static str> = match self.verdict.get(&e.coin) { Some(Vd::Ok) => None, Some(Vd::No(r)) => Some(r), _ => Some("not judged yet") };
        let mut v = crew::Verdict { blocked: false, starts: false, would_buy: false };
        if refused.is_some() { self.n.refused += 1; } else if !e.whole { self.n.not_whole += 1; } else { v = self.blocks.signal(e.coin, e.slot, e.score); let _ = self.blocks_c.signal(e.coin, e.slot, e.score); }
        if v.blocked { self.n.blocked += 1; } if v.starts { self.n.starts += 1; } if v.would_buy { self.n.would += 1; }
        let x: Vec<f32> = crew::inputs(&e.feat).to_vec();
        self.rec("crew_signal", serde_json::json!({"slot": e.slot, "place": e.y_i, "first_place": e.x_i, "mint": b58(&e.mint), "wallets": e.wpk.iter().map(b58).collect::<Vec<_>>(), "rows": e.rows, "boost": e.h, "rand": e.e, "score": e.score, "blocked": v.blocked, "starts_block": v.starts, "would_buy": v.would_buy,
            "launch": refused, "whole": e.whole, "reserve": e.v1, "us": {"to_tap": last.to_tap, "queue": last.queue, "compute": last.compute, "ready": last.ready(), "closed": closed},
            "first_over_bar": st.cross.map(|c| serde_json::json!({"rows": c.0, "score": c.1, "us_ready": c.2.ready()})), "x": x}));
        // stage 2, the frozen rule: the group is whole and starts a block over the bar: the pick leaves now (unless one left at an earlier buy of it)
        if v.would_buy && self.sh.lv.want() && !self.sh.lv.cross() && !st.sent { self.pick(e, last, st.at, false); }
        if v.would_buy { for (kind, td) in [(0, last.td()), (1, now.td().max(last.td()))] { let mut rows = vec![PRow { s: e.slot, i: e.y_i as u32, j: e.y_j, buy: true, v: e.v1 }]; if let Some((ck, r)) = row { if ck == e.coin && (r.s, r.i, r.j) > (e.slot, e.y_i as u32, e.y_j) { rows.push(r); } }
            self.papers.push(Paper { kind, mint: e.mint, coin: e.coin, slot: e.slot, score: e.score, v_ref: e.v1, td, rows, sorted: 1, var: Default::default(), rows_then: e.rows }); } }
    }
    /// stage 2: a pick leaves through ps126's handle (which exists only in a run started for it, and is asked only while `want`)
    fn pick(&mut self, e: &Eval, lat: Lat, at: At, cross: bool) {
        self.lv.pick(e.mint, e.slot as u64);
        self.sh.lv.tell(lv::CrewMsg::Pick(Box::new(lv::Pick { mint: e.mint, slot: e.slot as u64, idx: at.idx as u64, t_rx: lat.t_rx, sig: at.sig, user: at.user, wallets: e.wpk.clone(), vsol: at.vsol, vtok: at.vtok, fbp: at.fbp, score: e.score, rows: e.rows, cross, t_ready: now_ns(), us_ready: lat.ready() })));
    }
    /// the papers whose time has come; the hour's sum; the day's turn; the saves
    fn after(&mut self, slot: u32) {
        self.sh.lv.ready_is(self.ready() && self.ready_now());
        if !self.lv.idle() { self.lv.clock(slot as u64, &self.sh.lv); }
        let now = self.feed_now;
        let mut i = 0; while i < self.papers.len() { if self.settle(i, now) { let p = self.papers.swap_remove(i); self.settled(p); } else { i += 1; } }
        self.steps.retain(|_, s| s.slot + 2 >= slot);
        if now >= self.next_sum && self.next_sum != 0 { self.next_sum += SUM_NS; let j = self.sum_json(); self.line(self.say(&j)); self.rec("crew_sum", j); }
        if now >= self.next_status && self.next_status != 0 { self.next_status += STATUS_NS; let j = self.json(); self.rec("crew_status", j); }
        if now >= self.next_turn && self.next_turn != 0 && self.core.is_some() { while self.next_turn <= now { self.next_turn += 86_400_000_000_000; } self.turn(slot); }
        else if self.k.save_min > 0 && now >= self.next_save && self.core.is_some() { self.next_save = now + self.k.save_min * 60_000_000_000; self.save(slot, false); }
    }
    /// one paper as far as the feed's time allows. true: every line of it is done
    fn settle(&mut self, pi: usize, now: u64) -> bool {
        let (td, slot, v_ref) = { let p = &self.papers[pi]; (p.td, p.slot, p.v_ref) };
        { let p = &mut self.papers[pi]; if p.sorted < p.rows.len() { p.rows.sort_by(|a, b| (a.s, a.i, a.j).cmp(&(b.s, b.i, b.j))); p.rows.dedup_by(|a, b| (a.s, a.i, a.j) == (b.s, b.i, b.j)); p.sorted = p.rows.len(); } }
        let mut all = true;
        for d in 0..5 {
            let mut v = self.papers[pi].var[d]; if v.done { continue; }
            if v.land.is_none() { if d == 4 { v.land = Some((slot, u32::MAX)); v.s_land = slot + 1; } else { let t = td + DELAYS[d] * 1_000_000; if now > t { let l = self.tip_at(t).max((slot, self.papers[pi].rows[0].i)); v.land = Some(l); v.s_land = l.0; } } }
            if let Some(l) = v.land {
                let rows = &self.papers[pi].rows; let j = crew::land_row(rows, l); v.front = j as u32; v.ratio = (rows[j].v / v_ref) as f32;
                if rows[j].v / v_ref > LIMIT { v.done = true; v.filled = false; v.normal = -crew::REFUSED_COST; v.cautious = -crew::REFUSED_COST; }
                else {
                    if v.t_sale.is_none() { let qd = crew::sale_slot(rows, j, v.s_land); if let Some(t) = self.first_rx_of(qd) { v.t_sale = Some(t.max(td) + FLIGHT_NS); v.held = (qd - v.s_land) as f32; } }
                    if let Some(t) = v.t_sale { if now > t { let ls = self.tip_at(t).max(l); let y = crew::land_row(rows, ls).max(j); let (a, b) = crew::money(rows, j, y, SIZE); v.done = true; v.filled = true; v.normal = a - crew::TRIP_COST; v.cautious = b - crew::TRIP_COST; } }
                }
            }
            all &= v.done; self.papers[pi].var[d] = v;
        }
        all
    }
    fn settled(&mut self, p: Paper) {
        self.n.settled += 1; let mut lines = serde_json::Map::new();
        for d in 0..5 { let v = &p.var[d]; let l = &mut self.book[p.kind][d]; l.tries += 1; l.fills += v.filled as u32; l.n.push(v.normal as f32); l.c.push(v.cautious as f32);
            lines.insert(DNAMES[d].into(), serde_json::json!({"filled": v.filled, "reserve_ratio": v.ratio, "trades_in_front": v.front, "slots_behind": v.s_land.saturating_sub(p.slot), "landing": v.land.map(|l| serde_json::json!([l.0, if l.1 == u32::MAX { -1 } else { l.1 as i64 }])), "normal": (v.normal * 1e6).round() / 1e6, "cautious": (v.cautious * 1e6).round() / 1e6, "slots_held": v.held})); }
        self.rec("crew_settled", serde_json::json!({"label": "MODELLED", "decided": KINDS[p.kind], "slot": p.slot, "mint": b58(&p.mint), "score": p.score, "reserve": p.v_ref, "rows_then": p.rows_then, "size": SIZE, "limit": LIMIT, "sale_flight_ms": FLIGHT_NS / 1_000_000, "lines": lines}));
    }
    fn turn(&mut self, slot: u32) {
        let Some(mut c) = self.core.take() else { return }; let t0 = Instant::now(); let mb0 = c.bytes() >> 20;
        // (what the groups of this slot were is fixed first: their events are written as any other)
        c.turn(slot); let outs: Vec<crew::Out> = c.out.drain(..).collect(); self.core = Some(c); if let Some(l) = self.last_lat { for o in outs { if let crew::Out::Final(e) = o { self.on_final(&e, l, None); } } }
        self.blocks.forget(slot.saturating_sub(GAP)); self.blocks_c.forget(slot.saturating_sub(GAP)); { let c = self.core.as_ref().unwrap(); self.verdict.retain(|k, v| c.has_coin(*k) && !matches!(v, Vd::No("not judged"))); } self.n.turns += 1;
        let slept = self.save(slot, true); let mb = self.core.as_ref().map_or(0, |c| c.bytes() >> 20);
        self.rec("crew_file", serde_json::json!({"what": "turn", "ok": true, "slot": slot, "asleep_again": slept, "mb_before": mb0, "mb": mb, "ms": t0.elapsed().as_millis() as u64}));
        self.line(format!("  CREW: the day's turn at slot {slot} (the tables a tape starts anew); {} ms; {mb0} -> {mb} MB{}", t0.elapsed().as_millis(), if slept { "" } else { "; the idle records stay awake (no \"crew_save\")" }));
    }
    /// the arm's own save; `sleep`: behind the day's turn the idle records go back to sleep in it
    fn save(&mut self, slot: u32, sleep: bool) -> bool {
        let (Some(p), Some(c)) = (self.k.save.clone(), self.core.as_mut()) else { return false }; let t0 = Instant::now(); let f = format!("{p}.crws");
        let r = c.save(&f, slot, serde_json::json!({"own_save": true})).and_then(|h| sha_file(&f).map(|s| (h, s))).and_then(|(h, s)| { let j = serde_json::json!({"sha256": s, "slot": slot, "t": now_ns()}); std::fs::write(format!("{p}.json.tmp"), serde_json::to_vec(&j).unwrap()).and_then(|_| std::fs::rename(format!("{p}.json.tmp"), format!("{p}.json"))).map_err(|e| e.to_string()).map(|_| (h, s)) });
        match r { Ok((h, s)) => { self.n.saves += 1; let mut ok = false;
            if sleep { let dir = std::path::Path::new(&f).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")).to_path_buf(); match c.resleep(&f, &dir) { Ok(()) => ok = true, Err(e) => { self.rec("crew_file", serde_json::json!({"what": "asleep again", "ok": false, "err": e})); } } }
            self.rec("crew_file", serde_json::json!({"what": "saved", "ok": true, "path": f, "sha256": s, "slot": slot, "head": h, "ms": t0.elapsed().as_millis() as u64})); ok }
            Err(e) => { self.rec("crew_file", serde_json::json!({"what": "own save", "ok": false, "err": e})); self.line(format!("  CREW: its own save was NOT written ({e})")); false } }
    }
    /// the caller's clock: the papers go on when the feed is silent; a slot that has long begun closes the groups before it
    pub fn tick(&mut self, slot: u64) {
        if !self.virt && self.feed_now != 0 { self.feed_now = self.feed_now.max(now_ns()); }
        if let Some(mut c) = self.core.take() { let s = slot as u32; if !self.virt && s > c.cur + 2 && c.cur != 0 && s < c.cur + 100_000 { c.tick(s - 2); } let outs: Vec<crew::Out> = c.out.drain(..).collect(); self.core = Some(c); if let Some(mut l) = self.last_lat { if !outs.is_empty() { if !self.virt { l = Lat { t_rx: now_ns(), to_tap: 0.0, queue: 0.0, compute: 0.0 }; } for o in outs { if let crew::Out::Final(e) = o { self.on_final(&e, l, None); } } } } }
        if !self.lv.idle() && !self.virt { self.lv.clock(slot, &self.sh.lv); }
        if self.top_slot != 0 { self.after(self.top_slot); }
    }
    fn sum_json(&self) -> serde_json::Value {
        let p = |r: &Ring| { let x = r.pct(); serde_json::json!([x.0, x.1]) }; let hours = (self.feed_now.saturating_sub(self.t0)) as f64 / 3.6e12; let c = self.core.as_ref().map(|c| c.n).unwrap_or_default(); let n = &self.n;
        let mut money = serde_json::Map::new(); for k in 0..3 { let mut m = serde_json::Map::new(); for d in 0..5 { m.insert(DNAMES[d].into(), self.book[k][d].json()); } money.insert(KINDS[k].into(), m.into()); }
        serde_json::json!({"label": "MODELLED", "notes_only": true, "hours": (hours * 100.0).round() / 100.0, "slot": self.top_slot, "txs": n.txs, "trades": n.trades, "groups": n.events, "on_the_ground": n.ground, "signals_over_002": n.signals, "blocked": n.blocked, "block_starts": n.starts, "would_buys": n.would, "launch_refused": n.refused, "coin_not_whole": n.not_whole, "no_model": n.not_ready,
            "unfinished_group_over_003": {"groups": n.early, "of_them_over_003_when_whole": n.early_whole_ok, "of_them_no_signal_when_whole": n.early_never}, "papers_open": self.papers.len(), "papers_settled": n.settled,
            "money": money, "size": SIZE, "costs": {"round_trip": crew::TRIP_COST, "refused_try": crew::REFUSED_COST, "each_way": 0.0125},
            "us": {"to_tap": p(&self.us_tap), "queue": p(&self.us_queue), "compute": p(&self.us_compute), "ready": p(&self.us_ready), "closed": p(&self.us_closed), "a_tx": p(&self.us_tx), "what": "middle, 99 % over the last 4,096 scored groups: feed shows the group's last buy -> its score is ready; closed: -> the group is known to be whole"},
            "block_sizes_guessed": c.approx, "block_sizes_told": n.sizes_told, "records_crossing_a_slot": c.cross, "tips_not_told": n.tips_none, "late_trades": c.late, "twice": c.dup, "off_curve_trades": c.bad_rows, "holes": n.holes, "lost_at_the_queue": self.lost})
    }
    fn json(&self) -> serde_json::Value {
        let mut j = self.sum_json(); let c = self.core.as_ref();
        j["ready"] = self.ready().into(); j["why_not"] = self.why_not.clone().into(); j["model_slot"] = self.model_slot.into(); j["model_gap_h"] = gap_h(self.top_slot, self.model_slot).into(); j["state_from"] = self.state_from.clone().into(); j["turns"] = self.n.turns.into(); j["saves"] = self.n.saves.into();
        j["mb"] = (c.map_or(0, |c| c.bytes()) >> 20).into(); j["wallets"] = serde_json::json!([c.map_or(0, |c| c.wal.len()), c.map_or(0, |c| c.wal.w.len())]); j["prints"] = serde_json::json!([c.map_or(0, |c| c.prints.len()), c.map_or(0, |c| c.prints.awake.len())]); j["pairs"] = c.map_or(0, |c| c.pairs.len()).into(); j["coins"] = c.map_or(0, |c| c.coins()).into(); j["open_events"] = c.map_or(0, |c| c.open_events()).into();
        j["asleep_us"] = c.and_then(|c| c.wal.asleep.as_ref().map(|s| { let u = s.us(); serde_json::json!({"looks": u.0, "middle": u.1, "p99": u.2, "longest": u.3}) })).unwrap_or_default(); j
    }
    fn say(&self, j: &serde_json::Value) -> String {
        let m = &j["money"][KINDS[0]]; let d = |k: &str| format!("{k} {} fills {:+.3} / {:+.3}", m[k]["fills"], m[k]["normal"].as_f64().unwrap_or(0.0), m[k]["cautious"].as_f64().unwrap_or(0.0));
        format!("  CREW notes (nothing is sent; MODELLED): {} h | signals {} | block starts {} | would-buys {} | {} | {} | {} | {} | {} | decision us middle / 99 %: {} / {}", j["hours"], j["signals_over_002"], j["block_starts"], j["would_buys"], d("30ms"), d("46ms"), d("70ms"), d("110ms"), d("next_slot"), j["us"]["ready"][0], j["us"]["ready"][1])
    }
    pub fn finish(&mut self) -> serde_json::Value {
        let slot = self.top_slot; if self.core.is_some() && self.k.save.is_some() { self.save(slot, false); }
        let j = self.sum_json(); if self.n.txs > 0 { self.line(self.say(&j)); let mut e = j.clone(); e["end"] = true.into(); self.rec("crew_sum", e); } self.json()
    }
}
/// what its thread is told
pub struct CT { pub mint: Pk, pub user: Pk, pub buy: bool, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub fbp: u16 }
pub struct CTx { pub slot: u32, pub idx: u32, pub fee: u32, pub tip: u32, pub tip_none: bool, pub t_rx: u64, pub to_tap_us: f32, pub at: Instant, pub virt: bool, pub payer: Pk, pub sig: [u8; 64], pub tr: Vec<CT> }
pub enum CIn { Tx(CTx), Set(Box<KeysC>), Finish(crossbeam_channel::Sender<serde_json::Value>), Stop, /** stage 2: the fate of a pick (ps126) */ Lv(LvIn) }
#[derive(Default)]
pub struct ShC { pub tap_drop: AtomicU64, pub dead: AtomicBool, pub launch: super::ps115_launch::Ask, pub lv: lv::ShL }
/// ON ITS OWN THREAD: a panic in here ends this arm alone
fn core_thread(mut k: Box<KerC>, q: crossbeam_channel::Receiver<CIn>, clock: Arc<Shared>) {
    arbx::runtime::nice_this_thread(CORE_NICE); let (sh, out) = (k.sh.clone(), k.out.clone());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loop {
        let mut n = 0;
        loop {
            let m = if n == 0 { match q.recv_timeout(Duration::from_millis(2)) { Ok(m) => m, Err(crossbeam_channel::RecvTimeoutError::Timeout) => break, Err(_) => return } } else { match q.try_recv() { Ok(m) => m, Err(crossbeam_channel::TryRecvError::Disconnected) => return, Err(_) => break } };
            match m { CIn::Tx(x) => k.tx(&x), CIn::Set(x) => k.set(*x), CIn::Lv(x) => k.lv.told(x), CIn::Finish(r) => { let _ = r.send(k.finish()); return; } CIn::Stop => { let _ = k.finish(); return; } }
            n += 1; if n >= 64 { break; }
        }
        k.tick(clock.cur_slot());
    }));
    arbx::feeds::crew_tap_set(false, None);
    if let Err(e) = r {
        let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(); sh.dead.store(true, Ordering::Release);
        let _ = out.send(Out::Rec(serde_json::json!({"ev": "crew_file", "ok": false, "what": "arm died", "err": why, "t": now_ns()}))); let _ = out.send(Out::Line(format!("  CREW: its thread DIED ({why}): CREW's notes are off for this run (nothing else is touched)")));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Crew { pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>, pub used: bool, pub on: bool, pub k: KeysC, /// its queue: Some = it runs (on_exec's one branch)
    pub tap: Option<crossbeam_channel::Sender<CIn>>, h: Option<std::thread::JoinHandle<()>>, pub sh: Arc<ShC>, pub dead: bool, set_due: bool, pub us_tap: Ring, pub ctl_changes: u64, pub ctl_errors: u64, pub no_threads: bool, /// stage 2: the sending part's state (ps126)
    pub lv: lv::Lv,
    #[cfg(test)]
    pub parked: Option<(Box<KerC>, crossbeam_channel::Receiver<CIn>)> }
impl Default for Crew { fn default() -> Crew { Crew { ctl: None, used: false, on: false, k: KeysC::default(), tap: None, h: None, sh: Arc::new(ShC::default()), dead: false, set_due: false, us_tap: Ring::default(), ctl_changes: 0, ctl_errors: 0, no_threads: cfg!(test), lv: lv::Lv::default(),
    #[cfg(test)]
    parked: None } } }
impl PsLive {
    pub(super) fn crew_start(&mut self) { self.crew = Crew { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() }; self.crew_ctl_check(true); }
    pub(super) fn crew_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.crew.ctl.clone() else { return }; if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok(); if let Some(c) = self.crew.ctl.as_mut() { c.2 = Instant::now(); } if !force && mt == mt0 { return; } if let Some(c) = self.crew.ctl.as_mut() { c.1 = mt; }
        let (cur, cl) = (self.crew.k.clone(), self.crew.lv.k.clone()); let got = match std::fs::read(&path) { Ok(b) => ctl_parse2(&b, &cur, &cl), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse2(b"{}", &cur, &cl), Err(e) => Err(e.to_string()) }; self.crew_apply(got, &path);
    }
    fn crew_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) { r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); r["t"] = now_ns().into(); self.rec(r); self.line(l); }
    pub(super) fn crew_state(&self) -> serde_json::Value { let mut j = serde_json::json!({K_MODE: lv::word(self.crew.on, self.crew.lv.on)}); for (k, v) in self.crew.k.state() { j[k] = v; } for (k, v) in self.crew.lv.k.state() { j[k] = v; } j }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn crew_apply(&mut self, got: Result<CtlC, String>, path: &str) {
        let c = match got { Ok(c) => c, Err(e) => { if self.crew.used { self.crew.ctl_errors += 1; self.crew_out(false, serde_json::json!({"dip118": true, "key": "the file", "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip118: the control file is not taken ({e}): nothing changes")); } return } };
        if c.any && (c.on == Some(true) || !c.errs.is_empty()) { self.crew.used = true; } if !self.crew.used { return; }
        for (k, e) in c.errs { self.crew.ctl_errors += 1; self.crew_out(false, serde_json::json!({"dip118": true, "key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip118: \"{k}\" REFUSED ({e}): the old value stays")); }
        let was = self.crew_state(); let ch = self.crew.k != c.k; self.crew.k = c.k; self.crew.on = c.on.unwrap_or(self.crew.on);
        // (a mode word that was refused leaves the sending part's word as it was)
        let live = if c.on.is_some() { c.lk.live } else { self.crew.lv.k.live }; self.crew.lv.k = LKeys { live, ..c.lk };
        if !self.crew.on { self.crew_thread_stop(); } else if self.crew.tap.is_none() && !self.crew.dead { self.crew_thread_start(); } else if ch { self.crew.set_due = true; self.crew_set(); }
        // stage 2: is it live now? (one branch unless "live" is or was written in a run started for it)
        if self.crew.lv.k.live || self.crew.lv.asked || self.crew.lv.on { self.crew_lv_apply(path); } else { self.crew.lv.log = self.crew.on; }
        let now_s = self.crew_state(); if now_s == was { return; } self.crew.ctl_changes += 1; let (mut chg, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
        for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { chg[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
        // (a key of the sending part that went out of the file is back at its default: said as "-> null", like a key that comes is said as "null ->")
        for (key, v) in was.as_object().unwrap() { if now_s.get(key).is_none() { chg[key] = serde_json::Value::Null; old[key] = v.clone(); txt.push(format!("{key} {v} -> null")); } }
        let m = if self.crew.lv.on { self.crew_meaning() } else if self.crew.on { "CREW LOG: a model of its own; its signals and their paper money are noted (MODELLED), nothing is sent".to_string() } else { "CREW OFF: nothing".to_string() };
        self.crew_out(true, serde_json::json!({"dip118": chg, "was": {"dip118": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip118: {} ({path}) | {m}", txt.join(", ")));
    }
    /// the new keys to the thread; a full queue: again at the next tick
    fn crew_set(&mut self) { if !std::mem::take(&mut self.crew.set_due) { return; } if let Some(t) = self.crew.tap.as_ref() { self.crew.set_due = matches!(t.try_send(CIn::Set(Box::new(self.crew.k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); } }
    pub(super) fn crew_thread_start(&mut self) {
        let sh = Arc::new(ShC::default()); let ker = Box::new(KerC::new(self.crew.k.clone(), self.out.clone(), sh.clone())); self.crew.sh = sh; let (tx, rx) = crossbeam_channel::bounded::<CIn>(Q_TAP); arbx::feeds::crew_tap_set(true, None);
        // stage 2: its way into the main loop, only in a run started for it; a position that is open is told to the new thread
        self.crew_lv_thread(&tx);
        #[cfg(test)]
        if self.crew.no_threads { self.crew.tap = Some(tx); self.crew.parked = Some((ker, rx)); return; }
        let clock = self.sh.clone();
        match std::thread::Builder::new().name("crew-core".into()).spawn(move || core_thread(ker, rx, clock)) {
            Ok(h) => { self.crew.tap = Some(tx); self.crew.h = Some(h); }
            Err(e) => { arbx::feeds::crew_tap_set(false, None); self.rec(serde_json::json!({"ev": "crew_file", "ok": false, "what": "no thread", "err": e.to_string(), "t": now_ns()})); self.line(format!("  CREW: no thread ({e}): off")); }
        }
    }
    /// (never waits: the thread ends on the Stop, or when the queue's sender goes, and gives its memory back itself)
    pub(super) fn crew_thread_stop(&mut self) { if let Some(t) = self.crew.tap.take() { arbx::feeds::crew_tap_set(false, None); if !self.crew.no_threads { let _ = t.try_send(CIn::Stop); } } self.crew.h = None; }
    /// ONE EXECUTED TX to its thread: a copy over its own queue, never a wait; a full queue loses it for this arm alone
    /// `launch_of`: the main loop's knowledge of a coin's launch: the live gate's word on the coins its thread asked about is given here (nothing that sends reads the answer)
    pub(super) fn crew_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>) {
        if self.crew.tap.is_none() { return; }
        if self.crew.sh.launch.due() { let mut kept: Vec<Launch> = Vec::new(); let keep = lv::opened();
            self.crew.sh.launch.answer(|m| { let l = launch_of(m).or_else(|| self.launches.get(m).cloned()); let r = psrearm::launch_refusal(l.as_ref(), self.allow_holder); if keep && r.is_none() { kept.extend(l); } r });
            for l in kept { self.crew_lv_launch(&l.mint.clone(), &l, a.slot); } }
        let Some(t) = self.crew.tap.as_ref() else { return }; if !x.ok || x.trades.is_empty() { return; } let t0 = Instant::now();
        // (a feed time more than ten minutes off the clock: not a run but a replay of recorded slots; the engine's replay does not set the virtual clock)
        let tip = arbx::feeds::crew_tip_take(&a.tx.sig); let now = now_ns(); let virt = arbx::feeds::clock::virtual_time().is_some() || now.abs_diff(a.t_rx) > REPLAY_NS;
        let m = CTx { slot: a.slot as u32, idx: x.index.min(u32::MAX as u64) as u32, fee: x.fee.min(u32::MAX as u64) as u32, tip: tip.unwrap_or(0).min(u32::MAX as u64) as u32, tip_none: tip.is_none(), t_rx: a.t_rx, to_tap_us: if virt { 0.0 } else { now.saturating_sub(a.t_rx) as f32 / 1e3 }, at: t0, virt,
            payer: a.tx.keys.first().copied().unwrap_or_default(), sig: a.tx.sig, tr: x.trades.iter().filter(|e| e.vsol > 0).map(|e| CT { mint: e.mint, user: e.user, buy: e.buy, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, fbp: (e.fbps + e.cbps).min(65535) as u16 }).collect() };
        // (a replay is not real time: there, and only there, a full queue is waited for; a run never waits)
        let lost = if m.virt { t.send_timeout(CIn::Tx(m), Duration::from_secs(30)).is_err() } else { t.try_send(CIn::Tx(m)).is_err() };
        if lost { self.crew.sh.tap_drop.fetch_add(1, Ordering::Relaxed); } self.crew.us_tap.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    pub(super) fn crew_tick(&mut self) {
        self.crew_ctl_check(false); self.crew_set(); self.crew_lv_tick();
        if self.crew.tap.is_some() && !self.crew.dead && (self.crew.sh.dead.load(Ordering::Acquire) || self.crew.h.as_ref().is_some_and(|h| h.is_finished())) {
            self.crew.dead = true; self.crew_thread_stop(); self.rec(serde_json::json!({"ev": "crew_file", "ok": false, "what": "thread died", "t": now_ns()})); self.line("  CREW: its thread DIED: CREW's notes are off for this run (nothing else is touched)".into());
        }
    }
    pub(super) fn crew_fs(&self) -> Option<serde_json::Value> { self.crew.used.then(|| self.crew_state()) }
    /// run_end: the arm's numbers (waits up to 30 s: it writes its records and its save first); None: "crew_mode" never on
    pub(super) fn crew_finish(&mut self) -> Option<serde_json::Value> {
        if !self.crew.used { return None; } let (tx, rx) = crossbeam_channel::bounded(1);
        let mut j = match self.crew.tap.take() {
            #[cfg(test)]
            Some(_) if self.crew.no_threads => self.crew.parked.as_mut().map(|p| p.0.finish()).unwrap_or_else(|| serde_json::json!({})),
            Some(t) => { if t.send_timeout(CIn::Finish(tx), Duration::from_secs(2)).is_ok() { rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| serde_json::json!({"err": "no answer from its thread"})) } else { serde_json::json!({"err": "its queue is full"}) } }
            None => serde_json::json!({}),
        };
        arbx::feeds::crew_tap_set(false, None);
        let p = self.crew.us_tap.pct(); j["mode"] = self.crew_state()[K_MODE].clone(); j["dead"] = self.crew.dead.into(); j["ctl_changes"] = self.crew.ctl_changes.into(); j["ctl_errors"] = self.crew.ctl_errors.into(); j["tap_us"] = serde_json::json!([p.0, p.1]); j["tap_lost"] = self.crew.sh.tap_drop.load(Ordering::Relaxed).into(); j["keys"] = self.crew_state(); if self.crew.lv.run || self.crew.lv.asked { j["live"] = self.crew_lv_json(); } Some(j)
    }
}
#[cfg(test)]
#[path = "dip118_crew_tests.rs"]
pub mod dip118_crew_tests;
