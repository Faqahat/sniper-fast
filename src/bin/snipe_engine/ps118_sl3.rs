// =====================================================================================================================
// dip114 SELLER 3 ("sl3_mode"), THE NOTES: off (absent: nothing of this runs) | log | live. The rule, its forecast, its prices and its book are src/seller3.rs (the study BOOST10, frozen 28 Dec: "CAREFUL +
// S+1"). The notes are the same on log and on live. This file holds no lane, no lock and nothing of the sending part. ITS ONE WAY OUT beside journal records and lines is `Sh3::give`: the slot's yes-list, and
// only while the sending part (ps119_sl3live.rs, "live") asks for it (`dip114_the_one_way_out` reads the text of both). "live" is refused aloud in an engine that was not started with its option.
// ITS OWN THREAD ("sl3-notes"). SELLER2's thread (it must run, "sl2" log or live, with the table V3) passes trades, tries, creates and V3's list of each slot on, after its own offers are out, and never
//   waits: a full queue is a hole: the coins and what is open are forgotten. A fault in here ends the notes, nothing else.
// FAIL CLOSED: no file, a wrong sha256, other inputs, a model or a start file older than "sl3_age_h", a table that is not V3, a coin or a holder it does not know, a slot told too late: no pick. Said once.
// KEYS  sl3_mode off | log | live · sl3_model + _sha256 (SL3M: SELLER 3's twelve forests, its lines and the forecast st1_V in one file) · sl3_state + _sha256 (BFS1: the wallets' records, the same file as
//   "sl2_buyers_state"; counts at the thread's start) · sl3_age_h 36 · sl3_save (a path prefix: .bfs1 every 30 minutes and at the end; the newer of it and the start file is taken)
//   dip123: sl3_limit_x 1.0 .. 1.5 (absent: 1.5), the factor on V3's limit for the price alone (never for the forecast's inputs) · sl3_limit_split off | half (absent: off): the key's factor in half of the
//   slots, 1.5 in the other half (seller3.rs `split_new`). A pick takes its factor when it is made, by its landing slot, and keeps it: the price sent, "limit_used", the paper result. With a key the records
//   sl3_pick, sl3_settled, sl3_slot and a fill say "limit_x" and "limit_side": new | old | all
// RECORDS sl3_file (files, holes) · sl3_pick (a coin-slot it would try: both forecasts, st1_V, size, limit) · sl3_settled (27 slots later, one whose check opened: what a buy made, normal and cautious, with
//   all 13 tries and with the tries that really leave, and in how many of the 12 landing patterns the book bought it) · sl3_status each 256 slots and sl3_end: both books. The places of 13 tries are MODELLED.
// =====================================================================================================================
use super::ps111_sl2::{age_err, gap_h, read_sha, Fl, LEAD};
use super::*;
use arbx::buyers::{Core, Start, DAY, NX};
use arbx::feeds::clock::now_ns;
use arbx::seller::two::pick::{Rule, Table};
use arbx::seller::two::vers::Ntx;
use arbx::seller::Row;
use arbx::seller3::{price_of, Books, Lx, Model3, Money, Offer, Places3, Say, CUT, KNOWN, LIMIT_X, LIMIT_X_MIN, SETS, SHARE, SIZES, WAIT};
use std::collections::VecDeque;

pub const KEYS5: [&str; 16] = ["sl3_mode", "sl3_model", "sl3_model_sha256", "sl3_state", "sl3_state_sha256", "sl3_age_h", "sl3_save", "sl3_size_cap", "sl3_fee_cap", "sl3_loss_cap", "sl3_buys_day", "sl3_next_slot", "sl3_min_sold", "sl3_min_sold_small", "sl3_limit_x", "sl3_limit_split"];
/// the notes run (`on`: "log" or "live"); `live`: the file asks for live (what really runs: ps119_sl3live.rs). The sending part's four limits (lamports, buys in 24 hours): None = not said, no live
#[derive(Clone, Debug, PartialEq)]
pub struct Keys3 { pub on: bool, pub live: bool, pub model: Fl, pub state: Fl, pub age_h: f64, pub save: Option<String>, pub size_cap: Option<u64>, pub fee_cap: Option<u64>, pub loss_cap: Option<u64>, pub buys_day: Option<u64>, /// its tries are good for the next slot too
    pub next: bool, /// dip116 (ps119_sl3live.rs): the least SOL his sale must have brought (lamports, 0: not asked); a bag worth less: no try (false: 90 % of it must be gone)
    pub min_sold: u64, pub small_skip: bool, /// dip119 (ps125_sl3plan2.rs): how its tries leave; all off without its keys
    pub p2: super::ps125_sl3plan2::K2, /// dip123: the factor on V3's limit for the price; true: in half of the slots only
    pub limit_x: f64, pub limit_half: bool }
