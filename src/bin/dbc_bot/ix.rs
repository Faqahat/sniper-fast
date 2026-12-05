//! DBC instructions and events: discriminators, decoders (creations, swaps, config creations, the self-CPI events) and the
//! swap instruction builder. Account orders are the program's Anchor structs (`ix_swap.rs`, `ix_initialize_virtual_pool_*.rs`
//! @4d8f638), checked against the recorded tape in the tests.
use arbx::pda::{ata, find_program_address, ATA_PROGRAM, TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::{pk, Pk, Tx};
use rustc_hash::FxHashMap;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

pub static DBC: LazyLock<Pk> = LazyLock::new(|| pk("dbcij3LWUppWqq96dh6gJWwBifmcGfLSB5D4DuSMaqN"));
pub static WSOL: LazyLock<Pk> = LazyLock::new(|| pk("So11111111111111111111111111111111111111112"));
pub static SYSVAR_INSTRUCTIONS: LazyLock<Pk> = LazyLock::new(|| pk("Sysvar1nstructions1111111111111111111111111"));
pub static POOL_AUTHORITY: LazyLock<Pk> = LazyLock::new(|| find_program_address(&[b"pool_authority"], &DBC).0);
pub static EVENT_AUTHORITY: LazyLock<Pk> = LazyLock::new(|| find_program_address(&[b"__event_authority"], &DBC).0);
pub const SYSTEM: Pk = [0u8; 32];
/// the tag every Anchor self-CPI event starts with
pub const EVENT_CPI_TAG: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];

pub fn disc(kind: &str, name: &str) -> [u8; 8] {
    let h: [u8; 32] = Sha256::digest(format!("{kind}:{name}").as_bytes()).into();
    h[..8].try_into().unwrap()
}

pub const IX_NAMES: [&str; 40] = ["swap", "swap2", "swap2_with_transfer_hook", "initialize_virtual_pool_with_spl_token",
    "initialize_virtual_pool_with_token2022", "initialize_virtual_pool_with_token2022_transfer_hook", "create_config", "create_config2",
    "create_config_with_transfer_hook", "create_config2_with_transfer_hook", "claim_trading_fee", "claim_trading_fee2", "claim_creator_trading_fee",
    "claim_creator_trading_fee2", "claim_protocol_fee2", "claim_protocol_fee", "zap_protocol_fee", "migration_damm_v2", "migrate_meteora_damm",
    "migration_damm_v2_create_metadata", "migration_meteora_damm_create_metadata", "create_locker", "partner_withdraw_surplus",
    "creator_withdraw_surplus", "protocol_withdraw_surplus", "withdraw_leftover", "withdraw_migration_fee", "transfer_pool_creator",
    "create_virtual_pool_metadata", "create_partner_metadata", "claim_partner_pool_creation_fee", "claim_protocol_pool_creation_fee",
    "migrate_meteora_damm_lock_lp_token", "migrate_meteora_damm_claim_lp_token", "create_operator_account", "close_operator_account",
    "claim_legacy_pool_creation_fee", "revoke_transfer_hook", "create_token_badge", "close_token_badge"];

static IX: LazyLock<FxHashMap<[u8; 8], &'static str>> = LazyLock::new(|| IX_NAMES.iter().map(|n| (disc("global", n), *n)).collect());
static EV_SWAP2: LazyLock<[[u8; 8]; 2]> = LazyLock::new(|| [disc("event", "EvtSwap2"), disc("event", "EvtSwap2WithTransferHook")]);
static EV_INIT: LazyLock<[[u8; 8]; 2]> = LazyLock::new(|| [disc("event", "EvtInitializePool"), disc("event", "EvtInitializePoolWithTransferHook")]);
static EV_COMPLETE: LazyLock<[[u8; 8]; 2]> = LazyLock::new(|| [disc("event", "EvtCurveComplete"), disc("event", "EvtCurveCompleteWithTransferHook")]);

/// the instruction's name, if its data starts with a DBC discriminator
pub fn ix_name(data: &[u8]) -> Option<&'static str> { IX.get(data.get(..8)?).copied() }

