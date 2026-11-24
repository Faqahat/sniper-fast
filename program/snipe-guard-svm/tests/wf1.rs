//! SVM tests of the WF1 instruction of the BUILT snipe-guard v0.3 (the standalone wf1-guard's tests, ported: the same checks with this
//! program's op 0x57 and its error codes): every error path and their order, Token and Token-2022 owners, missing accounts skipped,
//! 40 accounts, the "we already hold" check, the curve floor, duplicates, a differential run against the reference
//! (`snipe_guard::logic::wf1_check`), the full try (guard + account creation + a stand-in for the pump buy + tip) in the v1 and the
//! legacy transaction format, the compute units, the engine's own v1 bytes; AND what stays as it was: with 20 accounts or fewer op
//! 0x57 is an unknown op, with more than 20 every old op still gets ACCTS / too_many. No AUTH: the payer is a fresh wallet that is
//! neither compiled in nor on any allowlist.
//! Run: bash program/snipe-guard/test_local.sh
use litesvm::LiteSVM;
use solana_account::Account;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_instruction_error::InstructionError;
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::{versioned::VersionedTransaction, Transaction};
use solana_transaction_error::TransactionError;
use snipe_guard::client::{decode, wf1_code, wf1_data, wf1_idx};
use snipe_guard::logic::*;

/// SPEC 9.2's error numbers = this program's WF1 sub-reasons
const E_HOLD: u32 = W_HOLD as u32;
const E_SLOT: u32 = W_SLOT as u32;
const E_OWN: u32 = W_OWN as u32;
const E_DATA: u32 = W_DATA as u32;
const E_ACCOUNTS: u32 = W_ACCOUNTS as u32;
const E_FLOOR: u32 = W_FLOOR as u32;
/// the WF1 instruction is served only with more than 20 accounts: a caller with fewer repeats its last one up to this
const MIN_ACCOUNTS: usize = MAX_ACCOUNTS + 1;

const CB: Address = Address::from_str_const("ComputeBudget111111111111111111111111111111");
const ATA: Address = Address::from_str_const("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const WSOL: Address = Address::from_str_const("So11111111111111111111111111111111111111112");
const SYSTEM: Address = Address::new_from_array([0u8; 32]);
const PROG: Address = Address::new_from_array([0x5A; 32]);
const STUB: Address = Address::new_from_array([0x5B; 32]);
const T22: Address = Address::new_from_array(TOKEN_2022);
const TOK: Address = Address::new_from_array(TOKEN);

fn so() -> Vec<u8> {
    let p = std::env::var("SNIPE_GUARD_SO").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../snipe-guard/release/snipe_guard.so").to_string());
    std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}
fn stub_so() -> Vec<u8> {
    // a program that returns success (source: ../stub; built once with the pinned toolchain; TEST ONLY, never deployed)
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/noop_stub.so");
    std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}
fn cu_limit(u: u32) -> Instruction { let mut d = vec![2u8]; d.extend(u.to_le_bytes()); Instruction { program_id: CB, accounts: vec![], data: d } }
fn cu_price(u: u64) -> Instruction { let mut d = vec![3u8]; d.extend(u.to_le_bytes()); Instruction { program_id: CB, accounts: vec![], data: d } }
fn ata_of(owner: &Address, mint: &Address, prog: &Address) -> Address { Address::find_program_address(&[owner.as_ref(), prog.as_ref(), mint.as_ref()], &ATA).0 }

struct Env { svm: LiteSVM, payer: Keypair }
#[derive(Debug)]
struct Out { err: Option<TransactionError>, cu: u64, total_cu: u64, logs: Vec<String>, fee: u64 }
impl Out {
    /// (instruction index, custom code) of a failed transaction
    /// (instruction index, the WF1 sub-reason 1..=6 when the code is a WF1 failure of this program, else the raw code)
    fn custom(&self) -> Option<(u8, u32)> { match &self.err { Some(TransactionError::InstructionError(i, InstructionError::Custom(c))) => Some((*i, wf1_idx(*c).map_or(*c, |x| x as u32))), _ => None } }
    fn raw(&self) -> Option<u32> { match &self.err { Some(TransactionError::InstructionError(_, InstructionError::Custom(c))) => Some(*c), _ => None } }
    /// Ok / Err(code) as the reference gives it, for the guard at instruction `ix`
    fn res(&self, ix: u8) -> Result<(), u32> { match (&self.err, self.custom()) { (None, _) => Ok(()), (_, Some((i, c))) if i == ix => Err(c), (e, _) => panic!("unexpected error {e:?}\n{}", self.logs.join("\n")) } }
}

impl Env {
    fn new() -> Env {
        let mut svm = LiteSVM::new();
        svm.add_program(PROG, &so()).unwrap();
        svm.add_program(STUB, &stub_so()).unwrap();
        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();
        svm.warp_to_slot(1_000);
        Env { svm, payer }
    }
    fn put(&mut self, k: Address, data: Vec<u8>, owner: Address) {
        let rent = self.svm.minimum_balance_for_rent_exemption(data.len());
        self.svm.set_account(k, Account { lamports: rent, data, owner, executable: false, rent_epoch: 0 }).unwrap();
    }
    /// a token account (170 bytes, the Token-2022 size with ImmutableOwner) holding `amount`
    fn token(&mut self, amount: u64, program: Address) -> Address {
        let k = Keypair::new().pubkey();
        let mut d = vec![0u8; 170];
        d[64..72].copy_from_slice(&amount.to_le_bytes());
        d[108] = 1; d[165] = 2;
        self.put(k, d, program);
        k
    }
    /// a bonding-curve-shaped account (151 bytes; virtual SOL at offset 16), owned by "pump" (any program)
    fn curve(&mut self, vsol: u64) -> Address {
        let k = Keypair::new().pubkey();
        let mut d = vec![0u8; 151];
        d[8..16].copy_from_slice(&1_000_000_000_000_000u64.to_le_bytes());
        d[16..24].copy_from_slice(&vsol.to_le_bytes());
        self.put(k, d, STUB);
        k
    }
    fn mint(&mut self, k: Address, decimals: u8, program: Address) {
        let mut d = vec![0u8; 82];
        d[44] = decimals; d[45] = 1;
        self.put(k, d, program);
    }
    /// the WF1 instruction as the engine builds it: the watched accounts, our own, the curve; repeats of the last account up to 21
    fn gix(&self, last: u64, t: u64, b: u64, watched: &[Address], own: Option<Address>, curve: Option<Address>) -> Instruction {
        let mut accs: Vec<Address> = watched.to_vec();
        let mut flags = 0;
        if let Some(o) = own { accs.push(o); flags |= WF1_F_OWN; }
        if let Some(c) = curve { accs.push(c); flags |= WF1_F_CURVE; }
        pad(Instruction { program_id: PROG, data: wf1_data(last, t, b, watched.len() as u8, flags), accounts: accs.into_iter().map(|k| AccountMeta::new_readonly(k, false)).collect() })
    }
    fn finish(&mut self, r: litesvm::types::TransactionResult) -> Out {
        self.svm.expire_blockhash();
        let pfx = format!("Program {PROG} consumed ");
        let (err, logs, total, fee) = match r { Ok(m) => (None, m.logs, m.compute_units_consumed, m.fee), Err(f) => (Some(f.err), f.meta.logs, f.meta.compute_units_consumed, f.meta.fee) };
        let cu = logs.iter().find_map(|l| l.strip_prefix(&pfx).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok())).unwrap_or(0);
        Out { err, cu, total_cu: total, logs, fee }
    }
    /// a signed legacy transaction of `ixs` (the guard at index 0 unless the caller puts something before it)
    fn send(&mut self, ixs: &[Instruction]) -> Out {
        let tx = Transaction::new(&[&self.payer], Message::new(ixs, Some(&self.payer.pubkey())), self.svm.latest_blockhash());
        let r = self.svm.send_transaction(tx);
        self.finish(r)
    }
    fn run(&mut self, ix: Instruction) -> Out { self.send(&[ix]) }
}

