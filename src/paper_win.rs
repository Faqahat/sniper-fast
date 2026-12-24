//! dip70 PAPER: the WINDOW ASSEMBLER. The arm's decisions as the engine recorded them (the pre-send records: presend_live_arm / _disarm,
//! presend_attempt (each try: signing position, limit, slot deadline, CU, tip, lane, send time), presend_attempt_land, the fill / close /
//! realized / ata_close of a live window) -> per window the paper's input (`paper::WinIn`) and, for a live window, its live outcome.
//! Used offline on a journal (`paper_check`, `paper_fit`: the study's x1_journal + plib.load_run + m1_events + d9_lanehealth + p1_run,
//! ported) and online by the engine (ps70_paper.rs feeds the same records as they are written, and the executed feed's trades).
//!
//! The rules (the prototype's, MEASURED where noted):
//!  * sessions by journal order (a record belongs to the last run_start before it); a window = (session, kind, w); kind absent = "t2";
//!  * the crossings C / C2 / C3 (the engine's own rule, pssend63::tx_behind): the first trade after a try's signing position whose post-trade
//!    price is at or below that try's limit within its slot deadline, earliest over the tries; C2 over the tries signed at or after C;
//!  * C's feed time: the engine's sight of the dump in a land record (its `d`), else the bracket of the tries around it;
//!  * dead lanes (LM-v2): a try on a lane whose last 100 resolved tries sent >= 2 s earlier were >= 80% unseen (>= 20 of them) cannot land
//!    and pays no fee;
//!  * the live net (dipmon's): realized + rent back - the fees of the failed landed tries.

use crate::paper::{self, CrossIn, LimIn, MintTape, TryIn, WinIn};
use std::collections::{HashMap, HashSet};

/// the records the assembler reads (x1_journal's EVS)
pub const EVS: [&str; 18] = ["run_start", "presend_live_arm", "presend_live_disarm", "presend_attempt", "presend_attempt_land", "presend_live_fill",
    "presend_live_exit", "presend_live_sell_land", "presend_live_close", "presend_live_realized", "presend_live_ata_close", "presend_live_unseen_fee",
    "pf1_window_end", "presend_live_fee_pause", "presend_live_fee_resume", "presend_live_stop", "presend_live_breaker", "run_end"];

/// a dead lane: the last DEAD_N resolved tries on it (sent >= DEAD_LAG_NS earlier) were >= DEAD_THR unseen, with >= DEAD_MIN of them
pub const DEAD_N: usize = 100;
pub const DEAD_THR: f64 = 0.8;
pub const DEAD_LAG_NS: f64 = 2e9;
pub const DEAD_MIN: usize = 20;

#[inline]
fn u(v: &serde_json::Value, k: &str) -> Option<u64> { v.get(k).and_then(|x| x.as_u64().or_else(|| x.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64))) }
#[inline]
fn i(v: &serde_json::Value, k: &str) -> Option<i64> { v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))) }
#[inline]
fn f(v: &serde_json::Value, k: &str) -> Option<f64> { v.get(k).and_then(|x| x.as_f64()) }
#[inline]
fn st(v: &serde_json::Value, k: &str) -> Option<String> { v.get(k).and_then(|x| x.as_str()).map(String::from) }
/// a JSON number that Python reads as falsy when 0 / missing ("x or y")
#[inline]
fn truthy_u(x: Option<u64>) -> Option<u64> { x.filter(|v| *v != 0) }

