// =====================================================================================================================
// dip89 BUNDLEBAIT (owner pre-approved 22 Dec 2026): THE PURE PARTS (no clock, no I/O). The engine wrapper is
// src/bin/snipe_engine/ps89_bb.rs (hot keys, records, the re-arm arm's checks); the offline parity replay is
// src/bin/bundlebait_replay.rs. Both run THIS code. Study: ~/sniper-studies/sniper-baitfilter-1222 (its rule "J" = rule A here, its
// "M4E" = rule B); the per-window verdicts: ~/sniper-data/baitfilter-1222/ra_windows_rules.csv.
//
// THE ATTACK ("bait-dump"): a token is created and in the same slot 3-4 fresh wallets buy back-to-back right after the create tx;
// seconds later one of them dumps (our re-arm trigger), the largest remaining holder is another of them, and the group dumps on our buy.
//
// THE STATE (per mint, from its create; kept only while a BUNDLEBAIT key is log / live): the create's slot and block index, the
// create's OWN wallets (the CreateEvent's creator and user, the create tx's fee payer) and every pump TRADE EVENT of the mint in its
// CREATE SLOT: (block index, the tx's fee payer, the event's user, buy / sell, the tx's fee fingerprint). Nothing after the create slot
// is kept: neither rule reads it (a wallet whose first buy came later has no create-slot buy).
//   FEE FINGERPRINT = (the tx's fee in lamports, its SetComputeUnitPrice or none, its SetComputeUnitLimit or none) = the tape's
//   (fee, cup, cul). No price / no limit is a value of its own: default-fee txs match each other. THE FEE IS THE EXECUTED FEED'S
//   (ExecInfo.fee = the block's meta.fee), never derived: 5000 x signatures + ceil(price x limit / 1e6) equals the real fee on only
//   56% of the create-slot txs of the study's mints (a v1 tx pays its priority fee without ComputeBudget instructions).
//
// RULE A ("bundlebait"; the study's J): skip when ALL FOUR hold
//   1 THE LAUNCH RUN holds >= 3 distinct wallets. The run: the mint's create-slot trade TXS by block index, from (the create's index
//     + 1). A tx at exactly the expected next index keeps the chain going; when it holds a BUY and its wallet is not one of the
//     create's own wallets, the wallet joins the run. A sell, or a buy by the creator / payer, at the expected index keeps the chain
//     without joining. The first gap ends the run. One tx is one link however many events it emitted.
//     THE WALLET OF A RUN TX IS ITS FEE PAYER (the first signer): the study's and the lead's re-derivation both walk the tape's
//     first signer (this form = the study's J on all 20,761 covered windows; with the event's user instead, 11 windows differ:
//     sponsored buys and multi-signer bundle txs; ~/sniper-handoff/dip89/BUILD.md).
//   2 >= 3 of the run's wallets share one fee fingerprint (a wallet's = its first run tx's)
//   3 the dump's seller is in the run
//   4 the armed holder (the largest >= 6% holder at the holders check: holders[0] = r5.holder) is in the run
// RULE B ("bundlebait_b"; the study's M4E): skip when ALL THREE hold
//   1 the dump seller's FIRST buy of the mint was in the create slot (it is the USER of a buy event of the create slot; the create
//     tx's own buy events count; every buyer of a multi-signer bundle tx counts)
//   2 the seller is not one of the create's own wallets
//   3 the armed holder's share (holders[0], % of supply) <= bundlebait_b_pct (8.0; 1.0..50.0)
// UNKNOWN = NEVER A SKIP ("cov": false): the mint was not tracked from its create (the engine or the key started later), its
// create-slot events overflowed the bound, or there is no holder.
// ARRIVAL ORDER is not block order: the events are kept as they come and ordered by block index at the verdict.
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

/// the supply base (raw, 6 decimals): a holder's share = balance / SUPPLY x 100 (the arm record's holders[].pct)
pub const SUPPLY: f64 = 1e15;
/// rule A's lines: the run's distinct wallets, the wallets on one fee fingerprint
pub const RUN_MIN: u32 = 3;
pub const SAME_MIN: u32 = 3;
/// rule B's threshold (% of supply): default and the control key's range
pub const B_PCT_DEF: f64 = 8.0;
pub const B_PCT_MIN: f64 = 1.0;
pub const B_PCT_MAX: f64 = 50.0;
/// a mint's state is dropped this many slots after its create (a re-arm arms at most 141 + 3 + its gap slots after the create)
pub const TRACK_SLOTS: u64 = 1_000;
/// memory bounds: tracked mints; create-slot trade events kept per mint (more: the mint is marked "ovf" and never judged)
pub const MAX_MINTS: usize = 50_000;
pub const MAX_CS: usize = 64;

