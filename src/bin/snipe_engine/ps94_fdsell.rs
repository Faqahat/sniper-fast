// =====================================================================================================================
// dip94 part 8: "fd_sell_tip" (24 Dec 2026): a pre-send position's FIRST sell with the tip of ONE lane, or of none, when a plain Firedancer
// leader will put it into the block.
//
// WHY (CLOSER, MEASURED on r124-r145): our sells sent late in a plain Firedancer turn land two slots late in 15 of 19 cases; our buy tries, one
// tip account each, land there in the same or the next slot 99.6 % of 5,872 times; two rivals sell there on time with no tip at all. Our sell
// carries the tips of every lane it goes to (3-4 transfers in one transaction). That the tip accounts are the cause is INFERRED: this part is
// the test of it.
//
// WHAT CHANGES IN THE TRANSACTION (the first send of the first sell round only; every retry, lot 2 and every other position = dip92's sell):
//   - the tip transfers of the lanes left out are gone (and with them their tip accounts): one transfer, or none; the kept lane's tip is what it
//     would have been (its own, the profile's, the low tip of the sell-tip test)
//   - the CU limit is not raised for the extra transfers (dip92: +300 for every tip above two)
//   - it is not handed to the lanes left out: they refuse a transaction that does not pay them. The untipped sell path (staked-rpc) stays
//   Everything else is dip92's: the sell instruction, amount, minimum, CU price, blockhash, account handling, the watch on the landing.
//
// KEYS (the ledger control file; none of them = nothing):
//   "fd_sell_tip"       off | log | live   absent = off. A live at the run's FIRST read is HELD at log. log: the exit record says what it would do
//   "fd_sell_tip_mode"  one | none         absent = one
//   "fd_sell_tip_lane"  "one": the lane that is kept; absent: the first lane of the sell profile in force, else the sell fallback lane, else the first
//                       fan-out lane. A named lane that is not in this sell's fan now: dip92's sell
//   "fd_sell_tip_aim"   turn | next        absent = turn. turn: the decision slot AND the next one are led by plain Firedancer (the measured case); next: the
//                       next one is (a sell sent now is put into this slot or the next)
//   "fd_sell_tip_ab"    off | odd          odd: bit 4 of the position id decides (set = one tip / none); it never lines up with the A/B of the lots (bit 0),
//                       the timer sell (1), the sell tip (2) and the sell profile (3)
//   "fd_sell_tip_max"   1..10000, absent 40: that many live sells, then back to log until the key reads something else
//
// RECORDS (only while a key is there): presend_live_exit + "fd_sell" {on, mode, lane, c0, c1, arm, applies}; the SELL-FAN log line's " fd_sell_tip
// left_out=<lanes>"; the status part; run_end "dip94_fd_sell"; the filter state part "dip94_fd_sell".
// =====================================================================================================================
use super::*;
use super::ps55_mh1::{Kv, M3};

pub const NAME: &str = "FD SELL TIP";
pub const KEYS: [&str; 6] = ["fd_sell_tip", "fd_sell_tip_mode", "fd_sell_tip_lane", "fd_sell_tip_aim", "fd_sell_tip_ab", "fd_sell_tip_max"];
/// the client id of a plain Firedancer leader (Frankendancer is another client: not meant)
pub const FD: &str = "Firedancer";
const CTL_EVERY: Duration = Duration::from_secs(10);
const AB_BIT: u32 = 4;
const KEEP: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Keys { pub mode: M3, /// true: one lane's tip, false: none
    pub one: bool, pub lane: Option<String>, /// true: this slot and the next, false: the next
    pub turn: bool, pub ab: bool, pub max: u64 }
