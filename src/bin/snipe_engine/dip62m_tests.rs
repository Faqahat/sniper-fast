// ===================================================================================================================
// dip62m tests (a child of dip52_tests: its helpers): the SPLIT and DEVX arm kinds on the PD7 machinery.
//   the rules (src/predl7m.rs): SPLIT's arm conditions each on / off, the cancel in sa / sa + 1, the send slots, the ref band, the
//     0.85 stop, the rival gate / no tap / the cap, the limit's arithmetic on a hand-computed example, the paper with both exits;
//     DEVX's arm (create slot, >= 2%), the delay, the 1.5% full-exit rule, the 2/3 min-out, the early exit, the 150-slot window
//   the engine (ps62m.rs): the flags (known to the start-up check), the list files (parse, reload, a bad file), the hot keys (held
//     "live", bad values, sizes, exits), LOG sends nothing and writes the records, LIVE arms a real window at the first send slot
//     with the right ceiling in the Lighthouse instruction and the right min-out, the exit slots, the one-position cap across
//     kinds, the T2 take-over, the blocklist exception for DEVX, never live unguarded / without the account, OFF = dip62l
// ===================================================================================================================
use super::*;
use super::super::ps62m::{self, ctl_parse as m_parse, devx_list_parse, split_list_parse, MCfg};
use super::super::ps55_mh1::Kv;
use arbx::predl7m as pm;

const SP: pm::SParams = pm::SParams::DEFAULT;
const DP: pm::DParams = pm::DParams::DEFAULT;
const MP: pm::MParams = pm::MParams::DEFAULT;

// ---- the rules, pure ---------------------------------------------------------------------------------------------------

#[test]
fn dip62m_split_rule_pure() {
    // ARM: sold >= 10% and < 70% of what it held, rem >= 4% of supply, age >= 5 slots (each condition on / off)
    assert_eq!(pm::split_arm(1e14, 0.9e14, 5, &SP), Ok(()), "exactly 10% sold");
    assert_eq!(pm::split_arm(1e14, 0.91e14, 5, &SP), Err("sold_small"));
    assert_eq!(pm::split_arm(2e14, 0.61e14, 5, &SP), Ok(()), "69.5% sold");
    assert_eq!(pm::split_arm(2e14, 0.6e14, 5, &SP), Err("sold_big"), "exactly 70% is too much");
    assert_eq!(pm::split_arm(1e14, 0.4e14, 5, &SP), Ok(()), "rem exactly 4% of supply");
    assert_eq!(pm::split_arm(1e14, 0.39e14, 5, &SP), Err("rem_small"));
    assert_eq!((pm::split_arm(1e14, 0.5e14, 4, &SP), pm::split_arm(1e14, 0.5e14, 5, &SP)), (Err("young"), Ok(())));
    assert_eq!((pm::split_arm(0.0, 0.0, 9, &SP), pm::split_arm(1e14, 1e14, 9, &SP), pm::split_arm(1e14, 1.1e14, 9, &SP)), (Err("no_sale"), Err("no_sale"), Err("no_sale")));
    // the holder check's ceiling: floor(0.5 x rem)
    assert_eq!((pm::split_half(4.7e13, 0.5), pm::split_half(5.0, 0.5), pm::split_half(3.0, 0.5), pm::split_half(0.0, 0.5)), (23_500_000_000_000, 2, 1, 0));
    // ONE SLOT: send / band / stop / rival gate / no tap / the cap
    assert_eq!(pm::split_slot(60e9, 60e9, false, Some(3), &SP), (true, None, false), "more than 2 rivals: send");
    assert_eq!(pm::split_slot(60e9, 60e9, false, Some(2), &SP), (false, Some("rival_gate"), false), "2 rivals is not MORE than 2");
    assert_eq!(pm::split_slot(60e9, 60e9, false, Some(0), &SP), (false, Some("rival_gate"), false));
    assert_eq!(pm::split_slot(60e9, 60e9, false, None, &SP), (false, Some("no_tap"), false), "no rival tap: not sent, in the paper and live alike");
    // the gate's own parameter: more than N; 0 = any rival; off (-1) = sent with or without a tap
    let g = |n: i32| pm::SParams { rivals_min: n, ..SP };
    assert_eq!((pm::split_slot(60e9, 60e9, false, Some(1), &g(0)).0, pm::split_slot(60e9, 60e9, false, Some(0), &g(0)).1, pm::split_slot(60e9, 60e9, false, Some(5), &g(5)).1, pm::split_slot(60e9, 60e9, false, Some(6), &g(5)).0), (true, Some("rival_gate"), Some("rival_gate"), true));
    assert_eq!((pm::split_slot(60e9, 60e9, false, None, &g(-1)), pm::split_slot(60e9, 60e9, false, Some(0), &g(-1))), ((true, None, false), (true, None, false)));
    // the band, the stop factor, the arm conditions follow their parameters
    let q = pm::SParams { ref_lo: 50.0, ref_hi: 55.0, stop: 0.95, sold_lo: 0.3, sold_hi: 0.5, rem_min_pct: 6.0, age_min: 20, half: 0.25, ..SP };
    assert_eq!((pm::split_slot(49.9e9, 50e9, false, Some(9), &q).1, pm::split_slot(55.1e9, 50e9, false, Some(9), &q).1, pm::split_slot(52e9, 52e9, false, Some(9), &q).0, pm::split_slot(52e9, 55e9, false, Some(9), &q)), (Some("band"), Some("band"), true, (false, Some("stop"), true)));
    assert_eq!((pm::split_arm(2e14, 1.5e14, 20, &q), pm::split_arm(2e14, 1.3e14, 20, &q), pm::split_arm(2e14, 1e14, 20, &q), pm::split_arm(1e14, 0.65e14, 20, &q), pm::split_arm(1e14, 0.59e14, 20, &q), pm::split_arm(2e14, 1.3e14, 19, &q)),
        (Err("sold_small"), Ok(()), Err("sold_big"), Ok(()), Err("rem_small"), Err("young")));
    assert_eq!(pm::split_half(4e13, q.half), 1e13 as u64);
    assert_eq!((pm::split_slot(35e9, 36e9, false, Some(9), &SP).0, pm::split_slot(34.9e9, 36e9, false, Some(9), &SP)), (true, (false, Some("band"), false)), "the band's low edge 35 SOL");
    assert_eq!((pm::split_slot(110e9, 110e9, false, Some(9), &SP).0, pm::split_slot(110.1e9, 110e9, false, Some(9), &SP)), (true, (false, Some("band"), false)), "the band's high edge 110 SOL");
    assert_eq!(pm::split_slot(50.9e9, 60e9, false, Some(9), &SP), (false, Some("stop"), true), "under 0.85 x the curve after the arming sale: for good");
    assert_eq!(pm::split_slot(51e9, 60e9, false, Some(9), &SP), (true, None, false), "exactly 0.85 x is not under it");
    assert_eq!(pm::split_slot(60e9, 60e9, true, Some(9), &SP), (false, Some("cap"), false));
    assert_eq!(pm::split_slot(50e9, 60e9, true, None, &SP), (false, Some("stop"), true), "the stop rule is decided first");
    assert_eq!(ps62m::live_wh(None), None);
    assert_eq!((ps62m::live_wh(Some("no_tap")), ps62m::live_wh(Some("band")), ps62m::live_wh(Some("rival_gate")), ps62m::live_wh(Some("cap"))), (Some("split_no_tap"), Some("split_band"), Some("split_rival_withheld"), None),
        "a live window does NOT send without the tap; the cap is the sender's own flag");
}

/// THE LIMIT's arithmetic on a hand-computed example (python3, exact fractions):
///   K = 30e9 lamports x 1,073,000,000e6 raw tokens = 3.219e25; ref = 60 SOL; rem = 5% of supply = 5e13 raw
///   floor = K / (K / ref + rem) = 3.219e25 / (5.365e14 + 5e13) = 54,884,910,485.93 lamports
///   limit = ref - 0.4 x (ref - floor) = 57,953,964,194.37
///   a 0.2 SOL try at 1.25% fee puts x = 2e8 / 1.0125 = 197,530,864.20 into the curve -> the curve BEFORE our buy must be <= limit - x =
///   57,756,433,330.18, where x buys (K / vl) x x / (vl + x) = 1,899,644,900,837.48 raw tokens -> min tokens out 1,899,644,900,837
#[test]
fn dip62m_split_limit_arithmetic() {
    assert_eq!(p7::K, 30e9 * 1_073_000_000e6, "the engine's own constant product");
    let (reference, rem) = (60e9, 5e13);
    let floor = pm::split_floor(reference, rem, p7::K);
    assert!((floor - 54_884_910_485.93).abs() < 0.01, "{floor}");
    let limit = pm::split_limit(reference, floor, 0.4);
    assert!((limit - 57_953_964_194.37).abs() < 0.01, "{limit}");
    let (q, price, vl) = pm::split_try_limit(reference, p7::K, rem, 200_000_000, 0.0125, 0.4).unwrap();
    assert_eq!((q, vl), (1_899_644_900_837, 57_756_433_330), "min tokens out, the limit state's virtual SOL");
    assert!((price - 57_756_433_330.18 * 57_756_433_330.18 / p7::K).abs() / price < 1e-9);
    // what the min-out means: at the limit state our buy gets exactly that; one lamport-step higher curve gets less (the try fails)
    let x = 200_000_000.0 / 1.0125;
    assert!(pm::tokens_at(57_756_433_330.18, x, p7::K) >= q as f64 && pm::tokens_at(57_756_433_330.18 + 1e6, x, p7::K) < q as f64);
    // the paper's own test is the same condition: the curve AFTER our buy at or under the limit
    assert!(pm::split_fills(57_756_433_330.0, x, reference, floor, 0.4) && !pm::split_fills(57_756_433_331.0 + 1.0, x, reference, floor, 0.4));
    assert!(!pm::split_fills(reference - x, x, reference, floor, 0.4), "no fill at the reference itself");
    // on the token's own product (the engine's integers), a bigger try has a lower pre-buy state
    let (q2, _, vl2) = pm::split_try_limit(reference, p7::K, rem, 400_000_000, 0.0125, 0.4).unwrap();
    assert!(vl2 < vl && q2 > q);
    assert_eq!((pm::split_try_limit(0.0, p7::K, rem, 1, 0.0125, 0.4), pm::split_try_limit(reference, p7::K, 0.0, 1, 0.0125, 0.4), pm::split_try_limit(reference, p7::K, rem, 0, 0.0125, 0.4)),
        (Err("split_no_state"), Err("split_no_state"), Err("split_no_state")));
}

#[test]
fn dip62m_devx_rule_pure() {
    // ARM: a listed wallet's BUY in the create slot (age 0) after which it holds >= 2% of supply
    assert!(pm::devx_arm(true, true, 0, 2.0e13, &DP));
    assert!(!pm::devx_arm(true, true, 0, 1.99e13, &DP) && !pm::devx_arm(true, true, 1, 9e13, &DP) && !pm::devx_arm(true, false, 0, 9e13, &DP) && !pm::devx_arm(false, true, 0, 9e13, &DP));
    // the first send slot = the create slot + the dev's delay
    assert_eq!((pm::devx_first(1000, 1, &DP), pm::devx_first(1000, 24, &DP), pm::devx_first(1000, 0, &DP)), (1001, 1024, 1001));
    // the 1.5% rule: the ceiling floor(0.015 x bought)
    assert_eq!((pm::devx_ceiling(2e14, 0.015), pm::devx_ceiling(100.0, 0.015), pm::devx_ceiling(66.0, 0.015), pm::devx_ceiling(0.0, 0.015)), (3_000_000_000_000, 1, 0, 0));
    // THE TWO BOUNDS (python3, exact fractions): ref 40 SOL, the dev holds 2e14 raw (20%): floor = K / (K / 40e9 + 2e14) =
    // 32,037,820,353.32. A 0.2 SOL try at 1.25% puts x = 197,530,864.20 in.
    //   minout: x buys 6,156,878,343,382.38 at the floor; 2/3 of it = 4,104,585,562,254.92
    //   THE CAP (f 0.4): limit = 40e9 - 0.4 x (40e9 - floor) = 36,815,128,141.33; the curve before our buy <= limit - x =
    //   36,617,597,277.13, where x buys 4,716,716,570,019.51 -> the cap is the stricter bound: min tokens out 4,716,716,570,019
    let b = pm::devx_bounds(40e9, p7::K, 2e14, 200_000_000, 0.0125, &DP).unwrap();
    let (lim, vl, qc) = b.cap.unwrap();
    assert!((b.floor - 32_037_820_353.32).abs() < 0.01 && (lim - 36_815_128_141.33).abs() < 0.01 && (vl - 36_617_597_277.13).abs() < 0.01, "{b:?}");
    assert!((qc as i64 - 4_716_716_570_019).abs() <= 1 && (b.q_minout as i64 - 4_104_585_562_254).abs() <= 1 && b.q == qc && b.binding == "cap", "{b:?}");
    let (q, _, st) = pm::devx_try_limit(40e9, p7::K, 2e14, 200_000_000, 0.0125, &DP).unwrap();
    assert_eq!((q, st), (qc, 36_617_597_277), "the try's min-out = the stricter bound; the cap's limit state");
    // the cap off (log only): the minout rule alone
    let off = pm::DParams { f: 0.0, ..DP };
    let (q0, _, st0) = pm::devx_try_limit(40e9, p7::K, 2e14, 200_000_000, 0.0125, &off).unwrap();
    assert!((q0 as i64 - 4_104_585_562_254).abs() <= 1 && st0 == 32_037_820_353 && pm::devx_bounds(40e9, p7::K, 2e14, 200_000_000, 0.0125, &off).unwrap().binding == "minout");
    // a small bag with minout 1.0: the minout rule binds (the cap's state is above the floor: fewer tokens there than at the floor)
    let deep = pm::DParams { minout: 1.0, ..DP };
    assert_eq!(pm::devx_bounds(40e9, p7::K, 1e13, 200_000_000, 0.0125, &deep).unwrap().binding, "minout");
    // the cap cannot be met for the size (the limit is under what our own buy puts in): no try
    assert_eq!(pm::devx_bounds(0.1e9, p7::K, 1e14, 200_000_000, 0.0125, &DP), Err("devx_no_limit"));
    assert_eq!((pm::devx_try_limit(40e9, p7::K, 0.0, 1, 0.0125, &DP), pm::devx_try_limit(0.0, p7::K, 1e14, 1, 0.0125, &DP)), (Err("devx_no_state"), Err("devx_no_state")));
    // THE PAPER's test, both bounds
    let x = 200_000_000.0 / 1.0125;
    // the dev did NOT sell (a 10% bag; the price at ref): the 2/3 rule alone PASSES there, the cap does not
    assert!(pm::devx_fills(40e9 - x, x, 40e9, 1e14, &off) && !pm::devx_fills(40e9 - x, x, 40e9, 1e14, &DP));
    // a deep exit (the curve at the floor): passes
    assert!(pm::devx_fills(32_037_820_353.0, x, 40e9, 2e14, &DP));
    // earlier buyers ate more than 60% of the drop (the curve is back above ref - 0.4 x the drop): fails; 55% eaten: passes
    let drop = 40e9 - 32_037_820_353.32;
    assert!(!pm::devx_fills(32_037_820_353.32 + 0.61 * drop, x, 40e9, 2e14, &DP) && pm::devx_fills(32_037_820_353.32 + 0.55 * drop, x, 40e9, 2e14, &DP));
    // exactly at the cap's limit state
    assert!(pm::devx_fills(36_617_597_277.0, x, 40e9, 2e14, &DP) && !pm::devx_fills(36_617_597_279.0, x, 40e9, 2e14, &DP));
    // without the cap: anything up to 1.5x the post-exit price fills (sqrt(1.5) x the curve)
    assert!(pm::devx_fills(32.04e9 * 1.22, x, 40e9, 2e14, &off) && !pm::devx_fills(32.04e9 * 1.23, x, 40e9, 2e14, &off));
    // the other parameters: the 2% bag, the 1.5% ceiling, the delay's shift (clamped to 1 ..= window - 1)
    let q = pm::DParams { bal_min_pct: 5.0, out: 0.1, delay_add: 4, window: 20, ..DP };
    assert!(!pm::devx_arm(true, true, 0, 4.9e13, &q) && pm::devx_arm(true, true, 0, 5e13, &q));
    assert_eq!((pm::devx_ceiling(2e14, q.out), pm::devx_first(1000, 3, &q), pm::devx_first(1000, 30, &q), pm::devx_first(1000, 2, &pm::DParams { delay_add: -10, ..DP })), (2e13 as u64, 1007, 1019, 1001));
}

// ---- the state machine on a small curve simulator ------------------------------------------------------------------------

struct MSim { c: pm::Core, v: std::collections::HashMap<u8, f64>, ls: std::collections::HashMap<u8, u64>, bal: std::collections::HashMap<(u8, Pk), f64>, evs: Vec<pm::MEv>, rivals: Option<u32>, cap: bool,
    pd7_armed: bool, closed: Option<bool> }
