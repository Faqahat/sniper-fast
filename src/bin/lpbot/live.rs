// LIVE: the state machine of bot.rs with the engine's senders, the engine's keystore loader and a read-only RPC beside it. It refuses to start
// without its own start flag, a size typed on the command line that covers the config's, and a wallet file the owner unlocks at the terminal.
use crate::bot::{Act, Bot, Facts, Lane, Lim, Out, Phase, Settled, DUST};
use crate::eyes::{Cfg, Core, Last};
use crate::facts::{self, Acc};
use crate::feed::{self, Msg, Once};
use crate::ix::Pool;
use crate::node::{self, Nodes};
use crate::pen::{self, News, Pen};
use crate::record::{Story, STOPPED};
use crate::watch::{self, now_ns, Grads};
use crate::Args;
use anyhow::{bail, Context, Result};
use arbx::rpc::Rpc;
use arbx::send;
use arbx::tx::{b58, Pk};
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Live {
    /// the wallet's address, its keystore file (the engine's v3 format; the passphrase is asked at the start), the RPC for reading
    pub wallet: String, pub wallet_keystore: String, pub rpc_url: String,
    /// a second node, asked when the first one does not answer (best from another company)
    pub rpc_backup_url: Option<String>,
    /// THE LIMITS OF THE TEST. All seven are needed: without one of them LIVE does not start (`limits`)
    pub deposit_sol: Option<f64>, pub max_total_sol: Option<f64>, pub max_open: Option<usize>, pub max_deposits: Option<u32>, pub loss_cap_sol: Option<f64>, pub max_exit_slots: Option<u64>, pub max_drop_pct: Option<f64>,
    /// coins whose graduation is more than 24 hours old or was not seen: false = only on paper
    #[serde(default)]
    pub allow_old_coins: bool,
    /// senders that only carry urgent exits
    #[serde(default)]
    pub exit_only: Vec<String>,
    pub keep_sol: Option<f64>, pub slip_bps: Option<u64>, pub slack_bps: Option<u64>, pub tries_in: Option<u32>, pub cu_price: Option<u64>, pub cu_urgent: Option<u64>, pub cu_price_max: Option<u64>, pub px_gap: Option<f64>, pub dump: Option<f64>, pub fall: Option<f64>, pub retry_ms: Option<u64>,
    /// a file whose existence means: leave every deposit and stop
    pub stop_file: Option<String>,
    #[serde(rename = "send", default)]
    pub sends: Vec<arbx::config::SendPath>,
}
/// THE HARD CEILING of this first version, whatever the config says
pub const MAX_DEPOSIT_SOL: f64 = 1.0;

/// and a deposit the ledger does not know, whose SOL half is worth less than this, is not one of ours either (lamports)
const GIFT: u64 = 5_000_000;
/// an answer this many slots behind the newest slot we know of comes from a node that hangs
pub const STALE: u64 = 60;

fn lam(x: f64) -> u64 { (x * 1e9).round() as u64 }
pub fn limits(l: &Live, allowed: f64) -> Result<Lim> {
    let d = Lim::default();
    let missing: Vec<&str> = [("deposit_sol", l.deposit_sol.is_none()), ("max_total_sol", l.max_total_sol.is_none()), ("max_open", l.max_open.is_none()), ("max_deposits", l.max_deposits.is_none()), ("loss_cap_sol", l.loss_cap_sol.is_none()), ("max_exit_slots", l.max_exit_slots.is_none()), ("max_drop_pct", l.max_drop_pct.is_none())].iter().filter(|x| x.1).map(|x| x.0).collect();
    if !missing.is_empty() { bail!("LIVE does not start without every limit of the test in [live]. Missing: {}", missing.join(", ")); }
    let (dep, total, cap, open, count, late, drop) = (l.deposit_sol.unwrap(), l.max_total_sol.unwrap(), l.loss_cap_sol.unwrap(), l.max_open.unwrap(), l.max_deposits.unwrap(), l.max_exit_slots.unwrap(), l.max_drop_pct.unwrap());
    let ok = |x: f64| x.is_finite() && x > 0.0;
    if !ok(dep) || !ok(total) || !ok(cap) || !ok(drop) { bail!("deposit_sol, max_total_sol, loss_cap_sol and max_drop_pct must be above 0"); }
    if dep < 0.02 { bail!("deposit_sol {dep} is under 0.02: the fixed costs would eat it"); }
    if dep > MAX_DEPOSIT_SOL { bail!("deposit_sol {dep} is above this version's ceiling of {MAX_DEPOSIT_SOL} SOL"); }
    if total < dep { bail!("max_total_sol is smaller than deposit_sol"); }
    if !ok(allowed) || total > allowed { bail!("--max-sol {allowed} does not cover the config's max_total_sol {total}"); }
    if open == 0 || open > 20 || count == 0 || count > 1_000 || late == 0 || late > 1_000 || drop > 50.0 { bail!("a limit of the test is out of its range (max_open 1 to 20, max_deposits 1 to 1000, max_exit_slots 1 to 1000, max_drop_pct up to 50)"); }
    if cap > total { bail!("loss_cap_sol {cap} is more than max_total_sol {total}: it could never stop anything in time"); }
    // every open deposit must be able to pay for its way out
    let need = 0.02 * open as f64;
    let keep = l.keep_sol.unwrap_or(need);
    if !ok(keep) || keep < need { bail!("keep_sol {keep} is too little for the exits of {open} open deposits: at least {need}"); }
    let k = Lim { a: lam(dep), total: lam(total), loss_cap: lam(cap), max_open: open, max_deposits: count, max_exit_slots: late, max_drop: drop / 100.0, exit_only: l.exit_only.clone(), keep: lam(keep), slip_bps: l.slip_bps.unwrap_or(d.slip_bps), slack_bps: l.slack_bps.unwrap_or(d.slack_bps), tries_in: l.tries_in.unwrap_or(d.tries_in),
        cu_price: l.cu_price.unwrap_or(d.cu_price), cu_urgent: l.cu_urgent.unwrap_or(d.cu_urgent), cu_price_max: l.cu_price_max.unwrap_or(d.cu_price_max), px_gap: l.px_gap.unwrap_or(d.px_gap), dump: l.dump.unwrap_or(d.dump), fall: l.fall.unwrap_or(d.fall), retry_ns: l.retry_ms.map_or(d.retry_ns, |m| m * 1_000_000), ..d };
    if k.slip_bps > 1_000 || k.slack_bps > 1_000 || !(0.005..0.5).contains(&k.px_gap) || !(0.01..0.9).contains(&k.dump) || !(0.01..0.9).contains(&k.fall) || k.retry_ns < 200_000_000 || k.tries_in == 0 || k.tries_in > 10 { bail!("a limit is out of its range"); }
    let names: Vec<&str> = l.sends.iter().filter(|s| s.enabled).map(|s| s.name.as_str()).collect();
    if let Some(x) = l.exit_only.iter().find(|x| !l.sends.iter().any(|s| s.name == **x)) { bail!("exit_only names \"{x}\", but there is no such [[live.send]]"); }
    if !names.is_empty() && names.iter().all(|n| l.exit_only.iter().any(|x| x == n)) { bail!("every sender is in exit_only: nothing is left for the entries"); }
    Ok(k)
}
/// the nodes of the config: each by itself, and the best one with the other behind it
pub fn nodes(l: &Live) -> Result<Nodes> {
    let end = |name: &str, url: &str| -> Result<arbx::rpc::Endpoint> { Ok(arbx::rpc::Endpoint { name: name.into(), url: arbx::config::expand(url).with_context(|| format!("{name}: its address names a variable that is not set"))?, bearer: None }) };
    let mut v = vec![end("rpc_url", &l.rpc_url)?];
    if let Some(b) = l.rpc_backup_url.as_ref().filter(|b| !b.is_empty()) { v.push(end("rpc_backup_url", b)?); }
    Ok(Nodes::new(v))
}
pub fn rpc(l: &Live) -> Result<Rpc> { Ok(nodes(l)?.rpc()) }
/// the head of the two program accounts and of PumpSwap's configuration (its switches): what speaks against new deposits
pub async fn programs(rpc: &Rpc) -> Result<Vec<String>> {
    let mut k = facts::program_keys(); k.push(*arbx::gd::GLOBAL_CONFIG);
    let a: Vec<Acc> = rpc.accounts_slice(&k, 0, 57).await?.1.into_iter().map(acc).collect();
    Ok(facts::programs(&a).into_iter().chain(a.last().and_then(facts::switches)).collect())
}
fn acc(a: Option<arbx::rpc::Account>) -> Acc { a.map(|a| (a.owner, a.data)) }
/// PumpSwap's buy-back wallets as its configuration names them now
pub async fn buybacks(rpc: &Rpc) -> Option<[Pk; 8]> { facts::buybacks(&rpc.accounts(&[*arbx::gd::GLOBAL_CONFIG]).await.ok()?.1.into_iter().next().map(acc)?) }
/// the accounts of a pool and its coin, judged; asked again at once when PumpSwap has other buy-back wallets than `bb`
pub async fn read_facts(rpc: &Rpc, pool: &Pk, coin: &Pk, mut bb: [Pk; 8]) -> Result<(u64, Vec<Acc>, Facts)> {
    loop {
        let (slot, a) = rpc.accounts(&facts::keys_of(pool, coin, &bb)).await?;
        let a: Vec<Acc> = a.into_iter().map(acc).collect();
        let f = facts::judge_of(pool, coin, &a, slot, &bb);
        match f.bb { Some(l) if l != bb => bb = l, _ => return Ok((slot, a, f)) }
    }
}

