// =====================================================================================================================
// dip56 TOKEN TRACKER: per-token rolling counters from the landed curve trades, for arm rules that read "the state of a
// token at the start of slot s" (WF1's rule A1 first; the windows and thresholds are PARAMETERS, so the next arm kinds only
// set other numbers). Pure: no clock, no I/O, no engine types.
//
// WHAT A TOKEN CARRIES (all from trades the engine already parses; nothing is read from chain):
//   creation slot, creator                                   from the create
//   the curve (virtual SOL / tokens) after the last trade
//   per slot with a trade, for the last `win` slots: SOL bought, SOL sold, buys, sells, the curve at the slot's end, the
//     curve's high and low inside the slot
//   the last trade's slot, the last "big buy"'s slot (one buy that moved >= `big_buy` lamports), at any age
//
// QUERIES are all "as of the START of slot s" = from the trades of slots < s, and are meant for s = the token's newest
// trade slot (while that slot's trades arrive) or any later slot (once it is over):
//   age(s), curve_start(s), last_trade(s), last_big(s), bought(s, w), sold(s, w), n_buys(s, w), n_sells(s, w), hi_lo(s, w)
// with w <= `win` slots (s - w ..= s - 1).
//
// COST: a trade = one map lookup + a few adds (a new slot: one ring push). A window sum walks at most `win` ring entries and is
// only run for the tokens an arm rule looks at in a slot: `recent(s, n)` gives the tokens traded in the last n slots, so a rule
// with "last trade <= n slots ago" never touches the others. MEMORY: tokens leave at `max_age` slots (swept every 64 slots);
// a token's ring holds at most `win` + 1 entries of 56 bytes.
// HOLDERS: no holder count is kept (it needs a wallet set per token: not free); a rule that wants one adds its own map, as WF1
// does for its listed wallets' holdings.
// =====================================================================================================================
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

pub type Pk = [u8; 32];

/// the curve of a token nobody traded yet (pump's start: 30 virtual SOL)
pub const V_START: u64 = 30_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackCfg {
    /// slots of per-slot history kept (the longest window any query asks for)
    pub win: u64,
    /// a "big buy": one buy that moves at least this many lamports
    pub big_buy: u64,
    /// a token is dropped when it is older than this (slots since its creation)
    pub max_age: u64,
    /// `recent` reaches this many slots back
    pub recent: u64,
}

/// one slot of a token's trades
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bucket { pub slot: u64, pub buy_sol: u64, pub sell_sol: u64, pub n_buy: u32, pub n_sell: u32, pub v_end: u64, pub v_hi: u64, pub v_lo: u64 }

#[derive(Clone, Debug)]
pub struct Tok {
    pub s0: u64,
    pub creator: Pk,
    /// the curve after the last trade (0 before the first)
    pub v: u64, pub k: u64,
    /// every slot with a trade in the window, oldest first; the last one is the newest trade slot
    ring: VecDeque<Bucket>,
    /// the newest two slots with a big buy (0: none)
    big: [u64; 2],
    /// the newest trade slot that left the ring, and the curve at its end (0: none)
    old: (u64, u64),
    pub n_trades: u64,
}

