// =====================================================================================================================
// dip63 THE LEAN TRY SHAPE (pure; DESIGN.md 6.3). Nothing here sends: a later dip63 part wires it for the "lean" send profiles,
// and lean cells stay OFF until the lead has verified every instruction below by simulation (LEAD MUST VERIFY: the marker check's
// encoding, the Approve, the CU use, and that a marked account fails the next try).
//
// Today's try (presend_live::attempt_ixs) creates our Token-2022 account with a NON-idempotent create: the double-fill guard (a
// second try finds the account and fails). A lean try leaves the creates out (a SETUP tx made them once at the arm, idempotent)
// and needs another guard, because "amount == 0" is not one (our own 1-slot sell empties the account while copies are in flight):
//   THE MARKER: the filling try sets a DELEGATE on our token account (SPL Approve, amount 1, to MARKER) right after its buy; every
//   try first asserts with Lighthouse that the account has NO delegate. A delegate survives our sell (an owner transfer leaves
//   delegate / delegated_amount alone; only the delegate spending all of it or a Revoke clears it), so every later copy fails at the
//   check, cheaply, until the account is closed (after every copy's deadline).
// A lean try, in order: SetComputeUnitLimit, SetComputeUnitPrice, the slot deadline (today's guard), the marker check, the arm's own
// guard (PD7's holder check; none for T2), buy_exact_quote_in_v3 (today's buy, min_out = the arm's price limit), the marker set
// (Approve), the tip transfer last, the loaded-data limit (today's: after the tip).
//
// THE MARKER CHECK'S ENCODING (Lighthouse L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95, github.com/Jac0xb/lighthouse, main, read 12-05):
//   programs/lighthouse/src/instruction.rs: LighthouseInstruction (Borsh, variant index = order): ..., AssertTokenAccount is the
//     10th variant = 9 { log_level: LogLevel, assertion: TokenAccountAssertion }, ONE account: target_account (read-only).
//     (The engine's live holder check [9, 0, 2, amount u64, op] is the same instruction with the Amount variant: src/predl7.rs.)
//   programs/lighthouse/src/types/assert/token_account.rs: TokenAccountAssertion = Mint 0, Owner 1, Amount 2, Delegate 3
//     { value: Option<Pubkey>, operator: EquatableOperator }, State 4, ...; Delegate is read at data offset 72 as a C COption
//     (programs/lighthouse/src/utils.rs unpack_coption: 4-byte tag [0,0,0,0] None / [1,0,0,0] Some + 32 bytes).
//   programs/lighthouse/src/types/assert/operator.rs: EquatableOperator (repr u8) Equal 0, NotEqual 1.
//   programs/lighthouse/src/processor/assert_token_account.rs: the account's owner must be spl_token or spl_token_2022 (else
//     AccountOwnerMismatch), so a Token-2022 account (pump's mints) is accepted; the base layout (delegate at 72) is the same.
//   => data = [9 (AssertTokenAccount), 0 (LogLevel::Silent, as the engine's), 3 (Delegate), 0 (Borsh Option::None), 0 (Equal)]
// THE MARKER SET: SPL Token / Token-2022 Approve = instruction 4, data [4, amount u64 LE], accounts [source (w), delegate (r),
// owner (signer)] (spl-token instruction.rs TokenInstruction::Approve; Token-2022 keeps the same instruction).
// MARKER = the program-derived address of seeds ["dip63-filled-marker"] under ComputeBudget111111111111111111111111111111 (bump
// 255): off the ed25519 curve, so no private key exists for it, and the compute-budget program never signs for an address (it makes
// no CPI). So nobody can spend the 1-token allowance (which would clear the delegate) and the mark stays until we revoke or close.
// =====================================================================================================================
use crate::build::{self, Ix, Meta};
use crate::pda;
use crate::presend_live as pl;
use crate::snipe::Launch;
use crate::snipe_build;
use crate::tx::Pk;
use std::sync::LazyLock;

