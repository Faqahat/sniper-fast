//! THE FOURTH REVIEW'S POINTS IN THE FINISHED PROGRAM: a node that calls the wallet empty while everything is there, and an alarm that reads the status. The
//! network and the life are the reviewers' (dress_third.rs, and what dress_review4.rs of the branch lpbot2-review4 adds). Every address in here is 127.0.0.1.
//!   LPBOT_BIN=.../release/lpbot LPBOT_DIR=/some/folder cargo test --test dress_fourth -- --ignored --nocapture --test-threads 1
//! (one after the other; ALARM=.../lpbot-alarm.sh for another copy of the script than the one in tools/)
#![allow(dead_code)]
mod common;
#[path = "common/market.rs"] mod market;
#[path = "../../../src/bin/lpbot/ix.rs"] mod ix;
use arbx::build::{self, Ix};
use arbx::feeds::grpc::{pool::synth, SubscribeUpdate};
use arbx::gd;
use arbx::pda::{ata, TOKEN_2022};
use arbx::tx::{b58, Pk};
use base64::Engine as _;
use common::*;
use market::*;
use prost::Message;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Net { /** nodes (1 first, 2 second) whose list of the wallet is empty at a fresh slot */ empty: u8, /** nodes that do not give our token accounts by address */ noacc: u8, /** nodes that refuse the history of a token account */ no_hist: u8, /** nodes that do not know these transactions */ miss: (u8, Vec<String>), /** nodes that show the wallet as it was, so many slots behind */ old: Option<(u8, u64, Value)>, /** 1: another copy lands than the one the stream shows, 2: and it lands unseen; 3 and 4: the steps after that */ alt: u8, alt_at: Option<Instant>, /** 1: the first node has no history, 2: the second */ weak: u8, /** the same: it never answers a question */ mute: u8, hold: bool, held: Vec<Vec<u8>>, no_status: bool, dead2: bool, seq: u8, seq_at: Option<Instant>, only2: bool, dead1: bool, no_tx: bool, no_sale: bool, miss_entry: bool, seen_in: bool, refuse: bool, gone_fee: u64, reads: u32, stuck_bh: Option<[u8; 32]>, m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool, stale2: bool, hide: bool, lose: bool, lost: u32, /** copies of what is in the chain already */ again: u32, bht: std::collections::HashMap<[u8; 32], u64> }
impl Net {
    fn send(&mut self, sig: &[u8], signer: Pk, ok: bool, fee: u64, keys: &[Pk], evs: &[Vec<u8>]) {
        if self.silent { return; }
        if self.miss_entry && signer == self.m.me && ok && !self.seen_in { self.seen_in = true; println!("the stream loses our entry"); return; }
        let keys: Vec<Pk> = keys.iter().filter(|k| **k != *gd::PUMPSWAP).copied().collect(); // synth names the program itself
        let mut u = synth(self.slot, self.idx, signer, ok, None, fee, &keys, evs);
        u.transaction.as_mut().unwrap().signature = sig.to_vec();
        let mut b = SubscribeUpdate { transaction: Some(u), ..Default::default() }.encode_to_vec();
        let mut f = vec![0u8]; f.extend((b.len() as u32).to_be_bytes()); f.append(&mut b);
        let _ = self.feed.send(f);
    }
    fn run(&mut self, raw: &[u8]) -> Res {
        self.idx += 1;
        let b0 = self.m.sim.lam(&self.m.me);
        let r = self.m.sim.run(raw);
        let (t, _) = arbx::tx::parse_wire(raw).unwrap();
        if t.keys[0] == self.m.me { // as getTransaction tells it
            let (mut keys, me): (Vec<String>, _) = (t.keys.iter().map(b58).collect(), b58(&gd::PUMPSWAP));
            let pi = keys.iter().position(|k| *k == me).unwrap_or_else(|| { keys.push(me); keys.len() - 1 });
            let ins: Vec<Value> = r.evs.iter().map(|e| { let mut d = gd::EV_CPI.to_vec(); d.extend(e); json!({"programIdIndex": pi, "accounts": [], "data": bs58::encode(d).into_string()}) }).collect();
            self.hist.push(json!({"slot": self.slot, "blockTime": 1_797_000_000u64, "transaction": {"signatures": [bs58::encode(&raw[1..65]).into_string()], "message": {"accountKeys": keys}},
                "meta": {"err": r.err, "fee": r.fee, "innerInstructions": [{"index": 0, "instructions": ins}], "loadedAddresses": {"writable": [], "readonly": []}, "preBalances": [b0], "postBalances": [self.m.sim.lam(&self.m.me)]}}));
        }
        self.send(&raw[1..65], t.keys[0], r.err.is_none(), r.fee, &t.keys[1..], &r.evs);
        r
    }
    fn by(&mut self, who: u8, ixs: Vec<Ix>) { self.n += 1; let k = key(who); let mut v = vec![build::cu_limit_ix(400_000 + self.n)]; v.extend(ixs); let raw = build::sign(&build::compile_v0(pkof(&k), &v, [9; 32], &[], &[]).unwrap(), &k); let r = self.run(&raw); assert!(r.err.is_none(), "{:?} {:?}", r.err, r.logs); }
    fn norm(&mut self, sol: u64) { let i = buy_v2(&self.m.norm, pkof(&key(3)), ix::buyback(0), sol); self.by(3, vec![i]); }
    fn swap(&mut self, sol: u64, back: bool) {
        let (s, u) = (self.m.side.clone(), pkof(&key(3)));
        let i = if back { let (b, q) = (self.m.sim.tokens(&s.base_vault), self.m.sim.tokens(&s.quote_vault)); buy_v2(&s, u, ix::buyback(2), (sol as u128 * q as u128 / b as u128) as u64) } else { ix::sell_v2(&s, u, ix::buyback(2), sol, 1) };
        self.by(3, vec![i]);
    }
    fn high(&self) -> bool { let t = |k: &Pk| self.m.sim.tokens(k) as f64; let (s, n) = (&self.m.side, &self.m.norm); t(&s.base_vault) / t(&s.quote_vault) > t(&n.quote_vault) / t(&n.base_vault) }
    /// a CreatePoolEvent as the program writes it (the fields the reader uses)
    fn created(&mut self, pool: Pk, creator: Pk, base: Pk, quote: Pk, b: u64, q: u64, index: u16, liq: u64) {
        let mut e = vec![0u8; 340];
        e[..8].copy_from_slice(&gd::EV_CREATE_POOL);
        e[16..18].copy_from_slice(&index.to_le_bytes()); e[18..50].copy_from_slice(&creator); e[50..82].copy_from_slice(&base); e[82..114].copy_from_slice(&quote);
        e[116..124].copy_from_slice(&b.to_le_bytes()); e[124..132].copy_from_slice(&q.to_le_bytes()); e[156..164].copy_from_slice(&liq.to_le_bytes()); e[173..205].copy_from_slice(&pool);
        self.idx += 1; self.n += 1;
        let mut sig = [0u8; 64]; sig[..4].copy_from_slice(&self.n.to_le_bytes()); sig[5] = 7;
        self.send(&sig, creator, true, 5_000, &[pool], &[e]);
    }
    fn account(&self, k: &Pk) -> Value {
        // the two program accounts: only their heads are asked for
        for (p, s) in [("6naEzKeUuFh1Jeeu51NXQgr5qkXgXtc9WKNct4xynVJc", 477_469_907u64), ("75Uu23mqWBb8LM8vDppqC1mQAnCcBuLXhVaDezVMQLRw", 471_854_409)] { if *k == arbx::tx::pk(p) { let mut d = vec![3u8, 0, 0, 0]; d.extend(s.to_le_bytes()); d.resize(45, 0); return json!({"lamports": 1, "owner": "BPFLoaderUpgradeab1e11111111111111111111111", "data": [base64::engine::general_purpose::STANDARD.encode(d), "base64"], "executable": false, "rentEpoch": 0, "space": 45}); } }
        self.m.sim.get(k).map_or(Value::Null, |a| json!({"lamports": a.lamports, "owner": b58(&a.owner.to_bytes()), "data": [base64::engine::general_purpose::STANDARD.encode(&a.data), "base64"], "executable": false, "rentEpoch": 0, "space": a.data.len()})) }
    /// the node and the sender
    fn answer(&mut self, q: &Value, first: bool) -> Value {
        if (self.dead1 && first) || (self.dead2 && !first) || (self.no_tx && q["method"] == "getTransaction") { return json!({"__error": "not available in your plan"}); }
        if q["method"] == "getTokenAccountsByOwner" { self.reads += 1; }
        let who = if first { 1u8 } else { 2 };
        if self.noacc & who != 0 && q["method"] == "getMultipleAccounts" && q["params"][0].as_array().unwrap().iter().any(|k| *k == b58(&ata(&self.m.me, &self.m.side.lp_mint, &TOKEN_2022)).as_str()) { return json!({"__error": "Too many requests"}); }
        if q["method"] == "getTokenAccountsByOwner" { if self.empty & who != 0 { return json!({"context": {"slot": self.slot}, "value": []}); } if let Some((w, behind, v)) = &self.old { if w & who != 0 { return json!({"context": {"slot": self.slot - behind}, "value": v}); } } }
        if self.no_hist & who != 0 && q["method"] == "getSignaturesForAddress" && q["params"][0] != b58(&self.m.me).as_str() && q["params"][0] != b58(&gd::PUMPSWAP).as_str() { return json!({"__error": "Too many requests"}); }
        if self.miss.0 & who != 0 { let l = self.miss.1.clone(); match q["method"].as_str().unwrap_or("") { "getSignaturesForAddress" if q["params"][0] != b58(&gd::PUMPSWAP).as_str() => return Value::Array(self.hist.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0]) && !l.iter().any(|x| t["transaction"]["signatures"][0] == x.as_str())).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect()), "getTransaction" if l.iter().any(|x| q["params"][0] == x.as_str()) => return Value::Null, _ => {} } }
        let some = json!(bs58::encode([5u8; 64]).into_string()); if q["method"] == "getSignaturesForAddress" && q["params"][0] == b58(&gd::PUMPSWAP).as_str() { return json!([{"signature": some, "slot": self.slot, "err": null}]); }
        if q["method"] == "getTransaction" && q["params"][0] == some { return if self.weak & (if first { 1 } else { 2 }) != 0 { Value::Null } else { json!({"slot": self.slot}) }; }
        if self.weak & (if first { 1 } else { 2 }) != 0 { match q["method"].as_str().unwrap_or("") { "getSignaturesForAddress" => return json!([]), "getTransaction" => return Value::Null, "getSignatureStatuses" => { let s = self.slot; return json!({"context": {"slot": s}, "value": q["params"][0].as_array().unwrap().iter().map(|g| self.hist.iter().find(|t| t["transaction"]["signatures"][0] == *g && t["slot"].as_u64().unwrap() + 150 > s).map_or(Value::Null, |t| json!({"slot": t["slot"], "err": t["meta"]["err"], "confirmationStatus": "confirmed"}))).collect::<Vec<_>>()}); } _ => {} } }
        if self.no_status && q["method"] == "getSignatureStatuses" { return json!({"context": {"slot": self.slot}, "value": q["params"][0].as_array().unwrap().iter().map(|_| Value::Null).collect::<Vec<_>>()}); }
        if let (true, true, Some((s, _)), "getTokenAccountsByOwner") = (self.hide, (first && !self.only2) || (!first && (self.stale2 || self.only2)), self.stale, q["method"].as_str().unwrap_or("")) { return json!({"context": {"slot": s}, "value": []}); }
        // (nor by its address: our two token accounts are not there yet at its slot)
        if let (true, true, Some((s, _)), "getMultipleAccounts") = (self.hide, (first && !self.only2) || (!first && (self.stale2 || self.only2)), self.stale, q["method"].as_str().unwrap_or("")) {
            let own = [b58(&ata(&self.m.me, &self.m.side.lp_mint, &TOKEN_2022)), b58(&ata(&self.m.me, &self.m.coin, &TOKEN_2022))]; let ks: Vec<&str> = q["params"][0].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
            if ks.iter().any(|k| own.iter().any(|o| o == k)) { return json!({"context": {"slot": s}, "value": ks.iter().map(|k| if own.iter().any(|o| o == k) { Value::Null } else { self.account(&arbx::tx::pk(k)) }).collect::<Vec<_>>()}); }
        }
        if let (Some((s, b)), true) = (self.stale, (first && !self.only2) || (!first && (self.stale2 || self.only2))) { match q["method"].as_str().unwrap_or("") {
            "getLatestBlockhash" => return json!({"context": {"slot": s}, "value": {"blockhash": bs58::encode(b).into_string(), "lastValidBlockHeight": s + 150}}),
            "getSlot" => return json!(s),
            "getSignatureStatuses" => return json!({"context": {"slot": s}, "value": q["params"][0].as_array().unwrap().iter().map(|_| Value::Null).collect::<Vec<_>>()}),
            _ => {} } }
        let ctx = |v: Value, s: u64| json!({"context": {"slot": s}, "value": v});
        *self.asked.entry(q["method"].as_str().unwrap_or("").into()).or_default() += 1;
        match q["method"].as_str().unwrap_or("") {
            "getSignatureStatuses" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|s| self.hist.iter().find(|t| t["transaction"]["signatures"][0] == *s).map_or(Value::Null, |t| json!({"slot": t["slot"], "err": t["meta"]["err"], "confirmationStatus": "confirmed"}))).collect()), self.slot),
            "getSignaturesForAddress" => Value::Array(self.hist.iter().rev().filter(|t| t["transaction"]["message"]["accountKeys"].as_array().unwrap().contains(&q["params"][0])).map(|t| json!({"signature": t["transaction"]["signatures"][0], "slot": t["slot"], "err": t["meta"]["err"]})).collect()),
            "getTransaction" => self.hist.iter().find(|t| t["transaction"]["signatures"][0] == q["params"][0]).cloned().unwrap_or(Value::Null),
            "getHealth" => json!("ok"),
            "getBlockHeight" => json!(self.slot.saturating_sub(40)),
            "getGenesisHash" => json!("5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d"),
            "getSlot" => json!(self.slot),
            "getBalance" => ctx(json!(self.m.sim.lam(&self.m.me)), self.slot),
            "getLatestBlockhash" => ctx(json!({"blockhash": bs58::encode(self.bh).into_string(), "lastValidBlockHeight": self.slot + 150}), self.slot),
            "getMultipleAccounts" => ctx(Value::Array(q["params"][0].as_array().unwrap().iter().map(|k| self.account(&arbx::tx::pk(k.as_str().unwrap()))).collect()), self.slot),
            "getTokenAccountsByOwner" => { let me = self.m.me; let v: Vec<Value> = [ata(&me, &self.m.side.lp_mint, &TOKEN_2022), ata(&me, &self.m.coin, &TOKEN_2022)].iter().filter(|k| self.m.sim.get(k).is_some()).map(|k| json!({"pubkey": b58(k), "account": self.account(k)})).collect(); ctx(json!(v), self.slot) }
            "getTokenLargestAccounts" => ctx(Value::Array((0..20u8).map(|i| json!({"address": b58(&[i + 1; 32]), "amount": if i < 3 { NB as u128 * (i as u128 + 1) } else { BAGC as u128 }.to_string(), "decimals": 6})).collect()), self.slot),
            "sendTransaction" => {
                let s = q["params"][0].as_str().unwrap();
                let raw = base64::engine::general_purpose::STANDARD.decode(s).or_else(|_| bs58::decode(s).into_vec()).unwrap();
                if let Some(t) = self.left_at { self.exit_us.push(t.elapsed().as_nanos() as f64 / 1e3); }
                let (t, _) = arbx::tx::parse_wire(&raw).unwrap();
                let bh = bh_of(&raw, &t); let age = self.bhs.get(&bh).map(|s| self.slot.saturating_sub(*s));
                if age.is_none_or(|a| a > 150) { self.dead += 1; return json!(bs58::encode(&raw[1..65]).into_string()); } // the leaders drop it, the sender says "taken"
                if self.hold { self.held.push(raw.clone()); return json!(bs58::encode(&raw[1..65]).into_string()); }
                if self.alt > 0 { let (a, b) = (t.keys.contains(&self.m.side.pool), t.keys.contains(&self.m.norm.pool)); let gone = json!(bs58::encode(&raw[1..65]).into_string());
                    if self.alt <= 2 && a && b { let keep: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect(); let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h); println!("block N, dropped, shown: withdrawal and sale in one {:?}", r.err); for (k, a) in keep { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); } self.alt += 2; return gone; }
                    if self.alt >= 3 && self.alt <= 4 && a && !b { let q = self.alt == 4; self.silent = q; let r = self.run(&raw); self.silent = false; println!("block N for good: the withdrawal alone {:?}{}", r.err, if q { ", the stream does not show it" } else { "" }); self.alt = 5; self.alt_at = Some(Instant::now()); return gone; }
                    if self.alt <= 4 || self.alt_at.is_some_and(|t| t.elapsed() < Duration::from_millis(40)) { return gone; } }
                if self.seq > 0 { let (a, b) = (t.keys.contains(&self.m.side.pool), t.keys.contains(&self.m.norm.pool)); let gone = json!(bs58::encode(&raw[1..65]).into_string());
                    match self.seq { 1 => { if a && !b { let r = self.run(&raw); println!("block N: the withdrawal alone {:?}", r.err); if r.err.is_none() { self.seq = 2; } } return gone; }
                        2 => { if b && !a { let keep: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect(); let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h); println!("block N+1, dropped: the sale {:?}", r.err); for (k, a) in keep { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); } self.seq = 3; self.seq_at = Some(Instant::now()); } return gone; }
                        _ => if self.seq_at.is_some_and(|t| t.elapsed() < Duration::from_millis(60)) { return gone; } } }
                if self.no_sale && t.keys.contains(&self.m.norm.pool) && lp_out(self) { self.lost += 1; return json!(bs58::encode(&raw[1..65]).into_string()); }
                if self.lose { self.lost += 1; return json!(bs58::encode(&raw[1..65]).into_string()); } // gone on the way
                if self.fork.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) || (self.fork.is_none() && self.forked == 0 && self.want_fork) {
                    if self.fork.is_none() { // the block with our exit: on the stream, and then dropped by the chain
                        self.fork = Some(Instant::now());
                        let b: Vec<_> = t.keys.iter().map(|k| (*k, self.m.sim.get(k))).collect();
                        let h = self.hist.len(); let r = self.run(&raw); self.hist.truncate(h);
                        println!("in a block that is dropped: {:?}", r.err);
                        for (k, a) in b { if a.as_ref().is_some_and(|a| a.executable) { continue; } self.m.sim.set(&k, a.unwrap_or_default()); }
                    }
                    self.forked += 1;
                    return json!(bs58::encode(&raw[1..65]).into_string());
                }
                // the chain takes no transaction twice as long as its blockhash lives; LiteSVM forgets a signature after 32 others and would
                let name = bs58::encode(&raw[1..65]).into_string(); if self.hist.iter().any(|t| t["transaction"]["signatures"][0] == name.as_str()) { self.again += 1; return json!(name); }
                let r = self.run(&raw);
                self.got.push((bs58::encode(&raw[1..65]).into_string(), r.err.is_none()));
                json!(bs58::encode(&raw[1..65]).into_string())
            }
            m => { println!("the node was asked for {m}"); Value::Null }
        }
    }
}
fn lp_out(_: &Net) -> bool { true }
type N = Arc<Mutex<Net>>;
/// the recent blockhash of a v0 / legacy message
fn bh_of(raw: &[u8], t: &arbx::tx::Tx) -> [u8; 32] { let _ = t; let mut o = 65; if raw[o] & 0x80 != 0 { o += 1; } o += 3; let n = raw[o] as usize; o += 1 + 32 * n; raw[o..o + 32].try_into().unwrap() }

