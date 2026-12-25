//! THE REVIEW'S FAULTS IN THE FINISHED PROGRAM: `lpbot` as its own process against a network on 127.0.0.1 (a stream, TWO nodes, a sender), all backed
//! by the real PumpSwap code in the simulator. The leaders of this network drop a transaction with a dead blockhash, as the real ones do. One life
//! per test: a deposit goes in, then something breaks. Built on the reviewer's own rehearsals (dress_review.rs of his worktree).
//!   LPBOT_BIN=.../release/lpbot LPBOT_DIR=/some/folder cargo test --test dress_faults -- --ignored --nocapture --test-threads 1
//! (one after the other: the program allows one process a wallet, and all of these use the same test wallet)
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

struct Net { /** 1: another copy lands than the one the stream shows, 2: and it lands unseen; 3 and 4: the steps after that */ alt: u8, alt_at: Option<Instant>, /** 1: the first node has no history, 2: the second */ weak: u8, /** the same: it never answers a question */ mute: u8, hold: bool, held: Vec<Vec<u8>>, no_status: bool, dead2: bool, seq: u8, seq_at: Option<Instant>, only2: bool, dead1: bool, no_tx: bool, no_sale: bool, miss_entry: bool, seen_in: bool, refuse: bool, gone_fee: u64, reads: u32, stuck_bh: Option<[u8; 32]>, m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool, stale2: bool, hide: bool, lose: bool, lost: u32, bht: std::collections::HashMap<[u8; 32], u64> }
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