pub static LIGHTHOUSE: LazyLock<Pk> = LazyLock::new(|| crate::tx::pk("L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"));
/// the marker's PDA seed (program: ComputeBudget111111111111111111111111111111; bump 255)
pub const MARKER_SEED: &[u8] = b"dip63-filled-marker";
/// MARKER = Av7MYT5tYPH8ejXmLSphXfKPY5HoDvWMptoYtHFaCpXe = find_program_address(["dip63-filled-marker"], ComputeBudget) (tested)
pub const MARKER: Pk = [147, 84, 38, 96, 101, 226, 162, 38, 31, 13, 58, 44, 88, 248, 18, 37, 59, 24, 210, 45, 181, 140, 206, 208, 25, 127, 31, 97, 156, 207, 216, 149];
/// Lighthouse AssertTokenAccount (instruction 9), log level 0, the Delegate assertion (3) with value None (0) and Equal (0)
pub const LH_ASSERT_NO_DELEGATE: [u8; 5] = [9, 0, 3, 0, 0];
/// SPL Token / Token-2022 Approve
pub const SPL_APPROVE: u8 = 4;
/// the allowance the marker carries (1 raw token: nothing of value)
pub const MARKER_AMOUNT: u64 = 1;

/// THE SETUP TX's instructions (at the arm, once per window): our Token-2022 account for the mint and the WSOL account, both with
/// the engine's idempotent create (build::create_ata_idempotent_ix); the caller adds the compute budget and the lane's tip
pub fn setup_ixs(payer: Pk, mint: Pk, token_prog: Pk) -> Vec<Ix> {
    vec![build::create_ata_idempotent_ix(payer, payer, mint, token_prog), build::create_ata_idempotent_ix(payer, payer, *snipe_build::WSOL, *pda::TOKEN_PROGRAM)]
}

/// "our token account `ata` has no delegate" (Lighthouse; fails once a try filled and set the marker)
pub fn marker_assert_ix(ata: Pk) -> Ix {
    Ix { program: *LIGHTHOUSE, accounts: vec![Meta { key: ata, signer: false, writable: false }], data: LH_ASSERT_NO_DELEGATE.to_vec() }
}

/// "mark `ata` filled": Approve MARKER for 1 raw token, signed by the account's owner
pub fn marker_set_ix(ata: Pk, owner: Pk, token_prog: Pk) -> Ix {
    let mut data = vec![SPL_APPROVE];
    data.extend_from_slice(&MARKER_AMOUNT.to_le_bytes());
    Ix { program: token_prog, accounts: vec![Meta { key: ata, signer: false, writable: true }, Meta { key: MARKER, signer: false, writable: false }, Meta { key: owner, signer: true, writable: false }], data }
}

/// the instruction indices of a lean try
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeanRoles { pub guard: u8, pub marker: u8, pub hold: Option<u8>, pub buy: u8, pub set: u8, pub tip: Option<u8>, pub ll: Option<u8> }
impl LeanRoles {
    /// as presend_live's Roles: the marker check in the ATA create's role (both are the double-fill guard: presend_live::classify then
    /// reads a marker failure as "ata_exists" = the window already filled)
    pub fn roles(&self) -> pl::Roles { pl::Roles { guard: Some(self.guard), ata: Some(self.marker), buy: Some(self.buy), tip: self.tip } }
}

