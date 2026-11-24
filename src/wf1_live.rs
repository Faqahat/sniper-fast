// =====================================================================================================================
// dip62 WF1 LIVE: the pure parts (no clock, no I/O, no engine state). SPEC: ~/sniper-studies/sniper-presend-rivals/wf1/SPEC.md
// section 9; the guard program: ~/sniper-wf1guard (its tests pin the same data bytes and decode the try built here).
//
//   GUARD     the WF1 instruction of OUR snipe-guard program (merged: `Layout`), FIRST in the try: opcode 0x57, last valid slot, T, B, n, flags + the watched token
//             accounts, our own token account, the bonding curve. Errors 1..6 (see `guard_class`).
//   VALUES    B = the curve at the armed slot's start + 1 SOL; T = 0.989 SOL worth of tokens at level B (SPEC 4); the buy's
//             min tokens out is what `size` buys with the curve at B x 1.135, so it fills only with the curve at or below that.
//   SPLIT     which listed wallets a try carries (SPEC 9.4), `slices`.
//   TRY       v1 format (SIMD-0385; SPEC 9.5): guard, account creation, WSOL account creation, pump buy, tip; CU limit and
//             priority fee in the header; up to 40 watched accounts. LEGACY FALLBACK: the engine's usual attempt (compute-budget
//             x 2 first, the guard at index 2) with at most 9 watched accounts (1,232 bytes).
//   CLASSES   a landed try's result by guard error code.
//   BREAK-EVEN the paper's break-even catch rate for a size, tries per armed slot and the failed try's fee (SCALE.md).
// =====================================================================================================================
use crate::build::{self, Ix, Meta};
use crate::presend_live as pl;
use crate::snipe::Launch;
use crate::wf1::{Mask, K0, LIVE_MAX_LIST};

pub type Pk = [u8; 32];

/// WHERE THE GUARD LIVES. Merged (the default, owner 11-24 "we will merge"): the WF1 instruction of OUR snipe-guard program
/// (program/snipe-guard v0.3, op 0x57; served only with more than 20 accounts: fewer are padded with repeats of the last one; its
/// failures are that program's opaque codes of kind wf1). Standalone: the separate wf1-guard program (~/sniper-wf1guard, op 1,
/// plain error codes 1..6): kept for its tests, not used by the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout { Merged, Standalone }
impl Layout {
    pub const fn op(self) -> u8 { match self { Layout::Merged => OP, Layout::Standalone => OP_STANDALONE } }
    /// the fewest accounts the instruction must carry
    pub const fn min_accounts(self) -> usize { match self { Layout::Merged => MERGED_MIN_ACCOUNTS, Layout::Standalone => 0 } }
}
pub const OP: u8 = snipe_guard::logic::OP_WF1;
pub const OP_STANDALONE: u8 = 1;
/// snipe-guard serves its WF1 instruction only with more than its old instructions' 20 accounts
pub const MERGED_MIN_ACCOUNTS: usize = snipe_guard::logic::MAX_ACCOUNTS + 1;
pub const DATA_LEN: usize = 27;
/// the guard reads at most this many watched accounts
pub const MAX_N: usize = 40;
pub const F_OWN: u8 = 1;
pub const F_CURVE: u8 = 2;
/// watched accounts per try: v1 (SPEC 9.5) and the legacy fallback (measured: 9 fit in 1,232 bytes next to the buy)
pub const PER_V1: usize = 40;
pub const PER_LEGACY: usize = 9;
/// a v1 try's loaded-accounts data limit when the run has no --loaded-data-limit (our buy loads ~12.5 MB: speed16.rs)
pub const V1_LOADED_DEFAULT: u32 = 16 * 1024 * 1024;
/// the smallest loaded-accounts data limit a WF1 try or probe may carry (= speed16's LL_MIN, 13 MiB). Why: SIMD-0186 counts the
/// programdata of EVERY upgradeable program a transaction NAMES, invoked or not: the pump program alone brings ~10.5 MB. r109 (11-24):
/// the probe named pump (so the feeds deliver it) with a 1 MiB limit and every try failed MaxLoadedAccountsDataSizeExceeded
pub const LOADED_MIN: u32 = 13 << 20;
pub const LOADED_MAX: u32 = 64 << 20;

/// the guard's 27 data bytes (SPEC 9.2) for the merged program
pub fn guard_data(last_slot: u64, t: u64, b: u64, n: u8, flags: u8) -> Vec<u8> { guard_data_l(Layout::Merged, last_slot, t, b, n, flags) }
pub fn guard_data_l(l: Layout, last_slot: u64, t: u64, b: u64, n: u8, flags: u8) -> Vec<u8> {
    let mut d = Vec::with_capacity(DATA_LEN);
    d.push(l.op());
    d.extend(last_slot.to_le_bytes());
    d.extend(t.to_le_bytes());
    d.extend(b.to_le_bytes());
    d.push(n);
    d.push(flags);
    d
}

/// THE GUARD INSTRUCTION: `watched` (1..=40 token accounts), then our own token account, then the bonding curve; all read-only,
/// none signs. None: no watched account / more than 40
pub fn guard_ix(program: Pk, last_slot: u64, t: u64, b: u64, watched: &[Pk], own: Option<Pk>, curve: Option<Pk>) -> Option<Ix> { guard_ix_l(Layout::Merged, program, last_slot, t, b, watched, own, curve) }
/// ... in a given layout. Merged: fewer than 21 accounts are padded with repeats of the last one (the program ignores accounts past
/// the ones it reads; a repeat costs one byte of the transaction, no new key)
#[allow(clippy::too_many_arguments)]
pub fn guard_ix_l(l: Layout, program: Pk, last_slot: u64, t: u64, b: u64, watched: &[Pk], own: Option<Pk>, curve: Option<Pk>) -> Option<Ix> {
    if watched.is_empty() || watched.len() > MAX_N { return None; }
    let ro = |key: Pk| Meta { key, signer: false, writable: false };
    let mut accounts: Vec<Meta> = watched.iter().map(|k| ro(*k)).collect();
    let mut flags = 0;
    if let Some(o) = own { accounts.push(ro(o)); flags |= F_OWN; }
    if let Some(c) = curve { accounts.push(ro(c)); flags |= F_CURVE; }
    while accounts.len() < l.min_accounts() { let last = accounts.last()?.clone(); accounts.push(last); }
    Some(Ix { program, accounts, data: guard_data_l(l, last_slot, t, b, watched.len() as u8, flags) })
}

/// B (lamports of virtual SOL) for a curve at the slot's start
pub fn b_of(vsol: u64, rise: u64) -> u64 { vsol + rise }
/// T (raw tokens): `t_sol` lamports worth at level B (price = B^2 / K); never 0
pub fn t_of(b: u64, t_sol: f64) -> u64 { let bf = b as f64; ((t_sol / (bf * bf / K0)) as u64).max(1) }

