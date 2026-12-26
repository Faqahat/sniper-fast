//! dip104 COPY of v05.rs for ONE test (run with a filter): `v04_v05_same_answers_on_the_old_format` with the shipped v0.5 in v0.4's place and v0.6 in
//! v0.5's (SNIPE_GUARD_SO_V04 = v05, SNIPE_GUARD_SO_V05 = v06): every answer must be the same; the compute rule is this file's one changed line.
//! v0.5 (dip79) SVM tests: 16 floors and the group-A threshold on the BUILT v0.5 file, with the BUILT v0.4 file (the program on chain)
//! loaded next to it in the same LiteSVM (mainnet features, sigverify off: a wallet "signs" by the header flag):
//!   - 13..=16 floors are taken (v0.4: "data / n"); 17 are not; the echo's n nibble of 16 floors is 0
//!   - THE TWO THRESHOLDS in one instruction (flag 0x08 + one byte): more than max_viol_a of the FIRST n_a floors -> floors_a, else
//!     more than max_viol of ALL -> floors: both branches, the boundary counts, both exceeded, n_a = 0 (no group A), n_a = n, the
//!     refusals ("data / group"); v0.4 refuses the flag ("data / flags": an engine that sends the new form to the old program fails
//!     closed); a wallet through the allowlist account (today's AMS wallet is listed, not compiled in) with 16 floors + group A + the
//!     curve band = 19 accounts
//!   - differential: on 900 random v0.4-FORMAT instructions (ASSERT shapes incl. malformed, WF1, old ops with > 20 accounts, admin
//!     ops, unknown ops) v0.5 gives the SAME ANSWER as v0.4; the compute units are compared and printed. The only differences
//!     allowed: an instruction whose flags carry bit 0x08 (by damage), and 13..=16 floors
//!   - 1,500 random NEW-format instructions (1..=17 floors, every group byte, valid or not): the built program = the host reference
//!     (`snipe_guard::logic::assert_checks`), echo bytes and codes included
//!   - the CU table: 8 / 12 / 14 / 15 / 16 floors with and without group A, a compiled wallet and a listed one, v0.4 beside it
//! Files: $SNIPE_GUARD_SO_V05 (default ../snipe-guard/release/snipe_guard_v05.so), $SNIPE_GUARD_SO_V04 (default …/snipe_guard_v04.so).
use litesvm::LiteSVM;
use snipe_guard::client::{al_edit_data, al_init_data, decode, kind_name, wf1_data, Guard};
use snipe_guard::logic::*;
use solana_account::Account;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_instruction_error::InstructionError;
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::Transaction;
use solana_transaction_error::TransactionError;

const CB: Address = Address::from_str_const("ComputeBudget111111111111111111111111111111");
/// v0.5 and v0.4 side by side
const P5: Address = Address::new_from_array([0x5B; 32]);
const P4: Address = Address::new_from_array([0x5A; 32]);
const LOADER: Address = Address::new_from_array(LOADER_V3);
/// the 4th compiled wallet (EPykqB…, the last one AUTH compares) and the first
const W4: Address = Address::from_str_const("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x");
const W1: Address = Address::from_str_const("EgxfYgEbruk94yjiWrMa9ex8fS3jeQFLwkrkHg3BtdtR");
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
    fn fail(&self) -> Option<Fail> { match &self.err { Some(TransactionError::InstructionError(1, InstructionError::Custom(c))) => decode(*c), _ => None } }
    fn ok(&self) -> bool { self.err.is_none() }
    fn answer(&self) -> Result<Vec<u8>, TransactionError> { match &self.err { None => Ok(self.ret.clone()), Some(e) => Err(e.clone()) } }
}

