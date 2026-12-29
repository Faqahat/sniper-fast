// =====================================================================================================================
// dip43 A3 TRUE TOKEN-BALANCE BOOK (verifier 11-10: TRUE balances come from an RPC snapshot at the arm: `snapshot`) (BUILD_DIP43.md Builder A; onchain P2 / DIP43_SPEC A1). The pre-send probe's Detector keeps a NET-TRADE
// balance per wallet (pump buys minus sells): a wallet that received tokens by transfer, or sent them away, is wrong there (the 9Vcvew2M
// shape: a buy that distributes in the same tx). This book keeps the TRUE balance: every executed pump tx's post_token_balances (its token
// accounts' balances after the tx, owner and mint; proto tag 8, decoded on the feed thread only when the book is on: feeds::tbal_on) and,
// when the transfer decoder is on (A4), plain token transfers. Per tracked mint (from its create on the feed), per owner: the sum of its
// token accounts. The curve's own account (owner = the bonding curve) is not a holder.
//   * `true_balance(mint, wallet)`: Some(raw token units) when the wallet's account was seen since the create; None = never seen
//   * `top_holders(mint, n)`: the n largest by true balance (largest first; ties by key), the curve excluded
// No I/O, no RPC; the probe's event loop owns it (pslive.rs PsLive::d43.book). Builder C's guard (ps43_guard.rs) reads it there.
// =====================================================================================================================
use crate::tx::Pk;
use rustc_hash::FxHashMap;

/// one token account's post balance in an executed tx (feeds::TokBal)
pub use crate::feeds::TokBal;

#[derive(Debug, Default)]
struct TTok {
    s0: u64,
    curve: Pk,
    /// owner -> its token accounts (account, raw amount)
    own: FxHashMap<Pk, Vec<(Pk, u64)>>,
    last: u64,
    /// owner -> the slot of its newest update (a post or a snapshot)
    upd: FxHashMap<Pk, u64>,
    /// the newest RPC snapshot: (its slot, when it came: mono ns)
    snap: Option<(u64, u64)>,
}

/// a snapshot's pseudo account (the RPC read gives owner + amount, not the account): replaced by the owner's first real post
pub const SNAP_ACCT: Pk = [0u8; 32];

/// dip75: how many accounts a largest-accounts read lists at most (getTokenLargestAccounts: the 20 largest token accounts of the mint)
pub const TOP_N: usize = 20;

/// dip75: what a largest-accounts read says about its LIST (the first call; the amounts and owners of the listed accounts come from a
/// second call, possibly a slot later): the list's own context slot, how many accounts it listed, the smallest listed amount, the
/// listed token accounts
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TopList { pub slot: u64, pub n: usize, pub min: u64, pub accts: Vec<Pk> }

/// dip75 "tbal_prune": what a top-N read PROVES GONE from the book (`TBook::prune_plan`; nothing changes until `prune_apply`)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrunePlan {
    /// (owner, token account, booked amount) to clear, the largest first
    pub cut: Vec<(Pk, Pk, u64)>,
    /// owners that lose an account
    pub owners: usize,
    /// the read listed fewer than TOP_N accounts: every token account of the mint is in it (the line is 0)
    pub short: bool,
    /// the line: an unlisted account booked ABOVE it is not on chain any more (the smallest listed amount; 0 for a short list)
    pub line: u64,
    /// nothing was judged, and why
    pub skip: Option<&'static str>,
    /// counted, never cut: an unlisted owner's pseudo entry above the line under a FULL list (it may be the sum of several accounts,
    /// each under the line); an unlisted account above the line of an owner that IS in the list (the rule is about unlisted owners)
    pub pseudo_kept: usize, pub listed_extra: usize,
}

/// the book
#[derive(Debug, Default)]
pub struct TBook {
    toks: FxHashMap<Pk, TTok>,
    pub posts: u64,
    pub transfers: u64,
    pub untracked: u64,
}

/// a token idle this many slots (no post, no transfer) leaves the book (~16 min)
pub const TB_IDLE_SLOTS: u64 = 4_500;

impl TBook {
    pub fn new() -> TBook { TBook::default() }
    pub fn tokens(&self) -> usize { self.toks.len() }
    pub fn tracked(&self, mint: &Pk) -> bool { self.toks.contains_key(mint) }
    pub fn create_slot(&self, mint: &Pk) -> Option<u64> { self.toks.get(mint).map(|t| t.s0) }

