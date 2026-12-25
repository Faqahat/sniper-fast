// one operator's side pool and its coin's normal pool in the simulator, with an operator, a stranger who trades, and our wallet. Keys are made
// from constants here and hold nothing anywhere
use crate::common::*;
use crate::ix;
use arbx::build::Ix;
use arbx::gd;
use arbx::pda::{ata, TOKEN_2022, TOKEN_PROGRAM};
use arbx::tx::Pk;
use ed25519_dalek::SigningKey;
use solana_account::Account;

thread_local! { /** another coin than the usual one, for the test in this thread */ pub static COIN: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }

pub const SOL: u64 = 1_000_000_000;
/// coins in the normal pool (raw), one bag (12.9 % of that), and what the operator's own wallet holds of the 1,000 M there are
pub const NB: u64 = 3_430_453_000_000;
pub const BAGC: u64 = 441_834_991_139;
pub const OPC: u64 = 900_000_000_000_000;
/// the made-up keys of the tests. LANE=x: another wallet (number 1), so that two chains of rehearsals can run side by side (the program allows one a wallet)
pub fn key(n: u8) -> SigningKey { let mut k = [n; 32]; if let (1, Some(l)) = (n, std::env::var("LANE").ok().and_then(|l| l.bytes().next())) { k[31] = l; } SigningKey::from_bytes(&k) }
pub fn pkof(k: &SigningKey) -> Pk { *k.verifying_key().as_bytes() }
/// buy_exact_quote_in_v2: quote in, base out (only the test's strangers use it: it is not in the program)
pub fn buy_v2(p: &ix::Pool, user: Pk, bb: Pk, quote_in: u64) -> Ix { let mut i = ix::sell_v2(p, user, bb, quote_in, 1); i.data[..8].copy_from_slice(&[0xc2, 0xab, 0x1c, 0x46, 0x68, 0x4d, 0x5b, 0x2f]); i }

pub struct Market { pub sim: Sim, pub coin: Pk, pub side: ix::Pool, pub norm: ix::Pool, pub me: Pk, pub op: Pk, pub slot: u64, pub index: u16, pub sup: u64, pub sb: u64, pub sq: u64, pub nb: u64 }
impl Market {
    pub fn new(side_sol: u64, norm_sol: u64, wallet: u64) -> Market {
        let mut sim = Sim::new();
        let (me_k, op, tr) = (key(1), key(2), key(3));
        let (me, opk, trk) = (pkof(&me_k), pkof(&op), pkof(&tr));
        let coin = COIN.get().map_or(pkof(&key(4)), |n| { let mut s = [9u8; 32]; s[..4].copy_from_slice(&n.to_le_bytes()); pkof(&SigningKey::from_bytes(&s)) });
        let slot = 485_000_000;
        sim.slot(slot, 1_797_000_000);
        for (k, l) in [(me, wallet), (opk, 100_000 * SOL), (trk, 1_000_000 * SOL)] { sim.fund(&k, l); }
        let f = fixture("pumpswap_pump_token");
        let a = &f["accounts"][&arbx::tx::b58(&wsol())];
        use base64::Engine as _;
        sim.set(&wsol(), Account { lamports: a["lamports"].as_u64().unwrap(), data: base64::engine::general_purpose::STANDARD.decode(a["data"].as_str().unwrap()).unwrap(), owner: ad(&TOKEN_PROGRAM), executable: false, rent_epoch: u64::MAX });
        sim.mint(&coin, None, 1_000_000_000_000_000, 6);
        // the normal pool as uFXk2XvX's on 23 Dec: 5,040 SOL against 3.43 M coins, 0.34 % of the supply; the side pool at the same price
        let norm = ix::Pool::normal(coin);
        let (nb, nq) = (NB, norm_sol * SOL);
        let na = PoolAcc { pool: norm.pool, index: 0, creator: gd::pool_authority(&coin), base: coin, quote: wsol(), sup: 4_000_000_000_000, coin_creator: opk, virt: 0, held: 0 };
        let (sb, sq) = (side_sol * SOL, (side_sol as u128 * SOL as u128 * nb as u128 / nq as u128) as u64);
        let sup = ((sb as f64) * (sq as f64)).sqrt() as u64;
        let index = 3u16;
        let side = ix::Pool::side(ix::pool_pda(index, &opk, &wsol(), &coin), coin);
        let sa = PoolAcc { pool: side.pool, index, creator: opk, base: wsol(), quote: coin, sup, coin_creator: [0; 32], virt: 0, held: 0 };
        for (p, acc, b, q) in [(&norm, &na, nb, nq), (&side, &sa, sb, sq)] {
            sim.set(&p.pool, Account { lamports: rent(301), data: acc.bytes(), owner: ad(&gd::PUMPSWAP), executable: false, rent_epoch: u64::MAX });
            sim.mint(&p.lp_mint, Some(&p.pool), acc.sup, 9);
            sim.token(&p.base_vault, &p.base, &p.pool, b, None);
            sim.token(&p.quote_vault, &p.quote, &p.pool, q, None);
        }
        // the operator holds all provider tokens but the locked minimum, and most of the coins; the trader has plenty of both
        sim.token(&ata(&opk, &side.lp_mint, &TOKEN_2022), &side.lp_mint, &opk, sup - 100, None);
        for (k, c) in [(opk, OPC), (trk, 60_000_000_000_000)] { sim.token(&ata(&k, &coin, &TOKEN_2022), &coin, &k, c, None); sim.token(&ata(&k, &wsol(), &TOKEN_PROGRAM), &wsol(), &k, 20_000 * SOL, None); }
        // the buy-back wallet's account for the coin (its first trade in such a pool made it)
        sim.token(&ata(&ix::buyback(2), &coin, &TOKEN_2022), &coin, &ix::buyback(2), 0, None);
        Market { sim, coin, side, norm, me, op: opk, slot, index, sup, sb, sq, nb }
    }
}
