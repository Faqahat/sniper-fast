// =====================================================================================================================
// dip63 SEND PROFILES (pure; DESIGN.md 6.1 / 6.2): named send recipes in a JSON file, chosen per arm by the control file's
// "send_<arm>" / "send_<arm>_ab" keys (src/bin/snipe_engine/sendctl.rs). This file only PARSES, VALIDATES and PLANS: nothing here
// sends, and no arm reads a profile until a later dip63 part wires the sender. "base" is not a profile: it means "the arm's dip62s
// code path, untouched".
//
// The file (re-read on its mtime; a bad file is refused AS A WHOLE and the old one stays):
//   {"send_profiles": 1, "note": "...",
//    "profiles": {"<name>": {
//        "use": "presend" | "reactive"          absent presend
//        "shape": "v3" | "lean"                 absent v3 (today's try layout; lean = presend_lean.rs, presend only)
//        "cu_limit": 20000..400000
//        "cu_price": {"fixed": N} | {"ladder": {"min": A, "max": B, "levels": 2..32, "dist": "log" | "lin", "top": [PRICE, SHARE]}}
//                                               (micro-lamports; presend <= 1,000,000, reactive <= 100,000,000; reactive: fixed only)
//        "intents": 1..16, "copies": 1..16      k = intents x copies <= 64 tries per armed slot ("k", if given, must equal it)
//        "spacing": "even" | "front:N"  or  "front": N     N extra intents in the first armed slot (0..16; (intents + N) x copies <= 64)
//        "lanes": [{"lane": "<[[send]] name>", "w": 1..1000, "tip": lamports?}, ...]   1..16 distinct enabled lanes; a pre-send profile
//                                               only "-ps" lanes, a reactive one only reactive lanes; tip >= the lane kind's minimum
//                                               (config.rs SendKind::min_tip) and <= 0.01 SOL; absent = the lane's own tip
//        "tip": "lane"                          (the only value: per-lane tips as above)
//        "deadline_slots": 1..4, "max_per_sec": 1..200
//        "loaded_data_limit": 13 MiB..64 MiB    absent = the run's
//        "setup_lane": "<lane>"                 the lean shape's setup tx lane; absent "staked-rpc" (checked for lean profiles)
//        "note": "..."}}}
// The file's id = FNV-1a 64 of its bytes (records and lines carry it as 16 hex digits; the line shows the first 8).
//
// Plans: `ladder` (the CU price of each copy in a slot: copy c of intent j takes level (j x copies + c) % levels), `lane_plan`
// (smooth weighted rotation: over any full cycle of sum(w) copies each lane gets exactly its weight), `ab_cell` (splitmix64(FNV-1a 64) % n of a
// window id / mint: stable across restarts and builds).
// =====================================================================================================================
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const NAME_MAX: usize = 24;
pub const CU_LIMIT: (u32, u32) = (20_000, 400_000);
pub const INTENTS_MAX: u32 = 16;
pub const COPIES_MAX: u32 = 16;
pub const K_MAX: u32 = 64;
pub const FRONT_MAX: u32 = 16;
pub const DEADLINE: (u64, u64) = (1, 4);
pub const RATE: (u32, u32) = (1, 200);
pub const LEVELS: (u32, u32) = (2, 32);
pub const LANES_MAX: usize = 16;
pub const WEIGHT_MAX: u32 = 1000;
pub const PROFILES_MAX: usize = 64;
/// a pre-send try's CU price ceiling (the engine's pre-send fee A/B limit) and a reactive buy's (the "lr1_cu_price" key's)
pub const PRICE_MAX_PRESEND: u64 = 1_000_000;
pub const PRICE_MAX_REACTIVE: u64 = 100_000_000;
/// a lane tip's ceiling (0.01 SOL, as --presend-live-ab-tip-lamports)
pub const TIP_MAX: u64 = 10_000_000;
/// the loaded-accounts data limit's range (speed16 LL_MIN / LL_MAX: the pump program alone loads ~10.5 MB)
pub const LOADED: (u32, u32) = (13 << 20, 64 << 20);
pub const SETUP_LANE_DEF: &str = "staked-rpc";
/// "base" = the arm's dip62s code path, never a profile name
pub const BASE: &str = "base";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape { V3, Lean }
impl Shape { pub fn s(self) -> &'static str { match self { Shape::V3 => "v3", Shape::Lean => "lean" } } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use { Presend, Reactive }
impl Use { pub fn s(self) -> &'static str { match self { Use::Presend => "presend", Use::Reactive => "reactive" } } }

#[derive(Clone, Debug, PartialEq)]
pub enum CuPrice {
    Fixed(u64),
    /// `levels` prices from `min` to `max` (both included), log or linear spacing; at least `top_share` of a slot's copies at or above
    /// `top_price` (top_price 0 / share 0: no such requirement)
    Ladder { min: u64, max: u64, levels: u32, log: bool, top_price: u64, top_share: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct LaneW { pub lane: String, pub w: u32, pub tip: Option<u64> }

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub use_: Use,
    pub shape: Shape,
    pub cu_limit: u32,
    pub cu_price: CuPrice,
    pub intents: u32,
    pub copies: u32,
    /// extra intents in the first armed slot (0 = "even")
    pub front: u32,
    pub lanes: Vec<LaneW>,
    pub deadline_slots: u64,
    pub max_per_sec: u32,
    pub loaded_data_limit: Option<u32>,
    pub setup_lane: String,
}
impl Profile {
    /// tries per armed slot
    pub fn k(&self) -> u32 { self.intents * self.copies }
    /// the CU price of copy `copy` of intent `intent` (a ladder: level (intent x copies + copy) % levels)
    pub fn copy_price(&self, intent: u32, copy: u32) -> u64 {
        let lv = levels(&self.cu_price);
        lv[((intent as usize) * self.copies as usize + copy as usize) % lv.len()]
    }
    /// dip63 part 4: THE PRICE A COPY IS SIGNED WITH: its ladder level (`copy_price`) + `m` micro-lamports, `m` = the window's running
    /// copy index (0, 1, 2, ... over every copy the window planned, a rate_skip included). Two copies of one window never sign the same
    /// message: a slot with more copies than ladder levels (or a fixed price) repeats a level, and two such copies on the same lane, the
    /// same tip account and the same limit were byte-identical (one signature, one try lost). The level is kept (a few micro-lamports on
    /// a ladder whose levels are thousands apart; the top share is unchanged: the price only rises)
    pub fn signed_price(&self, intent: u32, copy: u32, m: u64) -> u64 { self.copy_price(intent, copy).saturating_add(m) }
    /// the highest CU price any copy pays (the lean setup tx's price)
    pub fn top_price(&self) -> u64 { levels(&self.cu_price).last().copied().unwrap_or(0) }
    pub fn json(&self) -> Value {
        let cp = match &self.cu_price {
            CuPrice::Fixed(p) => serde_json::json!({"fixed": p}),
            CuPrice::Ladder { min, max, levels, log, top_price, top_share } =>
                serde_json::json!({"ladder": {"min": min, "max": max, "levels": levels, "dist": if *log { "log" } else { "lin" }, "top": [top_price, top_share]}}),
        };
        serde_json::json!({"use": self.use_.s(), "shape": self.shape.s(), "cu_limit": self.cu_limit, "cu_price": cp, "intents": self.intents, "copies": self.copies, "k": self.k(),
            "front": self.front, "lanes": self.lanes.iter().map(|l| serde_json::json!({"lane": l.lane, "w": l.w, "tip": l.tip})).collect::<Vec<_>>(),
            "deadline_slots": self.deadline_slots, "max_per_sec": self.max_per_sec, "loaded_data_limit": self.loaded_data_limit, "setup_lane": self.setup_lane})
    }
}

/// a [[send]] lane as the run has it: name, a pre-send ("-ps") lane, enabled in the TOML, its kind's minimum tip, its kind (the
/// TOML's `kind`, e.g. "helius", "jito-bundle"; "" = not known: never refused for its kind)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneInfo { pub name: String, pub ps: bool, pub enabled: bool, pub min_tip: u64, pub kind: String }
impl LaneInfo {
    /// a lane named "<x>-ps" is a pre-send lane (the engine's convention: parse_routes refuses the reactive lanes for pre-send tries)
    pub fn of(name: &str, enabled: bool, min_tip: u64) -> LaneInfo { LaneInfo::of_kind(name, enabled, min_tip, "") }
    /// dip63 part 2: with the lane's kind (the run's lanes: sendctl::SendCtl::lanes_of)
    pub fn of_kind(name: &str, enabled: bool, min_tip: u64, kind: &str) -> LaneInfo {
        LaneInfo { name: name.to_string(), ps: name.ends_with("-ps"), enabled, min_tip, kind: kind.to_string() }
    }
    /// a bundle lane (a profile sends single transactions: refused in any profile, as a copy lane or the setup lane)
    pub fn bundle(&self) -> bool { BUNDLE_KINDS.contains(&self.kind.as_str()) }
}

/// dip63 part 2: the [[send]] kinds that take bundles, never a profile's lane (`send_one` frames every JSON lane as sendTransaction)
pub const BUNDLE_KINDS: [&str; 2] = ["jito-bundle", "harmonic-bundle"];

#[derive(Clone, Debug, PartialEq)]
pub struct ProfileFile { pub id: u64, pub profiles: BTreeMap<String, Arc<Profile>> }
impl ProfileFile {
    pub fn empty() -> ProfileFile { ProfileFile { id: fnv1a64(b""), profiles: BTreeMap::new() } }
    pub fn get(&self, name: &str) -> Option<&Arc<Profile>> { self.profiles.get(name) }
    pub fn names(&self) -> Vec<String> { self.profiles.keys().cloned().collect() }
    /// the id as the records / lines show it (16 hex digits; lines: the first 8)
    pub fn id_hex(&self) -> String { format!("{:016x}", self.id) }
}

/// FNV-1a 64
pub fn fnv1a64(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in b { h ^= *x as u64; h = h.wrapping_mul(0x0000_0100_0000_01b3); }
    h
}

/// splitmix64's finalizer (a 64-bit mixer: every input bit moves every output bit)
pub fn mix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// a window's / mint's A/B cell among `n` (stable: splitmix64 of the FNV-1a 64 of the key, mod n; n 0 -> 0). dip63 part 3: FNV alone made
/// a 2-cell A/B of window ids (8 LE bytes, high bytes 0) almost exactly the id's parity (FNV's multiplier is odd); the finalizer mixes it
pub fn ab_cell(key: &[u8], n: usize) -> usize { if n == 0 { 0 } else { (mix64(fnv1a64(key)) % n as u64) as usize } }

/// a profile / A/B name: [a-z0-9_]{1,24}, not "base"
pub fn name_ok(s: &str) -> bool { !s.is_empty() && s.len() <= NAME_MAX && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_') }

/// the distinct price levels of a CU price (Fixed: one); integer micro-lamports, ascending
pub fn levels(cp: &CuPrice) -> Vec<u64> {
    match *cp {
        CuPrice::Fixed(p) => vec![p],
        CuPrice::Ladder { min, max, levels, log, .. } => {
            let n = levels.max(1) as usize;
            if n == 1 { return vec![min]; }
            (0..n).map(|i| {
                if i == 0 { return min; }
                if i == n - 1 { return max; }
                let f = i as f64 / (n - 1) as f64;
                let x = if log && min > 0 { min as f64 * (max as f64 / min as f64).powf(f) } else { min as f64 + (max as f64 - min as f64) * f };
                x.round() as u64
            }).collect()
        }
    }
}

/// the CU prices of `n` copies in a slot, in copy order (copy i = intent j's copy c with i = j x copies + c): level i % levels
pub fn ladder(cp: &CuPrice, n: usize) -> Vec<u64> {
    let lv = levels(cp);
    (0..n).map(|i| lv[i % lv.len()]).collect()
}

/// the share of a slot's `k` copies at or above `price`
pub fn share_at_or_above(cp: &CuPrice, k: usize, price: u64) -> f64 {
    if k == 0 { return 0.0; }
    ladder(cp, k).iter().filter(|p| **p >= price).count() as f64 / k as f64
}

/// THE LANE PLAN: `n` copies' lanes (indices into p.lanes) by smooth weighted rotation (each step: every lane gains its weight, the
/// largest current value takes the copy and pays the total), started `seed` steps into the cycle. Over any sum(w) consecutive copies
/// every lane gets exactly its weight, spread out (a weight-2 lane of 3 never twice in a row unless it must)
pub fn lane_plan(p: &Profile, n: usize, seed: u64) -> Vec<usize> {
    let w: Vec<i64> = p.lanes.iter().map(|l| l.w.max(1) as i64).collect();
    if w.is_empty() { return Vec::new(); }
    let total: i64 = w.iter().sum();
    let mut cur = vec![0i64; w.len()];
    let mut cycle = Vec::with_capacity(total as usize);
    for _ in 0..total {
        for (c, x) in cur.iter_mut().zip(&w) { *c += x; }
        let (best, _) = cur.iter().enumerate().fold((0usize, i64::MIN), |(bi, bv), (i, v)| if *v > bv { (i, *v) } else { (bi, bv) });
        cur[best] -= total;
        cycle.push(best);
    }
    let off = (seed % total as u64) as usize;
    (0..n).map(|i| cycle[(off + i) % cycle.len()]).collect()
}

/// dip63 part 2: the lane plan's full cycle (sum(w) copies, seed 0): copy m of a window with seed s goes to cycle[(s + m) % len]
/// (= lane_plan(p, n, s)[m]: one allocation per window, none per copy)
pub fn lane_cycle(p: &Profile) -> Vec<usize> {
    let total: u64 = p.lanes.iter().map(|l| l.w.max(1) as u64).sum();
    lane_plan(p, total as usize, 0)
}

/// dip63 part 2: one copy of a slot's plan: intent `intent` (0.. in the slot), copy `copy` of it, its CU price (the ladder level
/// (intent x copies + copy) % levels; the sender signs it at `Profile::signed_price`: + the window's running copy index), its offset from the slot's first intent (ns; an intent's copies go back to back)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanCopy { pub intent: u32, pub copy: u32, pub price: u64, pub at_ns: u64 }

/// dip63 part 2: THE PLAN OF ONE ARMED SLOT (pure; the sender's pace keeps the same spacing): `intents` intents (+ `front` in the
/// window's first armed slot) spread evenly over `slot_ns` (intent j at j x slot_ns / n), each with `copies` copies
pub fn slot_plan(p: &Profile, first: bool, slot_ns: u64) -> Vec<PlanCopy> {
    let n = p.intents + if first { p.front } else { 0 };
    let mut v = Vec::with_capacity((n * p.copies) as usize);
    for j in 0..n {
        for c in 0..p.copies { v.push(PlanCopy { intent: j, copy: c, price: p.copy_price(j, c), at_ns: slot_ns * j as u64 / n.max(1) as u64 }); }
    }
    v
}

// ---------------------------------------------------------------------------------------------------------------- parse

const TOP_KEYS: [&str; 3] = ["send_profiles", "profiles", "note"];
const KEYS: [&str; 16] = ["use", "shape", "cu_limit", "cu_price", "k", "intents", "copies", "spacing", "front", "lanes", "tip", "deadline_slots", "max_per_sec", "loaded_data_limit", "setup_lane", "note"];

fn int_in(v: &Value, what: &str, lo: u64, hi: u64) -> Result<u64, String> {
    v.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("{what}: {v} (an integer {lo}..{hi})"))
}

/// parse and validate a whole profile file against the run's lanes. Any error refuses the WHOLE file (Err: why, naming the profile)
pub fn parse(bytes: &[u8], lanes: &[LaneInfo]) -> Result<ProfileFile, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not a JSON object")?;
    if let Some(k) = o.keys().find(|k| !TOP_KEYS.contains(&k.as_str())) { return Err(format!("unknown top-level key \"{k}\" (send_profiles, profiles, note)")); }
    match o.get("send_profiles") { Some(x) if x.as_u64() == Some(1) => {} x => return Err(format!("\"send_profiles\": {} (must be 1)", x.map_or("absent".to_string(), |x| x.to_string()))) }
    let ps = o.get("profiles").and_then(Value::as_object).ok_or("\"profiles\": absent or not an object")?;
    if ps.len() > PROFILES_MAX { return Err(format!("{} profiles (at most {PROFILES_MAX})", ps.len())); }
    let mut out = BTreeMap::new();
    for (name, pv) in ps {
        if name == BASE { return Err("profile \"base\": the name is reserved (base = the arm's own dip62s path)".into()); }
        if !name_ok(name) { return Err(format!("profile \"{name}\": a name is [a-z0-9_], 1..{NAME_MAX} characters")); }
        let p = profile(name, pv, lanes).map_err(|e| format!("profile \"{name}\": {e}"))?;
        out.insert(name.clone(), Arc::new(p));
    }
    Ok(ProfileFile { id: fnv1a64(bytes), profiles: out })
}

fn profile(name: &str, pv: &Value, lanes: &[LaneInfo]) -> Result<Profile, String> {
    let o: &Map<String, Value> = pv.as_object().ok_or("not an object")?;
    if let Some(k) = o.keys().find(|k| !KEYS.contains(&k.as_str())) { return Err(format!("unknown key \"{k}\"")); }
    let req = |k: &str| o.get(k).filter(|x| !x.is_null()).ok_or_else(|| format!("\"{k}\" is required"));
    let use_ = match o.get("use").and_then(Value::as_str) { None if o.get("use").is_none() => Use::Presend, Some("presend") => Use::Presend, Some("reactive") => Use::Reactive,
        _ => return Err(format!("\"use\": {} (presend | reactive)", o["use"])) };
    let shape = match o.get("shape").and_then(Value::as_str) { None if o.get("shape").is_none() => Shape::V3, Some("v3") => Shape::V3, Some("lean") => Shape::Lean,
        _ => return Err(format!("\"shape\": {} (v3 | lean)", o["shape"])) };
    if use_ == Use::Reactive && shape == Shape::Lean { return Err("a reactive profile is v3 (the lean shape is pre-send only)".into()); }
    let cu_limit = int_in(req("cu_limit")?, "\"cu_limit\"", CU_LIMIT.0 as u64, CU_LIMIT.1 as u64)? as u32;
    let intents = int_in(req("intents")?, "\"intents\"", 1, INTENTS_MAX as u64)? as u32;
    let copies = int_in(req("copies")?, "\"copies\"", 1, COPIES_MAX as u64)? as u32;
    let k = intents * copies;
    if k > K_MAX { return Err(format!("k = intents x copies = {intents} x {copies} = {k} (at most {K_MAX} tries per armed slot)")); }
    if let Some(kv) = o.get("k") { if kv.as_u64() != Some(k as u64) { return Err(format!("\"k\": {kv} but intents x copies = {k}")); } }
    if use_ == Use::Reactive && copies != 1 { return Err(format!("\"copies\": {copies} (a reactive profile sends ONE signed buy to its lanes: copies 1)")); }
    // spacing
    let f1 = match o.get("spacing") {
        None => None,
        Some(Value::String(s)) if s == "even" => Some(0),
        Some(Value::String(s)) if s.starts_with("front:") => Some(s[6..].trim().parse::<u32>().ok().filter(|n| (1..=FRONT_MAX).contains(n)).ok_or_else(|| format!("\"spacing\": \"{s}\" (front:N, N 1..{FRONT_MAX})"))?),
        Some(x) => return Err(format!("\"spacing\": {x} (\"even\" | \"front:N\")")),
    };
    let f2 = match o.get("front") { None => None, Some(x) => Some(int_in(x, "\"front\"", 0, FRONT_MAX as u64)? as u32) };
    let front = match (f1, f2) { (Some(a), Some(b)) if a != b => return Err(format!("\"spacing\" front {a} and \"front\" {b} disagree")), (a, b) => a.or(b).unwrap_or(0) };
    if (intents + front) * copies > K_MAX { return Err(format!("the first armed slot: (intents + front) x copies = {} (at most {K_MAX})", (intents + front) * copies)); }
    // the CU price
    let pmax = if use_ == Use::Presend { PRICE_MAX_PRESEND } else { PRICE_MAX_REACTIVE };
    let cp = req("cu_price")?.as_object().ok_or("\"cu_price\": {\"fixed\": N} | {\"ladder\": {...}}")?;
    let cu_price = match (cp.get("fixed"), cp.get("ladder"), cp.len()) {
        (Some(f), None, 1) => CuPrice::Fixed(int_in(f, "\"cu_price\".fixed", 0, pmax)?),
        (None, Some(l), 1) => {
            if use_ == Use::Reactive { return Err("a reactive profile's \"cu_price\" is {\"fixed\": N} (one signed buy, one price)".into()); }
            ladder_of(l, pmax, k)?
        }
        _ => return Err("\"cu_price\": exactly one of {\"fixed\": N} | {\"ladder\": {...}}".into()),
    };
    // the lanes
    let lv = req("lanes")?.as_array().ok_or("\"lanes\": a list of {lane, w, tip?}")?;
    if lv.is_empty() || lv.len() > LANES_MAX { return Err(format!("\"lanes\": {} entries (1..{LANES_MAX})", lv.len())); }
    let mut ls: Vec<LaneW> = Vec::new();
    for e in lv {
        let eo = e.as_object().ok_or_else(|| format!("\"lanes\": {e} is not {{lane, w, tip?}}"))?;
        if let Some(k) = eo.keys().find(|k| !["lane", "w", "tip"].contains(&k.as_str())) { return Err(format!("\"lanes\": unknown key \"{k}\"")); }
        let lane = eo.get("lane").and_then(Value::as_str).ok_or_else(|| format!("\"lanes\": {e} has no \"lane\" name"))?.to_string();
        if ls.iter().any(|x| x.lane == lane) { return Err(format!("lane \"{lane}\" twice (give it one entry with a larger weight)")); }
        let w = match eo.get("w") { None => 1, Some(x) => int_in(x, &format!("lane \"{lane}\" \"w\""), 1, WEIGHT_MAX as u64)? as u32 };
        let info = lanes.iter().find(|l| l.name == lane).ok_or_else(|| format!("lane \"{lane}\" is not a [[send]] lane of this run"))?;
        if !info.enabled { return Err(format!("lane \"{lane}\" is not enabled in this run's TOML")); }
        if info.bundle() { return Err(format!("lane \"{lane}\" is a bundle lane (kind {}): a profile sends single transactions, never bundles", info.kind)); }
        match use_ {
            Use::Presend if !info.ps => return Err(format!("lane \"{lane}\" is a reactive lane (a pre-send profile takes only \"-ps\" lanes)")),
            Use::Reactive if info.ps => return Err(format!("lane \"{lane}\" is a pre-send lane (a reactive profile takes only reactive lanes)")),
            _ => {}
        }
        let tip = match eo.get("tip") {
            None | Some(Value::Null) => None,
            Some(x) => Some(int_in(x, &format!("lane \"{lane}\" \"tip\""), info.min_tip, TIP_MAX.max(info.min_tip))?),
        };
        ls.push(LaneW { lane, w, tip });
    }
    match o.get("tip") { None => {} Some(Value::String(s)) if s == "lane" => {} Some(x) => return Err(format!("\"tip\": {x} (only \"lane\": each lane's tip, or its own \"tip\")")) }
    let deadline_slots = int_in(req("deadline_slots")?, "\"deadline_slots\"", DEADLINE.0, DEADLINE.1)?;
    let max_per_sec = int_in(req("max_per_sec")?, "\"max_per_sec\"", RATE.0 as u64, RATE.1 as u64)? as u32;
    let loaded_data_limit = match o.get("loaded_data_limit") { None | Some(Value::Null) => None, Some(x) => Some(int_in(x, "\"loaded_data_limit\"", LOADED.0 as u64, LOADED.1 as u64)? as u32) };
    let given = o.get("setup_lane");
    let setup_lane = match given { None => SETUP_LANE_DEF.to_string(), Some(x) => x.as_str().map(String::from).ok_or_else(|| format!("\"setup_lane\": {x} (a [[send]] lane name)"))? };
    if shape == Shape::Lean || given.is_some() {
        let info = lanes.iter().find(|l| l.name == setup_lane).ok_or_else(|| format!("\"setup_lane\" \"{setup_lane}\" is not a [[send]] lane of this run"))?;
        if !info.enabled { return Err(format!("\"setup_lane\" \"{setup_lane}\" is not enabled in this run's TOML")); }
        if info.bundle() { return Err(format!("\"setup_lane\" \"{setup_lane}\" is a bundle lane (kind {}): the setup is one plain transaction", info.kind)); }
    }
    Ok(Profile { name: name.to_string(), use_, shape, cu_limit, cu_price, intents, copies, front, lanes: ls, deadline_slots, max_per_sec, loaded_data_limit, setup_lane })
}

fn ladder_of(l: &Value, pmax: u64, k: u32) -> Result<CuPrice, String> {
    let o = l.as_object().ok_or("\"ladder\": {min, max, levels, dist, top}")?;
    if let Some(x) = o.keys().find(|x| !["min", "max", "levels", "dist", "top"].contains(&x.as_str())) { return Err(format!("\"ladder\": unknown key \"{x}\"")); }
    let g = |x: &str| o.get(x).ok_or_else(|| format!("\"ladder\": \"{x}\" is required"));
    let min = int_in(g("min")?, "ladder \"min\"", 0, pmax)?;
    let max = int_in(g("max")?, "ladder \"max\"", 0, pmax)?;
    if min >= max { return Err(format!("ladder: min {min} must be below max {max}")); }
    let levels = int_in(g("levels")?, "ladder \"levels\"", LEVELS.0 as u64, LEVELS.1 as u64)? as u32;
    let log = match o.get("dist").and_then(Value::as_str) { None if o.get("dist").is_none() => true, Some("log") => true, Some("lin") => false, _ => return Err(format!("ladder \"dist\": {} (log | lin)", o["dist"])) };
    if log && min == 0 { return Err("ladder: a log ladder needs min >= 1".into()); }
    let (top_price, top_share) = match o.get("top") {
        None | Some(Value::Null) => (0, 0.0),
        Some(Value::Array(a)) if a.len() == 2 => {
            let p = int_in(&a[0], "ladder \"top\" price", 0, pmax)?;
            let s = a[1].as_f64().filter(|s| s.is_finite() && *s > 0.0 && *s <= 1.0).ok_or_else(|| format!("ladder \"top\" share: {} (above 0, at most 1)", a[1]))?;
            (p, s)
        }
        Some(x) => return Err(format!("ladder \"top\": {x} ([price, share])")),
    };
    let cp = CuPrice::Ladder { min, max, levels, log, top_price, top_share };
    let lv = levels_of_checked(&cp)?;
    if top_share > 0.0 {
        let sh = share_at_or_above(&cp, k as usize, top_price);
        if sh + 1e-9 < top_share {
            return Err(format!("ladder \"top\" [{top_price}, {top_share}]: only {:.3} of a slot's {k} copies are at or above {top_price} (levels {lv:?})", sh));
        }
    }
    Ok(cp)
}

/// a ladder's levels, refused when the integer levels are not strictly rising (too many levels for the range)
fn levels_of_checked(cp: &CuPrice) -> Result<Vec<u64>, String> {
    let lv = levels(cp);
    if lv.windows(2).any(|w| w[1] <= w[0]) { return Err(format!("ladder: the integer levels are not strictly rising ({lv:?}): fewer levels or a wider range")); }
    Ok(lv)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lanes() -> Vec<LaneInfo> {
        vec![LaneInfo::of("flashblock-ps", true, 100_000), LaneInfo::of("speedlanding-ps", true, 1_000_000), LaneInfo::of("bolt-ps", true, 1_000_000), LaneInfo::of("helius-ps", true, 5_000),
             LaneInfo::of("0slot-ps", false, 1_000_000), LaneInfo::of("astralane-ps", true, 10_000), LaneInfo::of("staked-rpc", true, 0), LaneInfo::of("nozomi", true, 1_000_000),
             LaneInfo::of("helius-swqos", true, 5_000)]
    }
    /// DESIGN 6.1's example file (+ a reactive profile)
    pub const EXAMPLE: &str = r#"{"send_profiles": 1,
     "profiles": {
       "lean12": {"shape": "lean", "cu_limit": 60000, "cu_price": {"fixed": 90000},
                  "k": 12, "intents": 12, "copies": 1, "spacing": "even",
                  "lanes": [{"lane": "flashblock-ps", "w": 2}, {"lane": "speedlanding-ps", "w": 2}, {"lane": "bolt-ps", "w": 1}],
                  "deadline_slots": 1, "max_per_sec": 40},
       "carpet36": {"shape": "lean", "cu_limit": 60000,
                    "cu_price": {"ladder": {"min": 10000, "max": 600000, "levels": 12, "dist": "log", "top": [280000, 0.25]}},
                    "k": 36, "intents": 3, "copies": 12, "spacing": "even",
                    "lanes": [{"lane": "flashblock-ps", "w": 16}, {"lane": "speedlanding-ps", "w": 8}, {"lane": "helius-ps", "w": 9},
                              {"lane": "bolt-ps", "w": 1}, {"lane": "astralane-ps", "w": 1}],
                    "tip": "lane", "deadline_slots": 1, "max_per_sec": 92},
       "react_fast": {"use": "reactive", "cu_limit": 120000, "cu_price": {"fixed": 3000000}, "intents": 1, "copies": 1,
                      "lanes": [{"lane": "nozomi", "w": 1, "tip": 1000000}, {"lane": "helius-swqos", "w": 1}], "deadline_slots": 1, "max_per_sec": 10}}}"#;