fn pad(mut ix: Instruction) -> Instruction { while ix.accounts.len() < MIN_ACCOUNTS { let l = ix.accounts.last().cloned().unwrap_or(AccountMeta::new_readonly(SYSTEM, false)); ix.accounts.push(l); } ix }

/// A v1 (SIMD-0385) transaction built BY HAND, byte for byte the engine's `build::compile_v1` + `sign_v1`: 0x81, header (3),
/// config mask (u32), blockhash, instruction count, address count, the addresses (writable signers, read-only signers, writable,
/// read-only; each in first-use order), the config values (priority fee u64 lamports, CU limit u32, loaded-accounts data limit u32:
/// a v1 transaction WITHOUT the last two gets 0 for them and fails), one 4-byte header per
/// instruction (program index, account count, data length u16), the payloads (account indices, data), then the signature over
/// everything before it.
fn v1_bytes(payer: &Keypair, ixs: &[Instruction], bh: [u8; 32], cu: u32, prio_fee: u64) -> Vec<u8> {
    const LOADED: u32 = 16 * 1024 * 1024;
    let mut order: Vec<Address> = vec![payer.pubkey()];
    let mut flags: std::collections::HashMap<Address, (bool, bool)> = [(payer.pubkey(), (true, true))].into();
    let mut add = |k: Address, s: bool, w: bool, order: &mut Vec<Address>| { let e = flags.entry(k).or_insert_with(|| { order.push(k); (false, false) }); e.0 |= s; e.1 |= w; };
    for ix in ixs { add(ix.program_id, false, false, &mut order); for a in &ix.accounts { add(a.pubkey, a.is_signer, a.is_writable, &mut order); } }
    let grp = |s: bool, w: bool| order.iter().filter(|k| flags[*k] == (s, w)).copied().collect::<Vec<_>>();
    let (ws, rs, wn, rn) = (grp(true, true), grp(true, false), grp(false, true), grp(false, false));
    let keys: Vec<Address> = [ws.clone(), rs.clone(), wn, rn.clone()].concat();
    assert!(keys.len() <= 64, "{} addresses", keys.len());
    let pos = |k: &Address| keys.iter().position(|x| x == k).unwrap() as u8;
    let mut b = vec![0x81, (ws.len() + rs.len()) as u8, rs.len() as u8, rn.len() as u8];
    b.extend(0b1111u32.to_le_bytes());
    b.extend(bh);
    b.push(ixs.len() as u8);
    b.push(keys.len() as u8);
    for k in &keys { b.extend(k.to_bytes()); }
    b.extend(prio_fee.to_le_bytes());
    b.extend(cu.to_le_bytes());
    b.extend(LOADED.to_le_bytes());
    for ix in ixs { b.push(pos(&ix.program_id)); b.push(ix.accounts.len() as u8); b.extend((ix.data.len() as u16).to_le_bytes()); }
    for ix in ixs { for a in &ix.accounts { b.push(pos(&a.pubkey)); } b.extend(&ix.data); }
    let sig = payer.sign_message(&b);
    b.extend(sig.as_ref());
    b
}

