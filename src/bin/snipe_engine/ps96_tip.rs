// =====================================================================================================================
// dip96 JITO TIP and CU LIMIT per plan cell (24 Dec 2026): what a cell of the SEND PLAN (ps94_sp1.rs) may say beyond price, tries and lanes. The pure
// parts: src/sendplan.rs (the file: "jito_tip", "cu_limit", "floors", "allow_elsewhere"; the steps and their spread), src/jitotip.rs (the
// transfer, and the check that a list can succeed only by a buy). A plan without these fields and without the keys below = dip94 byte for byte.
//
// ONE PLANNED TRY, in the sender:
//   1. its STEP (CU price, tip) comes from its place in the slot; its CU limit = the cell's + 1,500 for each step of our token account's address
//   2. the tip it carries: the step's, at most "tip_cap", never above 2,500,000 lamports (dip100; before 1,000,000); none on a lane that was stopped, none on the "without" half of
//      "tip_ab"
//   3. the try is built with the tip as its LAST instruction by the guard's own size loop: it drops holder floors from the tail until it fits
//      (49 bytes). Fewer than "tip_min_floors" left because of that: built again WITHOUT the tip, as today ("few_floors")
//   4. jitotip::can_tip looks at the finished list: whatever could succeed without a buy goes out without the tip
// A FAILED OR DO-NOTHING TRY NEVER PAYS THE TIP: the transfer stands behind the guard, the account creation and the buy in the same transaction.
//
// KEYS (the ledger control file; read with "sp1"; only a plan with "jito_tip" makes them do anything):
//   "tip_cap"          lamports 1,000..2,500,000, absent 500,000: the most a try's tip may be (a higher step is cut to it, counted "capped")
//   "tip_ab"           off | tries, absent off. tries = THE RANK TEST: within a window's slot every second try of a step carries its tip, the other not (which
//                      half starts changes from slot to slot); all tries of the cell carry the same number of floors (the cell's "floors", else "tip_min_floors")
//   "tip_min_floors"   6..16, absent 6
//   "tip_lane_min"     10..10,000, absent 30; "tip_lane_gap" 0.02..1, absent 0.10; "tip_lane_z" 1..10, absent 3: THE LANE STOP: a lane stops getting tips when, of
//                      at least "tip_lane_min" tipped tries on it, the share refused or never seen on chain is higher than that of the untipped ones on the
//                      same lane by "tip_lane_gap" or more AND by "tip_lane_z" standard errors or more. Its tries go on without the tip. It holds until
//                      "sp1" reads something else than live
//
// MONEY: Att.tip = the lane's tip + the Jito tip, so a fill's cost, P&L, budgets and the kill switch hold it like the lane's; the paid Jito tips count
// into "sp1_fee_cap" too. Records: "sp1" of a try gets tip, tip_plan, tip_ab, tip_no (why not), cu_limit, floors, floors_dropped; sp1_status gets
// "tips" {paid, fills, ...} and "tip_lanes" (tried / accepted / refused / no answer / unseen, tipped and untipped, by lane and leader type).
// =====================================================================================================================
use super::*;
use super::ps43_guard::GTry;
use super::ps94_sp1::{Tp, G_PLAN};
use arbx::jitotip as jt;
use arbx::sendplan as sp;

pub const K_CAP: &str = "tip_cap";
pub const K_AB: &str = "tip_ab";
pub const K_FLOORS: &str = "tip_min_floors";
pub const K_LMIN: &str = "tip_lane_min";
pub const K_LGAP: &str = "tip_lane_gap";
pub const K_LZ: &str = "tip_lane_z";
pub const KEYS: [&str; 6] = [K_CAP, K_AB, K_FLOORS, K_LMIN, K_LGAP, K_LZ];

/// the keys
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TipK { pub cap: u64, /// "tries"
    pub ab: bool, pub floors: u8, pub lmin: u32, pub lgap: f64, pub lz: f64 }
