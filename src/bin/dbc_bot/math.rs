//! Meteora DBC curve and fee math in integers, a port of the public program source (MeteoraAg/dynamic-bonding-curve @4d8f638:
//! `curve.rs`, `state/virtual_pool.rs`, `state/config.rs`, `base_fee/*`, `math/*`) with the program's own rounding. The study's
//! Python (`curve.py`, `feemodel.py`) is the float reference; tests compare this port with the recorded swap events (exact) and
//! with the Python numbers (relative 1e-4).
//!
//! Curve: up to 20 points `(sqrt_price, liquidity)`; segment i runs from point i-1's price (the start price for i = 0) to point
//! i's price with point i's liquidity. sqrt prices are Q64.64 (quote raw per base raw).
use crate::cfg::Cfg;
use arbx_sizing::u256::U256;

pub const FEE_DENOMINATOR: u64 = 1_000_000_000;
pub const MAX_FEE_NUMERATOR: u64 = 990_000_000;
pub const PROTOCOL_FEE_PERCENT: u64 = 20;
pub const HOST_FEE_PERCENT: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathErr {
    /// an operation the program itself would fail on (overflow, a price out of range)
    Overflow,
    /// exact-in asked for more than the curve has left (the program's InsufficientLiquidity)
    CurveEnd,
    /// a path this port does not cover (a partial fill that hits the curve end under a rate limiter)
    Unsupported,
    /// the config's fee schedule cannot be evaluated (point before activation, bad mode)
    Fee,
}

fn u64_of(x: U256) -> Result<u64, MathErr> { x.to_u128().and_then(|v| u64::try_from(v).ok()).ok_or(MathErr::Overflow) }
fn u128_of(x: U256) -> Result<u128, MathErr> { x.to_u128().ok_or(MathErr::Overflow) }

/// `L * (upper - lower) / (upper * lower)` (base amount between two prices)
pub fn delta_base_256(lower: u128, upper: u128, liq: u128, up: bool) -> Result<U256, MathErr> {
    let num = U256::mul128(liq, upper.checked_sub(lower).ok_or(MathErr::Overflow)?);
    let den = U256::mul128(lower, upper);
    if den.is_zero() { return Err(MathErr::Overflow); }
    num.div_round(den, up).ok_or(MathErr::Overflow)
}
pub fn delta_base(lower: u128, upper: u128, liq: u128, up: bool) -> Result<u64, MathErr> { u64_of(delta_base_256(lower, upper, liq, up)?) }

/// `L * (upper - lower) >> 128` (quote amount between two prices)
pub fn delta_quote_256(lower: u128, upper: u128, liq: u128, up: bool) -> Result<U256, MathErr> {
    let prod = U256::mul128(liq, upper.checked_sub(lower).ok_or(MathErr::Overflow)?);
    let q = prod.shr(128);
    if up && prod.low_bits_nonzero(128) { q.checked_add(U256::ONE).ok_or(MathErr::Overflow) } else { Ok(q) }
}
pub fn delta_quote(lower: u128, upper: u128, liq: u128, up: bool) -> Result<u64, MathErr> { u64_of(delta_quote_256(lower, upper, liq, up)?) }

/// `sqrtP + (amount << 128) / L`, rounded down (a quote amount in)
pub fn next_sqrt_from_quote_in(sqrt_price: u128, liq: u128, amount: u64) -> Result<u128, MathErr> {
    if liq == 0 { return Err(MathErr::Overflow); }
    let q = U256::from_u128(amount as u128).shl(128).ok_or(MathErr::Overflow)?.div_round(U256::from_u128(liq), false).ok_or(MathErr::Overflow)?;
    u128_of(U256::from_u128(sqrt_price).checked_add(q).ok_or(MathErr::Overflow)?)
}

