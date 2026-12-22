// =====================================================================================================================
// dip90 PART 3 (design sections 13-18): THE GATE TAP in the engine, LOG ONLY IN THIS BUILD. The pure core is src/gatetap.rs (the
// classifier, the per-token ring `Snap`, the `Book`); the feed's side is src/feeds/mod.rs (gate_tap_check / gate_tap_note, called
// from src/feeds/grpc.rs for a tx WITHOUT pump events).
//
// WHAT A GATE TRY IS: a tx of a pre-send operation's own "gate" program that either does nothing (a successful no-op) or fails with
// a program error, found BY SHAPE ONLY (`gatetap::Rule::default()`: one signer, a ComputeBudget limit inside 57,000..92,000 + a
// price, exactly ONE program that is none of the known ones, optionally System, no named instruction, <= 4,000 CU), never by a
// wallet or a program list. Neither kind reaches on_exec (no pump event), and the Arrival carries neither the error code, the CU
// used, the logs nor the inner programs: so the tap sits on the FEED thread and hands the main loop {slot, idx, kind, payer, keys}.
//
// WHY LOG ONLY (the tape proofs of phase 1, logs/gate_*): by shape the tap finds 100% of the study's family tries, but other gate
// bots share the family's exact tx shape (36 / 63 other signers a day carry 51% / 77% of the tries): 60.8% / 69.3% of the study's
// token-slots have the same count (target 98%), and our real RE-ARM fills r136-r140 split 312 / 20 / 180 by shape against the
// lead's 271 / 19 / 222 (by the study's wallet tables). The split SURVIVES (>= 10 tries: +6.58 SOL, none: -0.91 SOL), but the
// proof did not pass as built, so: "ra_gate": "live" is REFUSED (it runs as log), "ra_gate_mult" > 1.0 is REFUSED, and the SHADOW
// arm ("sh1") has no engine glue in this build (its rule and tape proof: gatetap::ShCore, gate_replay shadow): REFUSED aloud.
//
// KEYS (the ledger control file, read every ~10 s on its mtime; NO KEY OF THIS PART = the earlier dip90 byte for byte: the tap off,
// no record, no field, no line, no state, no work beyond one branch per hook):
//   "gate_tap"       absent | "off" | "on"          the tap (FORCED on while "ra_gate" is log)
//   "ra_gate"        absent | "off" | "log" | "live"  the RE-ARM filter's would-verdict per RA try ("live": REFUSED, runs as log)
//   "ra_gate_min"    1 (1..50)     an RA try with FEWER gate tries than this in the last "ra_gate_slots" slots would be withheld
//   "ra_gate_slots"  20 (5..32)
//   "ra_gate_big"    10 (1..200)   "big": the try's token shows >= this many (what the size rule would read)
//   "ra_gate_mult"   absent | 1.0 = off; anything above: REFUSED (not in this build)
//   "sh1" / "sh1_*"  REFUSED (not in this build); "sh1": "off" is accepted silently
// A bad value is refused (presend_live_ledger_mode {ok:false, key, err, dip90:true} + a REFUSED line) and the old value stays; a
// change writes {"dip90": {changed keys}} + one "PRESEND LIVE LEDGER MODES dip90: ..." line (as BOUNCER's reader).
//
// THE MAIN LOOP (nothing in front of a T2 / RA decision or send): the tap's queue is drained at the END of on_exec (after the tx's
// T2 / RA work) and on the tick, into the `Book` (tokens the detector follows; our own txs never count; the same tx from a second
// feed counts once); a token's ring is copied into the sender's map on each of its tries; the slot clock closes slots and prunes.
// THE SENDER: reads its copy AFTER the try was handed to its lane (the presend_attempt record is built there): one relaxed load with
// the tap off; with it on a try_read (never a wait: a busy copy = "gate": null, counted), no allocation in the read.
//
// LOG (whenever the tap is on): "gate": {"n20", "n5", "w"} = the token's gate tries in the 20 / 5 slots BEFORE the record's slot
// (never the slot itself or later) and their distinct signers (capped at 8), on every T2 and RA
//   presend_live_arm       at the trigger's slot (T2) / the arm slot (RA)
//   presend_attempt        at the try's send slot (the sender's copy)
//   presend_live_fill      at the LANDING slot (the lead's table reads this)
//   presend_live_realized  the fill's values again (written by the realized task: `Done::put`)
// With "ra_gate": log every RA presend_attempt also says "ra_gate": {"n": tries in the last ra_gate_slots slots, "min",
// "would_withhold": n < min, "big": n >= ra_gate_big, "open": "stale" when the tap counted no try at all for 60 s (fail open: then
// would_withhold is false)}; the RA fill and realized records carry the FILLING try's verdict ("at": "fill" = recomputed from the
// book at the fill for the try's send slot: the sender's own verdict was not on record). NOTHING is withheld, no size changes.
// STATUS: a `gate_tap_status` record + a "GATE status:" line each minute, the 60 s status line's part, run_end "dip90_gate", the
// filter state part "dip90_gate".
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;
use arbx::feeds::GateTx;
use arbx::gatetap::{self as gt, Book, Read, SlotN, Snap};
use std::sync::atomic::AtomicU32;
use std::sync::RwLock;

