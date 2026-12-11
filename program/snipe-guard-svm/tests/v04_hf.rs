//! dip74 HOLDFLOOR (rule B "small_floor") live on the BUILT v0.4 file (LiteSVM, mainnet features, sigverify off): THE ENGINE'S OWN
//! guard instructions of a re-arm try, read from the fixture the engine's test writes with its sender builder
//! (`HF_GUARD_IX_OUT=<file> cargo test --release --bin snipe_engine dip74_hf_live_try_bytes`; default
//! ../../testdata/dip74/hf_guard_ix.txt). NO PROGRAM CHANGE: the deployed ASSERT op serves both shapes.
//!   (A) TWO ASSERTs in one transaction: CROWDEXIT's [0x54, 0x05, deadline, 8, max_viol 2, 8 floors] and, right behind it, rule B's
//!       floors-only [0x54, 0x04, 5, max_viol 1, 5 floors] on the first 5 of the same token accounts; our wallet EPykqB.. signs both
//!       (compiled into v0.4: no allowlist account)
//!         - everyone holds: pass; 1 of rule B's below: pass
//!         - 2 of rule B's below (CROWDEXIT counts 2 of 8: passes): abort "floors" cnt 2 AT THE SECOND ASSERT (instruction 2)
//!         - 3 of CROWDEXIT's others below: abort "floors" cnt 3 at the first ASSERT (instruction 1): CROWDEXIT's rule is unchanged
//!         - 1 of rule B's + 1 other below: pass (neither rule); 1 + 2: CROWDEXIT's abort
//!         - two never-created accounts of rule B's = 0 = below: the second ASSERT aborts
//!   (B) rule B's own guard [0x54, 0x05, deadline, 5, max_viol 1, 5 floors] (no CROWDEXIT guard on the try): 0 / 1 below pass, 2 abort
//!       "floors", a slot past the deadline aborts "deadline" first
//!   (C) the floors-only ASSERT alone is served (no deadline flag: no clock read); a stranger's is refused by ITS OWN AUTH; one ASSERT
//!       carries ONE (n, max_viol) group: data after it is refused "trailing"; 13 floors are refused "n"
//!   (D) the compute units: the second ASSERT for n = 2..8, the pair, rule B's own guard (printed for BUILD.md)
//! Files: $SNIPE_GUARD_SO_V04 (default ../snipe-guard/release/snipe_guard_v04.so), $HF_GUARD_IX (the fixture).
use litesvm::LiteSVM;
use snipe_guard::client::{decode, Guard};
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
const T22: Address = Address::from_str_const("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const EPY: Address = Address::from_str_const("EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x");

fn hex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() }
fn a32(s: &str) -> Address { Address::new_from_array(<[u8; 32]>::try_from(hex(s)).unwrap()) }

