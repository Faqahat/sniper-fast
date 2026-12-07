//! dip67 GRAD-DUMP (GD): buy the dip a fleet wallet (sssssDdM / ssssswdk) makes when it dumps its curve bag on the new PumpSwap pool
//! right after a graduation (owner OK 7 Dec 2026: "create a build log, live prepare for PumpSwap pool"). Spec:
//! ~/sniper-studies/sniper-sssss-1207/DESIGN.md (GD-R reactive = this build's live arm; GD-P predictive = log / paper only).
//!
//! This module is PURE (no I/O, no clock): the engine (src/bin/snipe_engine/gd67.rs) and the tape replay (src/bin/gd_replay.rs) feed
//! it the same inputs in the same order and get the same records. Parts:
//!   * PumpSwap's events (Anchor event CPI: BuyEvent / SellEvent / CreatePoolEvent), decoded from the inner instruction data (the
//!     collector's tape keeps the same bytes in "ev"). Layouts and field meanings MEASURED on landed mainnet txs (testdata/dip67).
//!   * the pool's price: (real quote reserve + V) x base reserve constant product, V the pool's virtual quote reserve (pool account
//!     @245, about 17.56 SOL on a fresh graduate, drifting by ~0.1%: read back from every event, `implied_vq`), the fees per side the
//!     event reports (lp + protocol + coin creator, 125 bps on fresh graduates). arbx-sizing's exact PumpSwap formulas.
//!   * the buy (`buy_exact_quote_in`) and sell (`sell`) instructions on a canonical pump pool, the account lists of real landed txs.
//!   * THE CORE: the fleet's curve bags (from the pump TradeEvents), the graduation watcher (CreatePool of a fleet-bag mint -> the
//!     pool, its first trade), the GD-R trigger (a fleet wallet's pool Sell <= max_ds slots after the pool's first trade, the bag sold
//!     >= 1 SOL; both wallets holding -> the later sell), GD-P's arm (log), the paper rows and the price marks.
use crate::build::{self, Ix, Meta};
use crate::pda;
use crate::tx::{pk, Pk};
use arbx_sizing::venue::pumpswap::{self as ps, PumpFees};
use rustc_hash::FxHashMap;
use std::sync::LazyLock;

pub static PUMPSWAP: LazyLock<Pk> = LazyLock::new(|| pk("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"));
pub static PUMP: LazyLock<Pk> = LazyLock::new(|| pk("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"));
pub static GLOBAL_CONFIG: LazyLock<Pk> = LazyLock::new(|| pk("ADyA8hdefvWN2dbGGWFotbzWxrAvLW83WG6QCVXvJKqw"));
pub static EVENT_AUTHORITY: LazyLock<Pk> = LazyLock::new(|| pk("GS4CU59F31iL7aR2Q8zVS8DRrcRnXX1yjQ66TqNVQnaR"));
pub static FEE_CONFIG: LazyLock<Pk> = LazyLock::new(|| pk("5PHirr8joyTMp9JMm6nW7hNDVyEYdkzDqazxPD7RaTjx"));
pub static FEE_PROGRAM: LazyLock<Pk> = LazyLock::new(|| pk("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ"));
pub static GLOBAL_VOLUME_ACC: LazyLock<Pk> = LazyLock::new(|| pk("C2aFPdENg4A2HQsmrd5rTw5TaYBX5Ku887cWjbFKtZpw"));
pub static WSOL: LazyLock<Pk> = LazyLock::new(|| pk("So11111111111111111111111111111111111111112"));
/// GlobalConfig's protocol fee recipients @57 and buyback recipients @643 (read 7 Dec 2026, slot 478,591,387; the engine re-reads the
/// account when GD goes on and uses what it reads; these are the fallback). The program takes any listed one
pub const PROTOCOL_FEE_RECIPIENTS: [&str; 8] = ["2aSWZ3QXsNLVVBr1UB1HxSw7sqMRR2pv2qa5ohsTi5Gp", "3Mqk6qHEj7r3TFNFYjCP85a5venbp2mefYQTSKVVchBC",
    "A3cm36KqisUXVTSRCK6VQ7kvXLene4gsbQedhcd5MujQ", "BWNNnhN6id5j71h5wfkzmXjnV2fgF9zA61FqGJJjnakw", "DrcDxWxLi3i7Yd7cTyCyd44DE7pwS9BvFxSsPx1c7XTv",
    "EAN7utdjyxhKVaqA69DRyxW5ffBhnidRZfifmfhwUgPm", "Eh7hTLi6iMbT55jAEYVgtN5QaSb6z9Ytzwxs2LGG5qg4", "Fso3Ggq2Um1pQT6Uzq8wDicgRh62vANYZUT8uqJd2fXh"];
pub const BUYBACK_RECIPIENTS: [&str; 8] = ["5YxQFdt3Tr9zJLvkFccqXVUwhdTWJQc1fFg2YPbxvxeD", "9M4giFFMxmFGXtc3feFzRai56WbBqehoSeRE5GK7gf7",
    "GXPFM2caqTtQYC2cJ5yJRi9VDkpsYZXzYdwYpGnLmtDL", "3BpXnfJaUTiwXnJNe7Ej1rcbzqTTQUvLShZaWazebsVR", "5cjcW9wExnJJiqgLjq7DEG75Pm6JBgE1hNv4B2vHXUW6",
    "EHAAiTxcdDwQ3U4bU6YcMsQGaekdzLS3B5SmYo46kJtL", "5eHhjP8JaYkz83CWwvGU2uMUXefd3AazWGx4gpcuEEYD", "A7hAgCzFw14fejgCp387JUJRMNyz4j89JKnhtKU8piqW"];
