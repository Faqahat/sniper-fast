// =====================================================================================================================
// dip100 (25 Dec 2026): A SECOND BOT-DEPTH LIST. Study: sniper-studies/sniper-gatelist-1225.
//
// BOT DEPTH (psbd.rs) sends a T2 / RE-ARM try only when at least MIN wallets of a list of 11 Nov traded the token in the last SLOTS slots. This
// part reads a second list, made new every day, with its own threshold: a try the first list HOLDS may go out when at least MIN2 wallets of the
// second list traded the token in the last SLOTS2 slots. It never holds a try the first list lets through.
//   --presend-live-botdepth2 MIN:SLOTS          (8:100) its threshold; needs --presend-live-botdepth (the list gate) and the ledger control file
//   --presend-live-botdepth2-list PATH          {"made": unix s, "to_slot": the last slot its trades cover, "wallets": [base58 ..]}
//   --presend-live-botdepth2-max-age-h H        (48) a list older than this is refused; the one in force stops counting when it gets that old
//   "botdepth2": off | log | live               the ledger control file (read every 10 s). ABSENT = off = nothing is read, counted or written: dip99
//                                               byte for byte. A "live" at the run's first read is HELD at log: write "log", then "live"
//   log:  never sends. Once per window and slot a `botdepth2_slot` record for a held slot it WOULD release; the gate's own withheld record says
//         the count and why not ("bd2")
//   live: such a try goes on to every later gate like any other try
// AN EXTRA TRY MUST PASS THE THREE RULES OF 24 Dec, whatever their keys' modes in the run: T2: the whale has at least t2_min_wh_n (else 2)
//   positions in the ledger; RE-ARM: the dumper has a history, a listed rival tried in the last slots, the price came back > 0.5 %. When the
//   RECORD rules cannot say (their part off, their list old, a silent stream): not released. Nor when a later gate would stop it anyway.
// Every doubt = the first list alone decides: no list, an old list, a window the part does not know (another arm's, armed before the key).
// It has NO budget of its own: the run's own stops cover its tries. After switching on, the counts need SLOTS slots to fill up.
// HOW: the main loop keeps the book (psbd::Book) and per open T2 / RE-ARM window a copy of the newest 16 wallets' slots; the sender reads the copy
//   only for a try the first list holds.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use super::psbd::{Book, Slots};
use std::sync::atomic::{AtomicU32, AtomicU8};
use std::sync::RwLock;

pub const NAME: &str = "BOT DEPTH 2";
pub const K_MODE: &str = "botdepth2";
const CTL_EVERY: Duration = Duration::from_secs(10);
/// a disarmed window stays known to the sender this long (a try taken just before), and to the main loop until this many newer ones (late fills)
const END_KEEP: Duration = Duration::from_secs(2);
const KEEP: usize = 4096;
/// a list with fewer / more wallets is not a day's list (14 days of tape give about 5,000)
pub const N_MIN: usize = 1_000;
pub const N_MAX: usize = 20_000;
/// a slot's length until the feeds have measured it (microseconds)
const SLOT_US0: u64 = 217_000;

/// the start flags
#[derive(Clone, Debug, PartialEq)]
pub struct Bd2 { pub min: u32, pub slots: u64, pub max_age_h: f64, pub path: String }
impl Bd2 {
    /// None: not asked for. `list_gate`: the first list's gate is on; `ctl`: there is a ledger control file
    pub fn from_flags(spec: Option<String>, path: Option<String>, age: Option<String>, list_gate: bool, ctl: bool) -> Result<Option<Bd2>> {
        let Some(s) = spec else {
            if path.is_some() || age.is_some() { bail!("--presend-live-botdepth2-list / -max-age-h needs --presend-live-botdepth2 MIN:SLOTS"); }
            return Ok(None);
        };
        let (min, slots) = psbd::spec_parse(&s).map_err(|e| anyhow::anyhow!("--presend-live-botdepth2: {e}"))?;
        let Some(path) = path else { bail!("--presend-live-botdepth2 needs --presend-live-botdepth2-list FILE (the day's bot wallets)") };
        let max_age_h = match age { None => 48.0, Some(a) => a.parse::<f64>().ok().filter(|x| (1.0..=240.0).contains(x)).with_context(|| format!("--presend-live-botdepth2-max-age-h {a}: hours 1..240"))? };
        if !list_gate { bail!("--presend-live-botdepth2 needs --presend-live-botdepth MIN:SLOTS (the first list's gate: it can only release what that one holds)"); }
        if !ctl { bail!("--presend-live-botdepth2 needs --presend-live-ledger-control PATH (its key \"{K_MODE}\" switches it on)"); }
        Ok(Some(Bd2 { min, slots, max_age_h, path }))
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"min": self.min, "slots": self.slots, "list": self.path, "max_age_h": self.max_age_h}) }
}