/// THE BUY'S LIMIT: min tokens out = what `spend` (fee rate `fr` on top) buys with the curve at B x cap, on the pool's own constant
/// (vsol x vtok). The buy then fills only while the curve's virtual SOL is at or below B x cap. -> (min tokens out, the limit
/// price, the limit state's virtual SOL); None: no pool / nothing to buy
pub fn min_out(vsol: u64, vtok: u64, b: u64, cap: f64, spend: u64, fr: f64) -> Option<(u64, f64, u64)> {
    if vsol == 0 || vtok == 0 || spend == 0 || !(cap >= 1.0) || !(fr >= 0.0 && fr < 1.0) { return None; }
    let k = vsol as f64 * vtok as f64;
    let vl = (b as f64 * cap).min(pl::UNTRADE_V as f64 - 1.0);
    let tl = k / vl;
    let x = spend as f64 / (1.0 + fr);
    let q = (tl * x / (vl + x)).floor();
    if !(q >= 1.0) { return None; }
    Some((q as u64, vl / tl, vl as u64))
}

/// THE SPLIT: which listed wallets (0-based rank index) each try of an armed token-slot carries. `n_list` wallets (up to 240: the
/// preload decides), `per` watched accounts per try (40 in v1, 9 in the legacy format).
///   `k` RANK BLOCKS: try 1 = ranks 1..per, try 2 = per+1..2 per, ... (a block past the end of the list is not built). Wallets
///     beyond k x per are NOT carried.
///   `active_try` (off by default: the size study found it adds nothing on paper and costs its fee): one MORE try with the first
///     `per` wallets of `active` = the order "a candidate buy in the last 4,200 slots first, then by rank" (`Core::active_order`).
///     k 2 + the active try on an 80-wallet list = SPEC 9.4.
/// `excl` = the wallets no try may carry (the token's creator / already holds >= T): taken out of their block (the blocks do
/// not shift) and out of the active order. A try left with no wallet is not built.
pub fn slices(n_list: usize, excl: &Mask, active: &[u8], k: usize, per: usize, active_try: bool) -> Vec<Vec<u8>> {
    let per = per.clamp(1, MAX_N);
    let n = n_list.min(LIVE_MAX_LIST);
    let ok = |i: usize| i < n && !excl.has(i);
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(k + 1);
    for b in 0..k {
        let v: Vec<u8> = (b * per..((b + 1) * per).min(n)).filter(|i| ok(*i)).map(|i| i as u8).collect();
        if !v.is_empty() { out.push(v); }
    }
    if active_try {
        let mut seen = Mask::default();
        let mut v: Vec<u8> = Vec::with_capacity(per);
        // (a wallet the order does not name stands behind it, by rank)
        for i in active.iter().map(|i| *i as usize).chain(0..n) {
            if v.len() >= per { break; }
            if ok(i) && !seen.has(i) { seen.set(i); v.push(i as u8); }
        }
        if !v.is_empty() { out.push(v); }
    }
    out
}

/// how many tries an armed token-slot gets and how many listed wallets they carry: (tries, wallets in a rank block, wallets not
/// carried by any block) for a list of `n_list` (no exclusion)
pub fn split_of(n_list: usize, k: usize, per: usize, active_try: bool) -> (usize, usize, usize) {
    let n = n_list.min(LIVE_MAX_LIST);
    let per = per.clamp(1, MAX_N);
    let carried = n.min(k * per);
    (carried.div_ceil(per) + (active_try && n > 0) as usize, carried, n - carried)
}

/// the try after the guard in the v1 format: the NON-idempotent Token-2022 account creation of `user` for the mint (the double-fill
/// guard), the idempotent WSOL account creation, the pump buy, one tip transfer last. Roles: guard 0, creation 1, buy 3, tip 4
pub fn try_ixs_v1(user: Pk, l: &Launch, spend: u64, min_out: u64, guard: Ix, tip: Option<(Pk, u64)>) -> (Vec<Ix>, pl::Roles) {
    let mut v = Vec::with_capacity(5);
    let mut r = pl::Roles { guard: Some(0), ..Default::default() };
    v.push(guard);
    r.ata = Some(v.len() as u8);
    v.push(pl::create_ata_ix(user, user, l.mint, *crate::pda::TOKEN_2022));
    v.push(build::create_ata_idempotent_ix(user, user, *crate::snipe_build::WSOL, *crate::pda::TOKEN_PROGRAM));
    r.buy = Some(v.len() as u8);
    v.push(crate::snipe_build::buy_ix(user, l, spend, min_out, true));
    if let Some((to, lamports)) = tip { r.tip = Some(v.len() as u8); v.push(build::transfer_ix(user, to, lamports)); }
    (v, r)
}

/// A LANE PROBE's instructions (never a fill: there is NO buy in it): the guard with `n_watched` accounts that do not exist + `pad`
/// more read-only accounts, T = u64::MAX and last valid slot 0 (it fails with error 1; were error 1 ever passed it would fail with
/// 2), then one tip transfer (reverted with the failed transaction). The keys are derived from `seed` (unique per probe try).
/// THE PUMP PROGRAM'S ADDRESS IS ONE OF THE PADDING ACCOUNTS (read-only, never invoked): the engine's executed / shred feeds deliver
/// only transactions that NAME an account they subscribe to (the pump program), as every real try does. The first probe (r108, 11-24)
/// had no such account: all 20 tries landed on chain and the engine saw none. With it the probe travels the same feed path as a try.
pub fn probe_ixs(user: Pk, program: Pk, seed: u64, n_watched: usize, pad: usize, tip: Option<(Pk, u64)>) -> (Vec<Ix>, pl::Roles) {
    use sha2::Digest;
    let key = |i: usize| -> Pk { let mut h = sha2::Sha256::new(); h.update(b"wf1-lane-probe"); h.update(seed.to_le_bytes()); h.update((i as u64).to_le_bytes()); h.finalize().into() };
    let watched: Vec<Pk> = (0..n_watched.clamp(1, MAX_N)).map(key).collect();
    let mut g = guard_ix(program, 0, u64::MAX, u64::MAX, &watched, None, None).expect("1..=40 watched");
    g.accounts.push(Meta { key: *crate::snipe::PUMP, signer: false, writable: false });
    for i in 1..pad { g.accounts.push(Meta { key: key(1_000 + i), signer: false, writable: false }); }
    let mut v = vec![g];
    let mut r = pl::Roles { guard: Some(0), ..Default::default() };
    if let Some((to, lamports)) = tip { r.tip = Some(1); v.push(build::transfer_ix(user, to, lamports)); }
    (v, r)
}

/// A v1 LANE PROBE message: `probe_ixs` (40 watched that do not exist, 16 padding with the pump program first, the tip) compiled as
/// v1 with the given CU limit, total priority fee and LOADED-DATA LIMIT (the same limit as a real try: the probe tests it too)
pub fn probe_v1(user: Pk, program: Pk, seed: u64, tip: Option<(Pk, u64)>, bh: [u8; 32], cu_limit: u32, priority_fee: u64, loaded: u32) -> Result<build::Message, String> {
    let (ixs, _) = probe_ixs(user, program, seed, PER_V1, 16, tip);
    build::compile_v1(user, &ixs, bh, cu_limit, priority_fee, loaded)
}

