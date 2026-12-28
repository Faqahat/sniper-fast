// =====================================================================================================================
// dip112 SWEEP ("sw1", 28 Dec 2026): THE ARM THAT NAMES HOLDERS ON COINS OF ANY AGE. The rule is the study's W5Q (~/sniper-studies/sniper-newarm-1227). At the end of slot
// s-2 two forests over 62 inputs say for the (up to) four largest holders of every coin that traded in the last 11 slots, stands at 31.3 .. 80 SOL and saw 2 SOL of buys in
// 30 slots: the chance that a try behind HIS sale in slot s buys, and what such a buy is worth. The coin-slot with the best worth over both bars is what the tries of slot
// s wait for on chain, as SELLER's. This file names, keeps the paper and writes the notes: it signs nothing and sends nothing. THE SENDING PART is ps114_sw1live.rs.
// The pure core (the tape tool runs it too: src/bin/sweep_replay.rs): src/sweep/ (mod.rs the coins and the inputs, model.rs, walk.rs what a try pays, rec.rs the sellers'
// records, book.rs the names and the paper).
//
// AN ARM OF ITS OWN  It needs neither SELLER nor SELLER2 and runs whatever their modes are: its own thread ("sw1-core", below the main loop's priority) with its own copy of
//   the feed (the executed txs; it needs no tries), its own coins, records, balances, files, keys, counts and limits; its own kind "sw1" in every record. The main loop never
//   waits for it: a full queue loses the tx for this arm alone (counted; the coins are forgotten: a hole). A panic in here ends this arm alone.
// WHAT IT ASKS OF SELLER  While SELLER is live, a slot SELLER named is SELLER's (any coin): its thread leaves the slots it named in a small list. SELLER on log or off: every slot
//   is free, and a pick SELLER names too is marked ("sl1_pick": true): the study's 27 Dec test only covers this arm NEXT TO SELLER.
// COINS KNOWN FROM BIRTH ONLY  A coin whose first trade this engine did not see is never named (its bags are not known). The model file and the sellers' records are read by a
//   thread of their own ("sw1-load"), with the sha256 of the control file; a file with another content, other inputs or too old is refused aloud and THE OLD ONE STAYS.
// KEYS  ps113_keys.rs. No "sw1" key = the engine without this arm, byte for byte.
// RECORDS  sw1_file (a file loaded / refused / written, a hole) · sw1_pick: every named coin-slot, when it is named: chance, worth, his bag and balance, the values it is named
//   with, its 62 inputs ("x": base64 of f32, little endian) · sw1_would, 1 + late + cap slots behind the slot: whether it would have been tried or why not, whether he sold in s-1,
//   s, s+1, what a try behind him pays at our real landing places (the mean over all 818 patterns: "f" the part that buys, plain, cautious; "draw": the pattern drawn for the
//   running position), what the slot's tx count was taken from, "launch": the live gate's word when it refuses the coin's launch (ps115_launch.rs): no buy, no position on paper, its
//   money under "refused" ("apart": counted there) · sw1_status + "SW1 status:" each minute · sw1_slot / sw1_skip / sw1_live_status / sw1_budget / sw1_caps: the sending part ·
//   run_end "dip112_sweep"; the filter state's part "dip112_sweep".
// =====================================================================================================================
use super::ps100_sl1::{Sh as Sh1, STx};
use super::ps111_keys::Fl;
use super::ps111_sl2::{age_err, gap_h, head_slot, read_sha, slot_us, START_OLD_H};
pub use super::ps113_keys::*;
use super::ps55_mh1::{Kv, M3};
use super::*;
use arbx::feeds::clock::now_ns;
use arbx::seller as sl;
use arbx::seller_both::Real;
use arbx::sweep::book::{Book, Fact, Named, Would};
use arbx::sweep::model::{Model, NF};
use arbx::sweep::rec::{self, Recs};
use arbx::sweep::{Core, RowS};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;

const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: u64 = 60_000_000_000;
const FILES_EVERY: u64 = 30_000_000_000;
const AHEAD: u32 = 150;
const SILENT: u32 = 25;
/// so many slots behind the first one that is seen whole a name is worth money (every look back is 100 slots at most; an older coin is never named)
pub const WARM: u32 = 100;
/// the queue to its thread
pub const Q_TAP: usize = 65_536;
/// slots of the main loop's facts that are kept (a paper is told at most 1 + 1 + 60 slots later)
const FACTS: usize = 80;

// ---------------------------------------------------------------------------------------------------------------- the files
struct Want { model: Option<Fl>, state: Option<Fl>, save: Option<String>, at: u32, age_h: f64 }
pub struct Start { pub recs: Recs, pub slot: u32, pub n: usize, pub wallets: usize, pub from: (&'static str, String), /// what of its own save was refused
    pub not: Vec<String> }
#[derive(Default)]
struct Got { model: Option<(Fl, Result<Box<Model>, String>)>, start: Option<Result<Start, String>>, ms: f64 }
/// THE ARM'S OWN SAVE: "<sw1_save>.json", written behind the file: its last slot and its sha256. None: there is none
fn own_save(p: &str) -> Result<Option<(Fl, u32)>, String> {
    let l = format!("{p}.json");
    let b = match std::fs::read(&l) { Ok(b) => b, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), Err(e) => return Err(format!("{l}: {e}")) };
    let j: serde_json::Value = serde_json::from_slice(&b).map_err(|e| format!("{l}: {e}"))?;
    Ok(Some((Fl { path: Some(format!("{p}.sw1s")), sha: Some(j["sha256"].as_str().ok_or(format!("{l}: no sha256"))?.into()) }, j["slot"].as_u64().ok_or(format!("{l}: no slot"))? as u32)))
}
fn load(w: Want) -> Got {
    let t0 = Instant::now();
    let model = w.model.map(|f| { let r = read_sha(&f, "sw1_model").and_then(|(p, b)| Model::from_bytes(&b, f.sha.as_deref()).map(Box::new).map_err(|e| format!("{p}: {e}"))); (f, r) });
    let start = w.state.map(|f| {
        let mut not = Vec::new();
        let own = w.save.as_ref().and_then(|p| match own_save(p) { Ok(x) => x, Err(e) => { not.push(e); None } });
        let newer = own.filter(|o| f.path.as_ref().and_then(|p| head_slot(p)).is_none_or(|s| o.1 > s));
        // the newest one: the control file's, or the arm's own save; a damaged own save: the control file's
        let get = |f: &Fl| read_sha(f, "sw1_state").and_then(|(p, b)| rec::parse(&b).map(|x| (p.clone(), x)).map_err(|e| format!("{p}: {e}"))).and_then(|(p, (r, h))| match age_err(w.at, h.slot, w.age_h, "sw1_max_age_h") { Some(e) => Err(e), None => Ok((p, r, h)) });
        let (word, x) = match newer.map(|o| get(&o.0)) { Some(Ok(x)) => ("own save", Ok(x)), Some(Err(e)) => { not.push(e); ("control file", get(&f)) } None => ("control file", get(&f)) };
        x.map(|(p, r, h)| Start { slot: h.slot, n: r.len(), wallets: r.wallets(), recs: r, from: (word, p), not })
    });
    Got { model, start, ms: t0.elapsed().as_secs_f64() * 1e3 }
}

