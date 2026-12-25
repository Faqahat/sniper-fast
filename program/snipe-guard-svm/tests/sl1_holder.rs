//! dip101 SELLER (part 4, the holder check): THE CHECK "his token account holds at most B" as snipe-guard's ASSERT with the CURVE band on HIS account instead of
//! the curve's: [0x54, 0x03 (deadline | band), last slot u64, lo 0 u64, hi B u64], accounts [our wallet (signer), his token account, (the allowlist, for a
//! wallet that is not compiled in)]. B = floor(0.501 x his real balance). Run on the BUILT files: v0.4 (on chain) and v0.5. LiteSVM, mainnet features.
//!   no sale / a small sale / he buys more -> stopped; exactly half, a unit less, all sold, account closed -> let through; a slot past the deadline -> stopped
//!   HIS TOKENS MOVED to another account WITHOUT A SALE -> LET THROUGH: this check cannot tell it from a sale. So is an account that never existed. The try's own
//!   price limit has to stop those: it is not tested here
use litesvm::LiteSVM;
use snipe_guard::client::{decode, Guard};
use snipe_guard::logic::*;
use solana_account::Account;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_instruction_error::InstructionError;
use solana_message::Message;
use solana_transaction::Transaction;
use solana_transaction_error::TransactionError;

const CB: Address = Address::from_str_const("ComputeBudget111111111111111111111111111111");
const T22: Address = Address::from_str_const("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const TKN: Address = Address::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const GUARD: Address = Address::from_str_const("CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ");
/// compiled into the program (EPykqB..); a wallet that is not goes through the allowlist
const EPY: Address = Address::from_str_const("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x");
const LISTED: Address = Address::new_from_array([0x4c; 32]);
const HIS: Address = Address::new_from_array([0x51; 32]);
const HIS2: Address = Address::new_from_array([0x52; 32]);
const LAST: u64 = 485_000_002;

fn b_of(real: u64) -> u64 { (real as f64 * 0.501).floor() as u64 }

struct Env { svm: LiteSVM, list: Address }
impl Env {
    fn new(so: &str) -> Env {
        let mut svm = LiteSVM::new().with_sigverify(false);
        let p = format!("{}/../snipe-guard/release/{so}", env!("CARGO_MANIFEST_DIR"));
        svm.add_program(GUARD, &std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap();
        for w in [EPY, LISTED] { svm.airdrop(&w, 10_000_000_000).unwrap(); }
        svm.warp_to_slot(LAST - 1);
        // the allowlist as INIT + ADD leave it: admin, bump, n 1, our wallet
        let (list, bump) = Address::find_program_address(&[&AL_SEED], &GUARD);
        let mut d = vec![0u8; AL_LEN];
        d[..32].fill(0xAD); d[32] = bump; d[33] = 1; d[34..66].copy_from_slice(LISTED.as_ref());
        let lamports = svm.minimum_balance_for_rent_exemption(AL_LEN);
        svm.set_account(list, Account { lamports, data: d, owner: GUARD, executable: false, rent_epoch: u64::MAX }).unwrap();
        Env { svm, list }
    }
    /// a token account of `amount` raw units under token program `prog` (165 bytes; 170 with Token-2022's immutable owner)
    fn put(&mut self, k: Address, amount: u64, prog: Address) {
        let mut d = vec![0u8; if prog == T22 { 170 } else { 165 }];
        d[64..72].copy_from_slice(&amount.to_le_bytes()); d[108] = 1;
        if prog == T22 { d[165] = 2; }
        let lamports = self.svm.minimum_balance_for_rent_exemption(d.len());
        self.svm.set_account(k, Account { lamports, data: d, owner: prog, executable: false, rent_epoch: u64::MAX }).unwrap();
    }
    /// closed: no lamports, no data, the system program's
    fn close(&mut self, k: Address) { self.svm.set_account(k, Account { lamports: 0, data: vec![], owner: Address::new_from_array([0; 32]), executable: false, rent_epoch: 0 }).unwrap(); }
    /// the check alone in a transaction of wallet `w` -> (None: let through | the decoded failure, the guard's CU)
    fn run(&mut self, w: Address, b: u64) -> (Option<Fail>, u64) {
        let mut d = vec![OP_ASSERT, F_DEADLINE | F_CURVE];
        d.extend(LAST.to_le_bytes()); d.extend(0u64.to_le_bytes()); d.extend(b.to_le_bytes());
        assert_eq!(d.len(), 26);
        let ro = |k: Address| AccountMeta { pubkey: k, is_signer: false, is_writable: false };
        let mut acc = vec![AccountMeta { pubkey: w, is_signer: true, is_writable: false }, ro(HIS)];
        if w != EPY { acc.push(ro(self.list)); }
        // the engine's own encoder writes the same bytes and accounts, with his account in the curve's place
        let g = Guard { deadline: Some(LAST), curve: Some((HIS.to_bytes(), 0, b)), ..Default::default() };
        assert_eq!((g.data(), g.accounts(w.to_bytes(), Some(self.list.to_bytes()))), (d.clone(), acc.iter().map(|m| (m.pubkey.to_bytes(), m.is_signer, m.is_writable)).collect::<Vec<_>>()));
        let mut c = vec![2u8]; c.extend(50_000u32.to_le_bytes());
        let mut tx = Transaction::new_unsigned(Message::new(&[Instruction { program_id: CB, accounts: vec![], data: c }, Instruction { program_id: GUARD, accounts: acc, data: d }], Some(&w)));
        tx.message.recent_blockhash = self.svm.latest_blockhash();
        let r = self.svm.send_transaction(tx);
        self.svm.expire_blockhash();
        let (e, logs) = match r { Ok(m) => (None, m.logs), Err(f) => (Some(f.err), f.meta.logs) };
        let cu = logs.iter().find_map(|l| l.strip_prefix(&format!("Program {GUARD} consumed ")).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok())).unwrap_or(0);
        (e.map(|e| match e { TransactionError::InstructionError(1, InstructionError::Custom(c)) => decode(c).unwrap_or_else(|| panic!("not the guard's code {c}")), e => panic!("{e:?}") }), cu)
    }
}

#[test]
fn sl1_holder_check_cases() {
    for so in ["snipe_guard_v04.so", "snipe_guard_v05.so"] {
        let mut e = Env::new(so);
        for (prog, pn) in [(TKN, "Token"), (T22, "Token-2022")] {
            for (w, wn) in [(EPY, "compiled wallet"), (LISTED, "listed wallet")] {
                // an odd balance: half of it leaves one unit more than half, the reason for a B a little above
                let real = 29_629_431_818_181u64;
                let b = b_of(real);
                let mut cus = (0, 0);
                let mut t = |e: &mut Env, what: &str, amt: Option<u64>, pass: bool| {
                    match amt { Some(x) => e.put(HIS, x, prog), None => e.close(HIS) }
                    let (f, cu) = e.run(w, b);
                    assert_eq!(f.is_none(), pass, "{so} {pn} {wn}: {what}: {f:?}");
                    if let Some(f) = f { assert_eq!((f.kind, f.idx), (K_CURVE_DEEP, 0), "{what}"); cus.1 = cus.1.max(cu); } else { cus.0 = cus.0.max(cu); }
                };
                t(&mut e, "no sale", Some(real), false);
                t(&mut e, "he buys more", Some(real + 5_000_000_000), false);
                t(&mut e, "he sells 1 %", Some(real - real / 100), false);
                t(&mut e, "he sells 49 %", Some(real - real / 100 * 49), false);
                t(&mut e, "one unit above B is left", Some(b + 1), false);
                t(&mut e, "B is left", Some(b), true);
                t(&mut e, "he sells exactly half (rounded down)", Some(real - real / 2), true);
                assert!(real - real / 2 > (real as f64 * 0.5).floor() as u64, "with B = half this one would be stopped");
                t(&mut e, "he sells all, the account stays", Some(0), true);
                t(&mut e, "he sells all and closes the account", None, true);
                // MOVED, NOT SOLD: his other account has everything; the check only sees that this one is empty
                e.put(HIS2, real, prog);
                t(&mut e, "he moves all of it to another account, no sale", Some(0), true);
                t(&mut e, "he moves all of it and closes the account, no sale", None, true);
                // a balance we had wrong: his real one is under our B already -> the check never stops anything (why no unknown balance may ever send)
                t(&mut e, "our balance of him was far too high", Some(b / 2), true);
                eprintln!("{so} {pn:10} {wn:15}: 12 cases as expected; the check costs {} CU when it lets through, {} when it stops", cus.0, cus.1);
            }
        }
        // past its last slot nothing goes through, whatever he did
        e.put(HIS, 0, TKN);
        assert!(e.run(EPY, 1).0.is_none());
        e.svm.warp_to_slot(LAST); assert!(e.run(EPY, 1).0.is_none(), "the last slot itself counts");
        e.svm.warp_to_slot(LAST + 1); assert_eq!(e.run(EPY, 1).0.map(|f| f.kind), Some(K_DEADLINE));
        // a wallet that is neither compiled in nor listed gets nothing
        let x = Address::new_from_array([0x77; 32]); e.svm.airdrop(&x, 1_000_000_000).unwrap(); e.svm.warp_to_slot(LAST - 1);
        assert_eq!(e.run(x, 1).0.map(|f| (f.kind, f.idx)), Some((K_AUTH, A_NOT_LISTED)));
    }
}