impl MSim {
    fn new() -> MSim {
        let mut c = pm::Core::new(MP, [0.2, 0.2]);
        c.on = [true, true];
        MSim { c, v: Default::default(), ls: Default::default(), bal: Default::default(), evs: Vec::new(), rivals: Some(3), cap: false, pd7_armed: false, closed: None }
    }
    fn create(&mut self, k: u8, slot: u64) { self.to(slot); self.v.insert(k, 30.0 * SOL); self.ls.insert(k, slot); }
    /// the clock to `s`, slot by slot (as a feed with a tx in every slot)
    fn to(&mut self, s: u64) {
        let (cap, rv) = (self.cap, self.rivals);
        for x in self.c.cur + 1..=s { self.c.clock(x, cap, &|_, _| rv); }
        if self.c.cur == 0 { self.c.clock(s, cap, &|_, _| rv); }
        self.evs.extend(self.c.take());
    }
    fn tr(&mut self, k: u8, s: u64, i: u32, user: Pk, buy: bool, sol: f64, tok: f64) {
        self.to(s);
        let b0 = self.bal.get(&(k, user)).copied().unwrap_or(0.0);
        let b1 = b0 + if buy { tok } else { -tok };
        self.bal.insert((k, user), b1);
        let vsol = self.v[&k];
        self.c.trade(&p7::Tr { s, i, bt: 1_700_000_000 + s, mint: mint(k), user, buy, sol, tok, vsol, plain: true, sig: p7::Sig::Text("sigsigsig") }, (p7::K / vsol) as u64, 0.0125, b0, b1, (self.ls[&k], CREATOR),
            self.pd7_armed, self.closed);
        self.evs.extend(self.c.take());
    }
    fn buy(&mut self, k: u8, s: u64, i: u32, user: Pk, sol: f64) -> f64 {
        let v = self.v[&k];
        let tok = p7::K / v - p7::K / (v + sol * SOL);
        self.v.insert(k, v + sol * SOL);
        self.tr(k, s, i, user, true, sol * SOL, tok);
        tok
    }
    fn sell(&mut self, k: u8, s: u64, i: u32, user: Pk, tok: f64) {
        let v = self.v[&k];
        let nv = p7::K / (p7::K / v + tok);
        self.v.insert(k, nv);
        self.tr(k, s, i, user, false, v - nv, tok);
    }
    /// token `k` created at `s0`, `pre` buyers of 1 SOL in the next slot, `h` buys `sol` at s0 + 5, then sells `frac` of it at s0 + 12
    fn split_setup(&mut self, k: u8, s0: u64, pre: u8, h: Pk, sol: f64, frac: f64) -> f64 {
        self.create(k, s0);
        for i in 0..pre { self.buy(k, s0 + 1, 1 + i as u32, pre_w(i), 1.0); }
        let tok = self.buy(k, s0 + 5, 10, h, sol);
        self.sell(k, s0 + 12, 4, h, tok * frac);
        tok * (1.0 - frac)
    }
    fn arms(&self) -> Vec<pm::MArm> { self.evs.iter().filter_map(|e| match e { pm::MEv::Arm(a) => Some((**a).clone()), _ => None }).collect() }
    fn results(&self) -> Vec<pm::MRes> { self.evs.iter().filter_map(|e| match e { pm::MEv::Result(r) => Some((**r).clone()), _ => None }).collect() }
    fn gos(&self) -> usize { self.evs.iter().filter(|e| matches!(e, pm::MEv::Go { .. })).count() }
    fn slots(&self) -> Vec<(u64, f64, f64, Option<&'static str>, bool)> { self.evs.iter().filter_map(|e| match e { pm::MEv::Slot { s, reference, bal, why, stop, .. } => Some((*s, *reference, *bal, *why, *stop)), _ => None }).collect() }
}

/// SPLIT on the state machine: the arm, nothing before sa + 2, a verdict per slot, the qualifying sale, the paper with both exits,
/// the tries' count; the cancels; no sale; one window per token; a holder with a PD7 window keeps that one; off
#[test]
fn dip62m_split_window() {
    let h = w(0x31);
    let mut s = MSim::new();
    s.c.slist.insert(h);
    // 5 SOL of others, h buys 3.3 SOL (7.9% of supply) at 1005 and sells 40% of it at 1012: it keeps 4.75% -> armed at sa = 1012
    let rem = s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    let a = s.arms();
    assert_eq!((a.len(), a[0].kind, a[0].wallet, a[0].sa, a[0].first, a[0].last, a[0].age), (1, pm::SPLIT, h, 1012, 1014, 1032, 12), "{a:?}");
    assert!((a[0].rem - rem).abs() < 1.0 && (a[0].sold() - 0.4).abs() < 1e-9 && rem >= 4e13 && (a[0].vs - s.v[&1]).abs() < 1.0 && a[0].vs_pre > a[0].vs);
    assert_eq!(a[0].ceiling(), (rem * 0.5).floor() as u64);
    assert_eq!(s.c.armed_now(pm::SPLIT), 1);
    // sa + 1: no send slot yet
    s.to(1013);
    assert_eq!((s.gos(), s.slots().len()), (0, 0));
    // another wallet buys in sa + 1: the reference of sa + 2 is the curve at the END of sa + 1
    s.buy(1, 1013, 3, w(0x99), 0.5);
    let ref14 = s.v[&1];
    s.to(1014);
    let sl = s.slots();
    assert_eq!((s.gos(), sl.len(), sl[0].0, sl[0].3, sl[0].4), (1, 1, 1014, None, false));
    assert!((sl[0].1 - ref14).abs() < 1.0 && (sl[0].2 - rem).abs() < 1.0);
    // a partial sell that leaves it above half of rem: still armed
    s.sell(1, 1015, 2, h, rem * 0.1);
    assert!(s.results().is_empty() && s.c.armed_now(pm::SPLIT) == 1);
    // THE QUALIFYING SALE at 1016 (from 0.9 x rem down to 0.2 x rem <= rem / 2): tries stop; the reference is the curve before the sale's slot
    let ref16 = s.v[&1];
    s.closed = Some(true);
    s.sell(1, 1016, 7, h, rem * 0.7);
    s.closed = None;
    assert!(s.evs.iter().any(|e| matches!(e, pm::MEv::Sale { s: 1016, i: 7, .. })));
    assert_eq!((s.c.armed_now(pm::SPLIT), s.c.pending()), (0, 1));
    // followers behind the sale, then the paper 7 slots later
    s.buy(1, 1016, 30, w(0xA1), 1.0);
    s.buy(1, 1017, 2, w(0xA2), 1.0);
    s.to(1022);
    assert!(s.results().is_empty(), "the 5-slot exit of a next-slot fill is not over yet");
    s.to(1023);
    let r = s.results();
    assert_eq!((r.len(), r[0].result, r[0].last, r[0].went), (1, "sale", 1016, true));
    assert_eq!(r[0].slots.iter().map(|x| (x.s, x.tries, x.rivals, x.why)).collect::<Vec<_>>(), vec![(1014, 7, Some(3), None), (1015, 7, Some(3), None), (1016, 7, Some(3), None)]);
    assert_eq!((r[0].tries(), r[0].sent_slots()), (21, 3));
    let d = r[0].sale.clone().unwrap();
    assert_eq!((d.s, d.i, d.closed, d.why), (1016, 7, Some(true), None));
    assert!((d.reference - ref16).abs() < 1.0 && (d.floor - pm::split_floor(ref16, rem, p7::K)).abs() < 1.0 && (d.b_before - rem * 0.9).abs() < 1.0 && (d.b_after - rem * 0.2).abs() < 1.0 && d.vs_before > d.vs_after);
    // the paper: a fill right behind the sale (row 5: place 1) at both exits; the 1-slot exit sees the 1017 buyer, the 5-slot too
    let (c1, c5) = (r[0].cell(0, 5).unwrap().clone(), r[0].cell(1, 5).unwrap().clone());
    assert!(c1.fill && c5.fill && c1.place == 1 && c1.fs == 1016 && (c1.size - 0.2).abs() < 1e-12, "{c1:?}");
    assert!(c1.pnl[0] > 0.0 && c1.followers == 2, "two buyers behind us within the exit: {c1:?}");
    let j = r[0].json();
    assert_eq!((j["kind"].as_str(), j["result"].as_str(), j["armed_slots"].as_u64(), j["window_slots"].as_u64(), j["dump"]["slot"].as_u64(), j["dump"]["idx"].as_u64(), j["dump"]["closed"].as_bool(), j["dump"]["sent"].as_bool()),
        (Some("split"), Some("sale"), Some(3), Some(3), Some(1016), Some(7), Some(true), Some(true)), "{j}");
    assert!((j["dump"]["pct_sold"].as_f64().unwrap() - 77.78).abs() < 0.01 && j["dump"]["crossed"] == true && j["dump"]["limit"].as_f64().unwrap() < j["dump"]["ref"].as_f64().unwrap());
    assert_eq!((j["fills"]["5|0.2"]["fill"].as_bool(), j["fills"]["5|0.2"]["exit_slot"].as_u64(), j["fills_x5"]["5|0.2"]["fill"].as_bool(), j["fills_x5"]["5|0.2"]["exit_slot"].as_u64(), j["fills"]["-1|0.2"]["fill"].as_bool()),
        (Some(true), Some(1017), Some(true), Some(1021), Some(false)), "the next-slot row is behind 2 SOL of buyers: over the limit: {j}");
    assert_eq!(j["slots"][0], serde_json::json!([1014, 7, 3, null, (ref14 / 1e9 * 1e6).round() / 1e6]));
    // after the window: the same wallet's next partial sale arms again (its 2nd, 3rd ... sale)
    assert_eq!(s.c.pending(), 0);

    // THE CANCEL: at <= rem / 2 in sa + 1 (too fast to catch), and already in sa itself
    for cs in [1013u64, 1012] {
        let mut s = MSim::new();
        s.c.slist.insert(h);
        let rem = s.split_setup(1, 1000, 5, h, 3.3, 0.4);
        s.sell(1, cs, 9, h, rem * 0.6);
        let r = s.results();
        assert_eq!((r.len(), r[0].result, r[0].went, s.gos(), s.c.armed_now(pm::SPLIT)), (1, "cancel_fast", false, 0, 0), "slot {cs}");
        assert!(r[0].json()["fills"].as_object().unwrap().is_empty());
    }
    // in sa + 2 it is a sale (the first send slot)
    let mut s = MSim::new();
    s.c.slist.insert(h);
    let rem = s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    s.sell(1, 1014, 9, h, rem * 0.6);
    s.to(1021);
    assert_eq!((s.results()[0].result, s.results()[0].tries()), ("sale", 7));

    // NO SALE: the window sends sa+2 ..= sa+20 (19 slots x 7 tries) and ends
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    s.to(1032);
    assert!(s.results().is_empty());
    s.to(1033);
    let r = s.results();
    assert_eq!((r[0].result, r[0].last, r[0].slots.len(), r[0].tries(), r[0].slots[0].s, r[0].slots[18].s), ("no_sale", 1032, 19, 133, 1014, 1032));

    // ONE WINDOW PER TOKEN: a second listed wallet's qualifying sell while the window is armed arms nothing; not listed: nothing;
    // a holder with an armed PD7 / value-list window keeps that one; the kind off: nothing
    let h2 = w(0x32);
    let mut s = MSim::new();
    s.c.slist.extend([h, h2]);
    s.create(1, 1000);
    for i in 0..5u8 { s.buy(1, 1001, 1 + i as u32, pre_w(i), 1.0); }
    let t1 = s.buy(1, 1005, 10, h, 3.3);
    let t2 = s.buy(1, 1006, 10, h2, 3.3);
    let t3 = s.buy(1, 1006, 11, w(0x33), 3.3);
    s.sell(1, 1012, 4, w(0x33), t3 * 0.4);
    assert!(s.arms().is_empty(), "not on the list");
    s.sell(1, 1012, 5, h, t1 * 0.4);
    s.sell(1, 1012, 6, h2, t2 * 0.4);
    assert_eq!((s.arms().len(), s.arms()[0].wallet), (1, h));
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.pd7_armed = true;
    s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    assert_eq!((s.arms().len(), s.c.refused.get("pd7_window").copied()), (0, Some(1)));
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.c.on = [false, true];
    s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    assert!(s.arms().is_empty());
    // the arm conditions on the machine: 5% sold / 75% sold / a small rest / a young token arm nothing (counted by reason)
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.split_setup(1, 1000, 5, h, 3.3, 0.05);
    s.split_setup(2, 1100, 5, h, 3.3, 0.75);
    s.split_setup(3, 1200, 5, h, 1.9, 0.3);
    s.create(4, 1300);
    let t = s.buy(4, 1301, 1, h, 3.3);
    s.sell(4, 1304, 1, h, t * 0.4);
    assert!(s.arms().is_empty());
    assert_eq!((s.c.refused.get("sold_small").copied(), s.c.refused.get("sold_big").copied(), s.c.refused.get("rem_small").copied(), s.c.refused.get("young").copied()), (Some(1), Some(1), Some(1), Some(1)));
}

/// SPLIT's per-slot rules on the machine: the band, the 0.85 stop (for good), the rival gate, no tap, the cap; a sale in a slot that was
/// not sent is no paper fill
#[test]
fn dip62m_split_slot_rules() {
    let h = w(0x31);
    // THE BAND: 3 SOL of others, h buys 3.3 and sells 40%: the curve is under 35 SOL -> every slot withheld "band"; a sale then: no fill
    let mut s = MSim::new();
    s.c.slist.insert(h);
    let rem = s.split_setup(1, 1000, 3, h, 3.3, 0.4);
    assert!(s.v[&1] < 35e9 && s.arms().len() == 1);
    s.to(1015);
    assert_eq!(s.slots().iter().map(|x| x.3).collect::<Vec<_>>(), vec![Some("band"), Some("band")]);
    // buyers lift the curve into the band: the next slot sends
    s.buy(1, 1015, 1, w(0xB1), 2.0);
    s.to(1016);
    assert_eq!(s.slots()[2].3, None);
    // the sale comes in a slot that was withheld by the rival gate: the paper has no fill there
    s.rivals = Some(2);
    s.sell(1, 1017, 3, h, rem);
    s.to(1024);
    let r = s.results();
    assert_eq!(r[0].slots.iter().map(|x| (x.tries, x.why)).collect::<Vec<_>>(), vec![(0, Some("band")), (0, Some("band")), (7, None), (0, Some("rival_gate"))]);
    assert_eq!((r[0].result, r[0].tries(), r[0].sale.as_ref().unwrap().why), ("sale", 7, Some("rival_gate")));
    assert!(r[0].cells[0].iter().all(|c| !c.fill && c.why == "rival_gate") && r[0].cells[1].iter().all(|c| !c.fill));
    let j = r[0].json();
    assert_eq!((j["withheld"]["band"].as_u64(), j["withheld"]["rival_gate"].as_u64(), j["dump"]["sent"].as_bool(), j["dump"]["why"].as_str(), j["fills"]["5|0.2"]["why"].as_str()), (Some(2), Some(1), Some(false), Some("rival_gate"), Some("rival_gate")));

    // NO TAP: the slot is not sent (as live), marked "no_tap"; with the gate off ("split_rivals_min": "off") it is
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.rivals = None;
    let rem = s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    s.sell(1, 1014, 3, h, rem);
    s.to(1021);
    let r = s.results();
    assert_eq!((r[0].slots[0].tries, r[0].slots[0].rivals, r[0].slots[0].why, r[0].sale.as_ref().unwrap().why, r[0].json()["no_tap"].as_bool()), (0, None, Some("no_tap"), Some("no_tap"), Some(true)));
    assert!(!r[0].cell(0, 5).unwrap().fill);
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.rivals = None;
    s.c.p.split.rivals_min = -1;
    let rem = s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    s.sell(1, 1014, 3, h, rem);
    s.to(1021);
    let r = s.results();
    assert_eq!((r[0].slots[0].tries, r[0].slots[0].why, r[0].sale.as_ref().unwrap().why, r[0].arm.p.split.rivals_min), (7, None, None, -1));
    assert!(r[0].cell(0, 5).unwrap().fill && r[0].json()["p"]["rivals_min"] == -1);

    // THE CAP: a PD7-family position is open -> no try in that slot
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.split_setup(1, 1000, 5, h, 3.3, 0.4);
    s.cap = true; s.to(1014);
    s.cap = false; s.to(1015);
    assert_eq!(s.slots().iter().map(|x| x.3).collect::<Vec<_>>(), vec![Some("cap"), None]);

    // THE STOP: 10 SOL of others; h buys 3.3 and sells 30% (keeps 4.3%); the others dump: the curve falls under 0.85 x the curve
    // right after the arming sale -> the window ends for good at the next slot
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.split_setup(1, 1000, 10, h, 3.3, 0.3);
    let vs_arm = s.arms()[0].vs;
    s.to(1014);
    assert_eq!((s.gos(), s.slots()[0].3), (1, None));
    for i in 0..10u8 { let t = s.bal[&(1, pre_w(i))]; s.sell(1, 1015, 1 + i as u32, pre_w(i), t); }
    assert!(s.v[&1] < 0.85 * vs_arm);
    assert!(s.results().is_empty(), "decided at the next slot's start (the reference = the end of this one)");
    s.to(1016);
    let r = s.results();
    assert_eq!((r[0].result, r[0].last, r[0].slots.last().map(|x| (x.s, x.tries, x.why))), ("stop", 1016, Some((1016, 0, Some("stop")))));
    assert_eq!(s.slots().last().map(|x| (x.0, x.3, x.4)), Some((1016, Some("stop"), true)), "the live window's order to end");
    assert_eq!(s.c.armed_now(pm::SPLIT), 0);
    s.to(1040);
    assert_eq!(s.results().len(), 1, "for good");
    // the same dump BEFORE the first send slot: the window never goes
    let mut s = MSim::new();
    s.c.slist.insert(h);
    s.split_setup(1, 1000, 10, h, 3.3, 0.3);
    for i in 0..10u8 { let t = s.bal[&(1, pre_w(i))]; s.sell(1, 1013, 1 + i as u32, pre_w(i), t); }
    s.to(1014);
    assert_eq!((s.results()[0].result, s.results()[0].went, s.gos()), ("stop", false, 0));
}

/// DEVX on the state machine: the arm (a listed wallet's create-slot buy to >= 2%), the delay, tries until the full exit (<= 1.5% of
/// what it bought), the early exit, the 150-slot window, the paper
#[test]
fn dip62m_devx_window() {
    let (d, d2) = (w(0x41), w(0x42));
    let mut s = MSim::new();
    s.rivals = None;
    s.c.dlist.insert(d, 5);
    s.c.dlist.insert(d2, 1);
    // the dev (NOT the creator) buys 5 SOL in the create slot: 14.3% of supply -> armed; first send slot = create + 5; last = create + 150
    s.create(1, 2000);
    let bought = s.buy(1, 2000, 2, d, 5.0);
    let a = s.arms();
    assert_eq!((a.len(), a[0].kind, a[0].wallet, a[0].sa, a[0].first, a[0].last, a[0].delay, a[0].creator, a[0].age), (1, pm::DEVX, d, 2000, 2005, 2150, 5, false, 0));
    assert!((a[0].rem - bought).abs() < 1.0 && a[0].ceiling() == (0.015 * bought).floor() as u64);
    // the creator itself on the list arms too
    s.c.dlist.insert(CREATOR, 3);
    s.create(2, 2000);
    s.buy(2, 2000, 3, CREATOR, 5.0);
    assert_eq!((s.arms().len(), s.arms()[1].creator, s.arms()[1].first), (2, true, 2003));
    s.c.drop_kind(pm::DEVX);
    // not armed: a listed dev's buy one slot after the create; a create-slot buy under 2% of supply; a wallet not on the list
    let mut s = MSim::new();
    s.c.dlist.insert(d, 5);
    s.create(3, 2000);
    s.buy(3, 2001, 1, d, 5.0);
    s.create(4, 2010);
    s.buy(4, 2010, 1, d, 0.5);
    s.create(5, 2020);
    s.buy(5, 2020, 1, w(0x4F), 5.0);
    assert!(s.arms().is_empty());
    // a second create-slot buy takes it over 2%: armed then, on the whole bag
    let more = s.buy(4, 2010, 2, d, 0.5);
    assert_eq!((s.arms().len(), s.arms()[0].sa), (1, 2010));
    assert!(s.arms()[0].rem > more && s.arms()[0].rem >= 2e13);

    // THE WINDOW: nothing before create + delay; then 8 tries per slot; the dev's partial sells are not the exit
    let mut s = MSim::new();
    s.rivals = None;
    s.c.dlist.insert(d, 5);
    s.create(1, 2000);
    let bought = s.buy(1, 2000, 2, d, 5.0);
    s.buy(1, 2002, 1, w(0xC2), 2.0);
    s.to(2004);
    assert_eq!((s.gos(), s.slots().len()), (0, 0));
    s.to(2005);
    assert_eq!((s.gos(), s.slots().len(), s.slots()[0].0, s.slots()[0].3), (1, 1, 2005, None));
    assert!((s.slots()[0].1 - s.v[&1]).abs() < 1.0 && (s.slots()[0].2 - bought).abs() < 1.0);
    s.sell(1, 2006, 1, d, bought * 0.5);
    s.sell(1, 2007, 1, d, bought * 0.48);
    assert!(s.results().is_empty() && s.c.pending() == 0, "2% of the bag left: above the 1.5% ceiling");
    s.to(2008);
    assert!((s.slots().last().unwrap().2 - bought * 0.02).abs() < 1e3, "the sender's balance follows: {:?}", s.slots().last());
    // the last piece: 1.4% left <= 1.5% -> THE EXIT
    let ref9 = s.v[&1];
    s.sell(1, 2009, 4, d, bought * 0.006);
    assert!(s.evs.iter().any(|e| matches!(e, pm::MEv::Sale { s: 2009, i: 4, .. })));
    s.buy(1, 2009, 6, w(0xC3), 1.0);
    s.to(2016);
    let r = s.results();
    assert_eq!((r.len(), r[0].result, r[0].slots.len(), r[0].tries(), r[0].slots[0].s, r[0].slots[0].rivals), (1, "sale", 5, 40, 2005, None));
    let sale = r[0].sale.clone().unwrap();
    assert!((sale.reference - ref9).abs() < 1.0 && (sale.bal_ref - bought * 0.02).abs() < 1e3 && sale.why.is_none());
    // THE PRICE CAP on an exit in pieces: the last piece moves the price by almost nothing from its slot's reference, so our buy
    // would end above ref - 0.4 x (ref - floor): no paper fill (without the cap the 2/3 rule alone would have filled it)
    assert!(r[0].cells[0].iter().all(|c| !c.fill && c.why == "limit"), "{:?}", r[0].cell(0, 5));
    assert!(pm::devx_fills(sale.vs_after, p7::net_of(0.2), sale.reference, sale.bal_ref, &pm::DParams { f: 0.0, ..DP }));
    // THE FULL EXIT IN ONE SALE: the paper fills behind it at both exits
    let mut s = MSim::new();
    s.c.dlist.insert(d, 5);
    s.create(1, 2000);
    let bought = s.buy(1, 2000, 2, d, 5.0);
    s.buy(1, 2002, 1, w(0xC2), 2.0);
    s.to(2005);
    let ref6 = s.v[&1];
    s.sell(1, 2006, 4, d, bought);
    s.buy(1, 2006, 6, w(0xC3), 1.0);
    s.to(2013);
    let r = s.results();
    assert!(r[0].cell(0, 5).unwrap().fill && r[0].cell(1, 5).unwrap().fill, "{:?}", r[0].cell(0, 5));
    let j = r[0].json();
    assert_eq!((j["kind"].as_str(), j["create_slot"].as_u64(), j["delay"].as_u64(), j["first_slot"].as_u64(), j["window_last"].as_u64(), j["fills"]["5|0.2"]["fill"].as_bool(), j["fills_x5"]["5|0.2"]["exit_slot"].as_u64()),
        (Some("devx"), Some(2000), Some(5), Some(2005), Some(2150), Some(true), Some(2011)), "{j}");
    // the record's bounds: ref, the floor, the cap's limit, which bound binds; the parameter set of the arm
    let fl = p7::floor_of(ref6, bought);
    assert!((j["dump"]["ref"].as_f64().unwrap() - ref6 / 1e9).abs() < 1e-5 && (j["dump"]["floor"].as_f64().unwrap() - fl / 1e9).abs() < 1e-5 && (j["dump"]["limit"].as_f64().unwrap() - (ref6 - 0.4 * (ref6 - fl)) / 1e9).abs() < 1e-5);
    assert_eq!((j["dump"]["binding"].as_str(), j["dump"]["crossed"].as_bool(), j["p"]["f"].as_f64(), j["p"]["out"].as_f64(), j["p"]["window"].as_u64(), j["p"]["k"].as_u64()), (Some("cap"), Some(true), Some(0.4), Some(0.015), Some(150), Some(8)), "{j}");

    // THE EARLY EXIT: the dev is out before create + delay -> no try was ever due
    let mut s = MSim::new();
    s.c.dlist.insert(d, 5);
    s.create(1, 2000);
    let bought = s.buy(1, 2000, 2, d, 5.0);
    s.sell(1, 2003, 1, d, bought);
    let r = s.results();
    assert_eq!((r.len(), r[0].result, r[0].went, r[0].tries(), r[0].sale.as_ref().unwrap().why, s.gos()), (1, "early_exit", false, 0, Some("before_first"), 0));
    // delay 1: the first send slot is the slot after the create; the dev buys more first: the ceiling's base follows
    let mut s = MSim::new();
    s.c.dlist.insert(d2, 1);
    s.create(1, 2000);
    let b1 = s.buy(1, 2000, 2, d2, 3.0);
    let b2 = s.buy(1, 2000, 9, d2, 1.0);
    assert!(s.evs.iter().any(|e| matches!(e, pm::MEv::Bought { bought, .. } if (*bought - (b1 + b2)).abs() < 1.0)));
    s.to(2001);
    assert_eq!((s.gos(), s.slots()[0].0), (1, 2001));
    // NO EXIT: 150 slots after the create the window ends (2001 ..= 2150 = 150 sent slots x 8)
    s.to(2150);
    assert!(s.results().is_empty());
    s.to(2151);
    let r = s.results();
    assert_eq!((r[0].result, r[0].last, r[0].slots.len(), r[0].tries()), ("no_sale", 2150, 150, 1200));
}

// ---- the engine --------------------------------------------------------------------------------------------------------

const RG: [&str; 2] = ["--presend-live-rival-gate", "0:2:1"];
fn sfile(name: &str, ws: &[Pk]) -> String {
    let p = std::env::temp_dir().join(format!("dip62m_split_{name}_{}.json", std::process::id()));
    std::fs::write(&p, serde_json::to_vec(&serde_json::json!({"split_list": 1, "built_utc": "2026-12-01T05:00:00Z", "last_slot": 476000000u64, "wallets": ws.iter().map(b58).collect::<Vec<_>>()})).unwrap()).unwrap();
    p.to_string_lossy().into_owned()
}
fn dfile(name: &str, devs: &[(Pk, u64)]) -> String {
    let p = std::env::temp_dir().join(format!("dip62m_devx_{name}_{}.json", std::process::id()));
    std::fs::write(&p, serde_json::to_vec(&serde_json::json!({"devx_list": 1, "built_utc": "2026-12-01T05:00:00Z", "devs": devs.iter().map(|(k, d)| serde_json::json!({"w": b58(k), "delay": d})).collect::<Vec<_>>()})).unwrap()).unwrap();
    p.to_string_lossy().into_owned()
}
fn leak(s: &str) -> &'static str { Box::leak(s.to_string().into_boxed_str()) }
fn mflags(base: &[&'static str], split: Option<&str>, devx: Option<&str>, extra: &[&'static str]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = base.to_vec();
    if let Some(s) = split { v.push("--presend-live-split-list"); v.push(leak(s)); }
    if let Some(s) = devx { v.push("--presend-live-devx-list"); v.push(leak(s)); }
    v.extend(extra); v
}
fn guarded_rg() -> Vec<&'static str> { let mut v = GUARDED.to_vec(); v.extend(RG); v }
fn fail(c: &mut Ctx, slot: u64, payer: u8, mint: Pk) {
    c.p.rg49.as_ref().unwrap().test_tx.clone().unwrap().send(arbx::feeds::RivalFail { slot, payer: [payer; 32], keys: vec![[payer; 32], mint]}).unwrap();
}
/// token `k` created at `b` (a 0.3 SOL dev buy), 5 buyers of 1 SOL at b + 1, `h` buys 3.3 SOL at b + 10 (7.8% of supply), `rivals`
/// payers fail on it at b + 11, then `h` sells 40% of its bag at b + 12: SPLIT's arm at sa = b + 12 (send slots b + 14 ..= b + 32)
fn split_token(c: &mut Ctx, k: u8, b: u64, h: Pk, rivals: u8) -> (Tk, u64) {
    let mut tk = Tk::new(k);
    c.launches.push(tk.launch.clone());
    let dev = tk.buy(CREATOR, 3 * S / 10);
    c.tx(b, 1, vec![dev], vec![tk.create()]);
    for i in 0..5u8 { let e = tk.buy(w(0xE0 + i), S); c.tx(b + 1, 2 + i as u64, vec![e], vec![]); }
    let e = tk.buy(h, 33 * S / 10);
    let tok = e.tok;
    c.tx(b + 10, 50, vec![e], vec![]);
    if c.p.rg49.is_some() { for p in 0..rivals { fail(c, b + 11, 0xD0 + p, tk.mint); } c.p.rg49_drain(); }
    let e = tk.sell_tok(h, tok * 4 / 10);
    c.tx(b + 12, 5, vec![e], vec![]);
    (tk, tok - tok * 4 / 10)
}
fn mst(c: &mut Ctx) -> &mut ps62m::M62 { &mut c.pd().m }

#[test]
fn dip62m_flags_lists_and_keys() {
    assert_eq!(cfg(&ON).unwrap().unwrap().m62, MCfg::default());
    assert!(!MCfg::default().on() && cfg(&ON).unwrap().unwrap().json().get("dip62m").is_none());
    // each list flag gives its kind; the defaults: 0.20 SOL, 7 / 8 tries per slot
    let c = cfg(&mflags(&ON, Some("/x/split.json"), None, &[])).unwrap().unwrap();
    assert_eq!(c.m62, MCfg { list: [Some("/x/split.json".into()), None], size: [200_000_000; 2], k: [7, 8] });
    assert_eq!(c.json()["dip62m"], serde_json::json!({"split": {"list": "/x/split.json", "size": 200_000_000, "k": 7}}));
    let c = cfg(&mflags(&ON, Some("/x/s.json"), Some("/x/d.json"), &["--presend-live-split-size-sol", "0.35", "--presend-live-split-k", "11", "--presend-live-devx-size-sol", "0.5", "--presend-live-devx-k", "6"])).unwrap().unwrap();
    assert_eq!(c.m62, MCfg { list: [Some("/x/s.json".into()), Some("/x/d.json".into())], size: [350_000_000, 500_000_000], k: [11, 6] });
    assert_eq!(c.json()["dip62m"]["devx"], serde_json::json!({"list": "/x/d.json", "size": 500_000_000, "k": 6}));
    // refused
    let e = |x: &[&str]| format!("{:#}", cfg(x).err().expect("refused"));
    assert!(e(&["--presend-live-split-list", "/x/s.json"]).contains("--presend-live-predl7 on"));
    assert!(e(&["--presend-live-devx-list", "/x/d.json"]).contains("--presend-live-predl7 on"));
    assert!(e(&mflags(&ON, None, None, &["--presend-live-split-size-sol", "0.2"])).contains("needs --presend-live-split-list"));
    assert!(e(&mflags(&ON, Some("/x/s.json"), None, &["--presend-live-devx-k", "8"])).contains("needs --presend-live-devx-list"));
    assert!(e(&mflags(&ON, Some("/x/s.json"), None, &["--presend-live-split-size-sol", "2.5"])).contains("(0, 2]"));
    assert!(e(&mflags(&ON, Some("/x/s.json"), None, &["--presend-live-split-size-sol", "0"])).contains("(0, 2]"));
    assert!(e(&mflags(&ON, Some("/x/s.json"), None, &["--presend-live-split-size-sol", "1.5"])).contains("--max-sol"), "the test run sends with --max-sol 1");
    assert!(e(&mflags(&ON, None, Some("/x/d.json"), &["--presend-live-devx-size-sol", "x"])).contains("not a number"));
    assert!(e(&mflags(&ON, Some("/x/s.json"), None, &["--presend-live-split-k", "0"])).contains("1..50"));
    assert!(e(&mflags(&ON, None, Some("/x/d.json"), &["--presend-live-devx-k", "51"])).contains("1..50"));
    assert!(e(&mflags(&ON, None, None, &["--presend-live-split-list"])).contains("needs a value"));
    // the start-up flag check knows every flag (it reads the names from pslive.rs's text)
    assert_eq!(D62MFLAGS, ["--presend-live-split-list", "--presend-live-split-size-sol", "--presend-live-split-k", "--presend-live-devx-list", "--presend-live-devx-size-sol", "--presend-live-devx-k"]);
    let a: Vec<String> = ["snipe_engine", "--presend-live", "--presend-live-predl7", "on", "--presend-live-split-list", "/x/s.json", "--presend-live-split-size-sol", "0.2", "--presend-live-split-k", "7",
        "--presend-live-devx-list", "/x/d.json", "--presend-live-devx-size-sol", "0.2", "--presend-live-devx-k", "8"].iter().map(|x| x.to_string()).collect();
    assert!(crate::check_flags(&a).is_ok(), "{:?}", crate::check_flags(&a));

    // THE LIST FILES
    let good = format!(r#"{{"split_list": 1, "built_utc": "2026-12-01T05:00:00Z", "last_slot": 476000000, "wallets": ["{}", "{}"]}}"#, b58(&w(0x61)), b58(&w(0x41)));
    let (set, meta) = split_list_parse(good.as_bytes()).unwrap();
    assert!(set.len() == 2 && set.contains(&w(0x61)) && meta["n"] == 2 && meta["last_slot"] == 476000000u64 && meta["built_utc"] == "2026-12-01T05:00:00Z");
    assert!(split_list_parse(br#"{"wallets": []}"#).unwrap_err().contains("split_list"));
    assert!(split_list_parse(br#"{"split_list": 1}"#).unwrap_err().contains("wallets"));
    assert!(split_list_parse(br#"{"split_list": 1, "wallets": ["notawallet"]}"#).unwrap_err().contains("not wallets"));
    assert!(split_list_parse(br#"{"devx_list": 1, "devs": []}"#).is_err() && split_list_parse(b"{").is_err());
    let good = format!(r#"{{"devx_list": 1, "built_utc": "t", "devs": [{{"w": "{}", "delay": 1}}, {{"w": "{}", "delay": 24}}]}}"#, b58(&w(0x61)), b58(&w(0x41)));
    let (m, meta) = devx_list_parse(good.as_bytes()).unwrap();
    assert_eq!((m.len(), m[&w(0x61)], m[&w(0x41)], meta["n"].as_u64()), (2, 1, 24, Some(2)));
    // the list builder's top delay 150 is taken as 149 (the file is not refused)
    assert_eq!(devx_list_parse(format!(r#"{{"devx_list": 1, "devs": [{{"w": "{}", "delay": 150}}]}}"#, b58(&w(1))).as_bytes()).unwrap().0[&w(1)], 149);
    assert!(devx_list_parse(br#"{"devs": []}"#).unwrap_err().contains("devx_list"));
    assert!(devx_list_parse(br#"{"devx_list": 1}"#).unwrap_err().contains("devs"));
    for bad in [format!(r#"{{"devx_list": 1, "devs": [{{"w": "{}", "delay": 0}}]}}"#, b58(&w(1))), format!(r#"{{"devx_list": 1, "devs": [{{"w": "{}", "delay": 151}}]}}"#, b58(&w(1))),
        format!(r#"{{"devx_list": 1, "devs": [{{"w": "{}"}}]}}"#, b58(&w(1))), r#"{"devx_list": 1, "devs": [{"w": "x", "delay": 3}]}"#.to_string(), format!(r#"{{"devx_list": 1, "devs": ["{}"]}}"#, b58(&w(1)))] {
        assert!(devx_list_parse(bad.as_bytes()).is_err(), "{bad}");
    }

    // THE KEYS
    let c = m_parse(br#"{"predl7": "live"}"#, S).unwrap();
    assert_eq!((c.mode, c.size, c.exit, c.errs.len()), ([Kv::Absent; 2], [Kv::Absent; 2], [Kv::Absent; 2], 0));
    let c = m_parse(br#"{"split": "live", "split_size": 0.25, "split_exit_slots": 5, "devx": "off", "devx_size": 0.5, "devx_exit_slots": 40}"#, S).unwrap();
    assert_eq!((c.mode, c.size, c.exit, c.errs.len()), ([Kv::Val(Mode::Live), Kv::Val(Mode::Off)], [Kv::Val(250_000_000), Kv::Val(500_000_000)], [Kv::Val(5), Kv::Val(40)], 0));
    let c = m_parse(br#"{"split": "on", "split_size": 1.5, "split_exit_slots": 0, "devx": 1, "devx_size": -1, "devx_exit_slots": 41}"#, S).unwrap();
    assert_eq!((c.mode, c.size, c.exit, c.errs.len()), ([Kv::Bad; 2], [Kv::Bad; 2], [Kv::Bad; 2], 6), "above --max-sol (1 SOL here), 0 / 41 slots");
    assert_eq!(m_parse(br#"{"split_size": 1.5}"#, 2 * S).unwrap().size[0], Kv::Val(1_500_000_000), "a run that does not send: up to 2 SOL");
    assert_eq!(m_parse(br#"{"split_size": 2.1}"#, 2 * S).unwrap().size[0], Kv::Bad);
    assert_eq!(m_parse(br#"{"split_exit_slots": 2.5, "split": null}"#, S).unwrap().exit[0], Kv::Bad);
    assert!(m_parse(b"[]", S).is_err() && m_parse(b"{", S).is_err());
}

/// THE HOT KEYS on the probe: log at the start, "live" at the first read HELD, then live; bad values keep the old ones; the sizes and
/// exits; a kind without its list ignores its keys; the filter state
#[test]
fn dip62m_hot_keys() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (sf, df) = (sfile("keys", &[w(0x61)]), dfile("keys", &[(w(0x41), 3)]));
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), Some(&sf), Some(&df), &[])).unwrap().unwrap());
    assert_eq!((mst(&mut c).mode, mst(&mut c).size, mst(&mut c).exit, mst(&mut c).core.on), ([Mode::Log; 2], [200_000_000; 2], [1, 1], [true, true]));
    let fs = c.p.fs_map();
    assert_eq!((fs.get("split"), fs.get("split_size"), fs.get("split_exit_slots"), fs.get("devx"), fs.get("devx_size"), fs.get("devx_exit_slots")),
        (Some(&serde_json::json!("log")), Some(&serde_json::json!(0.2)), Some(&serde_json::json!(1)), Some(&serde_json::json!("log")), Some(&serde_json::json!(0.2)), Some(&serde_json::json!(1))));
    // "live" in the file at the run's first read: HELD at log (said once per kind), until the key reads something else
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "devx": "live"}"#, S), "test"); c.pump();
    assert_eq!((mst(&mut c).mode, mst(&mut c).held), ([Mode::Log; 2], [true, true]));
    assert_eq!(c.lines.iter().filter(|l| l.contains("dip62m") && l.contains("HELD at log")).count(), 2);
    assert!(c.ev("presend_live_ledger_mode").iter().filter(|r| r["dip62m"] == true && r["err"] == "held").count() == 2);
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "devx": "live"}"#, S), "test"); c.pump();
    assert_eq!(mst(&mut c).mode, [Mode::Log; 2], "still held");
    assert!(c.p.status().contains("SPLIT LOG (live HELD)") && c.p.status().contains("DEVX LOG (live HELD)"), "{}", c.p.status());
    c.p.m62_ctl_apply(m_parse(br#"{"split": "log", "devx": "live"}"#, S), "test"); c.pump();
    assert_eq!((mst(&mut c).mode, mst(&mut c).held), ([Mode::Log; 2], [false, true]), "devx never read anything else");
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "split_size": 0.25, "split_exit_slots": 3, "devx": "off"}"#, S), "test"); c.pump();
    assert_eq!((mst(&mut c).mode, mst(&mut c).size, mst(&mut c).exit, mst(&mut c).core.on), ([Mode::Live, Mode::Off], [250_000_000, 200_000_000], [3, 1], [true, false]));
    let r = c.ev("presend_live_ledger_mode").into_iter().rfind(|r| r["ok"] == true && r.get("dip62m").is_some()).unwrap();
    assert_eq!((r["dip62m"]["split"].as_str(), r["dip62m"]["split_size"].as_f64(), r["dip62m"]["split_exit_slots"].as_u64(), r["dip62m"]["devx"].as_str(), r["was"]["dip62m"]["split"].as_str()), (Some("live"), Some(0.25), Some(3), Some("off"), Some("log")));
    assert!(c.lines.iter().any(|l| l.contains("LEDGER MODES dip62m: split log -> live") && l.contains("LIVE: real PD7-style windows")));
    assert_eq!((c.p.fs_map().get("split"), c.p.fs_map().get("split_size"), c.p.fs_map().get("split_exit_slots"), c.p.fs_map().get("devx")), (Some(&serde_json::json!("live")), Some(&serde_json::json!(0.25)), Some(&serde_json::json!(3)), Some(&serde_json::json!("off"))));
    // bad values: refused (a record and a line each), the old ones stay
    let n0 = c.ev("presend_live_ledger_mode").len();
    c.p.m62_ctl_apply(m_parse(br#"{"split": "on", "split_size": 1.5, "split_exit_slots": 41, "devx": "off"}"#, S), "test"); c.pump();
    assert_eq!((mst(&mut c).mode, mst(&mut c).size[0], mst(&mut c).exit[0], mst(&mut c).ctl_errors), ([Mode::Live, Mode::Off], 250_000_000, 3, 3));
    assert_eq!(c.ev("presend_live_ledger_mode").len(), n0 + 3);
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["ok"] == false && r["key"] == "split_size" && r["dip62m"] == true));
    // the keys absent again: back to the start values (log, the start size, 1 slot)
    c.p.m62_ctl_apply(m_parse(b"{}", S), "test"); c.pump();
    assert_eq!((mst(&mut c).mode, mst(&mut c).size, mst(&mut c).exit, mst(&mut c).core.on), ([Mode::Log; 2], [200_000_000; 2], [1, 1], [true, true]));
    // not JSON: nothing changes
    c.p.m62_ctl_apply(m_parse(b"{", S), "test");
    assert_eq!(mst(&mut c).mode, [Mode::Log; 2]);
    let _ = (std::fs::remove_file(&sf), std::fs::remove_file(&df));

    // only SPLIT's list: DEVX is off for good, its keys are ignored (no record, no state key)
    let sf = sfile("keys2", &[w(0x61)]);
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), Some(&sf), None, &[])).unwrap().unwrap());
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "live", "devx_size": 9, "split": "off"}"#, S), "test"); c.pump();
    assert_eq!((mst(&mut c).mode, mst(&mut c).core.on, mst(&mut c).ctl_errors), ([Mode::Off, Mode::Off], [false, false], 0));
    assert!(c.p.fs_map().get("devx").is_none() && c.p.fs_map().get("split") == Some(&serde_json::json!("off")) && !c.p.status().contains("DEVX"));
    assert!(c.ev("presend_live_devx_start").is_empty() && c.ev("presend_live_split_start").len() == 1);
    let _ = std::fs::remove_file(&sf);
}

/// the list files are re-read when they change; a bad file keeps the old list and records the refusal
#[test]
fn dip62m_list_reload() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (sf, df) = (sfile("reload", &[w(0x61)]), dfile("reload", &[(w(0x41), 3)]));
    let mut c = Ctx::with(cfg(&mflags(&UNG, Some(&sf), Some(&df), &[])).unwrap().unwrap());
    assert_eq!((mst(&mut c).list_n, mst(&mut c).core.slist.len(), mst(&mut c).core.dlist.get(&w(0x41)).copied()), ([1, 1], 1, Some(3)));
    assert!(c.ev("presend_live_split_list").iter().any(|r| r["ok"] == true && r["n"] == 1 && r["start"] == true && r["list"]["last_slot"] == 476000000u64));
    std::fs::write(&sf, serde_json::to_vec(&serde_json::json!({"split_list": 1, "wallets": [b58(&w(0x61)), b58(&w(0x62)), b58(&w(0x63))]})).unwrap()).unwrap();
    std::fs::write(&df, serde_json::to_vec(&serde_json::json!({"devx_list": 1, "devs": [{"w": b58(&w(0x41)), "delay": 8}, {"w": b58(&w(0x42)), "delay": 1}]})).unwrap()).unwrap();
    c.p.m62_list_check(true); c.pump();
    assert_eq!((mst(&mut c).list_n, mst(&mut c).core.slist.len(), mst(&mut c).core.dlist.get(&w(0x41)).copied(), mst(&mut c).core.dlist.len()), ([3, 2], 3, Some(8), 2));
    assert!(c.ev("presend_live_split_list").iter().any(|r| r["ok"] == true && r["n"] == 3 && r["was"] == 1));
    assert!(c.ev("presend_live_devx_list").iter().any(|r| r["ok"] == true && r["n"] == 2 && r["was"] == 1));
    std::fs::write(&sf, b"{not json").unwrap();
    std::fs::write(&df, br#"{"devx_list": 1, "devs": [{"w": "x", "delay": 1}]}"#).unwrap();
    c.p.m62_list_check(true); c.pump();
    assert_eq!((mst(&mut c).list_n, mst(&mut c).core.slist.len(), mst(&mut c).core.dlist.len(), mst(&mut c).list_errs), ([3, 2], 3, 2, [1, 1]), "a bad file: the old list stays");
    assert!(c.lines.iter().any(|l| l.contains("SPLIT LIST NOT loaded")) && c.lines.iter().any(|l| l.contains("DEVX LIST NOT loaded")));
    assert!(c.ev("presend_live_devx_list").iter().any(|r| r["ok"] == false && r["kept"] == 2));
    let _ = (std::fs::remove_file(&sf), std::fs::remove_file(&df));
}

/// LOG (the shadow): SPLIT sends nothing and writes the arm and result records: the slots with the rival counts, the sale (did it
/// close the account), the curve before / after, the paper with both exits, the tries' bill, the overlap with our other arms
#[test]
fn dip62m_split_log_sends_nothing() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x61);
    let sf = sfile("log", &[h, w(0x64)]);
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), Some(&sf), None, &[])).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.contains("DIP62M SPLIT (arm kind \"split\"): list 2 wallets") && l.contains("LOG at the start")), "{:?}", c.lines);
    let st = c.ev("presend_live_split_start");
    assert_eq!((st.len(), st[0]["mode"].as_str(), st[0]["cfg"]["size"].as_u64(), st[0]["cfg"]["k"].as_u64(), st[0]["wallets"].as_u64(), st[0]["rival_tap"].as_bool(), st[0]["fail_fee"].as_u64().is_some()), (1, Some("log"), Some(200_000_000), Some(7), Some(2), Some(true), true));
    c.mode(Mode::Live);       // PD7 itself live: SPLIT keeps its own mode (log)
    let (mut tk, rem) = split_token(&mut c, 1, 1000, h, 3);
    let a = c.ev("presend_live_split_arm");
    assert_eq!((a.len(), a[0]["mode"].as_str(), a[0]["kind"].as_str(), a[0]["wallet"].as_str(), a[0]["slot"].as_u64(), a[0]["age"].as_i64(), a[0]["rem"].as_f64(), a[0]["ceiling"].as_u64(), a[0]["k"].as_u64(), a[0]["size"].as_u64()),
        (1, Some("log"), Some("split"), Some(b58(&h).as_str()), Some(1012), Some(12), Some(rem as f64), Some(rem / 2), Some(7), Some(200_000_000)), "{a:?}");
    assert_eq!((a[0]["window"]["first_slot"].as_u64(), a[0]["window"]["last_slot"].as_u64(), a[0]["rivals"].as_u64(), a[0]["armed_other"].is_null(), a[0]["pos_other"].is_null(), a[0]["launch"].is_null()), (Some(1014), Some(1032), Some(3), true, true, true));
    assert!((a[0]["sold"].as_f64().unwrap() - 0.4).abs() < 1e-3 && (a[0]["curve"].as_f64().unwrap() - tk.v as f64 / 1e9).abs() < 1e-5 && a[0]["rem_pct"].as_f64().unwrap() > 4.0);
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE SPLIT WOULD-ARM") && l.contains("log: nothing sent")), "{:?}", c.lines);
    assert!(c.ev("presend_live_predl7_arm").is_empty(), "PD7 itself did not arm (the wallet is not on its list)");
    // the send slots pass: still no window, no try, no "go" record
    c.clock(1013); c.clock(1014); c.clock(1015);
    assert!(c.p.armed.is_empty() && c.p.sh.wins.lock().unwrap().is_empty() && c.ev("presend_live_split_go").is_empty());
    // the wallet's qualifying sale at 1016 (everything it kept; its account stays open, empty), buyers behind it
    let (v_before, e) = (tk.v, tk.sell_tok(h, rem)); c.tx(1016, 5, vec![e], vec![]);
    let v_after = tk.v;
    let e = tk.buy(w(0xF2), S); c.tx(1016, 30, vec![e], vec![]);
    let e = tk.buy(w(0xF3), S); c.tx(1017, 3, vec![e], vec![]);
    c.clock(1022);
    assert!(c.ev("presend_live_split_result").is_empty());
    c.clock(1023);
    let r = c.ev("presend_live_split_result");
    assert_eq!((r.len(), r[0]["mode"].as_str(), r[0]["kind"].as_str(), r[0]["result"].as_str(), r[0]["wallet"].as_str(), r[0]["arm_slot"].as_u64(), r[0]["rem"].as_f64(), r[0].get("w").is_none()),
        (1, Some("log"), Some("split"), Some("sale"), Some(b58(&h).as_str()), Some(1012), Some(rem as f64), true), "{r:?}");
    // per armed slot: [slot, would-send tries, rivals seen, why withheld, ref]
    let sl = r[0]["slots"].as_array().unwrap();
    assert_eq!(sl.iter().map(|x| (x[0].as_u64().unwrap(), x[1].as_u64().unwrap(), x[2].as_u64(), x[3].is_null())).collect::<Vec<_>>(), vec![(1014, 7, Some(3), true), (1015, 7, Some(3), true), (1016, 7, Some(3), true)]);
    assert_eq!((r[0]["armed_slots"].as_u64(), r[0]["tries"].as_u64(), r[0]["k"].as_u64(), r[0]["size"].as_u64(), r[0]["no_tap"].as_bool()), (Some(3), Some(21), Some(7), Some(200_000_000), Some(false)));
    assert!((r[0]["try_cost"].as_f64().unwrap() - 21.0 * r[0]["try_fee"].as_f64().unwrap() / 1e9).abs() < 1e-12);
    // the sale: slot, tx index, % sold, the account NOT closed (its post balance is in the tx), the curve before / after, ref / floor / limit
    let d = &r[0]["dump"];
    assert_eq!((d["slot"].as_u64(), d["idx"].as_u64(), d["pct_sold"].as_f64(), d["closed"].as_bool(), d["sent"].as_bool(), d["holder_after"].as_f64()), (Some(1016), Some(5), Some(100.0), Some(false), Some(true), Some(0.0)), "{d}");
    assert!((d["curve_before"].as_f64().unwrap() - v_before as f64 / 1e9).abs() < 1e-5 && (d["curve_after"].as_f64().unwrap() - v_after as f64 / 1e9).abs() < 1e-5 && (d["ref"].as_f64().unwrap() - v_before as f64 / 1e9).abs() < 1e-5);
    assert!((d["floor"].as_f64().unwrap() - v_after as f64 / 1e9).abs() < 1e-3 && d["limit"].as_f64().unwrap() > d["floor"].as_f64().unwrap() && d["crossed"] == true);
    // the paper at PD7's position rows, both exits (the monitor's generic per-kind block reads "fills")
    for row in ["5|0.2", "10|0.2", "20|0.2", "40|0.2", "80|0.2", "150|0.2", "-1|0.2"] { assert!(r[0]["fills"][row]["fill"].is_boolean() && r[0]["fills_x5"][row]["fill"].is_boolean(), "{row}"); }
    let f = &r[0]["fills"]["5|0.2"];
    assert_eq!((f["fill"].as_bool(), f["place"].as_u64(), f["slot"].as_u64(), f["exit_slot"].as_u64(), f["pnl"].as_array().map(|a| a.len()), r[0]["fills_x5"]["5|0.2"]["exit_slot"].as_u64()), (Some(true), Some(1), Some(1016), Some(1017), Some(3), Some(1021)), "{f}");
    assert!(c.lines.iter().any(|l| l.contains("PRESEND LIVE SPLIT RESULT") && l.contains("sale slot 1016 (account open)") && l.contains("5-slot exit")), "{:?}", c.lines.last());
    // NOTHING was sent, nothing armed, no position
    assert!(c.p.armed.is_empty() && c.p.pos.is_empty() && c.ev("presend_attempt").is_empty() && c.ev("presend_live_disarm").is_empty());
    assert!(c.cmds.iter().all(|m| !matches!(m, Cmd::Sell { .. })));
    // the status and run_end parts
    let st = c.p.status();
    assert!(st.contains("DIP62M SPLIT LOG: list 2") && st.contains("arms 1") && st.contains("results {sale 1}") && st.contains("would-send 21 tries over 3 of 3 slots") && st.contains("closed 0 / open 1 / ? 0") && st.contains("1-slot 1 fills"), "{st}");
    let fin = c.p.m62_finish().unwrap();
    assert_eq!((fin["split"]["arms"].as_u64(), fin["split"]["tries"].as_u64(), fin["split"]["sales"].as_u64(), fin["split"]["sale_closed"]["open"].as_u64(), fin["split"]["paper_row10"]["exit1"]["fills"].as_u64(), fin["split"]["paper_row10"]["exit5"]["fills"].as_u64(),
        fin["split"]["mode"].as_str(), fin["rival_tap"].as_bool(), fin.get("devx").is_none()), (Some(1), Some(21), Some(1), Some(1), Some(1), Some(1), Some("log"), Some(true), true), "{fin}");

    // token 2: the sale CLOSES the account (the tx's post balances carry no entry of the wallet), and only 2 rivals: the gate withholds
    let (mut t2, rem2) = split_token(&mut c, 2, 1100, h, 2);
    c.clock(1114);
    c.tb_skip.push(h);
    let e = t2.sell_tok(h, rem2); c.tx(1115, 5, vec![e], vec![]);
    c.clock(1123);
    let r = c.ev("presend_live_split_result");
    assert_eq!((r.len(), r[1]["dump"]["closed"].as_bool(), r[1]["dump"]["sent"].as_bool(), r[1]["dump"]["why"].as_str(), r[1]["tries"].as_u64(), r[1]["withheld"]["rival_gate"].as_u64(), r[1]["fills"]["5|0.2"]["why"].as_str()),
        (2, Some(true), Some(false), Some("rival_gate"), Some(0), Some(2), Some("rival_gate")), "{}", r[1]);
    assert_eq!(r[1]["slots"][0][2].as_u64(), Some(2));
    assert!(c.p.status().contains("closed 1 / open 1 / ? 0") && c.p.status().contains("withheld {rival_gate 2}"), "{}", c.p.status());
    // A HOLDER WITH A PD7 WINDOW KEEPS THAT ONE: by now PD7's OWN list has the wallet (its two fast exits above), so PD7 arms it at
    // its buy on token 3; its partial sell there arms no SPLIT window
    let mut t3 = Tk::new(3);
    c.launches.push(t3.launch.clone());
    let dev = t3.buy(CREATOR, 3 * S / 10);
    c.tx(1200, 1, vec![dev], vec![t3.create()]);
    for i in 0..3u8 { let e = t3.buy(w(0xE0 + i), S); c.tx(1201, 2 + i as u64, vec![e], vec![]); }
    let e = t3.buy(h, 33 * S / 10); let tok = e.tok; c.tx(1205, 5, vec![e], vec![]);
    assert_eq!(c.ev("presend_live_predl7_arm").last().map(|a| a["holder"].as_str() == Some(b58(&h).as_str())), Some(true), "PD7's own arm of the wallet");
    let e = t3.sell_tok(h, tok * 4 / 10); c.tx(1212, 5, vec![e], vec![]);
    assert_eq!((c.ev("presend_live_split_arm").len(), mst(&mut c).core.refused.get("pd7_window").copied()), (2, Some(1)));
    // THE OVERLAP: token 4 where PD7 itself has a LIVE window on the token (another holder) at SPLIT's arm: recorded
    let (hp, h4) = (w(0x62), w(0x64));
    c.list(hp);
    let mut t4 = Tk::new(4);
    c.launches.push(t4.launch.clone());
    let dev = t4.buy(CREATOR, 3 * S / 10);
    c.tx(1300, 1, vec![dev], vec![t4.create()]);
    for i in 0..3u8 { let e = t4.buy(w(0xE0 + i), S); c.tx(1301, 2 + i as u64, vec![e], vec![]); }
    let e = t4.buy(h4, 33 * S / 10); let tok = e.tok; c.tx(1305, 5, vec![e], vec![]);
    let e = t4.buy(hp, 33 * S / 10); c.tx(1310, 5, vec![e], vec![]);
    let pid = c.ev("presend_live_predl7_arm").last().and_then(|a| a["w"].as_u64()).expect("PD7 armed live on token 4");
    let e = t4.sell_tok(h4, tok * 4 / 10); c.tx(1312, 5, vec![e], vec![]);
    let a = c.ev("presend_live_split_arm");
    assert_eq!((a.len(), a[2]["armed_other"].as_str(), c.p.armed.get(&t4.mint).copied()), (3, Some("predl7"), Some(pid)), "{}", a[2]);
    assert!(c.p.status().contains("overlap at the arm: windows {predl7 1}"), "{}", c.p.status());
    // the run's end: the open window gets its record
    c.p.m62_flush_end(); c.pump();
    let r = c.ev("presend_live_split_result");
    assert_eq!((r.len(), r[2]["result"].as_str(), r[2]["armed_other"].as_str()), (3, Some("run_end"), Some("predl7")));
    let _ = std::fs::remove_file(&sf);
}

/// LIVE SPLIT: a real PD7-style window at the FIRST SEND SLOT, with the ceiling floor(rem / 2) in the Lighthouse instruction (amount
/// on odd tries, closed on even), the limit's min-out, the kind's size / k / exit; the rival gate and the band withhold; the fill and
/// exit carry the kind; the one-position cap across kinds; the T2 take-over; leaving live
#[test]
fn dip62m_split_live_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (h, h2, h3) = (w(0x61), w(0x62), w(0x63));
    let sf = sfile("live", &[h, h2, h3]);
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), Some(&sf), None, &[])).unwrap().unwrap());
    c.p.m62_ctl_apply(m_parse(br#"{"split": "log"}"#, S), "test");
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "split_size": 0.25, "split_exit_slots": 3}"#, S), "test"); c.pump();
    assert_eq!(mst(&mut c).mode[0], Mode::Live);
    let (mut tk, rem) = split_token(&mut c, 1, 1000, h, 3);
    let a = c.ev("presend_live_split_arm");
    assert_eq!((a[0]["mode"].as_str(), a[0]["size"].as_u64(), a[0]["size_live"].as_u64(), a[0].get("w").is_none()), (Some("live"), Some(200_000_000), Some(250_000_000), true));
    // sa and sa + 1: no window yet (nothing can be sent before sa + 2)
    c.clock(1013);
    assert!(c.p.armed.is_empty() && c.ev("presend_live_split_go").is_empty());
    let e = tk.buy(w(0xF1), S / 2); c.tx(1013, 950, vec![e], vec![]);
    // sa + 2: THE WINDOW
    c.clock(1014);
    let g = c.ev("presend_live_split_go");
    let id = g[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", g[0]));
    assert_eq!((g.len(), g[0]["kind"].as_str(), g[0]["slot"].as_u64(), g[0]["ceiling"].as_u64(), c.p.armed.get(&tk.mint).copied()), (1, Some("split"), Some(1014), Some(rem / 2), Some(id)));
    assert!(c.lines.iter().any(|l| l.contains(&format!("PRESEND LIVE SPLIT ARM w{id}"))));
    let sw = c.swin(id).unwrap();
    let x = sw.pd7.clone().unwrap();
    assert_eq!((sw.spend, sw.en_slot, sw.rearm, sw.pace.iv, x.var, sw.vsol, sw.vtok), (250_000_000, 1032, false, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 7, pm::SPLIT, tk.v, tk.t));
    assert_eq!(x.m, Some(ps62m::MW { kind: pm::SPLIT, rem: rem as f64, wh: None, p: MP }), "3 rivals in the slots before: sent");
    assert!((x.ref_vsol - tk.v as f64).abs() < 1.0 && (x.bal - rem as f64).abs() < 1.0, "the reference = the curve at the end of the previous slot");
    assert!(!x.rv.on, "PD7's own rival gate does not judge it");
    // THE HOLDER CHECK: the wallet's real token account, the ceiling floor(0.5 x rem)
    assert_eq!(x.hold, Some((tacct(&h, &tk.mint), rem / 2)));
    // THE LIMIT: min tokens out so that the curve after our buy <= ref - 0.4 x (ref - floor); nothing fills at the price now
    let (min_out, _, vl) = ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap();
    let k = sw.vsol as f64 * sw.vtok as f64;
    assert_eq!((min_out, vl), { let v = pm::split_try_limit(tk.v as f64, k, rem as f64, 250_000_000, sw.fr, 0.4).unwrap(); (v.0, v.2) });
    let floor = k / (k / tk.v as f64 + rem as f64);
    let net = 250_000_000.0 / (1.0 + sw.fr);
    assert!((vl as f64 + net - (tk.v as f64 - 0.4 * (tk.v as f64 - floor))).abs() < 2.0, "the limit state + our buy = ref - 0.4 x (ref - floor)");
    assert!(pl::buy_out(sw.vsol, sw.vtok, sw.spend, sw.fr) < min_out, "no fill at the price now");
    // after the wallet sold everything it kept the curve is at the floor: the same try fills there
    let vt_floor = (k / floor) as u64;
    assert!(pl::buy_out(floor as u64, vt_floor, sw.spend, sw.fr) >= min_out);
    // the sender's try: the Lighthouse instruction right after the guard, amount <= ceiling (try 1) / account closed (try 2)
    let guard = guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 461_000_123);
    let tip = Some(([0x77u8; 32], 200_000u64));
    let build_n = |n: u32| { let (mut ixs, mut r) = att_ixs_fee(USER, &sw, min_out, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard.clone(), tip); add_holder(sw.pd7.as_ref(), n, &mut ixs, &mut r); (ixs, r) };
    let ((amt, ra), (cls, _)) = (build_n(1), build_n(2));
    assert_eq!((amt.len(), ra, amt[3].program, cls[3].program), (8, pl::Roles { guard: Some(2), ata: Some(4), buy: Some(6), tip: Some(7) }, *LIGHTHOUSE, *LIGHTHOUSE));
    assert_eq!(amt[3].accounts.iter().map(|m| (m.key, m.signer, m.writable)).collect::<Vec<_>>(), vec![(tacct(&h, &tk.mint), false, false)]);
    assert_eq!((amt[3].data.clone(), cls[3].data.clone()), (p7::lh_token_amount_le(rem / 2).to_vec(), p7::lh_account_closed().to_vec()));
    // the kind on the machinery: its records' kind, its own exit (the hot key: 3 slots), its size
    assert_eq!((c.p.pd7_kind(id), c.p.pd7_exit(id), c.p.pd7_w(id), c.p.pd7_spend(id), c.p.rearm_w(id)), ("split", Some((3, 0)), true, Some(250_000_000), false));
    // the next slot: the reference follows the curve at the end of 1014; the wallet's qualifying sale at 1015 -> the 30 ms stop
    let e = tk.buy(w(0xF2), S / 2); c.tx(1014, 951, vec![e], vec![]);
    c.clock(1015);
    assert!((c.swin(id).unwrap().pd7.unwrap().ref_vsol - tk.v as f64).abs() < 1.0);
    let e = tk.sell_tok(h, rem); c.tx(1015, 5, vec![e], vec![]);
    assert!(c.p.wins[&id].stop_at.is_some() && c.swin(id).unwrap().stop_ns < u64::MAX, "PD7's \"holder down to half\" stop");
    // a try of the window fills right behind the sale: the fill / disarm / exit records carry the kind; the exit 3 slots later
    let sg = c.att(id, tk.mint, 1015);
    let e = tk.buy(USER, 246_913_580);
    c.tx_as(1015, 40, sg, Some(USER), vec![e], vec![]);
    let f = c.ev("presend_live_fill");
    assert_eq!((f.len(), f[0]["kind"].as_str(), f[0]["spend"].as_u64(), f[0]["predl7"]["variant"].as_str(), f[0]["predl7"]["holder"].as_str()), (1, Some("split"), Some(250_000_000), Some("split"), Some(b58(&h).as_str())), "{f:?}");
    let dz = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id).unwrap();
    assert_eq!((dz["why"].as_str(), dz["kind"].as_str(), dz["predl7"]["variant"].as_str(), dz["predl7"]["stop"].as_str()), (Some("filled"), Some("split"), Some("split"), Some("holder_dumped")));
    assert_eq!(ps52_predl7::kind_line("x".into(), Some(c.p.pd7_kind(id))), "x [split]", "the REALIZED line's tag");
    // THE CAP across kinds: while the SPLIT position is open a PD7 arm is refused live "predl7_cap" (one position of the family)
    c.mode(Mode::Live);
    let hp = w(0x71);
    c.list(hp);
    let mut t9 = Tk::new(9);
    c.launches.push(t9.launch.clone());
    let dev = t9.buy(CREATOR, 3 * S / 10); c.tx(1015, 60, vec![dev], vec![t9.create()]);
    let e = t9.buy(w(0xE0), 5 * S); c.tx(1015, 61, vec![e], vec![]);
    let e = t9.buy(hp, 33 * S / 10); c.tx(1015, 62, vec![e], vec![]);
    assert_eq!(c.ev("presend_live_predl7_arm").last().map(|a| a["live_skip"].as_str()), Some(Some("predl7_cap")));
    c.clock(1016); c.clock(1017);
    assert!(c.ev("presend_live_exit").is_empty(), "the hot key's 3 slots, not PD7's 1");
    c.clock(1018);
    let xr = c.ev("presend_live_exit");
    assert_eq!((xr.len(), xr[0]["why"].as_str(), xr[0]["slots_held"].as_i64(), xr[0]["w"].as_u64(), xr[0]["kind"].as_str()), (1, Some("time-limit"), Some(3), Some(id), Some("split")), "{xr:?}");
    assert!(c.p.status().contains("SPLIT LIVE") && c.p.status().contains("live windows 1 fills 1"), "{}", c.p.status());

    // token 2: only 2 rivals -> the window arms at its first send slot but its tries are WITHHELD by the rival gate
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), Some(&sf), None, &[])).unwrap().unwrap());
    c.p.m62_ctl_apply(m_parse(br#"{"split": "log"}"#, S), "test");
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live"}"#, S), "test"); c.pump();
    let (t2, _) = split_token(&mut c, 2, 1100, h2, 2);
    c.clock(1114);
    let id2 = c.ev("presend_live_split_go")[0]["w"].as_u64().unwrap();
    let sw = c.swin(id2).unwrap();
    assert_eq!((sw.spend, sw.pd7.as_ref().unwrap().m.as_ref().unwrap().wh, ps52_predl7::att_limit(sw.pd7.as_ref().unwrap(), sw.vsol, sw.vtok, sw.spend, sw.fr)), (200_000_000, Some("split_rival_withheld"), Err("split_rival_withheld")));
    assert_eq!(c.p.pd7_exit(id2), Some((1, 0)), "the default exit: 1 slot");
    // a third rival fails on the mint: the next slot's verdict releases the tries
    fail(&mut c, 1114, 0xDD, t2.mint); c.p.rg49_drain();
    c.clock(1116);
    assert_eq!(c.swin(id2).unwrap().pd7.unwrap().m.unwrap().wh, None);
    // THE T2 TAKE-OVER: a T2 trigger / re-arm check on the token ends the window "superseded"
    c.p.pd7_take_over(&t2.mint); c.pump();
    let dz = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id2).unwrap();
    assert_eq!((dz["why"].as_str(), dz["kind"].as_str(), c.p.armed.contains_key(&t2.mint)), (Some("superseded"), Some("split"), false));
    // its rule's window lives on as paper; the result names the live window
    c.clock(1134);
    let r = c.ev("presend_live_split_result");
    assert_eq!((r.len(), r[0]["result"].as_str(), r[0]["w"].as_u64(), r[0]["mode"].as_str()), (1, Some("no_sale"), Some(id2), Some("live")));
    // LEAVING LIVE ends the kind's armed windows "predl7_mode"; the 0.85 stop ends one "split_stop"
    let (t3, _) = split_token(&mut c, 3, 1200, h3, 3);
    c.clock(1214);
    let id3 = c.ev("presend_live_split_go")[1]["w"].as_u64().unwrap();
    c.p.m62_ctl_apply(m_parse(br#"{"split": "log"}"#, S), "test"); c.pump();
    assert_eq!((c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id3).map(|r| r["why"].as_str() == Some("predl7_mode")), c.p.armed.contains_key(&t3.mint)), (Some(true), false));
    let fin = c.p.m62_finish().unwrap();
    assert_eq!((fin["split"]["live_windows"].as_u64(), fin["split"]["live_ends"]["superseded"].as_u64(), fin["split"]["live_ends"]["predl7_mode"].as_u64(), fin["split"]["went"].as_u64()), (Some(2), Some(1), Some(1), Some(2)), "{fin}");

    // WITHOUT THE RIVAL TAP a live window does not send ("split_no_tap"), and the paper counts no try either (the same verdict)
    let mut c = Ctx::with(cfg(&mflags(&GUARDED, Some(&sf), None, &[])).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.contains("NO rival tap")));
    c.p.m62_ctl_apply(m_parse(br#"{"split": "log"}"#, S), "test");
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live"}"#, S), "test"); c.pump();
    let (mut t4, rem4) = split_token(&mut c, 4, 1000, h, 0);
    c.clock(1014);
    let id4 = c.ev("presend_live_split_go")[0]["w"].as_u64().unwrap();
    let sw = c.swin(id4).unwrap();
    assert_eq!(ps52_predl7::att_limit(sw.pd7.as_ref().unwrap(), sw.vsol, sw.vtok, sw.spend, sw.fr), Err("split_no_tap"));
    // the others dump: under 0.85 x the curve after the arming sale -> the window ends for good
    for i in 0..5u8 { let q = c.tb[&(t4.mint, w(0xE0 + i))]; let e = t4.sell_tok(w(0xE0 + i), q); c.tx(1014, 10 + i as u64, vec![e], vec![]); }
    let e = t4.sell_tok(h, rem4 / 3); c.tx(1014, 30, vec![e], vec![]);
    assert!((t4.v as f64) < 0.85 * c.ev("presend_live_split_arm")[0]["curve"].as_f64().unwrap() * 1e9, "{}", t4.v);
    c.clock(1015);
    let dz = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id4).unwrap();
    let r = c.ev("presend_live_split_result");
    assert_eq!((dz["why"].as_str(), r[0]["result"].as_str(), r[0]["no_tap"].as_bool(), r[0]["slots"][0][1].as_u64(), r[0]["slots"][0][3].as_str()), (Some("split_stop"), Some("stop"), Some(true), Some(0), Some("no_tap")));

    // NEVER LIVE in an unguarded run (the holder check is the condition), nor without the wallet's real account (no true-balance book)
    for (base, why) in [(&UNG[..], "m62_unguarded"), (&ON[..], "predl7_no_account")] {
        let mut c = Ctx::with(cfg(&mflags(base, Some(&sf), None, &[])).unwrap().unwrap());
        c.p.m62_ctl_apply(m_parse(br#"{"split": "log"}"#, S), "test");
        c.p.m62_ctl_apply(m_parse(br#"{"split": "live"}"#, S), "test"); c.pump();
        split_token(&mut c, 1, 1000, h, 0);
        c.clock(1014);
        let g = c.ev("presend_live_split_go");
        assert_eq!((g.len(), g[0]["live_skip"].as_str(), g[0].get("w").is_none(), c.p.armed.len()), (1, Some(why), true, 0), "{why}");
        assert!(c.lines.iter().any(|l| l.contains("SPLIT NOT armed live") && l.contains(why)));
    }
    let _ = std::fs::remove_file(&sf);
}

fn bl_file(name: &str, ws: &[Pk]) -> String {
    let p = std::env::temp_dir().join(format!("dip62m-bl-{}-{name}.json", std::process::id()));
    std::fs::write(&p, serde_json::json!({"version": 3, "wallets": ws.iter().map(|k| serde_json::json!({"w": b58(k), "why": "test"})).collect::<Vec<_>>()}).to_string()).unwrap();
    p.to_string_lossy().to_string()
}
/// token `k`: the dev buys `sol` in the CREATE tx at slot `b` (it pays the create: it is the launcher)
fn devx_token(c: &mut Ctx, k: u8, b: u64, dev: Pk, sol: u64) -> (Tk, u64) {
    let mut tk = Tk::new(k);
    c.launches.push(tk.launch.clone());
    let e = tk.buy(dev, sol);
    let tok = e.tok;
    c.tx(b, 1, vec![e], vec![tk.create()]);
    (tk, tok)
}

/// DEVX in LOG and LIVE: the arm at the dev's create-slot buy (T2 arms nothing there, as before), the delay, the window at
/// create + delay with the ceiling floor(1.5% of bought) and the 2/3 min-out, the full exit, the paper, the exit slots key; THE
/// BLOCKLIST: the dev itself listed does not block ("bl": true), another listed holder does
#[test]
fn dip62m_devx_log_live_blocklist() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (d, d2, bad) = (w(0x41), w(0x42), w(0x4B));
    let df = dfile("live", &[(d, 3), (d2, 1)]);
    let bl = bl_file("devx", &[d, bad]);
    let mut base = guarded_rg(); base.extend(["--presend-live-blocklist", leak(&bl)]);
    let mut c = Ctx::with(cfg(&mflags(&base, None, Some(&df), &[])).unwrap().unwrap());
    assert!(c.lines.iter().any(|l| l.contains("DIP62M DEVX (arm kind \"devx\"): list 2 devs") && l.contains("8 tries per slot")), "{:?}", c.lines);
    assert_eq!(c.ev("presend_live_devx_start")[0]["cfg"]["k"], 8);
    // LOG: the dev buys 5 SOL (14.3% of supply) in the create tx -> the arm record; T2 arms nothing on it
    let (mut tk, bought) = devx_token(&mut c, 1, 2000, d, 5 * S);
    let a = c.ev("presend_live_devx_arm");
    assert_eq!((a.len(), a[0]["mode"].as_str(), a[0]["kind"].as_str(), a[0]["wallet"].as_str(), a[0]["create_slot"].as_u64(), a[0]["bought"].as_f64(), a[0]["delay"].as_u64(), a[0]["ceiling"].as_u64(), a[0]["bl"].as_bool()),
        (1, Some("log"), Some("devx"), Some(b58(&d).as_str()), Some(2000), Some(bought as f64), Some(3), Some((bought as f64 * 0.015).floor() as u64), Some(true)), "{a:?}");
    assert_eq!((a[0]["window"]["first_slot"].as_u64(), a[0]["window"]["last_slot"].as_u64(), a[0]["age"].as_i64(), a[0]["k"].as_u64(), a[0]["size"].as_u64()), (Some(2003), Some(2150), Some(0), Some(8), Some(200_000_000)));
    assert!(c.ev("presend_live_arm").is_empty() && c.p.armed.is_empty(), "T2 is unchanged: nothing of it arms in the create slot");
    c.clock(2003); c.clock(2004);
    assert!(c.p.armed.is_empty() && c.ev("presend_live_devx_go").is_empty(), "log: nothing armed");
    // its full exit at 2005 (the account closed in the same tx): the result with the paper
    c.tb_skip.push(d);
    let e = tk.sell_tok(d, bought); c.tx(2005, 5, vec![e], vec![]);
    c.tb_skip.clear();
    let e = tk.buy(w(0xF2), S); c.tx(2005, 9, vec![e], vec![]);
    c.clock(2012);
    let r = c.ev("presend_live_devx_result");
    assert_eq!((r.len(), r[0]["mode"].as_str(), r[0]["result"].as_str(), r[0]["bought"].as_f64(), r[0]["tries"].as_u64(), r[0]["armed_slots"].as_u64(), r[0]["dump"]["slot"].as_u64(), r[0]["dump"]["closed"].as_bool(), r[0]["dump"]["pct_sold"].as_f64(), r[0]["bl"].as_bool()),
        (1, Some("log"), Some("sale"), Some(bought as f64), Some(24), Some(3), Some(2005), Some(true), Some(100.0), Some(true)), "{}", r[0]);
    assert_eq!((r[0]["fills"]["5|0.2"]["fill"].as_bool(), r[0]["fills"]["5|0.2"]["exit_slot"].as_u64(), r[0]["fills_x5"]["5|0.2"]["exit_slot"].as_u64(), r[0]["slots"][0][0].as_u64(), r[0]["slots"][0][1].as_u64()), (Some(true), Some(2006), Some(2010), Some(2003), Some(8)));
    assert!(c.ev("presend_attempt").is_empty() && c.p.pos.is_empty());

    // LIVE (after a held "live"): token 2, the same dev. It is on our blocklist (as the holder AND as the launcher: it paid the
    // create): NOT a block for this kind, recorded "bl": true
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "live"}"#, S), "test");
    assert_eq!((mst(&mut c).mode[1], mst(&mut c).held[1]), (Mode::Log, true));
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "log"}"#, S), "test");
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "live", "devx_size": 0.3}"#, S), "test"); c.pump();
    let (mut t2, b2) = devx_token(&mut c, 2, 2100, d, 5 * S);
    assert!(c.p.bl_hit(&t2.mint, &d, "whale", Some(b2 as i64)).is_some() && c.p.bl_send_hit(&t2.mint).is_some(), "every other window's blocklist rules would block / withhold here");
    let e = t2.buy(w(0xF4), S); c.tx(2101, 3, vec![e], vec![]);
    c.clock(2102);
    assert!(c.p.armed.is_empty() && c.ev("presend_live_devx_go").is_empty(), "not before create + delay");
    c.clock(2103);
    let g = c.ev("presend_live_devx_go");
    let id = g[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live: {}", g[0]));
    assert_eq!((g.len(), g[0]["bl"].as_bool(), g[0]["slot"].as_u64(), c.p.armed.get(&t2.mint).copied()), (1, Some(true), Some(2103), Some(id)));
    let sw = c.swin(id).unwrap();
    let x = sw.pd7.clone().unwrap();
    assert_eq!((sw.spend, sw.en_slot, sw.pace.iv, x.var, sw.blk), (300_000_000, 2250, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 8, pm::DEVX, None), "the per-send blocklist does not count the dev either");
    assert_eq!(x.m.as_ref().map(|m| (m.kind, m.wh)), Some((pm::DEVX, None)));
    // THE HOLDER CHECK: floor(0.015 x bought) on the dev's real account, amount on odd tries / closed on even
    let ceiling = (b2 as f64 * 0.015).floor() as u64;
    assert_eq!(x.hold, Some((tacct(&d, &t2.mint), ceiling)));
    // THE MIN-OUT: the stricter of the price cap and 2/3 of the post-exit tokens (the engine's integer curve as the check)
    let (min_out, _, vl) = ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap();
    let k = sw.vsol as u128 * sw.vtok as u128;
    let vt_post = sw.vtok + b2;
    let vs_post = (k / vt_post as u128) as u64;
    let post_out = pl::buy_out(vs_post, vt_post, sw.spend, sw.fr);
    let b = pm::devx_bounds(sw.vsol as f64, k as f64, b2 as f64, sw.spend, sw.fr, &DP).unwrap();
    assert_eq!((min_out, b.binding, vl), (b.q, "cap", b.cap.unwrap().1 as u64));
    assert!((b.floor - vs_post as f64).abs() <= 1.0 && (b.q_minout as f64 - post_out as f64 * 2.0 / 3.0).abs() / (post_out as f64) < 1e-6 && min_out > b.q_minout);
    let net = sw.spend as f64 / (1.0 + sw.fr);
    assert!((vl as f64 + net - (sw.vsol as f64 - 0.4 * (sw.vsol as f64 - vs_post as f64))).abs() < 3.0, "the cap's state + our buy = ref - 0.4 x (ref - floor)");
    // THE CAP AT WORK: the dev has NOT sold (the price at ref): the 2/3 rule alone would pass, the try's min-out does not
    let pre_out = pl::buy_out(sw.vsol, sw.vtok, sw.spend, sw.fr);
    assert!(pre_out >= b.q_minout && pre_out < min_out, "{pre_out} vs minout {} / cap {min_out}", b.q_minout);
    // after its full exit the same try fills
    assert!(post_out >= min_out);
    assert_eq!((g[0]["binding"].as_str(), g[0]["min_out"].as_u64(), g[0]["p"]["f"].as_f64(), g[0]["limit"].as_f64().map(|l| (l * 1e9 - b.cap.unwrap().0).abs() < 1e4)), (Some("cap"), Some(min_out), Some(0.4), Some(true)), "{}", g[0]);
    let guard = guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 461_000_123);
    let build_n = |n: u32| { let (mut ixs, mut r) = att_ixs_fee(USER, &sw, min_out, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard.clone(), Some(([0x77u8; 32], 200_000u64))); add_holder(sw.pd7.as_ref(), n, &mut ixs, &mut r); ixs };
    let (amt, cls) = (build_n(1), build_n(2));
    assert_eq!((amt[3].program, amt[3].data.clone(), cls[3].data.clone(), amt[3].accounts[0].key), (*LIGHTHOUSE, p7::lh_token_amount_le(ceiling).to_vec(), p7::lh_account_closed().to_vec(), tacct(&d, &t2.mint)));
    // the exit: 1 slot; the hot key moves it
    assert_eq!((c.p.pd7_kind(id), c.p.pd7_exit(id), c.p.pd7_spend(id)), ("devx", Some((1, 0)), Some(300_000_000)));
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "live", "devx_size": 0.3, "devx_exit_slots": 4}"#, S), "test");
    assert_eq!(c.p.pd7_exit(id), Some((4, 0)));
    // the dev buys more: the ceiling's base follows; its partial sell is not the exit; its full exit stops the tries (30 ms)
    let e = t2.buy(d, S); let b3 = b2 + e.tok; c.tx(2103, 20, vec![e], vec![]);
    assert_eq!(c.swin(id).unwrap().pd7.unwrap().hold.unwrap().1, (b3 as f64 * 0.015).floor() as u64);
    let e = t2.sell_tok(d, b3 / 2); c.tx(2104, 5, vec![e], vec![]);
    assert!(c.p.wins[&id].stop_at.is_none());
    c.clock(2105);
    assert!((c.swin(id).unwrap().pd7.unwrap().bal - (b3 - b3 / 2) as f64).abs() < 1.0, "the predicted post-exit curve follows what it still holds");
    let e = t2.sell_tok(d, b3 - b3 / 2); c.tx(2105, 5, vec![e], vec![]);
    assert!(c.p.wins[&id].stop_at.is_some());
    c.p.disarm(id, "whale_sold"); c.pump();
    let dz = c.ev("presend_live_disarm").into_iter().find(|r| r["w"] == id).unwrap();
    assert_eq!((dz["kind"].as_str(), dz["predl7"]["variant"].as_str(), dz["predl7"]["holder_acct"].as_str()), (Some("devx"), Some("devx"), Some(b58(&tacct(&d, &t2.mint)).as_str())));

    // ANOTHER listed wallet holds >= 3% of the token: the blocklist blocks as for every window
    let (mut t3, _) = devx_token(&mut c, 3, 2200, d2, 5 * S);
    let e = t3.buy(bad, 2 * S); c.tx(2200, 9, vec![e], vec![]);
    c.clock(2201);
    let g = c.ev("presend_live_devx_go");
    assert_eq!((g.len(), g[1]["live_skip"].as_str(), g[1].get("w").is_none(), g[1].get("bl").is_none(), c.p.armed.contains_key(&t3.mint)), (2, Some("blocklist"), true, true, false), "{}", g[1]);
    assert_eq!(c.p.bl_send_hit_except(&t3.mint, &d2).map(|x| x.0), Some(bad));
    let st = c.p.status();
    assert!(st.contains("DEVX LIVE") && st.contains("skips {blocklist 1}") && st.contains("wallet on the blocklist 2"), "{st}");
    let fin = c.p.m62_finish().unwrap();
    assert_eq!((fin["devx"]["arms"].as_u64(), fin["devx"]["live_windows"].as_u64(), fin["devx"]["live_skips"]["blocklist"].as_u64(), fin["devx"]["overlap"]["blocklisted_wallet"].as_u64(), fin["devx"]["exit_slots"].as_u64()), (Some(3), Some(1), Some(1), Some(2), Some(4)), "{fin}");

    // the "predl7" key going off stops the rule's feed: every window of the kinds goes with it
    let (t4, _) = devx_token(&mut c, 4, 2300, d2, 5 * S);
    c.clock(2301);
    let id4 = c.ev("presend_live_devx_go").last().and_then(|g| g["w"].as_u64()).expect("armed live");
    c.mode(Mode::Off);
    assert!(!c.p.armed.contains_key(&t4.mint) && c.ev("presend_live_disarm").iter().any(|r| r["w"] == id4 && r["why"] == "predl7_mode") && mst(&mut c).core.armed_now(pm::DEVX) == 0);
    let _ = (std::fs::remove_file(&df), std::fs::remove_file(&bl));
}

/// OFF (neither list flag): no kind, no record, no key, no status / run_end part; the keys in the control file are ignored; the PD7
/// window of the same run is byte-for-byte a dip62l window (no dip62m field)
#[test]
fn dip62m_off_is_dip62l() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let h = w(0x61);
    let mut c = Ctx::new(&UNG);
    assert!(!c.lines.iter().any(|l| l.contains("DIP62M")));
    assert!(!mst(&mut c).any() && mst(&mut c).core.on == [false, false] && mst(&mut c).mode == [Mode::Off; 2]);
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "devx": "live", "split_size": 0.2}"#, S), "test");
    c.p.m62_list_check(true); c.p.m62_flush_end(); c.pump();
    assert!(c.ev("presend_live_ledger_mode").iter().all(|r| r.get("dip62m").is_none()));
    c.list(h);
    c.mode(Mode::Live);
    let (mut tk, tok) = c.token(1, h, 33 * S / 10, 10);
    let id = c.ev("presend_live_predl7_arm")[0]["w"].as_u64().unwrap();
    assert_eq!(c.swin(id).unwrap().pd7.unwrap().m, None, "a PD7 window carries nothing of dip62m: PD7's own limit");
    // a sell that would arm SPLIT, a create-slot buy that would arm DEVX: nothing
    let e = tk.sell_tok(h, tok * 4 / 10); c.tx(1012, 5, vec![e], vec![]);
    devx_token(&mut c, 2, 1013, h, 5 * S);
    c.clock(1030);
    assert!(c.recs.iter().all(|r| { let e = r["ev"].as_str().unwrap_or(""); !e.contains("split") && !e.contains("devx") }));
    assert!(c.recs.iter().all(|r| !r.to_string().contains("dip62m")));
    let fs = c.p.fs_map();
    assert!(fs.get("split").is_none() && fs.get("devx").is_none() && fs.get("split_size").is_none() && fs.get("devx_exit_slots").is_none());
    assert!(!c.p.status().contains("DIP62M") && c.p.m62_finish().is_none() && c.p.m62_fs().is_empty() && c.p.tb62.is_none());
    assert!(cfg(&UNG).unwrap().unwrap().json().get("dip62m").is_none());
}

/// THE KINDS IN LOG CHANGE NOTHING ELSE: the parity tapes with PD7 on, without and with both lists (every wallet of the tapes on
/// both): every record and line that is not dip62m's own is identical
#[test]
fn dip62m_log_changes_nothing_else() {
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
    let dir = std::env::temp_dir();
    let (sf, df) = (dir.join(format!("dip62m-golden-s-{}.json", std::process::id())).to_string_lossy().to_string(), dir.join(format!("dip62m-golden-d-{}.json", std::process::id())).to_string_lossy().to_string());
    std::fs::write(&sf, serde_json::json!({"split_list": 1, "wallets": users.iter().collect::<Vec<_>>()}).to_string()).unwrap();
    std::fs::write(&df, serde_json::json!({"devx_list": 1, "devs": users.iter().map(|u| serde_json::json!({"w": u, "delay": 2})).collect::<Vec<_>>()}).to_string()).unwrap();
    let strip = |l: &str| -> Option<String> {
        if l.contains("DIP62M") || l.contains("PRESEND LIVE SPLIT") || l.contains("PRESEND LIVE DEVX") { return None; }
        // the status line's part (the last one)
        let l = match l.find(" | DIP62M ") { Some(i) => &l[..i], None => l };
        let (tag, body) = l.split_at(2.min(l.len()));
        if tag != "R " && tag != "F " { return Some(l.to_string()); }
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return Some(l.to_string()) };
        let ev = v["ev"].as_str().unwrap_or("").to_string();
        if ev.starts_with("presend_live_split_") || ev.starts_with("presend_live_devx_") || ev == "presend_live_filter_state" { return None; }
        fn deep(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(o) => { o.remove("dip62m"); o.remove("fh"); o.remove("fv"); for x in o.values_mut() { deep(x); } }
                serde_json::Value::Array(a) => a.iter_mut().for_each(deep),
                _ => {}
            }
        }
        deep(&mut v);
        Some(format!("{tag}{v}"))
    };
    let (mut n_arm, mut n_res) = (0usize, 0usize);
    for (tag, ps, fe) in [(1u8, arbx::presend::Params::default(), 7u64), (2, arbx::presend::Params { whale_pct: 6.0, tp: 0.20, ..Default::default() }, 5), (3, arbx::presend::Params::default(), 0)] {
        let base: Vec<&'static str> = vec!["--presend-live-predl7", "on", "--presend-live-ann", "on"];
        let a = dip26_tests::golden_pass(tag, &base, ps.clone(), fe).unwrap();
        let mut ex = base.clone(); ex.extend_from_slice(&["--presend-live-split-list", leak(&sf), "--presend-live-devx-list", leak(&df)]);
        let b = dip26_tests::golden_pass(tag, &ex, ps, fe).unwrap();
        n_arm += b.iter().filter(|l| l.contains("\"presend_live_split_arm\"") || l.contains("\"presend_live_devx_arm\"")).count();
        n_res += b.iter().filter(|l| l.contains("\"presend_live_split_result\"") || l.contains("\"presend_live_devx_result\"")).count();
        let (a, b): (Vec<String>, Vec<String>) = (a.iter().filter_map(|l| strip(l)).collect(), b.iter().filter_map(|l| strip(l)).collect());
        assert_eq!(a.len(), b.len(), "pass {tag}");
        for (x, y) in a.iter().zip(&b) { assert_eq!(x, y, "pass {tag}: a record / line differs with the dip62m kinds in log"); }
    }
    let _ = (std::fs::remove_file(&sf), std::fs::remove_file(&df));
    eprintln!("dip62m golden: {n_arm} split / devx arm records, {n_res} result records on the parity tapes; every other record and line identical");
    assert_eq!(n_arm, n_res, "every armed window got its result record by the run's end");
}

