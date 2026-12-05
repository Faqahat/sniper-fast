// ===================================================================================================================
// dip52 tests: PRE-DL7 v1 (src/predl7.rs = the frozen rule; ps52_predl7.rs = the engine's arm kind "predl7"). Declared inside pslive.rs.
//   the rule:   the list (qualifying / not, minn, minrate, the K window, the last N, the 300-slot age cut, >= 90% out), the arm
//               conditions near their thresholds, the limit maths (floor / reference / midpoint, the try's min-out), the window's
//               close rules, the dump / partial dump / too-small dump, the paper, the cap, another holder re-arming a token
//   the engine: the flags (known to check_flags), the control key (off | log | live, the unguarded interlock, bad values), LOG sends
//               nothing and writes the arm / result records, LIVE = a window on the existing machinery with the rule's limit, size,
//               k, 1-slot exit, cap, the global safeties and T2's priority, off = dip51b (the goldens)
// ===================================================================================================================
use super::*;
use super::ps52_predl7::*;
use arbx::dip::{CreateEvent, TradeEvent};
use arbx::predl7 as p7;

const USER: Pk = [0x5Au8; 32];
const CREATOR: Pk = [0xC1u8; 32];
const S: u64 = 1_000_000_000;
const SOL: f64 = 1e9;
fn w(k: u8) -> Pk { let mut x = [k; 32]; x[31] = 0x52; x }
fn mint(k: u8) -> Pk { [k; 32] }
fn pre_w(i: u8) -> Pk { let mut x = [0x90u8.wrapping_add(i); 32]; x[30] = 0x77; x }

// ---- the rule on a small curve simulator (f64, the rule's own constant product) ------------------------------------------

struct Sim { c: p7::Core, v: std::collections::HashMap<u8, f64>, evs: Vec<p7::Ev> }
impl Sim {
    fn new() -> Sim { Sim::with(p7::Params::V1) }
    fn with(p: p7::Params) -> Sim { Sim { c: p7::Core::new(p, vec![0.69, 2.0]), v: Default::default(), evs: Vec::new() } }
    fn create(&mut self, k: u8, slot: u64) { self.c.create(mint(k), slot, CREATOR); self.v.insert(k, 30.0 * SOL); }
    /// a wallet with `fast` buys it left within 3 slots and `slow` buys it never left, long ago (slots 100..)
    fn hist(&mut self, u: Pk, fast: u32, slow: u32) {
        for i in 0..fast + slow { self.c.hist.add(u, 100 + i as u64, 2.5 * SOL, (i < fast).then_some(3), i as u64 + 1); }
    }
    fn tr(&mut self, k: u8, s: u64, i: u32, user: Pk, buy: bool, sol: f64, tok: f64, plain: bool) {
        self.c.clock(s);
        let vsol = self.v[&k];
        self.c.trade(&p7::Tr { s, i, bt: 1_700_000_000 + s, mint: mint(k), user, buy, sol, tok, vsol, plain, sig: p7::Sig::Text("sig") });
        self.evs.extend(self.c.take());
    }
    /// a buy of `sol` SOL -> the tokens it got
    fn buy(&mut self, k: u8, s: u64, i: u32, user: Pk, sol: f64, plain: bool) -> f64 {
        let v = self.v[&k];
        let tok = p7::K / v - p7::K / (v + sol * SOL);
        self.v.insert(k, v + sol * SOL);
        self.tr(k, s, i, user, true, sol * SOL, tok, plain);
        tok
    }
    fn sell(&mut self, k: u8, s: u64, i: u32, user: Pk, tok: f64) -> f64 {
        let v = self.v[&k];
        let nv = p7::K / (p7::K / v + tok);
        self.v.insert(k, nv);
        self.tr(k, s, i, user, false, v - nv, tok, true);
        v - nv
    }
    /// the clock to `s` (every slot: the sweep runs on the multiples of 8)
    fn to(&mut self, s: u64) { for x in self.c.cur_slot + 1..=s { self.c.clock(x); } self.evs.extend(self.c.take()); }
    fn arms(&self) -> Vec<(Pk, p7::ArmInfo)> { self.evs.iter().filter_map(|e| match e { p7::Ev::Arm { holder, a, .. } => Some((*holder, a.clone())), _ => None }).collect() }
    fn results(&self) -> Vec<p7::Res> { self.evs.iter().filter_map(|e| match e { p7::Ev::Result(r) => Some((**r).clone()), _ => None }).collect() }
    /// token `k` created at `s0`, others buy `pre` SOL in the next slot, then listed holder `h` buys `sol` at `s0 + age`
    fn setup(&mut self, k: u8, s0: u64, pre: f64, h: Pk, sol: f64, age: u64) -> f64 {
        self.create(k, s0);
        // 1 SOL buys by different wallets (under the 1.5 SOL watch size: none of them is ever looked at)
        let mut left = pre;
        let mut i = 0u8;
        while left > 1e-9 { let x = left.min(1.0); self.buy(k, s0 + 1, 1 + i as u32, pre_w(i), x, true); left -= x; i += 1; }
        self.buy(k, s0 + age, 10, h, sol, true)
    }
}

/// THE LIST: >= minn closed buys, >= minrate of the last N out within K slots; a buy inside the K window of the arming buy is not counted
#[test]
fn dip52_list_rule() {
    let p = p7::Params::V1;
    let mut h = p7::Hist::default();
    let (a, b, c, d, e) = (w(1), w(2), w(3), w(4), w(5));
    // minn 2: one fast exit is not enough, two are
    h.add(a, 100, 2e9, Some(3), 1);
    assert_eq!(h.listed(&a, 1000, &p), (false, 1, None));
    h.add(a, 110, 2e9, Some(10), 2);
    assert_eq!(h.listed(&a, 1000, &p), (true, 2, Some(1.0)), "out == K (10 slots) counts");
    // 11 slots is too slow; never out is too
    h.add(b, 100, 2e9, Some(11), 1); h.add(b, 110, 2e9, None, 2);
    assert_eq!(h.listed(&b, 1000, &p), (false, 2, Some(0.0)));
    // minrate 0.7: 7 of 10 lists, 6 of 10 does not
    for i in 0..10u64 { h.add(c, 100 + i, 2e9, (i < 7).then_some(2), i); h.add(d, 100 + i, 2e9, (i < 6).then_some(2), i); }
    assert_eq!(h.listed(&c, 1000, &p), (true, 10, Some(0.7)));
    assert_eq!(h.listed(&d, 1000, &p), (false, 10, Some(0.6)));
    // the last N = 20 only: 5 slow then 20 fast lists (n 20); 20 fast then 20 slow does not
    for i in 0..25u64 { h.add(e, 100 + i, 2e9, (i >= 5).then_some(1), i); }
    assert_eq!(h.listed(&e, 1000, &p), (true, 20, Some(1.0)));
    let f = w(6);
    for i in 0..40u64 { h.add(f, 100 + i, 2e9, (i < 20).then_some(1), i); }
    assert_eq!(h.listed(&f, 1000, &p), (false, 20, Some(0.0)));
    // the K window: a buy at s - K is not closed yet for an arming buy at s (needs slot < s - K)
    let g = w(7);
    h.add(g, 500, 2e9, Some(1), 1); h.add(g, 990, 2e9, Some(1), 2);
    assert_eq!(h.listed(&g, 1000, &p).1, 1, "the buy at 990 = 1000 - K is inside the window");
    assert_eq!(h.listed(&g, 1001, &p), (true, 2, Some(1.0)), "at 1001 it is closed (990 < 991)");
    // an unknown wallet
    assert_eq!(h.listed(&w(9), 1000, &p), (false, 0, None));
    assert_eq!(h.listed_now(&p), 4, "a, c, e, g");
}

/// the list from trades: plain buys >= 2 SOL in tokens <= 300 slots old, never the creator's; out = the first slot the wallet holds
/// <= 10% of what it held after the buy
#[test]
fn dip52_list_from_trades() {
    let mut s = Sim::new();
    let u = w(0x11);
    s.create(1, 1000);
    // a 2.5 SOL plain buy at age 5, 95% sold 6 slots later -> out 6
    let t = s.buy(1, 1005, 1, u, 2.5, true);
    s.sell(1, 1011, 1, u, t * 0.95);
    assert_eq!(s.c.hist.w[&u].len(), 1);
    assert_eq!(s.c.hist.w[&u][0].out, Some(6));
    // 85% sold is not out; the rest later sets it then
    s.create(2, 1000);
    let t = s.buy(2, 1020, 1, u, 2.0, true);
    s.sell(2, 1022, 1, u, t * 0.85);
    assert_eq!(s.c.hist.w[&u][1].out, None, "85% sold: not yet out");
    s.sell(2, 1040, 1, u, t * 0.10);
    assert_eq!(s.c.hist.w[&u][1].out, Some(20), "95% sold at +20 slots");
    // not listed material: 1.99 SOL, a non-plain buy, a token older than 300 slots, the creator
    s.create(3, 1000);
    s.buy(3, 1050, 1, u, 1.99, true);
    s.buy(3, 1051, 1, u, 2.5, false);
    s.buy(3, 1301, 1, u, 2.5, true);
    s.buy(3, 1052, 1, CREATOR, 2.5, true);
    assert_eq!(s.c.hist.w[&u].len(), 2, "none of the four is a record");
    assert!(!s.c.hist.w.contains_key(&CREATOR));
    // exactly 300 slots old still counts
    s.buy(3, 1300, 2, u, 2.5, true);
    assert_eq!(s.c.hist.w[&u].len(), 3);
    // a token never seen created is not followed
    s.c.trade(&p7::Tr { s: 1060, i: 1, bt: 0, mint: mint(9), user: u, buy: true, sol: 3e9, tok: 1e13, vsol: 33e9, plain: true, sig: p7::Sig::Text("x") });
    assert_eq!((s.c.hist.w[&u].len(), s.c.n_unknown), (3, 1));
    // the state file round trip, and a merge that adds nothing twice
    let j = s.c.hist.to_json(1300);
    let mut h2 = p7::Hist::default();
    assert_eq!(h2.merge_json(&j).unwrap(), (1, 3, 1300));
    assert_eq!(h2.merge_json(&j).unwrap(), (1, 0, 1300), "the same file again adds nothing");
    assert_eq!(h2.w[&u].iter().map(|r| (r.slot, r.out)).collect::<Vec<_>>(), vec![(1005, Some(6)), (1020, Some(20)), (1300, None)]);
    assert!(h2.merge_json(&serde_json::json!({"wallets": {}})).is_err(), "not a history file");
}

/// THE ARM near its thresholds: dump value >= 3 SOL, price drop >= 10%, age < 200, curve < 60 SOL, listed, a plain last buy, not the creator
#[test]
fn dip52_arm_thresholds() {
    let h = w(0x21);
    // 3.3 SOL at a curve of 35: value 3.3, drop 16.5% -> armed on its own buy
    let mut s = Sim::new(); s.hist(h, 2, 0);
    let tok = s.setup(1, 1000, 5.0, h, 3.3, 10);
    let a = s.arms();
    assert_eq!(a.len(), 1);
    let ar = &a[0].1;
    assert_eq!((a[0].0, ar.arm_s, ar.age, ar.n, ar.rate, ar.close), (h, 1010, 10, 2, Some(1.0), 1030));
    assert!((ar.val - 3.3).abs() < 1e-6 && (ar.drop - (1.0 - (35.0f64 / 38.3).powi(2))).abs() < 1e-9 && (ar.bal - tok).abs() < 1.0, "{ar:?}");
    assert!((ar.floor - 35.0 * SOL).abs() < 10.0 && (ar.lim - ((38.3f64.powi(2) + 35.0f64.powi(2)) / 2.0).sqrt()).abs() < 1e-6, "the limit: the midpoint of floor and curve in price terms");
    // 2.999 SOL: no arm; once others lift the price its dump is worth >= 3 SOL: armed then, on the arming buy's own list test
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 5.0, h, 2.999, 10);
    assert!(s.arms().is_empty(), "2.999 SOL of dump value does not arm");
    s.buy(1, 1012, 1, w(0xE1), 1.0, true);
    let a = s.arms();
    assert_eq!((a.len(), a[0].1.arm_s, a[0].1.lb.0), (1, 1012, 1010), "armed when the position qualifies, by another wallet's trade");
    assert!(a[0].1.val >= 3.0);
    // 3.001 SOL arms at once
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 5.0, h, 3.001, 10);
    assert_eq!(s.arms().len(), 1);
    // the drop: 3.01 SOL at a curve of 56.5 is a 9.9% drop (no arm), at 50 an 11% drop (arm)
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 26.5, h, 3.01, 10);
    assert!(s.arms().is_empty() && s.c.n_refused == 0, "drop 9.86% < 10%: not eligible (and not refused for good)");
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 20.0, h, 3.01, 10);
    assert_eq!(s.arms().len(), 1, "drop 11%");
    // the curve: at >= 60 SOL the holder is refused for good (even when the price comes back under 60)
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 24.0, h, 6.5, 10);
    assert!(s.arms().is_empty());
    assert_eq!(s.c.n_refused, 1);
    let t = s.buy(1, 1011, 1, w(0xE2), 0.5, true); s.sell(1, 1012, 1, w(0xE2), t); s.sell(1, 1013, 1, pre_w(0), 2e13);
    assert!(s.v[&1] < 60.0 * SOL, "back under 60 SOL");
    assert!(s.arms().is_empty(), "refused once = never armed on this token");
    // the age: 199 arms, 200 does not
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 5.0, h, 3.3, 199);
    assert_eq!(s.arms().len(), 1);
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 5.0, h, 3.3, 200);
    assert!(s.arms().is_empty());
    // not listed (one closed buy; a 50% exit rate): refused
    for (fast, slow) in [(1, 0), (1, 1), (0, 0)] {
        let mut s = Sim::new(); s.hist(h, fast, slow);
        s.setup(1, 1000, 5.0, h, 3.3, 10);
        assert!(s.arms().is_empty(), "{fast}/{slow}");
        assert_eq!(s.c.n_refused, 1);
    }
    // the last buy was not plain (bought through someone else's tx): refused
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.create(1, 1000); s.buy(1, 1001, 1, w(0xE0), 5.0, true);
    s.buy(1, 1010, 10, h, 3.3, false);
    assert!(s.arms().is_empty());
    // the creator is never watched
    let mut s = Sim::new(); s.hist(CREATOR, 5, 0);
    s.setup(1, 1000, 5.0, CREATOR, 3.3, 10);
    assert!(s.arms().is_empty() && s.c.n_refused == 0);
    // a buy under 1.5 SOL is not watched even when the position is big enough later
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.create(1, 1000);
    for i in 0..3 { s.buy(1, 1010 + i, 10, h, 1.4, true); }
    assert!(s.arms().is_empty(), "three 1.4 SOL buys: never watched");
}

/// THE LIMIT: floor, reference, the midpoint in price terms; the paper's fill test; the live try's min-out is that same test on chain
#[test]
fn dip52_limit_maths() {
    let p = p7::Params::V1;
    // a holder of the tokens between a curve of 36 and 40 SOL: its full dump takes the curve from 40 back to 36
    let bal = p7::K / 36e9 - p7::K / 40e9;
    assert!((p7::floor_of(40e9, bal) - 36e9).abs() < 10.0);
    let (val, drop) = p7::dump_of(40e9, bal);
    assert!((val - 4e9).abs() < 10.0 && (drop - (1.0 - 0.81)).abs() < 1e-9);
    // price ~ curve^2: the limit is the mean of the two prices, i.e. curve sqrt((36^2 + 40^2) / 2) = 38.0526 SOL
    let l2 = p7::limit_sq(40e9, 36e9, p.f);
    assert!((l2.sqrt() / 1e9 - 38.05259).abs() < 1e-4);
    assert!((l2 / p7::K - 0.5 * (40e9f64.powi(2) + 36e9f64.powi(2)) / p7::K).abs() < 1e-12, "limit price = floor price + 0.5 x (reference price - floor price)");
    // the fill test is on the price AFTER our buy: 0.69 SOL puts 0.6815 SOL in; the curve before it must be <= 37.371 SOL
    let net = p7::net_of(0.69);
    assert!((net - 0.69e9 / 1.0125).abs() < 1.0);
    let edge = l2.sqrt() - net;
    assert!(p7::fills(edge - 1e3, net, 40e9, 36e9, p.f) && !p7::fills(edge + 1e3, net, 40e9, 36e9, p.f));
    assert!(!p7::fills(40e9, net, 40e9, 36e9, p.f), "no fill before the dump");
    assert!(p7::fills(36e9, net, 40e9, 36e9, p.f), "a fill at the floor");
    // the live try: min tokens out = what the buy gets at exactly that edge, so pump fills it iff the curve is at or under the edge
    let (spend, fr) = (690_000_000u64, 0.0125);
    let (vsol, vtok) = (40_000_000_000u64, (p7::K / 40e9) as u64);
    let (min_out, lim, vl) = p7::try_limit(40e9, vsol as f64 * vtok as f64, bal, spend, fr, &p).unwrap();
    assert!((vl as f64 - edge).abs() < 1e3, "{vl} vs {edge}");
    assert!((lim - (vl as f64).powi(2) / p7::K).abs() / lim < 1e-9, "lim = the pre-buy price at the edge");
    let out_at = |v: f64| pl::buy_out(v as u64, (p7::K / v) as u64, spend, fr);
    assert!(out_at(edge - 1e6) >= min_out, "a curve 0.001 SOL under the edge fills");
    assert!(out_at(edge + 1e6) < min_out, "a curve 0.001 SOL over the edge fails pump's min-out check");
    assert!(out_at(40e9) < min_out && out_at(36e9) > min_out);
    // a bigger size needs a deeper curve (the limit is on the price after OUR buy)
    let (_, _, vl2) = p7::try_limit(40e9, vsol as f64 * vtok as f64, bal, 2_000_000_000, fr, &p).unwrap();
    assert!(vl2 < vl);
    // a dump worth less than 2 SOL now: no try; no state: no try
    let small = p7::K / 38.1e9 - p7::K / 40e9;
    assert_eq!(p7::try_limit(40e9, p7::K, small, spend, fr, &p), Err("predl7_dump_small"));
    assert_eq!(p7::try_limit(0.0, p7::K, bal, spend, fr, &p), Err("predl7_no_state"));
    // the sender's wrapper: the cap withholds the try
    let cap = Arc::new(AtomicBool::new(false));
    let x = Pd7W { ref_vsol: 40e9, bal, cap: cap.clone(), hold: None, grp: Default::default(), rv: Default::default(), var: 0, m: None, h: None };
    assert_eq!(ps52_predl7::att_limit(&x, vsol, vtok, spend, fr).unwrap().0, min_out);
    cap.store(true, Ordering::Relaxed);
    assert_eq!(ps52_predl7::att_limit(&x, vsol, vtok, spend, fr), Err("predl7_cap"));
}

