//! dip104: THE GUARD PROGRAM'S CODE HASH, read the same way from a .so file and from the chain (the engine's check before any size table can go
//! live: src/bin/snipe_engine/ps104_sz1.rs; the tool: src/bin/guard_hash.rs). Pure: no RPC here, the caller hands over the two accounts.
//!
//! An upgradeable program is two accounts of the loader BPFLoaderUpgradeab1e…: the PROGRAM account (tag 2, then the address of its data account)
//! and the PROGRAM DATA account at the loader's address for [program]: tag 3, the slot of the last deployment (u64), the upgrade authority (one
//! byte 0 | 1, then 32 bytes), then, from byte 45, the ELF file, then zeros up to the account's length.
//! THE HASH = sha256 of the ELF file itself: as long as its own header says (the end of its section header table). Behind it only zeros may stand.
//! For a .so file of our build that is `sha256sum file`.
use crate::tx::Pk;
use sha2::Digest;
pub use snipe_guard::logic::LOADER_V3;

/// the program data account's header
pub const HEADER: usize = 45;

/// what one read of the program says
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info { pub program: Pk, pub programdata: Pk, /// the slot of the last deployment
    pub slot: u64, /// None: nobody can upgrade it (final)
    pub authority: Option<Pk>, pub code_len: usize, pub sha256: [u8; 32] }
