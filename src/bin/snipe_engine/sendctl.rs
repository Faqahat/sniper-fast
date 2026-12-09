// ===================================================================================================================
// dip63 SEND PROFILE KEYS (owner OK 5 Dec 2026; DESIGN.md 6.1 / 6.2, INTERFACES.md 3 / 4): which send profile each arm uses, read
// from the ledger control file (--presend-live-ledger-control; re-read every ~10 s on its mtime) and the profile file it names
// (src/sendprof.rs parses and validates it; re-read on a path / mtime change, at most every ~10 s). This file PUBLISHES a snapshot
// (`Arc<SendState>`: the profile file + each arm's assignment) and `resolve`s an arm's profile for a window / mint. IN dip63 PART 1
// NOTHING READS THE SNAPSHOT: every arm sends on its dip62s path whatever the keys say (WIRED = false; the change lines say so).
//   "send_profiles": PATH            the profile file; absent /root/dip/send_profiles.json; a missing file = no profiles
//   "send_<arm>": "base" | NAME      arm in t2 rearm pd7 split devx hm1 mh1 bt wf1 pf1 regular lr1; absent / "base" = the arm's dip62s
//                                    path. A pre-send arm takes only "use": "presend" profiles, regular / lr1 only "reactive" ones
//   "send_<arm>_ab": [NAME, ...]     2..8 distinct names ("base" allowed): each window (pre-send: its window id; reactive: the mint)
//                                    takes cell ab_cell(key, n); "send_<arm>" is ignored while it is set
// A bad value: the old value stays + presend_live_ledger_mode {ok: false, key, err, dip63: true} + "PRESEND LIVE LEDGER MODES dip63:
// "<key>" REFUSED (<why>): the old value stays". A name not in the profile file (or of the wrong use) is refused the same way; it
// applies by itself once a later profile file has it (while the key still says so). A change: one presend_live_ledger_mode {ok: true,
// dip63: {..new}, was: {dip63: {..old}}} + one line.
// HELD (as lr1ctl.rs: a non-base value present at the run's FIRST read): the arm stays on base (record err "held" + a line) until the
// key reads absent / "base"; then the next value applies. A bad value does not release it.
// THE PROFILE FILE: a bad file keeps the old one ("SEND PROFILES REFUSED (<why>): the old profiles stay" + send_profiles {ok: false});
// so does a file that lacks a profile an arm uses now. A good one: "SEND PROFILES loaded: <n> profiles [a, b] id <hex8> (<path>)" +
// send_profiles {ok: true, id, names, path, profiles}.
// Nothing at all (no line, no record) without --presend-live-ledger-control.
// ===================================================================================================================
// dip63 PART 2 (WIRED): the pre-send sender (pslive.rs sender + pssend63.rs) resolves each window's profile ONCE when it first sees
// the window (resolve(.., arm, window id)); the reactive fire (dipmode.rs fire_exec) resolves per buy (resolve(.., regular | lr1, mint)).
// "send_wf1" takes only "base": WF1 builds its own transaction (its guard first with the watched-wallet slices, v1 / legacy format),
// so a profile could not shape it; a non-base value is REFUSED (the old value stays).
// dip63 PART 3 (the lean interlock, part 2's review): "send_lean_ok": true | false (absent = false). Until it is true every profile with
// shape "lean" (and with it the lean window's v3 + marker tries) is REFUSED for every arm ("... REFUSED (profile "x" has the lean shape
// ...)"), because the lean shape's on-chain checks are not simulated yet (PART1.md section 3); written false while a lean profile is in
// force, that arm goes back to base (the same REFUSED line says so) and the sender sends no more lean intent / setup on a window that
// resolved a lean profile earlier (the snapshot's lean_ok; not sent "sp_lean_off").
use super::pslive::ps55_mh1::Kv;
use super::*;
use arbx::sendprof::{self as sp, LaneInfo, Profile, ProfileFile, Use};
use std::collections::VecDeque;
use std::sync::RwLock;

/// the arms (the keys' order); regular and lr1 are the reactive ones
/// dip69: "sch" (the SCH arm) last: every other arm keeps its index
/// dip71: "lc" (the LEADCOPY arm) after it: every other arm keeps its index
pub const ARMS: [&str; 14] = ["t2", "rearm", "pd7", "split", "devx", "hm1", "mh1", "bt", "wf1", "pf1", "regular", "lr1", "sch", "lc"];
pub const NARMS: usize = 14;
pub const K_PROFILES: &str = "send_profiles";
/// dip63 part 3: the lean interlock key
pub const K_LEAN_OK: &str = "send_lean_ok";
pub const PROFILES_DEF: &str = "/root/dip/send_profiles.json";
pub const AB_MIN: usize = 2;
pub const AB_MAX: usize = 8;
/// dip63 part 2: the senders read the snapshot (pre-send windows at their first sight, reactive buys per fire)
pub const WIRED: bool = true;
const HIST: usize = 20;

#[allow(dead_code)]
pub fn arm_ix(name: &str) -> Option<usize> { ARMS.iter().position(|a| *a == name) }

/// dip63 part 2: an arm as the senders name it (ARMS' order). A new pre-send arm kind picks its profile with
/// `resolve(&snap, ArmK::Pf1, &window_id.to_le_bytes())` like the others (pssend63::arm_k maps a window to its ArmK)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ArmK { T2 = 0, Rearm = 1, Pd7 = 2, Split = 3, Devx = 4, Hm1 = 5, Mh1 = 6, Bt = 7, Wf1 = 8, Pf1 = 9, Regular = 10, Lr1 = 11, Sch = 12, Lc = 13 }
impl ArmK {
    pub const ALL: [ArmK; NARMS] = [ArmK::T2, ArmK::Rearm, ArmK::Pd7, ArmK::Split, ArmK::Devx, ArmK::Hm1, ArmK::Mh1, ArmK::Bt, ArmK::Wf1, ArmK::Pf1, ArmK::Regular, ArmK::Lr1, ArmK::Sch, ArmK::Lc];
    pub fn name(self) -> &'static str { ARMS[self as usize] }
    pub fn of(i: usize) -> Option<ArmK> { ArmK::ALL.get(i).copied() }
}
impl From<ArmK> for usize { fn from(a: ArmK) -> usize { a as usize } }
/// regular and lr1 take reactive profiles; every other arm pre-send ones
pub fn reactive(arm: usize) -> bool { ARMS[arm] == "regular" || ARMS[arm] == "lr1" }
pub fn key_one(arm: usize) -> String { format!("send_{}", ARMS[arm]) }
pub fn key_ab(arm: usize) -> String { format!("send_{}_ab", ARMS[arm]) }

/// an arm's assignment: its dip62s path, one profile, or an A/B over names ("base" allowed in the list)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Assign { Base, One(String), Ab(Vec<String>) }
impl Assign {
    pub fn json(&self) -> serde_json::Value {
        match self { Assign::Base => sp::BASE.into(), Assign::One(n) => n.clone().into(), Assign::Ab(v) => serde_json::json!({"ab": v}) }
    }
    pub fn desc(&self) -> String {
        match self { Assign::Base => sp::BASE.to_string(), Assign::One(n) => n.clone(), Assign::Ab(v) => format!("A/B [{}]", v.join(", ")) }
    }
    /// the profile names it uses (not "base")
    pub fn names(&self) -> Vec<&str> {
        match self { Assign::Base => Vec::new(), Assign::One(n) => vec![n.as_str()], Assign::Ab(v) => v.iter().map(String::as_str).filter(|n| *n != sp::BASE).collect() }
    }
}