#[test]
fn every_error_path_in_order() {
    let mut e = Env::new();
    let holder = e.token(500, T22);
    let empty = e.token(0, T22);
    let missing = Keypair::new().pubkey();
    let own_missing = Keypair::new().pubkey();
    let own_full = e.token(7, T22);
    let curve = e.curve(40_000_000_000);
    let ok = e.gix(1_000, 500, 40_000_000_000, &[missing, holder], Some(own_missing), Some(curve));
    assert_eq!(ok.accounts.len(), 21);
    let o = e.run(ok.clone());
    assert!(o.err.is_none(), "{o:?}");
    // W_DATA (4): short data / n / flags, with everything else wrong too (a long-past slot)
    let bad = |f: &dyn Fn(&mut Instruction)| { let mut ix = ok.clone(); ix.data[1..9].copy_from_slice(&1u64.to_le_bytes()); f(&mut ix); ix };
    assert_eq!(e.run(bad(&|ix| ix.data.truncate(26))).res(0), Err(E_DATA));
    assert_eq!(e.run(bad(&|ix| ix.data.truncate(1))).res(0), Err(E_DATA));
    for n in [0u8, 41, 255] { assert_eq!(e.run(bad(&|ix| ix.data[25] = n)).res(0), Err(E_DATA), "n {n}"); }
    for f in [4u8, 7, 128] { assert_eq!(e.run(bad(&|ix| ix.data[26] = f)).res(0), Err(E_DATA), "flags {f}"); }
    // W_ACCOUNTS (5): fewer accounts than n + extras (before the holder check and the slot): n 40 + 2 declared, 30 passed
    let many: Vec<Address> = (0..40).map(|_| Keypair::new().pubkey()).collect();
    let mut ix = e.gix(1, 500, 0, &many, Some(own_missing), Some(curve));
    ix.accounts.truncate(30);
    assert_eq!(e.run(ix).res(0), Err(E_ACCOUNTS));
    let mut ix = e.gix(1, 500, 0, &many, Some(own_missing), Some(curve));
    ix.accounts.truncate(41);
    assert_eq!(e.run(ix).res(0), Err(E_ACCOUNTS));
    // W_HOLD (1): nobody holds >= T (before the slot: the deadline here is long past)
    assert_eq!(e.run(e.gix(1, 501, 0, &[missing, holder], Some(own_full), Some(curve))).res(0), Err(E_HOLD));
    assert_eq!(e.run(e.gix(1_000, 1, 0, &[missing, empty], None, None)).res(0), Err(E_HOLD));
    assert_eq!(e.run(e.gix(1_000, 0, 0, &[missing, empty], None, None)).res(0), Err(E_HOLD), "T 0 is read as 1");
    assert!(e.run(e.gix(1_000, 0, 0, &[holder], None, None)).err.is_none());
    // W_SLOT (2): Clock.slot = 1000, before our own holding and the floor
    assert!(e.run(e.gix(1_000, 500, 0, &[holder], None, None)).err.is_none());
    assert_eq!(e.run(e.gix(999, 500, u64::MAX, &[holder], Some(own_full), Some(curve))).res(0), Err(E_SLOT));
    // W_OWN (3): we already hold (before the floor)
    assert_eq!(e.run(e.gix(1_000, 500, u64::MAX, &[holder], Some(own_full), Some(curve))).res(0), Err(E_OWN));
    assert!(e.run(e.gix(1_000, 500, 0, &[holder], Some(empty), None)).err.is_none(), "our account exists and is empty");
    assert!(e.run(e.gix(1_000, 500, 0, &[holder], Some(own_missing), None)).err.is_none(), "our account does not exist");
    // W_FLOOR (6): equal passes, one lamport under fails, no curve account fails
    assert!(e.run(e.gix(1_000, 500, 40_000_000_000, &[holder], None, Some(curve))).err.is_none());
    assert_eq!(e.run(e.gix(1_000, 500, 40_000_000_001, &[holder], None, Some(curve))).res(0), Err(E_FLOOR));
    assert_eq!(e.run(e.gix(1_000, 500, 40_000_000_001, &[holder], Some(own_missing), Some(curve))).res(0), Err(E_FLOOR));
    assert_eq!(e.run(e.gix(1_000, 500, 1, &[holder], Some(own_missing), Some(missing))).res(0), Err(E_FLOOR));
    // THE CODES AS THE CHAIN SHOWS THEM: this program's opaque codes of kind wf1 (never the plain 1..6, never an old kind's code)
    let o = e.run(e.gix(1_000, 501, 0, &[holder], None, None));
    assert_eq!(o.raw(), Some(wf1_code(W_HOLD)));
    assert_eq!(decode(wf1_code(W_HOLD)), Some(Fail::new(K_WF1, W_HOLD)));
    let codes: Vec<u32> = (W_HOLD..=W_FLOOR).map(wf1_code).collect();
    println!("WF1 error codes on chain: {}", (W_HOLD..=W_FLOOR).map(|i| format!("{i} = {:#010x}", wf1_code(i))).collect::<Vec<_>>().join(", "));
    assert!(codes.iter().all(|c| *c > 6 && wf1_idx(*c).is_some()));
    // later slots: the same instruction fails with 2 once the slot passed
    e.svm.warp_to_slot(1_001);
    assert_eq!(e.run(ok).res(0), Err(E_SLOT));
}

