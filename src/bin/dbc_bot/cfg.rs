//! PoolConfig account decoder (1,048 bytes, zero-copy layout of `state/config.rs` @4d8f638; the study's `cfg.py` is the
//! reference), the venue classes A / B / C exactly as the study's `t04_census.py`, and the study's universe + fixed filter R5
//! (`t22_snipe_select.py`). Everything here uses only the config account and the creation transaction.
use arbx::tx::Pk;
use serde::Deserialize;

pub const CONFIG_LEN: usize = 1048;
pub const CONFIG_HOOK_LEN: usize = 1128;

/// sha256("account:PoolConfig")[..8] and sha256("account:ConfigWithTransferHook")[..8]
pub fn account_disc(name: &str) -> [u8; 8] {
    use sha2::{Digest, Sha256};
    let h: [u8; 32] = Sha256::digest(format!("account:{name}").as_bytes()).into();
    h[..8].try_into().unwrap()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cfg {
    pub quote_mint: Pk,
    pub fee_claimer: Pk,
    pub leftover_receiver: Pk,
    pub cliff_fee_num: u64,
    /// scheduler: period frequency; rate limiter: max duration
    pub second_factor: u64,
    /// scheduler: reduction factor; rate limiter: reference amount
    pub third_factor: u64,
    /// scheduler: number of periods; rate limiter: fee increment bps
    pub first_factor: u16,
    /// 0 linear scheduler, 1 exponential scheduler, 2 rate limiter
    pub base_fee_mode: u8,
    pub dyn_init: u8,
    pub max_vol_acc: u32,
    pub var_fee_control: u32,
    pub bin_step: u16,
    pub transfer_fee_bps: u16,
    pub transfer_fee_flag: u8,
    /// 0 fee in the quote token, 1 fee in the output token
    pub collect_fee_mode: u8,
    pub migration_option: u8,
    /// 0 slots, 1 seconds
    pub activation_type: u8,
    pub token_decimal: u8,
    pub version: u8,
    /// 0 SPL token, 1 Token-2022
    pub token_type: u8,
    pub partner_perm_locked_liq_pct: u8,
    pub partner_liq_pct: u8,
    pub creator_perm_locked_liq_pct: u8,
    pub creator_liq_pct: u8,
    pub creator_trading_fee_pct: u8,
    pub migration_fee_pct: u8,
    pub swap_base_amount: u64,
    pub mig_quote_thr: u64,
    pub mig_base_thr: u64,
    pub mig_sqrt_price: u128,
    pub migrated_pool_fee_bps: u16,
    pub first_swap_min_fee: u8,
    pub pool_creation_fee: u64,
    pub sqrt_start_price: u128,
    /// all 20 points as stored (unused ones are zero)
    pub curve: Vec<(u128, u128)>,
    /// a ConfigWithTransferHook account (1,128 bytes)
    pub hook: bool,
}

fn u16_at(b: &[u8], o: usize) -> u16 { u16::from_le_bytes(b[o..o + 2].try_into().unwrap()) }
fn u32_at(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u64_at(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
fn u128_at(b: &[u8], o: usize) -> u128 { u128::from_le_bytes(b[o..o + 16].try_into().unwrap()) }
fn pk_at(b: &[u8], o: usize) -> Pk { b[o..o + 32].try_into().unwrap() }

/// Decode a PoolConfig account. Err: why it is not one (never a guess)
pub fn decode(b: &[u8]) -> Result<Cfg, &'static str> {
    let hook = match b.len() {
        CONFIG_LEN => false,
        CONFIG_HOOK_LEN => true,
        _ => return Err("config_len"),
    };
    let want = account_disc(if hook { "ConfigWithTransferHook" } else { "PoolConfig" });
    if b[..8] != want { return Err("config_disc"); }
    let curve: Vec<(u128, u128)> = (0..20).map(|i| (u128_at(b, 408 + 32 * i), u128_at(b, 424 + 32 * i))).collect();
    let c = Cfg {
        quote_mint: pk_at(b, 8), fee_claimer: pk_at(b, 40), leftover_receiver: pk_at(b, 72),
        cliff_fee_num: u64_at(b, 104), second_factor: u64_at(b, 112), third_factor: u64_at(b, 120), first_factor: u16_at(b, 128), base_fee_mode: b[130],
        dyn_init: b[136], max_vol_acc: u32_at(b, 144), var_fee_control: u32_at(b, 148), bin_step: u16_at(b, 152),
        transfer_fee_bps: u16_at(b, 216), transfer_fee_flag: b[220],
        collect_fee_mode: b[232], migration_option: b[233], activation_type: b[234], token_decimal: b[235], version: b[236], token_type: b[237],
        partner_perm_locked_liq_pct: b[239], partner_liq_pct: b[240], creator_perm_locked_liq_pct: b[241], creator_liq_pct: b[242],
        creator_trading_fee_pct: b[245], migration_fee_pct: b[247],
        swap_base_amount: u64_at(b, 256), mig_quote_thr: u64_at(b, 264), mig_base_thr: u64_at(b, 272), mig_sqrt_price: u128_at(b, 280),
        migrated_pool_fee_bps: u16_at(b, 362), first_swap_min_fee: b[365], pool_creation_fee: u64_at(b, 368),
        sqrt_start_price: u128_at(b, 392), curve, hook,
    };
    // sanity: values the program never stores (a different account with the same size would trip these)
    if c.base_fee_mode > 2 || c.collect_fee_mode > 1 || c.activation_type > 1 || c.token_type > 1 { return Err("config_enum"); }
    if c.sqrt_start_price == 0 || c.curve[0].0 == 0 || c.curve[0].1 == 0 { return Err("config_curve"); }
    Ok(c)
}

impl Cfg {
    /// the study's `fee0`: the starting base fee as a fraction
    pub fn fee0(&self) -> f64 { self.cliff_fee_num as f64 / 1e9 }
    /// the study's `fee0 == fee_end` (t04_census.py): the schedule never moves the fee. In the study's floats the two are equal
    /// exactly when the schedule's total reduction is zero (mode 2 and frequency 0 are flat by construction)
    pub fn fee_is_flat(&self) -> bool {
        if self.base_fee_mode == 2 || self.second_factor == 0 { return true; }
        match self.base_fee_mode {
            0 => self.third_factor.checked_mul(self.first_factor as u64) == Some(0),
            _ => self.third_factor == 0 || self.first_factor == 0,
        }
    }
    /// the study's `fee_end` as a fraction (for the journal; linear exact, exponential in floats as the study)
    pub fn fee_end(&self) -> f64 {
        if self.base_fee_mode == 2 || self.second_factor == 0 { return self.fee0(); }
        if self.base_fee_mode == 0 { return (self.cliff_fee_num as f64 - self.third_factor as f64 * self.first_factor as f64) / 1e9; }
        self.fee0() * (1.0 - self.third_factor as f64 / 10000.0).powi(self.first_factor as i32)
    }
    /// number of used curve points
    pub fn segs(&self) -> usize { self.curve.iter().take_while(|p| p.0 != 0).count() }
}

/// Thresholds of the class and filter decision: every one a config key (`[filter]`), defaults = the study's
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FilterCfg {
    /// the universe's quote mint (wrapped SOL)
    pub quote_mint: String,
    /// USDC mint (class thresholds of USDC configs are converted with `usdc_sol_price`)
    pub usdc_mint: String,
    /// the study's fixed SOL price in USD (t04_census.py SOLUSD)
    pub usdc_sol_price: f64,
    /// class A: migration threshold below this (SOL)
    pub class_a_max_thr_sol: f64,
    /// class B: flat fee at or below this fraction ...
    pub class_b_max_fee: f64,
    /// ... and a threshold below this (SOL) ...
    pub class_b_max_thr_sol: f64,
    /// ... or at least this percent of the migrated liquidity left free to creator + partner
    pub class_b_min_free_lp_pct: u32,
    /// universe: classes taken
    pub classes: Vec<String>,
    /// universe: the fee must not move (no decay)
    pub require_flat_fee: bool,
    /// universe: starting fee at or below this fraction
    pub max_flat_fee: f64,
    /// R5: mint address suffixes refused (Bags tokens)
    pub reject_mint_suffix: Vec<String>,
    /// R5: SPL token only (no Token-2022)
    pub require_spl_token: bool,
    /// R5: no dynamic fee
    pub reject_dynamic_fee: bool,
    /// R5: no Token-2022 transfer fee
    pub reject_transfer_fee: bool,
    /// NOT in the study's filter (default false): refuse a config with a buy-size rate limiter (base fee mode 2 with a non-zero
    /// limiter). The study counts such a fee as flat; while the limiter runs, a buy above its reference amount pays more
    pub reject_rate_limiter: bool,
    /// refuse a creation whose instruction was only seen executed (made by another program, CPI): we could not have acted
    pub reject_exec_only: bool,
}

impl Default for FilterCfg {
    fn default() -> Self {
        FilterCfg {
            quote_mint: "So11111111111111111111111111111111111111112".into(), usdc_mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
            usdc_sol_price: 55.4, class_a_max_thr_sol: 0.01, class_b_max_fee: 0.0101, class_b_max_thr_sol: 21.0, class_b_min_free_lp_pct: 50,
            classes: vec!["C".into()], require_flat_fee: true, max_flat_fee: 0.05, reject_mint_suffix: vec!["BAGS".into()], require_spl_token: true,
            reject_dynamic_fee: true, reject_transfer_fee: true, reject_rate_limiter: false, reject_exec_only: true,
        }
    }
}

/// The filter with its mints decoded
pub struct Filter { pub cfg: FilterCfg, pub quote: Pk, pub usdc: Pk }

impl Filter {
    pub fn new(cfg: FilterCfg) -> anyhow::Result<Filter> {
        let dec = |s: &str| -> anyhow::Result<Pk> {
            let v = bs58::decode(s).into_vec().map_err(|_| anyhow::anyhow!("[filter]: {s} is not base58"))?;
            Pk::try_from(v).map_err(|_| anyhow::anyhow!("[filter]: {s} is not a 32-byte key"))
        };
        Ok(Filter { quote: dec(&cfg.quote_mint)?, usdc: dec(&cfg.usdc_mint)?, cfg })
    }

    /// migration threshold in SOL as the study computes it (NaN quote mints count as 1e9)
    pub fn thr_sol(&self, c: &Cfg) -> f64 {
        if c.quote_mint == self.quote { c.mig_quote_thr as f64 * 1e-9 }
        else if c.quote_mint == self.usdc { c.mig_quote_thr as f64 * (1e-6 / self.cfg.usdc_sol_price) }
        else { 1e9 }
    }

    /// t04_census.py: A factory (threshold < 0.01 SOL), B self-filled farm (flat fee <= 1% and either threshold < 21 SOL or
    /// >= 50% of the migrated liquidity free to creator / partner), C real launch (everything else)
    pub fn class(&self, c: &Cfg) -> char {
        let thr = self.thr_sol(c);
        if thr < self.cfg.class_a_max_thr_sol { return 'A'; }
        let flat = c.fee0() <= self.cfg.class_b_max_fee && c.fee_is_flat();
        let free = c.creator_liq_pct as u32 + c.partner_liq_pct as u32 >= self.cfg.class_b_min_free_lp_pct;
        if flat && (thr < self.cfg.class_b_max_thr_sol || free) { 'B' } else { 'C' }
    }

    /// The decision from the config and the creation: (class, every failing reason; empty = pass)
    pub fn decide(&self, c: &Cfg, base_mint: &Pk, ix_token2022: bool) -> (char, Vec<&'static str>) {
        let mut why = Vec::new();
        let cls = self.class(c);
        if !self.cfg.classes.iter().any(|x| x.len() == 1 && x.starts_with(cls)) { why.push(match cls { 'A' => "class_A", 'B' => "class_B", _ => "class_C" }); }
        if c.quote_mint != self.quote { why.push("quote_not_sol"); }
        if self.cfg.require_flat_fee && !c.fee_is_flat() { why.push("fee_not_flat"); }
        if c.fee0() > self.cfg.max_flat_fee { why.push("fee_above_max"); }
        let mint = bs58::encode(base_mint).into_string();
        if self.cfg.reject_mint_suffix.iter().any(|s| !s.is_empty() && mint.ends_with(s.as_str())) { why.push("mint_suffix"); }
        if self.cfg.require_spl_token && (c.token_type != 0 || ix_token2022) { why.push("token2022"); }
        if self.cfg.reject_dynamic_fee && c.dyn_init != 0 { why.push("dynamic_fee"); }
        if self.cfg.reject_transfer_fee && c.transfer_fee_bps != 0 { why.push("transfer_fee"); }
        if self.cfg.reject_rate_limiter && c.base_fee_mode == 2 && (c.first_factor != 0 || c.second_factor != 0 || c.third_factor != 0) { why.push("rate_limiter"); }
        if c.hook { why.push("transfer_hook"); }
        if (c.token_type != 0) != ix_token2022 { why.push("token_type_mismatch"); }
        (cls, why)
    }
}
