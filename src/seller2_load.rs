// =====================================================================================================================
// dip111 SELLER2 (sl2): THE LOAD, pure: what a LIVE arm would have sent, worked out while it only logs, so that the lanes, the fee cap and the give-way rule can be judged
// before a try goes out. Fed slot by slot with what the paper did (seller2_book.rs `Went`), in the order of the slots.
//   wanted      slots with something to try
//   open / other / sold    not tried: our (paper) position was open / the last tries can still land on another coin / the coin was sold a moment ago
//   launch      not tried: only coins whose launch the live gate refuses (dip112)
//   give_way    the slot's tries were cut (`give_to`: more than GIVE_OVER to GIVE_TO, or to the number of "sl2_give_way") because T2, RA or BOTH had an armed window
//   lanes       slots of which at least one try found no room in its lane's or the sender's rate limit; `dropped`: those tries (never put off to a later slot)
//   fee_cap     slots behind the moment the failed tries' fees of the run reached the cap: a live arm would have stopped there (the count of the others goes on)
//   sent        slots that would have had their tries, `tries` of them, `fees` (the table's fee of a slot, filled or not)
// THE RATE LIMITS are the sender's own rule (TokenBucket: `rate` a second, a quarter of it in reserve at most; a SELLER try only takes from what lies over half of
// that): one bucket for all, one for each lane of the leader's kind, taken round and round. The other arms' real tries of the slot are taken from the common one
// first (they carry no lane here).
// =====================================================================================================================
/// more tries than this give way ..
pub const GIVE_OVER: u32 = 13;
/// .. and come down to this many
pub const GIVE_TO: u32 = 8;
/// THE WORDS of "sl2_give_way": false, true (a slot of more than GIVE_OVER falls to GIVE_TO); every other value is a number: at most so many tries for ANY slot (0: none)
pub const GW_FALSE: u32 = u32::MAX;
pub const GW_TRUE: u32 = u32::MAX - 1;
/// the tries of a slot of `k` while an arm that comes first has an armed window (None: all of them)
#[inline]
pub fn give_to(way: u32, k: u32) -> Option<u32> { match way { GW_FALSE => None, GW_TRUE => (k > GIVE_OVER).then_some(GIVE_TO), n => (k > n).then_some(n) } }

/// what the sender has: tries a slot and lanes by the leader's kind (BAM, Harmonic, Jito, the rest), tries a second in all and a lane
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cap { pub k: [u32; 4], pub lanes: [u32; 4], pub rate: f64, pub lane_rate: f64, pub give_way: u32, /// SOL (infinite: off)
    pub fee_cap: f64 }
impl Default for Cap { fn default() -> Cap { Cap { k: [8; 4], lanes: [1; 4], rate: 0.0, lane_rate: 0.0, give_way: GW_TRUE, fee_cap: f64::INFINITY } } }
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadN { pub wanted: u64, pub open: u64, pub other: u64, pub sold: u64, pub launch: u64, pub give_way: u64, pub lanes: u64, pub dropped: u64, pub fee_cap: u64, pub sent: u64, pub tries: u64, pub fees: f64 }
impl LoadN {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"wanted": self.wanted, "open": self.open, "other_coin": self.other, "just_sold": self.sold, "launch_refused": self.launch, "give_way": self.give_way, "lane_limit": self.lanes, "tries_dropped": self.dropped, "fee_cap": self.fee_cap, "sent": self.sent, "tries": self.tries, "fees": (self.fees * 1e9).round() / 1e9})
    }
}
/// a bucket: at most `burst` tries, `rate` more a second
#[derive(Clone, Copy, Debug, Default)]
struct Bk { x: f64, burst: f64, rate: f64 }
impl Bk {
    fn new(rate: f64) -> Bk { let b = (rate as u32 / 4).max(1) as f64; Bk { x: b, burst: b, rate } }
    fn wait(&mut self, s: f64) { self.x = (self.x + self.rate * s).min(self.burst); }
    fn room(&self) -> bool { self.x >= 1.0 + (self.burst as u32 / 2) as f64 }
}
#[derive(Clone, Debug, Default)]
pub struct Load { cap: Option<Cap>, all: Bk, lane: [Bk; 32], at: u32, turn: usize, /// since the reader took it / of the run
    pub part: LoadN, pub sum: LoadN }