/// WHAT STAYS AS IT WAS. No AUTH on WF1 (the payer here is in no list). With 20 accounts or fewer op 0x57 is an unknown op (after
/// AUTH, as any unknown op of v0.2). With more than 20 accounts every other op still gets ACCTS / too_many.
#[test]
fn old_answers_unchanged_around_wf1() {
    let mut e = Env::new();
    let holder = e.token(500, T22);
    // 20 accounts or fewer: the old dispatch, where 0x57 is an unknown op (DATA / op, v0.2's answer to any unknown op)
    let mut ix = e.gix(1_000, 500, 0, &[holder], None, None);
    ix.accounts.truncate(20);
    assert_eq!(e.run(ix.clone()).raw().and_then(decode), Some(Fail::new(K_DATA, D_OP)));
    ix.accounts.truncate(1);
    assert_eq!(e.run(ix.clone()).raw().and_then(decode), Some(Fail::new(K_DATA, D_OP)));
    ix.accounts.clear();
    assert_eq!(e.run(ix).raw().and_then(decode), Some(Fail::new(K_DATA, D_OP)));
    // more than 20 accounts, any op but WF1 (and no data at all): ACCTS / too_many, as v0.2 answered
    for op in [OP_ASSERT, OP_AL_INIT, OP_AL_ADD, OP_AL_REMOVE, OP_AL_ADMIN, 0x00, 0x01, 0xff] {
        let mut ix = e.gix(1_000, 500, 0, &[holder], None, None);
        ix.data[0] = op;
        assert_eq!(e.run(ix).raw().and_then(decode), Some(Fail::new(K_ACCTS, X_MANY)), "op {op:#x}");
    }
    let mut ix = e.gix(1_000, 500, 0, &[holder], None, None);
    ix.data.clear();
    assert_eq!(e.run(ix).raw().and_then(decode), Some(Fail::new(K_ACCTS, X_MANY)));
}

#[test]
fn owners_and_sizes() {
    let mut e = Env::new();
    let t22 = e.token(900, T22);
    let classic = e.token(900, TOK);
    let foreign = e.token(900, STUB);
    let system = e.token(900, SYSTEM);
    for (k, want) in [(t22, Ok(())), (classic, Ok(())), (foreign, Err(E_HOLD)), (system, Err(E_HOLD))] {
        assert_eq!(e.run(e.gix(1_000, 900, 0, &[k], None, None)).res(0), want);
    }
    // 72 bytes is the smallest token account the check reads; 71 is skipped
    for (len, want) in [(72usize, Ok(())), (71, Err(E_HOLD)), (64, Err(E_HOLD)), (0, Err(E_HOLD))] {
        let k = Keypair::new().pubkey();
        let mut d = vec![0u8; 80];
        d[64..72].copy_from_slice(&900u64.to_le_bytes());
        d.truncate(len);
        e.put(k, d, T22);
        assert_eq!(e.run(e.gix(1_000, 900, 0, &[k], None, None)).res(0), want, "len {len}");
    }
    // the classic 165-byte account too
    let k = Keypair::new().pubkey();
    let mut d = vec![0u8; 165]; d[64..72].copy_from_slice(&u64::MAX.to_le_bytes());
    e.put(k, d, TOK);
    assert!(e.run(e.gix(1_000, u64::MAX, 0, &[k], None, None)).err.is_none());
}