impl Default for TipK { fn default() -> TipK { TipK { cap: 500_000, ab: false, floors: sp::MIN_FLOORS as u8, lmin: 30, lgap: 0.10, lz: 3.0 } } }
pub fn check(k: &str, x: &serde_json::Value) -> std::result::Result<(), String> {
    let n = |lo: u64, hi: u64| x.as_u64().filter(|v| (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("a whole number {lo}..{hi}"));
    let f = |lo: f64, hi: f64| x.as_f64().filter(|v| v.is_finite() && (lo..=hi).contains(v)).map(|_| ()).ok_or_else(|| format!("a number {lo}..{hi}"));
    match k {
        K_CAP => n(sp::MIN_TIP, sp::MAX_TIP).map_err(|e| format!("{e} lamports")),
        K_AB => x.as_str().filter(|s| ["off", "tries"].contains(s)).map(|_| ()).ok_or_else(|| "off | tries".into()),
        K_FLOORS => n(sp::MIN_FLOORS, 16), K_LMIN => n(10, 10_000), K_LGAP => f(0.02, 1.0), _ => f(1.0, 10.0),
    }
}
impl TipK {
    /// a checked value into its field
    pub fn put(&mut self, k: &str, x: &serde_json::Value) {
        match k {
            K_CAP => self.cap = x.as_u64().unwrap(), K_AB => self.ab = x == "tries", K_FLOORS => self.floors = x.as_u64().unwrap() as u8,
            K_LMIN => self.lmin = x.as_u64().unwrap() as u32, K_LGAP => self.lgap = x.as_f64().unwrap(), _ => self.lz = x.as_f64().unwrap(),
        }
    }
    /// a refused value: the old one stays
    pub fn keep(&mut self, k: &str, o: &TipK) {
        match k { K_CAP => self.cap = o.cap, K_AB => self.ab = o.ab, K_FLOORS => self.floors = o.floors, K_LMIN => self.lmin = o.lmin, K_LGAP => self.lgap = o.lgap, _ => self.lz = o.lz }
    }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({K_CAP: self.cap, K_AB: if self.ab { "tries" } else { "off" }, K_FLOORS: self.floors, K_LMIN: self.lmin, K_LGAP: self.lgap, K_LZ: self.lz}) }
}

// ---------------------------------------------------------------------------------------------------------------- one try
/// the dip96 part of one try (all zero: the cell has none of its fields, or the try is not the plan's)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct T96 { pub on: bool, /// the step's tip as planned (after the cap), as carried by the try
    pub plan: u64, pub tip: u64, /// the plan's tip was above "tip_cap"
    pub capped: bool, /// "tip_ab": 0 off, 1 the half with, 2 the half without
    pub ab: u8, /// why a planned tip is not on the try
    pub no: &'static str, /// the CU limit signed (0: today's) and the address steps in it
    pub cu: u32, pub steps: u8, /// the most floors the try may carry (0: as today); carried (-1: no guard with floors); dropped
    pub fmax: u8, pub nf: i8, pub drop: u8 }
