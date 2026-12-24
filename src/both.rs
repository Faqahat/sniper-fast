// =====================================================================================================================
// dip93 BOTH, THE PURE CORE (no clock, no I/O): send on a token in slots where the re-trained SEER model AND the rivals' record rule agree.
// Research, frozen: sniper-program-1224/arms/out/SPEC_ARMS_3.md (S2 = SPEC_ARMS_2.md; the record strength = src/m12/recstr.py). The engine
// glue is src/bin/snipe_engine/ps93_both.rs, SEER's core src/seer.rs, the record sums src/rectap.rs, the live window ps90_x.rs.
//   SEER'S HALF. At the end of every TRADED slot s of a token its state is ON (score >= sr1_thr) or not (a lower score, no candidate, a
//     broken chain: all OFF). A decision rules the landing slots s+2 .. s+1+land (land 3: s+2 .. s+4) until the token's next traded slot s2
//     decides again (from s2+2 on): landing slot L is ruled by the token's newest decision at or before L-2.
//   THE RECORD HALF. REC5 = REC(L-6..L-2), REC2 = REC(L-2) (rectap.rs: every listed wallet once per slot). The slot is RECORD-ON when
//     REC5 + w2 x REC2 >= rec_min AND REC2 > 0 AND the token traded within `idle` slots AND its curve is below `vmax`; only the token's first
//     `max_slots` record-on slots count (the frozen rule's "first 120 slots of a token": a count of record-on slots in slot order, whatever
//     SEER says and whoever holds the token; NOT the token's age). `rec` None (no list, a stale list, a silent feed): never record-on.
//   THE CLASS of a slot: BOTH | SEER only | record only. `need` says which arm a window: both (the frozen arm) | seer | rec.
//   A slot is looked at twice, as RECON's: once its inputs are complete (the feed entered slot L-1) and again at L (late tries of L-2).
//   A RUN = consecutive used slots [lo, hi]: the would-window of the records and of the common paper.
// =====================================================================================================================
use crate::rectap::Rec;
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

