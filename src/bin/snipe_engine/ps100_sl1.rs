// =====================================================================================================================
// dip100 SELLER ("sl1", 25 Dec 2026): buys right behind the sale of a named large holder. Two frozen models say, at the end of slot s-2, which
// holder of a young coin sells in slot s and what a buy behind him is worth; where BOTH arm the same coin and slot the tries of slot s would wait
// on chain (our guard) until his bag is down. This file scores and logs: it signs nothing and sends nothing. THE SENDING PART is ps101_sl1live.rs
// (dip102; dip103: what a "live" asks for stands at its top).
// The pure core (all of it runs in the tape tool too, src/bin/sl1_replay.rs): src/seller.rs (agent YOUNG's 143 inputs, wallets' records),
// src/seller_n89.rs (agent N89's 43 inputs, records, clock), src/seller_both.rs (the agreement, the paper), src/seller_paper.rs, src/seller_model.rs.
// Design and evidence: ~/sniper-handoff/dip100 (DESIGN.md, BUILD_SELLER.md).
//
// NOTHING OF IT RUNS ON THE ENGINE'S LOOP but a tap: at the very END of on_exec (after every decision and send of this tx) one try_send of the
// tx's creates and trades into a bounded queue; the tick reads the control file. The others' tries (inputs of the second model) come from the feed
// thread by their own bounded queue (arbx::feeds TRY TAP, on only while this arm is). Everything else is on the arm's OWN thread "sl1-core": a
// slow, dead or stuck thread only fills its queues (full: dropped, counted, and the arm forgets its coins: bags with a hole are worthless).
//
// THE CLOCK  slot t is closed when a trade of a later slot was seen sl1_grace_ms ago (a later try: sl1_grace2_ms), at the latest when the engine's
// slot clock is at t + 2; closing t scores landing slot t + 2. Decided when that slot has already begun = `late`: logged, never counted.
// FAIL CLOSED  nothing is scored without YOUNG's model and start file (both by their check sums, the file not older than sl1_max_age_h at the start);
// without N89's nothing agrees, so nothing counts. A coin whose create this run did not see is never scored. No real balance of the holder = no try.
//
// KEYS (the ledger control file; no "sl1" key = the engine without it, byte for byte): "sl1" off | log | live (from a running log only, and only with "sl1_size", "sl1_loss_cap" and "sl1_fee_cap" written: ps101_sl1live.rs) ·
// sl1_model /root/dip/sl1_young.sl1m · sl1_state /root/dip/sl1_young.sl1s · sl1_model2 /root/dip/sl1_n89.sl1m · sl1_state2 /root/dip/sl1_n89.sl1n
// (both models' sha256 are fixed in the code) · sl1_max_age_h 24 · sl1_save (a path prefix: the wallets' records are written there every
// sl1_save_min 30 minutes and at the end; absent = never) · sl1_rule both | young · sl1_thr 0.000189 · sl1_thr2 0.000156 (SOL a coin-slot) ·
// sl1_size 0.25 · sl1_limit 0.08 (price under the end of s-2) · sl1_b_share 0.501 (B = this part of his balance) · sl1_k 8 (tries a slot) ·
// sl1_try_fee 0.0000105 (SOL a failed try) · sl1_cost 0.0021 (SOL a round trip) · sl1_place 40 · sl1_max_open 2 · sl1_grace_ms 10 · sl1_grace2_ms 25 ·
// sl1_ours [more wallets of ours] · sl1_log_one true (false: no records for a coin-slot only one model arms)
// of the sending part (they do nothing at off and at log): sl1_start_ms 160 (the first try of slot s leaves this long after our clock entered s-1) ·
// sl1_gap_ms 0 (0: a slot / sl1_k) · sl1_quiet 2 · sl1_cap 25 · sl1_max_fills 60 · sl1_fee_cap 0.30 · sl1_loss_cap 0.50 (dip110: each of these three also "off" = no such cap) · sl1_cu_price 0 (0: the run's) ·
// sl1_ra_look skip | try (a coin-slot in which RA looks at the coin) · sl1_yield ra | own (sold at once when RA or BOTH waits for the coin) ·
// sl1_inflight wait | free (BOTH waits for a SELLER try that is still out, at most to the end of its slot, or does not)
// RECORDS: sl1_file (a file loaded / refused / written), sl1_arm (a coin-slot a model arms), sl1_would_fill (26 slots later: a buy there would have
// filled, by the study's rule and by the chain's), sl1_status + "SL1 status:" each minute; the field "sl1" on T2 / RA / BOTH arm records; run_end
// "dip100_seller"; the filter state part "dip100_seller".
// =====================================================================================================================
use super::ps55_mh1::{Kv, M3};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::feeds::TryTx;
use arbx::seller::{self as sl, Core, Named, T1};
use arbx::seller_both::{self as sb, Arm, Both, Would};
use arbx::seller_model::{Model, SHA256, SHA256_N89};
use arbx::{seller_n89 as sn, seller_paper as sp, seller_pre};
use super::ps101_sl1live::{MONEY, LKeys, Lv, LKEYS, LKEYS2};
use std::collections::BTreeMap;

pub const K_MODE: &str = "sl1";
pub const KEYS: [&str; 21] = ["sl1_model", "sl1_state", "sl1_model2", "sl1_state2", "sl1_max_age_h", "sl1_save", "sl1_save_min", "sl1_rule", "sl1_thr", "sl1_thr2", "sl1_size", "sl1_limit", "sl1_b_share", "sl1_k", "sl1_try_fee", "sl1_cost",
    "sl1_place", "sl1_max_open", "sl1_grace_ms", "sl1_grace2_ms", "sl1_ours"];