    /// a create on the feed: the mint is tracked from now (its curve is never a holder)
    pub fn create(&mut self, mint: Pk, slot: u64, curve: Pk) {
        self.toks.entry(mint).or_insert_with(|| TTok { s0: slot, curve, own: FxHashMap::default(), last: slot, upd: FxHashMap::default(), snap: None });
    }

    /// a token account's balance after an executed tx (`acct`: the account; Pk::default() when unknown = keyed by the owner)
    pub fn post(&mut self, b: &TokBal, slot: u64) {
        let Some(t) = self.toks.get_mut(&b.mint) else { self.untracked += 1; return };
        self.posts += 1;
        t.last = t.last.max(slot);
        if b.owner == t.curve { return; }
        let v = t.own.entry(b.owner).or_default();
        // the owner's snapshot holding is its (one) real account's: the post replaces it
        if b.acct != SNAP_ACCT { v.retain(|x| x.0 != SNAP_ACCT); }
        match v.iter_mut().find(|x| x.0 == b.acct) { Some(x) => x.1 = b.amount, None => v.push((b.acct, b.amount)) }
        let u = t.upd.entry(b.owner).or_default(); *u = (*u).max(slot);
    }

    /// dip100 SELLER: the ONE token account (a real one, seen in a pump tx) that holds all of `owner`'s tokens of the mint, with its balance; None:
    /// nothing known, more than one account with a balance, or only a read's sum. An owner whose accounts are all empty: one of them, 0
    pub fn one_account(&self, mint: &Pk, owner: &Pk) -> Option<(Pk, u64)> {
        let v = self.toks.get(mint)?.own.get(owner)?;
        if v.iter().any(|x| x.0 == SNAP_ACCT) { return None; }
        let mut it = v.iter().filter(|x| x.1 > 0);
        let a = it.next();
        if it.next().is_some() { return None; }
        a.or(v.first()).copied()
    }

    /// dip115: every owner of the mint with at least `min` tokens: (owner, his ONE real account as `one_account` has it, None: more than one or not a real one; his tokens)
    pub fn owners(&self, mint: &Pk, min: u64) -> Vec<(Pk, Option<Pk>, u64)> {
        let Some(t) = self.toks.get(mint) else { return Vec::new() };
        t.own.iter().filter_map(|(o, v)| { let q: u64 = v.iter().map(|x| x.1).sum(); (q >= min).then(|| (*o, self.one_account(mint, o).map(|x| x.0), q)) }).collect()
    }

    /// an RPC snapshot of ALL the mint's token accounts at `slot` ((owner, amount) per account; the verifier 11-10: the pump-filtered feeds never
    /// carry plain transfers, so the TRUE balances come from this read at the arm, merged with the pump txs' post balances): every owner not
    /// updated after `slot` takes the snapshot's holding (0 when absent: its account closed / emptied). An untracked mint is tracked from here
    /// (`curve`: its bonding curve, never a holder). `now_ns`: its arrival (the snapshot's age)
    pub fn snapshot(&mut self, mint: Pk, curve: Pk, hold: &[(Pk, u64)], slot: u64, now_ns: u64) {
        let t = self.toks.entry(mint).or_insert_with(|| TTok { s0: 0, curve, own: FxHashMap::default(), last: slot, upd: FxHashMap::default(), snap: None });
        if t.snap.is_some_and(|s| s.0 > slot) { return; }
        t.snap = Some((slot, now_ns));
        t.last = t.last.max(slot);
        let mut sum: FxHashMap<Pk, u64> = FxHashMap::default();
        for (o, a) in hold { if *o != t.curve { *sum.entry(*o).or_default() += *a; } }
        let stale: Vec<Pk> = t.own.keys().filter(|o| t.upd.get(*o).is_none_or(|u| *u <= slot) && !sum.contains_key(*o)).copied().collect();
        for o in stale { t.own.remove(&o); }
        for (o, a) in sum {
            if t.upd.get(&o).is_some_and(|u| *u > slot) { continue; }
            t.own.insert(o, vec![(SNAP_ACCT, a)]);
            t.upd.insert(o, slot);
        }
    }
    /// dip43c: a PARTIAL snapshot (getTokenLargestAccounts + getMultipleAccounts: the top token accounts at `slot`, (owner, account, amount)):
    /// each listed owner not updated after `slot` takes the listed accounts' amounts (its other real accounts kept, the pseudo snapshot entry
    /// dropped); owners NOT listed are left as they are (a partial read says nothing about them). The curve is never a holder.
    pub fn snapshot_top(&mut self, mint: Pk, curve: Pk, hold: &[(Pk, Pk, u64)], slot: u64, now_ns: u64) {
        let t = self.toks.entry(mint).or_insert_with(|| TTok { s0: 0, curve, own: FxHashMap::default(), last: slot, upd: FxHashMap::default(), snap: None });
        if t.snap.is_some_and(|s| s.0 > slot) { return; }
        t.snap = Some((slot, now_ns));
        t.last = t.last.max(slot);
        for (o, a, amt) in hold {
            if *o == t.curve || t.upd.get(o).is_some_and(|u| *u > slot) { continue; }
            let v = t.own.entry(*o).or_default();
            v.retain(|x| x.0 != SNAP_ACCT);
            match v.iter_mut().find(|x| x.0 == *a) { Some(x) => x.1 = *amt, None => v.push((*a, *amt)) }
            t.upd.insert(*o, slot);
        }
    }