/// every Token-2022 account of the wallet with something in it: (mint, amount), and the slot of the answer. Only the accounts this program uses: a
/// stranger can open a second one for the same coin in our name, and what lies there cannot be moved like ours
pub async fn holdings(rpc: &Rpc, me: &Pk) -> Result<(u64, Vec<(Pk, u64)>)> {
    let r = rpc.call("getTokenAccountsByOwner", json!([b58(me), {"programId": b58(&arbx::pda::TOKEN_2022)}, {"encoding": "base64", "commitment": "confirmed"}])).await?;
    let mut v = Vec::new();
    for a in r["value"].as_array().context("getTokenAccountsByOwner: no list")? {
        let d = a["account"]["data"][0].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).context("a token account without data")?;
        if d.len() < 72 { continue; }
        let (mint, n): (Pk, u64) = (d[..32].try_into().unwrap(), u64::from_le_bytes(d[64..72].try_into().unwrap()));
        if n > 0 && a["pubkey"].as_str().is_none_or(|k| k == b58(&arbx::pda::ata(me, &mint, &arbx::pda::TOKEN_2022))) { v.push((mint, n)); }
    }
    Ok((r["context"]["slot"].as_u64().unwrap_or(0), v))
}
/// token accounts and mints read BY ADDRESS, as they are in a confirmed block (`Rpc::accounts` reads the newest one, which can still be dropped)
pub async fn by_address(rpc: &Rpc, keys: &[Pk]) -> Result<(u64, Vec<Option<Vec<u8>>>)> {
    let (mut out, mut slot) = (Vec::with_capacity(keys.len()), u64::MAX);
    for c in keys.chunks(100) {
        let r = rpc.call("getMultipleAccounts", json!([c.iter().map(b58).collect::<Vec<_>>(), {"encoding": "base64", "commitment": "confirmed"}])).await?;
        let v = r["value"].as_array().filter(|v| v.len() == c.len()).context("getMultipleAccounts: not what was asked for")?;
        slot = slot.min(r["context"]["slot"].as_u64().unwrap_or(0));
        out.extend(v.iter().map(|a| a["data"][0].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok())));
    }
    Ok((slot, out))
}
fn amount(d: &Option<Vec<u8>>, mint: &Pk) -> Option<u64> { d.as_ref().filter(|d| d.len() >= 72 && d[..32] == mint[..]).map(|d| u64::from_le_bytes(d[64..72].try_into().unwrap())) }
/// what lies in our account of `mint` (None: the node does not know the account), and the slot of the answer
pub async fn in_account(rpc: &Rpc, me: &Pk, mint: &Pk) -> Result<(u64, Option<u64>)> { let (s, a) = by_address(rpc, &[arbx::pda::ata(me, mint, &arbx::pda::TOKEN_2022)]).await?; Ok((s, amount(&a[0], mint))) }
/// WHAT ONE NODE SHOWS OF THE WALLET. Its list can be empty while everything is there (the list is an index of its own, and it can be broken or not built
/// yet): so our own two accounts of every deposit we know of are read by address as well, and they decide. `blind`: pools of which this node did
/// not show that (no answer, or it does not even know the pool's provider token): an empty list proves nothing about them
pub struct Held { pub slot: u64, pub have: Vec<(Pk, u64)>, pub blind: Vec<Pk> }
/// `ask`: the pools we know of, with their coin (None: only the provider tokens)
pub async fn holds(rpc: &Rpc, me: &Pk, ask: &[(Pk, Option<Pk>)]) -> Result<Held> {
    let t = |m: &Pk| arbx::pda::ata(me, m, &arbx::pda::TOKEN_2022);
    let mints: Vec<[Pk; 2]> = ask.iter().map(|(p, c)| { let l = crate::ix::lp_mint(p); [l, c.unwrap_or(l)] }).collect();
    let keys: Vec<Pk> = mints.iter().flat_map(|m| [m[0], t(&m[0]), t(&m[1])]).collect();
    let (list, own) = tokio::join!(holdings(rpc, me), async { if keys.is_empty() { Ok((u64::MAX, Vec::new())) } else { by_address(rpc, &keys).await } });
    let (mut slot, mut have) = list?;
    let mut blind = Vec::new();
    match own {
        Err(_) => blind = ask.iter().map(|a| a.0).collect(),
        Ok((s, a)) => {
            slot = slot.min(s);
            for ((m, a), (pool, _)) in mints.iter().zip(a.chunks(3)).zip(ask) {
                if a[0].is_none() { blind.push(*pool); }
                for k in 0..2 { if let Some(n) = amount(&a[k + 1], &m[k]) { have.retain(|h| h.0 != m[k]); if n > 0 { have.push((m[k], n)); } } }
            }
        }
    }
    Ok(Held { slot, have, blind })
}
/// one open deposit as the chain shows it
pub struct Found { pub coin: Pk, pub side: Pool, pub creator: Pk, pub st: crate::plan::St, pub lp: u64, pub coins: u64, pub facts: Facts, pub norm: Option<(Pk, Last)>, pub slot: u64,
    /// the wallet that opened the pool holds none of its provider tokens any more
    pub left: bool }