pub const NAME: &str = "BOTH";
pub const W2: f64 = 2.0;
pub const REC_MIN: f64 = 0.026;
pub const MAX_SLOTS: u32 = 120;
pub const LAND: u64 = 3;
pub const IDLE: u64 = 150;
pub const VMAX: u64 = 114_500_000_000;
/// used slots a run's record lists (the rest is counted)
pub const RUN_LIST: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need { Both, Seer, Rec }
impl Need {
    pub fn parse(s: &str) -> Option<Need> { match s { "both" => Some(Need::Both), "seer" => Some(Need::Seer), "rec" => Some(Need::Rec), _ => None } }
    pub fn s(self) -> &'static str { match self { Need::Both => "both", Need::Seer => "seer", Need::Rec => "rec" } }
}
/// which half said yes to a slot
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cls { Both = 0, Seer = 1, Rec = 2 }
pub const CLS: [&str; 3] = ["both", "seer", "rec"];
impl Cls {
    pub fn s(self) -> &'static str { CLS[self as usize] }
    pub fn from_u(x: u64) -> Option<Cls> { match x { 0 => Some(Cls::Both), 1 => Some(Cls::Seer), 2 => Some(Cls::Rec), _ => None } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params { pub need: Need, pub w2: f64, pub rec_min: f64, pub max_slots: u32, pub land: u64, pub idle: u64, pub vmax: u64 }
impl Default for Params { fn default() -> Params { Params { need: Need::Both, w2: W2, rec_min: REC_MIN, max_slots: MAX_SLOTS, land: LAND, idle: IDLE, vmax: VMAX } } }
impl Params {
    #[inline]
    pub fn strength(&self, r: &Rec) -> f64 { r.r5 + self.w2 * r.r2 }
    /// the record rule on the reads alone (not the count, not the token's trading)
    #[inline]
    pub fn rec_on(&self, r: &Rec) -> bool { r.r2 > 0.0 && self.strength(r) >= self.rec_min }
}

/// one landing slot's numbers: what a window, a try, a fill and a result say of it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct No { pub slot: u64, /// SEER's newest decision that still rules the slot: its slot (0: none) and score (NaN: none / not a candidate)
    pub st: u64, pub score: f64, /// the record reads (NaN: the record half was closed) and the strength
    pub r2: f64, pub r5: f64, pub str_: f64, pub cls: Cls, /// our slot clock when the slot was decided (the caller's: `slot` - `dec` = 1: a slot ahead, 0: in the slot itself)
    pub dec: u64 }

/// consecutive used slots of a token
#[derive(Clone, Debug, PartialEq)]
pub struct Run { pub id: u64, pub lo: u64, pub hi: u64, /// its used slots' numbers (the first RUN_LIST) and how many in all
    pub slots: Vec<No>, pub n: u32, /// the token's used slots when it opened
    pub n0: u32 }

#[derive(Clone, Copy, Debug, Default)]
struct D { slot: u64, score: f64, on: bool }
/// decisions kept per token: the newest at or before L-2 is among the last three traded slots (L-1 and L may have traded since)
const KEEP_D: usize = 5;
#[derive(Clone, Debug, Default)]
struct Tok { d: [D; KEEP_D], /// record-on slots so far, the newest one counted
    n: u32, rl: u64, /// used slots, the newest one
    used: u32, last: u64, run: Option<Run>, /// no slot at or before this one (the cooldown after a fill)
    cool: u64, denied: Option<&'static str>, /// the class counted for the newest slots looked at: (slot, class + 1; 0 none)
    seen: [(u64, u8); 4] }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look { /// this slot is not for the arm
    Off, /// used already (the first look)
    Used, /// SEER is on and the record rule cannot say (no list / stale list / silent feed): no window (fail closed)
    Closed, /// both agree but for the token's count of record-on slots / the cooldown after a fill
    Full, Cool, /// for the arm: the caller's gate decides
    Cand }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt { pub decs: u64, pub decs_on: u64, pub looks: u64, /// landing slots by class; SEER's while the record half was closed
    pub slots: [u64; 3], pub closed: u64, pub used: u64, pub runs: u64, pub full: u64, pub cool: u64 }

#[derive(Default)]
pub struct Core { pub p: Params, t: FxHashMap<Pk, Tok>, /// the tokens with an ON decision, by slot (the newest slots only)
    on: VecDeque<(u64, Vec<Pk>)>, next: u64, pub n: Cnt }
impl Core {
    pub fn new(p: Params) -> Core { Core { p, ..Core::default() } }
    pub fn tokens(&self) -> usize { self.t.len() }
    pub fn open_runs(&self) -> usize { self.t.values().filter(|t| t.run.is_some()).count() }
    pub fn run(&self, m: &Pk) -> Option<&Run> { self.t.get(m).and_then(|t| t.run.as_ref()) }
    pub fn used(&self, m: &Pk) -> u32 { self.t.get(m).map_or(0, |t| t.used) }
    /// the token's record-on slots so far
    pub fn rec_slots(&self, m: &Pk) -> u32 { self.t.get(m).map_or(0, |t| t.n) }
    /// dip98: the same, counted up to slot `l` (the next slot's look may have counted one more)
    pub fn rec_slots_at(&self, m: &Pk, l: u64) -> u32 { self.t.get(m).map_or(0, |t| t.n.saturating_sub((t.rl > l) as u32)) }

