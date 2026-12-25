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

struct Net { dead2: bool, seq: u8, seq_at: Option<Instant>, only2: bool, dead1: bool, no_tx: bool, no_sale: bool, miss_entry: bool, seen_in: bool, refuse: bool, gone_fee: u64, reads: u32, stuck_bh: Option<[u8; 32]>, m: Market, slot: u64, idx: u64, n: u32, feed: tokio::sync::broadcast::Sender<Vec<u8>>, left_at: Option<Instant>, exit_us: Vec<f64>, got: Vec<(String, bool)>, bh: [u8; 32], silent: bool, hist: Vec<Value>, asked: std::collections::BTreeMap<String, u32>, bhs: std::collections::HashMap<[u8; 32], u64>, stale: Option<(u64, [u8; 32])>, dead: u32, fork: Option<Instant>, forked: u32, want_fork: bool, stale2: bool, hide: bool, lose: bool, lost: u32, bht: std::collections::HashMap<[u8; 32], u64> }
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
                let r = match serde_json::from_slice::<Value>(&body) { Ok(q) => { let v = net.lock().unwrap().answer(&q, first); if v["__error"].is_string() { json!({"jsonrpc": "2.0", "id": q["id"], "error": {"code": -32600, "message": v["__error"]}}).to_string() } else { json!({"jsonrpc": "2.0", "id": q["id"], "result": v}).to_string() } } Err(_) => "{}".into() };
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