/// one try (presend_attempt)
#[derive(Clone, Debug)]
pub struct Att {
    pub t: Option<u64>, pub sig: String, pub slot: Option<u64>, pub lim: Option<f64>, pub p: Option<f64>, pub spend: Option<u64>, pub cu: Option<u64>,
    pub cu_price: Option<u64>, pub tip: Option<u64>, pub path: Option<String>, pub deadline: Option<u64>, pub pos: Option<(u64, i64)>, pub mint: Option<String>,
    /// the CYBER guard's holder floors the try carried (an 8-character prefix of the holder, the floor) and its leaver allowance
    pub floors: Vec<(String, u64)>, pub max_viol: usize,
}
impl Att {
    pub fn from(v: &serde_json::Value) -> Att {
        let pos = v.get("pos").and_then(|p| p.as_array()).filter(|a| a.len() >= 2).and_then(|a| Some((a[0].as_u64()?, a[1].as_i64()?)));
        Att { t: u(v, "t"), sig: st(v, "sig").unwrap_or_default(), slot: u(v, "slot"), lim: f(v, "lim"), p: f(v, "p"), spend: u(v, "spend"), cu: u(v, "cu"),
            cu_price: u(v, "cu_price"), tip: u(v, "tip"), path: st(v, "path"), deadline: u(v, "deadline"), pos, mint: st(v, "mint"),
            floors: v.get("guard").and_then(|g| g.get("floors")).and_then(|f| f.as_array()).map(|a| a.iter().filter_map(|x| Some((x.get(0)?.as_str()?.to_string(), x.get(1)?.as_u64()?))).collect()).unwrap_or_default(),
            max_viol: v.get("guard").and_then(|g| g.get("max_viol")).and_then(|x| x.as_u64()).unwrap_or(0) as usize }
    }
    /// the fee of a failed try: 5,000 + CU price x CU limit (the prototype's fee_of: CU 110,000 when absent)
    pub fn fee(&self) -> u64 { paper::BASE_FEE + ((self.cu_price.unwrap_or(0) as u128 * self.cu.filter(|c| *c != 0).unwrap_or(110_000) as u128) as f64 / 1e6).ceil() as u64 }
}
/// one try's landing (presend_attempt_land)
#[derive(Clone, Debug)]
pub struct Land { pub res: Option<String>, pub slot: Option<u64>, pub idx: Option<i64>, pub fee: Option<u64>, pub d_slot: Option<u64>, pub d_idx: Option<i64>, pub d_t: Option<u64> }
impl Land {
    pub fn from(v: &serde_json::Value) -> Land {
        let d = v.get("d").filter(|d| d.is_object());
        Land { res: st(v, "res"), slot: u(v, "slot"), idx: i(v, "idx"), fee: u(v, "fee"), d_slot: d.and_then(|d| u(d, "slot")), d_idx: d.and_then(|d| i(d, "idx")),
            d_t: d.and_then(|d| truthy_u(u(d, "first_rx")).or_else(|| u(d, "t"))) }
    }
}

/// a window of one arm (session, kind, w)
#[derive(Clone, Debug, Default)]
pub struct Win {
    pub sess: usize, pub kind: String, pub w: Option<u64>, pub mint: Option<String>,
    pub arm: Option<serde_json::Value>, pub dis: Option<serde_json::Value>,
    pub tries: Vec<Att>,
    /// landings by signature in their first-seen order (a later record of the same signature replaces the value: Python dict semantics)
    pub lands: Vec<(String, Land)>, pub land_ix: HashMap<String, usize>,
    pub fill: Option<serde_json::Value>, pub close: Option<serde_json::Value>, pub exit: Option<serde_json::Value>,
    pub real: Option<i64>, pub rent: i64,
}
impl Win {
    pub fn land(&self, sig: &str) -> Option<&Land> { self.land_ix.get(sig).map(|k| &self.lands[*k].1) }
    pub fn put_land(&mut self, sig: String, l: Land) {
        match self.land_ix.get(&sig) { Some(k) => self.lands[*k].1 = l, None => { self.land_ix.insert(sig.clone(), self.lands.len()); self.lands.push((sig, l)); } }
    }
    pub fn filled(&self) -> bool { self.fill.is_some() }
    /// dipmon's live net: realized + rent back - the fees of the failed landed tries -> (net, realized, rent, failed fees)
    pub fn live_net(&self) -> (i64, i64, i64, i64) {
        let fail: i64 = self.lands.iter().filter(|(_, l)| l.res.as_deref() != Some("ok")).map(|(_, l)| l.fee.unwrap_or(0) as i64).sum();
        let real = self.real.unwrap_or(0);
        (real + self.rent - fail, real, self.rent, fail)
    }
    /// the tries with a signing position (the prototype's e['tries'])
    pub fn tries_pos(&self) -> Vec<&Att> { self.tries.iter().filter(|a| a.pos.is_some()).collect() }
    pub fn tx_behind(&self) -> Option<u64> { self.fill.as_ref().and_then(|x| u(x, "tx_behind")) }
}

/// C's feed time: an integer from the engine's record, or the prototype's float bracket
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tc { Int(i64), Float(f64) }
impl Tc {
    /// a try's send age at C (ms)
    pub fn age_ms(&self, t: u64) -> f64 { match *self { Tc::Int(x) => (x - t as i64) as f64 / 1e6, Tc::Float(x) => (x - t as f64) / 1e6 } }
}

