//! snipe-guard v0.6 (dip43 Builder C: v0.2; dip62: + the WF1 instruction = v0.3; dip68: + a 4th compiled wallet = v0.4; dip79: 16 floors
//! + a second threshold over the first floors = v0.5; dip104: + the SIZE instruction = v0.6). PRIVATE: nothing in this comment, the names below or `README.md` reaches the chain; the
//! built ELF carries no text (checked by `program/snipe-guard-svm`: strings scan, syscall audit).
//!
//! ONE assert-only instruction the engine places in a pre-sent pump.fun buy BEFORE the pump instruction of the same transaction
//! (index 2, where the Lighthouse slot deadline sits today). It reads the state the transaction really executes on and fails the
//! whole transaction (pump never runs, the tip transfer reverts; only base + priority fee is paid) unless every requested check
//! passes:
//!
//!   DEADLINE  Clock.slot <= deadline                              (= today's Lighthouse AssertSysvarClock)
//!   CURVE     lo <= curve token balance <= hi                     (price band; optional)
//!   FLOORS    at most `max_viol` of n listed token accounts below their floor (onchain G-A: holders leaving = abort)
//!             v0.5, optional: AND at most `max_viol_a` of the FIRST n_a of them (group A) below their floor
//!
//! and, BEFORE any of those, AUTH: account 0 must be a SIGNER whose key is one of our wallets: compiled in (`logic::COMPILED`,
//! zero extra bytes) or listed in the allowlist account (a PDA of this program, passed LAST, read only when the signer is not
//! compiled in). A closed / never-created token account counts as balance 0.
//!
//! Admin ops (allowlist): INIT (the program's upgrade authority signs; creates the PDA by a system-program CPI: the ONLY CPI in
//! the program, never on the assert path), ADD / REMOVE a wallet and ROTATE the admin (the stored admin signs).
//!
//! Errors: ProgramError::Custom(code) where `code = logic::code(Fail { kind, idx, cnt, gap })` is an opaque, invertible 32-bit
//! scramble of a 16-bit packed reason. The table is in `~/sniper/ops/guard/codes.md`; `client::decode` inverts it (host only).
//!
//! Design rules: no allocation, no logging, no panics (every index is checked; the panic handler aborts without a message),
//! no CPI on the assert path, holds no funds (the allowlist PDA holds only its own rent), bounded loops (<= 20 accounts,
//! <= 16 floors, <= 16 listed wallets). Syscalls: sol_get_clock_sysvar, sol_set_return_data (echo only),
//! sol_create_program_address (allowlist only), sol_try_find_program_address + sol_invoke_signed_c (INIT only), abort.
//!
//! Instruction data, little-endian, byte 0 = op:
//!   ASSERT  [OP_ASSERT, flags, (deadline u64)?, (lo u64, hi u64)?, (n u8, max_viol u8, (ga u8)?, n x floor u32 WHOLE tokens)?]
//!           flags: 0x01 deadline, 0x02 curve, 0x04 floors, 0x08 group A (v0.5; only with 0x04), 0x80 echo (return data on success);
//!           any other bit = refused.
//!           accounts: [wallet (signer)] [curve token account]? [n floor token accounts]? [allowlist PDA]? (the last only when the
//!           wallet is not compiled in)
//!   INIT    [OP_AL_INIT, bump, admin 32, lamports u64]   accounts: payer (s,w), list (w), upgrade authority (s), programdata, system
//!   ADD / REMOVE / ADMIN  [op, key 32]                   accounts: admin (s), list (w)
//!
//! v0.3 (dip62): ONE MORE instruction, WF1 (the wallet-follow guard; SPEC 9.2 of the WF1 study, the tested logic of the standalone
//! wf1-guard). It has NO AUTH (no signer, no compiled wallet, no allowlist), no state, no CPI: it reads accounts and the clock.
//!   WF1     [OP_WF1 0x57, last valid slot u64, T u64, B u64, n u8 (1..=40), flags u8 (0..=3)]   (27 bytes or more)
//!           accounts (all read-only): n watched token accounts, [our own token account] (flags bit 0), [the bonding curve] (bit 1)
//!           checks in order -> Fail { kind: K_WF1, idx }: W_DATA (short data, n, flags), W_ACCOUNTS (fewer than n + extras),
//!           W_HOLD (none of the first n is a Token / Token-2022 account of >= 72 bytes holding >= T; T 0 is read as 1; a missing
//!           account is skipped), W_SLOT (Clock.slot > last valid slot), W_OWN (our own account holds anything), W_FLOOR (the
//!           curve's virtual SOL, u64 at data offset 16, < B)
//!   THE INSTRUCTION IS SERVED ONLY WITH MORE THAN MAX_ACCOUNTS (20) ACCOUNTS: there the old code answered ACCTS / too_many for
//!   everything; now a separate walk (`wf1_big`: one pass, no account table) runs, which serves this op and gives every other op
//!   the old answer. With 20 or fewer accounts op 0x57 is an unknown op (DATA / op) as before: the old instructions' path is the
//!   old code, instruction for instruction (their compute units did not change). A WF1 caller with fewer than 21 accounts (the
//!   legacy try: 9 watched + 2) appends repeats of one of its accounts up to 21: accounts past the ones read are ignored.
//!
//! v0.4 (dip68): ONE data change, no logic change: `logic::COMPILED` gets a 4th wallet (the AMS trading wallet of Dec 2026,
//! EPykqBmD…), so its ASSERT (deadline + k-of-n floors in the pre-sent buy) passes AUTH without the allowlist PDA. In the ELF the
//! unrolled key compare grows by one key (8 instructions). The other three entries, every op, check, code and the WF1 path are
//! unchanged (ops/guard/UPGRADE_V04.md).
//!
//! v0.5 (dip79; ops/guard/UPGRADE_V05.md): TWO changes to ASSERT's FLOORS check, nothing else.
//!   (1) MAX_FLOORS 12 -> 16 (wallet + curve + 16 floors + allowlist = 19 accounts: still <= MAX_ACCOUNTS 20, the old path).
//!   (2) A SECOND THRESHOLD in the same instruction, behind a NEW flag bit 0x08 (F_GROUP_A; v0.4 refuses the bit: "data / flags").
//!       With it ONE byte `ga` follows `max_viol`: low nibble n_a (1..=15, n_a <= n: the FIRST n_a floors are group A; 0 = no
//!       group A, then the high nibble must be 0 too), high nibble max_viol_a (< n_a). The instruction aborts when MORE THAN
//!       max_viol_a of group A are below their floor -> Fail { kind: K_FLOORS_A 10, idx: the worst of group A, cnt, gap }, else when
//!       MORE THAN max_viol of ALL n are below -> K_FLOORS as before. "3 of today's 8 OR 4 of all 16" = n 16, max_viol 3, ga 0x28.
//!   AN INSTRUCTION WITHOUT THE BIT IS PARSED AND CHECKED EXACTLY AS v0.4 DID (the same bytes, the same answers, the same codes); the
//!   only difference a v0.4-format instruction can see is that 13..=16 floors are now accepted instead of "data / n".
//!   The echo's n nibble is n & 15: 16 floors echo 0 (n = 0 is refused, so 0 can only mean 16).
//!
//! v0.6 (dip104; sniper-handoff/dip104/DESIGN.md): ONE MORE instruction, SIZE. It stands where pump's own buy stands in a try (behind our ASSERT and the
//! creation of our token account) and is the only instruction of this program that moves money: it reads the curve and ONE named token account, picks
//! one of three (spend, min out) pairs that are written in its data, and calls pump's buy with that pair. Nothing but that call can come of it:
//!   SIZE    [OP_SIZE 0x5b, ceil u32, v1 u24, dv u16, map u16, 3 x spend u16, 3 x min_out u32]   (exactly 30 bytes, little-endian)
//!           accounts: pump's buy's 17 in pump's own order and with pump's own flags ([1] the mint, [5] the bonding curve, [8] the buyer = signer,
//!           [16] the pump program), then [17] the named holder's token account (read-only). Exactly 18
//!           sold   = the holder's account holds at most ceil WHOLE tokens (a Token / Token-2022 account of this mint: its amount; no account at all
//!                    = 0; anything else = refused)
//!           depth  = the curve's virtual SOL (u64 at data offset 16) in units of 65,536 lamports against v1: above v1 = class 0, at most v1 = class 1,
//!                    at most v1 - dv = class 2
//!           cell   = 3 x sold + class (0..=5); the pair = (map >> 2 x cell) & 3: 0, 1, 2 = that pair, 3 = no buy. A spend of 0 = no buy
//!           spend in units of 100,000 lamports, min out in whole tokens. The call: pump's buy discriminator, spend, min out, one 0 byte: 25 bytes,
//!           the 17 accounts as they came
//!           checks in order -> Fail { kind: K_SIZE, idx }: Z_DATA (length, the map's high bits), Z_ACCOUNTS (not 18), Z_PUMP ([16] is not pump),
//!           Z_HOLDER (not his token account of this mint), Z_CURVE (the curve's data is too short), Z_NOBUY (cnt = the cell). A failure of pump's buy
//!           is pump's own error, unchanged
//!   NO AUTH (as WF1): it can only spend the signer's own money on the buy the signer wrote. It holds nothing, signs nothing (no seeds), keeps no state.
//!   THE OLD INSTRUCTIONS: `v02_entry`, `run` and everything under them are v0.5's text. The entrypoint looks at their answer once more: only "unknown
//!   op" (DATA / op) goes on to SIZE's own walk. An old instruction so runs v0.5's code and ONE COMPARE behind it (measured: +2 compute units, the
//!   same result, error code and return data). With more than 20 accounts nothing changes at all. A v0.5 program answers SIZE "unknown op".
#![cfg_attr(target_os = "solana", no_std)]

pub mod logic {
    //! Pure checks: no Solana runtime; unit-tested on the host (src/tests.rs). The entrypoint is a thin shell over these.

    pub const OP_ASSERT: u8 = 0x54;
    pub const OP_AL_INIT: u8 = 0x6a;
    pub const OP_AL_ADD: u8 = 0x37;
    pub const OP_AL_REMOVE: u8 = 0x60;
    pub const OP_AL_ADMIN: u8 = 0x3a;
    /// v0.3: the WF1 guard (no AUTH)
    pub const OP_WF1: u8 = 0x57;
    pub const WF1_DATA_LEN: usize = 27;
    pub const WF1_MAX_N: usize = 40;
    /// the most accounts the WF1 instruction looks at (40 watched + our own account + the curve); more may be passed and are ignored
    pub const WF1_MAX_ACCOUNTS: usize = WF1_MAX_N + 2;
    pub const WF1_F_OWN: u8 = 1;
    pub const WF1_F_CURVE: u8 = 2;