impl Tok {
    fn new(s0: u64, creator: Pk) -> Tok { Tok { s0, creator, v: 0, k: 0, ring: VecDeque::new(), big: [0; 2], old: (0, 0), n_trades: 0 } }
    /// the newest slot with a trade (0: never traded)
    pub fn newest(&self) -> u64 { self.ring.back().map_or(self.old.0, |b| b.slot) }
    pub fn age(&self, s: u64) -> u64 { s.saturating_sub(self.s0) }
    #[inline]
    fn before(&self, s: u64) -> impl Iterator<Item = &Bucket> { self.ring.iter().rev().skip_while(move |b| b.slot >= s) }
    /// the slot of the last trade in a slot < s
    pub fn last_trade(&self, s: u64) -> Option<u64> { self.before(s).next().map(|b| b.slot).or((self.old.0 > 0 && self.old.0 < s).then_some(self.old.0)) }
    /// the curve (virtual SOL) after the last trade of a slot < s; V_START when there is none
    pub fn curve_start(&self, s: u64) -> u64 { self.before(s).next().map(|b| b.v_end).or((self.old.0 > 0 && self.old.0 < s).then_some(self.old.1)).unwrap_or(V_START) }
    /// the slot of the last big buy in a slot < s
    pub fn last_big(&self, s: u64) -> Option<u64> { self.big.iter().copied().find(|b| *b > 0 && *b < s) }
    fn sum<T: std::iter::Sum<T>>(&self, s: u64, w: u64, f: impl Fn(&Bucket) -> T) -> T { let lo = s.saturating_sub(w); self.before(s).take_while(|b| b.slot >= lo).map(f).sum() }
    /// SOL moved by buys / sells, and their counts, in slots s - w ..= s - 1
    pub fn bought(&self, s: u64, w: u64) -> u64 { self.sum(s, w, |b| b.buy_sol) }
    pub fn sold(&self, s: u64, w: u64) -> u64 { self.sum(s, w, |b| b.sell_sol) }
    pub fn n_buys(&self, s: u64, w: u64) -> u32 { self.sum(s, w, |b| b.n_buy) }
    pub fn n_sells(&self, s: u64, w: u64) -> u32 { self.sum(s, w, |b| b.n_sell) }
    /// the curve's (high, low) over the trades of slots s - w ..= s - 1; None without a trade there
    pub fn hi_lo(&self, s: u64, w: u64) -> Option<(u64, u64)> {
        let lo = s.saturating_sub(w);
        self.before(s).take_while(|b| b.slot >= lo).fold(None, |a: Option<(u64, u64)>, b| Some(match a { None => (b.v_hi, b.v_lo), Some((h, l)) => (h.max(b.v_hi), l.min(b.v_lo)) }))
    }
    pub fn buckets(&self) -> usize { self.ring.len() }
    /// dip57: the per-slot buckets, NEWEST FIRST (a rule that needs several windows at once walks them in one pass)
    pub fn ring_rev(&self) -> impl Iterator<Item = &Bucket> { self.ring.iter().rev() }
}

pub struct Tracker {
    pub cfg: TrackCfg,
    pub toks: FxHashMap<Pk, Tok>,
    /// the tokens traded in each of the newest slots (a token once per slot), oldest first
    by_slot: VecDeque<(u64, Vec<Pk>)>,
    last_sweep: u64,
    pub n_trades: u64, pub n_unknown: u64, pub n_old: u64, pub n_dropped: u64,
}

impl Tracker {
    pub fn new(cfg: TrackCfg) -> Tracker { Tracker { cfg, toks: FxHashMap::default(), by_slot: VecDeque::new(), last_sweep: 0, n_trades: 0, n_unknown: 0, n_old: 0, n_dropped: 0 } }

    /// a token's creation (the first one seen counts)
    pub fn create(&mut self, mint: Pk, slot: u64, creator: Pk) { self.toks.entry(mint).or_insert_with(|| Tok::new(slot, creator)); }