/// the list file
#[derive(Clone, Debug)]
pub struct L2 { pub made: u64, pub to_slot: u64, pub set: Arc<FxHashSet<Pk>> }
impl L2 {
    /// hours: the older of "since it was made" and "since the last slot its trades cover"
    pub fn age_h(&self, now_s: u64, slot_now: u64, slot_us: u64) -> f64 {
        (now_s.saturating_sub(self.made) as f64 / 3600.0).max(slot_now.saturating_sub(self.to_slot) as f64 * slot_us as f64 / 3.6e9)
    }
}
/// `user` (our own wallet) is left out
pub fn list_parse(b: &[u8], user: &Pk, now_s: u64) -> std::result::Result<L2, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let made = v["made"].as_u64().ok_or("no \"made\" (unix seconds): a list without a date is refused")?;
    let to_slot = v["to_slot"].as_u64().ok_or("no \"to_slot\" (the last slot its trades cover)")?;
    if made > now_s + 600 { return Err(format!("\"made\" {made} is in the future")); }
    let ws = v["wallets"].as_array().ok_or("no \"wallets\"")?;
    if !(N_MIN..=N_MAX).contains(&ws.len()) { return Err(format!("{} wallets (a day's list has {N_MIN}..{N_MAX})", ws.len())); }
    let mut set = FxHashSet::default();
    for w in ws {
        let s = w.as_str().unwrap_or("");
        let Some(k) = bs58::decode(s).into_vec().ok().and_then(|x| <Pk>::try_from(x.as_slice()).ok()) else { return Err(format!("bad wallet {s:?}")) };
        if k != *user { set.insert(k); }
    }
    Ok(L2 { made, to_slot, set: Arc::new(set) })
}