// ---------------------------------------------------------------------------------------------------------------- what the main loop and the thread share
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said { pub live: bool, pub held: bool, pub why: Option<String> }
/// what the main loop knew when slot `slot` began: the coins T2, RA or BOTH had an armed window on, a position of another arm was open, SELLER was live
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlotFact { pub slot: u64, pub armed: Vec<u64>, pub pos: bool, pub sl1_live: bool }
#[derive(Default)]
pub struct ShW { pub tap_drop: AtomicU64, pub closed: AtomicU64, /// from this slot on the names count (0: the files are not there yet)
    pub warm: AtomicU64, pub ready: AtomicBool, pub dead: AtomicBool, /// the sending part wants the names; they wait here for the main loop: a slot's, best first, with the moment slot s-1 began
    pub want: AtomicBool, pub picks: Mutex<Vec<(Vec<Named>, u64)>>, pub n_picks: AtomicUsize, pub facts: Mutex<VecDeque<SlotFact>>, /// SELLER's part of the engine, while its thread runs
    pub sl1: Mutex<Option<Arc<Sh1>>>, pub state: Mutex<Said>, /// what the live gate says of the named coins' launches
    pub launch: super::ps115_launch::Ask }
impl ShW {
    pub fn fact_put(&self, f: SlotFact) { let mut g = self.facts.lock().unwrap_or_else(|e| e.into_inner()); if g.back().is_some_and(|b| b.slot >= f.slot) { return; } g.push_back(f); while g.len() > FACTS { g.pop_front(); } }
    /// what is known of coin `m` in slot `s` (both slots the study asks: a window that was armed in s-1, a position that was open over s)
    pub fn fact(&self, s: u32, m: u64) -> Fact {
        let (s, mut f) = (s as u64, Fact::default());
        for x in self.facts.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|x| x.slot == s || x.slot + 1 == s) { f.win |= x.armed.contains(&m); f.sl1_live |= x.sl1_live; if x.slot == s { f.pos = x.pos; } }
        if let Some(z) = self.sl1.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { if let Some(v) = z.named(s as u32) { f.sl1 = true; f.sl1_pick = v.contains(&m); } }
        f
    }
}
#[derive(Clone, Debug, Default)]
pub struct Cnt { pub tx: u64, pub trades: u64, pub bad_slot: u64, pub forced: u64, pub holes: u64, pub saves: u64, pub save_errs: u64, pub closed: u64, pub closed_late: u64, pub swaps: u64, pub refused: u64, /// slots whose number of txs was known / worked out
    pub txs_known: u64, pub txs_guess: u64, pub sl1_picks: u64, pub no_balance: u64, /// papers whose coin's launch nobody could judge
    pub launch_open: u64 }
fn r9(x: f64) -> f64 { (x * 1e9).round() / 1e9 }
fn r4(x: f64) -> f64 { (x * 1e4).round() / 1e4 }

