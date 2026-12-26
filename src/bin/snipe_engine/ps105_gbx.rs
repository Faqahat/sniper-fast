// =====================================================================================================================
// dip105 GBX ("gbx", 26 Dec 2026): a pre-sent try's COPY as a one-transaction bundle through Astralane's Gravity Block Exchange, in slots
// whose leader is on GBX's connected list. Facts: sniper-handoff/dip105/GBX_FACTS.md. The client, the request, the list and the rate limit
// are src/send/gbx.rs.
//
// **LIVE IS REFUSED BY THIS BUILD** (send::gbx::RELEASED = false): "gbx": "live" is refused aloud and runs as log. In log every GBX try is
// built, signed and recorded (`gbx_request`: the request's fields, its length and sha256) and NEVER sent; no login is made; the only call to
// the provider is the keyless, read-only list of connected leaders (a helper task, once a minute).
//
// WHAT A GBX TRY IS: after a normal try of a T2 / RE-ARM / state-arm window went to its lane as always, and only if
//   * the try's slot is on a FRESH connected list (not older than "gbx_max_age_s"; fetched off the hot path) and the list's validator is the
//     leader our own schedule names,
//   * the window had fewer than "gbx_tries" GBX tries in this slot,
//   * a fee is given: the send plan's cell ("gbx_fee", for a slot the plan sends) or the key "gbx_fee"; cut to "gbx_fee_cap",
//   * the finished instruction list can succeed in no other way than by a buy (send::gbx::twin_ixs -> jitotip::can_tip),
//   * a GBX lane (an enabled [[send]] entry of kind gbx-bundle = one auth key at one regional endpoint) has room in its second: the lane
//     of the leader's own region first, with "gbx_cross" on (the default) any other after it,
// the same instructions are signed once more with the CU price that pays the fee (the slot's i-th copy: i micro-lamports more, so no two
// copies are the same bytes) and without any tip, and go out as
// SendBundle{packets: [that transaction], slot: the try's slot, target_accounts: [the coin's curve]}.
// NOTHING OF THE NORMAL TRY MOVES: it is sent before the copy is even looked at, on its own lane, at its own price. "A leader not on a fresh
// list = the try goes the normal way" holds for every try, always; the GBX try is one more try that costs nothing when it fails.
// Only one of a window's tries can fill (the account creation cannot be repeated), whichever way it went.
//
// THE EXPENSIVE MISTAKE (a transaction signed with a GBX fee landing the normal way: failed, it pays the fee): the copy is handed to
// `send::gbx::Gbx::send` alone. A gbx-bundle path cannot stand in a route (refused at the start) and `send::Path::send` refuses the kind.
//
// THE HOT PATH NEVER WAITS: the list and the token are read with try_lock (busy = not this try), the rate limit likewise, the send is
// spawned on the runtime; one relaxed load without the key.
//
// KEYS (the ledger control file; none of them = the engine without this part byte for byte):
//   "gbx"            off | log | live   absent = off. live: REFUSED by this build (it stays at log)
//   "gbx_fee"        5000..10000000 lamports: the priority fee of a GBX try where no plan cell names one. Absent: only planned slots get one
//   "gbx_fee_cap"    5000..10000000 lamports, absent 2500000: the most a GBX try pays (a fill pays it in full, a failed try nothing)
//   "gbx_tries"      1..8, absent 1: GBX tries for one window in one slot (the slot's first normal tries get them)
//   "gbx_max_age_s"  10..3600, absent 180: a connected list older than this is no list
//   "gbx_refresh_s"  20..600, absent 60: how often the helper asks for the list
//   "gbx_cross"      on | off, absent on: a lane of another region may carry the try (GBX forwards between its regions)
// RECORDS (only while a key is there): presend_live_ledger_mode + "dip105"; gbx_request (every GBX try); gbx_leaders (a list read);
// gbx_token (a login, live only); gbx_answer (a sent bundle's answer, live only); gbx_status + the "GBX status:" line each minute.
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};
use arbx::send::gbx;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8};

