//! The buy plan and the sell plan of one creation: the complete instruction list a real transaction would carry, with the
//! expected and minimum output from the ported curve and fee math. Nothing here signs or sends: a plan is data.
//!
//! THE SEAM (production enable later): `Order` is everything a sender needs, and `Lane::submit` is the one call the decision
//! path makes with it (`core.rs`, `on_creation`). dbc1 v0 ships only `LogLane` (returns `Logged`). A live lane would sign the
//! instruction lists with a wallet and hand them to the send paths; nothing else in the bot has to change.
use crate::cfg::Cfg;
use crate::ix::{self, Instruction, SwapAccounts};
use crate::math::{self, MathErr, SwapIn};
use arbx::pda::TOKEN_PROGRAM;
use arbx::tx::Pk;
use serde::Deserialize;
use serde_json::{json, Value};

/// `[plan]` config keys
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlanCfg {
    /// buy sizes in SOL (one buy plan and one sell plan per size)
    pub sizes_sol: Vec<f64>,
    /// the wallet's PUBLIC key the plans are built for (token accounts are its ATAs). No secret is ever read
    pub payer: Option<String>,
    /// minimum out = expected out less this many basis points
    pub buy_slippage_bps: u32,
    pub sell_slippage_bps: u32,
    /// the sell is planned this many slots after the creation
    pub sell_after_slots: u64,
    pub cu_limit_buy: u32,
    pub cu_limit_sell: u32,
    /// compute unit price, micro-lamports per CU
    pub cu_price_micro: u64,
    /// optional tip transfer appended to both plans (lamports; 0 = none) and its receiver
    pub tip_lamports: u64,
    pub tip_account: Option<String>,
    /// the sell also closes the emptied base token account (rent back)
    pub close_base_ata: bool,
    /// also build plans for creations that fail the filter (more self-checks; costs CPU only)
    pub plan_all: bool,
}

impl Default for PlanCfg {
    fn default() -> Self {
        PlanCfg { sizes_sol: vec![0.1, 0.3, 1.0], payer: None, buy_slippage_bps: 1500, sell_slippage_bps: 10_000, sell_after_slots: 75, cu_limit_buy: 250_000,
            cu_limit_sell: 200_000, cu_price_micro: 500_000, tip_lamports: 0, tip_account: None, close_base_ata: true, plan_all: false }
    }
}

/// `[plan]` with its keys decoded
pub struct Planner { pub cfg: PlanCfg, pub payer: Pk, pub tip_account: Option<Pk>, pub sizes: Vec<u64> }

impl Planner {
    pub fn new(cfg: PlanCfg) -> anyhow::Result<Planner> {
        let dec = |s: &str, what: &str| -> anyhow::Result<Pk> {
            let v = bs58::decode(s).into_vec().map_err(|_| anyhow::anyhow!("[plan] {what} is not base58"))?;
            Pk::try_from(v).map_err(|_| anyhow::anyhow!("[plan] {what} is not a 32-byte public key"))
        };
        let payer = match &cfg.payer { Some(s) => dec(s, "payer")?, None => [0xdb; 32] };
        let tip_account = match &cfg.tip_account { Some(s) => Some(dec(s, "tip_account")?), None => None };
        if cfg.tip_lamports > 0 && tip_account.is_none() { anyhow::bail!("[plan] tip_lamports is set but tip_account is not"); }
        if cfg.sizes_sol.is_empty() || cfg.sizes_sol.iter().any(|s| !(*s > 0.0 && *s <= 100.0)) { anyhow::bail!("[plan] sizes_sol must be between 0 and 100 SOL"); }
        if cfg.buy_slippage_bps > 10_000 || cfg.sell_slippage_bps > 10_000 { anyhow::bail!("[plan] slippage is in basis points (0..=10000)"); }
        let sizes = cfg.sizes_sol.iter().map(|s| (s * 1e9).round() as u64).collect();
        Ok(Planner { cfg, payer, tip_account, sizes })
    }
}

