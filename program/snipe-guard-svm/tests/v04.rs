//! v0.4 (dip68) SVM tests: the 4th compiled wallet EPykqBmD… (the AMS trading wallet of Dec 2026) on the BUILT v0.4 file, with the
//! BUILT v0.3 file (the program on chain) loaded next to it in the same LiteSVM (mainnet features, sigverify off: a wallet "signs"
//! by the header flag; nothing else is checked by the program):
//!   - CROWDEXIT's ASSERT signed by EPykqB… WITHOUT the allowlist PDA: deadline only; deadline + 8 floors with 0 / 1 / 2 below pass
//!     (k = 3: max_viol 2), 3 and 8 below abort with the floors code (decoded: kind floors, cnt), a never-created / closed /
//!     foreign-owned floor account counts as 0, n = 3 with max_viol 2 (the smallest set that can fail), the deadline before the floors
//!   - AUTH: the four compiled wallets pass, a near miss of each (one of its four 8-byte words changed) and strangers fail, EPykqB…
//!     not signing fails; on v0.3 EPykqB… fails AUTH (why the upgrade)
//!   - differential: v0.3 and v0.4 give the same answer AND the same compute units on random ASSERT / WF1 / admin / unknown-op
//!     instructions (the only differences: EPykqB…'s own ASSERT, and a few CU more on a stranger's AUTH); every ASSERT of a compiled
//!     wallet on v0.4 equals the reference (`snipe_guard::logic::auth` + `assert_checks`)
//!   - the CU table (v0.4, v0.3 beside it, and the no-upgrade alternative: EPykqB… via the allowlist PDA on v0.3) and the bytes the
//!     guard instruction adds to a transaction vs the Lighthouse slot deadline it replaces
//! Files: $SNIPE_GUARD_SO_V04 (default ../snipe-guard/release/snipe_guard_v04.so), $SNIPE_GUARD_SO_V03 (default …/snipe_guard_v03.so).
//! Run: bash program/snipe-guard/test_local.sh (with SNIPE_GUARD_SO=…/release/snipe_guard_v04.so for svm.rs / wf1.rs too)
use litesvm::LiteSVM;
use snipe_guard::client::{al_edit_data, al_init_data, decode, wf1_data, Guard};
use snipe_guard::logic::*;
use solana_account::Account;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_instruction_error::InstructionError;
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::{versioned::VersionedTransaction, Transaction};
use solana_transaction_error::TransactionError;

const CB: Address = Address::from_str_const("ComputeBudget111111111111111111111111111111");
const LIGHTHOUSE: Address = Address::from_str_const("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95");
/// v0.4 and v0.3 side by side
const P4: Address = Address::new_from_array([0x5A; 32]);
const P3: Address = Address::new_from_array([0x5C; 32]);
const LOADER: Address = Address::new_from_array(LOADER_V3);
/// the 4th compiled wallet (v0.4) and the first (AMS of v0.2 / v0.3)
const NEW: Address = Address::from_str_const("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x");
const OLD: Address = Address::from_str_const("EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR");
const M: u64 = 1_000_000 * UNIT; // one million tokens
const SLOT: u64 = 1_000;

fn file(var: &str, default: &str) -> Vec<u8> {
    let p = std::env::var(var).unwrap_or_else(|_| format!("{}/../snipe-guard/release/{default}", env!("CARGO_MANIFEST_DIR")));
    std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}
fn cu_limit(u: u32) -> Instruction { let mut d = vec![2u8]; d.extend(u.to_le_bytes()); Instruction { program_id: CB, accounts: vec![], data: d } }
fn programdata(p: &Address) -> Address { Address::find_program_address(&[p.as_ref()], &LOADER).0 }
fn list_addr(p: &Address) -> (Address, u8) { Address::find_program_address(&[&AL_SEED], p) }
fn dl(slot: u64) -> Guard { Guard { deadline: Some(slot), ..Default::default() } }
fn ff(kind: u8, idx: u8, cnt: u8, gap: u8) -> Fail { Fail { kind, idx, cnt, gap } }

struct Env { svm: LiteSVM, ua: Keypair, payer: Keypair, stranger: Keypair }
#[derive(Debug, Clone)]
struct Out { err: Option<TransactionError>, cu: u64, ret: Vec<u8>, logs: Vec<String> }
impl Out {
    /// the decoded failure at instruction 1 (after the CU-limit instruction)
    fn fail(&self) -> Option<Fail> { match &self.err { Some(TransactionError::InstructionError(1, InstructionError::Custom(c))) => decode(*c), _ => None } }
    fn ok(&self) -> bool { self.err.is_none() }
    /// a comparable answer: Ok(return data) or the transaction error
    fn answer(&self) -> Result<Vec<u8>, TransactionError> { match &self.err { None => Ok(self.ret.clone()), Some(e) => Err(e.clone()) } }
}

