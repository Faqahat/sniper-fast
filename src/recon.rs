// =====================================================================================================================
// dip92 RECON ("rec1"), THE PURE CORE (no clock, no I/O): send on ANY standard pump token while rivals with a good recent record are trying
// it. Research, frozen: sniper-program-1224/keepskip out/SPEC_FROZEN_C.md ("REC arm"); the 100-slot cap: src/score_c100.py (added after
// 21 Dec showed one spammer: 37,137 slots). The engine glue is src/bin/snipe_engine/ps92_rec1.rs, the live window ps90_x.rs (BOUNCER's
// machinery), the record sums src/rectap.rs, the parity replay `rec_replay recon`.
//   SLOT s IS ON for a token when REC(s-6..s-2) > min5 (0.016) and REC(s-2) > min2 (0.002).
//   Every input is complete once the feed enters slot s-1, so a slot is looked at twice: at the entry of slot s-1 (the window is ready
//   before slot s begins) and again at the entry of slot s (tries of slot s-2 that came in late).
//   At most `max_slots` (100) ON slots a token are used; a slot in which something else holds the token (T2, RA, another arm, our
//   position) is not used and not counted (the research leaves our own T2 / RA slots out).
//   A RUN = consecutive used ON slots [lo, hi]: the would-window of the records and of the common paper.
//   A STANDARD token: every trade keeps the curve's product (|vsol x vtok / K - 1| <= 1e-6): the research's rule, applied from the trades
//   seen so far (the research looked at the whole day).
// =====================================================================================================================
use crate::rectap::Rec;
use crate::tx::Pk;
use rustc_hash::FxHashMap;

pub const NAME: &str = "RECON";
pub const KIND: &str = "rec1";
pub const MIN5: f64 = 0.016;
pub const MIN2: f64 = 0.002;
pub const MAX_SLOTS: u32 = 100;
/// the standard curve's product (30 SOL x 1,073,000,000 tokens, raw)
pub const K: f64 = 30e9 * 1.073e15;
#[inline]
pub fn standard(vsol: u64, vtok: u64) -> bool { (vsol as f64 * vtok as f64 / K - 1.0).abs() <= 1e-6 }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params { pub min5: f64, pub min2: f64, pub max_slots: u32 }
impl Default for Params { fn default() -> Params { Params { min5: MIN5, min2: MIN2, max_slots: MAX_SLOTS } } }
/// is the slot these reads belong to ON
#[inline]
pub fn on(p: &Params, r: &Rec) -> bool { r.r5 > p.min5 && r.r2 > p.min2 }

/// consecutive used ON slots of a token
#[derive(Clone, Debug, PartialEq)]
pub struct Run { pub id: u64, pub lo: u64, pub hi: u64, /// the reads at its first slot, the largest REC5
    pub first: Rec, pub max5: f64, /// the token's used ON slots when it opened
    pub n0: u32 }
#[derive(Clone, Debug, Default)]
struct Tok { n: u32, /// the newest slot used
    last: u64, run: Option<Run>, /// no slot at or before this one (the cooldown after a fill)
    cool: u64, /// what kept the token's ON slots from being used last (said once per streak)
    denied: Option<&'static str> }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look { /// not ON
    Off, /// used already (the first look)
    Used, /// ON, but the token's slots are used up / inside the cooldown
    Full, Cool, /// ON and free: the caller's gate decides
    Cand }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cnt { pub looks: u64, pub on: u64, pub used: u64, pub runs: u64, pub full: u64, pub cool: u64 }

