// =====================================================================================================================
// dip100 SELLER (sl1): THE TWO MODELS TOGETHER, and the paper of the arm (pure; the engine's thread and the tape tool run this very code).
//   Every coin-slot gets the best holder of agent YOUNG's model (src/seller.rs) and the best one of agent N89's (src/seller_n89.rs), both from the
//   end of slot s-2. THE LIVE RULE: both models arm the same coin for the same landing slot (`agree`). The holder our guard would watch, his bag and
//   the limit are YOUNG's; `same`: N89 means the same holder.
//   THE PAPER (src/seller_paper.rs), 26 slots after the landing slot, for every coin-slot YOUNG arms, by two rules:
//     study   only a sale inside slot s counts (what the study counted)
//     chain   what the check on chain passes: his bag is <= B, WHENEVER he sold; a sale in slot s-1 passes as well (`early`)
//   HIS REAL BALANCE  the inputs use the study's bag (bought minus sold on the curve; one tx with buys of several wallets books all of it on the
//     last one). The check on chain reads his token account: B is `b_share` of the balance the engine really saw there (`real_note`), a little over
//     half, because holders who sell exactly half of an odd balance leave one unit too much. Not known = no try (`no_balance`).
//   PAPER MONEY counts the CHAIN rule and the agreed coin-slots only: one position a coin, at most `max_open` coins at once, `tries` failed tries paid
//   for every coin-slot that would have been tried, filled or not.
// =====================================================================================================================
use crate::seller::{Core, Named, Row};
use crate::seller_n89::N89;
use crate::seller_paper::{Ask, Paper, START_MAX};
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys {
    /// armed over this many SOL a coin-slot (YOUNG / N89)
    pub thr_y: f64, pub thr_n: f64,
    /// SOL a try, the price must be this far under the price at the end of s-2, B = this part of his bag
    pub size: f64, pub drop: f64, pub b_share: f64,
    /// our place behind the tx that opened the check, tries a slot, SOL one failed try costs, SOL a round trip costs, coins held at once
    pub place: u32, pub tries: u32, pub try_fee: f64, pub cost: f64, pub max_open: usize,
    /// true: a coin-slot counts when both models arm it; false: YOUNG alone
    pub both: bool,
}
impl Default for Keys { fn default() -> Keys { Keys { thr_y: 1.89e-4, thr_n: crate::seller_n89::THR, size: 0.25, drop: 0.08, b_share: 0.501, place: 40, tries: 8, try_fee: 10_500e-9, cost: 0.0021, max_open: 2, both: true } } }