    /// dip75 "tbal_prune": THE RULE (pure: the book is not changed). A top-N largest-accounts read of `mint` (`top`: its list; `hold`:
    /// the (owner, account, amount) of the listed accounts that the second call returned) proves gone every booked account of an owner
    /// that is NOT in the list and was not updated in the book after the list's own context slot, whose booked amount is ABOVE the
    /// smallest listed amount (were it on chain, the list would hold it), or of ANY amount when the read listed fewer than TOP_N
    /// accounts (then every token account of the mint is listed). An owner is "in the list" when the second call returned one of its
    /// accounts or one of its booked accounts is a listed address. Never judged: the curve; an owner updated after the list's slot; an
    /// equal amount; a pseudo entry under a full list; a read that is empty, older than the book's newest snapshot, or without the
    /// mint's own curve account in it (not this mint's answer / a token off the curve).
    pub fn prune_plan(&self, mint: &Pk, top: &TopList, hold: &[(Pk, Pk, u64)]) -> PrunePlan {
        let mut p = PrunePlan::default();
        let Some(t) = self.toks.get(mint) else { p.skip = Some("untracked"); return p };
        if top.n == 0 || top.accts.is_empty() { p.skip = Some("empty_list"); return p; }
        if t.snap.is_some_and(|s| s.0 > top.slot) { p.skip = Some("older_than_snapshot"); return p; }
        if t.curve != [0u8; 32] && !hold.iter().any(|h| h.0 == t.curve) { p.skip = Some("no_curve_account"); return p; }
        p.short = top.n < TOP_N;
        p.line = if p.short { 0 } else { top.min };
        for (o, v) in &t.own {
            if *o == t.curve || t.upd.get(o).is_some_and(|u| *u > top.slot) { continue; }
            let listed = hold.iter().any(|h| h.0 == *o) || v.iter().any(|x| x.0 != SNAP_ACCT && top.accts.contains(&x.0));
            let mut hit = false;
            for (a, amt) in v {
                if *amt <= p.line || (*a != SNAP_ACCT && top.accts.contains(a)) { continue; }
                if listed { p.listed_extra += 1; continue; }
                if *a == SNAP_ACCT && !p.short { p.pseudo_kept += 1; continue; }
                p.cut.push((*o, *a, *amt));
                hit = true;
            }
            if hit { p.owners += 1; }
        }
        p.cut.sort_unstable_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
        p
    }

    /// dip75 "tbal_prune": "on": the plan's accounts are cleared (booked at 0; the owner counts as updated at the list's slot, so a
    /// later post or read still wins). -> accounts cleared (an entry that changed since the plan is left alone)
    pub fn prune_apply(&mut self, mint: &Pk, plan: &PrunePlan, list_slot: u64) -> usize {
        let Some(t) = self.toks.get_mut(mint) else { return 0 };
        let mut n = 0;
        for (o, a, amt) in &plan.cut {
            let Some(v) = t.own.get_mut(o) else { continue };
            let Some(x) = v.iter_mut().find(|x| x.0 == *a && x.1 == *amt) else { continue };
            x.1 = 0;
            n += 1;
            let u = t.upd.entry(*o).or_default();
            *u = (*u).max(list_slot);
        }
        n
    }

