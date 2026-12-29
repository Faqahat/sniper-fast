// =====================================================================================================================
// dip115 MARKHOR 2's POOLS: ONE lookup table for what every pool buy shares, so that the buy, the seller check and a tip fit in one transaction (868 bytes instead of 1,268; coordinator's decision of 29 Dec). PURE: no
// network, no key. What a table is, when it can be used and the program's instructions: src/buy_alt.rs (dip79). The engine's reading: ps123_mk2ptab.rs. The tool: src/bin/buyalt_ops.rs, `pools-list` / `pools-create`.
//
// IN IT (`list`): the programs a pool buy is only handed, its configs, the guard's list of wallets, our wallet's two standing accounts, and every fee account the PumpSwap program accepts, each with its wrapped-SOL
//   account. NOT IN IT: our wallet (it signs), the programs that are called, the tip account, anything of a coin, a pool, its creator or a holder.
// IT MUST BE EXACTLY THIS LIST (`check`): one address missing or one too many, switched off, or its last addition not yet 32 slots behind the finalized slot = not used.
// WHAT CAN CHANGE ON CHAIN: `can_change` says it for each. The program's owner can name other fee accounts: a pool that pays one the table does not hold gets it in full (62 bytes more, 930: still fits).
// =====================================================================================================================
use crate::build::{self, Alt, Ix};
use crate::buy_alt::{self as ba, Entry, Table};
use crate::gd;
use crate::pda;
use crate::tx::{pk, Pk};

/// GlobalConfig's fee accounts for coins launched in "mayhem" mode: @385 (one) and @418 (seven). Kept with the program's code on 24 Dec (program/pp1-svm/fixtures/chain-1224); every one was paid by a pool trade on
/// the tapes of 21 and 24 Dec, and none of the 281,803 trades looked at on 21, 24 and 28 Dec names one that is in neither list
pub const MAYHEM_RECIPIENTS: [&str; 8] = ["GesfTA3X2arioaHp8bbKdjG9vJtskViWACZoYvxp4twS", "4budycTjhs9fD6xw62VBducVTNgMgJJ5BgtKq7mAZwn6", "8SBKzEQU4nLSzcwF4a74F2iaUDQyTfjGndn6qUWBnrpR", "4UQeTP1T39KZ9Sfxzo3WR5skgsaP6NZa87BAkuazLEKH",
    "8sNeir4QsLsJdYpc9RZacohhK1Y5FLU3nC5LXgYB4aa6", "Fh9HmeLNUMVCvejxCtCL2DbYaRyBFVJ5xrWkLnMH6fdk", "463MEnMeGyJekNZFQSTUABBEbLnvMTALbT6ZmsxAbAdq", "6AUH3WEHucYZyC61hqpqYUWVto5qA5hjHuNQ32GNnNxA"];
const PROTO: &str = "a pool fee account"; const PROTO_W: &str = "its wrapped-SOL account"; const MAY: &str = "a mayhem coins' fee account"; const MAY_W: &str = "its wrapped-SOL account (mayhem)"; const BB: &str = "a buyback fee account"; const BB_W: &str = "its wrapped-SOL account (buyback)";

/// THE LIST for wallet `user`; `allowlist` = the guard's list of wallets (None: the wallet is compiled into the guard: one address fewer)
pub fn list(user: &Pk, allowlist: Option<Pk>) -> Vec<Entry> {
    let e = |key: Pk, name: &'static str, writable: bool| Entry { key, name, writable }; let wsol = |k: &Pk| pda::ata(k, &gd::WSOL, &pda::TOKEN_PROGRAM);
    let mut v = vec![e(*gd::GLOBAL_CONFIG, "PumpSwap's config", false), e(*gd::WSOL, "wrapped SOL", false), e(*pda::TOKEN_2022, "Token-2022 program", false), e(*pda::TOKEN_PROGRAM, "Token program", false), e(*gd::EVENT_AUTHORITY, "PumpSwap's event authority", false),
        e(*gd::GLOBAL_VOLUME_ACC, "PumpSwap's volume account", false), e(*gd::FEE_CONFIG, "the fee program's config", false), e(*gd::FEE_PROGRAM, "the fee program", false)];
    if let Some(a) = allowlist { v.push(e(a, "our guard's list of wallets", false)); }
    v.extend([e(wsol(user), "our wrapped-SOL account", true), e(gd::uva(user), "our volume account", true)]);
    for (l, a, b) in [(&gd::PROTOCOL_FEE_RECIPIENTS, PROTO, PROTO_W), (&MAYHEM_RECIPIENTS, MAY, MAY_W), (&gd::BUYBACK_RECIPIENTS, BB, BB_W)] { for k in l.iter().map(|s| pk(s)) { for x in [e(k, a, false), e(wsol(&k), b, true)] { if !v.iter().any(|y| y.key == x.key) { v.push(x); } } } }
    v
}
/// who could change what stands behind this name, None: it is fixed (a program's address, or derived from one)
pub fn can_change(name: &str) -> Option<&'static str> {
    if [PROTO, PROTO_W, MAY, MAY_W, BB, BB_W].contains(&name) { Some("PumpSwap's owner can name another one (all 8 pool fee accounts were others in October)") } else if name.starts_with("our guard's") { Some("another guard program of ours has another list") } else if name.starts_with("our ") { Some("another trading wallet has others") } else { None }
}
/// why a table is not used
#[derive(Clone, Debug, PartialEq)]
pub enum No { /// it will be by itself
    Young(String), /// it never will as it is
    Bad(String) }