/// a transaction's fee fingerprint: the tape's (fee, cup, cul)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Fee { pub fee: u64, pub cup: Option<u64>, pub cul: Option<u32> }
impl Fee {
    pub fn json(&self) -> serde_json::Value { serde_json::json!([self.fee, self.cup, self.cul]) }
}

/// one pump trade event of the mint in its create slot
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CsTrade { pub idx: u64, pub payer: Pk, pub user: Pk, pub buy: bool, pub fee: Fee }

/// a tracked mint: its create (slot, block index, own wallets) and its create-slot trade events (arrival order)
#[derive(Clone, Debug)]
pub struct MintSt { pub cslot: u64, pub cidx: u64, pub own: [Pk; 3], pub cs: Vec<CsTrade>, pub ovf: bool }
impl MintSt {
    #[inline]
    pub fn is_own(&self, k: &Pk) -> bool { self.own.iter().any(|o| o == k) }

    /// THE LAUNCH RUN: (its wallets in block order, each wallet's fee fingerprint)
    pub fn run(&self) -> Vec<(Pk, Fee)> {
        // the create-slot trade TXS after the create, by block index: (index, payer, holds a buy, fee)
        let mut txs: Vec<(u64, Pk, bool, Fee)> = Vec::with_capacity(self.cs.len());
        for e in &self.cs {
            if e.idx <= self.cidx { continue; }
            match txs.iter_mut().find(|t| t.0 == e.idx) { Some(t) => t.2 |= e.buy, None => txs.push((e.idx, e.payer, e.buy, e.fee)) }
        }
        txs.sort_by_key(|t| t.0);
        let mut run: Vec<(Pk, Fee)> = Vec::new();
        let mut k = self.cidx;
        for (idx, payer, buy, fee) in txs {
            if idx != k + 1 { break; }
            k = idx;
            if buy && !self.is_own(&payer) && !run.iter().any(|r| r.0 == payer) { run.push((payer, fee)); }
        }
        run
    }
    /// the wallet is the USER of a buy event of the create slot (its first buy of the mint was in the create slot)
    pub fn cs_buyer(&self, w: &Pk) -> bool { self.cs.iter().any(|e| e.buy && e.user == *w) }
}

/// the largest number of the run's wallets on one fee fingerprint
pub fn same_fee(run: &[(Pk, Fee)]) -> u32 {
    let mut best = 0u32;
    for (i, a) in run.iter().enumerate() {
        if run[..i].iter().any(|b| b.1 == a.1) { continue; }
        best = best.max(run.iter().filter(|b| b.1 == a.1).count() as u32);
    }
    best
}

/// why a verdict is not covered
pub const UNC_CREATE: &str = "no_create";
pub const UNC_OVF: &str = "overflow";
pub const UNC_HOLDER: &str = "no_holder";

/// rule A's verdict at a re-arm arm
#[derive(Clone, Debug, PartialEq)]
pub struct VerdictA {
    /// the mint was tracked from its create and there is a holder (false: nothing is skipped); why not
    pub cov: bool, pub unc: Option<&'static str>,
    /// the run's distinct wallets, the wallets on one fee fingerprint (None: the mint is not tracked)
    pub run_n: Option<u32>, pub same: Option<u32>,
    pub seller_in: Option<bool>, pub holder_in: Option<bool>,
}
impl VerdictA {
    pub fn would_skip(&self) -> bool {
        self.cov && self.run_n.is_some_and(|n| n >= RUN_MIN) && self.same.is_some_and(|n| n >= SAME_MIN) && self.seller_in == Some(true) && self.holder_in == Some(true)
    }
    /// the records' bundlebait.a: {would_skip, cov, run_n, same, seller_in, holder_in, mode} (+ "unc" when not covered)
    pub fn json(&self, mode: &str) -> serde_json::Value {
        let mut j = serde_json::json!({"would_skip": self.would_skip(), "cov": self.cov, "run_n": self.run_n, "same": self.same, "seller_in": self.seller_in,
            "holder_in": self.holder_in, "mode": mode});
        if let Some(u) = self.unc { j["unc"] = u.into(); }
        j
    }
}