/// EVERY RULE PARAMETER'S HOT KEY, pure: the table (names, defaults, ranges), the parse of each key (range ends, outside, a
/// fraction for an integer, a string), "off" where it exists
#[test]
fn dip62m_param_keys_parse() {
    use ps62m::{pget, pjson, pset, PKEYS, NP};
    assert_eq!(PKEYS.len(), NP);
    let defaults: [(&str, f64); 27] = [("split_k", 7.0), ("split_sold_lo", 0.10), ("split_sold_hi", 0.70), ("split_rem_min_pct", 4.0), ("split_age_min", 5.0), ("split_first", 2.0), ("split_last", 20.0), ("split_ref_lo", 35.0),
        ("split_ref_hi", 110.0), ("split_stop", 0.85), ("split_rivals_min", 2.0), ("split_rival_slots", 20.0), ("split_f", 0.4), ("split_half", 0.5), ("devx_k", 8.0), ("devx_bal_min_pct", 2.0), ("devx_out", 0.015),
        ("devx_window", 150.0), ("devx_minout", 2.0 / 3.0), ("devx_f", 0.4), ("devx_delay_add", 0.0),
        ("devx_quiet_n1", 5.0), ("devx_quiet_t1", 2.0), ("devx_quiet_n2", 20.0), ("devx_quiet_t2", 4.0), ("devx_quiet_t3", 0.0), ("devx_cu_price", 0.0)];
    for (i, k) in PKEYS.iter().enumerate() {
        assert_eq!((k.name, pget(&MP, i)), defaults[i], "the compiled default = the rule's number");
        assert_eq!(k.kind, if k.name.starts_with("split_") { 0 } else { 1 });
        assert!(pget(&MP, i) >= k.lo && pget(&MP, i) <= k.hi);
        // absent; the range's ends; just outside; a fraction for an integer; a string
        assert_eq!(m_parse(b"{}", S).unwrap().par[i], Kv::Absent);
        for v in [k.lo, k.hi] { let c = m_parse(format!(r#"{{"{}": {v}}}"#, k.name).as_bytes(), S).unwrap(); assert_eq!((c.par[i], c.errs.len()), (Kv::Val(v), 0), "{} {v}", k.name); }
        for v in [k.lo - 2.0, k.hi + 0.01, k.hi + 1.0] { let c = m_parse(format!(r#"{{"{}": {v}}}"#, k.name).as_bytes(), S).unwrap(); assert_eq!((c.par[i], c.errs.len(), c.errs[0].0), (Kv::Bad, 1, k.name), "{} {v}", k.name); }
        if k.int { assert_eq!(m_parse(format!(r#"{{"{}": {}}}"#, k.name, k.lo + 0.5).as_bytes(), S).unwrap().par[i], Kv::Bad, "{}", k.name); }
        for bad in ["\"x\"", "true", "[1]"] { assert_eq!(m_parse(format!(r#"{{"{}": {bad}}}"#, k.name).as_bytes(), S).unwrap().par[i], Kv::Bad, "{} {bad}", k.name); }
        // "off" only where it means something
        let off = m_parse(format!(r#"{{"{}": "off"}}"#, k.name).as_bytes(), S).unwrap().par[i];
        assert_eq!(off, match k.off { Some(o) => Kv::Val(o), None => Kv::Bad }, "{}", k.name);
        // the setter / getter
        let mut p = MP; pset(&mut p, i, k.hi); assert_eq!(pget(&p, i), k.hi);
        for j in 0..NP { if j != i { assert_eq!(pget(&p, j), pget(&MP, j), "{} moved {}", k.name, PKEYS[j].name); } }
    }
    // the gate off: -1 / "off"; the cap off: 0 / "off" (log only)
    assert_eq!((m_parse(br#"{"split_rivals_min": -1}"#, S).unwrap().par[10], m_parse(br#"{"split_rivals_min": 0}"#, S).unwrap().par[10], m_parse(br#"{"devx_f": 0}"#, S).unwrap().par[19]), (Kv::Val(-1.0), Kv::Val(0.0), Kv::Val(0.0)));
    assert_eq!((pjson(10, -1.0), pjson(10, 3.0), pjson(19, 0.0), pjson(19, 0.4), pjson(0, 7.0)), (serde_json::json!("off"), serde_json::json!(3), serde_json::json!("off"), serde_json::json!(0.4), serde_json::json!(7)));
    assert_eq!((MP.split.rem_min(), MP.devx.bal_min()), (4e13, 2e13));
}

/// THE PARAMETER KEYS on the probe: the filter state and the start record carry every one; a change = one record and one line;
/// a bad value / a broken cross rule keeps the old one with a refusal record; absent = the start value (the flag's for k);
/// ARM-TIME parameters hold for windows armed after the change (an armed window keeps its own: the Lighthouse amount and the min-out
/// follow split_half / split_f / devx_out / devx_f of the ARM), the per-slot ones decide from the next slot's verdict; no live DEVX
/// window while the cap is off
#[test]
fn dip62m_param_keys_on_the_probe() {
    use ps62m::{pget, pjson, PKEYS};
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let (h, d) = (w(0x61), w(0x41));
    let (sf, df) = (sfile("par", &[h]), dfile("par", &[(d, 3)]));
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), Some(&sf), Some(&df), &["--presend-live-split-k", "9"])).unwrap().unwrap());
    // the start: the compiled defaults, k from the flag; the filter state and the start records carry every key
    let mut p0 = MP; p0.split.k = 9;
    assert_eq!((mst(&mut c).p0, mst(&mut c).core.p), (p0, p0));
    let fs = c.p.fs_map();
    for (i, k) in PKEYS.iter().enumerate() { assert_eq!(fs.get(k.name), Some(&pjson(i, pget(&p0, i))), "{}", k.name); }
    let st = c.ev("presend_live_split_start");
    assert_eq!((st[0]["cfg"]["p"]["k"].as_u64(), st[0]["cfg"]["p"]["f"].as_f64(), st[0]["cfg"]["p"]["rivals_min"].as_i64(), c.ev("presend_live_devx_start")[0]["cfg"]["p"]["minout"].as_f64()), (Some(9), Some(0.4), Some(2), Some(2.0 / 3.0)));
    assert!(!c.p.status().contains("parameters not default: split_f") && c.p.status().contains("parameters not default: split_k 9"), "{}", c.p.status());
    // A CHANGE: one record with every changed key (new and old), one line; the core's parameters; the state; the status
    let base = r#""split": "log", "devx": "log""#;
    let ap = |c: &mut Ctx, keys: &str| { c.p.m62_ctl_apply(m_parse(format!("{{{base}, {keys}}}").as_bytes(), S), "test"); c.pump(); };
    let n0 = c.ev("presend_live_ledger_mode").len();
    ap(&mut c, r#""split_k": 9, "split_f": 0.6, "split_half": 0.3, "split_rivals_min": "off", "devx_out": 0.05, "devx_f": 0.6, "devx_delay_add": 2"#);
    let p = mst(&mut c).core.p;
    assert_eq!((p.split.f, p.split.half, p.split.rivals_min, p.split.k, p.devx.out, p.devx.f, p.devx.delay_add, p.split.sold_lo, p.devx.window), (0.6, 0.3, -1, 9, 0.05, 0.6, 2, 0.10, 150));
    let r = c.ev("presend_live_ledger_mode");
    assert_eq!(r.len(), n0 + 1, "one record");
    let r = r.last().unwrap().clone();
    assert_eq!((r["ok"].as_bool(), r["dip62m"]["split_f"].as_f64(), r["was"]["dip62m"]["split_f"].as_f64(), r["dip62m"]["split_rivals_min"].as_str(), r["was"]["dip62m"]["split_rivals_min"].as_i64(), r["dip62m"]["devx_delay_add"].as_i64(),
        r["dip62m"].get("split_k").is_none(), r["dip62m"].get("split_stop").is_none()), (Some(true), Some(0.6), Some(0.4), Some("off"), Some(2), Some(2), true, true), "only what changed: {r}");
    let l = c.lines.iter().rfind(|l| l.contains("LEDGER MODES dip62m")).unwrap().clone();
    assert!(l.contains("parameters: ") && l.contains("split_f 0.4 -> 0.6") && l.contains("split_rivals_min 2 -> \"off\"") && l.contains("devx_out 0.015 -> 0.05") && l.contains("ARMED FROM NOW ON") && l.contains("next slot's verdict"), "{l}");
    assert_eq!((c.p.fs_map().get("split_f"), c.p.fs_map().get("split_rivals_min"), c.p.fs_map().get("devx_out")), (Some(&serde_json::json!(0.6)), Some(&serde_json::json!("off")), Some(&serde_json::json!(0.05))));
    assert!(c.p.status().contains("split_f 0.6") && c.p.status().contains("split_rivals_min \"off\"") && c.p.status().contains("devx_delay_add 2"), "{}", c.p.status());
    // BAD VALUES and BROKEN CROSS RULES: refused (a record each), the old values stay; the rest of the file still applies
    let keep = r#""split_k": 9, "split_half": 0.3, "split_rivals_min": "off", "devx_out": 0.05, "devx_f": 0.6, "devx_delay_add": 2"#;
    let n0 = c.ev("presend_live_ledger_mode").len();
    ap(&mut c, &format!(r#"{keep}, "split_f": 0.99, "split_sold_lo": 0.8, "split_first": 30, "split_last": 25, "split_ref_hi": 34, "split_age_min": 9"#));
    let p = mst(&mut c).core.p;
    assert_eq!((p.split.f, p.split.sold_lo, p.split.sold_hi, p.split.first, p.split.last, p.split.ref_lo, p.split.ref_hi, p.split.age_min), (0.6, 0.10, 0.70, 2, 20, 35.0, 110.0, 9), "a pair that breaks its rule stays whole; split_age_min applied");
    let r = c.ev("presend_live_ledger_mode")[n0..].to_vec();
    let refused: Vec<&str> = r.iter().filter(|x| x["ok"] == false && x["dip62m"] == true).map(|x| x["key"].as_str().unwrap()).collect();
    assert_eq!(refused, vec!["split_f", "split_sold_lo", "split_first", "split_last", "split_ref_hi"], "{r:?}");
    assert!(r.iter().any(|x| x["ok"] == true && x["dip62m"]["split_age_min"] == 9));
    assert!(c.lines.iter().any(|l| l.contains("\"split_sold_lo\" REFUSED") && l.contains("must be below")) && c.lines.iter().any(|l| l.contains("\"split_first\" REFUSED") && l.contains("at or below")));
    assert_eq!((mst(&mut c).key_refused.get("split_f").copied(), mst(&mut c).key_refused.get("split_last").copied(), mst(&mut c).key_changes.get("split_f").copied(), mst(&mut c).key_changes.get("split_age_min").copied()), (Some(1), Some(1), Some(1), Some(1)));
    // valid pairs move together
    ap(&mut c, &format!(r#"{keep}, "split_f": 0.6, "split_sold_lo": 0.2, "split_sold_hi": 0.9, "split_first": 3, "split_last": 3, "split_ref_lo": 36, "split_ref_hi": 120"#));
    let p = mst(&mut c).core.p;
    assert_eq!((p.split.sold_lo, p.split.sold_hi, p.split.first, p.split.last, p.split.ref_lo, p.split.ref_hi, p.split.age_min), (0.2, 0.9, 3, 3, 36.0, 120.0, 5), "split_age_min absent again: the start value");
    // ABSENT = THE START VALUES (k: the flag's)
    ap(&mut c, r#""split_k": 9"#);
    assert_eq!(mst(&mut c).core.p, p0);
    ap(&mut c, r#""x": 1"#);
    assert_eq!(mst(&mut c).core.p, p0, "split_k absent = the start flag's 9");
    let fin = c.p.m62_finish().unwrap();
    assert_eq!((fin["split"]["params"]["split_f"].as_f64(), fin["split"]["params"]["split_k"].as_u64(), fin["devx"]["params"]["devx_f"].as_f64(), fin["key_changes"]["split_f"].as_u64(), fin["key_refused"]["split_f"].as_u64()), (Some(0.4), Some(9), Some(0.4), Some(2), Some(1)), "{fin}");

    // LIVE: the window keeps the parameters of ITS ARM
    ap(&mut c, "\"x\": 1");
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "devx": "live", "split_f": 0.6, "split_half": 0.3, "split_k": 5, "devx_out": 0.05, "devx_f": 0.6, "devx_k": 4}"#, S), "test"); c.pump();
    assert_eq!(mst(&mut c).mode, [Mode::Live; 2]);
    let (tk, rem) = split_token(&mut c, 1, 1000, h, 3);
    let a = c.ev("presend_live_split_arm");
    assert_eq!((a[0]["p"]["f"].as_f64(), a[0]["p"]["half"].as_f64(), a[0]["p"]["k"].as_u64(), a[0]["ceiling"].as_u64(), a[0]["k"].as_u64()), (Some(0.6), Some(0.3), Some(5), Some((rem as f64 * 0.3).floor() as u64), Some(5)), "{}", a[0]);
    // after the arm: the arm-time keys move (this window does not follow), and the band moves over the curve (it does, next slot)
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "devx": "live", "split_f": 0.2, "split_half": 0.5, "split_k": 11, "split_ref_lo": 39, "devx_out": 0.05, "devx_f": 0.6, "devx_k": 4}"#, S), "test"); c.pump();
    c.clock(1014);
    let id = c.ev("presend_live_split_go")[0]["w"].as_u64().expect("armed live");
    let sw = c.swin(id).unwrap();
    let x = sw.pd7.clone().unwrap();
    let ceiling = (rem as f64 * 0.3).floor() as u64;
    assert_eq!((x.hold.unwrap().1, x.m.as_ref().unwrap().p.split.f, x.m.as_ref().unwrap().p.split.half, sw.pace.iv, x.m.as_ref().unwrap().wh), (ceiling, 0.6, 0.3, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 5, Some("split_band")),
        "the arm's half / f / k; the NEW band (39 SOL > the curve) withholds this slot");
    assert_eq!(c.ev("presend_live_split_go")[0]["p"]["f"], 0.6);
    // the band back: the next slot's verdict sends; the min-out is split_f 0.6's (the arm's), not 0.2's (now)
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "devx": "live", "split_f": 0.2, "split_half": 0.5, "split_k": 11, "devx_out": 0.05, "devx_f": 0.6, "devx_k": 4}"#, S), "test"); c.pump();
    c.clock(1015);
    let sw = c.swin(id).unwrap();
    let x = sw.pd7.clone().unwrap();
    assert_eq!(x.m.as_ref().unwrap().wh, None);
    let k = sw.vsol as f64 * sw.vtok as f64;
    let min_out = ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap().0;
    assert_eq!(min_out, pm::split_try_limit(tk.v as f64, k, rem as f64, sw.spend, sw.fr, 0.6).unwrap().0);
    assert!(min_out > pm::split_try_limit(tk.v as f64, k, rem as f64, sw.spend, sw.fr, 0.2).unwrap().0 && min_out > pm::split_try_limit(tk.v as f64, k, rem as f64, sw.spend, sw.fr, 0.4).unwrap().0, "a deeper cap = more tokens asked");
    let guard = guard_ix_enc(GuardEnc { disc: 15, op: 4, acct: true }, 461_000_123);
    let (mut ixs, mut roles) = att_ixs_fee(USER, &sw, min_out, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard.clone(), Some(([0x77u8; 32], 200_000u64)));
    add_holder(sw.pd7.as_ref(), 1, &mut ixs, &mut roles);
    assert_eq!(ixs[3].data, p7::lh_token_amount_le(ceiling).to_vec(), "the Lighthouse amount = floor(split_half x rem) of the arm");
    c.p.disarm(id, "test"); c.pump();
    // the window's result carries its parameter set
    c.clock(1034);
    let r = c.ev("presend_live_split_result");
    assert_eq!((r[0]["p"]["f"].as_f64(), r[0]["p"]["half"].as_f64(), r[0]["k"].as_u64(), r[0]["slots"][0][3].as_str(), r[0]["slots"][1][1].as_u64()), (Some(0.6), Some(0.3), Some(5), Some("band"), Some(5)), "{}", r[0]);

    // DEVX: armed with devx_out 0.05 / devx_f 0.6 / devx_k 4; then the cap goes OFF: the armed window keeps its cap and arms live;
    // a window armed while the cap is off is NOT armed live ("devx_cap_off")
    let (t2, b2) = devx_token(&mut c, 2, 2000, d, 5 * S);
    let a = c.ev("presend_live_devx_arm");
    assert_eq!((a[0]["p"]["out"].as_f64(), a[0]["p"]["f"].as_f64(), a[0]["ceiling"].as_u64(), a[0]["binding"].as_str(), a[0]["limit"].as_f64().is_some(), a[0]["k"].as_u64()), (Some(0.05), Some(0.6), Some((b2 as f64 * 0.05).floor() as u64), Some("cap"), true, Some(4)), "{}", a[0]);
    c.p.m62_ctl_apply(m_parse(br#"{"split": "live", "devx": "live", "devx_out": 0.015, "devx_f": "off", "devx_k": 4}"#, S), "test"); c.pump();
    assert!(c.lines.iter().any(|l| l.contains("\"devx_f\" is OFF while devx is live: NO live DEVX window arms")), "{:?}", c.lines.last());
    c.clock(2003);
    let g = c.ev("presend_live_devx_go");
    let id = g[0]["w"].as_u64().unwrap_or_else(|| panic!("armed live with its own cap: {}", g[0]));
    let sw = c.swin(id).unwrap();
    let x = sw.pd7.clone().unwrap();
    let dp = pm::DParams { out: 0.05, f: 0.6, k: 4, ..DP };
    assert_eq!((x.hold.unwrap().1, x.m.as_ref().unwrap().p.devx, sw.pace.iv), ((b2 as f64 * 0.05).floor() as u64, dp, arbx::feeds::entries::SLOT_US.load(Ordering::Relaxed) * 1_000 / 4));
    let k = sw.vsol as f64 * sw.vtok as f64;
    let b = pm::devx_bounds(sw.vsol as f64, k, b2 as f64, sw.spend, sw.fr, &dp).unwrap();
    let min_out = ps52_predl7::att_limit(&x, sw.vsol, sw.vtok, sw.spend, sw.fr).unwrap().0;
    assert_eq!((min_out, b.binding), (b.q, "cap"));
    assert!(min_out > pm::devx_bounds(sw.vsol as f64, k, b2 as f64, sw.spend, sw.fr, &DP).unwrap().q, "devx_f 0.6 asks for more tokens than 0.4");
    let (mut ixs, mut roles) = att_ixs_fee(USER, &sw, min_out, c.p.cfg.cu_limit, c.p.cfg.cu_price, guard, Some(([0x77u8; 32], 200_000u64)));
    add_holder(sw.pd7.as_ref(), 1, &mut ixs, &mut roles);
    assert_eq!((ixs[3].data.clone(), ixs[3].accounts[0].key), (p7::lh_token_amount_le((b2 as f64 * 0.05).floor() as u64).to_vec(), tacct(&d, &t2.mint)));
    // a sender's window whose parameters have no cap never builds a try (the second lock)
    let mut nocap = x.clone(); nocap.m.as_mut().unwrap().p.devx.f = 0.0;
    assert_eq!(ps52_predl7::att_limit(&nocap, sw.vsol, sw.vtok, sw.spend, sw.fr), Err("devx_cap_off"));
    c.p.disarm(id, "test"); c.pump();
    let (t3, _) = devx_token(&mut c, 3, 2100, d, 5 * S);
    let a = c.ev("presend_live_devx_arm");
    assert_eq!((a[1]["p"]["f"].as_f64(), a[1]["p"]["out"].as_f64(), a[1]["limit"].is_null(), a[1]["binding"].as_str(), a[1]["mode"].as_str()), (Some(0.0), Some(0.015), true, Some("minout"), Some("live")), "{}", a[1]);
    c.clock(2103);
    let g = c.ev("presend_live_devx_go");
    assert_eq!((g.len(), g[1]["live_skip"].as_str(), g[1].get("w").is_none(), c.p.armed.contains_key(&t3.mint)), (2, Some("devx_cap_off"), true, false), "{}", g[1]);
    assert!(c.lines.iter().any(|l| l.contains("DEVX NOT armed live") && l.contains("devx_cap_off")));
    let _ = (std::fs::remove_file(&sf), std::fs::remove_file(&df));
}

// ---- dip62p: DEVX's quiet gate, "devx_keep_window", "devx_cu_price", the paper rows by real transactions -----------------------

/// THE QUIET GATE's verdict, pure: A (others' trades) / B (rival payers) under or / and / a / b; C asked as well when qt3 > 0
#[test]
fn dip62p_quiet_rule_pure() {
    assert_eq!((DP.qn1, DP.qt1, DP.qn2, DP.qt2, DP.qt3, DP.cu_price), (5, 2, 20, 4, 0, 0), "the defaults");
    let t = |a: u32, b: Option<u32>, l: u8| pm::dq_pass(a, b, 0, &DP, l);
    assert_eq!((t(2, Some(0), 0), t(1, Some(4), 0), t(1, Some(3), 0), t(1, None, 0), t(2, None, 0)), (true, true, false, false, true), "or");
    assert_eq!((t(2, Some(4), 1), t(2, Some(3), 1), t(1, Some(4), 1), t(9, None, 1)), (true, false, false, false), "and (no rival tap = 0 payers)");
    assert_eq!((t(2, Some(0), 2), t(1, Some(9), 2), t(0, Some(4), 3), t(9, Some(3), 3)), (true, false, true, false), "a / b alone");
    let c3 = pm::DParams { qt3: 3, ..DP };
    assert_eq!((pm::dq_pass(5, Some(5), 2, &c3, 0), pm::dq_pass(5, Some(5), 3, &c3, 0), pm::dq_pass(0, Some(0), 9, &c3, 0)), (false, true, false), "C is asked as well, never instead");
    assert_eq!(pm::dq_pass(0, Some(0), 0, &pm::DParams { qt1: 0, ..DP }, 2), true, "a threshold of 0 always passes");
    // the paper at rows of REAL transactions behind the sale: 10 / 30 / 60 / 120 block positions and the next slot
    let tape: Vec<p7::Tp> = vec![(500, 25, w(1), true, 1e9, 1e12, 41e9), (500, 70, w(2), true, 1e9, 1e12, 42e9), (501, 3, w(3), true, 1e9, 1e12, 43e9)];
    let cells = p7::Core::paper_rows(&pm::T_ROWS, 500, 10, 40e9, &tape, &[0.2], None, false, 1, &|_, _| true);
    assert_eq!(cells.iter().map(|c| (c.row, c.vs0, c.place)).collect::<Vec<_>>(), vec![(10, 40e9, 1), (30, 41e9, 2), (60, 42e9, 3), (120, 42e9, 3), (-1, 42e9, 3)], "each row behind the trades up to its block position");
    assert_eq!(p7::Core::paper_with(500, 10, 40e9, &tape, &[0.2], None, false, 1, &|_, _| true).len(), p7::ROWS.len(), "the old rows are untouched");
    // "devx_cu_price" in the sender: only a DEVX try, only on a fee-tier leader, only when set
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    ps62m::DEVX_CU.store(0, Ordering::Relaxed);
    assert_eq!(ps62m::devx_fee(true, true, 1_000, None), (1_000, None, false), "not set: the price it had (dip62o's bytes)");
    ps62m::DEVX_CU.store(50_001, Ordering::Relaxed);
    assert_eq!((ps62m::devx_fee(true, true, 1_000, None), ps62m::devx_fee(true, false, 1_000, None), ps62m::devx_fee(false, true, 1_000, None)), ((50_000, None, true), (1_000, None, false), (1_000, None, false)));
    ps62m::DEVX_CU.store(0, Ordering::Relaxed);
}

/// THE QUIET GATE on the engine: the keys (a first-read "live" held, bad values), LIVE withholds a slot without activity and the
/// window STAYS ARMED and sends again when activity appears; the dev's own trades do not count; or / and / a / b and a threshold
/// change act from the next slot; LOG sends as before and records; the result record's "quiet" block and "fills_t"
#[test]
fn dip62p_quiet_gate_engine() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = w(0x41);
    let df = dfile("quiet", &[(d, 3)]);
    // the keys, pure
    let c0 = m_parse(br#"{"devx_quiet": "live", "devx_quiet_mode": "and", "devx_keep_window": "on", "devx_quiet_n1": 7, "devx_quiet_t1": 3, "devx_quiet_n2": 30, "devx_quiet_t2": 5, "devx_quiet_t3": 2, "devx_cu_price": 60000}"#, S).unwrap();
    assert_eq!((c0.dq, c0.dq_logic, c0.keep, c0.par[21], c0.par[22], c0.par[23], c0.par[24], c0.par[25], c0.par[26], c0.errs.len()), (Kv::Val(Mode::Live), Kv::Val(1), Kv::Val(true), Kv::Val(7.0), Kv::Val(3.0), Kv::Val(30.0), Kv::Val(5.0), Kv::Val(2.0), Kv::Val(60000.0), 0));
    let bad = m_parse(br#"{"devx_quiet": "on", "devx_quiet_mode": "xor", "devx_keep_window": true, "devx_quiet_n1": 0, "devx_quiet_t2": 17, "devx_cu_price": 1000001}"#, S).unwrap();
    assert_eq!((bad.dq, bad.dq_logic, bad.keep, bad.par[21], bad.par[24], bad.par[26], bad.errs.len()), (Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, Kv::Bad, 6));
    // a "live" at the run's first read is HELD
    let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), None, Some(&df), &[])).unwrap().unwrap());
    assert_eq!((mst(&mut c).dq, mst(&mut c).core.dq_mode, mst(&mut c).keep), (Mode::Log, 1, false), "LOG at the start");
    c.p.m62_ctl_apply(m_parse(br#"{"devx_quiet": "live"}"#, S), "test"); c.pump();
    assert_eq!((mst(&mut c).dq, mst(&mut c).dq_held), (Mode::Log, true));
    assert!(c.ev("presend_live_ledger_mode").iter().any(|r| r["key"] == "devx_quiet" && r["err"] == "held" && r["dip62p"] == true));
    let live = |c: &mut Ctx, extra: &str| { c.p.m62_ctl_apply(m_parse(format!(r#"{{"devx": "live", "devx_quiet": "live"{extra}}}"#).as_bytes(), S), "test"); c.pump(); };
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "log", "devx_quiet": "log"}"#, S), "test");
    live(&mut c, "");
    assert_eq!((mst(&mut c).mode[1], mst(&mut c).dq, mst(&mut c).core.dq_mode, c.p.fs_map().get("devx_quiet"), c.p.fs_map().get("devx_quiet_mode"), c.p.fs_map().get("devx_keep_window")),
        (Mode::Live, Mode::Live, 2, Some(&serde_json::json!("live")), Some(&serde_json::json!("or")), Some(&serde_json::json!("off"))));
    // the dev buys in the create slot 2100 (delay 3: the first send slot is 2103); nobody else trades: slot 2103 is WITHHELD
    let (mut tk, tok) = devx_token(&mut c, 2, 2100, d, 5 * S);
    c.clock(2103);
    let id = c.ev("presend_live_devx_go")[0]["w"].as_u64().expect("armed live");
    let wh = |c: &Ctx| c.swin(id).expect("the window stays armed").pd7.unwrap().m.unwrap().wh;
    assert_eq!(wh(&c), Some("devx_quiet"));
    // two trades of others in slot 2103: slot 2104 is sent
    for (i, u) in [0xF4u8, 0xF5].iter().enumerate() { let e = tk.buy(w(*u), S / 4); c.tx(2103, 5 + i as u64, vec![e], vec![]); }
    c.clock(2104);
    assert_eq!(wh(&c), None, "A = 2 in the last 5 slots");
    // the dev's own trade is not activity; five slots later the two trades are out of the window: withheld again
    let e = tk.buy(d, S / 10); let tok = tok + e.tok; c.tx(2104, 9, vec![e], vec![]);
    c.clock(2108);
    assert_eq!(wh(&c), None, "2103 is still inside slots 2103 ..= 2107");
    c.clock(2109);
    assert_eq!(wh(&c), Some("devx_quiet"));
    // B: four rival payers fail buys on the mint in slot 2109: slot 2110 is sent (or); "and" needs A too; "b" alone passes; a higher
    // threshold fails; each from the next slot
    for p in 0..4u8 { fail(&mut c, 2109, 0xD0 + p, tk.mint); }
    c.p.rg49_drain();
    c.clock(2110);
    assert_eq!(wh(&c), None, "B = 4 in the last 20 slots");
    live(&mut c, r#", "devx_quiet_mode": "and""#); c.clock(2111);
    assert_eq!(wh(&c), Some("devx_quiet"));
    live(&mut c, r#", "devx_quiet_mode": "b""#); c.clock(2112);
    assert_eq!(wh(&c), None);
    live(&mut c, r#", "devx_quiet_mode": "b", "devx_quiet_t2": 5"#); c.clock(2113);
    assert_eq!(wh(&c), Some("devx_quiet"));
    // the gate in LOG: the slot is sent as before
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "live", "devx_quiet": "log", "devx_quiet_mode": "a"}"#, S), "test"); c.pump();
    c.clock(2114);
    assert_eq!(wh(&c), None, "log: recorded, never withheld");
    // the dev's full exit in slot 2114, a buyer behind it: the result record
    let e = tk.sell_tok(d, tok); c.tx(2114, 5, vec![e], vec![]);
    let e = tk.buy(w(0xF6), S / 2); c.tx(2114, 40, vec![e], vec![]);
    c.clock(2122);
    let r = c.ev("presend_live_devx_result");
    let q = &r[0]["quiet"];
    // armed slots 2103 ..= 2114: live-withheld 2103, 2109, 2111, 2113 (4); 2105 ..= 2108, 2110, 2112 passed; 2114 failed in log (A = 0)
    assert_eq!((q["mode"].as_str(), q["logic"].as_str(), q["slots"].as_u64(), q["withheld"].as_u64(), q["fail"].as_u64(), q["pass"].as_u64(), q["tries_saved"].as_u64(), q["first_pass"].as_u64()),
        (Some("log"), Some("a"), Some(12), Some(4), Some(5), Some(7), Some(40), Some(2104)), "{q}");
    assert_eq!((q["exit"].clone(), q["prev"].clone()), (serde_json::json!([false, 0, 4, 2]), serde_json::json!([false, 0, 4, 2])), "[pass, A, B, C] in the exit slot and the one before");
    assert_eq!((r[0]["tries"].as_u64(), r[0]["withheld"]["devx_quiet"].as_u64(), r[0]["slots"][0].clone()), (Some(8 * 8), Some(4), serde_json::json!([2103, 0, 0, "devx_quiet", r[0]["slots"][0][4]])), "a withheld slot costs no tries");
    assert!(r[0]["fills_t"]["t10"]["fill"].is_boolean() && r[0]["fills_t"]["t60"].is_object() && r[0]["fills_t"]["next"].is_object() && r[0]["fills"]["10|0.2"].is_object(), "the rows by real transactions beside the old ones");
    let st = c.p.status();
    assert!(st.contains("DX QUIET LOG (a: A >= 2 in 5 slots, B >= 4 in 20 slots): windows 1, slots passed 7 / failed 5 (withheld 4), tries saved 40"), "{st}");
    assert_eq!(c.p.m62_finish().unwrap()["devx_quiet"]["slots_withheld"].as_u64(), Some(4));
    // "devx_quiet": "off": no verdict, no block in the record
    c.p.m62_ctl_apply(m_parse(br#"{"devx": "log", "devx_quiet": "off"}"#, S), "test"); c.pump();
    let (mut t3, tok3) = devx_token(&mut c, 3, 3100, d, 5 * S);
    c.clock(3104);
    let e = t3.sell_tok(d, tok3); c.tx(3104, 5, vec![e], vec![]);
    c.clock(3112);
    let r = c.ev("presend_live_devx_result");
    assert!(r[1].get("quiet").is_none() && r[1]["tries"].as_u64() == Some(16), "{}", r[1]);
    // "devx_cu_price": the sender's cell follows the key; absent again: none
    c.p.m62_ctl_apply(m_parse(br#"{"devx_cu_price": 60000}"#, S), "test"); c.pump();
    assert!(ps62m::DEVX_CU.load(Ordering::Relaxed) == 60_001 && c.lines.iter().any(|l| l.contains("*** devx_cu_price 0 -> 60000")));
    c.p.m62_ctl_apply(m_parse(b"{}", S), "test");
    assert_eq!(ps62m::DEVX_CU.load(Ordering::Relaxed), 0);
    let _ = std::fs::remove_file(&df);
}

/// "devx_keep_window": off (the default) = a live DEVX window that another arm took over is gone; on = it is armed again once the
/// token is free (no window, no position, no try of ours in flight) while its rule's window is open
#[test]
fn dip62p_keep_window() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = w(0x41);
    let df = dfile("keep", &[(d, 3)]);
    for keep in [false, true] {
        let mut c = Ctx::with(cfg(&mflags(&guarded_rg(), None, Some(&df), &[])).unwrap().unwrap());
        let k = if keep { r#", "devx_keep_window": "on""# } else { "" };
        c.p.m62_ctl_apply(m_parse(br#"{"devx": "log"}"#, S), "test");
        c.p.m62_ctl_apply(m_parse(format!(r#"{{"devx": "live", "devx_quiet": "off"{k}}}"#).as_bytes(), S), "test"); c.pump();
        let (tk, _) = devx_token(&mut c, 2, 2100, d, 5 * S);
        c.clock(2103);
        let id = c.ev("presend_live_devx_go")[0]["w"].as_u64().expect("armed live");
        // another arm takes the token: the DEVX window ends "superseded"
        c.p.disarm(id, "superseded"); c.pump();
        assert!(c.swin(id).is_none() && mst(&mut c).q_sup == 1);
        for s in 2104..2116 { c.clock(s); }
        let g: Vec<serde_json::Value> = c.ev("presend_live_devx_go").into_iter().filter(|g| g["w"].is_u64()).collect();
        if keep {
            assert_eq!((g.len(), mst(&mut c).q_rearm, c.p.armed.contains_key(&tk.mint)), (2, 1, true), "armed again when the token was free: {:?}", c.ev("presend_live_devx_go"));
            assert!(g[1]["w"].as_u64() != Some(id) && g[1]["slot"].as_u64() > Some(2103));
        } else {
            assert_eq!((g.len(), mst(&mut c).q_rearm, c.p.armed.contains_key(&tk.mint)), (1, 0, false), "off: as dip62o");
        }
    }
    let _ = std::fs::remove_file(&df);
}

// dip62q ("devx_score" / "devx_keep_on_t2", the DX1 scorer): its own file, a child of this one (it uses these helpers)
#[path = "dip62q_dx1_tests.rs"]
mod dip62q_dx1;