impl Env {
    fn new() -> Env {
        let mut svm = LiteSVM::new().with_sigverify(false);
        svm.add_program(P5, &file("SNIPE_GUARD_SO_V05", "snipe_guard_v05.so")).unwrap();
        svm.add_program(P4, &file("SNIPE_GUARD_SO_V04", "snipe_guard_v04.so")).unwrap();
        let ua = Keypair::new();
        for p in [P4, P5] {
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
    fn amount(&self, k: &Address) -> u64 {
        self.svm.get_account(k).map_or(0, |a| token_amount(a.owner.to_bytes() == TOKEN || a.owner.to_bytes() == TOKEN_2022, &a.data))
    }
    /// the ASSERT instruction for program `p` (the client's encoder: a compiled wallet carries no list, any other the list last)
    fn gix(&self, p: Address, g: &Guard, wallet: Address, list: Option<Address>) -> Instruction {
        Instruction { program_id: p, data: g.data(), accounts: g.accounts(wallet.to_bytes(), list.map(|l| l.to_bytes())).into_iter()
            .map(|(k, s, w)| AccountMeta { pubkey: Address::new_from_array(k), is_signer: s, is_writable: w }).collect() }
    }
    /// one transaction [CU limit, ix] paid by `payer`; CU = the consumption logged for `ix`'s program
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

/// floors at 90% of 10 M tokens each (whole tokens)
fn floors(accts: &[Address]) -> Vec<([u8; 32], u32)> { accts.iter().map(|k| (k.to_bytes(), 9_000_000)).collect() }

#[test]
fn sixteen_floors_and_the_group_a_threshold() {
    let mut e = Env::new();
    let w = W4;
    let hs: Vec<Address> = (0..17).map(|_| e.token(10 * M)).collect();
    let full = |e: &mut Env| for k in &hs { e.set_amount(k, 10 * M); };
    let sell = |e: &mut Env, who: &[usize]| { for k in &hs { e.set_amount(k, 10 * M); } for i in who { e.set_amount(&hs[*i], 5 * M); } };
    // ---- 16 FLOORS: v0.5 takes 13..=16 (v0.4: data / n), not 17; 12 is the same on both
    for n in 12..=17usize {
        let g = Guard { deadline: Some(SLOT + 2), floors: floors(&hs[..n]), max_viol: 3, echo: true, ..Default::default() };
        let (o5, o4) = (e.run(P5, &g, w), e.run(P4, &g, w));
        match n {
            12 => { assert!(o5.ok() && o4.ok(), "{o5:?} {o4:?}"); assert_eq!((o5.ret.clone(), o5.cu > 0), (o4.ret.clone(), true)); assert_eq!(o5.ret, vec![F_DEADLINE | F_FLOORS, 12, 2]); }
            13..=16 => { assert!(o5.ok(), "{n} floors on v0.5: {o5:?}"); assert_eq!(o5.ret, vec![F_DEADLINE | F_FLOORS, (n & 15) as u8, 2], "the echo's n nibble: 16 -> 0");
                assert_eq!(o4.fail(), Some(ff(K_DATA, D_N, 0, 0)), "{n} floors on v0.4"); }
            _ => { assert_eq!(o5.fail(), Some(ff(K_DATA, D_N, 0, 0)), "17 floors"); assert_eq!(o4.fail(), Some(ff(K_DATA, D_N, 0, 0))); }
        }
    }
    // ONE threshold over 16 (max_viol 3): 3 below pass (the echo counts them), 4 abort
    let g16 = Guard { deadline: Some(SLOT + 2), floors: floors(&hs[..16]), max_viol: 3, echo: true, ..Default::default() };
    sell(&mut e, &[0, 9, 15]);
    assert_eq!(e.run(P5, &g16, w).ret, vec![F_DEADLINE | F_FLOORS, 3 << 4, 2]);
    sell(&mut e, &[0, 9, 14, 15]);
    assert_eq!(e.run(P5, &g16, w).fail(), Some(ff(K_FLOORS, 0, 4, 3)), "4 of 16 at 5 / 9 = 55% of their floor");
    // 3 of the FIRST 8 pass a single threshold of 4: today's rule would be lost. THE TWO THRESHOLDS keep it:
    let ga = Guard { group_a: Some((8, 2)), ..g16.clone() };
    let d = ga.data();
    assert_eq!((d[1], d[10], d[11], d[12], d.len()), (F_DEADLINE | F_FLOORS | F_GROUP_A | F_ECHO, 16, 3, 0x28, 13 + 64), "one byte more than the v0.4 form");
    sell(&mut e, &[0, 3, 7]);
    assert!(e.run(P5, &g16, w).ok(), "one threshold: 3 of the first 8 pass");
    let o = e.run(P5, &ga, w);
    assert_eq!(o.fail(), Some(ff(K_FLOORS_A, 0, 3, 3)), "{o:?}");
    assert_eq!(kind_name(o.fail().unwrap().kind), "floors_a");
    // the boundaries of each threshold
    let cases: [(&[usize], Option<u8>); 9] = [(&[], None), (&[0, 7], None), (&[5, 6, 7], Some(K_FLOORS_A)), (&[6, 7, 8], None), (&[0, 1, 8], None), (&[8, 9, 15], None),
        (&[8, 9, 14, 15], Some(K_FLOORS)), (&[0, 1, 8, 9], Some(K_FLOORS)), (&[1, 2, 3, 9, 10], Some(K_FLOORS_A))];
    for (who, want) in cases {
        sell(&mut e, who);
        let o = e.run(P5, &ga, w);
        assert_eq!(o.fail().map(|f| f.kind), want, "below {who:?}: {o:?}");
        if let Some(f) = o.fail() {
            let in_a = who.iter().filter(|i| **i < 8).count();
            assert_eq!(f.cnt as usize, if f.kind == K_FLOORS_A { in_a } else { who.len() }, "below {who:?}");
            assert_eq!(f.idx as usize, who[0], "the worst = the first of the equally short ones");
        } else { assert_eq!(o.ret[1], ((who.len() as u8) << 4), "below {who:?}: the echo counts all below"); }
    }
    // the worst of GROUP A is reported for its abort, not a worse one outside it
    sell(&mut e, &[1, 2, 3]);
    e.set_amount(&hs[12], 0);
    assert_eq!(e.run(P5, &ga, w).fail(), Some(ff(K_FLOORS_A, 1, 3, 3)));
    // the deadline is still checked first; a late one never reaches the floors
    assert_eq!(e.run(P5, &Guard { deadline: Some(SLOT - 1), ..ga.clone() }, w).fail(), Some(ff(K_DEADLINE, 0, 0, 1)));
    // n_a = 0: NO group A (the flag with a zero byte): the one threshold over all
    sell(&mut e, &[0, 3, 7]);
    let mut ix = e.gix(P5, &ga, w, None);
    ix.data[12] = 0x00;
    let o = e.send_ix(&w, ix.clone());
    assert!(o.ok() && o.ret[1] == 3 << 4, "{o:?}");
    sell(&mut e, &[0, 3, 7, 8]);
    assert_eq!(e.send_ix(&w, ix.clone()).fail().map(|f| f.kind), Some(K_FLOORS));
    // n_a = n (group A = all): taken; its threshold decides first
    full(&mut e);
    let g44 = Guard { deadline: Some(SLOT + 2), floors: floors(&hs[..4]), max_viol: 2, group_a: Some((4, 1)), ..Default::default() };
    assert!(e.run(P5, &g44, w).ok());
    sell(&mut e, &[0, 1]);
    assert_eq!(e.run(P5, &g44, w).fail(), Some(ff(K_FLOORS_A, 0, 2, 3)));
    // THE REFUSALS: n_a > n, max_viol_a >= n_a, n_a 0 with a threshold; the flag without floors; the byte missing
    full(&mut e);
    for (ga_byte, name) in [(0xE0u8, "n_a 0 with max_viol_a 14"), (0x22, "max_viol_a 2 of n_a 2"), (0x31, "max_viol_a 3 of n_a 1")] {
        let mut x = ix.clone(); x.data[12] = ga_byte;
        assert_eq!(e.send_ix(&w, x).fail(), Some(ff(K_DATA, D_GROUP, 0, 0)), "{name}");
    }
    let g45 = Guard { group_a: Some((5, 1)), ..g44.clone() };
    assert_eq!(e.run(P5, &g45, w).fail(), Some(ff(K_DATA, D_GROUP, 0, 0)), "n_a 5 > n 4");
    let mut x = e.gix(P5, &dl(SLOT + 2), w, None); x.data[1] |= F_GROUP_A;
    assert_eq!(e.send_ix(&w, x).fail(), Some(ff(K_DATA, D_GROUP, 0, 0)), "the group bit without floors");
    let mut x = ix.clone(); x.data.truncate(12);
    assert_eq!(e.send_ix(&w, x).fail(), Some(ff(K_DATA, D_SHORT, 0, 0)));
    // v0.4 REFUSES THE NEW FORM (fail closed: an engine that sends it before the upgrade pays one failed try and learns it)
    let o4 = e.run(P4, &ga, w);
    assert_eq!(o4.fail(), Some(ff(K_DATA, D_FLAGS, 0, 0)), "{o4:?}");
    let g12 = Guard { deadline: Some(SLOT + 2), floors: floors(&hs[..12]), max_viol: 2, group_a: Some((8, 2)), ..Default::default() };
    assert_eq!(e.run(P4, &g12, w).fail(), Some(ff(K_DATA, D_FLAGS, 0, 0)), "also with 12 floors");
    assert!(e.run(P5, &g12, w).ok());
    // A LISTED WALLET (today's AMS wallet is not compiled in): the allowlist account last, 16 floors + group A + the curve band =
    // wallet + curve + 16 + list = 19 accounts (<= 20: the old path)
    let s = e.stranger.pubkey();
    let l5 = e.list_with(P5, s);
    let curve = e.token(700 * M);
    let big = Guard { curve: Some((curve.to_bytes(), 0, 800 * M)), ..ga.clone() };
    let ixl = e.gix(P5, &big, s, Some(l5));
    assert_eq!(ixl.accounts.len(), 19);
    let o = e.send_ix(&s, ixl.clone());
    assert!(o.ok(), "{o:?}");
    sell(&mut e, &[2, 4, 6]);
    assert_eq!(e.send_ix(&s, ixl.clone()).fail().map(|f| (f.kind, f.cnt)), Some((K_FLOORS_A, 3)));
    sell(&mut e, &[9, 11, 13, 15]);
    assert_eq!(e.send_ix(&s, ixl.clone()).fail().map(|f| (f.kind, f.cnt)), Some((K_FLOORS, 4)));
    e.set_amount(&curve, 900 * M);
    assert_eq!(e.send_ix(&s, ixl).fail().map(|f| f.kind), Some(K_CURVE_DEEP), "the curve band is checked before the floors");
    // without the list a stranger is refused at AUTH, whatever the floors say
    let o = e.run(P5, &ga, s);
    assert_eq!(o.fail().map(|f| f.kind), Some(K_AUTH), "{o:?}");
}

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

fn pool(e: &mut Env) -> (Vec<Address>, Address) {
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
    (pool, curve)
}

/// A v0.4-FORMAT INSTRUCTION ON v0.5 = THE SAME ANSWER AS ON v0.4 (the program on chain today)
#[test]
fn v04_v05_same_answers_on_the_old_format() {
    let mut e = Env::new();
    let (pool, curve) = pool(&mut e);
    let amounts: Vec<u64> = pool.iter().map(|k| e.amount(k)).collect();
    let stranger = e.stranger.pubkey();
    let wallets = [W1, Address::new_from_array(COMPILED[1]), Address::new_from_array(COMPILED[2]), stranger, W4];
    let floor_vals: [u32; 8] = [0, 1, 1_000_000, 5_000_000, 18_000_000, 36_000_000, 50_000_000, u32::MAX];
    let mut r = Rng(0x0dd5_eed0_79c0_ffee);
    let (mut n_cases, mut n_ref, mut n_ok, mut n_wf1, mut n_bit, mut n_more, mut n_floors_abort) = (0, 0, 0, 0, 0, 0, 0);
    let mut deltas = std::collections::BTreeMap::<i64, u32>::new();
    let mut per_floor: Vec<(usize, i64)> = Vec::new();
    for case in 0..900 {
        let wallet = r.pick(&wallets);
        let signs = r.below(10) != 0;
        let kind = r.below(10);
        let ro = |k: Address| AccountMeta::new_readonly(k, false);
        let mut n_fl = 0usize;
        let mut ix = match kind {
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
                    // 1..=16 floors: above 12 only v0.5 answers
                    let top = if r.below(6) == 0 { 16 } else { 12 };
                    let n = 1 + r.below(top) as usize;
                    n_fl = n;
                    g.floors = (0..n).map(|_| (r.pick(&pool).to_bytes(), r.pick(&floor_vals))).collect();
                    g.max_viol = r.below(n as u64 + 1) as u8;
                }
                g.echo = r.below(2) == 0;
                let list = if wallet == stranger && r.below(3) == 0 { Some(r.pick(&pool).to_bytes()) } else { None };
                let mut ix = Instruction { program_id: P5, data: g.data(), accounts: g.accounts(wallet.to_bytes(), None).into_iter()
                    .map(|(k, s, w)| AccountMeta { pubkey: Address::new_from_array(k), is_signer: s, is_writable: w }).collect() };
                if let Some(l) = list { ix.accounts.push(ro(Address::new_from_array(l))); }
                if r.below(8) == 0 {
                    match r.below(5) {
                        0 => { let n = r.below(ix.data.len() as u64 + 1) as usize; ix.data.truncate(n); }
                        1 => ix.data.push(r.next() as u8),
                        2 => { if ix.data.len() > 1 { ix.data[1] ^= 1 << r.below(8); } }
                        3 => { if ix.accounts.len() > 1 { ix.accounts.pop(); } }
                        _ => ix.accounts.push(ro(r.pick(&pool))),
                    }
                    n_fl = 0;
                }
                ix
            }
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
                Instruction { program_id: P5, data, accounts: accs }
            }
            8 => {
                let mut accs = vec![AccountMeta::new_readonly(wallet, true)];
                while accs.len() < MAX_ACCOUNTS + 1 + r.below(5) as usize { accs.push(ro(r.pick(&pool))); }
                let datas = [dl(SLOT).data(), al_edit_data(OP_AL_ADD, [9; 32]), vec![]];
                Instruction { program_id: P5, data: datas[r.below(3) as usize].clone(), accounts: accs }
            }
            _ => {
                let accs = vec![AccountMeta::new_readonly(wallet, true), AccountMeta::new(r.pick(&pool), false)];
                let data = match r.below(4) {
                    0 => al_edit_data(r.pick(&[OP_AL_ADD, OP_AL_REMOVE, OP_AL_ADMIN]), r.pick(&pool).to_bytes()),
                    1 => al_init_data(254, [3; 32], 1_000_000),
                    2 => vec![r.pick(&[0x00u8, 0x01, 0x55, 0x57, 0xff]), 1, 2, 3],
                    _ => vec![],
                };
                Instruction { program_id: P5, data, accounts: accs }
            }
        };
        if !signs && !ix.accounts.is_empty() && ix.accounts[0].pubkey == wallet { ix.accounts[0].is_signer = false; }
        let payer = if ix.accounts.first().is_some_and(|a| a.pubkey == wallet && a.is_signer) { wallet } else { e.payer.pubkey() };
        let mut ix4 = ix.clone();
        ix4.program_id = P4;
        let o5 = e.send_ix(&payer, ix.clone());
        let o4 = e.send_ix(&payer, ix4);
        n_cases += 1;
        if o5.ok() { n_ok += 1; }
        if o5.fail().is_some_and(|f| f.kind == K_FLOORS) { n_floors_abort += 1; }
        let n_acc = ix.accounts.len();
        let assert_path = ix.data.first() == Some(&OP_ASSERT) && (1..=MAX_ACCOUNTS).contains(&n_acc) && ix.accounts[0].is_signer;
        let key0 = ix.accounts.first().map(|a| a.pubkey);
        if assert_path && key0.is_some_and(|k| is_compiled(&k.to_bytes())) {
            // v0.5 = the host reference, for every compiled wallet
            n_ref += 1;
            let want = reference(&e, &ix).map_err(|f| TransactionError::InstructionError(1, InstructionError::Custom(code(f))));
            assert_eq!(o5.answer(), want, "case {case}: v0.5 vs the reference\n{ix:?}\n{}", o5.logs.join("\n"));
        }
        if o5.answer() != o4.answer() {
            // THE ONLY DIFFERENCES ALLOWED, and only where v0.4 refused: the new flag bit (set by damage), more than 12 floors
            let is_assert = ix.data.first() == Some(&OP_ASSERT) && n_acc <= MAX_ACCOUNTS;
            let bit = ix.data.get(1).is_some_and(|f| f & F_GROUP_A != 0);
            assert!(is_assert, "case {case}: v0.4 and v0.5 differ on a non-ASSERT instruction\n{ix:?}\nv0.4 {o4:?}\nv0.5 {o5:?}");
            if bit { assert_eq!(o4.fail(), Some(ff(K_DATA, D_FLAGS, 0, 0)), "case {case}: {o4:?}"); n_bit += 1; }
            else { assert_eq!(o4.fail(), Some(ff(K_DATA, D_N, 0, 0)), "case {case}: v0.4 and v0.5 differ\n{ix:?}\nv0.4 {o4:?}\nv0.5 {o5:?}"); n_more += 1; }
            continue;
        }
        let d = o5.cu as i64 - o4.cu as i64;
        *deltas.entry(d).or_default() += 1;
        if n_fl > 0 && o5.ok() { per_floor.push((n_fl, d)); }
        // dip104: here "v0.4" is the shipped v0.5 and "v0.5" is v0.6. An old instruction costs exactly 2 units more (one compare behind the old code);
        // with more than 20 accounts nothing at all; an op nobody knows gets the same answer after SIZE's own walk over its accounts
        let unknown = o5.fail().is_some_and(|f| f.kind == K_DATA && f.idx == D_OP);
        // DIP104_BASE=v04: the base is v0.4, THE PROGRAM ON CHAIN (26 Dec 2026): then v0.5's own differences are in it too (its test's -40..=120) plus the 2
        if std::env::var("DIP104_BASE").as_deref() == Ok("v04") { assert!(unknown || (-40..=122).contains(&d), "case {case}: CU v0.4 {} -> v0.6 {}\n{ix:?}", o4.cu, o5.cu); continue; }
        assert!(if n_acc > MAX_ACCOUNTS { d == 0 } else { d == 2 || unknown }, "case {case}: CU v0.5 {} -> v0.6 {}\n{ix:?}", o4.cu, o5.cu);
    }
    let worst = per_floor.iter().map(|x| x.1).max().unwrap_or(0);
    println!("differential v0.4 / v0.5 on the old format: {n_cases} cases ({n_ok} pass on v0.5, {n_floors_abort} floors aborts, {n_wf1} WF1), {n_ref} compiled-wallet ASSERTs = the host reference; \
        the same answer on every one but {n_bit} with the flag bit 0x08 (v0.4: data / flags) and {n_more} with 13..=16 floors (v0.4: data / n); CU v0.5 - v0.4 (count by difference): {deltas:?}; \
        the largest difference on a passing floors check: {worst} CU");
    assert!(n_ref > 200 && n_wf1 > 50 && n_ok > 30 && (n_more == 0 || std::env::var("DIP104_BASE").as_deref() == Ok("v04")) && n_floors_abort > 5, "coverage: ref {n_ref} wf1 {n_wf1} ok {n_ok} more {n_more} floors {n_floors_abort}");
}

