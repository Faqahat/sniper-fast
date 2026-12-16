// =====================================================================================================================
// dip79 "buy_alt": ONE static address lookup table for the pre-sent buy's FIXED accounts. PURE (no I/O): which addresses may come
// from the table, the table account's state, the checks before the engine uses it, the engine's view of it, and the lookup-table
// program's instructions for the ops tool (src/bin/buyalt_ops.rs).
//
// WHY: a T2 / re-arm try with our guard and 8 holder floors is 1,231 of the 1,232 bytes a transaction may have (MEASURED: r134 /
// r135's journals; test `dip79_buy_bytes_table`). Every account named through a table costs 1 byte instead of 32; the table itself
// costs 34 (its address + two counts).
//
// WHAT MAY COME FROM A TABLE (the runtime's rules): never a signer (our wallet), never the program of a top-level instruction
// (ComputeBudget, our guard / Lighthouse, the associated-token program, pump, the System program while the try carries a tip
// transfer). A program that is only handed to a CPI (Token-2022, the legacy Token program, the System program of a try with no tip)
// may. `build::compile_v0` already applies exactly this; the engine also keeps the tip account static (block engines read a tip only
// from the static keys).
//
// WHAT THE ENGINE TAKES (never anything else, whatever else the table holds):
//   REQUIRED (the key is refused when one is missing):
//     readonly   pump's global, the WSOL mint, Token-2022, the legacy Token program, pump's fee config, pump's event authority
//     writable   our wallet's WSOL token account, our wallet's pump volume accumulator          (both per WALLET, not per token)
//   OPTIONAL (taken when the table holds them):
//     readonly   the System program (only a try WITHOUT a tip can load it), the guard's allowlist account (a wallet that is not
//                compiled into the guard program passes it on every guard try)
//     writable   the launch's own buyback fee recipient = the buy's account 13 (a member of pump's global pool; the engine copies it
//                from the launch's dev buy, else its default A7hAgCzF..): one table entry per pool member the tool was given
// The mint, the bonding curve and its two token accounts, our token account of the mint and every holder floor account are per
// token: they are never in the engine's view of the table, so they always stay static.
//
// "ADDED" IS NOT "USABLE" (`Table::active_len`). The runtime's rule is "from the slot AFTER the one that extended the table", but
// that is not enough to LAND: a block producer resolves a transaction's table against its ROOTED bank (measured on a local agave
// 4.3.2 validator, ops/guard/rehearsal_v05_localnet.txt: a try sent 3 slots after the extension passes simulation and preflight and
// is then DROPPED without a trace, `num_dropped_on_parsing_and_sanitization`; the same try lands once the extension's slot is
// final). So the engine reads the table at FINALIZED commitment and uses an extension only ROOT_MARGIN slots after it (leaders whose
// own root is a little behind the cluster's). A table being deactivated is refused.
// =====================================================================================================================
use crate::build::{Alt, Ix, Meta};
use crate::tx::Pk;
use crate::{pda, snipe_build};
use rustc_hash::FxHashMap as HashMap;

/// AddressLookupTab1e1111111111111111111111111
pub const ALT_PROGRAM: &str = "AddressLookupTab1e1111111111111111111111111";
/// the table account's header (the addresses follow, 32 bytes each)
pub const HEADER: usize = 56;
/// a table holds at most this many addresses
pub const MAX_ADDRS: usize = 256;
/// what loading from ONE table adds to a transaction's loaded-accounts data size (SIMD-0186: the table's largest size, 56 + 256 x 32)
pub const LOADED_BYTES: u64 = crate::build::ALT_BASE_BYTES + crate::build::ACCOUNT_BASE_BYTES;
/// a message's own cost of naming one table: its address + the two index counts
pub const MSG_OVERHEAD: usize = 34;
/// an account moved to the table: 32 bytes of key become 1 byte of index
pub const SAVED_PER_ACCOUNT: usize = 31;

pub fn alt_program() -> Pk { crate::tx::pk(ALT_PROGRAM) }

