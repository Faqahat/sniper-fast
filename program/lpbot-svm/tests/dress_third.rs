//! THE THIRD REVIEW'S FIVE POINTS IN THE FINISHED PROGRAM, and the alarm beside it. The network and the life are the reviewer's (dress_review3.rs of his
//! branch, with his own tests left out). Every address in here is 127.0.0.1.
//!   LPBOT_BIN=.../release/lpbot LPBOT_DIR=/some/folder cargo test --test dress_third -- --ignored --nocapture --test-threads 1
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

struct Net { /** 1: another copy lands than the one the stream shows, 2: and it lands unseen; 3 and 4: the steps after that */ alt: u8, alt_at: Option<Instant>, /** 1: the first node has no history, 2: the second */ weak: u8, /** the same: it never answers a question */ mute: u8, hold: bool, held: Vec<Vec<u8>>, no_status: bool, dead2: bool, seq: u8, seq_at: Option<Instant>, only2: bool, dead1: bool, no_tx: bool, no_sale: bool, miss_entry: bool, seen_in: bool, refuse: bool, gone_fee: u64, reads: u32, stuck_bh: Option<[u8; 32]>, m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool, stale2: bool, hide: bool, lose: bool, lost: u32, /** copies of what is in the chain already */ again: u32, bht: std::collections::HashMap<[u8; 32], u64> }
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


// ------------------------------------------------------------------------------------------------ the five points of build 4
/// what the third review's own rehearsal u11 found, with a verdict: the stream shows our joint exit in a block that is dropped; the bare withdrawal lands
/// instead (`unseen`: the stream never shows it); the first sales are lost. The coins must be sold all the same, and the book must be the wallet's
fn another_copy(name: &str, unseen: bool) { life(name, false, |dir, net, mut a| {
    net.lock().unwrap().alt = if unseen { 2 } else { 1 }; let w0 = wallet(net); let s = op_out(net); wait("the withdrawal", 40, || lp(net) == 0); wait("the coins are sold", 60, || clean(net)); println!("{name}: everything sold {} slots after he left, the wallet {:+.4} SOL since then", slot(net) - s, (wallet(net) - w0) as f64 / 1e9);
    wait("the book is closed", 60, || { let l = ledger_of(dir, "out"); l["open"] == json!([]) && l["unsettled"].as_array().is_none_or(|v| v.is_empty()) }); show(dir, "out"); book(dir, "out", net); println!("{}", status(dir));
    let (l, real) = (ledger_of(dir, "out"), wallet(net) - 2_150_000_000); assert!(slot(net) - s <= 40 + 230); assert!((l["realized"].as_i64().unwrap() - real).abs() <= 10_000, "the book {} and the wallet {real}", l["realized"]); assert!(l["stopped_for_good"].is_null() && a.0.try_wait().unwrap().is_none());
    std::fs::write(format!("{dir}/STOP"), "").unwrap(); assert!(ended(&mut a, 100).expect("it ends").success()); assert!(clean(net));
}); }
/// 1. as the reviewer found it (QUIET=1)
#[test] #[ignore] fn a_another_copy_landed_unseen() { another_copy("a1", true) }
/// 1. and when the stream shows the copy that landed
#[test] #[ignore] fn a_another_copy_landed_and_is_shown() { another_copy("a2", false) }

/// 2. THE FIRST NODE HAS NO HISTORY of our account of the coin, the second one has it: `check` and `sell-coins` ask both
#[test] #[ignore] fn b_sell_coins_when_the_first_node_has_forgotten() { life("b", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); let cfg = format!("{dir}/lpbot.toml"); let sell = format!("sell-coins --config {cfg} --out {dir}/out"); println!("{c} coins in the wallet, the ledger is empty");
    // neither has it: whose they are is not known, and nothing is sold on a guess
    net.lock().unwrap().weak = 3; let t = chk(dir, "out"); println!("neither has a history: {t}"); let (ok, t2) = tty(dir, &sell, &[], "0", 60); println!("({ok}) {t2}"); assert!(coins(net) == c && !t.contains("EVERYTHING IS READY"));
    net.lock().unwrap().weak = 1; let t = chk(dir, "out"); println!("the first has none: {t}"); assert!(t.contains("coins of ours") && t.contains("ARE NOT SOLD"));
    let (ok, t) = tty(dir, &sell, &[("to sell them", "SELL"), ("assphrase", PASSW)], "1", 90); println!("({ok}) {t}"); assert!(ok && coins(net) == 0 && t.contains("SOLD"));
}); }