pub const KEY_ONE: &str = "sl1_log_one";
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: u64 = 60_000_000_000;
const FILES_EVERY: u64 = 30_000_000_000;
pub const Q_TAP: usize = 65_536;
/// a slot this far ahead of our clock is no slot
const AHEAD: u32 = 150;
/// this many slots without any curve trade: the stream had a hole (the longest quiet run in the 22 h of the 24 Dec tape: 9 slots)
const SILENT: u32 = 25;
/// hours a slot (0.216 s)
const SLOT_H: f64 = 0.216 / 3600.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    pub model: String, pub state: String, pub model2: String, pub state2: String, pub age_h: f64, pub save: Option<String>, pub save_min: u64, pub grace_ms: u64, pub grace2_ms: u64, pub ours: Vec<Pk>, pub log_one: bool,
    pub b: sb::Keys, /// dip102: the sending part's
    pub l: LKeys,
}
impl Default for Keys {
    fn default() -> Keys {
        Keys { model: "/root/dip/sl1_young.sl1m".into(), state: "/root/dip/sl1_young.sl1s".into(), model2: "/root/dip/sl1_n89.sl1m".into(), state2: "/root/dip/sl1_n89.sl1n".into(), age_h: 24.0, save: None, save_min: 30,
            grace_ms: 10, grace2_ms: 25, ours: Vec::new(), log_one: true, b: sb::Keys::default(), l: LKeys::default() }
    }
}
impl Keys {
    /// every key's value in force
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let b = &self.b;
        let mut v: Vec<(&'static str, serde_json::Value)> = vec![("sl1_model", self.model.clone().into()), ("sl1_state", self.state.clone().into()), ("sl1_model2", self.model2.clone().into()), ("sl1_state2", self.state2.clone().into()), ("sl1_max_age_h", self.age_h.into()), ("sl1_save", self.save.clone().into()),
            ("sl1_save_min", self.save_min.into()), ("sl1_rule", if b.both { "both" } else { "young" }.into()), ("sl1_thr", b.thr_y.into()), ("sl1_thr2", b.thr_n.into()), ("sl1_size", b.size.into()), ("sl1_limit", b.drop.into()), ("sl1_b_share", b.b_share.into()),
            ("sl1_k", b.tries.into()), ("sl1_try_fee", b.try_fee.into()), ("sl1_cost", b.cost.into()), ("sl1_place", b.place.into()), ("sl1_max_open", b.max_open.into()), ("sl1_grace_ms", self.grace_ms.into()), ("sl1_grace2_ms", self.grace2_ms.into()),
            ("sl1_ours", serde_json::json!(self.ours.iter().map(b58).collect::<Vec<_>>())), (KEY_ONE, self.log_one.into())];
        v.extend(self.l.state());
        v
    }
}
fn int(x: &serde_json::Value, lo: u64, hi: u64) -> Result<u64, String> { x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("an integer {lo}..{hi}")) }
fn flt(x: &serde_json::Value, lo: f64, hi: f64) -> Result<f64, String> { x.as_f64().filter(|v| *v >= lo && *v <= hi).ok_or_else(|| format!("a number {lo}..{hi}")) }
fn pk_b58(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v.as_slice()).ok()) }
fn txt(x: &serde_json::Value) -> Result<String, String> { x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).ok_or_else(|| "a text".into()) }
/// one key into `k` (Err: refused, `k` unchanged). `cap`: the run's per-buy cap (lamports)
fn set_key(k: &mut Keys, key: &str, x: &serde_json::Value, cap: u64) -> Result<(), String> {
    match key {
        "sl1_model" => k.model = txt(x)?,
        "sl1_state" => k.state = txt(x)?,
        "sl1_model2" => k.model2 = txt(x)?,
        "sl1_state2" => k.state2 = txt(x)?,
        "sl1_max_age_h" => k.age_h = flt(x, 0.1, 240.0)?,
        "sl1_save" => k.save = Some(txt(x)?),
        "sl1_save_min" => k.save_min = int(x, 1, 1_440)?,
        "sl1_rule" => k.b.both = match x.as_str() { Some("both") => true, Some("young") => false, _ => return Err("both | young".into()) },
        "sl1_thr" => k.b.thr_y = flt(x, 0.0, 1.0)?,
        "sl1_thr2" => k.b.thr_n = flt(x, 0.0, 1.0)?,
        "sl1_size" => k.b.size = flt(x, 0.001, cap as f64 / 1e9)?,
        "sl1_limit" => k.b.drop = flt(x, 0.01, 0.9)?,
        "sl1_b_share" => k.b.b_share = flt(x, 0.01, 0.99)?,
        "sl1_k" => k.b.tries = int(x, 1, 64)? as u32,
        "sl1_try_fee" => k.b.try_fee = flt(x, 0.000005, 0.01)?,
        "sl1_cost" => k.b.cost = flt(x, 0.0, 0.1)?,
        "sl1_place" => k.b.place = int(x, 0, 2_000)? as u32,
        "sl1_max_open" => k.b.max_open = int(x, 1, 20)? as usize,
        "sl1_grace_ms" => k.grace_ms = int(x, 0, 200)?,
        "sl1_grace2_ms" => k.grace2_ms = int(x, 0, 200)?,
        "sl1_ours" => {
            const W: &str = "a list of up to 32 base58 addresses";
            k.ours = x.as_array().filter(|a| a.len() <= 32).ok_or(W)?.iter().map(|s| s.as_str().and_then(|s| bs58::decode(s.trim()).into_vec().ok()).and_then(|v| <[u8; 32]>::try_from(v).ok()).ok_or_else(|| W.to_string())).collect::<Result<_, _>>()?
        }
        KEY_ONE => k.log_one = x.as_bool().ok_or("true | false")?,
        _ => return k.l.set(key, x),
    }
    Ok(())
}
#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub k: Keys, pub errs: Vec<(String, String)>, pub any: bool, /// dip103: MONEY's keys the file does not say (absent, null or refused)
    pub unset: Vec<&'static str> }
/// the control file's sl1 keys (pure): absent = the default, refused = the value in force (`cur`'s). Err: not a JSON object
pub fn ctl_parse(b: &[u8], cur: &Keys, cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) { None => Kv::Absent, Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("\"{K_MODE}\": {x} (off | log | live)"))); Kv::Bad } } };
    let mut k = Keys::default();
    if k.b.size * 1e9 > cap as f64 { k.b.size = cap as f64 / 1e9; }
    let was: BTreeMap<&str, serde_json::Value> = cur.state().into_iter().collect();
    for key in KEYS.into_iter().chain([KEY_ONE]).chain(LKEYS).chain(LKEYS2) {
        let Some(x) = o.get(key).filter(|x| !x.is_null()) else { continue };
        if let Err(w) = set_key(&mut k, key, x, cap) {
            errs.push((key.to_string(), format!("\"{key}\": {x} ({w})")));
            if let Some(v) = was.get(key).filter(|v| !v.is_null()) { let _ = set_key(&mut k, key, v, cap); }
        }
    }
    for key in o.keys() { if key.starts_with("sl1") && key != K_MODE && key != KEY_ONE && !KEYS.contains(&key.as_str()) && !LKEYS.contains(&key.as_str()) && !LKEYS2.contains(&key.as_str()) { errs.push((key.clone(), format!("\"{key}\": unknown sl1 key"))); } }
    let any = o.keys().any(|k| k.starts_with("sl1"));
    let unset = MONEY.into_iter().filter(|k| o.get(*k).is_none_or(|x| x.is_null()) || errs.iter().any(|e| e.0 == *k)).collect();
    Ok(Ctl { mode, k, errs, any, unset })
}

