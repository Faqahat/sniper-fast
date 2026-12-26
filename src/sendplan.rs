//! dip94 SEND PLAN, the pure part: what a plan file may say, how its price steps are spread over a slot's tries, what a slot costs.
//! The engine side (keys, the file, the sender's hooks, the accounting) is src/bin/snipe_engine/ps94_sp1.rs.
//!
//! THE FILE (JSON; its sha256 is in the control key "sp1_plan_sha256"; an unknown name anywhere is refused):
//!   {"name": "dense-1224", "note": "free text",
//!    "arms": {"t2": {"when": "pass" | "all", "first_slots": 0,
//!                    "bam":        {"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}], "lanes": ["flashblock-ps", ...]},
//!                    "harmonic": {..}, "jito": {..}, "firedancer": {..}, "default": {..}},
//!             "ra": {..}, "rec1": {..}, "sr1": {..}, "bn1": {..}}}
//! A leader type without a cell uses "default"; without a "default" too: today's sending there. In a cell every part is optional:
//!   tries    1..=20 tries a slot (absent: today's own pace). dip105: up to the control key "sp1_max_tries" (20 without it, at most 48)
//!   prices   the CU price steps, how many tries of the slot each (their sum = tries; absent: today's price)
//!   lanes    the lanes in order (a lane may stand there more than once; absent: today's route of the leader type)
//! dip96, all absent = dip94 (evidence: LANDING2, 24 Dec 2026: Harmonic orders by (priority fee + Jito tip) / CU limit, also for tries that fail
//! and so never pay the tip; BAM: no effect):
//!   jito_tip       ONE transfer to a Jito tip account next to the lane's own tip: lamports for every try, or steps in their order
//!                  [{"lamports": 20000, "tries": 3}, ..] (their sum = tries; 0 = no tip). Only in "harmonic", elsewhere refused unless
//!                  "allow_elsewhere": true. Price steps and tip steps are walked side by side in the order written: the first tip goes on the first
//!                  prices; a STEP is then (CU price, tip, tries), and every step is spread over the slot by itself
//!   cu_limit       the CU limit of the cell's tries, 60,000..200,000 (below 90,000 refused: the normal try creates two accounts). The engine adds
//!                  1,500 for each step of our token account's address search
//!   floors         the most holder floors the cell's tries carry, 6..16 (absent: as many as today): so two halves of a test carry the same
//! dip105 (absent = dip96; sniper-handoff/dip105/GBX_FACTS.md):
//!   gbx_fee        the PRIORITY FEE in lamports of the cell's GBX tries (send/gbx.rs: a one-transaction bundle in a slot whose leader is on
//!                  GBX's connected list; a try that would fail is dropped there at no cost, a fill pays the fee in full): one number, or a list
//!                  of 1..8 (the slot's first GBX try takes the first, the next the second ...). 5,000..10,000,000 each; the key "gbx_fee_cap"
//!                  cuts them. It moves no normal try: its price steps stay what "prices" says
//! "when": "pass" (the default) = only in slots that pass stack A; "first_slots": N > 0 = the dear steps only in the first N slots of a
//! window, after that those tries go out at the cell's lowest price.

use serde_json::Value;

/// the leader types of a plan, in the order of `Arm::cells`
pub const LT: [&str; 5] = ["bam", "harmonic", "jito", "firedancer", "default"];
/// hard limits of the engine: whatever a file says
pub const MAX_TRIES: u32 = 20;
/// dip105: the most the key "sp1_max_tries" may lift it to
pub const MAX_TRIES_HARD: u32 = 48;
/// dip105: the most GBX fee steps a cell may name
pub const MAX_GBX_STEPS: usize = 8;
pub const MAX_PRICE: u64 = 500_000;
pub const MAX_LANES: usize = 64;
pub const MAX_FIRST: u32 = 1_000;
/// dip96: a Jito tip a try, whatever a file or a key says (dip100: 2,500,000, before 1,000,000; "tip_cap" cuts every tip to 500,000 as long as no
/// key says more); the smallest one Jito takes; the CU limit's range, the normal try's least
pub const MAX_TIP: u64 = 2_500_000;
pub const MIN_TIP: u64 = 1_000;
pub const CU_RANGE: (u64, u64) = (60_000, 200_000);
pub const CU_NORMAL: u64 = 90_000;
/// what a fill was seen to use at most (the engine's own record): a limit below it is said aloud
pub const CU_SEEN: u32 = 103_600;
/// a tip never leaves a try with fewer floors than this
pub const MIN_FLOORS: u64 = 6;
/// the leader type a tip works on
pub const HARMONIC: usize = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub tries: Option<u32>,
    /// the price steps as written: (CU price in micro-lamports, tries); empty = today's price
    pub prices: Vec<(u64, u32)>,
    /// the step of the slot's try i (i mod its length): the steps spread evenly
    pub pat: Vec<u8>,
    /// the cheapest step
    pub low: u8,
    pub lanes: Option<Vec<String>>,
    /// dip96: the tip steps as written (lamports, tries); one step with 0 tries = every try. Empty: no "jito_tip"
    pub tips: Vec<(u64, u32)>,
    /// dip96: with "jito_tip": what the pattern's steps are: (CU price or today's, tip, tries). Empty without it (the steps are the prices)
    pub steps: Vec<(Option<u64>, u64, u32)>,
    pub cu_limit: Option<u32>, pub floors: Option<u8>, pub allow_elsewhere: bool,
    /// dip105: the priority fee (lamports) of the slot's GBX tries, in their order; empty: the key "gbx_fee" decides
    pub gbx_fee: Vec<u64>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Arm { /// true: only in slots that pass stack A
    pub pass: bool, pub first_slots: u32, pub cells: [Option<Cell>; 5] }
#[derive(Clone, Debug, PartialEq)]
pub struct Plan { pub name: String, pub arms: Vec<(String, Arm)> }