impl T96 {
    pub fn put(&self, j: &mut serde_json::Value) {
        if !self.on { return; }
        if self.plan > 0 { j["tip"] = self.tip.into(); j["tip_plan"] = self.plan.into(); }
        if self.capped { j["tip_capped"] = true.into(); }
        if self.ab > 0 { j["tip_ab"] = (if self.ab == 1 { "with" } else { "without" }).into(); }
        if !self.no.is_empty() { j["tip_no"] = self.no.into(); }
        if self.cu > 0 { j["cu_limit"] = self.cu.into(); }
        if self.nf >= 0 { j["floors"] = self.nf.into(); j["floors_dropped"] = self.drop.into(); }
    }
}
/// THE CELL'S FIELDS ON ONE TRY (Snd94::sign): `i` its place in the slot. `steps`: the token account's address steps
pub fn of_step(c: &sp::Cell, k: &TipK, i: u32, dear: bool, slot: u64, steps: u32) -> T96 {
    let (s, _, tip) = c.step(i, dear).unwrap_or((0, None, 0));
    let mut t = T96 { on: true, nf: -1, plan: tip.min(k.cap).min(sp::MAX_TIP), capped: tip > k.cap.min(sp::MAX_TIP), fmax: c.floors.unwrap_or(0), ..Default::default() };
    if let Some(l) = c.cu_limit { t.steps = steps.min(100) as u8; t.cu = l + jt::CU_PER_STEP * t.steps as u32; }
    if k.ab && !c.tips.is_empty() {
        // every second try of the SAME step, so a ladder's steps are halved one by one
        if tip > 0 { let nth = (0..i).filter(|q| c.step(*q, dear).is_some_and(|x| x.0 == s)).count() as u64; t.ab = if (nth + slot) & 1 == 0 { 1 } else { 2 }; }
        if t.fmax == 0 { t.fmax = k.floors; }
    }
    t
}
/// the try's CU limit: the plan's, else today's
#[inline]
pub fn limit_of(t: Option<&Tp>, cu_limit: u32, fa: Option<psfeeab::AttFee>) -> (u32, Option<psfeeab::AttFee>) {
    match t.map(|t| t.t.x.cu).filter(|c| *c > 0) { Some(c) => (c, fa.map(|mut f| { f.cu_limit = c; f })), None => (cu_limit, fa) }
}
/// the tip the try should carry: (a Jito tip account, lamports). `stopped`: its lane takes no tips any more
#[inline]
pub fn want(t: Option<&mut Tp>, stopped: bool) -> Option<(Pk, u64)> {
    let t = &mut t?.t;
    if t.grp != G_PLAN || !t.x.on || t.x.plan == 0 || t.x.ab == 2 { return None; }
    if stopped { t.x.no = "lane_stopped"; return None; }
    Some((jt::account(t.n as u64 + t.w * 3), t.x.plan))
}
/// THE TRY'S BUILD: `mk(floor cap, tip)` = the guard's own builder (its body calls `put` last). None of the cell's fields: one call, exactly today's
#[inline]
pub fn build(t: Option<&mut Tp>, cap: usize, tip: Option<(Pk, u64)>, floors: u8, no: &std::cell::Cell<&'static str>, fits: impl Fn(&GTry) -> bool, mk: impl Fn(usize, Option<(Pk, u64)>) -> GTry) -> GTry {
    let Some(x) = t.map(|t| &mut t.t.x).filter(|x| x.on) else { return mk(cap, None) };
    let cap1 = if x.fmax > 0 { cap.min(x.fmax as usize) } else { cap };
    let mut g = mk(cap1, tip);
    let few = |g: &GTry| g.used && g.dropped > 0 && g.nf < floors as usize;
    if tip.is_some() {
        x.no = no.get();
        // the tip cost too many floors, or there was no floor to give for its 49 bytes: the same try without it
        if x.no.is_empty() { x.no = if few(&g) { "few_floors" } else if g.nf == 0 && !fits(&g) { "no_room" } else { "" }; if !x.no.is_empty() { g = mk(cap1, None); } }
        if x.no.is_empty() { x.tip = tip.map_or(0, |t| t.1); }
    }
    // the plan's own floor cap must not cost the check either
    if cap1 < cap && few(&g) && x.tip == 0 { g = mk(cap, None); }
    if g.used { x.nf = g.nf as i8; x.drop = g.dropped.min(255) as u8; }
    g
}
/// A TIPPED TRY'S INSTRUCTIONS ARE COMPOSED ONCE: the size loop asks for the same list again with fewer floors, and only the guard instruction differs
/// (measured: a second and third composing cost 90 us each, almost all of it address derivation). `on` false: `mk` alone, exactly as before
#[derive(Default)]
pub struct Memo(std::cell::RefCell<Option<(Vec<build::Ix>, pl::Roles)>>);
#[inline]
pub fn body(m: &Memo, on: bool, gix: build::Ix, mk: impl Fn(build::Ix) -> (Vec<build::Ix>, pl::Roles)) -> (Vec<build::Ix>, pl::Roles) {
    if !on { return mk(gix); }
    if let Some((v, r)) = m.0.borrow().as_ref() {
        if let Some(i) = r.guard.map(|g| g as usize).filter(|i| *i < v.len()) { let mut v = v.clone(); v[i] = gix; return (v, *r); }
    }
    let x = mk(gix);
    *m.0.borrow_mut() = Some((x.0.clone(), x.1));
    x
}
/// the body's last step: the tip behind everything else, if the list allows it (asked anew on every list)
#[inline]
pub fn put(ixs: &mut Vec<build::Ix>, user: Pk, tip: Option<(Pk, u64)>, no: &std::cell::Cell<&'static str>) {
    if let Some((to, l)) = tip { if let Err(e) = jt::add(ixs, user, to, l) { no.set(e); } }
}

