// The PumpSwap events LPBOT reads: trades and pool creations through the engine's own decoder (arbx::pool / arbx::gd), deposits and
// withdrawals here (interface file pump_amm.json, checked against 1,300 real events of the tapes: share x reserves to the lamport).
use arbx::gd;
use arbx::pool::{self, Trade};
use arbx::tx::Pk;

pub const EV_DEPOSIT: [u8; 8] = [0x78, 0xf8, 0x3d, 0x53, 0x1f, 0x8e, 0x6b, 0x90];
pub const EV_WITHDRAW: [u8; 8] = [0x16, 0x09, 0x85, 0x1a, 0xa0, 0x2c, 0x47, 0xc0];

/// a DepositEvent / WithdrawEvent. `pool_base` / `pool_quote` / `supply` are the state BEFORE it; `base` / `quote` = what moved
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lp {
    pub deposit: bool, pub ts: i64, pub lp: u64, pub lim_base: u64, pub lim_quote: u64, pub user_base: u64, pub user_quote: u64, pub pool_base: u64, pub pool_quote: u64,
    pub base: u64, pub quote: u64, pub supply: u64, pub pool: Pk, pub user: Pk, pub user_base_ta: Pk, pub user_quote_ta: Pk, pub user_lp_ta: Pk,
}
#[derive(Clone, Debug, PartialEq)]
pub enum E {
    /// the trade and its whole fee as a share of the curve amount
    Trade(Trade, f64),
    /// the pool and the provider tokens it started with (the locked minimum included)
    Create(gd::CreatePool, u64),
    Lp(Lp),
}

pub fn is_lp(r: &[u8]) -> bool { r.len() >= 248 && (r[..8] == EV_DEPOSIT || r[..8] == EV_WITHDRAW) }
pub fn lp_event(r: &[u8]) -> Option<Lp> {
    if !is_lp(r) { return None; }
    let v = |k: usize| u64::from_le_bytes(r[8 + 8 * k..16 + 8 * k].try_into().unwrap());
    let p = |o: usize| -> Pk { r[o..o + 32].try_into().unwrap() };
    Some(Lp { deposit: r[..8] == EV_DEPOSIT, ts: v(0) as i64, lp: v(1), lim_base: v(2), lim_quote: v(3), user_base: v(4), user_quote: v(5), pool_base: v(6), pool_quote: v(7), base: v(8), quote: v(9),
        supply: v(10), pool: p(96), user: p(128), user_base_ta: p(160), user_quote_ta: p(192), user_lp_ta: p(224) })
        .filter(|_| r.len() >= 256)
}
/// one raw event (its discriminator first)
pub fn event(raw: &[u8]) -> Option<E> {
    if let Some(l) = lp_event(raw) { return Some(E::Lp(l)); }
    let v = |k: usize| u64::from_le_bytes(raw[8 + 8 * k..16 + 8 * k].try_into().unwrap());
    match pool::event(raw)? {
        pool::Ev::Trade(t) => { let f = fee_share(t.buy, v(7), v(13)); Some(E::Trade(t, f)) }
        pool::Ev::Create(c) => { let l = u64::from_le_bytes(raw[156..164].try_into().unwrap()); Some(E::Create(c, l)) }
        pool::Ev::Bad => None,
    }
}
/// one landed PumpSwap transaction
#[derive(Clone, Debug, PartialEq)]
pub struct Tx { pub slot: u64, pub idx: u32, pub sig: [u8; 64], pub signer: Pk, pub bt: u64, pub t: u64, pub evs: Vec<E> }

/// the pool's two sides around a trade, as LPFEES' tables count them (pxp.cpp + dirlib.py): the quote side with its virtual part, the
/// provider fee ceil(q x lp / 1e4) left in the pool
#[derive(Clone, Copy, Debug)]
pub struct Sides { pub b0: f64, pub q0: f64, pub b1: f64, pub q1: f64 }
pub fn sides(t: &Trade) -> Sides {
    let (b0, q0, q, b) = (t.pool_base as f64, t.pool_quote as f64 + t.virt as f64, t.q as f64, t.base as f64);
    let lp = (q * t.lp_bps as f64 / 1e4).ceil();
    let (b1, q1) = if t.buy { (b0 - b, q0 + q + lp) } else { (b0 + b, q0 - q + lp) };
    Sides { b0, q0, b1, q1 }
}
/// the whole fee of a trade as a share of its curve amount, as pxp.cpp rounds it (0.1 bps)
pub fn fee_share(buy: bool, v7: u64, v13: u64) -> f64 {
    let (qn, qt) = if buy && v13 < v7 { (v13, v7) } else { (v7, v13) };
    if qn == 0 { return 0.0; }
    let d = qt.abs_diff(qn);
    (((d * 100_000 + qn / 2) / qn).min(65_535) as f64 / 1e5).min(0.03)
}