/// one address the engine may take from the table
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry { pub key: Pk, pub name: &'static str, pub writable: bool }

/// THE REQUIRED ADDRESSES of wallet `user` (the order the tool writes them in)
pub fn required(user: &Pk) -> Vec<Entry> {
    vec![
        Entry { key: *snipe_build::GLOBAL, name: "pump global", writable: false },
        Entry { key: *snipe_build::WSOL, name: "WSOL mint", writable: false },
        Entry { key: *pda::TOKEN_2022, name: "Token-2022 program", writable: false },
        Entry { key: *pda::TOKEN_PROGRAM, name: "Token program", writable: false },
        Entry { key: *snipe_build::FEE_CONFIG, name: "pump fee config", writable: false },
        Entry { key: *snipe_build::EVENT_AUTHORITY, name: "pump event authority", writable: false },
        Entry { key: snipe_build::assoc_quote(user), name: "our WSOL token account", writable: true },
        Entry { key: snipe_build::user_volume_accumulator(user), name: "our pump volume accumulator", writable: true },
    ]
}

/// THE OPTIONAL ADDRESSES the tool adds: the System program, the guard's allowlist account (None: a compiled-in wallet), the buyback
/// fee recipients given (the default one first; duplicates dropped)
pub fn optional(allowlist: Option<Pk>, buyback: &[Pk]) -> Vec<Entry> {
    let mut v = vec![Entry { key: *pda::SYSTEM_PROGRAM, name: "System program (a try without a tip)", writable: false }];
    if let Some(a) = allowlist { v.push(Entry { key: a, name: "guard allowlist account", writable: false }); }
    let mut seen: Vec<Pk> = Vec::new();
    for b in std::iter::once(&*crate::snipe::DEFAULT_BUYBACK).chain(buyback.iter()) {
        if seen.contains(b) { continue; }
        seen.push(*b);
        v.push(Entry { key: *b, name: "pump buyback fee recipient (the buy's account 13)", writable: true });
    }
    v
}

/// the tool's whole list: required then optional, no address twice
pub fn tool_list(user: &Pk, allowlist: Option<Pk>, buyback: &[Pk]) -> Vec<Entry> {
    let mut v = required(user);
    for e in optional(allowlist, buyback) { if !v.iter().any(|x| x.key == e.key) { v.push(e); } }
    v
}

/// a lookup table account as the chain holds it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub key: Pk,
    /// u64::MAX = active; anything else: being deactivated since that slot (it can be closed ~513 slots later)
    pub deactivation_slot: u64,
    pub last_extended_slot: u64,
    /// how many addresses the table held before its last extension
    pub last_extended_start: u8,
    /// None = frozen: nobody can extend, deactivate or close it, ever
    pub authority: Option<Pk>,
    pub addrs: Vec<Pk>,
}

