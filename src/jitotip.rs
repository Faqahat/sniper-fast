//! dip96: ONE TRANSFER TO A JITO TIP ACCOUNT as the LAST instruction of a pre-sent try, next to the lane's own tip.
//!
//! WHY (LANDING2 + the lead's own check on 90 whole blocks, 24 Dec 2026): Harmonic orders a block by (priority fee + Jito tip) / CU limit, and it
//! counts the tip of a transaction that then FAILS and never pays it. So a tip moves every try up and is paid by a fill only.
//!
//! THE EXPENSIVE MISTAKE would be a transaction that SUCCEEDS without a buy: it would pay the tip every time. So the tip is not put on by the
//! window's name but refused by the finished instruction list: `can_tip` lets it on only if the list can succeed in no other way than by a buy:
//!   * a guard (slot deadline) stands first after the compute budget,
//!   * our token account for the mint is created with the NON-idempotent create (a second try after our own fill fails there),
//!   * exactly ONE pump instruction: the buy, for that mint and wallet, spending something, with a minimum of at least 1 token and not the
//!     probe's impossible one: pump answers "ok" only when at least that many tokens were bought.
//! All of them come BEFORE the tip, so an error in any of them undoes it. Everything else (a set-up transaction, a lock-only probe, a close, a sell,
//! a probe, a lean try) is refused with a reason the engine counts.
use crate::build::{self, Ix};
use crate::pda;
use crate::sendplan::{MAX_TIP, MIN_TIP};
use crate::snipe_build as sb;
use crate::tx::Pk;
use std::sync::LazyLock;

/// Jito's eight tip accounts, in the order of build.rs
pub static ACCOUNTS: LazyLock<[Pk; 8]> = LazyLock::new(|| build::arbx_v3::JITO_TIP_ACCOUNTS.map(crate::tx::pk));
/// the k-th try's account (every account in its turn: no lock is asked for by all tries)
#[inline]
pub fn account(k: u64) -> Pk { ACCOUNTS[(k % 8) as usize] }

pub const NO_BUY: &str = "no_buy";
pub const TWO_PUMP: &str = "two_pump";
pub const NOT_BUY: &str = "not_a_buy";
pub const NO_MIN: &str = "no_min_out";
pub const PROBE: &str = "probe_min_out";
pub const NO_CREATE: &str = "no_create";
pub const NO_GUARD: &str = "no_guard";
pub const BAD_AMOUNT: &str = "bad_amount";

/// can this list succeed ONLY by a buy? Err: why not
pub fn can_tip(ixs: &[Ix], user: &Pk) -> Result<(), &'static str> {
    let mut buy = None;
    for (i, x) in ixs.iter().enumerate() { if x.program == *crate::snipe::PUMP { if buy.is_some() { return Err(TWO_PUMP); } buy = Some(i); } }
    let b = buy.ok_or(NO_BUY)?;
    let x = &ixs[b];
    if x.data.len() < 24 || x.data[..8] != sb::BUY_EXACT_QUOTE_IN_V3_DISC || x.accounts.len() < 17 || x.accounts[8].key != *user { return Err(NOT_BUY); }
    let u = |i: usize| u64::from_le_bytes(x.data[i..i + 8].try_into().unwrap());
    match (u(8), u(16)) { (0, _) | (_, 0) => return Err(NO_MIN), (_, u64::MAX) => return Err(PROBE), _ => {} }
    let mint = x.accounts[1].key;
    // the create: [payer, account, owner, mint, ..], data empty or 0 = "Create" (1 = the idempotent one: it does not fail when the account is there)
    let c = ixs[..b].iter().position(|c| c.program == *pda::ATA_PROGRAM && (c.data.is_empty() || c.data[..] == [0]) && c.accounts.len() >= 4
        && c.accounts[1].key == x.accounts[9].key && c.accounts[2].key == *user && c.accounts[3].key == mint).ok_or(NO_CREATE)?;
    let own = |p: &Pk| *p == crate::tx::COMPUTE_BUDGET || *p == *pda::ATA_PROGRAM || *p == *pda::SYSTEM_PROGRAM || *p == *pda::TOKEN_PROGRAM || *p == *pda::TOKEN_2022;
    if !ixs[..c].iter().any(|g| !own(&g.program) && !g.data.is_empty()) { return Err(NO_GUARD); }
    Ok(())
}

/// the tip as the LAST instruction, if `can_tip`. Err: why not (the list is unchanged)
pub fn add(ixs: &mut Vec<Ix>, user: Pk, to: Pk, lamports: u64) -> Result<(), &'static str> {
    if !(MIN_TIP..=MAX_TIP).contains(&lamports) || !ACCOUNTS.contains(&to) { return Err(BAD_AMOUNT); }
    can_tip(ixs, &user)?;
    ixs.push(build::transfer_ix(user, to, lamports));
    Ok(())
}