    /// dip43c: the owner's largest REAL token account of `mint` (None: unknown, or only the RPC pseudo entry): the guard's floor goes on it
    pub fn acct_of(&self, mint: &Pk, owner: &Pk) -> Option<Pk> {
        self.toks.get(mint)?.own.get(owner)?.iter().filter(|x| x.0 != SNAP_ACCT && x.0 != [0u8; 32]).max_by_key(|x| x.1).map(|x| x.0)
    }

    /// dip52: the same account with its amount (the PD7 holder check goes on it)
    pub fn acct_amount_of(&self, mint: &Pk, owner: &Pk) -> Option<(Pk, u64)> {
        self.toks.get(mint)?.own.get(owner)?.iter().filter(|x| x.0 != SNAP_ACCT && x.0 != [0u8; 32]).max_by_key(|x| x.1).copied()
    }

    /// the newest snapshot of `mint`: (slot, arrival mono ns)
    pub fn snap(&self, mint: &Pk) -> Option<(u64, u64)> { self.toks.get(mint)?.snap }

    /// a plain transfer of `amount` between two owners' accounts (A4's decoder; a side unknown = None): moved in the book
    pub fn transfer(&mut self, mint: &Pk, from: Option<(Pk, Pk)>, to: Option<(Pk, Pk)>, amount: u64, slot: u64) {
        let Some(t) = self.toks.get_mut(mint) else { return };
        self.transfers += 1;
        t.last = t.last.max(slot);
        if let Some((o, a)) = from {
            if o != t.curve {
                let v = t.own.entry(o).or_default();
                match v.iter_mut().find(|x| x.0 == a) { Some(x) => x.1 = x.1.saturating_sub(amount), None => v.push((a, 0)) }
            }
        }
        if let Some((o, a)) = to {
            if o != t.curve {
                let v = t.own.entry(o).or_default();
                match v.iter_mut().find(|x| x.0 == a) { Some(x) => x.1 = x.1.saturating_add(amount), None => v.push((a, amount)) }
            }
        }
    }

    /// the wallet's true balance of `mint` (its accounts summed); None = not seen since the create (or the mint is not tracked)
    pub fn true_balance(&self, mint: &Pk, wallet: &Pk) -> Option<u64> {
        self.toks.get(mint)?.own.get(wallet).map(|v| v.iter().map(|x| x.1).sum())
    }

    /// the `n` largest holders of `mint` by true balance (> 0; largest first, ties by key), the curve excluded
    pub fn top_holders(&self, mint: &Pk, n: usize) -> Vec<(Pk, u64)> {
        let Some(t) = self.toks.get(mint) else { return Vec::new() };
        let mut v: Vec<(Pk, u64)> = t.own.iter().map(|(w, a)| (*w, a.iter().map(|x| x.1).sum::<u64>())).filter(|x| x.1 > 0).collect();
        v.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }

    /// tokens idle for TB_IDLE_SLOTS leave (`keep`: the probe's own: armed, held)
    pub fn retire(&mut self, slot: u64, keep: impl Fn(&Pk) -> bool) -> usize {
        let n0 = self.toks.len();
        self.toks.retain(|m, t| t.last + TB_IDLE_SLOTS >= slot || keep(m));
        n0 - self.toks.len()
    }
}