/// 4. WHAT `sell-coins` MAY SAY. The sale lands and no node gives its state, a stranger's coins lie with ours: one sale, never the stranger's, and no "still
/// there". The sale is lost and a node shows the coins: "still there". The sale is lost and no node shows anything any more: "not known yet"
#[test] #[ignore] fn d_sell_coins_says_only_what_a_node_has_shown() { life("d", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); let cfg = format!("{dir}/lpbot.toml"); let sell = format!("sell-coins --config {cfg} --out {dir}/out"); let say: &[(&str, &str)] = &[("to sell them", "SELL"), ("assphrase", PASSW)];
    // lost on its way, then no node answers any more
    net.lock().unwrap().no_sale = true; let l0 = net.lock().unwrap().lost; let th = { let net = net.clone(); std::thread::spawn(move || { let t = Instant::now(); while net.lock().unwrap().lost == l0 && t.elapsed().as_secs() < 90 { sleep(0.02); } let mut n = net.lock().unwrap(); n.dead1 = true; n.dead2 = true; }) };
    let (ok, t) = tty(dir, &sell, say, "1", 420); th.join().unwrap(); println!("lost, and the nodes die ({ok}): {t}\n"); assert!(!ok && t.contains("NOT KNOWN YET") && t.contains("lpbot check") && !t.contains("still there") && coins(net) == c);
    // lost on its way, the nodes are well
    { let mut n = net.lock().unwrap(); n.dead1 = false; n.dead2 = false; } let (ok, t) = tty(dir, &sell, say, "2", 420); println!("lost, the nodes are well ({ok}): {t}\n"); assert!(t.contains("NOT SOLD") && t.contains("still there") && t.contains("has just shown them") && coins(net) == c);
    // it lands, and no node says so
    { let mut n = net.lock().unwrap(); n.no_sale = false; n.no_status = true; let (me, m) = (n.m.me, n.m.coin); n.m.sim.token(&ata(&me, &m, &TOKEN_2022), &m, &me, 3 * c, None); } let (g0, a0) = { let n = net.lock().unwrap(); (n.got.len(), n.again) }; let b0 = wallet(net);
    let (ok, t) = tty(dir, &sell, say, "3", 420); let (g1, a1) = { let n = net.lock().unwrap(); (n.got.len(), n.again) }; println!("landed, and nobody says so ({ok}), {} sale(s), {} copies sent, coins {} (a stranger's {}), the wallet {:+.4}: {t}\n", g1 - g0, g1 - g0 + (a1 - a0) as usize, coins(net), 2 * c, (wallet(net) - b0) as f64 / 1e9);
    assert_eq!(coins(net), 2 * c, "ours sold once, the stranger's never"); assert_eq!(g1 - g0, 1, "one sale was signed, and no second one"); assert!(!t.contains("still there") && t.contains("SOLD: no node says"));
}); }

