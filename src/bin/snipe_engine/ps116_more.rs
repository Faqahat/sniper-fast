// =====================================================================================================================
// dip113 MORE TRIES for SELLER and SELLER2: a number of tries a coin-slot by the KIND OF LEADER of the slot they are for, and lanes of their own for the tries beyond the
// usual number. None of the keys = the engine without this part byte for byte.
//   "sl1_tries_by" · "sl2_tries_by"          {"bam": 14, "harmonic": 26, "jito": 26}: each 1..26, a kind that is not named = as without the key (the send plan's
//                                             number, else the arm's own). A named number goes before the plan's. SELLER2: never above "sl2_max_tries" (refused aloud)
//   "sl1_extra_lanes" · "sl2_extra_lanes"    ["0slot-ps", ..]: lanes the EXTRA tries may take as well, ONLY after every usual lane had no room. ONLY 0slot AND glaive LANES: nozomi is refused by name, kind and host. Only names the start command
//                                             opened with --presend-live-extra-lanes a+b (absent = none opened, the key is refused aloud). The usual tries never take one
// EXTRA TRY = the coin-slot's try number is above the usual one ("sl1_tries" / "sl2_k").
// NEVER IN FRONT OF T2 / RA / BOTH: SELLER's and SELLER2's queues stand behind all theirs; a lane is taken only with room above its reserve (`rate_ok`); while one of them has
// an armed window a slot of more than 13 tries falls to 8 (SELLER2: "sl2_give_way" as ever; SELLER: the same rule, only while "sl1_tries_by" is written).
// an EXTRA try also leaves half of the lane's own limit a second free ("extra_keeps_half").
// COUNTED: extra tries due, sent, left out by reason, failed with their fees; the usual ones of the same arm beside them (status "more", only while a key is there).
// =====================================================================================================================
use super::*;
use arbx::seller::two::load::{give_to, GW_TRUE};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, AtomicU8};
use std::sync::OnceLock;

pub const TOP: u64 = 26;
/// the kinds a number can be named for, as the send plan calls them
pub const KINDS_BY: [&str; 3] = ["bam", "harmonic", "jito"];
/// the start option: lanes opened for the extra tries alone
pub const FLAG: &str = "--presend-live-extra-lanes";
/// their class among the sender's routes (no leader has it)
pub const CLASS: &str = "+extra";
static NAMES: OnceLock<Vec<String>> = OnceLock::new();
/// "a+b" -> the names, sorted, once each
pub fn names_of(spec: &str) -> Vec<String> { let mut v: Vec<String> = spec.split(['+', ',']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(); v.sort(); v.dedup(); v }
/// THE LANES AN EXTRA TRY MAY EVER TAKE, by their provider: these two and no other
pub const MAY: [(&str, arbx::config::SendKind); 2] = [("0slot", arbx::config::SendKind::ZeroSlot), ("glaive", arbx::config::SendKind::Glaive)];
const NOZOMI: &str = "nozomi must not carry extra tries: its FAQ says not to send transactions that are expected to fail, and it carries our sales";
/// may a lane of this name (and, once it is built, of this kind and host) carry extra tries? NOZOMI NEVER, whatever the entry is called: most extra tries fail on purpose
pub fn may(name: &str, built: Option<(arbx::config::SendKind, &str)>) -> std::result::Result<(), String> {
    let nz = |s: &str| { let s = s.to_ascii_lowercase(); s.contains("nozomi") || s.contains("temporal") };
    if nz(name) || built.is_some_and(|b| b.0 == arbx::config::SendKind::Nozomi || nz(b.1)) { return Err(format!("{name}: {NOZOMI}")); }
    let k = MAY.iter().find(|m| name == m.0 || name.strip_prefix(m.0).is_some_and(|r| r.starts_with('-')));
    if k.is_none_or(|k| built.is_some_and(|b| b.0 != k.1)) { return Err(format!("{name}: only {} lanes may carry extra tries", MAY.map(|m| m.0).join(" and "))); }
    Ok(())
}
/// the start option's names, checked (nothing is opened when one of them is refused)
pub fn asked(spec: &str) -> std::result::Result<Vec<String>, String> {
    let v = names_of(spec); if v.is_empty() || v.len() > 64 { return Err(format!("{FLAG} needs lane names: a+b")); }
    for n in &v { may(n, None).map_err(|e| format!("{FLAG}: {e}"))?; } Ok(v)
}
/// a lane that a route has already is no extra lane (it would get a second allowance here, past the first one's reserve)
pub fn apart<'a>(names: &[String], routes: impl Iterator<Item = &'a str>) -> std::result::Result<(), String> { let mut r = routes; match r.find(|n| names.iter().any(|x| x == n)) { Some(n) => Err(format!("{FLAG}: {n} is a lane of the run's routes already")), None => Ok(()) } }
pub fn open(v: Vec<String>) { let _ = NAMES.set(v); }
pub fn opened() -> &'static [String] { NAMES.get().map_or(&[][..], |v| v.as_slice()) }