#[test]
fn forty_accounts_missing_skipped_and_compute_units() {
    let mut e = Env::new();
    let missing: Vec<Address> = (0..40).map(|_| Keypair::new().pubkey()).collect();
    let own = Keypair::new().pubkey();
    let curve = e.curve(46_000_000_000);
    let holder = e.token(31_000_000_000, T22);
    // THE FAILING TRY: 40 watched accounts, none exists (nobody bought): error 1
    let o = e.run(e.gix(1_001, 31_000_000_000, 46_000_000_000, &missing, Some(own), Some(curve)));
    assert_eq!(o.res(0), Err(E_HOLD));
    let cu_fail = o.cu;
    // 40 existing EMPTY token accounts (every wallet holds an account, none holds T): the dearest failing path
    let empties: Vec<Address> = (0..40).map(|_| e.token(1, T22)).collect();
    let o = e.run(e.gix(1_001, 31_000_000_000, 46_000_000_000, &empties, Some(own), Some(curve)));
    assert_eq!(o.res(0), Err(E_HOLD));
    let cu_fail_empties = o.cu;
    // the holder at every position of 40: passes; CU at the first and at the last
    let (mut cu_first, mut cu_last) = (0, 0);
    for pos in 0..40 {
        let mut w = missing.clone(); w[pos] = holder;
        let o = e.run(e.gix(1_001, 31_000_000_000, 46_000_000_000, &w, Some(own), Some(curve)));
        assert!(o.err.is_none(), "pos {pos}: {o:?}");
        if pos == 0 { cu_first = o.cu; }
        if pos == 39 { cu_last = o.cu; }
        // n one short of the holder's position: not looked at
        if pos > 0 {
            let mut ix = e.gix(1_001, 31_000_000_000, 46_000_000_000, &w, Some(own), Some(curve));
            ix.data[25] = pos as u8;
            // (the accounts after n are then read as "own" and "curve": own = a missing account or the holder itself)
            let r = e.run(ix).res(0);
            assert_eq!(r, Err(E_HOLD), "pos {pos}");
        }
    }
    // extra accounts after the ones the program reads are ignored
    let mut ix = e.gix(1_001, 31_000_000_000, 46_000_000_000, &[holder], Some(own), Some(curve));
    for k in &missing { ix.accounts.push(AccountMeta::new_readonly(*k, false)); }
    assert!(e.run(ix).err.is_none());
    // the same account listed twice (a duplicate in the serialized input) reads as its original
    let o = e.run(e.gix(1_001, 31_000_000_000, 46_000_000_000, &[missing[0], missing[0], holder, holder], Some(own), Some(curve)));
    assert!(o.err.is_none(), "{o:?}");
    let o = e.run(e.gix(1_001, 31_000_000_000, 46_000_000_000, &[missing[0], missing[0], missing[1]], Some(missing[0]), Some(curve)));
    assert_eq!(o.res(0), Err(E_HOLD));
    let o = e.run(e.gix(1_001, 31_000_000_000, 0, &[holder, missing[0]], Some(holder), Some(curve)));
    assert_eq!(o.res(0), Err(E_OWN), "own = the holder's account (a duplicate): it holds");
    println!("CU guard, n = 40, flags 3:");
    println!("  FAIL  error 1, 40 accounts that do not exist      {cu_fail:>6}");
    println!("  FAIL  error 1, 40 existing accounts below T        {cu_fail_empties:>6}");
    println!("  PASS  holder first of 40                           {cu_first:>6}");
    println!("  PASS  holder last of 40 (the guard part of a fill) {cu_last:>6}");
    println!("program size: {} bytes", so().len());
    assert!(cu_fail <= 1_100, "the failing path costs {cu_fail} CU (target <= ~1,100; standalone wf1-guard: 891)");
    println!("standalone wf1-guard for comparison: FAIL 891 / 991, PASS 1,092");
    assert!(cu_fail_empties <= 1_500 && cu_last <= 1_500, "{cu_fail_empties} / {cu_last}");
}

/// a deterministic generator (xorshift64*)
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { self.0 ^= self.0 >> 12; self.0 ^= self.0 << 25; self.0 ^= self.0 >> 27; self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) }
    fn below(&mut self, n: u64) -> u64 { self.next() % n }
}