impl Env {
    fn new() -> Env {
        let mut svm = LiteSVM::new().with_sigverify(false);
        svm.add_program(P4, &file("SNIPE_GUARD_SO_V04", "snipe_guard_v04.so")).unwrap();
        svm.add_program(P3, &file("SNIPE_GUARD_SO_V03", "snipe_guard_v03.so")).unwrap();
        let ua = Keypair::new();
        for p in [P3, P4] {
            let pd = programdata(&p);
            let mut acc = svm.get_account(&pd).unwrap();
            acc.data[12] = 1;
            acc.data[13..45].copy_from_slice(&ua.pubkey().to_bytes());
            svm.set_account(pd, acc).unwrap();
        }
        let (payer, stranger) = (Keypair::new(), Keypair::new());
        for w in COMPILED { svm.airdrop(&Address::new_from_array(w), 10_000_000_000).unwrap(); }
        for k in [ua.pubkey(), payer.pubkey(), stranger.pubkey()] { svm.airdrop(&k, 10_000_000_000).unwrap(); }
        svm.warp_to_slot(SLOT);
        Env { svm, ua, payer, stranger }
    }
    fn put(&mut self, k: Address, data: Vec<u8>, owner: Address) {
        let lamports = self.svm.minimum_balance_for_rent_exemption(data.len()).max(1);
        self.svm.set_account(k, Account { lamports, data, owner, executable: false, rent_epoch: 0 }).unwrap();
    }
    /// a token account (170 bytes, Token-2022 size) of `program` holding `amount`; state byte 108 = `state`
    fn token_st(&mut self, amount: u64, program: [u8; 32], state: u8) -> Address {
        let k = Keypair::new().pubkey();
        let mut d = vec![0u8; 170];
        d[64..72].copy_from_slice(&amount.to_le_bytes());
        d[108] = state; d[165] = 2;
        self.put(k, d, Address::new_from_array(program));
        k
    }
    fn token(&mut self, amount: u64) -> Address { self.token_st(amount, TOKEN_2022, 1) }
    fn set_amount(&mut self, k: &Address, amount: u64) {
        let mut a = self.svm.get_account(k).unwrap();
        a.data[64..72].copy_from_slice(&amount.to_le_bytes());
        self.svm.set_account(*k, a).unwrap();
    }
    /// what the program reads as account `k`'s balance (closed / never created / not a token account = 0)
    fn amount(&self, k: &Address) -> u64 {
        self.svm.get_account(k).map_or(0, |a| token_amount(a.owner.to_bytes() == TOKEN || a.owner.to_bytes() == TOKEN_2022, &a.data))
    }
    /// the ASSERT instruction for program `p` (the client's encoder: a compiled wallet carries no list)
    fn gix(&self, p: Address, g: &Guard, wallet: Address, list: Option<Address>) -> Instruction {
        Instruction { program_id: p, data: g.data(), accounts: g.accounts(wallet.to_bytes(), list.map(|l| l.to_bytes())).into_iter()
            .map(|(k, s, w)| AccountMeta { pubkey: Address::new_from_array(k), is_signer: s, is_writable: w }).collect() }
    }
    /// one transaction [CU limit, ix] paid by `payer` (unsigned: sigverify is off); CU = the consumption logged for `ix`'s program
    fn send_ix(&mut self, payer: &Address, ix: Instruction) -> Out {
        let p = ix.program_id;
        let mut tx = Transaction::new_unsigned(Message::new(&[cu_limit(200_000), ix], Some(payer)));
        tx.message.recent_blockhash = self.svm.latest_blockhash();
        let r = self.svm.send_transaction(tx);
        self.svm.expire_blockhash();
        let pfx = format!("Program {p} consumed ");
        let (err, logs, ret) = match r { Ok(m) => (None, m.logs, m.return_data.data), Err(f) => (Some(f.err), f.meta.logs, vec![]) };
        let cu = logs.iter().find_map(|l| l.strip_prefix(&pfx).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok())).unwrap_or(0);
        Out { err, cu, ret, logs }
    }
    /// the same with the allowlist PDA appended by hand (the host encoder is v0.4's: it never appends the list for EPykqB…, which
    /// is compiled in there; v0.3 on chain needs it)
    fn gix_listed(&self, p: Address, g: &Guard, wallet: Address, list: Address) -> Instruction {
        let mut ix = self.gix(p, g, wallet, None);
        ix.accounts.push(AccountMeta::new_readonly(list, false));
        ix
    }
    /// ASSERT on program `p`, signed by `wallet`, which pays
    fn run(&mut self, p: Address, g: &Guard, wallet: Address) -> Out { let ix = self.gix(p, g, wallet, None); self.send_ix(&wallet, ix) }
    /// INIT the allowlist of program `p` (admin = the upgrade authority here) and ADD `wallet`
    fn list_with(&mut self, p: Address, wallet: Address) -> Address {
        let (l, bump) = list_addr(&p);
        let lamports = self.svm.minimum_balance_for_rent_exemption(AL_LEN);
        let ua = self.ua.pubkey();
        let init = Instruction { program_id: p, data: al_init_data(bump, ua.to_bytes(), lamports), accounts: vec![
            AccountMeta::new(self.payer.pubkey(), true), AccountMeta::new(l, false), AccountMeta::new_readonly(ua, true),
            AccountMeta::new_readonly(programdata(&p), false), AccountMeta::new_readonly(Address::new_from_array(SYSTEM), false)] };
        let o = self.send_ix(&self.payer.pubkey(), init);
        assert!(o.ok(), "init {p}: {o:?}");
        let add = Instruction { program_id: p, data: al_edit_data(OP_AL_ADD, wallet.to_bytes()), accounts: vec![AccountMeta::new_readonly(ua, true), AccountMeta::new(l, false)] };
        let o = self.send_ix(&ua, add);
        assert!(o.ok(), "add {p}: {o:?}");
        l
    }
}

