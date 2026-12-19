// ===================================================================================================================
// dip83 PATH0 (owner OK 19 Dec 2026, NARROW scope): an FpNM-style reactive send path for the twin test (rtwin) and the in-engine LWR3 arm.
// Design: ~/sniper-studies/sniper-path0-1219/FINDINGS.md; FpNM: ~/sniper-studies/sniper-fpnm-1215/out (STACK_rpc.txt, LANES_by_client.txt).
// EVERY PIECE IS A HOT KEY of the ledger control file (re-read with the arm's own keys). EVERY KEY ABSENT = dip82c byte for byte: no record,
// no line, no field, no client, no send change. A bad value: the old value stays + presend_live_ledger_mode {ok: false, key, err, dip83: true}
// + a "REFUSED" line. A change: one presend_live_ledger_mode {ok: true, dip83: {..new}, was: {dip83: {..old}}} + one line.
// The keys (prefix "rtwin_" for the twin test, "lwr3_" for LWR3):
//   <p>deadline_slack     0..8   the Lighthouse / snipe-guard slot deadline = the TRIGGER slot + this (0 = the trigger's own slot); absent =
//                                today (trigger slot + --buy-max-slot-delta). Needs the run's slot guard (no guard: no deadline, as today)
//   <p>ps_deadline_slack  0..8   the same for a PumpSwap trigger. NEITHER arm has a PumpSwap buy today (both are SOL-curve only): the key is
//                                accepted and shown, it changes nothing until such a buy exists
//   <p>slip_mode          "pct" | "none"   none = min tokens out 1 (the deadline is the only guard, as FpNM). absent = pct (today's min_out).
//                                LWR3: live only (a probe keeps min_out u64::MAX: it can never fill)
//   <p>lane_map           {"<clientId>": ["<[[send]] lane>" | "direct", ..], .., "other": [..]} | "fpnm"   the lanes of the PATH0 buy BY THE
//                                TRIGGER SLOT'S LEADER CLIENT, INSTEAD of the run's route (a client not named and no "other": the run's route).
//                                "fpnm" = AgaveBam / FireBAM -> nozomi; JitoLabs / Firedancer / HarmonicAgave / HarmonicFiredancer -> nozomi +
//                                direct. 1..16 clients, 0..8 lanes; a "-ps" lane is refused. Every [[send]] lane keeps its OWN tip (tipped
//                                lanes only); "direct" = the TIPLESS copy (same durable nonce) written over QUIC straight to the TPU of the
//                                current leader and the next distinct ones by THIS module's OWN client (send/tpu.rs Tpu: its own endpoint,
//                                connections, leader book reads; its own rate counter here) — never a [[send]] lane, never a live counter
//   <p>parallel_writes    true | false   true = the PATH0 buy is written by fastfire::fire_par (UDP first, every runtime lane next, in
//                                parallel with this thread's writes; the direct QUIC copy is spawned before all of them). absent = fire()
//   rtwin_cell_x          0..1000 (twin test only): the weight of cell X = A (today) vs B-path0 (A's recipe + every PATH0 key set above)
//                                next to rtwin_cells' L / F / P; absent 0 = no cell X (the draw is dip82c's)
//   rtwin_contest         true | false (twin test only): the rtwin_contest record per closed pair (also on whenever any other dip83 rtwin key
//                                was in the file): every twin's pos_after_trigger and the CONTEST = other wallets' OK trades on the mint
//                                between the trigger and its landing (buys / sells / wallets; failed rival txs are not on the engine's feed:
//                                "failed": null) — log only, no effect on sends
// ===================================================================================================================
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;

/// a module's key names
pub struct Names {
    pub tag: &'static str, pub dl: &'static str, pub ps_dl: &'static str, pub slip: &'static str, pub map: &'static str, pub par: &'static str,
    pub cell_x: Option<&'static str>, pub contest: Option<&'static str>,
}
pub const RT: Names = Names { tag: "rtwin", dl: "rtwin_deadline_slack", ps_dl: "rtwin_ps_deadline_slack", slip: "rtwin_slip_mode", map: "rtwin_lane_map",
    par: "rtwin_parallel_writes", cell_x: Some("rtwin_cell_x"), contest: Some("rtwin_contest") };