/// THE BUILT PROGRAM == THE REFERENCE on random instructions (data, account kinds, duplicates, counts, slots)
#[test]
fn differential_against_the_reference() {
    let mut e = Env::new();
    let mut r = Rng(0x5eed_0f_a_9a4d);
    // a pool of accounts of every kind: (address, owner, data)
    let mut pool: Vec<(Address, [u8; 32], Vec<u8>)> = Vec::new();
    for i in 0..48u64 {
        let owner = match i % 6 { 0 | 1 => T22, 2 => TOK, 3 => STUB, _ => SYSTEM };
        let len = match i % 8 { 0..=3 => 170, 4 => 165, 5 => 72, 6 => 71, _ => 0 } as usize;
        let mut d = vec![0u8; len.max(80)];
        let amount = match i % 5 { 0 => 0, 1 => 1, 2 => 1_000, 3 => 31_000_000_000, _ => u64::MAX };
        d[64..72].copy_from_slice(&amount.to_le_bytes());
        d[16..24].copy_from_slice(&(30_000_000_000 + i * 1_000_000_000).to_le_bytes());
        d.truncate(len);
        let k = Keypair::new().pubkey();
        if len > 0 || owner != SYSTEM { e.put(k, d.clone(), owner); }
        // an account that was never created is system-owned with no data
        let (owner, d) = if len == 0 && owner == SYSTEM { ([0u8; 32], vec![]) } else { (owner.to_bytes(), d) };
        pool.push((k, owner, d));
    }
    let (mut n_ok, mut by_code) = (0u32, [0u32; 7]);
    for case in 0..400 {
        let n_decl = match r.below(10) { 0 => 0, 1 => 41 + r.below(3) as u8, 2 => 40, _ => 1 + r.below(40) as u8 };
        let flags = if r.below(12) == 0 { 4 + r.below(4) as u8 } else { r.below(4) as u8 };
        let extras = (flags & 1) as usize + ((flags >> 1) & 1) as usize;
        let n_acc = match r.below(8) { 0 => r.below(4) as usize, 1 => (n_decl as usize + extras).saturating_sub(1), 2 => n_decl as usize + extras + 3, 3 => 21 + r.below(12) as usize, _ => n_decl as usize + extras }.min(60);
        let picks: Vec<usize> = (0..n_acc).map(|_| r.below(if case % 3 == 0 { 6 } else { 48 }) as usize).collect();
        let t = match r.below(5) { 0 => 0, 1 => 1, 2 => 1_000, 3 => 31_000_000_000, _ => u64::MAX };
        let b = 30_000_000_000 + r.below(50) * 1_000_000_000;
        let last = 995 + r.below(10);
        let mut d = wf1_data(last, t, b, n_decl, flags);
        // (an empty instruction or another op is not WF1's: old_answers_unchanged_around_wf1)
        match r.below(15) { 0 => d.truncate(1 + r.below(26) as usize), 2 => d.push(9), _ => {} }
        // (served with more than 20 accounts only: the last pick is repeated up to 21, on both sides)
        let mut picks = picks;
        if picks.is_empty() { picks.push(0); }
        while picks.len() < MIN_ACCOUNTS { let l = *picks.last().unwrap(); picks.push(l); }
        let ix = Instruction { program_id: PROG, data: d.clone(), accounts: picks.iter().map(|i| AccountMeta::new_readonly(pool[*i].0, false)).collect() };
        let accs: Vec<WAcc> = picks.iter().map(|i| WAcc { owner: &pool[*i].1, data: &pool[*i].2 }).collect();
        let want = wf1_check(&d, &accs, 1_000).map_err(|x| x as u32);
        let got = e.run(ix).res(0);
        assert_eq!(got, want, "case {case}: n {n_decl} flags {flags} accounts {n_acc} t {t} b {b} last {last} data {} bytes", d.len());
        match want { Ok(()) => n_ok += 1, Err(c) => by_code[c as usize] += 1 }
    }
    println!("differential: 400 cases equal; ok {n_ok}, errors 1..6 = {:?}", &by_code[1..]);
    assert!(n_ok > 10 && by_code[1..].iter().all(|n| *n > 0), "every outcome must be exercised: ok {n_ok} {by_code:?}");
}

/// the instructions of one try after the guard, as the engine builds them: the NON-idempotent Token-2022 account creation of our
/// wallet for the mint, the idempotent WSOL account creation, the pump buy (here: the stand-in program with the buy's 17 accounts
/// and 25 data bytes), the tip transfer
fn try_tail(e: &mut Env, mint: Address, curve: Address, tip_to: Address) -> Vec<Instruction> {
    let user = e.payer.pubkey();
    let ata = |payer: Address, owner: Address, mint: Address, prog: Address, idem: u8| Instruction { program_id: ATA, data: vec![idem], accounts: vec![AccountMeta::new(payer, true),
        AccountMeta::new(ata_of(&owner, &mint, &prog), false), AccountMeta::new_readonly(owner, false), AccountMeta::new_readonly(mint, false), AccountMeta::new_readonly(SYSTEM, false), AccountMeta::new_readonly(prog, false)] };
    let k = |b: u8| Address::new_from_array([b; 32]);
    let ro = |a: Address| AccountMeta::new_readonly(a, false);
    let rw = |a: Address| AccountMeta::new(a, false);
    let buy = Instruction { program_id: STUB, data: { let mut d = vec![0xAB; 8]; d.extend(1_000_000_000u64.to_le_bytes()); d.extend(27_000_000_000u64.to_le_bytes()); d.push(0); d }, accounts: vec![
        ro(k(0xA0)), ro(mint), ro(WSOL), ro(T22), ro(TOK), rw(curve), rw(ata_of(&curve, &mint, &T22)), rw(ata_of(&curve, &WSOL, &TOK)), AccountMeta::new(user, true), rw(ata_of(&user, &mint, &T22)),
        rw(ata_of(&user, &WSOL, &TOK)), rw(k(0xA1)), ro(k(0xA2)), rw(k(0xA3)), ro(SYSTEM), ro(k(0xA4)), ro(STUB)] };
    assert_eq!((buy.accounts.len(), buy.data.len()), (17, 25));
    let tip = Instruction { program_id: SYSTEM, data: { let mut d = vec![2u8, 0, 0, 0]; d.extend(1_000_000u64.to_le_bytes()); d }, accounts: vec![AccountMeta::new(user, true), AccountMeta::new(tip_to, false)] };
    vec![ata(user, user, mint, T22, 0), ata(user, user, WSOL, TOK, 1), buy, tip]
}

