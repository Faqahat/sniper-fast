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
//        "cu_price": {"fixed": N} | {"ladder": {"min": A, "max": B, "levels": 2..32, "dist": "log" | "lin", "top": [PRICE, SHARE],
//                                               "order": "cycle" | "alternate"}}   (dip68 PF2: order absent = "cycle", today's)
//                                               (micro-lamports; presend <= 1,000,000, reactive <= 100,000,000; reactive: fixed only)
//        "intents": 1..64, "copies": 1..16      k = intents x copies <= 64 tries per armed slot ("k", if given, must equal it)
//                                               (dip68 PF2: intents up to 64 for a 1-copy profile; was 1..16)
//        "spacing": "even" | "front:N"  or  "front": N     N extra intents in the first armed slot (0..16; (intents + N) x copies <= 64)
//        "lanes": [{"lane": "<[[send]] name>", "w": 1..1000, "tip": lamports?}, ...]   1..16 distinct enabled lanes; a pre-send profile
//                                               only "-ps" lanes, a reactive one only reactive lanes; tip >= the lane kind's minimum
//                                               (config.rs SendKind::min_tip) and <= 0.01 SOL; absent = the lane's own tip
//        "tip": "lane"                          (the only value: per-lane tips as above)
//        "deadline_slots": 1..4, "max_per_sec": 1..200
//        "loaded_data_limit": 13 MiB..64 MiB    absent = the run's
//        "setup_lane": "<lane>"                 the lean shape's setup tx lane; absent "staked-rpc" (checked for lean profiles)
//        "reserve": 0..1                        dip68 PF2: the share of each bucket's burst (lane, global) and of each lane's [[send]]
//                                               budget this profile's copies leave to the base windows; absent = 0.5 (today's half)
//        "lean_only": true | false              dip68 PF2 (lean shape only): no try until the setup landed (never the v3 + marker tries);
//                                               the setup goes on 2 lanes: setup_lane and the profile's first lane; absent false
//        "ps_lanes": true | false               dip72 (reactive only): the profile may name pre-send ("-ps") lanes too (the Phase-2 landing
//                                               probe's rival recipe: speedlanding-ps / astralane-ps); such a lane's [[send]] rate budget is
//                                               the one the live pre-send uses. Absent false = dip63's rule (a reactive profile: reactive lanes)
//        "probe_only": true | false             dip72 (reactive only): the profile is used ONLY by an LR1 probe (a buy that can never fill);
//                                               any other buy resolved to it (a live LR1 / regular buy) goes on the arm's base path instead.
//                                               For lanes the owner keeps out of live trading (solami). Absent false
//        "note": "..."}}}
// dip73 SELL PROFILES ("use": "sell"; owner 10 Dec 2026 "prepare the sell-timing fix for review"): lanes ADDED to a pre-send position's
// sell (the run's sell path + --sell-fanout + --sell-fallback-path stay), chosen by the ledger control file's "sell_profile" key
// (pslive ps73_sell.rs). Keys of a sell profile (any other key is refused for it):
//        "use": "sell"
//        "lanes": [{"lane": "<[[send]] name>", "tip": lamports?}, ...]   1..8 distinct enabled single-tx lanes, pre-send ("-ps") or
//                                               reactive; never bolt / bolt-ps / solami (refused by name and kind); tip >= the lane
//                                               kind's minimum and <= 0.01 SOL, absent = the lane's own
//        "clients": ["Firedancer", ...]         1..16 leader clients (the leader book's clientId): the profile applies to a sell whose
//                                               decision slot or the slot after it is led by one of them; absent = every sell
//        "cu_price": {"fixed": N}               the sell's CU price (micro-lamports 1..50,000,000) where the profile applies; absent =
//                                               the run's / the timer-sell arm's (unchanged)
//        "note": "..."
// A file without a sell profile parses, prints and hashes exactly as dip72's.
// The file's id = FNV-1a 64 of its bytes (records and lines carry it as 16 hex digits; the line shows the first 8).
//
// Plans: `ladder` (the CU price of each copy in a slot: copy c of intent j takes level (j x copies + c) % levels; dip68 "alternate":
// level_ix), `lane_plan`
// (smooth weighted rotation: over any full cycle of sum(w) copies each lane gets exactly its weight), `ab_cell` (splitmix64(FNV-1a 64) % n of a
// window id / mint: stable across restarts and builds).
// =====================================================================================================================
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const NAME_MAX: usize = 24;
pub const CU_LIMIT: (u32, u32) = (20_000, 400_000);
/// dip68 PF2: 64 (k <= 64 still bounds intents x copies); dip63: 16
pub const INTENTS_MAX: u32 = 64;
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
/// dip68 PF2: the reserve a profile without "reserve" leaves (today's fixed half)
pub const RESERVE_DEF: f64 = 0.5;

