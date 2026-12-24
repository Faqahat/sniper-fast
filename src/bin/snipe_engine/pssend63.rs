// =====================================================================================================================
// dip63 PART 2: SEND PROFILES ON THE PRE-SEND SENDER (owner OK 5 Dec 2026; DESIGN.md 6.3 / 6.4 / 6.5, INTERFACES.md 4).
// Nothing here runs while every arm is on "base" (the default: no send key in the control file): the sender's scan does one
// version load per pass and every window takes its dip62s path, byte for byte (the golden tests).
//
// THE SENDER (pslive.rs sender(), this file's Snd63):
//   * RESOLVE ONCE: the first time the sender's scan sees a window it resolves the window's profile / A/B cell from the snapshot in
//     force (sendctl::resolve(snap, arm_k(window), window id LE bytes)) and keeps it (SpWin) until the window leaves; a later
//     profile file / key change never touches an armed window. When the snapshot moves off all-base, the windows already armed are
//     pinned on base. arm_k: wf1 -> Wf1 (base only: sendctl refuses a profile), bt1 / bt2 -> Bt, mh1 -> Mh1, the PD7 family by its
//     variant (predl7 / pd7v6 / pd7v4 -> Pd7, split -> Split, devx -> Devx, hm1 -> Hm1), re-arm -> Rearm, an arm-time probe window ->
//     none (base), every other window (T2, wide / qf2) -> T2. A new pre-send arm adds its case to arm_k (PF1: ArmK::Pf1).
//   * A PROFILE WINDOW (profile Some): its own pace (pl::Pace with `intents` per slot, `front` extra intents in its first slot); each
//     due intent passes every gate of the window's kind (the sender's code before the lane pick, unchanged), then `copies` copies,
//     each signed separately: CU price = the ladder level (intent x copies + copy) % levels of the intent's index in its slot + the
//     window's running copy index in micro-lamports (part 4: Profile::signed_price; every copy a distinct tx), lane =
//     the profile's weighted cycle at the window's running copy count (seed = the window id), CU limit / deadline_slots /
//     loaded_data_limit from the profile, the lane's tip (or the profile's per-lane tip; never below the kind's minimum: sendprof).
//     The deadline = slot + deadline_slots, capped by the window's last slot (MH1: its armed slot; BT: its own slot deadline).
//   * RATE (per copy, never queued late): the profile's own max_per_sec bucket, the arm's own tries/s token (MH1 / BT), then from
//     the planned lane on in the profile's lane order: room ABOVE the reserve (half the burst of the lane bucket and of the global
//     bucket, half the lane's [[send]] budget: ps55_mh1::rate_ok's rule, left for the base windows) and the three layers (take_rate).
//     No lane with room = a counted `rate_skip` (the copy is not sent). A global refusal ends the walk.
//   * LEAN windows (shape "lean"): at the first sight a SETUP tx (presend_lean::setup_ixs + CU SETUP_CU at the profile's top price +
//     the setup lane's tip + the Lighthouse slot deadline send slot + SETUP_DL) through the profile's setup lane; until the main loop
//     says it landed, the window's tries are v3 (the ATA create inside) WITH the marker set after the buy (a fill of a v3 try marks
//     the account too, so a later lean copy fails at its marker check even if the fill was never seen); after it, lean tries.
// dip68 PF2 (profile keys; absent = the above, byte for byte): "reserve" (the share the reserve rule leaves: reserve_ok_at), "lean_only"
//   (a lean window sends NOTHING until its setup landed: no v3 + marker try; the setup at the first sight on 2 lanes, Profile::setup_lanes,
//   at the top price; a failed / unseen setup leaves the window silent), the ladder "order" (sendprof::level_ix). A PF1 window's copies not
//   sent for rate go to its own per-window counts too (ps63_pf1::Sh1::rate_skip: pf1_window_end's "rate_skip").
// THE MAIN LOOP (impl PsLive below): the setup's landing (the executed feed, or an RPC status poll: Cmd::Setup63), the flip to lean
// (feed: at once; RPC: once the executed feed has passed the setup's slot, so a fill before it has been seen), the setup / close
// fees into the arm's failed-fee budgets, the lean account kept open (in `atas`: other arms see blocked_ata_open) and closed by
// the dip19 close path only after every copy's deadline (quiet + 2), the records' fields, tx_behind on every fill, the counters.
// =====================================================================================================================
use super::*;
use super::super::sendctl::{self as sct, ArmK, SendState};
use arbx::presend_lean as plean;
use arbx::sendprof::{self as spf, Profile, Shape};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicU8;

/// the setup tx's CU limit (two idempotent ATA creates + the guard): presend_lean's (part 5 moved the setup's composition there)
pub const SETUP_CU: u32 = plean::SETUP_CU;
/// the setup tx's slot deadline: valid through its send slot + SETUP_DL (a late setup can never re-open a closed account)
pub const SETUP_DL: u64 = 8;
/// a transaction's base fee (one signature)
pub const BASE_FEE: u64 = 5_000;

/// a lean window's state (sender reads, main loop writes): WAIT = setup not landed (v3 tries + the marker), ON = landed (lean
/// tries), OFF = failed / never seen (v3 to the window's end, no marker)
pub const LEAN_WAIT: u8 = 0;
pub const LEAN_ON: u8 = 1;
pub const LEAN_OFF: u8 = 2;
#[derive(Debug, Default)]
pub struct LeanCell { pub st: AtomicU8 }

// ---------------------------------------------------------------------------------------------------------------- counters

/// per arm x profile / cell: [tries, rate_skip, landed, fills, setups]
pub const C_TRIES: usize = 0;
pub const C_SKIP: usize = 1;
pub const C_LANDED: usize = 2;
pub const C_FILLS: usize = 3;
pub const C_SETUP: usize = 4;
pub const C_NAMES: [&str; 5] = ["tries", "rate_skip", "landed", "fills", "setups"];
#[derive(Debug, Default)]
pub struct Cnt63 { m: Mutex<BTreeMap<String, [u64; 5]>> }
impl Cnt63 {
    pub fn add(&self, key: &str, i: usize, n: u64) {
        let mut g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        match g.get_mut(key) { Some(v) => v[i] += n, None => { let mut v = [0u64; 5]; v[i] = n; g.insert(key.to_string(), v); } }
    }
    #[allow(dead_code)]
    pub fn get(&self, key: &str, i: usize) -> u64 { self.m.lock().unwrap_or_else(|e| e.into_inner()).get(key).map_or(0, |v| v[i]) }
    pub fn is_empty(&self) -> bool { self.m.lock().unwrap_or_else(|e| e.into_inner()).is_empty() }
    pub fn json(&self) -> serde_json::Value {
        let g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        serde_json::Value::Object(g.iter().map(|(k, v)| (k.clone(), serde_json::Value::Object(C_NAMES.iter().zip(v).map(|(n, x)| (n.to_string(), (*x).into())).collect()))).collect())
    }
    /// "t2/lean12 12/0/3/1" per key (tries / rate_skip / landed / fills, + setups when any)
    pub fn line(&self) -> String {
        let g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        g.iter().map(|(k, v)| format!("{k} {}/{}/{}/{}{}", v[0], v[1], v[2], v[3], if v[4] > 0 { format!(" setups {}", v[4]) } else { String::new() })).collect::<Vec<_>>().join(", ")
    }
}
/// the counter key: "<arm>/<profile or base>[#cell]"
pub fn cnt_key(arm: ArmK, sp: &str, cell: Option<usize>) -> String { format!("{}/{}{}", arm.name(), sp, cell.map(|c| format!("#{c}")).unwrap_or_default()) }
/// the run's counters (every pre-send profile try and every reactive profile fire; sendctl's status part and run_end show them)
pub static CNT: std::sync::LazyLock<Arc<Cnt63>> = std::sync::LazyLock::new(|| Arc::new(Cnt63::default()));

/// a reactive profile buy's fields by mint until its landing record (dipmode: buy_land / buy_failed); bounded
static REACT: std::sync::LazyLock<Mutex<FxHashMap<Pk, (String, serde_json::Value)>>> = std::sync::LazyLock::new(Default::default);
pub fn react_note(mint: Pk, key: String, j: serde_json::Value) {
    let mut g = REACT.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() > 2_000 { g.clear(); }
    g.insert(mint, (key, j));
}
/// a reactive buy landed (ok = filled) / failed: a profile buy's fields onto its record, its counts (every other buy: nothing)
pub fn react_land(mint: &Pk, ok: bool, rec: &mut serde_json::Value) {
    let x = { let mut g = REACT.lock().unwrap_or_else(|e| e.into_inner()); if g.is_empty() { return; } g.remove(mint) };
    let Some((key, j)) = x else { return };
    if let serde_json::Value::Object(m) = j { for (k, v) in m { rec[k] = v; } }
    CNT.add(&key, C_LANDED, 1);
    if ok { CNT.add(&key, C_FILLS, 1); }
}

// ---------------------------------------------------------------------------------------------------------------- shared

/// the sender <-> main loop part of Shared
pub struct Sh63 {
    /// tests: a snapshot of their own (None: the run's published one, sendctl::snapshot)
    pub over: Mutex<Option<Arc<SendState>>>,
    /// a lean window's state by window id (the sender registers it at the window's first sight)
    pub lean: Mutex<FxHashMap<u64, Arc<LeanCell>>>,
    pub cnt: Arc<Cnt63>,
}
/// a fresh one (tests: their own counters)
impl Default for Sh63 { fn default() -> Sh63 { Sh63::test() } }
impl Sh63 {
    pub fn run() -> Sh63 { Sh63 { over: Mutex::new(None), lean: Mutex::new(FxHashMap::default()), cnt: CNT.clone() } }
    pub fn test() -> Sh63 { Sh63 { over: Mutex::new(None), lean: Mutex::new(FxHashMap::default()), cnt: Arc::new(Cnt63::default()) } }
}