async fn feed_server(l: tokio::net::TcpListener, tx: tokio::sync::broadcast::Sender<Vec<u8>>) {
    while let Ok((s, _)) = l.accept().await {
        let _ = s.set_nodelay(true);
        let tx = tx.clone();
        tokio::spawn(async move {
            let Ok(mut c) = h2::server::handshake(s).await else { return };
            while let Some(Ok((req, mut resp))) = c.accept().await {
                let mut rx = tx.subscribe();
                tokio::spawn(async move {
                    let _body = req.into_body();
                    let Ok(mut st) = resp.send_response(http::Response::builder().status(200).header("content-type", "application/grpc").body(()).unwrap(), false) else { return };
                    loop { match rx.recv().await { Ok(b) => if st.send_data(bytes::Bytes::from(b), false).is_err() { return }, Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}, Err(_) => return } }
                });
            }
        });
    }
}
async fn rpc_server(l: tokio::net::TcpListener, net: N, first: bool) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    while let Ok((mut s, _)) = l.accept().await {
        let _ = s.set_nodelay(true);
        let net = net.clone();
        tokio::spawn(async move {
            let (mut buf, mut x) = (Vec::new(), vec![0u8; 65_536]);
            loop {
                let (h, len) = loop {
                    if let Some(h) = buf.windows(4).position(|w: &[u8]| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
                        let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
                        if buf.len() >= h + 4 + len { break (h, len); }
                    }
                    let Ok(n) = s.read(&mut x).await else { return }; if n == 0 { return; } buf.extend(&x[..n]);
                };
                let body: Vec<u8> = buf[h + 4..h + 4 + len].to_vec();
                buf.drain(..h + 4 + len);
                let r = match serde_json::from_slice::<Value>(&body) { Ok(q) => { while net.lock().unwrap().mute & (if first { 1 } else { 2 }) != 0 && q["method"] != "sendTransaction" { tokio::time::sleep(Duration::from_millis(100)).await; } let v = net.lock().unwrap().answer(&q, first); if v["__error"].is_string() { json!({"jsonrpc": "2.0", "id": q["id"], "error": {"code": -32600, "message": v["__error"]}}).to_string() } else { json!({"jsonrpc": "2.0", "id": q["id"], "result": v}).to_string() } } Err(_) => "{}".into() };
                if s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{r}", r.len()).as_bytes()).await.is_err() { return; }
            }
        });
    }
}
struct Child(std::process::Child);
impl Drop for Child { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }
/// `out`: its folder; what it says goes to stdoutN.log, or into a pipe that the caller closes
fn begin(dir: &str, n: u32, out: &str, new: bool, piped: bool) -> Child {
    let log = std::fs::File::create(format!("{dir}/stdout{n}.log")).unwrap();
    let mut c = std::process::Command::new(bin());
    c.args(["live", "--config", &format!("{dir}/lpbot.toml"), "--out", &format!("{dir}/{out}"), "--start-live", "--max-sol", "2"]).args(if new { vec!["--new-test"] } else { vec![] }).current_dir(dir).stdin(std::process::Stdio::piped());
    if piped { c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()); } else { c.stdout(log.try_clone().unwrap()).stderr(log); }
    // a clock that can be set back while it runs (tests/shim.c)
    if let Ok(s) = std::env::var("LPBOT_SHIM") { c.env("LD_PRELOAD", s).env("LPBOT_SHIFT", format!("{dir}/shift")); }
    let mut c = c.spawn().unwrap();
    let _ = c.stdin.take().unwrap().write_all(b"a passphrase only for this test\n");
    Child(c)
}
fn bin() -> String { std::env::var("LPBOT_BIN").expect("LPBOT_BIN") }
fn start(dir: &str, n: u32, new: bool) -> Child { begin(dir, n, "out", new, false) }
/// another command of the program -> (did it end well, everything it said)
fn tell(dir: &str, args: &[&str]) -> (bool, String) { let o = std::process::Command::new(bin()).args(args).current_dir(dir).output().unwrap(); (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))) }
/// the end of a process within `secs`
fn ended(c: &mut Child, secs: u64) -> Option<std::process::ExitStatus> { let t = Instant::now(); loop { if let Some(c) = c.0.try_wait().unwrap() { return Some(c); } if t.elapsed().as_secs() >= secs { return None; } std::thread::sleep(Duration::from_millis(20)); } }
fn journal(dir: &str) -> Vec<Value> { journal_of(dir, "out") }
fn journal_of(dir: &str, out: &str) -> Vec<Value> { std::fs::read_to_string(format!("{dir}/{out}/journal.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() }
fn wait(what: &str, secs: u64, f: impl Fn() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed().as_secs() < secs, "waited {secs} s for: {what}"); std::thread::sleep(Duration::from_millis(5)); } println!("{:6.1} s  {what}", t.elapsed().as_secs_f64()); }


fn lp(net: &N) -> u64 { let n = net.lock().unwrap(); n.m.sim.tokens(&ata(&n.m.me, &n.m.side.lp_mint, &TOKEN_2022)) }
fn coins(net: &N) -> u64 { let n = net.lock().unwrap(); n.m.sim.tokens(&ata(&n.m.me, &n.m.coin, &TOKEN_2022)) }
fn op_out(net: &N) -> u64 { let mut n = net.lock().unwrap(); let (o, side) = (n.m.op, n.m.side.clone()); let l = n.m.sim.tokens(&ata(&o, &side.lp_mint, &TOKEN_2022)); n.left_at = Some(Instant::now()); n.by(2, vec![ix::withdraw(&side, o, l, 0, 0)]); n.slot }
fn slot(net: &N) -> u64 { net.lock().unwrap().slot }
fn status(dir: &str) -> String { std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap_or_default().lines().filter(|l| l.contains("LIVE") || l.contains("DEPOSIT") || l.contains("THE TEST")).collect::<Vec<_>>().join("\n") }
/// slots until our provider tokens are out (None: not within `secs`)
fn out_after(net: &N, s0: u64, secs: u64) -> Option<u64> { let t = Instant::now(); while lp(net) > 0 { if t.elapsed().as_secs() >= secs { return None; } std::thread::sleep(Duration::from_millis(5)); } Some(slot(net) - s0) }
fn signal(c: &Child, s: &str) { std::process::Command::new("kill").args([s, &c.0.id().to_string()]).status().unwrap(); }
/// everything out, everything sold
fn clean(net: &N) -> bool { lp(net) == 0 && coins(net) == 0 }

fn show(dir: &str, out: &str) { for v in journal_of(dir, out).iter().filter(|v| !["accounts read", "a sender did not take it", "decision", "entry sent"].contains(&v["ev"].as_str().unwrap_or(""))).rev().take(22).collect::<Vec<_>>().into_iter().rev() { println!("  | {}", v.to_string().chars().take(260).collect::<String>()); } }
fn ledger_of(dir: &str, out: &str) -> Value { serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{out}/ledger.json")).unwrap_or_default()).unwrap_or(Value::Null) }
fn book(dir: &str, out: &str, net: &N) { let l = ledger_of(dir, out); let n = net.lock().unwrap(); println!("the ledger: {} deposit(s), {} open, {} unsettled, realized {}; the wallet since the start: {}; stopped for good: {}", l["deposits"], l["open"].as_array().map_or(0, |v| v.len()), l["unsettled"].as_array().map_or(0, |v| v.len()), l["realized"], n.m.sim.lam(&n.m.me) as i64 - 2_150_000_000, l["stopped_for_good"]); }

fn sleep(s: f64) { std::thread::sleep(Duration::from_secs_f64(s)); }
fn wallet(net: &N) -> i64 { let n = net.lock().unwrap(); n.m.sim.lam(&n.m.me) as i64 }
fn pay(net: &N, sol: f64) { let mut n = net.lock().unwrap(); let me = n.m.me; let mut a = n.m.sim.get(&me).unwrap(); a.lamports = (a.lamports as i64 + (sol * 1e9) as i64) as u64; n.m.sim.set(&me, a); }
fn turn(net: &N, bit: u8, off: bool) { let mut n = net.lock().unwrap(); let c = *gd::GLOBAL_CONFIG; let mut x = n.m.sim.get(&c).unwrap(); if off { x.data[56] |= bit; } else { x.data[56] &= !bit; } n.m.sim.set(&c, x); }
fn tty(dir: &str, cmd: &str, lines: &[(&str, &str)], n: &str, secs: u64) -> (bool, String) {
    let log = format!("{dir}/tty{n}.log"); let _ = std::fs::remove_file(&log);
    let mut c = std::process::Command::new("script").args(["-qefc", &format!("{} {cmd}", bin()), &log]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
    let mut i = c.stdin.take().unwrap(); let t = Instant::now(); let text = || std::fs::read_to_string(&log).unwrap_or_default();
    for (w, l) in lines { while !text().contains(w) && t.elapsed().as_secs() < 60 && c.try_wait().unwrap().is_none() { sleep(0.05); } sleep(0.3); let _ = i.write_all(format!("{l}\n").as_bytes()); }
    let t = Instant::now(); let ok = loop { if let Some(s) = c.try_wait().unwrap() { break s.success(); } if t.elapsed().as_secs() > secs { let p = c.id(); let kids = std::fs::read_to_string(format!("/proc/{p}/task/{p}/children")).unwrap_or_default(); for k in kids.split_whitespace() { let _ = std::process::Command::new("kill").args(["-9", k]).status(); } let _ = c.kill(); let _ = c.wait(); println!("   (killed after {secs} s)"); break false; } sleep(0.05); };
    (ok, text().lines().filter(|l| !l.starts_with("Script")).collect::<Vec<_>>().join("\n"))
}
const PASSW: &str = "a passphrase only for this test";
/// withdrawn, not sold, killed, the ledger empty
fn only_coins(dir: &str, net: &N, a: &mut Child) -> u64 { net.lock().unwrap().no_sale = true; op_out(net); wait("the withdrawal", 40, || lp(net) == 0); sleep(0.1); a.0.kill().unwrap(); a.0.wait().unwrap(); net.lock().unwrap().no_sale = false; std::fs::write(format!("{dir}/out/ledger.json"), "").unwrap(); coins(net) }
fn chk(dir: &str, out: &str) -> String { let (ok, t) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2", "--out", &format!("{dir}/{out}")]); format!("(good end: {ok}) {}", t.lines().filter(|l| l.contains("FAIL") || l.contains("READY") || l.contains("KNOWN") || l.contains("START") || l.contains("RUNNING") || l.contains("coins")).collect::<Vec<_>>().join("\n   ")) }


// ------------------------------------------------------------------------------------------------ the points of build 5
/// the signatures of our withdrawals (transactions of ours that touch the side pool and that went through, but for the entry) (the reviewer's)
fn outs(net: &N) -> Vec<String> { let n = net.lock().unwrap(); let (me, p) = (b58(&n.m.me), b58(&n.m.side.pool)); let v: Vec<String> = n.hist.iter().filter(|t| { let k = t["transaction"]["message"]["accountKeys"].as_array().unwrap(); k[0] == me.as_str() && k.iter().any(|x| *x == p.as_str()) && t["meta"]["err"].is_null() }).map(|t| t["transaction"]["signatures"][0].as_str().unwrap().to_string()).collect(); v[1..].to_vec() }
/// the list of the wallet's token accounts as a node shows it now (the reviewer's)
fn list(net: &N) -> Value { let n = net.lock().unwrap(); let me = n.m.me; json!([ata(&me, &n.m.side.lp_mint, &TOKEN_2022), ata(&me, &n.m.coin, &TOKEN_2022)].iter().filter(|k| n.m.sim.get(k).is_some()).map(|k| json!({"pubkey": b58(k), "account": n.account(k)})).collect::<Vec<_>>()) }
const SAY: &[(&str, &str)] = &[("to sell them", "SELL"), ("assphrase", PASSW)];
fn cmds(dir: &str) -> (String, String) { (format!("sell-coins --config {dir}/lpbot.toml --out {dir}/out"), format!("send-back --config {dir}/lpbot.toml --out {dir}/out --to {}", b58(&pkof(&key(77))))) }
fn open_of(dir: &str) -> usize { ledger_of(dir, "out")["open"].as_array().map_or(99, |v| v.len()) }
/// everything out, sold and in the book; the program is told to end and ends well; the book is the wallet's
fn good_end(dir: &str, net: &N, a: &mut Child) {
    wait("the coins are sold", 60, || clean(net)); wait("the book is closed", 60, || { let l = ledger_of(dir, "out"); l["open"] == json!([]) && l["unsettled"].as_array().is_none_or(|v| v.is_empty()) });
    show(dir, "out"); book(dir, "out", net); let (l, real) = (ledger_of(dir, "out"), wallet(net) - 2_150_000_000);
    assert!((l["realized"].as_i64().unwrap() - real).abs() <= 10_000, "the book {} and the wallet {real}", l["realized"]); assert!(l["stopped_for_good"].is_null(), "{}", l["stopped_for_good"]); assert_eq!(l["deposits"], 1);
    std::fs::write(format!("{dir}/STOP"), "").unwrap(); assert!(ended(a, 120).expect("it ends").success());
}
/// 1. (the reviewer's V7 with a verdict) THE DEPOSIT IS OPEN and the first node calls the wallet empty for 60 seconds at fresh slots. The ledger must keep the
/// deposit all the time, and we must be out in time when he leaves. `alone`: the second node does not answer at all; `list_only`: the first node does not
/// give our accounts by address either (then it has no word about them, and the second one has)
fn open_beside(name: &str, alone: bool, list_only: bool) { life(name, false, |dir, net, mut a| {
    { let mut n = net.lock().unwrap(); n.empty = 1; n.dead2 = alone; n.noacc = u8::from(list_only); }
    let t = Instant::now(); while t.elapsed().as_secs() < 60 { sleep(1.0); assert_eq!(open_of(dir), 1, "after {:.0} s the ledger names no deposit any more, {} provider tokens are in the wallet", t.elapsed().as_secs_f64(), lp(net)); } assert!(lp(net) > 0); println!("{name}: 60 seconds beside an empty node: the ledger names the deposit all the time");
    let s = op_out(net); let o = out_after(net, s, 60); println!("{name}: he leaves; out after {o:?} slots, the first node still calls the wallet empty"); assert!(o.is_some_and(|o| o <= 40)); good_end(dir, net, &mut a);
}); }
#[test] #[ignore] fn a_open_beside_an_empty_node() { open_beside("p1", false, false) }
#[test] #[ignore] fn a_open_and_the_only_node_that_answers_is_empty() { open_beside("p2", true, false) }
#[test] #[ignore] fn a_open_beside_a_node_that_shows_nothing_at_all() { open_beside("p3", false, true) }
/// 1. (V4 with a verdict) COINS WAIT FOR THEIR SALE, sales are lost for 20 seconds, and the first node (`e` 1) or both (3) call the wallet empty: the deposit
/// stays in the book, and the coins are sold as soon as it is possible
fn selling_beside(name: &str, e: u8) { life(name, false, |dir, net, mut a| {
    net.lock().unwrap().no_sale = true; op_out(net); wait("the withdrawal", 40, || lp(net) == 0); net.lock().unwrap().empty = e; let c = coins(net); assert!(c > 0);
    let t = Instant::now(); while t.elapsed().as_secs() < 20 { sleep(0.5); assert_eq!((coins(net), open_of(dir)), (c, 1), "after {:.0} s", t.elapsed().as_secs_f64()); } net.lock().unwrap().no_sale = false; println!("{name}: 20 seconds beside empty nodes: {c} coins and the deposit are in the book all the time; sales are possible again");
    good_end(dir, net, &mut a); println!("{name}: the node(s) still call the wallet empty: {e}");
}); }
#[test] #[ignore] fn b_selling_beside_an_empty_node() { selling_beside("q1", 1) }
#[test] #[ignore] fn b_selling_and_both_nodes_show_an_empty_list() { selling_beside("q3", 3) }
/// 1. A START beside an empty node: the ledger names the deposit, so its accounts are read by address, and it is taken over at once
#[test] #[ignore] fn c_a_start_beside_an_empty_node() { life("r1", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap(); net.lock().unwrap().empty = 3; let mut b = begin(dir, 2, "out", false, false); wait("the second start has found it", 60, || journal(dir).iter().any(|v| v["ev"] == "deposit found at the start")); let s = journal(dir); let s = s.iter().rev().find(|v| v["ev"] == "start").unwrap(); println!("r1: both lists are empty; the start says found: {}", s["found"]); assert_eq!(s["found"], 1); sleep(8.0); assert_eq!(open_of(dir), 1); assert!(lp(net) > 0);
    let s = op_out(net); let o = out_after(net, s, 60); println!("r1: out after {o:?} slots"); assert!(o.is_some_and(|o| o <= 40)); good_end(dir, net, &mut b);
}); }
/// 1. and a start in a new folder, whose ledger knows nothing: the first node calls the wallet empty, the second one shows the deposit
#[test] #[ignore] fn c_a_new_folder_beside_an_empty_node() { life("r2", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap(); net.lock().unwrap().empty = 1; std::fs::write(format!("{dir}/STOP"), "").unwrap(); let mut b = begin(dir, 2, "out2", true, false); let t = Instant::now(); wait("it is found and left", 60, || lp(net) == 0); println!("r2: out {:.0} seconds after the start", t.elapsed().as_secs_f64()); wait("the coins are sold", 60, || clean(net)); show(dir, "out2"); let e = ended(&mut b, 200).expect("it ends"); println!("r2: ended {e}"); assert!(clean(net));
}); }
/// 3. and 4. `check`, `sell-coins`, `send-back` ASK EVERY NODE: one with an empty list, one that does not answer, one that lags and one that does not tell its list
#[test] #[ignore] fn d_the_commands_ask_every_node() { life("s", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); std::fs::write(format!("{dir}/out/ledger.json"), "{\"open\":[]}").unwrap(); let (sell, back) = cmds(dir); let o = outs(net); println!("{c} coins of ours in the wallet, the ledger does not know them");
    let set = |empty: u8, dead2: bool, miss: u8, no_hist: u8| { let mut n = net.lock().unwrap(); (n.empty, n.dead2, n.miss, n.no_hist) = (empty, dead2, (miss, o.clone()), no_hist); };
    let mut k = 0; let mut ask = |t: &str| -> (String, String, String) { k += 1; let x = (tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2", "--out", &format!("{dir}/out")]).1, tty(dir, &sell, &[("to sell them", "no")], &format!("s{k}"), 90).1, tty(dir, &back, &[("again", "no")], &format!("b{k}"), 90).1); println!("\n== {t}\ncheck: {}\nsell-coins: {}\nsend-back: {}", x.0.lines().filter(|l| l.contains("FAIL") || l.contains("coins") || l.contains("READY") || l.contains("KNOWN")).collect::<Vec<_>>().join("\n   "), x.1, x.2); assert!(!x.0.contains("EVERYTHING IS READY") && !x.0.contains("RUNNING") && !x.2.contains("Type the address"), "{t}"); x };
    for e in [1, 2] { set(e, false, 0, 0); let (x, y, z) = ask(&format!("node {e} calls the wallet empty")); assert!(x.contains("OUR COINS") && x.contains("NOT SOLD") && y.contains("SELL COINS") && z.contains("NOT YET") && z.contains("OUR COINS")); }
    set(1, true, 0, 0); let (x, y, z) = ask("node 1 calls the wallet empty, node 2 does not answer"); assert!(x.contains("rpc_backup_url did not show the wallet's coins") && y.contains("rpc_backup_url did not show the wallet's coins") && y.contains("IT IS NOT KNOWN whether coins of ours wait for a sale") && z.contains("nothing is sent"));
    set(0, false, 1, 2); let (x, y, z) = ask("node 1 does not know our withdrawal yet, node 2 does not tell its list"); for t in [&x, &y, &z] { assert!(t.contains("NOT KNOWN WHOSE") && t.contains("rpc_backup_url did not tell its list") && !t.contains("stranger")); }
    set(0, false, 1, 0); let (x, y, _) = ask("node 1 does not know our withdrawal yet, node 2 is well"); assert!(x.contains("OUR COINS") && !x.contains("KNOWN WHOSE") && y.contains("SELL COINS") && !y.contains("more lie there"));
    assert_eq!(coins(net), c); set(0, false, 0, 0); let (ok, t) = tty(dir, &sell, SAY, "9", 420); println!("\n== all well\n{t}"); assert!(ok && t.contains("SOLD") && coins(net) == 0);
}); }
/// 4. (V3 with a verdict) WHAT `sell-coins` SAYS AT THE END: the sale is lost while the first node calls the wallet empty; the sale lands, nobody says so, and
/// the first node shows the wallet of before
#[test] #[ignore] fn e_sold_or_still_there() { life("t", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); std::fs::write(format!("{dir}/out/ledger.json"), "{\"open\":[]}").unwrap(); let (sell, _) = cmds(dir);
    let after = |net: &N, f: Box<dyn FnOnce(&mut Net) + Send>| { let net = net.clone(); let (l0, g0) = { let n = net.lock().unwrap(); (n.lost, n.got.len()) }; std::thread::spawn(move || { let t = Instant::now(); while { let n = net.lock().unwrap(); n.lost == l0 && n.got.len() == g0 } && t.elapsed().as_secs() < 90 { sleep(0.02); } f(&mut net.lock().unwrap()); }) };
    net.lock().unwrap().no_sale = true; let h = after(net, Box::new(|n| n.empty = 1)); let (_, x) = tty(dir, &sell, SAY, "1", 700); h.join().unwrap(); println!("== lost, node 1 calls the wallet empty, coins there {}: {x}", coins(net)); assert!(coins(net) == c && x.contains("NOT SOLD") && x.contains("still there") && !x.lines().any(|l| l.starts_with("SOLD")));
    let before = list(net); { let mut n = net.lock().unwrap(); n.empty = 0; n.no_sale = false; n.no_status = true; } let h = after(net, Box::new(move |n| n.old = Some((1, 60, before)))); let g = net.lock().unwrap().got.len(); let (_, x) = tty(dir, &sell, SAY, "2", 700); h.join().unwrap(); let g = net.lock().unwrap().got.len() - g; println!("== landed, nobody says so, node 1 shows the list of before, coins there {}, {g} sale(s): {x}", coins(net)); assert!(coins(net) == 0 && g == 1 && x.contains("SOLD") && !x.contains("still there"));
}); }
/// 2. THE ALARM (tools/lpbot-alarm.sh as it is, 10 seconds a look) beside the program
fn alarm(dir: &str) -> Child { let sh = std::env::var("ALARM").unwrap_or_else(|_| format!("{}/../../tools/lpbot-alarm.sh", env!("CARGO_MANIFEST_DIR"))); std::fs::write(format!("{dir}/alarm.conf"), format!("folder = {dir}/out\ncommand = printf '%s\\n' \"$1\" >> {dir}/rang\nevery = 60\nlook =\n")).unwrap(); Child(std::process::Command::new(&sh).arg(format!("{dir}/alarm.conf")).stdout(std::fs::File::create(format!("{dir}/alarm.log")).unwrap()).spawn().unwrap()) }
fn rang(dir: &str) -> String { std::fs::read_to_string(format!("{dir}/rang")).unwrap_or_default() }
/// it does not ring in a whole life: open for a minute, he leaves, sold, the stop file, the end
#[test] #[ignore] fn f_no_alarm_in_a_normal_life() { life("u1", false, |dir, net, mut a| { let _al = alarm(dir); sleep(60.0); let s = op_out(net); println!("u1: out after {:?} slots", out_after(net, s, 60)); good_end(dir, net, &mut a); sleep(45.0); println!("u1: the alarm said: {:?}\n{}", rang(dir), std::fs::read_to_string(format!("{dir}/alarm.log")).unwrap()); assert_eq!(rang(dir), ""); }); }
/// it lives and cannot get out: sales are refused after he left (`stop`: withdrawals are refused after the stop file)
fn stuck(name: &str, stop: bool) { life(name, false, |dir, net, mut a| {
    let _al = alarm(dir); sleep(15.0); assert_eq!(rang(dir), ""); let bit = if stop { 4 } else { 16 }; turn(net, bit, true); let t = Instant::now(); if stop { std::fs::write(format!("{dir}/STOP"), "").unwrap(); } else { op_out(net); }
    while rang(dir).is_empty() && t.elapsed().as_secs() < 130 { sleep(0.5); } println!("{name}: the alarm rings after {:.0} seconds: {}", t.elapsed().as_secs_f64(), rang(dir)); assert!(rang(dir).contains("A DEPOSIT DOES NOT GET OUT") && (55..=100).contains(&t.elapsed().as_secs()) && a.0.try_wait().unwrap().is_none());
    turn(net, bit, false); wait("everything is out and sold", 700, || clean(net)); if !stop { good_end(dir, net, &mut a); } else { assert!(ended(&mut a, 200).is_some()); } let t = Instant::now(); while !rang(dir).contains("well again") && t.elapsed().as_secs() < 60 { sleep(0.5); } println!("{name}: the alarm in the end:\n{}", rang(dir)); assert!(rang(dir).contains("LPBOT is well again"));
}); }
#[test] #[ignore] fn f_the_alarm_when_sales_are_refused() { stuck("u2", false) }
#[test] #[ignore] fn f_the_alarm_when_withdrawals_are_refused() { stuck("u3", true) }
/// the streams fall silent and no node answers: the program lives and can do nothing
#[test] #[ignore] fn f_the_alarm_when_the_providers_are_gone() { life("u4", false, |dir, net, mut a| {
    let _al = alarm(dir); sleep(15.0); assert_eq!(rang(dir), ""); { let mut n = net.lock().unwrap(); (n.silent, n.dead1, n.dead2) = (true, true, true); } let t = Instant::now(); while rang(dir).is_empty() && t.elapsed().as_secs() < 90 { sleep(0.5); } println!("u4: the alarm rings after {:.0} seconds: {}", t.elapsed().as_secs_f64(), rang(dir)); assert!(rang(dir).contains("THE PROGRAM SEES NOTHING") && rang(dir).contains("The streams are silent"));
    sleep(80.0); println!("u4: a minute later: {}", rang(dir)); assert!(rang(dir).contains("No node answers") && rang(dir).contains("A DEPOSIT DOES NOT GET OUT")); { let mut n = net.lock().unwrap(); (n.silent, n.dead1, n.dead2) = (false, false, false); } wait("all is well: out and sold", 120, || clean(net)); let t = Instant::now(); while !rang(dir).contains("well again") && t.elapsed().as_secs() < 90 { sleep(0.5); } println!("u4: the alarm in the end:\n{}", rang(dir)); assert!(rang(dir).contains("LPBOT is well again")); std::fs::write(format!("{dir}/STOP"), "").unwrap(); let _ = ended(&mut a, 200);
}); }