/// `sqrtP * L / (L + amount * sqrtP)`, rounded up (a base amount in)
pub fn next_sqrt_from_base_in(sqrt_price: u128, liq: u128, amount: u64) -> Result<u128, MathErr> {
    if amount == 0 { return Ok(sqrt_price); }
    let product = U256::mul128(amount as u128, sqrt_price);
    let den = U256::from_u128(liq).checked_add(product).ok_or(MathErr::Overflow)?;
    let num = U256::mul128(liq, sqrt_price);
    u128_of(num.div_round(den, true).ok_or(MathErr::Overflow)?)
}

/// What the curve gives for an input: output, the price after, and the input that did not fit
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurveOut { pub out: u64, pub next_sqrt: u128, pub left: u64 }

/// quote in, base out (`calculate_quote_to_base_from_amount_in`; `stop` is the migration sqrt price)
pub fn quote_to_base(c: &Cfg, sqrt_price: u128, amount_in: u64, stop: u128) -> Result<CurveOut, MathErr> {
    let (mut out, mut cur, mut left) = (0u64, sqrt_price, amount_in);
    for p in c.curve.iter() {
        if p.0 == 0 || p.1 == 0 { break; }
        let reference = stop.min(p.0);
        if reference > cur {
            let max_in = delta_quote_256(cur, reference, p.1, true)?;
            if U256::from_u128(left as u128) < max_in {
                let next = next_sqrt_from_quote_in(cur, p.1, left)?;
                out = out.checked_add(delta_base(cur, next, p.1, false)?).ok_or(MathErr::Overflow)?;
                cur = next;
                left = 0;
                break;
            }
            out = out.checked_add(delta_base(cur, reference, p.1, false)?).ok_or(MathErr::Overflow)?;
            cur = reference;
            left = left.checked_sub(u64_of(max_in)?).ok_or(MathErr::Overflow)?;
            if reference == stop { break; }
        }
    }
    Ok(CurveOut { out, next_sqrt: cur, left })
}

/// base in, quote out (`calculate_base_to_quote_from_amount_in`)
pub fn base_to_quote(c: &Cfg, sqrt_price: u128, amount_in: u64) -> Result<CurveOut, MathErr> {
    let (mut out, mut cur, mut left) = (0u64, sqrt_price, amount_in);
    let n = c.curve.len();
    for i in (0..n.saturating_sub(1)).rev() {
        if c.curve[i].0 == 0 || c.curve[i].1 == 0 { continue; }
        if c.curve[i].0 < cur {
            let liq = c.curve[i + 1].1;
            let max_in = delta_base_256(c.curve[i].0, cur, liq, true)?;
            if U256::from_u128(left as u128) < max_in {
                let next = next_sqrt_from_base_in(cur, liq, left)?;
                out = out.checked_add(delta_quote(next, cur, liq, false)?).ok_or(MathErr::Overflow)?;
                cur = next;
                left = 0;
                break;
            }
            let next = c.curve[i].0;
            out = out.checked_add(delta_quote(next, cur, liq, false)?).ok_or(MathErr::Overflow)?;
            cur = next;
            left = left.checked_sub(u64_of(max_in)?).ok_or(MathErr::Overflow)?;
        }
    }
    if left != 0 {
        let liq = c.curve[0].1;
        if liq == 0 { return Err(MathErr::Overflow); }
        let mut next = next_sqrt_from_base_in(cur, liq, left)?;
        if next < c.sqrt_start_price {
            next = c.sqrt_start_price;
            let used = delta_base(next, cur, liq, true)?;
            left = left.checked_sub(used).ok_or(MathErr::Overflow)?;
        } else {
            left = 0;
        }
        out = out.checked_add(delta_quote(next, cur, liq, false)?).ok_or(MathErr::Overflow)?;
        cur = next;
    }
    Ok(CurveOut { out, next_sqrt: cur, left })
}

// ---------------------------------------------------------------- fees