/// what a profile window's try (or its setup, or a base A/B cell's try) carries to the main loop (Att.sp) and into its records
#[derive(Clone, Debug)]
pub struct SpTry {
    pub arm: ArmK, pub sp: Arc<str>, pub cell: Option<usize>, pub file: u64,
    pub intent: u32, pub copy: u32, pub shape: Shape, pub cu_limit: u32, pub cu_price: u64, pub tip: u64, pub tip_acct: Option<Pk>, pub lane: String,
    /// a base cell of an A/B: only sp ("base") / sp_cell go into the records
    pub base: bool,
    /// the lean window's setup tx (not a try)
    pub setup: bool,
    /// a v3 try of a lean window before its setup landed: the marker set after its buy
    pub marker: bool,
    /// a lean try's instruction indices (presend_lean::classify)
    pub lean: Option<plean::LeanRoles>,
}
impl SpTry {
    pub fn key(&self) -> String { cnt_key(self.arm, &self.sp, self.cell) }
    /// INTERFACES 4's fields (a base cell: sp + sp_cell only)
    pub fn put(&self, j: &mut serde_json::Value) {
        j["sp"] = (*self.sp).into();
        j["sp_cell"] = self.cell.map_or(serde_json::Value::Null, |c| c.into());
        if self.base { return; }
        j["sp_file"] = format!("{:016x}", self.file).into();
        j["intent"] = self.intent.into(); j["copy"] = self.copy.into(); j["shape"] = self.shape.s().into(); j["cu_limit"] = self.cu_limit.into();
        j["cu_price"] = self.cu_price.into(); j["tip"] = self.tip.into(); j["tip_acct"] = self.tip_acct.map_or(serde_json::Value::Null, |a| b58(&a).into()); j["lane"] = self.lane.clone().into();
        if self.marker { j["marker"] = true.into(); }
        if self.setup { j["setup"] = true.into(); }
    }
    pub fn json(&self) -> serde_json::Value { let mut j = serde_json::json!({}); self.put(&mut j); j }
}

/// THE ARM of a window (None: an arm-time probe window: always base). A new pre-send arm kind adds its case here
pub(super) fn arm_k(w: &SWin) -> Option<ArmK> {
    if w.p46.is_some() { return None; }
    if w.wf1.is_some() { return Some(ArmK::Wf1); }
    if w.bt.is_some() { return Some(ArmK::Bt); }
    if w.mh1.is_some() { return Some(ArmK::Mh1); }
    if let Some(x) = &w.pd7 { return Some(pd7_arm(x.var)); }
    // dip69: an SCH window (T2's path; "send_sch" picks its profile; one relaxed load while SCH has no live window)
    if super::ps69_sch::is_win(w.id) { return Some(ArmK::Sch); }
    // dip71: an LC window (T2's path; "send_lc" picks its profile; one relaxed load while the run has had no live LC window)
    if super::ps71_lc::is_win(w.id) { return Some(ArmK::Lc); }
    Some(if w.rearm { ArmK::Rearm } else { ArmK::T2 })
}
/// the PD7 family's variants (arbx::predl7::KINDS: predl7 pd7v6 pd7v4 split devx hm1)
pub fn pd7_arm(var: u8) -> ArmK { match var { 3 => ArmK::Split, 4 => ArmK::Devx, 5 => ArmK::Hm1, _ => ArmK::Pd7 } }

// ---------------------------------------------------------------------------------------------------------------- the sender

/// a window as the sender resolved it at its first sight
pub struct SpWin {
    pub arm: ArmK, pub prof: Option<Arc<Profile>>, pub cell: Option<usize>, pub file: u64, pub name: Arc<str>,
    /// the profile's pace (intents per slot; front in the first slot)
    pub pace: Option<pl::Pace>,
    /// the slot of the last intent, the next intent's index in it, the window's first armed slot, copies planned so far
    pub slot: u64, pub j: u32, pub first: Option<u64>, pub m: u64,
    pub cycle: Vec<usize>,
    pub lean: Option<Arc<LeanCell>>,
    /// the setup went out (or was given up)
    pub setup_done: bool,
    /// dip68 PF2: the setup lanes (Profile::setup_lanes) whose setup went out or was given up (bit i = lane i; one lane today)
    pub setup_mask: u8,
}

/// the sender's dip63 state
pub struct Snd63 {
    ver: u64, snap: Arc<SendState>, pin: bool,
    pub wins: FxHashMap<u64, SpWin>,
    /// the lanes a profile copy / a setup can take, by [[send]] name (their own per-lane buckets)
    pub(super) lanes: FxHashMap<String, RouteP>,
    /// the profiles' own buckets (name, max_per_sec)
    pb: FxHashMap<(String, u32), send::TokenBucket>,
    seen: FxHashSet<u64>,
    slot_ns: u64,
}

impl Snd63 {
    /// every built path (a run: ALL_PATHS; else the routes' paths: the tests), each with a bucket like the routes' (path_max_per_sec)
    pub(super) fn new(sc: &SCfg) -> Snd63 {
        let mut paths: Vec<Arc<send::Path>> = ALL_PATHS.get().map(|p| p.list.clone()).unwrap_or_default();
        for v in sc.routes.values() { for r in v { if !paths.iter().any(|p| p.name == r.path.name) { paths.push(r.path.clone()); } } }
        let fast = fastfire::get();
        let lanes = paths.into_iter().map(|p| {
            let f = sc.routes.values().flatten().find(|r| r.path.name == p.name).and_then(|r| r.fast.clone()).or_else(|| fast.and_then(|f| f.fps.iter().find(|x| x.path.name == p.name))
                .and_then(|x| match &x.kind { fastfire::Kind::Http { conn, json } => Some((conn.clone(), *json)), _ => None }));
            (p.name.clone(), RouteP { path: p, fast: f, bucket: send::TokenBucket::new(sc.cfg.path_max_per_sec as f64, (sc.cfg.path_max_per_sec as u32 / 4).max(1)) })
        }).collect();
        let slot_ns = match arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) { 0 => 400_000_000, us => us * 1_000 };
        Snd63 { ver: u64::MAX, snap: Arc::new(SendState::base()), pin: false, wins: FxHashMap::default(), lanes, pb: FxHashMap::default(), seen: FxHashSet::default(), slot_ns }
    }

    /// the snapshot in force (a test's own, else the run's: re-read only when SNAP_VER moved)
    pub(super) fn sync(&mut self, sh: &Shared) {
        let over = sh.sp63.over.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let new = match over {
            Some(s) => (!Arc::ptr_eq(&s, &self.snap)).then_some(s),
            None => { let v = sct::SNAP_VER.load(Ordering::Acquire); if v != self.ver { self.ver = v; Some(sct::snapshot()) } else { None } }
        };
        if let Some(s) = new {
            // off all-base: the windows armed so far (never resolved) stay on base
            if self.snap.all_base() && !s.all_base() { self.pin = true; }
            self.snap = s;
        }
    }
    /// dip63 part 3: "send_lean_ok" in the snapshot in force (false: no lean intent / setup goes out)
    pub fn lean_ok(&self) -> bool { self.snap.lean_ok }
    /// anything to do this pass (a non-base snapshot or windows resolved earlier)
    pub fn active(&self) -> bool { !self.snap.all_base() || !self.wins.is_empty() || self.pin }
    pub fn begin(&mut self) { self.seen.clear(); }

    /// THE FIRST SIGHT of a window (once): its profile / cell; a lean window's cell registered. -> true: a setup is due now
    pub(super) fn see(&mut self, w: &SWin, sh: &Shared) -> bool {
        self.seen.insert(w.id);
        if let Some(x) = self.wins.get(&w.id) { return x.lean.is_some() && !x.setup_done; }
        // dip63 part 3: a live PF1 window (its values by id: SWin has no PF1 field) -> ArmK::Pf1
        let arm = if sh.pf1.get(w.id).is_some() { Some(ArmK::Pf1) } else { arm_k(w) };
        // dip68: an MC1 window takes the profile "mc1_send" names (base: none), not send_pf1's
        let m1 = ps68_mc1::send_of(w.id).or_else(|| ps87_mc3::send_of(w.id));
        let (prof, cell) = match arm {
            _ if m1.is_some() => (if self.pin { None } else { m1.flatten().and_then(|n| self.snap.file.get(&n).cloned()) }, None),
            Some(a) if !self.pin => {
                let k = w.id.to_le_bytes();
                match sct::resolve(&self.snap, a, &k) { Some((p, c)) => (Some(p), c), None => (None, sct::cell_of(&self.snap, a, &k)) }
            }
            _ => (None, None),
        };
        let name: Arc<str> = prof.as_ref().map_or_else(|| Arc::from(spf::BASE), |p| Arc::from(p.name.as_str()));
        let pace = prof.as_ref().map(|p| {
            let front = (p.front > 0).then_some((1u64, (p.intents + p.front) as u64));
            pl::Pace::with_front(w.st_ns, p.intents as u64, self.slot_ns, front)
        });
        let lean = prof.as_ref().filter(|p| p.shape == Shape::Lean).map(|_| {
            let c = Arc::new(LeanCell::default());
            sh.sp63.lean.lock().unwrap_or_else(|e| e.into_inner()).insert(w.id, c.clone());
            c
        });
        let cycle = prof.as_ref().map(|p| spf::lane_cycle(p)).unwrap_or_default();
        let due = lean.is_some();
        self.wins.insert(w.id, SpWin { arm: arm.unwrap_or(ArmK::T2), prof, cell, file: self.snap.file.id, name, pace, slot: 0, j: 0, first: None, m: 0, cycle, lean, setup_done: false, setup_mask: 0 });
        due
    }
    /// a profile window's pace: Some(due now) (then its n moves), None = not a profile window (its own pace decides)
    pub fn due(&mut self, id: u64, now: u64) -> Option<bool> { self.wins.get_mut(&id).and_then(|x| x.pace.as_mut()).map(|p| p.due(now)) }
    /// the pass is over: windows the scan no longer saw leave (their lean cells too)
    pub(super) fn end(&mut self, sh: &Shared) {
        self.pin = false;
        if self.wins.len() > self.seen.len() || self.wins.keys().any(|k| !self.seen.contains(k)) {
            let seen = &self.seen;
            let gone: Vec<u64> = self.wins.keys().filter(|k| !seen.contains(k)).copied().collect();
            let mut g = sh.sp63.lean.lock().unwrap_or_else(|e| e.into_inner());
            for k in gone { self.wins.remove(&k); g.remove(&k); }
        }
    }
    /// a profile window (its copies go through send_intent)
    pub fn is_prof(&self, id: u64) -> bool { self.wins.get(&id).is_some_and(|x| x.prof.is_some()) }
    /// a base cell of an A/B: its tag (base tries carry sp "base" + the cell)
    pub fn base_tag(&self, id: u64) -> Option<Arc<SpTry>> {
        let x = self.wins.get(&id).filter(|x| x.prof.is_none() && x.cell.is_some())?;
        Some(Arc::new(SpTry { arm: x.arm, sp: x.name.clone(), cell: x.cell, file: x.file, intent: 0, copy: 0, shape: Shape::V3, cu_limit: 0, cu_price: 0, tip: 0, tip_acct: None,
            lane: String::new(), base: true, setup: false, marker: false, lean: None }))
    }
}

