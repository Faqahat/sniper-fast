// The amounts and the transactions: IN = wrap, buy the coin in the side pool, deposit, all in one transaction; OUT = withdraw + sell in the
// normal pool in one transaction, or withdraw alone with the sale right behind it. Pure: a transaction is only composed here.
use crate::ix::{self, Mine, Pool};
use arbx::build::{self, Ix};
use arbx::gd::WSOL;
use arbx::pda::{TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::Pk;

/// a pool as the maths needs it. `virt` < 0: fees of the program and the coin's creator that still lie in the vault; > 0: pump.fun's virtual SOL
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct St { pub base: u64, pub quote: u64, pub virt: i64, pub lp: u64, pub proto: u64, pub cr: u64, pub sup: u64 }
fn cdiv(a: u128, b: u128) -> u128 { a.div_ceil(b.max(1)) }
impl St {
    pub fn eff(&self) -> u64 { (self.quote as i128 + self.virt as i128).clamp(0, u64::MAX as i128) as u64 }
    /// sell_v2 of `x` base: (what the seller gets, the pool after it). The provider fee stays; the other fees wait in the vault (`virt`)
    pub fn sell(&self, x: u64) -> Option<(u64, St)> {
        if x == 0 || self.base == 0 { return None; }
        let q = self.eff() as u128 * x as u128 / (self.base as u128 + x as u128);
        let f = |b: u64| cdiv(q * b as u128, 10_000);
        let (lp, held) = (f(self.lp), f(self.proto) + f(self.cr));
        let out = q.checked_sub(lp + held).filter(|o| *o > 0)? as u64;
        if q - lp > self.quote as u128 { return None; }
        Some((out, St { base: self.base + x, quote: self.quote - out, virt: self.virt - held as i64, ..*self }))
    }
    /// what a deposit of `l` provider tokens takes
    pub fn need(&self, l: u64) -> (u64, u64) { let g = |r: u64| cdiv(l as u128 * r as u128, self.sup as u128) as u64; (g(self.base), g(self.eff())) }
    /// what `l` provider tokens pay out
    pub fn pays(&self, l: u64) -> (u64, u64) { let g = |r: u64| (l as u128 * r as u128 / self.sup.max(1) as u128) as u64; (g(self.base), g(self.eff())) }
    #[cfg(test)]
    pub fn deposit(&self, l: u64) -> St { let (b, q) = self.need(l); St { base: self.base + b, quote: self.quote + q, sup: self.sup + l, ..*self } }
    #[cfg(test)]
    pub fn withdraw(&self, l: u64) -> St { let (b, q) = self.pays(l); St { base: self.base - b, quote: self.quote - q, sup: self.sup - l, ..*self } }
    /// SOL per coin
    pub fn side_price(&self) -> f64 { let e = self.eff(); if e == 0 { 0.0 } else { self.base as f64 / 1e3 / e as f64 } }
}

/// the entry's amounts: of `a` lamports `x` buy the coin, the rest goes in with it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry { pub a: u64, pub x: u64, pub coins: u64, pub min_coins: u64, pub lp: u64, pub max_base: u64, pub max_quote: u64, pub base_in: u64, pub quote_in: u64 }
/// `slip_bps`: how much worse the purchase may get; `slack_bps`: how much less than the money allows is deposited, so that a pool which moved a
/// little in between still takes it (the rest comes back as SOL, a few coins stay and are sold at the exit)
pub fn entry(st: &St, a: u64, slip_bps: u64, slack_bps: u64) -> Option<Entry> {
    if st.sup == 0 || st.base == 0 || a < 1_000_000 || slip_bps >= 5_000 || slack_bps >= 5_000 { return None; }
    let short = |x: u64| -> Option<bool> { let (c, n) = st.sell(x)?; Some((a - x) as u128 * n.eff() as u128 > c as u128 * n.base as u128) };
    let (mut lo, mut hi) = (a / 4, a * 3 / 4);
    if !short(lo)? || short(hi)? { return None; }
    while hi - lo > 1 { let m = lo + (hi - lo) / 2; if short(m)? { lo = m; } else { hi = m; } }
    let x = hi;
    let (coins, n) = st.sell(x)?;
    let by = |have: u64, r: u64| have as u128 * n.sup as u128 / r.max(1) as u128;
    let lp = (by(a - x, n.base).min(by(coins, n.eff())) * (10_000 - slack_bps as u128) / 10_000) as u64;
    if lp == 0 { return None; }
    let (base_in, quote_in) = n.need(lp);
    Some(Entry { a, x, coins, min_coins: (coins as u128 * (10_000 - slip_bps as u128) / 10_000) as u64, lp, max_base: a - x, max_quote: coins, base_in, quote_in })
}

/// what a transaction pays besides its amounts
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pay { pub cu_limit: u32, pub cu_price: u64, pub tip: Option<(Pk, u64)> }
pub const CU_IN: u32 = 200_000;
pub const CU_OUT: u32 = 170_000;
pub const CU_WD: u32 = 90_000;
pub const CU_SELL: u32 = 110_000;
pub const CU_SWEEP: u32 = 20_000;

fn head(p: &Pay) -> Vec<Ix> { let mut v = vec![build::cu_limit_ix(p.cu_limit)]; if p.cu_price > 0 { v.push(build::cu_price_ix(p.cu_price)); } v }
fn tail(mut v: Vec<Ix>, me: &Mine, p: &Pay) -> Vec<Ix> { if let Some((to, l)) = p.tip { v.push(build::transfer_ix(me.user, to, l)); } v }
fn wsol_open(me: &Mine) -> Ix { build::create_ata_idempotent_ix(me.user, me.user, *WSOL, *TOKEN_PROGRAM) }
fn wsol_close(me: &Mine) -> Ix { build::close_account_ix(me.wsol, me.user, me.user, *TOKEN_PROGRAM) }

/// IN, all or nothing. `make_buyback`: also create the buy-back wallet's coin account (only when it was never seen: 0.00077 SOL of rent, gone)
pub fn enter_ixs(side: &Pool, me: &Mine, e: &Entry, buyback: Pk, make_buyback: bool, p: &Pay) -> Vec<Ix> {
    let mut v = head(p);
    v.push(wsol_open(me));
    v.push(build::transfer_ix(me.user, me.wsol, e.a));
    v.push(build::sync_native_ix(me.wsol));
    // NOT the idempotent kind: a second copy of an entry finds the provider-token account there and fails, so one deposit can never become two
    v.push(build::create_ata_idempotent_ix(me.user, me.user, side.quote, *TOKEN_2022));
    v.push(arbx::gd::create_ata_ix(me.user, me.user, side.lp_mint, *TOKEN_2022));
    if make_buyback { v.push(build::create_ata_idempotent_ix(me.user, buyback, side.quote, *TOKEN_2022)); }
    v.push(ix::sell_v2(side, me.user, buyback, e.x, e.min_coins));
    v.push(ix::deposit(side, me.user, e.lp, e.max_base, e.max_quote));
    v.push(wsol_close(me));
    tail(v, me, p)
}
/// OUT in one: `lp` = all our provider tokens, `coins` = the fixed amount the normal pool gets (the withdrawal must bring at least `need`),
/// `floor` = the least SOL for them
pub fn exit_ixs(side: &Pool, normal: &Pool, me: &Mine, lp: u64, need: u64, coins: u64, floor: u64, buyback: Pk, p: &Pay) -> Vec<Ix> {
    let mut v = head(p);
    v.push(wsol_open(me));
    v.push(ix::withdraw(side, me.user, lp, 1, need.max(1)));
    v.push(ix::sell_v2(normal, me.user, buyback, coins, floor));
    v.push(wsol_close(me));
    tail(v, me, p)
}
/// OUT, the withdrawal alone: it takes whatever the pool pays
pub fn withdraw_ixs(side: &Pool, me: &Mine, lp: u64, p: &Pay) -> Vec<Ix> {
    let mut v = head(p);
    v.push(wsol_open(me));
    v.push(build::create_ata_idempotent_ix(me.user, me.user, side.quote, *TOKEN_2022));
    v.push(ix::withdraw(side, me.user, lp, 1, 1));
    v.push(wsol_close(me));
    tail(v, me, p)
}
/// the coins into the normal pool
pub fn sell_ixs(normal: &Pool, me: &Mine, coins: u64, floor: u64, buyback: Pk, p: &Pay) -> Vec<Ix> {
    let mut v = head(p);
    v.push(wsol_open(me));
    v.push(ix::sell_v2(normal, me.user, buyback, coins, floor));
    v.push(wsol_close(me));
    tail(v, me, p)
}
/// AFTER everything is sold: the rent of the two emptied accounts comes back. Never part of a transaction that carries money: anybody can send
/// us one unit of a token, a close then fails, and with it everything it is packed with
pub fn sweep_ixs(me: &Mine, coin_too: bool, p: &Pay) -> Vec<Ix> {
    let mut v = head(p);
    v.push(build::close_account_ix(me.lp, me.user, me.user, *TOKEN_2022));
    if coin_too { v.push(build::close_account_ix(me.coin, me.user, me.user, *TOKEN_2022)); }
    tail(v, me, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn st() -> St { St { base: 1_031_000_000_000, quote: 900_000_000_000, virt: -2_000, lp: 25, proto: 5, cr: 0, sup: 960_000_000_000 } }
    #[test]
    fn lp_entry_amounts() {
        for a in [100_000_000u64, 1_000_000_000, 4_000_000_000, 25_000_000_000] {
            let e = entry(&st(), a, 100, 100).unwrap();
            let (c, n) = st().sell(e.x).unwrap();
            assert_eq!(c, e.coins);
            let (b, q) = n.need(e.lp);
            assert!(b <= e.max_base && q <= e.max_quote && b + e.x <= a);
            // about half goes into the coin, and at most 1.1 % of the money stays outside
            assert!((e.x as f64 / a as f64 - 0.5).abs() < 0.02, "{e:?}");
            assert!(e.max_base - b <= a / 80 && (e.max_quote - q) as f64 <= e.coins as f64 * 0.012, "{e:?}");
            // others buy 0.8 % of the pool before us: the same numbers still go through
            let (_, m) = st().sell(st().base / 125).unwrap();
            let (c2, n2) = m.sell(e.x).unwrap();
            let (b2, q2) = n2.need(e.lp);
            assert!(b2 <= e.max_base && q2 <= c2, "base {b2} of {} coins {q2} of {c2}", e.max_base);
        }
        assert!(entry(&St::default(), 1_000_000_000, 100, 100).is_none());
        assert!(entry(&st(), 1_000, 100, 100).is_none());
    }
    #[test]
    fn lp_shares_round_against_us() {
        let s = st();
        let l = 1_234_567_891;
        let (b, q) = s.need(l);
        let n = s.deposit(l);
        let (b2, q2) = n.pays(l);
        assert!(b2 <= b && q2 <= q && b - b2 <= 2 && q - q2 <= 2);
    }
    /// every transaction fits, with a tip and two budget instructions
    #[test]
    fn lp_transactions_fit() {
        let (coin, pool, user) = ([7u8; 32], [8u8; 32], [9u8; 32]);
        let (side, norm) = (Pool::side(pool, coin), Pool::normal(coin));
        let me = Mine::new(user, coin, &side);
        let e = entry(&st(), 1_000_000_000, 100, 100).unwrap();
        let p = Pay { cu_limit: 200_000, cu_price: 100_000, tip: Some(([5; 32], 1_000_000)) };
        let b = ix::buyback(0);
        let size = |v: &[Ix]| build::tx_bytes(&build::compile_v0(user, v, [1; 32], &[], &[]).unwrap());
        let s = [size(&enter_ixs(&side, &me, &e, b, false, &p)), size(&enter_ixs(&side, &me, &e, b, true, &p)), size(&exit_ixs(&side, &norm, &me, 5, 5, 5, 1, b, &p)), size(&withdraw_ixs(&side, &me, 5, &p)), size(&sell_ixs(&norm, &me, 5, 1, b, &p))];
        println!("bytes: in {} (with the buy-back account {}), out {} , withdrawal alone {}, sale alone {}", s[0], s[1], s[2], s[3], s[4]);
        assert!(s.iter().all(|x| *x <= build::MAX_TX_BYTES), "{s:?}");
    }
}