#[derive(Default, Clone)]
struct Ix { data: Vec<u8>, accounts: Vec<(Address, bool, bool)> }
struct Fx { program: Address, deadline: u64, user: Address, cx: Ix, b2: Ix, own: Ix, floors: Vec<(Address, u32)> }
fn fixture() -> Fx {
    let p = std::env::var("HF_GUARD_IX").unwrap_or_else(|_| format!("{}/../../testdata/dip74/hf_guard_ix.txt", env!("CARGO_MANIFEST_DIR")));
    let t = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let z = Address::new_from_array([0; 32]);
    let mut f = Fx { program: z, deadline: 0, user: z, cx: Ix::default(), b2: Ix::default(), own: Ix::default(), floors: vec![] };
    for l in t.lines().filter(|l| !l.starts_with('#')) {
        let v: Vec<&str> = l.split_whitespace().collect();
        match v.as_slice() {
            ["program", x] => f.program = a32(x),
            ["deadline", x] => f.deadline = x.parse().unwrap(),
            ["user", x] => f.user = a32(x),
            ["cx_data", x] => f.cx.data = hex(x),
            ["b2_data", x] => f.b2.data = hex(x),
            ["own_data", x] => f.own.data = hex(x),
            ["cx_account", k, s, w] => f.cx.accounts.push((a32(k), *s == "1", *w == "1")),
            ["b2_account", k, s, w] => f.b2.accounts.push((a32(k), *s == "1", *w == "1")),
            ["own_account", k, s, w] => f.own.accounts.push((a32(k), *s == "1", *w == "1")),
            ["floor", k, x] => f.floors.push((a32(k), x.parse().unwrap())),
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
    /// a Token-2022 account at `k` holding `amount` raw
    fn put(&mut self, k: Address, amount: u64) {
        let mut d = vec![0u8; 170];
        d[64..72].copy_from_slice(&amount.to_le_bytes());
        d[108] = 1; d[165] = 2;
        let lamports = self.svm.minimum_balance_for_rent_exemption(d.len());
        self.svm.set_account(k, Account { lamports, data: d, owner: T22, executable: false, rent_epoch: 0 }).unwrap();
    }
    fn clear(&mut self, k: Address) { self.svm.set_account(k, Account { lamports: 0, data: vec![], owner: Address::new_from_array([0; 32]), executable: false, rent_epoch: 0 }).unwrap(); }
    /// every floored holder holds exactly its floor (the least that passes)
    fn all_hold(&mut self) { for (k, f) in self.fx.floors.clone() { self.put(k, f as u64 * UNIT); } }
    /// holder `i` 1 raw unit under its floor
    fn below(&mut self, i: usize) { let (k, f) = self.fx.floors[i]; self.put(k, f as u64 * UNIT - 1); }
    fn ix(&self, x: &Ix) -> Instruction {
        Instruction { program_id: self.fx.program, data: x.data.clone(), accounts: x.accounts.iter().map(|(k, s, w)| AccountMeta { pubkey: *k, is_signer: *s, is_writable: *w }).collect() }
    }
    /// [CU limit, ixs..] paid by `payer` -> (the error, the guard's CU per invocation in order)
    fn run_as(&mut self, payer: &Address, ixs: Vec<Instruction>) -> (Option<TransactionError>, Vec<u64>) {
        let mut d = vec![2u8]; d.extend(200_000u32.to_le_bytes());
        let mut all = vec![Instruction { program_id: CB, accounts: vec![], data: d }];
        all.extend(ixs);
        let mut tx = Transaction::new_unsigned(Message::new(&all, Some(payer)));
        tx.message.recent_blockhash = self.svm.latest_blockhash();
        let r = self.svm.send_transaction(tx);
        self.svm.expire_blockhash();
        let pfx = format!("Program {} consumed ", self.fx.program);
        let (err, logs) = match r { Ok(m) => (None, m.logs), Err(f) => (Some(f.err), f.meta.logs) };
        let cu = logs.iter().filter_map(|l| l.strip_prefix(&pfx).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok())).collect();
        (err, cu)
    }
    fn run(&mut self, ixs: Vec<Instruction>) -> (Option<TransactionError>, Vec<u64>) { self.run_as(&EPY, ixs) }
    /// the pair of a re-arm try: CROWDEXIT's ASSERT, then rule B's
    fn pair(&mut self) -> (Option<TransactionError>, Vec<u64>) { let v = vec![self.ix(&self.fx.cx), self.ix(&self.fx.b2)]; self.run(v) }
}
/// the decoded guard failure and the instruction it happened at (0 = the CU limit, 1 = the first ASSERT, 2 = the second)
fn fail(e: &Option<TransactionError>) -> Option<(u8, Fail)> {
    match e { Some(TransactionError::InstructionError(i, InstructionError::Custom(c))) => decode(*c).map(|f| (*i, f)), _ => None }
}

#[test]
fn holdfloor_two_asserts_and_own_guard_on_v04() {
    let mut e = Env::new();
    let (dl, n_cx, n_b) = (e.fx.deadline, 8usize, 5usize);
    assert_eq!((e.fx.user, e.fx.floors.len()), (EPY, n_cx));
    // the engine's bytes, exactly
    let fls = e.fx.floors.clone();
    let fl = move |n: usize| -> Vec<u8> { fls[..n].iter().flat_map(|f| f.1.to_le_bytes()).collect() };
    let mut want_cx = vec![OP_ASSERT, F_DEADLINE | F_FLOORS]; want_cx.extend(dl.to_le_bytes()); want_cx.extend([n_cx as u8, 2]); want_cx.extend(fl(n_cx));
    let mut want_b2 = vec![OP_ASSERT, F_FLOORS, n_b as u8, 1]; want_b2.extend(fl(n_b));
    let mut want_own = vec![OP_ASSERT, F_DEADLINE | F_FLOORS]; want_own.extend(dl.to_le_bytes()); want_own.extend([n_b as u8, 1]); want_own.extend(fl(n_b));
    assert_eq!((&e.fx.cx.data, &e.fx.b2.data, &e.fx.own.data), (&want_cx, &want_b2, &want_own));
    for (x, n) in [(&e.fx.cx, n_cx), (&e.fx.b2, n_b), (&e.fx.own, n_b)] {
        assert_eq!(x.accounts[0], (EPY, true, false), "our wallet signs, read-only");
        assert_eq!(x.accounts[1..].iter().map(|a| { assert!(!a.1 && !a.2); a.0 }).collect::<Vec<_>>(), e.fx.floors[..n].iter().map(|f| f.0).collect::<Vec<_>>(), "the floor accounts, read-only");
    }
    // ---- (A) the pair
    e.all_hold();
    let (err, cu) = e.pair();
    assert!(err.is_none() && cu.len() == 2, "everyone holds: {err:?} {cu:?}");
    let (cu_cx, cu_b2) = (cu[0], cu[1]);
    e.below(1);
    assert!(e.pair().0.is_none(), "1 of rule B's below: pass");
    e.below(3);
    let (err, cu) = e.pair();
    let (at, f) = fail(&err).expect("a decoded guard failure");
    assert_eq!((at, f.kind, f.cnt), (2, K_FLOORS, 2), "2 of rule B's below: its ASSERT aborts (CROWDEXIT counted 2 of 8 and passed): {f:?}");
    let cu_b2_abort = cu[1];
    e.all_hold();
    for i in [5, 6, 7] { e.below(i); }
    let (err, _) = e.pair();
    assert_eq!(fail(&err).map(|(at, f)| (at, f.kind, f.cnt)), Some((1, K_FLOORS, 3)), "3 of CROWDEXIT's others below: CROWDEXIT's ASSERT aborts, as without rule B");
    e.all_hold();
    e.below(0); e.below(6);
    assert!(e.pair().0.is_none(), "1 of rule B's + 1 other below: neither rule");
    e.below(7);
    assert_eq!(fail(&e.pair().0).map(|(at, f)| (at, f.kind, f.cnt)), Some((1, K_FLOORS, 3)), "1 + 2: CROWDEXIT's abort");
    e.all_hold();
    let (k2, k4) = (e.fx.floors[2].0, e.fx.floors[4].0);
    e.clear(k2); e.clear(k4);
    let (at, f) = fail(&e.pair().0).expect("two never-created accounts");
    assert_eq!((at, f.kind, f.cnt, f.gap), (2, K_FLOORS, 2, 0), "never created = 0 = below");
    // ---- (B) rule B's own guard instruction (no CROWDEXIT guard on the try)
    e.all_hold();
    let own = e.ix(&e.fx.own);
    let (err, cu) = e.run(vec![own.clone()]);
    assert!(err.is_none(), "{err:?}");
    let cu_own = cu[0];
    e.below(4);
    assert!(e.run(vec![own.clone()]).0.is_none(), "1 below: pass");
    e.below(0);
    assert_eq!(fail(&e.run(vec![own.clone()]).0).map(|(at, f)| (at, f.kind, f.cnt)), Some((1, K_FLOORS, 2)), "2 below: abort");
    // ---- (C) the floors-only ASSERT alone; its own AUTH; one group per instruction; the floor limit
    e.all_hold();
    let b2 = e.ix(&e.fx.b2);
    assert!(e.run(vec![b2.clone()]).0.is_none(), "a floors-only ASSERT is served without a deadline");
    let stranger = Keypair::new().pubkey();
    e.svm.airdrop(&stranger, 1_000_000_000).unwrap();
    let mut b2s = b2.clone();
    b2s.accounts[0] = AccountMeta { pubkey: stranger, is_signer: true, is_writable: false };
    assert_eq!(fail(&e.run_as(&stranger, vec![b2s]).0).map(|(_, f)| f.kind), Some(K_AUTH), "the second ASSERT has its own AUTH");
    let mut two_groups = e.ix(&e.fx.cx);
    two_groups.data.extend([n_b as u8, 1]); two_groups.data.extend(fl(n_b));
    assert_eq!(fail(&e.run(vec![two_groups]).0).map(|(_, f)| (f.kind, f.idx)), Some((K_DATA, D_TRAILING)), "one (n, max_viol) group per ASSERT: a second group is refused");
    let gone = |b: u8| { let mut k = [0u8; 32]; k[0] = 0x74; k[1] = b; k[31] = 1; k };
    let many = Guard { floors: (0..13u8).map(|i| (gone(i), 1)).collect(), max_viol: 1, ..Default::default() };
    let ix13 = Instruction { program_id: e.fx.program, data: many.data(), accounts: many.accounts(EPY.to_bytes(), None).into_iter().map(|(k, s, w)| AccountMeta { pubkey: Address::new_from_array(k), is_signer: s, is_writable: w }).collect() };
    assert_eq!(fail(&e.run(vec![ix13]).0).map(|(_, f)| (f.kind, f.idx)), Some((K_DATA, D_N)), "at most 12 floors per ASSERT");
    // ---- (D) the compute units (the guard's own consumption per instruction)
    let mut table = Vec::new();
    for n in 2..=8usize {
        e.all_hold();
        let g2 = Guard { floors: e.fx.floors[..n].iter().map(|f| (f.0.to_bytes(), f.1)).collect(), max_viol: 1, ..Default::default() };
        let ix = Instruction { program_id: e.fx.program, data: g2.data(), accounts: g2.accounts(EPY.to_bytes(), None).into_iter().map(|(k, s, w)| AccountMeta { pubkey: Address::new_from_array(k), is_signer: s, is_writable: w }).collect() };
        let cx = e.ix(&e.fx.cx);
        let (err, cu) = e.run(vec![cx.clone(), ix.clone()]);
        assert!(err.is_none() && cu.len() == 2, "n {n}: {err:?}");
        let g1 = Guard { deadline: Some(dl), ..g2.clone() };
        let ix1 = Instruction { program_id: e.fx.program, data: g1.data(), accounts: ix.accounts.clone() };
        let (err1, cu1) = e.run(vec![ix1]);
        assert!(err1.is_none());
        table.push(format!("n {n}: second ASSERT {} CU (pair {}), own guard {} CU", cu[1], cu[0] + cu[1], cu1[0]));
        assert!(cu[1] < 2_000 && cu[0] + cu[1] < 4_000 && cu1[0] < 2_000, "n {n}: {cu:?} {cu1:?}");
    }
    eprintln!("dip74 HOLDFLOOR on v0.4 (the engine's instructions): CROWDEXIT's ASSERT (deadline + 8 floors) {cu_cx} CU + rule B's floors-only ASSERT (5 floors) {cu_b2} CU (abort {cu_b2_abort}) = {} CU; rule B's own guard (deadline + 5 floors) {cu_own} CU", cu_cx + cu_b2);
    for t in &table { eprintln!("dip74 HOLDFLOOR CU: {t}"); }
    // the deadline is the first ASSERT's: a slot past it aborts "deadline" there, whatever rule B's holders do (last: the clock moves on)
    e.all_hold();
    e.svm.warp_to_slot(dl + 1);
    assert_eq!(fail(&e.pair().0).map(|(at, f)| (at, f.kind)), Some((1, K_DEADLINE)));
    assert_eq!(fail(&e.run(vec![own]).0).map(|(at, f)| (at, f.kind)), Some((1, K_DEADLINE)));
}