pub const NAME: &str = "GATE";
pub const K_TAP: &str = "gate_tap";
pub const K_RA: &str = "ra_gate";
pub const K_MIN: &str = "ra_gate_min";
pub const K_SLOTS: &str = "ra_gate_slots";
pub const K_BIG: &str = "ra_gate_big";
pub const K_MULT: &str = "ra_gate_mult";
pub const K_SH: &str = "sh1";
pub const KEYS: [&str; 6] = [K_TAP, K_RA, K_MIN, K_SLOTS, K_BIG, K_MULT];
pub const WHY_NOT_LIVE: &str = "not live-capable in this build: by shape the tap also counts other gate bots that share the family's tx shape (tape proof: 60.8% / 69.3% of the study's token-slots equal, target 98%; RE-ARM fills 312 / 20 / 180 against the lead's 271 / 19 / 222)";
pub const WHY_NO_MULT: &str = "the size rule is not in this build: it waits for the tap's proof (see \"ra_gate\")";
pub const WHY_NO_SH: &str = "SHADOW's engine glue is not in this build (its rule and tape proof: src/gatetap.rs ShCore, gate_replay shadow)";
const KEEP: &str = "the old value stays";
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
/// the fail-open test: no gate try counted anywhere for this long = the tap's tries are missing (every count would read 0)
pub const STALE_NS: u64 = 60_000_000_000;
/// the signatures remembered for the "same tx from a second feed" test
const SEEN_CAP: usize = 65_536;
/// the RA tries' verdicts kept for their fill records (a ring: no allocation, no re-hash on the sender)
pub const TRIES_CAP: usize = 4_096;
/// the filled windows' values kept for their realized records
const DONE_CAP: usize = 8_192;
const PRUNE_SLOTS: u64 = 64;
/// tap messages taken per drain (the rest at the next executed tx / tick: a burst never holds the main loop for more than
/// ~256 x 0.25 us; the feed's channel holds 65,536)
const DRAIN_MAX: usize = 256;
/// the cut SHADOW rule's "ON" count (>= 3 tries of a token in one slot): only counted for the status
const SH_MIN: u32 = 3;

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub tap: bool, pub ra: bool, pub min: u32, pub slots: u32, pub big: u32 }
impl Keys {
    pub fn defaults() -> Keys { Keys { tap: false, ra: false, min: 1, slots: 20, big: 10 } }
    /// the tap runs ("gate_tap": on, or forced by "ra_gate": log)
    pub fn on(&self) -> bool { self.tap || self.ra }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({K_TAP: if self.on() { "on" } else { "off" }, K_RA: if self.ra { "log" } else { "off" }, K_MIN: self.min, K_SLOTS: self.slots, K_BIG: self.big})
    }
}
impl Default for Keys { fn default() -> Keys { Keys::defaults() } }

