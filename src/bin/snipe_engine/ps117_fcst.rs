// =====================================================================================================================
// dip113 stage 2, THE BUYER FORECAST of SELLER2 as a yes / no ("sl2_forecast"): off (absent: nothing of this runs) | log (asked and written, nobody follows it) | on (an offer goes to the sending part
// only when the forecast of the money behind this holder's sale is over "sl2_forecast_over", 1.0 % of the buy). The pure core is src/buyers.rs (the study SELLERFIX, feat.py + fitlast.py).
// ITS OWN THREAD ("sl2-buyers"): SELLER2's thread passes trades, tries, creates and the end of each slot on and never waits for it; a full queue is a hole: the coins are forgotten.
// FAIL CLOSED: with "on" SELLER2's thread gives the offers to this thread INSTEAD of the sending part, and only what it says yes to is passed on. No file, a wrong sha256, other inputs, a model or a start file
//   older than "sl2_buyers_age_h", a coin or a holder it does not know, a queue that is full, a thread that died: no answer, so nothing is bought. SELLER's own picks need no forecast (they are SELLER's).
// "on" needs "sl2_bar" 0: the study's forecast was taught with the score and the limit chosen that way (the cut is "sl2_cut"); with another bar it is refused aloud.
// KEYS  sl2_forecast · sl2_forecast_over 1.0 · sl2_buyers_model + _sha256 (BFM1) · sl2_buyers_state + _sha256 (BFS1: the wallets' records; counts at the thread's start) · sl2_buyers_age_h 36 ·
//   sl2_buyers_save (a path prefix: .bfs1 every 30 minutes and at the end; the newer of it and the start file is taken)
// RECORDS sl2_file (what "buyers model" / "buyers state" / "buyers"), the forecast in sl2_would_fill and sl2_vers; the status' part "forecast".
// =====================================================================================================================
use super::ps111_sl2::{age_err, gap_h, read_sha, Fl, Sh2};
use super::*;
use arbx::buyers::{Core, Model, Start, DAY, NX};
use arbx::feeds::clock::now_ns;
use arbx::seller::two::book::Pick2;
use arbx::seller::Row;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FMode { #[default] Off, Log, On }
#[derive(Clone, Debug, PartialEq)]
pub struct FKeys { pub mode: FMode, pub over: f64, pub model: Fl, pub state: Fl, pub age_h: f64, pub save: Option<String> }
impl Default for FKeys { fn default() -> FKeys { FKeys { mode: FMode::Off, over: 1.0, model: Fl::default(), state: Fl::default(), age_h: 36.0, save: None } } }
pub const KEYS4: [&str; 8] = ["sl2_forecast", "sl2_forecast_over", "sl2_buyers_model", "sl2_buyers_model_sha256", "sl2_buyers_state", "sl2_buyers_state_sha256", "sl2_buyers_age_h", "sl2_buyers_save"];
impl FKeys {
    /// only what differs from "absent" stands in the state
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let v = |k: &FKeys| -> [serde_json::Value; 8] { [match k.mode { FMode::Off => "off", FMode::Log => "log", FMode::On => "on" }.into(), k.over.into(), k.model.path.clone().into(), k.model.sha.clone().into(), k.state.path.clone().into(), k.state.sha.clone().into(), k.age_h.into(), k.save.clone().into()] };
        KEYS4.into_iter().zip(v(self)).zip(v(&FKeys::default())).filter(|x| x.0 .1 != x.1).map(|x| x.0).collect()
    }
}
const SAVE_EVERY: u64 = 30 * 60_000_000_000;
const Q: usize = 65_536;

pub struct AskF { pub m: u64, pub g: u64, pub sc: f32, pub limit: f32 }
impl AskF { pub fn of(p: &Pick2) -> AskF { AskF { m: arbx::seller::id8(&p.mint), g: p.holder, sc: p.sc as f32, limit: p.limit as f32 } } }
pub enum F { Row(Row), New(u64, u32, bool), Try(u32, u64, u64), /// slot t is over: its questions for t + 2, and (on) the offers to pass on with the time t + 1 began
    Close(Box<Cl>), Hole, Set(Box<FKeys>), Finish(crossbeam_channel::Sender<serde_json::Value>) }
