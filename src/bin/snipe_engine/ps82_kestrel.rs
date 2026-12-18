// =====================================================================================================================
// dip82 KESTREL-Lite (launch sniper with model selection; owner 18 Dec 2026 ~09:47 AM PKT "build this in the engine": the AMS dip
// engine, a new arm "kestrel"; study ~/sniper-studies/sniper-launchbest-1217 (KESTREL_STRATEGY.md, VALIDATION_1218.md, FROZEN_SPEC.json),
// the FRA probe's port (branch kestrel-shadow, parity proven) whose feature / state / model code is now arbx::kestrel, shared). The keys,
// the mode machine and every pure rule: kesctl.rs. NOTHING OF KESTREL RUNS until "kestrel" reads log / probe / live (no thread, no
// state, no record, no line: one branch per arrival, per executed tx, per tick, per sender window).
// THE THREAD (kes-score): the model (sha256-checked) and the warm-start state load there (never on the event loop); every executed tx
//   with pump events goes to it in feed order (the launch history: arbx::kestrel::live::Live::on_exec_with), every standard SOL
//   non-Mayhem create's FIRST SHRED too (a clone of its tx): the state advanced to the create's slot, the 122 Lite features, the frozen
//   model; the score comes back to the event loop as a message (it wakes the loop). Its RSS is the state's (~1.2 GB MEASURED on the
//   FRA probe); off = nothing loaded.
// THE BUNDLE WINDOW (event loop, per create on the shred feeds): the create tx's own buy legs (readable or not: "create_legs_unknown"),
//   every shred tx of the create slot touching the mint (a plain buy = a bundle leg; anything else = "bundle_tx_not_a_plain_buy"), and
//   the create's own feed moving past it (the next tx of the slot on another mint, or a later slot = the window is CLOSED). The legs
//   are "known" when readable, plain and closed. "kestrel_legs_unknown": skip (default) = only known legs buy; wait = an open window
//   waits up to kestrel_bundle_wait_us after the create's first shred, then buys on the legs seen; buy = buy now on the legs seen.
// THE ENTRY (one buy per mint per run): the first-or-revert guard = min tokens out of kestrel_size_sol at the CREATE-SLOT fee
//   (kestrel_create_fee_bps 225 = 2.25%; VALIDATION_1218 issue 2a) on the curve after the create's legs (their own fees) and the bundle
//   legs, x (1 - kestrel_first_tol); the plain Lighthouse slot deadline = the create slot + 1 (the study's). kestrel_tries (2) tries,
//   one per sender pass, the lanes of the slot leader's route in rotation (the run's own pre-send routes, tips, CU limit; CU price =
//   kestrel_cu_price or the run's), v0. A pick decided after the create slot + 1 began is not sent ("late").
// SENDING (the sender thread): KESTREL'S DUE TRIES ARE ITS OWN QUEUE, WORKED AFTER EVERY OTHER ARM'S (T2 / RA / WF1 / MC2 / LC1's
//   included), ONE TRY PER PASS, a lane only with room ABOVE the reserve (half the burst) in the lane's and the global bucket.
// WINDOWS / POSITIONS: a live window on the PF1 machinery (as LC1 / MC2: the regular fill -> position -> the slot-timer exit
//   kestrel_exit_slots after the landing -> the run's sell path -> realized), in `armed` for its 2 slots; a T2 / RA / PD7 / HM1 / DEVX /
//   MC2 arm on the mint ENDS it ("superseded"); a mint armed by another arm is left alone ("blocked_armed"); LC1 is never blocked by it.
// THE RUN'S RULES: the kill switch / stop, the profit lock, the breaker's pause, the pause window end KESTREL's windows and stop new
//   buys; a blocklisted creator / create signer = no buy; fills, failed-try fees and realized results are the run's records (RUN P&L).
// RECORDS: kestrel_score (every scored create), kestrel_try (every resolved try), kestrel_fill, kestrel_exit, kestrel_realized,
//   kestrel_paper (a pick's paper value), kestrel_state (every 60 s), kestrel_stop, kestrel_load, kestrel_create_exec (the first-shred
//   own fields vs the executed create); presend_attempt / _land / presend_live_fill / _realized "kind": "kestrel";
//   presend_live_ledger_mode {dip82: {..}}; status " | KESTREL ..."; run_end "dip82_kestrel".
// =====================================================================================================================
use super::kesctl::{self as kc, Go, Keys, Legs, Mode, Modes};
use super::ps55_mh1::Kv;
use super::*;
use arbx::kestrel::live as kl;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;
use std::sync::RwLock;

/// a KESTREL window's tries leave at least this far apart (one per sender pass, a different lane each)
pub const TRY_GAP_NS: u64 = 1_000_000;
/// creates followed at once in their bundle window (more = not followed: "cap_pend")
pub const PEND_MAX: usize = 256;
/// picks followed for their paper value / tape at once
pub const PICKS_MAX: usize = 4_096;
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATE_EVERY: Duration = Duration::from_secs(60);
const SEEN_MAX: usize = 50_000;
/// watchdog: this many ACKED tries in a row the engine never saw -> back to log
pub const UNSEEN_RUN_MAX: u64 = 12;

// ---------------------------------------------------------------------------------------------------------------- the sender's view
/// a KESTREL sender window (by window id): its slots (create .. create + 1 = the deadline), the guard's min tokens out, its tries
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KW { pub lo: u64, pub hi: u64, pub min_out: u64, pub tries: u32, pub seq: u64 }
/// the keys the sender reads
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SKeys { pub sends: bool, pub cu_price: u64, pub max_open: u64 }
impl SKeys { pub fn of(k: &Keys, mode: Mode) -> SKeys { SKeys { sends: mode.sends(), cu_price: k.cu_price, max_open: k.max_open } } }
impl Default for SKeys { fn default() -> SKeys { SKeys::of(&Keys::defaults(u64::MAX), Mode::Off) } }
/// the main loop <-> sender state of KESTREL (in Shared; idle while KESTREL has no window: one relaxed load per window per pass)
pub struct ShK {
    /// window -> (its values, tries queued so far, when the last one was queued)
    wins: RwLock<FxHashMap<u64, (KW, u32, u64)>>,
    n: AtomicUsize,
    keys: RwLock<SKeys>,
    /// KESTREL's open positions (kestrel_max_open)
    pub open_pos: AtomicU64,
    pub sent: AtomicU64, pub dry: AtomicU64,
    /// tries not sent, by reason
    pub skips: Mutex<BTreeMap<&'static str, u64>>,
}
impl Default for ShK {
    fn default() -> ShK {
        ShK { wins: RwLock::new(FxHashMap::default()), n: AtomicUsize::new(0), keys: RwLock::new(SKeys::default()), open_pos: AtomicU64::new(0), sent: AtomicU64::new(0), dry: AtomicU64::new(0),
            skips: Mutex::new(BTreeMap::new()) }
    }
}
fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
impl ShK {
    #[inline]
    pub fn get(&self, id: u64) -> Option<KW> { if self.n.load(Ordering::Relaxed) == 0 { return None; } self.wins.read().unwrap_or_else(|e| e.into_inner()).get(&id).map(|x| x.0) }
    pub fn put(&self, id: u64, w: KW) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.insert(id, (w, 0, 0)); self.n.store(g.len(), Ordering::Relaxed); }
    pub fn del(&self, id: u64) { let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner()); g.remove(&id); self.n.store(g.len(), Ordering::Relaxed); }
    pub fn n_wins(&self) -> usize { self.n.load(Ordering::Relaxed) }
    pub fn keys(&self) -> SKeys { *self.keys.read().unwrap_or_else(|e| e.into_inner()) }
    pub fn set_keys(&self, k: SKeys) { *self.keys.write().unwrap_or_else(|e| e.into_inner()) = k; }
    pub fn skip(&self, why: &'static str) { *lk(&self.skips).entry(why).or_default() += 1; }
    /// THE DUE RULE (the sender's pass): the window's next try is due now -> its number (0-based). The first at once, the next ones at
    /// least TRY_GAP_NS apart, at most `tries`
    pub fn due(&self, id: u64, now: u64) -> Option<u32> {
        let mut g = self.wins.write().unwrap_or_else(|e| e.into_inner());
        let x = g.get_mut(&id)?;
        if x.1 >= x.0.tries || (x.1 > 0 && now < x.2.saturating_add(TRY_GAP_NS)) { return None; }
        x.1 += 1; x.2 = now;
        Some(x.1 - 1)
    }
}

/// a due try in KESTREL's queue
pub struct Job { pub(super) w: SWin, pub k: KW, pub i: u32 }