    /// v0.6: SIZE (no AUTH): the buy's size picked at the landing, then pump's buy
    pub const OP_SIZE: u8 = 0x5b;
    pub const SIZE_DATA_LEN: usize = 30;
    /// pump's 17, then the named holder's token account
    pub const SIZE_ACCOUNTS: usize = 18;
    pub const SZ_MINT: usize = 1;
    pub const SZ_CURVE: usize = 5;
    pub const SZ_USER: usize = 8;
    pub const SZ_PUMP: usize = 16;
    pub const SZ_HOLDER: usize = 17;
    /// a spend's unit (0.0001 SOL), a depth's unit (65,536 lamports: the curve's virtual SOL >> 16)
    pub const SZ_SPEND_UNIT: u64 = 100_000;
    pub const SZ_V_SHIFT: u32 = 16;
    /// 6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P
    pub const PUMP: [u8; 32] = [0x01, 0x56, 0xe0, 0xf6, 0x93, 0x66, 0x5a, 0xcf, 0x44, 0xdb, 0x15, 0x68, 0xbf, 0x17, 0x5b, 0xaa, 0x51, 0x89, 0xcb, 0x97, 0xf5, 0xd2, 0xff, 0x3b, 0x65, 0x5d, 0x2b, 0xb6, 0xfd, 0x6d, 0x18, 0xb0];
    /// pump's buy (buy_exact_quote_in_v3): its 8 bytes, then spend u64, min out u64, one 0 byte
    pub const PUMP_BUY: [u8; 8] = [0xe1, 0xf7, 0x50, 0x1e, 0xd5, 0xb3, 0x84, 0x88];
    pub const PUMP_BUY_LEN: usize = 25;

    pub const F_DEADLINE: u8 = 0x01;
    pub const F_CURVE: u8 = 0x02;
    pub const F_FLOORS: u8 = 0x04;
    /// v0.5: one more byte after max_viol: the group-A threshold over the first floors (only with F_FLOORS)
    pub const F_GROUP_A: u8 = 0x08;
    pub const F_ECHO: u8 = 0x80;
    pub const F_ALL: u8 = F_DEADLINE | F_CURVE | F_FLOORS | F_GROUP_A | F_ECHO;
    /// the flags of the one-threshold form (v0.4's F_ALL)
    pub const F_ONE: u8 = F_DEADLINE | F_CURVE | F_FLOORS | F_ECHO;

    /// the most floor accounts one instruction may list (v0.5: 16, was 12; a 1,232-byte try fits 8 next to the buy, 14-15 with the
    /// buy's lookup table)
    pub const MAX_FLOORS: usize = 16;
    /// the most accounts the program parses (wallet + curve + 16 floors + allowlist = 19)
    pub const MAX_ACCOUNTS: usize = 20;
    /// floors are in whole tokens (pump tokens have 6 decimals)
    pub const UNIT: u64 = 1_000_000;

    /// our wallets, raw keys (AMS EgxfYgEb…, FRA 2g7rYv7y…, FRZ FRZh63L6…, v0.4: AMS2 EPykqBmD…; pinned by the host test
    /// `compiled_allowlist_is_ours`). AUTH compares in this order: a later entry costs a few CU more (the SVM CU table)
    pub const COMPILED: [[u8; 32]; 4] = [
        [0xcb, 0x64, 0x85, 0x91, 0x40, 0xb2, 0x4d, 0x3e, 0x1f, 0xfa, 0xca, 0x5d, 0x10, 0xd4, 0x6f, 0x30, 0x77, 0x13, 0x42, 0x19, 0x8b, 0x25, 0x39, 0x49, 0x53, 0x04, 0x48, 0x7c, 0xb1, 0x3b, 0xf5, 0x4e],
        [0x18, 0xe1, 0x16, 0xb3, 0xab, 0x2d, 0xe3, 0x75, 0x41, 0x7e, 0xb5, 0xf6, 0x60, 0x35, 0xfa, 0xd6, 0xa9, 0xcd, 0x6f, 0x26, 0x35, 0x00, 0xef, 0x8f, 0x12, 0x64, 0xdd, 0xe3, 0x94, 0xfd, 0xe7, 0xdb],
        [0xd6, 0x4e, 0x85, 0x38, 0x65, 0x15, 0xb3, 0xe5, 0xfe, 0x13, 0x5c, 0x0c, 0xdc, 0xbb, 0x39, 0x05, 0xf4, 0x10, 0x64, 0x57, 0x82, 0xd5, 0xd6, 0xc2, 0xa9, 0x36, 0x97, 0x33, 0xbb, 0x79, 0x7e, 0x13],
        [0xc7, 0x0a, 0xe1, 0xb8, 0x6e, 0x0f, 0xff, 0x73, 0x52, 0x89, 0xbc, 0xa4, 0x5d, 0xbb, 0x38, 0x8d, 0x47, 0xa1, 0xa6, 0x0e, 0xdd, 0x1a, 0x47, 0x20, 0x2a, 0x66, 0x98, 0xf7, 0x13, 0xf5, 0xac, 0xd5],
    ];
    /// the allowlist PDA's seed (raw bytes, no text): address = create_program_address([AL_SEED, [bump]], program id)
    pub const AL_SEED: [u8; 8] = [0xce, 0xb5, 0xc3, 0xbb, 0x6e, 0x5a, 0x49, 0x90];
    /// the allowlist holds at most this many extra wallets
    pub const AL_MAX: usize = 16;
    /// allowlist account data: admin (32) | bump (1) | n (1) | AL_MAX x key (32)
    pub const AL_LEN: usize = 34 + 32 * AL_MAX;

    /// BPFLoaderUpgradeab1e11111111111111111111111
    pub const LOADER_V3: [u8; 32] = [0x02, 0xa8, 0xf6, 0x91, 0x4e, 0x88, 0xa1, 0xb0, 0xe2, 0x10, 0x15, 0x3e, 0xf7, 0x63, 0xae, 0x2b, 0x00, 0xc2, 0xb9, 0x3d, 0x16, 0xc1, 0x24, 0xd2, 0xc0, 0x53, 0x7a, 0x10, 0x04, 0x80, 0x00, 0x00];
    /// TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA
    pub const TOKEN: [u8; 32] = [0x06, 0xdd, 0xf6, 0xe1, 0xd7, 0x65, 0xa1, 0x93, 0xd9, 0xcb, 0xe1, 0x46, 0xce, 0xeb, 0x79, 0xac, 0x1c, 0xb4, 0x85, 0xed, 0x5f, 0x5b, 0x37, 0x91, 0x3a, 0x8c, 0xf5, 0x85, 0x7e, 0xff, 0x00, 0xa9];
    /// TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb
    pub const TOKEN_2022: [u8; 32] = [0x06, 0xdd, 0xf6, 0xe1, 0xee, 0x75, 0x8f, 0xde, 0x18, 0x42, 0x5d, 0xbc, 0xe4, 0x6c, 0xcd, 0xda, 0xb6, 0x1a, 0xfc, 0x4d, 0x83, 0xb9, 0x0d, 0x27, 0xfe, 0xbd, 0xf9, 0x28, 0xd8, 0xa1, 0x8b, 0xfc];
    /// 11111111111111111111111111111111
    pub const SYSTEM: [u8; 32] = [0u8; 32];

    // ---- failure kinds (the private table: ops/guard/codes.md) ----
    pub const K_AUTH: u8 = 1;
    pub const K_DATA: u8 = 2;
    pub const K_ACCTS: u8 = 3;
    pub const K_DEADLINE: u8 = 4;
    pub const K_CURVE_HIGH: u8 = 5;
    pub const K_CURVE_DEEP: u8 = 6;
    pub const K_FLOORS: u8 = 7;
    pub const K_ADMIN: u8 = 8;
    /// v0.3: the WF1 instruction's failures; idx = SPEC 9.2's error number
    pub const K_WF1: u8 = 9;
    /// v0.5: more than max_viol_a of group A (the first n_a floors) below their floor; idx = the worst of group A, cnt = how many of it
    pub const K_FLOORS_A: u8 = 10;
    /// v0.6: the SIZE instruction's own failures; idx = Z_*; Z_NOBUY carries the cell in cnt
    pub const K_SIZE: u8 = 11;
    pub const Z_DATA: u8 = 1;
    pub const Z_ACCOUNTS: u8 = 2;
    pub const Z_PUMP: u8 = 3;
    pub const Z_HOLDER: u8 = 4;
    pub const Z_CURVE: u8 = 5;
    pub const Z_NOBUY: u8 = 6;
    pub const W_HOLD: u8 = 1;
    pub const W_SLOT: u8 = 2;
    pub const W_OWN: u8 = 3;
    pub const W_DATA: u8 = 4;
    pub const W_ACCOUNTS: u8 = 5;
    pub const W_FLOOR: u8 = 6;
    // AUTH sub-reasons (idx)
    pub const A_NO_ACCOUNTS: u8 = 1;
    pub const A_NOT_SIGNER: u8 = 2;
    pub const A_NO_LIST: u8 = 3;
    pub const A_LIST_OWNER: u8 = 4;
    pub const A_LIST_LEN: u8 = 5;
    pub const A_LIST_ADDR: u8 = 6;
    pub const A_NOT_LISTED: u8 = 7;
    // DATA sub-reasons
    pub const D_OP: u8 = 1;
    pub const D_FLAGS: u8 = 2;
    pub const D_SHORT: u8 = 3;
    pub const D_N: u8 = 4;
    pub const D_BAND: u8 = 5;
    pub const D_TRAILING: u8 = 6;
    pub const D_VIOL: u8 = 7;
    /// v0.5: the group-A byte: n_a > n, max_viol_a >= n_a, n_a 0 with a threshold, or the flag without F_FLOORS
    pub const D_GROUP: u8 = 8;
    // ACCTS sub-reasons
    pub const X_COUNT: u8 = 1;
    pub const X_MANY: u8 = 2;
    pub const X_CLOCK: u8 = 3;
    pub const X_DUP: u8 = 4;
    // ADMIN sub-reasons
    pub const M_COUNT: u8 = 1;
    pub const M_SIGNER: u8 = 2;
    pub const M_PROGDATA: u8 = 3;
    pub const M_NOT_AUTHORITY: u8 = 4;
    pub const M_LIST_ADDR: u8 = 5;
    pub const M_LIST_STATE: u8 = 6;
    pub const M_NOT_ADMIN: u8 = 7;
    pub const M_FULL: u8 = 8;
    pub const M_PRESENT: u8 = 9;
    pub const M_ABSENT: u8 = 10;
    pub const M_ZERO: u8 = 11;
    pub const M_CPI: u8 = 12;
    pub const M_DATA: u8 = 13;
    pub const M_SYSTEM: u8 = 14;