/// THE ROLES OF A LANDED TRANSACTION FROM ITS OWN INSTRUCTIONS (the first instruction calling `guard`, the ATA program, pump; the
/// last System instruction = the tip). Never from `tx.v1`: r110 (11-24) showed the executed feed's arrivals of our v1 probe with v1 =
/// false, so a format-based index (2) missed the guard at 0 and every correct probe result read as "other"
pub fn roles_in(tx: &crate::tx::Tx, guard: Pk) -> pl::Roles {
    let at = |want: &Pk| tx.ixs.iter().position(|ix| tx.keys.get(ix.program as usize) == Some(want)).map(|i| i as u8);
    let sys = *crate::pda::SYSTEM_PROGRAM;
    pl::Roles { guard: at(&guard), ata: at(&crate::pda::ATA_PROGRAM), buy: at(&crate::snipe::PUMP),
        tip: tx.ixs.iter().rposition(|ix| tx.keys.get(ix.program as usize) == Some(&sys)).map(|i| i as u8) }
}

/// a v1 transaction's loaded-accounts data limit from its header (None: not v1, or the limit is not set)
pub fn v1_loaded_limit(raw: &[u8]) -> Option<u32> {
    if *raw.first()? != 0x81 { return None; }
    let mask = u32::from_le_bytes(raw.get(4..8)?.try_into().ok()?);
    if mask & 0b1000 == 0 { return None; }
    let naddr = *raw.get(41)? as usize;
    let words = 42 + 32 * naddr;
    let i = (mask & 0b0111).count_ones() as usize;
    Some(u32::from_le_bytes(raw.get(words + 4 * i..words + 4 * i + 4)?.try_into().ok()?))
}

/// the guard's error codes
pub const E_HOLD: u32 = 1;
pub const E_SLOT: u32 = 2;
pub const E_OWN: u32 = 3;
pub const E_DATA: u32 = 4;
pub const E_ACCOUNTS: u32 = 5;
pub const E_FLOOR: u32 = 6;
/// every result a landed WF1 try can have, in the order the tables print them
pub const CLASSES: [&str; 14] = ["ok", "g1_no_holder", "g2_slot", "g3_own", "g4_data", "g5_accounts", "g6_floor", "g_other", "ata_exists", "6042", "buy_other", "loaded_data_exceeded", "tx_other", "other"];

/// A LANDED WF1 TRY'S RESULT from its transaction error (`rec::tx_error` text: "ix{N}:custom:0x{code}", "ix{N}:ie{k}", "tx{k}",
/// "" = success): "ok"; at the guard "g1_no_holder" (no watched wallet holds T yet: the normal failed try), "g2_slot" (landed after
/// its last valid slot), "g3_own" (we already hold), "g4_data", "g5_accounts", "g6_floor" (the curve is under B: the listed buy was
/// sold into), "g_other"; "ata_exists" (our account exists: the double-fill guard); "6042" (the curve is above B x cap: too many
/// buys ahead of us); "buy_other"; "other"
pub fn classify(err: &str, r: &pl::Roles) -> &'static str {
    if err.is_empty() { return "ok"; }
    // a transaction-level error (rec::tx_error "txN", N = the TransactionError variant): 32 = MaxLoadedAccountsDataSizeExceeded (the
    // loaded-data limit is too small: nothing of the try ran)
    if err == "tx32" { return "loaded_data_exceeded"; }
    if err.starts_with("tx") { return "tx_other"; }
    let Some(rest) = err.strip_prefix("ix") else { return "other" };
    let n: Option<u8> = rest.split(':').next().and_then(|x| x.parse().ok());
    let code = rest.split(":custom:0x").nth(1).and_then(|h| u32::from_str_radix(h, 16).ok());
    if n.is_some() && n == r.guard {
        // the merged program shows its own opaque codes of kind wf1 (-> 1..=6); the standalone program the plain numbers
        let code = code.map(|c| snipe_guard::client::wf1_idx(c).map_or(c, |i| i as u32));
        return match code { Some(E_HOLD) => "g1_no_holder", Some(E_SLOT) => "g2_slot", Some(E_OWN) => "g3_own", Some(E_DATA) => "g4_data", Some(E_ACCOUNTS) => "g5_accounts", Some(E_FLOOR) => "g6_floor", _ => "g_other" };
    }
    if n.is_some() && n == r.ata { return "ata_exists"; }
    if n.is_some() && n == r.buy { return if code == Some(pl::ERR_SLIPPAGE) { "6042" } else { "buy_other" }; }
    "other"
}

/// PAPER (SCALE.md, all run windows r76..r101, arm A1): armed token-slots per 24 h; per size (SOL) the gross per 24 h at +15 and
/// at +30 with every in-band fill caught; the round trips' cost per 24 h at +15 / +30
pub const PAPER_ARMED_SLOTS_24H: f64 = 109_372.0;
pub const PAPER_GROSS: [(f64, f64, f64); 5] = [(0.35, 4.13, 3.00), (0.5, 5.82, 4.22), (1.0, 11.16, 8.05), (1.5, 16.03, 11.50), (3.0, 28.00, 19.75)];
pub const PAPER_TRIPS: (f64, f64) = (0.37, 0.33);
pub const PAPER_FILLS_24H: (f64, f64) = (174.0, 158.0);

/// the paper's gross per 24 h for a size (SOL), linear between the table's sizes (outside them: the nearest two, extended)
pub fn paper_gross(size_sol: f64, row30: bool) -> f64 {
    let g = |x: &(f64, f64, f64)| if row30 { x.2 } else { x.1 };
    let t = &PAPER_GROSS;
    let i = (0..t.len() - 1).find(|i| size_sol <= t[i + 1].0).unwrap_or(t.len() - 2);
    let (a, b) = (&t[i], &t[i + 1]);
    g(a) + (g(b) - g(a)) * (size_sol - a.0) / (b.0 - a.0)
}