/// the fleet's two SOL-curve wallets (the spec's default `gd_wallets`)
pub const FLEET: [&str; 2] = ["sssssDdMNAWKingjpEojkTNdVuZrBe7FsJLaGtexe7d", "ssssswdk4RR8HqkE3uwUWzDbd6mXFTTPjcXBKNzQ57E"];
pub const DISC_BUY_EXACT_QUOTE_IN: [u8; 8] = [0xc6, 0x2e, 0x15, 0x52, 0xb4, 0xd9, 0xe8, 0x70];
pub const DISC_SELL: [u8; 8] = [0x33, 0xe6, 0x85, 0xa4, 0x01, 0x7f, 0x83, 0xad];
/// Anchor's event-CPI tag (the first 8 bytes of the self-CPI's data; the event follows)
pub const EV_CPI: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
pub const EV_BUY: [u8; 8] = [0x67, 0xf4, 0x52, 0x1f, 0x2c, 0xf5, 0x77, 0x77];
pub const EV_SELL: [u8; 8] = [0x3e, 0x2f, 0x37, 0x0a, 0xa5, 0x03, 0xdc, 0x2a];
pub const EV_CREATE_POOL: [u8; 8] = [0xb1, 0x31, 0x0c, 0xd2, 0xa0, 0x76, 0xa7, 0x74];
/// pump_amm's BuySlippageBelowMinBaseAmountOut: our price cap refused the buy (MEASURED: a failed real buy's log)
pub const ERR_BUY_CAP: u32 = 6040;
/// a fresh graduate's virtual quote reserve before any event says otherwise (MEASURED 17.558..17.585 SOL)
pub const DEFAULT_VQ: u64 = 17_560_000_000;
/// pump's standard curve completes here (793.1M real tokens out of 1073M virtual): virtual token reserves at completion
pub const CURVE_DONE_VTOK: u64 = 279_900_000_000_000;

fn u64_at(d: &[u8], o: usize) -> u64 { d.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).unwrap_or(0) }
fn pk_at(d: &[u8], o: usize) -> Pk { d.get(o..o + 32).map(|b| b.try_into().unwrap()).unwrap_or([0u8; 32]) }

// ---- events -----------------------------------------------------------------------------------------------------------------

/// A PumpSwap BuyEvent / SellEvent (offsets after the 8-byte event discriminator, MEASURED on landed txs):
/// @8 base amount (out / in), @16 the limit (max quote in / min quote out), @24 the user's base reserve before, @40 / @48 the pool's
/// base / quote vault amounts BEFORE the trade, @56 `quote`, @64 lp bps, @72 lp fee, @80 protocol bps, @88 protocol fee, @96 `quote_lp`
/// (the pool vault's quote change: in on a buy, out on a sell), @104 `user_quote`, @112 pool, @144 user, @240 the protocol fee
/// recipient, @304 the coin creator, @336 creator bps, @344 creator fee. `quote` / `user_quote` differ by instruction: a sell's
/// quote = the curve's gross out, user_quote = what the user got; an exact-OUT buy (`buy`, `buy_v2`): quote = the curve's quote in,
/// user_quote = the user's whole debit; an exact-IN buy (`buy_exact_quote_in`): quote = the user's whole debit, user_quote = the
/// effective quote into the curve (`eff`)
#[derive(Clone, Debug, PartialEq)]
pub struct PoolEv {
    pub buy: bool, pub pool: Pk, pub user: Pk, pub base: u64, pub limit: u64, pub user_base: u64,
    pub pool_base: u64, pub pool_quote: u64, pub quote: u64, pub lp_bps: u64, pub lp_fee: u64, pub proto_bps: u64, pub proto_fee: u64,
    pub quote_lp: u64, pub user_quote: u64, pub proto_recipient: Pk, pub coin_creator: Pk, pub cr_bps: u64, pub cr_fee: u64,
}
impl PoolEv {
    /// an exact-in buy (`buy_exact_quote_in`): the whole debit is `quote`, the curve's input `user_quote`
    pub fn exact_in(&self) -> bool { self.buy && self.quote >= self.user_quote }
    /// the SOL the user paid (a buy) / got (a sell), lamports
    pub fn user_sol(&self) -> u64 { if !self.buy { self.user_quote } else if self.exact_in() { self.quote } else { self.user_quote } }
    pub fn fee_bps(&self) -> u64 { self.lp_bps + self.proto_bps + self.cr_bps }
}

/// CreatePoolEvent: @8 index (u16), @10 creator, @42 base mint, @74 quote mint, @108 base in, @116 quote in, @165 pool, @293 coin
/// creator, @325.. trailing flags (kept raw)
#[derive(Clone, Debug, PartialEq)]
pub struct CreatePool { pub index: u16, pub creator: Pk, pub base_mint: Pk, pub quote_mint: Pk, pub base: u64, pub quote: u64, pub pool: Pk, pub coin_creator: Pk, pub tail: Vec<u8> }
impl CreatePool { pub fn mayhem(&self) -> bool { self.tail.first() == Some(&1) } }

#[derive(Clone, Debug, PartialEq)]
pub enum Ev { Pool(PoolEv), Create(CreatePool) }

/// one event from its raw bytes (the event discriminator first; Anchor's 8-byte event-CPI tag in front is skipped)
pub fn decode(raw: &[u8]) -> Option<Ev> {
    let r = if raw.len() >= 16 && raw[..8] == EV_CPI { &raw[8..] } else { raw };
    if r.len() < 8 { return None; }
    let d = &r[8..];
    if r[..8] == EV_BUY || r[..8] == EV_SELL {
        if d.len() < 352 { return None; }
        return Some(Ev::Pool(PoolEv { buy: r[..8] == EV_BUY, pool: pk_at(d, 112), user: pk_at(d, 144), base: u64_at(d, 8), limit: u64_at(d, 16), user_base: u64_at(d, 24),
            pool_base: u64_at(d, 40), pool_quote: u64_at(d, 48), quote: u64_at(d, 56), lp_bps: u64_at(d, 64), lp_fee: u64_at(d, 72), proto_bps: u64_at(d, 80),
            proto_fee: u64_at(d, 88), quote_lp: u64_at(d, 96), user_quote: u64_at(d, 104), proto_recipient: pk_at(d, 240), coin_creator: pk_at(d, 304),
            cr_bps: u64_at(d, 336), cr_fee: u64_at(d, 344) }));
    }
    if r[..8] == EV_CREATE_POOL {
        if d.len() < 325 { return None; }
        return Some(Ev::Create(CreatePool { index: u16::from_le_bytes([d[8], d[9]]), creator: pk_at(d, 10), base_mint: pk_at(d, 42), quote_mint: pk_at(d, 74),
            base: u64_at(d, 108), quote: u64_at(d, 116), pool: pk_at(d, 165), coin_creator: pk_at(d, 293), tail: d[325..].to_vec() }));
    }
    None
}

// ---- addresses ----------------------------------------------------------------------------------------------------------------

pub fn pool_authority(mint: &Pk) -> Pk { pda::find_program_address(&[b"pool-authority", mint], &PUMP).0 }
/// the pool pump's migration creates for `mint` (index 0, creator = pump's pool authority of the mint, quote WSOL)
pub fn canonical_pool(mint: &Pk) -> Pk { pda::find_program_address(&[b"pool", &0u16.to_le_bytes(), &pool_authority(mint), mint, &*WSOL], &PUMPSWAP).0 }
pub fn pool_v2(mint: &Pk) -> Pk { pda::find_program_address(&[b"pool-v2", mint], &PUMPSWAP).0 }
pub fn creator_vault(coin_creator: &Pk) -> Pk { pda::find_program_address(&[b"creator_vault", coin_creator], &PUMPSWAP).0 }
pub fn uva(user: &Pk) -> Pk { pda::find_program_address(&[b"user_volume_accumulator", user], &PUMPSWAP).0 }

