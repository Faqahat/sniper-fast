// =====================================================================================================================
// dip95 THE POOL ARM's transaction stream: its OWN Yellowstone subscription (account_include = the PumpSwap program; successful AND failed
// txs, votes out, processed commitment), never the engine's feeds: nothing runs until the arm's mode first leaves "off".
// It differs from GD's reader (`gd_tx`) in one point: a tx that landed OK without a PumpSwap event (a rival's "do nothing" try) is kept.
// A child module of feeds/grpc.rs: it shares the connection code and changes none of it.
// =====================================================================================================================
use super::*;
use crate::pool::PTx;

const WSOL: &str = "So11111111111111111111111111111111111111112";

/// one Yellowstone transaction update -> PTx (None: a vote, or a tx that does not name PumpSwap). Pure: unit-tested
pub fn pool_tx(u: UpdateTx, t: u64) -> Option<PTx> {
    let info = u.transaction?;
    if info.is_vote { return None; }
    let msg = info.transaction.as_ref()?.message.as_ref()?;
    let meta = info.meta.as_ref()?;
    let keys: Vec<Pk> = msg.account_keys.iter().chain(meta.loaded_writable_addresses.iter()).chain(meta.loaded_readonly_addresses.iter())
        .map(|k| <[u8; 32]>::try_from(k.as_slice()).unwrap_or([0u8; 32])).collect();
    let ok = meta.err.is_none();
    let mut evs = Vec::new();
    if ok {
        let pamm = *crate::gd::PUMPSWAP;
        if let Some(pi) = keys.iter().position(|k| *k == pamm).map(|p| p as u32) {
            let mut j = 0u8;
            for g in &meta.inner_instructions {
                for ix in &g.instructions {
                    if ix.program_id_index == pi && ix.data.len() > 16 && ix.data[..8] == crate::gd::EV_CPI { evs.push((j, ix.data[8..].to_vec())); j = j.saturating_add(1); }
                }
            }
        }
    }
    let mut tmints: Vec<Pk> = Vec::new();
    let mut last = "";
    for b in meta.pre_token_balances.iter().chain(&meta.post_token_balances) {
        if b.mint == last || b.mint == WSOL { continue; }
        last = &b.mint;
        if let Some(m) = hash32(&b.mint) { if !tmints.contains(&m) { tmints.push(m); } }
    }
    let sig: [u8; 64] = info.signature.as_slice().try_into().unwrap_or([0u8; 64]);
    Some(PTx { slot: u.slot, idx: info.index as u32, t, sig, signer: *keys.first()?, ok, err: meta.err.as_ref().and_then(|e| crate::feeds::custom_code(&e.err)),
        err_ix: meta.err.as_ref().and_then(|e| (e.err.get(0..4) == Some(&8u32.to_le_bytes()[..])).then(|| e.err.get(4).copied()).flatten()), fee: meta.fee, evs, keys, tmints })
}

/// the arm's subscription, once: every update through `pool_tx` into `sink` (false: stop). `lag`: the provider's created_at against our
/// clock, ns. The caller reconnects
pub async fn pool_once(url: &str, token: Option<&str>, header: Option<&str>, include: Vec<String>, sink: &mut (dyn FnMut(PTx, Option<i64>) -> bool + Send)) -> Result<()> {
    let mut grpc = tonic::client::Grpc::new(channel(url).await?).max_decoding_message_size(256 * 1024 * 1024);
    grpc.ready().await.context("service not ready")?;
    let filter = FilterTx { vote: Some(false), failed: None, account_include: include, ..Default::default() };
    let first = SubscribeRequest { transactions: HashMap::from([("pp1".to_string(), filter)]), commitment: Some(0), ..Default::default() };
    let ping = SubscribeRequest { ping: Some(Ping { id: 1 }), ..Default::default() };
    bidi(&mut grpc, "/geyser.Geyser/Subscribe", first, ping, token, header, |m: SubscribeUpdate| {
        let t = now_ns();
        let lag = m.created_at.as_ref().map(|c| t as i64 - (c.seconds * 1_000_000_000 + c.nanos as i64));
        let Some(u) = m.transaction else { return true };
        match pool_tx(u, t) { Some(x) => sink(x, lag), None => true }
    }).await
}