#[derive(Default)]
pub struct Core { pub p: Params, t: FxHashMap<Pk, Tok>, next: u64, pub n: Cnt }
impl Core {
    pub fn new(p: Params) -> Core { Core { p, ..Core::default() } }
    pub fn tokens(&self) -> usize { self.t.len() }
    pub fn open_runs(&self) -> usize { self.t.values().filter(|t| t.run.is_some()).count() }
    pub fn run(&self, m: &Pk) -> Option<&Run> { self.t.get(m).and_then(|t| t.run.as_ref()) }
    pub fn used(&self, m: &Pk) -> u32 { self.t.get(m).map_or(0, |t| t.n) }
    /// slot `s` of token `m` with the reads `r`
    pub fn look(&mut self, m: &Pk, s: u64, r: &Rec) -> Look {
        self.n.looks += 1;
        if !on(&self.p, r) { return Look::Off; }
        let Some(t) = self.t.get(m) else { self.n.on += 1; return Look::Cand };
        if s <= t.last { return Look::Used; }
        self.n.on += 1;
        if t.n >= self.p.max_slots { self.n.full += 1; return Look::Full; }
        if s <= t.cool { self.n.cool += 1; return Look::Cool; }
        Look::Cand
    }
    /// the slot is used: it joins the token's run or opens a new one. -> (a run that ended before it, true = a new run)
    pub fn take(&mut self, m: &Pk, s: u64, r: &Rec) -> (Option<Run>, bool) {
        let next = &mut self.next;
        let t = self.t.entry(*m).or_default();
        t.n += 1; t.last = s; t.denied = None;
        self.n.used += 1;
        if let Some(x) = t.run.as_mut().filter(|x| x.hi + 1 == s) { x.hi = s; x.max5 = x.max5.max(r.r5); return (None, false); }
        let old = t.run.take();
        *next += 1;
        self.n.runs += 1;
        t.run = Some(Run { id: *next, lo: s, hi: s, first: *r, max5: r.r5, n0: t.n - 1 });
        (old, true)
    }
    /// something kept an ON slot from being used: -> true the first time of a streak of the same reason
    pub fn deny(&mut self, m: &Pk, why: &'static str) -> bool { let t = self.t.entry(*m).or_default(); let new = t.denied != Some(why); t.denied = Some(why); new }
    /// a fill in slot `s`: the next `cooldown` slots are not used
    pub fn cooldown(&mut self, m: &Pk, s: u64, cooldown: u64) { let t = self.t.entry(*m).or_default(); t.cool = t.cool.max(s + cooldown); }
    /// the token's run ends now, at `hi` at the latest (superseded, filled, stopped)
    pub fn end(&mut self, m: &Pk, hi: u64) -> Option<Run> { let mut r = self.t.get_mut(m)?.run.take()?; r.hi = r.hi.min(hi).max(r.lo); Some(r) }
    /// the feed entered slot `c`: the runs whose last slot is behind it (slot c had both its looks: call it after them)
    pub fn sweep(&mut self, c: u64, out: &mut Vec<(Pk, Run)>) {
        for (m, t) in self.t.iter_mut() { if t.run.as_ref().is_some_and(|r| r.hi < c) { out.push((*m, t.run.take().unwrap())); } }
        out.sort_by_key(|x| x.1.id);
    }
    /// every run ends (the stop, the arm going off)
    pub fn end_all(&mut self, out: &mut Vec<(Pk, Run)>) { for (m, t) in self.t.iter_mut() { if let Some(r) = t.run.take() { out.push((*m, r)); } } out.sort_by_key(|x| x.1.id); }
    /// the tokens the detector left
    pub fn retire(&mut self, keep: impl Fn(&Pk) -> bool) -> usize { let n = self.t.len(); self.t.retain(|m, t| t.run.is_some() || keep(m)); n - self.t.len() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(r2: f64, r5: f64) -> Rec { Rec { r1: 0.0, r2, r5 } }
    const M: Pk = [7u8; 32];

    #[test]
    fn recon_the_frozen_rule() {
        let p = Params::default();
        assert_eq!((p.min5, p.min2, p.max_slots), (0.016, 0.002, 100));
        assert!(on(&p, &r(0.0021, 0.0161)) && !on(&p, &r(0.002, 0.0161)) && !on(&p, &r(0.0021, 0.016)), "both ABOVE");
        assert!(standard(30_000_000_000, 1_073_000_000_000_000) && standard(33_001_512_606, 975_409_836_065_574) && !standard(30_000_000_000, 1_000_000_000_000_000));
    }

    #[test]
    fn recon_runs_cap_cooldown() {
        let mut c = Core::new(Params { max_slots: 4, ..Params::default() });
        let y = r(0.01, 0.02);
        assert_eq!((c.look(&M, 100, &r(0.0, 0.02)), c.look(&M, 100, &y)), (Look::Off, Look::Cand));
        assert_eq!(c.take(&M, 100, &y), (None, true));
        assert_eq!(c.look(&M, 100, &y), Look::Used, "the second look at a used slot");
        assert_eq!((c.look(&M, 101, &y), c.take(&M, 101, &r(0.01, 0.03))), (Look::Cand, (None, false)));
        // a gap: the run ends when the feed is past it; the next slot opens a new one
        let mut out = Vec::new();
        c.sweep(101, &mut out);
        assert!(out.is_empty(), "slot 101 is still running");
        c.sweep(102, &mut out);
        assert_eq!((out.len(), out[0].1.lo, out[0].1.hi, out[0].1.max5, c.open_runs()), (1, 100, 101, 0.03, 0));
        assert_eq!(c.take(&M, 105, &y), (None, true));
        // a gap the sweep has not seen yet: the old run comes back at the take
        let (old, new) = c.take(&M, 107, &y);
        assert_eq!((old.map(|r| (r.lo, r.hi)), new, c.used(&M)), (Some((105, 105)), true, 4));
        assert_eq!(c.look(&M, 108, &y), Look::Full, "the token's slots are used up");
        // the cooldown after a fill; another token is free
        let m2 = [8u8; 32];
        assert_eq!(c.take(&m2, 200, &y), (None, true));
        c.cooldown(&m2, 201, 2);
        assert_eq!((c.look(&m2, 203, &y), c.look(&m2, 204, &y)), (Look::Cool, Look::Cand));
        assert_eq!(c.end(&m2, 199).map(|r| (r.lo, r.hi)), Some((200, 200)));
        assert_eq!((c.deny(&m2, "overlap_armed"), c.deny(&m2, "overlap_armed"), c.deny(&m2, "blocked_position")), (true, false, true));
        assert_eq!((c.retire(|_| false), c.tokens()), (1, 1), "a token with a run stays");
    }
}