/// an arm the engine knows: its name in the file, whether "when": "pass" means something for it
#[derive(Clone, Copy, Debug)]
pub struct ArmDef { pub name: &'static str, pub pass: bool }

/// SPREAD THE STEPS over one slot's tries: at every try the step that is furthest behind its share goes next (ties: the first written).
/// 10 + 4 -> the 4 stand at tries 1, 5, 8, 12 (counted from 0) of 14: gaps of 3 and 4, never a block, also from one slot to the next
pub fn spread(n: &[u32]) -> Vec<u8> {
    let t: u32 = n.iter().sum();
    let mut done = vec![0u32; n.len()];
    (1..=t).map(|i| {
        // share due after try i, less what went out: n_j * i / t - done_j, compared as whole numbers
        let mut best: Option<(i64, usize)> = None;
        for (j, c) in n.iter().enumerate() {
            if done[j] >= *c { continue; }
            let d = *c as i64 * i as i64 - done[j] as i64 * t as i64;
            if best.is_none_or(|b| d > b.0) { best = Some((d, j)); }
        }
        let j = best.map_or(0, |b| b.1);
        done[j] += 1;
        j as u8
    }).collect()
}

/// dip96: SPREAD EACH STEP OVER THE SLOT BY ITSELF (counted round: the pattern starts again in the leader's next slot): the arrangement with the
/// widest smallest gap, each step's gap against its own ideal. Few steps only; many: `spread`
pub fn spread_own(n: &[u32]) -> Vec<u8> {
    let t: usize = n.iter().sum::<u32>() as usize;
    if n.len() < 2 || n.len() > 6 || t > MAX_TRIES as usize { return spread(n); }
    let mut best: Option<((f64, usize), Vec<u8>)> = None;
    for c in 0..4u32.pow(n.len() as u32 - 1) {
        // the first step starts at 0, every other a quarter of its own distance later or not
        let ph = |j: usize| if j == 0 { 0 } else { (c >> (2 * (j as u32 - 1))) & 3 };
        let mut ev: Vec<(u64, u8, u32)> = Vec::with_capacity(t);
        for (j, m) in n.iter().enumerate() { for k in 0..*m { ev.push(((4 * k + ph(j)) as u64 * 1_000_000 / *m as u64, j as u8, k)); } }
        ev.sort_unstable();
        let v: Vec<u8> = ev.iter().map(|e| e.1).collect();
        let g: Vec<usize> = (0..n.len()).map(|j| min_gap(&v, j as u8)).collect();
        let s = (g.iter().zip(n).map(|(g, m)| *g as f64 * *m as f64 / t as f64).fold(f64::MAX, f64::min), g.iter().zip(n).map(|(g, m)| g * *m as usize).sum());
        if best.as_ref().is_none_or(|b| s > b.0) { best = Some((s, v)); }
    }
    best.map_or_else(|| spread(n), |b| b.1)
}
/// the smallest distance in tries between two tries of step `j`, over the end of the pattern too (a step with one try: the pattern's length)
pub fn min_gap(v: &[u8], j: u8) -> usize {
    let p: Vec<usize> = v.iter().enumerate().filter(|x| *x.1 == j).map(|x| x.0).collect();
    (0..p.len()).map(|k| (p[(k + 1) % p.len()] + v.len() - p[k] - 1) % v.len() + 1).min().unwrap_or(v.len())
}
/// dip96: price steps and tip steps side by side in the order written -> the steps (price, tip, tries). `prices` empty: today's price
pub fn merge(prices: &[(u64, u32)], tips: &[(u64, u32)]) -> Vec<(Option<u64>, u64, u32)> {
    match (prices, tips) {
        ([], t) => t.iter().map(|t| (None, t.0, t.1.max(1))).collect(),
        (p, [(l, 0)]) => p.iter().map(|p| (Some(p.0), *l, p.1)).collect(),
        (p, t) => {
            let (mut v, mut i, mut j) = (Vec::new(), 0, 0);
            let (mut a, mut b) = (p[0].1, t.first().map_or(0, |t| t.1));
            while i < p.len() && j < t.len() {
                let m = a.min(b);
                v.push((Some(p[i].0), t[j].0, m));
                a -= m; b -= m;
                if a == 0 { i += 1; a = p.get(i).map_or(0, |x| x.1); }
                if b == 0 { j += 1; b = t.get(j).map_or(0, |x| x.1); }
            }
            v
        }
    }
}

impl Cell {
    /// dip96: does the cell use any of its fields
    pub fn new96(&self) -> bool { !self.tips.is_empty() || self.cu_limit.is_some() || self.floors.is_some() }
    /// try `i` of a slot: its step (None: the cell names no step), its price (None: today's), its Jito tip
    pub fn step(&self, i: u32, dear: bool) -> Option<(u8, Option<u64>, u64)> {
        if self.pat.is_empty() { return None; }
        let s = if dear { self.pat[i as usize % self.pat.len()] } else { self.low };
        Some(match self.steps.get(s as usize) { Some(x) => (s, x.0, x.1), None => (s, Some(self.prices[s as usize].0), 0) })
    }
    /// dip96: the steps of a whole slot of `n` tries: (CU price, tip, tries), cheapest first
    pub fn slot_tips(&self, n: u32, dear: bool, today: u64) -> Vec<(u64, u64, u32)> {
        let mut v: Vec<(u64, u64, u32)> = Vec::new();
        for i in 0..n {
            let (p, t) = self.step(i, dear).map_or((today, 0), |x| (x.1.unwrap_or(today), x.2));
            match v.iter_mut().find(|x| (x.0, x.1) == (p, t)) { Some(x) => x.2 += 1, None => v.push((p, t, 1)) }
        }
        v.sort_unstable();
        v
    }
    /// try `i` of a slot: (its step, its price); None = today's price. `dear` false: a step above the cell's lowest price goes out at the
    /// lowest ("first_slots")
    pub fn price(&self, i: u32, dear: bool) -> Option<(u8, u64)> {
        self.step(i, dear).and_then(|(s, p, _)| p.map(|p| (s, p)))
    }
    /// the prices of a whole slot of `n` tries: (CU price, tries), in the order written
    pub fn slot(&self, n: u32, dear: bool, today: u64) -> Vec<(u64, u32)> {
        let mut v: Vec<(u64, u32)> = Vec::new();
        for i in 0..n {
            let p = self.price(i, dear).map_or(today, |x| x.1);
            match v.iter_mut().find(|x| x.0 == p) { Some(x) => x.1 += 1, None => v.push((p, 1)) }
        }
        v.sort_unstable();
        v
    }
    /// the lanes of a slot's `n` tries when none is full: (lane, tries)
    pub fn lane_mix(&self, seed: usize, n: u32) -> Vec<(String, u32)> {
        let Some(l) = &self.lanes else { return Vec::new() };
        let mut v: Vec<(String, u32)> = Vec::new();
        for i in 0..n as usize {
            let x = &l[(seed + i) % l.len()];
            match v.iter_mut().find(|y| y.0 == *x) { Some(y) => y.1 += 1, None => v.push((x.clone(), 1)) }
        }
        v
    }
}
impl Arm {
    /// the cell for a leader type (its own, else "default"); None: today's sending
    pub fn cell(&self, lt: usize) -> Option<(usize, &Cell)> {
        if let Some(c) = self.cells.get(lt).and_then(|c| c.as_ref()) { return Some((lt, c)); }
        self.cells[4].as_ref().map(|c| (4, c))
    }
}
impl Plan {
    pub fn arm(&self, name: &str) -> Option<&Arm> { self.arms.iter().find(|a| a.0 == name).map(|a| &a.1) }
    /// what it says, short (the change line and the status record)
    pub fn json(&self) -> Value {
        let mut a = serde_json::json!({});
        for (n, x) in &self.arms {
            let mut j = serde_json::json!({"when": if x.pass { "pass" } else { "all" }, "first_slots": x.first_slots});
            for (i, c) in x.cells.iter().enumerate() {
                let Some(c) = c else { continue };
                j[LT[i]] = serde_json::json!({"tries": c.tries, "prices": c.prices.iter().map(|p| serde_json::json!([p.0, p.1])).collect::<Vec<_>>(), "lanes": c.lanes.as_ref().map(|l| {
                    let mut m: Vec<(String, u32)> = Vec::new();
                    for x in l { match m.iter_mut().find(|y| y.0 == *x) { Some(y) => y.1 += 1, None => m.push((x.clone(), 1)) } }
                    m.iter().map(|x| format!("{}x{}", x.0, x.1)).collect::<Vec<_>>().join(" ") })});
                if !c.tips.is_empty() { j[LT[i]]["jito_tip"] = c.tips.iter().map(|t| serde_json::json!([t.0, t.1])).collect::<Vec<_>>().into(); }
                if let Some(l) = c.cu_limit { j[LT[i]]["cu_limit"] = l.into(); }
                if let Some(f) = c.floors { j[LT[i]]["floors"] = f.into(); }
                if !c.gbx_fee.is_empty() { j[LT[i]]["gbx_fee"] = c.gbx_fee.clone().into(); }
            }
            a[n.as_str()] = j;
        }
        serde_json::json!({"name": self.name, "arms": a})
    }
    pub fn desc(&self) -> String {
        let one = |c: &Cell| {
            let p = if c.prices.is_empty() { "today's price".to_string() } else { c.prices.iter().map(|p| format!("{} x {}", p.1, p.0)).collect::<Vec<_>>().join(" + ") };
            let t = match &c.tips[..] { [] => String::new(), [(l, 0)] => format!(", Jito tip {l} on every try"), t => format!(", Jito tip {}", t.iter().map(|t| format!("{} x {}", t.1, t.0)).collect::<Vec<_>>().join(" + ")) };
            let l = c.cu_limit.map_or(String::new(), |l| format!(", CU limit {l}{}", if l < CU_SEEN { format!(" (BELOW the most a fill was seen to use, {CU_SEEN}: some fills will fail)") } else { String::new() }));
            let f = c.floors.map_or(String::new(), |f| format!(", at most {f} floors"));
            let f = if c.gbx_fee.is_empty() { f } else { format!("{f}, GBX fee {} lamports", c.gbx_fee.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" / ")) };
            format!("{} tries ({p}{}{t}{l}{f})", c.tries.map_or("today's".into(), |t| t.to_string()), if c.lanes.is_some() { ", own lanes" } else { "" })
        };
        self.arms.iter().map(|(n, a)| format!("{n} [{}{}] {}", if a.pass { "slots that pass" } else { "all slots" }, if a.first_slots > 0 { format!(", dear steps in the first {} slots", a.first_slots) } else { String::new() },
            a.cells.iter().enumerate().filter_map(|(i, c)| c.as_ref().map(|c| format!("{}: {}", LT[i], one(c)))).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join(" | ")
    }
}

fn only(o: &serde_json::Map<String, Value>, known: &[&str], at: &str) -> Result<(), String> {
    for k in o.keys() { if !known.contains(&k.as_str()) { return Err(format!("{at}: unknown name \"{k}\" (known: {})", known.join(", "))); } }
    Ok(())
}
fn int(x: &Value, lo: u64, hi: u64, at: &str) -> Result<u64, String> { x.as_u64().filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("{at}: {x} (a whole number {lo}..{hi})")) }

fn cell(v: &Value, at: &str, lt: usize, lanes: &[String], max_tries: u32) -> Result<Cell, String> {
    // dip105: the limit of tries a slot is the caller's (the key "sp1_max_tries"; `parse`: 20 as before), never above the hard one
    let maxt = max_tries.clamp(1, MAX_TRIES_HARD);
    let o = v.as_object().ok_or_else(|| format!("{at}: not an object"))?;
    only(o, &["tries", "prices", "lanes", "jito_tip", "cu_limit", "floors", "allow_elsewhere", "gbx_fee"], at)?;
    // dip105
    let mut gbx_fee: Vec<u64> = Vec::new();
    if let Some(x) = o.get("gbx_fee") {
        let (lo, hi) = (crate::send::gbx::MIN_FEE, crate::send::gbx::MAX_FEE);
        if x.is_number() { gbx_fee.push(int(x, lo, hi, &format!("{at}.gbx_fee"))?); }
        else {
            let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_GBX_STEPS).ok_or_else(|| format!("{at}.gbx_fee: lamports, or a list of 1..{MAX_GBX_STEPS} lamport amounts"))?;
            for (i, f) in a.iter().enumerate() { gbx_fee.push(int(f, lo, hi, &format!("{at}.gbx_fee[{i}]"))?); }
        }
    }
    let tries = match o.get("tries") { None => None, Some(x) => Some(int(x, 1, maxt as u64, &format!("{at}.tries"))? as u32) };
    let mut prices: Vec<(u64, u32)> = Vec::new();
    if let Some(x) = o.get("prices") {
        let a = x.as_array().filter(|a| !a.is_empty()).ok_or_else(|| format!("{at}.prices: a list of {{\"cu_price\": .., \"n\": ..}}"))?;
        for (i, s) in a.iter().enumerate() {
            let at = format!("{at}.prices[{i}]");
            let s = s.as_object().ok_or_else(|| format!("{at}: not an object"))?;
            only(s, &["cu_price", "n"], &at)?;
            let p = int(s.get("cu_price").ok_or_else(|| format!("{at}: no \"cu_price\""))?, 0, MAX_PRICE, &format!("{at}.cu_price"))?;
            let n = int(s.get("n").ok_or_else(|| format!("{at}: no \"n\""))?, 1, maxt as u64, &format!("{at}.n"))? as u32;
            if prices.iter().any(|x| x.0 == p) { return Err(format!("{at}: price {p} stands there twice")); }
            prices.push((p, n));
        }
        let sum: u32 = prices.iter().map(|p| p.1).sum();
        if sum > maxt { return Err(format!("{at}.prices: {sum} tries (at most {maxt} a slot)")); }
        if let Some(t) = tries { if t != sum { return Err(format!("{at}: tries {t}, but the price steps name {sum}")); } }
    }
    let lanes = match o.get("lanes") {
        None => None,
        Some(x) => {
            let a = x.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_LANES).ok_or_else(|| format!("{at}.lanes: a list of 1..{MAX_LANES} lane names"))?;
            let mut v = Vec::new();
            for l in a {
                let l = l.as_str().ok_or_else(|| format!("{at}.lanes: {l} is not a name"))?;
                if !lanes.iter().any(|x| x == l) { return Err(format!("{at}.lanes: \"{l}\" is not a lane of --presend-live-routes (its lanes: {})", lanes.join(", "))); }
                v.push(l.to_string());
            }
            Some(v)
        }
    };
    // dip96
    let allow_elsewhere = match o.get("allow_elsewhere") { None => false, Some(x) => x.as_bool().ok_or_else(|| format!("{at}.allow_elsewhere: {x} (true | false)"))? };
    let mut tips: Vec<(u64, u32)> = Vec::new();
    if let Some(x) = o.get("jito_tip") {
        if lt != HARMONIC && !allow_elsewhere { return Err(format!("{at}.jito_tip: a tip moves a failing try only on Harmonic leaders (BAM: no effect, the others: not tested); write \"allow_elsewhere\": true to do it all the same")); }
        let lam = |v: &Value, at: &str| int(v, 0, MAX_TIP, at).and_then(|t| if t == 0 || t >= MIN_TIP { Ok(t) } else { Err(format!("{at}: {t} (0 = none, else at least {MIN_TIP} lamports)")) });
        if x.is_number() { tips.push((lam(x, &format!("{at}.jito_tip"))?, 0)); }
        else {
            let a = x.as_array().filter(|a| !a.is_empty()).ok_or_else(|| format!("{at}.jito_tip: lamports, or a list of {{\"lamports\": .., \"tries\": ..}}"))?;
            for (i, s) in a.iter().enumerate() {
                let at = format!("{at}.jito_tip[{i}]");
                let s = s.as_object().ok_or_else(|| format!("{at}: not an object"))?;
                only(s, &["lamports", "tries"], &at)?;
                let l = lam(s.get("lamports").ok_or_else(|| format!("{at}: no \"lamports\""))?, &format!("{at}.lamports"))?;
                let n = int(s.get("tries").ok_or_else(|| format!("{at}: no \"tries\""))?, 1, maxt as u64, &format!("{at}.tries"))? as u32;
                if tips.iter().any(|x| x.0 == l) { return Err(format!("{at}: {l} lamports stand there twice")); }
                tips.push((l, n));
            }
            let sum: u32 = tips.iter().map(|t| t.1).sum();
            if sum > maxt { return Err(format!("{at}.jito_tip: {sum} tries (at most {maxt} a slot)")); }
            let want = tries.or_else(|| if prices.is_empty() { None } else { Some(prices.iter().map(|p| p.1).sum()) });
            if let Some(t) = want { if t != sum { return Err(format!("{at}: {t} tries, but the tip steps name {sum}")); } }
        }
    }
    let cu_limit = match o.get("cu_limit") {
        None => None,
        Some(x) => {
            let l = int(x, CU_RANGE.0, CU_RANGE.1, &format!("{at}.cu_limit"))?;
            if l < CU_NORMAL { return Err(format!("{at}.cu_limit: {l}: below {CU_NORMAL} the normal try (it creates two accounts) runs out of compute")); }
            Some(l as u32)
        }
    };
    let floors = match o.get("floors") { None => None, Some(x) => Some(int(x, MIN_FLOORS, 16, &format!("{at}.floors"))? as u8) };
    if tips.is_empty() {
        let pat = spread(&prices.iter().map(|p| p.1).collect::<Vec<_>>());
        let low = prices.iter().enumerate().min_by_key(|x| x.1.0).map_or(0, |x| x.0 as u8);
        return Ok(Cell { tries, prices, pat, low, lanes, tips, steps: Vec::new(), cu_limit, floors, allow_elsewhere, gbx_fee });
    }
    let steps = merge(&prices, &tips);
    let pat = spread_own(&steps.iter().map(|s| s.2).collect::<Vec<_>>());
    let low = steps.iter().enumerate().min_by_key(|x| (x.1.0, x.1.1)).map_or(0, |x| x.0 as u8);
    Ok(Cell { tries, prices, pat, low, lanes, tips, steps, cu_limit, floors, allow_elsewhere, gbx_fee })
}

