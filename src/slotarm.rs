// =====================================================================================================================
// dip90: THE SLOT-END WINDOW of the state arms (pure). Shared by BOUNCER (src/bouncer.rs) and SEER: ARMHUNT's COMMON rules
// (~/sniper-studies/sniper-armhunt-1222/out/ARM_SPECS.txt, section COMMON; src/winrep.py).
//   DECISION   the end of every slot in which the token traded: the arm's rule on the state after the slot's last tx = ON / OFF.
//   WINDOW     opens at the first ON state; stays while the traded-slot states are ON (each ON state moves its last slot to
//              that slot + cap); ENDS at the earliest of
//                "off"        a traded slot whose state is OFF
//                "lapsed"     cap slots without a trade (the clock passed its last ON state's slot + cap)
//                "filled"     a fill (the caller; a new window may open at the next ON state after `cooldown` slots)
//                "superseded" a T2 / RA window arming on the token (the caller)
//                "stopped"    the stop / the mode leaving (the caller)
//                "token_gone" the token left the detector (the caller)
//   LIMIT      a PRICE drop: a buy fills only at <= the latest price x (1 - limit); a dump tx whose price drop is >= limit meets it.
//   A change of a value applies to windows opened after it: a window keeps the cap / limit it was opened with.
// =====================================================================================================================

pub const END_OFF: &str = "off";
pub const END_LAPSED: &str = "lapsed";
pub const END_FILLED: &str = "filled";
pub const END_SUPERSEDED: &str = "superseded";
pub const END_STOPPED: &str = "stopped";
pub const END_GONE: &str = "token_gone";

/// one window of a token (`x`: the arm's own part)
#[derive(Clone, Debug, PartialEq)]
pub struct Win<X> {
    pub id: u64,
    /// the slot (and the block index of its last tx) of the first ON state = the decision
    pub open_slot: u64, pub open_idx: u32,
    /// the clock when it opened (the first slot it is armed in)
    pub armed_slot: u64,
    /// the newest ON state's slot and the one before it
    pub last_on: u64, pub prev_on: Option<u64>,
    pub states: u32,
    pub cap: u64, pub limit: f64,
    /// dumps >= limit seen inside it
    pub papers: u32,
    pub x: X,
}
impl<X> Win<X> {
    /// the last slot the window is armed in
    #[inline]
    pub fn en_slot(&self) -> u64 { self.last_on + self.cap }
    /// for a dump at slot `d`: (the newest ON state's slot, the newest ON state at or before d - 2, was it caught by the research's
    /// lag-2 rule: that state exists and is at most cap + 1 slots old)
    pub fn caught(&self, d: u64) -> (u64, Option<u64>, bool) {
        let st2 = if self.last_on + 2 <= d { Some(self.last_on) } else { self.prev_on.filter(|p| p + 2 <= d) };
        (self.last_on, st2, st2.is_some_and(|s| d - s <= self.cap + 1))
    }
}

