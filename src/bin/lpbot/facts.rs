// What the accounts of a side pool and its coin say, read minutes before any money goes in and again at a restart. Pure: bytes in.
use crate::bot::Facts;
use crate::eyes::Last;
use crate::ix::{self, Pool};
use crate::plan::St;
use arbx::gd::{self, PUMPSWAP, WSOL};
use arbx::pda::{ata, TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::Pk;

/// THE PROGRAMS THIS VERSION WAS TESTED WITH (BUILD.md): name, the account that holds the code, the slot of its last deploy. A new deploy = other
/// code = no new deposit until the tests ran again with it. An open deposit is left all the same
pub const TESTED: [(&str, &str, u64); 2] = [("PumpSwap", "6naEzKeUuFh1Jeeu51NXQgr5qkXgXtc9WKNct4xynVJc", 477_469_907), ("PumpSwap's fee program", "75Uu23mqWBb8LM8vDppqC1mQAnCcBuLXhVaDezVMQLRw", 471_854_409)];
pub fn program_keys() -> Vec<Pk> { TESTED.iter().map(|t| arbx::tx::pk(t.1)).collect() }
/// how `programs` says that a program is another one now: an open deposit leaves too (what the new code does with it nobody has tested)
pub const REPLACED: &str = "was replaced at slot";
/// the first bytes of those accounts -> what speaks against a new deposit
pub fn programs(a: &[Acc]) -> Vec<String> {
    TESTED.iter().enumerate().filter_map(|(i, (name, _, slot))| match a.get(i).and_then(|a| a.as_ref()).filter(|(_, d)| d.len() >= 12 && d[0] == 3).map(|(_, d)| u64_at(d, 4)) {
        Some(s) if s == *slot => None,
        // an older one than the tested: this node hangs far behind, nobody has replaced anything
        Some(s) if s < *slot => Some(format!("{name} on this node is the one of slot {s}, older than the tested one of slot {slot}")),
        Some(s) => Some(format!("{name} {REPLACED} {s}: this version was tested with the one of slot {slot}")),
        None => Some(format!("the deploy slot of {name} cannot be read")),
    }).collect()
}

/// PumpSwap's own switches (create a pool, deposit, withdraw, buy, sell): one that is off
fn switched_off(config: &[u8]) -> Option<String> { config.get(56).filter(|f| **f & 0b11110 != 0).map(|f| format!("PumpSwap has switched off a part of itself (flags {f:#07b})")) }
/// the same from the first bytes of its configuration account
pub fn switches(a: &Acc) -> Option<String> { a.as_ref().and_then(|(_, d)| switched_off(d)) }

/// an account as read: owner and data (None: it does not exist)
pub type Acc = Option<(Pk, Vec<u8>)>;
fn key(d: &[u8], o: usize) -> Pk { d.get(o..o + 32).and_then(|x| x.try_into().ok()).unwrap_or([0; 32]) }
fn u64_at(d: &[u8], o: usize) -> u64 { d.get(o..o + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap())) }