/// one crossing of a window (the engine's rule) + what the fit reads
#[derive(Clone, Debug)]
pub struct Cx {
    pub s: u64, pub i: i64, pub k: usize, pub lim: f64, pub p_pre: Option<f64>, pub p_post: f64, pub first_send_slot: Option<u64>, pub tc: Option<Tc>, pub tc_src: &'static str,
    pub inflight_dl: usize,
}

/// a run (one journal): its windows in creation order and its lane history
#[derive(Default)]
pub struct Run {
    pub wins: Vec<Win>, pub ix: HashMap<(usize, String, Option<u64>), usize>,
    pub starts: Vec<u64>,
    /// per lane: (send time, unseen) of every try with a landing record, sorted
    pub lanes: HashMap<String, Vec<(u64, bool)>>, lane_cum: HashMap<String, Vec<u32>>,
    pub n_recs: u64, pub run_starts: u64,
}

/// the kind of a record ("t2" when absent)
/// (dip93: a real window of the state arm SEER, kind "sr1", is BOTH's: before dip93 SEER never had one; the paper arm "sr1" is its would-window)
pub fn kind_of(v: &serde_json::Value) -> String { match v.get("kind").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).unwrap_or("t2") { "sr1" => "both", k => k }.to_string() }

impl Run {
    fn sess(&self, ln: u64) -> usize { if self.starts.is_empty() { return 0; } self.starts.partition_point(|&s| s <= ln).saturating_sub(1) }
    fn get(&mut self, v: &serde_json::Value, ln: u64, create: bool) -> Option<usize> {
        let key = (self.sess(ln), kind_of(v), u(v, "w"));
        if let Some(k) = self.ix.get(&key) { return Some(*k); }
        if !create { return None; }
        let k = self.wins.len();
        self.wins.push(Win { sess: key.0, kind: key.1.clone(), w: key.2, mint: st(v, "mint"), ..Default::default() });
        self.ix.insert(key, k);
        Some(k)
    }
    /// THE OFFLINE ASSEMBLY of a journal's records `(line number, record)` in journal order (load_run)
    pub fn from_records(recs: &[(u64, serde_json::Value)]) -> Run {
        let mut r = Run::default();
        fn by<'a>(recs: &'a [(u64, serde_json::Value)], ev: &'static str) -> impl Iterator<Item = &'a (u64, serde_json::Value)> + 'a {
            recs.iter().filter(move |(_, v)| v.get("ev").and_then(|e| e.as_str()) == Some(ev))
        }
        let by = |ev: &'static str| by(recs, ev);
        r.starts = by("run_start").map(|(ln, _)| *ln).collect();
        r.starts.sort();
        r.run_starts = r.starts.len() as u64;
        if r.starts.is_empty() { r.starts = vec![0]; }
        r.n_recs = recs.len() as u64;
        for (ln, a) in by("presend_live_arm") { if let Some(k) = r.get(a, *ln, true) { let w = &mut r.wins[k]; w.arm = Some(a.clone()); if w.mint.is_none() { w.mint = st(a, "mint"); } } }
        for (ln, a) in by("presend_live_disarm") { if let Some(k) = r.get(a, *ln, true) { let w = &mut r.wins[k]; w.dis = Some(a.clone()); if w.mint.is_none() { w.mint = st(a, "mint"); } } }
        for (ln, a) in by("presend_attempt") {
            if a.get("dry").and_then(|x| x.as_bool()).unwrap_or(false) { continue; }
            if let Some(k) = r.get(a, *ln, true) { let w = &mut r.wins[k]; w.tries.push(Att::from(a)); if w.mint.is_none() { w.mint = st(a, "mint"); } }
        }
        for (ln, a) in by("presend_attempt_land") {
            if let (Some(k), Some(sig)) = (r.get(a, *ln, false), st(a, "sig").filter(|s| !s.is_empty())) { r.wins[k].put_land(sig, Land::from(a)); }
        }
        // close / exit records carry no kind for most arms: the window by (session, w, mint)
        let mut bysw: HashMap<(usize, Option<u64>), Vec<usize>> = HashMap::new();
        for (k, w) in r.wins.iter().enumerate() { bysw.entry((w.sess, w.w)).or_default().push(k); }
        for ev in ["presend_live_fill", "presend_live_close", "presend_live_realized", "presend_live_exit"] {
            for (ln, a) in by(ev) {
                let mint = st(a, "mint");
                let mut hit = r.get(a, *ln, false).filter(|k| r.wins[*k].mint == mint);
                if hit.is_none() { hit = bysw.get(&(r.sess(*ln), u(a, "w"))).and_then(|v| v.iter().copied().find(|k| r.wins[*k].mint == mint)); }
                let Some(k) = hit else { continue };
                let w = &mut r.wins[k];
                match ev {
                    "presend_live_fill" => { if w.fill.is_none() { w.fill = Some(a.clone()); } }
                    "presend_live_close" => { if w.close.is_none() { w.close = Some(a.clone()); } }
                    "presend_live_exit" => { if w.exit.is_none() { w.exit = Some(a.clone()); } }
                    _ => { let p = i(a, "pnl").unwrap_or(0); w.real = Some(w.real.unwrap_or(0) + p); }
                }
            }
        }
        // rent back: the ata_close after the close of that mint (the latest close at or before it + 1 s without rent yet)
        let mut bym: HashMap<String, Vec<usize>> = HashMap::new();
        for (k, w) in r.wins.iter().enumerate() { if w.close.is_some() { if let Some(m) = &w.mint { bym.entry(m.clone()).or_default().push(k); } } }
        for (_, a) in by("presend_live_ata_close") {
            if a.get("ok").and_then(|x| x.as_bool()) == Some(false) { continue; }
            let Some(m) = st(a, "mint") else { continue };
            let at = u(a, "t").unwrap_or(0) as i128 + 1_000_000_000;
            let mut c: Vec<usize> = bym.get(&m).map(|v| v.iter().copied().filter(|k| { let w = &r.wins[*k]; (u(w.close.as_ref().unwrap(), "t").unwrap_or(0) as i128) <= at && w.rent == 0 }).collect()).unwrap_or_default();
            c.sort_by_key(|k| std::cmp::Reverse(u(r.wins[*k].close.as_ref().unwrap(), "t").unwrap_or(0)));
            if let Some(k) = c.first() { r.wins[*k].rent = i(a, "delta").unwrap_or(0); }
        }
        for w in r.wins.iter_mut() { w.tries.sort_by_key(|a| a.t.unwrap_or(0)); }
        r.lane_history();
        r
    }
    /// the lanes' (send time, unseen) of every try with a landing record (d9_lanehealth's history)
    pub fn lane_history(&mut self) {
        let mut h: HashMap<String, Vec<(u64, bool)>> = HashMap::new();
        for w in &self.wins {
            for a in &w.tries {
                let (Some(t), Some(p)) = (truthy_u(a.t), a.path.as_ref().filter(|p| !p.is_empty())) else { continue };
                if let Some(l) = w.land(&a.sig) { h.entry(p.clone()).or_default().push((t, l.res.as_deref() == Some("unseen"))); }
            }
        }
        self.lane_cum.clear();
        for (p, v) in h.iter_mut() {
            v.sort();
            let mut c = vec![0u32];
            for (_, un) in v.iter() { let l = *c.last().unwrap(); c.push(l + *un as u32); }
            self.lane_cum.insert(p.clone(), c);
        }
        self.lanes = h;
    }
    /// a try sent at `t` on lane `path` was on a dead lane (causal: only tries sent >= 2 s before it)
    pub fn dead(&self, path: &str, t: u64) -> bool { dead_on(self.lanes.get(path), self.lane_cum.get(path), t) }
    /// our wallets: the traders of the tape trades carrying our live fills' signatures (>= 2 of them, else any)
    pub fn ours(&self, tape: &crate::paper_tape::Tape) -> HashSet<String> {
        let sigs: HashSet<u64> = self.wins.iter().filter(|w| !w.tries.is_empty() && w.mint.is_some())
            .filter_map(|w| w.fill.as_ref().and_then(|x| st(x, "sig"))).map(|s| crate::paper_tape::sig8_of(&s)).filter(|x| *x != 0).collect();
        let c = tape.users_of_sigs(&sigs);
        let two: HashSet<String> = c.iter().filter(|(_, n)| **n >= 2).map(|(u, _)| u.clone()).collect();
        if two.is_empty() { c.into_keys().collect() } else { two }
    }
}