/// the update a provider would send for this tx (the tape replay and the tests: the engine's own decoder reads it back)
#[allow(clippy::too_many_arguments)]
pub fn synth(slot: u64, idx: u64, signer: Pk, ok: bool, custom: Option<u32>, fee: u64, names: &[Pk], evs: &[Vec<u8>]) -> UpdateTx {
    let mut keys: Vec<Vec<u8>> = vec![signer.to_vec()];
    keys.extend(names.iter().map(|k| k.to_vec()));
    keys.push(crate::gd::PUMPSWAP.to_vec());
    let pi = (keys.len() - 1) as u32;
    let ins: Vec<PbInnerIx> = evs.iter().map(|e| { let mut d = crate::gd::EV_CPI.to_vec(); d.extend(e); PbInnerIx { program_id_index: pi, data: d, ..Default::default() } }).collect();
    let err = (!ok).then(|| { let mut e = 8u32.to_le_bytes().to_vec(); e.push(3); e.extend(25u32.to_le_bytes()); e.extend(custom.unwrap_or(0).to_le_bytes()); PbTxError { err: e } });
    let meta = PbMeta { fee, err, inner_instructions: if ins.is_empty() { Vec::new() } else { vec![PbInnerIxs { index: 0, instructions: ins }] }, ..Default::default() };
    let msg = PbMessage { account_keys: keys, ..Default::default() };
    UpdateTx { transaction: Some(TxInfo { signature: vec![0u8; 64], is_vote: false, transaction: Some(PbTransaction { message: Some(msg), ..Default::default() }), meta: Some(meta), index: idx }), slot, bank_id: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: Pk = [7; 32];
    const M: Pk = [0xBB; 32];
    /// kept: a failed try (its error code), a tx that did nothing, the events in their order; out: votes; the token balances' mints
    #[test]
    fn dip95_pool_tx_keeps_every_try() {
        let x = pool_tx(synth(9, 4, W, false, Some(6004), 5_900, &[M], &[]), 77).unwrap();
        assert_eq!((x.slot, x.idx, x.t, x.signer, x.ok, x.err, x.err_ix, x.fee, x.evs.len()), (9, 4, 77, W, false, Some(6004), Some(3), 5_900, 0));
        assert!(x.keys.contains(&M));
        let x = pool_tx(synth(9, 5, W, true, None, 5_000, &[M], &[]), 0).unwrap();
        assert!(x.ok && x.evs.is_empty(), "landed, did nothing: GD's reader drops it, this one does not");
        assert!(super::super::gd_tx(synth(9, 5, W, true, None, 5_000, &[M], &[]), 0).is_none());
        let (e1, e2) = (vec![1u8; 40], vec![2u8; 50]);
        let x = pool_tx(synth(9, 6, W, true, None, 5_000, &[M], &[e1.clone(), e2.clone()]), 0).unwrap();
        assert_eq!(x.evs, vec![(0, e1.clone()), (1, e2)]);
        // a failed tx's events never count
        assert!(pool_tx(synth(9, 6, W, false, None, 5_000, &[M], &[e1]), 0).unwrap().evs.is_empty());
        let mut v = synth(9, 7, W, true, None, 5_000, &[M], &[]);
        v.transaction.as_mut().unwrap().is_vote = true;
        assert!(pool_tx(v, 0).is_none());
        let mut v = synth(9, 7, W, true, None, 5_000, &[], &[]);
        let bal = |m: &str| PbTokenBalance { mint: m.into(), ..Default::default() };
        let m = v.transaction.as_mut().unwrap().meta.as_mut().unwrap();
        m.pre_token_balances = vec![bal(super::WSOL), bal(&bs58::encode(M).into_string())]; m.post_token_balances = vec![bal(&bs58::encode(M).into_string()), bal("bad")];
        // the signer's own loaded addresses are named accounts too
        m.loaded_readonly_addresses = vec![vec![0xCC; 32]];
        let x = pool_tx(v, 0).unwrap();
        assert_eq!(x.tmints, vec![M]);
        assert!(x.keys.contains(&[0xCC; 32]));
    }
}