#[cfg(test)]
mod tests {
    /// dip43c: a partial (top-holders) snapshot updates the listed owners with their REAL accounts, keeps the unlisted, skips owners
    /// updated by a newer post, never lists the curve; an older full snapshot after it is ignored
    #[test]
    fn snapshot_top_partial() {
        let (m, c) = ([5u8; 32], [9u8; 32]);
        let (a, b, x, newer) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
        let mut bk = TBook::new();
        bk.create(m, 100, c);
        bk.post(&TokBal { mint: m, owner: x, acct: [33u8; 32], amount: 50 }, 101);       // a small holder seen on the feed
        bk.post(&TokBal { mint: m, owner: newer, acct: [44u8; 32], amount: 7 }, 120);    // updated after the read below
        bk.snapshot_top(m, c, &[(c, [99u8; 32], 900), (a, [11u8; 32], 300), (b, [22u8; 32], 200), (newer, [44u8; 32], 999)], 110, 5);
        assert_eq!(bk.true_balance(&m, &a), Some(300));
        assert_eq!(bk.acct_of(&m, &a), Some([11u8; 32]), "the real account");
        assert_eq!(bk.true_balance(&m, &x), Some(50), "an unlisted owner is kept");
        assert_eq!(bk.true_balance(&m, &newer), Some(7), "a newer post wins");
        assert_eq!(bk.true_balance(&m, &c), None, "the curve is never a holder");
        assert_eq!(bk.top_holders(&m, 2), vec![(a, 300), (b, 200)]);
        assert_eq!(bk.snap(&m), Some((110, 5)));
        bk.snapshot(m, c, &[(a, 1)], 105, 6);                                              // an older full read: ignored
        assert_eq!(bk.true_balance(&m, &a), Some(300));
    }

    use super::*;
    fn pk(b: u8) -> Pk { [b; 32] }
    fn tb(mint: u8, owner: u8, acct: u8, amount: u64) -> TokBal { TokBal { mint: pk(mint), owner: pk(owner), acct: pk(acct), amount } }

    /// dip75 "tbal_prune": the rule on a FULL list (20 accounts, the smallest 100): an unlisted owner booked above the line is cut, one
    /// at the line or under it is kept, one updated after the list's slot is kept, a listed owner is kept (its other account is only
    /// counted), an owner with several accounts loses only those above the line, a pseudo entry is kept, the curve is never judged
    #[test]
    fn dip75_prune_full_list() {
        let (m, c) = (pk(1), pk(99));
        let mut b = TBook::new();
        b.create(m, 100, c);
        // the book before the read (posts of pump txs, slots 101..109)
        b.post(&tb(1, 10, 110, 5_000), 101);     // a ghost: booked 5,000, not in the list
        b.post(&tb(1, 11, 111, 100), 101);       // exactly the line: kept
        b.post(&tb(1, 12, 112, 99), 101);        // under the line: kept
        b.post(&tb(1, 13, 113, 7_000), 121);     // updated AFTER the list's slot (120): kept
        b.post(&tb(1, 14, 114, 900), 102);       // listed (its account 114 is in the list)
        b.post(&tb(1, 14, 115, 800), 102);       //   its other, unlisted account above the line: counted, kept
        b.post(&tb(1, 15, 116, 3_000), 103);     // several accounts: 3,000 and 400 above the line (cut), 50 under it (kept)
        b.post(&tb(1, 15, 117, 50), 103);
        b.post(&tb(1, 15, 118, 400), 104);
        b.post(&tb(1, 16, 119, 2_000), 105);     // listed by ADDRESS only (the second call returned nothing for it: closed in between)
        b.post(&TokBal { mint: m, owner: pk(17), acct: SNAP_ACCT, amount: 9_000 }, 106);   // a pseudo entry (no account known): kept under a full list
        b.post(&tb(1, 18, 120, 6_000), 120);     // updated IN the list's slot: judged (the read is at least as new)
        // the read: 20 accounts (the curve's 98, the owner 14's 114, the closed 119, 17 fillers), the smallest 100, at slot 120
        let mut accts: Vec<Pk> = vec![pk(98), pk(114), pk(119)];
        accts.extend((0..17u8).map(|i| pk(200 + i)));
        let top = TopList { slot: 120, n: 20, min: 100, accts };
        let mut hold: Vec<(Pk, Pk, u64)> = vec![(c, pk(98), 1_000_000), (pk(14), pk(114), 950)];
        hold.extend((0..17u8).map(|i| (pk(150 + i), pk(200 + i), 100 + i as u64)));
        let p = b.prune_plan(&m, &top, &hold);
        assert_eq!((p.skip, p.short, p.line), (None, false, 100));
        assert_eq!(p.cut, vec![(pk(18), pk(120), 6_000), (pk(10), pk(110), 5_000), (pk(15), pk(116), 3_000), (pk(15), pk(118), 400)], "the largest first");
        assert_eq!((p.owners, p.pseudo_kept, p.listed_extra), (3, 1, 1));
        // the plan changes nothing ("log")
        assert_eq!((b.true_balance(&m, &pk(10)), b.true_balance(&m, &pk(15)), b.true_balance(&m, &pk(18))), (Some(5_000), Some(3_450), Some(6_000)));
        // "on": the read's snapshot, then the plan
        b.snapshot_top(m, c, &hold, 121, 7);
        assert_eq!(b.prune_apply(&m, &p, top.slot), 4);
        assert_eq!((b.true_balance(&m, &pk(10)), b.true_balance(&m, &pk(18))), (Some(0), Some(0)), "gone");
        assert_eq!(b.true_balance(&m, &pk(15)), Some(50), "only its accounts above the line");
        assert_eq!((b.true_balance(&m, &pk(11)), b.true_balance(&m, &pk(12))), (Some(100), Some(99)), "at / under the line: kept");
        assert_eq!(b.true_balance(&m, &pk(13)), Some(7_000), "updated after the list's slot: kept");
        assert_eq!(b.true_balance(&m, &pk(14)), Some(950 + 800), "a listed owner: its listed account takes the read's amount, the other is kept");
        assert_eq!((b.true_balance(&m, &pk(16)), b.true_balance(&m, &pk(17))), (Some(2_000), Some(9_000)), "listed by address / a pseudo entry: kept");
        assert!(!b.top_holders(&m, 40).iter().any(|h| h.0 == pk(10) || h.0 == pk(18)), "no ghost among the holders");
        // a later post of a cut owner wins again; a second apply finds nothing to do
        assert_eq!(b.prune_apply(&m, &p, top.slot), 0);
        b.post(&tb(1, 10, 110, 123), 125);
        assert_eq!(b.true_balance(&m, &pk(10)), Some(123));
        // the same book, the next read: nothing left above the line but the kept ones
        let p2 = b.prune_plan(&m, &TopList { slot: 126, ..top.clone() }, &hold);
        assert_eq!((p2.cut.clone(), p2.pseudo_kept, p2.listed_extra), (vec![(pk(13), pk(113), 7_000), (pk(10), pk(110), 123)], 1, 1), "by slot 126 the owner 13 is not newer than the list any more");
    }