/// the dead-lane rule on a sorted history and its running unseen count
pub fn dead_on(hist: Option<&Vec<(u64, bool)>>, cum: Option<&Vec<u32>>, t: u64) -> bool {
    let (Some(h), Some(c)) = (hist, cum) else { return false };
    let thr = t as f64 - DEAD_LAG_NS;
    let k = h.partition_point(|x| (x.0 as f64) <= thr && (x.0 as i128) <= thr as i128);
    if k < DEAD_MIN { return false; }
    let lo = k.saturating_sub(DEAD_N);
    (c[k] - c[lo]) as f64 / (k - lo) as f64 >= DEAD_THR
}

/// THE CROSSINGS of a window (m1_events.crossing, up to 3): per try with a signing position and a limit, the first other trade after its
/// signing position within its slot deadline at or below its limit (the tape's post-trade price), earliest over the tries; then over the
/// tries signed at or after the previous crossing
pub fn crossings(w: &Win, d: &MintTape, max_n: usize) -> Vec<Cx> {
    let mut out: Vec<Cx> = Vec::new();
    let mut min_pos = -1i64;
    let n = d.len();
    for _ in 0..max_n {
        let mut best: Option<(i64, usize, f64)> = None;
        for a in &w.tries {
            let (Some((ps0, ps1)), Some(lim)) = (a.pos, a.lim.filter(|l| *l != 0.0)) else { continue };
            let p0 = paper::pos(ps0, ps1, 9);
            if p0 < min_pos { continue; }
            let mut k = d.ub(p0);
            let dl = truthy_u(a.deadline).unwrap_or(ps0 + 1);
            while k < n && d.s[k] <= dl {
                if !d.ours[k] && d.price(k) <= lim {
                    if best.is_none_or(|b| d.pos[k] < b.0) { best = Some((d.pos[k], k, lim)); }
                    break;
                }
                k += 1;
            }
        }
        let Some((pc, kc, lim)) = best else { break };
        let (cs, ci) = (d.s[kc], d.i[kc]);
        let k0 = d.k_before(pc);
        let p_pre = (k0 >= 0).then(|| d.price(k0 as usize));
        // C's feed time: a land record whose dump is C, else the bracket of the tries signed around it
        let mut tc: Option<Tc> = (d.t_rx[kc] != 0).then(|| Tc::Int(d.t_rx[kc] as i64));
        let mut src = if tc.is_some() { "feed_rx" } else { "feed" };
        if tc.is_none() { for (_, l) in &w.lands {
            if l.d_slot == Some(cs) && l.d_idx == Some(ci) { tc = l.d_t.map(|t| Tc::Int(t as i64)); break; }
        } }
        if tc.is_none() {
            let pre_t: Vec<u64> = w.tries.iter().filter(|a| a.pos.is_some_and(|p| paper::pos(p.0, p.1, 9) < pc)).filter_map(|a| truthy_u(a.t)).collect();
            let post_t: Vec<u64> = w.tries.iter().filter(|a| a.pos.is_some_and(|p| paper::pos(p.0, p.1, 9) > pc)).filter_map(|a| truthy_u(a.t)).collect();
            // Python's (a + b) / 2 of two ints: the exact sum, correctly rounded once
            if let (Some(a), Some(b)) = (pre_t.last(), post_t.first()) { tc = Some(Tc::Float((*a as i128 + *b as i128) as f64 / 2.0)); src = "bracket"; }
            else if let Some(a) = pre_t.last() { tc = Some(Tc::Float(*a as f64 + 9e6)); src = "after_last"; }
            else { src = "none"; }
        }
        // the tries in flight at C: signed before it with the deadline >= C's slot
        let inflight_dl = w.tries.iter().filter(|a| a.pos.is_some_and(|p| paper::pos(p.0, p.1, 9) < pc && truthy_u(a.deadline).unwrap_or(p.0 + 1) >= cs)).count();
        out.push(Cx { s: cs, i: ci, k: kc, lim, p_pre, p_post: d.price(kc), first_send_slot: w.tries.first().and_then(|a| a.slot), tc, tc_src: src, inflight_dl });
        min_pos = paper::pos(cs, ci, 0);
    }
    out
}