/// THE KERNEL (its tests drive it without a thread)
pub struct Ker {
    pub c: Option<Box<Core>>, pub m: Option<(Box<Model>, Fl)>, pub b: Book, pub real: Real, pub k: KeysW, user: Pk, cap: u64, out: crossbeam_channel::Sender<Out>, pub sh: Arc<ShW>, /// true: files are read where they are asked for (the tests)
    pub inline: bool, job: Option<crossbeam_channel::Receiver<Got>>, asked_at: u64, errs: BTreeMap<&'static str, String>, start: Option<(u32, u32, usize, usize)>, not_taken: bool,
    seen: u32, t_seen: BTreeMap<u32, u64>, pub closed: u32, pub clock: u32, drops: u64, t_clock: u64, pub n: Cnt, us_tx: Ring, us_slot: Ring, us_max: f32, lag: Ring, last_status: u64, last_save: u64, rows: Vec<RowS>, done: Vec<Would>,
    #[cfg(test)]
    pub panic_at: u32, /// the tests: (this slot, stands still for so many ms)
    #[cfg(test)]
    pub nap: (u32, u64),
}
impl Ker {
    /// `cap`: the run's per-buy cap (lamports)
    pub fn new(k: KeysW, user: Pk, cap: u64, out: crossbeam_channel::Sender<Out>, sh: Arc<ShW>) -> Ker {
        Ker { c: None, m: None, b: Book::default(), real: Real::default(), k, user, cap, out, sh, inline: false, job: None, asked_at: 0, errs: BTreeMap::new(), start: None, not_taken: false, seen: 0, t_seen: BTreeMap::new(), closed: 0, clock: 0, drops: 0, t_clock: 0, n: Cnt::default(),
            us_tx: Ring::default(), us_slot: Ring::default(), us_max: 0.0, lag: Ring::default(), last_status: 0, last_save: 0, rows: Vec::new(), done: Vec::new(),
            #[cfg(test)]
            panic_at: 0,
            #[cfg(test)]
            nap: (0, 0) }
    }
    fn own(&self) -> Vec<Pk> { arbx::seller_tape::OWN.iter().map(|w| arbx::tx::pk(w)).chain([self.user]).chain(self.k.ours.iter().copied()).collect() }
    fn rec(&self, mut v: serde_json::Value, now: u64) { v["t"] = now.into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    fn at(&self) -> u32 { self.clock.max(self.seen) }
    pub fn set(&mut self, k: KeysW) {
        if k.model != self.k.model || (self.c.is_none() && (&k.state, k.age_h) != (&self.k.state, self.k.age_h)) { self.asked_at = 0; }
        else if self.c.is_some() && k.state != self.k.state { self.line("  SW1: the start file changed: it counts from the next start of the arm".into()); }
        if k.ours != self.k.ours { self.line("  SW1: sw1_ours changed: it counts from the next start of the arm".into()); }
        self.k = k;
    }
    pub fn ready(&self) -> bool { self.c.is_some() && self.m.is_some() }

    /// THE FILES: what is missing or was changed is asked for; what came is taken over (called between two slots)
    fn files(&mut self, now: u64) {
        if let Some(r) = self.job.as_ref() { match r.try_recv() { Ok(g) => { self.job = None; self.take(g, now); } Err(crossbeam_channel::TryRecvError::Empty) => return, Err(_) => { self.job = None; self.say("loader", None, "its thread died".into(), now); } } }
        // (the first look waits for the chain's slot: without it a file's age is not known)
        if self.at() == 0 || (self.asked_at != 0 && now < self.asked_at + FILES_EVERY) { return; }
        let m = self.m.as_ref().map(|x| &x.1) != Some(&self.k.model);
        if !m && std::mem::take(&mut self.not_taken) {
            // (the control file asks for the file in force again after another one was refused: the switch script waits for this line)
            self.errs.remove("model");
            let (name, sh) = { let x = &self.m.as_ref().unwrap().0; (x.name.clone(), x.sha256.clone()) };
            self.line(format!("  SW1 model {name} ({}..) is in force again: it never left, the one asked for after it was not taken", &sh[..8]));
            self.rec(serde_json::json!({"ev": "sw1_file", "what": "model", "ok": true, "again": true, "name": name, "sha256": sh}), now);
        }
        // (the records wait for the first model: its patterns make them)
        if !m && self.start.is_some() { return; }
        self.asked_at = now.max(1);
        let w = Want { model: m.then(|| self.k.model.clone()), state: self.start.is_none().then(|| self.k.state.clone()), save: self.k.save.clone().filter(|_| self.k.own_save), at: self.at(), age_h: self.k.age_h };
        if self.inline { let g = load(w); self.take(g, now); return; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        match std::thread::Builder::new().name("sw1-load".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); let _ = tx.send(load(w)); }) { Ok(_) => self.job = Some(rx), Err(e) => self.say("loader", None, format!("no thread: {e}"), now) }
    }
    fn say(&mut self, what: &'static str, f: Option<&Fl>, e: String, now: u64) {
        if self.errs.get(what) == Some(&e) { return; }
        self.n.refused += 1;
        self.rec(serde_json::json!({"ev": "sw1_file", "what": what, "ok": false, "path": f.and_then(|f| f.path.clone()), "sha256": f.and_then(|f| f.sha.clone()), "err": e}), now);
        self.line(format!("  SW1 {what} NOT loaded ({e}): {}", if what == "model" && self.m.is_some() { "the old one stays" } else { "nothing is named until it is there" }));
        self.errs.insert(what, e);
    }
    fn take(&mut self, g: Got, now: u64) {
        let ms = r4(g.ms);
        if let Some((f, r)) = g.model { match r {
            Err(e) => { self.not_taken = self.m.is_some(); self.say("model", Some(&f), e, now) }
            Ok(m) => {
                let old = self.m.as_ref().map(|m| m.0.sha256.clone());
                self.rec(serde_json::json!({"ev": "sw1_file", "what": "model", "ok": true, "name": m.name, "sha256": m.sha256, "was": old, "path": f.path, "ms": ms, "trees": m.trees(), "patterns": m.all.n, "slot": m.slot(), "trained_on": m.head["trained_on"], "made": m.head["made"], "rule": m.head["rule"]}), now);
                self.line(format!("  SW1 model {} -> {} ({}..), in force from the end of slot {} on", old.as_ref().map_or("none".into(), |o| format!("{}..", &o[..8])), m.name, &m.sha256[..8], self.closed + 1));
                self.n.swaps += old.is_some() as u64; self.errs.remove("model"); self.not_taken = false;
                if let Some(c) = self.c.as_mut() { c.set_sub(&m.sub); }
                self.m = Some((m, f));
            }
        } }
        match g.start {
            Some(Err(e)) => { let f = self.k.state.clone(); self.say("state", Some(&f), e, now) }
            // (without a model there are no patterns to make further records with: read again with it)
            Some(Ok(s)) if self.m.is_some() => {
                let g = gap_h(self.at(), s.slot);
                for e in &s.not { self.rec(serde_json::json!({"ev": "sw1_file", "what": "own save", "ok": false, "err": e}), now); self.line(format!("  SW1 its own save is NOT taken as the start file ({e}): the control file's")); }
                self.rec(serde_json::json!({"ev": "sw1_file", "what": "start", "ok": true, "from": s.from.0, "path": s.from.1, "sales": s.n, "wallets": s.wallets, "slot": s.slot, "gap_h": g, "ms": ms}), now);
                self.line(format!("  SW1 start file loaded: {} sales of {} wallets up to slot {} ({g:.1} h ago, {}) in {ms:.0} ms", s.n, s.wallets, s.slot, s.from.0));
                if g > START_OLD_H { self.line(format!("  SW1 WARNING: THE START FILE IS {g:.1} h OLD: the sellers' sales since then are missing in their records. Build it again right before a start, or let \"sw1_save\" write the arm's own")); }
                self.errs.remove("state");
                self.start = Some((s.slot, self.at(), s.n, s.wallets));
                self.c = Some(Box::new(Core::new(s.recs, self.m.as_ref().unwrap().0.sub.clone(), &self.own())));
                self.warm_from(0);
            }
            _ => {}
        }
        self.sh.ready.store(self.ready(), Ordering::Release);
    }
    fn warm_from(&mut self, slot: u32) { let s = if self.c.is_some() { self.closed.max(self.at()).max(slot) as u64 + WARM as u64 } else { 0 }; self.sh.warm.store(s, Ordering::Release); self.sh.ready.store(self.ready(), Ordering::Release); }
    /// something is missing in what this thread saw: the coins and what is open are forgotten, the sellers' records stay
    fn hole(&mut self, why: &'static str, slot: u32, now: u64) {
        self.n.holes += 1;
        if let Some(c) = self.c.as_mut() { c.forget(); }
        self.b.forget(); self.real = Real::default();
        self.warm_from(slot);
        self.rec(serde_json::json!({"ev": "sw1_file", "what": "hole", "ok": false, "why": why, "slot": self.seen}), now);
    }

