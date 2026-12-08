//! dip71 LEADCOPY on the BUILT v0.4 file (LiteSVM, mainnet features, sigverify off): THE ENGINE'S OWN leader-floor ASSERT, read from the
//! fixture the engine's test writes with its sender builder (`LC_GUARD_IX_OUT=<file> cargo test --release --bin snipe_engine
//! dip71_lc_live_try_bytes`; default ../../testdata/dip71/lc_guard_ix.txt): [0x54, 0x05 (deadline | floors), deadline, n 6, max_viol 5,
//! 6 x floor 1 whole token], accounts [EPykqB.. (signer, compiled into v0.4)] + the six leaders' Token-2022 ATAs of the mint.
//!   - no leader ATA exists (never created = 0): abort "floors", cnt 6
//!   - one leader ATA holds exactly 1 token (1,000,000 raw): pass; 999,999 raw: abort; a real buy's bag (5M tokens): pass
//!   - two hold: pass; the holder sells out (0): abort again
//!   - a legacy SPL Token account holding (the guard reads both programs): pass; an uninitialized / foreign-owned account: 0
//!   - the deadline is checked first (a slot past it: "deadline")
//!   - the CU of a pass / an abort
//! Files: $SNIPE_GUARD_SO_V04 (default ../snipe-guard/release/snipe_guard_v04.so), $LC_GUARD_IX (the fixture).
use litesvm::LiteSVM;
use snipe_guard::client::decode;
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
const EPY: Address = Address::from_str_const("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x");

fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
fn a32(s: &str) -> Address { Address::new_from_array(<[u8; 32]>::try_from(hex(s)).unwrap()) }

struct Fx { program: Address, data: Vec<u8>, deadline: u64, accounts: Vec<(Address, bool, bool)>, leaders: Vec<Address> }
fn fixture() -> Fx {
    let p = std::env::var("LC_GUARD_IX").unwrap_or_else(|_| format!("{}/../../testdata/dip71/lc_guard_ix.txt", env!("CARGO_MANIFEST_DIR")));
    let t = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let mut f = Fx { program: Address::new_from_array([0; 32]), data: vec![], deadline: 0, accounts: vec![], leaders: vec![] };
    for l in t.lines().filter(|l| !l.starts_with('#')) {
        let v: Vec<&str> = l.split_whitespace().collect();
        match v.as_slice() {
            ["program", x] => f.program = a32(x),
            ["data", x] => f.data = hex(x),
            ["deadline", x] => f.deadline = x.parse().unwrap(),
            ["account", k, s, w] => f.accounts.push((a32(k), *s == "1", *w == "1")),
            ["leader", k] => f.leaders.push(a32(k)),
            _ => {}
        }
    }
    f
}

struct Env { svm: LiteSVM, fx: Fx }
impl Env {
    fn new() -> Env {
        let fx = fixture();
        let mut svm = LiteSVM::new().with_sigverify(false);
        let so = std::env::var("SNIPE_GUARD_SO_V04").unwrap_or_else(|_| format!("{}/../snipe-guard/release/snipe_guard_v04.so", env!("CARGO_MANIFEST_DIR")));
        svm.add_program(fx.program, &std::fs::read(&so).unwrap_or_else(|e| panic!("{so}: {e}"))).unwrap();
        svm.airdrop(&EPY, 10_000_000_000).unwrap();
        svm.warp_to_slot(fx.deadline - 10);
        Env { svm, fx }
    }
    /// a token account at `k` (Token-2022 size, `owner` program) holding `amount` raw; state byte 108 = `state`
    fn put_token(&mut self, k: Address, amount: u64, owner: Address, state: u8) {
        let mut d = vec![0u8; 170];
        d[64..72].copy_from_slice(&amount.to_le_bytes());
        d[108] = state; d[165] = 2;
        let lamports = self.svm.minimum_balance_for_rent_exemption(d.len());
        self.svm.set_account(k, Account { lamports, data: d, owner, executable: false, rent_epoch: 0 }).unwrap();
    }
    fn clear(&mut self, k: Address) { self.svm.set_account(k, Account { lamports: 0, data: vec![], owner: Address::new_from_array([0; 32]), executable: false, rent_epoch: 0 }).unwrap(); }
    /// the engine's instruction (CU limit first, as in a try: the guard's index differs, the decoded failure does not)
    fn run(&mut self) -> (Option<TransactionError>, u64) {
        let ix = Instruction { program_id: self.fx.program, data: self.fx.data.clone(),
            accounts: self.fx.accounts.iter().map(|(k, s, w)| AccountMeta { pubkey: *k, is_signer: *s, is_writable: *w }).collect() };
        let mut d = vec![2u8]; d.extend(200_000u32.to_le_bytes());
        let mut tx = Transaction::new_unsigned(Message::new(&[Instruction { program_id: CB, accounts: vec![], data: d }, ix], Some(&EPY)));
        tx.message.recent_blockhash = self.svm.latest_blockhash();
        let r = self.svm.send_transaction(tx);
        self.svm.expire_blockhash();
        let pfx = format!("Program {} consumed ", self.fx.program);
        let (err, logs) = match r { Ok(m) => (None, m.logs), Err(f) => (Some(f.err), f.meta.logs) };
        let cu = logs.iter().find_map(|l| l.strip_prefix(&pfx).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok())).unwrap_or(0);
        (err, cu)
    }
    fn fail(&mut self) -> Option<Fail> { match self.run().0 { Some(TransactionError::InstructionError(1, InstructionError::Custom(c))) => decode(c), _ => None } }
}