/// what a pool's buy / sell names besides the user's accounts (all derivable from the mint, the pool and its coin creator)
#[derive(Clone, Debug, PartialEq)]
pub struct PoolKeys { pub pool: Pk, pub mint: Pk, pub base_prog: Pk, pub base_vault: Pk, pub quote_vault: Pk, pub coin_creator: Pk, pub cv_auth: Pk, pub cv_ata: Pk, pub v2: Pk }
impl PoolKeys {
    pub fn new(pool: Pk, mint: Pk, coin_creator: Pk, base_prog: Pk) -> PoolKeys {
        let cv_auth = creator_vault(&coin_creator);
        PoolKeys { pool, mint, base_prog, base_vault: pda::ata(&pool, &mint, &base_prog), quote_vault: pda::ata(&pool, &WSOL, &pda::TOKEN_PROGRAM), coin_creator,
            cv_auth, cv_ata: pda::ata(&cv_auth, &WSOL, &pda::TOKEN_PROGRAM), v2: pool_v2(&mint) }
    }
}

/// the fee recipients the instructions name (any listed one; picked by the pool's first byte as arbx's builder does)
#[derive(Clone, Debug, PartialEq)]
pub struct Recipients { pub protocol: Vec<Pk>, pub buyback: Vec<Pk> }
impl Default for Recipients {
    fn default() -> Recipients { Recipients { protocol: PROTOCOL_FEE_RECIPIENTS.iter().map(|s| pk(s)).collect(), buyback: BUYBACK_RECIPIENTS.iter().map(|s| pk(s)).collect() } }
}
impl Recipients {
    /// from GlobalConfig's bytes (949 B): protocol @57 x8, buyback @643 x8 (zero keys dropped). None: not that account
    pub fn from_global(d: &[u8]) -> Option<Recipients> {
        let g = build::decode_pump_global(d)?;
        (!g.protocol.is_empty() && !g.buyback.is_empty()).then_some(Recipients { protocol: g.protocol, buyback: g.buyback })
    }
    fn pick(&self, pool: &Pk) -> (Pk, Pk) { let i = pool[0] as usize; (self.protocol[i % self.protocol.len()], self.buyback[i % self.buyback.len()]) }
}

fn w(key: Pk) -> Meta { Meta { key, signer: false, writable: true } }
fn r(key: Pk) -> Meta { Meta { key, signer: false, writable: false } }
fn s(key: Pk) -> Meta { Meta { key, signer: true, writable: true } }

/// the first 19 accounts of a buy / sell (MEASURED order: real landed `sell` and `buy_exact_quote_in` on canonical pools)
fn head(k: &PoolKeys, user: Pk, rc: &Recipients) -> (Vec<Meta>, Pk) {
    let (fee_to, buyback) = rc.pick(&k.pool);
    let acc = vec![w(k.pool), s(user), r(*GLOBAL_CONFIG), r(k.mint), r(*WSOL), w(pda::ata(&user, &k.mint, &k.base_prog)), w(pda::ata(&user, &WSOL, &pda::TOKEN_PROGRAM)),
        w(k.base_vault), w(k.quote_vault), r(fee_to), w(pda::ata(&fee_to, &WSOL, &pda::TOKEN_PROGRAM)), r(k.base_prog), r(*pda::TOKEN_PROGRAM), r(*pda::SYSTEM_PROGRAM),
        r(*pda::ATA_PROGRAM), r(*EVENT_AUTHORITY), r(*PUMPSWAP), w(k.cv_ata), r(k.cv_auth)];
    (acc, buyback)
}

/// `buy_exact_quote_in(spendable_quote_in, min_base_amount_out, track_volume = 1)`: 26 accounts
pub fn buy_ix(k: &PoolKeys, user: Pk, rc: &Recipients, spend: u64, min_out: u64) -> Ix {
    let (mut acc, buyback) = head(k, user, rc);
    acc.extend([r(*GLOBAL_VOLUME_ACC), w(uva(&user)), r(*FEE_CONFIG), r(*FEE_PROGRAM), r(k.v2), r(buyback), w(pda::ata(&buyback, &WSOL, &pda::TOKEN_PROGRAM))]);
    let mut data = DISC_BUY_EXACT_QUOTE_IN.to_vec();
    data.extend(spend.to_le_bytes());
    data.extend(min_out.to_le_bytes());
    data.push(1);
    Ix { program: *PUMPSWAP, accounts: acc, data }
}

/// `sell(base_amount_in, min_quote_amount_out)`: 24 accounts
pub fn sell_ix(k: &PoolKeys, user: Pk, rc: &Recipients, tokens: u64, min_quote: u64) -> Ix {
    let (mut acc, buyback) = head(k, user, rc);
    acc.extend([r(*FEE_CONFIG), r(*FEE_PROGRAM), r(k.v2), r(buyback), w(pda::ata(&buyback, &WSOL, &pda::TOKEN_PROGRAM))]);
    let mut data = DISC_SELL.to_vec();
    data.extend(tokens.to_le_bytes());
    data.extend(min_quote.to_le_bytes());
    Ix { program: *PUMPSWAP, accounts: acc, data }
}

/// the ATA program's NON-idempotent Create (data [0]): fails when the account exists. GD's double-fill guard: two copies of one buy
/// can never both fill (the second one's create fails)
pub fn create_ata_ix(payer: Pk, owner: Pk, mint: Pk, token_prog: Pk) -> Ix {
    Ix { program: *pda::ATA_PROGRAM, accounts: vec![s(payer), w(pda::ata(&owner, &mint, &token_prog)), r(owner), r(mint), r(*pda::SYSTEM_PROGRAM), r(token_prog)], data: vec![0] }
}