// ---------------------------------------------------------------------------------------------------------------- the lanes
/// tries of one kind on one lane that were resolved: refused = an answer other than 2xx; silent = no answer; unseen = never seen on chain
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ln { pub n: u32, pub ok: u32, pub refused: u32, pub silent: u32, pub unseen: u32, pub bad: u32 }
impl Ln {
    pub fn add(&mut self, ack: Option<u64>, unseen: bool) {
        self.n += 1;
        let r = match ack { Some(200..=299) => { self.ok += 1; false } None | Some(0) => { self.silent += 1; false } _ => { self.refused += 1; true } };
        self.unseen += unseen as u32;
        self.bad += (r || unseen) as u32;
    }
    pub fn sum(&mut self, o: &Ln) { self.n += o.n; self.ok += o.ok; self.refused += o.refused; self.silent += o.silent; self.unseen += o.unseen; self.bad += o.bad; }
    pub fn json(&self) -> serde_json::Value { serde_json::json!({"n": self.n, "accepted": self.ok, "refused": self.refused, "no_answer": self.silent, "unseen": self.unseen}) }
}
/// (lane, leader type) -> [untipped, tipped]
pub type Lns = std::collections::BTreeMap<(String, u8), [Ln; 2]>;
/// the untipped tries a lane's tipped ones are held against: the same lane at the same leaders, else the same lane at all, else none
fn base(l: &Lns, lane: &str, lt: u8, min: u32) -> Ln {
    if let Some(x) = l.get(&(lane.to_string(), lt)).map(|x| x[0]).filter(|x| x.n >= min) { return x; }
    let mut s = Ln::default();
    for (k, v) in l { if k.0 == lane { s.sum(&v[0]); } }
    s
}
/// THE LANE STOP: (share bad tipped, share bad untipped, standard errors apart) if the limit is passed. Without untipped tries: against as many good ones
pub fn lost(l: &Lns, lane: &str, lt: u8, k: &TipK) -> Option<(f64, f64, f64)> {
    let t = l.get(&(lane.to_string(), lt))?[1];
    if t.n < k.lmin { return None; }
    let b = base(l, lane, lt, k.lmin);
    let (n0, b0) = if b.n == 0 { (t.n as f64, 0.0) } else { (b.n as f64, b.bad as f64) };
    let (n1, b1) = (t.n as f64, t.bad as f64);
    let (p1, p0, p) = (b1 / n1, b0 / n0, (b1 + b0) / (n1 + n0));
    let z = (p1 - p0) / (p * (1.0 - p) * (1.0 / n1 + 1.0 / n0)).sqrt().max(1e-9);
    (p1 - p0 >= k.lgap && z >= k.lz).then_some((p1, p0, z))
}