    /// dip75: a SHORT list (fewer than 20 accounts = every token account of the mint): any unlisted amount goes, pseudo entries too;
    /// the reads that are never judged
    #[test]
    fn dip75_prune_short_list_and_skips() {
        let (m, c) = (pk(1), pk(99));
        let mut b = TBook::new();
        b.create(m, 100, c);
        b.post(&tb(1, 10, 110, 5), 101);                                                   // a tiny ghost
        b.post(&TokBal { mint: m, owner: pk(17), acct: SNAP_ACCT, amount: 9_000 }, 106);   // a pseudo entry
        b.post(&tb(1, 14, 114, 900), 102);                                                 // listed
        b.post(&tb(1, 13, 113, 7), 121);                                                   // newer than the list
        let top = TopList { slot: 120, n: 2, min: 950, accts: vec![pk(98), pk(114)] };
        let hold = vec![(c, pk(98), 1_000_000), (pk(14), pk(114), 950)];
        let p = b.prune_plan(&m, &top, &hold);
        assert_eq!((p.skip, p.short, p.line, p.owners), (None, true, 0, 2));
        assert_eq!(p.cut, vec![(pk(17), SNAP_ACCT, 9_000), (pk(10), pk(110), 5)]);
        // never judged: an untracked mint, an empty list, a read older than the book's newest snapshot, an answer without the curve's account
        assert_eq!(b.prune_plan(&pk(2), &top, &hold).skip, Some("untracked"));
        assert_eq!(b.prune_plan(&m, &TopList { n: 0, accts: vec![], ..top.clone() }, &[]).skip, Some("empty_list"));
        assert_eq!(b.prune_plan(&m, &top, &hold[1..]).skip, Some("no_curve_account"));
        b.snapshot_top(m, c, &hold, 130, 1);
        assert_eq!(b.prune_plan(&m, &top, &hold).skip, Some("older_than_snapshot"));
        assert!(b.prune_plan(&m, &top, &hold).cut.is_empty() && b.true_balance(&m, &pk(10)) == Some(5));
        // a mint first seen by a read (no create: its curve unknown): judged without the curve check
        let m3 = pk(3);
        b.snapshot_top(m3, [0u8; 32], &[(pk(14), pk(114), 950)], 110, 1);
        b.post(&TokBal { mint: m3, owner: pk(10), acct: pk(110), amount: 5 }, 111);
        let p = b.prune_plan(&m3, &TopList { slot: 120, n: 1, min: 950, accts: vec![pk(114)] }, &[(pk(14), pk(114), 950)]);
        assert_eq!((p.skip, p.cut), (None, vec![(pk(10), pk(110), 5)]));
    }