/// one coin and landing slot: the best holder of each model
#[derive(Clone, Debug)]
pub struct Arm {
    pub mint: Pk, pub slot: u32, pub y: Option<Named>, pub n: Option<Named>, pub ya: bool, pub na: bool,
    /// the token account of YOUNG's holder and what is really in it (None: not known, or no balances are followed)
    pub real: Option<(Pk, u64)>,
    /// the landing slot had already begun on our clock when it was decided
    pub late: bool,
}
impl Arm {
    pub fn agree(&self) -> bool { self.ya && self.na }
    pub fn same(&self) -> bool { self.y.as_ref().zip(self.n.as_ref()).is_some_and(|(a, b)| a.holder == b.holder) }
    pub fn y_ev(&self) -> f64 { self.y.as_ref().map_or(0.0, |x| x.pv.p * x.pv.v) }
    pub fn n_ev(&self) -> f64 { self.n.as_ref().map_or(0.0, |x| x.pv.p * x.pv.v) }
}
/// what became of a coin-slot YOUNG armed
#[derive(Clone, Debug)]
pub struct Would {
    pub arm: Arm, pub b_max: f64, pub size: f64, pub study: Paper, pub chain: Paper,
    /// why it is not in the paper money (None: it is): "one_model", "late", "broken", "no_balance", "held", "max_open"
    pub out: Option<&'static str>,
    /// SOL: the tries paid, what the fill at our place made (plain, cautious); 0 when `out`
    pub fee: f64, pub plain: f64, pub cautious: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Money { pub slots: u64, pub fills: u64, pub early: u64, pub fees: f64, pub plain: f64, pub cautious: f64, pub wins: u64, /// the study's rule on the same coin-slots
    pub study_fills: u64, pub study_plain: f64, pub study_cautious: f64, pub lost: u64 }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cnt { pub coin_slots: u64, pub y: u64, pub n: u64, pub agree: u64, pub same: u64, pub broken: u64, pub late: u64, pub no_balance: u64, pub no_balance_both: u64, /// his real balance and the study's bag differ by more than 0.1%
    pub bal_diff: u64 }

/// THE HOLDERS' REAL BALANCES, as the engine saw them after each pump tx: (coin, wallet) -> his token account and what is in it
#[derive(Default)]
pub struct Real { m: FxHashMap<Pk, FxHashMap<Pk, Option<(Pk, u64)>>>, pend: Vec<(u32, Pk, Pk, Option<(Pk, u64)>)> }
impl Real {
    /// his token account after a tx of slot `slot` (None: not known); taken up when that slot is closed
    pub fn note(&mut self, slot: u32, mint: &Pk, w: &Pk, b: Option<(Pk, u64)>) { self.pend.push((slot, *mint, *w, b)); }
    /// only the coins `keep` names
    pub fn retain(&mut self, keep: impl Fn(&Pk) -> bool) { self.m.retain(|m, _| keep(m)); }
    pub fn upto(&mut self, t: u32) { let m = &mut self.m; self.pend.retain(|x| if x.0 <= t { m.entry(x.1).or_default().insert(x.2, x.3); false } else { true }); }
    pub fn get(&self, mint: &Pk, w: &Pk) -> Option<(Pk, u64)> { *self.m.get(mint)?.get(w)? }
    pub fn len(&self) -> usize { self.m.values().map(|x| x.len()).sum() }
    pub fn is_empty(&self) -> bool { self.m.is_empty() }
}

pub struct Both {
    pub y: Core, pub n: Option<N89>, pub k: Keys, pub cnt: Cnt, pub money: Money,
    /// None: the tape tool (no balances there: the study's bag stands in)
    pub real: Option<Real>,
    oy: Vec<Named>, on: Vec<Named>, wait: VecDeque<(u32, Arm, Keys)>, held: FxHashMap<Pk, u32>, held_s: FxHashMap<Pk, u32>,
}
impl Both {
    pub fn new(y: Core, n: Option<N89>, k: Keys) -> Both { Both { y, n, k, cnt: Cnt::default(), money: Money::default(), real: None, oy: Vec::new(), on: Vec::new(), wait: VecDeque::new(), held: FxHashMap::default(), held_s: FxHashMap::default() } }
    pub fn create(&mut self, mint: &Pk, slot: u32, user: &Pk, mayhem: bool) {
        self.y.create(mint, slot, user, mayhem);
        if let Some(n) = self.n.as_mut() { crate::seller::Scorer::create(n, mint, slot, user, mayhem); }
    }
    pub fn trade(&mut self, r: &Row) { self.y.trade(r); if let Some(n) = self.n.as_mut() { crate::seller::Scorer::trade(n, r); } }
    pub fn try_(&mut self, slot: u32, mint: u64, payer: u64) { if let Some(n) = self.n.as_mut() { n.try_(slot, mint, payer); } }
    /// his token account after a tx of slot `slot` (None: not known); taken up when that slot is closed
    pub fn real_note(&mut self, slot: u32, mint: &Pk, w: &Pk, b: Option<(Pk, u64)>) { if let Some(r) = self.real.as_mut() { r.note(slot, mint, w, b); } }
    /// a hole in the stream: the coins and everything open are forgotten, the wallets' records stay
    pub fn forget(&mut self) { self.y.forget(); if let Some(n) = self.n.as_mut() { n.forget(); } self.money.lost += self.wait.len() as u64; self.wait.clear(); if let Some(r) = self.real.as_mut() { *r = Real::default(); } }
    pub fn waiting(&self) -> usize { self.wait.len() }
    pub fn clock(&self) -> u32 { self.y.clock }

