// =====================================================================================================================
// dip116 tests ONLY (no engine line changes): IS AN OPEN POOL POSITION COUNTED BY THE RUN'S KILL SWITCH AND PROFIT LOCK?
// The pools' own thread state (Lv) is driven as in dip115_mk2plive_tests.rs; the wallet is played here (`Bank`); ACCT, `ks_eval` and
// `lock_floor` are the engine's own. `Bank::poll` is the body of the kill switch's 2-second task (dipmode.rs); the test
// `dip116_the_poll_is_the_engines` holds it to that text. Numbers of r153, 31 Dec 8:43 PM PKT: peak +1.0553, run PnL +0.5226, lock 1.0 / 0.30, cap 0.5, 0.5 a buy.
// =====================================================================================================================
use super::*;
const E9: i64 = 1_000_000_000;
const RENT: i64 = 2_074_080;
const START: i64 = 10 * E9;
fn acct() -> (i64, i64) { (ACCT.open.load(Ordering::SeqCst) as i64, ACCT.inflight.load(Ordering::SeqCst) as i64) }
struct Bank { bal: i64, start: i64, peak: i64, lprev: bool, st: KsState, cap: i64, o0: i64, i0: i64, skipped: u32 }
#[derive(Debug, PartialEq, Clone, Copy)]
enum V { Go, Pending, Lock, Kill, Skip }
impl Bank {
    fn new(before: i64, peak: i64, cap: i64) -> Bank { let (o0, i0) = acct(); Bank { bal: START + before, start: START, peak, lprev: false, st: KsState::default(), cap, o0, i0, skipped: 0 } }
    fn open(&self) -> i64 { acct().0 - self.o0 }
    fn inflight(&self) -> i64 { acct().1 - self.i0 }
    fn pnl(&self) -> i64 { self.bal + self.open() - self.start }
    /// one poll; `during`: what happens while its balance read is under way
    fn poll_while(&mut self, during: impl FnOnce(&mut Bank)) -> V {
        let seq0 = ACCT.seq.load(Ordering::SeqCst); let (open, inflight) = (self.open(), self.inflight()); let bal = self.bal;
        during(self);
        if ACCT.seq.load(Ordering::SeqCst) != seq0 { self.skipped += 1; return V::Skip; }
        let pnl = bal + open - self.start;
        if crate::ks_eval(&mut self.st, pnl, 0, 0, inflight as u64, self.cap, &[]).0 != crate::KsVerdict::Go { return V::Kill; }
        if inflight == 0 { self.peak = self.peak.max(pnl); }
        let (_, below) = crate::dipmode::lock_floor(self.peak, E9, 0.30, self.cap, pnl);
        let trip = below && self.lprev; self.lprev = below;
        if trip { V::Lock } else if below || self.st.prev_below { V::Pending } else { V::Go }
    }
    fn poll(&mut self) -> V { self.poll_while(|_| {}) }
}
fn tonight() -> Bank { Bank::new(522_600_000, 1_055_300_000, 500_000_000) }
fn half() -> L { L::new(&[("mk2p_size_cap", "0.5"), ("mk2p_out_cap", "1.5")]) }
/// the pick's tries are out (slot S0+2)
fn tried(l: &mut L) { l.go(S0 + 1, 62); l.arm(S0 + 2); l.go(S0 + 2, 100); assert!(l.sent().len() > 4, "{:?}", l.l.n.skips); }
/// the chain takes a 0.5 buy out of the wallet -> (the event, tokens)
fn chain_buy(l: &mut L, b: &mut Bank) -> (Vec<u8>, u64, i64) {
    let (e, s) = synth::buy(&P, &USER, 494_000_000, 0, &l.st); l.st = s; let n = u64::from_le_bytes(e[16..24].try_into().unwrap());
    let Some(gd::Ev::Pool(x)) = gd::decode(&e) else { panic!() }; let sol = x.user_sol() as i64; assert!((490_000_000..=510_000_000).contains(&sol), "{sol}");
    b.bal -= sol + l.fee as i64 + RENT; (e, n, sol)
}
/// the stream shows it
fn seen(l: &mut L, i: usize, e: Vec<u8>) { let g = l.sig(i); l.own(g, S0 + 2, true, vec![e], None, None); }
fn bought(l: &mut L, b: &mut Bank) -> (u64, i64) { tried(l); let (e, n, sol) = chain_buy(l, b); seen(l, 3, e); assert_eq!(l.l.pos.len(), 1); (n, sol) }
/// a sale of `tok` lands on the chain (the rent comes back) -> the event
fn chain_sale(l: &mut L, b: &mut Bank, tok: u64) -> Vec<u8> { let (e, s) = synth::sell(&P, &USER, tok, 0, &l.st); l.st = s; let Some(gd::Ev::Pool(x)) = gd::decode(&e) else { panic!() }; b.bal += x.user_sol() as i64 - l.fee as i64 + RENT; e }