/// THE SNAPSHOT the senders will read: the profile file in force and each arm's assignment (every name in it is in `file`)
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct SendState { pub file: Arc<ProfileFile>, pub path: String, pub assign: [Assign; NARMS], pub version: u64,
    /// dip63 part 3: "send_lean_ok" in force (false: no lean profile is assigned, and the sender sends no lean intent / setup)
    pub lean_ok: bool }
impl SendState {
    pub fn base() -> SendState { SendState { file: Arc::new(ProfileFile::empty()), path: PROFILES_DEF.into(), assign: std::array::from_fn(|_| Assign::Base), version: 0, lean_ok: false }
    }
    pub fn all_base(&self) -> bool { self.assign.iter().all(|a| *a == Assign::Base) }
}

/// arm `arm`'s profile for the window / mint `key` (pre-send: the window id's bytes; reactive: the mint): None = base (the arm's dip62s
/// path); Some((profile, cell)): cell = the A/B cell (None: a single profile)
pub fn resolve(s: &SendState, arm: impl Into<usize>, key: &[u8]) -> Option<(Arc<Profile>, Option<usize>)> {
    match &s.assign[arm.into()] {
        Assign::Base => None,
        Assign::One(n) => s.file.get(n).cloned().map(|p| (p, None)),
        Assign::Ab(v) => { let c = sp::ab_cell(key, v.len()); if v[c] == sp::BASE { None } else { s.file.get(&v[c]).cloned().map(|p| (p, Some(c))) } }
    }
}
/// the A/B cell of `key` for arm `arm` (also when that cell is "base"; None: no A/B on the arm) — for the records of base cells
pub fn cell_of(s: &SendState, arm: impl Into<usize>, key: &[u8]) -> Option<usize> {
    match &s.assign[arm.into()] { Assign::Ab(v) => Some(sp::ab_cell(key, v.len())), _ => None }
}

// ---- dip63 part 2: a REACTIVE buy's profile (dipmode fire_exec) ---------------------------------------------------------------------
/// a reactive buy's send profile: Some(prof) with its fan (the profile's lanes in its order, every one built), or a base A/B cell (prof
/// None: the buy is today's, its records carry the cell)
#[derive(Clone)]
pub struct React63 { pub arm: ArmK, pub prof: Option<Arc<Profile>>, pub cell: Option<usize>, pub file: u64, pub fan: Option<Vec<Arc<send::Path>>> }
impl React63 {
    pub fn key(&self) -> String { super::pslive::pssend63::cnt_key(self.arm, self.prof.as_ref().map_or(sp::BASE, |p| p.name.as_str()), self.cell) }
    /// the fire record's fields (INTERFACES 4; a base cell: sp + sp_cell), counted as a try; remembered for the buy's landing record
    pub fn fire(&self, fj: &mut serde_json::Value, lanes: &[String], tips: &[(Pk, u64)], mint: Pk) {
        let mut j = serde_json::json!({"sp": self.prof.as_ref().map_or(sp::BASE, |p| p.name.as_str()), "sp_cell": self.cell});
        if let Some(p) = &self.prof {
            j["sp_file"] = format!("{:016x}", self.file).into();
            j["intent"] = 0.into(); j["copy"] = 0.into(); j["shape"] = "v3".into(); j["cu_limit"] = p.cu_limit.into(); j["cu_price"] = p.copy_price(0, 0).into();
            j["tip"] = tips.iter().map(|t| t.1).sum::<u64>().into(); j["tip_acct"] = tips.first().map_or(serde_json::Value::Null, |t| b58(&t.0).into());
            j["tip_accts"] = tips.iter().map(|t| serde_json::json!([b58(&t.0), t.1])).collect::<Vec<_>>().into(); j["lane"] = lanes.join("+").into();
        }
        if let serde_json::Value::Object(m) = &j { for (k, v) in m { fj[k] = v.clone(); } }
        let key = self.key();
        super::pslive::pssend63::CNT.add(&key, super::pslive::pssend63::C_TRIES, 1);
        super::pslive::pssend63::react_note(mint, key, j);
    }
}
/// THE REACTIVE RESOLVE (pure but for `paths`): arm `arm`'s profile for `mint` in snapshot `s`. None = base (today's buy; no A/B)
pub fn reactive_in(s: &SendState, arm: ArmK, mint: &Pk, paths: &[Arc<send::Path>]) -> Option<React63> {
    if s.all_base() { return None; }
    match resolve(s, arm, mint) {
        Some((p, cell)) => {
            // every lane built (the file was checked against the run's built lanes; a missing one: today's buy, never a part fan)
            let fan: Option<Vec<Arc<send::Path>>> = p.lanes.iter().map(|l| paths.iter().find(|x| x.name == l.lane).cloned()).collect();
            fan.map(|f| React63 { arm, prof: Some(p), cell, file: s.file.id, fan: Some(f) })
        }
        None => cell_of(s, arm, mint).map(|c| React63 { arm, prof: None, cell: Some(c), file: s.file.id, fan: None }),
    }
}
/// dip72: a "probe_only" profile serves LR1 PROBES only (a buy that can never fill): for any other buy (`probe` false) the profile is
/// dropped (the buy goes on the arm's base path) and its name returned for the fire record
pub fn probe_only_gate(sp: Option<React63>, probe: bool) -> (Option<React63>, Option<String>) {
    match sp {
        Some(s) if !probe && s.prof.as_ref().is_some_and(|p| p.probe_only) => { let n = s.prof.as_ref().map(|p| p.name.clone()); (None, n) }
        x => (x, None),
    }
}
/// a run's: the published snapshot, the built paths
pub fn reactive_for(arm: ArmK, mint: &Pk) -> Option<React63> {
    if SNAP_VER.load(Ordering::Acquire) == 0 { return None; }
    let s = snapshot();
    if s.all_base() { return None; }
    reactive_in(&s, arm, mint, ALL_PATHS.get().map_or(&[][..], |p| &p.list[..]))
}

// ---- the snapshot a run publishes (one lock-free version load per try for a reader that caches it) ------------------------------
static SNAP: std::sync::LazyLock<RwLock<Arc<SendState>>> = std::sync::LazyLock::new(|| RwLock::new(Arc::new(SendState::base())));
/// bumped at every publish (a reader re-reads `snapshot()` only when it moved)
pub static SNAP_VER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn snapshot() -> Arc<SendState> { SNAP.read().unwrap_or_else(|e| e.into_inner()).clone() }
fn publish(s: Arc<SendState>) {
    *SNAP.write().unwrap_or_else(|e| e.into_inner()) = s;
    SNAP_VER.fetch_add(1, Ordering::Release);
}

// ---- the keys ----------------------------------------------------------------------------------------------------------------------
#[derive(Debug, PartialEq)]
pub struct Ctl { pub path: Kv<String>, pub one: Vec<Kv<String>>, pub ab: Vec<Kv<Vec<String>>>, pub lean_ok: Kv<bool>, pub errs: Vec<(String, String)>, pub any: bool }