#[test]
fn lc_leader_floors_on_v04() {
    let mut e = Env::new();
    let n = e.fx.leaders.len();
    assert_eq!(n, 6, "the six on-chain leaders");
    // the study's layout, exactly
    let mut want = vec![OP_ASSERT, F_DEADLINE | F_FLOORS];
    want.extend(e.fx.deadline.to_le_bytes());
    want.push(n as u8); want.push(n as u8 - 1);
    for _ in 0..n { want.extend(1u32.to_le_bytes()); }
    assert_eq!(e.fx.data, want);
    assert_eq!(e.fx.accounts[0], (EPY, true, false), "our wallet signs, read-only");
    assert_eq!(e.fx.accounts.len(), 1 + n);
    let atas: Vec<Address> = e.fx.accounts[1..].iter().map(|a| { assert!(!a.1 && !a.2, "floor accounts are read-only, not signers"); a.0 }).collect();
    // no leader holds (no ATA was ever created): abort "floors", all six below
    for k in &atas { assert!(e.svm.get_account(k).is_none_or(|a| a.data.is_empty())); }
    let (err, cu_abort) = e.run();
    assert!(err.is_some());
    let f = e.fail().expect("a decoded guard failure");
    assert_eq!((f.kind, f.cnt as usize), (K_FLOORS, n), "{f:?}");
    // one leader (index 3) holds exactly one token: pass
    e.put_token(atas[3], 1_000_000, T22, 1);
    let (err, cu_pass) = e.run();
    assert!(err.is_none(), "{err:?}");
    // 999,999 raw is below the 1-token floor: abort
    e.put_token(atas[3], 999_999, T22, 1);
    assert_eq!(e.fail().map(|f| (f.kind, f.cnt as usize)), Some((K_FLOORS, n)));
    // a leader's real buy (5M tokens): pass; a second leader too: pass
    e.put_token(atas[3], 5_000_000_000_000, T22, 1);
    assert!(e.run().0.is_none());
    e.put_token(atas[0], 2_000_000_000_000, T22, 1);
    assert!(e.run().0.is_none());
    // both sell out (0): abort
    e.put_token(atas[3], 0, T22, 1);
    e.put_token(atas[0], 0, T22, 1);
    assert_eq!(e.fail().map(|f| f.kind), Some(K_FLOORS));
    // a legacy SPL Token account holding: read too -> pass
    e.put_token(atas[5], 3_000_000, TKN, 1);
    assert!(e.run().0.is_none(), "the guard reads Token and Token-2022 accounts");
    // uninitialized (state 0) or foreign-owned token-shaped accounts count 0
    e.put_token(atas[5], 3_000_000, TKN, 0);
    assert_eq!(e.fail().map(|f| f.kind), Some(K_FLOORS), "uninitialized = 0");
    e.put_token(atas[5], 3_000_000, Address::new_from_array([0x99; 32]), 1);
    assert_eq!(e.fail().map(|f| f.kind), Some(K_FLOORS), "foreign-owned = 0");
    e.clear(atas[5]);
    // the deadline first: a slot past it aborts "deadline" even with a leader holding
    e.put_token(atas[1], 5_000_000_000_000, T22, 1);
    assert!(e.run().0.is_none());
    e.svm.warp_to_slot(e.fx.deadline + 1);
    assert_eq!(e.fail().map(|f| f.kind), Some(K_DEADLINE));
    eprintln!("dip71 LC guard on v0.4: {n} leader floors; pass {cu_pass} CU, abort {cu_abort} CU (guard instruction only)");
}