/// the keys to read for a new side pool, in the order `judge` wants them: 0 the coin, 1 the side pool, 2 the normal pool, 3 PumpSwap's
/// configuration, 4..12 and 12..20 the buy-back accounts for the coin and for SOL, 20..22 the side pool's two vaults, 22..24 the normal pool's,
/// 24 and 25 the two provider-token mints
#[allow(dead_code)]
pub fn keys(pool: &Pk, coin: &Pk) -> Vec<Pk> { keys_of(pool, coin, &ix::buybacks()) }
/// the same with the buy-back wallets of the day
pub fn keys_of(pool: &Pk, coin: &Pk, bb: &[Pk; 8]) -> Vec<Pk> {
    let (side, normal) = (Pool::side(*pool, *coin), Pool::normal(*coin));
    let mut v = vec![*coin, *pool, normal.pool, *gd::GLOBAL_CONFIG];
    v.extend(bb.iter().map(|b| ata(b, coin, &TOKEN_2022)));
    v.extend(bb.iter().map(|b| ata(b, &WSOL, &TOKEN_PROGRAM)));
    v.extend([side.base_vault, side.quote_vault, normal.base_vault, normal.quote_vault, side.lp_mint, normal.lp_mint]);
    v
}
pub const N_KEYS: usize = 26;
/// THE EIGHT BUY-BACK WALLETS from PumpSwap's configuration account (byte 643, behind the seven reserved fee wallets and the cashback switch). A sale
/// that names another wallet fails (error 6053). None: this is not the account, or it is shorter than it was
pub fn buybacks(config: &Acc) -> Option<[Pk; 8]> {
    let (owner, d) = config.as_ref()?;
    if *owner != *PUMPSWAP || d.len() < 643 + 256 || d[..8] != [149, 8, 156, 202, 160, 252, 176, 217] { return None; }
    let v: [Pk; 8] = std::array::from_fn(|i| key(d, 643 + 32 * i));
    v.iter().any(|k| *k != [0; 32]).then_some(v)
}
/// THE NORMAL POOL MUST HOLD THIS MUCH SOL ON THE CHAIN (rule B's own number, `Cfg::ref_min`)
pub const NORMAL_MIN: f64 = 2000.0;
#[derive(Clone, Debug, PartialEq)]
pub struct PoolAcc { pub index: u16, pub creator: Pk, pub base: Pk, pub quote: Pk, pub lp_mint: Pk, pub base_vault: Pk, pub quote_vault: Pk, pub sup: u64, pub mayhem: bool, pub cashback: bool, pub virt: i64, pub creator_bps: u64 }
pub fn pool(a: &Acc) -> Option<PoolAcc> {
    let (owner, d) = a.as_ref()?;
    if *owner != *PUMPSWAP || d.len() < 245 || d[..8] != [241, 154, 109, 4, 17, 177, 109, 188] { return None; }
    let virt = d.get(245..261).map_or(0, |x| i128::from_le_bytes(x.try_into().unwrap()));
    Some(PoolAcc { index: u16::from_le_bytes([d[9], d[10]]), creator: key(d, 11), base: key(d, 43), quote: key(d, 75), lp_mint: key(d, 107), base_vault: key(d, 139), quote_vault: key(d, 171), sup: u64_at(d, 203), mayhem: d[243] != 0, cashback: d[244] != 0, virt: virt.clamp(i64::MIN as i128, i64::MAX as i128) as i64, creator_bps: u64_at(d, 261) })
}
/// a pump.fun coin with nothing in it that could hold our coins back: Token-2022, no freeze authority, no mint authority, no extension but its name
pub fn coin(a: &Acc) -> Vec<String> {
    let mut no = Vec::new();
    let Some((owner, d)) = a else { return vec!["the coin's mint was not found".into()] };
    if *owner != *TOKEN_2022 { no.push("the coin is not a Token-2022 coin".into()); }
    if d.len() < 82 { no.push("the coin's mint is too short".into()); return no; }
    if d[0] != 0 { no.push("the coin can still be minted".into()); }
    if d[45] != 1 { no.push("the coin's mint was never set up".into()); }
    if d[46] != 0 { no.push("the coin has a freeze authority".into()); }
    let mut o = 166;
    while d.len() > 166 && o + 4 <= d.len() {
        let (t, l) = (u16::from_le_bytes([d[o], d[o + 1]]), u16::from_le_bytes([d[o + 2], d[o + 3]]) as usize);
        if t == 0 { break; }
        if t != 18 && t != 19 { no.push(format!("the coin has Token-2022 extension {t}")); }
        o += 4 + l;
    }
    no
}
/// a pool's vault: a usable token account of this mint that belongs to the pool
fn vault(a: &Acc, mint: &Pk, prog: &Pk, pool: &Pk) -> bool { a.as_ref().is_some_and(|(o, d)| o == prog && d.len() >= 165 && key(d, 0) == *mint && key(d, 32) == *pool && d[108] == 1) }
/// a pool's provider-token mint: only the pool itself can make more of them
fn lp_mint_ok(a: &Acc, pool: &Pk) -> bool { a.as_ref().is_some_and(|(o, d)| *o == *TOKEN_2022 && d.len() >= 82 && d[0] == 1 && key(d, 4) == *pool) }
/// IS THERE A REAL NORMAL POOL? Its address follows from the coin alone, and only pump.fun's own program can open a pool there: an account of
/// PumpSwap at that address, with the right coin, vaults and provider token and with 2,000 SOL in it is the proof. Anything less is a refusal
fn normal(c: &Pk, a: &[Acc], no: &mut Vec<String>) -> Option<St> {
    let want = Pool::normal(*c);
    if a[2].is_none() { no.push("the coin has no normal pool on the chain".into()); return None; }
    let Some(p) = pool(&a[2]) else { no.push("the coin's normal pool cannot be read".into()); return None };
    if p.cashback { no.push("a cashback coin: the trade instruction we use is refused there".into()); }
    if p.base != *c || p.quote != *WSOL { no.push("the normal pool is not coin / SOL".into()); return None; }
    if p.index != 0 || p.creator != gd::pool_authority(c) { no.push("the normal pool was not opened by pump.fun".into()); }
    if (p.lp_mint, p.base_vault, p.quote_vault) != (want.lp_mint, want.base_vault, want.quote_vault) { no.push("the normal pool's accounts are not the usual ones".into()); }
    if p.creator_bps > 100 { no.push(format!("the coin's creator takes {} bps in the normal pool", p.creator_bps)); }
    if !vault(&a[22], c, &TOKEN_2022, &want.pool) || !vault(&a[23], &WSOL, &TOKEN_PROGRAM, &want.pool) { no.push("the normal pool's vaults are missing or not its own".into()); return None; }
    if !lp_mint_ok(&a[25], &want.pool) { no.push("the normal pool's provider token is not the usual one".into()); }
    let s = state(&p, &a[22], &a[23], (20, 5, 5))?;
    let sol = s.eff() as f64 / 1e9;
    if sol < NORMAL_MIN { no.push(format!("the normal pool holds {sol:.0} SOL on the chain (under {NORMAL_MIN:.0})")); }
    if s.base == 0 { no.push("the normal pool holds no coins".into()); return None; }
    Some(s)
}
/// `a` in the order of `keys`
#[cfg(test)]
#[allow(dead_code)]
pub fn judge(pk: &Pk, c: &Pk, a: &[Acc]) -> Facts { judge_at(pk, c, a, 0) }
#[allow(dead_code)]
pub fn judge_at(pk: &Pk, c: &Pk, a: &[Acc], slot: u64) -> Facts { judge_of(pk, c, a, slot, &ix::buybacks()) }
/// `bb`: the buy-back wallets `a` was asked for with
pub fn judge_of(pk: &Pk, c: &Pk, a: &[Acc], slot: u64, bb: &[Pk; 8]) -> Facts {
    if a.len() != N_KEYS { return Facts { no: vec!["accounts missing in the answer".into()], ..Default::default() }; }
    let mut no = coin(&a[0]);
    let want = Pool::side(*pk, *c);
    let mut side = None;
    match pool(&a[1]) { None => no.push("the side pool's account cannot be read".into()), Some(p) => {
        if (p.base, p.quote, p.lp_mint, p.base_vault, p.quote_vault) != (want.base, want.quote, want.lp_mint, want.base_vault, want.quote_vault) { no.push("the side pool's accounts are not the usual ones".into()); }
        if p.cashback || p.mayhem { no.push("the side pool is a cashback / mayhem pool".into()); }
        if !vault(&a[20], &WSOL, &TOKEN_PROGRAM, pk) || !vault(&a[21], c, &TOKEN_2022, pk) { no.push("the side pool's vaults are missing or not its own".into()); }
        else if !lp_mint_ok(&a[24], pk) { no.push("the side pool's provider token is not the usual one".into()); }
        else { side = state(&p, &a[20], &a[21], (25, 5, 0)); }
    } }
    let norm = normal(c, a, &mut no).map(|s| Last { slot, base: s.base, quote: s.quote, virt: s.virt, lp: s.lp, proto: s.proto, cr: s.cr, ..Default::default() });
    // disable flags: create pool, deposit, withdraw, buy, sell
    match &a[3] { Some((_, d)) if d.len() > 56 => no.extend(switched_off(d)), _ => no.push("PumpSwap's configuration cannot be read".into()) }
    let have = |r: std::ops::Range<usize>| r.clone().find(|i| a[*i].is_some()).map(|i| i - r.start);
    // other wallets than the ones asked for: the bot takes the new list and asks again
    let list = buybacks(&a[3]);
    if list.is_some_and(|l| l != *bb) { no.push("PumpSwap's buy-back wallets were changed: the accounts must be read again".into()); return Facts { no, bb: list, bb_side: None, bb_norm: None, side, norm }; }
    let bb_norm = have(12..20);
    if bb_norm.is_none() { no.push("no buy-back account for SOL found".into()); }
    Facts { no, bb: list, bb_side: have(4..12), bb_norm, side, norm }
}
/// a pool's state from its account and its two vaults
pub fn state(p: &PoolAcc, base_vault: &Acc, quote_vault: &Acc, fees: (u64, u64, u64)) -> Option<St> {
    let amt = |a: &Acc| a.as_ref().filter(|(_, d)| d.len() >= 72).map(|(_, d)| u64_at(d, 64));
    Some(St { base: amt(base_vault)?, quote: amt(quote_vault)?, virt: p.virt, lp: fees.0, proto: fees.1, cr: fees.2, sup: p.sup })
}