#[derive(Debug, Clone, PartialEq)]
pub struct Init {
    pub name: &'static str,
    pub token2022: bool,
    pub hook: bool,
    pub config: Pk,
    pub pool_authority: Pk,
    pub creator: Pk,
    pub base_mint: Pk,
    pub quote_mint: Pk,
    pub pool: Pk,
    pub base_vault: Pk,
    pub quote_vault: Pk,
    pub payer: Pk,
    pub token_quote_program: Pk,
    pub token_program: Pk,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Swap {
    pub name: &'static str,
    /// the instruction's accounts in order (15 fixed, then the remaining accounts)
    pub accs: Vec<Pk>,
    pub a0: u64,
    pub a1: u64,
    /// 0 exact in, 1 partial fill, 2 exact out (`swap` is always exact in)
    pub mode: u8,
}

impl Swap {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn config(&self) -> &Pk { &self.accs[1] }
    pub fn pool(&self) -> &Pk { &self.accs[2] }
    pub fn in_acc(&self) -> &Pk { &self.accs[3] }
    pub fn out_acc(&self) -> &Pk { &self.accs[4] }
    pub fn base_mint(&self) -> &Pk { &self.accs[7] }
    pub fn quote_mint(&self) -> &Pk { &self.accs[8] }
    pub fn user(&self) -> &Pk { &self.accs[9] }
    pub fn base_program(&self) -> &Pk { &self.accs[10] }
    pub fn quote_program(&self) -> &Pk { &self.accs[11] }
    pub fn referral(&self) -> Option<&Pk> { (self.accs[12] != *DBC).then_some(&self.accs[12]) }
    pub fn has_sysvar(&self) -> bool { self.accs[15..].contains(&*SYSVAR_INSTRUCTIONS) }
    /// Some(true) a buy (quote in), Some(false) a sell, None when the token accounts are not the user's ATAs
    pub fn guess_buy(&self) -> Option<bool> {
        let (u, b, q) = (self.user(), self.base_mint(), self.quote_mint());
        let ata_q = ata(u, q, self.quote_program());
        if *self.in_acc() == ata_q { return Some(true); }
        if *self.out_acc() == ata_q { return Some(false); }
        let ata_b = ata(u, b, self.base_program());
        if *self.out_acc() == ata_b { return Some(true); }
        if *self.in_acc() == ata_b { return Some(false); }
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateConfig { pub name: &'static str, pub config: Pk, pub fee_claimer: Pk, pub leftover_receiver: Pk, pub quote_mint: Pk, pub payer: Pk }

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Init(Init),
    Swap(Swap),
    CreateConfig(CreateConfig),
    /// any other DBC instruction (its name; "?" for an unknown discriminator)
    Other(&'static str),
    /// a DBC instruction whose accounts sit in a lookup table we could not resolve
    Unresolved(&'static str),
}

/// account `i` of the transaction's full list (static, then loaded writable, then loaded readonly)
pub fn key_at(tx: &Tx, i: u8) -> Option<Pk> {
    let i = i as usize;
    if i < tx.keys.len() { return Some(tx.keys[i]); }
    let (w, r) = tx.loaded.as_ref()?;
    let j = i - tx.keys.len();
    if j < w.len() { Some(w[j]) } else { r.get(j - w.len()).copied() }
}

/// does the transaction name the DBC program (static keys, or the addresses the feed already loaded)
pub fn names_dbc(tx: &Tx) -> bool {
    tx.keys.iter().any(|k| *k == *DBC) || tx.loaded.as_ref().is_some_and(|(w, r)| w.iter().chain(r.iter()).any(|k| *k == *DBC))
}

/// Decode one DBC instruction from its resolved accounts and data
pub fn decode_ix(accs: &[Pk], data: &[u8]) -> Option<Item> {
    let name = match ix_name(data) { Some(n) => n, None => return (!is_event(data)).then_some(Item::Other("?")) };
    Some(match name {
        "initialize_virtual_pool_with_spl_token" if accs.len() >= 16 => Item::Init(Init { name, token2022: false, hook: false, config: accs[0], pool_authority: accs[1],
            creator: accs[2], base_mint: accs[3], quote_mint: accs[4], pool: accs[5], base_vault: accs[6], quote_vault: accs[7], payer: accs[10], token_quote_program: accs[11],
            token_program: accs[12] }),
        "initialize_virtual_pool_with_token2022" | "initialize_virtual_pool_with_token2022_transfer_hook" if accs.len() >= 14 => Item::Init(Init { name, token2022: true,
            hook: name.ends_with("hook"), config: accs[0], pool_authority: accs[1], creator: accs[2], base_mint: accs[3], quote_mint: accs[4], pool: accs[5], base_vault: accs[6],
            quote_vault: accs[7], payer: accs[8], token_quote_program: accs[9], token_program: accs[10] }),
        "swap" if accs.len() >= 15 && data.len() >= 24 => Item::Swap(Swap { name, accs: accs.to_vec(), a0: le64(data, 8), a1: le64(data, 16), mode: 0 }),
        "swap2" | "swap2_with_transfer_hook" if accs.len() >= 15 && data.len() >= 25 => Item::Swap(Swap { name, accs: accs.to_vec(), a0: le64(data, 8), a1: le64(data, 16), mode: data[24] }),
        "create_config" | "create_config2" | "create_config_with_transfer_hook" | "create_config2_with_transfer_hook" if accs.len() >= 5 =>
            Item::CreateConfig(CreateConfig { name, config: accs[0], fee_claimer: accs[1], leftover_receiver: accs[2], quote_mint: accs[3], payer: accs[4] }),
        "swap" | "swap2" | "swap2_with_transfer_hook" | "initialize_virtual_pool_with_spl_token" | "initialize_virtual_pool_with_token2022"
            | "initialize_virtual_pool_with_token2022_transfer_hook" | "create_config" | "create_config2" | "create_config_with_transfer_hook"
            | "create_config2_with_transfer_hook" => Item::Unresolved(name),
        _ => Item::Other(name),
    })
}

fn le64(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn le128(b: &[u8], o: usize) -> u128 { u128::from_le_bytes(b[o..o + 16].try_into().unwrap()) }
fn is_event(data: &[u8]) -> bool { data.len() >= 16 && data[..8] == EVENT_CPI_TAG }

/// The transaction's top-level DBC instructions, in order, with the index of each in the transaction
pub fn top_level(tx: &Tx) -> Vec<(usize, Item)> {
    let mut out = Vec::new();
    for (i, ix) in tx.ixs.iter().enumerate() {
        if key_at(tx, ix.program) != Some(*DBC) { continue; }
        let accs: Option<Vec<Pk>> = ix.accounts.iter().map(|a| key_at(tx, *a)).collect();
        match accs {
            Some(a) => { if let Some(it) = decode_ix(&a, &ix.data) { out.push((i, it)); } }
            None => out.push((i, Item::Unresolved(ix_name(&ix.data).unwrap_or("?")))),
        }
    }
    out
}

// ---------------------------------------------------------------- events (executed feeds)

#[derive(Debug, Clone, PartialEq)]
pub struct EvSwap {
    pub pool: Pk,
    pub config: Pk,
    /// 1 quote to base (a buy), 0 base to quote
    pub dir: u8,
    pub has_referral: bool,
    pub a0: u64,
    pub a1: u64,
    pub mode: u8,
    pub in_incl: u64,
    pub in_excl: u64,
    pub left: u64,
    pub out: u64,
    pub next_sqrt: u128,
    pub trading_fee: u64,
    pub protocol_fee: u64,
    pub referral_fee: u64,
    pub quote_reserve: u64,
    pub mig_thr: u64,
    pub ts: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Swap(EvSwap),
    Init { pool: Pk, config: Pk, creator: Pk, base_mint: Pk, pool_type: u8, activation_point: u64 },
    Complete { pool: Pk, config: Pk, base_reserve: u64, quote_reserve: u64 },
}

/// Decode a self-CPI event (inner instruction data: tag, event discriminator, borsh); None for the ones not used here
pub fn decode_event(data: &[u8]) -> Option<Event> {
    if !is_event(data) { return None; }
    let d: [u8; 8] = data[8..16].try_into().ok()?;
    let b = &data[16..];
    let pk_at = |o: usize| -> Option<Pk> { b.get(o..o + 32)?.try_into().ok() };
    if EV_SWAP2.contains(&d) {
        if b.len() < 83 + 32 + 16 + 48 { return None; }
        return Some(Event::Swap(EvSwap { pool: pk_at(0)?, config: pk_at(32)?, dir: b[64], has_referral: b[65] != 0, a0: le64(b, 66), a1: le64(b, 74), mode: b[82],
            in_incl: le64(b, 83), in_excl: le64(b, 91), left: le64(b, 99), out: le64(b, 107), next_sqrt: le128(b, 115), trading_fee: le64(b, 131), protocol_fee: le64(b, 139),
            referral_fee: le64(b, 147), quote_reserve: le64(b, 155), mig_thr: le64(b, 163), ts: le64(b, 171) }));
    }
    if EV_INIT.contains(&d) {
        if b.len() < 137 { return None; }
        return Some(Event::Init { pool: pk_at(0)?, config: pk_at(32)?, creator: pk_at(64)?, base_mint: pk_at(96)?, pool_type: b[128], activation_point: le64(b, 129) });
    }
    if EV_COMPLETE.contains(&d) {
        if b.len() < 80 { return None; }
        return Some(Event::Complete { pool: pk_at(0)?, config: pk_at(32)?, base_reserve: le64(b, 64), quote_reserve: le64(b, 72) });
    }
    None
}

// ---------------------------------------------------------------- addresses

/// the pool address of (config, base mint, quote mint): seeds "pool", config, the larger mint, the smaller mint
pub fn pool_pda(config: &Pk, base_mint: &Pk, quote_mint: &Pk) -> Pk {
    let (hi, lo) = if base_mint > quote_mint { (base_mint, quote_mint) } else { (quote_mint, base_mint) };
    find_program_address(&[b"pool", config, hi, lo], &DBC).0
}
/// a pool's vault for `mint`: seeds "token_vault", mint, pool
pub fn vault_pda(mint: &Pk, pool: &Pk) -> Pk { find_program_address(&[b"token_vault", mint, pool], &DBC).0 }

// ---------------------------------------------------------------- building

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta { pub key: Pk, pub signer: bool, pub writable: bool }
impl Meta {
    pub fn ro(key: Pk) -> Meta { Meta { key, signer: false, writable: false } }
    pub fn rw(key: Pk) -> Meta { Meta { key, signer: false, writable: true } }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction { pub program: Pk, pub accounts: Vec<Meta>, pub data: Vec<u8> }

/// Everything a DBC swap instruction names besides the amounts
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapAccounts {
    pub config: Pk,
    pub pool: Pk,
    pub input_token_account: Pk,
    pub output_token_account: Pk,
    pub base_vault: Pk,
    pub quote_vault: Pk,
    pub base_mint: Pk,
    pub quote_mint: Pk,
    pub payer: Pk,
    pub token_base_program: Pk,
    pub token_quote_program: Pk,
    /// the referral token account, None for none (the program id is passed in its place)
    pub referral: Option<Pk>,
    /// pass the instructions sysvar as a remaining account (needed while a rate limiter applies, and for the creation
    /// transaction's own min-fee swap)
    pub sysvar: bool,
}

impl SwapAccounts {
    /// The accounts of a swap by `payer` on the pool of (config, base mint, quote mint), token accounts = the payer's ATAs
    pub fn derive(config: &Pk, base_mint: &Pk, quote_mint: &Pk, base_program: &Pk, quote_program: &Pk, payer: &Pk, buy: bool, sysvar: bool) -> SwapAccounts {
        let pool = pool_pda(config, base_mint, quote_mint);
        let (ata_base, ata_quote) = (ata(payer, base_mint, base_program), ata(payer, quote_mint, quote_program));
        let (input, output) = if buy { (ata_quote, ata_base) } else { (ata_base, ata_quote) };
        SwapAccounts { config: *config, pool, input_token_account: input, output_token_account: output, base_vault: vault_pda(base_mint, &pool),
            quote_vault: vault_pda(quote_mint, &pool), base_mint: *base_mint, quote_mint: *quote_mint, payer: *payer, token_base_program: *base_program,
            token_quote_program: *quote_program, referral: None, sysvar }
    }

    /// the 15 fixed account metas (and the sysvar), in the program's order
    pub fn metas(&self) -> Vec<Meta> {
        let mut m = vec![Meta::ro(*POOL_AUTHORITY), Meta::ro(self.config), Meta::rw(self.pool), Meta::rw(self.input_token_account), Meta::rw(self.output_token_account),
            Meta::rw(self.base_vault), Meta::rw(self.quote_vault), Meta::ro(self.base_mint), Meta::ro(self.quote_mint), Meta { key: self.payer, signer: true, writable: false },
            Meta::ro(self.token_base_program), Meta::ro(self.token_quote_program),
            match self.referral { Some(r) => Meta::rw(r), None => Meta::ro(*DBC) }, Meta::ro(*EVENT_AUTHORITY), Meta::ro(*DBC)];
        if self.sysvar { m.push(Meta::ro(*SYSVAR_INSTRUCTIONS)); }
        m
    }
}

/// `swap2` (amount_0, amount_1, swap_mode): mode 0 exact in with a minimum out, 1 partial fill, 2 exact out
pub fn swap2_ix(a: &SwapAccounts, amount_0: u64, amount_1: u64, mode: u8) -> Instruction {
    let mut data = Vec::with_capacity(25);
    data.extend_from_slice(&disc("global", "swap2"));
    data.extend_from_slice(&amount_0.to_le_bytes());
    data.extend_from_slice(&amount_1.to_le_bytes());
    data.push(mode);
    Instruction { program: *DBC, accounts: a.metas(), data }
}

/// the older `swap` (amount_in, minimum_amount_out): exact in (the plans use `swap2`; kept for the builder test)
#[cfg_attr(not(test), allow(dead_code))]
pub fn swap_ix(a: &SwapAccounts, amount_in: u64, min_out: u64) -> Instruction {
    let mut data = Vec::with_capacity(24);
    data.extend_from_slice(&disc("global", "swap"));
    data.extend_from_slice(&amount_in.to_le_bytes());
    data.extend_from_slice(&min_out.to_le_bytes());
    Instruction { program: *DBC, accounts: a.metas(), data }
}

pub static COMPUTE_BUDGET: LazyLock<Pk> = LazyLock::new(|| arbx::tx::COMPUTE_BUDGET);

pub fn cu_limit_ix(units: u32) -> Instruction {
    let mut data = vec![2u8];
    data.extend_from_slice(&units.to_le_bytes());
    Instruction { program: *COMPUTE_BUDGET, accounts: vec![], data }
}
pub fn cu_price_ix(micro_lamports: u64) -> Instruction {
    let mut data = vec![3u8];
    data.extend_from_slice(&micro_lamports.to_le_bytes());
    Instruction { program: *COMPUTE_BUDGET, accounts: vec![], data }
}
/// AssociatedTokenAccount CreateIdempotent (payer, ata, owner, mint, system program, token program)
pub fn ata_create_idempotent_ix(payer: &Pk, owner: &Pk, mint: &Pk, token_program: &Pk) -> Instruction {
    Instruction { program: *ATA_PROGRAM, accounts: vec![Meta { key: *payer, signer: true, writable: true }, Meta::rw(ata(owner, mint, token_program)), Meta::ro(*owner),
        Meta::ro(*mint), Meta::ro(SYSTEM), Meta::ro(*token_program)], data: vec![1] }
}
/// System transfer
pub fn transfer_ix(from: &Pk, to: &Pk, lamports: u64) -> Instruction {
    let mut data = 2u32.to_le_bytes().to_vec();
    data.extend_from_slice(&lamports.to_le_bytes());
    Instruction { program: SYSTEM, accounts: vec![Meta { key: *from, signer: true, writable: true }, Meta::rw(*to)], data }
}
/// Token SyncNative (after lamports were moved into a wrapped-SOL account)
pub fn sync_native_ix(account: &Pk) -> Instruction { Instruction { program: *TOKEN_PROGRAM, accounts: vec![Meta::rw(*account)], data: vec![17] } }
/// Token / Token-2022 CloseAccount (account, destination, owner)
pub fn close_account_ix(token_program: &Pk, account: &Pk, dest: &Pk, owner: &Pk) -> Instruction {
    Instruction { program: *token_program, accounts: vec![Meta::rw(*account), Meta::rw(*dest), Meta { key: *owner, signer: true, writable: false }], data: vec![9] }
}

pub fn token_program_of(token2022: bool) -> Pk { if token2022 { *TOKEN_2022 } else { *TOKEN_PROGRAM } }

pub fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