// ---------------------------------------------------------------------------------------------------------------- what goes to the arm's thread
/// a create: (coin, the account that signed it, a Mayhem coin)
pub type Cr = (Pk, Pk, bool);
/// one executed tx with pump events: its creates, its trades each with the trader's token account after it (None: not known)
#[derive(Clone, Debug)]
pub struct STx { pub slot: u32, pub idx: u32, pub fee: u32, pub cr: Vec<Cr>, pub tr: Vec<(T1, Option<(Pk, u64)>)> }
/// (dip111: SELLER2's feed comes over this thread: On / Off put SELLER onto / off a thread that runs already; ..2 are SELLER2's own: ps111_sl2.rs)
pub enum SIn { Tx(STx), Set(Box<Keys>), Finish(crossbeam_channel::Sender<serde_json::Value>), Stop, On(Box<Ker>), Off, On2(Box<super::ps111_sl2::Ker2>), Set2(Box<super::ps111_sl2::Keys2>), Off2, Finish2(crossbeam_channel::Sender<serde_json::Value>) }
/// a coin's newest scores, for the T2 / RA / BOTH arm records
#[derive(Clone, Debug, PartialEq)]
pub struct Sc { pub slot: u32, pub y: f64, pub n: f64, pub ya: bool, pub na: bool, pub hy: Option<Pk>, pub hn: Option<Pk>, pub bag: f64 }
/// dip102: a coin-slot both models arm, for the sending part (only while it asked for them: `Sh::want`)
#[derive(Clone, Debug, PartialEq)]
pub struct Pick { pub mint: Pk, pub slot: u64, pub holder: Pk, pub acct: Pk, pub bal: u64, /// the curve's SOL at the end of s-2 (lamports)
    pub v: f64, pub ev: (f64, f64), /// when slot s-1 began on our clock
    pub t_slot: u64 }
#[derive(Default)]
pub struct Sh { pub tap_drop: AtomicU64, pub tab: Mutex<FxHashMap<Pk, Vec<Sc>>>, /// the last slot closed
    pub closed: AtomicU64, /// dip102: the sending part wants the picks; they wait here for the main loop
    pub want: AtomicBool, pub picks: Mutex<Vec<Pick>>, pub n_picks: std::sync::atomic::AtomicUsize,
    /// dip103: the mode that really runs, whether a "live" is held or refused, why: the minute status says it (written at control changes only)
    pub state: Mutex<Said>, /// dip112: SWEEP listens (nothing is kept without it): the coin-slots both models armed, by landing slot; the newest slot whose names are all in it
    pub tell: AtomicBool, pub names: Mutex<VecDeque<(u32, Vec<u64>)>>, pub told: AtomicU64 }
impl Sh {
    /// dip112: the coins SELLER named for landing slot `s` (None: none)
    pub fn named(&self, s: u32) -> Option<Vec<u64>> { self.names.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == s).map(|x| x.1.clone()) }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said { pub live: bool, pub held: bool, pub why: Option<String> }

#[derive(Clone, Debug, Default)]
pub struct Cnt { pub tx: u64, pub trades: u64, pub creates: u64, pub tries: u64, pub tries_twice: u64, pub tries_other: u64, pub tries_many: u64, pub bad_slot: u64, pub forced: u64, pub holes: u64, pub early_tries: u64, pub saves: u64, pub save_errs: u64, pub closed: u64, pub closed_late: u64 }

fn r9(x: f64) -> f64 { (x * 1e9).round() / 1e9 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }

/// THE CORE THREAD's state (its tests drive it without a thread)
pub struct Ker {
    pub b: Option<Both>, pub k: Keys, user: Pk, out: crossbeam_channel::Sender<Out>, pub sh: Arc<Sh>, files_at: u64, errs: BTreeMap<&'static str, String>, state_slot: (u32, u32), y_sum: Option<(usize, usize)>, n_sum: Option<(usize, usize)>,
    /// the newest slot a trade / a try has shown, when each slot was first shown
    seen: u32, t_seen: BTreeMap<u32, u64>, t_seen2: BTreeMap<u32, u64>, closed: u32, pub clock: u32, drops: u64, /// when our clock came to its slot
    t_clock: u64,
    /// coins whose create this run saw (first 8 bytes), the txs already counted per slot
    born: FxHashMap<u64, u32>, txs: Vec<(u32, FxHashSet<u32>)>, ours: FxHashSet<u64>,
    pub n: Cnt, us_tx: Ring, us_try: Ring, us_slot: Ring, us_max: f32, lag: Ring, last_status: u64, last_save: u64, arms: Vec<Arm>, done: Vec<Would>,
    /// dip111: SELLER2 runs beside: the coin-slots both models armed, by landing slot, for its ranking (None: it does not)
    own2: Option<std::collections::VecDeque<(u32, Vec<arbx::seller::two::book::OwnPick>)>>,
}
impl Ker {
    pub fn new(k: Keys, user: Pk, out: crossbeam_channel::Sender<Out>, sh: Arc<Sh>) -> Ker {
        let mut s = Ker { b: None, k, user, out, sh, files_at: 0, errs: BTreeMap::new(), state_slot: (0, 0), y_sum: None, n_sum: None, seen: 0, t_seen: BTreeMap::new(), t_seen2: BTreeMap::new(), closed: 0, clock: 0, drops: 0, t_clock: 0, born: FxHashMap::default(),
            txs: vec![(0, FxHashSet::default()); 64], ours: FxHashSet::default(), n: Cnt::default(), us_tx: Ring::default(), us_try: Ring::default(), us_slot: Ring::default(), us_max: 0.0, lag: Ring::default(), last_status: 0, last_save: 0,
            arms: Vec::new(), done: Vec::new(), own2: None };
        s.ours = s.own().iter().map(sl::id8).collect();
        s
    }
    fn own(&self) -> Vec<Pk> { arbx::seller_tape::OWN.iter().map(|w| arbx::tx::pk(w)).chain([self.user]).chain(self.k.ours.iter().copied()).collect() }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    pub fn set(&mut self, k: Keys) {
        if (&k.model, &k.state, &k.model2, &k.state2) != (&self.k.model, &self.k.state, &self.k.model2, &self.k.state2) { self.files_at = 0; }
        if let Some(b) = self.b.as_mut() { b.k = k.b; }
        if k.ours != self.k.ours { self.line("  SL1: sl1_ours changed: it counts from the next start of the arm".into()); }
        self.k = k;
    }
    /// THE FOUR FILES (this thread: never the main loop); what is loaded stays, what failed is tried again
    pub fn files(&mut self, now: u64) {
        // (the first look waits for the chain's slot: without it a file's age is not known. No false alarm at every start)
        if self.at() == 0 || (self.files_at != 0 && now < self.files_at + FILES_EVERY) { return; }
        self.files_at = now.max(1);
        let t0 = Instant::now();
        let say = |s: &mut Ker, what: &'static str, path: &str, e: String| {
            if s.errs.get(what) == Some(&e) { return; }
            s.rec(serde_json::json!({"ev": "sl1_file", "what": what, "ok": false, "path": path, "err": e}), now);
            s.line(format!("  SL1 {what} NOT loaded ({e}): {}", if what.ends_with('2') { "nothing agrees until it is there" } else { "nothing is scored until it is there" }));
            s.errs.insert(what, e);
        };
        let own = self.own();
        let k = self.k.clone();
        if self.b.is_none() {
            let m = match Model::load(&k.model, Some(SHA256), &sl::input_names()) { Ok(m) => m, Err(e) => { say(self, "model", &k.model, e); return } };
            let (w, h) = match seller_pre::load(&k.state, 1 << 20) { Ok(x) => x, Err(e) => { say(self, "state", &k.state, e.to_string()); return } };
            if let Some(e) = self.age_err(h.slot) { say(self, "state", &k.state, e); return; }
            let (n, by) = (w.len(), w.bytes());
            let mut b = Both::new(Core::new(Some(m), w, &own, true), None, k.b);
            b.real = Some(Default::default());
            self.b = Some(b); self.state_slot.0 = h.slot; self.y_sum = Some((n, by)); self.errs.remove("model"); self.errs.remove("state");
            self.rec(serde_json::json!({"ev": "sl1_file", "what": "young", "ok": true, "model": k.model, "state": k.state, "wallets": n, "bytes": by, "state_slot": h.slot, "gap_h": self.gap_h(h.slot), "ms": r4(t0.elapsed().as_secs_f64() * 1e3)}), now);
            self.line(format!("  SL1 YOUNG loaded: {n} wallets ({} MB) up to slot {}{} in {:.0} ms", by >> 20, h.slot, self.gap_h(h.slot).map_or(String::new(), |g| format!(" ({g:.1} h ago)")), t0.elapsed().as_secs_f64() * 1e3));
        }
        if self.b.as_ref().is_some_and(|b| b.n.is_none()) {
            let t0 = Instant::now();
            let m = match Model::load(&k.model2, Some(SHA256_N89), &sn::input_names()) { Ok(m) => m, Err(e) => { say(self, "model2", &k.model2, e); return } };
            let (w, h) = match sn::load(&k.state2) { Ok(x) => x, Err(e) => { say(self, "state2", &k.state2, e); return } };
            if let Some(e) = self.age_err(h.slot) { say(self, "state2", &k.state2, e); return; }
            let (n, by) = (w.len(), w.bytes());
            self.b.as_mut().unwrap().n = Some(sn::N89::new(Some(m), w, &own));
            self.state_slot.1 = h.slot; self.n_sum = Some((n, by)); self.errs.remove("model2"); self.errs.remove("state2");
            self.rec(serde_json::json!({"ev": "sl1_file", "what": "n89", "ok": true, "model": k.model2, "state": k.state2, "wallets": n, "bytes": by, "state_slot": h.slot, "gap_h": self.gap_h(h.slot), "ms": r4(t0.elapsed().as_secs_f64() * 1e3)}), now);
            self.line(format!("  SL1 N89 loaded: {n} wallets ({} MB) up to slot {} in {:.0} ms", by >> 20, h.slot, t0.elapsed().as_secs_f64() * 1e3));
        }
    }
    fn at(&self) -> u32 { self.clock.max(self.seen) }
    fn gap_h(&self, slot: u32) -> Option<f64> { (self.at() > 0).then(|| r4(self.at().saturating_sub(slot) as f64 * SLOT_H)) }
    fn age_err(&self, slot: u32) -> Option<String> {
        let g = self.gap_h(slot).ok_or("the chain's slot is not known yet".to_string());
        match g { Err(e) => Some(e), Ok(_) if slot > self.at() => Some(format!("its last slot {slot} is ahead of the chain's {}", self.at())), Ok(g) if g > self.k.age_h => Some(format!("{g:.1} h old (sl1_max_age_h {})", self.k.age_h)), _ => None }
    }
    /// something is missing in what this thread saw: the coins and what is open are forgotten, the wallets' records stay
    fn hole(&mut self, why: &'static str, now: u64) {
        self.n.holes += 1;
        if let Some(b) = self.b.as_mut() { b.forget(); }
        self.rec(serde_json::json!({"ev": "sl1_file", "what": "hole", "ok": false, "why": why, "slot": self.seen}), now);
    }

    // ---- dip111: what SELLER2 is told of a SELLER
    pub fn closed(&self) -> u32 { self.closed }
    pub fn give(&mut self, on: bool) { if on != self.own2.is_some() { self.own2 = on.then(Default::default); } }
    pub fn own_of(&self, slot: u32, out: &mut Vec<arbx::seller::two::book::OwnPick>) { if let Some(v) = self.own2.as_ref().and_then(|q| q.iter().find(|x| x.0 == slot)) { out.extend(v.1.iter().cloned()); } }
    #[cfg(test)]
    pub fn own_put(&mut self, slot: u32, v: Vec<arbx::seller::two::book::OwnPick>) { self.own2.as_mut().unwrap().push_back((slot, v)); }
    fn own_keep(&mut self, t: u32) {
        let Some(q) = self.own2.as_mut() else { return };
        let v: Vec<_> = self.arms.iter().filter(|a| a.agree()).filter_map(|a| a.y.as_ref()).map(|y| arbx::seller::two::book::OwnPick { mint: y.mint, holder: y.holder, holder_pk: y.holder_pk, bag: y.bag as f64, v: y.v as f64, age: y.age, xd: y.xd as f64, broken: y.broken }).collect();
        if !v.is_empty() { q.push_back((t + 2, v)); }
        while q.front().is_some_and(|x| x.0 + 8 < t) { q.pop_front(); }
    }

    /// dip112: the names of landing slot t + 2 for SWEEP (kept as long as its paper of a slot may take)
    fn tell(&mut self, t: u32) {
        let v: Vec<u64> = self.arms.iter().filter(|a| a.agree()).map(|a| sl::id8(&a.mint)).collect();
        if !v.is_empty() { let mut g = self.sh.names.lock().unwrap_or_else(|e| e.into_inner()); g.push_back((t + 2, v)); while g.front().is_some_and(|x| x.0 + 80 < t) { g.pop_front(); } }
        self.sh.told.store(t as u64, Ordering::Release);
    }

    /// one executed tx of the main loop's tap
    pub fn tx(&mut self, x: STx, now: u64) { self.tx_ref(&x, now) }
    pub fn tx_ref(&mut self, x: &STx, now: u64) {
        let t0 = Instant::now();
        self.n.tx += 1;
        if self.clock > 0 && x.slot > self.clock + AHEAD { self.n.bad_slot += 1; return; }
        let d = self.sh.tap_drop.load(Ordering::Relaxed);
        if d != self.drops { self.drops = d; self.hole("txs dropped at a full queue", now); }
        if self.seen != 0 && x.slot > self.seen + SILENT { self.hole("no trade for a while", now); }
        if x.slot > self.seen { self.seen = x.slot; self.t_seen.insert(x.slot, now); if self.closed == 0 { self.closed = x.slot - 1; } }
        for (m, u, mh) in &x.cr {
            self.n.creates += 1;
            self.born.insert(sl::id8(m), x.slot);
            if let Some(b) = self.b.as_mut() { b.create(m, x.slot, u, *mh); }
        }
        if let Some(b) = self.b.as_mut() {
            for (t, r) in &x.tr { b.real_note(x.slot, &t.mint, &t.user, *r); }
            let n = &mut self.n.trades;
            sl::rows_of(x.slot, x.idx, x.fee, x.tr.iter().map(|t| t.0), &mut |r| { *n += 1; b.trade(&r); });
        }
        self.us_tx.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// one try of anybody, from the feed thread's tap (several streams carry the same one)
    pub fn try_(&mut self, x: TryTx, now: u64) { self.try_ref(&x, now) }
    pub fn try_ref(&mut self, x: &TryTx, now: u64) {
        let t0 = Instant::now();
        let s = x.slot as u32;
        if self.clock > 0 && s > self.clock + AHEAD { self.n.bad_slot += 1; return; }
        if self.t_seen2.last_key_value().is_none_or(|l| s > *l.0) { self.t_seen2.insert(s, now); while self.t_seen2.len() > 64 { self.t_seen2.pop_first(); } }
        let k = s as usize % self.txs.len();
        if self.txs[k].0 != s { if self.txs[k].0 > s { return; } self.txs[k].0 = s; self.txs[k].1.clear(); }
        if !self.txs[k].1.insert(x.idx as u32) { self.n.tries_twice += 1; return; }
        let mut c = [0u64; 2];
        let mut n = 0;
        for m in &x.keys { if self.born.contains_key(m) && !c[..n.min(2)].contains(m) { if n < 2 { c[n] = *m; } n += 1; } }
        match n {
            0 => self.n.tries_other += 1,
            // (the tape's rule: a tx that names more than 2 coins counts nowhere)
            1 | 2 => { self.n.tries += 1; if let Some(b) = self.b.as_mut().filter(|_| !self.ours.contains(&x.payer)) { for m in &c[..n] { b.try_(s, *m, x.payer); } } }
            _ => self.n.tries_many += 1,
        }
        self.us_try.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }

    /// the clock: every slot that is over is scored
    pub fn tick(&mut self, now: u64, clock: u64) {
        let c = clock.min(u32::MAX as u64) as u32;
        if c > self.clock { self.clock = c; self.t_clock = now; }
        self.files(now);
        if self.closed != 0 {
            loop {
                let t = self.closed + 1;
                let first = |m: &BTreeMap<u32, u64>, g: u64| m.range(t + 1..).next().is_some_and(|x| now >= *x.1 + g * 1_000_000);
                let a = first(&self.t_seen, self.k.grace_ms) || first(&self.t_seen2, self.k.grace2_ms);
                if !a { if self.clock >= t + 2 { self.n.forced += 1; } else { break; } }
                self.close(t, now);
            }
        }
        if now > self.last_status + STATUS_EVERY { if self.last_status != 0 { self.status(now); } self.last_status = now; }
        if self.last_save == 0 { self.last_save = now; }
        if self.k.save.is_some() && now > self.last_save + self.k.save_min * 60_000_000_000 { self.save(now); }
    }
    fn close(&mut self, t: u32, now: u64) {
        self.closed = t; self.n.closed += 1;
        self.sh.closed.store(t as u64, Ordering::Relaxed);
        if let Some(x) = self.t_seen.range(t + 1..).next().into_iter().chain(self.t_seen2.range(t + 1..).next()).map(|x| *x.1).min() { self.lag.add(now.saturating_sub(x) as f32 / 1e6); }
        while self.t_seen.first_key_value().is_some_and(|x| *x.0 <= t) { self.t_seen.pop_first(); }
        while self.t_seen2.first_key_value().is_some_and(|x| *x.0 <= t) { self.t_seen2.pop_first(); }
        if self.clock >= t + 2 { self.n.closed_late += 1; }
        // (without its records it names nothing: that is told too, dip112)
        let Some(b) = self.b.as_mut() else { if self.sh.tell.load(Ordering::Acquire) { self.sh.told.store(t as u64, Ordering::Release); } return };
        let t0 = Instant::now();
        b.close(t, self.clock, &mut self.arms, &mut self.done);
        if self.sh.want.load(Ordering::Acquire) { self.picks(t, now); }
        self.own_keep(t);
        if self.sh.tell.load(Ordering::Acquire) { self.tell(t); }
        // the newest scores for the main loop's records: it only ever try_locks
        {
            let mut g = self.sh.tab.lock().unwrap_or_else(|e| e.into_inner());
            for a in &self.arms {
                let v = g.entry(a.mint).or_default();
                if v.len() >= 4 { v.remove(0); }
                v.push(Sc { slot: a.slot, y: a.y_ev(), n: a.n_ev(), ya: a.ya, na: a.na, hy: a.y.as_ref().map(|x| x.holder_pk), hn: a.n.as_ref().map(|x| x.holder_pk), bag: a.y.as_ref().map_or(0.0, |x| x.bag) });
            }
            if t % 32 == 0 { g.retain(|_, v| v.last().is_some_and(|x| x.slot + 30 > t)); }
        }
        if t % 8192 == 0 { self.born.retain(|_, s| *s + 1_200_000 > t); }
        let us = t0.elapsed().as_nanos() as f32 / 1e3;
        self.us_slot.add(us); self.us_max = self.us_max.max(us);
        let (arms, done) = (std::mem::take(&mut self.arms), std::mem::take(&mut self.done));
        for a in arms.iter().filter(|a| a.agree() || (self.k.log_one && (a.ya || a.na))) { let j = self.arm_json(a); self.rec(j, now); }
        for w in done.iter().filter(|w| (w.arm.agree() || self.k.log_one) && (w.chain.f > 0.0 || w.study.f > 0.0)) { let j = self.would_json(w); self.rec(j, now); }
        self.arms = arms; self.done = done;
    }
    /// dip102: the coin-slots of landing slot t + 2 to the main loop (both models, in time, his balance known, the coin's stream whole)
    fn picks(&mut self, t: u32, now: u64) {
        // slot t + 1 began when our clock came to it, or when its first tx was seen if that was earlier
        let c = if self.clock == t + 1 { self.t_clock } else { now };
        let t_slot = self.t_seen.get(&(t + 1)).map_or(c, |x| c.min(*x));
        let v: Vec<Pick> = self.arms.iter().filter(|a| a.agree() && !a.late).filter_map(|a| {
            let (y, r) = (a.y.as_ref().filter(|y| !y.broken)?, a.real.filter(|r| r.1 > 0)?);
            Some(Pick { mint: a.mint, slot: a.slot as u64, holder: y.holder_pk, acct: r.0, bal: r.1, v: y.v as f64, ev: (a.y_ev(), a.n_ev()), t_slot })
        }).collect();
        if v.is_empty() { return; }
        let mut g = self.sh.picks.lock().unwrap_or_else(|e| e.into_inner());
        // (a main loop that stands still: what is older than this slot is of no use any more)
        g.retain(|p| p.slot + 1 > t as u64);
        g.extend(v);
        self.sh.n_picks.store(g.len(), Ordering::Release);
    }
    fn arm_json(&self, a: &Arm) -> serde_json::Value {
        let m = |x: &Option<Named>| x.as_ref().map(|x| serde_json::json!({"holder": b58(&x.holder_pk), "ev": r9(x.pv.p * x.pv.v), "p": r4(x.pv.p), "v": r9(x.pv.v), "bag": x.bag, "drop": r4(x.xd)}));
        let v = a.y.as_ref().map(|y| y.v);
        serde_json::json!({"ev": "sl1_arm", "slot": a.slot, "mint": b58(&a.mint), "agree": a.agree(), "same": a.same(), "young": a.ya, "n89": a.na, "y": m(&a.y), "n": m(&a.n), "late": a.late, "clock": self.clock,
            "acct": a.real.map(|r| b58(&r.0)), "real": a.real.map(|r| r.1), "b": a.real.map(|r| (r.1 as f64 * self.k.b.b_share).floor()), "vsol": v, "lim_vsol": v.map(|v| (v * (1.0 - self.k.b.drop).sqrt()).floor()), "size": self.k.b.size,
            "age": a.y.as_ref().or(a.n.as_ref()).map(|y| y.age), "broken": a.y.as_ref().is_some_and(|y| y.broken)})
    }
    fn would_json(&self, w: &Would) -> serde_json::Value {
        let q = |p: &sp::Paper| serde_json::json!({"f": r4(p.f), "plain": r9(p.pnl), "cautious": r9(p.cautious), "sold": r4(p.sold), "sold1": r4(p.sold1), "drop": r4(p.drop_end), "trig": p.trig.map(|t| (t.0, t.1, r4(t.2))),
            "at": p.at.map(|f| { let mut j = serde_json::json!({"vsol": f.v_in, "plain": r9(f.pnl), "cautious": r9(f.cautious), "exit": f.exit}); if f.stuck { j["stuck"] = true.into(); } j })});
        let m = &self.b.as_ref().unwrap().money;
        serde_json::json!({"ev": "sl1_would_fill", "slot": w.arm.slot, "mint": b58(&w.arm.mint), "holder": w.arm.y.as_ref().map(|y| b58(&y.holder_pk)), "agree": w.arm.agree(), "same": w.arm.same(), "early": w.chain.early, "size": w.size, "b": w.b_max,
            "study": q(&w.study), "chain": q(&w.chain), "counted": w.out.is_none(), "why_not": w.out, "fee": r9(w.fee), "plain": r9(w.plain), "cautious": r9(w.cautious), "net": {"plain": r4(m.plain - m.fees), "cautious": r4(m.cautious - m.fees), "fills": m.fills}})
    }
    /// the wallets' records to files (this thread stands still for it: ~0.15 s)
    pub fn save(&mut self, now: u64) {
        self.last_save = now;
        let (Some(p), Some(b)) = (self.k.save.clone(), self.b.as_ref()) else { return };
        let t0 = Instant::now();
        let (t, more) = (self.closed, serde_json::json!({"by": "engine"}));
        let a = seller_pre::save(&format!("{p}.sl1s"), &b.y.w, t, now / 1_000_000_000, more.clone()).map_err(|e| e.to_string());
        let c = match b.n.as_ref() { Some(n) => n.save(&format!("{p}.sl1n"), t, now / 1_000_000_000, more).map_err(|e| e.to_string()), None => Ok((0, 0)) };
        let ok = a.is_ok() && c.is_ok();
        self.n.saves += 1; self.n.save_errs += !ok as u64;
        self.rec(serde_json::json!({"ev": "sl1_file", "what": "saved", "ok": ok, "path": p, "slot": t, "young": a.as_ref().ok().map(|x| [x.0, x.1]), "n89": c.as_ref().ok().map(|x| [x.0, x.1]), "err": a.err().or(c.err()), "ms": r4(t0.elapsed().as_secs_f64() * 1e3)}), now);
    }
    pub fn json(&self) -> serde_json::Value {
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) };
        let (n, o) = (&self.n, Ordering::Relaxed);
        let l = |a: &AtomicU64| a.load(o);
        let mut j = serde_json::json!({"slot": self.closed, "clock": self.clock, "seen": self.seen, "err": self.errs, "tx": n.tx, "trades": n.trades, "creates": n.creates, "closed": n.closed, "closed_late": n.closed_late, "forced": n.forced, "holes": n.holes, "bad_slot": n.bad_slot,
            "tap_drop": l(&self.sh.tap_drop), "tries": {"counted": n.tries, "twice": n.tries_twice, "other": n.tries_other, "many": n.tries_many, "feed_seen": l(&arbx::feeds::TRY_TAP_SEEN), "feed_sent": l(&arbx::feeds::TRY_TAP_SENT), "feed_dropped": l(&arbx::feeds::TRY_TAP_DROPPED), "feed_nologs": l(&arbx::feeds::TRY_TAP_NOLOGS)},
            "us": {"tx": pc(&self.us_tx), "try": pc(&self.us_try), "slot": pc(&self.us_slot), "slot_max": self.us_max}, "ms_after_slot": pc(&self.lag), "saves": n.saves, "save_errs": n.save_errs});
        if let Some(b) = &self.b {
            let (c, m) = (&b.cnt, &b.money);
            j["young"] = serde_json::json!({"wallets": b.y.w.len(), "mb": b.y.w.bytes() >> 20, "state_slot": self.state_slot.0, "coins": b.y.live_coins(), "in_memory": b.y.mem_coins(), "unborn": b.y.n.unborn, "mayhem": b.y.n.mayhem, "off_curve": b.y.n.nonstd, "late_trades": b.y.n.late, "stale": b.y.n.stale, "breaks": b.y.n.breaks, "gaps": b.y.n.gaps});
            if let Some(x) = &b.n { j["n89"] = serde_json::json!({"wallets": x.w.len(), "mb": x.w.bytes() >> 20, "state_slot": self.state_slot.1, "coins": x.mem_coins(), "open": x.open(), "tries": x.n.tries, "stale": x.n.stale, "breaks": x.n.breaks, "gaps": x.n.gaps}); }
            j["arms"] = serde_json::json!({"coin_slots": c.coin_slots, "young": c.y, "n89": c.n, "agree": c.agree, "same": c.same, "broken": c.broken, "late": c.late, "no_balance": c.no_balance, "no_balance_both": c.no_balance_both, "bal_diff": c.bal_diff, "balances": b.real.as_ref().map(|r| r.len())});
            j["paper"] = serde_json::json!({"slots": m.slots, "fills": m.fills, "early": m.early, "wins": m.wins, "fees": r9(m.fees), "plain": r9(m.plain), "cautious": r9(m.cautious), "net": r9(m.plain - m.fees), "net_cautious": r9(m.cautious - m.fees), "lost": m.lost, "waiting": b.waiting(),
                "study": {"fills": m.study_fills, "plain": r9(m.study_plain), "cautious": r9(m.study_cautious)}});
        }
        j
    }
    fn status(&mut self, now: u64) {
        let mut j = self.json();
        let z = self.sh.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        j["ev"] = "sl1_status".into(); j["mode"] = if z.live { "live" } else { "log" }.into();
        // (a plain "log" says neither)
        if z.held { j["held"] = true.into(); j["why"] = z.why.clone().into(); }
        let (a, m) = self.b.as_ref().map(|b| (b.cnt.clone(), b.money.clone())).unwrap_or_default();
        self.line(format!("SL1 status: {} | {} | slot {} | armed YOUNG {} N89 {} both {} (same holder {}) | paper {} slots {} fills ({} early) net {:+.3} / {:+.3} ◎ | dropped {} holes {} late {} | slot {:.0} / {:.0} us, {:.0} ms after its end",
            if z.live { "LIVE" } else if z.held { "LOG (live HELD)" } else { "LOG" }, if self.b.is_none() { "NO RECORDS LOADED" } else if self.b.as_ref().is_some_and(|b| b.n.is_none()) { "N89 NOT LOADED" } else { "both models" }, self.closed, a.y, a.n, a.agree, a.same, m.slots, m.fills, m.early, m.plain - m.fees, m.cautious - m.fees,
            self.sh.tap_drop.load(Ordering::Relaxed) + arbx::feeds::TRY_TAP_DROPPED.load(Ordering::Relaxed), self.n.holes, a.late, self.us_slot.pct().0, self.us_slot.pct().1, self.lag.pct().0));
        self.rec(j, now);
    }
    pub fn finish(&mut self) -> serde_json::Value { if self.k.save.is_some() { self.save(now_ns()); } self.json() }
}