/// THE RESERVE RULE of a profile copy (pure but for the [[send]] budget's `room`): room ABOVE half the burst in the lane's bucket and
/// in the global one, and above half the lane's [[send]] budget (None: no limit); nothing taken
pub fn reserve_ok(global: &send::TokenBucket, lane: &send::TokenBucket, room: Option<(usize, usize)>, now: u64) -> std::result::Result<(), &'static str> {
    reserve_ok_at(global, lane, room, now, None)
}
/// dip68 PF2: THE RESERVE RULE with the profile's "reserve" share (`share` None = the profile has none: today's half, the same code path
/// as `reserve_ok`): room ABOVE floor(burst x share) in the lane's and the global bucket, and above floor(budget x share) of the lane's
/// [[send]] budget
pub fn reserve_ok_at(global: &send::TokenBucket, lane: &send::TokenBucket, room: Option<(usize, usize)>, now: u64, share: Option<f64>) -> std::result::Result<(), &'static str> {
    if !lane.peek_n(now, 1 + ps55_mh1::reserve_at(lane.burst(), share)) { return Err("sp_reserve_lane"); }
    if !global.peek_n(now, 1 + ps55_mh1::reserve_at(global.burst(), share)) { return Err("sp_reserve_global"); }
    if let Some((free, per_sec)) = room {
        let keep = match share { None => per_sec / 2, Some(f) => ((per_sec as f64) * f.clamp(0.0, 1.0)).floor() as usize };
        if free <= keep { return Err("sp_reserve_budget"); }
    }
    Ok(())
}

/// THE LANE WALK of a profile copy: the planned lane `i0`, then the profile's next lanes in order; a global refusal ends it.
/// `take(i)` = lane i's whole check (a refused check takes no token). Ok(lane index) / Err(the last refusal)
pub fn pick(n: usize, i0: usize, mut take: impl FnMut(usize) -> std::result::Result<(), &'static str>) -> std::result::Result<usize, &'static str> {
    let mut last = "sp_no_lane";
    for k in 0..n {
        let i = (i0 + k) % n;
        match take(i) { Ok(()) => return Ok(i), Err(e) if e == "rate_global" || e == "sp_reserve_global" => return Err(e), Err(e) => last = e }
    }
    Err(last)
}

/// a v3 try of a lean window before its setup landed: the marker set (Approve to MARKER) right after the buy, the tip / limit after it
/// (presend_lean::mark_v3: part 5 moved the body to the lib unchanged, for the simulation bin dip63_sim)
pub fn mark_v3(ixs: &mut Vec<build::Ix>, roles: &mut pl::Roles, ata: Pk, user: Pk) { plean::mark_v3(ixs, roles, ata, user) }

/// a landed lean try's result in the base vocabulary (the per-path tables, the land record's "res"): marker check -> "ata_exists"
/// (= already filled, as a v3 try's ATA create), the holder check -> PD7's own words, the Approve -> "lean_marker_set"
pub fn lean_res(err: &str, r: &plean::LeanRoles) -> String {
    match plean::classify(err, r).as_str() {
        "filled" => "ata_exists".into(),
        "holder" => match err.split(":custom:0x").nth(1).and_then(|h| u32::from_str_radix(h, 16).ok()) {
            Some(arbx::predl7::LH_ERR_ASSERT) => "predl7_holder".into(), Some(arbx::predl7::LH_ERR_ACCOUNT) => "predl7_no_account".into(), _ => "predl7_check_other".into() },
        "marker_set" => "lean_marker_set".into(),
        x => x.to_string(),
    }
}

/// ONE COPY's instructions (pure; the guard `gix` given): LEAN (presend_lean::lean_attempt_ixs: the marker check, the window's PD7
/// holder check, the buy, the marker set, the tip, the limit) or V3 (the base try: attempt_ixs + PD7's holder check after the guard,
/// `marker`: the marker set after the buy, then the limit) at the profile's CU limit / this copy's price. -> (ixs, roles, lean roles)
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_ixs(user: Pk, w: &SWin, min_out: u64, cu_limit: u32, price: u64, gix: build::Ix, tip: Option<(Pk, u64)>, ll: Option<u32>, lean: bool, marker: bool)
    -> (Vec<build::Ix>, pl::Roles, Option<plean::LeanRoles>) {
    if lean {
        let (ixs, l) = plean::lean_attempt_ixs(user, &w.launch, w.spend, min_out, cu_limit, price, gix, ps52_predl7::holder_ix(w.pd7.as_ref(), w.n), tip, ll);
        return (ixs, l.roles(), Some(l));
    }
    let (mut ixs, mut roles) = att_ixs_fee(user, w, min_out, cu_limit, price, gix, tip);
    ps52_predl7::add_holder(w.pd7.as_ref(), w.n, &mut ixs, &mut roles);
    if marker { mark_v3(&mut ixs, &mut roles, pda::ata(&user, &w.mint, &pda::TOKEN_2022), user); }
    speed16::add_ll(&mut ixs, ll);
    (ixs, roles, None)
}

/// dip63 part 5: the CU limit of a profile window's V3-SHAPED try (pure): a LEAN profile's v3 tries (its window before the setup landed, or
/// after a failed / unseen setup) carry today's ATA creates (79.3k CU filled in simulation vs the lean try's 51.8k): at least `run_cu` (the
/// run's --presend-live-cu-limit), so they can fill; a v3 profile keeps its own cu_limit (the owner's number)
pub fn v3_cu(p: &Profile, run_cu: u32) -> u32 { if p.shape == Shape::Lean { p.cu_limit.max(run_cu) } else { p.cu_limit } }

/// the setup tx (pure): CU limit SETUP_CU, CU price `price`, the slot deadline guard, the two idempotent creates, the lane's tip last
/// (presend_lean::setup_tx_ixs: part 5 moved the body to the lib unchanged, for the simulation bin dip63_sim)
pub fn setup_tx_ixs(user: Pk, mint: Pk, price: u64, guard: build::Ix, tip: Option<(Pk, u64)>) -> Vec<build::Ix> { plean::setup_tx_ixs(user, mint, price, guard, tip) }
/// a landed tx's fee (one signature, `cu_limit` x `price` micro-lamports, rounded up)
pub fn fee_of(cu_limit: u32, price: u64) -> u64 { BASE_FEE + (cu_limit as u64 * price).div_ceil(1_000_000) }

/// the per-intent context the sender hands send_intent (everything the window's gates decided before the lane pick)
pub(super) struct Ix63<'a> {
    pub w: &'a SWin, pub slot: u64, pub now: u64, pub t0: u64, pub leader: &'a str, pub client: &'a str,
    /// the window kind's own limit (PD7 / MH1 / BT); None = the run's (att_limit)
    pub lim: Option<(u64, f64, u64)>,
    pub ab46: u32, pub leak43: Option<&'static str>, pub bdv: Option<psbd::BdV>, pub rfv: Option<psrfleet47::RfV>, pub rgv: Option<psrival49::RgV>, pub rv7: Option<ps62i::Rv7>,
    pub lead61: bool, pub p61_i: u32,
    /// dip98: the try's flags and size (None: no key of that part, another kind of window)
    pub f98: Option<super::ps98_fsz::T98>,
}