/// rule B's verdict at a re-arm arm
#[derive(Clone, Debug, PartialEq)]
pub struct VerdictB {
    pub cov: bool, pub unc: Option<&'static str>,
    /// the seller's first buy was in the create slot; the seller is one of the create's own wallets (None: the mint is not tracked)
    pub seller_cs: Option<bool>, pub seller_own: Option<bool>,
    /// the armed holder's share, % of supply (None: no holder); the threshold in force
    pub holder_pct: Option<f64>, pub thr: f64,
}
impl VerdictB {
    pub fn would_skip(&self) -> bool { self.cov && self.seller_cs == Some(true) && self.seller_own == Some(false) && self.holder_pct.is_some_and(|p| p <= self.thr) }
    /// the records' bundlebait.b: {would_skip, cov, seller_cs, seller_own, holder_pct, thr, mode} (+ "unc" when not covered)
    pub fn json(&self, mode: &str) -> serde_json::Value {
        let mut j = serde_json::json!({"would_skip": self.would_skip(), "cov": self.cov, "seller_cs": self.seller_cs, "seller_own": self.seller_own,
            "holder_pct": self.holder_pct, "thr": self.thr, "mode": mode});
        if let Some(u) = self.unc { j["unc"] = u.into(); }
        j
    }
}

/// the counters of the state
#[derive(Clone, Debug, Default)]
pub struct Counts { pub creates: u64, pub refused_creates: u64, pub cs_events: u64, pub ovf_mints: u64, pub evicted: u64, pub peak_mints: u64, pub peak_events: u64 }

/// THE STATE (per mint, from its create; bounded)
#[derive(Clone, Debug, Default)]
pub struct Core {
    pub m: FxHashMap<Pk, MintSt>,
    q: VecDeque<(u64, Pk)>,
    events: u64,
    pub c: Counts,
}
impl Core {
    pub fn mints(&self) -> usize { self.m.len() }
    /// create-slot trade events held now
    pub fn events(&self) -> u64 { self.events }
    #[inline]
    pub fn tracked(&self, mint: &Pk) -> bool { self.m.contains_key(mint) }

    /// a create (a successful tx at block index `idx` of `slot`): the mint is tracked from here (a second create of a tracked mint
    /// changes nothing). `creator` / `user`: the CreateEvent's; `payer`: the create tx's fee payer
    pub fn create(&mut self, mint: Pk, slot: u64, idx: u64, creator: Pk, user: Pk, payer: Pk) {
        self.c.creates += 1;
        if self.m.contains_key(&mint) { return; }
        if self.m.len() >= MAX_MINTS { self.c.refused_creates += 1; return; }
        self.m.insert(mint, MintSt { cslot: slot, cidx: idx, own: [creator, user, payer], cs: Vec::new(), ovf: false });
        self.q.push_back((slot, mint));
        self.c.peak_mints = self.c.peak_mints.max(self.m.len() as u64);
    }

    /// ONE TRADE EVENT of a successful tx at block index `idx` of `slot` (`payer`: the tx's fee payer; `user`: the event's): kept when
    /// the mint is tracked and the slot is its create slot (anything else: one map lookup and a compare)
    #[inline]
    pub fn trade(&mut self, mint: &Pk, slot: u64, idx: u64, payer: &Pk, user: &Pk, buy: bool, fee: &dyn Fn() -> Fee) {
        let Some(m) = self.m.get_mut(mint) else { return };
        if slot != m.cslot || m.ovf { return; }
        if m.cs.len() >= MAX_CS { m.ovf = true; self.c.ovf_mints += 1; return; }
        m.cs.push(CsTrade { idx, payer: *payer, user: *user, buy, fee: fee() });
        self.events += 1;
        self.c.cs_events += 1;
        self.c.peak_events = self.c.peak_events.max(self.events);
    }