fn name_or_base(s: &str) -> bool { s == sp::BASE || sp::name_ok(s) }
/// the control file's send keys (pure). Err: not a JSON object (nothing changes)
pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let get = |k: &str| o.get(k).filter(|x| !x.is_null());
    let mut errs = Vec::new();
    let path = match get(K_PROFILES) {
        None => Kv::Absent,
        Some(x) => match x.as_str().map(str::trim).filter(|s| !s.is_empty()) { Some(s) => Kv::Val(s.to_string()), None => { errs.push((K_PROFILES.to_string(), format!("\"{K_PROFILES}\": {x} (a file path)"))); Kv::Bad } },
    };
    let lean_ok = match get(K_LEAN_OK) {
        None => Kv::Absent,
        Some(x) => match x.as_bool() { Some(b) => Kv::Val(b), None => { errs.push((K_LEAN_OK.to_string(), format!("\"{K_LEAN_OK}\": {x} (true | false)"))); Kv::Bad } },
    };
    let mut one = Vec::with_capacity(NARMS);
    let mut ab = Vec::with_capacity(NARMS);
    for i in 0..NARMS {
        let (k1, k2) = (key_one(i), key_ab(i));
        one.push(match get(&k1) {
            None => Kv::Absent,
            Some(x) => match x.as_str().map(str::trim).filter(|s| name_or_base(s)) {
                Some(s) => Kv::Val(s.to_string()),
                None => { errs.push((k1.clone(), format!("\"{k1}\": {x} (\"base\" or a profile name: [a-z0-9_], 1..{} characters)", sp::NAME_MAX))); Kv::Bad }
            },
        });
        ab.push(match get(&k2) {
            None => Kv::Absent,
            Some(x) => {
                let l: Option<Vec<String>> = x.as_array().and_then(|a| a.iter().map(|e| e.as_str().map(str::trim).filter(|s| name_or_base(s)).map(String::from)).collect());
                match l {
                    Some(l) if (AB_MIN..=AB_MAX).contains(&l.len()) && l.iter().enumerate().all(|(j, n)| !l[..j].contains(n)) => Kv::Val(l),
                    _ => { errs.push((k2.clone(), format!("\"{k2}\": {x} (a list of {AB_MIN}..{AB_MAX} distinct names, \"base\" allowed)"))); Kv::Bad }
                }
            }
        });
    }
    let any = get(K_PROFILES).is_some() || get(K_LEAN_OK).is_some() || (0..NARMS).any(|i| get(&key_one(i)).is_some() || get(&key_ab(i)).is_some());
    Ok(Ctl { path, one, ab, lean_ok, errs, any })
}

/// one output: a record for the dip log and a line for the terminal
#[derive(Debug, Clone)]
pub struct Out { pub rec: serde_json::Value, pub line: String }

/// the profile file as read: missing (no profiles), unreadable, or its bytes
pub enum FileRead { Missing, Err(String), Bytes(Vec<u8>) }

/// the keys' state (dipmode's; idle without the control file)
pub struct SendCtl {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    first_done: bool,
    /// the run's [[send]] lanes (enabled = enabled in the TOML AND built; "-ps" = pre-send)
    pub lanes: Vec<LaneInfo>,
    /// the profile file path in force and the file in force
    pub path: String,
    pub file: Arc<ProfileFile>,
    /// the path + mtime last read (good or refused: a refused file is not read again until it changes)
    file_at: Option<(String, Option<std::time::SystemTime>)>,
    /// a good file refused because an arm uses a profile it lacks: tried again whenever a key or the file changes
    pending: Option<(ProfileFile, String)>,
    pending_why: Option<String>,
    pub file_err: Option<String>,
    /// what the keys ask for (after the hold) and what is in force (None = base)
    want_one: [Option<String>; NARMS], want_ab: [Option<Vec<String>>; NARMS],
    pub one: [Option<String>; NARMS], pub ab: [Option<Vec<String>>; NARMS],
    pub held_one: [bool; NARMS], pub held_ab: [bool; NARMS],
    /// a send key was in the control file (from then on the status line / run_end carry the block)
    pub used: bool,
    /// dip63 part 3: "send_lean_ok" in force, and what an ABSENT key means (false in a run; the assignment tests set true)
    pub lean_ok: bool, pub lean_default: bool,
    pub loads: u64, pub file_errors: u64, pub ctl_changes: u64, pub ctl_errors: u64,
    pub hist: VecDeque<String>,
    pub snap: Arc<SendState>,
    /// a run publishes the snapshot for the senders (tests: false)
    global: bool,
}

impl SendCtl {
    pub fn new(ctl: Option<String>, lanes: Vec<LaneInfo>, global: bool) -> SendCtl {
        SendCtl { ctl: ctl.map(|p| (p, None, Instant::now())), first_done: false, lanes, path: PROFILES_DEF.into(), file: Arc::new(ProfileFile::empty()), file_at: None, pending: None,
            pending_why: None, file_err: None, want_one: Default::default(), want_ab: Default::default(), one: Default::default(), ab: Default::default(), held_one: [false; NARMS],
            held_ab: [false; NARMS], used: false, lean_ok: false, lean_default: false, loads: 0, file_errors: 0, ctl_changes: 0, ctl_errors: 0, hist: VecDeque::new(), snap: Arc::new(SendState::base()), global }
    }

    /// the run's lanes from its [[send]] entries: enabled = enabled in the TOML and built (`built(name)`); "-ps" names are pre-send
    pub fn lanes_of(sends: &[arbx::config::SendPath], built: impl Fn(&str) -> bool) -> Vec<LaneInfo> {
        sends.iter().map(|s| LaneInfo::of_kind(&s.name, s.enabled && built(&s.name), s.kind.min_tip(), &kind_name(s.kind))).collect()
    }

    /// an arm's assignment in force
    pub fn assign(&self, arm: usize) -> Assign {
        match (&self.ab[arm], &self.one[arm]) { (Some(v), _) => Assign::Ab(v.clone()), (None, Some(n)) => Assign::One(n.clone()), (None, None) => Assign::Base }
    }

    /// every key's value in force (the change records' order)
    pub fn state(&self) -> Vec<(String, serde_json::Value)> {
        let mut v = vec![(K_PROFILES.to_string(), self.path.clone().into()), (K_LEAN_OK.to_string(), self.lean_ok.into())];
        for i in 0..NARMS {
            v.push((key_one(i), self.one[i].clone().unwrap_or_else(|| sp::BASE.into()).into()));
            v.push((key_ab(i), self.ab[i].clone().map_or(serde_json::Value::Null, |l| l.into())));
        }
        v
    }