pub const LW: Names = Names { tag: "lwr3", dl: "lwr3_deadline_slack", ps_dl: "lwr3_ps_deadline_slack", slip: "lwr3_slip_mode", map: "lwr3_lane_map",
    par: "lwr3_parallel_writes", cell_x: None, contest: None };
impl Names {
    pub fn keys(&self) -> Vec<&'static str> {
        let mut v = vec![self.dl, self.ps_dl, self.slip, self.map, self.par];
        v.extend(self.cell_x); v.extend(self.contest);
        v
    }
}
pub const DIRECT: &str = "direct";
pub const SLACK_MAX: u64 = 8;
/// the direct lane's own cap (copies per rolling second)
pub const DIRECT_PER_SEC: usize = 10;

/// the FpNM lane table (LANES_by_client.txt: nozomi on BAM / FireBAM; nozomi + an untipped direct copy on Jito / Firedancer / Harmonic)
pub fn fpnm_map() -> BTreeMap<String, Vec<String>> {
    let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    BTreeMap::from([
        ("AgaveBam".to_string(), v(&["nozomi"])),
        ("FireBAM".to_string(), v(&["nozomi"])),
        ("JitoLabs".to_string(), v(&["nozomi", DIRECT])),
        ("Firedancer".to_string(), v(&["nozomi", DIRECT])),
        ("HarmonicAgave".to_string(), v(&["nozomi", DIRECT])),
        ("HarmonicFiredancer".to_string(), v(&["nozomi", DIRECT])),
    ])
}

/// the PATH0 keys' values (Default = every key absent = today)
#[derive(Clone, Debug, PartialEq, Default)]
pub struct P0 {
    pub dl: Option<u64>, pub ps_dl: Option<u64>, pub slip_none: bool, pub map: Option<BTreeMap<String, Vec<String>>>, pub map_name: Option<String>, pub par: bool,
    pub cell_x: u32, pub contest: bool,
}
impl P0 {
    /// a key that changes a send is set
    pub fn send_on(&self) -> bool { self.dl.is_some() || self.slip_none || self.map.is_some() || self.par }
    pub fn wants_direct(&self) -> bool { self.map.as_ref().is_some_and(|m| m.values().any(|v| v.iter().any(|l| l == DIRECT))) }
    pub fn state(&self, n: &Names) -> Vec<(&'static str, serde_json::Value)> {
        let mut v = vec![(n.dl, serde_json::json!(self.dl)), (n.ps_dl, serde_json::json!(self.ps_dl)), (n.slip, (if self.slip_none { "none" } else { "pct" }).into()),
            (n.map, match (&self.map_name, &self.map) { (Some(s), _) => s.clone().into(), (None, Some(m)) => serde_json::json!(m), _ => serde_json::Value::Null }),
            (n.par, self.par.into())];
        if let Some(k) = n.cell_x { v.push((k, self.cell_x.into())); }
        if let Some(k) = n.contest { v.push((k, self.contest.into())); }
        v
    }
    pub fn json(&self, n: &Names) -> serde_json::Value { serde_json::Value::Object(self.state(n).into_iter().map(|(k, v)| (k.to_string(), v)).collect()) }
    /// the lanes the map gives the trigger slot's leader client (None: no map, or the client not named and no "other": the run's route)
    pub fn lanes_for(&self, client: &str) -> Option<&Vec<String>> { self.map.as_ref().and_then(|m| m.get(client).or_else(|| m.get("other"))) }
}

fn lane_name(x: &serde_json::Value) -> Option<String> {
    x.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).map(String::from)
}
fn map_of(x: &serde_json::Value) -> Option<(BTreeMap<String, Vec<String>>, Option<String>)> {
    if x.as_str() == Some("fpnm") { return Some((fpnm_map(), Some("fpnm".into()))); }
    let o = x.as_object()?;
    if o.is_empty() || o.len() > 16 { return None; }
    let mut m = BTreeMap::new();
    for (c, v) in o {
        let c = c.trim();
        if c.is_empty() || c.len() > 32 { return None; }
        let a = v.as_array()?;
        if a.len() > 8 { return None; }
        let mut ls: Vec<String> = Vec::new();
        for l in a { let n = lane_name(l)?; if n.ends_with("-ps") { return None; } if !ls.contains(&n) { ls.push(n); } }
        m.insert(c.to_string(), ls);
    }
    Some((m, None))
}