/// the arm-side settings of a window's paper beyond its records (the PaperArm's: landing / sell group, timer shift, value exit)
#[derive(Clone, Debug, Default)]
pub struct ArmSide { pub group: Option<String>, pub sell_group: Option<String>, pub sell_shift: i64, pub tpsl: Option<Option<(f64, f64)>> }

/// THE PAPER INPUT of a window (p1_run.window_input): its tries (with the model's dead-lane rule: a try on a dead lane cannot land and
/// pays no fee), its crossings with each try's limit / deadline / send age at C, the buy's fee + tip
pub fn win_input(w: &Win, cxs: &[Cx], dead_rule: bool, dead: &dyn Fn(&Att) -> bool, side: &ArmSide) -> WinIn {
    let all: Vec<(usize, &Att)> = w.tries.iter().enumerate().filter(|(_, a)| a.pos.is_some()).collect();
    let tries: Vec<(usize, &Att)> = if dead_rule { all.into_iter().filter(|(_, a)| !(truthy_u(a.t).is_some() && a.path.as_deref().is_some_and(|p| !p.is_empty()) && dead(a))).collect() } else { all };
    let mut win = WinIn { group: side.group.clone().unwrap_or_else(|| w.kind.clone()), sell_group: side.sell_group.clone(), spend: w.tries.first().and_then(|a| a.spend).unwrap_or(0),
        tries: tries.iter().map(|(_, a)| { let p = a.pos.unwrap(); TryIn { s: p.0, i: p.1, fee: a.fee() } }).collect(), sell_shift: side.sell_shift, tpsl: side.tpsl, ..Default::default() };
    for c in cxs {
        let pc = paper::pos(c.s, c.i, 0);
        let age = |a: &Att| match (c.tc, truthy_u(a.t)) { (Some(tc), Some(t)) => tc.age_ms(t), _ => paper::AGE_UNKNOWN };
        let li = |x: &(usize, &Att)| LimIn { lim: x.1.lim.unwrap_or(f64::NAN), dl: x.1.deadline, age: age(x.1), ix: x.0 };
        let pre: Vec<LimIn> = tries.iter().filter(|(_, a)| { let p = a.pos.unwrap(); paper::pos(p.0, p.1, 9) < pc }).rev().map(li).collect();
        let post: Vec<LimIn> = tries.iter().filter(|(_, a)| { let p = a.pos.unwrap(); paper::pos(p.0, p.1, 9) > pc }).map(li).collect();
        let inflight = tries.iter().filter(|(_, a)| match (c.tc, truthy_u(a.t)) { (Some(tc), Some(t)) => { let x = tc.age_ms(t); (0.0..=60.0).contains(&x) } _ => false }).count() as i64;
        win.cs.push(CrossIn { s: c.s, i: c.i, first_send_slot: c.first_send_slot, inflight, lims_pre: pre, lims_post: post });
    }
    if let Some(x) = win.cs.first() {
        let pc = paper::pos(x.s, x.i, 0);
        let infl: Vec<&(usize, &Att)> = tries.iter().filter(|(_, a)| { let p = a.pos.unwrap(); paper::pos(p.0, p.1, 9) < pc && truthy_u(a.deadline).unwrap_or(p.0 + 1) >= x.s }).collect();
        let infl: Vec<&(usize, &Att)> = if infl.is_empty() { tries.iter().collect() } else { infl };
        let v: Vec<f64> = infl.iter().map(|(_, a)| (a.fee() + a.tip.unwrap_or(0)) as f64).collect();
        win.buy_cost = if v.is_empty() { 110_500.0 } else { paper::np_mean(&v) };
    }
    win
}