    /// SEER decided on traded slot `s` of `m` (NaN: no score = OFF). The same slot again (a tx that came late): the newer word counts
    pub fn decide(&mut self, m: &Pk, s: u64, score: f64, on: bool) {
        self.n.decs += 1;
        if on { self.n.decs_on += 1; }
        // (a token nobody ever said yes to needs no state)
        if !on && !self.t.contains_key(m) { return; }
        let t = self.t.entry(*m).or_default();
        let i = match t.d.iter().position(|d| d.slot == s) { Some(i) => i, None => (0..KEEP_D).min_by_key(|i| t.d[*i].slot).unwrap() };
        if t.d[i].slot > s { return; }
        t.d[i] = D { slot: s, score, on };
        if !on { return; }
        match self.on.iter_mut().rev().find(|x| x.0 == s) { Some(x) => { if !x.1.contains(m) { x.1.push(*m); } } None => self.on.push_back((s, vec![*m])) }
        while self.on.len() > 64 { self.on.pop_front(); }
    }
    /// the tokens with an ON decision that may still rule landing slot `l`
    pub fn cands(&mut self, l: u64, out: &mut Vec<Pk>) {
        let lo = l.saturating_sub(1 + self.p.land);
        while self.on.front().is_some_and(|x| x.0 + 1 < lo) { self.on.pop_front(); }
        for (s, v) in &self.on { if *s >= lo && *s + 2 <= l { out.extend_from_slice(v); } }
    }
    /// SEER's word on landing slot `l`: its newest decision at or before l-2, while it still reaches l: (slot, score, ON)
    pub fn ruling(&self, m: &Pk, l: u64) -> Option<(u64, f64, bool)> {
        let d = self.t.get(m)?.d.iter().filter(|d| d.slot != 0 && d.slot + 2 <= l).max_by_key(|d| d.slot)?;
        (l - d.slot <= 1 + self.p.land).then_some((d.slot, d.score, d.on))
    }
    /// landing slot `l` of `m`: `rec` = the record reads (None: closed), `alive` = it traded within `idle` slots and is below `vmax`
    pub fn look(&mut self, m: &Pk, l: u64, rec: Option<&Rec>, alive: bool) -> (Look, No) {
        self.n.looks += 1;
        let (st, score, s_on) = self.ruling(m, l).unwrap_or((0, f64::NAN, false));
        let p = self.p;
        let r_on = alive && rec.is_some_and(|r| p.rec_on(r));
        let mut no = No { slot: l, st, score, r2: rec.map_or(f64::NAN, |r| r.r2), r5: rec.map_or(f64::NAN, |r| r.r5), str_: rec.map_or(f64::NAN, |r| p.strength(r)), cls: Cls::Seer, dec: 0 };
        if !s_on && !r_on { return (Look::Off, no); }
        let t = self.t.entry(*m).or_default();
        // the token's count of record-on slots: every one counts once, in slot order
        if r_on && l > t.rl { t.n += 1; t.rl = l; }
        let r_in = r_on && t.n <= p.max_slots;
        no.cls = if s_on && r_in { Cls::Both } else if s_on { Cls::Seer } else { Cls::Rec };
        // the per-class totals: a slot counts once, in the class its last look gave it
        let c = no.cls as usize;
        let sn = &mut t.seen[(l % 4) as usize];
        if sn.0 != l { *sn = (l, c as u8); self.n.slots[c] += 1; if s_on && rec.is_none() { self.n.closed += 1; } }
        else if sn.1 != c as u8 { self.n.slots[sn.1 as usize] -= 1; self.n.slots[c] += 1; sn.1 = c as u8; }
        let want = match p.need { Need::Both => s_on && r_in, Need::Seer => s_on, Need::Rec => r_in };
        if !want {
            if p.need == Need::Both && s_on && rec.is_none() { return (Look::Closed, no); }
            if p.need != Need::Seer && r_on && !r_in && (s_on || p.need == Need::Rec) { self.n.full += 1; return (Look::Full, no); }
            return (Look::Off, no);
        }
        if l <= t.last { return (Look::Used, no); }
        if l <= t.cool { self.n.cool += 1; return (Look::Cool, no); }
        (Look::Cand, no)
    }
    /// the slot is used: it joins the token's run or opens a new one. -> (a run that ended before it, true = a new run)
    pub fn take(&mut self, m: &Pk, no: No) -> (Option<Run>, bool) {
        let next = &mut self.next;
        let t = self.t.entry(*m).or_default();
        t.used += 1; t.last = no.slot; t.denied = None;
        self.n.used += 1;
        if let Some(x) = t.run.as_mut().filter(|x| x.hi + 1 == no.slot) { x.hi = no.slot; x.n += 1; if x.slots.len() < RUN_LIST { x.slots.push(no); } return (None, false); }
        let old = t.run.take();
        *next += 1;
        self.n.runs += 1;
        t.run = Some(Run { id: *next, lo: no.slot, hi: no.slot, slots: vec![no], n: 1, n0: t.used - 1 });
        (old, true)
    }
    /// something kept a slot from being used: -> true the first time of a streak of the same reason
    pub fn deny(&mut self, m: &Pk, why: &'static str) -> bool { let t = self.t.entry(*m).or_default(); let new = t.denied != Some(why); t.denied = Some(why); new }
    /// a fill in slot `s`: the next `cooldown` slots are not used
    pub fn cooldown(&mut self, m: &Pk, s: u64, cooldown: u64) { let t = self.t.entry(*m).or_default(); t.cool = t.cool.max(s + cooldown); }
    fn cut(mut r: Run, hi: u64) -> Run { let hi = hi.min(r.hi).max(r.lo); if hi < r.hi { r.n = r.n.saturating_sub((r.hi - hi) as u32).max(1); r.slots.retain(|x| x.slot <= hi); r.hi = hi; } r }
    /// the token's run ends now, at `hi` at the latest (superseded, filled, stopped)
    pub fn end(&mut self, m: &Pk, hi: u64) -> Option<Run> { Some(Self::cut(self.t.get_mut(m)?.run.take()?, hi)) }
    /// the clock entered slot `c`: the runs whose last slot is behind it (slot c had its look: call it after them)
    pub fn sweep(&mut self, c: u64, out: &mut Vec<(Pk, Run)>) {
        for (m, t) in self.t.iter_mut() { if t.run.as_ref().is_some_and(|r| r.hi < c) { out.push((*m, t.run.take().unwrap())); } }
        out.sort_by_key(|x| x.1.id);
    }
    /// every run ends at `hi` at the latest (the stop, the arm going off)
    pub fn end_all(&mut self, hi: u64, out: &mut Vec<(Pk, Run)>) { for (m, t) in self.t.iter_mut() { if let Some(r) = t.run.take() { out.push((*m, Self::cut(r, hi))); } } out.sort_by_key(|x| x.1.id); }
    /// the tokens the detector left
    pub fn retire(&mut self, keep: impl Fn(&Pk) -> bool) -> usize { let n = self.t.len(); self.t.retain(|m, t| t.run.is_some() || keep(m)); n - self.t.len() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(r2: f64, r5: f64) -> Rec { Rec { r1: 0.0, r2, r5 } }
    const M: Pk = [7u8; 32];
    const N: Pk = [8u8; 32];
    const YES: f64 = 0.001;

    #[test]
    fn both_defaults_and_the_record_rule() {
        let p = Params::default();
        assert_eq!((p.need, p.w2, p.rec_min, p.max_slots, p.land, p.idle, p.vmax), (Need::Both, 2.0, 0.026, 120, 3, 150, 114_500_000_000));
        // REC5 holds REC2 too: 0.01 + 2 x 0.008 = 0.026 (at the cut: ON)
        assert!(p.rec_on(&r(0.008, 0.0100000001)) && !p.rec_on(&r(0.008, 0.0099)));
        assert!(!p.rec_on(&r(0.0, 0.5)), "REC2 > 0: a rival tried in slot L-2");
        for (s, n) in [("both", Need::Both), ("seer", Need::Seer), ("rec", Need::Rec)] { assert_eq!((Need::parse(s), n.s()), (Some(n), s)); }
        assert_eq!(Need::parse("BOTH"), None);
        for i in 0..3 { assert_eq!(Cls::from_u(i).unwrap() as u64, i); }
        assert_eq!(Cls::from_u(3), None);
    }

    /// the landing slots of one traded slot: s+2 .. s+4, cut by the next traded slot's decision (from its own +2 on), whatever it says
    #[test]
    fn both_landing_slots_are_the_specs() {
        let mut c = Core::new(Params::default());
        c.decide(&M, 100, YES, true);
        let on = |c: &Core, l: u64| c.ruling(&M, l).is_some_and(|x| x.2);
        assert_eq!((100..108).filter(|l| on(&c, *l)).collect::<Vec<_>>(), vec![102, 103, 104]);
        // the token trades again in slot 101 and is OFF: only slot 102 stays
        c.decide(&M, 101, 0.0, false);
        assert_eq!((100..108).filter(|l| on(&c, *l)).collect::<Vec<_>>(), vec![102]);
        // ... and ON again in slot 103: 105..107
        c.decide(&M, 103, YES, true);
        assert_eq!((100..110).filter(|l| on(&c, *l)).collect::<Vec<_>>(), vec![102, 105, 106, 107]);
        // a slot decided twice (a late tx): the newer word
        c.decide(&M, 103, f64::NAN, false);
        assert_eq!((103..110).filter(|l| on(&c, *l)).count(), 0);
        // the tokens to look at for a landing slot: those with an ON decision that can reach it
        let mut v = Vec::new();
        c.decide(&N, 104, YES, true);
        c.cands(105, &mut v);
        assert_eq!(v, vec![M], "slot 103's token (its newer word is `ruling`'s to say); slot 104 rules 106 on");
        v.clear(); c.cands(108, &mut v); assert_eq!(v, vec![N]);
        v.clear(); c.cands(109, &mut v); assert!(v.is_empty());
        // six traded slots in a row: the ring keeps what the two looks need
        for s in 200..212 { c.decide(&M, s, YES, s % 2 == 0); if s > 200 { assert_eq!(c.ruling(&M, s + 1).map(|x| (x.0, x.2)), Some((s - 1, (s - 1) % 2 == 0)), "slot {s}"); } }
        // a longer reach is a key
        let mut c = Core::new(Params { land: 5, ..Params::default() });
        c.decide(&M, 100, YES, true);
        assert_eq!((100..110).filter(|l| c.ruling(&M, *l).is_some()).collect::<Vec<_>>(), vec![102, 103, 104, 105, 106]);
    }

    #[test]
    fn both_classes_need_and_fail_closed() {
        let y = r(0.01, 0.02);
        for (need, w) in [(Need::Both, [Look::Cand, Look::Off, Look::Off, Look::Closed]), (Need::Seer, [Look::Cand, Look::Cand, Look::Off, Look::Cand]), (Need::Rec, [Look::Cand, Look::Off, Look::Cand, Look::Off])] {
            let mut c = Core::new(Params { need, ..Params::default() });
            for m in [M, N, [9u8; 32]] { c.decide(&m, 98, YES, true); }
            // both; SEER only (a weak record); record only (another token); SEER with the record half closed
            let a = c.look(&M, 100, Some(&y), true);
            let b = c.look(&N, 100, Some(&r(0.001, 0.002)), true);
            let d = c.look(&[1u8; 32], 100, Some(&y), true);
            let e = c.look(&[9u8; 32], 100, None, true);
            assert_eq!([a.0, b.0, d.0, e.0], w, "{need:?}");
            assert_eq!([a.1.cls, b.1.cls, d.1.cls, e.1.cls], [Cls::Both, Cls::Seer, Cls::Rec, Cls::Seer]);
            assert_eq!((a.1.st, a.1.score, a.1.r2, a.1.r5, a.1.str_), (98, YES, 0.01, 0.02, 0.04));
            assert!(e.1.r2.is_nan() && d.1.score.is_nan() && d.1.st == 0);
            assert_eq!((c.n.slots, c.n.closed), ([1, 2, 1], 1));
        }
        // a dead token (no trade for 150 slots / near completion) is not record-on: SEER alone
        let mut c = Core::new(Params::default());
        c.decide(&M, 98, YES, true);
        assert_eq!((c.look(&M, 100, Some(&y), false).0, c.rec_slots(&M)), (Look::Off, 0));
        // the second look: a rival's try of slot L-2 came in late: the slot moves to BOTH and is counted there only
        assert_eq!((c.look(&M, 100, Some(&y), true).0, c.n.slots, c.rec_slots(&M)), (Look::Cand, [1, 0, 0], 1));
        assert_eq!((c.look(&M, 100, Some(&y), true).0, c.rec_slots(&M)), (Look::Cand, 1), "a slot counts once");
    }

    /// the frozen rule's "first 120 slots": record-on slots of the token, in slot order, whatever SEER says of them
    #[test]
    fn both_the_tokens_first_record_on_slots() {
        let mut c = Core::new(Params { max_slots: 3, ..Params::default() });
        let y = r(0.01, 0.02);
        // three record-only slots use the count up
        for l in 100..103 { let (k, no) = c.look(&M, l, Some(&y), true); assert_eq!((k, no.slot, no.st, no.cls, no.str_), (Look::Off, l, 0, Cls::Rec, 0.04)); }
        c.decide(&M, 101, YES, true);
        let (k, no) = c.look(&M, 103, Some(&y), true);
        assert_eq!((k, no.cls, c.rec_slots(&M)), (Look::Full, Cls::Seer, 4), "the fourth record-on slot");
        // need "seer" does not ask for the count; need "rec" does
        c.p.need = Need::Seer; assert_eq!(c.look(&M, 104, Some(&y), true).0, Look::Cand);
        c.p.need = Need::Rec; assert_eq!(c.look(&M, 105, Some(&y), true).0, Look::Full);
    }

    #[test]
    fn both_runs_cooldown_ends() {
        let mut c = Core::new(Params::default());
        let y = r(0.01, 0.02);
        c.decide(&M, 98, YES, true);
        let no = |l: u64| No { slot: l, st: 98, score: YES, r2: 0.01, r5: 0.02, str_: 0.04, cls: Cls::Both, dec: 0 };
        assert_eq!(c.look(&M, 100, Some(&y), true), (Look::Cand, no(100)));
        assert_eq!(c.take(&M, no(100)), (None, true));
        assert_eq!(c.look(&M, 100, Some(&y), true).0, Look::Used);
        assert_eq!((c.look(&M, 101, Some(&y), true).0, c.take(&M, no(101))), (Look::Cand, (None, false)));
        let mut out = Vec::new();
        c.sweep(101, &mut out); assert!(out.is_empty(), "slot 101 is still running");
        c.sweep(102, &mut out);
        assert_eq!((out.len(), out[0].1.lo, out[0].1.hi, out[0].1.slots.iter().map(|x| x.slot).collect::<Vec<_>>(), c.open_runs()), (1, 100, 101, vec![100, 101], 0));
        // a gap the sweep has not seen: the old run comes back at the take
        c.take(&M, no(105));
        let (old, new) = c.take(&M, no(107));
        assert_eq!((old.map(|r| (r.lo, r.hi, r.n0)), new, c.used(&M)), (Some((105, 105, 2)), true, 4));
        // the cooldown after a fill in slot 107
        c.decide(&M, 106, YES, true);
        c.cooldown(&M, 107, 2);
        assert_eq!((c.look(&M, 109, Some(&y), true).0, c.look(&M, 110, Some(&y), true).0), (Look::Cool, Look::Cand));
        // an end cuts the slots that never ran
        c.take(&M, no(108));
        let e = c.end(&M, 107).unwrap();
        assert_eq!((e.lo, e.hi, e.n, e.slots.len()), (107, 107, 1, 1));
        assert_eq!((c.deny(&M, "overlap_armed"), c.deny(&M, "overlap_armed"), c.deny(&M, "max_windows")), (true, false, true));
        assert_eq!((c.retire(|_| false), c.tokens()), (1, 0));
    }
}
