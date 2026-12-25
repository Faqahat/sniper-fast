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
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

/// THE NODES of the config, each of them by itself. One that hangs but still answers looks healthy to anybody who only waits for errors, and what
/// it says is old: the newest slot each of them has shown tells which one to believe
#[derive(Clone)]
pub struct Nodes { pub names: Vec<String>, each: Vec<Rpc>, order: Vec<Rpc>, slot: Arc<Vec<AtomicU64>> }
/// mainnet's first block: a node of another network has other slots, other blockhashes and none of our money
const GENESIS: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
impl Nodes {
    pub fn new(v: Vec<arbx::rpc::Endpoint>) -> Nodes {
        let n = v.len();
        // `with_failover` also gives every call 3 seconds, whatever the node does
        let order = (0..n).map(|i| { let mut o = v.clone(); o.rotate_left(i); Rpc::race(o).with_failover(true) }).collect();
        Nodes { names: v.iter().map(|e| e.name.clone()).collect(), each: v.iter().map(|e| Rpc::race(vec![e.clone()]).with_failover(true)).collect(), order, slot: Arc::new((0..n).map(|_| AtomicU64::new(0)).collect()) }
    }
    pub fn len(&self) -> usize { self.each.len() }
    /// one node alone
    pub fn one(&self, i: usize) -> Rpc { self.each[i].clone() }
    pub fn saw(&self, i: usize, slot: u64) { self.slot[i].fetch_max(slot, Relaxed); }
    pub fn slot(&self, i: usize) -> u64 { self.slot[i].load(Relaxed) }
    /// the first node that keeps up with the newest slot any of them has shown (20 slots: 4 seconds), the other one behind it for the calls it does
    /// not answer
    pub fn best(&self) -> usize { let top = (0..self.len()).map(|i| self.slot(i)).max().unwrap_or(0); (0..self.len()).find(|i| self.slot(*i) + 20 >= top).unwrap_or(0) }
    pub fn rpc(&self) -> Rpc { self.order[self.best()].clone() }
    /// is this node one of another network? (None: it does not say)
    pub async fn foreign(&self, i: usize) -> Option<bool> { self.each[i].call("getGenesisHash", json!([])).await.ok()?.as_str().map(|g| g != GENESIS) }
}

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
    Some((Msg { tx: Tx { slot: v["slot"].as_u64()?, idx: 0, sig: *sig, signer: keys[0], bt, t: 0, evs }, keys, ok, fee: m["fee"].as_u64()?, err: m["err"]["InstructionError"][1]["Custom"].as_u64().map(|e| e as u32) }, bal("postBalances")? - bal("preBalances")?))
}
pub async fn transaction(rpc: &Rpc, sig: &[u8; 64]) -> Result<Option<(Msg, i64)>> {
    let v = rpc.call("getTransaction", json!([bs58::encode(sig).into_string(), {"encoding": "json", "commitment": "confirmed", "maxSupportedTransactionVersion": 0}])).await?;
    if v.is_null() { return Ok(None); }
    Ok(Some(message(&v, sig).context("a transaction this program cannot read")?))
}
/// what a node says about one of our transactions. `sure`: its block is confirmed (two thirds of the network voted for it), the chain keeps it;
/// without that it stands in a block that can still be dropped
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landed { pub sig: [u8; 64], pub slot: u64, pub ok: bool, pub sure: bool }
/// which of these landed. The node's fastest answer (processed). `old`: also those it has to look up (its short memory holds about a minute)
pub async fn landed(rpc: &Rpc, sigs: &[[u8; 64]], old: bool) -> Result<Vec<Landed>> {
    let v = rpc.call("getSignatureStatuses", json!([sigs.iter().map(|s| bs58::encode(s).into_string()).collect::<Vec<_>>(), {"searchTransactionHistory": old}])).await?;
    Ok(sigs.iter().zip(v["value"].as_array().context("getSignatureStatuses: no list")?).filter(|(_, x)| !x.is_null()).map(|(s, x)| Landed { sig: *s, slot: x["slot"].as_u64().unwrap_or(0), ok: x["err"].is_null(), sure: matches!(x["confirmationStatus"].as_str(), Some("confirmed" | "finalized")) }).collect())
}
/// every transaction that touched an account from slot `from` on, the newest first: (signature, slot, did it go through). A node gives a thousand at
/// a time; an exit that was refused for an hour has more
async fn history(rpc: &Rpc, a: &Pk, from: u64) -> Result<Vec<(String, u64, bool)>> {
    let mut v: Vec<(String, u64, bool)> = Vec::new();
    let mut seen = rustc_hash::FxHashMap::<String, usize>::default();
    loop {
        let n = v.len();
        let mut q = json!({"limit": 1000, "commitment": "confirmed"});
        if let Some(l) = v.last() { q["before"] = json!(l.0); }
        let r = rpc.call("getSignaturesForAddress", json!([b58(a), q])).await?;
        let l = r.as_array().context("getSignaturesForAddress: no list")?;
        for t in l { let (Some(s), Some(sl)) = (t["signature"].as_str(), t["slot"].as_u64()) else { continue }; if sl < from { return Ok(v); } let ok = t["err"].is_null(); if let Some(k) = seen.get(s) { v[*k].2 |= ok; } else { seen.insert(s.to_string(), v.len()); v.push((s.to_string(), sl, ok)); } }
        // the last page, or a node that brings the same page again
        if l.len() < 1000 || v.len() == n || v.len() >= 50_000 { return Ok(v); }
    }
}
/// one of them, whole; a node that has just listed it may need a moment
async fn sure(rpc: &Rpc, s: &str) -> Result<(Msg, i64)> {
    let sig: [u8; 64] = bs58::decode(s).into_vec()?.try_into().ok().context("not a signature")?;
    for i in 0..4 { if i > 0 { tokio::time::sleep(Duration::from_millis(400)).await; } if let Ok(Some(t)) = transaction(rpc, &sig).await { return Ok(t); } }
    bail!("the node does not give transaction {s}")
}
/// WHOSE ARE THE COINS IN THE WALLET? Told by the transactions that WE signed on our account of this coin: what came out of side pools and was not sold
/// again. A stranger's gift is not signed by us and does not count
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ours { pub coins: u64, /** what those coins were worth, in lamports, when they came out of the pool: its other half was SOL of the same value */ pub was: u64, pub pool: Option<Pk>, /** nodes that did not tell their list of our transactions: what only they know is missing in `coins` */ pub deaf: Vec<String> }
#[allow(dead_code)]
pub async fn ours(rpc: &Rpc, me: Pk, coin: Pk) -> Result<Ours> { ours_of(&[rpc.clone()], me, coin).await }
/// the same from what ALL nodes know together: one that has forgotten, or that lags, leaves transactions out, and what is left out would make our coins a
/// gift, or a gift ours
pub async fn ours_of(rpcs: &[Rpc], me: Pk, coin: Pk) -> Result<Ours> {
    let (norm, mut o, mut left, mut out) = (Pool::normal(coin), Ours::default(), 0i128, (0u128, 0u128));
    let (mut v, mut bad) = (Vec::<(String, u64, bool)>::new(), None);
    for r in rpcs { match history(r, &arbx::pda::ata(&me, &coin, &arbx::pda::TOKEN_2022), 0).await {
        Ok(h) => for t in h { if let Some(x) = v.iter_mut().find(|x| x.0 == t.0) { x.2 |= t.2; } else { v.push(t); } },
        Err(e) => { o.deaf.push(r.names().join("/")); bad = Some(e); }
    } }
    // the account is there, so somebody opened it in a transaction: a node that knows none has forgotten, and may not call the coins a gift
    if v.is_empty() { if let Some(e) = bad { return Err(e); } bail!("{} no history of our account of this coin", if rpcs.len() > 1 { "the nodes have" } else { "the node has" }); }
    v.retain(|t| t.2);
    // the newest first, as one node lists them (the order inside a slot is the node's)
    v.sort_by(|a, b| b.1.cmp(&a.1));
    for (s, ..) in v.iter().rev() {
        let mut t = Err(anyhow::anyhow!("no node"));
        for r in rpcs { t = sure(r, s).await; if t.is_ok() { break; } }
        let (m, _) = t?;
        if m.tx.signer != me || !m.ok { continue; }
        for e in &m.tx.evs { match e {
            // the pool must be one of this coin: its account for the coin is named in the transaction
            E::Lp(l) if l.user == me && m.keys.contains(&Pool::side(l.pool, coin).quote_vault) => { left += if l.deposit { -(l.quote as i128) } else { l.quote as i128 }; o.pool = Some(l.pool); if !l.deposit { out = (l.base as u128, l.quote as u128); } }
            E::Trade(t, _) if t.user == me && !t.buy => if t.pool == norm.pool { left -= t.base as i128; } else if m.keys.contains(&Pool::side(t.pool, coin).quote_vault) { left += t.user_quote as i128; },
            _ => {}
        } }
    }
    o.coins = left.clamp(0, u64::MAX as i128) as u64;
    o.was = (out.0 * o.coins as u128 / out.1.max(1)) as u64;
    Ok(o)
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
    let mut have = rustc_hash::FxHashSet::default();
    for a in [mine.lp, mine.coin] { for (s, sl, _) in history(rpc, &a, from).await? { if !other.contains(&s) && have.insert(s.clone()) { todo.push((sl, s)); } } }
    todo.sort();
    let mut r = Settled { pool, ..Default::default() };
    for (_, s) in todo {
        let (m, change) = sure(rpc, &s).await?;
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
    if r.out_slot > 0 && r.sold_slot == 0 && x.sold_slot > 0 { bail!("the node does not know our sale yet"); }
    // our way out was seen, here or by the program itself: then there was a way in, and a node that does not know it has forgotten. "Nothing happened"
    // would be booked as no loss at all
    if r.in_slot == 0 && r.out_slot + r.sold_slot + x.out_slot + x.sold_slot > 0 { bail!("the node does not know our deposit any more"); }
    Ok(r)
}