/// the CU the token account's creation needs above the best case: 1,500 for each address the program tries before the right one
pub const CU_PER_STEP: u32 = 1_500;
pub fn ata_steps(user: &Pk, mint: &Pk) -> u32 { 255 - pda::find_program_address(&[user, &*pda::TOKEN_2022, mint], &pda::ATA_PROGRAM).1 as u32 }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presend_lean as plean;
    use crate::presend_live as pl;
    const U: Pk = [7; 32];
    const M: Pk = [9; 32];
    fn l() -> crate::snipe::Launch { sb::launch_from_target(M, [0xC1; 32]) }
    fn guard() -> Ix { let mut d = vec![15, 0, 0]; d.extend(5u64.to_le_bytes()); d.push(5); Ix { program: *plean::LIGHTHOUSE, accounts: vec![], data: d } }
    fn lane() -> Option<(Pk, u64)> { Some(([0x55; 32], 1_000_000)) }
    fn try_(spend: u64, min: u64) -> Vec<Ix> { pl::attempt_ixs(U, &l(), spend, min, 110_000, 1_000, guard(), lane()).0 }
    fn no(mut v: Vec<Ix>, why: &str) { let n = v.clone(); assert_eq!(add(&mut v, U, account(3), 150_000), Err(why)); assert_eq!(format!("{v:?}"), format!("{n:?}")); }

    #[test]
    fn jitotip_only_on_a_buy() {
        // the normal try: the tip is one more transfer at the very end, everything before it unchanged
        let mut v = try_(490_000_000, 12_345);
        let n = v.clone();
        assert_eq!(add(&mut v, U, account(3), 150_000), Ok(()));
        assert_eq!((v.len(), format!("{:?}", &v[..n.len()])), (n.len() + 1, format!("{n:?}")));
        let t = v.last().unwrap();
        assert_eq!((t.program, t.accounts[0].key, t.accounts[1].key, &t.data[4..12]), (*pda::SYSTEM_PROGRAM, U, crate::tx::pk("ADaUMid9yfUytqMBgopwjb2DTLSokTSzL1zt6iGPaS49"), &150_000u64.to_le_bytes()[..]));
        // also behind a loaded-data limit
        let mut v = n.clone(); v.push(build::loaded_data_limit_ix(16 << 20));
        assert!(add(&mut v, U, account(0), 1_000_000).is_ok() && v.last().unwrap().program == *pda::SYSTEM_PROGRAM);
        // THE SHAPES THAT CAN SUCCEED WITHOUT A BUY, and the ones that never can
        no(plean::setup_tx_ixs(U, M, 1_000, guard(), lane()), NO_BUY);                                                     // the lean profile's set-up
        no(vec![build::cu_limit_ix(1_000), build::transfer_ix(U, U, 0)], NO_BUY);                                          // a lock-only probe
        no(sb::sell_message_ixs(U, &l(), 5, 1, 90_000, 1_000, true), NOT_BUY);                                             // a sell
        no(try_(490_000_000, u64::MAX), PROBE);                                                                            // the min_out probe
        no(try_(490_000_000, 0), NO_MIN); no(try_(0, 5), NO_MIN);                                                          // no minimum / nothing to spend
        no(plean::lean_attempt_ixs(U, &l(), 1, 1, 60_000, 1, guard(), None, lane(), None).0, NO_CREATE);                   // a lean try
        no(Vec::new(), NO_BUY);
        // damage, one thing at a time: the idempotent create; no create; the create for another mint / owner; behind the buy; no guard; two buys
        let mut v = n.clone(); v[3].data = vec![1]; no(v, NO_CREATE);
        let mut v = n.clone(); v.remove(3); no(v, NO_CREATE);
        let mut v = n.clone(); v[3] = pl::create_ata_ix(U, U, [8; 32], *pda::TOKEN_2022); no(v, NO_CREATE);
        let mut v = n.clone(); v[3] = pl::create_ata_ix(U, [8; 32], M, *pda::TOKEN_2022); no(v, NO_CREATE);
        let mut v = n.clone(); let c = v.remove(3); v.push(c); no(v, NO_CREATE);
        let mut v = n.clone(); v.remove(2); no(v, NO_GUARD);
        let mut v = n.clone(); let b = v[5].clone(); v.push(b); no(v, TWO_PUMP);
        let mut v = n.clone(); v[5].accounts[8].key = [8; 32]; no(v, NOT_BUY);
        let mut v = n.clone(); v[5].data[0] ^= 1; no(v, NOT_BUY);
        // the amount and the account
        for (to, x) in [(account(0), 999u64), (account(0), MAX_TIP + 1), (account(0), 0), ([0x55; 32], 150_000)] { let mut v = n.clone(); assert_eq!(add(&mut v, U, to, x), Err(BAD_AMOUNT)); assert_eq!(v.len(), n.len()); }
        // dip100: the hard limit is 2,500,000 lamports
        assert_eq!(MAX_TIP, 2_500_000);
        let mut v = n.clone(); assert!(add(&mut v, U, account(0), MAX_TIP).is_ok() && v.len() == n.len() + 1);
        assert_eq!((0..16).map(account).collect::<std::collections::HashSet<_>>().len(), 8);
    }

    #[test]
    fn jitotip_steps_of_the_token_account() {
        for i in 0..50u8 { let m = [i; 32]; let s = ata_steps(&U, &m); assert!(s < 40); assert_eq!(pda::ata(&U, &m, &pda::TOKEN_2022), pda::find_program_address(&[&U, &*pda::TOKEN_2022, &m], &pda::ATA_PROGRAM).0); }
    }
}