/// THE FULL TRY in the v1 format (SPEC 9.5): guard with 40 watched accounts + our account + the curve, account creation, the buy
/// stand-in, the tip; CU limit and priority fee in the v1 header (no compute-budget instruction). Built by hand, read back by the
/// agave crates (wire decode, sanitize, signature), executed.
#[test]
fn full_try_v1_forty_wallets() {
    let mut e = Env::new();
    assert!(LiteSVM::mainnet_feature_set().is_active(&agave_feature_set::enable_tx_v1::id()), "v1 is not in LiteSVM's mainnet feature list");
    let user = e.payer.pubkey();
    let mint = Keypair::new().pubkey();
    e.mint(mint, 6, T22);
    e.mint(WSOL, 9, TOK);
    let curve = e.curve(46_000_000_000);
    let tip_to = Keypair::new().pubkey();
    e.svm.airdrop(&tip_to, 1_000_000_000).unwrap();
    // 40 watched = the derived accounts of 40 wallets for this mint; wallet 17 bought (its account holds T)
    let wallets: Vec<Address> = (0..40).map(|_| Keypair::new().pubkey()).collect();
    let watched: Vec<Address> = wallets.iter().map(|w| ata_of(w, &mint, &T22)).collect();
    let own = ata_of(&user, &mint, &T22);
    let t = 31_000_000_000u64;
    let build = |e: &mut Env, last: u64| -> Vec<Instruction> { let mut v = vec![e.gix(last, t, 46_000_000_000, &watched, Some(own), Some(curve))]; v.extend(try_tail(e, mint, curve, tip_to)); v };

    // 1. nobody bought: the try fails at the guard (instruction 0, error 1); only the fee is paid
    let ixs = build(&mut e, 1_001);
    let raw = v1_bytes(&e.payer, &ixs, e.svm.latest_blockhash().to_bytes(), 65_000, 1_000);
    let tx: VersionedTransaction = wincode::deserialize(&raw).expect("the agave crates decode the hand-built v1 bytes");
    assert_eq!(wincode::serialize(&tx).unwrap(), raw, "decode -> encode gives the same bytes");
    tx.sanitize().expect("sanitize");
    assert_eq!(tx.verify_with_results(), vec![true], "the signature covers the message as the runtime checks it");
    assert!(matches!(tx.message, solana_message::VersionedMessage::V1(_)));
    let n_keys = tx.message.static_account_keys().len();
    let bal0 = e.svm.get_balance(&user).unwrap();
    let r = e.svm.send_transaction(tx);
    let o = e.finish(r);
    assert_eq!(o.custom(), Some((0, E_HOLD)), "{o:?}");
    let fee_fail = bal0 - e.svm.get_balance(&user).unwrap();
    assert!(e.svm.get_account(&own).is_none(), "nothing was created");
    let (cu_fail, size) = (o.total_cu, raw.len());

    // 2. wallet 17 bought: the guard passes, the account is created, the buy stand-in and the tip run
    let mut d = vec![0u8; 170]; d[64..72].copy_from_slice(&t.to_le_bytes());
    e.put(watched[17], d, T22);
    let ixs = build(&mut e, 1_001);
    let raw = v1_bytes(&e.payer, &ixs, e.svm.latest_blockhash().to_bytes(), 65_000, 1_000);
    let tx: VersionedTransaction = wincode::deserialize(&raw).unwrap();
    let tip0 = e.svm.get_balance(&tip_to).unwrap();
    let r = e.svm.send_transaction(tx);
    let o = e.finish(r);
    assert!(o.err.is_none(), "{o:?}");
    assert_eq!(e.svm.get_account(&own).map(|a| a.owner), Some(T22), "our token account exists now");
    assert_eq!(e.svm.get_balance(&tip_to).unwrap() - tip0, 1_000_000, "the tip moved");
    let (cu_pass_guard, cu_pass_total) = (o.cu, o.total_cu);

    // 3. the same try again: our account exists (empty) -> the guard passes, the NON-idempotent creation fails (instruction 1)
    let ixs = build(&mut e, 1_001);
    let raw = v1_bytes(&e.payer, &ixs, e.svm.latest_blockhash().to_bytes(), 65_000, 1_000);
    let r = e.svm.send_transaction(wincode::deserialize::<VersionedTransaction>(&raw).unwrap());
    let o = e.finish(r);
    assert!(matches!(o.err, Some(TransactionError::InstructionError(1, _))), "{o:?}");
    // 4. our account holds tokens -> error 3 at the guard
    let mut d = e.svm.get_account(&own).unwrap().data; d[64..72].copy_from_slice(&5u64.to_le_bytes());
    e.put(own, d, T22);
    let ixs = build(&mut e, 1_001);
    let raw = v1_bytes(&e.payer, &ixs, e.svm.latest_blockhash().to_bytes(), 65_000, 1_000);
    let r = e.svm.send_transaction(wincode::deserialize::<VersionedTransaction>(&raw).unwrap());
    assert_eq!(e.finish(r).custom(), Some((0, E_OWN)));

    println!("V1 TRY (40 watched + own + curve; guard, create, WSOL create, buy stand-in 17 accounts / 25 bytes, tip):");
    println!("  size {size} bytes, {n_keys} account keys (v1 limits: 4096 bytes, 64 keys); legacy / v0 limit is 1232 bytes");
    println!("  FAIL at the guard: {cu_fail} CU in total, fee paid {fee_fail} lamports (5,000 + the header's priority fee 1,000)");
    println!("  FILL shape: guard {cu_pass_guard} CU (standalone: 1,092); whole tx {cu_pass_total} CU with the buy stand-in (the real pump buy adds its own ~45-50K)");
    assert!(size <= 4096 && n_keys <= 64);
    assert_eq!(fee_fail, 6_000);
}