impl Info {
    pub fn upgradeable(&self) -> bool { self.authority.is_some() }
    pub fn hex(&self) -> String { hex32(&self.sha256) }
}
pub fn hex32(h: &[u8; 32]) -> String { h.iter().map(|b| format!("{b:02x}")).collect() }
/// 64 hex digits -> the hash
pub fn unhex32(s: &str) -> Option<[u8; 32]> {
    let s = s.trim();
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let mut o = [0u8; 32];
    for (i, x) in o.iter_mut().enumerate() { *x = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?; }
    Some(o)
}
/// the length of an ELF file by its own header: where its section header table ends
pub fn elf_len(b: &[u8]) -> Result<usize, String> {
    if b.len() < 64 || &b[..4] != b"\x7fELF" || b[4] != 2 { return Err("not a 64-bit ELF file".into()); }
    let u = |o: usize, n: usize| (0..n).fold(0usize, |s, k| s | (b[o + k] as usize) << (8 * k));
    let n = u(0x28, 8).checked_add(u(0x3a, 2) * u(0x3c, 2)).ok_or("a bad ELF header")?;
    if n < 64 || n > b.len() { return Err(format!("the ELF header says {n} bytes, {} are there", b.len())); }
    Ok(n)
}
/// THE CODE'S HASH of a .so file or of what stands behind a program data account's header: (sha256, the code's length)
pub fn code_sha(b: &[u8]) -> Result<([u8; 32], usize), String> {
    let n = elf_len(b)?;
    if b[n..].iter().any(|x| *x != 0) { return Err(format!("{} bytes behind the ELF file are not all zero", b.len() - n)); }
    Ok((sha2::Sha256::digest(&b[..n]).into(), n))
}
/// the loader's address of a program's data account
pub fn programdata_address(program: &Pk) -> Pk { crate::pda::find_program_address(&[program], &LOADER_V3).0 }
/// the two accounts a check reads, in this order
pub fn keys(program: &Pk) -> [Pk; 2] { [*program, programdata_address(program)] }
/// ONE READ: the program account and its data account as (owner, data); None = no such account. Err: why it cannot be judged
pub fn info(program: Pk, prog: Option<(&Pk, &[u8])>, pdata: Option<(&Pk, &[u8])>) -> Result<Info, String> {
    let (po, pd) = prog.ok_or("no such program account")?;
    if *po != LOADER_V3 { return Err("the program is not owned by the upgradeable loader".into()); }
    if pd.len() < 36 || pd[..4] != [2, 0, 0, 0] { return Err("the program account is not an upgradeable program".into()); }
    let programdata = programdata_address(&program);
    if pd[4..36] != programdata { return Err("the program account points at another data account".into()); }
    let (o, d) = pdata.ok_or("no such program data account")?;
    if *o != LOADER_V3 { return Err("the program data account is not owned by the upgradeable loader".into()); }
    if d.len() < HEADER || d[..4] != [3, 0, 0, 0] || d[12] > 1 { return Err("the program data account's header is not a program's".into()); }
    let slot = u64::from_le_bytes(d[4..12].try_into().unwrap());
    let authority = (d[12] == 1).then(|| d[13..45].try_into().unwrap());
    let (sha256, code_len) = code_sha(&d[HEADER..])?;
    Ok(Info { program, programdata, slot, authority, code_len, sha256 })
}
/// what differs between two reads (empty: nothing): "code", "upgrade authority", "deployment slot", "data account"
pub fn changed(old: &Info, new: &Info) -> Vec<&'static str> {
    let mut v = Vec::new();
    if old.sha256 != new.sha256 || old.code_len != new.code_len { v.push("code"); }
    if old.authority != new.authority { v.push("upgrade authority"); }
    if old.slot != new.slot { v.push("deployment slot"); }
    if old.programdata != new.programdata || old.program != new.program { v.push("data account"); }
    v
}
/// a program's two accounts made from a .so file (the tests, the tool's own check): (program account data, program data account data of `len` bytes)
pub fn accounts_of(program: &Pk, so: &[u8], slot: u64, authority: Option<Pk>, len: usize) -> (Vec<u8>, Vec<u8>) {
    let mut p = vec![2u8, 0, 0, 0]; p.extend(programdata_address(program));
    let mut d = vec![3u8, 0, 0, 0]; d.extend(slot.to_le_bytes());
    match authority { Some(a) => { d.push(1); d.extend(a); } None => { d.push(0); d.extend([0u8; 32]); } }
    d.extend(so);
    if d.len() < len { d.resize(len, 0); }
    (p, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    const V06: &[u8] = include_bytes!("../program/snipe-guard/release/snipe_guard_v06.so");
    const V05: &[u8] = include_bytes!("../program/snipe-guard/release/snipe_guard_v05.so");

    #[test]
    fn guardhash_file_and_chain_the_same_way() {
        // a file of our build: the hash is `sha256sum file` (the .sha256 beside it)
        let (h6, n6) = code_sha(V06).unwrap();
        assert_eq!((hex32(&h6), n6), ("d70fbd2084c4f37657af914cd7841879dd5f5670127db7b28904600a35841533".to_string(), V06.len()));
        assert_eq!(hex32(&code_sha(V05).unwrap().0), "b49c36f8d4dd4448585b30170804423f17c8db8264e5d27c960e15fc7f3934ce");
        assert_eq!((unhex32(&hex32(&h6)), unhex32("abc"), unhex32(&"g".repeat(64))), (Some(h6), None, None));
        // the same code on chain: behind a 45-byte header, with a zero tail up to the account's length (a deployment leaves room): the same hash
        let prog: Pk = [7; 32];
        for len in [0usize, 45 + V06.len() + 1, 60_000] {
            let (p, d) = accounts_of(&prog, V06, 485_000_123, Some([9; 32]), len);
            let i = info(prog, Some((&LOADER_V3, &p)), Some((&LOADER_V3, &d))).unwrap();
            assert_eq!((i.sha256, i.code_len, i.slot, i.authority, i.upgradeable(), i.programdata), (h6, V06.len(), 485_000_123, Some([9; 32]), true, programdata_address(&prog)));
        }
        // final (no authority)
        let (p, d) = accounts_of(&prog, V06, 5, None, 0);
        let f = info(prog, Some((&LOADER_V3, &p)), Some((&LOADER_V3, &d))).unwrap();
        assert!(!f.upgradeable() && f.authority.is_none());
        // one byte of the code changed, or a byte that is not zero behind it: another hash, or refused
        let mut x = d.clone(); x[HEADER + 3_000] ^= 1;
        assert_ne!(info(prog, Some((&LOADER_V3, &p)), Some((&LOADER_V3, &x))).unwrap().sha256, h6);
        let mut x = d.clone(); x.extend([0, 0, 1]);
        assert!(info(prog, Some((&LOADER_V3, &p)), Some((&LOADER_V3, &x))).unwrap_err().contains("not all zero"));
        // what cannot be judged is an error, never a hash
        let e = |a: Option<(&Pk, &[u8])>, b: Option<(&Pk, &[u8])>| info(prog, a, b).unwrap_err();
        assert!(e(None, Some((&LOADER_V3, &d))).contains("no such program account") && e(Some((&LOADER_V3, &p)), None).contains("no such program data account"));
        assert!(e(Some((&[1; 32], &p)), Some((&LOADER_V3, &d))).contains("not owned") && e(Some((&LOADER_V3, &p)), Some((&[1; 32], &d))).contains("not owned"));
        let (p2, _) = accounts_of(&[8; 32], V06, 5, None, 0);
        assert!(e(Some((&LOADER_V3, &p2)), Some((&LOADER_V3, &d))).contains("another data account"));
        assert!(e(Some((&LOADER_V3, &p)), Some((&LOADER_V3, &d[..44]))).contains("header") && e(Some((&LOADER_V3, &p)), Some((&LOADER_V3, &d[..500]))).contains("ELF header says"));
        assert!(code_sha(b"not an elf file at all, sixty-four bytes long or more, really so, yes.").unwrap_err().contains("not a 64-bit ELF"));
        // what a watch compares
        let (_, d5) = accounts_of(&prog, V05, 6, Some([9; 32]), 0);
        let i5 = info(prog, Some((&LOADER_V3, &p)), Some((&LOADER_V3, &d5))).unwrap();
        let (_, da) = accounts_of(&prog, V06, 5, Some([4; 32]), 0);
        let ia = info(prog, Some((&LOADER_V3, &p)), Some((&LOADER_V3, &da))).unwrap();
        assert_eq!((changed(&f, &f), changed(&f, &i5), changed(&f, &ia)), (vec![], vec!["code", "upgrade authority", "deployment slot"], vec!["upgrade authority"]));
    }
}