/// one key's reading: absent / a value / refused (why)
#[derive(Debug, PartialEq)]
pub enum R<T> { Absent, Val(T), Bad(String) }
fn rd<T>(o: &serde_json::Map<String, serde_json::Value>, k: &str, want: &str, f: impl Fn(&serde_json::Value) -> Option<T>) -> R<T> {
    match o.get(k).filter(|x| !x.is_null()) { None => R::Absent, Some(x) => match f(x) { Some(v) => R::Val(v), None => R::Bad(format!("\"{k}\": {x} ({want})")) } }
}

/// the control half: the values, whether any key was ever in the file, the counts
pub struct P0Ctl { pub n: &'static Names, pub k: P0, pub used: bool, pub changes: u64, pub errors: u64 }
impl P0Ctl {
    pub fn new(n: &'static Names) -> P0Ctl { P0Ctl { n, k: P0::default(), used: false, changes: 0, errors: 0 } }
    /// the control file's bytes (the arm's own read of the file; "{}" when missing): the PATH0 keys. Nothing is returned while none of them is
    /// or was in the file. (record, line) pairs
    pub fn apply_bytes(&mut self, b: &[u8], path: &str) -> Vec<(serde_json::Value, String)> {
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(b) else { return Vec::new() };
        let Some(o) = v.as_object() else { return Vec::new() };
        let n = self.n;
        let any = n.keys().iter().any(|k| o.get(*k).is_some_and(|x| !x.is_null()));
        if !any && !self.used { return Vec::new(); }
        self.used = true;
        let now = arbx::feeds::clock::now_ns();
        let mut out = Vec::new();
        let old = self.k.clone();
        let mut nk = P0::default();
        let bad = |k: &str, e: String, out: &mut Vec<(serde_json::Value, String)>| {
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": path, "dip83": true, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip83: \"{k}\" REFUSED ({e}): the old value stays")));
        };
        let int = |x: &serde_json::Value| x.as_u64().filter(|v| *v <= SLACK_MAX);
        match rd(o, n.dl, "slots after the trigger slot, an integer 0..8", int) { R::Absent => {} R::Val(x) => nk.dl = Some(x), R::Bad(e) => { nk.dl = old.dl; bad(n.dl, e, &mut out); } }
        match rd(o, n.ps_dl, "slots after the trigger slot, an integer 0..8", int) { R::Absent => {} R::Val(x) => nk.ps_dl = Some(x), R::Bad(e) => { nk.ps_dl = old.ps_dl; bad(n.ps_dl, e, &mut out); } }
        match rd(o, n.slip, "\"pct\" | \"none\"", |x| match x.as_str() { Some("pct") => Some(false), Some("none") => Some(true), _ => None }) {
            R::Absent => {} R::Val(x) => nk.slip_none = x, R::Bad(e) => { nk.slip_none = old.slip_none; bad(n.slip, e, &mut out); }
        }
        match rd(o, n.map, "\"fpnm\" | {\"<clientId>\": [\"<lane>\" | \"direct\", ..]}: 1..16 clients, 0..8 lanes each, never a \"-ps\" lane", map_of) {
            R::Absent => {} R::Val((m, s)) => { nk.map = Some(m); nk.map_name = s; } R::Bad(e) => { nk.map = old.map.clone(); nk.map_name = old.map_name.clone(); bad(n.map, e, &mut out); }
        }
        match rd(o, n.par, "true | false", |x| x.as_bool()) { R::Absent => {} R::Val(x) => nk.par = x, R::Bad(e) => { nk.par = old.par; bad(n.par, e, &mut out); } }
        if let Some(k) = n.cell_x {
            match rd(o, k, "a weight, an integer 0..1000", |x| x.as_u64().filter(|v| *v <= 1000).map(|v| v as u32)) { R::Absent => {} R::Val(x) => nk.cell_x = x, R::Bad(e) => { nk.cell_x = old.cell_x; bad(k, e, &mut out); } }
        }
        if let Some(k) = n.contest {
            match rd(o, k, "true | false", |x| x.as_bool()) { R::Absent => {} R::Val(x) => nk.contest = x, R::Bad(e) => { nk.contest = old.contest; bad(k, e, &mut out); } }
        }
        self.errors += out.len() as u64;
        let (was, now_s) = (old.state(n), nk.state(n));
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.changes += 1;
            let obj = |s: &[(&'static str, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.to_string(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            out.push((serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip83": obj(&now_s), "was": {"dip83": obj(&was)}, "path": path, "t": now}),
                format!("  PRESEND LIVE LEDGER MODES dip83 ({} PATH0): {what} ({path})", n.tag)));
        }
        self.k = nk;
        if self.k.wants_direct() { direct_want(); }
        out
    }
    /// run_end's part (None while no PATH0 key was ever in the file)
    pub fn run_json(&self) -> Option<serde_json::Value> {
        self.used.then(|| serde_json::json!({"keys": self.k.json(self.n), "changes": self.changes, "errors": self.errors, "direct": direct_state()}))
    }
}