impl Table {
    /// the account's data (`owner` = the account's owner program). Err: why it is not a usable lookup table account
    pub fn parse(key: Pk, owner: &Pk, data: &[u8]) -> Result<Table, String> {
        if *owner != alt_program() { return Err(format!("owned by {}, not the address lookup table program", bs58::encode(owner).into_string())); }
        if data.len() < HEADER || (data.len() - HEADER) % 32 != 0 { return Err(format!("{} bytes: not a lookup table account", data.len())); }
        let u32_at = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
        let u64_at = |o: usize| u64::from_le_bytes(data[o..o + 8].try_into().unwrap());
        if u32_at(0) != 1 { return Err(format!("state {} (1 = an initialized lookup table)", u32_at(0))); }
        let authority = match data[21] { 0 => None, 1 => Some(data[22..54].try_into().unwrap()), x => return Err(format!("authority tag {x}")) };
        let addrs: Vec<Pk> = data[HEADER..].chunks_exact(32).map(|c| c.try_into().unwrap()).collect();
        if addrs.len() > MAX_ADDRS { return Err(format!("{} addresses (a table holds at most {MAX_ADDRS})", addrs.len())); }
        Ok(Table { key, deactivation_slot: u64_at(4), last_extended_slot: u64_at(12), last_extended_start: data[20], authority, addrs })
    }
    pub fn active(&self) -> bool { self.deactivation_slot == u64::MAX }
    pub fn frozen(&self) -> bool { self.authority.is_none() }
    /// how many of its addresses a try can name, `slot` = the slot of a FINALIZED read of the account: all of them once the last
    /// extension is ROOT_MARGIN slots behind the finalized slot (block producers resolve the table against their rooted bank: an
    /// extension that is not rooted there DROPS the transaction silently), else only the ones the table held before it (they are in a
    /// finalized read: rooted)
    pub fn active_len(&self, slot: u64) -> usize {
        if slot >= self.last_extended_slot.saturating_add(ROOT_MARGIN) { self.addrs.len() } else { (self.last_extended_start as usize).min(self.addrs.len()) }
    }
    /// the finalized slot from which every address is usable
    pub fn usable_from(&self) -> u64 { self.last_extended_slot.saturating_add(ROOT_MARGIN) }
    pub fn index_of(&self, k: &Pk) -> Option<usize> { self.addrs.iter().position(|a| a == k) }

    /// THE CHECK before the engine uses the table for `need`, `slot` = the slot its account was read at (a FINALIZED read): active,
    /// and every needed address in it AND already usable. Err: the refusal's text
    pub fn check(&self, need: &[Entry], slot: u64) -> Result<(), String> {
        // (the refusal's text does not name `slot`: the same refusal read again 30 s later is the same text, said once)
        if !self.active() { return Err(format!("the table is DEACTIVATED (since slot {}): it stops resolving and can be closed", self.deactivation_slot)); }
        let live = self.active_len(slot);
        let mut missing: Vec<String> = Vec::new();
        let mut early: Vec<String> = Vec::new();
        for e in need {
            match self.index_of(&e.key) {
                None => missing.push(format!("{} {}", e.name, bs58::encode(e.key).into_string())),
                Some(i) if i >= live => early.push(format!("{} (index {i})", e.name)),
                Some(_) => {}
            }
        }
        if !missing.is_empty() { return Err(format!("the table lacks {} of the {} required addresses: {}", missing.len(), need.len(), missing.join(", "))); }
        if !early.is_empty() { return Err(format!("the table was extended in slot {}: {} usable only from finalized slot {} = {ROOT_MARGIN} slots after the extension is final (block producers drop a transaction whose table extension is not rooted; the engine reads the table again by itself)", self.last_extended_slot, early.join(", "), self.usable_from())); }
        Ok(())
    }
}