/// The pool as a plan sees it: its config, addresses and state after the creation transaction
#[derive(Debug, Clone)]
pub struct PoolView<'a> {
    pub cfg: &'a Cfg,
    pub config_key: Pk,
    pub base_mint: Pk,
    pub quote_mint: Pk,
    pub token2022: bool,
    pub token_quote_program: Pk,
    /// sqrt price after the creation transaction (the start price, or the price after the creation's own first swap)
    pub sqrt_price: u128,
    /// activation point and the point the buy is assumed to land at (slots, or seconds for timestamp configs)
    pub activation: u64,
    pub point: u64,
    /// activation points per slot (1 for slot configs; the measured slot length in seconds for timestamp configs)
    pub points_per_slot: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub buy: bool,
    pub size_lamports: u64,
    pub amount_in: u64,
    /// the input the pool actually takes (less than `amount_in` only for a partial fill at the curve's end)
    pub spent: u64,
    /// what the trader's token account receives (after a Token-2022 transfer fee, if any)
    pub expected_out: u64,
    pub min_out: u64,
    pub fee_num: u64,
    /// 0 exact in, 1 partial fill (the size does not fit before the curve ends)
    pub mode: u8,
    pub next_sqrt: u128,
    pub accounts: SwapAccounts,
    pub ixs: Vec<Instruction>,
    /// index of the DBC swap in `ixs`
    pub swap_index: usize,
    pub build_ns: u64,
}

/// One creation's complete order: what a sender would need
#[derive(Debug, Clone)]
pub struct Order {
    pub create_sig: [u8; 64],
    pub pool: Pk,
    pub create_slot: u64,
    pub t_decided: u64,
    pub buys: Vec<Plan>,
    pub sells: Vec<Plan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition { Logged }

/// Where an order goes. dbc1 v0: the log only
pub trait Lane {
    fn name(&self) -> &'static str;
    fn submit(&mut self, order: &Order) -> Disposition;
}

/// The log lane: counts what it was handed and does nothing else
#[derive(Default)]
pub struct LogLane { pub orders: u64, pub plans: u64, pub last: Option<([u8; 64], Pk, u64, u64)> }
impl Lane for LogLane {
    fn name(&self) -> &'static str { "log" }
    fn submit(&mut self, order: &Order) -> Disposition {
        self.orders += 1;
        self.plans += (order.buys.len() + order.sells.len()) as u64;
        self.last = Some((order.create_sig, order.pool, order.create_slot, order.t_decided));
        Disposition::Logged
    }
}

fn put_short(o: &mut Vec<u8>, mut n: usize) {
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 { o.push(b); return; }
        o.push(b | 0x80);
    }
}

/// An UNSIGNED legacy transaction of `ixs` paid by `payer`: one zeroed signature, then the message (accounts in Solana's
/// order: writable signers, readonly signers, writable others, readonly others). What a signer would sign is the message
/// (`.1` = its offset). Used by the simulation check (sigVerify off) and by the tests; a live lane would sign it.
pub fn compile_unsigned(payer: &Pk, ixs: &[Instruction], blockhash: &[u8; 32]) -> (Vec<u8>, usize) {
    // (key, signer, writable), the payer first
    let mut keys: Vec<(Pk, bool, bool)> = vec![(*payer, true, true)];
    let mut note = |k: &Pk, s: bool, w: bool| match keys.iter_mut().find(|x| x.0 == *k) { Some(x) => { x.1 |= s; x.2 |= w; } None => keys.push((*k, s, w)) };
    for i in ixs {
        for m in &i.accounts { note(&m.key, m.signer, m.writable); }
        note(&i.program, false, false);
    }
    let rank = |x: &(Pk, bool, bool)| match (x.1, x.2) { (true, true) => 0, (true, false) => 1, (false, true) => 2, (false, false) => 3 };
    let mut ordered = vec![keys[0]];
    for r in 0..4 { ordered.extend(keys[1..].iter().filter(|x| rank(x) == r)); }
    let n_signers = ordered.iter().filter(|x| x.1).count();
    let n_ro_signed = ordered.iter().filter(|x| x.1 && !x.2).count();
    let n_ro_unsigned = ordered.iter().filter(|x| !x.1 && !x.2).count();
    let idx = |k: &Pk| ordered.iter().position(|x| x.0 == *k).unwrap() as u8;
    let mut o = Vec::with_capacity(1232);
    put_short(&mut o, n_signers);
    o.resize(o.len() + 64 * n_signers, 0);
    let msg_at = o.len();
    o.extend([n_signers as u8, n_ro_signed as u8, n_ro_unsigned as u8]);
    put_short(&mut o, ordered.len());
    for k in &ordered { o.extend_from_slice(&k.0); }
    o.extend_from_slice(blockhash);
    put_short(&mut o, ixs.len());
    for i in ixs {
        o.push(idx(&i.program));
        put_short(&mut o, i.accounts.len());
        for m in &i.accounts { o.push(idx(&m.key)); }
        put_short(&mut o, i.data.len());
        o.extend_from_slice(&i.data);
    }
    (o, msg_at)
}