fn mul_div_u64(x: u64, y: u64, d: u64, up: bool) -> Result<u64, MathErr> {
    if d == 0 { return Err(MathErr::Overflow); }
    let p = x as u128 * y as u128;
    let r = if up { (p + d as u128 - 1) / d as u128 } else { p / d as u128 };
    u64::try_from(r).map_err(|_| MathErr::Overflow)
}

/// Q64.64 `base^exp` as the program's `fee_math::pow` (19 exponent bits, the inversion trick)
fn pow_q64(base: u128, exp: u32) -> Option<u128> {
    const ONE: u128 = 1u128 << 64;
    if exp == 0 { return Some(ONE); }
    if exp >= 0x80000 { return None; }
    let (mut invert, mut squared, mut result) = (false, base, ONE);
    if squared >= result { squared = u128::MAX.checked_div(squared)?; invert = true; }
    for bit in 0..19 {
        if bit > 0 { squared = squared.checked_mul(squared)? >> 64; }
        if exp & (1 << bit) != 0 { result = result.checked_mul(squared)? >> 64; }
    }
    if result == 0 { return None; }
    if invert { result = u128::MAX.checked_div(result)?; }
    Some(result)
}

/// `cliff * (1 - reduction/10_000)^period` (`get_fee_in_period`)
fn fee_in_period(cliff: u64, reduction: u64, period: u16) -> Result<u64, MathErr> {
    let bps = (reduction as u128).checked_shl(64).ok_or(MathErr::Fee)? / 10_000;
    let base = (1u128 << 64).checked_sub(bps).ok_or(MathErr::Fee)?;
    let r = pow_q64(base, period as u32).ok_or(MathErr::Fee)?;
    u64::try_from(r.checked_mul(cliff as u128).ok_or(MathErr::Fee)? >> 64).map_err(|_| MathErr::Fee)
}

/// the fee scheduler at a period (modes 0 linear, 1 exponential)
fn scheduler_by_period(c: &Cfg, period: u64) -> Result<u64, MathErr> {
    let period = period.min(c.first_factor as u64);
    match c.base_fee_mode {
        0 => c.cliff_fee_num.checked_sub(c.third_factor.checked_mul(period).ok_or(MathErr::Fee)?).ok_or(MathErr::Fee),
        1 => fee_in_period(c.cliff_fee_num, c.third_factor, u16::try_from(period).map_err(|_| MathErr::Fee)?),
        _ => Err(MathErr::Fee),
    }
}

/// rate limiter (mode 2): first_factor = fee increment bps, second_factor = max duration, third_factor = reference amount
pub fn rate_limiter_applied(c: &Cfg, point: u64, activation: u64, buy: bool) -> bool {
    if c.base_fee_mode != 2 { return false; }
    if c.third_factor == 0 && c.second_factor == 0 && c.first_factor == 0 { return false; }
    if !buy { return false; }
    (point as u128) <= activation as u128 + c.second_factor as u128
}