/// THE RATE RULE (pure): a KESTREL try takes a lane only with room ABOVE the reserve (half the burst) in its lane's and the global bucket
pub fn rate_ok(global: &send::TokenBucket, lane: &send::TokenBucket, now: u64) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + ps55_mh1::reserve(lane.burst())) { return Err("kes_reserve_lane"); }
    if !global.peek_n(now, 1 + ps55_mh1::reserve(global.burst())) { return Err("kes_reserve_global"); }
    Ok(())
}
/// the lane: the planned one (the rotation), else the route's next lanes in order; a global refusal ends the walk (pure)
pub fn pick(n: usize, ri0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "no_route";
    for k in 0..n {
        let j = (ri0 + k) % n;
        match take(j) { Ok(()) => return Ok(j), Err(e) if e == "rate_global" || e == "kes_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}

/// THE SENDER: KESTREL's queue, AFTER every other due try of the pass (LC1's included). The newest picks first; a try whose deadline
/// slot has passed is dropped; ONE try is built and written per pass, the rest wait for the next pass
#[allow(clippy::too_many_arguments)]
pub(super) fn send_pass(sh: &Shared, sc: &mut SCfg, global: &mut send::TokenBucket, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, q: &mut Vec<Job>,
                        bits62g: &FxHashMap<String, Vec<u64>>, body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) {
    q.sort_by(|a, b| b.k.seq.cmp(&a.k.seq));
    let mut built = false;
    let mut keep: Vec<Job> = Vec::new();
    for j in q.drain(..) {
        if built { keep.push(j); continue; }
        let slot = sh.cur_slot();
        if slot > j.k.hi { sh.kes.skip("kes_slot_over"); continue; }
        built = send_try(sh, sc, global, out, atx, &j.w, j.k, j.i, slot, arbx::fast::mono_ns(), bits62g, body, req, warned);
    }
    *q = keep;
}

/// ONE KESTREL TRY (a real buy). Nothing of any other window's path runs here. -> true once a try was BUILT (signed)
#[allow(clippy::too_many_arguments)]
fn send_try(sh: &Shared, sc: &mut SCfg, global: &mut send::TokenBucket, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, w: &SWin, k: KW, i: u32, slot: u64, now: u64,
            bits62g: &FxHashMap<String, Vec<u64>>, body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) -> bool {
    let t0 = arbx::fast::mono_ns();
    let keys = sh.kes.keys();
    let skip = |why: &'static str| sh.kes.skip(why);
    if !keys.sends { skip("kes_mode"); return false; }
    if slot > k.hi { skip("kes_slot_over"); return false; }
    // the run's own gate (the kill switch / stop, the profit lock, the one-position pauses, the breaker, the balance), as every arm's try
    if let Some(why) = send_gate(sh, sc.cfg.one_position, w.spend) { skip(why); return false; }
    if sh.kes.open_pos.load(Ordering::Relaxed) >= keys.max_open { skip("kes_max_open"); return false; }
    let (leader, client) = lat::leader_of(slot).unwrap_or_default();
    if sc.cfg.b43.skip_client(&client) { skip("skip_client"); return false; }
    let class = lat::class(&client);
    let rkey = if sc.routes.contains_key(class) { class } else { "default" };
    let Some(rs) = sc.routes.get_mut(rkey) else { skip("no_route"); return false };
    if rs.is_empty() { skip("no_route"); return false; }
    let off62g = sh.f47.lanes_off.load(Ordering::Acquire);
    let act62g = if off62g == 0 { None } else { ps62g::active(off62g, bits62g.get(rkey).map_or(&[][..], |v| v.as_slice())) };
    if act62g.as_ref().is_some_and(|a| a.is_empty()) { skip("lanes_off"); return false; }
    // THE ROTATION: try i of the window takes the route's lane (window id + i), the next ones in turn
    let (rn, rk0) = ps62g::plan(&act62g, rs.len(), i as usize + w.id as usize);
    let at = |j: usize| ps62g::at(&act62g, j);
    let ri0 = at(rk0);
    let ri = match pick(rn, rk0, |j| { let r = &mut rs[at(j)]; rate_ok(&*global, &r.bucket, now)?; take_rate(&mut *global, &mut r.bucket, now, || r.path.fast_budget()) }) {
        Ok(j) => at(j), Err(why) => { skip(why); return false; } };
    let path0 = (ri != ri0).then(|| rs[ri0].path.name.clone());
    let r = &mut rs[ri];
    // the run's CU price (or kestrel_cu_price), the run's tip on the path, the run's CU limit
    let (_, run_price, tip, _) = psfeeab::att_fee(&sc.cfg, None, &client, r.path.tip(0));
    let cu_price = if keys.cu_price > 0 { keys.cu_price } else { run_price };
    let cu_limit = sc.cfg.cu_limit;
    let Some((bh, bh_age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) else { skip("no_blockhash"); return false };
    if bh_age > Duration::from_secs(20) { skip("blockhash_old"); return false; }
    // THE DEADLINE: the create slot + 1 (the plain Lighthouse slot deadline: no snipe-guard config, no band, no floors)
    let deadline = k.hi;
    let gt = ps43_guard::try_ixs_k46(None, w.id, false, false, &w.g43, t0, sc.user, deadline, bh, None, |d| guard_ix_enc(sc.guard, d), |gix| {
        let (mut ixs, roles) = att_ixs_fee(sc.user, w, k.min_out, cu_limit, cu_price, gix, tip);
        speed16::add_ll(&mut ixs, speed16::loaded_limit());
        (ixs, roles)
    });
    let (ixs, roles) = (&gt.ixs, gt.roles);
    let raw = match build::compile_v0(sc.user, ixs, bh, &[], &[]) { Ok(m) => build::sign(&m, &sc.key), Err(e) => { skip("build_error"); warn_once(out, warned, "kes_build", &e); return true; } };
    if raw.len() > 1232 { skip("too_big"); warn_once(out, warned, "kes_size", &format!("{} bytes", raw.len())); return true; }
    let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
    if let Err(e) = r.path.check(&raw) { skip("path_check"); warn_once(out, warned, &r.path.name, &format!("{e:#}")); return true; }
    #[cfg(test)]
    test_raw::note(w.id, slot, &raw);
    let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
    let tag = pl::PS_TAG | seq;
    let t_send = arbx::feeds::clock::now_ns();
    let t1 = arbx::fast::mono_ns();
    let x46 = psprobe46::X46 { probe: None, ab: 0, spend: w.spend, fr: w.fr, sv: w.vsol, st: w.vtok, min: k.min_out };
    let mut a = Att { sp: None, w: w.id, n: w.n, mint: w.mint, sig, tag, path: r.path.name.clone(), client: client.clone(), slot, deadline, lim: 0.0, min_out: k.min_out, p_sign: w.vsol as f64 / w.vtok.max(1) as f64,
        sign_pos: w.pos, t_send, roles, tip: tip.map_or(0, |t| t.1), wst: "dry", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46, rf: None, rg: None, rv7: None };
    // a failed try's fee on its own CU values (the main loop's fallback when the feed gave none)
    if cu_price != run_price || cu_limit != sc.cfg.cu_limit { ps43_b::tier_fee_note(&sig, psfeeab::fail_fee(cu_limit, cu_price)); }
    if !sc.cfg.dry {
        // registered BEFORE the write: the main loop knows the signature before its landing can arrive
        let _ = atx.send(a.clone());
        a.wst = if sc.cfg.b43.single_token { ps43_b::send_one_prepaid(r, &raw, tag, &sc.handle, body, req) } else { send_one(r, &raw, tag, &sc.handle, body, req) };
        sh.kes.sent.fetch_add(1, Ordering::Relaxed);
    } else { sh.kes.dry.fetch_add(1, Ordering::Relaxed); }
    let t2 = arbx::fast::mono_ns();
    let mut rec = json!({"ev": "presend_attempt", "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "tag": seq, "path": a.path, "client": a.client,
        "leader": leader.chars().take(8).collect::<String>(), "slot": slot, "deadline": deadline, "en_slot": k.hi, "vsol": w.vsol, "vtok": w.vtok, "p": a.p_sign, "lim": 0.0, "min_out": k.min_out, "spend": w.spend,
        "tip": a.tip, "cu": cu_limit, "cu_price": cu_price, "pos": [w.pos.0, w.pos.1, w.pos.2], "t": t_send, "w_status": a.wst, "dry": sc.cfg.dry, "build_us": (t1 - t0) as f64 / 1e3,
        "write_us": (t2 - t1) as f64 / 1e3, "bh_age_ms": bh_age.as_secs_f64() * 1e3, "bytes": raw.len(), "kind": "kestrel",
        "kestrel": {"create_slot": k.lo, "deadline": k.hi, "try": i, "tries": k.tries, "class": class, "slots_after_create": slot.saturating_sub(k.lo)}});
    if let Some(p0) = path0 { rec["path_orig"] = p0.into(); }
    let _ = out.send(Out::Rec(rec));
    true
}

/// tests: the signed bytes of the tries the sender built (window, send slot, raw), kept only while a test asks
#[cfg(test)]
pub mod test_raw {
    pub static KEEP: std::sync::Mutex<Option<Vec<(u64, u64, Vec<u8>)>>> = std::sync::Mutex::new(None);
    pub fn note(w: u64, slot: u64, raw: &[u8]) { if let Some(v) = KEEP.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { v.push((w, slot, raw.to_vec())); } }
}

// ---------------------------------------------------------------------------------------------------------------- the scoring thread
/// a create's first shred, for the thread
pub struct CIn { pub mint: Pk, pub slot: u64, pub t_rx: u64, pub tx: arbx::tx::Tx, pub launch: Launch, pub src: &'static str }
/// what the thread gets (in feed order)
pub enum In {
    /// load (or reload) the model and the state
    Load { model: String, state: String, thr: f64 },
    Thr(f64),
    /// an executed tx with pump events: its slot, fee payer, the create's (symbol, uri) when it creates
    Exec { slot: u64, payer: Pk, su: Option<(String, String)>, x: Arc<arbx::feeds::ExecInfo> },
    Create(Box<CIn>),
}
/// the model + state load's result
#[derive(Clone, Debug)]
pub struct Loaded { pub ok: std::result::Result<(), String>, pub model: String, pub state: String, pub sha256: String, pub secs: f64, pub last_slot: Option<u64>, pub last_bt: Option<i64>,
    /// its gap (s): the load's wall clock - the state's last launch's block time
    pub gap_s: Option<i64>, pub summary: serde_json::Value, pub bytes: u64 }
/// one scored create
#[derive(Clone, Debug)]
pub struct Sc {
    pub mint: Pk, pub slot: u64, pub t_rx: u64, pub src: &'static str, pub t_scored: u64,
    /// None: not scored (why)
    pub err: Option<&'static str>,
    pub score: f64, pub pick: bool, pub n_nan: usize, pub x: Vec<f64>, pub creator: Pk, pub user: Pk, pub signer: Pk,
    pub dev_src: &'static str, pub ix_src: &'static str, pub meta_src: &'static str, pub sym: String, pub us: u64, pub exec_lag: i64, pub snap_gap: i64, pub sol_quote: bool, pub mayhem: bool,
}
/// what the thread answers
pub enum KOut { Loaded(Box<Loaded>), Scored(Box<Sc>), Exec(Vec<serde_json::Value>) }

/// THE THREAD'S CORE (the thread runs it; the tests call it inline): the Live adapter of arbx::kestrel
#[derive(Default)]
pub struct Core { pub live: Option<kl::Live>, pub thr: f64, pub failed: bool, pub stats: Arc<Mutex<serde_json::Value>>, n_exec: u64 }
impl Core {
    pub fn handle(&mut self, m: In) -> Vec<KOut> {
        match m {
            In::Load { model, state, thr } => {
                self.thr = thr;
                let t = Instant::now();
                let bytes = std::fs::metadata(&state).map(|m| m.len()).unwrap_or(0);
                // the old state leaves first (two states never live at once)
                self.live = None;
                let r = kl::Live::open(&model, &state, thr, 225);
                let secs = t.elapsed().as_secs_f64();
                let now = (arbx::feeds::clock::now_ns() / 1_000_000_000) as i64;
                match r {
                    Ok(l) => {
                        let (last_bt, last_slot) = (l.snap_meta["last_launch_bt"].as_i64(), l.snap_meta["last_launch_slot"].as_u64());
                        let summary = l.st.lock().unwrap_or_else(|e| e.into_inner()).summary();
                        let out = Loaded { ok: Ok(()), model, state, sha256: l.model.sha256.clone(), secs, last_slot, last_bt, gap_s: last_bt.map(|b| now - b), summary, bytes };
                        self.live = Some(l);
                        self.failed = false;
                        vec![KOut::Loaded(Box::new(out))]
                    }
                    Err(e) => { self.failed = true; vec![KOut::Loaded(Box::new(Loaded { ok: Err(e), model, state, sha256: String::new(), secs, last_slot: None, last_bt: None, gap_s: None, summary: json!(null), bytes }))] }
                }
            }
            In::Thr(t) => { self.thr = t; if let Some(l) = self.live.as_mut() { l.thr = t; } Vec::new() }
            In::Exec { slot, payer, su, x } => {
                let Some(l) = self.live.as_ref() else { return Vec::new() };
                let r = l.on_exec_with(slot, payer, su, &x);
                self.n_exec += 1;
                if self.n_exec % 4096 == 0 { self.stat(); }
                if r.is_empty() { Vec::new() } else { vec![KOut::Exec(r)] }
            }
            In::Create(c) => {
                let signer = c.tx.keys.first().copied().unwrap_or([0u8; 32]);
                let mut out = Sc { mint: c.mint, slot: c.slot, t_rx: c.t_rx, src: c.src, t_scored: 0, err: None, score: f64::NAN, pick: false, n_nan: 0, x: Vec::new(), creator: c.launch.creator, user: signer, signer,
                    dev_src: "", ix_src: "", meta_src: "", sym: String::new(), us: 0, exec_lag: 0, snap_gap: 0, sol_quote: false, mayhem: c.launch.is_mayhem };
                match self.live.as_ref() {
                    None => out.err = Some(if self.failed { "state_failed" } else { "state_loading" }),
                    Some(l) => {
                        let s = l.score(&c.tx, &c.launch, c.slot);
                        l.note_scored(c.mint, c.slot, &s.own.own);
                        out.score = s.score; out.pick = s.pick; out.n_nan = s.n_nan; out.x = s.x.to_vec(); out.creator = s.own.creator; out.user = s.own.user;
                        out.dev_src = s.own.dev_src; out.ix_src = s.own.ix_src; out.meta_src = s.own.meta_src; out.sym = s.own.own.sym.clone(); out.us = s.us; out.exec_lag = s.exec_lag;
                        out.snap_gap = s.snap_gap; out.sol_quote = s.sol_quote;
                    }
                }
                out.t_scored = arbx::feeds::clock::now_ns();
                self.stat();
                vec![KOut::Scored(Box::new(out))]
            }
        }
    }
    /// the thread's counts for kestrel_state (the state's summary is read every 4096 executed txs and at each create)
    fn stat(&self) {
        let Some(l) = self.live.as_ref() else { return };
        let ls = l.stats.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let j = json!({"live": serde_json::to_value(&ls).unwrap_or_default(), "max_exec_slot": l.max_exec_slot.load(Ordering::Relaxed), "snap_cur": l.snap_cur});
        *lk(&self.stats) = j;
    }
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's state
/// a create in its bundle window (first shred seen)
#[derive(Clone, Debug)]
pub struct Pend {
    pub mint: Pk, pub slot: u64, pub feed: u16, pub t_rx: u64, pub signer: Pk, pub launch: Launch,
    /// the create tx's own buy legs with their protocol fees (None: unreadable)
    pub create_legs: Option<Vec<(bool, u64, u64, u64)>>,
    pub bundle: Vec<(bool, u64, u64)>, pub n_bundle: u32, pub not_plain: bool, pub closed: bool, pub sigs: Vec<[u8; 64]>,
    /// the score, waiting for its decision (the window still open), with the legs / the wait at the score
    pub sc: Option<Box<Sc>>, pub legs0: Option<Legs>, pub waited0: u64, pub go0: Option<Go>,
    pub at: Instant,
}
/// a pick followed on the executed feed (its paper value, its tape for trades behind)
#[derive(Clone, Debug)]
pub struct PickT { pub c: u64, pub c_idx: Option<u32>, pub tokens: u64, pub size: u64, pub fr: f64, pub decision: &'static str, pub tape: Vec<(u64, u32)>, pub end: Option<(u64, u64, u64)>, pub w: Option<u64>, pub at: Instant,
    /// dip82b: the size band of kestrel_size_table (None: the flat size)
    pub band: Option<kc::Band> }
/// an open KESTREL position's story
#[derive(Clone, Debug)]
pub struct PosK { pub w: u64, pub mint: Pk, pub sig: [u8; 64], pub c: u64, pub slot: u64, pub idx: u32, pub size: u64, pub tokens: u64, pub behind: Option<u64>, pub sell: Option<(u64, String)>, pub closed: Option<Instant>, pub done: bool,
    /// dip82b: the size band (None: the flat size)
    pub band: Option<kc::Band> }
/// dip82b: one size band's totals (kestrel_state "by_size", run_end): decided buys / would-buys, fills, wins, realized, the paper
#[derive(Clone, Debug, Default)]
pub struct BandN { pub i: usize, pub min: f64, pub size: u64, pub buys: u64, pub fills: u64, pub wins: u64, pub realized: i64, pub rz_n: u64, pub paper_n: u64, pub paper: i64 }
#[derive(Clone, Debug, Default)]
pub struct Cnt {
    pub shred_creates: u64, pub not_scored: BTreeMap<&'static str, u64>, pub scored: u64, pub picks: u64, pub exec_src: u64, pub nan_picks: u64,
    /// picks by their legs at the score; by the final decision
    pub legs: BTreeMap<&'static str, u64>, pub decisions: BTreeMap<&'static str, u64>,
    pub would: u64, pub buys: u64,
    pub tries: u64, pub landed: u64, pub unseen: u64, pub reverts: u64, pub revert_fee: u64, pub res: BTreeMap<String, u64>, pub lanes: BTreeMap<String, [u64; 3]>,
    pub fills: u64, pub wins: u64, pub realized: i64, pub rz_n: u64, pub behind: Vec<u64>, pub exits: BTreeMap<&'static str, u64>, pub closed: u64, pub unsold: u64, pub superseded: u64,
    pub paper_n: u64, pub paper: i64, pub paper_by: BTreeMap<&'static str, (u64, i64)>,
    pub win_ends: BTreeMap<&'static str, u64>, pub exec_checks: u64, pub dev_inexact: u64,
    /// dip82b: per size band (only picks sized by kestrel_size_table; empty = no "by_size" anywhere)
    pub by_band: BTreeMap<String, BandN>,
}
impl Cnt {
    /// dip82b: the band's totals
    pub fn band(&mut self, b: &kc::Band) -> &mut BandN { self.by_band.entry(b.label()).or_insert_with(|| BandN { i: b.i, min: b.min, size: b.size, ..Default::default() }) }
}
/// the load state
#[derive(Clone, Debug, Default)]
pub struct LoadSt { pub asked: Option<(String, String)>, pub done: Option<Loaded> }
pub struct Kes {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    /// the arm's mode was not off (or a key was refused) once: only then anything of it is written
    pub used: bool,
    /// THE SWITCH the hot paths read (mode != off)
    pub on: bool,
    pub m: Modes, pub mode: Mode, pub k: Keys, pub stop: Option<(&'static str, String)>, pub trips: u64,
    /// the thread (None: the tests' inline core / not started)
    tx: Option<crossbeam_channel::Sender<In>>,
    pub core: Option<Core>, pub stats: Arc<Mutex<serde_json::Value>>,
    pub load: LoadSt,
    /// first-shred creates seen (dedup), in order
    seen: FxHashSet<Pk>, seen_q: VecDeque<Pk>,
    pub pend: FxHashMap<Pk, Pend>,
    pub picks: FxHashMap<Pk, PickT>,
    /// the mints KESTREL bought in this run (one buy per mint per run)
    pub bought: FxHashSet<Pk>,
    /// live windows -> mint (kept while their position is open)
    pub lw: FxHashMap<u64, Pk>,
    pub pos: FxHashMap<u64, PosK>,
    pub rz_tx: crossbeam_channel::Sender<(u64, i64)>, pub rz_rx: crossbeam_channel::Receiver<(u64, i64)>,
    pub n: Cnt, pub seq: u64,
    /// the executed feed's newest slot
    pub exec: u64,
    /// decision times (first shred -> the score on the event loop, us)
    pub dec_us: Ring,
    /// seconds in probe + live (the hours budget); the mode's start; KESTREL's first on (the per-hour rates)
    pub buy_secs: f64, since: Option<Instant>, pub on_since: Option<Instant>,
    /// tests: seconds added to the running mode's time
    pub test_secs: f64,
    pub unseen_run: u64,
    pub last_state: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
    /// tests: Some = the creates for the core are held here (the thread's latency: a bundle window can close before the score)
    #[cfg(test)]
    pub hold: Option<Vec<In>>,
}
impl Default for Kes {
    fn default() -> Kes {
        let (rz_tx, rz_rx) = crossbeam_channel::unbounded();
        Kes { ctl: None, used: false, on: false, m: Modes::default(), mode: Mode::Off, k: Keys::defaults(u64::MAX), stop: None, trips: 0, tx: None, core: None, stats: Arc::new(Mutex::new(json!(null))),
            load: LoadSt::default(), seen: FxHashSet::default(), seen_q: VecDeque::new(), pend: FxHashMap::default(), picks: FxHashMap::default(), bought: FxHashSet::default(), lw: FxHashMap::default(),
            pos: FxHashMap::default(), rz_tx, rz_rx, n: Cnt::default(), seq: 0, exec: 0, dec_us: Ring::default(), buy_secs: 0.0, since: None, on_since: None, test_secs: 0.0, unseen_run: 0, last_state: None,
            ctl_changes: 0, ctl_errors: 0, #[cfg(test)] hold: None }
    }
}
#[cfg(test)]
impl Kes {
    pub fn seen_clear_for_test(&mut self, m: &Pk) { self.seen.remove(m); }
}
fn sol(v: u64) -> f64 { v as f64 / 1e9 }
fn sig58(s: &[u8; 64]) -> String { bs58::encode(s).into_string() }
fn xj(x: &[f64]) -> serde_json::Value { x.iter().map(|v| if v.is_finite() { json!(*v) } else { serde_json::Value::Null }).collect::<Vec<_>>().into() }
impl Kes {
    /// the state as one object (the mode + every key): the ledger-mode records' "dip82": {"kestrel": ..}
    pub fn state(&self) -> serde_json::Value { let mut j = self.k.json(); j[kc::K_MODE] = self.mode.s().into(); j }
    pub fn secs(&self) -> f64 { self.buy_secs + if self.mode.sends() { self.since.map_or(0.0, |t| t.elapsed().as_secs_f64()) + self.test_secs } else { 0.0 } }
    pub fn stop_in(&self) -> kc::StopIn { kc::StopIn { fills: self.n.fills, realized: self.n.realized, realized_n: self.n.rz_n, revert_fee: self.n.revert_fee, buy_secs: self.secs() } }
    /// the load's answer for the state-age rule: None = not loaded yet, Err = failed, Ok(gap s)
    pub fn ready_in(&self) -> Option<std::result::Result<i64, ()>> {
        self.load.done.as_ref().map(|l| match (&l.ok, l.gap_s) { (Ok(()), Some(g)) => Ok(g), _ => Err(()) })
    }
    pub fn ready(&self) -> std::result::Result<(), &'static str> { kc::state_ready(self.ready_in(), self.k.max_age_min) }
    pub fn legs_known_share(&self) -> Option<f64> { (self.n.picks > 0).then(|| *self.n.legs.get("known").unwrap_or(&0) as f64 / (self.n.picks - self.n.exec_src).max(1) as f64) }
}

impl PsLive {
    // ------------------------------------------------------------------------------------------------ the control file
    pub(super) fn kes_start(&mut self) {
        self.kes = Kes { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), k: Keys::defaults(self.cfg.size_cap), ..Default::default() };
        self.kes_ctl_check(true);
    }
    pub(super) fn kes_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.kes.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.kes.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.kes.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => kc::ctl_parse(&b, self.cfg.size_cap), Err(e) if e.kind() == std::io::ErrorKind::NotFound => kc::ctl_parse(b"{}", self.cfg.size_cap), Err(e) => Err(e.to_string()) };
        self.kes_apply(got, &path);
    }
    fn kes_out(&mut self, ok: bool, mut j: serde_json::Value, l: String) {
        j["ev"] = "presend_live_ledger_mode".into(); j["ok"] = ok.into(); if j.get("dip82").is_none() { j["dip82"] = true.into(); } j["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(j);
        self.line(l);
    }
    /// one read of the control file (pure parse in; records, lines, the state out)
    pub(super) fn kes_apply(&mut self, got: std::result::Result<kc::Ctl, String>, path: &str) {
        let c = match got {
            Err(e) => {
                if self.kes.used { self.kes.ctl_errors += 1; self.kes_out(false, json!({"key": kc::K_MODE, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip82: the control file REFUSED ({e}): nothing changes")); }
                return;
            }
            Ok(c) => c,
        };
        // NOTHING until a kestrel key asks for something: "kestrel" absent / off with no refused key = dip81 byte for byte
        let wants = !matches!(c.mode, Kv::Absent | Kv::Val(Mode::Off));
        if !self.kes.used && !wants { return; }
        self.kes.used = true;
        for (k, e) in &c.errs {
            self.kes.ctl_errors += 1;
            self.kes_out(false, json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip82: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let old = self.kes.k.clone();
        let new = kc::keys_after(&c, &old, self.cfg.size_cap);
        if new != old {
            let (mut was, mut now) = (serde_json::Map::new(), serde_json::Map::new());
            for k in kc::KEYS.iter().chain(std::iter::once(&kc::K_TABLE)) { let (a, b) = (old.get(k), new.get(k)); if a != b { was.insert(k.to_string(), a); now.insert(k.to_string(), b); } }
            self.kes.k = new;
            self.kes.ctl_changes += 1;
            let l = format!("  PRESEND LIVE LEDGER MODES dip82: KESTREL keys {} ({path})", now.iter().map(|(k, v)| format!("{k} {} -> {v}", was.get(k).cloned().unwrap_or_default())).collect::<Vec<_>>().join(", "));
            self.kes_out(true, json!({"dip82": {"kestrel": now}, "was": {"dip82": {"kestrel": was}}, "path": path}), l);
            // a new model / state file: reloaded (the history starts again from the new state); a new threshold: to the thread
            if self.kes.on {
                if old.model != self.kes.k.model || old.state != self.kes.k.state { self.kes_load(); }
                else if old.thr != self.kes.k.thr { self.kes_send(In::Thr(self.kes.k.thr)); }
            }
        }
        let was = self.kes.mode;
        let dry = self.cfg.dry;
        let ready = self.kes.ready();
        let st = self.kes.m.step(&c.mode, dry, ready);
        if let Some(h) = st.held {
            self.kes_out(false, json!({"key": kc::K_MODE, "err": format!("held ({h})"), "kept": st.mode.s(), "path": path}), format!("  PRESEND LIVE LEDGER MODES dip82: \"kestrel\" is HELD at {} ({}): write \"kestrel\": \"log\", then the mode again",
                st.mode.s(), if h == "start" { "a sending mode was in the control file when the run started".to_string() } else { format!("KESTREL stopped itself: {h}") }));
        }
        if let Some(r) = st.refused {
            let why = match r {
                "dry_run" => "this run does not send".to_string(),
                "state_loading" => "the model / state are still loading (or not asked yet): write the mode again once kestrel_load says ok".to_string(),
                "state_failed" => "the model or the state failed to load (kestrel_load): fix the file, then write the mode again".to_string(),
                "state_old" => format!("the state's gap {} min > kestrel_state_max_age_min {}: rebuild the state (kestrel_build_state.sh), reload it, then write the mode again",
                    self.kes.load.done.as_ref().and_then(|l| l.gap_s).map_or("?".to_string(), |g| format!("{:.1}", g as f64 / 60.0)), self.kes.k.max_age_min),
                x => x.to_string(),
            };
            self.kes_out(false, json!({"key": kc::K_MODE, "err": format!("refused ({r})"), "kept": st.mode.s(), "path": path}), format!("  PRESEND LIVE LEDGER MODES dip82: \"kestrel\" is REFUSED, kept at {} ({why})", st.mode.s()));
        }
        if !matches!(c.mode, Kv::Val(m) if m.sends()) && self.kes.stop.is_some() && st.held.is_none() { self.kes.stop = None; }
        self.kes_set_mode(st.mode, was, path, None);
        self.sh.kes.set_keys(SKeys::of(&self.kes.k, self.kes.mode));
        if self.kes.mode.sends() { self.kes_stop_check(); }
    }
    /// the mode moves: the clock of the hours budget, the thread / the load, the sender windows of a sending mode end when it leaves
    fn kes_set_mode(&mut self, want: Mode, was: Mode, path: &str, by: Option<&'static str>) {
        if want == was { return; }
        if let Some(t) = self.kes.since.take() { if was.sends() { self.kes.buy_secs += t.elapsed().as_secs_f64() + self.kes.test_secs; } }
        self.kes.test_secs = 0.0;
        self.kes.mode = want;
        self.kes.on = want != Mode::Off;
        if want.sends() { self.kes.since = Some(Instant::now()); }
        self.kes.ctl_changes += 1;
        if self.kes.on && self.kes.on_since.is_none() { self.kes.on_since = Some(Instant::now()); }
        // the model / state load the first time KESTREL is on (or after off)
        if self.kes.on && self.kes.load.asked.is_none() { self.kes_load(); }
        self.sh.kes.set_keys(SKeys::of(&self.kes.k, want));
        let mut r = json!({"dip82": {"kestrel": {"kestrel": want.s()}}, "was": {"dip82": {"kestrel": {"kestrel": was.s()}}}, "path": path, "state": self.kes.state()});
        if let Some(b) = by { r["by"] = "stop".into(); r["stop"] = b.into(); }
        let l = format!("  PRESEND LIVE LEDGER MODES dip82: kestrel {} -> {} ({}) | {}", was.s(), want.s(), by.map_or(path.to_string(), |b| format!("by itself: {b}")), self.kes_meaning());
        self.kes_out(true, r, l);
        if was.sends() && !want.sends() { self.kes_end_windows("kes_mode"); }
        if want == Mode::Off {
            // off: the windows, the pending creates and the state leave (the thread is dropped: its memory is freed)
            self.kes.pend.clear(); self.kes.picks.clear();
            self.kes.tx = None; self.kes.core = None; self.kes.load = LoadSt::default();
        }
    }
    fn kes_meaning(&self) -> String {
        let k = &self.kes.k;
        match self.kes.mode {
            Mode::Off => "KESTREL OFF: nothing runs, nothing loaded".to_string(),
            Mode::Log => format!("KESTREL LOG: every standard SOL create scored at its first shred (thr {}), the would-buy and its paper value recorded; NOTHING is sent | legs unknown: {}", k.thr, k.lu.s()),
            m => format!("KESTREL {}: REAL BUYS of {} at the create slot / +1 (first-or-revert, tol {:.1}%, create-slot fee {:.2}%), {} tries, exit {} slot(s) after the fill | legs unknown: {} | budgets: {} fills, loss {:.2} SOL, revert fees {:.2} SOL, {} h, open <= {}; P&L <= 0 after {} fills stops it",
                m.s().to_uppercase(), k.table_s().map_or(format!("{:.3} SOL", sol(k.size)), |t| format!("sizes by score [{t}] (min_score:SOL)")), k.tol * 100.0, k.fee_bps as f64 / 100.0, k.tries, k.exit, k.lu.s(), k.max_fills, sol(k.loss_cap), sol(k.revert_fee), k.max_hours, k.max_open, kc::STOP_PNL_FILLS),
        }
    }
    /// the thread (once; the tests run the core inline) and the model + state load
    fn kes_load(&mut self) {
        let (model, state, thr) = (self.kes.k.model.clone(), self.kes.k.state.clone(), self.kes.k.thr);
        self.kes.load = LoadSt { asked: Some((model.clone(), state.clone())), done: None };
        self.kes.pend.clear();
        if self.q.is_none() && self.kes.tx.is_none() {
            let (tx, rx) = crossbeam_channel::unbounded::<In>();
            let mtx = self.mtx.clone();
            let mut core = Core::default();
            self.kes.stats = core.stats.clone();
            if std::thread::Builder::new().name("kes-score".into()).spawn(move || {
                while let Ok(m) = rx.recv() { for o in core.handle(m) { if mtx.send(Msg::Ps(PsMsg::Kes(Box::new(o)))).is_err() { return; } } }
            }).is_ok() { self.kes.tx = Some(tx); }
        }
        if self.q.is_some() && self.kes.core.is_none() { let c = Core::default(); self.kes.stats = c.stats.clone(); self.kes.core = Some(c); }
        self.line(format!("  KESTREL LOAD: model {model}, state {state} (on the kes-score thread; scoring starts when it is loaded)"));
        self.kes_send(In::Load { model, state, thr });
    }
    /// a message to the thread (the tests: the core inline, its answers handled at once)
    fn kes_send(&mut self, m: In) {
        if let Some(tx) = self.kes.tx.as_ref() { let _ = tx.send(m); return; }
        #[cfg(test)]
        if let (Some(h), In::Create(_)) = (self.kes.hold.as_mut(), &m) { h.push(m); return; }
        let outs = match self.kes.core.as_mut() { Some(c) => c.handle(m), None => return };
        for o in outs { self.kes_msg(o); }
    }
    /// tests: the held creates go to the core now
    #[cfg(test)]
    pub(super) fn kes_release(&mut self) {
        let v = self.kes.hold.as_mut().map(std::mem::take).unwrap_or_default();
        for m in v { let outs = self.kes.core.as_mut().map(|c| c.handle(m)).unwrap_or_default(); for o in outs { self.kes_msg(o); } }
    }
    /// the thread's answer (PsMsg::Kes)
    pub(super) fn kes_msg(&mut self, o: KOut) {
        if !self.kes.on { return; }
        match o {
            KOut::Loaded(l) => self.kes_loaded(*l),
            KOut::Scored(s) => self.kes_scored(*s),
            KOut::Exec(v) => {
                for mut r in v {
                    self.kes.n.exec_checks += 1;
                    if r["ok"] == true && r["dev_exact"] == false { self.kes.n.dev_inexact += 1; }
                    r["ev"] = "kestrel_create_exec".into(); r["t"] = arbx::feeds::clock::now_ns().into();
                    self.rec(r);
                }
            }
        }
    }
    fn kes_loaded(&mut self, l: Loaded) {
        let ok = l.ok.is_ok();
        let gap_min = l.gap_s.map(|g| g as f64 / 60.0);
        self.rec(json!({"ev": "kestrel_load", "ok": ok, "err": l.ok.as_ref().err(), "model": l.model, "model_sha256": l.sha256, "state": l.state, "state_bytes": l.bytes, "secs": l.secs,
            "last_launch_slot": l.last_slot, "last_launch_bt": l.last_bt, "gap_min": gap_min, "max_age_min": self.kes.k.max_age_min, "probe_live_ok": ok && gap_min.is_some_and(|g| g <= self.kes.k.max_age_min as f64),
            "summary": l.summary, "t": arbx::feeds::clock::now_ns()}));
        match &l.ok {
            Ok(()) => self.line(format!("  KESTREL LOADED: model sha256 {}.. (300 trees), state {} ({:.0} MB) in {:.1} s: last launch slot {:?}, gap {} min{}", &l.sha256[..12.min(l.sha256.len())], l.state,
                l.bytes as f64 / 1e6, l.secs, l.last_slot, gap_min.map_or("?".to_string(), |g| format!("{g:.1}")),
                if gap_min.is_some_and(|g| g > self.kes.k.max_age_min as f64) { format!(" > {} min: probe / live REFUSED (log works; rebuild the state before a sending stage)", self.kes.k.max_age_min) } else { String::new() })),
            Err(e) => self.line(format!("  KESTREL LOAD FAILED: {e}: nothing is scored; probe / live REFUSED [WARNING]")),
        }
        self.kes.load.done = Some(l);
    }

    // ------------------------------------------------------------------------------------------------ the feed
    /// window `w` is a live KESTREL window (armed, ended, or its position open)
    #[inline]
    pub(super) fn kes_w(&self, w: u64) -> bool { !self.kes.lw.is_empty() && self.kes.lw.contains_key(&w) }
    /// disarm(): the last slot a try of live KESTREL window `w` can land in (its deadline)
    pub(super) fn kes_hi(&self, w: u64) -> Option<u64> { if !self.kes_w(w) { return None; } self.sh.kes.get(w).map(|k| k.hi).or(Some(self.sh.cur_slot() + 1)) }
    /// on_arrival (every feed; one branch while "kestrel" is off): a create's first shred; a shred tx of an open bundle window; the
    /// waiting picks; a failed create on the executed feed (the live check)
    pub(super) fn kes_arrival(&mut self, a: &arbx::feeds::Arrival) {
        if a.executed.is_none() {
            if snipe::is_create_candidate(&a.tx) { self.kes_create_shred(a); }
            else if !self.kes.pend.is_empty() { self.kes_bundle_tx(a); }
        } else if a.executed == Some(false) {
            if let Some(x) = a.exec.as_ref().filter(|x| !x.creates.is_empty()) {
                let payer = a.tx.keys.first().copied().unwrap_or([0u8; 32]);
                self.kes_send(In::Exec { slot: a.slot, payer, su: None, x: x.clone() });
            }
        }
        if !self.kes.pend.is_empty() { self.kes_pend_check(); }
    }
    /// a create candidate on a shred feed: its first sighting (any feed) -> its bundle window + the thread scores it
    fn kes_create_shred(&mut self, a: &arbx::feeds::Arrival) {
        let Some(launch) = snipe::detect_launch(&a.tx).or_else(|| router_launch(&a.tx)) else { return };
        let mint = launch.mint;
        if !self.kes.seen.insert(mint) {
            // the same create on another feed: part of its own window (never a bundle leg)
            return;
        }
        self.kes.seen_q.push_back(mint);
        while self.kes.seen_q.len() > SEEN_MAX { if let Some(m) = self.kes.seen_q.pop_front() { self.kes.seen.remove(&m); } }
        self.kes.n.shred_creates += 1;
        // only standard SOL non-Mayhem creates are scored (the study's set; the rest never picks)
        let why = if launch.is_mayhem { Some("mayhem") } else if snipe::create_quote_mint(&a.tx).is_some() { Some("non_sol") } else if self.kes.pend.len() >= PEND_MAX { Some("cap_pend") } else { None };
        if let Some(w) = why { *self.kes.n.not_scored.entry(w).or_default() += 1; return; }
        let signer = a.tx.keys.first().copied().unwrap_or([0u8; 32]);
        let create_legs = kl::create_legs_fee(&a.tx, &launch);
        self.kes.pend.insert(mint, Pend { mint, slot: a.slot, feed: a.feed, t_rx: a.t_rx, signer, launch: launch.clone(), create_legs, bundle: Vec::new(), n_bundle: 0, not_plain: false,
            closed: false, sigs: vec![a.tx.sig], sc: None, legs0: None, waited0: 0, go0: None, at: Instant::now() });
        self.kes_send(In::Create(Box::new(CIn { mint, slot: a.slot, t_rx: a.t_rx, tx: a.tx.clone(), launch, src: "shred" })));
    }
    /// a shred tx while bundle windows are open: a leg / not plain / the create's feed moved on
    fn kes_bundle_tx(&mut self, a: &arbx::feeds::Arrival) {
        for p in self.kes.pend.values_mut() {
            if p.closed && p.not_plain { continue; }
            if a.slot < p.slot || p.sigs.contains(&a.tx.sig) { continue; }
            match kl::window_step(p.slot, p.feed, &p.mint, a.slot, a.feed, &a.tx) {
                kl::Step::Bundle(v) => { if !p.closed { p.bundle.extend(v); p.n_bundle += 1; if p.sigs.len() < 64 { p.sigs.push(a.tx.sig); } } }
                kl::Step::NotPlain => { if !p.closed { p.not_plain = true; } }
                kl::Step::MovedOn => p.closed = true,
                kl::Step::Other => {}
            }
        }
    }
    /// the picks waiting for their bundle window: decided when it closes or the wait ran out; windows without a score leave late
    fn kes_pend_check(&mut self) {
        let now = arbx::feeds::clock::now_ns();
        let wait = self.kes.k.wait_us;
        let due: Vec<Pk> = self.kes.pend.values().filter(|p| p.sc.is_some() && (p.closed || p.not_plain || now.saturating_sub(p.t_rx) / 1_000 >= wait)).map(|p| p.mint).collect();
        for m in due { self.kes_finish(m); }
        // a window whose score never came (the thread is loading / far behind) leaves after 30 s; a decided one is gone already
        if self.kes.pend.len() > 8 { self.kes.pend.retain(|_, p| p.sc.is_some() || p.at.elapsed() < Duration::from_secs(30)); }
    }
    /// on_exec (one branch while "kestrel" is off): the history to the thread; a create never seen on a shred feed is scored as
    /// "exec" (journaled, never bought); the picks' tapes / curves (their paper value, trades behind)
    pub(super) fn kes_exec(&mut self, a: &arbx::feeds::Arrival, x: &arbx::feeds::ExecInfo, launch_of: &dyn Fn(&Pk) -> Option<Launch>) {
        if a.slot > self.kes.exec { self.kes.exec = a.slot; self.kes_clock(); }
        let payer = a.tx.keys.first().copied().unwrap_or([0u8; 32]);
        // the creates never seen on a shred feed (scored BEFORE their own executed tx enters the history)
        if x.ok && !x.mayhem && self.kes.load.asked.is_some() {
            for c in &x.creates {
                if self.kes.seen.contains(&c.mint) { continue; }
                self.kes.seen.insert(c.mint); self.kes.seen_q.push_back(c.mint);
                if snipe::create_quote_mint(&a.tx).is_some() { *self.kes.n.not_scored.entry("non_sol").or_default() += 1; continue; }
                let Some(launch) = snipe::detect_launch(&a.tx).filter(|l| l.mint == c.mint).or_else(|| router_launch(&a.tx).filter(|l| l.mint == c.mint)).or_else(|| launch_of(&c.mint)) else {
                    *self.kes.n.not_scored.entry("no_launch").or_default() += 1; continue };
                self.kes_send(In::Create(Box::new(CIn { mint: c.mint, slot: a.slot, t_rx: a.t_rx, tx: a.tx.clone(), launch, src: "exec" })));
            }
        }
        let su = if x.ok && !x.creates.is_empty() && !x.mayhem { kl::create_sym_uri(&a.tx) } else { None };
        let xa = a.exec.clone().unwrap_or_else(|| Arc::new(x.clone()));
        self.kes_send(In::Exec { slot: a.slot, payer, su, x: xa });
        if self.kes.picks.is_empty() { return; }
        for c in &x.creates { if let Some(p) = self.kes.picks.get_mut(&c.mint) { if p.c_idx.is_none() && a.slot == p.c { p.c_idx = Some(x.index as u32); } } }
        for e in &x.trades {
            let Some(p) = self.kes.picks.get_mut(&e.mint) else { continue };
            if p.tape.len() < 4_096 { p.tape.push((a.slot, x.index as u32)); }
            if a.slot <= p.c + self.kes.k.exit { p.end = Some((a.slot, e.vsol, e.vtok)); p.fr = arbx::presend::fee_rate(e.fbps, e.cbps); }
        }
    }
    /// the executed feed entered a new slot: the picks' paper values due
    fn kes_clock(&mut self) {
        let s = self.kes.exec;
        let exit = self.kes.k.exit;
        let due: Vec<Pk> = self.kes.picks.iter().filter(|(_, p)| s > p.c + exit + 1 && p.w.is_none_or(|w| !self.kes.pos.contains_key(&w) || self.kes.pos.get(&w).is_some_and(|x| x.done))).map(|(m, _)| *m).collect();
        for m in due {
            let Some(p) = self.kes.picks.remove(&m) else { continue };
            let Some(end) = p.end else { continue };
            let v = kc::paper(p.tokens, (end.1, end.2), p.size, p.fr);
            let n = &mut self.kes.n;
            n.paper_n += 1; n.paper += v;
            let e = n.paper_by.entry(p.decision).or_default(); e.0 += 1; e.1 += v;
            if let Some(b) = p.band { let bn = n.band(&b); bn.paper_n += 1; bn.paper += v; }
            let mut r = json!({"ev": "kestrel_paper", "mint": b58(&m), "create_slot": p.c, "decision": p.decision, "size": sol(p.size), "tokens": p.tokens, "exit_slots": exit, "end_slot": end.0,
                "end_vsol": sol(end.1), "value": v as f64 / 1e9, "note": "seat right behind the bundle in the create slot, own impact and fixed costs (fees, tips) not in it", "t": arbx::feeds::clock::now_ns()});
            if let Some(b) = p.band { r["size_band"] = b.json(); }
            self.rec(r);
        }
        // a stale pick (no curve seen) leaves
        if self.kes.picks.len() > PICKS_MAX { self.kes.picks.retain(|_, p| p.at.elapsed() < Duration::from_secs(120)); }
    }

    // ------------------------------------------------------------------------------------------------ the decision
    fn kes_scored(&mut self, s: Sc) {
        let mint = s.mint;
        if let Some(e) = s.err { *self.kes.n.not_scored.entry(e).or_default() += 1; self.kes.pend.remove(&mint); return; }
        self.kes.n.scored += 1;
        let dec_us = s.t_scored.saturating_sub(s.t_rx) / 1_000;
        self.kes.dec_us.add(dec_us as f32);
        if s.pick { self.kes.n.picks += 1; if s.n_nan > 0 { self.kes.n.nan_picks += 1; } }
        if !s.pick || s.src != "shred" {
            if s.pick { self.kes.n.exec_src += 1; }
            let why = if !s.pick { if !s.sol_quote { "non_sol" } else if s.mayhem { "mayhem" } else { "no_pick" } } else { "exec_source" };
            *self.kes.n.decisions.entry(why).or_default() += 1;
            self.kes.pend.remove(&mint);
            let r = self.kes_score_rec(&s, why, None, None, None);
            self.rec(r);
            return;
        }
        let Some(p) = self.kes.pend.get_mut(&mint) else {
            *self.kes.n.decisions.entry("window_gone").or_default() += 1;
            let r = self.kes_score_rec(&s, "window_gone", None, None, None);
            self.rec(r);
            return;
        };
        let now = arbx::feeds::clock::now_ns();
        let waited = now.saturating_sub(p.t_rx) / 1_000;
        let legs = Legs::of(p.create_legs.is_some(), p.not_plain, p.closed);
        let go = kc::legs_go(legs, self.kes.k.lu, waited, self.kes.k.wait_us);
        *self.kes.n.legs.entry(legs.s()).or_default() += 1;
        p.legs0 = Some(legs); p.waited0 = waited; p.go0 = Some(go);
        p.sc = Some(Box::new(s));
        // probe / live: decided now unless it waits; log: the record when the window closes (both legs states journaled)
        let decide_now = match (self.kes.mode.sends(), go) { (true, Go::Wait) => false, (true, _) => true, (false, _) => legs != Legs::Open || waited >= self.kes.k.wait_us };
        if decide_now { self.kes_finish(mint); }
    }
    /// a pick's final decision: the legs rule, the run's rules, the guard -> a would-buy (log) / a window (probe / live) / a skip; the record
    fn kes_finish(&mut self, mint: Pk) {
        let Some(mut p) = self.kes.pend.remove(&mint) else { return };
        let Some(s) = p.sc.take() else { return };
        let now = arbx::feeds::clock::now_ns();
        let waited = now.saturating_sub(p.t_rx) / 1_000;
        let k = self.kes.k.clone();
        let legs = Legs::of(p.create_legs.is_some(), p.not_plain, p.closed);
        // the rule's decision: made at the score (skip / buy), or at the wait's end (wait)
        let go = match p.go0 { Some(Go::Wait) | None => kc::legs_go(legs, k.lu, waited, k.wait_us), Some(g) => g };
        let go = if go == Go::Wait { Go::Buy { exact: true } } else { go };
        // dip82b: the pick's own size (kestrel_size_table by its score; no table = the flat kestrel_size_sol)
        let (size, band) = k.size_for(s.score);
        let g = kc::guard(p.create_legs.as_deref(), p.launch.dev_buy_lamports, &p.bundle, k.fee_bps, size, k.tol);
        let cur = self.sh.cur_slot();
        let dl = kc::deadline(p.slot);
        let mode = self.kes.mode;
        let why: Option<&'static str> = match go {
            Go::Skip(w) => Some(w),
            Go::Wait => None,
            Go::Buy { .. } => {
                if g.is_none() { Some("guard_fail") }
                else if self.bl_listed(&p.signer) || self.bl_listed(&s.creator) || self.bl_listed(&p.launch.creator) { Some("blocklist") }
                else if let Some(r) = psrearm::launch_refusal(Some(&p.launch), self.allow_holder) { Some(r) }
                else if self.kes.bought.contains(&mint) { Some("bought") }
                else if cur > dl { Some("late") }
                else if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") }
                else if breaker_paused(&self.sh) { Some("breaker") }
                else if self.paused47_peek() { Some("pause_window") }
                else if self.armed.contains_key(&mint) { Some("blocked_armed") }
                else if self.pos.contains_key(&mint) || self.free_at.get(&mint).is_some_and(|f| Instant::now() < *f) { Some("blocked_position") }
                else if self.atas.contains_key(&mint) { Some("blocked_ata_open") }
                else if (self.sh.kes.open_pos.load(Ordering::Relaxed) as usize + self.kes.lw.keys().filter(|w| self.wins.get(w).is_some_and(|x| x.disarmed.is_none())).count()) as u64 >= k.max_open { Some("max_open") }
                else { None }
            }
        };
        let decision: &'static str = match (why, mode.sends()) { (Some(w), _) => w, (None, false) => "would_buy", (None, true) => "buy" };
        *self.kes.n.decisions.entry(decision).or_default() += 1;
        let mut wid: Option<u64> = None;
        if why.is_none() {
            let (vq, exp, min_out) = g.unwrap_or_default();
            if mode.sends() {
                self.kes.seq += 1;
                let kw = KW { lo: p.slot, hi: dl, min_out, tries: k.tries, seq: self.kes.seq };
                let vtok = ((snipe::CURVE_VQ0 as u128 * snipe::CURVE_VT0 as u128) / vq.max(1) as u128) as u64;
                let id = self.pf1_arm_kes(mint, kw, vq, vtok, arbx::presend::fee_rate(k.fee_bps - kc::CREATOR_BPS, kc::CREATOR_BPS), (p.slot, 0, 0), p.launch.clone(), size, k.exit, k.tries);
                self.kes.lw.insert(id, mint);
                self.kes.n.buys += 1;
                wid = Some(id);
                self.line(format!("  KESTREL BUY w{id} {} score {:.4} >= {} | {:.3} SOL{}, min_out {} (fee {:.2}%, tol {:.1}%), deadline slot {dl} | legs {} ({} bundle legs) | decided {} us after the first shred",
                    b58(&mint), s.score, k.thr, sol(size), band.map_or(String::new(), |b| format!(" (band {})", b.label())), min_out, k.fee_bps as f64 / 100.0, k.tol * 100.0, legs.s(), p.n_bundle, waited));
            } else { self.kes.n.would += 1; }
            if let Some(b) = band { self.kes.n.band(&b).buys += 1; }
            let _ = exp;
        }
        // the pick's paper value (every pick with a guard: the decisions compared later)
        if let Some((_, exp, _)) = g {
            if self.kes.picks.len() < PICKS_MAX {
                self.kes.picks.insert(mint, PickT { c: p.slot, c_idx: None, tokens: exp, size, fr: 0.0125, decision, tape: Vec::new(), end: None, w: wid, at: Instant::now(), band });
            }
        }
        let gj = g.map(|(vq, exp, mo)| json!({"vq_state": vq, "expected_tokens": exp, "min_out": mo, "create_slot_fee_bps": k.fee_bps, "first_tol": k.tol, "deadline_slot": dl,
            "create_legs": p.create_legs.as_ref().map(|v| v.len()), "bundle_legs": p.bundle.len(), "exact": matches!(go, Go::Buy { exact: true }) && legs != Legs::CreateUnknown}));
        let lj = json!({"at_score": p.legs0.map(|l| l.s()), "waited_us_at_score": p.waited0, "at_decision": legs.s(), "waited_us": waited, "bundle_txs": p.n_bundle, "closed": p.closed, "not_plain": p.not_plain,
            "create_legs_known": p.create_legs.is_some(), "rule": k.lu.s()});
        let mut r = self.kes_score_rec(&s, decision, Some(lj), gj, wid);
        r["legs_known"] = (p.legs0 == Some(Legs::Known)).into();
        if let Some(b) = band { r["size"] = sol(size).into(); r["size_band"] = b.json(); }
        self.rec(r);
    }
    /// the kestrel_score record
    fn kes_score_rec(&self, s: &Sc, decision: &str, legs: Option<serde_json::Value>, guard: Option<serde_json::Value>, w: Option<u64>) -> serde_json::Value {
        let mut r = json!({"ev": "kestrel_score", "mint": b58(&s.mint), "slot": s.slot, "src": s.src, "signer": b58(&s.signer), "user": b58(&s.user), "creator": b58(&s.creator), "score": if s.score.is_finite() { json!(s.score) } else { serde_json::Value::Null },
            "thr": self.kes.k.thr, "pick": s.pick, "n_nan": s.n_nan, "decision_us": s.t_scored.saturating_sub(s.t_rx) / 1_000, "score_us": s.us, "legs_known": serde_json::Value::Null,
            "state_gap": {"exec_lag_slots": s.exec_lag, "snapshot_gap_slots": s.snap_gap}, "sol_quote": s.sol_quote, "mayhem": s.mayhem, "dev_src": s.dev_src, "ix_src": s.ix_src, "meta_src": s.meta_src,
            "dev_sol": s.x.first().copied().filter(|v| v.is_finite()), "symbol": s.sym, "mode": self.kes.mode.s(), "decision": decision, "w": w,
            "gmgn": format!("https://gmgn.ai/sol/token/{}", b58(&s.mint)), "t": arbx::feeds::clock::now_ns()});
        if let Some(l) = legs { r["legs"] = l; }
        if let Some(g) = guard { r["guard"] = g; }
        if s.pick || self.kes.k.log_x { r["x"] = xj(&s.x); }
        r
    }

    // ------------------------------------------------------------------------------------------------ the tries
    /// one try's end: the counts and its record kestrel_try (`land` = the slot and block index; None: never seen)
    fn kes_try_done(&mut self, att: &Att, res: &str, err: &str, fee: u64, land: Option<(u64, Option<u64>)>) {
        let behind = land.and_then(|(s, i)| { let p = self.kes.picks.get(&att.mint)?; Some(kc::trades_between(&p.tape, (p.c, p.c_idx?), (s, i? as u32))) });
        let c = self.kes.picks.get(&att.mint).map(|p| p.c);
        let band = self.kes.picks.get(&att.mint).and_then(|p| p.band).or_else(|| self.kes.pos.get(&att.w).and_then(|x| x.band));
        let n = &mut self.kes.n;
        let lane = n.lanes.entry(att.path.clone()).or_default();
        match land { Some(_) => lane[1] += 1, None => lane[2] += 1 }
        *n.res.entry(res.to_string()).or_default() += 1;
        if land.is_some() { n.landed += 1; } else { n.unseen += 1; }
        let acked = pl::ack_of(att.tag).is_some_and(|a| (200..300).contains(&a.0));
        if land.is_some() { self.kes.unseen_run = 0; } else if acked { self.kes.unseen_run += 1; }
        let mut r = json!({"ev": "kestrel_try", "w": att.w, "sig": sig58(&att.sig), "mint": b58(&att.mint), "lane": att.path, "leader_client": att.client, "create_slot": c, "send_slot": att.slot, "deadline": att.deadline,
            "land_slot": land.map(|l| l.0), "index": land.and_then(|l| l.1), "slots_after_create": land.and_then(|l| c.map(|c| l.0.saturating_sub(c))), "trades_behind": behind, "res": res,
            "revert_reason": if res == "ok" || res == "unseen" { serde_json::Value::Null } else { res.into() }, "err": if err.is_empty() { serde_json::Value::Null } else { err.into() }, "fee": fee,
            "min_out": att.min_out, "tip": att.tip, "t": arbx::feeds::clock::now_ns()});
        if let Some(b) = band { r["size"] = sol(att.x46.spend).into(); r["size_band"] = b.json(); }
        self.rec(r);
    }
    /// pf1_att (drain_atts): a registered try
    pub(super) fn kes_att(&mut self, a: &Att) { self.kes.n.tries += 1; self.kes.n.lanes.entry(a.path.clone()).or_default()[0] += 1; }
    /// pf1_resolved: a try never seen by its deadline
    pub(super) fn kes_resolved(&mut self, att: &Att, res: &str) {
        if res != "unseen" { return; }
        self.kes_try_done(att, "unseen", "", 0, None);
        self.kes_stop_check();
    }
    /// on_arrival: a landed FAILED try (a revert): KESTREL's own revert-fee budget (never the run's 24 h fee budget), its record
    pub(super) fn kes_failed(&mut self, att: &Att, res: &str, err: &str, fee: u64, slot: u64, idx: Option<u64>) {
        self.kes.n.revert_fee += fee;
        self.kes.n.reverts += 1;
        self.kes_try_done(att, res, err, fee, Some((slot, idx)));
        self.kes_stop_check();
    }
    /// tick: a try's landing record says its kind
    pub(super) fn kes_land(&self, r: &mut serde_json::Value, l: &Land) { if self.kes_w(l.att.w) { r["kind"] = "kestrel".into(); } }
    /// pf1_fill (fill_inner): a try FILLED: the position's story, kestrel_fill (trades behind the create), one buy per mint per run
    pub(super) fn kes_fill(&mut self, att: &Att, t: &pl::Trade, fee: u64) -> Option<serde_json::Value> {
        let mint = t.mint;
        self.kes.n.fills += 1;
        self.kes.bought.insert(mint);
        let (c, behind) = self.kes.picks.get(&mint).map_or((None, None), |p| (Some(p.c), p.c_idx.map(|ci| kc::trades_between(&p.tape, (p.c, ci), (t.s, t.i)))));
        let band = self.kes.picks.get(&mint).and_then(|p| p.band);
        if let Some(b) = band { self.kes.n.band(&b).fills += 1; }
        if let Some(b) = behind { self.kes.n.behind.push(b); }
        self.kes_try_done(att, "ok", "", fee, Some((t.s, Some(t.i as u64))));
        self.kes.pos.insert(att.w, PosK { w: att.w, mint, sig: att.sig, c: c.unwrap_or(0), slot: t.s, idx: t.i, size: t.sol, tokens: t.tok, behind, sell: None, closed: None, done: false, band });
        let j = json!({"name": kc::NAME, "create_slot": c, "slot": t.s, "idx": t.i, "slots_after_create": c.map(|c| t.s.saturating_sub(c)), "send_slot": att.slot, "size": att.x46.spend, "tokens": t.tok, "sol_in": t.sol,
            "trades_behind": behind, "min_out": att.min_out, "fee": fee, "tip": att.tip, "path": att.path});
        let mut r = json!({"ev": "kestrel_fill", "w": att.w, "mint": b58(&mint), "sig": sig58(&att.sig), "create_slot": c, "slot": t.s, "index": t.i, "size": sol(t.sol), "tokens": t.tok, "min_out": att.min_out,
            "trades_behind": behind, "lane": att.path, "fee": fee, "tip": att.tip, "t": arbx::feeds::clock::now_ns()});
        if let Some(b) = band { r["spend"] = sol(att.x46.spend).into(); r["size_band"] = b.json(); }
        self.rec(r);
        Some(j)
    }
    pub(super) fn kes_fill_budget(&mut self) { self.kes_stop_check(); }
    pub(super) fn kes_pos_sync(&mut self) {
        let n = self.pos.values().filter(|p| self.kes_w(p.w)).count() as u64;
        self.sh.kes.open_pos.store(n, Ordering::Relaxed);
    }
    pub(super) fn kes_exit_note(&mut self, w: u64, why: &'static str) { if self.kes_w(w) { *self.kes.n.exits.entry(why).or_default() += 1; } }
    /// close_pos: a KESTREL position is done: kestrel_exit (its sell's landing); kestrel_realized when the result is in
    pub(super) fn kes_close_pos(&mut self, p: &PPos, sold: bool) {
        self.kes.n.closed += 1;
        if !sold { self.kes.n.unsold += 1; }
        let Some(x) = self.kes.pos.get_mut(&p.w) else { return };
        x.sell = p.sell_lands.last().map(|l| (l.0, p.sells.last().map(|s| s.0.clone()).unwrap_or_default()));
        x.closed = Some(Instant::now());
        let x = x.clone();
        self.rec(json!({"ev": "kestrel_exit", "w": x.w, "mint": b58(&x.mint), "sig": sig58(&x.sig), "create_slot": x.c, "slot": x.slot, "index": x.idx, "size": sol(x.size), "tokens": x.tokens, "trades_behind": x.behind,
            "sold": sold, "sell_slot": x.sell.as_ref().map(|s| s.0), "sell_sig": x.sell.as_ref().map(|s| s.1.clone()), "held_slots": x.sell.as_ref().map(|s| s.0 as i64 - x.slot as i64),
            "curve_pnl": p.curve_pnl().map(|v| v as f64 / 1e9), "t": arbx::feeds::clock::now_ns()}));
    }
    fn kes_realized_rec(&mut self, w: u64, realized: Option<i64>) {
        let Some(x) = self.kes.pos.get_mut(&w) else { return };
        if x.done { return; }
        x.done = true;
        let x = x.clone();
        let n = &self.kes.n;
        let mut r = json!({"ev": "kestrel_realized", "w": w, "mint": b58(&x.mint), "sig": sig58(&x.sig), "create_slot": x.c, "slot": x.slot, "size": sol(x.size), "trades_behind": x.behind,
            "realized": realized.map(|r| r as f64 / 1e9), "total": n.realized as f64 / 1e9, "n": n.rz_n, "t": arbx::feeds::clock::now_ns()});
        if let Some(b) = x.band {
            let bn = n.by_band.get(&b.label());
            r["size_band"] = b.json();
            r["band_total"] = bn.map(|v| json!({"fills": v.fills, "wins": v.wins, "realized": v.realized as f64 / 1e9, "n": v.rz_n})).unwrap_or(serde_json::Value::Null);
        }
        self.rec(r);
    }
    /// pf1_end (disarm): a live KESTREL window ended
    pub(super) fn kes_end(&mut self, id: u64, why: &'static str, land: serde_json::Value) {
        self.sh.kes.del(id);
        let Some(mint) = self.kes.lw.get(&id).copied() else { return };
        *self.kes.n.win_ends.entry(why).or_default() += 1;
        if why == "superseded" { self.kes.n.superseded += 1; }
        if !self.kes.pos.contains_key(&id) && !self.pos.values().any(|p| p.w == id) && why != "fill" && !self.atts.values().any(|(a, d)| a.w == id && !*d) { self.kes.lw.remove(&id); }
        self.rec(json!({"ev": "kestrel_window_end", "w": id, "mint": b58(&mint), "why": why, "land": land, "slot": self.sh.cur_slot(), "t": arbx::feeds::clock::now_ns()}));
    }
    /// every KESTREL sender window ends (the mode left probe / live, a stop, the run's pause / kill switch)
    pub(super) fn kes_end_windows(&mut self, why: &'static str) {
        let ids: Vec<u64> = self.kes.lw.keys().copied().filter(|id| self.wins.get(id).is_some_and(|w| w.disarmed.is_none())).collect();
        for id in ids { self.disarm(id, why); }
    }
    /// a T2 / RA / PD7 / HM1 / DEVX / MC2 arm takes the token: KESTREL's window on it ends "superseded" (they win)
    pub(super) fn kes_take_over(&mut self, mint: &Pk) {
        if self.kes.lw.is_empty() { return; }
        let Some(&w) = self.armed.get(mint) else { return };
        if self.kes_w(w) && self.wins.get(&w).is_some_and(|x| x.disarmed.is_none()) { self.disarm(w, "superseded"); }
    }

    // ------------------------------------------------------------------------------------------------ the stops
    /// THE AUTO-STOPS (after a try's landing, a fill, a realized result, every tick): a budget or the stage stop, the watchdog -> back to
    /// LOG by itself, held; kestrel_stop + the ledger-mode record + a line + an alert
    pub(super) fn kes_stop_check(&mut self) {
        if !self.kes.mode.sends() { return; }
        let hit = if self.kes.unseen_run >= UNSEEN_RUN_MAX { Some(("tries_unseen", format!("{} acked KESTREL tries in a row were never seen landing or failing: the engine may be blind to its own tries", self.kes.unseen_run))) }
            else { kc::stop_why(self.kes.mode, &self.kes.stop_in(), &self.kes.k) };
        if let Some((why, what)) = hit { self.kes_stop_now(why, what); }
    }
    pub(super) fn kes_stop_now(&mut self, why: &'static str, what: String) {
        let from = self.kes.mode;
        if !from.sends() { return; }
        self.kes.unseen_run = 0;
        self.kes.trips += 1;
        self.kes.m.latch(why);
        self.kes.stop = Some((why, what.clone()));
        let n = &self.kes.n;
        self.rec(json!({"ev": "kestrel_stop", "why": why, "what": what, "mode_was": from.s(), "fills": n.fills, "realized": n.realized as f64 / 1e9, "realized_n": n.rz_n, "revert_fees": sol(n.revert_fee),
            "hours": self.kes.secs() / 3600.0, "limits": self.kes.k.json(), "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  KESTREL STOPPED ITSELF ({why}: {what}): kestrel {} -> log (an open KESTREL position finishes its exit). To continue: read the stop, raise its key if it is a budget, write \"kestrel\": \"log\", then \"{}\" [STOP]", from.s(), from.s()));
        self.kes_set_mode(Mode::Log, from, "stop", Some(why));
        self.alert(arbx::alerts::Level::Warning, "dip_kestrel_stop", why, "⏸️", "KESTREL back to LOG: it stopped itself", arbx::alerts::format::Body::new().kv("stop", why.to_string()).kv("what", what).kv("mode", from.s().to_string()));
    }

    // ------------------------------------------------------------------------------------------------ tick / state / run end
    pub(super) fn kes_tick(&mut self, _slot_now: u64) {
        self.kes_ctl_check(false);
        if !self.kes.used { return; }
        // the run's stop / profit lock / breaker pause / pause window: no KESTREL try while they hold
        if !self.kes.lw.is_empty() && self.kes.mode.sends() {
            let why = if self.stopped.is_some() || DIP_NO_FIRE.load(Ordering::Relaxed) { Some("stopped") } else if breaker_paused(&self.sh) { Some("breaker") } else if self.paused47_peek() { Some("pause_window") } else { None };
            if let Some(w) = why { self.kes_end_windows(w); }
        }
        let mut rz: Vec<(u64, i64)> = Vec::new();
        while let Ok(x) = self.kes.rz_rx.try_recv() { rz.push(x); }
        for (w, pnl) in rz {
            self.kes.n.realized += pnl; self.kes.n.rz_n += 1;
            if pnl > 0 { self.kes.n.wins += 1; }
            if let Some(b) = self.kes.pos.get(&w).and_then(|x| x.band) { let bn = self.kes.n.band(&b); bn.realized += pnl; bn.rz_n += 1; if pnl > 0 { bn.wins += 1; } }
            self.kes_realized_rec(w, Some(pnl));
        }
        let late: Vec<u64> = self.kes.pos.values().filter(|p| !p.done && p.closed.is_some_and(|t| t.elapsed() >= Duration::from_secs(120))).map(|p| p.w).collect();
        for w in late { self.kes_realized_rec(w, None); }
        if self.kes.pos.len() > 256 { self.kes.pos.retain(|_, p| !p.done); }
        if !self.kes.lw.is_empty() {
            self.kes_pos_sync();
            let open: FxHashSet<u64> = self.pos.values().map(|p| p.w).collect();
            let wins = &self.wins;
            let inflight: FxHashSet<u64> = self.atts.values().filter(|(_, d)| !*d).map(|(a, _)| a.w).collect();
            self.kes.lw.retain(|id, _| open.contains(id) || inflight.contains(id) || wins.get(id).is_some_and(|w| w.disarmed.is_none()));
        }
        if !self.kes.pend.is_empty() { self.kes_pend_check(); }
        self.kes_stop_check();
        if self.kes.on && self.kes.last_state.is_none_or(|t| t.elapsed() >= STATE_EVERY) { self.kes.last_state = Some(Instant::now()); let j = self.kes_state_json(); self.rec(j); }
    }
    /// kestrel_state (every 60 s; run_end's counts)
    pub(super) fn kes_state_json(&self) -> serde_json::Value {
        let (l, n, k) = (&self.kes, &self.kes.n, &self.kes.k);
        let hours = l.on_since.map_or(0.0, |t| t.elapsed().as_secs_f64() / 3600.0).max(1e-9);
        let bs = l.secs();
        let left = |cap: u64, used: u64| sol(cap.saturating_sub(used));
        let (p50, p99) = l.dec_us.pct();
        let ld = l.load.done.as_ref();
        let mut j = json!({"ev": "kestrel_state", "mode": l.mode.s(), "held": l.m.held, "stop": l.stop.as_ref().map(|s| json!({"why": s.0, "what": s.1})), "t": arbx::feeds::clock::now_ns()});
        j["load"] = json!({"asked": l.load.asked.is_some(), "ok": ld.map(|x| x.ok.is_ok()), "err": ld.and_then(|x| x.ok.as_ref().err().cloned()), "model_sha256": ld.map(|x| x.sha256.clone()),
            "gap_min": ld.and_then(|x| x.gap_s).map(|g| g as f64 / 60.0), "last_launch_slot": ld.and_then(|x| x.last_slot), "probe_live_ok": l.ready().is_ok(), "why_not": l.ready().err()});
        j["thread"] = lk(&l.stats).clone();
        j["creates"] = json!({"shred": n.shred_creates, "scored": n.scored, "not_scored": n.not_scored, "picks": n.picks, "exec_source_picks": n.exec_src, "nan_picks": n.nan_picks,
            "scored_per_h": n.scored as f64 / hours, "picks_per_h": n.picks as f64 / hours, "hours_on": hours});
        j["legs"] = json!({"at_score": n.legs, "known_share": l.legs_known_share(), "rule": k.lu.s()});
        j["decisions"] = json!(n.decisions);
        j["decision_us"] = json!({"p50": p50, "p99": p99});
        j["tries"] = json!({"sent": n.tries, "landed": n.landed, "unseen": n.unseen, "reverts": n.reverts, "revert_fees": sol(n.revert_fee), "results": n.res, "dry": self.sh.kes.dry.load(Ordering::Relaxed),
            "not_sent": lk(&self.sh.kes.skips).clone()});
        j["lanes"] = serde_json::Value::Object(n.lanes.iter().map(|(k, v)| (k.clone(), json!({"sent": v[0], "landed": v[1], "unseen": v[2]}))).collect());
        j["fills"] = n.fills.into(); j["wins"] = n.wins.into(); j["realized"] = json!(n.realized as f64 / 1e9); j["realized_n"] = n.rz_n.into();
        j["behind_median"] = json!(super::lc1ctl::median(&n.behind)); j["exits"] = json!(n.exits); j["closed"] = n.closed.into(); j["unsold"] = n.unsold.into(); j["superseded"] = n.superseded.into();
        j["window_ends"] = json!(n.win_ends);
        j["paper"] = json!({"n": n.paper_n, "sum": n.paper as f64 / 1e9, "by_decision": n.paper_by.iter().map(|(k, v)| (k.to_string(), json!({"n": v.0, "sum": v.1 as f64 / 1e9}))).collect::<serde_json::Map<_, _>>()});
        j["create_exec_checks"] = json!({"n": n.exec_checks, "dev_inexact": n.dev_inexact});
        j["budgets_left"] = json!({"fills": k.max_fills.saturating_sub(n.fills), "loss": sol(k.loss_cap) + (n.realized.min(0) as f64 / 1e9), "revert_fee": left(k.revert_fee, n.revert_fee), "hours": (k.max_hours - bs / 3600.0).max(0.0),
            "pnl_stop_after": kc::STOP_PNL_FILLS.saturating_sub(n.rz_n)});
        j["hours_buy"] = json!(bs / 3600.0);
        // dip82b: per size band (only when kestrel_size_table sized a pick)
        if !n.by_band.is_empty() {
            j["by_size"] = serde_json::Value::Object(n.by_band.iter().map(|(l, v)| (l.clone(), json!({"i": v.i, "min_score": v.min, "size": sol(v.size), "buys": v.buys, "fills": v.fills, "wins": v.wins,
                "realized": v.realized as f64 / 1e9, "realized_n": v.rz_n, "paper_n": v.paper_n, "paper": v.paper as f64 / 1e9}))).collect());
        }
        j["open"] = self.sh.kes.open_pos.load(Ordering::Relaxed).into(); j["windows"] = l.lw.len().into(); j["trips"] = l.trips.into();
        j["keys"] = l.state();
        j
    }
    /// the 60 s status line's part ("" until KESTREL was on once)
    pub(super) fn kes_status(&self) -> String {
        if !self.kes.used { return String::new(); }
        let (l, n) = (&self.kes, &self.kes.n);
        let ld = match l.load.done.as_ref() { None if l.load.asked.is_some() => "loading".to_string(), None => "-".to_string(), Some(x) if x.ok.is_err() => "FAILED".to_string(),
            Some(x) => format!("gap {}m", x.gap_s.map_or("?".to_string(), |g| format!("{:.0}", g as f64 / 60.0))) };
        format!(" | KESTREL {}{} [{}]: scored {} picks {} (legs known {}) | would {} buys {} | tries {} landed {} reverts {} ({:.4} SOL) | fills {} realized {:+.4} SOL over {}{}",
            l.mode.s().to_uppercase(), l.m.held.map(|h| format!(" (held: {h})")).unwrap_or_default(), ld, n.scored, n.picks, l.legs_known_share().map_or("n/a".to_string(), |s| format!("{:.0}%", s * 100.0)),
            n.would, n.buys, n.tries, n.landed, n.reverts, sol(n.revert_fee), n.fills, n.realized as f64 / 1e9, n.rz_n, l.stop.as_ref().map(|s| format!(" | STOPPED: {}", s.0)).unwrap_or_default())
    }
    /// run_end's "dip82_kestrel" (None until KESTREL was on once)
    pub(super) fn kes_finish_run(&mut self) -> Option<serde_json::Value> {
        if !self.kes.used { return None; }
        let open: Vec<u64> = self.kes.pos.values().filter(|p| !p.done).map(|p| p.w).collect();
        for w in open { self.kes_realized_rec(w, None); }
        let mut j = self.kes_state_json();
        j["ev"] = serde_json::Value::Null;
        j["ctl_changes"] = self.kes.ctl_changes.into();
        j["ctl_errors"] = self.kes.ctl_errors.into();
        Some(j)
    }
}

#[cfg(test)]
#[path = "dip82_kestrel_tests.rs"]
mod dip82_kestrel_tests;