pub struct Cl { pub t: u32, pub lead: u8, pub asks: Vec<AskF>, pub push: Option<(Vec<Pick2>, u64)>, /// more questions of the same slot (its end was told already)
    pub again: bool, pub at: u64 }
type Key = (u32, u64, u64, u32);
#[derive(Default)]
pub struct ShF { said: Mutex<FxHashMap<Key, Option<f32>>>, pub lost: AtomicU64, pub dead: AtomicBool, pub ready: AtomicBool, state: Mutex<serde_json::Value> }
impl ShF {
    /// what was said of an offer: None: nothing (yet), Some(None): it does not know the coin or the holder
    pub fn get(&self, p: &Pick2) -> Option<Option<f32>> { self.said.lock().unwrap_or_else(|e| e.into_inner()).get(&(p.slot, arbx::seller::id8(&p.mint), p.holder, (p.limit as f32).to_bits())).copied() }
}

/// THE KERNEL (its tests drive it without a thread)
pub struct KerF { k: FKeys, own: Vec<Pk>, out: crossbeam_channel::Sender<Out>, pub sh: Arc<ShF>, two: Arc<Sh2>, core: Option<Core>, m: Option<(Model, Fl)>, /// the model file that was asked for last; the refusal that was said last
    asked: Option<Fl>, said: Option<String>, lost: u64, last_save: u64, us_slot: Ring, us_ask: Ring, ms_push: Ring, n: [u64; 6], from: serde_json::Value }