/// `get_fee_numerator_from_included_fee_amount` of the rate limiter
fn rate_limiter_fee(c: &Cfg, input: u64) -> Result<u64, MathErr> {
    let (cliff, x0) = (c.cliff_fee_num as u128, c.third_factor as u128);
    if input as u128 <= x0 { return Ok(c.cliff_fee_num); }
    if x0 == 0 { return Err(MathErr::Fee); }
    let i = c.first_factor as u128 * FEE_DENOMINATOR as u128 / 10_000;
    if i == 0 { return Err(MathErr::Fee); }
    let max_index = (MAX_FEE_NUMERATOR as u128).checked_sub(cliff).ok_or(MathErr::Fee)? / i;
    let rest = input as u128 - x0;
    let (a, b) = (rest / x0, rest % x0);
    let ck = |x: Option<u128>| x.ok_or(MathErr::Overflow);
    let fee_num = if a < max_index {
        let n1 = ck(cliff.checked_add(ck(cliff.checked_mul(a))?).and_then(|v| v.checked_add(i.checked_mul(a)?.checked_mul(a + 1)? / 2)))?;
        let n2 = ck(cliff.checked_add(ck(i.checked_mul(a + 1))?))?;
        ck(ck(x0.checked_mul(n1))?.checked_add(ck(b.checked_mul(n2))?))?
    } else {
        let n1 = ck(cliff.checked_add(ck(cliff.checked_mul(max_index))?).and_then(|v| v.checked_add(i.checked_mul(max_index)?.checked_mul(max_index + 1)? / 2)))?;
        let left = ck(ck((a - max_index).checked_mul(x0))?.checked_add(b))?;
        ck(ck(x0.checked_mul(n1))?.checked_add(ck(left.checked_mul(MAX_FEE_NUMERATOR as u128))?))?
    };
    let fee = u64::try_from((fee_num + FEE_DENOMINATOR as u128 - 1) / FEE_DENOMINATOR as u128).map_err(|_| MathErr::Overflow)?;
    mul_div_u64(fee, FEE_DENOMINATOR, input, true)
}

/// base fee numerator for an input that includes the fee (`get_base_fee_numerator_from_included_fee_amount`)
pub fn base_fee_numerator(c: &Cfg, point: u64, activation: u64, buy: bool, included: u64) -> Result<u64, MathErr> {
    match c.base_fee_mode {
        0 | 1 => {
            if c.second_factor == 0 { return Ok(c.cliff_fee_num); }
            let period = point.checked_sub(activation).ok_or(MathErr::Fee)? / c.second_factor;
            scheduler_by_period(c, period)
        }
        2 => if rate_limiter_applied(c, point, activation, buy) { rate_limiter_fee(c, included) } else { Ok(c.cliff_fee_num) },
        _ => Err(MathErr::Fee),
    }
}

/// the lowest base fee of the schedule (the first-swap-min-fee rate)
pub fn min_base_fee_numerator(c: &Cfg) -> Result<u64, MathErr> {
    match c.base_fee_mode { 0 | 1 => scheduler_by_period(c, c.first_factor as u64), 2 => Ok(c.cliff_fee_num), _ => Err(MathErr::Fee) }
}

/// (amount without the fee, trading fee, protocol fee, referral fee) of `get_fee_on_amount`
fn fee_on_amount(fee_num: u64, amount: u64, has_referral: bool) -> Result<(u64, u64, u64, u64), MathErr> {
    let fee = mul_div_u64(amount, fee_num, FEE_DENOMINATOR, true)?;
    let excluded = amount.checked_sub(fee).ok_or(MathErr::Overflow)?;
    let (t, p, r) = split_fees(fee, has_referral);
    Ok((excluded, t, p, r))
}

fn split_fees(fee: u64, has_referral: bool) -> (u64, u64, u64) {
    let protocol = (fee as u128 * PROTOCOL_FEE_PERCENT as u128 / 100) as u64;
    let trading = fee - protocol;
    let referral = if has_referral { (protocol as u128 * HOST_FEE_PERCENT as u128 / 100) as u64 } else { 0 };
    (trading, protocol - referral, referral)
}