    /// why an instruction failed: kind (1..=10), idx (sub-reason, or the failing holder's index), cnt (holders below their floor),
    /// gap (a coarse bucket of how far: slots late, % beyond the band, % of the floor still held)
    #[derive(Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(not(target_os = "solana"), derive(Debug))]
    pub struct Fail { pub kind: u8, pub idx: u8, pub cnt: u8, pub gap: u8 }
    impl Fail {
        #[inline(always)]
        pub const fn new(kind: u8, idx: u8) -> Fail { Fail { kind, idx, cnt: 0, gap: 0 } }
        /// the 16-bit packed reason
        #[inline(always)]
        pub const fn raw(self) -> u32 {
            (self.kind as u32 & 15) | (self.idx as u32 & 15) << 4 | (self.cnt as u32 & 15) << 8 | (self.gap as u32 & 15) << 12
        }
    }
    // the scramble (private): code = ((raw ^ K1) * M + K2) mod 2^32, M odd => invertible
    pub(crate) const K1: u32 = 0x1a42_8a30;
    pub(crate) const M: u32 = 0x6bf2_1113;
    pub(crate) const K2: u32 = 0x3de2_c778;
    /// the custom error code of a failure (never 0: host test `codes_roundtrip`)
    #[inline(always)]
    pub const fn code(f: Fail) -> u32 { (f.raw() ^ K1).wrapping_mul(M).wrapping_add(K2) }

    /// slots late -> bucket 1..=7 (1, 2, 3-4, 5-8, 9-16, 17-64, >64)
    pub fn late_bucket(late: u64) -> u8 {
        match late { 0 => 0, 1 => 1, 2 => 2, 3..=4 => 3, 5..=8 => 4, 9..=16 => 5, 17..=64 => 6, _ => 7 }
    }
    /// how far beyond a band edge, |diff| / base in basis points -> 1..=7 (<0.5%, <1%, <2%, <5%, <10%, <20%, >=20%)
    pub fn bps_bucket(diff: u64, base: u64) -> u8 {
        let b = if base == 0 { u64::MAX } else { diff.saturating_mul(10_000) / base };
        match b { 0..=49 => 1, 50..=99 => 2, 100..=199 => 3, 200..=499 => 4, 500..=999 => 5, 1000..=1999 => 6, _ => 7 }
    }
    /// percent of its floor a holder BELOW it still holds (pct < 100) -> 0 (nothing: sold out / closed), 1 (<25%), 2 (<50%),
    /// 3 (<75%), 4 (<90%), 5 (90..100%)
    pub fn short_bucket(pct: u64) -> u8 {
        match pct { 0 => 0, 1..=24 => 1, 25..=49 => 2, 50..=74 => 3, 75..=89 => 4, _ => 5 }
    }
    /// the tightest margin of the holders AT or above their floor (pct >= 100) -> 1 (<110%), 2 (<125%), 3 (<150%), 4 (<200%), 5
    pub fn margin_bucket(pct: u64) -> u8 {
        match pct { 0..=109 => 1, 110..=124 => 2, 125..=149 => 3, 150..=199 => 4, _ => 5 }
    }

