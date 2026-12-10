// =====================================================================================================================
// dip73 SELL PROFILE (owner 10 Dec 2026 ~9:55 PM PKT "prepare the sell-timing fix for review"; study ~/sniper-studies/sniper-selltiming-1210).
// MEASURED on r124-r129 (876 live pre-send positions): a sell lands 2+ slots after its exit decision in 2.6% of positions, and in
// 30% of those whose decision slot or the next is led by a "Firedancer" client leader: those leaders pass over our sell lanes
// (staked-rpc + helius-swqos + nozomi): 18 of 22 full Firedancer slots passed it, while our pre-send lanes land in such slots
// (flashblock-ps / speedlanding-ps: 3-4% passed, 59-60% in the send slot itself). The fix: a SELL PROFILE ("use": "sell" in the
// run's send_profiles.json; src/sendprof.rs) whose lanes are ADDED to a pre-send position's sell where it applies.
//
// HOT KEYS (the ledger control file, re-read every ~10 s on its mtime; every key absent = dip72's sells byte for byte: no record, no
// line, no field):
//   "sell_profile": NAME | "off"     the sell profile in force (absent / null / "off" = none). A NAME present at the run's FIRST
//                                    read is HELD (off) until the key reads absent / "off"; the next NAME then applies.
//   "sell_profile_mode": "log" | "ab" | "on"   absent "log". log = every exit decides and RECORDS what the profile would do (arm
//                                    "log": clients, applies, lanes, planned tips) but sells as dip72; ab = positions with bit 3 of their
//                                    id set ((pid >> 3) & 1 == 1) take the profile, the others are its BASE arm (dip72's sell, recorded as
//                                    arm "base"); on = every position. Bit 3 lines up with none of the other sell A/Bs (bit 0 lots / exit
//                                    timer, bit 1 cheap timer sell, bit 2 sell tip): they cross evenly.
//   "sell_profile_cap_sol": X        0.001 .. 2.0, absent 0.05: the profile's PLANNED added tips over the run (each sell round where it
//                                    applied: its added lanes' tips; an upper bound: a lane left out for its rate pays none). Reaching
//                                    it turns the profile OFF by itself (said aloud, record "capped"), until the key reads absent / "off".
// WHERE IT APPLIES: at a pre-send position's exit decision (every kind: T2, RA, SCH, MC1, PF2, LC, ...), when the profile is in force
// and the position's arm is "profile" (mode ab / on): the leader client of the decision slot (c0) and of the next slot (c1) from the engine's leader
// book (no RPC); the profile's "clients" (absent = every sell) must name c0 or c1. Then every sell round of the position (its first
// send and retries; a later round for a late fill; lot 2) carries the profile's lanes (each once, only when its [[send]] rate budget
// has room now, never waited for; added after the run's lanes, so the tx-size rule drops them first) with their tips, and its CU price
// when it has one. Nothing is read or waited for between the decision and the send (M4-1: the profile and the clients are looked up
// in memory). The UNSOLD background retry, --sell-held and the run's end sells are never touched.
// RECORDS (only with a key present): presend_live_exit + "sell73": {profile, arm: log | profile | base, mode, c0, c1, applies, lanes,
// tip_planned, cu_price, missing_lanes | err}; the SELL-FAN line ends " profile=NAME added=a+b[ left_out=..]"; presend_live_ledger_mode
// {dip73: {...}} on every change; status " | SELL PROFILE ..."; run_end "dip73_sell".
// =====================================================================================================================
use super::*;
use super::ps55_mh1::Kv;
use arbx::sendprof::{ProfileFile, Use};

pub const K_NAME: &str = "sell_profile";
pub const K_MODE: &str = "sell_profile_mode";