/// "sl?_tries_by"
pub fn parse_by(x: &serde_json::Value) -> std::result::Result<[u8; 3], String> {
    let e = || format!("{{\"bam\": n, \"harmonic\": n, \"jito\": n}}, each 1..{TOP}, at least one");
    let o = x.as_object().filter(|o| !o.is_empty()).ok_or_else(e)?;
    let mut r = [0u8; 3];
    for (k, v) in o { r[KINDS_BY.iter().position(|b| b == k).ok_or_else(e)?] = v.as_u64().filter(|n| (1..=TOP).contains(n)).ok_or_else(e)? as u8; }
    Ok(r)
}
pub fn said_by(b: &[u8; 3]) -> serde_json::Value { if *b == [0; 3] { "off".into() } else { KINDS_BY.iter().zip(b).filter(|x| *x.1 > 0).map(|(k, n)| (k.to_string(), serde_json::Value::from(*n))).collect::<serde_json::Map<_, _>>().into() } }
/// "sl?_extra_lanes" against the lanes that are open -> the mask over them
pub fn parse_lanes(x: &serde_json::Value, open: &[String]) -> std::result::Result<u64, String> {
    let v = x.as_array().ok_or("a list of lane names")?;
    let mut m = 0;
    for l in v {
        let l = l.as_str().ok_or("a list of lane names")?;
        may(l, None)?;
        m |= match open.iter().position(|o| o == l) { Some(i) if i < 64 => 1u64 << i, _ => return Err(format!("\"{l}\" was not opened at the start ({FLAG}: {})", if open.is_empty() { "none".into() } else { open.join("+") })) };
    }
    Ok(m)
}
pub fn said_lanes(m: u64) -> serde_json::Value { opened().iter().enumerate().filter(|(i, _)| *i < 64 && m & (1 << i) != 0).map(|(_, n)| n.clone()).collect::<Vec<_>>().into() }

/// THE LANE'S OWN LIMIT (its [[send]] max_per_sec, a rolling second; `room`: free now, in all) has no reserve of its own: `rate_ok` keeps half of the run's bucket only. An
/// extra try leaves half of the lane's limit free too: T2, RE-ARM and BOTH (and the arms' usual tries) find it a moment later. Never asked of a usual try, nor of the extra tries' own lanes
pub fn half(room: Option<(usize, usize)>) -> std::result::Result<(), &'static str> { match room { Some((free, all)) if free < 1 + all / 2 => Err("extra_keeps_half"), _ => Ok(()) } }
/// for the arm's "LIVE" line, which a person reads before he says yes: the numbers by leader and the extra lanes ("" without the keys)
pub fn words(by: &[u8; 3], lanes: u64) -> String {
    if *by == [0; 3] && lanes == 0 { return String::new(); }
    let l = KINDS_BY.iter().zip(by).filter(|x| *x.1 > 0).map(|(k, n)| format!("{n} on {k}")).collect::<Vec<_>>();
    let x = said_lanes(lanes).as_array().map(|v| v.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("+")).unwrap_or_default();
    format!(" ({}{}{})", if l.is_empty() { String::new() } else { format!("BUT {}", l.join(", ")) }, if l.is_empty() || lanes == 0 { "" } else { "; " }, if lanes == 0 { String::new() } else { format!("the ones beyond the usual number on {x} too") })
}

/// one arm's part between the main loop (keys) and the sender
#[derive(Default)]
pub struct More { by: [AtomicU8; 3], base: AtomicU32, lanes: AtomicU64, /// a key of this part is there (the sender's one question without it)
    on: AtomicBool, /// extra tries that were due / signed; signed on a lane of their own
    pub due: AtomicU64, pub sent: AtomicU64, pub own_lane: AtomicU64, usual: AtomicU64, gave: AtomicU64, left: Mutex<BTreeMap<&'static str, u64>>, /// the signatures of the extra tries, by the slot they are for
    sigs: Mutex<VecDeque<(u64, [u8; 8])>>, fail: [AtomicU64; 4] }