fn less_bps(x: u64, bps: u32) -> u64 { (x as u128 * (10_000 - bps.min(10_000)) as u128 / 10_000) as u64 }

impl Planner {
    fn tail(&self, ixs: &mut Vec<Instruction>) {
        if let (Some(t), true) = (self.tip_account, self.cfg.tip_lamports > 0) { ixs.push(ix::transfer_ix(&self.payer, &t, self.cfg.tip_lamports)); }
    }

    /// The buy of `size` lamports of quote on `p`
    pub fn buy(&self, p: &PoolView, size: u64) -> Result<Plan, MathErr> {
        let t0 = std::time::Instant::now();
        let c = p.cfg;
        let mut sin = SwapIn { sqrt_price: p.sqrt_price, activation: p.activation, point: p.point, amount_in: size, buy: true, has_referral: false, min_fee: false, var_fee: 0, partial: false };
        let (r, mode) = match math::swap(c, &sin) {
            Ok(r) => (r, 0u8),
            Err(MathErr::CurveEnd) => { sin.partial = true; (math::swap(c, &sin)?, 1u8) }
            Err(e) => return Err(e),
        };
        if r.out == 0 { return Err(MathErr::CurveEnd); }
        let tfee = if c.transfer_fee_flag == 1 || c.transfer_fee_bps > 0 { math::transfer_fee(r.out, c.transfer_fee_bps) } else { 0 };
        let expected = r.out - tfee;
        let min_out = less_bps(expected, self.cfg.buy_slippage_bps);
        let base_program = ix::token_program_of(p.token2022);
        let sysvar = math::rate_limiter_applied(c, p.point, p.activation, true);
        let acc = SwapAccounts::derive(&p.config_key, &p.base_mint, &p.quote_mint, &base_program, &p.token_quote_program, &self.payer, true, sysvar);
        let wsol = p.quote_mint == *ix::WSOL;
        let mut ixs = vec![ix::cu_limit_ix(self.cfg.cu_limit_buy), ix::cu_price_ix(self.cfg.cu_price_micro)];
        if wsol {
            // wrap: the payer's wrapped-SOL account is created if missing, funded and synced (as the recorded snipers do)
            ixs.push(ix::ata_create_idempotent_ix(&self.payer, &self.payer, &p.quote_mint, &p.token_quote_program));
            ixs.push(ix::transfer_ix(&self.payer, &acc.input_token_account, size));
            ixs.push(ix::sync_native_ix(&acc.input_token_account));
        }
        ixs.push(ix::ata_create_idempotent_ix(&self.payer, &self.payer, &p.base_mint, &base_program));
        let swap_index = ixs.len();
        ixs.push(ix::swap2_ix(&acc, size, min_out, mode));
        if wsol { ixs.push(ix::close_account_ix(&TOKEN_PROGRAM, &acc.input_token_account, &self.payer, &self.payer)); }
        self.tail(&mut ixs);
        Ok(Plan { buy: true, size_lamports: size, amount_in: size, spent: r.in_incl, expected_out: expected, min_out, fee_num: r.fee_num, mode, next_sqrt: r.next_sqrt, accounts: acc, ixs, swap_index,
            build_ns: t0.elapsed().as_nanos() as u64 })
    }