/// THE BUY'S INSTRUCTIONS (no tip: the sender adds the lane's): CU limit, CU price, [the slot guard], Create our base account
/// (non-idempotent: the double-fill guard), create our WSOL account (idempotent), wrap `spend`, buy_exact_quote_in, close the WSOL
/// account (the change back to SOL)
pub fn buy_tx_ixs(k: &PoolKeys, user: Pk, rc: &Recipients, spend: u64, min_out: u64, cu_limit: u32, cu_price: u64, guard: Option<Ix>) -> Vec<Ix> {
    let wsol = pda::ata(&user, &WSOL, &pda::TOKEN_PROGRAM);
    let mut v = vec![build::cu_limit_ix(cu_limit)];
    if cu_price > 0 { v.push(build::cu_price_ix(cu_price)); }
    if let Some(g) = guard { v.push(g); }
    v.push(create_ata_ix(user, user, k.mint, k.base_prog));
    v.push(build::create_ata_idempotent_ix(user, user, *WSOL, *pda::TOKEN_PROGRAM));
    v.push(build::transfer_ix(user, wsol, spend));
    v.push(build::sync_native_ix(wsol));
    v.push(buy_ix(k, user, rc, spend, min_out));
    v.push(build::close_account_ix(wsol, user, user, *pda::TOKEN_PROGRAM));
    v
}

/// THE SELL'S INSTRUCTIONS: CU limit, CU price, our WSOL account (idempotent), sell every token, close the WSOL account (proceeds to
/// SOL), [close our base account (rent back; only valid when the sell took every token)]
pub fn sell_tx_ixs(k: &PoolKeys, user: Pk, rc: &Recipients, tokens: u64, min_quote: u64, cu_limit: u32, cu_price: u64, close_base: bool) -> Vec<Ix> {
    let wsol = pda::ata(&user, &WSOL, &pda::TOKEN_PROGRAM);
    let mut v = vec![build::cu_limit_ix(cu_limit)];
    if cu_price > 0 { v.push(build::cu_price_ix(cu_price)); }
    v.push(build::create_ata_idempotent_ix(user, user, *WSOL, *pda::TOKEN_PROGRAM));
    v.push(sell_ix(k, user, rc, tokens, min_quote));
    v.push(build::close_account_ix(wsol, user, user, *pda::TOKEN_PROGRAM));
    if close_base { v.push(build::close_account_ix(pda::ata(&user, &k.mint, &k.base_prog), user, user, k.base_prog)); }
    v
}

// ---- pricing ------------------------------------------------------------------------------------------------------------------

/// a pool's state: real base / quote vault amounts, the virtual quote V, the fee bps (lp, protocol, creator)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoolSt { pub base: u64, pub quote: u64, pub vq: u64, pub lp: u64, pub proto: u64, pub cr: u64 }
impl PoolSt {
    /// the virtual quote (real + V), SOL
    pub fn qv(&self) -> f64 { (self.quote as f64 + self.vq as f64) / 1e9 }
    /// lamports per base unit
    pub fn price(&self) -> f64 { if self.base == 0 { 0.0 } else { (self.quote as f64 + self.vq as f64) / self.base as f64 } }
    pub fn fee_bps(&self) -> u64 { self.lp + self.proto + self.cr }
    pub fn fees(&self) -> PumpFees { PumpFees { lp: self.lp, protocol: self.proto, creator: self.cr } }
    /// tokens `x` lamports buy (buy_exact_quote_in, exact); None: the program would refuse
    pub fn buy_out(&self, x: u64) -> Option<u64> { ps::buy_quote(self.base, self.quote.saturating_add(self.vq), &self.fees(), x).ok().map(|q| q.out) }
    /// lamports `b` tokens sell for (the user's, after every fee); None: refused (incl. more than the real quote)
    pub fn sell_out(&self, b: u64) -> Option<u64> { ps::sell_quote(self.base, self.quote, self.quote.saturating_add(self.vq), &self.fees(), b).ok().map(|q| q.out) }
    /// the state where OTHER buyers took the price to `k` x this one (constant product: qv x sqrt(k), base / sqrt(k))
    pub fn at_price(&self, k: f64) -> PoolSt {
        let r = k.max(1e-9).sqrt();
        let qv = (self.quote as f64 + self.vq as f64) * r;
        PoolSt { base: (self.base as f64 / r).floor() as u64, quote: (qv - self.vq as f64).max(0.0) as u64, ..*self }
    }
    /// after an event: the vault amounts it reports moved by the trade; V read back from the event (kept when it cannot be read)
    pub fn after(ev: &PoolEv, prev_vq: u64) -> PoolSt {
        let vq = implied_vq(ev).filter(|v| *v > 1e9 && *v < 1e12).map(|v| v.round() as u64).unwrap_or(prev_vq);
        let (base, quote) = if ev.buy { (ev.pool_base.saturating_sub(ev.base), ev.pool_quote.saturating_add(ev.quote_lp)) } else { (ev.pool_base.saturating_add(ev.base), ev.pool_quote.saturating_sub(ev.quote_lp)) };
        PoolSt { base, quote, vq, lp: ev.lp_bps, proto: ev.proto_bps, cr: ev.cr_bps }
    }
    /// right before an event (its reported vaults; V read back from it)
    pub fn before(ev: &PoolEv, prev_vq: u64) -> PoolSt {
        let vq = implied_vq(ev).filter(|v| *v > 1e9 && *v < 1e12).map(|v| v.round() as u64).unwrap_or(prev_vq);
        PoolSt { base: ev.pool_base, quote: ev.pool_quote, vq, lp: ev.lp_bps, proto: ev.proto_bps, cr: ev.cr_bps }
    }
}

/// V read back from one event (MEASURED exact to the lamport against the pool account's own V): a sell's gross q = floor(Qv b / (B + b));
/// an exact-out buy's q = ceil(Qv out / (B - out)); an exact-in buy's out = floor(B (e - 1) / (Qv + e - 1)) with e = the curve's input
pub fn implied_vq(ev: &PoolEv) -> Option<f64> {
    let (bb, b, q) = (ev.pool_base as f64, ev.base as f64, ev.quote as f64);
    if ev.base == 0 || ev.pool_base == 0 { return None; }
    let qv = if !ev.buy { q * (bb + b) / b } else if ev.exact_in() { let e = ev.user_quote as f64 - 1.0; bb * e / b - e } else { if ev.base >= ev.pool_base { return None; } q * (bb - b) / b };
    Some(qv - ev.pool_quote as f64)
}

/// THE STUDY'S PAPER TRADE (sim6_lib.amm_pnl, ported exactly): buy `s` SOL (fee inside) at virtual quote q0, sell every token at q1
/// with the others' SOL flows fixed; net of the pool fee each way. SOL
pub fn amm_pnl(q0: f64, q1: f64, s: f64, fee: f64) -> f64 {
    let sin = s * (1.0 - fee);
    let qq = q1 + sin;
    let out = qq - qq * q0 * (q0 + sin) / (q0 * (q0 + sin) + qq * sin);
    out * (1.0 - fee) - s
}

