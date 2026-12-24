// OUR OWN TRANSACTIONS AS THE NODE TELLS THEM: the second way to learn that an entry or an exit landed when the stream says nothing, and the
// wallet's own numbers for the record of a finished deposit. Reading only.
use crate::bot::Settled;
use crate::ev::{event, Tx, E};
use crate::feed::Msg;
use crate::ix::{Mine, Pool};
use crate::record::Story;
use anyhow::{bail, Context, Result};
use arbx::gd::{EV_CPI, PUMPSWAP};
use arbx::rpc::Rpc;
use arbx::tx::{b58, Pk};
use serde_json::{json, Value};
use std::time::Duration;

fn key(v: &Value) -> Option<Pk> { bs58::decode(v.as_str()?).into_vec().ok()?.try_into().ok() }
/// a node's getTransaction answer (encoding json) -> the message the stream would have brought, and the change of the first signer's lamports
pub fn message(v: &Value, sig: &[u8; 64]) -> Option<(Msg, i64)> {
    let (m, t) = (&v["meta"], &v["transaction"]["message"]);
    let mut keys: Vec<Pk> = t["accountKeys"].as_array()?.iter().map(key).collect::<Option<_>>()?;
    for k in ["writable", "readonly"] { keys.extend(m["loadedAddresses"][k].as_array().into_iter().flatten().filter_map(key)); }
    let ok = m["err"].is_null();
    let mut evs = Vec::new();
    if ok { for g in m["innerInstructions"].as_array().into_iter().flatten() { for i in g["instructions"].as_array().into_iter().flatten() {
        if i["programIdIndex"].as_u64().and_then(|k| keys.get(k as usize)) != Some(&*PUMPSWAP) { continue; }
        let Some(d) = i["data"].as_str().and_then(|d| bs58::decode(d).into_vec().ok()) else { continue };
        if d.len() > 16 && d[..8] == EV_CPI { evs.extend(event(&d[8..])); }
    } } }
    let bal = |k: &str| m[k][0].as_i64();
    let bt = v["blockTime"].as_u64().unwrap_or(0);
    Some((Msg { tx: Tx { slot: v["slot"].as_u64()?, idx: 0, sig: *sig, signer: keys[0], bt, t: 0, evs }, keys, ok, fee: m["fee"].as_u64()? }, bal("postBalances")? - bal("preBalances")?))
}
pub async fn transaction(rpc: &Rpc, sig: &[u8; 64]) -> Result<Option<(Msg, i64)>> {
    let v = rpc.call("getTransaction", json!([bs58::encode(sig).into_string(), {"encoding": "json", "commitment": "confirmed", "maxSupportedTransactionVersion": 0}])).await?;
    if v.is_null() { return Ok(None); }
    Ok(Some(message(&v, sig).context("a transaction this program cannot read")?))
}
/// which of these landed: (signature, slot, went through). The node's fastest answer (processed)
pub async fn landed(rpc: &Rpc, sigs: &[[u8; 64]]) -> Result<Vec<([u8; 64], u64, bool)>> {
    let v = rpc.call("getSignatureStatuses", json!([sigs.iter().map(|s| bs58::encode(s).into_string()).collect::<Vec<_>>()])).await?;
    Ok(sigs.iter().zip(v["value"].as_array().context("getSignatureStatuses: no list")?).filter(|(_, x)| !x.is_null()).map(|(s, x)| (*s, x["slot"].as_u64().unwrap_or(0), x["err"].is_null())).collect())
}
/// THE WALLET'S OWN NUMBERS for one deposit: every transaction that touched its provider-token account (nothing else ever does), and those that
/// touched our account of its coin and the coin's normal pool from the decision on. `other`: signatures that belong to another deposit
pub async fn settle(rpc: &Rpc, me: Pk, x: &Story, other: &rustc_hash::FxHashSet<String>) -> Result<Settled> {
    let k = |s: &str| -> Result<Pk> { bs58::decode(s).into_vec()?.try_into().ok().context("not an address") };
    let (pool, coin) = (k(&x.pool)?, k(&x.coin)?);
    let (side, norm) = (Pool::side(pool, coin), Pool::normal(coin));
    let mine = Mine::new(me, coin, &side);
    let from = x.decided.saturating_sub(5);
    let mut todo: Vec<(u64, String)> = Vec::new();
    for a in [mine.lp, mine.coin] {
        let v = rpc.call("getSignaturesForAddress", json!([b58(&a), {"limit": 1000, "commitment": "confirmed"}])).await?;
        for t in v.as_array().context("getSignaturesForAddress: no list")? {
            let (Some(s), Some(sl)) = (t["signature"].as_str(), t["slot"].as_u64()) else { continue };
            if sl >= from && !other.contains(s) && !todo.iter().any(|y| y.1 == s) { todo.push((sl, s.to_string())); }
        }
    }
    todo.sort();
    let mut r = Settled { pool, ..Default::default() };
    for (_, s) in todo {
        let sig: [u8; 64] = bs58::decode(&s).into_vec()?.try_into().ok().context("not a signature")?;
        let mut got = None;
        for i in 0..4 { if i > 0 { tokio::time::sleep(Duration::from_millis(400)).await; } if let Ok(Some(t)) = transaction(rpc, &sig).await { got = Some(t); break; } }
        let Some((m, change)) = got else { bail!("the node does not give transaction {s}") };
        // a gift from a stranger touches our accounts too, but we did not sign it
        if m.tx.signer != me { continue; }
        // the same coin in another pool of ours is another deposit
        if !(m.keys.contains(&mine.lp) || m.keys.contains(&side.pool) || (m.keys.contains(&mine.coin) && m.keys.contains(&norm.pool))) { continue; }
        r.change += change; r.fees += m.fee;
        if !m.ok { r.failed += 1; continue; }
        r.landed += 1;
        for e in &m.tx.evs { match e {
            E::Lp(l) if l.user == me && l.pool == pool => if l.deposit { r.in_slot = m.tx.slot; } else { r.out_slot = m.tx.slot; },
            E::Trade(t, _) if t.user == me && t.pool == norm.pool => r.sold_slot = m.tx.slot,
            _ => {}
        } }
        // tips are transfers of ours: what left the wallet besides the network's fee is in `change`; only the total is reported
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    if r.in_slot > 0 && r.out_slot == 0 { bail!("the node does not know our withdrawal yet"); }
    Ok(r)
}