impl Load {
    /// the sender's numbers (a change starts the buckets full)
    pub fn cap(&mut self, c: Cap) { if self.cap.is_some_and(|o| (o.rate, o.lane_rate) == (c.rate, c.lane_rate)) { self.cap = Some(c); return; } self.all = Bk::new(c.rate); self.lane = [Bk::new(c.lane_rate); 32]; self.cap = Some(c); }
    /// a slot with something to try (slots rise). `no`: why nothing was tried (0 a position is open, 1 another coin's tries, 2 just sold, 3 its launch is refused; None: tried); `lead`: the leader's
    /// kind; `slot_s`: a slot in seconds; `others`: tries of other arms that went out in it; `armed`: one of them had a window; `fee`: what the slot's tries cost
    #[allow(clippy::too_many_arguments)]
    pub fn slot(&mut self, slot: u32, lead: u8, no: Option<u8>, slot_s: f64, others: u32, armed: bool, fee: f64) {
        let c = self.cap.unwrap_or_default();
        let mut n = LoadN { wanted: 1, ..Default::default() };
        let dt = if self.at == 0 { 1e6 } else { slot.saturating_sub(self.at) as f64 * slot_s };
        self.at = slot;
        match no {
            Some(0) => n.open = 1, Some(1) => n.other = 1, Some(2) => n.sold = 1, Some(_) => n.launch = 1,
            None if self.sum.fees >= c.fee_cap => n.fee_cap = 1,
            None => {
                let i = lead.min(3) as usize;
                let mut k = c.k[i];
                if let Some(t) = give_to(c.give_way, k).filter(|_| armed) { k = t; n.give_way = 1; }
                if c.rate > 0.0 {
                    let step = slot_s / k.max(1) as f64;
                    self.all.wait(dt - slot_s + step); self.all.x = (self.all.x - others as f64).max(0.0);
                    for l in &mut self.lane { l.wait(dt - slot_s + step); }
                    let m = (c.lanes[i].max(1) as usize).min(self.lane.len());
                    for z in 0..k {
                        if z > 0 { self.all.wait(step); for l in &mut self.lane { l.wait(step); } }
                        // (as the sender: the next lane that has room)
                        match (0..m).map(|q| (self.turn + q) % m).find(|q| self.lane[*q].room()).filter(|_| self.all.room()) { Some(q) => { self.all.x -= 1.0; self.lane[q].x -= 1.0; n.tries += 1; self.turn = (q + 1) % m; } None => n.dropped += 1 }
                    }
                } else { n.tries = k as u64; }
                n.lanes = (n.dropped > 0) as u64; n.sent = (n.tries > 0) as u64; n.fees = if k == 0 { 0.0 } else { fee };
            }
        }
        for s in [&mut self.part, &mut self.sum] {
            s.wanted += n.wanted; s.open += n.open; s.other += n.other; s.sold += n.sold; s.launch += n.launch; s.give_way += n.give_way; s.lanes += n.lanes; s.dropped += n.dropped; s.fee_cap += n.fee_cap; s.sent += n.sent; s.tries += n.tries; s.fees += n.fees;
        }
    }
    pub fn take(&mut self) -> LoadN { std::mem::take(&mut self.part) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: f64 = 0.216;
    const C: Cap = Cap { k: [8; 4], lanes: [2, 1, 1, 3], rate: 130.0, lane_rate: 40.0, give_way: GW_TRUE, fee_cap: f64::INFINITY };
    /// 8 tries in every slot over one lane of 40 a second: 37 a second fit
    #[test]
    fn sl2_load_within_the_limits() {
        let mut l = Load::default(); l.cap(C);
        for s in 0..1_000 { l.slot(100 + s, 1, None, S, 0, true, 4e-5); }
        let p = l.take(); assert_eq!((p.wanted, p.sent, p.tries, p.dropped, p.give_way), (1_000, 1_000, 8_000, 0, 0)); assert!((p.fees - 0.04).abs() < 1e-9);
        assert!(l.part == LoadN::default() && l.sum == p);
    }
    /// 20 a slot are 93 a second: one lane of 40 carries 40 of them; three lanes do; with the others' tries the common limit is short
    #[test]
    fn sl2_load_over_the_limits() {
        let go = |lead: u8, others: u32| { let mut l = Load::default(); l.cap(Cap { k: [20; 4], ..C }); for s in 0..2_000 { l.slot(100 + s, lead, None, S, others, false, 0.0); } l.sum };
        let one = go(1, 0); assert!((one.tries as f64 / (2_000.0 * S) - 40.0).abs() < 1.0 && one.lanes >= 1_990, "{one:?}"); assert_eq!(one.tries + one.dropped, 40_000);
        assert_eq!(go(3, 0).dropped, 0, "three lanes");
        let o = go(3, 14); assert!((o.tries as f64 / (2_000.0 * S) - (130.0 - 14.0 / S)).abs() < 2.0, "{o:?}");
        // a pause fills the buckets again: the tries dropped are not caught up
        let mut l = Load::default(); l.cap(Cap { k: [20; 4], ..C });
        for s in 0..10 { l.slot(100 + s * 50, 1, None, S, 0, false, 0.0); } assert!(l.sum.tries < 200 && l.sum.tries == 10 * (l.sum.tries / 10), "{:?}", l.sum);
    }
    #[test]
    fn sl2_load_gives_way_and_stops() {
        let mut l = Load::default(); l.cap(Cap { k: [20, 13, 20, 20], fee_cap: 1e-4, ..C });
        l.slot(100, 3, None, S, 0, true, 4e-5); assert_eq!((l.sum.give_way, l.sum.tries), (1, 8));
        l.slot(101, 3, None, S, 0, false, 4e-5); assert_eq!((l.sum.give_way, l.sum.tries), (1, 28));
        l.slot(102, 1, None, S, 0, true, 4e-5); assert_eq!((l.sum.give_way, l.sum.sent), (1, 3), "13 are not cut");
        for (s, no) in [(103, Some(0)), (104, Some(1)), (105, Some(2)), (106, None)] { l.slot(s, 0, no, S, 0, false, 4e-5); }
        assert_eq!((l.sum.open, l.sum.other, l.sum.sold, l.sum.fee_cap, l.sum.sent, l.sum.wanted), (1, 1, 1, 1, 3, 7));
        // another cap while it runs: it goes on from the true sum
        l.cap(Cap { fee_cap: 1.0, ..C }); l.slot(107, 0, None, S, 0, false, 4e-5); assert_eq!(l.sum.sent, 4);
        l.cap(Cap { give_way: GW_FALSE, k: [20; 4], fee_cap: 1.0, ..C }); l.slot(108, 3, None, S, 0, true, 0.0); assert_eq!(l.sum.give_way, 1);
        // a number: at most so many tries of any slot; 0: the slot is left to them, it costs nothing
        let (t, f) = (l.sum.tries, l.sum.fees);
        l.cap(Cap { give_way: 3, k: [8; 4], ..C }); l.slot(130, 3, None, S, 0, true, 0.0); assert_eq!((l.sum.give_way, l.sum.tries), (2, t + 3)); l.slot(131, 3, None, S, 0, false, 0.0); assert_eq!((l.sum.give_way, l.sum.tries), (2, t + 11));
        l.cap(Cap { give_way: 0, k: [8; 4], ..C }); let n = l.sum.sent; l.slot(150, 3, None, S, 0, true, 4e-5); assert_eq!((l.sum.give_way, l.sum.tries, l.sum.sent), (3, t + 11, n)); assert!(l.sum.fees == f);
        assert_eq!((give_to(0, 1), give_to(8, 8), give_to(GW_TRUE, 13), give_to(GW_TRUE, 14), give_to(GW_FALSE, 48)), (Some(0), None, None, Some(8), None));
    }
}