/// 1: the first node begins to hang in the middle of an exit whose first wave was lost
#[test] #[ignore] fn t1_hangs_in_the_middle_of_an_exit() { life("t1", false, |dir, net, mut a| {
    net.lock().unwrap().lose = true; let s = op_out(net); std::thread::sleep(Duration::from_millis(60));
    { let mut n = net.lock().unwrap(); let (s, b) = (n.slot, n.bh); n.stale = Some((s, b)); }
    std::thread::sleep(Duration::from_secs(45)); { let mut n = net.lock().unwrap(); n.lose = false; n.dead = 0; } // 45 s: every old blockhash is dead by now
    let s1 = slot(net); let o = out_after(net, s1, 60); println!("T1 out {o:?} slots after the senders work again ({} after he left); dead copies {}", slot(net) - s, net.lock().unwrap().dead);
    std::thread::sleep(Duration::from_secs(8)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("T1 ended {:?} clean {}", ended(&mut a, 100), clean(net)); book(dir, "out", net);
}); }
/// 1: only the BACKUP hangs, for 45 s, then he leaves and the first wave is lost
#[test] #[ignore] fn t2_the_backup_hangs() { life("t2", false, |dir, net, mut a| {
    { let mut n = net.lock().unwrap(); let (s, b) = (n.slot, n.bh); n.stale = Some((s, b)); n.only2 = true; }
    std::thread::sleep(Duration::from_secs(45)); println!("T2 {}", status(dir)); assert!(lp(net) > 0);
    net.lock().unwrap().lose = true; let s = op_out(net); std::thread::sleep(Duration::from_millis(250)); net.lock().unwrap().lose = false;
    let o = out_after(net, s, 60); println!("T2 first wave lost: out {o:?} slots after he left; dead copies {}", net.lock().unwrap().dead);
    std::thread::sleep(Duration::from_secs(8)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("T2 ended {:?} clean {}", ended(&mut a, 100), clean(net)); book(dir, "out", net);
}); }
/// 1: the first node is gone (answers only errors) and the backup hangs
#[test] #[ignore] fn t3_one_dead_one_hangs() { life("t3", false, |dir, net, _a| {
    let s = { let mut n = net.lock().unwrap(); let (s, b) = (n.slot, n.bh); n.stale = Some((s, b)); n.only2 = true; n.dead1 = true; s };
    let o = out_after(net, s, 60); println!("T3 out {o:?} slots later; dead copies {}; {:?}", net.lock().unwrap().dead, journal(dir).iter().filter(|v| v["ev"] == "leaving").map(|v| v["why"].to_string()).collect::<Vec<_>>());
    net.lock().unwrap().dead1 = false; net.lock().unwrap().stale = None; std::thread::sleep(Duration::from_secs(10)); println!("T3 clean {}", clean(net)); book(dir, "out", net);
}); }
/// 2: the disk becomes full between two rounds of an exit
#[test] #[ignore] fn t4_full_between_two_rounds() { life("t4", false, |dir, net, mut a| {
    net.lock().unwrap().lose = true; let s = op_out(net); std::thread::sleep(Duration::from_millis(400));
    assert!(std::process::Command::new("prlimit").args(["--pid", &a.0.id().to_string(), "--fsize=0:0"]).status().unwrap().success());
    std::thread::sleep(Duration::from_millis(1200)); net.lock().unwrap().lose = false;
    let o = out_after(net, s, 60); let c = ended(&mut a, 120); println!("T4 out {o:?} slots after he left (the senders were blind for 1.6 s); ended {c:?}; clean {}", clean(net)); book(dir, "out", net);
    // the disk is well again: what does the next start make of the old ledger?
    let mut b = start(dir, 2, false); std::thread::sleep(Duration::from_secs(12)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("T4 the next start ended {:?}", ended(&mut b, 100)); book(dir, "out", net);
}); }
/// 3: killed again and again in the middle of the recovery
#[test] #[ignore] fn t5_killed_in_the_recovery() { life("t5", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap();
    for (i, ms) in [120u64, 300, 500, 700, 900, 1_200, 1_600, 2_200, 3_000].into_iter().enumerate() {
        let r0 = net.lock().unwrap().reads; let mut b = begin(dir, 10 + i as u32, "out", false, false); std::thread::sleep(Duration::from_millis(ms)); b.0.kill().unwrap(); b.0.wait().unwrap();
        let l = ledger_of(dir, "out"); println!("T5 killed after {ms} ms, {} looks at the wallet: ledger {} open {}, deposits {}", net.lock().unwrap().reads - r0, if l.is_null() { "BROKEN" } else { "fine" }, l["open"].as_array().map_or(9, |v| v.len()), l["deposits"]);
    }
    // while it is down he leaves; the next start is killed in the middle of its exit
    op_out(net); net.lock().unwrap().no_sale = true; let mut b = start(dir, 2, false); wait("the withdrawal", 40, || lp(net) == 0); std::thread::sleep(Duration::from_millis(100)); b.0.kill().unwrap(); b.0.wait().unwrap(); println!("T5 withdrawn, not sold, killed: coins {}", coins(net));
    net.lock().unwrap().no_sale = false;
    let (_, t) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2", "--out", &format!("{dir}/out")]); println!("{}", t.lines().filter(|l| l.contains("deposit") || l.contains("START") || l.contains("DEPOSIT")).collect::<Vec<_>>().join("\n"));
    let (_, t) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "2"]); println!("T5 check WITHOUT --out:\n{}", t.lines().filter(|l| l.contains("deposit") || l.contains("START") || l.contains("DEPOSIT") || l.contains("READY") || l.contains("coins")).collect::<Vec<_>>().join("\n"));
    let mut c = start(dir, 3, false); std::thread::sleep(Duration::from_secs(9)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("T5 the last start ended {:?} clean {}", ended(&mut c, 100), clean(net)); book(dir, "out", net);
}); }
/// 3 + 5: only the coins are left and the ledger is broken: does START.md's way sell them? what do check and send-back say?
#[test] #[ignore] fn t6_only_coins_and_a_broken_ledger() { life("t6", false, |dir, net, mut a| {
    net.lock().unwrap().no_sale = true; op_out(net); wait("the withdrawal", 40, || lp(net) == 0); std::thread::sleep(Duration::from_millis(100)); a.0.kill().unwrap(); a.0.wait().unwrap(); net.lock().unwrap().no_sale = false;
    std::fs::write(format!("{dir}/out/ledger.json"), "").unwrap(); println!("T6 coins in the wallet: {}", coins(net));
    let mut b = start(dir, 2, false); println!("T6 the old folder: {:?}", ended(&mut b, 20)); println!("{}", std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap());
    let (cfg, out) = (format!("{dir}/lpbot.toml"), format!("{dir}/out"));
    let (ok, t) = tell(dir, &["check", "--config", &cfg, "--secs", "2", "--out", &out]); println!("T6 check ({ok}):\n{}", t.lines().filter(|l| !l.starts_with("  ok") && !l.trim().is_empty()).collect::<Vec<_>>().join("\n"));
    std::fs::write(format!("{dir}/STOP"), "").unwrap();
    let mut c = begin(dir, 3, "test2", true, false); println!("T6 the new folder with the stop file ended {:?}; coins still there {}", ended(&mut c, 90), coins(net)); println!("{}", std::fs::read_to_string(format!("{dir}/stdout3.log")).unwrap().lines().take(12).collect::<Vec<_>>().join("\n"));
    std::fs::remove_file(format!("{dir}/STOP")).unwrap();
    let mut d = begin(dir, 4, "test3", true, false); std::thread::sleep(Duration::from_secs(50)); println!("T6 a new folder without the stop file, 50 s: coins still there {}", coins(net)); signal(&d, "-INT"); println!("T6 {:?}", ended(&mut d, 100));
    let (_, t) = tty(dir, &format!("send-back --config {cfg} --to {} --out {dir}/test2", b58(&pkof(&key(77)))), &[], "6"); println!("T6 send-back:\n{t}");
}); }
/// a command on a terminal of its own; `lines`: (what must stand there first, what the owner types)
fn tty(dir: &str, cmd: &str, lines: &[(&str, &str)], n: &str) -> (bool, String) {
    let log = format!("{dir}/tty{n}.log"); let _ = std::fs::remove_file(&log);
    let mut c = std::process::Command::new("script").args(["-qefc", &format!("{} {cmd}", bin()), &log]).current_dir(dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
    let mut i = c.stdin.take().unwrap(); let t = Instant::now(); let text = || std::fs::read_to_string(&log).unwrap_or_default();
    for (w, l) in lines { while !text().contains(w) && t.elapsed().as_secs() < 60 && c.try_wait().unwrap().is_none() { std::thread::sleep(Duration::from_millis(50)); } std::thread::sleep(Duration::from_millis(300)); let _ = i.write_all(format!("{l}\n").as_bytes()); }
    let t = Instant::now(); let ok = loop { if let Some(s) = c.try_wait().unwrap() { break s.success(); } if t.elapsed().as_secs() > 340 { let _ = c.kill(); break false; } std::thread::sleep(Duration::from_millis(50)); };
    (ok, text())
}
/// 4: the withdrawal stands, only the block with the SALE of the coin half is dropped, right at the end (stop file)
#[test] #[ignore] fn t7_the_sales_block_is_dropped() { life("t7", false, |dir, net, mut a| {
    net.lock().unwrap().no_sale = true; std::fs::write(format!("{dir}/STOP"), "").unwrap(); wait("the withdrawal by itself", 40, || lp(net) == 0);
    { let mut n = net.lock().unwrap(); n.no_sale = false; n.want_fork = true; } wait("the sale in the dropped block", 30, || net.lock().unwrap().forked > 0);
    let s = slot(net); let t = Instant::now(); while coins(net) > 0 && t.elapsed().as_secs() < 90 { std::thread::sleep(Duration::from_millis(5)); }
    println!("T7 sold for good {} slots after the dropped block, coins {}; ended {:?}", slot(net) - s, coins(net), ended(&mut a, 100)); show(dir, "out"); book(dir, "out", net);
}); }
/// 5: send-back when a node hangs, to bad addresses, with nodes that disagree
#[test] #[ignore] fn t8_send_back() { life("t8", false, |dir, net, mut a| {
    std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("ended {:?} clean {}", ended(&mut a, 100), clean(net));
    let cfg = format!("{dir}/lpbot.toml"); let (me, side, mint) = { let n = net.lock().unwrap(); (n.m.me, n.m.side.clone(), n.m.coin) }; let have = net.lock().unwrap().m.sim.lam(&me); let pass = "a passphrase only for this test";
    for (what, to) in [("the test's own wallet", b58(&me)), ("a pool", b58(&side.pool)), ("the coin", b58(&mint)), ("the system program", "11111111111111111111111111111111".into()), ("wrapped SOL", b58(&wsol())), ("our token account", b58(&ata(&me, &mint, &TOKEN_2022))), ("half an address", b58(&pkof(&key(77)))[..20].to_string()), ("a letter wrong", { let mut t = b58(&pkof(&key(77))); let c = if t.ends_with('A') { 'B' } else { 'A' }; t.pop(); t.push(c); t })] {
        let (ok, t) = tty(dir, &format!("send-back --config {cfg} --to {to}"), &[], "8"); println!("T8 to {what}: sent {ok}: {}", t.lines().filter(|l| !l.starts_with("Script")).collect::<Vec<_>>().join(" / ")); assert_eq!(net.lock().unwrap().m.sim.lam(&me), have);
    }
    // the first node hangs: an old blockhash, an old slot
    let to = b58(&pkof(&key(77)));
    { let mut n = net.lock().unwrap(); let (s, b) = (n.slot - 900, [3u8; 32]); n.stale = Some((s, b)); }
    let t0 = Instant::now(); let (ok, t) = tty(dir, &format!("send-back --config {cfg} --to {to} --out {dir}/out"), &[("Type the address again", &to), ("assphrase", pass)], "9"); println!("T8 the first node hangs: sent {ok} in {:.0} s, wallet {}\n{t}", t0.elapsed().as_secs_f64(), net.lock().unwrap().m.sim.lam(&me));
    { let mut n = net.lock().unwrap(); n.only2 = true; }
    if net.lock().unwrap().m.sim.lam(&me) > 0 { let t0 = Instant::now(); let (ok, t) = tty(dir, &format!("send-back --config {cfg} --to {to} --out {dir}/out"), &[("Type the address again", &to), ("assphrase", pass)], "10"); println!("T8 the backup hangs: sent {ok} in {:.0} s, wallet {}\n{t}", t0.elapsed().as_secs_f64(), net.lock().unwrap().m.sim.lam(&me)); }
    let mut sec = key(1).to_bytes().to_vec(); sec.extend(me); let hex: String = key(1).to_bytes().iter().map(|b| format!("{b:02x}")).collect(); let bad = [bs58::encode(&sec).into_string(), bs58::encode(key(1).to_bytes()).into_string(), base64::engine::general_purpose::STANDARD.encode(key(1).to_bytes()), base64::engine::general_purpose::STANDARD.encode(&sec), hex, pass.to_string()];
    let mut n = 0; for f in std::fs::read_dir(dir).unwrap().chain(std::fs::read_dir(format!("{dir}/out")).unwrap()).flatten().filter(|f| f.path().is_file()) { n += 1; let b = std::fs::read(f.path()).unwrap(); let t = String::from_utf8_lossy(&b).to_string(); assert!(!bad.iter().any(|x| t.contains(x)) && !b.windows(32).any(|w| w == key(1).to_bytes()), "{:?}", f.path()); } println!("T8 no key and no passphrase in {n} files");
}); }
/// 15 in the finished program: the stream loses our entry, getTransaction is refused by both nodes. Run with MISS=1
#[test] #[ignore] fn t9_the_entry_was_not_seen() { life("t9", false, |dir, net, mut a| {
    wait("the wallet look finds it", 90, || journal(dir).iter().any(|v| v["ev"] == "put right from the chain")); std::thread::sleep(Duration::from_secs(2));
    // he takes his money out and dumps in ONE transaction, and the bots level the pool before us
    { let mut n = net.lock().unwrap(); let (o, side, norm) = (n.m.op, n.m.side.clone(), n.m.norm.clone()); let l = n.m.sim.tokens(&ata(&o, &side.lp_mint, &TOKEN_2022)); n.left_at = Some(Instant::now()); n.lose = true; n.by(2, vec![ix::withdraw(&side, o, l, 0, 0), ix::sell_v2(&norm, o, ix::buyback(0), OPC, 1)]); for _ in 0..30 { let t = |k: &Pk| n.m.sim.tokens(k) as f64; let (b, q, nb, nq) = (t(&side.base_vault), t(&side.quote_vault), t(&norm.base_vault), t(&norm.quote_vault)); let want = (b * q * nq / nb).sqrt(); let d = b - want; if d < b / 500.0 { break; } let c = (q * d / want) as u64; let i = buy_v2(&side, pkof(&key(3)), ix::buyback(2), c.min((q * 0.5) as u64)); n.by(3, vec![i]); } }
    std::thread::sleep(Duration::from_millis(300)); net.lock().unwrap().lose = false;
    std::thread::sleep(Duration::from_secs(12)); println!("T9 lp {} coins {}", lp(net), coins(net)); book(dir, "out", net);
    println!("T9 waiting for the history to give up (12 tries, 10 s apart)"); std::thread::sleep(Duration::from_secs(165)); show(dir, "out"); book(dir, "out", net); println!("{}", status(dir));
    signal(&a, "-INT"); println!("T9 {:?}", ended(&mut a, 100)); book(dir, "out", net);
}); }
/// 4 (limits): the clock is set FORWARD by an hour, then back by a day, with a deposit open. Needs LPBOT_SHIM
#[test] #[ignore] fn t10_the_clock_jumps() { life("t10", false, |dir, net, mut a| {
    for (s, w) in [(3_600i64, "an hour forward"), (-86_400, "a day back"), (0, "right again")] { std::fs::write(format!("{dir}/shift"), s.to_string()).unwrap(); std::thread::sleep(Duration::from_secs(12)); println!("T10 {w}: still in {}, {}", lp(net) > 0, status(dir)); }
    std::fs::write(format!("{dir}/shift"), "3600").unwrap(); let s = op_out(net); println!("T10 out {:?} slots after he left", out_after(net, s, 60)); std::thread::sleep(Duration::from_secs(8)); std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("T10 {:?} clean {}", ended(&mut a, 100), clean(net)); book(dir, "out", net);
}); }
/// the ledger's fsync takes 1.3 s once (a busy disk). Needs LPBOT_SHIM (shim2.c: fsync waits while the file $LPBOT_SLOW is there)
#[test] #[ignore] fn t11_a_slow_disk() { life("t11", false, |dir, net, mut a| {
    std::fs::write(format!("{dir}/slow"), "").unwrap(); op_out(net); std::thread::sleep(Duration::from_secs(3)); let _ = std::fs::remove_file(format!("{dir}/slow")); std::thread::sleep(Duration::from_secs(12)); println!("T11 {} / {:?}", status(dir), a.0.try_wait().unwrap()); show(dir, "out");
    std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("T11 {:?} clean {}", ended(&mut a, 100), clean(net)); book(dir, "out", net);
}); }
/// 4, new: see s14 (review2.rs), in the finished program
#[test] #[ignore] fn t12_the_rest_proves_a_dropped_sale() { life("t12", false, |dir, net, mut a| {
    net.lock().unwrap().seq = 1; op_out(net); std::thread::sleep(Duration::from_secs(25)); println!("T12 25 s after he left: provider tokens {}, coins still in the wallet {}", lp(net), coins(net)); show(dir, "out"); book(dir, "out", net); println!("{}", status(dir));
    std::thread::sleep(Duration::from_secs(20)); signal(&a, "-INT"); println!("T12 ended {:?}; coins still in the wallet {}", ended(&mut a, 100), coins(net)); book(dir, "out", net);
    let cfg = format!("{dir}/lpbot.toml"); let (ok, t) = tell(dir, &["check", "--config", &cfg, "--secs", "2", "--out", &format!("{dir}/out")]); println!("T12 check ({ok}):\n{}", t.lines().filter(|l| l.contains("deposit") || l.contains("DEPOSIT") || l.contains("coins") || l.contains("READY") || l.contains("STOPPED") || l.contains("FAIL")).collect::<Vec<_>>().join("\n"));
}); }
/// check after a crash with a deposit open while NO node answers (START.md: "NOT READY: no deposit is open. Do not start")
#[test] #[ignore] fn t13_check_and_no_node_answers() { life("t13", false, |dir, net, mut a| {
    a.0.kill().unwrap(); a.0.wait().unwrap(); println!("T13 killed; our provider tokens in the pool: {}; the ledger names {} open deposit(s)", lp(net), ledger_of(dir, "out")["open"].as_array().map_or(0, |v| v.len()));
    let cfg = format!("{dir}/lpbot.toml"); let text = std::fs::read_to_string(&cfg).unwrap(); let bad: String = text.lines().map(|l| if l.contains("url = ") && !text[..text.find(l).unwrap()].contains("no") { format!("{l}\n") } else { format!("{l}\n") }).collect(); let _ = bad;
    { let mut n = net.lock().unwrap(); n.dead1 = true; n.dead2 = true; }
    let (ok, t) = tell(dir, &["check", "--config", &cfg, "--secs", "2", "--out", &format!("{dir}/out")]); println!("T13 check, both nodes answer only errors ({ok}):\n{}", t.lines().filter(|l| l.contains("FAIL") || l.contains("READY") || l.contains("DEPOSIT") || l.contains("deposit is") || l.contains("Error")).collect::<Vec<_>>().join("\n"));
    let mut b = start(dir, 2, false); std::thread::sleep(Duration::from_secs(15)); println!("T13 and a start: ended {:?}\n{}", b.0.try_wait().unwrap(), std::fs::read_to_string(format!("{dir}/stdout2.log")).unwrap().lines().take(5).collect::<Vec<_>>().join("\n"));
    { let mut n = net.lock().unwrap(); n.dead1 = false; n.dead2 = false; } std::thread::sleep(Duration::from_secs(10)); println!("T13 the nodes are back, 10 s later: {}", status(dir));
}); }
/// check when both nodes refuse getTransaction (the call the wallet's own result comes from)
#[test] #[ignore] fn t14_check_without_get_transaction() { life("t14", false, |dir, net, mut a| {
    std::fs::write(format!("{dir}/STOP"), "").unwrap(); println!("T14 ended {:?}", ended(&mut a, 100)); std::fs::remove_file(format!("{dir}/STOP")).unwrap(); net.lock().unwrap().no_tx = true;
    let (ok, t) = tell(dir, &["check", "--config", &format!("{dir}/lpbot.toml"), "--secs", "3", "--out", &format!("{dir}/out")]); println!("T14 check ({ok}):\n{}", t.lines().filter(|l| l.contains("answers get") || l.contains("FAIL") || l.contains("READY")).collect::<Vec<_>>().join("\n"));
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
    let net: N = Arc::new(Mutex::new(Net { dead2: false, seq: 0, seq_at: None, only2: false, dead1: false, no_tx: false, no_sale: false, miss_entry: std::env::var("MISS").is_ok(), seen_in: false, refuse: false, gone_fee: 0, reads: 0, stuck_bh: None, m, slot, idx: 0, n: 0, feed: tx.clone(), left_at: None, exit_us: vec![], got: vec![], bh: [9; 32], silent: false, hist: vec![], asked: Default::default(), bhs: Default::default(), stale: None, dead: 0, fork: None, forked: 0, want_fork: false, stale2: false, hide: false, lose: false, lost: 0, bht: Default::default() }));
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