/// what one state (slot `l`, ON / OFF) means for a token's window
#[derive(Debug, PartialEq)]
pub enum Step<X> {
    /// OFF, no window
    Idle,
    /// ON, no window, inside the cooldown after a fill
    Cool,
    /// ON, no window: the caller opens one (or says why not)
    Cand,
    /// ON, the window stays (its last slot moved)
    Stay,
    /// the window ended (why, at which slot); `then_cand`: and this state is ON with no window now (a lapse before it)
    End { win: Win<X>, why: &'static str, slot: u64, then_cand: bool, then_cool: bool },
}

/// THE RULE: the state of slot `l` on a token's window; `cool` = no window opens on a state at or before this slot
pub fn step<X>(win: &mut Option<Win<X>>, cool: u64, l: u64, on: bool) -> Step<X> {
    // cap slots without a trade passed before this state: the window lapsed (this state then stands alone)
    if win.as_ref().is_some_and(|w| l > w.en_slot()) {
        let w = win.take().unwrap();
        let slot = w.en_slot();
        return Step::End { win: w, why: END_LAPSED, slot, then_cand: on && l > cool, then_cool: on && l <= cool };
    }
    match (win.as_mut(), on) {
        (Some(w), true) => { if l > w.last_on { w.prev_on = Some(w.last_on); w.last_on = l; w.states += 1; } Step::Stay }
        (Some(_), false) => { let w = win.take().unwrap(); Step::End { win: w, why: END_OFF, slot: l, then_cand: false, then_cool: false } }
        (None, true) => if l > cool { Step::Cand } else { Step::Cool },
        (None, false) => Step::Idle,
    }
}

/// a new window on the ON state of slot `l` (its last tx at block index `idx`), opened when the clock is `clock`
pub fn open<X>(id: u64, l: u64, idx: u32, clock: u64, cap: u64, limit: f64, x: X) -> Win<X> {
    Win { id, open_slot: l, open_idx: idx, armed_slot: clock, last_on: l, prev_on: None, states: 1, cap, limit, papers: 0, x }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(l: u64, cap: u64) -> Option<Win<()>> { Some(open(1, l, 0, l + 1, cap, 0.12, ())) }

    #[test]
    fn slotarm_open_stay_off_lapse_cooldown() {
        // no window: OFF = idle, ON = a candidate, ON inside the cooldown = cool
        let mut n: Option<Win<()>> = None;
        assert_eq!(step(&mut n, 0, 100, false), Step::Idle);
        assert_eq!(step(&mut n, 0, 100, true), Step::Cand);
        assert_eq!(step(&mut n, 100, 100, true), Step::Cool);
        assert_eq!(step(&mut n, 100, 101, true), Step::Cand);
        // stays through ON states: each moves the last slot
        let mut a = w(100, 10);
        assert_eq!(step(&mut a, 0, 105, true), Step::Stay);
        assert_eq!((a.as_ref().unwrap().last_on, a.as_ref().unwrap().prev_on, a.as_ref().unwrap().states, a.as_ref().unwrap().en_slot()), (105, Some(100), 2, 115));
        // exactly cap slots later it still stays; cap + 1 later it lapsed at last + cap and the state stands alone
        assert_eq!(step(&mut a, 0, 115, true), Step::Stay);
        match step(&mut a, 0, 126, true) { Step::End { why, slot, then_cand, .. } => assert_eq!((why, slot, then_cand), (END_LAPSED, 125, true)), x => panic!("{x:?}") }
        assert!(a.is_none());
        // an OFF traded slot ends it at that slot
        let mut b = w(100, 10);
        match step(&mut b, 0, 103, false) { Step::End { why, slot, then_cand, .. } => assert_eq!((why, slot, then_cand), (END_OFF, 103, false)), x => panic!("{x:?}") }
        // a lapse followed by an OFF state: lapsed, no candidate
        let mut c = w(100, 3);
        match step(&mut c, 0, 110, false) { Step::End { why, slot, then_cand, .. } => assert_eq!((why, slot, then_cand), (END_LAPSED, 103, false)), x => panic!("{x:?}") }
    }

    #[test]
    fn slotarm_caught_lag2() {
        let mut a = w(100, 10);
        // one state at 100: a dump at 101 has no state 2 slots before it; at 102 it has
        assert_eq!(a.as_ref().unwrap().caught(101), (100, None, false));
        assert_eq!(a.as_ref().unwrap().caught(102), (100, Some(100), true));
        assert_eq!(a.as_ref().unwrap().caught(111), (100, Some(100), true));
        assert_eq!(a.as_ref().unwrap().caught(112).2, false, "more than cap + 1 slots old");
        step(&mut a, 0, 104, true);
        assert_eq!(a.as_ref().unwrap().caught(105), (104, Some(100), true), "the state before the newest");
        assert_eq!(a.as_ref().unwrap().caught(106), (104, Some(104), true));
    }
}