/// ONE LEAN TRY (DESIGN 6.3), in order: CU limit, CU price, `guard` (the slot deadline: today's), the marker check on our Token-2022
/// account for the mint, `hold` (the arm's own guard: PD7's holder check; None for T2), the pump buy (presend_live::attempt_ixs's
/// snipe_build::buy_ix, without the ATA creates), the marker set, the tip transfer, the loaded-data limit (`ll`, after the tip as today)
#[allow(clippy::too_many_arguments)]
pub fn lean_attempt_ixs(user: Pk, l: &Launch, spend: u64, min_out: u64, cu_limit: u32, cu_price: u64, guard: Ix, hold: Option<Ix>, tip: Option<(Pk, u64)>, ll: Option<u32>)
    -> (Vec<Ix>, LeanRoles) {
    let ata = pda::ata(&user, &l.mint, &pda::TOKEN_2022);
    let mut v = Vec::with_capacity(10);
    v.push(build::cu_limit_ix(cu_limit));
    v.push(build::cu_price_ix(cu_price));
    let guard_i = v.len() as u8;
    v.push(guard);
    let marker = v.len() as u8;
    v.push(marker_assert_ix(ata));
    let hold_i = hold.map(|h| { v.push(h); (v.len() - 1) as u8 });
    let buy = v.len() as u8;
    v.push(snipe_build::buy_ix(user, l, spend, min_out, true));
    let set = v.len() as u8;
    v.push(marker_set_ix(ata, user, *pda::TOKEN_2022));
    let tip_i = tip.map(|(to, lamports)| { v.push(build::transfer_ix(user, to, lamports)); (v.len() - 1) as u8 });
    let ll_i = ll.map(|b| { v.push(build::loaded_data_limit_ix(b)); (v.len() - 1) as u8 });
    (v, LeanRoles { guard: guard_i, marker, hold: hold_i, buy, set, tip: tip_i, ll: ll_i })
}

/// the setup tx's CU limit (two idempotent ATA creates + the guard + the tip; part 5: measured in simulation, SIMULATION.md)
pub const SETUP_CU: u32 = 60_000;

/// THE SETUP TX (pure; the engine's sender builds exactly this: pssend63::send_setup): CU limit SETUP_CU, CU price `price`, the slot
/// deadline guard, the two idempotent creates (setup_ixs), the lane's tip last. (dip63 part 5: moved here from pssend63 unchanged, so
/// the read-only simulation bin dip63_sim builds the engine's own composition.)
pub fn setup_tx_ixs(user: Pk, mint: Pk, price: u64, guard: Ix, tip: Option<(Pk, u64)>) -> Vec<Ix> {
    let mut v = vec![build::cu_limit_ix(SETUP_CU), build::cu_price_ix(price), guard];
    v.extend(setup_ixs(user, mint, *pda::TOKEN_2022));
    if let Some((to, l)) = tip { v.push(build::transfer_ix(user, to, l)); }
    v
}

/// a v3 try of a lean window before its setup landed (pure; pssend63::copy_ixs): the marker set (Approve to MARKER) right after the
/// buy, the tip / limit after it. (dip63 part 5: moved here from pssend63 unchanged.)
pub fn mark_v3(ixs: &mut Vec<Ix>, roles: &mut pl::Roles, ata: Pk, user: Pk) {
    let Some(b) = roles.buy else { return };
    ixs.insert(b as usize + 1, marker_set_ix(ata, user, *pda::TOKEN_2022));
    if let Some(t) = roles.tip.as_mut() { if *t > b { *t += 1; } }
}