/// THE ENGINE'S VIEW of a checked table: `base` = the required addresses + the optional readonly ones it holds; `with_bb` = `base` +
/// ONE buyback fee recipient, for every other address of the table (a try takes the view of ITS launch's recipient, else `base`).
/// Nothing else of the table is ever in a view: a per-token account cannot be loaded from it.
pub struct View {
    pub key: Pk,
    pub base: Alt,
    pub with_bb: HashMap<Pk, Alt>,
    /// the table's addresses in `base`: (address, name, index)
    pub taken: Vec<(Pk, &'static str, u8)>,
    pub frozen: bool,
    pub n_addrs: usize,
}

impl View {
    /// `ro_extra`: optional readonly addresses the engine would take when the table holds them (the guard allowlist in force)
    pub fn new(t: &Table, user: &Pk, ro_extra: &[Pk], slot: u64) -> Result<View, String> {
        let need = required(user);
        t.check(&need, slot)?;
        let live = t.active_len(slot);
        let mut index: HashMap<Pk, u8> = HashMap::default();
        let mut taken = Vec::new();
        for e in &need {
            let i = t.index_of(&e.key).ok_or("checked")? as u8;
            index.insert(e.key, i);
            taken.push((e.key, e.name, i));
        }
        let mut opt: Vec<(Pk, &'static str)> = vec![(*pda::SYSTEM_PROGRAM, "System program")];
        opt.extend(ro_extra.iter().map(|k| (*k, "guard allowlist account")));
        for (k, name) in opt {
            if index.contains_key(&k) { continue; }
            if let Some(i) = t.index_of(&k).filter(|i| *i < live) { index.insert(k, i as u8); taken.push((k, name, i as u8)); }
        }
        let mut with_bb: HashMap<Pk, Alt> = HashMap::default();
        for (i, a) in t.addrs.iter().enumerate().take(live) {
            if index.contains_key(a) || with_bb.contains_key(a) { continue; }
            let mut ix = index.clone();
            ix.insert(*a, i as u8);
            with_bb.insert(*a, Alt { key: t.key, index: ix });
        }
        Ok(View { key: t.key, base: Alt { key: t.key, index }, with_bb, taken, frozen: t.frozen(), n_addrs: t.addrs.len() })
    }
    /// the table as a try of a launch whose buyback fee recipient is `bb` may use it
    #[inline]
    pub fn for_buyback(&self, bb: &Pk) -> &Alt { self.with_bb.get(bb).unwrap_or(&self.base) }
    /// is `bb` one of the table's extra (buyback) addresses
    pub fn has_buyback(&self, bb: &Pk) -> bool { self.with_bb.contains_key(bb) }
}

// ---------------------------------------------------------------------------------------------------------------- the tool's side

fn m(key: Pk, signer: bool, writable: bool) -> Meta { Meta { key, signer, writable } }

/// the table's address for (`authority`, `recent_slot`): the lookup-table program's PDA of [authority, recent_slot LE] -> (address, bump)
pub fn derive(authority: &Pk, recent_slot: u64) -> (Pk, u8) { pda::find_program_address(&[authority, &recent_slot.to_le_bytes()], &alt_program()) }

/// CreateLookupTable (instruction 0): `recent_slot` must be a slot of the cluster's recent slot hashes (not the current slot).
/// accounts: the table (w), the authority (it signs here: valid on every cluster), the payer (s, w), the System program
pub fn create_ix(authority: Pk, payer: Pk, recent_slot: u64) -> (Ix, Pk) {
    let (table, bump) = derive(&authority, recent_slot);
    let mut data = 0u32.to_le_bytes().to_vec();
    data.extend(recent_slot.to_le_bytes());
    data.push(bump);
    (Ix { program: alt_program(), accounts: vec![m(table, false, true), m(authority, true, false), m(payer, true, true), m(*pda::SYSTEM_PROGRAM, false, false)], data }, table)
}
/// ExtendLookupTable (instruction 2): the new addresses resolve from the next slot, but LAND only once that slot is rooted (`ROOT_MARGIN`). accounts: the table (w), the authority (s),
/// the payer (s, w), the System program
pub fn extend_ix(table: Pk, authority: Pk, payer: Pk, addrs: &[Pk]) -> Ix {
    let mut data = 2u32.to_le_bytes().to_vec();
    data.extend((addrs.len() as u64).to_le_bytes());
    for a in addrs { data.extend(a); }
    Ix { program: alt_program(), accounts: vec![m(table, false, true), m(authority, true, false), m(payer, true, true), m(*pda::SYSTEM_PROGRAM, false, false)], data }
}
/// FreezeLookupTable (instruction 1): IRREVERSIBLE: the authority is removed; the table can never be extended, deactivated or closed
/// (its rent stays locked for ever). accounts: the table (w), the authority (s)
pub fn freeze_ix(table: Pk, authority: Pk) -> Ix {
    Ix { program: alt_program(), accounts: vec![m(table, false, true), m(authority, true, false)], data: 1u32.to_le_bytes().to_vec() }
}
/// the most addresses one extend instruction carries next to a create in one 1,232-byte transaction (payer = authority)
pub const EXTEND_MAX: usize = 20;
/// slots between a table extension and its use, counted on FINALIZED slots (the extension must be rooted on the block producer: see
/// the head of this file; 32 slots = about 13 s more than the cluster's own finality)
pub const ROOT_MARGIN: u64 = 32;

#[cfg(test)]
mod tests {
    use super::*;