impl Default for Keys3 { fn default() -> Keys3 { Keys3 { on: false, live: false, model: Fl::default(), state: Fl::default(), age_h: 36.0, save: None, size_cap: None, fee_cap: None, loss_cap: None, buys_day: None, next: false, min_sold: 0, small_skip: false, p2: Default::default(), limit_x: LIMIT_X, limit_half: false } } }
impl Keys3 {
    /// dip123: the factor of a pick for the landing slot `s`
    pub fn lx(&self, s: u32) -> Lx { Lx::of(self.limit_x, self.limit_half, s) }
    /// for the line a person reads before he says yes ("" without a key)
    pub fn lx_words(&self) -> String { if self.limit_x == LIMIT_X && !self.limit_half { String::new() } else { format!("; THE PRICE LIMIT is V3's x {} {}", self.limit_x, if self.limit_half { format!("in HALF of the slots, x {LIMIT_X} in the other half") } else { format!("for every pick (x {LIMIT_X} without the key)") }) } }
    /// only what differs from "absent" stands in the state
    pub fn state(&self) -> Vec<(&'static str, serde_json::Value)> {
        let sol = |x: Option<u64>| serde_json::Value::from(x.map(|x| x as f64 / 1e9));
        let v = |k: &Keys3| -> [serde_json::Value; 16] { [if k.live { "live" } else if k.on { "log" } else { "off" }.into(), k.model.path.clone().into(), k.model.sha.clone().into(), k.state.path.clone().into(), k.state.sha.clone().into(), k.age_h.into(), k.save.clone().into(),
            sol(k.size_cap), sol(k.fee_cap), sol(k.loss_cap), k.buys_day.into(), if k.next { "on" } else { "off" }.into(), (k.min_sold as f64 / 1e9).into(), if k.small_skip { "skip" } else { "all" }.into(), k.limit_x.into(), if k.limit_half { "half" } else { "off" }.into()] };
        KEYS5.into_iter().zip(v(self)).zip(v(&Keys3::default())).filter(|x| x.0 .1 != x.1).map(|x| x.0).chain(self.p2.state()).collect()
    }
}
const DRAWS: usize = 12;
const SAVE_EVERY: u64 = 30 * 60_000_000_000;
const Q: usize = 65_536;
const STATUS_SLOTS: u32 = 256;

/// one holder of V3's list; for the sending part: his token account and what is really in it, the coin's SOL at the end of the slot the list was made in
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct P3 { pub mint: Pk, pub holder: Pk, pub m8: u64, pub g8: u64, pub sc: f32, pub limit: f64, pub real: Option<(Pk, u64)>, pub v: f64 }
/// a yes of the frozen rule for the sending part: `limit` as it is used (x its factor `lx`), `size` SOL by the forecast
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Yes3 { pub p: P3, pub slot: u32, pub limit: f64, pub size: f64, pub f: [f32; 2], pub lx: Lx }
/// slot t is over: V3's list for t + 2 (None: SELLER2 has no model or no table), the coin-slots left out of it before SELLER 3 saw them (told too late, no balance, off the curve)
#[derive(Default)]
pub struct Cl3 { /// when slot t + 1 began (unix ns); told too late to be tried
    pub t_slot: u64, pub late: bool, pub t: u32, pub lead: u8, pub picks: Option<Vec<P3>>, pub left_out: u32, /// the table in force is not V3
    pub not_v3: Option<String> }
pub enum G { Row(Row), New(u64, u32, bool), Try(u32, u64, u64), Close(Box<Cl3>), Hole, Set(Box<Keys3>), Finish(crossbeam_channel::Sender<serde_json::Value>) }
/// what this thread shares: the launches it asks about (the main loop answers with the live gate's own refusal), its state for SELLER2's status
#[derive(Default)]
pub struct Sh3 { pub launch: super::ps115_launch::Ask, pub lost: AtomicU64, pub dead: AtomicBool, pub ready: AtomicBool, state: Mutex<serde_json::Value>, /// the sending part wants the yes-lists (set and cleared by it alone); they wait here: (slot, best first, when the slot before it began)
    pub want: AtomicBool, pub yes: Mutex<Vec<(u32, Vec<Yes3>, u64)>>, pub n_yes: std::sync::atomic::AtomicUsize }