/// a landed lean try's result from its tx error (rec::tx_error text, as presend_live::classify): "ok", "deadline", "filled" (the
/// marker check failed: the window already filled), "holder" (the arm's own guard failed), "6042" / "buy_<code>" (the buy), "marker_set"
/// (the Approve failed), "other"
pub fn classify(err: &str, r: &LeanRoles) -> String {
    if err.is_empty() { return "ok".into(); }
    let Some(rest) = err.strip_prefix("ix") else { return "other".into() };
    let Some(n) = rest.split(':').next().and_then(|x| x.parse::<u8>().ok()) else { return "other".into() };
    if n == r.guard { return "deadline".into(); }
    if n == r.marker { return "filled".into(); }
    if Some(n) == r.hold { return "holder".into(); }
    if n == r.set { return "marker_set".into(); }
    if n == r.buy { return pl::classify(err, &r.roles()); }
    "other".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::{b58, pk};

    fn setup() -> (ed25519_dalek::SigningKey, Pk, Launch) {
        let key = ed25519_dalek::SigningKey::from_bytes(&[0x63; 32]);
        let user = key.verifying_key().to_bytes();
        (key, user, snipe_build::launch_from_target(pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump"), pk("3tNPvytXB9yTZLgh5RGdjrXVxHp89vGeCiwx9juqgp7q")))
    }
    /// the engine's slot deadline (snipe_engine guard_ix_enc: [disc, 0, 0, slot u64 LE, op], no account) and PD7's amount check
    fn deadline_ix(slot: u64) -> Ix { let mut d = vec![15, 0, 0]; d.extend(slot.to_le_bytes()); d.push(5); Ix { program: *LIGHTHOUSE, accounts: vec![], data: d } }
    /// an instruction's contents (build::Ix has no PartialEq)
    fn k(ix: &Ix) -> (Pk, Vec<Meta>, Vec<u8>) { (ix.program, ix.accounts.clone(), ix.data.clone()) }
    fn ks(v: &[Ix]) -> Vec<(Pk, Vec<Meta>, Vec<u8>)> { v.iter().map(k).collect() }
    fn holder_ix(acct: Pk, ceiling: u64) -> Ix { Ix { program: *LIGHTHOUSE, accounts: vec![Meta { key: acct, signer: false, writable: false }], data: crate::predl7::lh_token_amount_le(ceiling).to_vec() } }

    #[test]
    fn lean_marker_is_the_documented_pda() {
        assert_eq!(pda::find_program_address(&[MARKER_SEED], &crate::tx::COMPUTE_BUDGET), (MARKER, 255));
        assert_eq!(b58(&MARKER), "Av7MYT5tYPH8ejXmLSphXfKPY5HoDvWMptoYtHFaCpXe");
        assert_eq!(b58(&crate::tx::COMPUTE_BUDGET), "ComputeBudget111111111111111111111111111111");
        assert!(pda::create_program_address(&[MARKER_SEED, &[255]], &crate::tx::COMPUTE_BUDGET) == Some(MARKER), "off the curve: no key signs for it");
    }

    #[test]
    fn lean_instruction_encodings() {
        let (_, user, l) = setup();
        let ata = pda::ata(&user, &l.mint, &pda::TOKEN_2022);
        let a = marker_assert_ix(ata);
        assert_eq!((a.program, a.data.clone(), a.accounts.len()), (*LIGHTHOUSE, vec![9, 0, 3, 0, 0], 1));
        assert_eq!((a.accounts[0].key, a.accounts[0].signer, a.accounts[0].writable), (ata, false, false));
        // the same instruction family as the engine's live holder check (AssertTokenAccount 9, log level 0, then the assertion)
        assert_eq!(&crate::predl7::lh_token_amount_le(7)[..2], &a.data[..2]);
        let s = marker_set_ix(ata, user, *pda::TOKEN_2022);
        assert_eq!((s.program, s.data.clone()), (*pda::TOKEN_2022, vec![4, 1, 0, 0, 0, 0, 0, 0, 0]));
        assert_eq!(s.accounts.iter().map(|m| (m.key, m.signer, m.writable)).collect::<Vec<_>>(), vec![(ata, false, true), (MARKER, false, false), (user, true, false)]);
        // the setup: the engine's idempotent creates (data [1]) of our Token-2022 account and the WSOL account
        let su = setup_ixs(user, l.mint, *pda::TOKEN_2022);
        assert_eq!(ks(&su), ks(&[build::create_ata_idempotent_ix(user, user, l.mint, *pda::TOKEN_2022), build::create_ata_idempotent_ix(user, user, *snipe_build::WSOL, *pda::TOKEN_PROGRAM)]));
        assert!(su.iter().all(|i| i.data == vec![1] && i.program == *pda::ATA_PROGRAM));
        assert_eq!(su[0].accounts[1].key, ata);
    }

    #[test]
    fn lean_try_order_roles_and_size() {
        let (key, user, l) = setup();
        let ata = pda::ata(&user, &l.mint, &pda::TOKEN_2022);
        let tip = Some((pk("96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5"), 1_000_000));
        let hold = holder_ix(pk("9pQQc1xyqwPzYdHztDHEYkgNucYWSQsZTrzNRzdCrRdN"), 150_000_000_001);
        let (ixs, r) = lean_attempt_ixs(user, &l, 650_000_000, 12_345_678_901, 60_000, 90_000, deadline_ix(63_000_000_001), Some(hold.clone()), tip, Some(16 << 20));
        // DESIGN 6.3's order
        assert_eq!(r, LeanRoles { guard: 2, marker: 3, hold: Some(4), buy: 5, set: 6, tip: Some(7), ll: Some(8) });
        assert_eq!(ixs.len(), 9);
        assert_eq!((k(&ixs[0]), k(&ixs[1])), (k(&build::cu_limit_ix(60_000)), k(&build::cu_price_ix(90_000))));
        assert_eq!(k(&ixs[2]), k(&deadline_ix(63_000_000_001)));
        assert_eq!(k(&ixs[3]), k(&marker_assert_ix(ata)));
        assert_eq!(k(&ixs[4]), k(&hold));
        assert_eq!(k(&ixs[5]), k(&snipe_build::buy_ix(user, &l, 650_000_000, 12_345_678_901, true)), "today's buy");
        assert_eq!(k(&ixs[6]), k(&marker_set_ix(ata, user, *pda::TOKEN_2022)));
        assert_eq!(k(&ixs[7]), k(&build::transfer_ix(user, tip.unwrap().0, 1_000_000)));
        assert_eq!(k(&ixs[8]), k(&build::loaded_data_limit_ix(16 << 20)));
        assert!(!ixs.iter().any(|i| i.program == *pda::ATA_PROGRAM), "no ATA create in a lean try");
        assert_eq!(r.roles(), pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(7) });
        // ONE PACKET: the lean try with the PD7 holder check, a tip and the loaded-data limit as a signed v0 tx (pslive's sender check)
        let raw = build::sign(&build::compile_v0(user, &ixs, [0x5A; 32], &[], &[]).unwrap(), &key);
        let (today, _) = pl::attempt_ixs(user, &l, 650_000_000, 12_345_678_901, 110_000, 50_000, deadline_ix(63_000_000_001), tip);
        let mut today = today;
        today.insert(3, hold.clone());
        today.push(build::loaded_data_limit_ix(16 << 20));
        let raw_today = build::sign(&build::compile_v0(user, &today, [0x5A; 32], &[], &[]).unwrap(), &key);
        eprintln!("lean try with the PD7 holder check: {} bytes (today's PD7 try: {} bytes)", raw.len(), raw_today.len());
        assert!(raw.len() <= 1232, "{} bytes", raw.len());
        let (tx, used) = crate::tx::parse_wire(&raw).unwrap();
        assert_eq!(used, raw.len());
        assert_eq!(tx.ixs.len(), 9);
        // without the holder check / tip / limit: the indices close up; the tip stays last but for the limit
        let (ixs2, r2) = lean_attempt_ixs(user, &l, 1, 1, 60_000, 1, deadline_ix(1), None, None, None);
        assert_eq!((r2, ixs2.len()), (LeanRoles { guard: 2, marker: 3, hold: None, buy: 4, set: 5, tip: None, ll: None }, 6));
        let (_, r3) = lean_attempt_ixs(user, &l, 1, 1, 60_000, 1, deadline_ix(1), None, tip, Some(16 << 20));
        assert_eq!((r3.tip, r3.ll), (Some(6), Some(7)));
    }

    #[test]
    fn lean_classify() {
        let r = LeanRoles { guard: 2, marker: 3, hold: Some(4), buy: 5, set: 6, tip: Some(7), ll: Some(8) };
        assert_eq!(classify("", &r), "ok");
        assert_eq!(classify("ix2:custom:0x1771", &r), "deadline");
        assert_eq!(classify("ix3:custom:0x1771", &r), "filled");
        assert_eq!(classify("ix4:custom:0x1771", &r), "holder");
        assert_eq!(classify("ix5:custom:0x179a", &r), "6042");
        assert_eq!(classify("ix5:custom:0x1770", &r), "buy_6000");
        assert_eq!(classify("ix6:ie3", &r), "marker_set");
        assert_eq!(classify("ix7:ie1", &r), "other");
        assert_eq!(classify("tx3", &r), "other");
        // presend_live::classify on the Roles view: the marker is the double-fill guard
        assert_eq!(pl::classify("ix3:custom:0x1771", &r.roles()), "ata_exists");
    }
}
