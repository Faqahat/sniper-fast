// dip115: A TAPE'S POOLS INTO MARKHOR 2's POOLS PART, for --sl1-replay (option --sl1-replay-pools IN_PREFIX: the files tools/mk2p_in.py packs, .pt .pl .tb .uk) and for the tests: the PumpSwap events are written back
// to bytes and go through the part's own queue, so the reading of the stream is tried too. The curve's side comes from the replay itself (the main loop's tap). Without the option: no part of it runs. Nothing is sent.
use super::ps95_pp1::FeedMsg;
use super::*;
use arbx::pool::PTx;
/// a trade event's bytes, as the program writes them: buy, pool, user, base, quote (the pool's side), the user's base before, the vaults before, the virtual quote, the LP's fee in 1/10000
#[allow(clippy::too_many_arguments)]
pub fn raw_trade(buy: bool, pool: &Pk, user: &Pk, base: u64, q: u64, user_base: u64, pool_base: u64, pool_quote: u64, virt: i64, lp_bps: u64) -> Vec<u8> {
    let mut r = vec![0u8; if buy { 437 + 3 + 16 } else { 408 }]; r[..8].copy_from_slice(if buy { &arbx::gd::EV_BUY } else { &arbx::gd::EV_SELL }); let mut v = |k: usize, x: u64| r[8 + 8 * k..16 + 8 * k].copy_from_slice(&x.to_le_bytes());
    v(1, base); v(3, user_base); v(5, pool_base); v(6, pool_quote); v(7, q); v(8, lp_bps); v(12, q); v(13, q); r[120..152].copy_from_slice(pool); r[152..184].copy_from_slice(user);
    let o = if buy { r[401..405].copy_from_slice(&3u32.to_le_bytes()); 440 } else { 392 }; r[o..o + 16].copy_from_slice(&(virt as i128).to_le_bytes()); r
}
pub fn raw_create(pool: &Pk, mint: &Pk, quote_mint: &Pk, coin_creator: &Pk, base: u64, quote: u64) -> Vec<u8> {
    let mut r = vec![0u8; 8 + 325]; r[..8].copy_from_slice(&arbx::gd::EV_CREATE_POOL); let d = &mut r[8..]; d[42..74].copy_from_slice(mint); d[74..106].copy_from_slice(quote_mint); d[108..116].copy_from_slice(&base.to_le_bytes()); d[116..124].copy_from_slice(&quote.to_le_bytes()); d[165..197].copy_from_slice(pool); d[293..325].copy_from_slice(coin_creator); r
}
pub fn ptx(slot: u32, idx: u32, evs: Vec<(u8, Vec<u8>)>, signer: Pk, keys: Vec<Pk>) -> PTx { PTx { slot: slot as u64, idx, t: 0, sig: [0; 64], signer, ok: !evs.is_empty(), err: None, err_ix: None, fee: 5_000, evs, keys, tmints: vec![] } }
/// a wallet the tape knows only by its id (pool::id)
pub fn wallet(id: u64) -> Pk { let mut k = [0u8; 32]; k[8..16].copy_from_slice(&id.to_le_bytes()); k }
fn pool_key(p: u32) -> Pk { let mut k = [0xB0u8; 32]; k[..4].copy_from_slice(&p.to_le_bytes()); k }
pub struct Tape { t: Vec<(u32, u32, u32)>, pt: Vec<u8>, pl: Vec<u8>, tb: Vec<u8>, uk: Vec<u64>, /// the same wallets' whole keys (IN_PREFIX.wk, tools/mk2p_wk.py; none: made from the id, and no trade names an account)
    wk: Vec<Pk>, mints: Vec<Pk>, at: usize, /// the last place of a pump tx in each slot, from slot .0 on (IN_PREFIX.nm): told as a do-nothing tx, as the live stream shows them
    nm: (u32, Vec<u32>) }