impl Sh3 {
    /// THE ONE WAY OUT: a slot's yes-list, best score first, to the sending part, while it asks. Never waits long: the main loop holds the lock for a swap
    fn give(&self, slot: u32, mut v: Vec<Yes3>, t_slot: u64) {
        if v.is_empty() || !self.want.load(Ordering::Acquire) { return; }
        v.sort_by(|a, b| b.p.sc.total_cmp(&a.p.sc).then(a.p.m8.cmp(&b.p.m8)).then(a.p.g8.cmp(&b.p.g8)));
        let mut g = self.yes.lock().unwrap_or_else(|e| e.into_inner());
        // (a main loop that stands still: an older slot's are of no use any more)
        g.retain(|x| x.0 >= slot); g.push((slot, v, t_slot)); self.n_yes.store(g.len(), Ordering::Release);
    }
}
/// V3's table: the best of four limits by its cautious money at 0.49, the whole bag. None: it is; Some: what it is
pub fn not_v3(t: &Table) -> Option<String> {
    let ok = match &t.rule { Rule::Best { share, c, .. } => (*share - SHARE).abs() < 1e-9 && c.len() == 4 && c.iter().zip([0.05, 0.08, 0.10, 0.15]).all(|(q, l)| (q.limit - l).abs() < 1e-9 && (q.size - 0.49).abs() < 1e-9), _ => false };
    (!ok).then(|| t.name.clone())
}
/// SELLER 3's list is made with bar 0 and cut at 6 m whatever the control file says of SELLER2; SELLER's own picks are not in it
pub fn list_of(t: &Table) -> Table { t.with(&RULES) }
pub const RULES: arbx::seller::two::book::Rules = arbx::seller::two::book::Rules { cut: Some(0.006), bar: Some(0.0), limit: None, share: None, size: None, size_max: 0.49, place: 40, own: false, by_score: false };

/// dip123: a record says its factor and its side (nothing without a key)
pub fn put_lx(j: &mut serde_json::Value, l: &Lx) { if let Some(s) = l.side { j["limit_x"] = l.x.into(); j["limit_side"] = s.into(); } }
struct Wait { p: P3, say: Say, lead: u8, /// dip123: the pick's factor on V3's limit, fixed here
    lx: Lx }
/// THE KERNEL (its tests drive it without a thread). Its only way out is the journal's queue
pub struct Ker3 { k: Keys3, own: Vec<Pk>, out: crossbeam_channel::Sender<Out>, pub sh: Arc<Sh3>, pub core: Option<Core>, m: Option<Model3>, asked: Option<Fl>, said: Option<String>, lost: u64, last_save: u64, ntx: Ntx,
    wait: VecDeque<(u32, Vec<Wait>)>, pub books: Books, from: serde_json::Value, first: u32, last: u32, pub n: N3, us_slot: Ring, us_ask: Ring, us_price: Ring }