    /// The sell of what `buy` receives, `sell_after_slots` later, on the pool as the buy left it (nobody else trading: a plan
    /// template; a live sell would be re-priced from the pool's state at that moment)
    pub fn sell(&self, p: &PoolView, buy: &Plan) -> Result<Plan, MathErr> {
        let t0 = std::time::Instant::now();
        let c = p.cfg;
        let tokens = buy.expected_out;
        let has_tfee = c.transfer_fee_flag == 1 || c.transfer_fee_bps > 0;
        let into_pool = tokens - if has_tfee { math::transfer_fee(tokens, c.transfer_fee_bps) } else { 0 };
        let point = p.point + (self.cfg.sell_after_slots as f64 * p.points_per_slot).round() as u64;
        let sin = SwapIn { sqrt_price: buy.next_sqrt, activation: p.activation, point, amount_in: into_pool, buy: false, has_referral: false, min_fee: false, var_fee: 0, partial: false };
        let r = math::swap(c, &sin)?;
        let min_out = less_bps(r.out, self.cfg.sell_slippage_bps);
        let base_program = ix::token_program_of(p.token2022);
        let acc = SwapAccounts::derive(&p.config_key, &p.base_mint, &p.quote_mint, &base_program, &p.token_quote_program, &self.payer, false, false);
        let wsol = p.quote_mint == *ix::WSOL;
        let mut ixs = vec![ix::cu_limit_ix(self.cfg.cu_limit_sell), ix::cu_price_ix(self.cfg.cu_price_micro)];
        ixs.push(ix::ata_create_idempotent_ix(&self.payer, &self.payer, &p.quote_mint, &p.token_quote_program));
        let swap_index = ixs.len();
        ixs.push(ix::swap2_ix(&acc, tokens, min_out, 0));
        if wsol { ixs.push(ix::close_account_ix(&TOKEN_PROGRAM, &acc.output_token_account, &self.payer, &self.payer)); }
        if self.cfg.close_base_ata && !has_tfee { ixs.push(ix::close_account_ix(&base_program, &acc.input_token_account, &self.payer, &self.payer)); }
        self.tail(&mut ixs);
        Ok(Plan { buy: false, size_lamports: buy.size_lamports, amount_in: tokens, spent: tokens, expected_out: r.out, min_out, fee_num: r.fee_num, mode: 0, next_sqrt: r.next_sqrt, accounts: acc, ixs,
            swap_index, build_ns: t0.elapsed().as_nanos() as u64 })
    }
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

impl Plan {
    /// the journal form: amounts, and every instruction as program / data hex / accounts ("key", flags s = signer, w = writable)
    pub fn json(&self) -> Value {
        let ixs: Vec<Value> = self.ixs.iter().map(|i| json!({ "p": ix::b58(&i.program), "d": hex(&i.data),
            "a": i.accounts.iter().map(|m| json!([ix::b58(&m.key), format!("{}{}", if m.signer { "s" } else { "" }, if m.writable { "w" } else { "" })])).collect::<Vec<_>>() })).collect();
        json!({ "side": if self.buy { "buy" } else { "sell" }, "size_sol": self.size_lamports as f64 / 1e9, "amount_in": self.amount_in, "spent": self.spent, "expected_out": self.expected_out,
            "min_out": self.min_out, "fee_num": self.fee_num, "mode": self.mode, "next_sqrt": self.next_sqrt.to_string(), "swap_index": self.swap_index, "n_ix": self.ixs.len(),
            "build_ns": self.build_ns, "ixs": ixs })
    }
}

/// The plan's swap accounts against a real swap by someone else on the same pool: the 11 accounts that do not depend on the
/// trader must be equal, position by position. Returns (match, differences, the trader's token accounts are ATAs: in, out)
pub fn self_check(config: &Pk, base_mint: &Pk, quote_mint: &Pk, token2022: bool, token_quote_program: &Pk, theirs: &ix::Swap) -> (bool, Vec<String>, Option<bool>, Option<bool>) {
    let base_program = ix::token_program_of(token2022);
    let buy = theirs.guess_buy();
    let ours = SwapAccounts::derive(config, base_mint, quote_mint, &base_program, token_quote_program, theirs.user(), buy.unwrap_or(true), false).metas();
    const NAMES: [&str; 15] = ["pool_authority", "config", "pool", "input", "output", "base_vault", "quote_vault", "base_mint", "quote_mint", "payer", "token_base_program",
        "token_quote_program", "referral", "event_authority", "program"];
    let mut diffs = Vec::new();
    if theirs.accs.len() < 15 { return (false, vec!["short_account_list".into()], None, None); }
    for i in [0usize, 1, 2, 5, 6, 7, 8, 10, 11, 13, 14] {
        if ours[i].key != theirs.accs[i] { diffs.push(NAMES[i].to_string()); }
    }
    let (ata_in, ata_out) = match buy {
        Some(_) => (Some(ours[3].key == theirs.accs[3]), Some(ours[4].key == theirs.accs[4])),
        None => (None, None),
    };
    (diffs.is_empty(), diffs, ata_in, ata_out)
}