impl Default for Keys { fn default() -> Keys { Keys { mode: M3::Off, one: true, lane: None, turn: true, ab: false, max: 40 } } }
#[derive(Debug, PartialEq)]
pub struct Ctl { pub vals: Vec<(&'static str, Kv<serde_json::Value>)>, pub errs: Vec<(String, String)>, pub any: bool }
fn check(k: &str, x: &serde_json::Value) -> std::result::Result<(), &'static str> {
    let is = |v: &[&str]| x.as_str().is_some_and(|s| v.contains(&s));
    let (ok, want) = match k {
        "fd_sell_tip" => (is(&["off", "log", "live"]), "off | log | live"),
        "fd_sell_tip_mode" => (is(&["one", "none"]), "one | none"),
        "fd_sell_tip_lane" => (x.as_str().is_some_and(|s| !s.trim().is_empty()), "a lane's name"),
        "fd_sell_tip_aim" => (is(&["turn", "next"]), "turn | next"),
        "fd_sell_tip_ab" => (is(&["off", "odd"]), "off | odd"),
        _ => (x.as_u64().is_some_and(|v| (1..=10_000).contains(&v)), "a whole number 1..10000"),
    };
    if ok { Ok(()) } else { Err(want) }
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
    for k in o.keys() { if k.starts_with("fd_sell") && !KEYS.contains(&k.as_str()) { errs.push((k.clone(), format!("\"{k}\": unknown FD SELL TIP key"))); } }
    let any = !errs.is_empty() || o.keys().any(|k| KEYS.contains(&k.as_str()));
    Ok(Ctl { vals, errs, any })
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Cnt { /// exits decided while the part ran; aimed at Firedancer; of those by the A/B's base arm; sent with one tip / none; log: would have been
    pub decided: u64, pub aimed: u64, pub base: u64, pub on: u64, pub would: u64 }
#[derive(Default)]
pub struct FdSell {
    pub ctl: Option<(String, Option<std::time::SystemTime>, Instant)>,
    first_done: bool, pub used: bool, pub held: bool, pub budget: bool, pub k: Keys, pub n: Cnt,
    /// position id -> what its first sell round carries
    pos: FxHashMap<u64, Fd94>, pos_q: VecDeque<u64>,
    pub ctl_errors: u64,
    /// TESTS: this slot's / the next slot's leader clients (None in a run: the leader book)
    pub test_clients: Option<(String, String)>,
}
impl FdSell {
    pub fn eff(&self) -> M3 { if self.k.mode == M3::Live && (self.held || self.budget) { M3::Log } else { self.k.mode } }
    /// the first sell round's option (a later round, lot 2, any other position: None = dip92's sell)
    pub fn sx(&self, pid: u64, round: u32) -> Option<Fd94> { if round != 1 || self.pos.is_empty() { None } else { self.pos.get(&pid).cloned() } }
}

impl PsLive {
    pub(super) fn fd94_start(&mut self) {
        self.bh90.fd94 = FdSell { ctl: self.cfg.ledger_ctl.clone().map(|p| (p, None, Instant::now())), ..Default::default() };
        self.fd94_ctl_check(true);
    }
    pub(super) fn fd94_ctl_check(&mut self, force: bool) {
        let Some((path, mt0, at)) = self.bh90.fd94.ctl.clone() else { return };
        if !(force || at.elapsed() >= CTL_EVERY) { return; }
        let mt = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some(c) = self.bh90.fd94.ctl.as_mut() { c.2 = Instant::now(); }
        if !force && mt == mt0 { return; }
        if let Some(c) = self.bh90.fd94.ctl.as_mut() { c.1 = mt; }
        let got = match std::fs::read(&path) { Ok(b) => ctl_parse(&b), Err(e) if e.kind() == std::io::ErrorKind::NotFound => ctl_parse(b"{}"), Err(e) => Err(e.to_string()) };
        self.fd94_apply(got, &path);
    }
    fn fd94_out(&mut self, ok: bool, mut r: serde_json::Value, l: String) {
        r["ev"] = "presend_live_ledger_mode".into(); r["ok"] = ok.into(); if r.get("dip94").is_none() { r["dip94"] = true.into(); } r["t"] = arbx::feeds::clock::now_ns().into();
        self.rec(r);
        self.line(l);
    }
    /// apply the parsed keys (the tests call it directly)
    pub(super) fn fd94_apply(&mut self, got: std::result::Result<Ctl, String>, path: &str) {
        let Ok(c) = got else { return };
        let first = !self.bh90.fd94.first_done;
        self.bh90.fd94.first_done = true;
        let old = self.bh90.fd94.k.clone();
        let mut k = Keys::default();
        for (key, v) in &c.vals {
            let s = |x: &serde_json::Value| x.as_str().unwrap_or_default().trim().to_string();
            match (*key, v) {
                (_, Kv::Absent) => {}
                ("fd_sell_tip", v) => k.mode = if let Kv::Val(x) = v { M3::parse(&s(x)).unwrap_or(M3::Off) } else { old.mode },
                ("fd_sell_tip_mode", v) => k.one = if let Kv::Val(x) = v { s(x) == "one" } else { old.one },
                ("fd_sell_tip_lane", v) => k.lane = if let Kv::Val(x) = v { Some(s(x)) } else { old.lane.clone() },
                ("fd_sell_tip_aim", v) => k.turn = if let Kv::Val(x) = v { s(x) == "turn" } else { old.turn },
                ("fd_sell_tip_ab", v) => k.ab = if let Kv::Val(x) = v { s(x) == "odd" } else { old.ab },
                (_, v) => k.max = if let Kv::Val(x) = v { x.as_u64().unwrap_or(40) } else { old.max },
            }
        }
        if c.any && (k.mode != M3::Off || !c.errs.is_empty()) { self.bh90.fd94.used = true; }
        if !self.bh90.fd94.used { self.bh90.fd94.k = k; return; }
        for (key, e) in &c.errs {
            self.bh90.fd94.ctl_errors += 1;
            self.fd94_out(false, serde_json::json!({"key": key, "err": e, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip94: \"{key}\" REFUSED ({e}): the old value stays"));
        }
        let was = (self.bh90.fd94.eff(), old.clone());
        if first && k.mode == M3::Live { self.bh90.fd94.held = true; }
        if k.mode != M3::Live { self.bh90.fd94.held = false; if self.bh90.fd94.budget { self.bh90.fd94.budget = false; self.bh90.fd94.n.on = 0; } }
        self.bh90.fd94.k = k;
        if first && self.bh90.fd94.held {
            self.fd94_out(false, serde_json::json!({"key": "fd_sell_tip", "err": "held", "kept": "log", "path": path}),
                "  PRESEND LIVE LEDGER MODES dip94: \"fd_sell_tip\" is HELD (live at the first read): it stays at log until the key reads something else (write \"log\", then \"live\")".to_string());
        }
        if was != (self.bh90.fd94.eff(), self.bh90.fd94.k.clone()) {
            let (j, d) = (self.fd94_state(), self.fd94_desc());
            self.fd94_out(true, serde_json::json!({"dip94": {"fd_sell": j}, "was": {"dip94": {"fd_sell": was.0.s()}}, "path": path}), format!("  PRESEND LIVE LEDGER MODES dip94: {NAME} {d} ({path})"));
        }
    }
    fn fd94_state(&self) -> serde_json::Value {
        let g = &self.bh90.fd94;
        serde_json::json!({"mode": g.eff().s(), "held": g.held, "budget": g.budget, "tips": if g.k.one { "one" } else { "none" }, "lane": g.k.lane, "aim": if g.k.turn { "turn" } else { "next" }, "ab": if g.k.ab { "odd" } else { "off" }, "max": g.k.max})
    }
    fn fd94_desc(&self) -> String {
        let g = &self.bh90.fd94;
        let what = format!("the first sell carries {} when {} led by plain Firedancer{}", if g.k.one { format!("ONE lane's tip ({})", g.k.lane.as_deref().unwrap_or("the sell profile's first lane, else the fallback lane")) } else { "NO tip".to_string() },
            if g.k.turn { "this slot and the next are" } else { "the next slot is" }, if g.k.ab { format!(", for position ids with bit {AB_BIT} set") } else { String::new() });
        match g.eff() { M3::Off => "OFF: every sell as before".into(), M3::Log => format!("LOG ({what}): recorded, every sell as before"), M3::Live => format!("LIVE: {what}; at most {} sells", g.k.max) }
    }
    /// exit(): the position's decision, after its sell profile's and before its first sell round starts
    pub(super) fn fd94_exit(&mut self, pid: u64, slot: u64, r: &mut serde_json::Value) {
        let g = &self.bh90.fd94;
        if !g.used || g.eff() == M3::Off { return; }
        let (c0, c1) = match &g.test_clients { Some(c) => c.clone(), None => (lat::leader_of(slot).map(|x| x.1).unwrap_or_default(), lat::leader_of(slot + 1).map(|x| x.1).unwrap_or_default()) };
        let aims = c1 == FD && (!g.k.turn || c0 == FD);
        let arm = !g.k.ab || (pid >> AB_BIT) & 1 == 1;
        let live = g.eff() == M3::Live;
        // the lane to keep, first choice first: the named one; else the sell profile's lanes in force for this position, the fallback, the fan-out
        let lanes: Vec<String> = if !g.k.one { Vec::new() } else if let Some(l) = &g.k.lane { vec![l.clone()] } else {
            self.ps73.sx(pid).map(|s| s.lanes.iter().map(|l| l.name.clone()).collect::<Vec<_>>()).unwrap_or_default().into_iter()
                .chain(SELL_FALLBACK.get().map(|p| p.name.clone())).chain(SELL_FANOUT.get().into_iter().flatten().map(|p| p.name.clone())).collect() };
        let on = aims && arm && live && !(g.k.one && lanes.is_empty());
        r["fd_sell"] = serde_json::json!({"on": on, "applies": aims, "mode": g.eff().s(), "tips": if g.k.one { "one" } else { "none" }, "lane": lanes.first(), "c0": c0, "c1": c1});
        if g.k.ab { r["fd_sell"]["ab"] = (if arm { "odd" } else { "even" }).into(); }
        let g = &mut self.bh90.fd94;
        g.n.decided += 1;
        if !aims { return; }
        g.n.aimed += 1;
        if !arm { g.n.base += 1; return; }
        if !live { g.n.would += 1; return; }
        if !on { return; }
        g.n.on += 1;
        if g.pos.insert(pid, Fd94 { lanes }).is_none() { g.pos_q.push_back(pid); }
        while g.pos_q.len() > KEEP { if let Some(o) = g.pos_q.pop_front() { g.pos.remove(&o); } }
        if g.n.on >= g.k.max {
            g.budget = true;
            let (n, m) = (g.n.on, g.k.max);
            self.fd94_out(false, serde_json::json!({"key": "fd_sell_tip", "err": "count reached", "kept": "log", "n": n, "max": m}), format!("  {NAME} STOPPED after {n} sells (\"fd_sell_tip_max\" {m}): back to log until the key reads something else"));
        }
    }
    pub(super) fn fd94_status(&self) -> String {
        let g = &self.bh90.fd94;
        if !g.used { return String::new(); }
        format!(" | {NAME} {}: exits {}, aimed at Firedancer {}, sent with {} {}, base arm {}, log would {}", g.eff().s(), g.n.decided, g.n.aimed, if g.k.one { "one tip" } else { "no tip" }, g.n.on, g.n.base, g.n.would)
    }
    pub(super) fn fd94_fs(&self) -> Option<serde_json::Value> { self.bh90.fd94.used.then(|| self.fd94_state()) }
    pub(super) fn fd94_finish(&self) -> Option<serde_json::Value> {
        let g = &self.bh90.fd94;
        g.used.then(|| serde_json::json!({"state": self.fd94_state(), "decided": g.n.decided, "aimed": g.n.aimed, "base": g.n.base, "on": g.n.on, "would": g.n.would, "ctl_errors": g.ctl_errors}))
    }
}

#[cfg(test)]
#[path = "dip94_fdsell_tests.rs"]
mod dip94_fdsell_tests;