const PT: usize = 46; const PL: usize = 36; const TB: usize = 16;
impl Tape {
    /// what of it lies in slots from..to
    pub fn open(p: &str, from: u32, to: u32, mint: &dyn Fn(u64) -> Pk) -> std::io::Result<Tape> {
        let rd = |x: &str| std::fs::read(format!("{p}.{x}")); let (pt, pl, tb) = (rd("pt")?, rd("pl")?, rd("tb")?); let uk = rd("uk")?.chunks_exact(8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).collect(); let u4 = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap()); let uk: Vec<u64> = uk; let wk: Vec<Pk> = std::fs::read(format!("{p}.wk")).ok().map_or(vec![], |b| b.chunks_exact(32).map(|x| x.try_into().unwrap()).collect()); if !wk.is_empty() && (wk.len() != uk.len() || wk.iter().zip(&uk).any(|(k, u)| arbx::pool::id(k) != *u)) { return Err(std::io::Error::other("IN_PREFIX.wk does not fit IN_PREFIX.uk")); } let mints = pl.chunks_exact(PL).map(|x| mint(u64::from_le_bytes(x[8..16].try_into().unwrap()))).collect();
        // (slot, kind: 0 a pool opens, 1 a trade, 2 a try; the row): in the order of the chain as far as the tape knows it
        let mut t = Vec::new(); for (i, x) in pl.chunks_exact(PL).enumerate() { t.push((u4(x), 0, i as u32)); } for (i, x) in pt.chunks_exact(PT).enumerate() { t.push((u4(x), 1, i as u32)); } for (i, x) in tb.chunks_exact(TB).enumerate() { t.push((u4(x), 2, i as u32)); }
        t.retain(|x| x.0 >= from && x.0 < to); t.sort_by_key(|x| (x.0, x.1, if x.1 == 1 { let b = &pt[PT * x.2 as usize..]; (u16::from_le_bytes([b[4], b[5]]) as u32) << 8 | b[13] as u32 } else { 0 }, x.2)); let nm = std::fs::read(format!("{p}.nm")).ok().filter(|b| b.len() > 4).map_or((0, vec![]), |b| (u4(&b), b[4..].chunks_exact(4).map(u4).collect())); Ok(Tape { t, pt, pl, tb, uk, wk, mints, at: 0, nm })
    }
    pub fn len(&self) -> usize { self.t.len() }
    /// slot s: its txs to `f`
    pub fn slot(&mut self, s: u32, f: &mut dyn FnMut(PTx)) {
        let u4 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()); let f4 = |b: &[u8], o: usize| f32::from_bits(u4(b, o)); let f8 = |b: &[u8], o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        while let Some((x, k, r)) = self.t.get(self.at).copied().filter(|x| x.0 <= s) { self.at += 1; if x < s { continue; } let r = r as usize; match k {
            0 => { let b = &self.pl[PL * r..]; let c = wallet(u64::from_le_bytes(b[16..24].try_into().unwrap())); f(ptx(s, u4(b, 4), vec![(0, raw_create(&pool_key(r as u32), &self.mints[r], &arbx::gd::WSOL, &c, 206_900_000_000_000, 84_990_000_000))], [9; 32], vec![/* the pool's own token vault, as a real opening names it (the tape does not say the token's program: Token-2022) */ arbx::pda::ata(&pool_key(r as u32), &self.mints[r], &arbx::pda::TOKEN_2022)])); }
            1 => { let b = &self.pt[PT * r..]; let p = u16::from_le_bytes([b[6], b[7]]) as u32; let w = u4(b, 8) as usize; let u = self.wk.get(w).copied().unwrap_or_else(|| wallet(self.uk[w])); let mut raw = raw_trade(b[12] & 1 != 0, &pool_key(p), &u, f4(b, 18) as u64, f4(b, 22) as u64, f4(b, 26) as u64, f8(b, 30) as u64, f8(b, 38) as u64, 0, (f4(b, 14) as f64 * 1e4).round() as u64);
                // his token account, by the curve side's rule (ps100_replay: the wallet's key read backwards): the recorder keeps no accounts
                if !self.wk.is_empty() { let mut a = u; a.reverse(); raw[184..216].copy_from_slice(&a); } f(ptx(s, u16::from_le_bytes([b[4], b[5]]) as u32, vec![(b[13], raw)], [9; 32], vec![])); }
            _ => { let b = &self.tb[TB * r..]; f(ptx(s, 0, vec![], wallet(u64::from_le_bytes(b[8..16].try_into().unwrap())), vec![self.mints[u4(b, 4) as usize]])); }
        } }
        if let Some(i) = s.checked_sub(self.nm.0).and_then(|i| self.nm.1.get(i as usize)) { f(ptx(s, *i, vec![], [9; 32], vec![])); }
    }
    pub fn send(&mut self, s: u32, to: &crossbeam_channel::Sender<FeedMsg>, wait: bool) { self.slot(s, &mut |x| { let _ = if wait { to.send(Some((x, None))).is_ok() } else { to.try_send(Some((x, None))).is_ok() }; }); }
}
/// A DRY RUN HAS NO CHAIN to read the lookup table from: here is the answer of a read that finds it as it must be, for the address in the control file. Only the replay's loop calls this (`--sl1-replay-table`), and only a dry engine takes it
pub struct Tables;
impl Tables {
    pub fn read(p: &PsLive, slot: u64) {
        let Some(key) = p.mk2p.k.l.table.filter(|_| p.cfg.dry) else { return }; let addrs = arbx::markhor_alt::list(&p.user, p.cx68.allowlist).iter().map(|e| e.key).collect();
        *p.mk2p.tab.res.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok((arbx::buy_alt::Table { key, deactivation_slot: u64::MAX, last_extended_slot: 100, last_extended_start: 0, authority: None, addrs }, slot)));
    }
}