    fn k(b: u8) -> Pk { [b; 32] }
    /// a table account's bytes
    pub fn account(deact: u64, last_ext: u64, start: u8, authority: Option<Pk>, addrs: &[Pk]) -> Vec<u8> {
        let mut d = vec![0u8; HEADER];
        d[0..4].copy_from_slice(&1u32.to_le_bytes());
        d[4..12].copy_from_slice(&deact.to_le_bytes());
        d[12..20].copy_from_slice(&last_ext.to_le_bytes());
        d[20] = start;
        if let Some(a) = authority { d[21] = 1; d[22..54].copy_from_slice(&a); }
        for a in addrs { d.extend(a); }
        d
    }

    #[test]
    fn required_list_is_the_buys_fixed_accounts() {
        let user = k(0x5A);
        let r = required(&user);
        assert_eq!(r.len(), 8);
        assert_eq!(r.iter().filter(|e| e.writable).count(), 2, "our WSOL account and our volume accumulator are written by the buy");
        // every one is an account of the buy (snipe_build::buy_ix) that does not depend on the launch
        let l1 = snipe_build::launch_from_target(crate::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), crate::tx::pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q"));
        let mut l2 = l1.clone();
        l2.mint = k(0x21); l2.bonding_curve = k(0x22); l2.assoc_bonding_curve = k(0x23); l2.creator = k(0x24); l2.buyback_fee_recipient = k(0x25);
        let (a, b) = (snipe_build::buy_ix(user, &l1, 1, 1, true), snipe_build::buy_ix(user, &l2, 1, 1, true));
        let same: Vec<(Pk, bool)> = a.accounts.iter().zip(&b.accounts).filter(|(x, y)| x.key == y.key && !x.signer).map(|(x, _)| (x.key, x.writable)).collect();
        // the accounts both buys share, the wallet and the program (never loadable) apart
        let fixed: Vec<(Pk, bool)> = same.into_iter().filter(|(k, _)| *k != *crate::snipe::PUMP && *k != *pda::SYSTEM_PROGRAM).collect();
        assert_eq!(fixed.len(), 8, "the buy has exactly 8 fixed accounts that may come from a table (the System program apart)");
        for (key, w) in &fixed { let e = r.iter().find(|e| e.key == *key).expect("in the required list"); assert_eq!(e.writable, *w, "{}", e.name); }
        // the tool's list: + the System program, the allowlist, the default buyback recipient and the ones given, no address twice
        let t = tool_list(&user, Some(k(0x77)), &[k(0x78), *crate::snipe::DEFAULT_BUYBACK, k(0x78)]);
        assert_eq!(t.len(), 8 + 1 + 1 + 2);
        assert_eq!(tool_list(&user, None, &[]).len(), 8 + 1 + 1);
    }