// ------------------------------------------------------------------------------------------------ the owner's bar
/// one window's line for the bar
#[derive(Clone, Debug)]
pub struct BarWin { pub live_filled: bool, pub live_net: f64, pub f: f64, pub e_net: f64, pub cond_net: Option<f64>, pub var: f64, pub has_c: bool, pub sgn_impl: Option<f64> }

/// the bar of a set of windows (v1_verify.row): SOL figures
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Bar {
    pub n: usize, pub n_c: usize, pub live_fills: usize, pub paper_fills: f64, pub live: f64, pub paper: f64, pub diff: f64, pub tol: f64, pub total: bool,
    pub sigma: f64, pub z: f64, pub total2: bool, pub both: usize, pub same_sign: f64, pub sign_impl: f64, pub sign: Option<bool>, pub agree_c: f64, pub agree_impl: f64,
    pub agree: Option<bool>, pub rate_rel: f64, pub rate: Option<bool>, pub fill_sd: f64, pub sign2: Option<bool>, pub agree2: Option<bool>, pub rate2: Option<bool>,
    /// the owner's bar as asked (8 Dec): TOTAL within max(0.15, 20%) OR 2 sigma; same sign and fill agreement >= the ideal - 5 points; fills +-15%
    pub owner_total: bool, pub owner_ok: bool,
}
pub fn bar(p: &[BarWin]) -> Bar {
    let n = p.len();
    let mut b = Bar { n, ..Default::default() };
    if n == 0 { return b; }
    b.n_c = p.iter().filter(|x| x.has_c).count();
    b.live_fills = p.iter().filter(|x| x.live_filled).count();
    let fs: Vec<f64> = p.iter().map(|x| x.f).collect();
    b.paper_fills = paper::np_sum(&fs);
    b.live = paper::np_sum(&p.iter().map(|x| x.live_net / 1e9).collect::<Vec<_>>());
    b.paper = paper::np_sum(&p.iter().map(|x| x.e_net / 1e9).collect::<Vec<_>>());
    b.diff = b.paper - b.live;
    b.tol = 0.15f64.max(0.2 * b.live.abs());
    b.total = b.diff.abs() <= b.tol;
    b.sigma = p.iter().map(|x| x.var).sum::<f64>().sqrt() / 1e9;
    b.z = if b.sigma > 0.0 { b.diff / b.sigma } else { f64::NAN };
    b.total2 = b.diff.abs() <= b.tol.max(2.0 * b.sigma);
    let both: Vec<&BarWin> = p.iter().filter(|x| x.live_filled && x.f >= 0.5 && x.cond_net.is_some()).collect();
    b.both = both.len();
    b.same_sign = if both.is_empty() { f64::NAN } else { both.iter().filter(|x| paper::np_sign(x.live_net) == paper::np_sign(x.cond_net.unwrap())).count() as f64 / both.len() as f64 };
    b.sign = (!both.is_empty()).then_some(b.same_sign >= 0.85);
    let hc: Vec<&BarWin> = p.iter().filter(|x| x.has_c).collect();
    b.agree_c = if hc.is_empty() { f64::NAN } else { hc.iter().filter(|x| x.live_filled == (x.f >= 0.5)).count() as f64 / hc.len() as f64 };
    b.agree_impl = if hc.is_empty() { f64::NAN } else { paper::np_mean(&hc.iter().map(|x| x.f.max(1.0 - x.f)).collect::<Vec<_>>()) };
    let si: Vec<f64> = both.iter().filter_map(|x| x.sgn_impl).collect();
    b.sign_impl = if si.is_empty() { f64::NAN } else { paper::np_mean(&si) };
    b.agree = (!hc.is_empty()).then_some(b.agree_c >= 0.80);
    let (rl, rp) = (b.live_fills as f64 / n as f64, b.paper_fills / n as f64);
    b.rate_rel = if rl > 0.0 { rp / rl - 1.0 } else { f64::NAN };
    b.rate = (rl > 0.0).then_some(b.rate_rel.abs() <= 0.15);
    b.sign2 = (!both.is_empty()).then_some(b.same_sign >= b.sign_impl - 0.05);
    b.agree2 = (!hc.is_empty()).then_some(b.agree_c >= b.agree_impl - 0.05);
    b.fill_sd = paper::np_sum(&fs.iter().map(|f| f * (1.0 - f)).collect::<Vec<_>>()).sqrt();
    b.rate2 = (b.live_fills > 0).then_some((b.paper_fills - b.live_fills as f64).abs() <= (0.15 * b.live_fills as f64).max(2.0 * b.fill_sd));
    b.owner_total = b.total || b.diff.abs() <= 2.0 * b.sigma;
    b.owner_ok = b.owner_total && b.sign2 != Some(false) && b.agree2 != Some(false) && b.rate != Some(false);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dead_lane_rule_is_causal() {
        let h: Vec<(u64, bool)> = (0..40u64).map(|k| (k * 100_000_000, k >= 5)).collect();
        let mut c = vec![0u32];
        for x in &h { let l = *c.last().unwrap(); c.push(l + x.1 as u32); }
        // at 3.0 s: tries sent <= 1.0 s = 11 of them: fewer than 20 -> alive
        assert!(!dead_on(Some(&h), Some(&c), 3_000_000_000));
        // at 6.0 s: 41 tries sent <= 4.0 s (all 40), 35 unseen = 0.875 -> dead
        assert!(dead_on(Some(&h), Some(&c), 6_000_000_000));
        assert!(!dead_on(None, None, 6_000_000_000));
    }
    #[test]
    fn fee_of_a_try() {
        let a = Att::from(&serde_json::json!({"cu": 110000, "cu_price": 50000}));
        assert_eq!(a.fee(), 5000 + 5500);
        let b = Att::from(&serde_json::json!({"cu_price": 1}));
        assert_eq!(b.fee(), 5001);
    }
}