/// THE WINDOW closes 20 slots after the arm, or 12 after the position stops qualifying, whichever is first
#[test]
fn dip52_window_close_rules() {
    let h = w(0x31);
    // no dump: the last slot is arm + 20 (21 armed slots)
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.setup(1, 1000, 5.0, h, 3.3, 10);
    s.to(1030);
    assert!(s.results().is_empty(), "still armed in its last slot");
    s.to(1040);
    let r = s.results();
    assert_eq!((r.len(), r[0].result, r[0].last, r[0].armed_slots()), (1, "no_dump", 1030, 21));
    // the position stops qualifying at +3 (others sell: its dump is worth < 3 SOL): the last slot is +3 +12
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.create(1, 1000);
    let t0 = s.buy(1, 1001, 1, w(0xE0), 5.0, true);
    s.buy(1, 1010, 10, h, 3.05, true);
    s.sell(1, 1013, 1, w(0xE0), t0);
    let win: Vec<u64> = s.evs.iter().filter_map(|e| match e { p7::Ev::Window { close, .. } => Some(*close), _ => None }).collect();
    assert_eq!(win, vec![1025], "inel at 1013 -> the window's last slot 1025");
    s.buy(1, 1025, 1, w(0xE3), 0.01, true);
    assert!(s.results().is_empty(), "a trade in the last slot: still open");
    s.buy(1, 1026, 1, w(0xE3), 0.01, true);
    let r = s.results();
    assert_eq!((r[0].result, r[0].last, r[0].armed_slots()), ("no_dump", 1025, 16), "closed by the first trade past it");
    // it stops qualifying late (+15): arm + 20 still caps it
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.create(1, 1000);
    let t0 = s.buy(1, 1001, 1, w(0xE0), 5.0, true);
    s.buy(1, 1010, 10, h, 3.05, true);
    s.sell(1, 1025, 1, w(0xE0), t0);
    assert_eq!(s.evs.iter().filter_map(|e| match e { p7::Ev::Window { close, .. } => Some(*close), _ => None }).collect::<Vec<_>>(), vec![1030]);
    // qualifying again does not reopen the grace clock (the first time counts)
    s.buy(1, 1026, 1, w(0xE0), 5.0, true);
    s.to(1048);
    assert_eq!(s.results()[0].last, 1030);
    // a holder arms once per token
    assert_eq!(s.arms().len(), 1);
}

/// THE BUY trigger: the holder at <= 50% of its balance before its first sell; pieces; a remaining dump under 2 SOL is too small
#[test]
fn dip52_dump_trigger() {
    let h = w(0x41);
    let dumped = |s: &Sim| s.evs.iter().filter_map(|e| match e { p7::Ev::Dumped { slot, ok, .. } => Some((*slot, *ok)), _ => None }).collect::<Vec<_>>();
    // one sell of 60%: the trigger, on the curve at the start of the slot and its whole balance then
    let mut s = Sim::new(); s.hist(h, 2, 0);
    let tok = s.setup(1, 1000, 5.0, h, 4.0, 10);
    s.sell(1, 1013, 7, h, tok * 0.6);
    assert_eq!(dumped(&s), vec![(1013, true)]);
    s.to(1024);
    let r = s.results();
    let d = r[0].dump.as_ref().unwrap();
    assert_eq!((r[0].result, r[0].last, d.sd, d.id), ("dump", 1013, 1013, 7));
    assert!((d.reference - 39e9).abs() < 10.0 && (d.floor - 35e9).abs() < 10.0 && (d.bp - tok).abs() < 1.0 && (d.bal - tok * 0.4).abs() < 1.0, "{d:?}");
    // 49% sold: no trigger (a first-sell event only); 2 slots later 2% more: the trigger, floor from its balance at THAT slot's start
    let mut s = Sim::new(); s.hist(h, 2, 0);
    let tok = s.setup(1, 1000, 5.0, h, 6.0, 10);
    s.sell(1, 1013, 7, h, tok * 0.49);
    assert!(dumped(&s).is_empty());
    assert!(s.evs.iter().any(|e| matches!(e, p7::Ev::FirstSell { bp, .. } if (*bp - tok).abs() < 1.0)));
    let v_mid = s.v[&1];
    s.sell(1, 1015, 3, h, tok * 0.02);
    assert_eq!(dumped(&s), vec![(1015, true)]);
    s.to(1024);
    let d = s.results()[0].dump.clone().unwrap();
    assert!((d.reference - v_mid).abs() < 10.0, "the reference = the curve at the start of the dump slot");
    assert!((d.floor - 35e9).abs() < 100.0, "the floor = after its whole remaining balance (51% at the slot's start)");
    // exactly 50% left is the trigger (<=)
    let mut s = Sim::new(); s.hist(h, 2, 0);
    let tok = s.setup(1, 1000, 5.0, h, 4.0, 10);
    s.sell(1, 1013, 7, h, tok * 0.5);
    assert_eq!(dumped(&s), vec![(1013, true)]);
    // pieces: 45% in one slot, the rest the next slot: what is left then (55% of a 3.3 SOL dump) is worth < 2 SOL: too small, no paper
    let mut s = Sim::new(); s.hist(h, 2, 0);
    let tok = s.setup(1, 1000, 5.0, h, 3.3, 10);
    s.sell(1, 1013, 7, h, tok * 0.45);
    s.sell(1, 1014, 2, h, tok * 0.55);
    assert_eq!(dumped(&s), vec![(1014, false)]);
    let r = s.results();
    assert_eq!((r.len(), r[0].result, r[0].last, r[0].cells.len()), (1, "dump_too_small", 1014, 0));
    // a sell after the window closed is nothing
    let mut s = Sim::new(); s.hist(h, 2, 0);
    let tok = s.setup(1, 1000, 5.0, h, 4.0, 10);
    s.sell(1, 1031, 7, h, tok);
    assert!(dumped(&s).is_empty());
    assert_eq!(s.results()[0].result, "no_dump");
}

/// THE PAPER: our buy `row` positions behind the dump with every other trade left on the tape, the exit one slot later, the cap
#[test]
fn dip52_paper_and_cap() {
    let (h, h2) = (w(0x51), w(0x52));
    let mut s = Sim::new(); s.hist(h, 2, 0); s.hist(h2, 2, 0);
    let tok = s.setup(1, 1000, 5.0, h, 4.0, 10);
    // the whole dump in one sell at (1013, 7); a follower buys 1 SOL at (1013, 20); nothing else
    s.sell(1, 1013, 7, h, tok);
    s.buy(1, 1013, 20, w(0xF1), 1.0, true);
    s.to(1024);
    let r = s.results();
    assert_eq!(r.len(), 1);
    let cell = |r: &p7::Res, row: i32, size: f64| r.cells.iter().find(|c| c.row == row && c.size == size).cloned().unwrap();
    assert_eq!(r[0].cells.len(), 14, "7 rows x 2 sizes");
    // rows 5 and 10 stand before the follower (positions 12, 17 < 20): bought at the floor, sold after its 1 SOL
    let c = cell(&r[0], 10, 0.69);
    assert!(c.fill && c.place == 1 && c.followers == 1 && (c.followers_sol - 1.0).abs() < 1e-9 && c.fs == 1013 && (c.vs0 - 35e9).abs() < 10.0, "{c:?}");
    let net = p7::net_of(0.69);
    let tk = p7::K / 35e9 - p7::K / (35e9 + net);
    let pnl = |fol: f64| { let vs = 35e9 + net + fol * 1e9; let out = vs - p7::K / (p7::K / vs + tk); (((out * (1.0 - p7::FEE) - 0.69e9 - p7::TXFEE) / 1e9) * 1e5).round() / 1e5 };
    assert_eq!(c.pnl, [pnl(1.0), pnl(0.8), pnl(0.6)]);
    assert!(c.pnl[0] > 0.0 && c.pnl[0] > c.pnl[1] && c.pnl[1] > c.pnl[2]);
    // row 20 and later stand behind the follower: place 2, bought 1 SOL higher, nobody after: a loss of the fees
    let c = cell(&r[0], 20, 0.69);
    assert!(c.fill && c.place == 2 && c.followers == 0 && (c.vs0 - 36e9).abs() < 10.0 && c.pnl[0] < 0.0 && c.pnl[0] == c.pnl[2], "{c:?}");
    // 2 SOL: its limit needs a deeper curve than 0.69's; at the floor it still fills
    assert!(cell(&r[0], 5, 2.0).fill);
    // the engine's record: the dump crossed the limit, the fill slot / exit slot, the reference and floor
    let j = r[0].engine_json(0.69, 0.5);
    assert_eq!((j["result"].as_str(), j["dump"]["crossed"].as_bool(), j["dump"]["holder_left"].as_f64(), j["fills"]["10|0.69"]["slot"].as_u64(), j["fills"]["10|0.69"]["exit_slot"].as_u64()),
        (Some("dump"), Some(true), Some(0.0), Some(1013), Some(1014)));
    assert!((j["dump"]["ref"].as_f64().unwrap() - 39.0).abs() < 1e-6 && (j["dump"]["floor"].as_f64().unwrap() - 35.0).abs() < 1e-6 && (j["fills"]["10|0.69"]["curve_pre"].as_f64().unwrap() - 35.0).abs() < 1e-6);
    // the shadow's record format (the parity compare reads these keys)
    let sj = r[0].shadow_json();
    for k in ["mint", "watched", "arm_slot", "arm_bt", "age", "exp_drop", "dump_value", "curve", "limit_curve", "list", "buy", "armed_slots", "last_slot", "dump", "result", "fills"] { assert!(sj.get(k).is_some(), "{k}"); }
    assert!(sj["fills"].get("-1|2.0").is_some() && sj["fills"].get("5|0.69").is_some());

    // THE CAP: two holders' dumps in the same slot on two tokens: the first fills, the second is "position_open" on the same row / size;
    // a dump after the first exit (fill slot + 1) fills again
    let mut s = Sim::new(); s.hist(h, 2, 0); s.hist(h2, 2, 0);
    let t1 = s.setup(1, 1000, 5.0, h, 4.0, 10);
    let t2 = s.setup(2, 1000, 5.0, h2, 4.0, 10);
    s.sell(1, 1013, 7, h, t1);
    s.sell(2, 1013, 9, h2, t2);
    s.to(1024);
    let r = s.results();
    assert_eq!(r.len(), 2);
    assert!(cell(&r[0], 10, 0.69).fill);
    let c = cell(&r[1], 10, 0.69);
    assert_eq!((c.fill, c.why), (false, "position_open"));
    assert_eq!((cell(&r[1], -1, 0.69).fill, cell(&r[1], -1, 0.69).why), (false, "position_open"), "the next-slot row of the second waits for the first's next-slot exit too");
    let h3 = w(0x53); s.hist(h3, 2, 0);
    let t3 = s.setup(3, 1020, 5.0, h3, 4.0, 10);
    s.sell(3, 1032, 7, h3, t3);
    s.to(1048);
    assert!(cell(&s.results()[2], 10, 0.69).fill, "the cap is free again one slot after the fill");

    // RE-ARM: after holder 1's window another listed holder of the same token arms; holder 1 never arms again on it
    let mut s = Sim::new(); s.hist(h, 2, 0); s.hist(h2, 2, 0);
    let t1 = s.setup(1, 1000, 5.0, h, 4.0, 10);
    s.sell(1, 1013, 7, h, t1);
    s.buy(1, 1015, 1, h2, 4.0, true);
    s.buy(1, 1016, 1, h, 4.0, true);
    let a = s.arms();
    assert_eq!(a.iter().map(|x| (x.0, x.1.arm_s)).collect::<Vec<_>>(), vec![(h, 1010), (h2, 1015)]);

    // the limit met while the holder still holds everything (others sell into the slot): the result says so ("xcross")
    let mut s = Sim::new(); s.hist(h, 2, 0);
    s.create(1, 1000);
    let t0 = s.buy(1, 1001, 1, w(0xE0), 5.0, true);
    s.buy(1, 1010, 10, h, 4.0, true);
    s.sell(1, 1012, 4, w(0xE0), t0 * 0.7);
    s.to(1040);
    let r = s.results();
    let x = r[0].xcross.expect("the price limit was met by another seller");
    assert_eq!((x.0, x.1, x.2, x.3), (1012, 4, w(0xE0), 1.0));
    assert_eq!(r[0].result, "no_dump", "the rule itself did not buy: the holder never sold");
}

// ---- the engine ----------------------------------------------------------------------------------------------------------

fn args(extra: &[&str]) -> Vec<String> {
    let mut a: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live", "--presend-live-routes", "default=helius-ps", "--presend-live-max-fills", "100",
        "--presend-live-fee-budget-sol", "0.1", "--presend-live-size-sol", "0.35"].iter().map(|s| s.to_string()).collect();
    a.extend(extra.iter().map(|s| s.to_string()));
    a
}
fn cfg_p(extra: &[&str], ps: arbx::presend::Params) -> Result<Option<Cfg>> { Cfg::from_argv(&args(extra), &ps, true, 1_000_000_000) }
/// T2 at 12% of supply: the tests' 3.3 SOL holders (7.6%) are no T2 trigger unless a test wants one (`T2_85`)
fn cfg(extra: &[&str]) -> Result<Option<Cfg>> { cfg_p(extra, arbx::presend::Params { whale_pct: 12.0, ..Default::default() }) }
fn t2_85() -> arbx::presend::Params { arbx::presend::Params { whale_pct: 8.5, ..Default::default() } }
const ON: [&str; 2] = ["--presend-live-predl7", "on"];
const UNG: [&str; 4] = ["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on"];

