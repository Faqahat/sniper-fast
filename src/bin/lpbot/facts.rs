// What the accounts of a side pool and its coin say, read minutes before any money goes in and again at a restart. Pure: bytes in.
use crate::bot::Facts;
use crate::ix::{self, Pool};
use crate::plan::St;
use arbx::gd::{self, PUMPSWAP, WSOL};
use arbx::pda::{ata, TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::Pk;

/// THE PROGRAMS THIS VERSION WAS TESTED WITH (BUILD.md): name, the account that holds the code, the slot of its last deploy. A new deploy = other
/// code = no new deposit until the tests ran again with it. An open deposit is left all the same
pub const TESTED: [(&str, &str, u64); 2] = [("PumpSwap", "6naEzKeUuFh1Jeeu51NXQgr5qkXgXtc9WKNct4xynVJc", 477_469_907), ("PumpSwap's fee program", "75Uu23mqWBb8LM8vDppqC1mQAnCcBuLXhVaDezVMQLRw", 471_854_409)];
pub fn program_keys() -> Vec<Pk> { TESTED.iter().map(|t| arbx::tx::pk(t.1)).collect() }
/// the first bytes of those accounts -> what speaks against a new deposit
pub fn programs(a: &[Acc]) -> Vec<String> {
    TESTED.iter().enumerate().filter_map(|(i, (name, _, slot))| match a.get(i).and_then(|a| a.as_ref()).filter(|(_, d)| d.len() >= 12 && d[0] == 3).map(|(_, d)| u64_at(d, 4)) {
        Some(s) if s == *slot => None,
        Some(s) => Some(format!("{name} was replaced at slot {s}: this version was tested with the one of slot {slot}")),
        None => Some(format!("the deploy slot of {name} cannot be read")),
    }).collect()
}

/// an account as read: owner and data (None: it does not exist)
pub type Acc = Option<(Pk, Vec<u8>)>;
fn key(d: &[u8], o: usize) -> Pk { d.get(o..o + 32).and_then(|x| x.try_into().ok()).unwrap_or([0; 32]) }
fn u64_at(d: &[u8], o: usize) -> u64 { d.get(o..o + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap())) }

/// the keys to read for a new side pool, in the order `judge` wants them
pub fn keys(pool: &Pk, coin: &Pk) -> Vec<Pk> {
    let mut v = vec![*coin, *pool, gd::canonical_pool(coin), *gd::GLOBAL_CONFIG];
    v.extend((0..8).map(|i| ata(&ix::buyback(i), coin, &TOKEN_2022)));
    v.extend((0..8).map(|i| ata(&ix::buyback(i), &WSOL, &TOKEN_PROGRAM)));
    v
}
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
pub fn judge(pk: &Pk, c: &Pk, a: &[Acc]) -> Facts {
    if a.len() != 20 { return Facts { no: vec!["accounts missing in the answer".into()], bb_side: None, bb_norm: None }; }
    let mut no = coin(&a[0]);
    let want = Pool::side(*pk, *c);
    match pool(&a[1]) { None => no.push("the side pool's account cannot be read".into()), Some(p) => {
        if (p.base, p.quote, p.lp_mint, p.base_vault, p.quote_vault) != (want.base, want.quote, want.lp_mint, want.base_vault, want.quote_vault) { no.push("the side pool's accounts are not the usual ones".into()); }
        if p.cashback || p.mayhem { no.push("the side pool is a cashback / mayhem pool".into()); }
    } }
    match pool(&a[2]) { None => no.push("the coin's normal pool cannot be read".into()), Some(p) => {
        if p.cashback { no.push("a cashback coin: the trade instruction we use is refused there".into()); }
        if p.base != *c || p.quote != *WSOL { no.push("the normal pool is not coin / SOL".into()); }
        if p.creator_bps > 100 { no.push(format!("the coin's creator takes {} bps in the normal pool", p.creator_bps)); }
    } }
    // disable flags: create pool, deposit, withdraw, buy, sell
    match &a[3] { Some((_, d)) if d.len() > 56 => if d[56] & 0b11110 != 0 { no.push(format!("PumpSwap has switched off a part of itself (flags {:#07b})", d[56])); }, _ => no.push("PumpSwap's configuration cannot be read".into()) }
    let have = |r: std::ops::Range<usize>| r.clone().find(|i| a[*i].is_some()).map(|i| i - r.start);
    let bb_norm = have(12..20);
    if bb_norm.is_none() { no.push("no buy-back account for SOL found".into()); }
    Facts { no, bb_side: have(4..12), bb_norm }
}
/// a pool's state from its account and its two vaults
pub fn state(p: &PoolAcc, base_vault: &Acc, quote_vault: &Acc, fees: (u64, u64, u64)) -> Option<St> {
    let amt = |a: &Acc| a.as_ref().filter(|(_, d)| d.len() >= 72).map(|(_, d)| u64_at(d, 64));
    Some(St { base: amt(base_vault)?, quote: amt(quote_vault)?, virt: p.virt, lp: fees.0, proto: fees.1, cr: fees.2, sup: p.sup })
}