/// the control file's keys of this part. `errs`: (key, the record's "err", what happens)
#[derive(Debug, PartialEq)]
pub struct Ctl { pub tap: Kv<bool>, pub ra: Kv<bool>, pub min: Kv<u32>, pub slots: Kv<u32>, pub big: Kv<u32>, pub errs: Vec<(String, String, &'static str)>, pub any: bool }

/// pure (unit-tested). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let get = |k: &str| o.get(k).filter(|x| !x.is_null());
    let mut errs: Vec<(String, String, &'static str)> = Vec::new();
    let tap = match get(K_TAP) {
        None => Kv::Absent,
        Some(x) => match x.as_str() { Some("on") => Kv::Val(true), Some("off") => Kv::Val(false), _ => { errs.push((K_TAP.into(), format!("\"{K_TAP}\": {x} (off | on)"), KEEP)); Kv::Bad } },
    };
    let ra = match get(K_RA) {
        None => Kv::Absent,
        Some(x) => match x.as_str() {
            Some("off") => Kv::Val(false), Some("log") => Kv::Val(true),
            Some("live") => { errs.push((K_RA.into(), format!("\"{K_RA}\": \"live\" ({WHY_NOT_LIVE})"), "it runs as log, nothing is withheld")); Kv::Val(true) }
            _ => { errs.push((K_RA.into(), format!("\"{K_RA}\": {x} (off | log | live)"), KEEP)); Kv::Bad }
        },
    };
    let mut int = |k: &str, lo: u64, hi: u64| match get(k) {
        None => Kv::Absent,
        Some(x) => match x.as_u64().filter(|n| (lo..=hi).contains(n)) { Some(n) => Kv::Val(n as u32), None => { errs.push((k.into(), format!("\"{k}\": {x} (an integer {lo}..{hi})"), KEEP)); Kv::Bad } },
    };
    let (min, slots, big) = (int(K_MIN, 1, 50), int(K_SLOTS, 5, 32), int(K_BIG, 1, 200));
    if let Some(x) = get(K_MULT) {
        match x.as_f64() {
            Some(m) if m == 1.0 => {}
            Some(m) if m > 1.0 && m <= 3.0 => errs.push((K_MULT.into(), format!("\"{K_MULT}\": {x} ({WHY_NO_MULT})"), "it stays off, no size changes")),
            _ => errs.push((K_MULT.into(), format!("\"{K_MULT}\": {x} (a number 1..3; and {WHY_NO_MULT})"), "it stays off, no size changes")),
        }
    }
    if let Some(x) = get(K_SH) { if x.as_str() != Some("off") { errs.push((K_SH.into(), format!("\"{K_SH}\": {x} ({WHY_NO_SH})"), "nothing runs")); } }
    let nsh = o.keys().filter(|k| k.starts_with("sh1_")).count();
    if nsh > 0 { errs.push(("sh1_?".into(), format!("{nsh} sh1_* key(s) ({WHY_NO_SH})"), "nothing runs")); }
    // a misspelled key of this part is refused aloud
    for k in o.keys() { if (k.starts_with("ra_gate_") || k.starts_with("gate_tap_")) && !KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown GATE key"), "it is not read")); } }
    let any = o.keys().any(|k| KEYS.contains(&k.as_str()) || k == K_SH || k.starts_with("sh1_") || k.starts_with("ra_gate_") || k.starts_with("gate_tap_"));
    Ok(Ctl { tap, ra, min, slots, big, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- the RA verdict
/// the RE-ARM filter's verdict on one RA try (log only in this build)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RaV { pub n: u32, pub min: u32, pub would: bool, pub big: bool, pub stale: bool, pub at_fill: bool }
impl RaV {
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"n": self.n, "min": self.min, "would_withhold": self.would, "big": self.big});
        if self.stale { j["open"] = "stale".into(); }
        if self.at_fill { j["at"] = "fill".into(); }
        j
    }
}
/// pure: `n` = the token's gate tries in the last ra_gate_slots slots before the try's slot; `stale` = the tap counted no try at all
/// for STALE_NS (its tries are missing: fail open, never "would withhold")
#[inline]
pub fn ra_verdict(n: u32, min: u32, big: u32, stale: bool) -> RaV { RaV { n, min, would: !stale && n < min, big: n >= big, stale, at_fill: false } }
#[inline]
pub fn is_stale(last_ns: u64, now_ns: u64) -> bool { last_ns == 0 || now_ns.saturating_sub(last_ns) > STALE_NS }

/// the RA tries' verdicts for their fill records: a fixed ring (the sender writes one entry per RA try record: no allocation after
/// the tap was turned on, no re-hash)
#[derive(Default)]
pub struct TryRing { v: Vec<(u64, u32, RaV)>, i: usize }
impl TryRing {
    pub fn reset(&mut self) { self.v = Vec::with_capacity(TRIES_CAP); self.i = 0; }
    #[inline]
    pub fn put(&mut self, w: u64, n: u32, x: RaV) { if self.v.len() < TRIES_CAP { self.v.push((w, n, x)); } else { self.v[self.i] = (w, n, x); self.i = (self.i + 1) % TRIES_CAP; } }
    /// window `w`'s try `n` (the copies of one intent share (w, n) and its verdict)
    pub fn get(&self, w: u64, n: u32) -> Option<RaV> { self.v.iter().find(|x| x.0 == w && x.1 == n).map(|x| x.2) }
    #[cfg(test)]
    pub fn len(&self) -> usize { self.v.len() }
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// what the main loop and the sender share (psctl47::Sh47's field: one per engine, no global)
#[derive(Default)]
pub struct GateSh {
    /// the tap is on: the sender's T2 / RA attempt records get "gate" (one relaxed load per record with it off)
    pub on: AtomicBool,
    /// "ra_gate": log; its numbers
    pub ra: AtomicBool,
    pub min: AtomicU32, pub slots: AtomicU32, pub big: AtomicU32,
    /// mono ns of the newest gate try the main loop counted (0: none since the tap was turned on)
    pub last_ns: AtomicU64,
    /// THE SENDER'S COPY: the tokens' rings (kept by the main loop: a token's 848 bytes on each of its tries; pruned with the book)
    pub snaps: RwLock<FxHashMap<Pk, Snap>>,
    pub tries: Mutex<TryRing>,
    /// attempt records annotated [T2, RA]; the copy was busy (no annotation); RA tries judged / would withhold / big / stale
    pub n_att: [AtomicU64; 2], pub n_busy: AtomicU64, pub n_judged: AtomicU64, pub n_would: AtomicU64, pub n_big: AtomicU64, pub n_stale: AtomicU64,
    /// RA positions realized (the realized task's side), by the gate tries in the 20 slots before the LANDING slot:
    /// [none, 1..big-1, >= big]: count, lamports
    pub real_n: [AtomicU64; 3], pub real_pnl: [std::sync::atomic::AtomicI64; 3],
}

/// THE SENDER (pslive.rs' base path and pssend63.rs' profile path, where the presend_attempt record is built: AFTER the try was
/// handed to its lane): a T2 try's (no "kind") and an RA try's ("kind": "rearm") record gets "gate" at the try's slot; with
/// "ra_gate": log an RA try's gets "ra_gate" and its verdict is kept for the fill. Every other record is left alone. Never waits:
/// a copy the main loop is writing right now = "gate": null (counted).
pub fn att_rec(g: &GateSh, rec: &mut serde_json::Value, w: u64, n: u32, mint: &Pk, slot: u64, now_ns: u64) {
    if rec["ev"] != "presend_attempt" { return; }
    let ra = match rec.get("kind").and_then(|k| k.as_str()) { None => false, Some("rearm") => true, Some(_) => return };
    let ra_on = ra && g.ra.load(Ordering::Relaxed);
    let slots = g.slots.load(Ordering::Relaxed) as u64;
    let (rd, nra) = match g.snaps.try_read() {
        Ok(m) => match m.get(mint) { Some(s) => (s.read(slot), if ra_on { s.n(slot, slots) } else { 0 }), None => (Read::default(), 0) },
        Err(_) => { g.n_busy.fetch_add(1, Ordering::Relaxed); rec["gate"] = serde_json::Value::Null; return; }
    };
    rec["gate"] = rd.json();
    g.n_att[ra as usize].fetch_add(1, Ordering::Relaxed);
    if !ra_on { return; }
    let v = ra_verdict(nra, g.min.load(Ordering::Relaxed), g.big.load(Ordering::Relaxed), is_stale(g.last_ns.load(Ordering::Relaxed), now_ns));
    rec["ra_gate"] = v.json();
    g.n_judged.fetch_add(1, Ordering::Relaxed);
    if v.would { g.n_would.fetch_add(1, Ordering::Relaxed); }
    if v.big { g.n_big.fetch_add(1, Ordering::Relaxed); }
    if v.stale { g.n_stale.fetch_add(1, Ordering::Relaxed); }
    g.tries.lock().unwrap_or_else(|e| e.into_inner()).put(w, n, v);
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt {
    /// tap messages taken / the same tx again (a second feed) / drains cut at DRAIN_MAX
    pub taps: u64, pub dup: u64, pub drain_cut: u64,
    /// arm / fill records annotated [T2, RA]; RA fills whose try would have been withheld / was "big"
    pub arms: [u64; 2], pub fills: [u64; 2], pub fills_would: u64, pub fills_big: u64,
    /// (token, slot) reports of complete slots / those with >= 3 tries (the cut SHADOW rule's ON)
    pub tok_slots: u64, pub tok_slots_ge3: u64,
}
/// a filled window's values for its realized record. `band` (an RA fill): its gate tries in the 20 slots before the landing slot
/// as none (0) / 1..big-1 (1) / >= big (2)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Done { pub gate: Read, pub ra: Option<RaV>, pub band: Option<u8> }
impl Done {
    /// THE REALIZED TASK's side: the fill's "gate" (and the filling RA try's "ra_gate") on the realized record; an RA result into its
    /// band's totals
    pub fn put(&self, rec: &mut serde_json::Value, sh: &GateSh, pnl: i64) {
        rec["gate"] = self.gate.json();
        if let Some(r) = self.ra { rec["ra_gate"] = r.json(); }
        if let Some(b) = self.band { sh.real_n[b as usize].fetch_add(1, Ordering::Relaxed); sh.real_pnl[b as usize].fetch_add(pnl, Ordering::Relaxed); }
    }
}

/// the main loop's state (ps90_bh::Bh90's field `gate`: PsLive's constructors need no edit; nothing until a key of this part is set)
#[derive(Default)]
pub struct GateMain {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub k: Keys,
    /// a key of this part was on / refused (records, the state part, run_end)
    pub used: bool,
    /// the tap runs
    pub on: bool,
    pub book: Option<Book>,
    pub rx: Option<crossbeam_channel::Receiver<GateTx>>,
    seen: FxHashSet<u64>, seen_q: VecDeque<u64>,
    pub clock: u64, pruned: u64,
    slots_buf: Vec<SlotN>,
    done: FxHashMap<u64, Done>, done_q: VecDeque<u64>,
    pub n: Cnt,
    /// the feed's counters when the tap was turned on (seen, sent, dropped)
    feed0: (u64, u64, u64),
    on_at: Option<Instant>, status_at: Option<Instant>, last_drain: Option<Instant>,
    pub ctl_changes: u64, pub ctl_errors: u64,
    /// the drain's own work per call that had something to do (a queued try / a slot-clock move), microseconds
    pub us: Ring,
}

fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn pk_b58(s: &str) -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v.as_slice()).ok()) }

/// one tap message into the book (and the sender's copy)
fn feed(g: &mut GateMain, sh: &GateSh, det: &pl::Detector, x: GateTx) {
    g.n.taps += 1;
    let Some(book) = g.book.as_mut() else { return };
    // the same tx from a second feed: once
    if !g.seen.insert(x.sig8) { g.n.dup += 1; return; }
    g.seen_q.push_back(x.sig8);
    if g.seen_q.len() > SEEN_CAP { if let Some(o) = g.seen_q.pop_front() { g.seen.remove(&o); } }
    if let Some(m) = book.add_keys(&x.keys, |k| det.followed(k), x.slot, x.kind, &x.payer) {
        sh.last_ns.store(arbx::fast::mono_ns().max(1), Ordering::Relaxed);
        let s = book.snap(&m);
        sh.snaps.write().unwrap_or_else(|e| e.into_inner()).insert(m, s);
    }
}

impl PsLive {
    pub(super) fn gate90_start(&mut self) {
        self.bh90.gate = GateMain { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.gate90_ctl_check(true);
    }
    pub(super) fn gate90_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.gate.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.gate.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.bh90.gate.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.gate90_apply(got, &path);
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn gate90_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let t = arbx::feeds::clock::now_ns();
        let want_on = c.tap == Kv::Val(true) || c.ra == Kv::Val(true);
        if c.any && (want_on || !c.errs.is_empty()) { self.bh90.gate.used = true; }
        if !self.bh90.gate.used { return; }
        for (k, e, what) in &c.errs {
            self.bh90.gate.ctl_errors += 1;
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip90": true, "t": t}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip90: \"{k}\" REFUSED ({e}): {what}"));
        }
        let old = self.bh90.gate.k.clone();
        let was = old.json();
        // absent = default, a value = it, bad = the old value stays
        let mut k = Keys::defaults();
        match c.tap { Kv::Absent => {} Kv::Val(b) => k.tap = b, Kv::Bad => k.tap = old.tap }
        match c.ra { Kv::Absent => {} Kv::Val(b) => k.ra = b, Kv::Bad => k.ra = old.ra }
        match c.min { Kv::Absent => {} Kv::Val(n) => k.min = n, Kv::Bad => k.min = old.min }
        match c.slots { Kv::Absent => {} Kv::Val(n) => k.slots = n, Kv::Bad => k.slots = old.slots }
        match c.big { Kv::Absent => {} Kv::Val(n) => k.big = n, Kv::Bad => k.big = old.big }
        self.bh90.gate.k = k.clone();
        if k.on() != self.bh90.gate.on { self.gate90_set(k.on()); }
        let sh = &self.sh.f47.gate;
        sh.min.store(k.min, Ordering::Relaxed); sh.slots.store(k.slots, Ordering::Relaxed); sh.big.store(k.big, Ordering::Relaxed);
        sh.ra.store(k.ra, Ordering::Release);
        let now_s = k.json();
        if now_s != was {
            self.bh90.gate.ctl_changes += 1;
            let (mut ch, mut ol) = (serde_json::json!({}), serde_json::json!({}));
            let mut txt: Vec<String> = Vec::new();
            for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); ol[key] = was[key].clone(); txt.push(format!("{key} {} -> {v}", was[key])); } }
            let m = self.gate90_meaning();
            self.rec(serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip90": ch, "was": {"dip90": ol}, "path": path, "t": t}));
            self.line(format!("  PRESEND LIVE LEDGER MODES dip90: {} ({path}) | {m}", txt.join(", ")));
        }
    }
    fn gate90_meaning(&self) -> String {
        let k = &self.bh90.gate.k;
        if !k.on() { return format!("{NAME} TAP OFF: nothing"); }
        format!("{NAME} TAP ON: gate tries by shape (one signer, ComputeBudget + one unknown program, no named instruction, <= 4,000 CU) counted per followed token; \"gate\": {{n20, n5, w}} on every T2 / RA arm, attempt, fill and realized record; nothing is withheld, no size changes{}",
            if k.ra { format!(" | RA FILTER LOG: an RA try whose token shows fewer than {} gate tries in the last {} slots is annotated would_withhold (\"ra_gate\"; big = >= {})", k.min, k.slots, k.big) } else { String::new() })
    }
    /// the tap on / off: the book, the feed's switch, the sender's copy
    fn gate90_set(&mut self, on: bool) {
        let sh = &self.sh.f47.gate;
        let g = &mut self.bh90.gate;
        g.on = on;
        if on {
            g.book = Some(Book::new(self.user));
            if g.rx.is_none() { g.rx = Some(arbx::feeds::gate_tap_rx()); }
            // what the channel still holds is from an earlier "on": not counted
            if let Some(rx) = &g.rx { while rx.try_recv().is_ok() {} }
            g.feed0 = (arbx::feeds::GATE_TAP_SEEN.load(Ordering::Relaxed), arbx::feeds::GATE_TAP_SENT.load(Ordering::Relaxed), arbx::feeds::GATE_TAP_DROPPED.load(Ordering::Relaxed));
            g.on_at = Some(Instant::now()); g.status_at = Some(Instant::now()); g.clock = 0; g.pruned = 0;
            sh.last_ns.store(0, Ordering::Relaxed);
            sh.tries.lock().unwrap_or_else(|e| e.into_inner()).reset();
            arbx::feeds::gate_tap_set(true);
        } else {
            arbx::feeds::gate_tap_set(false);
            g.book = None; g.seen.clear(); g.seen_q.clear();
            sh.snaps.write().unwrap_or_else(|e| e.into_inner()).clear();
        }
        sh.on.store(on, Ordering::Release);
    }
    /// THE DRAIN (the END of on_exec and the tick): the tap's queue into the book; the slot clock; the prune
    pub(super) fn gate90_drain(&mut self, slot_now: u64) {
        // nothing queued, the slot clock did not move (nearly every executed tx): done
        if slot_now <= self.bh90.gate.clock && self.bh90.gate.rx.as_ref().is_none_or(|r| r.is_empty()) { return; }
        let t0 = Instant::now();
        let (g, sh, det) = (&mut self.bh90.gate, &self.sh.f47.gate, &self.det);
        if let Some(rx) = g.rx.take() {
            let mut n = 0usize;
            while let Ok(x) = rx.try_recv() { feed(g, sh, det, x); n += 1; if n >= DRAIN_MAX { g.n.drain_cut += 1; break; } }
            g.rx = Some(rx);
        }
        if slot_now > g.clock {
            g.clock = slot_now;
            if let Some(book) = g.book.as_mut() {
                g.slots_buf.clear();
                book.clock(slot_now, &mut g.slots_buf);
                for s in &g.slots_buf { g.n.tok_slots += 1; if s.n() >= SH_MIN { g.n.tok_slots_ge3 += 1; } }
                if slot_now >= g.pruned + PRUNE_SLOTS {
                    g.pruned = slot_now;
                    book.prune(slot_now);
                    let lo = slot_now.saturating_sub(2 * gt::RING as u64);
                    sh.snaps.write().unwrap_or_else(|e| e.into_inner()).retain(|_, s| s.newest >= lo);
                }
            }
        }
        g.last_drain = Some(t0);
        g.us.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// the tick: the control file, a drain when no executed tx made one, the status each minute
    pub(super) fn gate90_tick(&mut self, slot_now: u64) {
        if self.bh90.gate.ctl.is_some() { self.gate90_ctl_check(false); }
        if !self.bh90.gate.on { return; }
        if self.bh90.gate.last_drain.is_none_or(|t| t.elapsed() >= Duration::from_millis(2)) { self.gate90_drain(slot_now); }
        if self.bh90.gate.status_at.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.bh90.gate.status_at = Some(Instant::now()); self.gate90_status_rec(); }
    }
    /// A RECORD OF THE MAIN LOOP (rec(), after a state arm's kind was written): a T2 / RA arm or fill record gets "gate" (and the RA
    /// fill the filling try's "ra_gate"); the fill's values are kept for its realized record (`gate90_done`)
    pub(super) fn gate90_rec(&mut self, v: &mut serde_json::Value) {
        let which = match v["ev"].as_str() { Some("presend_live_arm") => 0u8, Some("presend_live_fill") => 1, _ => return };
        let Some(w) = v["w"].as_u64() else { return };
        // T2 (no "kind") and RA ("rearm") only: never another arm's window (a state arm's record says its own kind by now)
        let ra = match v.get("kind").and_then(|k| k.as_str()) { None => false, Some("rearm") => true, Some(_) => return };
        // what the tap's queue holds right now belongs to this record's view (the window is already with the sender / the fill is booked:
        // nothing waits for this)
        let clk = self.bh90.gate.clock;
        self.gate90_drain(clk);
        let g = &mut self.bh90.gate;
        let Some(book) = g.book.as_ref() else { return };
        let win = self.wins.get(&w);
        let Some(mint) = win.map(|x| x.mint).or_else(|| v["mint"].as_str().and_then(pk_b58)) else { return };
        if which == 0 {
            // the arm: the tries of the 20 / 5 slots before the trigger's slot (T2) / the arm slot (RA)
            let slot = if ra { v["arm_slot"].as_u64() } else { None }.or_else(|| win.map(|x| x.trig_slot)).unwrap_or(g.clock);
            v["gate"] = book.read(&mint, slot).json();
            g.n.arms[ra as usize] += 1;
            return;
        }
        // the fill: the tries of the slots before the LANDING slot; the filling RA try's verdict
        let Some(slot) = v["slot"].as_u64() else { return };
        let rd = book.read(&mint, slot);
        v["gate"] = rd.json();
        let mut rav = None;
        if ra && g.k.ra {
            let sh = &self.sh.f47.gate;
            let n = v["n"].as_u64().unwrap_or(0) as u32;
            rav = sh.tries.lock().unwrap_or_else(|e| e.into_inner()).get(w, n);
            if rav.is_none() {
                // the sender's verdict is not on record (its copy was busy / the ring moved on): from the book now, for the try's send slot
                let send = slot.saturating_sub(v["slots_after_send"].as_u64().unwrap_or(0));
                let x = ra_verdict(book.n(&mint, send, g.k.slots as u64), g.k.min, g.k.big, is_stale(sh.last_ns.load(Ordering::Relaxed), arbx::fast::mono_ns()));
                rav = Some(RaV { at_fill: true, ..x });
            }
            if let Some(r) = rav { v["ra_gate"] = r.json(); if r.would { g.n.fills_would += 1; } if r.big { g.n.fills_big += 1; } }
        }
        g.n.fills[ra as usize] += 1;
        let band = ra.then(|| if rd.n20 == 0 { 0u8 } else if rd.n20 < g.k.big { 1 } else { 2 });
        if g.done.insert(w, Done { gate: rd, ra: rav, band }).is_none() { g.done_q.push_back(w); if g.done_q.len() > DONE_CAP { if let Some(o) = g.done_q.pop_front() { g.done.remove(&o); } } }
    }
    /// window `w`'s fill values for its realized record (taken when the realized lookup starts; None: no annotated fill)
    pub(super) fn gate90_done(&self, w: u64) -> Option<Done> { self.bh90.gate.done.get(&w).copied() }
    /// the status / run_end body
    fn gate90_json(&self) -> serde_json::Value {
        let (g, sh) = (&self.bh90.gate, &self.sh.f47.gate);
        let ld = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let last = ld(&sh.last_ns);
        let idle_s = (last != 0).then(|| r6(arbx::fast::mono_ns().saturating_sub(last) as f64 / 1e9));
        let (p50, p99) = g.us.pct();
        let band = |i: usize| serde_json::json!([ld(&sh.real_n[i]), r6(sh.real_pnl[i].load(Ordering::Relaxed) as f64 / 1e9)]);
        let mut j = g.k.json();
        j["name"] = NAME.into();
        j["on_s"] = g.on_at.map(|t| t.elapsed().as_secs()).into();
        j["slot"] = g.clock.into();
        j["newest"] = g.book.as_ref().map(|b| b.newest).into();
        j["idle_s"] = idle_s.into();
        j["stale"] = (g.on && is_stale(last, arbx::fast::mono_ns())).into();
        j["book"] = g.book.as_ref().map(|b| b.status(g.clock)).unwrap_or_default();
        j["feed"] = serde_json::json!({"seen": ld(&arbx::feeds::GATE_TAP_SEEN).saturating_sub(g.feed0.0), "sent": ld(&arbx::feeds::GATE_TAP_SENT).saturating_sub(g.feed0.1),
            "dropped": ld(&arbx::feeds::GATE_TAP_DROPPED).saturating_sub(g.feed0.2), "queue": g.rx.as_ref().map(|r| r.len()), "taken": g.n.taps, "dup": g.n.dup, "drain_cut": g.n.drain_cut});
        j["tok_slots"] = g.n.tok_slots.into(); j["tok_slots_ge3"] = g.n.tok_slots_ge3.into();
        j["att"] = serde_json::json!({"t2": ld(&sh.n_att[0]), "ra": ld(&sh.n_att[1]), "busy": ld(&sh.n_busy)});
        j["ra"] = serde_json::json!({"judged": ld(&sh.n_judged), "would_withhold": ld(&sh.n_would), "big": ld(&sh.n_big), "stale": ld(&sh.n_stale)});
        j["arms"] = serde_json::json!({"t2": g.n.arms[0], "ra": g.n.arms[1]});
        j["fills"] = serde_json::json!({"t2": g.n.fills[0], "ra": g.n.fills[1], "ra_would_withhold": g.n.fills_would, "ra_big": g.n.fills_big});
        // realized RA positions by the gate tries in the 20 slots before the landing slot: [count, SOL]
        j["ra_realized"] = serde_json::json!({"none": band(0), "some": band(1), "big": band(2)});
        j["speed_us"] = serde_json::json!({"drain_p50": r6(p50 as f64), "drain_p99": r6(p99 as f64)});
        j["ctl"] = serde_json::json!({"changes": g.ctl_changes, "errors": g.ctl_errors});
        j
    }
    fn gate90_status_rec(&mut self) {
        let mut j = self.gate90_json();
        let (g, sh) = (&self.bh90.gate, &self.sh.f47.gate);
        let ld = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let b = &j["book"];
        let u = |x: &serde_json::Value| x.as_u64().unwrap_or(0);
        let sol = |i: usize| sh.real_pnl[i].load(Ordering::Relaxed) as f64 / 1e9;
        let l = format!("GATE status: tap on{} | tries {} (noop {} / fail {}) on {} token(s) now, {} signer(s) | feed looked at {}, tries {}, dropped {}, dup {} | newest try slot {} ({}) | not counted: own {} no-token {} multi {} late {} | RA tries judged {}: would withhold {}, big {}, stale {} | T2 / RA records: arms {} / {}, tries {} / {} (busy {}), fills {} / {} | RA realized by tries before the landing: none {} ({:+.4}) / 1..{} {} ({:+.4}) / >= {} {} ({:+.4}) SOL | drain {:.2} / {:.2} us p50 / p99",
            if g.k.ra { format!(", ra_gate log (min {} in {} slots, big {})", g.k.min, g.k.slots, g.k.big) } else { String::new() },
            u(&b["noop"]) + u(&b["fail"]), u(&b["noop"]), u(&b["fail"]), u(&b["tokens"]), u(&b["wallets"]),
            u(&j["feed"]["seen"]), u(&j["feed"]["sent"]), u(&j["feed"]["dropped"]), g.n.dup, g.book.as_ref().map_or(0, |x| x.newest),
            j["idle_s"].as_f64().map_or("none yet".to_string(), |s| format!("{s:.1} s ago")), u(&b["own"]), u(&b["no_tok"]), u(&b["multi"]), u(&b["late"]),
            ld(&sh.n_judged), ld(&sh.n_would), ld(&sh.n_big), ld(&sh.n_stale), g.n.arms[0], g.n.arms[1], ld(&sh.n_att[0]), ld(&sh.n_att[1]), ld(&sh.n_busy), g.n.fills[0], g.n.fills[1],
            ld(&sh.real_n[0]), sol(0), g.k.big.saturating_sub(1), ld(&sh.real_n[1]), sol(1), g.k.big, ld(&sh.real_n[2]), sol(2),
            j["speed_us"]["drain_p50"].as_f64().unwrap_or(0.0), j["speed_us"]["drain_p99"].as_f64().unwrap_or(0.0));
        j["ev"] = "gate_tap_status".into();
        j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(l);
    }
    /// the filter state's part (None until a key of this part was on / refused)
    pub(super) fn gate90_fs(&self) -> Option<serde_json::Value> { self.bh90.gate.used.then(|| self.bh90.gate.k.json()) }
    /// the 60 s status line's part ("" with the tap off)
    pub(super) fn gate90_status(&self) -> String {
        let (g, sh) = (&self.bh90.gate, &self.sh.f47.gate);
        if !g.on { return String::new(); }
        let (a, b) = g.book.as_ref().map_or((0, 0), |x| (x.n.noop, x.n.fail));
        format!(" | GATE tap on: tries {} (noop {a}, fail {b}), RA would-withhold {} of {}", a + b, sh.n_would.load(Ordering::Relaxed), sh.n_judged.load(Ordering::Relaxed))
    }
    /// run_end's part (None until a key of this part was on / refused)
    pub(super) fn gate90_finish(&mut self) -> Option<serde_json::Value> { self.bh90.gate.used.then(|| self.gate90_json()) }
}

#[cfg(test)]
#[path = "dip90_gate_tests.rs"]
mod dip90_gate_tests;