impl KerF {
    pub fn new(k: FKeys, own: Vec<Pk>, out: crossbeam_channel::Sender<Out>, two: Arc<Sh2>) -> KerF { KerF { k, own, out, sh: Default::default(), two, core: None, m: None, asked: None, said: None, lost: 0, last_save: 0, us_slot: Ring::default(), us_ask: Ring::default(), ms_push: Ring::default(), n: [0; 6], from: serde_json::Value::Null } }
    fn rec(&self, mut v: serde_json::Value) { v["ev"] = "sl2_file".into(); v["t"] = now_ns().into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    /// a sleeping record that could not be read: nothing is said any more until a start file is named again
    fn ill(&mut self) -> bool { let Some(e) = self.core.as_ref().and_then(|c| c.sick.clone()) else { return false }; self.core = None; self.no("buyers state", e); true }
    fn no(&mut self, what: &str, e: String) {
        let s = format!("{what}: {e}"); if self.said.as_ref() == Some(&s) { return; }
        self.rec(serde_json::json!({"what": what, "ok": false, "err": e})); self.line(format!("  SL2 {what} NOT taken ({e}): {}", if self.m.is_some() && what == "buyers model" { "the old one stays" } else { "NO FORECAST: with \"sl2_forecast\" on nothing is bought" })); self.said = Some(s);
    }
    /// the start file: the control file's, or the thread's own save when that is newer
    fn start(&mut self, at: u32) {
        let own = self.k.save.as_ref().and_then(|p| { let j: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{p}.json")).ok()?).ok()?; Some((Fl { path: Some(format!("{p}.bfs1")), sha: Some(j["sha256"].as_str()?.to_string()) }, j["slot"].as_u64()? as u32)) });
        let get = |f: &Fl| -> std::result::Result<(String, Start), String> { let (p, b) = read_sha(f, "sl2_buyers_state")?; let s = Start::from_bytes(&b, None).map_err(|e| format!("{p}: {e}"))?; match age_err(at, s.slot, self.k.age_h, "sl2_buyers_age_h") { Some(e) => Err(format!("{p}: {e}")), None => Ok((p, s)) } };
        let a = get(&self.k.state); let b = own.as_ref().filter(|o| a.as_ref().map_or(true, |a| o.1 > a.1.slot)).map(|o| get(&o.0));
        let (word, r) = match b { Some(Ok(x)) => ("own save", Ok(x)), Some(Err(e)) => { self.rec(serde_json::json!({"what": "buyers own save", "ok": false, "err": e})); ("control file", a) } None => ("control file", a) };
        match r {
            Err(e) => self.no("buyers state", e),
            Ok((p, s)) => {
                let (n, g) = (s.key.len(), gap_h(at, s.slot)); let sha = s.sha256.clone(); let slot = s.slot; let dir = std::path::Path::new(&p).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")); let (mut c, e) = Core::asleep(&self.own, s, dir); c.every = DAY; if let Some(e) = e { self.line(format!("  SL2 buyer forecast: its start file's records stay in memory: {e}")); }
                self.from = serde_json::json!({"from": word, "slot": slot, "gap_h": g, "wallets": n}); self.rec(serde_json::json!({"what": "buyers state", "ok": true, "from": word, "path": p, "sha256": sha, "wallets": n, "slot": slot, "gap_h": g}));
                self.line(format!("  SL2 buyer forecast: start file taken ({word}): {n} wallets up to slot {slot} ({g:.1} h ago)")); self.core = Some(c); self.said = None;
            }
        }
    }
    /// the model of the control file, once for each new name; too old: said, and no answer while it is
    fn model(&mut self, at: u32) {
        if self.asked.as_ref() != Some(&self.k.model) {
            self.asked = Some(self.k.model.clone());
            match read_sha(&self.k.model, "sl2_buyers_model").and_then(|(p, b)| Model::from_bytes(&b, None).map_err(|e| format!("{p}: {e}"))).and_then(|m| age_err(at, m.slot, self.k.age_h, "sl2_buyers_age_h").map_or(Ok(()), Err).map(|_| m)) {
                Err(e) => self.no("buyers model", e),
                Ok(m) => { self.rec(serde_json::json!({"what": "buyers model", "ok": true, "name": m.name, "sha256": m.sha256, "trees": m.trees(), "slot": m.slot, "gap_h": gap_h(at, m.slot), "upto": m.head["upto"]})); self.line(format!("  SL2 buyer forecast: model {} ({}..), {} trees", m.name, &m.sha256[..8], m.trees())); self.m = Some((m, self.k.model.clone())); self.said = None; }
            }
        }
    }
    fn old(&self, at: u32) -> Option<String> { self.m.as_ref().and_then(|m| age_err(at, m.0.slot, self.k.age_h, "sl2_buyers_age_h")) }
    pub fn msg(&mut self, m: F) -> bool {
        let l = self.sh.lost.load(Ordering::Relaxed);
        if l != self.lost { self.lost = l; self.n[5] += 1; if let Some(c) = self.core.as_mut() { c.forget_coins(); } self.rec(serde_json::json!({"what": "buyers", "ok": false, "err": "its queue was full: a hole, the coins are forgotten", "lost": l})); }
        if self.core.is_none() { let s = match &m { F::Row(r) => r.slot, F::Close(c) => c.t, _ => 0 }; if s > 0 && self.said.is_none() { self.start(s); } }
        match m {
            F::Row(r) => if let Some(c) = self.core.as_mut() { c.trade(&r); },
            F::New(m, s, y) => if let Some(c) = self.core.as_mut() { c.create(m, s, y); },
            F::Try(s, m, g) => if let Some(c) = self.core.as_mut() { c.try_(s, m, g); },
            F::Hole => if let Some(c) = self.core.as_mut() { c.forget_coins(); },
            F::Set(k) => { if k.state != self.k.state { self.said = None; } self.k = *k; }
            F::Close(c) => self.close(*c),
            F::Finish(r) => { let j = self.json(); self.save(true); let _ = r.send(j); return false; }
        }
        true
    }
    fn close(&mut self, q: Cl) {
        let t0 = Instant::now(); let t = q.t;
        if !q.again { if let Some(c) = self.core.as_mut() { c.close(t); } self.ill(); self.us_slot.add(t0.elapsed().as_nanos() as f32 / 1e3); self.model(t); }
        let old = self.old(t); let ready = self.core.is_some() && self.m.is_some() && old.is_none(); if self.sh.ready.swap(ready, Ordering::AcqRel) && !ready { if let Some(e) = old { self.no("buyers model in force", e); } }
        let mut say: Vec<(Key, Option<f32>)> = Vec::new();
        if let (true, Some(c), Some((m, _))) = (ready, self.core.as_mut(), self.m.as_ref()) {
            let mut x = [0f32; NX];
            for a in &q.asks { let key = (t + 2, a.m, a.g, a.limit.to_bits()); if say.iter().any(|s| s.0 == key) || !a.sc.is_finite() { continue; } let b = Instant::now(); let f = c.ask(a.m, a.g, &mut x).then(|| m.say(&x, a.sc, a.limit, q.lead)); self.us_ask.add(b.elapsed().as_nanos() as f32 / 1e3); self.n[0] += 1; self.n[1] += f.is_some_and(|f| f as f64 > self.k.over) as u64; self.n[2] += f.is_none() as u64; say.push((key, f)); }
        } else { self.n[3] += q.asks.len() as u64; }
        if self.ill() { for s in &mut say { s.1 = None; } self.sh.ready.store(false, Ordering::Release); }
        if let Some((v, t_slot)) = q.push {
            // YES only: SELLER's own picks, and what the forecast puts over the bar
            let v: Vec<Pick2> = v.into_iter().filter(|p| p.own || say.iter().any(|s| s.0 .1 == arbx::seller::id8(&p.mint) && s.0 .2 == p.holder && s.0 .3 == (p.limit as f32).to_bits() && s.1.is_some_and(|f| f as f64 > self.k.over))).collect();
            if !v.is_empty() { let mut g = self.two.picks.lock().unwrap_or_else(|e| e.into_inner()); g.retain(|p| p.0[0].slot + 1 > t); g.push((v, t_slot)); self.two.n_picks.store(g.len(), Ordering::Release); self.n[4] += 1; }
            self.ms_push.add(now_ns().saturating_sub(q.at) as f32 / 1e6);
        }
        let mut g = self.sh.said.lock().unwrap_or_else(|e| e.into_inner()); g.extend(say); if t % 64 == 0 { g.retain(|k, _| k.0 + 96 > t); } drop(g);
        if t % 16 == 0 && !q.again { *self.sh.state.lock().unwrap_or_else(|e| e.into_inner()) = self.json(); self.save(false); }
    }
    fn save(&mut self, end: bool) {
        let (Some(p), Some(c)) = (self.k.save.clone(), self.core.as_ref()) else { return }; let now = now_ns(); if self.last_save == 0 { self.last_save = now; } if !end && now < self.last_save + SAVE_EVERY { return; } self.last_save = now;
        let (b, slot, n, out) = (c.save(), c.closed(), c.wallets(), self.out.clone());
        let run = move || { let put = |x: &str, b: &[u8]| { let q = format!("{p}.{x}.tmp"); std::fs::write(&q, b).and_then(|_| std::fs::rename(&q, format!("{p}.{x}"))) };
            let q = format!("{p}.bfs1.tmp"); let r = std::fs::File::create(&q).and_then(|f| b.write(f)).and_then(|(sha, _)| { std::fs::rename(&q, format!("{p}.bfs1"))?; put("json", serde_json::json!({"slot": slot, "sha256": sha}).to_string().as_bytes()) }); let _ = out.send(Out::Rec(serde_json::json!({"ev": "sl2_file", "what": "buyers saved", "ok": r.is_ok(), "err": r.err().map(|e| e.to_string()), "slot": slot, "wallets": n, "t": now_ns()}))); };
        if end { run(); } else { let _ = std::thread::Builder::new().name("sl2-bsave".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); run() }); }
    }
    pub fn json(&self) -> serde_json::Value {
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) }; let n = &self.n;
        serde_json::json!({"ready": self.sh.ready.load(Ordering::Relaxed), "why_not": self.said, "over": self.k.over, "model": self.m.as_ref().map(|m| (&m.0.name, &m.0.sha256[..12])), "start": self.from, "asked": n[0], "yes": n[1], "unknown": n[2], "no_answer": n[3], "slots_passed_on": n[4], "holes": n[5],
            "core": self.core.as_ref().map(|c| serde_json::json!({"wallets": c.wallets(), "awake": c.awake(), "wake_us": c.wake_us(), "coins": c.coins(), "mb": c.bytes() >> 20, "trades": c.n.trades, "tries": c.n.tries, "late": c.n.late, "unborn": c.n.unborn, "breaks": c.n.breaks, "wallets_gone": c.n.wallets_gone, "coins_gone": c.n.coins_gone})), "us": {"slot": pc(&self.us_slot), "ask": pc(&self.us_ask)}, "ms_to_pass_on": pc(&self.ms_push)})
    }
}
/// SELLER2's thread holds this end of it
pub struct Fcst { q: Option<crossbeam_channel::Sender<F>>, pub sh: Arc<ShF>, #[cfg(test)] pub ker: Option<Box<KerF>> }
impl Fcst {
    pub fn start(k: FKeys, own: Vec<Pk>, out: crossbeam_channel::Sender<Out>, two: Arc<Sh2>, inline: bool) -> Fcst {
        let mut k = KerF::new(k, own, out.clone(), two); let sh = k.sh.clone();
        #[cfg(test)]
        if inline { return Fcst { q: None, sh, ker: Some(Box::new(k)) }; }
        let _ = inline;
        let (q, rx) = crossbeam_channel::bounded::<F>(Q); let s2 = sh.clone();
        let r = std::thread::Builder::new().name("sl2-buyers".into()).spawn(move || {
            arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| while let Ok(m) = rx.recv() { if !k.msg(m) { return; } }));
            if let Err(e) = r { let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(); s2.dead.store(true, Ordering::Release); s2.ready.store(false, Ordering::Release); k.rec(serde_json::json!({"what": "buyers", "ok": false, "err": format!("its thread died: {why}")})); k.line(format!("  SL2: the buyer forecast's thread DIED ({why}): NO FORECAST, with \"sl2_forecast\" on nothing is bought; the arm goes on")); }
        });
        if let Err(e) = r { sh.dead.store(true, Ordering::Release); let _ = out.send(Out::Line(format!("  SL2: no thread for the buyer forecast ({e}): NO FORECAST"))); }
        Fcst { q: Some(q), sh, #[cfg(test)] ker: None }
    }
    pub fn feed(&mut self, m: F) {
        #[cfg(test)]
        if let Some(k) = self.ker.as_mut() { k.msg(m); return; }
        if let Some(q) = &self.q { if q.try_send(m).is_err() { self.sh.lost.fetch_add(1, Ordering::Relaxed); } }
    }
    pub fn json(&self) -> serde_json::Value { let mut j = self.sh.state.lock().unwrap_or_else(|e| e.into_inner()).clone(); if !j.is_object() { j = serde_json::json!({"ready": false}); } j["dead"] = self.sh.dead.load(Ordering::Relaxed).into(); j["lost"] = self.sh.lost.load(Ordering::Relaxed).into(); j }
    /// the run's end: its numbers (it writes its records first)
    pub fn finish(&mut self) -> serde_json::Value {
        let (tx, rx) = crossbeam_channel::bounded(1); let ok = self.q.as_ref().is_some_and(|q| q.send_timeout(F::Finish(tx), Duration::from_secs(1)).is_ok());
        if ok { rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| self.json()) } else { self.json() }
    }
}
#[cfg(test)]
#[path = "dip113_fcst_tests.rs"]
mod dip113_fcst_tests;