/// a not-sent reason into the window kind's own counts (as the sender's skp: MH1 / BT their own, the rest Shared's)
fn skip_w(sh: &Shared, w: &SWin, why: &'static str) {
    if sh.pf1.get(w.id).is_some() { return sh.pf1.skip(why); }
    match (&w.mh1, &w.bt) { (Some(m), _) => m.sh.skip(why), (_, Some(b)) => b.sh.skip(why), _ => sh.skip(why) }
}

/// THE SETUP of a lean window (once, at its first sight; the send gate first: a paused sender sends none and tries again next pass).
/// dip68 PF2: one setup per lane of Profile::setup_lanes (today: the setup lane only); a lane with no room now is tried again next pass
#[allow(clippy::too_many_arguments)]
pub(super) fn send_setup(sh: &Shared, sc: &SCfg, s63: &mut Snd63, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, w: &SWin, slot: u64,
                  body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) {
    if send_gate(sh, sc.cfg.one_position, w.spend).is_some() { return; }
    let Some(x) = s63.wins.get(&w.id) else { return };
    let Some(p) = x.prof.clone() else { return };
    // dip63 part 3: THE LEAN INTERLOCK: no setup while "send_lean_ok" is not true (the window's lean intents are not sent either)
    if !s63.lean_ok() { if let Some(x) = s63.wins.get_mut(&w.id) { x.setup_done = true; if let Some(c) = &x.lean { c.st.store(LEAN_OFF, Ordering::Release); } } return; }
    let (arm, cell, file, name) = (x.arm, x.cell, x.file, x.name.clone());
    let Some((bh, bh_age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) else { return };
    if bh_age > Duration::from_secs(20) { return; }
    let lanes: Vec<String> = p.setup_lanes().iter().map(|l| l.to_string()).collect();
    let all: u8 = ((1u16 << lanes.len().min(8)) - 1) as u8;
    for (i, ln) in lanes.iter().enumerate().take(8) {
        let bit = 1u8 << i;
        if s63.wins.get(&w.id).is_none_or(|x| x.setup_mask & bit != 0) { continue; }
        let Some(r) = s63.lanes.get_mut(ln) else {
            if i == 0 {
                warn_once(out, warned, "sp_setup_lane", &format!("setup lane {} not built: the window stays v3", p.setup_lane));
                if let Some(x) = s63.wins.get_mut(&w.id) { x.setup_done = true; if let Some(c) = &x.lean { c.st.store(LEAN_OFF, Ordering::Release); } }
                return;
            }
            // dip68 PF2: a second setup lane not built: that lane's setup is given up (the first one decides the window)
            warn_once(out, warned, "sp_setup_lane2", &format!("setup lane {ln} not built: no second setup there"));
            if let Some(x) = s63.wins.get_mut(&w.id) { x.setup_mask |= bit; x.setup_done = x.setup_mask & all == all; }
            continue;
        };
        // the lane's own [[send]] budget only (one setup per window and lane): no room = the next pass
        if !r.path.fast_budget() { continue; }
        let price = p.top_price();
        // dip68 PF2: a second lane's setup carries the profile's tip for that lane, if it names one (the setup lane: its own tip, as before)
        let tip = if i == 0 { r.path.tip(0) } else { r.path.tip(0).map(|(a, l)| (a, p.lanes.iter().find(|x| &x.lane == ln).and_then(|x| x.tip).unwrap_or(l))) };
        let deadline = slot + SETUP_DL;
        let ixs = setup_tx_ixs(sc.user, w.mint, price, guard_ix_enc(sc.guard, deadline), tip);
        let raw = match build::compile_v0(sc.user, &ixs, bh, &[], &[]) { Ok(m) => build::sign(&m, &sc.key), Err(e) => { warn_once(out, warned, "sp_setup_build", &e); return; } };
        let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
        if let Err(e) = r.path.check(&raw) { warn_once(out, warned, &r.path.name, &format!("{e:#}")); return; }
        let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let tag = pl::PS_TAG | seq;
        let t_send = arbx::feeds::clock::now_ns();
        let (tip_l, tip_acct) = (tip.map_or(0, |t| t.1), tip.map(|t| t.0));
        let st = Arc::new(SpTry { arm, sp: name.clone(), cell, file, intent: 0, copy: i as u32, shape: Shape::Lean, cu_limit: SETUP_CU, cu_price: price, tip: tip_l, tip_acct, lane: r.path.name.clone(),
            base: false, setup: true, marker: false, lean: None });
        let (leader, client) = lat::leader_of(slot).unwrap_or_default();
        let roles = pl::Roles { guard: Some(2), ata: None, buy: None, tip: tip.map(|_| 5) };
        let mut a = Att { sp: Some(st.clone()), w: w.id, n: 0, mint: w.mint, sig, tag, path: r.path.name.clone(), client: client.clone(), slot, deadline, lim: 0.0, min_out: 0, p_sign: 0.0, sign_pos: w.pos,
            t_send, roles, tip: tip_l, wst: "dry", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: 0, ..Default::default() }, rf: None, rg: None, rv7: None };
        if !sc.cfg.dry {
            let _ = atx.send(a.clone());
            a.wst = send_one(r, &raw, tag, &sc.handle, body, req);
        }
        sh.sp63.cnt.add(&st.key(), C_SETUP, 1);
        if let Some(x) = s63.wins.get_mut(&w.id) { x.setup_mask |= bit; x.setup_done = x.setup_mask & all == all; }
        let mut rec = serde_json::json!({"ev": "presend_live_setup", "w": w.id, "mint": b58(&w.mint), "sig": bs58::encode(&sig).into_string(), "tag": seq, "path": a.path, "client": client,
            "leader": leader.chars().take(8).collect::<String>(), "slot": slot, "deadline": deadline, "cu": SETUP_CU, "cu_price": price, "tip": tip_l, "fee": fee_of(SETUP_CU, price) + tip_l,
            "t": t_send, "w_status": a.wst, "dry": sc.cfg.dry, "bytes": raw.len(), "kind": kind_s(w)});
        if sh.pf1.get(w.id).is_some() { rec["kind"] = "pf1".into(); }
        st.put(&mut rec);
        let _ = out.send(Out::Rec(rec));
    }
}

/// the window's kind name as its records say it ("T2" windows: none)
fn kind_s(w: &SWin) -> serde_json::Value {
    if let Some(b) = &w.bt { return ps57_bt::KEY[(b.kind & 1) as usize].into(); }
    if w.mh1.is_some() { return "mh1".into(); }
    if let Some(x) = &w.pd7 { return arbx::predl7::KINDS[x.var as usize].into(); }
    if w.rearm { return super::ps90_x::kind_of(w.id).unwrap_or("rearm").into(); }
    serde_json::Value::Null
}