/// 3. STOPPED FOR GOOD, and coins of ours are still unsold (the chain forgets a sale long after the deposit was closed): the last words, the file and
/// `check` name them and the command; after the sale `check` says STOPPED FOR GOOD and never EVERYTHING IS READY
#[test] #[ignore] fn c_stopped_for_good_with_coins_left() { life("c", false, |dir, net, mut a| {
    let c = coins_after_entry(net); op_out(net); wait("out and sold", 60, || clean(net)); wait("the book is closed", 60, || { let l = ledger_of(dir, "out"); l["open"] == json!([]) && l["unsettled"].as_array().is_none_or(|v| v.is_empty()) }); println!("{c} coins came out of the pool");
    // SOL goes out of the wallet: the guard stops the test for good; and the chain has forgotten the sales
    { let mut n = net.lock().unwrap(); let (me, m, norm) = (n.m.me, n.m.coin, b58(&n.m.norm.pool)); n.hist.retain(|t| !t["transaction"]["message"]["accountKeys"].as_array().unwrap().iter().any(|k| *k == norm.as_str())); let have = c.max(20_000_000_000); n.m.sim.token(&ata(&me, &m, &TOKEN_2022), &m, &me, have, None); } pay(net, -0.05);
    assert!(ended(&mut a, 150).is_some()); let t = std::fs::read_to_string(format!("{dir}/stdout1.log")).unwrap(); let end: Vec<&str> = t.lines().rev().take(4).collect(); println!("the last lines:\n{}\n", end.iter().rev().cloned().collect::<Vec<_>>().join("\n"));
    let f = std::fs::read_to_string(format!("{dir}/out/STOPPED_FOR_GOOD.txt")).unwrap(); println!("the file:\n{f}\n"); println!("status.txt:\n{}\n", std::fs::read_to_string(format!("{dir}/out/status.txt")).unwrap()); let ck = chk(dir, "out"); println!("check: {ck}\n"); let coin = b58(&net.lock().unwrap().m.coin); let cmd = format!("lpbot sell-coins --config {dir}/lpbot.toml --out {dir}/out");
    for (w, x) in [("the last words", &t), ("the file", &f)] { assert!(x.contains(&coin) && x.contains(&cmd), "{w} name the coin and the command"); } assert!(ck.contains("NOT READY: coins of ours") && !ck.contains("EVERYTHING IS READY"));
    // a start that does nothing says it too, and does not write it into the file a second time
    let mut b = start(dir, 2, false); assert!(ended(&mut b, 100).is_some()); let t = std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap(); println!("the next start:\n{t}\n"); assert!(t.contains(&coin) && t.contains(&cmd)); let f2 = std::fs::read_to_string(format!("{dir}/out/STOPPED_FOR_GOOD.txt")).unwrap(); assert_eq!(f2.matches("The command: ").count(), 1, "{f2}");
    let (ok, t) = tty(dir, &format!("sell-coins --config {dir}/lpbot.toml --out {dir}/out"), &[("to sell them", "SELL"), ("assphrase", PASSW)], "1", 90); println!("({ok}) {t}\n"); assert!(ok);
    pay(net, 0.05); let ck = chk(dir, "out"); println!("check after the sale: {ck}\n"); let (ok, all) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2", "--out", &format!("{dir}/out")]); println!("{}", all.lines().rev().take(4).collect::<Vec<_>>().join("\n")); assert!(!ok && all.contains("THIS TEST WAS STOPPED FOR GOOD") && !all.contains("EVERYTHING IS READY"));
    std::fs::remove_file(format!("{dir}/out/STOPPED_FOR_GOOD.txt")).unwrap(); let ck = chk(dir, "out"); println!("the owner has deleted the file: {ck}"); assert!(ck.contains("EVERYTHING IS READY"));
}); }
/// how many coins the exit will bring
fn coins_after_entry(net: &N) -> u64 { let n = net.lock().unwrap(); let (s, l) = (&n.m.side, n.m.sim.tokens(&ata(&n.m.me, &n.m.side.lp_mint, &TOKEN_2022))); (n.m.sim.tokens(&s.quote_vault) as u128 * l as u128 / n.m.sup.max(1) as u128) as u64 }