// ------------------------------------------------------------------------------------------------ the journal (offline)
/// the fields kept per record (x1_journal's trims; the rest of a record is not read by the assembler)
fn keep_keys(ev: &str) -> Option<&'static [&'static str]> {
    Some(match ev {
        "presend_attempt" => &["ev", "t", "kind", "w", "mint", "sig", "slot", "n", "lim", "p", "spend", "cu", "cu_price", "tip", "path", "deadline", "pos", "dry", "en_slot"],
        "presend_attempt_land" => &["ev", "t", "kind", "w", "mint", "sig", "res", "slot", "idx", "fee", "path", "d", "t_send"],
        "presend_live_fill" => &["ev", "t", "kind", "w", "mint", "sig", "slot", "idx", "tx_behind", "spend", "tokens", "sol_in", "lim", "p_sign"],
        "presend_live_close" => &["ev", "t", "kind", "w", "mint", "pid", "exit_why", "land", "sell_land", "rounds", "tokens", "sell_sigs", "sol_in_curve", "sol_out_curve", "curve_pnl", "fee", "tips"],
        "presend_live_realized" => &["ev", "t", "kind", "w", "mint", "pnl", "pid"],
        "presend_live_ata_close" => &["ev", "t", "mint", "delta", "ok"],
        "presend_live_exit" => &["ev", "t", "kind", "w", "mint", "why", "slot"],
        "presend_live_disarm" => &["ev", "t", "kind", "w", "mint", "why", "slot", "en_slot"],
        // (dip70a: + "trig": a T2 arm's mint / slot, MC1's "superseded" reader)
        // (dip71: + "lc": an LC arm's leaders and floor, the paper's leader-floor assert on its tries)
        "presend_live_arm" => &["ev", "t", "kind", "w", "mint", "en_slot", "k", "spend", "drop", "lim0", "dry", "arm_slot", "check_slot", "trig", "lc"],
        "run_start" => &["ev", "t"],
        _ => return None,
    })
}
/// trim a record to the assembler's fields (memory: a day's journal is ~1 GB)
pub fn trim(mut v: serde_json::Value) -> serde_json::Value {
    let ev = v.get("ev").and_then(|e| e.as_str()).unwrap_or("").to_string();
    if let (Some(keep), Some(o)) = (keep_keys(&ev), v.as_object_mut()) {
        o.retain(|k, _| keep.contains(&k.as_str()));
        if let Some(d) = o.get_mut("d").and_then(|d| d.as_object_mut()) { d.retain(|k, _| ["slot", "idx", "t", "first_rx"].contains(&k.as_str())); }
    }
    v
}
/// a journal's assembler records (line number from 1, trimmed record), in journal order
pub fn read_journal(path: &str, evs: &[&str]) -> Result<Vec<(u64, serde_json::Value)>, String> {
    use std::io::BufRead;
    let f = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut rd = std::io::BufReader::with_capacity(1 << 22, f);
    let pats: Vec<Vec<u8>> = evs.iter().map(|e| format!("\"ev\":\"{e}\"").into_bytes()).collect();
    let fnd = memchr::memmem::Finder::new(b"\"ev\":\"");
    let mut out = Vec::new();
    let mut buf: Vec<u8> = Vec::with_capacity(1 << 16);
    let mut ln = 0u64;
    loop {
        buf.clear();
        let n = rd.read_until(b'\n', &mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        ln += 1;
        let hit = fnd.find_iter(&buf).any(|o| pats.iter().any(|p| buf[o..].starts_with(p)));
        if !hit { continue; }
        let end = buf.iter().rposition(|c| !matches!(c, b'\n' | b'\r' | b' ')).map_or(0, |x| x + 1);
        let Ok(v) = crate::paper_model::json_parse(&buf[..end]) else { continue };
        let ev = v.get("ev").and_then(|e| e.as_str()).unwrap_or("");
        if !evs.contains(&ev) { continue; }
        out.push((ln, trim(v)));
    }
    Ok(out)
}