/// ONE DUE INTENT of a profile window: its copies (each its own rate, lane, CU price, signature, record)
#[allow(clippy::too_many_arguments)]
pub(super) fn send_intent(sh: &Shared, sc: &SCfg, s63: &mut Snd63, global: &mut send::TokenBucket, out: &crossbeam_channel::Sender<Out>, atx: &crossbeam_channel::Sender<Att>, x: Ix63,
                   body: &mut Vec<u8>, req: &mut Vec<u8>, warned: &mut FxHashMap<String, u64>) {
    let w = x.w;
    let slot = x.slot;
    let lean_ok = s63.lean_ok();
    let Some(spw) = s63.wins.get_mut(&w.id) else { return };
    let Some(p) = spw.prof.clone() else { return };
    let (arm, cell, file, name) = (spw.arm, spw.cell, spw.file, spw.name.clone());
    let key = cnt_key(arm, &name, cell);
    // dip63 part 3: THE LEAN INTERLOCK: a window that resolved a lean profile sends nothing while "send_lean_ok" is not true
    if p.shape == Shape::Lean && !lean_ok { skip_w(sh, w, "sp_lean_off"); return; }
    // dip68 PF2: a "lean_only" window sends nothing until its setup landed (no v3 + marker try); a failed / unseen setup: nothing at all
    if p.lean_only {
        match spw.lean.as_ref().map(|c| c.st.load(Ordering::Acquire)) {
            Some(LEAN_ON) => {}
            st => { let why = if st == Some(LEAN_OFF) { "sp_lean_failed" } else { "sp_lean_wait" }; skip_w(sh, w, why); sh.pf1.not_sent(w.id, why); return; }
        }
    }
    if spw.slot != slot { spw.slot = slot; spw.j = 0; }
    if spw.first.is_none() { spw.first = Some(slot); }
    let j = spw.j;
    spw.j += 1;
    let lean_st = spw.lean.as_ref().map(|c| c.st.load(Ordering::Acquire));
    // dip63 part 3: a live PF1 window (its limit came in x.lim; no snipe-guard floors / curve band; its own counts)
    let p1 = sh.pf1.get(w.id);
    let lean_on = lean_st == Some(LEAN_ON);
    let marker = lean_st == Some(LEAN_WAIT);
    // the deadline: slot + the profile's, capped by the window's last slot (MH1: its armed slot; BT: its own slot deadline)
    let deadline = if w.mh1.is_some() { slot } else if let Some(b) = &w.bt { (slot + b.sh.t61.dl()).min(slot + p.deadline_slots) } else { (slot + p.deadline_slots).min(w.en_slot) };
    if deadline < slot { skip_w(sh, w, "window_over"); return; }
    // dip71: a live LC window: its guard set and its limit above the latest price ((1 + lc_max_up) x)
    let lc71 = ps71_lc::live_set(w.id);
    let drop = match &lc71 { Some(l) => -l.up, None => att_drop(w, &sc.cfg) };
    let Some((min_out, lim, _)) = x.lim.or_else(|| att_limit(w, drop)) else { skip_w(sh, w, "untradeable"); return };
    let Some((bh, bh_age)) = (*BLOCKHASH_CACHE.lock().unwrap()).map(|(h, t, _)| (h, t.elapsed())) else { skip_w(sh, w, "no_blockhash"); return };
    if bh_age > Duration::from_secs(20) { skip_w(sh, w, "blockhash_old"); return; }
    // an HM1 try never goes out without its holder check
    if w.pd7.as_ref().is_some_and(|x| x.h.is_some()) && ps52_predl7::holder_ix(w.pd7.as_ref(), w.n).is_none() { skip_w(sh, w, "hm1_no_check"); return; }
    let band = sc.cfg.g43.as_ref().and_then(|g| g.curve_deep).filter(|_| w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() && w.launch.assoc_bonding_curve != [0u8; 32] && w.vtok > 0)
        .map(|d| (w.launch.assoc_bonding_curve, ps43_guard::curve_hi(w.vtok, d)));
    let band_live = band.filter(|_| !sh.g43.curve_log.load(Ordering::Relaxed));
    let nofloors = psprobe46::Send46::bypass(&sh.p46, psprobe46::AB_FLOORS, w.id);
    let ll = p.loaded_data_limit.or_else(speed16::loaded_limit);
    let nl = p.lanes.len();
    // dip63 part 5 (the simulation, SIMULATION.md): a lean window's v3 tries (before its setup landed: v3 + marker; after a failed / unseen
    // setup: plain v3) carry the ATA creates: 79.3k CU filled in simulation, so at the lean profile's own 60,000 every one ran out of compute
    // at the buy (ProgramFailedToComplete, measured): they take the run's pre-send CU limit when it is larger (v3_cu)
    let cu_lim = if lean_on { p.cu_limit } else { v3_cu(&p, sc.cfg.cu_limit) };
    for c in 0..p.copies {
        let t1c = arbx::fast::mono_ns();
        let Some(spw) = s63.wins.get_mut(&w.id) else { return };
        let li0 = if spw.cycle.is_empty() { 0 } else { spw.cycle[((w.id.wrapping_add(spw.m)) % spw.cycle.len() as u64) as usize] };
        // dip63 part 4: the ladder level + the window's running copy index (micro-lamports): every copy of the window a distinct tx
        let price = p.signed_price(j, c, spw.m);
        spw.m += 1;
        // RATE: the profile's own bucket, the arm's own tries/s token, then the lane walk (reserve + the three layers)
        let pb = s63.pb.entry((p.name.clone(), p.max_per_sec)).or_insert_with(|| send::TokenBucket::new(p.max_per_sec as f64, (p.max_per_sec / 4).max(1)));
        let arm_tps = w.mh1.as_ref().map(|m| m.sh.tps.lock().unwrap().peek(x.now)).or_else(|| w.bt.as_ref().map(|b| b.sh.tps.lock().unwrap().peek(x.now)));
        let picked: std::result::Result<usize, &'static str> = if !pb.peek(x.now) { Err("sp_cap") } else if arm_tps == Some(false) { Err(if w.mh1.is_some() { "mh1_cap_tps" } else { "bt_cap_tps" }) } else {
            let lanes = &mut s63.lanes;
            pick(nl, li0, |i| {
                let Some(r) = lanes.get_mut(&p.lanes[i].lane) else { return Err("sp_no_lane") };
                reserve_ok_at(global, &r.bucket, r.path.budget_room(), x.now, p.reserve)?;
                take_rate(global, &mut r.bucket, x.now, || r.path.fast_budget())
            })
        };
        let li = match picked {
            Ok(i) => i,
            Err(why) => { sh.sp63.cnt.add(&key, C_SKIP, 1); skip_w(sh, w, why); if p1.is_some() { sh.pf1.rate_skip(w.id, why); } continue; }
        };
        if let Some(pb) = s63.pb.get_mut(&(p.name.clone(), p.max_per_sec)) { pb.try_take(x.now); }
        if let Some(m) = &w.mh1 { m.sh.tps.lock().unwrap().try_take(x.now); } else if let Some(b) = &w.bt { b.sh.tps.lock().unwrap().try_take(x.now); }
        let lane = &p.lanes[li];
        let Some(r) = s63.lanes.get_mut(&lane.lane) else { continue };
        let tip = r.path.tip(0).map(|(acct, l)| (acct, lane.tip.unwrap_or(l)));
        let lr: std::cell::Cell<Option<plean::LeanRoles>> = std::cell::Cell::new(None);
        // dip68 CROWDEXIT live (as the base sender): a T2 / re-arm try whose set can fail carries OUR snipe-guard with its floors
        let cx_kind = sc.cfg.g43.is_none() && w.p46.is_none() && w.pd7.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() && lc71.is_none();
        // dip79 CROWDEXIT2 live (as the base sender): the WIDE set wins on the try
        let cx79 = if cx_kind { ps79_cx2::live_set(w.id) } else { None };
        let is79 = cx79.is_some();
        let cx68 = if is79 { cx79 } else if cx_kind { ps68_cx::live_set(w.id) } else { None };
        let nofloors = nofloors && cx68.is_none();
        let cap79 = if cx68.is_some() { ps79_cx2::max_floors() } else { usize::MAX };
        // dip79 "buy_alt" (as the base sender): a T2 / re-arm v3 copy compiled with the buy's lookup table; never a lean try / a marker try
        let a79 = ps79_alt::for_try(w.id, ll, || w.p46.is_none() && w.pd7.is_none() && w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none() && lc71.is_none() && !lean_on && !marker && !ps69_sch::is_win(w.id));
        let alt79 = a79.as_ref().and_then(|t| t.alt(&w.launch.buyback_fee_recipient));
        let alts79: &[&build::Alt] = match &alt79 { Some(a) => std::slice::from_ref(a), None => &[] };
        let keep79: &[Pk] = match (&alt79, &tip) { (Some(_), Some(t)) => std::slice::from_ref(&t.0), _ => &[] };
        let gt = if let Some(l) = &lc71 {
            // dip71: an LC copy = OUR snipe-guard ASSERT (deadline + one 1-token floor per leader, max_viol n - 1) at index 2, no band
            ps43_guard::try_ixs_k46(Some(&l.g), w.id, false, false, &l.h, x.t0, sc.user, deadline, bh, None,
                |d| guard_ix_enc(sc.guard, d), |gix| { let (ixs, roles, l) = copy_ixs(sc.user, w, min_out, cu_lim, price, gix, tip, ll, lean_on, marker); lr.set(l); (ixs, roles) })
        } else {
        ps43_guard::try_ixs_k79(cx68.as_ref().map(|c| &c.g).or(sc.cfg.g43.as_ref().filter(|_| w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none())), w.id, w.rearm, nofloors, cx68.as_ref().map_or(&w.g43, |c| &c.h), x.t0, sc.user, deadline, bh, band_live,
            cap79, cx68.as_ref().and_then(|c| c.ga), alts79, keep79, |d| guard_ix_enc(sc.guard, d), |gix| { let (ixs, roles, l) = copy_ixs(sc.user, w, min_out, cu_lim, price, gix, tip, ll, lean_on, marker); lr.set(l); (ixs, roles) })
        };
        // dip71: an LC copy goes out only with EVERY leader floor
        if lc71.as_ref().is_some_and(|l| !gt.used || gt.nf != l.h.n as usize) { skip_w(sh, w, "lc_guard_size"); continue; }
        let (ixs, roles) = (&gt.ixs, gt.roles);
        if w.pd7.as_ref().is_some_and(|x| x.h.is_some()) && !pshm1::has_check(ixs, w.pd7.as_ref().and_then(|x| x.hold).map(|h| h.0)) { skip_w(sh, w, "hm1_no_check"); continue; }
        let raw = match build::compile_v0(sc.user, ixs, bh, alts79, keep79) { Ok(m) => build::sign(&m, &sc.key), Err(e) => { skip_w(sh, w, "build_error"); warn_once(out, warned, "sp_build", &e); continue; } };
        if raw.len() > 1232 { skip_w(sh, w, "too_big"); warn_once(out, warned, "sp_size", &format!("{} bytes", raw.len())); continue; }
        let mut sig = [0u8; 64]; sig.copy_from_slice(&raw[1..65]);
        if let Err(e) = r.path.check(&raw) { skip_w(sh, w, "path_check"); warn_once(out, warned, &r.path.name, &format!("{e:#}")); continue; }
        if gt.l_arm { ps43_guard::sg_l_note(&sig); }
        if cx68.is_some() && gt.used { ps43_guard::sg_l_note(&sig); }
        if lc71.is_some() && gt.used { ps43_guard::sg_l_note(&sig); }
        let seq = sh.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let tag = pl::PS_TAG | seq;
        let t_send = arbx::feeds::clock::now_ns();
        let t1 = arbx::fast::mono_ns();
        let shape = if lean_on { Shape::Lean } else { Shape::V3 };
        let st = Arc::new(SpTry { arm, sp: name.clone(), cell, file, intent: j, copy: c, shape, cu_limit: cu_lim, cu_price: price, tip: tip.map_or(0, |t| t.1), tip_acct: tip.map(|t| t.0),
            lane: r.path.name.clone(), base: false, setup: false, marker: marker && !lean_on, lean: lr.get() });
        let x46 = psprobe46::X46 { probe: None, ab: x.ab46, spend: w.spend, fr: w.fr, sv: w.vsol, st: w.vtok, min: min_out };
        let mut a = Att { sp: Some(st.clone()), w: w.id, n: w.n, mint: w.mint, sig, tag, path: r.path.name.clone(), client: x.client.to_string(), slot, deadline, lim, min_out,
            p_sign: w.vsol as f64 / w.vtok.max(1) as f64, sign_pos: w.pos, t_send, roles, tip: tip.map_or(0, |t| t.1), wst: "dry", ob6: w.ob6, grd: w.grd, fa: None, bd: x.bdv, x46,
            rf: x.rfv, rg: x.rgv, rv7: x.rv7 };
        // dip98 (as the base path's): the try's flags and size, before the try itself
        if let Some(t) = &x.f98 { let _ = sh.f47.fs98.tx.send(*t); }
        if !sc.cfg.dry {
            let _ = atx.send(a.clone());
            a.wst = if sc.cfg.b43.single_token { ps43_b::send_one_prepaid(r, &raw, tag, &sc.handle, body, req) } else { send_one(r, &raw, tag, &sc.handle, body, req) };
            if let Some(m) = &w.mh1 { m.sh.sent.fetch_add(1, Ordering::Relaxed); } else if let Some(b) = &w.bt { b.sh.sent[(b.kind & 1) as usize].fetch_add(1, Ordering::Relaxed); } else if p1.is_some() { sh.pf1.sent.fetch_add(1, Ordering::Relaxed); } else { sh.sent.fetch_add(1, Ordering::Relaxed); }
        } else if let Some(m) = &w.mh1 { m.sh.dry.fetch_add(1, Ordering::Relaxed); } else if let Some(b) = &w.bt { b.sh.dry[(b.kind & 1) as usize].fetch_add(1, Ordering::Relaxed); } else if p1.is_some() { sh.pf1.dry.fetch_add(1, Ordering::Relaxed); } else { sh.dry.fetch_add(1, Ordering::Relaxed); }
        if w.mh1.is_none() && w.bt.is_none() && p1.is_none() { ps43::acct_sent(&sh.g43); }
        if let Some(why) = x.leak43 { ps43::leak_note(&sh.g43, &a.sig, why); }
        sh.sp63.cnt.add(&key, C_TRIES, 1);
        let t2 = arbx::fast::mono_ns();
        sh.build_us.lock().unwrap().add(((t1 - t1c) as f64 / 1e3) as f32);
        let mut rec = serde_json::json!({"ev": "presend_attempt", "w": a.w, "n": a.n, "mint": b58(&a.mint), "sig": bs58::encode(&a.sig).into_string(), "tag": seq,
            "path": a.path, "client": a.client, "leader": x.leader.chars().take(8).collect::<String>(), "slot": slot, "deadline": deadline, "en_slot": w.en_slot,
            "vsol": w.vsol, "vtok": w.vtok, "p": a.p_sign, "lim": lim, "min_out": min_out, "spend": w.spend, "tip": a.tip, "cu": cu_lim, "cu_price": price,
            "pos": [w.pos.0, w.pos.1, w.pos.2], "t": t_send, "w_status": a.wst, "dry": sc.cfg.dry, "build_us": (t1 - t1c) as f64 / 1e3, "write_us": (t2 - t1) as f64 / 1e3,
            "bh_age_ms": bh_age.as_secs_f64() * 1e3, "bytes": raw.len()});
        kind_rec(&mut rec, w, slot, deadline, x.lead61, x.p61_i);
        if let Some(t) = ps68_mc1::tier_of(w.id, w.n).or_else(|| ps87_mc3::tier_of(w.id, w.n)).filter(|_| p1.is_some()) { let k = if ps87_mc3::is_win(w.id) { "mc3" } else { "mc1" }; rec["kind"] = k.into(); rec[k] = serde_json::json!({"first_slot": p1.map(|p| p.lo), "tier": t.i, "drop": t.drop, "size": w.spend}); }
        else if let Some(p) = p1 { rec["kind"] = "pf1".into(); rec["pf1"] = serde_json::json!({"first_slot": p.lo, "drop": p.drop, "size": w.spend}); }
        else if sc.cfg.deep_drop > 0.0 { rec["drop"] = drop.into(); rec["ob6"] = (w.ob6 as f64).into(); }
        if let (Some(v), Some(g)) = (x.bdv, sc.cfg.bd.as_ref()) { rec["botdepth"] = v.json(g); }
        if let Some(v) = x.rfv { rec["rearm_fleet"] = v.json(); }
        if let Some(v) = x.rgv { rec["rival_gate"] = v.json(); }
        if let Some(v) = x.rv7 { rec["pd7_rival"] = v.json(); }
        if let Some(g) = sc.cfg.g43.as_ref().filter(|_| w.mh1.is_none() && w.bt.is_none() && w.wf1.is_none() && p1.is_none()) {
            let mut j = if gt.l_arm { serde_json::json!({"mode": "deadline", "arm": "L", "n_floors": 0}) }
                else if gt.rearm_nf { serde_json::json!({"mode": "deadline", "arm": "R", "n_floors": 0, "why": "rearm_no_floors"}) }
                else { g.rec(gt.used, &w.g43, gt.nf, gt.dropped, &gt.ixs[roles.guard.unwrap_or(2) as usize], x.t0) };
            match (gt.curve_hi, band) { (Some(hi), _) => { j["curve_hi"] = hi.into(); } (None, Some((_, hi))) => { j["curve_would_hi"] = hi.into(); } _ => {} }
            if gt.ab_nf { j["ab46"] = "bypass".into(); j["n_floors"] = 0.into(); j["reason"] = "ab46_bypass".into(); }
            rec["guard"] = j;
        }
        if let Some(c) = &cx68 {
            if is79 { rec["crowdexit2"] = ps79_cx2::try_json(c, gt.nf, gt.dropped); ps79_cx2::note_try(&sig, gt.nf, gt.dropped); }
            else { rec["crowdexit"] = ps68_cx::try_json(c, gt.nf, gt.dropped); ps68_cx::note_try(gt.nf, gt.dropped); }
        }
        // dip79 "buy_alt": the copy's mark (only with a table in use)
        if let Some(t) = &a79 { t.note(&sig, &mut rec); }
        // dip71: an LC copy says so, with the guard it carried
        if let Some(l) = &lc71 { rec["kind"] = "lc".into(); rec["lc"] = ps71_lc::try_json(l, gt.nf, raw.len()); }
        if x.ab46 != 0 { rec["ab46"] = psprobe46::ab_names(x.ab46).into(); }
        // dip90 part 3 GATE TAP (as the base path's: one relaxed load with the tap off; the copy is already with its lane)
        if sh.f47.gate.on.load(Ordering::Relaxed) { super::ps90_gate::att_rec(&sh.f47.gate, &mut rec, w.id, w.n, &w.mint, slot, t2); }
        // dip91 (as the base path's): the try's record verdict
        if sh.f47.rec.on.load(Ordering::Relaxed) { super::ps91_rec::att_rec(&sh.f47.rec, &mut rec, w.id, w.n); }
        // dip100 (as the base path's)
        if sh.f47.gl.on() { super::ps100_gl::att_rec(&sh.f47.gl, &mut rec, w.id, w.n); }
        if let Some(t) = &x.f98 { rec["fsz"] = t.json(); }
        // dip93 (as the base path's): SEER's try: its slot's numbers
        if w.rearm && rec["kind"] == super::ps90_x::KINDS[super::ps90_x::SR1] { super::ps93_both::att_rec(&sh.f47.both, &mut rec, w.id, slot); }
        st.put(&mut rec);
        let _ = out.send(Out::Rec(rec));
    }
}