    /// one landed curve trade, in block order. false: the token is not followed (never seen created, or past `max_age`)
    #[inline]
    pub fn trade(&mut self, mint: &Pk, slot: u64, buy: bool, sol: u64, vsol: u64, vtok: u64) -> bool {
        let cfg = self.cfg;
        let Some(t) = self.toks.get_mut(mint) else { self.n_unknown += 1; return false };
        if slot.saturating_sub(t.s0) > cfg.max_age { self.n_old += 1; return false; }
        self.n_trades += 1;
        t.n_trades += 1;
        let new_slot = t.ring.back().is_none_or(|b| b.slot != slot);
        if new_slot {
            t.ring.push_back(Bucket { slot, v_hi: vsol, v_lo: vsol, ..Default::default() });
            // the window: slots newer than slot - win stay (a query at slot + 1 reaches slot + 1 - win)
            while t.ring.front().is_some_and(|b| b.slot + cfg.win < slot) { if let Some(b) = t.ring.pop_front() { t.old = (b.slot, b.v_end); } }
            match self.by_slot.back_mut() {
                Some(x) if x.0 == slot => x.1.push(*mint),
                _ => { self.by_slot.push_back((slot, vec![*mint])); while self.by_slot.front().is_some_and(|x| x.0 + cfg.recent < slot) { self.by_slot.pop_front(); } }
            }
        }
        let b = t.ring.back_mut().expect("pushed above");
        if buy { b.buy_sol += sol; b.n_buy += 1; } else { b.sell_sol += sol; b.n_sell += 1; }
        b.v_end = vsol; b.v_hi = b.v_hi.max(vsol); b.v_lo = b.v_lo.min(vsol);
        if buy && sol >= cfg.big_buy && t.big[0] != slot { t.big = [slot, t.big[0]]; }
        t.v = vsol; t.k = vtok;
        true
    }

    /// dip57: as `trade`, for a feed that can hand over a trade of an OLDER slot than the token's newest (a late delivery): that trade
    /// goes into its own slot's bucket (made in place when the slot had none and is still inside the window); the curve "after the last
    /// trade" and the newest slot do not move. In-order trades take `trade` unchanged. -> (followed, it was a late one)
    #[inline]
    pub fn trade_any(&mut self, mint: &Pk, slot: u64, buy: bool, sol: u64, vsol: u64, vtok: u64) -> (bool, bool) {
        let cfg = self.cfg;
        let late = self.toks.get(mint).is_some_and(|t| t.ring.back().is_some_and(|b| b.slot > slot));
        if !late { return (self.trade(mint, slot, buy, sol, vsol, vtok), false); }
        let Some(t) = self.toks.get_mut(mint) else { return (false, true) };
        if slot.saturating_sub(t.s0) > cfg.max_age { self.n_old += 1; return (false, true); }
        self.n_trades += 1;
        t.n_trades += 1;
        let newest = t.ring.back().map_or(slot, |b| b.slot);
        // older than the window: counted, nothing to add to
        if slot + cfg.win < newest { return (true, true); }
        let i = t.ring.partition_point(|b| b.slot < slot);
        if t.ring.get(i).is_none_or(|b| b.slot != slot) { t.ring.insert(i, Bucket { slot, v_hi: vsol, v_lo: vsol, v_end: vsol, ..Default::default() }); }
        let b = &mut t.ring[i];
        if buy { b.buy_sol += sol; b.n_buy += 1; } else { b.sell_sol += sol; b.n_sell += 1; }
        b.v_hi = b.v_hi.max(vsol); b.v_lo = b.v_lo.min(vsol);
        (true, true)
    }

    /// the tokens with a trade in slots s - n ..= s - 1 (n <= cfg.recent), each once
    pub fn recent(&self, s: u64, n: u64, out: &mut Vec<Pk>) {
        out.clear();
        let lo = s.saturating_sub(n);
        for (slot, v) in self.by_slot.iter().rev() {
            if *slot >= s { continue; }
            if *slot < lo { break; }
            out.extend_from_slice(v);
        }
        if out.len() > 1 { out.sort_unstable(); out.dedup(); }
    }