/// dip68 PF2: the order a ladder's levels are taken in a slot (by the copy's position i = intent x copies + copy)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Order {
    /// level i % levels (today's)
    #[default]
    Cycle,
    /// even positions walk the bottom half of the levels, odd positions the top half: level_ix
    Alternate,
}
impl Order { pub fn s(self) -> &'static str { match self { Order::Cycle => "cycle", Order::Alternate => "alternate" } } }

/// dip68 PF2: THE LEVEL INDEX of a slot's copy position `i` among `n` levels. Cycle: i % n (today's). Alternate: with lo = ceil(n / 2)
/// bottom levels (0..lo) and hi = floor(n / 2) top levels (lo..n), an even position takes bottom level (i / 2) % lo and an odd one top
/// level lo + (i / 2) % hi: 8 levels -> 0, 4, 1, 5, 2, 6, 3, 7, 0, 4, ...; 5 levels -> 0, 3, 1, 4, 2, 3, 0, 4, 1, 3, 2, 4, ... (the middle
/// level of an odd ladder is in the bottom half). Every 2nd copy of a slot is from the top half. One level (a fixed price): 0
pub fn level_ix(i: usize, n: usize, order: Order) -> usize {
    if n == 0 { return 0; }
    match order {
        Order::Cycle => i % n,
        Order::Alternate => {
            let (lo, hi) = (n - n / 2, n / 2);
            if hi == 0 { 0 } else if i % 2 == 0 { (i / 2) % lo } else { lo + (i / 2) % hi }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape { V3, Lean }
impl Shape { pub fn s(self) -> &'static str { match self { Shape::V3 => "v3", Shape::Lean => "lean" } } }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use { Presend, Reactive, /** dip73: lanes added to a pre-send position's sell (ps73_sell.rs) */ Sell }
impl Use { pub fn s(self) -> &'static str { match self { Use::Presend => "presend", Use::Reactive => "reactive", Use::Sell => "sell" } } }

/// dip73: a sell profile's own part: the leader clients it applies to (empty = every sell) and its CU price (None = the run's)
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SellSpec { pub clients: Vec<String>, pub cu_price: Option<u64> }
impl SellSpec {
    /// does the profile apply to a sell whose decision slot is led by client `c0` and the next slot by `c1` (pure)
    pub fn applies(&self, c0: &str, c1: &str) -> bool { self.clients.is_empty() || self.clients.iter().any(|c| c == c0 || c == c1) }
}
/// dip73: the lane names a sell profile may never use (the owner's rule: phased out / probe-only)
pub const SELL_LANES_NEVER: [&str; 3] = ["bolt", "bolt-ps", "solami"];
/// dip73: a sell profile's lanes and clients at most
pub const SELL_LANES_MAX: usize = 8;
pub const SELL_CLIENTS_MAX: usize = 16;
/// dip73: a sell profile's CU price ceiling (the timer-sell price's: --presend-live-timer-sell-cu-price-micro)
pub const SELL_PRICE_MAX: u64 = 50_000_000;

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
    /// dip68 PF2: the share of a bucket's burst / a lane budget left for the base windows (None = absent = RESERVE_DEF, today's code path)
    pub reserve: Option<f64>,
    /// dip68 PF2: no try until the lean setup landed; the setup on 2 lanes (setup_lanes)
    pub lean_only: bool,
    /// dip68 PF2: the ladder's order (Cycle = today's)
    pub order: Order,
    /// dip72: a reactive profile may name "-ps" lanes (absent false)
    pub ps_lanes: bool,
    /// dip72: used only by LR1 probes (a live buy resolved to it goes on base; absent false)
    pub probe_only: bool,
    /// dip73: a "use": "sell" profile's part (None for every other profile)
    pub sell: Option<SellSpec>,
}
impl Profile {
    /// tries per armed slot
    pub fn k(&self) -> u32 { self.intents * self.copies }
    /// the CU price of copy `copy` of intent `intent` (a ladder: level (intent x copies + copy) % levels; dip68 "alternate": level_ix)
    pub fn copy_price(&self, intent: u32, copy: u32) -> u64 {
        let lv = levels(&self.cu_price);
        lv[level_ix((intent as usize) * self.copies as usize + copy as usize, lv.len(), self.order)]
    }
    /// dip63 part 4: THE PRICE A COPY IS SIGNED WITH: its ladder level (`copy_price`) + `m` micro-lamports, `m` = the window's running
    /// copy index (0, 1, 2, ... over every copy the window planned, a rate_skip included). Two copies of one window never sign the same
    /// message: a slot with more copies than ladder levels (or a fixed price) repeats a level, and two such copies on the same lane, the
    /// same tip account and the same limit were byte-identical (one signature, one try lost). The level is kept (a few micro-lamports on
    /// a ladder whose levels are thousands apart; the top share is unchanged: the price only rises)
    pub fn signed_price(&self, intent: u32, copy: u32, m: u64) -> u64 { self.copy_price(intent, copy).saturating_add(m) }
    /// the highest CU price any copy pays (the lean setup tx's price)
    pub fn top_price(&self) -> u64 { levels(&self.cu_price).last().copied().unwrap_or(0) }
    /// dip68 PF2: the reserve share in force (absent: today's half)
    pub fn reserve_f(&self) -> f64 { self.reserve.unwrap_or(RESERVE_DEF) }
    /// dip68 PF2: the lanes the lean setup goes on, in order: setup_lane; a lean_only profile also its first copy lane (when another one).
    /// Each is its own signed tx (its own lane's tip): both may land (the creates are idempotent; the second costs a fee)
    pub fn setup_lanes(&self) -> Vec<&str> {
        let mut v = vec![self.setup_lane.as_str()];
        if self.lean_only { if let Some(l) = self.lanes.first().filter(|l| l.lane != self.setup_lane) { v.push(l.lane.as_str()); } }
        v
    }
    pub fn json(&self) -> Value {
        // dip73: a sell profile prints its own keys only
        if let Some(sx) = &self.sell {
            return serde_json::json!({"use": "sell", "lanes": self.lanes.iter().map(|l| serde_json::json!({"lane": l.lane, "tip": l.tip})).collect::<Vec<_>>(),
                "clients": sx.clients, "cu_price": sx.cu_price.map(|p| serde_json::json!({"fixed": p}))});
        }
        let cp = match &self.cu_price {
            CuPrice::Fixed(p) => serde_json::json!({"fixed": p}),
            CuPrice::Ladder { min, max, levels, log, top_price, top_share } =>
                serde_json::json!({"ladder": {"min": min, "max": max, "levels": levels, "dist": if *log { "log" } else { "lin" }, "top": [top_price, top_share]}}),
        };
        let mut j = serde_json::json!({"use": self.use_.s(), "shape": self.shape.s(), "cu_limit": self.cu_limit, "cu_price": cp, "intents": self.intents, "copies": self.copies, "k": self.k(),
            "front": self.front, "lanes": self.lanes.iter().map(|l| serde_json::json!({"lane": l.lane, "w": l.w, "tip": l.tip})).collect::<Vec<_>>(),
            "deadline_slots": self.deadline_slots, "max_per_sec": self.max_per_sec, "loaded_data_limit": self.loaded_data_limit, "setup_lane": self.setup_lane});
        // dip68 PF2: only when set (a dip63 profile's json is unchanged)
        if let Some(r) = self.reserve { j["reserve"] = r.into(); }
        if self.lean_only { j["lean_only"] = true.into(); }
        if self.order != Order::Cycle { j["cu_price"]["ladder"]["order"] = self.order.s().into(); }
        // dip72: only when set
        if self.ps_lanes { j["ps_lanes"] = true.into(); }
        if self.probe_only { j["probe_only"] = true.into(); }
        j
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
pub fn ladder(cp: &CuPrice, n: usize) -> Vec<u64> { ladder_ord(cp, n, Order::Cycle) }
/// dip68 PF2: as `ladder` in the given order (level_ix)
pub fn ladder_ord(cp: &CuPrice, n: usize, order: Order) -> Vec<u64> {
    let lv = levels(cp);
    (0..n).map(|i| lv[level_ix(i, lv.len(), order)]).collect()
}

/// the share of a slot's `k` copies at or above `price`
pub fn share_at_or_above(cp: &CuPrice, k: usize, price: u64) -> f64 { share_ord(cp, k, price, Order::Cycle) }
/// dip68 PF2: as `share_at_or_above` in the given order
pub fn share_ord(cp: &CuPrice, k: usize, price: u64, order: Order) -> f64 {
    if k == 0 { return 0.0; }
    ladder_ord(cp, k, order).iter().filter(|p| **p >= price).count() as f64 / k as f64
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
const KEYS: [&str; 20] = ["use", "shape", "cu_limit", "cu_price", "k", "intents", "copies", "spacing", "front", "lanes", "tip", "deadline_slots", "max_per_sec", "loaded_data_limit", "setup_lane", "note",
    "reserve", "lean_only", "ps_lanes", "probe_only"];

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
    // dip73: a sell profile has its own keys (every other profile: dip72's parse below, unchanged)
    if o.get("use").and_then(Value::as_str) == Some("sell") { return sell_profile(name, o, lanes); }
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
    // dip72: a reactive profile's opt-in to pre-send lanes
    let ps_lanes = match o.get("ps_lanes") { None | Some(Value::Null) => false, Some(Value::Bool(b)) => *b, Some(x) => return Err(format!("\"ps_lanes\": {x} (true | false)")) };
    if ps_lanes && use_ != Use::Reactive { return Err("\"ps_lanes\": true is for a reactive profile (a pre-send profile takes \"-ps\" lanes anyway)".into()); }
    let probe_only = match o.get("probe_only") { None | Some(Value::Null) => false, Some(Value::Bool(b)) => *b, Some(x) => return Err(format!("\"probe_only\": {x} (true | false)")) };
    if probe_only && use_ != Use::Reactive { return Err("\"probe_only\": true is for a reactive profile (only LR1 probes use it)".into()); }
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
    let (cu_price, order) = match (cp.get("fixed"), cp.get("ladder"), cp.len()) {
        (Some(f), None, 1) => (CuPrice::Fixed(int_in(f, "\"cu_price\".fixed", 0, pmax)?), Order::Cycle),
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
            Use::Reactive if info.ps && !ps_lanes => return Err(format!("lane \"{lane}\" is a pre-send lane (a reactive profile takes only reactive lanes; \"ps_lanes\": true allows them)")),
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
    // dip68 PF2: the reserve share and the lean-only flag
    let reserve = match o.get("reserve") {
        None | Some(Value::Null) => None,
        Some(x) => Some(x.as_f64().filter(|r| r.is_finite() && (0.0..=1.0).contains(r)).ok_or_else(|| format!("\"reserve\": {x} (a share 0..1 of the burst / budget left for the base windows)"))?),
    };
    let lean_only = match o.get("lean_only") { None | Some(Value::Null) => false, Some(Value::Bool(b)) => *b, Some(x) => return Err(format!("\"lean_only\": {x} (true | false)")) };
    if lean_only && shape != Shape::Lean { return Err("\"lean_only\": true needs \"shape\": \"lean\" (no try before the lean setup landed)".into()); }
    Ok(Profile { name: name.to_string(), use_, shape, cu_limit, cu_price, intents, copies, front, lanes: ls, deadline_slots, max_per_sec, loaded_data_limit, setup_lane, reserve, lean_only, order, ps_lanes, probe_only,
        sell: None })
}

/// dip73: the keys of a "use": "sell" profile
const SELL_KEYS: [&str; 5] = ["use", "lanes", "clients", "cu_price", "note"];

/// dip73: a "use": "sell" profile (the lanes ADDED to a pre-send position's sell; see the header). The Profile's buy fields are inert
/// placeholders (no arm takes a sell profile: sendctl refuses a profile of another use for every send_<arm> key)
fn sell_profile(name: &str, o: &Map<String, Value>, lanes: &[LaneInfo]) -> Result<Profile, String> {
    if let Some(k) = o.keys().find(|k| !SELL_KEYS.contains(&k.as_str())) { return Err(format!("unknown key \"{k}\" for a sell profile (use, lanes, clients, cu_price, note)")); }
    let lv = o.get("lanes").and_then(Value::as_array).ok_or("\"lanes\": a list of {lane, tip?}")?;
    if lv.is_empty() || lv.len() > SELL_LANES_MAX { return Err(format!("\"lanes\": {} entries (1..{SELL_LANES_MAX})", lv.len())); }
    let mut ls: Vec<LaneW> = Vec::new();
    for e in lv {
        let eo = e.as_object().ok_or_else(|| format!("\"lanes\": {e} is not {{lane, tip?}}"))?;
        if let Some(k) = eo.keys().find(|k| !["lane", "tip"].contains(&k.as_str())) { return Err(format!("\"lanes\": unknown key \"{k}\" (a sell lane is {{lane, tip?}})")); }
        let lane = eo.get("lane").and_then(Value::as_str).ok_or_else(|| format!("\"lanes\": {e} has no \"lane\" name"))?.to_string();
        if ls.iter().any(|x| x.lane == lane) { return Err(format!("lane \"{lane}\" twice")); }
        let info = lanes.iter().find(|l| l.name == lane).ok_or_else(|| format!("lane \"{lane}\" is not a [[send]] lane of this run"))?;
        if SELL_LANES_NEVER.contains(&lane.as_str()) || SELL_LANES_NEVER.contains(&info.kind.as_str()) {
            return Err(format!("lane \"{lane}\": a sell never goes on bolt / bolt-ps / solami (the owner's rule)"));
        }
        if !info.enabled { return Err(format!("lane \"{lane}\" is not enabled in this run's TOML")); }
        if info.bundle() { return Err(format!("lane \"{lane}\" is a bundle lane (kind {}): a sell is one plain transaction", info.kind)); }
        let tip = match eo.get("tip") {
            None | Some(Value::Null) => None,
            Some(x) => Some(int_in(x, &format!("lane \"{lane}\" \"tip\""), info.min_tip, TIP_MAX.max(info.min_tip))?),
        };
        ls.push(LaneW { lane, w: 1, tip });
    }
    let clients = match o.get("clients") {
        None | Some(Value::Null) => Vec::new(),
        Some(x) => {
            let a = x.as_array().ok_or_else(|| format!("\"clients\": {x} (a list of leader client names, e.g. [\"Firedancer\"])"))?;
            if a.is_empty() || a.len() > SELL_CLIENTS_MAX { return Err(format!("\"clients\": {} entries (1..{SELL_CLIENTS_MAX}; absent = every sell)", a.len())); }
            let mut v: Vec<String> = Vec::new();
            for c in a {
                let c = c.as_str().map(str::trim).filter(|c| !c.is_empty() && c.len() <= 32 && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'(' || b == b')'))
                    .ok_or_else(|| format!("\"clients\": {c} (a client name as the leader book gives it, e.g. \"Firedancer\")"))?;
                if v.iter().any(|x| x == c) { return Err(format!("\"clients\": \"{c}\" twice")); }
                v.push(c.to_string());
            }
            v
        }
    };
    let cu_price = match o.get("cu_price") {
        None | Some(Value::Null) => None,
        Some(x) => {
            let cp = x.as_object().filter(|m| m.len() == 1 && m.contains_key("fixed")).ok_or_else(|| format!("\"cu_price\": {x} (a sell profile's is {{\"fixed\": N}})"))?;
            Some(int_in(&cp["fixed"], "\"cu_price\".fixed", 1, SELL_PRICE_MAX)?)
        }
    };
    Ok(Profile { name: name.to_string(), use_: Use::Sell, shape: Shape::V3, cu_limit: CU_LIMIT.0, cu_price: CuPrice::Fixed(cu_price.unwrap_or(0)), intents: 1, copies: 1, front: 0, lanes: ls,
        deadline_slots: DEADLINE.0, max_per_sec: RATE.0, loaded_data_limit: None, setup_lane: SETUP_LANE_DEF.to_string(), reserve: None, lean_only: false, order: Order::Cycle, ps_lanes: false,
        probe_only: false, sell: Some(SellSpec { clients, cu_price }) })
}

fn ladder_of(l: &Value, pmax: u64, k: u32) -> Result<(CuPrice, Order), String> {
    let o = l.as_object().ok_or("\"ladder\": {min, max, levels, dist, top, order}")?;
    if let Some(x) = o.keys().find(|x| !["min", "max", "levels", "dist", "top", "order"].contains(&x.as_str())) { return Err(format!("\"ladder\": unknown key \"{x}\"")); }
    // dip68 PF2: the order of the levels in a slot (absent: "cycle", today's)
    let order = match o.get("order").and_then(Value::as_str) { None if o.get("order").is_none() => Order::Cycle, Some("cycle") => Order::Cycle, Some("alternate") => Order::Alternate,
        _ => return Err(format!("ladder \"order\": {} (cycle | alternate)", o["order"])) };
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
        let sh = share_ord(&cp, k as usize, top_price, order);
        if sh + 1e-9 < top_share {
            return Err(format!("ladder \"top\" [{top_price}, {top_share}]: only {:.3} of a slot's {k} copies are at or above {top_price} (levels {lv:?})", sh));
        }
    }
    Ok((cp, order))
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
        refused(&with("lean12", |p| p["intents"] = 65.into()), "\"intents\"");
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

    /// dip68 PF2: the new keys ("reserve", "lean_only", the ladder's "order", intents past 16 for a 1-copy profile): parsed, refused when bad,
    /// in the profile's json only when set (a dip63 profile's json has none of them)
    #[test]
    fn sendprof_pf2_keys() {
        let f = parse(EXAMPLE.as_bytes(), &lanes()).unwrap();
        for n in ["lean12", "carpet36", "react_fast"] {
            let p = f.get(n).unwrap();
            assert_eq!((p.reserve, p.lean_only, p.order, p.reserve_f()), (None, false, Order::Cycle, 0.5), "{n}: absent = today's");
            let j = p.json();
            assert!(j.get("reserve").is_none() && j.get("lean_only").is_none() && j["cu_price"].get("ladder").is_none_or(|l| l.get("order").is_none()), "{n}: {j}");
            assert_eq!(p.setup_lanes(), vec!["staked-rpc"], "{n}: one setup lane");
        }
        let s = with("carpet36", |p| { p["reserve"] = 0.15.into(); p["lean_only"] = true.into(); p["intents"] = 20.into(); p["copies"] = 1.into(); p["k"] = 20.into();
            p["cu_price"]["ladder"] = serde_json::json!({"min": 10000, "max": 400000, "levels": 8, "dist": "log", "order": "alternate"}); });
        let f2 = parse(s.as_bytes(), &lanes()).unwrap();
        let p = f2.get("carpet36").unwrap();
        assert_eq!((p.reserve, p.lean_only, p.order, p.intents, p.k(), p.reserve_f()), (Some(0.15), true, Order::Alternate, 20, 20, 0.15));
        assert_eq!(p.setup_lanes(), vec!["staked-rpc", "flashblock-ps"], "lean_only: the setup lane + the first copy lane");
        let j = p.json();
        assert_eq!((j["reserve"].as_f64(), j["lean_only"].as_bool(), j["cu_price"]["ladder"]["order"].as_str()), (Some(0.15), Some(true), Some("alternate")));
        // "cycle" written out = absent; reserve 0 and 1 are the ends of the range; a lean_only profile whose setup lane is its first lane: one setup
        let c = parse(with("carpet36", |p| p["cu_price"]["ladder"]["order"] = "cycle".into()).as_bytes(), &lanes()).unwrap();
        assert_eq!(c.get("carpet36").unwrap().order, Order::Cycle);
        for r in [0.0, 1.0] { assert!(parse(with("lean12", |p| p["reserve"] = r.into()).as_bytes(), &lanes()).is_ok()); }
        let one = parse(with("lean12", |p| { p["lean_only"] = true.into(); p["setup_lane"] = "flashblock-ps".into(); }).as_bytes(), &lanes()).unwrap();
        assert_eq!(one.get("lean12").unwrap().setup_lanes(), vec!["flashblock-ps"]);
        // refusals
        refused(&with("lean12", |p| p["reserve"] = 1.5.into()), "\"reserve\"");
        refused(&with("lean12", |p| p["reserve"] = (-0.1).into()), "\"reserve\"");
        refused(&with("lean12", |p| p["reserve"] = "half".into()), "\"reserve\"");
        refused(&with("lean12", |p| p["lean_only"] = "yes".into()), "\"lean_only\"");
        refused(&with("react_fast", |p| p["lean_only"] = true.into()), "needs \"shape\": \"lean\"");
        refused(&with("lean12", |p| { p["shape"] = "v3".into(); p["lean_only"] = true.into(); }), "needs \"shape\": \"lean\"");
        refused(&with("carpet36", |p| p["cu_price"]["ladder"]["order"] = "zigzag".into()), "ladder \"order\"");
        refused(&with("lean12", |p| { p["intents"] = 65.into(); p.as_object_mut().unwrap().remove("k"); }), "\"intents\"");
        refused(&with("lean12", |p| { p["intents"] = 33.into(); p["copies"] = 2.into(); p.as_object_mut().unwrap().remove("k"); }), "at most 64");
        // the top share is checked in the profile's order: 8 levels, 4 copies: cycle = levels 0..3 (none in the top half), alternate = 0, 4, 1, 5
        let s = with("carpet36", |p| { p["intents"] = 4.into(); p["copies"] = 1.into(); p["k"] = 4.into();
            p["cu_price"]["ladder"] = serde_json::json!({"min": 10000, "max": 400000, "levels": 8, "dist": "log", "top": [82000, 0.5]}); });
        refused(&s, "only 0.000");
        assert!(parse(s.replace("\"top\"", "\"order\":\"alternate\",\"top\"").as_bytes(), &lanes()).is_ok());
    }

    /// dip68 PF2: THE ALTERNATE ORDER, exactly: even positions walk the bottom half, odd ones the top half (level_ix); a profile's copy prices
    /// and slot plan follow it; every 2nd copy of a slot is from the top half; "cycle" is today's i % levels
    #[test]
    fn sendprof_alternate_order_exact() {
        let seq = |n: usize, k: usize, o: Order| (0..k).map(|i| level_ix(i, n, o)).collect::<Vec<_>>();
        assert_eq!(seq(8, 20, Order::Alternate), vec![0, 4, 1, 5, 2, 6, 3, 7, 0, 4, 1, 5, 2, 6, 3, 7, 0, 4, 1, 5]);
        assert_eq!(seq(8, 20, Order::Cycle), vec![0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3]);
        assert_eq!(seq(5, 12, Order::Alternate), vec![0, 3, 1, 4, 2, 3, 0, 4, 1, 3, 2, 4], "odd: the middle level in the bottom half");
        assert_eq!(seq(2, 6, Order::Alternate), vec![0, 1, 0, 1, 0, 1]);
        assert_eq!(seq(1, 3, Order::Alternate), vec![0, 0, 0], "one level (a fixed price)");
        assert_eq!(level_ix(7, 0, Order::Alternate), 0);
        for n in 2..=32usize { for i in 0..200usize {
            let l = level_ix(i, n, Order::Alternate);
            assert!(l < n);
            assert_eq!(l >= n - n / 2, i % 2 == 1, "n {n} i {i}: odd positions top half");
            assert_eq!(level_ix(i, n, Order::Cycle), i % n);
        } }
        // even n: each level exactly once per n positions
        for n in [2usize, 4, 8, 12, 32] { let mut v = seq(n, n, Order::Alternate); v.sort(); assert_eq!(v, (0..n).collect::<Vec<_>>()); }
        // the profile: 20 x 1 on ladder A (10k..400k log, 8 levels), alternate
        let s = with("carpet36", |p| { p["intents"] = 20.into(); p["copies"] = 1.into(); p["k"] = 20.into();
            p["cu_price"]["ladder"] = serde_json::json!({"min": 10000, "max": 400000, "levels": 8, "dist": "log", "order": "alternate"}); });
        let f = parse(s.as_bytes(), &lanes()).unwrap();
        let p = f.get("carpet36").unwrap();
        let lv = levels(&p.cu_price);
        assert_eq!(lv, vec![10_000, 16_938, 28_690, 48_596, 82_312, 139_421, 236_153, 400_000], "ladder A");
        let want: Vec<u64> = [0usize, 4, 1, 5, 2, 6, 3, 7, 0, 4, 1, 5, 2, 6, 3, 7, 0, 4, 1, 5].iter().map(|i| lv[*i]).collect();
        assert_eq!((0..20u32).map(|j| p.copy_price(j, 0)).collect::<Vec<_>>(), want);
        assert_eq!((0..20u32).map(|j| p.signed_price(j, 0, 100 + j as u64)).collect::<Vec<_>>(), want.iter().enumerate().map(|(m, x)| x + 100 + m as u64).collect::<Vec<_>>());
        assert_eq!(slot_plan(p, false, 400_000_000).iter().map(|c| c.price).collect::<Vec<_>>(), want);
        assert_eq!(slot_plan(p, false, 400_000_000).iter().map(|c| c.at_ns).collect::<Vec<_>>(), (0..20u64).map(|j| j * 20_000_000).collect::<Vec<_>>(), "20 ms apart");
        assert!((share_ord(&p.cu_price, 20, 82_312, Order::Alternate) - 0.5).abs() < 1e-12 && (share_ord(&p.cu_price, 20, 82_312, Order::Cycle) - 0.4).abs() < 1e-12);
        assert_eq!(p.top_price(), 400_000, "the setup's price");
        assert_eq!(ladder_ord(&p.cu_price, 4, Order::Alternate), vec![10_000, 82_312, 16_938, 139_421]);
        assert_eq!(ladder(&p.cu_price, 4), vec![10_000, 16_938, 28_690, 48_596], "ladder() stays today's order");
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