/// the slot-guard-free price cap of a buy: the fewest tokens `spend` may buy = what it buys at the state where others took the
/// price to `cap` x `st`'s (none: the program refuses even there)
pub fn min_out_at_cap(st: &PoolSt, spend: u64, cap: f64) -> Option<u64> { st.at_price(cap).buy_out(spend).map(|o| o.max(1)) }

// ---- the core: fleet bags, graduations, triggers, paper ----------------------------------------------------------------------

/// a position in the chain's order (slot, block index)
pub type Pos = (u64, u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub fleet: Vec<Pk>,
    /// trigger: his sell at most this many slots after the pool's first trade
    pub max_ds: u64,
    /// the bag he sold, SOL (his proceeds) at least this
    pub min_sell: u64,
    /// the curve's last virtual SOL before the migration at least this (a standard SOL curve completes at ~115)
    pub min_vsol: u64,
    /// GD-P's arm (log): a fleet-bag curve reaching this virtual SOL
    pub arm_vsol: u64,
    /// the reactive cap: price at entry <= his post-sell price x cap
    pub cap: f64,
    /// GD-P's pre-sent cap: the pool-open price x this
    pub pre_cap: f64,
    /// the paper's size, lamports
    pub size: u64,
    /// the exit (slots after his sell) the paper's `exit` points use
    pub exit_slots: u64,
    /// the reserve guard: quote reserve below (1 - this) x entry
    pub reserve_drop: f64,
}
impl Default for Params {
    fn default() -> Params {
        Params { fleet: FLEET.iter().map(|s| pk(s)).collect(), max_ds: 6, min_sell: 1_000_000_000, min_vsol: 105_000_000_000, arm_vsol: 110_000_000_000, cap: 1.05, pre_cap: 0.97,
            size: 100_000_000, exit_slots: 100, reserve_drop: 0.30 }
    }
}

/// the paper's entry rows: (name, slots after his sell, block index; idx_from_sell = his index + it)
pub const ROWS: [(&str, u64, u32, bool); 6] = [("pre", 0, 1, true), ("s30", 0, 31, true), ("s110", 0, 111, true), ("n0", 1, 0, false), ("n100", 1, 100, false), ("n250", 1, 250, false)];
/// the price marks after a trigger (slots after his sell; the state before block index 100 of that slot, the study's x_h)
pub const MARKS: [u64; 4] = [10, 50, 100, 400];
/// the study's fixed round-trip cost of a paper fill (sim6_lib FIXA), SOL
pub const FIXA: f64 = 0.0020;

/// a fleet wallet's curve position in a mint (token raw units; buys add, sells subtract, never below 0)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bag { pub tok: u64, pub first_slot: u64 }

#[derive(Clone, Debug, Default)]
pub struct MintSt { pub bags: Vec<Bag>, pub last_vsol: u64, pub last_slot: u64, pub armed: bool, pub complete: bool }

/// one followed graduation (a fleet-bag mint's canonical pool)
#[derive(Clone, Debug)]
pub struct Grad {
    pub mint: Pk, pub pool: Pk, pub keys: PoolKeys, pub mig: Pos, pub mayhem: bool, pub quote0: u64, pub base0: u64, pub curve_vsol: u64,
    pub bags: Vec<u64>, pub first: Option<Pos>, pub st: PoolSt, pub open: PoolSt, pub n: u32, pub bought: u64, pub sold: u64,
    /// each fleet wallet's first pool sell: (pos, his SOL out, tokens, the state before, after)
    pub sells: Vec<Option<(Pos, u64, u64, PoolSt, PoolSt, [u8; 64])>>,
    pub trig: Option<u64>, pub done: bool, pub last_slot: u64,
}

/// a trigger the core decided (the engine fires on `pass` in live)
#[derive(Clone, Debug)]
pub struct Trig {
    pub id: u64, pub mint: Pk, pub pool: Pk, pub keys: PoolKeys, pub wallet: usize, pub pos: Pos, pub sig: [u8; 64], pub ds: u64, pub sell_sol: u64,
    pub pre: PoolSt, pub post: PoolSt, pub open: PoolSt, pub pass: bool, pub why: &'static str, pub waited: bool, pub rec: serde_json::Value,
}