    /// drop the tokens past `max_age` (call with the slot clock; works every 64 slots). -> tokens dropped now
    pub fn sweep(&mut self, slot: u64, mut gone: impl FnMut(&Pk)) -> usize {
        if slot < self.last_sweep + 64 { return 0; }
        self.last_sweep = slot;
        let max = self.cfg.max_age;
        let n0 = self.toks.len();
        self.toks.retain(|m, t| { let keep = slot.saturating_sub(t.s0) <= max; if !keep { gone(m); } keep });
        self.n_dropped += (n0 - self.toks.len()) as u64;
        n0 - self.toks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: u64 = 1_000_000_000;
    fn cfg() -> TrackCfg { TrackCfg { win: 100, big_buy: 3 * S / 2, max_age: 412, recent: 3 } }

    /// the queries against a plain re-computation over the raw trade list (the reference's way: wf1lib.Token.state), for every slot
    /// from a token's first trade to well past its last, on a pseudo-random stream with gaps longer than the window
    #[test]
    fn queries_equal_a_plain_recount() {
        let mut tr = Tracker::new(cfg());
        let m = [7u8; 32];
        tr.create(m, 1000, [1; 32]);
        let mut raw: Vec<(u64, bool, u64, u64)> = Vec::new();
        let mut x = 0x9E3779B97F4A7C15u64;
        let mut rnd = |n: u64| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x % n };
        let mut slot = 1003;
        for _ in 0..400 {
            // mostly dense, sometimes a gap (up to 150 slots: past the window)
            slot += match rnd(20) { 0 => 100 + rnd(50), 1..=6 => 1 + rnd(4), _ => 0 };
            if slot > 1000 + 400 { break; }
            let buy = rnd(3) != 0;
            let sol = if rnd(10) == 0 { 2 * S } else { S / 10 + rnd(S) };
            let v = 30 * S + rnd(40 * S);
            assert!(tr.trade(&m, slot, buy, sol, v, 1_000_000));
            raw.push((slot, buy, sol, v));
            let t = &tr.toks[&m];
            assert!(t.buckets() <= 101);
            // "as of the start of slot s" for the trade's own slot and for later ones
            for s in [slot, slot + 1, slot + 2, slot + 50, slot + 101, slot + 300] {
                let pre: Vec<&(u64, bool, u64, u64)> = raw.iter().filter(|r| r.0 < s).collect();
                let win = |w: u64| pre.iter().filter(move |r| r.0 >= s.saturating_sub(w));
                assert_eq!(t.last_trade(s), pre.last().map(|r| r.0), "last trade before {s}");
                assert_eq!(t.curve_start(s), pre.last().map_or(V_START, |r| r.3), "curve at the start of {s}");
                assert_eq!(t.last_big(s), pre.iter().rev().find(|r| r.1 && r.2 >= 3 * S / 2).map(|r| r.0), "last big buy before {s}");
                for w in [1u64, 3, 10, 100] {
                    assert_eq!(t.bought(s, w), win(w).filter(|r| r.1).map(|r| r.2).sum::<u64>(), "bought({s}, {w})");
                    assert_eq!(t.sold(s, w), win(w).filter(|r| !r.1).map(|r| r.2).sum::<u64>());
                    assert_eq!(t.n_buys(s, w) as usize, win(w).filter(|r| r.1).count());
                    assert_eq!(t.n_sells(s, w) as usize, win(w).filter(|r| !r.1).count());
                    let hl = win(w).fold(None, |a: Option<(u64, u64)>, r| Some(a.map_or((r.3, r.3), |(h, l)| (h.max(r.3), l.min(r.3)))));
                    assert_eq!(t.hi_lo(s, w), hl);
                }
            }
        }
        assert!(raw.len() > 100);
    }