/// the plan file's bytes. `arms`: the engine's arms; `lanes`: the lanes of the run's pre-send routes. Err: why it is refused
pub fn parse(b: &[u8], arms: &[ArmDef], lanes: &[String]) -> Result<Plan, String> { parse_max(b, arms, lanes, MAX_TRIES) }
/// dip105: `parse` with another limit of tries a slot (1..=MAX_TRIES_HARD; the control key "sp1_max_tries")
pub fn parse_max(b: &[u8], arms: &[ArmDef], lanes: &[String], max_tries: u32) -> Result<Plan, String> {
    let v: Value = serde_json::from_slice(b).map_err(|e| format!("bad JSON: {e}"))?;
    let o = v.as_object().ok_or("not an object")?;
    only(o, &["name", "note", "arms"], "the plan")?;
    let name = o.get("name").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty() && s.len() <= 40).ok_or("\"name\": a text of 1..40 characters")?.to_string();
    let a = o.get("arms").and_then(|x| x.as_object()).filter(|a| !a.is_empty()).ok_or("\"arms\": an object with at least one arm")?;
    let mut out = Vec::new();
    for (n, x) in a {
        let d = arms.iter().find(|d| d.name == n).ok_or_else(|| format!("arms: unknown arm \"{n}\" (known: {})", arms.iter().map(|d| d.name).collect::<Vec<_>>().join(", ")))?;
        let x = x.as_object().ok_or_else(|| format!("{n}: not an object"))?;
        let mut known = vec!["when", "first_slots"]; known.extend(LT);
        only(x, &known, n)?;
        let pass = match x.get("when") { None => true, Some(w) => match w.as_str() { Some("pass") => true, Some("all") => false, _ => return Err(format!("{n}.when: {w} (pass | all)")) } };
        if pass && !d.pass { return Err(format!("{n}: \"when\": \"pass\" (also the default) has no meaning for this arm: stack A judges only {}; write \"when\": \"all\"", arms.iter().filter(|d| d.pass).map(|d| d.name).collect::<Vec<_>>().join(", "))); }
        let first_slots = match x.get("first_slots") { None => 0, Some(v) => int(v, 0, MAX_FIRST as u64, &format!("{n}.first_slots"))? as u32 };
        let mut cells: [Option<Cell>; 5] = Default::default();
        for (i, t) in LT.iter().enumerate() { if let Some(c) = x.get(*t) { cells[i] = Some(cell(c, &format!("{n}.{t}"), i, lanes, max_tries)?); } }
        if cells.iter().all(|c| c.is_none()) { return Err(format!("{n}: no leader type ({})", LT.join(", "))); }
        out.push((n.clone(), Arm { pass, first_slots, cells }));
    }
    Ok(Plan { name, arms: out })
}