    #[test]
    fn dip43_book_true_balance_and_top() {
        let mut b = TBook::new();
        b.post(&tb(1, 2, 3, 5), 10);
        assert_eq!(b.untracked, 1, "untracked mint ignored");
        b.create(pk(1), 10, pk(99));
        // the curve's own account is not a holder
        b.post(&tb(1, 99, 98, 900_000), 10);
        // a buy that distributes in the same tx (9Vcvew2M): the buyer's post balance is 0 though its net trade is a buy
        b.post(&tb(1, 2, 20, 0), 11);
        b.post(&tb(1, 4, 40, 300), 11);
        b.post(&tb(1, 5, 50, 300), 11);
        b.post(&tb(1, 6, 60, 100), 11);
        // a second account of the same owner adds up
        b.post(&tb(1, 6, 61, 250), 12);
        assert_eq!(b.true_balance(&pk(1), &pk(2)), Some(0));
        assert_eq!(b.true_balance(&pk(1), &pk(6)), Some(350));
        assert_eq!(b.true_balance(&pk(1), &pk(7)), None);
        assert_eq!(b.true_balance(&pk(1), &pk(99)), None);
        assert_eq!(b.top_holders(&pk(1), 2), vec![(pk(6), 350), (pk(4), 300)]);
        // a later post replaces the account's balance
        b.post(&tb(1, 4, 40, 10), 13);
        assert_eq!(b.top_holders(&pk(1), 8), vec![(pk(6), 350), (pk(5), 300), (pk(4), 10)]);
        // a transfer moves tokens
        b.transfer(&pk(1), Some((pk(5), pk(50))), Some((pk(8), pk(80))), 120, 14);
        assert_eq!((b.true_balance(&pk(1), &pk(5)), b.true_balance(&pk(1), &pk(8))), (Some(180), Some(120)));
        // an RPC snapshot: owners not updated after it take its holdings (absent = 0); a later post replaces the snapshot's holding
        b.post(&tb(1, 9, 90, 77), 20);
        b.snapshot(pk(1), pk(99), &[(pk(6), 500), (pk(4), 1), (pk(99), 5), (pk(9), 3)], 19, 1);
        assert_eq!(b.true_balance(&pk(1), &pk(6)), Some(500));
        assert_eq!(b.true_balance(&pk(1), &pk(5)), None, "absent from the snapshot: gone");
        assert_eq!(b.true_balance(&pk(1), &pk(9)), Some(77), "updated after the snapshot: kept");
        b.post(&tb(1, 6, 60, 450), 21);
        assert_eq!(b.true_balance(&pk(1), &pk(6)), Some(450), "the post replaces the snapshot's pseudo account");
        assert_eq!(b.snap(&pk(1)), Some((19, 1)));
        // an untracked mint is tracked from its snapshot
        b.snapshot(pk(2), pk(99), &[(pk(3), 10)], 19, 1);
        assert_eq!(b.top_holders(&pk(2), 3), vec![(pk(3), 10)]);
        b.retire(20 + TB_IDLE_SLOTS, |m| *m == pk(1));
        // idle tokens retire unless kept
        assert_eq!(b.retire(21 + TB_IDLE_SLOTS, |_| false), 0);
        assert_eq!(b.retire(22 + TB_IDLE_SLOTS, |m| *m == pk(1)), 0);
        assert_eq!(b.retire(22 + TB_IDLE_SLOTS, |_| false), 1);
        assert!(!b.tracked(&pk(1)));
    }
}