/// a try's kind parts, as the base sender writes them (re-arm, the PD7 family, MH1, BT)
fn kind_rec(rec: &mut serde_json::Value, w: &SWin, slot: u64, deadline: u64, lead61: bool, p61_i: u32) {
    if w.rearm { rec["kind"] = super::ps90_x::kind_of(w.id).unwrap_or("rearm").into(); }
    if let Some(x) = &w.pd7 { rec["kind"] = arbx::predl7::KINDS[x.var as usize].into(); rec["predl7"] = serde_json::json!({"ref_vsol": x.ref_vsol, "holder_bal": x.bal,
        "check": x.hold.map(|_| ps52_predl7::check_of(w.n)), "ceiling": x.hold.map(|h| h.1), "holder_acct": x.hold.map(|h| b58(&h.0))}); }
    if let Some(m) = &w.mh1 { let rf = m.refs[(slot.saturating_sub(m.lo) as usize).min(ps55_mh1::NREF - 1)];
        rec["kind"] = "mh1".into(); rec["mh1"] = serde_json::json!({"armed": [m.lo, m.hi], "armed_slot": slot, "ref_vsol": rf.0, "ref_vtok": rf.1, "size": m.size, "limit": m.limit}); }
    if let Some(b) = &w.bt { rec["kind"] = ps57_bt::KEY[(b.kind & 1) as usize].into();
        rec["bt"] = serde_json::json!({"state": b.s, "armed": [b.lo, b.hi], "armed_slot": slot, "ref_vsol": b.rf.0, "ref_vtok": b.rf.1, "fr": b.fr, "size": b.size, "exec_slot": b.sh.exec_slot.load(Ordering::Relaxed)});
        if deadline > slot { rec["bt"]["dl"] = (deadline - slot).into(); }
        if b.sh.t61.gap_ns() > 0 { rec["bt"]["gap_ms"] = (b.sh.t61.gap_ns() / 1_000_000).into(); rec["bt"]["i"] = p61_i.into(); }
        if lead61 { rec["bt"]["lead"] = true.into(); b.sh.t61.lead_sent.fetch_add(1, Ordering::Relaxed); } }
}