    #[inline(always)]
    pub fn u64_at(d: &[u8], o: usize) -> Option<u64> { Some(u64::from_le_bytes(d.get(o..o.checked_add(8)?)?.try_into().ok()?)) }
    #[inline(always)]
    pub fn u32_at(d: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(d.get(o..o.checked_add(4)?)?.try_into().ok()?)) }
    #[inline(always)]
    pub fn key_at(d: &[u8], o: usize) -> Option<[u8; 32]> { d.get(o..o.checked_add(32)?)?.try_into().ok() }

    /// An SPL Token / Token-2022 account's amount: u64 at offset 64. `is_token` = owned by one of the two token programs. Anything
    /// else (closed: system-owned, no data; never created; too short; uninitialized state byte 108) is 0.
    #[inline(always)]
    pub fn token_amount(is_token: bool, data: &[u8]) -> u64 {
        if !is_token || data.get(108).copied().unwrap_or(0) == 0 { return 0; }
        u64_at(data, 64).unwrap_or(0)
    }

    #[inline(always)]
    pub fn is_compiled(key: &[u8; 32]) -> bool { COMPILED.iter().any(|k| k == key) }

    /// the allowlist's wallets (n clamped to AL_MAX) contain `key`
    pub fn al_contains(data: &[u8], key: &[u8; 32]) -> bool {
        let n = (data.get(33).copied().unwrap_or(0) as usize).min(AL_MAX);
        (0..n).any(|i| key_at(data, 34 + 32 * i).is_some_and(|k| &k == key))
    }

    /// AUTH, the first check of ASSERT: account 0 signs and is ours. `list` (called only when the signer is not compiled in) reads
    /// the LAST account as the allowlist: Ok(contains) or Err(sub-reason). -> the number of balance accounts (between the wallet
    /// and the allowlist)
    pub fn auth(n_accounts: usize, signer0: bool, key0: &[u8; 32], list: impl FnOnce() -> Result<bool, u8>) -> Result<usize, Fail> {
        if n_accounts == 0 { return Err(Fail::new(K_AUTH, A_NO_ACCOUNTS)); }
        if !signer0 { return Err(Fail::new(K_AUTH, A_NOT_SIGNER)); }
        if is_compiled(key0) { return Ok(n_accounts - 1); }
        if n_accounts < 2 { return Err(Fail::new(K_AUTH, A_NO_LIST)); }
        match list() { Ok(true) => Ok(n_accounts - 2), Ok(false) => Err(Fail::new(K_AUTH, A_NOT_LISTED)), Err(s) => Err(Fail::new(K_AUTH, s)) }
    }

    /// the allowlist account as AUTH reads it: owned by the program, the right size, at the PDA of its stored bump (`addr_ok`)
    pub fn list_check(owner_ok: bool, data: &[u8], addr_ok: impl FnOnce(u8) -> bool, key0: &[u8; 32]) -> Result<bool, u8> {
        if !owner_ok { return Err(A_LIST_OWNER); }
        if data.len() != AL_LEN { return Err(A_LIST_LEN); }
        if !addr_ok(data.get(32).copied().unwrap_or(0)) { return Err(A_LIST_ADDR); }
        Ok(al_contains(data, key0))
    }

    /// The ASSERT checks after AUTH. `data` = the whole instruction data, `slot` = Clock.slot (read only with DEADLINE),
    /// `amount(i)` = the token amount of balance account i (None past the last), `n_bal` = how many balance accounts the
    /// instruction carries. Checks run in flag order and stop at the first failure. -> the echo bytes (return data with F_ECHO):
    /// [flags, n_floors | violators << 4, tightest margin bucket of the holders at or above their floor (0: none)]
    /// v0.5: an ASSERT whose flags carry the group bit is checked by `assert_checks_ga`; every other instruction by
    /// `assert_checks_one` = v0.4's checks, line for line (MAX_FLOORS apart)
    #[inline(always)]
    pub fn assert_checks(data: &[u8], slot: impl FnOnce() -> Option<u64>, amount: impl Fn(usize) -> Option<u64>, n_bal: usize) -> Result<[u8; 3], Fail> {
        if data.first() == Some(&OP_ASSERT) && data.get(1).is_some_and(|f| *f & F_GROUP_A != 0) { return assert_checks_ga(data, slot, amount, n_bal); }
        assert_checks_one(data, slot, amount, n_bal)
    }

    /// ONE THRESHOLD (every instruction without the group bit): v0.4's `assert_checks`, unchanged but for MAX_FLOORS
    #[inline(always)]
    pub fn assert_checks_one(data: &[u8], slot: impl FnOnce() -> Option<u64>, amount: impl Fn(usize) -> Option<u64>, n_bal: usize) -> Result<[u8; 3], Fail> {
        if data.first() != Some(&OP_ASSERT) { return Err(Fail::new(K_DATA, D_OP)); }
        let flags = *data.get(1).ok_or(Fail::new(K_DATA, D_SHORT))?;
        if flags & !F_ONE != 0 || flags & !F_ECHO == 0 { return Err(Fail::new(K_DATA, D_FLAGS)); }
        let (mut o, mut a) = (2usize, 0usize);
        let mut echo = [flags & !F_ECHO, 0u8, 0u8];
        if flags & F_DEADLINE != 0 {
            let dl = u64_at(data, o).ok_or(Fail::new(K_DATA, D_SHORT))?;
            o += 8;
            let now = slot().ok_or(Fail::new(K_ACCTS, X_CLOCK))?;
            if now > dl { return Err(Fail { kind: K_DEADLINE, idx: 0, cnt: 0, gap: late_bucket(now - dl) }); }
        }
        if flags & F_CURVE != 0 {
            let lo = u64_at(data, o).ok_or(Fail::new(K_DATA, D_SHORT))?;
            let hi = u64_at(data, o + 8).ok_or(Fail::new(K_DATA, D_SHORT))?;
            o += 16;
            if lo > hi { return Err(Fail::new(K_DATA, D_BAND)); }
            let t = amount(a).ok_or(Fail::new(K_ACCTS, X_COUNT))?;
            a += 1;
            if t < lo { return Err(Fail { kind: K_CURVE_HIGH, idx: 0, cnt: 0, gap: bps_bucket(lo - t, lo) }); }
            if t > hi { return Err(Fail { kind: K_CURVE_DEEP, idx: 0, cnt: 0, gap: bps_bucket(t - hi, hi) }); }
        }
        if flags & F_FLOORS != 0 {
            let n = *data.get(o).ok_or(Fail::new(K_DATA, D_SHORT))? as usize;
            let max_viol = *data.get(o + 1).ok_or(Fail::new(K_DATA, D_SHORT))? as usize;
            o += 2;
            if n == 0 || n > MAX_FLOORS { return Err(Fail::new(K_DATA, D_N)); }
            if max_viol >= n { return Err(Fail::new(K_DATA, D_VIOL)); }
            if data.len() < o + 4 * n { return Err(Fail::new(K_DATA, D_SHORT)); }
            let (mut viol, mut worst, mut worst_pct, mut margin) = (0usize, 0usize, u64::MAX, u64::MAX);
            for k in 0..n {
                let floor = (u32_at(data, o + 4 * k).ok_or(Fail::new(K_DATA, D_SHORT))? as u64).saturating_mul(UNIT);
                let amt = amount(a + k).ok_or(Fail::new(K_ACCTS, X_COUNT))?;
                // percent of the floor held (a floor of 0 always holds)
                let pct = if floor == 0 { u64::MAX } else { amt.saturating_mul(100) / floor };
                if amt < floor {
                    viol += 1;
                    if pct < worst_pct { worst_pct = pct; worst = k; }
                } else if pct < margin { margin = pct; }
            }
            o += 4 * n;
            a += n;
            if viol > max_viol {
                return Err(Fail { kind: K_FLOORS, idx: worst as u8, cnt: viol.min(15) as u8, gap: short_bucket(worst_pct) });
            }
            echo[1] = (n as u8 & 15) | ((viol as u8 & 15) << 4);
            echo[2] = if margin == u64::MAX { 0 } else { margin_bucket(margin) };
        }
        if o != data.len() { return Err(Fail::new(K_DATA, D_TRAILING)); }
        if a != n_bal { return Err(Fail::new(K_ACCTS, X_COUNT)); }
        Ok(echo)
    }

    /// v0.5 TWO THRESHOLDS (an ASSERT whose flags carry F_GROUP_A; its own function: the path above keeps v0.4's code). The same
    /// checks in the same order; in the floors block ONE byte `ga` follows max_viol: low nibble n_a (the FIRST n_a floors are group
    /// A; 0 = none, then the byte must be 0), high nibble max_viol_a. More than max_viol_a of group A below -> K_FLOORS_A (its own
    /// worst and count), else more than max_viol of all n below -> K_FLOORS. The bit without the floors flag: D_GROUP
    #[inline(never)]
    pub fn assert_checks_ga(data: &[u8], slot: impl FnOnce() -> Option<u64>, amount: impl Fn(usize) -> Option<u64>, n_bal: usize) -> Result<[u8; 3], Fail> {
        if data.first() != Some(&OP_ASSERT) { return Err(Fail::new(K_DATA, D_OP)); }
        let flags = *data.get(1).ok_or(Fail::new(K_DATA, D_SHORT))?;
        if flags & !F_ALL != 0 || flags & !F_ECHO == 0 { return Err(Fail::new(K_DATA, D_FLAGS)); }
        let (mut o, mut a) = (2usize, 0usize);
        let mut echo = [flags & !F_ECHO, 0u8, 0u8];
        if flags & F_DEADLINE != 0 {
            let dl = u64_at(data, o).ok_or(Fail::new(K_DATA, D_SHORT))?;
            o += 8;
            let now = slot().ok_or(Fail::new(K_ACCTS, X_CLOCK))?;
            if now > dl { return Err(Fail { kind: K_DEADLINE, idx: 0, cnt: 0, gap: late_bucket(now - dl) }); }
        }
        if flags & F_CURVE != 0 {
            let lo = u64_at(data, o).ok_or(Fail::new(K_DATA, D_SHORT))?;
            let hi = u64_at(data, o + 8).ok_or(Fail::new(K_DATA, D_SHORT))?;
            o += 16;
            if lo > hi { return Err(Fail::new(K_DATA, D_BAND)); }
            let t = amount(a).ok_or(Fail::new(K_ACCTS, X_COUNT))?;
            a += 1;
            if t < lo { return Err(Fail { kind: K_CURVE_HIGH, idx: 0, cnt: 0, gap: bps_bucket(lo - t, lo) }); }
            if t > hi { return Err(Fail { kind: K_CURVE_DEEP, idx: 0, cnt: 0, gap: bps_bucket(t - hi, hi) }); }
        }
        // the group bit needs the floors
        if flags & F_FLOORS == 0 { return Err(Fail::new(K_DATA, D_GROUP)); }
        let n = *data.get(o).ok_or(Fail::new(K_DATA, D_SHORT))? as usize;
        let max_viol = *data.get(o + 1).ok_or(Fail::new(K_DATA, D_SHORT))? as usize;
        o += 2;
        if n == 0 || n > MAX_FLOORS { return Err(Fail::new(K_DATA, D_N)); }
        if max_viol >= n { return Err(Fail::new(K_DATA, D_VIOL)); }
        let ga = *data.get(o).ok_or(Fail::new(K_DATA, D_SHORT))? as usize;
        o += 1;
        let (n_a, max_viol_a) = (ga & 15, ga >> 4);
        if n_a > n || (n_a == 0 && max_viol_a != 0) || (n_a != 0 && max_viol_a >= n_a) { return Err(Fail::new(K_DATA, D_GROUP)); }
        if data.len() < o + 4 * n { return Err(Fail::new(K_DATA, D_SHORT)); }
        let (mut viol, mut worst, mut worst_pct, mut margin) = (0usize, 0usize, u64::MAX, u64::MAX);
        // group A's own count and worst (its floors come first: the state after floor n_a - 1)
        let (mut viol_a, mut worst_a, mut worst_pct_a) = (0usize, 0usize, u64::MAX);
        for k in 0..n {
            let floor = (u32_at(data, o + 4 * k).ok_or(Fail::new(K_DATA, D_SHORT))? as u64).saturating_mul(UNIT);
            let amt = amount(a + k).ok_or(Fail::new(K_ACCTS, X_COUNT))?;
            let pct = if floor == 0 { u64::MAX } else { amt.saturating_mul(100) / floor };
            if amt < floor {
                viol += 1;
                if pct < worst_pct { worst_pct = pct; worst = k; }
            } else if pct < margin { margin = pct; }
            if k + 1 == n_a { viol_a = viol; worst_a = worst; worst_pct_a = worst_pct; }
        }
        o += 4 * n;
        a += n;
        // group A first (today's rule), then the threshold over all
        if n_a != 0 && viol_a > max_viol_a {
            return Err(Fail { kind: K_FLOORS_A, idx: worst_a as u8, cnt: viol_a.min(15) as u8, gap: short_bucket(worst_pct_a) });
        }
        if viol > max_viol {
            return Err(Fail { kind: K_FLOORS, idx: worst as u8, cnt: viol.min(15) as u8, gap: short_bucket(worst_pct) });
        }
        echo[1] = (n as u8 & 15) | ((viol as u8 & 15) << 4);
        echo[2] = if margin == u64::MAX { 0 } else { margin_bucket(margin) };
        if o != data.len() { return Err(Fail::new(K_DATA, D_TRAILING)); }
        if a != n_bal { return Err(Fail::new(K_ACCTS, X_COUNT)); }
        Ok(echo)
    }

    // ---- v0.6: SIZE ----
    /// the SIZE instruction's data, read: `ceil` whole tokens; `v1` / `dv` in units of 65,536 lamports of the curve's virtual SOL; `map`: two bits a
    /// cell; `spend` in units of 100,000 lamports; `min_out` in whole tokens
    #[derive(Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(not(target_os = "solana"), derive(Debug))]
    pub struct SizeArgs { pub ceil: u32, pub v1: u32, pub dv: u16, pub map: u16, pub spend: [u16; 3], pub min_out: [u32; 3] }

    /// exactly SIZE_DATA_LEN bytes behind the op; the map's four high bits are 0
    #[inline(always)]
    pub fn size_parse(d: &[u8]) -> Result<SizeArgs, u8> {
        if d.len() != SIZE_DATA_LEN || d[0] != OP_SIZE { return Err(Z_DATA); }
        let u16_at = |o: usize| d[o] as u16 | (d[o + 1] as u16) << 8;
        let u32_at_ = |o: usize| d[o] as u32 | (d[o + 1] as u32) << 8 | (d[o + 2] as u32) << 16 | (d[o + 3] as u32) << 24;
        let a = SizeArgs { ceil: u32_at_(1), v1: d[5] as u32 | (d[6] as u32) << 8 | (d[7] as u32) << 16, dv: u16_at(8), map: u16_at(10),
            spend: [u16_at(12), u16_at(14), u16_at(16)], min_out: [u32_at_(18), u32_at_(22), u32_at_(26)] };
        if a.map >> 12 != 0 { return Err(Z_DATA); }
        Ok(a)
    }
    /// THE PICK (the program and the engine's log run this one function): `held` = the named holder's raw token amount, `vsol` = the curve's
    /// virtual SOL in lamports. -> (cell 0..=5 = 3 x sold + depth class, the pair's index 0..=2 or 3 = no buy)
    #[inline(always)]
    pub fn size_cell(a: &SizeArgs, held: u64, vsol: u64) -> (u8, u8) {
        let sold = held <= (a.ceil as u64).wrapping_mul(UNIT);
        let q = vsol >> SZ_V_SHIFT;
        let class: u8 = if q > a.v1 as u64 { 0 } else if q + a.dv as u64 > a.v1 as u64 { 1 } else { 2 };
        let cell = if sold { 3 + class } else { class };
        (cell, ((a.map >> (2 * cell)) & 3) as u8)
    }
    /// the pair of a pick in pump's own units: (lamports to spend, raw tokens at least); None = no buy
    #[inline(always)]
    pub fn size_pair(a: &SizeArgs, i: u8) -> Option<(u64, u64)> {
        if i > 2 || a.spend[i as usize] == 0 { return None; }
        Some((a.spend[i as usize] as u64 * SZ_SPEND_UNIT, a.min_out[i as usize] as u64 * UNIT))
    }
    /// the named holder's token amount as SIZE reads it: a Token / Token-2022 account of THIS mint that is in use: its amount; no account at all (owned by
    /// the system program, no data: never made, or closed) = 0; anything else (another mint's account, another program's, a short or unused one) = refused
    #[inline(always)]
    pub fn holder_amount(owner: &[u8; 32], data: &[u8], mint: &[u8; 32]) -> Result<u64, ()> {
        if *owner == SYSTEM && data.is_empty() { return Ok(0); }
        if !(*owner == TOKEN || *owner == TOKEN_2022) || data.len() < 165 || data[108] == 0 { return Err(()); }
        if key_at(data, 0).as_ref() != Some(mint) { return Err(()); }
        u64_at(data, 64).ok_or(())
    }
    /// the whole of SIZE but the call, on plain values (the host tests and the engine's log; the entrypoint is the same lines on its own account
    /// table). `n_accounts`, the key of account 16, the holder's (owner, data), the mint's key, the curve's data. -> (cell, spend lamports, min out raw)
    pub fn size_check(data: &[u8], n_accounts: usize, key16: &[u8; 32], holder: (&[u8; 32], &[u8]), mint: &[u8; 32], curve: &[u8]) -> Result<(u8, u64, u64), Fail> {
        let a = size_parse(data).map_err(|s| Fail::new(K_SIZE, s))?;
        if n_accounts != SIZE_ACCOUNTS { return Err(Fail::new(K_SIZE, Z_ACCOUNTS)); }
        if *key16 != PUMP { return Err(Fail::new(K_SIZE, Z_PUMP)); }
        let held = holder_amount(holder.0, holder.1, mint).map_err(|_| Fail::new(K_SIZE, Z_HOLDER))?;
        let vsol = u64_at(curve, 16).ok_or(Fail::new(K_SIZE, Z_CURVE))?;
        let (cell, i) = size_cell(&a, held, vsol);
        match size_pair(&a, i) { Some((s, m)) => Ok((cell, s, m)), None => Err(Fail { kind: K_SIZE, idx: Z_NOBUY, cnt: cell, gap: 0 }) }
    }

    /// INIT's data on a freshly allocated list (all zero): admin, bump, n = 0
    /// an account as the WF1 checks see it
    #[derive(Clone, Copy)]
    pub struct WAcc<'a> { pub owner: &'a [u8; 32], pub data: &'a [u8] }

    /// THE WF1 CHECKS (the reference: the host tests and the SVM differential test compare the built program against it; the
    /// entrypoint's two paths are hand-written equals). Ok, or the sub-reason (W_*). `slot` = Clock.slot
    pub fn wf1_check(data: &[u8], accounts: &[WAcc], slot: u64) -> Result<(), u8> {
        if data.len() < WF1_DATA_LEN || data[0] != OP_WF1 { return Err(W_DATA); }
        let n = data[25] as usize;
        if n == 0 || n > WF1_MAX_N { return Err(W_DATA); }
        let flags = data[26];
        if flags > 3 { return Err(W_DATA); }
        let need = n + (flags & 1) as usize + (flags >> 1) as usize;
        if accounts.len() < need { return Err(W_ACCOUNTS); }
        let rd = |d: &[u8], o: usize| u64_at(d, o).unwrap_or(0);
        let (last, t, b) = (rd(data, 1), rd(data, 9).max(1), rd(data, 17));
        let held = accounts[..n].iter().any(|a| a.data.len() >= 72 && rd(a.data, 64) >= t && (*a.owner == TOKEN || *a.owner == TOKEN_2022));
        if !held { return Err(W_HOLD); }
        if slot > last { return Err(W_SLOT); }
        let mut k = n;
        if flags & WF1_F_OWN != 0 {
            let a = &accounts[k];
            if a.data.len() >= 72 && rd(a.data, 64) != 0 { return Err(W_OWN); }
            k += 1;
        }
        if flags & WF1_F_CURVE != 0 {
            let a = &accounts[k];
            let v = if a.data.len() >= 24 { rd(a.data, 16) } else { 0 };
            if v < b { return Err(W_FLOOR); }
        }
        Ok(())
    }

    pub fn al_init(list: &mut [u8], admin: &[u8; 32], bump: u8) -> Result<(), u8> {
        if list.len() != AL_LEN || list.iter().any(|b| *b != 0) { return Err(M_LIST_STATE); }
        if admin.iter().all(|b| *b == 0) { return Err(M_ZERO); }
        for (d, s) in list.iter_mut().zip(admin.iter()) { *d = *s; }
        if let Some(b) = list.get_mut(32) { *b = bump; }
        Ok(())
    }
    /// ADD / REMOVE / ADMIN on the list's data, after the entrypoint checked owner, size and address. `signer` = the admin account
    pub fn al_edit(list: &mut [u8], op: u8, signer: &[u8; 32], key: &[u8; 32]) -> Result<(), u8> {
        if list.len() != AL_LEN { return Err(M_LIST_STATE); }
        if key_at(list, 0).as_ref() != Some(signer) { return Err(M_NOT_ADMIN); }
        if key.iter().all(|b| *b == 0) { return Err(M_ZERO); }
        let n = (list.get(33).copied().unwrap_or(0) as usize).min(AL_MAX);
        let pos = (0..n).find(|i| key_at(list, 34 + 32 * i).as_ref() == Some(key));
        match op {
            OP_AL_ADD => {
                if pos.is_some() { return Err(M_PRESENT); }
                if n >= AL_MAX { return Err(M_FULL); }
                let at = 34 + 32 * n;
                for (d, s) in list.iter_mut().skip(at).zip(key.iter()) { *d = *s; }
                if let Some(b) = list.get_mut(33) { *b = (n + 1) as u8; }
            }
            OP_AL_REMOVE => {
                let i = pos.ok_or(M_ABSENT)?;
                // the last one moves into the hole; the last slot is zeroed
                let last = key_at(list, 34 + 32 * (n - 1)).ok_or(M_LIST_STATE)?;
                for (d, s) in list.iter_mut().skip(34 + 32 * i).zip(last.iter()) { *d = *s; }
                for d in list.iter_mut().skip(34 + 32 * (n - 1)).take(32) { *d = 0; }
                if let Some(b) = list.get_mut(33) { *b = (n - 1) as u8; }
            }
            OP_AL_ADMIN => { for (d, s) in list.iter_mut().zip(key.iter()) { *d = *s; } }
            _ => return Err(M_DATA),
        }
        Ok(())
    }
    /// the upgrade authority stored in a loader-v3 ProgramData account's data (tag 3, slot, Some(authority)); None: not one / no authority
    pub fn programdata_authority(d: &[u8]) -> Option<[u8; 32]> {
        if d.get(0..4)? != [3u8, 0, 0, 0] || *d.get(12)? != 1 { return None; }
        key_at(d, 13)
    }
}