    /// the control file every ~10 s on its mtime (`force`: now), the profile file on its path / mtime
    pub fn check(&mut self, force: bool) -> Vec<Out> {
        let Some((path, mt0, at)) = self.ctl.clone() else { return Vec::new() };
        if !force && at.elapsed() < Duration::from_secs(10) { return Vec::new(); }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.ctl.as_mut() { c.2 = Instant::now(); }
        let got = if force || mt != mt0 {
            if let Some(c) = self.ctl.as_mut() { c.1 = mt; }
            Some(match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) })
        } else { None };
        self.tick(got, &path, &mut |p: &str| {
            let mt = std::fs::metadata(p).and_then(|m| m.modified()).ok();
            (mt, move |p: &str| match std::fs::read(p) { Ok(b) => FileRead::Bytes(b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => FileRead::Missing, Err(e) => FileRead::Err(format!("read: {e}")) })
        })
    }

    /// one round: the keys (`got`: the control file's, None = unchanged), the profile file (`stat(path)` = its mtime and a reader)
    pub fn tick<R: FnOnce(&str) -> FileRead>(&mut self, got: Option<std::result::Result<Ctl, String>>, ctl_path: &str, stat: &mut dyn FnMut(&str) -> (Option<std::time::SystemTime>, R)) -> Vec<Out> {
        let mut out = Vec::new();
        let now = arbx::feeds::clock::now_ns();
        let was = self.state();
        let was_assign: Vec<Assign> = (0..NARMS).map(|i| self.assign(i)).collect();
        let was_id = self.file.id;
        let keys_read = matches!(got, Some(Ok(_)));
        if let Some(Ok(c)) = got {
            let first = !self.first_done;
            self.first_done = true;
            if c.any { self.used = true; }
            for (k, e) in &c.errs {
                self.ctl_errors += 1;
                out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": ctl_path, "dip63": true, "t": now}),
                    line: format!("  PRESEND LIVE LEDGER MODES dip63: \"{k}\" REFUSED ({e}): the old value stays") });
            }
            self.path = match &c.path { Kv::Absent => PROFILES_DEF.into(), Kv::Val(p) => p.clone(), Kv::Bad => self.path.clone() };
            self.lean_ok = match c.lean_ok { Kv::Absent => self.lean_default, Kv::Val(b) => b, Kv::Bad => self.lean_ok };
            for i in 0..NARMS {
                // the hold (as lr1ctl's): a non-base value at the first read stays base until the key reads absent / "base"
                match &c.one[i] {
                    Kv::Val(n) if n != sp::BASE => {
                        if first { self.held_one[i] = true; out.push(held_out(&key_one(i), &format!("\"{n}\""), ctl_path, now)); }
                        self.want_one[i] = if self.held_one[i] { None } else { Some(n.clone()) };
                    }
                    Kv::Bad => {}
                    _ => { self.held_one[i] = false; self.want_one[i] = None; }
                }
                match &c.ab[i] {
                    Kv::Val(l) => {
                        if first { self.held_ab[i] = true; out.push(held_out(&key_ab(i), &serde_json::json!(l).to_string(), ctl_path, now)); }
                        self.want_ab[i] = if self.held_ab[i] { None } else { Some(l.clone()) };
                    }
                    Kv::Bad => {}
                    Kv::Absent => { self.held_ab[i] = false; self.want_ab[i] = None; }
                }
            }
        }
        // the profile file: read when its path or mtime moved (a refused one is not read again until it changes)
        let path = self.path.clone();
        let (mt, reader) = stat(&path);
        let mut file_changed = false;
        if self.file_at.as_ref() != Some(&(path.clone(), mt)) {
            self.file_at = Some((path.clone(), mt));
            let parsed = match reader(&path) {
                FileRead::Missing => Ok(ProfileFile::empty()),
                FileRead::Err(e) => Err(e),
                FileRead::Bytes(b) => sp::parse(&b, &self.lanes),
            };
            match parsed {
                Ok(f) => { self.pending = Some((f, path.clone())); self.pending_why = None; file_changed = true; }
                Err(e) => {
                    self.pending = None; self.file_errors += 1; self.file_err = Some(e.clone());
                    out.push(file_refused(&e, &path, self.file.id, now));
                }
            }
        }
        // the assignments: against a new good file first (installed unless an arm would be left on a profile it lacks), else the old one
        let mut refusals: Vec<(String, String)> = Vec::new();
        let mut installed = false;
        if let Some((f, p)) = self.pending.take() {
            let (one, ab, rf) = self.settle(&f);
            let missing: Vec<String> = (0..NARMS).flat_map(|i| {
                let a = match (&ab[i], &one[i]) { (Some(v), _) => Assign::Ab(v.clone()), (None, Some(n)) => Assign::One(n.clone()), _ => Assign::Base };
                a.names().into_iter().filter(|n| f.get(n).is_none()).map(|n| format!("\"{n}\" (send_{})", ARMS[i])).collect::<Vec<_>>()
            }).collect();
            if missing.is_empty() {
                self.file = Arc::new(f); self.one = one; self.ab = ab; refusals = rf; installed = true; self.loads += 1; self.file_err = None;
                let names = self.file.names();
                let profs: serde_json::Map<String, serde_json::Value> = self.file.profiles.iter().map(|(k, v)| (k.clone(), v.json())).collect();
                out.push(Out { rec: serde_json::json!({"ev": "send_profiles", "ok": true, "id": self.file.id_hex(), "names": names, "path": p, "profiles": profs, "t": now}),
                    line: format!("  SEND PROFILES loaded: {} profiles [{}] id {} ({p})", names.len(), names.join(", "), &self.file.id_hex()[..8]) });
            } else {
                let why = format!("profile(s) {} in use now are not in it: change those keys first", missing.join(", "));
                if self.pending_why.as_deref() != Some(why.as_str()) { self.file_errors += 1; self.file_err = Some(why.clone()); out.push(file_refused(&why, &p, self.file.id, now)); }
                self.pending_why = Some(why);
                self.pending = Some((f, p));
            }
        }
        if !installed && (keys_read || file_changed) {
            let f = self.file.clone();
            let (one, ab, rf) = self.settle(&f);
            self.one = one; self.ab = ab; refusals = rf;
        }
        // a refused key is said when the control file was read (a later profile file that has the name applies it by itself)
        if keys_read {
            for (k, e) in refusals {
                self.ctl_errors += 1;
                out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": k, "err": e, "path": ctl_path, "dip63": true, "t": now}),
                    line: format!("  PRESEND LIVE LEDGER MODES dip63: \"{k}\" REFUSED ({e}): the old value stays") });
            }
        }
        // the change record and line
        let now_s = self.state();
        let ch: Vec<usize> = (0..now_s.len()).filter(|i| was[*i].1 != now_s[*i].1).collect();
        if !ch.is_empty() {
            self.ctl_changes += 1;
            let obj = |s: &[(String, serde_json::Value)]| serde_json::Value::Object(ch.iter().map(|i| (s[*i].0.clone(), s[*i].1.clone())).collect());
            let what = ch.iter().map(|i| format!("{} {} -> {}", was[*i].0, was[*i].1, now_s[*i].1)).collect::<Vec<_>>().join(", ");
            let arms: Vec<String> = (0..NARMS).filter(|i| self.assign(*i) != was_assign[*i]).map(|i| format!("{} {}", ARMS[i], self.assign_desc(i))).collect();
            self.note_hist(&what);
            out.push(Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": true, "dip63": obj(&now_s), "was": {"dip63": obj(&was)}, "path": ctl_path, "t": now}),
                line: format!("  PRESEND LIVE LEDGER MODES dip63: {what} ({ctl_path}){}{}", if arms.is_empty() { String::new() } else { format!(" | {}", arms.join("; ")) },
                    if arms.is_empty() { "" } else if WIRED { " [LIVE: a pre-send window takes its profile when the sender first sees it and keeps it to its end; a reactive buy takes it at its fire]" }
                    else { " [dip63 part 1: no sender reads the profiles yet: every arm still sends on its dip62s path]" }) });
        }
        // the snapshot (only when it moved)
        let moved = self.file.id != was_id || installed || (0..NARMS).any(|i| self.assign(i) != was_assign[i]) || self.lean_ok != self.snap.lean_ok;
        if moved {
            let s = Arc::new(SendState { file: self.file.clone(), path: self.path.clone(), assign: std::array::from_fn(|i| self.assign(i)), version: self.snap.version + 1, lean_ok: self.lean_ok });
            self.snap = s.clone();
            if self.global { publish(s); }
        }
        out
    }

    /// what the keys ask for, against profile file `f`: a name `f` lacks (or of the wrong use) is refused and the value in force stays
    #[allow(clippy::type_complexity)]
    fn settle(&self, f: &ProfileFile) -> ([Option<String>; NARMS], [Option<Vec<String>>; NARMS], Vec<(String, String)>) {
        let mut rf = Vec::new();
        let ok = |i: usize, n: &str| -> std::result::Result<(), String> {
            if n == sp::BASE { return Ok(()); }
            if i == ArmK::Wf1 as usize { return Err(format!("WF1 builds its own transaction (its guard first with the watched-wallet slices, v1 / legacy format): dip63 gives WF1 no send profile; send_wf1 takes only \"base\" (not \"{n}\")")); }
            let Some(p) = f.get(n) else { return Err(format!("no profile \"{n}\" in the profile file {} (id {})", self.path, &f.id_hex()[..8])) };
            let want = if reactive(i) { Use::Reactive } else { Use::Presend };
            if p.use_ != want { return Err(format!("profile \"{n}\" is a {} profile; send_{} takes {} profiles", p.use_.s(), ARMS[i], want.s())); }
            // dip63 part 3: THE LEAN INTERLOCK
            if p.shape == sp::Shape::Lean && !self.lean_ok { return Err(lean_refused(n)); }
            Ok(())
        };
        let mut one = self.one.clone();
        let mut ab = self.ab.clone();
        for i in 0..NARMS {
            match &self.want_one[i] {
                None => one[i] = None,
                Some(n) => match ok(i, n) { Ok(()) => one[i] = Some(n.clone()), Err(e) => rf.push((key_one(i), e)) },
            }
            match &self.want_ab[i] {
                None => ab[i] = None,
                Some(l) => match l.iter().try_for_each(|n| ok(i, n)) { Ok(()) => ab[i] = Some(l.clone()), Err(e) => rf.push((key_ab(i), e)) },
            }
            // a lean profile left in force while send_lean_ok is not true: that arm goes back to base (never "the old value stays")
            if !self.lean_ok {
                let lean = |n: &str| f.get(n).is_some_and(|p| p.shape == sp::Shape::Lean);
                if one[i].as_deref().is_some_and(lean) { let n = one[i].take().unwrap_or_default(); rf.push((key_one(i), format!("{}; send_{} is on base now", lean_refused(&n), ARMS[i]))); }
                if ab[i].as_ref().is_some_and(|v| v.iter().any(|n| lean(n))) { ab[i] = None; rf.push((key_ab(i), format!("{}; send_{}_ab is off (base) now", lean_refused("lean"), ARMS[i]))); }
            }
        }
        rf.dedup();
        (one, ab, rf)
    }

    fn assign_desc(&self, i: usize) -> String {
        let a = self.assign(i);
        let one = |n: &str| self.file.get(n).map_or(n.to_string(), |p| format!("{n} ({}, k {} = {}x{}, {} lane(s))", p.shape.s(), p.k(), p.intents, p.copies, p.lanes.len()));
        match &a { Assign::Base => "base (its dip62s path)".into(), Assign::One(n) => one(n), Assign::Ab(v) => format!("A/B [{}]", v.iter().map(|n| one(n)).collect::<Vec<_>>().join(", ")) }
    }

    fn note_hist(&mut self, what: &str) {
        let s = arbx::feeds::clock::now_ns() / 1_000_000_000;
        self.hist.push_back(format!("{:02}:{:02}:{:02}Z {what}", (s / 3600) % 24, (s / 60) % 60, s % 60));
        while self.hist.len() > HIST { self.hist.pop_front(); }
    }

    /// the 60 s status line's part ("" until a send key was in the control file or a profile file loaded profiles)
    pub fn line(&self) -> String {
        if !self.used && self.file.profiles.is_empty() { return String::new(); }
        let arms: Vec<String> = (0..NARMS).filter(|i| self.assign(*i) != Assign::Base).map(|i| format!("{} {}", ARMS[i], self.assign(i).desc())).collect();
        let held: Vec<&str> = (0..NARMS).filter(|i| self.held_one[*i] || self.held_ab[*i]).map(|i| ARMS[i]).collect();
        format!(" | SEND dip63: profiles {} id {}{} | arms {}{}{}", self.file.profiles.len(), &self.file.id_hex()[..8], self.file_err.as_ref().map(|e| format!(" (last file REFUSED: {e})")).unwrap_or_default(),
            if arms.is_empty() { "all base".to_string() } else { arms.join(", ") }, if held.is_empty() { String::new() } else { format!(" | HELD {}", held.join(", ")) },
            if WIRED { "" } else { " (not wired: dip63 part 1)" }) + &cnt_part()
    }
    /// run_end's part (None until a send key was in the control file or profiles were loaded)
    pub fn json(&self) -> Option<serde_json::Value> {
        (self.used || !self.file.profiles.is_empty()).then(|| serde_json::json!({"path": self.path, "id": self.file.id_hex(), "names": self.file.names(),
            "assign": serde_json::Value::Object((0..NARMS).map(|i| (ARMS[i].to_string(), self.assign(i).json())).collect()),
            "held": (0..NARMS).filter(|i| self.held_one[*i] || self.held_ab[*i]).map(|i| ARMS[i]).collect::<Vec<_>>(), "loads": self.loads, "file_errors": self.file_errors,
            "file_err": self.file_err, "lean_ok": self.lean_ok, "ctl_changes": self.ctl_changes, "ctl_errors": self.ctl_errors, "hist": self.hist, "wired": WIRED,
            "counts": super::pslive::pssend63::CNT.json()}))
    }
}