pub const NAME: &str = "GBX";
pub const K_MODE: &str = "gbx";
pub const K_FEE: &str = "gbx_fee";
pub const K_CAP: &str = "gbx_fee_cap";
pub const K_TRIES: &str = "gbx_tries";
pub const K_AGE: &str = "gbx_max_age_s";
pub const K_REFRESH: &str = "gbx_refresh_s";
pub const K_CROSS: &str = "gbx_cross";
pub const KEYS: [&str; 7] = [K_MODE, K_FEE, K_CAP, K_TRIES, K_AGE, K_REFRESH, K_CROSS];
pub const CAP_DEF: u64 = 2_500_000;
pub const MAX_TRIES_SLOT: u64 = 8;
const CTL_EVERY: Duration = Duration::from_secs(10);
const STATUS_EVERY: Duration = Duration::from_secs(60);

/// LIVE needs the release (send::gbx::RELEASED). The engine's own tests can open it for an endpoint on this machine
#[cfg(test)]
pub static TEST_LIVE: AtomicBool = AtomicBool::new(false);
#[inline]
pub fn released() -> bool {
    #[cfg(test)]
    if TEST_LIVE.load(Ordering::Relaxed) { return true; }
    gbx::RELEASED
}

// ---------------------------------------------------------------------------------------------------------------- the keys
#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub mode: M3, /// lamports; 0 = no key
    pub fee: u64, pub cap: u64, pub tries: u32, pub age_s: u64, pub refresh_s: u64, pub cross: bool }
impl Default for Keys { fn default() -> Keys { Keys { mode: M3::Off, fee: 0, cap: CAP_DEF, tries: 1, age_s: 180, refresh_s: 60, cross: true } } }
#[derive(Debug, PartialEq)]
pub struct Ctl { pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }
fn check(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    let int = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("a whole number {lo}..{hi}"));
    match k {
        K_MODE => x.as_str().and_then(M3::parse).map(|_| ()).ok_or_else(|| "off | log | live".into()),
        K_FEE | K_CAP => int(gbx::MIN_FEE, gbx::MAX_FEE),
        K_TRIES => int(1, MAX_TRIES_SLOT),
        K_AGE => int(10, 3_600),
        K_REFRESH => int(20, 600),
        _ => x.as_str().filter(|s| *s == "on" || *s == "off").map(|_| ()).ok_or_else(|| "on | off".into()),
    }
}
/// the control file's keys of this part (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let mut errs = Vec::new();
    let vals = KEYS.iter().map(|k| (*k, match o.get(*k).filter(|x| !x.is_null()) {
        None => Kv::Absent,
        Some(x) => match check(k, x) { Ok(()) => Kv::Val(x.clone()), Err(w) => { errs.push((k.to_string(), format!("\"{k}\": {x} ({w})"))); Kv::Bad } },
    })).collect();
    for k in o.keys() { if (k == "gbx" || k.starts_with("gbx_")) && !KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown GBX key"))); } }
    let any = !errs.is_empty() || o.keys().any(|k| KEYS.contains(&k.as_str()));
    Ok(Ctl { vals, errs, any })
}

// ---------------------------------------------------------------------------------------------------------------- what is shared
/// why a GBX try was not made (counted; the status record says how often)
pub const SKIPS: [&str; 12] = ["list_busy", "list_stale", "leader_mismatch", "no_fee", "no_lane", "rate", "auth_stale", "shape", "build_error", "too_big", "dry_run", "not_released"];
pub const S_BUSY: usize = 0; pub const S_STALE: usize = 1; pub const S_LEADER: usize = 2; pub const S_NOFEE: usize = 3; pub const S_NOLANE: usize = 4; pub const S_RATE: usize = 5;
pub const S_AUTH: usize = 6; pub const S_SHAPE: usize = 7; pub const S_BUILD: usize = 8; pub const S_BIG: usize = 9; pub const S_DRY: usize = 10; pub const S_NOTREL: usize = 11;

/// one GBX lane: an enabled gbx-bundle [[send]] entry
pub struct Lane { pub name: String, pub gbx: Arc<gbx::Gbx> }