/// floors at 90% of what each holder holds (`held` in millions of tokens), in whole tokens
fn floors90(accts: &[Address], held: &[u64]) -> Vec<([u8; 32], u32)> {
    accts.iter().zip(held).map(|(k, x)| (k.to_bytes(), (x * 900_000) as u32)).collect()
}

#[test]
fn new_wallet_crowdexit_k_of_n_without_the_list() {
    let mut e = Env::new();
    let w = NEW;
    // deadline only (Clock.slot = 1000)
    let o = e.run(P4, &dl(SLOT), w);
    assert!(o.ok(), "{o:?}");
    assert_eq!(e.run(P4, &dl(SLOT - 1), w).fail(), Some(ff(K_DEADLINE, 0, 0, 1)), "AUTH passes, then the deadline is checked");
    // CROWDEXIT: 8 holders, floors at 90%, k = 3 (abort when >= 3 below) = max_viol 2
    let held = [40u64, 30, 25, 20, 15, 12, 11, 10];
    let hs: Vec<Address> = held.iter().map(|x| e.token(x * M)).collect();
    let g = Guard { deadline: Some(SLOT + 2), floors: floors90(&hs, &held), max_viol: 2, echo: true, ..Default::default() };
    let ix = e.gix(P4, &g, w, Some(list_addr(&P4).0));
    assert_eq!(ix.accounts.len(), 1 + 8, "a compiled wallet carries no allowlist account (the client drops it)");
    let full = |e: &mut Env| for (k, x) in hs.iter().zip(held) { e.set_amount(k, x * M); };
    // 0 / 1 / 2 below: pass; the echo = [flags, n | below << 4, tightest margin bucket (111% -> 2)]
    let o = e.run(P4, &g, w);
    assert!(o.ok(), "{o:?}");
    assert_eq!(o.ret, vec![F_DEADLINE | F_FLOORS, 8, 2]);
    e.set_amount(&hs[1], 26 * M); // 26 / 27 = 96%
    assert_eq!(e.run(P4, &g, w).ret, vec![F_DEADLINE | F_FLOORS, 8 | 1 << 4, 2], "1 below: pass");
    e.set_amount(&hs[4], 7 * M); // 7 / 13.5 = 51%
    assert_eq!(e.run(P4, &g, w).ret, vec![F_DEADLINE | F_FLOORS, 8 | 2 << 4, 2], "2 below: pass");
    // 3 below: abort; idx = the holder furthest below, cnt = 3, gap = what it still holds of its floor
    e.set_amount(&hs[6], 2 * M); // 2 / 9.9 = 20% -> bucket 1 (<25%)
    let o = e.run(P4, &g, w);
    assert_eq!(o.fail(), Some(ff(K_FLOORS, 6, 3, 1)), "{o:?}");
    let f = o.fail().unwrap();
    assert_eq!((snipe_guard::client::kind_name(f.kind), f.cnt), ("floors", 3));
    // 8 below: abort cnt 8 (worst = holder 0 at 1/36 = 2%); all sold out: gap 0
    for k in &hs { e.set_amount(k, M); }
    assert_eq!(e.run(P4, &g, w).fail(), Some(ff(K_FLOORS, 0, 8, 1)));
    for k in &hs { e.set_amount(k, 0); }
    assert_eq!(e.run(P4, &g, w).fail(), Some(ff(K_FLOORS, 0, 8, 0)));
    // the deadline is checked before the floors
    assert_eq!(e.run(P4, &Guard { deadline: Some(SLOT - 3), ..g.clone() }, w).fail(), Some(ff(K_DEADLINE, 0, 0, 3)));
    // a never-created floor account counts as 0 (below): with it alone, pass (1 below); with 2 more below, abort and it is the worst
    full(&mut e);
    let mut hs2 = hs.clone();
    hs2[3] = Keypair::new().pubkey();
    assert!(e.svm.get_account(&hs2[3]).is_none());
    let g2 = Guard { floors: floors90(&hs2, &held), ..g.clone() };
    assert_eq!(e.run(P4, &g2, w).ret, vec![F_DEADLINE | F_FLOORS, 8 | 1 << 4, 2], "never created = 0 = 1 below");
    e.set_amount(&hs[1], 26 * M);
    e.set_amount(&hs[4], 7 * M);
    assert_eq!(e.run(P4, &g2, w).fail(), Some(ff(K_FLOORS, 3, 3, 0)), "3 below, the never-created one is the worst (0% held)");
    // closed (system-owned, no data), foreign-owned token-shaped and uninitialized token accounts also count as 0
    full(&mut e);
    let closed = Keypair::new().pubkey();
    e.put(closed, vec![], Address::new_from_array(SYSTEM));
    let foreign = e.token_st(40 * M, [0x77; 32], 1);
    let uninit = e.token_st(40 * M, TOKEN_2022, 0);
    let classic = e.token_st(40 * M, TOKEN, 1);
    let mut hs3 = hs.clone();
    hs3[0] = classic; // classic Token: counts (40M >= 36M)
    hs3[2] = closed; hs3[5] = foreign;
    assert_eq!(e.run(P4, &Guard { floors: floors90(&hs3, &held), ..g.clone() }, w).ret[1], 8 | 2 << 4, "closed + foreign = 2 below; classic Token holds");
    hs3[7] = uninit;
    assert_eq!(e.run(P4, &Guard { floors: floors90(&hs3, &held), ..g.clone() }, w).fail(), Some(ff(K_FLOORS, 2, 3, 0)), "+ uninitialized = 3 below");
    // n = 3, max_viol 2: the smallest set that can fail (all three below)
    let g3 = Guard { deadline: Some(SLOT), floors: floors90(&hs[..3], &held[..3]), max_viol: 2, ..Default::default() };
    assert!(e.run(P4, &g3, w).ok());
    e.set_amount(&hs[0], 0);
    e.set_amount(&hs[1], 20 * M); // 20 / 27 = 74%
    assert!(e.run(P4, &g3, w).ok(), "2 of 3 below: pass");
    e.set_amount(&hs[2], 22 * M); // 22 / 22.5 = 97%
    assert_eq!(e.run(P4, &g3, w).fail(), Some(ff(K_FLOORS, 0, 3, 0)), "3 of 3 below: abort");
    assert_eq!(e.run(P4, &Guard { max_viol: 3, ..g3.clone() }, w).fail(), Some(ff(K_DATA, D_VIOL, 0, 0)), "a check that cannot fail is refused");
    // the SAME instructions on v0.3 (on chain today): AUTH refuses EPykqB… (no list: deadline only; with floors the last floor
    // account is read as the list and is not one)
    full(&mut e);
    assert_eq!(e.run(P3, &dl(SLOT), w).fail(), Some(ff(K_AUTH, A_NO_LIST, 0, 0)), "v0.3: not compiled in");
    assert_eq!(e.run(P3, &g, w).fail(), Some(ff(K_AUTH, A_LIST_OWNER, 0, 0)), "v0.3: not compiled in");
    assert!(e.run(P4, &g, w).ok());
}