/// THE LEGACY FALLBACK: the same try as a legacy transaction (compute-budget instructions first, the guard at index 2): how many
/// watched accounts fit in 1232 bytes, and that it runs
#[test]
fn full_try_legacy_fallback_size() {
    let mut e = Env::new();
    let user = e.payer.pubkey();
    let mint = Keypair::new().pubkey();
    e.mint(mint, 6, T22);
    e.mint(WSOL, 9, TOK);
    let curve = e.curve(46_000_000_000);
    let tip_to = Keypair::new().pubkey();
    e.svm.airdrop(&tip_to, 1_000_000_000).unwrap();
    let own = ata_of(&user, &mint, &T22);
    let watched: Vec<Address> = (0..40).map(|_| ata_of(&Keypair::new().pubkey(), &mint, &T22)).collect();
    let size_of = |e: &mut Env, n: usize| -> (usize, Vec<Instruction>) {
        let mut v = vec![cu_limit(65_000), cu_price(1_000), e.gix(1_001, 31_000_000_000, 46_000_000_000, &watched[..n], Some(own), Some(curve))];
        v.extend(try_tail(e, mint, curve, tip_to));
        let tx = Transaction::new(&[&e.payer], Message::new(&v, Some(&e.payer.pubkey())), e.svm.latest_blockhash());
        (wincode::serialize(&VersionedTransaction::from(tx)).unwrap().len(), v)
    };
    let mut fit = 0;
    for n in 1..=40 { if size_of(&mut e, n).0 <= 1232 { fit = n; } }
    let (bytes, _) = size_of(&mut e, fit);
    println!("LEGACY TRY: {fit} watched accounts fit ({bytes} bytes of 1232); one more = {} bytes", size_of(&mut e, fit + 1).0);
    assert!((6..=20).contains(&fit), "{fit}");
    // it runs: fails at the guard (instruction 2) while nobody holds; fills once a watched account holds T
    let (_, ixs) = size_of(&mut e, fit);
    assert_eq!(e.send(&ixs).custom(), Some((2, E_HOLD)));
    let mut d = vec![0u8; 170]; d[64..72].copy_from_slice(&31_000_000_000u64.to_le_bytes());
    e.put(watched[fit - 1], d, T22);
    let (_, ixs) = size_of(&mut e, fit);
    let o = e.send(&ixs);
    assert!(o.err.is_none(), "{o:?}");
    println!("  legacy fill shape: guard {} CU, whole tx {} CU with the buy stand-in, fee {} lamports", o.cu, o.total_cu, o.fee);
}

/// the engine's own v1 bytes (dip62 `build::compile_v1` + `sign_v1`, written by its test `wf1_v1_fixture` into
/// fixtures/engine_v1_try.hex): the agave crates decode them, the signature verifies, the layout is the try's
#[test]
fn engine_v1_fixture_decodes_and_verifies() {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/wf1/engine_v1_try.hex");
    let hex = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let raw: Vec<u8> = hex.trim().as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
    let tx: VersionedTransaction = wincode::deserialize(&raw).expect("decode");
    assert_eq!(wincode::serialize(&tx).unwrap(), raw);
    tx.sanitize().expect("sanitize");
    assert_eq!(tx.verify_with_results(), vec![true]);
    let solana_message::VersionedMessage::V1(m) = &tx.message else { panic!("not v1") };
    m.validate().expect("validate");
    println!("engine v1 fixture: {} bytes, {} keys, {} instructions, CU limit {:?}, priority fee {:?}", raw.len(), m.account_keys.len(), m.instructions.len(), m.config.compute_unit_limit, m.config.priority_fee);
    assert_eq!(m.instructions[0].data[0], OP_WF1, "the WF1 instruction of snipe-guard is the first instruction");
    assert_eq!(m.instructions[0].data.len(), WF1_DATA_LEN);
    assert_eq!(m.instructions[0].accounts.len(), m.instructions[0].data[25] as usize + 2);
}