    /// one executed tx of the main loop's tap
    pub fn tx(&mut self, x: &STx, now: u64) {
        let t0 = Instant::now();
        self.n.tx += 1;
        if self.clock > 0 && x.slot > self.clock + AHEAD { self.n.bad_slot += 1; return; }
        let d = self.sh.tap_drop.load(Ordering::Relaxed);
        if d != self.drops { self.drops = d; self.hole("txs dropped at a full queue", x.slot, now); }
        if self.seen != 0 && x.slot > self.seen + SILENT { self.hole("no trade for a while", x.slot, now); }
        if x.slot > self.seen { self.seen = x.slot; self.t_seen.insert(x.slot, now); if self.closed == 0 { self.closed = x.slot - 1; self.warm_from(0); } }
        if let Some(c) = self.c.as_mut() {
            for (t, r) in &x.tr { self.real.note(x.slot, &t.mint, &t.user, *r); }
            let n = &mut self.n.trades;
            sl::rows_of(x.slot, x.idx, x.fee, x.tr.iter().map(|t| t.0), &mut |r| { *n += 1; c.trade(&r); });
        }
        self.us_tx.add(t0.elapsed().as_nanos() as f32 / 1e3);
    }
    /// the clock: a slot is over `sw1_grace_ms` after the first trade of a later one was seen, or when our clock stands two slots on
    pub fn tick(&mut self, now: u64, clock: u64) {
        let c = clock.min(u32::MAX as u64) as u32;
        if c > self.clock { self.clock = c; self.t_clock = now; }
        if self.closed != 0 {
            loop {
                let t = self.closed + 1;
                if !self.t_seen.range(t + 1..).next().is_some_and(|x| now >= *x.1 + self.k.grace_ms * 1_000_000) { if self.clock >= t + 2 { self.n.forced += 1; } else { break; } }
                self.close(t, now);
            }
        }
        self.files(now);
        if now > self.last_status + STATUS_EVERY { if self.last_status != 0 { self.status(now); } self.last_status = now; }
    }
    fn close(&mut self, t: u32, now: u64) {
        #[cfg(test)]
        if self.panic_at == t { panic!("asked for by a test"); }
        #[cfg(test)]
        if self.nap.0 == t { std::thread::sleep(Duration::from_millis(self.nap.1)); }
        self.closed = t; self.n.closed += 1;
        if let Some(x) = self.t_seen.range(t + 1..).next() { self.lag.add(now.saturating_sub(*x.1) as f32 / 1e6); }
        // slot t + 1 began when our clock came to it, or when its first tx was seen if that was earlier
        let t_slot = { let c = if self.clock == t + 1 { self.t_clock } else { now }; self.t_seen.get(&(t + 1)).map_or(c, |x| c.min(*x)) };
        while self.t_seen.first_key_value().is_some_and(|x| *x.0 <= t) { self.t_seen.pop_first(); }
        let late = self.clock >= t + 2;
        self.n.closed_late += late as u64;
        let t0 = Instant::now();
        let Some(c) = self.c.as_mut() else { return };
        // how many txs a slot had: an entries feed knows it a moment later (its count must hold the places we saw)
        for s in [t.saturating_sub(4), t.saturating_sub(12)] { if c.top(s) > 0 && !c.exact(s) { if let Some(x) = arbx::feeds::poh_index().slot_total(s as u64).filter(|x| x.valid && x.txs >= c.top(s) as u64 && x.txs < 4 * c.top(s) as u64 + 2_000) { c.count(s, x.txs as u32); self.n.txs_known += 1; } else if s + 12 == t { self.n.txs_guess += 1; } } }
        c.close(t, &mut self.rows);
        self.real.upto(t);
        if t % 1024 == 0 { let c = &**c; self.real.retain(|m| c.knows(m)); }
        let mut v: Vec<Named> = Vec::new();
        if let Some((m, _)) = self.m.as_ref() {
            v = self.b.name(m, &mut self.rows, self.k.set(&m.rule, self.cap), late);
            for p in v.iter_mut() { p.real = self.real.get(&p.r.mint, &p.r.holder).filter(|r| r.1 > 0); self.n.no_balance += p.real.is_none() as u64; }
        } else { self.rows.clear(); }
        if self.sh.want.load(Ordering::Acquire) && !late && !v.is_empty() {
            let mut g = self.sh.picks.lock().unwrap_or_else(|e| e.into_inner());
            // (a main loop that stands still: what is older than this slot is of no use any more)
            g.retain(|p| p.0[0].r.s > t);
            g.push((v.clone(), t_slot));
            self.sh.n_picks.store(g.len(), Ordering::Release);
        }
        let us = t0.elapsed().as_nanos() as f32 / 1e3;
        self.us_slot.add(us); self.us_max = self.us_max.max(us);
        // ---- the names are out: the records, the paper of the slots whose longest hold is over
        for p in &v { self.rec(self.pick_json(p), now); }
        if !v.is_empty() { self.sh.launch.ask(v[0].r.s, v.iter().map(|p| p.r.mint)); }
        self.b.put(v);
        if let (Some((m, _)), Some(c)) = (self.m.as_ref(), self.c.as_ref()) {
            let sh = &self.sh;
            self.b.done(t, c, m, |s, n| { let a = sh.launch.get(&n.r.mint, s); Fact { launch: a.flatten(), launch_open: a.is_none(), ..sh.fact(s, n.r.m) } }, &mut self.done);
            let done = std::mem::take(&mut self.done);
            if t % 64 == 0 { sh.launch.upto(t); }
            for w in &done { self.n.sl1_picks += w.fact.sl1_pick as u64; self.n.launch_open += w.fact.launch_open as u64; self.rec(self.would_json(w), now); }
            self.done = done;
        }
        self.sh.closed.store(t as u64, Ordering::Release);
        if self.last_save == 0 { self.last_save = now; }
        else if self.k.save.is_some() && now > self.last_save + self.k.save_min * 60_000_000_000 { self.last_save = now; let r = self.c.as_ref().unwrap().recs.clone(); self.save(r, t, now); }
    }
    fn pick_json(&self, p: &Named) -> serde_json::Value {
        let (r, s) = (&p.r, &p.set);
        serde_json::json!({"ev": "sw1_pick", "slot": r.s, "mint": b58(&r.mint), "holder": b58(&r.holder), "nth": p.nth, "of": p.of, "chance": p.h, "worth": p.v, "bag": r.bag, "acct": p.real.map(|r| b58(&r.0)), "real": p.real.map(|r| r.1), "b": p.b_max(), "vsol": r.vref, "lim_vsol": (r.vref * (1.0 - s.drop).sqrt()).floor(),
            "rank": r.x[29], "age": r.x[1], "size": s.size as f64 / 1e9, "bars": [s.h, s.v], "limit": s.drop, "share": s.share, "late": s.late, "quiet": s.quiet, "cap": s.cap, "named_late": p.late, "clock": self.clock, "warm": self.closed as u64 >= self.sh.warm.load(Ordering::Relaxed), "model": self.m.as_ref().map(|m| m.0.sha256[..8].to_string()), "x": b64(&r.x)})
    }
    fn would_json(&self, w: &Would) -> serde_json::Value {
        let (r, f, c) = (&w.n.r, &w.fact, self.c.as_ref().unwrap());
        let z = self.b.sum.net();
        let mut j = serde_json::json!({"ev": "sw1_would", "slot": r.s, "mint": b58(&r.mint), "holder": b58(&r.holder), "nth": w.n.nth, "of": w.n.of, "chance": w.n.h, "worth": w.n.v, "size": w.n.set.size as f64 / 1e9, "tried": w.why.is_none(), "sold": w.sold.map(r4), "f": r4(w.f), "plain": r9(w.plain), "cautious": r9(w.cautious),
            "draw": w.draw.map(|g| serde_json::json!({"plain": r9(g.plain), "cautious": r9(g.cautious), "buy": g.buy, "exit": g.exit})), "txs": [c.txs(r.s), c.txs(r.s + 1)], "txs_known": c.exact(r.s), "net": [r4(z.0), r4(z.1)], "slots": self.b.sum.slots});
        if let Some(y) = w.why { j["why"] = y.into(); }
        // (a launch the live gate refuses, by its word; "apart": this one is in the sum of the refused ones)
        if let Some(y) = f.launch { j["launch"] = y.into(); }
        if w.apart { j["apart"] = true.into(); }
        for (k, v) in [("sl1_pick", f.sl1_pick), ("sl1_slot", f.sl1), ("sl1_live", f.sl1_live), ("window", f.win), ("position", f.pos), ("launch_open", f.launch_open)] { if v { j[k] = true.into(); } }
        j
    }
    /// the records' file and its list, by a thread of their own (`inline`: here)
    fn save(&mut self, r: Recs, t: u32, now: u64) {
        let Some(p) = self.k.save.clone() else { return };
        self.n.saves += 1;
        let out = self.out.clone();
        let run = move || {
            let t0 = Instant::now();
            let f = format!("{p}.sw1s");
            let a = rec::save(&f, &r, t, now / 1_000_000_000, serde_json::json!({"by": "engine"})).map_err(|e| e.to_string());
            // (the list goes last: a save that was cut short leaves the old list, whose sha256 then fits nothing)
            let l = if a.is_ok() { std::fs::read(&f).map(|b| arbx::sweep::model::sha_hex(&b)).and_then(|h| { let q = format!("{p}.json.tmp"); std::fs::write(&q, serde_json::json!({"slot": t, "sha256": h, "t": now / 1_000_000_000}).to_string()).and_then(|_| std::fs::rename(&q, format!("{p}.json"))) }).map_err(|e| e.to_string()) } else { Ok(()) };
            let _ = out.send(Out::Rec(serde_json::json!({"ev": "sw1_file", "what": "saved", "ok": a.is_ok() && l.is_ok(), "path": f, "slot": t, "sales": a.as_ref().ok().map(|x| x.0), "bytes": a.as_ref().ok().map(|x| x.1), "err": a.err().or(l.err()), "ms": r4(t0.elapsed().as_secs_f64() * 1e3), "t": now_ns()})));
        };
        if self.inline { run(); } else if std::thread::Builder::new().name("sw1-save".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); run() }).is_err() { self.n.save_errs += 1; }
    }
    pub fn json(&self) -> serde_json::Value {
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) };
        let (n, o, b) = (&self.n, Ordering::Relaxed, &self.b);
        let mut j = serde_json::json!({"slot": self.closed, "clock": self.clock, "seen": self.seen, "ready": self.ready(), "warm_from": self.sh.warm.load(o), "err": self.errs, "model": self.m.as_ref().map(|m| (&m.0.name, &m.0.sha256[..12])), "swaps": n.swaps, "refused": n.refused,
            "tx": n.tx, "trades": n.trades, "closed": n.closed, "closed_late": n.closed_late, "forced": n.forced, "holes": n.holes, "bad_slot": n.bad_slot, "tap_drop": self.sh.tap_drop.load(o), "txs_known": n.txs_known, "txs_worked_out": n.txs_guess,
            "us": {"tx": pc(&self.us_tx), "slot": pc(&self.us_slot), "slot_max": self.us_max}, "ms_after_slot": pc(&self.lag), "saves": n.saves, "save_errs": n.save_errs});
        if let Some(c) = &self.c {
            j["records"] = serde_json::json!({"sales": c.recs.len(), "sellers": c.recs.wallets(), "start": self.start.map(|s| serde_json::json!({"slot": s.0, "gap_h": gap_h(s.1, s.0), "sales": s.2})), "coins": c.coins(), "born_here": c.n.births, "not_from_birth": c.n.unborn, "off_curve": c.n.off_curve, "late_trades": c.n.late, "breaks": c.n.breaks, "rows": c.n.rows, "sales_seen": c.n.sales, "balances": self.real.len()});
        }
        let (z, (p, q)) = (&b.sum, b.sum.net());
        j["names"] = serde_json::json!({"named": b.named, "slots": b.slots, "no_balance": n.no_balance, "tried": z.slots, "not_tried": b.no, "lost": b.lost, "waiting": b.waiting(), "sellers_too": n.sl1_picks});
        j["paper"] = serde_json::json!({"buys": r4(z.buys), "plain": r9(z.plain), "cautious": r9(z.cautious), "fees": r9(z.fees()), "net": r9(p), "net_cautious": r9(q), "drawn": {"buys": z.fills, "wins": z.wins, "net": r9(z.d_plain - z.fees()), "net_cautious": r9(z.d_cautious - z.fees())}});
        // apart from it: the coins a live arm refuses for their launch, as if they could be bought
        let z = &b.refused; let (p, q) = z.net();
        j["refused"] = serde_json::json!({"tried": z.slots, "buys": r4(z.buys), "net": r9(p), "net_cautious": r9(q), "drawn": {"buys": z.fills, "wins": z.wins, "net": r9(z.d_plain - z.fees()), "net_cautious": r9(z.d_cautious - z.fees())}, "not_known": n.launch_open});
        j
    }
    fn status(&mut self, now: u64) {
        let mut j = self.json();
        let z = self.sh.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        j["ev"] = "sw1_status".into(); j["mode"] = if z.live { "live" } else { "log" }.into();
        if z.held { j["held"] = true.into(); j["why"] = z.why.clone().into(); }
        let (b, n, warm) = (&self.b, &self.n, self.sh.warm.load(Ordering::Relaxed));
        let (p, q) = b.sum.net();
        self.line(format!("SW1 status: {} | {} | start file {} | slot {} | named {} in {} slots, tried {} | paper {:.1} buys net {p:+.3} / {q:+.3} ◎ (plain / cautious) | coins {} | dropped {} holes {} late {} | slot {:.0} / {:.0} us, {:.0} ms after its end",
            if z.live { "LIVE" } else if z.held { "LOG (live HELD)" } else { "LOG" },
            if !self.ready() { format!("NOT READY: {}", self.errs.iter().map(|(k, e)| format!("{k}: {e}")).collect::<Vec<_>>().join("; ")) } else if (self.closed as u64) < warm { format!("warming up, {} slots left", warm - self.closed as u64) } else { self.m.as_ref().unwrap().0.name.clone() },
            self.start.map_or("not loaded".into(), |s| { let a = gap_h(s.1, s.0); format!("{a:.1} h old at the start{}", if a > START_OLD_H { " (OVER 2 h)" } else { "" }) }),
            self.closed, b.named, b.slots, b.sum.slots, b.sum.buys, self.c.as_ref().map_or(0, |c| c.coins()), self.sh.tap_drop.load(Ordering::Relaxed), n.holes, n.closed_late, self.us_slot.pct().0, self.us_slot.pct().1, self.lag.pct().0));
        self.rec(j, now);
    }
    pub fn finish(&mut self) -> serde_json::Value {
        if self.k.save.is_some() { if let Some(c) = self.c.as_ref() { let (r, i) = (c.recs.clone(), std::mem::replace(&mut self.inline, true)); self.save(r, self.closed, now_ns()); self.inline = i; } }
        self.json()
    }
}
fn b64(x: &[f32; NF]) -> String { let mut b = [0u8; NF * 4]; for (o, v) in b.chunks_exact_mut(4).zip(x) { o.copy_from_slice(&v.to_le_bytes()); } base64::engine::general_purpose::STANDARD_NO_PAD.encode(b) }