/// the main loop's side (inside Sp1)
#[derive(Default)]
pub struct Tip96 { /// a plan in force has "jito_tip" / any of the new fields
    pub has: bool, /// Jito tips paid by fills, their number; the highest one
    pub paid: u64, pub fills: u64, pub max: u64, /// the run's tries by lane; the ones the stop looks at (since "sp1" went live)
    pub all: Lns, pub now: Lns, pub stopped: Vec<String>, /// planned tips not carried, by reason; tries with a tip, floors carried by them, dropped
    pub no: std::collections::BTreeMap<&'static str, u64>, pub tried: u64, pub floors: std::collections::BTreeMap<i8, u64>, pub drop: u64 }
impl Tip96 {
    pub fn note(&mut self, x: &T96) {
        if !x.on { return; }
        if !x.no.is_empty() { *self.no.entry(x.no).or_default() += 1; }
        if x.tip > 0 { self.tried += 1; *self.floors.entry(x.nf).or_default() += 1; self.drop += x.drop as u64; }
    }
    pub fn json(&self, k: &TipK) -> serde_json::Value {
        serde_json::json!({"keys": k.json(), "paid": self.paid as f64 / 1e9, "fills": self.fills, "max": self.max, "tries": self.tried, "floors_dropped": self.drop, "floors": self.floors.iter().map(|(a, b)| (a.to_string(), (*b).into())).collect::<serde_json::Map<String, serde_json::Value>>(),
            "not_carried": self.no, "stopped": self.stopped,
            "lanes": self.all.iter().map(|(k, v)| serde_json::json!({"lane": k.0, "lt": sp::LT[k.1 as usize], "untipped": v[0].json(), "tipped": v[1].json()})).collect::<Vec<_>>()})
    }
    pub fn text(&self) -> String {
        let l: Vec<String> = self.all.iter().filter(|(_, v)| v[1].n > 0).map(|(k, v)| { let f = |x: &Ln| format!("{}/{}/{}/{}", x.n, x.ok, x.refused, x.unseen); format!("{}{} {} v {}", k.0, if self.stopped.contains(&k.0) { " STOPPED" } else { "" }, f(&v[1]), f(&v[0])) }).collect();
        format!("Jito tips: paid {:.6} SOL by {} fill(s), {} tries carried one ({} floors dropped){} | lanes, tipped v untipped (tries/accepted/refused/unseen): {}", self.paid as f64 / 1e9, self.fills, self.tried, self.drop,
            if self.no.is_empty() { String::new() } else { format!(", not carried {}", self.no.iter().map(|(a, b)| format!("{a} {b}")).collect::<Vec<_>>().join(", ")) }, if l.is_empty() { "none yet".into() } else { l.join(", ") })
    }
}
impl PsLive {
    /// a planned or control try's landing: its lane's count, then the stop
    pub(super) fn tip96_land(&mut self, t: &ps94_sp1::T94, v: &serde_json::Value) {
        let Some(lane) = v["path"].as_str().map(str::to_string) else { return };
        let (ack, unseen, i) = (v["ack"].as_u64(), v["res"] == "unseen", (t.x.tip > 0) as usize);
        let k = self.bh90.sp1.k.tip;
        let g = &mut self.bh90.sp1.tip;
        for m in [&mut g.all, &mut g.now] { m.entry((lane.clone(), t.lt)).or_default()[i].add(ack, unseen); }
        if i == 0 || g.stopped.contains(&lane) { return; }
        let Some((p1, p0, z)) = lost(&g.now, &lane, t.lt, &k) else { return };
        g.stopped.push(lane.clone());
        let n = g.now[&(lane.clone(), t.lt)];
        let bit = ps62g::bit(&ps62g::names_of(&ps62g::routes_of(&self.cfg.routes)), &lane);
        self.sh.f47.sp1.tip_off.fetch_or(bit, Ordering::Release);
        self.rec(serde_json::json!({"ev": "sp1_tip_lane", "lane": lane, "stopped": true, "lt": sp::LT[t.lt as usize], "tipped": n[1].json(), "untipped": n[0].json(), "share_tipped": p1, "share_untipped": p0, "z": z, "t": arbx::feeds::clock::now_ns()}));
        self.line(format!("  SEND PLAN: NO JITO TIP on {lane} any more: {:.0} % of {} tipped tries refused or never seen, {:.0} % of the untipped ({z:.1} standard errors); its tries go on without the tip", p1 * 100.0, n[1].n, p0 * 100.0));
        self.alert(arbx::alerts::Level::Warning, "dip_sp1_tip_lane", &lane, "⏸️", "Jito tip stopped on a lane", arbx::alerts::format::Body::new().kv("lane", lane.clone()).kv("tipped lost", format!("{:.0} %", p1 * 100.0)).kv("untipped lost", format!("{:.0} %", p0 * 100.0)));
    }
    /// a fill's Jito tip was paid: the run's total, and "sp1_fee_cap"
    pub(super) fn tip96_paid(&mut self, tip: u64) {
        if tip == 0 { return; }
        let g = &mut self.bh90.sp1;
        g.tip.paid += tip; g.tip.fills += 1; g.tip.max = g.tip.max.max(tip);
        g.extra += tip;
    }
    /// "sp1" reads something else than live: the stopped lanes are free again, counted from zero
    pub(super) fn tip96_reset(&mut self) {
        let g = &mut self.bh90.sp1.tip;
        if g.stopped.is_empty() && g.now.is_empty() { return; }
        g.stopped.clear(); g.now.clear();
        self.sh.f47.sp1.tip_off.store(0, Ordering::Release);
    }
}

#[cfg(test)]
#[path = "dip96_tip_tests.rs"]
mod dip96_tip_tests;