#[derive(Debug, PartialEq)]
pub struct Ctl { pub mode: Kv<M3>, pub errs: Vec<(String, String)> }
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let mode = match o.get(K_MODE).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match x.as_str().and_then(M3::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE.to_string(), format!("{x} (off | log | live)"))); Kv::Bad } },
    };
    for k in o.keys().filter(|k| k.starts_with(K_MODE) && k.as_str() != K_MODE) { errs.push((k.clone(), format!("unknown key (the only one is \"{K_MODE}\")"))); }
    Ok(Ctl { mode, errs })
}

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// why a held try is not released ("": it is / would be)
pub const WHY: [&str; 13] = ["", "no_list", "few", "no_rec", "rec_open", "rec_held", "new_whale", "no_history", "no_rival", "no_bounce", "rearm_fleet", "rival_gate", "skip_client"];
/// an open T2 / RE-ARM window: the newest listed wallets' slots, the slots counted / released last, the released tries (number, slot, count)
#[derive(Debug)]
pub struct GW { pub id: u64, pub mint: Pk, cp: Mutex<Slots>, last: AtomicU64, rel: AtomicU64, tries: Mutex<Vec<(u32, u64, u32)>> }
impl GW { fn try_of(&self, n: u32) -> Option<(u32, u64, u32)> { self.tries.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|t| t.0 == n).copied() } }
#[derive(Default)]
pub struct GlSh {
    mode: AtomicU8, ok: AtomicBool, min: AtomicU32, slots: AtomicU64,
    wins: RwLock<FxHashMap<u64, Arc<GW>>>,
    /// [T2, RE-ARM]: held slots by the first verdict in them, slots it would release (log) / released (live), the tries in them
    pub by: [[AtomicU64; WHY.len()]; 2], pub would: [AtomicU64; 2], pub released: [AtomicU64; 2], pub tries: [AtomicU64; 2],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V2 { pub n: u32, pub why: &'static str, pub live: bool }
impl V2 {
    #[inline]
    pub fn release(&self) -> bool { self.live && self.why.is_empty() }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"n": self.n, "why": self.why}) }
}
impl GlSh {
    #[inline]
    pub fn on(&self) -> bool { self.mode.load(Ordering::Relaxed) != 0 }
    pub fn ok(&self) -> bool { self.ok.load(Ordering::Relaxed) }
    pub fn set(&self, m: M3, min: u32, slots: u64) { self.min.store(min, Ordering::Relaxed); self.slots.store(slots, Ordering::Relaxed); self.mode.store(match m { M3::Off => 0, M3::Log => 1, M3::Live => 2 }, Ordering::Release); }
    pub fn ok_set(&self, x: bool) { self.ok.store(x, Ordering::Release); }
    fn get(&self, id: u64) -> Option<Arc<GW>> { self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).cloned() }
    pub fn reg(&self, id: u64, mint: Pk, s: Slots) -> Arc<GW> {
        let w = Arc::new(GW { id, mint, cp: Mutex::new(s), last: AtomicU64::new(0), rel: AtomicU64::new(0), tries: Mutex::new(Vec::new()) });
        self.wins.write().unwrap_or_else(|e| e.into_inner()).insert(id, w.clone());
        w
    }
    /// the distinct listed wallets of window `id` at `slot` (at most 16; None: not a window of this part)
    pub fn count(&self, id: u64, slot: u64) -> Option<u32> { self.get(id).map(|w| self.count_w(&w, slot)) }
    #[inline]
    fn count_w(&self, w: &GW, slot: u64) -> u32 { w.cp.lock().unwrap_or_else(|e| e.into_inner()).count(slot, self.slots.load(Ordering::Relaxed)) }
    /// try `n` of window `id` is released
    pub fn note(&self, id: u64, n: u32, slot: u64, cnt: u32) { if let Some(w) = self.get(id) { Self::note_w(&w, n, slot, cnt); } }
    fn note_w(w: &GW, n: u32, slot: u64, cnt: u32) { let mut t = w.tries.lock().unwrap_or_else(|e| e.into_inner()); if t.len() >= 4096 { t.drain(..2048); } t.push((n, slot, cnt)); }
    fn try_json(&self, t: &(u32, u64, u32)) -> serde_json::Value { serde_json::json!({"n": t.2, "min": self.min.load(Ordering::Relaxed), "slot": t.1}) }
}
/// the three rules of 24 Dec on one held try, whatever their keys' modes in the run ("": it passes all)
fn rules(j: Option<&ps91_rec::Judged>) -> &'static str {
    let Some(j) = j else { return "no_rec" };
    let (wi, v) = (&j.w.wi, &j.v);
    if v.open { "rec_open" } else if j.w.held > 0 { "rec_held" }
    else if !wi.wh_ok { "new_whale" } else if !wi.hist_ok { "no_history" }
    else if v.gate { "no_rival" } else if v.nob { "no_bounce" } else { "" }
}
/// ONE TRY THE FIRST LIST HOLDS (None: the part does not know the window: the first list alone decides)
pub fn judge(sh: &Shared, cfg: &Cfg, w: &SWin, j: Option<&ps91_rec::Judged>, old: u32, slot: u64, now: u64, out: &crossbeam_channel::Sender<Out>) -> Option<V2> {
    let g = &sh.f47.gl;
    let x = g.get(w.id)?;
    let live = g.mode.load(Ordering::Relaxed) == 2;
    let n = g.count_w(&x, slot);
    let mut why = if !g.ok() { "no_list" } else if n < g.min.load(Ordering::Relaxed) { "few" } else { rules(j) };
    // a later gate would stop it: it stays this gate's (the later gates' own counters are not touched)
    if why.is_empty() {
        if w.rearm && psrfleet47::stops(&sh.rf, &w.rfl, slot, now) { why = "rearm_fleet"; }
        else if psrival49::peek(&sh.rg, &w.rg, slot, now).is_some_and(|v| v.withhold()) { why = "rival_gate"; }
        else if cfg.b43.skip_client(&lat::leader_of(slot).unwrap_or_default().1) { why = "skip_client"; }
    }
    let v = V2 { n, why, live };
    let k = w.rearm as usize;
    if x.last.swap(slot, Ordering::Relaxed) != slot { g.by[k][WHY.iter().position(|y| *y == why).unwrap_or(0)].fetch_add(1, Ordering::Relaxed); }
    if why.is_empty() {
        g.tries[k].fetch_add(1, Ordering::Relaxed);
        if live { GlSh::note_w(&x, w.n, slot, n); }
        if x.rel.swap(slot, Ordering::Relaxed) != slot {
            (if live { &g.released } else { &g.would })[k].fetch_add(1, Ordering::Relaxed);
            let mut r = serde_json::json!({"ev": "botdepth2_slot", "w": w.id, "kind": if w.rearm { "rearm" } else { "T2" }, "mint": b58(&w.mint), "slot": slot, "try": w.n, "n": n, "min": g.min.load(Ordering::Relaxed), "old": old,
                "released": live, "t": arbx::feeds::clock::now_ns()});
            if let Some(j) = j { r["rec"] = j.bd_json(); }
            let _ = out.send(Out::Rec(r));
        }
    }
    Some(v)
}
/// the presend_attempt record of a released try
pub fn att_rec(g: &GlSh, rec: &mut serde_json::Value, w: u64, n: u32) { if let Some(t) = g.get(w).and_then(|x| x.try_of(n)) { rec["botdepth2"] = g.try_json(&t); } }

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3x(pub M3);
impl Default for M3x { fn default() -> M3x { M3x(M3::Off) } }
type Loaded = std::result::Result<L2, String>;
#[derive(Default)]
pub struct Gl {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the key as the file says it; held at log since the first read; what is in force
    pub k: M3x, pub held: bool, pub eff: M3x, pub first_done: bool, pub used: bool,
    pub list: Option<L2>, list_mt: Option<Option<std::time::SystemTime>>, pub checked: Option<Instant>, loading: bool, load_rx: Arc<Mutex<Option<Loaded>>>, list_err: Option<String>, bad: Option<String>, said: Option<bool>,
    pub feed: bool, book: Book, pruned: u64, open: Vec<Arc<GW>>, known: FxHashMap<u64, Arc<GW>>, known_q: VecDeque<u64>, ended: VecDeque<(u64, Instant)>,
    pub fills: u64, pub ctl_changes: u64, pub ctl_errors: u64, reads: u64, read_errs: u64,
}
impl PsLive {
    pub(super) fn gl100_start(&mut self) {
        self.bh90.gl = Gl { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.gl100_ctl_check(true);
    }
    fn gl100_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.gl.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.gl.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.bh90.gl.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.gl100_apply(got, &path);
    }
    fn gl100_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); r["dip100"] = true.into(); r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(format!("  PRESEND LIVE LEDGER MODES dip100: {l}"));
    }
    /// apply the parsed key (the tests call it directly)
    pub(super) fn gl100_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return }; // (a file that is no JSON object: the first reader says so; everything stays)
        let first = !std::mem::replace(&mut self.bh90.gl.first_done, true);
        let old = self.bh90.gl.k.0;
        let k = match c.mode { Kv::Absent => M3::Off, Kv::Bad => old, Kv::Val(m) => m };
        if k != M3::Off || !c.errs.is_empty() { self.bh90.gl.used = true; }
        if !self.bh90.gl.used { return; }
        for (key, e) in &c.errs {
            self.bh90.gl.ctl_errors += 1;
            self.gl100_out(false, serde_json::json!({"key": key, "err": e, "path": path}), format!("\"{key}\" REFUSED ({e}): \"{K_MODE}\" stays {}", old.s()));
        }
        self.bh90.gl.k = M3x(k);
        if k != M3::Off && self.cfg.bd2.is_none() {
            if k != old { self.bh90.gl.ctl_errors += 1; self.gl100_out(false, serde_json::json!({"key": K_MODE, "err": "needs --presend-live-botdepth2 MIN:SLOTS and its list at the start", "path": path}), format!("\"{K_MODE}\": \"{}\" IGNORED (the run was started without --presend-live-botdepth2 and its list)", k.s())); }
            return;
        }
        // THE FIRST-READ HOLD
        if k != M3::Live { self.bh90.gl.held = false; }
        if first && k == M3::Live {
            self.bh90.gl.held = true;
            self.gl100_out(false, serde_json::json!({"key": K_MODE, "err": "held", "kept": "log", "path": path}), format!("\"{K_MODE}\" is HELD (live at the first read): it stays at log until the key reads something else (write \"log\", then \"live\")"));
        }
        let eff = if self.bh90.gl.held { M3::Log } else { k };
        let was = std::mem::replace(&mut self.bh90.gl.eff, M3x(eff)).0;
        if was == eff { return; }
        let Some(b) = self.cfg.bd2.clone() else { return };
        if eff == M3::Off || was == M3::Off {
            // nothing is kept over an off
            let sh = &self.sh.f47.gl;
            sh.ok_set(false);
            sh.wins.write().unwrap_or_else(|e| e.into_inner()).clear();
            let g = &mut self.bh90.gl;
            (g.list, g.list_mt, g.checked, g.loading, g.list_err, g.bad, g.said, g.feed) = (None, None, None, false, None, None, None, false);
            g.load_rx = Default::default(); g.book = Book::default(); g.open.clear(); g.known.clear(); g.known_q.clear(); g.ended.clear();
        }
        self.sh.f47.gl.set(eff, b.min, b.slots);
        self.bh90.gl.ctl_changes += 1;
        let l = match eff { M3::Off => format!("{NAME} OFF: the first list alone decides"),
            M3::Log => format!("{NAME} LOG: a held try with >= {} wallets of {} in {} slots is written down, never sent", b.min, b.path, b.slots),
            M3::Live => format!("*** {NAME} LIVE: a try the first list holds is SENT when >= {} wallets of {} traded the token in {} slots and it passes the three rules (known whale / history, rival, bounce); no budget of its own ***", b.min, b.path, b.slots) };
        self.gl100_out(true, serde_json::json!({K_MODE: eff.s(), "was": was.s(), "min": b.min, "slots": b.slots, "list": b.path, "max_age_h": b.max_age_h, "path": path}), l);
        self.gl100_list_check();
    }
    pub(super) fn gl100_n(&self) -> usize { self.bh90.gl.list.as_ref().map_or(0, |l| l.set.len()) }

    // ---- the list ----
    /// every 10 s: a changed file is read in a thread; the age of the one in force
    fn gl100_list_check(&mut self) {
        if self.bh90.gl.eff.0 == M3::Off || self.bh90.gl.checked.is_some_and(|t| t.elapsed() < CTL_EVERY) { return; }
        self.bh90.gl.checked = Some(Instant::now());
        let Some(path) = self.cfg.bd2.as_ref().map(|b| b.path.clone()) else { return };
        let user = self.user;
        let g = &mut self.bh90.gl;
        if !g.loading {
            let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if g.list_mt != Some(mt) {
                g.list_mt = Some(mt); g.loading = true;
                let slot = g.load_rx.clone();
                let run = move || {
                    let r = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| list_parse(&b, &user, arbx::feeds::clock::now_ns() / 1_000_000_000));
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                };
                if std::thread::Builder::new().name("bd2-list".into()).spawn(run).is_err() { *g.load_rx.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("no loader thread".into())); }
            }
        }
        self.gl100_age();
    }
    fn gl100_list_take(&mut self) {
        if !self.bh90.gl.loading { return; }
        let r = self.bh90.gl.load_rx.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = r { self.bh90.gl.loading = false; self.gl100_list_set(r); }
    }
    fn gl100_age_h(&self, l: &L2) -> f64 {
        let us = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => SLOT_US0, x => x };
        l.age_h(arbx::feeds::clock::now_ns() / 1_000_000_000, self.sh.cur_slot(), us)
    }
    /// a list, or why it is refused (the one in force stays)
    pub(super) fn gl100_list_set(&mut self, r: Loaded) {
        let Some(b) = self.cfg.bd2.clone().filter(|_| self.bh90.gl.eff.0 != M3::Off) else { return };
        let r = r.and_then(|l| { let a = self.gl100_age_h(&l); if a > b.max_age_h { Err(format!("the list is {a:.1} h old (max {} h)", b.max_age_h)) } else { Ok((l, a)) } });
        let t = arbx::feeds::clock::now_ns();
        match r {
            Ok((l, age)) => {
                let was = self.gl100_n();
                let same = self.bh90.gl.list.as_ref().map(|o| o.set.intersection(&l.set).count());
                self.bh90.gl.book.keep_only(&l.set);
                self.rec(serde_json::json!({"ev": "botdepth2_list", "ok": true, "path": b.path, "n": l.set.len(), "was": was, "same": same, "made": l.made, "to_slot": l.to_slot, "age_h": (age * 100.0).round() / 100.0, "max_age_h": b.max_age_h, "t": t}));
                self.line(format!("  {NAME} list loaded: {} wallets, {age:.1} h old ({})", l.set.len(), b.path));
                let g = &mut self.bh90.gl;
                g.reads += 1; g.list = Some(l); g.list_err = None; g.feed = true;
                for w in &g.open { *w.cp.lock().unwrap_or_else(|e| e.into_inner()) = g.book.snap(&w.mint); }
            }
            Err(e) => {
                let n = self.bh90.gl.list.as_ref().map(|l| l.set.len());
                self.rec(serde_json::json!({"ev": "botdepth2_list", "ok": false, "path": b.path, "err": e, "in_use": n, "t": t}));
                self.line(format!("  {NAME} list REFUSED ({e}): {}", if n.is_some() { "the last good one stays" } else { "no list: the first list alone decides" }));
                self.bh90.gl.read_errs += 1; self.bh90.gl.list_err = Some(e);
            }
        }
        self.gl100_age();
    }
    /// may the list be used now (said aloud at each change)
    pub(super) fn gl100_age(&mut self) {
        let Some(max) = self.cfg.bd2.as_ref().map(|b| b.max_age_h).filter(|_| self.bh90.gl.eff.0 != M3::Off) else { return };
        let bad = match &self.bh90.gl.list {
            None => if self.bh90.gl.loading { return } else { Some(self.bh90.gl.list_err.clone().unwrap_or_else(|| "no list".into())) },
            Some(l) => { let a = self.gl100_age_h(l); (a > max).then(|| format!("the list is {a:.1} h old (max {max} h)")) }
        };
        let ok = bad.is_none();
        self.sh.f47.gl.ok_set(ok);
        self.bh90.gl.bad = bad.clone();
        if self.bh90.gl.said == Some(ok) { return; }
        let first = self.bh90.gl.said.replace(ok).is_none();
        if first && ok { return; }
        let live = self.bh90.gl.eff.0 == M3::Live;
        self.rec(serde_json::json!({"ev": "botdepth2_state", "ok": ok, "why": bad, "live": live, "t": arbx::feeds::clock::now_ns()}));
        match &bad {
            Some(w) => {
                self.line(format!("  {NAME} list NOT USABLE ({w}): nothing is released, the first list alone decides"));
                if live { self.alert(arbx::alerts::Level::Warning, "dip_bd2_list", "list", "⏸️", "Second bot list not usable: held tries stay held", arbx::alerts::format::Body::new().kv("why", w.clone())); }
            }
            None => self.line(format!("  {NAME} list usable again")),
        }
    }

    // ---- the windows ----
    /// a trade of the executed feed (before any trigger of it)
    pub(super) fn gl100_trade(&mut self, mint: &Pk, user: &Pk, slot: u64) {
        let g = &mut self.bh90.gl;
        if !g.list.as_ref().is_some_and(|l| l.set.contains(user)) { return; }
        g.book.add(*mint, *user, slot);
        for w in g.open.iter().filter(|w| w.mint == *mint) { *w.cp.lock().unwrap_or_else(|e| e.into_inner()) = g.book.snap(mint); }
    }
    /// a T2 / RE-ARM window, before the sender can see it
    pub(super) fn gl100_reg(&mut self, id: u64, mint: Pk) {
        if self.bh90.gl.eff.0 == M3::Off { return; }
        let g = &mut self.bh90.gl;
        let w = self.sh.f47.gl.reg(id, mint, g.book.snap(&mint));
        g.open.push(w.clone());
        g.known.insert(id, w); g.known_q.push_back(id);
        while g.known_q.len() > KEEP { if let Some(o) = g.known_q.pop_front() { g.known.remove(&o); } }
    }
    pub(super) fn gl100_end(&mut self, id: u64) { let g = &mut self.bh90.gl; if g.open.iter().any(|w| w.id == id) { g.open.retain(|w| w.id != id); g.ended.push_back((id, Instant::now())); } }
    /// a fill of a released try says so
    pub(super) fn gl100_rec(&mut self, v: &mut serde_json::Value) {
        if v["ev"] != "presend_live_fill" { return; }
        let Some(t) = v["w"].as_u64().and_then(|w| self.bh90.gl.known.get(&w)).and_then(|x| v["n"].as_u64().and_then(|n| x.try_of(n as u32))) else { return };
        v["botdepth2"] = self.sh.f47.gl.try_json(&t);
        self.bh90.gl.fills += 1;
    }
    pub(super) fn gl100_tick(&mut self, slot_now: u64) {
        if self.bh90.gl.ctl.is_some() { self.gl100_ctl_check(false); }
        let Some(b) = self.cfg.bd2.as_ref().map(|b| b.slots).filter(|_| self.bh90.gl.eff.0 != M3::Off) else { return };
        self.gl100_list_take();
        self.gl100_list_check();
        let g = &mut self.bh90.gl;
        if slot_now >= g.pruned + 25 { g.pruned = slot_now; g.book.prune(slot_now, b); }
        if g.ended.front().is_some_and(|e| e.1.elapsed() >= END_KEEP) {
            let mut m = self.sh.f47.gl.wins.write().unwrap_or_else(|e| e.into_inner());
            while let Some((id, _)) = g.ended.front().filter(|e| e.1.elapsed() >= END_KEEP).copied() { m.remove(&id); g.ended.pop_front(); }
        }
    }

    // ---- what it says ----
    /// the filter state's part (None until the key was used)
    pub(super) fn gl100_fs(&self) -> Option<serde_json::Value> { self.bh90.gl.used.then(|| serde_json::json!({"mode": self.bh90.gl.eff.0.s(), "min": self.cfg.bd2.as_ref().map(|b| b.min), "slots": self.cfg.bd2.as_ref().map(|b| b.slots), "list_ok": self.sh.f47.gl.ok()})) }
    /// the status line's part ("" with the key off)
    pub(super) fn gl100_status(&self) -> String {
        let (Some(b), true) = (&self.cfg.bd2, self.bh90.gl.eff.0 != M3::Off) else { return String::new() };
        let (g, s) = (&self.bh90.gl, &self.sh.f47.gl);
        let l = |a: &[AtomicU64; 2]| format!("{}/{}", a[0].load(Ordering::Relaxed), a[1].load(Ordering::Relaxed));
        let held = |k: usize| s.by[k].iter().map(|x| x.load(Ordering::Relaxed)).sum::<u64>();
        let list = match (&g.list, &g.bad) { (_, Some(w)) => format!("NOT USABLE: {w}"), (Some(x), _) => format!("{} wallets, {:.1} h old", x.set.len(), self.gl100_age_h(x)), _ => "loading".into() };
        format!(" | {NAME} {}{} >= {} in {} slots ({list}): held slots T2/re-arm {}/{}, would release {}, released {}, their tries {}, fills {}", g.eff.0.s().to_uppercase(), if g.held { " [live HELD]" } else { "" }, b.min, b.slots,
            held(0), held(1), l(&s.would), l(&s.released), l(&s.tries), g.fills)
    }
    /// run_end's part (None until the key was used)
    pub(super) fn gl100_finish(&mut self) -> Option<serde_json::Value> {
        let g = &self.bh90.gl;
        if !g.used { return None; }
        let s = &self.sh.f47.gl;
        let a = |x: &[AtomicU64; 2]| serde_json::json!({"t2": x[0].load(Ordering::Relaxed), "rearm": x[1].load(Ordering::Relaxed)});
        let by = |k: usize| -> serde_json::Map<String, serde_json::Value> { WHY.iter().zip(&s.by[k]).filter(|(_, n)| n.load(Ordering::Relaxed) > 0).map(|(w, n)| ((if w.is_empty() { "pass" } else { w }).to_string(), n.load(Ordering::Relaxed).into())).collect() };
        Some(serde_json::json!({"mode": g.eff.0.s(), "asked": g.k.0.s(), "held": g.held, "cfg": self.cfg.bd2.as_ref().map(|b| b.json()), "list": {"ok": s.ok(), "n": self.gl100_n(), "made": g.list.as_ref().map(|l| l.made), "err": g.list_err, "reads": g.reads, "refused": g.read_errs},
            "held_slots": {"t2": by(0), "rearm": by(1)}, "would": a(&s.would), "released": a(&s.released), "tries": a(&s.tries), "fills": g.fills, "ctl": {"changes": g.ctl_changes, "errors": g.ctl_errors}}))
    }
}

#[cfg(test)]
#[path = "dip100_gl_tests.rs"]
mod dip100_gl_tests;