/// sha256 of the file's bytes, as the control key carries it
pub fn sha256_hex(b: &[u8]) -> String { use sha2::Digest; sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }

/// the interval between two tries of `n` a slot (the engine's Pace formula)
pub fn interval(slot_ns: u64, n: u32) -> u64 { (slot_ns / (n as u64).clamp(1, 1000)).max(1) }

/// what ONE planned try stands for in today's sending: today's fee per try x today's tries per planned try (`iv` / `iv0`: the plan's and
/// today's interval), to the nearest lamport. The failed fee above it is the plan's extra
pub fn today_share(fee0: u64, iv: u64, iv0: u64) -> u64 { let d = iv0.max(1) as u128; ((fee0 as u128 * iv as u128 + d / 2) / d).min(u64::MAX as u128) as u64 }

#[cfg(test)]
mod tests {
    use super::*;
    const ARMS: [ArmDef; 3] = [ArmDef { name: "t2", pass: true }, ArmDef { name: "ra", pass: true }, ArmDef { name: "bn1", pass: false }];
    fn lanes() -> Vec<String> { ["flashblock-ps", "speedlanding-ps", "astralane-ps"].iter().map(|s| s.to_string()).collect() }
    fn p(j: &str) -> Result<Plan, String> { parse(j.as_bytes(), &ARMS, &lanes()) }