/// THE NEW FORMAT: the built program = the host reference on random instructions with the group byte (valid and not), 1..=17 floors
#[test]
fn v05_new_format_is_the_reference() {
    let mut e = Env::new();
    let (pool, _) = pool(&mut e);
    let wallets = [W1, Address::new_from_array(COMPILED[1]), Address::new_from_array(COMPILED[2]), W4];
    let floor_vals: [u32; 6] = [0, 1, 5_000_000, 18_000_000, 36_000_000, 50_000_000];
    let mut r = Rng(0x79aa_5eed_c0ff_ee05);
    let (mut ok, mut a, mut all, mut grp, mut other) = (0, 0, 0, 0, 0);
    for case in 0..1_500 {
        let wallet = r.pick(&wallets);
        let n = 1 + r.below(17) as usize;
        let mut g = Guard { deadline: (r.below(4) != 0).then(|| SLOT + r.below(3)), floors: (0..n).map(|_| (r.pick(&pool).to_bytes(), r.pick(&floor_vals))).collect(),
            max_viol: r.below(n as u64) as u8, echo: r.below(2) == 0, ..Default::default() };
        // the group byte: mostly a valid group, sometimes any byte
        let n_a = 1 + r.below(n.min(15) as u64) as u8;
        g.group_a = Some(if r.below(6) == 0 { ((r.next() & 15) as u8, (r.next() & 15) as u8) } else { (n_a, r.below(n_a as u64) as u8) });
        let ix = e.gix(P5, &g, wallet, None);
        let o = e.send_ix(&wallet, ix.clone());
        let want = reference(&e, &ix).map_err(|f| TransactionError::InstructionError(1, InstructionError::Custom(code(f))));
        assert_eq!(o.answer(), want, "case {case}: v0.5 vs the reference\n{g:?}\n{}", o.logs.join("\n"));
        match o.fail().map(|f| (f.kind, f.idx)) { None => ok += 1, Some((K_FLOORS_A, _)) => a += 1, Some((K_FLOORS, _)) => all += 1, Some((K_DATA, D_GROUP)) => grp += 1, _ => other += 1 }
    }
    println!("v0.5 new format vs the host reference: 1,500 cases: {ok} pass, {a} floors_a, {all} floors, {grp} data / group, {other} other refusals: all equal");
    assert!(ok > 30 && a > 50 && all > 20 && grp > 20, "coverage: ok {ok} a {a} all {all} group {grp}");
}