/// 5. THE ALARM beside the finished program: quiet while all is well; it rings again and again when the program is gone or hangs with a deposit open, says when
/// it is well again, rings for STOPPED_FOR_GOOD.txt; and the same script over a "read-only command", also when that command gets no answer
#[test] #[ignore] fn e_the_alarm() { life("e", false, |dir, net, mut a| {
    let sh = std::env::var("ALARM").unwrap_or(format!("{}/../../tools/lpbot-alarm.sh", env!("CARGO_MANIFEST_DIR")));
    let conf = |n: &str, more: &str| { std::fs::write(format!("{dir}/{n}.conf"), format!("folder = {dir}/out\ncommand = printf '%s\\n' \"$1\" >> {dir}/{n}.rang\nevery = 15\n{more}\n")).unwrap(); };
    conf("here", "look ="); conf("far", &format!("look = [ ! -e {dir}/cut ] && {sh} look {dir}/out"));
    let rang = |n: &str| std::fs::read_to_string(format!("{dir}/{n}.rang")).unwrap_or_default(); let go = |n: &str| Child(std::process::Command::new(&sh).arg(format!("{dir}/{n}.conf")).stdout(std::fs::File::create(format!("{dir}/{n}.log")).unwrap()).spawn().unwrap());
    let o = std::process::Command::new(&sh).args(["test", &format!("{dir}/here.conf")]).output().unwrap(); println!("the test: {}{}", String::from_utf8_lossy(&o.stdout), rang("here")); assert!(o.status.success() && rang("here").lines().count() == 1); std::fs::remove_file(format!("{dir}/here.rang")).unwrap();
    let mut both = [go("here"), go("far")]; sleep(40.0); assert_eq!((rang("here"), rang("far")), (String::new(), String::new()), "all is well: it is quiet"); let n0 = |n: &str, w: &str| rang(n).matches(w).count();
    // killed with the deposit open
    a.0.kill().unwrap(); a.0.wait().unwrap(); let t = Instant::now(); for n in ["here", "far"] { wait("it rings", 30, || n0(n, "THE PROGRAM IS GONE AND 1 DEPOSIT(S) WERE OPEN") > 0); } println!("killed: it rang after {:.0} s", t.elapsed().as_secs_f64()); wait("and again", 40, || n0("here", "THE PROGRAM IS GONE AND 1") > 1 && n0("far", "THE PROGRAM IS GONE AND 1") > 1);
    let mut b = start(dir, 2, false); for n in ["here", "far"] { wait("it is well again", 60, || n0(n, "LPBOT is well again") == 1); }
    // it hangs
    signal(&b, "-STOP"); let t = Instant::now(); wait("it rings", 60, || n0("here", "THE PROGRAM HANGS") > 0); println!("halted: it rang after {:.0} s", t.elapsed().as_secs_f64()); assert!(t.elapsed().as_secs() >= 25); signal(&b, "-CONT"); wait("well again", 60, || n0("here", "well again") == 2);
    // the way to the server is cut: only the far copy can know
    let k = n0("here", "LPBOT"); std::fs::write(format!("{dir}/cut"), "").unwrap(); let t = Instant::now(); wait("the far one rings", 60, || n0("far", "NO ANSWER") > 0); println!("cut off: the far one rang after {:.0} s", t.elapsed().as_secs_f64()); assert_eq!(n0("here", "LPBOT"), k); std::fs::remove_file(format!("{dir}/cut")).unwrap(); wait("well again", 60, || n0("far", "well again") >= 2);
    // stopped for good
    pay(net, -0.05); op_out(net); assert!(ended(&mut b, 200).is_some()); for n in ["here", "far"] { wait("it rings", 60, || n0(n, "STOPPED FOR GOOD: ") > 1); } std::fs::remove_file(format!("{dir}/out/STOPPED_FOR_GOOD.txt")).unwrap(); sleep(15.0); let k = n0("here", ""); sleep(45.0); assert_eq!(n0("here", ""), k, "nothing is open and the program has said so: quiet");
    for c in &mut both { assert!(c.0.try_wait().unwrap().is_none(), "it goes on until somebody ends it"); } for n in ["here", "far"] { println!("---- {n}\n{}", std::fs::read_to_string(format!("{dir}/{n}.log")).unwrap()); }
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
    let net: N = Arc::new(Mutex::new(Net { alt: 0, alt_at: None, weak: 0, mute: 0, hold: false, held: vec![], no_status: false, dead2: false, seq: 0, seq_at: None, only2: false, dead1: false, no_tx: false, no_sale: false, miss_entry: std::env::var("MISS").is_ok(), seen_in: false, refuse: false, gone_fee: 0, reads: 0, stuck_bh: None, m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, again: 0, bht: Default::default() }));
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