/// THE CORE THREAD (dip111: ps111_sl2.rs `pair_thread`: it hands the feed on to SELLER2's thread)
/// dip103: its priority is this much below the main loop's. The main loop wakes it at every tx; with no core free and the same priority it took the main loop's own core for
/// its scoring (1 to 3 ms)
pub const CORE_NICE: i32 = 10;
// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Sl1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, pub mode: M3, pub k: Keys, /// dip102: the sending part
    pub lv: Lv,
    /// the arm's queue: Some = it runs (on_exec's one branch)
    pub tap: Option<crossbeam_channel::Sender<SIn>>, pub sh: Arc<Sh>, pub dead: bool, set_due: bool, pub ctl_changes: u64, pub ctl_errors: u64, us_tap: Ring, pub rec_busy: u64,
    pub no_threads: bool,
    #[cfg(test)]
    pub parked: Option<(Ker, crossbeam_channel::Receiver<SIn>)>,
}
impl Default for Sl1 {
    fn default() -> Sl1 { Sl1 { ctl: None, used: false, mode: M3::Off, k: Keys::default(), lv: Lv::default(), tap: None, sh: Arc::new(Sh::default()), dead: false, set_due: false, ctl_changes: 0, ctl_errors: 0, us_tap: Ring::default(), rec_busy: 0, no_threads: cfg!(test),
        #[cfg(test)]
        parked: None } }
}