/// the profile's mode (absent: Log)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode { #[default] Log, Ab, On }
impl Mode {
    pub fn s(self) -> &'static str { match self { Mode::Log => "log", Mode::Ab => "ab", Mode::On => "on" } }
    pub fn parse(s: &str) -> Option<Mode> { match s { "log" => Some(Mode::Log), "ab" => Some(Mode::Ab), "on" => Some(Mode::On), _ => None } }
}
pub const K_CAP: &str = "sell_profile_cap_sol";
/// the A/B's bit of the position id
pub const AB_BIT: u32 = 3;
/// the default cap of planned added tips (lamports): 0.05 SOL
pub const CAP_DEF: u64 = 50_000_000;
pub const CAP_SOL: (f64, f64) = (0.001, 2.0);
const CTL_EVERY: Duration = Duration::from_secs(10);
/// decisions kept for their positions' later sell rounds
const KEEP: usize = 4096;

/// the control file's dip73 keys (pure: unit-tested). `name`: Val(None) = "off"
#[derive(Debug, PartialEq, Clone)]
pub struct Ctl { pub name: Kv<Option<String>>, pub mode: Kv<Mode>, pub cap: Kv<u64>, pub errs: Vec<(&'static str, String)>, pub any: bool }

pub fn ctl_parse(b: &[u8]) -> std::result::Result<Ctl, String> {
    let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    let get = |k: &str| o.get(k).filter(|x| !x.is_null());
    let mut errs = Vec::new();
    let name = match get(K_NAME) {
        None => Kv::Absent,
        Some(x) => match x.as_str().map(str::trim) {
            Some("off") => Kv::Val(None),
            Some(s) if s != arbx::sendprof::BASE && arbx::sendprof::name_ok(s) => Kv::Val(Some(s.to_string())),
            _ => { errs.push((K_NAME, format!("\"{K_NAME}\": {x} (\"off\" or a sell profile's name: [a-z0-9_], 1..{} characters)", arbx::sendprof::NAME_MAX))); Kv::Bad }
        },
    };
    let mode = match get(K_MODE) { None => Kv::Absent, Some(x) => match x.as_str().and_then(Mode::parse) { Some(m) => Kv::Val(m), None => { errs.push((K_MODE, format!("\"{K_MODE}\": {x} (log | ab | on)"))); Kv::Bad } } };
    let cap = match get(K_CAP) {
        None => Kv::Absent,
        Some(x) => match x.as_f64().filter(|s| s.is_finite() && (CAP_SOL.0..=CAP_SOL.1).contains(s)) {
            Some(s) => Kv::Val((s * 1e9).round() as u64),
            None => { errs.push((K_CAP, format!("\"{K_CAP}\": {x} (SOL, {} .. {})", CAP_SOL.0, CAP_SOL.1))); Kv::Bad }
        },
    };
    let any = get(K_NAME).is_some() || get(K_MODE).is_some() || get(K_CAP).is_some();
    Ok(Ctl { name, mode, cap, errs, any })
}

/// a position's arm (pure): None = log (recorded, dip72's sell), Some(true) = the profile, Some(false) = the A/B's base arm
pub fn arm73(mode: Mode, pid: u64) -> Option<bool> { match mode { Mode::Log => None, Mode::On => Some(true), Mode::Ab => Some((pid >> AB_BIT) & 1 == 1) } }

/// the sell profile of one decision (pure but for the lanes' tip config): the built lanes it names (in its order), the tip overrides,
/// the missing lane names. None when no lane of it is built
pub fn sell73_of(p: &arbx::sendprof::Profile, paths: &[Arc<send::Path>]) -> (Option<Sell73>, Vec<String>) {
    let mut lanes = Vec::new();
    let mut missing = Vec::new();
    for l in &p.lanes {
        match paths.iter().find(|x| x.name == l.lane) { Some(x) => lanes.push(x.clone()), None => missing.push(l.lane.clone()) }
    }
    if lanes.is_empty() { return (None, missing); }
    let tips = p.lanes.iter().filter_map(|l| l.tip.map(|t| (l.lane.clone(), t))).collect();
    (Some(Sell73 { name: p.name.clone(), lanes, tips, cu_price: p.sell.as_ref().and_then(|s| s.cu_price) }), missing)
}

/// the planned tips of a decision's lanes (each lane's override, else its own configured tip)
pub fn planned_tips(s: &Sell73) -> u64 {
    s.lanes.iter().map(|l| s.tips.iter().find(|t| t.0 == l.name).map_or(l.tip_lamports_cfg(), |t| t.1)).sum()
}

#[derive(Default, Clone, Debug)]
pub struct Cnt73 { pub decided: u64, pub profile_arm: u64, pub base_arm: u64, pub applied: u64, pub not_client: u64, pub missing: u64, pub planned: u64, pub capped: u64,
    /// mode log: decisions where the profile would have applied (and their planned tips)
    pub log_would: u64, pub log_planned: u64 }

#[derive(Default)]
pub struct Ps73 {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    first_done: bool,
    /// a dip73 key was in the control file (from then on the exit records / status / run_end carry dip73's part)
    pub used: bool,
    pub held: bool,
    pub capped: bool,
    /// the key's profile name (None: off)
    pub want: Option<String>,
    pub mode: Mode,
    /// the cap (lamports; 0 = not read yet: CAP_DEF)
    pub cap: u64,
    pub n: Cnt73,
    /// pid -> the sell profile its rounds carry (None: dip72's sell)
    pos: FxHashMap<u64, Option<Arc<Sell73>>>,
    pos_q: VecDeque<u64>,
    /// the names said missing (once per name and profile file id)
    said: Vec<(String, u64)>,
    pub ctl_changes: u64,
    pub ctl_errors: u64,
    /// TESTS: the profile file, the built lanes and the decision slot's / next slot's clients (None in a run: the published snapshot,
    /// ALL_PATHS and the leader book)
    pub test_file: Option<Arc<ProfileFile>>,
    pub test_paths: Option<Vec<Arc<send::Path>>>,
    pub test_clients: Option<(String, String)>,
}
impl Ps73 {
    /// the profile name in force (None: off, held or capped)
    pub fn active(&self) -> Option<&str> { if self.held || self.capped { None } else { self.want.as_deref() } }
    pub fn cap_l(&self) -> u64 { if self.cap == 0 { CAP_DEF } else { self.cap } }
    /// the sell profile position `pid`'s sell rounds carry (None: dip72's sell)
    pub fn sx(&self, pid: u64) -> Option<Arc<Sell73>> { if self.pos.is_empty() { None } else { self.pos.get(&pid).cloned().flatten() } }
    fn state_json(&self) -> serde_json::Value {
        serde_json::json!({K_NAME: self.want.clone().unwrap_or_else(|| "off".into()), K_MODE: self.mode.s(), K_CAP: self.cap_l() as f64 / 1e9, "held": self.held, "capped": self.capped})
    }
    fn state_desc(&self) -> String {
        match (&self.want, self.held, self.capped) {
            (None, _, _) => "off".to_string(),
            (Some(n), true, _) => format!("{n} HELD (present at the first read: off until the key reads \"off\" / absent, then the next name applies)"),
            (Some(n), _, true) => format!("{n} CAPPED (planned added tips reached {:.4} SOL: off until the key reads \"off\" / absent)", self.cap_l() as f64 / 1e9),
            (Some(n), false, false) => format!("{n}{}", match self.mode {
                Mode::Log => " LOG (every exit records what it would do; every sell stays dip72's)".to_string(),
                Mode::Ab => format!(" A/B (bit {AB_BIT} of the position id set = profile, else base)"),
                Mode::On => " ON every position".to_string() }),
        }
    }
}

impl PsLive {
    pub(super) fn ps73_start(&mut self) {
        self.ps73 = Ps73 { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.ps73_ctl_check(true);
    }

    fn ps73_out(&mut self, ok: bool, j: serde_json::Value, l: String) {
        let mut r = j;
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip73").is_none() { r["dip73"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }

    pub(super) fn ps73_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.ps73.ctl.clone() else { return };
        if !force && at.elapsed() < CTL_EVERY { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.ps73.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.ps73.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.ps73_apply(got, &path);
    }

    /// apply the parsed keys (the tests call it directly). A file that is not a JSON object changes nothing
    pub(super) fn ps73_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.ps73.first_done;
        self.ps73.first_done = true;
        if !c.any && !self.ps73.used { return; }
        self.ps73.used = true;
        for (k, e) in c.errs.clone() {
            self.ps73.ctl_errors += 1;
            self.ps73_out(false, serde_json::json!({"key": k, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip73: \"{k}\" REFUSED ({e}): the old value stays"));
        }
        let was = self.ps73.state_json();
        let x = &mut self.ps73;
        let mut held_now = false;
        match &c.name {
            Kv::Val(Some(n)) => { if first { x.held = true; held_now = true; } x.want = Some(n.clone()); }
            Kv::Bad => {}
            _ => { x.want = None; x.held = false; if x.capped { x.capped = false; x.n.planned = 0; } }
        }
        match c.mode { Kv::Val(m) => x.mode = m, Kv::Absent => x.mode = Mode::Log, Kv::Bad => {} }
        match c.cap { Kv::Val(v) => x.cap = v, Kv::Absent => x.cap = CAP_DEF, Kv::Bad => {} }
        if held_now {
            self.ps73_out(false, serde_json::json!({"key": K_NAME, "err": "held", "kept": "off", "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip73: \"{K_NAME}\" is HELD (present at the first read): sells stay dip72's until the key reads \"off\" / absent, then a name applies"));
        }
        let now = self.ps73.state_json();
        if now != was {
            self.ps73.ctl_changes += 1;
            let desc = self.ps73.state_desc();
            self.ps73_out(true, serde_json::json!({"dip73": now, "was": {"dip73": was}, "path": path}),
                format!("  PRESEND LIVE LEDGER MODES dip73: SELL PROFILE {desc} | cap {:.4} SOL of planned added tips ({path})", self.ps73.cap_l() as f64 / 1e9));
        }
    }

    /// exit(): the position's sell profile decision, BEFORE its first sell round starts (nothing without a dip73 key: the record unchanged)
    pub(super) fn ps73_exit(&mut self, pid: u64, slot: u64, r: &mut serde_json::Value) {
        if !self.ps73.used { return; }
        let Some(name) = self.ps73.active().map(str::to_string) else {
            r["sell73"] = serde_json::json!({"profile": serde_json::Value::Null, "state": if self.ps73.capped { "capped" } else if self.ps73.held { "held" } else { "off" }});
            return;
        };
        self.ps73.n.decided += 1;
        let mode = self.ps73.mode;
        let file = match &self.ps73.test_file { Some(f) => f.clone(), None => super::super::sendctl::snapshot().file.clone() };
        let Some(p) = file.get(&name).filter(|p| p.use_ == Use::Sell).cloned() else {
            self.ps73.n.missing += 1;
            r["sell73"] = serde_json::json!({"profile": name, "err": "not a sell profile in the profile file", "file": file.id_hex()});
            if !self.ps73.said.iter().any(|(n, id)| *n == name && *id == file.id) {
                self.ps73.said.push((name.clone(), file.id));
                self.line(format!("  SELL PROFILE \"{name}\": no \"use\": \"sell\" profile of that name in the profile file (id {}): sells stay dip72's until it has one", &file.id_hex()[..8]));
            }
            self.ps73_keep(pid, None);
            return;
        };
        let arm = arm73(mode, pid);
        if arm == Some(false) {
            self.ps73.n.base_arm += 1;
            r["sell73"] = serde_json::json!({"profile": name, "arm": "base", "mode": mode.s()});
            self.ps73_keep(pid, None);
            return;
        }
        let armw = if arm.is_none() { "log" } else { "profile" };
        if arm.is_some() { self.ps73.n.profile_arm += 1; }
        let (c0, c1) = match &self.ps73.test_clients {
            Some(c) => c.clone(),
            None => (lat::leader_of(slot).map(|x| x.1).unwrap_or_default(), lat::leader_of(slot + 1).map(|x| x.1).unwrap_or_default()),
        };
        let spec = p.sell.clone().unwrap_or_default();
        if !spec.applies(&c0, &c1) {
            self.ps73.n.not_client += 1;
            r["sell73"] = serde_json::json!({"profile": name, "arm": armw, "mode": mode.s(), "c0": c0, "c1": c1, "applies": false});
            self.ps73_keep(pid, None);
            return;
        }
        let paths: Vec<Arc<send::Path>> = match &self.ps73.test_paths { Some(v) => v.clone(), None => ALL_PATHS.get().map(|p| p.list.clone()).unwrap_or_default() };
        let (sx, missing) = sell73_of(&p, &paths);
        let Some(sx) = sx else {
            self.ps73.n.missing += 1;
            r["sell73"] = serde_json::json!({"profile": name, "arm": armw, "mode": mode.s(), "c0": c0, "c1": c1, "applies": true, "err": "no lane of it is built in this run", "missing_lanes": missing});
            self.ps73_keep(pid, None);
            return;
        };
        let tip = planned_tips(&sx);
        let mut j = serde_json::json!({"profile": name, "arm": armw, "mode": mode.s(), "c0": c0, "c1": c1, "applies": true, "lanes": sx.lanes.iter().map(|l| l.name.clone()).collect::<Vec<_>>(),
            "tip_planned": tip, "cu_price": sx.cu_price});
        if !missing.is_empty() { j["missing_lanes"] = missing.into(); }
        r["sell73"] = j;
        // LOG: recorded only (the sell is dip72's, nothing counts against the cap)
        if arm.is_none() {
            self.ps73.n.log_would += 1; self.ps73.n.log_planned += tip;
            self.ps73_keep(pid, None);
            return;
        }
        self.ps73.n.applied += 1;
        self.ps73.n.planned += tip;
        self.ps73_keep(pid, Some(Arc::new(sx)));
        if self.ps73.n.planned >= self.ps73.cap_l() {
            self.ps73.capped = true;
            self.ps73.n.capped += 1;
            r["sell73"]["capped_now"] = true.into();
            let (cap, planned) = (self.ps73.cap_l(), self.ps73.n.planned);
            self.ps73_out(false, serde_json::json!({"key": K_NAME, "err": "capped", "kept": "off", "planned": planned, "cap": cap}),
                format!("  SELL PROFILE {name} STOPPED: its planned added tips {:.4} SOL reached the cap {:.4} SOL (\"{K_CAP}\"): later sells are dip72's until \"{K_NAME}\" reads \"off\" / absent", planned as f64 / 1e9, cap as f64 / 1e9));
        }
    }

    fn ps73_keep(&mut self, pid: u64, sx: Option<Arc<Sell73>>) {
        let x = &mut self.ps73;
        if x.pos.insert(pid, sx).is_none() { x.pos_q.push_back(pid); }
        while x.pos_q.len() > KEEP { if let Some(o) = x.pos_q.pop_front() { x.pos.remove(&o); } }
    }

    pub(super) fn ps73_status(&self) -> String {
        let x = &self.ps73;
        if !x.used { return String::new(); }
        let n = &x.n;
        format!(" | SELL PROFILE {}: decisions {} profile arm {} (applied {}, other leaders {}) base arm {} missing {} log would-apply {} ({:.4} SOL) | planned added tips {:.4} of {:.4} SOL",
            x.state_desc(), n.decided, n.profile_arm, n.applied, n.not_client, n.base_arm, n.missing, n.log_would, n.log_planned as f64 / 1e9, n.planned as f64 / 1e9, x.cap_l() as f64 / 1e9)
    }

    pub(super) fn ps73_finish(&self) -> Option<serde_json::Value> {
        let x = &self.ps73;
        if !x.used { return None; }
        let n = &x.n;
        Some(serde_json::json!({"state": x.state_json(), "decided": n.decided, "profile_arm": n.profile_arm, "base_arm": n.base_arm, "applied": n.applied, "not_client": n.not_client,
            "missing": n.missing, "planned_tips": n.planned, "capped": n.capped, "log_would": n.log_would, "log_planned_tips": n.log_planned, "ctl_changes": x.ctl_changes, "ctl_errors": x.ctl_errors}))
    }
}