    fn with(name: &str, f: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(EXAMPLE).unwrap();
        f(&mut v["profiles"][name]);
        v.to_string()
    }
    fn refused(s: &str, want: &str) {
        match parse(s.as_bytes(), &lanes()) { Ok(_) => panic!("accepted, wanted a refusal with \"{want}\": {s}"), Err(e) => assert!(e.contains(want), "{e} (wanted \"{want}\")") }
    }

    #[test]
    fn sendprof_parses_the_design_example() {
        let f = parse(EXAMPLE.as_bytes(), &lanes()).unwrap();
        assert_eq!(f.names(), vec!["carpet36", "lean12", "react_fast"]);
        assert_eq!(f.id, fnv1a64(EXAMPLE.as_bytes()));
        let l = f.get("lean12").unwrap();
        assert_eq!((l.use_, l.shape, l.cu_limit, l.k(), l.front, l.deadline_slots, l.max_per_sec, l.setup_lane.as_str()), (Use::Presend, Shape::Lean, 60_000, 12, 0, 1, 40, "staked-rpc"));
        assert_eq!(l.cu_price, CuPrice::Fixed(90_000));
        let c = f.get("carpet36").unwrap();
        assert_eq!((c.intents, c.copies, c.k(), c.lanes.len()), (3, 12, 36, 5));
        let r = f.get("react_fast").unwrap();
        assert_eq!((r.use_, r.shape, r.lanes[0].tip, r.lanes[1].tip), (Use::Reactive, Shape::V3, Some(1_000_000), None));
        assert_eq!(f.id_hex().len(), 16);
        // the profile's json round-trips its values
        assert_eq!(c.json()["k"], 36);
    }