impl PsLive {
    pub(super) fn sl1_start(&mut self) {
        self.sl1 = Sl1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.sl1_ctl_check(true);
    }
    fn sl1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.sl1.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.sl1.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.sl1.ctl.as_mut() { c.1 = mt; }
        let (cur, cap) = (self.sl1.k.clone(), self.cfg.size_cap);
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, &cur, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", &cur, cap), Err(e) => Err(e.to_string()) };
        self.sl1_apply(got, &path);
    }
    fn sl1_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip100").is_none() { r["dip100"] = true.into(); } r["t"] = now_ns().into();
        self.rec(r);
        self.line(l);
    }
    fn sl1_state(&self) -> serde_json::Value {
        let mut j = serde_json::json!({K_MODE: self.sl1.mode.s()});
        for (k, v) in self.sl1.k.state() { j[k] = v; }
        j
    }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn sl1_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.sl1.used = true; }
        if !self.sl1.used { return; }
        for (k, e) in c.errs.clone() {
            self.sl1.ctl_errors += 1;
            self.sl1_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip100: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.sl1_state();
        let ch = self.sl1.k != c.k;
        self.sl1.k = c.k;
        // dip102: "live" is the sending part's word
        self.sl1.lv.unset = c.unset;
        let (want, no) = self.sl1_lv_want(match c.mode { Kv::Absent => Some(M3::Off), Kv::Val(m) => Some(m), Kv::Bad => None });
        // said once for as long as the file says "live" and the reason is the same, never silently ignored
        if let Some(e) = no { self.sl1_out(false, serde_json::json!({"key": K_MODE, "err": e, "kept": "log", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip100: \"{K_MODE}\" \"live\" REFUSED ({e}): log")); }
        self.sl1.mode = want;
        if want == M3::Off { self.sl1_thread_stop(); } else if self.sl1.tap.is_none() { self.sl1_thread_start(); } else if ch { self.sl1.set_due = true; self.sl1_set(); }
        // dip102: one branch until it is live once
        if self.sl1.lv.run || want == M3::Live { self.sl1_lv_sync(); }
        self.sl1_lv_say();
        let mut now_s = self.sl1_state();
        if now_s != was {
            // (dip108: a new key that went back to its default is named once more)
            for (k, v) in self.sl1.k.l.state2() { if now_s.get(k).is_none() && was.get(k).is_some() { now_s[k] = v; } }
            self.sl1.ctl_changes += 1;
            let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
            for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
            let b = self.sl1.k.b;
            let m = match self.sl1.mode { M3::Off => "SELLER OFF: nothing".to_string(), M3::Live => self.sl1_lv_meaning(), _ => format!("SELLER LOG: scores the largest holders of young coins for slot s at the end of s-2, counts coin-slots {}; would buy {} SOL behind his sale (his balance <= {:.1}%, price {:.0}% lower), {} tries a slot | paper only, nothing is sent",
                if b.both { "both models arm" } else { "YOUNG's model arms" }, b.size, b.b_share * 100.0, b.drop * 100.0, b.tries) };
            self.sl1_out(true, serde_json::json!({"dip100": ch, "was": {"dip100": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip100: {} ({path}) | {m}", txt.join(", ")));
        }
    }
    /// the new keys to the thread; a full queue: again at the next tick
    fn sl1_set(&mut self) {
        if !std::mem::take(&mut self.sl1.set_due) { return; }
        if let Some(t) = self.sl1.tap.as_ref() { self.sl1.set_due = matches!(t.try_send(SIn::Set(Box::new(self.sl1.k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); }
    }
    fn sl1_thread_start(&mut self) {
        let sh = Arc::new(Sh::default());
        let ker = Ker::new(self.sl1.k.clone(), self.user, self.out.clone(), sh.clone());
        self.sl1.sh = sh; self.sl1.dead = false;
        #[cfg(test)]
        if self.sl1.no_threads { let (tx, rx) = crossbeam_channel::bounded::<SIn>(Q_TAP); self.sl1.tap = Some(tx); self.sl1.parked = Some((ker, rx)); return; }
        match self.slt.on(SIn::On(Box::new(ker)), &self.sh) {
            Ok(t) => self.sl1.tap = Some(t),
            Err(e) => { self.rec(serde_json::json!({"ev": "sl1_file", "ok": false, "what": "no thread", "err": e.to_string(), "t": now_ns()})); self.line(format!("  SL1: no thread ({e}): off")); }
        }
    }
    fn sl1_thread_stop(&mut self) {
        if self.sl1.tap.take().is_none() { return; }
        #[cfg(test)]
        if self.sl1.no_threads { return; }
        self.slt.off(SIn::Off, self.sl2.tap.is_none());
    }
    /// ONE EXECUTED TX, at the END of on_exec (one branch with the arm off): its creates and trades to the arm's thread. Never waits
    #[inline]
    pub(super) fn sl1_exec(&mut self, slot: u64, x: &arbx::feeds::ExecInfo) {
        // (dip111: SELLER2 alone keeps the same thread fed)
        let (t, w) = (self.sl1.tap.as_ref().or(self.sl2.tap.as_ref()), self.sw1.tap.as_ref());
        if (t.is_none() && w.is_none()) || !x.ok || (x.creates.is_empty() && x.trades.is_empty()) { return; }
        let t0 = Instant::now();
        let bk = self.d43.book.as_ref();
        let m = STx { slot: slot as u32, idx: x.index as u32, fee: x.fee.min(u32::MAX as u64) as u32, cr: x.creates.iter().map(|c| (c.mint, c.user, x.mayhem)).collect(),
            tr: x.trades.iter().filter(|e| e.vsol > 0).map(|e| (T1 { mint: e.mint, user: e.user, sol: e.sol, tok: e.tok, vsol: e.vsol, vtok: e.vtok, buy: e.buy }, bk.and_then(|b| b.one_account(&e.mint, &e.user)))).collect() };
        // dip112: SWEEP's own copy, over its own queue: it needs neither SELLER nor SELLER2, a full queue is its loss alone
        if let Some(w) = w { let t1 = Instant::now(); if w.try_send(super::ps113_sw1::XIn::Tx(m.clone())).is_err() { self.sw1.sh.tap_drop.fetch_add(1, Ordering::Relaxed); } self.sw1.us_tap.add(t1.elapsed().as_nanos() as f32 / 1e3); }
        let Some(t) = t else { return };
        #[cfg(test)]
        if self.sl2.no_threads { if let (Some(_), Some(z)) = (self.sl1.tap.as_ref(), self.sl2.tap.as_ref()) { let _ = z.try_send(SIn::Tx(m.clone())); } }
        if t.try_send(SIn::Tx(m)).is_err() { self.sl1.sh.tap_drop.fetch_add(1, Ordering::Relaxed); if self.sl2.tap.is_some() { self.sl2.sh.tap_drop.fetch_add(1, Ordering::Relaxed); } }
        self.sl1.us_tap.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// a T2 / RA / BOTH arm record gets its coin's newest scores ("sl1"; the window is already with the sender). Never waits: a busy table says so
    pub(super) fn sl1_rec(&mut self, v: &mut serde_json::Value) {
        if v["ev"] != "presend_live_arm" { return; }
        let Some(m) = v["mint"].as_str().and_then(pk_b58).or_else(|| v["w"].as_u64().and_then(|w| self.wins.get(&w)).map(|w| w.mint)) else { return };
        v["sl1"] = match self.sl1.sh.tab.try_lock() {
            Err(_) => { self.sl1.rec_busy += 1; serde_json::json!("busy") }
            Ok(g) => match g.get(&m) {
                None => serde_json::Value::Null,
                Some(s) => { let l = s.last().unwrap(); serde_json::json!({"closed": self.sl1.sh.closed.load(Ordering::Relaxed), "s": s.iter().map(|x| (x.slot, r9(x.y), r9(x.n), x.ya && x.na)).collect::<Vec<_>>(), "holder": l.hy.as_ref().map(b58), "holder2": l.hn.as_ref().map(b58), "bag": l.bag}) }
            },
        };
    }
    pub(super) fn sl1_tick(&mut self) {
        self.sl1_ctl_check(false);
        self.sl1_set();
        if self.sl1.lv.run { self.sl1_lv_tick(); }
        if !self.sl1.dead && self.sl1.tap.is_some() && self.slt.ended() {
            self.sl1.dead = true; self.sl1_thread_stop();
            // dip102: no picks any more; what is open ends
            if self.sl1.lv.run { self.x90_end_live(super::ps90_x::SL1, "thread died"); }
            self.rec(serde_json::json!({"ev": "sl1_file", "ok": false, "what": "thread died", "t": now_ns()}));
            self.line("  SL1: its thread DIED: the SELLER arm is off for this run (nothing else is touched)".into());
        }
    }
    pub(super) fn sl1_fs(&self) -> Option<serde_json::Value> { self.sl1.used.then(|| self.sl1_state()) }
    /// run_end: the arm's numbers (waits up to 5 s: it writes its records first); None: "sl1" never on
    pub(super) fn sl1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.sl1.used { return None; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let mut j = match self.sl1.tap.take() {
            #[cfg(test)]
            Some(_) if self.sl1.no_threads => self.sl1.parked.as_mut().map(|p| p.0.finish()).unwrap_or_else(|| serde_json::json!({})),
            Some(_) => { let last = self.sl2.tap.is_none(); let j = self.slt.finish(SIn::Finish(tx), rx, last); if last { arbx::feeds::try_tap_set(false); } j }
            None => serde_json::json!({}),
        };
        let p = self.sl1.us_tap.pct();
        j["mode"] = self.sl1.mode.s().into(); j["dead"] = self.sl1.dead.into(); j["ctl_changes"] = self.sl1.ctl_changes.into(); j["ctl_errors"] = self.sl1.ctl_errors.into(); j["tap_us"] = serde_json::json!([p.0, p.1]); j["rec_busy"] = self.sl1.rec_busy.into(); j["keys"] = self.sl1_state();
        if self.sl1.lv.run { j["live"] = self.sl1_lv_json(); }
        Some(j)
    }
}

/// dip101 `--sl1-replay`: this binary over a recorded hour, its whole journal written, nothing sent
#[path = "ps100_replay.rs"]
pub mod replay;
#[cfg(test)]
#[path = "dip100_sl1_tests.rs"]
mod dip100_sl1_tests;