/// the flags: off by default, the defaults, the ranges, the children need the parent, all known to the start-up flag check
#[test]
fn dip52_flags() {
    let c = cfg(&[]).unwrap().unwrap();
    assert_eq!(c.pd7, Pd7Cfg::off());
    assert!(c.json().get("predl7").is_none(), "no flag: the run_start record has no predl7 part");
    let c = cfg(&ON).unwrap().unwrap();
    assert_eq!(c.pd7, Pd7Cfg { on: true, size: 350_000_000, k: 11, state: None, preload: None, unguarded: false, exit_slots: None }, "size = --presend-live-size-sol, k = 11 (the rule's cost model)");
    assert_eq!(c.json()["predl7"]["rule"]["wmax"], 20);
    let c = cfg(&["--presend-live-predl7", "on", "--presend-live-predl7-size-sol", "0.69", "--presend-live-predl7-k", "15", "--presend-live-predl7-state", "/x/s.json", "--presend-live-predl7-preload", "/x/p.json"]).unwrap().unwrap();
    assert_eq!(c.pd7, Pd7Cfg { on: true, size: 690_000_000, k: 15, state: Some("/x/s.json".into()), preload: Some("/x/p.json".into()), unguarded: false, exit_slots: None });
    assert_eq!(cfg(&["--presend-live-predl7", "off"]).unwrap().unwrap().pd7, Pd7Cfg::off());
    for bad in [vec!["--presend-live-predl7", "yes"], vec!["--presend-live-predl7"], vec!["--presend-live-predl7-k", "11"], vec!["--presend-live-predl7-size-sol", "0.5"],
        vec!["--presend-live-predl7", "off", "--presend-live-predl7-state", "/x"], vec!["--presend-live-predl7", "on", "--presend-live-predl7-k", "0"],
        vec!["--presend-live-predl7", "on", "--presend-live-predl7-k", "51"], vec!["--presend-live-predl7", "on", "--presend-live-predl7-k", "x"],
        vec!["--presend-live-predl7", "on", "--presend-live-predl7-size-sol", "0"], vec!["--presend-live-predl7", "on", "--presend-live-predl7-size-sol", "2.5"],
        vec!["--presend-live-predl7", "on", "--presend-live-predl7-size-sol", "1.5"], vec!["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "maybe"],
        vec!["--presend-live-predl7", "on", "--presend-live-predl7-state"]] {
        assert!(cfg(&bad).is_err(), "{bad:?} must be refused");
    }
    // without --presend-live every dip52 flag is refused
    let no_live: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live-predl7", "on"].iter().map(|s| s.to_string()).collect();
    assert!(Cfg::from_argv(&no_live, &arbx::presend::Params::default(), true, S).unwrap_err().to_string().contains("needs --presend-live"));
    // the start-up flag check knows every flag (r94: "unknown flag --presend-live-front" refused the start)
    let known = src_flags("\"");
    for f in D52FLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
    assert!(check_flags(&args(&["--presend-live-predl7", "on", "--presend-live-predl7-size-sol", "0.35", "--presend-live-predl7-k", "11", "--presend-live-predl7-state", "/root/dip/predl7_state_ams.json",
        "--presend-live-predl7-preload", "/root/dip/predl7_preload.json", "--presend-live-predl7-unguarded", "off"])).is_ok());
    assert!(check_flags(&args(&["--presend-live-predl", "on"])).is_err(), "a misspelled one is still refused");
}

/// the control key's parse and the unguarded interlock (pure)
#[test]
fn dip52_control_key_parse() {
    assert_eq!(ctl_parse(br#"{"whale": "live"}"#), Ok(None), "absent");
    assert_eq!(ctl_parse(br#"{"predl7": null}"#), Ok(None));
    assert_eq!(ctl_parse(br#"{"predl7": "off"}"#), Ok(Some(Mode::Off)));
    assert_eq!(ctl_parse(br#"{"predl7": "log", "x": 1}"#), Ok(Some(Mode::Log)));
    assert_eq!(ctl_parse(br#"{"predl7": "live"}"#), Ok(Some(Mode::Live)));
    assert!(ctl_parse(br#"{"predl7": "on"}"#).is_err() && ctl_parse(br#"{"predl7": true}"#).is_err() && ctl_parse(b"{").is_err() && ctl_parse(b"[]").is_err());
    assert_eq!(mode_allowed(Mode::Live, true), Ok(Mode::Live));
    assert_eq!(mode_allowed(Mode::Live, false), Ok(Mode::Live), "dip52b: live tries carry the holder check: no interlock");
    assert_eq!((mode_allowed(Mode::Log, false), mode_allowed(Mode::Off, false)), (Ok(Mode::Log), Ok(Mode::Off)));
}

struct Tk { mint: Pk, v: u64, t: u64, launch: Launch }
impl Tk {
    fn new(k: u8) -> Tk { let mint = [k; 32]; Tk { mint, v: 30 * S, t: 1_073_000_000_000_000, launch: snipe_build::launch_from_target(mint, CREATOR) } }
    fn buy(&mut self, user: Pk, sol: u64) -> TradeEvent {
        let q = (self.t as u128 * sol as u128 / (self.v + sol) as u128) as u64;
        self.v += sol; self.t -= q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: true, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn sell_tok(&mut self, user: Pk, q: u64) -> TradeEvent {
        let sol = (self.v as u128 * q as u128 / (self.t + q) as u128) as u64;
        self.v -= sol; self.t += q;
        TradeEvent { mint: self.mint, sol, tok: q, buy: false, user, vsol: self.v, vtok: self.t, fbps: 95, cbps: 30 }
    }
    fn create(&self) -> CreateEvent { CreateEvent { mint: self.mint, bonding_curve: self.launch.bonding_curve, user: CREATOR, creator: CREATOR } }
}

struct Ctx { p: PsLive, atx: crossbeam_channel::Sender<Att>, orx: crossbeam_channel::Receiver<Out>, launches: Vec<Launch>, recs: Vec<serde_json::Value>, lines: Vec<String>, cmds: Vec<Cmd>, nsig: u8,
    /// the wallets' true token balances, posted to the true-balance book as the feed would (only with --presend-live-tbal on)
    tb: std::collections::HashMap<(Pk, Pk), u64>, tb_skip: Vec<Pk> }
/// a wallet's token account in the tests (not an ATA: the book gives the real one)
fn tacct(owner: &Pk, mint: &Pk) -> Pk { let mut a = *owner; a[0] ^= 0xAC; a[1] = mint[0]; a }
impl Ctx {
    fn with(c: Cfg) -> Ctx { let (mut p, atx, orx) = PsLive::for_test(c, USER); if p.cfg.c43.tbal { p.d43_start(); } let mut x = Ctx { p, atx, orx, launches: Vec::new(), recs: Vec::new(), lines: Vec::new(), cmds: Vec::new(), nsig: 0, tb: Default::default(), tb_skip: Vec::new() }; x.pump(); x }
    fn new(extra: &[&str]) -> Ctx { Ctx::with(cfg(extra).unwrap().unwrap()) }
    fn pump(&mut self) {
        for o in self.orx.try_iter() { match o { Out::Rec(v) => self.recs.push(v), Out::Line(l) => self.lines.push(l) } }
        self.cmds.extend(self.p.take_cmds());
    }
    /// one executed tx; the fee payer is its first trade's wallet (a plain self-signed trade) unless `payer` says otherwise
    fn tx_as(&mut self, slot: u64, idx: u64, sig: [u8; 64], payer: Option<Pk>, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let payer = payer.or_else(|| trades.first().map(|t| t.user)).unwrap_or(CREATOR);
        if self.p.cfg.c43.tbal {
            let mut v = Vec::new();
            for t in &trades {
                let b = self.tb.entry((t.mint, t.user)).or_default();
                *b = if t.buy { *b + t.tok } else { b.saturating_sub(t.tok) };
                if !self.tb_skip.contains(&t.user) { v.push(arbx::feeds::TokBal { mint: t.mint, owner: t.user, acct: tacct(&t.user, &t.mint), amount: *b }); }
            }
            arbx::feeds::tbal_note(&sig, v);
        }
        let x = arbx::feeds::ExecInfo { index: idx, fee: 5_000, ok: true, trades, creates, mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot, t_rx: 1_700_000_000_000_000_000 + slot * 400_000_000 + idx, t_decoded: 0, executed: Some(true),
            tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
        let ls = self.launches.clone();
        self.p.on_arrival(&a, slot);
        self.p.on_exec(&a, &x, slot, move |m: &Pk| ls.iter().find(|l| l.mint == *m).cloned(), &|_| false, None);
        self.pump();
    }
    fn tx(&mut self, slot: u64, idx: u64, trades: Vec<TradeEvent>, creates: Vec<CreateEvent>) {
        let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&slot.to_be_bytes()); sig[8..16].copy_from_slice(&idx.to_be_bytes()); sig[16] = 0x52; sig[17] = trades.first().map_or(0, |t| t.mint[0]);
        self.tx_as(slot, idx, sig, None, trades, creates);
    }
    fn ev(&self, k: &str) -> Vec<serde_json::Value> { self.recs.iter().filter(|r| r["ev"] == k).cloned().collect() }
    fn pd(&mut self) -> &mut Pd7 { self.p.pd7.as_mut().expect("the rule is on") }
    /// `h` on the list: two buys it left within 3 slots, long ago
    fn list(&mut self, h: Pk) { for i in 0..2 { self.pd().core.hist.add(h, 100 + i, 2_500_000_000.0, Some(3), i + 1); } }
    fn mode(&mut self, m: Mode) { self.p.pd7_ctl_apply(Ok(Some(m)), "test"); self.pump(); }
    /// token `k` created at 1000 (a 0.3 SOL dev buy), 5 buyers of 1 SOL at 1001 (each ~2.9%: no T2 trigger), then `h` buys `sol` at 1000 + age
    fn token(&mut self, k: u8, h: Pk, sol: u64, age: u64) -> (Tk, u64) {
        let mut tk = Tk::new(k);
        self.launches.push(tk.launch.clone());
        let dev = tk.buy(CREATOR, 3 * S / 10);
        self.tx(1000, 1, vec![dev], vec![tk.create()]);
        for i in 0..5u8 { let e = tk.buy(w(0xE0 + i), S); self.tx(1001, 2 + i as u64, vec![e], vec![]); }
        let e = tk.buy(h, sol);
        let tok = e.tok;
        self.tx(1000 + age, 50, vec![e], vec![]);
        (tk, tok)
    }
    /// a try of window `id` registered as the sender does
    fn att(&mut self, id: u64, mint: Pk, slot: u64) -> [u8; 64] {
        self.nsig += 1;
        let mut sg = [0u8; 64]; sg[0] = 0xD5; sg[1] = 0x52; sg[2] = self.nsig; sg[3] = slot as u8;
        self.atx.send(Att { sp: None, w: id, n: 1, mint, sig: sg, tag: pl::PS_TAG | 0x52, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
            lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
            tip: 200_000, wst: "written", ob6: 0.0, grd: Grd::default(), fa: None, bd: None, x46: Default::default(), rf: None, rg: None, rv7: None }).unwrap();
        self.p.drain_atts();
        self.pump();
        sg
    }
    /// a filler token's trade moves the feed's clock to `slot`
    fn clock(&mut self, slot: u64) {
        if !self.launches.iter().any(|l| l.mint == [0x7F; 32]) {
            let z = Tk::new(0x7F);
            self.launches.push(z.launch.clone());
        }
        let e = TradeEvent { mint: [0x7F; 32], sol: 1_000_000, tok: 30_000_000_000, buy: true, user: [0x2F; 32], vsol: 31 * S, vtok: 1_000_000_000_000_000, fbps: 95, cbps: 30 };
        self.tx(slot, 900, vec![e], vec![]);
    }
    fn swin(&self, id: u64) -> Option<SWin> { self.p.sh.wins.lock().unwrap().iter().find(|s| s.id == id).cloned() }
}

/// THE CONTROL KEY on the probe: log at the start; off / log; "live" refused without the unguarded flag, allowed with it; a bad value
/// keeps the mode; the filter state carries the key only with the flag
#[test]
fn dip52_control_key_modes() {
    // no flag: no state, no key in the filter state, a control value changes nothing
    let mut c = Ctx::new(&[]);
    assert!(c.p.pd7.is_none());
    assert!(!c.p.fs_map().contains_key("predl7"));
    c.p.pd7_ctl_apply(Ok(Some(Mode::Live)), "test"); c.pump();
    assert!(c.p.pd7.is_none() && c.ev("presend_live_ledger_mode").is_empty());
    assert!(c.ev("presend_live_predl7_start").is_empty());

    let mut c = Ctx::new(&ON);
    assert_eq!(c.pd().mode, Mode::Log, "log at the start");
    let st = c.ev("presend_live_predl7_start");
    assert_eq!((st.len(), st[0]["mode"].as_str(), st[0]["cfg"]["k"].as_u64(), st[0]["cfg"]["size"].as_u64(), st[0]["wallets"].as_u64()), (1, Some("log"), Some(11), Some(350_000_000), Some(0)));
    assert_eq!(c.p.fs_map()["predl7"], "log");
    assert!(c.lines.iter().any(|l| l.contains("DIP52 PD7 (PRE-DL7 v1") && l.contains("--presend-live-tbal is OFF")), "{:?}", c.lines);
    // live is taken without the unguarded flag (dip52b: the tries carry the holder check), and back to log
    c.mode(Mode::Live);
    assert_eq!((c.pd().mode, c.p.fs_map()["predl7"].as_str()), (Mode::Live, Some("live")));
    assert!(c.lines.iter().any(|l| l.contains("predl7 log -> live") && l.contains("with the price limit and the on-chain holder check")));
    c.mode(Mode::Log);
    c.recs.retain(|r| r["ev"] != "presend_live_ledger_mode");
    c.p.pd7_ctl_apply(ctl_parse(br#"{"predl7": 7}"#), "test"); c.pump();
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!((m.len(), m[0]["ok"].as_bool(), m[0]["key"].as_str(), m[0]["kept"].as_str()), (1, Some(false), Some("predl7"), Some("log")));
    // off, then log again: a record each, the filter state follows
    c.mode(Mode::Off);
    assert_eq!((c.pd().mode, c.p.fs_map()["predl7"].as_str()), (Mode::Off, Some("off")));
    c.mode(Mode::Log);
    let m = c.ev("presend_live_ledger_mode");
    assert_eq!(m.len(), 3);
    assert_eq!((m[1]["dip52"]["predl7"].as_str(), m[1]["was"]["dip52"]["predl7"].as_str(), m[2]["dip52"]["predl7"].as_str()), (Some("off"), Some("log"), Some("log")));
    // the same value again: nothing; a bad value: kept + a record; an absent key: log
    c.mode(Mode::Log);
    assert_eq!(c.ev("presend_live_ledger_mode").len(), 3);
    c.p.pd7_ctl_apply(ctl_parse(br#"{"predl7": "fast"}"#), "test"); c.pump();
    assert_eq!((c.pd().mode, c.ev("presend_live_ledger_mode").len(), c.ev("presend_live_ledger_mode")[3]["ok"].as_bool()), (Mode::Log, 4, Some(false)));
    c.mode(Mode::Off);
    c.p.pd7_ctl_apply(ctl_parse(br#"{"whale": "live"}"#), "test"); c.pump();
    assert_eq!(c.pd().mode, Mode::Log, "an absent key = log");

    // with the unguarded flag "live" is taken (and said loudly)
    let mut c = Ctx::new(&UNG);
    assert!(c.lines.iter().any(|l| l.contains("UNGUARDED: live tries carry the price limit only")));
    c.mode(Mode::Live);
    assert_eq!((c.pd().mode, c.p.fs_map()["predl7"].as_str()), (Mode::Live, Some("live")));
    assert!(c.lines.iter().any(|l| l.contains("predl7 log -> live") && l.contains("LIVE UNGUARDED")));

    // the control FILE: read at the start and on its change
    let f = std::env::temp_dir().join(format!("dip52-ctl-{}.json", std::process::id()));
    std::fs::write(&f, br#"{"whale": "live", "predl7": "off"}"#).unwrap();
    let fs = f.to_string_lossy().to_string();
    let mut c = Ctx::new(&["--presend-live-predl7", "on", "--presend-live-ledger-control", &fs, "--presend-live-wh-loss", "2:0.2"]);
    assert_eq!(c.pd().mode, Mode::Off, "the file's key at the start");
    assert!(c.lines.iter().any(|l| l.starts_with("DIP47 CONTROL KEYS") && l.contains("predl7 (dip52: off | log | live")), "the start-up key line names it: {:?}", c.lines);
    std::fs::write(&f, br#"{"whale": "live", "predl7": "log"}"#).unwrap();
    c.p.pd7_ctl_check(true); c.pump();
    assert_eq!(c.pd().mode, Mode::Log);
    std::fs::write(&f, br#"{"whale": "live", "predl7": "live"}"#).unwrap();
    c.p.pd7_ctl_check(true); c.pump();
    assert_eq!(c.pd().mode, Mode::Live, "the control-file edit alone switches to live");
    std::fs::remove_file(&f).unwrap();
    c.p.pd7_ctl_check(true); c.pump();
    assert_eq!(c.pd().mode, Mode::Log, "a missing file = log");
    // without the flag the key line is dip51b's
    let mut c2 = Ctx::new(&["--presend-live-ledger-control", &fs, "--presend-live-wh-loss", "2:0.2"]);
    c2.pump();
    assert!(c2.lines.iter().any(|l| l.starts_with("DIP47 CONTROL KEYS")) && !c2.lines.iter().any(|l| l.contains("predl7")));
}

/// LOG: every would-arm is a record, every window a result with its paper; nothing is armed, nothing can be sent
#[test]
fn dip52_log_mode_sends_nothing() {
    let h = w(0x61);
    let mut c = Ctx::new(&ON);
    c.list(h);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let a = c.ev("presend_live_predl7_arm");
    assert_eq!(a.len(), 1, "{:?}", c.recs.iter().map(|r| r["ev"].clone()).collect::<Vec<_>>());
    let r = &a[0];
    assert_eq!((r["mode"].as_str(), r["holder"].as_str(), r["slot"].as_u64(), r["age"].as_i64(), r["k"].as_u64(), r["size"].as_u64()), (Some("log"), Some(b58(&h).as_str()), Some(1010), Some(10), Some(11), Some(350_000_000)));
    assert_eq!((r["list"]["n"].as_u64(), r["list"]["rate"].as_f64(), r["window"]["last_slot"].as_u64(), r["buy"]["slot"].as_u64()), (Some(2), Some(1.0), Some(1030), Some(1010)));
    assert!((r["holder_bal"].as_f64().unwrap() - tok as f64).abs() < 1.0 && r["holder_pct"].as_f64().unwrap() > 6.0);
    let (rp, fp, lp) = (r["ref_p"].as_f64().unwrap(), r["floor_p"].as_f64().unwrap(), r["limit_p"].as_f64().unwrap());
    assert!(fp < lp && lp < rp && (lp - (fp + rp) / 2.0).abs() < 1e-15, "limit price = the midpoint of floor and reference");
    assert!((r["curve"].as_f64().unwrap() - 38.6).abs() < 1e-6 && (r["floor"].as_f64().unwrap() - 35.3).abs() < 1e-3 && r["dump_value"].as_f64().unwrap() >= 3.0);
    assert!(r.get("w").is_none() && r.get("live_skip").is_none() && r["armed_other"].is_null());
    // nothing armed: no window, no sender window, no try possible
    assert!(c.p.armed.is_empty() && c.p.wins.is_empty() && c.p.sh.wins.lock().unwrap().is_empty());
    assert!(c.ev("presend_live_arm").is_empty());
    // the holder dumps everything at 1013; a follower buys; the paper is written 4 slots later
    let e = tk.sell_tok(h, tok); c.tx(1013, 7, vec![e], vec![]);
    let e = tk.buy(w(0xF1), S); c.tx(1013, 30, vec![e], vec![]);
    for s in 1014..=1024 { c.clock(s); }
    let res = c.ev("presend_live_predl7_result");
    assert_eq!(res.len(), 1);
    let r = &res[0];
    assert_eq!((r["result"].as_str(), r["mode"].as_str(), r["armed_slots"].as_u64(), r["tries"].as_u64(), r["k"].as_u64()), (Some("dump"), Some("log"), Some(4), Some(44), Some(11)));
    assert_eq!(r["try_fee"].as_u64(), Some(c.p.cfg.fail_fee()));
    assert!((r["try_cost"].as_f64().unwrap() - 44.0 * c.p.cfg.fail_fee() as f64 / 1e9).abs() < 1e-12);
    assert_eq!((r["dump"]["slot"].as_u64(), r["dump"]["idx"].as_u64(), r["dump"]["crossed"].as_bool(), r["dump"]["holder_left"].as_f64()), (Some(1013), Some(7), Some(true), Some(0.0)));
    let f = &r["fills"]["10|0.35"];
    assert_eq!((f["fill"].as_bool(), f["place"].as_u64(), f["slot"].as_u64(), f["exit_slot"].as_u64(), f["followers"].as_u64()), (Some(true), Some(1), Some(1013), Some(1014), Some(1)), "{r}");
    assert!(f["pnl"][0].as_f64().unwrap() > 0.0 && f["price"].as_f64().unwrap() > 0.0);
    assert!(r["fills"].get("10|0.69").is_some(), "the study's reference size beside the run's");
    // still nothing sent, no position, no chain work
    assert!(c.p.armed.is_empty() && c.p.pos.is_empty() && c.p.sh.wins.lock().unwrap().is_empty() && c.cmds.is_empty());
    assert_eq!((c.p.sh.sent.load(Ordering::Relaxed), c.p.st.fills), (0, 0));
    assert!(c.p.status().contains("PD7 LOG") && c.p.status().contains("row 10: 1 fills"));
    // an unlisted wallet's same buy: no record at all
    let (_, _) = c.token(2, w(0x62), 33 * S / 10, 10);
    assert_eq!(c.ev("presend_live_predl7_arm").len(), 1);
    // OFF: nothing of the rule runs (no record, the list is not kept up)
    c.mode(Mode::Off);
    let n = c.pd().core.n_trades;
    let h3 = w(0x63); c.list(h3);
    c.token(3, h3, 33 * S / 10, 10);
    assert_eq!((c.ev("presend_live_predl7_arm").len(), c.pd().core.n_trades), (1, n));
    // run end: the totals
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["predl7"]["arms"].as_u64(), fin["predl7"]["results"]["dump"].as_u64(), fin["predl7"]["tries"].as_u64(), fin["predl7"]["live"]["windows"].as_u64()), (Some(1), Some(1), Some(44), Some(0)));
}

/// the list's state file: written at the run's end, read at the next start with the preload merged in
#[test]
fn dip52_state_and_preload() {
    let dir = std::env::temp_dir();
    let (st, pre) = (dir.join(format!("dip52-state-{}.json", std::process::id())).to_string_lossy().to_string(), dir.join(format!("dip52-pre-{}.json", std::process::id())).to_string_lossy().to_string());
    let _ = std::fs::remove_file(&st);
    let (h, h2) = (w(0x71), w(0x72));
    // the preload (the builder's format): h2 with two fast exits
    std::fs::write(&pre, serde_json::json!({"predl7_hist": 1, "rule": "PRE-DL7 v1", "slot": 900, "wallets": {b58(&h2): [[800, 2_500_000_000u64, 2, "00000000000000aa"], [810, 3_000_000_000u64, 9999, "00000000000000ab"], [820, 2_000_000_000u64, 4, "00000000000000ac"], [830, 2_000_000_000u64, 1, "00000000000000ad"]]}}).to_string()).unwrap();
    let a = ["--presend-live-predl7", "on", "--presend-live-predl7-state", st.as_str(), "--presend-live-predl7-preload", pre.as_str()];
    let mut c = Ctx::new(&a);
    let s0 = c.ev("presend_live_predl7_start");
    assert_eq!((s0[0]["wallets"].as_u64(), s0[0]["records"].as_u64(), s0[0]["listed"].as_u64(), s0[0]["list_last_slot"].as_u64()), (Some(1), Some(4), Some(1), Some(830)), "{}", s0[0]);
    assert_eq!((s0[0]["loaded"][0]["new"].as_bool(), s0[0]["loaded"][1]["added"].as_u64()), (Some(true), Some(4)));
    assert_eq!(c.pd().core.hist.w[&h2][1].out, None, "9999 = never out");
    // the preloaded wallet arms from minute one
    c.token(1, h2, 33 * S / 10, 10);
    assert_eq!(c.ev("presend_live_predl7_arm").len(), 1);
    // h builds a record live (a 2.5 SOL buy sold out 2 slots later)
    let mut tk = Tk::new(4); c.launches.push(tk.launch.clone());
    let dev = tk.buy(CREATOR, S / 2); c.tx(1040, 1, vec![dev], vec![tk.create()]);
    let e = tk.buy(h, 5 * S / 2); let q = e.tok; c.tx(1041, 2, vec![e], vec![]);
    let e = tk.sell_tok(h, q); c.tx(1043, 2, vec![e], vec![]);
    let fin = c.p.finish(1100, None);
    assert_eq!(fin["predl7"]["saved"]["ok"], true, "{}", fin["predl7"]);
    // the next start: the state has both wallets (h's live record and h2's history + its live buy); the preload adds nothing new
    let mut c = Ctx::new(&a);
    let s1 = c.ev("presend_live_predl7_start");
    assert_eq!((s1[0]["wallets"].as_u64(), s1[0]["records"].as_u64(), s1[0]["loaded"][0]["added"].as_u64(), s1[0]["loaded"][1]["added"].as_u64()), (Some(2), Some(6), Some(6), Some(0)), "{}", s1[0]);
    assert_eq!(c.pd().core.hist.w[&h].iter().map(|r| (r.slot, r.out)).collect::<Vec<_>>(), vec![(1041, Some(2))]);
    // a broken state file is named and left out; the rule starts with the preload
    std::fs::write(&st, b"{not json").unwrap();
    let c = Ctx::new(&a);
    let s2 = c.ev("presend_live_predl7_start");
    assert_eq!((s2[0]["loaded"][0]["ok"].as_bool(), s2[0]["wallets"].as_u64()), (Some(false), Some(1)));
    let _ = (std::fs::remove_file(&st), std::fs::remove_file(&pre));
}

/// LIVE: a real window on the existing machinery: the rule's limit / size / k on the sender's window, its reference moved at each new
/// slot, the window's end rules, T2's priority; then a fill -> the 1-slot exit, no price exit, the cap
#[test]
fn dip52_live_window_fill_exit_cap() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x81);
    // the run's own exits are far away: 4 slots, TP 10%, SL 20% (a predl7 position must ignore them)
    let mut c = Ctx::with(cfg_p(&["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on", "--presend-live-predl7-size-sol", "0.5", "--presend-live-predl7-k", "9"],
        arbx::presend::Params { whale_pct: 12.0, exit_slots: 4, tp: 0.10, sl: 0.20, ..Default::default() }).unwrap().unwrap());
    c.list(h);
    c.mode(Mode::Live);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let a = c.ev("presend_live_predl7_arm");
    let id = a[0]["w"].as_u64().expect("armed live");
    assert_eq!((a[0]["mode"].as_str(), c.p.armed.get(&tk.mint).copied()), (Some("live"), Some(id)));
    assert!(c.ev("presend_live_arm").is_empty(), "not a T2 arm record");
    let sw = c.swin(id).unwrap();
    assert_eq!((sw.spend, sw.rearm, sw.en_slot, sw.stop_ns, sw.pace.iv, sw.fpg.is_none(), sw.fab, sw.bd.is_none(), sw.p46), (500_000_000, false, 1030, u64::MAX, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 9, true, None, true, None));
    let x = sw.pd7.clone().expect("the rule's reference on the sender's window");
    assert!((x.ref_vsol - 38.6e9).abs() < 1.0 && (x.bal - tok as f64).abs() < 1.0);
    // the try's limit: nothing fills at the arm's curve; it fills once the curve is at the edge (the holder half out)
    let (min_out, _, vl) = ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap();
    assert!(pl::buy_out(sw.vsol, sw.vtok, sw.spend, sw.fr) < min_out, "no fill at the arm's price");
    assert!(vl < 37 * S && vl > 36 * S, "{vl}");
    assert_eq!((c.p.w_spend(id), c.p.pd7_exit(id), c.p.pd7_w(id), c.p.rearm_w(id)), (500_000_000, Some((1, 0)), true, false));
    // another wallet's buy in slot 1011 moves the curve; the reference follows at the NEXT slot's first tx (the curve as that slot starts)
    let e = tk.buy(w(0xF2), S / 2); c.tx(1011, 3, vec![e], vec![]);
    assert!((c.swin(id).unwrap().pd7.unwrap().ref_vsol - 38.6e9).abs() < 1.0, "the same slot's trades do not move the reference");
    c.clock(1012);
    assert!((c.swin(id).unwrap().pd7.unwrap().ref_vsol - 39.1e9).abs() < 1.0);
    // the holder sells 30% (its first sell): still armed (a T2 window would stop on its whale's sell)
    let e = tk.sell_tok(h, tok * 3 / 10); c.tx(1012, 5, vec![e], vec![]);
    assert!(c.p.wins[&id].stop_at.is_none() && c.swin(id).unwrap().stop_ns == u64::MAX);
    // a try of the window fills (our buy lands at 1013): the fill record, the position, the window ends "filled"
    let sg = c.att(id, tk.mint, 1012);
    c.clock(1013);
    let e = tk.buy(USER, 493_827_160);
    c.tx_as(1013, 40, sg, Some(USER), vec![e.clone()], vec![]);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str(), f[0]["spend"].as_u64(), f[0]["predl7"]["holder"].as_str()), (1, Some("predl7"), Some(500_000_000), Some(b58(&h).as_str())), "{:?}", f);
    let d = c.ev("presend_live_disarm");
    assert_eq!((d.len(), d[0]["why"].as_str(), d[0]["kind"].as_str(), d[0]["predl7"]["arm_slot"].as_u64()), (1, Some("filled"), Some("predl7"), Some(1010)));
    let p = &c.p.pos[&tk.mint];
    assert_eq!((p.w, p.spend, p.rearm, p.tokens), (id, 500_000_000, false, e.tok));
    // the price jumps 30% in the hold (far over the run's 10% TP), then a 2 SOL sell (a dump-exit / SL trigger for T2): no price exit
    let e2 = tk.buy(w(0xF3), 6 * S); c.tx(1013, 60, vec![e2.clone()], vec![]);
    let e3 = tk.sell_tok(w(0xF3), e2.tok); c.tx(1013, 61, vec![e3], vec![]);
    let e4 = tk.sell_tok(w(0xE0), 20_000_000_000_000); c.tx(1013, 62, vec![e4], vec![]);
    assert!(c.ev("presend_live_exit").is_empty(), "no take-profit / stop-loss on a predl7 position");
    // the cap: the sender's flag is up while the position is open; a second holder's arm is refused live "predl7_cap"
    assert_eq!(ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr), Err("predl7_cap"));
    let h2 = w(0x82); c.list(h2);
    let mut tk2 = Tk::new(2); c.launches.push(tk2.launch.clone());
    let dev = tk2.buy(CREATOR, 3 * S / 10); c.tx(1013, 70, vec![dev], vec![tk2.create()]);
    let e = tk2.buy(w(0xE0), 5 * S); c.tx(1013, 71, vec![e], vec![]);
    let e = tk2.buy(h2, 33 * S / 10); c.tx(1013, 72, vec![e], vec![]);
    let a = c.ev("presend_live_predl7_arm");
    assert_eq!((a.len(), a[1]["live_skip"].as_str(), a[1].get("w").is_none(), c.p.armed.len()), (2, Some("predl7_cap"), true, 0));
    // the exit: the first tx of slot 1014 = fill slot + 1 (the run's own timer is 4 slots)
    c.clock(1014);
    let x = c.ev("presend_live_exit");
    assert_eq!((x.len(), x[0]["why"].as_str(), x[0]["slots_held"].as_i64(), x[0]["w"].as_u64()), (1, Some("time-limit"), Some(1), Some(id)), "{:?}", x);
    assert!(c.cmds.iter().any(|m| matches!(m, Cmd::Sell { .. })), "the engine's sell loop started");
    assert_eq!(c.p.pd7_tag(id).unwrap()["holder"], b58(&h), "the window is gone; its id still marks the position (its holder for the realized record)");
    assert!(c.p.pd7_w(id));
    assert!(c.p.status().contains("PD7 LIVE") && c.p.status().contains("live windows 1 (now 0) fills 1"));
}

/// LIVE: the window's ends (holder dumped -> 30 ms, expired by the rule's close, the mode leaving live), every global rule at the arm,
/// T2's priority both ways
#[test]
fn dip52_live_ends_and_safeties() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x91);
    let live = |extra: &[&str]| -> Ctx { let mut v = UNG.to_vec(); v.extend_from_slice(extra); let mut c = Ctx::with(cfg_p(&v, t2_85()).unwrap().unwrap()); c.list(h); c.mode(Mode::Live); c };
    // (1) the holder is down to half: the sender's window stops 30 ms later, the tick ends it "holder_dumped"
    let mut c = live(&[]);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().unwrap();
    let e = tk.sell_tok(h, tok * 6 / 10); c.tx(1012, 5, vec![e], vec![]);
    assert!(c.p.wins[&id].stop_at.is_some() && c.swin(id).unwrap().stop_ns < u64::MAX, "stopped by its holder's dump");
    std::thread::sleep(Duration::from_millis(35));
    c.clock(1012);
    let d = c.ev("presend_live_disarm");
    assert_eq!((d.len(), d[0]["why"].as_str(), d[0]["kind"].as_str(), d[0]["predl7"]["stop"].as_str()), (1, Some("holder_dumped"), Some("predl7"), Some("holder_dumped")), "{:?}", d);
    assert!(c.p.armed.is_empty() && c.swin(id).is_none());
    // (2) the position stops qualifying at 1012: the window's last slot moves from 1030 to 1024; "expired" past it
    let mut c = live(&[]);
    let (mut tk, _) = c.token(1, h, 305 * S / 100, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().unwrap();
    assert_eq!(c.swin(id).unwrap().en_slot, 1030);
    for i in 0..5u8 { let q = tk.t / 1000 * 27; let e = tk.sell_tok(w(0xE0 + i), q.min(20_000_000_000_000)); c.tx(1012, 5 + i as u64, vec![e], vec![]); }
    assert_eq!((c.swin(id).unwrap().en_slot, c.p.wins[&id].en_slot), (1024, 1024), "inel at 1012 + grace 12");
    c.clock(1024);
    assert!(c.ev("presend_live_disarm").is_empty());
    c.clock(1025);
    assert_eq!(c.ev("presend_live_disarm")[0]["why"], "expired");
    // (3) the key leaves live: the armed window ends "predl7_mode"; in log the next arm is a record only
    let mut c = live(&[]);
    let (_, _) = c.token(1, h, 33 * S / 10, 10);
    c.mode(Mode::Log);
    assert_eq!(c.ev("presend_live_disarm")[0]["why"], "predl7_mode");
    assert!(c.p.armed.is_empty());
    // (4) the global rules at the arm: the stop, the manual pause, the breaker
    let mut c = live(&[]);
    c.p.stop("run_end");
    c.token(1, h, 33 * S / 10, 10);
    let a = c.ev("presend_live_predl7_arm");
    assert_eq!((a[0]["live_skip"].as_str(), c.p.armed.len()), (Some("stopped"), 0));
    let mut c = live(&[]);
    c.p.ctl47_apply(&psctl47::ctl47_parse(br#"{"pause_now": "on"}"#).unwrap(), "test");
    c.token(1, h, 33 * S / 10, 10);
    assert_eq!((c.ev("presend_live_predl7_arm")[0]["live_skip"].as_str(), c.p.armed.len()), (Some("pause_window"), 0));
    let mut c = live(&[]);
    c.p.sh.brk_until.store(arbx::fast::mono_ns() + 60_000_000_000, Ordering::Relaxed);
    c.token(1, h, 33 * S / 10, 10);
    assert_eq!(c.ev("presend_live_predl7_arm")[0]["live_skip"], "breaker");
    // the sender's gate is the probe's own for these windows too (the fee budget's pause, a position's pause: nothing is sent)
    let mut c = live(&[]);
    let (_, _) = c.token(1, h, 33 * S / 10, 10);
    let sw = c.swin(c.ev("presend_live_predl7_arm")[0]["w"].as_u64().unwrap()).unwrap();
    assert_eq!(send_gate(&c.p.sh, true, sw.spend), None);
    c.p.sh.pause_fee.store(true, Ordering::Relaxed);
    assert_eq!(send_gate(&c.p.sh, true, sw.spend), Some("paused_fee_budget"));
    c.p.sh.pause_fee.store(false, Ordering::Relaxed);
    c.p.sh.pause_pos.store(true, Ordering::Relaxed);
    assert_eq!(send_gate(&c.p.sh, true, sw.spend), Some("paused_presend_position"));
    // (5) T2 keeps the token: the listed holder's 5 SOL buy is ALSO a T2 trigger (11% >= 8.5%): the T2 window arms, the predl7 arm is "blocked_armed"
    let mut c = live(&[]);
    let (tk, _) = c.token(1, h, 5 * S, 10);
    let (t2, a) = (c.ev("presend_live_arm"), c.ev("presend_live_predl7_arm"));
    assert_eq!((t2.len(), a.len(), a[0]["live_skip"].as_str(), a[0]["armed_other"].as_str()), (1, 1, Some("blocked_armed"), Some("t2")), "{:?}", c.recs.iter().map(|r| r["ev"].clone()).collect::<Vec<_>>());
    assert!(!c.p.pd7_w(c.p.armed[&tk.mint]));
    // (6) a T2 trigger on a token with a predl7 window: the predl7 window ends "superseded", the T2 window arms as if it were not there
    let mut c = live(&[]);
    let (mut tk, _) = c.token(1, h, 33 * S / 10, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().unwrap();
    let e = tk.buy(w(0xA7), 5 * S); c.tx(1012, 9, vec![e], vec![]);
    let d = c.ev("presend_live_disarm");
    assert_eq!((d.len(), d[0]["w"].as_u64(), d[0]["why"].as_str(), d[0]["kind"].as_str()), (1, Some(id), Some("superseded"), Some("predl7")));
    let t2 = c.ev("presend_live_arm");
    assert_eq!((t2.len(), t2[0]["trig"]["wallet"].as_str()), (1, Some(b58(&w(0xA7)).as_str())));
    assert!(c.ev("presend_live_skip").is_empty(), "the T2 trigger was not blocked");
    assert!(c.p.armed[&tk.mint] != id);
}

/// OFF = dip51b on the recorded tapes: (a) no flag: the goldens' digest (the same three passes the dip26..dip48 goldens hash);
/// (b) the flag on in LOG mode, the tape's buyers put on the list so the rule arms: every other record, line and piece of chain work
/// is the no-flag run's once the rule's own records / fields are taken out
#[test]
fn dip52_off_is_dip51b() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g = rt.enter();
    use sha2::Digest;
    let passes = || -> [(u8, Vec<&'static str>, arbx::presend::Params, u64); 3] { [
        (1, vec![], arbx::presend::Params::default(), 7),
        (2, vec!["--presend-live-k", "8", "--presend-live-size-sol", "0.696", "--presend-live-quiet-stop", "5:2", "--presend-live-quiet-skip", "on", "--presend-live-fbots",
            "/unused-in-tests.json", "--presend-live-quiet-fol", "4.0", "--presend-live-quiet-v2-log", "--presend-live-min-age-slots", "2"],
            arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, 5),
        (3, vec!["--presend-live-fee-budget-sol", "0.0005"], arbx::presend::Params::default(), 0),
    ] };
    // (a)
    let mut hsh = sha2::Sha256::new();
    let mut base: Vec<Vec<String>> = Vec::new();
    for (tag, ex, ps, fe) in passes() {
        let Some(lines) = dip26_tests::golden_pass(tag, &ex, ps, fe) else { eprintln!("presend_parity.json missing: skipped"); return };
        hsh.update([tag]);
        for l in &lines { hsh.update(l.as_bytes()); hsh.update(b"\n"); }
        base.push(lines);
    }
    let d: String = hsh.finalize().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(d, dip26_tests::DIP25_GOLDEN, "dip52 with no flag must write dip51b's records");
    // (b) a preload that lists every wallet (two fast exits each, long before the tape): the rule arms on the tape's own buyers
    let par: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{}/testdata/presend_parity.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
    let mut users = std::collections::BTreeSet::new();
    fn walk(v: &serde_json::Value, out: &mut std::collections::BTreeSet<String>) {
        match v {
            serde_json::Value::String(s) if (32..=44).contains(&s.len()) && bs58::decode(s).into_vec().is_ok_and(|b| b.len() == 32) => { out.insert(s.clone()); }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            serde_json::Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(&par, &mut users);
    let mut ws = serde_json::Map::new();
    for u in &users { ws.insert(u.clone(), serde_json::json!([[10, 2_500_000_000u64, 2, "0000000000000001"], [20, 2_500_000_000u64, 3, "0000000000000002"]])); }
    let pre = std::env::temp_dir().join(format!("dip52-golden-pre-{}.json", std::process::id())).to_string_lossy().to_string();
    std::fs::write(&pre, serde_json::json!({"predl7_hist": 1, "slot": 20, "wallets": ws}).to_string()).unwrap();
    let strip = |l: &str| -> Option<String> {
        if l.contains(" PD7 ") || l.contains("DIP52") { return None; }
        let (tag, body) = l.split_at(2);
        if tag != "R " && tag != "F " { return Some(l.to_string()); }
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
        if v["ev"].as_str().is_some_and(|e| e.starts_with("presend_live_predl7")) { return None; }
        fn deep(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(o) => { o.remove("predl7"); o.remove("fh"); for x in o.values_mut() { deep(x); } }
                serde_json::Value::Array(a) => a.iter_mut().for_each(deep),
                _ => {}
            }
        }
        deep(&mut v);
        Some(format!("{tag}{v}"))
    };
    let (mut n_arm, mut n_res) = (0usize, 0usize);
    for (i, (tag, mut ex, ps, fe)) in passes().into_iter().enumerate() {
        ex.extend_from_slice(&["--presend-live-predl7", "on", "--presend-live-predl7-preload"]);
        let pre_s: &'static str = Box::leak(pre.clone().into_boxed_str());
        ex.push(pre_s);
        let lines = dip26_tests::golden_pass(tag, &ex, ps, fe).unwrap();
        n_arm += lines.iter().filter(|l| l.contains("\"presend_live_predl7_arm\"")).count();
        n_res += lines.iter().filter(|l| l.contains("\"presend_live_predl7_result\"")).count();
        let a: Vec<String> = base[i].iter().filter_map(|l| strip(l)).collect();
        let b: Vec<String> = lines.iter().filter_map(|l| strip(l)).collect();
        assert_eq!(a.len(), b.len(), "pass {tag}: the same number of records and lines without the rule's own");
        for (x, y) in a.iter().zip(&b) { assert_eq!(x, y, "pass {tag}: a record / line differs with the rule on in log mode"); }
    }
    let _ = std::fs::remove_file(&pre);
    eprintln!("dip52 golden (log mode on the parity tapes): predl7 arms {n_arm}, results {n_res}; every other record identical");
    assert_eq!(n_arm, n_res, "every arm ends in a result by the run's end");
}

/// LOG changes no T2 decision, on a feed where BOTH arm kinds act: listed holders whose buys are T2 triggers too, T2 windows that fill
/// and exit, holders' dumps. The run with the rule on (log) writes the no-flag run's T2 records in the same order (wall-clock fields out)
#[test]
fn dip52_log_changes_no_t2_decision() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let run = |on: bool| -> (Vec<String>, usize, usize) {
        let mut c = Ctx::with(cfg_p(if on { &ON } else { &[] }, t2_85()).unwrap().unwrap());
        let hs: Vec<Pk> = (0..4u8).map(|i| w(0xB0 + i)).collect();
        if on { for h in &hs { c.list(*h); } }
        // token 1: a listed holder's 5 SOL buy (a T2 trigger AND a predl7 arm), a T2 fill, the holder's dump, the T2 exit
        let (mut t1, q1) = c.token(1, hs[0], 5 * S, 10);
        let id = c.p.armed[&t1.mint];
        let sg = c.att(id, t1.mint, 1011);
        let e = t1.sell_tok(hs[0], q1); c.tx(1012, 3, vec![e], vec![]);
        let e = t1.buy(USER, 345_679_012); c.tx_as(1012, 40, sg, Some(USER), vec![e], vec![]);
        let e = t1.buy(w(0xF1), S); c.tx(1012, 50, vec![e], vec![]);
        // token 2: a listed holder under the T2 size (a predl7 arm only), no dump: its window runs out
        let (_t2, _) = c.token(2, hs[1], 33 * S / 10, 12);
        // token 3: a listed holder under the T2 size, then another wallet's T2 trigger on the same token, then the holder's dump
        let (mut t3, q3) = c.token(3, hs[2], 33 * S / 10, 14);
        let e = t3.buy(w(0xA7), 5 * S); c.tx(1015, 9, vec![e], vec![]);
        let e = t3.sell_tok(hs[2], q3); c.tx(1016, 4, vec![e], vec![]);
        for s in 1017..=1050 { c.clock(s); }
        let _ = c.p.finish(1060, None);
        c.pump();
        let keep = |r: &serde_json::Value| -> Option<String> {
            let ev = r["ev"].as_str()?;
            if ev.starts_with("presend_live_predl7") || ev == "presend_live_filter_state" { return None; }
            Some(format!("{ev}|w{}|{}|{}|{}|slot {}|{}|pid {}", r["w"], r["why"], r["mint"], r["trig"]["wallet"], r["slot"], r["kind"], r["pid"]))
        };
        let recs: Vec<String> = c.recs.iter().filter_map(keep).chain(c.cmds.iter().map(|m| format!("cmd {}", std::mem::discriminant(m) == std::mem::discriminant(&Cmd::Close { mint: [0; 32] })))).collect();
        (recs, c.ev("presend_live_predl7_arm").len(), c.ev("presend_live_predl7_result").len())
    };
    let (off, a0, r0) = run(false);
    let (on, a1, r1) = run(true);
    assert_eq!((a0, r0), (0, 0));
    assert_eq!((a1, r1), (3, 3), "three listed holders armed (one beside a T2 window), each with its result");
    assert!(off.iter().any(|l| l.starts_with("presend_live_arm")) && off.iter().any(|l| l.starts_with("presend_live_fill")) && off.iter().any(|l| l.starts_with("presend_live_exit")), "{off:?}");
    assert_eq!(off.len(), on.len());
    for (x, y) in off.iter().zip(&on) { assert_eq!(x, y); }
}

/// A predl7 try IS a T2 try with another number: the same instructions, programs, accounts, CU values, guard and tip as a T2 window's
/// try on the same token and size; only the pump buy's min-tokens-out differs (the rule's limit instead of price x (1 - drop))
#[test]
fn dip52_try_shape_is_t2s() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0xA1);
    let mut c = Ctx::new(&UNG);
    c.list(h);
    c.mode(Mode::Live);
    let (_tk, _) = c.token(1, h, 33 * S / 10, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().unwrap();
    let sw = c.swin(id).unwrap();
    let mut t2 = sw.clone();
    t2.pd7 = None;
    let guard = guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 461_000_123);
    let tip = Some(([0x77u8; 32], 200_000u64));
    let (cu_limit, cu_price) = (c.p.cfg.cu_limit, c.p.cfg.cu_price);
    // the sender's two lines: lim52 for a predl7 window, att_limit for every other one
    let (m7, lim7, _) = ps52_predl7::att_limit(sw.pd7.as_ref().unwrap(), sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap();
    let (m2, lim2, _) = super::att_limit(&t2, c.p.cfg.drop).unwrap();
    assert!(m7 != m2 && lim7 != lim2);
    let (a, ra) = att_ixs_fee(USER, &sw, m7, cu_limit, cu_price, guard.clone(), tip);
    let (b, rb) = att_ixs_fee(USER, &t2, m2, cu_limit, cu_price, guard.clone(), tip);
    assert_eq!((ra, a.len()), (rb, b.len()), "the same layout");
    let buy = ra.buy.unwrap() as usize;
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        assert_eq!(x.program, y.program, "ix {i}");
        assert_eq!(x.accounts.iter().map(|m| (m.key, m.signer, m.writable)).collect::<Vec<_>>(), y.accounts.iter().map(|m| (m.key, m.signer, m.writable)).collect::<Vec<_>>(), "ix {i}");
        if i != buy { assert_eq!(x.data, y.data, "ix {i}: identical bytes"); }
    }
    // the buy: the same bytes but the 8 of min-tokens-out
    let (da, db) = (&a[buy].data, &b[buy].data);
    assert_eq!(da.len(), db.len());
    let diff: Vec<usize> = (0..da.len()).filter(|i| da[*i] != db[*i]).collect();
    let at = da.windows(8).position(|x| x == m7.to_le_bytes()).expect("the rule's min-out is in the buy's data");
    assert_eq!(db[at..at + 8], m2.to_le_bytes());
    assert!(diff.iter().all(|i| (at..at + 8).contains(i)), "only the min-out bytes differ: {diff:?}");
    assert!(da.windows(8).any(|x| x == sw.spend.to_le_bytes()), "the window's size is the buy's spend");
    let msg = build::compile_v0(USER, &a, [7u8; 32], &[], &[]).unwrap();
    assert!(msg.bytes.len() + 65 <= 1232, "one packet");
}

/// LIVE under the run's other features (annotations, ledgers, logs, the re-arm, the exits' options): a predl7 window arms, fills, exits
/// by its own timer, is sold, closed and realized through the existing path without disturbing any of them
#[test]
fn dip52_live_under_the_runs_flags() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0xA2);
    let flags = ["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on",
        "--presend-live-ann", "on", "--presend-live-grpsign-log", "on", "--presend-live-wh-loss", "2:0.207", "--presend-live-holder-loss", "2:0.069:0.0345", "--presend-live-mint-ledger", "0.069",
        "--presend-live-botdepth", "3:100", "--presend-live-botdepth-list", "/nonexistent-list.json", "--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3",
        "--presend-live-exit-ms", "2000", "--presend-live-min-age-slots", "2", "--presend-live-f3-log", "--presend-live-eqgrp-log", "--presend-live-q4-log", "--presend-live-flow-log", "on",
        "--presend-live-funder-log", "on", "--presend-live-acct", "on", "--presend-live-shadows43", "on", "--presend-live-shadow-exit", "on", "--presend-live-dump-exit", "1.0:0:0",
        "--presend-live-timer-sell-cu-price-micro", "500000", "--presend-live-timer-sell-ab", "on", "--presend-live-rival-gate", "0:2:1", "--presend-live-fresh-skip", "0:15",
        "--presend-live-dumper-ledger", "on", "--presend-live-fam2", "on", "--presend-live-lone-whale-slots", "50", "--presend-live-breaker", "2:0.069:30:60", "--presend-live-cr-loss", "2:0.0345",
        "--presend-live-m2seen-log", "on", "--presend-live-seen-log", "3", "--presend-live-reroute", "on"];
    let mut c = Ctx::with(cfg_p(&flags, arbx::presend::Params { whale_pct: 12.0, exit_slots: 3, tp: 0.20, sl: 0.50, ..Default::default() }).unwrap().unwrap());
    c.list(h);
    c.mode(Mode::Live);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().expect("armed live");
    let sg = c.att(id, tk.mint, 1011);
    // the holder dumps 60% (a >= 6% sell: a re-arm candidate too), our try fills behind it, a follower buys, the holder sells the rest (a
    // 1.3 SOL sell into our hold: the run's dump-exit must not act on this position)
    let e = tk.sell_tok(h, tok * 6 / 10); c.tx(1012, 5, vec![e], vec![]);
    let e = tk.buy(USER, 345_679_012); let ours = e.tok; c.tx_as(1012, 9, sg, Some(USER), vec![e], vec![]);
    let e = tk.buy(w(0xF1), S); c.tx(1012, 20, vec![e], vec![]);
    let e = tk.sell_tok(h, tok * 4 / 10); c.tx(1012, 30, vec![e], vec![]);
    assert_eq!(c.ev("presend_live_fill")[0]["kind"], "predl7");
    assert!(c.ev("presend_live_exit").is_empty(), "no exit inside the fill slot (no ms timer, no TP / SL, no dump-exit)");
    c.clock(1013);
    let x = c.ev("presend_live_exit");
    assert_eq!((x.len(), x[0]["why"].as_str(), x[0]["slots_held"].as_i64()), (1, Some("time-limit"), Some(1)));
    // the chain's answers, as the goldens give them: sold, the confirmed 0 read, the account's close
    let Some(Cmd::Sell { mint, pid, round, .. }) = c.cmds.iter().find(|m| matches!(m, Cmd::Sell { .. })).cloned() else { panic!("no sell: {:?}", c.cmds.len()) };
    let es = tk.sell_tok(USER, ours);
    c.tx_as(1013, 40, { let mut s = [0u8; 64]; s[0] = 0x5E; s[1] = 0x52; s }, Some(USER), vec![es], vec![]);
    c.p.on_msg(PsMsg::Sold(mint, pid, round, SellOut { sold_at: Some(1014), sigs: vec![("PD7SELL".to_string(), true, 1_200_000)], last: None, attempts: 1, last_qty: (ours, true), first_send_us: None }), &|_| false);
    c.pump();
    for s in 1014..=1030 { c.clock(s); }
    for _ in 0..4 {
        for m in std::mem::take(&mut c.cmds) {
            match m {
                Cmd::Read { mint, min_slot, why, n } => c.p.on_msg(PsMsg::Read(mint, why, min_slot, n, crate::Tok::Amount(0, 1031)), &|_| false),
                Cmd::Close { mint } => c.p.on_msg(PsMsg::Closed(mint, "PD7CLOSE".to_string(), Some(1031), String::new()), &|_| false),
                Cmd::Realized { w, rearm, wd, .. } => { assert_eq!((w, rearm, wd.as_ref().map(|x| (x.0, x.1))), (id, false, Some(("predl7", "predl7"))), "the realized record's kind"); c.nsig = 0xEE; }
                _ => {}
            }
            c.pump();
        }
        c.clock(1040);
    }
    assert_eq!(c.nsig, 0xEE, "the position was realized");
    assert!(c.p.pos.is_empty() && c.p.armed.get(&tk.mint).is_none_or(|w| !c.p.pd7_w(*w)));
    assert_eq!(c.ev("presend_live_close").len(), 1);
    let res = c.ev("presend_live_predl7_result");
    assert_eq!((res.len(), res[0]["result"].as_str(), res[0]["w"].as_u64()), (1, Some("dump"), Some(id)), "the paper beside the live fill");
    let fin = c.p.finish(1100, None);
    assert_eq!((fin["predl7"]["live"]["windows"].as_u64(), fin["predl7"]["live"]["fills"].as_u64()), (Some(1), Some(1)));
}

/// ENGINE-LEVEL PARITY with the Python shadow on the collector tape (skipped unless PREDL7_TAPE is set: the tape is not in the repo).
/// The probe itself (on_exec -> ps52_predl7 -> the rule) in LOG mode over the first PREDL7_HOURS (3) hours of a converted run
/// (~/sniper-studies/sniper-predl7/engine_port/tape_convert.py), the shadow's bootstrap as the preload; every shadow window of those
/// hours must be armed by the engine with the same window, dump and 0.69 SOL paper.
///   PREDL7_TAPE=<dir with launches.json + txs_*.jsonl> PREDL7_PRELOAD=<preload.json> PREDL7_SHADOW=<records.jsonl> [PREDL7_HOURS=3]
#[test]
fn dip52_engine_parity_on_tape() {
    let Ok(tape) = std::env::var("PREDL7_TAPE") else { eprintln!("PREDL7_TAPE not set: skipped"); return };
    let pre = std::env::var("PREDL7_PRELOAD").expect("PREDL7_PRELOAD");
    let shadow = std::env::var("PREDL7_SHADOW").expect("PREDL7_SHADOW");
    let hours: u64 = std::env::var("PREDL7_HOURS").ok().and_then(|x| x.parse().ok()).unwrap_or(3);
    let pk = |s: &str| -> Option<Pk> { bs58::decode(s).into_vec().ok().and_then(|v| <[u8; 32]>::try_from(v).ok()) };
    // MH1=1: the dip53 MH1 rule runs beside it (its records go to PREDL7_DUMP too; the loop's cost is printed either way)
    let mut flags = vec!["--presend-live-predl7", "on", "--presend-live-predl7-size-sol", "0.69", "--presend-live-predl7-preload", pre.as_str()];
    let mh1_pre = std::env::var("MH1_PRELOAD").ok();
    if std::env::var("MH1").is_ok() { flags.extend(["--presend-live-mh1", "on"]); if let Some(p) = &mh1_pre { flags.extend(["--presend-live-mh1-preload", p.as_str()]); } }
    let mut c = Ctx::with(cfg_p(&flags, arbx::presend::Params { whale_pct: 6.0, ..Default::default() }).unwrap().unwrap());
    // MH1=thread: the rule on its own thread, as in a run (the main loop pays the queue send only)
    if std::env::var("MH1").as_deref() == Ok("thread") { c.p.mh1 = Some(ps53_mh1::Mh1::open(&c.p.cfg.mh1.clone(), &c.p.out.clone(), true)); }
    assert_eq!(c.pd().mode, Mode::Log);
    let lj: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{tape}/launches.json")).unwrap()).unwrap();
    for (m, v) in lj.as_object().unwrap() { if let (Some(mint), Some(slot)) = (pk(m), v[0].as_u64()) { c.pd().core.create(mint, slot, v[1].as_str().and_then(pk).unwrap_or([0u8; 32])); } }
    let mut files: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(&tape).unwrap().filter_map(|e| e.ok()).map(|e| e.path())
        .filter_map(|p| { let n = p.file_name()?.to_str()?.to_string(); let t = n.strip_prefix("txs_")?.strip_suffix(".jsonl")?.parse::<u64>().ok()?; Some((t, p)) }).collect();
    files.sort();
    let t0 = files[0].0;
    let t1 = t0 + hours * 3600;
    let (mut n_tx, mut n_tr) = (0u64, 0u64);
    let mut cur: Option<(u64, u64, String, u64, Pk, Vec<TradeEvent>)> = None;
    let mut res: Vec<serde_json::Value> = Vec::new();
    let flush = |c: &mut Ctx, cur: &mut Option<(u64, u64, String, u64, Pk, Vec<TradeEvent>)>, n_tx: &mut u64, res: &mut Vec<serde_json::Value>| {
        let Some((s, i, sig16, bt, payer, trades)) = cur.take() else { return };
        let mut sig = [0u8; 64];
        for (k, b) in sig16.bytes().enumerate().take(64) { sig[k] = b; }
        let x = arbx::feeds::ExecInfo { index: i, fee: 5_000, ok: true, trades, creates: Vec::new(), mayhem: false };
        let a = arbx::feeds::Arrival { feed: 0, slot: s, t_rx: bt * 1_000_000_000, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![payer], ..Default::default() }, poh: None,
            raw: arbx::feeds::RawTx::None, exec: None };
        c.p.on_exec(&a, &x, s, |_: &Pk| None, &|_| false, None);
        *n_tx += 1;
        for o in c.orx.try_iter() { if let Out::Rec(v) = o {
            // PREDL7_DUMP=<file>: every record of the rule as the run's jsonl would hold it (a sample for the tools that read it)
            if let (Ok(f), true) = (std::env::var("PREDL7_DUMP"), v["ev"].as_str().is_some_and(|e| e.starts_with("presend_live_predl7") || e.starts_with("presend_live_mh1"))) {
                use std::io::Write;
                if let Ok(mut fh) = std::fs::OpenOptions::new().create(true).append(true).open(f) { let _ = writeln!(fh, "{v}"); }
            }
            if v["ev"] == "presend_live_predl7_result" { res.push(v); }
        } }
    };
    // the files a little past the hours: the last windows' papers need the trades after their dumps
    for (_, p) in files.iter().filter(|(t, _)| *t < t1 + 600) {
        for line in std::io::BufRead::lines(std::io::BufReader::new(std::fs::File::open(p).unwrap())) {
            let line = line.unwrap();
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let Some(r) = v.as_array().filter(|a| a.len() >= 12) else { continue };
            let (s, i, sig16) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap(), r[11].as_str().unwrap_or("").to_string());
            let (Some(mint), Some(user)) = (r[3].as_str().and_then(pk), r[4].as_str().and_then(pk)) else { continue };
            let e = TradeEvent { mint, sol: r[6].as_u64().unwrap(), tok: r[7].as_u64().unwrap(), buy: r[5].as_u64() == Some(1), user, vsol: r[8].as_u64().unwrap(), vtok: r[9].as_u64().unwrap(), fbps: 95, cbps: 30 };
            // a plain trade's payer is its wallet; any other tx is paid by someone else
            let payer = if r[10].as_u64() == Some(1) { user } else { [0x03u8; 32] };
            n_tr += 1;
            match cur.as_mut() {
                Some(x) if x.0 == s && x.1 == i && x.2 == sig16 => x.5.push(e),
                _ => { flush(&mut c, &mut cur, &mut n_tx, &mut res); cur = Some((s, i, sig16, r[2].as_u64().unwrap_or(0), payer, vec![e])); }
            }
        }
    }
    flush(&mut c, &mut cur, &mut n_tx, &mut res);
    let (l50, l99) = c.p.st.us.pct();
    eprintln!("dip52/53 tape: PsLive::on_exec per executed tx p50 {l50:.2} us p99 {l99:.2} us (MH1 {})", if std::env::var("MH1").is_ok() { "ON" } else { "off" });
    let fin = c.p.finish(c.p.pd7.as_ref().unwrap().core.cur_slot + 200, None);
    if !fin["mh1"].is_null() { eprintln!("dip53 MH1 on the tape: {}", fin["mh1"]); }
    for o in c.orx.try_iter() { if let Out::Rec(v) = o {
        if let (Ok(f), true) = (std::env::var("PREDL7_DUMP"), v["ev"].as_str().is_some_and(|e| e.starts_with("presend_live_mh1"))) {
            use std::io::Write;
            if let Ok(mut fh) = std::fs::OpenOptions::new().create(true).append(true).open(f) { let _ = writeln!(fh, "{v}"); }
        }
        if v["ev"] == "presend_live_predl7_result" { res.push(v); }
    } }
    let key = |r: &serde_json::Value| (r["mint"].as_str().unwrap_or("").to_string(), r["watched"].as_str().unwrap_or("").to_string(), r["arm_slot"].as_u64().unwrap_or(0));
    let mine: std::collections::HashMap<_, _> = res.iter().map(|r| (key(r), r.clone())).collect();
    let sh: Vec<serde_json::Value> = std::fs::read_to_string(&shadow).unwrap().lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|r| r["arm_bt"].as_u64().is_some_and(|b| b >= t0 && b < t1)).collect();
    let (mut armed, mut same, mut cells, mut cell_diff, mut pmax) = (0usize, 0usize, 0usize, 0usize, 0.0f64);
    for s in &sh {
        let Some(m) = mine.get(&key(s)) else { eprintln!("  SHADOW ONLY {} {} {} {}", s["mint"], s["watched"], s["arm_slot"], s["result"]); continue };
        armed += 1;
        let mut ok = ["age", "exp_drop", "dump_value", "curve", "limit_curve", "list", "buy", "armed_slots", "last_slot", "result"].iter().all(|f| s[*f] == m[*f]);
        ok &= (s["dump"]["slot"].clone(), s["dump"]["idx"].clone(), s["dump"]["sol"].clone()) == (m["dump"]["slot"].clone(), m["dump"]["idx"].clone(), m["dump"]["sol"].clone());
        for (k, f) in s["fills"].as_object().into_iter().flatten().filter(|(k, _)| k.ends_with("|0.69")) {
            cells += 1;
            let g = &m["fills"][k];
            if f["fill"] != g["fill"] || f["why"] != g["why"] || f["place"] != g["place"] || f["followers"] != g["followers"] { cell_diff += 1; ok = false; }
            else if f["fill"] == true { pmax = pmax.max((f["pnl"][0].as_f64().unwrap() - g["pnl"][0].as_f64().unwrap()).abs()); }
        }
        if !ok { eprintln!("  DIFF {} {} {}: shadow {} / engine {}", s["mint"], s["watched"], s["arm_slot"], s, m); }
        same += ok as usize;
    }
    let extra = mine.values().filter(|m| m["arm_bt"].as_u64().is_some_and(|b| b >= t0 && b < t1)).filter(|m| !sh.iter().any(|s| key(s) == key(m))).count();
    eprintln!("dip52 ENGINE parity on {tape}: first {hours} h, {n_tx} txs / {n_tr} trades through PsLive::on_exec (log mode) | shadow windows {} | armed by the engine {armed} ({:.1}%) | identical window + dump + 0.69 paper {same} | paper cells {cells}, different {cell_diff}, largest P&L difference at x1.0 {pmax:.6} SOL | engine-only windows {extra}",
        sh.len(), 100.0 * armed as f64 / sh.len().max(1) as f64);
    assert!(!sh.is_empty(), "no shadow window in the hours replayed");
    assert!(armed as f64 >= 0.95 * sh.len() as f64, "parity below 95%");
    assert_eq!(c.p.sh.sent.load(Ordering::Relaxed), 0, "log mode sent nothing");
    assert!(c.p.armed.is_empty() && c.p.pos.is_empty());
}

const GUARDED: [&str; 5] = ["--presend-live-predl7", "on", "--presend-live-tbal", "on", "--presend-live-fam-log"];

/// THE HOLDER CHECK's bytes: the Python payout bot's encoding (sniper-psnipe/psnipe/spl.py lh_token_amount_ix: bytes([9, 0, 2]) +
/// struct.pack("<Q", value) + bytes([op]), LH_LE = 5), the lamports form found by simulation; the rule's ceiling
#[test]
fn dip52_lighthouse_encoding() {
    // python3 -c "import struct; print((bytes([9,0,2])+struct.pack('<Q',123456789012345)+bytes([5])).hex())"
    assert_eq!(p7::lh_token_amount_le(123_456_789_012_345).iter().map(|b| format!("{b:02x}")).collect::<String>(), "09000279df0d864870000005");
    assert_eq!(p7::lh_token_amount_le(0), [9, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 5]);
    assert_eq!(p7::lh_token_amount_le(u64::MAX)[3..11], [0xFF; 8]);
    assert_eq!((p7::LH_LE, p7::LH_EQ, p7::LH_ERR_ASSERT, p7::LH_ERR_ACCOUNT), (5, 0, 6001, 6009));
    assert_eq!(p7::lh_account_closed(), [5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // the rule: buy at balance <= r x bp + 1 -> the ceiling floor(0.5 x bp + 1)
    let p = p7::Params::V1;
    assert_eq!((p7::holder_ceiling(100.0, &p), p7::holder_ceiling(101.0, &p), p7::holder_ceiling(0.0, &p), p7::holder_ceiling(76_000_000_000_000.0, &p)), (51, 51, 1, 38_000_000_000_001));
    // the same test as the rule's on integers: bal <= r x bp + 1
    for bp in [3u64, 100, 101, 76_123_456_789_011] { let c = p7::holder_ceiling(bp as f64, &p); assert!(c as f64 <= p.r * bp as f64 + 1.0 && (c + 1) as f64 > p.r * bp as f64 + 1.0); }
    // a failed check's landing result (the instruction after the guard, only on a try that carries it)
    let shifted = pl::Roles { guard: Some(2), ata: Some(4), buy: Some(6), tip: Some(7) };
    let plain = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
    assert_eq!(holder_result("ix3:custom:0x1771", &shifted), Some("predl7_holder"));
    assert_eq!(holder_result("ix3:custom:0x1779", &shifted), Some("predl7_no_account"));
    assert_eq!(holder_result("ix3:ie5", &shifted), Some("predl7_check_other"));
    assert_eq!((holder_result("ix2:custom:0x1771", &shifted), holder_result("ix6:custom:0x1782", &shifted), holder_result("", &shifted)), (None, None, None));
    assert_eq!(holder_result("ix3:custom:0x1771", &plain), None, "a try without the check: its ix 3 is the ATA create");
    assert_eq!(pl::classify("ix6:custom:0x179a", &shifted), "6042", "the shifted roles still read the pump buy's slippage");
    assert_eq!(pl::classify("ix4:custom:0x0", &shifted), "ata_exists");
}

/// THE HOLDER CHECK on a live try: one Lighthouse instruction after the guard on the holder's REAL token account (the book's), amount <=
/// half on odd tries / account closed on even ones; everything else of the try unchanged; the size; no account = no live window; a T2
/// window's try is untouched
#[test]
fn dip52_holder_check_on_live_tries() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0xC1 ^ 0x70);
    let mut c = Ctx::new(&GUARDED);
    c.list(h);
    c.mode(Mode::Live);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let a = c.ev("presend_live_predl7_arm");
    let id = a[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", a[0]));
    let sw = c.swin(id).unwrap();
    let (acct, ceiling) = sw.pd7.as_ref().unwrap().hold.expect("the check");
    assert_eq!((acct, ceiling), (tacct(&h, &tk.mint), tok / 2 + 1), "the book's account (not an ATA), half of its balance (+1 raw, the rule's)");
    // the sender's try, as it builds it: without the check, with the amount form (try 1), with the closed form (try 2)
    let guard = guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 461_000_123);
    let tip = Some(([0x77u8; 32], 200_000u64));
    let (m7, _, _) = ps52_predl7::att_limit(sw.pd7.as_ref().unwrap(), sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap();
    let build_n = |n: u32, on: bool| { let (mut ixs, mut r) = att_ixs_fee(USER, &sw, m7, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard.clone(), tip); if on { add_holder(sw.pd7.as_ref(), n, &mut ixs, &mut r); } (ixs, r) };
    let (base, rb) = build_n(1, false);
    let (amt, ra) = build_n(1, true);
    let (cls, rc) = build_n(2, true);
    assert_eq!((rb, ra, rc), (pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) }, pl::Roles { guard: Some(2), ata: Some(4), buy: Some(6), tip: Some(7) }, pl::Roles { guard: Some(2), ata: Some(4), buy: Some(6), tip: Some(7) }));
    assert_eq!((base.len(), amt.len(), cls.len()), (7, 8, 8));
    for v in [&amt, &cls] {
        assert_eq!(v[3].program, *LIGHTHOUSE);
        assert_eq!(v[3].accounts.iter().map(|m| (m.key, m.signer, m.writable)).collect::<Vec<_>>(), vec![(acct, false, false)], "one read-only account: the holder's token account");
        // every other instruction is the unchecked try's, byte for byte
        let rest: Vec<&build::Ix> = v.iter().enumerate().filter(|(i, _)| *i != 3).map(|(_, x)| x).collect();
        for (x, y) in rest.iter().zip(&base) { assert_eq!((x.program, &x.data, x.accounts.len()), (y.program, &y.data, y.accounts.len())); assert!(x.accounts.iter().zip(&y.accounts).all(|(a, b)| (a.key, a.signer, a.writable) == (b.key, b.signer, b.writable))); }
    }
    assert_eq!(amt[3].data, p7::lh_token_amount_le(ceiling).to_vec());
    assert_eq!(cls[3].data, p7::lh_account_closed().to_vec());
    assert_eq!((check_of(1), check_of(2), check_of(3), check_of(10), check_of(11)), ("amount", "closed", "amount", "closed", "amount"));
    // the size: one more account key (32 bytes) + the instruction (program index, 1 account index, 12 data bytes, 2 lengths = 16)
    let size = |ixs: &[build::Ix]| { let m = build::compile_v0(USER, ixs, [7u8; 32], &[], &[]).unwrap(); m.bytes.len() + 65 };
    let keys = |ixs: &[build::Ix]| { let mut k: Vec<Pk> = vec![USER]; for ix in ixs { for a in ix.accounts.iter().map(|m| m.key).chain([ix.program]) { if !k.contains(&a) { k.push(a); } } } k.len() };
    eprintln!("dip52 PD7 try: {} bytes / {} account keys without the holder check -> {} bytes / {} keys with it (limit 1232; no lookup table is used by the tries)", size(&base), keys(&base), size(&amt), keys(&amt));
    assert_eq!((size(&amt) - size(&base), size(&cls) - size(&base), keys(&amt) - keys(&base)), (48, 48, 1));
    assert!(size(&amt) <= 1232);
    // a T2 / re-arm window's try: the sender's call does nothing (None), the bytes are the unchecked ones
    let mut t2 = sw.clone(); t2.pd7 = None;
    let (mut x, mut rx) = att_ixs_fee(USER, &t2, m7, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard.clone(), tip);
    add_holder(t2.pd7.as_ref(), 1, &mut x, &mut rx);
    assert_eq!((size(&x), rx, x.len()), (size(&base), rb, 7));
    assert!(x.iter().zip(&base).all(|(a, b)| a.data == b.data && a.program == b.program));
    // the ceiling follows the rule's bp: the holder buys more before any sell -> half of the new balance from the next slot; its first
    // sell fixes bp (the balance before it): the ceiling stays there through later sells
    let e = tk.buy(h, S); let tok2 = tok + e.tok; c.tx(1011, 3, vec![e], vec![]);
    c.clock(1012);
    assert_eq!(c.swin(id).unwrap().pd7.unwrap().hold.unwrap().1, tok2 / 2 + 1);
    let e = tk.sell_tok(h, tok2 / 5); c.tx(1012, 5, vec![e], vec![]);
    assert_eq!(c.swin(id).unwrap().pd7.unwrap().hold.unwrap().1, tok2 / 2 + 1, "bp = the balance before its first sell");
    c.clock(1013);
    assert_eq!(c.swin(id).unwrap().pd7.unwrap().hold.unwrap().1, tok2 / 2 + 1, "not half of what is left");
    let d = { c.p.disarm(id, "test"); c.pump(); c.ev("presend_live_disarm") };
    assert_eq!(d[0]["predl7"]["holder_acct"], b58(&acct));

    // NO ACCOUNT, NO LIVE WINDOW: the book never saw the holder's account (its buy came without balances) -> "predl7_no_account"
    let mut c = Ctx::new(&GUARDED);
    c.list(h); c.mode(Mode::Live); c.tb_skip.push(h);
    c.token(1, h, 33 * S / 10, 10);
    let a = c.ev("presend_live_predl7_arm");
    assert_eq!((a[0]["live_skip"].as_str(), c.p.armed.len()), (Some("predl7_no_account"), 0));
    // the account holds far less than the position the rule sees (the tokens are elsewhere): no live window either
    let mut c = Ctx::new(&GUARDED);
    c.list(h); c.mode(Mode::Live);
    c.tb.insert((mint(1), h), 0);
    let mut tk = Tk::new(1); c.launches.push(tk.launch.clone());
    let dev = tk.buy(CREATOR, 3 * S / 10); c.tx(1000, 1, vec![dev], vec![tk.create()]);
    for i in 0..5u8 { let e = tk.buy(w(0xE0 + i), S); c.tx(1001, 2 + i as u64, vec![e], vec![]); }
    let e = tk.buy(h, 33 * S / 10);
    let mut sig = [0x44u8; 64]; sig[1] = 9;
    arbx::feeds::tbal_note(&sig, vec![arbx::feeds::TokBal { mint: tk.mint, owner: h, acct: tacct(&h, &tk.mint), amount: e.tok / 2 }]);
    c.tb_skip.push(h);
    c.tx_as(1010, 50, sig, None, vec![e], vec![]);
    assert_eq!(c.ev("presend_live_predl7_arm")[0]["live_skip"], "predl7_no_account");
    // without the true-balance book (--presend-live-tbal off) a guarded live arms nothing; unguarded arms without the instruction
    let mut c = Ctx::new(&ON);
    c.list(h); c.mode(Mode::Live);
    c.token(1, h, 33 * S / 10, 10);
    assert_eq!(c.ev("presend_live_predl7_arm")[0]["live_skip"], "predl7_no_account");
    let mut c = Ctx::new(&UNG);
    c.list(h); c.mode(Mode::Live);
    c.token(1, h, 33 * S / 10, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().unwrap();
    assert!(c.swin(id).unwrap().pd7.unwrap().hold.is_none());
    // the REALIZED line's tag comes from the kind
    assert_eq!(kind_line("  PRESEND LIVE REALIZED x +0.010000 SOL (tx: 1/1 buy tx(s), 1/1 sell tx(s))".into(), Some("predl7")), "  PRESEND LIVE REALIZED x +0.010000 SOL (tx: 1/1 buy tx(s), 1/1 sell tx(s)) [predl7]");
    assert_eq!(kind_line("  PRESEND LIVE REALIZED x".into(), None), "  PRESEND LIVE REALIZED x");
}

// ===================================================================================================================
// dip54 (11-20, owner: "should we increase hold time for pd7?" -> build it): a LIVE PD7 position's slot timer is a setting:
// --presend-live-predl7-exit-slots N (1..40, default the rule's 1) and the hot control key "predl7_exit_slots". Paper records keep the
// rule's 1-slot exit; without the flag and the key every record, line and state hash is dip53's.
// ===================================================================================================================
#[test]
fn dip54_exit_key_parse_and_flag() {
    assert_eq!(ctl_parse_exit(br#"{"predl7": "live"}"#), Ok(None));
    assert_eq!(ctl_parse_exit(br#"{"predl7_exit_slots": null}"#), Ok(None));
    assert_eq!(ctl_parse_exit(br#"{"predl7_exit_slots": 3, "whale": "live"}"#), Ok(Some(3)));
    assert_eq!(ctl_parse_exit(br#"{"predl7_exit_slots": 40}"#), Ok(Some(40)));
    for bad in [&br#"{"predl7_exit_slots": 0}"#[..], br#"{"predl7_exit_slots": 41}"#, br#"{"predl7_exit_slots": "3"}"#, br#"{"predl7_exit_slots": 2.5}"#, br#"{"predl7_exit_slots": -1}"#, b"{not json"] {
        assert!(ctl_parse_exit(bad).is_err(), "{}", String::from_utf8_lossy(bad));
    }
    // the other readers of the same control file take the new key without an error
    assert!(psctl47::ctl47_parse(br#"{"predl7_exit_slots": 3, "predl7": "live", "rearm_fleet": "log"}"#).is_ok());
    assert!(ps43::ctl43_parse(br#"{"predl7_exit_slots": 3, "predl7": "live", "breaker": "log"}"#).is_ok());
    assert!(ctl_parse(br#"{"predl7_exit_slots": 3, "predl7": "live"}"#) == Ok(Some(Mode::Live)));
    // the flag: known, 1..40, needs the rule on; absent = None (the rule's 1 slot)
    assert_eq!(cfg(&["--presend-live-predl7", "on"]).unwrap().unwrap().pd7.exit_slots, None);
    let c = cfg(&["--presend-live-predl7", "on", "--presend-live-predl7-exit-slots", "3"]).unwrap().unwrap();
    assert_eq!((c.pd7.exit_slots, c.pd7.json()["exit_slots"].as_u64()), (Some(3), Some(3)));
    assert!(cfg(&["--presend-live-predl7", "on"]).unwrap().unwrap().pd7.json().get("exit_slots").is_none(), "no flag: dip53's start record");
    for bad in ["0", "41", "x", "2.5"] { assert!(cfg(&["--presend-live-predl7", "on", "--presend-live-predl7-exit-slots", bad]).is_err(), "{bad}"); }
    assert!(cfg(&["--presend-live-predl7-exit-slots", "3"]).unwrap_err().to_string().contains("needs --presend-live-predl7 on"));
}

#[test]
fn dip54_live_hold_follows_flag_and_hot_key() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x81);
    // the run's own timer is 6 slots: a predl7 position must leave at ITS 3
    let mut c = Ctx::with(cfg_p(&["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on", "--presend-live-predl7-size-sol", "0.5", "--presend-live-predl7-k", "9",
        "--presend-live-predl7-exit-slots", "3"], arbx::presend::Params { whale_pct: 12.0, exit_slots: 6, tp: 0.10, sl: 0.20, ..Default::default() }).unwrap().unwrap());
    c.list(h);
    c.mode(Mode::Live);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let a = c.ev("presend_live_predl7_arm");
    let id = a[0]["w"].as_u64().expect("armed live");
    assert_eq!(c.p.pd7_exit(id), Some((3, 0)), "the start flag");
    assert_eq!(c.p.fs_map().get("predl7_exit_slots").and_then(|v| v.as_u64()), Some(3), "the filter state names a non-rule hold");
    // the hot key: 2 -> the window's positions follow; a bad value is refused and keeps it; absent -> back to the start flag
    c.p.pd7_exit_apply(ctl_parse_exit(br#"{"predl7_exit_slots": 2}"#), "test"); c.pump();
    assert_eq!(c.p.pd7_exit(id), Some((2, 0)));
    let m = c.ev("presend_live_ledger_mode");
    assert!(m.iter().any(|r| r["ok"] == true && r["dip54"]["predl7_exit_slots"] == 2 && r["was"]["dip54"]["predl7_exit_slots"] == 3), "{m:?}");
    c.p.pd7_exit_apply(ctl_parse_exit(br#"{"predl7_exit_slots": 99}"#), "test"); c.pump();
    assert_eq!(c.p.pd7_exit(id), Some((2, 0)));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "predl7_exit_slots" && r["kept"] == 2));
    c.p.pd7_exit_apply(ctl_parse_exit(br#"{"predl7": "live"}"#), "test"); c.pump();
    assert_eq!(c.p.pd7_exit(id), Some((3, 0)), "key removed: the start value");
    // fill at 1013; nothing at +1 and +2; the exit at the first tick of slot 1016 = fill slot + 3
    c.clock(1012);
    let e = tk.sell_tok(h, tok * 3 / 10); c.tx(1012, 5, vec![e], vec![]);
    let sg = c.att(id, tk.mint, 1012);
    c.clock(1013);
    let e = tk.buy(USER, 493_827_160);
    c.tx_as(1013, 40, sg, Some(USER), vec![e], vec![]);
    assert_eq!(c.ev("presend_live_fill").len(), 1);
    c.clock(1014); c.clock(1015);
    assert!(c.ev("presend_live_exit").is_empty(), "still held at +1 and +2");
    c.clock(1016);
    let x = c.ev("presend_live_exit");
    assert_eq!((x.len(), x[0]["why"].as_str(), x[0]["slots_held"].as_i64(), x[0]["w"].as_u64()), (1, Some("time-limit"), Some(3), Some(id)), "{:?}", x);
}

#[test]
fn dip54_default_is_the_rules_one_slot() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = Ctx::new(&["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on"]);
    assert_eq!(c.pd().exit_live, 1);
    assert!(!c.p.fs_map().contains_key("predl7_exit_slots"), "the rule's hold: dip53's filter state (its hash unchanged)");
    c.p.pd7_exit_apply(Ok(None), "test"); c.pump();
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip54").is_none()), "no change, no record");
}

/// dip56 (the two dip54 defects): (a) a PD7 position never shortens the engine loop's feed wait (held past the run's exit ms it turned
/// the wait into a zero-wait spin until its slot timer); (b) the wall-clock backstop respects the PD7 hold: a hold longer than the
/// run's exit slots is no longer sold early by the clock, a hold not longer keeps exactly the run's limit; the start names the limits
#[test]
fn dip56_pd7_hold_wall_and_feed_wait() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // (b) the limit, pure: the run's (exit slots 5: 5,000 ms) for a hold <= 5 slots; the hold's own above it; the dead-man's short form too
    let run = ps43::st::wall_ms(5, false);
    assert_eq!((run, pd7_wall_ms(run, 1, false), pd7_wall_ms(run, 3, false), pd7_wall_ms(run, 5, false), pd7_wall_ms(run, 6, false), pd7_wall_ms(run, 40, false)), (5_000, 5_000, 5_000, 5_000, 5_400, 19_000));
    let run_dm = ps43::st::wall_ms(5, true);
    assert_eq!((run_dm, pd7_wall_ms(run_dm, 3, true), pd7_wall_ms(run_dm, 40, true)), (1_675, 1_675, 9_200));
    let h = w(0x81);
    // the run: exit slots 2 (wall 3,800 ms), ms timer 300 ms, exact exit on; PD7 holds 30 slots
    let mut c = Ctx::with(cfg_p(&["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on", "--presend-live-predl7-size-sol", "0.5", "--presend-live-predl7-exit-slots", "30",
        "--presend-live-exit-ms", "300", "--presend-live-exact-exit", "on"], arbx::presend::Params { whale_pct: 12.0, exit_slots: 2, ..Default::default() }).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.starts_with("DIP56 PD7 exits") && l.contains("slot timer 30 slot(s)") && l.contains("wall-clock backstop 15000 ms (its own hold's: the run's 3800 ms would sell a 30-slot hold early)")), "{:?}", c.lines.iter().filter(|l| l.contains("DIP56")).collect::<Vec<_>>());
    c.list(h);
    c.mode(Mode::Live);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().expect("armed live");
    assert_eq!((c.p.pd7_exit(id), c.p.pd7_wall(id), c.p.wall43()), (Some((30, 0)), Some(15_000), 3_800));
    c.clock(1012);
    let e = tk.sell_tok(h, tok * 3 / 10); c.tx(1012, 5, vec![e], vec![]);
    let sg = c.att(id, tk.mint, 1012);
    c.clock(1013);
    let e = tk.buy(USER, 493_827_160);
    c.tx_as(1013, 40, sg, Some(USER), vec![e], vec![]);
    assert_eq!(c.ev("presend_live_fill").len(), 1);
    // (a) the run's 300 ms timer is not PD7's: no wake-up is asked for it, before or after the 300 ms
    assert!(c.p.cfg.exact_exit && c.p.cfg.exit_ms == 300 && c.p.next_exit_in().is_none());
    // (b) the position as if opened 4 s ago (past the run's 3,800 ms): dip55 sold it here "time-limit-wall"; now it holds
    c.p.pos.get_mut(&tk.mint).unwrap().opened = Instant::now() - Duration::from_millis(4_000);
    assert!(c.p.next_exit_in().is_none(), "no zero-wait spin for the rest of the hold");
    c.clock(1020);
    assert!(c.ev("presend_live_exit").is_empty(), "held past the run's wall clock: {:?}", c.ev("presend_live_exit"));
    // ... until its own backstop (15 s), when the slot clock has not reached fill + 30
    c.p.pos.get_mut(&tk.mint).unwrap().opened = Instant::now() - Duration::from_millis(15_001);
    c.clock(1021);
    let x = c.ev("presend_live_exit");
    assert_eq!((x.len(), x[0]["why"].as_str(), x[0]["kind"].as_str()), (1, Some("time-limit-wall"), Some("predl7")));
    // a T2 position's wake-up is as before (the same run: the ms timer applies to it)
    // the hold changed by the hot key: the line names the new limits; a hold within the run's exit slots = the run's limit exactly
    c.p.pd7_exit_apply(ctl_parse_exit(br#"{"predl7_exit_slots": 2}"#), "test"); c.pump();
    assert_eq!(c.p.pd7_wall(id), Some(3_800));
    assert!(c.lines.iter().any(|l| l.starts_with("DIP56 PD7 exits") && l.contains("slot timer 2 slot(s)") && l.contains("wall-clock backstop 3800 ms (the run's own)")));
}

// ===================================================================================================================
// dip58 (11-22, owner after r102): the PD7 GROUP RISK gate (ps58_pd7grp.rs). The dip30 group-risk test (holders >= 2% with >= 5 holds
// at risk and 3-slot hazard >= 0.3, summed >= 6%) on the state BEFORE our buy, the trigger holder out: at the PD7 arm and every armed
// slot; live withholds the window's tries (the sender's one atomic), log records only. Off (the default) = dip57.
// ===================================================================================================================
mod dip58 {
    use super::*;
    use super::super::ps58_pd7grp as g8;

    fn hc(k: u8, pct: f64, risk: u32, hz3: f32) -> pl::HolderClock {
        pl::HolderClock { w: w(k), bal: (pct / 100.0 * pl::SUPPLY) as i64, age: 5, n: 6, p25: 0, p50: 0, p75: 0, h3: None, risk, hz3 }
    }
    const GRP: [&str; 6] = ["--presend-live-predl7", "on", "--presend-live-predl7-unguarded", "on", "--presend-live-ann", "on"];
    fn with_gate(mode: &str) -> Vec<&'static str> { let mut v = GRP.to_vec(); v.push("--presend-live-pd7-grp"); v.push(Box::leak(mode.to_string().into_boxed_str())); v }
    /// holds that make a wallet bought at 1001 risky (>= 5 at risk, hazard >= 0.3) at hold ages 9..=12 (slots 1010..=1013), safe from 13 (1014)
    const RISKY: [u32; 6] = [12, 12, 12, 13, 13, 13];

    #[test]
    fn dip58_rule_pure() {
        let c = g8::GrpCfg { start: Some(g8::GMode::Live), ..g8::GrpCfg::off() };
        let trig = w(0x01);
        // three risky 2.9% holders: 8.7% -> block; the trigger itself risky and 10% is never counted
        let v = g8::verdict(&[hc(0x01, 10.0, 9, 0.9), hc(0x02, 2.9, 5, 0.3), hc(0x03, 2.9, 6, 0.5), hc(0x04, 2.9, 16, 1.0)], &trig, &c);
        assert!(v.block && (v.pct - 8.7).abs() < 1e-6 && v.members.len() == 3 && !v.members.iter().any(|m| m.0 == trig), "{v:?}");
        // the annotation's sum would have blocked with the trigger in: the gate must not (2.9 + 2.9 = 5.8 < 6)
        let v = g8::verdict(&[hc(0x01, 10.0, 9, 0.9), hc(0x02, 2.9, 5, 0.3), hc(0x03, 2.9, 6, 0.5)], &trig, &c);
        assert!(!v.block && (v.pct - 5.8).abs() < 1e-6);
        // each threshold: risk 4, hazard 0.29, a 1.9% holder are no members; exactly 6.0% blocks
        let v = g8::verdict(&[hc(0x02, 3.0, 4, 0.9), hc(0x03, 3.0, 9, 0.29), hc(0x04, 1.9, 9, 0.9)], &trig, &c);
        assert!(!v.block && v.members.is_empty() && v.pct == 0.0, "{v:?}");
        let v = g8::verdict(&[hc(0x02, 3.0, 5, 0.3), hc(0x03, 3.0, 5, 0.3)], &trig, &c);
        assert!(v.block && v.pct >= 6.0 - 1e-9, "{v:?}");
        // the thresholds are settings
        let c2 = g8::GrpCfg { sum_pct: 9.0, risk: 6, hz3: 0.5, min_pct: 2.95, ..c.clone() };
        let v = g8::verdict(&[hc(0x02, 2.9, 9, 0.9), hc(0x03, 3.0, 6, 0.5), hc(0x04, 6.0, 5, 0.9), hc(0x05, 6.0, 6, 0.49)], &trig, &c2);
        assert!(!v.block && v.members.len() == 1 && v.members[0].0 == w(0x03), "{v:?}");
        // the sender's flag and the record's names
        assert!(g8::withhold(g8::GMode::Live, true) && !g8::withhold(g8::GMode::Live, false) && !g8::withhold(g8::GMode::Log, true));
        assert_eq!((g8::verdict_s(g8::GMode::Live, true, true), g8::verdict_s(g8::GMode::Log, true, true), g8::verdict_s(g8::GMode::Live, true, false), g8::verdict_s(g8::GMode::Live, false, true)),
            ("withhold", "would_withhold", "would_withhold", "pass"));
    }

    #[test]
    fn dip58_flags() {
        let c = cfg(&GRP).unwrap().unwrap();
        assert_eq!(c.g58, g8::GrpCfg::off());
        assert!(c.json().get("pd7_grp").is_none(), "off: dip57's run_start record");
        let c = cfg(&with_gate("log")).unwrap().unwrap();
        assert_eq!(c.g58, g8::GrpCfg { start: Some(g8::GMode::Log), min_pct: 2.0, risk: 5, hz3: 0.3, sum_pct: 6.0 });
        assert_eq!(c.json()["pd7_grp"]["mode"], "log");
        let mut a = with_gate("live");
        a.extend_from_slice(&["--presend-live-pd7-grp-min-pct", "3", "--presend-live-pd7-grp-risk", "6", "--presend-live-pd7-grp-hz3", "0.4", "--presend-live-pd7-grp-sum-pct", "8.5"]);
        let c = cfg(&a).unwrap().unwrap();
        assert_eq!(c.g58, g8::GrpCfg { start: Some(g8::GMode::Live), min_pct: 3.0, risk: 6, hz3: 0.4, sum_pct: 8.5 });
        assert_eq!(cfg(&with_gate("off")).unwrap().unwrap().g58, g8::GrpCfg::off());
        let bad: Vec<Vec<&str>> = vec![with_gate("on"), vec!["--presend-live-pd7-grp", "log", "--presend-live-ann", "on"], vec!["--presend-live-predl7", "on", "--presend-live-pd7-grp", "log"],
            { let mut v = GRP.to_vec(); v.extend_from_slice(&["--presend-live-pd7-grp-sum-pct", "6"]); v }, { let mut v = with_gate("live"); v.extend_from_slice(&["--presend-live-pd7-grp-risk", "5.5"]); v },
            { let mut v = with_gate("live"); v.extend_from_slice(&["--presend-live-pd7-grp-hz3", "0"]); v }, { let mut v = with_gate("live"); v.extend_from_slice(&["--presend-live-pd7-grp-sum-pct", "x"]); v },
            { let mut v = with_gate("live"); v.push("--presend-live-pd7-grp-min-pct"); v }];
        for b in bad { assert!(cfg(&b).is_err(), "{b:?} must be refused"); }
        assert!(cfg(&["--presend-live-predl7", "on", "--presend-live-pd7-grp", "live"]).unwrap_err().to_string().contains("--presend-live-ann on"));
        let no_live: Vec<String> = ["snipe_engine", "--dip", "--live", "--presend-shadow", "--presend-live-pd7-grp", "log"].iter().map(|s| s.to_string()).collect();
        assert!(Cfg::from_argv(&no_live, &arbx::presend::Params::default(), true, S).unwrap_err().to_string().contains("needs --presend-live"));
        let known = src_flags("\"");
        for f in D58FLAGS { assert!(known.contains(f), "{f} unknown to check_flags"); }
        let mut a = with_gate("live");
        a.extend_from_slice(&["--presend-live-pd7-grp-sum-pct", "6.0"]);
        assert!(check_flags(&args(&a)).is_ok());
        assert!(check_flags(&args(&["--presend-live-pd7-group", "live"])).is_err());
    }

    #[test]
    fn dip58_key_parse() {
        assert_eq!(g8::ctl_parse(br#"{"predl7": "live"}"#), Ok(None));
        assert_eq!(g8::ctl_parse(br#"{"pd7_grp": null}"#), Ok(None));
        assert_eq!(g8::ctl_parse(br#"{"pd7_grp": "log"}"#), Ok(Some(g8::GMode::Log)));
        assert_eq!(g8::ctl_parse(br#"{"pd7_grp": "live", "predl7": "live"}"#), Ok(Some(g8::GMode::Live)));
        for bad in [&br#"{"pd7_grp": "off"}"#[..], br#"{"pd7_grp": "on"}"#, br#"{"pd7_grp": true}"#, b"{", b"[]"] { assert!(g8::ctl_parse(bad).is_err(), "{}", String::from_utf8_lossy(bad)); }
        // the other readers of the same file take the new key without an error
        assert!(psctl47::ctl47_parse(br#"{"pd7_grp": "live", "rearm_fleet": "log"}"#).is_ok());
        assert!(ps43::ctl43_parse(br#"{"pd7_grp": "live", "breaker": "log"}"#).is_ok());
        assert_eq!(ctl_parse(br#"{"pd7_grp": "live", "predl7": "live"}"#), Ok(Some(Mode::Live)));
        assert_eq!(ctl_parse_exit(br#"{"pd7_grp": "live", "predl7_exit_slots": 2}"#), Ok(Some(2)));
    }

    /// a live PD7 window on token 1 (holder `h` buys 3.3 SOL at 1010): `risky` of the five 1-SOL buyers have risky clocks; the trigger too
    fn live_window(gate: &str, risky: u8) -> (Ctx, u64, Tk, u64, Pk) {
        let h = w(0x61);
        let mut c = Ctx::with(cfg(&with_gate(gate)).unwrap().unwrap());
        c.list(h);
        c.mode(Mode::Live);
        for i in 0..risky { c.p.det.clock_preload(w(0xE0 + i), pl::Holds::from_holds(&RISKY, 900)); }
        c.p.det.clock_preload(h, pl::Holds::from_holds(&[1, 1, 1, 2, 2, 2], 900));
        let (tk, tok) = c.token(1, h, 33 * S / 10, 10);
        let a = c.ev("presend_live_predl7_arm");
        let id = a[0]["w"].as_u64().expect("armed live");
        (c, id, tk, tok, h)
    }

    #[test]
    fn dip58_live_withholds_then_recheck_releases() {
        let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let (mut c, id, tk, _tok, h) = live_window("live", 3);
        assert!(c.lines.iter().any(|l| l.starts_with("DIP58 PD7 GROUP RISK gate: live")), "{:?}", c.lines);
        let g = c.ev("presend_live_pd7_grp");
        assert_eq!(g.len(), 1, "one record at the arm");
        let r = &g[0];
        assert_eq!((r["at"].as_str(), r["verdict"].as_str(), r["mode"].as_str(), r["w"].as_u64(), r["slot"].as_u64(), r["holders"].as_array().map(|a| a.len())), (Some("arm"), Some("withhold"), Some("live"), Some(id), Some(1010), Some(3)), "{r}");
        assert!(r["pct"].as_f64().unwrap() >= 6.0 && !r["holders"].as_array().unwrap().iter().any(|x| x["w"] == b58(&h)), "the trigger holder is out: {r}");
        // the sender: one flag; att_limit refuses every try of this window before any other work
        let sw = c.swin(id).unwrap();
        let x = sw.pd7.as_ref().unwrap();
        assert!(x.grp.load(Ordering::Relaxed));
        assert_eq!(ps52_predl7::att_limit(x, sw.vsol, sw.vtok, sw.spend, sw.fr), Err("pd7_grp_withheld"));
        // still blocked at 1011..1013 (no new record: no change), released at 1014 (the clocks' hold ages pass 12): a change record
        for s in 1011..=1013 { c.clock(s); assert!(c.swin(id).unwrap().pd7.unwrap().grp.load(Ordering::Relaxed), "slot {s}"); }
        assert_eq!(c.ev("presend_live_pd7_grp").len(), 1);
        c.clock(1014);
        let g = c.ev("presend_live_pd7_grp");
        assert_eq!(g.len(), 2);
        assert_eq!((g[1]["at"].as_str(), g[1]["verdict"].as_str(), g[1]["was"].as_str(), g[1]["slot"].as_u64(), g[1]["w"].as_u64()), (Some("slot"), Some("pass"), Some("withhold"), Some(1014), Some(id)));
        let sw = c.swin(id).unwrap();
        assert!(!sw.pd7.as_ref().unwrap().grp.load(Ordering::Relaxed));
        assert!(ps52_predl7::att_limit(sw.pd7.as_ref().unwrap(), sw.vsol, sw.vtok, sw.spend, sw.fr) != Err("pd7_grp_withheld"));
        // the window's end: its disarm record carries the gate's summary; the end record the counters
        c.p.disarm(id, "test_end"); c.pump();
        let d = c.ev("presend_live_disarm");
        let dg = &d.iter().find(|r| r["w"].as_u64() == Some(id)).expect("disarm record")["predl7"]["pd7_grp"];
        assert_eq!((dg["checks"].as_u64(), dg["slots_block"].as_u64(), dg["last"].as_str()), (Some(5), Some(4), Some("pass")), "{dg}");
        let f = c.p.pd7_finish().unwrap();
        let fg = &f["pd7_grp"];
        assert_eq!((fg["arms"].as_u64(), fg["arms_block"].as_u64(), fg["live_arms_block"].as_u64(), fg["windows_block_any"].as_u64(), fg["slots_block"].as_u64(), fg["flips"].as_u64(), fg["rechecks"].as_u64()),
            (Some(1), Some(1), Some(1), Some(1), Some(4), Some(1), Some(4)), "{fg}");
        assert!(c.p.g58_status().contains("PD7 GRP LIVE"));
        let _ = tk;
    }

    #[test]
    fn dip58_two_risky_holders_pass() {
        let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let (c, id, _tk, _tok, _h) = live_window("live", 1);
        let g = c.ev("presend_live_pd7_grp");
        assert_eq!((g[0]["verdict"].as_str(), g[0]["block"].as_bool()), (Some("pass"), Some(false)), "one 3.2% holder < 6%: {}", g[0]);
        assert!(!c.swin(id).unwrap().pd7.unwrap().grp.load(Ordering::Relaxed));
        assert!(!c.lines.iter().any(|l| l.contains("PRESEND LIVE PD7 GROUP")), "no line for a pass");
    }

    #[test]
    fn dip58_log_sends_and_marks_the_fill() {
        let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let (mut c, id, mut tk, tok, h) = live_window("log", 2);
        let g = c.ev("presend_live_pd7_grp");
        assert_eq!((g[0]["verdict"].as_str(), g[0]["mode"].as_str()), (Some("would_withhold"), Some("log")));
        assert!(!c.swin(id).unwrap().pd7.unwrap().grp.load(Ordering::Relaxed), "log: the sender is not told");
        assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE PD7 GROUP w") && l.contains("WOULD_WITHHOLD (log)")));
        // a fill at 1013 (blocked at every check so far): its record says so
        c.clock(1012);
        let e = tk.sell_tok(h, tok * 3 / 10); c.tx(1012, 5, vec![e], vec![]);
        let sg = c.att(id, tk.mint, 1012);
        c.clock(1013);
        let e = tk.buy(USER, 493_827_160);
        c.tx_as(1013, 40, sg, Some(USER), vec![e], vec![]);
        let f = c.ev("presend_live_fill");
        assert_eq!(f.len(), 1);
        let fg = &f[0]["pd7_grp"];
        assert_eq!((fg["verdict"].as_str(), fg["block"].as_bool(), fg["slots_block"].as_u64()), (Some("would_withhold"), Some(true), Some(3)), "{fg}");
        assert_eq!(c.p.pd7_finish().unwrap()["pd7_grp"]["fills_block"].as_u64(), Some(1));
    }

    #[test]
    fn dip58_hot_key() {
        let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let (mut c, id, _tk, _tok, _h) = live_window("log", 3);
        assert_eq!(c.p.fs_map().get("pd7_grp").and_then(|v| v.as_str()), Some("log"));
        let flag = || -> bool { false };
        let _ = flag;
        c.p.g58_ctl_apply(g8::ctl_parse(br#"{"pd7_grp": "live"}"#), "test"); c.pump();
        assert!(c.swin(id).unwrap().pd7.unwrap().grp.load(Ordering::Relaxed), "log -> live: the armed window is withheld at once");
        assert_eq!(c.p.fs_map().get("pd7_grp").and_then(|v| v.as_str()), Some("live"));
        let m = c.ev("presend_live_ledger_mode");
        assert!(m.iter().any(|r| r["ok"] == true && r["dip58"]["pd7_grp"] == "live" && r["was"]["dip58"]["pd7_grp"] == "log"), "{m:?}");
        c.p.g58_ctl_apply(g8::ctl_parse(br#"{"pd7_grp": "maybe"}"#), "test"); c.pump();
        assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "pd7_grp" && r["kept"] == "live"));
        assert!(c.swin(id).unwrap().pd7.unwrap().grp.load(Ordering::Relaxed));
        c.p.g58_ctl_apply(g8::ctl_parse(br#"{"predl7": "live"}"#), "test"); c.pump();
        assert!(!c.swin(id).unwrap().pd7.unwrap().grp.load(Ordering::Relaxed), "the key removed: the start mode (log)");
        // the control FILE: read with the predl7 key at the start and on its change
        let f = std::env::temp_dir().join(format!("dip58-ctl-{}.json", std::process::id()));
        std::fs::write(&f, br#"{"predl7": "live", "pd7_grp": "live"}"#).unwrap();
        let fs = f.to_string_lossy().to_string();
        let mut a = with_gate("log");
        a.extend_from_slice(&["--presend-live-ledger-control", Box::leak(fs.clone().into_boxed_str()), "--presend-live-wh-loss", "2:0.2"]);
        let mut c = Ctx::with(cfg(&a).unwrap().unwrap());
        assert_eq!(c.p.g58_fs(), Some("live"), "the file's key at the start");
        assert!(c.lines.iter().any(|l| l.starts_with("DIP47 CONTROL KEYS") && l.contains("pd7_grp (dip58")), "{:?}", c.lines);
        std::fs::write(&f, br#"{"predl7": "live"}"#).unwrap();
        c.p.pd7_ctl_check(true); c.pump();
        assert_eq!(c.p.g58_fs(), Some("log"));
        std::fs::remove_file(&f).unwrap();
        // the flag off: the key is ignored (no state, no record, no filter-state key)
        std::fs::write(&f, br#"{"predl7": "live", "pd7_grp": "live"}"#).unwrap();
        let mut a = GRP.to_vec();
        a.extend_from_slice(&["--presend-live-ledger-control", Box::leak(fs.clone().into_boxed_str()), "--presend-live-wh-loss", "2:0.2"]);
        let mut c = Ctx::with(cfg(&a).unwrap().unwrap());
        c.p.g58_ctl_apply(Ok(Some(g8::GMode::Live)), "test"); c.pump();
        assert!(c.p.g58_fs().is_none() && !c.p.fs_map().contains_key("pd7_grp"));
        assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip58").is_none() && r["key"] != "pd7_grp"));
        assert!(!c.lines.iter().any(|l| l.contains("DIP58") || l.contains("pd7_grp")));
        assert!(c.p.pd7_finish().unwrap().get("pd7_grp").is_none(), "off: dip57's end record");
        std::fs::remove_file(&f).unwrap();
    }

    /// PD7 in log mode (paper arms): each arm gets its verdict record (no window, nothing to withhold)
    #[test]
    fn dip58_paper_arm_record() {
        let h = w(0x61);
        let mut c = Ctx::with(cfg(&with_gate("live")).unwrap().unwrap());
        c.list(h);
        for i in 0..3 { c.p.det.clock_preload(w(0xE0 + i), pl::Holds::from_holds(&RISKY, 900)); }
        let _ = c.token(1, h, 33 * S / 10, 10);
        let g = c.ev("presend_live_pd7_grp");
        assert_eq!(g.len(), 1);
        assert_eq!((g[0]["verdict"].as_str(), g[0]["pd7_mode"].as_str(), g[0].get("w").is_none()), (Some("would_withhold"), Some("log"), true));
        assert!(c.p.sh.wins.lock().unwrap().is_empty());
    }

    /// the golden tapes with PD7 on in log mode: the gate in log adds only its own records / keys / lines (every other record identical)
    #[test]
    fn dip58_gate_log_changes_nothing_else() {
        let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        arbx::feeds::own_fail_watch(USER);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _g = rt.enter();
        let par = format!("{}/testdata/presend_parity.json", env!("CARGO_MANIFEST_DIR"));
        let Ok(raw) = std::fs::read_to_string(&par) else { eprintln!("presend_parity.json missing: skipped"); return };
        let par: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let mut users = std::collections::BTreeSet::new();
        fn walk(v: &serde_json::Value, out: &mut std::collections::BTreeSet<String>) {
            match v {
                serde_json::Value::String(s) if (32..=44).contains(&s.len()) && bs58::decode(s).into_vec().is_ok_and(|b| b.len() == 32) => { out.insert(s.clone()); }
                serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                serde_json::Value::Object(o) => o.values().for_each(|x| walk(x, out)),
                _ => {}
            }
        }
        walk(&par, &mut users);
        let mut ws = serde_json::Map::new();
        for u in &users { ws.insert(u.clone(), serde_json::json!([[10, 2_500_000_000u64, 2, "0000000000000001"], [20, 2_500_000_000u64, 3, "0000000000000002"]])); }
        let pre = std::env::temp_dir().join(format!("dip58-golden-pre-{}.json", std::process::id())).to_string_lossy().to_string();
        std::fs::write(&pre, serde_json::json!({"predl7_hist": 1, "slot": 20, "wallets": ws}).to_string()).unwrap();
        let pre_s: &'static str = Box::leak(pre.clone().into_boxed_str());
        let strip = |l: &str| -> Option<String> {
            if l.contains("DIP58") || l.contains("PD7 GROUP") { return None; }
            // the status line's gate part
            let cut;
            let l = match l.find(" | PD7 GRP ") { Some(i) => { let j = l[i..].find(" (block ").and_then(|k| l[i + k..].find(')').map(|e| i + k + e + 1)).unwrap(); cut = format!("{}{}", &l[..i], &l[j..]); cut.as_str() } None => l };
            let (tag, body) = l.split_at(2);
            if tag != "R " && tag != "F " { return Some(l.to_string()); }
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
            if v["ev"] == "presend_live_pd7_grp" { return None; }
            fn deep(v: &mut serde_json::Value) {
                match v {
                    serde_json::Value::Object(o) => { o.remove("pd7_grp"); o.remove("fh"); o.remove("fv"); for x in o.values_mut() { deep(x); } }
                    serde_json::Value::Array(a) => a.iter_mut().for_each(deep),
                    _ => {}
                }
            }
            deep(&mut v);
            if v["ev"] == "presend_live_filter_state" { return None; }
            Some(format!("{tag}{v}"))
        };
        let (mut n_grp, mut n_arm) = (0usize, 0usize);
        for (tag, ps, fe) in [(1u8, arbx::presend::Params::default(), 7u64), (2, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, 5), (3, arbx::presend::Params::default(), 0)] {
            let base: Vec<&'static str> = vec!["--presend-live-predl7", "on", "--presend-live-predl7-preload", pre_s, "--presend-live-ann", "on"];
            let a = dip26_tests::golden_pass(tag, &base, ps.clone(), fe).unwrap();
            let mut ex = base.clone(); ex.extend_from_slice(&["--presend-live-pd7-grp", "log"]);
            let b = dip26_tests::golden_pass(tag, &ex, ps, fe).unwrap();
            n_grp += b.iter().filter(|l| l.contains("\"presend_live_pd7_grp\"")).count();
            n_arm += b.iter().filter(|l| l.contains("\"presend_live_predl7_arm\"")).count();
            let (a, b): (Vec<String>, Vec<String>) = (a.iter().filter_map(|l| strip(l)).collect(), b.iter().filter_map(|l| strip(l)).collect());
            assert_eq!(a.len(), b.len(), "pass {tag}");
            for (x, y) in a.iter().zip(&b) { assert_eq!(x, y, "pass {tag}: a record / line differs with the gate in log"); }
        }
        let _ = std::fs::remove_file(&pre);
        eprintln!("dip58 golden: {n_grp} presend_live_pd7_grp records; every other record identical");
        // the parity tapes arm no PD7 window (0 arms with dip52's golden preload too): this pins "gate on, log = every other record and
        // line identical"; the gate's own records are covered by the Ctx tests above
        assert_eq!(n_grp, n_arm, "one gate record per PD7 arm");
    }
}

// dip62f (the PD7 size hot key): its own file, a child of this one (it uses these helpers)
#[path = "dip62f_pd7_tests.rs"]
mod dip62f;

// dip62i (the PD7 rival gate "pd7_rival"): its own file, a child of this one (it uses these helpers)
#[path = "dip62i_tests.rs"]
mod dip62i;

// dip62j (the circuit breaker's percent threshold and "breaker_spec"): its own file, a child of this one (it uses these helpers)
#[path = "dip62j_tests.rs"]
mod dip62j;

// dip62k (the PD7 value-list arms "pd7v6" / "pd7v4"): its own file, a child of this one (it uses these helpers)
#[path = "dip62k_tests.rs"]
mod dip62k;

// dip62l (the TOOLMARK filter "toolmark"): its own file, a child of this one (it uses these helpers)
#[path = "dip62l_tests.rs"]
mod dip62l;

// dip62m (the SPLIT / DEVX arm kinds on the PD7 machinery): its own file, a child of this one (it uses these helpers)
#[path = "dip62m_tests.rs"]
mod dip62m;

// dip62m part 3 (the botdepth key fix, the older arms' hot keys, the kill switch / profit lock keys): a child of this one
#[path = "dip62n_tests.rs"]
mod dip62n;

// dip62n (the HM1 arm kind, the HOLDER MODEL, on the PD7 machinery): its own file, a child of this one (it uses these helpers)
#[path = "dip62n_hm1_tests.rs"]
mod dip62n_hm1;