/// The engine's / the ops tool's side (HOST ONLY: not compiled into the .so): the instruction encoder and the private decoder.
#[cfg(not(target_os = "solana"))]
pub mod client {
    use super::logic::*;

    /// one guard instruction's checks
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Guard {
        pub deadline: Option<u64>,
        /// (curve token account, tok_min, tok_max)
        pub curve: Option<([u8; 32], u64, u64)>,
        /// (token account, floor in WHOLE tokens); at most `max_viol` may be below
        pub floors: Vec<([u8; 32], u32)>,
        pub max_viol: u8,
        /// return data on success (3 bytes; the try's later ATA create overwrites it: for simulation / the smoke test)
        pub echo: bool,
        /// v0.5: group A = (n_a, max_viol_a): at most max_viol_a of the FIRST n_a floors may be below (None: one threshold, the v0.4
        /// bytes). Needs floors; n_a 1..=15, n_a <= floors, max_viol_a < n_a (the program refuses anything else: "data / group")
        pub group_a: Option<(u8, u8)>,
    }
    /// (key, signer, writable)
    pub type Meta = ([u8; 32], bool, bool);

    impl Guard {
        pub fn flags(&self) -> u8 {
            let mut f = 0u8;
            if self.deadline.is_some() { f |= F_DEADLINE; }
            if self.curve.is_some() { f |= F_CURVE; }
            if !self.floors.is_empty() { f |= F_FLOORS; }
            if !self.floors.is_empty() && self.group_a.is_some() { f |= F_GROUP_A; }
            if self.echo { f |= F_ECHO; }
            f
        }
        pub fn data(&self) -> Vec<u8> {
            let mut d = Vec::with_capacity(2 + 8 + 16 + 2 + 4 * self.floors.len());
            d.push(OP_ASSERT);
            d.push(self.flags());
            if let Some(dl) = self.deadline { d.extend(dl.to_le_bytes()); }
            if let Some((_, lo, hi)) = self.curve { d.extend(lo.to_le_bytes()); d.extend(hi.to_le_bytes()); }
            if !self.floors.is_empty() {
                d.push(self.floors.len() as u8);
                d.push(self.max_viol);
                if let Some((n_a, mv_a)) = self.group_a { d.push((n_a & 15) | (mv_a << 4)); }
                for (_, f) in &self.floors { d.extend(f.to_le_bytes()); }
            }
            d
        }
        /// the instruction's accounts: the wallet (signer; it is the fee payer of a try, so no new key), the curve's token account,
        /// the floor accounts, and the allowlist PDA only for a wallet that is not compiled in
        pub fn accounts(&self, wallet: [u8; 32], allowlist: Option<[u8; 32]>) -> Vec<Meta> {
            let mut a: Vec<Meta> = vec![(wallet, true, false)];
            if let Some((k, _, _)) = self.curve { a.push((k, false, false)); }
            for (k, _) in &self.floors { a.push((*k, false, false)); }
            if let Some(l) = allowlist { if !is_compiled(&wallet) { a.push((l, false, false)); } }
            a
        }
    }

    /// INIT's data
    pub fn al_init_data(bump: u8, admin: [u8; 32], lamports: u64) -> Vec<u8> {
        let mut d = vec![OP_AL_INIT, bump];
        d.extend(admin);
        d.extend(lamports.to_le_bytes());
        d
    }
    /// ADD / REMOVE / ADMIN data
    pub fn al_edit_data(op: u8, key: [u8; 32]) -> Vec<u8> { let mut d = vec![op]; d.extend(key); d }
    /// v0.3: the WF1 instruction's 27 data bytes
    pub fn wf1_data(last_slot: u64, t: u64, b: u64, n: u8, flags: u8) -> Vec<u8> {
        let mut d = Vec::with_capacity(WF1_DATA_LEN);
        d.push(OP_WF1); d.extend(last_slot.to_le_bytes()); d.extend(t.to_le_bytes()); d.extend(b.to_le_bytes()); d.push(n); d.push(flags);
        d
    }
    /// v0.6: the SIZE instruction's 30 data bytes
    pub fn size_data(a: &SizeArgs) -> Vec<u8> {
        let mut d = Vec::with_capacity(SIZE_DATA_LEN);
        d.push(OP_SIZE); d.extend(a.ceil.to_le_bytes()); d.extend(&a.v1.to_le_bytes()[..3]); d.extend(a.dv.to_le_bytes()); d.extend(a.map.to_le_bytes());
        for x in a.spend { d.extend(x.to_le_bytes()); }
        for x in a.min_out { d.extend(x.to_le_bytes()); }
        d
    }
    /// v0.6: SIZE's accounts: pump's buy's 17 as pump's own instruction lists them, then the named holder's token account (read-only)
    pub fn size_accounts(buy: &[Meta], holder: [u8; 32]) -> Vec<Meta> { let mut a = buy.to_vec(); a.push((holder, false, false)); a }
    /// v0.6: a size table's map: the pair's index (0..=2, 3 = no buy) of each cell, cell = 3 x sold + depth class
    pub fn size_map(cells: [u8; 6]) -> u16 { cells.iter().enumerate().fold(0u16, |m, (c, i)| m | ((*i as u16 & 3) << (2 * c))) }
    /// v0.6: a SIZE failure of ours: (sub-reason Z_*, the cell of a Z_NOBUY)
    pub fn size_fail(c: u32) -> Option<(u8, u8)> { decode(c).filter(|f| f.kind == K_SIZE).map(|f| (f.idx, f.cnt)) }
    /// v0.3: the custom error code the chain shows for WF1 sub-reason `idx` (W_*)
    pub const fn wf1_code(idx: u8) -> u32 { code(Fail::new(K_WF1, idx)) }
    /// v0.3: a custom error code -> the WF1 sub-reason (1..=6), None when it is not a WF1 failure of this program
    pub fn wf1_idx(c: u32) -> Option<u8> { decode(c).filter(|f| f.kind == K_WF1).map(|f| f.idx) }
    /// the allowlist's (admin, wallets) from its account data
    pub fn al_read(d: &[u8]) -> Option<([u8; 32], u8, Vec<[u8; 32]>)> {
        if d.len() != AL_LEN { return None; }
        let n = (d[33] as usize).min(AL_MAX);
        Some((key_at(d, 0)?, d[32], (0..n).filter_map(|i| key_at(d, 34 + 32 * i)).collect()))
    }