// ---------------------------------------------------------------------------------------------------------------- tx_behind

/// THE FILL'S TRIGGER and how many transactions it landed behind it (pure): the trigger = `explicit` (an arm that knows its own, e.g.
/// PF1's creator first sell) else the first trade of the mint after the try's signing position at or below the try's limit price
/// (the crossing trade), else the biggest one-trade drop (>= 2%) among the sells in the 2 slots before ours. tx_behind = our block
/// index - the trigger's - 1 when both are in the same slot = the transactions BETWEEN them (votes included: the executed feed's
/// block index; 0 = the very next transaction), None when the trigger was an earlier slot. -> (tx_behind, the trigger (slot, index, source))
pub(super) fn tx_behind(tape: &[&pl::Trade], ours: (u64, u32), sign_pos: (u64, u32, i32), lim: f64, explicit: Option<(u64, u32)>) -> (Option<u64>, Option<(u64, u32, &'static str)>) {
    let trig = explicit.map(|(s, i)| (s, i, "arm")).or_else(|| {
        let before = tape.iter().filter(|t| (t.s, t.i) < ours);
        before.clone().find(|t| t.pos() > sign_pos && t.p() <= lim).map(|t| (t.s, t.i, "cross")).or_else(|| {
            before.filter(|t| !t.buy && t.s + 2 >= ours.0).map(|t| (t, 1.0 - t.p() / t.p_pre())).filter(|(_, d)| *d >= 0.02)
                .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)).map(|(t, _)| (t.s, t.i, "dump"))
        })
    });
    let tb = trig.filter(|t| t.0 == ours.0 && t.1 < ours.1).map(|t| (ours.1 - t.1 - 1) as u64);
    (tb, trig)
}

// ---------------------------------------------------------------------------------------------------------------- the main loop

/// a setup tx in flight (the main loop's)
#[derive(Clone, Debug)]
pub struct Setup { pub w: u64, pub mint: Pk, pub arm: ArmK, pub deadline: u64, pub fee: u64, pub tip: u64, pub done: bool }

#[derive(Default)]
pub struct Main63 {
    /// setups in flight by signature
    pub setups: FxHashMap<[u8; 64], Setup>,
    /// lean-window mints: (window, arm) that pays the account's close (until it is seen closed)
    pub lean_mints: FxHashMap<Pk, (u64, ArmK)>,
    /// setups landed per RPC, waiting for the executed feed to pass their slot: (window, sig, slot)
    pub flip: Vec<(u64, [u8; 64], u64)>,
    /// the executed feed's newest slot
    pub exec_slot: u64,
    /// THE PF1 HOOK: a window's own trigger position (tx_behind's reference; absent = the crossing trade)
    pub trig: FxHashMap<u64, (u64, u32)>,
    /// [sent, ok, failed, unseen, flips, setup fees, close fees]
    pub st: [u64; 7],
}

impl PsLive {
    /// a failed-fee (setup / close of a lean window) into its arm's budgets, as a failed try's fee is booked (on_arrival)
    fn fee63(&mut self, arm: ArmK, w: u64, fee: u64, t: u64) {
        match arm {
            ArmK::Mh1 => self.mh1_failed(fee),
            // dip63 part 3: a PF1 window's setup / close: PF1's own fee budgets
            ArmK::Pf1 => if self.mc68_w(w) { self.mc68_fee(fee) } else if self.mc3_w(w) { self.mc3_fee(fee) } else { self.pf1_fee(fee, t) },
            // a BT window the BT book still knows (a close long after its window: the run's budget below)
            ArmK::Bt if self.bt_w(w) => self.bt_failed(w, fee),
            _ => {
                self.st.fees += fee;
                if arm == ArmK::Hm1 { self.hm1_failed(w, fee); }
                // dip69: an SCH window's setup / close: SCH's own per-day fee budget too
                if arm == ArmK::Sch { self.sch69_failed(w, fee, t); }
                // dip71: an LC window's setup / close: LC's own per-day fee budget too
                if arm == ArmK::Lc { self.lc71_failed(w, fee, t); }
                if let Some(rm) = self.rm.as_mut() { if rm.is_win(w) { rm.st.fees += fee; } }
                self.fee_add(t, fee);
            }
        }
    }

    /// a setup the sender registered: the quiet slot (the close waits for its deadline too), the account kept open from now (in `atas`:
    /// other arms see blocked_ata_open; the dip19 close path reads and closes it once no window is armed on it, no position holds it and
    /// every copy's deadline + 2 passed), the arm that pays its close, the RPC status poll
    pub(super) fn setup_reg63(&mut self, a: Att) {
        let Some(st) = a.sp.clone() else { return };
        // not one of the window's tries (its "attempts" / settle count): its deadline holds the window's settle and the account's close
        if let Some(w) = self.wins.get_mut(&a.w) { w.last_deadline = w.last_deadline.max(a.deadline); }
        let e = self.last_deadline.entry(a.mint).or_default(); *e = (*e).max(a.deadline);
        let q = self.quiet.entry(a.mint).or_default(); *q = (*q).max(a.deadline);
        self.atas.entry(a.mint).or_insert(Ata { st: AtaSt::Idle, not_before: None, min_slot: a.slot, reads: 0, closes: 0 });
        self.sp63.lean_mints.insert(a.mint, (a.w, st.arm));
        // dip68 PF2: a PF1 window's profile from its setup (its window end says whether it ran the PF2 recipe)
        if st.arm == ArmK::Pf1 { self.pf1_setup_sp(a.w, &st.sp); }
        self.sp63.setups.insert(a.sig, Setup { w: a.w, mint: a.mint, arm: st.arm, deadline: a.deadline, fee: fee_of(st.cu_limit, st.cu_price), tip: st.tip, done: false });
        self.sp63.st[0] += 1;
        self.order.push_back((a.deadline, a.sig, Instant::now()));
        self.exec(Cmd::Setup63 { w: a.w, sig: a.sig, deadline: a.deadline });
        self.atts.insert(a.sig, (a, false));
    }

    /// our tx executed OK on the feed: a setup's landing (nothing else of ours lands here without a pump event)
    pub(super) fn setup_seen63(&mut self, sig: &[u8; 64], slot: u64, idx: u64, t: u64) {
        let Some(s) = self.sp63.setups.get(sig).cloned() else { return };
        self.setup_landed63(sig, &s, Some((slot, true, String::new(), Some(idx))), "feed", t);
    }

    /// a setup's answer (feed or RPC; None = never seen by its deadline): its land record, its fee, the flip
    fn setup_landed63(&mut self, sig: &[u8; 64], s: &Setup, ans: Option<(u64, bool, String, Option<u64>)>, via: &'static str, t: u64) {
        if s.done { return; }
        if let Some(x) = self.sp63.setups.get_mut(sig) { x.done = true; }
        let Some((att, done)) = self.atts.get_mut(sig) else { return };
        *done = true;
        let att = att.clone();
        let (res, fee) = match &ans {
            Some((_, true, _, _)) => { self.sp63.st[1] += 1; ("ok", s.fee + s.tip) }
            Some((_, false, _, _)) => { self.sp63.st[2] += 1; ("failed", s.fee) }
            None => { self.sp63.st[3] += 1; ("unseen", 0) }
        };
        if fee > 0 { self.sp63.st[5] += fee; self.fee63(s.arm, s.w, fee, t); }
        let (slot, err, idx): (u64, String, Option<u64>) = ans.as_ref().map_or((0, String::new(), None), |r| (r.0, r.2.clone(), r.3));
        let mut j = serde_json::json!({"ev": "presend_attempt_land", "w": s.w, "n": 0, "mint": b58(&s.mint), "sig": bs58::encode(sig).into_string(), "path": att.path, "client": att.client,
            "res": res, "err": err, "fee": fee, "send_slot": att.slot, "deadline": att.deadline, "t_send": att.t_send, "kind": "setup", "via": via});
        if res != "unseen" { j["slot"] = slot.into(); j["idx"] = idx.into(); j["slots_after_send"] = (slot as i64 - att.slot as i64).into(); }
        if let Some(st) = &att.sp { st.put(&mut j); self.sh.sp63.cnt.add(&st.key(), C_LANDED, (res != "unseen") as u64); }
        self.rec(j);
        let cell = self.sh.sp63.lean.lock().unwrap_or_else(|e| e.into_inner()).get(&s.w).cloned();
        let live = self.wins.get(&s.w).is_some_and(|w| w.disarmed.is_none() && !w.filled);
        match res {
            // the feed saw it: every fill before it was seen first (one ordered stream): lean now. RPC: once the feed passed its slot
            "ok" if via == "feed" => self.flip63(s.w, *sig, slot, via),
            "ok" => self.sp63.flip.push((s.w, *sig, slot)),
            _ => {
                // dip68 PF2: a window whose setup went on 2 lanes keeps its state while its other setup is in flight or landed (one setup per
                // window, every dip63 profile: never, so exactly as before)
                if self.setup_other63(s.w, sig, cell.as_ref()) { return; }
                let lo = live && self.lean_only63(att.sp.as_deref());
                if let Some(c) = cell { c.st.store(LEAN_OFF, Ordering::Release); }
                if live { self.line(format!("  PRESEND LIVE SETUP {} w{} {res}: {}", b58(&s.mint), s.w, if lo { "the window sends nothing (lean_only)" } else { "the window's tries stay v3" })); }
            }
        }
    }