    #[test]
    fn table_parse_check_and_view() {
        let user = k(0x5A);
        let key = k(0xA1);
        let prog = alt_program();
        let list = tool_list(&user, Some(k(0x77)), &[k(0x78)]);
        let addrs: Vec<Pk> = list.iter().map(|e| e.key).collect();
        let t = Table::parse(key, &prog, &account(u64::MAX, 1000, 0, Some(k(9)), &addrs)).unwrap();
        assert!(t.active() && !t.frozen() && t.addrs.len() == 12);
        // not a table: the owner, the size, the state
        assert!(Table::parse(key, &k(1), &account(u64::MAX, 0, 0, None, &addrs)).unwrap_err().contains("not the address lookup table program"));
        assert!(Table::parse(key, &prog, &[0u8; 57]).is_err());
        assert!(Table::parse(key, &prog, &[0u8; 56]).unwrap_err().contains("state 0"));
        // the slot rule (finalized slots): nothing of an extension is usable until it is ROOT_MARGIN slots behind the finalized
        // slot of the read; from then on all of it
        let need = required(&user);
        assert_eq!(ROOT_MARGIN, 32);
        for early in [1000, 1001, 1031] {
            let e = t.check(&need, early).unwrap_err();
            assert!(e.contains("usable only from finalized slot 1032") && e.contains("extended in slot 1000"), "{e}");
            assert_eq!(t.active_len(early), 0);
        }
        assert_eq!((t.active_len(1032), t.usable_from()), (12, 1032));
        t.check(&need, 1032).unwrap();
        // an older part stays usable while a later extension is not rooted long enough
        let t2 = Table::parse(key, &prog, &account(u64::MAX, 2000, 10, Some(k(9)), &addrs)).unwrap();
        assert_eq!((t2.active_len(2000), t2.active_len(2031), t2.active_len(2032)), (10, 10, 12));
        t2.check(&need, 2000).unwrap();
        // deactivated; an address missing
        let td = Table::parse(key, &prog, &account(1500, 1000, 0, Some(k(9)), &addrs)).unwrap();
        assert!(td.check(&need, 2000).unwrap_err().contains("DEACTIVATED"));
        let tm = Table::parse(key, &prog, &account(u64::MAX, 1000, 0, None, &addrs[1..])).unwrap();
        let e = tm.check(&need, 2000).unwrap_err();
        assert!(e.contains("lacks 1 of the 8") && e.contains("pump global"), "{e}");
        assert!(tm.frozen());
        // THE VIEW: the 8 required + the System program + the allowlist given; one buyback view per other address
        let v = View::new(&t, &user, &[k(0x77)], 1032).unwrap();
        assert_eq!(v.base.index.len(), 10);
        assert_eq!(v.with_bb.len(), 2, "the default buyback recipient and the one given");
        assert_eq!(v.for_buyback(&k(0x78)).index.len(), 11);
        assert_eq!(v.for_buyback(&k(0x99)).index.len(), 10, "a recipient the table does not hold: the base view");
        for (a, _, i) in &v.taken { assert_eq!(t.addrs[*i as usize], *a); }
        // no allowlist in force: it is not taken even though the table holds it (it becomes one more 'buyback' view nobody asks for)
        let v2 = View::new(&t, &user, &[], 1032).unwrap();
        assert_eq!((v2.base.index.len(), v2.with_bb.len()), (9, 3));
        // a table just extended with the optional part: only the usable part is in the view
        let v3 = View::new(&t2, &user, &[k(0x77)], 2000).unwrap();
        assert_eq!((v3.base.index.len(), v3.with_bb.len()), (10, 0));
    }

    #[test]
    fn tool_instructions() {
        let (auth, payer) = (k(3), k(4));
        let (c, table) = create_ix(auth, payer, 777);
        assert_eq!(table, derive(&auth, 777).0);
        assert_eq!(c.data.len(), 4 + 8 + 1);
        assert_eq!(&c.data[..4], &[0, 0, 0, 0]);
        assert_eq!(c.accounts.len(), 4);
        let e = extend_ix(table, auth, payer, &[k(7), k(8)]);
        assert_eq!(e.data.len(), 4 + 8 + 64);
        assert_eq!(&e.data[..12], &[2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(freeze_ix(table, auth).data, vec![1, 0, 0, 0]);
        // create + an extend of EXTEND_MAX addresses fit one transaction (payer = authority, CU limit + price)
        let addrs: Vec<Pk> = (0..EXTEND_MAX as u8).map(|i| k(0x40 + i)).collect();
        let (c, t) = create_ix(auth, auth, 777);
        let ixs = vec![crate::build::cu_limit_ix(50_000), crate::build::cu_price_ix(1_000), c, extend_ix(t, auth, auth, &addrs)];
        let msg = crate::build::compile_v0(auth, &ixs, [9; 32], &[], &[]).unwrap();
        assert!(msg.bytes.len() + 65 <= 1232, "{} bytes", msg.bytes.len() + 65);
    }
}
