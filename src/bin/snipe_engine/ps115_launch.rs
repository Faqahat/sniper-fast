// =====================================================================================================================
// dip112: A LAUNCH THE LIVE PART REFUSES, told to the paper of SELLER2 and SWEEP. Before a window opens on a coin, a live arm's gate (ps90_x.rs `x90_gate`) asks
// psrearm.rs `launch_refusal`: no launch accounts, an old create, mayhem, not vanilla = no try. The two papers did not know that and booked such buys. Here the arm's thread leaves
// the coins of a slot it has just named, and the main loop answers with THE SAME FUNCTION over the same two places the gate looks at, on the next executed tx, when its own work for
// that tx is done; the answer waits here for the paper, which is told of the slot 8 (SWEEP) or 27 (SELLER2) slots later. NOTHING THAT SENDS READS THIS FILE.
//   The main loop never waits: one load when nobody asks; a lock the other thread holds = the next tx.
//   `get` None: nobody answered (no tx came): the paper goes on as before and its record says "launch_open".
// Asked for every name anew, as the gate is: a coin whose accounts are learned later is refused only until then.
// =====================================================================================================================
use super::*;
use std::sync::atomic::AtomicUsize;

/// slots an answer is kept
const KEEP: u32 = 96;
#[derive(Default)]
pub struct Ask { q: Mutex<Vec<(Pk, u32)>>, n: AtomicUsize, said: Mutex<FxHashMap<(u64, u32), Option<&'static str>>> }
impl Ask {
    /// the arm's thread: these coins were named for landing slot `slot`
    pub fn ask(&self, slot: u32, coins: impl Iterator<Item = Pk>) {
        let mut g = self.q.lock().unwrap_or_else(|e| e.into_inner());
        for m in coins { if !g.contains(&(m, slot)) { g.push((m, slot)); } }
        // (a main loop that stands still for long: what is asked is of no use any more)
        g.retain(|x| x.1 + KEEP > slot);
        self.n.store(g.len(), Ordering::Release);
    }
    /// the main loop: does anybody wait for an answer?
    #[inline]
    pub fn due(&self) -> bool { self.n.load(Ordering::Acquire) > 0 }
    /// the main loop: `f`: the refusal of a coin's launch now (None: it can be bought)
    pub fn answer(&self, mut f: impl FnMut(&Pk) -> Option<&'static str>) {
        let (Ok(mut q), Ok(mut s)) = (self.q.try_lock(), self.said.try_lock()) else { return };
        for (m, slot) in q.drain(..) { s.insert((arbx::seller::id8(&m), slot), f(&m)); }
        self.n.store(0, Ordering::Release);
    }
    /// the arm's thread: what was said of the coin when it was named for `slot` (None: nothing)
    pub fn get(&self, m: &Pk, slot: u32) -> Option<Option<&'static str>> { self.said.lock().unwrap_or_else(|e| e.into_inner()).get(&(arbx::seller::id8(m), slot)).copied() }
    /// the arm's thread: the papers up to slot `slot` are written
    pub fn upto(&self, slot: u32) { self.said.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| k.1 + KEEP > slot); }
}
impl PsLive {
    /// the very end of an executed tx, while SELLER2 or SWEEP runs: what their papers ask
    pub(super) fn launch115(&self, launch_of: &dyn Fn(&Pk) -> Option<Launch>) {
        for a in [self.sl2.tap.as_ref().map(|_| &self.sl2.sh.launch), self.sw1.tap.as_ref().map(|_| &self.sw1.sh.launch), self.sl2.tap.as_ref().map(|_| &self.sl2.sh.s3.launch), self.mk2.tap.as_ref().map(|_| &self.mk2.sh.launch), self.mk2p.tap.as_ref().map(|_| &self.mk2p.sh.launch), self.crew.tap.as_ref().map(|_| &self.crew.sh.launch)].into_iter().flatten() {
            if a.due() { a.answer(|m| { let l = launch_of(m).or_else(|| self.launches.get(m).cloned()); psrearm::launch_refusal(l.as_ref(), self.allow_holder) }); }
        }
    }
}
#[cfg(test)]
#[path = "dip112_launch_tests.rs"]
mod dip112_launch_tests;