/// dip63 part 2: the run's per arm x profile / cell counts (pre-send tries and reactive fires; "" before any)
fn cnt_part() -> String {
    let c = &super::pslive::pssend63::CNT;
    if c.is_empty() { String::new() } else { format!(" | tries/rate_skip/landed/fills {}", c.line()) }
}

/// a [[send]] kind's TOML name ("helius", "jito-bundle", "0slot", ...)
pub fn kind_name(k: arbx::config::SendKind) -> String { serde_json::to_value(k).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default() }

/// the lean interlock's refusal text
pub fn lean_refused(n: &str) -> String {
    format!("profile \"{n}\" has the lean shape: lean profiles are refused until \"{K_LEAN_OK}\": true (the lean shape's on-chain checks are not simulated yet: PART1.md section 3)")
}

fn held_out(key: &str, val: &str, path: &str, now: u64) -> Out {
    Out { rec: serde_json::json!({"ev": "presend_live_ledger_mode", "ok": false, "key": key, "err": "held", "kept": sp::BASE, "path": path, "dip63": true, "t": now}),
          line: format!("  PRESEND LIVE LEDGER MODES dip63: \"{key}\" is HELD (present at the first read): {val} stays on base until the key reads \"base\" (or is removed), then is written again") }
}
fn file_refused(why: &str, path: &str, kept: u64, now: u64) -> Out {
    Out { rec: serde_json::json!({"ev": "send_profiles", "ok": false, "err": why, "path": path, "kept": format!("{kept:016x}"), "t": now}),
          line: format!("  SEND PROFILES REFUSED ({why}): the old profiles stay") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lanes() -> Vec<LaneInfo> {
        vec![LaneInfo::of("flashblock-ps", true, 100_000), LaneInfo::of("speedlanding-ps", true, 1_000_000), LaneInfo::of("bolt-ps", true, 1_000_000), LaneInfo::of("staked-rpc", true, 0),
             LaneInfo::of("nozomi", true, 1_000_000), LaneInfo::of("helius-swqos", true, 5_000)]
    }
    const FILE1: &str = r#"{"send_profiles": 1, "profiles": {
        "lean12": {"shape": "lean", "cu_limit": 60000, "cu_price": {"fixed": 90000}, "intents": 12, "copies": 1,
                   "lanes": [{"lane": "flashblock-ps", "w": 2}, {"lane": "speedlanding-ps", "w": 2}, {"lane": "bolt-ps", "w": 1}], "deadline_slots": 1, "max_per_sec": 40},
        "pf1_base": {"cu_limit": 110000, "cu_price": {"fixed": 50000}, "intents": 12, "copies": 1,
                   "lanes": [{"lane": "flashblock-ps", "w": 1}, {"lane": "speedlanding-ps", "w": 1}, {"lane": "bolt-ps", "w": 1}], "deadline_slots": 1, "max_per_sec": 40},
        "react1": {"use": "reactive", "cu_limit": 120000, "cu_price": {"fixed": 3000000}, "intents": 1, "copies": 1,
                   "lanes": [{"lane": "nozomi", "w": 1}, {"lane": "helius-swqos", "w": 1}], "deadline_slots": 1, "max_per_sec": 10}}}"#;

    /// a SendCtl on an in-memory profile file: `file` = the bytes now (None = missing), `mt` = its "mtime" (moves = re-read)
    struct T { s: SendCtl, file: Option<String>, mt: u64, outs: Vec<Out> }
    impl T {
        /// dip63 part 3: an absent "send_lean_ok" reads true here (these tests are about the assignments; the lean interlock has its
        /// own test, sendctl_lean_interlock, with the run's default false)
        fn new() -> T { let mut s = SendCtl::new(Some("ctl.json".into()), lanes(), false); s.lean_default = true; s.lean_ok = true; T { s, file: Some(FILE1.into()), mt: 1, outs: Vec::new() } }
        fn keys(&mut self, j: &str) -> Vec<Out> { self.round(Some(ctl_parse(j.as_bytes()))) }
        fn round(&mut self, got: Option<std::result::Result<Ctl, String>>) -> Vec<Out> {
            let (file, mt) = (self.file.clone(), self.mt);
            let o = self.s.tick(got, "ctl.json", &mut |_p: &str| {
                let f = file.clone();
                (Some(std::time::UNIX_EPOCH + Duration::from_secs(mt)), move |_p: &str| match f { Some(x) => FileRead::Bytes(x.into_bytes()), None => FileRead::Missing })
            });
            self.outs.extend(o.clone());
            o
        }
        fn set_file(&mut self, f: Option<&str>) { self.file = f.map(String::from); self.mt += 1; }
        fn lines(o: &[Out]) -> Vec<String> { o.iter().map(|x| x.line.clone()).collect() }
    }

    /// dip63 part 3: THE LEAN INTERLOCK: until "send_lean_ok" is true a lean profile is refused for every arm (single and A/B); written
    /// false while one is in force, that arm goes back to base; v3 profiles never need it; the snapshot carries it for the sender
    #[test]
    fn sendctl_lean_interlock() {
        let mut t = T::new();
        t.s.lean_default = false; t.s.lean_ok = false;
        let raw = |t: &mut T, j: &str| t.round(Some(ctl_parse(j.as_bytes())));
        raw(&mut t, "{}");
        assert!(!t.s.lean_ok && !t.s.snap.lean_ok);
        let o = raw(&mut t, r#"{"send_t2": "lean12", "send_pf1_ab": ["pf1_base", "lean12"], "send_rearm": "pf1_base"}"#);
        let l = T::lines(&o);
        assert!(l.iter().any(|x| x.contains("\"send_t2\" REFUSED (profile \"lean12\" has the lean shape: lean profiles are refused until \"send_lean_ok\": true")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("\"send_pf1_ab\" REFUSED (profile \"lean12\" has the lean shape")), "{l:?}");
        assert_eq!((t.s.assign(0), t.s.assign(9), t.s.assign(1)), (Assign::Base, Assign::Base, Assign::One("pf1_base".into())), "a v3 profile needs no interlock");
        // open: the lean profiles apply
        let o = raw(&mut t, r#"{"send_t2": "lean12", "send_pf1_ab": ["pf1_base", "lean12"], "send_rearm": "pf1_base", "send_lean_ok": true}"#);
        assert!(T::lines(&o).iter().any(|x| x.contains("send_lean_ok false -> true")), "{:?}", T::lines(&o));
        assert_eq!((t.s.assign(0), t.s.assign(9)), (Assign::One("lean12".into()), Assign::Ab(vec!["pf1_base".into(), "lean12".into()])));
        assert!(t.s.snap.lean_ok && resolve(&t.s.snap, ArmK::T2, &1u64.to_le_bytes()).is_some());
        // closed again (false, or the key removed): both arms back to base, said as a refusal
        let o = raw(&mut t, r#"{"send_t2": "lean12", "send_pf1_ab": ["pf1_base", "lean12"], "send_rearm": "pf1_base", "send_lean_ok": false}"#);
        let l = T::lines(&o);
        assert!(l.iter().any(|x| x.contains("\"send_t2\" REFUSED") && x.contains("send_t2 is on base now")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("\"send_pf1_ab\" REFUSED") && x.contains("send_pf1_ab is off (base) now")), "{l:?}");
        assert_eq!((t.s.assign(0), t.s.assign(9), t.s.assign(1)), (Assign::Base, Assign::Base, Assign::One("pf1_base".into())));
        assert!(!t.s.snap.lean_ok && t.s.snap.all_base() == false);
        assert!(resolve(&t.s.snap, ArmK::T2, &1u64.to_le_bytes()).is_none());
        // a bad value: refused, the value in force stays (false)
        let o = raw(&mut t, r#"{"send_lean_ok": "yes"}"#);
        assert!(T::lines(&o)[0].contains("\"send_lean_ok\" REFUSED (\"send_lean_ok\": \"yes\" (true | false))"), "{:?}", T::lines(&o));
        assert!(!t.s.lean_ok);
        // a profile file whose v3 profile turns lean while assigned and the interlock closed: refused like a key
        raw(&mut t, r#"{"send_t2": "pf1_base"}"#);
        assert_eq!(t.s.assign(0), Assign::One("pf1_base".into()));
        t.set_file(Some(&FILE1.replace(r#""pf1_base": {"cu_limit""#, r#""pf1_base": {"shape": "lean", "cu_limit""#)));
        raw(&mut t, r#"{"send_t2": "pf1_base"}"#);
        assert_eq!(t.s.assign(0), Assign::Base, "the lean pf1_base is refused while the interlock is closed");
    }

    #[test]
    fn sendctl_absent_is_base_and_loads_the_file() {
        let mut t = T::new();
        let o = t.keys("{}");
        assert!(t.s.snap.all_base() && (0..NARMS).all(|i| t.s.assign(i) == Assign::Base));
        assert_eq!(T::lines(&o), vec![format!("  SEND PROFILES loaded: 3 profiles [lean12, pf1_base, react1] id {} (/root/dip/send_profiles.json)", &t.s.file.id_hex()[..8])]);
        assert_eq!(o[0].rec["ev"], "send_profiles");
        assert_eq!(o[0].rec["names"], serde_json::json!(["lean12", "pf1_base", "react1"]));
        for i in 0..NARMS { assert!(resolve(&t.s.snap, i, b"w1").is_none(), "{}", ARMS[i]); }
        assert!(!t.s.used, "no send key");
        // nothing moves on a quiet round; an unchanged file is not read again
        assert!(t.round(None).is_empty());
        assert!(t.keys("{}").is_empty());
        // a missing file = no profiles (loaded: 0)
        t.set_file(None);
        let o = t.keys("{}");
        assert!(o[0].line.contains("loaded: 0 profiles []"), "{:?}", T::lines(&o));
        assert!(t.s.line().is_empty() && t.s.json().is_none());
    }

    #[test]
    fn sendctl_held_at_the_first_read() {
        let mut t = T::new();
        let o = t.keys(r#"{"send_t2": "lean12", "send_pf1_ab": ["pf1_base", "lean12"], "send_rearm": "base"}"#);
        let l = T::lines(&o);
        assert!(l.iter().any(|x| x.contains("\"send_t2\" is HELD (present at the first read)")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("\"send_pf1_ab\" is HELD")), "{l:?}");
        assert!(!l.iter().any(|x| x.contains("send_rearm")), "base is never held: {l:?}");
        assert!(o.iter().any(|x| x.rec["err"] == "held" && x.rec["key"] == "send_t2" && x.rec["kept"] == "base" && x.rec["dip63"] == true));
        assert!(t.s.snap.all_base() && t.s.held_one[0] && t.s.held_ab[9]);
        assert!(t.s.used);
        // the same values again: still held, no new line
        let o = t.keys(r#"{"send_t2": "lean12", "send_pf1_ab": ["pf1_base", "lean12"]}"#);
        assert!(o.is_empty() && t.s.snap.all_base(), "{:?}", T::lines(&o));
        // a bad value does not release it
        let o = t.keys(r#"{"send_t2": "Lean-12", "send_pf1_ab": ["pf1_base", "lean12"]}"#);
        assert!(T::lines(&o).iter().any(|x| x.contains("\"send_t2\" REFUSED")) && t.s.held_one[0]);
        // "base" releases it; the profile written again applies
        t.keys(r#"{"send_t2": "base", "send_pf1_ab": ["pf1_base", "lean12"]}"#);
        assert!(!t.s.held_one[0] && t.s.assign(0) == Assign::Base);
        let o = t.keys(r#"{"send_t2": "lean12", "send_pf1_ab": ["pf1_base", "lean12"]}"#);
        assert_eq!(t.s.assign(0), Assign::One("lean12".into()));
        let l = T::lines(&o);
        assert!(l.len() == 1 && l[0].contains("send_t2 \"base\" -> \"lean12\" (ctl.json) | t2 lean12 (lean, k 12 = 12x1, 3 lane(s))") && l[0].contains("[LIVE: a pre-send window takes its profile when the sender first sees it"), "{l:?}");
        assert_eq!(o[0].rec["dip63"], serde_json::json!({"send_t2": "lean12"}));
        assert_eq!(o[0].rec["was"], serde_json::json!({"dip63": {"send_t2": "base"}}));
        // removing the key releases the A/B's hold too
        t.keys(r#"{"send_t2": "lean12"}"#);
        assert!(!t.s.held_ab[9]);
        t.keys(r#"{"send_t2": "lean12", "send_pf1_ab": ["pf1_base", "lean12"]}"#);
        assert_eq!(t.s.assign(9), Assign::Ab(vec!["pf1_base".into(), "lean12".into()]));
    }

    #[test]
    fn sendctl_refusals() {
        let mut t = T::new();
        t.keys("{}");
        let bad = |t: &mut T, j: &str, key: &str, want: &str| {
            let o = t.keys(j);
            let l = T::lines(&o);
            assert!(l.iter().any(|x| x.contains(&format!("\"{key}\" REFUSED")) && x.contains(want) && x.ends_with("the old value stays")), "{j}: {l:?}");
            assert!(o.iter().any(|x| x.rec["ok"] == false && x.rec["key"] == key && x.rec["dip63"] == true));
        };
        bad(&mut t, r#"{"send_t2": 5}"#, "send_t2", "\"base\" or a profile name");
        bad(&mut t, r#"{"send_t2": "nosuch"}"#, "send_t2", "no profile \"nosuch\"");
        bad(&mut t, r#"{"send_t2": "react1"}"#, "send_t2", "is a reactive profile; send_t2 takes presend profiles");
        bad(&mut t, r#"{"send_lr1": "lean12"}"#, "send_lr1", "is a presend profile; send_lr1 takes reactive profiles");
        bad(&mut t, r#"{"send_t2_ab": ["lean12"]}"#, "send_t2_ab", "2..8 distinct");
        bad(&mut t, r#"{"send_t2_ab": ["lean12", "lean12"]}"#, "send_t2_ab", "2..8 distinct");
        bad(&mut t, r#"{"send_t2_ab": "lean12"}"#, "send_t2_ab", "2..8 distinct");
        bad(&mut t, r#"{"send_t2_ab": ["base", "nosuch"]}"#, "send_t2_ab", "no profile \"nosuch\"");
        bad(&mut t, r#"{"send_profiles": ""}"#, "send_profiles", "a file path");
        assert!(t.s.snap.all_base());
        // a refused name keeps the old value: lean12 in force, then "nosuch" refused -> lean12 stays
        t.keys(r#"{"send_t2": "lean12"}"#);
        bad(&mut t, r#"{"send_t2": "nosuch"}"#, "send_t2", "no profile");
        assert_eq!(t.s.assign(0), Assign::One("lean12".into()));
        // ... and applies by itself once a profile file has it (the key still says so)
        let f2 = FILE1.replace("\"pf1_base\"", "\"nosuch\"");
        t.set_file(Some(&f2));
        let o = t.round(None);
        assert_eq!(t.s.assign(0), Assign::One("nosuch".into()), "{:?}", T::lines(&o));
        assert!(T::lines(&o).iter().any(|x| x.contains("send_t2 \"lean12\" -> \"nosuch\"")));
        // not a JSON object: nothing changes here
        assert!(ctl_parse(b"[1]").is_err() && ctl_parse(b"{").is_err());
        assert!(t.round(Some(ctl_parse(b"{"))).is_empty());
    }

    #[test]
    fn sendctl_ab_parse_and_resolve() {
        let c = ctl_parse(br#"{"send_t2_ab": ["base", "lean12"], "send_regular": "react1", "send_profiles": "/x/p.json"}"#).unwrap();
        assert_eq!(c.ab[0], Kv::Val(vec!["base".to_string(), "lean12".to_string()]));
        assert_eq!(c.one[10], Kv::Val("react1".to_string()));
        assert_eq!(c.path, Kv::Val("/x/p.json".to_string()));
        assert!(c.any && c.errs.is_empty());
        assert!(!ctl_parse(b"{\"other\": 1}").unwrap().any);
        let mut t = T::new();
        t.keys("{}");
        t.keys(r#"{"send_t2_ab": ["base", "lean12"], "send_t2": "pf1_base", "send_regular": "react1"}"#);
        // "_ab" wins over the single key while it is set
        assert_eq!(t.s.assign(0), Assign::Ab(vec!["base".into(), "lean12".into()]));
        let s = t.s.snap.clone();
        let mut cells = [0u32; 2];
        for id in 0..2000u64 {
            let k = id.to_le_bytes();
            let c = cell_of(&s, 0usize, &k).unwrap();
            assert_eq!(c, sp::ab_cell(&k, 2), "stable: the hash of the key");
            cells[c] += 1;
            match resolve(&s, 0usize, &k) { None => assert_eq!(c, 0, "cell 0 = base"), Some((p, cell)) => { assert_eq!((p.name.as_str(), cell), ("lean12", Some(1))); } }
        }
        assert!(cells.iter().all(|n| *n > 900), "{cells:?}");
        let (p, cell) = resolve(&s, 10usize, b"mint").unwrap();
        assert_eq!((p.name.as_str(), cell, p.use_), ("react1", None, Use::Reactive));
        assert!(resolve(&s, 1usize, b"x").is_none() && cell_of(&s, 1usize, b"x").is_none());
        // the A/B removed: the single key applies
        t.keys(r#"{"send_t2": "pf1_base", "send_regular": "react1"}"#);
        assert_eq!(t.s.assign(0), Assign::One("pf1_base".into()));
        assert!(t.s.line().contains("arms t2 pf1_base, regular react1"), "{}", t.s.line());
        let j = t.s.json().unwrap();
        assert_eq!((j["assign"]["t2"].clone(), j["assign"]["rearm"].clone(), j["wired"].clone()), (serde_json::json!("pf1_base"), serde_json::json!("base"), serde_json::json!(true)));
        assert!(t.s.snap.version >= 3);
    }

    #[test]
    fn sendctl_profile_file_reload_and_refusal() {
        let mut t = T::new();
        t.keys(r#"{}"#);
        t.keys(r#"{"send_t2": "lean12"}"#);
        let id1 = t.s.file.id;
        // a bad file: the old profiles stay (one line, not repeated while the file is unchanged)
        t.set_file(Some("{\"send_profiles\": 1, \"profiles\": {\"x\": {}}}"));
        let o = t.round(None);
        assert_eq!(T::lines(&o), vec!["  SEND PROFILES REFUSED (profile \"x\": \"cu_limit\" is required): the old profiles stay".to_string()]);
        assert_eq!((o[0].rec["ok"].clone(), o[0].rec["kept"].clone()), (serde_json::json!(false), serde_json::json!(format!("{id1:016x}"))));
        assert!(t.round(None).is_empty());
        assert_eq!((t.s.file.id, t.s.assign(0)), (id1, Assign::One("lean12".into())));
        // a lane the run does not have: refused as a whole
        t.set_file(Some(&FILE1.replace("bolt-ps", "nope-ps")));
        assert!(T::lines(&t.round(None))[0].contains("lane \"nope-ps\" is not a [[send]] lane of this run"));
        // a good file without a profile in use: refused (once) until the key moves off it, then installed by itself
        let f2 = FILE1.replace("\"lean12\"", "\"lean16\"");
        t.set_file(Some(&f2));
        let o = t.round(None);
        assert!(T::lines(&o)[0].contains("REFUSED (profile(s) \"lean12\" (send_t2) in use now are not in it"), "{:?}", T::lines(&o));
        assert!(t.round(None).is_empty(), "said once");
        assert_eq!(t.s.file.id, id1);
        let o = t.keys(r#"{"send_t2": "lean16"}"#);
        let l = T::lines(&o);
        assert!(l.iter().any(|x| x.starts_with("  SEND PROFILES loaded: 3 profiles [lean16, pf1_base, react1]")), "{l:?}");
        assert_eq!(t.s.assign(0), Assign::One("lean16".into()));
        assert_ne!(t.s.file.id, id1);
        // a new path ("send_profiles"): read at once
        let o = t.keys(r#"{"send_t2": "lean16", "send_profiles": "/other.json"}"#);
        assert!(T::lines(&o).iter().any(|x| x.contains("(/other.json)")) && t.s.path == "/other.json");
        // the published snapshot moves with every change; a test SendCtl never touches the global one
        assert_eq!(t.s.snap.assign[0], Assign::One("lean16".into()));
        assert!(snapshot().all_base());
    }

    #[test]
    fn sendctl_lanes_from_the_toml() {
        let toml_of = |s: &str| -> arbx::config::SendPath { toml::from_str(s).unwrap() };
        let sends = vec![toml_of("name = \"flashblock-ps\"\nkind = \"flash-block\"\nurl = \"http://x\"\ntip_lamports = 100000\n"),
                         toml_of("name = \"0slot-ps\"\nkind = \"0slot\"\nurl = \"http://x\"\nenabled = false\n"),
                         toml_of("name = \"nozomi\"\nkind = \"nozomi\"\nurl = \"http://x\"\n")];
        let l = SendCtl::lanes_of(&sends, |n| n != "nozomi");
        assert_eq!(l, vec![LaneInfo { name: "flashblock-ps".into(), ps: true, enabled: true, min_tip: 100_000, kind: "flash-block".into() },
                           LaneInfo { name: "0slot-ps".into(), ps: true, enabled: false, min_tip: 1_000_000, kind: "0slot".into() },
                           LaneInfo { name: "nozomi".into(), ps: false, enabled: false, min_tip: 1_000_000, kind: "nozomi".into() }]);
        // dip63 part 2: the kind's TOML name (a bundle kind is refused in any profile: sendprof)
        assert_eq!((kind_name(arbx::config::SendKind::JitoBundle), kind_name(arbx::config::SendKind::HarmonicBundle)), ("jito-bundle".to_string(), "harmonic-bundle".to_string()));
        assert_eq!((arm_ix("pf1"), arm_ix("x"), reactive(10), reactive(11), reactive(0)), (Some(9), None, true, true, false));
        // dip63 part 2: ArmK is ARMS' order
        for (i, a) in ArmK::ALL.iter().enumerate() { assert_eq!((*a as usize, a.name(), ArmK::of(i)), (i, ARMS[i], Some(*a))); }
    }

    /// dip63 part 2: WF1 builds its own transaction: "send_wf1" / "send_wf1_ab" take only "base" (a profile is REFUSED, the old value
    /// stays); resolve takes an ArmK like an index
    #[test]
    fn sendctl_wf1_base_only_and_armk() {
        let mut t = T::new();
        t.keys("{}");
        let o = t.keys(r#"{"send_wf1": "lean12", "send_t2": "lean12"}"#);
        let l = T::lines(&o);
        assert!(l.iter().any(|x| x.contains("\"send_wf1\" REFUSED (WF1 builds its own transaction") && x.ends_with("the old value stays")), "{l:?}");
        assert_eq!((t.s.assign(ArmK::Wf1 as usize), t.s.assign(ArmK::T2 as usize)), (Assign::Base, Assign::One("lean12".into())));
        let o = t.keys(r#"{"send_wf1_ab": ["base", "lean12"], "send_t2": "lean12"}"#);
        assert!(T::lines(&o).iter().any(|x| x.contains("\"send_wf1_ab\" REFUSED (WF1 builds")), "{:?}", T::lines(&o));
        assert!(t.keys(r#"{"send_wf1": "base", "send_t2": "lean12"}"#).is_empty(), "base is fine");
        let s = t.s.snap.clone();
        assert_eq!(resolve(&s, ArmK::T2, b"w").map(|x| x.0.name.clone()), Some("lean12".into()));
        assert!(resolve(&s, ArmK::Wf1, b"w").is_none() && resolve(&s, ArmK::Pf1, b"w").is_none());
    }
}
