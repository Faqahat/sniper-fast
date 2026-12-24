// =====================================================================================================================
// dip98 (24 Dec 2026): SIZE BY FLAGS on T2 / RE-ARM tries, and the exit E1 at LOG ONLY. Design: sniper-handoff/dip98/DESIGN.md and the lead's two
// changes (one flag = today's size; what 0.75 would have earned there is logged; E1 also logs what others bought after our exit). The pure
// core is src/flagsize.rs (classes, sizes, HOLDON's replay).
//
// THE FLAGS of a try, for the slot it is SIGNED in, from BOTH's two halves (src/both.rs, the same states, ages and staleness rules):
//   S2  = SEER's newest decision that still rules the slot is ON (score >= sr1_thr);
//   REC = REC5 + sr1_rec_w2 x REC2 >= sr1_rec_min with REC2 > 0, the token still trading, below sr1_rec_max_vsol, in its first sr1_rec_max_slots
//         record-on slots.
//   They are written at the end of sr1_exec, behind BOTH's own looks, for our slot and the next one, per open T2 / RE-ARM window, into cells the
//   sender reads (atomics: no lock, no wait, no RPC). A slot whose cell is not there ("na"): today's size.
//   MEASURED (logs/flag_slot.txt, 2,413 real fills): 57 % land one slot after the slot they were signed in; the flags of the signed slot tell
//   good fills from bad ones as well as those of the landing slot.
// NO FLAG AT ALL (today's size) without "sr1" log | live, with the model held back (no date, too old, no tables) and while the record list or its
//   stream is stale or silent: never "one flag" from the half that still works. Said aloud once per change (record flag_size_state).
// "flag_size" log | live switches BOTH's part on (its keys' defaults and records), as one of its own keys does.
//
// THE SPEND: `Sizes::want`: never below today's, never above "flag_size_max" and the run's per-buy cap. Its min-out is computed with it
//   (att_limit), so the price a try accepts is today's. When the balance holds today's size and not the bigger one the try goes out at today's
//   size: no try is lost to the bigger size.
// "rec_size_mult" is IGNORED for as long as the file asks for "flag_size": "live", also after a cap sent it back to log: a cap must not
//   switch another size increase on.
// ONE FILL A WINDOW, whatever its tries' sizes: the fill's token account is created by a non-idempotent instruction. Its cost is the filling
//   try's own spend; what is in flight counts at the largest spend signed in the window (dip91's map: PsLive::w_spend).
//
// KEYS (the ledger control file, absent = default; none of them = dip97 byte for byte):
//   flag_size off | log | live (a "live" at the run's first read is HELD at log) · flag_size_one absent = today's size · flag_size_both 0.75 ·
//   flag_size_max 0.80 (the hard cap; refused above the run's per-buy cap) · flag_size_arms ["T2","RA"] · flag_size_loss_cap 0.30 (SOL lost by
//   enlarged fills over the run) · flag_size_max_fills 100 (enlarged fills): either reached = back to log and held · flag_size_one_log 0.75
//   (one flag: this size is only written down and replayed) ·
//   e1_exit off | log ("live" is refused aloud) · e1_min_buyers 4 · e1_before 0.5 · e1_after 0.6 (slots around our buy) · e1_hold_slots 5 ·
//   e1_stop 0.20 (the take-profit / stop on the way)
// RECORDS: "fsz" on presend_attempt / presend_live_fill / presend_live_exit / presend_live_realized of a T2 / RE-ARM window; after a fill is over:
//   flag_size_alt (what the fill earns more or less at the other size: the enlarged one at today's, one flag at flag_size_one_log), e1_exit
//   (the buyers beside us, E1's sale against the real one, what others traded in the slots after our exit); flag_size_state, flag_size_budget,
//   flag_size_status + a line each minute, run_end dip98_flag_size. ("no" on a flag_size_alt / e1_exit: why the fill has no replay.)
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::flagsize::{Cls, Path, Sizes, Tr, CLS};
use std::sync::atomic::{AtomicU8, AtomicUsize};

pub const NAME: &str = "FLAG SIZE";
pub const K_MODE: &str = "flag_size";
pub const K_ONE: &str = "flag_size_one";
pub const K_BOTH: &str = "flag_size_both";
pub const K_MAX: &str = "flag_size_max";
pub const K_ARMS: &str = "flag_size_arms";
pub const K_LOSS: &str = "flag_size_loss_cap";
pub const K_FILLS: &str = "flag_size_max_fills";
pub const K_ONEL: &str = "flag_size_one_log";
pub const K_E1: &str = "e1_exit";
pub const K_EN: &str = "e1_min_buyers";
pub const K_EB: &str = "e1_before";
pub const K_EA: &str = "e1_after";
pub const K_EH: &str = "e1_hold_slots";
pub const K_ES: &str = "e1_stop";
pub const KEYS: [&str; 14] = [K_MODE, K_ONE, K_BOTH, K_MAX, K_ARMS, K_LOSS, K_FILLS, K_ONEL, K_E1, K_EN, K_EB, K_EA, K_EH, K_ES];
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);
/// the sender keeps finding an ended window that long (a pass that took its due try just before)
const END_KEEP: Duration = Duration::from_secs(5);
const KEEP_TRIES: usize = 8192;
const KEEP_WINS: usize = 2048;
/// a followed fill's trades at most; a fill without a sale on the feed is given up after that many slots
const E1_TRADES: usize = 2048;
const E1_GIVE_UP: u64 = 150;
/// the slots whose highest place is kept: a followed fill's whole time
const LN: usize = 256;
/// the last 4 slots' trades of all tokens, at most
const RECENT: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub mode: M3, pub one: Option<u64>, pub both: u64, pub max: u64, /// bit 0 T2, bit 1 RE-ARM
    pub arms: u8, pub loss: u64, pub fills: u64, pub one_log: u64, pub e1: M3, pub e1_n: u64, pub e1_b: f64, pub e1_a: f64, pub e1_h: f64, pub e1_s: f64 }