#[test]
fn auth_four_compiled_wallets_near_misses_and_strangers() {
    let mut e = Env::new();
    assert_eq!(COMPILED.len(), 4);
    assert_eq!((Address::new_from_array(COMPILED[0]), Address::new_from_array(COMPILED[3])), (OLD, NEW));
    for (i, w) in COMPILED.iter().enumerate() {
        let w = Address::new_from_array(*w);
        let o = e.run(P4, &dl(SLOT + 5), w);
        assert!(o.ok(), "v0.4 {w}: {o:?}");
        let o3 = e.run(P3, &dl(SLOT + 5), w);
        if i < 3 { assert!(o3.ok(), "v0.3 {w}: {o3:?}"); } else { assert_eq!(o3.fail(), Some(ff(K_AUTH, A_NO_LIST, 0, 0)), "v0.3 {w}"); }
    }
    // a near miss of each compiled key (one byte changed in each of its four 8-byte words): a stranger
    for w in COMPILED {
        for word in 0..4 {
            let mut k = w;
            k[8 * word + 3] ^= 0x10;
            let x = Address::new_from_array(k);
            e.svm.airdrop(&x, 1_000_000_000).unwrap();
            assert_eq!(e.run(P4, &dl(SLOT + 5), x).fail(), Some(ff(K_AUTH, A_NO_LIST, 0, 0)), "near miss word {word} of {}", Address::new_from_array(w));
        }
    }
    let s = e.stranger.pubkey();
    assert_eq!(e.run(P4, &dl(SLOT + 5), s).fail(), Some(ff(K_AUTH, A_NO_LIST, 0, 0)));
    let fake = e.token(5);
    let ix = e.gix(P4, &dl(SLOT + 5), s, Some(fake));
    assert_eq!(e.send_ix(&s, ix).fail(), Some(ff(K_AUTH, A_LIST_OWNER, 0, 0)), "a stranger with a fake list");
    // EPykqB… present but not signing (someone else pays): refused first
    let mut ix = e.gix(P4, &dl(SLOT + 5), NEW, None);
    ix.accounts[0].is_signer = false;
    let p = e.payer.pubkey();
    assert_eq!(e.send_ix(&p, ix).fail(), Some(ff(K_AUTH, A_NOT_SIGNER, 0, 0)));
    let ix = Instruction { program_id: P4, data: dl(SLOT + 5).data(), accounts: vec![] };
    assert_eq!(e.send_ix(&p, ix).fail(), Some(ff(K_AUTH, A_NO_ACCOUNTS, 0, 0)));
    // a compiled wallet that also passes a list: the list is read as a balance account (the client never does this)
    let ix = Instruction { program_id: P4, data: dl(SLOT + 5).data(), accounts: vec![AccountMeta::new_readonly(NEW, true), AccountMeta::new_readonly(list_addr(&P4).0, false)] };
    assert_eq!(e.send_ix(&NEW, ix).fail(), Some(ff(K_ACCTS, X_COUNT, 0, 0)));
    // the allowlist path is untouched: a stranger listed on v0.4's own PDA passes, unlisted it does not
    let other = e.payer.insecure_clone();
    let l = e.list_with(P4, other.pubkey());
    let ix = e.gix(P4, &dl(SLOT + 5), other.pubkey(), Some(l));
    assert!(e.send_ix(&other.pubkey(), ix).ok());
    let ix = e.gix(P4, &dl(SLOT + 5), s, Some(l));
    assert_eq!(e.send_ix(&s, ix).fail(), Some(ff(K_AUTH, A_NOT_LISTED, 0, 0)));
}