/// THE CHECK of a FINALIZED read at `slot`: switched on, exactly `want`, all of it 32 slots old -> what the builder takes
pub fn check(t: &Table, want: &[Entry], slot: u64) -> Result<Alt, No> {
    if !t.active() { return Err(No::Bad(format!("it is switched off (since slot {})", t.deactivation_slot))); }
    let miss: Vec<&Entry> = want.iter().filter(|e| t.index_of(&e.key).is_none()).collect(); let more = t.addrs.len() - (want.len() - miss.len()).min(t.addrs.len()); let young = t.active_len(slot) < t.addrs.len();
    // one too many (or one twice): never. Some missing: perhaps it is just being made
    if more > 0 || !miss.is_empty() && !young { return Err(No::Bad(format!("it is not our list: {} addresses, {} wanted, {} missing{}, {more} that do not belong there", t.addrs.len(), want.len(), miss.len(), miss.first().map_or(String::new(), |e| format!(" ({} {})", e.name, bs58::encode(e.key).into_string()))))); }
    if young { return Err(No::Young(format!("its last addition (slot {}) can be used from finalized slot {}{}", t.last_extended_slot, t.usable_from(), if miss.is_empty() { String::new() } else { format!("; {} addresses are still missing", miss.len()) }))); }
    Ok(Alt::new(t.key, &t.addrs))
}
/// THE TRANSACTIONS that make it (payer = its owner): the first creates it and adds ba::EXTEND_MAX, the others add 30 each. Each: a name and its instructions
pub fn make(payer: Pk, recent_slot: u64, list: &[Entry], cu_price: u64) -> (Pk, Vec<(String, Vec<Ix>)>) {
    let keys: Vec<Pk> = list.iter().map(|e| e.key).collect(); let (create, table) = ba::create_ix(payer, payer, recent_slot); let n = keys.len().min(ba::EXTEND_MAX); let head = |cu: u32| vec![build::cu_limit_ix(cu), build::cu_price_ix(cu_price.max(1))];
    let mut v = vec![(format!("create the table and add {n} addresses"), [head(60_000), vec![create, ba::extend_ix(table, payer, payer, &keys[..n])]].concat())]; for c in keys[n..].chunks(MORE) { v.push((format!("add {} addresses", c.len()), [head(40_000), vec![ba::extend_ix(table, payer, payer, c)]].concat())); } (table, v)
}
/// addresses one later transaction adds
pub const MORE: usize = 27;
/// bytes of the finished table; what it holds back as rent, lamports (`per_byte`: 6,960 is the old, higher rate)
pub fn bytes(n: usize) -> usize { ba::HEADER + 32 * n }
pub fn rent(n: usize, per_byte: u64) -> u64 { (bytes(n) as u64 + 128) * per_byte }