/// u1: coins to sell, the FIRST node has no history (it answers with an empty list), the second one has it all. Then the other way round, then none
#[test] #[ignore] fn u1_sell_coins_and_a_node_that_has_forgotten() { life("u1", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); let cfg = format!("{dir}/lpbot.toml"); println!("U1 {c} coins in the wallet, the ledger is empty");
    for (w, what) in [(3u8, "neither node has a history"), (1, "the first node has no history, the second has"), (2, "the second node has no history, the first has")] {
        net.lock().unwrap().weak = w; println!("U1 {what}: check says\n   {}", chk(dir, "out"));
        for k in 0..3 { let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[("to sell them", "SELL"), ("assphrase", PASSW)], &format!("{w}{k}"), 90); println!("U1 {what}: sell-coins try {k} ({ok}), coins left {}:\n{t}", coins(net)); if coins(net) == 0 || ok { break; } }
    }
}); }
/// u2: `sell-coins` is killed while its sale is on the way; it is started again at once; both sales land one after the other, and a stranger's coins lie with ours
#[test] #[ignore] fn u2_sell_coins_killed_and_started_again() { life("u2", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); let cfg = format!("{dir}/lpbot.toml"); let gift = c + c / 2;
    { let mut n = net.lock().unwrap(); let (me, m) = (n.m.me, n.m.coin); n.m.sim.token(&ata(&me, &m, &TOKEN_2022), &m, &me, c + gift, None); n.hold = true; }
    let b0 = wallet(net); let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[("to sell them", "SELL"), ("assphrase", PASSW)], "1", 4); println!("U2 the first one ({ok}):\n{t}\nU2 copies on their way: {}", net.lock().unwrap().held.len());
    let first = net.lock().unwrap().held.first().cloned(); { let mut n = net.lock().unwrap(); n.hold = false; n.held.clear(); }
    let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[("to sell them", "SELL"), ("assphrase", PASSW)], "2", 90); println!("U2 the second one ({ok}), coins left {} of {gift} that are the stranger's, the wallet {:+.4}:\n{t}", coins(net), (wallet(net) - b0) as f64 / 1e9);
    if let Some(raw) = first { let r = net.lock().unwrap().run(&raw); println!("U2 now the first sale lands too: {:?}; coins left {}, the wallet {:+.4}", r.err, coins(net), (wallet(net) - b0) as f64 / 1e9); }
    let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[("to sell them", "SELL"), ("assphrase", PASSW)], "3", 90); println!("U2 once more ({ok}): {t}");
}); }
/// u3: the sale lands and no node says so
#[test] #[ignore] fn u3_sell_coins_and_nobody_says_it_landed() { life("u3", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); let cfg = format!("{dir}/lpbot.toml"); { let mut n = net.lock().unwrap(); let (me, m) = (n.m.me, n.m.coin); n.m.sim.token(&ata(&me, &m, &TOKEN_2022), &m, &me, 3 * c, None); n.no_status = true; }
    let b0 = wallet(net); let t0 = Instant::now(); let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[("to sell them", "SELL"), ("assphrase", PASSW)], "1", 330); println!("U3 ({ok}) after {:.0} s, coins left {} (a stranger's: {}), the wallet {:+.4}:\n{t}", t0.elapsed().as_secs_f64(), coins(net), 2 * c, (wallet(net) - b0) as f64 / 1e9);
    net.lock().unwrap().no_status = false; let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[("to sell them", "SELL"), ("assphrase", PASSW)], "2", 90); println!("U3 again ({ok}): {t}");
}); }
/// u4: the price moves between the question and the sale; no coins of ours at all, only a gift; Ctrl-D at the question
#[test] #[ignore] fn u4_sell_coins_and_the_price() { life("u4", false, |dir, net, mut a| {
    let c = only_coins(dir, net, &mut a); let cfg = format!("{dir}/lpbot.toml"); let nb = { let n = net.lock().unwrap(); n.m.sim.tokens(&n.m.norm.base_vault) };
    let dump = |net: &N, x: u64| { let mut n = net.lock().unwrap(); let (i, u, m) = (n.m.norm.clone(), pkof(&key(5)), n.m.coin); n.m.sim.token(&ata(&u, &m, &TOKEN_2022), &m, &u, x, None); n.by(5, vec![ix::sell_v2(&i, u, ix::buyback(0), x, 1)]); };
    // the first tries go into the void; while he types the passphrase somebody sells
    for (k, share, what) in [(1, 0.015, "3 % less"), (2, 0.05, "10 % less")] { if std::env::var("DROP").is_ok_and(|d| d != k.to_string()) { continue; }
        let log = format!("{dir}/tty{k}.log"); let _ = std::fs::remove_file(&log); let b0 = wallet(net);
        let mut p = std::process::Command::new("script").args(["-qefc", &format!("{} sell-coins --config {cfg} --out {dir}/out", bin()), &log]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap(); let mut i = p.stdin.take().unwrap(); let text = || std::fs::read_to_string(&log).unwrap_or_default();
        while !text().contains("to sell them") && p.try_wait().unwrap().is_none() { sleep(0.05); } let _ = i.write_all(b"SELL\n"); while !text().contains("assphrase") && p.try_wait().unwrap().is_none() { sleep(0.05); } if coins(net) > 0 { dump(net, (nb as f64 * share) as u64); } sleep(0.3); let _ = i.write_all(format!("{PASSW}\n").as_bytes()); let s = p.wait().unwrap();
        println!("U4 while he typed the price became {what} ({:?}): coins {} of {c}, the wallet {:+.4}\n{}", s.code(), coins(net), (wallet(net) - b0) as f64 / 1e9, text()); if coins(net) == 0 { let mut n = net.lock().unwrap(); let (me, m) = (n.m.me, n.m.coin); n.m.sim.token(&ata(&me, &m, &TOKEN_2022), &m, &me, c, None); println!("U4 (the same number of coins again, now a gift)"); }
    }
    println!("U4 check with a gift: {}", chk(dir, "out")); let (ok, t) = tty(dir, &format!("send-back --config {cfg} --to {} --out {dir}/out", b58(&pkof(&key(77)))), &[("Type the address again", "no")], "9", 60); println!("U4 send-back with a gift ({ok}): {t}");
}); }
/// u5: BOTH NODES HAVE NO HISTORY (weak at once) for the whole test: does it hold up an exit, the end, the next start, the entries?
#[test] #[ignore] fn u5_both_nodes_have_no_history() { life("u5", false, |dir, net, mut a| {
    net.lock().unwrap().weak = 3; let s = op_out(net); println!("U5 out {:?} slots after he left", out_after(net, s, 60)); wait("sold", 60, || clean(net)); sleep(150.0); println!("U5 2.5 minutes later: {}", status(dir)); show(dir, "out"); book(dir, "out", net); println!("U5 check: {}", chk(dir, "out"));
    let t = Instant::now(); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("U5 ended {:?} after {:.0} s", ended(&mut a, 200), t.elapsed().as_secs_f64()); std::fs::remove_file(format!("{dir}/STOP")).unwrap(); println!("U5 check: {}", chk(dir, "out"));
    let mut b = start(dir, 2, false); sleep(15.0); println!("U5 the next start: {:?} {}", b.0.try_wait().unwrap(), status(dir)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("U5 ended {:?}", ended(&mut b, 200)); book(dir, "out", net);
}); }
/// u6: SOL goes out of the wallet WHILE a deposit is open; then he leaves. When does the guard speak, is everything out, and does START.md's way back work?
#[test] #[ignore] fn u6_money_goes_while_a_deposit_is_open() { life("u6", false, |dir, net, mut a| {
    pay(net, -0.05); sleep(15.0); println!("U6 0.05 SOL are gone with the deposit open: {}", status(dir)); let s = op_out(net); println!("U6 out {:?} slots after he left", out_after(net, s, 60)); wait("it stops for good", 120, || !ledger_of(dir, "out")["stopped_for_good"].is_null()); println!("U6 {}: open {}, clean {}", ledger_of(dir, "out")["stopped_for_good"], ledger_of(dir, "out")["open"].as_array().map_or(9, |v| v.len()), clean(net));
    println!("U6 ended {:?}", ended(&mut a, 100)); book(dir, "out", net); println!("{}", std::fs::read_to_string(format!("{dir}/out/STOPPED_FOR_GOOD.txt")).unwrap()); println!("U6 check: {}", chk(dir, "out"));
    let mut b = start(dir, 2, false); println!("U6 a start with the file there: {:?}", ended(&mut b, 60)); std::fs::remove_file(format!("{dir}/out/STOPPED_FOR_GOOD.txt")).unwrap(); let mut b = start(dir, 3, false); sleep(40.0); println!("U6 the file is deleted: {:?} {}", b.0.try_wait().unwrap(), status(dir)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("U6 {:?}", ended(&mut b, 100)); book(dir, "out", net);
}); }
/// u7: kill -9 again and again, at any moment, from the operator's withdrawal to the guard's last word. The ledger is never touched by hand
#[test] #[ignore] fn u7_killed_at_any_moment() { life("u7", false, |dir, net, mut a| {
    let mut x = std::env::var("SEED").map_or(7u64, |s| s.parse().unwrap()); let mut rnd = |n: u64| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 33) % n };
    let hard = std::env::var("HARD").is_ok(); if hard { net.lock().unwrap().no_sale = true; } let s = op_out(net); let mut out = None; let mut sold = None;
    sleep(rnd(if hard { 25 } else { 700 }) as f64 / 1e3); a.0.kill().unwrap(); a.0.wait().unwrap();
    for k in 0..24 { if k == 7 { net.lock().unwrap().no_sale = false; } let ms = if k % 3 == 0 { 400 + rnd(1_500) } else { 1_500 + rnd(9_000) }; let mut b = begin(dir, 10 + k, "out", false, false); let t = Instant::now(); while t.elapsed() < Duration::from_millis(ms) { sleep(0.01); if lp(net) == 0 { out.get_or_insert(slot(net) - s); } if clean(net) { sold.get_or_insert(slot(net) - s); } } let done = b.0.try_wait().unwrap(); b.0.kill().unwrap(); b.0.wait().unwrap(); let l = ledger_of(dir, "out"); println!("U7 kill {k:2} after {ms:5} ms: ended {done:?}, in the pool {}, coins {}, the ledger: used {}, open {}, unsettled {}, realized {}, stopped {}", lp(net) > 0, coins(net), l["deposits"], l["open"].as_array().map_or(9, |v| v.len()), l["unsettled"].as_array().map_or(9, |v| v.len()), l["realized"], !l["stopped_for_good"].is_null()); }
    let mut b = start(dir, 2, false); println!("U7 the last start: {:?}", ended(&mut b, 60)); if b.0.try_wait().unwrap().is_none() { std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("U7 stopped: {:?}", ended(&mut b, 100)); }
    println!("U7 out {out:?}, sold {sold:?} slots after he left; clean {}", clean(net)); book(dir, "out", net); println!("{}", ledger_of(dir, "out")["stopped_for_good"]);
}); }
/// u8: withdrawals are switched off, he leaves nothing (he cannot either); a stop file asks us out; after WAIT seconds they are on again and he is out in the same slot,
/// his sale follows 63 slots later. Nobody else withdraws
#[test] #[ignore] fn u8_off_and_on_again() { life("u8", false, |dir, net, mut a| {
    turn(net, 4, true); std::fs::write(format!("{dir}/STOP"), "").unwrap(); let w0 = wallet(net); let wait_s: f64 = std::env::var("WAIT").map_or(400.0, |s| s.parse().unwrap()); sleep(wait_s); let copies = net.lock().unwrap().got.len(); println!("U8 {wait_s} s off: {:.4} SOL in fees, {copies} copies, {}", (w0 - wallet(net)) as f64 / 1e9, status(dir));
    turn(net, 4, false); let s = op_out(net); let o = out_after(net, s, 120); println!("U8 on again and he is out at once: we are out {o:?} slots later"); wait("sold", 60, || clean(net)); println!("U8 {:?} clean {}", ended(&mut a, 120), clean(net)); book(dir, "out", net); println!("{:?}", journal(dir).iter().filter(|v| v["ev"].as_str().is_some_and(|e| e.contains("something has changed"))).map(|v| v["why"].to_string()).collect::<Vec<_>>());
}); }
/// u9: both nodes accept the question and never answer (they still pass transactions on), from his withdrawal on, for SECS seconds
#[test] #[ignore] fn u9_both_nodes_are_mute() { life("u9", false, |dir, net, mut a| {
    net.lock().unwrap().mute = 3; let w0 = wallet(net); let s = op_out(net); println!("U9 out {:?} slots after he left, both nodes mute", out_after(net, s, 60)); let t: f64 = std::env::var("SECS").map_or(240.0, |s| s.parse().unwrap()); sleep(t); let copies = net.lock().unwrap().got.len(); println!("U9 {t} s later: clean {}, {copies} copies went out, the wallet {:+.4} since he left; {}", clean(net), (wallet(net) - w0) as f64 / 1e9, status(dir));
    std::fs::write(format!("{dir}/STOP"), "").unwrap(); sleep(20.0); println!("U9 the stop file, 20 s, the nodes still mute: ended {:?}", a.0.try_wait().unwrap()); net.lock().unwrap().mute = 0; println!("U9 the nodes are back: ended {:?}", ended(&mut a, 120)); show(dir, "out"); book(dir, "out", net);
}); }
/// u10: `sell-coins` while a deposit is open and the ledger is broken; while the program runs; with both nodes dead; `send-back` after a guard stop
#[test] #[ignore] fn u10_sell_coins_at_the_wrong_moment() { life("u10", false, |dir, net, mut a| {
    let cfg = format!("{dir}/lpbot.toml"); let go = |n: &str| { let (ok, t) = tty(dir, &format!("sell-coins --config {cfg} --out {dir}/out"), &[], n, 60); println!("U10 {n} ({ok}): {t}"); };
    go("running"); a.0.kill().unwrap(); a.0.wait().unwrap(); go("killed, the deposit open"); std::fs::write(format!("{dir}/out/ledger.json"), "").unwrap(); go("and the ledger broken");
    { let mut n = net.lock().unwrap(); n.dead1 = true; n.dead2 = true; } go("and both nodes dead"); { let mut n = net.lock().unwrap(); n.dead1 = false; let (s, _) = (n.slot - 900, 0); n.stale = Some((s, [3; 32])); n.hide = true; } go("the first hangs far behind and shows nothing, the second is dead");
    println!("U10 in the pool: {}", lp(net) > 0);
}); }
/// u11: the stream shows our joint exit (withdrawal and sale in one) in a block that the chain drops; on the chain the bare withdrawal lands instead and the
/// first sales come too early and are lost. Then the program sells the small rest, which is proven. With QUIET=1 the stream never shows the copy that landed
#[test] #[ignore] fn u11_another_copy_landed() { life("u11", false, |dir, net, mut a| {
    let quiet = std::env::var("QUIET").is_ok(); { net.lock().unwrap().alt = if quiet { 2 } else { 1 }; } let c0 = coins(net); let w0 = wallet(net); op_out(net); wait("the withdrawal", 40, || lp(net) == 0); let t = Instant::now(); let mut sold = None; while t.elapsed().as_secs() < 60 { sleep(0.02); if sold.is_none() && clean(net) { sold = Some(t.elapsed().as_secs_f64()); } }
    println!("U11 quiet {quiet}: 60 s after the withdrawal: coins in the wallet {} (while the deposit was open {c0}), sold after {sold:?} s, the wallet {:+.4} SOL since he left; {}", coins(net), (wallet(net) - w0) as f64 / 1e9, status(dir)); show(dir, "out"); book(dir, "out", net);
    if a.0.try_wait().unwrap().is_none() { std::fs::write(format!("{dir}/STOP"), "").unwrap(); } println!("U11 ended {:?}", ended(&mut a, 200)); let _ = std::fs::remove_file(format!("{dir}/STOP")); println!("U11 coins {}", coins(net)); if let Ok(t) = std::fs::read_to_string(format!("{dir}/out/STOPPED_FOR_GOOD.txt")) { println!("{t}"); } println!("U11 check: {}", chk(dir, "out"));
}); }
/// THE STAGE FOR START.MD: the network alone, moved by words in the file `cmd`; the owner types everything himself (onpty.py). Ends at the word `quit`
#[test] #[ignore] fn stage() {
    let dir = std::env::var("STAGE").expect("STAGE"); let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap(); let (tx, _keep) = tokio::sync::broadcast::channel(100_000);
    let mut m = Market::new(1_031, 8_421, 2_150_000_000); let (coin, bagk) = (m.coin, pkof(&key(5))); m.sim.fund(&bagk, SOL); m.sim.token(&ata(&bagk, &coin, &TOKEN_2022), &coin, &bagk, BAGC, None); m.sim.token(&ata(&bagk, &wsol(), &arbx::pda::TOKEN_PROGRAM), &wsol(), &bagk, SOL, None); let slot0 = m.slot;
    let net: N = Arc::new(Mutex::new(Net { alt: 0, alt_at: None, weak: 0, mute: 0, hold: false, held: vec![], no_status: false, dead2: false, seq: 0, seq_at: None, only2: false, dead1: false, no_tx: false, no_sale: false, miss_entry: std::env::var("MISS").is_ok(), seen_in: false, refuse: false, gone_fee: 0, reads: 0, stuck_bh: None, m, slot: slot0, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, bht: Default::default() }));
    let (lf, lr, lr2) = rt.block_on(async { (tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap()) }); let (pf, pr, pr2) = (lf.local_addr().unwrap().port(), lr.local_addr().unwrap().port(), lr2.local_addr().unwrap().port());
    rt.spawn(feed_server(lf, tx)); rt.spawn(rpc_server(lr, net.clone(), true)); rt.spawn(rpc_server(lr2, net.clone(), false)); std::fs::write(format!("{dir}/ports"), format!("{pf} {pr} {pr2}\n")).unwrap();
    let (mut i, mut fast, mut seen) = (0u64, false, 0usize); let t = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(if fast { 25 } else { 216 })); if t.elapsed().as_secs() > 3_000 { break; }
        { let mut n = net.lock().unwrap(); n.slot += 1; n.idx = 0; i += 1; let s = n.slot; n.m.sim.slot(s, 1_797_000_000 + (i / 5) as i64); let mut b = [7u8; 32]; b[..8].copy_from_slice(&i.to_le_bytes()); n.bh = b; n.bhs.insert(b, s); if fast && n.left_at.is_none() && i % 12 == 0 { let b = n.high(); n.swap(12 * SOL, b); } if i % 3 == 0 { n.norm(SOL / 50); } }
        if fast && lp(&net) > 0 { fast = false; }
        let c = std::fs::read_to_string(format!("{dir}/cmd")).unwrap_or_default(); let l: Vec<&str> = c.lines().collect();
        while seen < l.len() { let w: Vec<&str> = l[seen].split_whitespace().collect(); seen += 1; println!("stage: {w:?}"); match w[0] {
            "wallet" => { let me = arbx::tx::pk(w[1]); let mut n = net.lock().unwrap(); n.m.me = me; n.m.sim.fund(&me, (w[2].parse::<f64>().unwrap() * 1e9) as u64); }
            "open" => { let mut n = net.lock().unwrap(); let (norm, side, coin, op, sb, sq, nb, sup, index) = (n.m.norm.pool, n.m.side.pool, n.m.coin, n.m.op, n.m.sb, n.m.sq, n.m.nb, n.m.sup, n.m.index); n.slot -= 100_000; n.created(norm, gd::pool_authority(&coin), coin, wsol(), nb, 85 * SOL, 0, 4_000_000_000_000); n.slot += 100_000; n.idx = 0; n.norm(SOL); n.created(side, op, wsol(), coin, sb, sq, index, sup); fast = true; }
            "leave" => { op_out(&net); } "nosale" => net.lock().unwrap().no_sale = w[1] == "1", "dead" => { let mut n = net.lock().unwrap(); n.dead1 = w[1] == "1"; n.dead2 = w[1] == "1"; } "pay" => pay(&net, w[1].parse().unwrap()), "quit" => return, x => println!("stage: what is {x}?") } }
        if i % 4 == 0 { let _ = std::fs::write(format!("{dir}/state"), format!("slot {} | provider tokens {} | coins {} | the wallet {:.6} SOL | {} transactions of ours\n", slot(&net), lp(&net), coins(&net), wallet(&net) as f64 / 1e9, net.lock().unwrap().got.len())); }
    }
}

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
    let net: N = Arc::new(Mutex::new(Net { alt: 0, alt_at: None, weak: 0, mute: 0, hold: false, held: vec![], no_status: false, dead2: false, seq: 0, seq_at: None, only2: false, dead1: false, no_tx: false, no_sale: false, miss_entry: std::env::var("MISS").is_ok(), seen_in: false, refuse: false, gone_fee: 0, reads: 0, stuck_bh: None, m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, bht: Default::default() }));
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
