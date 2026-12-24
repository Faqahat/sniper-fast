// The PumpSwap instructions LPBOT can build, and only these: the two one-way swaps, the deposit, the withdrawal. No instruction that opens a
// pool, launches a coin or trades back and forth exists in this program.
// Source: the public interface file pump_amm.json + PUMP_SWAP_TRADE_V2.md; checked against 13 real transactions account by account and byte by
// byte (tests below, testdata/rawtx.json).
use arbx::build::{Ix, Meta};
use arbx::gd::{self, EVENT_AUTHORITY, FEE_CONFIG, GLOBAL_CONFIG, PUMPSWAP, WSOL};
use arbx::pda::{ata, find_program_address, SYSTEM_PROGRAM, TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::{pk, Pk};

pub const D_DEPOSIT: [u8; 8] = [0xf2, 0x23, 0xc6, 0x89, 0x52, 0xe1, 0xf2, 0xb6];
pub const D_WITHDRAW: [u8; 8] = [0xb7, 0x12, 0x46, 0x9c, 0x94, 0x6d, 0xa1, 0x22];
pub const D_SELL_V2: [u8; 8] = [0x5d, 0xf6, 0x82, 0x3c, 0xe7, 0xe9, 0x40, 0xb2];

fn w(key: Pk) -> Meta { Meta { key, signer: false, writable: true } }
fn r(key: Pk) -> Meta { Meta { key, signer: false, writable: false } }
fn s(key: Pk) -> Meta { Meta { key, signer: true, writable: true } }

/// a pool's accounts, all derived
#[derive(Clone, Debug, PartialEq)]
pub struct Pool { pub pool: Pk, pub base: Pk, pub quote: Pk, pub base_prog: Pk, pub quote_prog: Pk, pub base_vault: Pk, pub quote_vault: Pk, pub lp_mint: Pk }
impl Pool {
    pub fn new(pool: Pk, base: Pk, quote: Pk, base_prog: Pk, quote_prog: Pk) -> Pool {
        Pool { pool, base, quote, base_prog, quote_prog, base_vault: ata(&pool, &base, &base_prog), quote_vault: ata(&pool, &quote, &quote_prog), lp_mint: lp_mint(&pool) }
    }
    /// the operator's side pool: base = wSOL, quote = the coin (Token-2022, as every pump.fun coin of today)
    pub fn side(pool: Pk, coin: Pk) -> Pool { Pool::new(pool, *WSOL, coin, *TOKEN_PROGRAM, *TOKEN_2022) }
    /// the coin's normal pool: base = the coin, quote = wSOL
    pub fn normal(coin: Pk) -> Pool { Pool::new(gd::canonical_pool(&coin), coin, *WSOL, *TOKEN_2022, *TOKEN_PROGRAM) }
}
pub fn lp_mint(pool: &Pk) -> Pk { find_program_address(&[b"pool_lp_mint", pool], &PUMPSWAP).0 }
/// a pool's own address from what its creation says (tests)
#[cfg(test)]
pub fn pool_pda(index: u16, creator: &Pk, base: &Pk, quote: &Pk) -> Pk { find_program_address(&[b"pool", &index.to_le_bytes(), creator, base, quote], &PUMPSWAP).0 }

/// the wallet's token accounts
#[derive(Clone, Debug, PartialEq)]
pub struct Mine { pub user: Pk, pub wsol: Pk, pub coin: Pk, pub lp: Pk, pub uva: Pk }
impl Mine { pub fn new(user: Pk, coin: Pk, side: &Pool) -> Mine { Mine { user, wsol: ata(&user, &WSOL, &TOKEN_PROGRAM), coin: ata(&user, &coin, &TOKEN_2022), lp: ata(&user, &side.lp_mint, &TOKEN_2022), uva: gd::uva(&user) } } }

/// the buy-back wallets PumpSwap takes in a trade (any of the eight; its account for the quote mint must exist): the ones of December 2026. The list
/// stands in PumpSwap's configuration account and can be changed there without a new program: the bot goes by the account (`facts::buybacks`,
/// `Bot::bb`), this list is only for the time before the first reading
pub fn buyback(i: usize) -> Pk { pk(gd::BUYBACK_RECIPIENTS[i % 8]) }
pub fn buybacks() -> [Pk; 8] { std::array::from_fn(buyback) }

fn data(d: [u8; 8], v: &[u64]) -> Vec<u8> { let mut o = d.to_vec(); for x in v { o.extend(x.to_le_bytes()); } o }
fn of(p: &Pool, user: &Pk, mint: &Pk, prog: &Pk) -> Pk { let _ = p; ata(user, mint, prog) }

/// `sell_v2(base_amount_in, min_quote_amount_out)`: base in, quote out. In the side pool this BUYS the coin, in the normal pool it SELLS it
pub fn sell_v2(p: &Pool, user: Pk, buyback: Pk, base_in: u64, min_quote: u64) -> Ix {
    Ix { program: *PUMPSWAP, accounts: vec![w(p.pool), s(user), r(*GLOBAL_CONFIG), r(p.base), r(p.quote), w(of(p, &user, &p.base, &p.base_prog)), w(of(p, &user, &p.quote, &p.quote_prog)), w(p.base_vault), w(p.quote_vault),
        r(p.base_prog), r(p.quote_prog), r(*SYSTEM_PROGRAM), w(gd::uva(&user)), r(*FEE_CONFIG), w(ata(&buyback, &p.quote, &p.quote_prog)), r(*EVENT_AUTHORITY), r(*PUMPSWAP)], data: data(D_SELL_V2, &[base_in, min_quote]) }
}
fn lp_accounts(p: &Pool, user: Pk) -> Vec<Meta> {
    vec![w(p.pool), r(*GLOBAL_CONFIG), s(user), r(p.base), r(p.quote), w(p.lp_mint), w(of(p, &user, &p.base, &p.base_prog)), w(of(p, &user, &p.quote, &p.quote_prog)), w(ata(&user, &p.lp_mint, &TOKEN_2022)), w(p.base_vault), w(p.quote_vault),
        r(*TOKEN_PROGRAM), r(*TOKEN_2022), r(*EVENT_AUTHORITY), r(*PUMPSWAP)]
}
/// `deposit(lp_token_amount_out, max_base_amount_in, max_quote_amount_in)`
pub fn deposit(p: &Pool, user: Pk, lp: u64, max_base: u64, max_quote: u64) -> Ix { Ix { program: *PUMPSWAP, accounts: lp_accounts(p, user), data: data(D_DEPOSIT, &[lp, max_base, max_quote]) } }
/// `withdraw(lp_token_amount_in, min_base_amount_out, min_quote_amount_out)`
pub fn withdraw(p: &Pool, user: Pk, lp: u64, min_base: u64, min_quote: u64) -> Ix { Ix { program: *PUMPSWAP, accounts: lp_accounts(p, user), data: data(D_WITHDRAW, &[lp, min_base, min_quote]) } }

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    /// EVERY deposit, withdrawal and sell_v2 of 15 real transactions (six deposits and six withdrawals of strangers, three operators' withdrawals;
    /// fetched from the public node on 24 Dec) rebuilt by the functions above: the same accounts in the same order, the same data, byte for byte
    #[test]
    fn lp_instructions_byte_for_byte_against_real_transactions() {
        let v: Vec<serde_json::Value> = serde_json::from_str(include_str!("testdata/rawtx.json")).unwrap();
        let (mut nd, mut nw, mut ns, mut own, mut usual, mut skipped) = (0, 0, 0, 0, 0, Vec::new());
        for x in &v {
            let raw = base64::engine::general_purpose::STANDARD.decode(x["tx"].as_str().unwrap()).unwrap();
            let (t, n) = arbx::tx::parse_wire(&raw).unwrap();
            assert_eq!(n, raw.len());
            let l = |k: &str| x[k].as_array().unwrap().iter().map(|s| pk(s.as_str().unwrap())).collect::<Vec<_>>();
            let keys: Vec<Pk> = t.keys.iter().copied().chain(l("loaded_w")).chain(l("loaded_r")).collect();
            let nw_loaded = l("loaded_w").len();
            let (st, sg) = (t.keys.len(), t.num_signers as usize);
            let writable = |i: usize| if i < sg { i < sg - t.num_ro_signed as usize } else if i < st { i < st - t.num_ro_unsigned as usize } else { i < st + nw_loaded };
            for i in &t.ixs {
                if keys[i.program as usize] != *PUMPSWAP { continue; }
                let a: Vec<Pk> = i.accounts.iter().map(|k| keys[*k as usize]).collect();
                let arg = |k: usize| u64::from_le_bytes(i.data[8 + 8 * k..16 + 8 * k].try_into().unwrap());
                let d: [u8; 8] = i.data[..8].try_into().unwrap();
                let ours = if d == D_DEPOSIT || d == D_WITHDRAW {
                    let p = Pool::side(a[0], a[4]);
                    assert_eq!(a[3], *WSOL);
                    if d == D_DEPOSIT { nd += 1; deposit(&p, a[2], arg(0), arg(1), arg(2)) } else { nw += 1; withdraw(&p, a[2], arg(0), arg(1), arg(2)) }
                } else if d == D_SELL_V2 {
                    ns += 1;
                    let p = Pool::new(a[0], a[3], a[4], a[9], a[10]);
                    // the coin's normal pool is pump.fun's own, derived from the coin alone
                    if a[4] == *WSOL { assert_eq!(p, Pool::normal(a[3])); } else { assert_eq!(p, Pool::side(a[0], a[4])); }
                    let b = (0..8).map(buyback).find(|b| ata(b, &a[4], &a[10]) == a[14]).expect("one of the eight buy-back wallets");
                    sell_v2(&p, a[1], b, arg(0), arg(1))
                } else { skipped.push(d); continue };
                // a stranger may keep his tokens in accounts of his own making: only the usual ones can be derived. Everything else must be the same
                let mut ours = ours;
                let mine: &[usize] = if d == D_SELL_V2 { &[5, 6] } else { &[6, 7, 8] };
                for k in mine { if ours.accounts[*k].key != a[*k] { own += 1; ours.accounts[*k].key = a[*k]; } else { usual += 1; } }
                assert_eq!(ours.data, i.data, "{}", x["sig"]);
                assert_eq!(ours.accounts.iter().map(|m| m.key).collect::<Vec<_>>(), a, "{}", x["sig"]);
                for (m, k) in ours.accounts.iter().zip(&i.accounts) { assert!(!m.writable || writable(*k as usize), "{}: account {k} is read-only in the real one", x["sig"]); assert_eq!(m.signer, (*k as usize) < sg); }
            }
        }
        println!("{nd} deposits, {nw} withdrawals, {ns} sell_v2 identical; other PumpSwap instructions not used here: {}; the users' token accounts: {usual} the usual (derived), {own} of their own making", skipped.len());
        assert!(nd >= 6 && nw >= 9 && ns >= 7 && usual > 3 * own);
    }
}