/// THE BREAK-EVEN CATCH RATE [PAPER] (SPEC 9.7): the share of the in-band fills we must catch for net = 0 with the tries paid in
/// full: bill / (gross - round trips), bill = tries per armed slot x armed token-slots per 24 h x the failed try's fee.
/// k 3, 5,110 lamports, +30: 0.35 SOL 63%, 0.5 43%, 1.0 22%, 1.5 15%, 3.0 9% (the SPEC's table)
pub fn break_even(size_lamports: u64, k: u64, fail_fee: u64, row30: bool) -> f64 {
    let bill = k as f64 * PAPER_ARMED_SLOTS_24H * fail_fee as f64 / 1e9;
    let net = paper_gross(size_lamports as f64 / 1e9, row30) - if row30 { PAPER_TRIPS.1 } else { PAPER_TRIPS.0 };
    if net <= 0.0 { f64::INFINITY } else { bill / net }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_data_golden() {
        // the same bytes ~/sniper-wf1guard/src/tests.rs pins (`data_bytes_are_spec_9_2`)
        let g = guard_data(471_726_540, 31_415_926_535, 46_000_000_000, 40, 3);
        let hex: String = g.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "57ccf91d1c0000000007ff885007000000004cd0b50a0000002803", "program/snipe-guard src/tests.rs pins the same bytes");
        assert_eq!(g.len(), DATA_LEN);
        assert_eq!(g, snipe_guard::client::wf1_data(471_726_540, 31_415_926_535, 46_000_000_000, 40, 3));
        // the standalone program's bytes (~/sniper-wf1guard pins them): only the opcode differs
        let s = guard_data_l(Layout::Standalone, 471_726_540, 31_415_926_535, 46_000_000_000, 40, 3);
        assert_eq!((s[0], &s[1..]), (1, &g[1..]));
    }

    #[test]
    fn guard_ix_accounts_and_flags() {
        let w: Vec<Pk> = (1..=40u8).map(|i| [i; 32]).collect();
        let ix = guard_ix([9; 32], 7, 5, 6, &w, Some([0xA; 32]), Some([0xB; 32])).unwrap();
        assert_eq!(ix.accounts.len(), 42);
        assert!(ix.accounts.iter().all(|m| !m.signer && !m.writable));
        assert_eq!((ix.data[25], ix.data[26]), (40, 3));
        assert_eq!((ix.accounts[40].key, ix.accounts[41].key), ([0xA; 32], [0xB; 32]));
        assert_eq!(guard_ix([9; 32], 7, 5, 6, &w[..3], None, Some([0xB; 32])).unwrap().data[26], 2);
        assert_eq!(guard_ix([9; 32], 7, 5, 6, &w[..3], Some([0xA; 32]), None).unwrap().data[26], 1);
        // MERGED: never fewer than 21 accounts (the program serves WF1 only above its old 20): repeats of the last one
        let ix = guard_ix([9; 32], 7, 5, 6, &w[..3], Some([0xA; 32]), Some([0xB; 32])).unwrap();
        assert_eq!((ix.accounts.len(), ix.data[25], ix.data[0]), (21, 3, 0x57));
        assert!(ix.accounts[4..].iter().all(|m| m.key == [0xB; 32]) && ix.accounts[3].key == [0xA; 32]);
        assert_eq!(guard_ix([9; 32], 7, 5, 6, &w[..1], None, None).unwrap().accounts.len(), 21);
        assert_eq!(guard_ix([9; 32], 7, 5, 6, &w[..19], Some([0xA; 32]), Some([0xB; 32])).unwrap().accounts.len(), 21);
        assert_eq!(guard_ix([9; 32], 7, 5, 6, &w[..20], Some([0xA; 32]), Some([0xB; 32])).unwrap().accounts.len(), 22);
        // standalone: no padding, opcode 1
        let ix = guard_ix_l(Layout::Standalone, [9; 32], 7, 5, 6, &w[..3], Some([0xA; 32]), Some([0xB; 32])).unwrap();
        assert_eq!((ix.accounts.len(), ix.data[0]), (5, 1));
        assert!(guard_ix([9; 32], 7, 5, 6, &[], None, None).is_none());
        let w41: Vec<Pk> = (1..=41u8).map(|i| [i; 32]).collect();
        assert!(guard_ix([9; 32], 7, 5, 6, &w41, None, None).is_none());
    }

    #[test]
    fn t_b_and_the_limit() {
        // SPEC 4: B = curve + 1 SOL, T = 0.989 SOL worth at level B
        let b = b_of(45_000_000_000, 1_000_000_000);
        assert_eq!(b, 46_000_000_000);
        let t = t_of(b, 0.989e9);
        let price = (b as f64).powi(2) / K0;
        assert!((t as f64 * price - 0.989e9).abs() < price * 1.5, "{t}");
        assert_eq!(t_of(1, 0.0), 1, "never 0");
        // min out = what the size buys with the curve at B x 1.135 (on the pool's own constant)
        let (v, k) = (45_000_000_000u64, (K0 / 45e9) as u64);
        let (q, lim, vl) = min_out(v, k, b, 1.135, 1_000_000_000, 0.0125).unwrap();
        assert_eq!(vl, (46e9 * 1.135) as u64);
        let tl = v as f64 * k as f64 / vl as f64;
        let x = 1e9 / 1.0125;
        assert_eq!(q, (tl * x / (vl as f64 + x)).floor() as u64);
        assert!((lim - vl as f64 / tl).abs() / lim < 1e-9);
        // a buy at the slot-start curve gets MORE than min out; at the cap exactly min out; above the cap less (6042)
        assert!(pl::buy_out(v, k, 1_000_000_000, 0.0125) > q);
        let at = |vs: f64| pl::buy_out(vs as u64, (v as f64 * k as f64 / vs) as u64, 1_000_000_000, 0.0125);
        assert!(at(46e9 * 1.13) >= q && at(46e9 * 1.14) < q);
        assert!(min_out(0, k, b, 1.135, 1, 0.0).is_none() && min_out(v, k, b, 0.9, 1, 0.0).is_none());
    }

    fn mask(xs: &[usize]) -> Mask { let mut m = Mask::default(); for x in xs { m.set(*x); } m }

    #[test]
    fn split_rank_blocks_and_the_active_try() {
        let active: Vec<u8> = [70u8, 5, 44].into_iter().chain((0..80).filter(|i| ![70, 5, 44].contains(i))).collect();
        let none = Mask::default();
        // DEFAULT (no active try): k rank blocks; a block past the end of the list is not built
        let s = slices(80, &none, &active, 2, 40, false);
        assert_eq!(s, vec![(0..40).collect::<Vec<u8>>(), (40..80).collect::<Vec<u8>>()]);
        assert_eq!(slices(80, &none, &active, 3, 40, false), s, "80 wallets: a third block does not exist");
        assert_eq!(slices(80, &none, &active, 1, 40, false), s[..1].to_vec(), "k 1: ranks 41-80 are not carried");
        // SPEC 9.4 = 2 blocks + the active try: ranks 1-40, 41-80, the first 40 active-first; the active wallets are in two tries
        let s = slices(80, &none, &active, 2, 40, true);
        assert_eq!((s.len(), s[2].clone()), (3, active[..40].to_vec()));
        for i in 0..80u8 { assert!(s.iter().any(|x| x.contains(&i)), "rank {i}"); }
        for i in [70u8, 5, 44] { assert_eq!(s.iter().filter(|x| x.contains(&i)).count(), 2); }
        // A 240-WALLET LIST: 6 blocks carry it; 3 carry ranks 1-120 and leave 120 out
        let big: Vec<u8> = (0..240).map(|i| i as u8).collect();
        let s = slices(240, &none, &big, 6, 40, false);
        assert_eq!(s.len(), 6);
        assert_eq!((s[5][0], s[5][39]), (200, 239));
        let s = slices(240, &none, &big, 3, 40, false);
        assert_eq!((s.len(), s.concat().len(), *s.concat().last().unwrap()), (3, 120, 119));
        assert_eq!(split_of(240, 3, 40, false), (3, 120, 120));
        assert_eq!(split_of(240, 6, 40, true), (7, 240, 0));
        assert_eq!(split_of(80, 3, 40, false), (2, 80, 0));
        assert_eq!(split_of(80, 3, 40, true), (3, 80, 0));
        assert_eq!(split_of(100, 3, 40, false), (3, 100, 0));
        assert_eq!(split_of(80, 3, 9, false), (3, 27, 53));
        assert_eq!(split_of(0, 3, 40, true), (0, 0, 0));
        // a list longer than 240 is cut there; never more than 40 per try, never a wallet twice in a try
        for x in slices(300, &none, &big, 12, 64, true) { assert!(x.len() <= 40); let mut y = x.clone(); y.sort(); y.dedup(); assert_eq!(y.len(), x.len()); assert!(x.iter().all(|i| (*i as usize) < 240)); }
    }

    #[test]
    fn split_exclusions_never_carried() {
        let active: Vec<u8> = (0..80).rev().collect();
        // the creator (rank 3) and two holders (ranks 41, 80) are never in any try; the blocks do not shift
        let excl = mask(&[2, 40, 79]);
        for (k, per, a) in [(3, 40, true), (2, 40, false), (1, 40, true), (9, 9, false), (3, 9, true), (5, 12, true)] {
            let s = slices(80, &excl, &active, k, per, a);
            for x in &s { for i in [2u8, 40, 79] { assert!(!x.contains(&i), "k {k} per {per}"); } assert!(!x.is_empty() && x.len() <= per); }
        }
        let s = slices(80, &excl, &active, 2, 40, true);
        assert_eq!((s[0].len(), s[1].len(), s[2].len()), (39, 38, 40));
        assert_eq!((s[1][0], s[2][0]), (41, 78), "block 2 starts at rank 42; the most active eligible wallet first (rank 80 is excluded)");
        // everything excluded: no try
        assert!(slices(3, &mask(&[0, 1, 2]), &[0, 1, 2], 3, 40, true).is_empty());
        // an active order that misses wallets or names one twice / out of range
        assert_eq!(slices(6, &Mask::default(), &[5, 5, 200, 1], 1, 3, true), vec![vec![0, 1, 2], vec![5, 1, 0]]);
        // the mask holds 240 ranks
        let mut m = Mask::default(); m.set(239); m.set(64);
        assert!(m.has(239) && m.has(64) && !m.has(238) && m.count() == 2);
    }

    #[test]
    fn split_legacy_fallback() {
        // 9 per try: k blocks of 9 by rank; 9 blocks carry an 80-wallet list
        let active: Vec<u8> = (0..80).rev().collect();
        let none = Mask::default();
        let s = slices(80, &none, &active, 9, PER_LEGACY, false);
        assert_eq!(s.len(), 9);
        for i in 0..80u8 { assert!(s.iter().any(|x| x.contains(&i))); }
        let s = slices(80, &none, &active, 3, PER_LEGACY, false);
        assert_eq!(s.concat(), (0..27).collect::<Vec<u8>>());
        let s = slices(80, &none, &active, 3, PER_LEGACY, true);
        assert_eq!((s.len(), s[3].clone()), (4, active[..9].to_vec()));
    }

    #[test]
    fn classes() {
        let r = pl::Roles { guard: Some(0), ata: Some(1), buy: Some(3), tip: Some(4) };
        for (e, want) in [("", "ok"), ("ix0:custom:0x1", "g1_no_holder"), ("ix0:custom:0x2", "g2_slot"), ("ix0:custom:0x3", "g3_own"), ("ix0:custom:0x4", "g4_data"), ("ix0:custom:0x5", "g5_accounts"),
            ("ix0:custom:0x6", "g6_floor"), ("ix0:custom:0x7", "g_other"), ("ix0:ie9", "g_other"), ("ix1:custom:0x0", "ata_exists"), ("ix1:ie3", "ata_exists"), ("ix3:custom:0x179a", "6042"), ("ix3:custom:0x1", "buy_other"),
            ("ix2:custom:0x1", "other"), ("ix4:ie1", "other"), ("tx5", "tx_other"), ("tx32", "loaded_data_exceeded"), ("?", "other")] {
            assert_eq!(classify(e, &r), want, "{e}");
            assert!(CLASSES.contains(&classify(e, &r)));
        }
        // THE MERGED PROGRAM's codes (snipe-guard's opaque codes of kind wf1) give the same classes; an old kind's code is "g_other"
        for (i, want) in [(1u8, "g1_no_holder"), (2, "g2_slot"), (3, "g3_own"), (4, "g4_data"), (5, "g5_accounts"), (6, "g6_floor")] {
            assert_eq!(classify(&format!("ix0:custom:0x{:x}", snipe_guard::client::wf1_code(i)), &r), want);
        }
        let too_many = snipe_guard::logic::code(snipe_guard::logic::Fail::new(snipe_guard::logic::K_ACCTS, snipe_guard::logic::X_MANY));
        assert_eq!(classify(&format!("ix0:custom:0x{too_many:x}"), &r), "g_other");
        // the legacy try: the guard at index 2
        let l = pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) };
        assert_eq!(classify("ix2:custom:0x1", &l), "g1_no_holder");
        assert_eq!(classify("ix0:custom:0x1", &l), "other");
    }

    #[test]
    fn break_even_is_the_specs_table() {
        // SPEC 9.7 (3 tries and 2 tries per armed slot, 5,110 lamports): +15 and +30
        for (size, k, r15, r30) in [(0.35, 3, 45, 63), (0.5, 3, 31, 43), (1.0, 3, 16, 22), (1.5, 3, 11, 15), (3.0, 3, 6, 9), (0.35, 2, 30, 42), (0.5, 2, 20, 29), (1.0, 2, 10, 14), (1.5, 2, 7, 10), (3.0, 2, 4, 6)] {
            let l = (size * 1e9) as u64;
            assert!((break_even(l, k, 5_110, false) * 100.0 - r15 as f64).abs() <= 1.0, "{size} {k} +15: {}", break_even(l, k, 5_110, false));
            assert!((break_even(l, k, 5_110, true) * 100.0 - r30 as f64).abs() <= 1.0, "{size} {k} +30: {}", break_even(l, k, 5_110, true));
        }
        // the legacy fallback covering the list (9 tries per armed slot) at 1 SOL: far above any reachable catch rate
        assert!(break_even(1_000_000_000, 9, 5_110, true) > 0.6);
        // a dearer failed try raises it in proportion
        assert!((break_even(1_000_000_000, 3, 10_220, true) / break_even(1_000_000_000, 3, 5_110, true) - 2.0).abs() < 1e-9);
        assert!((paper_gross(0.75, true) - (4.22 + 8.05) / 2.0).abs() < 1e-9);
    }

    #[test]
    fn probe_loaded_limit_and_tx_level_classes() {
        // r109: the probe's limit was 1 MiB and every try failed MaxLoadedAccountsDataSizeExceeded (bincode TransactionError 32)
        let k = key();
        let user: Pk = k.verifying_key().to_bytes();
        for ld in [LOADED_MIN, V1_LOADED_DEFAULT, 20_000_000] {
            let raw = build::sign_v1(&probe_v1(user, [5; 32], 9, Some(([6; 32], 1_000)), [1; 32], 5_000, 5, ld).unwrap(), &k);
            assert_eq!(v1_loaded_limit(&raw), Some(ld));
            let (tx, _) = crate::tx::parse_wire(&raw).unwrap();
            assert_eq!((tx.cu_limit, tx.keys.contains(&*crate::snipe::PUMP)), (Some(5_000), true));
        }
        let r = pl::Roles { guard: Some(0), ..Default::default() };
        assert_eq!(crate::rec::tx_error(&32u32.to_le_bytes()), "tx32");
        assert_eq!(classify("tx32", &r), "loaded_data_exceeded");
        assert_eq!(classify("tx7", &r), "tx_other");
        assert!(CLASSES.contains(&"loaded_data_exceeded") && CLASSES.contains(&"tx_other"));
        // the simulated real shapes (sg_ops sim-wf1, mainnet 11-24): probe 10,512,370 B, full try 12,115,469 B: both under 13 MiB
        assert!(LOADED_MIN as u64 > 12_115_469 && (1u64 << 20) < 10_512_370);
    }

    #[test]
    fn roles_from_the_transaction_not_its_format() {
        // the r110 arrival: our v1 probe (guard at 0, tip at 1) DELIVERED WITH v1 = false, error ix0:custom:0x59c1c183
        let k = key();
        let user: Pk = k.verifying_key().to_bytes();
        let g: Pk = [5; 32];
        let raw = build::sign_v1(&probe_v1(user, g, 9, Some(([6; 32], 1_000)), [1; 32], 5_000, 5, V1_LOADED_DEFAULT).unwrap(), &k);
        let (mut tx, _) = crate::tx::parse_wire(&raw).unwrap();
        tx.v1 = false;
        let r = roles_in(&tx, g);
        assert_eq!((r.guard, r.tip, r.buy, r.ata), (Some(0), Some(1), None, None), "pump is only NAMED in a probe, never called");
        assert_eq!(classify(&format!("ix0:custom:0x{:x}", snipe_guard::client::wf1_code(1)), &r), "g1_no_holder");
        // a full v1 try: guard 0, our account 1, WSOL account 2, buy 3, tip 4; its failures by the TRANSACTION's indices
        let l = crate::snipe_build::launch_from_target([0x44; 32], [0x45; 32]);
        let gi = guard_ix(g, 10, 1, 1, &[[0x46; 32]], Some([0x47; 32]), Some(l.bonding_curve)).unwrap();
        let (ixs, built) = try_ixs_v1(user, &l, 1_000_000, 1, gi, Some(([6; 32], 1_000)));
        let raw = build::sign_v1(&build::compile_v1(user, &ixs, [1; 32], 110_000, 110, V1_LOADED_DEFAULT).unwrap(), &k);
        let (mut tx, _) = crate::tx::parse_wire(&raw).unwrap();
        tx.v1 = false;
        let r = roles_in(&tx, g);
        assert_eq!((r.guard, r.ata, r.buy, r.tip), (built.guard, built.ata, built.buy, built.tip));
        assert_eq!((r.guard, r.ata, r.buy, r.tip), (Some(0), Some(1), Some(3), Some(4)));
        assert_eq!(classify(&format!("ix0:custom:0x{:x}", snipe_guard::client::wf1_code(1)), &r), "g1_no_holder");
        assert_eq!(classify("ix3:custom:0x179a", &r), "6042");
        assert_eq!(classify("ix1:custom:0x0", &r), "ata_exists");
    }

    #[test]
    fn probe_can_never_fill() {
        let (ixs, r) = probe_ixs([1; 32], [9; 32], 7, 40, 16, Some(([3; 32], 1_000_000)));
        assert_eq!(ixs.len(), 2, "the guard and the tip: NO buy instruction");
        assert_eq!((r.guard, r.ata, r.buy, r.tip), (Some(0), None, None, Some(1)));
        let d = &ixs[0].data;
        assert_eq!((d[0], d[25], d[26]), (0x57, 40, 0));
        assert_eq!(u64::from_le_bytes(d[1..9].try_into().unwrap()), 0, "last valid slot 0");
        assert_eq!(u64::from_le_bytes(d[9..17].try_into().unwrap()), u64::MAX, "T no account can hold");
        assert_eq!(ixs[0].accounts.len(), 56);
        // another seed: other keys (two probe tries never share a signature's message)
        assert_ne!(probe_ixs([1; 32], [9; 32], 8, 40, 16, None).0[0].accounts[0].key, ixs[0].accounts[0].key);
        assert!(ixs.iter().all(|ix| ix.program != *crate::snipe::PUMP), "the pump program is never INVOKED");
        // ... but its address is among the guard's ignored extra accounts: the feeds' account filter sees the probe as it sees a try
        assert!(ixs[0].accounts[40].key == *crate::snipe::PUMP && !ixs[0].accounts[40].writable);
        assert!(probe_ixs([1; 32], [9; 32], 7, PER_LEGACY, 0, None).0[0].accounts.iter().any(|m| m.key == *crate::snipe::PUMP), "the legacy probe too");
    }

    fn launch() -> Launch {
        let mint = crate::tx::pk("7oeUduY1zhUwQ3YdSP9CGDYF8nYzfRdhgqtc6wAbpump");
        let bc = crate::pda::find_program_address(&[b"bonding-curve", &mint], &crate::snipe::PUMP).0;
        Launch { mint, bonding_curve: bc, assoc_bonding_curve: crate::pda::ata(&bc, &mint, &crate::pda::TOKEN_2022), creator: [0xC1; 32], dev_buy_lamports: 0, is_create_v2: true, is_mayhem: false, is_cashback: false,
            creator_fee_bps: 0, is_holder_reward: false, buyback_fee_recipient: [0xB7; 32] }
    }
    /// a throwaway key (tests only)
    fn key() -> ed25519_dalek::SigningKey { ed25519_dalek::SigningKey::from_bytes(&[0x42; 32]) }

    /// the try a live window signs: `n` watched accounts of wallets w(i) for the launch's mint
    fn full_try(n: usize) -> (Vec<Ix>, pl::Roles, Pk) {
        let k = key();
        let user: Pk = k.verifying_key().to_bytes();
        let l = launch();
        let watched: Vec<Pk> = (0..n).map(|i| crate::pda::ata(&[0x30 + i as u8; 32], &l.mint, &crate::pda::TOKEN_2022)).collect();
        let b = b_of(45_000_000_000, 1_000_000_000);
        let g = guard_ix([0x5A; 32], 471_726_541, t_of(b, 0.989e9), b, &watched, Some(crate::pda::ata(&user, &l.mint, &crate::pda::TOKEN_2022)), Some(l.bonding_curve)).unwrap();
        let (q, _, _) = min_out(45_000_000_000, (K0 / 45e9) as u64, b, 1.135, 1_000_000_000, 0.0125).unwrap();
        let (ixs, r) = try_ixs_v1(user, &l, 1_000_000_000, q, g, Some(([0x77; 32], 1_000_000)));
        (ixs, r, user)
    }

    /// THE V1 TRY: 40 watched wallets, 60 account keys, ~2.2 KB; our own parser reads it back; its bytes are pinned in
    /// testdata/wf1/engine_v1_try.hex, which the guard repo's SVM test decodes with the agave crates and checks the signature of
    #[test]
    fn v1_try_shape_size_and_fixture() {
        let (ixs, r, user) = full_try(40);
        assert_eq!((r.guard, r.ata, r.buy, r.tip), (Some(0), Some(1), Some(3), Some(4)));
        assert_eq!(ixs.len(), 5);
        let m = build::compile_v1(user, &ixs, [0x11; 32], 65_000, build::v1_priority_fee(65_000, 1_000), V1_LOADED_DEFAULT).unwrap();
        let raw = build::sign_v1(&m, &key());
        assert_eq!(m.static_keys, 60, "payer, guard program, 40 watched, our account, the curve, 16 more of the creation / buy / tip");
        assert!(m.static_keys <= build::V1_MAX_KEYS && raw.len() <= build::V1_MAX_BYTES);
        assert_eq!(raw.len(), 2_201, "the v1 try's size");
        assert_eq!(raw[0], 0x81);
        // our own wire parser: the same instructions, the header's CU limit and total priority fee, the signature at the end
        let (tx, used) = crate::tx::parse_wire(&raw).unwrap();
        assert_eq!(used, raw.len());
        assert!(tx.v1 && tx.keys.len() == 60 && tx.keys[0] == user && tx.ixs.len() == 5);
        assert_eq!((tx.cu_limit, tx.cu_price_micro), (Some(65_000), Some(65)), "65,000 CU x 1,000 micro = 65 lamports in the header");
        assert_eq!(tx.sig[..], raw[raw.len() - 64..]);
        assert_eq!(crate::send::first_signature(&raw), Some(bs58::encode(&tx.sig).into_string()));
        use ed25519_dalek::Verifier;
        key().verifying_key().verify(&raw[..raw.len() - 64], &ed25519_dalek::Signature::from_bytes(&tx.sig)).expect("the signature covers the whole message");
        for (i, ix) in ixs.iter().enumerate() {
            assert_eq!(tx.keys[tx.ixs[i].program as usize], ix.program);
            assert_eq!(tx.ixs[i].data, ix.data);
            assert_eq!(tx.ixs[i].accounts.iter().map(|a| tx.keys[*a as usize]).collect::<Vec<_>>(), ix.accounts.iter().map(|m| m.key).collect::<Vec<_>>());
        }
        // writable / read-only as the instructions ask: the 40 watched accounts are read-only
        for a in &ixs[0].accounts[..40] { let i = tx.keys.iter().position(|k| *k == a.key).unwrap(); assert!(!tx.is_writable(i)); }
        assert!(tx.is_writable(0));
        // a tipped lane's check reads the tip out of a v1 try
        assert_eq!(crate::send::tip_paid(&tx, &[[0x77; 32]]), 1_000_000);
        // the pinned bytes (WF1_WRITE_FIXTURE=1 rewrites them after a deliberate change)
        let hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/wf1/engine_v1_try.hex");
        if std::env::var("WF1_WRITE_FIXTURE").is_ok() { std::fs::write(p, &hex).unwrap(); }
        assert_eq!(std::fs::read_to_string(p).expect("testdata/wf1/engine_v1_try.hex").trim(), hex);
    }

    #[test]
    fn v1_limits_refused() {
        let (mut ixs, _, user) = full_try(40);
        // 5 more keys: 65 > 64
        for i in 0..5u8 { ixs[0].accounts.push(Meta { key: [0xE0 + i; 32], signer: false, writable: false }); }
        assert!(build::compile_v1(user, &ixs, [0; 32], 1, 0, 1).err().is_some_and(|e| e.contains("account keys")));
        assert_eq!(build::v1_priority_fee(65_000, 1_000), 65);
        assert_eq!(build::v1_priority_fee(65_000, 0), 0);
        assert_eq!(build::v1_priority_fee(1, 1), 1, "rounded up");
        assert_eq!(build::v1_priority_fee(120_000, 100_000), 12_000);
    }

    /// THE LEGACY FALLBACK: the engine's usual attempt (compute-budget x 2, the guard at index 2) holds 9 watched accounts in one
    /// packet; with the loaded-data limit instruction too
    #[test]
    fn legacy_try_nine_wallets_fit() {
        let size = |n: usize, ll: bool| -> usize {
            let (ixs, _, user) = full_try(n);
            let l = launch();
            let (mut v, r) = pl::attempt_ixs(user, &l, 1_000_000_000, 27_000_000_000, 65_000, 1_000, ixs[0].clone(), Some(([0x77; 32], 1_000_000)));
            assert_eq!((r.guard, r.ata, r.buy, r.tip), (Some(2), Some(3), Some(5), Some(6)));
            if ll { v.push(build::loaded_data_limit_ix(16_777_216)); }
            build::sign(&build::compile_v0(user, &v, [0x11; 32], &[], &[]).unwrap(), &key()).len()
        };
        assert!(size(PER_LEGACY, false) <= 1232 && size(PER_LEGACY, true) <= 1232, "{} / {}", size(PER_LEGACY, false), size(PER_LEGACY, true));
        assert!(size(PER_LEGACY + 1, false) > 1232, "{}", size(PER_LEGACY + 1, false));
    }

    #[test]
    fn probe_try_v1_size() {
        let user: Pk = key().verifying_key().to_bytes();
        let (ixs, _) = probe_ixs(user, [0x5A; 32], 1, 40, 16, Some(([0x77; 32], 1_000_000)));
        let m = build::compile_v1(user, &ixs, [0x11; 32], 5_000, 5, V1_LOADED_DEFAULT).unwrap();
        let raw = build::sign_v1(&m, &key());
        assert_eq!(m.static_keys, 60, "the try's key count");
        assert!((2_050..=2_250).contains(&raw.len()), "{} bytes: the size class of the real try (2,201)", raw.len());
        let (tx, _) = crate::tx::parse_wire(&raw).unwrap();
        assert_eq!(tx.ixs.len(), 2);
    }

    // ---- REAL v1 TRANSACTIONS (testdata/wf1/v1_real: getTransaction base64 from public mainnet RPC, 11-24): three of OUR lane-probe
    // tries of r108 (landed, failed with the WF1 code; the engine never saw them), one v1 buy of ApzDDest that FILLED, one that failed.
    // The base64 is the transaction's WIRE bytes: exactly what the shred / entries feeds decode (tx::scan, tx::parse_wire). The gRPC
    // feed delivers the same transaction as protobuf fields; the test rebuilds that message from the parsed wire bytes (the provider's
    // own bytes cannot be fetched from public RPC: that half is a re-encoding) and reads it with the feed's tx_from_pb; the meta parts
    // (error, fee, log messages) are the RPC's JSON of the same fields.
    fn real(name: &str) -> (serde_json::Value, Vec<u8>, [u8; 64]) {
        use base64::Engine as _;
        let p = format!("{}/testdata/wf1/v1_real/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap();
        let raw = base64::engine::general_purpose::STANDARD.decode(j["result"]["transaction"][0].as_str().unwrap()).unwrap();
        let sig: [u8; 64] = bs58::decode(j["sig"].as_str().unwrap()).into_vec().unwrap().try_into().unwrap();
        (j, raw, sig)
    }
    fn pb_of(tx: &crate::tx::Tx) -> crate::feeds::grpc::PbTransaction {
        use crate::feeds::grpc::*;
        PbTransaction { signatures: vec![tx.sig.to_vec()], message: Some(PbMessage { header: Some(PbHeader { num_required_signatures: tx.num_signers as u32, num_readonly_signed_accounts: tx.num_ro_signed as u32,
            num_readonly_unsigned_accounts: tx.num_ro_unsigned as u32 }), account_keys: tx.keys.iter().map(|k| k.to_vec()).collect(), recent_blockhash: vec![0; 32],
            instructions: tx.ixs.iter().map(|i| PbIx { program_id_index: i.program as u32, accounts: i.accounts.clone(), data: i.data.clone() }).collect(), versioned: true, address_table_lookups: vec![],
            config: Some(PbTxConfig { priority_fee: tx.cu_price_micro, compute_unit_limit: tx.cu_limit, ..Default::default() }) }) }
    }

    #[test]
    fn real_v1_probe_txs_decode_and_show_why_the_engine_was_blind() {
        let prog = crate::tx::pk("CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ");
        let pump = *crate::snipe::PUMP;
        for name in ["probe_astralane", "probe_speedlanding", "probe_bolt"] {
            let (j, raw, sig) = real(name);
            assert_eq!(j["result"]["version"], 1);
            // THE WIRE DECODER (shred / entries feeds): the whole transaction, OUR signature (v1 keeps it at the end), our wallet pays
            let (tx, used) = crate::tx::parse_wire(&raw).expect("parse_wire reads a real v1 transaction");
            assert_eq!(used, raw.len());
            assert!(tx.v1 && tx.sig == sig && tx.num_signers == 1, "{name}");
            let payer = tx.keys[0];
            assert_eq!(crate::send::first_signature(&raw), j["sig"].as_str().map(String::from));
            assert_eq!((tx.keys.len(), tx.ixs.len(), tx.cu_limit), (60, 2, Some(5_000)));
            let g = &tx.ixs[0];
            assert_eq!((tx.keys[g.program as usize], g.data[0], g.data[25], g.accounts.len()), (prog, OP, 40, 56), "the merged program's WF1 instruction");
            // ROOT CAUSE: the first probe named NO account the feeds subscribe to. The feeds' own pre-filter (tx::scan with "is this the
            // pump program?") says: not interesting -> never decoded, never delivered: the engine could not see it land
            assert!(!tx.keys.contains(&pump), "{name}: no pump account in the first probe");
            let sc = crate::tx::scan(&raw, &|k| *k == pump, &|_| false).expect("scan walks a real v1 transaction");
            assert_eq!((sc.len, sc.hit, sc.is_vote), (raw.len(), false, false));
            // ... while "is it our wallet's?" hits: the decoder itself is fine with v1
            assert!(crate::tx::scan(&raw, &|k| *k == payer, &|_| false).unwrap().hit);
            // THE gRPC DECODER on the same transaction: the same signature, payer, instructions
            let t2 = crate::feeds::grpc::tx_from_pb(&sig, false, &pb_of(&tx), &[], &[]).expect("tx_from_pb");
            assert!(t2.sig == sig && t2.keys == tx.keys && t2.ixs.len() == 2 && t2.ixs[0].data == g.data);
            // with the v1 config (field 7) present the gRPC path marks it v1, with the header's CU limit; without it (a provider that drops
            // field 7) it is v1 = false and the roles still come out right from the instructions
            assert!(t2.v1 && t2.cu_limit == tx.cu_limit);
            let mut pb = pb_of(&tx); pb.message.as_mut().unwrap().config = None;
            let t3 = crate::feeds::grpc::tx_from_pb(&sig, false, &pb, &[], &[]).unwrap();
            assert!(!t3.v1);
            assert_eq!(roles_in(&t3, tx.keys[tx.ixs[0].program as usize]).guard, Some(0));
            // THE FAILED-TRY SIDE CHANNEL and the result class, from the chain's own error and fee
            let code = j["result"]["meta"]["err"]["InstructionError"][1]["Custom"].as_u64().unwrap() as u32;
            assert_eq!((code, j["result"]["meta"]["err"]["InstructionError"][0].as_u64(), j["result"]["meta"]["fee"].as_u64()), (snipe_guard::client::wf1_code(1), Some(0), Some(5_005)));
            let c = code.to_le_bytes();
            let err = crate::rec::tx_error(&[8, 0, 0, 0, 0, 25, 0, 0, 0, c[0], c[1], c[2], c[3]]);
            assert_eq!(classify(&err, &pl::Roles { guard: Some(0), ..Default::default() }), "g1_no_holder");
        }
        // THE FIXED PROBE names the pump program (as every real try does): the same pre-filter now says "interesting"
        let k = key();
        let user: Pk = k.verifying_key().to_bytes();
        let (ixs, _) = probe_ixs(user, prog, 1, PER_V1, 16, Some(([0x77; 32], 1_000_000)));
        let raw = build::sign_v1(&build::compile_v1(user, &ixs, [0x11; 32], 5_000, 5, 1_048_576).unwrap(), &k);
        assert!(crate::tx::scan(&raw, &|x| *x == pump, &|_| false).unwrap().hit);
        // ... and so does a real WF1 try
        let (ixs, _, user) = full_try(40);
        let raw = build::sign_v1(&build::compile_v1(user, &ixs, [0x11; 32], 65_000, 65, V1_LOADED_DEFAULT).unwrap(), &key());
        assert!(crate::tx::scan(&raw, &|x| *x == pump, &|_| false).unwrap().hit);
    }

    /// A REAL v1 BUY THAT FILLED (ApzDDest, slot 473244672) and one that failed, through every decoder the engine's own fill uses
    #[test]
    fn real_v1_fill_is_seen_as_a_trade() {
        let pump = *crate::snipe::PUMP;
        let (j, raw, sig) = real("apz_fill_0");
        assert_eq!((j["result"]["version"].as_u64(), j["result"]["meta"]["err"].is_null()), (Some(1), true));
        let (tx, used) = crate::tx::parse_wire(&raw).unwrap();
        assert!(used == raw.len() && tx.v1 && tx.sig == sig);
        assert!(crate::tx::scan(&raw, &|k| *k == pump, &|_| false).unwrap().hit, "a v1 buy names the pump program: the feeds deliver it");
        let t2 = crate::feeds::grpc::tx_from_pb(&sig, false, &pb_of(&tx), &[], &[]).unwrap();
        assert!(t2.sig == sig && t2.keys == tx.keys && t2.keys[0] == tx.keys[0]);
        // the engine's fill detection = the pump trade event in the log messages (dip::trade_events, the executed feed's own call):
        // one BUY whose `user` is the transaction's fee payer; that is how our own fill is recognised (signature + user)
        let logs: Vec<String> = j["result"]["meta"]["logMessages"].as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        let tr = crate::dip::trade_events(&logs);
        assert_eq!(tr.len(), 1, "{tr:?}");
        assert!(tr[0].buy && tr[0].user == tx.keys[0] && tr[0].tok > 0 && tr[0].sol > 0 && tr[0].vsol > 30_000_000_000);
        assert!(tx.keys.contains(&tr[0].mint));
        // its guard instruction is Apz's own program with our layout's fields (the layout the standalone decode was made from)
        assert_eq!((tx.ixs[0].data[0], tx.ixs[0].data.len()), (1, 27));
        // the failed one: v1, error 1 at instruction 0, no trade event
        let (j, raw, sig) = real("apz_fail");
        let (tx, _) = crate::tx::parse_wire(&raw).unwrap();
        assert!(tx.v1 && tx.sig == sig);
        assert_eq!(j["result"]["meta"]["err"]["InstructionError"][1]["Custom"], 1);
        let logs: Vec<String> = j["result"]["meta"]["logMessages"].as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        assert!(crate::dip::trade_events(&logs).is_empty());
    }
}