    /// what is followed: a token from its create to max_age; the recent list; the sweep
    #[test]
    fn follow_recent_and_sweep() {
        let mut tr = Tracker::new(cfg());
        let (a, b, c) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        assert!(!tr.trade(&a, 1000, true, S, 31 * S, 1), "never seen created");
        tr.create(a, 1000, [9; 32]); tr.create(b, 1001, [9; 32]); tr.create(a, 1005, [8; 32]);
        assert_eq!((tr.toks[&a].s0, tr.toks[&a].creator, tr.toks[&a].curve_start(1001), tr.toks[&a].last_trade(1001)), (1000, [9; 32], V_START, None), "the first create counts");
        for (m, s) in [(a, 1002), (b, 1002), (a, 1002), (a, 1003), (b, 1005)] { assert!(tr.trade(&m, s, true, S, 31 * S, 1)); }
        let mut v = Vec::new();
        tr.recent(1004, 3, &mut v);
        assert_eq!(v, vec![a, b], "slots 1001..1003: both, each once");
        tr.recent(1006, 3, &mut v);
        assert_eq!(v, vec![a, b]);
        tr.recent(1007, 3, &mut v);
        assert_eq!(v, vec![b], "a's last trade (1003) is 4 slots back");
        tr.recent(1009, 3, &mut v);
        assert!(v.is_empty());
        // past max_age: not followed any more; the sweep drops it
        assert!(tr.trade(&a, 1412, true, S, 40 * S, 1) && !tr.trade(&a, 1413, true, S, 41 * S, 1));
        assert_eq!((tr.n_unknown, tr.n_old), (1, 1));
        tr.create(c, 1400, [9; 32]);
        let mut gone = Vec::new();
        assert_eq!(tr.sweep(1414, |m| gone.push(*m)), 2);
        assert_eq!((tr.toks.len(), tr.toks.contains_key(&c)), (1, true));
        assert_eq!(tr.sweep(1420, |_| {}), 0, "every 64 slots");
    }

    /// dip57 trade_any: in-order trades are `trade` exactly; a late one lands in its own slot's bucket and moves neither the newest
    /// slot nor the curve after the last trade
    #[test]
    fn late_trades_land_in_their_slot() {
        let (mut a, mut b) = (Tracker::new(cfg()), Tracker::new(cfg()));
        let m = [7u8; 32];
        a.create(m, 1000, [1; 32]); b.create(m, 1000, [1; 32]);
        for (s, buy, sol, v) in [(1001u64, true, S, 31 * S), (1003, false, S / 2, 30 * S + S / 2), (1003, true, 2 * S, 32 * S + S / 2), (1007, true, S, 33 * S)] {
            assert!(a.trade(&m, s, buy, sol, v, 9));
            assert_eq!(b.trade_any(&m, s, buy, sol, v, 9), (true, false));
        }
        let (ta, tb) = (&a.toks[&m], &b.toks[&m]);
        assert_eq!(ta.ring_rev().copied().collect::<Vec<_>>(), tb.ring_rev().copied().collect::<Vec<_>>(), "in order: the same buckets");
        assert_eq!(ta.ring_rev().map(|x| x.slot).collect::<Vec<_>>(), vec![1007, 1003, 1001], "newest first");
        // a late sell of slot 1003 (bucket there) and a late buy of slot 1005 (no bucket yet)
        assert_eq!(b.trade_any(&m, 1003, false, S / 4, 29 * S, 9), (true, true));
        assert_eq!(b.trade_any(&m, 1005, true, S / 8, 34 * S, 9), (true, true));
        let t = &b.toks[&m];
        assert_eq!((t.newest(), t.v, t.curve_start(1008)), (1007, 33 * S, 33 * S), "the newest slot and the last curve stay");
        assert_eq!(t.ring_rev().map(|x| x.slot).collect::<Vec<_>>(), vec![1007, 1005, 1003, 1001]);
        assert_eq!((t.sold(1008, 5), t.n_sells(1008, 5), t.bought(1008, 3), t.hi_lo(1004, 1)), (S / 2 + S / 4, 2, S + S / 8, Some((32 * S + S / 2, 29 * S))));
        // past the window / past max_age: counted, not added
        assert!(b.trade(&m, 1200, true, S, 35 * S, 9));
        assert_eq!(b.trade_any(&m, 1050, true, S, 35 * S, 9), (true, true));
        assert_eq!(b.toks[&m].bought(1201, 100), S, "older than the window: no bucket");
    }
}