/// what its thread is told
pub enum XIn { Tx(STx), Set(Box<KeysW>), Finish(crossbeam_channel::Sender<serde_json::Value>), Stop }
/// ON ITS OWN THREAD: a panic in here ends this arm alone
fn core_thread(mut k: Box<Ker>, q: crossbeam_channel::Receiver<XIn>, clock: Arc<Shared>) {
    arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE);
    let (sh, out) = (k.sh.clone(), k.out.clone());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loop {
        let mut m = q.recv_timeout(Duration::from_millis(2));
        // (what waits is worked off first: the clock is asked every so many txs)
        for _ in 0..64 {
            match m {
                Ok(XIn::Tx(x)) => k.tx(&x, now_ns()), Ok(XIn::Set(x)) => k.set(*x),
                Ok(XIn::Finish(r)) => { let _ = r.send(k.finish()); return; }
                Ok(XIn::Stop) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => break,
            }
            m = q.try_recv().map_err(|e| if e == crossbeam_channel::TryRecvError::Empty { crossbeam_channel::RecvTimeoutError::Timeout } else { crossbeam_channel::RecvTimeoutError::Disconnected });
        }
        // (one that was taken but not worked off is not lost)
        if let Ok(x) = m { match x { XIn::Tx(x) => k.tx(&x, now_ns()), XIn::Set(x) => k.set(*x), XIn::Finish(r) => { let _ = r.send(k.finish()); return; } XIn::Stop => return } }
        k.tick(now_ns(), clock.cur_slot());
    }));
    if let Err(e) = r {
        let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        sh.dead.store(true, Ordering::Release); sh.ready.store(false, Ordering::Release);
        let _ = out.send(Out::Rec(serde_json::json!({"ev": "sw1_file", "ok": false, "what": "arm died", "err": why, "t": now_ns()})));
        let _ = out.send(Out::Line(format!("  SW1: its thread DIED ({why}): SWEEP is off for this run (nothing else is touched)")));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
pub struct Sw1 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>, pub used: bool, pub mode: M3, pub k: KeysW,
    /// the arm's queue: Some = it runs (on_exec's one branch)
    pub tap: Option<crossbeam_channel::Sender<XIn>>, h: Option<std::thread::JoinHandle<()>>, pub sh: Arc<ShW>, pub(super) dead: bool, set_due: bool, fact_at: u64, pub us_tap: Ring, /// the sending part (ps114_sw1live.rs)
    pub lv: super::ps114_sw1live::LvW, pub ctl_changes: u64, pub ctl_errors: u64, pub no_threads: bool,
    #[cfg(test)]
    pub parked: Option<(Box<Ker>, crossbeam_channel::Receiver<XIn>)>,
}
impl Default for Sw1 {
    fn default() -> Sw1 { Sw1 { ctl: None, used: false, mode: M3::Off, k: KeysW::default(), tap: None, h: None, sh: Arc::new(ShW::default()), dead: false, set_due: false, fact_at: 0, us_tap: Ring::default(), lv: Default::default(), ctl_changes: 0, ctl_errors: 0, no_threads: cfg!(test),
        #[cfg(test)]
        parked: None } }
}
impl PsLive {
    pub(super) fn sw1_start(&mut self) {
        self.sw1 = Sw1 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.sw1_ctl_check(true);
    }
    pub(super) fn sw1_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.sw1.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.sw1.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.sw1.ctl.as_mut() { c.1 = mt; }
        let (cur, cap) = (self.sw1.k.clone(), self.cfg.size_cap);
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b, &cur, cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}", &cur, cap), Err(e) => Err(e.to_string()) };
        self.sw1_apply(got, &path);
    }
    fn sw1_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip112").is_none() { r["dip112"] = true.into(); } r["t"] = now_ns().into();
        self.rec(r);
        self.line(l);
    }
    fn sw1_state(&self) -> serde_json::Value {
        let mut j = serde_json::json!({K_MODE: self.sw1.mode.s()});
        for (k, v) in self.sw1.k.state() { j[k] = v; }
        j
    }
    /// apply the parsed control keys (the tests call it directly)
    pub(super) fn sw1_apply(&mut self, got: Result<CtlW, String>, path: &str) {
        let c = match got { Ok(c) => c, Err(e) => { if self.sw1.used { self.sw1.ctl_errors += 1; self.sw1_out(false, serde_json::json!({"key": "the file", "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip112: the control file is not taken ({e}): nothing changes")); } return } };
        if c.any && (matches!(c.mode, Kv::Val(M3::Log) | Kv::Val(M3::Live)) || !c.errs.is_empty()) { self.sw1.used = true; }
        if !self.sw1.used { return; }
        for (k, e) in c.errs.clone() {
            self.sw1.ctl_errors += 1;
            self.sw1_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip112: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.sw1_state();
        let ch = self.sw1.k != c.k;
        self.sw1.k = c.k;
        // "live" is the sending part's word
        self.sw1.lv.unset = c.unset;
        let (want, no) = self.sw1_lv_want(match c.mode { Kv::Absent => Some(M3::Off), Kv::Val(m) => Some(m), Kv::Bad => None });
        // (said once for as long as the reason is the same)
        if let Some(e) = no { self.sw1_no(&e, path); }
        self.sw1.mode = want;
        if want == M3::Off { self.sw1_thread_stop(); } else if self.sw1.tap.is_none() && !self.sw1.dead { self.sw1_thread_start(); } else if ch { self.sw1.set_due = true; self.sw1_set(); }
        self.sw1_moved(was, path);
    }
    /// a "live" that does not run now, and why
    pub(super) fn sw1_no(&mut self, e: &str, path: &str) {
        // (nobody has to write anything: it goes live by itself)
        let waits = e.starts_with("warming up") || e.starts_with("its files are not loaded");
        let mut j = serde_json::json!({"key": K_MODE, "err": e, "kept": self.sw1.mode.s(), "path": path}); if waits { j["waits"] = true.into(); }
        self.sw1_out(false, j, format!("  PRESEND LIVE LEDGER MODES dip112: \"{K_MODE}\" \"live\" {} ({e}): log", if waits { "WAITS and goes live by itself" } else { "REFUSED" }));
    }
    /// the mode and the keys are what they are now: to the sending part, and one line old -> new for every one that changed
    fn sw1_moved(&mut self, was: serde_json::Value, path: &str) {
        // (one branch until it is live once)
        if self.sw1.lv.run || self.sw1.mode == M3::Live { self.sw1_lv_sync(); }
        self.sw1_lv_say();
        let now_s = self.sw1_state();
        if now_s == was { return; }
        self.sw1.ctl_changes += 1;
        let (mut ch, mut old, mut txt) = (serde_json::json!({}), serde_json::json!({}), Vec::new());
        for (key, v) in now_s.as_object().unwrap() { if was.get(key) != Some(v) { ch[key] = v.clone(); old[key] = was.get(key).cloned().unwrap_or_default(); txt.push(format!("{key} {} -> {v}", was.get(key).cloned().unwrap_or_default())); } }
        let m = match self.sw1.mode { M3::Off => "SWEEP OFF: nothing".to_string(), M3::Live => self.sw1_lv_meaning(), _ => format!("SWEEP LOG: names the holder worth most of every coin for slot s at the end of s-2, one coin a slot, one position; {} SOL a buy on paper, nothing is sent", self.sw1.k.size) };
        self.sw1_out(true, serde_json::json!({"dip112": ch, "was": {"dip112": old}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip112: {} ({path}) | {m}", txt.join(", ")));
    }
    /// the new keys to the thread; a full queue: again at the next tick
    fn sw1_set(&mut self) {
        if !std::mem::take(&mut self.sw1.set_due) { return; }
        if let Some(t) = self.sw1.tap.as_ref() { self.sw1.set_due = matches!(t.try_send(XIn::Set(Box::new(self.sw1.k.clone()))), Err(crossbeam_channel::TrySendError::Full(_))); }
    }
    fn sw1_thread_start(&mut self) {
        let sh = Arc::new(ShW::default());
        let ker = Box::new(Ker::new(self.sw1.k.clone(), self.user, self.cfg.size_cap, self.out.clone(), sh.clone()));
        self.sw1.sh = sh; self.sw1.fact_at = 0;
        let (tx, rx) = crossbeam_channel::bounded::<XIn>(Q_TAP);
        #[cfg(test)]
        if self.sw1.no_threads { self.sw1.tap = Some(tx); self.sw1.parked = Some((ker, rx)); return; }
        let clock = self.sh.clone();
        match std::thread::Builder::new().name("sw1-core".into()).spawn(move || core_thread(ker, rx, clock)) {
            Ok(h) => { self.sw1.tap = Some(tx); self.sw1.h = Some(h); }
            Err(e) => { self.rec(serde_json::json!({"ev": "sw1_file", "ok": false, "what": "no thread", "err": e.to_string(), "t": now_ns()})); self.line(format!("  SW1: no thread ({e}): off")); }
        }
    }
    /// (never waits: the thread ends on the Stop, or when the queue's sender goes, and gives its memory back itself)
    fn sw1_thread_stop(&mut self) {
        if let Some(t) = self.sw1.tap.take() { if !self.sw1.no_threads { let _ = t.try_send(XIn::Stop); } }
        self.sw1.h = None;
        if let Some(z) = self.sw1.sh.sl1.lock().unwrap_or_else(|e| e.into_inner()).take() { z.tell.store(false, Ordering::Release); }
    }
    /// ONCE A SLOT: the coins T2, RA or BOTH have an armed window on, whether another arm holds a position, whether SELLER is live; SELLER's list
    fn sw1_facts(&mut self) {
        let s = self.sh.cur_slot();
        if s == self.sw1.fact_at || self.sw1.tap.is_none() { return; }
        self.sw1.fact_at = s;
        let armed = self.wins.values().filter(|w| w.disarmed.is_none() && !self.x90_arm_of(w.id).is_some_and(ps90_x::sellers)).map(|w| sl::id8(&w.mint)).collect();
        let pos = self.pos.values().any(|p| p.land.0 < s && self.x90_arm_of(p.w) != Some(ps90_x::SW1));
        self.sw1.sh.fact_put(SlotFact { slot: s, armed, pos, sl1_live: self.sl1.lv.on && self.sl1.tap.is_some() });
        let mut g = self.sw1.sh.sl1.lock().unwrap_or_else(|e| e.into_inner());
        let now = self.sl1.tap.is_some().then_some(&self.sl1.sh);
        if g.as_ref().map(Arc::as_ptr) != now.map(Arc::as_ptr) { if let Some(z) = g.as_ref() { z.tell.store(false, Ordering::Release); } if let Some(z) = now { z.tell.store(true, Ordering::Release); } *g = now.cloned(); }
    }
    pub(super) fn sw1_tick(&mut self) {
        self.sw1_ctl_check(false);
        self.sw1_set();
        self.sw1_facts();
        if self.sw1.tap.is_some() && !self.sw1.dead && (self.sw1.sh.dead.load(Ordering::Acquire) || self.sw1.h.as_ref().is_some_and(|h| h.is_finished())) {
            self.sw1.dead = true;
            self.sw1_thread_stop();
            self.rec(serde_json::json!({"ev": "sw1_file", "ok": false, "what": "thread died", "t": now_ns()}));
            self.line("  SW1: its thread DIED: the SWEEP arm is off for this run (nothing else is touched)".into());
            // (a coin it holds is sold by its rules all the same: they run on the main loop)
            if self.sw1.mode == M3::Live { let was = self.sw1_state(); self.sw1.mode = M3::Log; self.sw1.lv.held = true; self.sw1_moved(was, "its thread died"); }
        }
        // a "live" that waited for the files or for the first slots
        if self.sw1.lv.asked && self.sw1.mode == M3::Log { let was = self.sw1_state(); let path = self.sw1.ctl.as_ref().map_or(String::new(), |c| c.0.clone()); if self.sw1_lv_again(&path) { self.sw1_moved(was, &path); } }
        if self.sw1.lv.run { self.sw1_lv_tick(); }
    }
    pub(super) fn sw1_fs(&self) -> Option<serde_json::Value> { self.sw1.used.then(|| self.sw1_state()) }
    /// run_end: the arm's numbers (waits up to 5 s: it writes its records first); None: "sw1" never on
    pub(super) fn sw1_finish(&mut self) -> Option<serde_json::Value> {
        if !self.sw1.used { return None; }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let mut j = match self.sw1.tap.take() {
            #[cfg(test)]
            Some(_) if self.sw1.no_threads => self.sw1.parked.as_mut().map(|p| p.0.finish()).unwrap_or_else(|| serde_json::json!({})),
            Some(t) => if t.send_timeout(XIn::Finish(tx), Duration::from_secs(1)).is_ok() { rx.recv_timeout(Duration::from_secs(4)).unwrap_or_else(|_| serde_json::json!({"err": "no answer from its thread"})) } else { serde_json::json!({"err": "its queue is full"}) },
            None => serde_json::json!({}),
        };
        let p = self.sw1.us_tap.pct();
        j["mode"] = self.sw1.mode.s().into(); j["dead"] = self.sw1.dead.into(); j["ctl_changes"] = self.sw1.ctl_changes.into(); j["ctl_errors"] = self.sw1.ctl_errors.into(); j["tap_us"] = serde_json::json!([p.0, p.1]); if self.sw1.lv.run { j["live"] = self.sw1_lv_json(); } j["keys"] = self.sw1_state();
        Some(j)
    }
}
#[cfg(test)]
#[path = "dip112_sw1_tests.rs"]
pub(super) mod dip112_sw1_tests;