    /// the end of slot t: every scored coin's landing slot t + 2 into `out`, what became of older ones into `done`. `now`: the slot our clock is in
    pub fn close(&mut self, t: u32, now: u32, out: &mut Vec<Arm>, done: &mut Vec<Would>) {
        out.clear(); done.clear();
        if self.y.clock > 0 && t > self.y.clock + crate::seller::GAP_MAX { self.money.lost += self.wait.len() as u64; self.wait.clear(); }
        self.oy.clear(); self.on.clear();
        self.y.close(t, &mut self.oy);
        if let Some(n) = self.n.as_mut() { n.close(t, &mut self.on); }
        // YOUNG's rows come coin by coin; the best holder of each, the first of equals
        let mut i = 0;
        while i < self.oy.len() {
            let (mut j, mut b) = (i, i);
            while j < self.oy.len() && self.oy[j].mint == self.oy[i].mint { if self.oy[j].ev() > self.oy[b].ev() { b = j; } j += 1; }
            let y = self.oy[b].clone();
            out.push(Arm { mint: y.mint, slot: y.slot, ya: y.ev() as f64 > self.k.thr_y, y: Some(y), n: None, na: false, real: None, late: now >= t + 2 });
            i = j;
        }
        let ny = out.len();
        for x in &self.on {
            let e = x.pv.p * x.pv.v;
            let q = match out[..ny].iter().position(|a| a.mint == x.mint).or_else(|| out[ny..].iter().position(|a| a.mint == x.mint).map(|p| p + ny)) { Some(p) => &mut out[p], None => { out.push(Arm { mint: x.mint, slot: x.slot, y: None, ya: false, n: None, na: false, real: None, late: now >= t + 2 }); out.last_mut().unwrap() } };
            if q.n.as_ref().is_none_or(|o| e > o.pv.p * o.pv.v) { q.na = e > self.k.thr_n; q.n = Some(x.clone()); }
        }
        if let Some(r) = self.real.as_mut() {
            r.upto(t);
            for a in out.iter_mut().filter(|a| a.ya) { a.real = r.get(&a.mint, &a.y.as_ref().unwrap().holder_pk); }
            if t % 1024 == 0 { let y = &self.y; r.m.retain(|m, _| y.knows(m)); }
        }
        for a in out.iter() {
            self.cnt.coin_slots += 1; self.cnt.y += a.ya as u64; self.cnt.n += a.na as u64;
            if a.agree() { self.cnt.agree += 1; self.cnt.same += a.same() as u64; if self.real.is_some() && a.real.is_none_or(|r| r.1 == 0) { self.cnt.no_balance_both += 1; } }
            if a.ya {
                let y = a.y.as_ref().unwrap();
                self.cnt.broken += y.broken as u64; self.cnt.late += a.late as u64;
                if self.real.is_some() { match a.real { None => self.cnt.no_balance += 1, Some((_, q)) => self.cnt.bal_diff += ((q as f64 - y.bag).abs() > y.bag * 1e-3) as u64 } } self.wait.push_back((a.slot + 26, a.clone(), self.k));
            }
        }
        while self.wait.front().is_some_and(|w| w.0 <= t) { let (_, a, k) = self.wait.pop_front().unwrap(); if let Some(w) = self.would(a, &k) { done.push(w); } else { self.money.lost += 1; } }
        if t % 1024 == 0 { self.held.retain(|_, x| *x + 64 > t); self.held_s.retain(|_, x| *x + 64 > t); }
    }
    fn would(&mut self, a: Arm, k: &Keys) -> Option<Would> {
        let y = a.y.as_ref()?;
        let g = self.y.wallet(y.holder)?;
        let bag = a.real.map_or(y.bag, |r| r.1 as f64);
        let q = Ask { s: a.slot, g, bag, b_max: (bag * k.b_share).floor(), v_ref: y.v, drop: k.drop, size: k.size * 1e9, place: k.place, cost: k.cost, fresh_only: false, ends: true };
        let chain = self.y.paper(&a.mint, &q)?;
        let study = self.y.paper(&a.mint, &Ask { fresh_only: true, ends: false, bag: y.bag, b_max: y.bag * 0.5, ..q })?;
        let s = a.slot;
        let busy = |h: &FxHashMap<Pk, u32>| -> Option<&'static str> { if h.get(&a.mint).is_some_and(|x| *x >= s) { Some("held") } else if h.iter().filter(|x| *x.1 >= s).count() >= k.max_open { Some("max_open") } else { None } };
        let on = a.ya && (a.na || !k.both);
        let out = if !on { Some("one_model") } else if a.late { Some("late") } else if y.broken { Some("broken") } else if y.v >= START_MAX { Some("near_end") } else if self.real.is_some() && a.real.is_none_or(|r| r.1 == 0) { Some("no_balance") } else { busy(&self.held) };
        if on && busy(&self.held_s).is_none() {
            if let Some(f) = study.at { self.money.study_fills += 1; self.money.study_plain += f.pnl; self.money.study_cautious += f.cautious; self.held_s.insert(a.mint, f.exit); }
        }
        let (mut fee, mut plain, mut cautious) = (0.0, 0.0, 0.0);
        if out.is_none() {
            fee = k.tries as f64 * k.try_fee;
            self.money.slots += 1; self.money.fees += fee;
            if let Some(f) = chain.at {
                (plain, cautious) = (f.pnl, f.cautious);
                self.money.fills += 1; self.money.early += chain.early as u64; self.money.plain += plain; self.money.cautious += cautious; self.money.wins += (f.pnl > 0.0) as u64;
                self.held.insert(a.mint, f.exit);
            }
        }
        Some(Would { b_max: q.b_max, size: k.size, study, chain, out, fee, plain, cautious, arm: a })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seller::{id8, Wallets, KC};
    use crate::seller_n89::{Wal, Wals};
    const H: Pk = [0x11; 32];
    fn w(k: u8) -> Pk { [k; 32] }
    /// both models without trees: every score is 0 and every scored holder is armed (thresholds under 0)
    fn both(k: Keys) -> Both {
        let mut ws = Wals::default();
        let g = ws.id(id8(&H));
        ws.w[g as usize] = Wal { sv: 0.1, sf: 8.0, sv2: 0.05, sf2: 4.0, n: 9, ..Default::default() };
        let mut y = Core::new(None, Wallets::new(1 << 10), &[], true);
        y.keep_x = Some(Vec::new()); // (else a core without a model scores nobody)
        Both::new(y, Some(N89::new(None, ws, &[])), Keys { thr_y: -1.0, thr_n: -1.0, ..k })
    }
    struct Coin { m: Pk, v: f64 }
    impl Coin {
        fn row(&mut self, slot: u32, idx: u32, user: Pk, dv: f64) -> Row {
            let pre = self.v;
            self.v += dv;
            Row { slot, idx, mint: self.m, user, fee: 5_000, vsol: self.v as u64, vtok: (KC / self.v) as u64, pre, std: true }
        }
        /// he sells this part of `bag`
        fn sale(&mut self, slot: u32, idx: u32, user: Pk, tok: f64) -> Row { let d = KC / (KC / self.v + tok) - self.v; self.row(slot, idx, user, d.round()) }
    }
    /// a coin born in slot 100, H holds 8 SOL of it from slot 103 on; he sells `part` of his bag in slot `at`
    fn play(b: &mut Both, m: u8, part: f64, at: u32, real: Option<f64>) -> (Vec<Arm>, Vec<Would>) { play_v(b, m, part, at, real, 8e9) }
    /// `his`: the SOL he bought for (how high the coin stands)
    fn play_v(b: &mut Both, m: u8, part: f64, at: u32, real: Option<f64>, his: f64) -> (Vec<Arm>, Vec<Would>) {
        let mut c = Coin { m: w(m), v: 30e9 };
        let (mut arms, mut would, mut out, mut done) = (vec![], vec![], vec![], vec![]);
        let mut bag = 0.0;
        for s in 100..=160u32 {
            let mut r = Vec::new();
            if s == 100 { b.create(&c.m, s, &w(0xC0), false); r.push(c.row(s, 1, w(0xC0), 1e9)); }
            if s == 101 { r.push(c.row(s, 1, w(0xC1), 4e9)); r.push(c.row(s, 9, w(0xC2), 3e9)); }
            if s == 103 { let t = KC / c.v; r.push(c.row(s, 4, H, his)); bag = t - KC / c.v; if let Some(x) = real { b.real_note(s, &c.m, &H, Some((w(0xAA), (bag * x) as u64))); } }
            if s == at { r.push(c.sale(s, 5, H, bag * part)); r.push(c.row(s, 90, w(0xC3), 5e9)); }
            if s > 103 && s < at && s % 3 == 0 { r.push(c.row(s, 7, w(0xD0 + (s % 5) as u8), 2e8)); }
            for x in &r { b.trade(x); }
            b.close(s, 0, &mut out, &mut done);
            arms.extend(out.iter().filter(|a| a.y.as_ref().is_some_and(|y| y.holder == id8(&H))).cloned()); would.extend(done.iter().filter(|x| x.arm.y.as_ref().is_some_and(|y| y.holder == id8(&H))).cloned());
        }
        (arms, would)
    }
    #[test]
    fn sl1_agreement_and_paper_by_both_rules() {
        let mut b = both(Keys::default());
        let (a, x) = play(&mut b, 0x71, 1.0, 112, None);
        let at = |x: &[Would], s: u32| x.iter().find(|w| w.arm.slot == s).cloned().unwrap();
        // named from the end of the slot of his buy on; N89 watches 2 slots after it at the earliest, and both mean H
        assert!(a.iter().any(|q| q.slot == 105 && q.agree() && q.same()), "{:?}", a.iter().map(|q| (q.slot, q.ya, q.na)).collect::<Vec<_>>());
        // his sale in slot 112: the tries of slot 112 fill by both rules, behind the sale, at the price left by it (the limit is met at place 40)
        let q = at(&x, 112);
        assert!(!q.chain.early && q.study.f > 0.0 && (q.study.f, q.study.at) == (q.chain.f, q.chain.at) && q.chain.trig.unwrap().0 == 5, "{q:?}");
        let f = q.chain.at.unwrap();
        assert!(f.pnl > 0.0 && f.exit == 115, "a 5 SOL buy behind us: {f:?}");
        // the tries of slot 113 (sent before the sale of slot 112 was known here) pass the check on chain as well: only the chain rule sees it. The
        // 5 SOL bought at place 90 brought the price back over the limit though: nothing fills
        let q = at(&x, 113);
        assert!(q.study.trig.is_none() && q.study.f == 0.0 && q.chain.sold1 > 0.99, "{q:?}");
        // the paper money: one position; every other agreed slot paid its tries
        let m = &b.money;
        assert_eq!((m.fills, m.early, m.study_fills), (1, 0, 1));
        assert!(m.slots > 1 && (m.fees - m.slots as f64 * 8.0 * 10_500e-9).abs() < 1e-12 && (m.plain - f.pnl).abs() < 1e-12);
        assert_eq!(b.waiting(), b.waiting().min(26));
    }
    /// a coin at 80 SOL or more when it is picked: no try, so no fee and no fill in the paper money (the study's own line goes on)
    #[test]
    fn sl1_near_the_end_nothing_is_tried() {
        for (his, near) in [(40e9, false), (43e9, true)] {
            let mut b = both(Keys::default());
            let (a, x) = play_v(&mut b, 0x74, 1.0, 112, None, his);
            let v = a.iter().find(|q| q.slot == 112).unwrap().y.as_ref().unwrap().v; assert_eq!(v >= START_MAX, near, "{v}");
            let q = x.iter().find(|w| w.arm.slot == 112).unwrap();
            assert_eq!((q.out, q.fee == 0.0, q.chain.at.is_none(), b.money.fills, b.money.study_fills), if near { (Some("near_end"), true, true, 0, 1) } else { (None, false, false, 1, 1) }, "{q:?}");
        }
    }
    #[test]
    fn sl1_an_early_sale_passes_the_check_on_chain_only() {
        // he sells in slot 112 and nobody buys it back: the tries of slot 113 fill at once (`early`), which the study did not count
        let mut b = both(Keys::default());
        let mut c = Coin { m: w(0x72), v: 30e9 };
        let (mut out, mut done, mut all) = (vec![], vec![], vec![]);
        let mut bag = 0.0;
        for s in 100..=160u32 {
            let mut r = Vec::new();
            if s == 100 { b.create(&c.m, s, &w(0xC0), false); r.push(c.row(s, 1, w(0xC0), 5e9)); }
            if s == 103 { let t = KC / c.v; r.push(c.row(s, 4, H, 8e9)); bag = t - KC / c.v; }
            if s == 112 { r.push(c.sale(s, 5, H, bag * 0.9)); }
            if s == 114 { r.push(c.row(s, 5, w(0xC5), 3e9)); }
            for x in &r { b.trade(x); }
            b.close(s, 0, &mut out, &mut done);
            all.extend(done.iter().filter(|x| x.arm.y.as_ref().is_some_and(|y| y.holder == id8(&H))).cloned());
        }
        let q = all.iter().find(|w| w.arm.slot == 113).unwrap();
        assert!(q.chain.early && q.chain.f > 0.99 && q.chain.at.is_some() && q.study.f == 0.0, "{q:?}");
        // slot 112 filled first (the sale itself), so slot 113 is `held` in the paper money
        assert_eq!((q.out, b.money.fills, b.money.early), (Some("held"), 1, 0));
    }
    #[test]
    fn sl1_the_real_balance_decides_b() {
        // half of an odd bag sold: B = 0.5 refuses it when one unit too much stays, B = 0.501 takes it
        for (share, ok) in [(0.5, false), (0.501, true)] {
            let mut b = both(Keys { b_share: share, ..Default::default() });
            let (_, x) = play(&mut b, 0x73, 0.4999, 112, None);
            assert_eq!(x.iter().find(|w| w.arm.slot == 112).unwrap().chain.trig.is_some(), ok, "B = {share}");
        }
        // balances followed: his account holds half of what the study books on him (one tx bought for two wallets): B follows the account
        let mut b = both(Keys::default());
        b.real = Some(Real::default());
        let (a, x) = play(&mut b, 0x74, 1.0, 112, Some(0.5));
        let q = a.iter().find(|q| q.slot == 112).unwrap();
        let (acct, n) = q.real.unwrap();
        assert!(acct == w(0xAA) && (n as f64 / q.y.as_ref().unwrap().bag - 0.5).abs() < 1e-6);
        assert!((x.iter().find(|w| w.arm.slot == 112).unwrap().b_max - (n as f64 * 0.501).floor()).abs() < 1.0);
        assert!(b.cnt.bal_diff > 0);
        // not known: armed and logged, never counted
        let mut b = both(Keys::default());
        b.real = Some(Real::default());
        let (_, x) = play(&mut b, 0x75, 1.0, 112, None);
        assert!(x.iter().any(|w| w.arm.agree()) && x.iter().filter(|w| w.arm.agree()).all(|w| w.out == Some("no_balance")), "{:?}", x.iter().map(|w| (w.arm.slot, w.out)).collect::<Vec<_>>());
        assert!((b.money.slots, b.money.fills, b.money.fees) == (0, 0, 0.0) && b.cnt.no_balance > 0, "{:?}", b.money);
    }
    #[test]
    fn sl1_late_one_model_and_max_open() {
        let mut b = both(Keys::default());
        b.k.thr_n = 1.0;
        let (a, x) = play(&mut b, 0x76, 1.0, 112, None);
        assert!(a.iter().all(|q| q.ya && !q.na && !q.agree()) && x.iter().all(|w| w.out == Some("one_model")) && b.money.slots == 0);
        let mut b = both(Keys { both: false, thr_n: 1.0, ..Default::default() });
        b.k.thr_n = 1.0;
        play(&mut b, 0x77, 1.0, 112, None);
        assert_eq!(b.money.fills, 1, "sl1_rule young: YOUNG alone counts");
        // our clock is already in the landing slot: late, not counted
        let mut b = both(Keys { both: false, ..Default::default() });
        let mut c = Coin { m: w(0x78), v: 30e9 };
        let (mut out, mut done, mut n) = (vec![], vec![], 0);
        for s in 100..=140u32 {
            if s == 100 { b.create(&c.m, s, &w(0xC0), false); let r = c.row(s, 1, H, 5e9); b.trade(&r); let r = c.row(s, 2, w(0xC1), 5e9); b.trade(&r); }
            b.close(s, s + 2, &mut out, &mut done);
            n += done.iter().filter(|w| w.out == Some("late")).count();
        }
        assert!(n > 0 && b.cnt.late > 0 && b.money.slots == 0);
        // three coins fall in the same slot with 2 allowed: the third is left out
        let mut b = both(Keys { both: false, ..Default::default() });
        let mut cs: Vec<Coin> = (0..3).map(|i| Coin { m: w(0x80 + i), v: 30e9 }).collect();
        let mut bag = 0.0;
        let mut open = 0;
        for s in 100..=160u32 {
            for c in cs.iter_mut() {
                let mut r = Vec::new();
                if s == 100 { b.create(&c.m, s, &w(0xC0), false); r.push(c.row(s, 1, w(0xC0), 5e9)); }
                if s == 103 { let t = KC / c.v; r.push(c.row(s, 4, H, 8e9)); bag = t - KC / c.v; }
                if s == 112 { r.push(c.sale(s, 5, H, bag)); }
                for x in &r { b.trade(x); }
            }
            b.close(s, 0, &mut out, &mut done);
            open += done.iter().filter(|w| w.arm.slot == 112 && w.out == Some("max_open")).count();
        }
        assert_eq!((b.money.fills, open), (2, 1));
    }
}