    /// dip68 PF2: the try's profile (by name in the snapshot in force) is "lean_only" (display only: the lines / the PF2 window end)
    pub(super) fn lean_only63(&self, st: Option<&SpTry>) -> bool {
        st.filter(|s| !s.base).is_some_and(|s| self.snap63().file.get(&s.sp).is_some_and(|p| p.lean_only))
    }

    /// dip68 PF2: another setup of window `w` (not `sig`) is in flight, waits for its flip, or already flipped the window lean
    fn setup_other63(&self, w: u64, sig: &[u8; 64], cell: Option<&Arc<LeanCell>>) -> bool {
        cell.is_some_and(|c| c.st.load(Ordering::Acquire) == LEAN_ON) || self.sp63.flip.iter().any(|f| f.0 == w)
            || self.sp63.setups.iter().any(|(k, x)| x.w == w && k != sig && !x.done)
    }

    /// the window's tries turn lean (a filled / ended window: nothing)
    fn flip63(&mut self, w: u64, sig: [u8; 64], slot: u64, via: &'static str) {
        let live = self.wins.get(&w).is_some_and(|x| x.disarmed.is_none() && !x.filled);
        let cell = self.sh.sp63.lean.lock().unwrap_or_else(|e| e.into_inner()).get(&w).cloned();
        if let (true, Some(c)) = (live, cell) {
            // dip68 PF2: a window already lean (its other setup flipped it): no second flip (one setup per window: never)
            if c.st.load(Ordering::Acquire) == LEAN_ON { return; }
            c.st.store(LEAN_ON, Ordering::Release);
            self.sp63.st[4] += 1;
            self.rec(serde_json::json!({"ev": "presend_live_setup_flip", "w": w, "sig": bs58::encode(sig).into_string(), "slot": slot, "via": via, "exec_slot": self.sp63.exec_slot,
                "t": arbx::feeds::clock::now_ns()}));
        }
    }

    /// the executed feed's slot (on_exec): the RPC-landed setups whose slot it passed flip now
    pub(super) fn exec_slot63(&mut self, slot: u64) {
        if slot <= self.sp63.exec_slot { return; }
        self.sp63.exec_slot = slot;
        // answered setups leave 64 slots after their deadline (a late repeat answer is then ignored as unknown)
        if !self.sp63.setups.is_empty() && slot % 16 == 0 { self.sp63.setups.retain(|_, s| !s.done || s.deadline + 64 > slot); }
        if self.sp63.flip.is_empty() { return; }
        let (due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.sp63.flip).into_iter().partition(|f| slot > f.2);
        self.sp63.flip = keep;
        for (w, sig, s) in due { self.flip63(w, sig, s, "rpc"); }
    }

    /// the RPC status poll's answer (Cmd::Setup63)
    pub(super) fn setup_polled63(&mut self, sig: [u8; 64], res: Option<(u64, bool, String)>) {
        let Some(s) = self.sp63.setups.get(&sig).cloned() else { return };
        if s.done { return; }
        let t = self.last_t.max(arbx::feeds::clock::now_ns());
        // an RPC "not seen" waits for the feed / the unseen sweep; a landed answer is the setup's result
        if let Some((slot, ok, err)) = res { self.setup_landed63(&sig, &s, Some((slot, ok, err, None)), "rpc", t); }
    }

    /// a failed executed tx of ours that is a setup (on_arrival): its result
    pub(super) fn setup_failed63(&mut self, sig: &[u8; 64], of: Option<arbx::feeds::OwnFail>, slot: u64, t: u64) -> bool {
        let Some(s) = self.sp63.setups.get(sig).cloned() else { return false };
        // a failed tx pays its fee (the feed's when known, else the one we signed for), never its tip (reverted)
        let (fee, err, idx) = of.map_or((s.fee, "?".to_string(), None), |f| (f.fee, f.err, Some(f.index)));
        let s2 = Setup { fee, tip: 0, ..s.clone() };
        self.setup_landed63(sig, &s2, Some((slot, false, err, idx)), "feed", t);
        true
    }

    /// the unseen sweep reached a setup (no feed / RPC answer by its deadline + 3 slots)
    pub(super) fn setup_unseen63(&mut self, sig: &[u8; 64]) -> bool {
        let Some(s) = self.sp63.setups.get(sig).cloned() else { return false };
        // already answered (done) or answered now as never seen
        if !s.done { self.setup_landed63(sig, &s, None, "sweep", self.last_t); }
        true
    }

    /// a lean window's account closed by us: the close's fee to the window's arm; closed by anyone: the mint leaves the lean list
    pub(super) fn closed63(&mut self, mint: &Pk, by_us: bool) {
        let Some((w, arm)) = self.sp63.lean_mints.remove(mint) else { return };
        if by_us {
            let fee = fee_of(CLOSE_CU, self.cfg.cu_price);
            self.sp63.st[6] += fee;
            self.fee63(arm, w, fee, self.last_t);
        }
    }

    /// a land record of a profile try: its fields, a lean try's own result, the landed count
    pub(super) fn land_rec63(&self, r: &mut serde_json::Value, l: &Land) {
        let Some(st) = &l.att.sp else { return };
        st.put(r);
        if let (Some(lr), false) = (st.lean.as_ref(), l.err.is_empty()) { r["lean_res"] = plean::classify(&l.err, lr).into(); }
        if l.res != "unseen" { self.sh.sp63.cnt.add(&st.key(), C_LANDED, 1); }
    }

    /// a lean try's result in the base vocabulary (on_arrival; every other try: `res` unchanged)
    pub(super) fn res63(att: &Att, err: &str, res: String) -> String {
        match att.sp.as_ref().and_then(|s| s.lean.as_ref()) { Some(lr) => lean_res(err, lr), None => res }
    }

    /// the send snapshot in force (a test's own, else the run's published one)
    pub(super) fn snap63(&self) -> Arc<SendState> { self.sh.sp63.over.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(sct::snapshot) }

    /// a fill's record: tx_behind / trig (a profile / A/B try, a window with its own trigger, and EVERY fill once a send profile file
    /// with profiles is loaded or any arm is off base; a run without any keeps dip62s's fill record exactly), the profile's fields, the
    /// fills count
    pub(super) fn fill63(&mut self, rec: &mut serde_json::Value, att: &Att, t: &pl::Trade) {
        let explicit = self.sp63.trig.get(&att.w).copied();
        if att.sp.is_none() && explicit.is_none() { let s = self.snap63(); if s.file.profiles.is_empty() && s.all_base() { return; } }
        let (tb, trig) = match self.tapes.get(&t.mint) {
            Some((tp, _)) => { let v: Vec<&pl::Trade> = tp.iter().collect(); tx_behind(&v, (t.s, t.i), att.sign_pos, att.lim, explicit) }
            None => tx_behind(&[], (t.s, t.i), att.sign_pos, att.lim, explicit),
        };
        rec["tx_behind"] = tb.map_or(serde_json::Value::Null, |x| x.into());
        rec["trig"] = trig.map_or(serde_json::Value::Null, |(s, i, src)| serde_json::json!({"slot": s, "idx": i, "src": src}));
        if let Some(st) = &att.sp { st.put(rec); self.sh.sp63.cnt.add(&st.key(), C_FILLS, 1); }
    }

    /// the status line's part ("" until a lean setup went out)
    pub(super) fn status63(&self) -> String {
        let s = &self.sp63.st;
        if s[0] == 0 { return String::new(); }
        format!(" | SEND63 setups {} ok {} failed {} unseen {} lean {} | setup fees {:.6} close fees {:.6} SOL", s[0], s[1], s[2], s[3], s[4], s[5] as f64 / 1e9, s[6] as f64 / 1e9)
    }
    /// run_end's part (None until a setup / a profile try)
    pub(super) fn json63(&self) -> Option<serde_json::Value> {
        let s = &self.sp63.st;
        (s[0] > 0 || !self.sh.sp63.cnt.is_empty()).then(|| serde_json::json!({"setups": s[0], "setup_ok": s[1], "setup_failed": s[2], "setup_unseen": s[3], "flips": s[4],
            "setup_fees": s[5], "close_fees": s[6], "per_arm": self.sh.sp63.cnt.json()}))
    }
}

/// THE RPC STATUS POLL of a setup (a run's Cmd::Setup63): every 100 ms until it is seen or the slot clock passes its deadline + 2
/// (8 s at most) -> Some((slot, ok, err)) / None
pub async fn setup_poll(rpc: &rpc::Rpc, sig: [u8; 64], deadline: u64) -> Option<(u64, bool, String)> {
    let t0 = Instant::now();
    let ss = [bs58::encode(&sig).into_string()];
    while t0.elapsed() < Duration::from_secs(8) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Ok(v) = call2(rpc, "getSignatureStatuses", serde_json::json!([ss, { "searchTransactionHistory": false }])).await {
            if let Some(x) = v["value"].get(0).filter(|x| !x.is_null()) {
                return Some((x["slot"].as_u64().unwrap_or(0), x["err"].is_null(), if x["err"].is_null() { String::new() } else { x["err"].to_string() }));
            }
        }
        let cur = send::tpu::SLOT.load(Ordering::Relaxed);
        if cur > deadline + 2 { break; }
    }
    None
}

#[cfg(test)]
#[path = "dip63_part2_tests.rs"]
mod dip63_part2_tests;