impl Default for Keys {
    fn default() -> Keys { Keys { mode: M3::Off, one: None, both: 750_000_000, max: 800_000_000, arms: 3, loss: 300_000_000, fills: 100, one_log: 750_000_000, e1: M3::Off, e1_n: 4, e1_b: 0.5, e1_a: 0.6, e1_h: 5.0, e1_s: 0.2 } }
}
fn sol(x: u64) -> f64 { x as f64 / 1e9 }
fn arms_json(a: u8) -> serde_json::Value { let mut v = Vec::new(); if a & 1 != 0 { v.push("T2"); } if a & 2 != 0 { v.push("RA"); } serde_json::json!(v) }
impl Keys {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({K_MODE: self.mode.s(), K_ONE: self.one.map(sol), K_BOTH: sol(self.both), K_MAX: sol(self.max), K_ARMS: arms_json(self.arms), K_LOSS: sol(self.loss), K_FILLS: self.fills, K_ONEL: sol(self.one_log),
            K_E1: self.e1.s(), K_EN: self.e1_n, K_EB: self.e1_b, K_EA: self.e1_a, K_EH: self.e1_h, K_ES: self.e1_s})
    }
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }
fn arms_of(x: &serde_json::Value) -> Option<u8> {
    let v = x.as_array()?;
    let mut a = 0;
    for k in v { a |= match k.as_str()? { "T2" => 1, "RA" => 2, _ => return None }; }
    (a != 0).then_some(a)
}
fn check(k: &str, x: &serde_json::Value, cap: u64) -> std::result::Result<(), String> {
    let num = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    let int = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("a whole number {lo}..{hi}"));
    match k {
        K_MODE => x.as_str().and_then(M3::parse).map(|_| ()).ok_or_else(|| "off | log | live".into()),
        K_E1 => match x.as_str().and_then(M3::parse) { Some(M3::Live) => Err("off | log: E1 is LOG ONLY in this build, no sale of ours is changed".into()), Some(_) => Ok(()), None => Err("off | log".into()) },
        K_ONE | K_BOTH | K_MAX => { num(0.001, 5.0)?; if lam(x) > cap { return Err(format!("above the per-buy cap {:.3} SOL", sol(cap))); } Ok(()) }
        K_ONEL => num(0.001, 5.0),
        K_ARMS => arms_of(x).map(|_| ()).ok_or_else(|| "a list of \"T2\", \"RA\"".into()),
        K_LOSS => num(0.001, 10.0),
        K_FILLS => int(1, 10_000),
        K_EN => int(1, 100),
        K_EB => num(0.0, 3.0),
        K_EA => num(0.0, 3.0),
        K_EH => num(1.5, 20.0),
        _ => num(0.02, 0.9),
    }
}
fn lam(x: &serde_json::Value) -> u64 { (x.as_f64().unwrap_or(0.0) * 1e9).round() as u64 }
/// the control file's keys of this part (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8], cap: u64) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mut vals: Vec<(&'static str, Kv<serde_json::Value>)> = KEYS.iter().map(|k| (*k, match o.get(*k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match check(k, x, cap) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.to_string(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } },
    })).collect();
    // a size above the part's own cap is a mistake, not a wish: refused, not cut
    let max = match &vals[3].1 { Kv::Val(x) => Some(lam(x)), Kv::Absent => Some(Keys::default().max), Kv::Bad => None };
    if let Some(max) = max {
        for i in [1, 2] {
            let Kv::Val(x) = &vals[i].1 else { continue };
            if lam(x) > max { errs.push((vals[i].0.to_string(), format!("\"{}\": {x} (above \"{K_MAX}\" {:.3})", vals[i].0, sol(max)))); vals[i].1 = Kv::Bad; }
        }
    }
    for k in o.keys() { if (k.starts_with("flag_") || k.starts_with("flagsize") || k.starts_with("e1_")) && !KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown FLAG SIZE / E1 key"))); } }
    let any = !errs.is_empty() || o.keys().any(|k| KEYS.contains(&k.as_str()));
    Ok(Ctl { vals, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- what the sender reads
/// why no flag is known at all (0: they are)
pub const STATE: [&str; 8] = ["ok", "sr1_off", "model_loading", "model_no_tables", "model_no_date", "model_old", "records_closed", "off"];
const S_OK: u8 = 0; const S_SR1: u8 = 1; const S_REC: u8 = 6; const S_OFF: u8 = 7;
/// the slot's numbers of one window
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fl { pub cls: Cls, /// SEER's score (NaN: none / not a candidate), its slot (0: none), the record strength
    pub score: f64, pub st: u64, pub str_: f64 }
const NS: usize = 8;
#[derive(Debug, Default)]
struct Cell { /// how often it was written (odd: a write is under way)
    q: AtomicU64, s: AtomicU64, v: [AtomicU64; 4] }
#[derive(Debug, Default)]
struct Slab { id: AtomicU64, c: [Cell; NS] }
/// windows at once (their ended ones stay END_KEEP)
pub const NW: usize = 256;
pub struct Fs98Sh { mode: AtomicU8, arms: AtomicU8, state: AtomicU8, one: AtomicU64, both: AtomicU64, max: AtomicU64, one_log: AtomicU64, cap: AtomicU64, w: Box<[Slab]>, hi: AtomicUsize,
    /// the sender's notes (before each try is registered); the realized task's results
    pub tx: crossbeam_channel::Sender<T98>, pub rx: crossbeam_channel::Receiver<T98>, pub rz_tx: crossbeam_channel::Sender<(T98, i64)>, pub rz_rx: crossbeam_channel::Receiver<(T98, i64)>,
    /// a followed fill's results from its task
    pub al_tx: crossbeam_channel::Sender<After>, pub al_rx: crossbeam_channel::Receiver<After> }
impl Default for Fs98Sh {
    fn default() -> Fs98Sh {
        let (tx, rx) = crossbeam_channel::unbounded(); let (rz_tx, rz_rx) = crossbeam_channel::unbounded(); let (al_tx, al_rx) = crossbeam_channel::unbounded();
        Fs98Sh { mode: AtomicU8::new(0), arms: AtomicU8::new(0), state: AtomicU8::new(S_OFF), one: AtomicU64::new(0), both: AtomicU64::new(0), max: AtomicU64::new(0), one_log: AtomicU64::new(0), cap: AtomicU64::new(0),
            w: (0..NW).map(|_| Slab::default()).collect(), hi: AtomicUsize::new(0), tx, rx, rz_tx, rz_rx, al_tx, al_rx }
    }
}
/// one try of a T2 / RE-ARM window as this part saw it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct T98 { pub w: u64, pub n: u32, pub slot: u64, pub ra: bool, pub f: Fl, /// today's size, what the rule wants, what the try spends (lamports)
    pub base: u64, pub want: u64, pub used: u64, /// one flag and no "flag_size_one": the size that is only written down (0: none)
    pub one_at: u64, /// "" the rule's size is used (or equal to today's)
    pub why: &'static str }
fn r6(x: f64) -> serde_json::Value { if x.is_finite() { serde_json::json!((x * 1e6).round() / 1e6) } else { serde_json::Value::Null } }
fn r3(x: f64) -> f64 { (x * 1e3).round() / 1e3 }
impl T98 {
    pub fn big(&self) -> bool { self.used > self.base }
    pub fn json(&self) -> serde_json::Value {
        let mut j = serde_json::json!({"cls": self.f.cls.s(), "slot": self.slot, "score": r6(self.f.score), "st": self.f.st, "str": r6(self.f.str_), "base": self.base, "want": self.want, "used": self.used});
        if self.one_at > 0 { j["one_at"] = self.one_at.into(); }
        if !self.why.is_empty() { j["why"] = self.why.into(); }
        j
    }
}
impl Fs98Sh {
    #[inline]
    pub fn on(&self) -> bool { self.mode.load(Ordering::Relaxed) != 0 }
    fn find(&self, id: u64) -> Option<&Slab> { let n = self.hi.load(Ordering::Acquire).min(NW); self.w[..n].iter().find(|x| x.id.load(Ordering::Acquire) == id) }
    /// a window the sender will see soon (false: no room: its tries go out at today's size)
    pub fn put(&self, id: u64) -> bool {
        let Some(i) = self.w.iter().position(|x| x.id.load(Ordering::Relaxed) == 0) else { return false };
        for c in &self.w[i].c { c.s.store(0, Ordering::Release); }
        self.w[i].id.store(id, Ordering::Release);
        self.hi.fetch_max(i + 1, Ordering::AcqRel);
        true
    }
    fn free(&self, id: u64) { if let Some(x) = self.find(id) { x.id.store(0, Ordering::Release); } }
    fn clear(&self) { for x in self.w.iter() { x.id.store(0, Ordering::Release); } }
    /// the flags of `slot` for window `id` (the main loop is the only writer)
    pub fn set(&self, id: u64, slot: u64, f: &Fl) {
        let Some(x) = self.find(id) else { return };
        let c = &x.c[(slot % NS as u64) as usize];
        let v = [f.cls as u64, f.score.to_bits(), f.st, f.str_.to_bits()];
        // (unchanged numbers are not written again: the sender never meets a half-written cell for nothing)
        if c.s.load(Ordering::Relaxed) == slot && c.v.iter().zip(v).all(|(a, b)| a.load(Ordering::Relaxed) == b) { return; }
        c.q.fetch_add(1, Ordering::SeqCst);
        c.s.store(slot, Ordering::SeqCst);
        for (a, b) in c.v.iter().zip(v) { a.store(b, Ordering::SeqCst); }
        c.q.fetch_add(1, Ordering::SeqCst);
    }
    pub fn get(&self, id: u64, slot: u64) -> Option<Fl> {
        let x = self.find(id)?;
        let c = &x.c[(slot % NS as u64) as usize];
        // (the main loop may be writing this very cell: a few nanoseconds)
        for _ in 0..64 {
            let q = c.q.load(Ordering::SeqCst);
            if q % 2 == 1 { std::hint::spin_loop(); continue; }
            let s = c.s.load(Ordering::SeqCst);
            let g = |i: usize| c.v[i].load(Ordering::SeqCst);
            let f = (g(0), f64::from_bits(g(1)), g(2), f64::from_bits(g(3)));
            if c.q.load(Ordering::SeqCst) != q { continue; }
            if s != slot || x.id.load(Ordering::SeqCst) != id { return None; }
            return Cls::from_u(f.0).map(|cls| Fl { cls, score: f.1, st: f.2, str_: f.3 });
        }
        None
    }
    fn sizes(&self) -> Sizes { let g = |a: &AtomicU64| a.load(Ordering::Relaxed); Sizes { one: Some(g(&self.one)).filter(|x| *x > 0), both: g(&self.both), max: g(&self.max), cap: g(&self.cap) } }
    /// ONE DUE TRY of a T2 / RE-ARM window (None: the part off, a window it does not know): its class, the size it gets. `base`: today's; `room`: the
    /// balance holds that spend (asked only for a bigger one)
    pub fn judge(&self, id: u64, n: u32, slot: u64, ra: bool, base: u64, room: impl Fn(u64) -> bool) -> Option<T98> {
        let mode = self.mode.load(Ordering::Acquire);
        if mode == 0 { return None; }
        self.find(id)?;
        let st = self.state.load(Ordering::Acquire);
        let got = if st == S_OK { self.get(id, slot) } else { None };
        let f = got.unwrap_or(Fl { cls: Cls::Na, score: f64::NAN, st: 0, str_: f64::NAN });
        let z = self.sizes();
        let mut t = T98 { w: id, n, slot, ra, f, base, want: base, used: base, one_at: 0, why: if st != S_OK { STATE[st as usize % STATE.len()] } else if got.is_none() { "no_state" } else if f.cls == Cls::Na { "untracked" } else { "" } };
        if f.cls.one() && z.one.is_none() { t.one_at = Some(z.top(base, self.one_log.load(Ordering::Relaxed))).filter(|x| *x > base).unwrap_or(0); }
        if self.arms.load(Ordering::Relaxed) & (1 << ra as u8) == 0 { if f.cls.flagged() { t.why = "arm"; } return Some(t); }
        t.want = z.want(base, f.cls);
        if t.want > base { if mode != 2 { t.why = "log"; } else if room(t.want) { t.used = t.want; } else { t.why = "balance"; } }
        Some(t)
    }
}
/// the balance holds a buy of `spend` (send_gate's own rule: 0 = not read yet)
pub fn room(spend: u64) -> bool { let b = ACCT.bal.load(Ordering::SeqCst); b == 0 || b >= spend + 30_000_000 + ACCT.reserved.load(Ordering::SeqCst) }

// ---------------------------------------------------------------------------------------------------------------- the main loop's state
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tot { pub tries: u64, pub failed: u64, pub fee: u64, pub fills: u64, pub spend: u64, pub rz_n: u64, pub rz_spend: u64, pub wins: u64, pub pnl: i64 }
impl Tot {
    fn json(&self) -> serde_json::Value { serde_json::json!({"tries": self.tries, "failed": self.failed, "fee": self.fee, "fills": self.fills, "spend": self.spend, "rz_n": self.rz_n, "rz_spend": self.rz_spend, "wins": self.wins, "pnl": self.pnl}) }
}
/// sums of replayed differences (lamports): plain / cautious
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum { pub n: u64, pub plain: f64, pub cautious: f64, /// of squares, SOL (the mean's error)
    pub p2: f64, pub c2: f64 }
impl Sum {
    pub fn add(&mut self, p: f64, c: f64) { self.n += 1; self.plain += p; self.cautious += c; self.p2 += (p / 1e9).powi(2); self.c2 += (c / 1e9).powi(2); }
    pub fn json(&self) -> serde_json::Value {
        let n = self.n.max(1) as f64;
        let se = |s: f64, s2: f64| if self.n < 2 { serde_json::Value::Null } else { let m = s / 1e9 / n; r6((((s2 / n - m * m).max(0.0)) / (n - 1.0)).sqrt()) };
        serde_json::json!({"n": self.n, "plain": r6(self.plain / 1e9), "cautious": r6(self.cautious / 1e9), "plain_mean": r6(self.plain / 1e9 / n), "cautious_mean": r6(self.cautious / 1e9 / n), "plain_se": se(self.plain, self.p2), "cautious_se": se(self.cautious, self.c2)})
    }
}
/// what a followed fill's task sends back: which sums it joins
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct After { pub ra: bool, pub cls: Cls, pub alt: Option<(f64, f64)>, pub big: bool, /// (E1's rule holds: 4+ beside us on a flagged fill; plain, cautious)
    pub e1: Option<(bool, f64, f64)>, pub us: f32 }
struct Win { mint: Pk, ra: bool }
/// one fill of ours until its trades are over
struct Follow { t: T98, mint: Pk, at: (u64, u32), spend: u64, why: String, trades: Vec<pl::Trade>, cut: bool }
#[derive(Default)]
pub struct Fs98 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    first_done: bool, pub k: Keys, /// in force
    pub eff: M3x, pub held: bool, pub budget: Option<&'static str>, pub used: bool,
    wins: FxHashMap<u64, Win>, wins_q: VecDeque<u64>, open: Vec<(u64, Pk)>, ended: VecDeque<(u64, Instant)>,
    clock: (u64, u64), state: u8, said: Option<u8>, mult_said: bool,
    tries: FxHashMap<(u64, u32), T98>, tries_q: VecDeque<(u64, u32)>, done: FxHashMap<u64, T98>,
    /// [T2, RE-ARM] x class x [today's size, enlarged]
    pub by: [[[Tot; 2]; 5]; 2], /// enlarged fills and their realized sum over the run
    pub big_n: u64, pub big_pnl: i64, /// a slot's highest place seen + 1
    ln: Vec<(u64, u32)>, /// the last slots' trades of every token (a fill needs those before it)
    recent: VecDeque<pl::Trade>, fol: Vec<Follow>, fol_clock: u64,
    /// [T2, RE-ARM] x class: the other size's difference; E1: [the rule holds, all the others]
    pub alt: [[Sum; 5]; 2], pub e1: [Sum; 2], pub e1_no: BTreeMap<&'static str, u64>,
    full: u64, late: u64, status_at: Option<Instant>, on_at: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the main loop's work per slot, the followed fills' tasks (microseconds)
    pub us: Ring, us_task: Ring, us_over: Ring,
}
use std::collections::BTreeMap;
/// M3 with a default
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3x(pub M3);
impl Default for M3x { fn default() -> M3x { M3x(M3::Off) } }

impl PsLive {
    pub(super) fn fs98_start(&mut self) {
        self.bh90.fs98 = Fs98 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.fs98_ctl_check(true);
    }
    /// another part reads the control file now: this part's keys of the same edit first (a changed file only)
    pub(super) fn fs98_ctl_now(&mut self) { if let Some(c) = self.bh90.fs98.ctl.as_mut() { if let Some(t) = Instant::now().checked_sub(CTL_EVERY) { c.2 = t; } self.fs98_ctl_check(false); } }
    fn fs98_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.fs98.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.fs98.ctl.as_mut() { c.2 = Instant::now(); }
        if force || mt != mt0 {
            if let Some(c) = self.bh90.fs98.ctl.as_mut() { c.1 = mt; }
            let cap = self.cfg.size_cap;
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", cap), Err(e) => Err(e.to_string()) };
            self.fs98_apply(got, &path);
        }
    }
    fn fs98_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip98").is_none() { r["dip98"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn fs98_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.bh90.fs98.first_done;
        self.bh90.fs98.first_done = true;
        let old = self.bh90.fs98.k.clone();
        let mut k = Keys::default();
        for (key, v) in &c.vals {
            let (x, keep) = match v { Kv::Absent => continue, Kv::Val(x) => (Some(x), false), Kv::Bad => (None, true) };
            macro_rules! put { ($f:ident, $e:expr) => { if keep { k.$f = old.$f; } else { let x = x.unwrap(); k.$f = $e(x); } } }
            let f = |x: &serde_json::Value| x.as_f64().unwrap();
            let u = |x: &serde_json::Value| x.as_u64().unwrap();
            let m = |x: &serde_json::Value| M3::parse(x.as_str().unwrap()).unwrap();
            match *key {
                K_MODE => put!(mode, m), K_ONE => put!(one, |x| Some(lam(x))), K_BOTH => put!(both, lam), K_MAX => put!(max, lam), K_ARMS => put!(arms, |x| arms_of(x).unwrap()),
                K_LOSS => put!(loss, lam), K_FILLS => put!(fills, u), K_ONEL => put!(one_log, lam), K_E1 => put!(e1, m), K_EN => put!(e1_n, u), K_EB => put!(e1_b, f), K_EA => put!(e1_a, f), K_EH => put!(e1_h, f), _ => put!(e1_s, f),
            }
        }
        if c.any && (k.mode != M3::Off || k.e1 != M3::Off || !c.errs.is_empty()) { self.bh90.fs98.used = true; }
        if !self.bh90.fs98.used { self.bh90.fs98.k = k; return; }
        for (key, e) in &c.errs {
            self.bh90.fs98.ctl_errors += 1;
            self.fs98_out(false, serde_json::json!({"key": key, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip98: \"{key}\" REFUSED ({e}): the old value stays"));
        }
        // THE FIRST-READ HOLD
        if first && k.mode == M3::Live { self.bh90.fs98.held = true; }
        if k.mode != M3::Live { self.bh90.fs98.held = false; self.bh90.fs98.budget = None; }
        let mult = old.mode == M3::Live || k.mode == M3::Live;
        let same = k == old;
        self.bh90.fs98.k = k;
        if first && self.bh90.fs98.held {
            self.fs98_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip98: \"{K_MODE}\" is HELD (live at the first read): it stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        self.fs98_effect(path, !same);
        // "rec_size_mult" is off the table while the file asks for "live" (and back when it no longer does)
        if mult { self.rec91_effect(path); }
        self.fs98_mult_say();
    }
    /// does the control file ask for flags at all ("sr1"'s part BOTH runs then, whatever its own keys say)
    pub(super) fn fs98_asks(&self) -> bool { self.bh90.fs98.k.mode != M3::Off }
    /// "live" in the file, held or not: no "rec_size_mult"
    pub(super) fn fs98_no_mult(&self) -> bool { self.bh90.fs98.k.mode == M3::Live }
    fn fs98_mult_say(&mut self) {
        let m = self.bh90.rec.k.mult;
        let on = self.fs98_no_mult() && m > 1.0;
        if on && !self.bh90.fs98.mult_said { self.line(format!("  *** {NAME}: \"rec_size_mult\" {m} IS IGNORED while \"{K_MODE}\" asks for live (the two are never multiplied; also while it is held at log) ***")); }
        self.bh90.fs98.mult_said = on;
    }
    fn fs98_mode(&self) -> M3 { let g = &self.bh90.fs98; if g.k.mode == M3::Live && (g.held || g.budget.is_some()) { M3::Log } else { g.k.mode } }
    /// a fill's trades are followed after it (the other size, E1)
    fn fs98_follows(&self) -> bool { let g = &self.bh90.fs98; g.eff.0 != M3::Off || g.k.e1 != M3::Off }
    fn fs98_effect(&mut self, path: &str, changed: bool) {
        let mode = self.fs98_mode();
        let was = std::mem::replace(&mut self.bh90.fs98.eff, M3x(mode)).0;
        let cap = self.cfg.size_cap;
        let (g, s) = (&self.bh90.fs98, &self.sh.f47.fs98);
        let k = &g.k;
        for (a, v) in [(&s.one, k.one.unwrap_or(0)), (&s.both, k.both), (&s.max, k.max), (&s.one_log, k.one_log), (&s.cap, cap)] { a.store(v, Ordering::Relaxed); }
        s.arms.store(k.arms, Ordering::Relaxed);
        s.mode.store(match mode { M3::Off => 0, M3::Log => 1, M3::Live => 2 }, Ordering::Release);
        if mode == M3::Off && was != M3::Off { s.clear(); let g = &mut self.bh90.fs98; g.open.clear(); g.ended.clear(); }
        if mode != M3::Off && was == M3::Off { self.bh90.fs98.on_at = Some(Instant::now()); self.bh90.fs98.status_at = Some(Instant::now()); self.bh90.fs98.said = None; }
        // BOTH's part must run (SEER's keys are read again: this part's mode is one of the reasons to run it)
        if mode != M3::Off && self.sr1.core.is_some() && self.sr1.b.core.is_none() || mode != M3::Off && self.sr1_mode() != M3::Off && !self.sr1.b.on { self.sr1_ctl_check(true); }
        // (when this one goes off BOTH's part runs on until "sr1" is off: dip93's own rule)
        self.fs98_state();
        if !changed && was == mode { return; }
        self.bh90.fs98.ctl_changes += 1;
        let m = self.fs98_meaning();
        let j = serde_json::json!({"dip98": self.bh90.fs98.k.json(), "mode": mode.s(), "was": was.s(), "path": path});
        self.fs98_out(true, j, format!("  PRESEND LIVE LEDGER MODES dip98: {m} ({path})"));
        if mode == M3::Live && was != M3::Live {
            let k = &self.bh90.fs98.k;
            self.line(format!("  *** {NAME} LIVE: {} tries signed in a slot with BOTH flags spend {:.3} SOL, with one flag {}; at most {:.3} SOL a buy ***", arms_json(k.arms), sol(k.both.min(k.max).min(cap)),
                k.one.map_or("today's size".to_string(), |x| format!("{:.3} SOL", sol(x.min(k.max).min(cap)))), sol(k.max.min(cap))));
        }
    }
    fn fs98_meaning(&self) -> String {
        let (g, cap) = (&self.bh90.fs98, self.cfg.size_cap);
        let k = &g.k;
        let how = match g.eff.0 { M3::Off => "OFF: every try at today's size".to_string(), M3::Log => "LOG: every try at today's size, its flags written down".to_string(), M3::Live => "LIVE".to_string() };
        let top = if cap < k.max { format!(" (the run's per-buy cap {:.3} is lower)", sol(cap)) } else { String::new() };
        format!("{NAME} {how}{}{} | both flags {:.3} SOL, one flag {}, at most {:.3}{top}, arms {}; back to log at {:.3} SOL lost or {} enlarged fills | E1 exit {}", if g.held { " [live HELD]" } else { "" }, g.budget.map(|b| format!(" [{b} reached: held at log]")).unwrap_or_default(),
            sol(k.both), k.one.map_or(format!("today's size ({:.3} written down)", sol(k.one_log)), |x| format!("{:.3} SOL", sol(x))), sol(k.max), arms_json(k.arms), sol(k.loss), k.fills, format!("{}{}", k.e1.s().to_uppercase(), if k.e1 != M3::Off && g.eff.0 == M3::Off { format!(" (no flags without \"{K_MODE}\": only the buyers beside us are counted)") } else { String::new() }))
    }
    /// are the flags known (said aloud when that changes)
    fn fs98_state(&mut self) {
        if self.bh90.fs98.eff.0 == M3::Off { self.sh.f47.fs98.state.store(S_OFF, Ordering::Release); return; }
        let st = if self.sr1_mode() == M3::Off || self.sr1.b.core.is_none() { S_SR1 }
            else if let Some(h) = self.sr1.b.hold { match h { "loading" => 2, "no_tables" => 3, "model_no_date" => 4, _ => 5 } }
            else if self.sh.f47.rec.open(arbx::fast::mono_ns()) { S_REC } else { S_OK };
        self.bh90.fs98.state = st;
        self.sh.f47.fs98.state.store(st, Ordering::Release);
        // (the first moments of a start: nothing is loaded yet)
        if self.bh90.fs98.said == Some(st) || (self.bh90.fs98.said.is_none() && st != S_OK && st != S_SR1 && self.bh90.fs98.on_at.is_some_and(|t| t.elapsed() < Duration::from_secs(30))) { return; }
        let was = self.bh90.fs98.said.replace(st);
        self.rec(serde_json::json!({"ev": "flag_size_state", "state": STATE[st as usize], "was": was.map(|x| STATE[x as usize]), "mode": self.bh90.fs98.eff.0.s(), "t": arbx::feeds::clock::now_ns()}));
        self.line(match st {
            S_OK => format!("  {NAME}: the flags are known (the model and the records are fresh)"),
            S_SR1 => format!("  *** {NAME}: NO FLAGS: \"sr1\" is off (its model gives the flags: write \"sr1\": \"log\" with the day's model): every try at today's size ***"),
            _ => format!("  *** {NAME}: NO FLAGS ({}): every try at today's size until that is over ***", STATE[st as usize]),
        });
    }

    // ---- the windows ----
    /// a T2 / RE-ARM window, before the sender can see it (one branch without the keys)
    pub(super) fn fs98_reg(&mut self, id: u64, ra: bool, mint: Pk) {
        let mut gone = Vec::new();
        let g = &mut self.bh90.fs98;
        g.wins.insert(id, Win { mint, ra });
        g.wins_q.push_back(id);
        while g.wins_q.len() > KEEP_WINS { if let Some(o) = g.wins_q.pop_front() { g.wins.remove(&o); g.done.remove(&o); gone.push(o); } }
        for o in gone { self.bh90.rec.spend.remove(&o); }
        if self.bh90.fs98.eff.0 == M3::Off { return; }
        if !self.sh.f47.fs98.put(id) { self.bh90.fs98.full += 1; return; }
        self.bh90.fs98.open.push((id, mint));
        // the slots BOTH has looked at already; the rest at the end of this transaction
        self.fs98_flags(Some(id));
    }
    pub(super) fn fs98_is_win(&self, id: u64) -> bool { self.bh90.fs98.wins.contains_key(&id) }
    pub(super) fn fs98_end(&mut self, id: u64) {
        let g = &mut self.bh90.fs98;
        let Some(i) = g.open.iter().position(|x| x.0 == id) else { return };
        g.open.swap_remove(i);
        g.ended.push_back((id, Instant::now()));
    }
    /// AT THE END OF sr1_exec, behind BOTH's looks: the flags of our slot and the next one, when either clock moved
    pub(super) fn fs98_exec(&mut self) {
        let ck = self.sr1.b.clock;
        if ck == self.bh90.fs98.clock { return; }
        self.bh90.fs98.clock = ck;
        let t0 = Instant::now();
        self.fs98_state();
        if !self.bh90.fs98.open.is_empty() { self.fs98_flags(None); self.bh90.fs98.us.add(t0.elapsed().as_nanos() as f32 / 1e3); }
    }
    /// the cells of one window / of every open one, for the slots BOTH has looked at
    fn fs98_flags(&mut self, only: Option<u64>) {
        if self.bh90.fs98.state != S_OK { return; }
        let (sc, c) = self.sr1.b.clock;
        for (id, m) in &self.bh90.fs98.open {
            if only.is_some_and(|x| x != *id) { continue; }
            for l in [c, c + 1] { if l != 0 && sc + 1 >= l { if let Some(f) = self.fs98_of(m, l) { self.sh.f47.fs98.set(*id, l, &f); } } }
        }
    }
    /// the flags of token `m` in slot `l` (None: BOTH does not run)
    pub(super) fn fs98_of(&self, m: &Pk, l: u64) -> Option<Fl> {
        let (b, core, book) = (&self.sr1.b, self.sr1.core.as_ref()?, self.bh90.rec.book.as_ref()?);
        let bc = b.core.as_ref()?;
        let Some(t) = core.tail(m) else { return Some(Fl { cls: Cls::Na, score: f64::NAN, st: 0, str_: f64::NAN }) };
        let r = book.read(m, l);
        let (st, score, s2) = bc.ruling(m, l).unwrap_or((0, f64::NAN, false));
        let alive = l.saturating_sub(t.slot) <= b.p.idle && t.vsol < b.p.vmax;
        let rec = alive && b.p.rec_on(&r) && bc.rec_slots_at(m, l) <= b.p.max_slots;
        Some(Fl { cls: Cls::of(s2, rec), score, st, str_: b.p.strength(&r) })
    }

    // ---- the accounting ----
    pub(super) fn fs98_drain(&mut self) {
        while let Ok(t) = self.sh.f47.fs98.rx.try_recv() {
            let g = &mut self.bh90.fs98;
            g.by[t.ra as usize][t.f.cls as usize][t.big() as usize].tries += 1;
            if g.tries.insert((t.w, t.n), t).is_none() { g.tries_q.push_back((t.w, t.n)); }
            while g.tries_q.len() > KEEP_TRIES { if let Some(o) = g.tries_q.pop_front() { g.tries.remove(&o); } }
        }
    }
    fn fs98_try(&self, w: u64, n: u32) -> Option<T98> { self.bh90.fs98.tries.get(&(w, n)).copied() }
    /// a try registered: a bigger spend is what the window may cost (dip91's map: w_spend reads it)
    pub(super) fn fs98_att(&mut self, a: &Att) {
        if !self.fs98_is_win(a.w) || a.x46.spend <= self.w_spend(a.w) { return; }
        self.bh90.rec.spend.insert(a.w, a.x46.spend);
    }
    pub(super) fn fs98_failed(&mut self, w: u64, n: u32, fee: u64) {
        let Some(t) = self.fs98_try(w, n) else { return };
        let x = &mut self.bh90.fs98.by[t.ra as usize][t.f.cls as usize][t.big() as usize];
        x.failed += 1; x.fee += fee;
    }
    /// A RECORD OF THE MAIN LOOP (rec())
    pub(super) fn fs98_rec(&mut self, v: &mut serde_json::Value) {
        let fill = match v["ev"].as_str() { Some("presend_live_fill") => true, Some("presend_live_exit") => false, _ => return };
        let Some(w) = v["w"].as_u64().filter(|w| self.fs98_is_win(*w)) else { return };
        if !fill {
            if let Some(t) = self.bh90.fs98.done.get(&w) { v["fsz"] = t.json(); }
            let why = v["why"].as_str().unwrap_or("").to_string();
            if let Some(f) = self.bh90.fs98.fol.iter_mut().find(|f| f.t.w == w && f.why.is_empty()) { f.why = why; }
            return;
        }
        let Some(n) = v["n"].as_u64() else { return };
        let ra = self.bh90.fs98.wins.get(&w).is_some_and(|x| x.ra);
        let spend = v["spend"].as_u64();
        let t = self.fs98_try(w, n as u32);
        if let Some(t) = t {
            v["fsz"] = t.json();
            // (a T2 fill record names its size only when it is not the start's)
            if t.used != t.base { v["spend"] = t.used.into(); }
            let g = &mut self.bh90.fs98;
            let x = &mut g.by[t.ra as usize][t.f.cls as usize][t.big() as usize];
            x.fills += 1; x.spend += t.used;
            g.done.insert(w, t);
            if t.big() { g.big_n += 1; self.fs98_budget(); }
        }
        if !self.fs98_follows() { return; }
        let (Some(slot), Some(idx), Some(mint)) = (v["slot"].as_u64(), v["idx"].as_u64(), self.bh90.fs98.wins.get(&w).map(|x| x.mint)) else { return };
        // (without this part's sizes no try is noted: E1 alone runs on fills of no class)
        let s = spend.unwrap_or_else(|| self.w_spend(w));
        let t = t.unwrap_or(T98 { w, n: n as u32, slot, ra, f: Fl { cls: Cls::Na, score: f64::NAN, st: 0, str_: f64::NAN }, base: s, want: s, used: s, one_at: 0, why: "no_try" });
        let trades = self.bh90.fs98.recent.iter().filter(|x| x.mint == mint && x.s + 4 >= slot).cloned().collect();
        self.bh90.fs98.fol.push(Follow { t, mint, at: (slot, idx as u32), spend: t.used, why: String::new(), trades, cut: false });
    }
    pub(super) fn fs98_done(&self, w: u64) -> Option<T98> { self.bh90.fs98.done.get(&w).copied() }
    fn fs98_rz(&mut self) {
        let mut any = false;
        while let Ok((t, pnl)) = self.sh.f47.fs98.rz_rx.try_recv() {
            let g = &mut self.bh90.fs98;
            let x = &mut g.by[t.ra as usize][t.f.cls as usize][t.big() as usize];
            x.rz_n += 1; x.rz_spend += t.used; x.wins += (pnl > 0) as u64; x.pnl += pnl;
            if t.big() { g.big_pnl += pnl; any = true; }
        }
        if any { self.fs98_budget(); }
        while let Ok(a) = self.sh.f47.fs98.al_rx.try_recv() {
            let g = &mut self.bh90.fs98;
            if let Some((p, c)) = a.alt { g.alt[a.ra as usize][a.cls as usize].add(p, c); }
            if let Some((hit, p, c)) = a.e1 { g.e1[!hit as usize].add(p, c); }
            g.us_task.add(a.us);
        }
    }
    /// THE PART'S OWN STOPS (live only): reached = back to log, held there
    fn fs98_budget(&mut self) {
        let g = &self.bh90.fs98;
        if g.eff.0 != M3::Live { return; }
        let (why, what) = if -g.big_pnl >= g.k.loss as i64 { (K_LOSS, format!("enlarged fills realized {:+.4} SOL, the cap is -{:.4}", g.big_pnl as f64 / 1e9, sol(g.k.loss))) }
            else if g.big_n >= g.k.fills { (K_FILLS, format!("{} enlarged fills, the cap is {}", g.big_n, g.k.fills)) } else { return };
        self.bh90.fs98.budget = Some(why);
        self.rec(serde_json::json!({"ev": "flag_size_budget", "why": why, "what": what, "fills": self.bh90.fs98.big_n, "pnl": self.bh90.fs98.big_pnl, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  *** {NAME} STOP REACHED ({why}: {what}): \"{K_MODE}\" back to LOG, every try at today's size again; to resume write \"log\", then \"live\" ***"));
        self.alert(arbx::alerts::Level::Warning, "dip_flag_size_budget", why, "⏸️", "FLAG SIZE back to LOG: its own stop was reached", arbx::alerts::format::Body::new().kv("stop", why.to_string()).kv("what", what));
        self.fs98_effect("budget", false);
    }

    // ---- a fill's trades after it: the other size, E1 ----
    /// an executed transaction's place (on_exec, one branch without the keys)
    #[inline]
    pub(super) fn fs98_seen(&mut self, slot: u64, idx: u32) {
        let g = &mut self.bh90.fs98;
        if g.ln.is_empty() { g.ln = vec![(0, 0); LN]; }
        let x = &mut g.ln[slot as usize % LN];
        if x.0 != slot { *x = (slot, 0); }
        x.1 = x.1.max(idx + 1);
        if !g.fol.is_empty() && slot > g.fol_clock { g.fol_clock = slot; self.fs98_due(slot); }
    }
    #[inline]
    pub(super) fn fs98_trade(&mut self, t: &pl::Trade) {
        if !self.fs98_follows() { return; }
        let g = &mut self.bh90.fs98;
        while g.recent.len() >= RECENT || g.recent.front().is_some_and(|x| x.s + 4 < t.s) { g.recent.pop_front(); }
        g.recent.push_back(t.clone());
        for f in self.bh90.fs98.fol.iter_mut().filter(|f| f.mint == t.mint) { if f.trades.len() < E1_TRADES { f.trades.push(t.clone()); } else { f.cut = true; } }
    }
    fn fs98_due(&mut self, slot: u64) {
        let (h, user) = (self.bh90.fs98.k.e1_h, self.user);
        let after = (h.ceil() as u64).max(5) + 1;
        let mut i = 0;
        while i < self.bh90.fs98.fol.len() {
            let f = &self.bh90.fs98.fol[i];
            let sale = f.trades.iter().filter(|t| t.user == user && !t.buy && (t.s, t.i) > f.at).map(|t| t.s).max();
            let due = match sale { Some(s) => slot > s + after, None => slot > f.at.0 + E1_GIVE_UP };
            if !due { i += 1; continue; }
            let f = self.bh90.fs98.fol.remove(i);
            let t0 = Instant::now();
            self.fs98_after(f);
            self.bh90.fs98.us_over.add(t0.elapsed().as_nanos() as f32 / 1e3);
        }
    }
    /// the fill is over: its path, then the replays on a task (never on this loop)
    fn fs98_after(&mut self, f: Follow) {
        let g = &self.bh90.fs98;
        let e1 = g.k.e1 != M3::Off;
        let ln = |s: u64| g.ln.get(s as usize % LN).filter(|x| x.0 == s).map(|x| x.1);
        let k = AfterK { n: g.k.e1_n, before: g.k.e1_b, after: g.k.e1_a, hold: g.k.e1_h, stop: g.k.e1_s };
        let alt = if f.t.big() { f.t.base } else if f.t.want > f.t.base { f.t.want } else { f.t.one_at };
        match path_of(&f, &self.user, &ln, &k) {
            Err(why) => {
                // (each of the two says it for itself; the other one's key off = nothing)
                for (on, ev) in [(alt > 0 && alt != f.spend, "flag_size_alt"), (e1, "e1_exit")] { if on {
                    self.rec(serde_json::json!({"ev": ev, "w": f.t.w, "kind": if f.t.ra { "rearm" } else { "T2" }, "mint": b58(&f.mint), "slot": f.at.0, "idx": f.at.1, "cls": f.t.f.cls.s(), "spend": f.spend, "no": why, "t": arbx::feeds::clock::now_ns()}));
                } }
                if e1 { *self.bh90.fs98.e1_no.entry(why).or_default() += 1; }
            }
            Ok(p) => {
                let (out, tx) = (self.out.clone(), self.sh.f47.fs98.al_tx.clone());
                let job = move || {
                    let t0 = Instant::now();
                    let (recs, mut a) = after_recs(&f, &p, &k, alt, e1);
                    a.us = t0.elapsed().as_nanos() as f32 / 1e3;
                    for r in recs { let _ = out.send(Out::Rec(r)); }
                    let _ = tx.send(a);
                };
                match tokio::runtime::Handle::try_current() { Ok(h) => { h.spawn(async move { job() }); } Err(_) => job() }
            }
        }
    }

    // ---- the tick, the status ----
    pub(super) fn fs98_tick(&mut self) {
        if self.bh90.fs98.ctl.is_some() { self.fs98_ctl_check(false); }
        if !self.bh90.fs98.used { return; }
        while self.bh90.fs98.ended.front().is_some_and(|e| e.1.elapsed() >= END_KEEP) { if let Some((id, _)) = self.bh90.fs98.ended.pop_front() { self.sh.f47.fs98.free(id); } }
        self.fs98_drain();
        self.fs98_rz();
        self.fs98_state();
        self.fs98_mult_say();
        if (self.bh90.fs98.eff.0 != M3::Off || self.bh90.fs98.k.e1 != M3::Off) && self.bh90.fs98.status_at.is_none_or(|t| t.elapsed() >= STATUS_EVERY) { self.bh90.fs98.status_at = Some(Instant::now()); self.fs98_status_rec(); }
    }
    pub(super) fn fs98_json(&self) -> serde_json::Value {
        let g = &self.bh90.fs98;
        let mut j = serde_json::json!({"mode": g.eff.0.s(), "asked": g.k.json(), "held": g.held, "budget": g.budget, "state": STATE[if g.eff.0 == M3::Off { S_OFF } else { g.state } as usize], "cap": sol(self.cfg.size_cap),
            "big": {"fills": g.big_n, "pnl": g.big_pnl}, "windows": g.open.len(), "no_room": g.full, "errors": g.ctl_errors, "changes": g.ctl_changes, "us_slot": g.us.pct(), "us_task": g.us_task.pct(), "us_over": g.us_over.pct()});
        for (a, nm) in ["t2", "ra"].iter().enumerate() {
            let mut o = serde_json::json!({});
            for (c, cn) in CLS.iter().enumerate() { for (b, bn) in ["base", "big"].iter().enumerate() { if g.by[a][c][b] != Tot::default() { o[*cn][*bn] = g.by[a][c][b].json(); } } if g.alt[a][c].n > 0 { o[*cn]["alt"] = g.alt[a][c].json(); } }
            j["by"][*nm] = o;
        }
        j["e1"] = serde_json::json!({"mode": g.k.e1.s(), "rule": g.e1[0].json(), "other": g.e1[1].json(), "following": g.fol.len(), "no": g.e1_no});
        j
    }
    fn fs98_status_rec(&mut self) {
        let mut r = self.fs98_json();
        r["ev"] = "flag_size_status".into(); r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        let g = &self.bh90.fs98;
        let sum = |c: &[Cls]| { let mut t = Tot::default(); for a in &g.by { for k in c { for x in &a[*k as usize] { t.tries += x.tries; t.fills += x.fills; t.rz_spend += x.rz_spend; t.pnl += x.pnl; } } } t };
        let show = |t: Tot| format!("{} tries {} fills {:+.4}{}", t.tries, t.fills, t.pnl as f64 / 1e9, if t.rz_spend > 0 { format!(" ({:+.1} %)", 100.0 * t.pnl as f64 / t.rz_spend as f64) } else { String::new() });
        let l = format!("  {NAME} status: {}{} state {} | both: {} | one: {} | none: {} | not known: {} | enlarged {} fills {:+.4} SOL | E1 log: {} fills by its rule, {:+.4} plain / {:+.4} cautious", g.eff.0.s().to_uppercase(), if g.held { " [live HELD]" } else if g.budget.is_some() { " [stopped]" } else { "" },
            STATE[if g.eff.0 == M3::Off { S_OFF } else { g.state } as usize], show(sum(&[Cls::Both])), show(sum(&[Cls::S2, Cls::Rec])), show(sum(&[Cls::None])), show(sum(&[Cls::Na])), g.big_n, g.big_pnl as f64 / 1e9, g.e1[0].n, g.e1[0].plain / 1e9, g.e1[0].cautious / 1e9);
        self.line(l);
    }
    /// the filter state's part (None until a key of this part was used)
    pub(super) fn fs98_fs(&self) -> Option<serde_json::Value> {
        let g = &self.bh90.fs98;
        g.used.then(|| serde_json::json!({K_MODE: g.eff.0.s(), K_ONE: g.k.one.map(sol), K_BOTH: sol(g.k.both), K_MAX: sol(g.k.max), K_ARMS: arms_json(g.k.arms), K_E1: g.k.e1.s()}))
    }
    pub(super) fn fs98_finish(&mut self) -> Option<serde_json::Value> {
        if !self.bh90.fs98.used { return None; }
        self.fs98_drain();
        self.fs98_rz();
        Some(self.fs98_json())
    }
}

// ---------------------------------------------------------------------------------------------------------------- one fill, when it is over
struct AfterK { n: u64, before: f64, after: f64, hold: f64, stop: f64 }
/// a fill's path and what stood beside it
struct Over { p: Path, fr: f64, sale: (u64, u32), out: u64, /// other wallets that bought: in our landing slot; from `before` slots before our buy to `after` behind it
    n_slot: usize, n_win: usize, /// others in the 5 slots behind our real exit: SOL bought / sold, buys / sells
    aft: (u64, u64, u32, u32), cut: bool }
fn path_of(f: &Follow, user: &Pk, ln: &dyn Fn(u64) -> Option<u32>, k: &AfterK) -> std::result::Result<Over, &'static str> {
    let mut v: Vec<&pl::Trade> = f.trades.iter().collect();
    v.sort_by_key(|t| t.pos());
    v.dedup_by_key(|t| t.pos());
    let me = v.iter().find(|t| t.user == *user && t.buy && (t.s, t.i) == f.at).ok_or("no_buy")?;
    let sales: Vec<&&pl::Trade> = v.iter().filter(|t| t.user == *user && !t.buy && (t.s, t.i) > f.at).collect();
    let sale = match sales.len() { 0 => return Err("no_sale"), 1 => sales[0], _ => return Err("parts") };
    if sale.tok != me.tok { return Err("parts"); }
    if (me.vsol as f64 * me.vtok as f64 / arbx::flagsize::K - 1.0).abs() > 1e-6 { return Err("non_standard"); }
    // a place in slots after our buy: the slot's places are the highest one seen (a slot without any: the middle of the block)
    let part = |s: u64, i: u32| i as f64 / (ln(s).unwrap_or(1_000).max(i + 1) as f64 + 1.0);
    let b0 = part(me.s, me.i);
    let pos = |t: &pl::Trade| t.s as f64 - me.s as f64 + part(t.s, t.i) - b0;
    let xs = pos(sale);
    let mut ids: FxHashMap<Pk, usize> = FxHashMap::default();
    let (mut slot, mut win): (FxHashSet<Pk>, FxHashSet<Pk>) = Default::default();
    let (mut tr, mut aft) = (Vec::new(), (0u64, 0u64, 0u32, 0u32));
    for t in v.iter().filter(|t| t.user != *user) {
        let p = pos(t);
        if t.buy { if t.s == me.s { slot.insert(t.user); } if p > -k.before && p < k.after { win.insert(t.user); } }
        if t.pos() < me.pos() { continue; }
        if p > xs && p <= xs + 5.0 { if t.buy { aft.0 += t.sol; aft.2 += 1; } else { aft.1 += t.sol; aft.3 += 1; } }
        let n = ids.len();
        let w = *ids.entry(t.user).or_insert(n);
        tr.push(Tr { pos: p, buy: t.buy, sol: t.sol as f64, tok: t.tok as f64, w });
    }
    let x = me.sol as f64;
    Ok(Over { p: Path { v0: me.vsol as f64 - x, x, xs, nw: ids.len().max(1), tr }, fr: me.fr(), sale: (sale.s, sale.i), out: sale.sol, n_slot: slot.len(), n_win: win.len(), aft, cut: f.cut })
}
fn after_recs(f: &Follow, o: &Over, k: &AfterK, alt: u64, e1: bool) -> (Vec<serde_json::Value>, After) {
    let (t, l) = (&f.t, |x: f64| x.round() as i64);
    let base = serde_json::json!({"w": t.w, "kind": if t.ra { "rearm" } else { "T2" }, "mint": b58(&f.mint), "slot": f.at.0, "idx": f.at.1, "cls": t.f.cls.s(), "spend": f.spend, "why": f.why, "sale_slot": o.sale.0, "sale_idx": o.sale.1, "held": r3(o.p.xs), "t": arbx::feeds::clock::now_ns()});
    let mut v = Vec::new();
    let mut a = After { ra: t.ra, cls: t.f.cls, alt: None, big: t.big(), e1: None, us: 0.0 };
    if alt > 0 && alt != f.spend {
        let xh = o.p.x * alt as f64 / f.spend.max(1) as f64;
        let (p, c) = (o.p.at_size(xh, o.fr, false), o.p.at_size(xh, o.fr, true));
        let mut r = base.clone();
        r["ev"] = "flag_size_alt".into(); r["at"] = alt.into(); r["plain"] = l(p).into(); r["cautious"] = l(c).into();
        if o.cut { r["cut"] = true.into(); }
        v.push(r);
        a.alt = Some((p, c));
    }
    if e1 {
        // (a real sale by take-profit / stop: E1 sells there too, no difference)
        let timer = f.why.starts_with("time");
        let (p, c) = if timer { (o.p.e1(k.hold, k.stop, o.fr, false), o.p.e1(k.hold, k.stop, o.fr, true)) } else { (0.0, 0.0) };
        let hit = o.n_win as u64 >= k.n;
        let mut r = base;
        r["ev"] = "e1_exit".into(); r["n_slot"] = o.n_slot.into(); r["n_win"] = o.n_win.into(); r["hit"] = hit.into(); r["rule"] = (hit && t.f.cls.flagged()).into(); r["hold"] = k.hold.into();
        r["out"] = o.out.into(); r["plain"] = l(p).into(); r["cautious"] = l(c).into();
        r["after5"] = serde_json::json!({"buy_sol": o.aft.0, "sell_sol": o.aft.1, "buys": o.aft.2, "sells": o.aft.3});
        if o.cut { r["cut"] = true.into(); }
        v.push(r);
        a.e1 = Some((hit && t.f.cls.flagged(), p, c));
    }
    (v, a)
}
/// THE REALIZED TASK's side: the filling try's part on the realized record, the result back to the main loop
pub fn realized(t: &T98, rec: &mut serde_json::Value, sh: &Fs98Sh, pnl: i64) { rec["fsz"] = t.json(); let _ = sh.rz_tx.send((*t, pnl)); }

#[cfg(test)]
#[path = "dip98_fsz_tests.rs"]
pub mod dip98_fsz_tests;