    fn drop_mint(&mut self, k: &Pk) {
        if let Some(m) = self.m.remove(k) { self.events -= m.cs.len() as u64; self.c.evicted += 1; }
    }
    /// the old state out: every mint created more than TRACK_SLOTS slots before `slot`, or that `drop` names (a mint the engine no
    /// longer follows)
    pub fn sweep(&mut self, slot: u64, drop: &dyn Fn(&Pk) -> bool) {
        while let Some(&(s0, k)) = self.q.front() {
            if slot < s0 + TRACK_SLOTS { break; }
            self.q.pop_front();
            self.drop_mint(&k);
        }
        let gone: Vec<Pk> = self.m.keys().filter(|k| drop(k)).copied().collect();
        for k in gone { self.drop_mint(&k); }
        if self.q.len() > self.m.len() * 2 + 64 { let m = &self.m; self.q.retain(|(_, k)| m.contains_key(k)); }
    }
    /// everything out (both rules switched off)
    pub fn clear(&mut self) { self.m = FxHashMap::default(); self.q = VecDeque::new(); self.events = 0; }

    /// the mint's state when it can be judged; else why not
    fn judged(&self, mint: &Pk) -> Result<&MintSt, &'static str> {
        match self.m.get(mint) { None => Err(UNC_CREATE), Some(m) if m.ovf => Err(UNC_OVF), Some(m) => Ok(m) }
    }

    /// RULE A's VERDICT on `mint` now: the re-arm's dump seller `seller`, the armed holder `holder` (holders[0]; None: none)
    pub fn judge_a(&self, mint: &Pk, seller: &Pk, holder: Option<&Pk>) -> VerdictA {
        let m = match self.judged(mint) {
            Ok(m) => m,
            Err(why) => return VerdictA { cov: false, unc: Some(why), run_n: None, same: None, seller_in: None, holder_in: None },
        };
        let run = m.run();
        let has = |w: &Pk| run.iter().any(|r| r.0 == *w);
        VerdictA { cov: holder.is_some(), unc: holder.is_none().then_some(UNC_HOLDER), run_n: Some(run.len() as u32), same: Some(same_fee(&run)),
            seller_in: Some(has(seller)), holder_in: holder.map(has) }
    }

    /// RULE B's VERDICT on `mint` now: the dump seller, the armed holder's balance (raw tokens; None: no holder), the threshold (%)
    pub fn judge_b(&self, mint: &Pk, seller: &Pk, holder_bal: Option<i64>, thr: f64) -> VerdictB {
        self.judge_b_pct(mint, seller, holder_bal.map(|b| b as f64 / SUPPLY * 100.0), thr)
    }
    /// rule B with the holder's share given in % of supply (the arm record's holders[0].pct: the parity replay's input)
    pub fn judge_b_pct(&self, mint: &Pk, seller: &Pk, holder_pct: Option<f64>, thr: f64) -> VerdictB {
        let m = match self.judged(mint) {
            Ok(m) => m,
            Err(why) => return VerdictB { cov: false, unc: Some(why), seller_cs: None, seller_own: None, holder_pct, thr },
        };
        VerdictB { cov: holder_pct.is_some(), unc: holder_pct.is_none().then_some(UNC_HOLDER), seller_cs: Some(m.cs_buyer(seller)), seller_own: Some(m.is_own(seller)),
            holder_pct, thr }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINT: Pk = [0x11; 32];
    const CREATOR: Pk = [0xC1; 32];
    const PAYER: Pk = [0xC2; 32];
    fn w(k: u8) -> Pk { [k; 32] }
    const DEF: Fee = Fee { fee: 5_000, cup: None, cul: None };
    const F61: Fee = Fee { fee: 5_001, cup: Some(1), cul: Some(135_000) };
    /// a core with MINT created at slot 100, block index 50 (the creator's own buy in the create tx)
    fn core() -> Core {
        let mut c = Core::default();
        c.create(MINT, 100, 50, CREATOR, CREATOR, PAYER);
        c.trade(&MINT, 100, 50, &PAYER, &CREATOR, true, &|| DEF);
        c
    }
    fn buy(c: &mut Core, idx: u64, who: Pk, fee: Fee) { c.trade(&MINT, 100, idx, &who, &who, true, &|| fee); }
    fn sell(c: &mut Core, idx: u64, who: Pk, fee: Fee) { c.trade(&MINT, 100, idx, &who, &who, false, &|| fee); }
    fn a(c: &Core, seller: u8, holder: u8) -> VerdictA { c.judge_a(&MINT, &w(seller), Some(&w(holder))) }

    #[test]
    fn run_of_three_same_fee_skips() {
        let mut c = core();
        for (i, k) in [1u8, 2, 3].iter().enumerate() { buy(&mut c, 51 + i as u64, w(*k), F61); }
        let v = a(&c, 1, 2);
        assert_eq!((v.cov, v.run_n, v.same, v.seller_in, v.holder_in), (true, Some(3), Some(3), Some(true), Some(true)));
        assert!(v.would_skip());
        assert_eq!(v.json("log"), serde_json::json!({"would_skip": true, "cov": true, "run_n": 3, "same": 3, "seller_in": true, "holder_in": true, "mode": "log"}));
        // the seller and the holder may be the same run wallet
        assert!(a(&c, 3, 3).would_skip());
    }

    /// the real case HHbWfTWL (r140 w853): the trigger pays 10,000, three others pay the default 5,000 -> same 3 of a run of 4
    #[test]
    fn trigger_on_another_fee_but_three_others_match() {
        let mut c = core();
        buy(&mut c, 51, w(1), Fee { fee: 10_000, cup: None, cul: None });
        for (i, k) in [2u8, 3, 4].iter().enumerate() { buy(&mut c, 52 + i as u64, w(*k), DEF); }
        let v = a(&c, 1, 3);
        assert_eq!((v.run_n, v.same, v.seller_in, v.holder_in), (Some(4), Some(3), Some(true), Some(true)));
        assert!(v.would_skip());
    }

    #[test]
    fn fee_fingerprint_is_fee_price_and_limit() {
        // three wallets, three settings: the fee, the price, the limit each split the group
        for fees in [[DEF, DEF, Fee { fee: 5_001, ..DEF }], [F61, F61, Fee { cup: Some(2), ..F61 }], [F61, F61, Fee { cul: Some(135_001), ..F61 }], [F61, F61, Fee { cup: None, ..F61 }]] {
            let mut c = core();
            for (i, f) in fees.iter().enumerate() { buy(&mut c, 51 + i as u64, w(1 + i as u8), *f); }
            let v = a(&c, 1, 2);
            assert_eq!((v.run_n, v.same), (Some(3), Some(2)), "{fees:?}");
            assert!(!v.would_skip());
        }
        // default-fee txs (no price, no limit) match each other
        let mut c = core();
        for i in 0..3u8 { buy(&mut c, 51 + i as u64, w(1 + i), DEF); }
        assert!(a(&c, 1, 2).would_skip());
    }

    #[test]
    fn a_gap_ends_the_run() {
        let mut c = core();
        buy(&mut c, 51, w(1), DEF);
        buy(&mut c, 52, w(2), DEF);
        // index 53 is another token's tx: 54 and 55 are not in the run
        buy(&mut c, 54, w(3), DEF);
        buy(&mut c, 55, w(4), DEF);
        let v = a(&c, 1, 2);
        assert_eq!((v.run_n, v.same), (Some(2), Some(2)));
        assert!(!v.would_skip());
        // no buy right after the create: no run at all
        let mut c = core();
        for i in 0..4u8 { buy(&mut c, 52 + i as u64, w(1 + i), DEF); }
        assert_eq!(a(&c, 1, 2).run_n, Some(0));
    }

    #[test]
    fn a_creator_or_payer_buy_keeps_the_chain_without_joining() {
        let mut c = core();
        buy(&mut c, 51, w(1), DEF);
        c.trade(&MINT, 100, 52, &CREATOR, &CREATOR, true, &|| DEF);
        buy(&mut c, 53, w(2), DEF);
        c.trade(&MINT, 100, 54, &PAYER, &PAYER, true, &|| DEF);
        buy(&mut c, 55, w(3), DEF);
        let v = a(&c, 1, 3);
        assert_eq!((v.run_n, v.same), (Some(3), Some(3)));
        assert!(v.would_skip());
        assert_eq!(c.m[&MINT].run().iter().map(|r| r.0).collect::<Vec<_>>(), vec![w(1), w(2), w(3)]);
        // the creator as the seller: never in the run
        assert_eq!(c.judge_a(&MINT, &CREATOR, Some(&w(1))).seller_in, Some(false));
        // a sell at the expected index keeps the chain too (its wallet does not join again)
        let mut c = core();
        buy(&mut c, 51, w(1), DEF);
        sell(&mut c, 52, w(1), DEF);
        buy(&mut c, 53, w(2), DEF);
        buy(&mut c, 54, w(3), DEF);
        assert_eq!(a(&c, 1, 2).run_n, Some(3));
    }

    #[test]
    fn two_wallets_seller_or_holder_outside_no_skip() {
        // a run of 2
        let mut c = core();
        buy(&mut c, 51, w(1), DEF);
        buy(&mut c, 52, w(2), DEF);
        assert!(!a(&c, 1, 2).would_skip());
        // a run of 3 on one fee: the seller not in it / the holder not in it / no holder
        buy(&mut c, 53, w(3), DEF);
        assert!(a(&c, 1, 2).would_skip());
        let v = a(&c, 9, 2);
        assert_eq!((v.seller_in, v.holder_in, v.would_skip()), (Some(false), Some(true), false));
        let v = a(&c, 1, 9);
        assert_eq!((v.seller_in, v.holder_in, v.would_skip()), (Some(true), Some(false), false));
        let v = c.judge_a(&MINT, &w(1), None);
        assert_eq!((v.cov, v.unc, v.holder_in, v.run_n, v.would_skip()), (false, Some(UNC_HOLDER), None, Some(3), false));
        // one wallet buying three times back-to-back is ONE wallet
        let mut c = core();
        for i in 0..3u64 { buy(&mut c, 51 + i, w(1), DEF); }
        assert_eq!(a(&c, 1, 1).run_n, Some(1));
    }

    #[test]
    fn the_run_wallet_is_the_fee_payer_and_one_tx_is_one_link() {
        // a sponsored buy: the payer joins, the event's user does not
        let mut c = core();
        c.trade(&MINT, 100, 51, &w(1), &w(0x71), true, &|| DEF);
        buy(&mut c, 52, w(2), DEF);
        buy(&mut c, 53, w(3), DEF);
        assert_eq!((a(&c, 1, 2).seller_in, a(&c, 0x71, 2).seller_in), (Some(true), Some(false)));
        // one tx with two buy events: one link, one wallet
        let mut c = core();
        c.trade(&MINT, 100, 51, &w(1), &w(1), true, &|| DEF);
        c.trade(&MINT, 100, 51, &w(1), &w(0x72), true, &|| DEF);
        buy(&mut c, 52, w(2), DEF);
        let v = a(&c, 1, 2);
        assert_eq!((v.run_n, v.same), (Some(2), Some(2)));
        // rule B reads the event's user: both users of that tx first bought in the create slot
        assert_eq!((c.m[&MINT].cs_buyer(&w(0x72)), c.m[&MINT].cs_buyer(&w(1))), (true, true));
    }

    #[test]
    fn arrival_order_does_not_matter() {
        let mut c = core();
        for (idx, k) in [(53u64, 3u8), (51, 1), (54, 4), (52, 2)] { buy(&mut c, idx, w(k), DEF); }
        let v = a(&c, 4, 1);
        assert_eq!((v.run_n, v.same, v.would_skip()), (Some(4), Some(4), true));
    }

    #[test]
    fn uncovered_mints_are_never_skipped() {
        let c = core();
        let other = [0x22; 32];
        let v = c.judge_a(&other, &w(1), Some(&w(2)));
        assert_eq!((v.cov, v.unc, v.would_skip()), (false, Some(UNC_CREATE), false));
        assert_eq!(v.json("live"), serde_json::json!({"would_skip": false, "cov": false, "run_n": null, "same": null, "seller_in": null, "holder_in": null, "mode": "live", "unc": "no_create"}));
        let v = c.judge_b(&other, &w(1), Some(50_000_000_000_000), 8.0);
        assert_eq!((v.cov, v.unc, v.would_skip(), v.holder_pct), (false, Some(UNC_CREATE), false, Some(5.0)));
        // trades of an untracked mint, or after the create slot, are not kept
        let mut c = core();
        c.trade(&other, 100, 51, &w(1), &w(1), true, &|| DEF);
        c.trade(&MINT, 101, 0, &w(1), &w(1), true, &|| DEF);
        assert_eq!((c.events(), c.m[&MINT].cs.len()), (1, 1));
        // the bound: an overflowing create slot is never judged
        for i in 0..MAX_CS as u64 + 5 { buy(&mut c, 51 + i, w(1 + (i % 200) as u8), DEF); }
        assert!(c.m[&MINT].ovf && c.c.ovf_mints == 1 && c.m[&MINT].cs.len() == MAX_CS);
        let v = a(&c, 1, 2);
        assert_eq!((v.cov, v.unc, v.would_skip()), (false, Some(UNC_OVF), false));
        assert_eq!(c.judge_b(&MINT, &w(1), Some(1), 8.0).unc, Some(UNC_OVF));
    }

    #[test]
    fn rule_b_and_its_threshold_edges() {
        let mut c = core();
        buy(&mut c, 77, w(1), DEF); // anywhere in the create slot
        let pct = |p: f64| Some((p / 100.0 * SUPPLY) as i64);
        let v = c.judge_b(&MINT, &w(1), pct(6.5), 8.0);
        assert_eq!((v.cov, v.seller_cs, v.seller_own, v.thr), (true, Some(true), Some(false), 8.0));
        assert!(v.would_skip());
        assert_eq!(v.json("log"), serde_json::json!({"would_skip": true, "cov": true, "seller_cs": true, "seller_own": false, "holder_pct": 6.5, "thr": 8.0, "mode": "log"}));
        // the edge: <= thr skips, above does not
        assert!(c.judge_b(&MINT, &w(1), Some(80_000_000_000_000), 8.0).would_skip());
        assert!(!c.judge_b(&MINT, &w(1), Some(80_000_000_000_001), 8.0).would_skip());
        assert!(c.judge_b(&MINT, &w(1), Some(80_000_000_000_001), 8.5).would_skip());
        assert!(!c.judge_b(&MINT, &w(1), pct(6.5), 6.0).would_skip());
        // the creator / payer as the seller: never
        let v = c.judge_b(&MINT, &CREATOR, pct(6.5), 8.0);
        assert_eq!((v.seller_cs, v.seller_own, v.would_skip()), (Some(true), Some(true), false));
        assert!(!c.judge_b(&MINT, &PAYER, pct(6.5), 8.0).would_skip());
        // a seller who never bought in the create slot (a later buy is not kept); a create-slot SELL is not a buy
        c.trade(&MINT, 101, 3, &w(2), &w(2), true, &|| DEF);
        sell(&mut c, 78, w(3), DEF);
        assert_eq!(c.judge_b(&MINT, &w(2), pct(6.5), 8.0).seller_cs, Some(false));
        assert_eq!(c.judge_b(&MINT, &w(3), pct(6.5), 8.0).seller_cs, Some(false));
        // no holder: not covered
        let v = c.judge_b(&MINT, &w(1), None, 8.0);
        assert_eq!((v.cov, v.unc, v.would_skip()), (false, Some(UNC_HOLDER), false));
        // a buy event inside the create tx by another wallet counts as its create-slot buy
        c.trade(&MINT, 100, 50, &PAYER, &w(4), true, &|| DEF);
        assert!(c.judge_b(&MINT, &w(4), pct(6.5), 8.0).would_skip());
    }

    #[test]
    fn the_state_is_bounded_and_swept() {
        let mut c = Core::default();
        for i in 0..10u64 {
            let mut m = [0u8; 32]; m[..8].copy_from_slice(&i.to_le_bytes());
            c.create(m, 100 + i * 200, 1, CREATOR, CREATOR, PAYER);
            c.trade(&m, 100 + i * 200, 2, &w(1), &w(1), true, &|| DEF);
        }
        assert_eq!((c.mints(), c.events(), c.c.creates), (10, 10, 10));
        // a second create of a tracked mint changes nothing
        let mut m0 = [0u8; 32]; m0[..8].copy_from_slice(&0u64.to_le_bytes());
        c.create(m0, 9_999, 7, w(9), w(9), w(9));
        assert_eq!((c.m[&m0].cslot, c.m[&m0].cidx, c.mints()), (100, 1, 10));
        // slot 1,500: the mints created at 100, 300, 500 are older than TRACK_SLOTS
        c.sweep(1_500, &|_| false);
        assert_eq!((c.mints(), c.events(), c.c.evicted), (7, 7, 3));
        // the engine dropped a mint: its state goes
        let mut m9 = [0u8; 32]; m9[..8].copy_from_slice(&9u64.to_le_bytes());
        c.sweep(1_500, &|k| *k == m9);
        assert_eq!((c.mints(), c.events(), c.tracked(&m9)), (6, 6, false));
        c.clear();
        assert_eq!((c.mints(), c.events()), (0, 0));
    }
}
