// =====================================================================================================================
// dip122 THE SAME-COIN LOCK. All arms share one wallet and one token account a coin: two arms in one coin would sell each other's tokens. While CV holds, buys or sells a coin no other arm may
// buy it, and the other way round, on the curve AND in the pool.
//
// CV TAKES A COIN ONLY IN THE MAIN LOOP (`take`, called by ps129_cvlive.rs `cv_ask` alone), after the loop has said that nobody has it: no reactive position, no pre-send position, no armed window, no
//   try that can still land, no account still open, no read of it under way. The pre-send and reactive arms take their coins on the SAME THREAD: nothing of theirs can come between the question and the lock.
// WHERE THE OTHERS ASK (each one relaxed load while CV has no coin):
//   every pre-send arm     before it arms a window: the question `reactive_open(coin)` they have always asked ("does another book of this wallet hold it?"); pslive.rs `on_exec` and `on_msg` answer it with CV's coins too
//   the sender's thread    before any window's try (pslive.rs, the first line of its loop over the windows): a window armed by a way that did not ask, or kept from before, sends nothing
//   every reactive arm     (regular, shred, LR1, LWR3, CREW) `blocks_reactive(coin)`
//   MARKHOR's pools        have a thread of their own: they WRITE their try down here before they look (`pools_may`), CV looks there after it has written its coin down: one of the two always sees the other
// A COIN OF CV IS IN `ACCT.open_pos` TOO from the lock on: the pools' and the old pool arm's own question ("other_arm") sees it a second time.
// FREED when CV's sale is seen and its token account is gone (or a buy is known not to have filled).
// =====================================================================================================================
use super::*;
use std::sync::atomic::AtomicUsize;

/// a try of the pools keeps CV off a coin for so many slots behind its last slot: by then a fill the stream did not show has been found by their own read
pub const POOLS_SLOTS: u64 = 60;
static N: AtomicUsize = AtomicUsize::new(0);
/// any coin was ever asked for in this run (the pools' tries are written down only from then on)
static USED: AtomicBool = AtomicBool::new(false);
static HELD: std::sync::LazyLock<Mutex<FxHashSet<Pk>>> = std::sync::LazyLock::new(Default::default);
static POOLS: std::sync::LazyLock<Mutex<FxHashMap<Pk, u64>>> = std::sync::LazyLock::new(Default::default);
fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// the run may have CV live: from here on the pools write their tries down
pub fn on() { USED.store(true, Ordering::SeqCst); }
/// does CV hold, buy or sell this coin?
#[inline]
pub fn has(m: &Pk) -> bool { N.load(Ordering::SeqCst) != 0 && lk(&HELD).contains(m) }
pub fn n() -> usize { N.load(Ordering::SeqCst) }
/// MARKHOR's pools, before a try on slot `slot`: written down first, then asked. false: CV has the coin
#[inline]
pub fn pools_may(m: &Pk, slot: u64) -> bool {
    if !USED.load(Ordering::Relaxed) { return true; }
    { let mut p = lk(&POOLS); let e = p.entry(*m).or_insert(0); *e = (*e).max(slot); if p.len() > 4_096 { let top = p.values().copied().max().unwrap_or(0); p.retain(|_, s| *s + 2 * POOLS_SLOTS > top); } }
    !lk(&HELD).contains(m)
}
/// CV takes the coin (main loop only). `cost`: what stands in the run's list of open positions for it. Err: somebody has it after all
pub fn take(m: &Pk, slot: u64, cost: u64) -> std::result::Result<(), &'static str> {
    { let mut h = lk(&HELD); if !h.insert(*m) { return Err("cv_has_it"); } N.store(h.len(), Ordering::SeqCst); }
    if lk(&POOLS).get(m).is_some_and(|s| s + POOLS_SLOTS >= slot) { drop_it(m); return Err("pools_on_it"); }
    { let mut o = lk(&ACCT.open_pos); if o.contains_key(m) { drop(o); drop_it(m); return Err("position_of_another_arm"); } o.insert(*m, cost); }
    Ok(())
}
/// a bag an earlier engine left open: taken without a question, before any arm runs
pub fn adopt(m: &Pk, cost: u64) { let mut h = lk(&HELD); h.insert(*m); N.store(h.len(), Ordering::SeqCst); drop(h); lk(&ACCT.open_pos).insert(*m, cost); }
fn drop_it(m: &Pk) { let mut h = lk(&HELD); h.remove(m); N.store(h.len(), Ordering::SeqCst); }
/// CV is done with it: its account is empty and gone, or its buy can no longer fill
pub fn free(m: &Pk) { lk(&ACCT.open_pos).remove(m); drop_it(m); }
#[cfg(test)]
pub fn reset() { lk(&HELD).clear(); lk(&POOLS).clear(); N.store(0, Ordering::SeqCst); lk(&ACCT.open_pos).clear(); USED.store(true, Ordering::SeqCst); }