/// AFTER A RESTART: the chain is asked, not a file: provider tokens name their pool (its address is the mint's authority), the pool names the rest
/// `known`: (pool, coin) of the deposits the ledger still names: coins of theirs without provider tokens were withdrawn but not sold yet
#[allow(dead_code)]
pub async fn recover(rpc: &Rpc, me: &Pk, known: &[(Pk, Pk)]) -> Result<Vec<Found>> { Ok(recover_at(rpc, me, known, &[]).await?.found) }
/// what one node shows of open deposits. `gifts`: pools with provider tokens that lie in the wallet and are not ours. `blind`: see `Held`
pub struct Chain { pub at: u64, pub found: Vec<Found>, pub gifts: Vec<Pk>, pub blind: Vec<Pk> }
/// the same with the slot of the node's answer. `also`: more pools whose provider tokens are read by address
pub async fn recover_at(rpc: &Rpc, me: &Pk, known: &[(Pk, Pk)], also: &[Pk]) -> Result<Chain> {
    let ask: Vec<(Pk, Option<Pk>)> = known.iter().map(|k| (k.0, Some(k.1))).chain(also.iter().map(|p| (*p, None))).collect();
    let Held { slot: at, have, blind } = holds(rpc, me, &ask).await?;
    let (mut out, mut gifts) = (Vec::new(), Vec::new());
    let done = |found, gifts, blind| Ok(Chain { at, found, gifts, blind });
    if have.is_empty() { return done(out, gifts, blind); }
    let of = |m: &Pk| have.iter().find(|h| h.0 == *m).map_or(0, |h| h.1);
    // the pools we know of need nobody to tell whose provider tokens these are
    let mut todo: Vec<(Pk, u64)> = Vec::new();
    for (pool, coin) in &ask { let lp = of(&crate::ix::lp_mint(pool)); if !todo.iter().any(|t| t.0 == *pool) && (lp >= DUST || coin.is_some_and(|c| of(&c) > 0)) { todo.push((*pool, if lp >= DUST { lp } else { 0 })); } }
    let rest: Vec<(Pk, u64)> = have.iter().filter(|h| !ask.iter().any(|a| crate::ix::lp_mint(&a.0) == h.0)).copied().collect();
    if !rest.is_empty() {
        let (_, mints) = rpc.accounts(&rest.iter().map(|h| h.0).collect::<Vec<_>>()).await?;
        for ((mint, lp), m) in rest.iter().zip(mints) {
            let Some(m) = m.filter(|m| m.data.len() >= 82 && m.data[0] == 1) else { continue };
            let pool: Pk = m.data[4..36].try_into().unwrap();
            if crate::ix::lp_mint(&pool) == *mint && *lp >= DUST { todo.push((pool, *lp)); }
        }
    }
    if todo.is_empty() { return done(out, gifts, blind); }
    let (_, pools) = rpc.accounts(&todo.iter().map(|t| t.0).collect::<Vec<_>>()).await?;
    let mut bb = crate::ix::buybacks();
    for ((pool, lp), a) in todo.into_iter().zip(pools) {
        let ours = known.iter().any(|k| k.0 == pool);
        let Some(p) = facts::pool(&acc(a)) else { if ours { bail!("our pool {} cannot be read", b58(&pool)); } continue };
        // ANYBODY can send us provider tokens. Those of a pool this program never enters (not SOL / coin) are not ours, and must not keep us
        // from finding our own deposits
        if p.base != *arbx::gd::WSOL { gifts.push(pool); continue; }
        let (side, coin, npool) = (Pool::side(pool, p.quote), p.quote, Pool::normal(p.quote));
        let (slot, a, f) = read_facts(rpc, &pool, &coin, bb).await?;
        if let Some(l) = f.bb { bb = l; }
        let Some(st) = facts::state(&p, &a[20], &a[21], (25, 5, 0)) else { if ours { bail!("the vaults of our pool {} cannot be read", b58(&pool)); } continue };
        if !ours && lp > 0 && st.pays(lp).0 < GIFT { gifts.push(pool); continue; }
        // does the operator still hold his provider tokens?
        let (_, o) = rpc.accounts(&[arbx::pda::ata(&p.creator, &side.lp_mint, &arbx::pda::TOKEN_2022)]).await?;
        let his = o.into_iter().next().flatten().filter(|x| x.data.len() >= 72).map_or(0, |x| u64::from_le_bytes(x.data[64..72].try_into().unwrap()));
        let norm = facts::pool(&a[2]).and_then(|q| facts::state(&q, &a[22], &a[23], (20, 5, 5))).map(|s| (npool.pool, Last { slot, base: s.base, quote: s.quote, virt: s.virt, lp: s.lp, proto: s.proto, cr: s.cr, ..Default::default() }));
        let coins = of(&coin);
        out.push(Found { coin, side, creator: p.creator, st, lp, coins, facts: f, norm, slot, left: his == 0 });
    }
    done(out, gifts, blind)
}
/// WHAT ALL NODES TOGETHER SAY about open deposits: the answer of the newest slot; with `prove` also what only another one shows. `doubt`: why nobody may
/// call the wallet empty after it (a node did not answer, hangs, or says something else; `prove`: every node must have gone on in the meantime)
pub struct Word { pub found: Vec<Found>, pub doubt: Option<String> }
pub async fn word(n: &Nodes, me: &Pk, known: &[(Pk, Pk)], prove: bool) -> Result<Word> {
    let mut before = Vec::new();
    if prove { for i in 0..n.len() { before.push(n.one(i).slot().await.unwrap_or(0)); } tokio::time::sleep(Duration::from_millis(1500)).await; }
    let (mut all, mut doubt): (Vec<Chain>, Vec<String>) = (Vec::new(), Vec::new());
    let mut last = None;
    for i in 0..n.len() {
        match recover_at(&n.one(i), me, known, &[]).await {
            Ok(x) => {
                n.saw(i, x.at);
                if prove && n.one(i).slot().await.unwrap_or(0) <= before[i] { doubt.push(format!("{} stands still at one slot", n.names[i])); }
                if x.blind.iter().any(|p| !x.found.iter().any(|f| f.side.pool == *p)) { doubt.push(format!("{} does not show the accounts of a deposit the ledger names", n.names[i])); }
                all.push(x);
            }
            Err(e) => { doubt.push(format!("{} does not answer", n.names[i])); last = Some(e); }
        }
    }
    let (Some(lo), Some(hi)) = (all.iter().map(|x| x.at).min(), all.iter().map(|x| x.at).max()) else { return Err(last.unwrap_or_else(|| anyhow::anyhow!("no node"))) };
    if hi - lo > STALE { doubt.push(format!("one node is {} slots behind the other", hi - lo)); }
    let set = |v: &[Found]| -> Vec<Pk> { let mut k: Vec<Pk> = v.iter().map(|f| f.side.pool).collect(); k.sort_unstable(); k };
    if all.iter().any(|x| set(&x.found) != set(&all[0].found)) { doubt.push("the nodes do not say the same".into()); }
    let k = all.iter().position(|x| x.at == hi).unwrap_or(0);
    let mut found = all.swap_remove(k).found;
    if prove { for f in all.into_iter().filter(|x| x.at + STALE >= hi).flat_map(|x| x.found) { if !found.iter().any(|g| g.side.pool == f.side.pool) { found.push(f); } } }
    Ok(Word { found, doubt: (!doubt.is_empty()).then(|| doubt.join(", ")) })
}
/// IS THE WALLET EMPTY? Only when one and the same node, asked by itself, has shown it empty twice with ten new slots in between: one that stands
/// still can say what it likes, for as long as it likes, and so can two of them that stand still at different slots. Any node that shows a deposit
/// starts it all over
#[derive(Default)]
pub struct Empty { first: Vec<(usize, u64)>, pub at: Option<Instant> }
impl Empty {
    pub fn look(&mut self, node: usize, slot: u64, empty: bool) {
        if !empty { *self = Empty::default(); return; }
        match self.first.iter().find(|x| x.0 == node) { None => self.first.push((node, slot)), Some(x) if slot >= x.1 + 10 => self.at = Some(Instant::now()), _ => {} }
    }
}
/// the ledger names a deposit that the chain does not show: sold in the meantime, or the nodes hang
pub fn lost_sight(ledger: &[(Pk, Pk)], found: &[Found]) -> bool { ledger.iter().any(|k| !found.iter().any(|f| f.side.pool == k.0)) }
/// what ONE node shows of the wallet now: (pool, provider tokens, coins) of the open deposits, of the pools in `also` and of every other pool with
/// provider tokens of ours; `blind`: see `Held`
pub struct Seen { pub slot: u64, pub held: Vec<(Pk, u64, u64)>, pub blind: Vec<Pk> }
pub async fn look_now(rpc: &Rpc, me: &Pk, open: &[(Pk, Pk)], also: &[Pk]) -> Result<Seen> {
    let ask: Vec<(Pk, Option<Pk>)> = open.iter().map(|o| (o.0, Some(o.1))).chain(also.iter().map(|p| (*p, None))).collect();
    let h = holds(rpc, me, &ask).await?;
    let of = |m: &Pk| h.have.iter().find(|h| h.0 == *m).map_or(0, |h| h.1);
    let lps: Vec<Pk> = ask.iter().map(|a| crate::ix::lp_mint(&a.0)).collect();
    let mut v: Vec<(Pk, u64, u64)> = open.iter().zip(&lps).map(|((pool, coin), l)| (*pool, of(l), of(coin))).collect();
    v.extend(also.iter().zip(&lps[open.len()..]).map(|(pool, l)| (*pool, Some(of(l)).filter(|n| *n >= DUST).unwrap_or(0), 0)));
    let rest: Vec<Pk> = h.have.iter().map(|h| h.0).filter(|m| !open.iter().any(|o| o.1 == *m) && !lps.contains(m)).collect();
    if !rest.is_empty() {
        let (_, a) = rpc.accounts(&rest).await?;
        for (m, a) in rest.iter().zip(a) { if let Some(a) = a.filter(|a| a.data.len() >= 82 && a.data[0] == 1) { let pool: Pk = a.data[4..36].try_into().unwrap(); if crate::ix::lp_mint(&pool) == *m && of(m) >= DUST { v.push((pool, of(m), 0)); } } }
    }
    Ok(Seen { slot: h.slot, held: v, blind: h.blind })
}
/// WHAT ALL NODES THAT ANSWERED SAY TOGETHER about each pool: (pool, provider tokens, coins, slot), and which node showed it. MORE than the book has is
/// believed from one of them, at its own slot. LESS, or nothing at all, only when every one of them says so, and at least one of them has read our
/// accounts by address; then the slot is the oldest of them all. `book`: what we think of the deposits that are open
pub fn together(book: &[(Pk, u64, u64)], all: &[(usize, Seen)]) -> Vec<((Pk, u64, u64, u64), usize)> {
    let Some(low) = all.iter().map(|a| a.1.slot).min() else { return Vec::new() };
    let mut out: Vec<((Pk, u64, u64, u64), usize)> = Vec::new();
    for (i, s) in all { for h in &s.held { match out.iter_mut().find(|o| o.0.0 == h.0) {
        None => out.push(((h.0, h.1, h.2, s.slot), *i)),
        Some(o) => if (h.1, h.2, s.slot) > (o.0.1, o.0.2, o.0.3) { *o = ((h.0, h.1, h.2, s.slot), *i); },
    } } }
    out.retain_mut(|(h, _)| {
        let less = (h.1, h.2) == (0, 0) || book.iter().any(|b| b.0 == h.0 && (h.1, h.2) < (b.1, b.2));
        if less { h.3 = low; }
        !less || all.iter().any(|a| !a.1.blind.contains(&h.0))
    });
    out
}
pub fn known(saved: &Value) -> Vec<(Pk, Pk)> {
    let k = |v: &Value| -> Option<Pk> { bs58::decode(v.as_str()?).into_vec().ok()?.try_into().ok() };
    saved["open"].as_array().into_iter().flatten().filter_map(|o| Some((k(&o["pool"])?, k(&o["coin"])?))).collect()
}
/// put what was found into the bot; a pool the operator has left in the meantime is left at once
pub fn take_over(bot: &mut Bot, found: Vec<Found>, saved: &Value, now: u64) {
    let fresh = bot.pos.is_empty();
    for f in found {
        if let Some((k, l)) = f.norm { bot.core.last.entry(k).or_insert(l); }
        let old = saved["open"].as_array().into_iter().flatten().find(|o| o["pool"].as_str() == Some(&b58(&f.side.pool)));
        if let Some(l) = f.facts.bb { bot.set_bb(l); }
        // the money side, as the ledger had it when the deposit looked as it does now: before the exits that nobody had confirmed yet, or behind one
        // of them (`since`). Provider tokens or coins that never were in the ledger: something happened that nobody wrote down
        let paid = old.and_then(|o| std::iter::once(json!([o["lp"], o["coins"], o["flow"]])).chain(o["since"].as_array().into_iter().flatten().cloned())
            .find(|x| x[0].as_u64() == Some(f.lp) && (f.lp > 0 || x[1].as_u64() == Some(f.coins))).and_then(|x| x[2].as_i64()));
        let high = old.and_then(|o| o["high"].as_f64()).unwrap_or(0.0);
        if let Some(b) = old.and_then(|o| o["bag"].as_u64()) { bot.core.bags.insert(f.coin, b); }
        // the most provider tokens the pool had while we watched: he may have taken out a part of his while we were down
        let sup = old.and_then(|o| o["sup"].as_u64()).unwrap_or(0).max(f.st.sup);
        let part = sup.saturating_sub(f.st.sup) as f64 > crate::eyes::PARTS * sup as f64;
        let alone = f.lp > 0 && (f.left || part || f.lp as f64 > 0.3 * f.st.sup as f64);
        bot.log.push(json!({"ev": "deposit found at the start", "pool": b58(&f.side.pool), "coin": b58(&f.coin), "lp": f.lp, "coins": f.coins, "our_share": f.lp as f64 / f.st.sup.max(1) as f64, "flow": paid}));
        let mut x: Story = old.and_then(|o| serde_json::from_value(o["story"].clone()).ok()).unwrap_or_default();
        if let Some(k) = bot.unsettled.iter().position(|y| y.pool == b58(&f.side.pool)) { x = bot.unsettled.remove(k); } // it landed after all
        if let Some(k) = bot.pos.iter().position(|p| p.side.pool == f.side.pool && p.phase == Phase::Done) { x = bot.pos.remove(k).story; }
        let known = x.a > 0;
        // it counts, once: also one that was taken for a deposit that never landed
        if bot.found_again(&f.side.pool).map_or(!known, |counted| !counted) { bot.used += 1; }
        if !known { x = Story { n: bot.begun + 1, pool: b58(&f.side.pool), coin: b58(&f.coin), kind: "?".into(), a: bot.lim.a, ..Default::default() }; bot.begun += 1; }
        if x.in_slot == 0 { x.in_slot = f.slot; }
        if alone && x.his_slot == 0 { x.down = true; }
        // nobody knows what went in: never a gain by mistake
        let flow = paid.unwrap_or_else(|| { x.dark = true; -(x.a as i64) });
        let (pool, now_sup) = (f.side.pool, f.st.sup);
        bot.adopt(high, f.coin, f.side, f.creator, f.st, f.lp, f.coins, flow, f.slot, f.facts, x);
        if let Some(o) = bot.core.ops.iter_mut().find(|o| o.pool == pool && o.gone.is_none()) { (o.sup_top, o.out.sum, o.out_now.sum) = (sup, sup - now_sup, sup - now_sup); }
        let i = bot.pos.len() - 1;
        if alone { bot.leave(i, "the operator left while this program was down", true, now, now); bot.judge_exit(i); }
        if !known { bot.halt("a deposit that is not in this folder's ledger was found in the wallet"); }
    }
    // what the ledger calls open and the chain does not know: it never landed, or it was closed in our last moments. Its transactions will tell
    let gone: Vec<Story> = saved["open"].as_array().into_iter().flatten().chain(saved["unsettled"].as_array().into_iter().flatten().filter(|_| fresh)).filter_map(|o| serde_json::from_value::<Story>(if o["story"].is_object() { o["story"].clone() } else { o.clone() }).ok()).filter(|x| x.a > 0 && !bot.pos.iter().any(|p| b58(&p.side.pool) == x.pool)).collect();
    if fresh { bot.unsettled.extend(gone); }
}