/// One swap's inputs besides the config
#[derive(Debug, Clone, Copy)]
pub struct SwapIn {
    /// the pool's sqrt price before the swap
    pub sqrt_price: u128,
    /// the pool's activation point and the current point (slots, or seconds for timestamp configs)
    pub activation: u64,
    pub point: u64,
    /// input after any Token-2022 transfer fee
    pub amount_in: u64,
    /// quote in, base out
    pub buy: bool,
    pub has_referral: bool,
    /// the creation transaction's own first swap under `enable_first_swap_with_min_fee`
    pub min_fee: bool,
    /// the dynamic (variable) fee numerator of this moment; 0 when the config has none
    pub var_fee: u128,
    /// partial fill (swap mode 1): stop at the curve end and take less input
    pub partial: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwapOut {
    pub in_incl: u64,
    pub in_excl: u64,
    pub left: u64,
    pub out: u64,
    pub next_sqrt: u128,
    pub trading_fee: u64,
    pub protocol_fee: u64,
    pub referral_fee: u64,
    pub fee_num: u64,
}

/// `get_swap_result_from_exact_input` / `get_swap_result_from_partial_input`
pub fn swap(c: &Cfg, s: &SwapIn) -> Result<SwapOut, MathErr> {
    let fee_num = if s.min_fee { min_base_fee_numerator(c)? } else {
        let base = base_fee_numerator(c, s.point, s.activation, s.buy, s.amount_in)? as u128;
        (s.var_fee + base).min(MAX_FEE_NUMERATOR as u128) as u64
    };
    let on_input = c.collect_fee_mode == 0 && s.buy;
    let (mut tf, mut pf, mut rf) = (0u64, 0u64, 0u64);
    let mut actual_in = if on_input {
        let (ex, t, p, r) = fee_on_amount(fee_num, s.amount_in, s.has_referral)?;
        (tf, pf, rf) = (t, p, r);
        ex
    } else { s.amount_in };
    let cv = if s.buy { quote_to_base(c, s.sqrt_price, actual_in, c.mig_sqrt_price)? } else { base_to_quote(c, s.sqrt_price, actual_in)? };
    let mut in_incl = s.amount_in;
    if cv.left != 0 {
        if !s.partial { return Err(MathErr::CurveEnd); }
        actual_in = actual_in.checked_sub(cv.left).ok_or(MathErr::Overflow)?;
        if on_input {
            // the fee for the smaller input (rate limiter: the program inverts its fee curve; not ported)
            let num = if s.min_fee { fee_num } else if c.base_fee_mode == 2 && rate_limiter_applied(c, s.point, s.activation, s.buy) { return Err(MathErr::Unsupported) } else { fee_num };
            let incl = mul_div_u64(actual_in, FEE_DENOMINATOR, FEE_DENOMINATOR.checked_sub(num).ok_or(MathErr::Fee)?, true)?;
            (tf, pf, rf) = split_fees(incl - actual_in, s.has_referral);
            in_incl = incl;
        } else {
            in_incl = actual_in;
        }
    }
    let out = if on_input { cv.out } else {
        let (ex, t, p, r) = fee_on_amount(fee_num, cv.out, s.has_referral)?;
        (tf, pf, rf) = (t, p, r);
        ex
    };
    Ok(SwapOut { in_incl, in_excl: actual_in, left: cv.left, out, next_sqrt: cv.next_sqrt, trading_fee: tf, protocol_fee: pf, referral_fee: rf, fee_num })
}

/// Token-2022 transfer fee of a transfer (`TransferFee::calculate_fee` with no cap): ceil(amount * bps / 10_000)
pub fn transfer_fee(amount: u64, bps: u16) -> u64 {
    if bps == 0 || amount == 0 { return 0; }
    ((amount as u128 * bps as u128 + 9_999) / 10_000) as u64
}

/// quote raw that the curve still takes before the migration threshold price, from `sqrt_price`
pub fn quote_room(c: &Cfg, sqrt_price: u128) -> Result<u64, MathErr> {
    let mut room = U256::ZERO;
    let mut cur = sqrt_price;
    for p in c.curve.iter() {
        if p.0 == 0 || p.1 == 0 { break; }
        let reference = c.mig_sqrt_price.min(p.0);
        if reference > cur {
            room = room.checked_add(delta_quote_256(cur, reference, p.1, true)?).ok_or(MathErr::Overflow)?;
            cur = reference;
            if reference == c.mig_sqrt_price { break; }
        }
    }
    Ok(room.to_u128().map(|v| v.min(u64::MAX as u128) as u64).unwrap_or(u64::MAX))
}