struct Paper { id: u64, pool: Pk, mint: Pk, sell: Pos, post: PoolSt, open: PoolSt, rows: Vec<(&'static str, Pos, Option<PoolSt>)>, marks: Vec<(u64, Pos, Option<PoolSt>)>, size: u64 }

/// what the core hands back: records to write (and the trigger decisions)
#[derive(Clone, Debug)]
pub enum Out { Rec(serde_json::Value), Trig(Box<Trig>) }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cnt { pub curve_trades: u64, pub fleet_trades: u64, pub arms: u64, pub creates: u64, pub grads: u64, pub pool_evs: u64, pub fleet_sells: u64, pub late_sells: u64,
    pub trigs: u64, pub pass: u64, pub waits: u64, pub wait_expired: u64, pub papers: u64, pub marks: u64, pub out_of_order: u64 }

/// THE CORE (pure: the engine and the replay drive it with the same calls)
pub struct Core {
    pub p: Params,
    pub mints: FxHashMap<Pk, MintSt>,
    pub grads: FxHashMap<Pk, Grad>,
    /// mint -> pool (the grads' index)
    pub by_mint: FxHashMap<Pk, Pk>,
    papers: Vec<Paper>,
    pub next_id: u64,
    pub c: Cnt,
    /// pending waits: pool -> the first seller's wallet index
    waits: FxHashMap<Pk, usize>,
    swept: u64,
    /// pools followed since the engine last took them (its feed filter keeps them)
    pub new_pools: Vec<Pk>,
}

fn b58(k: &Pk) -> String { bs58::encode(k).into_string() }
fn sol(l: u64) -> f64 { l as f64 / 1e9 }
fn r6(x: f64) -> f64 { (x * 1e6).round() / 1e6 }
fn st_json(s: &PoolSt) -> serde_json::Value { serde_json::json!({"base": s.base, "quote": s.quote, "vq": s.vq, "qv": r6(s.qv()), "fee_bps": s.fee_bps()}) }

impl Core {
    pub fn new(p: Params) -> Core {
        Core { p, mints: FxHashMap::default(), grads: FxHashMap::default(), by_mint: FxHashMap::default(), papers: Vec::new(), next_id: 1, c: Cnt::default(), waits: FxHashMap::default(), swept: 0,
            new_pools: Vec::new() }
    }
    fn fleet_ix(&self, w: &Pk) -> Option<usize> { self.p.fleet.iter().position(|f| f == w) }
    pub fn open_papers(&self) -> usize { self.papers.len() }

    /// ONE CURVE TRADE (pump TradeEvent): the fleet's bags; the last virtual SOL of the mints it holds; GD-P's arm (log); a fleet-bag
    /// curve that completes -> its canonical pool followed (the CreatePool event, when seen, adds its numbers). Cheap for every other
    /// trade (one compare per fleet wallet, one map lookup; no allocation)
    #[inline]
    pub fn curve_trade(&mut self, mint: &Pk, user: &Pk, buy: bool, tok: u64, vsol: u64, vtok: u64, slot: u64) -> Vec<Out> {
        self.c.curve_trades += 1;
        if let Some(f) = self.fleet_ix(user) {
            self.c.fleet_trades += 1;
            let n = self.p.fleet.len();
            let m = self.mints.entry(*mint).or_default();
            if m.bags.len() < n { m.bags.resize(n, Bag::default()); }
            let b = &mut m.bags[f];
            if buy { if b.tok == 0 { b.first_slot = slot; } b.tok = b.tok.saturating_add(tok); } else { b.tok = b.tok.saturating_sub(tok); }
        }
        let Some(m) = self.mints.get_mut(mint) else { return Vec::new() };
        m.last_vsol = vsol; m.last_slot = slot;
        let done_now = vtok <= CURVE_DONE_VTOK && !m.complete;
        if done_now { m.complete = true; }
        let held = m.bags.iter().any(|b| b.tok > 0);
        let mut out = Vec::new();
        if !m.armed && held && (vsol >= self.p.arm_vsol || m.complete) {
            m.armed = true;
            self.c.arms += 1;
            let bags: Vec<u64> = m.bags.iter().map(|b| b.tok).collect();
            out.push(Out::Rec(serde_json::json!({"ev": "gd_arm", "kind": "gdp", "mint": b58(mint), "slot": slot, "why": if m.complete { "complete" } else { "v110" },
                "vsol": r6(sol(vsol)), "bags": bags, "mode": "log"})));
        }
        if done_now && held && !self.by_mint.contains_key(mint) {
            let pool = canonical_pool(mint);
            out.extend(self.follow(*mint, pool, (slot, 0), None, *pda::TOKEN_2022, "complete"));
        }
        out
    }

    /// follow a fleet-bag mint's pool (from its CreatePool event, or from the curve's completion with the canonical pool)
    fn follow(&mut self, mint: Pk, pool: Pk, pos: Pos, cp: Option<&CreatePool>, base_prog: Pk, src: &'static str) -> Vec<Out> {
        let Some(m) = self.mints.get(&mint) else { return Vec::new() };
        let bags: Vec<u64> = m.bags.iter().map(|b| b.tok).collect();
        let curve_vsol = m.last_vsol;
        self.c.grads += 1;
        let (base, quote, cc, mayhem) = cp.map_or((0, 0, [0u8; 32], false), |c| (c.base, c.quote, c.coin_creator, c.mayhem()));
        let open = PoolSt { base, quote, vq: DEFAULT_VQ, lp: 2, proto: 93, cr: 30 };
        let keys = PoolKeys::new(pool, mint, cc, base_prog);
        let n = self.p.fleet.len();
        let rec = serde_json::json!({"ev": "gd_grad", "src": src, "mint": b58(&mint), "pool": b58(&pool), "slot": pos.0, "idx": pos.1, "bags": bags,
            "curve_vsol": r6(sol(curve_vsol)), "base": base, "quote": quote, "mayhem": mayhem, "tail": cp.map(|c| hex(&c.tail)), "coin_creator": cp.map(|c| b58(&c.coin_creator)),
            "base_prog": if base_prog == *pda::TOKEN_2022 { "token2022" } else { "token" }});
        self.by_mint.insert(mint, pool);
        self.new_pools.push(pool);
        self.grads.insert(pool, Grad { mint, pool, keys, mig: pos, mayhem, quote0: quote, base0: base, curve_vsol, bags,
            first: None, st: open, open, n: 0, bought: 0, sold: 0, sells: vec![None; n], trig: None, done: false, last_slot: pos.0 });
        vec![Out::Rec(rec)]
    }

    /// a PumpSwap CreatePool (`pump_tx`: the tx also ran pump, i.e. a migration): a fleet-bag mint's pool is followed from here (a pool
    /// the curve's completion already followed takes the event's numbers: its migration position, amounts, coin creator, flags)
    pub fn create_pool(&mut self, pos: Pos, cp: &CreatePool, pump_tx: bool, base_prog: Pk) -> Vec<Out> {
        self.c.creates += 1;
        let mut out = Vec::new();
        if !pump_tx || cp.quote_mint != *WSOL || cp.index != 0 { return out; }
        if let Some(g) = self.grads.get_mut(&cp.pool) {
            if g.quote0 == 0 {
                g.mig = pos; g.quote0 = cp.quote; g.base0 = cp.base; g.mayhem = cp.mayhem();
                g.keys = PoolKeys::new(cp.pool, cp.base_mint, cp.coin_creator, base_prog);
                if g.first.is_none() { g.open = PoolSt { base: cp.base, quote: cp.quote, ..g.open }; g.st = g.open; }
            }
            return out;
        }
        let Some(m) = self.mints.get_mut(&cp.base_mint) else { return out };
        if !m.bags.iter().any(|b| b.tok > 0) { return out; }
        m.complete = true;
        if !m.armed {
            m.armed = true; self.c.arms += 1;
            let bags: Vec<u64> = m.bags.iter().map(|b| b.tok).collect();
            out.push(Out::Rec(serde_json::json!({"ev": "gd_arm", "kind": "gdp", "mint": b58(&cp.base_mint), "slot": pos.0, "why": "complete", "vsol": r6(sol(m.last_vsol)), "bags": bags, "mode": "log"})));
        }
        out.extend(self.follow(cp.base_mint, cp.pool, pos, Some(cp), base_prog, "create_pool"));
        out
    }

    /// is this pool followed (the feed's filter, the engine's guard)
    pub fn follows(&self, pool: &Pk) -> bool { self.grads.contains_key(pool) }

    /// ONE POOL EVENT (Buy / Sell on a followed pool, in chain order): the paper's positions it passes, the state, the first trade, a
    /// fleet wallet's first sell -> the trigger (now, or after the other wallet's sell)
    pub fn pool_event(&mut self, pos: Pos, sig: &[u8; 64], ev: &PoolEv) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(g) = self.grads.get_mut(&ev.pool) else { return out };
        self.c.pool_evs += 1;
        let mut before = PoolSt::before(ev, g.st.vq);
        // a fee-free trade (MEASURED: a few per pool, the program's own) says nothing about the pool's fee tier: keep the last one
        if before.fee_bps() == 0 { before = PoolSt { lp: g.st.lp, proto: g.st.proto, cr: g.st.cr, ..before }; }
        // the paper's positions this event passes see the state right before it
        for pp in self.papers.iter_mut().filter(|x| x.pool == ev.pool) {
            for row in pp.rows.iter_mut() { if row.2.is_none() && row.1 <= pos { row.2 = Some(before); } }
            for m in pp.marks.iter_mut() { if m.2.is_none() && m.1 <= pos { m.2 = Some(before); } }
        }
        let first = g.first.is_none();
        if first { g.first = Some(pos); g.open = before; }
        if g.keys.coin_creator == [0u8; 32] && ev.coin_creator != [0u8; 32] { g.keys = PoolKeys::new(g.pool, g.mint, ev.coin_creator, g.keys.base_prog); }
        if g.first.is_some_and(|f| pos < f) { self.c.out_of_order += 1; }
        let mut after = PoolSt::after(ev, before.vq);
        if after.fee_bps() == 0 { after = PoolSt { lp: before.lp, proto: before.proto, cr: before.cr, ..after }; }
        g.st = after; g.n += 1; g.last_slot = g.last_slot.max(pos.0);
        let fleet = self.p.fleet.iter().position(|f| *f == ev.user);
        let is_trig_cand = !ev.buy && fleet.is_some();
        if !is_trig_cand {
            if g.trig.is_none() { if ev.buy { g.bought += ev.user_sol(); } else { g.sold += ev.user_sol(); } }
            out.extend(self.close_papers(None));
            return out;
        }
        let f = fleet.unwrap();
        let g = self.grads.get_mut(&ev.pool).unwrap();
        self.c.fleet_sells += 1;
        if g.sells[f].is_some() { return out; }
        g.sells[f] = Some((pos, ev.user_sol(), ev.base, before, after, *sig));
        let ds = pos.0.saturating_sub(g.first.map_or(pos.0, |x| x.0));
        if ds > self.p.max_ds { self.c.late_sells += 1; return out; }
        // the bag: the curve ledger's, else the event's own (he sold his whole balance right after the migration: a curve bag)
        let bag_ok = g.bags.get(f).is_some_and(|b| *b > 0) || ev.user_base > 0;
        if !bag_ok { return out; }
        // the other wallet holds a curve bag and has not sold yet: wait for its sell (the later one is the trigger)
        let other = (0..g.bags.len()).find(|o| *o != f && g.bags[*o] > 0 && g.sells[*o].is_none());
        if let Some(_o) = other {
            if g.trig.is_none() && !self.waits.contains_key(&ev.pool) { self.waits.insert(ev.pool, f); self.c.waits += 1; }
            return out;
        }
        let waited = self.waits.remove(&ev.pool).is_some();
        if let Some(t) = self.decide(ev.pool, f, waited) { out.push(t); }
        out.extend(self.close_papers(None));
        out
    }

    /// the trigger on pool `pool` at wallet `f`'s sell: the gates, the record, the paper window
    fn decide(&mut self, pool: Pk, f: usize, waited: bool) -> Option<Out> {
        let p = self.p.clone();
        let g = self.grads.get_mut(&pool)?;
        let (pos, sell_sol, tok, pre, post, sig) = g.sells[f]?;
        let ds = pos.0.saturating_sub(g.first.map_or(pos.0, |x| x.0));
        let why: &'static str = if g.trig.is_some() { "pool_done" }
            else if g.mayhem { "mayhem" }
            else if g.first == Some(pos) { "first_trade" }
            else if g.curve_vsol > 0 && g.curve_vsol < p.min_vsol { "non_standard" }
            else if sell_sol < p.min_sell { "small_bag" }
            else { "" };
        let pass = why.is_empty();
        let id = self.next_id; self.next_id += 1;
        self.c.trigs += 1;
        if pass { self.c.pass += 1; g.trig = Some(id); }
        let fwd = |i: usize| -> String { b58(&p.fleet[i]).chars().take(8).collect() };
        let min_out = min_out_at_cap(&post, p.size, p.cap);
        let rec = serde_json::json!({"ev": "gd_trigger", "id": id, "mint": b58(&g.mint), "pool": b58(&pool), "who": fwd(f), "wallet": b58(&p.fleet[f]), "slot": pos.0, "idx": pos.1,
            "sig": bs58::encode(&sig).into_string(), "ds": ds, "mig_slot": g.mig.0, "first_slot": g.first.map(|x| x.0), "first_idx": g.first.map(|x| x.1), "slots_after_mig": pos.0.saturating_sub(g.mig.0),
            "sell_sol": r6(sol(sell_sol)), "tok": tok, "bags": g.bags, "waited": waited, "n_before": g.n.saturating_sub(1), "bought_before": r6(sol(g.bought)), "sold_before": r6(sol(g.sold)),
            "curve_vsol": r6(sol(g.curve_vsol)), "quote0": r6(sol(g.quote0)), "pre": st_json(&pre), "post": st_json(&post), "open": st_json(&g.open),
            "impact": r6(post.price() / pre.price().max(1e-30) - 1.0), "vs_open": r6(post.price() / g.open.price().max(1e-30) - 1.0),
            "pass": pass, "why": why, "size": p.size, "cap": p.cap, "min_out": min_out});
        let trig = Trig { id, mint: g.mint, pool, keys: g.keys.clone(), wallet: f, pos, sig, ds, sell_sol, pre, post, open: g.open, pass, why, waited, rec };
        if pass {
            self.c.papers += 1;
            let rows = ROWS.iter().map(|(n, ds, di, rel)| (*n, if *rel { (pos.0 + ds, pos.1 + di) } else { (pos.0 + ds, *di) }, None)).collect();
            let marks = MARKS.iter().map(|h| (*h, (pos.0 + h, 100u32), None)).collect();
            self.papers.push(Paper { id, pool, mint: g.mint, sell: pos, post, open: g.open, rows, marks, size: p.size });
        }
        Some(Out::Trig(Box::new(trig)))
    }

    /// THE SLOT CLOCK (the engine's executed feed / the replay's tape): positions in slots the stream has passed (2 slots back: every
    /// event of them arrived) see the pool's last state; waits past max_ds expire; finished papers close; old graduations leave
    pub fn slot(&mut self, slot_now: u64) -> Vec<Out> {
        let mut out = Vec::new();
        let done_before = slot_now.saturating_sub(1);
        for pp in self.papers.iter_mut() {
            let Some(g) = self.grads.get(&pp.pool) else { continue };
            for row in pp.rows.iter_mut() { if row.2.is_none() && row.1 .0 < done_before { row.2 = Some(g.st); } }
            for m in pp.marks.iter_mut() { if m.2.is_none() && m.1 .0 < done_before { m.2 = Some(g.st); } }
        }
        // waits whose other wallet never sold in time
        let exp: Vec<Pk> = self.waits.keys().filter(|pl| self.grads.get(*pl).and_then(|g| g.first).is_some_and(|f| slot_now > f.0 + self.p.max_ds + 1)).copied().collect();
        for pl in exp {
            let f = self.waits.remove(&pl).unwrap();
            self.c.wait_expired += 1;
            if let Some(g) = self.grads.get(&pl) {
                if let Some((pos, sol_out, tok, _, _, sig)) = g.sells[f] {
                    out.push(Out::Rec(serde_json::json!({"ev": "gd_trigger", "id": null, "mint": b58(&g.mint), "pool": b58(&pl), "who": b58(&self.p.fleet[f]).chars().take(8).collect::<String>(),
                        "slot": pos.0, "idx": pos.1, "sig": bs58::encode(&sig).into_string(), "sell_sol": r6(sol(sol_out)), "tok": tok, "bags": g.bags, "pass": false, "why": "wait_expired",
                        "ds": pos.0.saturating_sub(g.first.map_or(pos.0, |x| x.0))})));
                }
            }
        }
        out.extend(self.close_papers(Some(slot_now)));
        if slot_now >= self.swept + 64 {
            self.swept = slot_now;
            let busy: Vec<Pk> = self.papers.iter().map(|x| x.pool).collect();
            let gone: Vec<(Pk, Pk)> = self.grads.iter().filter(|(pl, g)| slot_now > g.mig.0 + 1_500 && !busy.contains(pl)).map(|(pl, g)| (*pl, g.mint)).collect();
            for (pl, m) in gone { self.grads.remove(&pl); self.by_mint.remove(&m); self.mints.remove(&m); }
            // a curve ledger entry with no bag and no trade for ~1 h, or held but silent for ~6 h (never graduated)
            self.mints.retain(|_, m| { let age = slot_now.saturating_sub(m.last_slot.max(m.bags.iter().map(|b| b.first_slot).max().unwrap_or(0)));
                if m.bags.iter().any(|b| b.tok > 0) { age < 100_000 } else { age < 17_000 } });
        }
        out
    }

    /// papers whose every row and mark is known -> gd_paper (+ the marks as gd_mark records)
    fn close_papers(&mut self, _slot_now: Option<u64>) -> Vec<Out> {
        let mut out = Vec::new();
        let mut keep = Vec::with_capacity(self.papers.len());
        for pp in std::mem::take(&mut self.papers) {
            // marks are written as they come (once each)
            if pp.rows.iter().all(|r| r.2.is_some()) && pp.marks.iter().all(|m| m.2.is_some()) {
                out.push(Out::Rec(paper_rec(&pp, &self.p)));
                self.c.marks += pp.marks.len() as u64;
            } else { keep.push(pp); }
        }
        self.papers = keep;
        out
    }

    /// the state of a pool now (the engine's reserve guard, the exit's sale estimate)
    pub fn state(&self, pool: &Pk) -> Option<PoolSt> { self.grads.get(pool).map(|g| g.st) }
    /// a paper's marks so far: (h, Some(state)) (the engine's gd_mark records as they resolve)
    pub fn marks_of(&self, id: u64) -> Vec<(u64, Option<PoolSt>)> { self.papers.iter().find(|p| p.id == id).map(|p| p.marks.iter().map(|m| (m.0, m.2)).collect()).unwrap_or_default() }
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// the paper record of one trigger: per entry row its fill (reactive cap / GD-P's pre cap) and the result at each mark, at the
/// paper's size and at 1 SOL (the study's amm_pnl, raw: no fixed cost; `net` = raw - FIXA)
fn paper_rec(pp: &Paper, p: &Params) -> serde_json::Value {
    let fee = pp.post.fee_bps() as f64 / 1e4;
    let fee = if fee > 0.0 { fee } else { 0.0125 };
    let marks: Vec<(u64, PoolSt)> = pp.marks.iter().map(|m| (m.0, m.2.unwrap_or_default())).collect();
    let cap_p = pp.post.price() * p.cap;
    let pre_cap = pp.open.price() * p.pre_cap;
    let rows: Vec<serde_json::Value> = pp.rows.iter().map(|(n, pos, st)| {
        let st = st.unwrap_or_default();
        let fill = if *n == "pre" { st.price() <= pre_cap } else { st.price() <= cap_p };
        let q0 = st.qv();
        let at = |s: f64| -> serde_json::Value { serde_json::Value::Object(marks.iter().map(|(h, m)| (format!("x{h}"), r6(amm_pnl(q0, m.qv(), s, fee)).into())).collect()) };
        serde_json::json!({"row": n, "slot": pos.0, "idx": pos.1, "fill": fill, "qv": r6(q0), "p_rel": r6(st.price() / pp.post.price().max(1e-30)), "pnl": at(sol(pp.size)), "pnl1": at(1.0)})
    }).collect();
    serde_json::json!({"ev": "gd_paper", "id": pp.id, "mint": b58(&pp.mint), "pool": b58(&pp.pool), "slot": pp.sell.0, "idx": pp.sell.1, "size": pp.size, "fee": fee,
        "post_qv": r6(pp.post.qv()), "open_qv": r6(pp.open.qv()), "marks": marks.iter().map(|(h, m)| serde_json::json!({"h": h, "qv": r6(m.qv()), "p_rel": r6(m.price() / pp.post.price().max(1e-30)), "quote": m.quote})).collect::<Vec<_>>(),
        "rows": rows, "fixa": FIXA})
}

/// the raw event payloads of a tape line's "ev" (base64) that are PumpSwap / pump events (the replay's input)
pub fn tape_events(evs: &[String]) -> Vec<Vec<u8>> {
    use base64::Engine as _;
    evs.iter().filter_map(|e| base64::engine::general_purpose::STANDARD.decode(e).ok()).collect()
}

#[cfg(test)]
#[path = "gd_tests.rs"]
mod gd_tests;