/// a deposit the nodes did not show at the start and show now: the ledger's own numbers of it, when it was not touched since
pub fn found_late(bot: &mut Bot, found: Vec<Found>, saved: &Value, now: u64) {
    let v: Vec<Value> = saved["open"].as_array().into_iter().flatten().filter(|o| found.iter().any(|f| o["pool"].as_str() == Some(&b58(&f.side.pool))) && bot.unsettled.iter().any(|x| o["pool"].as_str() == Some(&x.pool))).cloned().collect();
    take_over(bot, found, &json!({"open": v}), now)
}
/// what the test's folder says before anything is opened: the ledger (None: a new test) and why nothing new may go in
pub struct Folder { pub saved: Value, pub leave_only: Option<String> }
pub fn folder(dir: &Path, wallet: &str, new_test: bool, stop_file: &Path) -> Result<Folder> {
    let p = dir.join("ledger.json");
    let saved = match std::fs::read_to_string(&p) {
        Ok(s) => Some(serde_json::from_str::<Value>(&s).with_context(|| format!("{} cannot be read: it holds the count of deposits and the losses so far. Do not delete it. IF A DEPOSIT MAY BE OPEN: make the stop file {} and START NOW with a new folder (--out ANOTHER_FOLDER --new-test). That start finds the deposit on the chain and only leaves it. Then `lpbot sell-coins`: coins that were out of a pool and not sold yet are only found by that", p.display(), stop_file.display()))?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| p.display().to_string()),
    };
    match (&saved, new_test) {
        (None, false) => bail!("{} holds no test yet. The first start of a test needs --new-test: the count of deposits and the losses start at zero there. If a test was running, start in ITS folder", dir.display()),
        (Some(_), true) => bail!("{} holds a test already: start without --new-test (it goes on counting), or take a new folder for a new test", dir.display()),
        _ => {}
    }
    if let Some(s) = &saved { if s["wallet"].as_str().is_some_and(|w| w != wallet) { bail!("the ledger in {} belongs to the wallet {}, the config names {wallet}", dir.display(), s["wallet"]); } }
    let leave_only = if let Ok(s) = std::fs::read_to_string(dir.join(STOPPED)) { Some(format!("stopped for good: {}", s.lines().next().unwrap_or("?"))) }
        else if stop_file.exists() { Some(format!("the stop file {} is there", stop_file.display())) } else { None };
    Ok(Folder { saved: saved.unwrap_or(Value::Null), leave_only })
}
/// the sums of an earlier start: they go on counting
pub fn resume(bot: &mut Bot, saved: &Value) {
    bot.realized = saved["realized"].as_i64().unwrap_or(0);
    bot.used = saved["deposits"].as_u64().unwrap_or(0) as u32;
    bot.begun = saved["begun"].as_u64().unwrap_or(0).max(bot.used as u64) as u32;
    bot.balance0 = saved["balance_start"].as_u64();
}
/// to the disk and nowhere else before this returns: an entry goes out only behind it
pub fn write_ledger(dir: &Path, v: &Value, sync: bool) -> Result<()> {
    let (p, t) = (dir.join("ledger.json"), dir.join("ledger.tmp"));
    let mut f = std::fs::File::create(&t)?;
    f.write_all((serde_json::to_string_pretty(v)? + "\n").as_bytes())?;
    if sync { f.sync_all()?; }
    std::fs::rename(&t, &p)?;
    if sync { std::fs::File::open(dir)?.sync_all()?; }
    Ok(())
}
/// the file that keeps the test stopped
pub fn write_stopped(dir: &Path, why: &str) -> Result<()> {
    let p = dir.join(STOPPED);
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 0) { return Ok(()); }
    let text = format!("{why}\n{}\n\nThe program leaves every open deposit and puts nothing new in, also after a restart.\nOnly you decide whether the test goes on: read `lpbot report {}` first, then delete this file and start again.\nThe count of deposits and the losses so far stay in ledger.json.\n", watch::at(), dir.display());
    let mut f = std::fs::File::create(&p)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    Ok(())
}

/// one more word in that file, when there is one: coins that were still unsold when the program ended
pub fn note_stopped(dir: &Path, text: &str) -> Result<()> {
    let p = dir.join(STOPPED);
    // (the same coins once: only their price is another one at the next start)
    let there = |s: &str| { let mut c = text.split("(coin ").skip(1).peekable(); s.contains(text) || c.peek().is_some() && c.all(|c| c.split(')').next().is_some_and(|c| s.contains(c))) };
    match std::fs::read_to_string(&p) { Ok(s) if !there(&s) => {} Ok(_) => return Ok(()), Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()), Err(e) => return Err(e.into()) }
    let mut f = std::fs::OpenOptions::new().append(true).open(&p)?;
    f.write_all(format!("\n{}: {text}\n", watch::at()).as_bytes())?;
    f.sync_all()?;
    Ok(())
}