/// `asked`: holders over 6 m · `no_answer`: while a file is missing · `unknown`: coin or holder not known · `picks`, `big`: would be tried, at 0.98 · `refused`: their launch · `no_word`: nobody said whether it is
/// refused · `not_priced`: the coin is gone or nobody knows the slot's size · `opened`: its check opened within the tries · `lost`: open when a hole came
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct N3 { pub asked: u64, pub no_answer: u64, pub unknown: u64, pub picks: u64, pub big: u64, pub refused: u64, pub no_word: u64, pub not_priced: u64, pub opened: u64, pub left_out: u64, pub lost: u64, pub holes: u64 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
pub fn money_json(m: &Money) -> serde_json::Value { serde_json::json!({"tried": r6(m.tried), "buys": r6(m.fills), "won": r6(m.won), "in_next_slot": r6(m.late), "second_position": r6(m.air), "sol": r6(m.sol), "try_fees": r6(m.fees), "normal": r6(m.plain), "cautious": r6(m.cautious), "normal_without_5_best": r6(m.n5), "cautious_without_5_best": r6(m.c5), "cautious_low": r6(m.low), "cautious_high": r6(m.high), "seen_from": m.known}) }
impl Ker3 {
    pub fn new(k: Keys3, own: Vec<Pk>, out: crossbeam_channel::Sender<Out>, sh: Arc<Sh3>) -> Ker3 { Ker3 { k, own, out, sh, core: None, m: None, asked: None, said: None, lost: 0, last_save: 0, ntx: Ntx::default(), wait: VecDeque::new(), books: Books::new(DRAWS), from: serde_json::Value::Null, first: 0, last: 0, n: N3::default(), us_slot: Ring::default(), us_ask: Ring::default(), us_price: Ring::default() } }
    fn rec(&self, ev: &str, mut v: serde_json::Value) { v["ev"] = ev.into(); v["t"] = now_ns().into(); let _ = self.out.send(Out::Rec(v)); }
    fn line(&self, l: String) { let _ = self.out.send(Out::Line(l)); }
    /// a sleeping record that could not be read: nothing is said any more until a start file is named again
    fn ill(&mut self) -> bool { let Some(e) = self.core.as_ref().and_then(|c| c.sick.clone()) else { return false }; self.core = None; self.no("state", e); true }
    fn no(&mut self, what: &str, e: String) {
        let s = format!("{what}: {e}"); if self.said.as_ref() == Some(&s) { return; }
        self.rec("sl3_file", serde_json::json!({"what": what, "ok": false, "err": e})); self.line(format!("  SL3 {what} NOT taken ({e}): {}", if self.m.is_some() && what == "model" { "the old one stays" } else { "SELLER 3 picks nothing" })); self.said = Some(s);
    }
    /// the start file: the control file's, or the thread's own save when that is newer
    fn start(&mut self, at: u32) {
        let own = self.k.save.as_ref().and_then(|p| { let j: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{p}.json")).ok()?).ok()?; Some((Fl { path: Some(format!("{p}.bfs1")), sha: Some(j["sha256"].as_str()?.to_string()) }, j["slot"].as_u64()? as u32)) });
        let get = |f: &Fl| -> std::result::Result<(String, Start), String> { let (p, b) = read_sha(f, "sl3_state")?; let s = Start::from_bytes(&b, None).map_err(|e| format!("{p}: {e}"))?; match age_err(at, s.slot, self.k.age_h, "sl3_age_h") { Some(e) => Err(format!("{p}: {e}")), None => Ok((p, s)) } };
        let a = get(&self.k.state); let b = own.as_ref().filter(|o| a.as_ref().map_or(true, |a| o.1 > a.1.slot)).map(|o| get(&o.0));
        let (word, r) = match b { Some(Ok(x)) => ("own save", Ok(x)), Some(Err(e)) => { self.rec("sl3_file", serde_json::json!({"what": "own save", "ok": false, "err": e})); ("control file", a) } None => ("control file", a) };
        match r {
            Err(e) => self.no("state", e),
            Ok((p, s)) => {
                let (n, g, sha, slot) = (s.key.len(), gap_h(at, s.slot), s.sha256.clone(), s.slot); let dir = std::path::Path::new(&p).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")); let (mut c, e) = Core::asleep(&self.own, s, dir); c.every = DAY;
                #[cfg(test)]
                if let Some(z) = c.asleep_file() { z.slow_for_test(dip114_sl3_tests::SLOW.load(Ordering::Relaxed)); }
                if let Some(e) = e { self.line(format!("  SL3 its start file's records stay in memory: {e}")); }
                self.from = serde_json::json!({"from": word, "slot": slot, "gap_h": g, "wallets": n}); self.rec("sl3_file", serde_json::json!({"what": "state", "ok": true, "from": word, "path": p, "sha256": sha, "wallets": n, "slot": slot, "gap_h": g}));
                self.line(format!("  SL3 SELLER 3 (notes only): start file taken ({word}): {n} wallets up to slot {slot} ({g:.1} h ago)")); self.core = Some(c); self.said = None;
            }
        }
    }
    /// the model of the control file, once for each new name; one that is refused leaves the old one
    fn model(&mut self, at: u32) {
        if self.asked.as_ref() == Some(&self.k.model) { return; }
        self.asked = Some(self.k.model.clone());
        match read_sha(&self.k.model, "sl3_model").and_then(|(p, b)| Model3::from_bytes(&b, None).map_err(|e| format!("{p}: {e}"))).and_then(|m| age_err(at, m.slot, self.k.age_h, "sl3_age_h").map_or(Ok(()), Err).map(|_| m)) {
            Err(e) => self.no("model", e),
            Ok(m) => { self.rec("sl3_file", serde_json::json!({"what": "model", "ok": true, "name": m.name, "sha256": m.sha256, "trees": m.trees(), "slot": m.slot, "gap_h": gap_h(at, m.slot), "upto": m.head["upto"], "places": Places3::embedded().sha256})); self.line(format!("  SL3 SELLER 3 (notes only): model {} ({}..), {} trees, taught up to slot {}", m.name, &m.sha256[..8], m.trees(), m.slot)); self.m = Some(m); self.said = None; }
        }
    }
    fn hole(&mut self) {
        self.n.holes += 1; if let Some(c) = self.core.as_mut() { c.forget_coins(); }
        self.n.lost += self.wait.iter().map(|w| w.1.len() as u64).sum::<u64>(); self.wait.clear(); self.books.forget();
    }
    pub fn msg(&mut self, m: G) -> bool {
        let l = self.sh.lost.load(Ordering::Relaxed);
        if l != self.lost { self.lost = l; self.hole(); self.rec("sl3_file", serde_json::json!({"what": "hole", "ok": false, "err": "its queue was full: the coins are forgotten", "lost": l})); }
        if self.core.is_none() { let s = match &m { G::Row(r) => r.slot, G::Close(c) => c.t, _ => 0 }; if s > 0 && self.said.is_none() { self.start(s); } }
        match m {
            G::Row(r) => { self.ntx.seen(r.slot, r.idx); if let Some(c) = self.core.as_mut() { c.trade(&r); } }
            G::New(m, s, y) => if let Some(c) = self.core.as_mut() { c.create(m, s, y); },
            G::Try(s, m, g) => if let Some(c) = self.core.as_mut() { c.try_(s, m, g); },
            G::Hole => self.hole(),
            G::Set(k) => { if k.state != self.k.state { self.said = None; } self.k = *k; }
            G::Close(c) => self.close(*c),
            G::Finish(r) => { let j = self.json(); self.rec("sl3_end", j.clone()); self.save(true); let _ = r.send(j); return false; }
        }
        true
    }
    fn close(&mut self, q: Cl3) {
        #[cfg(test)]
        if dip114_sl3_tests::FAULT.load(Ordering::Relaxed) == q.t { panic!("a fault of the test"); }
        let (t0, t) = (Instant::now(), q.t); if self.first == 0 { self.first = t; } self.last = t;
        if let Some(c) = self.core.as_mut() { c.close(t); } self.ill(); self.us_slot.add(t0.elapsed().as_nanos() as f32 / 1e3); self.model(t);
        // how many txs a slot had: the feed's own count where it has the whole slot, else from the places of the trades seen in it (as SELLER2's versions do)
        for s in [4, 12, 24].map(|k| t.saturating_sub(k)) { let top = self.ntx.top(s) as u64; if top > 0 && !self.ntx.exact(s) { if let Some(x) = arbx::feeds::poh_index().slot_total(s as u64).filter(|x| x.valid && x.txs >= top && x.txs < 4 * top + 2_000) { self.ntx.count(s, x.txs as u32); } } }
        let old = self.m.as_ref().and_then(|m| age_err(t, m.slot, self.k.age_h, "sl3_age_h"));
        let ready = self.core.is_some() && self.m.is_some() && old.is_none() && q.not_v3.is_none(); self.sh.ready.store(ready, Ordering::Release);
        if let (Some(e), true) = (old, self.core.is_some()) { self.no("model in force", e); }
        if let Some(n) = &q.not_v3 { self.no("table", format!("SELLER2's table is {n}, not V3: SELLER 3's list is V3's")); }
        self.n.left_out += q.left_out as u64;
        let list = q.picks.unwrap_or_default(); let mut w: Vec<Wait> = Vec::new();
        if let (true, Some(c), Some(m)) = (ready, self.core.as_mut(), self.m.as_ref()) {
            let mut x = [0f32; NX];
            for p in list {
                if !(p.sc > CUT) { continue; } self.n.asked += 1; let b = Instant::now();
                if !c.ask(p.m8, p.g8, &mut x) { self.n.unknown += 1; continue; }
                let say = m.say(&x, p.sc, p.limit as f32, q.lead); self.us_ask.add(b.elapsed().as_nanos() as f32 / 1e3);
                if let Some(z) = say.size { self.n.picks += 1; self.n.big += z as u64; w.push(Wait { p, say, lead: q.lead, lx: self.k.lx(t + 2) }); }
            }
        } else { self.n.no_answer += list.len() as u64; }
        if self.ill() { w.clear(); self.sh.ready.store(false, Ordering::Release); }
        if !q.late { self.sh.give(t + 2, w.iter().map(|w| Yes3 { p: w.p, slot: t + 2, limit: w.p.limit * w.lx.x, size: SIZES[w.say.size.unwrap_or(0) as usize], f: w.say.f, lx: w.lx }).collect(), q.t_slot); }
        for w in &w { self.rec("sl3_pick", Self::pick_json(t + 2, w)); }
        if !w.is_empty() { self.sh.launch.ask(t + 2, w.iter().map(|w| w.p.mint)); self.wait.push_back((t + 2, w)); }
        while self.wait.front().is_some_and(|w| w.0 + WAIT <= t) { let (s, w) = self.wait.pop_front().unwrap(); self.settle(s, w); }
        if t % 64 == 0 { self.sh.launch.upto(t); }
        if t % 16 == 0 { *self.sh.state.lock().unwrap_or_else(|e| e.into_inner()) = self.json(); self.save(false); }
        if t % STATUS_SLOTS == 0 { let j = self.json(); self.line(Self::say_line(&j)); self.rec("sl3_status", j); }
    }
    fn pick_json(s: u32, w: &Wait) -> serde_json::Value {
        let z = w.say.size.unwrap_or(0) as usize;
        let mut j = serde_json::json!({"slot": s, "mint": b58(&w.p.mint), "holder": b58(&w.p.holder), "lead": LEAD[w.lead.min(3) as usize], "score": r6(w.p.sc as f64), "limit": w.p.limit, "limit_used": r6(w.p.limit * w.lx.x), "st1_v": r6(w.say.st1 as f64), "f49": r6(w.say.f[0] as f64), "f98": r6(w.say.f[1] as f64), "size": SIZES[z]});
        put_lx(&mut j, &w.lx); j
    }
    /// slot s and the 27 behind it are over
    fn settle(&mut self, s: u32, w: Vec<Wait>) {
        let (pl, t0) = (Places3::embedded(), Instant::now()); let n = [self.ntx.txs(s - 1), self.ntx.txs(s), self.ntx.txs(s + 1)]; let mut o: Vec<Offer> = Vec::new(); let k = w.len() as f32;
        for w in &w {
            match self.sh.launch.get(&w.p.mint, s) { Some(Some(_)) => { self.n.refused += 1; continue; } None => self.n.no_word += 1, _ => {} }
            let Some(p) = self.core.as_ref().filter(|_| n[1] > 0).and_then(|c| price_of(c, w.p.m8, w.p.g8, s, w.p.limit, w.lx.x, w.lead as usize, n, pl)) else { self.n.not_priced += 1; continue };
            self.n.opened += p.opens() as u64; o.push(Offer { s, m8: w.p.m8, g8: w.p.g8, score: w.p.sc, lead: w.lead, size: w.say.size.unwrap_or(0), p });
        }
        self.us_price.add(t0.elapsed().as_nanos() as f32 / 1e3 / k.max(1.0)); if o.is_empty() { return; }
        let b = self.books.slot(s, &mut o, pl);
        for (i, f) in o.iter().enumerate().filter(|x| x.1.p.opens()) {
            let w = w.iter().find(|w| w.p.m8 == f.m8 && w.p.g8 == f.g8).unwrap(); let mut j = Self::pick_json(s, w);
            j["sold_before_at"] = if f.p.f1 > 1.0 { serde_json::Value::Null } else { r6(f.p.f1 as f64).into() }; j["txs"] = n[1].into(); j["places"] = "MODELLED".into();
            for (h, nm) in SETS.iter().enumerate() {
                let m = f.p.mean(h, f.size as usize); let v: Vec<_> = b[h].iter().filter(|b| b.at == i).collect(); let c = v.len() as f64;
                j[*nm] = serde_json::json!({"chance": r6(m[0]), "chance_next_slot": r6(m[1]), "normal": r6(m[2]), "cautious": r6(m[3]), "bought_in": v.len(), "of": DRAWS,
                    "book_normal": if c > 0.0 { Some(r6(v.iter().map(|b| b.plain).sum::<f64>() / c)) } else { None }, "book_cautious": if c > 0.0 { Some(r6(v.iter().map(|b| b.cautious).sum::<f64>() / c)) } else { None }, "end": v.iter().map(|b| b.exit).max(), "second_position": v.iter().filter(|b| b.air).count()});
            }
            self.rec("sl3_settled", j);
        }
    }
    fn save(&mut self, end: bool) {
        let (Some(p), Some(c)) = (self.k.save.clone(), self.core.as_ref()) else { return }; let now = now_ns(); if self.last_save == 0 { self.last_save = now; } if !end && now < self.last_save + SAVE_EVERY { return; } self.last_save = now;
        let (b, slot, n, out) = (c.save(), c.closed(), c.wallets(), self.out.clone());
        let run = move || { let put = |x: &str, b: &[u8]| { let q = format!("{p}.{x}.tmp"); std::fs::write(&q, b).and_then(|_| std::fs::rename(&q, format!("{p}.{x}"))) };
            let q = format!("{p}.bfs1.tmp"); let r = std::fs::File::create(&q).and_then(|f| b.write(f)).and_then(|(sha, _)| { std::fs::rename(&q, format!("{p}.bfs1"))?; put("json", serde_json::json!({"slot": slot, "sha256": sha}).to_string().as_bytes()) }); let _ = out.send(Out::Rec(serde_json::json!({"ev": "sl3_file", "what": "saved", "ok": r.is_ok(), "err": r.err().map(|e| e.to_string()), "slot": slot, "wallets": n, "t": now_ns()}))); };
        if end { run(); } else { let _ = std::thread::Builder::new().name("sl3-save".into()).spawn(move || { arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE); run() }); }
    }
    pub fn json(&self) -> serde_json::Value {
        let pc = |r: &Ring| { let p = r.pct(); serde_json::json!([p.0, p.1]) }; let n = &self.n;
        let mut j = serde_json::json!({"notes_only": !self.sh.want.load(Ordering::Relaxed), "ready": self.sh.ready.load(Ordering::Relaxed), "why_not": self.said, "model": self.m.as_ref().map(|m| (&m.name, &m.sha256[..12])), "start": self.from, "slot": self.last, "slots": self.last.saturating_sub(self.first), "hours": r6(gap_h(self.last, self.first)),
            "asked": n.asked, "no_answer": n.no_answer, "unknown": n.unknown, "left_out": n.left_out, "picks": n.picks, "at_098": n.big, "launch_refused": n.refused, "launch_not_known": n.no_word, "not_priced": n.not_priced, "opened": n.opened, "lost": n.lost, "holes": n.holes, "waiting": self.wait.len(), "draws": DRAWS, "places": "MODELLED: 13 tries drawn from the places of our 8 real ones", "fees": "failed tries paid in every number",
            "core": self.core.as_ref().map(|c| serde_json::json!({"wallets": c.wallets(), "awake": c.awake(), "wake_us": c.wake_us(), "coins": c.coins(), "mb": c.bytes() >> 20, "trades": c.n.trades, "tries": c.n.tries, "late": c.n.late, "unborn": c.n.unborn, "breaks": c.n.breaks, "wallets_gone": c.n.wallets_gone, "coins_gone": c.n.coins_gone})), "us": {"slot": pc(&self.us_slot), "ask": pc(&self.us_ask), "price": pc(&self.us_price)}});
        for (h, nm) in SETS.iter().enumerate() { let mut m = money_json(&self.books.money(h)); m["by_guess"] = (0..KNOWN.len()).map(|k| { let x = self.books.money_at(h, k); serde_json::json!([KNOWN[k], r6(x.fills), r6(x.plain), r6(x.cautious)]) }).collect::<Vec<_>>().into(); j[*nm] = m; }
        j
    }
    pub fn say_line(j: &serde_json::Value) -> String {
        let f = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0); let b = |m: &serde_json::Value| format!("{:.1} buys of {:.0} tried, {:.1} ◎ in, net {:+.3} / {:+.3} ◎, without the 5 best coins {:+.3} / {:+.3}", f(&m["buys"]), f(&m["tried"]), f(&m["sol"]), f(&m["normal"]), f(&m["cautious"]), f(&m["normal_without_5_best"]), f(&m["cautious_without_5_best"]));
        format!("SL3 SELLER 3 notes ({}places MODELLED): {} | {:.1} h | picks {} of {} asked, launch refused {} | all 13 tries: {} | the tries that really leave: {}", if j["notes_only"] == true { "nothing is sent; " } else { "beside its live tries; " }, if j["ready"] == true { "ready".to_string() } else { format!("NOT READY: {}", j["why_not"].as_str().unwrap_or("its files are not there yet")) }, f(&j["hours"]), j["picks"], j["asked"], j["launch_refused"], b(&j["all"]), b(&j["left"]))
    }
}
/// SELLER2's thread holds this end of it
pub struct Notes3 { q: Option<crossbeam_channel::Sender<G>>, pub sh: Arc<Sh3>, #[cfg(test)] pub ker: Option<Box<Ker3>> }
impl Notes3 {
    pub fn start(k: Keys3, own: Vec<Pk>, out: crossbeam_channel::Sender<Out>, sh: Arc<Sh3>, inline: bool) -> Notes3 {
        // (the thread of an earlier "log" may still be there for a moment: what it counted is not this one's)
        sh.lost.store(0, Ordering::Relaxed); sh.dead.store(false, Ordering::Relaxed); sh.ready.store(false, Ordering::Relaxed); let mut k = Ker3::new(k, own, out.clone(), sh.clone());
        #[cfg(test)]
        if inline { return Notes3 { q: None, sh, ker: Some(Box::new(k)) }; }
        let _ = inline;
        let (q, rx) = crossbeam_channel::bounded::<G>(Q); let s2 = sh.clone();
        let r = std::thread::Builder::new().name("sl3-notes".into()).spawn(move || {
            arbx::runtime::nice_this_thread(super::ps100_sl1::CORE_NICE);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| while let Ok(m) = rx.recv() { if !k.msg(m) { return; } }));
            if let Err(e) = r { let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(); s2.dead.store(true, Ordering::Release); s2.ready.store(false, Ordering::Release); k.rec("sl3_file", serde_json::json!({"what": "thread died", "ok": false, "err": why})); k.line(format!("  SL3: SELLER 3's notes DIED ({why}): they are off; nothing else is touched")); }
        });
        if let Err(e) = r { sh.dead.store(true, Ordering::Release); let _ = out.send(Out::Line(format!("  SL3: no thread for SELLER 3's notes ({e}): off"))); }
        Notes3 { q: Some(q), sh, #[cfg(test)] ker: None }
    }
    pub fn feed(&mut self, m: G) {
        #[cfg(test)]
        if let Some(k) = self.ker.as_mut() { k.msg(m); return; }
        if self.sh.dead.load(Ordering::Relaxed) { return; }
        if let Some(q) = &self.q { if q.try_send(m).is_err() { self.sh.lost.fetch_add(1, Ordering::Relaxed); } }
    }
    pub fn json(&self) -> serde_json::Value { let mut j = self.sh.state.lock().unwrap_or_else(|e| e.into_inner()).clone(); if !j.is_object() { j = serde_json::json!({"ready": false}); } j["dead"] = self.sh.dead.load(Ordering::Relaxed).into(); j["queue_lost"] = self.sh.lost.load(Ordering::Relaxed).into(); j }
    /// the run's end: its numbers (it writes its records first)
    pub fn finish(&mut self) -> serde_json::Value {
        #[cfg(test)]
        if let Some(k) = self.ker.as_mut() { let (tx, rx) = crossbeam_channel::bounded(1); k.msg(G::Finish(tx)); return rx.recv().unwrap(); }
        let (tx, rx) = crossbeam_channel::bounded(1); let ok = !self.sh.dead.load(Ordering::Relaxed) && self.q.as_ref().is_some_and(|q| q.send_timeout(G::Finish(tx), Duration::from_secs(1)).is_ok());
        if ok { rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| self.json()) } else { self.json() }
    }
}
#[cfg(test)]
#[path = "dip114_sl3_tests.rs"]
mod dip114_sl3_tests;