    const fn m_inv() -> u32 {
        // Newton: x <- x (2 - M x) doubles the correct low bits; M is its own inverse mod 8
        let mut x = M;
        let mut i = 0;
        while i < 5 { x = x.wrapping_mul(2u32.wrapping_sub(M.wrapping_mul(x))); i += 1; }
        x
    }
    const M_INV: u32 = m_inv();

    /// the custom error code -> the failure (None: not one of ours: log it raw)
    pub fn decode(code: u32) -> Option<Fail> {
        let raw = code.wrapping_sub(K2).wrapping_mul(M_INV) ^ K1;
        if raw > 0xFFFF { return None; }
        let f = Fail { kind: (raw & 15) as u8, idx: ((raw >> 4) & 15) as u8, cnt: ((raw >> 8) & 15) as u8, gap: ((raw >> 12) & 15) as u8 };
        if !(K_AUTH..=K_SIZE).contains(&f.kind) { return None; }
        // v0.6: a SIZE failure carries its sub-reason, and the cell only with "no buy"
        if f.kind == K_SIZE && !((Z_DATA..=Z_NOBUY).contains(&f.idx) && f.gap == 0 && (f.cnt == 0 || (f.idx == Z_NOBUY && f.cnt <= 5))) { return None; }
        // v0.3: a WF1 failure carries only its sub-reason
        if f.kind == K_WF1 && !((W_HOLD..=W_FLOOR).contains(&f.idx) && f.cnt == 0 && f.gap == 0) { return None; }
        Some(f)
    }