/// the driver's way out: the senders, and what they say back; `wait`: entries that stay here until the ledger with their number is on the disk
struct Wire { paths: Arc<send::Paths>, rt: tokio::runtime::Handle, nodes: Nodes, attempt: u64, ftx: crossbeam_channel::Sender<(Pk, Facts)>, stx: crossbeam_channel::Sender<send::Sent>, wait: Vec<(u64, Instant, Vec<Out>)> }
impl Wire {
    fn fire(&mut self, bot: &mut Bot, v: Vec<Out>) {
        if v.is_empty() { return; }
        let mut copies = Vec::new();
        for o in v {
            bot.log.push(json!({"ev": "sent", "tag": o.tag, "lane": bot.lanes[o.lane].name, "sig": bs58::encode(o.sig).into_string(), "pool": b58(&o.pool)}));
            copies.push(send::Copy { path: o.lane, raw: Arc::new(o.raw), tip: None, blockhash_slot: None, leader_kind: None });
        }
        self.attempt += 1;
        let _g = self.rt.enter();
        let (h, stx) = (self.paths.fire(self.attempt, copies, send::Prio::default()), self.stx.clone());
        self.rt.spawn(async move { if let Ok(f) = h.await { for c in f.copies { let _ = stx.send(c); } } });
    }
    /// AN ENTRY GOES OUT ONLY BEHIND THE LEDGER: `on_disk` is the number of the last one the disk has. Nothing else waits for it, and an entry that
    /// had to wait a second is none any more
    fn gate(&mut self, bot: &mut Bot, on_disk: u64) {
        for (id, t, v) in std::mem::take(&mut self.wait) {
            if bot.stop.is_none() && id <= on_disk { bot.ledger_first = false; self.fire(bot, v); }
            // this try is over; the next one is signed anew, at the price of then. (A disk that fails, or says nothing for 5 seconds, ends the entries: `News::Bad`)
            else if bot.stop.is_some() || t.elapsed() > Duration::from_secs(1) { bot.log.push(json!({"ev": "no entry: it had to wait for the ledger", "pool": b58(&v[0].pool), "ms": t.elapsed().as_millis() as u64})); }
            else { self.wait.push((id, t, v)); }
        }
    }
}

/// A FAULT IN THIS PROGRAM'S OWN CODE must not end it while money is in a pool: the step is given up, nothing new goes in, everything is left.
/// False: there was one
pub fn guarded(bot: &mut Bot, what: &str, f: impl FnOnce(&mut Bot)) -> bool {
    if catch_unwind(AssertUnwindSafe(|| f(bot))).is_ok() { return true; }
    static LAST: AtomicU64 = AtomicU64::new(0);
    if seldom(&LAST) { bot.log.push(json!({"ev": "A FAULT IN THE PROGRAM", "in": what})); }
    bot.halt(&format!("a fault in the program ({what})"));
    false
}
/// a word that may come fifty times a second is said once a second
fn seldom(last: &AtomicU64) -> bool { let n = now_ns(); let o = last.load(Relaxed); n.saturating_sub(o) > 1_000_000_000 && last.compare_exchange(o, n, Relaxed, Relaxed).is_ok() }
/// to the terminal; that nobody reads it, or that it is gone, is no reason to stop
fn say(t: &str) { let _ = writeln!(std::io::stderr(), "{} {t}", watch::at()); }
/// a question to the nodes at the start: asked again for a minute (`long`: until somebody answers), because a start is most urgent when things are broken
fn patient<T>(what: &str, long: bool, mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let (t, mut told) = (Instant::now(), None::<Instant>);
    loop {
        match f() {
            Ok(x) => return Ok(x),
            Err(e) if !long && t.elapsed() > Duration::from_secs(60) => return Err(e.context(what.to_string())),
            Err(e) => { if told.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) { told = Some(Instant::now()); say(&format!("{what}: {}. Trying again{}", arbx::rpc::scrub(&format!("{e:#}")), if long { " until a node answers" } else { " for a minute" })); } std::thread::sleep(Duration::from_secs(1)); }
        }
    }
}
/// a flag that is put back when its task ends, however it ends
struct Free(Arc<AtomicBool>);
impl Drop for Free { fn drop(&mut self) { self.0.store(false, Relaxed); } }