    #[test]
    fn sendprof_refusals() {
        // the file
        refused("{", "bad JSON");
        refused("[]", "not a JSON object");
        refused(r#"{"send_profiles": 2, "profiles": {}}"#, "must be 1");
        refused(r#"{"profiles": {}}"#, "must be 1");
        refused(r#"{"send_profiles": 1}"#, "\"profiles\"");
        refused(r#"{"send_profiles": 1, "profiles": {}, "x": 1}"#, "unknown top-level key");
        // names
        refused(&with("lean12", |_| {}).replace("\"lean12\"", "\"base\""), "reserved");
        refused(&with("lean12", |_| {}).replace("\"lean12\"", "\"Lean12\""), "[a-z0-9_]");
        refused(&with("lean12", |_| {}).replace("\"lean12\"", "\"a_name_that_is_far_too_long_x\""), "[a-z0-9_]");
        // ranges
        refused(&with("lean12", |p| p["cu_limit"] = 19_999.into()), "\"cu_limit\"");
        refused(&with("lean12", |p| p["cu_limit"] = 400_001.into()), "\"cu_limit\"");
        refused(&with("lean12", |p| p["intents"] = 0.into()), "\"intents\"");
        refused(&with("lean12", |p| p["intents"] = 17.into()), "\"intents\"");
        refused(&with("lean12", |p| { p["copies"] = 17.into(); }), "\"copies\"");
        refused(&with("lean12", |p| { p["intents"] = 9.into(); p["copies"] = 8.into(); p.as_object_mut().unwrap().remove("k"); }), "at most 64");
        refused(&with("lean12", |p| p["k"] = 13.into()), "\"k\": 13");
        refused(&with("lean12", |p| p["deadline_slots"] = 0.into()), "\"deadline_slots\"");
        refused(&with("lean12", |p| p["deadline_slots"] = 5.into()), "\"deadline_slots\"");
        refused(&with("lean12", |p| p["max_per_sec"] = 0.into()), "\"max_per_sec\"");
        refused(&with("lean12", |p| p["max_per_sec"] = 201.into()), "\"max_per_sec\"");
        refused(&with("lean12", |p| p["loaded_data_limit"] = 1_048_576.into()), "\"loaded_data_limit\"");
        refused(&with("lean12", |p| p["cu_price"] = serde_json::json!({"fixed": 1_000_001})), "\"cu_price\".fixed");
        refused(&with("lean12", |p| p["cu_price"] = serde_json::json!({"fixed": 1, "ladder": {}})), "exactly one");
        refused(&with("lean12", |p| p["shape"] = "v4".into()), "\"shape\"");
        refused(&with("lean12", |p| p["use"] = "both".into()), "\"use\"");
        refused(&with("lean12", |p| p["spacing"] = "front:0".into()), "front:N");
        refused(&with("lean12", |p| p["spacing"] = "uneven".into()), "\"spacing\"");
        refused(&with("lean12", |p| { p["spacing"] = "front:2".into(); p["front"] = 3.into(); }), "disagree");
        refused(&with("carpet36", |p| p["spacing"] = "front:3".into()), "first armed slot");
        refused(&with("carpet36", |p| { p.as_object_mut().unwrap().remove("spacing"); p["front"] = 3.into(); }), "first armed slot");
        refused(&with("lean12", |p| p["typo"] = 1.into()), "unknown key \"typo\"");
        refused(&with("lean12", |p| { p.as_object_mut().unwrap().remove("max_per_sec"); }), "\"max_per_sec\" is required");
        refused(&with("lean12", |p| p["tip"] = 5.into()), "\"tip\"");
        // lanes
        refused(&with("lean12", |p| p["lanes"] = serde_json::json!([])), "\"lanes\"");
        refused(&with("lean12", |p| p["lanes"][0]["w"] = 0.into()), "\"w\"");
        refused(&with("lean12", |p| p["lanes"][0]["lane"] = "nosuch-ps".into()), "not a [[send]] lane");
        refused(&with("lean12", |p| p["lanes"][0]["lane"] = "0slot-ps".into()), "not enabled");
        refused(&with("lean12", |p| p["lanes"][0]["lane"] = "nozomi".into()), "is a reactive lane");
        refused(&with("react_fast", |p| p["lanes"][0]["lane"] = "flashblock-ps".into()), "is a pre-send lane");
        refused(&with("lean12", |p| p["lanes"][1]["lane"] = "flashblock-ps".into()), "twice");
        refused(&with("lean12", |p| p["lanes"][0]["tip"] = 99_999.into()), "\"tip\"");
        refused(&with("lean12", |p| p["lanes"][0]["tip"] = 10_000_001.into()), "\"tip\"");
        refused(&with("lean12", |p| p["setup_lane"] = "nosuch".into()), "\"setup_lane\"");
        // ladders
        refused(&with("carpet36", |p| p["cu_price"]["ladder"]["min"] = 600_000.into()), "below max");
        refused(&with("carpet36", |p| p["cu_price"]["ladder"]["levels"] = 1.into()), "\"levels\"");
        refused(&with("carpet36", |p| p["cu_price"]["ladder"]["levels"] = 33.into()), "\"levels\"");
        refused(&with("carpet36", |p| p["cu_price"]["ladder"]["top"] = serde_json::json!([280_000, 0.26])), "only 0.250");
        refused(&with("carpet36", |p| p["cu_price"]["ladder"]["top"] = serde_json::json!([280_000, 0])), "share");
        refused(&with("carpet36", |p| p["cu_price"]["ladder"]["dist"] = "exp".into()), "\"dist\"");
        refused(&with("carpet36", |p| { p["cu_price"]["ladder"]["min"] = 0.into(); }), "min >= 1");
        refused(&with("carpet36", |p| { p["cu_price"]["ladder"] = serde_json::json!({"min": 10, "max": 20, "levels": 32, "dist": "lin"}); }), "strictly rising");
        // reactive specifics
        refused(&with("react_fast", |p| { p["copies"] = 2.into(); }), "copies 1");
        refused(&with("react_fast", |p| p["cu_price"] = serde_json::json!({"ladder": {"min": 1, "max": 9, "levels": 2}})), "fixed");
        refused(&with("react_fast", |p| p["shape"] = "lean".into()), "pre-send only");
        // a reactive price may go to 100,000,000; a pre-send one not past 1,000,000
        assert!(parse(with("react_fast", |p| p["cu_price"]["fixed"] = 50_000_000.into()).as_bytes(), &lanes()).is_ok());
        // ONE bad profile refuses the whole file (the good ones too)
        let e = parse(with("lean12", |p| p["cu_limit"] = 1.into()).as_bytes(), &lanes()).unwrap_err();
        assert!(e.starts_with("profile \"lean12\""), "{e}");
    }

    #[test]
    fn sendprof_ladder_spacing_and_top_share() {
        let f = parse(EXAMPLE.as_bytes(), &lanes()).unwrap();
        let c = f.get("carpet36").unwrap();
        let lv = levels(&c.cu_price);
        assert_eq!(lv.len(), 12);
        assert_eq!((lv[0], lv[11]), (10_000, 600_000), "both ends exact");
        // log spacing: a constant ratio 60^(1/11) between levels (integer rounding aside)
        let r = (600_000f64 / 10_000.0).powf(1.0 / 11.0);
        for i in 1..11 { assert!((lv[i] as f64 - 10_000.0 * r.powi(i as i32)).abs() <= 0.5001, "{lv:?}"); }
        assert_eq!(lv.iter().filter(|p| **p >= 280_000).count(), 3, "the top quarter: {lv:?}");
        assert!((share_at_or_above(&c.cu_price, 36, 280_000) - 0.25).abs() < 1e-12);
        // copy c of intent j takes level (j x copies + c) % levels: 3 intents x 12 copies = 3 passes over the 12 levels
        let lad = ladder(&c.cu_price, 36);
        for j in 0..3u32 { for cc in 0..12u32 { assert_eq!(c.copy_price(j, cc), lad[(j * 12 + cc) as usize]); assert_eq!(c.copy_price(j, cc), lv[((j * 12 + cc) % 12) as usize]); } }
        assert_eq!(c.top_price(), 600_000);
        // linear spacing: equal steps
        let lin = levels(&CuPrice::Ladder { min: 10_000, max: 100_000, levels: 10, log: false, top_price: 0, top_share: 0.0 });
        assert_eq!(lin, (0..10).map(|i| 10_000 + 10_000 * i).collect::<Vec<u64>>());
        // a fixed price: one level for every copy
        assert_eq!(ladder(&CuPrice::Fixed(5), 4), vec![5, 5, 5, 5]);
        // the top share is over a slot's copies: 5 levels x 1 copy, top 2 levels = 0.4 (k 5) but 3 of 7 (k 7: levels 0,1,2,3,4,0,1)
        let cp = CuPrice::Ladder { min: 1_000, max: 5_000, levels: 5, log: false, top_price: 4_000, top_share: 0.0 };
        assert!((share_at_or_above(&cp, 5, 4_000) - 0.4).abs() < 1e-12);
        assert!((share_at_or_above(&cp, 7, 4_000) - 2.0 / 7.0).abs() < 1e-12);
        let s = with("carpet36", |p| { p["intents"] = 7.into(); p["copies"] = 1.into(); p.as_object_mut().unwrap().remove("k");
            p["cu_price"]["ladder"] = serde_json::json!({"min": 1000, "max": 5000, "levels": 5, "dist": "lin", "top": [4000, 0.4]}); });
        assert!(parse(s.as_bytes(), &lanes()).unwrap_err().contains("only 0.286"));
    }

    #[test]
    fn sendprof_lane_plan_proportions() {
        let f = parse(EXAMPLE.as_bytes(), &lanes()).unwrap();
        let c = f.get("carpet36").unwrap();
        let total: u32 = c.lanes.iter().map(|l| l.w).sum();
        assert_eq!(total, 35);
        for seed in [0u64, 1, 7, 34, 35, 1_000_003] {
            // over ANY full cycle of 35 consecutive copies: exactly the weights
            let plan = lane_plan(c, 35 * 3, seed);
            for start in [0usize, 5, 35, 69] {
                let mut n = vec![0u32; c.lanes.len()];
                for i in &plan[start..start + 35] { n[*i] += 1; }
                assert_eq!(n, c.lanes.iter().map(|l| l.w).collect::<Vec<_>>(), "seed {seed} start {start}");
            }
            // the seed only rotates the cycle
            assert_eq!(lane_plan(c, 35, seed)[..], lane_plan(c, 70, 0)[(seed % 35) as usize..(seed % 35) as usize + 35]);
        }
        // smooth: lean12's 2:2:1 never puts the same lane three times in a row, and a weight-1 lane is spread
        let l = f.get("lean12").unwrap();
        let p = lane_plan(l, 50, 0);
        assert!(p.windows(3).all(|w| !(w[0] == w[1] && w[1] == w[2])), "{p:?}");
        assert_eq!(p[..5].iter().filter(|x| **x == 2).count(), 1);
        // one lane: always it; none: nothing
        let mut one = (**l).clone(); one.lanes.truncate(1);
        assert_eq!(lane_plan(&one, 4, 9), vec![0, 0, 0, 0]);
        let mut none = one.clone(); none.lanes.clear();
        assert!(lane_plan(&none, 4, 9).is_empty());
    }

    /// dip63 part 2: a bundle lane (jito-bundle / harmonic-bundle) is refused in any profile, as a copy lane or as the setup lane;
    /// a lane of unknown kind ("" from LaneInfo::of) is not
    #[test]
    fn sendprof_bundle_lanes_refused() {
        let mut ls = lanes();
        ls.push(LaneInfo::of_kind("jito-ps", true, 1_000, "jito-bundle"));
        ls.push(LaneInfo::of_kind("harmonic-ps", true, 0, "harmonic-bundle"));
        ls.push(LaneInfo::of_kind("jito-bundle", true, 1_000, "jito-bundle"));
        ls.push(LaneInfo::of_kind("helius-tx-ps", true, 5_000, "helius"));
        assert!(ls[ls.len() - 4].bundle() && ls[ls.len() - 3].bundle() && !ls[ls.len() - 1].bundle() && !ls[0].bundle());
        let rf = |s: String, want: &str| match parse(s.as_bytes(), &ls) { Ok(_) => panic!("accepted: {s}"), Err(e) => assert!(e.contains(want), "{e}") };
        rf(with("lean12", |p| p["lanes"][0]["lane"] = "jito-ps".into()), "lane \"jito-ps\" is a bundle lane (kind jito-bundle)");
        rf(with("carpet36", |p| p["lanes"][4]["lane"] = "harmonic-ps".into()), "lane \"harmonic-ps\" is a bundle lane (kind harmonic-bundle)");
        rf(with("react_fast", |p| p["lanes"][0]["lane"] = "jito-bundle".into()), "is a bundle lane");
        rf(with("lean12", |p| p["setup_lane"] = "jito-bundle".into()), "\"setup_lane\" \"jito-bundle\" is a bundle lane");
        assert!(parse(with("lean12", |p| p["lanes"][0]["lane"] = "helius-tx-ps".into()).as_bytes(), &ls).is_ok(), "a plain kind passes");
    }

    /// dip63 part 2: one armed slot's plan: intents (+ front in the first slot) x copies copies, the intents evenly spaced over the
    /// slot and an intent's copies back to back, the ladder levels by (intent x copies + copy) % levels; the lane cycle's weights
    #[test]
    fn sendprof_slot_plan() {
        let f = parse(EXAMPLE.as_bytes(), &lanes()).unwrap();
        let c = f.get("carpet36").unwrap();
        let pl = slot_plan(c, false, 400_000_000);
        assert_eq!(pl.len(), 36);
        assert_eq!(pl.iter().filter(|x| x.copy == 0).map(|x| x.at_ns).collect::<Vec<_>>(), vec![0, 133_333_333, 266_666_666], "3 intents, evenly");
        assert!(pl.iter().all(|x| x.at_ns == pl[(x.intent * 12) as usize].at_ns), "copies back to back");
        let lv = levels(&c.cu_price);
        for x in &pl { assert_eq!(x.price, lv[((x.intent * 12 + x.copy) % 12) as usize]); }
        assert_eq!(pl.iter().filter(|x| x.price >= 280_000).count(), 9, "the top quarter of 36");
        // front:2 adds two intents to the first armed slot only
        let mut fr = (**c).clone(); fr.intents = 2; fr.copies = 12; fr.front = 2;
        assert_eq!((slot_plan(&fr, true, 400_000_000).len(), slot_plan(&fr, false, 400_000_000).len()), (48, 24));
        assert_eq!(slot_plan(&fr, true, 400_000_000).iter().filter(|x| x.copy == 0).map(|x| x.at_ns).collect::<Vec<_>>(), vec![0, 100_000_000, 200_000_000, 300_000_000]);
        // lean12: 12 intents x 1 copy, one price
        let l = f.get("lean12").unwrap();
        let pl = slot_plan(l, true, 400_000_000);
        assert_eq!((pl.len(), pl[1].at_ns, pl.iter().all(|x| x.price == 90_000 && x.copy == 0)), (12, 33_333_333, true));
        // the lane cycle = lane_plan with seed 0; any seed is a rotation of it
        let cy = lane_cycle(c);
        assert_eq!(cy.len(), 35);
        for seed in [0u64, 3, 40] { let lp = lane_plan(c, 70, seed); for m in 0..70 { assert_eq!(lp[m], cy[((seed + m as u64) % 35) as usize]); } }
    }

    #[test]
    fn sendprof_ab_cell_stable() {
        // FNV-1a 64 reference vectors (the published test values)
        assert_eq!(fnv1a64(b""), 0xcbf29ce484222325);
        assert_eq!(fnv1a64(b"a"), 0xaf63dc4c8601ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x85944171f73967e8);
        // splitmix64's finalizer: its published first output for seed 0 (0xE220A8397B1DCDAF)
        assert_eq!(mix64(0), 0xe220a8397b1dcdaf);
        assert_eq!(mix64(0x85944171f73967e8), 0x5df295413403de4f);
        // a key's cell never moves (pinned values: the A/B of a window id / a mint is the same in every run and build); dip63 part 3: mixed
        assert_eq!(ab_cell(b"foobar", 3), 2);
        assert_eq!((1..=10u64).map(|id| ab_cell(&id.to_le_bytes(), 2)).collect::<Vec<_>>(), vec![1, 1, 1, 1, 0, 1, 0, 0, 0, 1]);
        // WELL MIXED: a 2-cell A/B of consecutive window ids is not their parity (FNV alone: ~100% equal to id % 2)
        let same = (0..20_000u64).filter(|id| ab_cell(&id.to_le_bytes(), 2) == (*id % 2) as usize).count();
        assert!((9_500..=10_500).contains(&same), "{same}");
        assert_eq!(ab_cell(&42u64.to_le_bytes(), 2), ab_cell(&42u64.to_le_bytes(), 2));
        assert_eq!(ab_cell(b"x", 0), 0);
        assert_eq!(ab_cell(b"x", 1), 0);
        // roughly even over many keys
        let mut n = [0u32; 3];
        for id in 0..30_000u64 { n[ab_cell(&id.to_le_bytes(), 3)] += 1; }
        assert!(n.iter().all(|c| (9_500..=10_500).contains(c)), "{n:?}");
        assert!(name_ok("lean12") && name_ok("a_b_9") && !name_ok("") && !name_ok("A") && !name_ok("x-y") && !name_ok(&"a".repeat(25)));
    }
}