/// `Bank::poll` is what the engine does: the lines it copies stand in dipmode.rs word for word
#[test]
fn dip116_the_poll_is_the_engines() {
    let s = include_str!("dipmode.rs"); for w in ["let a = &*ACCT; let seq0 = a.seq.load(Ordering::SeqCst);", "if a.seq.load(Ordering::SeqCst) != seq0 { continue; }", "let pnl = (b + open) as i64 - start_bal as i64;", "ks_eval(&mut st, pnl, realized, pending, inflight, cap, &[]);", "if inflight == 0 && pending == 0 { peak = peak.max(pnl); }", "let (floor, below) = lock_floor(peak, m, f, cap, pnl);", "let trip = below && lprev;", "lprev = below;", "native_balance_at(&rpc2, user, a.last_slot.load(Ordering::SeqCst))"] { assert_eq!(s.matches(w).count(), 1, "{w}"); }
}
/// TONIGHT'S CASE: a 0.5 buy is held 25 slots, a poll every slot: never under the floor; sold: the run PnL is the wallet's, nothing left in the counts
#[test]
fn dip116_a_held_pool_buy_is_counted() {
    locks!(); let mut b = tonight(); let mut l = half(); assert_eq!(crate::dipmode::lock_floor(b.peak, E9, 0.3, b.cap, 0).0, 55_300_000); assert_eq!(b.poll(), V::Go);
    let (tok, sol) = bought(&mut l, &mut b); assert_eq!((b.open(), b.inflight()), (sol, 1));
    assert!(ACCT.open_pos.lock().unwrap().get(&M) == Some(&(sol as u64)) && ACCT.last_slot.load(Ordering::SeqCst) >= S0 + 2, "the balance is asked of a node past the fill");
    println!("PROOF held: wallet {:+.4}, open {:.4}, run PnL {:+.4}, floor +0.0553; without the open part it would read {:+.4}", (b.bal - b.start) as f64 / 1e9, sol as f64 / 1e9, b.pnl() as f64 / 1e9, (b.bal - b.start) as f64 / 1e9);
    let n = l.sent().len(); let mut polls = 0; for s in S0 + 3..S0 + 40 { l.go(s, 10); if !l.ev("mk2_exit").is_empty() { break; } assert_eq!(b.poll(), V::Go); polls += 1; assert!(b.pnl() > 515_000_000); l.other(true, 0x70, 30_000_000, s); } assert!(polls >= 20, "{polls}");
    let e = chain_sale(&mut l, &mut b, tok); let g = l.sig(n); l.own(g, l.clock, true, vec![e], None, None); assert!(l.l.pos.is_empty() && (b.open(), b.inflight()) == (0, 0) && !ACCT.open_pos.lock().unwrap().contains_key(&M)); assert_eq!(b.poll(), V::Go); assert_eq!(b.pnl(), b.bal - b.start);
}
/// THE OTHER WAY ROUND: a real loss still stops the run: the lock after two polls, the kill switch with a deeper one
#[test]
fn dip116_a_real_loss_still_stops() {
    for (mut b, want) in [(tonight(), V::Lock), (Bank::new(-20_000_000, 0, 500_000_000), V::Kill)] {
        locks!(); let mut l = half(); let (tok, _) = bought(&mut l, &mut b); assert_eq!(b.poll(), V::Go); let n = l.sent().len(); l.go(S0 + 5, 64); assert!(l.sent().len() > n);
        // the pool was emptied: the sale brings next to nothing
        l.st.quote = 1_000_000; l.st.vq = 0; let e = chain_sale(&mut l, &mut b, tok); let g = l.sig(n); l.own(g, S0 + 5, true, vec![e], None, None); assert_eq!((b.open(), b.inflight()), (0, 0)); assert_eq!((b.poll(), b.poll()), (V::Pending, want));
    }
}
/// a sale that does not land and is tried again, over and over, and one that failed on chain: counted all the while; landed at last: gone
#[test]
fn dip116_a_sale_tried_again_stays_counted() {
    locks!(); let mut b = tonight(); let mut l = half(); let (tok, sol) = bought(&mut l, &mut b); let n = l.sent().len(); l.go(S0 + 5, 64); let g = l.sig(n); l.own(g, S0 + 5, false, vec![], Some(6004), None); assert_eq!(b.open(), sol); let mut p = 0; for s in S0 + 6..S0 + 30 { l.go(s, 100); assert_eq!((b.open(), b.inflight(), b.poll()), (sol, 1, V::Go)); p += 1; }
    let tries = l.l.pos.values().next().unwrap().tries; assert!(tries >= 5 && p == 24, "{tries}"); let k = l.sent().len() - 1; let e = chain_sale(&mut l, &mut b, tok); let g = l.sig(k); l.own(g, S0 + 30, true, vec![e], None, None); assert_eq!((b.open(), b.inflight(), b.poll()), (0, 0, V::Go));
}
/// a sale the stream never showed: the account is read empty: gone; the run stops and nothing lands: given up ("SELL BY HAND"): no longer at cost, the loss is real and the switch sees it (as every arm); its thread dies: the same
#[test]
fn dip116_the_other_ways_out() {
    locks!(); let mut b = tonight(); let mut l = half(); let (tok, _) = bought(&mut l, &mut b); l.go(S0 + 8, 0); assert!(l.l.pos.values().next().unwrap().exit.is_some()); let _ = chain_sale(&mut l, &mut b, tok); l.l.answer(P, Some(0)); l.go(S0 + 8, 10); assert_eq!((b.open(), b.inflight(), b.poll()), (0, 0, V::Go));
    let mut b = tonight(); let mut l = half(); let (_, sol) = bought(&mut l, &mut b); l.l.sh.stop.store(true, Ordering::SeqCst); let mut s = S0 + 3; while !l.l.pos.is_empty() { l.go(s, 0); if !l.l.pos.is_empty() { assert_eq!((b.open(), b.poll()), (sol, V::Go)); } s += 1; assert!(s < S0 + 90); } assert!(l.ev("mk2_position")[0]["exit"] == "UNSOLD" && (b.open(), b.inflight()) == (0, 0)); assert_eq!((b.poll(), b.poll()), (V::Pending, V::Lock));
    let mut b = tonight(); let mut l = half(); bought(&mut l, &mut b); drop(l); assert_eq!((b.open(), b.inflight()), (0, 0)); assert_eq!((b.poll(), b.poll()), (V::Pending, V::Lock));
}
/// a buy that failed is never counted; one the stream never showed is counted from the moment the account's read says so, at the size; so is one whose event could not be read
#[test]
fn dip116_a_buy_known_late_or_failed() {
    locks!(); let mut b = tonight(); let mut l = half(); tried(&mut l); let code = snipe_guard::logic::code(snipe_guard::logic::Fail::new(K_HIGH, 0)); for i in 0..4 { let g = l.sig(i); l.own(g, S0 + 2, false, vec![], Some(code), Some(2)); b.bal -= l.fee as i64; assert_eq!((b.open(), b.inflight(), b.poll()), (0, 0, V::Go)); }
    let mut b = tonight(); let mut l = half(); tried(&mut l); let (_, n, _) = chain_buy(&mut l, &mut b); let mut s = S0 + 3; while l.l.asks.is_empty() { l.go(s, 0); s += 1; } println!("PROOF a buy the stream never shows: its account is asked for in slot +{} ({} ms after the landing slot began)", s - 1 - (S0 + 2), (s - 1 - (S0 + 2)) * SLOT);
    assert!(s - 1 <= S0 + 7); l.l.answer(P, Some(n)); l.go(s, 0); assert_eq!((b.open(), b.inflight(), b.poll()), (500_000_000, 1, V::Go)); assert_eq!(l.ev("mk2_fill")[0]["via"], "rpc");
    let mut b = tonight(); let mut l = half(); tried(&mut l); let (_, n, _) = chain_buy(&mut l, &mut b); let g = l.sig(2); l.own(g, S0 + 2, true, vec![], None, None); l.l.answer(P, Some(n)); l.go(S0 + 3, 0); assert_eq!((b.open(), b.inflight(), b.poll()), (500_000_000, 1, V::Go));
}
/// two pools at once: both counted; one sold: the other stays
#[test]
fn dip116_two_pools_at_once() {
    locks!(); let mut b = tonight(); let mut l = half(); l.go(S0 + 1, 62); let (p2, m2): (Pk, Pk) = ([0xD1; 32], [0xE1; 32]); l.arm(S0 + 2); l.arm_on(p2, m2, S0 + 2, vec![who(0x31, 2_000)]); l.go(S0 + 2, 100); let of = |l: &L, m: &Pk| l.ev("mk2_try").iter().position(|x| x["mint"] == b58(m)).unwrap(); let (i1, i2) = (of(&l, &M), of(&l, &m2));
    let (e, tok, s1) = chain_buy(&mut l, &mut b); seen(&mut l, i1, e); let (e, _) = synth::buy(&p2, &USER, 494_000_000, 0, &st0()); let Some(gd::Ev::Pool(x)) = gd::decode(&e) else { panic!() }; let s2 = x.user_sol() as i64; b.bal -= s2 + l.fee as i64 + RENT; seen(&mut l, i2, e); assert_eq!((b.open(), b.inflight(), l.l.pos.len()), (s1 + s2, 2, 2)); assert_eq!((b.poll(), b.poll()), (V::Go, V::Go)); assert!(b.bal - b.start < -470_000_000, "uncounted this would be deep under the floor");
    let n = l.sent().len(); l.go(S0 + 5, 64); let k = (n..l.sent().len()).find(|k| { let g = bs58::encode(&l.sig(*k)).into_string(); l.ev("mk2_exit").iter().any(|x| x["tokens"] == tok && x["n"] == 1 && x["sends"].as_array().is_some_and(|v| v.iter().any(|y| y["sig"] == g.as_str()))) }).unwrap(); let e = chain_sale(&mut l, &mut b, tok); let g = l.sig(k); l.own(g, S0 + 5, true, vec![e], None, None); assert_eq!((b.open(), b.inflight(), b.poll(), b.poll()), (s2, 1, V::Go, V::Go));
}
/// AN EARLIER ENGINE'S OPEN POSITION: the new engine's start balance is read after that buy left the wallet: 0 is right in `open` (its cost would lift the run PnL by it)
#[test]
fn dip116_after_a_restart() {
    locks!(); let (mut b0, mut l) = (tonight(), half()); bought(&mut l, &mut b0); let left = b0.bal; std::mem::forget(l); let (o, i) = acct(); let mut b = Bank { bal: left, start: left, peak: 0, lprev: false, st: KsState::default(), cap: 500_000_000, o0: o, i0: i, skipped: 0 }; let mut n = half(); n.l.caps.orphan = 500_000_000; n.go(S0 + 4, 0); assert_eq!((b.open(), b.pnl(), b.poll()), (0, 0, V::Go));
    // (the forgotten engine's counts away again)
    ACCT.open.fetch_sub((o - b0.o0) as u64, Ordering::SeqCst); ACCT.inflight.fetch_sub((i - b0.i0) as u64, Ordering::SeqCst); ACCT.open_pos.lock().unwrap().clear();
}
/// THE WINDOWS THAT ARE LEFT. a) the SOL is gone, the stream has not shown the fill: one poll in it says "pending" and the next is clean. b) the fill or the sale is booked while the balance is read: that poll is thrown away. c) the sale's SOL is there, not booked yet: the run PnL reads too high, and the peak does not move
#[test]
fn dip116_the_windows_left() {
    locks!(); let mut b = tonight(); let mut l = half(); tried(&mut l); let (e, tok, _) = chain_buy(&mut l, &mut b); assert_eq!(b.poll(), V::Pending); seen(&mut l, 3, e); assert_eq!((b.poll(), b.poll()), (V::Go, V::Go));
    let n = l.sent().len(); l.go(S0 + 5, 64); let e = chain_sale(&mut l, &mut b, tok); let peak = b.peak; b.bal += 700_000_000; /* (a big win) */ assert_eq!(b.poll(), V::Go); assert!(b.pnl() > peak && b.peak == peak, "not taken as the peak while the position is in flight"); let g = l.sig(n); assert_eq!(b.poll_while(|_| l.own(g, S0 + 5, true, vec![e], None, None)), V::Skip); assert_eq!(b.poll(), V::Go); assert_eq!(b.peak, b.pnl());
    let mut b = tonight(); let mut l = half(); tried(&mut l); let (e, _, _) = chain_buy(&mut l, &mut b); assert_eq!(b.poll_while(|_| seen(&mut l, 3, e)), V::Skip); assert_eq!(b.poll(), V::Go);
}