pub fn run(a: &Args, k: Cfg) -> Result<()> {
    // from here on no word of this program can end it
    let _mouth = pen::Mouth::open();
    let cfgp = a.need("--config")?;
    if !a.has("--start-live") { bail!("LIVE is off: it needs --start-live and --max-sol SOL on the command line (WATCH: lpbot watch --feed {cfgp} --out DIR)"); }
    let allowed: f64 = a.num("--max-sol", 0.0)?;
    let f = watch::load(&cfgp)?;
    let l: Live = watch::section(&f)?;
    let lim = limits(&l, allowed)?;
    let k = Cfg { allow_old: l.allow_old_coins, ..k };
    if l.wallet_keystore.is_empty() || l.wallet.is_empty() { bail!("[live] wallet and wallet_keystore are needed"); }
    let me: Pk = bs58::decode(&l.wallet).into_vec().ok().and_then(|w| w.try_into().ok()).with_context(|| format!("[live] wallet \"{}\" is not an address", l.wallet))?;
    if !l.sends.iter().any(|s| s.enabled) { bail!("[live] has no [[live.send]]"); }
    let stop_file = PathBuf::from(l.stop_file.clone().unwrap_or_else(|| "LPBOT_STOP".into()));
    let dir = PathBuf::from(a.need("--out")?);
    // two programs with one wallet would sell each other's deposits, two with one ledger would both count from the same number
    let _wallet = pen::only(&l.wallet)?;
    let mut trouble: Vec<String> = Vec::new();
    if let Err(e) = std::fs::create_dir_all(&dir) { if !dir.is_dir() { return Err(e).with_context(|| dir.display().to_string()); } }
    let _folder = match std::fs::File::create(dir.join("running.lock")) {
        Ok(one) => { if one.try_lock().is_err() { bail!("another lpbot is running in {}", dir.display()); } Some(one) }
        // a disk that takes nothing: with a deposit open this start must go on all the same (the wallet's lock above holds)
        Err(e) => { trouble.push(format!("{} cannot be written: {e}", dir.join("running.lock").display())); None }
    };
    let Folder { saved, mut leave_only } = folder(&dir, &l.wallet, a.has("--new-test"), &stop_file)?;
    println!("LPBOT LIVE: wallet {}, {} SOL a deposit, {} SOL in all, at most {} at once, {} deposits in the whole test ({} used), stops for good after a loss of {} SOL (so far {:+.4}), an exit later than {} slots, or a deposit {} % down. Older coins: {}",
        l.wallet, lim.a as f64 / 1e9, lim.total as f64 / 1e9, lim.max_open, lim.max_deposits, saved["deposits"].as_u64().unwrap_or(0), lim.loss_cap as f64 / 1e9, saved["realized"].as_f64().unwrap_or(0.0) / 1e9, lim.max_exit_slots, 100.0 * lim.max_drop, if k.allow_old { "yes" } else { "only on paper" });
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build()?;
    let nodes = nodes(&l)?;
    for i in 0..nodes.len() { if rt.block_on(nodes.foreign(i)) == Some(true) { bail!("{} is not a node of Solana's main network", nodes.names[i]); } }
    let ledger_open = known(&saved);
    // may a deposit be open that nobody shows us? Said once, it holds until a node that goes on has shown the wallet empty (`Empty`)
    let mut unsure = false;
    // stopped, and nothing of ours lies anywhere: there is nothing to do, and the key stays closed. But only when ALL nodes are sure of it
    if let Some(w) = &leave_only {
        let x = patient("looking for open deposits on the chain", !ledger_open.is_empty(), || rt.block_on(word(&nodes, &me, &ledger_open, true)))?;
        if x.found.is_empty() && x.doubt.is_none() && ledger_open.is_empty() {
            let mut coins = rt.block_on(crate::desk::unsold(&nodes, &me, &cfgp, &dir.display().to_string()));
            if !coins.is_empty() { let _ = note_stopped(&dir, &coins); coins = format!("BUT {coins}. "); }
            bail!("nothing is started: {w}. No deposit is open: {} say so. {coins}Read `lpbot report {}`; to go on, remove {}", if nodes.len() > 1 { "both nodes" } else { "the only node" }, dir.display(), if dir.join(STOPPED).exists() { dir.join(STOPPED) } else { stop_file }.display());
        }
        unsure = x.doubt.is_some();
        println!("{w}. {}: this start only leaves what it finds, nothing new goes in", match (&x.doubt, x.found.len()) { (_, n) if n > 0 => format!("{n} deposit(s) are still open"), (Some(d), _) => format!("IT IS NOT KNOWN WHETHER A DEPOSIT IS OPEN ({d})"), _ => format!("the ledger still names {} deposit(s) that the chain does not show any more", ledger_open.len()) });
    }
    // the same loader as the engine: the keystore file, the passphrase from the terminal, the key only in this process
    let key = {
        arbx::wallet::harden_process();
        let blob = std::fs::read_to_string(&l.wallet_keystore).with_context(|| format!("reading {}", l.wallet_keystore))?;
        std::thread::sleep(Duration::from_millis(60)); // the words before the question first: they take their way through `Mouth`
        let pass = arbx::wallet::read_pass()?;
        arbx::wallet::keypair(&arbx::wallet::decrypt(&blob, pass.as_bytes())?)?
    };
    if me != *key.verifying_key().as_bytes() { bail!("{} holds {}, but [live] wallet is {}", l.wallet_keystore, b58(key.verifying_key().as_bytes()), l.wallet); }
    let (paths, notes) = rt.block_on(send::Paths::new(&l.sends, send::PathsOpts { queue_ms: 0, payer: Some(me) }, arbx::rec::Rec::off(), true))?;
    for n in &notes { println!("{n}"); }
    if paths.list.is_empty() { bail!("no sender could be opened"); }
    let lanes: Vec<Lane> = paths.list.iter().map(|p| Lane { name: p.name.clone(), tips: p.tip_accounts().to_vec(), tip: p.tip_lamports_cfg() }).collect();
    if lanes.iter().all(|x| lim.exit_only.contains(&x.name)) { bail!("only exit_only senders could be opened: nothing is left for the entries"); }

    let sig = Arc::new(AtomicBool::new(false));
    watch::signals(sig.clone())?;
    // a panic says where, and never shows an address with a key in it
    std::panic::set_hook(Box::new(|i| { static LAST: AtomicU64 = AtomicU64::new(0); if seldom(&LAST) { say(&format!("A FAULT IN THE PROGRAM: {}", arbx::rpc::scrub(&i.to_string()))); } }));
    let mut pen = Pen::new(&dir)?;
    let mut core = Core::new(Cfg { hindsight: false, a: lim.a as f64 / 1e9, ..k });
    let mut gr = Grads::open(&dir.join("grads.jsonl"), &mut core);
    let mut bot = Bot::new(key, lim.clone(), lanes, core);
    resume(&mut bot, &saved);

    // READING BESIDE THE MAIN LOOP. Every node's newest blockhash, once a second, each node by itself: one that hangs is seen by its slots
    let stop = Arc::new(AtomicBool::new(false));
    let mut got = 0;
    patient("the first blockhash", !ledger_open.is_empty(), || { for i in 0..nodes.len() { if let Ok((h, s)) = rt.block_on(blockhash(&nodes.one(i))) { nodes.saw(i, s); bot.hash(i, h, s, now_ns()); got += 1; } } if got > 0 { Ok(()) } else { bail!("no node gives one") } })?;
    let (htx, hrx) = crossbeam_channel::unbounded::<(usize, [u8; 32], u64)>();
    for i in 0..nodes.len() {
        let (n, htx, stop) = (nodes.clone(), htx.clone(), stop.clone());
        rt.spawn(async move { while !stop.load(Relaxed) { if let Ok(Ok((h, s))) = tokio::time::timeout(Duration::from_secs(2), blockhash(&n.one(i))).await { n.saw(i, s); let _ = htx.send((i, h, s)); } tokio::time::sleep(Duration::from_millis(1000)).await; } });
    }
    let (btx, brx) = crossbeam_channel::unbounded::<(u64, u64)>();
    {
        // the SOL in the wallet, from every node: less than we thought is only believed when all that answer say so (`purse`)
        let (n, stop, w) = (nodes.clone(), stop.clone(), b58(&me));
        rt.spawn(async move { while !stop.load(Relaxed) {
            let ask: Vec<_> = (0..n.len()).map(|i| { let (r, w) = (n.one(i), w.clone()); tokio::spawn(async move { let r = r.call("getBalance", json!([w, {"commitment": "processed"}])).await.ok()?; Some((r["value"].as_u64()?, r["context"]["slot"].as_u64().unwrap_or(0))) }) }).collect();
            let mut v = Vec::new();
            for h in ask { if let Ok(Some(x)) = h.await { v.push(x); } }
            if let Some(x) = purse(&v) { let _ = btx.send(x); }
            tokio::time::sleep(Duration::from_secs(5)).await;
        } });
    }
    let (ftx, frx) = crossbeam_channel::unbounded::<(Pk, Facts)>();
    // the version of PumpSwap and its fee program, and its buy-back wallets: now, and every 20 seconds
    let (ptx, prx) = crossbeam_channel::unbounded::<(Option<Vec<String>>, Option<[Pk; 8]>)>();
    let v = rt.block_on(programs(&nodes.rpc())).unwrap_or_else(|_| vec!["the programs' deploy slots cannot be read".into()]);
    for n in &v { println!("NO NEW DEPOSITS: {n}"); }
    bot.programs = Some(v);
    if let Some(b) = rt.block_on(buybacks(&nodes.rpc())) { bot.set_bb(b); }
    {
        let (n, stop) = (nodes.clone(), stop.clone());
        rt.spawn(async move { while !stop.load(Relaxed) { tokio::time::sleep(Duration::from_secs(20)).await; let r = n.rpc(); let _ = ptx.send((programs(&r).await.ok(), buybacks(&r).await)); } });
    }
    // the stop file is looked for beside the loop: a folder that does not answer must not hold anything up
    let by_file = Arc::new(AtomicBool::new(false));
    {
        let (sig, by_file, stop, p) = (sig.clone(), by_file.clone(), stop.clone(), stop_file.clone());
        let r = std::thread::Builder::new().name("lpstop".into()).spawn(move || while !stop.load(Relaxed) { if p.exists() { by_file.store(true, Relaxed); sig.store(true, Relaxed); } std::thread::sleep(Duration::from_millis(500)); });
        if let Err(e) = r { trouble.push(format!("the stop file cannot be watched: {e}")); }
    }

    let x = patient("looking for open deposits on the chain", !ledger_open.is_empty(), || rt.block_on(word(&nodes, &me, &ledger_open, false)))?;
    unsure |= x.doubt.is_some() || lost_sight(&ledger_open, &x.found);
    let found = x.found;
    // the ledger must be writable before anything goes in. With a deposit open the program runs without it, and only leaves
    let anything = !found.is_empty() || !ledger_open.is_empty();
    // the feed first, then the hand-over: from here on the core follows the found pools
    let (tx, rx) = crossbeam_channel::bounded::<Msg>(200_000);
    let mut look = { let n = nodes.clone(); watch::Look::with(move || n.rpc(), stop.clone())? };
    let sh = feed::start(&f.feeds, Some(me), stop.clone(), tx);
    paths.start(stop.clone(), Duration::from_secs(5), |s| say(&s));
    let (stx, srx) = crossbeam_channel::unbounded::<send::Sent>();
    let mut wire = Wire { paths: paths.clone(), rt: rt.handle().clone(), nodes: nodes.clone(), attempt: 0, ftx, stx, wait: Vec::new() };
    let started = now_ns();
    bot.last_msg = started;
    let mut head = json!({"ev": "start", "at": watch::at(), "mode": "LIVE", "wallet": l.wallet, "limits": format!("{lim:?}"), "older_coins": bot.core.k.allow_old, "deposits_used": bot.used, "realized": bot.realized as f64 / 1e9, "senders": paths.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "found": found.len()});
    take_over(&mut bot, found, &saved, now_ns());
    let (id, t) = (pen.ledger_safe(bot.state()), Instant::now());
    let mut on_disk = 0;
    while on_disk < id && t.elapsed() < Duration::from_secs(6) { for n in pen.news() { match n { News::Safe(i) => on_disk = on_disk.max(i), News::Bad(e) => if !trouble.contains(&e) { trouble.push(e); } } } std::thread::sleep(Duration::from_millis(5)); }
    if on_disk < id && !anything { bail!("nothing is started: the test's folder {} takes no files ({})", dir.display(), trouble.join("; ")); }
    if on_disk < id || !trouble.is_empty() { say(&format!("THE FOLDER {} CANNOT BE WRITTEN: {}. This start only leaves what is open. Do not end it before it is out", dir.display(), trouble.join("; "))); leave_only.get_or_insert_with(|| "the test's folder cannot be written".into()); }
    head["leave_only"] = json!(leave_only);
    pen.line(&head);
    if let Some(w) = &leave_only { bot.halt(w); }
    let (ltx, lrx) = crossbeam_channel::unbounded::<(bool, Vec<(usize, Seen)>)>();
    let (rtx, rrx) = crossbeam_channel::unbounded::<(Vec<Pk>, Vec<Found>, Vec<Pk>)>();
    // our transactions through the nodes: what landed, the message the stream did not bring; the wallet's numbers of a finished deposit
    let (ntx, nrx) = crossbeam_channel::unbounded::<Node>();
    let asking: Vec<Arc<AtomicBool>> = (0..nodes.len()).map(|_| Arc::new(AtomicBool::new(false))).collect();
    let looking = Arc::new(AtomicBool::new(false));
    let mut fetching: rustc_hash::FxHashSet<[u8; 64]> = Default::default();
    for x in bot.unsettled.clone() { ask_wallet(&rt, &nodes, me, x, &bot, ntx.clone(), if leave_only.is_some() { 0 } else { 60 }); }
    let (mut last_look, mut last_ask, mut last_old, mut last_owed) = (Instant::now(), Instant::now(), Instant::now(), Instant::now());
    let (mut once, mut last_stat, mut last_tick, mut halted, mut idle, mut written) = (Once::default(), Instant::now() - Duration::from_secs(60), Instant::now(), None::<Instant>, None::<Instant>, dir.join(STOPPED).exists());
    // `whole`: no fault of our own so far. `clean`: the wallet was seen without any deposit of ours, after everything we know of. `gifts`: pools
    // whose provider tokens somebody sent us. `told`: the last loud word about the disk
    let (mut whole, mut clean, mut gifts, mut told, mut doubt) = (true, Empty::default(), rustc_hash::FxHashSet::<Pk>::default(), None::<Instant>, unsure);
    // `shown`: a node has shown the empty wallet at the end
    let shown = loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(m) => whole &= guarded(&mut bot, "a message", |bot| if once.first(&m.tx.sig) { bot.on_msg(m, now_ns()) } else if m.tx.signer == me { bot.again(m, now_ns()) }),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(_) => { bot.halt("the feed threads ended"); std::thread::sleep(Duration::from_millis(20)); }
        }
        // what the disk says. Nothing here waits for it
        for n in pen.news() { match n {
            News::Safe(i) => on_disk = on_disk.max(i),
            News::Bad(e) => {
                bot.halt(&format!("a file cannot be written: {e}"));
                if told.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) { told = Some(Instant::now()); say(&format!("A FILE CANNOT BE WRITTEN: {e}. Nothing new goes in, every deposit is left. DO NOT END THIS PROGRAM before it is out; make room on the disk")); }
            }
        } }
        whole &= guarded(&mut bot, "sending", |bot| flush(bot, &mut wire, &mut pen, on_disk));
        if last_tick.elapsed() >= Duration::from_millis(20) {
            last_tick = Instant::now();
            whole &= guarded(&mut bot, "the nodes' answers", |bot| {
                while let Ok((i, h, s)) = hrx.try_recv() { bot.hash(i, h, s, now_ns()); }
                // the sender that goes straight to the block leader looks up the leader of THIS slot (in the engine somebody else sets it)
                let top = bot.top(); if top > 0 { send::tpu::SLOT.store(top, Relaxed); }
                while let Ok((b, s)) = brx.try_recv() { bot.balance_at(b, s); }
                while let Ok((p, f)) = frx.try_recv() { bot.took(p, f, now_ns()); }
                while let Ok((v, b)) = prx.try_recv() { if let Some(v) = v { bot.set_programs(v); } if let Some(b) = b { bot.set_bb(b); } }
                while let Ok(c) = srx.try_recv() {
                    let s: Option<[u8; 64]> = c.sig.as_ref().and_then(|s| bs58::decode(s).into_vec().ok()?.try_into().ok());
                    if let Some(s) = s.filter(|_| c.t_sent > 0) { bot.sent_at(&s, watch::from_wall(c.t_sent)); }
                    if !c.ok { bot.log.push(json!({"ev": "a sender did not take it", "lane": c.path, "sig": c.sig, "why": c.reply.as_deref().map(arbx::rpc::scrub)})); }
                }
                look.turn(&mut bot.core);
                // money on its way, and exits that wait for the proof: every node is asked by itself, one that hangs does not hold up the other
                if last_ask.elapsed() >= Duration::from_millis(400) {
                    last_ask = Instant::now();
                    let mut v = bot.unseen(now_ns());
                    // now and then the lost ones with the node's long memory (its short one holds about a minute)
                    let old = last_old.elapsed() > Duration::from_secs(5) && !bot.lost().is_empty();
                    if old { last_old = Instant::now(); v = bot.lost(); }
                    if !v.is_empty() { for i in 0..nodes.len() { if !asking[i].swap(true, Relaxed) { let (r, v, ntx, free) = (nodes.one(i), v.clone(), ntx.clone(), Free(asking[i].clone())); rt.spawn(async move { let _free = free; if let Ok(v) = node::landed(&r, &v, old).await { for l in v { let _ = ntx.send(Node::Landed(l)); } } }); } } }
                }
                while let Ok(n) = nrx.try_recv() { match n {
                    Node::Landed(l) => {
                        if l.ok && l.sure { bot.confirmed(&l.sig, l.slot, now_ns()); }
                        // a failure counts when its block is confirmed; a landing holds the next wave back at once, and its amounts are fetched
                        if (l.ok || l.sure) && bot.landed_hint(&l.sig, l.slot, l.ok, now_ns()) && fetching.insert(l.sig) { fetch(&rt, &nodes, l.sig, ntx.clone()); }
                    }
                    Node::Tx(sig, m) => { fetching.remove(&sig); if let Some(m) = m { if once.first(&m.tx.sig) { bot.on_node(*m, now_ns()); } } }
                    Node::Wallet(pool, r) => bot.settled(pool, r),
                } }
                for x in bot.to_settle(now_ns()) { ask_wallet(&rt, &nodes, me, x, bot, ntx.clone(), 0); }
                // a result nobody knows stays asked for
                if last_owed.elapsed() > Duration::from_secs(120) { last_owed = Instant::now(); for x in bot.unsettled.clone() { ask_wallet(&rt, &nodes, me, x, bot, ntx.clone(), 0); } }
                // THE WALLET ON THE CHAIN against our own picture; every three seconds while an exit waits for its proof or coins are being sold, the stream says nothing,
                // nobody is sure of what is open, or the program wants to end
                let blind = now_ns().saturating_sub(bot.last_msg) > lim.silent_ns && bot.open_count() > 0;
                let proof = bot.pos.iter().any(|p| !p.proofs.is_empty() || !p.undone.is_empty() && p.phase != Phase::Done || p.phase == Phase::Selling);
                let ending = bot.stop.is_some() && bot.open_count() == 0;
                if last_look.elapsed() > Duration::from_secs(if bot.waiting() { 1 } else if blind || proof || ending || doubt { 3 } else { 20 }) && !looking.swap(true, Relaxed) {
                    last_look = Instant::now();
                    let open: Vec<_> = bot.pos.iter().filter(|p| p.phase != Phase::Done).map(|p| (p.side.pool, p.coin)).collect();
                    // EVERY NODE BY ITSELF, all at once: one alone can show an empty wallet and be wrong (see `together`). A node has 3 seconds
                    let (ltx, free, also, ends, n) = (ltx.clone(), Free(looking.clone()), bot.over(), ending || doubt, nodes.clone());
                    rt.spawn(async move {
                        let _free = free;
                        let ask: Vec<_> = (0..n.len()).map(|i| { let (r, open, also) = (n.one(i), open.clone(), also.clone()); tokio::spawn(async move { look_now(&r, &me, &open, &also).await }) }).collect();
                        let mut all = Vec::new();
                        for (i, h) in ask.into_iter().enumerate() { if let Ok(Ok(s)) = h.await { all.push((i, s)); } }
                        if !all.is_empty() { let _ = ltx.send((ends, all)); }
                    });
                }
                while let Ok((ends, mut all)) = lrx.try_recv() {
                    let top = bot.top();
                    all.retain(|(i, s)| { let ok = s.slot + STALE >= top; if !ok { bot.log.push(json!({"ev": "the wallet from a node that hangs: not used", "node": nodes.names[*i], "slot": s.slot, "behind": top - s.slot})); } ok });
                    // the end, or doubt: has each node by itself seen an empty wallet? One that shows something starts it all over
                    let none = |s: &Seen| s.held.iter().all(|h| h.1 == 0 || gifts.contains(&h.0));
                    if ends {
                        if all.iter().any(|a| !none(&a.1)) { clean = Empty::default(); } else { for (i, s) in all.iter().filter(|a| a.1.slot > bot.last_own && a.1.blind.is_empty()) { clean.look(*i, s.slot, true); } }
                        if clean.at.is_some() { doubt = false; }
                    }
                    let mut v = together(&bot.book(), &all);
                    v.retain(|h| !gifts.contains(&h.0.0));
                    let un = bot.looked(&v.iter().map(|h| h.0).collect::<Vec<_>>(), now_ns());
                    // whose they are says the node that showed them, and never an answer of an older slot
                    for i in 0..nodes.len() {
                        let w: Vec<(Pk, u64)> = v.iter().filter(|h| h.1 == i && un.contains(&h.0.0)).map(|h| (h.0.0, h.0.3)).collect();
                        if w.is_empty() { continue; }
                        let (r, rtx) = (nodes.one(i), rtx.clone());
                        rt.spawn(async move { let un: Vec<Pk> = w.iter().map(|x| x.0).collect(); if let Ok(mut c) = recover_at(&r, &me, &[], &un).await { if w.iter().any(|x| c.at < x.1) { return; } c.found.retain(|x| un.contains(&x.side.pool)); c.gifts.retain(|p| un.contains(p)); let _ = rtx.send((un, c.found, c.gifts)); } });
                    }
                }
                while let Ok((_, f, strange)) = rrx.try_recv() {
                    // a gift only when the node has shown whose they are: one that shows nothing at all the second time says nothing
                    for p in strange { if gifts.insert(p) { bot.log.push(json!({"ev": "somebody's provider tokens in our wallet: not ours, left alone", "pool": b58(&p)})); } }
                    let f: Vec<Found> = f.into_iter().filter(|f| !bot.pos.iter().any(|p| p.side.pool == f.side.pool && p.phase != Phase::Done)).collect();
                    if !f.is_empty() { found_late(bot, f, &saved, now_ns()); }
                }
            });
            whole &= guarded(&mut bot, "the clock", |bot| bot.tick(now_ns()));
            // a fault of ours: whatever the clever part does now, the simplest exit goes out every two seconds as well
            if !whole { guarded(&mut bot, "the last way out", |bot| bot.rescue(now_ns())); }
            whole &= guarded(&mut bot, "sending", |bot| flush(bot, &mut wire, &mut pen, on_disk));
        }
        // STOPPED FOR GOOD: the exits are on their way already, now the file
        if let Some(t) = bot.trip.as_ref().filter(|_| !written) { written = true; pen.stopped(t); }
        if !bot.records.is_empty() { pen.exits(std::mem::take(&mut bot.records)); bot.dirty = true; }
        if bot.dirty { bot.dirty = false; whole &= guarded(&mut bot, "the ledger", |bot| pen.ledger(bot.state())); }
        if last_stat.elapsed() > Duration::from_secs(2) {
            last_stat = Instant::now();
            if sig.load(Relaxed) { bot.halt(if by_file.load(Relaxed) { "the stop file" } else { "stopped by the owner (signal)" }); }
            whole &= guarded(&mut bot, "the status", |bot| {
                pen.grads(gr.fresh(&bot.core));
                let now = now_ns();
                let mut v = bot.lines(now);
                if told.is_some() { v.push("  A FILE COULD NOT BE WRITTEN (see the terminal): nothing new goes in, everything is left".into()); }
                pen.status(watch::status(&bot.core, &sh, started, now.saturating_sub(bot.last_msg) > lim.silent_ns, &v));
            });
        }
        if bot.stop.is_some() {
            let t = *halted.get_or_insert_with(Instant::now);
            let quiet = bot.idle() || (bot.open_count() == 0 && bot.pos.iter().all(|p| now_ns() > p.until_ns + 60_000_000_000));
            if !quiet { idle = None; clean = Empty::default(); } else {
                let i = *idle.get_or_insert_with(Instant::now);
                // THE LAST LOOK: a node that keeps up must have seen the wallet empty since then. Without it the program ends only after a minute,
                // and only when nothing spoke for a deposit it does not know of
                let empty = clean.at.is_some_and(|c| c > i);
                if empty { doubt = false; }
                // the records wait for the wallet's own transactions, and the end for the last look at book and wallet, but not for ever: what is missing
                // is asked again at the next start
                if (empty || (!doubt && i.elapsed() > Duration::from_secs(60))) && ((!bot.settling() && bot.compared()) || i.elapsed() > Duration::from_secs(25)) && bot.records.is_empty() {
                    if !empty { say("no node could show the wallet at the end: IT IS NOT KNOWN whether a deposit is open. Run `lpbot check`"); }
                    break empty;
                }
            }
            // it never walks away from an open deposit by itself; it says so once a minute
            if t.elapsed() > Duration::from_secs(60) && (bot.open_count() > 0 || doubt) { halted = Some(Instant::now()); say(&if bot.open_count() > 0 { format!("still {} deposit(s) open, still trying to leave", bot.open_count()) } else { "it is still not known whether a deposit is open: a node hangs or does not answer. Still looking".into() }); }
        }
    };
    stop.store(true, Relaxed);
    guarded(&mut bot, "sending", |bot| flush(bot, &mut wire, &mut pen, on_disk));
    // coins of ours that nobody sold: the last word of this run, and in the file that says why it was stopped
    let coins = rt.block_on(crate::desk::unsold(&nodes, &me, &cfgp, &dir.display().to_string()));
    if !coins.is_empty() { pen.note(&coins); }
    let mut last = vec![format!("{} {}: {}", if shown && coins.is_empty() { watch::OVER } else { "LPBOT HAS ENDED, NOT EVERYTHING IS WELL" }, watch::at(), bot.stop.clone().unwrap_or_default()), if shown { "No deposit is open: a node has just shown it".into() } else { "IT IS NOT KNOWN whether a deposit is open: run `lpbot check`".into() }];
    if !coins.is_empty() { last.push(coins.clone()); }
    last.extend(bot.lines(now_ns()));
    pen.status(last.join("\n") + "\n");
    pen.line(&json!({"ev": "end", "at": watch::at(), "why": bot.stop, "realized": bot.realized as f64 / 1e9, "deposits_used": bot.used}));
    pen.ledger_safe(bot.state());
    let left = pen.close();
    println!("LPBOT ended: {} | the test so far: {} of {} deposits, {:+.6} SOL", bot.stop.clone().unwrap_or_default(), bot.used, lim.max_deposits, bot.realized as f64 / 1e9);
    if let Ok(r) = crate::record::report(&dir) { println!("\n{r}"); }
    if !coins.is_empty() { println!("\n{coins}"); }
    if !left.is_empty() { println!("\nTHE LAST NUMBERS OF THIS TEST ARE NOT ON THE DISK. {}. Keep the text below: without it the next start in {} counts from old numbers, and may not know that it was stopped.\n{}", if shown { "No deposit is open: a node has just shown it" } else { "IT IS NOT KNOWN whether a deposit is open: run `lpbot check`" }, dir.display(), left.join("\n")); bail!("the files in {} could not be written", dir.display()); }
    Ok(())
}
/// (balance, slot) out of every node's answer: the largest balance that a node shows which does not hang, at the slot of the oldest of them
pub fn purse(v: &[(u64, u64)]) -> Option<(u64, u64)> { let hi = v.iter().map(|x| x.1).max()?; let f = v.iter().filter(|x| x.1 + STALE >= hi); Some((f.clone().map(|x| x.0).max()?, f.map(|x| x.1).min()?)) }
/// the newest blockhash and the node's slot behind it
async fn blockhash(rpc: &Rpc) -> Result<([u8; 32], u64)> {
    let r = rpc.call("getLatestBlockhash", json!([{"commitment": "confirmed"}])).await?;
    let h = bs58::decode(r["value"]["blockhash"].as_str().context("no blockhash")?).into_vec()?.try_into().ok().context("not a blockhash")?;
    Ok((h, r["context"]["slot"].as_u64().filter(|s| *s > 0).context("a blockhash without its slot")?))
}
enum Node { Landed(node::Landed), Tx([u8; 64], Option<Box<Msg>>), Wallet(Pk, Option<Settled>) }
/// the whole transaction of one that landed: the nodes have it a moment later (when its block is confirmed), one after the other is asked
fn fetch(rt: &tokio::runtime::Runtime, nodes: &Nodes, sig: [u8; 64], out: crossbeam_channel::Sender<Node>) {
    let n = nodes.clone();
    rt.spawn(async move {
        for i in 0..40 { if let Ok(Some((m, _))) = node::transaction(&n.one((n.best() + i) % n.len()), &sig).await { let _ = out.send(Node::Tx(sig, Some(Box::new(m)))); return; } tokio::time::sleep(Duration::from_millis(250)).await; }
        let _ = out.send(Node::Tx(sig, None));
    });
}
/// the wallet's own numbers of one finished deposit, a few tries, one node after the other
fn ask_wallet(rt: &tokio::runtime::Runtime, nodes: &Nodes, me: Pk, x: Story, bot: &Bot, out: crossbeam_channel::Sender<Node>, wait: u64) {
    let Some(pool) = bs58::decode(&x.pool).into_vec().ok().and_then(|p| <Pk>::try_from(p).ok()) else { return };
    let other: rustc_hash::FxHashSet<String> = bot.pos.iter().map(|p| &p.story).chain(bot.unsettled.iter()).filter(|y| y.pool != x.pool).flat_map(|y| y.sigs.iter().cloned()).collect();
    let (n, tries) = (nodes.clone(), if bot.stop.is_some() { 4 } else { 12 });
    rt.spawn(async move {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let (mut why, mut none) = (String::new(), Vec::new());
        for i in 0..tries {
            if i > 0 { tokio::time::sleep(Duration::from_secs(if tries > 4 { 10 } else { 3 })).await; }
            let k = (n.best() + i) % n.len();
            match node::settle(&n.one(k), me, &x, &other).await {
                // "nothing of it ever landed": a node whose history lags says that too, so every node must
                Ok(r) if r.in_slot == 0 && { if !none.contains(&k) { none.push(k); } none.len() < n.len() } => why = format!("only {} says that nothing of it landed", n.names[k]),
                Ok(r) => { let _ = out.send(Node::Wallet(pool, Some(r))); return; }
                Err(e) => why = format!("{e:#}"),
            }
        }
        say(&format!("deposit {}: the wallet's transactions could not be read: {}", x.n, arbx::rpc::scrub(&why)));
        let _ = out.send(Node::Wallet(pool, None));
    });
}
/// hand the bot's transactions to the senders and its questions to the nodes; its journal to the pen. Exits first; an entry only behind the ledger
fn flush(bot: &mut Bot, w: &mut Wire, pen: &mut Pen, on_disk: u64) {
    if !bot.acts.is_empty() {
        let (mut out, mut ins) = (Vec::new(), Vec::new());
        for a in std::mem::take(&mut bot.acts) {
            match a {
                Act::Send(o) => if o.tag == "in" { ins.push(o) } else { out.push(o) },
                Act::Facts { pool, coin } => { let (n, ftx, bb) = (w.nodes.clone(), w.ftx.clone(), bot.bb); w.rt.spawn(async move { for _ in 0..10 { if let Ok((_, _, f)) = read_facts(&n.rpc(), &pool, &coin, bb).await { let _ = ftx.send((pool, f)); return; } tokio::time::sleep(Duration::from_millis(700)).await; } }); }
            }
        }
        w.fire(bot, out);
        if !ins.is_empty() { let id = pen.ledger_safe(bot.state()); w.wait.push((id, Instant::now(), ins)); }
    }
    w.gate(bot, on_disk);
    if !bot.log.is_empty() || !bot.core.out.is_empty() {
        let at = watch::at();
        for mut v in std::mem::take(&mut bot.log).into_iter().chain(std::mem::take(&mut bot.core.out)) { v["at"] = json!(at); pen.line(&v); }
    }
}