impl More {
    /// the main loop: what the keys say now; `base`: the usual number of tries
    pub fn set(&self, by: [u8; 3], base: u32, lanes: u64) {
        for (a, b) in self.by.iter().zip(by) { a.store(b, Ordering::Relaxed); }
        self.base.store(base, Ordering::Relaxed); self.lanes.store(lanes, Ordering::Relaxed);
        self.on.store(by != [0; 3] || lanes != 0, Ordering::Release);
    }
    #[inline]
    pub fn is_on(&self) -> bool { self.on.load(Ordering::Acquire) }
    /// the number named for the leader of `slot` (None: not named)
    pub fn number(&self, slot: u64) -> Option<u32> {
        if !self.is_on() || self.by.iter().all(|b| b.load(Ordering::Relaxed) == 0) { return None; }
        let (_, client) = lat::leader_of(slot)?;
        self.of_class(lat::class(&client))
    }
    pub fn of_class(&self, class: &str) -> Option<u32> { let i = KINDS_BY.iter().position(|k| *k == class)?; Some(self.by[i].load(Ordering::Relaxed) as u32).filter(|n| *n > 0) }
    /// is this try beyond the usual number?
    #[inline]
    pub fn extra(&self, sent: u32) -> bool { self.is_on() && sent > self.base.load(Ordering::Relaxed) }
    #[inline]
    pub fn lanes(&self) -> u64 { self.lanes.load(Ordering::Relaxed) }
    /// SELLER's number of tries for a slot: the named one, down to 8 while T2, RA or BOTH has an armed window; no number named: `plan` as ever
    pub fn seller(&self, slot: u64, plan: Option<u32>, others: bool) -> Option<u32> {
        let Some(n) = self.number(slot) else { return plan };
        Some(match give_to(GW_TRUE, n).filter(|_| others) { Some(t) => { self.gave.fetch_add(1, Ordering::Relaxed); t } None => n })
    }
    /// SELLER, a slot that began with more: such a window came up while its tries go out (true: this one is left out)
    pub fn cut(&self, slot: u64, sent: u32, of: u32, others: bool) -> bool {
        if !others || self.number(slot).is_none() || give_to(GW_TRUE, of).is_none_or(|t| sent <= t) { return false; }
        self.leave("gave_way"); true
    }
    pub fn note_due(&self) { self.due.fetch_add(1, Ordering::Relaxed); }
    pub fn leave(&self, why: &'static str) { *self.left.lock().unwrap_or_else(|e| e.into_inner()).entry(why).or_default() += 1; }
    pub fn signed(&self, slot: u64, sig: &[u8; 64], extra: bool, own_lane: bool) {
        if !extra { self.usual.fetch_add(1, Ordering::Relaxed); return; }
        self.sent.fetch_add(1, Ordering::Relaxed); if own_lane { self.own_lane.fetch_add(1, Ordering::Relaxed); }
        let mut g = self.sigs.lock().unwrap_or_else(|e| e.into_inner());
        while g.front().is_some_and(|x| x.0 + 2_000 < slot) || g.len() > 60_000 { g.pop_front(); }
        g.push_back((slot, sig[..8].try_into().unwrap()));
    }
    /// the main loop: a try of this arm failed on chain and cost `fee`
    pub fn failed(&self, sig: &[u8; 64], fee: u64) {
        let i = if self.sigs.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().any(|x| x.1 == sig[..8]) { 2 } else { 0 };
        self.fail[i].fetch_add(1, Ordering::Relaxed); self.fail[i + 1].fetch_add(fee, Ordering::Relaxed);
    }
    /// the status' part (None: no key of this part was ever there)
    pub fn json(&self) -> Option<serde_json::Value> {
        let n = |x: &AtomicU64| x.load(Ordering::Relaxed);
        if !self.is_on() && n(&self.due) == 0 && n(&self.sent) == 0 { return None; }
        let sol = |x: u64| x as f64 / 1e9;
        Some(serde_json::json!({"tries_by": said_by(&[0, 1, 2].map(|i| self.by[i].load(Ordering::Relaxed))), "extra_lanes": said_lanes(self.lanes()), "usual": self.base.load(Ordering::Relaxed), "extra_due": n(&self.due), "extra_sent": n(&self.sent),
            "extra_on_own_lanes": n(&self.own_lane), "extra_left_out": *self.left.lock().unwrap_or_else(|e| e.into_inner()), "slots_gave_way": n(&self.gave), "usual_sent": n(&self.usual),
            "failed": {"usual": n(&self.fail[0]), "usual_fees": sol(n(&self.fail[1])), "extra": n(&self.fail[2]), "extra_fees": sol(n(&self.fail[3]))}}))
    }
}
impl PsLive {
    /// a try failed on chain: an arm with a key of this part counts it apart, extra or usual (nothing without a key)
    pub(super) fn more_failed(&self, w: u64, sig: &[u8; 64], fee: u64) { if self.x90.any { if let Some(m) = self.x90_arm_of(w).and_then(|a| self.sh.f47.more(a)).filter(|m| m.is_on()) { m.failed(sig, fee); } } }
}
#[cfg(test)]
#[path = "dip113_more_tests.rs"]
mod dip113_more_tests;