    pub fn kind_name(k: u8) -> &'static str {
        match k { K_AUTH => "auth", K_DATA => "data", K_ACCTS => "accounts", K_DEADLINE => "deadline", K_CURVE_HIGH => "curve_high",
            K_CURVE_DEEP => "curve_deep", K_FLOORS => "floors", K_ADMIN => "admin", K_WF1 => "wf1", K_FLOORS_A => "floors_a", K_SIZE => "size", _ => "?" }
    }
    /// the sub-reason of auth / data / accounts / admin failures (None for the checks, whose idx is a holder index)
    pub fn sub_name(kind: u8, idx: u8) -> Option<&'static str> {
        Some(match (kind, idx) {
            (K_AUTH, A_NO_ACCOUNTS) => "no_accounts", (K_AUTH, A_NOT_SIGNER) => "not_signer", (K_AUTH, A_NO_LIST) => "not_ours_no_list",
            (K_AUTH, A_LIST_OWNER) => "list_owner", (K_AUTH, A_LIST_LEN) => "list_len", (K_AUTH, A_LIST_ADDR) => "list_addr", (K_AUTH, A_NOT_LISTED) => "not_listed",
            (K_DATA, D_OP) => "op", (K_DATA, D_FLAGS) => "flags", (K_DATA, D_SHORT) => "short", (K_DATA, D_N) => "n", (K_DATA, D_BAND) => "band",
            (K_DATA, D_TRAILING) => "trailing", (K_DATA, D_VIOL) => "max_viol", (K_DATA, D_GROUP) => "group",
            (K_ACCTS, X_COUNT) => "count", (K_ACCTS, X_MANY) => "too_many", (K_ACCTS, X_CLOCK) => "clock", (K_ACCTS, X_DUP) => "dup",
            (K_ADMIN, M_COUNT) => "count", (K_ADMIN, M_SIGNER) => "signer", (K_ADMIN, M_PROGDATA) => "programdata", (K_ADMIN, M_NOT_AUTHORITY) => "not_authority",
            (K_ADMIN, M_LIST_ADDR) => "list_addr", (K_ADMIN, M_LIST_STATE) => "list_state", (K_ADMIN, M_NOT_ADMIN) => "not_admin", (K_ADMIN, M_FULL) => "full",
            (K_ADMIN, M_PRESENT) => "present", (K_ADMIN, M_ABSENT) => "absent", (K_ADMIN, M_ZERO) => "zero_key", (K_ADMIN, M_CPI) => "cpi",
            (K_ADMIN, M_DATA) => "data", (K_ADMIN, M_SYSTEM) => "system",
            (K_WF1, W_HOLD) => "no_watched_holder", (K_WF1, W_SLOT) => "slot_late", (K_WF1, W_OWN) => "own_holding", (K_WF1, W_DATA) => "bad_data",
            (K_WF1, W_ACCOUNTS) => "accounts_short", (K_WF1, W_FLOOR) => "curve_below_floor",
            (K_SIZE, Z_DATA) => "bad_data", (K_SIZE, Z_ACCOUNTS) => "accounts", (K_SIZE, Z_PUMP) => "not_pump", (K_SIZE, Z_HOLDER) => "not_his_account",
            (K_SIZE, Z_CURVE) => "curve_short", (K_SIZE, Z_NOBUY) => "no_buy",
            _ => return None,
        })
    }
    /// the gap bucket in words
    pub fn gap_text(kind: u8, gap: u8) -> &'static str {
        match kind {
            K_DEADLINE => ["0", "1 slot", "2 slots", "3-4 slots", "5-8 slots", "9-16 slots", "17-64 slots", ">64 slots"].get(gap as usize).copied().unwrap_or("?"),
            K_CURVE_HIGH | K_CURVE_DEEP => ["0", "<0.5%", "0.5-1%", "1-2%", "2-5%", "5-10%", "10-20%", ">=20%"].get(gap as usize).copied().unwrap_or("?"),
            K_FLOORS | K_FLOORS_A => ["0% held (sold out / closed)", "<25% of floor", "25-50%", "50-75%", "75-90%", "90-100%"].get(gap as usize).copied().unwrap_or("?"),
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests;

// ---------------------------------------------------------------------------------------------------------------------------------
// The on-chain entrypoint (SBF only): a raw input parser (no solana-program, no AccountInfo / RefCell, no allocation).
// ---------------------------------------------------------------------------------------------------------------------------------
#[cfg(target_os = "solana")]
mod entry {
    use super::logic::*;
    use solana_define_syscall::definitions as sys;

    #[panic_handler]
    fn on_panic(_: &core::panic::PanicInfo) -> ! { unsafe { sys::abort() } }

    /// one account of the serialized input (pointers into the input region)
    #[derive(Clone, Copy)]
    struct Av { key: *const [u8; 32], owner: *const [u8; 32], lamports: *mut u64, len: *const u64, data: *mut u8, re: *const u64, signer: bool, writable: bool, exec: bool }
    const NONE: Av = Av { key: core::ptr::null(), owner: core::ptr::null(), lamports: core::ptr::null_mut(), len: core::ptr::null(), data: core::ptr::null_mut(),
        re: core::ptr::null(), signer: false, writable: false, exec: false };
    impl Av {
        #[inline(always)] fn key(&self) -> &[u8; 32] { unsafe { &*self.key } }
        #[inline(always)] fn owner(&self) -> &[u8; 32] { unsafe { &*self.owner } }
        /// the data length NOW (the runtime rewrites it after a CPI)
        #[inline(always)] fn len(&self) -> usize { unsafe { *self.len as usize } }
        #[inline(always)] fn data(&self) -> &[u8] { unsafe { core::slice::from_raw_parts(self.data, self.len()) } }
        #[inline(always)] fn data_mut(&self) -> &mut [u8] { unsafe { core::slice::from_raw_parts_mut(self.data, self.len()) } }
        #[inline(always)] fn amount(&self) -> u64 { let o = self.owner(); token_amount(*o == TOKEN || *o == TOKEN_2022, self.data()) }
    }

    /// the serialized-input layout (agave aligned serialization, loader v3)
    const MAX_PERMITTED_DATA_INCREASE: usize = 10 * 1024;

    #[no_mangle]
    pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
        // v0.3: more accounts than the old instructions ever take (they answered ACCTS / too_many there): the WF1 walk, which gives
        // any other op that same answer. Everything else: the v0.2 entrypoint, kept as its own function so its code stays the same
        if *(input as *const u64) as usize > MAX_ACCOUNTS { return match wf1_big(input as *const u8) { Ok(()) => 0, Err(f) => code(f) as u64 }; }
        let r = v02_entry(input);
        // v0.6: the old code ran first and whole. Only its answer "unknown op" (DATA / op) is looked at again: it may be SIZE. Every other answer,
        // success too, goes out as it came: an old instruction runs v0.5's code and one compare behind it
        if r != UNKNOWN_OP { return r; }
        size_entry(input as *const u8)
    }
    const UNKNOWN_OP: u64 = code(Fail::new(K_DATA, D_OP)) as u64;
    #[inline(never)]
    unsafe extern "C" fn v02_entry(input: *mut u8) -> u64 {
        match run(input) { Ok(()) => 0, Err(f) => code(f) as u64 }
    }

    #[inline(always)]
    const fn wc(idx: u8) -> Result<(), Fail> { Err(Fail::new(K_WF1, idx)) }
    const fn w8(k: &[u8; 32], i: usize) -> u64 {
        u64::from_le_bytes([k[i * 8], k[i * 8 + 1], k[i * 8 + 2], k[i * 8 + 3], k[i * 8 + 4], k[i * 8 + 5], k[i * 8 + 6], k[i * 8 + 7]])
    }
    const TK0: [u64; 4] = [w8(&TOKEN, 0), w8(&TOKEN, 1), w8(&TOKEN, 2), w8(&TOKEN, 3)];
    const TK1: [u64; 4] = [w8(&TOKEN_2022, 0), w8(&TOKEN_2022, 1), w8(&TOKEN_2022, 2), w8(&TOKEN_2022, 3)];
    #[inline(always)]
    unsafe fn rdu(p: *const u8) -> u64 { core::ptr::read_unaligned(p as *const u64) }
    #[inline(always)]
    unsafe fn token_owned(a: *const u8) -> bool {
        let o = a.add(40) as *const u64;
        let (o0, o1, o2, o3) = (*o, *o.add(1), *o.add(2), *o.add(3));
        (o0 == TK0[0] && o1 == TK0[1] && o2 == TK0[2] && o3 == TK0[3]) || (o0 == TK1[0] && o1 == TK1[1] && o2 == TK1[2] && o3 == TK1[3])
    }

    /// THE WF1 INSTRUCTION: served ONLY with more than MAX_ACCOUNTS (20) accounts (a caller with fewer real accounts repeats one:
    /// accounts past the ones the instruction reads are ignored; a repeat costs one byte in a transaction). ONE WALK over the serialized accounts (the
    /// instruction data sits behind them): for each of the first WF1_MAX_ACCOUNTS where it starts (a duplicate points at its
    /// original) and `mx` = the largest amount a token account holds among the accounts up to and including it; "one of the first n
    /// holds >= T" is then mx[n - 1] >= T. Every entry below min(accounts, WF1_MAX_ACCOUNTS) is written before it is read.
    /// (the tested entrypoint of the standalone wf1-guard, with this program's op and codes)
    #[inline(never)]
    unsafe fn wf1_big(input: *const u8) -> Result<(), Fail> {
        const LEN: usize = 80;
        const DATA: usize = 88;
        let n_acc = *(input as *const u64) as usize;
        let mut off = core::mem::MaybeUninit::<[usize; WF1_MAX_ACCOUNTS]>::uninit();
        let mut mx = core::mem::MaybeUninit::<[u64; WF1_MAX_ACCOUNTS]>::uninit();
        let off = off.as_mut_ptr() as *mut usize;
        let mx = mx.as_mut_ptr() as *mut u64;
        let head = if n_acc < WF1_MAX_ACCOUNTS { n_acc } else { WF1_MAX_ACCOUNTS };
        let mut p = 8usize;
        let mut best = 0u64;
        let mut i = 0usize;
        while i < head {
            let a = input.add(p);
            let dup = *a as usize;
            if dup == 0xff {
                *off.add(i) = p;
                let dl = *(a.add(LEN) as *const u64) as usize;
                if dl >= 72 {
                    let amount = *(a.add(DATA + 64) as *const u64);
                    if amount > best && token_owned(a) { best = amount; }
                }
                p = ((p + dl + (DATA + MAX_PERMITTED_DATA_INCREASE + 7)) & !7) + 8;
            } else {
                *off.add(i) = if dup < i { *off.add(dup) } else { 8 };
                p += 8;
            }
            *mx.add(i) = best;
            i += 1;
        }
        while i < n_acc {
            let a = input.add(p);
            if *a == 0xff { p = ((p + *(a.add(LEN) as *const u64) as usize + (DATA + MAX_PERMITTED_DATA_INCREASE + 7)) & !7) + 8; } else { p += 8; }
            i += 1;
        }
        let len = *(input.add(p) as *const u64) as usize;
        let d = input.add(p + 8);
        // any other instruction with this many accounts: exactly the old answer
        if len == 0 || *d != OP_WF1 { return Err(Fail::new(K_ACCTS, X_MANY)); }
        if len < WF1_DATA_LEN { return wc(W_DATA); }
        let n = *d.add(25) as usize;
        if n.wrapping_sub(1) >= WF1_MAX_N { return wc(W_DATA); }
        let flags = *d.add(26) as usize;
        if flags > 3 { return wc(W_DATA); }
        if n_acc < n + (flags & 1) + (flags >> 1) { return wc(W_ACCOUNTS); }
        let t = rdu(d.add(9));
        let held = *mx.add(n - 1);
        if held < t || held == 0 { return wc(W_HOLD); }
        let mut clock = core::mem::MaybeUninit::<[u64; 5]>::uninit();
        #[allow(deprecated)]
        let rc = sys::sol_get_clock_sysvar(clock.as_mut_ptr() as *mut u8);
        if rc != 0 || *(clock.as_ptr() as *const u64) > rdu(d.add(1)) { return wc(W_SLOT); }
        let mut k = n;
        if flags & 1 != 0 {
            let a = input.add(*off.add(k));
            if *(a.add(LEN) as *const u64) >= 72 && *(a.add(DATA + 64) as *const u64) != 0 { return wc(W_OWN); }
            k += 1;
        }
        if flags & 2 != 0 {
            let a = input.add(*off.add(k));
            let v = if *(a.add(LEN) as *const u64) >= 24 { *(a.add(DATA + 16) as *const u64) } else { 0 };
            if v < rdu(d.add(17)) { return wc(W_FLOOR); }
        }
        Ok(())
    }

    unsafe fn run(input: *mut u8) -> Result<(), Fail> {
        let n = *(input as *const u64) as usize;
        if n > MAX_ACCOUNTS { return Err(Fail::new(K_ACCTS, X_MANY)); }
        let mut av = [NONE; MAX_ACCOUNTS];
        let mut p = 8usize;
        let mut i = 0usize;
        while i < n {
            let dup = *input.add(p) as usize;
            let a = if dup != 0xff {
                // a duplicate of an earlier account
                if dup >= i { return Err(Fail::new(K_ACCTS, X_DUP)); }
                p += 8;
                *av.get(dup).ok_or(Fail::new(K_ACCTS, X_DUP))?
            } else {
                let dl = *(input.add(p + 80) as *const u64) as usize;
                let mut a = Av {
                    signer: *input.add(p + 1) != 0, writable: *input.add(p + 2) != 0, exec: *input.add(p + 3) != 0,
                    key: input.add(p + 8) as *const [u8; 32], owner: input.add(p + 40) as *const [u8; 32], lamports: input.add(p + 72) as *mut u64,
                    len: input.add(p + 80) as *const u64, data: input.add(p + 88), re: core::ptr::null(),
                };
                p = (p + 88 + dl + MAX_PERMITTED_DATA_INCREASE + 7) & !7;
                a.re = input.add(p) as *const u64;
                p += 8;
                a
            };
            *av.get_mut(i).ok_or(Fail::new(K_ACCTS, X_MANY))? = a;
            i += 1;
        }
        let ilen = *(input.add(p) as *const u64) as usize;
        let ix = core::slice::from_raw_parts(input.add(p + 8) as *const u8, ilen);
        let pid = &*(input.add(p + 8 + ilen) as *const [u8; 32]);
        let acc = av.get(..n).ok_or(Fail::new(K_ACCTS, X_MANY))?;
        match ix.first().copied() {
            Some(OP_ASSERT) => assert_ix(acc, ix, pid),
            Some(OP_AL_INIT) => init_ix(acc, ix, pid),
            Some(OP_AL_ADD) | Some(OP_AL_REMOVE) | Some(OP_AL_ADMIN) => edit_ix(acc, ix, pid),
            _ => Err(Fail::new(K_DATA, D_OP)),
        }
    }

    /// create_program_address([seed, [bump]], program) == key
    fn pda_is(key: &[u8; 32], bump: u8, pid: &[u8; 32]) -> bool {
        let b = [bump];
        let seeds: [[u64; 2]; 2] = [[AL_SEED.as_ptr() as u64, AL_SEED.len() as u64], [b.as_ptr() as u64, 1]];
        let mut out = [0u8; 32];
        let rc = unsafe { sys::sol_create_program_address(seeds.as_ptr() as *const u8, 2, pid.as_ptr(), out.as_mut_ptr()) };
        rc == 0 && out == *key
    }

    fn assert_ix(acc: &[Av], ix: &[u8], pid: &[u8; 32]) -> Result<(), Fail> {
        let w = acc.first().copied().unwrap_or(NONE);
        let signer0 = acc.first().is_some_and(|a| a.signer);
        let key0 = if acc.is_empty() { [0u8; 32] } else { *w.key() };
        let n_bal = auth(acc.len(), signer0, &key0, || {
            let l = acc.last().copied().unwrap_or(NONE);
            list_check(l.owner() == pid, l.data(), |bump| pda_is(l.key(), bump, pid), &key0)
        })?;
        let echo = assert_checks(ix, clock_slot, |i| if i < n_bal { acc.get(1 + i).map(|a| a.amount()) } else { None }, n_bal)?;
        if ix.get(1).is_some_and(|f| f & F_ECHO != 0) { unsafe { sys::sol_set_return_data(echo.as_ptr(), echo.len() as u64) }; }
        Ok(())
    }

    /// Clock.slot via sol_get_clock_sysvar (no account needed; the raw Clock is 5 x u64, slot first)
    fn clock_slot() -> Option<u64> {
        let mut raw = [0u64; 5];
        #[allow(deprecated)]
        let rc = unsafe { sys::sol_get_clock_sysvar(raw.as_mut_ptr() as *mut u8) };
        if rc != 0 { return None; }
        Some(raw[0])
    }

    fn adm(s: u8) -> Fail { Fail::new(K_ADMIN, s) }

    // ---- the system-program CPI (INIT only), C ABI ----
    #[repr(C)] struct CMeta { key: *const [u8; 32], w: bool, s: bool }
    #[repr(C)] struct CIx { pid: *const [u8; 32], accts: *const CMeta, n: u64, data: *const u8, dlen: u64 }
    #[repr(C)] struct CInfo { key: *const [u8; 32], lamports: *mut u64, data_len: u64, data: *mut u8, owner: *const [u8; 32], rent_epoch: u64, s: bool, w: bool, exec: bool }
    fn info(a: &Av) -> CInfo {
        CInfo { key: a.key, lamports: a.lamports, data_len: a.len() as u64, data: a.data, owner: a.owner, rent_epoch: unsafe { *a.re }, s: a.signer, w: a.writable, exec: a.exec }
    }
    /// one system instruction (`metas` = (account, writable, signer)), signed by the list PDA when `pda_bump` is given
    fn sys_call(sys_acc: &Av, metas: &[(&Av, bool, bool)], data: &[u8], infos: &[&Av], pda_bump: Option<u8>) -> Result<(), Fail> {
        let mut m: [CMeta; 2] = [CMeta { key: core::ptr::null(), w: false, s: false }, CMeta { key: core::ptr::null(), w: false, s: false }];
        let nm = metas.len().min(2);
        for (d, (a, w, s)) in m.iter_mut().zip(metas.iter()) { *d = CMeta { key: a.key, w: *w, s: *s }; }
        let cix = CIx { pid: sys_acc.key, accts: m.as_ptr(), n: nm as u64, data: data.as_ptr(), dlen: data.len() as u64 };
        let mut ci: [CInfo; 3] = [info(sys_acc), info(sys_acc), info(sys_acc)];
        let ni = infos.len().min(3);
        for (d, a) in ci.iter_mut().zip(infos.iter()) { *d = info(a); }
        let b = [pda_bump.unwrap_or(0)];
        let seed: [[u64; 2]; 2] = [[AL_SEED.as_ptr() as u64, AL_SEED.len() as u64], [b.as_ptr() as u64, 1]];
        let seeds: [[u64; 2]; 1] = [[seed.as_ptr() as u64, 2]];
        let rc = unsafe {
            sys::sol_invoke_signed_c(&cix as *const CIx as *const u8, ci.as_ptr() as *const u8, ni as u64, seeds.as_ptr() as *const u8, if pda_bump.is_some() { 1 } else { 0 })
        };
        if rc != 0 { return Err(adm(M_CPI)); }
        Ok(())
    }

    /// v0.6 SIZE (reached only behind the old code's "unknown op"; at most MAX_ACCOUNTS accounts: the old walk passed). ONE WALK over the serialized
    /// accounts that writes the call's two lists as it goes (pump's 17 accounts as they came: the same keys, the same signer and writable flags) and
    /// notes the 18th (his token account); then the checks of `logic::size_check` in its order; then pump's buy with the pair picked, no seeds. A failed
    /// buy ends the instruction with pump's own error. Anything that is not SIZE: the old answer
    #[inline(never)]
    unsafe fn size_entry(input: *const u8) -> u64 { match size_run(input) { Ok(()) => 0, Err(f) => code(f) as u64 } }
    #[inline(always)]
    unsafe fn size_run(input: *const u8) -> Result<(), Fail> {
        const N: usize = SIZE_ACCOUNTS - 1;
        let n = *(input as *const u64) as usize;
        let mut m = core::mem::MaybeUninit::<[CMeta; N]>::uninit();
        let mut ci = core::mem::MaybeUninit::<[CInfo; N]>::uninit();
        let (mp, cp) = (m.as_mut_ptr() as *mut CMeta, ci.as_mut_ptr() as *mut CInfo);
        // his account: (owner, data, length); null until seen
        let (mut ho, mut hd, mut hl): (*const [u8; 32], *const u8, usize) = (core::ptr::null(), core::ptr::null(), 0);
        let mut p = 8usize;
        let mut i = 0usize;
        // (nothing is answered before the op is known: an op that is not SIZE gets the old answer whatever its accounts are)
        let mut bad = false;
        while i < n {
            let dup = *input.add(p) as usize;
            if dup != 0xff {
                // the same account as an earlier one of the list (the runtime marks only earlier ones: i < N or i == N then means dup < N)
                if dup >= i { bad = true; }
                else if i < N {
                    mp.add(i).write(CMeta { key: (*mp.add(dup)).key, w: (*mp.add(dup)).w, s: (*mp.add(dup)).s });
                    let c = &*cp.add(dup);
                    cp.add(i).write(CInfo { key: c.key, lamports: c.lamports, data_len: c.data_len, data: c.data, owner: c.owner, rent_epoch: c.rent_epoch, s: c.s, w: c.w, exec: c.exec });
                } else if i == N { let c = &*cp.add(dup); ho = c.owner; hd = c.data as *const u8; hl = c.data_len as usize; }
                p += 8;
            } else {
                let dl = *(input.add(p + 80) as *const u64) as usize;
                let q = (p + 88 + dl + MAX_PERMITTED_DATA_INCREASE + 7) & !7;
                if i < N {
                    let (sg, wr) = (*input.add(p + 1) != 0, *input.add(p + 2) != 0);
                    mp.add(i).write(CMeta { key: input.add(p + 8) as *const [u8; 32], w: wr, s: sg });
                    cp.add(i).write(CInfo { key: input.add(p + 8) as *const [u8; 32], lamports: input.add(p + 72) as *mut u64, data_len: dl as u64, data: input.add(p + 88) as *mut u8,
                        owner: input.add(p + 40) as *const [u8; 32], rent_epoch: *(input.add(q) as *const u64), s: sg, w: wr, exec: *input.add(p + 3) != 0 });
                } else if i == N { ho = input.add(p + 40) as *const [u8; 32]; hd = input.add(p + 88); hl = dl; }
                p = q + 8;
            }
            i += 1;
        }
        let ilen = *(input.add(p) as *const u64) as usize;
        let ix = core::slice::from_raw_parts(input.add(p + 8), ilen);
        // every other op the old code did not know: its answer
        if ix.first() != Some(&OP_SIZE) { return Err(Fail::new(K_DATA, D_OP)); }
        let a = size_parse(ix).map_err(|s| Fail::new(K_SIZE, s))?;
        if bad || n != SIZE_ACCOUNTS || ho.is_null() { return Err(Fail::new(K_SIZE, Z_ACCOUNTS)); }
        let pump = (*cp.add(SZ_PUMP)).key;
        if *pump != PUMP { return Err(Fail::new(K_SIZE, Z_PUMP)); }
        let held = holder_amount(&*ho, core::slice::from_raw_parts(hd, hl), &*(*cp.add(SZ_MINT)).key).map_err(|_| Fail::new(K_SIZE, Z_HOLDER))?;
        let cv = &*cp.add(SZ_CURVE);
        let vsol = u64_at(core::slice::from_raw_parts(cv.data as *const u8, cv.data_len as usize), 16).ok_or(Fail::new(K_SIZE, Z_CURVE))?;
        let (cell, k) = size_cell(&a, held, vsol);
        let (spend, min_out) = size_pair(&a, k).ok_or(Fail { kind: K_SIZE, idx: Z_NOBUY, cnt: cell, gap: 0 })?;
        let mut d = [0u8; PUMP_BUY_LEN];
        for (x, y) in d.iter_mut().zip(PUMP_BUY.iter()) { *x = *y; }
        for (x, y) in d.iter_mut().skip(8).zip(spend.to_le_bytes().iter()) { *x = *y; }
        for (x, y) in d.iter_mut().skip(16).zip(min_out.to_le_bytes().iter()) { *x = *y; }
        let cix = CIx { pid: pump, accts: mp as *const CMeta, n: N as u64, data: d.as_ptr(), dlen: PUMP_BUY_LEN as u64 };
        let rc = sys::sol_invoke_signed_c(&cix as *const CIx as *const u8, cp as *const u8, N as u64, core::ptr::null(), 0);
        // (a failed call never comes back here: the runtime ends the instruction with the callee's error)
        if rc != 0 { return Err(Fail::new(K_SIZE, Z_PUMP)); }
        Ok(())
    }

    /// INIT: [op, bump, admin 32, lamports u64]; accounts payer (s,w), list (w), upgrade authority (s), programdata, system program
    fn init_ix(acc: &[Av], ix: &[u8], pid: &[u8; 32]) -> Result<(), Fail> {
        if acc.len() != 5 { return Err(adm(M_COUNT)); }
        if ix.len() != 42 { return Err(adm(M_DATA)); }
        let (payer, list, ua, pd, sy) = match acc { [a, b, c, d, e] => (*a, *b, *c, *d, *e), _ => return Err(adm(M_COUNT)) };
        let bump = *ix.get(1).ok_or(adm(M_DATA))?;
        let admin = key_at(ix, 2).ok_or(adm(M_DATA))?;
        let lamports = u64_at(ix, 34).ok_or(adm(M_DATA))?;
        if !payer.signer || !payer.writable || !ua.signer || !list.writable { return Err(adm(M_SIGNER)); }
        if *sy.key() != SYSTEM { return Err(adm(M_SYSTEM)); }
        if admin.iter().all(|b| *b == 0) { return Err(adm(M_ZERO)); }
        // the programdata account: the loader's PDA of this program, holding the upgrade authority that signed
        if *pd.owner() != LOADER_V3 { return Err(adm(M_PROGDATA)); }
        let mut want = [0u8; 32];
        let mut pb = 0u8;
        let seeds: [[u64; 2]; 1] = [[pid.as_ptr() as u64, 32]];
        let rc = unsafe { sys::sol_try_find_program_address(seeds.as_ptr() as *const u8, 1, LOADER_V3.as_ptr(), want.as_mut_ptr(), &mut pb as *mut u8) };
        if rc != 0 || want != *pd.key() { return Err(adm(M_PROGDATA)); }
        if programdata_authority(pd.data()) != Some(*ua.key()) { return Err(adm(M_NOT_AUTHORITY)); }
        if !pda_is(list.key(), bump, pid) { return Err(adm(M_LIST_ADDR)); }
        if *list.owner() != SYSTEM || list.len() != 0 { return Err(adm(M_LIST_STATE)); }
        // fund (a pre-funded PDA only gets the rest), allocate, assign: the PDA signs the last two
        let have = unsafe { *list.lamports };
        if have < lamports {
            let mut d = [0u8; 12];
            d[0] = 2;
            for (x, y) in d.iter_mut().skip(4).zip((lamports - have).to_le_bytes().iter()) { *x = *y; }
            sys_call(&sy, &[(&payer, true, true), (&list, true, false)], &d, &[&payer, &list, &sy], None)?;
        }
        let mut d = [0u8; 12];
        d[0] = 8;
        for (x, y) in d.iter_mut().skip(4).zip((AL_LEN as u64).to_le_bytes().iter()) { *x = *y; }
        sys_call(&sy, &[(&list, true, true)], &d, &[&list, &sy], Some(bump))?;
        let mut d = [0u8; 36];
        d[0] = 1;
        for (x, y) in d.iter_mut().skip(4).zip(pid.iter()) { *x = *y; }
        sys_call(&sy, &[(&list, true, true)], &d, &[&list, &sy], Some(bump))?;
        if *list.owner() != *pid || list.len() != AL_LEN { return Err(adm(M_CPI)); }
        al_init(list.data_mut(), &admin, bump).map_err(adm)
    }

    /// ADD / REMOVE / ADMIN: [op, key 32]; accounts admin (s), list (w)
    fn edit_ix(acc: &[Av], ix: &[u8], pid: &[u8; 32]) -> Result<(), Fail> {
        let (admin, list) = match acc { [a, b] => (*a, *b), _ => return Err(adm(M_COUNT)) };
        if ix.len() != 33 { return Err(adm(M_DATA)); }
        if !admin.signer { return Err(adm(M_SIGNER)); }
        if *list.owner() != *pid || list.len() != AL_LEN || !list.writable { return Err(adm(M_LIST_STATE)); }
        if !pda_is(list.key(), list.data().get(32).copied().unwrap_or(0), pid) { return Err(adm(M_LIST_ADDR)); }
        let key = key_at(ix, 1).ok_or(adm(M_DATA))?;
        let op = ix.first().copied().unwrap_or(0);
        al_edit(list.data_mut(), op, admin.key(), &key).map_err(adm)
    }
}