/// the slot argument a prepare gets so its deadline (prepare: slot + the run's N) = trigger slot + `slack`. None (key absent) or no slot
/// guard: the trigger slot (today)
pub fn prep_slot(trig: u64, slack: Option<u64>, run_n: Option<u64>) -> u64 {
    match (slack, run_n) { (Some(d), Some(n)) => (trig + d).saturating_sub(n), _ => trig }
}
/// min_out under the slip mode: none = 1, else the caller's
pub fn min_out_of(slip_none: bool, pct: u64) -> u64 { if slip_none { 1 } else { pct } }

/// the map's lanes for a client resolved on the run's built [[send]] lanes: (the [[send]] paths, direct asked, left out with why). None: the
/// map does not name the client (the run's route)
pub fn resolve(k: &P0, client: &str, lookup: &dyn Fn(&str) -> Option<Arc<send::Path>>) -> Option<(Vec<Arc<send::Path>>, bool, Vec<(String, &'static str)>)> {
    let ls = k.lanes_for(client)?;
    let (mut v, mut d, mut skip) = (Vec::new(), false, Vec::new());
    for l in ls {
        if l == DIRECT { d = true; continue; }
        match lookup(l) {
            Some(p) if p.kind.min_tip() > p.tip_lamports_cfg() => skip.push((l.clone(), "tip_below_min")),
            Some(p) => v.push(p),
            None => skip.push((l.clone(), "not_built")),
        }
    }
    Some((v, d, skip))
}

// ---- the direct lane's OWN client -----------------------------------------------------------------------------------------------------
static DCLIENT: std::sync::OnceLock<Arc<send::tpu::Tpu>> = std::sync::OnceLock::new();
static DASKED: AtomicBool = AtomicBool::new(false);
static DERR: Mutex<Option<String>> = Mutex::new(None);
static DRATE: Mutex<Option<std::collections::VecDeque<Instant>>> = Mutex::new(None);
static DSENT: AtomicU64 = AtomicU64::new(0);
static DOK: AtomicU64 = AtomicU64::new(0);
static DFAIL: AtomicU64 = AtomicU64::new(0);
static DSKIP: AtomicU64 = AtomicU64::new(0);

/// make the client once (a task: getClusterNodes / getSlotLeaders on the run's primary RPC; the leaders' QUIC connections kept warm)
pub fn direct_want() {
    if tokio::runtime::Handle::try_current().is_err() { return; }
    if DASKED.swap(true, Ordering::SeqCst) { return; }
    tokio::spawn(async move {
        let Some(url) = PRIMARY_URL.get().cloned() else { *DERR.lock().unwrap() = Some("no primary RPC url".into()); return };
        match send::tpu::Tpu::new(url, None).await {
            Ok(t) => {
                eprintln!("  PATH0 DIRECT: own TPU QUIC client ready (current + next leaders, untipped, unstaked; never a [[send]] lane)");
                let _ = DCLIENT.set(t.clone());
                tokio::spawn(t.keep_warm(Arc::new(AtomicBool::new(false))));
            }
            Err(e) => { eprintln!("  PATH0 DIRECT: own TPU client FAILED ({e:#}): the direct copy is skipped"); *DERR.lock().unwrap() = Some(format!("{e:#}")); }
        }
    });
}
pub fn direct_state() -> serde_json::Value {
    serde_json::json!({"asked": DASKED.load(Ordering::Relaxed), "ready": DCLIENT.get().is_some(), "err": DERR.lock().unwrap().clone(), "sent": DSENT.load(Ordering::Relaxed),
        "ok": DOK.load(Ordering::Relaxed), "failed": DFAIL.load(Ordering::Relaxed), "skipped": DSKIP.load(Ordering::Relaxed)})
}
/// the direct lane's own rate rule (pure): `times` = its copies' send instants; room for one more now?
pub fn rate_room(times: &mut std::collections::VecDeque<Instant>, now: Instant, per_sec: usize) -> bool {
    while times.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1)) { times.pop_front(); }
    if times.len() >= per_sec { return false; }
    times.push_back(now);
    true
}
/// write the tipless copy to the leaders (spawned: never waits). The write record's status
pub fn send_direct(raw: Vec<u8>, sig58: String, tag: &'static str, id: u64) -> &'static str {
    let Some(t) = DCLIENT.get().cloned() else { DSKIP.fetch_add(1, Ordering::Relaxed); return "direct_not_ready" };
    if !rate_room(DRATE.lock().unwrap().get_or_insert_with(Default::default), Instant::now(), DIRECT_PER_SEC) { DSKIP.fetch_add(1, Ordering::Relaxed); return "over_rate"; }
    DSENT.fetch_add(1, Ordering::Relaxed);
    tokio::spawn(async move {
        let t0 = Instant::now();
        let r = t.send(&raw).await;
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        let (ok, reply) = match &r { Ok(v) => { DOK.fetch_add(1, Ordering::Relaxed); (true, v.join(",")) } Err(e) => { DFAIL.fetch_add(1, Ordering::Relaxed); (false, format!("{e:#}").chars().take(160).collect()) } };
        lat::log_json(serde_json::json!({"ev": "p0_direct_ack", "t_ns": arbx::feeds::clock::now_ns(), "arm": tag, "id": id, "sig": sig58, "ack_ms": ms, "ok": ok, "reply": reply}));
    });
    "spawned"
}

// ---- the trades between a trigger and a landing (log only) ------------------------------------------------------------------------
/// one tape row: (slot, block index, buy, own wallet, user)
pub type Row = (u64, u64, bool, bool, Pk);
/// CONTEST: other wallets' OK txs on the mint strictly after the trigger (slot, index) and before the landing (slot, index; a landing without
/// its index: every trade before its slot, "partial"). Failed rival txs are not on the engine's feed ("failed": null). contested = >= 3
pub fn contest(tape: &[Row], trig: (u64, u64), land: (u64, Option<u64>)) -> serde_json::Value {
    let (mut b, mut s) = (0u64, 0u64);
    let mut w: std::collections::HashSet<Pk> = Default::default();
    for &(sl, ix, buy, own, u) in tape {
        if own || (sl, ix) <= trig { continue; }
        let before = match land.1 { Some(li) => (sl, ix) < (land.0, li), None => sl < land.0 };
        if before { if buy { b += 1 } else { s += 1 } w.insert(u); }
    }
    serde_json::json!({"ok_buys": b, "ok_sells": s, "failed": null, "wallets": w.len(), "rival_txs": b + s, "contested": b + s >= 3, "partial": land.1.is_none()})
}

// ---- LWR3: its buy on the PATH0 keys ------------------------------------------------------------------------------------------------
/// dip83: an LWR3 buy (probe / live) with any PATH0 send key set. NEW; fire_exec is unchanged. It applies only on fire_exec's own base nonce
/// path (no send profile for the arm in force, a READY nonce account, the prepare succeeds); otherwise it hands the request to fire_exec as is
/// (today's) and the fire record says "dip83": {"applied": false, "why": ..}. Applied: the prepare on the map's lanes (or the route) at
/// prep_slot (the deadline slack), min_out as the caller computed it (slip none: 1), the direct copy spawned first, fire_par or fire, then
/// the same records / poll / position as fire_exec's nonce path (+ "dip83" on the fire record)
pub(super) fn fire_exec_p0(e: &FireEnv, q: FireReq, open: &mut HashMap<Pk, LivePos>, pend: &mut Vec<Pend>, k: &P0) -> std::result::Result<Option<lr1pair::TwinOut>, ()> {
    let fallback = |why: &'static str| { NOT_APPLIED.lock().unwrap().insert(q.lr1.map_or(0, |l| l.id), why); };
    if q.twin.is_some() || q.lr1.is_none() { fallback("not_lwr3"); return fire_exec(e, q, open, pend); }
    if !(sendctl::SNAP_VER.load(Ordering::Acquire) == 0 || sendctl::snapshot().all_base()) { fallback("send_profile"); return fire_exec(e, q, open, pend); }
    let Some(np) = e.npool else { fallback("no_nonce_pool"); return fire_exec(e, q, open, pend) };
    let lookup = |n: &str| ALL_PATHS.get().and_then(|p| p.index(n).map(|i| p.list[i].clone()));
    let res = resolve(k, &q.meta.client, &lookup);
    let (fan, direct, skipped) = match res { Some((v, d, s)) => (v, d, s), None => (q.fan.clone(), false, Vec::new()) };
    if fan.is_empty() { fallback("no_map_lane"); return fire_exec(e, q, open, pend); }
    let Some(l) = np.take() else { fallback("no_nonce"); return fire_exec(e, q, open, pend) };
    let (f, log, user) = (e.f, e.log, e.user);
    let lr1 = q.lr1.unwrap();
    let probe = lr1.probe;
    let a = q.a;
    let run_n = SLOT_GUARD.get().map(|g| g.1);
    let slot_p = prep_slot(a.slot, k.dl, run_n);
    let t0 = arbx::feeds::clock::now_ns();
    let cr = [a.t_rx, a.t_decoded, t0, t0, t0, t0];
    let (mut prep, dtx) = {
        let _cu = cu_scope(lr1.cu);
        let p = match f.prepare_nonce_route(&q.launch, slot_p, q.min_out, cr, Some(q.spend), (l.key, l.value), fan.clone(), q.meta.clone(), q.keys) {
            Ok(p) => p,
            Err(err) => { np.give_back(&l); eprintln!("  LWR3 PATH0 prepare {} failed ({err:#}): today's path", b58(&q.mint)); fallback("prepare_failed"); return fire_exec(e, q, open, pend); }
        };
        let d = if direct { Some(f.p0_tipless(&q.launch, (l.key, l.value), q.spend, q.min_out, p.deadline)) } else { None };
        (p, d)
    };
    let FireReq { a, idx, mint, launch, sig, min_out, spend: spend_p, lat: [t_loop, t_d0, t_d1], score, vsol, vtok, dev, reg, line, .. } = q;
    let t_p1 = arbx::feeds::clock::now_ns();
    // the writes: the direct copy first (spawned), then the [[send]] lanes
    let mut dvar: Option<Var> = None;
    let mut dw: Option<(u64, u64, &'static str)> = None;
    let mut derr: Option<String> = None;
    match dtx {
        Some(Ok((raw, s))) => {
            let t = arbx::fast::mono_ns();
            let sig58 = bs58::encode(&s).into_string();
            let st = send_direct(raw, sig58.clone(), "lwr3", lr1.id);
            dw = Some((t, arbx::fast::mono_ns(), st));
            if st == "spawned" { dvar = Some(Var { sig: sig58, sig_b: s, tip: 0, tip_acct: None, paths: vec![DIRECT.to_string()] }); }
        }
        Some(Err(er)) => derr = Some(er),
        None => {}
    }
    let mut rec = if k.par { f.fire_par(&mut prep) } else { f.fire(&mut prep) };
    if let Some((t, t1, st)) = dw { rec.w.insert(0, (DIRECT.to_string(), "quic", t, t1, st)); }
    // ---- everything below runs after the writes (fire_exec's nonce path) ----
    e.held.flush(log);
    np.fired(&l, prep.deadline);
    let pos = Pos::new(mint, spend_p, 5_000 + prep.meta.tips + arg_u64("--cu-limit", 120_000) * lr1.cu.unwrap_or_else(|| arg_u64("--cu-price-micro", 3_000_000)) / 1_000_000, &prep.meta.sig);
    let t_fire = arbx::feeds::clock::now_ns();
    let mut vars: Vec<Var> = prep.variants().into_iter().map(|(sig, sig_b, tip, tip_acct, paths)| Var { sig, sig_b, tip, tip_acct, paths }).collect();
    if let Some(v) = dvar { vars.push(v); }
    let win = e.wclock.then(|| speed16::window_json(a.slot, e.first_seen.get(&u64::from_be_bytes(a.tx.sig[..8].try_into().unwrap())).map(|x| x.0), a.t_rx, Some(t0),
        speed16::first_write_rt(&rec.w), e.feed_names));
    let tag = if speed16::route_on() { prep.id } else { 0 };
    let lw = lwr3ctl::is_lw(lr1.id);
    pend.push(Pend { kind: if probe { if lw { "lwr3_probe" } else { "lr1_probe" } } else { "fire" }, mint: b58(&mint), buy_sig: prep.meta.sig.clone(), dump_sig_b: a.tx.sig, buy_sig_b: prep.sig, t_dump_rx: a.t_rx, t_fire,
                     due: Instant::now() + Duration::from_secs(3), more: vars.iter().skip(1).map(|v| v.sig_b).collect(), via: "", win: win.clone(), tag });
    let mut fj = serde_json::json!({"ev": if probe { if lw { "lwr3_probe_fire" } else { "lr1_probe_fire" } } else { "fire" }, "mint": b58(&mint), "dump_sig": sig, "buy_sig": prep.meta.sig, "slot": a.slot, "t_dump_rx": a.t_rx, "t_fire": t_fire,
        "decision_us": (t_fire as i64 - a.t_rx as i64) as f64 / 1e3, "lat_us": {"queue": (t_loop as i64 - a.t_rx as i64) as f64 / 1e3, "book": (t_d0 as i64 - t_loop as i64) as f64 / 1e3,
            "score": (t_d1 as i64 - t_d0 as i64) as f64 / 1e3, "checks_logs": (t0 as i64 - t_d1 as i64) as f64 / 1e3, "prepare": (t_p1 as i64 - t0 as i64) as f64 / 1e3,
            "fire": (t_fire as i64 - t_p1 as i64) as f64 / 1e3}, "route": prep.meta.route, "leader": prep.meta.leader, "client": prep.meta.client,
        "tips": prep.meta.tips, "min_out": min_out, "spend": spend_p, "dev": dev, "deadline": prep.deadline,
        "writes": rec.w.iter().map(|(n, k, a0, a1, st)| serde_json::json!({"path": n, "kind": k, "t0": a0, "t1": a1, "st": st})).collect::<Vec<_>>()});
    if let Some(n) = &prep.nonce {
        fj["nonce"] = serde_json::json!({"acct": b58(&n.acct), "value": b58(&n.value), "variants": vars.iter().map(var_json).collect::<Vec<_>>(),
            "per_path": prep.fan.iter().enumerate().map(|(i, pth)| { let v = &n.vars[n.vi[i]];
                serde_json::json!({"path": pth.name, "sig": if v.signed { Some(v.sig58.clone()) } else { None }, "tip": v.tip.map_or(0, |t| t.1)}) }).collect::<Vec<_>>()});
    }
    if reg { fj["kind"] = "reg".into(); }
    if let Some(l) = Some(lr1).filter(|_| !lw) { fj["kind"] = (if l.probe { "lr1probe" } else { "lr1" }).into(); fj["lr1_id"] = l.id.into(); fj["exit_slots"] = l.hold.into(); fj["cu_price"] = l.cu.into(); }
    if let Some(l) = Some(lr1).filter(|_| lw) { fj["kind"] = (if l.probe { "lwr3probe" } else { "lwr3" }).into(); fj["lwr3_id"] = l.id.into(); fj["exit_slots"] = l.hold.into(); fj["cu_price"] = l.cu.into(); }
    if lr1ctl::note_has(lr1.id) {
        let (cl, cp) = (arg_u64("--cu-limit", 120_000), lr1.cu.unwrap_or_else(|| arg_u64("--cu-price-micro", 3_000_000)));
        let copies: Vec<serde_json::Value> = vars.iter().map(|v| serde_json::json!({"sig": v.sig, "lanes": v.paths, "tip": v.tip, "tip_acct": v.tip_acct.map(|a| b58(&a))})).collect();
        lr1ctl::note_send(lr1.id, lr1ctl::send_desc(arbx::sendprof::BASE, None, cl, cp, copies), None);
    }
    fj["dip83"] = serde_json::json!({"applied": true, "keys": k.json(&LW), "prep_slot": slot_p, "trigger_slot": a.slot, "lanes": prep.fan.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        "map_client": prep.meta.client, "direct": dw.map(|x| x.2), "direct_err": derr, "skipped_lanes": skipped.iter().map(|(l, w)| serde_json::json!([l, w])).collect::<Vec<_>>(),
        "parallel": k.par});
    if let Some(w) = win { fj["win"] = w; }
    if tag != 0 { fj["tag"] = serde_json::json!(tag); }
    log.w(fj);
    let nnote = prep.nonce.as_ref().map(|n| format!(" | nonce {} x{} variants", &b58(&n.acct)[..8], vars.len())).unwrap_or_default();
    match line {
        FireLine::Lwr3 { score, sol, age, probe } => eprintln!("  DIP LWR3 {} {} score {:.4} trigger {:.2} SOL age {} slots | {:.3} SOL{} | PATH0 lanes {}{} deadline {:?} leader {} ({}) | buy {}{nnote}", if probe { "PROBE" } else { "FIRE" },
            b58(&mint), score, sol, age, spend_p as f64 / 1e9, if probe { " min_out MAX (can never fill)" } else { " [lwr3]" }, prep.fan.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("+"),
            if dw.is_some() { "+direct" } else { "" }, prep.deadline, &prep.meta.leader[..8.min(prep.meta.leader.len())], prep.meta.client, prep.meta.sig),
        _ => eprintln!("  DIP PATH0 FIRE {} | {:.3} SOL | buy {}{nnote}", b58(&mint), spend_p as f64 / 1e9, prep.meta.sig),
    }
    {
        let (rpc2, mtx2, slot) = (e.rpc.clone(), e.mtx.clone(), a.slot);
        let all: Vec<(String, [u8; 64])> = vars.iter().map(|v| (v.sig.clone(), v.sig_b)).collect();
        let ata = pda::ata(&user, &mint, &pda::TOKEN_2022);
        tokio::spawn(async move {
            let to = Duration::from_millis(arg_u64("--land-timeout-ms", 8_000));
            let l = poll_land_any(&rpc2, all, slot, to, Watch::BuyAta(ata)).await;
            let _ = mtx2.send(Msg::Land(mint, l));
        });
    }
    open.insert(mint, LivePos { mint, launch, dump_sig: sig.to_string(), dump_slot: a.slot, dump_idx: idx, t_dump_rx: a.t_rx, dump_vsol: vsol, dump_vtok: vtok,
        score, t_fire_ns: t_fire, buy_sig: prep.meta.sig.clone(), buy_sig_b: prep.sig, route: prep.meta.route.clone(), leader: prep.meta.leader.clone(),
        client: prep.meta.client.clone(), tips: prep.meta.tips, spend: spend_p, min_out, send_slot: a.slot, land: None, tokens: 0, sol_in: 0, buy_ok: None,
        exit: None, sell_land: None, pos: Some(pos), fired_at: Instant::now(), vars, reg, lr1: Some(lr1) });
    if prep.nonce.is_some() && f.verify_on() { tokio::spawn(async move { f.trace_prep(&prep) }); }
    Ok(None)
}
/// LWR3 ids whose PATH0 buy went today's way (why): read once by lwr3ctl for its decision record
pub static NOT_APPLIED: std::sync::LazyLock<Mutex<HashMap<u64, &'static str>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
pub fn take_not_applied(id: u64) -> Option<&'static str> { NOT_APPLIED.lock().unwrap().remove(&id) }