    #[test]
    fn sendplan_spread_is_even_and_exact() {
        let v = spread(&[10, 4]);
        assert_eq!(v, vec![0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0]);
        assert_eq!((spread(&[14]), spread(&[]), spread(&[1, 1])), (vec![0u8; 14], vec![], vec![0, 1]));
        // every mix up to 20 tries: the counts are exact, and between two dear tries of any two neighbouring slots the gap is n/m rounded
        for n in 1..=20u32 { for m in 1..n {
            let v = spread(&[n - m, m]);
            assert_eq!((v.len(), v.iter().filter(|x| **x == 1).count()), (n as usize, m as usize));
            let two: Vec<usize> = v.iter().chain(v.iter()).enumerate().filter(|x| *x.1 == 1).map(|x| x.0).collect();
            for g in two.windows(2) { let d = (g[1] - g[0]) as f64; assert!(d >= (n as f64 / m as f64).floor() - 1.0 && d <= (n as f64 / m as f64).ceil() + 1.0, "{n} {m}: {two:?}"); }
        } }
        // three steps
        let v = spread(&[6, 3, 1]);
        assert_eq!((v.iter().filter(|x| **x == 0).count(), v.iter().filter(|x| **x == 1).count(), v.iter().filter(|x| **x == 2).count()), (6, 3, 1));
    }