#[cfg(test)]
mod tests {
    use super::*;
    const U: Pk = [0x5A; 32]; const AL: Pk = [0x77; 32];
    fn table(deact: u64, last: u64, start: u8, addrs: &[Pk]) -> Table { Table { key: [0xA7; 32], deactivation_slot: deact, last_extended_slot: last, last_extended_start: start, authority: Some([3; 32]), addrs: addrs.to_vec() } }
    /// the list: every fee account the program kept on 24 Dec accepts, nothing twice, nothing that signs or is called, nothing of a pool or a coin
    #[test]
    fn dip115_table_list() {
        let l = list(&U, Some(AL)); assert_eq!((l.len(), list(&U, None).len()), (59, 58)); let s: std::collections::BTreeSet<Pk> = l.iter().map(|e| e.key).collect(); assert_eq!(s.len(), l.len());
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/program/pp1-svm/fixtures/chain-1224/accounts.json")).unwrap()).unwrap(); fn find(v: &serde_json::Value) -> Option<&serde_json::Value> { match v { serde_json::Value::Object(m) => m.get("ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw").or_else(|| m.values().find_map(find)), serde_json::Value::Array(a) => a.iter().find_map(find), _ => None } }
        use base64::Engine as _; let d = base64::engine::general_purpose::STANDARD.decode(find(&j).unwrap()["data"].as_str().unwrap()).unwrap(); let g = build::decode_pump_global(&d).unwrap(); let k = |v: &[&str]| v.iter().map(|s| pk(s)).collect::<Vec<_>>(); assert_eq!((g.protocol, g.reserved, g.buyback), (k(&gd::PROTOCOL_FEE_RECIPIENTS), k(&MAYHEM_RECIPIENTS), k(&gd::BUYBACK_RECIPIENTS)));
        // against the buy itself: what two buys of different pools share is in it, with the same right to write
        let keys = |b: u8| gd::PoolKeys::new([b; 32], [b + 1; 32], [b + 2; 32], *pda::TOKEN_2022); let (a, b) = (gd::buy_ix(&keys(8), U, &gd::Recipients::default(), 1, 1), gd::buy_ix(&keys(16), U, &gd::Recipients::default(), 1, 1)); let mut n = 0;
        for x in a.accounts.iter().filter(|x| !x.signer && b.accounts.iter().any(|y| y.key == x.key) && ![*gd::PUMPSWAP, *pda::SYSTEM_PROGRAM, *pda::ATA_PROGRAM].contains(&x.key)) { let e = l.iter().find(|e| e.key == x.key).unwrap_or_else(|| panic!("{}", bs58::encode(x.key).into_string())); assert_eq!(e.writable, x.writable, "{}", e.name); n += 1; } assert_eq!(n, 14);
        assert!(!s.contains(&U) && !s.contains(&*gd::PUMPSWAP) && !s.contains(&*pda::ATA_PROGRAM)); assert_eq!(l.iter().filter(|e| can_change(e.name).is_some()).count(), 48 + 1 + 2);
    }
    #[test]
    fn dip115_table_check() {
        let w = list(&U, Some(AL)); let k: Vec<Pk> = w.iter().map(|e| e.key).collect(); let bad = |t: &Table, s: u64| matches!(check(t, &w, s), Err(No::Bad(_))); let on = table(u64::MAX, 1_000, 47, &k); assert_eq!(check(&on, &w, 1_032).unwrap().index.len(), 59);
        assert!(matches!(check(&on, &w, 1_031), Err(No::Young(_))) && bad(&table(900, 1_000, 0, &k), 5_000) && bad(&table(u64::MAX, 1_000, 0, &k[..58]), 5_000) && bad(&table(u64::MAX, 1_000, 0, &[]), 5_000)); let mut m = k.clone(); m.push([1; 32]); assert!(bad(&table(u64::MAX, 1_000, 0, &m), 5_000)); m = k.clone(); m[5] = [1; 32]; assert!(bad(&table(u64::MAX, 1_000, 0, &m), 5_000)); m = k.clone(); m.push(k[0]); assert!(bad(&table(u64::MAX, 1_000, 0, &m), 5_000), "one twice");
        // half made and still young: it waits; another wallet's: never; another order: fine
        assert!(matches!(check(&table(u64::MAX, 1_000, 20, &k[..47]), &w, 1_010), Err(No::Young(_)))); let o = list(&[9; 32], Some(AL)); assert!(matches!(check(&on, &o, 5_000), Err(No::Bad(_)))); m = k; m.reverse(); assert!(check(&table(u64::MAX, 1_000, 0, &m), &w, 5_000).is_ok());
    }
    /// the transactions: each fits, together they add the whole list in its order
    #[test]
    fn dip115_table_make() {
        let w = list(&U, Some(AL)); let (t, v) = make(U, 777, &w, 10_000); assert_eq!((t, v.len()), (ba::derive(&U, 777).0, 3)); let mut got = Vec::new();
        for (_, ixs) in &v { let m = build::compile_v0(U, ixs, [9; 32], &[], &[]).unwrap(); assert!(build::tx_bytes(&m) <= build::MAX_TX_BYTES, "{}", build::tx_bytes(&m)); let x = ixs.last().unwrap(); assert_eq!(x.data[..4], [2, 0, 0, 0]); got.extend(x.data[12..].chunks_exact(32).map(|c| <Pk>::try_from(c).unwrap())); } assert_eq!(got, w.iter().map(|e| e.key).collect::<Vec<_>>()); assert_eq!((bytes(59), rent(59, 6_960)), (1_944, 14_421_120));
    }
}