#[test]
fn compute_units_table_v05() {
    let mut e = Env::new();
    let hs: Vec<Address> = (0..16).map(|_| e.token(10 * M)).collect();
    let g = |n: usize, ga: Option<(u8, u8)>| Guard { deadline: Some(SLOT + 2), floors: floors(&hs[..n]), max_viol: 3.min(n as u8 - 1), group_a: ga, ..Default::default() };
    // a listed wallet (as today's AMS wallet): through the allowlist account on each program
    let s = e.stranger.pubkey();
    let (l5, l4) = (e.list_with(P5, s), e.list_with(P4, s));
    let mut rows: Vec<(String, Option<u64>, u64, u64, u64, Option<u64>)> = vec![];
    let mut row = |e: &mut Env, name: &str, gg: &Guard, want: Option<u8>, on_v04: bool| {
        let (c1, c4) = (e.run(P5, gg, W1), e.run(P5, gg, W4));
        let ix = e.gix(P5, gg, s, Some(l5));
        let cl = e.send_ix(&s, ix);
        for (who, o) in [("v0.5 1st compiled", &c1), ("v0.5 4th compiled", &c4), ("v0.5 listed", &cl)] {
            assert_eq!(o.fail().map(|f| f.kind), want, "{name} {who}: {o:?}");
            if want.is_none() { assert!(o.ok(), "{name} {who}: {o:?}"); }
        }
        let (v4, v4l) = if on_v04 {
            let a = e.run(P4, gg, W4);
            let ix = e.gix(P4, gg, s, Some(l4));
            let b = e.send_ix(&s, ix);
            assert_eq!((a.fail().map(|f| f.kind), b.fail().map(|f| f.kind)), (want, want), "{name} on v0.4: {a:?} {b:?}");
            (Some(a.cu), Some(b.cu))
        } else { (None, None) };
        rows.push((name.to_string(), v4, c1.cu, c4.cu, cl.cu, v4l));
    };
    row(&mut e, "deadline only", &dl(SLOT + 2), None, true);
    for n in [8usize, 12] { row(&mut e, &format!("deadline + {n} floors, pass"), &g(n, None), None, true); }
    for n in [14usize, 15, 16] { row(&mut e, &format!("deadline + {n} floors, pass"), &g(n, None), None, false); }
    for n in [12usize, 14, 15, 16] { row(&mut e, &format!("deadline + {n} floors + group A (8, max_viol 2), pass"), &g(n, Some((8, 2))), None, false); }
    for i in [0usize, 3, 7] { e.set_amount(&hs[i], 5 * M); }
    row(&mut e, "deadline + 16 floors + group A, 3 of the first 8 below (abort floors_a)", &g(16, Some((8, 2))), Some(K_FLOORS_A), false);
    for k in &hs { e.set_amount(k, 0); }
    row(&mut e, "deadline + 16 floors, 16 below (abort floors)", &g(16, None), Some(K_FLOORS), false);
    row(&mut e, "deadline + 12 floors, 12 below (abort floors)", &g(12, None), Some(K_FLOORS), true);
    println!("\n| shape | v0.4 EPykqB (4th compiled) | v0.5 EgxfYgEb (1st) | v0.5 EPykqB (4th) | v0.5 listed wallet (via the allowlist) | v0.4 listed wallet |\n|---|---|---|---|---|---|");
    let f = |x: &Option<u64>| x.map_or("-".to_string(), |v| v.to_string());
    for (name, v4, c1, c4, cl, v4l) in &rows { println!("| {name} | {} | {c1} | {c4} | {cl} | {} |", f(v4), f(v4l)); }
    // the old shapes cost the same on v0.5 within a few CU a floor (printed above); the listed wallet pays the list's read on top
    for (name, v4, _, c4, cl, v4l) in &rows {
        if let Some(v4) = v4 { assert!((*c4 as i64 - *v4 as i64).abs() <= 60, "{name}: v0.4 {v4} -> v0.5 {c4}"); }
        if let Some(v) = v4l { assert!((*cl as i64 - *v as i64).abs() <= 60, "{name}: listed v0.4 {v} -> v0.5 {cl}"); }
        assert!(*cl > *c4 + 1_000 && *cl < *c4 + 2_500, "{name}: the allowlist read costs {} CU", cl - c4);
    }
    // THE BUDGET: the buy's CU limit is 110,000; the largest buy measured used 102,200 CU INCLUDING the Lighthouse deadline (about 400;
    // svm.rs BUY_MAX_CU). The worst guard shape (16 floors + group A through the allowlist) must fit what is left
    let worst = rows.iter().map(|r| r.4).max().unwrap();
    const BUY_MAX_CU: u64 = 102_200;
    const LIGHTHOUSE_CU: u64 = 400;
    const CU_LIMIT: u64 = 110_000;
    println!("\nbudget: buy max {BUY_MAX_CU} (incl. Lighthouse ~{LIGHTHOUSE_CU}) - Lighthouse + the worst guard shape {worst} = {} of the CU limit {CU_LIMIT}: {} CU to spare",
        BUY_MAX_CU - LIGHTHOUSE_CU + worst, CU_LIMIT - (BUY_MAX_CU - LIGHTHOUSE_CU + worst));
    assert!(BUY_MAX_CU - LIGHTHOUSE_CU + worst < CU_LIMIT, "the worst guard shape does not fit the buy's CU limit");
    assert!(worst < 6_000);
}