fn life(name: &str, piped: bool, what: impl FnOnce(&str, &N, Child)) {
    let dir = format!("{}/{name}", std::env::var("LPBOT_DIR").expect("LPBOT_DIR"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
    let (tx, _keep) = tokio::sync::broadcast::channel(100_000);
    let mut m = Market::new(1_031, 8_421, 2_150_000_000);
    let (coin, bagk) = (m.coin, pkof(&key(5)));
    m.sim.fund(&bagk, SOL); m.sim.token(&ata(&bagk, &coin, &TOKEN_2022), &coin, &bagk, BAGC, None); m.sim.token(&ata(&bagk, &wsol(), &arbx::pda::TOKEN_PROGRAM), &wsol(), &bagk, SOL, None);
    let (me, slot) = (m.me, m.slot);
    let net: N = Arc::new(Mutex::new(Net { empty: 0, noacc: 0, no_hist: 0, miss: (0, vec![]), old: None, alt: 0, alt_at: None, weak: 0, mute: 0, hold: false, held: vec![], no_status: false, dead2: false, seq: 0, seq_at: None, only2: false, dead1: false, no_tx: false, no_sale: false, miss_entry: std::env::var("MISS").is_ok(), seen_in: false, refuse: false, gone_fee: 0, reads: 0, stuck_bh: None, m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, again: 0, bht: Default::default() }));
    let (lf, lr, lr2) = rt.block_on(async { (tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()) });
    let (pf, pr, pr2) = (lf.local_addr().unwrap().port(), lr.local_addr().unwrap().port(), lr2.local_addr().unwrap().port());
    rt.spawn(feed_server(lf, tx)); rt.spawn(rpc_server(lr, net.clone(), true)); rt.spawn(rpc_server(lr2, net.clone(), false));
    let mut sec = key(1).to_bytes().to_vec(); sec.extend(me);
    std::fs::write(format!("{dir}/wallet.enc"), arbx::wallet::encrypt(&bs58::encode(sec).into_string(), b"a passphrase only for this test", 14).unwrap()).unwrap();
    std::fs::write(format!("{dir}/lpbot.toml"), format!(r#"
[[feed]]
name = "mock-a"
kind = "yellowstone-tx"
url = "http://127.0.0.1:{pf}"
[[feed]]
name = "mock-b"
kind = "yellowstone-tx"
url = "http://127.0.0.1:{pf}"

[live]
wallet = "{}"
wallet_keystore = "{dir}/wallet.enc"
rpc_url = "http://127.0.0.1:{pr}"
rpc_backup_url = "http://127.0.0.1:{pr2}"
deposit_sol = 0.5
max_total_sol = 2.0
max_open = 4
max_deposits = 20
loss_cap_sol = 0.6
max_exit_slots = 40
max_drop_pct = {}
allow_old_coins = true
stop_file = "{dir}/STOP"
[[live.send]]
name = "node-a"
kind = "rpc"
url = "http://127.0.0.1:{pr2}"
[[live.send]]
name = "node-b"
kind = "rpc"
url = "http://127.0.0.1:{pr}"
"#, b58(&me), "5.0")).unwrap();
    let a = begin(&dir, 1, "out", true, piped);
    wait("the program runs", 30, || std::path::Path::new(&format!("{dir}/out/status.txt")).exists());
    std::thread::sleep(Duration::from_millis(1500));
    {
        let mut n = net.lock().unwrap();
        let (norm, side, coin, op, sb, sq, nb, sup, index) = (n.m.norm.pool, n.m.side.pool, n.m.coin, n.m.op, n.m.sb, n.m.sq, n.m.nb, n.m.sup, n.m.index);
        n.slot -= 100_000;
        n.created(norm, gd::pool_authority(&coin), coin, wsol(), nb, 85 * SOL, 0, 4_000_000_000_000);
        n.slot += 100_000; n.idx = 0;
        n.norm(SOL);
        n.created(side, op, wsol(), coin, sb, sq, index, sup);
    }
    // the clock: 25 ms a slot until our deposit is in, real slots of 216 ms after that; strangers trade in both pools
    let fast = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let end = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let th = { let (net, fast, end) = (net.clone(), fast.clone(), end.clone()); std::thread::spawn(move || { let mut i = 0u64; while !end.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(if fast.load(std::sync::atomic::Ordering::Relaxed) { 25 } else { 216 }));
        let mut n = net.lock().unwrap();
        n.slot += 1; n.idx = 0; i += 1; let s = n.slot; n.m.sim.slot(s, 1_797_000_000 + (i / 5) as i64); let mut b = [7u8; 32]; b[..8].copy_from_slice(&i.to_le_bytes()); n.bh = b; n.bhs.insert(b, s);
        if n.left_at.is_none() && i % 12 == 0 { let b = n.high(); n.swap(12 * SOL, b); }
        if i % 3 == 0 { n.norm(SOL / 50); }
    } }) };
    if std::env::var("MISS").is_ok() { net.lock().unwrap().no_tx = true; wait("our deposit is in, unseen", 90, || lp(&net) > 0); } else { wait("our deposit is in", 90, || journal(&dir).iter().any(|v| v["ev"] == "ours landed" && v["phase"] == "open")); }
    fast.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(4));
    assert!(lp(&net) > 0);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| what(&dir, &net, a)));
    end.store(true, std::sync::atomic::Ordering::Relaxed); let _ = th.join();
    for (n, f) in ["stdout1.log", "stdout2.log", "stdout3.log"].iter().enumerate() { if let Ok(t) = std::fs::read_to_string(format!("{dir}/{f}")) { if !t.trim().is_empty() { println!("---- start {}\n{}", n + 1, t.lines().filter(|l| !l.starts_with("  ") || l.contains("DEPOSIT")).take(30).collect::<Vec<_>>().join("\n")); } } }
    if let Err(e) = r { std::panic::resume_unwind(e); }
}