    #[test]
    fn sendplan_reads_the_recipe() {
        let j = r#"{"name": "dense", "note": "x", "arms": {"t2": {"bam": {"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}], "lanes": ["flashblock-ps", "speedlanding-ps"]},
            "jito": {"tries": 14, "prices": [{"cu_price": 1000, "n": 14}]}}, "ra": {"when": "all", "first_slots": 6, "default": {}}}}"#;
        let x = p(j).unwrap();
        let t = x.arm("t2").unwrap();
        assert!(t.pass && t.first_slots == 0 && !x.arm("ra").unwrap().pass && x.arm("ra").unwrap().first_slots == 6 && x.arm("bn1").is_none());
        let (i, c) = t.cell(0).unwrap();
        assert_eq!((i, c.tries, c.slot(14, true, 7), c.slot(14, false, 7)), (0, Some(14), vec![(50_000, 10), (420_000, 4)], vec![(50_000, 14)]));
        assert_eq!((c.price(0, true), c.price(1, true), c.price(1, false), c.price(15, true)), (Some((0, 50_000)), Some((1, 420_000)), Some((0, 50_000)), Some((1, 420_000))));
        assert_eq!(c.lane_mix(3, 5), vec![("speedlanding-ps".into(), 3), ("flashblock-ps".into(), 2)]);
        // harmonic, firedancer and the rest: no cell and no default: today's sending; ra: its empty default = today's sending, tagged
        assert!(t.cell(1).is_none() && t.cell(3).is_none() && t.cell(4).is_none());
        let (i, c) = x.arm("ra").unwrap().cell(2).unwrap();
        assert_eq!((i, c.tries, c.price(3, true), c.lanes.is_none(), c.slot(12, true, 1000)), (4, None, None, true, vec![(1000, 12)]));
        assert!(x.desc().contains("10 x 50000 + 4 x 420000") && x.json()["arms"]["t2"]["bam"]["lanes"] == "flashblock-psx1 speedlanding-psx1");
    }

    #[test]
    fn sendplan_refuses() {
        let bad = |j: &str, w: &str| { let e = p(j).unwrap_err(); assert!(e.contains(w), "{j} -> {e}"); };
        let t2 = |c: &str| format!(r#"{{"name": "x", "arms": {{"t2": {{"bam": {c}}}}}}}"#);
        bad("{", "bad JSON"); bad("[]", "not an object"); bad(r#"{"arms": {}}"#, "name"); bad(r#"{"name": "x", "arms": {}}"#, "arms"); bad(r#"{"name": "x", "arms": {"t2": {}}}"#, "no leader type");
        bad(r#"{"name": "x", "arms": {"t3": {"bam": {}}}}"#, "unknown arm"); bad(r#"{"name": "x", "arms": {"t2": {"bam": {}}}, "mode": "live"}"#, "unknown name \"mode\"");
        bad(r#"{"name": "x", "arms": {"t2": {"fd": {}}}}"#, "unknown name \"fd\""); bad(r#"{"name": "x", "arms": {"t2": {"when": "odd", "bam": {}}}}"#, "pass | all");
        bad(r#"{"name": "x", "arms": {"bn1": {"bam": {}}}}"#, "has no meaning"); assert!(p(r#"{"name": "x", "arms": {"bn1": {"when": "all", "bam": {}}}}"#).is_ok());
        bad(&t2(r#"{"tries": 21}"#), "1..20"); bad(&t2(r#"{"tries": 0}"#), "1..20"); bad(&t2(r#"{"tries": 2.5}"#), "whole number"); bad(&t2(r#"{"try": 2}"#), "unknown name");
        bad(&t2(r#"{"prices": []}"#), "a list"); bad(&t2(r#"{"prices": [{"cu_price": 500001, "n": 1}]}"#), "0..500000"); bad(&t2(r#"{"prices": [{"cu_price": 5}]}"#), "no \"n\"");
        bad(&t2(r#"{"tries": 14, "prices": [{"cu_price": 5, "n": 10}, {"cu_price": 6, "n": 3}]}"#), "name 13"); bad(&t2(r#"{"prices": [{"cu_price": 5, "n": 10}, {"cu_price": 5, "n": 3}]}"#), "twice");
        bad(&t2(r#"{"prices": [{"cu_price": 5, "n": 15}, {"cu_price": 6, "n": 6}]}"#), "21 tries"); bad(&t2(r#"{"lanes": ["nozomi"]}"#), "not a lane"); bad(&t2(r#"{"lanes": []}"#), "1..64"); bad(&t2(r#"{"tries": null}"#), "whole number");
        assert!(p(&t2(r#"{"tries": 20, "prices": [{"cu_price": 500000, "n": 20}]}"#)).is_ok());
    }

    #[test]
    fn sendplan96_tips_steps_and_spread() {
        let h = |c: &str| p(&format!(r#"{{"name": "x", "arms": {{"t2": {{"harmonic": {c}}}}}}}"#)).map(|x| x.arm("t2").unwrap().cells[HARMONIC].clone().unwrap());
        // the ladder of LANDING2: 14 tries at 1,000; every step by itself at least 3 tries (>= 46 ms of a 216 ms slot) apart, also into the next slot
        let c = h(r#"{"tries": 14, "prices": [{"cu_price": 1000, "n": 14}], "jito_tip": [{"lamports": 20000, "tries": 3}, {"lamports": 80000, "tries": 4}, {"lamports": 200000, "tries": 4}, {"lamports": 500000, "tries": 3}]}"#).unwrap();
        assert_eq!(c.steps, vec![(Some(1000), 20_000, 3), (Some(1000), 80_000, 4), (Some(1000), 200_000, 4), (Some(1000), 500_000, 3)]);
        assert_eq!((c.slot(14, true, 7), c.slot_tips(14, true, 7)), (vec![(1000, 14)], vec![(1000, 20_000, 3), (1000, 80_000, 4), (1000, 200_000, 4), (1000, 500_000, 3)]));
        for j in 0..4u8 { assert!(min_gap(&c.pat, j) >= 3, "step {j}: {:?}", c.pat); }
        assert!((0..14).all(|i| c.price(i, true) == Some((c.pat[i as usize], 1000))) && c.step(3, false) == Some((0, Some(1000), 20_000)));
        // one value on every try, today's price and pace
        let c = h(r#"{"jito_tip": 150000}"#).unwrap();
        assert_eq!((c.tries, c.price(5, true), c.step(5, true), c.slot(12, true, 50_000), c.slot_tips(12, true, 50_000), c.new96()), (None, None, Some((0, None, 150_000)), vec![(50_000, 12)], vec![(50_000, 150_000, 12)], true));
        // price steps and tip steps side by side, in the order written
        let c = h(r#"{"tries": 14, "prices": [{"cu_price": 1000, "n": 10}, {"cu_price": 50000, "n": 4}], "jito_tip": [{"lamports": 20000, "tries": 5}, {"lamports": 80000, "tries": 9}]}"#).unwrap();
        assert_eq!(c.steps, vec![(Some(1000), 20_000, 5), (Some(1000), 80_000, 5), (Some(50_000), 80_000, 4)]);
        assert_eq!((c.pat.len(), c.slot(14, true, 7)), (14, vec![(1000, 10), (50_000, 4)]));
        let c = h(r#"{"prices": [{"cu_price": 5, "n": 3}, {"cu_price": 9, "n": 1}], "jito_tip": 1000, "cu_limit": 92000, "floors": 6}"#).unwrap();
        assert_eq!((c.steps.clone(), c.cu_limit, c.floors), (vec![(Some(5), 1000, 3), (Some(9), 1000, 1)], Some(92_000), Some(6)));
        // 0 = no tip on that step; without "jito_tip" the pattern is dip94's
        assert_eq!(h(r#"{"tries": 2, "jito_tip": [{"lamports": 0, "tries": 1}, {"lamports": 5000, "tries": 1}]}"#).unwrap().slot_tips(2, true, 7), vec![(7, 0, 1), (7, 5000, 1)]);
        let c = h(r#"{"tries": 14, "prices": [{"cu_price": 50000, "n": 10}, {"cu_price": 420000, "n": 4}], "floors": 6}"#).unwrap();
        assert_eq!((c.pat.clone(), c.steps.is_empty(), c.price(1, true), c.step(1, true)), (spread(&[10, 4]), true, Some((1, 420_000)), Some((1, Some(420_000), 0))));
        // every mix of up to 5 steps: the counts stay exact, no step's smallest gap is under half its ideal
        for a in 1..6u32 { for b in 0..6u32 { for d in 0..5u32 { for e in 0..4u32 {
            let n: Vec<u32> = [a, b, d, e].into_iter().filter(|x| *x > 0).collect();
            let v = spread_own(&n);
            let t: u32 = n.iter().sum();
            assert_eq!(v.len(), t as usize);
            for (j, m) in n.iter().enumerate() { assert_eq!(v.iter().filter(|x| **x == j as u8).count(), *m as usize); assert!(min_gap(&v, j as u8) as f64 >= (t as f64 / *m as f64 / 2.0).floor(), "{n:?} {v:?}"); }
        } } } }
        let x = p(r#"{"name": "x", "arms": {"t2": {"harmonic": {"tries": 14, "jito_tip": 150000, "cu_limit": 92000, "floors": 6}}}}"#).unwrap();
        assert!(x.desc().contains("Jito tip 150000 on every try") && x.desc().contains("BELOW the most a fill was seen to use") && x.desc().contains("at most 6 floors"), "{}", x.desc());
        assert_eq!((&x.json()["arms"]["t2"]["harmonic"]["jito_tip"], &x.json()["arms"]["t2"]["harmonic"]["cu_limit"]), (&serde_json::json!([[150000, 0]]), &serde_json::json!(92000)));
    }

    #[test]
    fn sendplan96_refuses() {
        let e = |t: &str, c: &str| p(&format!(r#"{{"name": "x", "arms": {{"t2": {{"{t}": {c}}}}}}}"#)).unwrap_err();
        for t in ["bam", "jito", "firedancer", "default"] {
            assert!(e(t, r#"{"jito_tip": 150000}"#).contains("only on Harmonic"));
            assert!(p(&format!(r#"{{"name": "x", "arms": {{"t2": {{"{t}": {{"jito_tip": 150000, "allow_elsewhere": true}}}}}}}}"#)).is_ok());
        }
        for (c, w) in [(r#"{"jito_tip": 2500001}"#, "0..2500000"), (r#"{"jito_tip": [{"lamports": 2500001, "tries": 1}]}"#, "0..2500000"), (r#"{"jito_tip": 999}"#, "at least 1000"), (r#"{"jito_tip": -1}"#, "whole number"), (r#"{"jito_tip": 1.5}"#, "whole number"), (r#"{"jito_tip": "150000"}"#, "lamports, or a list"), (r#"{"jito_tip": []}"#, "lamports, or a list"),
            (r#"{"jito_tip": [{"lamports": 5000}]}"#, "no \"tries\""), (r#"{"jito_tip": [{"tries": 5}]}"#, "no \"lamports\""), (r#"{"jito_tip": [{"lamports": 5000, "n": 5}]}"#, "unknown name"),
            (r#"{"jito_tip": [{"lamports": 5000, "tries": 5}, {"lamports": 5000, "tries": 2}]}"#, "twice"), (r#"{"tries": 14, "jito_tip": [{"lamports": 5000, "tries": 13}]}"#, "name 13"),
            (r#"{"prices": [{"cu_price": 5, "n": 4}], "jito_tip": [{"lamports": 5000, "tries": 5}]}"#, "name 5"), (r#"{"jito_tip": [{"lamports": 5000, "tries": 15}, {"lamports": 6000, "tries": 6}]}"#, "21 tries"),
            (r#"{"cu_limit": 59999}"#, "60000..200000"), (r#"{"cu_limit": 200001}"#, "60000..200000"), (r#"{"cu_limit": 89999}"#, "below 90000"), (r#"{"floors": 5}"#, "6..16"), (r#"{"floors": 17}"#, "6..16"), (r#"{"allow_elsewhere": 1}"#, "true | false"), (r#"{"jito_tips": 5}"#, "unknown name")] {
            let g = e("harmonic", c); assert!(g.contains(w), "{c} -> {g}");
        }
        assert!(p(r#"{"name": "x", "arms": {"t2": {"bam": {"cu_limit": 90000, "floors": 16}, "harmonic": {"jito_tip": 2500000, "cu_limit": 200000}}}}"#).is_ok());
        // the SEAT study's ladder of 25 Dec (8 tries, each its own tip up to 2,400,000): taken whole
        let j = r#"{"name": "l", "arms": {"t2": {"harmonic": {"tries": 8, "prices": [{"cu_price": 1000, "n": 8}], "floors": 6, "jito_tip": [{"lamports": 2400000, "tries": 1}, {"lamports": 20000, "tries": 1}, {"lamports": 1200000, "tries": 1}, {"lamports": 250000, "tries": 1},
            {"lamports": 1700000, "tries": 1}, {"lamports": 110000, "tries": 1}, {"lamports": 800000, "tries": 1}, {"lamports": 500000, "tries": 1}]}}}}"#;
        let x = p(j).unwrap();
        let c = x.arm("t2").unwrap().cells[HARMONIC].clone().unwrap();
        let mut t: Vec<u64> = (0..8).map(|i| c.step(i, true).unwrap().2).collect(); t.sort();
        assert_eq!(t, [20_000, 110_000, 250_000, 500_000, 800_000, 1_200_000, 1_700_000, 2_400_000]);
    }

    #[test]
    fn sendplan_money() {
        // BAM, 110,000 CU: 50k = 10,500, 420k = 51,200; 14 planned tries in the place of 12 (6) of today's 50k ones
        let f = |p: u64| 5_000 + (110_000 * p).div_ceil(1_000_000);
        assert_eq!((f(50_000), f(420_000), f(1_000)), (10_500, 51_200, 5_110));
        let slot = 233_000_000u64;
        let (iv, i12, i6) = (interval(slot, 14), interval(slot, 12), interval(slot, 6));
        let plan: u64 = [(50_000u64, 10u64), (420_000, 4)].iter().map(|(p, n)| f(*p) * n).sum();
        let extra = |iv0: u64| plan as i64 - 14 * today_share(f(50_000), iv, iv0) as i64;
        assert_eq!(plan, 309_800);
        assert!((extra(i12) - (309_800 - 126_000)).abs() < 20 && (extra(i6) - (309_800 - 63_000)).abs() < 20, "{} {}", extra(i12), extra(i6));
        assert_eq!(today_share(10_500, iv, iv), 10_500);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    /// dip105: the limit of tries a slot is the caller's: 20 as before through `parse`, up to 48 through `parse_max`; "gbx_fee"
    #[test]
    fn dip105_tries_up_to_the_key_and_the_gbx_fee() {
        let plan = |n: u32, extra: &str| format!(r#"{{"name": "p", "arms": {{"t2": {{"jito": {{"tries": {n}, "prices": [{{"cu_price": 1000, "n": {n}}}]{extra}}}}}}}}}"#);
        let cell = |p: &Plan| p.arms[0].1.cells[2].clone().unwrap();
        // as before: 20 pass, 21 is refused, with the old words
        assert_eq!(cell(&parse(plan(20, "").as_bytes(), &ARMS, &lanes()).unwrap()).tries, Some(20));
        let e = parse(plan(21, "").as_bytes(), &ARMS, &lanes()).unwrap_err();
        assert!(e.contains("t2.jito.tries: 21 (a whole number 1..20)"), "{e}");
        // with the key's limit: 21..48 pass, the limit + 1 is refused; a limit above the hard one is the hard one; 0 is 1
        for (max, n, ok) in [(21, 21, true), (21, 22, false), (36, 36, true), (48, 48, true), (48, 49, false), (500, 48, true), (500, 49, false), (0, 1, true), (0, 2, false), (13, 14, false)] {
            let r = parse_max(plan(n, "").as_bytes(), &ARMS, &lanes(), max);
            assert_eq!(r.is_ok(), ok, "{max} {n} {r:?}");
            if let Ok(p) = r { let c = cell(&p); assert_eq!((c.tries, c.pat.len(), c.slot(n, true, 5).iter().map(|x| x.1).sum::<u32>()), (Some(n), n as usize, n)); }
        }
        // the steps' sum is held to the same limit; 48 tries in two steps spread without a block
        let two = r#"{"name": "p", "arms": {"t2": {"jito": {"tries": 48, "prices": [{"cu_price": 1000, "n": 36}, {"cu_price": 50000, "n": 12}]}}}}"#;
        assert!(parse(two.as_bytes(), &ARMS, &lanes()).is_err());
        let c = cell(&parse_max(two.as_bytes(), &ARMS, &lanes(), 48).unwrap());
        assert_eq!((c.pat.len(), c.pat.iter().filter(|x| **x == 1).count(), min_gap(&c.pat, 1)), (48, 12, 4));
        assert_eq!(interval(216_000_000, 48), 4_500_000);
        // a Jito tip ladder over more than 20 tries: every step still gets its tries
        let tip = r#"{"name": "p", "arms": {"t2": {"harmonic": {"tries": 30, "jito_tip": [{"lamports": 0, "tries": 18}, {"lamports": 20000, "tries": 12}]}}}}"#;
        let c = parse_max(tip.as_bytes(), &ARMS, &lanes(), 30).unwrap().arms[0].1.cells[1].clone().unwrap();
        assert_eq!((0..30).filter(|i| c.step(*i, true).unwrap().2 == 20_000).count(), 12);
        assert!(parse_max(tip.as_bytes(), &ARMS, &lanes(), 29).is_err());
        // "gbx_fee": one number or a list; absent: empty (dip96's cell)
        assert!(cell(&parse(plan(13, "").as_bytes(), &ARMS, &lanes()).unwrap()).gbx_fee.is_empty());
        assert_eq!(cell(&parse(plan(13, r#", "gbx_fee": 2200000"#).as_bytes(), &ARMS, &lanes()).unwrap()).gbx_fee, [2_200_000]);
        let p = parse(plan(13, r#", "gbx_fee": [1800000, 7950000, 5000]"#).as_bytes(), &ARMS, &lanes()).unwrap();
        assert_eq!(cell(&p).gbx_fee, [1_800_000, 7_950_000, 5_000]);
        assert!(p.desc().contains("GBX fee 1800000 / 7950000 / 5000 lamports") && p.json()["arms"]["t2"]["jito"]["gbx_fee"][1] == 7_950_000);
        // it moves no price step of the normal tries
        assert_eq!(cell(&p).slot(13, true, 9), cell(&parse(plan(13, "").as_bytes(), &ARMS, &lanes()).unwrap()).slot(13, true, 9));
        for bad in [r#", "gbx_fee": 4999"#, r#", "gbx_fee": 10000001"#, r#", "gbx_fee": []"#, r#", "gbx_fee": [5000, 1]"#, r#", "gbx_fee": "2200000""#, r#", "gbx_fee": [1,2,3,4,5,6,7,8,9]"#, r#", "gbx_fee": 2.5"#, r#", "gbx_fees": 5000"#] {
            assert!(parse(plan(13, bad).as_bytes(), &ARMS, &lanes()).is_err(), "{bad}");
        }
    }
}