// ---- differential: v0.3 vs v0.4 vs the reference ---------------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { self.0 ^= self.0 >> 12; self.0 ^= self.0 << 25; self.0 ^= self.0 >> 27; self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) }
    fn below(&mut self, n: u64) -> u64 { self.next() % n }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T { v[self.below(v.len() as u64) as usize] }
}

/// the program's answer by the host reference, for an ASSERT (<= 20 accounts) whose account 0 is a compiled wallet that signs
fn reference(e: &Env, ix: &Instruction) -> Result<Vec<u8>, Fail> {
    let n = ix.accounts.len();
    let key0 = ix.accounts[0].pubkey.to_bytes();
    let n_bal = auth(n, ix.accounts[0].is_signer, &key0, || panic!("the reference is for compiled wallets"))?;
    let amt = |i: usize| (i < n_bal).then(|| e.amount(&ix.accounts[1 + i].pubkey));
    let echo = assert_checks(&ix.data, || Some(SLOT), amt, n_bal)?;
    Ok(if ix.data.get(1).is_some_and(|f| f & F_ECHO != 0) { echo.to_vec() } else { vec![] })
}

#[test]
fn v03_v04_same_answers_and_cu_except_the_new_wallet() {
    let mut e = Env::new();
    // the account pool: Token-2022 / Token holdings, uninitialized, foreign-owned, never created, system-owned, a curve-shaped account
    let mut pool: Vec<Address> = [0u64, 1, UNIT, 5 * M, 20 * M, 40 * M, 900 * M].iter().map(|a| e.token(*a)).collect();
    pool.push(e.token_st(20 * M, TOKEN, 1));
    pool.push(e.token_st(40 * M, TOKEN, 1));
    pool.push(e.token_st(40 * M, TOKEN_2022, 0));
    pool.push(e.token_st(40 * M, [0x77; 32], 1));
    pool.push(Keypair::new().pubkey());
    pool.push(Keypair::new().pubkey());
    let sys = Keypair::new().pubkey();
    e.put(sys, vec![], Address::new_from_array(SYSTEM));
    pool.push(sys);
    let curve = Keypair::new().pubkey();
    let mut cd = vec![0u8; 151];
    cd[16..24].copy_from_slice(&46_000_000_000u64.to_le_bytes());
    e.put(curve, cd, Address::new_from_array([0x78; 32]));
    pool.push(curve);
    let amounts: Vec<u64> = pool.iter().map(|k| e.amount(k)).collect();
    let stranger = e.stranger.pubkey();
    let wallets = [OLD, Address::new_from_array(COMPILED[1]), Address::new_from_array(COMPILED[2]), stranger, NEW];
    let floor_vals: [u32; 8] = [0, 1, 1_000_000, 5_000_000, 18_000_000, 36_000_000, 50_000_000, u32::MAX];
    let mut r = Rng(0x0dd5_eed0_68c0_ffee);
    let (mut n_cases, mut n_new, mut n_ref, mut n_ok, mut n_wf1) = (0, 0, 0, 0, 0);
    let mut deltas = std::collections::BTreeMap::<i64, u32>::new();
    for case in 0..700 {
        let wallet = r.pick(&wallets);
        let signs = r.below(10) != 0;
        let kind = r.below(10);
        let ro = |k: Address| AccountMeta::new_readonly(k, false);
        let mut ix = match kind {
            // ASSERT, random shape (7 in 10)
            0..=6 => {
                let mut g = Guard::default();
                let mut f = r.below(8);
                if f == 0 { f = 1 + r.below(7); }
                if f & 1 != 0 { g.deadline = Some(SLOT - 10 + r.below(20)); }
                if f & 2 != 0 {
                    let c = r.below(pool.len() as u64) as usize;
                    let a = amounts[c];
                    let lo = match r.below(4) { 0 => 0, 1 => a.saturating_sub(r.below(2 * M)), 2 => a + 1 + r.below(M), _ => r.below(1_000 * M) };
                    let hi = match r.below(4) { 0 => u64::MAX, 1 => lo + r.below(3 * M), 2 => lo.saturating_sub(1), _ => a };
                    g.curve = Some((pool[c].to_bytes(), lo, hi));
                }
                if f & 4 != 0 {
                    let n = 1 + r.below(12) as usize;
                    g.floors = (0..n).map(|_| (r.pick(&pool).to_bytes(), r.pick(&floor_vals))).collect();
                    g.max_viol = r.below(n as u64 + 1) as u8;
                }
                g.echo = r.below(2) == 0;
                let list = if wallet == stranger && r.below(3) == 0 { Some(r.pick(&pool).to_bytes()) } else { None };
                let mut ix = Instruction { program_id: P4, data: g.data(), accounts: g.accounts(wallet.to_bytes(), None).into_iter()
                    .map(|(k, s, w)| AccountMeta { pubkey: Address::new_from_array(k), is_signer: s, is_writable: w }).collect() };
                if let Some(l) = list { ix.accounts.push(ro(Address::new_from_array(l))); }
                // a malformed one now and then
                if r.below(8) == 0 {
                    match r.below(5) {
                        0 => { let n = r.below(ix.data.len() as u64 + 1) as usize; ix.data.truncate(n); }
                        1 => ix.data.push(r.next() as u8),
                        2 => { if ix.data.len() > 1 { ix.data[1] ^= 1 << r.below(8); } }
                        3 => { if ix.accounts.len() > 1 { ix.accounts.pop(); } }
                        _ => ix.accounts.push(ro(r.pick(&pool))),
                    }
                }
                ix
            }
            // WF1 (> 20 accounts; no AUTH)
            7 => {
                n_wf1 += 1;
                let n = 1 + r.below(40) as usize;
                let flags = r.below(4) as u8;
                let mut accs: Vec<AccountMeta> = (0..n).map(|_| ro(r.pick(&pool))).collect();
                if flags & 1 != 0 { accs.push(ro(r.pick(&pool))); }
                if flags & 2 != 0 { accs.push(ro(if r.below(2) == 0 { curve } else { r.pick(&pool) })); }
                let t = r.pick(&[0u64, 1, UNIT, 20 * M, 40 * M + 1, u64::MAX]);
                let b = r.pick(&[0u64, 46_000_000_000, 46_000_000_001, u64::MAX]);
                let mut data = wf1_data(SLOT - 3 + r.below(6), t, b, n as u8, flags);
                if r.below(8) == 0 { match r.below(3) { 0 => data.truncate(20), 1 => data[25] = 0, _ => data[26] = 7 } }
                while accs.len() < MAX_ACCOUNTS + 1 { let l = accs.last().cloned().unwrap(); accs.push(l); }
                Instruction { program_id: P4, data, accounts: accs }
            }
            // an old op with more than 20 accounts: ACCTS / too_many on both
            8 => {
                let mut accs = vec![AccountMeta::new_readonly(wallet, true)];
                while accs.len() < MAX_ACCOUNTS + 1 + r.below(5) as usize { accs.push(ro(r.pick(&pool))); }
                let datas = [dl(SLOT).data(), al_edit_data(OP_AL_ADD, [9; 32]), vec![]];
                Instruction { program_id: P4, data: datas[r.below(3) as usize].clone(), accounts: accs }
            }
            // admin ops without a list / with the wrong accounts, unknown ops
            _ => {
                let accs = vec![AccountMeta::new_readonly(wallet, true), AccountMeta::new(r.pick(&pool), false)];
                let data = match r.below(4) {
                    0 => al_edit_data(r.pick(&[OP_AL_ADD, OP_AL_REMOVE, OP_AL_ADMIN]), r.pick(&pool).to_bytes()),
                    1 => al_init_data(254, [3; 32], 1_000_000),
                    2 => vec![r.pick(&[0x00u8, 0x01, 0x55, 0x57, 0xff]), 1, 2, 3],
                    _ => vec![],
                };
                Instruction { program_id: P4, data, accounts: accs }
            }
        };
        if !signs && !ix.accounts.is_empty() && ix.accounts[0].pubkey == wallet { ix.accounts[0].is_signer = false; }
        let payer = if ix.accounts.first().is_some_and(|a| a.pubkey == wallet && a.is_signer) { wallet } else { e.payer.pubkey() };
        let mut ix3 = ix.clone();
        ix3.program_id = P3;
        let o4 = e.send_ix(&payer, ix.clone());
        let o3 = e.send_ix(&payer, ix3);
        n_cases += 1;
        if o4.ok() { n_ok += 1; }
        let n_acc = ix.accounts.len();
        let assert_path = ix.data.first() == Some(&OP_ASSERT) && (1..=MAX_ACCOUNTS).contains(&n_acc) && ix.accounts[0].is_signer;
        let key0 = ix.accounts.first().map(|a| a.pubkey);
        // (dip79: the host crate is v0.5 now; its reference knows the flag bit 0x08, which v0.4 refuses: a damaged flags byte that
        // carries it is left to the v0.3 / v0.4 comparison below. tests/v05.rs compares v0.5 with the reference on both forms)
        if assert_path && key0.is_some_and(|k| is_compiled(&k.to_bytes())) && !ix.data.get(1).is_some_and(|f| f & F_GROUP_A != 0) {
            // v0.4 = the reference, for all four compiled wallets
            n_ref += 1;
            let want = reference(&e, &ix).map_err(|f| TransactionError::InstructionError(1, InstructionError::Custom(code(f))));
            assert_eq!(o4.answer(), want, "case {case}: v0.4 vs the reference\n{ix:?}\n{}", o4.logs.join("\n"));
        }
        if assert_path && key0 == Some(NEW) {
            // the one change: v0.3 refuses EPykqB… at AUTH
            n_new += 1;
            assert_eq!(o3.fail().map(|f| f.kind), Some(K_AUTH), "case {case}: v0.3 on EPykqB…: {o3:?}");
            continue;
        }
        assert_eq!(o4.answer(), o3.answer(), "case {case}: v0.3 and v0.4 differ\n{ix:?}\nv0.3 {o3:?}\nv0.4 {o4:?}");
        let stranger_auth = assert_path && key0.is_some_and(|k| !is_compiled(&k.to_bytes()));
        let d = o4.cu as i64 - o3.cu as i64;
        if stranger_auth { *deltas.entry(d).or_default() += 1; assert!((0..=8).contains(&d), "case {case}: stranger AUTH CU {} -> {}", o3.cu, o4.cu); }
        else { assert_eq!(o4.cu, o3.cu, "case {case}: CU differ\n{ix:?}\nv0.3 {o3:?}\nv0.4 {o4:?}"); }
    }
    println!("differential v0.3 / v0.4: {n_cases} cases ({n_ok} pass on v0.4, {n_wf1} WF1), {n_ref} compiled-wallet ASSERTs = the reference, \
        {n_new} EPykqB ASSERTs refused by v0.3 only; stranger AUTH CU v0.4 - v0.3: {deltas:?}; everything else: same answer, same CU");
    assert!(n_new > 30 && n_ref > 150 && n_wf1 > 40 && n_ok > 20, "coverage: new {n_new} ref {n_ref} wf1 {n_wf1} ok {n_ok}");
}