/// the sender's and the helpers' view (psctl47::F47; all zero / empty without the key)
pub struct GbxSh {
    /// 0 off, 1 log, 2 live (never 2 in this build)
    pub mode: AtomicU8,
    pub fee: AtomicU64, pub cap: AtomicU64, pub tries: AtomicU32, pub max_age_ms: AtomicU64, pub refresh_ms: AtomicU64, pub cross: AtomicBool,
    pub book: gbx::BookCell,
    pub lanes: std::sync::OnceLock<Vec<Lane>>,
    pub skips: [AtomicU64; 12],
    /// GBX tries built / handed to the runtime; their fees asked (lamports); connected slots a window had a normal try in
    pub built: AtomicU64, pub sent: AtomicU64, pub fee_sum: AtomicU64, pub seen: AtomicU64,
    /// the helpers' notes for the main loop's records
    pub ev_tx: crossbeam_channel::Sender<serde_json::Value>, pub ev_rx: crossbeam_channel::Receiver<serde_json::Value>,
    /// the helper tasks end
    pub stop: Arc<AtomicBool>,
    /// tests: the bytes of every request the sender built (None: not kept)
    #[cfg(test)]
    pub tap: Mutex<Option<Vec<Vec<u8>>>>,
}
impl Default for GbxSh {
    fn default() -> GbxSh {
        let (ev_tx, ev_rx) = crossbeam_channel::unbounded();
        let k = Keys::default();
        GbxSh { mode: AtomicU8::new(0), fee: AtomicU64::new(k.fee), cap: AtomicU64::new(k.cap), tries: AtomicU32::new(k.tries), max_age_ms: AtomicU64::new(k.age_s * 1_000), refresh_ms: AtomicU64::new(k.refresh_s * 1_000),
            cross: AtomicBool::new(k.cross), book: Default::default(), lanes: Default::default(), skips: Default::default(), built: AtomicU64::new(0), sent: AtomicU64::new(0), fee_sum: AtomicU64::new(0), seen: AtomicU64::new(0),
            ev_tx, ev_rx, stop: Arc::new(AtomicBool::new(false)), #[cfg(test)] tap: Mutex::new(None) }
    }
}
impl GbxSh {
    #[inline]
    fn skip(&self, i: usize) { self.skips[i].fetch_add(1, Ordering::Relaxed); }
    pub fn lanes(&self) -> &[Lane] { self.lanes.get().map_or(&[], |v| v.as_slice()) }
    fn set(&self, k: &Keys, mode: M3) {
        self.fee.store(k.fee, Ordering::Relaxed); self.cap.store(k.cap, Ordering::Relaxed); self.tries.store(k.tries, Ordering::Relaxed);
        self.max_age_ms.store(k.age_s * 1_000, Ordering::Relaxed); self.refresh_ms.store(k.refresh_s * 1_000, Ordering::Relaxed); self.cross.store(k.cross, Ordering::Relaxed);
        self.mode.store(match mode { M3::Off => 0, M3::Log => 1, M3::Live => 2 }, Ordering::Release);
    }
    pub fn skips_json(&self) -> serde_json::Value { SKIPS.iter().zip(&self.skips).filter_map(|(k, v)| { let n = v.load(Ordering::Relaxed); (n > 0).then(|| (k.to_string(), n.into())) }).collect::<serde_json::Map<String, serde_json::Value>>().into() }
}
fn unix_ms() -> i64 { (arbx::feeds::clock::now_ns() / 1_000_000) as i64 }

// ---------------------------------------------------------------------------------------------------------------- the sender's side
/// what the sender hands over of the normal try it has just sent
pub(super) struct Try<'a> { pub(super) w: &'a SWin, pub(super) att: &'a Att, pub(super) slot: u64, pub(super) leader: &'a str, pub(super) ixs: &'a [build::Ix], pub(super) bh: [u8; 32], pub(super) alts: &'a [&'a build::Alt], pub(super) keep: &'a [Pk] }

#[derive(Default)]
pub struct Snd105 { /// window -> (the slot, its GBX tries in it, the slot was counted as seen)
    w: FxHashMap<u64, (u64, u32, bool)> }
impl Snd105 {
    /// one relaxed load: the part runs (log or live)
    #[inline]
    pub(super) fn on(sh: &Shared) -> bool { sh.f47.gbx.mode.load(Ordering::Relaxed) != 0 }
    /// THE GBX COPY of the normal try `t` (already with its lane). `plan_fee(i)`: the send plan's fee for the slot's i-th GBX try
    pub(super) fn twin(&mut self, sh: &Shared, sc: &SCfg, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, t: Try, plan_fee: impl Fn(u32) -> Option<u64>) {
        let g = &sh.f47.gbx;
        let mode = g.mode.load(Ordering::Acquire);
        if mode == 0 { return; }
        let t0 = arbx::fast::mono_ns();
        // the list, without a wait; a slot that is not on it: nothing (nearly every slot)
        let Some(book) = g.book.get() else { g.skip(S_BUSY); return };
        let Some((val, region)) = book.at(t.slot) else { return };
        if self.w.len() > 4096 && !self.w.contains_key(&t.w.id) { let s = t.slot; self.w.retain(|_, x| x.0 + 256 >= s); }
        let e = self.w.entry(t.w.id).or_insert((0, 0, false));
        if e.0 != t.slot { *e = (t.slot, 0, false); }
        if !e.2 { e.2 = true; g.seen.fetch_add(1, Ordering::Relaxed); }
        if e.1 >= g.tries.load(Ordering::Relaxed) { return; }
        let now_ms = unix_ms();
        let age = now_ms - book.fetched_ms;
        if !book.fresh(now_ms, g.max_age_ms.load(Ordering::Relaxed) as i64) { g.skip(S_STALE); return; }
        // our own schedule must name the same leader (no schedule: the list alone decides)
        if !t.leader.is_empty() && t.leader != val { g.skip(S_LEADER); return; }
        let key_fee = g.fee.load(Ordering::Relaxed);
        let Some(asked) = plan_fee(e.1).or((key_fee > 0).then_some(key_fee)) else { g.skip(S_NOFEE); return };
        let fee = asked.min(g.cap.load(Ordering::Relaxed)).clamp(gbx::MIN_FEE, gbx::MAX_FEE);
        // the copy's instructions: only of a list that can succeed by a buy alone
        let (ixs, cu, price) = match gbx::twin_ixs(t.ixs, &sc.user, fee, e.1 as u64) { Ok(v) => v, Err(_) => { g.skip(S_SHAPE); return } };
        // a lane with room in its second: the leader's region first
        let live = mode == 2 && released() && !sc.cfg.dry;
        let lanes = g.lanes();
        let (mut pick, mut stale, mut any) = (None, false, false);
        'lanes: for own in [true, false] {
            if !own && !g.cross.load(Ordering::Relaxed) { break; }
            for (i, l) in lanes.iter().enumerate() {
                if l.gbx.region_is(region) != own { continue; }
                any = true;
                if live && l.gbx.cached_token(now_ms).is_none() { stale = true; continue; }
                if l.gbx.limiter.try_take(t0) { pick = Some(i); break 'lanes; }
            }
        }
        let Some(li) = pick else { g.skip(if !any { S_NOLANE } else if stale { S_AUTH } else { S_RATE }); return };
        let lane = &lanes[li];
        let raw = match build::compile_v0(sc.user, &ixs, t.bh, t.alts, t.keep) { Ok(m) => build::sign(&m, &sc.key), Err(_) => { g.skip(S_BUILD); return } };
        if raw.len() > 1232 { g.skip(S_BIG); return; }
        let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
        let req = gbx::request(&raw, t.slot, &[t.w.launch.bonding_curve]);
        let bytes = gbx::encode(&req);
        let sha = gbx::digest(&bytes);
        #[cfg(test)]
        if let Some(v) = g.tap.lock().unwrap().as_mut() { v.push(bytes.clone()); }
        let i = e.1;
        e.1 += 1;
        g.built.fetch_add(1, Ordering::Relaxed);
        g.fee_sum.fetch_add(gbx::fee_of(cu, price), Ordering::Relaxed);
        let t_send = arbx::feeds::clock::now_ns();
        let why = if live { "" } else if mode == 1 { "log" } else if sc.cfg.dry { g.skip(S_DRY); "dry_run" } else { g.skip(S_NOTREL); "not_released" };
        if live {
            // NOT RELEASED (unreachable in this build outside its own tests): the copy is registered as a try of its window BEFORE its bytes leave
            // (the main loop knows the signature before a landing can come), its failed fee is noted for the main loop's fallback, and the
            // bundle is handed to the runtime: this thread goes on at once
            let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
            let mut a = t.att.clone();
            (a.sig, a.tag, a.path, a.tip, a.t_send, a.wst, a.sp) = (sig, pl::PS_TAG | seq, lane.name.clone(), 0, t_send, "gbx", None);
            ps43_b::tier_fee_note(&sig, psfeeab::fail_fee(cu, price));
            let _ = atx.send(a);
            g.sent.fetch_add(1, Ordering::Relaxed);
            let (cl, tx, s58) = (lane.gbx.clone(), g.ev_tx.clone(), bs58::encode(&sig).into_string());
            let name = lane.name.clone();
            sc.handle.spawn(async move {
                let t = Instant::now();
                let r = cl.send(req).await;
                let ms = t.elapsed().as_secs_f64() * 1e3;
                let mut j = serde_json::json!({"ev": "gbx_answer", "sig": s58, "lane": name, "ms": (ms * 1e3).round() / 1e3, "t": arbx::feeds::clock::now_ns()});
                match r { Ok(u) => { j["ok"] = true.into(); j["uuid"] = u.into(); } Err(e) => { j["ok"] = false.into(); j["code"] = e.code().into(); j["err"] = e.to_string().chars().take(200).collect::<String>().into(); } }
                let _ = tx.send(j);
            });
        }
        let t1 = arbx::fast::mono_ns();
        let mut r = serde_json::json!({"ev": "gbx_request", "w": t.w.id, "n": t.att.n, "i": i, "mint": b58(&t.w.mint), "slot": t.slot, "leader": val.chars().take(8).collect::<String>(), "region": region,
            "lane": lane.name, "key": lane.gbx.pubkey().chars().take(8).collect::<String>(), "sig": bs58::encode(&sig).into_string(), "twin_of": bs58::encode(&t.att.sig).into_string(),
            "fee": gbx::fee_of(cu, price), "fee_asked": asked, "cu": cu, "cu_price": price, "target": [b58(&t.w.launch.bonding_curve)], "bytes": raw.len(), "req_bytes": bytes.len(), "req_sha256": sha,
            "mode": if mode == 2 { "live" } else { "log" }, "sent": live, "list_age_ms": age, "build_us": (t1 - t0) as f64 / 1e3, "t": t_send});
        if !live { r["why_not_sent"] = why.into(); }
        if asked != fee { r["fee_cut"] = true.into(); }
        let _ = out.send(Out::Rec(r));
    }
}

// ---------------------------------------------------------------------------------------------------------------- the helpers (off the hot path)
/// THE LIST'S KEEPER: every "gbx_refresh_s" it asks one lane's endpoint for the connected leaders (keyless, read-only) and swaps the list
/// in; a failed read keeps the old list, which then grows old. Asks nothing while the part is off. Ends with the run
pub(super) async fn keep_book(sh: Arc<Shared>) {
    let g = &sh.f47.gbx;
    let (mut k, mut asked_region) = (0usize, vec![false; g.lanes().len()]);
    while !sh.stop.load(Ordering::Relaxed) && !g.stop.load(Ordering::Relaxed) {
        let lanes = g.lanes();
        if g.mode.load(Ordering::Relaxed) == 0 || lanes.is_empty() { tokio::time::sleep(Duration::from_millis(250)).await; continue; }
        let l = &lanes[k % lanes.len()];
        // once a lane: where its endpoint says it is (the entry's region; its host name's first part until then)
        if !asked_region[k % lanes.len()] { if l.gbx.regions().await.is_ok() { asked_region[k % lanes.len()] = true; } }
        let t = Instant::now();
        match l.gbx.leaders().await {
            Ok(b) => {
                let slot = sh.cur_slot();
                let _ = g.ev_tx.send(serde_json::json!({"ev": "gbx_leaders", "ok": true, "lane": l.name, "region": l.gbx.region(), "validators": b.validators.len(), "slots": b.n_slots(),
                    "ahead": b.ahead(slot).into_iter().map(|x| (x.0, x.1.into())).collect::<serde_json::Map<String, serde_json::Value>>(), "ms": (t.elapsed().as_secs_f64() * 1e6).round() / 1e3, "t": arbx::feeds::clock::now_ns()}));
                g.book.set(b);
            }
            Err(e) => {
                let _ = g.ev_tx.send(serde_json::json!({"ev": "gbx_leaders", "ok": false, "lane": l.name, "err": arbx::rpc::scrub(&format!("{e:#}")).chars().take(200).collect::<String>(), "t": arbx::feeds::clock::now_ns()}));
                // the next lane's endpoint at the next turn
                k += 1;
            }
        }
        let until = Instant::now() + Duration::from_millis(g.refresh_ms.load(Ordering::Relaxed));
        while Instant::now() < until && !sh.stop.load(Ordering::Relaxed) && !g.stop.load(Ordering::Relaxed) && g.mode.load(Ordering::Relaxed) != 0 { tokio::time::sleep(Duration::from_millis(250)).await; }
    }
    g.stop.store(true, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------------------------------------------- the main loop's side
#[derive(Default)]
pub struct Gbx105 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    pub used: bool, pub k: Keys, /// what runs (live asked for = log in this build)
    pub eff: super::ps94_sp1::M3x, pub refused_live: bool,
    helpers: bool, status_at: Option<Instant>, pub ctl_changes: u64, pub ctl_errors: u64,
    /// the runtime the helper tasks are spawned on (the start's; the main loop's own thread may have none)
    rt: Option<tokio::runtime::Handle>,
    /// list reads: ok, failed; the last error
    pub reads: (u64, u64), pub last_err: Option<String>,
}

impl PsLive {
    pub(super) fn gbx_start(&mut self) {
        self.bh90.gbx = Gbx105 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), rt: tokio::runtime::Handle::try_current().ok(), ..Default::default() };
        self.gbx_ctl_check(true);
    }
    pub(super) fn gbx_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.gbx.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.gbx.ctl.as_mut() { c.2 = Instant::now(); }
        if force || mt != mt0 {
            if let Some(c) = self.bh90.gbx.ctl.as_mut() { c.1 = mt; }
            let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
            self.gbx_apply(got, &path);
        }
    }
    fn gbx_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip105").is_none() { r["dip105"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn gbx_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let old = self.bh90.gbx.k.clone();
        let mut k = Keys::default();
        for (key, v) in &c.vals {
            let n = |x: &serde_json::Value| x.as_u64().unwrap();
            match (*key, v) {
                (_, Kv::Absent) => {}
                (K_MODE, Kv::Val(x)) => k.mode = M3::parse(x.as_str().unwrap()).unwrap(), (K_MODE, Kv::Bad) => k.mode = old.mode,
                (K_FEE, Kv::Val(x)) => k.fee = n(x), (K_FEE, Kv::Bad) => k.fee = old.fee,
                (K_CAP, Kv::Val(x)) => k.cap = n(x), (K_CAP, Kv::Bad) => k.cap = old.cap,
                (K_TRIES, Kv::Val(x)) => k.tries = n(x) as u32, (K_TRIES, Kv::Bad) => k.tries = old.tries,
                (K_AGE, Kv::Val(x)) => k.age_s = n(x), (K_AGE, Kv::Bad) => k.age_s = old.age_s,
                (K_REFRESH, Kv::Val(x)) => k.refresh_s = n(x), (K_REFRESH, Kv::Bad) => k.refresh_s = old.refresh_s,
                (_, Kv::Val(x)) => k.cross = x.as_str() == Some("on"), (_, Kv::Bad) => k.cross = old.cross,
            }
        }
        if c.any && (k.mode != M3::Off || !c.errs.is_empty()) { self.bh90.gbx.used = true; }
        if !self.bh90.gbx.used { self.bh90.gbx.k = k; return; }
        for (key, e) in &c.errs {
            self.bh90.gbx.ctl_errors += 1;
            self.gbx_out(false, serde_json::json!({"key": key, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip105: \"{key}\" REFUSED ({e}): the old value stays"));
        }
        // LIVE IS REFUSED BY THIS BUILD: said aloud once per change to live; it runs as log
        let mut m = k.mode;
        if m == M3::Live && !released() {
            m = M3::Log;
            if old.mode != M3::Live || !self.bh90.gbx.refused_live {
                self.bh90.gbx.ctl_errors += 1;
                self.gbx_out(false, serde_json::json!({"key": K_MODE, "err": "not released", "kept": "log", "path": path}),
                    format!("  PRESEND LIVE LEDGER MODES dip105: \"{K_MODE}\": \"live\" is REFUSED BY THIS BUILD (it sends no bundle and makes no login): {NAME} runs as LOG (every GBX try is built and recorded, never sent)"));
            }
            self.bh90.gbx.refused_live = true;
        } else { self.bh90.gbx.refused_live = false; }
        // the lanes: every enabled gbx-bundle [[send]] entry that was built (once; none: said)
        if self.sh.f47.gbx.lanes.get().is_none() {
            let v: Vec<Lane> = ALL_PATHS.get().map(|p| p.list.iter().filter_map(|p| p.gbx.as_ref().map(|g| Lane { name: p.name.clone(), gbx: g.clone() })).collect()).unwrap_or_default();
            let _ = self.sh.f47.gbx.lanes.set(v);
        }
        let n_lanes = self.sh.f47.gbx.lanes().len();
        if m != M3::Off && n_lanes == 0 && self.bh90.gbx.eff.0 == M3::Off {
            self.gbx_out(false, serde_json::json!({"key": K_MODE, "err": "no gbx-bundle path", "path": path}), format!("  PRESEND LIVE LEDGER MODES dip105: {NAME} has no lane: no enabled [[send]] entry of kind gbx-bundle was built (nothing is made)"));
        }
        let was = (self.bh90.gbx.eff.0, old.clone());
        self.bh90.gbx.k = k.clone();
        self.bh90.gbx.eff = super::ps94_sp1::M3x(m);
        self.sh.f47.gbx.set(&k, m);
        // the helpers start with the part's first use (they sleep while it is off)
        if m != M3::Off && !self.bh90.gbx.helpers && n_lanes > 0 {
            if let Some(h) = self.bh90.gbx.rt.clone().or_else(|| tokio::runtime::Handle::try_current().ok()) {
                self.bh90.gbx.helpers = true;
                h.spawn(keep_book(self.sh.clone()));
                for (i, l) in self.sh.f47.gbx.lanes().iter().enumerate() {
                    let (sh, tx, name) = (self.sh.clone(), self.sh.f47.gbx.ev_tx.clone(), l.name.clone());
                    h.spawn(l.gbx.clone().keep_token(self.sh.f47.gbx.stop.clone(), move || sh.f47.gbx.mode.load(Ordering::Relaxed) == 2 && released(),
                        move |ok, how| { let _ = tx.send(serde_json::json!({"ev": "gbx_token", "ok": ok, "lane": name, "i": i, "how": how, "t": arbx::feeds::clock::now_ns()})); }));
                }
            }
        }
        if was == (m, k.clone()) { return; }
        self.bh90.gbx.ctl_changes += 1;
        let how = match m { M3::Off => "OFF: nothing is made".to_string(), M3::Log => "LOG: every GBX try is built and recorded, NEVER sent".to_string(), M3::Live => "LIVE".to_string() };
        let lanes: Vec<serde_json::Value> = self.sh.f47.gbx.lanes().iter().map(|l| serde_json::json!({"lane": l.name, "region": l.gbx.region(), "key": l.gbx.pubkey(), "per_sec": l.gbx.limiter.per_sec(), "host": l.gbx.host})).collect();
        let j = serde_json::json!({"dip105": {K_MODE: m.s(), "asked": k.mode.s(), "released": released(), K_FEE: k.fee, K_CAP: k.cap, K_TRIES: k.tries, K_AGE: k.age_s, K_REFRESH: k.refresh_s, K_CROSS: if k.cross { "on" } else { "off" }, "lanes": lanes},
            "was": {"dip105": {K_MODE: was.0.s()}}, "path": path});
        self.gbx_out(true, j, format!("  PRESEND LIVE LEDGER MODES dip105: {NAME} {how} | {} lane(s): {} | fee {} lamports (the plan's \"gbx_fee\" first), at most {} | {} a window and slot | list at most {} s old, asked every {} s | other regions' lanes {} ({path})",
            n_lanes, self.sh.f47.gbx.lanes().iter().map(|l| format!("{} [{} {}/s]", l.name, l.gbx.region(), l.gbx.limiter.per_sec())).collect::<Vec<_>>().join(", "),
            if k.fee > 0 { k.fee.to_string() } else { "none by key".into() }, k.cap, k.tries, k.age_s, k.refresh_s, if k.cross { "may carry" } else { "never carry" }));
    }
    /// each pass of the main loop while the part has a control file or is used: the keys, the helpers' notes, the status
    pub(super) fn gbx_tick(&mut self) {
        self.gbx_ctl_check(false);
        if !self.bh90.gbx.used { return; }
        while let Ok(j) = self.sh.f47.gbx.ev_rx.try_recv() {
            if j["ev"] == "gbx_leaders" {
                let ok = j["ok"] == true;
                let first = self.bh90.gbx.reads == (0, 0) || (ok && self.bh90.gbx.last_err.is_some());
                if ok { self.bh90.gbx.reads.0 += 1; } else { self.bh90.gbx.reads.1 += 1; }
                let err = j["err"].as_str().map(str::to_string);
                // a line at the first read, at a failure after a good read, and when reads work again
                if ok && first { self.line(format!("  {NAME} connected list: {} validators, {} slots ({}) from {}", j["validators"], j["slots"], j["ahead"], j["lane"].as_str().unwrap_or(""))); }
                if !ok && self.bh90.gbx.last_err.is_none() { self.line(format!("  {NAME} connected list NOT read ({}): the old list stays and grows old", err.clone().unwrap_or_default())); }
                self.bh90.gbx.last_err = err;
            }
            self.rec(j);
        }
        if self.bh90.gbx.status_at.is_some_and(|t| t.elapsed() < STATUS_EVERY) { return; }
        if self.bh90.gbx.eff.0 == M3::Off && self.bh90.gbx.status_at.is_some() { return; }
        self.bh90.gbx.status_at = Some(Instant::now());
        let (j, l) = self.gbx_status();
        self.rec(j);
        self.line(l);
    }
    pub(super) fn gbx_status(&self) -> (serde_json::Value, String) {
        let (g, x) = (&self.sh.f47.gbx, &self.bh90.gbx);
        let now = unix_ms();
        let book = g.book.get();
        let age = book.as_ref().filter(|b| b.fetched_ms > 0).map(|b| (now - b.fetched_ms) / 1_000);
        let fresh = book.as_ref().is_some_and(|b| b.fresh(now, g.max_age_ms.load(Ordering::Relaxed) as i64));
        let lanes: Vec<serde_json::Value> = g.lanes().iter().map(|l| serde_json::json!({"lane": l.name, "region": l.gbx.region(), "key": l.gbx.pubkey().chars().take(8).collect::<String>(), "per_sec": l.gbx.limiter.per_sec(),
            "token_left_s": l.gbx.token_left_s(now), "may_call": l.gbx.may_call(), "calls": l.gbx.stats_json()})).collect();
        let (built, sent, seen) = (g.built.load(Ordering::Relaxed), g.sent.load(Ordering::Relaxed), g.seen.load(Ordering::Relaxed));
        let j = serde_json::json!({"ev": "gbx_status", "mode": x.eff.0.s(), "asked": x.k.mode.s(), "released": released(), "lanes": lanes,
            "list": {"age_s": age, "fresh": fresh, "validators": book.as_ref().map(|b| b.validators.len()), "slots": book.as_ref().map(|b| b.n_slots()), "reads_ok": x.reads.0, "reads_failed": x.reads.1, "last_err": x.last_err},
            "coin_slots": seen, "built": built, "sent": sent, "fee_asked": g.fee_sum.load(Ordering::Relaxed), "not_made": g.skips_json(),
            "keys": {K_FEE: x.k.fee, K_CAP: x.k.cap, K_TRIES: x.k.tries, K_AGE: x.k.age_s, K_REFRESH: x.k.refresh_s, K_CROSS: if x.k.cross { "on" } else { "off" }}, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors,
            "t": arbx::feeds::clock::now_ns()});
        let l = format!("GBX status: {}{} | {} lane(s) | list {} | connected coin-slots with a try {seen}, GBX tries built {built}, sent {sent} | not made: {}",
            x.eff.0.s().to_uppercase(), if x.refused_live { " (live REFUSED by this build)" } else { "" }, lanes.len(),
            match age { Some(a) => format!("{} validators, {a} s old{}", book.as_ref().map_or(0, |b| b.validators.len()), if fresh { "" } else { " (TOO OLD: no GBX try)" }), None => "none yet".into() },
            { let s = g.skips_json(); if s.as_object().is_some_and(|o| o.is_empty()) { "nothing".to_string() } else { s.to_string() } });
        (j, l)
    }
}

#[cfg(test)]
#[path = "dip105_gbx_tests.rs"]
mod dip105_gbx_tests;