// ---- CU and transaction bytes ------------------------------------------------------------------------------------------------------

fn tx_len(payer: &Address, ixs: &[Instruction]) -> usize {
    let tx = Transaction::new_unsigned(Message::new(ixs, Some(payer)));
    wincode::serialize(&VersionedTransaction::from(tx)).unwrap().len()
}

#[test]
fn compute_units_and_bytes_table() {
    let mut e = Env::new();
    let held = [40u64, 30, 25, 20, 15, 12, 11, 10];
    let hs: Vec<Address> = held.iter().map(|x| e.token(x * M)).collect();
    let g = |n: usize| Guard { deadline: Some(SLOT + 2), floors: floors90(&hs[..n], &held[..n]), max_viol: 2.min(n as u8 - 1), ..Default::default() };
    // the no-upgrade alternative: EPykqB… on v0.3 through its allowlist PDA
    let l3 = e.list_with(P3, NEW);
    let mut rows: Vec<(String, u64, u64, u64, u64)> = vec![];
    let mut row = |e: &mut Env, name: &str, gg: &Guard, want: Option<Fail>| {
        let (a, b, c) = (e.run(P3, gg, OLD), e.run(P4, gg, OLD), e.run(P4, gg, NEW));
        let ix = e.gix_listed(P3, gg, NEW, l3);
        let d = e.send_ix(&NEW, ix);
        for (who, o) in [("v0.3 old", &a), ("v0.4 old", &b), ("v0.4 new", &c), ("v0.3 new via PDA", &d)] {
            assert_eq!(o.fail(), want, "{name} {who}: {o:?}");
            if want.is_none() { assert!(o.ok(), "{name} {who}: {o:?}"); }
        }
        assert_eq!(a.cu, b.cu, "{name}: the old wallet's CU must not change");
        rows.push((name.to_string(), a.cu, b.cu, c.cu, d.cu));
    };
    row(&mut e, "deadline only", &dl(SLOT + 2), None);
    for n in [3usize, 4, 6, 8] { row(&mut e, &format!("deadline + {n} floors (max_viol {}), pass", 2.min(n - 1)), &g(n), None); }
    for (i, x) in [(1usize, 26), (4, 7), (6, 2)] { e.set_amount(&hs[i], x * M); }
    row(&mut e, "deadline + 8 floors, 3 below (abort)", &g(8), Some(ff(K_FLOORS, 6, 3, 1)));
    for k in &hs { e.set_amount(k, 0); }
    row(&mut e, "deadline + 8 floors, 8 below (abort)", &g(8), Some(ff(K_FLOORS, 0, 8, 0)));
    row(&mut e, "deadline late (abort)", &dl(SLOT - 1), Some(ff(K_DEADLINE, 0, 0, 1)));
    let s = e.stranger.pubkey();
    let (s3, s4) = (e.run(P3, &dl(SLOT + 2), s).cu, e.run(P4, &dl(SLOT + 2), s).cu);
    println!("\n| shape | v0.3 EgxfYgEb (1st) | v0.4 EgxfYgEb (1st) | v0.4 EPykqB (4th) | v0.3 EPykqB via the PDA (no upgrade) |\n|---|---|---|---|---|");
    for (name, a, b, c, d) in &rows { println!("| {name} | {a} | {b} | {c} (+{}) | {d} (+{}) |", c - b, d - b); }
    println!("| stranger, AUTH refusal | {s3} | {s4} | | |");
    for (name, _, b, c, d) in &rows {
        assert!(*c >= *b && c - b <= 20, "{name}: EPykqB costs {} CU more than EgxfYgEb", c - b);
        assert!(*d > *c + 1_000, "{name}: the PDA path ({d}) is the expensive one");
    }
    // the guard's worst CROWDEXIT shape fits the try's CU budget the same way v0.3's did (svm.rs: 102.2k buy max incl. Lighthouse)
    assert!(rows.iter().all(|r| r.3 < 3_000));

    // BYTES the guard instruction adds to a transaction (legacy / v0 layout: 1-byte compact lengths below 128): the fee payer is the
    // wallet, so account 0 costs 1 index byte; the program key and each floor account are new keys (32 bytes + 1 index byte)
    let base = tx_len(&NEW, &[cu_limit(200_000)]);
    let lh = |acct: bool| { let mut d = vec![15u8, 0, 0]; d.extend(SLOT.to_le_bytes()); d.push(4);
        Instruction { program_id: LIGHTHOUSE, accounts: if acct { vec![AccountMeta::new_readonly(LIGHTHOUSE, false)] } else { vec![] }, data: d } };
    let (lh0, lh1) = (tx_len(&NEW, &[cu_limit(200_000), lh(false)]) - base, tx_len(&NEW, &[cu_limit(200_000), lh(true)]) - base);
    assert_eq!((lh0, lh1), (47, 48), "Lighthouse AssertSysvarClock: 12 data bytes + its program key");
    println!("\nLighthouse slot deadline (12 data bytes): {lh0} bytes in the tx (acct false), {lh1} (acct true)");
    println!("| n floors | data bytes | accounts | tx bytes, compiled wallet (v0.4) | tx bytes via the PDA (v0.3) | vs Lighthouse (acct true / false) |\n|---|---|---|---|---|---|");
    for n in [0usize, 3, 4, 5, 6, 7, 8] {
        let gg = if n == 0 { dl(SLOT) } else { g(n) };
        let c = tx_len(&NEW, &[cu_limit(200_000), e.gix(P4, &gg, NEW, None)]) - base;
        let p = tx_len(&NEW, &[cu_limit(200_000), e.gix_listed(P3, &gg, NEW, l3)]) - base;
        let want = if n == 0 { 46 } else { 48 + 37 * n };
        assert_eq!((c, p), (want, want + 33), "n {n}: the formula");
        assert_eq!(gg.data().len(), if n == 0 { 10 } else { 12 + 4 * n });
        println!("| {n} | {} | {} | {c} | {p} | {:+} / {:+} |", gg.data().len(), gg.accounts(NEW.to_bytes(), None).len(), c as i64 - lh1 as i64, c as i64 - lh0 as i64);
    }
}
